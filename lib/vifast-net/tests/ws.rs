// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-846a** — host test cho codec WebSocket RFC 6455 `no_std` 0-alloc (`vifast_net::ws`).
//!
//! Bộ kiểm gồm: vector chính thức RFC 6455 §1.3 (`Sec-WebSocket-Accept`), SHA-1/Base64 thuần,
//! phân tích HTTP/1.1 Upgrade (kể cả byte khung đi kèm trong cùng buffer), sinh 101, khung
//! Text/Binary/Close/Ping/Pong với độ dài 7/16/64-bit, mask hai chiều, nhiều khung trong một
//! lần `push`, TCP phân mảnh từng byte, trần payload ⇒ Close 1009, lỗi giao thức ⇒ Close 1002,
//! phân mảnh/continuation + UTF-8 vắt qua khung, và kiểm tĩnh nguồn codec không dùng `alloc`.
//!
//! Đỏ-trước: tệp này được viết trước khi `lib/vifast-net/src/ws.rs` tồn tại (D2-05).

use vifast_net::ws::{
    accept_key, base64_encode_into, base64_encoded_len, close_payload_code, encode_close,
    encode_frame, encode_frame_fin, encoded_frame_len, parse_http_request, sha1,
    write_switching_protocols, Frame, FrameError, HttpError, MaskPolicy, MessageKind, MessageState,
    Opcode, Sha1, StreamDecoder, CLOSE_INVALID_PAYLOAD, CLOSE_MESSAGE_TOO_BIG, CLOSE_NORMAL,
    CLOSE_PROTOCOL_ERROR, MAX_HTTP_HEADER,
};

const RFC_KEY: &str = "dGhlIHNhbXBsZSBub25jZQ==";
const RFC_ACCEPT: &str = "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=";

fn hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

/// Dựng khung "thô" không qua bộ mã hoá — dùng cho ca âm (RSV, opcode lạ, control quá cỡ…).
fn raw_frame(fin: bool, rsv: u8, opcode: u8, mask: Option<[u8; 4]>, payload: &[u8]) -> Vec<u8> {
    let mut v = Vec::new();
    v.push((if fin { 0x80 } else { 0 }) | (rsv & 0x70) | (opcode & 0x0f));
    let mbit = if mask.is_some() { 0x80 } else { 0 };
    let len = payload.len();
    if len <= 125 {
        v.push(mbit | (len as u8));
    } else if len <= 0xffff {
        v.push(mbit | 126);
        v.extend_from_slice(&(len as u16).to_be_bytes());
    } else {
        v.push(mbit | 127);
        v.extend_from_slice(&(len as u64).to_be_bytes());
    }
    match mask {
        Some(m) => {
            v.extend_from_slice(&m);
            for (i, b) in payload.iter().enumerate() {
                v.push(b ^ m[i & 3]);
            }
        }
        None => v.extend_from_slice(payload),
    }
    v
}

type Got = (bool, Opcode, Vec<u8>);

/// Giải toàn bộ khung trong `wire` bằng bộ đệm lớn (#[allow] không cần: test host có `std`).
fn decode_all(wire: &[u8], policy: MaskPolicy, max_payload: usize) -> Result<Vec<Got>, FrameError> {
    let mut buf = vec![0u8; wire.len() + 32];
    let mut dec = StreamDecoder::new(&mut buf, policy, max_payload);
    let pushed = dec.push(wire);
    assert_eq!(pushed, wire.len(), "đệm test đủ chỗ cho toàn bộ wire");
    let mut got = Vec::new();
    dec.drain(|f: Frame<'_>| got.push((f.fin, f.opcode, f.payload.to_vec())))?;
    Ok(got)
}

// ================================================================ SHA-1 / Base64 / Accept

#[test]
fn sha1_vectors_and_streaming_equivalence() {
    // FIPS 180-4 / RFC 3174 vectors.
    assert_eq!(hex(&sha1(b"")), "da39a3ee5e6b4b0d3255bfef95601890afd80709");
    assert_eq!(
        hex(&sha1(b"abc")),
        "a9993e364706816aba3e25717850c26c9cd0d89d"
    );
    assert_eq!(
        hex(&sha1(b"The quick brown fox jumps over the lazy dog")),
        "2fd4e1c67a2d28fced849ee1bb76e7391b93eb12"
    );
    // Streaming phải khớp một-lần ở mọi biên đệm 64 B (55/56/57, 63/64/65, 119/120).
    let data: Vec<u8> = (0..1000u32).map(|i| (i * 37 + 11) as u8).collect();
    for len in [
        0usize, 1, 2, 55, 56, 57, 63, 64, 65, 119, 120, 127, 128, 129, 1000,
    ] {
        let d = &data[..len];
        let one_shot = sha1(d);
        for step in [1usize, 3, 7, 61] {
            let mut h = Sha1::new();
            for chunk in d.chunks(step) {
                h.update(chunk);
            }
            assert_eq!(
                h.finalize(),
                one_shot,
                "streaming lệch: len={len} step={step}"
            );
        }
    }
}

#[test]
fn base64_vectors_and_output_bounds() {
    let cases: [(&[u8], &str); 5] = [
        (b"", ""),
        (b"f", "Zg=="),
        (b"fo", "Zm8="),
        (b"foo", "Zm9v"),
        (b"foobar", "Zm9vYmFy"),
    ];
    for (input, want) in cases {
        let mut out = [0u8; 64];
        let n = base64_encode_into(input, &mut out).expect("đệm đủ");
        assert_eq!(&out[..n], want.as_bytes());
        assert_eq!(n, base64_encoded_len(input.len()));
        if n > 0 {
            assert_eq!(
                base64_encode_into(input, &mut out[..n - 1]),
                Err(HttpError::OutputTooSmall)
            );
        }
    }
    // 20 byte SHA-1 ⇒ 28 ký tự Base64 (Sec-WebSocket-Accept).
    let mut out = [0u8; 28];
    assert_eq!(
        base64_encode_into(&[0u8; 20], &mut out).expect("đệm 28"),
        28
    );
    assert_eq!(
        base64_encode_into(&[0u8; 20], &mut out[..27]),
        Err(HttpError::OutputTooSmall)
    );
}

#[test]
fn accept_key_rfc6455_vector_and_key_validation() {
    let k = accept_key(RFC_KEY).expect("key RFC hợp lệ");
    assert_eq!(k.as_str(), RFC_ACCEPT);
    assert_eq!(k.as_bytes().len(), 28);
    assert_eq!(accept_key("  dGhlIHNhbXBsZSBub25jZQ==\t").unwrap(), k);
    for bad in [
        "",
        "abc",
        "dGhlIHNhbXBsZSBub25jZQ=",
        "dGhlIHNhbXBsZSBub25jZQ===",
        "!!!!!!!!!!!!!!!!!!!!!!==",
        // 22 ký tự hợp lệ + "==" nhưng bit đệm khác 0 (chuẩn base64 không chấp nhận).
        "dGhlIHNhbXBsZSBub25jZR==",
    ] {
        assert_eq!(
            accept_key(bad),
            Err(HttpError::BadKey),
            "key xấu phải bị từ chối: {bad:?}"
        );
    }
}

// ================================================================ HTTP/1.1 Upgrade

fn rfc_example_request() -> Vec<u8> {
    format!(
        "GET /chat?role=agent&id=7 HTTP/1.1\r\nHost: server.example.com\r\nUpgrade: websocket\r\nConnection: keep-alive, Upgrade\r\nSec-WebSocket-Key: {RFC_KEY}\r\nSec-WebSocket-Version: 13\r\n\r\n"
    )
    .into_bytes()
}

#[test]
fn http_upgrade_parse_and_101_response() {
    let raw = rfc_example_request();
    let req = parse_http_request(&raw).expect("header hợp lệ");
    assert_eq!(req.method, "GET");
    assert_eq!(req.target, "/chat?role=agent&id=7");
    assert_eq!(req.path, "/chat");
    assert_eq!(req.query, "role=agent&id=7");
    assert_eq!(req.query_param("role"), Some("agent"));
    assert_eq!(req.query_param("id"), Some("7"));
    assert_eq!(req.query_param("missing"), None);
    assert_eq!(req.ws_key, Some(RFC_KEY));
    assert_eq!(req.ws_version, Some("13"));
    assert!(req.upgrade_websocket);
    assert!(req.connection_upgrade);
    assert_eq!(req.validate_upgrade(), Ok(RFC_KEY));

    let mut out = [0u8; 256];
    let n = write_switching_protocols(RFC_KEY, &mut out).expect("đệm đủ");
    let expected = format!(
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {RFC_ACCEPT}\r\n\r\n"
    );
    assert_eq!(&out[..n], expected.as_bytes());
    assert_eq!(
        write_switching_protocols(RFC_KEY, &mut out[..n - 1]),
        Err(HttpError::OutputTooSmall)
    );
    assert_eq!(
        write_switching_protocols("key-xấu", &mut out),
        Err(HttpError::BadKey)
    );

    // Byte của khung đầu gửi kèm handshake trong cùng gói TCP không làm hỏng parser.
    let mut combined = raw.clone();
    combined.extend_from_slice(&raw_frame(true, 0, 0x2, Some([9, 8, 7, 6]), b"xin-chao"));
    let req2 = parse_http_request(&combined).expect("bỏ qua byte sau \\r\\n\\r\\n");
    assert_eq!(req2.path, "/chat");
    assert_eq!(req2.validate_upgrade(), Ok(RFC_KEY));

    // Tên header không phân biệt hoa/thường; key trùng thì phần tử cuối thắng.
    let lower = format!(
        "GET /ws?role=agent&id=1&role=remote HTTP/1.1\r\nhost: x\r\nupgrade: WebSocket\r\nconnection: Upgrade\r\nsec-websocket-key: AAAAAAAAAAAAAAAAAAAAAA==\r\nsec-websocket-key: {RFC_KEY}\r\nsec-websocket-version: 13\r\n\r\n"
    );
    let req3 = parse_http_request(lower.as_bytes()).expect("header chữ thường");
    assert_eq!(req3.query_param("role"), Some("remote"));
    assert_eq!(req3.ws_key, Some(RFC_KEY));
    assert_eq!(req3.validate_upgrade(), Ok(RFC_KEY));
}

#[test]
fn http_upgrade_rejects_missing_or_bad_fields() {
    let base = "GET /ws HTTP/1.1\r\nHost: x\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n";
    assert!(parse_http_request(base.as_bytes())
        .unwrap()
        .validate_upgrade()
        .is_ok());
    let cases: [(&str, HttpError); 10] = [
        (
            "GET /ws HTTP/1.1\r\nHost: x\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n",
            HttpError::NotWebSocketUpgrade,
        ),
        (
            "GET /ws HTTP/1.1\r\nHost: x\r\nUpgrade: websocket\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n",
            HttpError::NotWebSocketUpgrade,
        ),
        (
            "GET /ws HTTP/1.1\r\nHost: x\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 8\r\n\r\n",
            HttpError::NotWebSocketUpgrade,
        ),
        (
            "GET /ws HTTP/1.1\r\nHost: x\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Version: 13\r\n\r\n",
            HttpError::NotWebSocketUpgrade,
        ),
        (
            "POST /ws HTTP/1.1\r\nHost: x\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n",
            HttpError::NotWebSocketUpgrade,
        ),
        (
            "GET /ws HTTP/1.1\r\nHost: x\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: khong-phai-base64\r\nSec-WebSocket-Version: 13\r\n\r\n",
            HttpError::BadKey,
        ),
        (
            "GET /ws HTTP/1.1\r\nHost: x\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: AAAA\r\nSec-WebSocket-Version: 13\r\n\r\n",
            HttpError::BadKey,
        ),
        (
            "GET /ws HTTP/1.1\r\nHost: x\r\nThisIsNotAHeader\r\n\r\n",
            HttpError::BadRequest,
        ),
        ("GET /ws\r\n\r\n", HttpError::BadRequest),
        ("GET /ws HTTP/1.1", HttpError::NeedMore),
    ];
    for (text, want) in cases {
        let got = match parse_http_request(text.as_bytes()) {
            Ok(req) => req.validate_upgrade().map(|_| ()),
            Err(e) => Err(e),
        };
        assert_eq!(got, Err(want), "ca xấu: {text:?}");
    }
    // Header không phải UTF-8 ⇒ BadRequest.
    let mut bad_utf8 = b"GET /ws HTTP/1.1\r\nX: ".to_vec();
    bad_utf8.extend_from_slice(&[0xff, 0xfe]);
    bad_utf8.extend_from_slice(b"\r\n\r\n");
    assert_eq!(
        parse_http_request(&bad_utf8).err(),
        Some(HttpError::BadRequest)
    );
    // Vượt trần header ⇒ TooLarge; đúng trần chưa có kết thúc vẫn TooLarge.
    let mut big = b"GET /ws HTTP/1.1\r\nX: ".to_vec();
    big.resize(MAX_HTTP_HEADER + 1, b'a');
    assert_eq!(parse_http_request(&big).err(), Some(HttpError::TooLarge));
    let mut at_limit = b"GET /ws HTTP/1.1\r\nX: ".to_vec();
    at_limit.resize(MAX_HTTP_HEADER, b'a');
    assert_eq!(
        parse_http_request(&at_limit).err(),
        Some(HttpError::TooLarge)
    );
}

// ================================================================ Khung

#[test]
fn frame_roundtrip_lengths_and_mask() {
    let data: Vec<u8> = (0..70000u32).map(|i| (i % 251) as u8).collect();
    let mask = Some([0x37, 0xfa, 0x21, 0x3d]);
    for &len in &[0usize, 1, 2, 125, 126, 127, 300, 65535, 65536, 70000] {
        let payload = &data[..len];
        let header = if len <= 125 {
            2
        } else if len <= 0xffff {
            4
        } else {
            10
        };
        // Server → client: KHÔNG mask.
        let mut out = vec![0u8; encoded_frame_len(len, false)];
        let n = encode_frame(Opcode::Binary, payload, None, &mut out).expect("đệm đủ");
        assert_eq!(n, out.len());
        assert_eq!(n - len, header, "header len={len}");
        let got = decode_all(&out, MaskPolicy::Forbid, 70000).expect("khung hợp lệ");
        assert_eq!(got, vec![(true, Opcode::Binary, payload.to_vec())]);

        // Client → server: CÓ mask 4 byte; payload trên dây bị XOR.
        let mut mout = vec![0u8; encoded_frame_len(len, true)];
        let mn = encode_frame(Opcode::Binary, payload, mask, &mut mout).expect("đệm đủ");
        assert_eq!(mn, mout.len());
        assert_eq!(mn - len, header + 4, "header+mask len={len}");
        if len > 0 {
            assert_ne!(
                &mout[header + 4..],
                payload,
                "payload có mask phải khác plaintext"
            );
        }
        let got = decode_all(&mout, MaskPolicy::Require, 70000).expect("khung có mask hợp lệ");
        assert_eq!(got, vec![(true, Opcode::Binary, payload.to_vec())]);
    }
    // Text và độ dài nhỏ.
    let mut out = [0u8; 64];
    let n = encode_frame(Opcode::Text, "xin chào".as_bytes(), None, &mut out).unwrap();
    assert_eq!(
        decode_all(&out[..n], MaskPolicy::Forbid, 1024).unwrap(),
        vec![(true, Opcode::Text, "xin chào".as_bytes().to_vec())]
    );
    // Đệm ra quá nhỏ.
    let mut small = [0u8; 2];
    assert_eq!(
        encode_frame(Opcode::Binary, b"hello", None, &mut small),
        Err(FrameError::OutputTooSmall)
    );
}

#[test]
fn control_frames_roundtrip_and_close_payload() {
    let mut out = [0u8; 256];
    let n = encode_close(Some(CLOSE_NORMAL), "bye", Some([1, 2, 3, 4]), &mut out).unwrap();
    let got = decode_all(&out[..n], MaskPolicy::Require, 1024).unwrap();
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].1, Opcode::Close);
    assert_eq!(got[0].2, vec![0x03, 0xe8, b'b', b'y', b'e']);
    assert_eq!(close_payload_code(&got[0].2), Ok(Some(CLOSE_NORMAL)));

    assert_eq!(close_payload_code(&[]), Ok(None));
    assert_eq!(
        close_payload_code(&[0x03]),
        Err(FrameError::InvalidClosePayload)
    );
    assert_eq!(
        close_payload_code(&[0x03, 0xe8, 0xff]),
        Err(FrameError::InvalidUtf8)
    );
    for bad_code in [999u16, 1004, 1005, 1006, 1015, 2999, 5000] {
        assert_eq!(
            close_payload_code(&bad_code.to_be_bytes()),
            Err(FrameError::InvalidClosePayload),
            "mã close {bad_code} phải bị từ chối"
        );
    }
    for ok_code in [
        1000u16, 1001, 1002, 1003, 1007, 1008, 1009, 1010, 1011, 3000, 4999,
    ] {
        assert_eq!(
            close_payload_code(&ok_code.to_be_bytes()),
            Ok(Some(ok_code)),
            "mã close {ok_code} hợp lệ"
        );
    }

    let n = encode_close(None, "", None, &mut out).unwrap();
    let got = decode_all(&out[..n], MaskPolicy::Forbid, 1024).unwrap();
    assert_eq!(got[0].1, Opcode::Close);
    assert!(got[0].2.is_empty());

    // Trần control 125 B, không được phân mảnh; close không mã phải rỗng.
    assert_eq!(
        encode_close(None, "x", None, &mut out),
        Err(FrameError::InvalidClosePayload)
    );
    assert_eq!(
        encode_close(Some(1005), "", None, &mut out),
        Err(FrameError::InvalidClosePayload)
    );
    assert_eq!(
        encode_frame(Opcode::Ping, &[0u8; 126], None, &mut out),
        Err(FrameError::ControlTooLarge)
    );
    assert_eq!(
        encode_frame_fin(false, Opcode::Ping, b"p", None, &mut out),
        Err(FrameError::ControlFragmented)
    );
    let long_reason = "x".repeat(124);
    assert_eq!(
        encode_close(Some(1000), &long_reason, None, &mut out),
        Err(FrameError::ControlTooLarge)
    );
    let n = encode_close(Some(1000), &"x".repeat(123), None, &mut out).unwrap();
    assert_eq!(
        decode_all(&out[..n], MaskPolicy::Forbid, 1024)
            .unwrap()
            .len(),
        1
    );

    let n = encode_frame(Opcode::Ping, b"pp", Some([9, 9, 9, 9]), &mut out).unwrap();
    let got = decode_all(&out[..n], MaskPolicy::Require, 1024).unwrap();
    assert_eq!(got, vec![(true, Opcode::Ping, b"pp".to_vec())]);
    let n = encode_frame(Opcode::Pong, b"pp", None, &mut out).unwrap();
    let got = decode_all(&out[..n], MaskPolicy::Forbid, 1024).unwrap();
    assert_eq!(got, vec![(true, Opcode::Pong, b"pp".to_vec())]);
}

#[test]
fn decoder_mask_policy_is_enforced() {
    let unmasked = raw_frame(true, 0, 0x2, None, b"abc");
    assert_eq!(
        decode_all(&unmasked, MaskPolicy::Require, 100),
        Err(FrameError::MaskMismatch),
        "frame client thiếu mask phải bị từ chối"
    );
    let masked = raw_frame(true, 0, 0x2, Some([9, 8, 7, 6]), b"abc");
    assert_eq!(
        decode_all(&masked, MaskPolicy::Forbid, 100),
        Err(FrameError::MaskMismatch),
        "frame server có mask phải bị từ chối"
    );
    assert_eq!(
        decode_all(&masked, MaskPolicy::Require, 100).unwrap(),
        vec![(true, Opcode::Binary, b"abc".to_vec())]
    );
    assert_eq!(
        FrameError::MaskMismatch.close_code(),
        Some(CLOSE_PROTOCOL_ERROR)
    );
}

#[test]
fn decoder_multiple_frames_in_one_push_and_byte_split_tcp() {
    let frames = [
        raw_frame(true, 0, 0x2, Some([0xaa, 0xbb, 0xcc, 0xdd]), b"first"),
        raw_frame(true, 0, 0x9, Some([1, 2, 3, 4]), b"ping"),
        raw_frame(true, 0, 0x1, Some([5, 6, 7, 8]), "xin chào".as_bytes()),
    ];
    let mut wire = Vec::new();
    for f in &frames {
        wire.extend_from_slice(f);
    }
    // Nhiều khung trong MỘT lần push.
    let want = vec![
        (true, Opcode::Binary, b"first".to_vec()),
        (true, Opcode::Ping, b"ping".to_vec()),
        (true, Opcode::Text, "xin chào".as_bytes().to_vec()),
    ];
    assert_eq!(decode_all(&wire, MaskPolicy::Require, 1024).unwrap(), want);

    // TCP phân mảnh: từng byte một.
    let mut buf = [0u8; 64];
    let mut dec = StreamDecoder::new(&mut buf, MaskPolicy::Require, 1024);
    let mut got2 = Vec::new();
    for b in &wire {
        assert_eq!(dec.push(core::slice::from_ref(b)), 1);
        dec.drain(|f: Frame<'_>| got2.push((f.fin, f.opcode, f.payload.to_vec())))
            .unwrap();
    }
    assert_eq!(got2, want);
    assert_eq!(dec.buffered(), 0);
}

#[test]
fn decoder_push_respects_buffer_capacity() {
    let f1 = raw_frame(true, 0, 0x2, None, b"12345"); // 7 byte
    let f2 = raw_frame(true, 0, 0x2, None, b"abcdef"); // 8 byte
    let mut wire = Vec::new();
    wire.extend_from_slice(&f1);
    wire.extend_from_slice(&f2);
    let mut buf = [0u8; 10];
    let mut dec = StreamDecoder::new(&mut buf, MaskPolicy::Forbid, 1024);
    assert_eq!(dec.push(&wire), 10, "chỉ nhận phần vừa đệm");
    let mut got = Vec::new();
    dec.drain(|f: Frame<'_>| got.push(f.payload.to_vec()))
        .unwrap();
    assert_eq!(got, vec![b"12345".to_vec()]);
    assert_eq!(dec.buffered(), 3);
    assert_eq!(dec.free(), 7);
    assert_eq!(dec.push(&wire[10..]), 5, "nhận nốt sau khi giải khung 1");
    let mut rest = Vec::new();
    dec.drain(|f: Frame<'_>| rest.push(f.payload.to_vec()))
        .unwrap();
    assert_eq!(rest, vec![b"abcdef".to_vec()]);
    assert_eq!(dec.buffered(), 0);

    // Khung hợp lệ nhưng lớn hơn đệm người gọi ⇒ BufferTooSmall (Close 1009), không treo.
    let mut small = [0u8; 8];
    let mut dec = StreamDecoder::new(&mut small, MaskPolicy::Forbid, 1024);
    let frame = raw_frame(true, 0, 0x2, None, b"0123456789"); // 12 byte
    assert_eq!(dec.push(&frame), 8);
    assert_eq!(dec.drain(|_| {}), Err(FrameError::BufferTooSmall));
    assert_eq!(
        FrameError::BufferTooSmall.close_code(),
        Some(CLOSE_MESSAGE_TOO_BIG)
    );
}

#[test]
fn decoder_rejects_oversize_with_close_1009_and_bad_lengths_with_1002() {
    // Payload 200 > trần 100 ⇒ MessageTooBig ⇒ Close 1009.
    let wire = raw_frame(true, 0, 0x2, Some([1, 2, 3, 4]), &[0x5a; 200]);
    assert_eq!(
        decode_all(&wire, MaskPolicy::Require, 100),
        Err(FrameError::MessageTooBig)
    );
    assert_eq!(CLOSE_MESSAGE_TOO_BIG, 1009);
    assert_eq!(
        FrameError::MessageTooBig.close_code(),
        Some(CLOSE_MESSAGE_TOO_BIG)
    );

    // Header 64-bit (127) khai 65536 byte nhưng trần 1024: từ chối ngay từ header.
    let mut hdr64 = vec![0x82u8, 0x7f];
    hdr64.extend_from_slice(&65536u64.to_be_bytes());
    assert_eq!(
        decode_all(&hdr64, MaskPolicy::Forbid, 1024),
        Err(FrameError::MessageTooBig)
    );

    // Bit MSB của độ dài 64-bit phải là 0 (RFC 6455 §5.2).
    let mut msb = vec![0x82u8, 0x7f];
    msb.extend_from_slice(&0x8000_0000_0000_0000u64.to_be_bytes());
    assert_eq!(
        decode_all(&msb, MaskPolicy::Forbid, 1 << 20),
        Err(FrameError::BadLength)
    );

    // Độ dài phải dùng số byte tối thiểu: 10 mã hoá bằng 16-bit / 64-bit ⇒ BadLength.
    let non_min16 = [0x82u8, 0x7e, 0x00, 0x0a];
    assert_eq!(
        decode_all(&non_min16, MaskPolicy::Forbid, 1024),
        Err(FrameError::BadLength)
    );
    let mut non_min64 = vec![0x82u8, 0x7f];
    non_min64.extend_from_slice(&10u64.to_be_bytes());
    assert_eq!(
        decode_all(&non_min64, MaskPolicy::Forbid, 1024),
        Err(FrameError::BadLength)
    );
    assert_eq!(
        FrameError::BadLength.close_code(),
        Some(CLOSE_PROTOCOL_ERROR)
    );
}

#[test]
fn decoder_rejects_protocol_violations_with_1002() {
    let cases: [(Vec<u8>, MaskPolicy, FrameError); 6] = [
        (
            raw_frame(true, 0x40, 0x2, None, b"x"),
            MaskPolicy::Forbid,
            FrameError::ReservedBits,
        ),
        (
            raw_frame(true, 0, 0x3, None, b"x"),
            MaskPolicy::Forbid,
            FrameError::BadOpcode,
        ),
        (
            raw_frame(true, 0, 0x0b, None, b"x"),
            MaskPolicy::Forbid,
            FrameError::BadOpcode,
        ),
        (
            raw_frame(false, 0, 0x9, None, b"x"),
            MaskPolicy::Forbid,
            FrameError::ControlFragmented,
        ),
        (
            raw_frame(true, 0, 0x9, None, &[0u8; 126]),
            MaskPolicy::Forbid,
            FrameError::ControlTooLarge,
        ),
        (
            raw_frame(true, 0, 0xa, Some([1, 2, 3, 4]), &[0u8; 126]),
            MaskPolicy::Require,
            FrameError::ControlTooLarge,
        ),
    ];
    for (wire, policy, want) in cases {
        assert_eq!(decode_all(&wire, policy, 1000), Err(want), "wire={wire:?}");
        assert_eq!(
            want.close_code(),
            Some(CLOSE_PROTOCOL_ERROR),
            "{want:?} phải đóng 1002"
        );
    }
    // Header chưa đủ byte ⇒ chưa phải lỗi (Ok(false) / drain 0), chờ TCP sau.
    let mut buf = [0u8; 16];
    let mut dec = StreamDecoder::new(&mut buf, MaskPolicy::Require, 1024);
    assert_eq!(dec.push(&[0x81]), 1);
    assert_eq!(dec.drain(|_| {}), Ok(0));
    assert_eq!(dec.buffered(), 1);
}

/// Bảng mã Close của mọi lỗi giao thức (đọc nguyên văn trong test).
#[test]
fn frame_error_close_code_table() {
    assert_eq!(FrameError::OutputTooSmall.close_code(), None);
    for e in [
        FrameError::ReservedBits,
        FrameError::BadOpcode,
        FrameError::BadLength,
        FrameError::MaskMismatch,
        FrameError::ControlTooLarge,
        FrameError::ControlFragmented,
        FrameError::UnexpectedContinuation,
        FrameError::FragmentationInProgress,
        FrameError::InvalidClosePayload,
    ] {
        assert_eq!(e.close_code(), Some(1002), "{e:?}");
    }
    assert_eq!(FrameError::MessageTooBig.close_code(), Some(1009));
    assert_eq!(FrameError::BufferTooSmall.close_code(), Some(1009));
    assert_eq!(
        FrameError::InvalidUtf8.close_code(),
        Some(CLOSE_INVALID_PAYLOAD)
    );
    assert_eq!(CLOSE_INVALID_PAYLOAD, 1007);
}

#[test]
fn message_state_fragmentation_and_utf8_across_frames() {
    // "héllo wörld": byte 0xC3 của 'é' ở khung 1, 0xA9 ở khung 2; 'ö' vắt qua khung 2/3.
    let text = "héllo wörld";
    let bytes = text.as_bytes();
    let mut out = [0u8; 64];
    let mut wire = Vec::new();
    let n = encode_frame_fin(
        false,
        Opcode::Text,
        &bytes[..2],
        Some([1, 2, 3, 4]),
        &mut out,
    )
    .unwrap();
    wire.extend_from_slice(&out[..n]);
    let n = encode_frame(Opcode::Ping, b"p", Some([1, 2, 3, 4]), &mut out).unwrap();
    wire.extend_from_slice(&out[..n]);
    let n = encode_frame_fin(
        false,
        Opcode::Continuation,
        &bytes[2..9],
        Some([5, 6, 7, 8]),
        &mut out,
    )
    .unwrap();
    wire.extend_from_slice(&out[..n]);
    let n = encode_frame_fin(
        true,
        Opcode::Continuation,
        &bytes[9..],
        Some([5, 6, 7, 8]),
        &mut out,
    )
    .unwrap();
    wire.extend_from_slice(&out[..n]);

    let mut buf = vec![0u8; wire.len() + 8];
    let mut dec = StreamDecoder::new(&mut buf, MaskPolicy::Require, 1024);
    assert_eq!(dec.push(&wire), wire.len());
    let mut state = MessageState::new(64);
    let mut assembled = Vec::new();
    let mut completions = Vec::new();
    dec.drain(|f: Frame<'_>| {
        if !f.opcode.is_control() {
            assembled.extend_from_slice(f.payload);
        }
        completions.push(state.on_frame(&f).expect("khung hợp lệ"));
    })
    .unwrap();
    assert_eq!(completions, vec![None, None, None, Some(MessageKind::Text)]);
    assert_eq!(assembled, bytes);
    assert_eq!(state.in_progress(), None);

    // Continuation mở đầu khi chưa có khung dữ liệu ⇒ 1002.
    let mut st = MessageState::new(10);
    let cont = Frame {
        fin: true,
        opcode: Opcode::Continuation,
        payload: b"x",
    };
    assert_eq!(st.on_frame(&cont), Err(FrameError::UnexpectedContinuation));
    // Khung dữ liệu mới khi đang phân mảnh ⇒ 1002.
    let t0 = Frame {
        fin: false,
        opcode: Opcode::Text,
        payload: b"ab",
    };
    assert_eq!(st.on_frame(&t0), Ok(None));
    let t1 = Frame {
        fin: true,
        opcode: Opcode::Text,
        payload: b"cd",
    };
    assert_eq!(st.on_frame(&t1), Err(FrameError::FragmentationInProgress));
    // Tổng thông điệp vượt trần ⇒ 1009 (cả khung đơn lẫn nhiều mảnh).
    let mut st = MessageState::new(4);
    let big = Frame {
        fin: false,
        opcode: Opcode::Binary,
        payload: b"12345",
    };
    assert_eq!(st.on_frame(&big), Err(FrameError::MessageTooBig));
    assert_eq!(st.on_frame(&t0), Ok(None));
    let tail = Frame {
        fin: true,
        opcode: Opcode::Continuation,
        payload: b"cde",
    };
    assert_eq!(st.on_frame(&tail), Err(FrameError::MessageTooBig));
    // Text không phải UTF-8 ⇒ 1007; UTF-8 bị cắt ngang rồi hết khung ⇒ 1007.
    let mut st = MessageState::new(64);
    let bad = Frame {
        fin: true,
        opcode: Opcode::Text,
        payload: &[0xff],
    };
    assert_eq!(st.on_frame(&bad), Err(FrameError::InvalidUtf8));
    let mut st = MessageState::new(64);
    let cut = Frame {
        fin: false,
        opcode: Opcode::Text,
        payload: &[0xc3],
    };
    assert_eq!(st.on_frame(&cut), Ok(None));
    let empty_final = Frame {
        fin: true,
        opcode: Opcode::Continuation,
        payload: b"",
    };
    assert_eq!(st.on_frame(&empty_final), Err(FrameError::InvalidUtf8));
    // Binary không bị kiểm UTF-8; hoàn tất rồi bắt đầu thông điệp mới được.
    let mut st = MessageState::new(64);
    let bin = Frame {
        fin: true,
        opcode: Opcode::Binary,
        payload: &[0xff, 0xfe],
    };
    assert_eq!(st.on_frame(&bin), Ok(Some(MessageKind::Binary)));
    assert_eq!(
        st.on_frame(&empty_final),
        Err(FrameError::UnexpectedContinuation)
    );
}

/// 0 cấp phát: crate `vifast-net` là `#![no_std]` **không** `extern crate alloc`; kiểm tĩnh thêm
/// nguồn codec để chặn hồi quy (không dùng `alloc::`/`String`/`Vec`/`Box` trong code).
#[test]
fn codec_source_khong_dung_alloc_hay_unsafe() {
    let src = include_str!("../src/ws.rs");
    let code: String = src
        .lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n");
    for needle in [
        "extern crate alloc",
        "alloc::",
        "std::",
        "String",
        "Vec<",
        "Box<",
        "unsafe",
    ] {
        assert!(
            !code.contains(needle),
            "codec ws không được dùng `{needle}` (0 alloc/0 unsafe)"
        );
    }
}

/// **`KT-846b`** — `take_buffered` giữ nguyên khung dở qua nhiều lượt đọc TCP (server guest):
/// đọc nửa header ⇒ lấy phần dở ra; nối phần còn lại ⇒ khung hoàn chỉnh; đệm rỗng sau đó.
#[test]
fn take_buffered_giu_khung_do_qua_nhieu_luot_doc() {
    let frame = raw_frame(true, 0, 0x2, Some([9, 8, 7, 6]), b"xin-chao-846b");
    let mut buf = vec![0u8; 64];
    let mut saved = vec![0u8; 64];
    let mut dec = StreamDecoder::new(&mut buf, MaskPolicy::Require, 64);
    let first = frame.len() / 2;
    assert_eq!(dec.push(&frame[..first]), first);
    let mut got: Vec<(bool, Opcode, Vec<u8>)> = Vec::new();
    assert_eq!(
        dec.drain(|f| got.push((f.fin, f.opcode, f.payload.to_vec()))),
        Ok(0)
    );
    assert_eq!(dec.buffered(), first);
    let n = dec.take_buffered(&mut saved);
    assert_eq!(n, first);
    assert_eq!(dec.buffered(), 0);
    assert_eq!(dec.push(&saved[..n]), n);
    assert_eq!(dec.push(&frame[first..]), frame.len() - first);
    assert_eq!(
        dec.drain(|f| got.push((f.fin, f.opcode, f.payload.to_vec()))),
        Ok(1)
    );
    assert_eq!(got, vec![(true, Opcode::Binary, b"xin-chao-846b".to_vec())]);
    assert_eq!(dec.buffered(), 0);
    // Lấy ra với `out` nhỏ hơn phần dở ⇒ chỉ chép phần vừa đủ và xoá đệm (caller lỗi, fail-closed).
    assert_eq!(dec.push(&frame[..first]), first);
    let mut tiny = [0u8; 2];
    assert_eq!(dec.take_buffered(&mut tiny), 2);
    assert_eq!(dec.buffered(), 0);
}
