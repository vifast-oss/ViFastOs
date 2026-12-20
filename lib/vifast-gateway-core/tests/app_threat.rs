// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-870`** — host test threat/Confirm/Invoke/pending/audit fail-closed cho app bridge:
//! app không là client, không Confirm, không đọc/ghi ngoài subtree; ActionDone giả bị chặn;
//! pending Invoke có biên + timeout; Confirm cho node app chỉ Local duyệt và bị huỷ khi app chết;
//! audit sink lỗi ⇒ fail-closed; sự kiện Focus/Commit/Surrounding chỉ tới app sở hữu.

mod support;

use support::*;
use vifast_gateway_core::{
    ActorScope, AppRejectCode as Code, AuditEntry, AuditOutcome, AuditSinkError, Decision, Policy,
};
use vifast_ui_proto::appbr::{
    decode_app_request, encode_app_request, AppEvent, AppManifest, AppRequest, APP_SURROUNDING_MAX,
};
use vifast_ui_proto::{
    Action, Actor, Envelope, Event, FieldKind, ImeMode, InputAction, KeyCode, KeyPhase, Modifiers,
    RawKey, RejectReason, Role, SessionOp, Value,
};

fn second_manifest() -> AppManifest {
    AppManifest {
        app_id: String::from("other"),
        title: String::from("Other"),
        entry: String::from("other.elf"),
        ..manifest()
    }
}

fn raw(node: u32, session: u64, key: KeyCode) -> RawKey {
    RawKey {
        node,
        session: vifast_ui_proto::InputSessionId(session as u32),
        key,
        modifiers: Modifiers::NONE,
        phase: KeyPhase::Press,
    }
}

fn send_raw(g: &mut G, client: u32, aid: u64, node: u32, session: u64, key: KeyCode) -> Vec<Event> {
    send(
        g,
        client,
        aid,
        Action::Input(InputAction::RawKey(raw(node, session, key))),
    )
}

fn req_write(g: &mut G, client: u32, aid: u64) {
    let out = send(g, client, aid, Action::Session(SessionOp::RequestWrite));
    assert!(has_ack(&out, aid));
}

fn release_write(g: &mut G, client: u32, aid: u64) {
    let out = send(g, client, aid, Action::Session(SessionOp::ReleaseWrite));
    assert!(has_ack(&out, aid));
}

#[test]
fn action_done_pending_va_dedupe_msg_id_va_gioi_han() {
    let mut g = gw();
    let local = attach(&mut g, Actor::Local);
    let agent = attach(&mut g, Actor::Agent(2));
    g.policy_mut()
        .set_scope(Actor::Agent(2), ActorScope::remote_control());
    let grant = register(&mut g, 1).0;
    let base = grant.id_base;
    let button = base + 1;
    let (res, _) = g.app_patch(
        1,
        1,
        vec![vifast_ui_proto::appbr::AppOp::Upsert {
            node: vifast_ui_proto::appbr::AppNode {
                actions: vec![String::from("go")],
                ..node(button, Some(base), Role::Button)
            },
            expected_version: None,
        }],
    );
    assert!(res.is_ok());
    let _ = local;
    let _ = g.take_app_events(1); // xả echo register/patch
    req_write(&mut g, agent, 2);
    // Invoke thường: pending + AppEvent::Invoke, chưa trả Ack cho client.
    let out = send(
        &mut g,
        agent,
        5,
        Action::Invoke {
            node: button,
            name: String::from("go"),
            arg: Value::None,
        },
    );
    assert!(out.is_empty());
    let evs = g.take_app_events(1);
    assert!(
        matches!(&evs[..], [AppEvent::Invoke { action_id: 1, .. }]),
        "{evs:?}"
    );
    // ActionDone id lạ ⇒ Rejected UnknownPending; client không nhận Ack giả; pending giữ nguyên.
    let (res, out) = g.app_action_done(1, 2, true);
    assert_eq!(res, Err(Code::UnknownPending));
    assert!(out.is_empty());
    assert_eq!(
        last_audit(&g).outcome,
        AuditOutcome::Rejected("app_unknown_pending")
    );
    // ActionDone đúng ⇒ Ack client action_id=5 + audit Allowed (actor Agent, node app).
    let (res, out) = g.app_action_done(1, 1, true);
    assert_eq!(res, Ok(()));
    assert!(out
        .iter()
        .any(|d| d.client == agent && matches!(d.event, Event::Ack { action_id: 5, .. })));
    let a = last_audit(&g);
    assert_eq!(a.actor, Actor::Agent(2));
    assert_eq!(a.node, Some(button));
    assert_eq!(a.outcome, AuditOutcome::Allowed);
    // Dùng lại invoke_id ⇒ UnknownPending, không Ack lần 2.
    let (res, out) = g.app_action_done(1, 1, true);
    assert_eq!(res, Err(Code::UnknownPending));
    assert!(out.is_empty());
    // Dedupe action_id=5 của client: gửi lại ⇒ trả cache Ack, không tạo pending/event mới.
    let out = send(
        &mut g,
        agent,
        5,
        Action::Invoke {
            node: button,
            name: String::from("go"),
            arg: Value::None,
        },
    );
    assert!(out
        .iter()
        .any(|e| matches!(e, Event::Ack { action_id: 5, .. })));
    assert!(
        g.take_app_events(1).is_empty(),
        "dedupe không tạo pending thứ 2"
    );

    // App báo thất bại ⇒ client nhận Rejected(App("app_rejected")) + audit.
    let out = send(
        &mut g,
        agent,
        6,
        Action::Invoke {
            node: button,
            name: String::from("go"),
            arg: Value::None,
        },
    );
    assert!(out.is_empty());
    let evs = g.take_app_events(1);
    let invoke_id = match &evs[..] {
        [AppEvent::Invoke { action_id, .. }] => *action_id,
        other => panic!("{other:?}"),
    };
    assert_eq!(invoke_id, 2);
    let (res, out) = g.app_action_done(1, invoke_id, false);
    assert_eq!(res, Ok(()));
    assert!(out.iter().any(|d| d.client == agent
        && matches!(&d.event, Event::Rejected { action_id: 6, reason: RejectReason::App(s) } if s == "app_rejected")));
    assert_eq!(
        last_audit(&g).outcome,
        AuditOutcome::Rejected("app_rejected")
    );

    // Pending tối đa 8: 8 Invoke kế chờ; cái thứ 9 bị Rejected(App("busy")) ngay + audit app_busy.
    for i in 7..15u64 {
        let out = send(
            &mut g,
            agent,
            i,
            Action::Invoke {
                node: button,
                name: String::from("go"),
                arg: Value::None,
            },
        );
        assert!(out.is_empty(), "pending {i}");
    }
    let out = send(
        &mut g,
        agent,
        15,
        Action::Invoke {
            node: button,
            name: String::from("go"),
            arg: Value::None,
        },
    );
    assert!(out.iter().any(|e| matches!(e, Event::Rejected { action_id: 15, reason: RejectReason::App(s) } if s == "busy")));
    assert_eq!(last_audit(&g).outcome, AuditOutcome::Rejected("app_busy"));
    // Pending timeout 50 tick: heartbeat giữ app sống; 8 pending tạo ở tick 0 hết hạn ở tick 50
    // ⇒ client nhận Rejected(App("app_timeout")) + audit `app_action_timeout`.
    let _ticks = g.tick(20);
    assert_eq!(g.app_heartbeat(1, 20), Ok(()));
    let out = g.tick(50);
    let agent_rej = out.iter().filter(|d| {
        d.client == agent
            && matches!(&d.event, Event::Rejected { reason: RejectReason::App(s), .. } if s == "app_timeout")
    }).count();
    assert_eq!(agent_rej, 8, "8 pending tick 0 hết hạn: {out:?}");
    assert_eq!(g.app_live(), 1, "app còn sống do heartbeat");
    assert!(g
        .policy()
        .audit_log()
        .iter()
        .any(|e| e.outcome == AuditOutcome::Rejected("app_action_timeout")));
    // Pending mới tạo ở tick 50, heartbeat giữ app sống tới tick 100 ⇒ pending cũng hết hạn.
    let out = send(
        &mut g,
        agent,
        30,
        Action::Invoke {
            node: button,
            name: String::from("go"),
            arg: Value::None,
        },
    );
    assert!(out.is_empty());
    assert_eq!(g.app_heartbeat(1, 21), Ok(()));
    let _ticks = g.tick(70);
    assert_eq!(g.app_heartbeat(1, 22), Ok(()));
    let out = g.tick(100);
    assert!(out.iter().any(|d| d.client == agent
        && matches!(&d.event, Event::Rejected { action_id: 30, reason: RejectReason::App(s) } if s == "app_timeout")), "{out:?}");
    assert_eq!(g.app_live(), 1);
    // Dedupe msg_id: patch cùng msg_id=7 lần 2 trả cache, không áp lại.
    let (res, _) = g.app_patch(1, 7, vec![upsert_new(base + 2, base, Role::Label)]);
    assert!(res.is_ok());
    let seq1 = g.seq();
    let (res, out) = g.app_patch(1, 7, vec![upsert_new(base + 3, base, Role::Label)]);
    let cached = res.expect("cached patched");
    assert_eq!(cached.msg_id, 7);
    assert_eq!(cached.seq, seq1, "trả lại kết quả cũ, không áp lại");
    assert!(out.is_empty());
    assert_eq!(g.seq(), seq1);
    assert!(g.tree().get(base + 3).is_none());
    // Dedupe bounded: >16 msg_id khác ⇒ msg_id 7 bị đẩy khỏi cache (gửi lại không trả cache cũ).
    let mut v: u64 = 0;
    for m in 100..120u64 {
        let expected = if m == 100 {
            assert!(g.tree().get(base + 4).is_none());
            None
        } else {
            Some(v)
        };
        let (r, _) = g.app_patch(
            1,
            m,
            vec![vifast_ui_proto::appbr::AppOp::Upsert {
                node: vifast_ui_proto::appbr::AppNode {
                    label: Some(format!("m{m}")),
                    ..node(base + 4, Some(base), Role::Label)
                },
                expected_version: expected,
            }],
        );
        assert!(r.is_ok(), "m={m}: {r:?}");
        v = if m == 100 { 1 } else { v + 1 };
    }
    let seq2 = g.seq();
    let (r, _) = g.app_patch(1, 7, vec![upsert_new(base + 4, base, Role::Label)]);
    assert_eq!(
        r,
        Err(Code::VersionMismatch { current: v }),
        "msg_id 7 đã bị đẩy khỏi dedupe"
    );
    assert_eq!(g.seq(), seq2);
    assert_eq!(g.tree().check_invariants(), Ok(()));
}

#[test]
fn confirm_cua_node_app_chi_local_duyet_va_bi_huy_khi_app_chet() {
    let mut g = gw();
    let local = attach(&mut g, Actor::Local);
    let agent = attach(&mut g, Actor::Agent(2));
    let weak = attach(&mut g, Actor::Agent(3)); // Agent chưa có scope
    g.policy_mut()
        .set_scope(Actor::Agent(2), ActorScope::remote_control());
    let grant = register(&mut g, 1).0;
    let base = grant.id_base;
    let button = base + 1;
    let (res, _) = g.app_patch(
        1,
        1,
        vec![vifast_ui_proto::appbr::AppOp::Upsert {
            node: vifast_ui_proto::appbr::AppNode {
                actions: vec![String::from("delete")],
                ..node(button, Some(base), Role::Button)
            },
            expected_version: None,
        }],
    );
    assert!(res.is_ok());
    let _ = g.take_app_events(1); // xả echo register/patch
                                  // Agent không scope: Invoke bị Deny (không tới app).
    req_write(&mut g, weak, 2);
    let out = send(
        &mut g,
        weak,
        3,
        Action::Invoke {
            node: button,
            name: String::from("delete"),
            arg: Value::None,
        },
    );
    assert!(out.iter().any(|e| matches!(
        e,
        Event::Rejected {
            action_id: 3,
            reason: RejectReason::Forbidden
        }
    )));
    assert!(g.take_app_events(1).is_empty());
    // Agent scope remote_control: Invoke destructive ⇒ NeedsConfirmation, ticket chờ Local.
    release_write(&mut g, weak, 4);
    req_write(&mut g, agent, 2);
    let out = send(
        &mut g,
        agent,
        5,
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
                action_id: 5,
                reason: RejectReason::NeedsConfirmation { ticket },
            } => Some(*ticket),
            _ => None,
        })
        .expect("NeedsConfirmation");
    // Local nhận ConfirmRequest; app không nhận gì và không có đường Confirm.
    assert!(g.has_pending_confirm(ticket));
    assert!(g.take_app_events(1).is_empty(), "app không thấy Confirm");
    // App gửi ActionDone giả ⇒ UnknownPending; ticket còn nguyên, node chưa đổi.
    assert_eq!(
        g.app_action_done(1, 77, true),
        (Err(Code::UnknownPending), Vec::new())
    );
    assert!(g.has_pending_confirm(ticket));
    assert_eq!(g.tree().get(button).unwrap().version, 1);
    // Byte Envelope Confirm qua decoder app bridge ⇒ BadMessage (không có đường vào).
    let env_bytes = vifast_ui_proto::encode_envelope(&Envelope {
        action_id: 1,
        expected_version: None,
        action: Action::Session(SessionOp::Confirm {
            ticket,
            approve: true,
        }),
    });
    assert!(decode_app_request(&env_bytes).is_err());
    // Local approve ⇒ ticket tiêu thụ; action chuyển app (AppEvent::Invoke id nội bộ); client chưa Ack.
    let out = send(
        &mut g,
        local,
        10,
        Action::Session(SessionOp::Confirm {
            ticket,
            approve: true,
        }),
    );
    assert!(has_ack(&out, 10));
    assert!(!g.has_pending_confirm(ticket));
    let evs = g.take_app_events(1);
    let invoke_id = match &evs[..] {
        [AppEvent::Invoke {
            action_id,
            node,
            name,
            ..
        }] => {
            assert_eq!(*node, button);
            assert_eq!(name, "delete");
            *action_id
        }
        other => panic!("mong đợi Invoke: {other:?}"),
    };
    let (res, out) = g.app_action_done(1, invoke_id, true);
    assert_eq!(res, Ok(()));
    assert!(out
        .iter()
        .any(|d| d.client == agent && matches!(d.event, Event::Ack { action_id: 5, .. })));
    let a = last_audit(&g);
    assert_eq!(
        a.outcome,
        AuditOutcome::Confirmed(ticket),
        "Local confirm được audit"
    );
    // Local từ chối: Agent nhận Denied; app không nhận event nào.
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
    let ticket2 = out
        .iter()
        .find_map(|e| match e {
            Event::Rejected {
                action_id: 11,
                reason: RejectReason::NeedsConfirmation { ticket },
            } => Some(*ticket),
            _ => None,
        })
        .unwrap();
    let out = send(
        &mut g,
        local,
        12,
        Action::Session(SessionOp::Confirm {
            ticket: ticket2,
            approve: false,
        }),
    );
    assert!(has_ack(&out, 12));
    assert!(out.iter().any(|e| matches!(
        e,
        Event::Rejected {
            action_id: 11,
            reason: RejectReason::Denied
        }
    )));
    assert!(g.take_app_events(1).is_empty());
    assert!(g
        .policy()
        .audit_log()
        .iter()
        .any(|e| e.outcome == AuditOutcome::ConfirmDenied(ticket2)));
    // App chết khi ticket đang chờ ⇒ ticket bị huỷ, Agent nhận Rejected, audit confirm_cancelled.
    let out = send(
        &mut g,
        agent,
        13,
        Action::Invoke {
            node: button,
            name: String::from("delete"),
            arg: Value::None,
        },
    );
    let ticket3 = out
        .iter()
        .find_map(|e| match e {
            Event::Rejected {
                action_id: 13,
                reason: RejectReason::NeedsConfirmation { ticket },
            } => Some(*ticket),
            _ => None,
        })
        .unwrap();
    let (res, out) = g.app_close(1, 2);
    assert_eq!(res, Ok(()));
    assert!(out
        .iter()
        .any(|d| d.client == agent && matches!(d.event, Event::Rejected { action_id: 13, .. })));
    assert!(!g.has_pending_confirm(ticket3));
    assert!(g
        .policy()
        .audit_log()
        .iter()
        .any(|e| e.outcome == AuditOutcome::Rejected("confirm_cancelled")));
    let out = send(
        &mut g,
        local,
        14,
        Action::Session(SessionOp::Confirm {
            ticket: ticket3,
            approve: true,
        }),
    );
    assert!(out
        .iter()
        .any(|e| matches!(e, Event::Rejected { action_id: 14, .. })));
    let _ = weak;
}

#[test]
fn focus_commit_surrounding_chi_toi_app_so_huu() {
    let mut g = gw();
    g.set_ime_engine(Box::new(MarkerEngine));
    g.set_app_max_instances(2);
    let local = attach(&mut g, Actor::Local);
    req_write(&mut g, local, 2);
    let a = g.app_register(1, manifest()).0.expect("app A");
    let b = g.app_register(2, second_manifest()).0.expect("app B");
    let (res, _) = g.app_patch(
        1,
        1,
        vec![upsert_new(a.id_base + 1, a.id_base, Role::TextField)],
    );
    assert!(res.is_ok());
    let (res, _) = g.app_patch(
        2,
        1,
        vec![upsert_new(b.id_base + 1, b.id_base, Role::TextField)],
    );
    assert!(res.is_ok());
    let _ = g.take_app_events(1); // xả echo register/patch của A và B
    let _ = g.take_app_events(2);
    let tf_a = a.id_base + 1;
    let tf_b = b.id_base + 1;
    // Focus node hệ thống (Window) ⇒ không app nào nhận Focus.
    let sys_win = g.backend().window;
    let out = send(&mut g, local, 10, Action::Focus { node: sys_win });
    assert!(has_ack(&out, 10));
    assert!(g.take_app_events(1).is_empty());
    assert!(g.take_app_events(2).is_empty());
    // Focus TextField của A ⇒ chỉ A nhận Focus{session,node,field_kind=Text}.
    let out = send(&mut g, local, 11, Action::Focus { node: tf_a });
    assert!(has_ack(&out, 11));
    let evs_a = g.take_app_events(1);
    let session = match &evs_a[..] {
        [AppEvent::Focus {
            session,
            node,
            field_kind,
        }] => {
            assert_eq!(*node, tf_a);
            assert_eq!(*field_kind, FieldKind::Text);
            *session
        }
        other => panic!("mong đợi Focus: {other:?}"),
    };
    assert!(g.take_app_events(2).is_empty(), "B không nhận Focus của A");
    // Bật IME + raw key 'a' ⇒ preedit; app không nhận Preedit; cây không đổi.
    let seq_pre = g.seq();
    let out = send(
        &mut g,
        local,
        12,
        Action::Input(InputAction::ToggleIme {
            mode: ImeMode::Telex,
        }),
    );
    assert!(has_ack(&out, 12));
    let out = send_raw(&mut g, local, 13, tf_a, session, KeyCode::A);
    assert!(has_ack(&out, 13));
    assert_eq!(g.ime_preedit(local).as_deref(), Some("<a>"));
    assert_eq!(g.seq(), seq_pre);
    assert!(g.take_app_events(1).is_empty(), "preedit không gửi app");
    // Surrounding chỉ chấp nhận từ app sở hữu, đúng session/node, ≤64 B.
    assert_eq!(
        g.app_surrounding(1, session, tf_a, 0, String::from("xin chào")),
        Ok(())
    );
    assert_eq!(
        g.app_surrounding(2, session, tf_a, 0, String::from("x")),
        Err(Code::NotFocused)
    );
    assert_eq!(
        g.app_surrounding(2, session, tf_b, 0, String::from("x")),
        Err(Code::NotFocused)
    );
    assert_eq!(
        g.app_surrounding(1, session + 1, tf_a, 0, String::from("x")),
        Err(Code::NotFocused)
    );
    assert_eq!(
        g.app_surrounding(1, session, tf_a, 0, "x".repeat(APP_SURROUNDING_MAX + 1)),
        Err(Code::TooLarge)
    );
    // Enter chốt preedit ⇒ gateway phát InputEvent::Commit cho client + AppEvent::Commit cho A;
    // gateway KHÔNG tự sửa value node (app phải patch lại).
    let out = send_raw(&mut g, local, 14, tf_a, session, KeyCode::ENTER);
    assert!(has_ack(&out, 14));
    assert!(out.iter().any(|e| matches!(e, Event::Input(vifast_ui_proto::InputEvent::Commit { node, .. }) if *node == tf_a)));
    let evs_a = g.take_app_events(1);
    assert!(evs_a.iter().any(|e| matches!(e, AppEvent::Commit { session: s, node, .. } if *s == session && *node == tf_a)), "{evs_a:?}");
    assert!(g.take_app_events(2).is_empty());
    assert_eq!(
        g.tree().get(tf_a).unwrap().value,
        Value::None,
        "gateway không tự sửa value app"
    );
    // App A patch value phản chiếu ⇒ client nhận Upsert value mới một lần; B không nhận gì.
    let (res, out) = g.app_patch(
        1,
        2,
        vec![vifast_ui_proto::appbr::AppOp::Upsert {
            node: vifast_ui_proto::appbr::AppNode {
                value: Value::Text(String::from("[raw]")),
                ..node(tf_a, Some(a.id_base), Role::TextField)
            },
            expected_version: Some(1),
        }],
    );
    assert!(res.is_ok());
    assert!(out.iter().any(|d| d.client == local && matches!(&d.event, Event::Upsert { node, .. } if node.id == tf_a && node.value == Value::Text(String::from("[raw]")))));
    assert!(g.take_app_events(2).is_empty());
    // Đổi focus sang B ⇒ A nhận Blur, B nhận Focus; app A không nhận gì của B.
    let out = send(&mut g, local, 15, Action::Focus { node: tf_b });
    assert!(has_ack(&out, 15));
    let evs_a = g.take_app_events(1);
    assert!(
        evs_a
            .iter()
            .any(|e| matches!(e, AppEvent::Blur { session: s } if *s == session)),
        "{evs_a:?}"
    );
    let evs_b = g.take_app_events(2);
    assert!(
        evs_b
            .iter()
            .any(|e| matches!(e, AppEvent::Focus { node, .. } if *node == tf_b)),
        "{evs_b:?}"
    );
    assert_eq!(g.tree().check_invariants(), Ok(()));
}

#[test]
fn audit_sink_loi_thi_patch_khong_ap_va_register_fail_closed() {
    let mut g = gw();
    let grant = register(&mut g, 1).0;
    let base = grant.id_base;
    let (res, _) = g.app_patch(1, 1, vec![upsert_new(base + 1, base, Role::Label)]);
    assert!(res.is_ok());
    let version = g.tree().get(base + 1).unwrap().version;
    let seq0 = g.seq();
    g.set_audit_sink(Box::new(|_e: &AuditEntry| Err(AuditSinkError("disk-full"))));
    let (res, out) = g.app_patch(
        1,
        2,
        vec![vifast_ui_proto::appbr::AppOp::Upsert {
            node: vifast_ui_proto::appbr::AppNode {
                label: Some(String::from("secret-label")),
                ..node(base + 1, Some(base), Role::Label)
            },
            expected_version: Some(version),
        }],
    );
    assert_eq!(res, Err(Code::Forbidden));
    assert!(out.is_empty());
    assert_eq!(
        g.tree().get(base + 1).unwrap().version,
        version,
        "audit lỗi ⇒ không áp"
    );
    assert_eq!(g.tree().get(base + 1).unwrap().label.as_deref(), Some("n6"));
    assert_eq!(g.seq(), seq0);
    assert!(g.policy().audit_read_only().is_some());
    // Register mới với sink lỗi cũng fail-closed: không cấp root/instance.
    let mut g2 = gw();
    g2.set_audit_sink(Box::new(|_e: &AuditEntry| Err(AuditSinkError("disk-full"))));
    let nodes = g2.tree().len();
    let (res, _) = g2.app_register(1, manifest());
    assert_eq!(res, Err(Code::Forbidden));
    assert_eq!(g2.tree().len(), nodes);
    assert_eq!(g2.app_live(), 0);
    assert_eq!(g2.tree().check_invariants(), Ok(()));
}

#[test]
fn app_khong_the_tu_tao_confirm_hay_goi_action_he_thong_qua_protocol() {
    // Mọi byte Envelope/Action hệ thống qua decoder app bridge đều bị từ chối.
    let mut g = gw();
    let _local = attach(&mut g, Actor::Local);
    let grant = register(&mut g, 1).0;
    let button = grant.id_base + 1;
    let (res, _) = g.app_patch(
        1,
        1,
        vec![vifast_ui_proto::appbr::AppOp::Upsert {
            node: vifast_ui_proto::appbr::AppNode {
                actions: vec![String::from("delete")],
                ..node(button, Some(grant.id_base), Role::Button)
            },
            expected_version: None,
        }],
    );
    assert!(res.is_ok());
    // Không tồn tại AppRequest::Confirm/SetValue/Invoke/Focus/Commit: byte Envelope hợp lệ ⇒ Err.
    let envs = [
        Action::Invoke {
            node: grant.id_base,
            name: String::from("go"),
            arg: Value::None,
        },
        Action::SetValue {
            node: button,
            value: Value::Text(String::from("x")),
        },
        Action::Session(SessionOp::Confirm {
            ticket: 1,
            approve: true,
        }),
        Action::Session(SessionOp::RequestWrite),
        Action::Session(SessionOp::Attach { last_seq: None }),
    ];
    for action in envs {
        let bytes = vifast_ui_proto::encode_envelope(&Envelope {
            action_id: 42,
            expected_version: None,
            action,
        });
        assert!(decode_app_request(&bytes).is_err());
    }
    // Policy coi Actor::App là không có quyền với mọi role/action hệ thống.
    let p = Policy::new(120);
    for (role, name) in [
        (Role::Button, "delete"),
        (Role::Button, "go"),
        (Role::Terminal, "run"),
        (Role::Window, "close"),
    ] {
        assert_eq!(
            p.evaluate(
                Actor::App(1),
                role,
                &Action::Invoke {
                    node: 1,
                    name: String::from(name),
                    arg: Value::None
                }
            ),
            Decision::Deny
        );
    }
    assert!(!p.can_request_write(Actor::App(1)));
    assert!(!p.can_resize(Actor::App(1)));
    // Request hợp lệ encode/decode roundtrip qua codec thật (không dùng decode_envelope).
    let req = AppRequest::Heartbeat { msg_id: 5 };
    assert_eq!(decode_app_request(&encode_app_request(&req)), Ok(req));
    let _ = (FieldKind::Text, Role::Button);
}
