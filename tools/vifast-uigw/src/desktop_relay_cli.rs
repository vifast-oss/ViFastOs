// SPDX-License-Identifier: MIT OR Apache-2.0
//! `vifast-uigw hub --desktop-relay` (`KT-831`, `D2-373` / U3-4).
//!
//! Relay thuần giữa WebSocket (web/agent/CLI) và serial COBS của guest `vifast-uigw-guest`.
//! Guest là authority duy nhất (Gateway/Policy/Audit). Hub không tự quyết định policy.
//!
//! **KT-846a** — transport chỉ nhận `/ws?role=remote|agent&id=<u32>`; `role=local`, role lạ,
//! thiếu/hỏng role hoặc id bị **HTTP 403 trước upgrade** (Local chỉ console phần cứng guest,
//! không cấp qua mạng). Actor yêu cầu được xác thực và ghi ở transport relay; guest hiện chỉ có
//! **một** `remote_client` `Agent(1)` nên mọi WS client vẫn nhận `Hello`/`Lease` của `Agent(1)`
//! — tách actor thật trong guest thuộc `KT-846b` (WS/multiplex trực tiếp trong guest).

use std::collections::{BTreeMap, VecDeque};
use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::ExitCode;
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use vifast_ui_proto::frame;
use vifast_ui_proto::{
    decode_envelope, decode_event, encode_envelope, encode_event, Action, Actor, Envelope, Event,
    SessionOp,
};
use vifast_uigw::ws::{self, WsFrame};

const INDEX_HTML: &[u8] = include_bytes!("../web/index.html");
const PROTO_JS: &[u8] = include_bytes!("../web/proto.js");
const APP_JS: &[u8] = include_bytes!("../web/app.js");

type WsTx = mpsc::Sender<Vec<u8>>;

/// **KT-846a** — một WS client đã xác thực actor từ query.
struct WsClient {
    tx: WsTx,
    /// Actor transport đã xác thực từ query. Guest chưa nhận metadata này (chỉ có một
    /// `remote_client` Agent(1)); giữ ở đây để `KT-846b` nối tiếp và để log đối chiếu.
    actor: Actor,
}

/// **KT-845** (`DM-05`) — TTL writer lease của guest Gateway (`GuestDesktop::with_backend`:
/// `Gateway::new(..., 150, ...)`, tick 10 Hz ⇒ 15 s) và nhịp kiểm tra của relay.
///
/// Relay là chỗ duy nhất phân biệt được các WebSocket client: guest `Gateway` hiện chỉ có
/// **một** `ClientId` mạng (`remote_client`, `Actor::Agent(1)`), nên `Heartbeat`/envelope của
/// client B cũng cập nhật `last_heartbeat` của đúng client đó (làm lease của A không bao giờ
/// hết hạn) và đóng WS A không được guest biết. Vì vậy relay theo dõi **thời điểm cuối cùng
/// từng WS gửi frame** và, khi WS đang giữ lease im lặng quá TTL hoặc ngắt kết nối, gửi
/// `ReleaseWrite` thay client đó (đúng nghiệp vụ transport; policy/audit vẫn do guest quyết).
/// Khi `KT-846a` tách `Remote(id)`/`Agent(id)` theo từng WS, phần này chỉ còn là lưới an toàn.
const LEASE_TTL: Duration = Duration::from_millis(15_000);
const WATCHDOG_PERIOD: Duration = Duration::from_millis(200);
/// Tuổi tối đa của một `RequestWrite` chờ `Ack`/`Rejected` trước khi bỏ khỏi hàng đợi.
const PENDING_WRITE_TTL: Duration = Duration::from_millis(30_000);
/// Dải `action_id` của envelope tổng hợp do relay sinh (client không dùng tới).
const SYNTHETIC_ACTION_BASE: u64 = 0x8450_0000;

/// Một `RequestWrite` của WS `ws` (action id của chính client) đang chờ guest trả lời.
struct PendingWrite {
    ws: u64,
    action_id: u64,
    at: Instant,
}

struct RelayState {
    clients: BTreeMap<u64, WsClient>,
    next_id: u64,
    last_hello: Option<Vec<u8>>,
    last_snapshot: Option<Vec<u8>>,
    /// **KT-845** — lần cuối từng WS gửi frame nhị phân (mọi envelope, kể cả Heartbeat).
    last_seen: BTreeMap<u64, Instant>,
    /// **KT-845** — WS đang giữ writer lease phía guest (nếu là client mạng).
    lease_owner: Option<u64>,
    /// **KT-845** — RequestWrite đã chuyển tới guest, chưa có Ack/Rejected.
    pending_writes: VecDeque<PendingWrite>,
    next_synthetic: u64,
}

impl RelayState {
    fn new() -> Self {
        Self {
            clients: BTreeMap::new(),
            next_id: 1,
            last_hello: None,
            last_snapshot: None,
            last_seen: BTreeMap::new(),
            lease_owner: None,
            pending_writes: VecDeque::new(),
            next_synthetic: SYNTHETIC_ACTION_BASE,
        }
    }

    fn add(&mut self, tx: WsTx, actor: Actor) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        println!(
            "desktop-relay: ws client id={id} actor={actor:?} (requested; guest authority is single remote_client Agent(1) until KT-846b)"
        );
        self.clients.insert(id, WsClient { tx, actor });
        self.last_seen.insert(id, Instant::now());
        id
    }

    /// **KT-845** — bỏ WS; nếu nó đang giữ lease thì trả envelope `ReleaseWrite` để gửi guest.
    fn drop_client(&mut self, id: u64) -> Option<Vec<u8>> {
        if let Some(c) = self.clients.remove(&id) {
            println!(
                "desktop-relay: ws client id={id} actor={:?} disconnected",
                c.actor
            );
        }
        self.last_seen.remove(&id);
        self.pending_writes.retain(|p| p.ws != id);
        if self.lease_owner == Some(id) {
            self.lease_owner = None;
            Some(self.synthetic_release())
        } else {
            None
        }
    }

    /// **KT-845** — envelope `ReleaseWrite` thay client đã chết (guest là authority: nhả lease,
    /// phát `Event::Lease { holder: None }` + audit/Ack như mọi `Session`).
    fn synthetic_release(&mut self) -> Vec<u8> {
        self.next_synthetic = self.next_synthetic.wrapping_add(1);
        encode_envelope(&Envelope {
            action_id: self.next_synthetic,
            expected_version: None,
            action: Action::Session(SessionOp::ReleaseWrite),
        })
    }

    fn prune_pending(&mut self, now: Instant) {
        while let Some(front) = self.pending_writes.front() {
            if now.saturating_duration_since(front.at) >= PENDING_WRITE_TTL {
                self.pending_writes.pop_front();
            } else {
                break;
            }
        }
    }

    /// **KT-845** — ghi nhận frame WS gửi: cập nhật `last_seen`, và nếu là `RequestWrite` thì
    /// xếp hàng chờ `Ack` để biết đúng WS nào vừa được cấp lease.
    fn note_inbound(&mut self, id: u64, payload: &[u8], now: Instant) {
        self.last_seen.insert(id, now);
        self.prune_pending(now);
        if let Ok(env) = decode_envelope(payload) {
            if matches!(env.action, Action::Session(SessionOp::RequestWrite)) {
                self.pending_writes.push_back(PendingWrite {
                    ws: id,
                    action_id: env.action_id,
                    at: now,
                });
            }
        }
    }

    fn take_matching_pending(&mut self, action_id: u64) -> Option<u64> {
        let pos = self
            .pending_writes
            .iter()
            .position(|p| p.action_id == action_id)?;
        self.pending_writes.remove(pos).map(|p| p.ws)
    }

    /// **KT-845** — cập nhật chủ lease theo Event của guest.
    fn note_event(&mut self, ev: &Event) {
        match ev {
            Event::Lease {
                holder: Some((_, actor)),
                ..
            } => {
                if matches!(actor, Actor::Local) {
                    // Local preempt (kill switch) ⇒ WS không còn giữ lease.
                    self.lease_owner = None;
                } else if self.lease_owner.is_none() {
                    // Grant cho client mạng (hiện là remote_client duy nhất của guest):
                    // gán cho WS đầu tiên đang chờ RequestWrite (FIFO khớp thứ tự relay gửi).
                    if let Some(p) = self.pending_writes.front() {
                        self.lease_owner = Some(p.ws);
                    }
                }
            }
            Event::Lease { holder: None, .. } => {
                self.lease_owner = None;
            }
            Event::Ack { action_id, .. } => {
                if let Some(ws) = self.take_matching_pending(*action_id) {
                    if self.lease_owner.is_none() {
                        self.lease_owner = Some(ws);
                    }
                }
            }
            Event::Rejected { action_id, .. } => {
                let _ = self.take_matching_pending(*action_id);
            }
            _ => {}
        }
    }

    /// **KT-845** — WS đang giữ lease im lặng ≥ TTL ⇒ thu hồi theo dõi và trả envelope release.
    fn take_expired_owner(&mut self, now: Instant) -> Option<Vec<u8>> {
        let id = self.lease_owner?;
        let expired = match self.last_seen.get(&id) {
            Some(at) => now.saturating_duration_since(*at) >= LEASE_TTL,
            None => true,
        };
        if !expired {
            return None;
        }
        self.lease_owner = None;
        Some(self.synthetic_release())
    }

    fn broadcast(&mut self, payload: Vec<u8>) {
        let mut dead = Vec::new();
        for (id, c) in &self.clients {
            if c.tx.send(payload.clone()).is_err() {
                dead.push(*id);
            }
        }
        for id in dead {
            self.clients.remove(&id);
        }
    }
}

/// Trạng thái demux COBS trên dòng serial trộn text + frame.
/// Khớp với `GuestDesktop::feed_serial()` phía guest.
struct MixedDemux {
    frame_open: bool,
    frame_buf: Vec<u8>,
    overflow: bool,
    /// **KT-831** — gom dòng text ngoài COBS (`# …`) để `--serial-log` ghi nguyên dòng.
    text_buf: Vec<u8>,
}

impl MixedDemux {
    fn new() -> Self {
        Self {
            frame_open: false,
            frame_buf: Vec::new(),
            overflow: false,
            text_buf: Vec::new(),
        }
    }

    fn push(
        &mut self,
        bytes: &[u8],
        mut on_frame: impl FnMut(Vec<u8>),
        mut on_text: impl FnMut(&[u8]),
    ) {
        for &b in bytes {
            if b == 0 {
                if self.frame_open {
                    if !self.overflow && !self.frame_buf.is_empty() {
                        if let Ok(payload) = frame::decode(&self.frame_buf) {
                            on_frame(payload);
                        }
                    }
                    self.frame_buf.clear();
                    self.frame_open = false;
                    self.overflow = false;
                } else {
                    self.frame_open = true;
                    self.frame_buf.clear();
                    self.overflow = false;
                }
                continue;
            }
            if self.frame_open {
                if self.frame_buf.len() < frame::MAX_FRAME + frame::MAX_FRAME / 254 + 2 {
                    self.frame_buf.push(b);
                } else {
                    self.overflow = true;
                }
            } else if b == b'\n' {
                if self.text_buf.starts_with(b"# ") {
                    on_text(&self.text_buf);
                }
                self.text_buf.clear();
            } else if b != b'\r' && self.text_buf.len() < 512 {
                self.text_buf.push(b);
            }
        }
    }
}

fn write_http(
    mut stream: &TcpStream,
    status: &str,
    content_type: &str,
    body: &[u8],
) -> io::Result<()> {
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes())?;
    stream.write_all(body)?;
    stream.flush()
}

fn handle_ws_client(
    mut stream: TcpStream,
    state: Arc<Mutex<RelayState>>,
    serial_tx: mpsc::Sender<Vec<u8>>,
    actor: Actor,
) {
    let _ = stream.set_read_timeout(Some(Duration::from_millis(200)));
    let (tx, rx) = mpsc::channel::<Vec<u8>>();
    let id = {
        let mut st = state.lock().unwrap_or_else(|e| e.into_inner());
        // Replay hello/snapshot để GatewayClient connect() và web UI có state ngay.
        let hello = st.last_hello.clone().unwrap_or_else(|| {
            encode_event(&Event::Hello {
                client: 2,
                actor: Actor::Agent(1),
            })
        });
        let _ = tx.send(hello);
        if let Some(snap) = st.last_snapshot.clone() {
            let _ = tx.send(snap);
        }
        st.add(tx, actor)
    };

    let mut write_stream = match stream.try_clone() {
        Ok(s) => s,
        Err(_) => {
            let release = {
                let mut st = state.lock().unwrap_or_else(|e| e.into_inner());
                st.drop_client(id)
            };
            if let Some(payload) = release {
                let _ = serial_tx.send(payload);
            }
            return;
        }
    };
    let writer = thread::spawn(move || {
        while let Ok(payload) = rx.recv() {
            if ws::write_frame(&mut write_stream, 0x2, &payload, None).is_err() {
                break;
            }
        }
    });

    loop {
        match ws::read_frame(&mut stream, true) {
            Ok(WsFrame::Binary(payload)) => {
                // **KT-845** — cập nhật liveness/RequestWrite của đúng WS này trước khi chuyển
                // payload cho guest (guest chỉ thấy một `ClientId` mạng chung).
                {
                    let mut st = state.lock().unwrap_or_else(|e| e.into_inner());
                    st.note_inbound(id, &payload, Instant::now());
                }
                let _ = serial_tx.send(payload);
            }
            Ok(WsFrame::Ping(payload)) => {
                if let Ok(mut ws2) = stream.try_clone() {
                    let _ = ws::write_frame(&mut ws2, 0xA, &payload, None);
                }
            }
            Ok(WsFrame::Pong(_)) => {}
            Ok(WsFrame::Close) => break,
            Err(e)
                if e.kind() == io::ErrorKind::WouldBlock || e.kind() == io::ErrorKind::TimedOut =>
            {
                continue;
            }
            Err(_) => break,
        }
    }
    // **KT-845** — WS đóng/kill đột ngột: nếu đang giữ lease thì gửi `ReleaseWrite` thay nó
    // (guest phát `Event::Lease { holder: None }` ngay cho các client còn sống).
    let release = {
        let mut st = state.lock().unwrap_or_else(|e| e.into_inner());
        st.drop_client(id)
    };
    if let Some(payload) = release {
        let _ = serial_tx.send(payload);
    }
    drop(writer);
}

/// Bỏ phần query (`?…`) khỏi đường HTTP cho định tuyến — `/ws?role=local` ⇒ `/ws`.
fn path_only(path: &str) -> &str {
    path.split('?').next().unwrap_or(path)
}

/// Lỗi query vai ở relay — mọi biến thể đều trả HTTP 403 trước upgrade.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ActorQueryError {
    MissingRole,
    LocalForbidden,
    UnknownRole,
    MissingId,
    BadId,
}

impl ActorQueryError {
    fn name(self) -> &'static str {
        match self {
            ActorQueryError::MissingRole => "missing-role",
            ActorQueryError::LocalForbidden => "local-forbidden",
            ActorQueryError::UnknownRole => "unknown-role",
            ActorQueryError::MissingId => "missing-id",
            ActorQueryError::BadId => "bad-id",
        }
    }
}

/// **KT-846a** — query WS relay: chỉ `role=remote|agent&id=<u32>` được nhận. `role=local` bị
/// cấm tuyệt đối (Local chỉ console phần cứng guest); role lạ/thiếu role/thiếu id/id hỏng cũng
/// từ chối. Key trùng ⇒ phần tử cuối thắng (khớp `server.rs::parse_actor`).
fn parse_relay_actor(path: &str) -> Result<Actor, ActorQueryError> {
    let query = path.split_once('?').map(|(_, q)| q).unwrap_or("");
    let mut role: Option<&str> = None;
    let mut id: Option<&str> = None;
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            match k {
                "role" => role = Some(v),
                "id" => id = Some(v),
                _ => {}
            }
        }
    }
    let role = role.ok_or(ActorQueryError::MissingRole)?;
    let parse_id = |id: Option<&str>| -> Result<u32, ActorQueryError> {
        let raw = id.ok_or(ActorQueryError::MissingId)?;
        raw.parse().map_err(|_| ActorQueryError::BadId)
    };
    match role {
        "remote" => Ok(Actor::Remote(parse_id(id)?)),
        "agent" => Ok(Actor::Agent(parse_id(id)?)),
        "local" => Err(ActorQueryError::LocalForbidden),
        _ => Err(ActorQueryError::UnknownRole),
    }
}

fn handle_conn(
    mut stream: TcpStream,
    state: Arc<Mutex<RelayState>>,
    serial_tx: mpsc::Sender<Vec<u8>>,
) {
    let req = match ws::read_http_request(&mut stream) {
        Ok(r) => r,
        Err(_) => return,
    };
    // **`KT-831`** — Web UI luôn mở `ws://…/ws?role=local` (app.js); đường relay trước đây chỉ
    // khớp đúng `"/ws"` nên **trình duyệt không kết nối được** (`Mất kết nối`), còn driver harness
    // (`desktop_ws.js`) mở `/ws` trần nên không lộ. Bỏ query khi định tuyến (giữ nguyên mọi
    // route khác); token/role của relay không đổi — guest mới là authority.
    let path = path_only(&req.path);
    match (path, req.ws_key) {
        ("/ws", Some(key)) => {
            let actor = match parse_relay_actor(&req.path) {
                Ok(actor) => actor,
                Err(e) => {
                    let body = format!(
                        "forbidden: {} (chỉ nhận /ws?role=remote|agent&id=N)\n",
                        e.name()
                    );
                    let _ = write_http(
                        &stream,
                        "403 Forbidden",
                        "text/plain; charset=utf-8",
                        body.as_bytes(),
                    );
                    return;
                }
            };
            let accept = ws::ws_accept_key(&key);
            let resp = format!(
                "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
            );
            if stream.write_all(resp.as_bytes()).is_err() {
                return;
            }
            let _ = stream.flush();
            handle_ws_client(stream, state, serial_tx, actor);
        }
        ("/", None) => {
            let _ = write_http(&stream, "200 OK", "text/html; charset=utf-8", INDEX_HTML);
        }
        ("/proto.js", None) => {
            let _ = write_http(
                &stream,
                "200 OK",
                "application/javascript; charset=utf-8",
                PROTO_JS,
            );
        }
        ("/app.js", None) => {
            let _ = write_http(
                &stream,
                "200 OK",
                "application/javascript; charset=utf-8",
                APP_JS,
            );
        }
        _ => {
            let _ = write_http(
                &stream,
                "404 Not Found",
                "text/plain; charset=utf-8",
                b"not found",
            );
        }
    }
}

fn connect_tcp(spec: &str) -> io::Result<TcpStream> {
    let rest = spec.strip_prefix("tcp:").ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "desktop-relay cần serial tcp:HOST:PORT",
        )
    })?;
    let s = TcpStream::connect(rest)?;
    s.set_nodelay(true)?;
    s.set_read_timeout(Some(Duration::from_millis(100)))?;
    Ok(s)
}

pub fn run(
    bind: &str,
    serial_spec: &str,
    log_path: Option<&str>,
    serial_log_path: Option<&str>,
) -> ExitCode {
    // **`KT-867`** — relay dev (WS trần) cũng chỉ bind loopback; từ chối non-loopback trước khi bind.
    let bind_addr = match vifast_uigw::net_guard::parse_loopback_bind(bind) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("desktop-relay: từ chối bind {bind} trước khi bind: {e}");
            return ExitCode::from(2);
        }
    };
    let listener = match TcpListener::bind(bind_addr) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("desktop-relay: bind {bind}: {e}");
            return ExitCode::from(1);
        }
    };
    let serial = match connect_tcp(serial_spec) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("desktop-relay: serial {serial_spec}: {e}");
            return ExitCode::from(1);
        }
    };
    let mut serial_writer = match serial.try_clone() {
        Ok(s) => s,
        Err(e) => {
            eprintln!("desktop-relay: clone serial: {e}");
            return ExitCode::from(1);
        }
    };
    let mut serial_reader = serial;
    let mut log_file = match log_path {
        Some(p) => match std::fs::File::create(p) {
            Ok(f) => Some(f),
            Err(e) => {
                eprintln!("desktop-relay: log {p}: {e}");
                return ExitCode::from(1);
            }
        },
        None => None,
    };
    let mut serial_log_file = match serial_log_path {
        Some(p) => match std::fs::File::create(p) {
            Ok(f) => Some(f),
            Err(e) => {
                eprintln!("desktop-relay: serial-log {p}: {e}");
                return ExitCode::from(1);
            }
        },
        None => None,
    };

    let state = Arc::new(Mutex::new(RelayState::new()));
    let (serial_tx, serial_rx) = mpsc::channel::<Vec<u8>>();

    // serial reader -> WS broadcast (raw COBS frames trộn text từ guest)
    let state_reader = Arc::clone(&state);
    thread::spawn(move || {
        let mut demux = MixedDemux::new();
        let mut buf = [0u8; 4096];
        loop {
            match serial_reader.read(&mut buf) {
                Ok(0) => thread::sleep(Duration::from_millis(20)),
                Ok(n) => {
                    let chunk = &buf[..n];
                    if let Some(ref mut f) = log_file {
                        let _ = f.write_all(chunk);
                        let _ = f.flush();
                    }
                    demux.push(
                        chunk,
                        |payload| {
                            if let Ok(decoded) = decode_event(&payload) {
                                let mut st = state_reader.lock().unwrap_or_else(|e| e.into_inner());
                                match &decoded {
                                    Event::Hello { .. } => st.last_hello = Some(payload.clone()),
                                    Event::Snapshot { .. } => {
                                        st.last_snapshot = Some(payload.clone())
                                    }
                                    _ => {}
                                }
                                st.note_event(&decoded);
                                st.broadcast(payload);
                            } else {
                                let mut st = state_reader.lock().unwrap_or_else(|e| e.into_inner());
                                st.broadcast(payload);
                            }
                        },
                        |line| {
                            if let Some(ref mut f) = serial_log_file {
                                let _ = f.write_all(line);
                                let _ = f.write_all(b"\n");
                                let _ = f.flush();
                            }
                        },
                    );
                }
                Err(e)
                    if e.kind() == io::ErrorKind::WouldBlock
                        || e.kind() == io::ErrorKind::TimedOut =>
                {
                    thread::sleep(Duration::from_millis(10));
                }
                Err(_) => break,
            }
        }
    });

    // WS -> serial writer (gói payload thành COBS frame 0x00 + frame::encode)
    thread::spawn(move || {
        while let Ok(payload) = serial_rx.recv() {
            let mut frame_bytes = Vec::with_capacity(payload.len() + 4);
            frame_bytes.push(0);
            let encoded = frame::encode(&payload);
            frame_bytes.extend_from_slice(&encoded);
            let _ = serial_writer.write_all(&frame_bytes);
            let _ = serial_writer.flush();
        }
    });

    // **KT-845** — watchdog TTL lease: WS giữ lease im lặng quá TTL ⇒ gửi `ReleaseWrite` thay
    // client đó để lease hết hạn đúng 15 s dù client khác còn heartbeat (guest chỉ có một
    // `ClientId` mạng nên TTL nội bộ của guest bị heartbeat client khác kéo dài).
    let state_watch = Arc::clone(&state);
    let serial_watch = serial_tx.clone();
    thread::spawn(move || loop {
        thread::sleep(WATCHDOG_PERIOD);
        let release = {
            let mut st = state_watch.lock().unwrap_or_else(|e| e.into_inner());
            st.take_expired_owner(Instant::now())
        };
        if let Some(payload) = release {
            if serial_watch.send(payload).is_err() {
                break;
            }
        }
    });

    println!("desktop-relay: http://{bind}  serial={serial_spec}");
    for stream in listener.incoming() {
        match stream {
            Ok(s) => {
                let st = Arc::clone(&state);
                let tx = serial_tx.clone();
                thread::spawn(move || handle_conn(s, st, tx));
            }
            Err(_) => break,
        }
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ws_bo_qua_query_role() {
        assert_eq!(path_only("/ws?role=local"), "/ws");
        assert_eq!(path_only("/ws?role=agent&id=2"), "/ws");
        assert_eq!(path_only("/ws"), "/ws");
        assert_eq!(path_only("/"), "/");
    }

    fn add_ws(st: &mut RelayState) -> u64 {
        let (tx, _rx) = mpsc::channel();
        st.add(tx, Actor::Agent(1))
    }

    fn request_write(aid: u64) -> Vec<u8> {
        encode_envelope(&Envelope {
            action_id: aid,
            expected_version: None,
            action: Action::Session(SessionOp::RequestWrite),
        })
    }

    fn heartbeat(aid: u64) -> Vec<u8> {
        encode_envelope(&Envelope {
            action_id: aid,
            expected_version: None,
            action: Action::Session(SessionOp::Heartbeat),
        })
    }

    fn release_ok(payload: &[u8]) -> bool {
        matches!(
            decode_envelope(payload).map(|e| e.action),
            Ok(Action::Session(SessionOp::ReleaseWrite))
        )
    }

    fn grant(st: &mut RelayState, ws: u64, t: Instant, aid: u64) {
        st.note_inbound(ws, &request_write(aid), t);
        st.note_event(&Event::Lease {
            seq: 2,
            holder: Some((2, Actor::Agent(1))),
        });
        st.note_event(&Event::Ack {
            action_id: aid,
            seq: 2,
        });
        assert_eq!(st.lease_owner, Some(ws));
    }

    #[test]
    fn watchdog_nha_lease_dung_ttl_du_ws_khac_heartbeat() {
        let mut st = RelayState::new();
        let a = add_ws(&mut st);
        let b = add_ws(&mut st);
        let t0 = Instant::now();
        grant(&mut st, a, t0, 1);
        // B heartbeat liên tục (mỗi 5 s) KHÔNG làm mới owner A.
        st.note_inbound(b, &heartbeat(10), t0 + Duration::from_secs(5));
        st.note_inbound(b, &heartbeat(11), t0 + Duration::from_secs(10));
        st.note_inbound(b, &heartbeat(12), t0 + Duration::from_secs(14));
        assert!(st
            .take_expired_owner(t0 + Duration::from_millis(14_999))
            .is_none());
        assert_eq!(st.lease_owner, Some(a));
        let rel = st
            .take_expired_owner(t0 + Duration::from_secs(15))
            .expect("phải có ReleaseWrite ở đúng TTL 15 s");
        assert!(release_ok(&rel));
        assert_eq!(st.lease_owner, None);
    }

    #[test]
    fn heartbeat_cua_owner_lam_moi_dung_15s() {
        let mut st = RelayState::new();
        let a = add_ws(&mut st);
        let b = add_ws(&mut st);
        let t0 = Instant::now();
        grant(&mut st, a, t0, 1);
        st.note_inbound(a, &heartbeat(2), t0 + Duration::from_secs(10));
        st.note_inbound(b, &heartbeat(9), t0 + Duration::from_secs(20));
        assert!(st
            .take_expired_owner(t0 + Duration::from_millis(24_999))
            .is_none());
        assert!(st
            .take_expired_owner(t0 + Duration::from_secs(25))
            .is_some());
    }

    #[test]
    fn dong_ws_giu_lease_phat_release_ngay() {
        let mut st = RelayState::new();
        let a = add_ws(&mut st);
        let b = add_ws(&mut st);
        let t0 = Instant::now();
        grant(&mut st, a, t0, 1);
        let rel = st
            .drop_client(a)
            .expect("đóng WS giữ lease phải trả release");
        assert!(release_ok(&rel));
        assert_eq!(st.lease_owner, None);
        assert!(
            st.drop_client(b).is_none(),
            "WS không giữ lease thì không release"
        );
    }

    #[test]
    fn local_preempt_xoa_owner_ws() {
        let mut st = RelayState::new();
        let a = add_ws(&mut st);
        let t0 = Instant::now();
        grant(&mut st, a, t0, 1);
        st.note_event(&Event::Lease {
            seq: 3,
            holder: Some((1, Actor::Local)),
        });
        assert_eq!(st.lease_owner, None);
        assert!(st
            .take_expired_owner(t0 + Duration::from_secs(60))
            .is_none());
        assert!(st.drop_client(a).is_none());
    }
    #[test]
    fn parse_relay_actor_chi_nhan_remote_agent_va_cam_local() {
        assert_eq!(
            parse_relay_actor("/ws?role=remote&id=1"),
            Ok(Actor::Remote(1))
        );
        assert_eq!(
            parse_relay_actor("/ws?role=agent&id=2"),
            Ok(Actor::Agent(2))
        );
        assert_eq!(
            parse_relay_actor("/ws?role=remote&id=0"),
            Ok(Actor::Remote(0))
        );
        assert_eq!(
            parse_relay_actor("/ws?role=remote&id=1&role=agent&id=7"),
            Ok(Actor::Agent(7)),
            "key trùng: phần tử cuối thắng"
        );
        assert_eq!(
            parse_relay_actor("/ws?x=1&role=remote&id=4&y=2"),
            Ok(Actor::Remote(4))
        );
        assert_eq!(
            parse_relay_actor("/ws?role=local"),
            Err(ActorQueryError::LocalForbidden)
        );
        assert_eq!(
            parse_relay_actor("/ws?role=local&id=1"),
            Err(ActorQueryError::LocalForbidden),
            "Local không bao giờ được cấp qua mạng"
        );
        assert_eq!(
            parse_relay_actor("/ws?role=admin&id=3"),
            Err(ActorQueryError::UnknownRole)
        );
        assert_eq!(parse_relay_actor("/ws"), Err(ActorQueryError::MissingRole));
        assert_eq!(
            parse_relay_actor("/ws?role=remote"),
            Err(ActorQueryError::MissingId)
        );
        assert_eq!(
            parse_relay_actor("/ws?role=agent&id=abc"),
            Err(ActorQueryError::BadId)
        );
        assert_eq!(
            parse_relay_actor("/ws?role=agent&id=-1"),
            Err(ActorQueryError::BadId)
        );
        assert_eq!(
            parse_relay_actor("/ws?role=agent&id=1&id=abc"),
            Err(ActorQueryError::BadId)
        );
        assert_eq!(
            parse_relay_actor("/ws?role=remote&id=99999999999999999999"),
            Err(ActorQueryError::BadId)
        );
    }
}
