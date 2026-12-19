// SPDX-License-Identifier: MIT OR Apache-2.0
//! `KT-821` — `LiveGuestWorkspace`: workspace của guest **thật** (không gieo `README.txt`/`notes.txt`
//! giả); mọi lệnh tạo/xem/xoá đi qua `CommandSink` thay vì rơi vào map demo trong RAM.
//! `DemoWorkspace::new()` giữ nguyên hành vi demo (tương thích `serve`/`--demo-workspace`).

use std::sync::{Arc, Mutex};

use vifast_gateway_core::{AppBackend, TreeStore};
use vifast_gateway_hosted::{CommandSink, DemoWorkspace, LiveGuestWorkspace};
use vifast_ui_proto::{Action, Actor, Role, Value};

struct Capture(Arc<Mutex<Vec<String>>>);

impl CommandSink for Capture {
    fn send_command(&mut self, cmd: &str) {
        self.0.lock().expect("khoá sink").push(String::from(cmd));
    }
}

fn labels(tree: &TreeStore) -> Vec<String> {
    tree.snapshot()
        .into_iter()
        .filter_map(|n| n.label)
        .collect()
}

fn node_of(tree: &TreeStore, role: Role, pred: impl Fn(&vifast_ui_proto::Node) -> bool) -> u32 {
    tree.snapshot()
        .into_iter()
        .find(|n| n.role == role && pred(n))
        .map(|n| n.id)
        .unwrap_or_else(|| panic!("không thấy nút role={role:?} trong cây: {:?}", labels(tree)))
}

#[test]
fn live_workspace_cay_sach_khong_co_tep_demo() {
    let mut tree = TreeStore::new("ViFastOs Live");
    let mut ws = LiveGuestWorkspace::new();
    ws.init(&mut tree);
    let ls = labels(&tree);
    assert!(
        !ls.iter().any(|l| l == "README.txt"),
        "LiveGuestWorkspace còn tệp demo README.txt: {ls:?}"
    );
    assert!(
        !ls.iter().any(|l| l == "notes.txt"),
        "LiveGuestWorkspace còn tệp demo notes.txt: {ls:?}"
    );
    assert!(
        tree.snapshot().iter().any(|n| n.role == Role::Terminal),
        "phải có nút Terminal cho CommandSink: {ls:?}"
    );

    // `DemoWorkspace::new()` vẫn gieo tệp demo như cũ — chế độ demo/`--demo-workspace` giữ tương thích.
    let mut demo_tree = TreeStore::new("ViFastOs Demo");
    let mut demo = DemoWorkspace::new();
    demo.init(&mut demo_tree);
    let dl = labels(&demo_tree);
    assert!(
        dl.iter().any(|l| l == "README.txt"),
        "DemoWorkspace mất README.txt: {dl:?}"
    );
    assert!(
        dl.iter().any(|l| l == "notes.txt"),
        "DemoWorkspace mất notes.txt: {dl:?}"
    );
}

#[test]
fn live_workspace_lenh_ve_guest_khong_roi_vao_ram_demo() {
    let mut tree = TreeStore::new("ViFastOs Live");
    let mut ws = LiveGuestWorkspace::new();
    ws.init(&mut tree);
    let log = Arc::new(Mutex::new(Vec::<String>::new()));
    ws.set_command_sink(Box::new(Capture(Arc::clone(&log))));

    // 1) `run` trên Terminal ⇒ lệnh ra `CommandSink`, không chạy demo cục bộ.
    let terminal = node_of(&tree, Role::Terminal, |_| true);
    let out = ws
        .handle(
            &Action::Invoke {
                node: terminal,
                name: String::from("run"),
                arg: Value::Text(String::from("echo live-ok")),
            },
            Actor::Local,
            &mut tree,
        )
        .expect("run trên Terminal live");
    assert!(
        out.contains("live-ok"),
        "kết quả run phải báo đã chuyển guest: {out:?}"
    );
    assert_eq!(
        log.lock().expect("khoá sink").as_slice(),
        &[String::from("echo live-ok")],
        "run phải đi qua CommandSink"
    );

    // 2) `create` trên list `Files` ⇒ `write <path> <nội dung>` + `sync` cho guest, KHÔNG thêm tệp
    // vào cây/map RAM. **`KT-822`**: arg là `tên\nnội dung` (shell `write` từ chối nội dung rỗng
    // nên KT-821 gửi `write /<tên> ` thiếu nội dung là lỗi).
    let list = node_of(&tree, Role::List, |n| {
        n.actions.iter().any(|a| a == "create")
    });
    let res = ws
        .handle(
            &Action::Invoke {
                node: list,
                name: String::from("create"),
                arg: Value::Text(String::from("moi.txt\nnoi dung")),
            },
            Actor::Local,
            &mut tree,
        )
        .expect("create live phải chuyển guest");
    assert!(
        res.contains("guest"),
        "create live phải báo chuyển guest: {res:?}"
    );
    assert_eq!(
        log.lock().expect("khoá sink").as_slice(),
        &[
            String::from("echo live-ok"),
            String::from("write /moi.txt noi dung"),
            String::from("sync"),
        ],
        "create live phải gửi `write` + `sync` xuống guest"
    );
    let ls = labels(&tree);
    assert!(
        !ls.iter().any(|l| l == "moi.txt"),
        "tệp tạo trên guest không được rơi vào map demo trong RAM: {ls:?}"
    );
}

#[test]
fn live_workspace_khong_co_sink_thi_tu_choi_ro_rang() {
    let mut tree = TreeStore::new("ViFastOs Live");
    let mut ws = LiveGuestWorkspace::new();
    ws.init(&mut tree);
    let terminal = node_of(&tree, Role::Terminal, |_| true);
    let err = ws
        .handle(
            &Action::Invoke {
                node: terminal,
                name: String::from("run"),
                arg: Value::Text(String::from("echo khong-sink")),
            },
            Actor::Local,
            &mut tree,
        )
        .expect_err("live chưa nối console guest phải trả lỗi rõ ràng");
    assert!(
        err.contains("console") || err.contains("guest"),
        "thông báo lỗi phải nói rõ chưa nối guest: {err:?}"
    );
    let ls = labels(&tree);
    assert!(
        !ls.iter().any(|l| l == "khong-sink"),
        "không được chạy demo cục bộ khi thiếu sink: {ls:?}"
    );
}
