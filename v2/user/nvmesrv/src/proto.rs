// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-423b`** (`D2-271`/`D2-274`/`D2-275` R2, W9b-1) — **lõi giao thức NVMe** (phần **thuần**,
//! 0 `unsafe`, 0 cấp phát).
//!
//! # Vì sao phần này tách khỏi driver
//!
//! Giao thức NVMe là **mã hoá byte**: 64 B command, 16 B completion, 4 KiB Identify, PRP 1–2
//! trang/danh sách, thanh ghi CAP/CC/CSTS/AQA, queue 0's based. Sai một bit là thiết bị treo
//! hoặc trả lỗi mà **không** có cách thấy trên ảnh (QEMU `-device nvme` chỉ có ở `KT-423g`).
//! Tệp này vì thế **không** chạm phần cứng: mọi hàm là hàm **thuần** trên số/slice, kiểm được
//! bằng `cargo test` trên host (0 cap, 0 VM, 0 QEMU — `D2-05`: đỏ trước).
//!
//! # Vì sao `#[repr(C)]` mà **không** `bytemuck`
//!
//! `bytemuck` (và mọi `transmute`/`from_bytes`) cần `unsafe` ở **một** phía; crate này
//! `#![forbid(unsafe_code)]` nên không có phép "đọc struct từ slice" nào. Thay vào đó:
//!
//! * **Mã hoá**: `struct` → `to_bytes()` (từng `u32`/`u16` → `to_le_bytes` → `copy_from_slice`);
//! * **Giải mã**: slice → `parse()`/`from_bytes()` (từng trường `u32::from_le_bytes` trên
//!   `get(..)` **có kiểm biên**).
//!
//! `#[repr(C)]` giữ **bố cục** khớp đặc tả để đối chiếu bằng mắt và để `size_of` là hằng kiểm
//! được trong test; bản thân nó **không** được dùng để ép kiểu. Nhờ vậy mọi truy cập là slice an
//! toàn và mọi lỗi biên là một biến thể **có tên** của [`ProtoError`].
//!
//! # Nguồn số
//!
//! Bố cục/opcode/CNS/FID chép từ **NVMe Base Specification 2.0** (không đọc từ thiết bị): driver
//! phải biết trước khi nói chuyện với controller. Bảng lỗi ABI thì **không** chép — lấy từ
//! `vifast_abi` ở [`crate::dev`] (`D2-11`).
#![forbid(unsafe_code)]

use core::convert::TryInto;

// ---------------------------------------------------------------------------------------------
// Kích thước cố định của giao thức
// ---------------------------------------------------------------------------------------------

/// Cỡ một **Submission Queue Entry** (64 B) — `CC.IOSQES = 6`.
pub const SQ_ENTRY_BYTES: usize = 64;
/// Cỡ một **Completion Queue Entry** (16 B) — `CC.IOCQES = 4`.
pub const CQ_ENTRY_BYTES: usize = 16;
/// Cỡ trang dữ liệu Identify (4 KiB, spec: "4,096 bytes").
pub const IDENTIFY_BYTES: usize = 4096;
/// Cỡ trang bộ nhớ tối thiểu của controller (`CAP.MPSMIN = 0` ⇒ 2^12 = 4 KiB) — driver chỉ dùng
/// cỡ này ở `KT-423b`; `MPS != 0` bị từ chối có tên ([`ProtoError::PageSize`]).
pub const PAGE_BYTES: usize = 4096;
/// Số entry **tối thiểu** của một queue (spec: 2).
pub const MIN_QUEUE_ENTRIES: u16 = 2;
/// Số entry **tối đa** của một queue khi `CAP.MQES` không giới hạn thêm (spec: 65.536; driver
/// giữ trần 4.096 vì `AQA` chỉ có 12 bit cho cỡ queue **trừ 1**).
pub const MAX_QUEUE_ENTRIES: u16 = 4096;
/// Số entry tối đa của **một trang** danh sách PRP: `PAGE_BYTES / 8 = 512` (trần của driver —
/// vượt thì fail-closed thay vì dựng danh sách nhiều trang; xem [`Prp::listed`]).
pub const MAX_PRP_LIST_ENTRIES: usize = PAGE_BYTES / 8;
/// Số block tối đa của **một** lệnh Read/Write: `NLB` là 16 bit 0's based ⇒ 65.536 block.
pub const MAX_BLOCKS: u32 = 65_536;

/// Opcode **admin** (spec Figure 105).
pub mod admin {
    /// Delete I/O Submission Queue.
    pub const DELETE_IOSQ: u8 = 0x00;
    /// Create I/O Submission Queue.
    pub const CREATE_IOSQ: u8 = 0x01;
    /// Get Log Page.
    pub const GET_LOG_PAGE: u8 = 0x02;
    /// Delete I/O Completion Queue.
    pub const DELETE_IOCQ: u8 = 0x04;
    /// Create I/O Completion Queue.
    pub const CREATE_IOCQ: u8 = 0x05;
    /// Identify.
    pub const IDENTIFY: u8 = 0x06;
    /// Abort.
    pub const ABORT: u8 = 0x08;
    /// Set Features.
    pub const SET_FEATURES: u8 = 0x09;
    /// Get Features.
    pub const GET_FEATURES: u8 = 0x0A;
    /// Asynchronous Event Request.
    pub const ASYNC_EVENT: u8 = 0x0C;
    /// Keep Alive.
    pub const KEEP_ALIVE: u8 = 0x18;
}

/// Opcode **I/O** (spec Figure 341).
pub mod io {
    /// Flush.
    pub const FLUSH: u8 = 0x00;
    /// Write.
    pub const WRITE: u8 = 0x01;
    /// Read.
    pub const READ: u8 = 0x02;
    /// Write Uncorrectable.
    pub const WRITE_UNCORRECTABLE: u8 = 0x04;
    /// Compare.
    pub const COMPARE: u8 = 0x05;
    /// Write Zeroes.
    pub const WRITE_ZEROES: u8 = 0x08;
    /// Dataset Management.
    pub const DATASET_MGMT: u8 = 0x09;
    /// Verify.
    pub const VERIFY: u8 = 0x0C;
}

/// `Identify` **CNS** (Controller or Namespace Structure).
///
/// *Lưu ý số của đặc tả* (dễ nhầm): `0x00` = **Identify Namespace**, `0x01` = **Identify
/// Controller**, `0x02` = **Active Namespace ID List**. Nhiệm vụ ghi "CNS 01/02" cho
/// Controller/Namespace; ở đây giữ **đúng số của spec** cho cả ba (`0`, `1`, `2`) và
/// [`check_identify_cns`] chỉ nhận đúng ba giá trị đó — trang **Namespace** dùng `0x00`, không
/// phải `0x02` (0x02 là *danh sách* NSID, 4 B/mục).
pub mod cns {
    /// Identify Namespace (trang 4 KiB mô tả **một** namespace, cần `NSID`).
    pub const NAMESPACE: u8 = 0x00;
    /// Identify Controller (trang 4 KiB mô tả controller, `NSID` bỏ qua).
    pub const CONTROLLER: u8 = 0x01;
    /// Active Namespace ID List (mảng `u32` NSID kết thúc bằng 0).
    pub const NAMESPACE_LIST: u8 = 0x02;
}

/// `Feature Identifier` (spec Figure 202) — chỉ các FID driver dùng.
pub mod fid {
    /// Arbitration.
    pub const ARBITRATION: u8 = 0x01;
    /// Power Management.
    pub const POWER_MGMT: u8 = 0x02;
    /// Temperature Threshold.
    pub const TEMPERATURE: u8 = 0x04;
    /// Volatile Write Cache.
    pub const VOLATILE_WC: u8 = 0x06;
    /// **Number of Queues** (`SetFeatures`/`GetFeatures`: `NCQR`/`NSQR` 0's based).
    pub const NUMBER_OF_QUEUES: u8 = 0x07;
    /// Interrupt Coalescing.
    pub const IRQ_COALESCING: u8 = 0x08;
    /// Interrupt Vector Configuration.
    pub const IRQ_CONFIG: u8 = 0x09;
    /// Asynchronous Event Configuration.
    pub const ASYNC_EVENT_CONFIG: u8 = 0x0B;
}

/// Offset thanh ghi **controller** trong BAR0 (spec Figure 38).
pub mod reg {
    /// `CAP` (64 bit).
    pub const CAP: usize = 0x0000;
    /// `VS` — Version (32 bit).
    pub const VS: usize = 0x0008;
    /// `INTMS` — Interrupt Mask Set (32 bit).
    pub const INTMS: usize = 0x000C;
    /// `INTMC` — Interrupt Mask Clear (32 bit).
    pub const INTMC: usize = 0x0010;
    /// `CC` — Controller Configuration (32 bit).
    pub const CC: usize = 0x0014;
    /// `CSTS` — Controller Status (32 bit).
    pub const CSTS: usize = 0x001C;
    /// `AQA` — Admin Queue Attributes (32 bit).
    ///
    /// **`KT-423g` (đo trên QEMU `-device nvme`)**: spec NVMe đặt `AQA` ở **`0x24`**; bản đầu của
    /// driver ghi `0x20` (vùng reserved) ⇒ QEMU đọc `AQA = 0` (`asqs = acqs = 0`), **từ chối**
    /// `CC.EN` và giữ `CSTS.RDY = 0` ⇒ `NvmeError::NotReady`. Log đo được:
    /// `init fail name=NotReady cc=0x460001 csts=0x2 aqa=0x0 asq=0x83400000 acq=0x83401000`.
    pub const AQA: usize = 0x0024;
    /// `ASQ` — Admin Submission Queue Base Address (64 bit).
    pub const ASQ: usize = 0x0028;
    /// `ACQ` — Admin Completion Queue Base Address (64 bit).
    pub const ACQ: usize = 0x0030;
    /// Doorbell đầu tiên (`SQ0TDBL`); `CQ0HDBL = +stride`, `SQ_n = +2n·stride`.
    pub const DOORBELL_BASE: usize = 0x1000;
    /// Bit `CC.EN`.
    pub const CC_EN: u32 = 1 << 0;
    /// `CC.CSS` = NVM command set (`000b`).
    pub const CC_CSS_NVM: u32 = 0;
    /// Giá trị `CC.IOSQES` cho entry 64 B (`log2(64) = 6`).
    pub const CC_IOSQES_64B: u8 = 6;
    /// Giá trị `CC.IOCQES` cho entry 16 B (`log2(16) = 4`).
    pub const CC_IOCQES_16B: u8 = 4;
    /// Bit `CSTS.RDY`.
    pub const CSTS_RDY: u32 = 1 << 0;
    /// Bit `CSTS.CFS` — Controller Fatal Status.
    pub const CSTS_CFS: u32 = 1 << 1;
    /// Bit `CSTS.PP` — Processing Paused.
    pub const CSTS_PP: u32 = 1 << 5;
}

// ---------------------------------------------------------------------------------------------
// Lỗi giao thức + trạng thái completion
// ---------------------------------------------------------------------------------------------

/// **Trạng thái** của một completion entry — `SF` (**15 bit**) ở `DW3[31:17]`.
///
/// Bố cục (spec Figure 93): `SC = SF[7:0]`, `SCT = SF[10:8]`, `CRD = SF[11]`, `M = SF[12]`,
/// `DNR = SF[14]` — `SF` chỉ có 15 bit (`DW3[31:17]`), nên `DNR` là **bit 14 của SF** = bit 31
/// của `DW3` (đúng chỗ mà Linux đọc `(status >> 15) & 1` trên từ 16 bit `[P, SF]`). Dùng bit 15
/// là tràn ra ngoài `DW3` — ca `create_iosq_bi_tu_choi_tra_status` đỏ trước khi sửa.
/// `Copy` + không cấp phát để evidence in **tên** (`D2-102`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StatusField {
    /// Status Code (`SC`).
    pub sc: u8,
    /// Status Code Type (`SCT`).
    pub sct: u8,
    /// Command Retry Delay (`CRD`).
    pub crd: bool,
    /// More (`M`).
    pub more: bool,
    /// Do Not Retry (`DNR`).
    pub dnr: bool,
}

impl StatusField {
    /// `Success` — SCT 0 (`Generic`), SC 0.
    pub const SUCCESS: Self = Self::generic(0x00);
    /// `Invalid Command Opcode`.
    pub const INVALID_OPCODE: Self = Self::generic(0x01);
    /// `Invalid Field in Command`.
    pub const INVALID_FIELD: Self = Self::generic(0x02);
    /// `Data Transfer Error`.
    pub const DATA_TRANSFER_ERROR: Self = Self::generic(0x04);
    /// `Internal Error`.
    pub const INTERNAL_ERROR: Self = Self::generic(0x06);
    /// `Invalid Namespace or Format`.
    pub const INVALID_NAMESPACE: Self = Self::generic(0x0B);
    /// `PRP Offset Invalid`.
    pub const PRP_OFFSET_INVALID: Self = Self::generic(0x13);
    /// `LBA Out of Range` (SCT 0, SC 0x80).
    pub const LBA_OUT_OF_RANGE: Self = Self::generic(0x80);
    /// `Invalid Queue Identifier` — SCT 1 (`Command Specific`), SC 0x01.
    pub const INVALID_QUEUE_ID: Self = Self::command_specific(0x01);
    /// `Invalid Queue Size` — SCT 1, SC 0x02.
    pub const INVALID_QUEUE_SIZE: Self = Self::command_specific(0x02);

    /// Trạng thái `Generic` (SCT 0) với mã `sc`.
    pub const fn generic(sc: u8) -> Self {
        Self {
            sc,
            sct: 0,
            crd: false,
            more: false,
            dnr: false,
        }
    }

    /// Trạng thái `Command Specific` (SCT 1) với mã `sc`.
    pub const fn command_specific(sc: u8) -> Self {
        Self {
            sc,
            sct: 1,
            crd: false,
            more: false,
            dnr: false,
        }
    }

    /// Giải mã 15 bit `SF`.
    pub const fn from_raw(raw: u16) -> Self {
        Self {
            sc: (raw & 0x00FF) as u8,
            sct: ((raw >> 8) & 0x0007) as u8,
            crd: (raw & (1 << 11)) != 0,
            more: (raw & (1 << 12)) != 0,
            dnr: (raw & (1 << 14)) != 0,
        }
    }

    /// Mã hoá lại 15 bit `SF`.
    pub const fn raw(self) -> u16 {
        (self.sc as u16)
            | (((self.sct & 0x7) as u16) << 8)
            | if self.crd { 1 << 11 } else { 0 }
            | if self.more { 1 << 12 } else { 0 }
            | if self.dnr { 1 << 14 } else { 0 }
    }

    /// `true` ⇔ `SCT == 0 && SC == 0` (thành công).
    pub const fn is_success(self) -> bool {
        self.sct == 0 && self.sc == 0
    }

    /// Đặt `DNR` (Do Not Retry) — lỗi **vĩnh viễn** (spec: ví dụ `LBA Out of Range`).
    pub const fn with_dnr(self) -> Self {
        Self { dnr: true, ..self }
    }

    /// Tên để in evidence (`D2-102`) — **không** đoán mã lạ: in `"status"`.
    pub const fn name(self) -> &'static str {
        match (self.sct, self.sc) {
            (0, 0x00) => "Success",
            (0, 0x01) => "InvalidOpcode",
            (0, 0x02) => "InvalidField",
            (0, 0x04) => "DataTransferError",
            (0, 0x06) => "InternalError",
            (0, 0x0B) => "InvalidNamespace",
            (0, 0x13) => "PrpOffsetInvalid",
            (0, 0x80) => "LbaOutOfRange",
            (1, 0x01) => "InvalidQueueId",
            (1, 0x02) => "InvalidQueueSize",
            _ => "status",
        }
    }
}

/// **Lỗi của lõi giao thức** — mỗi biến thể là một **biên bị vi phạm**, không có "lỗi khác".
///
/// `status()` cho biết lỗi tương ứng nếu nó xảy ra **ở thiết bị** (rig giả dùng để trả lời
/// trung thực); lỗi kiểm tra phía driver thì còn dừng **trước** khi phát request.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProtoError {
    /// Slice ngắn hơn cỡ struct (command 64 B / completion 16 B / Identify 4 KiB).
    BufferTooSmall,
    /// Queue ID ngoài dải (I/O queue phải `>= 1`; queue 0 là admin).
    QueueId,
    /// Số entry ngoài `[MIN_QUEUE_ENTRIES, MAX_QUEUE_ENTRIES]`.
    QueueSize,
    /// `CreateIOCQ` gắn vào CQ id không hợp lệ (`0` hoặc lớn hơn số CQ đã tạo).
    CqId,
    /// Vector ngắt ngoài bảng MSI-X (`IV >= table_size`).
    Vector,
    /// `CNS` lạ (không phải Namespace/Controller/Namespace List).
    IdentifyCns,
    /// `NSID` vô nghĩa cho `Identify` (Namespace cần `1..=NN`, danh sách cần `>= 1`).
    IdentifyNsid,
    /// `FID` lạ (drvier chỉ dùng Number of Queues).
    FeatureId,
    /// `NSZE`/`LBAF` của namespace vô nghĩa (0 block, `DS > 16`, không phải luỹ thừa 2).
    LbaFormat,
    /// `SLBA + NLB` vượt `NSZE` — địa chỉ block ngoài namespace.
    LbaOutOfRange,
    /// `NLB` (0's based) vượt [`MAX_BLOCKS`] hoặc = 0.
    BlocksOutOfRange,
    /// Độ dài transfer vượt `MDTS`/bộ đệm của driver.
    TransferTooLarge,
    /// PRP không căn lề theo yêu cầu (trang 4 KiB / danh sách).
    PrpAlignment,
    /// PRP cho transfer rỗng (`len == 0`).
    PrpLength,
    /// Transfer trải **quá 2 trang** mà PRP2 không phải danh sách ⇒ phải dùng [`Prp::listed`].
    PrpNeedsList,
    /// Danh sách PRP cần nhiều hơn [`MAX_PRP_LIST_ENTRIES`] mục.
    PrpListTooLong,
    /// Danh sách PRP không khớp kế hoạch (sai số mục/thứ tự/địa chỉ).
    PrpListMismatch,
    /// Cỡ trang bộ nhớ khác 4 KiB (`MPS != 0`) — driver chưa hỗ trợ.
    PageSize,
}

impl ProtoError {
    /// Tên để in evidence (`D2-102`: in **tên**, không in số trần).
    pub const fn name(self) -> &'static str {
        match self {
            ProtoError::BufferTooSmall => "BufferTooSmall",
            ProtoError::QueueId => "QueueId",
            ProtoError::QueueSize => "QueueSize",
            ProtoError::CqId => "CqId",
            ProtoError::Vector => "Vector",
            ProtoError::IdentifyCns => "IdentifyCns",
            ProtoError::IdentifyNsid => "IdentifyNsid",
            ProtoError::FeatureId => "FeatureId",
            ProtoError::LbaFormat => "LbaFormat",
            ProtoError::LbaOutOfRange => "LbaOutOfRange",
            ProtoError::BlocksOutOfRange => "BlocksOutOfRange",
            ProtoError::TransferTooLarge => "TransferTooLarge",
            ProtoError::PrpAlignment => "PrpAlignment",
            ProtoError::PrpLength => "PrpLength",
            ProtoError::PrpNeedsList => "PrpNeedsList",
            ProtoError::PrpListTooLong => "PrpListTooLong",
            ProtoError::PrpListMismatch => "PrpListMismatch",
            ProtoError::PageSize => "PageSize",
        }
    }

    /// Trạng thái NVMe mà **thiết bị** trả nếu vi phạm này đến được nó (rig giả dùng; driver
    /// thật còn kiểm **trước** nên không gửi request sai).
    pub const fn status(self) -> StatusField {
        match self {
            ProtoError::QueueId | ProtoError::CqId => StatusField::INVALID_QUEUE_ID,
            ProtoError::QueueSize => StatusField::INVALID_QUEUE_SIZE,
            ProtoError::Vector
            | ProtoError::IdentifyCns
            | ProtoError::IdentifyNsid
            | ProtoError::FeatureId
            | ProtoError::LbaFormat
            | ProtoError::TransferTooLarge
            | ProtoError::PageSize
            | ProtoError::BufferTooSmall => StatusField::INVALID_FIELD,
            ProtoError::LbaOutOfRange | ProtoError::BlocksOutOfRange => {
                StatusField::LBA_OUT_OF_RANGE
            }
            ProtoError::PrpAlignment
            | ProtoError::PrpLength
            | ProtoError::PrpNeedsList
            | ProtoError::PrpListTooLong
            | ProtoError::PrpListMismatch => StatusField::PRP_OFFSET_INVALID,
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Đọc số nguyên từ slice — **có kiểm biên**, không panic, không unsafe
// ---------------------------------------------------------------------------------------------

/// Đọc `u32` little-endian tại `bytes[at..at+4]`; `None` nếu slice ngắn/tràn.
fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    let end = at.checked_add(4)?;
    let raw = bytes.get(at..end)?;
    let word: [u8; 4] = raw.try_into().ok()?;
    Some(u32::from_le_bytes(word))
}

/// Đọc `u16` little-endian tại `bytes[at..at+2]`; `None` nếu slice ngắn/tràn.
fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    let end = at.checked_add(2)?;
    let raw = bytes.get(at..end)?;
    let word: [u8; 2] = raw.try_into().ok()?;
    Some(u16::from_le_bytes(word))
}

/// Đọc `u64` little-endian tại `bytes[at..at+8]`; `None` nếu slice ngắn/tràn.
fn u64_at(bytes: &[u8], at: usize) -> Option<u64> {
    let end = at.checked_add(8)?;
    let raw = bytes.get(at..end)?;
    let word: [u8; 8] = raw.try_into().ok()?;
    Some(u64::from_le_bytes(word))
}

/// Ghi `u32` little-endian vào `bytes[at..at+4]`; `Err(BufferTooSmall)` nếu không đủ chỗ.
fn put_u32(bytes: &mut [u8], at: usize, value: u32) -> Result<(), ProtoError> {
    let end = at.checked_add(4).ok_or(ProtoError::BufferTooSmall)?;
    let slot = bytes.get_mut(at..end).ok_or(ProtoError::BufferTooSmall)?;
    slot.copy_from_slice(&value.to_le_bytes());
    Ok(())
}

/// Ghi `u16` little-endian vào `bytes[at..at+2]`; `Err(BufferTooSmall)` nếu không đủ chỗ.
fn put_u16(bytes: &mut [u8], at: usize, value: u16) -> Result<(), ProtoError> {
    let end = at.checked_add(2).ok_or(ProtoError::BufferTooSmall)?;
    let slot = bytes.get_mut(at..end).ok_or(ProtoError::BufferTooSmall)?;
    slot.copy_from_slice(&value.to_le_bytes());
    Ok(())
}

/// Ghi `u64` little-endian vào `bytes[at..at+8]`; `Err(BufferTooSmall)` nếu không đủ chỗ.
fn put_u64(bytes: &mut [u8], at: usize, value: u64) -> Result<(), ProtoError> {
    let end = at.checked_add(8).ok_or(ProtoError::BufferTooSmall)?;
    let slot = bytes.get_mut(at..end).ok_or(ProtoError::BufferTooSmall)?;
    slot.copy_from_slice(&value.to_le_bytes());
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Kiểm biên — mọi hàm trả lỗi **có tên**
// ---------------------------------------------------------------------------------------------

/// Slice có đủ **một** Submission Queue Entry (64 B)?
pub fn check_sq_entry(bytes: &[u8]) -> Result<(), ProtoError> {
    if bytes.len() < SQ_ENTRY_BYTES {
        return Err(ProtoError::BufferTooSmall);
    }
    Ok(())
}

/// Slice có đủ **một** Completion Queue Entry (16 B)?
pub fn check_cq_entry(bytes: &[u8]) -> Result<(), ProtoError> {
    if bytes.len() < CQ_ENTRY_BYTES {
        return Err(ProtoError::BufferTooSmall);
    }
    Ok(())
}

/// Slice có đủ **một trang** Identify (4 KiB)?
pub fn check_identify_page(bytes: &[u8]) -> Result<(), ProtoError> {
    if bytes.len() < IDENTIFY_BYTES {
        return Err(ProtoError::BufferTooSmall);
    }
    Ok(())
}

/// Số entry của queue có nằm trong `[2, 4096]`? (`AQA`/`Create IO*Q` ghi **0's based**.)
pub fn check_queue_size(size: u16) -> Result<(), ProtoError> {
    if !(MIN_QUEUE_ENTRIES..=MAX_QUEUE_ENTRIES).contains(&size) {
        return Err(ProtoError::QueueSize);
    }
    Ok(())
}

/// `true` ⇔ `cns` là một trong ba trang Identify driver hỗ trợ.
pub const fn check_identify_cns(cns: u8) -> Result<(), ProtoError> {
    match cns {
        cns::NAMESPACE | cns::CONTROLLER | cns::NAMESPACE_LIST => Ok(()),
        _ => Err(ProtoError::IdentifyCns),
    }
}

/// `NSID` có hợp lệ cho `Identify` với `cns` đó?
///
/// Controller: `NSID` bị bỏ qua (`0` hoặc bất kỳ). Namespace: cần `>= 1` và khác
/// `0xFFFF_FFFF` (giá trị "broadcast", không có namespace đơn).
///
/// **Danh sách namespace (`CNS = 02h`)**: `NSID` là **mốc bắt đầu** — danh sách chỉ chứa các
/// namespace có ID **lớn hơn** `NSID` (NVM Express 2.0 §5.15.4; QEMU
/// `nvme_identify_nslist`: `if (ns->params.nsid <= min_nsid) continue;`). Vì vậy **`0` hợp lệ**
/// và là giá trị driver phải gửi khi quét lần đầu: gửi `1` sẽ **bỏ sót** namespace `1` (QEMU
/// trả danh sách rỗng — đo `KT-423g-b`). `0xFFFF_FFFE`/`0xFFFF_FFFF` bị từ chối (spec: hai giá
/// trị đó không phải NSID hợp lệ cho danh sách).
pub const fn check_identify_nsid(cns: u8, nsid: u32) -> Result<(), ProtoError> {
    match cns {
        cns::CONTROLLER => Ok(()),
        cns::NAMESPACE => {
            if nsid == 0 || nsid == u32::MAX {
                Err(ProtoError::IdentifyNsid)
            } else {
                Ok(())
            }
        }
        cns::NAMESPACE_LIST => {
            if nsid >= u32::MAX - 1 {
                Err(ProtoError::IdentifyNsid)
            } else {
                Ok(())
            }
        }
        _ => Err(ProtoError::IdentifyCns),
    }
}

/// Cỡ trang bộ nhớ có đúng 4 KiB? (`MPS` khác 0 chưa hỗ trợ — `KT-423b` chỉ dùng `MPSMIN`.)
pub fn check_page_bytes(page: usize) -> Result<(), ProtoError> {
    if page != PAGE_BYTES {
        return Err(ProtoError::PageSize);
    }
    Ok(())
}

/// Độ dài transfer (byte) có khớp `blocks` block `lba_bytes` byte?
pub fn check_transfer_len(len: usize, blocks: u32, lba_bytes: u32) -> Result<usize, ProtoError> {
    if blocks == 0 || blocks > MAX_BLOCKS || lba_bytes == 0 {
        return Err(ProtoError::BlocksOutOfRange);
    }
    let wanted = (blocks as usize)
        .checked_mul(lba_bytes as usize)
        .ok_or(ProtoError::TransferTooLarge)?;
    if len < wanted {
        return Err(ProtoError::BufferTooSmall);
    }
    Ok(wanted)
}

/// `SLBA + NLB` có nằm trong namespace `nsze` block?
///
/// Tràn số ⇒ [`ProtoError::LbaOutOfRange`] (không quấn vòng — `SLBA` là 64 bit, block 0's based
/// 16 bit).
pub fn check_lba(slba: u64, blocks: u32, nsze: u64) -> Result<(), ProtoError> {
    if blocks == 0 || blocks > MAX_BLOCKS {
        return Err(ProtoError::BlocksOutOfRange);
    }
    let end = slba
        .checked_add(u64::from(blocks))
        .ok_or(ProtoError::LbaOutOfRange)?;
    if end > nsze {
        return Err(ProtoError::LbaOutOfRange);
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Command (64 B)
// ---------------------------------------------------------------------------------------------

/// Một **Submission Queue Entry** 64 B dưới dạng 16 DWORD little-endian.
///
/// Giữ `[u32; 16]` thay vì trường lẻ vì command NVMe là **bảng DWORD**: builder chỉ đặt đúng
/// DWORD của opcode, không có chỗ cho "trường ma" ghi lệch offset.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Command {
    /// `DW0..DW15` — little-endian trên dây.
    pub dw: [u32; 16],
}

impl Command {
    /// Command rỗng với `opcode`/`cid`/`nsid` (`DW0` = opcode | cid << 16, `DW1` = nsid).
    pub const fn new(opcode: u8, cid: u16, nsid: u32) -> Self {
        let mut dw = [0u32; 16];
        dw[0] = (opcode as u32) | ((cid as u32) << 16);
        dw[1] = nsid;
        Self { dw }
    }

    /// Đặt **PRP1** (`DW6..DW7`) và **PRP2** (`DW8..DW9`).
    pub const fn with_prp(mut self, prp1: u64, prp2: u64) -> Self {
        self.dw[6] = prp1 as u32;
        self.dw[7] = (prp1 >> 32) as u32;
        self.dw[8] = prp2 as u32;
        self.dw[9] = (prp2 >> 32) as u32;
        self
    }

    /// Đặt `DW10` (opcode-specific #1).
    pub const fn with_dw10(mut self, value: u32) -> Self {
        self.dw[10] = value;
        self
    }

    /// Đặt `DW11` (opcode-specific #2).
    pub const fn with_dw11(mut self, value: u32) -> Self {
        self.dw[11] = value;
        self
    }

    /// Đặt `DW12` (opcode-specific #3).
    pub const fn with_dw12(mut self, value: u32) -> Self {
        self.dw[12] = value;
        self
    }

    /// Đặt `DW13` (opcode-specific #4).
    pub const fn with_dw13(mut self, value: u32) -> Self {
        self.dw[13] = value;
        self
    }

    /// Opcode `DW0[7:0]`.
    pub const fn opcode(&self) -> u8 {
        (self.dw[0] & 0xFF) as u8
    }

    /// Command Identifier `DW0[31:16]`.
    pub const fn cid(&self) -> u16 {
        (self.dw[0] >> 16) as u16
    }

    /// Namespace Identifier `DW1`.
    pub const fn nsid(&self) -> u32 {
        self.dw[1]
    }

    /// PRP1 (`DW6..DW7`).
    pub const fn prp1(&self) -> u64 {
        (self.dw[6] as u64) | ((self.dw[7] as u64) << 32)
    }

    /// PRP2 (`DW8..DW9`).
    pub const fn prp2(&self) -> u64 {
        (self.dw[8] as u64) | ((self.dw[9] as u64) << 32)
    }

    /// `DW10` — dùng để test/kiểm lại tham số opcode.
    pub const fn dw10(&self) -> u32 {
        self.dw[10]
    }

    /// `DW11` — dùng để test/kiểm lại tham số opcode.
    pub const fn dw11(&self) -> u32 {
        self.dw[11]
    }

    /// `DW12` — dùng để test/kiểm lại tham số opcode.
    pub const fn dw12(&self) -> u32 {
        self.dw[12]
    }

    /// Mã hoá 64 B little-endian để chép vào SQ.
    pub fn to_bytes(self) -> [u8; SQ_ENTRY_BYTES] {
        let mut out = [0u8; SQ_ENTRY_BYTES];
        for (index, word) in self.dw.iter().enumerate() {
            let at = index * 4;
            out[at..at + 4].copy_from_slice(&word.to_le_bytes());
        }
        out
    }

    /// Giải mã từ **đúng** 64 B (`Err(BufferTooSmall)` nếu slice ngắn).
    pub fn parse(bytes: &[u8]) -> Result<Self, ProtoError> {
        check_sq_entry(bytes)?;
        let mut dw = [0u32; 16];
        for (index, slot) in dw.iter_mut().enumerate() {
            *slot = u32_at(bytes, index * 4).ok_or(ProtoError::BufferTooSmall)?;
        }
        Ok(Self { dw })
    }
}

// ---------------------------------------------------------------------------------------------
// PRP — Physical Region Page (1 trang, 2 trang liền, hoặc danh sách)
// ---------------------------------------------------------------------------------------------

/// **Kế hoạch PRP** cho một transfer DMA `[pa, pa + len)`.
///
/// Ba hình dạng đúng đặc tả (spec §4.1):
///
/// | Trải | `prp1` | `prp2` | `list_len` |
/// |---|---|---|---|
/// | 1 trang | `pa` (có offset) | `0` | `0` |
/// | 2 trang | `pa` (có offset) | địa chỉ **trang thứ hai** (căn trang) | `0` |
/// | > 2 trang | `pa` (có offset) | địa chỉ **danh sách PRP** (căn trang) | số mục |
///
/// Driver **không** để thiết bị tự suy: [`Self::for_transfer`] chỉ nhận trường hợp ≤ 2 trang,
/// [`Self::listed`] chỉ nhận > 2 trang — dùng nhầm hàm là lỗi **có tên**, không phải "đoán".
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Prp {
    /// PRP1: địa chỉ byte đầu (giữ offset trong trang ở 12 bit thấp).
    pub prp1: u64,
    /// PRP2: `0` (1 trang), trang thứ hai (2 trang), hoặc địa chỉ danh sách (> 2 trang).
    pub prp2: u64,
    /// Số mục của danh sách PRP (`0` nếu không dùng danh sách).
    pub list_len: u32,
}

impl Prp {
    /// Số trang mà `[pa, pa + len)` trải qua (`page` là luỹ thừa 2, thường 4 KiB).
    ///
    /// # ĐỎ-TRƯỚC #2 (đã sửa)
    ///
    /// Bản đầu dùng `pa + len` (thay vì `pa + len - 1`) khi chia trang, nên transfer **kết thúc
    /// đúng mốc trang** bị tính thêm một trang: `pa=0x1000,len=8192` (2 trang) thành 3 trang ⇒
    /// [`Self::for_transfer`] trả `PrpNeedsList` **oan**. Ca `prp_hai_trang_lien_ke` +
    /// `prp_khop_moc_trang_khong_can_danh_sach` đỏ trước khi sửa; comment này giữ dấu vết.
    pub fn total_pages(pa: u64, len: usize, page: usize) -> Result<usize, ProtoError> {
        if len == 0 {
            return Err(ProtoError::PrpLength);
        }
        check_page_bytes(page)?;
        let offset = (pa as usize) & (page - 1);
        let span = offset.checked_add(len).ok_or(ProtoError::PrpLength)?;
        Ok(span.div_ceil(page))
    }

    /// PRP cho transfer trải **≤ 2 trang** (trường hợp phổ biến: 1 lệnh 4 KiB, hoặc 8 KiB).
    ///
    /// `Err(PrpNeedsList)` khi cần > 2 trang: caller phải dùng [`Self::listed`] với một trang
    /// danh sách **đã cấp từ cùng pool DMA**.
    pub fn for_transfer(pa: u64, len: usize, page: usize) -> Result<Self, ProtoError> {
        let pages = Self::total_pages(pa, len, page)?;
        if pages > 2 {
            return Err(ProtoError::PrpNeedsList);
        }
        if pages == 1 {
            return Ok(Self {
                prp1: pa,
                prp2: 0,
                list_len: 0,
            });
        }
        // Trang của **byte cuối** (không phải "sau byte cuối") — xem ĐỎ-TRƯỚC #2.
        let last = pa
            .checked_add(len as u64 - 1)
            .ok_or(ProtoError::PrpLength)?;
        let prp2 = last & !((page as u64) - 1);
        if prp2 == pa & !((page as u64) - 1) {
            // Không thể xảy ra sau khi chia trang, nhưng giữ fail-closed thay vì phát PRP trùng.
            return Err(ProtoError::PrpListMismatch);
        }
        Ok(Self {
            prp1: pa,
            prp2,
            list_len: 0,
        })
    }

    /// PRP cho transfer trải **> 2 trang**: `prp2` = `list_pa` (một trang 4 KiB đã cấp), danh
    /// sách chứa địa chỉ các trang **2..n** (trang 1 đã nằm trong `prp1`).
    pub fn listed(pa: u64, len: usize, page: usize, list_pa: u64) -> Result<Self, ProtoError> {
        let pages = Self::total_pages(pa, len, page)?;
        if pages <= 2 {
            return Err(ProtoError::PrpListMismatch);
        }
        if list_pa & ((page as u64) - 1) != 0 {
            return Err(ProtoError::PrpAlignment);
        }
        let list_len = pages - 1;
        if list_len > MAX_PRP_LIST_ENTRIES {
            return Err(ProtoError::PrpListTooLong);
        }
        Ok(Self {
            prp1: pa,
            prp2: list_pa,
            list_len: list_len as u32,
        })
    }

    /// Ghi `list_len` địa chỉ trang (little-endian `u64`) vào `out`; trả số **byte** đã ghi.
    ///
    /// `out` thường là `page_bytes` của trang danh sách trong pool DMA. `Err(BufferTooSmall)` nếu
    /// `out` không đủ `list_len × 8` byte — driver **không** ghi tràn.
    pub fn fill_list(
        &self,
        pa: u64,
        len: usize,
        page: usize,
        out: &mut [u8],
    ) -> Result<usize, ProtoError> {
        let pages = Self::total_pages(pa, len, page)?;
        if self.list_len as usize != pages.saturating_sub(1) || self.list_len == 0 {
            return Err(ProtoError::PrpListMismatch);
        }
        let bytes = self.list_len as usize * 8;
        if out.len() < bytes {
            return Err(ProtoError::BufferTooSmall);
        }
        let base = pa & !((page as u64) - 1);
        for index in 0..self.list_len as usize {
            let entry = base + ((index + 1) as u64) * (page as u64);
            put_u64(out, index * 8, entry)?;
        }
        Ok(bytes)
    }

    /// Kiểm một `Prp` **đã dựng** có khớp transfer `[pa, pa + len)` không (dùng ở rig giả/parse).
    pub fn check(&self, pa: u64, len: usize, page: usize) -> Result<(), ProtoError> {
        let pages = Self::total_pages(pa, len, page)?;
        if self.prp1 != pa {
            return Err(ProtoError::PrpListMismatch);
        }
        match pages {
            1 => {
                if self.prp2 != 0 || self.list_len != 0 {
                    return Err(ProtoError::PrpListMismatch);
                }
            }
            2 => {
                let last = pa
                    .checked_add(len as u64 - 1)
                    .ok_or(ProtoError::PrpLength)?;
                if self.list_len != 0 || self.prp2 != (last & !((page as u64) - 1)) {
                    return Err(ProtoError::PrpListMismatch);
                }
            }
            count => {
                if self.list_len as usize != count - 1 {
                    return Err(ProtoError::PrpListMismatch);
                }
                if self.prp2 == 0 || self.prp2 & ((page as u64) - 1) != 0 {
                    return Err(ProtoError::PrpAlignment);
                }
            }
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------------------------
// Queue I/O — cấu hình + builder lệnh admin
// ---------------------------------------------------------------------------------------------

/// Cấu hình một **I/O queue** khi tạo (`CreateIOCQ` / `CreateIOSQ`).
///
/// Một struct cho cả hai vì hai lệnh chỉ khác **DW11**: CQ có `IEN`/`IV`, SQ có `QPRIO`/`CQID`.
/// `check()` kiểm **cả hai** trước khi mã hoá (không có đường "tạo queue sai").
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IoQueue {
    /// Queue ID (`1..=N`; `0` là admin — bị từ chối).
    pub qid: u16,
    /// Số entry (`2..=4096`) — lệnh ghi `size - 1` (0's based).
    pub size: u16,
    /// CQ gắn với SQ (chỉ `CreateIOSQ`; `CreateIOCQ` bỏ qua).
    pub cqid: u16,
    /// Vector ngắt của CQ (chỉ `CreateIOCQ`; phải `< table_size` của MSI-X).
    pub iv: u16,
    /// Bật ngắt cho CQ (`IEN` bit 1 của `DW11`) — driver poll nên đặt `false` (`D2-275` Q5 #2).
    pub interrupts: bool,
    /// PRP1: PA vùng queue (vật lý liên tục, căn 4 KiB).
    pub prp1: u64,
}

impl IoQueue {
    /// Kiểm cấu hình **trước** khi phát `CreateIOCQ`.
    pub fn check_cq(&self) -> Result<(), ProtoError> {
        if self.qid == 0 {
            return Err(ProtoError::QueueId);
        }
        check_queue_size(self.size)?;
        if self.prp1 == 0 || !self.prp1.is_multiple_of(PAGE_BYTES as u64) {
            return Err(ProtoError::PrpAlignment);
        }
        Ok(())
    }

    /// Kiểm cấu hình **trước** khi phát `CreateIOSQ`.
    pub fn check_sq(&self) -> Result<(), ProtoError> {
        self.check_cq()?;
        if self.cqid == 0 || self.cqid == u16::MAX {
            return Err(ProtoError::CqId);
        }
        Ok(())
    }
}

/// `Identify` (admin 0x06) — `CNS` chọn trang, `PRP1` trỏ trang 4 KiB đích.
pub fn identify(cns_id: u8, nsid: u32, prp1: u64, cid: u16) -> Result<Command, ProtoError> {
    check_identify_cns(cns_id)?;
    check_identify_nsid(cns_id, nsid)?;
    if prp1 == 0 || !prp1.is_multiple_of(4) {
        return Err(ProtoError::PrpAlignment);
    }
    Ok(Command::new(admin::IDENTIFY, cid, nsid)
        .with_prp(prp1, 0)
        .with_dw10(u32::from(cns_id)))
}

/// `Create I/O Completion Queue` (admin 0x05).
///
/// `DW10 = QID | (QSIZE-1) << 16`; `DW11 = PC | IEN << 1 | IV << 16`; `PRP1` = PA vùng CQ.
/// `PC = 1` (vật lý liên tục) — vùng DMA của driver là dải khung liền.
pub fn create_iocq(queue: &IoQueue, cid: u16) -> Result<Command, ProtoError> {
    queue.check_cq()?;
    let dw10 = u32::from(queue.qid) | (u32::from(queue.size - 1) << 16);
    let mut dw11 = 1u32; // PC (Physically Contiguous)
    if queue.interrupts {
        dw11 |= 1 << 1;
    }
    dw11 |= u32::from(queue.iv) << 16;
    Ok(Command::new(admin::CREATE_IOCQ, cid, 0)
        .with_prp(queue.prp1, 0)
        .with_dw10(dw10)
        .with_dw11(dw11))
}

/// `Create I/O Submission Queue` (admin 0x01).
///
/// `DW10 = QID | (QSIZE-1) << 16`; `DW11 = PC | QPRIO << 1 | CQID << 16`; `PRP1` = PA vùng SQ.
pub fn create_iosq(queue: &IoQueue, cid: u16) -> Result<Command, ProtoError> {
    queue.check_sq()?;
    let dw10 = u32::from(queue.qid) | (u32::from(queue.size - 1) << 16);
    let dw11 = 1u32 | (u32::from(queue.cqid) << 16); // PC = 1, QPRIO = 0
    Ok(Command::new(admin::CREATE_IOSQ, cid, 0)
        .with_prp(queue.prp1, 0)
        .with_dw10(dw10)
        .with_dw11(dw11))
}

/// `Delete I/O Submission Queue` (admin 0x00) — `DW10 = QID`.
pub fn delete_iosq(qid: u16, cid: u16) -> Result<Command, ProtoError> {
    if qid == 0 {
        return Err(ProtoError::QueueId);
    }
    Ok(Command::new(admin::DELETE_IOSQ, cid, 0).with_dw10(u32::from(qid)))
}

/// `Delete I/O Completion Queue` (admin 0x04) — `DW10 = QID`.
pub fn delete_iocq(qid: u16, cid: u16) -> Result<Command, ProtoError> {
    if qid == 0 {
        return Err(ProtoError::QueueId);
    }
    Ok(Command::new(admin::DELETE_IOCQ, cid, 0).with_dw10(u32::from(qid)))
}

/// `Set Features` (admin 0x09) — `DW10 = FID`, `DW11 = giá trị`.
pub fn set_features(feature: u8, value: u32, cid: u16) -> Result<Command, ProtoError> {
    check_feature(feature)?;
    Ok(Command::new(admin::SET_FEATURES, cid, 0)
        .with_dw10(u32::from(feature))
        .with_dw11(value))
}

/// `Get Features` (admin 0x0A) — `DW10 = FID`, `DW11 = SEL (bits 10:8)`.
pub fn get_features(feature: u8, sel: u8, cid: u16) -> Result<Command, ProtoError> {
    check_feature(feature)?;
    if sel > 0x7 {
        return Err(ProtoError::FeatureId);
    }
    Ok(Command::new(admin::GET_FEATURES, cid, 0)
        .with_dw10(u32::from(feature))
        .with_dw11(u32::from(sel) << 8))
}

/// `FID` có phải cái driver dùng/kiểm được? (`Number of Queues` + `Volatile Write Cache` cho
/// flush — hai feature mà `KT-423b` cần; FID khác trả [`ProtoError::FeatureId`] thay vì đoán.)
pub const fn check_feature(feature: u8) -> Result<(), ProtoError> {
    match feature {
        fid::NUMBER_OF_QUEUES | fid::VOLATILE_WC => Ok(()),
        _ => Err(ProtoError::FeatureId),
    }
}

/// `Number of Queues` — mã hoá **0's based** cho `SetFeatures`/`GetFeatures`.
///
/// `queues` = số I/O queue **muốn** (1..=65535) ⇒ `DW11 = (queues-1) | ((queues-1) << 16)`.
pub fn number_of_queues_value(queues: u16) -> Result<u32, ProtoError> {
    if queues == 0 {
        return Err(ProtoError::QueueSize);
    }
    let zero_based = u32::from(queues - 1);
    Ok(zero_based | (zero_based << 16))
}

/// Giải mã `DW11` của `Number of Queues` thành `(NCQR, NSQR)` — **số thật** (đã +1).
pub const fn decode_number_of_queues(value: u32) -> (u16, u16) {
    (
        ((value >> 16) as u16).wrapping_add(1),
        ((value & 0xFFFF) as u16).wrapping_add(1),
    )
}

// ---------------------------------------------------------------------------------------------
// Lệnh I/O: Flush / Read / Write
// ---------------------------------------------------------------------------------------------

/// `Flush` (I/O 0x00) — không có dữ liệu, `NSID` bắt buộc.
pub fn flush(nsid: u32, cid: u16) -> Result<Command, ProtoError> {
    if nsid == 0 || nsid == u32::MAX {
        return Err(ProtoError::IdentifyNsid);
    }
    Ok(Command::new(io::FLUSH, cid, nsid))
}

/// `Read` (I/O 0x02) — `DW10..11 = SLBA`, `DW12 = NLB (0's based)`, `PRP1/PRP2` theo [`Prp`].
pub fn read(nsid: u32, slba: u64, blocks: u32, prp: Prp, cid: u16) -> Result<Command, ProtoError> {
    read_write(io::READ, nsid, slba, blocks, prp, cid)
}

/// `Write` (I/O 0x01) — bố cục như [`read`].
pub fn write(nsid: u32, slba: u64, blocks: u32, prp: Prp, cid: u16) -> Result<Command, ProtoError> {
    read_write(io::WRITE, nsid, slba, blocks, prp, cid)
}

/// Phần chung của `Read`/`Write`.
fn read_write(
    opcode: u8,
    nsid: u32,
    slba: u64,
    blocks: u32,
    prp: Prp,
    cid: u16,
) -> Result<Command, ProtoError> {
    if nsid == 0 || nsid == u32::MAX {
        return Err(ProtoError::IdentifyNsid);
    }
    if blocks == 0 || blocks > MAX_BLOCKS {
        return Err(ProtoError::BlocksOutOfRange);
    }
    let dw10 = slba as u32;
    let dw11 = (slba >> 32) as u32;
    let dw12 = blocks - 1; // NLB 0's based
    Ok(Command::new(opcode, cid, nsid)
        .with_prp(prp.prp1, prp.prp2)
        .with_dw10(dw10)
        .with_dw11(dw11)
        .with_dw12(dw12))
}

// ---------------------------------------------------------------------------------------------
// Completion (16 B)
// ---------------------------------------------------------------------------------------------

/// Một **Completion Queue Entry** 16 B.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Completion {
    /// `DW0` — kết quả lệnh (`Identify` = 0; `GetFeatures` = giá trị feature).
    pub result: u32,
    /// `DW2` — `SQHD[15:0] | SQID[31:16]`.
    pub sq: u32,
    /// `DW3` — **đúng như trên dây**: `CID[15:0] | P[16] | SF[31:17]` (NVMe Base Spec 2.0
    /// Figure 93: `DW3[15:0] = CID`, `DW3[16] = P`, `DW3[31:17] = SF`). Dạng **nội bộ** của
    /// driver vì thế **chính là** dạng dây; không có bước chuyển đổi nào.
    ///
    /// # `KT-423g-b` — sửa lại kết luận sai của `KT-423f` (đo trên QEMU `-device nvme` 11.1.3)
    ///
    /// `KT-423f` đọc completion **thành công** `DW3 = 0x0001_0000` (QEMU ghi cho `Identify
    /// Controller` `cid = 0`: `P = 1` ở bit 16, `SF = 0`) rồi kết luận **ngược** rằng dây là
    /// `CID[31:16] | SF[15:1] | P[0]` và thêm bước "chuyển đổi". Hệ quả **đo được** (`run2` của
    /// `KT-423g-b`):
    ///
    /// ```text
    /// # nvme: diag prp1=0x83402000 cq3=0x10000 sq_head=1 sq_dw0=0x6 sq_dw10=1 \
    ///          page0=0x1af41b36 nn=256
    /// # nvme: init fail err=0 name=Timeout dma_pa=0x83400000 cc=0x460001 csts=0x1 \
    ///          aqa=0x3f003f asq=0x83400000 acq=0x83401000
    /// ```
    ///
    /// Thiết bị **đã** hoàn thành lệnh đầu (`sq_dw0 = 0x6` = `Identify`, `cid = 0`; `page0` là
    /// `VID 0x1b36 | SSVID 0x1af4` của QEMU; `nn = 256`) và ghi `DW3 = 0x1_0000` = `P = 1,
    /// SF = 0, CID = 0`; nhưng bước "chuyển đổi" đọc thành `cid = 1, phase = false` ⇒ driver
    /// **không bao giờ** nhận completion đầu ⇒ `Timeout` **sai chỗ chẩn đoán**.
    ///
    /// QEMU ghi đúng đặc tả (`hw/nvme/ctrl.c`, `nvme_post_cqes`):
    /// `req->cqe.status = cpu_to_le16((req->status << 1) | cq->phase)` ở `DW3[31:16]`, còn
    /// `req->cqe.command_id` ở `DW3[15:0]`. [`Self::to_bytes`]/[`Self::parse`] vì thế chép
    /// nguyên `DW3`; hai hàm [`Self::wire_dw3`]/[`Self::from_wire_dw3`] là **đồng nhất** (giữ
    /// tên để test pin bất biến "dây = nội bộ").
    pub status: u32,
}

impl Completion {
    /// Completion thành công cho `(cid, sqid, sqhd)`.
    pub const fn success(cid: u16, sqid: u16, sqhd: u16) -> Self {
        Self::build(cid, sqid, sqhd, 0, StatusField::SUCCESS, true)
    }

    /// Completion lỗi cho `(cid, sqid, sqhd)`.
    pub const fn failure(cid: u16, sqid: u16, sqhd: u16, status: StatusField) -> Self {
        Self::build(cid, sqid, sqhd, 0, status, false)
    }

    /// Dựng đầy đủ — `phase` là bit `P` (`true` = phase 1, giá trị khởi tạo của CQ mới).
    pub const fn build(
        cid: u16,
        sqid: u16,
        sqhd: u16,
        result: u32,
        status: StatusField,
        phase: bool,
    ) -> Self {
        Self {
            result,
            sq: (sqhd as u32) | ((sqid as u32) << 16),
            status: (cid as u32) | ((phase as u32) << 16) | ((status.raw() as u32) << 17),
        }
    }

    /// Command Identifier `DW3[15:0]`.
    pub const fn cid(&self) -> u16 {
        (self.status & 0xFFFF) as u16
    }

    /// Phase Tag `DW3[16]`.
    pub const fn phase(&self) -> bool {
        (self.status >> 16) & 1 == 1
    }

    /// Status Field `DW3[31:17]`.
    pub const fn status_field(&self) -> StatusField {
        StatusField::from_raw((self.status >> 17) as u16)
    }

    /// Submission Queue Head Pointer `DW2[15:0]`.
    pub const fn sqhd(&self) -> u16 {
        (self.sq & 0xFFFF) as u16
    }

    /// Submission Queue Identifier `DW2[31:16]`.
    pub const fn sqid(&self) -> u16 {
        (self.sq >> 16) as u16
    }

    /// `true` ⇔ completion này là của `cid`, đúng phase, và **thành công**.
    pub const fn ok(&self, cid: u16) -> bool {
        self.cid() == cid && self.status_field().is_success()
    }

    /// `DW3` **trên dây** — **đồng nhất** với dạng nội bộ (`CID[15:0] | P[16] | SF[31:17]`).
    ///
    /// Không có phép đảo bit nào: đặc tả NVMe đặt `CID` ở nửa thấp và `P` ở bit 16, đúng bằng
    /// quy ước nội bộ của driver (`KT-423g-b` đo lại; xem [`Completion::status`]).
    pub const fn wire_dw3(&self) -> u32 {
        self.status
    }

    /// `DW3` **nội bộ** từ dạng trên dây — **đồng nhất**, nghịch đảo của [`Self::wire_dw3`].
    pub const fn from_wire_dw3(dw3: u32) -> u32 {
        dw3
    }

    /// Mã hoá 16 B little-endian (`DW3` = [`Self::wire_dw3`], tức `status` nguyên bản).
    pub fn to_bytes(self) -> [u8; CQ_ENTRY_BYTES] {
        let mut out = [0u8; CQ_ENTRY_BYTES];
        out[0..4].copy_from_slice(&self.result.to_le_bytes());
        out[4..8].copy_from_slice(&0u32.to_le_bytes());
        out[8..12].copy_from_slice(&self.sq.to_le_bytes());
        out[12..16].copy_from_slice(&self.wire_dw3().to_le_bytes());
        out
    }

    /// Giải mã từ **đúng** 16 B (`DW3[15:0] = CID`, `DW3[16] = P`, `DW3[31:17] = SF`).
    pub fn parse(bytes: &[u8]) -> Result<Self, ProtoError> {
        check_cq_entry(bytes)?;
        let dw3 = u32_at(bytes, 12).ok_or(ProtoError::BufferTooSmall)?;
        Ok(Self {
            result: u32_at(bytes, 0).ok_or(ProtoError::BufferTooSmall)?,
            sq: u32_at(bytes, 8).ok_or(ProtoError::BufferTooSmall)?,
            status: Self::from_wire_dw3(dw3),
        })
    }
}

// ---------------------------------------------------------------------------------------------
// Identify Controller (4 KiB)
// ---------------------------------------------------------------------------------------------

/// Các trường của **Identify Controller** mà driver dùng (phần còn lại của trang 4 KiB là
/// reserved — driver **không** đọc/ghi bừa).
///
/// Offset theo spec Figure 275: `VID=0`, `SSVID=2`, `SN=4..24`, `MN=24..64`, `FR=64..72`,
/// `MDTS=77`, `CNTLID=78`, `VER=80`, `SQES=512`, `CQES=513`, `MAXCMD=514`, `NN=516`,
/// `ONCS=520`, `FNA=524`, `VWC=525`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ControllerInfo {
    /// PCI Vendor ID.
    pub vid: u16,
    /// PCI Subsystem Vendor ID.
    pub ssvid: u16,
    /// Serial Number (ASCII, 20 B).
    pub serial: [u8; 20],
    /// Model Number (ASCII, 40 B).
    pub model: [u8; 40],
    /// Firmware Revision (ASCII, 8 B).
    pub firmware: [u8; 8],
    /// `MDTS` — `2^MDTS × MPS` là transfer tối đa; `0` = không giới hạn.
    pub mdts: u8,
    /// `CNTLID` — Controller Identifier.
    pub cntlid: u16,
    /// `VER` — phiên bản NVMe mà controller hỗ trợ.
    pub version: u32,
    /// `SQES` — `[7:4]` = `log2(cỡ entry tối đa)`, `[3:0]` = `log2(cỡ entry tối thiểu)`.
    pub sqes: u8,
    /// `CQES` — như `SQES` nhưng cho CQ.
    pub cqes: u8,
    /// `MAXCMD` — số lệnh I/O tối đa controller nhận.
    pub maxcmd: u16,
    /// `NN` — số namespace hiện có.
    pub nn: u32,
    /// `ONCS` — Optional NVM Command Support.
    pub oncs: u16,
    /// `FNA` — Format NVM Attributes.
    pub fna: u8,
    /// `VWC` — bit 0: có volatile write cache (Flush có nghĩa).
    pub vwc: u8,
}

impl ControllerInfo {
    /// Trang Identify Controller **mặc định** của một controller NVM tối thiểu (dùng cho rig giả
    /// và cho tài liệu; giá trị **không** phải số đo của thiết bị thật).
    pub const fn sample(nn: u32) -> Self {
        Self {
            vid: 0x1B36,
            ssvid: 0x1AF4,
            serial: *b"VIFAST0000000000000\0",
            model: *b"ViFast NVMe Controller                  ",
            firmware: *b"0.1.0   ",
            mdts: 5,
            cntlid: 1,
            version: 0x0002_0000,
            sqes: 0x66,
            cqes: 0x44,
            maxcmd: 1024,
            nn,
            oncs: 1 << 2,
            fna: 0,
            vwc: 1,
        }
    }

    /// Đọc từ trang 4 KiB (kiểm cỡ trước — `Err(BufferTooSmall)`).
    pub fn parse(page: &[u8]) -> Result<Self, ProtoError> {
        check_identify_page(page)?;
        let mut serial = [0u8; 20];
        let mut model = [0u8; 40];
        let mut firmware = [0u8; 8];
        serial.copy_from_slice(&page[4..24]);
        model.copy_from_slice(&page[24..64]);
        firmware.copy_from_slice(&page[64..72]);
        Ok(Self {
            vid: u16_at(page, 0).ok_or(ProtoError::BufferTooSmall)?,
            ssvid: u16_at(page, 2).ok_or(ProtoError::BufferTooSmall)?,
            serial,
            model,
            firmware,
            mdts: page[77],
            cntlid: u16_at(page, 78).ok_or(ProtoError::BufferTooSmall)?,
            version: u32_at(page, 80).ok_or(ProtoError::BufferTooSmall)?,
            sqes: page[512],
            cqes: page[513],
            maxcmd: u16_at(page, 514).ok_or(ProtoError::BufferTooSmall)?,
            nn: u32_at(page, 516).ok_or(ProtoError::BufferTooSmall)?,
            oncs: u16_at(page, 520).ok_or(ProtoError::BufferTooSmall)?,
            fna: page[524],
            vwc: page[525],
        })
    }

    /// Ghi vào trang 4 KiB: **zero toàn trang** rồi đặt đúng các trường trên.
    ///
    /// Vì sao zero: mọi byte không thuộc trường driver biết là **reserved** — "reserved phải là
    /// 0" (spec) và một trang `.bss` cũ có thể còn rác từ lần Identify trước.
    pub fn encode(&self, out: &mut [u8]) -> Result<(), ProtoError> {
        check_identify_page(out)?;
        out[..IDENTIFY_BYTES].fill(0);
        put_u16(out, 0, self.vid)?;
        put_u16(out, 2, self.ssvid)?;
        out[4..24].copy_from_slice(&self.serial);
        out[24..64].copy_from_slice(&self.model);
        out[64..72].copy_from_slice(&self.firmware);
        out[77] = self.mdts;
        put_u16(out, 78, self.cntlid)?;
        put_u32(out, 80, self.version)?;
        out[512] = self.sqes;
        out[513] = self.cqes;
        put_u16(out, 514, self.maxcmd)?;
        put_u32(out, 516, self.nn)?;
        put_u16(out, 520, self.oncs)?;
        out[524] = self.fna;
        out[525] = self.vwc;
        Ok(())
    }

    /// Transfer **tối đa** (byte) theo `MDTS` và cỡ trang `page`; `None` = không giới hạn.
    ///
    /// Spec: `MDTS = 0` ⇒ controller không báo giới hạn; ngược lại `2^MDTS × MPS`.
    pub fn max_transfer_bytes(&self, page: usize) -> Option<usize> {
        if self.mdts == 0 {
            return None;
        }
        let pages = 1usize.checked_shl(u32::from(self.mdts))?;
        page.checked_mul(pages)
    }

    /// Cỡ **entry** tối đa của SQ theo `SQES[7:4]` (`2^n` byte) — driver cần `>= 64`.
    ///
    /// *Lưu ý*: `SQES`/`CQES` mô tả **cỡ entry**, không phải số entry; số entry tối đa của queue
    /// lấy từ `CAP.MQES` ([`cap_queue_entries`]).
    pub const fn max_sq_entry_bytes(&self) -> u32 {
        1u32 << ((self.sqes >> 4) & 0x0F)
    }

    /// Cỡ **entry** tối đa của CQ theo `CQES[7:4]` (`2^n` byte) — driver cần `>= 16`.
    pub const fn max_cq_entry_bytes(&self) -> u32 {
        1u32 << ((self.cqes >> 4) & 0x0F)
    }
}

// ---------------------------------------------------------------------------------------------
// Identify Namespace (4 KiB)
// ---------------------------------------------------------------------------------------------

/// Các trường của **Identify Namespace** mà driver dùng.
///
/// Offset theo spec Figure 289: `NSZE=0` (8 B), `NCAP=8` (8 B), `NLBAF=16`, `FLBAS=17`,
/// `DLFEAT=24`, `LBAF[0] = 128` (4 B/mục: `MS[15:0]`, `DS[23:16]`, `RP[31:24]`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NamespaceInfo {
    /// `NSZE` — tổng số logical block của namespace.
    pub nsze: u64,
    /// `NCAP` — dung lượng (không tính over-provisioning).
    pub ncap: u64,
    /// `NLBAF` — số LBA format **trừ 1** (0's based).
    pub nlbaf: u8,
    /// `FLBAS[3:0]` — chỉ số LBA format đang dùng.
    pub flbas: u8,
    /// `DLFEAT` — Deallocate Logical Block Features.
    pub dlfeat: u8,
    /// Cỡ logical block (byte) = `2^DS` của `LBAF[FLBAS]`.
    pub lba_bytes: u32,
}

impl NamespaceInfo {
    /// Namespace **mẫu** cho rig giả (1 MiB, block 512 B) — không phải số đo thiết bị thật.
    pub const fn sample(blocks: u64) -> Self {
        Self {
            nsze: blocks,
            ncap: blocks,
            nlbaf: 0,
            flbas: 0,
            dlfeat: 1,
            lba_bytes: 512,
        }
    }

    /// Đọc từ trang 4 KiB (kiểm `NSZE`, `FLBAS`, `DS` — lỗi có tên).
    pub fn parse(page: &[u8]) -> Result<Self, ProtoError> {
        check_identify_page(page)?;
        let nsze = u64_at(page, 0).ok_or(ProtoError::BufferTooSmall)?;
        let ncap = u64_at(page, 8).ok_or(ProtoError::BufferTooSmall)?;
        let nlbaf = page[16];
        let flbas = page[17];
        let dlfeat = page[24];
        let format = usize::from(flbas & 0x0F);
        if format > usize::from(nlbaf) {
            return Err(ProtoError::LbaFormat);
        }
        let at = 128 + format * 4;
        let word = u32_at(page, at).ok_or(ProtoError::BufferTooSmall)?;
        let ds = (word >> 16) & 0xFF;
        if ds > 16 || nsze == 0 {
            return Err(ProtoError::LbaFormat);
        }
        Ok(Self {
            nsze,
            ncap,
            nlbaf,
            flbas,
            dlfeat,
            lba_bytes: 1u32 << ds,
        })
    }

    /// Ghi vào trang 4 KiB: zero toàn trang rồi đặt `LBAF[FLBAS]` với `DS = log2(lba_bytes)`.
    pub fn encode(&self, out: &mut [u8]) -> Result<(), ProtoError> {
        check_identify_page(out)?;
        if !self.lba_bytes.is_power_of_two() || self.lba_bytes > (1 << 16) || self.nsze == 0 {
            return Err(ProtoError::LbaFormat);
        }
        if usize::from(self.flbas & 0x0F) > usize::from(self.nlbaf) {
            return Err(ProtoError::LbaFormat);
        }
        out[..IDENTIFY_BYTES].fill(0);
        put_u64(out, 0, self.nsze)?;
        put_u64(out, 8, self.ncap)?;
        out[16] = self.nlbaf;
        out[17] = self.flbas;
        out[24] = self.dlfeat;
        let ds = self.lba_bytes.trailing_zeros();
        let format = usize::from(self.flbas & 0x0F);
        put_u32(
            out,
            128 + format * 4,
            (ds & 0xFF) << 16, // MS = 0, DS = log2(lba_bytes), RP = 0
        )?;
        Ok(())
    }

    /// Dung lượng namespace (byte).
    pub fn capacity_bytes(&self) -> u64 {
        self.nsze.saturating_mul(u64::from(self.lba_bytes))
    }
}

// ---------------------------------------------------------------------------------------------
// Thanh ghi: CAP / VS / CC / CSTS / AQA / doorbell — hàm **thuần**
// ---------------------------------------------------------------------------------------------

/// `CAP.MQES[15:0]` — số entry **0's based** lớn nhất của một queue.
pub const fn cap_mqes(cap: u64) -> u16 {
    (cap & 0xFFFF) as u16
}

/// Số entry **thật** tối đa của một queue (`MQES + 1`).
pub const fn cap_queue_entries(cap: u64) -> u16 {
    cap_mqes(cap).wrapping_add(1)
}

/// `CAP.CQR[16]` — có hỗ trợ Contiguous Queues Required.
pub const fn cap_cqr(cap: u64) -> bool {
    (cap >> 16) & 1 == 1
}

/// `CAP.TO[31:24]` — timeout của controller (đơn vị 500 ms).
pub const fn cap_timeout_ms(cap: u64) -> u32 {
    (((cap >> 24) & 0xFF) as u32) * 500
}

/// `CAP.DSTRD[35:32]` — doorbell stride (`0` = 4 B; bước = `4 << DSTRD`).
pub const fn cap_dstrd(cap: u64) -> u8 {
    ((cap >> 32) & 0xF) as u8
}

/// `CAP.NSSRS[36]` — có hỗ trợ NVM Subsystem Reset.
pub const fn cap_nssrs(cap: u64) -> bool {
    (cap >> 36) & 1 == 1
}

/// `CAP.CSS[44:37]` — command set được hỗ trợ (bit 0 = NVM).
pub const fn cap_css(cap: u64) -> u8 {
    ((cap >> 37) & 0xFF) as u8
}

/// `CAP.MPSMIN[51:48]` — `log2` cỡ trang tối thiểu (0 = 4 KiB).
pub const fn cap_mpsmin(cap: u64) -> u8 {
    ((cap >> 48) & 0xF) as u8
}

/// `CAP.MPSMAX[55:52]` — `log2` cỡ trang tối đa.
pub const fn cap_mpsmax(cap: u64) -> u8 {
    ((cap >> 52) & 0xF) as u8
}

/// Cỡ trang bộ nhớ tối thiểu (byte) từ `CAP.MPSMIN`; `None` nếu `log2` tràn `usize`.
pub const fn cap_page_bytes(cap: u64) -> Option<usize> {
    let shift = cap_mpsmin(cap) as u32 + 12;
    if shift > (usize::BITS - 1) {
        return None;
    }
    Some(1usize << shift)
}

/// Bước doorbell (byte) từ `CAP.DSTRD`: `4 << DSTRD` (`DSTRD = 0` ⇒ 4 B).
pub const fn doorbell_stride(cap: u64) -> usize {
    4usize << cap_dstrd(cap)
}

/// Offset doorbell của `(qid, cq)` trong BAR0; `None` nếu tràn `usize`.
///
/// `SQ_n tail` = `0x1000 + 2n·stride`; `CQ_n head` = `0x1000 + (2n+1)·stride`.
pub fn doorbell_offset(cap: u64, qid: u16, cq: bool) -> Option<usize> {
    let stride = doorbell_stride(cap);
    let index = (qid as usize).checked_mul(2)? + usize::from(cq);
    let offset = index.checked_mul(stride)?;
    reg::DOORBELL_BASE.checked_add(offset)
}

/// `VS[31:16]` — major version.
pub const fn vs_major(version: u32) -> u8 {
    (version >> 16) as u8
}

/// `VS[15:8]` — minor version.
pub const fn vs_minor(version: u32) -> u8 {
    (version >> 8) as u8
}

/// `VS[7:0]` — tertiary version.
pub const fn vs_tertiary(version: u32) -> u8 {
    version as u8
}

/// Giá trị `CC` để **bật** controller với `MPS = log2(page)`, `IOSQES = 6`, `IOCQES = 4`.
///
/// `CC = EN | CSS(NVM) | MPS << 7 | IOSQES << 16 | IOCQES << 20`; `SHN = 0`, `AMS = 0`.
pub fn cc_enable(page: usize, iosqes: u8, iocqes: u8) -> Result<u32, ProtoError> {
    check_page_bytes(page)?;
    if iosqes < 6 || iocqes < 4 || iosqes > 0x0F || iocqes > 0x0F {
        return Err(ProtoError::QueueSize);
    }
    Ok(reg::CC_EN | reg::CC_CSS_NVM | (u32::from(iosqes) << 16) | (u32::from(iocqes) << 20))
}

/// `CC.EN` — controller đang bật.
pub const fn cc_enabled(cc: u32) -> bool {
    cc & reg::CC_EN != 0
}

/// `CC.SHN[15:14]` — shutdown notification.
pub const fn cc_shn(cc: u32) -> u8 {
    ((cc >> 14) & 0x3) as u8
}

/// `CSTS.RDY` — controller sẵn sàng nhận lệnh.
pub const fn csts_ready(csts: u32) -> bool {
    csts & reg::CSTS_RDY != 0
}

/// `CSTS.CFS` — controller fatal status.
pub const fn csts_fatal(csts: u32) -> bool {
    csts & reg::CSTS_CFS != 0
}

/// `CSTS.SHST[3:2]` — shutdown status.
pub const fn csts_shutdown(csts: u32) -> u8 {
    ((csts >> 2) & 0x3) as u8
}

/// Giá trị `AQA` từ **số entry** của hai queue admin (`AQAS = asqs-1`, `ACQS = acqs-1`).
pub fn aqa_value(admin_sq_entries: u16, admin_cq_entries: u16) -> Result<u32, ProtoError> {
    check_queue_size(admin_sq_entries)?;
    check_queue_size(admin_cq_entries)?;
    Ok(u32::from(admin_sq_entries - 1) | (u32::from(admin_cq_entries - 1) << 16))
}

/// Số entry của Admin Submission Queue từ `AQA` (`ASQS + 1`).
pub const fn aqa_asqs_entries(aqa: u32) -> u16 {
    ((aqa & 0x0FFF) as u16).wrapping_add(1)
}

/// Số entry của Admin Completion Queue từ `AQA` (`ACQS + 1`).
pub const fn aqa_acqs_entries(aqa: u32) -> u16 {
    (((aqa >> 16) & 0x0FFF) as u16).wrapping_add(1)
}

/// Cỡ vùng **SQ** (byte) cho `entries` entry 64 B.
pub const fn sq_bytes(entries: u16) -> usize {
    entries as usize * SQ_ENTRY_BYTES
}

/// Cỡ vùng **CQ** (byte) cho `entries` entry 16 B.
pub const fn cq_bytes(entries: u16) -> usize {
    entries as usize * CQ_ENTRY_BYTES
}
