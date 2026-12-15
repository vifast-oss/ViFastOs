// SPDX-License-Identifier: MIT OR Apache-2.0
//! Ứng dụng mẫu `DemoWorkspace` (Terminal + File Manager ngữ nghĩa, `no_std + alloc`):
//! chạy trên host (`tools/vifast-uigw`) để phát triển UI/agent mà không cần boot kernel.

use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use vifast_ui_proto::{Action, Actor, NodeId, Role, Value};

use crate::gateway::AppBackend;
use crate::store::TreeStore;

/// Đích nhận lệnh terminal khi workspace chạy **nối console thật** (host: chardev QEMU).
/// Không có sink ⇒ `DemoWorkspace` xử lý cục bộ như cũ (24 test G0 giữ nguyên hành vi).
pub trait CommandSink: Send {
    fn send_command(&mut self, cmd: &str);
}

pub struct DemoWorkspace {
    pub term_node: NodeId,
    pub files_list_node: NodeId,
    pub preview_node: NodeId,
    files: BTreeMap<String, (NodeId, String)>,
    scrollback: Vec<String>,
    sink: Option<Box<dyn CommandSink>>,
    /// **G2-hosted** — nút tệp do **guest** phát lên (`Files (guest)`), ánh xạ `node → đường dẫn`.
    /// Không có nó thì nút guest là "chỉ đọc": bấm `delete` sẽ rơi vào nhánh demo và bị từ chối.
    guest_files: alloc::collections::BTreeMap<NodeId, String>,
    /// **`KT-821`** — chế độ **live** (`LiveGuestWorkspace`): không gieo tệp demo, không chạy lệnh
    /// cục bộ và không tạo tệp trong RAM; mọi thao tác đi qua `CommandSink` tới guest thật.
    live: bool,
}

impl Default for DemoWorkspace {
    fn default() -> Self {
        Self::new()
    }
}

impl DemoWorkspace {
    pub fn new() -> Self {
        Self::with_mode(false)
    }

    /// Workspace **live** (`KT-821`): dùng cho `hub --serial` (OS thật). Không có `README.txt`/
    /// `notes.txt` giả; `Terminal` và thao tác tệp chỉ đi qua [`CommandSink`]. Chỉ `live.rs` trong
    /// crate này dựng nó qua [`LiveGuestWorkspace`](crate::LiveGuestWorkspace).
    pub(crate) fn new_live() -> Self {
        Self::with_mode(true)
    }

    fn with_mode(live: bool) -> Self {
        Self {
            term_node: 0,
            files_list_node: 0,
            preview_node: 0,
            files: BTreeMap::new(),
            scrollback: Vec::new(),
            sink: None,
            guest_files: alloc::collections::BTreeMap::new(),
            live,
        }
    }

    /// Cắm đích chuyển lệnh terminal ra ngoài (console thật). Không cắm ⇒ chạy demo cục bộ.
    /// Đăng ký một nút tệp của guest (do adapter `Files (guest)` tạo) với đường dẫn trên FS guest.
    pub fn register_guest_file(&mut self, node: NodeId, path: String) {
        self.guest_files.insert(node, path);
    }

    /// Số nút tệp guest đang đăng ký (chẩn đoán rò rỉ map khi `ls` được nạp lại nhiều lần).
    pub fn guest_files_len(&self) -> usize {
        self.guest_files.len()
    }

    /// Dọn toàn bộ đăng ký tệp guest cũ. Adapter `Files (guest)` gọi trước khi đăng ký lô mới của
    /// một lần `ls`; các nút cũ đã bị `remove_subtree` khỏi cây nên giữ lại chỉ là rác.
    pub fn clear_guest_files(&mut self) {
        self.guest_files.clear();
    }

    pub fn set_command_sink(&mut self, sink: Box<dyn CommandSink>) {
        self.sink = Some(sink);
    }

    /// **`KT-823`** — gửi một lệnh shell thẳng ra console guest qua [`CommandSink`] (nút
    /// `System`/`kill`/`spawn` do tầng hub gọi). Không có sink ⇒ `Err` rõ ràng, không giả vờ gửi.
    pub fn send_guest_command(&mut self, cmd: &str) -> Result<(), String> {
        match self.sink.as_mut() {
            Some(sink) => {
                sink.send_command(cmd);
                Ok(())
            }
            None => Err(String::from(
                "chưa nối console guest (CommandSink) — không gửi được lệnh",
            )),
        }
    }

    fn seed_file(&mut self, tree: &mut TreeStore, name: &str, content: &str) -> Option<NodeId> {
        let id = tree.add_node(
            self.files_list_node,
            Role::ListItem,
            Some(name),
            Value::Text(format!("{} B", content.len())),
            &["open", "delete"],
        )?;
        self.files
            .insert(String::from(name), (id, String::from(content)));
        Some(id)
    }

    fn push_term(&mut self, tree: &mut TreeStore, line: String) {
        self.scrollback.push(line);
        while self.scrollback.len() > 64 {
            self.scrollback.remove(0);
        }
        let joined = self.scrollback.join("\n");
        tree.update_node(self.term_node, |n| {
            n.value = Value::Text(joined);
        });
    }

    fn run_command(
        &mut self,
        cmd: &str,
        actor: Actor,
        tree: &mut TreeStore,
    ) -> Result<String, String> {
        let trimmed = cmd.trim();
        self.push_term(tree, format!("[{actor:?}]$ {trimmed}"));
        let mut parts = trimmed.splitn(3, ' ');
        let verb = parts.next().unwrap_or("");
        let arg1 = parts.next().unwrap_or("");
        let arg2 = parts.next().unwrap_or("");

        let out = match verb {
            "" => String::new(),
            "help" => String::from("lệnh: help, echo <text>, ls, cat <file>, write <file> <text>, rm <file>, ps, clear"),
            "echo" => {
                let rest = trimmed.strip_prefix("echo").unwrap_or("").trim();
                String::from(rest)
            }
            "ls" => {
                let names: Vec<&str> = self.files.keys().map(String::as_str).collect();
                names.join("  ")
            }
            "cat" => match self.files.get(arg1) {
                Some((_, body)) => body.clone(),
                None => return Err(format!("không tìm thấy tệp `{arg1}`")),
            },
            "write" => {
                if arg1.is_empty() {
                    return Err(String::from("thiếu tên tệp"));
                }
                if let Some((nid, body)) = self.files.get_mut(arg1) {
                    *body = String::from(arg2);
                    let len_str = format!("{} B", body.len());
                    let id = *nid;
                    tree.update_node(id, |n| n.value = Value::Text(len_str));
                } else {
                    self.seed_file(tree, arg1, arg2);
                }
                format!("đã ghi {arg1} ({} B)", arg2.len())
            }
            "rm" | "delete" => {
                let Some((nid, _)) = self.files.remove(arg1) else {
                    return Err(format!("không tìm thấy tệp `{arg1}`"));
                };
                tree.remove_subtree(nid);
                format!("đã xoá {arg1}")
            }
            "ps" => String::from("PID 1 procsrv | PID 2 namesrv | PID 3 fssrv | PID 4 uigw (hosted-demo)"),
            "clear" => {
                self.scrollback.clear();
                tree.update_node(self.term_node, |n| n.value = Value::Text(String::new()));
                return Ok(String::from("cleared"));
            }
            other => return Err(format!("lệnh lạ `{other}` (gõ `help`)")),
        };
        if !out.is_empty() {
            self.push_term(tree, out.clone());
        }
        Ok(out)
    }
}

impl AppBackend for DemoWorkspace {
    fn init(&mut self, tree: &mut TreeStore) {
        let root = tree.root();
        let term_win = tree
            .add_node(root, Role::Window, Some("Terminal"), Value::None, &[])
            .unwrap_or(root);
        let (term_label, term_initial) = if self.live {
            // Live: console guest thật đổ vào nút này qua `HostedServer::append_console`; không
            // gieo chữ demo.
            ("ViFastOs Shell (Live Guest)", "")
        } else {
            (
                "ViFastOs Shell (Hosted Demo)",
                "ViFastOs Headless UI Gateway (G0) — gõ `help`",
            )
        };
        self.term_node = tree
            .add_node(
                term_win,
                Role::Terminal,
                Some(term_label),
                Value::Text(String::from(term_initial)),
                &["run"],
            )
            .unwrap_or(term_win);
        if !self.live {
            self.scrollback.push(String::from(term_initial));
        }

        let files_win = tree
            .add_node(root, Role::Window, Some("Files"), Value::None, &[])
            .unwrap_or(root);
        self.files_list_node = tree
            .add_node(files_win, Role::List, Some("/"), Value::None, &["create"])
            .unwrap_or(files_win);
        self.preview_node = tree
            .add_node(
                files_win,
                Role::Label,
                Some("Preview"),
                Value::Text(String::from("(chọn tệp để xem)")),
                &[],
            )
            .unwrap_or(files_win);

        if !self.live {
            self.seed_file(
                tree,
                "README.txt",
                "Chào mừng tới ViFastOs Headless UI Gateway!",
            );
            self.seed_file(
                tree,
                "notes.txt",
                "Dòng 1: kernel tiến hoá theo Demand Ticket.",
            );
        }
    }

    fn handle(
        &mut self,
        action: &Action,
        actor: Actor,
        tree: &mut TreeStore,
    ) -> Result<String, String> {
        match action {
            Action::Invoke { node, name, arg } => {
                // **G2-hosted**: thao tác trên tệp do guest phát lên ⇒ chuyển thành lệnh shell thật
                // (`cat`/`rm`). Không có nhánh này thì file manager chỉ là ảnh chụp một chiều.
                if let Some(path) = self.guest_files.get(node).cloned() {
                    match name.as_str() {
                        "open" => {
                            match self.sink.as_mut() {
                                Some(sink) => sink.send_command(&format!("cat {path}")),
                                // Live: không có guest thì từ chối rõ, không giả vờ đã gửi.
                                None if self.live => {
                                    return Err(String::from(
                                        "chưa nối console guest (CommandSink) — không gửi được cat",
                                    ))
                                }
                                None => {}
                            }
                            tree.update_node(self.preview_node, |n| {
                                n.label = Some(format!("Preview: {path}"));
                                // Nội dung `cat` nằm ở Terminal (guest đổ ra console) — Preview chỉ
                                // trỏ đường, không giữ nội dung tệp demo cũ gây hiểu lầm.
                                n.value =
                                    Value::Text(format!("(nội dung hiện ở Terminal — cat {path})"));
                            });
                            return Ok(format!("→ guest: cat {path}"));
                        }
                        "delete" => {
                            match self.sink.as_mut() {
                                Some(sink) => sink.send_command(&format!("rm {path}")),
                                None if self.live => {
                                    return Err(String::from(
                                        "chưa nối console guest (CommandSink) — không gửi được rm",
                                    ))
                                }
                                None => {}
                            }
                            self.guest_files.remove(node);
                            tree.remove_subtree(*node);
                            return Ok(format!("→ guest: rm {path}"));
                        }
                        _ => {}
                    }
                }
                if *node == self.term_node && name == "run" {
                    let cmd = match arg {
                        Value::Text(s) => s.as_str(),
                        _ => "",
                    };
                    if let Some(sink) = self.sink.as_mut() {
                        sink.send_command(cmd);
                        return Ok(format!("→ guest: {cmd}"));
                    }
                    if self.live {
                        return Err(String::from(
                            "chưa nối console guest (CommandSink) — lệnh chưa được gửi",
                        ));
                    }
                    return self.run_command(cmd, actor, tree);
                }
                if *node == self.files_list_node && name == "create" {
                    let fname = match arg {
                        Value::Text(s) if !s.trim().is_empty() => s.trim(),
                        _ => return Err(String::from("tên tệp rỗng")),
                    };
                    if self.live {
                        // Guest thật: tạo tệp phải thành lệnh shell (`write`), **không** gieo vào
                        // map `files` trong RAM. Lệnh được gửi nguyên văn tới guest; v1 `write`
                        // cần nội dung khác rỗng nên guest từ chối fail-closed (`thieu noi dung`)
                        // — KT-822 thay bằng form `write <path> <text>` + `sync` có nội dung.
                        if fname.chars().any(|c| c.is_whitespace() || c.is_control()) {
                            return Err(format!(
                                "tên `{fname}` không hợp lệ: không được chứa khoảng trắng/ký tự điều khiển"
                            ));
                        }
                        let Some(sink) = self.sink.as_mut() else {
                            return Err(String::from(
                                "chưa nối console guest (CommandSink) — chưa tạo được tệp",
                            ));
                        };
                        let cmd = format!("write /{fname} ");
                        sink.send_command(&cmd);
                        return Ok(format!("→ guest: {cmd}"));
                    }
                    if self.files.contains_key(fname) {
                        return Err(format!("tệp `{fname}` đã tồn tại"));
                    }
                    self.seed_file(tree, fname, "");
                    return Ok(format!("đã tạo {fname}"));
                }
                // Hành động trên từng ListItem tệp
                let found_name = self
                    .files
                    .iter()
                    .find(|(_, (nid, _))| *nid == *node)
                    .map(|(k, _)| k.clone());
                if let Some(fname) = found_name {
                    match name.as_str() {
                        "open" => {
                            let body = self
                                .files
                                .get(&fname)
                                .map(|(_, b)| b.clone())
                                .unwrap_or_default();
                            tree.update_node(self.preview_node, |n| {
                                n.label = Some(format!("Preview: {fname}"));
                                n.value = Value::Text(body.clone());
                            });
                            return Ok(body);
                        }
                        "delete" => {
                            if let Some((nid, _)) = self.files.remove(&fname) {
                                tree.remove_subtree(nid);
                            }
                            return Ok(format!("đã xoá {fname}"));
                        }
                        _ => {}
                    }
                }
                Err(format!("không xử lý được `{name}` trên nút {node}"))
            }
            _ => Err(String::from("hành động không hỗ trợ trong DemoWorkspace")),
        }
    }
}
