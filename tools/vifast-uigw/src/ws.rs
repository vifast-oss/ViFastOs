// SPDX-License-Identifier: MIT OR Apache-2.0
//! WebSocket RFC 6455 + HTTP tối giản bằng `std` thuần (`#![forbid(unsafe_code)]`, 0 dep ngoài).

use std::io::{self, Read, Write};
use std::net::TcpStream;

const WS_GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
/// Trần phần đầu HTTP/1.1 `[TK]` (16 KiB) — chặn client rác làm phình bộ nhớ.
const MAX_HTTP_HEADER: usize = 16 * 1024;
/// Kích thước payload WebSocket tối đa mỗi khung `[TK]` (512 KiB).
pub const MAX_WS_PAYLOAD: usize = 512 * 1024;

/// SHA-1 chuẩn FIPS 180-4 (chỉ dùng cho `Sec-WebSocket-Accept` của RFC 6455).
pub fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [
        0x6745_2301,
        0xEFCD_AB89,
        0x98BA_DCFE,
        0x1032_5476,
        0xC3D2_E1F0,
    ];
    let bit_len = (data.len() as u64) * 8;
    let mut msg = data.to_vec();
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.as_chunks::<64>().0 {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A82_7999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9_EBA1u32),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1B_BCDC),
                _ => (b ^ c ^ d, 0xCA62_C1D6),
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
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
    }
    let mut out = [0u8; 20];
    for (i, &word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

pub fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

pub fn ws_accept_key(client_key: &str) -> String {
    let mut buf = String::with_capacity(client_key.len() + WS_GUID.len());
    buf.push_str(client_key.trim());
    buf.push_str(WS_GUID);
    base64_encode(&sha1(buf.as_bytes()))
}

/// Yêu cầu HTTP đã phân tích sơ bộ.
pub struct HttpRequest {
    pub path: String,
    pub ws_key: Option<String>,
}

/// Đọc phần đầu HTTP/1.1 từ kết nối TCP **từng byte, không đệm trước**: client có thể gửi header
/// handshake và khung WebSocket đầu trong **cùng một gói TCP**; byte của khung phải còn nguyên
/// trên stream cho [`read_frame`] (đọc qua `BufReader` rồi bỏ sẽ nuốt mất khung đầu).
pub fn read_http_request(stream: &mut TcpStream) -> io::Result<HttpRequest> {
    let mut raw = Vec::new();
    let mut byte = [0u8; 1];
    while raw.len() < MAX_HTTP_HEADER {
        stream.read_exact(&mut byte)?;
        raw.push(byte[0]);
        if raw.ends_with(b"\r\n\r\n") {
            break;
        }
    }
    if !raw.ends_with(b"\r\n\r\n") {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "header HTTP vượt MAX_HTTP_HEADER",
        ));
    }
    let head = std::str::from_utf8(&raw)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "header HTTP không phải UTF-8"))?;
    let mut lines = head.lines();
    let first = lines.next().unwrap_or("");
    let path = first.split_whitespace().nth(1).unwrap_or("/").to_string();
    let mut ws_key = None;
    for line in lines.take(64) {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            break;
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            if k.eq_ignore_ascii_case("sec-websocket-key") {
                ws_key = Some(v.trim().to_string());
            }
        }
    }
    Ok(HttpRequest { path, ws_key })
}

pub fn write_http_response(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    body: &[u8],
) -> io::Result<()> {
    let hdr = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n\r\n",
        body.len()
    );
    stream.write_all(hdr.as_bytes())?;
    stream.write_all(body)?;
    stream.flush()
}

pub fn write_ws_upgrade(stream: &mut TcpStream, client_key: &str) -> io::Result<()> {
    let accept = ws_accept_key(client_key);
    let resp = format!(
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
    );
    stream.write_all(resp.as_bytes())?;
    stream.flush()
}

#[derive(Debug, PartialEq, Eq)]
pub enum WsFrame {
    Binary(Vec<u8>),
    Ping(Vec<u8>),
    Pong(Vec<u8>),
    Close,
}

/// Đọc một khung WebSocket hoàn chỉnh. `require_mask = true` phía server, `false` phía client.
pub fn read_frame(r: &mut impl Read, require_mask: bool) -> io::Result<WsFrame> {
    let mut hdr = [0u8; 2];
    r.read_exact(&mut hdr)?;
    let opcode = hdr[0] & 0x0f;
    let masked = (hdr[1] & 0x80) != 0;
    if require_mask && !masked {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "client frame thiếu mask",
        ));
    }
    let len_code = (hdr[1] & 0x7f) as u64;
    let payload_len: usize = match len_code {
        0..=125 => len_code as usize,
        126 => {
            let mut b = [0u8; 2];
            r.read_exact(&mut b)?;
            u16::from_be_bytes(b) as usize
        }
        127 => {
            let mut b = [0u8; 8];
            r.read_exact(&mut b)?;
            let l = u64::from_be_bytes(b);
            usize::try_from(l)
                .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "len tràn"))?
        }
        _ => unreachable!(),
    };
    if payload_len > MAX_WS_PAYLOAD {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "khung vượt MAX_WS_PAYLOAD",
        ));
    }
    let mask_key = if masked {
        let mut m = [0u8; 4];
        r.read_exact(&mut m)?;
        Some(m)
    } else {
        None
    };
    let mut payload = vec![0u8; payload_len];
    r.read_exact(&mut payload)?;
    if let Some(m) = mask_key {
        for (i, b) in payload.iter_mut().enumerate() {
            *b ^= m[i & 3];
        }
    }
    Ok(match opcode {
        0x2 | 0x1 => WsFrame::Binary(payload),
        0x8 => WsFrame::Close,
        0x9 => WsFrame::Ping(payload),
        0xA => WsFrame::Pong(payload),
        _ => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "opcode không hỗ trợ",
            ));
        }
    })
}

/// Ghi một khung WebSocket (`opcode`: 0x2 binary, 0x8 close, 0xA pong).
pub fn write_frame(
    w: &mut impl Write,
    opcode: u8,
    payload: &[u8],
    mask: Option<[u8; 4]>,
) -> io::Result<()> {
    let mut hdr = Vec::with_capacity(14);
    hdr.push(0x80 | (opcode & 0x0f));
    let mask_bit = if mask.is_some() { 0x80u8 } else { 0 };
    if payload.len() <= 125 {
        hdr.push(mask_bit | (payload.len() as u8));
    } else if payload.len() <= u16::MAX as usize {
        hdr.push(mask_bit | 126);
        hdr.extend_from_slice(&(payload.len() as u16).to_be_bytes());
    } else {
        hdr.push(mask_bit | 127);
        hdr.extend_from_slice(&(payload.len() as u64).to_be_bytes());
    }
    if let Some(m) = mask {
        hdr.extend_from_slice(&m);
        w.write_all(&hdr)?;
        let masked: Vec<u8> = payload
            .iter()
            .enumerate()
            .map(|(i, b)| b ^ m[i & 3])
            .collect();
        w.write_all(&masked)?;
    } else {
        w.write_all(&hdr)?;
        w.write_all(payload)?;
    }
    w.flush()
}

/// Bắt tay WebSocket phía client.
pub fn client_handshake(addr: &str, path: &str) -> io::Result<TcpStream> {
    let mut stream = TcpStream::connect(addr)?;
    stream.set_nodelay(true)?;
    let key = "dGhlIHNhbXBsZSBub25jZQ==";
    let req = format!(
        "GET {path} HTTP/1.1\r\nHost: {addr}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n\r\n"
    );
    stream.write_all(req.as_bytes())?;
    stream.flush()?;

    // Đọc đúng tới `\r\n\r\n` mà không nuốt byte thừa sau header
    let mut resp = Vec::new();
    let mut byte = [0u8; 1];
    while resp.len() < 4096 {
        stream.read_exact(&mut byte)?;
        resp.push(byte[0]);
        if resp.ends_with(b"\r\n\r\n") {
            break;
        }
    }
    let text = String::from_utf8_lossy(&resp);
    let expected = ws_accept_key(key);
    if !text.starts_with("HTTP/1.1 101") || !text.contains(&expected) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!("handshake thất bại: {text}"),
        ));
    }
    Ok(stream)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Vector kiểm thử chính thức từ RFC 6455 §1.3.
    #[test]
    fn rfc6455_accept_key_vector() {
        assert_eq!(
            ws_accept_key("dGhlIHNhbXBsZSBub25jZQ=="),
            "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="
        );
    }

    /// Client gửi header handshake **và** khung WebSocket đầu trong cùng một gói TCP: byte của
    /// khung phải còn nguyên trên stream cho `read_frame` (đọc header không được đệm trước rồi bỏ).
    #[test]
    fn handshake_khong_nuot_khung_dau_cung_goi_tcp() {
        use std::net::TcpListener;
        use std::time::Duration;

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        let payload = b"xin-chao".to_vec();
        let key = "dGhlIHNhbXBsZSBub25jZQ==";
        let mut wire = format!(
            "GET /ws?role=local HTTP/1.1\r\nHost: {addr}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n\r\n"
        )
        .into_bytes();
        write_frame(&mut wire, 0x2, &payload, Some([9, 8, 7, 6])).unwrap();

        let mut client = TcpStream::connect(addr).expect("connect");
        client.set_nodelay(true).expect("nodelay");
        client.write_all(&wire).expect("ghi handshake + frame");
        client.flush().expect("flush");
        let (mut server, _) = listener.accept().expect("accept");
        // Đợi cả hai phần chắc chắn đã nằm trong buffer nhận của server — đúng kịch bản cùng gói.
        std::thread::sleep(Duration::from_millis(50));
        server
            .set_read_timeout(Some(Duration::from_secs(2)))
            .expect("timeout");

        let req = read_http_request(&mut server).expect("đọc header");
        assert_eq!(req.path, "/ws?role=local");
        assert_eq!(req.ws_key.as_deref(), Some(key));
        assert_eq!(
            read_frame(&mut server, true).expect("khung đầu gửi kèm handshake phải còn nguyên"),
            WsFrame::Binary(payload)
        );
    }

    #[test]
    fn frame_round_trip_masked_and_medium_len() {
        let data = vec![0x5Au8; 300];
        let mut wire = Vec::new();
        write_frame(&mut wire, 0x2, &data, Some([1, 2, 3, 4])).unwrap();
        let mut cursor = io::Cursor::new(wire);
        assert_eq!(
            read_frame(&mut cursor, true).unwrap(),
            WsFrame::Binary(data)
        );
    }
}
