// SPDX-License-Identifier: MIT OR Apache-2.0
//! `KT-822` — File Manager guest ở tầng `DemoWorkspace`/`LiveGuestWorkspace`: `d` mở bằng
//! `cd`+`ls`, `f` mở bằng `cat`, `save`/`rename`/`create`/`mkdir`/`up`, và **fail-closed** khi
//! dòng `write` vượt `SHELL_MAX_LINE_BYTES` (64 byte, khớp `user/programs/shell.rs:192`).

use std::sync::{Arc, Mutex};

use vifast_gateway_core::{AppBackend, TreeStore};
use vifast_gateway_hosted::{CommandSink, DemoWorkspace, LiveGuestWorkspace, SHELL_MAX_LINE_BYTES};
use vifast_ui_proto::{Action, Actor, Role, Value};

struct Capture(Arc<Mutex<Vec<String>>>);

impl CommandSink for Capture {
    fn send_command(&mut self, cmd: &str) {
        self.0.lock().expect("khoá sink").push(String::from(cmd));
    }
}

fn invoke(
    ws: &mut impl AppBackend,
    tree: &mut TreeStore,
    node: u32,
    name: &str,
    arg: Value,
) -> Result<String, String> {
    ws.handle(
        &Action::Invoke {
            node,
            name: String::from(name),
            arg,
        },
        Actor::Local,
        tree,
    )
}

fn setup() -> (
    TreeStore,
    LiveGuestWorkspace,
    Arc<Mutex<Vec<String>>>,
    [u32; 4],
) {
    let mut tree = TreeStore::new("KT-822");
    let mut ws = LiveGuestWorkspace::new();
    ws.init(&mut tree);
    let log = Arc::new(Mutex::new(Vec::<String>::new()));
    ws.set_command_sink(Box::new(Capture(Arc::clone(&log))));
    let win = tree
        .add_node(
            tree.root(),
            Role::Window,
            Some("Files (guest)"),
            Value::None,
            &[],
        )
        .expect("window");
    let list = tree
        .add_node(
            win,
            Role::List,
            Some("/app"),
            Value::None,
            &["up", "mkdir", "create"],
        )
        .expect("list");
    let dir = tree
        .add_node(
            list,
            Role::ListItem,
            Some("d sub"),
            Value::Text(String::from("/app/sub")),
            &["open"],
        )
        .expect("dir");
    let file = tree
        .add_node(
            list,
            Role::ListItem,
            Some("f a.txt"),
            Value::Text(String::from("/app/a.txt")),
            &["open", "delete", "save", "rename"],
        )
        .expect("file");
    ws.register_guest_entry(dir, 'd', String::from("/app/sub"));
    ws.register_guest_entry(file, 'f', String::from("/app/a.txt"));
    ws.set_guest_list(list);
    ws.set_guest_cwd(String::from("/app"));
    (tree, ws, log, [list, dir, file, win])
}

fn take(log: &Arc<Mutex<Vec<String>>>) -> Vec<String> {
    std::mem::take(&mut *log.lock().expect("khoá sink"))
}

#[test]
fn shell_max_line_la_64_byte() {
    assert_eq!(
        SHELL_MAX_LINE_BYTES, 64,
        "khớp user/programs/shell.rs MAX_LINE"
    );
}

#[test]
fn mo_thu_muc_cd_ls_va_mo_tep_cat_cap_nhat_preview() {
    let (mut tree, mut ws, log, [list, dir, file, _win]) = setup();

    invoke(&mut ws, &mut tree, dir, "open", Value::None).expect("open thư mục");
    assert_eq!(
        take(&log),
        vec![String::from("cd /app/sub"), String::from("ls")]
    );

    invoke(&mut ws, &mut tree, file, "open", Value::None).expect("open tệp");
    assert_eq!(take(&log), vec![String::from("cat /app/a.txt")]);
    let preview = tree
        .snapshot()
        .into_iter()
        .find(|n| n.label.as_deref() == Some("Preview: /app/a.txt"))
        .expect("Preview phải trỏ tệp vừa mở");
    assert!(matches!(&preview.value, Value::Text(t) if t.contains("Terminal")));

    // `up`/`mkdir`/`create` trên List với cwd `/app`.
    invoke(&mut ws, &mut tree, list, "up", Value::None).expect("up");
    assert_eq!(take(&log), vec![String::from("cd .."), String::from("ls")]);
    invoke(
        &mut ws,
        &mut tree,
        list,
        "mkdir",
        Value::Text(String::from("app2")),
    )
    .expect("mkdir");
    assert_eq!(take(&log), vec![String::from("mkdir /app/app2")]);
    invoke(
        &mut ws,
        &mut tree,
        list,
        "create",
        Value::Text(String::from("new.txt\nnoi dung")),
    )
    .expect("create");
    assert_eq!(
        take(&log),
        vec![
            String::from("write /app/new.txt noi dung"),
            String::from("sync")
        ]
    );
}

#[test]
fn save_rename_fail_closed_khi_vuot_max_line_hoac_xuong_dong() {
    let (mut tree, mut ws, log, [_list, _dir, file, _win]) = setup();

    // 80 byte nội dung + `write /app/a.txt ` (17 byte) = 97 > 64 ⇒ Err, KHÔNG gửi lệnh nào.
    let err = invoke(
        &mut ws,
        &mut tree,
        file,
        "save",
        Value::Text("a".repeat(80)),
    )
    .expect_err("vượt MAX_LINE phải bị từ chối");
    assert!(err.contains("64"), "thông báo nêu giới hạn: {err:?}");
    assert!(
        take(&log).is_empty(),
        "không được gửi lệnh cắt xuống console"
    );

    // Đúng biên: 47 byte nội dung + 17 = 64 ⇒ nhận; 48 byte = 65 ⇒ từ chối.
    invoke(
        &mut ws,
        &mut tree,
        file,
        "save",
        Value::Text("x".repeat(47)),
    )
    .expect("64 byte");
    let sent = take(&log);
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0].len(), 64);
    assert_eq!(sent[1], "sync");
    assert!(
        invoke(
            &mut ws,
            &mut tree,
            file,
            "save",
            Value::Text("x".repeat(48))
        )
        .is_err(),
        "65 byte phải từ chối"
    );
    assert!(take(&log).is_empty());

    // Tiếng Việt nhiều byte: 20 chữ `ệ` = 60 byte; 17 + 60 = 77 > 64 ⇒ từ chối.
    assert!(
        invoke(
            &mut ws,
            &mut tree,
            file,
            "save",
            Value::Text("ệ".repeat(20))
        )
        .is_err(),
        "tính theo byte UTF-8, không theo ký tự"
    );
    assert!(take(&log).is_empty());

    // Xuống dòng ⇒ từ chối, không gửi.
    assert!(invoke(
        &mut ws,
        &mut tree,
        file,
        "save",
        Value::Text(String::from("a\nb"))
    )
    .is_err());
    assert!(take(&log).is_empty());

    // Nội dung rỗng ⇒ `truncate <path> 0` + `sync` (shell `write` từ chối nội dung rỗng).
    invoke(&mut ws, &mut tree, file, "save", Value::Text(String::new())).expect("lưu rỗng");
    assert_eq!(
        take(&log),
        vec![String::from("truncate /app/a.txt 0"), String::from("sync")]
    );

    // rename: `mv /app/a.txt /app/b.txt`; tên mới có khoảng trắng/`/` bị từ chối.
    invoke(
        &mut ws,
        &mut tree,
        file,
        "rename",
        Value::Text(String::from("b.txt")),
    )
    .expect("rename");
    assert_eq!(take(&log), vec![String::from("mv /app/a.txt /app/b.txt")]);
    for bad in ["co cach", "a/b", "", ".."] {
        assert!(
            invoke(
                &mut ws,
                &mut tree,
                file,
                "rename",
                Value::Text(String::from(bad))
            )
            .is_err(),
            "tên mới `{bad}` phải bị từ chối"
        );
        assert!(take(&log).is_empty());
    }
}

#[test]
fn create_thieu_noi_dung_bi_tu_choi_ro_va_demo_giu_hanh_vi_cu() {
    let (mut tree, mut ws, log, [list, _dir, _file, _win]) = setup();
    // `create` chỉ tên (thiếu `\n` + nội dung) ⇒ lỗi rõ, không gửi `write <path> ` thiếu nội dung.
    let err = invoke(
        &mut ws,
        &mut tree,
        list,
        "create",
        Value::Text(String::from("moi.txt")),
    )
    .expect_err("thiếu nội dung phải bị từ chối");
    assert!(
        err.contains("nội dung"),
        "thông báo phải nói rõ thiếu nội dung: {err:?}"
    );
    assert!(take(&log).is_empty());
    assert_eq!(ws.guest_files_len(), 2, "không rơi vào map demo/RAM");

    // Demo (không live) giữ hành vi cũ: `create` tên không nội dung vẫn tạo tệp rỗng trong demo.
    let mut dtree = TreeStore::new("Demo");
    let mut demo = DemoWorkspace::new();
    demo.init(&mut dtree);
    let dlist = dtree
        .snapshot()
        .into_iter()
        .find(|n| n.role == Role::List && n.actions.iter().any(|a| a == "create"))
        .expect("list Files demo");
    invoke(
        &mut demo,
        &mut dtree,
        dlist.id,
        "create",
        Value::Text(String::from("moi.txt")),
    )
    .expect("create demo");
    assert!(
        dtree
            .snapshot()
            .iter()
            .any(|n| n.label.as_deref() == Some("moi.txt")),
        "demo vẫn tạo tệp rỗng trong map demo"
    );
}
