// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-870`** — host test phạm vi subtree app: node ngoài subtree/parent hệ thống/sibling bị
//! từ chối trước khi áp cây; quota node/byte/rate/field kind/role/action/version; atomic; audit
//! Actor::App; hai app (test nâng `APP_MAX_INSTANCES` nội bộ) không chạm nhau; `Actor::App` không
//! phải client.

mod support;

use support::*;
use vifast_gateway_core::{AppRejectCode as Code, AuditOutcome, Decision, Policy};
use vifast_ui_proto::appbr::{AppOp, AppRevokeReason};
use vifast_ui_proto::{Action, Actor, Envelope, Event, FieldKind, Role, SessionOp, Value};

fn patch(
    g: &mut G,
    channel: u32,
    msg_id: u64,
    ops: Vec<AppOp>,
) -> (
    Result<vifast_gateway_core::AppPatched, Code>,
    Vec<vifast_gateway_core::Delivery>,
) {
    g.app_patch(channel, msg_id, ops)
}

#[test]
fn manifest_bad_khong_cap_instance_va_dong_kenh() {
    let mut g = gw();
    let seq0 = g.seq();
    let nodes0 = g.tree().len();
    let mut bad = manifest();
    bad.app_id = String::new();
    let (res, _) = g.app_register(10, bad);
    assert_eq!(res, Err(Code::BadManifest));
    assert_eq!(g.seq(), seq0);
    assert_eq!(g.tree().len(), nodes0);
    assert_eq!(g.app_live(), 0);
    let a = last_audit(&g);
    assert_eq!(a.actor, Actor::App(0));
    assert_eq!(a.outcome, AuditOutcome::Rejected("app_bad_manifest"));
    assert_eq!(last_reject_code(&g), Some("app_bad_manifest"));
    // Kênh lỗi bị đóng (fail-closed §4.1): Register lại cùng kênh không mở được.
    let (res, _) = g.app_register(10, manifest());
    assert_eq!(res, Err(Code::NotRegistered));
    assert_eq!(g.app_live(), 0);
    // Kênh mới: vẫn Register được.
    let (ok, _) = g.app_register(11, manifest());
    assert!(ok.is_ok());
    assert_eq!(g.app_live(), 1);
    // QuotaTooHigh cũng từ chối + audit đúng mã.
    let mut q = manifest();
    q.max_nodes = 17;
    let (res, _) = g.app_register(12, q);
    assert_eq!(res, Err(Code::QuotaTooHigh));
    assert_eq!(last_reject_code(&g), Some("app_quota_too_high"));
}

#[test]
fn cross_subtree_upsert_remove_parent_bi_chan_truoc_khi_ap() {
    let mut g = gw();
    let grant = register(&mut g, 1).0;
    let base = grant.id_base;
    let count = grant.id_count;
    let sys_root = g.tree().root();
    let sys_win = g.backend().window;
    let sys_list = g.backend().list;
    assert!(base > sys_list);
    // Node hợp lệ duy nhất trong subtree: root -> base+1.
    let (res, _) = patch(&mut g, 1, 1, vec![upsert_new(base + 1, base, Role::Button)]);
    assert!(res.is_ok());
    let seq_ok = g.seq();
    let ver_root = g.tree().get(base).unwrap().version;
    let ver_child = g.tree().get(base + 1).unwrap().version;

    let cases: Vec<(Vec<AppOp>, Code)> = vec![
        // Upsert node hệ thống (id ngoài block).
        (
            vec![AppOp::Upsert {
                node: node(sys_win, None, Role::Window),
                expected_version: Some(1),
            }],
            Code::OutOfScope,
        ),
        (
            vec![AppOp::Remove {
                id: sys_list,
                expected_version: Some(1),
            }],
            Code::OutOfScope,
        ),
        // Id trong block nhưng ngoài [base, base+count).
        (
            vec![AppOp::Upsert {
                node: node(base + count, Some(base), Role::Label),
                expected_version: None,
            }],
            Code::OutOfScope,
        ),
        (
            vec![AppOp::Remove {
                id: base + count,
                expected_version: Some(1),
            }],
            Code::OutOfScope,
        ),
        // Parent ngoài subtree: root hệ thống / window hệ thống.
        (
            vec![upsert_new(base + 2, sys_root, Role::Label)],
            Code::OutOfScope,
        ),
        (
            vec![upsert_new(base + 2, sys_win, Role::Label)],
            Code::OutOfScope,
        ),
        // Root: không Remove, không đổi parent/role; đổi label hợp lệ.
        (
            vec![AppOp::Remove {
                id: base,
                expected_version: Some(ver_root),
            }],
            Code::Forbidden,
        ),
        (
            vec![AppOp::Upsert {
                node: vifast_ui_proto::appbr::AppNode {
                    parent: Some(sys_root),
                    ..node(base, None, Role::Window)
                },
                expected_version: Some(ver_root),
            }],
            Code::Forbidden,
        ),
        (
            vec![AppOp::Upsert {
                node: node(base, None, Role::Button),
                expected_version: Some(ver_root),
            }],
            Code::Forbidden,
        ),
        // Re-parent node hiện có sang node khác (kể cả cùng subtree).
        (
            vec![
                upsert_new(base + 2, base + 1, Role::Label),
                AppOp::Upsert {
                    node: node(base + 2, Some(base), Role::Label),
                    expected_version: Some(1),
                },
            ],
            Code::Forbidden,
        ),
        // Role/action ngoài manifest.
        (
            vec![upsert_new(base + 3, base, Role::Window)],
            Code::Forbidden,
        ),
        (
            vec![upsert_new(base + 3, base, Role::Terminal)],
            Code::Forbidden,
        ),
        (
            vec![upsert_new(base + 3, base, Role::Group)],
            Code::Forbidden,
        ),
        (
            vec![AppOp::Upsert {
                node: vifast_ui_proto::appbr::AppNode {
                    actions: vec![String::from("open")],
                    ..node(base + 3, Some(base), Role::Button)
                },
                expected_version: None,
            }],
            Code::Forbidden,
        ),
        // Parent không tồn tại (id trong block nhưng chưa tạo/xoá).
        (
            vec![upsert_new(base + 3, base + 5, Role::Label)],
            Code::UnknownNode,
        ),
        // Id ≤ high-water (đã dùng) / root không được tạo lại.
        (
            vec![AppOp::Upsert {
                node: node(base + 1, Some(base), Role::Label),
                expected_version: None,
            }],
            Code::VersionMismatch { current: ver_child },
        ),
    ];
    for (i, (ops, want)) in cases.into_iter().enumerate() {
        let (res, _) = patch(&mut g, 1, 100 + i as u64, ops);
        assert_eq!(res, Err(want), "case {i}");
        assert_eq!(g.seq(), seq_ok, "case {i}: reject không đổi seq");
        assert_eq!(g.tree().get(base).unwrap().version, ver_root, "case {i}");
        assert_eq!(
            g.tree().get(base + 1).unwrap().version,
            ver_child,
            "case {i}"
        );
        assert_eq!(
            g.tree().get(sys_list).unwrap().label.as_deref(),
            Some("Files list")
        );
        assert_eq!(
            g.tree().get(sys_win).unwrap().label.as_deref(),
            Some("Files")
        );
        assert_eq!(g.tree().check_invariants(), Ok(()), "case {i}");
        let a = last_audit(&g);
        assert_eq!(a.actor, Actor::App(grant.instance), "case {i}: audit actor");
        assert!(
            matches!(a.outcome, AuditOutcome::Rejected(c) if c.starts_with("app_")),
            "case {i}: audit code"
        );
    }
    // Sau mọi reject: subtree vẫn đúng root + base+1.
    let ids: Vec<u32> = g
        .tree()
        .iter()
        .filter(|n| n.id >= base && n.id < base + count)
        .map(|n| n.id)
        .collect();
    assert_eq!(ids, vec![base, base + 1]);
    // Root update hợp lệ (label) vẫn qua.
    let (res, out) = patch(
        &mut g,
        1,
        50,
        vec![AppOp::Upsert {
            node: vifast_ui_proto::appbr::AppNode {
                label: Some(String::from("Notes 2")),
                ..node(base, None, Role::Window)
            },
            expected_version: Some(ver_root),
        }],
    );
    let p = res.expect("root update hợp lệ");
    assert!(
        out.is_empty(),
        "chưa client nào attach ⇒ chỉ app nhận echo, không delivery client"
    );
    assert_eq!(p.versions, vec![(base, ver_root + 1)]);
    assert_eq!(
        g.tree().get(base).unwrap().label.as_deref(),
        Some("Notes 2")
    );
    assert_eq!(g.tree().check_invariants(), Ok(()));
}

#[test]
fn patch_atomic_mot_op_loi_khong_ap_phan_nao() {
    let mut g = gw();
    let grant = register(&mut g, 1).0;
    let base = grant.id_base;
    let sys_root = g.tree().root();
    let (res, _) = patch(&mut g, 1, 1, vec![upsert_new(base + 1, base, Role::Button)]);
    assert!(res.is_ok());
    let seq0 = g.seq();
    let v_before: Vec<(u32, u64)> = g.tree().iter().map(|n| (n.id, n.version)).collect();
    let ops = vec![
        upsert_new(base + 2, base, Role::Label),
        upsert_new(base + 3, sys_root, Role::Label), // lỗi: parent ngoài subtree
        AppOp::Upsert {
            node: node(base + 1, Some(base), Role::Button),
            expected_version: Some(1),
        },
    ];
    let (res, _) = patch(&mut g, 1, 2, ops);
    assert_eq!(res, Err(Code::OutOfScope));
    assert_eq!(g.seq(), seq0);
    let after: Vec<(u32, u64)> = g.tree().iter().map(|n| (n.id, n.version)).collect();
    assert_eq!(after, v_before, "không version nào đổi khi reject");
    assert!(g.tree().get(base + 2).is_none());
    assert!(g.tree().get(base + 3).is_none());
    assert_eq!(g.tree().check_invariants(), Ok(()));
    // Strict ordering: new node id phải tăng > high-water.
    let (res, _) = patch(
        &mut g,
        1,
        3,
        vec![upsert_new(base + 5, base + 1, Role::Label)],
    );
    assert!(res.is_ok());
    let (res, _) = patch(&mut g, 1, 4, vec![upsert_new(base + 4, base, Role::Label)]);
    assert_eq!(res, Err(Code::Forbidden));
    // Parent mới trong cùng patch (khai trước) hợp lệ.
    let (res, _) = patch(
        &mut g,
        1,
        5,
        vec![
            upsert_new(base + 6, base, Role::Button),
            upsert_new(base + 7, base + 6, Role::Label),
        ],
    );
    assert!(res.is_ok());
    assert_eq!(g.tree().get(base + 7).unwrap().parent, Some(base + 6));
    assert_eq!(g.tree().check_invariants(), Ok(()));
}

#[test]
fn quota_nodes_va_bytes_tu_choi_toan_bo() {
    let mut g = gw();
    let mut m = manifest();
    m.max_nodes = 3; // root + 2 node con
    let grant = g.app_register(1, m).0.expect("register");
    assert_eq!(grant.max_nodes, 3);
    let base = grant.id_base;
    let (res, _) = patch(&mut g, 1, 1, vec![upsert_new(base + 1, base, Role::Label)]);
    assert!(res.is_ok());
    let (res, _) = patch(&mut g, 1, 2, vec![upsert_new(base + 2, base, Role::Label)]);
    assert!(res.is_ok());
    let seq0 = g.seq();
    // Node thứ 4 (N+1) ⇒ QuotaNodes; kể cả khi cùng patch có op hợp lệ khác.
    let (res, _) = patch(
        &mut g,
        1,
        3,
        vec![
            AppOp::Upsert {
                node: node(base + 1, Some(base), Role::Label),
                expected_version: Some(1),
            },
            upsert_new(base + 3, base, Role::Label),
        ],
    );
    assert_eq!(res, Err(Code::QuotaNodes));
    assert_eq!(g.seq(), seq0);
    assert_eq!(g.tree().get(base + 1).unwrap().version, 1);
    assert!(g.tree().get(base + 3).is_none());
    assert_eq!(last_reject_code(&g), Some("app_quota_nodes"));
    // Xoá 1 node giải phóng quota ⇒ tạo lại được.
    let (res, _) = patch(&mut g, 1, 4, vec![remove_versioned(base + 2, 1)]);
    assert!(res.is_ok());
    let (res, _) = patch(&mut g, 1, 5, vec![upsert_new(base + 3, base, Role::Label)]);
    assert!(res.is_ok());
    assert_eq!(g.tree().check_invariants(), Ok(()));

    // Quota bytes: root "Notes" = 24+5=29; node label "abc" = 27.
    let mut g = gw();
    let mut m = manifest();
    m.max_bytes = 29 + 27;
    m.max_nodes = 4;
    let grant = g.app_register(1, m).0.expect("register bytes");
    let base = grant.id_base;
    let mk = |id: u32, label: &str| AppOp::Upsert {
        node: vifast_ui_proto::appbr::AppNode {
            label: Some(String::from(label)),
            ..node(id, Some(base), Role::Label)
        },
        expected_version: None,
    };
    // Biên đúng: 29 + 27 = 56.
    let (res, _) = patch(&mut g, 1, 1, vec![mk(base + 1, "abc")]);
    assert!(res.is_ok());
    // Thêm 1 node 25 B (label 1 B) ⇒ vượt 56.
    let (res, _) = patch(&mut g, 1, 2, vec![mk(base + 2, "x")]);
    assert_eq!(res, Err(Code::QuotaBytes));
    assert!(g.tree().get(base + 2).is_none());
    // Update làm tăng byte vượt trần (label 64 B thay 3 B) ⇒ QuotaBytes.
    let (res, _) = patch(
        &mut g,
        1,
        3,
        vec![AppOp::Upsert {
            node: vifast_ui_proto::appbr::AppNode {
                label: Some("y".repeat(64)),
                ..node(base + 1, Some(base), Role::Label)
            },
            expected_version: Some(1),
        }],
    );
    assert_eq!(res, Err(Code::QuotaBytes));
    assert_eq!(
        g.tree().get(base + 1).unwrap().label.as_deref(),
        Some("abc")
    );
    // Xoá node ⇒ giải phóng; value Text/Int/Bool/None đúng công thức.
    let (res, _) = patch(&mut g, 1, 4, vec![remove_versioned(base + 1, 1)]);
    assert!(res.is_ok());
    let mut with_text = vifast_ui_proto::appbr::AppNode {
        label: Some(String::from("x")),
        value: Value::Text(String::from("á")), // 2 B UTF-8
        ..node(base + 2, Some(base), Role::Label)
    };
    with_text.actions = Vec::new();
    let (res, _) = patch(
        &mut g,
        1,
        5,
        vec![AppOp::Upsert {
            node: with_text,
            expected_version: None,
        }],
    );
    // 29 + (24+1+2) = 56 đúng biên.
    assert!(res.is_ok());
    assert_eq!(g.tree().check_invariants(), Ok(()));
}

#[test]
fn truong_qua_tran_va_action_khong_khai_bi_tu_choi() {
    let mut g = gw();
    let grant = register(&mut g, 1).0;
    let base = grant.id_base;
    let mk = |n: vifast_ui_proto::appbr::AppNode| AppOp::Upsert {
        node: n,
        expected_version: None,
    };
    let cases: Vec<(AppOp, Code)> = vec![
        (
            mk(vifast_ui_proto::appbr::AppNode {
                label: Some("x".repeat(65)),
                ..node(base + 1, Some(base), Role::Label)
            }),
            Code::TooLarge,
        ),
        (
            mk(vifast_ui_proto::appbr::AppNode {
                value: Value::Text("x".repeat(257)),
                ..node(base + 1, Some(base), Role::Label)
            }),
            Code::TooLarge,
        ),
        (
            mk(vifast_ui_proto::appbr::AppNode {
                actions: (0..9).map(|_| String::from("go")).collect(),
                ..node(base + 1, Some(base), Role::Button)
            }),
            Code::TooLarge,
        ),
        (
            mk(vifast_ui_proto::appbr::AppNode {
                actions: vec![String::from("go"); 2],
                ..node(base + 1, Some(base), Role::Button)
            }),
            Code::BadMessage,
        ),
        (
            mk(vifast_ui_proto::appbr::AppNode {
                actions: vec![String::from("open")],
                ..node(base + 1, Some(base), Role::Button)
            }),
            Code::Forbidden,
        ),
        (
            mk(vifast_ui_proto::appbr::AppNode {
                actions: vec![String::from("go")],
                ..node(base + 1, Some(base), Role::Label)
            }),
            Code::Forbidden,
        ),
    ];
    for (i, (op, want)) in cases.into_iter().enumerate() {
        let (res, _) = patch(&mut g, 1, 10 + i as u64, vec![op]);
        assert_eq!(res, Err(want), "case {i}");
    }
    assert!(g.tree().get(base + 1).is_none());
    // Action hợp lệ trên Button.
    let (res, _) = patch(
        &mut g,
        1,
        20,
        vec![mk(vifast_ui_proto::appbr::AppNode {
            actions: vec![String::from("go")],
            ..node(base + 1, Some(base), Role::Button)
        })],
    );
    assert!(res.is_ok());
    assert_eq!(
        g.tree().get(base + 1).unwrap().actions,
        vec![String::from("go")]
    );
}

#[test]
fn field_kind_va_role_va_version_bat_bien() {
    let mut g = gw();
    let grant = register(&mut g, 1).0;
    let base = grant.id_base;
    let tf = base + 1;
    let mk_tf = |id: u32, kind: Option<FieldKind>| AppOp::Upsert {
        node: vifast_ui_proto::appbr::AppNode {
            field_kind: kind,
            ..node(id, Some(base), Role::TextField)
        },
        expected_version: None,
    };
    // TextField thiếu kind ⇒ BadMessage; kind Password/Url/Number không khai ⇒ Forbidden.
    let (res, _) = patch(&mut g, 1, 1, vec![mk_tf(tf, None)]);
    assert_eq!(res, Err(Code::BadMessage));
    for k in [
        FieldKind::Password,
        FieldKind::Url,
        FieldKind::Number,
        FieldKind::None,
        FieldKind::Editor,
    ] {
        let (res, _) = patch(&mut g, 1, 2, vec![mk_tf(tf, Some(k))]);
        assert_eq!(res, Err(Code::Forbidden), "kind={k:?}");
    }
    // Non-TextField mang field kind ⇒ BadMessage.
    let (res, _) = patch(
        &mut g,
        1,
        3,
        vec![AppOp::Upsert {
            node: vifast_ui_proto::appbr::AppNode {
                field_kind: Some(FieldKind::Text),
                ..node(base + 2, Some(base), Role::Label)
            },
            expected_version: None,
        }],
    );
    assert_eq!(res, Err(Code::BadMessage));
    // TextField kind Text ⇒ OK.
    let (res, _) = patch(&mut g, 1, 4, vec![mk_tf(tf, Some(FieldKind::Text))]);
    let p = res.expect("TextField Text hợp lệ");
    assert_eq!(p.versions, vec![(tf, 1), (base, 2)]);
    // Đổi kind node hiện có ⇒ Forbidden; cập nhật giữ kind ⇒ OK, version +1.
    let upd = |kind: Option<FieldKind>, ev: u64| AppOp::Upsert {
        node: vifast_ui_proto::appbr::AppNode {
            field_kind: kind,
            label: Some(String::from("Đổi")),
            ..node(tf, Some(base), Role::TextField)
        },
        expected_version: Some(ev),
    };
    let (res, _) = patch(&mut g, 1, 5, vec![upd(Some(FieldKind::Password), 1)]);
    assert_eq!(res, Err(Code::Forbidden));
    let (res, _) = patch(&mut g, 1, 6, vec![upd(None, 1)]);
    assert_eq!(res, Err(Code::BadMessage));
    let (res, _) = patch(&mut g, 1, 7, vec![upd(Some(FieldKind::Text), 1)]);
    assert!(res.is_ok());
    assert_eq!(g.tree().get(tf).unwrap().version, 2);
    // expected_version sai/None ⇒ VersionMismatch{current}; Remove None ⇒ VersionMismatch.
    let (res, _) = patch(&mut g, 1, 8, vec![upd(Some(FieldKind::Text), 1)]);
    assert_eq!(res, Err(Code::VersionMismatch { current: 2 }));
    let (res, _) = patch(&mut g, 1, 9, vec![upd(Some(FieldKind::Text), 99)]);
    assert_eq!(res, Err(Code::VersionMismatch { current: 2 }));
    let (res, _) = patch(
        &mut g,
        1,
        10,
        vec![AppOp::Upsert {
            node: vifast_ui_proto::appbr::AppNode {
                field_kind: Some(FieldKind::Text),
                ..node(tf, Some(base), Role::TextField)
            },
            expected_version: None,
        }],
    );
    assert_eq!(res, Err(Code::VersionMismatch { current: 2 }));
    let (res, _) = patch(
        &mut g,
        1,
        11,
        vec![AppOp::Remove {
            id: tf,
            expected_version: None,
        }],
    );
    assert_eq!(res, Err(Code::VersionMismatch { current: 2 }));
    let (res, _) = patch(
        &mut g,
        1,
        12,
        vec![AppOp::Upsert {
            node: vifast_ui_proto::appbr::AppNode {
                field_kind: None,
                ..node(tf, Some(base), Role::Label)
            },
            expected_version: Some(2),
        }],
    );
    assert_eq!(res, Err(Code::Forbidden), "đổi role hiện có bị chặn");
    assert_eq!(g.tree().get(tf).unwrap().role, Role::TextField);
}

#[test]
fn rate_limit_theo_instance_va_cua_so_reset() {
    let mut g = gw();
    let mut m = manifest();
    m.max_patch_rate = 2;
    let grant = g.app_register(1, m).0.expect("register");
    let base = grant.id_base;
    let (res, _) = patch(&mut g, 1, 1, vec![upsert_new(base + 1, base, Role::Label)]);
    assert!(res.is_ok());
    // Patch lỗi ngữ nghĩa vẫn tính vào rate (kiểm rate trước validate).
    let (res, _) = patch(
        &mut g,
        1,
        2,
        vec![upsert_new(base + 2, base, Role::Terminal)],
    );
    assert_eq!(res, Err(Code::Forbidden));
    // Đã đủ 2 patch trong cửa sổ ⇒ patch kế bị RateLimited kể cả ops hợp lệ.
    let seq0 = g.seq();
    let (res, _) = patch(&mut g, 1, 3, vec![upsert_new(base + 2, base, Role::Label)]);
    assert_eq!(res, Err(Code::RateLimited));
    assert_eq!(last_reject_code(&g), Some("app_rate_limited"));
    assert_eq!(g.seq(), seq0);
    assert!(g.tree().get(base + 2).is_none());
    // Rate-limited không chiếm op: patch mới vẫn bị chặn tới hết cửa sổ.
    let (res, _) = patch(&mut g, 1, 4, vec![upsert_new(base + 2, base, Role::Label)]);
    assert_eq!(res, Err(Code::RateLimited));
    // Chưa đủ 120 tick từ đầu cửa sổ: heartbeat giữ app sống (50 tick/lần), patch vẫn bị chặn.
    let _ticks = g.tick(40);
    assert_eq!(g.app_heartbeat(1, 40), Ok(()));
    let _ticks = g.tick(80);
    assert_eq!(g.app_heartbeat(1, 41), Ok(()));
    let _ticks = g.tick(119);
    let (res, _) = patch(&mut g, 1, 5, vec![upsert_new(base + 2, base, Role::Label)]);
    assert_eq!(res, Err(Code::RateLimited));
    // +120 tick (tick 120) ⇒ reset cửa sổ; app còn sống (last_seen 80).
    let _ticks = g.tick(120);
    let (res, _) = patch(&mut g, 1, 6, vec![upsert_new(base + 2, base, Role::Label)]);
    assert!(res.is_ok());
    // Patch rỗng / quá 16 ops bị từ chối hình thức trước rate (không chiếm op).
    let (res, _) = patch(&mut g, 1, 7, Vec::new());
    assert_eq!(res, Err(Code::BadMessage));
    let many: Vec<AppOp> = (0..17)
        .map(|i| upsert_new(base + 3 + i, base, Role::Label))
        .collect();
    let (res, _) = patch(&mut g, 1, 8, many);
    assert_eq!(res, Err(Code::TooLarge));
    // Cửa sổ kế (240 = 120 + 120): heartbeat giữ app sống rồi patch mới được nhận.
    let _ticks = g.tick(160);
    assert_eq!(g.app_heartbeat(1, 42), Ok(()));
    let _ticks = g.tick(200);
    assert_eq!(g.app_heartbeat(1, 43), Ok(()));
    let _ticks = g.tick(230);
    assert_eq!(g.app_heartbeat(1, 44), Ok(()));
    let _ticks = g.tick(240);
    let (res, _) = patch(&mut g, 1, 9, vec![upsert_new(base + 3, base, Role::Label)]);
    assert!(res.is_ok());
}

#[test]
fn hai_app_khong_cham_nhau_va_app_id_trung_bi_tu_choi() {
    let mut g = gw();
    g.set_app_max_instances(3);
    let a = register(&mut g, 1).0;
    let mut mb = manifest();
    mb.app_id = String::from("other");
    let b = g.app_register(2, mb).0.expect("app B");
    assert_eq!(a.instance, 1);
    assert_eq!(b.instance, 2);
    assert!(b.id_base >= a.id_base + a.id_count, "block rời nhau");
    // app_id trùng instance sống ⇒ BadManifest (còn slot), kênh bị đóng.
    let mut dup = manifest();
    dup.app_id = String::from("notes");
    let (res, _) = g.app_register(3, dup);
    assert_eq!(res, Err(Code::BadManifest));
    assert_eq!(last_reject_code(&g), Some("app_bad_manifest"));
    let (res, _) = g.app_register(3, manifest());
    assert_eq!(res, Err(Code::NotRegistered), "kênh lỗi đã đóng");
    // App C (app_id mới) nhận block kế; chạm đủ 3 slot.
    let mut mc = manifest();
    mc.app_id = String::from("third");
    let c = g.app_register(4, mc).0.expect("app C");
    assert_eq!(c.instance, 3);
    assert!(c.id_base >= b.id_base + b.id_count);
    let mut md = manifest();
    md.app_id = String::from("fourth");
    let (res, _) = g.app_register(5, md);
    assert_eq!(res, Err(Code::Busy));
    let (res, _) = patch(
        &mut g,
        1,
        1,
        vec![upsert_new(a.id_base + 1, a.id_base, Role::Label)],
    );
    assert!(res.is_ok());
    let _ = g.take_app_events(1); // xả echo của A trước khi B thử chạm
    let seq_a = g.seq();
    let ver_a = g.tree().get(a.id_base + 1).unwrap().version;
    // B tác động node/block của A ⇒ OutOfScope; không đổi cây/seq; audit actor App(2); A không nhận event.
    let cases = vec![
        AppOp::Upsert {
            node: node(a.id_base + 1, Some(a.id_base), Role::Label),
            expected_version: Some(ver_a),
        },
        AppOp::Remove {
            id: a.id_base + 1,
            expected_version: Some(ver_a),
        },
        AppOp::Remove {
            id: a.id_base,
            expected_version: Some(1),
        },
        upsert_new(b.id_base + 1, a.id_base, Role::Label),
    ];
    for (i, op) in cases.into_iter().enumerate() {
        let (res, out) = patch(&mut g, 2, 10 + i as u64, vec![op]);
        assert_eq!(res, Err(Code::OutOfScope), "case {i}");
        assert_eq!(g.seq(), seq_a);
        assert!(out.is_empty());
        let au = last_audit(&g);
        assert_eq!(au.actor, Actor::App(2));
        assert_eq!(au.outcome, AuditOutcome::Rejected("app_out_of_scope"));
    }
    assert_eq!(g.tree().get(a.id_base + 1).unwrap().version, ver_a);
    assert!(g.take_app_events(1).is_empty());
    // A revoke (Policy) ⇒ chỉ subtree A gỡ; B/C còn nguyên; audit actor A.
    let (res, _) = g.app_revoke(1, AppRevokeReason::Policy);
    assert!(res.is_ok());
    assert!(g.tree().get(a.id_base).is_none());
    assert!(g.tree().get(a.id_base + 1).is_none());
    assert!(g.tree().get(b.id_base).is_some());
    assert!(g.tree().get(c.id_base).is_some());
    assert_eq!(g.app_live(), 2);
    // B patch tiếp bình thường.
    let (res, _) = patch(
        &mut g,
        2,
        20,
        vec![upsert_new(b.id_base + 1, b.id_base, Role::Label)],
    );
    assert!(res.is_ok());
    assert_eq!(g.tree().check_invariants(), Ok(()));
}

#[test]
fn actor_app_khong_phai_client_va_policy_deny() {
    let mut g = gw();
    // Policy: Actor::App không có quyền gì.
    let p = Policy::new(120);
    for role in [Role::Window, Role::Button, Role::TextField, Role::Terminal] {
        for action in [
            Action::Invoke {
                node: 1,
                name: String::from("delete"),
                arg: Value::None,
            },
            Action::Invoke {
                node: 1,
                name: String::from("run"),
                arg: Value::None,
            },
            Action::SetValue {
                node: 1,
                value: Value::Text(String::from("x")),
            },
        ] {
            assert_eq!(
                p.evaluate(Actor::App(1), role, &action),
                Decision::Deny,
                "{role:?} {action:?}"
            );
        }
    }
    assert!(!p.can_resize(Actor::App(1)));
    assert!(!p.can_request_write(Actor::App(1)));
    let scope = p.scope_for(Actor::App(1));
    assert!(!scope.can_write);
    assert!(!scope.allow_all_non_destructive);
    assert!(scope.allowed_actions.is_empty());
    // Không có client Actor::App: mọi Envelope (kể cả Attach/RequestWrite/Confirm) bị từ chối.
    let (c, _) = g.connect(Actor::App(1));
    let seq0 = g.seq();
    let actions = [
        Action::Session(SessionOp::Attach { last_seq: None }),
        Action::Session(SessionOp::RequestWrite),
        Action::Session(SessionOp::Confirm {
            ticket: 1,
            approve: true,
        }),
        Action::Invoke {
            node: g.backend().terminal,
            name: String::from("run"),
            arg: Value::None,
        },
        Action::SetValue {
            node: g.backend().window,
            value: Value::Text(String::from("x")),
        },
    ];
    for (i, action) in actions.into_iter().enumerate() {
        let out = g.handle_envelope(
            c,
            Envelope {
                action_id: 1 + i as u64,
                expected_version: None,
                action,
            },
        );
        assert!(
            out.iter()
                .any(|d| d.client == c && matches!(d.event, Event::Rejected { .. })),
            "case {i}"
        );
        assert!(
            !out.iter().any(|d| matches!(d.event, Event::Ack { .. })),
            "case {i}"
        );
        let a = last_audit(&g);
        assert_eq!(a.actor, Actor::App(1));
        assert_eq!(a.outcome, AuditOutcome::Rejected("app_forbidden"));
        assert_eq!(g.seq(), seq0);
        assert_eq!(g.lease_holder(), None);
    }
    let ev = g.handle_resize(c, 50, None, 80, 24);
    assert!(matches!(ev, Some(Event::Rejected { .. })));
    assert_eq!(g.lease_holder(), None);
    assert_eq!(g.tree().check_invariants(), Ok(()));
}
