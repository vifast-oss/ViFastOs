// SPDX-License-Identifier: MIT OR Apache-2.0
//! Ứng dụng mẫu `DemoWorkspace` (Terminal + File Manager ngữ nghĩa, `no_std + alloc`):
//! chạy trên host (`tools/vifast-uigw`) để phát triển UI/agent mà không cần boot kernel.

use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use vifast_ui_proto::{Action, Actor, NodeId, Role, Value};

use vifast_gateway_core::fs::{parent_of, FsRequest, FsSink};
use vifast_gateway_core::gateway::AppBackend;
use vifast_gateway_core::store::TreeStore;

/// **`KT-822`** — giới hạn dòng lệnh của shell guest: `user/programs/shell.rs` (`MAX_LINE = 64`)
/// tính theo **byte UTF-8 cho cả dòng** (`write <path> <text>` gồm cả đường dẫn). Gateway dùng
/// cùng con số để từ chối sớm bằng thông báo rõ (fail-closed, **không** cắt xén âm thầm — K7).
pub const SHELL_MAX_LINE_BYTES: usize = 64;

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
    /// **`KT-741`** — đường Files **có cấu trúc** (`fs.vidl`/`fssrv`) cho File Manager guest.
    /// Có sink ⇒ thao tác tệp gửi [`FsRequest`] thay vì dựng lệnh shell; không có ⇒ đường shell
    /// `KT-822` giữ nguyên (không hồi quy U1).
    fs_sink: Option<Box<dyn FsSink>>,
    /// **G2-hosted** — nút tệp do **guest** phát lên (`Files (guest)`), ánh xạ `node → đường dẫn`.
    /// Không có nó thì nút guest là "chỉ đọc": bấm `delete` sẽ rơi vào nhánh demo và bị từ chối.
    /// **`KT-822`** — kèm **loại** mục (`f`/`d`/`l`): `d` mở bằng `cd <full> + ls`, `f` mở bằng
    /// `cat <full>`; đường dẫn là **tuyệt đối trên guest** (gồm cả `cwd`).
    guest_files: alloc::collections::BTreeMap<NodeId, (char, String)>,
    /// **`KT-822`** — nút `List` của `Files (guest)` (nhận `up`/`mkdir`/`create`) và `cwd` hiện tại
    /// của guest (gốc `/` cho tới khi hub báo `cd`/`pwd`/`ls path=`).
    guest_list_node: Option<NodeId>,
    guest_cwd: String,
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
            fs_sink: None,
            guest_files: alloc::collections::BTreeMap::new(),
            guest_list_node: None,
            guest_cwd: String::from("/"),
            live,
        }
    }

    /// Cắm đích chuyển lệnh terminal ra ngoài (console thật). Không cắm ⇒ chạy demo cục bộ.
    /// Đăng ký một nút tệp của guest (do adapter `Files (guest)` tạo) với đường dẫn trên FS guest.
    pub fn register_guest_file(&mut self, node: NodeId, path: String) {
        self.register_guest_entry(node, 'f', path);
    }

    /// **`KT-822`** — đăng ký một mục guest kèm loại (`f`/`d`/`l`) và đường dẫn tuyệt đối.
    pub fn register_guest_entry(&mut self, node: NodeId, kind: char, path: String) {
        self.guest_files.insert(node, (kind, path));
    }

    /// **`KT-822`** — nút `List` của `Files (guest)` nhận `up`/`mkdir`/`create`.
    pub fn set_guest_list(&mut self, node: NodeId) {
        self.guest_list_node = Some(node);
    }

    /// **`KT-822`** — `cwd` hiện tại của guest (do hub cập nhật từ `cd`/`pwd`/`ls path=`).
    pub fn set_guest_cwd(&mut self, cwd: String) {
        self.guest_cwd = cwd;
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

    /// **`KT-741`** — cắm đích nhận yêu cầu Files **có cấu trúc** (fs.vidl/fssrv). Không cắm ⇒
    /// thao tác File Manager guest đi đường shell cũ (`KT-822`) — không hồi quy.
    pub fn set_fs_sink(&mut self, sink: Box<dyn FsSink>) {
        self.fs_sink = Some(sink);
    }

    /// Gửi một [`FsRequest`] tới sink có cấu trúc; chưa cắm ⇒ `Err` rõ (không gửi nửa chừng).
    fn dispatch_fs(&mut self, req: FsRequest) -> Result<(), String> {
        match self.fs_sink.as_mut() {
            Some(sink) => {
                sink.send_fs(req);
                Ok(())
            }
            None => Err(String::from(
                "chưa nối đường FS có cấu trúc (FsSink) — không gửi được yêu cầu tới fssrv",
            )),
        }
    }

    /// `true` ⇔ File Manager guest đang đi đường Files có cấu trúc (`FsSink` đã cắm).
    fn has_fs(&self) -> bool {
        self.fs_sink.is_some()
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

    /// **`KT-822`** — gửi một dãy lệnh đã kiểm (`MAX_LINE`, không xuống dòng) ra console guest.
    /// Không có sink ⇒ `Err` rõ ràng, **không gửi nửa chừng** (đã dựng lệnh xong mới gửi).
    fn dispatch_guest(&mut self, cmds: &[String]) -> Result<(), String> {
        let Some(sink) = self.sink.as_mut() else {
            return Err(String::from(
                "chưa nối console guest (CommandSink) — không gửi được lệnh tới guest",
            ));
        };
        for cmd in cmds {
            sink.send_command(cmd);
        }
        Ok(())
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

// ---------------------------------------------------------------------------------------------
// **`KT-822`** — dựng lệnh shell guest cho File Manager. Mọi lệnh đi qua đây đều được kiểm
// **fail-closed** theo giới hạn của `user/programs/shell.rs`: `MAX_LINE = 64` byte cho **cả dòng**
// (byte UTF-8, tính cả đường dẫn) và shell chỉ nhận **một dòng** (không `\n`/`\r`). Không bao giờ
// cắt bớt dữ liệu — sai là `Err` (gateway phát `Rejected::App`) và **không gửi** lệnh nào.
// ---------------------------------------------------------------------------------------------

/// Tham số `arg` của `Invoke` dạng `Value::Text` (thiếu/sai kiểu ⇒ lỗi rõ).
fn guest_text_arg(arg: &Value) -> Result<&str, String> {
    match arg {
        Value::Text(s) => Ok(s.as_str()),
        _ => Err(String::from(
            "thiếu tham số: hành động này cần `arg = Value::Text(...)`",
        )),
    }
}

/// Tên một mục (tệp/thư mục) trong một thư mục: khác rỗng, không khoảng trắng/ký tự điều khiển,
/// không chứa `/`, không phải `.`/`..` (shell tách tham số theo dấu cách nên tên có dấu cách sẽ
/// làm `write`/`mv` ghi nhầm tệp — từ chối thay vì đoán).
fn guest_check_name(name: &str, what: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err(format!("{what} rỗng"));
    }
    if name == "." || name == ".." || name.contains('/') {
        return Err(format!(
            "{what} `{name}` không hợp lệ: không dùng `.`/`..` hay chứa `/`"
        ));
    }
    if name.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(format!(
            "{what} `{name}` không hợp lệ: không được chứa khoảng trắng/ký tự điều khiển"
        ));
    }
    Ok(())
}

/// Kiểm một dòng lệnh gửi shell guest: không `\n`/`\r`, và tổng độ dài **byte UTF-8** ≤
/// [`SHELL_MAX_LINE_BYTES`] (`user/programs/shell.rs` `MAX_LINE`). Vượt ⇒ `Err` có thông báo rõ,
/// **không** cắt xén (K7).
fn guest_validate_line(cmd: &str) -> Result<(), String> {
    if cmd.contains('\n') || cmd.contains('\r') {
        return Err(String::from(
            "lệnh chứa ký tự xuống dòng (`\\n`/`\\r`): shell guest chỉ nhận một dòng — không cắt bớt",
        ));
    }
    if cmd.len() > SHELL_MAX_LINE_BYTES {
        let verb = cmd.split(' ').next().unwrap_or("");
        return Err(format!(
            "lệnh `{verb}` dài {} byte vượt giới hạn {} byte của shell (`MAX_LINE`, tính cả đường dẫn) — không cắt bớt; rút ngắn nội dung/đường dẫn",
            cmd.len(),
            SHELL_MAX_LINE_BYTES
        ));
    }
    Ok(())
}

/// Dựng dòng `write <path> <text>`; từ chối rõ nếu nội dung rỗng/xuống dòng hoặc vượt `MAX_LINE`.
fn guest_write_command(path: &str, text: &str) -> Result<String, String> {
    if path.is_empty() || path.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(format!(
            "đường dẫn `{path}` không hợp lệ cho `write` (chứa khoảng trắng/ký tự điều khiển)"
        ));
    }
    if text.is_empty() {
        return Err(String::from(
            "nội dung rỗng: shell `write` từ chối nội dung rỗng — dùng `truncate <path> 0` để xoá nội dung",
        ));
    }
    if text.contains('\n') || text.contains('\r') {
        return Err(String::from(
            "nội dung chứa ký tự xuống dòng (`\\n`/`\\r`): shell guest chỉ nhận một dòng — không cắt bớt",
        ));
    }
    let cmd = format!("write {path} {text}");
    guest_validate_line(&cmd)?;
    Ok(cmd)
}

/// Dãy lệnh lưu nội dung tệp: `write <path> <text>` + `sync`; nội dung rỗng ⇒ `truncate <path> 0`
/// + `sync` (shell `write` từ chối nội dung rỗng nên không gửi dòng vô nghĩa xuống console).
fn guest_save_commands(path: &str, text: &str) -> Result<Vec<String>, String> {
    if path.is_empty() || path.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(format!(
            "đường dẫn `{path}` không hợp lệ cho ghi tệp (chứa khoảng trắng/ký tự điều khiển)"
        ));
    }
    let cmd = if text.is_empty() {
        let cmd = format!("truncate {path} 0");
        guest_validate_line(&cmd)?;
        cmd
    } else {
        guest_write_command(path, text)?
    };
    Ok(alloc::vec![cmd, String::from("sync")])
}

/// `create` nhận `arg = "tên\nnội dung"`; thiếu dấu phân cách/nội dung rỗng ⇒ lỗi rõ (shell `write`
/// không tạo được tệp nội dung rỗng).
fn guest_split_create(raw: &str) -> Result<(&str, &str), String> {
    match raw.split_once('\n') {
        Some((name, content)) if !content.is_empty() => Ok((name, content)),
        Some(_) => Err(String::from(
            "tạo tệp trên guest cần nội dung khác rỗng — gửi `create` với `tên\\nnội dung`",
        )),
        None => Err(String::from(
            "`create` thiếu nội dung: gửi `create` với `tên\\nnội dung` (shell `write` từ chối nội dung rỗng)",
        )),
    }
}

/// `cwd` + tên → đường dẫn tuyệt đối (gốc `/` không nhân đôi dấu `/`).
fn guest_join_path(cwd: &str, name: &str) -> String {
    if name.starts_with('/') {
        return String::from(name);
    }
    let base = cwd.trim_end_matches('/');
    if base.is_empty() {
        format!("/{name}")
    } else {
        format!("{base}/{name}")
    }
}

/// Thư mục cha của một đường dẫn tuyệt đối (`/` với gốc).
fn guest_parent_path(path: &str) -> String {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        return String::from("/");
    }
    match trimmed.rfind('/') {
        Some(0) | None => String::from("/"),
        Some(i) => String::from(&trimmed[..i]),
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
                // **`KT-822`**: thêm `cd`/`ls` cho thư mục (`d`), `save`/`rename` cho tệp (`f`).
                if let Some((kind, path)) = self.guest_files.get(node).cloned() {
                    match name.as_str() {
                        "open" if kind == 'd' => {
                            // **`KT-741`** — đường fs.vidl: chỉ gửi `List(path)`; hub/adapter
                            // fssrv trả danh sách có cấu trúc (tên/kind/size) — không `cd`/`ls`.
                            if self.has_fs() {
                                self.dispatch_fs(FsRequest::List { path: path.clone() })?;
                                return Ok(format!("→ fssrv: list {path}"));
                            }
                            let cmds = [format!("cd {path}"), String::from("ls")];
                            for cmd in &cmds {
                                guest_validate_line(cmd)?;
                            }
                            self.dispatch_guest(&cmds)?;
                            return Ok(format!("→ guest: cd {path} + ls"));
                        }
                        "open" => {
                            // **`KT-741`** — đọc tệp qua fs.vidl (`read`), không `cat` text shell.
                            if self.has_fs() {
                                self.dispatch_fs(FsRequest::Read { path: path.clone() })?;
                                tree.update_node(self.preview_node, |n| {
                                    n.label = Some(format!("Preview: {path}"));
                                    n.value = Value::Text(format!("(đang đọc qua fssrv — {path})"));
                                });
                                return Ok(format!("→ fssrv: read {path}"));
                            }
                            let cmd = format!("cat {path}");
                            guest_validate_line(&cmd)?;
                            match self.sink.as_mut() {
                                Some(sink) => sink.send_command(&cmd),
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
                                // Nội dung `cat` nằm ở Terminal cho tới khi hub bắt được marker
                                // `# shell: cat ok bytes=<n>` và đổ đúng nội dung vào Preview.
                                n.value =
                                    Value::Text(format!("(nội dung hiện ở Terminal — cat {path})"));
                            });
                            return Ok(format!("→ guest: cat {path}"));
                        }
                        "delete" => {
                            // **`KT-741`** — xoá qua fs.vidl (`unlink`) rồi làm mới danh sách.
                            if self.has_fs() {
                                self.dispatch_fs(FsRequest::Remove { path: path.clone() })?;
                                self.guest_files.remove(node);
                                tree.remove_subtree(*node);
                                let cwd = self.guest_cwd.clone();
                                self.dispatch_fs(FsRequest::List { path: cwd })?;
                                return Ok(format!("→ fssrv: remove {path}"));
                            }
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
                        "save" => {
                            let content = guest_text_arg(arg)?;
                            // **`KT-741`** — ghi đè qua fs.vidl (`unlink`+`open`+`write`+`sync`
                            // phía FilesService): nhận nội dung bất kỳ (kể cả `\n`/rỗng), không
                            // bị `MAX_LINE = 64` của shell; sau đó `List(cwd)` để cây khớp đĩa.
                            if self.has_fs() {
                                self.dispatch_fs(FsRequest::Write {
                                    path: path.clone(),
                                    data: String::from(content),
                                })?;
                                let cwd = self.guest_cwd.clone();
                                self.dispatch_fs(FsRequest::List { path: cwd })?;
                                return Ok(format!(
                                    "→ fssrv: write {path} ({} byte)",
                                    content.len()
                                ));
                            }
                            let cmds = guest_save_commands(&path, content)?;
                            self.dispatch_guest(&cmds)?;
                            return Ok(format!("→ guest: {}", cmds.join(" + ")));
                        }
                        "rename" => {
                            let new_name = guest_text_arg(arg)?;
                            guest_check_name(new_name, "tên mới")?;
                            let new_path = guest_join_path(&guest_parent_path(&path), new_name);
                            // **`KT-741`** — đổi tên qua fs.vidl (`rename`) + làm mới danh sách.
                            if self.has_fs() {
                                self.dispatch_fs(FsRequest::Rename {
                                    from: path.clone(),
                                    to: new_path.clone(),
                                })?;
                                let cwd = self.guest_cwd.clone();
                                self.dispatch_fs(FsRequest::List { path: cwd })?;
                                return Ok(format!("→ fssrv: rename {path} {new_path}"));
                            }
                            let cmd = format!("mv {path} {new_path}");
                            guest_validate_line(&cmd)?;
                            let cmds = [cmd];
                            self.dispatch_guest(&cmds)?;
                            return Ok(format!("→ guest: {}", cmds[0]));
                        }
                        _ => {}
                    }
                }
                // **`KT-822`** — `List` của `Files (guest)`: `up`/`mkdir`/`create`.
                if Some(*node) == self.guest_list_node {
                    match name.as_str() {
                        "up" => {
                            // **`KT-741`** — lên thư mục cha = `List(parent)` qua fs.vidl.
                            if self.has_fs() {
                                let path = parent_of(&self.guest_cwd);
                                self.dispatch_fs(FsRequest::List { path: path.clone() })?;
                                return Ok(format!("→ fssrv: list {path} (lên thư mục cha)"));
                            }
                            let cmds = [String::from("cd .."), String::from("ls")];
                            self.dispatch_guest(&cmds)?;
                            return Ok(format!("→ guest: cd .. + ls (cwd {})", self.guest_cwd));
                        }
                        "mkdir" => {
                            let dir = guest_text_arg(arg)?;
                            guest_check_name(dir, "tên thư mục")?;
                            let full = guest_join_path(&self.guest_cwd, dir);
                            // **`KT-741`** — tạo thư mục qua fs.vidl (`mkdir`) + `List(cwd)`.
                            if self.has_fs() {
                                self.dispatch_fs(FsRequest::Mkdir { path: full.clone() })?;
                                let cwd = self.guest_cwd.clone();
                                self.dispatch_fs(FsRequest::List { path: cwd })?;
                                return Ok(format!("→ fssrv: mkdir {full}"));
                            }
                            let cmd = format!("mkdir {full}");
                            guest_validate_line(&cmd)?;
                            let cmds = [cmd];
                            self.dispatch_guest(&cmds)?;
                            return Ok(format!("→ guest: {}", cmds[0]));
                        }
                        "create" => {
                            let raw = guest_text_arg(arg)?;
                            let (fname, content) = guest_split_create(raw)?;
                            guest_check_name(fname, "tên tệp")?;
                            let full = guest_join_path(&self.guest_cwd, fname);
                            // **`KT-741`** — tạo tệp qua fs.vidl (`write`) + `List(cwd)`.
                            if self.has_fs() {
                                self.dispatch_fs(FsRequest::Write {
                                    path: full.clone(),
                                    data: String::from(content),
                                })?;
                                let cwd = self.guest_cwd.clone();
                                self.dispatch_fs(FsRequest::List { path: cwd })?;
                                return Ok(format!(
                                    "→ fssrv: write {full} ({} byte)",
                                    content.len()
                                ));
                            }
                            let cmds = guest_save_commands(&full, content)?;
                            self.dispatch_guest(&cmds)?;
                            return Ok(format!("→ guest: {}", cmds.join(" + ")));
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
                    let raw = guest_text_arg(arg)?;
                    if self.live {
                        // **`KT-822`** — guest thật: tạo tệp = `write <path> <nội dung>` + `sync`;
                        // arg là `tên\nnội dung` (shell `write` từ chối nội dung rỗng nên KT-821
                        // gửi `write /<tên> ` thiếu nội dung là lỗi — nay fail-closed rõ ràng).
                        let (fname, content) = guest_split_create(raw)?;
                        guest_check_name(fname, "tên tệp")?;
                        let full = guest_join_path(&self.guest_cwd, fname);
                        // **`KT-741`** — cùng đường fs.vidl khi có `FsSink`.
                        if self.has_fs() {
                            self.dispatch_fs(FsRequest::Write {
                                path: full.clone(),
                                data: String::from(content),
                            })?;
                            let cwd = self.guest_cwd.clone();
                            self.dispatch_fs(FsRequest::List { path: cwd })?;
                            return Ok(format!("→ fssrv: write {full} ({} byte)", content.len()));
                        }
                        let cmds = guest_save_commands(&full, content)?;
                        self.dispatch_guest(&cmds)?;
                        return Ok(format!("→ guest: {}", cmds.join(" + ")));
                    }
                    let (fname, content) = match raw.split_once('\n') {
                        Some((n, c)) => (n.trim(), c),
                        None => (raw.trim(), ""),
                    };
                    if fname.is_empty() {
                        return Err(String::from("tên tệp rỗng"));
                    }
                    if self.files.contains_key(fname) {
                        return Err(format!("tệp `{fname}` đã tồn tại"));
                    }
                    self.seed_file(tree, fname, content);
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
