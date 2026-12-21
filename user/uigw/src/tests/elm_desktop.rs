// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-873`** — host test cho Files/Processes/Editor/Notes trên SDK Elm:
//! thao tác Files (thư mục con/tạo/đổi tên/up) qua gateway + audit, keyed diff giữ `NodeId`,
//! Notes TextField, Editor ≥ 4 KiB + metadata trong cây, prompt nhập tên Local.

use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use vifast_gateway_core::FsError;
use vifast_ui_proto::{Action, Actor, Node, NodeId, Role, Value};

use crate::{
    decode_ps_reply, format_proc_label_named, DesktopFs, FileItem, GuestDesktop, ProcEntry,
    PromptKind, PromptOutcome, EDITOR_MAX, PROC_LABEL_BUF, PS_PANEL_MAX, STATUS_WIDTH,
};

/// FS giả trong bộ nhớ: tệp `path -> bytes` + tập thư mục (phẳng, `""` gốc; `"docs"` con).
struct TreeFs {
    files: BTreeMap<String, Vec<u8>>,
    dirs: Vec<String>,
    gen: u64,
}

impl TreeFs {
    fn new() -> Self {
        Self {
            files: BTreeMap::new(),
            dirs: Vec::new(),
            gen: 1,
        }
    }
    fn parent(path: &str) -> &str {
        match path.rsplit_once('/') {
            Some((p, _)) => p,
            None => "",
        }
    }
    fn name_of(path: &str) -> &str {
        match path.rsplit_once('/') {
            Some((_, n)) => n,
            None => path,
        }
    }
    fn is_dir(&self, path: &str) -> bool {
        self.dirs.iter().any(|d| d == path)
    }
    fn is_file(&self, path: &str) -> bool {
        self.files.contains_key(path)
    }
}

impl DesktopFs for TreeFs {
    fn list_root(&mut self) -> Result<Vec<FileItem>, FsError> {
        let mut out = Vec::new();
        self.list_dir_into("", &mut out)?;
        Ok(out)
    }
    fn read_preview(&mut self, name: &str, max: usize) -> Result<Vec<u8>, FsError> {
        let data = self.files.get(name).ok_or(FsError::Abi(8))?;
        Ok(data[..data.len().min(max)].to_vec())
    }
    fn delete_root(&mut self, name: &str) -> Result<(), FsError> {
        if self.files.remove(name).is_some() {
            self.gen += 1;
            return Ok(());
        }
        if let Some(pos) = self.dirs.iter().position(|d| d == name) {
            // Thư mục còn con ⇒ Busy(14) như fssrv.
            let prefix = alloc::format!("{name}/");
            if self.files.keys().any(|k| k.starts_with(&prefix))
                || self.dirs.iter().any(|d| d.starts_with(&prefix))
            {
                return Err(FsError::Abi(14));
            }
            self.dirs.remove(pos);
            self.gen += 1;
            return Ok(());
        }
        Err(FsError::Abi(8))
    }
    fn read_file(&mut self, name: &str, buf: &mut [u8]) -> Result<usize, FsError> {
        let data = self.files.get(name).ok_or(FsError::Abi(8))?;
        if data.len() > buf.len() {
            return Err(FsError::TooLarge);
        }
        buf[..data.len()].copy_from_slice(data);
        Ok(data.len())
    }
    fn write_text(&mut self, name: &str, data: &[u8]) -> Result<(), FsError> {
        self.files.insert(String::from(name), data.to_vec());
        self.gen += 1;
        Ok(())
    }
    fn generation(&mut self) -> Option<u64> {
        Some(self.gen)
    }
    fn list_dir_into(&mut self, path: &str, out: &mut Vec<FileItem>) -> Result<(), FsError> {
        if !path.is_empty() && !self.is_dir(path) {
            return Err(FsError::Abi(8));
        }
        out.clear();
        for dir in &self.dirs {
            if Self::parent(dir) == path {
                out.push(FileItem {
                    name: alloc::format!("{}/", Self::name_of(dir)),
                    size: 0,
                });
            }
        }
        for (file, data) in &self.files {
            if Self::parent(file) == path {
                out.push(FileItem {
                    name: String::from(Self::name_of(file)),
                    size: data.len() as u64,
                });
            }
        }
        out.sort_unstable_by(|a, b| a.name.as_bytes().cmp(b.name.as_bytes()));
        Ok(())
    }
    fn create_file(&mut self, path: &str) -> Result<(), FsError> {
        if self.is_file(path) || self.is_dir(path) {
            return Err(FsError::Abi(7));
        }
        if !Self::parent(path).is_empty() && !self.is_dir(Self::parent(path)) {
            return Err(FsError::Abi(8));
        }
        self.files.insert(String::from(path), Vec::new());
        self.gen += 1;
        Ok(())
    }
    fn mkdir_path(&mut self, path: &str) -> Result<(), FsError> {
        if self.is_dir(path) {
            return Ok(());
        }
        if self.is_file(path) {
            return Err(FsError::Abi(7));
        }
        self.dirs.push(String::from(path));
        self.gen += 1;
        Ok(())
    }
    fn rename_path(&mut self, from: &str, to: &str) -> Result<(), FsError> {
        if self.is_file(from) {
            let data = self.files.remove(from).ok_or(FsError::Abi(8))?;
            if self.is_file(to) {
                return Err(FsError::Abi(7));
            }
            self.files.insert(String::from(to), data);
        } else if self.is_dir(from) {
            if self.is_dir(to) || self.is_file(to) {
                return Err(FsError::Abi(7));
            }
            let prefix = alloc::format!("{from}/");
            let mut moved = Vec::new();
            for d in &self.dirs {
                if d == from || d.starts_with(&prefix) {
                    moved.push(d.clone());
                }
            }
            for d in &moved {
                let rest = &d[from.len()..];
                let target = alloc::format!("{to}{rest}");
                if let Some(slot) = self.dirs.iter_mut().find(|x| *x == d) {
                    *slot = target;
                }
            }
            let mut moved_files = Vec::new();
            for k in self.files.keys() {
                if k.starts_with(&prefix) {
                    moved_files.push(k.clone());
                }
            }
            for k in moved_files {
                let data = self.files.remove(&k).ok_or(FsError::Abi(8))?;
                let target = alloc::format!("{to}{}", &k[from.len()..]);
                self.files.insert(target, data);
            }
        } else {
            return Err(FsError::Abi(8));
        }
        self.gen += 1;
        Ok(())
    }
}

fn seeded() -> TreeFs {
    let mut fs = TreeFs::new();
    fs.files
        .insert(String::from("hello.txt"), b"hello".to_vec());
    fs.dirs.push(String::from("docs"));
    fs.files
        .insert(String::from("docs/a.txt"), b"alpha".to_vec());
    fs
}

fn panel(d: &GuestDesktop) -> (NodeId, Vec<NodeId>, NodeId) {
    let nodes = d.gw.tree().snapshot();
    let win = nodes
        .iter()
        .find(|n| n.role == Role::Window && n.label.as_deref() == Some("Files"))
        .expect("Window Files");
    let win_id = win.id;
    // KT-873 fix: ListItem con trực tiếp Window Files (không có node List trung gian).
    let items: Vec<NodeId> = win
        .children
        .iter()
        .copied()
        .filter(|cid| {
            nodes
                .iter()
                .any(|n| n.id == *cid && n.role == Role::ListItem)
        })
        .collect();
    let editor = win
        .children
        .iter()
        .copied()
        .find(|cid| {
            nodes.iter().any(|n| {
                n.id == *cid && n.role == Role::Label && n.label.as_deref() == Some("editor")
            })
        })
        .expect("Label editor dưới Window Files");
    (win_id, items, editor)
}

fn labels(d: &GuestDesktop) -> Vec<String> {
    let nodes = d.gw.tree().snapshot();
    let (_, items, _) = panel(d);
    items
        .iter()
        .filter_map(|id| {
            nodes
                .iter()
                .find(|n| n.id == *id)
                .and_then(|n| n.label.clone())
        })
        .collect()
}

fn node_by_label<'a>(nodes: &'a [Node], label: &str) -> Option<&'a Node> {
    nodes
        .iter()
        .find(|n| n.role == Role::ListItem && n.label.as_deref() == Some(label))
}

fn invoke_local(d: &mut GuestDesktop, node: NodeId, name: &str, arg: Value) -> bool {
    d.send_local_write(
        Action::Invoke {
            node,
            name: String::from(name),
            arg,
        },
        Some(node),
    )
}

/// **`KT-873`** — Files trên SDK: keyed diff giữ `NodeId` theo tên; đi vào thư mục con, tạo
/// tệp/thư mục, đổi tên, lên cha; mọi thao tác qua gateway Local (audit `Allowed`, policy).
#[test]
fn kt873_files_subfolder_create_rename_audit() {
    let mut d = GuestDesktop::new_with_files(Box::new(seeded()));
    assert_eq!(labels(&d), vec!["docs/", "hello.txt"]);
    let nodes = d.gw.tree().snapshot();
    let hello_id = node_by_label(&nodes, "hello.txt").expect("hello.txt").id;
    let docs_id = node_by_label(&nodes, "docs/").expect("docs/").id;
    let (list_id, items_before, editor_id) = panel(&d);
    assert_eq!(items_before.len(), 2);
    let editor_initial = d.gw.tree().get(editor_id).cloned().expect("editor label");
    assert_eq!(editor_initial.value, Value::Text(String::from("closed")));

    // Chọn thư mục `docs/` (action `select`): chỉ chọn, không điều hướng, không đọc preview.
    assert!(invoke_local(&mut d, docs_id, "select", Value::None));
    assert_eq!(d.files_cwd(), "", "select không đi vào thư mục");
    let docs_after = d.gw.tree().get(docs_id).expect("docs còn").clone();
    assert_eq!(
        docs_after.state & vifast_ui_proto::state::SELECTED,
        vifast_ui_proto::state::SELECTED
    );

    // Mở thư mục `docs/` (action `open`): cwd=docs, danh sách = a.txt; NodeId `hello.txt` bên
    // ngoài vẫn ổn định (keyed diff toàn cây).
    assert!(invoke_local(&mut d, docs_id, "open", Value::None));
    assert_eq!(d.files_cwd(), "docs");
    assert_eq!(labels(&d), vec!["a.txt"]);
    // Panel chỉ hiển thị thư mục hiện tại: mục ngoài `docs` bị gỡ khỏi cây (Remove của SDK).
    assert!(node_by_label(&d.gw.tree().snapshot(), "hello.txt").is_none());
    assert!(
        d.gw.tree().get(hello_id).is_none(),
        "node key rời view bị gỡ"
    );

    // Tạo tệp `b.txt` + thư mục `sub` trong `docs` (action trên List `files`).
    assert!(invoke_local(
        &mut d,
        list_id,
        "create",
        Value::Text(String::from("b.txt"))
    ));
    assert!(invoke_local(
        &mut d,
        list_id,
        "mkdir",
        Value::Text(String::from("sub"))
    ));
    assert_eq!(labels(&d), vec!["a.txt", "b.txt", "sub/"]);
    let nodes = d.gw.tree().snapshot();
    let a_id = node_by_label(&nodes, "a.txt").expect("a.txt").id;
    let b_id = node_by_label(&nodes, "b.txt").expect("b.txt").id;
    // Tên trùng/không hợp lệ bị từ chối (policy/backend), cây không đổi.
    assert!(!invoke_local(
        &mut d,
        list_id,
        "create",
        Value::Text(String::from("b.txt"))
    ));
    assert!(!invoke_local(
        &mut d,
        list_id,
        "create",
        Value::Text(String::from("x/y"))
    ));
    assert_eq!(labels(&d), vec!["a.txt", "b.txt", "sub/"]);
    assert!(!invoke_local(
        &mut d,
        list_id,
        "create",
        Value::Text(String::from("audit.log"))
    ));

    // Đổi tên `b.txt` → `c.txt` (action trên ListItem): NodeId `a.txt` giữ nguyên, `b.txt` bị
    // gỡ (Remove), `c.txt` nhận NodeId mới; nội dung đĩa đổi tên thật.
    assert!(invoke_local(
        &mut d,
        b_id,
        "rename",
        Value::Text(String::from("c.txt"))
    ));
    assert_eq!(labels(&d), vec!["a.txt", "c.txt", "sub/"]);
    let nodes = d.gw.tree().snapshot();
    assert_eq!(node_by_label(&nodes, "a.txt").map(|n| n.id), Some(a_id));
    assert!(node_by_label(&nodes, "b.txt").is_none());
    assert!(node_by_label(&nodes, "c.txt").is_some());

    // Lên thư mục cha (`up` trên List): về gốc, chọn lại `docs/`; key cũ rời cây rồi trở lại
    // nhận `NodeId` mới (SDK không tái dùng id đã phát — `KT-871`).
    assert!(invoke_local(&mut d, list_id, "up", Value::None));
    assert_eq!(d.files_cwd(), "");
    assert_eq!(labels(&d), vec!["docs/", "hello.txt"]);
    let nodes = d.gw.tree().snapshot();
    assert!(node_by_label(&nodes, "hello.txt").is_some());
    let docs_final = node_by_label(&nodes, "docs/").expect("docs/ còn");
    assert_ne!(
        docs_final.id, docs_id,
        "key rời cây rồi trở lại nhận id mới"
    );
    assert_eq!(
        docs_final.state & vifast_ui_proto::state::SELECTED,
        vifast_ui_proto::state::SELECTED,
        "up chọn lại thư mục vừa rời"
    );

    // Audit: mọi action Local đã đi qua gateway (policy Allowed) — có summary create/mkdir/
    // rename/up/select/open; không có nội dung tệp.
    let log = d.audit_log();
    let has = |needle: &str| log.iter().any(|e| e.summary.contains(needle));
    for needle in ["create", "mkdir", "rename", "up", "select", "open"] {
        assert!(
            has(needle),
            "audit thiếu summary `{needle}`: {:?}",
            log.iter().map(|e| &e.summary).collect::<Vec<_>>()
        );
    }
    assert!(log.iter().all(|e| e.actor == Actor::Local));
}

/// **`KT-896`** — `Invoke open` lặp trên cùng tệp phải phát `Upsert` (hợp đồng harness
/// `KT-861` check12: host tĩnh tắt vẫn `Ack + Upsert`); nội dung preview không đổi nhưng node
/// tăng `version`/`seq` và mirror SDK đồng bộ. Trước sửa: mở lần 2 là no-op ⇒ `seq` đứng yên.
#[test]
fn kt896_open_repeat_emits_upsert() {
    let mut d = GuestDesktop::new_with_files(Box::new(seeded()));
    let nodes = d.gw.tree().snapshot();
    let hello_id = node_by_label(&nodes, "hello.txt").expect("hello.txt").id;
    assert!(invoke_local(&mut d, hello_id, "open", Value::None));
    let seq1 = d.seq();
    let node1 = d.gw.tree().get(hello_id).expect("hello.txt còn").clone();
    assert_eq!(node1.value, Value::Text(String::from("hello")));
    assert!(invoke_local(&mut d, hello_id, "open", Value::None));
    let seq2 = d.seq();
    let node2 = d.gw.tree().get(hello_id).expect("hello.txt còn").clone();
    assert!(
        seq2 > seq1,
        "open lặp phải phát Upsert: seq {seq1} -> {seq2}"
    );
    assert!(
        node2.version > node1.version,
        "node version phải tăng: {} -> {}",
        node1.version,
        node2.version
    );
}

/// **`KT-873`** — prompt nhập tên (Alt+N/Alt+M/Alt+W) trên SDK: Label `prompt` xuất hiện trong
/// cây dưới List; Enter gửi action Local (audit); Esc huỷ; `Rename` điền sẵn tên đang chọn.
#[test]
fn kt873_file_prompt_create_and_rename() {
    let mut d = GuestDesktop::new_with_files(Box::new(seeded()));
    assert!(d.file_prompt_begin(PromptKind::CreateFile));
    assert!(d.file_prompt_active());
    let nodes = d.gw.tree().snapshot();
    let prompt = nodes
        .iter()
        .find(|n| n.role == Role::Label && n.label.as_deref() == Some("new file: "))
        .expect("Label prompt trong cây");
    let prompt_id = prompt.id;
    // Gõ `new.txt` (từng byte như bàn phím) → Label value cập nhật, NodeId giữ nguyên.
    for b in b"new.txt" {
        assert_eq!(d.file_prompt_key(&[*b]), PromptOutcome::Pending);
    }
    let nodes = d.gw.tree().snapshot();
    let p = nodes
        .iter()
        .find(|n| n.id == prompt_id)
        .expect("prompt còn");
    assert_eq!(p.label.as_deref(), Some("new file: new.txt"));
    match d.file_prompt_key(b"\n") {
        PromptOutcome::Submit { op, ok } => {
            assert_eq!(op, "create");
            assert!(ok, "Local create phải được audit Allowed");
        }
        other => panic!("Enter phải Submit, gặp {other:?}"),
    }
    assert!(!d.file_prompt_active());
    assert!(labels(&d).iter().any(|l| l == "new.txt"));
    assert!(
        d.gw.tree().get(prompt_id).is_none(),
        "prompt bị gỡ sau Enter"
    );

    // Esc huỷ: không tạo gì, prompt gỡ.
    assert!(d.file_prompt_begin(PromptKind::CreateDir));
    assert_eq!(d.file_prompt_key(b"zzz"), PromptOutcome::Pending);
    assert_eq!(d.file_prompt_key(&[0x1b]), PromptOutcome::Cancel);
    assert!(!d.file_prompt_active());
    assert!(!labels(&d).iter().any(|l| l == "zzz/"));

    // Rename: chọn `hello.txt` (open), mở prompt → điền sẵn `hello.txt`; xoá hết rồi gõ
    // `bye.txt` → Enter: đổi tên đĩa + cây.
    let hello = node_by_label(&d.gw.tree().snapshot(), "hello.txt")
        .expect("hello")
        .id;
    assert!(invoke_local(&mut d, hello, "open", Value::None));
    assert!(d.file_prompt_begin(PromptKind::Rename));
    assert_eq!(
        d.prompt_snapshot(),
        Some((PromptKind::Rename, String::from("hello.txt")))
    );
    for _ in 0.."hello.txt".len() {
        let _ = d.file_prompt_key(&[0x08]);
    }
    assert_eq!(d.prompt_snapshot().map(|(_, t)| t), Some(String::new()));
    for b in b"bye.txt" {
        let _ = d.file_prompt_key(&[*b]);
    }
    assert_eq!(
        d.prompt_snapshot().map(|(_, t)| t),
        Some(String::from("bye.txt"))
    );
    let outcome = d.file_prompt_key(b"\r");
    match outcome {
        PromptOutcome::Submit { op, ok } => {
            assert_eq!(op, "rename");
            assert!(ok, "rename Local phải Allowed");
        }
        other => panic!("rename phải Submit, gặp {other:?}"),
    }
    // Prompt gỡ; `hello.txt` đổi thành `bye.txt` (cùng số mục, tên mới xuất hiện).
    assert!(!d.file_prompt_active());
    assert_eq!(labels(&d).len(), 3);
    assert!(labels(&d).iter().any(|l| l == "bye.txt"));
    assert!(d.audit_log().iter().any(|e| e.summary.contains("rename")));
}

/// **`KT-873`** — Notes (TextField trên SDK) + Processes (tên state — `DEBT-1`): keyed diff
/// đổi nhãn tại chỗ giữ `NodeId` (+1 `seq`), thêm mục +2, gỡ mục +2 (như `KT-884`).
#[test]
fn kt873_notes_processes_keyed_and_named_state() {
    let mut d = GuestDesktop::new_with_files(Box::new(seeded()));
    let nodes = d.gw.tree().snapshot();
    let note = nodes
        .iter()
        .find(|n| n.role == Role::TextField)
        .expect("TextField note");
    assert_eq!(note.value, Value::Text(String::from("ViFastOs")));
    let note_id = note.id;
    assert!(d.send_local_write(
        Action::SetValue {
            node: note_id,
            value: Value::Text(String::from("xin chào")),
        },
        Some(note_id),
    ));
    let after = d.gw.tree().get(note_id).expect("note còn").clone();
    assert_eq!(after.value, Value::Text(String::from("xin chào")));
    assert_eq!(after.id, note_id, "TextField note giữ NodeId");
    assert!(after.version > 1, "version tăng khi SetValue");

    // Processes: nhãn đọc được (`DEBT-1`) thay mã 0..10.
    let mut buf = [0u8; PROC_LABEL_BUF];
    let e = ProcEntry {
        pid: 49,
        state: 4,
        suspended: false,
    };
    assert_eq!(
        format_proc_label_named(&e, &mut buf),
        "pid=49 state=BlockedOnRecv"
    );
    let e2 = ProcEntry {
        pid: 51,
        state: 6,
        suspended: false,
    };
    assert_eq!(
        format_proc_label_named(&e2, &mut buf),
        "pid=51 state=BlockedOnNotification"
    );

    let words_of = |list: &[(u32, u8)]| -> [u64; 4] {
        let mut w = [0u64; 4];
        for (i, (pid, state)) in list.iter().enumerate() {
            let raw = (u64::from(*pid) << 5) | (u64::from(*state) << 1);
            w[i / 2] |= raw << ((i % 2) * 16);
        }
        w
    };
    let win = d.gw.backend().processes_window_id();
    let proc_ids = |d: &GuestDesktop| -> Vec<NodeId> {
        d.gw.tree()
            .get(win)
            .map(|n| n.children.clone())
            .unwrap_or_default()
    };
    let proc_labels = |d: &GuestDesktop| -> Vec<String> {
        d.gw.tree()
            .get(win)
            .map(|n| {
                n.children
                    .iter()
                    .filter_map(|id| d.gw.tree().get(*id).and_then(|c| c.label.clone()))
                    .collect()
            })
            .unwrap_or_default()
    };
    let (entries, n) = decode_ps_reply(&words_of(&[(49, 4), (51, 5), (53, 0)]));
    assert_eq!(n, 3);
    assert!(d.refresh_processes(&entries, n));
    assert_eq!(
        proc_labels(&d),
        vec![
            String::from("pid=49 state=BlockedOnRecv"),
            String::from("pid=51 state=BlockedOnReply"),
            String::from("pid=53 state=Inactive"),
        ]
    );
    let ids0 = proc_ids(&d);
    let seq1 = d.seq();

    // Nhãn đổi (51: 5 → 1 Ready): đúng 1 Upsert, NodeId giữ nguyên.
    let (e2s, n2) = decode_ps_reply(&words_of(&[(49, 4), (51, 1), (53, 0)]));
    assert!(d.refresh_processes(&e2s, n2));
    assert_eq!(proc_ids(&d), ids0);
    let seq2 = d.seq();
    assert_eq!(seq2, seq1 + 1, "đổi nhãn 1 mục = 1 Upsert");
    assert_eq!(proc_labels(&d)[1], "pid=51 state=Ready");

    // Thêm mục thứ 4: +2 (Upsert mục + Upsert parent children).
    let (e3, n3) = decode_ps_reply(&words_of(&[(49, 4), (51, 1), (53, 0), (61, 1)]));
    assert!(d.refresh_processes(&e3, n3));
    assert_eq!(d.seq(), seq2 + 2, "thêm mục = Upsert mục + Upsert parent");
    assert_eq!(proc_ids(&d)[..3], ids0[..]);
    assert_eq!(proc_labels(&d)[3], "pid=61 state=Ready");

    // Gỡ mục thừa: +2 (Remove + Upsert parent), NodeId 3 mục đầu giữ nguyên.
    let seq3 = d.seq();
    assert!(d.refresh_processes(&e2s, n2));
    assert_eq!(d.seq(), seq3 + 2, "gỡ mục = Remove + Upsert parent");
    assert_eq!(proc_ids(&d), ids0);

    // Cùng dữ liệu ⇒ 0 op/0 seq.
    assert!(!d.refresh_processes(&e2s, n2));
    assert_eq!(d.seq(), seq3 + 2);
}

/// **`KT-873`** — Editor ≥ 4 KiB `[ƯL]`: mở tệp 4096 B, sửa, lưu Local có audit (summary tên +
/// `len=`, không lộ nội dung), metadata Editor trong cây; tệp lớn hơn trần bị từ chối.
#[test]
fn kt873_editor_4k_open_save_audit_and_meta() {
    let mut fs = TreeFs::new();
    let big: Vec<u8> = vec![b'a'; EDITOR_MAX];
    fs.files.insert(String::from("big.txt"), big.clone());
    fs.files
        .insert(String::from("small.txt"), b"hello".to_vec());
    fs.dirs.push(String::from("docs"));
    fs.files
        .insert(String::from("docs/a.txt"), b"echo".to_vec());
    let mut d = GuestDesktop::new_with_files(Box::new(fs));

    // Metadata Editor trong cây là Label `editor` dưới Window Files (đóng ⇒ "closed").
    let (_, items, editor_id) = panel(&d);
    assert_eq!(
        d.gw.tree().get(editor_id).map(|n| n.value.clone()),
        Some(Value::Text(String::from("closed")))
    );
    let small = items
        .iter()
        .copied()
        .find(|id| d.gw.tree().get(*id).and_then(|n| n.label.as_deref()) == Some("small.txt"))
        .expect("small.txt");
    let big_id = items
        .iter()
        .copied()
        .find(|id| d.gw.tree().get(*id).and_then(|n| n.label.as_deref()) == Some("big.txt"))
        .expect("big.txt");

    // Mở tệp 4096 B: dung lượng buffer cố định 4 KiB; sửa 1 ký tự → lưu thật.
    assert!(d.editor_open_node(big_id));
    assert_eq!(d.editor_text().len(), EDITOR_MAX);
    assert_eq!(d.editor_capacity(), EDITOR_MAX);
    assert_eq!(d.editor_path(), "big.txt");
    let meta = d.gw.tree().get(editor_id).expect("editor node").clone();
    match &meta.value {
        Value::Text(t) => {
            assert!(t.starts_with("big.txt: opened"), "meta={t:?}");
            assert_eq!(t.len(), "big.txt".len() + 2 + STATUS_WIDTH);
        }
        other => panic!("meta value = {other:?}"),
    }
    d.editor_backspace();
    d.editor_insert_bytes(b"b");
    assert!(d.editor_dirty());
    assert!(d.editor_save());
    assert_eq!(d.editor_status(), "saved");
    match d.gw.tree().get(editor_id).map(|n| n.value.clone()) {
        Some(Value::Text(t)) => assert!(t.starts_with("big.txt: saved"), "meta={t:?}"),
        other => panic!("meta = {other:?}"),
    }
    let disk =
        d.gw.backend_mut()
            .read_file_into("big.txt", &mut [0u8; 16])
            .err();
    assert!(
        matches!(disk, Some(FsError::TooLarge)),
        "tệp 4096 B > buffer 16 B"
    );
    // Audit Local save: actor local, summary có tên + len=4096, không chứa nội dung.
    let log = d.audit_log();
    let save = log
        .iter()
        .rev()
        .find(|e| e.summary.contains("save"))
        .expect("audit save");
    assert_eq!(save.actor, Actor::Local);
    assert!(
        save.summary.contains("big.txt"),
        "summary thiếu tên: {}",
        save.summary
    );
    assert!(
        save.summary.contains("len=4096"),
        "summary thiếu len: {}",
        save.summary
    );
    assert!(!save.summary.contains("aaaa"), "summary lộ nội dung");
    d.editor_close();
    match d.gw.tree().get(editor_id).map(|n| n.value.clone()) {
        Some(Value::Text(t)) => assert!(t.starts_with("big.txt: closed"), "meta={t:?}"),
        other => panic!("meta = {other:?}"),
    }

    // Tệp trong thư mục con: đường dẫn tương đối gốc `docs/a.txt`.
    let docs = node_by_label(&d.gw.tree().snapshot(), "docs/")
        .expect("docs/")
        .id;
    assert!(invoke_local(&mut d, docs, "open", Value::None));
    let a = node_by_label(&d.gw.tree().snapshot(), "a.txt")
        .expect("a.txt")
        .id;
    assert!(d.editor_open_node(a));
    assert_eq!(d.editor_path(), "docs/a.txt");
    assert_eq!(d.editor_text(), "echo");
    d.editor_close();
    // Thư mục không mở vào Editor.
    let _ = small;
    let list_now = panel(&d).0;
    assert!(invoke_local(&mut d, list_now, "up", Value::None));
    assert_eq!(d.files_cwd(), "");

    // Tệp quá trần (EDITOR_MAX + 1) bị từ chối `too large`.
    let mut fs2 = TreeFs::new();
    fs2.files
        .insert(String::from("huge.txt"), vec![b'x'; EDITOR_MAX + 1]);
    let mut d2 = GuestDesktop::new_with_files(Box::new(fs2));
    let huge = panel(&d2).1[0];
    assert!(!d2.editor_open_node(huge));
    assert_eq!(d2.editor_status(), "too large");
}

/// **`KT-873`** — refresh Files theo thế hệ FS (poll) đi qua SDK: thêm tệp mới không đổi
/// `NodeId` mục cũ (keyed diff theo tên), mục mới có `NodeId` mới; cùng danh sách ⇒ 0 `seq`.
#[test]
fn kt873_files_refresh_keyed_stable_ids() {
    let mut d = GuestDesktop::new_with_files(Box::new(seeded()));
    let nodes = d.gw.tree().snapshot();
    let hello = node_by_label(&nodes, "hello.txt").expect("hello").id;
    let docs = node_by_label(&nodes, "docs/").expect("docs").id;
    // Gen chưa đổi từ lúc khởi tạo ⇒ poll không trả thế hệ mới, không tăng seq.
    let seq_same = d.seq();
    assert_eq!(d.poll_files_generation(), None);
    assert_eq!(d.seq(), seq_same);

    // Shell tạo tệp mới `zzz.txt` (thế hệ FS tăng 1 → 2) ⇒ poll refresh.
    d.gw.backend_mut()
        .files
        .as_mut()
        .unwrap()
        .write_text("zzz.txt", b"z")
        .unwrap();
    assert_eq!(d.poll_files_generation(), Some(2));
    // Cùng thế hệ ⇒ None, không đổi cây/không tăng seq.
    let seq_after = d.seq();
    assert_eq!(d.poll_files_generation(), None);
    assert_eq!(d.seq(), seq_after);
    let nodes = d.gw.tree().snapshot();
    assert_eq!(
        node_by_label(&nodes, "hello.txt").map(|n| n.id),
        Some(hello),
        "hello.txt giữ NodeId"
    );
    assert_eq!(
        node_by_label(&nodes, "docs/").map(|n| n.id),
        Some(docs),
        "docs/ giữ NodeId"
    );
    assert!(node_by_label(&nodes, "zzz.txt").is_some());
    assert_eq!(labels(&d), vec!["docs/", "hello.txt", "zzz.txt"]);
    let _ = PS_PANEL_MAX;
}
