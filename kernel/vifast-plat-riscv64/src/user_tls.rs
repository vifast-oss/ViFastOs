// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-74** — TLS của U-mode (`Tcb.SetTls`) và trapframe **mới** cho `exec`.
//!
//! Tách khỏi [`crate::user`] để giữ luật cấu trúc **R1** (≤ 1.500 dòng/tệp). Không đổi ngữ nghĩa:
//! `crate::user` **tái xuất** đúng các tên dưới đây nên ảnh test giữ nguyên đường dẫn cũ.
//!
//! Mọi `unsafe` ở tệp này thuộc danh sách đóng `kernel/vifast-plat-*` (D2-17): đọc `USER_KERNEL_CTX`
//! (asm của `user_enter`) và một lệnh `mv tp` **không đặc quyền**; không CSR, không truy cập vật lý.
//! Không có `mv ?, tp` trong **chương trình U-mode** — bằng chứng `tp` đọc từ trapframe (D2-101).

use core::arch::asm;
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use vifast_plat_common::smp::MAX_HARTS;
use vifast_plat_riscv64_logic::trap::{
    TrapFrame, REG_A0, REG_SP, REG_TP, SSTATUS_SIE, SSTATUS_SPIE, SSTATUS_SPP,
};

// Ngữ cảnh kernel do asm `user_enter` (trong `crate::user`) ghi; tệp này chỉ **đọc** phần tử `tp`
// (offset 24 = phần tử thứ ba) để khôi phục hart id trong handler U-mode.
extern "C" {
    /// **`KT-473b`** — ngữ cảnh kernel **theo hart** (`.perhart`, `MAX_HARTS` khe × 128 B).
    static USER_KERNEL_CTX: [[u64; 16]; MAX_HARTS];
}

use crate::init_pages::LoadedInit;
use crate::user::{core_tcb, read_sstatus, SSTATUS_SUM, USER_STACK_TOP};

// ---------------------------------------------------------------------------------------------
// **KT-74** — `x4`/`tp` của U-mode **quan sát tại trap** (bằng chứng phần cứng cho `Tcb.SetTls`).
// ---------------------------------------------------------------------------------------------

/// `tp` (`x4`) **của U-mode** tại lần `ecall` gần nhất — trap entry lưu đủ 32 GPR vào trapframe
/// nên đây là giá trị **thật của thanh ghi user**, kernel không tự khai. Không cần asm trong
/// chương trình U-mode (giữ luật 0 `unsafe`, D2-93/D2-101).
static TLS_OBSERVED: AtomicU64 = AtomicU64::new(0);
/// Số lần đã quan sát `tp` (chứng minh giá trị không phải "đọc một lần rồi thôi").
static TLS_TRAPS: AtomicU32 = AtomicU32::new(0);

/// `tp` của U-mode tại trap gần nhất (KT-74).
pub fn tls_observed() -> u64 {
    TLS_OBSERVED.load(Ordering::Acquire)
}

/// Số trap U-mode đã ghi `tp` (KT-74).
pub fn tls_trap_count() -> u32 {
    TLS_TRAPS.load(Ordering::Acquire)
}

/// Khôi phục `tp` **của kernel** (hart id) ngay khi trap từ U-mode.
///
/// **KT-74 — vì sao cần:** kernel dùng `tp` làm **hart id** (`read_hart_id` = `mv ?, tp`,
/// `_start` nạp từ `a0`) và **không** dùng `tp` làm TLS. Nhưng `sret` xuống U-mode nạp **toàn bộ**
/// GPR từ trapframe (kể cả `x4`), nên trong lúc U-mode chạy, `tp` là **TLS của tiến trình**;
/// trap entry chỉ đổi `sp`/`sscratch`, **không** đụng `tp`. Trước KT-74 điều này vô hại vì
/// `tp` của user luôn là 0 và handler U-mode **không** gọi `hart_id()`; từ KT-74 `Tcb.SetTls`
/// đặt `tp` khác 0 ⇒ mọi `hart_id()` trong handler sẽ trả rác (đo được: `hart=7` với
/// `tls=0x7431_0001`, `min(MAX_HARTS)` cắt về 7 — `dispatch_on_private_stack` panic
/// “syscall stack chua cap”).
///
/// Vì vậy: đầu handler U-mode, nạp lại `tp` từ `USER_KERNEL_CTX[3]` (do `user_enter` lưu); đường
/// `sret` về U-mode tự khôi phục `x4` từ frame (`ld x4, …` của `trap_entry`) nên **không** rò
/// hart id sang user. Sau `Exit`, `user_exit_resume` cũng nạp lại `tp` từ ctx.
pub(crate) fn restore_kernel_tp() {
    // **`KT-473b`** — `USER_KERNEL_CTX` nay là **theo hart**: khe chọn bằng `tp` **hiện tại**, mà
    // `trap_dispatch` đã đặt `tp` = hart id kernel (`set_kernel_tp`) **trước** khi gọi bất kỳ
    // handler nào ⇒ hàm này là **idempotent** (đọc lại đúng hart id đã đặt). Không bao giờ index
    // bằng `tp` của user (giá trị TLS, có thể rất lớn) — đó là lý do S3 suy hart từ `sp` trước.
    let hart = crate::smp::hart_index();
    // SAFETY: `USER_KERNEL_CTX` do asm `user_enter` ghi **trước** mọi trap U-mode (chỉ vào đây
    // khi đã ở U-mode), phần tử 3 = `tp` kernel của hart đó; `mv tp` chỉ đổi GPR, không phải lệnh
    // đặc quyền.
    unsafe {
        let tp = USER_KERNEL_CTX[hart][3];
        asm!("mv tp, {}", in(reg) tp, options(nomem, nostack, preserves_flags));
    }
}

/// **`KT-473b`** (`D2-324`) — đặt `tp` (hart id **kernel**) ngay khi trap từ U-mode, khi `tp` còn
/// là **TLS của user**.
///
/// # Vì sao phải là **mọi** loại trap, không chỉ `ecall`
///
/// `sret` xuống U-mode nạp **toàn bộ** GPR từ trapframe (kể cả `x4`), nên trong U-mode `tp` là TLS
/// của tiến trình. Mọi handler đọc `hart_id()` (= `tp`) sẽ thấy rác: `ecall` đã được vá bởi
/// `restore_kernel_tp` (KT-74), nhưng **timer preemption** (`preempt::on_timer_u`) và **IPI/PLIC**
/// (`plic::on_external_interrupt`, `ipi::on_ipi_interrupt` — claim context `2*hart+1`) cũng đọc
/// `tp` trên đường trap từ U-mode. Một cửa duy nhất ở `trap_dispatch` vá **tất cả**.
///
/// `hart` do caller **suy ra** từ `sp` của trapframe (`mmu::trap_owner`), không đoán.
pub(crate) fn set_kernel_tp(hart: usize) {
    let hart = hart.min(MAX_HARTS - 1);
    // SAFETY: `mv tp` chỉ đổi GPR `x4`, không phải lệnh đặc quyền, không chạm bộ nhớ.
    unsafe {
        asm!("mv tp, {}", in(reg) hart, options(nomem, nostack, preserves_flags));
    }
}

/// **KT-74** — trapframe **mới** cho ảnh sau `exec` (dùng với [`run_task`]).
///
/// Reset **đúng** những gì `exec` phải reset: `sepc = e_entry` của ảnh mới, `sp` = đỉnh stack
/// user, **mọi** thanh ghi `x0..x31` = 0 (kể cả `a0` — chương trình mới **không** được thấy
/// tham số của ảnh cũ), `tp` = TLS **hiện tại của TCB** (exec đã đặt 0 ⇒ `0`), `sstatus` U-mode
/// như [`enter`]. `loaded` là ảnh **mới** — không dùng trapframe của ảnh cũ.
pub fn exec_frame(loaded: &LoadedInit) -> TrapFrame {
    let mut tf = TrapFrame::zeroed();
    tf.x[REG_SP] = USER_STACK_TOP;
    tf.sepc = loaded.entry;
    let current = read_sstatus();
    tf.sstatus = current & !(SSTATUS_SPP | SSTATUS_SPIE | SSTATUS_SIE | SSTATUS_SUM);
    apply_tls(&mut tf);
    // **`KT-420c`** — `entry_arg?` của `Tcb.Exec` vào `a0` của ảnh **mới** (xem
    // [`apply_pending_entry_arg`]).
    apply_pending_entry_arg(&mut tf);
    tf
}

/// **`KT-420c` (`D2-269` Q2)** — áp `entry_arg` mà hook `SyscallEnv::invoke` đã giữ lúc
/// `Tcb.Exec` vào `a0` của trapframe **mới**.
///
/// Nguồn **duy nhất** là bảng chờ của [`crate::mem_bridge`] (core ghi qua hook khi invocation
/// có `length = 3`); tiêu thụ **một lần** nên lượt vào U-mode sau không thấy tham số cũ. Ảnh
/// không gắn TCB core ⇒ `a0 = 0` như trước `KT-420c`.
pub(crate) fn apply_pending_entry_arg(tf: &mut TrapFrame) {
    let Some(tcb) = core_tcb() else {
        return;
    };
    if let Some(arg) = crate::mem_bridge::take_pending_entry_arg(tcb) {
        tf.x[REG_A0] = arg;
    }
}

/// **KT-74** — nạp con trỏ TLS của TCB vào `x4`/`tp` của trapframe U-mode.
///
/// Nguồn **duy nhất** là core (`Machine::tcb_tls`, cùng nguồn với invocation `Tcb.SetTls`) — arch
/// **không** giữ bản sao thứ hai, nên `SetTls` rồi resume là **một** đường. Ảnh không gắn TCB core
/// (`core_tcb() == None`) ⇒ `tp = 0` như trước KT-74.
///
/// RISC-V: `tp` = `x4` là thanh ghi thread-pointer do ABI quy ước; kernel **không** đọc vùng TLS
/// (chỉ chuyển giá trị), nên U-mode tự quản lý nội dung.
pub fn apply_tls(tf: &mut TrapFrame) {
    let tls = core_tcb()
        .and_then(|tcb| crate::core_bridge::with_machine(|m| m.tcb_tls(tcb).ok()))
        .unwrap_or(0);
    tf.x[REG_TP] = tls;
}

/// Ghi `tp` của U-mode **tại trap** (evidence `# tls:`): trap entry đã lưu đủ 32 GPR vào trapframe
/// nên `tf.x[REG_TP]` **là** giá trị thanh ghi user, không phải lời khai của kernel.
pub fn record_tls_trap(tf: &TrapFrame) {
    TLS_OBSERVED.store(tf.x[REG_TP], Ordering::Release);
    let _ = TLS_TRAPS.fetch_add(1, Ordering::Release);
}
