// SPDX-License-Identifier: MIT OR Apache-2.0
// **`KT-846b`** — host test cho WS server **trong guest** (`GuestDesktop` + `socket.vidl`):
// bắt tay HTTP Upgrade + role gate 403, actor `Remote(id)`/`Agent(id)` riêng từng kết nối,
// định tuyến `Delivery` đúng client (không lẫn Hello/Ack giữa 2 WS client), lease/close/Local
// preempt, giới hạn 3 client, Ping/Pong/Close/khung phân mảnh/lỗi mask.
//
// Vế đỏ-trước: trên mã cũ (commit `364ed7a0`) các API `ws_*` chưa tồn tại ⇒ test không biên
// dịch (compile-red). Không `#[ignore]`, không nới kỳ vọng.

use vifast_gateway_core::{FsError, TokenProfile, TOKEN_DEFAULT_TTL_TICKS, TOKEN_ENTROPY_BYTES};
use vifast_net::ws::{
    encode_frame, encode_frame_fin, encoded_frame_len, MaskPolicy, Opcode, StreamDecoder,
};
use vifast_ui_proto::{
    decode_event, encode_envelope, encode_event, encode_event_into, Action, Actor, ClientId,
    Envelope, Event, RejectReason, SessionOp,
};
use vifast_uigw_guest::{
    DesktopFs, FileItem, GuestDesktop, WsReject, WsState, WS_MAX_CLIENTS, WS_MAX_MESSAGE,
};

/// **KT-881** — fixture tối thiểu cho test WS: trước đây `GuestDesktop::new()` gieo sẵn
/// `hello.txt`/`notes.txt`; fixture đó đã bị gỡ khỏi đường sản phẩm (fail-closed), nên ca cần một
/// `ListItem` dựng `DesktopFs` giả tường minh (không đổi kỳ vọng nào của test).
struct FixtureFiles;

impl DesktopFs for FixtureFiles {
    fn list_root(&mut self) -> Result<Vec<FileItem>, FsError> {
        Ok(vec![FileItem {
            name: String::from("hello.txt"),
            size: 5,
        }])
    }

    fn read_preview(&mut self, _name: &str, _max_bytes: usize) -> Result<Vec<u8>, FsError> {
        Ok(b"hello".to_vec())
    }

    fn delete_root(&mut self, _name: &str) -> Result<(), FsError> {
        Ok(())
    }

    fn read_file(&mut self, _name: &str, buf: &mut [u8]) -> Result<usize, FsError> {
        let data = b"hello";
        if data.len() > buf.len() {
            return Err(FsError::TooLarge);
        }
        buf[..data.len()].copy_from_slice(data);
        Ok(data.len())
    }

    fn write_text(&mut self, _name: &str, _data: &[u8]) -> Result<(), FsError> {
        Ok(())
    }
}

const KEY: &str = "dGhlIHNhbXBsZSBub25jZQ==";
const ACCEPT: &str = "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=";

fn handshake(path: &str) -> Vec<u8> {
    handshake_ext(path, &[])
}

fn handshake_ext(path: &str, headers: &[(&str, &str)]) -> Vec<u8> {
    let mut head = format!(
        "GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nUpgrade: websocket\r\n\
         Connection: keep-alive, Upgrade\r\nSec-WebSocket-Key: {KEY}\r\n\
         Sec-WebSocket-Version: 13\r\n"
    );
    for (k, v) in headers {
        head.push_str(k);
        head.push_str(": ");
        head.push_str(v);
        head.push_str("\r\n");
    }
    head.push_str("\r\n");
    head.into_bytes()
}

fn split_head(buf: &[u8]) -> (&[u8], &[u8]) {
    for i in 0..buf.len().saturating_sub(3) {
        if &buf[i..i + 4] == b"\r\n\r\n" {
            return (&buf[..i + 4], &buf[i + 4..]);
        }
    }
    (buf, &[])
}

fn decode_output(buf: &[u8]) -> (Vec<Event>, Vec<(Opcode, Vec<u8>)>) {
    let mut tmp = buf.to_vec();
    let mut events = Vec::new();
    let mut frames = Vec::new();
    if tmp.is_empty() {
        return (events, frames);
    }
    {
        let mut dec = StreamDecoder::new(&mut tmp, MaskPolicy::Forbid, 8192);
        let n = dec.push(buf);
        assert_eq!(n, buf.len(), "đệm test phải chứa hết output");
        dec.drain(|f| {
            if f.opcode == Opcode::Binary {
                events.push(decode_event(f.payload).expect("Event server phải decode được"));
            } else {
                frames.push((f.opcode, f.payload.to_vec()));
            }
        })
        .expect("frame server phải hợp lệ");
    }
    (events, frames)
}

fn drain_output(d: &mut GuestDesktop, slot: u8) -> Vec<u8> {
    let out = d.ws_out(slot).to_vec();
    d.ws_consume(slot, out.len());
    out
}

fn drain_events(d: &mut GuestDesktop, slot: u8) -> Vec<Event> {
    let out = drain_output(d, slot);
    decode_output(&out).0
}

fn masked(opcode: Opcode, payload: &[u8], fin: bool) -> Vec<u8> {
    let mut out = vec![0u8; encoded_frame_len(payload.len(), true)];
    let n = encode_frame_fin(
        fin,
        opcode,
        payload,
        Some([0x12, 0x34, 0x56, 0x78]),
        &mut out,
    )
    .expect("mã hoá khung client");
    out.truncate(n);
    out
}

fn envelope(action_id: u64, action: Action) -> Vec<u8> {
    encode_envelope(&Envelope {
        action_id,
        expected_version: None,
        action,
    })
}

fn send_env(d: &mut GuestDesktop, slot: u8, action_id: u64, action: Action) -> Vec<Event> {
    let bytes = envelope(action_id, action);
    d.ws_feed(slot, &masked(Opcode::Binary, &bytes, true));
    drain_events(d, slot)
}

fn mint(d: &mut GuestDesktop, profile: TokenProfile, ttl: u64, seed: u8) -> (String, Actor) {
    let mut bytes = [0u8; TOKEN_ENTROPY_BYTES];
    for (i, b) in bytes.iter_mut().enumerate() {
        *b = seed.wrapping_mul(29).wrapping_add(i as u8 + 1);
    }
    let grant = d
        .pair_mint(profile, ttl, |out| {
            *out = bytes;
            true
        })
        .expect("Local mint token");
    (grant.token, grant.actor)
}

/// Mở WS bằng token qua transport (`Bearer` hoặc subprotocol `vifast-ui, vifast-token.…`).
fn open_with(d: &mut GuestDesktop, token: &str, web: bool) -> (u8, ClientId, Actor) {
    let slot = d.ws_alloc().expect("còn slot WS");
    let (req, want_echo) = if web {
        let proto = format!("vifast-ui, vifast-token.{token}");
        (
            handshake_ext("/ws", &[("Sec-WebSocket-Protocol", &proto)]),
            true,
        )
    } else {
        let auth = format!("Bearer {token}");
        (handshake_ext("/ws", &[("Authorization", &auth)]), false)
    };
    d.ws_handshake(slot, &req).expect("bắt tay hợp lệ");
    let out = drain_output(d, slot);
    let (head, frames) = split_head(&out);
    let head = core::str::from_utf8(head).expect("header ASCII");
    assert!(
        head.starts_with("HTTP/1.1 101 Switching Protocols\r\n"),
        "không phải 101: {head:?}"
    );
    assert!(
        head.contains(&format!("Sec-WebSocket-Accept: {ACCEPT}\r\n")),
        "thiếu Accept RFC 6455: {head:?}"
    );
    assert_eq!(
        head.contains("Sec-WebSocket-Protocol: vifast-ui\r\n"),
        want_echo,
        "echo subprotocol sai: {head:?}"
    );
    let (events, _) = decode_output(frames);
    let hello = events
        .iter()
        .find_map(|e| match e {
            Event::Hello { client, actor } => Some((*client, *actor)),
            _ => None,
        })
        .expect("phải có Hello sau 101");
    d.ws_feed(slot, &[]);
    (slot, hello.0, hello.1)
}

fn attach(d: &mut GuestDesktop, slot: u8, action_id: u64) -> Vec<Event> {
    let evs = send_env(
        d,
        slot,
        action_id,
        Action::Session(SessionOp::Attach { last_seq: None }),
    );
    assert!(
        evs.iter().any(|e| matches!(e, Event::Snapshot { .. })),
        "Attach phải trả Snapshot: {evs:?}"
    );
    assert!(
        evs.iter()
            .any(|e| matches!(e, Event::Ack { action_id: a, .. } if *a == action_id)),
        "Attach phải Ack {action_id}: {evs:?}"
    );
    evs
}

fn has_rejected(evs: &[Event], want: RejectReason) -> bool {
    evs.iter().any(|e| match e {
        Event::Rejected { reason, .. } => *reason == want,
        _ => false,
    })
}

// ------------------------------------------------------------------------------------------
// 1. Bắt tay: role gate 403 (không Accept/Hello), role hợp lệ 101 + Accept RFC + Hello actor.
// ------------------------------------------------------------------------------------------
#[test]
fn kt846b_handshake_role_gate_va_accept() {
    let mut d = GuestDesktop::new();
    let bad = [
        ("/ws?role=local", WsReject::BadQuery),
        ("/ws?role=local&id=1", WsReject::BadQuery),
        ("/ws?role=admin&id=3", WsReject::BadQuery),
        ("/ws", WsReject::BadAuth),
        ("/ws?role=remote", WsReject::BadQuery),
        ("/ws?role=agent&id=abc", WsReject::BadQuery),
        ("/ws?role=agent&id=0", WsReject::BadQuery),
        ("/ws?role=remote&id=1&role=local", WsReject::BadQuery),
        ("/ws?role=remote&id=1&extra=2", WsReject::BadQuery),
        ("/ws?", WsReject::BadQuery),
        ("/other?role=remote&id=1", WsReject::BadPath),
    ];
    for (path, want) in bad {
        let slot = d.ws_alloc().expect("slot trống");
        let req = handshake(path);
        let err = d
            .ws_handshake(slot, &req)
            .expect_err("đường cấm phải bị từ chối");
        assert_eq!(err, want, "{path}");
        assert_eq!(d.ws_state(slot), WsState::Closing, "{path}");
        assert!(d.ws_should_close(slot), "{path} phải đóng sau 403");
        assert_eq!(d.ws_actor(slot), None, "{path}: không được gán actor");
        let out = drain_output(&mut d, slot);
        let (head, frames) = split_head(&out);
        let head = core::str::from_utf8(head).expect("403 ASCII");
        assert!(
            head.starts_with("HTTP/1.1 403 Forbidden\r\n"),
            "{path}: phải 403, nhận {head:?}"
        );
        assert!(
            !head.contains("Sec-WebSocket-Accept"),
            "{path}: không được nâng cấp"
        );
        assert!(frames.is_empty(), "{path}: không được gửi frame WS");
        d.ws_close(slot);
        assert_eq!(d.ws_state(slot), WsState::Free);
    }

    // Giá trị hợp lệ (token): 101 + Accept + Hello đúng actor từ token/id riêng.
    let (agent_tok, _) = mint(&mut d, TokenProfile::Agent, TOKEN_DEFAULT_TTL_TICKS, 1);
    let (remote_tok, _) = mint(
        &mut d,
        TokenProfile::RemoteReadOnly,
        TOKEN_DEFAULT_TTL_TICKS,
        2,
    );
    let (slot_a, ca, aa) = open_with(&mut d, &remote_tok, true);
    assert_eq!(aa, Actor::Remote(3));
    assert_eq!(d.ws_actor(slot_a), Some(Actor::Remote(3)));
    let (slot_b, cb, ab) = open_with(&mut d, &agent_tok, false);
    assert_eq!(ab, Actor::Agent(2));
    assert_ne!(ca, cb, "mỗi kết nối phải có ClientId riêng");
    assert_eq!(d.ws_client_id(slot_a), Some(ca));
    assert_eq!(d.ws_client_id(slot_b), Some(cb));

    // Hello chỉ tới đúng kết nối (A không nhận Hello của B).
    assert!(
        drain_output(&mut d, slot_a).is_empty(),
        "A không được nhận Hello của B"
    );
    assert!(
        drain_output(&mut d, slot_b).is_empty(),
        "B không được nhận thêm sự kiện sau Hello"
    );
    d.ws_close(slot_a);
    d.ws_close(slot_b);
}

// ------------------------------------------------------------------------------------------
// 2. Đa client: Remote(1)/Agent(2), routing Delivery đúng client, lease, close, Local preempt.
// ------------------------------------------------------------------------------------------
#[test]
fn kt846b_hai_client_routing_lease_close_local() {
    let mut d = GuestDesktop::new_with_files(Box::new(FixtureFiles));
    let (agent_tok, _) = mint(&mut d, TokenProfile::Agent, TOKEN_DEFAULT_TTL_TICKS, 11);
    let (remote_tok, _) = mint(
        &mut d,
        TokenProfile::RemoteReadOnly,
        TOKEN_DEFAULT_TTL_TICKS,
        12,
    );
    let (slot_a, ca, _) = open_with(&mut d, &remote_tok, true);
    let (slot_b, cb, _) = open_with(&mut d, &agent_tok, false);
    let _ = ca;
    drain_output(&mut d, slot_a);
    drain_output(&mut d, slot_b);

    // Attach cả hai: Snapshot/Ack chỉ về đúng client; B không nhận Ack của A.
    attach(&mut d, slot_a, 100);
    attach(&mut d, slot_b, 200);

    // Remote đọc-only: RequestWrite ⇒ Forbidden; Invoke ghi (chưa lease) ⇒ NoWriteLease.
    let evs = send_env(
        &mut d,
        slot_a,
        101,
        Action::Session(SessionOp::RequestWrite),
    );
    assert!(
        has_rejected(&evs, RejectReason::Forbidden),
        "Remote(3) RequestWrite phải Forbidden: {evs:?}"
    );
    let file = d.find_file_index(0).expect("fixture phải có ListItem");
    let evs = send_env(
        &mut d,
        slot_a,
        102,
        Action::Invoke {
            node: file,
            name: String::from("open"),
            arg: vifast_ui_proto::Value::None,
        },
    );
    assert!(
        has_rejected(&evs, RejectReason::NoWriteLease),
        "Remote(3) ghi khi không lease phải NoWriteLease: {evs:?}"
    );
    assert!(
        drain_output(&mut d, slot_b).is_empty(),
        "B không được nhận Rejected riêng của A"
    );

    // Agent(2) RequestWrite ⇒ Ack + Lease(Agent(2)) broadcast tới cả A và B.
    let evs_b = send_env(
        &mut d,
        slot_b,
        201,
        Action::Session(SessionOp::RequestWrite),
    );
    assert!(
        evs_b.iter().any(|e| matches!(
            e,
            Event::Lease { holder: Some((c, Actor::Agent(2))), .. } if *c == cb
        )),
        "B phải nhận Lease Agent(2): {evs_b:?}"
    );
    assert!(
        evs_b
            .iter()
            .any(|e| matches!(e, Event::Ack { action_id: 201, .. })),
        "B phải nhận Ack 201"
    );
    let evs_a = drain_events(&mut d, slot_a);
    assert!(
        evs_a.iter().any(|e| matches!(
            e,
            Event::Lease { holder: Some((c, Actor::Agent(2))), .. } if *c == cb
        )),
        "A phải thấy Lease Agent(2) của B: {evs_a:?}"
    );
    assert!(
        !evs_a
            .iter()
            .any(|e| matches!(e, Event::Ack { action_id: 201, .. })),
        "A không được nhận Ack riêng của B"
    );

    // Agent ghi: B nhận Ack + Upsert; A nhận Upsert broadcast, không nhận Ack của B.
    let evs_b = send_env(
        &mut d,
        slot_b,
        202,
        Action::Invoke {
            node: file,
            name: String::from("open"),
            arg: vifast_ui_proto::Value::None,
        },
    );
    assert!(
        evs_b.iter().any(|e| matches!(e, Event::Upsert { .. })),
        "B phải nhận Upsert sau open: {evs_b:?}"
    );
    assert!(evs_b
        .iter()
        .any(|e| matches!(e, Event::Ack { action_id: 202, .. })));
    let evs_a = drain_events(&mut d, slot_a);
    assert!(
        evs_a.iter().any(|e| matches!(e, Event::Upsert { .. })),
        "A phải nhận Upsert broadcast: {evs_a:?}"
    );
    assert!(
        !evs_a
            .iter()
            .any(|e| matches!(e, Event::Ack { action_id: 202, .. })),
        "A không được nhận Ack của B"
    );

    // Đóng socket owner (B) ⇒ Lease None tới A ngay (guest authority), không cần watchdog.
    d.ws_close(slot_b);
    assert_eq!(d.lease_kind(), "none", "đóng owner phải nhả lease ngay");
    let evs_a = drain_events(&mut d, slot_a);
    assert!(
        evs_a
            .iter()
            .any(|e| matches!(e, Event::Lease { holder: None, .. })),
        "A phải nhận Lease None khi owner đóng: {evs_a:?}"
    );

    // Token Agent cũ mở kết nối mới (ClientId mới, cùng actor) giữ lease lại; Local native cướp lease.
    let (slot_b2, cb2, ab2) = open_with(&mut d, &agent_tok, false);
    assert_eq!(ab2, Actor::Agent(2));
    assert_ne!(cb2, cb, "kết nối mới phải có ClientId mới");
    attach(&mut d, slot_b2, 300);
    drain_output(&mut d, slot_a);
    let evs_b2 = send_env(
        &mut d,
        slot_b2,
        301,
        Action::Session(SessionOp::RequestWrite),
    );
    assert!(evs_b2.iter().any(|e| matches!(
        e,
        Event::Lease { holder: Some((c, Actor::Agent(2))), .. } if *c == cb2
    )));
    let _ = drain_events(&mut d, slot_a);

    d.ensure_local_lease();
    assert_eq!(d.lease_kind(), "local");
    let evs_a = drain_events(&mut d, slot_a);
    assert!(
        evs_a.iter().any(|e| matches!(
            e,
            Event::Lease {
                holder: Some((_, Actor::Local)),
                ..
            }
        )),
        "A phải thấy Local preempt: {evs_a:?}"
    );
    let evs_b2 = drain_events(&mut d, slot_b2);
    assert!(
        evs_b2.iter().any(|e| matches!(
            e,
            Event::Lease {
                holder: Some((_, Actor::Local)),
                ..
            }
        )),
        "B2 phải thấy Local preempt: {evs_b2:?}"
    );
    let evs_b2 = send_env(
        &mut d,
        slot_b2,
        302,
        Action::Session(SessionOp::RequestWrite),
    );
    assert!(
        has_rejected(&evs_b2, RejectReason::NoWriteLease),
        "Agent không cướp được lease của Local: {evs_b2:?}"
    );

    d.ws_close(slot_a);
    d.ws_close(slot_b2);
}

// ------------------------------------------------------------------------------------------
// 3. Giới hạn 3 WS client (1 listener + ≤3 conn = MAX_SESSIONS=4 phía netsrv); slot thứ 4
//    không được cấp; đóng một slot ⇒ slot được tái dùng.
// ------------------------------------------------------------------------------------------
#[test]
fn kt846b_toi_da_3_client_va_tai_dung_slot() {
    let mut d = GuestDesktop::new();
    let (agent_tok, _) = mint(&mut d, TokenProfile::Agent, TOKEN_DEFAULT_TTL_TICKS, 21);
    let (remote_tok, _) = mint(
        &mut d,
        TokenProfile::RemoteReadOnly,
        TOKEN_DEFAULT_TTL_TICKS,
        22,
    );
    let mut slots = Vec::new();
    for (tok, web) in [
        (&remote_tok, true),
        (&agent_tok, false),
        (&remote_tok, true),
    ] {
        let (slot, _, _) = open_with(&mut d, tok, web);
        slots.push(slot);
    }
    assert_eq!(slots.len(), WS_MAX_CLIENTS);
    assert_eq!(d.ws_alloc(), None, "client thứ 4 không được cấp slot");
    d.ws_close(slots[1]);
    let slot = d.ws_alloc().expect("đóng 1 slot ⇒ cấp lại được");
    assert_eq!(slot, 1);
    d.ws_close(slots[0]);
    d.ws_close(slots[2]);
    d.ws_close(slot);
}

// ------------------------------------------------------------------------------------------
// 4. Khung: Ping→Pong, Text phân mảnh, Close, mask thiếu ⇒ Close 1002, payload quá trần ⇒ 1009.
// ------------------------------------------------------------------------------------------
#[test]
fn kt846b_khung_ping_pong_phan_manh_close_loi() {
    let mut d = GuestDesktop::new();
    let (agent_tok, _) = mint(&mut d, TokenProfile::Agent, TOKEN_DEFAULT_TTL_TICKS, 31);
    let (remote_tok, _) = mint(
        &mut d,
        TokenProfile::RemoteReadOnly,
        TOKEN_DEFAULT_TTL_TICKS,
        32,
    );
    let (slot, _, _) = open_with(&mut d, &agent_tok, false);
    drain_output(&mut d, slot);

    // Ping ⇒ Pong cùng payload (server không mask).
    d.ws_feed(slot, &masked(Opcode::Ping, b"hi", true));
    let out = drain_output(&mut d, slot);
    let (events, frames) = decode_output(&out);
    assert!(events.is_empty());
    assert!(
        frames
            .iter()
            .any(|(op, p)| *op == Opcode::Pong && p.as_slice() == b"hi"),
        "Ping phải được trả Pong cùng payload: {frames:?}"
    );

    // Text phân mảnh: Text fin=0 (nửa đầu Envelope Heartbeat) + Continuation fin=1 (nửa sau).
    let hb = envelope(77, Action::Session(SessionOp::Heartbeat));
    let cut = hb.len() / 2;
    d.ws_feed(slot, &masked(Opcode::Text, &hb[..cut], false));
    d.ws_feed(slot, &masked(Opcode::Continuation, &hb[cut..], true));
    let evs = drain_events(&mut d, slot);
    assert!(
        evs.iter()
            .any(|e| matches!(e, Event::Ack { action_id: 77, .. })),
        "thông điệp Text phân mảnh phải decode Envelope + Ack: {evs:?}"
    );

    // Close 1000 ⇒ trả Close 1000, should_close.
    let close_payload = 1000u16.to_be_bytes();
    d.ws_feed(slot, &masked(Opcode::Close, &close_payload, true));
    let out = drain_output(&mut d, slot);
    let (_, frames) = decode_output(&out);
    let close = frames
        .iter()
        .find(|(op, _)| *op == Opcode::Close)
        .expect("phải trả Close");
    assert_eq!(close_code(&close.1), Some(1000));
    assert!(d.ws_should_close(slot));
    d.ws_close(slot);

    // Mask thiếu (client frame không mask) ⇒ Close 1002.
    let (slot, _, _) = open_with(&mut d, &remote_tok, true);
    drain_output(&mut d, slot);
    let mut unmasked = vec![0u8; encoded_frame_len(hb.len(), false)];
    let n = encode_frame(Opcode::Binary, &hb, None, &mut unmasked).expect("khung không mask");
    unmasked.truncate(n);
    d.ws_feed(slot, &unmasked);
    let out = drain_output(&mut d, slot);
    let (_, frames) = decode_output(&out);
    let close = frames
        .iter()
        .find(|(op, _)| *op == Opcode::Close)
        .expect("mask thiếu phải trả Close");
    assert_eq!(close_code(&close.1), Some(1002));
    assert!(d.ws_should_close(slot));
    d.ws_close(slot);

    // Khai báo payload > WS_MAX_MESSAGE ⇒ Close 1009 (chỉ cần header 16-bit length).
    let (slot, _, _) = open_with(&mut d, &remote_tok, true);
    drain_output(&mut d, slot);
    let over = (WS_MAX_MESSAGE as u16) + 1;
    let hdr = [
        0x82u8,
        0x80 | 126,
        (over >> 8) as u8,
        over as u8,
        1,
        2,
        3,
        4,
    ];
    d.ws_feed(slot, &hdr);
    let out = drain_output(&mut d, slot);
    let (_, frames) = decode_output(&out);
    let close = frames
        .iter()
        .find(|(op, _)| *op == Opcode::Close)
        .expect("payload quá trần phải trả Close");
    assert_eq!(close_code(&close.1), Some(1009));
    d.ws_close(slot);
}

fn close_code(payload: &[u8]) -> Option<u16> {
    if payload.len() >= 2 {
        Some(u16::from_be_bytes([payload[0], payload[1]]))
    } else {
        None
    }
}

// ------------------------------------------------------------------------------------------
// 5. `encode_event_into` khớp byte-for-byte `encode_event` (đường tái dùng bộ đệm, 0 alloc).
// ------------------------------------------------------------------------------------------
#[test]
fn kt846b_encode_event_into_khop_encode_event() {
    let d = GuestDesktop::new();
    let nodes = d.nodes();
    let root = nodes
        .iter()
        .find(|n| n.parent.is_none())
        .map(|n| n.id)
        .unwrap_or(1);
    let events = [
        Event::Hello {
            client: 3,
            actor: Actor::Remote(1),
        },
        Event::Snapshot {
            seq: 5,
            root,
            nodes: nodes.clone(),
        },
        Event::Lease {
            seq: 6,
            holder: Some((4, Actor::Agent(2))),
        },
        Event::Lease {
            seq: 7,
            holder: None,
        },
        Event::Remove { seq: 8, id: 9 },
    ];
    let mut buf = Vec::new();
    for ev in events {
        let want = encode_event(&ev);
        buf.clear();
        encode_event_into(&ev, &mut buf);
        assert_eq!(
            buf, want,
            "encode_event_into phải khớp encode_event: {ev:?}"
        );
    }
}
