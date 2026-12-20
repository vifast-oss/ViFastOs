// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-870`** — host test vòng đời app: Register/Active/Close/Revoke/timeout 50 tick, 1 app
//! sống, tự gỡ subtree + clear focus/preedit + huỷ Confirm + reject pending, patch sau khi chết
//! bị từ chối (0 panic), mở lại kênh mới, audit Actor::App + hash-chain encode/recover.

mod support;

use support::*;
use vifast_gateway_core::audit_store::{
    decode_audit, encode_audit_chained, recover, AuditRead, GENESIS_HASH,
};
use vifast_gateway_core::{ActorScope, AppRejectCode as Code, AuditOutcome, ClientMirror};
use vifast_ui_proto::appbr::{AppEvent, AppRevokeReason, APP_HEARTBEAT_DEADLINE};
use vifast_ui_proto::{
    Action, Actor, ClientId, Event, FieldKind, InputAction, InputEvent, KeyCode, KeyPhase,
    Modifiers, RawKey, RejectReason, Role, SessionOp, Value,
};

struct BufRead<'a>(&'a [u8]);

impl AuditRead for BufRead<'_> {
    fn read_at(&mut self, off: u64, buf: &mut [u8]) -> Result<usize, ()> {
        let off = off as usize;
        if off >= self.0.len() {
            return Ok(0);
        }
        let n = buf.len().min(self.0.len() - off);
        buf[..n].copy_from_slice(&self.0[off..off + n]);
        Ok(n)
    }
}

fn req_write(g: &mut G, client: ClientId, aid: u64) -> Vec<Event> {
    let out = send(g, client, aid, Action::Session(SessionOp::RequestWrite));
    assert!(has_ack(&out, aid), "RequestWrite phải Ack");
    out
}

fn release_write(g: &mut G, client: ClientId, aid: u64) {
    let out = send(g, client, aid, Action::Session(SessionOp::ReleaseWrite));
    assert!(has_ack(&out, aid));
}

fn raw_key(node: u32, session: u64, key: KeyCode) -> RawKey {
    RawKey {
        node,
        session: vifast_ui_proto::InputSessionId(session as u32),
        key,
        modifiers: Modifiers::NONE,
        phase: KeyPhase::Press,
    }
}

fn focus(g: &mut G, client: ClientId, aid: u64, node: u32) -> u64 {
    let out = send(g, client, aid, Action::Focus { node });
    assert!(has_ack(&out, aid), "Focus phải Ack");
    out.iter()
        .find_map(|e| match e {
            Event::Input(InputEvent::Focus { session, .. }) => Some(u64::from(session.0)),
            _ => None,
        })
        .expect("Focus phải phát InputEvent::Focus")
}

fn make_preedit(g: &mut G, client: ClientId, node: u32, aid: u64) -> u64 {
    let session = focus(g, client, aid, node);
    let _ = session;
    let out = send(
        g,
        client,
        aid + 1,
        Action::Input(InputAction::ToggleIme {
            mode: vifast_ui_proto::ImeMode::Telex,
        }),
    );
    assert!(has_ack(&out, aid + 1));
    let out = send(
        g,
        client,
        aid + 2,
        Action::Input(InputAction::RawKey(raw_key(node, session, KeyCode::A))),
    );
    assert!(has_ack(&out, aid + 2), "RawKey hợp lệ phải Ack");
    assert_eq!(
        g.ime_preedit(client).as_deref(),
        Some("<a>"),
        "phải có preedit sau raw key"
    );
    session
}

#[test]
fn register_patch_close_restart_va_event_seq_lien_tuc() {
    let mut g = gw();
    let seq0 = g.seq();
    let watcher = attach(&mut g, Actor::Agent(9));
    let (res, out) = g.app_register(1, manifest());
    let grant = res.expect("register");
    assert_eq!(grant.instance, 1);
    assert_eq!(grant.root, grant.id_base);
    assert_eq!(grant.id_count, 16, "block cấp dư 2×max_nodes");
    assert_eq!(grant.max_nodes, 8);
    assert_eq!(grant.max_bytes, 2048);
    assert_eq!(grant.max_patch_rate, 30);
    assert_eq!(g.tree().get(grant.root).unwrap().role, Role::Window);
    assert_eq!(
        g.tree().get(grant.root).unwrap().label.as_deref(),
        Some("Notes")
    );
    assert_eq!(
        g.tree().get(grant.root).unwrap().parent,
        Some(g.tree().root())
    );
    assert_eq!(
        g.tree().get(g.tree().root()).unwrap().children.last(),
        Some(&grant.root)
    );
    // Client đã attach nhận Upsert root app + Upsert root hệ thống (children đổi), seq liên tục.
    let mut mirror = ClientMirror::new();
    let mut all: Vec<_> = out.into_iter().filter(|d| d.client == watcher).collect();
    assert!(has_upsert(
        &all.iter().map(|d| d.event.clone()).collect::<Vec<_>>(),
        grant.root
    ));
    for d in all.drain(..) {
        assert!(mirror.apply(&d.event), "seq liên tục: {:?}", d.event);
    }
    assert!(g.seq() > seq0);
    let a = last_audit(&g);
    assert_eq!(a.actor, Actor::App(1));
    assert_eq!(a.outcome, AuditOutcome::Allowed);
    assert!(a.summary.contains("app_register"), "summary={}", a.summary);

    // Patch 2 node: client nhận Upsert node + Upsert parent (children/version tăng), mirror khớp cây.
    let base = grant.id_base;
    let (res, out) = g.app_patch(
        1,
        7,
        vec![
            upsert_new(base + 1, base, Role::Label),
            upsert_new(base + 2, base, Role::Button),
        ],
    );
    let p = res.expect("patch");
    assert_eq!(p.msg_id, 7);
    assert_eq!(p.seq, g.seq());
    assert!(p.versions.contains(&(base + 1, 1)));
    assert!(p.versions.contains(&(base + 2, 1)));
    assert!(p.versions.contains(&(base, 3)), "{:?}", p.versions);
    for d in out.into_iter().filter(|d| d.client == watcher) {
        assert!(mirror.apply(&d.event), "seq liên tục patch");
    }
    assert_eq!(mirror.nodes.get(&(base + 1)).map(|n| n.version), Some(1));
    assert_eq!(
        mirror.nodes.get(&(base + 2)).map(|n| n.role),
        Some(Role::Button)
    );
    // App nhận echo TreeUpsert trong subtree của chính nó.
    let echo = g.take_app_events(1);
    assert!(echo
        .iter()
        .any(|e| matches!(e, AppEvent::TreeUpsert { node, .. } if node.id == base + 1)));
    assert!(echo
        .iter()
        .any(|e| matches!(e, AppEvent::TreeUpsert { node, .. } if node.id == base + 2)));
    let a = last_audit(&g);
    assert_eq!(a.actor, Actor::App(1));
    assert_eq!(a.outcome, AuditOutcome::Allowed);
    assert!(a.summary.contains("app_patch"));

    // Close: gỡ subtree bằng Remove chuẩn (postorder) + Upsert root hệ thống; không còn node app.
    let (res, out) = g.app_close(1, 8);
    assert_eq!(res, Ok(()));
    let evs: Vec<Event> = out
        .into_iter()
        .filter(|d| d.client == watcher)
        .map(|d| d.event)
        .collect();
    assert!(has_remove(&evs, base + 1));
    assert!(has_remove(&evs, base + 2));
    assert!(has_remove(&evs, base));
    assert!(has_upsert(&evs, g.tree().root()));
    for e in &evs {
        assert!(mirror.apply(e), "seq liên tục close: {e:?}");
    }
    assert!(g.tree().get(base).is_none());
    assert!(g.tree().get(base + 1).is_none());
    assert_eq!(g.tree().check_invariants(), Ok(()));
    assert_eq!(g.app_live(), 0);
    let a = last_audit(&g);
    assert_eq!(a.actor, Actor::App(1));
    assert_eq!(a.outcome, AuditOutcome::Allowed);
    assert!(a.summary.contains("app_close"), "summary={}", a.summary);

    // Patch/Heartbeat/Close sau khi chết: bị từ chối, 0 panic, audit actor App(1) từ tombstone.
    let seq_dead = g.seq();
    let (res, out) = g.app_patch(1, 9, vec![upsert_new(base + 1, base, Role::Label)]);
    assert_eq!(res, Err(Code::NotRegistered));
    assert!(out.is_empty());
    assert_eq!(g.app_heartbeat(1, 10), Err(Code::NotRegistered));
    assert_eq!(g.app_close(1, 11).0, Err(Code::NotRegistered));
    assert_eq!(g.app_action_done(1, 1, true).0, Err(Code::NotRegistered));
    assert_eq!(g.seq(), seq_dead);
    assert_eq!(g.tree().check_invariants(), Ok(()));
    let a = last_audit(&g);
    assert_eq!(a.actor, Actor::App(1));
    assert_eq!(a.outcome, AuditOutcome::Rejected("app_not_registered"));

    // Restart: kênh cũ đã đóng ⇒ từ chối; kênh mới ⇒ instance 2, root/id block mới > mọi id cũ.
    let (res, _) = g.app_register(1, manifest());
    assert_eq!(res, Err(Code::NotRegistered));
    let (res, _) = g.app_register(2, manifest());
    let grant2 = res.expect("register lần 2");
    assert_eq!(grant2.instance, 2);
    assert!(grant2.id_base >= base + grant.id_count);
    assert!(g.tree().get(grant2.root).is_some());
    assert!(g.tree().get(base).is_none());
    assert_eq!(g.tree().check_invariants(), Ok(()));
    // Audit ghi cả hai vòng đời: 2 entry `app_register` với Actor::App(1) và App(2).
    let regs: Vec<_> = g
        .policy()
        .audit_log()
        .iter()
        .filter(|e| e.summary.contains("app_register") && e.outcome == AuditOutcome::Allowed)
        .collect();
    assert_eq!(regs.len(), 2);
    assert_eq!(regs[0].actor, Actor::App(1));
    assert_eq!(regs[1].actor, Actor::App(2));
}

#[test]
fn mot_app_song_va_register_thu_hai_bi_tu_choi() {
    let mut g = gw();
    let (g1, _) = register(&mut g, 1);
    let seq1 = g.seq();
    let nodes1 = g.tree().len();
    // Kênh khác khi đã có 1 app sống ⇒ Busy, không cấp root/id/seq, kênh đó bị đóng.
    let (res, out) = g.app_register(2, manifest());
    assert_eq!(res, Err(Code::Busy));
    assert!(out.is_empty());
    assert_eq!(g.seq(), seq1);
    assert_eq!(g.tree().len(), nodes1);
    assert_eq!(g.app_live(), 1);
    assert_eq!(last_reject_code(&g), Some("app_busy"));
    let (res, _) = g.app_register(2, manifest());
    assert_eq!(res, Err(Code::NotRegistered), "kênh lỗi đã đóng");
    // Register lại trên chính kênh đang sống ⇒ AlreadyRegistered, kênh sống giữ nguyên.
    let (res, _) = g.app_register(1, manifest());
    assert_eq!(res, Err(Code::AlreadyRegistered));
    assert_eq!(g.seq(), seq1);
    assert_eq!(g.tree().len(), nodes1);
    let a = last_audit(&g);
    assert_eq!(a.actor, Actor::App(g1.instance));
    assert_eq!(a.outcome, AuditOutcome::Rejected("app_already_registered"));
    // App sống vẫn patch bình thường; sau khi chết mới có slot cho app mới.
    let base = g1.id_base;
    let (res, _) = g.app_patch(1, 1, vec![upsert_new(base + 1, base, Role::Label)]);
    assert!(res.is_ok());
    let (res, _) = g.app_close(1, 2);
    assert_eq!(res, Ok(()));
    let (res, _) = g.app_register(3, manifest());
    let g3 = res.expect("kênh mới sau khi app cũ chết");
    assert_eq!(g3.instance, 2);
    assert_eq!(g.app_live(), 1);
}

#[test]
fn heartbeat_va_timeout_50_tick_go_subtree_focus_preedit_pending() {
    let mut g = gw();
    g.set_ime_engine(Box::new(MarkerEngine));
    let local = attach(&mut g, Actor::Local);
    let agent = attach(&mut g, Actor::Agent(2));
    g.policy_mut()
        .set_scope(Actor::Agent(2), ActorScope::remote_control());
    g.tick(100);
    let (res, _) = g.app_register(1, manifest());
    let grant = res.expect("register");
    let base = grant.id_base;
    let tf = base + 1;
    let button = base + 2;
    let (res, _) = g.app_patch(
        1,
        1,
        vec![
            upsert_new(tf, base, Role::TextField),
            button_op(button, base),
        ],
    );
    assert!(res.is_ok());
    // Local giữ lease: focus TextField app + bật IME + raw key ⇒ preedit tồn tại (không vào cây).
    req_write(&mut g, local, 2);
    let seq_pre = g.seq();
    let session = make_preedit(&mut g, local, tf, 10);
    let _ = session;
    let _ = g.take_app_events(1); // xả echo register/patch + Focus trước khi kiểm Invoke
    assert_eq!(
        g.input_focus(local).map(|f| (f.node, f.field_kind)),
        Some((tf, FieldKind::Text))
    );
    assert_eq!(g.seq(), seq_pre, "preedit không vào cây/seq");
    release_write(&mut g, local, 20);
    // Agent (remote_control) giữ lease: Invoke thường → pending AppEvent::Invoke; Invoke destructive
    // → NeedsConfirm (ticket chỉ Local duyệt; app không nhận Confirm).
    req_write(&mut g, agent, 2);
    let out = send(
        &mut g,
        agent,
        10,
        Action::Invoke {
            node: button,
            name: String::from("go"),
            arg: Value::None,
        },
    );
    assert!(
        !out.iter()
            .any(|e| matches!(e, Event::Ack { .. } | Event::Rejected { .. })),
        "pending chưa trả lời"
    );
    let out = send(
        &mut g,
        agent,
        11,
        Action::Invoke {
            node: button,
            name: String::from("delete"),
            arg: Value::None,
        },
    );
    let ticket = out
        .iter()
        .find_map(|e| match e {
            Event::Rejected {
                action_id: 11,
                reason: RejectReason::NeedsConfirmation { ticket },
            } => Some(*ticket),
            _ => None,
        })
        .expect("Agent destructive trên Button phải NeedsConfirmation");
    let events = g.take_app_events(1);
    assert_eq!(events.len(), 1, "chỉ Invoke 'go' tới app: {events:?}");
    match &events[0] {
        AppEvent::Invoke {
            action_id,
            node,
            name,
            ..
        } => {
            assert_eq!(*node, button);
            assert_eq!(name, "go");
            assert_eq!(
                *action_id, 1,
                "id nội bộ bắt đầu 1, không phải action_id client"
            );
        }
        other => panic!("mong đợi Invoke, nhận {other:?}"),
    }
    assert!(g.has_pending_confirm(ticket), "ticket còn chờ Local");
    // App không thể gửi/duyệt Confirm: không có message nào decode ra Confirm (chỉ API app_*).
    assert!(!events
        .iter()
        .any(|e| matches!(e, AppEvent::Focus { .. } | AppEvent::Commit { .. })));

    // Heartbeat ở tick 120 ⇒ last_seen=120. tick 169 (49 tick) app còn sống; pending Invoke
    // (tạo tick 100) đã quá 50 tick ⇒ Rejected(App("app_timeout")) + audit app_action_timeout.
    let _ticks = g.tick(120);
    assert_eq!(g.app_heartbeat(1, 3), Ok(()));
    let out169 = g.tick(120 + APP_HEARTBEAT_DEADLINE - 1);
    assert_eq!(g.app_live(), 1);
    assert!(g.tree().get(button).is_some());
    assert_eq!(g.input_focus(local).map(|f| f.node), Some(tf));
    assert_eq!(g.ime_preedit(local).as_deref(), Some("<a>"));
    assert!(g.has_pending_confirm(ticket));
    assert!(
        out169.iter().any(|d| d.client == agent
            && matches!(&d.event, Event::Rejected { action_id: 10, reason: RejectReason::App(s) } if s == "app_timeout")),
        "pending Invoke hết hạn: {:?}",
        out169
    );
    assert!(g
        .policy()
        .audit_log()
        .iter()
        .any(|e| e.outcome == AuditOutcome::Rejected("app_action_timeout")));
    // tick 170 (đủ 50 tick) ⇒ gỡ subtree, clear focus/preedit, huỷ Confirm, audit app_timeout.
    let out = g.tick(120 + APP_HEARTBEAT_DEADLINE);
    assert_eq!(g.app_live(), 0);
    let all: Vec<Event> = out.iter().map(|d| d.event.clone()).collect();
    assert!(has_remove(&all, tf));
    assert!(has_remove(&all, button));
    assert!(has_remove(&all, base));
    assert!(has_upsert(&all, g.tree().root()));
    assert!(g.tree().get(base).is_none());
    assert_eq!(g.tree().check_invariants(), Ok(()));
    assert_eq!(g.input_focus(local), None, "focus app bị xoá");
    assert_eq!(g.ime_preedit(local), None, "preedit bị huỷ, không commit");
    assert!(!g.has_pending_confirm(ticket), "ticket app bị huỷ");
    let agent_events: Vec<&Event> = out
        .iter()
        .filter(|d| d.client == agent)
        .map(|d| &d.event)
        .collect();
    assert!(
        agent_events
            .iter()
            .any(|e| matches!(e, Event::Rejected { action_id: 11, .. })),
        "Confirm bị huỷ: {agent_events:?}"
    );
    assert!(
        out.iter()
            .filter(|d| d.client == local)
            .any(|d| matches!(d.event, Event::Input(_))),
        "Local nhận Blur/PreeditClear"
    );
    // Audit: confirm_cancelled + app_timeout (Allowed, actor App(1)).
    let log = g.policy().audit_log();
    assert!(log
        .iter()
        .any(|e| e.outcome == AuditOutcome::Rejected("confirm_cancelled")));
    let last = log.last().unwrap();
    assert_eq!(last.actor, Actor::App(1));
    assert_eq!(last.outcome, AuditOutcome::Allowed);
    assert!(
        last.summary.contains("app_timeout"),
        "summary={}",
        last.summary
    );
    // Arts còn lại của client (lease Agent) không bị đụng; patch sau khi chết ⇒ NotRegistered.
    assert_eq!(g.lease_holder().map(|(_, a)| a), Some(Actor::Agent(2)));
    let seq_dead = g.seq();
    let (res, _) = g.app_patch(1, 99, vec![upsert_new(base + 1, base, Role::Label)]);
    assert_eq!(res, Err(Code::NotRegistered));
    assert_eq!(g.seq(), seq_dead);
    assert_eq!(g.app_heartbeat(1, 4), Err(Code::NotRegistered));
    assert_eq!(last_reject_code(&g), Some("app_not_registered"));
    for t in [171, 500, 1000, 1_000_000] {
        let _ticks = g.tick(t);
    }
    assert_eq!(g.tree().check_invariants(), Ok(()));
    // Kênh cũ đã đóng; kênh mới register lại OK instance mới.
    assert_eq!(g.app_register(1, manifest()).0, Err(Code::NotRegistered));
    let (res, _) = g.app_register(2, manifest());
    assert_eq!(res.unwrap().instance, 2);
}

fn button_op(id: u32, parent: u32) -> vifast_ui_proto::appbr::AppOp {
    vifast_ui_proto::appbr::AppOp::Upsert {
        node: vifast_ui_proto::appbr::AppNode {
            actions: vec![String::from("go"), String::from("delete")],
            ..node(id, Some(parent), Role::Button)
        },
        expected_version: None,
    }
}

#[test]
fn patch_cung_tinh_la_liveness() {
    let mut g = gw();
    g.tick(1000);
    let grant = register(&mut g, 1).0;
    let base = grant.id_base;
    g.tick(1040);
    let (res, _) = g.app_patch(1, 1, vec![upsert_new(base + 1, base, Role::Label)]);
    assert!(res.is_ok());
    // Patch ở tick 1040 cập nhật last_seen ⇒ tick 1089 (49) còn sống.
    let _ticks = g.tick(1040 + 49);
    assert_eq!(g.app_live(), 1);
    let _ticks = g.tick(1040 + 50);
    assert_eq!(g.app_live(), 0);
    assert!(g.tree().get(base).is_none());
}

#[test]
fn close_va_revoke_don_sach_focus_preedit_va_khong_hoi_sinh() {
    let mut g = gw();
    g.set_ime_engine(Box::new(MarkerEngine));
    let local = attach(&mut g, Actor::Local);
    let grant = register(&mut g, 1).0;
    let base = grant.id_base;
    let tf = base + 1;
    let (res, _) = g.app_patch(1, 1, vec![upsert_new(tf, base, Role::TextField)]);
    assert!(res.is_ok());
    req_write(&mut g, local, 2);
    let _session = make_preedit(&mut g, local, tf, 10);
    let (res, out) = g.app_close(1, 3);
    assert_eq!(res, Ok(()));
    assert_eq!(g.input_focus(local), None);
    assert_eq!(g.ime_preedit(local), None);
    assert!(out
        .iter()
        .any(|d| d.client == local && matches!(d.event, Event::Input(_))));
    assert!(g.tree().get(tf).is_none());
    assert_eq!(g.tree().check_invariants(), Ok(()));

    // Revoke khi đang focus + preedit: gỡ, xoá focus/preedit, app nhận (hàng đợi) Revoked, request sau Revoked.
    let (res, _) = g.app_register(2, manifest());
    let grant2 = res.expect("register ch2");
    let b2 = grant2.id_base;
    let tf2 = b2 + 1;
    let (res, _) = g.app_patch(2, 1, vec![upsert_new(tf2, b2, Role::TextField)]);
    assert!(res.is_ok());
    let _session = make_preedit(&mut g, local, tf2, 30);
    assert_eq!(g.ime_preedit(local).as_deref(), Some("<a>"));
    let (res, out) = g.app_revoke(2, AppRevokeReason::LocalRevoke);
    assert_eq!(res, Ok(()));
    assert_eq!(g.input_focus(local), None);
    assert_eq!(g.ime_preedit(local), None);
    assert!(out
        .iter()
        .any(|d| d.client == local && matches!(d.event, Event::Input(_))));
    assert!(g.tree().get(tf2).is_none());
    let evs = g.take_app_events(2);
    assert!(
        evs.iter().any(|e| matches!(
            e,
            AppEvent::Revoked {
                reason: AppRevokeReason::LocalRevoke
            }
        )),
        "{evs:?}"
    );
    // Patch sau revoke ⇒ Revoked (không NotRegistered) + audit; cây/seq không đổi.
    let seq0 = g.seq();
    let (res, _) = g.app_patch(2, 2, vec![upsert_new(b2 + 2, b2, Role::Label)]);
    assert_eq!(res, Err(Code::Revoked));
    assert!(g.tree().get(b2 + 2).is_none());
    assert_eq!(g.seq(), seq0);
    let a = last_audit(&g);
    assert_eq!(a.actor, Actor::App(2));
    assert_eq!(a.outcome, AuditOutcome::Rejected("app_revoked"));
    // Revoke lần nữa ⇒ NotRegistered/Revoked, không panic; register kênh mới được.
    let _ = g.app_revoke(2, AppRevokeReason::Quota);
    let (res, _) = g.app_register(3, manifest());
    assert_eq!(res.unwrap().instance, 3);
    assert_eq!(g.tree().check_invariants(), Ok(()));
}

#[test]
fn audit_app_vao_vfau_co_chuoi_hash_va_ma_reject_moi() {
    let mut g = gw();
    let grant = register(&mut g, 1).0;
    let base = grant.id_base;
    let (res, _) = g.app_patch(1, 1, vec![upsert_new(base + 1, base, Role::Label)]);
    assert!(res.is_ok());
    // Từ chối out-of-scope + rate để chắc mã reject mới encode/decode đúng.
    let (res, _) = g.app_patch(
        1,
        2,
        vec![vifast_ui_proto::appbr::AppOp::Remove {
            id: 1,
            expected_version: Some(1),
        }],
    );
    assert_eq!(res, Err(Code::OutOfScope));
    let _ = g.app_close(1, 3);
    let entries: Vec<_> = g.policy().audit_log().to_vec();
    assert!(entries
        .iter()
        .any(|e| e.actor == Actor::App(1) && e.outcome == AuditOutcome::Allowed));
    assert!(entries.iter().any(
        |e| e.actor == Actor::App(1) && e.outcome == AuditOutcome::Rejected("app_out_of_scope")
    ));
    assert!(entries.iter().any(|e| e.summary.contains("app_close")));
    // Summary audit app không chứa label/value/text.
    for e in &entries {
        assert!(
            !e.summary.contains("Notes"),
            "summary lộ label/title: {}",
            e.summary
        );
        assert!(
            !e.summary.contains("n5"),
            "summary lộ label node: {}",
            e.summary
        );
    }
    // Encode chuỗi hash + decode từng bản ghi + recover: actor App roundtrip, reject code mới giữ nguyên.
    let mut buf = Vec::new();
    let mut prev = GENESIS_HASH;
    for (i, e) in entries.iter().enumerate() {
        let mut rec = [0u8; 512];
        let (n, hash) =
            encode_audit_chained(i as u64 + 1, e, &prev, &mut rec).expect("encode audit");
        buf.extend_from_slice(&rec[..n]);
        prev = hash;
    }
    let mut off = 0usize;
    let mut index = 0u64;
    while off < buf.len() {
        let n = if buf.len() - off >= 4 {
            let plen = u16::from_le_bytes([buf[off + 6], buf[off + 7]]) as usize;
            16 + plen + 4
        } else {
            panic!("khung cụt");
        };
        let (seq, got) = decode_audit(&buf[off..off + n]).expect("decode audit");
        assert_eq!(seq, index + 1);
        assert_eq!(&got, &entries[index as usize], "entry {index}");
        off += n;
        index += 1;
    }
    assert_eq!(index as usize, entries.len());
    let mut reader = BufRead(&buf);
    let rec = recover(&mut reader, buf.len() as u64);
    assert_eq!(rec.valid_records as usize, entries.len());
    assert_eq!(rec.corrupt, 0);
    assert!(!rec.torn_tail);
    assert_eq!(rec.tail_hash, prev);
    // Entry cũ kiểu Local/Agent vẫn encode/decode như trước (không đổi format).
    let old = vifast_gateway_core::AuditEntry {
        seq: 1,
        tick: 2,
        client: 3,
        actor: Actor::Local,
        action_id: 4,
        node: Some(5),
        summary: String::from("old"),
        outcome: AuditOutcome::Allowed,
    };
    let mut rec = [0u8; 512];
    let (n, _) = encode_audit_chained(1, &old, &GENESIS_HASH, &mut rec).unwrap();
    assert_eq!(decode_audit(&rec[..n]), Some((1, old)));
}
