// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-831 / A2** — G4: bỏ miễn trừ lease cho `Actor::Local`, kiểm chứng chuỗi
//! `RequestWrite → ConfirmRequired → Local Confirm → Audit`, và chống self-approve.
//!
//! Các ca này chạy trên `Gateway` thuần host (không QEMU). Trên mã trước A2, ca
//! `local_and_remote_without_lease_cannot_mutate_directly` **ĐỎ** vì `Actor::Local` lọt qua
//! bước kiểm lease ở `gateway.rs`; ca `apply_backend_text_increments_seq_and_delivers_upsert`
//! **ĐỎ** vì chưa có API cập nhật text có `seq`/`Upsert`.

use vifast_gateway_core::{ActorScope, AppBackend, AuditOutcome, Gateway, Policy, TreeStore};
use vifast_ui_proto::{
    Action, Actor, ClientId, Envelope, Event, NodeId, RejectReason, Role, SessionOp, Value,
};

struct ItemBackend {
    hello: NodeId,
    notes: NodeId,
}

impl ItemBackend {
    fn new() -> Self {
        Self { hello: 0, notes: 0 }
    }
}

impl AppBackend for ItemBackend {
    fn init(&mut self, tree: &mut TreeStore) {
        let root = tree.root();
        self.hello = tree
            .add_node(
                root,
                Role::ListItem,
                Some("hello.txt"),
                Value::Text(String::from("hello")),
                &["open", "delete"],
            )
            .expect("node hello");
        self.notes = tree
            .add_node(
                root,
                Role::ListItem,
                Some("notes.txt"),
                Value::Text(String::from("notes")),
                &["open", "delete"],
            )
            .expect("node notes");
    }

    fn handle(
        &mut self,
        action: &Action,
        _actor: Actor,
        tree: &mut TreeStore,
    ) -> Result<String, String> {
        match action {
            Action::Invoke { node, name, .. } => match name.as_str() {
                "open" => {
                    if tree.update_node(*node, |n| n.value = Value::Text(String::from("opened"))) {
                        Ok(String::from("open"))
                    } else {
                        Err(String::from("unknown node"))
                    }
                }
                "delete" => {
                    if tree.remove_subtree(*node) {
                        Ok(String::from("delete"))
                    } else {
                        Err(String::from("unknown node"))
                    }
                }
                _ => Err(String::from("unknown action")),
            },
            Action::SetValue { node, value } => {
                if tree.update_node(*node, |n| n.value = value.clone()) {
                    Ok(String::from("set"))
                } else {
                    Err(String::from("unknown node"))
                }
            }
            _ => Ok(String::from("ok")),
        }
    }
}

fn env(action_id: u64, action: Action) -> Envelope {
    Envelope {
        action_id,
        expected_version: None,
        action,
    }
}

fn attach(g: &mut Gateway<ItemBackend>, client: ClientId) {
    g.handle_envelope(
        client,
        env(1, Action::Session(SessionOp::Attach { last_seq: None })),
    );
}

fn setup() -> (Gateway<ItemBackend>, ClientId, ClientId) {
    let mut g = Gateway::new(ItemBackend::new(), "KT-831", 10, Policy::new(100));
    let (local, _) = g.connect(Actor::Local);
    let (agent, _) = g.connect(Actor::Agent(1));
    attach(&mut g, local);
    attach(&mut g, agent);
    (g, local, agent)
}

#[test]
fn local_and_remote_without_lease_cannot_mutate_directly() {
    let (mut g, local, agent) = setup();
    let item = g.backend().hello;
    let version = g.tree().get(item).expect("hello node").version;

    // Local chưa có lease: SetValue bị chặn (trước A2 lọt qua vì miễn trừ Actor::Local).
    let out = g.handle_envelope(
        local,
        env(
            10,
            Action::SetValue {
                node: item,
                value: Value::Text(String::from("x")),
            },
        ),
    );
    assert!(out.iter().any(|d| {
        d.client == local
            && matches!(
                d.event,
                Event::Rejected {
                    reason: RejectReason::NoWriteLease,
                    ..
                }
            )
    }));
    assert_eq!(g.tree().get(item).expect("hello node").version, version);

    // Agent chưa có lease: Invoke delete cũng bị chặn ở bước lease (trước policy/confirm).
    let out = g.handle_envelope(
        agent,
        env(
            10,
            Action::Invoke {
                node: item,
                name: String::from("delete"),
                arg: Value::None,
            },
        ),
    );
    assert!(out.iter().any(|d| {
        d.client == agent
            && matches!(
                d.event,
                Event::Rejected {
                    reason: RejectReason::NoWriteLease,
                    ..
                }
            )
    }));

    // Audit ghi đủ hai lần no_write_lease (actor Local và Agent).
    let audit = g.policy().audit_log();
    assert!(audit.iter().any(|e| {
        e.actor == Actor::Local && e.outcome == AuditOutcome::Rejected("no_write_lease")
    }));
    assert!(audit.iter().any(|e| {
        e.actor == Actor::Agent(1) && e.outcome == AuditOutcome::Rejected("no_write_lease")
    }));

    // Local RequestWrite → lease cấp; ghi được.
    let out = g.handle_envelope(local, env(11, Action::Session(SessionOp::RequestWrite)));
    assert!(out
        .iter()
        .any(|d| { d.client == local && matches!(d.event, Event::Ack { action_id: 11, .. }) }));
    assert_eq!(g.lease_holder().map(|(_, a)| a), Some(Actor::Local));
    let out = g.handle_envelope(
        local,
        env(
            12,
            Action::Invoke {
                node: item,
                name: String::from("open"),
                arg: Value::None,
            },
        ),
    );
    assert!(out
        .iter()
        .any(|d| { d.client == local && matches!(d.event, Event::Ack { action_id: 12, .. }) }));

    // Agent xin lease khi Local đang giữ ⇒ bị từ chối.
    let out = g.handle_envelope(agent, env(20, Action::Session(SessionOp::RequestWrite)));
    assert!(out.iter().any(|d| {
        d.client == agent
            && matches!(
                d.event,
                Event::Rejected {
                    reason: RejectReason::NoWriteLease,
                    ..
                }
            )
    }));

    // Local nhả lease → Agent xin được và ghi được.
    g.handle_envelope(local, env(13, Action::Session(SessionOp::ReleaseWrite)));
    let out = g.handle_envelope(agent, env(21, Action::Session(SessionOp::RequestWrite)));
    assert!(out
        .iter()
        .any(|d| { d.client == agent && matches!(d.event, Event::Ack { action_id: 21, .. }) }));
    let out = g.handle_envelope(
        agent,
        env(
            22,
            Action::Invoke {
                node: item,
                name: String::from("open"),
                arg: Value::None,
            },
        ),
    );
    assert!(out
        .iter()
        .any(|d| { d.client == agent && matches!(d.event, Event::Ack { action_id: 22, .. }) }));

    // Local preempt lease của Agent (kill switch) → Agent write kế tiếp bị NoWriteLease.
    let out = g.handle_envelope(local, env(14, Action::Session(SessionOp::RequestWrite)));
    assert!(out
        .iter()
        .any(|d| { d.client == local && matches!(d.event, Event::Ack { action_id: 14, .. }) }));
    let out = g.handle_envelope(
        agent,
        env(
            23,
            Action::Invoke {
                node: item,
                name: String::from("open"),
                arg: Value::None,
            },
        ),
    );
    assert!(out.iter().any(|d| {
        d.client == agent
            && matches!(
                d.event,
                Event::Rejected {
                    reason: RejectReason::NoWriteLease,
                    ..
                }
            )
    }));

    // LeaseGranted được audit cho cả Agent và Local (không đếm là Allowed hành động).
    let audit = g.policy().audit_log();
    assert!(audit
        .iter()
        .any(|e| e.actor == Actor::Local && e.outcome == AuditOutcome::LeaseGranted));
    assert!(audit
        .iter()
        .any(|e| e.actor == Actor::Agent(1) && e.outcome == AuditOutcome::LeaseGranted));
}

#[test]
fn agent_cannot_self_approve_confirm() {
    let (mut g, local, agent) = setup();
    let (remote, _) = g.connect(Actor::Remote(2));
    attach(&mut g, remote);
    let hello = g.backend().hello;

    g.handle_envelope(agent, env(20, Action::Session(SessionOp::RequestWrite)));
    let out = g.handle_envelope(
        agent,
        env(
            21,
            Action::Invoke {
                node: hello,
                name: String::from("delete"),
                arg: Value::None,
            },
        ),
    );
    let ticket = out
        .iter()
        .find_map(|d| match &d.event {
            Event::Rejected {
                reason: RejectReason::NeedsConfirmation { ticket },
                ..
            } => Some(*ticket),
            _ => None,
        })
        .expect("delete của Agent phải cần Confirm");

    // Agent tự duyệt ⇒ bị từ chối, phiếu vẫn còn.
    let out = g.handle_envelope(
        agent,
        env(
            22,
            Action::Session(SessionOp::Confirm {
                ticket,
                approve: true,
            }),
        ),
    );
    assert!(out.iter().any(|d| {
        d.client == agent
            && matches!(
                d.event,
                Event::Rejected {
                    reason: RejectReason::Forbidden,
                    ..
                }
            )
    }));
    // Remote cũng không được duyệt.
    let out = g.handle_envelope(
        remote,
        env(
            23,
            Action::Session(SessionOp::Confirm {
                ticket,
                approve: true,
            }),
        ),
    );
    assert!(out.iter().any(|d| {
        d.client == remote
            && matches!(
                d.event,
                Event::Rejected {
                    reason: RejectReason::Forbidden,
                    ..
                }
            )
    }));

    assert!(g.tree().get(hello).is_some(), "tệp chưa bị xoá");
    let audit = g.policy().audit_log();
    assert_eq!(
        audit
            .iter()
            .filter(|e| e.outcome == AuditOutcome::Rejected("confirm_non_local"))
            .count(),
        2,
        "audit phải ghi cả hai nỗ lực tự duyệt"
    );

    // Phiếu vẫn còn nguyên: Local duyệt được (và action chạy).
    let out = g.handle_envelope(
        local,
        env(
            24,
            Action::Session(SessionOp::Confirm {
                ticket,
                approve: true,
            }),
        ),
    );
    assert!(out
        .iter()
        .any(|d| { d.client == local && matches!(d.event, Event::Ack { action_id: 24, .. }) }));
    assert!(g.tree().get(hello).is_none(), "Local duyệt ⇒ tệp bị xoá");
}

#[test]
fn agent_propose_local_approve_audits_chain() {
    let (mut g, local, agent) = setup();
    let hello = g.backend().hello;
    let notes = g.backend().notes;

    // Agent xin lease + đề xuất xoá hello.txt.
    g.handle_envelope(agent, env(20, Action::Session(SessionOp::RequestWrite)));
    let out = g.handle_envelope(
        agent,
        env(
            21,
            Action::Invoke {
                node: hello,
                name: String::from("delete"),
                arg: Value::None,
            },
        ),
    );
    let t1 = out
        .iter()
        .find_map(|d| match &d.event {
            Event::Rejected {
                reason: RejectReason::NeedsConfirmation { ticket },
                ..
            } => Some(*ticket),
            _ => None,
        })
        .expect("ticket delete hello");

    // Local duyệt trong khi Agent vẫn giữ lease — Confirm là Session (không phải write).
    assert!(!Action::Session(SessionOp::Confirm {
        ticket: t1,
        approve: true
    })
    .is_write());
    let out = g.handle_envelope(
        local,
        env(
            22,
            Action::Session(SessionOp::Confirm {
                ticket: t1,
                approve: true,
            }),
        ),
    );
    assert!(out
        .iter()
        .any(|d| { d.client == local && matches!(d.event, Event::Ack { action_id: 22, .. }) }));
    assert!(g.tree().get(hello).is_none(), "Local duyệt ⇒ hello bị xoá");
    assert_eq!(
        g.lease_holder().map(|(_, a)| a),
        Some(Actor::Agent(1)),
        "Confirm không cướp lease của Agent"
    );

    // Replay phiếu đã dùng ⇒ bị từ chối, action không chạy lần hai.
    let out = g.handle_envelope(
        local,
        env(
            23,
            Action::Session(SessionOp::Confirm {
                ticket: t1,
                approve: true,
            }),
        ),
    );
    assert!(out.iter().any(|d| {
        d.client == local
            && matches!(
                d.event,
                Event::Rejected {
                    reason: RejectReason::App(_),
                    ..
                }
            )
    }));

    // Nhánh từ chối: Agent đề xuất xoá notes.txt, Local từ chối.
    let out = g.handle_envelope(
        agent,
        env(
            24,
            Action::Invoke {
                node: notes,
                name: String::from("delete"),
                arg: Value::None,
            },
        ),
    );
    let t2 = out
        .iter()
        .find_map(|d| match &d.event {
            Event::Rejected {
                reason: RejectReason::NeedsConfirmation { ticket },
                ..
            } => Some(*ticket),
            _ => None,
        })
        .expect("ticket delete notes");
    let out = g.handle_envelope(
        local,
        env(
            25,
            Action::Session(SessionOp::Confirm {
                ticket: t2,
                approve: false,
            }),
        ),
    );
    assert!(out
        .iter()
        .any(|d| { d.client == local && matches!(d.event, Event::Ack { action_id: 25, .. }) }));
    assert!(g.tree().get(notes).is_some(), "Local từ chối ⇒ notes còn");

    // Chuỗi audit: RequestWrite(Agent) → PendingConfirm(t1) → Confirmed(t1) → ConfirmDenied(t2).
    let audit = g.policy().audit_log();
    let i_req = audit
        .iter()
        .position(|e| {
            e.actor == Actor::Agent(1)
                && e.summary == "request_write"
                && e.outcome == AuditOutcome::LeaseGranted
        })
        .expect("audit RequestWrite");
    let i_pending = audit
        .iter()
        .position(|e| e.actor == Actor::Agent(1) && e.outcome == AuditOutcome::PendingConfirm(t1))
        .expect("audit PendingConfirm(t1)");
    let i_confirmed = audit
        .iter()
        .position(|e| e.outcome == AuditOutcome::Confirmed(t1))
        .expect("audit Confirmed(t1)");
    let i_denied = audit
        .iter()
        .position(|e| e.outcome == AuditOutcome::ConfirmDenied(t2))
        .expect("audit ConfirmDenied(t2)");
    assert!(i_req < i_pending, "RequestWrite phải trước PendingConfirm");
    assert!(
        i_pending < i_confirmed,
        "PendingConfirm phải trước Confirmed"
    );
    assert!(i_confirmed < i_denied, "lần duyệt trước lần từ chối");
}

#[test]
fn apply_backend_text_increments_seq_and_delivers_upsert() {
    let (mut g, local, agent) = setup();
    let item = g.backend().hello;
    let seq0 = g.seq();

    // Lần 1: text đổi ⇒ seq +1 + Upsert (incremental) cho cả hai client đã attach.
    let out = g.apply_backend_text(item, "hello\n");
    assert_eq!(g.seq(), seq0 + 1);
    assert!(out.iter().any(|d| {
        d.client == local
            && matches!(&d.event, Event::Upsert { seq, node }
                if *seq == seq0 + 1
                    && matches!(&node.value, Value::Text(s) if s == "hello\n"))
    }));
    assert!(out.iter().any(|d| {
        d.client == agent
            && matches!(&d.event, Event::Upsert { seq, node }
                if *seq == seq0 + 1
                    && matches!(&node.value, Value::Text(s) if s == "hello\n"))
    }));

    // Lần 2: cùng text ⇒ no-op (không tăng seq, không phát gì).
    let out = g.apply_backend_text(item, "hello\n");
    assert!(out.is_empty());
    assert_eq!(g.seq(), seq0 + 1);

    // Text mới ⇒ Upsert mới với seq +1.
    let out = g.apply_backend_text(item, "hello\nworld\n");
    assert_eq!(g.seq(), seq0 + 2);
    assert!(out
        .iter()
        .any(|d| matches!(&d.event, Event::Upsert { seq, .. } if *seq == seq0 + 2)));
    assert!(matches!(
        &g.tree().get(item).expect("hello node").value,
        Value::Text(s) if s == "hello\nworld\n"
    ));
}

#[test]
fn attach_last_seq_replays_backend_text_delta() {
    let (mut g, _local, agent) = setup();
    let item = g.backend().hello;
    g.apply_backend_text(item, "t1\n");
    let s = g.seq();
    g.apply_backend_text(item, "t2\n");

    // Re-Attach với last_seq trong cửa sổ log: phải nhận delta `Upsert` dựng lại từ cây hiện tại
    // (nhật ký chỉ giữ `TextNode`, không giữ bản sao Node text), không phải Snapshot.
    let out = g.handle_envelope(
        agent,
        env(1, Action::Session(SessionOp::Attach { last_seq: Some(s) })),
    );
    assert!(!out
        .iter()
        .any(|d| d.client == agent && matches!(d.event, Event::Snapshot { .. })));
    assert!(out.iter().any(|d| {
        d.client == agent
            && matches!(&d.event, Event::Upsert { seq, node }
                if *seq == s + 1
                    && matches!(&node.value, Value::Text(text) if text == "t2\n"))
    }));
}

/// **KT-846a** — `Remote(id)`/`Agent(id)` không bị gộp làm một: mỗi kết nối transport có actor
/// đúng trong `Hello`/`Lease`/audit; `Remote(1)` read-only bị `Forbidden`; `Agent(2)` và
/// `Remote(3)` (được cấp `remote_control`) tranh lease theo actor riêng; `Local` vẫn cướp lease
/// bất cứ lúc nào và sau đó cả hai actor mạng đều mất quyền ghi.
#[test]
fn remote_va_agent_tach_actor_va_local_preempt_lease() {
    let mut pol = Policy::new(100);
    pol.set_scope(Actor::Remote(3), ActorScope::remote_control());
    let mut g = Gateway::new(ItemBackend::new(), "KT-846a", 10, pol);
    let (local, hello_local) = g.connect(Actor::Local);
    let (agent, hello_agent) = g.connect(Actor::Agent(2));
    let (remote, hello_remote) = g.connect(Actor::Remote(3));
    let (readonly, hello_ro) = g.connect(Actor::Remote(1));
    assert_eq!(
        hello_local.event,
        Event::Hello {
            client: local,
            actor: Actor::Local
        }
    );
    assert_eq!(
        hello_agent.event,
        Event::Hello {
            client: agent,
            actor: Actor::Agent(2)
        }
    );
    assert_eq!(
        hello_remote.event,
        Event::Hello {
            client: remote,
            actor: Actor::Remote(3)
        }
    );
    assert_eq!(
        hello_ro.event,
        Event::Hello {
            client: readonly,
            actor: Actor::Remote(1)
        }
    );
    for c in [local, agent, remote, readonly] {
        let out = g.handle_envelope(
            c,
            env(1, Action::Session(SessionOp::Attach { last_seq: None })),
        );
        assert!(out
            .iter()
            .any(|d| d.client == c && matches!(d.event, Event::Ack { action_id: 1, .. })));
    }
    let item = g.backend().hello;

    // Remote(1) mặc định read-only: xin lease bị Forbidden; không ai giữ lease.
    let out = g.handle_envelope(readonly, env(10, Action::Session(SessionOp::RequestWrite)));
    assert!(out.iter().any(|d| {
        d.client == readonly
            && matches!(
                d.event,
                Event::Rejected {
                    reason: RejectReason::Forbidden,
                    ..
                }
            )
    }));
    assert_eq!(g.lease_holder(), None);

    // Agent(2) xin lease: Ack + Lease đúng actor Agent(2), audit ghi Agent(2).
    let out = g.handle_envelope(agent, env(20, Action::Session(SessionOp::RequestWrite)));
    assert!(out
        .iter()
        .any(|d| d.client == agent && matches!(d.event, Event::Ack { action_id: 20, .. })));
    assert_eq!(g.lease_holder(), Some((agent, Actor::Agent(2))));
    let lease = out
        .iter()
        .find_map(|d| match &d.event {
            Event::Lease { holder, .. } => Some(*holder),
            _ => None,
        })
        .expect("Lease event khi Agent(2) xin quyền ghi");
    assert_eq!(lease, Some((agent, Actor::Agent(2))));
    assert!(g.policy().audit_log().iter().any(|e| {
        e.client == agent && e.actor == Actor::Agent(2) && e.outcome == AuditOutcome::LeaseGranted
    }));

    // Remote(3) (control scope) xin lease khi Agent(2) giữ ⇒ NoWriteLease; audit actor Remote(3).
    let out = g.handle_envelope(remote, env(30, Action::Session(SessionOp::RequestWrite)));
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
    assert_eq!(g.lease_holder(), Some((agent, Actor::Agent(2))));
    assert!(g.policy().audit_log().iter().any(|e| {
        e.client == remote
            && e.actor == Actor::Remote(3)
            && e.outcome == AuditOutcome::Rejected("lease_busy")
    }));

    // Agent(2) nhả ⇒ Lease holder None; Remote(3) xin ⇒ Lease đúng Remote(3), không gộp Agent.
    let out = g.handle_envelope(agent, env(21, Action::Session(SessionOp::ReleaseWrite)));
    assert!(out
        .iter()
        .any(|d| matches!(&d.event, Event::Lease { holder: None, .. })));
    let out = g.handle_envelope(remote, env(31, Action::Session(SessionOp::RequestWrite)));
    assert!(out
        .iter()
        .any(|d| d.client == remote && matches!(d.event, Event::Ack { action_id: 31, .. })));
    assert_eq!(g.lease_holder(), Some((remote, Actor::Remote(3))));
    let lease = out
        .iter()
        .find_map(|d| match &d.event {
            Event::Lease { holder, .. } => Some(*holder),
            _ => None,
        })
        .expect("Lease event khi Remote(3) xin quyền ghi");
    assert_eq!(lease, Some((remote, Actor::Remote(3))));

    // Local preempt lease của Remote(3) bất cứ lúc nào ⇒ Lease Local; cả hai actor mạng mất ghi.
    let out = g.handle_envelope(local, env(40, Action::Session(SessionOp::RequestWrite)));
    assert!(out
        .iter()
        .any(|d| d.client == local && matches!(d.event, Event::Ack { action_id: 40, .. })));
    assert_eq!(g.lease_holder(), Some((local, Actor::Local)));
    let lease = out
        .iter()
        .find_map(|d| match &d.event {
            Event::Lease { holder, .. } => Some(*holder),
            _ => None,
        })
        .expect("Lease event khi Local preempt");
    assert_eq!(lease, Some((local, Actor::Local)));
    for (client, aid) in [(remote, 32u64), (agent, 22u64)] {
        let out = g.handle_envelope(
            client,
            env(
                aid,
                Action::Invoke {
                    node: item,
                    name: String::from("open"),
                    arg: Value::None,
                },
            ),
        );
        assert!(
            out.iter().any(|d| {
                d.client == client
                    && matches!(
                        d.event,
                        Event::Rejected {
                            reason: RejectReason::NoWriteLease,
                            ..
                        }
                    )
            }),
            "client {client} phải NoWriteLease sau Local preempt"
        );
    }

    // Audit có LeaseGranted cho đủ ba loại actor, không gộp actor nào.
    let audit = g.policy().audit_log();
    for actor in [Actor::Local, Actor::Agent(2), Actor::Remote(3)] {
        assert!(
            audit
                .iter()
                .any(|e| e.actor == actor && e.outcome == AuditOutcome::LeaseGranted),
            "thiếu LeaseGranted cho {actor:?}"
        );
    }
    assert!(audit.iter().any(|e| {
        e.client == local && e.actor == Actor::Local && e.outcome == AuditOutcome::LeaseGranted
    }));
}
