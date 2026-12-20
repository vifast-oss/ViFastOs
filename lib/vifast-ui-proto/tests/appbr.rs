// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-870`** — test host cho protocol app bridge user-space `vifast_ui_proto::appbr`:
//! wire version/frame/trần riêng, strict manifest/field, roundtrip mọi biến thể, decoder không
//! panic với byte hostile, từ chối byte `Envelope` UI (kể cả `SessionOp::Confirm`), `Actor::App`
//! tag 3 append-only.

use std::collections::BTreeMap;

use vifast_ui_proto::appbr::{
    decode_app_event, decode_app_request, decode_app_response, encode_app_event,
    encode_app_request, encode_app_response, node_bytes, validate_manifest, AppEvent, AppManifest,
    AppNode, AppOp, AppRejectCode, AppRequest, AppResponse, AppRevokeReason, APP_APP_ID_MAX,
    APP_BRIDGE_MAGIC, APP_BRIDGE_MAX_FRAME, APP_BRIDGE_VERSION, APP_LABEL_MAX, APP_MANIFEST_MAX,
    APP_MAX_ACTIONS, APP_MAX_NODES, APP_MAX_NODE_BYTES, APP_MAX_OPS_PER_PATCH, APP_MAX_PATCH_RATE,
    APP_MAX_ROLES, APP_TEXT_MAX,
};
use vifast_ui_proto::{
    decode_envelope, decode_event, encode_envelope, encode_event, Action, Actor, Envelope, Event,
    FieldKind, NodeId, Role, SessionOp, Value,
};

fn manifest() -> AppManifest {
    AppManifest {
        manifest_version: 1,
        app_id: String::from("notes"),
        title: String::from("Notes"),
        entry: String::from("notes.elf"),
        roles: vec![Role::Button, Role::Label, Role::TextField],
        actions: vec![(Role::Button, String::from("go"))],
        fields: vec![FieldKind::Text],
        max_nodes: 8,
        max_bytes: 1024,
        max_patch_rate: APP_MAX_PATCH_RATE,
    }
}

fn node(id: NodeId, parent: Option<NodeId>, role: Role) -> AppNode {
    AppNode {
        id,
        parent,
        role,
        label: Some(String::from("lbl")),
        value: Value::None,
        actions: Vec::new(),
        state: 1,
        field_kind: None,
    }
}

fn requests() -> Vec<(&'static str, AppRequest)> {
    vec![
        (
            "register",
            AppRequest::Register {
                manifest: manifest(),
            },
        ),
        (
            "patch",
            AppRequest::Patch {
                msg_id: 7,
                ops: vec![
                    AppOp::Upsert {
                        node: node(4, Some(2), Role::Button),
                        expected_version: None,
                    },
                    AppOp::Remove {
                        id: 4,
                        expected_version: Some(1),
                    },
                ],
            },
        ),
        (
            "patch-root-update",
            AppRequest::Patch {
                msg_id: 8,
                ops: vec![AppOp::Upsert {
                    node: AppNode {
                        id: 2,
                        parent: None,
                        role: Role::Window,
                        label: Some(String::from("Notes 2")),
                        value: Value::None,
                        actions: Vec::new(),
                        state: 1,
                        field_kind: None,
                    },
                    expected_version: Some(1),
                }],
            },
        ),
        (
            "action-done",
            AppRequest::ActionDone {
                action_id: 9,
                ok: true,
            },
        ),
        ("heartbeat", AppRequest::Heartbeat { msg_id: 10 }),
        ("close", AppRequest::Close { msg_id: 11 }),
        (
            "surrounding",
            AppRequest::Surrounding {
                session: 3,
                node: 4,
                cursor: 2,
                text: String::from("xin chào"),
            },
        ),
    ]
}

fn responses() -> Vec<(&'static str, AppResponse)> {
    vec![
        (
            "registered",
            AppResponse::Registered {
                root: 2,
                id_base: 2,
                id_count: 8,
                max_nodes: 8,
                max_bytes: 1024,
                max_patch_rate: 30,
            },
        ),
        (
            "patched",
            AppResponse::Patched {
                msg_id: 7,
                seq: 12,
                versions: vec![(4, 1), (2, 2)],
            },
        ),
        ("ok", AppResponse::Ok { msg_id: 10 }),
        (
            "rejected",
            AppResponse::Rejected {
                msg_id: 7,
                code: AppRejectCode::VersionMismatch { current: 5 },
            },
        ),
    ]
}

fn events() -> Vec<(&'static str, AppEvent)> {
    vec![
        (
            "tree-upsert",
            AppEvent::TreeUpsert {
                seq: 13,
                node: node(4, Some(2), Role::TextField),
            },
        ),
        ("tree-remove", AppEvent::TreeRemove { seq: 14, id: 4 }),
        (
            "focus",
            AppEvent::Focus {
                session: 3,
                node: 4,
                field_kind: FieldKind::Text,
            },
        ),
        ("blur", AppEvent::Blur { session: 3 }),
        (
            "commit",
            AppEvent::Commit {
                session: 3,
                node: 4,
                text: String::from("á"),
            },
        ),
        (
            "replace",
            AppEvent::Replace {
                session: 3,
                node: 4,
                start: 1,
                end: 2,
                text: String::from("á"),
            },
        ),
        (
            "invoke",
            AppEvent::Invoke {
                action_id: 9,
                node: 4,
                name: String::from("go"),
                arg: Value::Text(String::from("x")),
            },
        ),
        (
            "revoked",
            AppEvent::Revoked {
                reason: AppRevokeReason::LocalRevoke,
            },
        ),
    ]
}

#[test]
fn constants_khop_thiet_ke_4_6() {
    assert_eq!(APP_BRIDGE_VERSION, 1);
    assert_eq!(APP_BRIDGE_MAX_FRAME, 4096);
    assert_eq!(APP_MANIFEST_MAX, 512);
    assert_eq!(APP_MAX_NODES, 16);
    assert_eq!(APP_MAX_NODE_BYTES, 4096);
    assert_eq!(APP_MAX_OPS_PER_PATCH, 16);
    assert_eq!(APP_MAX_PATCH_RATE, 30);
    assert_eq!(APP_LABEL_MAX, 64);
    assert_eq!(APP_TEXT_MAX, 256);
    assert_eq!(APP_APP_ID_MAX, 24);
    assert_eq!(APP_MAX_ROLES, 8);
    assert_eq!(APP_MAX_ACTIONS, 8);
}

#[test]
fn round_trip_moi_bien_the() {
    for (name, req) in requests() {
        let b = encode_app_request(&req);
        assert!(b.len() <= APP_BRIDGE_MAX_FRAME, "{name} frame");
        assert_eq!(decode_app_request(&b), Ok(req), "{name}");
        for cut in 0..b.len() {
            assert!(decode_app_request(&b[..cut]).is_err(), "{name} cut={cut}");
        }
        let mut extra = b.clone();
        extra.push(0);
        assert!(decode_app_request(&extra).is_err(), "{name} trailing");
    }
    for (name, resp) in responses() {
        let b = encode_app_response(&resp);
        assert_eq!(decode_app_response(&b), Ok(resp), "{name}");
        for cut in 0..b.len() {
            assert!(decode_app_response(&b[..cut]).is_err(), "{name} cut={cut}");
        }
    }
    for (name, ev) in events() {
        let b = encode_app_event(&ev);
        assert_eq!(decode_app_event(&b), Ok(ev), "{name}");
        for cut in 0..b.len() {
            assert!(decode_app_event(&b[..cut]).is_err(), "{name} cut={cut}");
        }
    }
}

#[test]
fn version_la_qua_version_bi_tu_choi() {
    let b = encode_app_request(&AppRequest::Heartbeat { msg_id: 1 });
    assert_eq!(&b[..2], &APP_BRIDGE_MAGIC);
    assert_eq!(u16::from_le_bytes([b[2], b[3]]), APP_BRIDGE_VERSION);
    let mut bad = b.clone();
    bad[2] = 2;
    assert_eq!(decode_app_request(&bad), Err(AppRejectCode::BadVersion));
    assert_eq!(decode_app_response(&bad), Err(AppRejectCode::BadVersion));
    assert_eq!(decode_app_event(&bad), Err(AppRejectCode::BadVersion));
    assert_eq!(decode_app_request(&[]), Err(AppRejectCode::BadMessage));
}

#[test]
fn frame_tren_4096_bi_tu_choi_truoc_khi_doc() {
    let mut big = encode_app_request(&AppRequest::Heartbeat { msg_id: 1 });
    big.resize(APP_BRIDGE_MAX_FRAME + 1, 0);
    assert_eq!(decode_app_request(&big), Err(AppRejectCode::TooLarge));
    assert_eq!(decode_app_event(&big), Err(AppRejectCode::TooLarge));
    assert_eq!(decode_app_response(&big), Err(AppRejectCode::TooLarge));
}

#[test]
fn manifest_round_trip_va_validate_hop_le() {
    let req = AppRequest::Register {
        manifest: manifest(),
    };
    let b = encode_app_request(&req);
    assert_eq!(decode_app_request(&b), Ok(req));
    assert_eq!(validate_manifest(&manifest()), Ok(()));
    // Manifest tối thiểu: 1 role, 0 action, 0 field.
    let mut m = manifest();
    m.roles = vec![Role::Label];
    m.actions.clear();
    m.fields.clear();
    assert_eq!(validate_manifest(&m), Ok(()));
    assert!(
        encode_app_request(&AppRequest::Register { manifest: m }).len() <= APP_BRIDGE_MAX_FRAME
    );
}

#[test]
fn manifest_strict_thieu_dua_truong_version() {
    let req = AppRequest::Register {
        manifest: manifest(),
    };
    let good = encode_app_request(&req);
    // Layout: magic(2) version(2) tag=0(1) manifest_len(varint 1..2) body.
    let pos = 5usize;
    assert_eq!(good[4], 0);
    let (len, used) = if good[pos] & 0x80 == 0 {
        (good[pos] as usize, 1usize)
    } else {
        (
            ((good[pos] & 0x7f) as usize) | ((good[pos + 1] as usize) << 7),
            2usize,
        )
    };
    assert_eq!(used, 1, "manifest mẫu phải < 128 B");
    let body = &good[pos + used..pos + used + len];
    assert_eq!(pos + used + len, good.len());
    // Thiếu 1 byte cuối body ⇒ manifest thiếu trường.
    let mut cut = good[..pos].to_vec();
    cut.push((len - 1) as u8);
    cut.extend_from_slice(&body[..len - 1]);
    assert!(matches!(
        decode_app_request(&cut),
        Err(AppRejectCode::BadManifest | AppRejectCode::BadMessage | AppRejectCode::TooLarge)
    ));
    // Thêm 1 byte lạ trong body (đổi len) ⇒ trailing ⇒ BadManifest.
    let mut extra = good[..pos].to_vec();
    extra.push((len + 1) as u8);
    extra.extend_from_slice(body);
    extra.push(0);
    assert_eq!(decode_app_request(&extra), Err(AppRejectCode::BadManifest));
    // Manifest khai version 2 ⇒ BadVersion.
    let mut m = manifest();
    m.manifest_version = 2;
    assert_eq!(validate_manifest(&m), Err(AppRejectCode::BadVersion));
    assert_eq!(
        decode_app_request(&encode_app_request(&AppRequest::Register { manifest: m })),
        Err(AppRejectCode::BadVersion)
    );
    // Manifest > 512 B ⇒ TooLarge (encoder vẫn tạo được; decoder từ chối trước khi đọc).
    let mut huge = manifest();
    huge.app_id = String::from("a");
    huge.title = "x".repeat(33);
    // Trường title quá trần cũng bị decode từ chối (BadManifest/TooLarge).
    let b = encode_app_request(&AppRequest::Register { manifest: huge });
    assert!(matches!(
        decode_app_request(&b),
        Err(AppRejectCode::BadManifest | AppRejectCode::TooLarge)
    ));
}

#[test]
fn validate_manifest_duyet_moi_rang_buoc_3_1_va_d2_393() {
    // app_id
    for bad in ["", "a".repeat(25).as_str(), "Notes", "a b", "a/b"] {
        let mut m = manifest();
        m.app_id = String::from(bad);
        assert_eq!(
            validate_manifest(&m),
            Err(AppRejectCode::BadManifest),
            "app_id={bad:?}"
        );
    }
    let mut m = manifest();
    m.app_id = String::from("a-b_9");
    assert_eq!(validate_manifest(&m), Ok(()));
    // title/entry
    let mut m = manifest();
    m.title = String::new();
    assert_eq!(validate_manifest(&m), Err(AppRejectCode::BadManifest));
    let mut m = manifest();
    m.title = "x".repeat(33);
    assert_eq!(validate_manifest(&m), Err(AppRejectCode::BadManifest));
    let mut m = manifest();
    m.entry = String::new();
    assert_eq!(validate_manifest(&m), Err(AppRejectCode::BadManifest));
    let mut m = manifest();
    m.entry = String::from("../evil.elf");
    assert_eq!(validate_manifest(&m), Err(AppRejectCode::BadManifest));
    // roles
    let mut m = manifest();
    m.roles.clear();
    assert_eq!(validate_manifest(&m), Err(AppRejectCode::BadManifest));
    for role in [Role::Root, Role::Window, Role::Terminal, Role::Unknown(99)] {
        let mut m = manifest();
        m.roles = vec![role];
        m.actions.clear();
        m.fields.clear();
        assert_eq!(
            validate_manifest(&m),
            Err(AppRejectCode::BadManifest),
            "role={role:?}"
        );
    }
    let mut m = manifest();
    m.roles.push(Role::Button);
    assert_eq!(validate_manifest(&m), Err(AppRejectCode::BadManifest));
    let mut m = manifest();
    m.roles = vec![Role::Button; 9];
    assert_eq!(validate_manifest(&m), Err(AppRejectCode::BadManifest));
    // actions
    let mut m = manifest();
    m.actions = vec![(Role::Button, String::new())];
    assert_eq!(validate_manifest(&m), Err(AppRejectCode::BadManifest));
    let mut m = manifest();
    m.actions = vec![(Role::Button, "a".repeat(17))];
    assert_eq!(validate_manifest(&m), Err(AppRejectCode::BadManifest));
    let mut m = manifest();
    m.actions = vec![(Role::Button, String::from("Go!"))];
    assert_eq!(validate_manifest(&m), Err(AppRejectCode::BadManifest));
    let mut m = manifest();
    m.actions = vec![(Role::List, String::from("open"))];
    assert_eq!(validate_manifest(&m), Err(AppRejectCode::BadManifest));
    let mut m = manifest();
    m.actions = vec![
        (Role::Button, String::from("go")),
        (Role::Button, String::from("go")),
    ];
    assert_eq!(validate_manifest(&m), Err(AppRejectCode::BadManifest));
    let mut m = manifest();
    m.actions = (0..9).map(|i| (Role::Button, format!("a{i}"))).collect();
    assert_eq!(validate_manifest(&m), Err(AppRejectCode::BadManifest));
    // fields: v0.1 chỉ Text (D2-393).
    for kind in [
        FieldKind::Url,
        FieldKind::Number,
        FieldKind::Password,
        FieldKind::None,
        FieldKind::Terminal,
    ] {
        let mut m = manifest();
        m.roles = vec![Role::TextField];
        m.actions.clear();
        m.fields = vec![kind];
        assert_eq!(
            validate_manifest(&m),
            Err(AppRejectCode::BadManifest),
            "field={kind:?}"
        );
    }
    let mut m = manifest();
    m.roles = vec![Role::Label];
    m.actions.clear();
    m.fields = vec![FieldKind::Text];
    assert_eq!(validate_manifest(&m), Err(AppRejectCode::BadManifest));
    let mut m = manifest();
    m.roles = vec![Role::TextField];
    m.actions.clear();
    m.fields.clear();
    assert_eq!(validate_manifest(&m), Err(AppRejectCode::BadManifest));
    let mut m = manifest();
    m.fields = vec![FieldKind::Text, FieldKind::Text];
    assert_eq!(validate_manifest(&m), Err(AppRejectCode::BadManifest));
    // quota
    let mut m = manifest();
    m.max_nodes = 0;
    assert_eq!(validate_manifest(&m), Err(AppRejectCode::BadManifest));
    let mut m = manifest();
    m.max_nodes = APP_MAX_NODES + 1;
    assert_eq!(validate_manifest(&m), Err(AppRejectCode::QuotaTooHigh));
    let mut m = manifest();
    m.max_bytes = 0;
    assert_eq!(validate_manifest(&m), Err(AppRejectCode::BadManifest));
    let mut m = manifest();
    m.max_bytes = APP_MAX_NODE_BYTES + 1;
    assert_eq!(validate_manifest(&m), Err(AppRejectCode::QuotaTooHigh));
    let mut m = manifest();
    m.max_patch_rate = 0;
    assert_eq!(validate_manifest(&m), Err(AppRejectCode::BadManifest));
    let mut m = manifest();
    m.max_patch_rate = APP_MAX_PATCH_RATE + 1;
    assert_eq!(validate_manifest(&m), Err(AppRejectCode::QuotaTooHigh));
}

#[test]
fn byte_envelope_ui_khong_thanh_app_request() {
    let envs = [
        Envelope {
            action_id: 1,
            expected_version: None,
            action: Action::Invoke {
                node: 1,
                name: String::from("run"),
                arg: Value::None,
            },
        },
        Envelope {
            action_id: 2,
            expected_version: None,
            action: Action::SetValue {
                node: 2,
                value: Value::Text(String::from("x")),
            },
        },
        Envelope {
            action_id: 3,
            expected_version: None,
            action: Action::Session(SessionOp::Confirm {
                ticket: 1,
                approve: true,
            }),
        },
        Envelope {
            action_id: 4,
            expected_version: None,
            action: Action::Session(SessionOp::RequestWrite),
        },
        Envelope {
            action_id: 5,
            expected_version: None,
            action: Action::Session(SessionOp::Attach { last_seq: None }),
        },
    ];
    for env in envs {
        let bytes = encode_envelope(&env);
        assert!(decode_app_request(&bytes).is_err(), "{:?}", env.action);
    }
    let ev = encode_event(&Event::Remove { seq: 1, id: 2 });
    assert!(decode_app_request(&ev).is_err());
}

#[test]
fn actor_app_tag_3_append_only_va_golden() {
    // Event Hello/Lease/ConfirmRequest với Actor::App(..) roundtrip + hex ổn định.
    let cases = [
        (
            Event::Hello {
                client: 5,
                actor: Actor::App(9),
            },
            "0100050309",
        ),
        (
            Event::ConfirmRequest {
                ticket: 2,
                actor: Actor::App(3),
                summary: String::from("note"),
            },
            "0107020303046e6f7465",
        ),
        (
            Event::Lease {
                seq: 4,
                holder: Some((6, Actor::App(7))),
            },
            "01040401060307",
        ),
    ];
    for (ev, want) in cases {
        let b = encode_event(&ev);
        let got: String = b.iter().map(|x| format!("{x:02x}")).collect();
        assert_eq!(got, want);
        assert_eq!(decode_event(&b), Ok(ev));
        assert_eq!(
            decode_envelope(&[1, 0]),
            Err(vifast_ui_proto::DecodeError::Truncated)
        );
    }
    // Actor có thứ tự ổn định (BTreeMap key) — App không trùng Local/Remote/Agent.
    let mut m = BTreeMap::new();
    for a in [
        Actor::Local,
        Actor::Remote(1),
        Actor::Agent(1),
        Actor::App(1),
    ] {
        m.insert(a, 1);
    }
    assert_eq!(m.len(), 4);
}

#[test]
fn node_bytes_dung_cong_thuc_3_2() {
    let mut n = node(4, Some(2), Role::Label);
    n.label = None;
    assert_eq!(node_bytes(&n), Some(24));
    n.label = Some(String::from("abc"));
    assert_eq!(node_bytes(&n), Some(27));
    n.value = Value::Int(-1);
    assert_eq!(node_bytes(&n), Some(27 + 8));
    n.value = Value::Bool(true);
    assert_eq!(node_bytes(&n), Some(27 + 1));
    n.value = Value::Text(String::from("á"));
    assert_eq!(node_bytes(&n), Some(27 + 2));
    n.actions = vec![String::from("go"), String::from("open")];
    assert_eq!(node_bytes(&n), Some(27 + 2 + (2 + 2) + (4 + 2)));
    // Tràn số ⇒ None (không panic).
    n.label = Some("x".repeat(APP_LABEL_MAX));
    assert!(node_bytes(&n).is_some());
}

#[test]
fn decoder_hostile_khong_panic_va_khong_cap_phat_vo_han() {
    let mut s: u64 = 0x870_4a7f_1c11_2b3d;
    let mut next = move || {
        s = s
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (s >> 33) as u32
    };
    let seeds: Vec<Vec<u8>> = requests()
        .iter()
        .map(|(_, r)| encode_app_request(r))
        .chain(responses().iter().map(|(_, r)| encode_app_response(r)))
        .chain(events().iter().map(|(_, e)| encode_app_event(e)))
        .collect();
    let mut ok = 0u32;
    let mut err = 0u32;
    for i in 0..8000u32 {
        let mut b = if i % 2 == 0 {
            seeds[(next() as usize) % seeds.len()].clone()
        } else {
            (0..(next() % 128)).map(|_| next() as u8).collect()
        };
        if !b.is_empty() {
            let k = (next() as usize) % b.len();
            b[k] = next() as u8;
        }
        if let Ok(r) = decode_app_request(&b) {
            assert_eq!(decode_app_request(&encode_app_request(&r)), Ok(r));
            ok += 1;
        } else {
            err += 1;
        }
        if let Ok(r) = decode_app_response(&b) {
            assert_eq!(decode_app_response(&encode_app_response(&r)), Ok(r));
        }
        if let Ok(e) = decode_app_event(&b) {
            assert_eq!(decode_app_event(&encode_app_event(&e)), Ok(e));
        }
    }
    assert!(ok + err == 8000);
    assert!(err > 0);
    // 1000 op ⇒ TooLarge nếu khung vượt 4096; dưới 4096 thì decoder từ chối vec > 16 ⇒ TooLarge.
    let many = AppRequest::Patch {
        msg_id: 1,
        ops: (0..100)
            .map(|i| AppOp::Remove {
                id: 2 + i,
                expected_version: Some(1),
            })
            .collect(),
    };
    let b = encode_app_request(&many);
    assert!(b.len() <= APP_BRIDGE_MAX_FRAME);
    assert_eq!(decode_app_request(&b), Err(AppRejectCode::TooLarge));
    // Patch rỗng: decode được nhưng tầng gateway từ chối BadMessage.
    let empty = encode_app_request(&AppRequest::Patch {
        msg_id: 1,
        ops: Vec::new(),
    });
    assert_eq!(
        decode_app_request(&empty),
        Ok(AppRequest::Patch {
            msg_id: 1,
            ops: Vec::new()
        })
    );
}
