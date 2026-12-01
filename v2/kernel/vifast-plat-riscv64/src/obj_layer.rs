// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-417k` (`D2-268` mục 2)** — façade **object layer** trên **một** cây Cap/MDB của
//! [`vifast_core::Machine`].
//!
//! # Vì sao có tệp này
//!
//! `KT-417j` để lại **87** điểm gọi `aobj::layer()` — tức động cơ thứ hai
//! `vifast_core::vm::Machine<PhysmapMem>` (KT-52) — trong đường sản phẩm/runtime `riscv64` và 12
//! tệp ktest. `KT-417k` **cắt đổi nguyên tử**: mọi điểm gọi đi qua **một** cây Cap/MDB của
//! `Machine<S, O>`. `KT-417l` (`D2-269` mục 3) **xoá nốt** động cơ cũ: `vm::Machine`, module
//! bridge object "đại diện" và `static` của nó trong `obj.rs` — façade này là **cửa duy nhất**.
//!
//! Façade ở đây **không** giữ `&mut Machine` (không thể: `Machine` là `static` sau khoá
//! `IrqMcsLock` của [`crate::core_bridge`]) và **không** giữ trạng thái nào — nó là **ZST**. Mỗi
//! phương thức là **một** lượt [`core_bridge::with_machine`] + **một** [`KernelRootArchVm`] tạo
//! mới (đúng `D2-268` mục 2: "tạo mỗi lượt gọi"). Nhờ vậy:
//!
//! - **không** split-brain: byte/PTE/PA/cap chỉ có **một** chủ (cây core);
//! - **không** self-deadlock `IrqMcsLock` **miễn** điểm gọi không nằm trong `with_machine`;
//! - giữ **nguyên** hình chữ ký mà ~1.500 dòng assertion của 12 tệp ktest đang dùng
//!   (`retype`/`map`/`walk`/`protect`/`check_objmem`/`untyped_stats`/…), nên phép đo TAP **không
//!   đổi kỳ vọng** — chỉ nguồn sự thật đổi.
//!
//! # Khác biệt **có chủ đích**
//!
//! 1. **`CapId` là `CapId` của core** (`vifast_core::CapId`) — không còn bảng cap thứ hai. Mọi
//!    `ObjKind`/`ObjError`/`ObjStats`/`WalkInfo`/`UntypedStats`/`MapFlags` vẫn dùng **đúng** kiểu
//!    của `vifast_core::vm` (một nguồn), nên `use` đổi một dòng là đủ.
//! 2. **`obj::init()` dựng Untyped của object layer trong core** (`add_vm_untyped`) — xem
//!    [`crate::obj::init`].
//! 3. `cap_kind` trả [`ObjKind`] (4 loại của engine cũ); cap **không** thuộc 4 loại đó (TCB/CNode/
//!    SC/…) trả [`ObjError::WrongObjectType`] — đúng ngữ nghĩa cửa cũ, **không** đoán.
//! 4. `check_objmem` trả `ObjStats` dựng từ `check_objmem` + `obj_stats()` của core;
//!    `walked`/`orphans` = `0` vì `check_objmem` của core **không** đi lại PTE (soát cấu trúc) —
//!    phép đi PTE là `walk()` riêng, không giả số.
//! 5. Mọi lỗi core **giữ mã ABI**: [`kerr`] ánh xạ `KError` (19 mã) → `ObjError` cùng mã
//!    (`IllegalOperation` 16 — mã nội bộ **không** có biến thể ở engine cũ ⇒ `Corrupt`).
//!
//! Tệp **không** `unsafe` (D2-17 chỉ mở cho asm/CSR/MMIO ở `plat-*`; tệp này không cần), **0**
//! `unwrap`, mọi lỗi **nguyên tử** như động cơ (kiểm trước khi ghi).

use vifast_core::vm::{
    FlushRequest, FrameBudget, MapFlags, ObjCounts, ObjError, ObjKind, ObjStats, UntypedStats,
    WalkInfo,
};
use vifast_core::{CapId, KError, ObjId, ObjType};

use crate::arch_vm::KernelRootArchVm;
use crate::core_bridge;

/// **Object layer** của ảnh — ZST: mọi phương thức là **một** lượt vào core.
///
/// `Copy`/`Default` để điểm gọi giữ nguyên hình `let m = aobj::layer();` cũ (nay
/// `let m = aobj::layer();`) mà **không** giữ khoá nào giữa hai lời gọi.
#[derive(Clone, Copy, Debug, Default)]
pub struct ObjectLayer;

/// Cửa vào façade — tên mới của `aobj::layer()` (điểm gọi cũ **về 0** ở `KT-417k`).
pub fn layer() -> ObjectLayer {
    ObjectLayer
}

/// `ObjKind` (4 loại của engine cũ) → [`ObjType`] của core.
const fn obj_type(kind: ObjKind) -> ObjType {
    match kind {
        ObjKind::Frame => ObjType::Frame,
        ObjKind::PageTable => ObjType::PageTable,
        ObjKind::VSpace => ObjType::VSpace,
        ObjKind::Untyped => ObjType::Untyped,
    }
}

/// `ObjType` của core → `ObjKind`; loại **không** thuộc bốn loại VM ⇒
/// [`ObjError::WrongObjectType`] (cửa cũ chỉ có bốn loại).
const fn obj_kind(ty: ObjType) -> Option<ObjKind> {
    match ty {
        ObjType::Frame => Some(ObjKind::Frame),
        ObjType::PageTable => Some(ObjKind::PageTable),
        ObjType::VSpace => Some(ObjKind::VSpace),
        ObjType::Untyped => Some(ObjKind::Untyped),
        _ => None,
    }
}

/// `KError` (19 mã ABI, một bảng) → `ObjError` **cùng mã**. `IllegalOperation` (16) là mã **cục
/// bộ** không có biến thể tương ứng ở engine cũ ⇒ `Corrupt` (lỗi cấu trúc nội bộ, `abi_code()`
/// `None` như `Corrupt` của engine cũ); mọi mã còn lại ánh xạ 1-1 nên TAP đọc **đúng** mã.
const fn kerr(e: KError) -> ObjError {
    match e {
        KError::InvalidCapability => ObjError::InvalidCapability,
        KError::WrongObjectType => ObjError::WrongObjectType,
        KError::InsufficientRights => ObjError::InsufficientRights,
        KError::WxViolation => ObjError::WxViolation,
        KError::InvalidArgument => ObjError::InvalidArgument,
        KError::Alignment => ObjError::Alignment,
        KError::NotEnoughMemory => ObjError::NotEnoughMemory,
        KError::AlreadyMapped => ObjError::AlreadyMapped,
        KError::NotMapped => ObjError::NotMapped,
        KError::MissingPageTable => ObjError::MissingPageTable,
        KError::HasChildren => ObjError::HasChildren,
        KError::Busy => ObjError::Busy,
        KError::NotSupported => ObjError::NotSupported,
        KError::RangeError => ObjError::RangeError,
        // Các mã nội bộ còn lại (vd. `IllegalOperation` 16) — engine cũ không có biến thể tương
        // ứng; giữ nhóm "cấu trúc hỏng" thay vì bịa một mã ABI khác.
        _ => ObjError::Corrupt,
    }
}

impl ObjectLayer {
    // ------------------------------------------------------------------------------- Untyped

    /// Thêm Untyped **VM** (arena byte + cửa sổ PA nhãn) — `add_untyped` của engine cũ.
    pub fn add_untyped(
        &self,
        arena_base: u64,
        arena_bytes: u32,
        pa_base: u64,
    ) -> Result<CapId, ObjError> {
        core_bridge::with_machine(|m| {
            m.add_vm_untyped(arena_base, arena_bytes, pa_base)
                .map_err(kerr)
        })
    }

    /// `Untyped` sau `ObjId`: `(base, capacity)` arena — API chẩn đoán của engine cũ.
    pub fn untyped_arena(&self, obj: ObjId) -> Option<(u64, usize)> {
        core_bridge::with_machine(|m| m.untyped_arena(obj))
    }

    /// Watermark byte đã cấp của `Untyped` sau `ObjId`.
    pub fn untyped_used(&self, obj: ObjId) -> usize {
        core_bridge::with_machine(|m| m.untyped_used(obj))
    }

    // --------------------------------------------------------------------------------- Retype

    /// `Untyped.Retype` cho ba loại VM — `retype_vm_cap` của core (**cùng** thân với đường
    /// `SlotRef`), lỗi nguyên tử.
    pub fn retype(&self, src: CapId, kind: ObjKind, size_bits: u8) -> Result<CapId, ObjError> {
        core_bridge::with_machine(|m| {
            let mut arch = KernelRootArchVm::new();
            m.retype_vm_cap(&mut arch, src, obj_type(kind), u32::from(size_bits))
                .map_err(kerr)
        })
    }

    /// `Revoke` **một** cap: teardown cây VM (VSpace/Frame/PageTable) rồi trả byte/PA về Untyped.
    pub fn revoke(&self, cap: CapId) -> Result<(), ObjError> {
        core_bridge::with_machine(|m| {
            let mut arch = KernelRootArchVm::new();
            m.revoke_cap_with_vm(&mut arch, cap)
                .map(|_| ())
                .map_err(kerr)
        })
    }

    // ------------------------------------------------------------------------------- Mapping

    /// `Frame.Map`.
    pub fn map(
        &self,
        vspace: CapId,
        va: u64,
        frame: CapId,
        flags: MapFlags,
    ) -> Result<(), ObjError> {
        core_bridge::with_machine(|m| {
            let mut arch = KernelRootArchVm::new();
            m.vm_map(&mut arch, vspace, va, frame, flags).map_err(kerr)
        })
    }

    /// `Frame.Unmap`.
    pub fn unmap(&self, vspace: CapId, va: u64) -> Result<(), ObjError> {
        core_bridge::with_machine(|m| {
            let mut arch = KernelRootArchVm::new();
            m.vm_unmap(&mut arch, vspace, va).map_err(kerr)
        })
    }

    /// `PageTable.Map` — bảng lá do caller sở hữu.
    pub fn map_page_table(
        &self,
        pt: CapId,
        vspace: CapId,
        va: u64,
        frame: CapId,
        flags: MapFlags,
    ) -> Result<(), ObjError> {
        core_bridge::with_machine(|m| {
            let mut arch = KernelRootArchVm::new();
            m.vm_pt_map(&mut arch, pt, vspace, va, frame, flags)
                .map_err(kerr)
        })
    }

    /// `PageTable.Unmap`.
    pub fn unmap_page_table(&self, pt: CapId, vspace: CapId, va: u64) -> Result<(), ObjError> {
        core_bridge::with_machine(|m| {
            let mut arch = KernelRootArchVm::new();
            m.vm_pt_unmap(&mut arch, pt, vspace, va).map_err(kerr)
        })
    }

    /// Đổi cờ quyền của mapping đã có (W^X/Device toàn cục giữ nguyên).
    pub fn protect(&self, vspace: CapId, va: u64, flags: MapFlags) -> Result<(), ObjError> {
        core_bridge::with_machine(|m| {
            let mut arch = KernelRootArchVm::new();
            m.protect(&mut arch, vspace, va, flags).map_err(kerr)
        })
    }

    /// Walk PTE phần mềm trên root của `vspace` (một nguồn `walk` của core).
    pub fn walk(&self, vspace: CapId, va: u64) -> Result<WalkInfo, ObjError> {
        core_bridge::with_machine(|m| {
            let arch = KernelRootArchVm::new();
            m.vm_walk(&arch, vspace, va).map_err(kerr)
        })
    }

    // ------------------------------------------------------------------------------ Truy vấn

    /// Số object/cap/mapping (không kiểm bất biến).
    pub fn counts(&self) -> ObjCounts {
        core_bridge::with_machine(|m| m.counts())
    }

    /// Soát **mọi** bất biến của cây VM rồi trả ảnh chụp (như `check_objmem` của engine cũ).
    pub fn check_objmem(&self) -> Result<ObjStats, ObjError> {
        core_bridge::with_machine(|m| {
            m.check_objmem().map_err(kerr)?;
            let s = m.obj_stats();
            Ok(ObjStats {
                counts: s.counts,
                bytes_cap: s.bytes_cap,
                bytes_used: s.bytes_used,
                bytes_free: s.bytes_free,
                // `check_objmem` của core soát **cấu trúc** (không đi lại PTE) ⇒ hai trường của
                // engine cũ (đi PTE/đếm mồ côi) không có nguồn tương ứng; để `0`, không giả số.
                walked: 0,
                orphans: 0,
            })
        })
    }

    /// `true` ⇔ cây sạch (`check_objmem` ĐẠT).
    pub fn healthy(&self) -> bool {
        core_bridge::with_machine(|m| m.check_objmem().is_ok())
    }

    /// Loại cap (4 loại VM của engine cũ; loại khác ⇒ `WrongObjectType`).
    pub fn cap_kind(&self, cap: CapId) -> Result<ObjKind, ObjError> {
        core_bridge::with_machine(|m| {
            let ty = m.cap_kind(cap).map_err(kerr)?;
            obj_kind(ty).ok_or(ObjError::WrongObjectType)
        })
    }

    /// Danh tính object **không tái dùng** của object sau cap (`ObjId` của core).
    pub fn cap_key(&self, cap: CapId) -> Result<u32, ObjError> {
        core_bridge::with_machine(|m| m.cap_key(cap).map_err(kerr))
    }

    /// PA **thật** của `Frame` (một nguồn `frame_pa` cho Frame Untyped + Frame boot).
    pub fn frame_pa(&self, cap: CapId) -> Result<u64, ObjError> {
        core_bridge::with_machine(|m| m.frame_pa(cap).map_err(kerr))
    }

    /// `size_bits` của `Frame` (`12`/`21`/`30`).
    pub fn frame_size_bits(&self, cap: CapId) -> Result<u8, ObjError> {
        core_bridge::with_machine(|m| m.frame_size_bits(cap).map_err(kerr))
    }

    /// PA root PageTable của `VSpace`.
    pub fn vspace_root_pa(&self, cap: CapId) -> Result<u64, ObjError> {
        core_bridge::with_machine(|m| m.vspace_root_pa(cap).map_err(kerr))
    }

    /// ASID **nhãn** của `VSpace` (`0` là không hợp lệ).
    pub fn vspace_asid(&self, cap: CapId) -> Result<u16, ObjError> {
        core_bridge::with_machine(|m| m.vspace_asid(cap).map_err(kerr))
    }

    /// `(maps, mapped_w, mapped_x)` của `Frame`.
    pub fn frame_counts(&self, cap: CapId) -> Result<(u16, u16, u16), ObjError> {
        core_bridge::with_machine(|m| m.frame_counts(cap).map_err(kerr))
    }

    /// Số mapping **Device** sống trên `Frame` (bất biến toàn cục D2-67).
    pub fn frame_device(&self, cap: CapId) -> Result<u16, ObjError> {
        core_bridge::with_machine(|m| m.frame_device(cap).map_err(kerr))
    }

    /// Thống kê byte/PA của một Untyped sau cap.
    pub fn untyped_stats(&self, cap: CapId) -> Result<UntypedStats, ObjError> {
        core_bridge::with_machine(|m| m.untyped_stats(cap).map_err(kerr))
    }

    /// Ảnh chụp cửa sổ PA của Untyped sau cap.
    pub fn frame_budget(&self, cap: CapId) -> Result<FrameBudget, ObjError> {
        core_bridge::with_machine(|m| m.frame_budget(cap).map_err(kerr))
    }

    /// Số object đang sống của cây.
    pub fn object_count(&self) -> usize {
        core_bridge::with_machine(|m| m.object_count())
    }

    /// Số cap đang sống của cây.
    pub fn live_cap_count(&self) -> usize {
        core_bridge::with_machine(|m| m.live_cap_count())
    }

    // -------------------------------------------------------------------------- Bộ nhớ vật lý

    /// Đọc 8 B tại `pa` (qua `physmap`, 0 `unsafe` ở core).
    pub fn read_phys_u64(&self, pa: u64) -> Option<u64> {
        core_bridge::with_machine(|m| {
            let arch = KernelRootArchVm::new();
            m.read_phys_u64(&arch, pa)
        })
    }

    /// Ghi 8 B tại `pa`; `false` khi PA ngoài cửa sổ physmap.
    pub fn write_phys_u64(&self, pa: u64, value: u64) -> bool {
        core_bridge::with_machine(|m| {
            let mut arch = KernelRootArchVm::new();
            m.write_phys_u64(&mut arch, pa, value)
        })
    }

    // ------------------------------------------------------------------------------ TLB flush

    /// Số yêu cầu xả TLB **đang chờ**.
    pub fn pending_flushes(&self) -> usize {
        core_bridge::with_machine(|m| m.pending_flushes())
    }

    /// Thi hành mọi yêu cầu xả TLB đang chờ bằng `sfence.vma` thật rồi xoá hàng.
    pub fn flush_pending(&self) -> usize {
        core_bridge::with_machine(|m| {
            let mut arch = KernelRootArchVm::new();
            m.flush_pending(&mut arch)
        })
    }

    /// Rút **toàn bộ** hàng flush qua callback rồi xoá hàng (ngữ nghĩa `drain_flushes` cũ).
    pub fn drain_flushes(&self, mut f: impl FnMut(FlushRequest)) -> usize {
        // **`KT-417k`** — rút hàng đợi **trong** khoá rồi gọi callback **sau** khi nhả khoá:
        // callback của TAP 59 gọi `core_bridge::with_machine(|m| m.tlb_flush(..))`, nên gọi nó
        // trong khoá là **tự deadlock** (`IrqMcsLock` không re-entrant, D2-238).
        let mut buf = [FlushRequest::All; 16];
        let n = core_bridge::with_machine(|m| m.take_flushes(&mut buf));
        for req in buf.iter().take(n) {
            f(*req);
        }
        n
    }
}
