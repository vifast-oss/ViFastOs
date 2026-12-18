// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-845** (`DM-05`) — heartbeat theo từng client + tự nhả writer lease.
//!
//! Các ca host dưới đây chứng minh ngữ nghĩa của `Gateway` mà tầng relay QEMU dựa vào:
//!  * `tick(now)` chỉ so `last_heartbeat` của **đúng** client giữ lease — `Heartbeat` của
//!    client khác không kéo dài lease của người giữ (`lease_timeout_doc_lap_tung_client`).
//!  * `disconnect(client)` thu hồi lease ngay và phát `Event::Lease { holder: None }` cho các
//!    client còn gắn (`disconnect_thu_hoi_lease_ngay`).
//!  * `Actor::Local` được preempt lease của Agent/Remote bất kỳ lúc nào
//!    (`local_preempt_lease_bat_ky_luc_nao`).
//!  * `Heartbeat` của chính người giữ gia hạn lease đúng TTL, không hơn
//!    (`heartbeat_cua_nguoi_giu_gia_han_dung_ttl`).
//!
//! Trên mã nền `d1ff0b0b` (trước KT-845) các ca này **đã xanh** vì `Gateway` là crate thuần
//! host đã có `tick`/`disconnect` đúng; lỗi tích hợp nằm ở relay `desktop_relay_cli.rs` (mọi WS
//! client dùng chung một `ClientId` của guest). Các ca ở đây giữ chỗ chống hồi quy cho phần lõi.

use vifast_gateway_core::{ActorScope, AppBackend, Gateway, Policy, TreeStore};
use vifast_ui_proto::{
    Action, Actor, ClientId, Envelope, Event, RejectReason, Role, SessionOp, Value,
};

const TTL: u64 = 150;

struct OneNode {
    node: u32,
}

impl OneNode {
    fn new() -> Self {
        Self { node: 0 }
    }
}

impl AppBackend for OneNode {
    fn init(&mut self, tree: &mut TreeStore) {
        let root = tree.root();
        self.node = tree
            .add_node(
                root,
                Role::ListItem,
                Some("item.txt"),
                Value::Text(String::from("x")),
                &["open"],
            )
            .expect("node");
    }

    fn handle(
        &mut self,
        _action: &Action,
        _actor: Actor,
        _tree: &mut TreeStore,
    ) -> Result<String, String> {
        Ok(String::from("ok"))
    }
}

fn env(action_id: u64, action: Action) -> Envelope {
    Envelope {
        action_id,
        expected_version: None,
        action,
    }
}

fn attach(g: &mut Gateway<OneNode>, client: ClientId, aid: u64) {
    let out = g.handle_envelope(
        client,
        env(aid, Action::Session(SessionOp::Attach { last_seq: None })),
    );
    assert!(out.iter().any(|d| {
        d.client == client && matches!(d.event, Event::Ack { action_id, .. } if action_id == aid)
    }));
}

fn heartbeat(g: &mut Gateway<OneNode>, client: ClientId, aid: u64) {
    let out = g.handle_envelope(client, env(aid, Action::Session(SessionOp::Heartbeat)));
    assert!(out.iter().any(|d| {
        d.client == client && matches!(d.event, Event::Ack { action_id, .. } if action_id == aid)
    }));
}

fn lease_none_to(ds: &[vifast_gateway_core::Delivery], client: ClientId) -> bool {
    ds.iter()
        .any(|d| d.client == client && matches!(d.event, Event::Lease { holder: None, .. }))
}

#[test]
fn lease_timeout_doc_lap_tung_client() {
    let mut g = Gateway::new(OneNode::new(), "kt845", TTL, Policy::new(120));
    let (a, _) = g.connect(Actor::Agent(1));
    let (b, _) = g.connect(Actor::Agent(2));
    attach(&mut g, a, 1);
    attach(&mut g, b, 1);

    // A giữ lease ở t = 0.
    let out = g.handle_envelope(a, env(2, Action::Session(SessionOp::RequestWrite)));
    assert!(out
        .iter()
        .any(|d| d.client == a
            && matches!(d.event, Event::Lease { holder: Some((c, _)), .. } if c == a)));
    assert_eq!(g.lease_holder().map(|(c, _)| c), Some(a));

    // B gửi Heartbeat đều đặn (mỗi 50 tick) còn A im lặng hoàn toàn.
    let mut next_b_aid = 3;
    for t in (50..=100).step_by(50) {
        let ds = g.tick(t);
        assert!(!lease_none_to(&ds, b), "chưa hết TTL ở t={t}");
        heartbeat(&mut g, b, next_b_aid);
        next_b_aid += 1;
    }
    // t = 149 < TTL 150 kể từ heartbeat cuối của A (t = 0): vẫn giữ.
    let ds = g.tick(149);
    assert!(!lease_none_to(&ds, b));
    assert_eq!(g.lease_holder().map(|(c, _)| c), Some(a));

    // t = 150: hết TTL **từ A** (Heartbeat của B không gia hạn A) ⇒ Lease None tới B.
    let ds = g.tick(150);
    assert!(
        lease_none_to(&ds, b),
        "tick(150) phải phát Lease {{ holder: None }} cho B dù B đã heartbeat"
    );
    assert_eq!(g.lease_holder(), None);

    // B xin lease sau khi A hết ⇒ được cấp.
    let out = g.handle_envelope(b, env(9, Action::Session(SessionOp::RequestWrite)));
    assert!(out
        .iter()
        .any(|d| d.client == b && matches!(d.event, Event::Ack { action_id: 9, .. })));
    assert_eq!(g.lease_holder().map(|(c, _)| c), Some(b));
}

#[test]
fn disconnect_thu_hoi_lease_ngay() {
    let mut g = Gateway::new(OneNode::new(), "kt845", TTL, Policy::new(120));
    let (a, _) = g.connect(Actor::Agent(1));
    let (b, _) = g.connect(Actor::Agent(2));
    attach(&mut g, a, 1);
    attach(&mut g, b, 1);
    g.handle_envelope(a, env(2, Action::Session(SessionOp::RequestWrite)));
    assert_eq!(g.lease_holder().map(|(c, _)| c), Some(a));

    // Không chờ tick nào: ngắt kết nối A ⇒ lease thu hồi ngay + phát Lease None cho B.
    let ds = g.disconnect(a);
    assert!(
        lease_none_to(&ds, b),
        "disconnect(A) phải phát Lease {{ holder: None }} cho B còn gắn"
    );
    assert_eq!(g.lease_holder(), None);

    // B xin được ngay.
    let out = g.handle_envelope(b, env(3, Action::Session(SessionOp::RequestWrite)));
    assert!(out
        .iter()
        .any(|d| d.client == b && matches!(d.event, Event::Ack { action_id: 3, .. })));
    assert_eq!(g.lease_holder().map(|(c, _)| c), Some(b));
}

#[test]
fn local_preempt_lease_bat_ky_luc_nao() {
    let mut pol = Policy::new(120);
    pol.set_scope(Actor::Remote(2), ActorScope::remote_control());
    let mut g = Gateway::new(OneNode::new(), "kt845", TTL, pol);
    let (local, _) = g.connect(Actor::Local);
    let (agent, _) = g.connect(Actor::Agent(1));
    let (remote, _) = g.connect(Actor::Remote(2));
    attach(&mut g, local, 1);
    attach(&mut g, agent, 1);
    attach(&mut g, remote, 1);

    // Agent giữ lease rồi Remote giữ lease (sau khi Agent nhả).
    g.handle_envelope(agent, env(2, Action::Session(SessionOp::RequestWrite)));
    assert_eq!(g.lease_holder().map(|(c, _)| c), Some(agent));
    g.handle_envelope(agent, env(3, Action::Session(SessionOp::ReleaseWrite)));
    assert_eq!(g.lease_holder(), None);
    g.handle_envelope(remote, env(2, Action::Session(SessionOp::RequestWrite)));
    assert_eq!(g.lease_holder().map(|(c, _)| c), Some(remote));

    // Local cướp lease của Remote bất kỳ lúc nào (không cần chờ TTL / release).
    let out = g.handle_envelope(local, env(4, Action::Session(SessionOp::RequestWrite)));
    assert!(out
        .iter()
        .any(|d| d.client == local && matches!(d.event, Event::Ack { action_id: 4, .. })));
    assert_eq!(
        g.lease_holder().map(|(c, a)| (c, a)),
        Some((local, Actor::Local))
    );

    // Ghi sau đó của Remote bị từ chối NoWriteLease.
    let out = g.handle_envelope(
        remote,
        env(
            5,
            Action::Invoke {
                node: 2,
                name: String::from("open"),
                arg: Value::None,
            },
        ),
    );
    assert!(out.iter().any(|d| {
        d.client == remote
            && matches!(
                d.event,
                Event::Rejected {
                    reason: RejectReason::NoWriteLease,
                    ..
                }
            )
    }));
}

#[test]
fn heartbeat_cua_nguoi_giu_gia_han_dung_ttl() {
    let mut g = Gateway::new(OneNode::new(), "kt845", TTL, Policy::new(120));
    let (a, _) = g.connect(Actor::Agent(1));
    let (b, _) = g.connect(Actor::Agent(2));
    attach(&mut g, a, 1);
    attach(&mut g, b, 1);

    g.handle_envelope(a, env(2, Action::Session(SessionOp::RequestWrite)));
    assert_eq!(g.lease_holder().map(|(c, _)| c), Some(a));

    // A heartbeat ở t = 100 ⇒ hạn mới là t = 250.
    let ds = g.tick(100);
    assert!(!lease_none_to(&ds, b));
    heartbeat(&mut g, a, 3);
    let ds = g.tick(249);
    assert!(
        !lease_none_to(&ds, b),
        "chưa hết 150 tick từ heartbeat t=100"
    );
    assert_eq!(g.lease_holder().map(|(c, _)| c), Some(a));
    let ds = g.tick(250);
    assert!(lease_none_to(&ds, b), "tick(250) phải hết hạn đúng TTL");
    assert_eq!(g.lease_holder(), None);
}
