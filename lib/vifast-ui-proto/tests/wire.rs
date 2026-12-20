// SPDX-License-Identifier: MIT OR Apache-2.0
//! Round-trip, chống panic trên input xấu, và vector vàng dùng chung với decoder JS.

use vifast_ui_proto::*;

pub fn sample_envelopes() -> Vec<(&'static str, Envelope)> {
    vec![
        (
            "env-invoke",
            Envelope {
                action_id: 7,
                expected_version: Some(3),
                action: Action::Invoke {
                    node: 12,
                    name: "run".into(),
                    arg: Value::Text("ls /".into()),
                },
            },
        ),
        (
            "env-set",
            Envelope {
                action_id: 300,
                expected_version: None,
                action: Action::SetValue {
                    node: 5,
                    value: Value::Int(-2),
                },
            },
        ),
        (
            "env-focus",
            Envelope {
                action_id: 1,
                expected_version: None,
                action: Action::Focus { node: 1 },
            },
        ),
        (
            "env-key",
            Envelope {
                action_id: 2,
                expected_version: None,
                action: Action::Key {
                    node: 9,
                    key: "Enter".into(),
                },
            },
        ),
        (
            "env-attach",
            Envelope {
                action_id: 3,
                expected_version: None,
                action: Action::Session(SessionOp::Attach { last_seq: Some(42) }),
            },
        ),
        (
            "env-confirm",
            Envelope {
                action_id: 4,
                expected_version: None,
                action: Action::Session(SessionOp::Confirm {
                    ticket: 9,
                    approve: true,
                }),
            },
        ),
        (
            "env-write",
            Envelope {
                action_id: 5,
                expected_version: None,
                action: Action::Session(SessionOp::RequestWrite),
            },
        ),
    ]
}

pub fn sample_events() -> Vec<(&'static str, Event)> {
    let mut term = Node::new(2, Some(1), Role::Terminal);
    term.label = Some("Terminal".into());
    term.value = Value::Text("$ echo hi\nhi\n".into());
    term.actions = vec!["run".into()];
    term.state = state::ENABLED | state::FOCUSED;
    term.version = 4;
    let mut root = Node::new(1, None, Role::Root);
    root.children = vec![2];
    root.version = 1;
    vec![
        (
            "ev-hello",
            Event::Hello {
                client: 3,
                actor: Actor::Agent(77),
            },
        ),
        (
            "ev-snapshot",
            Event::Snapshot {
                seq: 10,
                root: 1,
                nodes: vec![root, term.clone()],
            },
        ),
        (
            "ev-upsert",
            Event::Upsert {
                seq: 11,
                node: term,
            },
        ),
        ("ev-remove", Event::Remove { seq: 12, id: 2 }),
        (
            "ev-lease",
            Event::Lease {
                seq: 13,
                holder: Some((3, Actor::Remote(1))),
            },
        ),
        (
            "ev-ack",
            Event::Ack {
                action_id: 7,
                seq: 13,
            },
        ),
        (
            "ev-rejected",
            Event::Rejected {
                action_id: 8,
                reason: RejectReason::VersionMismatch { current: 5 },
            },
        ),
        (
            "ev-rejected-app",
            Event::Rejected {
                action_id: 9,
                reason: RejectReason::App("không có tệp".into()),
            },
        ),
        (
            "ev-confirm",
            Event::ConfirmRequest {
                ticket: 1,
                actor: Actor::Agent(77),
                summary: "delete /tmp/a".into(),
            },
        ),
        // **KT-870** — Actor::App tag 3 append-only (golden/v1.txt thêm vector cuối tệp).
        (
            "ev-app-hello",
            Event::Hello {
                client: 5,
                actor: Actor::App(9),
            },
        ),
        (
            "ev-app-confirm",
            Event::ConfirmRequest {
                ticket: 2,
                actor: Actor::App(3),
                summary: "note".into(),
            },
        ),
        (
            "ev-app-lease",
            Event::Lease {
                seq: 4,
                holder: Some((6, Actor::App(7))),
            },
        ),
    ]
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

#[test]
fn round_trip_all_variants() {
    for (name, e) in sample_envelopes() {
        let b = encode_envelope(&e);
        assert_eq!(decode_envelope(&b).as_ref(), Ok(&e), "{name}");
    }
    for (name, e) in sample_events() {
        let b = encode_event(&e);
        assert_eq!(decode_event(&b).as_ref(), Ok(&e), "{name}");
    }
}

#[test]
fn every_truncation_is_an_error_not_a_panic() {
    for (name, e) in sample_events() {
        let b = encode_event(&e);
        for cut in 0..b.len() {
            assert!(decode_event(&b[..cut]).is_err(), "{name} cut={cut}");
        }
        let mut long = b.clone();
        long.push(0);
        assert_eq!(decode_event(&long), Err(DecodeError::Trailing), "{name}");
    }
    for (name, e) in sample_envelopes() {
        let b = encode_envelope(&e);
        for cut in 0..b.len() {
            assert!(decode_envelope(&b[..cut]).is_err(), "{name} cut={cut}");
        }
    }
}

#[test]
fn wrong_version_rejected() {
    let mut b = encode_event(&Event::Remove { seq: 1, id: 1 });
    b[0] = 2;
    assert_eq!(decode_event(&b), Err(DecodeError::BadVersion(2)));
}

#[test]
fn unknown_role_survives_round_trip() {
    let mut n = Node::new(5, None, Role::Unknown(900));
    n.label = Some("x".into());
    let e = Event::Upsert { seq: 1, node: n };
    assert_eq!(decode_event(&encode_event(&e)), Ok(e));
}

/// Fuzz tất định (LCG cố định seed): mọi mẫu giải mã thành công phải round-trip ngược lại khớp byte
/// về mặt ngữ nghĩa; khung COBS phải luôn round-trip chính xác.
#[test]
fn deterministic_fuzz_never_panics() {
    let mut s: u64 = 0x9e37_79b9_7f4a_7c15;
    let mut next = move || {
        s = s
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (s >> 33) as u32
    };
    let seeds: Vec<Vec<u8>> = sample_events()
        .iter()
        .map(|(_, e)| encode_event(e))
        .chain(sample_envelopes().iter().map(|(_, e)| encode_envelope(e)))
        .collect();
    let mut ev_ok = 0u32;
    let mut env_ok = 0u32;
    let mut errs = 0u32;
    for i in 0..10_000u32 {
        let mut b = if i % 2 == 0 {
            seeds[(next() as usize) % seeds.len()].clone()
        } else {
            (0..(next() % 64)).map(|_| next() as u8).collect()
        };
        if !b.is_empty() {
            for _ in 0..(1 + next() % 4) {
                let k = (next() as usize) % b.len();
                b[k] = next() as u8;
            }
        }
        match decode_event(&b) {
            Ok(ev) => {
                ev_ok += 1;
                assert_eq!(decode_event(&encode_event(&ev)), Ok(ev));
            }
            Err(_) => errs += 1,
        }
        match decode_envelope(&b) {
            Ok(env) => {
                env_ok += 1;
                assert_eq!(decode_envelope(&encode_envelope(&env)), Ok(env));
            }
            Err(_) => errs += 1,
        }
        let f = frame::encode(&b);
        assert_eq!(frame::decode(&f[..f.len() - 1]).unwrap(), b);
    }
    assert_eq!(ev_ok + env_ok + errs, 20_000);
    assert!(errs > 0, "đột biến phải tạo ra ít nhất một ca Err");
}

/// Vector vàng: định dạng dây là hợp đồng với decoder JS (`tools/vifast-uigw/web/proto.js`).
/// Đổi định dạng có chủ đích ⇒ tăng `PROTOCOL_VERSION`, thêm tệp `golden/v2.txt`; **không** sửa v1.
#[test]
fn golden_vectors_v1() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/golden/v1.txt");
    let text = std::fs::read_to_string(path).expect("đọc golden/v1.txt");
    let mut want = std::collections::BTreeMap::new();
    for line in text
        .lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
    {
        let (k, v) = line.split_once(' ').expect("dòng `tên hex`");
        want.insert(k.to_string(), v.trim().to_string());
    }
    let mut got = Vec::new();
    for (n, e) in sample_envelopes() {
        got.push((n, hex(&encode_envelope(&e))));
    }
    for (n, e) in sample_events() {
        got.push((n, hex(&encode_event(&e))));
    }
    let mut diff = String::new();
    for (n, h) in &got {
        if want.get(*n) != Some(h) {
            diff.push_str(&format!("{n} {h}\n"));
        }
    }
    assert_eq!(want.len(), got.len(), "số vector khác:\n{diff}");
    assert!(diff.is_empty(), "lệch vector vàng:\n{diff}");
}

/// **KT-831** — `frame::encode_into` nối khung vào bộ đệm sẵn có, sinh **từng byte** giống
/// `frame::encode` (kể cả khi tiền tố không rỗng). Dùng để tiết kiệm cấp phát trên heap 64 KiB.
#[test]
fn frame_encode_into_appends_byte_identical_to_encode() {
    let cases: [&[u8]; 4] = [b"", b"a", b"\0\0", b"0123456789"];
    for payload in cases {
        let encoded = frame::encode(payload);
        let mut out = vec![0xAA, 0xBB];
        frame::encode_into(payload, &mut out);
        assert_eq!(&out[..2], &[0xAA, 0xBB], "tiền tố phải giữ nguyên");
        assert_eq!(&out[2..], &encoded[..], "phần nối phải khớp encode");
        let body = &out[2..out.len() - 1];
        assert_eq!(frame::decode(body).unwrap(), payload);
    }
}
