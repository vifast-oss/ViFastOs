// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-417e (`D2-264`)** — cửa phần cứng [`ArchVmOps`] của riscv64 cho động cơ VM
//! (`vifast_core::vm`): PTE qua **physmap** (`PHYSMAP_BASE + PA`), xả TLB bằng `sfence.vma`
//! **thật** ([`crate::tlb`]), và `physmap` = alias của PA ([`crate::mmu::physmap_alias`]).
//!
//! Tệp **mới** (thêm đúng một dòng `pub mod arch_vm;` ở [`crate::lib`]): **không** sửa `obj.rs` —
//! `impl PhysMem for PhysmapMem` (KT-52) giữ nguyên, đây chỉ là **tầng trên** của cùng cửa bộ nhớ
//! (D2-17: `unsafe`/asm/MMIO chỉ ở `kernel/vifast-plat-*`). Nhờ đó core giữ
//! `#![forbid(unsafe_code)]` và **không** biết physmap/`sfence.vma`.

use vifast_core::vm::{ArchVmOps, FlushRequest, PhysMem};
use vifast_pte::PTE_ENTRIES;

use crate::mmu;
use crate::obj::PhysmapMem;

impl ArchVmOps for PhysmapMem {
    /// Đọc PTE thứ `index` của bảng 4 KiB tại `table_pa` — cùng cửa [`vifast_core::vm::PhysMem`]
    /// (`physmap_alias` + `read_volatile`) mà KT-52 đã dùng; core không tự chạm bộ nhớ.
    fn pte_load(&self, table_pa: u64, index: usize) -> Option<u64> {
        if index >= PTE_ENTRIES {
            return None;
        }
        self.read_u64(table_pa + (index as u64) * 8)
    }

    /// Ghi PTE thứ `index`; `false` ⇒ object layer trả [`vifast_core::vm::ObjError::Corrupt`].
    fn pte_store(&mut self, table_pa: u64, index: usize, value: u64) -> bool {
        if index >= PTE_ENTRIES {
            return false;
        }
        self.write_u64(table_pa + (index as u64) * 8, value)
    }

    /// Thi hành **một** yêu cầu xả TLB bằng `sfence.vma` thật (KT-51 §14.2) — cùng mã mà
    /// `obj::run_flush` dùng cho đường `drain_flushes` cũ.
    fn flush(&mut self, req: FlushRequest) {
        match req {
            FlushRequest::Page { asid, va } => crate::tlb::sfence_page(asid, va),
            FlushRequest::Asid { asid } => crate::tlb::sfence_asid(asid),
            FlushRequest::All => crate::tlb::sfence_all(),
        }
    }

    /// Alias VA của PA trong cửa sổ physmap — `None` khi PA ngoài vùng đã map (object layer trả
    /// `Corrupt` thay vì đọc/ghi rác).
    fn physmap(&self, pa: u64) -> Option<u64> {
        mmu::physmap_alias(pa)
    }
}
