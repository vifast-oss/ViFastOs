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

use vifast_plat_common::smp::MAX_HARTS;
use vifast_plat_common::Platform;

use crate::smp::hart_index;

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
    /// **`KT-685`** — `const EMPTY` đổi thành `const fn empty()`: hằng `Self` chứa `Atomic*` bị
    /// clippy `declare_interior_mutable_const` (lượt lint `--features user` của
    /// `vifast-plat-riscv64`), còn hàm `const fn` thì không — giá trị khởi tạo **y nguyên**
    /// (`tcb = NO_TCB`, 4 ô còn lại = 0), vẫn dùng được trong `[const { … }; N]`.
    const fn empty() -> Self {
        Self {
            tcb: AtomicU32::new(NO_TCB),
            active: AtomicU32::new(0),
            root: AtomicU64::new(0),
            asid: AtomicU32::new(0),
            seeded: AtomicU32::new(0),
        }
    }
}

/// Khe đăng ký — ghi bởi `run_task`, đọc bởi handler timer.
///
/// **`KT-473b`** (`D2-324`) — **mỗi hart một bảng**: `sret` xuống U-mode trên hart A không được ghi
/// khe của hart B (handler timer của B sẽ `sret` vào frame/`satp` của tác vụ A). Nằm trong
/// `.perhart` (NOLOAD) nên **không** cộng trần `.data+.bss` (D2-72 Q5).
#[link_section = ".perhart"]
static REG: [[Reg; SLOTS]; MAX_HARTS] = [const { [const { Reg::empty() }; SLOTS] }; MAX_HARTS];

/// Trapframe đã lưu của từng khe (`288 B` × 6 = `1.728 B` `.bss`).
///
/// `static mut` + `addr_of_mut!` (cùng khuôn [`crate::tf_store::save`]): một hart chạy U-mode
/// (`KT-53`/`KT-473` sẽ mở SMP ở task sau), handler timer chạy với `SIE = 0` nên không có
/// người ghi đồng thời; không tạo tham chiếu `&mut` tĩnh nào (rare `static_mut_refs`).
#[used]
#[link_section = ".perhart"]
static mut FRAMES: [[TrapFrame; SLOTS]; MAX_HARTS] = [[TrapFrame::zeroed(); SLOTS]; MAX_HARTS];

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

/// **`KT-473b`** — TCB mà `dispatch` chọn ở lần cắt lượt gần nhất (`u32::MAX` ⇔ chưa có lần nào).
///
/// Bằng chứng `# smp: … next=<tcb|-1>` của probe `KT-473b`: `next != -1` ⇔ core đã chọn được TCB
/// kế; `next = cur` (không đổi) là dấu hiệu `dispatch` trả lại chính tác vụ vừa cạn budget. Chỉ để
/// **đo** — không nhánh nào trong `on_timer_u` đọc lại giá trị này.
static LAST_NEXT: AtomicU32 = AtomicU32::new(NO_TCB);

/// **`KT-473b`** — đặt lại **giá trị khởi tạo thật** của bảng khe per-hart sau khi
/// `mmu::init` zero `.perhart` (NOLOAD không mang initializer). `Reg::empty().tcb = NO_TCB`
/// (`u32::MAX`) **khác 0** ⇒ zero trắng sẽ khiến mọi khe trông như "của TCB 0" và
/// [`khe_for`] fail-closed **mọi** đăng ký.
pub(crate) fn init_perhart() {
    // **`KT-685`** — duyệt theo **phần tử** thay vì chỉ số (`clippy::needless_range_loop` ở lượt
    // lint `--features user`: hai biến vòng chỉ dùng để chấm `REG`); cùng thứ tự hart → khe.
    for regs in REG.iter() {
        for reg in regs.iter() {
            reg.tcb.store(NO_TCB, Ordering::Relaxed);
            reg.active.store(0, Ordering::Relaxed);
            reg.root.store(0, Ordering::Relaxed);
            reg.asid.store(0, Ordering::Relaxed);
            reg.seeded.store(0, Ordering::Relaxed);
        }
    }
}

/// TCB được chọn ở lần cắt lượt gần nhất (`None` ⇔ chưa có lần cắt lượt nào).
pub fn last_next() -> Option<ObjId> {
    let value = LAST_NEXT.load(Ordering::Acquire);
    if value == NO_TCB {
        None
    } else {
        Some(value)
    }
}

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
    let hart = hart_index();
    let Some(khe) = khe_for(hart, slot, tcb) else {
        return;
    };
    REG[hart][khe].root.store(root, Ordering::Release);
    REG[hart][khe]
        .asid
        .store(u32::from(asid), Ordering::Release);
    REG[hart][khe].active.store(slot as u32, Ordering::Release);
    REG[hart][khe].tcb.store(tcb, Ordering::Release);
}

/// Chọn khe giữ trapframe cho `(ô, tcb)`:
/// 1. khe `== slot` nếu trống hoặc đã là `tcb` (đường thường);
/// 2. khe đang giữ `tcb` (tác vụ đổi ô, hoặc đăng ký lại);
/// 3. khe **dự phòng** `MAX_PROCS..SLOTS` cho TCB **dùng chung ô** với tác vụ khác (luồng
///    `thread::spawn` chạy trong ô của shell) — nhờ vậy `switch_to` phân biệt được hai TCB;
/// 4. `None` ⇒ **fail-closed**: không ghi đè khe của TCB khác (bảng tràn ⇒ không preempt).
fn khe_for(hart: usize, slot: usize, tcb: ObjId) -> Option<usize> {
    if slot >= crate::user::MAX_PROCS {
        return None;
    }
    if slot_tcb(hart, slot).is_none() || slot_tcb(hart, slot) == Some(tcb) {
        return Some(slot);
    }
    if let Some(khe) = slot_of(hart, tcb) {
        return Some(khe);
    }
    (crate::user::MAX_PROCS..SLOTS).find(|khe| slot_tcb(hart, *khe).is_none())
}

/// Đồng bộ khe với trapframe **sắp chạy** (trước `sret`) — gọi ở [`crate::user::enter_loaded_with_root`].
///
/// Vì sao phải ghi **cả frame**, không chỉ cờ: một tác vụ có thể dừng (`Yield`/`Exit`/chặn) rồi
/// được scheduler cấp lượt lại bằng `task.tf`; nếu khe còn frame cũ, một lần `dispatch` sau đó sẽ
/// `sret` vào `sepc` cũ (chạy lại từ đầu) — sai ngữ nghĩa. Khe luôn phải bằng frame **đang/sắp**
/// chạy.
pub(crate) fn seed(slot: usize, tcb: ObjId, tf: &TrapFrame) {
    let hart = hart_index();
    let Some(khe) = khe_for(hart, slot, tcb) else {
        return;
    };
    store(hart, khe, tf);
    REG[hart][khe].seeded.store(1, Ordering::Release);
}

/// Đồng bộ khe với trapframe **vừa dừng** — [`crate::tf_store::save`] gọi: bản sao mà scheduler
/// S-mode sẽ dùng để chạy tiếp **chính là** frame của khe, nên khe phải trỏ cùng frame đó.
pub(crate) fn mirror(slot: usize, tf: &TrapFrame) {
    let Some(tcb) = crate::user::core_tcb() else {
        return;
    };
    let hart = hart_index();
    if let Some(khe) = khe_for(hart, slot, tcb) {
        store(hart, khe, tf);
    }
}

/// `tcb` của khe (`None` ⇔ khe rỗng).
fn slot_tcb(hart: usize, slot: usize) -> Option<ObjId> {
    let tcb = REG[hart][slot].tcb.load(Ordering::Acquire);
    if tcb == NO_TCB {
        None
    } else {
        Some(tcb)
    }
}

/// Khe đang giữ `tcb` (`None` ⇔ chưa đăng ký).
fn slot_of(hart: usize, tcb: ObjId) -> Option<usize> {
    (0..SLOTS).find(|slot| slot_tcb(hart, *slot) == Some(tcb))
}

/// Lưu trapframe `tf` vào khe `slot` (`slot` đã kiểm `< SLOTS`).
fn store(hart: usize, slot: usize, tf: &TrapFrame) {
    debug_assert!(slot < SLOTS && hart < MAX_HARTS);
    // SAFETY: handler timer của **hart này** chạy với `SIE = 0` (không lồng); `slot < SLOTS`,
    // `hart < MAX_HARTS` nên con trỏ nằm trong `FRAMES`; `addr_of_mut!` không tạo tham chiếu
    // `&mut` tĩnh (rare `static_mut_refs`).
    unsafe {
        ptr::write(
            ptr::addr_of_mut!(FRAMES)
                .cast::<TrapFrame>()
                .add(hart * SLOTS + slot),
            *tf,
        );
    }
}

/// Bản sao trapframe đã lưu của khe `slot` (`None` ⇔ khe chưa từng chạy U-mode).
fn load(hart: usize, slot: usize) -> Option<TrapFrame> {
    if REG[hart][slot].seeded.load(Ordering::Acquire) == 0 {
        return None;
    }
    // SAFETY: như `store` — chỉ đọc khung đã ghi trong cùng một luồng trap của hart này.
    unsafe {
        Some(ptr::read(
            ptr::addr_of!(FRAMES)
                .cast::<TrapFrame>()
                .add(hart * SLOTS + slot),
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
    let hart = Riscv64Virt.hart_id().min(MAX_HARTS - 1);
    // **Core quyết định** (D2-83): trừ budget + preempt + dispatch. `Err` (hart sai, TLB chưa
    // flush, …) ⇒ giữ nguyên lượt chạy: ngắt timer **không** được phép làm hỏng trap đang chạy.
    let Ok(report) = core_bridge::with_machine(|m| m.tick_hart(hart as u16, 1)) else {
        return;
    };
    if report.outcome != TickOutcome::Preempted {
        return;
    }
    U_PREEMPT.fetch_add(1, Ordering::Relaxed);
    let Some(cur) = report.preempted else {
        return;
    };
    // **`KT-473b`** — bằng chứng `# smp: … next=<tcb|-1>`: core trả TCB kế nào (hoặc `None`).
    LAST_NEXT.store(report.next.unwrap_or(NO_TCB), Ordering::Release);
    // **`KT-473c`** — mô hình có thể lệch tác vụ **đang chạy vật lý** ngay sau `Tcb.Resume`:
    // core đặt TCB con `Running{hart}` và đẩy **caller** về `Ready` (chính sách của model), trong
    // khi caller vẫn đang chạy U-mode tới `Yield`/`Blocked`. Nếu ngắt timer rơi đúng cửa sổ đó,
    // `tick_hart` trừ budget + preempt **TCB con**, còn `tf` là của **caller**; `switch_to(next)`
    // khi đó có thể nạp trapframe **cũ** của caller ⇒ chạy lại một syscall **không idempotent**
    // (đo được: `NBSend` FS gửi trùng request ⇒ reply lệch một nhịp ⇒ `# shell: run err=7` trên
    // `-smp 4` boot hart ≠ 0). Fail-closed: `cur` ≠ TCB vật lý (`CORE_TCB[hart]`) ⇒ **không**
    // đổi frame; trả CPU về scheduler S-mode (`Stop::Preempt`) với `task.tf` = trapframe **hiện
    // tại** vừa lưu — vòng `turn()` cấp lại lượt, model hội tụ (`KT-473c`).
    if let Some(phys) = user::core_tcb() {
        if phys != cur {
            crate::tf_store::save(tf);
            user::stop(user::STOP_PREEMPT, 0);
            user::exit_to_kernel(tf);
            return;
        }
    }
    // **`KT-473b`** — bảng khe **của hart này** (`hart` suy từ `tp` đã được `trap_dispatch` đặt
    // lại thành hart id kernel ngay khi trap từ U-mode).
    let khe_hart = hart;
    // 1) Giữ trapframe của tác vụ vừa bị cắt lượt vào khe của nó.
    if let Some(slot) = slot_of(khe_hart, cur) {
        store(khe_hart, slot, tf);
    }
    // 2) Có TCB kế **đã từng** chạy U-mode ⇒ đổi thật trapframe + `satp` + TCB gắn syscall.
    if let Some(next) = report.next {
        if switch_to(khe_hart, next, tf) {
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
fn switch_to(hart: usize, next: ObjId, tf: &mut TrapFrame) -> bool {
    let Some(slot) = slot_of(hart, next) else {
        return false;
    };
    let Some(frame) = load(hart, slot) else {
        return false;
    };
    let root = REG[hart][slot].root.load(Ordering::Acquire);
    let asid = REG[hart][slot].asid.load(Ordering::Acquire) as u16;
    // FPU của tác vụ **bị cắt** phải lưu **trước** khi đổi danh tính TCB đang chạy (khe FPU khoá
    // theo TCB — `KT-418`).
    fpu::save_current();
    // `satp` sang root của TCB kế. Lỗi (root lệch/lạ) ⇒ không đổi gì: caller trả CPU về S-mode.
    if !aobj::switch_root(root, asid) {
        return false;
    }
    // Ô **thật** của TCB kế (hai TCB có thể dùng chung ô — xem [`khe_for`]).
    user::set_active_slot(REG[hart][slot].active.load(Ordering::Acquire) as usize);
    user::bind_core_tcb(next);
    *tf = frame;
    user::apply_tls(tf);
    fpu::restore_current();
    true
}
