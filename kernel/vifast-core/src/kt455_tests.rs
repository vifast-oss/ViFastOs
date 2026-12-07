// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-455`** (`F1`, `D2-318`/`D2-319`) — test host cho **fastpath IPC** (`core_ipc/fastpath.rs`):
//! `Call` và `ReplyRecv` đi đường nhanh **tương đương trạng thái** slowpath, và mọi điều kiện
//! biên **rơi nguyên văn** về slowpath.
//!
//! # Cách chứng minh tương đương
//!
//! `Machine` là `Copy` và `Debug`, nên mỗi ca so sánh chạy **cùng** một rig hai lượt:
//!
//! 1. cổng **bật** (`fastpath`) — chép ảnh `Debug` của **toàn bộ** `Machine`;
//! 2. khôi phục ảnh chụp rig, bật `FASTPATH_OFF` (chỉ tồn tại khi `cargo test`) — chạy slowpath
//!    **nguyên văn**, chép ảnh `Debug`;
//! 3. hai ảnh phải **giống từng ký tự** — nghĩa là bằng nhau trên **mọi** bảng body, mọi sổ
//!    (`ipc_sent`/`ipc_delivered`/`ipc_dropped`/…), mọi trạng thái TCB, mọi hàng chờ, và cả
//!    `TestObserver` (`pair_hits`…). Đây là mức chặt nhất mà API công khai cho phép.
//!
//! Bộ đếm là `static` toàn cục nên **không** nằm trong ảnh `Debug` ⇒ không nhiễu phép so; các
//! khẳng định bộ đếm chỉ dùng `>`/`>=` (không dùng delta tuyệt đối) vì các ca chạy song song
//! cũng đột biến cùng `static` (bài học `KT-408`, `test_lock.rs`).
//!
//! # Ca kiểm
//!
//! | # | Tên | Kiểm |
//! |---|---|---|
//! | 1 | [`call_vao_duong_nhanh`] | cổng `Fast`; trạng thái đúng; `FASTPATH_CALL_HITS` tăng |
//! | 2 | [`call_bang_slowpath`] | **tương đương**: ảnh `Debug` của `Machine` trùng khít |
//! | 3 | [`reply_recv_vao_duong_nhanh`] | cổng `Fast`; trạng thái đúng; hits tăng |
//! | 4 | [`reply_recv_bang_slowpath`] | **tương đương** như ca 2 |
//! | 5 | [`call_truot_qua_nhieu_mr_van_giao_duoc`] | biên `TooManyWords` rơi slowpath **vẫn giao** 5 MR |
//! | 6 | [`call_truot_khi_khong_co_waiter`] | biên `NoWaiter` rơi slowpath **vẫn xếp hàng** |
//! | 7 | [`call_truot_khi_no_reply`] | biên `NoReply` rơi slowpath (Call = Send) |
//! | 8 | [`call_truot_khi_waiter_khong_cap_reply`] | biên `NoReplyCap` ⇒ kernel bật `no_reply` |
//! | 9 | [`call_truot_khi_cap_va_snapshot`] | biên `HasCaps` / `Snapshots` |
//! | 10 | [`call_truot_khi_reply_ban_hoac_waiter_la_chinh_tcb`] | biên `ReplyBusy` / `SelfWaiter` |
//! | 11 | [`call_truot_khi_tcb_chua_chay`] | biên `NotRunnable` |
//! | 12 | [`reply_recv_truot_khi_hang_khong_rong`] | biên `QueueNotEmpty` |
//! | 13 | [`reply_recv_truot_khi_da_co_waiter`] | biên `RecvOccupied` |
//! | 14 | [`reply_recv_truot_khi_caller_sai`] | biên `NoReplyCaller` / `CallerNotBlocked` / `SelfCaller` |
//! | 15 | [`cong_tat_bang_co_test`] | biên `Disabled` (`FASTPATH_OFF`) |
//! | 16 | [`machine_khong_ton_byte_cho_bo_dem`] | pin `size_of::<Machine>()` = `181424 B` (**0 B** thêm) |
#![cfg(test)]

extern crate std;

use core::sync::atomic::Ordering;

use crate::core_ipc::fastpath::{
    ipc_fastpath_stats, FastpathGate, FastpathMiss, FASTPATH_MAX_MR, FASTPATH_OFF,
    FASTPATH_TEST_LOCK,
};
use crate::error::{KError, ObjId, ObjType, SlotRef};
use crate::ipc::{Message, MessageInfo};
use crate::machine::Machine;
use crate::observer::TestObserver;
use crate::store::StaticStore;
use crate::tcb::TcbState;

/// Khoá nối tiếp: `FASTPATH_OFF` và các bộ đếm là `static` toàn cục.
fn lock() -> std::sync::MutexGuard<'static, ()> {
    FASTPATH_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

// ---------------------------------------------------------------------------------------------
// Rig: 1 CNode 16 ô, 1 Endpoint, 3 TCB (`Ready`), 2 Reply, 1 SC dùng chung.
// ---------------------------------------------------------------------------------------------

const S_SELF: usize = 0;
const S_UNTYPED: usize = 1;
const S_EP: usize = 2;
const S_CTL: usize = 3;
const S_CLIENT: usize = 4;
const S_SERVER: usize = 5;
const S_SC: usize = 7;
const S_REP_A: usize = 8;
const S_REP_B: usize = 9;
const S_OTHER: usize = 10;

struct Rig {
    m: Machine,
    c: u32,
    ep: SlotRef,
    ep_obj: ObjId,
    client: ObjId,
    server: ObjId,
    other: ObjId,
    rep_a: SlotRef,
    rep_a_obj: ObjId,
    rep_b: SlotRef,
    rep_b_obj: ObjId,
}

fn rig() -> Rig {
    let mut m = Machine::new();
    let u = m.add_untyped(0x8400_0000, 1 << 17);
    let c = m.add_cnode(16);
    let self_cap = m.root_cap(c);
    m.put_cap(c, S_SELF, self_cap).expect("cap CSpace");
    let u_cap = m.root_cap(u);
    m.put_cap(c, S_UNTYPED, u_cap).expect("cap Untyped");
    let mk = |m: &mut Machine, ty: ObjType, s: usize| -> ObjId {
        let cap = m
            .retype(SlotRef::new(c, S_UNTYPED), ty, 0, 0)
            .expect("retype");
        let obj = m.cap_obj(cap).expect("cap_obj");
        m.put_cap(c, s, cap).expect("put_cap");
        obj
    };
    let ep_obj = mk(&mut m, ObjType::Endpoint, S_EP);
    let mut tcb = [0u32; 3];
    for (i, s) in [S_CLIENT, S_SERVER, S_OTHER].iter().enumerate() {
        tcb[i] = mk(&mut m, ObjType::Tcb, *s);
        m.tcb_configure(SlotRef::new(c, *s), Some(SlotRef::new(c, S_SELF)))
            .expect("cspace");
    }
    let _ = mk(&mut m, ObjType::SchedControl, S_CTL);
    let _ = mk(&mut m, ObjType::SchedContext, S_SC);
    m.sched_control_configure(SlotRef::new(c, S_CTL), SlotRef::new(c, S_SC), 1_000, 10_000)
        .expect("SC budget");
    for s in [S_CLIENT, S_SERVER, S_OTHER] {
        m.set_sched_params(SlotRef::new(c, s), Some(SlotRef::new(c, S_SC)))
            .expect("sched params");
    }
    for id in tcb {
        m.start_tcb(id).expect("Ready");
    }
    // Reply tạo **sau** Endpoint/TCB ⇒ body index `0`/`1` (ca biên dùng để cấy trạng thái).
    let rep_a_obj = mk(&mut m, ObjType::Reply, S_REP_A);
    let rep_b_obj = mk(&mut m, ObjType::Reply, S_REP_B);
    Rig {
        m,
        c,
        ep: SlotRef::new(c, S_EP),
        ep_obj,
        client: tcb[0],
        server: tcb[1],
        other: tcb[2],
        rep_a: SlotRef::new(c, S_REP_A),
        rep_a_obj,
        rep_b: SlotRef::new(c, S_REP_B),
        rep_b_obj,
    }
}

/// `MessageInfo` + `len` MR đầu của [`MR`] (`caps = 0`, `no_reply = false`).
fn message(label: u32, len: u8) -> Message {
    const MR: [u64; 6] = [0x11, 0x22, 0x33, 0x44, 0x55, 0x66];
    let info = MessageInfo::new(label, 0, false, 0, len).expect("info hợp lệ");
    Message::new(info, &MR[..len as usize]).expect("message hợp lệ")
}

/// Server chờ `Recv` kèm Reply cap A ⇒ `ep.recv = Some((server, Some(capA)))`.
fn server_recv(r: &mut Rig) {
    r.m.recv(r.server, r.ep, Some(r.rep_a))
        .expect("server Recv");
}

/// Trạng thái **nóng** của `ReplyRecv`: client `BlockedOnReply{A}`, server `Ready`.
fn busy_server(r: &mut Rig) {
    server_recv(r);
    r.m.call_msg(r.client, r.ep, message(0x460, 1))
        .expect("client Call");
}

// ---------------------------------------------------------------------------------------------
// 1-4: đường nhanh + tương đương trạng thái
// ---------------------------------------------------------------------------------------------

/// **Ca 1** — `Call` có waiter + Reply cap: cổng `Fast`, message giao thẳng (0 xếp hàng), client
/// `BlockedOnReply`, `Reply.caller` bind, bộ đếm `FASTPATH_CALL_HITS` **tăng**.
#[test]
fn call_vao_duong_nhanh() {
    let _g = lock();
    let mut r = rig();
    server_recv(&mut r);
    let msg = message(0x455, 2);
    assert_eq!(
        r.m.call_fastpath_gate(r.client, r.ep_obj, &msg),
        FastpathGate::Fast
    );
    let (calls0, _, fallback0) = ipc_fastpath_stats();
    r.m.call_msg(r.client, r.ep, msg).expect("Call");
    let (calls1, _, fallback1) = ipc_fastpath_stats();
    assert!(calls1 > calls0, "Call phải đi đường nhanh");
    assert!(fallback1 >= fallback0, "bộ đếm fallback đơn điệu");
    assert_eq!(
        r.m.tcb_state(r.client).expect("state"),
        TcbState::BlockedOnReply { reply: r.rep_a_obj }
    );
    assert_eq!(r.m.tcb_state(r.server).expect("state"), TcbState::Ready);
    assert_eq!(
        r.m.reply_caller(r.rep_a_obj).expect("reply"),
        Some(r.client)
    );
    assert_eq!(
        r.m.endpoint_send_len(r.ep_obj).expect("hàng"),
        0,
        "fastpath KHÔNG xếp hàng"
    );
    assert_eq!(r.m.tcb_regs(r.server).expect("regs")[..2], [0x11, 0x22]);
    assert_eq!(
        u64::from(
            r.m.tcb_ipc_info(r.server)
                .expect("info")
                .expect("đã nhận")
                .label()
        ),
        0x455
    );
}

/// **Ca 2** — **tương đương**: cùng rig, cổng bật vs `FASTPATH_OFF` ⇒ ảnh `Debug` của **toàn
/// bộ** `Machine` phải trùng khít.
#[test]
fn call_bang_slowpath() {
    let _g = lock();
    let mut r = rig();
    server_recv(&mut r);
    let m0 = r.m;
    let msg = message(0x456, 3);
    r.m.call_msg(r.client, r.ep, msg).expect("Call nhanh");
    let fast = std::format!("{:?}", r.m);
    r.m = m0;
    FASTPATH_OFF.store(true, Ordering::Relaxed);
    let res = r.m.call_msg(r.client, r.ep, msg);
    FASTPATH_OFF.store(false, Ordering::Relaxed);
    let slow = std::format!("{:?}", r.m);
    assert!(res.is_ok(), "slowpath phải cùng kết quả `Ok`");
    assert_eq!(fast, slow, "fastpath phải tương đương trạng thái slowpath");
}

/// **Ca 3** — `ReplyRecv`: reply cho client **trước**, rồi đăng ký waiter với Reply cap B.
#[test]
fn reply_recv_vao_duong_nhanh() {
    let _g = lock();
    let mut r = rig();
    busy_server(&mut r);
    let msg = message(0x461, 2);
    assert_eq!(
        r.m.reply_recv_fastpath_gate(r.server, r.rep_a_obj, r.ep_obj, &msg),
        FastpathGate::Fast
    );
    let (_, rr0, _) = ipc_fastpath_stats();
    r.m.reply_recv(r.server, r.rep_a, r.ep, msg, Some(r.rep_b))
        .expect("ReplyRecv");
    let (_, rr1, _) = ipc_fastpath_stats();
    assert!(rr1 > rr0, "ReplyRecv phải đi đường nhanh");
    assert_eq!(r.m.tcb_state(r.client).expect("state"), TcbState::Ready);
    assert_eq!(
        r.m.tcb_state(r.server).expect("state"),
        TcbState::BlockedOnRecv {
            ep: r.ep_obj,
            reply: Some(r.rep_b_obj),
        }
    );
    assert_eq!(r.m.reply_caller(r.rep_a_obj).expect("reply A"), None);
    assert_eq!(r.m.tcb_regs(r.client).expect("regs")[..2], [0x11, 0x22]);
}

/// **Ca 4** — **tương đương** cho `ReplyRecv` (cùng khuôn ca 2).
#[test]
fn reply_recv_bang_slowpath() {
    let _g = lock();
    let mut r = rig();
    busy_server(&mut r);
    let m0 = r.m;
    let msg = message(0x462, 4);
    r.m.reply_recv(r.server, r.rep_a, r.ep, msg, Some(r.rep_b))
        .expect("ReplyRecv nhanh");
    let fast = std::format!("{:?}", r.m);
    r.m = m0;
    FASTPATH_OFF.store(true, Ordering::Relaxed);
    let res = r.m.reply_recv(r.server, r.rep_a, r.ep, msg, Some(r.rep_b));
    FASTPATH_OFF.store(false, Ordering::Relaxed);
    let slow = std::format!("{:?}", r.m);
    assert!(res.is_ok(), "slowpath phải cùng kết quả `Ok`");
    assert_eq!(fast, slow, "ReplyRecv fastpath phải tương đương slowpath");
}

// ---------------------------------------------------------------------------------------------
// 5-11: điều kiện biên của cổng `Call`
// ---------------------------------------------------------------------------------------------

/// **Ca 5** — 5 MR (`> FASTPATH_MAX_MR`) ⇒ `TooManyWords`; slowpath vẫn giao **đủ** 5 MR.
#[test]
fn call_truot_qua_nhieu_mr_van_giao_duoc() {
    let _g = lock();
    let mut r = rig();
    server_recv(&mut r);
    let msg = message(0x457, FASTPATH_MAX_MR + 1);
    assert_eq!(
        r.m.call_fastpath_gate(r.client, r.ep_obj, &msg),
        FastpathGate::Slow(FastpathMiss::TooManyWords)
    );
    r.m.call_msg(r.client, r.ep, msg).expect("Call slowpath");
    assert_eq!(
        r.m.tcb_regs(r.server).expect("regs"),
        [0x11, 0x22, 0x33, 0x44],
        "4 MR đầu vào thanh ghi"
    );
    assert_eq!(
        r.m.tcb_ipc_buffer(r.server).expect("buffer")[0],
        0x55,
        "MR thứ 5 đi qua IPC buffer (như slowpath)"
    );
    assert_eq!(
        r.m.tcb_state(r.client).expect("state"),
        TcbState::BlockedOnReply { reply: r.rep_a_obj }
    );
}

/// **Ca 6** — không có waiter ⇒ `NoWaiter`; slowpath **xếp hàng** và chặn client.
#[test]
fn call_truot_khi_khong_co_waiter() {
    let _g = lock();
    let mut r = rig();
    let msg = message(0x458, 1);
    assert_eq!(
        r.m.call_fastpath_gate(r.client, r.ep_obj, &msg),
        FastpathGate::Slow(FastpathMiss::NoWaiter)
    );
    r.m.call_msg(r.client, r.ep, msg).expect("Call slowpath");
    assert_eq!(r.m.endpoint_send_len(r.ep_obj).expect("hàng"), 1);
    assert!(matches!(
        r.m.tcb_state(r.client).expect("state"),
        TcbState::BlockedOnSend { call: true, .. }
    ));
}

/// **Ca 7** — `no_reply` ⇒ `NoReply`; slowpath giao message Coi-như-Send, client **không** chặn.
#[test]
fn call_truot_khi_no_reply() {
    let _g = lock();
    let mut r = rig();
    server_recv(&mut r);
    let info = MessageInfo::new(0x459, 0, true, 0, 1).expect("info");
    let msg = Message::new(info, &[0x77]).expect("message");
    assert_eq!(
        r.m.call_fastpath_gate(r.client, r.ep_obj, &msg),
        FastpathGate::Slow(FastpathMiss::NoReply)
    );
    r.m.call_msg(r.client, r.ep, msg).expect("Send qua Call");
    assert_eq!(r.m.tcb_state(r.client).expect("state"), TcbState::Ready);
    assert_eq!(r.m.tcb_regs(r.server).expect("regs")[0], 0x77);
}

/// **Ca 8** — waiter `Recv` **không** cấp Reply cap ⇒ `NoReplyCap`; slowpath bật `no_reply` của
/// kernel (D2-53 Q7) và client **không** chặn.
#[test]
fn call_truot_khi_waiter_khong_cap_reply() {
    let _g = lock();
    let mut r = rig();
    r.m.recv(r.server, r.ep, None).expect("server Recv");
    let msg = message(0x45a, 1);
    assert_eq!(
        r.m.call_fastpath_gate(r.client, r.ep_obj, &msg),
        FastpathGate::Slow(FastpathMiss::NoReplyCap)
    );
    assert_eq!(
        r.m.call_msg(r.client, r.ep, msg)
            .expect_err("thiếu Reply cap ⇒ slowpath trả `Cancelled`"),
        KError::Cancelled
    );
    assert_eq!(r.m.tcb_state(r.client).expect("state"), TcbState::Ready);
    assert!(
        r.m.tcb_ipc_info(r.server)
            .expect("info")
            .expect("nhận")
            .no_reply(),
        "kernel phải bật `no_reply` khi thiếu Reply cap"
    );
}

/// **Ca 9** — message mang cap ⇒ `HasCaps`; mang ảnh chụp cap ⇒ `Snapshots` (fastpath chỉ lo
/// message **0 cap**, nên `resolve_caps`/`prepare_caps` chứng minh được là rỗng).
#[test]
fn call_truot_khi_cap_va_snapshot() {
    let _g = lock();
    let mut r = rig();
    server_recv(&mut r);
    let cap = r.m.cap_at(r.c, S_REP_B).expect("cap Reply B");
    let with_cap = Message::with_cap_ids(0x45b, &[0x1], &[cap]).expect("message có cap");
    assert_eq!(
        r.m.call_fastpath_gate(r.client, r.ep_obj, &with_cap),
        FastpathGate::Slow(FastpathMiss::HasCaps)
    );
    let mut with_snap = message(0x45c, 1);
    with_snap.n_snaps = 1;
    assert_eq!(
        r.m.call_fastpath_gate(r.client, r.ep_obj, &with_snap),
        FastpathGate::Slow(FastpathMiss::Snapshots)
    );
}

/// **Ca 10** — `Reply.caller` đã bind người khác ⇒ `ReplyBusy`; waiter **chính** TCB đang `Call`
/// ⇒ `SelfWaiter`. Hai trạng thái này **không** dựng được qua API công khai (slowpath chặn từ
/// trước), nên cấy thẳng vào body — cổng phải **từ chối**, không được tin trạng thái.
#[test]
fn call_truot_khi_reply_ban_hoac_waiter_la_chinh_tcb() {
    let _g = lock();
    let mut r = rig();
    server_recv(&mut r);
    let msg = message(0x45d, 1);
    r.m.replies[0].caller = Some(r.other);
    assert_eq!(
        r.m.call_fastpath_gate(r.client, r.ep_obj, &msg),
        FastpathGate::Slow(FastpathMiss::ReplyBusy)
    );
    r.m.replies[0].caller = None;
    let cap_a = r.m.cap_at(r.c, S_REP_A).expect("cap Reply A");
    r.m.endpoints[0].recv = Some((r.client, Some(cap_a)));
    assert_eq!(
        r.m.call_fastpath_gate(r.client, r.ep_obj, &msg),
        FastpathGate::Slow(FastpathMiss::SelfWaiter)
    );
}

/// **Ca 11** — TCB chưa chạy (`Inactive`) ⇒ `NotRunnable` (cổng **không** tự `ensure_started`;
/// slowpath làm việc đó).
#[test]
fn call_truot_khi_tcb_chua_chay() {
    let _g = lock();
    let mut m2 = Machine::new();
    let u = m2.add_untyped(0x8500_0000, 1 << 16);
    let c2 = m2.add_cnode(8);
    let uc = m2.root_cap(u);
    m2.put_cap(c2, 0, uc).expect("cap");
    let ep_cap = m2
        .retype(SlotRef::new(c2, 0), ObjType::Endpoint, 0, 0)
        .expect("endpoint");
    let ep_obj = m2.cap_obj(ep_cap).expect("obj");
    m2.put_cap(c2, 1, ep_cap).expect("put");
    let tcb_cap = m2
        .retype(SlotRef::new(c2, 0), ObjType::Tcb, 0, 0)
        .expect("tcb");
    let tcb = m2.cap_obj(tcb_cap).expect("obj tcb");
    let msg = message(0x45e, 1);
    assert_eq!(
        m2.tcb_state(tcb).expect("state"),
        TcbState::Inactive,
        "rig phụ: TCB chưa `start_tcb`"
    );
    assert_eq!(
        m2.call_fastpath_gate(tcb, ep_obj, &msg),
        FastpathGate::Slow(FastpathMiss::NotRunnable)
    );
}

// ---------------------------------------------------------------------------------------------
// 12-15: điều kiện biên của cổng `ReplyRecv` + công tắc test
// ---------------------------------------------------------------------------------------------

/// **Ca 12** — hàng gửi Endpoint **không** rỗng ⇒ `QueueNotEmpty` (nửa `Recv` phải pop, không
/// phải chỉ đăng ký waiter).
#[test]
fn reply_recv_truot_khi_hang_khong_rong() {
    let _g = lock();
    let mut r = rig();
    busy_server(&mut r);
    r.m.nb_send(r.other, r.ep, message(0x463, 1))
        .expect("NBSend xếp hàng");
    let msg = message(0x464, 1);
    assert_eq!(
        r.m.reply_recv_fastpath_gate(r.server, r.rep_a_obj, r.ep_obj, &msg),
        FastpathGate::Slow(FastpathMiss::QueueNotEmpty)
    );
}

/// **Ca 13** — Endpoint đã có `Recv` waiter khác ⇒ `RecvOccupied`.
#[test]
fn reply_recv_truot_khi_da_co_waiter() {
    let _g = lock();
    let mut r = rig();
    busy_server(&mut r);
    r.m.recv(r.other, r.ep, None).expect("other Recv");
    let msg = message(0x465, 1);
    assert_eq!(
        r.m.reply_recv_fastpath_gate(r.server, r.rep_a_obj, r.ep_obj, &msg),
        FastpathGate::Slow(FastpathMiss::RecvOccupied)
    );
}

/// **Ca 14** — `Reply.caller` sai: `None` ⇒ `NoReplyCaller`; caller **không** `BlockedOnReply`
/// ⇒ `CallerNotBlocked`; caller **chính** server ⇒ `SelfCaller`.
#[test]
fn reply_recv_truot_khi_caller_sai() {
    let _g = lock();
    let mut r = rig();
    let msg = message(0x466, 1);
    assert_eq!(
        r.m.reply_recv_fastpath_gate(r.server, r.rep_a_obj, r.ep_obj, &msg),
        FastpathGate::Slow(FastpathMiss::NoReplyCaller)
    );
    r.m.replies[0].caller = Some(r.other);
    assert_eq!(
        r.m.reply_recv_fastpath_gate(r.server, r.rep_a_obj, r.ep_obj, &msg),
        FastpathGate::Slow(FastpathMiss::CallerNotBlocked)
    );
    r.m.replies[0].caller = Some(r.server);
    assert_eq!(
        r.m.reply_recv_fastpath_gate(r.server, r.rep_a_obj, r.ep_obj, &msg),
        FastpathGate::Slow(FastpathMiss::SelfCaller)
    );
}

/// **Ca 15** — công tắc `FASTPATH_OFF` (chỉ `cargo test`) đưa **mọi** đơn vị về slowpath:
/// cổng trả `Disabled` cho cả hai đường.
#[test]
fn cong_tat_bang_co_test() {
    let _g = lock();
    let mut r = rig();
    busy_server(&mut r);
    let msg = message(0x467, 1);
    FASTPATH_OFF.store(true, Ordering::Relaxed);
    // Công tắc được kiểm **trước** mọi điều kiện khác ⇒ cả hai cổng cùng `Disabled`.
    assert_eq!(
        r.m.call_fastpath_gate(r.client, r.ep_obj, &msg),
        FastpathGate::Slow(FastpathMiss::Disabled)
    );
    assert_eq!(
        r.m.reply_recv_fastpath_gate(r.server, r.rep_a_obj, r.ep_obj, &msg),
        FastpathGate::Slow(FastpathMiss::Disabled)
    );
    FASTPATH_OFF.store(false, Ordering::Relaxed);
    assert_eq!(
        r.m.reply_recv_fastpath_gate(r.server, r.rep_a_obj, r.ep_obj, &msg),
        FastpathGate::Fast,
        "tắt công tắc ⇒ cổng lại `Fast`"
    );
}

// ---------------------------------------------------------------------------------------------
// 16: 0 byte
// ---------------------------------------------------------------------------------------------

/// **Ca 16** — bộ đếm là `static` ⇒ `Machine` **0 B** thêm: pin `181424 B` (`D2-274`) **không**
/// đổi, và bản `NoopObserver` (ảnh sản phẩm) vẫn nhỏ hơn (không có sổ quan sát).
#[test]
fn machine_khong_ton_byte_cho_bo_dem() {
    assert_eq!(
        core::mem::size_of::<Machine>(),
        181_424,
        "KT-455 không được thêm byte nào vào Machine (trần KT-312 = 184832)"
    );
    assert!(
        core::mem::size_of::<Machine<StaticStore, crate::observer::NoopObserver>>()
            < core::mem::size_of::<Machine<StaticStore, TestObserver>>(),
        "NoopObserver (ảnh sản phẩm) phải nhỏ hơn TestObserver"
    );
    let _ = ipc_fastpath_stats();
}
