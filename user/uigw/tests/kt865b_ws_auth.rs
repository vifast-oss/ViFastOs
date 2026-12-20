// SPDX-License-Identifier: MIT OR Apache-2.0
// **`KT-865b`** — host test tầng guest cho **transport auth WS chặt**: token chỉ qua
// `Authorization: Bearer vf1_…` (Agent/CLI) hoặc `Sec-WebSocket-Protocol: vifast-ui,
// vifast-token.vf1_…` (Web, server echo `vifast-ui`); query **mọi** dạng bị từ chối
// (kể cả `?role=`/`?id=`/`?token=` cũ); header trùng/xung đột/lạ bị từ chối trước 101;
// token giả/hết hạn/thu hồi ⇒ 403; `Agent(1)` không được cấp cho token; Web không gửi query.
//
// Đỏ-trước: trên base `6b471238` legacy `/ws?role=remote&id=1` **vẫn được 101**, subprotocol
// chưa được nhận/echo, header trùng `Sec-WebSocket-Key`/`Sec-WebSocket-Protocol` bị bỏ qua ⇒
// các test dưới đây đỏ; sau khi sửa mã mới xanh. Không `#[ignore]`, không nới kỳ vọng.

use vifast_gateway_core::{
    AuditOutcome, TokenProfile, TOKEN_DEFAULT_TTL_TICKS, TOKEN_ENTROPY_BYTES, TOKEN_SHORT_TTL_TICKS,
};
use vifast_net::ws::{encode_frame_fin, encoded_frame_len, MaskPolicy, Opcode, StreamDecoder};
use vifast_ui_proto::{
    decode_event, encode_envelope, Action, Actor, Envelope, Event, RejectReason, SessionOp,
};
use vifast_uigw_guest::{GuestDesktop, WsState};

const KEY: &str = "dGhlIHNhbXBsZSBub25jZQ==";
const ACCEPT: &str = "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=";
const UI_PROTO: &str = "vifast-ui";

fn base_head(path: &str) -> String {
    format!(
        "GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nUpgrade: websocket\r\n\
         Connection: keep-alive, Upgrade\r\nSec-WebSocket-Key: {KEY}\r\n\
         Sec-WebSocket-Version: 13\r\n"
    )
}

fn request(path: &str, headers: &[(&str, &str)]) -> Vec<u8> {
    let mut head = base_head(path);
    for (k, v) in headers {
        head.push_str(k);
        head.push_str(": ");
        head.push_str(v);
        head.push_str("\r\n");
    }
    head.push_str("\r\n");
    head.into_bytes()
}

fn bearer(token: &str) -> String {
    format!("Bearer {token}")
}

fn subprotocol(token: &str) -> String {
    format!("{UI_PROTO}, vifast-token.{token}")
}

fn split_head(buf: &[u8]) -> (&[u8], &[u8]) {
    for i in 0..buf.len().saturating_sub(3) {
        if &buf[i..i + 4] == b"\r\n\r\n" {
            return (&buf[..i + 4], &buf[i + 4..]);
        }
    }
    (buf, &[])
}

fn decode_output(buf: &[u8]) -> Vec<Event> {
    let mut tmp = buf.to_vec();
    let mut events = Vec::new();
    if tmp.is_empty() {
        return events;
    }
    let mut dec = StreamDecoder::new(&mut tmp, MaskPolicy::Forbid, 8192);
    let n = dec.push(buf);
    assert_eq!(n, buf.len(), "đệm test phải chứa hết output");
    dec.drain(|f| {
        if f.opcode == Opcode::Binary {
            events.push(decode_event(f.payload).expect("Event server phải decode được"));
        }
    })
    .expect("frame server phải hợp lệ");
    events
}

fn masked(payload: &[u8]) -> Vec<u8> {
    let mut out = vec![0u8; encoded_frame_len(payload.len(), true)];
    let n = encode_frame_fin(
        true,
        Opcode::Binary,
        payload,
        Some([0x12, 0x34, 0x56, 0x78]),
        &mut out,
    )
    .expect("mã hoá khung client");
    out.truncate(n);
    out
}

fn send_action(d: &mut GuestDesktop, slot: u8, action_id: u64, action: Action) -> Vec<Event> {
    let bytes = encode_envelope(&Envelope {
        action_id,
        expected_version: None,
        action,
    });
    d.ws_feed(slot, &masked(&bytes));
    let out = d.ws_out(slot).to_vec();
    d.ws_consume(slot, out.len());
    decode_output(&out)
}

fn entropy(seed: u8) -> [u8; TOKEN_ENTROPY_BYTES] {
    let mut out = [0u8; TOKEN_ENTROPY_BYTES];
    for (i, slot) in out.iter_mut().enumerate() {
        *slot = seed.wrapping_mul(29).wrapping_add(i as u8 + 1);
    }
    out
}

fn mint(d: &mut GuestDesktop, profile: TokenProfile, ttl: u64, seed: u8) -> (u64, Actor, String) {
    let bytes = entropy(seed);
    let grant = d
        .pair_mint(profile, ttl, |out| {
            *out = bytes;
            true
        })
        .expect("Local mint token");
    (grant.token_id, grant.actor, grant.token)
}

/// Mở WS theo transport đã cho; kiểm 101 + Accept + Hello (trả `(slot, output head, events)`).
fn open_ok(
    d: &mut GuestDesktop,
    path: &str,
    headers: &[(&str, &str)],
    want_echo_protocol: bool,
) -> (u8, String, Vec<Event>) {
    let slot = d.ws_alloc().expect("còn slot WS");
    let req = request(path, headers);
    d.ws_handshake(slot, &req)
        .expect("transport hợp lệ phải 101");
    let out = d.ws_out(slot).to_vec();
    d.ws_consume(slot, out.len());
    let (head, rest) = split_head(&out);
    let head = String::from_utf8_lossy(head).into_owned();
    assert!(
        head.starts_with("HTTP/1.1 101 Switching Protocols\r\n"),
        "phải 101, nhận {head:?}"
    );
    assert!(
        head.contains(&format!("Sec-WebSocket-Accept: {ACCEPT}\r\n")),
        "thiếu Accept RFC 6455: {head:?}"
    );
    if want_echo_protocol {
        assert!(
            head.contains("Sec-WebSocket-Protocol: vifast-ui\r\n"),
            "phải echo `Sec-WebSocket-Protocol: vifast-ui`: {head:?}"
        );
    } else {
        assert!(
            !head.to_ascii_lowercase().contains("sec-websocket-protocol"),
            "không được echo subprotocol khi client không xin: {head:?}"
        );
    }
    let events = decode_output(rest);
    assert!(
        events.iter().any(|e| matches!(e, Event::Hello { .. })),
        "phải có Hello sau 101: {events:?}"
    );
    (slot, head, events)
}

/// Mọi đường sai phải 403 **trước 101**: không Accept, không frame, không client, state Closing.
fn reject(d: &mut GuestDesktop, path: &str, headers: &[(&str, &str)], what: &str) {
    let before_tokens = d.token_count();
    let before_clients = d.gw.is_connected(d.ws_client_id(0).unwrap_or(0));
    let slot = d.ws_alloc().expect("còn slot WS");
    let req = request(path, headers);
    let got = d.ws_handshake(slot, &req);
    assert!(got.is_err(), "{what}: phải bị từ chối, nhận Ok");
    assert_eq!(d.ws_state(slot), WsState::Closing, "{what}: phải Closing");
    assert!(d.ws_should_close(slot), "{what}: phải đóng sau 403");
    assert!(
        d.ws_actor(slot).is_none(),
        "{what}: không được gán actor/không tạo client"
    );
    let out = d.ws_out(slot).to_vec();
    assert!(
        out.starts_with(b"HTTP/1.1 403 Forbidden"),
        "{what}: phải 403, nhận {:?}",
        String::from_utf8_lossy(&out[..out.len().min(40)])
    );
    let head = String::from_utf8_lossy(&out).into_owned();
    assert!(
        !head.contains("Sec-WebSocket-Accept"),
        "{what}: không được 101/Accept"
    );
    assert!(
        !head.to_ascii_lowercase().contains("sec-websocket-protocol"),
        "{what}: không được echo subprotocol khi từ chối"
    );
    assert_eq!(d.token_count(), before_tokens, "{what}: không đổi registry");
    let _ = before_clients;
    d.ws_consume(slot, out.len());
    d.ws_close(slot);
    assert_eq!(
        d.ws_state(slot),
        WsState::Free,
        "{what}: slot phải được nhả"
    );
}

#[test]
fn ws01_bearer_va_subprotocol_101_echo_actor_tu_token() {
    let mut d = GuestDesktop::new();
    let (_id, actor, token) = mint(&mut d, TokenProfile::Agent, TOKEN_DEFAULT_TTL_TICKS, 1);
    assert_eq!(
        actor,
        Actor::Agent(2),
        "Agent(1) reserve; token đầu ⇒ Agent(2)"
    );

    // Agent/CLI: Authorization: Bearer, không xin subprotocol ⇒ 101 không echo protocol.
    let (slot, head, events) = open_ok(&mut d, "/ws", &[("Authorization", &bearer(&token))], false);
    assert_eq!(d.ws_state(slot), WsState::Open);
    assert_eq!(d.ws_actor(slot), Some(Actor::Agent(2)));
    assert!(!head.contains(&token), "response 101 không được chứa token");
    assert!(
        events.iter().any(|e| matches!(
            e,
            Event::Hello {
                actor: Actor::Agent(2),
                ..
            }
        )),
        "Hello actor phải lấy từ token: {events:?}"
    );
    d.ws_close(slot);

    // Web: Sec-WebSocket-Protocol `vifast-ui, vifast-token.vf1_…` ⇒ 101 + echo `vifast-ui`.
    let (_rid, ractor, rtoken) = mint(
        &mut d,
        TokenProfile::RemoteReadOnly,
        TOKEN_DEFAULT_TTL_TICKS,
        2,
    );
    assert_eq!(ractor, Actor::Remote(3));
    let proto = subprotocol(&rtoken);
    let (slot2, head2, events2) =
        open_ok(&mut d, "/ws", &[("Sec-WebSocket-Protocol", &proto)], true);
    assert_eq!(d.ws_actor(slot2), Some(Actor::Remote(3)));
    assert!(
        !head2.contains(&rtoken),
        "101 không được trả token trong subprotocol/header"
    );
    assert!(
        events2.iter().any(|e| matches!(
            e,
            Event::Hello {
                actor: Actor::Remote(3),
                ..
            }
        )),
        "Hello Web actor từ token: {events2:?}"
    );
    // Scope Remote-ro từ token: Attach rồi RequestWrite ⇒ Forbidden.
    let _ = send_action(
        &mut d,
        slot2,
        1,
        Action::Session(SessionOp::Attach { last_seq: None }),
    );
    let r = send_action(&mut d, slot2, 2, Action::Session(SessionOp::RequestWrite));
    assert!(
        r.iter().any(|e| matches!(
            e,
            Event::Rejected {
                reason: RejectReason::Forbidden,
                ..
            }
        )),
        "Remote-ro token phải bị Forbidden RequestWrite: {r:?}"
    );
    d.ws_close(slot2);

    // Token dùng lại được cho kết nối mới (không bị tiêu thụ bởi 1 kết nối).
    let slot3 = d.ws_alloc().expect("slot");
    let req3 = request("/ws", &[("Sec-WebSocket-Protocol", &proto)]);
    d.ws_handshake(slot3, &req3)
        .expect("token hợp lệ mở lại được");
    assert_eq!(d.ws_actor(slot3), Some(Actor::Remote(3)));
    d.ws_close(slot3);
}

#[test]
fn ws02_query_moi_dang_va_legacy_role_bi_tu_choi() {
    let mut d = GuestDesktop::new();
    let (_id, _actor, token) = mint(&mut d, TokenProfile::Agent, TOKEN_DEFAULT_TTL_TICKS, 3);
    let fake = format!("vf1_{}", "0".repeat(64));
    let bearer_token = bearer(&token);
    let proto = subprotocol(&token);

    // Legacy `?role=`/`?id=` không còn đường nào (kể cả không token, token Bearer/Web).
    type Case<'a> = (&'a str, &'a [(&'a str, &'a str)], &'a str);
    let cases: &[Case] = &[
        ("/ws?role=remote&id=1", &[], "legacy role không token"),
        ("/ws?role=agent&id=2", &[], "legacy agent không token"),
        ("/ws?role=local", &[], "legacy role local"),
        ("/ws?role=local&id=1", &[], "legacy role local+id"),
        (
            "/ws?role=remote&id=1",
            &[("Authorization", &bearer_token)],
            "Bearer + ?role=",
        ),
        (
            "/ws?role=agent&id=7",
            &[("Authorization", &bearer_token)],
            "Bearer + ?role=agent",
        ),
        (
            "/ws?role=local",
            &[("Authorization", &bearer_token)],
            "Bearer + ?role=local",
        ),
        (
            "/ws?id=1",
            &[("Authorization", &bearer_token)],
            "Bearer + ?id=",
        ),
        (
            "/ws?token=vf1_x",
            &[("Authorization", &bearer_token)],
            "Bearer + ?token=",
        ),
        ("/ws?token=abc", &[], "token query không header"),
        (
            "/ws?x=1",
            &[("Authorization", &bearer_token)],
            "Bearer + query lạ",
        ),
        (
            "/ws?",
            &[("Authorization", &bearer_token)],
            "Bearer + '?' rỗng",
        ),
        (
            "/ws?role=remote&id=1",
            &[("Sec-WebSocket-Protocol", &proto)],
            "Web + ?role=",
        ),
        (
            "/ws?token=vf1_x",
            &[("Sec-WebSocket-Protocol", &proto)],
            "Web + ?token=",
        ),
        (
            "/ws?",
            &[("Sec-WebSocket-Protocol", &proto)],
            "Web + '?' rỗng",
        ),
        (
            "/other?role=remote&id=1",
            &[("Authorization", &bearer_token)],
            "path lạ + query",
        ),
        ("/other", &[("Authorization", &bearer_token)], "path lạ"),
        ("/ws/", &[("Authorization", &bearer_token)], "path /ws/"),
    ];
    for (path, headers, what) in cases {
        reject(&mut d, path, headers, what);
    }
    // Token giả trên legacy query vẫn bị từ chối (không fallback).
    reject(
        &mut d,
        "/ws?role=agent&id=7",
        &[("Authorization", &bearer(&fake))],
        "token giả + legacy query",
    );
    reject(
        &mut d,
        "/ws?role=agent&id=7",
        &[("Sec-WebSocket-Protocol", &subprotocol(&fake))],
        "Web token giả + legacy query",
    );
    // Kết nối hợp lệ vẫn mở được sau các ca âm (slot không kẹt/không tiêu hao token).
    let (slot, _, _) = open_ok(&mut d, "/ws", &[("Authorization", &bearer_token)], false);
    d.ws_close(slot);
}

#[test]
fn ws03_header_trung_xung_dot_la_bi_tu_choi_truoc_101() {
    let mut d = GuestDesktop::new();
    let (_id, _actor, token) = mint(&mut d, TokenProfile::Agent, TOKEN_DEFAULT_TTL_TICKS, 4);
    let (_rid, _ractor, rtoken) = mint(
        &mut d,
        TokenProfile::RemoteReadOnly,
        TOKEN_DEFAULT_TTL_TICKS,
        5,
    );
    let bearer_token = bearer(&token);
    let proto = subprotocol(&rtoken);
    let both = format!("{UI_PROTO}, vifast-token.{token}");

    // Thiếu token / scheme sai / token rỗng.
    reject(&mut d, "/ws", &[], "thiếu token");
    reject(
        &mut d,
        "/ws",
        &[("Origin", "http://127.0.0.1:8787")],
        "thêm header thường nhưng thiếu token",
    );
    reject(
        &mut d,
        "/ws",
        &[("Authorization", "Basic dXNlcjpwYXNz")],
        "scheme Basic",
    );
    reject(&mut d, "/ws", &[("Authorization", "Bearer")], "Bearer rỗng");
    reject(
        &mut d,
        "/ws",
        &[("Authorization", "Bearer ")],
        "Bearer space rỗng",
    );

    // Authorization trùng.
    let fake2 = format!("vf1_{}", "1".repeat(64));
    let dup_auth =
        format!("Authorization: {bearer_token}\r\nAuthorization: Bearer {fake2}\r\n\r\n");
    let mut req = base_head("/ws").into_bytes();
    req.extend_from_slice(dup_auth.as_bytes());
    {
        let slot = d.ws_alloc().expect("slot");
        let got = d.ws_handshake(slot, &req);
        assert!(got.is_err(), "Authorization trùng phải bị từ chối");
        let out = d.ws_out(slot).to_vec();
        assert!(out.starts_with(b"HTTP/1.1 403 Forbidden"));
        assert!(!String::from_utf8_lossy(&out).contains("Sec-WebSocket-Accept"));
        d.ws_consume(slot, out.len());
        d.ws_close(slot);
    }

    // Sec-WebSocket-Protocol: trùng header / giá trị lạ / thiếu token / token trùng / cả hai transport.
    reject(
        &mut d,
        "/ws",
        &[("Sec-WebSocket-Protocol", "vifast-ui")],
        "protocol thiếu token",
    );
    reject(
        &mut d,
        "/ws",
        &[("Sec-WebSocket-Protocol", "other")],
        "protocol lạ",
    );
    reject(
        &mut d,
        "/ws",
        &[("Sec-WebSocket-Protocol", &format!("{proto}, extra"))],
        "protocol thừa mục lạ",
    );
    reject(
        &mut d,
        "/ws",
        &[(
            "Sec-WebSocket-Protocol",
            &format!("{UI_PROTO}, {UI_PROTO}, vifast-token.{rtoken}"),
        )],
        "protocol trùng vifast-ui",
    );
    reject(
        &mut d,
        "/ws",
        &[(
            "Sec-WebSocket-Protocol",
            &format!("vifast-token.{rtoken}, vifast-token.{rtoken}"),
        )],
        "protocol trùng token",
    );
    reject(
        &mut d,
        "/ws",
        &[("Sec-WebSocket-Protocol", &format!("{UI_PROTO}, {UI_PROTO}"))],
        "protocol chỉ vifast-ui x2",
    );
    reject(
        &mut d,
        "/ws",
        &[("Sec-WebSocket-Protocol", &format!("vifast-token.{rtoken}"))],
        "protocol thiếu vifast-ui",
    );
    reject(
        &mut d,
        "/ws",
        &[
            ("Authorization", &bearer_token),
            ("Sec-WebSocket-Protocol", &proto),
        ],
        "xung đột: cả Authorization lẫn subprotocol",
    );
    reject(
        &mut d,
        "/ws",
        &[
            ("Authorization", &bearer_token),
            ("Sec-WebSocket-Protocol", "vifast-ui"),
        ],
        "Authorization + subprotocol lạ",
    );
    // Trùng header Sec-WebSocket-Protocol.
    let mut req = base_head("/ws").into_bytes();
    req.extend_from_slice(
        format!("Sec-WebSocket-Protocol: {proto}\r\nSec-WebSocket-Protocol: {both}\r\n\r\n")
            .as_bytes(),
    );
    {
        let slot = d.ws_alloc().expect("slot");
        let got = d.ws_handshake(slot, &req);
        assert!(
            got.is_err(),
            "Sec-WebSocket-Protocol trùng header phải từ chối"
        );
        let out = d.ws_out(slot).to_vec();
        assert!(out.starts_with(b"HTTP/1.1 403 Forbidden"));
        assert!(!String::from_utf8_lossy(&out).contains("Sec-WebSocket-Accept"));
        d.ws_consume(slot, out.len());
        d.ws_close(slot);
    }
    // Trùng Sec-WebSocket-Key / Sec-WebSocket-Version.
    let mut req = base_head("/ws").into_bytes();
    req.extend_from_slice(
        format!(
            "Authorization: {bearer_token}\r\nSec-WebSocket-Key: {KEY}\r\nSec-WebSocket-Version: 13\r\n\r\n"
        )
        .as_bytes(),
    );
    {
        let slot = d.ws_alloc().expect("slot");
        let got = d.ws_handshake(slot, &req);
        assert!(got.is_err(), "Sec-WebSocket-Key trùng phải từ chối");
        let out = d.ws_out(slot).to_vec();
        assert!(out.starts_with(b"HTTP/1.1 403 Forbidden"));
        d.ws_consume(slot, out.len());
        d.ws_close(slot);
    }
    // Không được có token/hash trong response lỗi.
    let slot = d.ws_alloc().expect("slot");
    let req = request("/ws", &[("Authorization", "Bearer vf1_bad")]);
    assert!(d.ws_handshake(slot, &req).is_err());
    let out = d.ws_out(slot).to_vec();
    let text = String::from_utf8_lossy(&out);
    assert!(
        !text.contains("vf1_"),
        "403 không được echo token: {text:?}"
    );
    d.ws_consume(slot, out.len());
    d.ws_close(slot);

    // Hợp lệ vẫn mở được sau các ca âm.
    let (slot, _, _) = open_ok(&mut d, "/ws", &[("Authorization", &bearer_token)], false);
    d.ws_close(slot);
}

#[test]
fn ws04_token_gia_het_han_thu_hoi_va_agent1_reserve() {
    let mut d = GuestDesktop::new();
    // Chưa có token ⇒ không thể có Agent(1) qua WS; mint đầu tiên phải là actor id ≥ 2.
    reject(
        &mut d,
        "/ws",
        &[("Authorization", "Bearer vf1_nope")],
        "chưa có token",
    );
    let (id, actor, token) = mint(&mut d, TokenProfile::Agent, 5, 6);
    assert_eq!(id, 1);
    assert_eq!(actor, Actor::Agent(2));
    assert!(
        !matches!(actor, Actor::Agent(1) | Actor::Local),
        "Agent(1) reserve; token không bao giờ Local"
    );
    let fake = format!("vf1_{}", "f".repeat(64));
    reject(
        &mut d,
        "/ws",
        &[("Authorization", &bearer(&fake))],
        "token giả (Bearer)",
    );
    reject(
        &mut d,
        "/ws",
        &[("Sec-WebSocket-Protocol", &subprotocol(&fake))],
        "token giả (subprotocol)",
    );
    // Token hợp lệ nhưng hết hạn sau 5 tick.
    d.tick(5);
    assert!(
        d.audit_log().iter().any(|e| e.actor == actor
            && matches!(e.outcome, AuditOutcome::Allowed)
            && e.summary.starts_with("token_expire")),
        "phải audit token_expire"
    );
    reject(
        &mut d,
        "/ws",
        &[("Authorization", &bearer(&token))],
        "token hết hạn",
    );
    reject(
        &mut d,
        "/ws",
        &[("Sec-WebSocket-Protocol", &subprotocol(&token))],
        "token hết hạn (subprotocol)",
    );
    // Token dài hạn rồi Local thu hồi ⇒ 403 cả 2 transport.
    let (id2, actor2, token2) = mint(&mut d, TokenProfile::Agent, TOKEN_DEFAULT_TTL_TICKS, 7);
    let (slot, _, _) = open_ok(&mut d, "/ws", &[("Authorization", &bearer(&token2))], false);
    assert_eq!(d.ws_actor(slot), Some(actor2));
    let audited = d.pair_revoke(id2).expect("Local revoke");
    assert!(audited);
    assert!(d.ws_should_close(slot), "thu hồi phải đóng WS đang mở");
    let out = d.ws_out(slot).to_vec();
    d.ws_consume(slot, out.len());
    d.ws_close(slot);
    reject(
        &mut d,
        "/ws",
        &[("Authorization", &bearer(&token2))],
        "token đã thu hồi",
    );
    reject(
        &mut d,
        "/ws",
        &[("Sec-WebSocket-Protocol", &subprotocol(&token2))],
        "token đã thu hồi (subprotocol)",
    );
    // Token Remote-ro ngắn hạn hết hạn ⇒ đóng WS.
    let (_id3, _actor3, short) = mint(
        &mut d,
        TokenProfile::RemoteReadOnly,
        TOKEN_SHORT_TTL_TICKS,
        8,
    );
    let (slot3, _, _) = open_ok(
        &mut d,
        "/ws",
        &[("Sec-WebSocket-Protocol", &subprotocol(&short))],
        true,
    );
    d.tick(10_000);
    assert!(d.ws_should_close(slot3), "token ngắn hạn phải đóng WS");
    let out = d.ws_out(slot3).to_vec();
    d.ws_consume(slot3, out.len());
    d.ws_close(slot3);
    reject(
        &mut d,
        "/ws",
        &[("Sec-WebSocket-Protocol", &subprotocol(&short))],
        "token ngắn hạn hết hạn",
    );
}
