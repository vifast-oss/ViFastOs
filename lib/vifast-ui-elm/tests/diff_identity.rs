// SPDX-License-Identifier: MIT OR Apache-2.0
//! KT-871 — host test đỏ-trước cho keyed diff: `NodeId` ổn định theo key ngữ nghĩa, chỉ `Upsert`
//! node đổi, thứ tự/key đổi đúng, không bao giờ phát `Snapshot` toàn cây mỗi frame.

use vifast_ui_elm::{
    chunk_ops, state, DiffError, Elem, IdBlock, Op, Renderer, Role, Value, APP_MAX_NODES,
    APP_MAX_OPS_PER_PATCH,
};
use vifast_ui_proto::{Event, Node, NodeId};

fn label(key: &str, text: &str) -> Elem {
    Elem::new(key, Role::Label).label(text)
}

fn window(children: Vec<Elem>) -> Elem {
    Elem::new("win", Role::Window).children(children)
}

fn upsert(op: &Op) -> (&Node, Option<u64>) {
    match op {
        Op::Upsert {
            node,
            expected_version,
        } => (node, *expected_version),
        Op::Remove { id, .. } => panic!("mong Upsert nhưng gặp Remove id={id}"),
    }
}

fn remove(op: &Op) -> (NodeId, Option<u64>) {
    match op {
        Op::Remove {
            id,
            expected_version,
        } => (*id, *expected_version),
        Op::Upsert { node, .. } => panic!("mong Remove nhưng gặp Upsert id={}", node.id),
    }
}

/// Chuyển op của SDK sang `Event` của protocol (như gateway sẽ phát) để khẳng định SDK **không**
/// có đường nào phát `Event::Snapshot` toàn cây.
fn op_to_event(seq: u64, op: &Op) -> Event {
    match op {
        Op::Upsert { node, .. } => Event::Upsert {
            seq,
            node: node.clone(),
        },
        Op::Remove { id, .. } => Event::Remove { seq, id: *id },
    }
}

fn assert_no_snapshot(ops: &[Op]) {
    for (i, op) in ops.iter().enumerate() {
        let ev = op_to_event(i as u64 + 1, op);
        assert!(
            !matches!(ev, Event::Snapshot { .. }),
            "SDK không được phát Snapshot toàn cây: {ev:?}"
        );
    }
}

#[test]
fn frame_dau_upsert_tat_ca_node_khong_snapshot() {
    let mut r = Renderer::new(IdBlock {
        base: 100,
        count: 16,
    });
    assert_eq!(r.root_id(), 100);
    let view = window(vec![
        label("a", "A"),
        label("b", "B"),
        Elem::new("go", Role::Button).label("Go").action("run"),
    ]);
    let ops = r.render(&view).unwrap();
    assert_eq!(ops.len(), 4, "root + 3 con: {ops:?}");
    assert_no_snapshot(&ops);

    let (root, exp) = upsert(&ops[0]);
    assert_eq!((root.id, root.parent, root.role), (100, None, Role::Window));
    assert_eq!(root.children, vec![101, 102, 103]);
    assert_eq!((root.version, exp), (1, None));

    let (a, exp_a) = upsert(&ops[1]);
    assert_eq!(
        (a.id, a.parent, a.label.as_deref(), a.role),
        (101, Some(100), Some("A"), Role::Label)
    );
    assert_eq!(a.state, state::ENABLED);
    assert_eq!((a.version, exp_a), (1, None));

    let (b, _) = upsert(&ops[2]);
    assert_eq!(
        (b.id, b.parent, b.label.as_deref()),
        (102, Some(100), Some("B"))
    );

    let (go, _) = upsert(&ops[3]);
    assert_eq!((go.id, go.parent, go.role), (103, Some(100), Role::Button));
    assert_eq!(go.actions, vec!["run".to_string()]);
}

#[test]
fn frame_khong_doi_khong_phat_op() {
    let mut r = Renderer::new(IdBlock {
        base: 100,
        count: 16,
    });
    let view = window(vec![label("a", "A"), label("b", "B")]);
    assert_eq!(r.render(&view).unwrap().len(), 3);
    for _ in 0..10 {
        let ops = r.render(&view).unwrap();
        assert!(ops.is_empty(), "view không đổi không được phát op: {ops:?}");
    }
}

#[test]
fn chi_node_doi_moi_upsert_va_nodeid_on_dinh() {
    let mut r = Renderer::new(IdBlock {
        base: 100,
        count: 16,
    });
    let view = |b: &str| window(vec![label("a", "A"), label("b", b)]);
    r.render(&view("B")).unwrap();
    let id_a = r.child_id(100, "a").unwrap();
    let id_b = r.child_id(100, "b").unwrap();
    assert_eq!((id_a, id_b), (101, 102));
    assert_eq!(r.id_of(&["win", "a"]), Some(101));
    assert_eq!(r.id_of(&["win", "b"]), Some(102));

    let ops = r.render(&view("B2")).unwrap();
    assert_eq!(ops.len(), 1, "chỉ node b đổi: {ops:?}");
    let (node, exp) = upsert(&ops[0]);
    assert_eq!(node.id, id_b);
    assert_eq!(node.label.as_deref(), Some("B2"));
    assert_eq!(node.parent, Some(100));
    assert_eq!((node.version, exp), (2, Some(1)));
    assert_eq!(r.child_id(100, "a"), Some(id_a));
    assert_eq!(r.child_id(100, "b"), Some(id_b));

    // Mirror version được cập nhật từ `Patched.versions`/`TreeUpsert` của gateway.
    r.on_patched(&[(id_b, 7)]);
    let ops = r.render(&view("B3")).unwrap();
    assert_eq!(ops.len(), 1);
    let (node, exp) = upsert(&ops[0]);
    assert_eq!((node.id, node.version, exp), (id_b, 8, Some(7)));
    let (echo, _) = upsert(&ops[0]);
    let echoed = Node {
        version: 11,
        ..echo.clone()
    };
    r.on_tree_upsert(&echoed);
    let ops = r.render(&view("B4")).unwrap();
    let (node, exp) = upsert(&ops[0]);
    assert_eq!((node.version, exp), (12, Some(11)));
}

#[test]
fn doi_thu_tu_chi_upsert_cha() {
    let mut r = Renderer::new(IdBlock {
        base: 100,
        count: 16,
    });
    let view = |order: &[&str]| {
        let children = order.iter().map(|k| label(k, k)).collect::<Vec<_>>();
        window(children)
    };
    r.render(&view(&["a", "b", "c"])).unwrap();
    let id_a = r.child_id(100, "a").unwrap();
    let id_b = r.child_id(100, "b").unwrap();
    let id_c = r.child_id(100, "c").unwrap();

    let ops = r.render(&view(&["c", "a", "b"])).unwrap();
    assert_eq!(ops.len(), 1, "đổi thứ tự chỉ Upsert cha: {ops:?}");
    let (node, exp) = upsert(&ops[0]);
    assert_eq!(node.id, 100);
    assert_eq!(node.children, vec![id_c, id_a, id_b]);
    assert_eq!((node.version, exp), (2, Some(1)));
    assert!(r.render(&view(&["c", "a", "b"])).unwrap().is_empty());
    // Thứ tự đổi nhưng NodeId của từng key không đổi.
    assert_eq!(r.child_id(100, "a"), Some(id_a));
    assert_eq!(r.child_id(100, "b"), Some(id_b));
    assert_eq!(r.child_id(100, "c"), Some(id_c));
}

#[test]
fn doi_key_remove_cu_tao_moi_khong_tai_su_dung_id() {
    let mut r = Renderer::new(IdBlock {
        base: 100,
        count: 16,
    });
    r.render(&window(vec![label("a", "A"), label("b", "B")]))
        .unwrap();
    let id_a = r.child_id(100, "a").unwrap();
    let id_b = r.child_id(100, "b").unwrap();
    assert_eq!((id_a, id_b), (101, 102));

    // "a" đổi key thành "a2": node cũ Remove, node mới Upsert với id mới > high-water.
    let ops = r
        .render(&window(vec![label("a2", "A"), label("b", "B")]))
        .unwrap();
    assert_eq!(ops.len(), 3, "Remove cũ + Upsert cha + Upsert mới: {ops:?}");
    let (rid, rexp) = remove(&ops[0]);
    assert_eq!((rid, rexp), (id_a, Some(1)));
    let (root, root_exp) = upsert(&ops[1]);
    assert_eq!(root.id, 100);
    let new_id = root.children[0];
    assert!(new_id > id_b, "id mới phải tăng đơn điệu");
    assert_eq!(root.children, vec![new_id, id_b]);
    assert_eq!((root.version, root_exp), (2, Some(1)));
    let (fresh, fresh_exp) = upsert(&ops[2]);
    assert_eq!(
        (fresh.id, fresh.parent, fresh.label.as_deref(), fresh_exp),
        (new_id, Some(100), Some("A"), None)
    );
    assert_eq!((fresh.version, fresh.role), (1, Role::Label));
    assert_eq!(r.child_id(100, "a"), None);
    assert_eq!(r.child_id(100, "a2"), Some(new_id));
    assert_eq!(r.child_id(100, "b"), Some(id_b));
}

#[test]
fn key_bi_xoa_roi_them_lai_nhan_nodeid_moi() {
    let mut r = Renderer::new(IdBlock {
        base: 100,
        count: 16,
    });
    r.render(&window(vec![label("a", "A")])).unwrap();
    let first = r.child_id(100, "a").unwrap();

    let ops = r.render(&window(vec![label("b", "B")])).unwrap();
    assert_eq!(ops.len(), 3, "Remove a + Upsert cha + Upsert b: {ops:?}");
    assert_eq!(remove(&ops[0]), (first, Some(1)));
    let (root, _) = upsert(&ops[1]);
    let second = root.children[0];
    assert!(second > first);
    assert_eq!(r.child_id(100, "b"), Some(second));

    let ops = r.render(&window(vec![label("a", "A")])).unwrap();
    assert_eq!(remove(&ops[0]), (second, Some(1)));
    let (root, _) = upsert(&ops[1]);
    let third = root.children[0];
    assert!(
        third > second,
        "key cũ trở lại không được tái sử dụng NodeId"
    );
    assert_eq!(r.child_id(100, "a"), Some(third));
    assert_ne!(third, first);
}

#[test]
fn chuyen_con_sang_cha_khac_nhan_nodeid_moi() {
    let mut r = Renderer::new(IdBlock {
        base: 100,
        count: 16,
    });
    let make = |in_first: bool, in_second: bool| {
        let l1 = if in_first {
            Elem::new("l1", Role::List).child(label("row", "R"))
        } else {
            Elem::new("l1", Role::List)
        };
        let l2 = if in_second {
            Elem::new("l2", Role::List).child(label("row", "R"))
        } else {
            Elem::new("l2", Role::List)
        };
        window(vec![l1, l2])
    };
    r.render(&make(true, false)).unwrap();
    let l1 = r.child_id(100, "l1").unwrap();
    let l2 = r.child_id(100, "l2").unwrap();
    let old_row = r.child_id(l1, "row").unwrap();

    let ops = r.render(&make(false, true)).unwrap();
    assert_eq!(ops.len(), 4, "Remove row + l1 + l2 + row mới: {ops:?}");
    assert_eq!(remove(&ops[0]), (old_row, Some(1)));
    let (n_l1, exp_l1) = upsert(&ops[1]);
    assert_eq!((n_l1.id, n_l1.version, exp_l1), (l1, 2, Some(1)));
    assert!(n_l1.children.is_empty());
    let (n_l2, exp_l2) = upsert(&ops[2]);
    assert_eq!((n_l2.id, n_l2.version, exp_l2), (l2, 2, Some(1)));
    let new_row = n_l2.children[0];
    assert!(new_row > old_row);
    let (row, exp_row) = upsert(&ops[3]);
    assert_eq!(
        (
            row.id,
            row.parent,
            row.label.as_deref(),
            exp_row,
            row.version
        ),
        (new_row, Some(l2), Some("R"), None, 1)
    );
    assert_eq!(r.child_id(l1, "row"), None);
    assert_eq!(r.child_id(l2, "row"), Some(new_row));
}

#[test]
fn trung_key_bao_loi_va_khong_doi_trang_thai() {
    let mut r = Renderer::new(IdBlock {
        base: 100,
        count: 16,
    });
    let good = window(vec![label("a", "A"), label("b", "B")]);
    r.render(&good).unwrap();
    let bad = window(vec![label("a", "A"), label("a", "A")]);
    assert_eq!(
        r.render(&bad),
        Err(DiffError::DuplicateKey {
            parent: 100,
            key: "a".to_string()
        })
    );
    // Lỗi không đổi cây, không tiêu id: view cũ vẫn 0 op; key mới nhận đúng id kế tiếp 103.
    assert!(r.render(&good).unwrap().is_empty());
    let ops = r
        .render(&window(vec![
            label("a", "A"),
            label("b", "B"),
            label("c", "C"),
        ]))
        .unwrap();
    assert_eq!(ops.len(), 2, "root + node c: {ops:?}");
    assert_eq!(r.child_id(100, "c"), Some(103));
}

#[test]
fn id_block_khong_cho_cap_ngoai_block() {
    let mut r = Renderer::new(IdBlock { base: 10, count: 3 });
    let two = window(vec![label("a", "A"), label("b", "B")]);
    assert_eq!(r.render(&two).unwrap().len(), 3);
    assert_eq!(
        (r.child_id(10, "a"), r.child_id(10, "b")),
        (Some(11), Some(12))
    );
    let three = window(vec![label("a", "A"), label("b", "B"), label("c", "C")]);
    assert_eq!(r.render(&three), Err(DiffError::IdBlockExhausted));
    assert_eq!(r.child_id(10, "c"), None);
    assert!(r.render(&two).unwrap().is_empty());

    assert_eq!(
        Renderer::new(IdBlock { base: 1, count: 0 }).render(&two),
        Err(DiffError::BadBlock)
    );
    let mut only_root = Renderer::new(IdBlock { base: 5, count: 1 });
    assert_eq!(only_root.render(&window(vec![])).unwrap().len(), 1);
    assert_eq!(
        only_root.render(&window(vec![label("a", "A")])),
        Err(DiffError::IdBlockExhausted)
    );
}

#[test]
fn root_key_doi_bao_loi() {
    let mut r = Renderer::new(IdBlock {
        base: 100,
        count: 16,
    });
    r.render(&window(vec![label("a", "A")])).unwrap();
    let other = Elem::new("win2", Role::Window).child(label("a", "A"));
    assert_eq!(
        r.render(&other),
        Err(DiffError::RootKeyChanged {
            was: "win".to_string(),
            now: "win2".to_string()
        })
    );
    assert!(r.render(&window(vec![label("a", "A")])).unwrap().is_empty());
}

#[test]
fn host_root_khong_phat_op_cho_root() {
    let mut r = Renderer::with_host_root(IdBlock {
        base: 500,
        count: 5,
    });
    assert_eq!(r.root_id(), 500);
    let with_b = |a: &str, b: bool| {
        let mut children = vec![label("a", a)];
        if b {
            children.push(label("b", "B"));
        }
        Elem::new("win", Role::Window)
            .label("gateway dat label root")
            .children(children)
    };
    let ops = r.render(&with_b("A", true)).unwrap();
    assert_eq!(ops.len(), 2, "chỉ con, không có op cho root: {ops:?}");
    let (a, exp_a) = upsert(&ops[0]);
    assert_eq!(
        (a.id, a.parent, a.label.as_deref(), exp_a),
        (501, Some(500), Some("A"), None)
    );
    let (b, _) = upsert(&ops[1]);
    assert_eq!((b.id, b.parent), (502, Some(500)));

    // Thuộc tính root do gateway/manifest quản lý: SDK bỏ qua, không phát op.
    let changed_root = Elem::new("win", Role::Window)
        .label("label khac")
        .children(vec![label("a", "A"), label("b", "B")]);
    assert!(r.render(&changed_root).unwrap().is_empty());

    // Xoá con: chỉ Remove con, không Upsert root.
    let ops = r.render(&with_b("A", false)).unwrap();
    assert_eq!(ops.len(), 1);
    assert_eq!(remove(&ops[0]), (502, Some(1)));

    // Đổi key root vẫn là lỗi.
    let bad = Elem::new("win2", Role::Window).child(label("a", "A"));
    assert!(matches!(
        r.render(&bad),
        Err(DiffError::RootKeyChanged { .. })
    ));
}

#[test]
fn xoa_cay_con_phat_remove_postorder_va_upsert_cha() {
    let mut r = Renderer::new(IdBlock {
        base: 100,
        count: 16,
    });
    let with_group = window(vec![
        Elem::new("g", Role::Group).children(vec![label("a", "A"), label("b", "B")]),
        label("keep", "K"),
    ]);
    r.render(&with_group).unwrap();
    let g = r.child_id(100, "g").unwrap();
    let a = r.child_id(g, "a").unwrap();
    let b = r.child_id(g, "b").unwrap();
    let keep = r.child_id(100, "keep").unwrap();

    let ops = r.render(&window(vec![label("keep", "K")])).unwrap();
    assert_eq!(ops.len(), 4, "Remove a, b, g + Upsert root: {ops:?}");
    assert_eq!(remove(&ops[0]), (a, Some(1)));
    assert_eq!(remove(&ops[1]), (b, Some(1)));
    assert_eq!(remove(&ops[2]), (g, Some(1)));
    let (root, exp) = upsert(&ops[3]);
    assert_eq!(root.id, 100);
    assert_eq!(root.children, vec![keep]);
    assert_eq!((root.version, exp), (2, Some(1)));
}

#[test]
fn doi_value_action_state_cung_upsert_node_do() {
    let mut r = Renderer::new(IdBlock {
        base: 100,
        count: 8,
    });
    let view = |value: Value, st: u32, act: &str| {
        window(vec![Elem::new("t", Role::TextField)
            .value(value)
            .state(st)
            .action(act)])
    };
    r.render(&view(Value::Text("x".into()), state::ENABLED, "run"))
        .unwrap();
    let id_t = r.child_id(100, "t").unwrap();

    let ops = r
        .render(&view(Value::Text("y".into()), state::ENABLED, "run"))
        .unwrap();
    assert_eq!(ops.len(), 1);
    let (n, e) = upsert(&ops[0]);
    assert_eq!((n.id, n.version, e), (id_t, 2, Some(1)));
    assert_eq!(n.value, Value::Text("y".into()));

    let focused = state::ENABLED | state::FOCUSED;
    let ops = r
        .render(&view(Value::Text("y".into()), focused, "run"))
        .unwrap();
    let (n, e) = upsert(&ops[0]);
    assert_eq!((n.id, n.version, e, n.state), (id_t, 3, Some(2), focused));

    let ops = r
        .render(&view(Value::Text("y".into()), focused, "go"))
        .unwrap();
    let (n, e) = upsert(&ops[0]);
    assert_eq!((n.version, e), (4, Some(3)));
    assert_eq!(n.actions, vec!["go".to_string()]);

    assert!(r
        .render(&view(Value::Text("y".into()), focused, "go"))
        .unwrap()
        .is_empty());
}

#[test]
fn chunk_ops_chia_batch_theo_tran_va_hang_so_khop_kt869() {
    assert_eq!(APP_MAX_NODES, 16);
    assert_eq!(APP_MAX_OPS_PER_PATCH, 16);
    let ops: Vec<Op> = (0..21)
        .map(|i| Op::Remove {
            id: 1000 + i,
            expected_version: Some(1),
        })
        .collect();
    let chunks = chunk_ops(&ops, APP_MAX_OPS_PER_PATCH);
    assert_eq!(chunks.len(), 2);
    assert_eq!(chunks[0].len(), 16);
    assert_eq!(chunks[1].len(), 5);
    assert_eq!(chunks[0][0], ops[0]);
    assert_eq!(chunks[1][4], ops[20]);
    assert!(chunk_ops(&[], APP_MAX_OPS_PER_PATCH).is_empty());
    assert!(chunk_ops(&ops, 0).is_empty());
}

/// **`KT-873`** — `with_host_root_from`: host đã tạo sẵn node khác trong dải id sau root
/// (Terminal của desktop); SDK bắt đầu cấp id từ `first_child`, không đụng id của host,
/// vẫn không phát op cho root và không tái dùng id đã xoá.
#[test]
fn kt873_host_root_from_bat_dau_sau_node_host() {
    let block = IdBlock::new(10, 16); // [10, 26)
    let mut r = Renderer::with_host_root_from(block, 14);
    assert_eq!(r.root_id(), 10);
    let view = window(vec![label("a", "A"), label("b", "B")]);
    let ops = r.render(&view).expect("frame đầu");
    // Chỉ 2 Upsert con (root host bị bỏ qua), id bắt đầu từ 14 (không phải 11).
    assert_eq!(ops.len(), 2, "frame đầu chỉ 2 con: {ops:?}");
    let (a, ea) = upsert(&ops[0]);
    let (b, eb) = upsert(&ops[1]);
    assert_eq!((a.id, a.parent, ea), (14, Some(10), None));
    assert_eq!((b.id, b.parent, eb), (15, Some(10), None));
    assert_eq!(r.child_id(10, "a"), Some(14));

    // Bỏ "a": Remove id 14 + Upsert cha + giữ id "b"; key mới nhận id kế (16), không tái dùng 14.
    let ops = r
        .render(&window(vec![label("b", "B"), label("c", "C")]))
        .expect("frame 2");
    let rem: Vec<_> = ops
        .iter()
        .filter_map(|o| match o {
            Op::Remove { id, .. } => Some(*id),
            _ => None,
        })
        .collect();
    assert_eq!(rem, vec![14], "chỉ xoá id cũ của key 'a'");
    let c = ops
        .iter()
        .filter_map(|o| match o {
            Op::Upsert { node, .. } if node.label.as_deref() == Some("C") => Some(node.id),
            _ => None,
        })
        .next()
        .expect("Upsert 'c'");
    assert_eq!(
        c, 16,
        "key mới nhận id kế sau first_child, không tái dùng 14"
    );
    assert_eq!(r.child_id(10, "b"), Some(15), "id 'b' ổn định");

    // `first_child <= base` kẹp về base+1 (tương thích `with_host_root` cũ).
    let mut r2 = Renderer::with_host_root_from(IdBlock::new(10, 4), 3);
    let ops = r2.render(&view).expect("kẹp");
    assert_eq!(upsert(&ops[0]).0.id, 11);
}
