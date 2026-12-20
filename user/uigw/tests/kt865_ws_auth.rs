// SPDX-License-Identifier: MIT OR Apache-2.0
// **`KT-865`** — host test tầng guest cho auth core: mint chỉ Local, token registry trong
// `GuestDesktop`, WS `Authorization: Bearer` (actor từ token, không từ query), token giả/hết
// hạn/thu hồi bị từ chối, đóng kết nối + nhả lease, audit mint/revoke, RNG thiếu fail-closed.
//
// Đỏ-trước: trên base `accaa893` (chưa có `pair_mint`/`pair_revoke`/token WS) tệp này không
// biên dịch. Không `#[ignore]`, không nới kỳ vọng.

use vifast_gateway_core::{
    AuditOutcome, AuthError, TokenProfile, TOKEN_DEFAULT_TTL_TICKS, TOKEN_ENTROPY_BYTES,
    TOKEN_SHORT_TTL_TICKS,
};
use vifast_net::ws::{encode_frame_fin, encoded_frame_len, MaskPolicy, Opcode, StreamDecoder};
use vifast_ui_proto::{
    decode_event, encode_envelope, Action, Actor, Envelope, Event, RejectReason, SessionOp,
};
use vifast_uigw_guest::{GuestDesktop, WsReject, WsState};

const KEY: &str = "dGhlIHNhbXBsZSBub25jZQ==";
const ACCEPT: &str = "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=";

fn handshake(path: &str, auth: Option<&str>) -> Vec<u8> {
    let mut head = format!(
        "GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nUpgrade: websocket\r\n\
         Connection: keep-alive, Upgrade\r\nSec-WebSocket-Key: {KEY}\r\n\
         Sec-WebSocket-Version: 13\r\n"
    );
    if let Some(auth) = auth {
        head.push_str("Authorization: ");
        head.push_str(auth);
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

fn drain_events(d: &mut GuestDesktop, slot: u8) -> Vec<Event> {
    let out = d.ws_out(slot).to_vec();
    d.ws_consume(slot, out.len());
    decode_output(&out)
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
    drain_events(d, slot)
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

/// Mở WS bằng `Authorization: Bearer <token>` trên `/ws` (không query), kiểm 101 + Hello.
fn open_token(d: &mut GuestDesktop, token: &str) -> (u8, Vec<Event>) {
    let slot = d.ws_alloc().expect("còn slot WS");
    let req = handshake("/ws", Some(&format!("Bearer {token}")));
    d.ws_handshake(slot, &req).expect("token hợp lệ phải 101");
    let out = d.ws_out(slot).to_vec();
    let (head, rest) = split_head(&out);
    assert!(
        head.starts_with(b"HTTP/1.1 101 Switching Protocols"),
        "phải 101, nhận {:?}",
        String::from_utf8_lossy(head)
    );
    assert!(
        String::from_utf8_lossy(head).contains(ACCEPT),
        "phải có Sec-WebSocket-Accept RFC 6455"
    );
    d.ws_consume(slot, out.len());
    (slot, decode_output(rest))
}

fn expect_reject(d: &mut GuestDesktop, req: &[u8], want: WsReject) {
    let slot = d.ws_alloc().expect("còn slot WS");
    let got = d.ws_handshake(slot, req);
    assert_eq!(got, Err(want), "phải từ chối đúng lý do");
    assert_eq!(d.ws_state(slot), WsState::Closing);
    assert!(d.ws_client_id(slot).is_none(), "không được tạo client");
    let out = d.ws_out(slot).to_vec();
    assert!(
        out.starts_with(b"HTTP/1.1 403 Forbidden"),
        "phải 403 không upgrade: {:?}",
        String::from_utf8_lossy(&out)
    );
    assert!(
        !String::from_utf8_lossy(&out).contains("Sec-WebSocket-Accept"),
        "không được 101/Accept"
    );
    d.ws_consume(slot, out.len());
    d.ws_close(slot);
    assert_eq!(d.ws_state(slot), WsState::Free);
}

/// AUTH-02/03 — token hợp lệ qua `Authorization` ⇒ Hello actor lấy từ token, không query;
/// scope Agent từ token cho phép lease + Invoke, nhưng không phải Local.
#[test]
fn auth01_ws_token_hello_actor_tu_token_va_scope() {
    let mut d = GuestDesktop::new();
    let (id, actor, token) = mint(&mut d, TokenProfile::Agent, TOKEN_DEFAULT_TTL_TICKS, 1);
    assert_eq!(id, 1);
    assert_eq!(actor, Actor::Agent(2), "Agent(1) nội bộ được reserve");
    let (slot, events) = open_token(&mut d, &token);
    assert_eq!(d.ws_state(slot), WsState::Open);
    assert_eq!(d.ws_actor(slot), Some(Actor::Agent(2)));
    assert!(
        events.iter().any(|e| matches!(
            e,
            Event::Hello {
                actor: Actor::Agent(2),
                ..
            }
        )),
        "Hello phải mang actor từ token: {:?}",
        events
    );
    let attached = send_action(
        &mut d,
        slot,
        1,
        Action::Session(SessionOp::Attach { last_seq: None }),
    );
    assert!(attached.iter().any(|e| matches!(e, Event::Ack { .. })));
    let lease = send_action(&mut d, slot, 2, Action::Session(SessionOp::RequestWrite));
    assert!(
        lease.iter().any(|e| matches!(
            e,
            Event::Lease {
                holder: Some((_, Actor::Agent(2))),
                ..
            }
        )),
        "scope Agent từ token phải cho lease: {:?}",
        lease
    );
    assert_eq!(d.gw.lease_holder().map(|(_, a)| a), Some(Actor::Agent(2)));
    d.ws_close(slot);
    // Token không bị tiêu thụ bởi một kết nối (dùng lại được tới khi hết hạn/thu hồi).
    let (slot2, _) = open_token(&mut d, &token);
    assert_eq!(d.ws_actor(slot2), Some(Actor::Agent(2)));
    d.ws_close(slot2);
}

/// AUTH-02/03/06 — token giả, Authorization hỏng/trùng, query cũ bị bỏ qua khi có token:
/// mọi đường đều 403 trước 101, không tạo client; token + `?role=...` không được phép.
#[test]
fn auth02_ws_token_gia_va_query_bi_tu_choi() {
    let mut d = GuestDesktop::new();
    let (_id, _actor, token) = mint(&mut d, TokenProfile::Agent, TOKEN_DEFAULT_TTL_TICKS, 2);
    let fake = format!("vf1_{}", "0".repeat(64));

    // Token giả đúng định dạng.
    expect_reject(
        &mut d,
        &handshake("/ws", Some(&format!("Bearer {fake}"))),
        WsReject::BadToken,
    );
    // Token hợp lệ nhưng có query role/id ⇒ từ chối, không lấy actor từ query.
    expect_reject(
        &mut d,
        &handshake("/ws?role=agent&id=7", Some(&format!("Bearer {token}"))),
        WsReject::BadQuery,
    );
    expect_reject(
        &mut d,
        &handshake("/ws?role=local", Some(&format!("Bearer {token}"))),
        WsReject::BadQuery,
    );
    // Token giả + query role ⇒ vẫn từ chối (không fallback về đường role).
    expect_reject(
        &mut d,
        &handshake("/ws?role=agent&id=7", Some(&format!("Bearer {fake}"))),
        WsReject::BadQuery,
    );
    // Authorization sai scheme / rỗng / trùng header.
    expect_reject(
        &mut d,
        &handshake("/ws", Some("Basic dXNlcjpwYXNz")),
        WsReject::BadAuth,
    );
    expect_reject(&mut d, &handshake("/ws", Some("Bearer")), WsReject::BadAuth);
    let mut dup = handshake("/ws", Some(&format!("Bearer {token}")));
    let extra = format!("Authorization: Bearer {fake}\r\n\r\n");
    let at = dup.len() - 2;
    dup.splice(at..at, extra.into_bytes());
    expect_reject(&mut d, &dup, WsReject::BadAuth);
    assert_eq!(d.gw.token_count(), 1, "tấn công không được đổi/tạo token");
}

/// AUTH-04/05 — hết hạn hoặc Local thu hồi: kết nối WS bị đóng (Close/close_after_out), lease
/// nhả, token cũ bị 403 khi bắt tay lại; audit `token_expire`/`pair revoke` + `token_revoke`.
#[test]
fn auth03_ws_token_het_han_va_thu_hoi_dong_ket_noi() {
    let mut d = GuestDesktop::new();
    // Token ngắn hạn 5 tick.
    let (short_id, short_actor, short_token) = mint(&mut d, TokenProfile::Agent, 5, 3);
    assert_eq!(short_id, 1);
    let (slot, _) = open_token(&mut d, &short_token);
    let _ = send_action(
        &mut d,
        slot,
        1,
        Action::Session(SessionOp::Attach { last_seq: None }),
    );
    let lease = send_action(&mut d, slot, 2, Action::Session(SessionOp::RequestWrite));
    assert!(lease.iter().any(|e| matches!(e, Event::Lease { .. })));
    assert_eq!(d.gw.lease_holder().map(|(_, a)| a), Some(short_actor));
    d.tick(5);
    assert_eq!(d.gw.lease_holder(), None, "hết hạn nhả lease");
    assert!(d.ws_should_close(slot), "WS của token hết hạn phải đóng");
    assert!(d.audit_log().iter().any(|e| e.actor == short_actor
        && matches!(e.outcome, AuditOutcome::Allowed)
        && e.summary.starts_with("token_expire")));
    let out = d.ws_out(slot).to_vec();
    d.ws_consume(slot, out.len());
    d.ws_close(slot);
    expect_reject(
        &mut d,
        &handshake("/ws", Some(&format!("Bearer {short_token}"))),
        WsReject::BadToken,
    );

    // Token dài hạn rồi Local thu hồi.
    let (id, actor, token) = mint(&mut d, TokenProfile::Agent, TOKEN_DEFAULT_TTL_TICKS, 4);
    let (slot2, _) = open_token(&mut d, &token);
    let _ = send_action(
        &mut d,
        slot2,
        1,
        Action::Session(SessionOp::Attach { last_seq: None }),
    );
    let _ = send_action(&mut d, slot2, 2, Action::Session(SessionOp::RequestWrite));
    let audited = d.pair_revoke(id).expect("Local thu hồi");
    assert!(audited, "audit còn tốt ⇒ revoke audited");
    assert!(d.ws_should_close(slot2), "thu hồi phải đóng WS");
    assert_eq!(d.gw.lease_holder(), None);
    assert!(d
        .audit_log()
        .iter()
        .any(|e| e.actor == Actor::Local && e.summary.starts_with(&format!("pair revoke {id}"))));
    assert!(d
        .audit_log()
        .iter()
        .any(|e| e.actor == actor && e.summary.starts_with("token_revoke")));
    let out = d.ws_out(slot2).to_vec();
    d.ws_consume(slot2, out.len());
    d.ws_close(slot2);
    expect_reject(
        &mut d,
        &handshake("/ws", Some(&format!("Bearer {token}"))),
        WsReject::BadToken,
    );
}

/// AUTH-06/10 — mint/revoke chỉ chấp nhận client `Actor::Local`; token không bao giờ là Local;
/// **`KT-865b`**: mọi query (kể cả `?role=local`) bị 403 `BadQuery` trước upgrade.
#[test]
fn auth04_chi_local_mint_va_token_khong_bao_gio_la_local() {
    let mut d = GuestDesktop::new();
    let (agent_client, _) = d.gw.connect(Actor::Agent(7));
    assert_eq!(
        d.gw.pair_mint(agent_client, TokenProfile::Agent, 100, |out| {
            *out = entropy(5);
            true
        }),
        Err(AuthError::NotLocal)
    );
    assert_eq!(d.gw.token_count(), 0);
    let (remote_client, _) = d.gw.connect(Actor::Remote(9));
    assert_eq!(d.gw.pair_revoke(remote_client, 1), Err(AuthError::NotLocal));

    for (i, profile) in TokenProfile::ALL.iter().enumerate() {
        let (id, actor, token) = mint(&mut d, *profile, 100, 10 + i as u8);
        assert!(!matches!(actor, Actor::Local));
        let (client, _hello, resolved) = d.gw.connect_token(&token).expect("token hợp lệ");
        assert_eq!(resolved.token_id, id);
        assert!(!matches!(resolved.actor, Actor::Local));
        let _ = d.gw.disconnect(client);
    }
    expect_reject(
        &mut d,
        &handshake("/ws?role=local&id=1", None),
        WsReject::BadQuery,
    );
    expect_reject(
        &mut d,
        &handshake("/ws?role=local", None),
        WsReject::BadQuery,
    );
    expect_reject(&mut d, &handshake("/ws", None), WsReject::BadAuth);
}

/// AUTH-12 — RNG guest thiếu ⇒ không cấp token, audit `Rejected("pair_denied")`, WS không mở.
#[test]
fn auth05_rng_thieu_fail_closed_va_audit_pair_denied() {
    let mut d = GuestDesktop::new();
    assert_eq!(
        d.pair_mint(TokenProfile::Agent, 100, |_| false),
        Err(AuthError::NoEntropy)
    );
    assert_eq!(d.gw.token_count(), 0);
    let last = d.audit_log().last().expect("phải có audit pair_denied");
    assert_eq!(last.actor, Actor::Local);
    assert_eq!(last.outcome, AuditOutcome::Rejected("pair_denied"));
    assert!(last.summary.contains("pair mint"));
    assert!(last.summary.contains("no_rng"));
    assert_eq!(d.pair_revoke(1), Err(AuthError::UnknownTokenId));
    let fake = format!("vf1_{}", "1".repeat(64));
    expect_reject(
        &mut d,
        &handshake("/ws", Some(&format!("Bearer {fake}"))),
        WsReject::BadToken,
    );
}

/// AUD-21 — audit mint/revoke (RAM + marker/khung serial) không chứa plaintext token/hash;
/// mint có actor Local, revoke có actor Local + actor token.
#[test]
fn auth06_audit_mint_revoke_khong_lo_token() {
    let mut d = GuestDesktop::new();
    let (_id, actor, token) = mint(&mut d, TokenProfile::Agent, 100, 20);
    let _ = d.pair_revoke(1).expect("revoke");
    let log = d.audit_log();
    assert!(log.iter().any(|e| e.actor == Actor::Local
        && matches!(e.outcome, AuditOutcome::Allowed)
        && e.summary.starts_with("pair mint agent:2")));
    assert!(log.iter().any(|e| e.actor == Actor::Local
        && matches!(e.outcome, AuditOutcome::Allowed)
        && e.summary.starts_with("pair revoke 1 target=agent:2")));
    assert!(log
        .iter()
        .any(|e| e.actor == actor && e.summary == "token_revoke target=agent:2"));
    let hash_hex: String =
        vifast_gateway_core::crypto::sha256(format!("vifast-token-v1{token}").as_bytes())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
    for e in log {
        assert!(
            !e.summary.contains(&token),
            "audit lộ plaintext: {}",
            e.summary
        );
        assert!(
            !e.summary.contains(&hash_hex),
            "audit lộ hash: {}",
            e.summary
        );
    }
    // Khung COBS/event ra serial (remote Agent(1) nội bộ) cũng không chứa token.
    let serial = d.drain_out();
    let haystack = String::from_utf8_lossy(&serial);
    assert!(!haystack.contains(&token), "khung serial không chứa token");
}

/// AUTH-09 — Remote read-only token: Hello actor Remote(2), RequestWrite bị Forbidden.
#[test]
fn auth07_remote_readonly_token_scope() {
    let mut d = GuestDesktop::new();
    let (_id, actor, token) = mint(
        &mut d,
        TokenProfile::RemoteReadOnly,
        TOKEN_SHORT_TTL_TICKS,
        30,
    );
    assert_eq!(actor, Actor::Remote(2));
    let (slot, events) = open_token(&mut d, &token);
    assert!(events.iter().any(|e| matches!(
        e,
        Event::Hello {
            actor: Actor::Remote(2),
            ..
        }
    )));
    let _ = send_action(
        &mut d,
        slot,
        1,
        Action::Session(SessionOp::Attach { last_seq: None }),
    );
    let reply = send_action(&mut d, slot, 2, Action::Session(SessionOp::RequestWrite));
    assert!(
        reply.iter().any(|e| matches!(
            e,
            Event::Rejected {
                reason: RejectReason::Forbidden,
                ..
            }
        )),
        "Remote-ro không được RequestWrite: {:?}",
        reply
    );
    assert_eq!(d.gw.lease_holder(), None);
    d.ws_close(slot);
}
