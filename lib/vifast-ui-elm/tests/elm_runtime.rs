// SPDX-License-Identifier: MIT OR Apache-2.0
//! KT-871 — host test đỏ-trước cho vòng Elm `State/Msg/update/view` + keyed diff qua `Runtime`:
//! mỗi frame chỉ phát op cho node đổi, không bao giờ phát Snapshot toàn cây.

use vifast_ui_elm::{App, Elem, IdBlock, Node, Op, Renderer, Role, Runtime, APP_MAX_NODES};
use vifast_ui_proto::{Event, NodeId};

#[derive(Default)]
struct CounterState {
    count: i64,
    items: Vec<&'static str>,
}

enum Msg {
    Inc,
    Add(&'static str),
    Remove(&'static str),
    Reverse,
    Noop,
}

struct CounterApp;

impl App for CounterApp {
    type State = CounterState;
    type Msg = Msg;

    fn update(&mut self, state: &mut Self::State, msg: Self::Msg) {
        match msg {
            Msg::Inc => state.count += 1,
            Msg::Add(name) => state.items.push(name),
            Msg::Remove(name) => state.items.retain(|item| *item != name),
            Msg::Reverse => state.items.reverse(),
            Msg::Noop => {}
        }
    }

    fn view(&self, state: &Self::State) -> Elem {
        let items = state
            .items
            .iter()
            .map(|name| Elem::new(format!("item-{name}"), Role::ListItem).label(*name))
            .collect::<Vec<_>>();
        Elem::new("win", Role::Window)
            .label("Counter")
            .child(Elem::new("count", Role::Label).label(format!("count={}", state.count)))
            .child(Elem::new("items", Role::List).children(items))
            .child(Elem::new("inc", Role::Button).label("+").action("inc"))
    }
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

fn assert_no_snapshot(ops: &[Op]) {
    for (i, op) in ops.iter().enumerate() {
        let ev = match op {
            Op::Upsert { node, .. } => Event::Upsert {
                seq: i as u64 + 1,
                node: node.clone(),
            },
            Op::Remove { id, .. } => Event::Remove {
                seq: i as u64 + 1,
                id: *id,
            },
        };
        assert!(
            !matches!(ev, Event::Snapshot { .. }),
            "SDK không được phát Snapshot toàn cây: {ev:?}"
        );
    }
}

fn runtime(items: Vec<&'static str>, base: u32, count: u32) -> Runtime<CounterApp> {
    Runtime::new(
        CounterApp,
        CounterState { count: 0, items },
        Renderer::new(IdBlock { base, count }),
    )
}

#[test]
fn elm_update_view_chi_phat_op_node_doi() {
    let mut rt = runtime(vec!["a", "b"], 200, APP_MAX_NODES);
    let first = rt.render().unwrap();
    // root + count + items + item-a + item-b + inc = 6
    assert_eq!(first.len(), 6, "frame đầu: {first:?}");
    assert_no_snapshot(&first);

    let count_id = rt.renderer().id_of(&["win", "count"]).unwrap();
    let items_id = rt.renderer().id_of(&["win", "items"]).unwrap();
    let item_a = rt.renderer().child_id(items_id, "item-a").unwrap();
    let item_b = rt.renderer().child_id(items_id, "item-b").unwrap();

    let ops = rt.dispatch(Msg::Inc).unwrap();
    assert_eq!(rt.state().count, 1, "update phải chạy trước view");
    assert_eq!(ops.len(), 1, "chỉ label count đổi: {ops:?}");
    let (node, exp) = upsert(&ops[0]);
    assert_eq!(
        (node.id, node.label.as_deref()),
        (count_id, Some("count=1"))
    );
    assert_eq!((node.version, exp), (2, Some(1)));

    let ops = rt.dispatch(Msg::Add("c")).unwrap();
    assert_eq!(ops.len(), 2, "Upsert list + Upsert item mới: {ops:?}");
    let (list, list_exp) = upsert(&ops[0]);
    assert_eq!((list.id, list.version, list_exp), (items_id, 2, Some(1)));
    assert_eq!(&list.children[..2], &[item_a, item_b]);
    let new_item = list.children[2];
    let (item_c, exp_c) = upsert(&ops[1]);
    assert_eq!(
        (item_c.id, item_c.parent, item_c.label.as_deref(), exp_c),
        (new_item, Some(items_id), Some("c"), None)
    );
    assert_eq!(item_c.version, 1);

    let ops = rt.dispatch(Msg::Remove("a")).unwrap();
    assert_eq!(ops.len(), 2, "Remove item-a + Upsert list: {ops:?}");
    assert_eq!(remove(&ops[0]), (item_a, Some(1)));
    let (list, list_exp) = upsert(&ops[1]);
    assert_eq!((list.id, list.version, list_exp), (items_id, 3, Some(2)));
    assert_eq!(list.children, vec![item_b, new_item]);

    let ops = rt.dispatch(Msg::Reverse).unwrap();
    assert_eq!(ops.len(), 1, "đổi thứ tự chỉ Upsert list: {ops:?}");
    let (list, list_exp) = upsert(&ops[0]);
    assert_eq!((list.id, list.version, list_exp), (items_id, 4, Some(3)));
    assert_eq!(list.children, vec![new_item, item_b]);
    assert_eq!(rt.renderer().child_id(items_id, "item-b"), Some(item_b));

    let ops = rt.dispatch(Msg::Noop).unwrap();
    assert!(ops.is_empty(), "Msg không đổi state không phát op: {ops:?}");
}

#[test]
fn vong_lap_elm_khong_gui_snapshot_toan_cay_moi_frame() {
    let mut rt = runtime(vec!["a", "b", "c"], 300, APP_MAX_NODES);
    let initial = rt.render().unwrap();
    // root + count + items + 3 item + inc = 7
    assert_eq!(initial.len(), 7);
    assert_no_snapshot(&initial);
    let count_id = rt.renderer().id_of(&["win", "count"]).unwrap();

    for i in 1..=25 {
        let ops = rt.dispatch(Msg::Inc).unwrap();
        assert_eq!(ops.len(), 1, "frame {i}: chỉ 1 Upsert (không cả cây)");
        assert_no_snapshot(&ops);
        let (node, _) = upsert(&ops[0]);
        assert_eq!(
            node.id, count_id,
            "NodeId label count ổn định qua {i} frame"
        );
        assert_eq!(node.label, Some(format!("count={i}")));
    }
    assert_eq!(rt.state().count, 25);
    assert_eq!(rt.state().items, vec!["a", "b", "c"]);
}

#[test]
fn nodeid_on_dinh_khi_them_bot_phan_tu_khac() {
    let mut rt = runtime(vec!["a"], 400, APP_MAX_NODES);
    rt.render().unwrap();
    let items_id = rt.renderer().id_of(&["win", "items"]).unwrap();
    let item_a = rt.renderer().child_id(items_id, "item-a").unwrap();

    // Thêm item sau a: a vẫn giữ NodeId cũ, item mới nhận id mới.
    let ops = rt.dispatch(Msg::Add("z")).unwrap();
    assert_eq!(ops.len(), 2);
    let (list, _) = upsert(&ops[0]);
    assert_eq!(list.children.len(), 2);
    assert_eq!(list.children[0], item_a);
    let item_z = list.children[1];
    assert!(item_z > item_a);
    assert_eq!(rt.renderer().child_id(items_id, "item-a"), Some(item_a));

    // Xoá rồi thêm lại "a": NodeId mới, không tái sử dụng.
    let ops = rt.dispatch(Msg::Remove("a")).unwrap();
    assert_eq!(remove(&ops[0]), (item_a, Some(1)));
    let ops = rt.dispatch(Msg::Add("a")).unwrap();
    let (list, list_exp) = upsert(&ops[0]);
    assert_eq!((list.version, list_exp), (4, Some(3)));
    let fresh = list.children[1];
    assert_eq!(list.children[0], item_z);
    assert!(fresh > item_z);
    assert_eq!(rt.renderer().child_id(items_id, "item-a"), Some(fresh));
    assert_eq!(rt.renderer().child_id(items_id, "item-z"), Some(item_z));
}
