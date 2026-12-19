// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-879** — protocol input raw-key/IME (user-space UI protocol, không `spec/`).
//!
//! Trên mã trước KT-879 tệp này **không biên dịch** (chưa có `KeyCode`, `Modifiers`, `RawKey`,
//! `FieldKind`, `InputSessionId`, `InputAction`, `InputEvent`, `Action::Input`, `Event::Input`,
//! `RejectReason::{NotFocused, Unsupported, InputOverflow, Input}`) — vế đỏ-trước theo `D2-05`.
//!
//! Khoá hành vi:
//!  - raw key mang **mã phím** (Linux input codes), không phải chuỗi như `Action::Key` legacy;
//!  - trường `modifiers` là bitfield, `phase` gồm press/repeat/release;
//!  - `field_kind` + `input_session` đi trong `Focus`/`Preedit`… (client không tự khai field kind);
//!  - `Preedit` không phải sự kiện log (`log_seq() == None`);
//!  - mọi byte xấu (cắt ngắn, thẻ lạ, bit modifier lạ, phase lạ, trailing) trả `Err`, không panic;
//!  - vector vàng mới `golden/input_v1.txt`; `golden/v1.txt` giữ nguyên byte (test `wire.rs`).

use vifast_ui_proto::*;

fn env(action_id: u64, action: Action) -> Vec<u8> {
    encode_envelope(&Envelope {
        action_id,
        expected_version: None,
        action,
    })
}

fn ev(e: Event) -> Vec<u8> {
    encode_event(&e)
}

fn raw_key_action(
    node: NodeId,
    session: InputSessionId,
    key: KeyCode,
    modifiers: Modifiers,
    phase: KeyPhase,
) -> Action {
    Action::Input(InputAction::RawKey(RawKey {
        node,
        session,
        key,
        modifiers,
        phase,
    }))
}

/// Danh sách vector vàng của protocol input (định dạng dây mới chỉ thêm thẻ 6/8/10..13).
fn golden_vectors() -> Vec<(&'static str, Vec<u8>)> {
    vec![
        (
            "env-input-rawkey",
            env(
                7,
                raw_key_action(
                    12,
                    InputSessionId(1),
                    KeyCode::A,
                    Modifiers::SHIFT,
                    KeyPhase::Press,
                ),
            ),
        ),
        (
            "env-input-rawkey-release",
            env(
                8,
                raw_key_action(
                    12,
                    InputSessionId(1),
                    KeyCode::ENTER,
                    Modifiers::NONE,
                    KeyPhase::Release,
                ),
            ),
        ),
        (
            "env-input-surrounding",
            env(
                9,
                Action::Input(InputAction::Surrounding(Surrounding {
                    node: 12,
                    session: InputSessionId(1),
                    cursor: 2,
                    text: String::from("chào"),
                })),
            ),
        ),
        (
            "env-input-toggle",
            env(
                10,
                Action::Input(InputAction::ToggleIme {
                    mode: ImeMode::Telex,
                }),
            ),
        ),
        ("env-input-blur", env(11, Action::Input(InputAction::Blur))),
        (
            "ev-input-focus",
            ev(Event::Input(InputEvent::Focus {
                session: InputSessionId(1),
                node: 12,
                field_kind: FieldKind::Text,
            })),
        ),
        (
            "ev-input-blur",
            ev(Event::Input(InputEvent::Blur {
                session: InputSessionId(1),
                node: 12,
            })),
        ),
        (
            "ev-input-preedit",
            ev(Event::Input(InputEvent::Preedit {
                session: InputSessionId(1),
                node: 12,
                text: String::from("tiếng"),
                cursor: 5,
                mode: ImeMode::Telex,
            })),
        ),
        (
            "ev-input-preedit-clear",
            ev(Event::Input(InputEvent::PreeditClear {
                session: InputSessionId(1),
                node: 12,
            })),
        ),
        (
            "ev-input-commit",
            ev(Event::Input(InputEvent::Commit {
                session: InputSessionId(1),
                node: 12,
                text: String::from("tiếng"),
            })),
        ),
        (
            "ev-input-replace",
            ev(Event::Input(InputEvent::Replace {
                session: InputSessionId(1),
                node: 12,
                start: 1,
                end: 2,
                text: String::from("ế"),
            })),
        ),
        (
            "ev-input-passthrough",
            ev(Event::Input(InputEvent::PassThrough {
                session: InputSessionId(1),
                node: 12,
                key: KeyCode::SPACE,
                modifiers: Modifiers::NONE,
                phase: KeyPhase::Press,
                text: String::from(" "),
            })),
        ),
        (
            "ev-rejected-notfocused",
            ev(Event::Rejected {
                action_id: 11,
                reason: RejectReason::NotFocused,
            }),
        ),
        (
            "ev-rejected-unsupported",
            ev(Event::Rejected {
                action_id: 12,
                reason: RejectReason::Unsupported,
            }),
        ),
        (
            "ev-rejected-input-overflow",
            ev(Event::Rejected {
                action_id: 13,
                reason: RejectReason::InputOverflow,
            }),
        ),
        (
            "ev-rejected-input",
            ev(Event::Rejected {
                action_id: 14,
                reason: RejectReason::Input(String::from("surrounding_too_long")),
            }),
        ),
    ]
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

#[test]
fn rawkey_roundtrip_va_wire_khong_dung_chuoi() {
    let action = raw_key_action(
        12,
        InputSessionId(1),
        KeyCode::A,
        Modifiers::SHIFT,
        KeyPhase::Press,
    );
    let e = Envelope {
        action_id: 7,
        expected_version: None,
        action: action.clone(),
    };
    let bytes = encode_envelope(&e);
    // version=1, action_id=7, expected=None, action tag=6 (Input), sub-tag=0 (RawKey),
    // node=12, session=1, key=30 (Linux KEY_A), modifiers=1 (SHIFT), phase=0 (Press).
    assert_eq!(bytes, vec![1, 7, 0, 6, 0, 12, 1, 30, 1, 0]);
    assert_eq!(decode_envelope(&bytes), Ok(e));

    // Không phải chuỗi tên phím: `KeyCode::ENTER` là số 28, không có byte `Enter`.
    let enter = env(
        9,
        raw_key_action(
            12,
            InputSessionId(1),
            KeyCode::ENTER,
            Modifiers::NONE,
            KeyPhase::Repeat,
        ),
    );
    assert_eq!(enter, vec![1, 9, 0, 6, 0, 12, 1, 28, 0, 1]);
    assert!(!enter.windows(5).any(|w| w == b"Enter"));
    assert_eq!(
        decode_envelope(&enter),
        Ok(Envelope {
            action_id: 9,
            expected_version: None,
            action: raw_key_action(
                12,
                InputSessionId(1),
                KeyCode::ENTER,
                Modifiers::NONE,
                KeyPhase::Repeat,
            ),
        })
    );

    // Mã phím lạ được giữ nguyên (không đoán), kể cả u16 tối đa.
    for key in [KeyCode(9999), KeyCode(u16::MAX)] {
        let a = raw_key_action(
            1,
            InputSessionId(u32::MAX),
            key,
            Modifiers::ALL,
            KeyPhase::Release,
        );
        let e = Envelope {
            action_id: u64::MAX,
            expected_version: Some(0),
            action: a,
        };
        let b = encode_envelope(&e);
        assert_eq!(decode_envelope(&b), Ok(e));
    }
}

#[test]
fn focus_va_cac_bien_the_input_roundtrip() {
    // Action::Focus (thẻ 2) và Action::Key (thẻ 3) legacy giữ nguyên byte cũ.
    let focus = Envelope {
        action_id: 1,
        expected_version: None,
        action: Action::Focus { node: 1 },
    };
    assert_eq!(encode_envelope(&focus), vec![1, 1, 0, 2, 1]);
    let legacy = Envelope {
        action_id: 2,
        expected_version: None,
        action: Action::Key {
            node: 9,
            key: String::from("Enter"),
        },
    };
    assert_eq!(decode_envelope(&encode_envelope(&legacy)), Ok(legacy));

    let variants = [
        Action::Input(InputAction::Surrounding(Surrounding {
            node: 3,
            session: InputSessionId(4),
            cursor: 1,
            text: String::from("a"),
        })),
        Action::Input(InputAction::ToggleIme { mode: ImeMode::Off }),
        Action::Input(InputAction::ToggleIme { mode: ImeMode::Vni }),
        Action::Input(InputAction::Blur),
    ];
    for (i, action) in variants.into_iter().enumerate() {
        let e = Envelope {
            action_id: 100 + i as u64,
            expected_version: Some(3),
            action,
        };
        assert_eq!(decode_envelope(&encode_envelope(&e)), Ok(e));
    }
}

#[test]
fn input_event_roundtrip_log_seq_none_va_byte_xau() {
    let events = [
        Event::Input(InputEvent::Focus {
            session: InputSessionId(1),
            node: 12,
            field_kind: FieldKind::Password,
        }),
        Event::Input(InputEvent::Blur {
            session: InputSessionId(1),
            node: 12,
        }),
        Event::Input(InputEvent::Preedit {
            session: InputSessionId(1),
            node: 12,
            text: String::from("tiếng"),
            cursor: 5,
            mode: ImeMode::Telex,
        }),
        Event::Input(InputEvent::PreeditClear {
            session: InputSessionId(1),
            node: 12,
        }),
        Event::Input(InputEvent::Commit {
            session: InputSessionId(1),
            node: 12,
            text: String::from("tiếng Việt"),
        }),
        Event::Input(InputEvent::Replace {
            session: InputSessionId(1),
            node: 12,
            start: 0,
            end: 2,
            text: String::from("ế"),
        }),
        Event::Input(InputEvent::PassThrough {
            session: InputSessionId(1),
            node: 12,
            key: KeyCode::A,
            modifiers: Modifiers::NONE,
            phase: KeyPhase::Press,
            text: String::from("a"),
        }),
    ];
    for e in &events {
        assert_eq!(e.log_seq(), None, "input events không vào log/seq");
        let b = encode_event(e);
        assert_eq!(decode_event(&b).as_ref(), Ok(e));
        for cut in 0..b.len() {
            assert!(decode_event(&b[..cut]).is_err(), "cut={cut}");
        }
        let mut extra = b.clone();
        extra.push(0);
        assert_eq!(decode_event(&extra), Err(DecodeError::Trailing));
    }

    // Focus event thẻ Input=8, sub-tag 0, session=1, node=12, field_kind Password=4.
    assert_eq!(
        encode_event(&Event::Input(InputEvent::Focus {
            session: InputSessionId(1),
            node: 12,
            field_kind: FieldKind::Password,
        })),
        vec![1, 8, 0, 1, 12, 4]
    );
    // Sub-tag Input lạ.
    assert_eq!(decode_event(&[1, 8, 99]), Err(DecodeError::BadTag(99)));
    // FieldKind lạ.
    assert_eq!(
        decode_event(&[1, 8, 0, 1, 12, 99]),
        Err(DecodeError::BadTag(99))
    );
    // Action::Input sub-tag lạ.
    assert_eq!(
        decode_envelope(&[1, 1, 0, 6, 99]),
        Err(DecodeError::BadTag(99))
    );
    // Phase lạ trong RawKey.
    assert_eq!(
        decode_envelope(&[1, 1, 0, 6, 0, 12, 1, 30, 0, 99]),
        Err(DecodeError::BadTag(99))
    );
    // Bit modifier lạ (0x80) bị từ chối, không mask im lặng.
    assert_eq!(
        decode_envelope(&[1, 1, 0, 6, 0, 12, 1, 30, 0x80, 0]),
        Err(DecodeError::BadTag(0x80))
    );
    // KeyCode tràn u16 ⇒ Overflow (không cắt ngầm).
    let mut over = vec![1, 1, 0, 6, 0, 12, 1];
    over.extend_from_slice(&[0x80, 0x80, 0x80, 0x80, 0x10]); // 0x1_0000_0000
    over.extend_from_slice(&[0, 0]);
    assert_eq!(decode_envelope(&over), Err(DecodeError::Overflow));
    // ImeMode lạ.
    assert_eq!(
        decode_envelope(&[1, 1, 0, 6, 2, 99]),
        Err(DecodeError::BadTag(99))
    );
}

#[test]
fn reject_reason_moi_va_legacy_khong_doi() {
    // Thẻ 0..9 cũ giữ nguyên (vector vàng v1 do `wire.rs` khoá); thẻ mới append 10..13.
    let reasons = [
        (RejectReason::NotFocused, 10u8),
        (RejectReason::Unsupported, 11),
        (RejectReason::InputOverflow, 12),
    ];
    for (reason, tag) in reasons {
        let b = encode_event(&Event::Rejected {
            action_id: 5,
            reason: reason.clone(),
        });
        assert_eq!(b, vec![1, 6, 5, tag]);
        assert_eq!(
            decode_event(&b),
            Ok(Event::Rejected {
                action_id: 5,
                reason
            })
        );
    }
    let e = Event::Rejected {
        action_id: 6,
        reason: RejectReason::Input(String::from("surrounding_too_long")),
    };
    let b = encode_event(&e);
    assert_eq!(b[3], 13);
    assert_eq!(decode_event(&b), Ok(e));
    // Reason cũ 9 (App) vẫn giữ nghĩa.
    let old = Event::Rejected {
        action_id: 9,
        reason: RejectReason::App(String::from("không có tệp")),
    };
    assert_eq!(decode_event(&encode_event(&old)), Ok(old));
}

#[test]
fn field_kind_va_ime_mode_truth_table() {
    assert_eq!(FieldKind::from_role(Role::Terminal), FieldKind::Terminal);
    assert_eq!(FieldKind::from_role(Role::TextField), FieldKind::Text);
    assert_eq!(FieldKind::from_role(Role::ListItem), FieldKind::None);
    assert_eq!(FieldKind::from_role(Role::Window), FieldKind::None);

    for kind in [FieldKind::Terminal, FieldKind::Editor, FieldKind::Text] {
        assert!(kind.compose(), "{kind:?} phải compose");
        assert!(kind.accepts_text());
    }
    for kind in [
        FieldKind::Password,
        FieldKind::Url,
        FieldKind::Number,
        FieldKind::None,
    ] {
        assert!(!kind.compose(), "{kind:?} không được compose");
    }
    assert!(FieldKind::Password.is_secret());
    assert!(!FieldKind::Text.is_secret());
    assert!(!FieldKind::None.accepts_text());

    for (kind, code) in [
        (FieldKind::None, 0u8),
        (FieldKind::Terminal, 1),
        (FieldKind::Editor, 2),
        (FieldKind::Text, 3),
        (FieldKind::Password, 4),
        (FieldKind::Url, 5),
        (FieldKind::Number, 6),
    ] {
        assert_eq!(kind.code(), code);
        assert_eq!(FieldKind::from_code(code), Some(kind));
    }
    assert_eq!(FieldKind::from_code(7), None);

    assert!(!ImeMode::Off.enabled());
    assert!(ImeMode::Telex.enabled());
    assert!(ImeMode::Vni.enabled());
    assert_eq!(ImeMode::Telex.code(), 1);
    assert_eq!(ImeMode::from_code(2), Some(ImeMode::Vni));
    assert_eq!(ImeMode::from_code(9), None);

    // Modifiers bitfield.
    assert!(Modifiers::SHIFT
        .union(Modifiers::CTRL)
        .contains(Modifiers::SHIFT));
    assert!(!Modifiers::SHIFT.contains(Modifiers::CTRL));
    assert!(Modifiers::ALL.contains(Modifiers::META));
    assert_eq!(Modifiers::from_bits(0x1f), Some(Modifiers::ALL));
    assert_eq!(Modifiers::from_bits(0x20), None);
    assert!(Modifiers::NONE.is_empty());
    assert_eq!(Modifiers::SHIFT.without(Modifiers::SHIFT), Modifiers::NONE);
}

#[test]
fn golden_vectors_input_v1() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/golden/input_v1.txt");
    let text = std::fs::read_to_string(path).expect("đọc golden/input_v1.txt");
    let mut want = std::collections::BTreeMap::new();
    for line in text
        .lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
    {
        let (k, v) = line.split_once(' ').expect("dòng `tên hex`");
        want.insert(k.to_string(), v.trim().to_string());
    }
    let got: Vec<(&str, String)> = golden_vectors()
        .into_iter()
        .map(|(n, b)| (n, hex(&b)))
        .collect();
    let mut diff = String::new();
    for (n, h) in &got {
        if want.get(*n) != Some(h) {
            diff.push_str(&format!("{n} {h}\n"));
        }
    }
    assert_eq!(want.len(), got.len(), "số vector khác:\n{diff}");
    assert!(diff.is_empty(), "lệch vector vàng input:\n{diff}");
}
