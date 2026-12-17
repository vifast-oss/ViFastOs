// SPDX-License-Identifier: MIT OR Apache-2.0
//! `vifast-uigw-guest` (`KT-831`, `D2-373` / U3-4).
//!
//! Guest-side Headless UI Gateway for `product-desktop / profile-general`.
//! `no_std + alloc`, `#![forbid(unsafe_code)]`.
//!
//! Guest là authority duy nhất: Policy + Audit + Confirm chạy ở đây.
//! Host (`tools/vifast-uigw hub --desktop-relay`) chỉ là cầu nối WS <-> serial COBS.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::string::String;
use alloc::vec::Vec;

use vifast_gateway_core::store::TreeStore;
use vifast_gateway_core::{AppBackend, Delivery, Gateway, Policy};
use vifast_ui_proto::{
    decode_envelope, encode_event, frame, Action, ActionId, Actor, ClientId, Envelope, Event, Node,
    NodeId, Role, SessionOp, Value,
};

const MAX_TEXT: usize = 256;

fn push_line(out: &mut String, line: &str) {
    if !out.is_empty() {
        out.push('\n');
    }
    out.push_str(line);
}

fn slice_to_string(bytes: &[u8]) -> String {
    let mut s = String::new();
    for &b in bytes {
        s.push(if b.is_ascii_graphic() || b == b' ' {
            b as char
        } else {
            ' '
        });
    }
    s
}

/// Backend desktop nhỏ cho guest.
pub struct DesktopBackend {
    terminal: NodeId,
    files_window: NodeId,
    selected_file: Option<NodeId>,
    term_text: String,
}

impl DesktopBackend {
    pub fn new() -> Self {
        Self {
            terminal: 0,
            files_window: 0,
            selected_file: None,
            term_text: String::from("ViFast desktop\n"),
        }
    }

    pub fn terminal_id(&self) -> NodeId {
        self.terminal
    }
    pub fn files_window_id(&self) -> NodeId {
        self.files_window
    }
    pub fn selected_file(&self) -> Option<NodeId> {
        self.selected_file
    }

    fn set_term(&mut self, text: &str, tree: &mut TreeStore) {
        self.term_text.clear();
        let bytes = text.as_bytes();
        let start = bytes.len().saturating_sub(MAX_TEXT);
        self.term_text.push_str(&slice_to_string(&bytes[start..]));
        let t = self.term_text.clone();
        let term = self.terminal;
        if term != 0 {
            let _ = tree.update_node(term, |n| {
                n.value = Value::Text(t);
            });
        }
    }

    fn select_file(&mut self, node: NodeId, tree: &mut TreeStore) -> bool {
        let Some(n) = tree.get(node) else {
            return false;
        };
        if n.role != Role::ListItem {
            return false;
        }
        let old = self.selected_file;
        self.selected_file = Some(node);
        if let Some(old_id) = old {
            let _ = tree.update_node(old_id, |n| n.state &= !vifast_ui_proto::state::SELECTED);
        }
        let _ = tree.update_node(node, |n| n.state |= vifast_ui_proto::state::SELECTED);
        let label = tree
            .get(node)
            .and_then(|n| n.label.clone())
            .unwrap_or_else(|| String::from("?"));
        let mut txt = String::from("selected: ");
        txt.push_str(&label);
        let mut merged = self.term_text.clone();
        if !merged.ends_with(&txt) {
            push_line(&mut merged, &txt);
            self.set_term(&merged, tree);
        }
        true
    }

    fn delete_file(&mut self, node: NodeId, tree: &mut TreeStore) -> bool {
        let Some(n) = tree.get(node) else {
            return false;
        };
        if n.role != Role::ListItem {
            return false;
        }
        let label = n.label.clone().unwrap_or_else(|| String::from("?"));
        if !tree.remove_subtree(node) {
            return false;
        }
        if self.selected_file == Some(node) {
            self.selected_file = None;
            // select first remaining file if any
            let files = self.files_window;
            if let Some(win) = tree.get(files) {
                let first = win.children.iter().copied().find(|&cid| {
                    tree.get(cid)
                        .map(|c| c.role == Role::ListItem)
                        .unwrap_or(false)
                });
                if let Some(fid) = first {
                    self.selected_file = Some(fid);
                    let _ = tree.update_node(fid, |n| n.state |= vifast_ui_proto::state::SELECTED);
                }
            }
        }
        let mut merged = self.term_text.clone();
        let mut line = String::from("deleted: ");
        line.push_str(&label);
        push_line(&mut merged, &line);
        self.set_term(&merged, tree);
        true
    }
}

impl Default for DesktopBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl AppBackend for DesktopBackend {
    fn init(&mut self, tree: &mut TreeStore) {
        let root = tree.root();
        let term = tree
            .add_node(
                root,
                Role::Terminal,
                Some("Terminal"),
                Value::Text(String::from("ViFast desktop\n")),
                &["set_value"],
            )
            .unwrap_or(1);
        let files = tree
            .add_node(root, Role::Window, Some("Files"), Value::None, &[])
            .unwrap_or(term);
        let _proc = tree.add_node(root, Role::Window, Some("Processes"), Value::None, &[]);
        let hello = tree
            .add_node(
                files,
                Role::ListItem,
                Some("hello.txt"),
                Value::Text(String::from("hello")),
                &["open", "delete"],
            )
            .unwrap_or(files);
        let _notes = tree.add_node(
            files,
            Role::ListItem,
            Some("notes.txt"),
            Value::Text(String::from("notes")),
            &["open", "delete"],
        );
        self.terminal = term;
        self.files_window = files;
        self.selected_file = Some(hello);
        let _ = tree.update_node(hello, |n| n.state |= vifast_ui_proto::state::SELECTED);
        self.term_text = String::from("ViFast desktop\n");
    }

    fn handle(
        &mut self,
        action: &Action,
        _actor: Actor,
        tree: &mut TreeStore,
    ) -> Result<String, String> {
        match action {
            Action::Invoke { node, name, .. } => match name.as_str() {
                "open" | "select" => {
                    if self.select_file(*node, tree) {
                        Ok(String::from("selected"))
                    } else {
                        Err(String::from("unknown node"))
                    }
                }
                "delete" | "remove" => {
                    if self.delete_file(*node, tree) {
                        Ok(String::from("deleted"))
                    } else {
                        Err(String::from("unknown node"))
                    }
                }
                _ => Err(String::from("unknown action")),
            },
            Action::SetValue { node, value } => {
                if *node == self.terminal {
                    if let Value::Text(t) = value {
                        self.set_term(t, tree);
                        return Ok(String::from("terminal"));
                    }
                }
                Ok(String::from("set"))
            }
            Action::Focus { node } => {
                let _ = self.select_file(*node, tree);
                Ok(String::from("focus"))
            }
            Action::Key { .. } => Ok(String::from("key")),
            Action::Session(_) => Ok(String::from("session")),
        }
    }
}

#[derive(Clone, Debug)]
pub struct PendingConfirm {
    pub ticket: u64,
    pub node: Option<NodeId>,
    pub summary: String,
}

#[derive(Clone, Debug, Default)]
pub struct FeedResult {
    pub changed: bool,
    pub text: Vec<u8>,
    pub frames_ok: usize,
    pub frames_bad: usize,
}

/// Guest gateway wrapper dùng bởi `termsrv` desktop.
pub struct GuestDesktop {
    pub gw: Gateway<DesktopBackend>,
    local_client: ClientId,
    remote_client: ClientId,
    next_action_id: ActionId,
    pending: Option<PendingConfirm>,
    out: Vec<Vec<u8>>,
    frame_buf: Vec<u8>,
    frame_open: bool,
    frame_overflow: bool,
}

impl GuestDesktop {
    pub fn new() -> Self {
        let mut gw = Gateway::new(
            DesktopBackend::new(),
            "ViFastOs Desktop",
            150,
            Policy::new(120),
        );
        let (local_client, local_hello) = gw.connect(Actor::Local);
        let (remote_client, remote_hello) = gw.connect(Actor::Agent(1));
        let mut s = Self {
            gw,
            local_client,
            remote_client,
            next_action_id: 1,
            pending: None,
            out: Vec::new(),
            frame_buf: Vec::new(),
            frame_open: false,
            frame_overflow: false,
        };
        // local attach
        let _ = local_hello;
        let local_attach = Envelope {
            action_id: s.next_action_id,
            expected_version: None,
            action: Action::Session(SessionOp::Attach { last_seq: None }),
        };
        s.next_action_id += 1;
        let _ = s.gw.handle_envelope(s.local_client, local_attach);

        // remote attach + emit hello/snapshot to serial
        s.capture_delivery(remote_hello, None);
        let remote_attach = Envelope {
            action_id: s.next_action_id,
            expected_version: None,
            action: Action::Session(SessionOp::Attach { last_seq: None }),
        };
        s.next_action_id += 1;
        let ds = s.gw.handle_envelope(s.remote_client, remote_attach);
        s.capture_deliveries(ds, None);
        s.push_snapshot_to_remote();
        s
    }

    pub fn nodes(&self) -> Vec<Node> {
        self.gw.tree().snapshot()
    }

    pub fn pending_confirm(&self) -> Option<&PendingConfirm> {
        self.pending.as_ref()
    }
    pub fn take_pending_node(&self) -> Option<NodeId> {
        self.pending.as_ref().and_then(|p| p.node)
    }
    pub fn clear_pending(&mut self) {
        self.pending = None;
    }

    pub fn drain_out(&mut self) -> Vec<Vec<u8>> {
        core::mem::take(&mut self.out)
    }

    fn push_frame(&mut self, payload: &[u8]) {
        // COBS frame with leading 0x00 boundary + encoded frame (encode() already appends trailing 0x00).
        let mut out = Vec::with_capacity(payload.len() + payload.len() / 254 + 4);
        out.push(0x00);
        let cobs = frame::encode(payload);
        out.extend_from_slice(&cobs);
        self.out.push(out);
    }

    fn capture_delivery(&mut self, d: Delivery, origin_node: Option<NodeId>) {
        if d.client == self.remote_client {
            let bytes = encode_event(&d.event);
            self.push_frame(&bytes);
        }
        match &d.event {
            Event::ConfirmRequest {
                ticket, summary, ..
            } => {
                self.pending = Some(PendingConfirm {
                    ticket: *ticket,
                    node: origin_node.or_else(|| self.pending.as_ref().and_then(|p| p.node)),
                    summary: summary.clone(),
                });
            }
            Event::Ack { .. } => {
                // A confirm approve/reject ack to local is fine; pending cleared by explicit methods.
            }
            _ => {}
        }
    }

    fn capture_deliveries(&mut self, ds: Vec<Delivery>, origin_node: Option<NodeId>) {
        for d in ds {
            self.capture_delivery(d, origin_node);
        }
    }

    pub fn push_snapshot_to_remote(&mut self) {
        let nodes = self.gw.tree().snapshot();
        let root = self.gw.tree().root();
        let ev = Event::Snapshot {
            seq: self.gw.seq(),
            root,
            nodes,
        };
        let bytes = encode_event(&ev);
        self.push_frame(&bytes);
    }

    fn next_action(&mut self) -> ActionId {
        let id = self.next_action_id;
        self.next_action_id += 1;
        id
    }

    fn send_local_action(&mut self, action: Action, origin_node: Option<NodeId>) {
        let env = Envelope {
            action_id: self.next_action(),
            expected_version: None,
            action,
        };
        let ds = self.gw.handle_envelope(self.local_client, env);
        self.capture_deliveries(ds, origin_node);
    }

    fn send_remote_envelope(&mut self, env: Envelope) {
        let origin_node = match &env.action {
            Action::Invoke { node, .. }
            | Action::SetValue { node, .. }
            | Action::Focus { node }
            | Action::Key { node, .. } => Some(*node),
            Action::Session(_) => None,
        };
        let ds = self.gw.handle_envelope(self.remote_client, env);
        self.capture_deliveries(ds, origin_node);
    }

    /// Cập nhật text terminal trong cây qua action local.
    pub fn sync_terminal_text(&mut self, text: &str) {
        let terminal = self.gw.backend().terminal_id();
        if terminal != 0 {
            let t = text;
            let _ = self.gw.tree_mut().update_node(terminal, |n| {
                n.value = Value::Text(String::from(t));
            });
        }
    }

    pub fn set_terminal_text(&mut self, text: &str) {
        self.sync_terminal_text(text);
    }

    pub fn select_file_node(&mut self, node: NodeId) {
        let action = Action::Invoke {
            node,
            name: String::from("open"),
            arg: Value::None,
        };
        self.send_local_action(action, Some(node));
    }

    pub fn delete_file_node(&mut self, node: NodeId) {
        let action = Action::Invoke {
            node,
            name: String::from("delete"),
            arg: Value::None,
        };
        self.send_local_action(action, Some(node));
    }

    pub fn confirm_approve(&mut self) {
        let Some(p) = self.pending.take() else {
            return;
        };
        let action = Action::Session(SessionOp::Confirm {
            ticket: p.ticket,
            approve: true,
        });
        self.send_local_action(action, p.node);
        self.push_snapshot_to_remote();
    }

    pub fn confirm_reject(&mut self) {
        let Some(p) = self.pending.take() else {
            return;
        };
        let action = Action::Session(SessionOp::Confirm {
            ticket: p.ticket,
            approve: false,
        });
        self.send_local_action(action, p.node);
    }

    pub fn file_nodes(&self) -> Vec<Node> {
        let mut out = Vec::new();
        let files = self.gw.backend().files_window_id();
        if let Some(win) = self.gw.tree().get(files) {
            for &cid in &win.children {
                if let Some(n) = self.gw.tree().get(cid) {
                    if n.role == Role::ListItem {
                        out.push(n.clone());
                    }
                }
            }
        }
        out
    }

    pub fn selected_file_node(&self) -> Option<NodeId> {
        self.gw.backend().selected_file()
    }

    pub fn find_file_node(&self, index: usize) -> Option<NodeId> {
        self.file_nodes().get(index).map(|n| n.id)
    }

    /// Feed raw serial bytes. Returns plain text bytes to forward to shell.
    pub fn feed_serial(&mut self, bytes: &[u8]) -> FeedResult {
        let mut res = FeedResult::default();
        for &b in bytes {
            if b == 0 {
                if self.frame_open {
                    if self.frame_overflow {
                        res.frames_bad += 1;
                    } else if !self.frame_buf.is_empty() {
                        match frame::decode(&self.frame_buf) {
                            Ok(payload) => match decode_envelope(&payload) {
                                Ok(env) => {
                                    self.send_remote_envelope(env);
                                    res.frames_ok += 1;
                                    res.changed = true;
                                }
                                Err(_) => {
                                    res.frames_bad += 1;
                                }
                            },
                            Err(_) => {
                                res.frames_bad += 1;
                            }
                        }
                    }
                    self.frame_buf.clear();
                    self.frame_open = false;
                    self.frame_overflow = false;
                } else {
                    self.frame_open = true;
                    self.frame_buf.clear();
                    self.frame_overflow = false;
                }
                continue;
            }
            if self.frame_open {
                if self.frame_buf.len() < frame::MAX_FRAME + frame::MAX_FRAME / 254 + 2 {
                    self.frame_buf.push(b);
                } else {
                    self.frame_overflow = true;
                }
            } else {
                res.text.push(b);
            }
        }
        res
    }
}

impl Default for GuestDesktop {
    fn default() -> Self {
        Self::new()
    }
}
