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
//!
//! # **`KT-850`** (`DM-17`) — chủ lượt `run_task` ≠ TCB đang chạy vật lý
//!
//! `switch_to` chạy TCB kế **ngay trong trap** của tác vụ chủ lượt (`run_task` của chủ vẫn nằm
//! trên stack kernel). Tác vụ kế có thể (a) dừng (Yield/Blocked/Exit/Fault), hoặc (b) bị timer
//! cắt lượt tiếp và `dispatch` chọn tác vụ khác. Khi đó `run_task` của chủ lượt trả về với
//! `stop_tcb()` = **tác vụ khác** — trước `KT-850`, scheduler ghi frame của tác vụ khác vào
//! `Task.tf` của chủ lượt ⇒ lượt sau chạy `sepc` của tác vụ khác dưới VSpace của chủ lượt
//! (`fault Execute`), hoặc resume tác vụ kế mà **thiếu** `apply_ipc_return` (reply lệch).
//! Nay mỗi TCB có **chủ lượt** ([`OWNER`]) và **stop đã park** trong khe của nó
//! ([`park_stop`]/[`take_parked`]); `run_task` (chủ) khôi phục frame của mình từ khe và trả
//! `Stop::Preempt`, còn tác vụ kế nhận đúng stop+frame ở lượt của chính nó. `switch_to` áp
//! hợp đồng resume `apply_ipc_return` (khoá [`IPC_PENDING`]) cho tác vụ vừa được đánh thức.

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

/// `parked` = `u32::MAX` ⇔ khe không có stop nào đang chờ scheduler nhận.
const NO_STOP: u32 = u32::MAX;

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
    /// **`KT-850`** — `Stop` (mã `kind`) đã park cho TCB này ở một lượt `run_task` **khác**;
    /// `NO_STOP` ⇔ không có. Frame tương ứng nằm trong [`FRAMES`] của cùng khe.
    parked: AtomicU32,
    /// Mã thoát (`code`) đi kèm [`Reg::parked`].
    parked_code: AtomicU64,
    /// **`KT-850`** — `1` ⇔ TCB này vừa chặn trong core và **chưa** được áp `apply_ipc_return`
    /// (`KT-280`); tiêu ở lần resume kế (lượt riêng hoặc `switch_to`), để resume qua trap
    /// **không** bỏ nửa sau hợp đồng (a0..a6 từ vùng nhận IPC/notification).
    ipc_pending: AtomicU32,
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
            parked: AtomicU32::new(NO_STOP),
            parked_code: AtomicU64::new(0),
            ipc_pending: AtomicU32::new(0),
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

/// **`KT-850`** — TCB **chủ** của lượt `run_task` đang nằm trên stack kernel của hart này
/// (`run_task`/`seed` ghi); `switch_to` đổi TCB vật lý nhưng **không** đổi chủ lượt.
///
/// Nhờ vậy handler timer biết mình đang cắt một tác vụ **chuyển vào giữa trap** (khác chủ) hay
/// chính chủ lượt: chỉ chủ lượt mới được kết thúc `run_task` bằng frame của nó; mọi TCB khác
/// phải park stop + frame cho lượt của chính nó. Nằm trong `.perhart` (NOLOAD, D2-72 Q5).
#[link_section = ".perhart"]
static OWNER: [AtomicU32; MAX_HARTS] = [const { AtomicU32::new(NO_TCB) }; MAX_HARTS];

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
            reg.parked.store(NO_STOP, Ordering::Relaxed);
            reg.parked_code.store(0, Ordering::Relaxed);
            reg.ipc_pending.store(0, Ordering::Relaxed);
        }
    }
    for owner in OWNER.iter() {
        owner.store(NO_TCB, Ordering::Relaxed);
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
    drop_duplicates(hart, khe, tcb);
    REG[hart][khe].root.store(root, Ordering::Release);
    REG[hart][khe]
        .asid
        .store(u32::from(asid), Ordering::Release);
    REG[hart][khe].active.store(slot as u32, Ordering::Release);
    REG[hart][khe].tcb.store(tcb, Ordering::Release);
    OWNER[hart].store(tcb, Ordering::Release);
}

/// Chọn khe giữ trapframe cho `(ô, tcb)`:
/// 1. khe `== slot` nếu đã là `tcb` (đường thường);
/// 2. khe đang giữ `tcb` (tác vụ đổi ô, hoặc đăng ký lại — **giữ khe**, không tạo bản trùng);
/// 3. khe `== slot` nếu trống;
/// 4. khe **dự phòng** `MAX_PROCS..SLOTS` cho TCB **dùng chung ô** với tác vụ khác (luồng
///    `thread::spawn` chạy trong ô của shell) — nhờ vậy `switch_to` phân biệt được hai TCB;
/// 5. `None` ⇒ **fail-closed**: không ghi đè khe của TCB khác (bảng tràn ⇒ không preempt).
///
/// **`KT-850`** — thứ tự 2 trước 3: khe của một TCB **không đổi** chỉ vì ô của nó trống, nên
/// `slot_of` (khe đầu tiên giữ tcb) luôn là khe duy nhất; `drop_duplicates` dọn bản trùng còn
/// sót (nếu có). Không xoá [`Reg::parked`]/[`Reg::ipc_pending`] của khe đang dùng.
fn khe_for(hart: usize, slot: usize, tcb: ObjId) -> Option<usize> {
    if slot >= crate::user::MAX_PROCS {
        return None;
    }
    if slot_tcb(hart, slot) == Some(tcb) {
        return Some(slot);
    }
    if let Some(khe) = slot_of(hart, tcb) {
        return Some(khe);
    }
    if slot_tcb(hart, slot).is_none() {
        return Some(slot);
    }
    (crate::user::MAX_PROCS..SLOTS).find(|khe| slot_tcb(hart, *khe).is_none())
}

/// Xoá trạng thái một khe (khe trở lại rỗng).
fn clear_khe(hart: usize, khe: usize) {
    let reg = &REG[hart][khe];
    reg.tcb.store(NO_TCB, Ordering::Release);
    reg.active.store(0, Ordering::Relaxed);
    reg.root.store(0, Ordering::Relaxed);
    reg.asid.store(0, Ordering::Relaxed);
    reg.seeded.store(0, Ordering::Release);
    reg.parked.store(NO_STOP, Ordering::Release);
    reg.parked_code.store(0, Ordering::Relaxed);
    reg.ipc_pending.store(0, Ordering::Release);
}

/// **`KT-850`** — dọn mọi khe **khác** `keep` đang giữ `tcb`: một TCB chỉ có một khe trên mỗi
/// hart (khe là chỗ giữ frame + root/asid + stop đã park). Không chạm `keep`.
fn drop_duplicates(hart: usize, keep: usize, tcb: ObjId) {
    for khe in 0..SLOTS {
        if khe != keep && slot_tcb(hart, khe) == Some(tcb) {
            clear_khe(hart, khe);
        }
    }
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
    drop_duplicates(hart, khe, tcb);
    store(hart, khe, tf);
    REG[hart][khe].seeded.store(1, Ordering::Release);
    // Frame trong khe vừa bị thay bằng frame scheduler sắp chạy ⇒ stop đã park (nếu còn) không
    // còn frame hợp lệ để giao; tiêu luôn để lượt sau không nhận stop cũ với frame mới.
    REG[hart][khe].parked.store(NO_STOP, Ordering::Release);
    REG[hart][khe].parked_code.store(0, Ordering::Relaxed);
    OWNER[hart].store(tcb, Ordering::Release);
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

/// **`KT-850`** — park stop `(kind, code)` cho `tcb`: frame của nó đã nằm trong khe
/// (`store`/`mirror` trước đó). Trả `false` ⇔ TCB không có khe trên hart này.
fn park_stop(hart: usize, tcb: ObjId, kind: u32, code: u64) -> bool {
    let Some(khe) = slot_of(hart, tcb) else {
        return false;
    };
    REG[hart][khe].parked_code.store(code, Ordering::Relaxed);
    REG[hart][khe].parked.store(kind, Ordering::Release);
    true
}

/// **`KT-850`** — nhận stop đã park của `tcb` (frame mới nhất trong khe): `(kind, code, frame)`.
/// `None` ⇔ không có stop nào đang chờ.
pub(crate) fn take_parked(tcb: ObjId) -> Option<(u32, u64, TrapFrame)> {
    let hart = hart_index();
    let khe = slot_of(hart, tcb)?;
    let kind = REG[hart][khe].parked.load(Ordering::Acquire);
    if kind == NO_STOP {
        return None;
    }
    let frame = load(hart, khe)?;
    REG[hart][khe].parked.store(NO_STOP, Ordering::Release);
    let code = REG[hart][khe].parked_code.swap(0, Ordering::Relaxed);
    Some((kind, code, frame))
}

/// **`KT-850`** — TCB `tcb` vừa chặn trong core (`Stop::Blocked`) và chưa được áp
/// `apply_ipc_return`; gọi từ nhánh `Switched` của `on_u_exception`.
pub(crate) fn mark_ipc_pending(tcb: ObjId) {
    let hart = hart_index();
    if let Some(khe) = slot_of(hart, tcb) {
        REG[hart][khe].ipc_pending.store(1, Ordering::Release);
    }
}

/// **`KT-850`** — còn nợ `apply_ipc_return` cho `tcb` không (scheduler hỏi trước khi áp lại).
pub fn ipc_pending(tcb: ObjId) -> bool {
    let hart = hart_index();
    slot_of(hart, tcb).is_some_and(|khe| REG[hart][khe].ipc_pending.load(Ordering::Acquire) != 0)
}

/// **`KT-850`** — tiêu cờ nợ `apply_ipc_return` (sau khi đã áp **hoặc** biết không có gì để áp).
pub(crate) fn clear_ipc_pending(tcb: ObjId) {
    let hart = hart_index();
    if let Some(khe) = slot_of(hart, tcb) {
        REG[hart][khe].ipc_pending.store(0, Ordering::Release);
    }
}

/// **`KT-850`** — đưa chủ lượt `owner` trở lại đúng danh tính (ô + TCB + FPU + frame) sau khi
/// một tác vụ **khác** dừng/chuyển vào giữa lượt của nó. Không `exit_to_kernel`: caller quyết
/// định (fallback của handler timer hoặc `run_task`).
///
/// `park_current` = `true` ⇔ `run_task` vừa trở về vì một tác vụ khác **dừng thật trong lượt
/// này** (khi đó `stop_tcb()/stop_kind()/stop_code()` là của nó, frame đã ở khe qua
/// `tf_store::save`): park stop đó vào khe của `other`. `false` ⇔ nhánh fallback của timer khi
/// tác vụ chuyển vào giữa trap bị cắt lượt (stop của nó đã được park riêng): **không** đọc
/// `stop_tcb()` — đó là stop **cũ** của lượt trước, park lại sẽ giao stop giả ở lượt sau.
fn restore_owner(hart: usize, owner: ObjId, park_current: bool) {
    let mut parked = None;
    if park_current {
        if let Some(other) = user::stop_tcb() {
            if other != owner {
                let kind = user::stop_kind();
                let code = user::stop_code();
                park_stop(hart, other, kind, code);
                parked = Some((other, kind, code));
            }
        }
    }
    if let Some((other, kind, code)) = parked {
        // **`KT-850`** — bằng chứng luôn bật (D2-09): lượt `run_task` của `owner` trở về vì
        // `other` dừng trong trap; stop của `other` được park cho lượt riêng của nó.
        use core::fmt::Write as _;
        use vifast_plat_common::PlatformWriter;
        let mut w = PlatformWriter(&Riscv64Virt);
        let _ = writeln!(
            w,
            "# preempt: handoff owner={} other={} kind={} code={}",
            owner, other, kind, code
        );
    }
    let khe_opt = slot_of(hart, owner);
    let frame_opt = khe_opt.and_then(|khe| load(hart, khe));
    if let Some(khe) = khe_opt {
        let active = REG[hart][khe].active.load(Ordering::Acquire) as usize;
        let _ = user::set_active_slot(active);
    }
    user::bind_core_tcb(owner);
    match frame_opt {
        Some(frame) => crate::tf_store::save(&frame),
        None => debug_assert!(false, "KT-850: chu lam viec khong co frame trong khe"),
    }
    user::stop(user::STOP_PREEMPT, 0);
}

/// **`KT-850`** — `run_task` của `owner` trở về khi **tác vụ khác** đã dừng trong trap (qua
/// `switch_to`): park stop của tác vụ đó, khôi phục frame/danh tính của `owner`, và để
/// `run_task` trả `Stop::Preempt` cho `owner`.
pub(crate) fn hand_back(owner: ObjId) {
    restore_owner(hart_index(), owner, true);
}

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
    // **`KT-850`** — TCB **chủ** của lượt `run_task` đang chờ trên stack kernel (xem [`OWNER`]).
    let owner = OWNER[hart].load(Ordering::Acquire);
    // 1) Giữ trapframe của tác vụ vừa bị cắt lượt vào khe của nó.
    if let Some(slot) = slot_of(khe_hart, cur) {
        store(khe_hart, slot, tf);
    }
    // **`KT-850`** — `cur` **không** phải chủ lượt: nó được `switch_to` chuyển vào giữa trap
    // của chủ, nên frame/stop của nó không thuộc lượt `run_task` đang chờ. Park `Stop::Preempt`
    // + frame (vừa `store`) cho lượt riêng của nó.
    if owner != NO_TCB && cur != owner {
        park_stop(khe_hart, cur, user::STOP_PREEMPT, 0);
        // **`KT-850`** — bằng chứng luôn bật (D2-09): tác vụ chuyển vào giữa trap bị timer cắt
        // lượt ⇒ park `Preempt` + frame, lượt của nó nhận lại ở lượt riêng.
        use core::fmt::Write as _;
        use vifast_plat_common::PlatformWriter;
        let mut w = PlatformWriter(&Riscv64Virt);
        let _ = writeln!(
            w,
            "# preempt: park owner={} cur={} kind={} sepc=0x{:x}",
            owner,
            cur,
            user::STOP_PREEMPT,
            tf.sepc
        );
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
    //
    //    **`KT-850`** — nếu `cur` là tác vụ chuyển vào giữa trap (`cur != owner`), CPU phải trả
    //    về scheduler bằng frame/stop của **chủ lượt** (`owner`), không phải của `cur`.
    if owner != NO_TCB && owner != cur {
        restore_owner(khe_hart, owner, false);
        user::exit_to_kernel(tf);
        return;
    }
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
    let Some(mut frame) = load(hart, slot) else {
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
    // **`KT-850`** — tác vụ kế có thể vừa được đánh thức sau `Stop::Blocked`: hợp đồng resume
    // (a0..a6 từ vùng nhận IPC/notification + MR4..MR63) **phải** được áp cả khi nó chạy ngay
    // trong trap này — thiếu bước này nó chạy tiếp `ecall` với thanh ghi cũ (đo được: `termsrv`
    // trả lời sai ⇒ `# term: reply err errors=1`). `flush_pending` ghi MR4..MR63 dưới `satp` +
    // ô **vừa** chuyển (cùng khuôn `enter_loaded_with_root`).
    if take_ipc_pending(next) {
        let _ = crate::user_run::apply_ipc_return(&mut frame, next);
    }
    crate::ipc_buffer::flush_pending();
    user::bind_core_tcb(next);
    *tf = frame;
    user::apply_tls(tf);
    fpu::restore_current();
    true
}

/// **`KT-850`** — tiêu cờ nợ `apply_ipc_return` cho `tcb`; `true` ⇔ trước khi tiêu cờ đang bật
/// (cần áp hợp đồng resume).
fn take_ipc_pending(tcb: ObjId) -> bool {
    let hart = hart_index();
    let Some(khe) = slot_of(hart, tcb) else {
        return false;
    };
    REG[hart][khe].ipc_pending.swap(0, Ordering::AcqRel) != 0
}
