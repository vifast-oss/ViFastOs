// SPDX-License-Identifier: MIT OR Apache-2.0
//! Client WebSocket dùng cho Agent CLI và harness kiểm thử E2E ngữ nghĩa.

use std::io;
use std::net::TcpStream;
use std::time::Duration;

use vifast_gateway_core::ClientMirror;
use vifast_ui_proto::{
    decode_event, encode_envelope, Action, Actor, ClientId, Envelope, Event, NodeId, Role, Seq,
    SessionOp, Value,
};

use crate::ws::{self, WsFrame};

pub struct GatewayClient {
    stream: TcpStream,
    pub client_id: ClientId,
    pub actor: Actor,
    pub mirror: ClientMirror,
    /// Số lần **thấy `Snapshot`** trên dây (kể cả lần bị `call`/`attach` "nuốt" trước `Ack`) —
    /// cần để phân biệt "nối lại bằng delta" và "rơi khỏi cửa sổ ⇒ gateway gửi Snapshot".
    pub snapshots: u32,
    next_action_id: u64,
}

impl GatewayClient {
    pub fn connect(addr: &str, role: &str, id: u32) -> io::Result<Self> {
        let path = format!("/ws?role={role}&id={id}");
        let stream = ws::client_handshake(addr, &path)?;
        stream.set_read_timeout(Some(Duration::from_secs(5)))?;
        let mut cli = Self {
            stream,
            client_id: 0,
            actor: Actor::Remote(id),
            mirror: ClientMirror::new(),
            snapshots: 0,
            next_action_id: 1,
        };
        let hello = cli.recv_event()?;
        if let Event::Hello { client, actor } = hello {
            cli.client_id = client;
            cli.actor = actor;
        }
        Ok(cli)
    }

    pub fn send(&mut self, expected_version: Option<u64>, action: Action) -> io::Result<u64> {
        let aid = self.next_action_id;
        self.next_action_id += 1;
        let bytes = encode_envelope(&Envelope {
            action_id: aid,
            expected_version,
            action,
        });
        ws::write_frame(
            &mut self.stream,
            0x2,
            &bytes,
            Some([0x13, 0x37, 0xCA, 0xFE]),
        )?;
        Ok(aid)
    }

    pub fn recv_event(&mut self) -> io::Result<Event> {
        loop {
            match ws::read_frame(&mut self.stream, false)? {
                WsFrame::Binary(b) => {
                    let ev = decode_event(&b).map_err(|e| {
                        io::Error::new(io::ErrorKind::InvalidData, format!("{e:?}"))
                    })?;
                    if matches!(&ev, Event::Snapshot { .. }) {
                        self.snapshots = self.snapshots.saturating_add(1);
                    }
                    self.mirror.apply(&ev);
                    return Ok(ev);
                }
                WsFrame::Ping(p) => {
                    ws::write_frame(&mut self.stream, 0xA, &p, Some([1, 2, 3, 4]))?;
                }
                WsFrame::Pong(_) => {}
                WsFrame::Close => {
                    return Err(io::Error::new(io::ErrorKind::ConnectionReset, "closed"));
                }
            }
        }
    }

    /// Gửi hành động và chờ tới khi nhận đúng `Ack(aid)` hoặc `Rejected(aid, ..)`.
    pub fn call(&mut self, expected_version: Option<u64>, action: Action) -> io::Result<Event> {
        let aid = self.send(expected_version, action)?;
        loop {
            let ev = self.recv_event()?;
            match &ev {
                Event::Ack { action_id, .. } | Event::Rejected { action_id, .. }
                    if *action_id == aid =>
                {
                    return Ok(ev);
                }
                _ => {}
            }
        }
    }

    pub fn attach(&mut self, last_seq: Option<Seq>) -> io::Result<Event> {
        self.call(None, Action::Session(SessionOp::Attach { last_seq }))
    }

    pub fn request_write(&mut self) -> io::Result<Event> {
        self.call(None, Action::Session(SessionOp::RequestWrite))
    }

    pub fn find_by_role(&self, role: Role) -> Option<NodeId> {
        self.mirror
            .nodes
            .values()
            .find(|n| n.role == role)
            .map(|n| n.id)
    }

    pub fn run_terminal_cmd(&mut self, cmd: &str) -> io::Result<Event> {
        let term = self
            .find_by_role(Role::Terminal)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "không thấy nút Terminal"))?;
        self.call(
            None,
            Action::Invoke {
                node: term,
                name: String::from("run"),
                arg: Value::Text(String::from(cmd)),
            },
        )
    }
}
