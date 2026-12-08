// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-471`** (`D2-321` Đợt 2 Core, Tường #2a) — **ngắt Timer Preemption thật cho U-mode**.
//!
//! # Vấn đề (trạng thái trước `KT-471`)
//!
//! `trap_dispatch` nhánh `Event::Timer` (`crate::lib.rs`) chỉ `stats().record_tick(now)` rồi nạp
//! deadline kế: **không** đụng budget `SchedContext`, **không** chuyển ngữ cảnh. Trap từ U-mode
//! vì thế luôn `sret` về **đúng** instruction kế của tác vụ vừa bị ngắt — một chương trình
//! `loop {}` không syscall giữ CPU **vĩnh viễn** ⇒ toàn OS treo (đo được: `# vishell:` không bao
//! giờ xuất hiện, watchdog `PANIC: watchdog: shell khong thoat`).
//!
//! # Cơ chế (một đường, không nhánh phụ)
//!
//! Khi timer trap **từ U-mode**:
//!
//! 1. **Core quyết định** — [`Machine::tick_hart`](vifast_core::Machine::tick_hart) trừ **1** tick
//!    budget của `SchedContext` của TCB đang `Running` trên hart này (`D2-49(h)`: tick của model,
//!    không phải wall clock; `D2-83`: core sở hữu trạng thái, arch chỉ ghi CSR).
//! 2. `Charged` ⇒ tác vụ còn lượt: `sret` về đúng trapframe cũ (không đổi gì).
//! 3. `Preempted` ⇒ core đã `preempt_current` (Running → Ready) + `dispatch` chọn TCB kế **có
//!    budget**. Khi đó:
//!    * **có TCB kế** và TCB đó đã từng chạy U-mode (có khe đăng ký): **đổi thật** trapframe +
//!      `satp` + TCB gắn syscall + FPU sang TCB kế rồi `sret` ⇒ tác vụ bị cắt lượt chạy tiếp ở
//!      lượt khác, tác vụ kế chạy ngay trong **cùng** trap (`preempt_u_switch`);
//!    * **không** có TCB kế (mọi tác vụ U-mode đang chặn/chờ I/O): trả CPU về **scheduler S-mode**
//!      qua `user_exit_resume` với mã dừng [`STOP_PREEMPT`](crate::user::stop_preempt) — vòng lặp
//!      kernel phục vụ UART/IPC rồi cấp lượt lại (`preempt_u_return`). Đây là đường **bắt buộc**:
//!      `sret` về TCB đã cạn budget sẽ vi phạm `KT-20` (`Running ⇒ còn budget`).
//!
//! Không có `unsafe` mới ngoài `static mut` (cùng khuôn [`crate::tf_store`], crate
//! `kernel/vifast-plat-riscv64` đã nằm trong danh sách đóng `D2-17`); không `asm!` mới, không đổi
//! `spec/`, không thêm phụ thuộc.
//!
//! # Khe đăng ký (vì sao cần)
//!
//! Trapframe của tác vụ bị cắt lượt phải được giữ **ở đâu đó** trong lúc tác vụ kế chạy: khung
//! trap trên `.trap_stack` bị dùng lại cho trap kế tiếp. [`crate::user_run::run_task`] đăng ký
//! `(slot, tcb, root, asid)` trước mỗi lượt vào U-mode; tệp này giữ **một** `TrapFrame` mỗi khe
//! (`MAX_PROCS` = 6). Khe chưa từng chạy U-mode ⇒ không thể "khôi phục" (không có `sepc`/`sp`
//! hợp lệ) ⇒ fail-closed: trả CPU về S-mode thay vì `sret` vào rác.

use core::ptr;
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use vifast_core::{ObjId, TickOutcome};
use vifast_plat_riscv64_logic::trap::TrapFrame;

use vifast_plat_common::Platform;

use crate::user::aobj;
use crate::{core_bridge, fpu, user, Riscv64Virt};

/// Số khe = số ô tác vụ U-mode của runtime (`crate::user::MAX_PROCS`).
const SLOTS: usize = crate::user::MAX_PROCS + 2;

/// `tcb` của khe là `u32::MAX` ⇔ khe rỗng (cùng khuôn `user::CORE_TCB`).
const NO_TCB: ObjId = u32::MAX;

/// Trạng thái **đăng ký** của một khe (không chứa trapframe — frame ở [`FRAMES`]).
struct Reg {
    tcb: AtomicU32,
    /// Ô `MAX_PROCS` **thật** của tác vụ (`ACTIVE_SLOT`) — hai TCB có thể **dùng chung** một ô
    /// (luồng `thread::spawn` của bundle chạy trong VSpace/ô của shell), nên khe đăng ký
    /// **không** đồng nhất với ô: khe là "chỗ giữ trapframe", ô là "bảng dải VA + capture".
    active: AtomicU32,
    root: AtomicU64,
    asid: AtomicU32,
    /// `1` ⇔ khe đã từng `sret` xuống U-mode (có trapframe hợp lệ trong [`FRAMES`]).
    seeded: AtomicU32,
}

impl Reg {
    const EMPTY: Self = Self {
        tcb: AtomicU32::new(NO_TCB),
        active: AtomicU32::new(0),
        root: AtomicU64::new(0),
        asid: AtomicU32::new(0),
        seeded: AtomicU32::new(0),
    };
}

/// Khe đăng ký — ghi bởi `run_task` (một hart), đọc bởi handler timer.
static REG: [Reg; SLOTS] = [const { Reg::EMPTY }; SLOTS];

/// Trapframe đã lưu của từng khe (`288 B` × 6 = `1.728 B` `.bss`).
///
/// `static mut` + `addr_of_mut!` (cùng khuôn [`crate::tf_store::save`]): một hart chạy U-mode
/// (`KT-53`/`KT-473` sẽ mở SMP ở task sau), handler timer chạy với `SIE = 0` nên không có
/// người ghi đồng thời; không tạo tham chiếu `&mut` tĩnh nào (rare `static_mut_refs`).
static mut FRAMES: [TrapFrame; SLOTS] = [const { TrapFrame::zeroed() }; SLOTS];

// ---------------------------------------------------------------------------------------------
// Bộ đếm bằng chứng (in ra ở dòng `# preempt:` của ảnh sản phẩm / TAP của ảnh test)
// ---------------------------------------------------------------------------------------------

/// `1` ⇔ scheduler **bật** ngắt timer preemption cho U-mode ([`arm`]): khi bật, trapframe
/// `sret` xuống U-mode giữ `sstatus.SIE = 1` ⇒ ngắt timer **S-mode** chen được vào U-mode.
/// Mặc định `0` ⇒ ảnh kiểm cũ (ktest/demo) giữ **nguyên** ngữ nghĩa "SIE = 0 trong U-mode"
/// (`KT-45`/`KT-53`), 0 đổi byte hành vi.
static ARMED: AtomicU32 = AtomicU32::new(0);

/// Bật/tắt timer preemption cho U-mode — **chỉ** scheduler sản phẩm gọi (`proc_rt::run`).
///
/// # Vì sao phải có cờ, không bật vô điều kiện
///
/// `enter_loaded_with_root` xoá `sstatus.SIE` của trapframe (KT-45) ⇒ trong U-mode **không**
/// nguồn ngắt S-mode nào chen được; đó là **hợp đồng** của ảnh kiểm (một `sret` = một lượt chạy
/// tất định tới `ecall`, TAP ổn định). Preemption là thay đổi **ngữ nghĩa có chủ đích** của ảnh
/// sản phẩm, nên phải được **bật tường minh** — ảnh không gọi `arm` giữ nguyên hành vi cũ.
pub fn arm(on: bool) {
    ARMED.store(u32::from(on), Ordering::Release);
}

/// Đã bật timer preemption cho U-mode chưa.
pub fn armed() -> bool {
    ARMED.load(Ordering::Acquire) != 0
}

/// Số ngắt timer nhận **từ U-mode** (mọi nhánh, kể cả khi còn budget).
static U_TIMER: AtomicU64 = AtomicU64::new(0);
/// `preempt_u_count` — số lần budget `SchedContext` **cạn** và tác vụ U-mode **bị cắt lượt thật**.
static U_PREEMPT: AtomicU64 = AtomicU64::new(0);
/// Số lần cắt lượt **kèm** đổi trapframe/`satp` sang TCB kế ngay trong trap (`sret` sang TCB kế).
static U_SWITCH: AtomicU64 = AtomicU64::new(0);
/// Số lần cắt lượt **không** có TCB kế ⇒ trả CPU về scheduler S-mode (`Stop::Preempt`).
static U_RETURN: AtomicU64 = AtomicU64::new(0);
/// Số lần cắt lượt nhưng TCB kế **chưa** từng chạy U-mode (fail-closed: trả CPU về S-mode).
static U_REFUSE: AtomicU64 = AtomicU64::new(0);

/// Số ngắt timer từ U-mode (bằng chứng handler chạy trên đường U-mode thật).
pub fn u_timer_count() -> u64 {
    U_TIMER.load(Ordering::Relaxed)
}

/// `preempt_u_count` — số lần tác vụ U-mode bị cắt lượt vì cạn budget.
pub fn preempt_u_count() -> u64 {
    U_PREEMPT.load(Ordering::Relaxed)
}

/// Số lần đổi **trapframe + `satp`** sang TCB kế ngay trong trap.
pub fn preempt_u_switch() -> u64 {
    U_SWITCH.load(Ordering::Relaxed)
}

/// Số lần cắt lượt rồi **trả CPU** về scheduler S-mode (`Stop::Preempt`).
pub fn preempt_u_return() -> u64 {
    U_RETURN.load(Ordering::Relaxed)
}

/// Số lần fail-closed (TCB kế chưa từng chạy U-mode ⇒ không `sret` vào frame rác).
pub fn preempt_u_refuse() -> u64 {
    U_REFUSE.load(Ordering::Relaxed)
}

// ---------------------------------------------------------------------------------------------
// Khe: đăng ký / lưu / khôi phục trapframe
// ---------------------------------------------------------------------------------------------

/// Đăng ký `(slot, tcb, root, asid)` trước khi hạ U-mode — `run_task` gọi **mỗi** lượt để khe
/// luôn trỏ đúng ảnh đang chạy (sau `exec`, slot của shell mang root MỚI).
pub(crate) fn register(slot: usize, tcb: ObjId, root: u64, asid: u16) {
    let Some(khe) = khe_for(slot, tcb) else {
        return;
    };
    REG[khe].root.store(root, Ordering::Release);
    REG[khe].asid.store(u32::from(asid), Ordering::Release);
    REG[khe].active.store(slot as u32, Ordering::Release);
    REG[khe].tcb.store(tcb, Ordering::Release);
}

/// Chọn khe giữ trapframe cho `(ô, tcb)`:
/// 1. khe `== slot` nếu trống hoặc đã là `tcb` (đường thường);
/// 2. khe đang giữ `tcb` (tác vụ đổi ô, hoặc đăng ký lại);
/// 3. khe **dự phòng** `MAX_PROCS..SLOTS` cho TCB **dùng chung ô** với tác vụ khác (luồng
///    `thread::spawn` chạy trong ô của shell) — nhờ vậy `switch_to` phân biệt được hai TCB;
/// 4. `None` ⇒ **fail-closed**: không ghi đè khe của TCB khác (bảng tràn ⇒ không preempt).
fn khe_for(slot: usize, tcb: ObjId) -> Option<usize> {
    if slot >= crate::user::MAX_PROCS {
        return None;
    }
    if slot_tcb(slot).is_none() || slot_tcb(slot) == Some(tcb) {
        return Some(slot);
    }
    if let Some(khe) = slot_of(tcb) {
        return Some(khe);
    }
    (crate::user::MAX_PROCS..SLOTS).find(|khe| slot_tcb(*khe).is_none())
}

/// Đồng bộ khe với trapframe **sắp chạy** (trước `sret`) — gọi ở [`crate::user::enter_loaded_with_root`].
///
/// Vì sao phải ghi **cả frame**, không chỉ cờ: một tác vụ có thể dừng (`Yield`/`Exit`/chặn) rồi
/// được scheduler cấp lượt lại bằng `task.tf`; nếu khe còn frame cũ, một lần `dispatch` sau đó sẽ
/// `sret` vào `sepc` cũ (chạy lại từ đầu) — sai ngữ nghĩa. Khe luôn phải bằng frame **đang/sắp**
/// chạy.
pub(crate) fn seed(slot: usize, tcb: ObjId, tf: &TrapFrame) {
    let Some(khe) = khe_for(slot, tcb) else {
        return;
    };
    store(khe, tf);
    REG[khe].seeded.store(1, Ordering::Release);
}

/// Đồng bộ khe với trapframe **vừa dừng** — [`crate::tf_store::save`] gọi: bản sao mà scheduler
/// S-mode sẽ dùng để chạy tiếp **chính là** frame của khe, nên khe phải trỏ cùng frame đó.
pub(crate) fn mirror(slot: usize, tf: &TrapFrame) {
    let Some(tcb) = crate::user::core_tcb() else {
        return;
    };
    if let Some(khe) = khe_for(slot, tcb) {
        store(khe, tf);
    }
}

/// `tcb` của khe (`None` ⇔ khe rỗng).
fn slot_tcb(slot: usize) -> Option<ObjId> {
    let tcb = REG[slot].tcb.load(Ordering::Acquire);
    if tcb == NO_TCB {
        None
    } else {
        Some(tcb)
    }
}

/// Khe đang giữ `tcb` (`None` ⇔ chưa đăng ký).
fn slot_of(tcb: ObjId) -> Option<usize> {
    (0..SLOTS).find(|slot| slot_tcb(*slot) == Some(tcb))
}

/// Lưu trapframe `tf` vào khe `slot` (`slot` đã kiểm `< SLOTS`).
fn store(slot: usize, tf: &TrapFrame) {
    debug_assert!(slot < SLOTS);
    // SAFETY: một hart, handler timer chạy với `SIE = 0`; `slot < SLOTS` nên con trỏ nằm trong
    // `FRAMES`; `addr_of_mut!` không tạo tham chiếu `&mut` tĩnh (rare `static_mut_refs`).
    unsafe {
        ptr::write(ptr::addr_of_mut!(FRAMES).cast::<TrapFrame>().add(slot), *tf);
    }
}

/// Bản sao trapframe đã lưu của khe `slot` (`None` ⇔ khe chưa từng chạy U-mode).
fn load(slot: usize) -> Option<TrapFrame> {
    if REG[slot].seeded.load(Ordering::Acquire) == 0 {
        return None;
    }
    // SAFETY: như `store` — chỉ đọc khung đã ghi trong cùng một luồng trap.
    unsafe {
        Some(ptr::read(
            ptr::addr_of!(FRAMES).cast::<TrapFrame>().add(slot),
        ))
    }
}

// ---------------------------------------------------------------------------------------------
// Đường nóng: một ngắt timer từ U-mode
// ---------------------------------------------------------------------------------------------

/// Xử lý **một** ngắt timer đến khi CPU đang ở U-mode — gọi từ nhánh `Event::Timer` của
/// `trap_dispatch` **sau** khi đã đếm tick/nạp deadline kế.
///
/// Trả `()`: hàm **không** cần cờ trả về vì mọi nhánh đều kết thúc bằng một trong hai việc đã
/// làm sẵn trên `tf` — (a) giữ nguyên frame để asm `sret` về đúng tác vụ, hoặc (b) đổi frame +
/// `satp` sang TCB kế, hoặc (c) `exit_to_kernel` ghi `tf` để `sret` về scheduler S-mode.
pub(crate) fn on_timer_u(tf: &mut TrapFrame) {
    if !armed() {
        return;
    }
    U_TIMER.fetch_add(1, Ordering::Relaxed);
    // Trap từ U-mode: `tp` còn là TLS của user (hart 0 ghi `tp = 0`) — trả `tp` về kernel trước
    // khi đọc `hart_id()`/gọi core (cùng khuôn `trap::on_u_exception`).
    crate::user_tls::restore_kernel_tp();
    let hart = Riscv64Virt.hart_id() as u16;
    // **Core quyết định** (D2-83): trừ budget + preempt + dispatch. `Err` (hart sai, TLB chưa
    // flush, …) ⇒ giữ nguyên lượt chạy: ngắt timer **không** được phép làm hỏng trap đang chạy.
    let Ok(report) = core_bridge::with_machine(|m| m.tick_hart(hart, 1)) else {
        return;
    };
    if report.outcome != TickOutcome::Preempted {
        return;
    }
    U_PREEMPT.fetch_add(1, Ordering::Relaxed);
    let Some(cur) = report.preempted else {
        return;
    };
    // 1) Giữ trapframe của tác vụ vừa bị cắt lượt vào khe của nó.
    if let Some(slot) = slot_of(cur) {
        store(slot, tf);
    }
    // 2) Có TCB kế **đã từng** chạy U-mode ⇒ đổi thật trapframe + `satp` + TCB gắn syscall.
    if let Some(next) = report.next {
        if switch_to(next, tf) {
            U_SWITCH.fetch_add(1, Ordering::Relaxed);
            return;
        }
        // TCB kế chưa đăng ký/chưa chạy U-mode ⇒ **không** `sret` vào frame rác.
        U_REFUSE.fetch_add(1, Ordering::Relaxed);
    } else {
        U_RETURN.fetch_add(1, Ordering::Relaxed);
    }
    // 3) Không ai chạy được ngay ⇒ trả CPU về scheduler S-mode (`Stop::Preempt`): core đã để
    //    TCB cũ `Ready` (và **không** còn `current` khi `next = None`), nên vòng lặp kernel cấp
    //    lượt lại sau khi phục vụ IPC/UART.
    //
    //    **Bắt buộc**: chép trapframe vào `tf_store` **trước** — `run_task` đọc `saved_tf()` để
    //    gán `task.tf`; thiếu bước này scheduler sẽ chạy tiếp bằng frame **cũ** (mất tiến bộ, hoặc
    //    chạy lại từ `sepc` cũ). `tf_store::save` cũng đồng bộ khe preemption.
    crate::tf_store::save(tf);
    user::stop(user::STOP_PREEMPT, 0);
    user::exit_to_kernel(tf);
}

/// **Đổi ngữ cảnh thật** sang TCB `next` ngay trong trap: trapframe + `satp` + khe + TCB gắn
/// syscall + `tp` (TLS) + FPU. Trả `false` ⇔ TCB đó chưa từng chạy U-mode (fail-closed).
fn switch_to(next: ObjId, tf: &mut TrapFrame) -> bool {
    let Some(slot) = slot_of(next) else {
        return false;
    };
    let Some(frame) = load(slot) else {
        return false;
    };
    let root = REG[slot].root.load(Ordering::Acquire);
    let asid = REG[slot].asid.load(Ordering::Acquire) as u16;
    // FPU của tác vụ **bị cắt** phải lưu **trước** khi đổi danh tính TCB đang chạy (khe FPU khoá
    // theo TCB — `KT-418`).
    fpu::save_current();
    // `satp` sang root của TCB kế. Lỗi (root lệch/lạ) ⇒ không đổi gì: caller trả CPU về S-mode.
    if !aobj::switch_root(root, asid) {
        return false;
    }
    // Ô **thật** của TCB kế (hai TCB có thể dùng chung ô — xem [`khe_for`]).
    user::set_active_slot(REG[slot].active.load(Ordering::Acquire) as usize);
    user::bind_core_tcb(next);
    *tf = frame;
    user::apply_tls(tf);
    fpu::restore_current();
    true
}
