// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-846b`** — WS server **trong guest** (`/ws`, RFC 6455) ghép trực tiếp với `GuestDesktop`.
//!
//! Không TCP/IP ở đây: `termsrv_qemu` đọc/ghi byte qua `socket.vidl` (`listen`/`accept`/`recv`/
//! `send`) và gọi [`GuestDesktop::ws_alloc`]/[`GuestDesktop::ws_handshake`]/
//! [`GuestDesktop::ws_feed`]/[`GuestDesktop::ws_out`]/[`GuestDesktop::ws_consume`]/
//! [`GuestDesktop::ws_close`]. Mọi trạng thái giao thức (HTTP Upgrade, role gate, khung WS,
//! phân mảnh, Ping/Pong/Close, bộ đệm cố định, định tuyến `Delivery`) nằm ở module này để host
//! test được (`user/uigw/tests/ws_guest.rs`).
//!
//! # Bất biến
//!
//! * **1 listener + ≤3 WS client** = `MAX_SESSIONS=4` của `netsrv`; 4 client WS tối đa
//!   ([`WS_MAX_CLIENTS`] = 3) — kết nối thứ 4 **không được `accept`** (không có slot).
//! * **`KT-865b`** — chỉ `/ws` **không query** (mọi `?…`, kể cả `?role=`/`?id=`/`?token=`,
//!   bị **403 trước upgrade**). Token chỉ qua `Authorization: Bearer vf1_…` (Agent/CLI) hoặc
//!   `Sec-WebSocket-Protocol: vifast-ui, vifast-token.vf1_…` (Web — 101 echo `vifast-ui`);
//!   thiếu/hỏng/trùng/xung đột header, token giả/hết hạn/thu hồi, path lạ ⇒ 403 (không
//!   Accept/Hello/client). Actor/scope **chỉ** từ token; `Local` không bao giờ qua WS.
//! * Mỗi kết nối WS = một `ClientId` riêng qua `Gateway::connect_token`; `Hello`/`Lease`/
//!   `Upsert`… đi đúng kết nối (`Delivery.client` → slot). `Remote` read-only do Policy;
//!   `Local` native preempt lease bất cứ lúc nào.
//! * Client ngắt ⇒ `ws_close` gọi `Gateway::disconnect` ngay ⇒ nhả lease nếu là owner (guest là
//!   authority, không cần watchdog relay).
//! * **0 cấp phát mỗi khung**: rx/tx/scratch là `Box<[u8]>` cấp một lần trong [`WsHub`];
//!   payload Event dùng lại `GuestDesktop::payload_buf` qua `encode_event_into`.
//! * 0 `unsafe`; không nhúng web tĩnh.

use alloc::boxed::Box;
use alloc::vec::Vec;

use vifast_net::ws::{
    close_payload_code, encode_frame, encoded_frame_len, parse_http_request,
    write_switching_protocols_with_protocol, Frame, MaskPolicy, MessageState, Opcode,
    StreamDecoder, CLOSE_MESSAGE_TOO_BIG, CLOSE_NORMAL, CLOSE_PROTOCOL_ERROR,
};
use vifast_ui_proto::{decode_envelope, Actor, ClientId, Envelope};

use crate::GuestDesktop;

/// Số kết nối WS đồng thời tối đa (1 listener + 3 conn = `MAX_SESSIONS=4`).
pub const WS_MAX_CLIENTS: usize = 3;
/// Trần payload một thông điệp WS (Envelope) — khung dài hơn ⇒ Close 1009.
pub const WS_MAX_MESSAGE: usize = 512;
/// Đệm giải khung một kết nối: header tối đa 14 B + payload tối đa.
pub const WS_RX_CAP: usize = 14 + WS_MAX_MESSAGE;
/// Đệm gửi một kết nối (101 + Hello; Snapshot/Upsert nhỏ — tràn ⇒ đóng client fail-closed).
/// **`KT-873` fix** — đệm gửi WS mỗi slot: 768 → **1024 B** (đo host 8 process = 563 B + 3 tệp
/// + editor; Snapshot+Ack vượt 768, ≤1024; heap chỉ +768 B tổng 3 slot so với 768). Snapshot cây Elm (Files/Processes/
/// Editor + 8 process + 3 tệp) + Ack vượt 768 làm `push_frame` fail ⇒ `fail(slot)` xoá luôn
/// Ack đang xếp (driver `kt845/kt846a` timeout `Ack Attach`, đo trên T2 `@c5f58ccc0`); 2048 chứa
/// Snapshot + Ack (host: 8 process = 563 B + 3 ListItem; còn headroom cho preview/editor).
/// Bộ nhớ: 3 slot × (2048−768) = **+3.840 B** heap, chỉ cấp khi WS dùng (WsHub lazy); vẫn dưới
/// ngân sách heap 64 KiB (các harness đo ~36–38 KiB sau WS). Không nới trần heap hay test.
pub const WS_TX_CAP: usize = 1024;
/// Trần phần đầu HTTP Upgrade (host/browser gửi ≤ ~600 B; vượt ⇒ 403).
pub const WS_HANDSHAKE_MAX: usize = 1024;
/// Cổng WS mặc định trong guest (`hostfwd` của QEMU trỏ vào đây).
pub const WS_LISTEN_PORT: u16 = 8080;
/// **`KT-865b`** — subprotocol Web xin/được server echo trong 101 (`Sec-WebSocket-Protocol`).
pub const WS_SUBPROTOCOL_UI: &str = "vifast-ui";
/// **`KT-865b`** — tiền tố mục subprotocol mang token (`vifast-token.vf1_…`).
pub const WS_SUBPROTOCOL_TOKEN_PREFIX: &str = "vifast-token.";

/// Trạng thái một slot kết nối WS.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WsState {
    /// Chưa có kết nối.
    Free,
    /// Đã `accept` TCP, chờ/đang đọc HTTP Upgrade.
    Handshake,
    /// Đã 101, đang phục vụ frame WS.
    Open,
    /// Đang gửi nốt 403/Close (hoặc lỗi) rồi đóng.
    Closing,
}

/// Lý do từ chối bắt tay (luôn kèm HTTP 403, không upgrade). Tên in marker evidence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WsReject {
    BadRequest,
    BadPath,
    BadQuery,
    TooLarge,
    /// **`KT-865`/`KT-865b`** — thiếu token, `Authorization` hỏng/sai scheme/trùng, hoặc
    /// xung đột giữa `Authorization` và `Sec-WebSocket-Protocol`.
    BadAuth,
    /// **`KT-865`** — token sai/hết hạn/đã thu hồi (403, không tiết lộ lý do cho client).
    BadToken,
    /// **`KT-865b`** — `Sec-WebSocket-Protocol` sai/thiếu `vifast-ui`, thiếu token, mục lạ/
    /// trùng header.
    BadProtocol,
}

impl WsReject {
    pub fn name(self) -> &'static str {
        match self {
            WsReject::BadRequest => "bad-request",
            WsReject::BadPath => "bad-path",
            WsReject::BadQuery => "bad-query",
            WsReject::TooLarge => "too-large",
            WsReject::BadAuth => "bad-auth",
            WsReject::BadToken => "bad-token",
            WsReject::BadProtocol => "bad-protocol",
        }
    }
}

const HTTP_403: &[u8] = b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";

/// **`KT-865b`** — transport token hợp lệ (đúng một đường; cả hai ⇒ xung đột ⇒ từ chối).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TokenTransport<'a> {
    /// `Authorization: Bearer <token>` — Agent/CLI; 101 không có subprotocol.
    Bearer(&'a str),
    /// `Sec-WebSocket-Protocol: vifast-ui, vifast-token.<token>` — Web; 101 echo `vifast-ui`.
    Subprotocol(&'a str),
}

/// Chỉ nhận đúng scheme `Bearer ` + token không khoảng trắng (không query/cookie).
fn parse_bearer(value: &str) -> Option<&str> {
    let bytes = value.as_bytes();
    if bytes.len() < 7 || !bytes[..7].eq_ignore_ascii_case(b"bearer ") {
        return None;
    }
    let token = value[7..].trim();
    if token.is_empty() || token.bytes().any(|b| b.is_ascii_whitespace()) {
        return None;
    }
    Some(token)
}

/// Danh sách subprotocol phải **đúng** `{vifast-ui, vifast-token.<token>}` (2 mục, không
/// trùng, không mục lạ, không rỗng); trả token. Không trả về hay echo token.
fn parse_ws_protocol(value: &str) -> Option<&str> {
    let mut ui = false;
    let mut token: Option<&str> = None;
    let mut count = 0usize;
    for part in value.split(',') {
        let item = part.trim_matches(|c| c == ' ' || c == '\t');
        if item.is_empty() {
            return None;
        }
        count += 1;
        if item == WS_SUBPROTOCOL_UI {
            if ui {
                return None;
            }
            ui = true;
        } else {
            let tok = item.strip_prefix(WS_SUBPROTOCOL_TOKEN_PREFIX)?;
            if token.is_some() || tok.is_empty() || tok.bytes().any(|b| b.is_ascii_whitespace()) {
                return None;
            }
            token = Some(tok);
        }
    }
    if count == 2 && ui {
        token
    } else {
        None
    }
}

fn choose_transport<'a>(
    req: &vifast_net::ws::HttpRequest<'a>,
) -> Result<TokenTransport<'a>, WsReject> {
    if req.duplicate_ws_key || req.duplicate_ws_version {
        return Err(WsReject::BadRequest);
    }
    if req.duplicate_authorization {
        return Err(WsReject::BadAuth);
    }
    if req.duplicate_ws_protocol {
        return Err(WsReject::BadProtocol);
    }
    match (req.authorization, req.ws_protocol) {
        (None, None) => Err(WsReject::BadAuth),
        (Some(_), Some(_)) => Err(WsReject::BadAuth),
        (Some(value), None) => parse_bearer(value)
            .map(TokenTransport::Bearer)
            .ok_or(WsReject::BadAuth),
        (None, Some(value)) => parse_ws_protocol(value)
            .map(TokenTransport::Subprotocol)
            .ok_or(WsReject::BadProtocol),
    }
}

struct WsConn {
    state: WsState,
    client: Option<ClientId>,
    actor: Option<Actor>,
    rx_len: usize,
    tx_len: usize,
    msg_len: usize,
    close_after_out: bool,
    msg: Option<Box<[u8]>>,
    message: MessageState,
}

impl WsConn {
    fn new() -> Self {
        Self {
            state: WsState::Free,
            client: None,
            actor: None,
            rx_len: 0,
            tx_len: 0,
            msg_len: 0,
            close_after_out: false,
            msg: None,
            message: MessageState::new(WS_MAX_MESSAGE),
        }
    }

    fn reset(&mut self) {
        self.state = WsState::Free;
        self.client = None;
        self.actor = None;
        self.rx_len = 0;
        self.tx_len = 0;
        self.msg_len = 0;
        self.close_after_out = false;
        self.msg = None;
        self.message = MessageState::new(WS_MAX_MESSAGE);
    }
}

/// Bảng kết nối WS + bộ đệm cố định (cấp một lần; `Box` bên trong `GuestDesktop`).
pub(crate) struct WsHub {
    rx: Box<[u8]>,
    tx: Box<[u8]>,
    scratch: Box<[u8]>,
    conns: [WsConn; WS_MAX_CLIENTS],
}

impl WsHub {
    pub(crate) fn new() -> Self {
        Self {
            rx: alloc::vec![0u8; WS_MAX_CLIENTS * WS_RX_CAP].into_boxed_slice(),
            tx: alloc::vec![0u8; WS_MAX_CLIENTS * WS_TX_CAP].into_boxed_slice(),
            scratch: alloc::vec![0u8; WS_RX_CAP].into_boxed_slice(),
            conns: [WsConn::new(), WsConn::new(), WsConn::new()],
        }
    }

    pub(crate) fn slot_of_client(&self, client: ClientId) -> Option<usize> {
        self.conns
            .iter()
            .position(|c| c.client == Some(client) && c.state != WsState::Free)
    }

    fn alloc(&mut self) -> Option<u8> {
        for (i, conn) in self.conns.iter_mut().enumerate() {
            if conn.state == WsState::Free {
                conn.reset();
                conn.state = WsState::Handshake;
                return Some(i as u8);
            }
        }
        None
    }

    fn fail(&mut self, s: usize) {
        let conn = &mut self.conns[s];
        conn.state = WsState::Closing;
        conn.close_after_out = true;
        conn.tx_len = 0;
        conn.rx_len = 0;
        conn.msg_len = 0;
        conn.message.reset();
    }

    fn push_raw(&mut self, s: usize, bytes: &[u8]) -> bool {
        let conn_len = self.conns[s].tx_len;
        if conn_len + bytes.len() > WS_TX_CAP {
            self.fail(s);
            return false;
        }
        let at = s * WS_TX_CAP + conn_len;
        self.tx[at..at + bytes.len()].copy_from_slice(bytes);
        self.conns[s].tx_len = conn_len + bytes.len();
        true
    }

    fn push_frame(&mut self, s: usize, opcode: Opcode, payload: &[u8]) -> bool {
        let need = encoded_frame_len(payload.len(), false);
        let conn_len = self.conns[s].tx_len;
        if conn_len + need > WS_TX_CAP {
            self.fail(s);
            return false;
        }
        let start = s * WS_TX_CAP + conn_len;
        let end = (s + 1) * WS_TX_CAP;
        match encode_frame(opcode, payload, None, &mut self.tx[start..end]) {
            Ok(n) => {
                self.conns[s].tx_len = conn_len + n;
                true
            }
            Err(_) => {
                self.fail(s);
                false
            }
        }
    }

    /// Gửi Close (mã `code`, lý do rỗng) rồi đánh dấu đóng sau khi ra hết đệm.
    fn close_with(&mut self, s: usize, code: Option<u16>) {
        let mut payload = [0u8; 2];
        let len = match code {
            Some(c) => {
                payload.copy_from_slice(&c.to_be_bytes());
                2
            }
            None => 0,
        };
        if self.push_frame(s, Opcode::Close, &payload[..len]) {
            self.conns[s].state = WsState::Closing;
            self.conns[s].close_after_out = true;
            self.conns[s].rx_len = 0;
            self.conns[s].msg_len = 0;
            self.conns[s].message.reset();
        }
    }

    /// **`KT-865`** — đóng slot Open của `client` (token hết hạn/thu hồi): gửi Close thường
    /// rồi đánh dấu đóng sau khi ra hết đệm.
    pub(crate) fn close_client(&mut self, client: ClientId) -> bool {
        let mut closed = false;
        for s in 0..WS_MAX_CLIENTS {
            if self.conns[s].client == Some(client) && self.conns[s].state == WsState::Open {
                self.close_with(s, Some(CLOSE_NORMAL));
                closed = true;
            }
        }
        closed
    }

    fn consume(&mut self, s: usize, n: usize) {
        let conn = &mut self.conns[s];
        let n = n.min(conn.tx_len);
        if n == 0 {
            return;
        }
        let off = s * WS_TX_CAP;
        self.tx.copy_within(off + n..off + conn.tx_len, off);
        conn.tx_len -= n;
    }

    /// Nạp byte TCP vào slot Open; trả danh sách Envelope đã decode (rỗng nếu chưa đủ khung).
    fn feed(&mut self, s: usize, mut bytes: &[u8]) -> Vec<Envelope> {
        let mut envs = Vec::new();
        if self.conns[s].state != WsState::Open {
            return envs;
        }
        loop {
            let rx_len = self.conns[s].rx_len;
            let free = WS_RX_CAP - rx_len;
            let take = free.min(bytes.len());
            if take > 0 {
                let at = s * WS_RX_CAP + rx_len;
                self.rx[at..at + take].copy_from_slice(&bytes[..take]);
                self.conns[s].rx_len = rx_len + take;
                bytes = &bytes[take..];
            }
            let consumed = self.process_rx(s, &mut envs);
            if self.conns[s].state != WsState::Open {
                return envs;
            }
            if bytes.is_empty() {
                return envs;
            }
            if !consumed && take == 0 {
                // Đệm đầy mà không có khung hoàn chỉnh ⇒ thông điệp vượt trần.
                self.close_with(s, Some(CLOSE_MESSAGE_TOO_BIG));
                return envs;
            }
        }
    }

    /// Giải mọi khung hoàn chỉnh hiện có trong `rx[slot]`; `true` nếu tiêu thụ ≥1 khung.
    fn process_rx(&mut self, s: usize, envs: &mut Vec<Envelope>) -> bool {
        let rx_off = s * WS_RX_CAP;
        let tx_off = s * WS_TX_CAP;
        let rx_all: &mut [u8] = &mut self.rx[..];
        let sc: &mut [u8] = &mut self.scratch[..];
        let tx_all: &mut [u8] = &mut self.tx[..];
        let conn = &mut self.conns[s];
        let rx_len = conn.rx_len;
        let mut consumed = false;
        let leftover;
        let error;
        let close_in;
        let fatal;
        {
            let mut sink = FrameSink {
                conn,
                tx: &mut tx_all[tx_off..tx_off + WS_TX_CAP],
                envs,
                error: None,
                close_in: None,
                fatal: false,
            };
            let mut dec = StreamDecoder::new(sc, MaskPolicy::Require, WS_MAX_MESSAGE);
            let pushed = dec.push(&rx_all[rx_off..rx_off + rx_len]);
            debug_assert_eq!(pushed, rx_len);
            loop {
                match dec.next(|f| sink.handle(f)) {
                    Ok(false) => break,
                    Ok(true) => {
                        consumed = true;
                        if sink.error.is_some() || sink.close_in.is_some() || sink.fatal {
                            break;
                        }
                    }
                    Err(e) => {
                        sink.error = Some(e.close_code().unwrap_or(CLOSE_PROTOCOL_ERROR));
                        break;
                    }
                }
            }
            error = sink.error;
            close_in = sink.close_in;
            fatal = sink.fatal;
            leftover = dec.take_buffered(&mut rx_all[rx_off..rx_off + WS_RX_CAP]);
        }
        conn.rx_len = leftover;
        if fatal {
            conn.state = WsState::Closing;
            conn.close_after_out = true;
            conn.tx_len = 0;
            conn.rx_len = 0;
            return consumed;
        }
        if let Some(code) = error {
            self.close_with(s, Some(code));
            return consumed;
        }
        if let Some(code) = close_in {
            self.close_with(s, code.or(Some(CLOSE_NORMAL)));
            return consumed;
        }
        consumed
    }
}

/// Xử lý từng khung đã giải (không cần `&mut GuestDesktop`): Ping→Pong, Close, phân mảnh
/// kiểu Text/Binary + Continuation, decode Envelope vào `envs`.
struct FrameSink<'a> {
    conn: &'a mut WsConn,
    tx: &'a mut [u8],
    envs: &'a mut Vec<Envelope>,
    error: Option<u16>,
    close_in: Option<Option<u16>>,
    fatal: bool,
}

impl FrameSink<'_> {
    fn push_control(&mut self, opcode: Opcode, payload: &[u8]) {
        let need = encoded_frame_len(payload.len(), false);
        if self.conn.tx_len + need > self.tx.len() {
            self.fatal = true;
            return;
        }
        let start = self.conn.tx_len;
        match encode_frame(opcode, payload, None, &mut self.tx[start..]) {
            Ok(n) => self.conn.tx_len = start + n,
            Err(_) => self.fatal = true,
        }
    }

    fn ensure_msg(&mut self) -> bool {
        if self.conn.msg.is_none() {
            self.conn.msg = Some(alloc::vec![0u8; WS_MAX_MESSAGE].into_boxed_slice());
        }
        self.conn.msg.is_some()
    }

    fn start_fragment(&mut self, payload: &[u8]) -> bool {
        if payload.len() > WS_MAX_MESSAGE || !self.ensure_msg() {
            return false;
        }
        if let Some(buf) = self.conn.msg.as_mut() {
            buf[..payload.len()].copy_from_slice(payload);
        }
        self.conn.msg_len = payload.len();
        true
    }

    fn append_fragment(&mut self, payload: &[u8]) -> bool {
        let total = self.conn.msg_len + payload.len();
        if total > WS_MAX_MESSAGE || !self.ensure_msg() {
            return false;
        }
        if let Some(buf) = self.conn.msg.as_mut() {
            let start = self.conn.msg_len;
            buf[start..total].copy_from_slice(payload);
        }
        self.conn.msg_len = total;
        true
    }

    fn handle(&mut self, frame: Frame<'_>) {
        if self.error.is_some() || self.close_in.is_some() || self.fatal {
            return;
        }
        match frame.opcode {
            Opcode::Ping => {
                // RFC 6455: Pong mang đúng payload của Ping; control không phân mảnh.
                let payload = frame.payload;
                self.push_control(Opcode::Pong, payload);
            }
            Opcode::Pong => {}
            Opcode::Close => match close_payload_code(frame.payload) {
                Ok(code) => self.close_in = Some(code),
                Err(e) => self.error = Some(e.close_code().unwrap_or(CLOSE_PROTOCOL_ERROR)),
            },
            Opcode::Text | Opcode::Binary | Opcode::Continuation => {
                let was_open = self.conn.message.in_progress().is_some();
                let data = matches!(frame.opcode, Opcode::Text | Opcode::Binary);
                if data && !frame.fin {
                    if !self.start_fragment(frame.payload) {
                        self.error = Some(CLOSE_MESSAGE_TOO_BIG);
                        return;
                    }
                } else if frame.opcode == Opcode::Continuation
                    && was_open
                    && !self.append_fragment(frame.payload)
                {
                    self.error = Some(CLOSE_MESSAGE_TOO_BIG);
                    return;
                }
                match self.conn.message.on_frame(&frame) {
                    Ok(None) => {}
                    Ok(Some(_kind)) => {
                        let decoded = if was_open {
                            match self.conn.msg.as_ref() {
                                Some(buf) => {
                                    decode_envelope(&buf[..self.conn.msg_len]).map_err(|_| ())
                                }
                                None => Err(()),
                            }
                        } else if data {
                            decode_envelope(frame.payload).map_err(|_| ())
                        } else {
                            Err(())
                        };
                        match decoded {
                            Ok(env) => self.envs.push(env),
                            Err(_) => {
                                self.error = Some(CLOSE_PROTOCOL_ERROR);
                                return;
                            }
                        }
                        self.conn.msg_len = 0;
                    }
                    Err(e) => {
                        self.error = Some(e.close_code().unwrap_or(CLOSE_PROTOCOL_ERROR));
                    }
                }
            }
        }
    }
}

fn header_end(buf: &[u8]) -> Option<usize> {
    let mut i = 0usize;
    while i + 4 <= buf.len() {
        if &buf[i..i + 4] == b"\r\n\r\n" {
            return Some(i + 4);
        }
        i += 1;
    }
    None
}

/// Ghép byte Event đã mã hoá thành frame Binary (server **không** mask) vào tx của slot; tràn
/// đệm ⇒ đánh dấu đóng client (fail-closed, không gửi frame dở).
pub(crate) fn push_event(hub: &mut WsHub, slot: usize, payload: &[u8]) {
    if slot >= WS_MAX_CLIENTS || hub.conns[slot].state != WsState::Open {
        return;
    }
    if !hub.push_frame(slot, Opcode::Binary, payload) {
        hub.fail(slot);
    }
}

impl GuestDesktop {
    /// `WsHub` cấp **trễ** (lần `ws_alloc`/`ws_astate` đầu): boot desktop không tốn thêm heap
    /// lẫn stack cho WS — tránh tràn stack 7 trang đã đo (`KT-847` T2).
    fn ws_hub_mut(&mut self) -> &mut WsHub {
        self.ws.get_or_insert_with(|| Box::new(WsHub::new()))
    }

    /// Cấp một slot WS (trạng thái `Handshake`); `None` khi đã đủ [`WS_MAX_CLIENTS`] kết nối
    /// đang sống/đang đóng ⇒ caller **không `accept`** kết nối TCP kế tiếp.
    pub fn ws_alloc(&mut self) -> Option<u8> {
        self.ws_hub_mut().alloc()
    }

    pub fn ws_state(&self, slot: u8) -> WsState {
        let s = slot as usize;
        match &self.ws {
            Some(hub) if s < WS_MAX_CLIENTS => hub.conns[s].state,
            _ => WsState::Free,
        }
    }

    pub fn ws_actor(&self, slot: u8) -> Option<Actor> {
        let s = slot as usize;
        match &self.ws {
            Some(hub) if s < WS_MAX_CLIENTS => hub.conns[s].actor,
            _ => None,
        }
    }

    pub fn ws_client_id(&self, slot: u8) -> Option<ClientId> {
        let s = slot as usize;
        match &self.ws {
            Some(hub) if s < WS_MAX_CLIENTS => hub.conns[s].client,
            _ => None,
        }
    }

    /// `true` ⇔ đã gửi/đang gửi xong 403 hoặc Close cuối ⇒ caller đóng TCP khi `ws_out` rỗng.
    pub fn ws_should_close(&self, slot: u8) -> bool {
        let s = slot as usize;
        match &self.ws {
            Some(hub) if s < WS_MAX_CLIENTS => hub.conns[s].close_after_out,
            _ => false,
        }
    }

    pub fn ws_out(&self, slot: u8) -> &[u8] {
        let s = slot as usize;
        match &self.ws {
            Some(hub) if s < WS_MAX_CLIENTS => {
                let off = s * WS_TX_CAP;
                &hub.tx[off..off + hub.conns[s].tx_len]
            }
            _ => &[],
        }
    }

    pub fn ws_consume(&mut self, slot: u8, n: usize) {
        let s = slot as usize;
        if s >= WS_MAX_CLIENTS {
            return;
        }
        if let Some(hub) = self.ws.as_mut() {
            hub.consume(s, n);
        }
    }

    /// Bắt tay HTTP Upgrade đã đọc xong trong `request` (`…\r\n\r\n` + byte khung kèm theo):
    /// **`KT-865b`** — chỉ `/ws` không query; token qua đúng một đường (`Authorization: Bearer`
    /// hoặc `Sec-WebSocket-Protocol: vifast-ui, vifast-token.…`); actor/scope **chỉ** từ token
    /// (`Gateway::connect_token`), 101 kèm Accept (+ echo `vifast-ui` nếu Web xin). Mọi đường
    /// sai (kể cả query `?role=`/`?id=`/`?token=`, header trùng/xung đột/lạ, token giả/hết
    /// hạn/thu hồi) ⇒ 403 trước upgrade + `Closing`, không tạo client/Hello.
    pub fn ws_handshake(&mut self, slot: u8, request: &[u8]) -> Result<(), WsReject> {
        let s = slot as usize;
        if s >= WS_MAX_CLIENTS {
            return Err(WsReject::BadRequest);
        }
        let is_handshake = match &self.ws {
            Some(hub) => hub.conns[s].state == WsState::Handshake,
            None => false,
        };
        if !is_handshake {
            return Err(WsReject::BadRequest);
        }
        let Some(end) = header_end(request) else {
            self.ws_reject(s, WsReject::BadRequest);
            return Err(WsReject::BadRequest);
        };
        if end > WS_HANDSHAKE_MAX {
            self.ws_reject(s, WsReject::TooLarge);
            return Err(WsReject::TooLarge);
        }
        let head = &request[..end];
        let req = match parse_http_request(head) {
            Ok(req) => req,
            Err(_) => {
                self.ws_reject(s, WsReject::BadRequest);
                return Err(WsReject::BadRequest);
            }
        };
        if req.path != "/ws" {
            self.ws_reject(s, WsReject::BadPath);
            return Err(WsReject::BadPath);
        }
        // **`KT-865b`** — query phải rỗng tuyệt đối (kể cả `?` rỗng); legacy `?role=`/`?id=`
        // và mọi `?token=` đều bị từ chối trước khi xét token.
        if req.has_query || !req.query.is_empty() {
            self.ws_reject(s, WsReject::BadQuery);
            return Err(WsReject::BadQuery);
        }
        let transport = match choose_transport(&req) {
            Ok(t) => t,
            Err(reason) => {
                self.ws_reject(s, reason);
                return Err(reason);
            }
        };
        let key = match req.validate_upgrade() {
            Ok(key) => key,
            Err(_) => {
                self.ws_reject(s, WsReject::BadRequest);
                return Err(WsReject::BadRequest);
            }
        };
        let (token, echo_protocol) = match transport {
            TokenTransport::Bearer(token) => (token, None),
            TokenTransport::Subprotocol(token) => (token, Some(WS_SUBPROTOCOL_UI)),
        };
        let (client, hello, resolved) = match self.gw.connect_token(token) {
            Ok(triple) => triple,
            Err(_) => {
                self.ws_reject(s, WsReject::BadToken);
                return Err(WsReject::BadToken);
            }
        };
        let mut head_out = [0u8; 192];
        let head_len =
            match write_switching_protocols_with_protocol(key, echo_protocol, &mut head_out) {
                Ok(n) => n,
                Err(_) => {
                    self.ws_reject(s, WsReject::BadRequest);
                    return Err(WsReject::BadRequest);
                }
            };
        {
            let hub = self.ws_hub_mut();
            let conn = &mut hub.conns[s];
            conn.client = Some(client);
            conn.actor = Some(resolved.actor);
            conn.state = WsState::Open;
            conn.rx_len = 0;
            conn.tx_len = 0;
            conn.msg_len = 0;
            conn.close_after_out = false;
            conn.message = MessageState::new(WS_MAX_MESSAGE);
        }
        if !self.ws_hub_mut().push_raw(s, &head_out[..head_len]) {
            return Err(WsReject::TooLarge);
        }
        self.capture_delivery(hello, None);
        if request.len() > end {
            self.ws_feed(slot, &request[end..]);
        }
        Ok(())
    }

    fn ws_reject(&mut self, s: usize, reason: WsReject) {
        let hub = self.ws_hub_mut();
        hub.push_raw(s, HTTP_403);
        hub.conns[s].state = WsState::Closing;
        hub.conns[s].close_after_out = true;
        hub.conns[s].rx_len = 0;
        let _ = reason;
    }

    /// Nạp byte TCP (đã đọc từ `socket.vidl recv`) cho slot đã 101: giải khung WS, decode
    /// Envelope, đẩy vào `Gateway::handle_envelope(client, env)`; `Delivery` về đúng client được
    /// `capture_delivery` đưa vào tx slot tương ứng (WS frame Binary).
    pub fn ws_feed(&mut self, slot: u8, bytes: &[u8]) {
        let s = slot as usize;
        if s >= WS_MAX_CLIENTS {
            return;
        }
        let (envs, client) = match self.ws.as_mut() {
            Some(hub) if hub.conns[s].state == WsState::Open => {
                let envs = hub.feed(s, bytes);
                (envs, hub.conns[s].client)
            }
            _ => return,
        };
        let Some(client) = client else {
            return;
        };
        for env in envs {
            let origin = env.action.node();
            let deliveries = self.gw.handle_envelope(client, env);
            self.capture_deliveries(deliveries, origin);
        }
    }

    /// **`KT-865`** — client trong slot WS không còn sống ở gateway (token hết hạn/thu hồi đã
    /// `disconnect`) ⇒ gửi Close + đánh dấu đóng slot. Quét 3 slot cố định, 0 cấp phát (gọi
    /// mỗi tick/revoke).
    pub(crate) fn sweep_ws_clients(&mut self) {
        let mut dead = [None::<ClientId>; WS_MAX_CLIENTS];
        if let Some(hub) = self.ws.as_ref() {
            for (index, conn) in hub.conns.iter().enumerate() {
                if conn.state != WsState::Open {
                    continue;
                }
                if let Some(client) = conn.client {
                    if !self.gw.is_connected(client) {
                        dead[index] = Some(client);
                    }
                }
            }
        }
        for client in dead.into_iter().flatten() {
            if let Some(hub) = self.ws.as_mut() {
                hub.close_client(client);
            }
        }
    }

    /// Đóng/ngắt kết nối WS: gọi `Gateway::disconnect(client)` **ngay** ⇒ nhả lease nếu client
    /// là owner (event `Lease{None}` tới các client còn lại) rồi trả slot `Free`.
    pub fn ws_close(&mut self, slot: u8) {
        let s = slot as usize;
        if s >= WS_MAX_CLIENTS {
            return;
        }
        let client = match self.ws.as_mut() {
            Some(hub) => {
                let client = hub.conns[s].client;
                hub.conns[s].reset();
                client
            }
            None => return,
        };
        if let Some(client) = client {
            let deliveries = self.gw.disconnect(client);
            self.capture_deliveries(deliveries, None);
        }
    }
}
