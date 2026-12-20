// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tiện ích dùng chung cho test host KT-870 (`app_scope`/`app_lifecycle`/`app_threat`).

#![allow(dead_code)]

use vifast_gateway_core::{
    AppBackend, AppRegistered, AuditOutcome, EngineContext, EngineUpdate, Gateway, ImeEngine,
    ImeSession, Policy, TreeStore,
};
use vifast_ui_proto::appbr::{AppManifest, AppNode, AppOp, AppRejectCode, AppRequest};
use vifast_ui_proto::{
    Action, Actor, ClientId, Envelope, Event, FieldKind, ImeMode, NodeId, Role, SessionOp, Value,
};

/// Backend tối thiểu: cây có root + 1 window + 1 list + 1 terminal (node hệ thống).
#[derive(Clone, Copy)]
pub struct TestBackend {
    pub window: NodeId,
    pub list: NodeId,
    pub terminal: NodeId,
}

impl TestBackend {
    pub fn new() -> Self {
        Self {
            window: 0,
            list: 0,
            terminal: 0,
        }
    }
}

impl AppBackend for TestBackend {
    fn init(&mut self, tree: &mut TreeStore) {
        let root = tree.root();
        let win = tree
            .add_node(root, Role::Window, Some("Files"), Value::None, &[])
            .expect("window");
        self.window = win;
        self.list = tree
            .add_node(
                win,
                Role::List,
                Some("Files list"),
                Value::None,
                &["create", "up"],
            )
            .expect("list");
        self.terminal = tree
            .add_node(
                win,
                Role::Terminal,
                Some("Terminal"),
                Value::Text(String::new()),
                &["run"],
            )
            .expect("terminal");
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
            Action::SetValue { node, value } => {
                if tree.update_node(*node, |n| n.value = value.clone()) {
                    Ok(String::from("set"))
                } else {
                    Err(String::from("unknown node"))
                }
            }
            Action::Input(_) => Err(String::from("gateway phải xử lý input")),
            _ => Ok(String::from("ok")),
        }
    }
}

pub type G = Gateway<TestBackend>;

pub fn gw() -> G {
    Gateway::new(TestBackend::new(), "ViFast test", 150, Policy::new(1000))
}

pub fn manifest() -> AppManifest {
    AppManifest {
        manifest_version: 1,
        app_id: String::from("notes"),
        title: String::from("Notes"),
        entry: String::from("notes.elf"),
        roles: vec![Role::TextField, Role::Label, Role::Button],
        actions: vec![
            (Role::Button, String::from("go")),
            (Role::Button, String::from("delete")),
        ],
        fields: vec![FieldKind::Text],
        max_nodes: 8,
        max_bytes: 2048,
        max_patch_rate: 30,
    }
}

pub fn register(g: &mut G, channel: u32) -> (AppRegistered, Vec<vifast_gateway_core::Delivery>) {
    let (res, out) = g.app_register(channel, manifest());
    (res.expect("register phải Ok"), out)
}

pub fn node(id: NodeId, parent: Option<NodeId>, role: Role) -> AppNode {
    AppNode {
        id,
        parent,
        role,
        label: Some(format!("n{id}")),
        value: Value::None,
        actions: Vec::new(),
        field_kind: if role == Role::TextField {
            Some(FieldKind::Text)
        } else {
            None
        },
        state: 0,
    }
}

pub fn upsert_new(id: NodeId, parent: NodeId, role: Role) -> AppOp {
    AppOp::Upsert {
        node: node(id, Some(parent), role),
        expected_version: None,
    }
}

pub fn upsert_versioned(node: AppNode, expected_version: u64) -> AppOp {
    AppOp::Upsert {
        node,
        expected_version: Some(expected_version),
    }
}

pub fn remove_versioned(id: NodeId, expected_version: u64) -> AppOp {
    AppOp::Remove {
        id,
        expected_version: Some(expected_version),
    }
}

pub fn attach(g: &mut G, actor: Actor) -> ClientId {
    let (client, _) = g.connect(actor);
    let out = g.handle_envelope(
        client,
        Envelope {
            action_id: 1,
            expected_version: None,
            action: Action::Session(SessionOp::Attach { last_seq: None }),
        },
    );
    assert!(
        out.iter()
            .any(|d| d.client == client && matches!(d.event, Event::Ack { action_id: 1, .. })),
        "attach phải Ack"
    );
    client
}

pub fn send(g: &mut G, client: ClientId, action_id: u64, action: Action) -> Vec<Event> {
    g.handle_envelope(
        client,
        Envelope {
            action_id,
            expected_version: None,
            action,
        },
    )
    .into_iter()
    .map(|d| d.event)
    .collect()
}

pub fn has_ack(events: &[Event], action_id: u64) -> bool {
    events
        .iter()
        .any(|e| matches!(e, Event::Ack { action_id: a, .. } if *a == action_id))
}

pub fn has_upsert(events: &[Event], id: NodeId) -> bool {
    events
        .iter()
        .any(|e| matches!(e, Event::Upsert { node, .. } if node.id == id))
}

pub fn has_remove(events: &[Event], id: NodeId) -> bool {
    events
        .iter()
        .any(|e| matches!(e, Event::Remove { id: r, .. } if *r == id))
}

pub fn last_audit(g: &G) -> &vifast_gateway_core::AuditEntry {
    g.policy().audit_log().last().expect("phải có audit")
}

pub fn last_reject_code(g: &G) -> Option<&'static str> {
    match last_audit(g).outcome {
        AuditOutcome::Rejected(code) => Some(code),
        _ => None,
    }
}

pub fn reject_eq(res: Result<impl core::fmt::Debug, AppRejectCode>, code: AppRejectCode) {
    match res {
        Err(got) => assert_eq!(got, code, "mã reject"),
        Ok(v) => panic!("mong đợi {code:?}, nhận Ok({v:?})"),
    }
}

/// Request app bridge encode/decode roundtrip qua đúng codec (dùng trong self-test/guest).
pub fn roundtrip_req(req: &AppRequest) -> AppRequest {
    let bytes = vifast_ui_proto::appbr::encode_app_request(req);
    vifast_ui_proto::appbr::decode_app_request(&bytes).expect("decode app request")
}

/// Engine giả: preedit `<raw>`; finish `[raw]`.
pub struct MarkerEngine;

pub struct MarkerSession {
    pub raw: String,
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
            let out = String::from("[raw]");
            self.raw.clear();
            Some(out)
        }
    }
    fn cancel(&mut self) {
        self.raw.clear();
    }
}
