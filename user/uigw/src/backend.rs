// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-863`** — `DesktopBackend`: cây desktop (Terminal/Files/Processes/Text), action Files
//! (`open`/`delete`/`save` + **`KT-873`** `create`/`mkdir`/`up`/`rename`/`select`) và hàng đợi
//! `Resize` cố định chờ `termsrv`.
//!
//! **`KT-873`** — Files/Processes/Editor/Notes dựng qua SDK Elm [`crate::elm_desktop`]
//! (`vifast-ui-elm`); Terminal giữ ngoài SDK (đường nóng `KT-831`/`KT-841b` 0 đổi).

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

use vifast_gateway_core::store::TreeStore;
use vifast_gateway_core::{AppBackend, FsError};
use vifast_ui_proto::{Action, Actor, NodeId, Role, Value};

use crate::elm_desktop::{
    DesktopElm, DesktopState, EditorMeta, Msg, PanelItem, ProcRow, Prompt, PromptKind, NAME_MAX,
};
use crate::files_fs::{DesktopFs, FileItem, PREVIEW_MAX};
use crate::text::{slice_to_string, MAX_TEXT};

/// **`KT-841b`** — số yêu cầu `Resize` tối đa chờ `termsrv` áp dụng (hàng đợi cố định, **0 heap**).
/// Một slot UART 24 B chứa tối đa vài frame; `termsrv` gom theo lô ngắn nên 16 là dư, mà đầy thì
/// từ chối `busy` (fail-closed) thay vì ghi đè yêu cầu đã `Ack`.
pub const PENDING_RESIZE_MAX: usize = 16;

/// **`KT-899`** — trần byte lệnh `run` Web/Agent xếp chờ `termsrv` bơm vào shell (gồm `\n`).
/// Hàng đợi cố định trong backend, **0 heap**; vượt trần ⇒ từ chối `too_long` (fail-closed).
pub const MAX_TERMINAL_RUN: usize = 160;

/// Backend desktop nhỏ cho guest.
pub struct DesktopBackend {
    terminal: NodeId,
    files_window: NodeId,
    /// **`KT-884`** — Window Processes (panel 2): con `ListItem` là các process thật do
    /// `refresh_processes` dựng từ `PS_REPLY` (≤ 8 ô, xem `proc_panel`).
    pub(crate) processes_window: NodeId,
    /// **`KT-884`** — số mục Processes đã dựng (cache cho panel Native; cây là nguồn sự thật).
    pub(crate) proc_count: usize,
    selected_file: Option<NodeId>,
    term_text: String,
    /// KT-835: backend Files thật; `None` ⇒ danh sách rỗng (fail-closed, KT-881 — không fixture).
    pub(crate) files: Option<Box<dyn DesktopFs>>,
    /// **`KT-843`** — bộ đệm danh sách thư mục tái dùng giữa các lần refresh (0 alloc khi ổn định).
    files_cache: Vec<FileItem>,
    /// **`KT-841b`** — nút `Label "size"` con của `Role::Terminal` (giá trị `"<cols>x<rows>"`).
    size_node: NodeId,
    /// **`KT-873`** — app Elm của Files/Processes/Editor/Notes (state + keyed diff SDK).
    /// `Box` để cấu trúc `Gateway<DesktopBackend>` không phình trên stack `Desktop::init`
    /// (stack termsrv 7 trang sát đáy — đo fault Write 0x400f8f38 khi để thẳng).
    elm: Option<Box<DesktopElm>>,
    /// **compat `app-rig-kt872`** — giữ `NodeId` app root=10 của cây cũ (KT-872 harness):
    /// ẩn Label editor lúc boot + id SDK nhảy cao sau frame đầu.
    pub(crate) legacy_ids: bool,
    /// **`KT-841b`** — yêu cầu `Resize` gateway đã duyệt quyền, chờ `termsrv` xác nhận biên và
    /// áp dụng (`termsrv_qemu` lấy ra rồi gọi `TermSrv::resize`, sau đó `finish_resize`).
    /// Hàng đợi **cố định** theo thứ tự frame tới (nhiều frame có thể cùng một slot UART); trước
    /// đây là `Option` nên burst nhiều frame trong một lượt deserialize ghi đè nhau ⇒ mất resize.
    pub(crate) pending_resize: [(u32, u32); PENDING_RESIZE_MAX],
    pub(crate) pending_resize_head: u8,
    pub(crate) pending_resize_len: u8,
    /// **`KT-899`** — byte lệnh `run` đã qua gateway, chờ `termsrv` `push_input` xuống shell.
    pending_run: [u8; MAX_TERMINAL_RUN],
    pending_run_len: u8,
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
            elm: None,
            legacy_ids: false,
            pending_resize: [(0, 0); PENDING_RESIZE_MAX],
            pending_resize_head: 0,
            pending_resize_len: 0,
            pending_run: [0u8; MAX_TERMINAL_RUN],
            pending_run_len: 0,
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

    /// **`KT-899`** — byte lệnh `run` đang chờ (đọc, không clone); `termsrv` copy ra rồi
    /// [`Self::consume_run`] theo số byte `push_input` đã nhận.
    pub(crate) fn pending_run(&self) -> &[u8] {
        &self.pending_run[..usize::from(self.pending_run_len)]
    }

    /// **`KT-899`** — bỏ `n` byte đầu đã bơm vào shell khỏi hàng đợi `run`.
    pub(crate) fn consume_run(&mut self, n: usize) {
        let len = usize::from(self.pending_run_len);
        let n = n.min(len);
        if n == 0 {
            return;
        }
        self.pending_run.copy_within(n..len, 0);
        self.pending_run_len = (len - n) as u8;
    }

    /// **`KT-899`** — nhận `Invoke run` trên node Terminal: xếp `cmd + '\n'` vào hàng đợi
    /// cố định; node khác/arg sai/vượt trần ⇒ lỗi có tên (gateway trả `Rejected(App)`).
    fn queue_terminal_run(&mut self, node: NodeId, arg: &Value) -> Result<String, String> {
        if node != self.terminal {
            return Err(String::from("unknown action"));
        }
        let Value::Text(cmd) = arg else {
            return Err(String::from("InvalidArgument"));
        };
        if cmd.is_empty() {
            return Err(String::from("InvalidArgument"));
        }
        let need = cmd.len() + 1;
        let used = usize::from(self.pending_run_len);
        if need > MAX_TERMINAL_RUN - used {
            return Err(String::from("too_long"));
        }
        self.pending_run[used..used + cmd.len()].copy_from_slice(cmd.as_bytes());
        self.pending_run[used + cmd.len()] = b'\n';
        self.pending_run_len = (used + need) as u8;
        Ok(String::from("run"))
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
        if is_protected(name) {
            return Err(FsError::BadPath);
        }
        match self.files.as_mut() {
            Some(files) => files.write_text(name, data),
            None => Err(FsError::BadPath),
        }
    }

    /// **`KT-873`** — dựng Files/Processes/Text + Editor trên SDK Elm. Gọi **sau** `Desktop::init`
    /// (từ `rt_main`, khung init đã giải phóng): stack termsrv 7 trang sát đáy, dựng Elm trong
    /// `init` làm tràn guard (đo fault Write 0x400f8ff8).
    ///
    /// **`KT-880b` merge** — public cho test/host dựng `Gateway<DesktopBackend>` trực tiếp (như
    /// `GuestDesktop::new()` làm trong `boot_elm`); không đổi hành vi production.
    pub fn init_elm(&mut self, tree: &mut TreeStore) {
        self.ensure_elm(tree);
    }

    /// **compat `app-rig-kt872`** — bật giữ id cũ (gọi trước `boot_elm`).
    pub fn set_legacy_ids(&mut self, on: bool) {
        self.legacy_ids = on;
    }

    pub(crate) fn ensure_elm(&mut self, tree: &mut TreeStore) {
        if self.elm.is_some() {
            return;
        }
        // **compat `app-rig-kt872`** — cây trực tiếp kiểu trước KT-873 (không Elm): KT-872
        // harness đòi app root=10 + heap 64 KiB đủ cho relaunch (Ảnh sản phẩm không bật).
        if self.legacy_ids {
            self.init_legacy(tree);
            return;
        }
        let mut entries: Vec<PanelItem> = Vec::new();
        let listed = match self.files.as_mut() {
            Some(files) => files.list_dir_into("", &mut self.files_cache).is_ok(),
            None => false,
        };
        if listed {
            for item in &self.files_cache {
                entries.push(panel_item(item));
            }
        } else {
            self.files_cache.clear();
        }
        let mut state = DesktopState::new(entries, String::from("ViFastOs"));
        state.hide_editor = self.legacy_ids;
        let first_child = tree.next_id();
        if let Some(mut elm) = DesktopElm::new(state, tree, first_child, self.legacy_ids) {
            if elm.render_first(tree) {
                self.files_window = elm.files_window_id().unwrap_or(0);
                self.processes_window = elm.procs_window_id().unwrap_or(0);
                self.selected_file = elm.selected_node_id();
                self.elm = Some(Box::new(elm));
            }
        }
        // **`KT-883`** — cửa sổ 4 `Window "Text"` + TextField `note` do SDK dựng (`win-text`/`note`).
        // **`KT-881`** — không gieo fixture tệp khi thiếu FS (fail-closed, danh sách rỗng).
    }

    /// **compat `app-rig-kt872`** — dựng Files/Processes/Text trực tiếp như trước KT-873:
    /// đúng 9 node (root, Terminal window/term/size, Files, Processes, Text, note, hello) ⇒
    /// `tree.next_id() == 10` cho app root KT-872.
    fn init_legacy(&mut self, tree: &mut TreeStore) {
        let root = tree.root();
        let files_window = tree
            .add_node(root, Role::Window, Some("Files"), Value::None, &[])
            .unwrap_or(0);
        let processes = tree
            .add_node(root, Role::Window, Some("Processes"), Value::None, &[])
            .unwrap_or(0);
        let text_win = tree
            .add_node(root, Role::Window, Some("Text"), Value::None, &[])
            .unwrap_or(0);
        let mut note = String::with_capacity(16);
        note.push_str("ViFastOs");
        let _ = tree.add_node(
            text_win,
            Role::TextField,
            Some("note"),
            Value::Text(note),
            &["set_value"],
        );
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
        if let Some(id) = first {
            self.selected_file = Some(id);
            let _ = tree.update_node(id, |n| n.state |= vifast_ui_proto::state::SELECTED);
        }
        self.files_window = files_window;
        self.processes_window = processes;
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

    /// **`KT-843`** (`DM-06`) — thế hệ Files hiện tại (chỉ đọc). `None` = backend không có
    /// watcher (mock/fixture) ⇒ termsrv không poll.
    pub(crate) fn files_generation(&mut self) -> Option<u64> {
        self.files.as_mut().and_then(|files| files.generation())
    }

    // ---- **`KT-873`** — truy cập state Elm (Files/Processes/Editor/Notes) --------------------

    /// State hợp nhất của app SDK (None nếu chưa init / init lỗi fail-closed).
    pub(crate) fn elm_state(&self) -> Option<&DesktopState> {
        self.elm.as_ref().map(|elm| elm.state())
    }

    /// Số mục Files hiện có.
    pub(crate) fn file_len(&self) -> usize {
        self.elm_state().map(|s| s.entries.len()).unwrap_or(0)
    }

    /// `NodeId` của mục Files thứ `index` (theo key ngữ nghĩa trong mirror SDK).
    pub(crate) fn file_node_id(&self, index: usize) -> Option<NodeId> {
        self.elm.as_ref().and_then(|elm| elm.file_node_id(index))
    }

    /// Vị trí của một `NodeId` trong panel Files.
    pub(crate) fn file_index_of(&self, node: NodeId) -> Option<usize> {
        let elm = self.elm.as_ref()?;
        let len = elm.state().entries.len();
        (0..len).find(|&i| elm.file_node_id(i) == Some(node))
    }

    /// Thư mục hiện tại của panel Files (`""` = gốc).
    pub(crate) fn files_cwd(&self) -> &str {
        self.elm_state().map(|s| s.cwd.as_str()).unwrap_or("")
    }

    /// `NodeId` của node `List "files"` (đích của `create`/`mkdir`/`up`).
    pub(crate) fn files_list_node_id(&self) -> Option<NodeId> {
        self.elm.as_ref().and_then(|elm| elm.files_list_id())
    }

    /// `NodeId` của prompt nhập tên (nếu đang mở) — chẩn đoán/host test.
    pub(crate) fn prompt_active(&self) -> bool {
        self.elm_state()
            .map(|s| s.prompt.is_some())
            .unwrap_or(false)
    }

    /// Prompt hiện tại `(kind, text)` (host test).
    pub(crate) fn prompt_snapshot(&self) -> Option<(PromptKind, String)> {
        self.elm_state()
            .and_then(|s| s.prompt.as_ref().map(|p| (p.kind, p.text.clone())))
    }

    /// Đường dẫn tương đối gốc của mục Files thứ `index` (`docs/a.txt`).
    pub(crate) fn file_path_of(&self, index: usize) -> Option<String> {
        let state = self.elm_state()?;
        let item = state.entries.get(index)?;
        Some(join_rel(&state.cwd, &item.name))
    }

    /// **`KT-873`** — dispatch một `Msg` của Elm app rồi áp op vào cây + cập nhật selection.
    pub(crate) fn elm_dispatch(&mut self, tree: &mut TreeStore, msg: Msg) -> bool {
        let (changed, sel) = match self.elm.as_mut() {
            Some(elm) => {
                let changed = elm.dispatch(tree, msg);
                (changed, elm.selected_node_id())
            }
            None => (false, None),
        };
        if changed {
            self.selected_file = sel;
            self.files_window = self
                .elm
                .as_ref()
                .and_then(|elm| elm.files_window_id())
                .unwrap_or(self.files_window);
            self.processes_window = self
                .elm
                .as_ref()
                .and_then(|elm| elm.procs_window_id())
                .unwrap_or(self.processes_window);
        }
        changed
    }

    /// **`KT-897`** — đường nhanh cập nhật nhãn Processes tại chỗ khi số mục không đổi;
    /// `None` ⇔ cần `dispatch` đầy đủ (thêm/gỡ mục hoặc cây chưa khớp).
    pub(crate) fn elm_set_processes_in_place(
        &mut self,
        tree: &mut TreeStore,
        rows: &mut Vec<ProcRow>,
    ) -> Option<bool> {
        self.elm.as_mut()?.set_processes_in_place(tree, rows)
    }

    /// **`KT-873`** — mở prompt nhập tên; `Rename` điền sẵn tên mục đang chọn (tệp hoặc thư mục).
    pub(crate) fn prompt_begin(&mut self, tree: &mut TreeStore, kind: PromptKind) -> bool {
        let text = if kind == PromptKind::Rename {
            match self.elm_state() {
                Some(s) if !s.entries.is_empty() => {
                    let item = &s.entries[s.selected.min(s.entries.len() - 1)];
                    item.name.clone()
                }
                _ => return false,
            }
        } else {
            String::new()
        };
        self.elm_dispatch(tree, Msg::Prompt(Some(Prompt { kind, text })))
    }

    /// **`KT-873`** — xử lý byte gõ trong prompt (0 = không có prompt, 1 = đã xử lý/đang chờ,
    /// 2 = Esc/hủy, 3 = Enter/gửi). `GuestDesktop` quyết định gửi action khi nhận 3.
    pub(crate) fn prompt_feed(&mut self, tree: &mut TreeStore, bytes: &[u8]) -> u8 {
        let Some((_kind, mut text)) = self.prompt_snapshot() else {
            return 0;
        };
        if bytes == [0x1b] {
            return 2;
        }
        // Tổ hợp Alt khác (`ESC <ký tự>`) trong prompt: bỏ qua, không huỷ.
        if bytes.len() >= 2 && bytes[0] == 0x1b {
            return 1;
        }
        let before = text.len();
        let mut submit = false;
        for &b in bytes {
            match b {
                b'\n' | b'\r' => {
                    submit = true;
                    break;
                }
                0x08 | 0x7f => {
                    text.pop();
                }
                0x20..=0x7e if text.len() < NAME_MAX => {
                    text.push(b as char);
                }
                _ => {}
            }
        }
        if text.len() != before || bytes.iter().any(|b| *b == 0x08 || *b == 0x7f) {
            self.elm_dispatch(tree, Msg::PromptEdit(text));
        }
        if submit {
            3
        } else {
            1
        }
    }

    /// **`KT-873`** — refresh danh sách Files của thư mục hiện tại (tái dùng `files_cache`):
    /// chỉ dispatch khi danh sách nhìn thấy đổi; trả `true` nếu cây đổi.
    pub(crate) fn refresh_files(&mut self, tree: &mut TreeStore) -> bool {
        if self.elm.is_none() {
            return false;
        }
        let cwd = match self.elm.as_ref() {
            Some(elm) => elm.state().cwd.clone(),
            None => String::new(),
        };
        let mut cache = core::mem::take(&mut self.files_cache);
        let listed = match self.files.as_mut() {
            Some(files) => files.list_dir_into(&cwd, &mut cache).is_ok(),
            None => false,
        };
        if !listed {
            self.files_cache = cache;
            return false;
        }
        let same = match self.elm.as_ref() {
            Some(elm) => {
                let entries = &elm.state().entries;
                entries.len() == cache.len()
                    && entries
                        .iter()
                        .zip(cache.iter())
                        .all(|(a, b)| a.name == base_name(b) && a.dir == is_dir_item(b))
            }
            None => false,
        };
        let changed = if same {
            false
        } else {
            let prev_name = self.elm.as_ref().and_then(|elm| {
                let s = elm.state();
                s.entries
                    .get(s.selected)
                    .map(|item| (item.name.clone(), item.dir))
            });
            let mut entries = Vec::with_capacity(cache.len());
            for item in &cache {
                entries.push(PanelItem {
                    name: String::from(base_name(item)),
                    dir: is_dir_item(item),
                    preview: String::new(),
                });
            }
            let selected = match &prev_name {
                Some((name, dir)) => entries
                    .iter()
                    .position(|item| &item.name == name && item.dir == *dir)
                    .unwrap_or(0),
                None => 0,
            };
            let selected = if entries.is_empty() {
                0
            } else {
                selected.min(entries.len() - 1)
            };
            self.elm_dispatch(
                tree,
                Msg::FilesList {
                    cwd,
                    entries,
                    selected,
                },
            )
        };
        self.files_cache = cache;
        changed
    }

    // ---- action Files trên state Elm ------------------------------------------------------

    fn entry_at(&self, node: NodeId) -> Option<(usize, String, bool)> {
        let index = self.file_index_of(node)?;
        let state = self.elm_state()?;
        let item = state.entries.get(index)?;
        Some((index, item.name.clone(), item.dir))
    }

    fn open_node(&mut self, tree: &mut TreeStore, node: NodeId) -> Result<String, String> {
        let Some((index, _name, dir)) = self.entry_at(node) else {
            return Err(String::from("unknown node"));
        };
        let path = match self.file_path_of(index) {
            Some(p) => p,
            None => return Err(String::from("unknown node")),
        };
        if dir {
            let mut cache = core::mem::take(&mut self.files_cache);
            let listed = match self.files.as_mut() {
                Some(files) => files.list_dir_into(&path, &mut cache).is_ok(),
                None => false,
            };
            if !listed {
                self.files_cache = cache;
                return Err(String::from("open failed"));
            }
            let mut entries = Vec::with_capacity(cache.len());
            for item in &cache {
                entries.push(PanelItem {
                    name: String::from(base_name(item)),
                    dir: is_dir_item(item),
                    preview: String::new(),
                });
            }
            self.files_cache = cache;
            self.elm_dispatch(
                tree,
                Msg::FilesList {
                    cwd: path,
                    entries,
                    selected: 0,
                },
            );
            return Ok(String::from("opened"));
        }
        let preview = match self.files.as_mut() {
            Some(files) => files.read_preview(&path, PREVIEW_MAX),
            None => Ok(Vec::new()),
        };
        match preview {
            Ok(bytes) => {
                let text = if bytes.len() > PREVIEW_MAX {
                    slice_to_string(&bytes[..PREVIEW_MAX])
                } else {
                    slice_to_string(&bytes)
                };
                let version_before = self.elm.as_ref().and_then(|elm| {
                    let id = elm.file_node_id(index)?;
                    tree.get(id).map(|node| node.version)
                });
                self.elm_dispatch(
                    tree,
                    Msg::FilesSelect {
                        index,
                        preview: Some(text),
                    },
                );
                // **`KT-896`** — `Invoke open` lặp lại tệp đã mở vẫn phải phát `Upsert`
                // (hợp đồng harness `KT-861` check12); keyed diff coi preview không đổi là
                // no-op, nên chạm node để tăng version/seq và đồng bộ mirror SDK.
                let version_after = self.elm.as_ref().and_then(|elm| {
                    let id = elm.file_node_id(index)?;
                    tree.get(id).map(|node| node.version)
                });
                if version_before == version_after {
                    let notified = match self.elm.as_mut() {
                        Some(elm) => elm.notify_file_open(tree, index),
                        None => false,
                    };
                    if notified {
                        self.selected_file =
                            self.elm.as_ref().and_then(|elm| elm.selected_node_id());
                    }
                }
                Ok(String::from("selected"))
            }
            Err(_) => Err(String::from("read failed")),
        }
    }

    /// `select`: chỉ chọn mục (kể cả thư mục) — không đọc preview/không điều hướng.
    fn select_node(&mut self, tree: &mut TreeStore, node: NodeId) -> Result<String, String> {
        let Some((index, _name, _dir)) = self.entry_at(node) else {
            return Err(String::from("unknown node"));
        };
        self.elm_dispatch(
            tree,
            Msg::FilesSelect {
                index,
                preview: None,
            },
        );
        Ok(String::from("selected"))
    }

    fn delete_node(&mut self, tree: &mut TreeStore, node: NodeId) -> Result<String, String> {
        let Some((index, name, _dir)) = self.entry_at(node) else {
            return Err(String::from("unknown node"));
        };
        let path = match self.file_path_of(index) {
            Some(p) => p,
            None => return Err(String::from("unknown node")),
        };
        if is_protected(&name) {
            return Err(String::from("protected"));
        }
        if self.files.is_some() {
            let removed = match self.files.as_mut() {
                Some(files) => files.delete_root(&path),
                None => Ok(()),
            };
            if removed.is_err() {
                return Err(String::from("delete failed"));
            }
        }
        // Refresh danh sách sau khi xoá: item mất khỏi state/cây (Remove + Upsert List).
        self.refresh_files(tree);
        Ok(String::from("deleted"))
    }

    fn save_node(&mut self, node: NodeId, arg: &Value) -> Result<String, String> {
        if self.files.is_none() {
            return Err(String::from("no fs"));
        }
        let Some((index, name, dir)) = self.entry_at(node) else {
            return Err(String::from("unknown node"));
        };
        if dir {
            return Err(String::from("unknown node"));
        }
        let Some(path) = self.file_path_of(index) else {
            return Err(String::from("unknown node"));
        };
        if is_protected(&name) {
            return Err(String::from("protected"));
        }
        let Value::Text(data) = arg else {
            return Err(String::from("save needs text"));
        };
        if self.write_file(&path, data.as_bytes()).is_err() {
            return Err(String::from("save failed"));
        }
        Ok(String::from("saved"))
    }

    /// **`KT-873`** — `create`/`mkdir` trên node `List "files"`: tạo tệp rỗng/thư mục trong
    /// `cwd`; tên trong `arg = Value::Text` (không chứa `/`, ≤ 23 B, không `audit.log`).
    fn create_node(
        &mut self,
        tree: &mut TreeStore,
        node: NodeId,
        arg: &Value,
        dir: bool,
    ) -> Result<String, String> {
        if self.files.is_none() {
            return Err(String::from("no fs"));
        }
        if Some(node) != self.files_list_node_id() {
            return Err(String::from("unknown node"));
        }
        let Value::Text(raw) = arg else {
            return Err(String::from("name needed"));
        };
        let name = raw.as_str();
        if !valid_name(name) {
            return Err(String::from("bad name"));
        }
        let path = join_rel(self.files_cwd(), name);
        if self.files.as_ref().is_some_and(|_| path.len() + 1 > 24) {
            return Err(String::from("too long"));
        }
        let made = match self.files.as_mut() {
            Some(files) => {
                if dir {
                    files.mkdir_path(&path)
                } else {
                    files.create_file(&path)
                }
            }
            None => Err(FsError::BadPath),
        };
        if made.is_err() {
            return Err(if dir {
                String::from("mkdir failed")
            } else {
                String::from("create failed")
            });
        }
        // Hiện mục mới và chọn nó (nếu tìm thấy trong danh sách mới).
        self.refresh_files(tree);
        if let Some(index) = self
            .elm_state()
            .and_then(|s| s.entries.iter().position(|item| item.name == name))
        {
            self.elm_dispatch(
                tree,
                Msg::FilesSelect {
                    index,
                    preview: None,
                },
            );
        }
        Ok(String::from("created"))
    }

    /// **`KT-873`** — `up` trên node `List "files"`: lên thư mục cha, chọn lại thư mục vừa rời.
    fn up_node(&mut self, tree: &mut TreeStore, node: NodeId) -> Result<String, String> {
        if Some(node) != self.files_list_node_id() {
            return Err(String::from("unknown node"));
        }
        let cwd = match self.elm_state() {
            Some(s) => s.cwd.clone(),
            None => return Err(String::from("unknown node")),
        };
        if cwd.is_empty() {
            return Ok(String::from("root"));
        }
        let (parent, leaf) = match cwd.rsplit_once('/') {
            Some((p, l)) => (String::from(p), String::from(l)),
            None => (String::new(), cwd.clone()),
        };
        let mut cache = core::mem::take(&mut self.files_cache);
        let listed = match self.files.as_mut() {
            Some(files) => files.list_dir_into(&parent, &mut cache).is_ok(),
            None => false,
        };
        if !listed {
            self.files_cache = cache;
            return Err(String::from("up failed"));
        }
        let mut entries = Vec::with_capacity(cache.len());
        for item in &cache {
            entries.push(PanelItem {
                name: String::from(base_name(item)),
                dir: is_dir_item(item),
                preview: String::new(),
            });
        }
        self.files_cache = cache;
        let selected = entries
            .iter()
            .position(|item| item.dir && item.name == leaf)
            .unwrap_or(0);
        let selected = if entries.is_empty() {
            0
        } else {
            selected.min(entries.len() - 1)
        };
        self.elm_dispatch(
            tree,
            Msg::FilesList {
                cwd: parent,
                entries,
                selected,
            },
        );
        Ok(String::from("up"))
    }

    /// **`KT-873`** — `rename` trên một `ListItem` tệp/thư mục: `arg = Value::Text(tên mới)`.
    fn rename_node(
        &mut self,
        tree: &mut TreeStore,
        node: NodeId,
        arg: &Value,
    ) -> Result<String, String> {
        if self.files.is_none() {
            return Err(String::from("no fs"));
        }
        let Some((index, name, _dir)) = self.entry_at(node) else {
            return Err(String::from("unknown node"));
        };
        let Value::Text(raw) = arg else {
            return Err(String::from("name needed"));
        };
        let new_name = raw.as_str();
        if !valid_name(new_name) {
            return Err(String::from("bad name"));
        }
        if is_protected(&name) {
            return Err(String::from("protected"));
        }
        if new_name == name {
            return Ok(String::from("renamed"));
        }
        let Some(from) = self.file_path_of(index) else {
            return Err(String::from("unknown node"));
        };
        let to = join_rel(self.files_cwd(), new_name);
        if to.len() + 1 > 24 {
            return Err(String::from("too long"));
        }
        // Đích đã tồn tại ⇒ từ chối (không ghi đè ngầm qua rename POSIX).
        if self.file_exists(new_name) {
            return Err(String::from("exists"));
        }
        let renamed = match self.files.as_mut() {
            Some(files) => files.rename_path(&from, &to),
            None => Err(FsError::BadPath),
        };
        if renamed.is_err() {
            return Err(String::from("rename failed"));
        }
        self.refresh_files(tree);
        if let Some(index) = self
            .elm_state()
            .and_then(|s| s.entries.iter().position(|item| item.name == new_name))
        {
            self.elm_dispatch(
                tree,
                Msg::FilesSelect {
                    index,
                    preview: None,
                },
            );
        }
        Ok(String::from("renamed"))
    }

    fn file_exists(&self, name: &str) -> bool {
        self.elm_state()
            .map(|s| s.entries.iter().any(|item| item.name == name))
            .unwrap_or(false)
    }

    /// **`KT-873`** — cập nhật metadata Editor trong cây (Label `editor` dưới Window Files).
    /// **`KT-873`** — metadata Editor khớp state hiện tại? (so sánh không cấp phát `String` path).
    pub(crate) fn editor_meta_matches(&self, open: bool, path: &str, status: &str) -> bool {
        match self.elm.as_ref() {
            Some(elm) => {
                let e = &elm.state().editor;
                e.open == open && e.path == path && e.status == status
            }
            None => true,
        }
    }

    pub(crate) fn set_editor_meta(&mut self, tree: &mut TreeStore, meta: EditorMeta) -> bool {
        let Some(elm) = self.elm.as_mut() else {
            return false;
        };
        if elm.state().editor == meta {
            return false;
        }
        elm.set_editor_meta(tree, meta)
    }
}

/// Tên kết thúc `/` ⇒ thư mục (quy ước `FileItem` của panel).
fn is_dir_item(item: &FileItem) -> bool {
    item.name.ends_with('/')
}

/// Tên bỏ `/` cuối (thư mục) — tên gốc trên đĩa.
fn base_name(item: &FileItem) -> &str {
    item.name.strip_suffix('/').unwrap_or(item.name.as_str())
}

/// Tên hợp lệ cho tạo/đổi tên: không rỗng, ≤ [`NAME_MAX`] byte, 1 đoạn, không `.`/`..`/audit.log.
fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= NAME_MAX
        && !name.contains('/')
        && name != "."
        && name != ".."
        && name != "audit.log"
        && !name.contains('\0')
}

/// Tên kênh audit hệ thống — cấm mọi đường đọc/ghi/xoá/đổi tên (`KT-742`/`KT-842`).
fn is_protected(name: &str) -> bool {
    let base = name.rsplit('/').next().unwrap_or(name);
    base == "audit.log"
}

/// Ghép `cwd` + `name` thành đường dẫn tương đối gốc (`docs/a.txt`).
fn join_rel(cwd: &str, name: &str) -> String {
    if cwd.is_empty() {
        return String::from(name);
    }
    let mut path = String::with_capacity(cwd.len() + 1 + name.len());
    path.push_str(cwd);
    path.push('/');
    path.push_str(name);
    path
}

/// Chuyển `FileItem` của `list_dir_into` thành `PanelItem`.
fn panel_item(item: &FileItem) -> PanelItem {
    PanelItem {
        name: String::from(base_name(item)),
        dir: is_dir_item(item),
        preview: String::new(),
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
        // **`KT-840`** — Terminal là cửa sổ 0 (panel 0): giữ **ngoài** SDK vì đường nóng text/resize
        // (`apply_backend_text_single_target`, `finish_resize`) sửa node trực tiếp.
        let term_window = tree
            .add_node(root, Role::Window, Some("Terminal"), Value::None, &[])
            .unwrap_or(1);
        let term = tree
            .add_node(
                term_window,
                Role::Terminal,
                Some("Terminal"),
                Value::Text(String::from("ViFast desktop\n")),
                &["run", "set_value"],
            )
            .unwrap_or(term_window);
        // **`KT-841b`** — nút kích thước logic (Label "size"), cấp một lần capacity 16 B.
        let mut size_text = String::with_capacity(16);
        size_text.push_str("80x24");
        let size_node = tree
            .add_node(term, Role::Label, Some("size"), Value::Text(size_text), &[])
            .unwrap_or(term);
        self.size_node = size_node;
        self.terminal = term;
    }

    fn handle(
        &mut self,
        action: &Action,
        _actor: Actor,
        tree: &mut TreeStore,
    ) -> Result<String, String> {
        match action {
            Action::Invoke { node, name, arg } => match name.as_str() {
                "run" => self.queue_terminal_run(*node, arg),
                "open" => self.open_node(tree, *node),
                "select" => self.select_node(tree, *node),
                "delete" | "remove" => self.delete_node(tree, *node),
                "save" => self.save_node(*node, arg),
                "create" => self.create_node(tree, *node, arg, false),
                "mkdir" => self.create_node(tree, *node, arg, true),
                "up" => self.up_node(tree, *node),
                "rename" => self.rename_node(tree, *node, arg),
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
                                self.elm_dispatch(tree, Msg::Note(t.clone()));
                                Ok(String::from("field"))
                            }
                        }
                        _ => Err(String::from("InvalidArgument")),
                    };
                }
                Ok(String::from("set"))
            }
            Action::Focus { node } => {
                let _ = self.select_node(tree, *node);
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
                    return Err(String::from("busy"));
                }
                let tail = (usize::from(self.pending_resize_head)
                    + usize::from(self.pending_resize_len))
                    % PENDING_RESIZE_MAX;
                self.pending_resize[tail] = (*cols, *rows);
                self.pending_resize_len += 1;
                Ok(String::new())
            }
            Action::Session(_) => Ok(String::from("session")),
        }
    }
}
