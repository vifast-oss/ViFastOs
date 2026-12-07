// SPDX-License-Identifier: Apache-2.0 OR MIT
//! **`KT-448`** (`D2-314`, mục xả R1) — `Machine::revoke_vm_tree` tách khỏi
//! `vm/single_revoke.rs` để giữ luật cấu trúc **R1** (≤ 1.500 dòng/tệp) sau khi lượt này **thêm**
//! mã fail-closed `u8`. **0 đổi hành vi**: cùng thân hàm, cùng thứ tự teardown (`VSpace` →
//! `PageTable`/`Frame` → reset Untyped), idempotent như cũ — chỉ **dời** vị trí khai báo; cả hai
//! tệp cùng một `impl<S: KernelStore, O: CoreObserver> Machine<S, O>`.
//!
//! Header đầy đủ (ba bẫy `D2-266` mục 3, `F4` teardown) ở `vm/single_revoke.rs`.

use crate::error::{CapId, KError, ObjType};
use crate::machine::Machine;
use crate::observer::CoreObserver;
use crate::store::KernelStore;
use crate::vm::{ArchVmOps, VmTableOps, VS_NONE};

impl<S: KernelStore, O: CoreObserver> Machine<S, O> {
    /// Phần **VM** của `Revoke` cho cap gốc `root`: teardown `VSpace` → trả `PageTable`/`Frame` →
    /// reset Untyped (arena + cửa sổ PA). Chạy **trước** `revoke_children` để còn đọc được
    /// metadata (offset/root/asid) của object sắp chết; idempotent (gọi lại không double-free).
    pub fn revoke_vm_tree(&mut self, arch: &mut impl ArchVmOps, root: CapId) -> Result<(), KError> {
        let root_ty = self.cap(root)?.ty;
        let root_obj = self.cap(root)?.obj;
        let idx = self.object_index(root_obj)?;
        // VSpace/Frame/PageTable đứng riêng (không phải Untyped): teardown đúng object ấy.
        match root_ty {
            ObjType::IOSpace => return self.io_teardown_vm_root(arch, root_obj),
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
        self.io_teardown_untyped(arch, u_obj)?;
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
}
