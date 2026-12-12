// SPDX-License-Identifier: MIT OR Apache-2.0
//! Kiểu dùng chung của core: `ObjType`, `KError` (19 mã sinh từ spec), `SlotRef`, `CapInfo`,
//! và `CheckFailure` cho các hàm bất biến (`no_std`, không cấp phát).

use core::fmt;

use crate::spec::{
    CNODE_BASE_BYTES, OBJ_ENDPOINT_BYTES, OBJ_NOTIFICATION_BYTES, OBJ_REPLY_BYTES,
    OBJ_SCHED_CONTEXT_BYTES, OBJ_SCHED_CONTROL_BYTES, OBJ_TCB_BYTES, SLOT_BYTES,
};

/// Danh tính object — chỉ số 1-based, **không tái dùng** (giống `Vec<Meta>` của sim).
pub type ObjId = u32;
/// Danh tính cap — **chỉ số ô 1-based + thế hệ ô** (`KT-469b`, `D2-335` mục 3).
///
/// Bố cục `u32`: `thế hệ (16 bit cao) | chỉ số ô 1-based (11 bit thấp, phủ `GENERAL_MAX_CAPS` = 1.024)`.
///
/// - **Chỉ số ô** giữ nguyên định danh 1-based của `D2-267` B2/B3: `CapId` = `1..=MAX_CAPS`
///   khi ô chưa bao giờ được tái chế ⇒ **giá trị quan sát được không đổi** (parity sim, TAP,
///   `CapInfo.cap`) — xem [`cap_new`].
/// - **Thế hệ ô** ([`crate::objmeta::Cap::gen`]) là **khoá chống ABA theo ô cap**: `CapId`
///   của một cap **đã chết** mà ô của nó được tái chế cho cap **khác** mang thế hệ **khác**
///   (ô chỉ được cấp lại khi `gen += 1`, và ô `gen == u16::MAX` **không bao giờ** được cấp
///   lại) ⇒ [`crate::Machine::cap`] từ chối `InvalidCapability` **fail-closed**, không thể
///   "trúng" cap mới.
/// - `0` là sentinel "không có cap" (chỉ số ô `0`, thế hệ `0`) — dùng cho slot trống/MDB gốc.
pub type CapId = u32;

/// Số bit **chỉ số ô** trong [`CapId`].
///
/// Mission có `MAX_CAPS = 512` (1-based ⇒ 10 bit), nhưng mô hình **General** (`KT-475b`) có
/// `GENERAL_MAX_CAPS = 1.024` ⇒ 1-based tới **1.024** cần **11 bit**. Lấy 11 cho **cả hai**
/// (miền rộng nhất), để `CapId` của General **không** cắt bit (cắt bit là alias ô cap = ABA).
pub const CAP_IDX_BITS: u32 = 11;
/// Mặt nạ **chỉ số ô** của [`CapId`].
pub const CAP_IDX_MASK: u32 = (1 << CAP_IDX_BITS) - 1;
/// Độ dịch của **thế hệ ô** trong [`CapId`] (16 bit cao).
pub const CAP_GEN_SHIFT: u32 = 16;

/// Chỉ số ô 1-based của [`CapId`] (`0` = không có cap).
#[inline]
pub const fn cap_idx(cap: CapId) -> usize {
    (cap & CAP_IDX_MASK) as usize
}

/// Thế hệ ô của [`CapId`] (`0` với `CapId` chỉ có chỉ số — trạng thái ô chưa tái chế).
#[inline]
pub const fn cap_gen_of(cap: CapId) -> u16 {
    (cap >> CAP_GEN_SHIFT) as u16
}

/// Chỉ số **0-based** của ô cap trong bảng (`None` khi `CapId == 0` — sentinel "không có cap").
///
/// Dùng cho `self.caps.get_mut(..)`: `saturating_sub(1)` của `0` là `0` sẽ **chạm ô 0** (một cap
/// thật) — fail-closed phải là `None`, không phải "ô đầu tiên".
#[inline]
pub const fn cap_slot0(cap: CapId) -> Option<usize> {
    cap_idx(cap).checked_sub(1)
}

/// Dựng [`CapId`] từ **chỉ số ô 1-based** + **thế hệ ô** ([`crate::objmeta::Cap::gen`]).
///
/// `idx == 0` ⇒ `0` (sentinel). Với ô chưa tái chế (`gen == 0`) giá trị trả về **đúng** bằng
/// chỉ số 1-based cũ ⇒ 0 đổi giá trị quan sát được của mọi kịch bản chưa cạn bảng cap.
#[inline]
pub const fn cap_new(idx: usize, gen: u16) -> CapId {
    ((gen as u32) << CAP_GEN_SHIFT) | ((idx as u32) & CAP_IDX_MASK)
}

/// Vị trí slot cap: `(cnode, slot)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SlotRef {
    /// Object CNode chứa slot.
    pub cnode: ObjId,
    /// Chỉ số slot trong CNode.
    pub slot: usize,
}

impl SlotRef {
    /// Tạo tham chiếu slot.
    pub const fn new(cnode: ObjId, slot: usize) -> Self {
        Self { cnode, slot }
    }
}

/// 16 loại object của `spec/abi.toml` `[object]` — 8 lõi + 8 reserved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ObjType {
    /// Vùng nhớ nguồn cấp object (object gốc).
    Untyped,
    /// Bảng slot cap (CSpace một cấp).
    CNode,
    /// Thread control block (KT-59 mới có trạng thái).
    Tcb,
    /// Ngân sách MCS (KT-59).
    SchedContext,
    /// Endpoint IPC (KT-60).
    Endpoint,
    /// Notification (KT-60).
    Notification,
    /// Reply (KT-60).
    Reply,
    /// SchedControl (KT-59).
    SchedControl,
    /// Không gian địa chỉ (reserved tới K3b).
    VSpace,
    /// Bảng trang (reserved).
    PageTable,
    /// Khung vật lý (reserved).
    Frame,
    /// Điều khiển IRQ (reserved).
    IrqControl,
    /// Handler IRQ (reserved).
    IrqHandler,
    /// IOSpace (reserved).
    IOSpace,
    /// VCpu (reserved).
    VCpu,
    /// PowerControl (reserved).
    PowerControl,
}

impl ObjType {
    /// Tên ổn định (gắn log/TAP, không phải ABI thứ hai).
    pub const fn name(self) -> &'static str {
        match self {
            ObjType::Untyped => "Untyped",
            ObjType::CNode => "CNode",
            ObjType::Tcb => "Tcb",
            ObjType::SchedContext => "SchedContext",
            ObjType::Endpoint => "Endpoint",
            ObjType::Notification => "Notification",
            ObjType::Reply => "Reply",
            ObjType::SchedControl => "SchedControl",
            ObjType::VSpace => "VSpace",
            ObjType::PageTable => "PageTable",
            ObjType::Frame => "Frame",
            ObjType::IrqControl => "IrqControl",
            ObjType::IrqHandler => "IrqHandler",
            ObjType::IOSpace => "IOSpace",
            ObjType::VCpu => "VCpu",
            ObjType::PowerControl => "PowerControl",
        }
    }

    /// Tra theo tên (harness/scenario; `no_std` nên so chuỗi trực tiếp).
    pub fn from_name(name: &str) -> Option<Self> {
        const ALL: [ObjType; 16] = [
            ObjType::Untyped,
            ObjType::CNode,
            ObjType::Tcb,
            ObjType::SchedContext,
            ObjType::Endpoint,
            ObjType::Notification,
            ObjType::Reply,
            ObjType::SchedControl,
            ObjType::VSpace,
            ObjType::PageTable,
            ObjType::Frame,
            ObjType::IrqControl,
            ObjType::IrqHandler,
            ObjType::IOSpace,
            ObjType::VCpu,
            ObjType::PowerControl,
        ];
        ALL.iter().copied().find(|t| t.name() == name)
    }

    /// Lõi `1..=16` của spec: 8 object gốc (`1..8`) + **3 object VM** (`VSpace` 9/`PageTable` 10/
    /// `Frame` 11 — D2-242 nhóm 9) + **2 object IRQ** (`IrqControl` 12/`IrqHandler` 13 — `KT-419`)
    /// + **`IOSpace` 14** (`KT-419b`/`D2-274` nâng `stability` lên `core` khi đã cài
    ///   `core_io.rs`/`invoke_io.rs`) + **`PowerControl` 16** (`KT-726`/`D2-362` — `SystemOff`/
    ///   `SystemReset`). Reserved còn `15` (`VCpu`).
    ///
    /// **Lưu ý**: `IrqControl`/`IOSpace` **không** được `Machine::retype` (đường mô hình) tạo —
    /// `is_core` chỉ nói "nhãn ABI là `core`", không nói "được Retype"; riêng `IOSpace` là đích
    /// `Untyped.Retype` của **động cơ VM** (`retype_vm_from_cap`), không phải của mô hình.
    ///
    /// **`KT-726`** (`D2-362`) — `PowerControl` (16) lên `core` (`SystemOff`/`SystemReset` đã
    /// cài) ⇒ không còn nằm trong nhánh loại trừ; cap của nó **chỉ** kernel dựng bằng
    /// [`crate::machine::Machine::add_kernel_object`] (KHÔNG `Untyped.Retype` — `retype` vẫn từ
    /// chối qua `fixed_size() == None`), đúng khuôn `IrqControl` (`D2-269` Q2).
    pub const fn is_core(self) -> bool {
        !matches!(self, ObjType::VCpu)
    }

    /// Cỡ cố định theo `[object_size].riscv64`; `None` nếu cỡ biến thiên (Untyped/CNode).
    pub const fn fixed_size(self) -> Option<usize> {
        match self {
            ObjType::Tcb => Some(OBJ_TCB_BYTES),
            ObjType::SchedContext => Some(OBJ_SCHED_CONTEXT_BYTES),
            ObjType::Endpoint => Some(OBJ_ENDPOINT_BYTES),
            ObjType::Notification => Some(OBJ_NOTIFICATION_BYTES),
            ObjType::Reply => Some(OBJ_REPLY_BYTES),
            ObjType::SchedControl => Some(OBJ_SCHED_CONTROL_BYTES),
            _ => None,
        }
    }

    /// Cỡ byte của CNode có `slots` slot: `cnode_base + slots * slot_bytes` (spec).
    pub const fn cnode_bytes(slots: usize) -> usize {
        CNODE_BASE_BYTES + slots * SLOT_BYTES
    }
}

/// 19 mã lỗi `spec/abi.toml` `[error]`; tên/số đọc từ `vifast_abi::ERRORS` (D2-11).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KError {
    /// Cap không tồn tại/đã chết.
    InvalidCapability,
    /// Cap trỏ sai loại object.
    WrongObjectType,
    /// Cap thiếu quyền cho thao tác.
    InsufficientRights,
    /// W^X (K3b: `Frame`, chưa port).
    WxViolation,
    /// Tham số không hợp lệ.
    InvalidArgument,
    /// Căn lề không thoả.
    Alignment,
    /// Slot đích đã có cap.
    SlotOccupied,
    /// Slot nguồn rỗng.
    SlotEmpty,
    /// Hết bộ nhớ/không đủ byte trong Untyped.
    NotEnoughMemory,
    /// Địa chỉ đã map (K3b).
    AlreadyMapped,
    /// Địa chỉ chưa map (K3b).
    NotMapped,
    /// Thiếu bảng trang (K3b).
    MissingPageTable,
    /// Còn con (K3b `Frame`/`PageTable`).
    HasChildren,
    /// Đối tượng bận (K3b IPC).
    Busy,
    /// Bị huỷ (K3b Reply).
    Cancelled,
    /// Hết hạn (K3b).
    Timeout,
    /// Thao tác không hợp lệ ở trạng thái này.
    IllegalOperation,
    /// Chưa hỗ trợ.
    NotSupported,
    /// Ngoài dải.
    RangeError,
}

impl KError {
    const fn spec_index(self) -> usize {
        match self {
            KError::InvalidCapability => 0,
            KError::WrongObjectType => 1,
            KError::InsufficientRights => 2,
            KError::WxViolation => 3,
            KError::InvalidArgument => 4,
            KError::Alignment => 5,
            KError::SlotOccupied => 6,
            KError::SlotEmpty => 7,
            KError::NotEnoughMemory => 8,
            KError::AlreadyMapped => 9,
            KError::NotMapped => 10,
            KError::MissingPageTable => 11,
            KError::HasChildren => 12,
            KError::Busy => 13,
            KError::Cancelled => 14,
            KError::Timeout => 15,
            KError::IllegalOperation => 16,
            KError::NotSupported => 17,
            KError::RangeError => 18,
        }
    }

    /// Số mã lỗi trong ABI (1..19) — sinh từ spec.
    pub const fn id(self) -> u16 {
        crate::spec::ERRORS[self.spec_index()].1
    }

    /// Tên mã lỗi — sinh từ spec.
    pub const fn name(self) -> &'static str {
        crate::spec::ERRORS[self.spec_index()].0
    }
}

/// Ảnh chụp một cap (đọc-only; không lộ cấu trúc nội bộ). Cùng trường với sim.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CapInfo {
    /// Danh tính cap.
    pub cap: CapId,
    /// Object cap trỏ tới.
    pub obj: ObjId,
    /// Loại object.
    pub ty: ObjType,
    /// Cap cha trong MDB (None = gốc).
    pub parent: Option<CapId>,
    /// Slot đang giữ cap (None = cap không nằm trong CNode).
    pub slot: Option<SlotRef>,
    /// Bốn bit quyền.
    pub rights: u8,
    /// Badge (chỉ Endpoint/Notification).
    pub badge: Option<u64>,
    /// Còn sống?
    pub alive: bool,
}

/// Lỗi của hàm bất biến (`check_caps`/`check_bytes`) — `no_std`, không cấp phát.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CheckFailure {
    /// Mô tả ngắn (ASCII/không dấu để log ổn định).
    pub what: &'static str,
    /// Đối tượng chính (cap/object/Untyped).
    pub a: u32,
    /// Đối tượng phụ (0 nếu không có).
    pub b: u32,
}

impl CheckFailure {
    /// Lỗi một đối tượng.
    pub const fn one(what: &'static str, a: u32) -> Self {
        Self { what, a, b: 0 }
    }

    /// Lỗi hai đối tượng.
    pub const fn two(what: &'static str, a: u32, b: u32) -> Self {
        Self { what, a, b }
    }
}

impl fmt::Display for CheckFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.b == 0 {
            write!(f, "{} {}", self.what, self.a)
        } else {
            write!(f, "{} {} (khac {})", self.what, self.a, self.b)
        }
    }
}
