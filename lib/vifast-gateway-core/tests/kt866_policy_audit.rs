// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-866** — một cổng policy + audit đủ + fail-closed (AUD-01..09, 20..22, 24..26).
//!
//! Bộ test này là **đỏ-trước** cho các khoảng thiếu của KT-864 (AUD):
//! * AUD-01/03 — `Resize` được chấp nhận phải có entry audit `Allowed` (actor, action_id,
//!   node, summary `resize(cols,rows)`), không được miễn đường nóng.
//! * AUD-06 — vòng đời lease: `release`/`disconnect`/`expire`/`preempt` phải có entry audit
//!   (trước đây chỉ có `LeaseGranted`).
//! * AUD-22 — phiếu Confirm phải có TTL, bị huỷ khi requester rời/thu hồi lease; ticket đã
//!   huỷ/hết hạn không được thực thi backend và phải có entry `Rejected("confirm_expired")` /
//!   `Rejected("confirm_cancelled")`.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use vifast_gateway_core::{
    ActorScope, AppBackend, AuditEntry, AuditOutcome, AuditSinkError, Gateway, Policy, TreeStore,
};
use vifast_ui_proto::{
    Action, Actor, ClientId, Envelope, Event, InputAction, InputSessionId, KeyCode, KeyPhase,
    Modifiers, NodeId, RawKey, RejectReason, Role, SessionOp, Value,
};

struct ProbeBackend {
    hello: NodeId,
    terminal: NodeId,
    calls: Vec<&'static str>,
}

impl ProbeBackend {
    fn new() -> Self {
        Self {
            hello: 0,
            terminal: 0,
            calls: Vec::new(),
        }
    }
}

impl AppBackend for ProbeBackend {
    fn init(&mut self, tree: &mut TreeStore) {
        let root = tree.root();
        let win = tree
            .add_node(root, Role::Window, Some("Terminal"), Value::None, &[])
            .expect("window");
        self.terminal = tree
            .add_node(
                win,
                Role::Terminal,
                Some("Terminal"),
                Value::Text(String::from("shell>")),
                &["set_value", "run", "key"],
            )
            .expect("terminal");
        self.hello = tree
            .add_node(
                root,
                Role::ListItem,
                Some("hello.txt"),
                Value::Text(String::from("hello")),
                &["open", "delete", "save", "boom"],
            )
            .expect("hello");
    }

    fn handle(
        &mut self,
        action: &Action,
        _actor: Actor,
        tree: &mut TreeStore,
    ) -> Result<String, String> {
        match action {
            Action::Invoke { name, node, .. } => match name.as_str() {
                "open" => {
                    self.calls.push("open");
                    Ok(String::from("open"))
                }
                "delete" => {
                    self.calls.push("delete");
                    if tree.remove_subtree(*node) {
                        Ok(String::from("delete"))
                    } else {
                        Err(String::from("unknown node"))
                    }
                }
                "save" => {
                    self.calls.push("save");
                    Ok(String::from("save"))
                }
                "boom" => {
                    self.calls.push("boom");
                    Err(String::from("boom"))
                }
                "run" => {
                    self.calls.push("run");
                    Ok(String::from("run"))
                }
                _ => Err(String::from("unknown action")),
            },
            Action::Key { .. } => {
                self.calls.push("key");
                Ok(String::from("key"))
            }
            Action::Resize { .. } => {
                self.calls.push("resize");
                Ok(String::new())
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

fn attach(g: &mut Gateway<ProbeBackend>, client: ClientId) {
    g.handle_envelope(
        client,
        env(1, Action::Session(SessionOp::Attach { last_seq: None })),
    );
}

fn request_write(g: &mut Gateway<ProbeBackend>, client: ClientId, aid: u64) {
    g.handle_envelope(client, env(aid, Action::Session(SessionOp::RequestWrite)));
}

fn inv(name: &str, node: NodeId) -> Action {
    Action::Invoke {
        node,
        name: String::from(name),
        arg: Value::None,
    }
}

fn setup() -> (Gateway<ProbeBackend>, ClientId, ClientId) {
    let mut g = Gateway::new(ProbeBackend::new(), "KT-866", 10, Policy::new(100));
    let (local, _) = g.connect(Actor::Local);
    let (agent, _) = g.connect(Actor::Agent(1));
    attach(&mut g, local);
    attach(&mut g, agent);
    (g, local, agent)
}

/// AUD-01/03 — `Resize` được chấp nhận phải ghi audit `Allowed` actor/action/node/summary.
#[test]
fn aud03_resize_duoc_chap_nhan_phai_co_audit_allowed() {
    let (mut g, _local, agent) = setup();
    request_write(&mut g, agent, 2);
    let before = g.policy().audit_log().len();
    let out = g.handle_envelope(
        agent,
        env(
            3,
            Action::Resize {
                cols: 120,
                rows: 40,
            },
        ),
    );
    assert!(out
        .iter()
        .any(|d| matches!(d.event, Event::Ack { action_id: 3, .. })));
    let log = g.policy().audit_log();
    assert_eq!(
        log.len(),
        before + 1,
        "Resize được chấp nhận phải có đúng 1 audit entry"
    );
    let e = log.last().expect("entry");
    assert_eq!(e.actor, Actor::Agent(1));
    assert_eq!(e.action_id, 3);
    assert_eq!(e.outcome, AuditOutcome::Allowed);
    assert!(
        e.summary.contains("resize(120, 40)") || e.summary.contains("resize(120,40)"),
        "summary phải có biên resize, được {:?}",
        e.summary
    );
}

/// AUD-06 — `ReleaseWrite` phải ghi audit `lease_release`.
#[test]
fn aud06_release_write_phai_audit_lease_release() {
    let (mut g, _local, agent) = setup();
    request_write(&mut g, agent, 2);
    let before = g.policy().audit_log().len();
    g.handle_envelope(agent, env(3, Action::Session(SessionOp::ReleaseWrite)));
    let log = g.policy().audit_log();
    assert_eq!(
        log.len(),
        before + 1,
        "ReleaseWrite phải thêm đúng 1 audit entry lease_release"
    );
    let e = log.last().expect("entry");
    assert_eq!(e.actor, Actor::Agent(1));
    assert_eq!(e.outcome, AuditOutcome::Allowed);
    assert_eq!(e.summary, "lease_release");
}

/// AUD-06 — ngắt kết nối người giữ lease phải ghi audit `lease_disconnect`.
#[test]
fn aud06_disconnect_owner_phai_audit_lease_disconnect() {
    let (mut g, _local, agent) = setup();
    request_write(&mut g, agent, 2);
    let before = g.policy().audit_log().len();
    g.disconnect(agent);
    let log = g.policy().audit_log();
    assert_eq!(
        log.len(),
        before + 1,
        "disconnect phải audit lease_disconnect"
    );
    let e = log.last().expect("entry");
    assert_eq!(e.actor, Actor::Agent(1));
    assert_eq!(e.outcome, AuditOutcome::Allowed);
    assert_eq!(e.summary, "lease_disconnect");
}

/// AUD-06 — lease hết TTL phải ghi audit `lease_expire`.
#[test]
fn aud06_lease_het_tll_phai_audit_lease_expire() {
    let (mut g, _local, agent) = setup();
    request_write(&mut g, agent, 2);
    let before = g.policy().audit_log().len();
    g.tick(10);
    let log = g.policy().audit_log();
    assert_eq!(log.len(), before + 1, "hết TTL phải audit lease_expire");
    let e = log.last().expect("entry");
    assert_eq!(e.actor, Actor::Agent(1));
    assert_eq!(e.outcome, AuditOutcome::Allowed);
    assert_eq!(e.summary, "lease_expire");
}

fn pending_delete(g: &mut Gateway<ProbeBackend>, agent: ClientId) -> u64 {
    let hello = g.backend().hello;
    request_write(g, agent, 10);
    let out = g.handle_envelope(agent, env(11, inv("delete", hello)));
    out.iter()
        .find_map(|d| match &d.event {
            Event::Rejected {
                reason: RejectReason::NeedsConfirmation { ticket },
                ..
            } => Some(*ticket),
            _ => None,
        })
        .expect("delete phải mở phiếu xác nhận")
}

/// AUD-22 — phiếu Confirm quá TTL phải bị huỷ, audit `confirm_expired`, không thực thi.
#[test]
fn aud22_confirm_het_han_bi_huy_khong_thuc_thi() {
    let (mut g, local, agent) = setup();
    let hello = g.backend().hello;
    let ticket = pending_delete(&mut g, agent);

    g.tick(10_000);
    assert!(
        g.policy()
            .audit_log()
            .iter()
            .any(|e| e.outcome == AuditOutcome::Rejected("confirm_expired")),
        "hết TTL phải có audit Rejected(confirm_expired)"
    );
    let out = g.handle_envelope(
        local,
        env(
            12,
            Action::Session(SessionOp::Confirm {
                ticket,
                approve: true,
            }),
        ),
    );
    assert!(!out
        .iter()
        .any(|d| matches!(d.event, Event::Ack { action_id: 12, .. })));
    assert!(g.tree().get(hello).is_some(), "tệp không được xoá");
    assert!(
        !g.backend().calls.contains(&"delete"),
        "backend không được gọi delete cho phiếu hết hạn"
    );
}

/// AUD-22 — requester ngắt kết nối: phiếu phải bị huỷ + audit `confirm_cancelled`.
#[test]
fn aud22_confirm_huy_khi_requester_disconnect() {
    let (mut g, local, agent) = setup();
    let hello = g.backend().hello;
    let ticket = pending_delete(&mut g, agent);

    g.disconnect(agent);
    let log = g.policy().audit_log();
    assert!(
        log.iter()
            .any(|e| e.outcome == AuditOutcome::Rejected("confirm_cancelled")),
        "disconnect requester phải audit Rejected(confirm_cancelled)"
    );
    let out = g.handle_envelope(
        local,
        env(
            12,
            Action::Session(SessionOp::Confirm {
                ticket,
                approve: true,
            }),
        ),
    );
    assert!(!out
        .iter()
        .any(|d| matches!(d.event, Event::Ack { action_id: 12, .. })));
    assert!(g.tree().get(hello).is_some(), "tệp không được xoá");
    assert!(!g.backend().calls.contains(&"delete"));
}

fn env_v(action_id: u64, action: Action, version: u64) -> Envelope {
    Envelope {
        action_id,
        expected_version: Some(version),
        action,
    }
}

fn capture_sink(g: &mut Gateway<ProbeBackend>) -> Arc<Mutex<Vec<AuditEntry>>> {
    let entries = Arc::new(Mutex::new(Vec::new()));
    let sink_entries = Arc::clone(&entries);
    g.set_audit_sink(Box::new(move |entry: &AuditEntry| {
        sink_entries
            .lock()
            .map_err(|_| AuditSinkError("lock"))?
            .push(entry.clone());
        Ok(())
    }));
    entries
}

fn codes(entries: &Arc<Mutex<Vec<AuditEntry>>>) -> Vec<&'static str> {
    entries
        .lock()
        .expect("lock")
        .iter()
        .filter_map(|e| match &e.outcome {
            AuditOutcome::Rejected(code) => Some(*code),
            _ => None,
        })
        .collect()
}

/// AUD-04 — mỗi mã từ chối trong bảng 10 mã phải có entry audit đúng outcome (sink bền).
#[test]
fn aud04_moi_ma_tu_choi_co_entry_audit() {
    // (a) Các mã đạt được trên một gateway thường.
    let (mut g, local, agent) = setup();
    let hello = g.backend().hello;
    let entries = capture_sink(&mut g);

    // not_attached — client kết nối nhưng chưa Attach.
    let (newcomer, _) = g.connect(Actor::Agent(9));
    g.handle_envelope(newcomer, env(1, inv("open", hello)));

    // no_write_lease — Agent attached nhưng chưa có lease.
    g.handle_envelope(agent, env(2, inv("open", hello)));

    // Lease cho Agent để đi tiếp.
    request_write(&mut g, agent, 3);

    // confirm_non_local — Agent tự gửi Confirm.
    g.handle_envelope(
        agent,
        env(
            4,
            Action::Session(SessionOp::Confirm {
                ticket: 0,
                approve: true,
            }),
        ),
    );

    // version_mismatch — expected_version sai.
    g.handle_envelope(agent, env_v(5, inv("open", hello), 999));

    // unknown_action — action không có trong node.
    g.handle_envelope(agent, env(6, inv("khong-co", hello)));

    // unknown_node — nút không tồn tại.
    g.handle_envelope(agent, env(7, inv("open", 9999)));

    // lease_busy — Local preempt, rồi Agent xin lại lease.
    request_write(&mut g, local, 8);
    let out = g.handle_envelope(agent, env(9, Action::Session(SessionOp::RequestWrite)));
    assert!(out.iter().any(|d| matches!(
        d.event,
        Event::Rejected {
            reason: RejectReason::NoWriteLease,
            ..
        }
    )));

    // app_err — Local giữ lease, backend từ chối action nghiệp vụ.
    let out = g.handle_envelope(local, env(10, inv("boom", hello)));
    assert!(out
        .iter()
        .any(|d| matches!(d.event, Event::Rejected { action_id: 10, .. })));

    // (b) rate_limited — scope Agent hạn mức 1 action/cửa sổ.
    let mut g2 = Gateway::new(ProbeBackend::new(), "kt866-rate", 10, Policy::new(100));
    let (l2, _) = g2.connect(Actor::Local);
    let (a2, _) = g2.connect(Actor::Agent(3));
    attach(&mut g2, l2);
    attach(&mut g2, a2);
    let mut scope = ActorScope::agent_default();
    scope.max_actions_per_window = 1;
    g2.policy_mut().set_scope(Actor::Agent(3), scope);
    let entries2 = capture_sink(&mut g2);
    let h2 = g2.backend().hello;
    request_write(&mut g2, a2, 2);
    let _ = g2.handle_envelope(a2, env(3, inv("open", h2)));
    let out = g2.handle_envelope(a2, env(4, inv("open", h2)));
    assert!(out.iter().any(|d| matches!(
        d.event,
        Event::Rejected {
            reason: RejectReason::RateLimited,
            ..
        }
    )));

    // (c) forbidden — scope Agent rỗng (can_write nhưng không action nào được phép).
    let mut g3 = Gateway::new(ProbeBackend::new(), "kt866-denied", 10, Policy::new(100));
    let (l3, _) = g3.connect(Actor::Local);
    let (a3, _) = g3.connect(Actor::Agent(4));
    attach(&mut g3, l3);
    attach(&mut g3, a3);
    g3.policy_mut().set_scope(
        Actor::Agent(4),
        ActorScope {
            can_write: true,
            allow_all_non_destructive: false,
            allowed_actions: Vec::new(),
            confirm_actions: Vec::new(),
            max_actions_per_window: 0,
        },
    );
    let entries3 = capture_sink(&mut g3);
    let h3 = g3.backend().hello;
    request_write(&mut g3, a3, 2);
    g3.handle_envelope(a3, env(3, inv("open", h3)));

    let mut all = codes(&entries);
    all.extend(codes(&entries2));
    all.extend(codes(&entries3));
    for code in [
        "not_attached",
        "unknown_node",
        "rate_limited",
        "no_write_lease",
        "version_mismatch",
        "unknown_action",
        "forbidden",
        "lease_busy",
        "confirm_non_local",
        "app_err",
    ] {
        assert!(all.contains(&code), "thiếu audit code {code}: {all:?}");
    }
    // Entry từ chối có actor + summary tối thiểu (không rỗng).
    let captured = entries.lock().expect("lock");
    let e = captured
        .iter()
        .find(|e| e.outcome == AuditOutcome::Rejected("no_write_lease"))
        .expect("entry no_write_lease");
    assert_eq!(e.actor, Actor::Agent(1));
    assert_eq!(e.client, agent);
    assert_eq!(e.summary, format!("invoke({hello}, open)"));
    let _ = local;
}

/// AUD-05 — Focus/Attach/Detach/Heartbeat/backend text/tick không sinh entry audit.
#[test]
fn aud05_focus_session_va_backend_text_khong_them_audit() {
    let (mut g, local, agent) = setup();
    let hello = g.backend().hello;
    let before = g.policy().audit_log().len();
    g.handle_envelope(local, env(2, Action::Focus { node: hello }));
    g.handle_envelope(agent, env(3, Action::Session(SessionOp::Heartbeat)));
    g.handle_envelope(agent, env(4, Action::Session(SessionOp::Detach)));
    g.handle_envelope(
        agent,
        env(5, Action::Session(SessionOp::Attach { last_seq: None })),
    );
    g.apply_backend_text(hello, "text nen");
    g.tick(1);
    assert_eq!(
        g.policy().audit_log().len(),
        before,
        "event nền/read không được sinh audit"
    );
}

/// AUD-06/AUD-22 — Local preempt lease của Agent: audit `lease_preempt`, huỷ phiếu Confirm
/// đang mở của Agent (`confirm_cancelled`), ticket không còn thực thi được.
#[test]
fn aud06_aud22_preempt_lease_huy_confirm_va_audit() {
    let (mut g, local, agent) = setup();
    let hello = g.backend().hello;
    let ticket = pending_delete(&mut g, agent);
    assert_eq!(g.pending_confirm_ticket(), Some(ticket));

    request_write(&mut g, local, 30);
    let log = g.policy().audit_log();
    assert!(
        log.iter().any(|e| e.actor == Actor::Local
            && e.outcome == AuditOutcome::Allowed
            && e.summary == "lease_preempt"),
        "preempt phải có audit lease_preempt"
    );
    assert!(
        log.iter()
            .any(|e| e.outcome == AuditOutcome::Rejected("confirm_cancelled")),
        "preempt phải huỷ phiếu Confirm + audit confirm_cancelled"
    );
    assert_eq!(g.pending_confirm_ticket(), None);
    let out = g.handle_envelope(
        local,
        env(
            31,
            Action::Session(SessionOp::Confirm {
                ticket,
                approve: true,
            }),
        ),
    );
    assert!(!out
        .iter()
        .any(|d| matches!(d.event, Event::Ack { action_id: 31, .. })));
    assert!(g.tree().get(hello).is_some(), "không được xoá sau preempt");
    assert!(!g.backend().calls.contains(&"delete"));
}

/// AUD-07 — boot Tamper/không mở được audit: read-only — từ chối ghi trước backend, đọc vẫn được.
#[test]
fn aud07_boot_read_only_tu_choi_ghi_truoc_backend_doc_van_duoc() {
    let (mut g, local, _agent) = setup();
    let hello = g.backend().hello;
    g.set_audit_read_only("tamper");
    assert_eq!(g.audit_read_only(), Some("tamper"));

    // RequestWrite bị từ chối, không cấp lease.
    let out = g.handle_envelope(local, env(2, Action::Session(SessionOp::RequestWrite)));
    assert!(out.iter().any(|d| matches!(
        d.event,
        Event::Rejected {
            reason: RejectReason::Forbidden,
            ..
        }
    )));
    assert_eq!(g.lease_holder(), None);

    // Action ghi bị từ chối trước backend.
    let before = g.backend().calls.len();
    let out = g.handle_envelope(local, env(3, inv("open", hello)));
    assert!(out.iter().any(|d| matches!(
        d.event,
        Event::Rejected {
            reason: RejectReason::Forbidden,
            ..
        }
    )));
    assert_eq!(g.backend().calls.len(), before, "backend không được gọi");

    // Focus (đọc/UX) vẫn được Ack.
    let out = g.handle_envelope(local, env(4, Action::Focus { node: hello }));
    assert!(out
        .iter()
        .any(|d| matches!(d.event, Event::Ack { action_id: 4, .. })));
}

/// AUD-07/AUD-09 (`KT-879` merge) — audit read-only cũng chặn `Action::Input(RawKey)` trước
/// hàng đợi/engine (không Ack, không raw key nào được xử lý); Focus/Blur phi ghi vẫn được.
#[test]
fn aud07_audit_read_only_chan_input_raw_key_va_giu_focus() {
    let (mut g, local, _agent) = setup();
    let terminal = g.backend().terminal;
    g.set_audit_read_only("tamper");
    let out = g.handle_envelope(
        local,
        env(
            2,
            Action::Input(InputAction::RawKey(RawKey {
                node: terminal,
                session: InputSessionId(0),
                key: KeyCode::Q,
                modifiers: Modifiers::NONE,
                phase: KeyPhase::Press,
            })),
        ),
    );
    assert!(!out
        .iter()
        .any(|d| matches!(d.event, Event::Ack { action_id: 2, .. })));
    assert!(out.iter().any(|d| matches!(
        d.event,
        Event::Rejected {
            reason: RejectReason::Forbidden,
            ..
        }
    )));
    assert_eq!(
        g.input_counters().keys_received,
        0,
        "read-only chặn trước khi raw key vào lớp input"
    );
    // Focus phi ghi vẫn được xử lý.
    let out = g.handle_envelope(local, env(3, Action::Focus { node: terminal }));
    assert!(out
        .iter()
        .any(|d| matches!(d.event, Event::Ack { action_id: 3, .. })));
}

/// AUD-08 — sink lỗi runtime: action kích hoạt không được Ack `Allowed`; policy read-only;
/// lần ghi kế tiếp bị từ chối **trước** backend; entry không được giữ trong RAM.
#[test]
fn aud08_sink_loi_runtime_khong_ack_va_chan_ghi_ke_tiep_truoc_backend() {
    let (mut g, local, agent) = setup();
    let hello = g.backend().hello;
    let fail = Arc::new(AtomicBool::new(false));
    let captured = Arc::new(Mutex::new(Vec::new()));
    let fail_sink = Arc::clone(&fail);
    let cap_sink = Arc::clone(&captured);
    g.set_audit_sink(Box::new(move |entry: &AuditEntry| {
        if fail_sink.load(Ordering::SeqCst) {
            return Err(AuditSinkError("io"));
        }
        cap_sink
            .lock()
            .map_err(|_| AuditSinkError("lock"))?
            .push(entry.clone());
        Ok(())
    }));
    request_write(&mut g, agent, 2);
    assert_eq!(g.policy().audit_read_only(), None);
    let calls_before = g.backend().calls.len();
    fail.store(true, Ordering::SeqCst);

    // Lần ghi kích hoạt lỗi: backend đã chạy (cửa sổ hiệu ứng-trước-audit), nhưng requester
    // nhận Rejected thay vì Ack; policy read-only; không có entry Allowed mới trong RAM/sink.
    let out = g.handle_envelope(agent, env(3, inv("open", hello)));
    assert!(
        !out.iter()
            .any(|d| matches!(d.event, Event::Ack { action_id: 3, .. })),
        "sink lỗi không được Ack"
    );
    assert!(out.iter().any(|d| matches!(
        d.event,
        Event::Rejected {
            reason: RejectReason::Forbidden,
            ..
        }
    )));
    assert_eq!(g.backend().calls.len(), calls_before + 1);
    assert_eq!(g.audit_read_only(), Some("io"));
    assert!(!g
        .policy()
        .audit_log()
        .iter()
        .any(|e| e.action_id == 3 && e.outcome == AuditOutcome::Allowed));

    // Lần ghi kế tiếp: bị từ chối trước backend (policy đã read-only).
    let calls_now = g.backend().calls.len();
    let out = g.handle_envelope(agent, env(4, inv("save", hello)));
    assert!(out.iter().any(|d| matches!(
        d.event,
        Event::Rejected {
            reason: RejectReason::Forbidden,
            ..
        }
    )));
    assert_eq!(
        g.backend().calls.len(),
        calls_now,
        "read-only phải chặn trước backend"
    );
    // RequestWrite mới cũng bị từ chối, lease hiện tại không đổi (Agent vẫn giữ).
    assert_eq!(g.lease_holder().map(|(_, a)| a), Some(Actor::Agent(1)));
    let out = g.handle_envelope(local, env(5, Action::Session(SessionOp::RequestWrite)));
    assert!(out.iter().any(|d| matches!(
        d.event,
        Event::Rejected {
            reason: RejectReason::Forbidden,
            ..
        }
    )));
    assert_eq!(g.lease_holder().map(|(_, a)| a), Some(Actor::Agent(1)));
    // Sink đã được gọi cho lần lỗi nhưng không có entry nào chứa action_id 3/4 từ sink.
    let captured = captured.lock().expect("lock");
    assert!(!captured
        .iter()
        .any(|e| matches!(e.action_id, 3 | 4) && e.outcome == AuditOutcome::Allowed));
}

/// AUD-26 — summary tối thiểu: save (label + len), run (lệnh cắt ≤200), Key/SetValue không
/// chứa ký tự/giá trị; ConfirmRequest.summary cho Agent save không lộ nội dung.
#[test]
fn aud26_summary_toi_thieu_khong_noi_dung_secret() {
    let (mut g, local, agent) = setup();
    let hello = g.backend().hello;
    let secret = "SECRET-NOI-DUNG-0123456789";
    request_write(&mut g, local, 2);

    // Local save: summary có label + len, không có nội dung.
    let _ = g.handle_envelope(
        local,
        env(
            3,
            Action::Invoke {
                node: hello,
                name: String::from("save"),
                arg: Value::Text(String::from(secret)),
            },
        ),
    );
    let e = g
        .policy()
        .audit_log()
        .iter()
        .find(|e| e.action_id == 3)
        .expect("audit save");
    assert_eq!(e.outcome, AuditOutcome::Allowed);
    assert!(e.summary.contains("save") && e.summary.contains("hello.txt"));
    assert!(e.summary.contains(&format!("len={}", secret.len())));
    assert!(!e.summary.contains(secret));
    assert!(e.summary.len() <= 300);

    // SetValue + Key với text bí mật: summary chỉ có nút đích.
    let _ = g.handle_envelope(
        local,
        env(
            4,
            Action::SetValue {
                node: g.backend().terminal,
                value: Value::Text(String::from(secret)),
            },
        ),
    );
    let _ = g.handle_envelope(
        local,
        env(
            5,
            Action::Key {
                node: g.backend().terminal,
                key: String::from(secret),
            },
        ),
    );
    for id in [4, 5] {
        let e = g
            .policy()
            .audit_log()
            .iter()
            .find(|e| e.action_id == id)
            .expect("audit set/key");
        assert!(
            !e.summary.contains(secret),
            "summary lộ secret: {:?}",
            e.summary
        );
        assert!(e.summary.len() <= 300);
    }

    // run: giữ lệnh nhưng cắt ≤200 B (summary ≤300), không panic với UTF-8 nhiều byte.
    let long_cmd = format!("echo {} {}", "x".repeat(400), "€".repeat(50));
    let _ = g.handle_envelope(
        local,
        env(
            6,
            Action::Invoke {
                node: g.backend().terminal,
                name: String::from("run"),
                arg: Value::Text(long_cmd.clone()),
            },
        ),
    );
    let e = g
        .policy()
        .audit_log()
        .iter()
        .find(|e| e.action_id == 6)
        .expect("audit run");
    assert!(e.summary.starts_with("invoke(") && e.summary.contains(", run, echo "));
    assert!(e.summary.len() <= 300);
    assert!(e.summary.len() < long_cmd.len());

    // Agent save: ConfirmRequest.summary + audit PendingConfirm đều không chứa nội dung.
    // Nhả lease Local rồi cấp cho Agent để `save` đi tới Policy ⇒ NeedsConfirm.
    g.handle_envelope(local, env(7, Action::Session(SessionOp::ReleaseWrite)));
    request_write(&mut g, agent, 8);
    let out = g.handle_envelope(
        agent,
        env(
            9,
            Action::Invoke {
                node: hello,
                name: String::from("save"),
                arg: Value::Text(String::from(secret)),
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
        .expect("Agent save phải cần Confirm");
    for d in &out {
        if let Event::ConfirmRequest { summary, .. } = &d.event {
            assert!(!summary.contains(secret), "ConfirmRequest lộ nội dung");
            assert!(summary.contains("hello.txt") && summary.contains("len="));
            assert!(summary.len() <= 300);
        }
    }
    let pending = g
        .policy()
        .audit_log()
        .iter()
        .find(|e| e.outcome == AuditOutcome::PendingConfirm(ticket))
        .expect("audit PendingConfirm");
    assert!(!pending.summary.contains(secret));
}

/// AUD-09 — scan tĩnh `gateway.rs`: chỉ còn 2 lời gọi `backend.handle` (Resize + execute_backend),
/// cả hai đều nằm sau kiểm policy; không có `arg:?` (nội dung) trong summarize.
#[test]
fn aud09_scan_tinh_gateway_moi_backend_handle_qua_policy() {
    const GATEWAY: &str = include_str!("../src/gateway.rs");
    const POLICY_GATE: &str = include_str!("../src/policy_gate.rs");
    assert_eq!(
        GATEWAY.matches(".handle(&").count(),
        2,
        "mọi lời gọi backend.handle phải nằm trong 2 cổng Resize/execute_backend đã kiểm policy"
    );
    assert!(
        !GATEWAY.contains("arg:?}"),
        "summarize không được đưa arg:? (nội dung tệp) vào audit"
    );
    assert!(
        GATEWAY.matches("write_allowed()").count() + POLICY_GATE.matches("write_allowed()").count()
            >= 5,
        "các cổng ghi phải kiểm audit read-only"
    );
    assert!(
        POLICY_GATE.contains("pub(crate) fn handle_session")
            && POLICY_GATE.contains("record_audit("),
        "policy_gate.rs giữ cổng audit của action phiên/lease/Confirm"
    );
}

/// AUD-01/03 — khi có sink bền, `Resize` chấp nhận đi sink và **không** giữ bản sao trong
/// RAM `audit_log` (giữ đường nóng burst resize 0 cấp phát thêm trên guest).
#[test]
fn aud03_resize_co_sink_ghi_sink_khong_giu_ram() {
    let (mut g, _local, agent) = setup();
    let entries = capture_sink(&mut g);
    request_write(&mut g, agent, 2);
    let sink_before = entries.lock().expect("lock").len();
    let ram_before = g.policy().audit_log().len();
    let terminal = g.backend().terminal;
    let out = g.handle_envelope(
        agent,
        env(
            3,
            Action::Resize {
                cols: 120,
                rows: 40,
            },
        ),
    );
    assert!(out
        .iter()
        .any(|d| matches!(d.event, Event::Ack { action_id: 3, .. })));
    let captured = entries.lock().expect("lock").clone();
    assert_eq!(captured.len(), sink_before + 1, "sink nhận đúng 1 entry");
    let e = captured.last().expect("entry");
    assert_eq!(e.actor, Actor::Agent(1));
    assert_eq!(e.action_id, 3);
    assert_eq!(e.node, Some(terminal));
    assert_eq!(e.outcome, AuditOutcome::Allowed);
    assert_eq!(e.summary, "resize(120, 40)");
    assert_eq!(
        g.policy().audit_log().len(),
        ram_before,
        "có sink bền ⇒ Resize không giữ bản sao RAM"
    );
}
