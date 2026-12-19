// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-857** (`D2-389`, `DM-18b`) — test host cho **deadline per TCB** + `RecvTimeout` (16):
//!
//! | # | Ca | Kiểm |
//! |---|---|---|
//! | 1 | [`kt857_het_han_tra_timeout_khong_nuot_message`] | hết deadline ⇒ `Timeout` 16, gỡ waiter, message gửi **sau** đó không bị nuốt |
//! | 2 | [`kt857_message_thang_deadline`] | message tới **trước/đúng** deadline thắng, deadline bị xoá, không có `Timeout` |
//! | 3 | [`kt857_exit_va_abort_xoa_deadline`] | `Exit`/`Suspend(Abort)` xoá deadline, hết hạn muộn không đánh thức lại |
//! | 4 | [`kt857_notification_timeout_khong_nuot_signal`] | `RecvTimeout` trên Notification: hết hạn `Timeout`, signal sau đó còn nguyên |
//! | 5 | [`kt857_syscall_16_recv_timeout`] | syscall 16: chặn + deadline tuyệt đối = `now_ns + timeout_ns`, 0 = vô hạn, `Timeout` 16 tiêu thụ một lần; 17 vẫn `RangeError` |
//! | 6 | [`kt857_khong_tang_kich_thuoc`] | `TcbCore <= 496 B`, `TcbData = 824 B`, `Machine = 181424 B` (0 B thêm — nhồi vào đệm sẵn có) |
//! | 7 | [`kt857_has_runnable_cho_idle`] | `has_runnable_tcb` đúng khi mọi TCB chặn (điều kiện `wfi` của nền tảng) |
#![cfg(test)]

extern crate std;

use crate::error::{ObjId, ObjType, SlotRef};
use crate::ipc::{Message, MessageInfo};
use crate::machine::Machine;
use crate::observer::TestObserver;
use crate::store::StaticStore;
use crate::syscall::{dispatch, SyscallEnv, SyscallOutcome, REPLY_NONE};
use crate::tcb::SuspendMode;
use crate::{KError, NonReadyTarget, TcbState};

type M = Machine<StaticStore, TestObserver>;
const BASE: u64 = 0x2000_0000;

struct Rig {
    m: M,
    recv: ObjId,
    send: ObjId,
    recv_slot: SlotRef,
    ep: ObjId,
    ep_slot: SlotRef,
    ntfn: ObjId,
    ntfn_slot: SlotRef,
}

fn rig() -> Rig {
    let mut m = Machine::with_harts(1);
    m.add_untyped(BASE, 1 << 20);
    let u = m.add_untyped(BASE, 1 << 20);
    let root = m.add_cnode(32);
    let uc = m.root_cap(u);
    m.put_cap(root, 0, uc).expect("cap Untyped");
    let mut obj = [0u32; 7];
    for (i, ty) in [
        ObjType::Tcb,
        ObjType::Tcb,
        ObjType::Endpoint,
        ObjType::SchedControl,
        ObjType::SchedContext,
        ObjType::Reply,
        ObjType::Notification,
    ]
    .iter()
    .enumerate()
    {
        let cap = m.retype(SlotRef::new(root, 0), *ty, 0, 0).expect("retype");
        m.put_cap(root, 1 + i, cap).expect("put cap");
        obj[i] = m.cap_obj(cap).expect("obj");
    }
    let cs = m.root_cap(root);
    m.put_cap(root, 8, cs).expect("cap cspace");
    let tcb_slots = [SlotRef::new(root, 1), SlotRef::new(root, 2)];
    for s in tcb_slots {
        m.tcb_configure(s, Some(SlotRef::new(root, 8)))
            .expect("cspace");
    }
    m.sched_control_configure(SlotRef::new(root, 4), SlotRef::new(root, 5), 100, 1_000)
        .expect("SC");
    for (i, s) in tcb_slots.iter().enumerate() {
        m.set_sched_params(*s, Some(SlotRef::new(root, 5)))
            .expect("params");
        m.tcb_set_priority(*s, 3, 10).expect("priority");
        m.start_tcb(obj[i]).expect("Ready");
    }
    m.transition_tcb(obj[0], NonReadyTarget::Running { hart: 0 })
        .expect("Running");
    Rig {
        m,
        recv: obj[0],
        send: obj[1],
        recv_slot: tcb_slots[0],
        ep: obj[2],
        ep_slot: SlotRef::new(root, 3),
        ntfn: obj[6],
        ntfn_slot: SlotRef::new(root, 7),
    }
}

fn message() -> Message {
    let info = MessageInfo::new(7, 0, false, 0, 1).expect("info");
    Message::new(info, &[0xAB]).expect("message")
}

fn wait_ep(r: &mut Rig, deadline_ns: u64) {
    r.m.recv_timeout(r.recv, r.ep_slot, None, deadline_ns)
        .expect("RecvTimeout blocks");
}

struct Env {
    now: u64,
}

impl SyscallEnv<StaticStore> for Env {
    fn put_str(&mut self, _ptr: u64, _len: u64) -> Result<u64, u64> {
        Ok(0)
    }
    fn resolve_addr(&mut self, _va: u64) -> Result<(u32, u32), u64> {
        Err(KError::NotMapped.id() as u64)
    }
    fn now_ns(&mut self) -> u64 {
        self.now
    }
    fn features(&mut self) -> u64 {
        0
    }
    fn num_harts(&mut self) -> u64 {
        1
    }
}

#[test]
fn kt857_het_han_tra_timeout_khong_nuot_message() {
    let mut r = rig();
    wait_ep(&mut r, 10_000);
    assert!(matches!(
        r.m.tcb_state(r.recv),
        Ok(TcbState::BlockedOnRecv { .. })
    ));
    assert_eq!(r.m.tcb_deadline_ns(r.recv), Ok(10_000));
    assert_eq!(
        r.m.endpoint_info(r.ep).expect("ep").recv_waiter,
        Some(r.recv)
    );
    // Chưa tới deadline: không có gì hết hạn.
    assert_eq!(r.m.expire_deadlines(9_999), 0);
    assert_eq!(r.m.tcb_deadline_ns(r.recv), Ok(10_000));
    // Đúng deadline: Timeout 16 một lần, gỡ waiter, xoá deadline.
    assert_eq!(r.m.expire_deadlines(10_000), 1);
    assert_eq!(r.m.tcb_state(r.recv), Ok(TcbState::Ready));
    assert_eq!(r.m.tcb_deadline_ns(r.recv), Ok(0));
    assert_eq!(r.m.tcb_last_ipc_error(r.recv), Ok(Some(KError::Timeout)));
    assert!(r.m.take_tcb_timeout(r.recv).expect("take"));
    assert!(!r.m.take_tcb_timeout(r.recv).expect("take lần hai"));
    assert_eq!(r.m.endpoint_info(r.ep).expect("ep").recv_waiter, None);
    // Hết hạn lần nữa: không làm gì.
    assert_eq!(r.m.expire_deadlines(20_000), 0);
    // Message gửi **sau** timeout không bị nuốt: vẫn nằm trong hàng, Recv sau lấy được.
    r.m.nb_send(r.send, r.ep_slot, message()).expect("NBSend");
    assert_eq!(r.m.endpoint_info(r.ep).expect("ep").len, 1);
    r.m.recv(r.recv, r.ep_slot, None).expect("Recv sau timeout");
    assert!(r.m.tcb_ipc_info(r.recv).expect("area").is_some());
    assert_eq!(r.m.endpoint_info(r.ep).expect("ep").len, 0);
}

#[test]
fn kt857_message_thang_deadline() {
    let mut r = rig();
    wait_ep(&mut r, 10_000);
    // Message tới đúng thời điểm deadline (trước lượt expire): message thắng.
    r.m.nb_send(r.send, r.ep_slot, message()).expect("NBSend");
    assert_eq!(r.m.tcb_state(r.recv), Ok(TcbState::Ready));
    assert_eq!(r.m.tcb_deadline_ns(r.recv), Ok(0));
    assert_eq!(r.m.expire_deadlines(10_000), 0, "message đã thắng deadline");
    assert!(!r.m.take_tcb_timeout(r.recv).expect("take"));
    assert!(r.m.tcb_ipc_info(r.recv).expect("area").is_some());
    assert_eq!(r.m.tcb_last_ipc_error(r.recv), Ok(None));
}

#[test]
fn kt857_exit_va_abort_xoa_deadline() {
    // Exit xoá deadline + waiter.
    let mut r = rig();
    wait_ep(&mut r, 10_000);
    r.m.exit(r.recv, 7).expect("Exit");
    assert_eq!(r.m.tcb_state(r.recv), Ok(TcbState::Inactive));
    assert_eq!(r.m.tcb_deadline_ns(r.recv), Ok(0));
    assert_eq!(r.m.endpoint_info(r.ep).expect("ep").recv_waiter, None);
    assert_eq!(r.m.tcb_info_obj(r.recv).expect("info").exit_code, Some(7));
    assert_eq!(r.m.expire_deadlines(100_000), 0);
    assert_eq!(r.m.tcb_state(r.recv), Ok(TcbState::Inactive));
    assert!(!r.m.take_tcb_timeout(r.recv).expect("take"));

    // Suspend(Abort) xoá deadline + waiter.
    let mut r = rig();
    wait_ep(&mut r, 10_000);
    r.m.tcb_suspend(r.recv_slot, SuspendMode::Abort)
        .expect("Abort");
    assert_eq!(r.m.tcb_state(r.recv), Ok(TcbState::Ready));
    assert_eq!(r.m.tcb_deadline_ns(r.recv), Ok(0));
    assert_eq!(r.m.endpoint_info(r.ep).expect("ep").recv_waiter, None);
    assert_eq!(r.m.expire_deadlines(100_000), 0);
    assert_eq!(r.m.tcb_state(r.recv), Ok(TcbState::Ready));
    assert!(!r.m.take_tcb_timeout(r.recv).expect("take"));
}

#[test]
fn kt857_notification_timeout_khong_nuot_signal() {
    let mut r = rig();
    r.m.recv_timeout(r.recv, r.ntfn_slot, None, 5_000)
        .expect("RecvTimeout notification");
    assert!(matches!(
        r.m.tcb_state(r.recv),
        Ok(TcbState::BlockedOnNotification { .. })
    ));
    assert_eq!(r.m.tcb_deadline_ns(r.recv), Ok(5_000));
    assert_eq!(r.m.notification_waiter(r.ntfn), Ok(Some(r.recv)));
    assert_eq!(r.m.expire_deadlines(5_000), 1);
    assert_eq!(r.m.tcb_state(r.recv), Ok(TcbState::Ready));
    assert_eq!(r.m.notification_waiter(r.ntfn), Ok(None));
    assert!(r.m.take_tcb_timeout(r.recv).expect("take"));
    // Signal sau timeout không bị nuốt.
    r.m.notification_signal(r.ntfn, 9).expect("Signal");
    assert_eq!(r.m.notification_word(r.ntfn), Ok(9));
    r.m.recv(r.recv, r.ntfn_slot, None)
        .expect("Recv notification");
    let n = r.m.take_tcb_notification(r.recv).expect("take notif");
    assert_eq!(n.map(|v| (v.word, v.badge)), Some((9, 9)));
    assert_eq!(r.m.notification_word(r.ntfn), Ok(0));
}

#[test]
fn kt857_syscall_16_recv_timeout() {
    let mut r = rig();
    let mut env = Env { now: 1_000 };
    let out = dispatch(
        &mut r.m,
        r.recv,
        0,
        16,
        [r.ep_slot.slot as u64, REPLY_NONE, 5_000, 0, 0, 0],
        &mut env,
    );
    match out {
        SyscallOutcome::Switched { state } => {
            assert!(matches!(state, TcbState::BlockedOnRecv { .. }));
        }
        other => panic!("cần Switched, thấy {other:?}"),
    }
    assert_eq!(
        r.m.tcb_deadline_ns(r.recv),
        Ok(6_000),
        "deadline = now_ns + timeout_ns"
    );
    assert_eq!(r.m.expire_deadlines(5_999), 0);
    assert_eq!(r.m.expire_deadlines(6_000), 1);
    assert_eq!(r.m.tcb_state(r.recv), Ok(TcbState::Ready));
    assert!(r.m.take_tcb_timeout(r.recv).expect("take"));
    assert_eq!(r.m.tcb_last_ipc_error(r.recv), Ok(Some(KError::Timeout)));

    // timeout_ns = 0 ⇒ vô hạn (không gắn deadline), như Recv.
    let out = dispatch(
        &mut r.m,
        r.recv,
        0,
        16,
        [r.ep_slot.slot as u64, REPLY_NONE, 0, 0, 0, 0],
        &mut env,
    );
    assert!(matches!(
        out,
        SyscallOutcome::Switched {
            state: TcbState::BlockedOnRecv { .. }
        }
    ));
    assert_eq!(r.m.tcb_deadline_ns(r.recv), Ok(0));
    assert_eq!(r.m.expire_deadlines(u64::MAX - 1), 0);

    // 17 (WaitTimeout) vẫn reserved ⇒ RangeError 19; TCB không đổi.
    let out = dispatch(&mut r.m, r.recv, 0, 17, [0; 6], &mut env);
    match out {
        SyscallOutcome::Return(ret) => assert_eq!(ret.error, 19),
        other => panic!("cần Return, thấy {other:?}"),
    }
    assert!(matches!(
        r.m.tcb_state(r.recv),
        Ok(TcbState::BlockedOnRecv { .. })
    ));
}

#[test]
fn kt857_khong_tang_kich_thuoc() {
    assert!(
        core::mem::size_of::<crate::tcbdata::TcbCore>() <= 496,
        "TcbCore vượt 496 B"
    );
    assert_eq!(
        core::mem::size_of::<crate::tcbdata::TcbData>(),
        824,
        "TcbData không được tăng (deadline nhồi vào đệm sẵn có)"
    );
    assert_eq!(
        core::mem::size_of::<M>(),
        181_424,
        "Machine pin 181424 B (D2-274) không đổi"
    );
}

#[test]
fn kt857_has_runnable_cho_idle() {
    let mut r = rig();
    assert!(r.m.has_runnable_tcb(), "recv đang Running");
    r.m.exit(r.send, 0)
        .expect("tắt sender Ready để chỉ còn recv");
    wait_ep(&mut r, 10_000);
    assert!(!r.m.has_runnable_tcb(), "mọi TCB chặn ⇒ idle");
    assert_eq!(r.m.expire_deadlines(10_000), 1);
    assert!(r.m.has_runnable_tcb(), "hết hạn ⇒ TCB Ready");
}
