// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-865`** — auth core: token registry (hash/actor/scope/TTL/revoke), pairing chỉ Local,
//! actor suy từ token (không từ query), audit mint/revoke qua cổng fail-closed KT-866, RNG
//! fail-closed, và API SHA-256/HMAC dùng chung cho `KT-866b`.
//!
//! Đỏ-trước: trên base `accaa893` (chưa có `auth`/`crypto`) tệp này **không biên dịch**
//! (`E0432 unresolved import`). Không `#[ignore]`, không nới kỳ vọng.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use vifast_gateway_core::crypto::{hmac_sha256, sha256, HmacSha256};
use vifast_gateway_core::{
    AppBackend, AuditEntry, AuditOutcome, AuditSinkError, AuthError, AuthRegistry, Delivery,
    Gateway, Policy, TokenGrant, TokenProfile, TreeStore, MAX_TOKENS, TOKEN_DEFAULT_TTL_TICKS,
    TOKEN_ENTROPY_BYTES, TOKEN_LEN, TOKEN_MAX_TTL_TICKS, TOKEN_PREFIX, TOKEN_SHORT_TTL_TICKS,
};
use vifast_ui_proto::{
    Action, Actor, ClientId, Envelope, Event, NodeId, RejectReason, Role, SessionOp, Value,
};

struct ProbeBackend {
    hello: NodeId,
    calls: Vec<&'static str>,
}

impl ProbeBackend {
    fn new() -> Self {
        Self {
            hello: 0,
            calls: Vec::new(),
        }
    }
}

impl AppBackend for ProbeBackend {
    fn init(&mut self, tree: &mut TreeStore) {
        let root = tree.root();
        let win = tree
            .add_node(root, Role::Window, Some("Terminal"), Value::None, &[])
            .expect("window");
        tree.add_node(
            win,
            Role::Terminal,
            Some("Terminal"),
            Value::Text(String::from("shell>")),
            &["run", "set_value", "key"],
        )
        .expect("terminal");
        self.hello = tree
            .add_node(
                root,
                Role::ListItem,
                Some("hello.txt"),
                Value::Text(String::from("hello")),
                &["open", "delete", "save"],
            )
            .expect("hello");
    }

    fn handle(
        &mut self,
        action: &Action,
        _actor: Actor,
        tree: &mut TreeStore,
    ) -> Result<String, String> {
        match action {
            Action::Invoke { name, node, .. } => {
                let label = match name.as_str() {
                    "open" => "open",
                    "delete" => "delete",
                    "save" => "save",
                    _ => "other",
                };
                self.calls.push(label);
                if name == "delete" {
                    let _ = tree.remove_subtree(*node);
                }
                Ok(name.clone())
            }
            Action::SetValue { .. } => {
                self.calls.push("set_value");
                Ok(String::from("set_value"))
            }
            Action::Key { .. } => {
                self.calls.push("key");
                Ok(String::from("key"))
            }
            Action::Resize { .. } => {
                self.calls.push("resize");
                Ok(String::new())
            }
            _ => Ok(String::from("ok")),
        }
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn entropy(seed: u8) -> [u8; TOKEN_ENTROPY_BYTES] {
    let mut out = [0u8; TOKEN_ENTROPY_BYTES];
    for (i, slot) in out.iter_mut().enumerate() {
        *slot = seed.wrapping_mul(37).wrapping_add(i as u8 + 1);
    }
    out
}

fn env(action_id: u64, action: Action) -> Envelope {
    Envelope {
        action_id,
        expected_version: None,
        action,
    }
}

fn gateway() -> (Gateway<ProbeBackend>, ClientId) {
    let mut g = Gateway::new(ProbeBackend::new(), "auth", 150, Policy::new(120));
    let (local, _hello) = g.connect(Actor::Local);
    (g, local)
}

fn mint_grant(
    g: &mut Gateway<ProbeBackend>,
    local: ClientId,
    profile: TokenProfile,
    ttl: u64,
    seed: u8,
) -> TokenGrant {
    let bytes = entropy(seed);
    g.pair_mint(local, profile, ttl, |out| {
        *out = bytes;
        true
    })
    .expect("Local mint token phải thành công")
}

fn attach(g: &mut Gateway<ProbeBackend>, client: ClientId) {
    let _ = g.handle_envelope(
        client,
        env(1, Action::Session(SessionOp::Attach { last_seq: None })),
    );
}

fn has_event(deliveries: &[Delivery], pred: impl Fn(&Event) -> bool) -> bool {
    deliveries.iter().any(|d| pred(&d.event))
}

fn audit_has(g: &Gateway<ProbeBackend>, pred: impl Fn(&AuditEntry) -> bool) -> Option<usize> {
    g.policy().audit_log().iter().position(pred)
}

/// NIST FIPS 180-4 + RFC 4231 — API crypto công khai dùng chung với `KT-866b`.
#[test]
fn crypto_sha256_va_hmac_theo_vector_nist_rfc4231() {
    assert_eq!(
        hex(&sha256(b"abc")),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        hex(&sha256(
            b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"
        )),
        "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
    );

    let key1 = [0x0bu8; 20];
    assert_eq!(
        hex(&hmac_sha256(&key1, b"Hi There")),
        "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7"
    );
    assert_eq!(
        hex(&hmac_sha256(b"Jefe", b"what do ya want for nothing?")),
        "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
    );
    let key3 = [0xaau8; 20];
    let data3 = [0xddu8; 50];
    assert_eq!(
        hex(&hmac_sha256(&key3, &data3)),
        "773ea91e36800e46854db8ebd09181a72959098b3ef8c122d9635514ced565fe"
    );
    let mut key4 = [0u8; 25];
    for (i, b) in key4.iter_mut().enumerate() {
        *b = (i + 1) as u8;
    }
    let data4 = [0xcdu8; 50];
    assert_eq!(
        hex(&hmac_sha256(&key4, &data4)),
        "82558a389a443c0ea4cc819899f2083a85f0faa3e578f8077a2e3ff46729665b"
    );
    let key6 = [0xaau8; 131];
    assert_eq!(
        hex(&hmac_sha256(
            &key6,
            b"Test Using Larger Than Block-Size Key - Hash Key First"
        )),
        "60e431591ee0b67f0d8a26aacbf5b77f8e0bc6213728c5140546040f0ee37f54"
    );
    assert_eq!(
        hex(&hmac_sha256(
            &key6,
            b"This is a test using a larger than block-size key and a larger than block-size data. The key needs to be hashed before being used by the HMAC algorithm."
        )),
        "9b09ffa71b942fcb27635fbcd5b0e944bfdc63644f0713938a7f51535c3a35e2"
    );

    // Streaming HmacSha256 khớp một lượt (KT-866b có thể bơm nhiều mảnh).
    let mut mac = HmacSha256::new(b"Jefe");
    mac.update(b"what do ya want ");
    mac.update(b"for nothing?");
    assert_eq!(
        hex(&mac.finish()),
        "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
    );
}

/// AUTH-01/12/15 — token đủ mạnh (32 B RNG → `vf1_` + 64 hex), actor do guest cấp, không
/// trùng, `Agent(1)` nội bộ được reserve (actor id bắt đầu từ 2); token lưu hash + resolve đúng.
#[test]
fn auth01_mint_token_dinh_dang_actor_va_resolve() {
    let mut reg = AuthRegistry::new();
    let e1 = entropy(1);
    let e2 = entropy(2);
    let g1 = reg
        .mint(100, TokenProfile::Agent, TOKEN_DEFAULT_TTL_TICKS, &e1)
        .expect("mint 1");
    let g2 = reg
        .mint(
            100,
            TokenProfile::RemoteReadOnly,
            TOKEN_SHORT_TTL_TICKS,
            &e2,
        )
        .expect("mint 2");
    assert_eq!(g1.token.len(), TOKEN_LEN);
    assert!(g1.token.starts_with(TOKEN_PREFIX));
    assert!(g1.token[TOKEN_PREFIX.len()..]
        .bytes()
        .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
    assert_eq!(g1.token_id, 1);
    assert_eq!(
        g1.actor,
        Actor::Agent(2),
        "Agent(1) nội bộ phải được reserve"
    );
    assert_eq!(g1.expires_tick, 100 + TOKEN_DEFAULT_TTL_TICKS);
    assert_eq!(g2.token_id, 2);
    assert_eq!(g2.actor, Actor::Remote(3));
    assert_eq!(g2.expires_tick, 100 + TOKEN_SHORT_TTL_TICKS);
    assert_ne!(g1.token, g2.token, "hai token không được trùng");
    assert_eq!(reg.len(), 2);

    let r1 = reg.resolve(&g1.token, 101).expect("token 1 hợp lệ");
    assert_eq!(r1.token_id, 1);
    assert_eq!(r1.actor, Actor::Agent(2));
    assert_eq!(r1.profile, TokenProfile::Agent);
    assert!(
        !format!("{:?}", g1).contains(&g1.token),
        "Debug không in plaintext"
    );
    assert!(reg.get(1).is_some());
    assert!(reg.get(99).is_none());
}

/// AUTH-02/08/15 — token giả/sai định dạng/bị trùng entropy bị từ chối fail-closed.
#[test]
fn auth02_token_gia_va_trung_entropy_bi_tu_choi() {
    let mut reg = AuthRegistry::new();
    let e = entropy(7);
    let grant = reg.mint(0, TokenProfile::Agent, 100, &e).expect("mint");
    assert_eq!(
        reg.resolve(
            "vf1_0000000000000000000000000000000000000000000000000000000000000000",
            0
        ),
        Err(AuthError::UnknownToken)
    );
    assert_eq!(reg.resolve("vf1_", 0), Err(AuthError::InvalidToken));
    assert_eq!(reg.resolve("", 0), Err(AuthError::InvalidToken));
    assert_eq!(
        reg.mint(0, TokenProfile::Agent, 100, &e),
        Err(AuthError::DuplicateToken),
        "RNG lặp lại entropy ⇒ không cấp token trùng hash"
    );
    assert_eq!(
        reg.mint(0, TokenProfile::Agent, 100, &[0u8; TOKEN_ENTROPY_BYTES]),
        Err(AuthError::WeakEntropy)
    );
    assert_eq!(reg.len(), 1);
    assert_eq!(
        reg.resolve(&grant.token, 0).map(|r| r.actor),
        Ok(Actor::Agent(2))
    );
}

/// AUTH-04/05 + AUD-21 — hết hạn/thu hồi bị từ chối; tick hết hạn đóng kết nối, nhả lease,
/// huỷ phiếu Confirm và ghi audit `token_expire` (không token/hash).
#[test]
fn auth04_het_han_dong_ket_noi_nha_lease_huy_confirm_va_audit() {
    let (mut g, local) = gateway();
    attach(&mut g, local);
    let grant = mint_grant(&mut g, local, TokenProfile::Agent, 10, 12);
    let (client, hello, resolved) = g.connect_token(&grant.token).expect("token hợp lệ");
    assert_eq!(resolved.actor, grant.actor);
    assert_eq!(
        hello.event,
        Event::Hello {
            client,
            actor: grant.actor
        }
    );
    assert_eq!(
        g.auth().resolve(&grant.token, 9).map(|r| r.actor),
        Ok(grant.actor)
    );
    assert_eq!(
        g.auth().resolve(&grant.token, 10),
        Err(AuthError::ExpiredToken),
        "hết hạn tại now == expires_tick"
    );
    attach(&mut g, client);
    let lease = g.handle_envelope(client, env(2, Action::Session(SessionOp::RequestWrite)));
    assert!(has_event(&lease, |e| matches!(
        e,
        Event::Lease {
            holder: Some((c, a)),
            ..
        } if *c == client && *a == grant.actor
    )));
    let hello_node = g
        .tree()
        .iter()
        .find(|n| n.role == Role::ListItem)
        .map(|n| n.id)
        .expect("hello node");
    let del = g.handle_envelope(
        client,
        env(
            3,
            Action::Invoke {
                node: hello_node,
                name: String::from("delete"),
                arg: Value::None,
            },
        ),
    );
    assert!(has_event(&del, |e| matches!(
        e,
        Event::Rejected {
            reason: RejectReason::NeedsConfirmation { .. },
            ..
        }
    )));
    assert!(g.pending_confirm_ticket().is_some());
    let calls_before = g.backend().calls.len();

    let ticked = g.tick(10);
    assert!(has_event(&ticked, |e| matches!(
        e,
        Event::Lease { holder: None, .. }
    )));
    assert_eq!(g.lease_holder(), None, "hết hạn phải nhả writer lease");
    assert_eq!(
        g.pending_confirm_ticket(),
        None,
        "hết hạn phải huỷ phiếu Confirm"
    );
    assert!(!g.is_connected(client), "client của token hết hạn bị ngắt");
    assert_eq!(
        g.backend().calls.len(),
        calls_before,
        "không được thực thi delete"
    );
    assert_eq!(g.token_count(), 0, "bản ghi hết hạn bị gỡ khỏi registry");

    assert!(audit_has(&g, |e| e.actor == grant.actor
        && matches!(e.outcome, AuditOutcome::Allowed)
        && e.summary.starts_with("token_expire"))
    .is_some());
    assert!(audit_has(&g, |e| e.actor == grant.actor
        && matches!(e.outcome, AuditOutcome::Rejected("confirm_cancelled")))
    .is_some());
    assert!(audit_has(&g, |e| e.actor == grant.actor
        && matches!(e.outcome, AuditOutcome::Allowed)
        && e.summary == "lease_disconnect")
    .is_some());
    assert!(
        g.connect_token(&grant.token).is_err(),
        "token hết hạn không được kết nối lại"
    );
    // Token mới sau hết hạn vẫn cấp được (đã giải phóng slot).
    let next = mint_grant(&mut g, local, TokenProfile::Agent, 10, 13);
    assert_eq!(next.token_id, 2);
}

/// AUTH-05 + AUD-21 — Local thu hồi: kết nối bị ngắt, lease nhả, token cũ bị từ chối,
/// audit `pair revoke` (actor Local) + `token_revoke` (actor token) + `lease_disconnect`;
/// audit không chứa plaintext token.
#[test]
fn auth05_thu_hoi_kep_ket_noi_va_audit() {
    let (mut g, local) = gateway();
    attach(&mut g, local);
    let grant = mint_grant(
        &mut g,
        local,
        TokenProfile::Agent,
        TOKEN_DEFAULT_TTL_TICKS,
        21,
    );
    let (client, _hello, _resolved) = g.connect_token(&grant.token).expect("connect token");
    attach(&mut g, client);
    let _ = g.handle_envelope(client, env(2, Action::Session(SessionOp::RequestWrite)));
    assert_eq!(g.lease_holder().map(|(_, a)| a), Some(grant.actor));

    let rev = g.pair_revoke(local, grant.token_id).expect("Local thu hồi");
    assert_eq!(rev.token_id, grant.token_id);
    assert_eq!(rev.actor, grant.actor);
    assert!(rev.audited, "audit thành công khi sink còn tốt");
    assert!(has_event(&rev.deliveries, |e| matches!(
        e,
        Event::Lease { holder: None, .. }
    )));
    assert_eq!(g.lease_holder(), None);
    assert!(!g.is_connected(client));
    assert_eq!(g.token_count(), 0);
    assert_eq!(
        g.auth().resolve(&grant.token, 0),
        Err(AuthError::UnknownToken),
        "token bị thu hồi không resolve được"
    );
    assert!(g.connect_token(&grant.token).is_err());
    assert!(audit_has(&g, |e| e.actor == Actor::Local
        && e.summary == format!("pair revoke {} target=agent:2", grant.token_id)
        && matches!(e.outcome, AuditOutcome::Allowed))
    .is_some());
    assert!(audit_has(&g, |e| e.actor == grant.actor
        && e.summary == "token_revoke target=agent:2"
        && matches!(e.outcome, AuditOutcome::Allowed))
    .is_some());
    assert!(audit_has(&g, |e| e.summary == "lease_disconnect").is_some());
    for entry in g.policy().audit_log() {
        assert!(
            !entry.summary.contains(&grant.token),
            "audit không được chứa plaintext token: {}",
            entry.summary
        );
        assert!(
            !entry.summary.contains(&hex(grant.token.as_bytes())),
            "audit không được chứa token dạng hex"
        );
    }
}

/// AUTH-06/AUTH-10 — chỉ client `Actor::Local` mới mint/revoke được; token không bao giờ
/// là Local; không có action nào trên đường mạng tạo/thu hồi token.
#[test]
fn auth06_chi_local_mint_va_khong_mint_qua_action() {
    let (mut g, local) = gateway();
    let (agent_client, _) = g.connect(Actor::Agent(7));
    assert_eq!(
        g.pair_mint(agent_client, TokenProfile::Agent, 100, |out| {
            *out = entropy(31);
            true
        }),
        Err(AuthError::NotLocal),
        "client không phải Local không được mint"
    );
    assert_eq!(g.token_count(), 0);
    let (remote_client, _) = g.connect(Actor::Remote(9));
    assert_eq!(g.pair_revoke(remote_client, 1), Err(AuthError::NotLocal));
    assert_eq!(
        g.connect_token("vf1_garbage").map(|_| ()),
        Err(AuthError::InvalidToken)
    );

    // Token cấp bởi Local: mọi profile đều map ra Remote/Agent, không bao giờ Local.
    for (i, profile) in TokenProfile::ALL.iter().enumerate() {
        let grant = mint_grant(&mut g, local, *profile, 100, 40 + i as u8);
        assert!(!matches!(grant.actor, Actor::Local));
        let (_client, _hello, resolved) = g.connect_token(&grant.token).expect("connect");
        assert!(!matches!(resolved.actor, Actor::Local));
        assert_eq!(resolved.profile, *profile);
    }
    assert_eq!(g.token_count(), 3);

    // Đường mạng: thử Invoke tên `pair`/`mint`/`revoke` trên nút không khai báo action đó.
    let token = mint_grant(&mut g, local, TokenProfile::Agent, 100, 50);
    let (client, _, _) = g.connect_token(&token.token).expect("connect");
    attach(&mut g, client);
    let _ = g.handle_envelope(client, env(2, Action::Session(SessionOp::RequestWrite)));
    let hello = g
        .tree()
        .iter()
        .find(|n| n.role == Role::ListItem)
        .map(|n| n.id)
        .expect("hello node");
    let before = g.token_count();
    for (i, name) in ["pair", "mint", "revoke", "token"].iter().enumerate() {
        let ds = g.handle_envelope(
            client,
            env(
                10 + i as u64,
                Action::Invoke {
                    node: hello,
                    name: String::from(*name),
                    arg: Value::None,
                },
            ),
        );
        assert!(has_event(&ds, |e| matches!(
            e,
            Event::Rejected {
                reason: RejectReason::UnknownAction,
                ..
            }
        )));
    }
    assert_eq!(
        g.token_count(),
        before,
        "không action nào được mint/revoke token"
    );
}

/// AUTH-09 + AUTH-11 — scope lấy từ token (không từ query/field client): Remote-ro bị chặn
/// ghi; Agent ngoài allowlist bị Deny/NeedsConfirm; Agent không tự duyệt Confirm.
#[test]
fn auth09_scope_tu_token_va_confirm_chi_local() {
    let (mut g, local) = gateway();
    let hello = g
        .tree()
        .iter()
        .find(|n| n.role == Role::ListItem)
        .map(|n| n.id)
        .expect("hello node");

    // Remote read-only token: RequestWrite bị Forbidden; không có lease.
    let remote = mint_grant(&mut g, local, TokenProfile::RemoteReadOnly, 100, 61);
    let (rc, _, _) = g.connect_token(&remote.token).expect("connect remote");
    attach(&mut g, rc);
    let ds = g.handle_envelope(rc, env(2, Action::Session(SessionOp::RequestWrite)));
    assert!(has_event(&ds, |e| matches!(
        e,
        Event::Rejected {
            reason: RejectReason::Forbidden,
            ..
        }
    )));
    assert_eq!(g.lease_holder(), None);
    assert!(audit_has(&g, |e| e.actor == remote.actor
        && matches!(e.outcome, AuditOutcome::Rejected("forbidden")))
    .is_some());

    // Agent token: SetValue bị Deny; delete chờ Local duyệt.
    let agent = mint_grant(&mut g, local, TokenProfile::Agent, 100, 62);
    let (ac, _, _) = g.connect_token(&agent.token).expect("connect agent");
    attach(&mut g, ac);
    let _ = g.handle_envelope(ac, env(2, Action::Session(SessionOp::RequestWrite)));
    let set = g.handle_envelope(
        ac,
        env(
            3,
            Action::SetValue {
                node: hello,
                value: Value::Text(String::from("x")),
            },
        ),
    );
    assert!(has_event(&set, |e| matches!(
        e,
        Event::Rejected {
            reason: RejectReason::Forbidden,
            ..
        }
    )));
    let del = g.handle_envelope(
        ac,
        env(
            4,
            Action::Invoke {
                node: hello,
                name: String::from("delete"),
                arg: Value::None,
            },
        ),
    );
    let ticket = del
        .iter()
        .find_map(|d| match &d.event {
            Event::Rejected {
                reason: RejectReason::NeedsConfirmation { ticket },
                ..
            } => Some(*ticket),
            _ => None,
        })
        .expect("delete phải chờ Local xác nhận");
    let deny = g.handle_envelope(
        ac,
        env(
            5,
            Action::Session(SessionOp::Confirm {
                ticket,
                approve: true,
            }),
        ),
    );
    assert!(has_event(&deny, |e| matches!(
        e,
        Event::Rejected {
            reason: RejectReason::Forbidden,
            ..
        }
    )));
    assert!(audit_has(&g, |e| e.actor == agent.actor
        && matches!(e.outcome, AuditOutcome::Rejected("confirm_non_local")))
    .is_some());
    assert!(g.pending_confirm_ticket().is_some());
    assert!(!g.backend().calls.contains(&"delete"));
    let ok = g.handle_envelope(
        local,
        env(
            6,
            Action::Session(SessionOp::Confirm {
                ticket,
                approve: true,
            }),
        ),
    );
    assert!(has_event(&ok, |e| matches!(e, Event::Ack { .. })));
    assert!(g.backend().calls.contains(&"delete"));
    assert!(audit_has(&g, |e| e.actor == agent.actor
        && matches!(e.outcome, AuditOutcome::Confirmed(t) if t == ticket))
    .is_some());
    assert_eq!(g.pending_confirm_ticket(), None);
}

/// AUTH-12 + AUD-21 — RNG vắng ⇒ mint fail-closed (không token), audit `Rejected("pair_denied")`
/// đi qua sink KT-866; registry đầy ⇒ không evict token cũ; TTL sai ⇒ từ chối.
#[test]
fn auth12_rng_vang_registry_day_va_ttl_sai_fail_closed() {
    let (mut g, local) = gateway();
    let seen: Arc<Mutex<Vec<AuditEntry>>> = Arc::new(Mutex::new(Vec::new()));
    let seen_sink = Arc::clone(&seen);
    g.set_audit_sink(Box::new(move |entry: &AuditEntry| {
        seen_sink.lock().expect("lock").push(entry.clone());
        Ok(())
    }));
    assert_eq!(
        g.pair_mint(local, TokenProfile::Agent, 100, |_| false),
        Err(AuthError::NoEntropy)
    );
    assert_eq!(g.token_count(), 0, "RNG lỗi không được cấp token");
    let last = g
        .policy()
        .audit_log()
        .last()
        .cloned()
        .expect("audit pair_denied");
    assert_eq!(last.outcome, AuditOutcome::Rejected("pair_denied"));
    assert_eq!(last.actor, Actor::Local);
    assert!(last.summary.starts_with("pair mint agent"));
    assert!(last.summary.contains("no_rng"));
    assert_eq!(
        seen.lock().expect("lock").len(),
        1,
        "sink bền phải nhận pair_denied"
    );
    assert_eq!(
        g.pair_mint(local, TokenProfile::Agent, 0, |out| {
            *out = entropy(70);
            true
        }),
        Err(AuthError::BadTtl)
    );
    assert_eq!(
        g.pair_mint(local, TokenProfile::Agent, TOKEN_MAX_TTL_TICKS + 1, |out| {
            *out = entropy(71);
            true
        }),
        Err(AuthError::BadTtl)
    );
    let mut tokens = Vec::new();
    for i in 0..MAX_TOKENS {
        let grant = mint_grant(&mut g, local, TokenProfile::Agent, 1000, 80 + i as u8);
        tokens.push(grant.token);
    }
    assert_eq!(g.token_count(), MAX_TOKENS);
    assert_eq!(
        g.pair_mint(local, TokenProfile::Agent, 1000, |out| {
            *out = entropy(99);
            true
        }),
        Err(AuthError::RegistryFull)
    );
    assert_eq!(g.token_count(), MAX_TOKENS);
    for token in &tokens {
        assert!(
            g.auth().resolve(token, 0).is_ok(),
            "token cũ không bị evict"
        );
    }
    let actors: Vec<Actor> = tokens
        .iter()
        .filter_map(|t| g.auth().resolve(t, 0).ok().map(|r| r.actor))
        .collect();
    assert!(actors.iter().all(|a| !matches!(a, Actor::Local)));
    assert!(actors.iter().all(|a| *a != Actor::Agent(1)));
}

/// AUD-21 + D-06 — audit mint/revoke đi qua sink KT-866: sink lỗi ⇒ mint không cấp token;
/// revoke vẫn thu hồi (an toàn hơn) + policy read-only; không ghi plaintext/hash vào audit.
#[test]
fn auth07_audit_loi_fail_closed_khong_cap_token_va_khong_lo_secret() {
    let (mut g, local) = gateway();
    let fail = Arc::new(AtomicBool::new(false));
    let fail_sink = Arc::clone(&fail);
    let durable: Arc<Mutex<Vec<AuditEntry>>> = Arc::new(Mutex::new(Vec::new()));
    let durable_sink = Arc::clone(&durable);
    g.set_audit_sink(Box::new(move |entry: &AuditEntry| {
        if fail_sink.load(Ordering::SeqCst) {
            Err(AuditSinkError("io"))
        } else {
            durable_sink.lock().expect("lock").push(entry.clone());
            Ok(())
        }
    }));
    let first = mint_grant(&mut g, local, TokenProfile::Agent, 100, 90);
    fail.store(true, Ordering::SeqCst);
    let before = g.token_count();
    assert_eq!(
        g.pair_mint(local, TokenProfile::Agent, 100, |out| {
            *out = entropy(91);
            true
        }),
        Err(AuthError::AuditReadOnly)
    );
    assert_eq!(g.token_count(), before, "audit lỗi ⇒ không cấp token mới");
    assert_eq!(g.audit_read_only(), Some("io"));
    assert_eq!(
        g.pair_mint(local, TokenProfile::Agent, 100, |_| panic!(
            "không được gọi RNG khi read-only"
        )),
        Err(AuthError::AuditReadOnly)
    );

    // Gateway thứ hai: revoke khi sink lỗi vẫn thu hồi + read-only.
    let (mut g2, local2) = gateway();
    let fail2 = Arc::new(AtomicBool::new(false));
    let fail2_sink = Arc::clone(&fail2);
    g2.set_audit_sink(Box::new(move |_e: &AuditEntry| {
        if fail2_sink.load(Ordering::SeqCst) {
            Err(AuditSinkError("io"))
        } else {
            Ok(())
        }
    }));
    let grant2 = mint_grant(&mut g2, local2, TokenProfile::Agent, 100, 92);
    fail2.store(true, Ordering::SeqCst);
    let rev = g2
        .pair_revoke(local2, grant2.token_id)
        .expect("revoke vẫn thu hồi");
    assert!(!rev.audited, "audit lỗi phải được báo trung thực");
    assert_eq!(g2.token_count(), 0, "revoke vẫn có hiệu lực khi audit lỗi");
    assert!(g2.auth().resolve(&grant2.token, 0).is_err());
    assert_eq!(g2.audit_read_only(), Some("io"));

    // Không secret nào trong các bản ghi bền đã nhận (và RAM audit).
    for entry in durable
        .lock()
        .expect("lock")
        .iter()
        .chain(g.policy().audit_log().iter())
    {
        assert!(
            !entry.summary.contains(&first.token),
            "audit không chứa plaintext token: {}",
            entry.summary
        );
        assert!(
            !entry.summary.contains(&hex(first.token.as_bytes())),
            "audit không chứa token dạng hex"
        );
    }
}
