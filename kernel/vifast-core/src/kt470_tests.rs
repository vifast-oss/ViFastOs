// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-470`** (`D2-321`/`D2-322`, Tường #5 + telemetry `KT-455`) — test host cho **hai đường
//! nóng `O(N)`** của lõi và cho **telemetry fastpath** mà `test/boot/bench-fs.sh` in ra:
//!
//! | # | Ca | Kiểm |
//! |---|---|---|
//! | 1 | [`kt470_set_now_khong_tang_theo_n_objects`] | `Machine::set_now()` chỉ duyệt **SC body** (`0..n_scs`), **không** duyệt `0..n_objects`: số bước quét **không đổi** khi `n_objects` tăng từ 4 → 512 (đo đếm bước + thời gian in kèm, **không** ngưỡng theo đồng hồ) |
//! | 2 | [`kt470_unlink_khong_tang_theo_n_endpoints`] | `unlink_tcb_queues()` trỏ `O(1)` theo `TcbState`: số ô bảng chạm **không đổi** khi `n_endpoints` 1 → 16 (+32 Reply, +16 Notification) |
//! | 3 | [`kt470_unlink_tuong_duong_ban_cu`] | 7 trạng thái chờ (Recv/Send/Reply/Notification/Address/Ready/NBSend+Send): bản mới và **bản quét đầy đủ cũ** (chép nguyên văn trong tệp này) cho **cùng** số hàng gỡ, cùng `ipc_dropped`, cùng **toàn bộ** ảnh `Debug` của `Machine` |
//! | 4 | [`kt470_fastpath_probe`] | `ipc_fastpath_stats()` tăng thật khi `Call`/`ReplyRecv` đi đường nhanh; in dòng `# ipc fastpath: call=… reply_recv=… fallback=…` cho `bench-fs.sh` |
//!
//! # Vì sao đo **bước quét** chứ không chỉ đo đồng hồ
//!
//! `cargo test` chạy song song và máy đo là máy thật ⇒ một khẳng định theo `Instant` sẽ flaky
//! trong cổng. Bộ đếm `KT470_*_STEPS` (`#[cfg(test)]`, **0 B/0 nhánh** trong ảnh sản phẩm — cùng
//! khuôn `fastpath_off()` của `KT-455`) đếm **đúng số ô bảng mà vòng lặp chạm**: đó là độ phức
//! tạp của đường nóng, tất định và **đỏ-trước** được (bản cũ quét `n_objects`/toàn bảng).
//! Thời gian `ns/call` vẫn được **in** kèm làm số đo tham khảo nhưng **không** dùng làm cửa.
//!
//! # Bản quét đầy đủ cũ
//!
//! [`unlink_reference`] là **bản chép nguyên văn** thân `unlink_tcb_queues()` trước `KT-470`
//! (quét `0..n_endpoints`, `0..n_replies`, `0..n_notifications`). Ca 3 chạy **cả hai** trên hai
//! bản sao `Machine` (Copy) rồi so ảnh `Debug` từng ký tự — mức chặt nhất mà API nội bộ cho phép,
//! nên bản `O(1)` chỉ được coi là tương đương khi trùng khít bản quét đầy đủ ở mọi trạng thái
//! chờ đã dựng.
#![cfg(test)]

extern crate std;

use core::hint::black_box;
use core::sync::atomic::Ordering;
use std::println;
use std::thread;
use std::time::Instant;

use crate::core_ipc::fastpath::{ipc_fastpath_stats, FASTPATH_TEST_LOCK};
use crate::error::{ObjId, ObjType, SlotRef};
use crate::ipc::{Message, MessageInfo};
use crate::machine::{Machine, MAX_ENDPOINTS, MAX_NOTIFICATIONS, MAX_REPLIES};
use crate::machine::{KT470_SET_NOW_STEPS, KT470_UNLINK_STEPS};
use crate::objstate::{waitaddr_bucket, ENDPOINT_QUEUE_CAP, NODE_NONE};
use crate::observer::TestObserver;
use crate::store::{StaticStore, UntypedStore, GENERAL_MAX_WAIT_NODES};
use crate::tcb::TcbState;

/// `Machine` của mô hình Mission (ảnh sản phẩm) — dùng cho ca liên kết Reply/Notification.
type MS = Machine<StaticStore, TestObserver>;
/// `Machine` của mô hình General (`GENERAL_MAX_OBJECTS = 1.024` object).
type MG = Machine<UntypedStore, TestObserver>;

// =============================================================================================
// Tiện ích
// =============================================================================================

/// `MessageInfo` + `len` MR đầu (`caps = 0`, `no_reply = false`) — cùng khuôn `kt455_tests`.
fn message(label: u32, len: u8) -> Message {
    const MR: [u64; 6] = [0x11, 0x22, 0x33, 0x44, 0x55, 0x66];
    let info = MessageInfo::new(label, 0, false, 0, len).expect("info hợp lệ");
    Message::new(info, &MR[..len as usize]).expect("message hợp lệ")
}

/// Số bước quét **tất định** của một lần gọi `set_now`, cộng dồn `calls` lần (mỗi lần `now` +1).
fn set_now_steps(m: &mut MG, calls: u64) -> (u64, u128) {
    let f: fn(&mut MG, u64) -> u64 = MG::set_now;
    let before = KT470_SET_NOW_STEPS.load(Ordering::Relaxed) as u64;
    let mut now = m.now_ticks();
    let t = Instant::now();
    for _ in 0..calls {
        now += 1;
        let _ = black_box(f(black_box(m), now));
    }
    let ns = t.elapsed().as_nanos();
    (
        KT470_SET_NOW_STEPS.load(Ordering::Relaxed) as u64 - before,
        ns,
    )
}

/// Số ô bảng chạm của một lần gọi `unlink_tcb_queues`, cộng dồn `calls` lần.
fn unlink_steps(m: &mut MS, tcb: ObjId, calls: u64) -> (u64, u128) {
    let f: fn(&mut MS, ObjId) -> usize = MS::unlink_tcb_queues;
    let before = KT470_UNLINK_STEPS.load(Ordering::Relaxed) as u64;
    let t = Instant::now();
    for _ in 0..calls {
        let _ = black_box(f(black_box(m), black_box(tcb)));
    }
    let ns = t.elapsed().as_nanos();
    (
        KT470_UNLINK_STEPS.load(Ordering::Relaxed) as u64 - before,
        ns,
    )
}

// =============================================================================================
// Ca 1 — `set_now` không tăng theo `n_objects`
// =============================================================================================

/// Máy General tối thiểu **có 1 `SchedContext` đã `Configure`** (cùng khuôn `kt408c_tests::rig`):
/// `set_now` phải chạm **đúng** `SchedContext`, không phải 1.024 ô `objects[]`.
fn general_sc_rig() -> MG {
    let mut m = MG::with_observer(1);
    let u = m.add_untyped(0x8400_0000, 1 << 20);
    let c = m.add_cnode(16);
    let self_cap = m.root_cap(c);
    m.put_cap(c, 0, self_cap).expect("self cap");
    let u_cap = m.root_cap(u);
    m.put_cap(c, 1, u_cap).expect("cap Untyped");
    let ctl = m
        .retype(SlotRef::new(c, 1), ObjType::SchedControl, 0, 0)
        .expect("retype SchedControl");
    m.put_cap(c, 2, ctl).expect("put ctl");
    let sc = m
        .retype(SlotRef::new(c, 1), ObjType::SchedContext, 0, 0)
        .expect("retype SchedContext");
    m.put_cap(c, 3, sc).expect("put sc");
    m.sched_control_configure(SlotRef::new(c, 2), SlotRef::new(c, 3), 4, 8)
        .expect("SC budget 4/8");
    m
}

/// **Ca 1** — `set_now` chỉ duyệt `0..n_scs`: cùng **1** SC, `n_objects` 4 → **512** (thêm 508
/// TCB rỗng) mà số bước quét **không đổi**. Bản cũ quét `0..n_objects` ⇒ ca này **ĐỎ**.
///
/// Ngân sách: `CALLS = 5.000` lần gọi mỗi máy; cửa là **bộ đếm bước** (tất định), thời gian chỉ
/// in ra làm số đo tham khảo nên không thể làm cổng flaky.
#[test]
fn kt470_set_now_khong_tang_theo_n_objects() {
    // `Machine<UntypedStore>` ≈ 655 KiB (bảng General) ⇒ luồng riêng 32 MiB như `kt448_tests`.
    thread::Builder::new()
        .stack_size(32 << 20)
        .spawn(|| {
            const CALLS: u64 = 5_000;
            const DUM_TCBS: usize = 508;
            let mut small = general_sc_rig();
            let n_objects_small = small.object_count();
            let n_scs_small = small.n_scs;
            assert_eq!(n_scs_small, 1, "rig phải có đúng 1 SchedContext");
            let (steps_small, ns_small) = set_now_steps(&mut small, CALLS);

            // Cùng SC, chỉ **thêm object không-SC**: nếu `set_now` còn duyệt `n_objects` thì
            // chi phí tăng 128×; nếu đã trỏ `0..n_scs` thì giữ nguyên.
            let mut big = small;
            for _ in 0..DUM_TCBS {
                let _ = big.add_kernel_object(ObjType::Tcb);
            }
            let n_objects_big = big.object_count();
            let n_scs_big = big.n_scs;
            assert_eq!(n_scs_big, n_scs_small, "thêm TCB không được đổi `n_scs`");
            assert!(
                n_objects_big >= 512,
                "ca phải đủ lớn: n_objects_big = {n_objects_big} < 512"
            );
            let (steps_big, ns_big) = set_now_steps(&mut big, CALLS);

            let per_call_small = steps_small as f64 / CALLS as f64;
            let per_call_big = steps_big as f64 / CALLS as f64;
            println!(
                "# kt470 microbench set_now: n_objects_small={} n_objects_big={} n_scs={} calls={} steps_small={} steps_big={} per_call_small={:.3} per_call_big={:.3} ns_per_call_small={:.3} ns_per_call_big={:.3} ratio_ns={:.2}",
                n_objects_small,
                n_objects_big,
                n_scs_big,
                CALLS,
                steps_small,
                steps_big,
                per_call_small,
                per_call_big,
                ns_small as f64 / CALLS as f64,
                ns_big as f64 / CALLS as f64,
                (ns_big as f64 / ns_small.max(1) as f64 * 100.0).round() / 100.0
            );

            // Cửa **tất định**: số bước không tăng theo `n_objects`. Dung sai 4.096 bước trên
            // 5.000 lần gọi chỉ để nuốt nhiễu từ ca `kt408c` chạy song song (nếu có).
            assert!(
                steps_big <= CALLS * 4,
                "set_now quét quá nhiều bước: {steps_big} bước / {CALLS} lần gọi (cần ≤ {}; bản cũ quét `n_objects` = {n_objects_big} ⇒ ≈ {})",
                CALLS * 4,
                CALLS * n_objects_big as u64
            );
            assert!(
                steps_big <= steps_small + 4_096,
                "chi phí `set_now` TĂNG theo `n_objects`: {steps_big} bước (n_objects={n_objects_big}) vs {steps_small} bước (n_objects={n_objects_small})"
            );
            // In kèm bằng chứng SC **thật sự** được nạp lại (ca không rỗng nghĩa).
            assert!(steps_small > 0 && steps_big > 0);
        })
        .expect("spawn ca General")
        .join()
        .expect("ca General không panic");
}

// =============================================================================================
// Ca 2 — `unlink_tcb_queues` không tăng theo `n_endpoints`
// =============================================================================================

/// Cấu hình `unlink`: 1 CNode 128 ô, 1 TCB "victim" `BlockedOnRecv` trên Endpoint 0; khi `fill`,
/// thêm 15 Endpoint (có message `NBSend` xếp hàng), 32 Reply, 16 Notification.
fn unlink_rig(fill: bool) -> (MS, ObjId) {
    let mut m = MS::new();
    let c = m.add_cnode(128);
    let self_cap = m.root_cap(c);
    m.put_cap(c, 0, self_cap).expect("self cap");

    let ep0 = m.add_kernel_object(ObjType::Endpoint);
    let ep0_cap = m.root_cap(ep0);
    m.put_cap(c, 10, ep0_cap).expect("cap ep0");
    let victim = m.add_kernel_object(ObjType::Tcb);
    let v_cap = m.root_cap(victim);
    m.put_cap(c, 30, v_cap).expect("cap victim");
    m.tcb_configure(SlotRef::new(c, 30), Some(SlotRef::new(c, 0)))
        .expect("cspace victim");
    m.start_tcb(victim).expect("victim Ready");
    m.recv(victim, SlotRef::new(c, 10), None)
        .expect("victim Recv trên ep0");

    if fill {
        // 15 Endpoint còn lại (đầy bảng `MAX_ENDPOINTS = 16`).
        let mut extra_ep = [SlotRef::new(c, 10); MAX_ENDPOINTS - 1];
        for (i, slot) in extra_ep.iter_mut().enumerate() {
            let ep = m.add_kernel_object(ObjType::Endpoint);
            let cap = m.root_cap(ep);
            m.put_cap(c, 11 + i, cap).expect("cap endpoint");
            *slot = SlotRef::new(c, 11 + i);
        }
        // Reply + Notification: bảng đầy để bản quét đầy đủ **phải** đi qua hết.
        for i in 0..MAX_REPLIES {
            let rep = m.add_kernel_object(ObjType::Reply);
            let cap = m.root_cap(rep);
            m.put_cap(c, 40 + i, cap).expect("cap reply");
        }
        for i in 0..MAX_NOTIFICATIONS {
            let ntfn = m.add_kernel_object(ObjType::Notification);
            let cap = m.root_cap(ntfn);
            m.put_cap(c, 80 + i, cap).expect("cap notification");
        }
        // Người gửi `NBSend` (Ready) xếp message vào hàng của 3 Endpoint đầu: bản quét đầy đủ
        // phải **duyệt từng message**, bản `O(1)` không chạm các hàng này.
        let nb = m.add_kernel_object(ObjType::Tcb);
        let nb_cap = m.root_cap(nb);
        m.put_cap(c, 31, nb_cap).expect("cap nb");
        m.tcb_configure(SlotRef::new(c, 31), Some(SlotRef::new(c, 0)))
            .expect("cspace nb");
        m.start_tcb(nb).expect("nb Ready");
        for slot in [11usize, 12, 13] {
            for _ in 0..5 {
                m.nb_send(nb, SlotRef::new(c, slot), message(0x470, 1))
                    .expect("NBSend xếp hàng");
            }
        }
    }
    (m, victim)
}

/// **Ca 2** — cùng một `BlockedOnRecv`, bảng Endpoint 1 → 16 (+ 32 Reply + 16 Notification + 15
/// message hàng): số ô bảng `unlink_tcb_queues` chạm **không đổi**. Bản cũ quét toàn bảng ⇒ ĐỎ.
#[test]
fn kt470_unlink_khong_tang_theo_n_endpoints() {
    const CALLS: u64 = 5_000;
    let (mut small, victim_small) = unlink_rig(false);
    assert_eq!(small.n_endpoints, 1);
    assert_eq!(small.n_replies, 0);
    assert_eq!(small.n_notifications, 0);
    let (steps_small, ns_small) = unlink_steps(&mut small, victim_small, CALLS);

    let (mut big, victim_big) = unlink_rig(true);
    assert_eq!(big.n_endpoints, MAX_ENDPOINTS);
    assert_eq!(big.n_replies, MAX_REPLIES);
    assert_eq!(big.n_notifications, MAX_NOTIFICATIONS);
    let queued: usize = (0..big.n_endpoints)
        .map(|i| big.endpoints[i].send.len())
        .sum();
    assert_eq!(queued, 15, "15 message NBSend phải còn trong hàng");
    let (steps_big, ns_big) = unlink_steps(&mut big, victim_big, CALLS);

    let per_call_small = steps_small as f64 / CALLS as f64;
    let per_call_big = steps_big as f64 / CALLS as f64;
    println!(
        "# kt470 microbench unlink: n_endpoints_small={} n_endpoints_big={} n_replies_big={} n_notifications_big={} queued_msgs={} calls={} steps_small={} steps_big={} per_call_small={:.3} per_call_big={:.3} ns_per_call_small={:.3} ns_per_call_big={:.3} ratio_ns={:.2}",
        small.n_endpoints,
        big.n_endpoints,
        big.n_replies,
        big.n_notifications,
        queued,
        CALLS,
        steps_small,
        steps_big,
        per_call_small,
        per_call_big,
        ns_small as f64 / CALLS as f64,
        ns_big as f64 / CALLS as f64,
        (ns_big as f64 / ns_small.max(1) as f64 * 100.0).round() / 100.0
    );

    // Cửa **tất định**: ô bảng chạm không tăng theo `n_endpoints`/`n_replies`/`n_notifications`.
    // Bản cũ chạm ≈ 1 + 15 + 32 + 16 = 64 ô/lần ⇒ ≈ 320.000 bước; trần dưới đây là 20.000.
    assert!(
        steps_big <= CALLS * 4,
        "unlink quét quá nhiều ô bảng: {steps_big} bước / {CALLS} lần gọi (cần ≤ {}; bản cũ quét `n_endpoints`={} + `n_replies`={} + `n_notifications`={})",
        CALLS * 4,
        big.n_endpoints,
        big.n_replies,
        big.n_notifications
    );
    assert!(
        steps_big <= steps_small + 4_096,
        "chi phí `unlink_tcb_queues` TĂNG theo bảng: {steps_big} bước (bảng đầy) vs {steps_small} bước (bảng 1 Endpoint)"
    );
    assert!(steps_small > 0 && steps_big > 0);
}

// =============================================================================================
// Ca 3 — tương đương bản quét đầy đủ cũ (oracle trong tệp)
// =============================================================================================

/// **Bản quét đầy đủ cũ** của `unlink_tcb_queues` — chép **nguyên văn** thân hàm trước `KT-470`
/// (kể cả thứ tự gỡ + `ipc_dropped`) để ca 3 so ảnh trạng thái hai bản.
fn unlink_reference(m: &mut MS, tcb: ObjId) -> usize {
    let mut removed = 0usize;
    let mut msg_dropped = 0usize;
    for i in 0..m.n_endpoints {
        if let Some((w, _)) = m.endpoints[i].recv {
            if w == tcb {
                m.endpoints[i].recv = None;
                removed += 1;
            }
        }
        let mut keep = [0u16; ENDPOINT_QUEUE_CAP];
        let mut slots = [0u16; ENDPOINT_QUEUE_CAP];
        let mut ns = 0usize;
        for mi in m.endpoints[i].send.iter(&m.ipc_msgs) {
            slots[ns] = mi;
            ns += 1;
        }
        let mut nk = 0usize;
        for &mi in &slots[..ns] {
            let q = m.ipc_msgs[mi as usize];
            if q.sender == tcb && q.blocking {
                if q.msg.is_some() {
                    msg_dropped += 1;
                }
                m.free_ipc_msg(mi);
            } else {
                keep[nk] = mi;
                nk += 1;
            }
        }
        if nk != m.endpoints[i].send.len() {
            m.endpoints[i].send.kept(&keep[..nk], &mut m.ipc_msgs);
            removed += 1;
        }
    }
    for i in 0..m.n_replies {
        if m.replies[i].caller == Some(tcb) {
            m.replies[i].caller = None;
            removed += 1;
        }
    }
    for i in 0..m.n_notifications {
        if m.notifications[i].waiter == Some(tcb) {
            m.notifications[i].waiter = None;
            removed += 1;
        }
    }
    if let Ok(TcbState::BlockedOnAddress { frame, offset }) = m.tcb_state(tcb) {
        let b = waitaddr_bucket(frame, offset);
        let mut keep = [0u16; GENERAL_MAX_WAIT_NODES];
        let mut nk = 0usize;
        let mut cur = m.wait_buckets[b];
        while cur != NODE_NONE {
            let node = m.wait_nodes[cur as usize];
            if node.alive && node.tcb == tcb {
                m.free_wait_node(cur);
                removed += 1;
            } else {
                keep[nk] = cur;
                nk += 1;
            }
            cur = node.next;
        }
        m.wait_buckets[b] = NODE_NONE;
        m.wait_buckets_tail[b] = NODE_NONE;
        for k in 0..nk {
            let prev = if k == 0 { NODE_NONE } else { keep[k - 1] };
            m.wait_nodes[keep[k] as usize].next = NODE_NONE;
            if prev == NODE_NONE {
                m.wait_buckets[b] = keep[k];
            } else {
                m.wait_nodes[prev as usize].next = keep[k];
            }
            m.wait_buckets_tail[b] = keep[k];
        }
    }
    m.ipc_dropped += msg_dropped as u64;
    removed
}

/// Bộ khung Mission "bận": 1 CNode 128 ô, 16 Endpoint, 32 Reply, 16 Notification, 7 TCB, đã dựng
/// sẵn **mọi loại hàng chờ khác victim** + message `NBSend` xếp hàng + một sender chặn.
struct Busy {
    m: MS,
    ep: [SlotRef; MAX_ENDPOINTS],
    rep: [SlotRef; MAX_REPLIES],
    ntfn_obj: [ObjId; MAX_NOTIFICATIONS],
    tcb: [ObjId; 7],
    frame: ObjId,
}

/// Chỉ số TCB trong [`Busy::tcb`].
const T_VICTIM: usize = 0;
const T_CLIENT: usize = 1;
const T_SERVER: usize = 2;
const T_NB: usize = 3;
const T_BLOCKED: usize = 4;
const T_NTFN_WAITER: usize = 5;
const T_REPLY_SERVER: usize = 6;

fn busy() -> Busy {
    let mut m = MS::new();
    let c = m.add_cnode(128);
    let self_cap = m.root_cap(c);
    m.put_cap(c, 0, self_cap).expect("self cap");

    let mut ep = [SlotRef::new(c, 0); MAX_ENDPOINTS];
    for (i, slot) in ep.iter_mut().enumerate() {
        let obj = m.add_kernel_object(ObjType::Endpoint);
        let cap = m.root_cap(obj);
        m.put_cap(c, 10 + i, cap).expect("cap endpoint");
        *slot = SlotRef::new(c, 10 + i);
    }
    let mut rep = [SlotRef::new(c, 0); MAX_REPLIES];
    for (i, slot) in rep.iter_mut().enumerate() {
        let obj = m.add_kernel_object(ObjType::Reply);
        let cap = m.root_cap(obj);
        m.put_cap(c, 40 + i, cap).expect("cap reply");
        *slot = SlotRef::new(c, 40 + i);
    }
    let mut ntfn_obj = [0u32; MAX_NOTIFICATIONS];
    for (i, obj) in ntfn_obj.iter_mut().enumerate() {
        let n = m.add_kernel_object(ObjType::Notification);
        let cap = m.root_cap(n);
        m.put_cap(c, 80 + i, cap).expect("cap notification");
        *obj = n;
    }
    let frame = m.add_kernel_object(ObjType::Frame);

    let mut tcb = [0u32; 7];
    for (i, id) in tcb.iter_mut().enumerate() {
        let t = m.add_kernel_object(ObjType::Tcb);
        let cap = m.root_cap(t);
        m.put_cap(c, 100 + i, cap).expect("cap tcb");
        m.tcb_configure(SlotRef::new(c, 100 + i), Some(SlotRef::new(c, 0)))
            .expect("cspace tcb");
        m.start_tcb(t).expect("tcb Ready");
        *id = t;
    }

    // Hàng chờ **khác victim**: Reply.caller = client; Notification.waiter = ntfn_waiter;
    // 15 message NBSend; 1 sender chặn trên ep[5].
    m.recv(tcb[T_SERVER], ep[1], Some(rep[0]))
        .expect("server Recv reply A");
    m.call_msg(tcb[T_CLIENT], ep[1], message(0x470, 2))
        .expect("client Call");
    m.notification_wait(tcb[T_NTFN_WAITER], ntfn_obj[0])
        .expect("ntfn waiter");
    for slot in [2usize, 3, 4] {
        for _ in 0..5 {
            m.nb_send(tcb[T_NB], ep[slot], message(0x471, 1))
                .expect("NBSend");
        }
    }
    m.send(tcb[T_BLOCKED], ep[5], message(0x472, 1))
        .expect("sender chặn");

    Busy {
        m,
        ep,
        rep,
        ntfn_obj,
        tcb,
        frame,
    }
}

/// Dựng trạng thái chờ của victim; trả `(Machine, victim)`.
fn scenario(kind: usize) -> (MS, ObjId) {
    let b = busy();
    let mut m = b.m;
    let victim = b.tcb[T_VICTIM];
    match kind {
        // 0 — BlockedOnRecv trên ep[0] (waiter Recv thật).
        0 => m.recv(victim, b.ep[0], None).expect("victim BlockedOnRecv"),
        // 1 — BlockedOnSend trên ep[6] (message chặn thật trong hàng).
        1 => m
            .send(victim, b.ep[6], message(0x480, 1))
            .expect("victim BlockedOnSend"),
        // 2 — BlockedOnReply trên rep[1] (Reply.caller = victim).
        2 => {
            m.recv(b.tcb[T_REPLY_SERVER], b.ep[7], Some(b.rep[1]))
                .expect("reply server Recv");
            m.call_msg(victim, b.ep[7], message(0x481, 2))
                .expect("victim BlockedOnReply");
        }
        // 3 — BlockedOnNotification trên ntfn[1].
        3 => m
            .notification_wait(victim, b.ntfn_obj[1])
            .expect("victim BlockedOnNotification"),
        // 4 — BlockedOnAddress.
        4 => m
            .wait_addr_obj(victim, b.frame, 8, 0)
            .expect("victim BlockedOnAddress"),
        // 5 — Ready + 2 message NBSend **của chính victim** đang xếp hàng (KT-342b: giữ lại).
        5 => {
            m.nb_send(victim, b.ep[8], message(0x482, 1))
                .expect("victim NBSend ep8");
            m.nb_send(victim, b.ep[9], message(0x483, 1))
                .expect("victim NBSend ep9");
        }
        // 6 — BlockedOnSend trên ep[6] **và** 2 message NBSend của victim ở ep[9]/ep[10]:
        //     bản cũ gỡ message chặn, **giữ** NBSend (đã trả `Ok` thuộc bên nhận).
        6 => {
            m.nb_send(victim, b.ep[9], message(0x484, 1))
                .expect("victim NBSend ep9");
            m.nb_send(victim, b.ep[10], message(0x485, 1))
                .expect("victim NBSend ep10");
            m.send(victim, b.ep[6], message(0x486, 1))
                .expect("victim BlockedOnSend + NBSend");
        }
        _ => panic!("kind {kind}"),
    }
    (m, victim)
}

/// **Ca 3** — bản `O(1)` **tương đương** bản quét đầy đủ cũ trên 7 trạng thái chờ: cùng số hàng
/// gỡ, cùng `ipc_dropped` (nằm trong ảnh `Debug`), cùng **toàn bộ** bảng + sổ. Đây là phép chứng
/// minh "0 đổi hành vi" ở mức mạnh nhất mà test host đo được.
#[test]
fn kt470_unlink_tuong_duong_ban_cu() {
    // (kind, số hàng phải gỡ) — số này lấy từ **hợp đồng** (`BlockedOn*` giữ đúng 1 hàng;
    // Ready/NBSend giữ 0), không suy từ cài đặt mới.
    for (kind, expect_removed) in [
        (0usize, 1usize),
        (1, 1),
        (2, 1),
        (3, 1),
        (4, 1),
        (5, 0),
        (6, 1),
    ] {
        let (m, victim) = scenario(kind);
        let mut moi = m;
        let mut cu = m;
        let removed_moi = moi.unlink_tcb_queues(victim);
        let removed_cu = unlink_reference(&mut cu, victim);
        assert_eq!(
            removed_moi, removed_cu,
            "kind {kind}: số hàng gỡ lệch bản quét đầy đủ"
        );
        assert_eq!(
            removed_moi, expect_removed,
            "kind {kind}: số hàng gỡ sai hợp đồng"
        );
        assert_eq!(
            std::format!("{:?}", moi),
            std::format!("{:?}", cu),
            "kind {kind}: ảnh trạng thái Machine lệch bản quét đầy đủ"
        );
    }
    // Message NBSend của victim (kind 5) **không** bị rút: cùng bất biến KT-342b.
    let (m, victim) = scenario(5);
    let mut a = m;
    assert_eq!(a.unlink_tcb_queues(victim), 0);
    assert_eq!(
        a.endpoints[8].send.len() + a.endpoints[9].send.len(),
        2,
        "NBSend đã trả Ok phải ở lại hàng người nhận"
    );
}

// =============================================================================================
// Ca 4 — telemetry fastpath cho `test/boot/bench-fs.sh`
// =============================================================================================

const S_SELF: usize = 0;
const S_UNTYPED: usize = 1;
const S_EP: usize = 2;
const S_CTL: usize = 3;
const S_CLIENT: usize = 4;
const S_SERVER: usize = 5;
const S_SC: usize = 7;
const S_REP_A: usize = 8;
const S_REP_B: usize = 9;

/// Rig nhỏ cho fastpath: 1 CNode 16 ô, 1 Endpoint, 2 TCB `Ready`, 2 Reply, 1 SC — cùng khuôn
/// `kt455_tests::rig` (chỉ cần hai đường `Call` + `ReplyRecv` của probe).
struct FastRig {
    m: MS,
    ep: SlotRef,
    client: ObjId,
    server: ObjId,
    rep_a: SlotRef,
    rep_a_obj: ObjId,
    rep_b: SlotRef,
}

fn fast_rig() -> FastRig {
    let mut m = MS::new();
    let u = m.add_untyped(0x8500_0000, 1 << 17);
    let c = m.add_cnode(16);
    let self_cap = m.root_cap(c);
    m.put_cap(c, S_SELF, self_cap).expect("cap CSpace");
    let u_cap = m.root_cap(u);
    m.put_cap(c, S_UNTYPED, u_cap).expect("cap Untyped");
    let mk = |m: &mut MS, ty: ObjType, s: usize| -> ObjId {
        let cap = m
            .retype(SlotRef::new(c, S_UNTYPED), ty, 0, 0)
            .expect("retype");
        let obj = m.cap_obj(cap).expect("cap_obj");
        m.put_cap(c, s, cap).expect("put_cap");
        obj
    };
    let _ = mk(&mut m, ObjType::Endpoint, S_EP);
    let mut tcb = [0u32; 2];
    for (i, s) in [S_CLIENT, S_SERVER].iter().enumerate() {
        tcb[i] = mk(&mut m, ObjType::Tcb, *s);
        m.tcb_configure(SlotRef::new(c, *s), Some(SlotRef::new(c, S_SELF)))
            .expect("cspace");
    }
    let _ = mk(&mut m, ObjType::SchedControl, S_CTL);
    let _ = mk(&mut m, ObjType::SchedContext, S_SC);
    m.sched_control_configure(SlotRef::new(c, S_CTL), SlotRef::new(c, S_SC), 1_000, 10_000)
        .expect("SC budget");
    for s in [S_CLIENT, S_SERVER] {
        m.set_sched_params(SlotRef::new(c, s), Some(SlotRef::new(c, S_SC)))
            .expect("sched params");
    }
    for id in tcb {
        m.start_tcb(id).expect("Ready");
    }
    let rep_a_obj = mk(&mut m, ObjType::Reply, S_REP_A);
    let _rep_b_obj = mk(&mut m, ObjType::Reply, S_REP_B);
    FastRig {
        m,
        ep: SlotRef::new(c, S_EP),
        client: tcb[0],
        server: tcb[1],
        rep_a: SlotRef::new(c, S_REP_A),
        rep_a_obj,
        rep_b: SlotRef::new(c, S_REP_B),
    }
}

/// **Ca 4** — `ipc_fastpath_stats()` **tăng thật** cho cả `Call` và `ReplyRecv`; in dòng
/// `# ipc fastpath: call=… reply_recv=… fallback=…` mà `bench-fs.sh` bắt buộc thấy với
/// `call > 0`. Khoá `FASTPATH_TEST_LOCK` để không đọc/ghi đè bộ đếm `static` với `kt455_tests`.
#[test]
fn kt470_fastpath_probe() {
    let _g = FASTPATH_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut r = fast_rig();
    r.m.recv(r.server, r.ep, Some(r.rep_a))
        .expect("server Recv + Reply cap A");
    let (c0, rr0, f0) = ipc_fastpath_stats();
    r.m.call_msg(r.client, r.ep, message(0x470, 2))
        .expect("Call (fastpath)");
    let (c1, _, _) = ipc_fastpath_stats();
    assert!(c1 > c0, "Call phải tăng FASTPATH_CALL_HITS");
    assert_eq!(
        r.m.reply_caller(r.rep_a_obj).expect("reply A"),
        Some(r.client),
        "Call bind Reply.caller trước khi chờ"
    );
    r.m.reply_recv(r.server, r.rep_a, r.ep, message(0x471, 1), Some(r.rep_b))
        .expect("ReplyRecv (fastpath)");
    let (c2, rr2, f2) = ipc_fastpath_stats();
    let call = c1 - c0;
    let reply_recv = rr2 - rr0;
    let fallback = f2 - f0;
    println!();
    println!(
        "# ipc fastpath: call={} reply_recv={} fallback={}",
        call, reply_recv, fallback
    );
    println!(
        "# ipc fastpath abs: call={} reply_recv={} fallback={}",
        c2, rr2, f2
    );
    assert!(call > 0, "probe: `Call` phải đi đường nhanh");
    assert!(reply_recv > 0, "probe: `ReplyRecv` phải đi đường nhanh");
    assert_eq!(
        r.m.tcb_state(r.server).expect("state"),
        TcbState::BlockedOnRecv {
            ep: r.m.cap_obj_at(r.ep.cnode, r.ep.slot).expect("ep obj"),
            reply: Some(r.m.cap_obj_at(r.rep_b.cnode, r.rep_b.slot).expect("rep B")),
        },
        "ReplyRecv: server chờ Recv trên Endpoint với Reply cap B"
    );
}
