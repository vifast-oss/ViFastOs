// SPDX-License-Identifier: MIT OR Apache-2.0
//! Thông điệp protocol UI v1: kiểu dữ liệu + mã hoá/giải mã.
//!
//! Bất biến bảo mật: `Envelope` của client **không** mang `Actor`. Gateway gán actor theo danh tính
//! kết nối (seat local, phiên remote đã xác thực, token agent). Client tự xưng `Local` là vô nghĩa.

use alloc::string::String;
use alloc::vec::Vec;

use crate::codec::{DecodeError, Reader, Writer};
use crate::input::{
    read_input_action, read_input_event, write_input_action, write_input_event, InputAction,
    InputEvent,
};

/// Phiên bản protocol. Thêm biến thể/trường **chỉ** bằng cách tăng số này hoặc thêm thẻ mới; không
/// đổi nghĩa thẻ cũ.
pub const PROTOCOL_VERSION: u16 = 1;

pub type NodeId = u32;
pub type Seq = u64;
pub type ActionId = u64;
pub type ClientId = u32;

/// Vai trò ngữ nghĩa của nút. Không gắn với widget cụ thể; renderer tự ánh xạ.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Root,
    Window,
    Terminal,
    List,
    ListItem,
    Button,
    TextField,
    Label,
    Group,
    /// Vai trò từ phiên bản mới hơn: giữ nguyên mã để renderer cũ vẫn hiện được nhãn.
    Unknown(u16),
}

impl Role {
    pub fn code(self) -> u16 {
        match self {
            Role::Root => 0,
            Role::Window => 1,
            Role::Terminal => 2,
            Role::List => 3,
            Role::ListItem => 4,
            Role::Button => 5,
            Role::TextField => 6,
            Role::Label => 7,
            Role::Group => 8,
            Role::Unknown(c) => c,
        }
    }
    pub fn from_code(c: u16) -> Role {
        match c {
            0 => Role::Root,
            1 => Role::Window,
            2 => Role::Terminal,
            3 => Role::List,
            4 => Role::ListItem,
            5 => Role::Button,
            6 => Role::TextField,
            7 => Role::Label,
            8 => Role::Group,
            c => Role::Unknown(c),
        }
    }
}

/// Bit trạng thái của nút.
pub mod state {
    pub const ENABLED: u32 = 1;
    pub const FOCUSED: u32 = 2;
    pub const SELECTED: u32 = 4;
    pub const BUSY: u32 = 8;
    pub const READONLY: u32 = 16;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    None,
    Text(String),
    Int(i64),
    Bool(bool),
}

/// Nút của cây ngữ nghĩa. `id` ổn định, không tái sử dụng; `version` tăng mỗi lần nút đổi.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    pub id: NodeId,
    pub parent: Option<NodeId>,
    pub role: Role,
    pub label: Option<String>,
    pub value: Value,
    /// Tên hành động nút chấp nhận cho `Action::Invoke` (ví dụ `run`, `open`, `delete`).
    pub actions: Vec<String>,
    pub state: u32,
    pub children: Vec<NodeId>,
    pub version: u64,
}

impl Node {
    pub fn new(id: NodeId, parent: Option<NodeId>, role: Role) -> Self {
        Node {
            id,
            parent,
            role,
            label: None,
            value: Value::None,
            actions: Vec::new(),
            state: state::ENABLED,
            children: Vec::new(),
            version: 0,
        }
    }
}

/// Ai gửi hành động — do gateway gán, không do client khai.
///
/// **`KT-870`** (theo `KT-869`, `D2-393`): `App(u32)` = id instance app ngoài (tăng đơn điệu,
/// không tái dùng), **append-only** tag 3; app không phải client/không có đường WS
/// (`parse_ws_actor`/Bearer không tạo ra `Actor::App`), chỉ dùng cho audit/lifecycle app.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Actor {
    Local,
    Remote(u32),
    Agent(u32),
    App(u32),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SessionOp {
    /// Gắn vào phiên; `last_seq` có ⇒ gateway gửi delta nếu còn trong log, không thì snapshot.
    Attach {
        last_seq: Option<Seq>,
    },
    Detach,
    Heartbeat,
    RequestWrite,
    ReleaseWrite,
    /// Người (actor `Local`) duyệt/từ chối một hành động đang chờ xác nhận.
    Confirm {
        ticket: u64,
        approve: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Invoke {
        node: NodeId,
        name: String,
        arg: Value,
    },
    SetValue {
        node: NodeId,
        value: Value,
    },
    Focus {
        node: NodeId,
    },
    Key {
        node: NodeId,
        key: String,
    },
    /// **`KT-879`** — input raw-key/IME có kiểu (thẻ dây mới **6**): thay `Action::Key` trên đường
    /// sản phẩm. `Action::Key` cũ giữ **legacy** (chuỗi `key`, không raw key/field kind/preedit).
    Input(InputAction),
    /// **`KT-841b`** (`DM-04`) — đổi kích thước logic của terminal (thẻ dây mới **5**; không
    /// mang `NodeId`: đích là nút `Role::Terminal` duy nhất trong cây). Là hành động ghi ⇒ cần
    /// writer lease; biên do authority `termsrv` quyết (`InvalidArgument`). `expected_version`
    /// (nếu có) so với `version` của nút `Terminal`.
    Resize {
        cols: u32,
        rows: u32,
    },
    Session(SessionOp),
}

impl Action {
    /// Hành động có ghi trạng thái chung không (cần writer lease).
    pub fn is_write(&self) -> bool {
        matches!(
            self,
            Action::Invoke { .. }
                | Action::SetValue { .. }
                | Action::Key { .. }
                | Action::Resize { .. }
        ) || matches!(self, Action::Input(ia) if ia.is_write())
    }
    pub fn node(&self) -> Option<NodeId> {
        match self {
            Action::Invoke { node, .. }
            | Action::SetValue { node, .. }
            | Action::Focus { node }
            | Action::Key { node, .. } => Some(*node),
            Action::Input(ia) => ia.node(),
            Action::Resize { .. } | Action::Session(_) => None,
        }
    }
}

/// Thông điệp client → gateway.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Envelope {
    /// Client sinh, duy nhất trong phạm vi actor ⇒ gateway khử trùng (idempotent).
    pub action_id: ActionId,
    /// Có ⇒ gateway từ chối nếu `version` của nút đích khác (lạc quan, chống ghi đè).
    pub expected_version: Option<u64>,
    pub action: Action,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RejectReason {
    VersionMismatch {
        current: u64,
    },
    NoWriteLease,
    Forbidden,
    UnknownNode,
    UnknownAction,
    NeedsConfirmation {
        ticket: u64,
    },
    RateLimited,
    NotAttached,
    Denied,
    App(String),
    /// **`KT-879`** — raw key/surrounding không có focus hoặc session/node lệch focus.
    NotFocused,
    /// **`KT-879`** — field kind không compose/không nhận text cho hành động này.
    Unsupported,
    /// **`KT-879`** — hàng đợi raw key đầy (có biên + đếm, không ghi đè im lặng).
    InputOverflow,
    /// **`KT-879`** — lỗi input có tên (mã ổn định, **không** chứa nội dung phím/text).
    Input(String),
}

/// Thông điệp gateway → client. `Upsert`/`Remove`/`Lease` nằm trong log có `seq` liên tục;
/// client thấy hở `seq` ⇒ gửi lại `Attach { last_seq }`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    Hello {
        client: ClientId,
        actor: Actor,
    },
    Snapshot {
        seq: Seq,
        root: NodeId,
        nodes: Vec<Node>,
    },
    Upsert {
        seq: Seq,
        node: Node,
    },
    Remove {
        seq: Seq,
        id: NodeId,
    },
    Lease {
        seq: Seq,
        holder: Option<(ClientId, Actor)>,
    },
    Ack {
        action_id: ActionId,
        seq: Seq,
    },
    Rejected {
        action_id: ActionId,
        reason: RejectReason,
    },
    ConfirmRequest {
        ticket: u64,
        actor: Actor,
        summary: String,
    },
    /// **`KT-879`** — sự kiện input/IME (Focus/Preedit/Commit/Replace/PassThrough…). **Không**
    /// vào EventLog/`seq`; `Preedit` chỉ cho renderer, không vào cây/audit.
    Input(InputEvent),
}

impl Event {
    /// `seq` của sự kiện thuộc log (dùng để phát hiện hở).
    pub fn log_seq(&self) -> Option<Seq> {
        match self {
            Event::Upsert { seq, .. } | Event::Remove { seq, .. } | Event::Lease { seq, .. } => {
                Some(*seq)
            }
            _ => None,
        }
    }
}

// ------------------------------------------------------------------ mã hoá

fn w_value(w: &mut Writer, v: &Value) {
    match v {
        Value::None => w.u8(0),
        Value::Text(s) => {
            w.u8(1);
            w.str(s);
        }
        Value::Int(i) => {
            w.u8(2);
            w.iv(*i);
        }
        Value::Bool(b) => {
            w.u8(3);
            w.bool(*b);
        }
    }
}

fn r_value(r: &mut Reader<'_>) -> Result<Value, DecodeError> {
    Ok(match r.u8()? {
        0 => Value::None,
        1 => Value::Text(r.str()?),
        2 => Value::Int(r.iv()?),
        3 => Value::Bool(r.bool()?),
        t => return Err(DecodeError::BadTag(t)),
    })
}

fn w_actor(w: &mut Writer, a: Actor) {
    match a {
        Actor::Local => w.u8(0),
        Actor::Remote(id) => {
            w.u8(1);
            w.uv(u64::from(id));
        }
        Actor::Agent(id) => {
            w.u8(2);
            w.uv(u64::from(id));
        }
        Actor::App(id) => {
            w.u8(3);
            w.uv(u64::from(id));
        }
    }
}

fn r_actor(r: &mut Reader<'_>) -> Result<Actor, DecodeError> {
    Ok(match r.u8()? {
        0 => Actor::Local,
        1 => Actor::Remote(r.u32v()?),
        2 => Actor::Agent(r.u32v()?),
        3 => Actor::App(r.u32v()?),
        t => return Err(DecodeError::BadTag(t)),
    })
}

fn w_node(w: &mut Writer, n: &Node) {
    w.uv(u64::from(n.id));
    w.opt_uv(n.parent.map(u64::from));
    w.uv(u64::from(n.role.code()));
    w.opt_str(&n.label);
    w_value(w, &n.value);
    w.uv(n.actions.len() as u64);
    for a in &n.actions {
        w.str(a);
    }
    w.uv(u64::from(n.state));
    w.uv(n.children.len() as u64);
    for c in &n.children {
        w.uv(u64::from(*c));
    }
    w.uv(n.version);
}

fn r_node(r: &mut Reader<'_>) -> Result<Node, DecodeError> {
    let id = r.u32v()?;
    let parent = match r.opt_uv()? {
        None => None,
        Some(p) => Some(u32::try_from(p).map_err(|_| DecodeError::Overflow)?),
    };
    let role = Role::from_code(r.u16v()?);
    let label = r.opt_str()?;
    let value = r_value(r)?;
    let na = r.vec_len()?;
    let mut actions = Vec::new();
    for _ in 0..na {
        actions.push(r.str()?);
    }
    let state = r.u32v()?;
    let nc = r.vec_len()?;
    let mut children = Vec::new();
    for _ in 0..nc {
        children.push(r.u32v()?);
    }
    let version = r.uv()?;
    Ok(Node {
        id,
        parent,
        role,
        label,
        value,
        actions,
        state,
        children,
        version,
    })
}

fn w_reason(w: &mut Writer, x: &RejectReason) {
    match x {
        RejectReason::VersionMismatch { current } => {
            w.u8(0);
            w.uv(*current);
        }
        RejectReason::NoWriteLease => w.u8(1),
        RejectReason::Forbidden => w.u8(2),
        RejectReason::UnknownNode => w.u8(3),
        RejectReason::UnknownAction => w.u8(4),
        RejectReason::NeedsConfirmation { ticket } => {
            w.u8(5);
            w.uv(*ticket);
        }
        RejectReason::RateLimited => w.u8(6),
        RejectReason::NotAttached => w.u8(7),
        RejectReason::Denied => w.u8(8),
        RejectReason::App(s) => {
            w.u8(9);
            w.str(s);
        }
        RejectReason::NotFocused => w.u8(10),
        RejectReason::Unsupported => w.u8(11),
        RejectReason::InputOverflow => w.u8(12),
        RejectReason::Input(s) => {
            w.u8(13);
            w.str(s);
        }
    }
}

fn r_reason(r: &mut Reader<'_>) -> Result<RejectReason, DecodeError> {
    Ok(match r.u8()? {
        0 => RejectReason::VersionMismatch { current: r.uv()? },
        1 => RejectReason::NoWriteLease,
        2 => RejectReason::Forbidden,
        3 => RejectReason::UnknownNode,
        4 => RejectReason::UnknownAction,
        5 => RejectReason::NeedsConfirmation { ticket: r.uv()? },
        6 => RejectReason::RateLimited,
        7 => RejectReason::NotAttached,
        8 => RejectReason::Denied,
        9 => RejectReason::App(r.str()?),
        10 => RejectReason::NotFocused,
        11 => RejectReason::Unsupported,
        12 => RejectReason::InputOverflow,
        13 => RejectReason::Input(r.str()?),
        t => return Err(DecodeError::BadTag(t)),
    })
}

fn header(r: &mut Reader<'_>) -> Result<(), DecodeError> {
    let v = r.u16v()?;
    if v != PROTOCOL_VERSION {
        return Err(DecodeError::BadVersion(v));
    }
    Ok(())
}

/// Mã hoá thông điệp client → gateway.
pub fn encode_envelope(e: &Envelope) -> Vec<u8> {
    let mut w = Writer::new();
    w.uv(u64::from(PROTOCOL_VERSION));
    w.uv(e.action_id);
    w.opt_uv(e.expected_version);
    match &e.action {
        Action::Invoke { node, name, arg } => {
            w.u8(0);
            w.uv(u64::from(*node));
            w.str(name);
            w_value(&mut w, arg);
        }
        Action::SetValue { node, value } => {
            w.u8(1);
            w.uv(u64::from(*node));
            w_value(&mut w, value);
        }
        Action::Focus { node } => {
            w.u8(2);
            w.uv(u64::from(*node));
        }
        Action::Key { node, key } => {
            w.u8(3);
            w.uv(u64::from(*node));
            w.str(key);
        }
        Action::Input(ia) => {
            w.u8(6);
            write_input_action(&mut w, ia);
        }
        Action::Resize { cols, rows } => {
            w.u8(5);
            w.uv(u64::from(*cols));
            w.uv(u64::from(*rows));
        }
        Action::Session(op) => {
            w.u8(4);
            match op {
                SessionOp::Attach { last_seq } => {
                    w.u8(0);
                    w.opt_uv(*last_seq);
                }
                SessionOp::Detach => w.u8(1),
                SessionOp::Heartbeat => w.u8(2),
                SessionOp::RequestWrite => w.u8(3),
                SessionOp::ReleaseWrite => w.u8(4),
                SessionOp::Confirm { ticket, approve } => {
                    w.u8(5);
                    w.uv(*ticket);
                    w.bool(*approve);
                }
            }
        }
    }
    w.into_bytes()
}

/// Giải mã thông điệp client → gateway. Input bất kỳ: trả `Err`, không panic.
pub fn decode_envelope(b: &[u8]) -> Result<Envelope, DecodeError> {
    let mut r = Reader::new(b);
    header(&mut r)?;
    let action_id = r.uv()?;
    let expected_version = r.opt_uv()?;
    let action = match r.u8()? {
        0 => Action::Invoke {
            node: r.u32v()?,
            name: r.str()?,
            arg: r_value(&mut r)?,
        },
        1 => Action::SetValue {
            node: r.u32v()?,
            value: r_value(&mut r)?,
        },
        2 => Action::Focus { node: r.u32v()? },
        3 => Action::Key {
            node: r.u32v()?,
            key: r.str()?,
        },
        6 => Action::Input(read_input_action(&mut r)?),
        5 => Action::Resize {
            cols: r.u32v()?,
            rows: r.u32v()?,
        },
        4 => Action::Session(match r.u8()? {
            0 => SessionOp::Attach {
                last_seq: r.opt_uv()?,
            },
            1 => SessionOp::Detach,
            2 => SessionOp::Heartbeat,
            3 => SessionOp::RequestWrite,
            4 => SessionOp::ReleaseWrite,
            5 => SessionOp::Confirm {
                ticket: r.uv()?,
                approve: r.bool()?,
            },
            t => return Err(DecodeError::BadTag(t)),
        }),
        t => return Err(DecodeError::BadTag(t)),
    };
    r.finish()?;
    Ok(Envelope {
        action_id,
        expected_version,
        action,
    })
}

/// Mã hoá thông điệp gateway → client.
/// **KT-831** — ước lượng kích thước wire của một `Node` để đệm trước Writer (tránh chuỗi cấp
/// phát đôi trên heap nhỏ; chỉ là gợi ý, codec vẫn tự mở rộng nếu thiếu).
fn node_wire_hint(n: &Node) -> usize {
    let mut size = 24;
    if let Some(label) = &n.label {
        size += label.len() + 2;
    }
    for action in &n.actions {
        size += action.len() + 2;
    }
    size += n.children.len() * 2;
    size += match &n.value {
        Value::Text(text) => text.len() + 2,
        Value::Int(_) => 10,
        Value::Bool(_) => 2,
        Value::None => 1,
    };
    size
}

fn event_wire_hint(e: &Event) -> usize {
    let base = match e {
        Event::Snapshot { nodes, .. } => 32 + nodes.iter().map(node_wire_hint).sum::<usize>(),
        Event::Upsert { node, .. } => 32 + node_wire_hint(node),
        Event::ConfirmRequest { summary, .. } => 32 + summary.len() + 2,
        _ => 48,
    };
    base + base / 8 + 8
}

fn encode_event_body(w: &mut Writer, e: &Event) {
    w.uv(u64::from(PROTOCOL_VERSION));
    match e {
        Event::Hello { client, actor } => {
            w.u8(0);
            w.uv(u64::from(*client));
            w_actor(w, *actor);
        }
        Event::Snapshot { seq, root, nodes } => {
            w.u8(1);
            w.uv(*seq);
            w.uv(u64::from(*root));
            w.uv(nodes.len() as u64);
            for n in nodes {
                w_node(w, n);
            }
        }
        Event::Upsert { seq, node } => {
            w.u8(2);
            w.uv(*seq);
            w_node(w, node);
        }
        Event::Remove { seq, id } => {
            w.u8(3);
            w.uv(*seq);
            w.uv(u64::from(*id));
        }
        Event::Lease { seq, holder } => {
            w.u8(4);
            w.uv(*seq);
            match holder {
                None => w.u8(0),
                Some((c, a)) => {
                    w.u8(1);
                    w.uv(u64::from(*c));
                    w_actor(w, *a);
                }
            }
        }
        Event::Ack { action_id, seq } => {
            w.u8(5);
            w.uv(*action_id);
            w.uv(*seq);
        }
        Event::Rejected { action_id, reason } => {
            w.u8(6);
            w.uv(*action_id);
            w_reason(w, reason);
        }
        Event::ConfirmRequest {
            ticket,
            actor,
            summary,
        } => {
            w.u8(7);
            w.uv(*ticket);
            w_actor(w, *actor);
            w.str(summary);
        }
        Event::Input(ie) => {
            w.u8(8);
            write_input_event(w, ie);
        }
    }
}

pub fn encode_event(e: &Event) -> Vec<u8> {
    let mut w = Writer::with_capacity(event_wire_hint(e));
    encode_event_body(&mut w, e);
    w.into_bytes()
}

/// **`KT-846b`** — mã hoá `Event` vào bộ đệm sẵn có (guest tái dùng 1 `Vec` cho mọi
/// `Delivery` ra WS/serial, tránh cấp phát mới trên bump heap 64 KiB). Tương đương byte-for-byte
/// [`encode_event`].
pub fn encode_event_into(e: &Event, out: &mut Vec<u8>) {
    let mut w = Writer::from_vec(core::mem::take(out));
    encode_event_body(&mut w, e);
    *out = w.into_bytes();
}

/// **KT-831** — mã hoá payload `Event::Upsert` vào bộ đệm sẵn có, **không clone `Node`**
/// (fast path U-mode: gọi sau khi cây vừa đổi, nối tiếp vào `out` đang có).
pub fn encode_upsert_into(seq: Seq, node: &Node, out: &mut Vec<u8>) {
    let mut w = Writer::from_vec(core::mem::take(out));
    w.uv(u64::from(PROTOCOL_VERSION));
    w.u8(2);
    w.uv(seq);
    w_node(&mut w, node);
    *out = w.into_bytes();
}

/// Giải mã thông điệp gateway → client.
pub fn decode_event(b: &[u8]) -> Result<Event, DecodeError> {
    let mut r = Reader::new(b);
    header(&mut r)?;
    let ev = match r.u8()? {
        0 => Event::Hello {
            client: r.u32v()?,
            actor: r_actor(&mut r)?,
        },
        1 => {
            let seq = r.uv()?;
            let root = r.u32v()?;
            let n = r.vec_len()?;
            let mut nodes = Vec::new();
            for _ in 0..n {
                nodes.push(r_node(&mut r)?);
            }
            Event::Snapshot { seq, root, nodes }
        }
        2 => Event::Upsert {
            seq: r.uv()?,
            node: r_node(&mut r)?,
        },
        3 => Event::Remove {
            seq: r.uv()?,
            id: r.u32v()?,
        },
        4 => {
            let seq = r.uv()?;
            let holder = if r.bool()? {
                Some((r.u32v()?, r_actor(&mut r)?))
            } else {
                None
            };
            Event::Lease { seq, holder }
        }
        5 => Event::Ack {
            action_id: r.uv()?,
            seq: r.uv()?,
        },
        6 => Event::Rejected {
            action_id: r.uv()?,
            reason: r_reason(&mut r)?,
        },
        7 => Event::ConfirmRequest {
            ticket: r.uv()?,
            actor: r_actor(&mut r)?,
            summary: r.str()?,
        },
        8 => Event::Input(read_input_event(&mut r)?),
        t => return Err(DecodeError::BadTag(t)),
    };
    r.finish()?;
    Ok(ev)
}
