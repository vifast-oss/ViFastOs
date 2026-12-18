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

use std::collections::BTreeMap;
use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::ExitCode;
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::Duration;

use vifast_ui_proto::frame;
use vifast_ui_proto::{decode_event, encode_event, Actor, Event};
use vifast_uigw::ws::{self, WsFrame};

const INDEX_HTML: &[u8] = include_bytes!("../web/index.html");
const PROTO_JS: &[u8] = include_bytes!("../web/proto.js");
const APP_JS: &[u8] = include_bytes!("../web/app.js");

type WsTx = mpsc::Sender<Vec<u8>>;

struct WsClient {
    tx: WsTx,
    /// **KT-846a** — actor transport đã xác thực từ query. Guest chưa nhận metadata này (chỉ có
    /// một `remote_client` Agent(1)); giữ ở đây để `KT-846b` nối tiếp và để log đối chiếu.
    actor: Actor,
}

struct RelayState {
    clients: BTreeMap<u64, WsClient>,
    next_id: u64,
    last_hello: Option<Vec<u8>>,
    last_snapshot: Option<Vec<u8>>,
}

impl RelayState {
    fn new() -> Self {
        Self {
            clients: BTreeMap::new(),
            next_id: 1,
            last_hello: None,
            last_snapshot: None,
        }
    }

    fn add(&mut self, tx: WsTx, actor: Actor) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        println!(
            "desktop-relay: ws client id={id} actor={actor:?} (requested; guest authority is single remote_client Agent(1) until KT-846b)"
        );
        self.clients.insert(id, WsClient { tx, actor });
        id
    }

    fn remove(&mut self, id: u64) {
        if let Some(c) = self.clients.remove(&id) {
            println!(
                "desktop-relay: ws client id={id} actor={:?} disconnected",
                c.actor
            );
        }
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
            state.lock().unwrap_or_else(|e| e.into_inner()).remove(id);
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
    state.lock().unwrap_or_else(|e| e.into_inner()).remove(id);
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
    let listener = match TcpListener::bind(bind) {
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
                                match decoded {
                                    Event::Hello { .. } => st.last_hello = Some(payload.clone()),
                                    Event::Snapshot { .. } => {
                                        st.last_snapshot = Some(payload.clone())
                                    }
                                    _ => {}
                                }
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
    use super::{parse_relay_actor, path_only, Actor, ActorQueryError};

    #[test]
    fn ws_bo_qua_query_role() {
        assert_eq!(path_only("/ws?role=local"), "/ws");
        assert_eq!(path_only("/ws?role=agent&id=2"), "/ws");
        assert_eq!(path_only("/ws"), "/ws");
        assert_eq!(path_only("/"), "/");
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
