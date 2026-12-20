// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-846a** — WebSocket RFC 6455 + HTTP/1.1 Upgrade cho `no_std`, **0 cấp phát**, 0 `unsafe`.
//!
//! Vì sao đặt trong `vifast-net`: đây là codec mạng thuần, cùng chỗ với TCP/DNS/DHCP. Crate
//! `#![no_std]` **không** `extern crate alloc` nên codec không thể cấp phát heap (trình biên
//! dịch chặn nếu cố dùng `Vec`/`String`); mọi thao tác làm trên lát byte / bộ đệm của người gọi.
//!
//! # Phạm vi
//!
//! - SHA-1 (FIPS 180-4) + Base64 thuần Rust, `Sec-WebSocket-Accept` theo RFC 6455 §1.3.
//! - Phân tích HTTP/1.1 Upgrade trên buffer (bỏ qua byte sau `\r\n\r\n` — khung đầu gửi kèm
//!   handshake trong cùng gói TCP vẫn còn nguyên cho bộ giải khung) và sinh
//!   `101 Switching Protocols`.
//! - Khung Text/Binary/Close/Ping/Pong: mask phía client, độ dài 7/16/64-bit, kiểm độ dài tối
//!   thiểu, RSV/opcode/control, trần payload ([`FrameError::MessageTooBig`] ⇒ Close 1009) và
//!   lỗi giao thức (Close 1002 qua [`FrameError::close_code`]).
//! - [`StreamDecoder`]: đọc TCP phân mảnh (đẩy từng byte cũng được) và nhiều khung trong một
//!   lần nhận; bộ đệm do người gọi cấp (`&mut [u8]`). Khung hoàn chỉnh được giải mask tại chỗ
//!   rồi giao qua callback — 0 sao chép phụ.
//! - [`MessageState`]: phân mảnh/continuation mức tối thiểu + kiểm UTF-8 vắt qua khung cho Text
//!   (Close 1007); control chen giữa thông điệp được phép.
//!
//! Không có: phần mở rộng (permessage-deflate/RSV), HTTP routing, tự gửi/nhận socket. Tầng
//! trên (`tools/vifast-uigw` hosted hoặc `termsrv`/`uigw` guest ở `KT-846b`) lo phần đó.

/// GUID chèn vào `Sec-WebSocket-Key` (RFC 6455 §1.3).
pub const WS_GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
/// Trần phần đầu HTTP/1.1 `[TK]` (16 KiB) — chặn client rác làm phình bộ đệm.
pub const MAX_HTTP_HEADER: usize = 16 * 1024;
/// Trần payload WebSocket mặc định `[TK]` (512 KiB).
pub const MAX_WS_PAYLOAD: usize = 512 * 1024;
/// Độ dài `Sec-WebSocket-Accept` (Base64 của SHA-1 20 byte).
pub const ACCEPT_KEY_LEN: usize = 28;

/// Mã Close RFC 6455 §7.4.1.
pub const CLOSE_NORMAL: u16 = 1000;
pub const CLOSE_PROTOCOL_ERROR: u16 = 1002;
pub const CLOSE_INVALID_PAYLOAD: u16 = 1007;
pub const CLOSE_MESSAGE_TOO_BIG: u16 = 1009;

// ================================================================ lỗi

/// Lỗi bắt tay HTTP/1.1 Upgrade.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HttpError {
    /// Chưa thấy `\r\n\r\n` và buffer còn dưới [`MAX_HTTP_HEADER`] — đọc tiếp.
    NeedMore,
    /// Phần đầu vượt [`MAX_HTTP_HEADER`].
    TooLarge,
    /// Request line/header hỏng (thiếu `:`, không phải UTF-8, method/target sai dạng).
    BadRequest,
    /// Không phải yêu cầu WebSocket hợp lệ (thiếu Upgrade/Connection/Version 13, không GET…).
    NotWebSocketUpgrade,
    /// `Sec-WebSocket-Key` không phải Base64 chuẩn của đúng 16 byte.
    BadKey,
    /// Đệm ra của người gọi quá nhỏ.
    OutputTooSmall,
}

impl HttpError {
    /// Tên lỗi ổn định cho bằng chứng/log (D2-102).
    pub fn name(self) -> &'static str {
        match self {
            HttpError::NeedMore => "need-more",
            HttpError::TooLarge => "too-large",
            HttpError::BadRequest => "bad-request",
            HttpError::NotWebSocketUpgrade => "not-websocket-upgrade",
            HttpError::BadKey => "bad-key",
            HttpError::OutputTooSmall => "output-too-small",
        }
    }
}

/// Lỗi khung WebSocket. [`Self::close_code`] cho mã Close nên gửi lại (RFC 6455 §7.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameError {
    /// Đệm ra của người gọi quá nhỏ khi mã hoá.
    OutputTooSmall,
    /// Bit RSV khác 0 (không có phần mở rộng).
    ReservedBits,
    /// Opcode không thuộc 0x0/0x1/0x2/0x8/0x9/0xA.
    BadOpcode,
    /// Độ dài không tối thiểu, bit MSB của 64-bit bật, hoặc tràn `usize`.
    BadLength,
    /// Mask sai chiều (`MaskPolicy`).
    MaskMismatch,
    /// Khung control quá 125 byte.
    ControlTooLarge,
    /// Khung control bị phân mảnh (`FIN=0`).
    ControlFragmented,
    /// Payload vượt trần người gọi đặt (⇒ Close 1009).
    MessageTooBig,
    /// Khung hợp lệ nhưng lớn hơn bộ đệm người gọi cấp (⇒ Close 1009).
    BufferTooSmall,
    /// Continuation khi chưa có thông điệp dở.
    UnexpectedContinuation,
    /// Khung dữ liệu mới khi thông điệp trước chưa kết thúc.
    FragmentationInProgress,
    /// Payload Close sai dạng hoặc mã Close không hợp lệ.
    InvalidClosePayload,
    /// Text/reason không phải UTF-8.
    InvalidUtf8,
}

impl FrameError {
    /// Mã Close RFC 6455 để gửi lại; `None` là lỗi cục bộ (không phải của peer).
    pub fn close_code(self) -> Option<u16> {
        match self {
            FrameError::OutputTooSmall => None,
            FrameError::MessageTooBig | FrameError::BufferTooSmall => Some(CLOSE_MESSAGE_TOO_BIG),
            FrameError::InvalidUtf8 => Some(CLOSE_INVALID_PAYLOAD),
            _ => Some(CLOSE_PROTOCOL_ERROR),
        }
    }

    /// Tên lỗi ổn định cho bằng chứng/log (D2-102).
    pub fn name(self) -> &'static str {
        match self {
            FrameError::OutputTooSmall => "output-too-small",
            FrameError::ReservedBits => "reserved-bits",
            FrameError::BadOpcode => "bad-opcode",
            FrameError::BadLength => "bad-length",
            FrameError::MaskMismatch => "mask-mismatch",
            FrameError::ControlTooLarge => "control-too-large",
            FrameError::ControlFragmented => "control-fragmented",
            FrameError::MessageTooBig => "message-too-big",
            FrameError::BufferTooSmall => "buffer-too-small",
            FrameError::UnexpectedContinuation => "unexpected-continuation",
            FrameError::FragmentationInProgress => "fragmentation-in-progress",
            FrameError::InvalidClosePayload => "invalid-close-payload",
            FrameError::InvalidUtf8 => "invalid-utf8",
        }
    }
}

// ================================================================ SHA-1 (FIPS 180-4)

/// SHA-1 chạy dòng (chỉ dùng cho `Sec-WebSocket-Accept`; **không** dùng cho mật mã khác).
#[derive(Clone)]
pub struct Sha1 {
    state: [u32; 5],
    len: u64,
    buf: [u8; 64],
    buf_len: usize,
}

impl Default for Sha1 {
    fn default() -> Self {
        Self::new()
    }
}

impl Sha1 {
    pub fn new() -> Self {
        Self {
            state: [
                0x6745_2301,
                0xEFCD_AB89,
                0x98BA_DCFE,
                0x1032_5476,
                0xC3D2_E1F0,
            ],
            len: 0,
            buf: [0u8; 64],
            buf_len: 0,
        }
    }

    /// Nạp thêm dữ liệu (có thể gọi nhiều lần, mọi kích thước).
    pub fn update(&mut self, mut data: &[u8]) {
        self.len = self.len.wrapping_add(data.len() as u64);
        if self.buf_len > 0 {
            let take = (64 - self.buf_len).min(data.len());
            self.buf[self.buf_len..self.buf_len + take].copy_from_slice(&data[..take]);
            self.buf_len += take;
            data = &data[take..];
            if self.buf_len == 64 {
                let block = self.buf;
                self.compress(&block);
                self.buf_len = 0;
            }
        }
        while data.len() >= 64 {
            let (block, rest) = data.split_at(64);
            self.compress(block);
            data = rest;
        }
        if !data.is_empty() {
            self.buf[..data.len()].copy_from_slice(data);
            self.buf_len = data.len();
        }
    }

    /// Kết thúc: đệm `0x80` + 0 + bit-length 64-bit BE rồi trả digest.
    pub fn finalize(mut self) -> [u8; 20] {
        let bit_len = self.len.wrapping_mul(8);
        self.buf[self.buf_len] = 0x80;
        self.buf_len += 1;
        if self.buf_len > 56 {
            for b in &mut self.buf[self.buf_len..64] {
                *b = 0;
            }
            let block = self.buf;
            self.compress(&block);
            self.buf_len = 0;
        }
        for b in &mut self.buf[self.buf_len..56] {
            *b = 0;
        }
        self.buf[56..64].copy_from_slice(&bit_len.to_be_bytes());
        let block = self.buf;
        self.compress(&block);
        let mut out = [0u8; 20];
        for (i, word) in self.state.iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
        }
        out
    }

    fn compress(&mut self, block: &[u8]) {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                block[i * 4],
                block[i * 4 + 1],
                block[i * 4 + 2],
                block[i * 4 + 3],
            ]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let mut a = self.state[0];
        let mut b = self.state[1];
        let mut c = self.state[2];
        let mut d = self.state[3];
        let mut e = self.state[4];
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A82_7999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9_EBA1u32),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1B_BCDCu32),
                _ => (b ^ c ^ d, 0xCA62_C1D6u32),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        self.state[0] = self.state[0].wrapping_add(a);
        self.state[1] = self.state[1].wrapping_add(b);
        self.state[2] = self.state[2].wrapping_add(c);
        self.state[3] = self.state[3].wrapping_add(d);
        self.state[4] = self.state[4].wrapping_add(e);
    }
}

/// SHA-1 một lần.
pub fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h = Sha1::new();
    h.update(data);
    h.finalize()
}

// ================================================================ Base64 / Accept key

const B64_TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Độ dài đầu ra Base64 (có `=`) của `input_len` byte.
pub fn base64_encoded_len(input_len: usize) -> usize {
    input_len.div_ceil(3) * 4
}

/// Mã hoá Base64 chuẩn (có `=`) vào `out`; trả số byte đã ghi.
pub fn base64_encode_into(input: &[u8], out: &mut [u8]) -> Result<usize, HttpError> {
    let need = base64_encoded_len(input.len());
    if out.len() < need {
        return Err(HttpError::OutputTooSmall);
    }
    let mut o = 0usize;
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out[o] = B64_TABLE[((n >> 18) & 63) as usize];
        out[o + 1] = B64_TABLE[((n >> 12) & 63) as usize];
        out[o + 2] = if chunk.len() > 1 {
            B64_TABLE[((n >> 6) & 63) as usize]
        } else {
            b'='
        };
        out[o + 3] = if chunk.len() > 2 {
            B64_TABLE[(n & 63) as usize]
        } else {
            b'='
        };
        o += 4;
    }
    Ok(o)
}

fn b64_value(c: u8) -> Option<u8> {
    match c {
        b'A'..=b'Z' => Some(c - b'A'),
        b'a'..=b'z' => Some(c - b'a' + 26),
        b'0'..=b'9' => Some(c - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

/// `Sec-WebSocket-Key` hợp lệ: Base64 chuẩn của đúng 16 byte (24 ký tự, kết `==`, bit đệm 0).
fn valid_client_key(key: &str) -> bool {
    let b = key.as_bytes();
    if b.len() != 24 || b[22] != b'=' || b[23] != b'=' {
        return false;
    }
    for &c in &b[..22] {
        if b64_value(c).is_none() {
            return false;
        }
    }
    // 16 byte = 128 bit; ký tự Base64 thứ 22 mang 4 bit dữ liệu + 2 bit đệm phải bằng 0.
    matches!(b64_value(b[21]), Some(v) if v & 0x03 == 0)
}

/// `Sec-WebSocket-Accept` (28 ký tự ASCII) — `base64(SHA1(key || GUID))`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AcceptKey {
    bytes: [u8; ACCEPT_KEY_LEN],
}

impl AcceptKey {
    pub fn as_bytes(&self) -> &[u8; ACCEPT_KEY_LEN] {
        &self.bytes
    }

    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.bytes).unwrap_or("")
    }
}

/// Tính `Sec-WebSocket-Accept` từ `Sec-WebSocket-Key` (đã/chưa cắt khoảng trắng đều được).
pub fn accept_key(client_key: &str) -> Result<AcceptKey, HttpError> {
    let key = trim_ows(client_key);
    if !valid_client_key(key) {
        return Err(HttpError::BadKey);
    }
    let mut input = [0u8; 64];
    let n = key.len() + WS_GUID.len();
    input[..key.len()].copy_from_slice(key.as_bytes());
    input[key.len()..n].copy_from_slice(WS_GUID.as_bytes());
    let digest = sha1(&input[..n]);
    let mut bytes = [0u8; ACCEPT_KEY_LEN];
    base64_encode_into(&digest, &mut bytes).map_err(|_| HttpError::OutputTooSmall)?;
    Ok(AcceptKey { bytes })
}

const SWITCHING_PROTOCOLS_HEAD: &[u8] = b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: ";
const WS_PROTOCOL_HEAD: &[u8] = b"\r\nSec-WebSocket-Protocol: ";

fn valid_protocol_token(protocol: &str) -> bool {
    !protocol.is_empty()
        && protocol.bytes().all(|b| {
            b.is_ascii_alphanumeric()
                || matches!(
                    b,
                    b'!' | b'#'
                        | b'$'
                        | b'%'
                        | b'&'
                        | b'\''
                        | b'*'
                        | b'+'
                        | b'-'
                        | b'.'
                        | b'^'
                        | b'_'
                        | b'`'
                        | b'|'
                        | b'~'
                )
        })
}

/// Ghi `101 Switching Protocols` hoàn chỉnh vào `out`; trả số byte đã ghi.
///
/// **`KT-865b`** — `write_switching_protocols_with_protocol` cho server chọn/echo một
/// subprotocol (vd. `vifast-ui`); `write_switching_protocols` giữ hành vi cũ (không header).
pub fn write_switching_protocols(client_key: &str, out: &mut [u8]) -> Result<usize, HttpError> {
    write_switching_protocols_with_protocol(client_key, None, out)
}

/// Ghi `101 Switching Protocols`, kèm `Sec-WebSocket-Protocol: <protocol>` nếu client đã xin
/// (RFC 6455 §4.2.2: server chọn đúng một giá trị client đề xuất). Protocol phải là token
/// ASCII hợp lệ (không CR/LF) — sai ⇒ [`HttpError::BadRequest`].
pub fn write_switching_protocols_with_protocol(
    client_key: &str,
    protocol: Option<&str>,
    out: &mut [u8],
) -> Result<usize, HttpError> {
    let accept = accept_key(client_key)?;
    let proto_len = match protocol {
        Some(p) if valid_protocol_token(p) => WS_PROTOCOL_HEAD.len() + p.len(),
        Some(_) => return Err(HttpError::BadRequest),
        None => 0,
    };
    let need = SWITCHING_PROTOCOLS_HEAD.len() + ACCEPT_KEY_LEN + proto_len + 4;
    if out.len() < need {
        return Err(HttpError::OutputTooSmall);
    }
    let head = SWITCHING_PROTOCOLS_HEAD.len();
    out[..head].copy_from_slice(SWITCHING_PROTOCOLS_HEAD);
    out[head..head + ACCEPT_KEY_LEN].copy_from_slice(accept.as_bytes());
    let mut at = head + ACCEPT_KEY_LEN;
    if let Some(p) = protocol {
        out[at..at + WS_PROTOCOL_HEAD.len()].copy_from_slice(WS_PROTOCOL_HEAD);
        at += WS_PROTOCOL_HEAD.len();
        out[at..at + p.len()].copy_from_slice(p.as_bytes());
        at += p.len();
    }
    out[at..at + 4].copy_from_slice(b"\r\n\r\n");
    Ok(at + 4)
}

// ================================================================ HTTP/1.1 Upgrade

fn trim_ows(s: &str) -> &str {
    s.trim_matches(|c: char| c == ' ' || c == '\t')
}

fn has_token(list: &str, token: &str) -> bool {
    for part in list.split(',') {
        if trim_ows(part).eq_ignore_ascii_case(token) {
            return true;
        }
    }
    false
}

/// Yêu cầu HTTP/1.1 đã phân tích (chỉ phần đầu; byte sau `\r\n\r\n` không bị đụng tới).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HttpRequest<'a> {
    pub method: &'a str,
    /// Target nguyên văn (path + query).
    pub target: &'a str,
    /// Phần trước `?`.
    pub path: &'a str,
    /// Phần sau `?` (rỗng nếu không có).
    pub query: &'a str,
    pub http_version: &'a str,
    /// `true` ⇔ target có dấu `?` (kể cả query rỗng) — **`KT-865b`**: guest từ chối mọi query.
    pub has_query: bool,
    /// Giá trị `Sec-WebSocket-Key` (đã cắt OWS); trùng header ⇒ giữ giá trị đầu + cờ dưới.
    pub ws_key: Option<&'a str>,
    pub ws_version: Option<&'a str>,
    /// **`KT-865b`** — header `Authorization` (đã cắt OWS) + cờ trùng.
    pub authorization: Option<&'a str>,
    /// **`KT-865b`** — header `Sec-WebSocket-Protocol` (giá trị thô, đã cắt OWS) + cờ trùng.
    pub ws_protocol: Option<&'a str>,
    pub duplicate_authorization: bool,
    pub duplicate_ws_protocol: bool,
    pub duplicate_ws_key: bool,
    pub duplicate_ws_version: bool,
    pub upgrade_websocket: bool,
    pub connection_upgrade: bool,
}

impl<'a> HttpRequest<'a> {
    /// Lấy tham số query theo tên (trùng tên ⇒ phần tử cuối thắng, khớp `server.rs`).
    pub fn query_param(&self, name: &str) -> Option<&'a str> {
        let mut found = None;
        for pair in self.query.split('&') {
            if let Some((k, v)) = pair.split_once('=') {
                if k == name {
                    found = Some(v);
                }
            }
        }
        found
    }

    /// Kiểm yêu cầu là WebSocket Upgrade hợp lệ và trả `Sec-WebSocket-Key` đã cắt OWS.
    pub fn validate_upgrade(&self) -> Result<&'a str, HttpError> {
        if self.method != "GET"
            || !self.upgrade_websocket
            || !self.connection_upgrade
            || self.ws_version != Some("13")
        {
            return Err(HttpError::NotWebSocketUpgrade);
        }
        let key = self.ws_key.ok_or(HttpError::NotWebSocketUpgrade)?;
        accept_key(key)?;
        Ok(key)
    }
}

/// Phân tích phần đầu một yêu cầu HTTP/1.1 trong `buf`.
///
/// - Chưa có `\r\n\r\n` và `buf.len() < MAX_HTTP_HEADER` ⇒ [`HttpError::NeedMore`].
/// - Có `\r\n\r\n` trong `MAX_HTTP_HEADER` ⇒ trả [`HttpRequest`] (bỏ qua mọi byte sau đó).
pub fn parse_http_request(buf: &[u8]) -> Result<HttpRequest<'_>, HttpError> {
    let scan_limit = buf.len().min(MAX_HTTP_HEADER);
    let mut end = None;
    let mut i = 0usize;
    while i + 4 <= scan_limit {
        if &buf[i..i + 4] == b"\r\n\r\n" {
            end = Some(i + 4);
            break;
        }
        i += 1;
    }
    let Some(end) = end else {
        return if buf.len() >= MAX_HTTP_HEADER {
            Err(HttpError::TooLarge)
        } else {
            Err(HttpError::NeedMore)
        };
    };
    let head = core::str::from_utf8(&buf[..end - 4]).map_err(|_| HttpError::BadRequest)?;
    let mut lines = head.split("\r\n");
    let request_line = lines.next().ok_or(HttpError::BadRequest)?;
    let mut parts = request_line.split(' ');
    let method = parts.next().ok_or(HttpError::BadRequest)?;
    let target = parts.next().ok_or(HttpError::BadRequest)?;
    let http_version = parts.next().ok_or(HttpError::BadRequest)?;
    if parts.next().is_some()
        || method.is_empty()
        || target.is_empty()
        || !http_version.starts_with("HTTP/1.")
    {
        return Err(HttpError::BadRequest);
    }
    let has_query = target.contains('?');
    let (path, query) = match target.split_once('?') {
        Some((path, query)) => (path, query),
        None => (target, ""),
    };
    if !path.starts_with('/') {
        return Err(HttpError::BadRequest);
    }
    let mut ws_key = None;
    let mut ws_version = None;
    let mut authorization = None;
    let mut ws_protocol = None;
    let mut duplicate_authorization = false;
    let mut duplicate_ws_protocol = false;
    let mut duplicate_ws_key = false;
    let mut duplicate_ws_version = false;
    let mut upgrade_websocket = false;
    let mut connection_upgrade = false;
    for line in lines {
        if line.is_empty() {
            continue;
        }
        let (name, value) = line.split_once(':').ok_or(HttpError::BadRequest)?;
        let name = trim_ows(name);
        let value = trim_ows(value);
        if name.eq_ignore_ascii_case("sec-websocket-key") {
            if ws_key.replace(value).is_some() {
                duplicate_ws_key = true;
            }
        } else if name.eq_ignore_ascii_case("sec-websocket-version") {
            if ws_version.replace(value).is_some() {
                duplicate_ws_version = true;
            }
        } else if name.eq_ignore_ascii_case("authorization") {
            if authorization.replace(value).is_some() {
                duplicate_authorization = true;
            }
        } else if name.eq_ignore_ascii_case("sec-websocket-protocol") {
            if ws_protocol.replace(value).is_some() {
                duplicate_ws_protocol = true;
            }
        } else if name.eq_ignore_ascii_case("upgrade") {
            upgrade_websocket |= has_token(value, "websocket");
        } else if name.eq_ignore_ascii_case("connection") {
            connection_upgrade |= has_token(value, "upgrade");
        }
    }
    Ok(HttpRequest {
        method,
        target,
        path,
        query,
        http_version,
        has_query,
        ws_key,
        ws_version,
        authorization,
        ws_protocol,
        duplicate_authorization,
        duplicate_ws_protocol,
        duplicate_ws_key,
        duplicate_ws_version,
        upgrade_websocket,
        connection_upgrade,
    })
}

// ================================================================ khung RFC 6455

/// Opcode khung WebSocket.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opcode {
    Continuation,
    Text,
    Binary,
    Close,
    Ping,
    Pong,
}

impl Opcode {
    pub fn from_u8(v: u8) -> Option<Self> {
        match v {
            0x0 => Some(Opcode::Continuation),
            0x1 => Some(Opcode::Text),
            0x2 => Some(Opcode::Binary),
            0x8 => Some(Opcode::Close),
            0x9 => Some(Opcode::Ping),
            0xA => Some(Opcode::Pong),
            _ => None,
        }
    }

    pub fn to_u8(self) -> u8 {
        match self {
            Opcode::Continuation => 0x0,
            Opcode::Text => 0x1,
            Opcode::Binary => 0x2,
            Opcode::Close => 0x8,
            Opcode::Ping => 0x9,
            Opcode::Pong => 0xA,
        }
    }

    pub fn is_control(self) -> bool {
        matches!(self, Opcode::Close | Opcode::Ping | Opcode::Pong)
    }
}

/// Chiều mask bắt buộc khi giải khung: server nhận frame client **phải** mask
/// ([`MaskPolicy::Require`]); client nhận frame server **không được** mask
/// ([`MaskPolicy::Forbid`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MaskPolicy {
    Require,
    Forbid,
}

/// Khung đã giải (payload đã bỏ mask, mượn từ bộ đệm của [`StreamDecoder`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Frame<'a> {
    pub fin: bool,
    pub opcode: Opcode,
    pub payload: &'a [u8],
}

/// Độ dài khung trên dây (header + mask tuỳ chọn + payload).
pub fn encoded_frame_len(payload_len: usize, masked: bool) -> usize {
    let extra_len_bytes = if payload_len <= 125 {
        0
    } else if payload_len <= u16::MAX as usize {
        2
    } else {
        8
    };
    2 + extra_len_bytes + if masked { 4 } else { 0 } + payload_len
}

/// Mã hoá một khung hoàn chỉnh (`FIN=1`) — `mask=None` cho server, `Some(mask)` cho client.
pub fn encode_frame(
    opcode: Opcode,
    payload: &[u8],
    mask: Option<[u8; 4]>,
    out: &mut [u8],
) -> Result<usize, FrameError> {
    encode_frame_fin(true, opcode, payload, mask, out)
}

/// Như [`encode_frame`] nhưng cho phép `fin=false` (khung phân mảnh; control không được phân mảnh).
pub fn encode_frame_fin(
    fin: bool,
    opcode: Opcode,
    payload: &[u8],
    mask: Option<[u8; 4]>,
    out: &mut [u8],
) -> Result<usize, FrameError> {
    if opcode.is_control() {
        if !fin {
            return Err(FrameError::ControlFragmented);
        }
        if payload.len() > 125 {
            return Err(FrameError::ControlTooLarge);
        }
    }
    let need = encoded_frame_len(payload.len(), mask.is_some());
    if out.len() < need {
        return Err(FrameError::OutputTooSmall);
    }
    let mut o = 0usize;
    out[o] = (if fin { 0x80 } else { 0 }) | opcode.to_u8();
    o += 1;
    let mbit = if mask.is_some() { 0x80u8 } else { 0 };
    let len = payload.len();
    if len <= 125 {
        out[o] = mbit | (len as u8);
        o += 1;
    } else if len <= u16::MAX as usize {
        out[o] = mbit | 126;
        o += 1;
        out[o..o + 2].copy_from_slice(&(len as u16).to_be_bytes());
        o += 2;
    } else {
        out[o] = mbit | 127;
        o += 1;
        out[o..o + 8].copy_from_slice(&(len as u64).to_be_bytes());
        o += 8;
    }
    match mask {
        Some(m) => {
            out[o..o + 4].copy_from_slice(&m);
            o += 4;
            for (i, &b) in payload.iter().enumerate() {
                out[o + i] = b ^ m[i & 3];
            }
            o += payload.len();
        }
        None => {
            out[o..o + payload.len()].copy_from_slice(payload);
            o += payload.len();
        }
    }
    Ok(o)
}

fn valid_close_code(code: u16) -> bool {
    matches!(code, 1000..=1003 | 1007..=1014 | 3000..=4999)
}

/// Kiểm payload một khung Close: rỗng ⇒ `Ok(None)`; có mã 2 byte + reason UTF-8 ⇒ `Ok(Some(code))`.
pub fn close_payload_code(payload: &[u8]) -> Result<Option<u16>, FrameError> {
    match payload.len() {
        0 => Ok(None),
        1 => Err(FrameError::InvalidClosePayload),
        _ => {
            let code = u16::from_be_bytes([payload[0], payload[1]]);
            if !valid_close_code(code) {
                return Err(FrameError::InvalidClosePayload);
            }
            if core::str::from_utf8(&payload[2..]).is_err() {
                return Err(FrameError::InvalidUtf8);
            }
            Ok(Some(code))
        }
    }
}

/// Mã hoá khung Close (`code=None` ⇒ payload phải rỗng).
pub fn encode_close(
    code: Option<u16>,
    reason: &str,
    mask: Option<[u8; 4]>,
    out: &mut [u8],
) -> Result<usize, FrameError> {
    let reason_bytes = reason.as_bytes();
    if code.is_none() && !reason_bytes.is_empty() {
        return Err(FrameError::InvalidClosePayload);
    }
    if let Some(c) = code {
        if !valid_close_code(c) {
            return Err(FrameError::InvalidClosePayload);
        }
    }
    let payload_len = reason_bytes.len() + if code.is_some() { 2 } else { 0 };
    if payload_len > 125 {
        return Err(FrameError::ControlTooLarge);
    }
    let mut payload = [0u8; 125];
    let mut n = 0usize;
    if let Some(c) = code {
        payload[..2].copy_from_slice(&c.to_be_bytes());
        n = 2;
    }
    payload[n..n + reason_bytes.len()].copy_from_slice(reason_bytes);
    n += reason_bytes.len();
    encode_frame(Opcode::Close, &payload[..n], mask, out)
}

/// Bộ giải khung dòng trên bộ đệm cố định của người gọi (0 cấp phát).
///
/// `next`/`drain` giải mask tại chỗ rồi giao [`Frame`] qua callback và tiêu thụ khung;
/// nhiều khung trong một lần `push` được lấy hết bằng `drain`. Đệm phải đủ lớn cho
/// `header tối đa (14) + payload tối đa muốn nhận`; khung vượt sức chứa ⇒
/// [`FrameError::BufferTooSmall`] (Close 1009), không treo.
pub struct StreamDecoder<'a> {
    buf: &'a mut [u8],
    len: usize,
    policy: MaskPolicy,
    max_payload: usize,
}

impl<'a> StreamDecoder<'a> {
    pub fn new(buf: &'a mut [u8], policy: MaskPolicy, max_payload: usize) -> Self {
        Self {
            buf,
            len: 0,
            policy,
            max_payload,
        }
    }

    pub fn buffered(&self) -> usize {
        self.len
    }

    pub fn free(&self) -> usize {
        self.buf.len() - self.len
    }

    /// **`KT-846b`** — chép phần đệm chưa tiêu thụ (khung dở) ra `out` rồi xoá đệm; trả số byte
    /// đã chép. Server guest dùng lại bộ đệm khung giữa các lượt đọc TCP mà không cần
    /// `StreamDecoder` sống lâu (0 cấp phát).
    pub fn take_buffered(&mut self, out: &mut [u8]) -> usize {
        let n = self.len.min(out.len());
        out[..n].copy_from_slice(&self.buf[..n]);
        self.len = 0;
        n
    }

    /// Nạp tối đa phần đệm còn trống; trả số byte đã nhận (phần thừa người gọi giữ lại).
    pub fn push(&mut self, data: &[u8]) -> usize {
        let take = data.len().min(self.free());
        self.buf[self.len..self.len + take].copy_from_slice(&data[..take]);
        self.len += take;
        take
    }

    /// Lấy một khung hoàn chỉnh nếu có: `Ok(true)` = đã giao qua `on_frame`, `Ok(false)` = cần
    /// thêm byte (đọc TCP tiếp), `Err` = lỗi giao thức (dùng [`FrameError::close_code`]).
    pub fn next<F: for<'b> FnMut(Frame<'b>)>(
        &mut self,
        mut on_frame: F,
    ) -> Result<bool, FrameError> {
        if self.len < 2 {
            return Ok(false);
        }
        let b0 = self.buf[0];
        let b1 = self.buf[1];
        let fin = (b0 & 0x80) != 0;
        if (b0 & 0x70) != 0 {
            return Err(FrameError::ReservedBits);
        }
        let opcode = Opcode::from_u8(b0 & 0x0f).ok_or(FrameError::BadOpcode)?;
        let masked = (b1 & 0x80) != 0;
        match self.policy {
            MaskPolicy::Require if !masked => return Err(FrameError::MaskMismatch),
            MaskPolicy::Forbid if masked => return Err(FrameError::MaskMismatch),
            _ => {}
        }
        let len7 = b1 & 0x7f;
        let (payload_len, mut header) = match len7 {
            0..=125 => (len7 as usize, 2usize),
            126 => {
                if self.len < 4 {
                    return Ok(false);
                }
                let v = u16::from_be_bytes([self.buf[2], self.buf[3]]);
                if v < 126 {
                    return Err(FrameError::BadLength);
                }
                (v as usize, 4usize)
            }
            127 => {
                if self.len < 10 {
                    return Ok(false);
                }
                let mut b = [0u8; 8];
                b.copy_from_slice(&self.buf[2..10]);
                let v = u64::from_be_bytes(b);
                if v & 0x8000_0000_0000_0000 != 0 || v <= u16::MAX as u64 {
                    return Err(FrameError::BadLength);
                }
                let v = usize::try_from(v).map_err(|_| FrameError::MessageTooBig)?;
                (v, 10usize)
            }
            _ => return Err(FrameError::BadLength),
        };
        if opcode.is_control() {
            if !fin {
                return Err(FrameError::ControlFragmented);
            }
            if payload_len > 125 {
                return Err(FrameError::ControlTooLarge);
            }
        }
        if payload_len > self.max_payload {
            return Err(FrameError::MessageTooBig);
        }
        let mask = if masked {
            if self.len < header + 4 {
                return Ok(false);
            }
            let m = [
                self.buf[header],
                self.buf[header + 1],
                self.buf[header + 2],
                self.buf[header + 3],
            ];
            header += 4;
            Some(m)
        } else {
            None
        };
        let total = header
            .checked_add(payload_len)
            .ok_or(FrameError::MessageTooBig)?;
        if total > self.buf.len() {
            return Err(FrameError::BufferTooSmall);
        }
        if self.len < total {
            return Ok(false);
        }
        if let Some(m) = mask {
            for i in 0..payload_len {
                self.buf[header + i] ^= m[i & 3];
            }
        }
        {
            let frame = Frame {
                fin,
                opcode,
                payload: &self.buf[header..total],
            };
            on_frame(frame);
        }
        self.buf.copy_within(total..self.len, 0);
        self.len -= total;
        Ok(true)
    }

    /// Lấy hết các khung hoàn chỉnh hiện có; trả số khung đã giao.
    pub fn drain<F: for<'b> FnMut(Frame<'b>)>(
        &mut self,
        mut on_frame: F,
    ) -> Result<usize, FrameError> {
        let mut n = 0usize;
        while self.next(&mut on_frame)? {
            n += 1;
        }
        Ok(n)
    }
}

// ================================================================ thông điệp phân mảnh + UTF-8

/// Loại thông điệp dữ liệu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MessageKind {
    Text,
    Binary,
}

#[derive(Clone, Copy, Debug, Default)]
struct Utf8Stream {
    pending: [u8; 4],
    pending_len: usize,
}

impl Utf8Stream {
    fn reset(&mut self) {
        self.pending_len = 0;
    }

    /// Kiểm UTF-8 tăng dần: bảo toàn tối đa 3 byte dở dang giữa các mảnh.
    fn feed(&mut self, mut bytes: &[u8]) -> Result<(), ()> {
        loop {
            if self.pending_len > 0 {
                if bytes.is_empty() {
                    return Ok(());
                }
                let pl = self.pending_len;
                let take = (4 - pl).min(bytes.len());
                let mut buf = [0u8; 4];
                buf[..pl].copy_from_slice(&self.pending[..pl]);
                buf[pl..pl + take].copy_from_slice(&bytes[..take]);
                let total = pl + take;
                match core::str::from_utf8(&buf[..total]) {
                    Ok(_) => {
                        self.pending_len = 0;
                        bytes = &bytes[take..];
                        continue;
                    }
                    Err(e) => {
                        if e.error_len().is_some() {
                            return Err(());
                        }
                        let valid = e.valid_up_to();
                        if valid < pl {
                            return Err(());
                        }
                        let tail = &buf[valid..total];
                        if tail.len() >= 4 {
                            return Err(());
                        }
                        self.pending[..tail.len()].copy_from_slice(tail);
                        self.pending_len = tail.len();
                        bytes = &bytes[take..];
                        continue;
                    }
                }
            }
            if bytes.is_empty() {
                return Ok(());
            }
            match core::str::from_utf8(bytes) {
                Ok(_) => return Ok(()),
                Err(e) if e.error_len().is_none() => {
                    let tail = &bytes[e.valid_up_to()..];
                    if tail.is_empty() || tail.len() >= 4 {
                        return Err(());
                    }
                    self.pending[..tail.len()].copy_from_slice(tail);
                    self.pending_len = tail.len();
                    return Ok(());
                }
                Err(_) => return Err(()),
            }
        }
    }

    fn finish(&self) -> Result<(), ()> {
        if self.pending_len == 0 {
            Ok(())
        } else {
            Err(())
        }
    }
}

/// Máy trạng thái phân mảnh mức tối thiểu: kiểm thứ tự khung dữ liệu/continuation, trần tổng
/// thông điệp và UTF-8 của Text (kể cả ký tự vắt qua nhiều khung). Control chen giữa được phép
/// và không tính vào thông điệp.
pub struct MessageState {
    kind: Option<MessageKind>,
    total: usize,
    max_message: usize,
    utf8: Utf8Stream,
}

impl MessageState {
    pub fn new(max_message: usize) -> Self {
        Self {
            kind: None,
            total: 0,
            max_message,
            utf8: Utf8Stream::default(),
        }
    }

    /// Xoá trạng thái thông điệp đang dở (không đổi trần).
    pub fn reset(&mut self) {
        self.kind = None;
        self.total = 0;
        self.utf8.reset();
    }

    /// Loại thông điệp đang dở (nếu có).
    pub fn in_progress(&self) -> Option<MessageKind> {
        self.kind
    }

    /// Số byte dữ liệu đã nhận của thông điệp đang dở.
    pub fn message_len(&self) -> usize {
        self.total
    }

    /// Nạp một khung đã giải: trả `Ok(Some(kind))` khi thông điệp dữ liệu hoàn tất ở khung này,
    /// `Ok(None)` khi còn phân mảnh/đây là control, `Err` khi vi phạm giao thức.
    pub fn on_frame(&mut self, frame: &Frame<'_>) -> Result<Option<MessageKind>, FrameError> {
        match frame.opcode {
            Opcode::Close | Opcode::Ping | Opcode::Pong => Ok(None),
            Opcode::Text | Opcode::Binary => {
                if self.kind.is_some() {
                    self.reset();
                    return Err(FrameError::FragmentationInProgress);
                }
                let kind = if frame.opcode == Opcode::Text {
                    MessageKind::Text
                } else {
                    MessageKind::Binary
                };
                if frame.payload.len() > self.max_message {
                    self.reset();
                    return Err(FrameError::MessageTooBig);
                }
                self.utf8.reset();
                self.total = frame.payload.len();
                if kind == MessageKind::Text && self.utf8.feed(frame.payload).is_err() {
                    self.reset();
                    return Err(FrameError::InvalidUtf8);
                }
                if frame.fin {
                    if kind == MessageKind::Text && self.utf8.finish().is_err() {
                        self.reset();
                        return Err(FrameError::InvalidUtf8);
                    }
                    self.reset();
                    return Ok(Some(kind));
                }
                self.kind = Some(kind);
                Ok(None)
            }
            Opcode::Continuation => {
                let Some(kind) = self.kind else {
                    return Err(FrameError::UnexpectedContinuation);
                };
                if frame.payload.len() > self.max_message - self.total {
                    self.reset();
                    return Err(FrameError::MessageTooBig);
                }
                self.total += frame.payload.len();
                if kind == MessageKind::Text && self.utf8.feed(frame.payload).is_err() {
                    self.reset();
                    return Err(FrameError::InvalidUtf8);
                }
                if frame.fin {
                    if kind == MessageKind::Text && self.utf8.finish().is_err() {
                        self.reset();
                        return Err(FrameError::InvalidUtf8);
                    }
                    self.reset();
                    return Ok(Some(kind));
                }
                Ok(None)
            }
        }
    }
}
