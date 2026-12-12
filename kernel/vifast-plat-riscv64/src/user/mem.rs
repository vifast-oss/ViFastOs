// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-342b (D2-243)** — miền **BỘ NHỚ USER / `SyscallEnv`** của [`crate::user`]: lớp đọc bộ nhớ
//! user (`UserMemAccess`, `sstatus.SUM`), `user_range_mapped`, cài đặt [`vifast_core::syscall::SyscallEnv`]
//! (DebugPutStr/WaitAddr/invoke/IPC buffer/TLS-VSpace hook) và `with_kernel_root`.
//!
//! Tách khỏi `user.rs` cho trần R1 (≤ 1.500 dòng/tệp; mục tiêu `user.rs < 1.100` theo D2-243) —
//! **không** đổi một dòng logic nào. Đường dẫn công khai giữ nguyên nhờ `pub use` ở `user.rs`.

use super::*;

/// Lớp đọc bộ nhớ user của syscall `DebugPutStr`: kiểm dải user + PTE (`U|R`), đọc bằng
/// `sstatus.SUM`, in **raw** từng byte ra UART.
pub(crate) struct UserMemAccess {
    /// **`KT-417k` (`D2-268` mục 2)** — cửa phần cứng của lượt syscall này, tạo **một lần** trên
    /// `static` (không dựng lại mỗi lời gọi): [`SyscallEnv::arch_vm`] phải trả `&mut` **sống**
    /// suốt lượt dispatch nên cần một ô nhớ ổn định. [`KernelRootArchVm::refresh`] chụp lại
    /// `satp` user ngay trước khi trao cho core.
    arch: crate::arch_vm::KernelRootArchVm,
}

/// Ô duy nhất của [`UserMemAccess`] — một hart chạy syscall tại một thời điểm (cùng bất biến
/// `SYSCALL_*` của [`crate::user`]); `with_satp(0)` dựng `const`, `refresh` điền `satp` thật.
static mut USER_MEM: UserMemAccess = UserMemAccess {
    arch: crate::arch_vm::KernelRootArchVm::with_satp(0),
};

/// `&mut` **duy nhất** của [`USER_MEM`] cho một lượt dispatch.
pub(crate) fn user_mem() -> &'static mut UserMemAccess {
    // SAFETY: `static` duy nhất; chỉ hart đang xử lý syscall lấy tham chiếu, và mọi lượt dispatch
    // là tuần tự trên một hart (stack syscall riêng đã chuyển trước khi vào). `addr_of_mut!` để
    // không tạo tham chiếu `static mut` (Rust 2024).
    unsafe { &mut *core::ptr::addr_of_mut!(USER_MEM) }
}

// **`KT-417g`** — bảng VM của store mặc định: ảnh này dựng `Machine` với
// [`vifast_core::StaticStore`] (xem `core_bridge::MACHINE`), nên `S::Vm` là bảng của store đó.
// Hook `invoke`/`release_object` nhận **`&mut` bảng ấy** (không lấy lại `with_machine`).
//
// **`KT-685`** — alias `CoreVm` đã **xoá**: 0 dòng nào (kể cả test) đọc nó; bảng VM đến nay đi
// qua `S: KernelStore` của `SyscallEnv` (KT-449) nên alias chỉ còn là `dead_code`.

/// `[va, va+len)` nằm trong một dải **đã map** của tác vụ đang chạy (một nguồn: `active_ranges`)
/// — cho `ipc_buffer::read_header` (KT-67b) và `put_str`.
pub(crate) fn user_range_mapped(va: u64, len: u64) -> bool {
    active_ranges().contains(va, len)
}

// **`KT-449`** (`D2-314`) — env syscall của U-mode **không** phụ thuộc bộ bảng: thân hàm đi qua
// object layer (`mem_bridge`), `_vm` chỉ là bảng VM của profile (§ `SyscallEnv<S>`). Nhờ vậy cùng
// một `UserMemAccess` phục vụ **cả** `Machine<StaticStore>` (Mission) **và**
// `Machine<UntypedStore>` (General) — 0 nhánh `cfg`, 0 bản sao impl.
impl<S: vifast_core::store::KernelStore> SyscallEnv<S> for UserMemAccess {
    /// **KT-314** — `Tcb.Resume`: giữ `entry` để `run_task` nạp `sepc` (D2-83: core không ghi CSR).
    fn tcb_resume(&mut self, tcb: ObjId, entry: u64) -> bool {
        crate::user_run::arm_resume_pc(tcb, entry);
        true
    }

    /// **`KT-419d`** (`D2-274` Q2) — cửa hook IOMMU của nền tảng cho `invoke_io`. Chỉ ảnh
    /// `ktest-iommu` bật feature `iommu`; ảnh khác giữ **mặc định `None`** ⇒ bốn chữ ký
    /// `KT-419b` vẫn fail-closed `NotSupported 18` (0 đổi hành vi/byte).
    ///
    /// **`KT-451`** — ảnh bật **đồng thời** `user + iommu`: bốn lời gọi `IOSpace.{Attach,Flush}`
    /// / `Frame.{MapIo,UnmapIo}` do [`crate::iommu_user`] xử lý **trước** `abi::dispatch` theo
    /// năm pha (hook **ngoài** BKL), nên cửa này **không** được trả backend: nếu một đường nào
    /// lọt tới `invoke_io` thì phải **fail-closed** (`NotSupported` 18) chứ không lặng lẽ chạy
    /// hook trong vùng găng (đúng nợ `F4` mà `KT-451` đóng).
    #[cfg(all(feature = "iommu", feature = "user"))]
    fn iommu(&mut self) -> Option<&mut dyn vifast_core::core_io::IommuOps> {
        None
    }

    #[cfg(all(feature = "iommu", not(feature = "user")))]
    fn iommu(&mut self) -> Option<&mut dyn vifast_core::core_io::IommuOps> {
        Some(crate::iommu::backend())
    }

    /// **`KT-726`** (`D2-362`) — `PowerControl.{SystemOff,SystemReset}` (object 16, method 3/4):
    /// core **đã** kiểm cap (sống, đúng loại, `RIGHT_WRITE`) rồi mới gọi; nền tảng chỉ thi hành
    /// (D2-83: MMIO/SBI là của arch). Ghi `sifive,test` `0x5555`/`0x7777` — **không trả về** trên
    /// QEMU `virt`; thiếu thiết bị **và** SBI SRST lỗi ⇒ `NotSupported` 18 **có tên**, không PANIC
    /// (xem `crate::syscall_env`).
    fn power(&mut self, action: vifast_core::syscall::PowerAction) -> Result<(), u64> {
        match action {
            vifast_core::syscall::PowerAction::Off => crate::syscall_env::power_off(),
            vifast_core::syscall::PowerAction::Reset => crate::syscall_env::power_reset(),
        }
    }

    /// **KT-320/KT-325 + D2-242 nhóm 3** — giữ danh tính `VSpace` để `run_task` tiêu thụ
    /// (D2-83); `0` = xoá; bảng khe **tràn** ⇒ `Failed(Busy)` 14 (core rollback).
    fn tcb_vspace(&mut self, tcb: ObjId, vspace: ObjId) -> VspaceOutcome {
        match crate::user_run::arm_vspace(tcb, vspace) {
            true => VspaceOutcome::Applied,
            false => VspaceOutcome::Failed(vifast_core::KError::Busy),
        }
    }

    /// KT-62: `DebugPutStr` (12) — cùng đường đọc user như KT-53 (dải đã map + `sstatus.SUM`).
    fn put_str(&mut self, ptr: u64, len: u64) -> Result<u64, u64> {
        let range = UserRange::new(USER_BASE, USER_TOP);
        if !range.contains(ptr, len) {
            return Err(ERR_INVALID_ARGUMENT);
        }
        if len == 0 {
            return Ok(0);
        }
        // Sau khi `satp` trỏ root user, kernel **không** có physmap để `walk` PTE (xem
        // `obj::copy_kernel_low_root`). Loader ghi bảng dải `[base,end)` của **mọi** trang đã map
        // U|R (segment + stack); kiểm trọn dải trước khi đọc ⇒ con trỏ xấu nhận `NotMapped`,
        // không biến thành page fault S-mode (fatal).
        if !active_ranges().contains(ptr, len) {
            return Err(ERR_NOT_MAPPED);
        }
        // Đọc/ghép từng khối 64 B trong cửa sổ SUM, tắt SUM trước khi in (không giữ SUM lâu hơn
        // cần thiết và không để rò bit SUM sang đường kernel khác).
        let mut copied = 0u64;
        let mut buf = [0u8; 64];
        while copied < len {
            let n = core::cmp::min(64u64, len - copied) as usize;
            aobj::set_sum(true);
            // SAFETY: mọi trang đã kiểm leaf `U|R`; đọc 1 byte trong [0, 4096) của trang đó;
            // SUM bật nên S-mode đọc được trang U; tắt ngay sau vòng.
            unsafe {
                for (i, slot) in buf.iter_mut().enumerate().take(n) {
                    let addr = ptr + copied + i as u64;
                    *slot = core::ptr::read_volatile(addr as *const u8);
                }
            }
            aobj::set_sum(false);
            for byte in buf.iter().take(n) {
                debug_put_byte(*byte);
                capture_byte(*byte);
            }
            copied += n as u64;
        }
        Ok(len)
    }

    /// WaitAddr/WakeAddr (9/10): dịch VA user ⇒ **nhãn** `(ppn, offset)` cho core (D2-83 — core
    /// chỉ giữ khoá, không sở hữu Frame/PTE).
    ///
    /// Đang chạy với `satp` = root user ([`crate::obj::copy_kernel_low_root`]) nên **không** có
    /// physmap để walk: tạm khôi phục root kernel, walk PTE thật, rồi trả lại root user trước khi
    /// về U-mode. Lỗi ⇒ `NotMapped` (11) / `InvalidArgument` (5), không panic.
    fn resolve_addr(&mut self, va: u64) -> Result<(u32, u32), u64> {
        let range = UserRange::new(USER_BASE, USER_TOP);
        if !range.contains_addr(va) {
            return Err(ERR_INVALID_ARGUMENT);
        }
        // **`KT-417j` (`D2-268` mục 2, Bẫy #3)** — `(root_pa, asid)` lấy **trực tiếp** từ CSR
        // `satp` đang hoạt động (root user của lượt syscall này), **0** `aobj-machine()`, **0**
        // `core_bridge::with_machine`: `resolve_addr` chạy **bên trong** vùng găng của
        // `with_machine` (`WaitAddr`/`WakeAddr`) nên lấy khoá lần nữa là tự deadlock `IrqMcsLock`
        // (D2-238). Root lấy từ `satp` là **cùng** danh tính mà `run_task` đã nạp trước `sret`.
        let satp = mmu::satp_now();
        if !mmu::mmu_enabled() || satp_mode(satp) != SATP_MODE_SV39 {
            return Err(ERR_NOT_MAPPED);
        }
        let root = satp_root(satp);
        // `root == 0` hoặc **đang là kernel root** ⇒ không có lượt U-mode nào đang chạy (trước
        // `KT-417j` trả `NotMapped` qua `LAST_VSPACE == u32::MAX` — cùng ngữ nghĩa fail-closed).
        if root == 0 || root == mmu::root_phys() {
            return Err(ERR_NOT_MAPPED);
        }
        let asid = satp_asid(satp);
        // Root user **không** map physmap ⇒ chỉ đọc PTE được sau khi về kernel root (KT-53).
        if !aobj::restore_kernel_root() {
            return Err(ERR_NOT_MAPPED);
        }
        let walk = walk_with(&aobj::PhysmapMem, root, va);
        if !aobj::switch_root(root, asid) {
            // F7 reviewer-kt62: từ đây `satp` = root kernel mà đường về U-mode vẫn `sret` ⇒ sai
            // nặng (user chạy với root kernel). Dừng có chẩn đoán, không trả lỗi mềm.
            vifast_plat_common::Platform::put_str(
                &Riscv64Virt,
                "PANIC: u-mode resolve_addr khong tra duoc satp user\n",
            );
            crate::debug_halt(1)
        }
        if !walk.valid || !walk.leaf || walk.level != 0 {
            return Err(ERR_NOT_MAPPED);
        }
        Ok(((walk.phys >> 12) as u32, (va & 0xfff) as u32))
    }

    /// `ClockRead` (11) — đồng hồ đơn điệu của nền tảng: **`rdtime`** (`timer::now_ticks`, ns)
    /// — D2-88(b); SBI TIME chỉ dùng cho **ngắt** timer, không phải clock read.
    fn now_ns(&mut self) -> u64 {
        Riscv64Virt.now_ns()
    }

    /// `DebugGetInfo` (15) — bitmap tính năng **runtime** của ảnh này (bit 0..3, xem
    /// `vifast_core::syscall::FEATURE_*`).
    fn features(&mut self) -> u64 {
        FEATURE_DEBUG_PUT_STR | FEATURE_DEBUG_HALT | FEATURE_WAIT_ADDR | FEATURE_MCS_YIELD
    }

    /// `DebugGetInfo.num_harts` — **số hart nền tảng** (D2-88(a)): probe SBI HSM nếu SMP chưa
    /// bring-up; `-smp 1/2/4` ⇒ 1/2/4. Không phải số hart model core đang chạy.
    fn num_harts(&mut self) -> u64 {
        crate::smp::hart_count() as u64
    }

    /// **`KT-474`** (`D2-321` Tường #4) — **line IRQ của nền tảng** cho `IrqControl.GetLine`.
    ///
    /// Trước bản vá, ảnh sản phẩm dùng **mặc định** `0` của trait ⇒ `GetLine` fail-closed
    /// `NotSupported 18` **kể cả** khi core/PLIC đã sẵn sàng (đo thật: `# input: irq none
    /// stage=get_line code=18`). Đây là mắt xích cuối của "driver U-mode nhận ngắt thật": core đã
    /// có `IrqControl`/`IrqHandler` từ `KT-419`, PLIC đã có line thật, chỉ nền tảng chưa khai.
    fn irq_line_count(&mut self) -> u16 {
        crate::irq::line_count()
    }

    /// **`KT-474`** — bật/tắt line ở PLIC qua cùng cầu nối `irq::set_line` mà ảnh `ktest-irq`
    /// dùng (`KT-419`): `set_line` đặt **priority 1** trước enable (PLIC cổ điển không claim
    /// nguồn priority 0 — xem `KT-474` trong `plic::set_priority`). Hook chạy trong vùng
    /// `with_machine` của invoke: chỉ MMIO, **không** lấy khoá nào (D2-238).
    fn irq_line_set(&mut self, line: u16, enabled: bool) -> Result<(), u64> {
        if crate::irq::set_line(line, enabled) {
            Ok(())
        } else {
            Err(vifast_core::KError::IllegalOperation.id() as u64)
        }
    }

    /// **Invocation** (KT-67a, D2-97): core đã kiểm cap/quyền/loại; object layer thi hành
    /// (`Frame`/`PageTable`/`VSpace` — D2-83). Lỗi trả **mã ABI** đúng nguồn (object layer hoặc
    /// core), không bọc mã mới.
    ///
    /// **F1 (review W8a)** — mã lấy từ [`MemError::to_abi_code_for_invoke`] (**toàn phần**): lỗi
    /// nội bộ `NoSlots`/`Corrupt` đi qua cầu bằng ánh xạ tường minh (`NotEnoughMemory` 9 /
    /// `NotSupported` 18). Trước bản vá, mã được lấy bằng `abi_code()` rồi **mặc định 5**
    /// (`InvalidArgument`) — biến hai lỗi này thành "tham số sai" trong khi tham số đúng.
    fn invoke(
        &mut self,
        op: vifast_core::invoke::InvokeOp,
        _vm: &mut <S as vifast_core::store::KernelStore>::Vm,
    ) -> Result<vifast_core::invoke::InvokeOutcome, u64> {
        // Trong syscall U-mode, `satp` vẫn trỏ **root user** (không có physmap — xem
        // `resolve_addr`): object layer chỉ chạm được sau khi khôi phục root kernel, rồi phải
        // trả lại root user trước khi `sret` về U-mode. Cùng khuôn `resolve_addr`.
        with_kernel_root(|| crate::mem_bridge::invoke(op))
            .and_then(|result| result.map_err(|error| u64::from(error.to_abi_code_for_invoke())))
    }

    /// Rollback object vừa retype khi core không dựng nổi object đại diện (bảng cap đầy).
    fn release_object(&mut self, key: u64, _vm: &mut <S as vifast_core::store::KernelStore>::Vm) {
        let _ = with_kernel_root(|| crate::mem_bridge::release_key(key));
    }

    /// **KT-67b** — header **IPC buffer** của TCB gọi (D2-98/spec dòng 58): magic +
    /// `MessageInfo` bản ghi + receive window 4 CPTR + 4 CPTR nguồn cap. Đọc qua
    /// [`crate::ipc_buffer::read_header`] (trang `USER_IPC_BUFFER_VA`, SUM, chỉ trong syscall
    /// U-mode). `None` = chưa có lượt U-mode / chưa map / magic 0 (ảnh cũ giữ nguyên hành vi).
    fn ipc_header(&mut self, _tcb: ObjId) -> Option<vifast_core::ipc::IpcHeader> {
        if LAST_VSPACE.load(Ordering::Relaxed) == u32::MAX {
            return None;
        }
        crate::ipc_buffer::read_header()
    }

    /// **`KT-417k`** (`D2-268` mục 2, nút chặn (c)) — **bật** đường động cơ VM mới: core nhận
    /// [`KernelRootArchVm`] nên **cả sáu** phép VM (`Untyped.Retype`, `Frame.{Map,Unmap}`,
    /// `PageTable.{Map,Unmap}`, `CNode.Revoke`) chạy thẳng trên **cùng** cây Cap/MDB
    /// (`invoke_vm`), không qua hook object layer / object đại diện.
    ///
    /// `refresh` chụp `satp` **user** của lượt này (root user không map physmap — Bẫy #2 của
    /// `D2-268`), nên mọi `pte_load`/`pte_store` của động cơ tự chuyển về kernel root rồi khôi
    /// phục **đúng** root user trước khi `sret`. Không lấy khoá nào (đang ở trong
    /// `with_machine`) ⇒ **0** self-deadlock.
    fn arch_vm(&mut self) -> Option<&mut dyn vifast_core::vm::ArchVmOps> {
        self.arch.refresh();
        Some(&mut self.arch)
    }

    /// **KT-282** — MR4..MR63 trong IPC buffer (D2-83); `va` do core truyền, `None` ⇔ chưa map.
    fn ipc_buffer_words(&mut self, _tcb: ObjId, va: u64) -> Option<[u64; 60]> {
        crate::ipc_buffer::read_words(va)
    }
}

/// Chạy `f` trên **root kernel** rồi khôi phục **đúng** `satp` đã chụp (root user của lượt
/// syscall này) — bắt buộc cho mọi thao tác object layer phát sinh từ syscall U-mode (D2-83):
/// root user không map nửa cao/physmap (KT-53), nên `PhysMem` chỉ chạm được khi `satp` = kernel
/// root.
///
/// **`KT-417k`** — không còn hỏi cap của `VSpace` (`LAST_VSPACE`): `satp` **đang chạy** chính là
/// root user cần khôi phục, nên [`KernelRootArchVm::run_on_kernel_root`] lưu/khôi phục đúng nó.
/// Nhờ vậy hàm này **0** lời gọi `aobj::layer()` (đường `invoke` cũ đã bị `invoke_vm` thay) và
/// **0** khoá lồng trong `with_machine`. Trả `Err(11)` khi chưa có lượt U-mode; hỏng khôi phục ⇒
/// dừng có chẩn đoán (chạy tiếp sẽ `sret` với root kernel — sai nặng, như `resolve_addr`).
fn with_kernel_root<R>(f: impl FnOnce() -> R) -> Result<R, u64> {
    let arch = crate::arch_vm::KernelRootArchVm::new();
    arch.run_on_kernel_root(f).ok_or(ERR_NOT_MAPPED)
}
