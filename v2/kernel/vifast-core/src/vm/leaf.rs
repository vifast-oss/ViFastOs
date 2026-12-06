// SPDX-License-Identifier: Apache-2.0 OR MIT
//! **`KT-448`** (`D2-314`, mục xả R1) — nhóm **bảng lá** của động cơ VM (`vm_missing_tables`,
//! `vm_leaf_table_pa`, `vm_install_leaf_table`, `vm_rollback_leaf_table` + [`LeafInstall`])
//! tách khỏi `vm/single_revoke.rs` để giữ **R1** (≤ 1.500 dòng/tệp).
//!
//! **0 đổi hành vi**: cùng thân hàm, cùng thứ tự PTE, cùng rollback từng bước — chỉ **dời**
//! vị trí khai báo (`pub(super)` vẫn nhìn thấy trong `vm` nên `vm::single` gọi y nguyên).
//! Header đầy đủ (ba bẫy `D2-266` mục 3) ở `vm/single.rs`.

use vifast_pte::{walk_shape, PTE_EXEC, PTE_LEVELS, PTE_PPN_SHIFT, PTE_READ, PTE_VALID, PTE_WRITE};

use crate::error::KError;
use crate::machine::Machine;
use crate::observer::CoreObserver;
use crate::store::KernelStore;
use crate::vm::{ArchVmOps, VmTableOps, PAGE_TABLE_BYTES, VS_NONE};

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

    /// Tháo **đúng phần vừa đổi** ở [`crate::machine::Machine::vm_install_leaf_table`] khi map hỏng.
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
}
