// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-417h (`D2-266` mục 3)** — **động cơ VM chạy trực tiếp trên MỘT cây Cap/MDB** của
//! [`Machine<S, O>`] (`machine.rs`), dùng chung `Meta` (48 B) + `Cap` (32 B) + `S::Vm`
//! ([`VmTables`]) và nhận cửa phần cứng `arch: &mut impl ArchVmOps`.
//!
//! # Vì sao không phải `vm::Machine<A>`
//!
//! `vm::Machine<A>` (KT-52) mang **bảng thứ hai** (`heads` + `caps`) cho object VM: hai cây cap,
//! hai sổ object ⇒ `CNode.Revoke` trên `Untyped` chỉ dọn một nửa (review W8a **F4**: double-free
//! block bảng lá khi `teardown_vspace` chạy sau khi cap đã bị thu hồi). Lượt này định nghĩa
//! **API VM lõi** ngay trên `Machine<S, O>`:
//!
//! | Phép | Ý nghĩa |
//! |---|---|
//! | [`Machine::add_vm_untyped`] | Untyped boot: `Meta{ty=Untyped, region=Some(r)}` ↔ `vm.untypeds[u].object` |
//! | [`Machine::retype_vm`] | `Frame` / `PageTable` / `VSpace` từ cap `Untyped` (Bẫy C: `vs_idx < 255`) |
//! | [`Machine::vm_map`] / [`Machine::vm_unmap`] | `Frame.Map` / `Frame.Unmap`: VSpace tự cấp bảng trung gian |
//! | [`Machine::vm_pt_map`] / [`Machine::vm_pt_unmap`] | `PageTable.{Map,Unmap}`: bảng lá do **caller** sở hữu |
//! | [`Machine::vm_walk`] | Walk PTE phần mềm trên root của VSpace (đọc qua `arch`) |
//! | [`Machine::revoke_with_vm`] | `Revoke` **một** cây MDB: `VSpace` teardown → `PageTable`/`Frame` → `TCB`... |
//! | [`Machine::check_objmem`] | Bất biến byte/PA/W^X/mapping/cap mồ côi của bảng `S::Vm` |
//!
//! # Ba bẫy của `D2-266` mục 3
//!
//! - **A** — `Machine::retype` (`lifecycle.rs:54`) **vẫn** `NotSupported` cho `VSpace|PageTable|
//!   Frame` và `Machine::revoke` **không** đổi thân: parity L1 `vifast-sim` 400k seed và
//!   `mut-state-before-cap` giữ nguyên. Mọi thứ VM đi qua tệp này.
//! - **B** — **0 byte tăng**: một `Meta` + một cap cho mỗi object; liên kết Untyped là
//!   `Meta.region = Some(r)` (Machine) **và** `vm.untypeds[u].object = u_obj` (bảng VM) — không
//!   trường mới, không bảng thứ hai. `revoke_with_vm` đặt **cả** `regions[r]` **và**
//!   `vm.untypeds[u]` về 0 nên `teardown_vspace` không double-free.
//! - **C** — `VmObjMeta.owner: u8` dùng `VS_NONE = 255` làm sentinel; mọi `vs_idx` phải
//!   `< usize::from(VS_NONE)` (fail-closed `NotEnoughMemory`/`NoSlots`), khe 255 và chế độ
//!   `General` (1.024 object) không bao giờ trùng sentinel; `VmObjMeta` giữ **20 B**.
//!
//! Mọi hàm `no_std`, **0 `unsafe`**, **0** cấp phát động, **0** global `static`.

use vifast_pte::{
    is_canonical, walk_shape, PAGE_SIZE_BITS, PTE_EXEC, PTE_LEVELS, PTE_PPN_SHIFT, PTE_READ,
    PTE_VALID, PTE_WRITE,
};

use crate::error::{cap_idx, CapId, KError, ObjType, SlotRef};
use crate::machine::{BodyRef, Machine};
use crate::observer::CoreObserver;
use crate::spec::RIGHTS_ALL;
use crate::store::KernelStore;
use crate::vm::{
    ArchVmOps, MapFlags, VmMapping, VmObjMeta, VmTableOps, OBJ_NONE, PAGE_TABLE_BYTES,
    UNTYPED_PA_WINDOW, VS_NONE,
};

/// Cấp lá của một cỡ Frame: `12 → 0`, `21 → 1`, `30 → 2` (`None` = cỡ khác).
pub(super) fn frame_level(size_bits: u8) -> Option<u8> {
    let mut i = 0usize;
    while i < PAGE_SIZE_BITS.len() {
        if PAGE_SIZE_BITS[i] == size_bits {
            return Some(i as u8);
        }
        i += 1;
    }
    None
}

impl<S: KernelStore, O: CoreObserver> Machine<S, O> {
    // =========================================================================== Untyped boot

    /// Thêm **một** Untyped của động cơ VM: arena thật `[arena_base, arena_base+arena_bytes)`
    /// và cửa sổ PA nhãn bắt đầu ở `pa_base` (dài [`UNTYPED_PA_WINDOW`]).
    ///
    /// **Bẫy B (`D2-266` mục 3)** — liên kết **một** `Meta` (`ObjType::Untyped`,
    /// `Meta.region = Some(r)`) với `vm.untypeds[u]` (`u.object = u_obj`) ⇒ **0 byte tăng**:
    /// `Meta` (48 B), `VmTables` (7.400 B) và `Machine` (179.824 B) không đổi cỡ.
    ///
    /// Trả cap gốc (key duy nhất). `Err(NotEnoughMemory)` khi hết khe Untyped/object/cap —
    /// **nguyên tử** (không đốt khe).
    pub fn add_vm_untyped(
        &mut self,
        arena_base: u64,
        arena_bytes: u32,
        pa_base: u64,
    ) -> Result<CapId, KError> {
        if arena_bytes == 0 || arena_base & (PAGE_TABLE_BYTES as u64 - 1) != 0 {
            return Err(KError::InvalidArgument);
        }
        if pa_base.checked_add(UNTYPED_PA_WINDOW).is_none() {
            return Err(KError::InvalidArgument);
        }
        // Khe Untyped/arena/object/cap phải còn **trước** mọi thay đổi.
        if self.n_regions >= self.regions.len()
            || !self.object_slot_available()
            || !self.cap_slot_available()
        {
            return Err(KError::NotEnoughMemory);
        }
        let u = self.vm.vm_untyped_count();
        if u >= MAX_UNTYPED_SLOTS {
            return Err(KError::NotEnoughMemory);
        }
        let r = self.n_regions;
        self.regions[r] = crate::arena::Region::new(arena_base, arena_bytes as usize);
        self.n_regions += 1;
        let obj = self.push_meta(
            ObjType::Untyped,
            None,
            0,
            0,
            Some(r),
            None,
            0,
            0,
            BodyRef::NONE,
        )?;
        let obj_idx = (obj - 1) as usize;
        if !self
            .vm
            .vm_untyped_init(u, arena_base, arena_bytes, pa_base, obj_idx as u16)
        {
            // Không thể xảy ra sau các phép kiểm trên; trả lỗi thay vì trạng thái nửa vời.
            self.objects[obj_idx].alive = false;
            self.regions[r].reset();
            self.n_regions -= 1;
            return Err(KError::NotEnoughMemory);
        }
        let cap = self.push_cap(obj, ObjType::Untyped, None, RIGHTS_ALL, None);
        Ok(cap)
    }

    // ================================================================================ Retype

    /// Cấp **một** object VM (`Frame` `/` `PageTable` `/` `VSpace`) từ cap nguồn `Untyped`.
    ///
    /// Khác [`Machine::retype`] (Bẫy A — **giữ nguyên** `NotSupported` cho ba loại này để bảo
    /// toàn parity L1 `vifast-sim`), đây là đường VM thật của một cây cap/MDB duy nhất.
    ///
    /// - `Frame`: `size_bits ∈ {12, 21, 30}`, PA nhãn trong cửa sổ của Untyped (không tiêu byte
    ///   arena, không chồng PA toàn cục ⇒ `AlreadyMapped`).
    /// - `PageTable`: `size_bits` `0`/`12` ⇒ block 4 KiB zeroed từ arena của Untyped.
    /// - `VSpace`: `size_bits = 0` ⇒ root PageTable nội bộ (không cap, như K2) + VSpace nhãn ASID.
    ///
    /// Mọi lỗi **nguyên tử**: không đổi object/byte/cap nào.
    pub fn retype_vm(
        &mut self,
        arch: &mut impl ArchVmOps,
        src: SlotRef,
        ty: ObjType,
        size_bits: u32,
    ) -> Result<CapId, KError> {
        let src_cap = self.cap_at(src.cnode, src.slot)?;
        self.retype_vm_from_cap(arch, src_cap, ty, size_bits)
    }

    /// Thân [`Machine::retype_vm`] **sau** khi đã phân giải cap nguồn — dùng chung cho đường
    /// `SlotRef` (chính `retype_vm`) và đường `CapId`
    /// (`Machine::retype_vm_cap` của `KT-417i`, trong `vm/compat.rs`).
    ///
    /// Tách **thuần cơ học** (0 đổi ngữ nghĩa: cùng thứ tự kiểm, cùng mã lỗi, cùng tính
    /// nguyên tử) để hai cửa không thể lệch nhau; `retype_vm` vẫn giữ đúng chữ ký cũ.
    pub(super) fn retype_vm_from_cap(
        &mut self,
        arch: &mut impl ArchVmOps,
        src_cap: CapId,
        ty: ObjType,
        size_bits: u32,
    ) -> Result<CapId, KError> {
        let (u_obj, u, region, capacity, rights) = self.vm_untyped_cap(src_cap)?;
        match ty {
            ObjType::Frame => {
                self.retype_vm_frame(src_cap, u_obj, u, region, capacity, rights, size_bits)
            }
            ObjType::PageTable => {
                self.retype_vm_table(arch, src_cap, u_obj, u, region, capacity, rights, size_bits)
            }
            ObjType::VSpace => {
                self.retype_vm_vspace(arch, src_cap, u_obj, u, region, capacity, rights, size_bits)
            }
            // **`KT-419b`** (`D2-274` mục 1) — `IOSpace` là đích `Untyped.Retype` của **động cơ
            // VM** (không phải đường mô hình `Machine::retype` của Bẫy A). Slot bảng IOVA cấp ở
            // `IOSpace.Attach` (nên `Attach` mới có `NotEnoughMemory 9`), không ở đây.
            ObjType::IOSpace => self.retype_vm_ios(src_cap, u_obj, rights, size_bits),
            _ => Err(KError::NotSupported),
        }
    }

    /// **`KT-419b`** — cấp `IOSpace` từ cap `Untyped` (động cơ VM): object **không** tiêu byte
    /// arena/PA (không có bộ nhớ riêng — bảng IOVA 816 B nằm trong `Machine`), `body.idx =
    /// IO_SPACE_NONE` (chưa `Attach`). `size_bits` phải `0` (giống `VSpace`).
    ///
    /// Lỗi **nguyên tử**: `NotEnoughMemory` khi hết bảng object/cap; `InvalidArgument` khi
    /// `size_bits != 0`. `A3` để `EMPTY` (IOSpace không có metadata VM — `check_objmem` bỏ qua).
    fn retype_vm_ios(
        &mut self,
        src_cap: CapId,
        u_obj: usize,
        rights: u8,
        size_bits: u32,
    ) -> Result<CapId, KError> {
        if size_bits != 0 {
            return Err(KError::InvalidArgument);
        }
        // **`KT-469`** — ô chết tái chế được vẫn cấp được (free-list ngầm).
        if !self.object_slot_available() || !self.cap_slot_available() {
            return Err(KError::NotEnoughMemory);
        }
        let obj = self.push_meta(
            ObjType::IOSpace,
            Some(u_obj),
            0,
            0,
            None,
            None,
            0,
            0,
            BodyRef {
                kind: crate::objmeta::BODY_IOS_SPACE,
                idx: crate::core_io::IO_SPACE_NONE,
                alive: true,
            },
        )?;
        let cap = self.push_cap(obj, ObjType::IOSpace, Some(src_cap), rights, None);
        Ok(cap)
    }

    #[allow(clippy::too_many_arguments)]
    fn retype_vm_frame(
        &mut self,
        src_cap: CapId,
        u_obj: usize,
        u: u8,
        region: usize,
        capacity: usize,
        rights: u8,
        size_bits: u32,
    ) -> Result<CapId, KError> {
        if !(12..=30).contains(&size_bits) || frame_level(size_bits as u8).is_none() {
            return Err(KError::InvalidArgument);
        }
        let size = 1u64 << size_bits;
        // **Bẫy C** — cửa sổ PA nhãn (`D2-66`) không được trùm RAM thật.
        if size > UNTYPED_PA_WINDOW {
            return Err(KError::InvalidArgument);
        }
        // **`KT-469`** — ô chết tái chế được vẫn cấp được (free-list ngầm).
        if !self.object_slot_available() || !self.cap_slot_available() {
            return Err(KError::NotEnoughMemory);
        }
        let _ = (region, capacity);
        let off = self
            .vm
            .vm_untyped_pa_alloc(u as usize, size)
            .ok_or(KError::NotEnoughMemory)?;
        let base = self
            .vm
            .vm_untyped_pa_base(u as usize)
            .ok_or(KError::NotEnoughMemory)?;
        let pa = base + u64::from(off);
        if self.vm_frame_overlap(pa, size, OBJ_NONE) {
            let _ = self.vm.vm_untyped_pa_free(u as usize, off, size);
            return Err(KError::AlreadyMapped);
        }
        let obj = self.push_meta(
            ObjType::Frame,
            Some(u_obj),
            0,
            0,
            None,
            None,
            0,
            0,
            BodyRef::NONE,
        )?;
        let idx = (obj - 1) as usize;
        let cap = self.push_cap(obj, ObjType::Frame, Some(src_cap), rights, None);
        let mut a3 = VmObjMeta::EMPTY;
        a3.pa_off = off;
        a3.size_bits = size_bits as u8;
        a3.cap = cap_idx(cap) as u16;
        a3.owner = VS_NONE;
        self.vm.vm_set_meta(idx, a3);
        Ok(cap)
    }

    #[allow(clippy::too_many_arguments)]
    fn retype_vm_table(
        &mut self,
        arch: &mut impl ArchVmOps,
        src_cap: CapId,
        u_obj: usize,
        u: u8,
        _region: usize,
        _capacity: usize,
        rights: u8,
        size_bits: u32,
    ) -> Result<CapId, KError> {
        if size_bits != 0 && size_bits != PAGE_SIZE_BITS[0] as u32 {
            return Err(KError::InvalidArgument);
        }
        // **`KT-469`** — ô chết tái chế được vẫn cấp được (free-list ngầm).
        if !self.object_slot_available() || !self.cap_slot_available() {
            return Err(KError::NotEnoughMemory);
        }
        let off = self
            .vm
            .vm_untyped_alloc_top(u as usize, PAGE_TABLE_BYTES, PAGE_TABLE_BYTES)
            .ok_or(KError::NotEnoughMemory)?;
        let base = self
            .vm
            .vm_untyped_arena_base(u as usize)
            .ok_or(KError::NotEnoughMemory)?;
        let pa = base + u64::from(off);
        if !self.vm_zero_block(arch, pa, PAGE_TABLE_BYTES as usize) {
            let _ = self.vm_free_block(u as usize, off, PAGE_TABLE_BYTES);
            return Err(KError::RangeError);
        }
        self.vm_mirror_region(u_obj, off, PAGE_TABLE_BYTES);
        let obj = self.push_meta(
            ObjType::PageTable,
            Some(u_obj),
            off as usize,
            PAGE_TABLE_BYTES as usize,
            None,
            None,
            0,
            0,
            BodyRef::NONE,
        )?;
        let idx = (obj - 1) as usize;
        let cap = self.push_cap(obj, ObjType::PageTable, Some(src_cap), rights, None);
        let mut a3 = VmObjMeta::EMPTY;
        a3.cap = cap_idx(cap) as u16;
        a3.owner = VS_NONE;
        self.vm.vm_set_meta(idx, a3);
        Ok(cap)
    }

    #[allow(clippy::too_many_arguments)]
    fn retype_vm_vspace(
        &mut self,
        arch: &mut impl ArchVmOps,
        src_cap: CapId,
        u_obj: usize,
        u: u8,
        _region: usize,
        _capacity: usize,
        rights: u8,
        size_bits: u32,
    ) -> Result<CapId, KError> {
        if size_bits != 0 {
            return Err(KError::InvalidArgument);
        }
        // Root PT (nội bộ) + VSpace = **hai** object slot; một cap.
        //
        // **`KT-469`** — bảng đầy nhưng còn ô chết thì **vẫn** cấp được: dự đoán **đúng hai ô**
        // mà free-list ngầm sẽ cấp (`object_slot_thu_k`) thay vì giả định `n_objects + 1`.
        let Some(vs_idx) = self.object_slot_thu_k(1) else {
            return Err(KError::NotEnoughMemory);
        };
        if !self.cap_slot_available() {
            return Err(KError::NotEnoughMemory);
        }
        // **Bẫy C** — `VmObjMeta.owner: u8` dùng `VS_NONE = 255`; khe 255 **không** bao giờ là
        // VSpace (fail-closed, không để sentinel trùng chỉ số thật).
        if vs_idx >= usize::from(VS_NONE) {
            return Err(KError::NotEnoughMemory);
        }
        let asid = self.vm_free_asid()?;
        let off = self
            .vm
            .vm_untyped_alloc_top(u as usize, PAGE_TABLE_BYTES, PAGE_TABLE_BYTES)
            .ok_or(KError::NotEnoughMemory)?;
        let base = self
            .vm
            .vm_untyped_arena_base(u as usize)
            .ok_or(KError::NotEnoughMemory)?;
        let root_pa = base + u64::from(off);
        if !self.vm_zero_block(arch, root_pa, PAGE_TABLE_BYTES as usize) {
            let _ = self.vm_free_block(u as usize, off, PAGE_TABLE_BYTES);
            return Err(KError::RangeError);
        }
        self.vm_mirror_region(u_obj, off, PAGE_TABLE_BYTES);
        let root_obj = self.push_meta(
            ObjType::PageTable,
            Some(u_obj),
            off as usize,
            PAGE_TABLE_BYTES as usize,
            None,
            None,
            0,
            0,
            BodyRef::NONE,
        )?;
        let root_idx = (root_obj - 1) as usize;
        let vs_obj = self.push_meta(
            ObjType::VSpace,
            Some(u_obj),
            0,
            0,
            None,
            None,
            0,
            0,
            BodyRef::NONE,
        )?;
        let vs_slot = (vs_obj - 1) as usize;
        let cap = self.push_cap(vs_obj, ObjType::VSpace, Some(src_cap), rights, None);
        let mut root_a3 = VmObjMeta::EMPTY;
        // **`KT-448`** — **không** `as u8`: pre-check `vs_idx >= VS_NONE` ở trên + `try_from` ⇒
        // bỏ pre-check thì trả `NotEnoughMemory` có tên, không cắt bit thành VSpace khác.
        root_a3.owner = u8::try_from(vs_slot).map_err(|_| KError::NotEnoughMemory)?;
        self.vm.vm_set_meta(root_idx, root_a3);
        let mut vs_a3 = VmObjMeta::EMPTY;
        vs_a3.root = root_idx as u16;
        vs_a3.asid = asid;
        vs_a3.cap = cap_idx(cap) as u16;
        vs_a3.owner = VS_NONE;
        self.vm.vm_set_meta(vs_slot, vs_a3);
        Ok(cap)
    }

    // ================================================================================== Map

    /// `Frame.Map` — map `frame` vào `vspace` tại `va`, tự cấp bảng trung gian còn thiếu từ
    /// Untyped của VSpace (khuôn `vspace.rs::map` của `KT-52`, nay trên bảng của `Machine`).
    ///
    /// Kiểm **trước** mọi thay đổi (nguyên tử): cap/loại, `va` canonical + căn cỡ Frame, cờ hợp
    /// lệ, VA chưa map, **W^X toàn cục** (`D2-67`) và **Device toàn cục** (`KT-56`).
    pub fn vm_map(
        &mut self,
        arch: &mut impl ArchVmOps,
        vspace: CapId,
        va: u64,
        frame: CapId,
        flags: MapFlags,
    ) -> Result<(), KError> {
        let (vs_idx, root_pa, asid) = self.vm_vspace_of_cap(vspace)?;
        // **`KT-417j`** — Frame **boot** (`add_boot_frame`, `Meta.untyped == None`, PA thật ở
        // `Meta.offset`) đi **cùng** đường này: PA lấy từ **một** nguồn [`Machine::vm_frame_pa`]
        // (phủ cả Frame của Untyped lẫn Frame boot), không đọc cửa sổ Untyped.
        let (fr_idx, fr_bits, fr_u, _fr_off) = self.vm_frame_of_cap(frame)?;
        let frame_pa = self
            .vm_frame_pa(usize::from(fr_idx))
            .ok_or(KError::IllegalOperation)?;
        let level = frame_level(fr_bits).ok_or(KError::InvalidArgument)?;
        let size = 1u64 << fr_bits;
        if !flags.is_valid() {
            return Err(KError::InvalidArgument);
        }
        if !is_canonical(va) || va & (size - 1) != 0 {
            return Err(KError::Alignment);
        }
        if flags.device && flags.exec {
            return Err(KError::WxViolation);
        }
        if flags.write && flags.exec {
            return Err(KError::WxViolation);
        }
        // Cửa sổ PA của Frame 1 GiB trùm RAM thật (nhãn `D2-66`): chưa cho map tới K4/K5.
        if fr_bits == PAGE_SIZE_BITS[2] {
            return Err(KError::NotSupported);
        }
        let fr_a3 = self.vm_a3(usize::from(fr_idx));
        if flags.write && fr_a3.mapped_x > 0 {
            return Err(KError::WxViolation);
        }
        if flags.exec && fr_a3.mapped_w > 0 {
            return Err(KError::WxViolation);
        }
        if flags.exec && fr_a3.mapped_device > 0 {
            return Err(KError::WxViolation);
        }
        if flags.device && fr_a3.mapped_x > 0 {
            return Err(KError::WxViolation);
        }
        if self.vm_va_conflict(vs_idx, va, size) {
            return Err(KError::AlreadyMapped);
        }
        let (_, missing) = self.vm_missing_tables(arch, root_pa, va, level)?;
        // **Nguyên tử**: đủ slot object/cap/mapping/flush **trước** khi cấp block.
        // **`KT-469`** — ô chết tái chế được vẫn cấp được.
        if !self.object_slots_available(missing) {
            return Err(KError::NotEnoughMemory);
        }
        let map_slot = self.vm_free_mapping()?;
        if self.vm.vm_flushes() + 1 > self.vm.vm_flush_capacity() {
            return Err(KError::NotEnoughMemory);
        }
        // VSpace **boot** ([`Machine::add_boot_vspace`]) **không** có Untyped nguồn ⇒ chỉ cần
        // `table_u` khi phải cấp bảng trung gian **mới**; map vào bảng **đã có** (hoặc 1 GiB
        // không cần bảng) vẫn chạy, còn thiếu bảng thì `vm_map_install` trả `NotEnoughMemory`
        // (fail-closed, không đoán arena).
        let table_u = if missing == 0 {
            // Không cần cấp bảng mới ⇒ VSpace boot (không Untyped) vẫn map/unmap được.
            self.vm_vspace_untyped(vs_idx).ok()
        } else {
            Some(self.vm_vspace_untyped(vs_idx).map_err(|e| match e {
                // VSpace **boot** không có arena để cấp bảng trung gian ⇒ "hết tài nguyên"
                // (9), không phải lỗi cấu trúc (16) — fail-closed, không đoán arena khác.
                KError::IllegalOperation => KError::NotEnoughMemory,
                other => other,
            })?)
        };
        // Untyped dùng để **trả block bảng** khi rollback: giữ **nguyên** lựa chọn cũ (`fr_u`)
        // cho mọi Frame của Untyped — 0 đổi hành vi đường đang chạy; Frame **boot** không có
        // `fr_u` nên dùng Untyped của VSpace (đúng nguồn đã cấp block).
        let free_u = fr_u.or(table_u).unwrap_or(0);
        self.vm_map_install(
            arch, vs_idx, table_u, root_pa, asid, va, level, map_slot, fr_idx, frame_pa, flags,
            free_u, missing,
        )
    }

    /// Thân `vm_map` sau mọi phép kiểm (tách để giữ R1 ≤ 1.500 dòng của tệp).
    ///
    /// **`KT-417j`** — `table_u: Option<u8>` (VSpace **boot** không có Untyped: `None` khi
    /// `missing == 0`) và `frame_pa` (PA **thật** của Frame, cả Frame boot) thay cho
    /// `fr_u`/`fr_off` — nhờ vậy nhánh **map Frame boot** không đi qua cửa sổ Untyped nào.
    #[allow(clippy::too_many_arguments)]
    fn vm_map_install(
        &mut self,
        arch: &mut impl ArchVmOps,
        vs_idx: u8,
        table_u: Option<u8>,
        root_pa: u64,
        asid: u16,
        va: u64,
        level: u8,
        map_slot: usize,
        fr_idx: u16,
        frame_pa: u64,
        flags: MapFlags,
        free_u: u8,
        missing: usize,
    ) -> Result<(), KError> {
        let mut block_off = [0u32; PTE_LEVELS - 1];
        let mut block_pa = [0u64; PTE_LEVELS - 1];
        let mut n_block = 0usize;
        if missing > 0 {
            // Thiếu bảng trung gian mà VSpace **boot** không có Untyped ⇒ fail-closed (không
            // đoán arena, không mượn Untyped của người khác).
            let Some(table_u) = table_u else {
                return Err(KError::NotEnoughMemory);
            };
            while n_block < missing {
                let Some(off) = self.vm.vm_untyped_alloc_top(
                    table_u as usize,
                    PAGE_TABLE_BYTES,
                    PAGE_TABLE_BYTES,
                ) else {
                    self.vm_release_blocks(table_u, &block_off, n_block);
                    return Err(KError::NotEnoughMemory);
                };
                let Some(base) = self.vm.vm_untyped_arena_base(table_u as usize) else {
                    self.vm_release_blocks(table_u, &block_off, n_block);
                    return Err(KError::NotEnoughMemory);
                };
                let pa = base + u64::from(off);
                if !self.vm_zero_block(arch, pa, PAGE_TABLE_BYTES as usize) {
                    let _ = self.vm_free_block(table_u as usize, off, PAGE_TABLE_BYTES);
                    self.vm_release_blocks(table_u, &block_off, n_block);
                    return Err(KError::RangeError);
                }
                block_off[n_block] = off;
                block_pa[n_block] = pa;
                n_block += 1;
            }
        }
        let indices = walk_shape(va).indices();
        let mut table = root_pa;
        let mut used = 0usize;
        let mut written = [(0u64, 0usize); PTE_LEVELS - 1];
        let mut n_written = 0usize;
        let mut created = [0u16; PTE_LEVELS - 1];
        let mut n_created = 0usize;
        let mut fail = false;
        // **`KT-417l`** — ô PTE lá đã bị chiếm là **xung đột VA**, không phải "lỗi dải": engine
        // cũ trả `Busy` 14 cho aliasing `PageTable` (review W8a M2) và `PageTable.Map.errors`
        // của `spec/abi.toml` có `AlreadyMapped` **và** `Busy` nhưng **không** có `RangeError`;
        // gộp mọi hỏng vào `RangeError` là rò mã nội bộ ra ABI (bất biến F1).
        let mut leaf_occupied = false;
        for lvl in (level as usize + 1..PTE_LEVELS).rev() {
            let index = indices[PTE_LEVELS - 1 - lvl] as usize;
            let Some(raw) = arch.pte_load(table, index) else {
                fail = true;
                break;
            };
            if raw & PTE_VALID == 0 {
                if used >= n_block {
                    fail = true;
                    break;
                }
                let new_pa = block_pa[used];
                used += 1;
                let table_pte = ((new_pa >> 12) << PTE_PPN_SHIFT) | PTE_VALID;
                if !arch.pte_store(table, index, table_pte) {
                    fail = true;
                    break;
                }
                written[n_written] = (table, index);
                n_written += 1;
                let off = block_off[used - 1];
                let obj = self.push_meta(
                    ObjType::PageTable,
                    table_u.map(|u| self.vm_untyped_object_index(u)),
                    off as usize,
                    PAGE_TABLE_BYTES as usize,
                    None,
                    None,
                    0,
                    0,
                    BodyRef::NONE,
                )?;
                let idx = (obj - 1) as usize;
                let mut a3 = VmObjMeta::EMPTY;
                a3.owner = vs_idx;
                self.vm.vm_set_meta(idx, a3);
                created[n_created] = idx as u16;
                n_created += 1;
                table = new_pa;
            } else if raw & (PTE_READ | PTE_WRITE | PTE_EXEC) != 0 {
                fail = true;
                break;
            } else {
                table = (raw >> PTE_PPN_SHIFT) << 12;
            }
        }
        if !fail {
            let leaf_index = indices[PTE_LEVELS - 1 - level as usize] as usize;
            match arch.pte_load(table, leaf_index) {
                Some(raw) if raw & PTE_VALID != 0 => {
                    // Ô lá đã có hiệu lực: hoặc VA này đã map (lẽ ra `vm_va_conflict` bắt), hoặc
                    // **cùng một bảng lá** vừa được cài ở vùng 1 GiB khác (aliasing M2) ⇒ trùng
                    // ô PTE thứ `leaf_index`. Cả hai là xung đột VA ⇒ `AlreadyMapped` 10.
                    leaf_occupied = true;
                }
                Some(_) => {
                    // **`KT-417j`** — PTE lá lấy PA **thật** của Frame (`frame_pa`, đã phân giải
                    // ở `vm_map` qua `vm_frame_pa`) ⇒ Frame boot đi chung đường, không đọc cửa
                    // sổ Untyped nào.
                    let pte = ((frame_pa >> 12) << PTE_PPN_SHIFT) | flags.bits();
                    if !arch.pte_store(table, leaf_index, pte) {
                        fail = true;
                    } else {
                        self.vm.vm_set_mapping(
                            map_slot,
                            VmMapping {
                                live: true,
                                vspace: vs_idx,
                                frame: fr_idx,
                                va,
                                level,
                                flags,
                            },
                        );
                        let mut f = self.vm_a3(fr_idx as usize);
                        f.maps += 1;
                        if flags.write {
                            f.mapped_w += 1;
                        }
                        if flags.exec {
                            f.mapped_x += 1;
                        }
                        if flags.device {
                            f.mapped_device += 1;
                        }
                        self.vm.vm_set_meta(fr_idx as usize, f);
                        if !self.vm.vm_push_flush_page(asid, va) {
                            return Err(KError::NotEnoughMemory);
                        }
                    }
                }
                None => fail = true,
            }
        }
        if fail || leaf_occupied {
            self.vm_map_rollback(
                arch, &written, n_written, &block_off, n_block, free_u, &created, n_created,
            );
            return Err(if leaf_occupied {
                KError::AlreadyMapped
            } else {
                KError::RangeError
            });
        }
        // Block đã dùng cho bảng: nâng watermark `Region` (kế toán byte của `check_bytes`).
        // `n_block > 0` ⇒ `table_u` chắc chắn `Some` (nhánh `missing > 0` đã fail-closed ở trên).
        for off in block_off.iter().take(n_block) {
            if let Some(table_u) = table_u {
                let u_obj = self.vm_untyped_object_index(table_u);
                self.vm_mirror_region(u_obj, *off, PAGE_TABLE_BYTES);
            }
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn vm_map_rollback(
        &mut self,
        arch: &mut impl ArchVmOps,
        written: &[(u64, usize); PTE_LEVELS - 1],
        n_written: usize,
        block_off: &[u32; PTE_LEVELS - 1],
        n_block: usize,
        u: u8,
        created: &[u16; PTE_LEVELS - 1],
        n_created: usize,
    ) {
        let mut k = n_written;
        while k > 0 {
            k -= 1;
            let (table, index) = written[k];
            let _ = arch.pte_store(table, index, 0);
        }
        for off in block_off.iter().take(n_block) {
            let _ = self.vm_free_block(u as usize, *off, PAGE_TABLE_BYTES);
        }
        for slot in created.iter().take(n_created) {
            self.vm_drop_object(usize::from(*slot));
        }
    }

    /// `pt_pa` còn là bảng **mức lá** của một mapping 4 KiB **sống** trong `vspace` không — dùng
    /// cho rollback của `PageTable.Map` (giữ `owner` để `HasChildren`/`Unmap` còn đúng).
    pub(super) fn vm_pt_has_live_mapping(
        &self,
        arch: &impl ArchVmOps,
        root_pa: u64,
        pt_pa: u64,
        vs_idx: u8,
    ) -> bool {
        let mut i = 0usize;
        while i < self.vm.vm_mappings() {
            if let Some(m) = self.vm.vm_mapping(i) {
                if m.live
                    && m.vspace == vs_idx
                    && m.level == 0
                    && self.vm_leaf_table_pa(arch, root_pa, m.va) == pt_pa
                {
                    return true;
                }
            }
            i += 1;
        }
        false
    }

    /// `Frame.Unmap` — gỡ mapping tại `va` (phải tồn tại), xoá PTE, trả đếm Frame, sinh
    /// `sfence` trang.
    pub fn vm_unmap(
        &mut self,
        arch: &mut impl ArchVmOps,
        vspace: CapId,
        va: u64,
    ) -> Result<(), KError> {
        let (vs_idx, root_pa, asid) = self.vm_vspace_of_cap(vspace)?;
        let slot = self.vm_find_mapping(vs_idx, va).ok_or(KError::NotMapped)?;
        if self.vm.vm_flushes() + 1 > self.vm.vm_flush_capacity() {
            return Err(KError::NotEnoughMemory);
        }
        let map = self.vm.vm_mapping(slot).ok_or(KError::RangeError)?;
        let level = map.level;
        let _ = self.vm_missing_tables(&*arch, root_pa, va, level)?;
        let indices = walk_shape(va).indices();
        let mut table = root_pa;
        for lvl in (level + 1..PTE_LEVELS as u8).rev() {
            let index = indices[PTE_LEVELS - 1 - lvl as usize] as usize;
            let raw = arch.pte_load(table, index).ok_or(KError::RangeError)?;
            if raw & PTE_VALID == 0 {
                return Err(KError::NotMapped);
            }
            table = (raw >> PTE_PPN_SHIFT) << 12;
        }
        let leaf_index = indices[PTE_LEVELS - 1 - level as usize] as usize;
        let raw = arch.pte_load(table, leaf_index).ok_or(KError::RangeError)?;
        if raw & PTE_VALID == 0 {
            return Err(KError::NotMapped);
        }
        if !arch.pte_store(table, leaf_index, 0) {
            return Err(KError::RangeError);
        }
        let fr_idx = map.frame as usize;
        if self.vmo_alive(fr_idx) {
            let mut f = self.vm_a3(fr_idx);
            f.maps = f.maps.saturating_sub(1);
            if map.flags.write {
                f.mapped_w = f.mapped_w.saturating_sub(1);
            }
            if map.flags.exec {
                f.mapped_x = f.mapped_x.saturating_sub(1);
            }
            if map.flags.device {
                f.mapped_device = f.mapped_device.saturating_sub(1);
            }
            self.vm.vm_set_meta(fr_idx, f);
        }
        let mut m = map;
        m.live = false;
        self.vm.vm_set_mapping(slot, m);
        if !self.vm.vm_push_flush_page(asid, va) {
            return Err(KError::NotEnoughMemory);
        }
        Ok(())
    }
}

/// Chặn trên số khe Untyped của động cơ (Mission 4, General 16).
const MAX_UNTYPED_SLOTS: usize = 16;
