// SPDX-License-Identifier: MIT OR Apache-2.0
// **`KT-880b`** — host test cho TextField trong cây + Web boundary (protocol input/IME):
// raw key → preedit (không vào cây/`seq`/audit) → commit/replace một lần trên node
// `Role::TextField` bằng engine ViFastKey vendored (`ViFastKeyEngine`), ghi giá trị node qua
// `GuestDesktop::set_text_field_value` (gateway `SetValue`: lease/policy/audit/Upsert), và
// không double-compose (một Commit cho mỗi từ; replay action_id idempotent).
//
// Không `#[ignore]`, không nới kỳ vọng; không chứa bảng tiếng Việt nào — Telex/VNI lấy từ
// engine vendored (fixture KT-889: `tieengs`→`tiếng`, `Vieejt`→`Việt`).

use vifast_gateway_core::ime::{EngineContext, EngineUpdate, ImeEngine, ImeSession};
use vifast_gateway_core::{Gateway, Policy};
use vifast_ui_proto::input::{MAX_PREEDIT_BYTES, MAX_SURROUNDING_BYTES};
use vifast_ui_proto::{
    Action, ClientId, Envelope, Event, FieldKind, ImeMode, InputAction, InputEvent, InputSessionId,
    KeyCode, KeyPhase, Modifiers, NodeId, RawKey, RejectReason, Role, SessionOp, Surrounding,
    Value,
};
use vifast_uigw_guest::ime::{ImeService, ViFastKeyEngine};
use vifast_uigw_guest::{Actor, DesktopBackend, GuestDesktop};

type G = Gateway<DesktopBackend>;

fn env(action_id: u64, action: Action) -> Envelope {
    Envelope {
        action_id,
        expected_version: None,
        action,
    }
}

fn send(g: &mut G, client: ClientId, aid: u64, action: Action) -> Vec<Event> {
    g.handle_envelope(client, env(aid, action))
        .into_iter()
        .filter(|d| d.client == client)
        .map(|d| d.event)
        .collect()
}

fn text_field_node(g: &G) -> NodeId {
    g.tree()
        .iter()
        .find(|n| n.role == Role::TextField)
        .map(|n| n.id)
        .expect("DesktopBackend phải có node TextField (cửa sổ Text)")
}

fn field_value(g: &G, node: NodeId) -> String {
    match g.tree().get(node).map(|n| &n.value) {
        Some(Value::Text(t)) => t.clone(),
        _ => String::new(),
    }
}

fn input_events(events: &[Event]) -> Vec<InputEvent> {
    events
        .iter()
        .filter_map(|e| match e {
            Event::Input(i) => Some(i.clone()),
            _ => None,
        })
        .collect()
}

fn focus_session(events: &[Event]) -> InputSessionId {
    input_events(events)
        .into_iter()
        .find_map(|e| match e {
            InputEvent::Focus {
                session,
                field_kind,
                ..
            } => {
                assert_eq!(
                    field_kind,
                    FieldKind::Text,
                    "TextField phải là FieldKind::Text"
                );
                Some(session)
            }
            _ => None,
        })
        .expect("Focus phải phát InputEvent::Focus")
}

fn key_raw(
    g: &mut G,
    client: ClientId,
    node: NodeId,
    session: InputSessionId,
    key: KeyCode,
    aid: u64,
) -> Vec<Event> {
    send(
        g,
        client,
        aid,
        Action::Input(InputAction::RawKey(RawKey {
            node,
            session,
            key,
            modifiers: Modifiers::NONE,
            phase: KeyPhase::Press,
        })),
    )
}

fn setup(engine: Box<dyn ImeEngine>) -> (G, ClientId, NodeId) {
    let mut g: G = Gateway::new(DesktopBackend::new(), "kt880b", 100, Policy::new(1000));
    // KT-873: node TextField (cửa sổ Text) dựng bởi app Elm — backend trực tiếp phải gọi init_elm
    // (GuestDesktop::new() tự boot_elm; test này dùng Gateway thô để kiểm Web boundary).
    let _ = g.with_backend_and_tree(|backend, tree| backend.init_elm(tree));
    let (agent, _) = g.connect(Actor::Agent(1));
    let out = send(
        &mut g,
        agent,
        1,
        Action::Session(SessionOp::Attach { last_seq: None }),
    );
    assert!(out
        .iter()
        .any(|e| matches!(e, Event::Ack { action_id: 1, .. })));
    g.set_ime_engine(engine);
    let node = text_field_node(&g);
    let out = send(&mut g, agent, 2, Action::Session(SessionOp::RequestWrite));
    assert!(out
        .iter()
        .any(|e| matches!(e, Event::Lease { .. }) | matches!(e, Event::Ack { .. })));
    (g, agent, node)
}

#[test]
fn web_raw_key_preedit_commit_mot_lan_tren_textfield_engine_vifastkey() {
    let (mut g, agent, node) = setup(Box::new(ViFastKeyEngine));
    let value0 = field_value(&g, node);
    assert_eq!(value0, "ViFastOs");

    let ev = send(&mut g, agent, 10, Action::Focus { node });
    let session = focus_session(&ev);
    assert!(ev
        .iter()
        .any(|e| matches!(e, Event::Ack { action_id: 10, .. })));
    assert_eq!(
        g.input_focus(agent).map(|f| (f.node, f.field_kind)),
        Some((node, FieldKind::Text))
    );

    let ev = send(
        &mut g,
        agent,
        11,
        Action::Input(InputAction::ToggleIme {
            mode: ImeMode::Telex,
        }),
    );
    assert!(ev
        .iter()
        .any(|e| matches!(e, Event::Ack { action_id: 11, .. })));
    assert_eq!(g.ime_mode(agent), ImeMode::Telex);

    // Telex `tieengs`: preedit hiển thị dần; KHÔNG vào cây/seq/audit.
    let seq0 = g.seq();
    let audit0 = g.policy().audit_log().len();
    let keys = [
        (KeyCode::T, 20u64),
        (KeyCode::I, 21),
        (KeyCode::E, 22),
        (KeyCode::E, 23),
        (KeyCode::N, 24),
        (KeyCode::G, 25),
        (KeyCode::S, 26),
    ];
    let mut last_preedit = String::new();
    for (key, aid) in keys {
        let ev = key_raw(&mut g, agent, node, session, key, aid);
        let inp = input_events(&ev);
        assert!(
            inp.iter()
                .any(|e| matches!(e, InputEvent::Preedit { text, .. } if !text.is_empty())),
            "phím {key:?} phải sinh Preedit"
        );
        for e in &inp {
            if let InputEvent::Preedit {
                text, cursor, mode, ..
            } = e
            {
                assert_eq!(*mode, ImeMode::Telex);
                assert_eq!(*cursor as usize, text.chars().count());
                assert!(text.len() <= MAX_PREEDIT_BYTES);
                last_preedit = text.clone();
            }
        }
        assert_eq!(g.seq(), seq0, "preedit không vào seq");
        assert_eq!(g.policy().audit_log().len(), audit0, "preedit không audit");
        assert_eq!(field_value(&g, node), value0, "preedit không vào cây");
    }
    assert_eq!(last_preedit, "tiếng");
    assert_eq!(g.ime_preedit(agent).as_deref(), Some("tiếng"));

    // Space: chốt đúng MỘT Commit `tiếng` + PassThrough `" "`; gateway không tự sửa node.
    let ev = key_raw(&mut g, agent, node, session, KeyCode::SPACE, 27);
    let inp = input_events(&ev);
    assert!(ev
        .iter()
        .any(|e| matches!(e, Event::Ack { action_id: 27, .. })));
    assert_eq!(
        inp.iter()
            .filter(|e| matches!(e, InputEvent::Commit { .. }))
            .count(),
        1,
        "đúng một Commit cho một từ (không double-compose)"
    );
    assert!(inp.iter().any(|e| matches!(
        e,
        InputEvent::Commit { node: n, text, .. } if *n == node && text == "tiếng"
    )));
    assert!(inp.iter().any(|e| matches!(
        e,
        InputEvent::PassThrough { key, text, phase: KeyPhase::Press, .. }
            if *key == KeyCode::SPACE && text == " "
    )));
    assert!(inp
        .iter()
        .any(|e| matches!(e, InputEvent::PreeditClear { node: n, .. } if *n == node)));
    assert_eq!(g.ime_preedit(agent), None);
    assert_eq!(g.seq(), seq0, "gateway không tự sửa cây (contract KT-879)");
    assert_eq!(field_value(&g, node), value0);
    let audits = g.policy().audit_log();
    assert_eq!(audits.len(), audit0 + 1);
    assert_eq!(audits.last().unwrap().summary, "input_commit");
    assert!(
        !audits.last().unwrap().summary.contains("tiếng"),
        "audit không nội dung"
    );
    assert_eq!(g.input_counters().commits, 1);

    // Replay cùng action_id: idempotent, không commit lần hai (no double-compose).
    let ev = key_raw(&mut g, agent, node, session, KeyCode::SPACE, 27);
    assert!(input_events(&ev).is_empty());
    assert_eq!(g.input_counters().commits, 1);
    assert_eq!(g.policy().audit_log().len(), audit0 + 1);

    // Backspace trong preedit: xoá phím thô cuối rồi pass-through 0x08 khi hết preedit.
    let ev = key_raw(&mut g, agent, node, session, KeyCode::T, 28);
    assert!(input_events(&ev)
        .iter()
        .any(|e| matches!(e, InputEvent::Preedit { text, .. } if text == "t")));
    let ev = key_raw(&mut g, agent, node, session, KeyCode::BACKSPACE, 29);
    let inp = input_events(&ev);
    assert!(inp
        .iter()
        .any(|e| matches!(e, InputEvent::PreeditClear { node: n, .. } if *n == node)));
    // Không còn preedit ⇒ Backspace pass-through 0x08 cho target (field tự xoá `char` cuối).
    let ev = key_raw(&mut g, agent, node, session, KeyCode::BACKSPACE, 30);
    let inp = input_events(&ev);
    assert!(inp.iter().any(|e| matches!(
        e,
        InputEvent::PassThrough { key, text, .. } if *key == KeyCode::BACKSPACE && text == "\u{8}"
    )));
}

#[test]
fn web_password_url_number_khong_compose_tren_textfield() {
    let (mut g, agent, node) = setup(Box::new(ViFastKeyEngine));
    let seq0 = g.seq();
    for (i, kind) in [FieldKind::Password, FieldKind::Url, FieldKind::Number]
        .into_iter()
        .enumerate()
    {
        let base = 10 + 10 * i as u64;
        assert!(g.set_field_kind(node, kind));
        let ev = send(&mut g, agent, base, Action::Focus { node });
        let session = input_events(&ev)
            .into_iter()
            .find_map(|e| match e {
                InputEvent::Focus {
                    session,
                    field_kind,
                    ..
                } => {
                    assert_eq!(field_kind, kind);
                    Some(session)
                }
                _ => None,
            })
            .expect("focus");
        send(
            &mut g,
            agent,
            base + 1,
            Action::Input(InputAction::ToggleIme {
                mode: ImeMode::Telex,
            }),
        );
        let value0 = field_value(&g, node);
        let ev = key_raw(&mut g, agent, node, session, KeyCode::A, base + 2);
        let inp = input_events(&ev);
        assert!(
            !inp.iter().any(|e| matches!(
                e,
                InputEvent::Preedit { .. } | InputEvent::Commit { .. } | InputEvent::Replace { .. }
            )),
            "{kind:?} không được preedit/commit/replace"
        );
        assert!(inp.iter().any(|e| matches!(
            e,
            InputEvent::PassThrough { text, .. } if text == "a"
        )));
        assert_eq!(field_value(&g, node), value0);
        assert_eq!(g.seq(), seq0);
        assert_eq!(g.input_counters().commits, 0);
        // Blur trước field kind kế.
        send(&mut g, agent, base + 3, Action::Input(InputAction::Blur));
    }
}

#[test]
fn textfield_replace_theo_surrounding_hop_dong() {
    struct ReplaceEngine;
    struct Session;
    impl ImeEngine for ReplaceEngine {
        fn spawn(&self, _mode: ImeMode) -> Box<dyn ImeSession> {
            Box::new(Session)
        }
        fn name(&self) -> &'static str {
            "replace-test"
        }
    }
    impl ImeSession for Session {
        fn push(&mut self, _ch: char, ctx: &EngineContext<'_>) -> EngineUpdate {
            let n = ctx.surrounding.map(|s| s.chars().count()).unwrap_or(0) as u32;
            EngineUpdate::Replace {
                start: 0,
                end: n,
                text: String::from("thay"),
            }
        }
        fn backspace(&mut self, _ctx: &EngineContext<'_>) -> EngineUpdate {
            EngineUpdate::Ignore
        }
        fn finish(&mut self) -> Option<String> {
            None
        }
        fn cancel(&mut self) {}
    }

    let (mut g, agent, node) = setup(Box::new(ReplaceEngine));
    let ev = send(&mut g, agent, 10, Action::Focus { node });
    let session = focus_session(&ev);
    send(
        &mut g,
        agent,
        11,
        Action::Input(InputAction::ToggleIme { mode: ImeMode::Vni }),
    );
    let text = "ab";
    assert!(text.len() <= MAX_SURROUNDING_BYTES);
    let ev = send(
        &mut g,
        agent,
        12,
        Action::Input(InputAction::Surrounding(Surrounding {
            node,
            session,
            cursor: 2,
            text: String::from(text),
        })),
    );
    assert!(ev
        .iter()
        .any(|e| matches!(e, Event::Ack { action_id: 12, .. })));
    let ev = key_raw(&mut g, agent, node, session, KeyCode::X, 13);
    let inp = input_events(&ev);
    assert_eq!(
        inp.iter()
            .filter(|e| matches!(e, InputEvent::Replace { .. }))
            .count(),
        1
    );
    assert!(inp.iter().any(|e| matches!(
        e,
        InputEvent::Replace { node: n, start: 0, end: 2, text: t, .. }
            if *n == node && t == "thay"
    )));
    assert_eq!(g.input_counters().replaces, 1);
    let audits = g.policy().audit_log();
    assert_eq!(audits.last().unwrap().summary, "input_replace");
    assert!(!audits.last().unwrap().summary.contains("thay"));

    // Surrounding ngoài biên bị từ chối có tên, không nội dung.
    let ev = send(
        &mut g,
        agent,
        14,
        Action::Input(InputAction::Surrounding(Surrounding {
            node,
            session,
            cursor: 99,
            text: String::from("ab"),
        })),
    );
    assert!(ev.iter().any(|e| matches!(
        e,
        Event::Rejected { action_id: 14, reason: RejectReason::Input(code) } if code == "surrounding_bad_cursor"
    )));
}

#[test]
fn guest_set_text_field_value_ghi_node_qua_gateway_setvalue() {
    let mut d = GuestDesktop::new();
    let node = d
        .tree()
        .iter()
        .find(|n| n.role == Role::TextField)
        .map(|n| n.id)
        .expect("TextField node");
    let terminal = d
        .tree()
        .iter()
        .find(|n| n.role == Role::Terminal)
        .map(|n| n.id)
        .expect("Terminal node");
    let audit0 = d.audit_len();
    assert!(!d.set_text_field_value(terminal, "x"), "chỉ TextField");
    // Commit native/Web đã chốt: `ViFastOs` + `tiếng` (7 B) ghi một lần qua SetValue.
    let value = "ViFastOstiếng";
    let seq0 = d.seq();
    assert!(d.set_text_field_value(node, value));
    assert!(
        d.seq() > seq0,
        "SetValue là mutation có seq (kèm Lease nếu Local chưa giữ)"
    );
    assert!(
        d.audit_len() > audit0,
        "SetValue có audit Allowed (kèm RequestWrite nếu chưa giữ lease)"
    );
    let seq1 = d.seq();
    let last = d.audit_log().last().expect("audit");
    assert!(!last.summary.contains("tiếng"), "audit không nội dung");
    let got = match d.tree().get(node).map(|n| &n.value) {
        Some(Value::Text(t)) => t.clone(),
        _ => panic!("TextField value phải là Text"),
    };
    assert_eq!(got, value);
    // Backspace/ASCII ngoài preedit: xoá `g` rồi thêm ` ` + `V`.
    let mut next = got;
    next.pop();
    next.push(' ');
    next.push('V');
    assert!(d.set_text_field_value(node, &next));
    assert_eq!(d.seq(), seq1 + 1, "lần ghi sau một mutation SetValue");
    let got = match d.tree().get(node).map(|n| &n.value) {
        Some(Value::Text(t)) => t.clone(),
        _ => panic!("TextField value phải là Text"),
    };
    assert_eq!(got, "ViFastOstiến V");
}

#[test]
fn ime_service_text_field_telex_va_cancel_khi_doi_field() {
    // Đường native (`desktop_ime.rs`): ImeService với FieldKind::Text.
    let mut s = ImeService::new(ViFastKeyEngine);
    assert!(s.set_field(FieldKind::Text));
    assert!(s.set_mode(ImeMode::Telex));
    for key in [
        KeyCode::T,
        KeyCode::I,
        KeyCode::E,
        KeyCode::E,
        KeyCode::N,
        KeyCode::G,
        KeyCode::S,
    ] {
        let d = s.on_key(key, KeyPhase::Press);
        assert!(!d.pass, "phím chữ được compose");
    }
    assert_eq!(s.preedit(), "tiếng");
    // Space: chốt từ + pass space cho TextField.
    let d = s.on_key(KeyCode::SPACE, KeyPhase::Press);
    assert!(d.pass);
    assert_eq!(s.take_commit().as_deref(), Some("tiếng"));
    assert_eq!(s.take_commit(), None);
    assert_eq!(s.preedit(), "");
    assert_eq!(s.commits(), 1);
    // Đổi field (Text → None) huỷ preedit, không commit phần dở.
    for key in [KeyCode::V, KeyCode::I, KeyCode::E] {
        let _ = s.on_key(key, KeyPhase::Press);
    }
    assert!(!s.preedit().is_empty());
    assert!(s.set_field(FieldKind::None));
    assert_eq!(s.preedit(), "");
    assert_eq!(s.take_commit(), None);
    // Field không compose: phím pass, không preedit/commit.
    let d = s.on_key(KeyCode::A, KeyPhase::Press);
    assert!(d.pass);
    assert_eq!(s.preedit(), "");
}
