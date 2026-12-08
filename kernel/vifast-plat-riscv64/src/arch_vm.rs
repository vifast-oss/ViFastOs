// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-417e (`D2-264`)** — cửa phần cứng [`ArchVmOps`] của riscv64 cho động cơ VM
//! (`vifast_core::vm`): PTE qua **physmap** (`PHYSMAP_BASE + PA`), xả TLB bằng `sfence.vma`
//! **thật** ([`crate::tlb`]), và `physmap` = alias của PA ([`crate::mmu::physmap_alias`]).
//!
//! Tệp **mới** (thêm đúng một dòng `pub mod arch_vm;` ở [`crate::lib`]): **không** sửa `obj.rs` —
//! `impl PhysMem for PhysmapMem` (KT-52) giữ nguyên, đây chỉ là **tầng trên** của cùng cửa bộ nhớ
//! (D2-17: `unsafe`/asm/MMIO chỉ ở `kernel/vifast-plat-*`). Nhờ đó core giữ
//! `#![forbid(unsafe_code)]` và **không** biết physmap/`sfence.vma`.

use vifast_core::vm::{ArchVmOps, FlushRequest, PhysMem, UserImageLayout};
use vifast_pte::sv39::satp_sv39_asid;
use vifast_pte::PTE_ENTRIES;

use crate::mmu;
use crate::obj::PhysmapMem;
use crate::{debug_halt, Riscv64Virt};

/// **`KT-420c` (`D2-269` Q2)** — **bố cục ảnh user** riscv64: một nguồn cho `Tcb.Exec` của core
/// (`vifast_elf::parse_metadata` + stack + IPC buffer). Mọi hằng lấy từ `crate::user` /
/// `crate::ipc_buffer` — **không** chép số tay (core không biết arch nào, `AGENTS §4.8`).
#[cfg(feature = "user")]
pub const USER_IMAGE: UserImageLayout = UserImageLayout {
    elf_machine: crate::user::EM_RISCV,
    user_base: crate::user::USER_BASE,
    user_top: crate::user::USER_TOP,
    stack_top: crate::user::USER_STACK_TOP,
    stack_bytes: crate::user::USER_STACK_BYTES,
    ipc_buffer_va: crate::ipc_buffer::USER_IPC_BUFFER_VA,
};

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
    ///
    /// **`KT-473`** (`D2-321`, Tường #7) — không còn chỉ `sfence` **hart gọi**: mỗi yêu cầu đi qua
    /// [`crate::tlb::flush_arch`], tức (khi runtime sản phẩm đã `arm_remote`) flush cục bộ **+**
    /// `post(TlbFlush)` cho mọi hart online khác + chờ ack (`tlb_shootdown_acks`). Chưa bật (ảnh
    /// kiểm, `-smp 1`) ⇒ đúng hành vi cũ: chỉ `sfence` cục bộ, 0 IPI, 0 chờ.
    fn flush(&mut self, req: FlushRequest) {
        use crate::tlb::FlushScope;
        match req {
            FlushRequest::Page { asid, va } => {
                let _ = crate::tlb::flush_arch(asid, FlushScope::Page { va });
            }
            FlushRequest::Asid { asid } => {
                let _ = crate::tlb::flush_arch(asid, FlushScope::Asid);
            }
            FlushRequest::All => {
                let _ = crate::tlb::flush_arch(crate::tlb::asid(), FlushScope::All);
            }
        }
    }

    /// Alias VA của PA trong cửa sổ physmap — `None` khi PA ngoài vùng đã map (object layer trả
    /// `Corrupt` thay vì đọc/ghi rác).
    fn physmap(&self, pa: u64) -> Option<u64> {
        mmu::physmap_alias(pa)
    }

    /// **`KT-420c`** — riscv64 **có** bố cục ảnh user ⇒ `Tcb.Exec` cài thật (`a64`/`x64` giữ
    /// `None` ⇒ `NotSupported` 18, `D2-269` Q2). Ảnh **không** có feature `user` (không có
    /// U-mode) ⇒ `None`: fail-closed, không hứa `Tcb.Exec` khi không có U-mode.
    /// **`KT-419g` F2** — hook IOMMU cho **teardown** (`revoke`/`delete`/`vm_reset_untyped`):
    /// teardown không có `SyscallEnv` trong tay, chỉ có `arch`, nên cửa này trả **cùng** backend
    /// `'static` mà `SyscallEnv::iommu()` trả (`crate::iommu::backend()`). Chỉ ảnh bật feature
    /// `iommu` (`ktest-iommu`) mới có `Some`; mọi ảnh khác giữ mặc định `None` (hành vi cũ,
    /// 0 đổi byte).
    ///
    /// **`KT-451`** — ảnh bật **đồng thời** `user + iommu`: trong lúc một syscall U-mode đang
    /// chạy, cửa này trả **sink hoãn** ([`crate::iommu_user::armed`] + [`crate::iommu_user::deferred`]) để sáu móc teardown
    /// chỉ ghi nhận; hook phần cứng chạy ở `drain_deferred` **sau** khi BKL rơi. Ngoài lượt
    /// syscall (rig/boot dựng đối tượng) vẫn là backend thật — hành vi y như trước `KT-451`.
    #[cfg(all(feature = "iommu", feature = "user"))]
    fn iommu(&mut self) -> Option<&mut dyn vifast_core::core_io::IommuOps> {
        if crate::iommu_user::armed() {
            Some(crate::iommu_user::deferred())
        } else {
            Some(crate::iommu::backend())
        }
    }

    #[cfg(all(feature = "iommu", not(feature = "user")))]
    fn iommu(&mut self) -> Option<&mut dyn vifast_core::core_io::IommuOps> {
        Some(crate::iommu::backend())
    }

    #[cfg(feature = "user")]
    fn user_image(&self) -> Option<UserImageLayout> {
        Some(USER_IMAGE)
    }
}

// ---------------------------------------------------------------------------------------------
// **`KT-417j` (`D2-268` mục 2, Bẫy #2)** — `satp` user vs. physmap: `KernelRootArchVm`
// ---------------------------------------------------------------------------------------------

/// **`KT-417j`** — cửa [`ArchVmOps`] dùng **trong syscall U-mode**, khi `satp` đang trỏ **root
/// user** (root ấy **không** map nửa cao/physmap — [`crate::obj::copy_kernel_low_root`], KT-53).
///
/// # Bẫy #2 của `D2-268` mục 2
///
/// Trả `&mut PhysmapMem` trần từ `SyscallEnv::arch_vm()` sẽ page-fault ngay phép
/// `pte_load`/`pte_store` đầu tiên: `PhysmapMem` đọc/ghi qua **alias physmap**
/// (`PHYSMAP_BASE + PA`), mà root user **không** có entry nào cho nửa cao. Vì vậy mọi truy cập
/// bộ nhớ vật lý ở đây đi qua lớp bọc này:
///
/// 1. lưu `cur_satp` tại lúc tạo — **chính là** root + ASID **user** đang hoạt động ở lượt
///    syscall này;
/// 2. quanh **mỗi** `read_u64`/`write_u64` (tức mỗi `pte_load`/`pte_store`): nếu `satp` hiện tại
///    **khác** kernel root thì `csrw satp` về kernel root (`ROOT_PHYS` + ASID lease
///    [`crate::tlb::asid`]) — lúc ấy physmap mới truy cập được;
/// 3. khôi phục **đúng** `cur_satp` đã lưu (không phải "root user nào đó": nếu không khôi phục
///    đúng, `sret` về U-mode sẽ chạy với root kernel — sai nặng như F7 của reviewer-kt62).
///
/// `sfence.vma` đi kèm mỗi lần đổi `satp` (`write_satp`) ⇒ không phụ thuộc việc hai ASID khác
/// nhau; đây là đường chuyển tiếp của `KT-417j` (hiệu năng không phải phép đo của đợt này).
///
/// **Không** chạm `sstatus.SUM`: giữ nguyên `SUM=1` mà đường `put_str`/`ipc_header` đang bật
/// (D2-268 mục 2). **Không** gọi `aobj-machine()`/`core_bridge::with_machine` ⇒ không thể lồng
/// khoá `IrqMcsLock` (D2-238).
pub struct KernelRootArchVm {
    /// Cửa bộ nhớ vật lý thật (physmap) — chỉ dùng **sau khi** đã chuyển về kernel root.
    mem: PhysmapMem,
    /// `satp` **user** đang hoạt động tại lúc tạo (khôi phục sau mỗi lần chuyển root).
    cur_satp: u64,
}

impl KernelRootArchVm {
    /// Bọc `PhysmapMem` + chụp `satp` hiện tại (`csrr satp`). Tạo **mỗi lượt** `arch_vm()`.
    pub fn new() -> Self {
        Self {
            mem: PhysmapMem,
            cur_satp: mmu::satp_now(),
        }
    }

    /// Bọc với `satp` đã chụp sẵn — dùng khi cần đặt `KernelRootArchVm` vào `static` (không đọc
    /// CSR trong `const`); caller chịu trách nhiệm gọi [`Self::refresh`] trước lượt dùng.
    pub const fn with_satp(cur_satp: u64) -> Self {
        Self {
            mem: PhysmapMem,
            cur_satp,
        }
    }

    /// Chụp lại `satp` đang hoạt động (sau khi arch đã `switch_root` sang root user).
    pub fn refresh(&mut self) {
        self.cur_satp = mmu::satp_now();
    }

    /// Chạy `f` trong lúc `satp` = **kernel root** rồi khôi phục **đúng** `cur_satp` đã chụp —
    /// `None` ⇔ chưa có lượt U-mode/không bật MMU (`satp` = 0), fail-closed.
    ///
    /// Dùng cho đường object layer phát sinh từ syscall U-mode (`KT-417k`): thay cặp
    /// `restore_kernel_root()`/`switch_root(root, asid)` cũ — **cùng** ngữ nghĩa nhưng không cần
    /// cap `VSpace` nào, và hỏng khôi phục thì dừng có chẩn đoán (không `sret` với root kernel).
    pub fn run_on_kernel_root<R>(&self, f: impl FnOnce() -> R) -> Option<R> {
        if !mmu::mmu_enabled() {
            return None;
        }
        let saved = mmu::satp_now();
        if saved == 0 {
            return None;
        }
        let _was_kernel = self.enter_kernel();
        let out = f();
        // **`C3a` (review đối kháng)** — khôi phục **đúng `saved`** (giá trị đọc được **lúc
        // vào**), không phải `self.cur_satp`: `KernelRootArchVm` có thể được dựng ở một mốc khác
        // (vd. bên trong `with_machine`) nên `cur_satp` không phải trạng thái "như lúc vào";
        // và nếu `f` ĐÃ đổi `satp` thì chỉ `saved` mới là đích trả lại đúng.
        if mmu::satp_now() != saved {
            self.restore_to(saved);
        }
        Some(out)
    }

    /// `satp` của **kernel root** hiện hành (`ROOT_PHYS` + ASID lease của hart này).
    fn kernel_satp() -> u64 {
        satp_sv39_asid(mmu::root_phys(), crate::tlb::asid())
    }

    /// Chuyển `satp` về kernel root nếu cần; trả `true` ⇔ **đã** đổi (caller phải khôi phục).
    fn enter_kernel(&self) -> bool {
        if !mmu::mmu_enabled() {
            return false;
        }
        let kernel = Self::kernel_satp();
        if mmu::satp_now() == kernel || kernel == 0 {
            return false;
        }
        mmu::set_satp_asid(crate::tlb::asid())
    }

    /// Khôi phục **một giá trị `satp` cụ thể** (dùng cho [`Self::run_on_kernel_root`]: trả lại
    /// đúng trạng thái lúc vào). Hỏng ⇒ PANIC + dừng, cùng chính sách fail-closed.
    fn restore_to(&self, satp: u64) {
        if satp == 0 || mmu::satp_now() == satp {
            return;
        }
        if !write_satp(satp) {
            vifast_plat_common::Platform::put_str(
                &Riscv64Virt,
                "PANIC: KernelRootArchVm khong tra duoc satp luc vao\n",
            );
            debug_halt(1)
        }
    }

    /// Khôi phục `cur_satp` (root user của lượt syscall). `false` ⇔ không ghi lại được — đây là
    /// lỗi **nặng**: đường về U-mode vẫn `sret`, user sẽ chạy với root kernel (F7 của
    /// reviewer-kt62) ⇒ [`Self::restore_or_halt`] dừng có chẩn đoán, không trả lỗi mềm.
    fn leave_kernel(&self) -> bool {
        let want = self.cur_satp;
        if want == 0 {
            return true;
        }
        if mmu::satp_now() == want {
            return true;
        }
        write_satp(want)
    }

    /// Khôi phục root user sau một lần chuyển; hỏng ⇒ PANIC + dừng (không chạy tiếp với `satp`
    /// sai — cùng chính sách `resolve_addr` của `user/mem.rs`).
    fn restore_or_halt(&self) {
        if !self.leave_kernel() {
            vifast_plat_common::Platform::put_str(
                &Riscv64Virt,
                "PANIC: KernelRootArchVm khong tra duoc satp user\n",
            );
            debug_halt(1)
        }
    }
}

/// Ghi `satp` + `sfence.vma` toàn bộ rồi đọc lại xác nhận.
///
/// `unsafe` thuộc danh sách đóng `kernel/vifast-plat-*` (D2-17): chỉ CSR của hart hiện tại, một
/// asm block để không có thao tác bộ nhớ chen giữa `csrw` và `sfence`.
fn write_satp(satp: u64) -> bool {
    // SAFETY: `satp` mode 8 + PPN bảng gốc do arch dựng (kernel root hoặc root user đã có đủ
    // mapping kernel của nó); chỉ ghi CSR của hart hiện tại + xả TLB cục bộ.
    unsafe {
        core::arch::asm!(
            "csrw satp, {satp}",
            "sfence.vma",
            satp = in(reg) satp,
            options(nostack, preserves_flags),
        );
    }
    mmu::satp_now() == satp
}

impl Default for KernelRootArchVm {
    fn default() -> Self {
        Self::new()
    }
}

impl PhysMem for KernelRootArchVm {
    fn read_u64(&self, pa: u64) -> Option<u64> {
        let switched = self.enter_kernel();
        let out = self.mem.read_u64(pa);
        if switched {
            self.restore_or_halt();
        }
        out
    }

    fn write_u64(&mut self, pa: u64, value: u64) -> bool {
        let switched = self.enter_kernel();
        let out = self.mem.write_u64(pa, value);
        if switched {
            self.restore_or_halt();
        }
        out
    }
}

impl ArchVmOps for KernelRootArchVm {
    fn pte_load(&self, table_pa: u64, index: usize) -> Option<u64> {
        if index >= PTE_ENTRIES {
            return None;
        }
        self.read_u64(table_pa + (index as u64) * 8)
    }

    fn pte_store(&mut self, table_pa: u64, index: usize, value: u64) -> bool {
        if index >= PTE_ENTRIES {
            return false;
        }
        self.write_u64(table_pa + (index as u64) * 8, value)
    }

    /// Uỷ nhiệm **nguyên vẹn** cho `PhysmapMem` (D2-268 mục 2: "uỷ nhiệm phần còn lại").
    fn flush(&mut self, req: FlushRequest) {
        <PhysmapMem as ArchVmOps>::flush(&mut self.mem, req)
    }

    fn physmap(&self, pa: u64) -> Option<u64> {
        <PhysmapMem as ArchVmOps>::physmap(&self.mem, pa)
    }

    /// **`KT-420c`** — uỷ nhiệm **nguyên vẹn**: `Tcb.Exec` đọc bố cục ảnh qua đúng cửa
    /// `KernelRootArchVm` trong syscall U-mode (nơi `satp` = root user).
    fn user_image(&self) -> Option<UserImageLayout> {
        <PhysmapMem as ArchVmOps>::user_image(&self.mem)
    }

    /// **`KT-419g` F2** — uỷ nhiệm **nguyên vẹn** hook IOMMU teardown (cùng backend
    /// `SyscallEnv::iommu()` của nền tảng); `None` khi ảnh không bật feature `iommu`.
    fn iommu(&mut self) -> Option<&mut dyn vifast_core::core_io::IommuOps> {
        <PhysmapMem as ArchVmOps>::iommu(&mut self.mem)
    }
}

/// `PteMemory` cho `PhysmapMem` — để `sv39::walk_with` (Bẫy #3 của `D2-268`) đọc PTE qua **cùng**
/// cửa `pte_load` mà động cơ VM dùng (`0` đường đọc bộ nhớ thứ hai).
impl vifast_pte::sv39::PteMemory for PhysmapMem {
    fn load(&self, table_phys: u64, index: usize) -> Option<u64> {
        <Self as ArchVmOps>::pte_load(self, table_phys, index)
    }
}

/// `PteMemory` cho [`KernelRootArchVm`] — walk PTE **trong** syscall U-mode (physmap đổi root
/// theo từng entry), dùng cho các truy vấn phía arch nếu cần.
impl vifast_pte::sv39::PteMemory for KernelRootArchVm {
    fn load(&self, table_phys: u64, index: usize) -> Option<u64> {
        <Self as ArchVmOps>::pte_load(self, table_phys, index)
    }
}
