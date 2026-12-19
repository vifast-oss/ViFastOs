// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-841b** (`DM-04`) — host test đỏ-trước cho action mới `Resize { cols, rows }` ở tầng
//! `Gateway`: chỉ client **đang giữ writer lease** (hoặc `Local` sau khi giành lease) mới
//! được resize; client không lease bị từ chối `NoWriteLease` và **không** gọi backend/không
//! đổi cây; biên sai do backend (authority `termsrv`) từ chối `App("InvalidArgument")`;
//! `expected_version` lạc quan; resize lặp 200 lần không phình `dedupe` và không đổi `seq`.
//!
//! Trên mã trước KT-841b tệp này **không biên dịch** (`Action::Resize` chưa có) — vế
//! đỏ-trước theo D2-05. Backend ở đây mô phỏng `DesktopBackend` của guest (validate biên
//! rồi xếp yêu cầu chờ `termsrv`); biên `[TK]` 256×128 chép đúng hằng của `vifast-termsrv`
//! (lib không phụ thuộc crate user).

use vifast_gateway_core::{ActorScope, AppBackend, AuditOutcome, Gateway, Policy, TreeStore};
use vifast_ui_proto::{
    Action, Actor, ClientId, Envelope, Event, NodeId, RejectReason, Role, SessionOp, Value,
};

const MAX_COLS: u32 = 256;
const MAX_ROWS: u32 = 128;

struct TermBackend {
    terminal: NodeId,
    calls: Vec<(u32, u32)>,
}

impl TermBackend {
    fn new() -> Self {
        Self {
            terminal: 0,
            calls: Vec::new(),
        }
    }
}

impl AppBackend for TermBackend {
    fn init(&mut self, tree: &mut TreeStore) {
        let root = tree.root();
        let win = tree
            .add_node(root, Role::Window, Some("Terminal"), Value::None, &[])
            .expect("window Terminal");
        let term = tree
            .add_node(
                win,
                Role::Terminal,
                Some("Terminal"),
                Value::Text(String::from("shell>")),
                &["set_value"],
            )
            .expect("node Terminal");
        let _ = tree.add_node(
            term,
            Role::Label,
            Some("size"),
            Value::Text(String::from("80x24")),
            &[],
        );
        self.terminal = term;
    }

    fn handle(
        &mut self,
        action: &Action,
        _actor: Actor,
        _tree: &mut TreeStore,
    ) -> Result<String, String> {
        match action {
            Action::Resize { cols, rows } => {
                if !(1..=MAX_COLS).contains(cols) || !(1..=MAX_ROWS).contains(rows) {
                    return Err(String::from("InvalidArgument"));
                }
                self.calls.push((*cols, *rows));
                // 0 cấp phát trên đường thành công (heap bump 64 KiB của ảnh desktop).
                Ok(String::new())
            }
            _ => Err(String::from("unknown action")),
        }
    }
}

struct EmptyBackend;

impl AppBackend for EmptyBackend {
    fn init(&mut self, _tree: &mut TreeStore) {}
    fn handle(
        &mut self,
        _action: &Action,
        _actor: Actor,
        _tree: &mut TreeStore,
    ) -> Result<String, String> {
        Ok(String::new())
    }
}

fn env(action_id: u64, action: Action) -> Envelope {
    Envelope {
        action_id,
        expected_version: None,
        action,
    }
}

fn resize(action_id: u64, cols: u32, rows: u32) -> Envelope {
    env(action_id, Action::Resize { cols, rows })
}

fn attach(g: &mut Gateway<TermBackend>, client: ClientId) {
    g.handle_envelope(
        client,
        env(1, Action::Session(SessionOp::Attach { last_seq: None })),
    );
}

fn request_write(g: &mut Gateway<TermBackend>, client: ClientId, action_id: u64) -> Vec<Event> {
    g.handle_envelope(
        client,
        env(action_id, Action::Session(SessionOp::RequestWrite)),
    )
    .into_iter()
    .map(|d| d.event)
    .collect()
}

fn setup() -> (Gateway<TermBackend>, ClientId, ClientId, ClientId) {
    let mut g = Gateway::new(TermBackend::new(), "KT-841b", 10, Policy::new(100));
    let (local, _) = g.connect(Actor::Local);
    let (agent, _) = g.connect(Actor::Agent(1));
    let (remote, _) = g.connect(Actor::Remote(2));
    attach(&mut g, local);
    attach(&mut g, agent);
    attach(&mut g, remote);
    (g, local, agent, remote)
}

fn last_audit_outcome(g: &Gateway<TermBackend>) -> Option<AuditOutcome> {
    g.policy().audit_log().last().map(|e| e.outcome.clone())
}

fn ack_of(events: &[Event], want: u64) -> Option<u64> {
    events.iter().find_map(|e| match e {
        Event::Ack { action_id, seq } if *action_id == want => Some(*seq),
        _ => None,
    })
}

fn rejected_of(events: &[Event], want: u64) -> Option<&RejectReason> {
    events.iter().find_map(|e| match e {
        Event::Rejected { action_id, reason } if *action_id == want => Some(reason),
        _ => None,
    })
}

/// Ca 1 — Agent chưa lease: `Resize` bị `NoWriteLease`, backend không được gọi, cây không đổi,
/// audit ghi `no_write_lease`; sau `RequestWrite` (giữ lease) thì `Resize` → Ack + backend gọi.
#[test]
fn agent_resize_can_lease_va_khong_lease_bi_tu_choi() {
    let (mut g, _local, agent, _remote) = setup();
    let terminal = g.backend().terminal;
    let version = g.tree().get(terminal).expect("terminal").version;

    let out: Vec<Event> = g
        .handle_envelope(agent, resize(10, 120, 40))
        .into_iter()
        .map(|d| d.event)
        .collect();
    assert_eq!(out.len(), 1);
    assert_eq!(
        out[0],
        Event::Rejected {
            action_id: 10,
            reason: RejectReason::NoWriteLease,
        }
    );
    assert!(
        g.backend().calls.is_empty(),
        "khong lease ⇒ khong goi backend"
    );
    assert_eq!(g.tree().get(terminal).expect("terminal").version, version);
    assert_eq!(
        last_audit_outcome(&g),
        Some(AuditOutcome::Rejected("no_write_lease"))
    );

    // Agent xin lease ⇒ Lease(Agent) + Ack; Local vẫn không tự cướp.
    let evs = request_write(&mut g, agent, 11);
    assert!(evs.iter().any(|e| matches!(
        e,
        Event::Lease {
            holder: Some((c, Actor::Agent(1))),
            ..
        } if *c == agent
    )));
    assert_eq!(g.lease_holder(), Some((agent, Actor::Agent(1))));

    let audit_before = g.policy().audit_log().len();
    let out: Vec<Event> = g
        .handle_envelope(agent, resize(12, 120, 40))
        .into_iter()
        .map(|d| d.event)
        .collect();
    assert_eq!(ack_of(&out, 12), Some(g.seq()));
    assert_eq!(g.backend().calls, vec![(120, 40)]);
    // **`KT-866`** (`AUD-01/03`) — Resize chấp nhận **phải** có entry audit `Allowed`
    // (actor/action/node/summary biên). Trước KT-866 đường này không audit ⇒ đỏ.
    assert_eq!(g.policy().audit_log().len(), audit_before + 1);
    let last = g.policy().audit_log().last().expect("audit resize");
    assert_eq!(last.actor, Actor::Agent(1));
    assert_eq!(last.action_id, 12);
    assert_eq!(last.outcome, AuditOutcome::Allowed);
    assert_eq!(last.summary, "resize(120, 40)");
}

/// Ca 2 — Local cũng phải có lease (đúng A2) nhưng `RequestWrite` của Local preempt được
/// lease của Agent; resize của client vừa mất lease bị từ chối.
#[test]
fn local_preempt_lease_va_agent_mat_lease() {
    let (mut g, local, agent, _remote) = setup();
    assert!(request_write(&mut g, agent, 20)
        .iter()
        .any(|e| matches!(e, Event::Lease { .. })));

    // Local chưa lease ⇒ NoWriteLease (không miễn trừ Local).
    let out: Vec<Event> = g
        .handle_envelope(local, resize(21, 80, 24))
        .into_iter()
        .map(|d| d.event)
        .collect();
    assert_eq!(rejected_of(&out, 21), Some(&RejectReason::NoWriteLease));
    assert!(g.backend().calls.is_empty());

    // Local RequestWrite ⇒ cướp lease từ Agent.
    let evs = request_write(&mut g, local, 22);
    assert!(
        evs.iter().any(|e| matches!(
            e,
            Event::Lease {
                holder: Some((c, Actor::Local)),
                ..
            } if *c == local
        )) || g.lease_holder() == Some((local, Actor::Local))
    );
    assert_eq!(g.lease_holder(), Some((local, Actor::Local)));

    let out: Vec<Event> = g
        .handle_envelope(local, resize(23, 100, 30))
        .into_iter()
        .map(|d| d.event)
        .collect();
    assert_eq!(ack_of(&out, 23), Some(g.seq()));
    assert_eq!(g.backend().calls, vec![(100, 30)]);

    // Agent (mất lease) resize ⇒ NoWriteLease.
    let out: Vec<Event> = g
        .handle_envelope(agent, resize(24, 120, 40))
        .into_iter()
        .map(|d| d.event)
        .collect();
    assert_eq!(rejected_of(&out, 24), Some(&RejectReason::NoWriteLease));
    assert_eq!(g.backend().calls, vec![(100, 30)]);
}

/// Ca 3 — `Remote` readonly: `RequestWrite` Forbidden, `Resize` NoWriteLease; `Remote` có
/// scope điều khiển: xin được lease ⇒ resize Ack.
#[test]
fn remote_readonly_va_remote_control() {
    let (mut g, _local, _agent, remote_ro) = setup();
    let evs = request_write(&mut g, remote_ro, 30);
    assert!(evs.iter().any(|e| matches!(
        e,
        Event::Rejected {
            reason: RejectReason::Forbidden,
            ..
        }
    )));
    let out: Vec<Event> = g
        .handle_envelope(remote_ro, resize(31, 120, 40))
        .into_iter()
        .map(|d| d.event)
        .collect();
    assert_eq!(rejected_of(&out, 31), Some(&RejectReason::NoWriteLease));
    assert!(g.backend().calls.is_empty());

    // Remote có quyền điều khiển.
    g.policy_mut()
        .set_scope(Actor::Remote(3), ActorScope::remote_control());
    let (remote_ctl, _) = g.connect(Actor::Remote(3));
    attach(&mut g, remote_ctl);
    let evs = request_write(&mut g, remote_ctl, 32);
    assert!(evs.iter().any(|e| matches!(
        e,
        Event::Lease {
            holder: Some((c, Actor::Remote(3))),
            ..
        } if *c == remote_ctl
    )));
    let out: Vec<Event> = g
        .handle_envelope(remote_ctl, resize(33, 132, 43))
        .into_iter()
        .map(|d| d.event)
        .collect();
    assert_eq!(ack_of(&out, 33), Some(g.seq()));
    assert_eq!(g.backend().calls, vec![(132, 43)]);
}

/// Ca 4 — biên sai do authority (`termsrv`/backend mô phỏng) ⇒ `Rejected(App("InvalidArgument"))`,
/// không đổi state; biên hợp lệ (`1×1`, `256×128`) được nhận; `expected_version` lạc quan.
#[test]
fn bien_sai_va_expected_version() {
    let (mut g, _local, agent, _remote) = setup();
    request_write(&mut g, agent, 40);
    let terminal = g.backend().terminal;
    let version = g.tree().get(terminal).expect("terminal").version;

    for (cols, rows) in [
        (0u32, 24u32),
        (24, 0),
        (MAX_COLS + 1, 24),
        (80, MAX_ROWS + 1),
        (0, 0),
    ] {
        let action_id = 41 + (cols as u64) * 1000 + rows as u64;
        let out: Vec<Event> = g
            .handle_envelope(agent, resize(action_id, cols, rows))
            .into_iter()
            .map(|d| d.event)
            .collect();
        assert_eq!(
            rejected_of(&out, action_id),
            Some(&RejectReason::App(String::from("InvalidArgument"))),
            "resize({cols},{rows}) phai bi tu choi"
        );
        assert!(!out.iter().any(|e| matches!(e, Event::Ack { .. })));
    }
    assert!(
        g.backend().calls.is_empty(),
        "bien sai khong chạm backend/termsrv"
    );
    assert_eq!(g.tree().get(terminal).expect("terminal").version, version);
    assert_eq!(
        last_audit_outcome(&g),
        Some(AuditOutcome::Rejected("app_err"))
    );

    // expected_version lạc quan.
    let stale = Envelope {
        action_id: 60,
        expected_version: Some(version + 1),
        action: Action::Resize { cols: 80, rows: 24 },
    };
    let out: Vec<Event> = g
        .handle_envelope(agent, stale)
        .into_iter()
        .map(|d| d.event)
        .collect();
    assert_eq!(
        rejected_of(&out, 60),
        Some(&RejectReason::VersionMismatch { current: version })
    );
    assert!(g.backend().calls.is_empty());

    for (action_id, cols, rows) in [(61u64, 1u32, 1u32), (62, MAX_COLS, MAX_ROWS), (63, 80, 24)] {
        let good = Envelope {
            action_id,
            expected_version: Some(version),
            action: Action::Resize { cols, rows },
        };
        let out: Vec<Event> = g
            .handle_envelope(agent, good)
            .into_iter()
            .map(|d| d.event)
            .collect();
        assert_eq!(ack_of(&out, action_id), Some(g.seq()));
    }
    assert_eq!(
        g.backend().calls,
        vec![(1, 1), (MAX_COLS, MAX_ROWS), (80, 24)]
    );
}

/// Ca 5 — cây thiếu `Role::Terminal` ⇒ `UnknownNode`; chưa attach ⇒ `NotAttached`.
#[test]
fn thieu_terminal_va_chua_attach() {
    let mut g: Gateway<EmptyBackend> = Gateway::new(EmptyBackend, "KT-841b", 10, Policy::new(100));
    let (local, _) = g.connect(Actor::Local);
    // Chưa attach ⇒ NotAttached.
    let out = g.handle_envelope(local, resize(70, 80, 24));
    assert_eq!(out.len(), 1);
    assert_eq!(
        out[0].event,
        Event::Rejected {
            action_id: 70,
            reason: RejectReason::NotAttached
        }
    );
    g.handle_envelope(
        local,
        env(71, Action::Session(SessionOp::Attach { last_seq: None })),
    );
    g.handle_envelope(local, env(72, Action::Session(SessionOp::RequestWrite)));
    assert_eq!(g.lease_holder().map(|(_, a)| a), Some(Actor::Local));
    let out = g.handle_envelope(local, resize(73, 80, 24));
    assert_eq!(out.len(), 1);
    assert_eq!(
        out[0].event,
        Event::Rejected {
            action_id: 73,
            reason: RejectReason::UnknownNode
        }
    );
}

/// Ca 6 — 200 lần resize (Local) liên tiếp: mỗi lần Ack, backend gọi đủ, `seq` không đổi,
/// `dedupe` không phình; **`KT-866`**: mỗi lần chấp nhận có đúng 1 audit `Allowed` (guest có
/// sink bền thì entry đi sink và không giữ RAM — xem `record_audit_stream`); gửi lại cùng
/// `action_id` trả cùng Ack (cache một ô) mà không gọi backend/không audit thêm.
#[test]
fn resize_200_lan_on_dinh_heap_va_idempotent_mot_o() {
    let (mut g, local, _agent, _remote) = setup();
    request_write(&mut g, local, 80);
    let seq0 = g.seq();
    let dedupe0 = g.dedupe_len();
    let audit0 = g.policy().audit_log().len();
    let terminal = g.backend().terminal;
    let version0 = g.tree().get(terminal).expect("terminal").version;

    for i in 0..200u32 {
        let cols = 1 + (i % MAX_COLS);
        let rows = 1 + (i % MAX_ROWS);
        let out: Vec<Event> = g
            .handle_envelope(local, resize(1000 + u64::from(i), cols, rows))
            .into_iter()
            .map(|d| d.event)
            .collect();
        assert_eq!(ack_of(&out, 1000 + u64::from(i)), Some(seq0));
    }
    assert_eq!(g.backend().calls.len(), 200);
    assert_eq!(g.seq(), seq0, "resize khong sinh su kien log/seq");
    assert_eq!(g.dedupe_len(), dedupe0, "resize khong dua vao dedupe");
    assert_eq!(
        g.policy().audit_log().len(),
        audit0 + 200,
        "mỗi Resize chấp nhận phải có đúng 1 audit entry (KT-866)"
    );
    assert!(g
        .policy()
        .audit_log()
        .iter()
        .rev()
        .take(200)
        .all(|e| e.outcome == AuditOutcome::Allowed));
    assert_eq!(g.tree().get(terminal).expect("terminal").version, version0);

    // Gửi lại cùng action_id ⇒ cùng Ack, backend không gọi thêm (cache một ô).
    let calls = g.backend().calls.len();
    let again: Vec<Event> = g
        .handle_envelope(
            local,
            resize(1000 + 199, 200 % MAX_COLS + 1, 200 % MAX_ROWS + 1),
        )
        .into_iter()
        .map(|d| d.event)
        .collect();
    assert_eq!(ack_of(&again, 1000 + 199), Some(seq0));
    assert_eq!(
        g.backend().calls.len(),
        calls,
        "retry cung action_id khong goi backend"
    );
    assert_eq!(
        g.policy().audit_log().len(),
        audit0 + 200,
        "retry cùng action_id không audit thêm"
    );

    // action_id mới ⇒ gọi backend bình thường.
    let out: Vec<Event> = g
        .handle_envelope(local, resize(5000, 80, 24))
        .into_iter()
        .map(|d| d.event)
        .collect();
    assert_eq!(ack_of(&out, 5000), Some(seq0));
    assert_eq!(g.backend().calls.len(), calls + 1);
    assert_eq!(g.backend().calls.last(), Some(&(80, 24)));
    assert_eq!(g.policy().audit_log().len(), audit0 + 201);
}

/// Ca 7 — API đường nóng `Gateway::handle_resize` (guest dùng để tránh `Vec<Delivery>`):
/// trả `Some(Ack)` khi hợp lệ, `Some(Rejected)` khi thiếu lease, `None` cho client lạ.
#[test]
fn handle_resize_duong_nong_tra_event() {
    let (mut g, local, agent, _remote) = setup();
    // Client lạ ⇒ None.
    assert_eq!(g.handle_resize(9999, 1, None, 80, 24), None);
    // Agent chưa lease ⇒ Rejected NoWriteLease.
    assert_eq!(
        g.handle_resize(agent, 2, None, 120, 40),
        Some(Event::Rejected {
            action_id: 2,
            reason: RejectReason::NoWriteLease
        })
    );
    request_write(&mut g, agent, 3);
    let seq = g.seq();
    assert_eq!(
        g.handle_resize(agent, 4, None, 120, 40),
        Some(Event::Ack { action_id: 4, seq })
    );
    assert_eq!(g.backend().calls, vec![(120, 40)]);
    // Local xin lease (đổi Lease ⇒ seq mới) rồi resize cũng qua đường nóng.
    request_write(&mut g, local, 5);
    let seq2 = g.seq();
    assert_eq!(
        g.handle_resize(local, 6, None, 132, 43),
        Some(Event::Ack {
            action_id: 6,
            seq: seq2
        })
    );
    assert_eq!(g.backend().calls, vec![(120, 40), (132, 43)]);
    // Resize không đổi giá trị text của nút Terminal (text thuộc mirror terminal).
    let terminal = g.backend().terminal;
    assert_eq!(
        g.tree().get(terminal).expect("terminal").value,
        Value::Text(String::from("shell>"))
    );
}
