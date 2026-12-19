// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-879** — host test hợp đồng input/IME ở tầng `Gateway` (chưa nối Terminal/Editor/termsrv).
//!
//! Trên mã trước KT-879 tệp này **không biên dịch** (chưa có `Action::Input`, `InputAction`,
//! `InputEvent`, `FieldKind`, `ImeEngine`/`ImeSession`, `Gateway::set_ime_engine`/`set_field_kind`/
//! `input_counters`/`input_focus`/`ime_preedit`/`ime_mode`, `InputHub`) — vế đỏ-trước `D2-05`.
//!
//! Khoá hành vi:
//!  - Focus do gateway xác thực; `field_kind` lấy từ metadata gateway (client không ghi đè);
//!  - raw key đi trước ASCII; `Password`/`Url`/`Number` không compose (không gọi engine, không preedit);
//!  - Preedit không vào cây/`seq`/audit; Commit/Replace không chứa nội dung trong audit;
//!  - focus đổi / node bị xoá / blur / tắt IME ⇒ huỷ preedit, không commit phần dở;
//!  - Commit/Replace một lần, idempotent theo `action_id`; Replace kiểm biên theo char + surrounding;
//!  - burst key không mất; hàng đợi có biên + lỗi có tên + đếm; keycode lạ không bị đoán;
//!  - engine là **port** (`ImeEngine`/`ImeSession`); test cắm engine giả, không kéo ViFastKey.

use vifast_gateway_core::{
    AppBackend, AuditOutcome, EngineContext, EngineUpdate, Gateway, ImeEngine, ImeSession,
    InputCounters, InputFocus, InputHub, InputReject, NoEngine, Policy, TreeStore,
    MAX_PENDING_KEYS, MAX_PREEDIT_CHARS,
};
use vifast_ui_proto::{
    Action, Actor, ClientId, Envelope, Event, FieldKind, ImeMode, InputAction, InputEvent,
    InputSessionId, KeyCode, KeyPhase, Modifiers, NodeId, RawKey, RejectReason, Role, SessionOp,
    Surrounding, Value,
};

/// Backend tối thiểu: cây có đủ loại field; `Invoke "remove"` xoá node để test mất focus.
#[derive(Clone, Copy)]
struct InputBackend {
    terminal: NodeId,
    text: NodeId,
    editor: NodeId,
    password: NodeId,
    url_field: NodeId,
    number: NodeId,
    victim: NodeId,
}

impl InputBackend {
    fn new() -> Self {
        Self {
            terminal: 0,
            text: 0,
            editor: 0,
            password: 0,
            url_field: 0,
            number: 0,
            victim: 0,
        }
    }
}

impl AppBackend for InputBackend {
    fn init(&mut self, tree: &mut TreeStore) {
        let root = tree.root();
        let win = tree
            .add_node(root, Role::Window, Some("Input"), Value::None, &[])
            .expect("window");
        self.terminal = tree
            .add_node(
                win,
                Role::Terminal,
                Some("Terminal"),
                Value::Text(String::new()),
                &["run"],
            )
            .expect("terminal");
        for (slot, label) in [
            (&mut self.text, "Text"),
            (&mut self.editor, "Editor"),
            (&mut self.password, "Password"),
            (&mut self.url_field, "Url"),
            (&mut self.number, "Number"),
            (&mut self.victim, "Victim"),
        ] {
            *slot = tree
                .add_node(
                    win,
                    Role::TextField,
                    Some(label),
                    Value::Text(String::new()),
                    &["remove"],
                )
                .expect("field");
        }
    }

    fn handle(
        &mut self,
        action: &Action,
        _actor: Actor,
        tree: &mut TreeStore,
    ) -> Result<String, String> {
        match action {
            Action::Invoke { node, name, .. } if name == "remove" => {
                if tree.remove_subtree(*node) {
                    Ok(String::from("removed"))
                } else {
                    Err(String::from("unknown node"))
                }
            }
            Action::Invoke { .. } => Ok(String::from("ok")),
            // Gateway phải chặn Action::Input trước khi tới backend.
            Action::Input(_) => Err(String::from("input must be handled by gateway")),
            _ => Ok(String::from("ok")),
        }
    }
}

type G = Gateway<InputBackend>;

struct Fix {
    g: G,
    local: ClientId,
    agent: ClientId,
    terminal: NodeId,
    text: NodeId,
    editor: NodeId,
    password: NodeId,
    url_field: NodeId,
    number: NodeId,
    victim: NodeId,
}

fn env(action_id: u64, action: Action) -> Envelope {
    Envelope {
        action_id,
        expected_version: None,
        action,
    }
}

fn setup(engine: Option<Box<dyn ImeEngine>>) -> Fix {
    let mut g: G = Gateway::new(InputBackend::new(), "kt879", 100, Policy::new(1000));
    let (local, _) = g.connect(Actor::Local);
    let (agent, _) = g.connect(Actor::Agent(1));
    for (client, aid) in [(local, 1u64), (agent, 1u64)] {
        let out = g.handle_envelope(
            client,
            env(aid, Action::Session(SessionOp::Attach { last_seq: None })),
        );
        assert!(out.iter().any(|d| {
            d.client == client
                && matches!(d.event, Event::Ack { action_id, .. } if action_id == aid)
        }));
    }
    if let Some(e) = engine {
        g.set_ime_engine(e);
    }
    let b = *g.backend();
    assert!(g.set_field_kind(b.editor, FieldKind::Editor));
    assert!(g.set_field_kind(b.password, FieldKind::Password));
    assert!(g.set_field_kind(b.url_field, FieldKind::Url));
    assert!(g.set_field_kind(b.number, FieldKind::Number));
    Fix {
        g,
        local,
        agent,
        terminal: b.terminal,
        text: b.text,
        editor: b.editor,
        password: b.password,
        url_field: b.url_field,
        number: b.number,
        victim: b.victim,
    }
}

fn send(f: &mut Fix, client: ClientId, aid: u64, action: Action) -> Vec<Event> {
    f.g.handle_envelope(client, env(aid, action))
        .into_iter()
        .filter(|d| d.client == client)
        .map(|d| d.event)
        .collect()
}

fn has_ack(events: &[Event], aid: u64) -> bool {
    events
        .iter()
        .any(|e| matches!(e, Event::Ack { action_id, .. } if *action_id == aid))
}

fn rejected(events: &[Event], aid: u64) -> Option<&RejectReason> {
    events.iter().find_map(|e| match e {
        Event::Rejected { action_id, reason } if *action_id == aid => Some(reason),
        _ => None,
    })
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

fn focus_info(events: &[Event]) -> Option<(InputSessionId, NodeId, FieldKind)> {
    events.iter().find_map(|e| match e {
        Event::Input(InputEvent::Focus {
            session,
            node,
            field_kind,
        }) => Some((*session, *node, *field_kind)),
        _ => None,
    })
}

fn focus(f: &mut Fix, client: ClientId, node: NodeId, aid: u64) -> Vec<Event> {
    send(f, client, aid, Action::Focus { node })
}

fn focus_ok(f: &mut Fix, client: ClientId, node: NodeId, aid: u64) -> InputSessionId {
    let events = focus(f, client, node, aid);
    assert!(has_ack(&events, aid), "focus phải Ack");
    focus_info(&events)
        .map(|(s, _, _)| s)
        .expect("focus phải phát InputEvent::Focus")
}

fn lease(f: &mut Fix, client: ClientId, aid: u64) {
    let events = send(f, client, aid, Action::Session(SessionOp::RequestWrite));
    assert!(has_ack(&events, aid), "RequestWrite phải Ack");
    assert_eq!(
        f.g.lease_holder().map(|(c, _)| c),
        Some(client),
        "client phải giữ writer lease"
    );
}

fn toggle(f: &mut Fix, client: ClientId, mode: ImeMode, aid: u64) -> Vec<Event> {
    send(
        f,
        client,
        aid,
        Action::Input(InputAction::ToggleIme { mode }),
    )
}

fn blur(f: &mut Fix, client: ClientId, aid: u64) -> Vec<Event> {
    send(f, client, aid, Action::Input(InputAction::Blur))
}

fn surrounding(
    f: &mut Fix,
    client: ClientId,
    node: NodeId,
    session: InputSessionId,
    cursor: u32,
    text: &str,
    aid: u64,
) -> Vec<Event> {
    send(
        f,
        client,
        aid,
        Action::Input(InputAction::Surrounding(Surrounding {
            node,
            session,
            cursor,
            text: String::from(text),
        })),
    )
}

#[allow(clippy::too_many_arguments)]
fn raw(
    f: &mut Fix,
    client: ClientId,
    node: NodeId,
    session: InputSessionId,
    key: KeyCode,
    modifiers: Modifiers,
    phase: KeyPhase,
    aid: u64,
) -> Vec<Event> {
    send(
        f,
        client,
        aid,
        Action::Input(InputAction::RawKey(RawKey {
            node,
            session,
            key,
            modifiers,
            phase,
        })),
    )
}

fn type_char(
    f: &mut Fix,
    client: ClientId,
    node: NodeId,
    session: InputSessionId,
    key: KeyCode,
    aid: u64,
) -> Vec<Event> {
    raw(
        f,
        client,
        node,
        session,
        key,
        Modifiers::NONE,
        KeyPhase::Press,
        aid,
    )
}

// ---------------------------------------------------------------- engine giả cho test

/// Engine giả trung lập ngôn ngữ: preedit = `<raw>`, chốt từ = `[raw]`.
/// Không chứa bảng tiếng Việt nào — chỉ chứng minh port preedit/commit/backspace.
struct MarkerEngine;

struct MarkerSession {
    raw: String,
}

impl ImeEngine for MarkerEngine {
    fn spawn(&self, _mode: ImeMode) -> Box<dyn ImeSession> {
        Box::new(MarkerSession { raw: String::new() })
    }
    fn name(&self) -> &'static str {
        "marker-test"
    }
}

impl ImeSession for MarkerSession {
    fn push(&mut self, ch: char, _ctx: &EngineContext<'_>) -> EngineUpdate {
        self.raw.push(ch);
        EngineUpdate::Preedit {
            text: format!("<{self}>", self = self.raw),
        }
    }
    fn backspace(&mut self, _ctx: &EngineContext<'_>) -> EngineUpdate {
        self.raw.pop();
        EngineUpdate::Preedit {
            text: if self.raw.is_empty() {
                String::new()
            } else {
                format!("<{self}>", self = self.raw)
            },
        }
    }
    fn finish(&mut self) -> Option<String> {
        if self.raw.is_empty() {
            None
        } else {
            let out = format!("[{raw}]", raw = self.raw);
            self.raw.clear();
            Some(out)
        }
    }
    fn cancel(&mut self) {
        self.raw.clear();
    }
}

/// Engine giả trả `Replace` khi gặp ký tự `r` (để test kiểm biên + surrounding).
struct ReplaceEngine {
    start: u32,
    end: u32,
    text: &'static str,
}

struct ReplaceSession {
    start: u32,
    end: u32,
    text: &'static str,
}

impl ImeEngine for ReplaceEngine {
    fn spawn(&self, _mode: ImeMode) -> Box<dyn ImeSession> {
        Box::new(ReplaceSession {
            start: self.start,
            end: self.end,
            text: self.text,
        })
    }
    fn name(&self) -> &'static str {
        "replace-test"
    }
}

impl ImeSession for ReplaceSession {
    fn push(&mut self, ch: char, _ctx: &EngineContext<'_>) -> EngineUpdate {
        if ch == 'r' {
            EngineUpdate::Replace {
                start: self.start,
                end: self.end,
                text: String::from(self.text),
            }
        } else {
            EngineUpdate::Preedit {
                text: ch.to_string(),
            }
        }
    }
    fn backspace(&mut self, _ctx: &EngineContext<'_>) -> EngineUpdate {
        EngineUpdate::Preedit {
            text: String::new(),
        }
    }
    fn finish(&mut self) -> Option<String> {
        None
    }
    fn cancel(&mut self) {}
}

const LETTERS: [(KeyCode, char); 26] = [
    (KeyCode::A, 'a'),
    (KeyCode::B, 'b'),
    (KeyCode::C, 'c'),
    (KeyCode::D, 'd'),
    (KeyCode::E, 'e'),
    (KeyCode::F, 'f'),
    (KeyCode::G, 'g'),
    (KeyCode::H, 'h'),
    (KeyCode::I, 'i'),
    (KeyCode::J, 'j'),
    (KeyCode::K, 'k'),
    (KeyCode::L, 'l'),
    (KeyCode::M, 'm'),
    (KeyCode::N, 'n'),
    (KeyCode::O, 'o'),
    (KeyCode::P, 'p'),
    (KeyCode::Q, 'q'),
    (KeyCode::R, 'r'),
    (KeyCode::S, 's'),
    (KeyCode::T, 't'),
    (KeyCode::U, 'u'),
    (KeyCode::V, 'v'),
    (KeyCode::W, 'w'),
    (KeyCode::X, 'x'),
    (KeyCode::Y, 'y'),
    (KeyCode::Z, 'z'),
];

fn strip_marker(s: &str) -> &str {
    s.strip_prefix('<')
        .and_then(|x| x.strip_suffix('>'))
        .or_else(|| s.strip_prefix('[').and_then(|x| x.strip_suffix(']')))
        .unwrap_or(s)
}

// ---------------------------------------------------------------- test

#[test]
fn focus_tao_session_va_field_kind_tu_gateway() {
    let mut f = setup(None);
    let local = f.local;
    let text = f.text;
    let terminal = f.terminal;
    let editor = f.editor;
    let password = f.password;
    let url_field = f.url_field;
    let number = f.number;

    let seq0 = f.g.seq();
    let audit0 = f.g.policy().audit_log().len();

    let events = focus(&mut f, local, text, 10);
    let (session, node, kind) = focus_info(&events).expect("Focus event");
    assert_eq!(node, text);
    assert_eq!(kind, FieldKind::Text);
    assert_ne!(session.0, 0, "session id phải khác 0");
    assert!(has_ack(&events, 10));
    assert_eq!(f.g.seq(), seq0, "Focus không tăng seq");
    assert_eq!(f.g.policy().audit_log().len(), audit0, "Focus không audit");
    let info: InputFocus = f.g.input_focus(local).expect("focus state");
    assert_eq!(
        (info.node, info.session, info.field_kind),
        (text, session, FieldKind::Text)
    );

    for (node, want, aid) in [
        (terminal, FieldKind::Terminal, 11),
        (password, FieldKind::Password, 12),
        (url_field, FieldKind::Url, 13),
        (number, FieldKind::Number, 14),
        (editor, FieldKind::Editor, 15),
        (1, FieldKind::None, 16),
    ] {
        let events = focus(&mut f, local, node, aid);
        let (s, n, k) = focus_info(&events).expect("Focus event");
        assert_eq!((n, k), (node, want), "aid={aid}");
        assert_ne!(s, session, "session mới cho mỗi focus");
        assert!(has_ack(&events, aid));
    }
    // `FieldKind::None`: không nhận text (raw key bị từ chối Unsupported có tên).
    lease(&mut f, local, 17);
    toggle(&mut f, local, ImeMode::Telex, 18);
    let events = focus(&mut f, local, 1, 19);
    let (root_session, _, kind) = focus_info(&events).expect("Focus root");
    assert_eq!(kind, FieldKind::None);
    let events = type_char(&mut f, local, 1, root_session, KeyCode::A, 20);
    assert_eq!(rejected(&events, 20), Some(&RejectReason::Unsupported));
    assert!(input_events(&events).is_empty());

    // Node không tồn tại ⇒ UnknownNode (vẫn như cũ).
    let events = focus(&mut f, local, 9999, 21);
    assert_eq!(rejected(&events, 21), Some(&RejectReason::UnknownNode));

    // Toggle không audit, không đổi seq.
    let seq1 = f.g.seq();
    let audit1 = f.g.policy().audit_log().len();
    let events = toggle(&mut f, local, ImeMode::Telex, 22);
    assert!(has_ack(&events, 22));
    assert_eq!(f.g.ime_mode(local), ImeMode::Telex);
    assert_eq!(f.g.seq(), seq1);
    assert_eq!(f.g.policy().audit_log().len(), audit1);
}

#[test]
fn preedit_commit_mot_lan_khong_vao_cay_seq_audit() {
    let mut f = setup(Some(Box::new(MarkerEngine)));
    let local = f.local;
    let text = f.text;

    let session = focus_ok(&mut f, local, text, 10);
    lease(&mut f, local, 11);
    let events = toggle(&mut f, local, ImeMode::Telex, 12);
    assert!(has_ack(&events, 12));

    let seq0 = f.g.seq();
    let audit0 = f.g.policy().audit_log().len();
    let tree0 = f.g.tree().get(text).expect("text node").clone();

    let events = type_char(&mut f, local, text, session, KeyCode::T, 20);
    let inp = input_events(&events);
    assert!(inp.iter().any(|e| matches!(
        e,
        InputEvent::Preedit { text, cursor, mode: ImeMode::Telex, .. }
            if text == "<t>" && *cursor == text.chars().count() as u32
    )));
    assert_eq!(f.g.ime_preedit(local).as_deref(), Some("<t>"));
    assert_eq!(f.g.seq(), seq0, "preedit không vào seq");
    assert_eq!(
        f.g.policy().audit_log().len(),
        audit0,
        "preedit không audit"
    );
    assert_eq!(
        f.g.tree().get(text).expect("text").value,
        tree0.value,
        "preedit không vào cây"
    );

    let events = type_char(&mut f, local, text, session, KeyCode::I, 21);
    let inp = input_events(&events);
    assert!(inp
        .iter()
        .any(|e| matches!(e, InputEvent::Preedit { text, .. } if text == "<ti>")));
    assert_eq!(f.g.ime_preedit(local).as_deref(), Some("<ti>"));
    assert_eq!(f.g.seq(), seq0);
    assert_eq!(f.g.policy().audit_log().len(), audit0);
    assert_eq!(f.g.input_counters().preedits, 2);

    // Space: chốt từ đúng một lần + pass-through dấu cách, xoá preedit.
    let events = type_char(&mut f, local, text, session, KeyCode::SPACE, 22);
    let inp = input_events(&events);
    assert!(has_ack(&events, 22));
    assert_eq!(
        inp.iter()
            .filter(|e| matches!(e, InputEvent::Commit { .. }))
            .count(),
        1,
        "commit đúng một lần"
    );
    assert!(inp.iter().any(|e| matches!(
        e,
        InputEvent::PreeditClear { node, .. } if *node == text
    )));
    assert!(inp.iter().any(|e| matches!(
        e,
        InputEvent::Commit { node, text: commit_text, .. } if *node == text && commit_text == "[ti]"
    )));
    assert!(inp.iter().any(|e| matches!(
        e,
        InputEvent::PassThrough { key, text, phase: KeyPhase::Press, .. }
            if *key == KeyCode::SPACE && text == " "
    )));
    assert_eq!(f.g.ime_preedit(local), None);
    assert_eq!(
        f.g.seq(),
        seq0,
        "chưa nối target ⇒ commit không đổi cây/seq"
    );
    assert_eq!(
        f.g.tree().get(text).expect("text").value,
        tree0.value,
        "gateway không tự sửa value field"
    );
    let audits = f.g.policy().audit_log();
    assert_eq!(audits.len(), audit0 + 1, "commit audit theo loại action");
    let last = audits.last().expect("audit");
    assert_eq!(last.summary, "input_commit");
    assert!(!last.summary.contains("ti"), "audit không chứa nội dung");
    assert_eq!(last.node, Some(text));
    assert_eq!(f.g.input_counters().commits, 1);
    assert_eq!(f.g.input_counters().preedit_cancels, 1);

    // Gửi lại cùng action_id: idempotent, không commit lần hai.
    let events = type_char(&mut f, local, text, session, KeyCode::SPACE, 22);
    assert!(has_ack(&events, 22));
    assert!(
        input_events(&events).is_empty(),
        "replay không phát preedit/commit lần nữa"
    );
    assert_eq!(f.g.policy().audit_log().len(), audit0 + 1);
    assert_eq!(f.g.input_counters().commits, 1);

    // Backspace trong preedit: xoá dần rồi PreeditClear; không preedit ⇒ pass-through 0x08.
    type_char(&mut f, local, text, session, KeyCode::T, 23);
    assert_eq!(f.g.ime_preedit(local).as_deref(), Some("<t>"));
    let events = raw(
        &mut f,
        local,
        text,
        session,
        KeyCode::BACKSPACE,
        Modifiers::NONE,
        KeyPhase::Press,
        24,
    );
    let inp = input_events(&events);
    assert!(inp
        .iter()
        .any(|e| matches!(e, InputEvent::PreeditClear { .. })));
    assert_eq!(f.g.ime_preedit(local), None);
    assert!(!inp.iter().any(|e| matches!(e, InputEvent::Commit { .. })));
    let events = raw(
        &mut f,
        local,
        text,
        session,
        KeyCode::BACKSPACE,
        Modifiers::NONE,
        KeyPhase::Press,
        25,
    );
    let inp = input_events(&events);
    assert!(inp.iter().any(|e| matches!(
        e,
        InputEvent::PassThrough { key, text, .. } if *key == KeyCode::BACKSPACE && text == "\u{8}"
    )));
}

#[test]
fn password_url_number_khong_compose() {
    let mut f = setup(Some(Box::new(MarkerEngine)));
    let local = f.local;
    let password = f.password;
    let url_field = f.url_field;
    let number = f.number;

    lease(&mut f, local, 10);
    toggle(&mut f, local, ImeMode::Telex, 11);
    let mut aid = 20u64;
    for (node, kind) in [
        (password, FieldKind::Password),
        (url_field, FieldKind::Url),
        (number, FieldKind::Number),
    ] {
        let events = focus(&mut f, local, node, aid);
        assert_eq!(focus_info(&events).map(|x| x.2), Some(kind));
        let session = focus_info(&events).expect("focus").0;
        aid += 1;
        let seq0 = f.g.seq();
        let audit0 = f.g.policy().audit_log().len();
        let value0 = f.g.tree().get(node).expect("field").value.clone();
        let events = type_char(&mut f, local, node, session, KeyCode::A, aid);
        aid += 1;
        let inp = input_events(&events);
        assert!(
            inp.iter()
                .any(|e| matches!(e, InputEvent::PassThrough { text, .. } if text == "a")),
            "{kind:?} phải pass-through 'a'"
        );
        assert!(
            !inp.iter().any(|e| matches!(
                e,
                InputEvent::Preedit { .. } | InputEvent::Commit { .. } | InputEvent::Replace { .. }
            )),
            "{kind:?} không được preedit/commit/replace"
        );
        assert_eq!(f.g.ime_preedit(local), None);
        assert_eq!(f.g.seq(), seq0, "{kind:?}: raw key không đổi seq");
        assert_eq!(
            f.g.policy().audit_log().len(),
            audit0,
            "{kind:?}: không audit nội dung"
        );
        assert_eq!(f.g.tree().get(node).expect("field").value, value0);
        assert_eq!(f.g.input_counters().commits, 0);
        assert_eq!(f.g.input_counters().preedits, 0);

        // Surrounding trên field không compose ⇒ Unsupported.
        let events = surrounding(&mut f, local, node, session, 0, "a", aid);
        let surround_aid = aid;
        aid += 1;
        assert_eq!(
            rejected(&events, surround_aid),
            Some(&RejectReason::Unsupported)
        );
    }
    // Ctrl+C trên Url: nhánh control không compose ⇒ byte 0x03.
    let events = focus(&mut f, local, url_field, aid);
    let session = focus_info(&events).expect("focus").0;
    aid += 1;
    let events = raw(
        &mut f,
        local,
        url_field,
        session,
        KeyCode::C,
        Modifiers::CTRL,
        KeyPhase::Press,
        aid,
    );
    let inp = input_events(&events);
    assert!(inp
        .iter()
        .any(|e| matches!(e, InputEvent::PassThrough { text, .. } if text == "\u{3}")));
    assert!(!inp.iter().any(|e| matches!(e, InputEvent::Preedit { .. })));
}

#[test]
fn focus_mat_va_node_xoa_huy_preedit_khong_commit() {
    let mut f = setup(Some(Box::new(MarkerEngine)));
    let local = f.local;
    let text = f.text;
    let editor = f.editor;
    let victim = f.victim;

    let s_text = focus_ok(&mut f, local, text, 10);
    lease(&mut f, local, 11);
    toggle(&mut f, local, ImeMode::Telex, 12);
    type_char(&mut f, local, text, s_text, KeyCode::T, 20);
    assert_eq!(f.g.ime_preedit(local).as_deref(), Some("<t>"));
    let audit0 = f.g.policy().audit_log().len();
    let seq0 = f.g.seq();

    // Đổi focus ⇒ PreeditClear + Blur + Focus mới; không commit phần dở.
    let events = focus(&mut f, local, editor, 21);
    let inp = input_events(&events);
    let (s_editor, _, kind) = focus_info(&events).expect("focus editor");
    assert_eq!(kind, FieldKind::Editor);
    assert_ne!(s_editor, s_text);
    assert!(inp
        .iter()
        .any(|e| matches!(e, InputEvent::PreeditClear { node, .. } if *node == text)));
    assert!(inp.iter().any(|e| matches!(e, InputEvent::Blur { node, session, .. } if *node == text && *session == s_text)));
    assert!(!inp.iter().any(|e| matches!(e, InputEvent::Commit { .. })));
    assert_eq!(f.g.ime_preedit(local), None);
    assert_eq!(f.g.input_counters().commits, 0);
    assert_eq!(f.g.input_counters().preedit_cancels, 1);
    assert_eq!(f.g.policy().audit_log().len(), audit0);
    assert_eq!(f.g.seq(), seq0);

    // Engine đã reset: gõ 'a' trên field mới ⇒ "<a>" (không phải "<ta>").
    let events = type_char(&mut f, local, editor, s_editor, KeyCode::A, 22);
    let inp = input_events(&events);
    assert!(inp
        .iter()
        .any(|e| matches!(e, InputEvent::Preedit { text, .. } if text == "<a>")));

    // Node bị xoá khỏi cây (backend) ⇒ reconcile huỷ preedit/focus, không commit.
    let events = send(
        &mut f,
        local,
        23,
        Action::Invoke {
            node: editor,
            name: String::from("remove"),
            arg: Value::None,
        },
    );
    let inp = input_events(&events);
    assert!(
        inp.iter()
            .any(|e| matches!(e, InputEvent::PreeditClear { node, .. } if *node == editor)),
        "mất node phải phát PreeditClear"
    );
    assert!(inp.iter().any(|e| matches!(e, InputEvent::Blur { .. })));
    assert!(!inp.iter().any(|e| matches!(e, InputEvent::Commit { .. })));
    assert!(f.g.input_focus(local).is_none());
    assert_eq!(f.g.ime_preedit(local), None);
    assert_eq!(f.g.input_counters().commits, 0);

    // Raw key đến sau khi mất focus ⇒ NotFocused có tên, không panic.
    let events = type_char(&mut f, local, editor, s_editor, KeyCode::A, 24);
    assert_eq!(rejected(&events, 24), Some(&RejectReason::NotFocused));
    assert_eq!(f.g.input_counters().keys_rejected, 1);

    // Disconnect xoá sạch state (không panic).
    let s_victim = focus_ok(&mut f, local, victim, 25);
    type_char(&mut f, local, victim, s_victim, KeyCode::T, 26);
    assert!(f.g.input_focus(local).is_some());
    let _ = f.g.disconnect(local);
    assert!(f.g.input_focus(local).is_none());
    assert_eq!(f.g.ime_preedit(local), None);
}

#[test]
fn blur_va_toggle_off_huy_preedit() {
    let mut f = setup(Some(Box::new(MarkerEngine)));
    let local = f.local;
    let text = f.text;

    let session = focus_ok(&mut f, local, text, 10);
    lease(&mut f, local, 11);
    toggle(&mut f, local, ImeMode::Telex, 12);
    type_char(&mut f, local, text, session, KeyCode::T, 20);
    assert_eq!(f.g.ime_preedit(local).as_deref(), Some("<t>"));
    let audit0 = f.g.policy().audit_log().len();

    // Tắt IME ⇒ huỷ preedit, không commit; raw key sau đó pass-through.
    let events = toggle(&mut f, local, ImeMode::Off, 21);
    let inp = input_events(&events);
    assert!(inp
        .iter()
        .any(|e| matches!(e, InputEvent::PreeditClear { .. })));
    assert!(!inp.iter().any(|e| matches!(e, InputEvent::Commit { .. })));
    assert_eq!(f.g.ime_preedit(local), None);
    assert_eq!(f.g.ime_mode(local), ImeMode::Off);
    assert_eq!(f.g.policy().audit_log().len(), audit0);
    let events = type_char(&mut f, local, text, session, KeyCode::A, 22);
    let inp = input_events(&events);
    assert!(inp
        .iter()
        .any(|e| matches!(e, InputEvent::PassThrough { text, .. } if text == "a")));
    assert!(!inp.iter().any(|e| matches!(e, InputEvent::Preedit { .. })));

    // Bật lại Telex rồi Blur ⇒ PreeditClear + Blur, không commit; raw key sau ⇒ NotFocused.
    toggle(&mut f, local, ImeMode::Telex, 23);
    type_char(&mut f, local, text, session, KeyCode::T, 24);
    assert_eq!(f.g.ime_preedit(local).as_deref(), Some("<t>"));
    let events = blur(&mut f, local, 25);
    let inp = input_events(&events);
    assert!(has_ack(&events, 25));
    assert!(inp
        .iter()
        .any(|e| matches!(e, InputEvent::PreeditClear { .. })));
    assert!(inp.iter().any(
        |e| matches!(e, InputEvent::Blur { node, session: s, .. } if *node == text && *s == session)
    ));
    assert!(!inp.iter().any(|e| matches!(e, InputEvent::Commit { .. })));
    assert!(f.g.input_focus(local).is_none());
    assert_eq!(f.g.ime_preedit(local), None);
    let events = type_char(&mut f, local, text, session, KeyCode::A, 26);
    assert_eq!(rejected(&events, 26), Some(&RejectReason::NotFocused));
}

#[test]
fn surrounding_va_replace_hop_dong() {
    let mut f = setup(Some(Box::new(ReplaceEngine {
        start: 0,
        end: 1,
        text: "Z",
    })));
    let local = f.local;
    let text = f.text;
    let password = f.password;
    let number = f.number;
    let session = focus_ok(&mut f, local, text, 10);
    lease(&mut f, local, 11);
    toggle(&mut f, local, ImeMode::Telex, 12);
    let audit0 = f.g.policy().audit_log().len();
    let seq0 = f.g.seq();
    let value0 = f.g.tree().get(text).expect("text").value.clone();

    let events = surrounding(&mut f, local, text, session, 1, "abc", 20);
    assert!(has_ack(&events, 20));
    assert_eq!(
        f.g.policy().audit_log().len(),
        audit0,
        "surrounding không audit"
    );
    assert_eq!(f.g.seq(), seq0);

    let events = type_char(&mut f, local, text, session, KeyCode::R, 21);
    let inp = input_events(&events);
    assert!(has_ack(&events, 21));
    assert!(inp.iter().any(|e| matches!(
        e,
        InputEvent::Replace { node, start: 0, end: 1, text: replace_text, .. }
            if *node == text && replace_text == "Z"
    )));
    assert!(!inp
        .iter()
        .any(|e| matches!(e, InputEvent::Commit { .. } | InputEvent::Preedit { .. })));
    assert_eq!(f.g.seq(), seq0);
    assert_eq!(f.g.tree().get(text).expect("text").value, value0);
    let audits = f.g.policy().audit_log();
    assert_eq!(audits.len(), audit0 + 1);
    assert_eq!(audits.last().expect("audit").summary, "input_replace");
    assert!(!audits.last().expect("audit").summary.contains('Z'));
    assert_eq!(f.g.input_counters().replaces, 1);

    // Biên surrounding: quá 64 B; cursor vượt số char; sai session/node.
    let long = "a".repeat(65);
    let events = surrounding(&mut f, local, text, session, 0, &long, 22);
    assert_eq!(
        rejected(&events, 22),
        Some(&RejectReason::Input(String::from("surrounding_too_long")))
    );
    let events = surrounding(&mut f, local, text, session, 4, "abc", 23);
    assert_eq!(
        rejected(&events, 23),
        Some(&RejectReason::Input(String::from("surrounding_bad_cursor")))
    );
    let events = surrounding(&mut f, local, text, InputSessionId(9999), 0, "abc", 24);
    assert_eq!(rejected(&events, 24), Some(&RejectReason::NotFocused));
    let events = surrounding(&mut f, local, number, session, 0, "abc", 25);
    assert_eq!(rejected(&events, 25), Some(&RejectReason::NotFocused));

    // Surrounding trên Password ⇒ Unsupported (không lưu, không preedit).
    let s_pw = focus_ok(&mut f, local, password, 26);
    let events = surrounding(&mut f, local, password, s_pw, 0, "abc", 27);
    assert_eq!(rejected(&events, 27), Some(&RejectReason::Unsupported));

    // Engine trả Replace ngoài biên (0..9 trên "abc") ⇒ không phát Replace, đếm lỗi engine,
    // key không mất (pass-through 'r'), không audit commit/replace.
    let mut bad = setup(Some(Box::new(ReplaceEngine {
        start: 0,
        end: 9,
        text: "Z",
    })));
    let bad_local = bad.local;
    let bad_text = bad.text;
    let s = focus_ok(&mut bad, bad_local, bad_text, 30);
    lease(&mut bad, bad_local, 31);
    toggle(&mut bad, bad_local, ImeMode::Telex, 32);
    surrounding(&mut bad, bad_local, bad_text, s, 1, "abc", 33);
    let audit_before = bad.g.policy().audit_log().len();
    let events = type_char(&mut bad, bad_local, bad_text, s, KeyCode::R, 34);
    let inp = input_events(&events);
    assert!(!inp.iter().any(|e| matches!(e, InputEvent::Replace { .. })));
    assert!(inp
        .iter()
        .any(|e| matches!(e, InputEvent::PassThrough { text, .. } if text == "r")));
    assert_eq!(bad.g.input_counters().engine_errors, 1);
    assert_eq!(bad.g.input_counters().replaces, 0);
    assert_eq!(bad.g.policy().audit_log().len(), audit_before);

    // Replace khi chưa có surrounding ⇒ cùng đường lỗi engine, không panic.
    let mut no_surr = setup(Some(Box::new(ReplaceEngine {
        start: 0,
        end: 1,
        text: "Z",
    })));
    let ns_local = no_surr.local;
    let ns_text = no_surr.text;
    let s = focus_ok(&mut no_surr, ns_local, ns_text, 40);
    lease(&mut no_surr, ns_local, 41);
    toggle(&mut no_surr, ns_local, ImeMode::Telex, 42);
    let events = type_char(&mut no_surr, ns_local, ns_text, s, KeyCode::R, 43);
    assert!(!input_events(&events)
        .iter()
        .any(|e| matches!(e, InputEvent::Replace { .. })));
    assert_eq!(no_surr.g.input_counters().engine_errors, 1);
}

#[test]
fn raw_key_can_lease_va_state_rieng_tung_client() {
    let mut f = setup(Some(Box::new(MarkerEngine)));
    let local = f.local;
    let agent = f.agent;
    let text = f.text;

    let s_agent = focus_ok(&mut f, agent, text, 10);
    toggle(&mut f, agent, ImeMode::Telex, 11);
    let audit0 = f.g.policy().audit_log().len();

    // Agent chưa lease ⇒ NoWriteLease, không preedit, có audit loại từ chối (không nội dung).
    let events = type_char(&mut f, agent, text, s_agent, KeyCode::T, 12);
    assert_eq!(rejected(&events, 12), Some(&RejectReason::NoWriteLease));
    assert_eq!(f.g.ime_preedit(agent), None);
    assert_eq!(f.g.input_counters().keys_rejected, 1);
    let audits = f.g.policy().audit_log();
    assert_eq!(audits.len(), audit0 + 1);
    assert_eq!(audits.last().expect("audit").summary, "input_raw_key");
    assert_eq!(
        audits.last().expect("audit").outcome,
        AuditOutcome::Rejected("no_write_lease")
    );

    // Agent xin lease ⇒ raw key compose bình thường.
    lease(&mut f, agent, 13);
    let events = type_char(&mut f, agent, text, s_agent, KeyCode::T, 14);
    assert!(input_events(&events)
        .iter()
        .any(|e| matches!(e, InputEvent::Preedit { text, .. } if text == "<t>")));
    assert_eq!(f.g.ime_preedit(agent).as_deref(), Some("<t>"));

    // Local chưa lease cũng bị chặn (A2); xin lease (preempt Agent) rồi gõ được.
    let s_local = focus_ok(&mut f, local, text, 20);
    toggle(&mut f, local, ImeMode::Telex, 21);
    let events = type_char(&mut f, local, text, s_local, KeyCode::A, 22);
    assert_eq!(rejected(&events, 22), Some(&RejectReason::NoWriteLease));
    lease(&mut f, local, 23);
    let events = type_char(&mut f, local, text, s_local, KeyCode::A, 24);
    assert!(input_events(&events)
        .iter()
        .any(|e| matches!(e, InputEvent::Preedit { text, .. } if text == "<a>")));
    assert_eq!(f.g.ime_preedit(local).as_deref(), Some("<a>"));
    // State riêng: Agent vẫn giữ preedit "<t>" của mình.
    assert_eq!(f.g.ime_preedit(agent).as_deref(), Some("<t>"));
    assert_ne!(s_local, s_agent);
    assert_ne!(
        f.g.input_focus(local).expect("local focus").session,
        f.g.input_focus(agent).expect("agent focus").session
    );

    // Session cũ sau khi focus lại ⇒ NotFocused + đếm stale.
    let s_new = focus_ok(&mut f, local, text, 25);
    assert_ne!(s_new, s_local);
    let events = type_char(&mut f, local, text, s_local, KeyCode::B, 26);
    assert_eq!(rejected(&events, 26), Some(&RejectReason::NotFocused));
    assert_eq!(f.g.input_counters().stale_sessions, 1);
}

#[test]
fn burst_200_pass_through_khong_mat_va_keycode_la() {
    let mut f = setup(None);
    let local = f.local;
    let url_field = f.url_field;

    let session = focus_ok(&mut f, local, url_field, 10);
    lease(&mut f, local, 11);

    let mut got = String::new();
    let mut want = String::new();
    for i in 0..200u64 {
        let (key, ch) = LETTERS[(i as usize) % LETTERS.len()];
        let events = type_char(&mut f, local, url_field, session, key, 100 + i);
        let inp = input_events(&events);
        assert_eq!(inp.len(), 1, "mỗi phím đúng một lần, aid={}", 100 + i);
        match &inp[0] {
            InputEvent::PassThrough {
                key: k,
                text,
                phase: KeyPhase::Press,
                ..
            } => {
                assert_eq!(*k, key);
                assert_eq!(text, &ch.to_string());
                got.push(ch);
            }
            other => panic!("kỳ vọng PassThrough, gặp {other:?}"),
        }
        want.push(ch);
    }
    assert_eq!(got, want, "burst 200 phím không mất/không đảo thứ tự");
    let c: InputCounters = f.g.input_counters();
    assert_eq!(c.keys_received, 200);
    assert_eq!(c.keys_passthrough, 200);
    assert_eq!(c.keys_rejected, 0);
    assert_eq!(c.queue_overflows, 0);
    assert_eq!(c.keys_composed, 0);

    // Keycode lạ: giữ đúng, không đoán thành ký tự, đếm unknown.
    let events = type_char(&mut f, local, url_field, session, KeyCode(9999), 400);
    let inp = input_events(&events);
    assert!(inp.iter().any(|e| matches!(
        e,
        InputEvent::PassThrough { key, text, .. } if *key == KeyCode(9999) && text.is_empty()
    )));
    assert_eq!(f.g.input_counters().unknown_keys, 1);

    // Modifier press/release đi qua; release không sinh text; Shift áp cho phím sau.
    let events = raw(
        &mut f,
        local,
        url_field,
        session,
        KeyCode::LEFTSHIFT,
        Modifiers::SHIFT,
        KeyPhase::Press,
        401,
    );
    assert!(input_events(&events).iter().any(|e| matches!(
        e,
        InputEvent::PassThrough { key, text, phase: KeyPhase::Press, .. }
            if *key == KeyCode::LEFTSHIFT && text.is_empty()
    )));
    let events = raw(
        &mut f,
        local,
        url_field,
        session,
        KeyCode::A,
        Modifiers::SHIFT,
        KeyPhase::Press,
        402,
    );
    assert!(input_events(&events)
        .iter()
        .any(|e| matches!(e, InputEvent::PassThrough { text, .. } if text == "A")));
    let events = raw(
        &mut f,
        local,
        url_field,
        session,
        KeyCode::LEFTSHIFT,
        Modifiers::NONE,
        KeyPhase::Release,
        403,
    );
    let inp = input_events(&events);
    assert!(inp.iter().any(|e| matches!(
        e,
        InputEvent::PassThrough { key, text, phase: KeyPhase::Release, .. }
            if *key == KeyCode::LEFTSHIFT && text.is_empty()
    )));
    assert_eq!(f.g.input_counters().key_releases, 1);
    let events = type_char(&mut f, local, url_field, session, KeyCode::A, 404);
    assert!(input_events(&events)
        .iter()
        .any(|e| matches!(e, InputEvent::PassThrough { text, .. } if text == "a")));
}

#[test]
fn hang_doi_co_bien_va_loi_co_ten_co_dem() {
    let mut hub = InputHub::new(Box::new(NoEngine));
    let key = RawKey {
        node: 1,
        session: InputSessionId(1),
        key: KeyCode::A,
        modifiers: Modifiers::NONE,
        phase: KeyPhase::Press,
    };
    for _ in 0..MAX_PENDING_KEYS {
        assert_eq!(hub.push_key(7, key.clone()), Ok(()));
    }
    assert_eq!(hub.queued_len(7), MAX_PENDING_KEYS);
    assert_eq!(hub.push_key(7, key.clone()), Err(InputReject::QueueFull));
    assert_eq!(hub.queued_len(7), MAX_PENDING_KEYS, "không ghi đè im lặng");
    let c = hub.counters();
    assert_eq!(c.keys_received, MAX_PENDING_KEYS as u64 + 1);
    assert_eq!(c.queue_overflows, 1);
    assert_eq!(c.keys_rejected, 1);
}

#[test]
fn preedit_tu_dong_chot_o_bien_va_khong_mat_phim() {
    let mut f = setup(Some(Box::new(MarkerEngine)));
    let local = f.local;
    let text = f.text;

    let session = focus_ok(&mut f, local, text, 10);
    lease(&mut f, local, 11);
    toggle(&mut f, local, ImeMode::Telex, 12);

    let mut commits: Vec<String> = Vec::new();
    let mut final_preedit = String::new();
    let mut max_preedit_chars = 0usize;
    for i in 0..40u64 {
        let events = type_char(&mut f, local, text, session, KeyCode::A, 100 + i);
        for ev in input_events(&events) {
            match ev {
                InputEvent::Commit { text, .. } => commits.push(text),
                InputEvent::Preedit { text, .. } => {
                    max_preedit_chars = max_preedit_chars.max(text.chars().count());
                    final_preedit = text;
                }
                InputEvent::PreeditClear { .. } | InputEvent::PassThrough { .. } => {}
                other => panic!("sự kiện lạ {other:?}"),
            }
        }
    }
    assert!(!commits.is_empty(), "phải tự chốt khi preedit chạm biên");
    assert!(
        max_preedit_chars <= MAX_PREEDIT_CHARS,
        "preedit vượt biên: {max_preedit_chars} > {MAX_PREEDIT_CHARS}"
    );
    let mut assembled = String::new();
    for c in &commits {
        assembled.push_str(strip_marker(c));
    }
    assembled.push_str(strip_marker(&final_preedit));
    assert_eq!(assembled, "a".repeat(40), "40 phím không mất ký tự nào");
    let c = f.g.input_counters();
    assert_eq!(c.keys_composed, 40);
    assert_eq!(c.keys_rejected, 0);
}

#[test]
fn khong_co_engine_van_go_duoc_va_ime_tat_khong_goi_engine() {
    // Mặc định NoEngine: bật Telex nhưng engine không xử lý ⇒ pass-through, không preedit.
    let mut f = setup(None);
    let local = f.local;
    let text = f.text;

    let session = focus_ok(&mut f, local, text, 10);
    lease(&mut f, local, 11);
    toggle(&mut f, local, ImeMode::Telex, 12);
    let events = type_char(&mut f, local, text, session, KeyCode::A, 13);
    let inp = input_events(&events);
    assert!(inp
        .iter()
        .any(|e| matches!(e, InputEvent::PassThrough { text, .. } if text == "a")));
    assert!(!inp
        .iter()
        .any(|e| matches!(e, InputEvent::Preedit { .. } | InputEvent::Commit { .. })));
    assert_eq!(f.g.ime_preedit(local), None);
    assert_eq!(f.g.input_counters().keys_composed, 0);
    assert_eq!(f.g.input_counters().keys_passthrough, 1);

    // Có engine nhưng mode Off: không gọi engine, pass-through.
    let mut f = setup(Some(Box::new(MarkerEngine)));

    let session = focus_ok(&mut f, local, text, 20);
    lease(&mut f, local, 21);
    let events = type_char(&mut f, local, text, session, KeyCode::A, 22);
    let inp = input_events(&events);
    assert!(inp
        .iter()
        .any(|e| matches!(e, InputEvent::PassThrough { text, .. } if text == "a")));
    assert!(!inp.iter().any(|e| matches!(e, InputEvent::Preedit { .. })));
    assert_eq!(f.g.ime_preedit(local), None);
}
