// SPDX-License-Identifier: Apache-2.0 OR MIT
//! **KT-417h (`D2-266` mục 3), phần 2** — `PageTable.{Map,Unmap}`, `walk`, `Revoke` một cây MDB và
//! bất biến `check_objmem` của động cơ VM trên [`Machine<S, O>`](crate::machine::Machine).
//!
//! Tách khỏi `vm/single.rs` để giữ **R1** (≤ 1.500 dòng/tệp) khi thêm thân `teardown_vspace` +
//! `check_objmem`; cả hai tệp cùng một `impl<S: KernelStore, O: CoreObserver> Machine<S, O>` nên
//! không có kiểu/trạng thái thứ hai. Header đầy đủ (ba bẫy `D2-266` mục 3) ở `vm/single.rs`.

use vifast_pte::{
    is_canonical, walk_shape, PAGE_SIZE_BITS, PTE_EXEC, PTE_LEVELS, PTE_PPN_SHIFT, PTE_READ,
    PTE_VALID, PTE_WRITE,
};

use super::single::frame_level;
use crate::error::{CapId, KError, ObjId, ObjType};
use crate::machine::{BodyRef, Machine};
use crate::observer::CoreObserver;
use crate::spec::RIGHT_WRITE;
use crate::store::KernelStore;
use crate::vm::{
    ArchVmOps, MapFlags, VmObjMeta, VmTableOps, WalkInfo, CAP_NONE, OBJ_NONE, PAGE_TABLE_BYTES,
    UNTYPED_PA_WINDOW, VS_NONE,
};

/// Phần **vừa đổi** của `install_leaf_table` — rollback đúng chỗ, không tháo bảng có sẵn.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum LeafInstall {
    /// Bảng đã đứng sẵn ở mức lá từ trước lời gọi (không có gì để rollback).
    Already,
    /// Vừa nối entry của bảng mức 1 **có sẵn** trỏ tới bảng lá.
    Linked,
    /// Vừa cấp **bảng mức 1** mới (`slot` + `off` + `untyped`).
    Created {
        /// Slot object của bảng mức 1 vừa cấp (0-based).
        slot: u16,
        /// Offset block trong Untyped của VSpace.
        off: u32,
        /// Untyped đã cấp block.
        untyped: u8,
    },
}

impl<S: KernelStore, O: CoreObserver> Machine<S, O> {
    // ======================================================== PageTable.{Map,Unmap} (KT-417d)

    /// `PageTable.Map` — cài **bảng trang 4 KiB do cap `pt` sở hữu** làm bảng **mức lá** cho
    /// `va` trong `vspace`, rồi map `frame` **bằng chính bảng đó**.
    ///
    /// Khác [`Machine::vm_map`] ở **chủ sở hữu bảng**: ở đây bảng lá là object **của caller**
    /// (mở đường cấp quyền sở hữu bảng cho pager userland Chặng 3); bảng mức 1 (cha) vẫn do
    /// VSpace cấp nếu thiếu và bị thu hồi cùng VSpace (`owner`). Map hỏng ⇒ **tháo đúng phần vừa
    /// cài** (không để bảng mồ côi).
    pub fn vm_pt_map(
        &mut self,
        arch: &mut impl ArchVmOps,
        pt: CapId,
        vspace: CapId,
        va: u64,
        frame: CapId,
        flags: MapFlags,
    ) -> Result<(), KError> {
        let (vs_idx, root_pa, _asid) = self.vm_vspace_of_cap(vspace)?;
        let pt_idx = self.vm_cap_obj(pt, ObjType::PageTable)?;
        if self.vmo_len(pt_idx) != PAGE_TABLE_BYTES as usize {
            return Err(KError::WrongObjectType);
        }
        let pt_a3 = self.vm_a3(pt_idx);
        if pt_a3.owner != VS_NONE && pt_a3.owner != vs_idx {
            return Err(KError::Busy);
        }
        if !flags.is_valid() {
            return Err(KError::InvalidArgument);
        }
        if !is_canonical(va) || va & (PAGE_TABLE_BYTES as u64 - 1) != 0 {
            return Err(KError::Alignment);
        }
        if flags.device && flags.exec {
            return Err(KError::WxViolation);
        }
        if flags.write && flags.exec {
            return Err(KError::WxViolation);
        }
        // **`KT-417j`** — `vm_frame_of_cap` phủ **cả** Frame boot (B4) ⇒ `PageTable.Map` nhận
        // Frame boot (IPC buffer trang kernel tĩnh/MMIO) như Frame thường; `vm_map` bên dưới đọc
        // PA qua **một** nguồn (`vm_frame_pa`), không qua cửa sổ Untyped.
        let (fr_idx, fr_bits, _, _) = self.vm_frame_of_cap(frame)?;
        if fr_bits != PAGE_SIZE_BITS[0] {
            // F2 (review W8a): chỉ lá 4 KiB do caller sở hữu; lá lớn vẫn đi `Frame.Map`.
            return Err(KError::NotSupported);
        }
        let _ = fr_idx;
        let installed = self.vm_install_leaf_table(arch, vs_idx, root_pa, va, pt_idx)?;
        match self.vm_map(arch, vspace, va, frame, flags) {
            Ok(()) => Ok(()),
            Err(e) => {
                let _ = self.vm_rollback_leaf_table(arch, vs_idx, root_pa, va, pt_idx, installed);
                Err(e)
            }
        }
    }

    /// `PageTable.Unmap` — gỡ lá 4 KiB tại `va` **qua bảng `pt`**; bảng sai/chưa cài ⇒
    /// `MissingPageTable`, chưa map ⇒ `NotMapped`.
    pub fn vm_pt_unmap(
        &mut self,
        arch: &mut impl ArchVmOps,
        pt: CapId,
        vspace: CapId,
        va: u64,
    ) -> Result<(), KError> {
        let (vs_idx, root_pa, _asid) = self.vm_vspace_of_cap(vspace)?;
        let pt_idx = self.vm_cap_obj(pt, ObjType::PageTable)?;
        let pt_a3 = self.vm_a3(pt_idx);
        if pt_a3.owner != vs_idx {
            return Err(KError::InvalidCapability);
        }
        if !is_canonical(va) || va & (PAGE_TABLE_BYTES as u64 - 1) != 0 {
            return Err(KError::Alignment);
        }
        let (_, missing) = match self.vm_missing_tables(&*arch, root_pa, va, 0) {
            Ok(v) => v,
            Err(KError::AlreadyMapped) => return Err(KError::NotMapped),
            Err(e) => return Err(e),
        };
        if missing != 0 {
            return Err(KError::MissingPageTable);
        }
        if self.vm_leaf_table_pa(arch, root_pa, va) != self.vm_obj_pa(pt_idx) {
            return Err(KError::MissingPageTable);
        }
        let slot = self.vm_find_mapping(vs_idx, va).ok_or(KError::NotMapped)?;
        if self.vm.vm_mapping(slot).map(|m| m.level) != Some(0) {
            return Err(KError::NotMapped);
        }
        self.vm_unmap(arch, vspace, va)
    }

    // ================================================================================= Walk

    /// Walk PTE phần mềm trên root của `vspace` — mọi truy cập PTE đi qua `arch` (`PhysMem`).
    pub fn vm_walk(
        &self,
        arch: &impl ArchVmOps,
        vspace: CapId,
        va: u64,
    ) -> Result<WalkInfo, KError> {
        let (_, root_pa, _) = self.vm_vspace_of_cap(vspace)?;
        let indices = walk_shape(va).indices();
        let mut table = root_pa;
        for level in (0..PTE_LEVELS).rev() {
            let index = indices[PTE_LEVELS - 1 - level] as usize;
            let raw = arch.pte_load(table, index).ok_or(KError::RangeError)?;
            if raw & PTE_VALID == 0 {
                return Ok(WalkInfo {
                    valid: false,
                    leaf: false,
                    level: level as u8,
                    phys: 0,
                    raw,
                });
            }
            if raw & (PTE_READ | PTE_WRITE | PTE_EXEC) != 0 {
                return Ok(WalkInfo {
                    valid: true,
                    leaf: true,
                    level: level as u8,
                    phys: (raw >> PTE_PPN_SHIFT) << 12,
                    raw,
                });
            }
            if level == 0 {
                return Ok(WalkInfo {
                    valid: true,
                    leaf: false,
                    level: 0,
                    phys: 0,
                    raw,
                });
            }
            table = (raw >> PTE_PPN_SHIFT) << 12;
        }
        Err(KError::RangeError)
    }

    // =============================================================================== Revoke

    /// `Revoke` **một** cây MDB trên một cây cap duy nhất: teardown **mọi** `VSpace` trong cây
    /// Untyped (gỡ mapping, trả block bảng, xả TLB qua `arch`), rồi trả `PageTable`/`Frame`, rồi
    /// để phần còn lại (`TCB`/`CNode`/`Endpoint`/…) cho [`Machine::revoke_children`].
    ///
    /// **Bẫy B** — sau khi xong: `regions[r]` **và** `vm.untypeds[u]` cùng về 0 ⇒ lần thu hồi sau
    /// không double-free (`F4`). **Bẫy A** — `Machine::revoke` (API cũ) **không** bị sửa; đây là
    /// cửa mới cho đường VM.
    ///
    /// Trả số cap con bị xoá (như [`Machine::revoke`]).
    pub fn revoke_with_vm(
        &mut self,
        arch: &mut impl ArchVmOps,
        cnode: ObjId,
        slot: Option<usize>,
    ) -> Result<usize, KError> {
        // Cùng cửa body CNode như `Machine::revoke` (D2-83/KT-58).
        let n = {
            let m = self.meta(cnode)?;
            if !m.alive {
                return Err(KError::InvalidCapability);
            }
            if m.ty != ObjType::CNode {
                return Err(KError::WrongObjectType);
            }
            m.slot_len
        };
        match slot {
            Some(s) => {
                if s >= n {
                    return Err(KError::RangeError);
                }
                match self.cnode_slot(cnode, s)? {
                    None => Err(KError::SlotEmpty),
                    Some(cap) => {
                        if !self.cap(cap)?.alive() {
                            return Ok(0);
                        }
                        self.revoke_one_with_vm(arch, cap)
                    }
                }
            }
            None => {
                let mut deleted = 0usize;
                for s in 0..n {
                    if let Some(cap) = self.cnode_slot(cnode, s)? {
                        if self.cap(cap)?.alive() {
                            deleted += self.revoke_one_with_vm(arch, cap)?;
                        }
                    }
                }
                Ok(deleted)
            }
        }
    }

    /// Một cap gốc khi `CNode.Revoke`:
    ///
    /// - **Untyped** ⇒ `revoke_vm_tree` (teardown VSpace/PT/Frame của cả cây) rồi
    ///   `revoke_children` — **giữ cap gốc** (`§4.2`, `KT-417h`).
    /// - **Frame/PageTable/VSpace** ⇒ **chỉ** `revoke_children`: giữ cap gốc **và** object.
    ///
    /// **`KT-417k`** — bản `KT-417j` của nhánh thứ hai còn `revoke_vm_tree` + `vm_kill_cap(root)`,
    /// tức `Revoke` **giết luôn cap gốc**. Điều đó **lệch** đường mô hình (`Machine::revoke`, chỉ
    /// xoá cây con) và làm hỏng chương trình KT-68 (`capa_client`: `Revoke(slot)` rồi
    /// `Delete(slot)` phải trả `0`, đo được `SlotEmpty` trước bản vá ⇒ TAP 20–24 đỏ). Ngữ nghĩa
    /// đúng: `Revoke` = cấp con; teardown object thuộc `Delete` cap **cuối** /
    /// `revoke_cap_with_vm` của nền tảng (D2-83), không thuộc `Revoke`.
    pub(super) fn revoke_one_with_vm(
        &mut self,
        arch: &mut impl ArchVmOps,
        root: CapId,
    ) -> Result<usize, KError> {
        let root_ty = self.cap(root)?.ty;
        if root_ty == ObjType::Untyped {
            self.revoke_vm_tree(arch, root)?;
            return self.revoke_children(root);
        }
        if root_ty == ObjType::Frame {
            // **`KT-417k`** — riêng **Frame**: `CNode.Revoke` chỉ xoá **cây con**, giữ cap gốc +
            // Frame (như `Machine::revoke` đường mô hình). Chương trình KT-68 dựa vào đúng ngữ
            // nghĩa này (`Revoke(slot)` rồi `Delete(slot)` phải trả `0`); Frame không cần
            // `arch` để giải phóng nên không có lý do teardown ở đây (`Delete` cap cuối /
            // `revoke_cap_with_vm` của nền tảng mới trả object — D2-83).
            return self.revoke_children(root);
        }
        // **VSpace/PageTable**: teardown **cần arch** (trả bảng trang) ⇒ thực hiện ngay tại
        // `Revoke`, rồi giết cap gốc — đúng `F4`/`KT-417h` (`teardown_vspace_khong_double_free`).
        //
        // **`C3` (review đối kháng) — NGUYÊN TỬ**: kiểm **khả năng teardown** (hàng flush cho
        // `sfence` của VSpace) **trước** khi xoá bất kỳ cap con nào; nếu để `revoke_children`
        // chạy trước thì một `NotEnoughMemory` ở `revoke_vm_tree` để lại cây đã mất con mà cap
        // gốc vẫn sống (nửa vời). `revoke_vm_tree` giữ nguyên kiểm của nó (fail-closed lần hai).
        if root_ty == ObjType::VSpace
            && self.vmo_alive(self.object_index(self.cap(root)?.obj)?)
            && self.vm.vm_flushes() + 1 > self.vm.vm_flush_capacity()
        {
            return Err(KError::NotEnoughMemory);
        }
        let deleted = self.revoke_children(root)?;
        self.revoke_vm_tree(arch, root)?;
        self.vm_kill_cap(root as u16);
        Ok(deleted)
    }

    /// Phần **VM** của `Revoke` cho cap gốc `root`: teardown `VSpace` → trả `PageTable`/`Frame` →
    /// reset Untyped (arena + cửa sổ PA). Chạy **trước** `revoke_children` để còn đọc được
    /// metadata (offset/root/asid) của object sắp chết; idempotent (gọi lại không double-free).
    pub fn revoke_vm_tree(&mut self, arch: &mut impl ArchVmOps, root: CapId) -> Result<(), KError> {
        let root_ty = self.cap(root)?.ty;
        let root_obj = self.cap(root)?.obj;
        let idx = self.object_index(root_obj)?;
        // VSpace/Frame/PageTable đứng riêng (không phải Untyped): teardown đúng object ấy.
        match root_ty {
            ObjType::VSpace => {
                if self.vmo_alive(idx) {
                    let (vs_idx, _, asid) = self.vm_vspace_of_index(idx)?;
                    if self.vm.vm_flushes() + 1 > self.vm.vm_flush_capacity() {
                        return Err(KError::NotEnoughMemory);
                    }
                    self.vm_teardown_vspace(arch, vs_idx, asid)?;
                    // Bảng lá do caller sở hữu (`PageTable` cap) chết cùng VSpace ⇒ cap của nó
                    // phải chết theo: cap còn sống **không** bao giờ trỏ object chết.
                    self.vm_kill_orphan_caps();
                }
                return Ok(());
            }
            ObjType::Frame => {
                if self.vmo_alive(idx) {
                    self.vm_free_frame(idx)?;
                }
                return Ok(());
            }
            ObjType::PageTable => {
                if self.vmo_alive(idx) {
                    self.vm_free_table(idx)?;
                }
                return Ok(());
            }
            ObjType::Untyped => {}
            _ => return Ok(()),
        }
        let u_obj = idx;
        let Some(u) = self.vm_untyped_index(u_obj) else {
            return Ok(());
        };
        // **Nguyên tử**: hàng flush phải đủ cho mọi VSpace trong cây.
        let mut n_vs = 0usize;
        let mut i = 0usize;
        while i < self.n_objects {
            if self.vmo_alive(i)
                && self.objects[i].ty == ObjType::VSpace
                && self.objects[i].untyped.map(usize::from) == Some(u_obj)
            {
                n_vs += 1;
            }
            i += 1;
        }
        if self.vm.vm_flushes() + n_vs > self.vm.vm_flush_capacity() {
            return Err(KError::NotEnoughMemory);
        }
        // Frame của Untyped này còn mapping từ VSpace **khác** ⇒ từ chối trước mọi thay đổi.
        let mut i = 0usize;
        while i < self.n_objects {
            if self.vmo_alive(i)
                && self.objects[i].ty == ObjType::Frame
                && self.objects[i].untyped.map(usize::from) == Some(u_obj)
            {
                let mut k = 0usize;
                while k < self.vm.vm_mappings() {
                    let Some(map) = self.vm.vm_mapping(k) else {
                        break;
                    };
                    if map.live && map.frame as usize == i {
                        let vs = map.vspace as usize;
                        let same = self.vmo_alive(vs)
                            && self.objects[vs].ty == ObjType::VSpace
                            && self.objects[vs].untyped.map(usize::from) == Some(u_obj);
                        if !same {
                            return Err(KError::HasChildren);
                        }
                    }
                    k += 1;
                }
            }
            i += 1;
        }
        // VSpace trước (gỡ mapping + trả bảng con), rồi PageTable/Frame rời.
        let mut i = 0usize;
        while i < self.n_objects {
            if self.vmo_alive(i)
                && self.objects[i].ty == ObjType::VSpace
                && self.objects[i].untyped.map(usize::from) == Some(u_obj)
                && i < usize::from(VS_NONE)
            {
                let (vs_idx, _, asid) = self.vm_vspace_of_index(i)?;
                self.vm_teardown_vspace(arch, vs_idx, asid)?;
            }
            i += 1;
        }
        let mut i = 0usize;
        while i < self.n_objects {
            if self.vmo_alive(i) && self.objects[i].untyped.map(usize::from) == Some(u_obj) {
                match self.objects[i].ty {
                    ObjType::PageTable => {
                        if self.vm_a3(i).owner == VS_NONE {
                            self.vm_free_table(i)?;
                        }
                    }
                    ObjType::Frame if self.vm_a3(i).maps == 0 => {
                        self.vm_free_frame(i)?;
                    }
                    _ => {}
                }
            }
            i += 1;
        }
        // Reset Untyped: arena + cửa sổ PA + **Region** của Machine (Bẫy B).
        self.vm.vm_untyped_reset(usize::from(u));
        if let Some(r) = self.objects[u_obj].region {
            self.regions[usize::from(r)].reset();
        }
        // **`KT-417k`** — mirror `Region.cursor` theo watermark vừa reset (một sổ byte).
        self.vm_sync_region(usize::from(u));
        Ok(())
    }

    pub(super) fn vm_teardown_vspace(
        &mut self,
        arch: &mut impl ArchVmOps,
        vs_idx: u8,
        asid: u16,
    ) -> Result<(), KError> {
        let mut i = 0usize;
        while i < self.vm.vm_mappings() {
            let Some(map) = self.vm.vm_mapping(i) else {
                break;
            };
            if map.live && map.vspace == vs_idx {
                let fr = map.frame as usize;
                if self.vmo_alive(fr) {
                    let mut f = self.vm_a3(fr);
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
                    self.vm.vm_set_meta(fr, f);
                }
                let mut m = map;
                m.live = false;
                self.vm.vm_set_mapping(i, m);
            }
            i += 1;
        }
        // Trả mọi bảng 4 KiB thuộc VSpace (root + trung gian). Bảng lá do caller sở hữu
        // (`owner == vs_idx`, có cap) **cũng** bị thu hồi cùng VSpace — đúng `KT-417d`: không để
        // cap trỏ object chết (bất biến `check_objmem`), và chỉ trả block **một lần** (`F4`).
        let mut i = 0usize;
        while i < self.n_objects {
            if self.vmo_alive(i)
                && self.objects[i].ty == ObjType::PageTable
                && self.vm_a3(i).owner == vs_idx
            {
                self.vm_release_table(i)?;
            }
            i += 1;
        }
        let vs_slot = usize::from(vs_idx);
        if vs_slot < self.n_objects && self.vmo_alive(vs_slot) {
            // Cap của VSpace/bảng lá do `revoke_children` (Untyped) hoặc `revoke_one_with_vm`
            // (cap gốc) giết — teardown **không** tự giết để không đụng cap gốc.
            self.vm_drop_object(vs_slot);
        }
        if !self.vm.vm_push_flush_asid(asid) {
            return Err(KError::NotEnoughMemory);
        }
        let _ = arch;
        Ok(())
    }

    pub(super) fn vm_free_table(&mut self, idx: usize) -> Result<(), KError> {
        if self.objects[idx].ty != ObjType::PageTable {
            return Err(KError::WrongObjectType);
        }
        if self.vm_a3(idx).owner != VS_NONE {
            // Bảng **thuộc** một VSpace: chỉ teardown VSpace ấy được trả nó (`HasChildren`).
            return Err(KError::HasChildren);
        }
        self.vm_release_table(idx)
    }

    /// Trả block arena + giết cap của **một** bảng trang (không kiểm `owner`) — dùng cho
    /// `teardown_vspace` (bảng thuộc VSpace đang tháo) và cho bảng rời.
    pub(super) fn vm_release_table(&mut self, idx: usize) -> Result<(), KError> {
        if self.objects[idx].ty != ObjType::PageTable {
            return Err(KError::WrongObjectType);
        }
        let Some(u) = self.objects[idx].untyped else {
            // **`KT-417i` (B4)** — root PageTable **boot**: byte bảng do boot/arch sở hữu, core
            // **không** trả về arena nào ⇒ chỉ đánh dấu object chết (0 double-free).
            self.vm_drop_object(idx);
            return Ok(());
        };
        let off = self.objects[idx].offset as u32;
        let len = self.objects[idx].len as u32;
        // **`KT-417k`** — `Meta.untyped` là **object index** của Untyped; các cửa `vm_untyped_*`
        // nhận **slot** của bảng VM. Phải đổi chiều; trước bản vá chỗ này truyền thẳng object
        // index nên chỉ đúng khi Untyped duy nhất (rig test) — ảnh thật có **ba** Untyped
        // (mô hình + U0 + U1) nên sẽ trả byte **sai chủ**.
        let Some(slot) = self.vm_untyped_index(u as usize) else {
            return Err(KError::IllegalOperation);
        };
        if len != 0 && !self.vm_free_block(usize::from(slot), off, len) {
            return Err(KError::RangeError);
        }
        self.vm_drop_object(idx);
        Ok(())
    }

    pub(super) fn vm_free_frame(&mut self, idx: usize) -> Result<(), KError> {
        if self.objects[idx].ty != ObjType::Frame {
            return Err(KError::WrongObjectType);
        }
        let a3 = self.vm_a3(idx);
        if a3.maps != 0 {
            return Err(KError::HasChildren);
        }
        let Some(u) = self.objects[idx].untyped else {
            // **`KT-417i` (B4)** — Frame **boot**: PA do boot/arch sở hữu, **không** nằm trong
            // cửa sổ PA của Untyped nào ⇒ không trả byte/PA; chỉ đánh dấu object chết.
            self.vm_drop_object(idx);
            return Ok(());
        };
        let size = 1u64 << a3.size_bits;
        // Như [`Self::vm_release_table`]: object index → **slot** bảng VM.
        let Some(slot) = self.vm_untyped_index(u as usize) else {
            return Err(KError::IllegalOperation);
        };
        if !self
            .vm
            .vm_untyped_pa_free(usize::from(slot), a3.pa_off, size)
        {
            return Err(KError::RangeError);
        }
        self.vm_drop_object(idx);
        Ok(())
    }

    /// PA **thật** của một Frame sống (`None` nếu không phải Frame sống).
    ///
    /// **`KT-417i` (B4)** — một nguồn duy nhất cho hai loại Frame: Frame của Untyped
    /// (`pa_base + pa_off`) và Frame **boot** (`Meta.offset`, PA thật do boot sở hữu). Mọi chỗ
    /// kiểm chồng lấn PA (`check_objmem`, `vm_frame_overlap`) đi qua đây để luật chồng lấn là
    /// **một** (không thể cấp trùng PA giữa hai nguồn).
    pub(super) fn vm_frame_pa(&self, idx: usize) -> Option<u64> {
        let m = self.objects.get(idx)?;
        if m.ty != ObjType::Frame || !self.vmo_alive(idx) {
            return None;
        }
        match m.untyped {
            // **`KT-417k`** — `Meta.untyped` là **object index** của Untyped, còn
            // `vm_untyped_pa_base`/`vm_untyped_*` nhận **slot** của bảng VM (`u8`): phải đổi
            // chiều trước khi đọc cửa sổ PA. Trước bản vá chỗ này truyền thẳng object index nên
            // `frame_pa` trả `RangeError` cho Frame **đầu tiên** của Untyped thứ hai trở đi
            // (đường cũ không lộ vì mọi suite đi engine `vm::Machine`; `KT-417k` nay đi cửa này).
            Some(u) => {
                let slot = usize::from(self.vm_untyped_index(u as usize)?);
                let base = self.vm.vm_untyped_pa_base(slot)?;
                Some(base + u64::from(self.vm_a3(idx).pa_off))
            }
            None => u64::try_from(m.offset).ok(),
        }
    }

    /// `(root_pa, asid)` của **VSpace** có danh tính object `obj` — cửa hẹp cho đường sản phẩm
    /// chỉ có [`ObjId`] trong tay (`KT-417j`: `resolve_vspace` của `user_run.rs` bỏ khoá object
    /// layer và gọi thẳng hàm này trên `Machine` duy nhất).
    ///
    /// **`KT-417i`** (`D2-267` mục 2) — **additive**: không thay [`Self::vm_vspace_of_cap`]
    /// (đường có `CapId`) mà chỉ bắc cầu `ObjId` → `(root_pa, asid)` trên **cùng** một nguồn
    /// (`Meta.ty` + `VmObjMeta.root`/`asid` của core), nên **không** có bảng danh tính thứ hai.
    /// `root_pa` là PA **thật** của root PageTable: arena của Untyped với VSpace thường, hoặc
    /// `Meta.offset` với VSpace **boot** ([`Self::add_boot_vspace`]) — nhờ [`Self::vm_obj_pa`].
    ///
    /// # Fail-closed
    ///
    /// Object **không** phải VSpace sống (id 0, ngoài biên, đã chết, sai kiểu) ⇒
    /// [`KError::WrongObjectType`] — **không** đoán, **không** trả `(0, 0)`. VSpace sống nhưng
    /// bản ghi `root` rỗng ⇒ [`KError::IllegalOperation`] (đúng như
    /// [`Self::vm_vspace_of_index`]).
    pub fn vspace_root_and_asid_by_obj(&self, obj: ObjId) -> Result<(u64, u16), KError> {
        if obj == 0 {
            return Err(KError::WrongObjectType);
        }
        let Ok(idx) = usize::try_from(obj - 1) else {
            return Err(KError::WrongObjectType);
        };
        // `vmo_alive` kiểm biên **trước** khi chỉ số được dùng ⇒ 0 panic, 0 đọc rác.
        if !self.vmo_alive(idx) || self.objects[idx].ty != ObjType::VSpace {
            return Err(KError::WrongObjectType);
        }
        let (_, root_pa, asid) = self.vm_vspace_of_index(idx)?;
        Ok((root_pa, asid))
    }

    // ======================================================================= Bất biến (soát)

    /// **`KT-417k`** — cap "chính" (A3) của `obj` **vừa chết** ⇒ xoá liên kết (`CAP_NONE`), giữ bất
    /// biến `check_objmem` "A3 không bao giờ trỏ cap đã chết". Gọi từ `Machine::delete` cho **ba**
    /// loại VM (Frame/PageTable/VSpace); loại khác không có A3 nên rỗng.
    pub(crate) fn vm_clear_primary_cap(&mut self, obj: ObjId, cap: CapId) {
        let Ok(idx) = usize::try_from(obj.saturating_sub(1)) else {
            return;
        };
        if obj == 0 || !self.vmo_alive(idx) {
            return;
        }
        if !matches!(
            self.objects[idx].ty,
            ObjType::Frame | ObjType::PageTable | ObjType::VSpace
        ) {
            return;
        }
        let mut a3 = self.vm_a3(idx);
        if a3.cap != CAP_NONE && u32::from(a3.cap) == cap {
            a3.cap = CAP_NONE;
            self.vm.vm_set_meta(idx, a3);
        }
    }

    /// **`KT-417k` (`C1`, review đối kháng)** — cap **handle** hợp lệ của `obj` (nếu có): cap VM
    /// **không nằm trong slot** chỉ được tồn tại khi nó **chính là** `A3.cap` của object — một
    /// nguồn duy nhất là bảng `vm` meta. `check_caps` dùng cửa này thay cho việc **miễn** luật
    /// "cap con phải nằm trong slot" (bản trước của đợt này đã miễn ⇒ cap handle rò thành vô
    /// hình, trái `§4.2`/`§4.3`).
    pub(crate) fn vm_primary_cap(&self, obj: ObjId) -> Option<CapId> {
        let idx = usize::try_from(obj).ok()?.checked_sub(1)?;
        if !self.vmo_alive(idx) {
            return None;
        }
        if !matches!(
            self.objects[idx].ty,
            ObjType::Frame | ObjType::PageTable | ObjType::VSpace
        ) {
            return None;
        }
        let a3 = self.vm_a3(idx);
        if a3.cap == CAP_NONE {
            return None;
        }
        Some(u32::from(a3.cap))
    }

    /// Cap "chính" (A3) **còn sống** của Frame `obj` — `KT-417k`: `mem_bridge::resolve` dùng để
    /// **không** sinh thêm cap gốc (sinh thêm thì `release` thấy cap sống và từ chối thu hồi).
    pub fn frame_primary_cap(&self, obj: ObjId) -> Result<CapId, KError> {
        let idx = self.vm_frame_index_by_obj(obj)?;
        let a3 = self.vm_a3(idx);
        if a3.cap == CAP_NONE {
            return Err(KError::InvalidCapability);
        }
        let cap = u32::from(a3.cap);
        if !self.cap(cap)?.alive() {
            return Err(KError::InvalidCapability);
        }
        Ok(cap)
    }

    /// `(pa, size_bits)` của **Frame** có danh tính object `obj` — cửa hẹp cho đường sản phẩm chỉ
    /// có [`ObjId`] trong tay (`KT-417k`: `mem_bridge::resolve` thay khoá object layer).
    ///
    /// **`KT-417k`** — **additive** (khuôn [`Self::vspace_root_and_asid_by_obj`] của `KT-417i`):
    /// đọc **cùng** `Meta`/`VmObjMeta` mà `frame_pa` của đường `CapId` đọc, nên **không** có bảng
    /// danh tính thứ hai (0 khoá object layer mới).
    ///
    /// # Fail-closed
    /// `obj == 0`, ngoài biên, đã chết, sai kiểu ⇒ [`KError::WrongObjectType`]; Frame sống nhưng
    /// PA hỏng ⇒ [`KError::RangeError`].
    pub fn frame_by_obj(&self, obj: ObjId) -> Result<(u64, u8), KError> {
        if obj == 0 {
            return Err(KError::WrongObjectType);
        }
        let Ok(idx) = usize::try_from(obj - 1) else {
            return Err(KError::WrongObjectType);
        };
        if !self.vmo_alive(idx) || self.objects[idx].ty != ObjType::Frame {
            return Err(KError::WrongObjectType);
        }
        let pa = self.vm_frame_pa(idx).ok_or(KError::RangeError)?;
        Ok((pa, self.vm_a3(idx).size_bits))
    }

    /// `check_objmem` trên **một** cây: byte arena/PA của từng Untyped, W^X toàn cục, mapping
    /// khớp bảng, cap mồ côi, `VmObjMeta` của VSpace/root, và **Bẫy C** (`owner < VS_NONE`).
    ///
    /// Bộ nhớ phụ: **hằng** (0 mảng lớn trên stack — chạy được cả trên stack kernel 20 KiB).
    pub fn check_objmem(&self) -> Result<(), KError> {
        let mut i = 0usize;
        while i < self.n_objects {
            if !self.objects[i].alive {
                i += 1;
                continue;
            }
            let a3 = self.vm_a3(i);
            match self.objects[i].ty {
                ObjType::Frame => {
                    if frame_level(a3.size_bits).is_none() {
                        return Err(KError::RangeError);
                    }
                    let size = 1u64 << a3.size_bits;
                    // **`KT-417i` (B4)** — Frame **boot** (`add_boot_frame`) không thuộc Untyped
                    // nào: PA thật nằm ở `Meta.offset`, **không** kiểm cửa sổ 1 GiB (PA do
                    // boot/arch sở hữu có thể nằm ngoài mọi cửa sổ Untyped).
                    if let Some(u) = self.objects[i].untyped {
                        if u64::from(a3.pa_off) + size > UNTYPED_PA_WINDOW {
                            return Err(KError::Alignment);
                        }
                        if self.vm_untyped_index(u as usize).is_none() {
                            return Err(KError::IllegalOperation);
                        }
                    }
                    let Some(pa) = self.vm_frame_pa(i) else {
                        return Err(KError::RangeError);
                    };
                    if pa & (size - 1) != 0 {
                        return Err(KError::Alignment);
                    }
                    // Không chồng Frame sống khác (toàn cục, **cả** Frame boot) — O(n²), 0 mảng phụ.
                    let mut j = i + 1;
                    while j < self.n_objects {
                        if self.objects[j].alive && self.objects[j].ty == ObjType::Frame {
                            let Some(opa) = self.vm_frame_pa(j) else {
                                return Err(KError::RangeError);
                            };
                            let osize = 1u64 << self.vm_a3(j).size_bits;
                            if pa < opa + osize && opa < pa + size {
                                return Err(KError::AlreadyMapped);
                            }
                        }
                        j += 1;
                    }
                }
                ObjType::PageTable => {
                    // **Bẫy C** — `owner: u8` không bao giờ trùng sentinel `VS_NONE`.
                    if a3.owner != VS_NONE
                        && (!self.vmo_alive(usize::from(a3.owner))
                            || self.objects[usize::from(a3.owner)].ty != ObjType::VSpace)
                    {
                        return Err(KError::IllegalOperation);
                    }
                    // **`KT-417i` (B4)** — root PageTable **boot** (`add_boot_vspace`): không có
                    // Untyped (PA thật ở `Meta.offset`), nhưng **phải** thuộc một VSpace sống
                    // (`owner != VS_NONE`, đã kiểm ở trên) — bảng rời **không** được là boot.
                    let boot_root = self.objects[i].untyped.is_none();
                    if self.objects[i].len != PAGE_TABLE_BYTES as usize
                        || (boot_root && a3.owner == VS_NONE)
                    {
                        return Err(KError::RangeError);
                    }
                }
                ObjType::VSpace => {
                    if a3.root == OBJ_NONE || usize::from(a3.root) >= self.n_objects {
                        return Err(KError::RangeError);
                    }
                    let root = usize::from(a3.root);
                    if !self.vmo_alive(root) || self.objects[root].ty != ObjType::PageTable {
                        return Err(KError::IllegalOperation);
                    }
                    if self.vm_a3(root).owner != i as u8 {
                        return Err(KError::IllegalOperation);
                    }
                    if a3.asid == 0 {
                        return Err(KError::RangeError);
                    }
                    let mut j = i + 1;
                    while j < self.n_objects {
                        if self.objects[j].alive
                            && self.objects[j].ty == ObjType::VSpace
                            && self.vm_a3(j).asid == a3.asid
                        {
                            return Err(KError::IllegalOperation);
                        }
                        j += 1;
                    }
                }
                ObjType::Untyped
                    if self.objects[i].region.is_none() || self.vm_untyped_index(i).is_none() =>
                {
                    return Err(KError::IllegalOperation);
                }
                _ => {}
            }
            // Cap trong A3 không bao giờ trỏ cap đã chết.
            if a3.cap != CAP_NONE {
                let cap = u32::from(a3.cap);
                if cap == 0 || cap as usize > self.n_caps || !self.cap(cap)?.alive() {
                    return Err(KError::InvalidCapability);
                }
            }
            i += 1;
        }
        // **`KT-417k` (`P0-2`, review đối kháng)** — **hai Untyped sống không được chồng
        // byte**: hai vùng `[arena_base, +capacity)` phải **rời nhau**. Bản đầu của đợt này cho
        // `core_bridge::init(obj::arena_base(), 64 KiB)` trong khi `obj::init()` đặt `U0` cũng
        // tại `arena_base()` (96 KiB) ⇒ hai `Region` chồng nhau mà `check_objmem` vẫn xanh, vì
        // luật cũ chỉ soát **trong** từng Untyped. Luật này bắt đúng lỗi đó (và mọi lần dựng
        // Untyped chồng về sau). O(n²) trên object sống, 0 mảng phụ.
        {
            let mut i = 0usize;
            while i < self.n_objects {
                if !self.objects[i].alive || self.objects[i].ty != ObjType::Untyped {
                    i += 1;
                    continue;
                }
                let Some(ri) = self.objects[i].region else {
                    return Err(KError::IllegalOperation);
                };
                let a = self.regions[usize::from(ri)];
                let a0 = a.base;
                let a1 = a.base + a.capacity as u64;
                let mut j = i + 1;
                while j < self.n_objects {
                    if self.objects[j].alive && self.objects[j].ty == ObjType::Untyped {
                        let Some(rj) = self.objects[j].region else {
                            return Err(KError::IllegalOperation);
                        };
                        let b = self.regions[usize::from(rj)];
                        let b0 = b.base;
                        let b1 = b.base + b.capacity as u64;
                        if a0 < b1 && b0 < a1 {
                            return Err(KError::IllegalOperation);
                        }
                    }
                    j += 1;
                }
                i += 1;
            }
        }
        // Mọi mapping sống: VSpace/Frame sống, cờ hợp lệ, W^X; đếm của Frame khớp mapping.
        let mut k = 0usize;
        while k < self.vm.vm_mappings() {
            let Some(map) = self.vm.vm_mapping(k) else {
                break;
            };
            if map.live {
                let vs = usize::from(map.vspace);
                if !self.vmo_alive(vs) || self.objects[vs].ty != ObjType::VSpace {
                    return Err(KError::IllegalOperation);
                }
                if !map.flags.is_valid() || (map.flags.write && map.flags.exec) {
                    return Err(KError::WxViolation);
                }
                let fr = map.frame as usize;
                if !self.vmo_alive(fr) || self.objects[fr].ty != ObjType::Frame {
                    return Err(KError::IllegalOperation);
                }
            }
            k += 1;
        }
        let mut i = 0usize;
        while i < self.n_objects {
            if self.objects[i].alive && self.objects[i].ty == ObjType::Frame {
                let a3 = self.vm_a3(i);
                let mut maps = 0u16;
                let mut w = 0u16;
                let mut x = 0u16;
                let mut d = 0u16;
                let mut k = 0usize;
                while k < self.vm.vm_mappings() {
                    let Some(map) = self.vm.vm_mapping(k) else {
                        break;
                    };
                    if map.live && map.frame as usize == i {
                        maps = maps.saturating_add(1);
                        if map.flags.write {
                            w = w.saturating_add(1);
                        }
                        if map.flags.exec {
                            x = x.saturating_add(1);
                        }
                        if map.flags.device {
                            d = d.saturating_add(1);
                        }
                    }
                    k += 1;
                }
                if a3.maps != maps || a3.mapped_w != w || a3.mapped_x != x || a3.mapped_device != d
                {
                    return Err(KError::IllegalOperation);
                }
                if a3.mapped_w > 0 && a3.mapped_x > 0 {
                    return Err(KError::WxViolation);
                }
            }
            i += 1;
        }
        // Byte arena: mọi object trong Untyped có `[offset, offset+len)` trong watermark.
        let mut u = 0usize;
        while u < self.vm.vm_untyped_count() {
            let bump = self.vm.vm_untyped_bump(u);
            if bump > self.vm.vm_untyped_capacity(u) || self.vm.vm_untyped_arena_base(u).is_none() {
                return Err(KError::RangeError);
            }
            let uobj = usize::from(self.vm.vm_untyped_object(u));
            if uobj >= self.n_objects || !self.objects[uobj].alive {
                return Err(KError::IllegalOperation);
            }
            // **`KT-417k`** — **một sổ byte**: `Region.cursor` (sổ `check_bytes`) phải **bằng**
            // watermark của bảng VM (sổ của chính hàm này) và cỡ arena phải trùng. Lệch nhau =
            // trạng thái nửa vời (object được cấp mà sổ kia không tiến) ⇒ `RangeError` như mọi
            // hỏng cấu trúc của hàm này. `add_vm_untyped` dựng hai sổ cùng cỡ; mọi cấp phát đi
            // qua **một** allocator (`alloc_untyped_block`) nên đẳng thức này là bất biến thật.
            let Some(region) = self.objects[uobj].region else {
                return Err(KError::IllegalOperation);
            };
            if self.regions[usize::from(region)].capacity != self.vm.vm_untyped_capacity(u) as usize
                || self.regions[usize::from(region)].cursor != bump as usize
            {
                return Err(KError::RangeError);
            }
            let mut i = 0usize;
            while i < self.n_objects {
                if self.vmo_alive(i) && self.objects[i].untyped.map(usize::from) == Some(uobj) {
                    let end = self.objects[i]
                        .offset
                        .checked_add(self.objects[i].len)
                        .ok_or(KError::RangeError)?;
                    if end > bump as usize {
                        return Err(KError::RangeError);
                    }
                }
                i += 1;
            }
            u += 1;
        }
        Ok(())
    }

    // ==================================================================== Helper nội bộ

    /// Cap `src` là Untyped cấp được object: `(object slot 0-based, u, region, capacity, rights)`.
    pub(super) fn vm_untyped_cap(
        &self,
        src: CapId,
    ) -> Result<(usize, u8, usize, usize, u8), KError> {
        let c = self.cap(src)?;
        if !c.alive() {
            return Err(KError::InvalidCapability);
        }
        if c.ty != ObjType::Untyped {
            return Err(KError::WrongObjectType);
        }
        if c.rights & RIGHT_WRITE == 0 {
            return Err(KError::InsufficientRights);
        }
        let idx = self.object_index(c.obj)?;
        let m = self.objects[idx];
        if !m.alive || m.ty != ObjType::Untyped {
            return Err(KError::WrongObjectType);
        }
        let region = m.region.map(usize::from).ok_or(KError::WrongObjectType)?;
        let u = self.vm_untyped_index(idx).ok_or(KError::IllegalOperation)?;
        Ok((idx, u, region, self.regions[region].capacity, c.rights))
    }

    /// Chỉ số `u` trong `vm.untypeds` của Untyped có object slot `u_obj`.
    pub(crate) fn vm_untyped_index(&self, u_obj: usize) -> Option<u8> {
        let mut u = 0usize;
        while u < self.vm.vm_untyped_count() {
            if usize::from(self.vm.vm_untyped_object(u)) == u_obj {
                return Some(u as u8);
            }
            u += 1;
        }
        None
    }

    pub(super) fn vm_untyped_object_index(&self, u: u8) -> usize {
        usize::from(self.vm.vm_untyped_object(u as usize))
    }

    /// Object slot của VSpace có chỉ số `vs_idx` **còn sống**, cùng `(root_pa, asid)`.
    pub(super) fn vm_vspace_of_index(&self, vs_idx: usize) -> Result<(u8, u64, u16), KError> {
        if vs_idx >= usize::from(VS_NONE) {
            return Err(KError::RangeError);
        }
        if !self.vmo_alive(vs_idx) || self.objects[vs_idx].ty != ObjType::VSpace {
            return Err(KError::InvalidCapability);
        }
        let a3 = self.vm_a3(vs_idx);
        if a3.root == OBJ_NONE {
            return Err(KError::IllegalOperation);
        }
        let root = usize::from(a3.root);
        let root_pa = self.vm_obj_pa(root);
        Ok((vs_idx as u8, root_pa, a3.asid))
    }

    pub(super) fn vm_vspace_of_cap(&self, cap: CapId) -> Result<(u8, u64, u16), KError> {
        let idx = self.vm_cap_obj(cap, ObjType::VSpace)?;
        self.vm_vspace_of_index(idx)
    }

    /// `u` (chỉ số bảng VM) của Untyped chứa VSpace `vs_idx` — bảng trung gian do **VSpace**
    /// cấp (khuôn `vspace_untyped` của K2), không phải Untyped của Frame.
    pub(super) fn vm_vspace_untyped(&self, vs_idx: u8) -> Result<u8, KError> {
        let vs = &self.objects[usize::from(vs_idx)];
        let u_obj = vs.untyped.ok_or(KError::IllegalOperation)?;
        self.vm_untyped_index(usize::from(u_obj))
            .ok_or(KError::IllegalOperation)
    }

    /// `(slot Frame, size_bits, u, pa_off)` của cap `Frame` còn sống.
    ///
    /// **`KT-417j`** — `u: Option<u8>`: `None` ⇔ **Frame boot** ([`Machine::add_boot_frame`],
    /// `Meta.untyped == None`, PA thật ở `Meta.offset`, xem [`Self::vm_frame_pa`]). Frame của
    /// Untyped giữ `Some(u)` **y như trước**; mọi caller cần **PA** thì đi qua
    /// [`Self::vm_frame_pa`] (một nguồn cho cả hai loại).
    pub(super) fn vm_frame_of_cap(&self, cap: CapId) -> Result<(u16, u8, Option<u8>, u32), KError> {
        let idx = self.vm_cap_obj(cap, ObjType::Frame)?;
        let a3 = self.vm_a3(idx);
        let m = self.objects[idx];
        Ok((idx as u16, a3.size_bits, m.untyped, a3.pa_off))
    }

    /// Object slot của cap `cap` kiểu `ty` (còn sống).
    pub(super) fn vm_cap_obj(&self, cap: CapId, ty: ObjType) -> Result<usize, KError> {
        let c = self.cap(cap)?;
        if !c.alive() {
            return Err(KError::InvalidCapability);
        }
        if c.ty != ty {
            return Err(KError::WrongObjectType);
        }
        let idx = self.object_index(c.obj)?;
        if !self.vmo_alive(idx) || self.objects[idx].ty != ty {
            return Err(KError::InvalidCapability);
        }
        Ok(idx)
    }

    pub(super) fn vmo_alive(&self, idx: usize) -> bool {
        idx < self.n_objects && idx < self.objects.len() && self.objects[idx].alive
    }

    pub(super) fn vmo_len(&self, idx: usize) -> usize {
        if idx < self.n_objects {
            self.objects[idx].len
        } else {
            0
        }
    }

    /// Bản ghi A3 của object slot `idx` (`EMPTY` ngoài biên).
    pub(super) fn vm_a3(&self, idx: usize) -> VmObjMeta {
        self.vm.vm_meta(idx).unwrap_or(VmObjMeta::EMPTY)
    }

    /// Đánh dấu object slot `idx` chết **và** xoá A3 (không để bảng VM trỏ object chết).
    pub(super) fn vm_drop_object(&mut self, idx: usize) {
        if idx < self.n_objects {
            self.objects[idx].alive = false;
        }
        self.vm.vm_set_meta(idx, VmObjMeta::EMPTY);
    }

    /// Giết mọi cap VM còn sống đang trỏ object **đã chết** (bất biến `check_caps`).
    pub(super) fn vm_kill_orphan_caps(&mut self) {
        let mut i = 0usize;
        while i < self.n_caps {
            let (alive, ty, obj) = {
                let c = &self.caps[i];
                (c.alive(), c.ty, c.obj)
            };
            if alive
                && matches!(ty, ObjType::Frame | ObjType::PageTable | ObjType::VSpace)
                && (obj == 0 || !self.vmo_alive(obj as usize - 1))
            {
                self.vm_kill_cap((i + 1) as u16);
            }
            i += 1;
        }
    }

    /// Giết cap `cap` (1-based) — nửa còn lại của "cap không trỏ object chết".
    pub(super) fn vm_kill_cap(&mut self, cap: u16) {
        let capid = u32::from(cap);
        if capid == 0 || capid as usize > self.n_caps {
            return;
        }
        self.clear_slot_of(capid);
        let rec = &mut self.caps[capid as usize - 1];
        rec.set_alive(false);
        rec.obj = 0;
    }

    /// Nâng watermark `Region` của Untyped `u_obj` lên `off + len` (kế toán byte của
    /// `check_bytes`; nguồn offset là allocator của `S::Vm`).
    pub(super) fn vm_mirror_region(&mut self, u_obj: usize, off: u32, len: u32) {
        if u_obj >= self.n_objects {
            return;
        }
        let Some(r) = self.objects[u_obj].region else {
            return;
        };
        let end = off.saturating_add(len) as usize;
        if end > self.regions[usize::from(r)].cursor {
            self.regions[usize::from(r)].cursor = end;
        }
    }

    /// **`KT-417k`** — đồng bộ **mirror** `Region.cursor` của Untyped `u_obj` (0-based) theo
    /// watermark của bảng VM: **một** sổ byte (bảng VM cấp offset), `Region.cursor` chỉ là bản
    /// soi để `check_bytes` (API kế toán cũ) đọc **cùng** con số. Dùng sau `free`/`reset` — nơi
    /// watermark **lùi**, nên mirror phải đặt lại chứ không chỉ `max`.
    pub(crate) fn vm_sync_region(&mut self, u: usize) {
        let u_obj = usize::from(self.vm.vm_untyped_object(u));
        if u_obj >= self.n_objects {
            return;
        }
        let Some(r) = self.objects[u_obj].region else {
            return;
        };
        self.regions[usize::from(r)].cursor = self.vm.vm_untyped_bump(u) as usize;
    }

    /// Trả block `(off, len)` của Untyped `u` về arena **và** đồng bộ mirror `Region`
    /// (`KT-417k`: một sổ byte — watermark của bảng VM là nguồn, `Region.cursor` soi theo).
    pub(super) fn vm_free_block(&mut self, u: usize, off: u32, len: u32) -> bool {
        let ok = self.vm.vm_untyped_free(u, off, len);
        self.vm_sync_region(u);
        ok
    }

    /// **`KT-417k`** — cấp `len` byte căn `align` trong Untyped slot `u_obj` (0-based): **một**
    /// sổ byte cho **mọi** object.
    ///
    /// Untyped liên kết bảng VM (`add_vm_untyped`) cấp offset từ allocator của `S::Vm`
    /// ([`VmTableOps::vm_untyped_alloc`], có hole) rồi soi gương watermark sang `Region`; Untyped
    /// core thuần (`add_untyped`) vẫn cấp từ `Region`. Trước bản vá, đường core (`Machine::retype`
    /// cho TCB/CNode/SC/…) cấp từ `Region` mà **không** tiến watermark bảng VM ⇒ object core cấp
    /// từ Untyped VM làm `check_objmem` trả `RangeError` (hai sổ lệch nhau). Nay **mọi** byte của
    /// một Untyped đi qua **đúng một** allocator ⇒ object core và object VM không bao giờ chồng
    /// offset, và hai sổ khớp nhau **từng byte** (bất biến trong `check_objmem`).
    pub(crate) fn alloc_untyped_block(
        &mut self,
        u_obj: usize,
        region: usize,
        len: usize,
        align: usize,
    ) -> Option<usize> {
        let Some(u) = self.vm_untyped_index(u_obj) else {
            return self.regions[region].alloc(len, align);
        };
        let len32 = u32::try_from(len).ok()?;
        let align32 = u32::try_from(align).ok()?;
        let off = self
            .vm
            .vm_untyped_alloc_top(usize::from(u), len32, align32)?;
        self.vm_mirror_region(u_obj, off, len32);
        usize::try_from(off).ok()
    }

    /// Trả **đúng** block vừa cấp bởi [`Self::alloc_untyped_block`] khi bước sau của `Retype`
    /// hỏng (giữ lỗi **nguyên tử**); `cursor_before` là watermark `Region` trước khi cấp, dùng
    /// cho Untyped core thuần (không có hole ⇒ lùi watermark là đủ).
    pub(crate) fn free_untyped_block(
        &mut self,
        u_obj: usize,
        region: usize,
        off: usize,
        len: usize,
        cursor_before: usize,
    ) {
        match self.vm_untyped_index(u_obj) {
            Some(u) => {
                if let (Ok(off32), Ok(len32)) = (u32::try_from(off), u32::try_from(len)) {
                    let _ = self.vm_free_block(usize::from(u), off32, len32);
                }
            }
            None => self.regions[region].cursor = cursor_before,
        }
    }

    /// PA của một object arena (bảng trang) = `arena_base + off`.
    ///
    /// **`KT-417i` (B4)** — root PageTable **boot** không có Untyped: PA thật nằm ở
    /// `Meta.offset` (do [`Machine::add_boot_vspace`](crate::machine::Machine::add_boot_vspace)
    /// ghi) nên `vm_pt_map`/`vm_walk` trên VSpace boot đọc đúng bảng thật của arch.
    pub(super) fn vm_obj_pa(&self, idx: usize) -> u64 {
        let Some(m) = self.objects.get(idx) else {
            return 0;
        };
        let Some(u) = m.untyped else {
            return u64::try_from(m.offset).unwrap_or(0);
        };
        // **`KT-417k`** — object index → **slot** bảng VM (xem [`Self::vm_release_table`]).
        let base = self
            .vm_untyped_index(u as usize)
            .and_then(|slot| self.vm.vm_untyped_arena_base(usize::from(slot)))
            .unwrap_or(0);
        base + self.objects[idx].offset as u64
    }

    pub(super) fn vm_free_mapping(&self) -> Result<usize, KError> {
        let mut i = 0usize;
        while i < self.vm.vm_mappings() {
            if self.vm.vm_mapping(i).map(|m| m.live) == Some(false) {
                return Ok(i);
            }
            i += 1;
        }
        Err(KError::NotEnoughMemory)
    }

    pub(super) fn vm_find_mapping(&self, vs_idx: u8, va: u64) -> Option<usize> {
        let mut i = 0usize;
        while i < self.vm.vm_mappings() {
            let m = self.vm.vm_mapping(i)?;
            if m.live && m.vspace == vs_idx && m.va == va {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    pub(super) fn vm_va_conflict(&self, vs_idx: u8, va: u64, size: u64) -> bool {
        let mut i = 0usize;
        while i < self.vm.vm_mappings() {
            let Some(m) = self.vm.vm_mapping(i) else {
                break;
            };
            if m.live && m.vspace == vs_idx {
                let other = 1u64 << self.vm_a3(m.frame as usize).size_bits;
                if va < m.va + other && m.va < va + size {
                    return true;
                }
            }
            i += 1;
        }
        false
    }

    /// Đi tới chỗ thiếu bảng: `(root_pa, số bảng phải cấp)` — chỉ đọc PTE qua `arch`.
    pub(super) fn vm_missing_tables(
        &self,
        arch: &impl ArchVmOps,
        root_pa: u64,
        va: u64,
        level: u8,
    ) -> Result<(u64, usize), KError> {
        let indices = walk_shape(va).indices();
        let mut table = root_pa;
        for lvl in (level as usize + 1..PTE_LEVELS).rev() {
            let index = indices[PTE_LEVELS - 1 - lvl] as usize;
            let raw = arch.pte_load(table, index).ok_or(KError::RangeError)?;
            if raw & PTE_VALID == 0 {
                return Ok((root_pa, lvl - level as usize));
            }
            if raw & (PTE_READ | PTE_WRITE | PTE_EXEC) != 0 {
                return Err(KError::AlreadyMapped);
            }
            table = (raw >> PTE_PPN_SHIFT) << 12;
        }
        Ok((root_pa, 0))
    }

    /// PA của bảng trang **mức lá** (level 0) đi từ `root_pa` tại `va` — chuỗi phải đủ.
    pub(super) fn vm_leaf_table_pa(&self, arch: &impl ArchVmOps, root_pa: u64, va: u64) -> u64 {
        let indices = walk_shape(va).indices();
        let mut table = root_pa;
        for lvl in (1..PTE_LEVELS).rev() {
            let index = indices[PTE_LEVELS - 1 - lvl] as usize;
            let Some(raw) = arch.pte_load(table, index) else {
                return 0;
            };
            table = (raw >> PTE_PPN_SHIFT) << 12;
        }
        table
    }

    /// Cài bảng `pt_idx` làm bảng **mức lá** cho `va` (cấp bảng mức 1 nếu thiếu).
    pub(super) fn vm_install_leaf_table(
        &mut self,
        arch: &mut impl ArchVmOps,
        vs_idx: u8,
        root_pa: u64,
        va: u64,
        pt_idx: usize,
    ) -> Result<LeafInstall, KError> {
        let pt_pa = self.vm_obj_pa(pt_idx);
        let indices = walk_shape(va).indices();
        let i_root = indices[0] as usize;
        let i_l1 = indices[1] as usize;
        let leaf_pte = ((pt_pa >> 12) << PTE_PPN_SHIFT) | PTE_VALID;
        let root_raw = arch.pte_load(root_pa, i_root).ok_or(KError::RangeError)?;
        if root_raw & PTE_VALID != 0 {
            let l1 = (root_raw >> PTE_PPN_SHIFT) << 12;
            let raw = arch.pte_load(l1, i_l1).ok_or(KError::RangeError)?;
            if raw & PTE_VALID != 0 {
                if (raw >> PTE_PPN_SHIFT) << 12 == pt_pa {
                    let mut a3 = self.vm_a3(pt_idx);
                    a3.owner = vs_idx;
                    self.vm.vm_set_meta(pt_idx, a3);
                    return Ok(LeafInstall::Already);
                }
                return Err(KError::AlreadyMapped);
            }
            if !arch.pte_store(l1, i_l1, leaf_pte) {
                return Err(KError::RangeError);
            }
            let mut a3 = self.vm_a3(pt_idx);
            a3.owner = vs_idx;
            self.vm.vm_set_meta(pt_idx, a3);
            return Ok(LeafInstall::Linked);
        }
        // Cấp bảng mức 1 từ Untyped của VSpace.
        let Some(vs_slot) = self.objects.get(usize::from(vs_idx)) else {
            return Err(KError::RangeError);
        };
        let Some(u_obj) = vs_slot.untyped else {
            return Err(KError::RangeError);
        };
        // **`KT-417k`** — `Meta.untyped` = object index; bảng VM nhận **slot**. Đổi một lần rồi
        // dùng `u` (slot) cho mọi cửa `vm_untyped_*`, còn `u_obj` (object) cho `Meta`.
        let Some(u) = self.vm_untyped_index(usize::from(u_obj)) else {
            return Err(KError::RangeError);
        };
        if self.n_objects >= self.objects.len() {
            return Err(KError::NotEnoughMemory);
        }
        let off = self
            .vm
            .vm_untyped_alloc_top(u as usize, PAGE_TABLE_BYTES, PAGE_TABLE_BYTES)
            .ok_or(KError::NotEnoughMemory)?;
        let Some(base) = self.vm.vm_untyped_arena_base(u as usize) else {
            return Err(KError::NotEnoughMemory);
        };
        let pa = base + u64::from(off);
        if !self.vm_zero_block(arch, pa, PAGE_TABLE_BYTES as usize) {
            let _ = self.vm_free_block(u as usize, off, PAGE_TABLE_BYTES);
            return Err(KError::RangeError);
        }
        self.vm_mirror_region(usize::from(u_obj), off, PAGE_TABLE_BYTES);
        let obj = self.push_meta(
            ObjType::PageTable,
            Some(usize::from(u_obj)),
            off as usize,
            PAGE_TABLE_BYTES as usize,
            None,
            None,
            0,
            0,
            BodyRef::NONE,
        );
        let idx = (obj - 1) as usize;
        let mut a3 = VmObjMeta::EMPTY;
        a3.owner = vs_idx;
        self.vm.vm_set_meta(idx, a3);
        let l1_pte = ((pa >> 12) << PTE_PPN_SHIFT) | PTE_VALID;
        if !arch.pte_store(root_pa, i_root, l1_pte) || !arch.pte_store(pa, i_l1, leaf_pte) {
            let _ = arch.pte_store(root_pa, i_root, 0);
            let _ = arch.pte_store(pa, i_l1, 0);
            self.vm_drop_object(idx);
            let _ = self.vm_free_block(u as usize, off, PAGE_TABLE_BYTES);
            return Err(KError::RangeError);
        }
        let mut pt_a3 = self.vm_a3(pt_idx);
        pt_a3.owner = vs_idx;
        self.vm.vm_set_meta(pt_idx, pt_a3);
        Ok(LeafInstall::Created {
            slot: idx as u16,
            off,
            untyped: u,
        })
    }

    /// Tháo **đúng phần vừa đổi** ở [`Self::vm_install_leaf_table`] khi map hỏng.
    pub(super) fn vm_rollback_leaf_table(
        &mut self,
        arch: &mut impl ArchVmOps,
        vs_idx: u8,
        root_pa: u64,
        _va: u64,
        pt_idx: usize,
        installed: LeafInstall,
    ) -> Result<(), KError> {
        if installed == LeafInstall::Already {
            return Ok(());
        }
        // **`KT-417l`** — `pt` có thể **đã** là bảng lá của mapping **khác** trong VSpace này (lần
        // `Map` trước thành công). Khi đó **không** được xoá `owner`: `revoke(pt)` sẽ trả nhầm
        // thành công trong lúc PTE còn trỏ vào bảng ⇒ PTE treo (mất `HasChildren`).
        let pt_pa = self.vm_obj_pa(pt_idx);
        let still_linked = self.vm_pt_has_live_mapping(arch, root_pa, pt_pa, vs_idx);
        match installed {
            LeafInstall::Linked => {
                let indices = walk_shape(_va).indices();
                let root_raw = arch
                    .pte_load(root_pa, indices[0] as usize)
                    .ok_or(KError::RangeError)?;
                if root_raw & PTE_VALID != 0 {
                    let l1 = (root_raw >> PTE_PPN_SHIFT) << 12;
                    let _ = arch.pte_store(l1, indices[1] as usize, 0);
                }
            }
            LeafInstall::Created { slot, off, untyped } => {
                let indices = walk_shape(_va).indices();
                let _ = arch.pte_store(root_pa, indices[0] as usize, 0);
                self.vm_drop_object(usize::from(slot));
                let _ = self.vm_free_block(untyped as usize, off, PAGE_TABLE_BYTES);
            }
            LeafInstall::Already => return Ok(()),
        }
        if !still_linked && self.vmo_alive(pt_idx) && self.vm_a3(pt_idx).owner == vs_idx {
            let mut a3 = self.vm_a3(pt_idx);
            a3.owner = VS_NONE;
            self.vm.vm_set_meta(pt_idx, a3);
        }
        Ok(())
    }

    pub(super) fn vm_zero_block(
        &mut self,
        arch: &mut impl ArchVmOps,
        pa: u64,
        bytes: usize,
    ) -> bool {
        if arch.physmap(pa).is_none() {
            return false;
        }
        let mut i = 0usize;
        while i < bytes / 8 {
            if !arch.pte_store(pa + (i as u64) * 8, 0, 0) {
                return false;
            }
            i += 1;
        }
        true
    }

    pub(super) fn vm_release_blocks(&mut self, u: u8, offs: &[u32; PTE_LEVELS - 1], n: usize) {
        let mut k = n;
        while k > 0 {
            k -= 1;
            let _ = self.vm_free_block(u as usize, offs[k], PAGE_TABLE_BYTES);
        }
    }

    pub(super) fn vm_frame_overlap(&self, pa: u64, size: u64, skip: u16) -> bool {
        let mut i = 0usize;
        while i < self.n_objects {
            if !self.vmo_alive(i) || self.objects[i].ty != ObjType::Frame || i as u16 == skip {
                i += 1;
                continue;
            }
            // **`KT-417i` (B4)** — `vm_frame_pa` phủ **cả** Frame của Untyped **và** Frame boot
            // ⇒ luật chồng PA toàn cục là một (không cấp trùng giữa hai nguồn).
            //
            // **Giữ nguyên ngữ nghĩa cũ** với object **đại diện** (đường D2-83, đã xoá ở
            // `KT-417l`):
            // chúng là `Frame` nhưng **không** có `VmObjMeta` (`size_bits = 0`, `Meta.offset` =
            // khoá object-layer chứ **không** phải PA) ⇒ bỏ qua, đúng như trước bản vá (chỉ Frame
            // có `size_bits` hợp lệ mới tham gia luật chồng lấn PA).
            if frame_level(self.vm_a3(i).size_bits).is_none() {
                i += 1;
                continue;
            }
            let Some(other_pa) = self.vm_frame_pa(i) else {
                i += 1;
                continue;
            };
            let other_size = 1u64 << self.vm_a3(i).size_bits;
            if pa < other_pa + other_size && other_pa < pa + size {
                return true;
            }
            i += 1;
        }
        false
    }

    pub(super) fn vm_free_asid(&mut self) -> Result<u16, KError> {
        let mut tries = 0usize;
        while tries < 255 {
            let asid = self.vm.vm_take_asid();
            let mut used = false;
            let mut i = 0usize;
            while i < self.n_objects {
                if self.vmo_alive(i)
                    && self.objects[i].ty == ObjType::VSpace
                    && self.vm_a3(i).asid == asid
                {
                    used = true;
                    break;
                }
                i += 1;
            }
            if !used {
                return Ok(asid);
            }
            tries += 1;
        }
        Err(KError::NotEnoughMemory)
    }
}
