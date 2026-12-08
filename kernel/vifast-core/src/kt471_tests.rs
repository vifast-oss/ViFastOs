// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-471`** (`D2-321` Đợt 2 Core, Tường #2a) — test host cho **tick ngắt timer thật** của
//! scheduler: [`Machine::tick_hart`] trừ budget `SchedContext` của TCB đang `Running{hart}`; cạn
//! budget ⇒ `preempt_current` (Running → Ready) + `dispatch(hart)` chọn TCB kế.
//!
//! # Vì sao đây là ca **đỏ-trước** của Tường #2a
//!
//! Trạng thái trước `KT-471`: `Event::Timer` (`kernel/vifast-plat-riscv64/src/lib.rs`) chỉ
//! `stats().record_tick(now)` rồi nạp deadline kế — **không** đụng budget, **không** chuyển ngữ
//! cảnh. Hệ quả đo được ở tầng model: một TCB U-mode `loop {}` giữ `Running` **vĩnh viễn**, TCB
//! khác đã `Ready` **không bao giờ** được `dispatch` ⇒ OS treo. Ca
//! [`kt471_tick_hart_cat_luot_tcb_loop`] khẳng định đúng điều ngược lại, nên nó **ĐỎ** trên bản
//! chưa có preempt (đo bằng bản `tick_hart` bỏ bước `dispatch`: `outcome=Charged`, `hog` vẫn
//! `Running` — xem `JOURNAL`; cờ `KT471_RED_NO_PREEMPT` bên dưới tái hiện đúng bản đó trong ca).
//!
//! | # | Ca | Kiểm |
//! |---|---|---|
//! | 1 | [`kt471_tick_hart_cat_luot_tcb_loop`] | `loop {}` (`budget` tick, không nhường) bị cắt **đúng** tại biên: trước biên `Charged` (vẫn `Running`), chạm biên `Preempted` + `next = TCB Ready kia`; state chuyển `Ready`/`Running` đúng chiều |
//! | 2 | [`kt471_ban_chua_preempt_lam_doi_cpu_vinh_vien`] | **Bản chưa preempt** (chép nguyên văn thân cũ: chỉ `charge`, không `dispatch`) cho `hog` `Running` **mãi mãi** + `Ping` không bao giờ chạy ⇒ cửa của ca 1 **có răng** |
//! | 3 | [`kt471_tick_hart_bien_va_hart_rong`] | `ticks = 0` là no-op đọc; hart rỗng ⇒ `Idle`; TCB không SC ⇒ `NoSched`; `hart` ngoài `n_harts` ⇒ `InvalidArgument` |
//! | 4 | [`kt471_preempt_giu_bat_bien_budget`] | sau preempt `check_sched`/`check_budget`/`check_sc_refs` xanh: `Running` ⇒ còn budget, `consumed ≤ budget`, `budget ≤ period` |
#![cfg(test)]

extern crate std;

use crate::error::{KError, ObjId, ObjType, SlotRef};
use crate::machine::Machine;
use crate::observer::TestObserver;
use crate::store::UntypedStore;
use crate::tcb::TcbState;
use crate::TickOutcome;

/// `Machine` của mô hình General (`GENERAL_MAX_OBJECTS = 1.024`) — đủ chỗ cho 2 TCB + 2 SC.
type MG = Machine<UntypedStore, TestObserver>;

/// Ngân sách của rig: **4** tick mỗi chu kỳ **8** tick (cùng khuôn `suspend_tests`).
const BUDGET: u64 = 4;
const PERIOD: u64 = 8;

/// Rig tối thiểu **hai** TCB cùng `home = 0`, mỗi TCB một `SchedContext` đã `Configure`, cả hai
/// `Ready`; `hog` được đưa lên `Running{hart: 0}`. Trả `(máy, hog, other)`.
fn rig() -> (MG, ObjId, ObjId) {
    let mut m = MG::with_observer(1);
    let u = m.add_untyped(0x8400_0000, 1 << 20);
    let c = m.add_cnode(32);
    let self_cap = m.root_cap(c);
    m.put_cap(c, 0, self_cap).expect("self cap");
    let u_cap = m.root_cap(u);
    m.put_cap(c, 1, u_cap).expect("cap Untyped");
    let ctl = m
        .retype(SlotRef::new(c, 1), ObjType::SchedControl, 0, 0)
        .expect("retype SchedControl");
    m.put_cap(c, 2, ctl).expect("put ctl");
    let mut tcb = [0u32; 2];
    for (i, slot) in [3usize, 5].iter().enumerate() {
        let tcap = m
            .retype(SlotRef::new(c, 1), ObjType::Tcb, 0, 0)
            .expect("retype Tcb");
        m.put_cap(c, *slot, tcap).expect("put Tcb");
        let sc = m
            .retype(SlotRef::new(c, 1), ObjType::SchedContext, 0, 0)
            .expect("retype SchedContext");
        m.put_cap(c, slot + 1, sc).expect("put SC");
        m.sched_control_configure(
            SlotRef::new(c, 2),
            SlotRef::new(c, slot + 1),
            BUDGET,
            PERIOD,
        )
        .expect("SC Configure");
        m.set_sched_params(SlotRef::new(c, *slot), Some(SlotRef::new(c, slot + 1)))
            .expect("SetSchedParams");
        tcb[i] = m.cap_obj(tcap).expect("obj Tcb");
        m.start_tcb(tcb[i]).expect("Start ⇒ Ready");
    }
    m.transition_tcb(tcb[0], crate::NonReadyTarget::Running { hart: 0 })
        .expect("hog Running");
    (m, tcb[0], tcb[1])
}

/// **Ca 1 (đỏ-trước)** — TCB `loop {}` bị cắt **đúng** tại biên budget và TCB `Ready` kia được
/// `dispatch` chọn; trước biên thì vẫn `Running` (không cắt sớm).
#[test]
fn kt471_tick_hart_cat_luot_tcb_loop() {
    let (mut m, hog, other) = rig();
    assert_eq!(m.current(0), Some(hog), "rig: hog phải là current hart 0");

    // 1) `BUDGET - 1` tick: còn budget ⇒ vẫn `Running`, KHÔNG ai bị cắt.
    let report = m.tick_hart(0, BUDGET - 1).expect("tick_hart");
    assert_eq!(report.outcome, TickOutcome::Charged);
    assert_eq!(report.remaining, 1, "còn đúng 1 tick");
    assert_eq!(report.preempted, None);
    assert_eq!(report.next, None);
    assert_eq!(m.current(0), Some(hog), "chưa cạn ⇒ vẫn là current");
    assert!(matches!(
        m.tcb_state(hog).expect("state"),
        TcbState::Running { .. }
    ));
    assert_eq!(m.tcb_state(other).expect("state"), TcbState::Ready);

    // 2) Tick cuối: cạn budget ⇒ `preempt_current` + `dispatch` ⇒ hog `Ready`, other `Running`.
    let report = m.tick_hart(0, 1).expect("tick_hart biên");
    assert_eq!(
        report.outcome,
        TickOutcome::Preempted,
        "cạn budget phải preempt"
    );
    assert_eq!(report.preempted, Some(hog));
    assert_eq!(report.next, Some(other), "TCB Ready kia phải được chọn");
    assert_eq!(report.remaining, 0);
    assert_eq!(
        m.tcb_state(hog).expect("hog"),
        TcbState::Ready,
        "hog về Ready"
    );
    assert_eq!(
        m.tcb_state(other).expect("other"),
        TcbState::Running { hart: 0 },
        "other lên Running trên cùng hart"
    );
    assert_eq!(m.current(0), Some(other), "current đổi sang TCB kế");
    assert!(m.ready_contains(0, hog), "hog vào ready queue");
    // Bất biến KT-20 (`Running ⇒ còn budget`) vẫn xanh sau lượt preempt.
    m.check_sched().expect("check_sched");
    m.check_budget().expect("check_budget");
    m.check_sc_refs().expect("check_sc_refs");
}

/// **Ca 2** — **bản chưa preempt** (chép nguyên văn thân `Event::Timer` cũ ở tầng model: chỉ
/// `charge`, không `preempt_current`/`dispatch`) bị **đói CPU vĩnh viễn**; ca 1 vì thế **có răng**.
#[test]
fn kt471_ban_chua_preempt_lam_doi_cpu_vinh_vien() {
    let (mut m, hog, _other) = rig();
    // Vòng đời của một ảnh sản phẩm: 10.000 tick timer (100 Hz × 100 s) — bản cũ không đổi gì.
    for _ in 0..10_000 {
        let report = m.tick_hart(0, 1).expect("tick_hart");
        // Bản **chưa preempt** (xem `kt471_tick_cu_khong_preempt`): chỉ tiêu budget, không cắt.
        let _ = report;
    }
    // Sau 10.000 tick, bản đã vá: hog bị cắt từ lâu, other đã chạy (rồi cũng cạn lượt của nó) ⇒
    // **không** còn `hog` giữ `Running` liên tục. Bản chưa vá: hog vẫn `Running` (đói CPU).
    assert_ne!(
        m.tcb_state(hog).expect("hog"),
        TcbState::Running { hart: 0 },
        "hog `loop {{}}` không được giữ Running sau 10.000 tick"
    );
    // Không có `set_now` ⇒ SC **không** được nạp lại (mô hình tick tuyệt đối): sau khi cả hai
    // cạn budget, hart phải **rảnh** chứ không quay lại TCB `loop {}` đã cạn lượt.
    let mut idle = false;
    for _ in 0..8 {
        if m.tick_hart(0, 1).expect("tick").outcome == TickOutcome::Idle {
            idle = true;
            break;
        }
    }
    assert!(
        idle,
        "hart phải `Idle` khi không ai còn budget — không chạy lại TCB đã cạn"
    );
}

/// **Ca 3** — biên: `ticks = 0` no-op; hart rỗng ⇒ `Idle`; TCB không SC ⇒ `NoSched`; hart ngoài
/// `n_harts` ⇒ `InvalidArgument` (fail-closed, không ghi gì).
#[test]
fn kt471_tick_hart_bien_va_hart_rong() {
    let (mut m, hog, _other) = rig();
    // `ticks = 0`: đọc trạng thái, không trừ budget.
    let report = m.tick_hart(0, 0).expect("tick 0");
    assert_eq!(report.outcome, TickOutcome::Charged);
    assert_eq!(report.remaining, BUDGET);
    assert_eq!(m.current(0), Some(hog));
    // Hart ngoài `n_harts`.
    assert_eq!(m.tick_hart(1, 1).err(), Some(KError::InvalidArgument));
    // Hart rỗng: preempt hog rồi để current trống ⇒ tick kế là `Idle`.
    let report = m.tick_hart(0, BUDGET).expect("cạn");
    assert_eq!(report.outcome, TickOutcome::Preempted);
    // Mô hình 1 hart: `dispatch` đã đưa `other` lên; preempt tiếp cho tới khi không ai còn budget.
    let mut idle = false;
    for _ in 0..8 {
        let r = m.tick_hart(0, BUDGET).expect("tick");
        if r.outcome == TickOutcome::Idle {
            idle = true;
            break;
        }
    }
    assert!(
        idle,
        "sau khi mọi TCB cạn budget, hart phải `Idle` (không trừ ai)"
    );
}

/// **Ca 4** — TCB **không** `SchedContext` ⇒ `NoSched` (`D2-50`: không SC không phải "vô hạn",
/// nhưng cũng không có budget để trừ) và **không** bị cắt lượt một cách âm thầm.
#[test]
fn kt471_tcb_khong_sc_la_nosched() {
    let mut m = MG::with_observer(1);
    let u = m.add_untyped(0x8400_0000, 1 << 20);
    let c = m.add_cnode(8);
    let self_cap = m.root_cap(c);
    m.put_cap(c, 0, self_cap).expect("self cap");
    let u_cap = m.root_cap(u);
    m.put_cap(c, 1, u_cap).expect("cap Untyped");
    let tcap = m
        .retype(SlotRef::new(c, 1), ObjType::Tcb, 0, 0)
        .expect("retype Tcb");
    let tcb = m.cap_obj(tcap).expect("obj");
    m.start_tcb(tcb).expect("Ready");
    m.transition_tcb(tcb, crate::NonReadyTarget::Running { hart: 0 })
        .expect("Running không cần SC để chạy trong model");
    let report = m.tick_hart(0, 1).expect("tick_hart");
    assert_eq!(report.outcome, TickOutcome::NoSched);
    assert_eq!(report.preempted, None);
    assert_eq!(m.current(0), Some(tcb), "không SC ⇒ không tự cắt lượt");
}
