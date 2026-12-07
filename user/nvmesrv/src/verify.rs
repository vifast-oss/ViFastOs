// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-423g`** (`D2-275` Q5 #2, W9b-2) — **kế hoạch + kiểm chứng I/O thật** trên driver
//! [`Nvme`]: chọn `(slba, blocks, bytes)` **trước** khi phát lệnh, rồi ghi → flush → đọc lại và
//! **so từng byte** với mẫu tất định.
//!
//! # Vì sao phần này là **một tệp riêng** (không nhồi vào [`crate::dev`])
//!
//! `dev.rs` biết *cách nói chuyện với controller*; tệp này biết *cái gì đáng tin là "đã ghi
//! thật"*. Hai câu hỏi khác nhau, hai bộ ca kiểm khác nhau — và `KT-423g` phải chứng minh **cả
//! hai** trên QEMU `-device nvme`:
//!
//! ```text
//! # nvme: write lba=0 blocks=8 bytes=4096 digest=0xf01d… ok=1
//! # nvme: flush ok=1
//! # nvme: read lba=0 blocks=8 bytes=4096 sha=0xf01d… ok=1
//! # nvme: verify lba=0 bytes=4096 match=1 at=none
//! ```
//!
//! # Ba bất biến (fail-closed, `D2-53` Q11)
//!
//! 1. **Không đoán**: [`VerifyError`] là **enum có tên** cho từng bất biến bị vi phạm (không
//!    namespace, `lba` ngoài dung lượng, transfer vượt `MDTS`/`DATA_BYTES`, độ dài lẻ block, …);
//!    không biến lỗi thành `Ok` và không PANIC.
//! 2. **Đọc lại ghi đè**: trước khi `read`, đệm bị **xoá 0** — nếu thiết bị không trả byte nào
//!    (hoặc trả thiếu) thì mẫu **không thể** khớp một cách tình cờ. Đây là lỗi im lặng đắt nhất
//!    của một driver "đọc/ghi thật": đọc vào đệm còn nguyên dữ liệu vừa ghi rồi so ⇒ luôn xanh.
//! 3. **Mẫu tất định theo chỉ số**: [`fill`] sinh byte thứ `i` **chỉ** từ `(seed, i)`; nhờ vậy ca
//!    so khớp **không** cần đệm thứ hai (0 cấp phát, `no_std`) và vẫn phát hiện lệch **một** byte,
//!    báo đúng chỉ số lệch đầu tiên.
//!
//! # `digest` KHÔNG phải SHA-256
//!
//! Evidence in `digest=`/`sha=` là **FNV-1a 64 bit** ([`digest`]) trên đúng số byte đã đọc —
//! crate **không** kéo thư viện mã hoá (allowlist `D2-21`) và `sha=` của dòng evidence chỉ là
//! **tên trường** mà runner neo (`^# nvme: read … sha=… ok=1`), không phải tuyên bố về SHA-256.
//! Giá trị này đủ để chứng minh "byte đọc ra **trùng** byte đã ghi" (cùng với [`check`] so từng
//! byte — phép so mới là bằng chứng, digest là số để log đối chiếu giữa hai lần chạy).
#![forbid(unsafe_code)]

use core::fmt;

use vifast_virtio::dma::DmaPool;

use crate::bus::Regs;
use crate::dev::{Nvme, NvmeError, DATA_BYTES};
use crate::proto::{ControllerInfo, NamespaceInfo};

/// `seed` mặc định của mẫu ghi/đọc — hằng **thiết kế** (`[TK]`), không phải số đo.
pub const PATTERN_SEED: u64 = 0x9E37_79B9_7F4A_7C15;

/// Hệ số nhân FNV-1a 64 bit (hằng của thuật toán, không phải ngưỡng).
const FNV_OFFSET: u64 = 0xCBF2_9CE4_8422_2325;
/// Offset basis FNV-1a 64 bit.
const FNV_PRIME: u64 = 0x0000_0100_0000_01B3;

/// Kế hoạch một lượt I/O **đã kiểm** — mọi trường đều thoả namespace + `MDTS` + [`DATA_BYTES`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IoPlan {
    /// Logical block đầu tiên.
    pub slba: u64,
    /// Số block của lượt (≥ 1).
    pub blocks: u32,
    /// Số byte thật của lượt (`blocks × lba_bytes`).
    pub bytes: usize,
}

/// Lỗi của kế hoạch/kiểm chứng — **mỗi biến thể là một bất biến bị vi phạm** (fail-closed).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VerifyError {
    /// Lỗi của driver (MMIO/DMA/status/timeout) — giữ nguyên mã có tên của [`NvmeError`].
    Nvme(NvmeError),
    /// Controller **không** có namespace dùng được (`NSID = 0`, `NSZE = 0` hoặc `LBA = 0`).
    NoNamespace,
    /// `bytes == 0` — không có gì để ghi/đọc.
    Empty,
    /// `bytes` không phải bội số của cỡ logical block (thiết bị chỉ nhận trọn block).
    Unaligned(usize),
    /// Transfer vượt `MDTS` của controller **hoặc** [`DATA_BYTES`] của driver.
    TooLarge {
        /// Số byte xin.
        bytes: usize,
        /// Trần thật (nhỏ hơn trong hai trần).
        limit: usize,
    },
    /// `[slba, slba + blocks)` vượt `NSZE` — đọc/ghi ra ngoài dung lượng đã Identify.
    LbaOutOfRange {
        /// Block đầu.
        slba: u64,
        /// Số block.
        blocks: u32,
        /// `NSZE` đã Identify.
        nsze: u64,
    },
    /// Đọc lại **không** khớp mẫu tại chỉ số này (byte đầu tiên lệch) — dữ liệu thật đã hỏng.
    Mismatch(usize),
}

impl VerifyError {
    /// Tên ổn định để in evidence (`D2-102`: in **tên**, không in số trần).
    pub const fn name(self) -> &'static str {
        match self {
            VerifyError::Nvme(error) => error.name(),
            VerifyError::NoNamespace => "NoNamespace",
            VerifyError::Empty => "Empty",
            VerifyError::Unaligned(_) => "Unaligned",
            VerifyError::TooLarge { .. } => "TooLarge",
            VerifyError::LbaOutOfRange { .. } => "LbaOutOfRange",
            VerifyError::Mismatch(_) => "Mismatch",
        }
    }

    /// Mã ABI khi lỗi có mã (`NotSupported` 18 từ [`NvmeError::abi_code`]); `None` nếu lỗi nội bộ.
    pub const fn abi_code(self) -> Option<u64> {
        match self {
            VerifyError::Nvme(error) => error.abi_code(),
            _ => None,
        }
    }
}

impl From<NvmeError> for VerifyError {
    fn from(error: NvmeError) -> Self {
        VerifyError::Nvme(error)
    }
}

// ---------------------------------------------------------------------------------------------
// Kế hoạch
// ---------------------------------------------------------------------------------------------

/// Chọn `(slba, blocks, bytes)` cho `bytes` byte tại `slba`, kiểm **trước** mọi lệnh.
///
/// `nsid == 0` hoặc namespace rỗng ⇒ [`VerifyError::NoNamespace`] (thiếu namespace là **lỗi có
/// tên**, không phải "0 block" — `KT-423g` mục 3). Tham số `page` là cỡ trang controller
/// (`MPSMIN`, [`Nvme::page_bytes`]) vì `MDTS` tính theo **trang** (`2^MDTS × page`).
pub fn plan(
    nsid: u32,
    ns: &NamespaceInfo,
    controller: &ControllerInfo,
    page: usize,
    slba: u64,
    bytes: usize,
) -> Result<IoPlan, VerifyError> {
    if nsid == 0 || ns.nsze == 0 || ns.lba_bytes == 0 {
        return Err(VerifyError::NoNamespace);
    }
    if bytes == 0 {
        return Err(VerifyError::Empty);
    }
    let lba = ns.lba_bytes as usize;
    if !bytes.is_multiple_of(lba) {
        return Err(VerifyError::Unaligned(bytes));
    }
    // Trần thật = nhỏ hơn trong hai trần **cùng một công thức** với `Nvme::check_transfer`
    // (`MDTS` tính bằng trang, và đệm dữ liệu của driver chỉ có `DATA_BYTES`).
    let mdts = controller.max_transfer_bytes(page).unwrap_or(usize::MAX);
    let limit = mdts.min(DATA_BYTES);
    if bytes > limit {
        return Err(VerifyError::TooLarge { bytes, limit });
    }
    let blocks = u32::try_from(bytes / lba).map_err(|_| VerifyError::TooLarge { bytes, limit })?;
    let end = slba
        .checked_add(u64::from(blocks))
        .ok_or(VerifyError::LbaOutOfRange {
            slba,
            blocks,
            nsze: ns.nsze,
        })?;
    if end > ns.nsze {
        return Err(VerifyError::LbaOutOfRange {
            slba,
            blocks,
            nsze: ns.nsze,
        });
    }
    Ok(IoPlan {
        slba,
        blocks,
        bytes,
    })
}

// ---------------------------------------------------------------------------------------------
// Mẫu tất định + digest
// ---------------------------------------------------------------------------------------------

/// Byte thứ `index` của mẫu `seed` — **hàm thuần**, nên ca so khớp không cần đệm thứ hai.
///
/// Trộn kiểu `splitmix64` (3 phép nhân/xor) rồi lấy byte thấp: đủ để **mọi** cặp
/// `(index, index + 1)` khác nhau, và byte **không** trùng với mẫu "0" hay "index & 0xFF" của
/// rig cũ (một lệch `off-by-one` ở `slba` vẫn bị bắt vì mẫu của 512 B kế tiếp khác hẳn).
pub const fn byte_at(index: usize, seed: u64) -> u8 {
    let mut x = seed
        .wrapping_add((index as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15))
        .wrapping_add(0x2545_F491_4F6C_DD1D);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 31;
    x as u8
}

/// Điền mẫu `seed` vào **toàn bộ** `buf`.
pub fn fill(buf: &mut [u8], seed: u64) {
    for (index, slot) in buf.iter_mut().enumerate() {
        *slot = byte_at(index, seed);
    }
}

/// So `buf` với mẫu `seed`; `Ok(())` ⇔ **mọi** byte khớp, `Err(index)` = byte lệch **đầu tiên**.
///
/// Không dừng ở lệch đầu tiên nếu caller muốn đếm — hàm cố ý **dừng** để chỉ số trong evidence
/// là chỉ số **nhỏ nhất** (dễ tái lập, không phụ thuộc thứ tự duyệt).
pub fn check(buf: &[u8], seed: u64) -> Result<(), usize> {
    for (index, byte) in buf.iter().enumerate() {
        if *byte != byte_at(index, seed) {
            return Err(index);
        }
    }
    Ok(())
}

/// **FNV-1a 64 bit** trên `bytes` — số để log đối chiếu (xem đầu tệp: **không** phải SHA-256).
pub fn digest(bytes: &[u8]) -> u64 {
    let mut hash = FNV_OFFSET;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    hash
}

// ---------------------------------------------------------------------------------------------
// Ghi → flush → đọc lại → so từng byte
// ---------------------------------------------------------------------------------------------

/// Kết quả **đo được** của một lượt ghi/đọc/kiểm — in evidence từ đây, không chép số.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VerifyReport {
    /// Block đầu của lượt.
    pub slba: u64,
    /// Số block `write` đã nhận (giá trị driver trả, không phải số caller xin).
    pub blocks: u32,
    /// Số byte của lượt.
    pub bytes: usize,
    /// Digest **của byte đọc lại** (đã khớp mẫu) — `sha=` của dòng evidence.
    pub digest: u64,
    /// `true` ⇔ `Flush` đã phát (controller có `VWC`).
    pub flushed: bool,
}

impl VerifyReport {
    /// Dòng evidence **ghi**: `# nvme: write lba=… blocks=… bytes=… digest=… ok=1`.
    pub fn write_write_evidence<W: fmt::Write>(&self, out: &mut W) -> fmt::Result {
        writeln!(
            out,
            "# nvme: write lba={} blocks={} bytes={} digest=0x{:016x} ok=1",
            self.slba, self.blocks, self.bytes, self.digest
        )
    }

    /// Dòng evidence **đọc**: `# nvme: read lba=… blocks=… bytes=… sha=… ok=1`.
    pub fn write_read_evidence<W: fmt::Write>(&self, out: &mut W) -> fmt::Result {
        writeln!(
            out,
            "# nvme: read lba={} blocks={} bytes={} sha=0x{:016x} ok=1",
            self.slba, self.blocks, self.bytes, self.digest
        )
    }

    /// Dòng evidence **verify**: `# nvme: verify lba=… bytes=… match=1`.
    ///
    /// Chỉ in được từ một [`VerifyReport`] — mà report chỉ tồn tại khi [`check`] đã khớp **từng
    /// byte** ⇒ `match=1` không phải lời khai suông.
    pub fn write_verify_evidence<W: fmt::Write>(&self, out: &mut W) -> fmt::Result {
        writeln!(
            out,
            "# nvme: verify lba={} bytes={} match=1 at=none",
            self.slba, self.bytes
        )
    }

    /// Dòng evidence **flush** (in sau khi `Flush` thành công).
    pub fn write_flush_evidence<W: fmt::Write>(out: &mut W) -> fmt::Result {
        writeln!(out, "# nvme: flush ok=1")
    }
}

/// Ghi mẫu `seed` vào `payload` ⇒ `write` ⇒ `flush` ⇒ **xoá đệm** ⇒ `read` ⇒ `check` **từng
/// byte**.
///
/// # Vì sao xoá đệm trước khi đọc lại (bất biến 2)
///
/// Nếu driver `read` trả về sớm (thiết bị treo, completion lỗi bị nuốt), đệm còn nguyên mẫu vừa
/// ghi ⇒ `check` sẽ **xanh oan**. Xoá 0 trước khi đọc làm mọi đường "không đọc được" trở thành
/// [`VerifyError::Mismatch`] **có chỉ số** — bằng chứng không thể nhiễu.
pub fn roundtrip<R: Regs, D: DmaPool>(
    driver: &mut Nvme<R, D>,
    slba: u64,
    payload: &mut [u8],
    seed: u64,
) -> Result<VerifyReport, VerifyError> {
    // Chụp tham số **trước** khi mượn `&mut driver` cho I/O (0 cấp phát, không đọc lại giữa chừng).
    let plan = plan(
        driver.nsid(),
        &driver.namespace(),
        &driver.controller(),
        driver.page_bytes(),
        slba,
        payload.len(),
    )?;
    fill(payload, seed);
    let blocks = driver.write(plan.slba, payload)?;
    driver.flush()?;
    payload.fill(0);
    driver.read(plan.slba, plan.blocks, payload)?;
    check(payload, seed).map_err(VerifyError::Mismatch)?;
    Ok(VerifyReport {
        slba: plan.slba,
        blocks,
        bytes: plan.bytes,
        digest: digest(payload),
        flushed: true,
    })
}
