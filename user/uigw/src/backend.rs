// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-863`** — `DesktopBackend`: cây desktop (Terminal/Files/Processes), action Files
//! (`open`/`delete`/`save`) và hàng đợi `Resize` cố định chờ `termsrv`.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

use vifast_gateway_core::store::TreeStore;
use vifast_gateway_core::{AppBackend, FsError};
use vifast_ui_proto::{Action, Actor, NodeId, Role, Value};

use crate::files_fs::{DesktopFs, FileItem, PREVIEW_MAX};
use crate::text::{slice_to_string, MAX_TEXT};

/// **`KT-841b`** — số yêu cầu `Resize` tối đa chờ `termsrv` áp dụng (hàng đợi cố định, **0 heap**).
/// Một slot UART 24 B chứa tối đa vài frame; `termsrv` gom theo lô ngắn nên 16 là dư, mà đầy thì
/// từ chối `busy` (fail-closed) thay vì ghi đè yêu cầu đã `Ack`.
pub const PENDING_RESIZE_MAX: usize = 16;

/// Backend desktop nhỏ cho guest.
pub struct DesktopBackend {
    terminal: NodeId,
    files_window: NodeId,
    /// **`KT-884`** — Window Processes (panel 2): con `ListItem` là các process thật do
    /// `refresh_processes` dựng từ `PS_REPLY` (≤ 8 ô, xem `proc_panel`).
    processes_window: NodeId,
    /// **`KT-884`** — số mục Processes đã dựng (cache cho panel Native; cây là nguồn sự thật).
    pub(crate) proc_count: usize,
    selected_file: Option<NodeId>,
    term_text: String,
    /// KT-835: backend Files thật; `None` ⇒ danh sách rỗng (fail-closed, KT-881 — không fixture).
    pub(crate) files: Option<Box<dyn DesktopFs>>,
    /// **`KT-843`** — bộ đệm danh sách `/` tái dùng giữa các lần refresh (0 alloc khi ổn định).
    files_cache: Vec<FileItem>,
    /// **`KT-841b`** — nút `Label "size"` con của `Role::Terminal` (giá trị `"<cols>x<rows>"`).
    size_node: NodeId,
    /// **`KT-841b`** — yêu cầu `Resize` gateway đã duyệt quyền, chờ `termsrv` xác nhận biên và
    /// áp dụng (`termsrv_qemu` lấy ra rồi gọi `TermSrv::resize`, sau đó `finish_resize`).
    /// Hàng đợi **cố định** theo thứ tự frame tới (nhiều frame có thể cùng một slot UART); trước
    /// đây là `Option` nên burst nhiều frame trong một lượt deserialize ghi đè nhau ⇒ mất resize.
    pub(crate) pending_resize: [(u32, u32); PENDING_RESIZE_MAX],
    pub(crate) pending_resize_head: u8,
    pub(crate) pending_resize_len: u8,
}

impl DesktopBackend {
    pub fn new() -> Self {
        Self {
            terminal: 0,
            files_window: 0,
            processes_window: 0,
            proc_count: 0,
            selected_file: None,
            term_text: String::from("ViFast desktop\n"),
            files: None,
            files_cache: Vec::new(),
            size_node: 0,
            pending_resize: [(0, 0); PENDING_RESIZE_MAX],
            pending_resize_head: 0,
            pending_resize_len: 0,
        }
    }

    /// KT-835: dựng backend với Files thật (dùng bởi `termsrv` khi có `fs.vidl`).
    pub fn with_files(files: Box<dyn DesktopFs>) -> Self {
        let mut backend = Self::new();
        backend.files = Some(files);
        backend
    }

    pub fn terminal_id(&self) -> NodeId {
        self.terminal
    }
    pub fn files_window_id(&self) -> NodeId {
        self.files_window
    }
    /// **`KT-884`** — nút `Window "Processes"` (panel 2 — `refresh_processes` điền mục con).
    pub fn processes_window_id(&self) -> NodeId {
        self.processes_window
    }
    pub fn selected_file(&self) -> Option<NodeId> {
        self.selected_file
    }
    /// **`KT-841b`** — nút `Label "size"` (kích thước logic của terminal trong cây semantic).
    pub fn size_node_id(&self) -> NodeId {
        self.size_node
    }

    /// **`KT-842`** — đọc tệp vào buffer caller (0 cấp phát) cho Editor.
    pub(crate) fn read_file_into(&mut self, name: &str, buf: &mut [u8]) -> Result<usize, FsError> {
        match self.files.as_mut() {
            Some(files) => files.read_file(name, buf),
            None => Err(FsError::BadPath),
        }
    }

    /// **`KT-842`** — ghi đè tệp (0 cấp phát); chặn cứng `audit.log` thêm một lớp ở backend.
    pub(crate) fn write_file(&mut self, name: &str, data: &[u8]) -> Result<(), FsError> {
        if name == "audit.log" || name == "/audit.log" {
            return Err(FsError::BadPath);
        }
        match self.files.as_mut() {
            Some(files) => files.write_text(name, data),
            None => Err(FsError::BadPath),
        }
    }

    fn set_term(&mut self, text: &str, tree: &mut TreeStore) {
        self.term_text.clear();
        let bytes = text.as_bytes();
        let start = bytes.len().saturating_sub(MAX_TEXT);
        self.term_text.push_str(&slice_to_string(&bytes[start..]));
        let t = self.term_text.clone();
        let term = self.terminal;
        if term != 0 {
            let _ = tree.update_node(term, |n| {
                n.value = Value::Text(t);
            });
        }
    }

    fn select_file(&mut self, node: NodeId, tree: &mut TreeStore) -> bool {
        let Some(n) = tree.get(node) else {
            return false;
        };
        if n.role != Role::ListItem {
            return false;
        }
        let old = self.selected_file;
        self.selected_file = Some(node);
        if let Some(old_id) = old {
            let _ = tree.update_node(old_id, |n| n.state &= !vifast_ui_proto::state::SELECTED);
        }
        let _ = tree.update_node(node, |n| n.state |= vifast_ui_proto::state::SELECTED);
        true
    }

    fn delete_file(&mut self, node: NodeId, tree: &mut TreeStore) -> bool {
        let Some(n) = tree.get(node) else {
            return false;
        };
        if n.role != Role::ListItem {
            return false;
        }
        if !tree.remove_subtree(node) {
            return false;
        }
        if self.selected_file == Some(node) {
            self.selected_file = None;
            // select first remaining file if any
            let files = self.files_window;
            if let Some(win) = tree.get(files) {
                let first = win.children.iter().copied().find(|&cid| {
                    tree.get(cid)
                        .map(|c| c.role == Role::ListItem)
                        .unwrap_or(false)
                });
                if let Some(fid) = first {
                    self.selected_file = Some(fid);
                    let _ = tree.update_node(fid, |n| n.state |= vifast_ui_proto::state::SELECTED);
                }
            }
        }
        true
    }

    /// **`KT-843`** (`DM-06`) — thế hệ Files hiện tại (chỉ đọc). `None` = backend không có
    /// watcher (mock/fixture) ⇒ termsrv không poll.
    pub(crate) fn files_generation(&mut self) -> Option<u64> {
        self.files.as_mut().and_then(|files| files.generation())
    }

    /// **`KT-843`** — dựng lại các mục con của cửa sổ Files từ `list_root_into` (tái dùng bộ đệm)
    /// dưới `tree`; **chỉ sửa cây khi danh sách nhìn thấy đổi** (tên hoặc thứ tự). Nội dung tệp
    /// đổi (same-size overwrite) không tạo mutation ⇒ 0 cấp phát/Upsert thừa; Native đọc lại
    /// preview khi mở. Trả `true` nếu cây đổi.
    pub(crate) fn refresh_files(&mut self, tree: &mut TreeStore) -> bool {
        let files_window = self.files_window;
        {
            let Some(files) = self.files.as_mut() else {
                return false;
            };
            if files.list_root_into(&mut self.files_cache).is_err() {
                return false;
            }
        }
        // So khớp danh sách con hiện tại với cache (0 clone/0 cấp phát).
        let mut same = true;
        let mut count = 0usize;
        let Some(window) = tree.get(files_window) else {
            return false;
        };
        for &child in &window.children {
            let Some(node) = tree.get(child) else {
                same = false;
                break;
            };
            if node.role != Role::ListItem {
                continue;
            }
            if count >= self.files_cache.len()
                || node.label.as_deref() != Some(self.files_cache[count].name.as_str())
            {
                same = false;
                break;
            }
            count += 1;
        }
        if same && count == self.files_cache.len() {
            return false;
        }
        // Danh sách đổi: bỏ các mục cũ rồi thêm lại theo thứ tự đã sắp của `list_root_into`.
        loop {
            let child = tree
                .get(files_window)
                .and_then(|window| window.children.first().copied());
            let Some(child) = child else {
                break;
            };
            if tree
                .get(child)
                .map(|node| node.role == Role::ListItem)
                .unwrap_or(false)
            {
                tree.remove_subtree(child);
            } else {
                break;
            }
        }
        let mut first: Option<NodeId> = None;
        for item in &self.files_cache {
            if let Some(node) = tree.add_node(
                files_window,
                Role::ListItem,
                Some(item.name.as_str()),
                Value::Text(String::new()),
                &["open", "delete", "save"],
            ) {
                if first.is_none() {
                    first = Some(node);
                }
            }
        }
        self.selected_file = first;
        if let Some(node) = first {
            let _ = tree.update_node(node, |n| n.state |= vifast_ui_proto::state::SELECTED);
        }
        true
    }
}

impl Default for DesktopBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl AppBackend for DesktopBackend {
    fn init(&mut self, tree: &mut TreeStore) {
        let root = tree.root();
        // **`KT-840`** — hình cây khớp mô hình 3 panel của `render_desktop`: ba `Window` đầu
        // (Terminal/Files/Processes) lần lượt chiếm panel 0/1/2; Terminal nằm **trong** Window
        // Terminal (trước đây là con trực tiếp của Root — renderer không có panel nào để vẽ).
        let term_window = tree
            .add_node(root, Role::Window, Some("Terminal"), Value::None, &[])
            .unwrap_or(1);
        let term = tree
            .add_node(
                term_window,
                Role::Terminal,
                Some("Terminal"),
                Value::Text(String::from("ViFast desktop\n")),
                &["set_value"],
            )
            .unwrap_or(term_window);
        let files = tree
            .add_node(root, Role::Window, Some("Files"), Value::None, &[])
            .unwrap_or(term);
        // **`KT-840`** — Window Processes **rỗng** lúc dựng: 2 mục demo `shell`/`termsrv` đã thử
        // và **bỏ** vì cây ≥9 nút làm `Gateway` phình thêm **8.192 B** heap (đo: ready 15.200 →
        // 23.392 B; đệm `Vec` 8→16 ô của gateway trên bump heap không thu hồi) ⇒ chặn U4-3.
        // **`KT-884`** — giờ Window này được điền **process thật** từ `PS_REPLY` qua
        // `DesktopBackend::refresh_processes` (tối đa 8 `ListItem`, chỉ mutation khi dữ liệu
        // đổi; không fixture, không parse `ps`/console). Lúc `init` vẫn rỗng (fail-closed tới
        // khi có bảng TCB thật); `panel_counts` của `termsrv` là [0, files, process].
        let processes = tree
            .add_node(root, Role::Window, Some("Processes"), Value::None, &[])
            .unwrap_or(files);
        // **`KT-883`** — **cửa sổ thứ 4** `Window "Text"` với `TextField` là **node trong cây**
        // (không phải field ngoài cây): renderer Native/Web vẽ cùng cây; giá trị mặc định
        // `ViFastOs`, `SetValue` cập nhật node (biên `MAX_INPUT_TEXT_BYTES`). IME/raw-key cho
        // field này nối ở `KT-880b` (không đổi hành vi bàn phím hiện có ở đây).
        let text_win = tree
            .add_node(root, Role::Window, Some("Text"), Value::None, &[])
            .unwrap_or(processes);
        let mut note_text = String::with_capacity(16);
        note_text.push_str("ViFastOs");
        let _ = tree
            .add_node(
                text_win,
                Role::TextField,
                Some("note"),
                Value::Text(note_text),
                &["set_value"],
            )
            .unwrap_or(text_win);
        // **`KT-841b`** — nút kích thước logic (Label "size", giá trị `<cols>x<rows>`), con của
        // Terminal; cấp **một lần** với capacity 16 B để mọi lần resize sau chỉ `clear()` +
        // `push_str` (0 cấp phát lại trên bump heap 64 KiB; giá trị dài nhất "256x128" = 7 B).
        let mut size_text = String::with_capacity(16);
        size_text.push_str("80x24");
        let size_node = tree
            .add_node(term, Role::Label, Some("size"), Value::Text(size_text), &[])
            .unwrap_or(term);
        self.size_node = size_node;
        self.terminal = term;
        self.files_window = files;
        self.processes_window = processes;
        self.term_text = String::from("ViFast desktop\n");
        // **`KT-881`** (`ADR-877-04` A3) — **không** gieo fixture `hello.txt`/`notes.txt` khi thiếu
        // FS: đường sản phẩm fail-closed (danh sách rỗng) thay vì dữ liệu giả. Fixture chỉ còn ở
        // test (dựng qua `DesktopBackend::with_files` với `DesktopFs` giả).
        // KT-835: danh sách tệp thật ở `/`; lỗi FS ⇒ danh sách rỗng (fail-soft, không panic).
        self.selected_file = None;
        // **`KT-843`** — nạp vào `files_cache` tái dùng; `list_root_into` lỗi ⇒ danh sách rỗng.
        let listed = match self.files.as_mut() {
            Some(files) => files.list_root_into(&mut self.files_cache).is_ok(),
            None => false,
        };
        if !listed {
            self.files_cache.clear();
        }
        let mut first: Option<NodeId> = None;
        for item in &self.files_cache {
            if let Some(node) = tree.add_node(
                files,
                Role::ListItem,
                Some(item.name.as_str()),
                Value::Text(String::new()),
                &["open", "delete", "save"],
            ) {
                if first.is_none() {
                    first = Some(node);
                }
            }
        }
        if let Some(id) = first {
            self.selected_file = Some(id);
            let _ = tree.update_node(id, |n| n.state |= vifast_ui_proto::state::SELECTED);
        }
    }

    fn handle(
        &mut self,
        action: &Action,
        _actor: Actor,
        tree: &mut TreeStore,
    ) -> Result<String, String> {
        match action {
            Action::Invoke { node, name, arg } => match name.as_str() {
                "open" | "select" => {
                    // KT-835: đọc nội dung thật (≤ PREVIEW_MAX) vào Value của node khi có FS.
                    if self.files.is_some()
                        && tree
                            .get(*node)
                            .map(|n| n.role == Role::ListItem)
                            .unwrap_or(false)
                    {
                        let file_name = tree.get(*node).and_then(|n| n.label.clone());
                        if let Some(file_name) = file_name {
                            let preview = match self.files.as_mut() {
                                Some(files) => files.read_preview(&file_name, PREVIEW_MAX),
                                None => Ok(Vec::new()),
                            };
                            match preview {
                                Ok(bytes) => {
                                    let text = slice_to_string(&bytes);
                                    let _ = tree.update_node(*node, |n| {
                                        n.value = Value::Text(text);
                                    });
                                }
                                Err(_) => return Err(String::from("read failed")),
                            }
                        }
                    }
                    if self.select_file(*node, tree) {
                        Ok(String::from("selected"))
                    } else {
                        Err(String::from("unknown node"))
                    }
                }
                "delete" | "remove" => {
                    // KT-835: xoá tệp thật trước, chỉ cập nhật cây khi FS thành công.
                    if self.files.is_some() {
                        if !tree
                            .get(*node)
                            .map(|n| n.role == Role::ListItem)
                            .unwrap_or(false)
                        {
                            return Err(String::from("unknown node"));
                        }
                        let file_name = tree.get(*node).and_then(|n| n.label.clone());
                        let Some(file_name) = file_name else {
                            return Err(String::from("unknown node"));
                        };
                        if file_name == "audit.log" {
                            return Err(String::from("protected"));
                        }
                        let removed = match self.files.as_mut() {
                            Some(files) => files.delete_root(&file_name),
                            None => Ok(()),
                        };
                        if removed.is_err() {
                            return Err(String::from("delete failed"));
                        }
                    }
                    if self.delete_file(*node, tree) {
                        Ok(String::from("deleted"))
                    } else {
                        Err(String::from("unknown node"))
                    }
                }
                // **`KT-842`** — ghi đè tệp từ action Gateway (Agent/Remote): Policy đã đòi
                // `NeedsConfirm` (tên `save` nằm trong `default_destructive()`), `Local` gọi
                // thẳng. Nội dung mới đi trong `arg = Value::Text`; ghi trước, cây giữ nguyên.
                "save" => {
                    if self.files.is_none() {
                        return Err(String::from("no fs"));
                    }
                    if !tree
                        .get(*node)
                        .map(|n| n.role == Role::ListItem)
                        .unwrap_or(false)
                    {
                        return Err(String::from("unknown node"));
                    }
                    let file_name = tree.get(*node).and_then(|n| n.label.clone());
                    let Some(file_name) = file_name else {
                        return Err(String::from("unknown node"));
                    };
                    if file_name == "audit.log" || file_name == "/audit.log" {
                        return Err(String::from("protected"));
                    }
                    let Value::Text(data) = arg else {
                        return Err(String::from("save needs text"));
                    };
                    // Một nguồn kiểm `audit.log` + ghi: dùng `write_file` (KT-842/866).
                    if self.write_file(&file_name, data.as_bytes()).is_err() {
                        return Err(String::from("save failed"));
                    }
                    Ok(String::from("saved"))
                }
                _ => Err(String::from("unknown action")),
            },
            Action::SetValue { node, value } => {
                if *node == self.terminal {
                    if let Value::Text(t) = value {
                        self.set_term(t, tree);
                        return Ok(String::from("terminal"));
                    }
                }
                // **`KT-883`** — TextField là node: `SetValue` cập nhật giá trị node (có biên
                // `MAX_INPUT_TEXT_BYTES` byte UTF-8; quá dài ⇒ từ chối có tên, giữ giá trị cũ).
                if tree
                    .get(*node)
                    .map(|n| n.role == Role::TextField)
                    .unwrap_or(false)
                {
                    return match value {
                        Value::Text(t) => {
                            if t.len() > vifast_ui_proto::MAX_INPUT_TEXT_BYTES {
                                Err(String::from("too_long"))
                            } else {
                                let _ = tree.update_node(*node, |n| {
                                    n.value = Value::Text(t.clone());
                                });
                                Ok(String::from("field"))
                            }
                        }
                        _ => Err(String::from("InvalidArgument")),
                    };
                }
                Ok(String::from("set"))
            }
            Action::Focus { node } => {
                let _ = self.select_file(*node, tree);
                Ok(String::from("focus"))
            }
            Action::Key { .. } => Ok(String::from("key")),
            // **`KT-879`** — input/IME do gateway xử lý trước backend (chưa nối Terminal/Editor ở
            // KT-879; đường thật là KT-880). Chạm tới đây là lỗi đường.
            Action::Input(_) => Err(String::from("input must be handled by gateway")),
            Action::Resize { cols, rows } => {
                // **`KT-841b`** — authority kiểm biên là `vifast-termsrv` (`valid_size`, cùng
                // nguồn với `TermSrv::resize`); biên sai ⇒ `Err("InvalidArgument")` ⇒ gateway
                // `Rejected(App("InvalidArgument"))`, state cũ giữ nguyên. Hợp lệ ⇒ xếp yêu cầu
                // chờ `termsrv` áp dụng (cây chỉ cập nhật sau khi `termsrv` xác nhận).
                if !vifast_termsrv::valid_size(*cols, *rows) {
                    return Err(String::from("InvalidArgument"));
                }
                if usize::from(self.pending_resize_len) >= PENDING_RESIZE_MAX {
                    // Hàng đợi đầy (authority chậm hơn burst): từ chối có tên, **không** ghi đè
                    // yêu cầu đã `Ack`; client retry được, state không lệch.
                    return Err(String::from("busy"));
                }
                let tail = (usize::from(self.pending_resize_head)
                    + usize::from(self.pending_resize_len))
                    % PENDING_RESIZE_MAX;
                self.pending_resize[tail] = (*cols, *rows);
                self.pending_resize_len += 1;
                // 0 cấp phát trên đường thành công (`String::new()` rỗng, không heap).
                Ok(String::new())
            }
            Action::Session(_) => Ok(String::from("session")),
        }
    }
}
