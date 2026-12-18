// SPDX-License-Identifier: MIT OR Apache-2.0
//! `vifast-uigw-guest` (`KT-831`, `D2-373` / U3-4).
//!
//! Guest-side Headless UI Gateway for `product-desktop / profile-general`.
//! `no_std + alloc`, `#![forbid(unsafe_code)]`.
//!
//! Guest là authority duy nhất: Policy + Audit + Confirm chạy ở đây.
//! Host (`tools/vifast-uigw hub --desktop-relay`) chỉ là cầu nối WS <-> serial COBS.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod audit_fs;
mod files_fs;
pub mod ws_guest;

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

use vifast_gateway_core::fs::MAX_PATH_BYTES;
use vifast_gateway_core::store::TreeStore;
use vifast_gateway_core::{AppBackend, BackendTextOutcome, Delivery, FsError, Gateway, Policy};
use vifast_ui_proto::{
    decode_envelope, encode_event_into, encode_upsert_into, frame, Action, ActionId, ClientId,
    Envelope, Event, Node, NodeId, Role, SessionOp, Value,
};

// **KT-831** — termsrv (cùng ảnh desktop) đọc audit/actor qua re-export này, không cần phụ thuộc
// trực tiếp `vifast-gateway-core`/`vifast-ui-proto` trong `user/programs`.
pub use audit_fs::{AuditStoreError, FssrvAuditStore, AUDIT_LOG_PATH};
pub use files_fs::{DesktopFs, FileItem, ServiceDesktopFs, PREVIEW_MAX};
pub use vifast_gateway_core::{AuditEntry, AuditOutcome, FsVidl};
pub use vifast_ui_proto::Actor;
pub use ws_guest::{
    WsReject, WsState, WS_HANDSHAKE_MAX, WS_LISTEN_PORT, WS_MAX_CLIENTS, WS_MAX_MESSAGE, WS_RX_CAP,
    WS_TX_CAP,
};

const MAX_TEXT: usize = 256;

/// **`KT-842`** — trần buffer Editor cố định (byte, cấp **một lần** lúc khởi tạo).
pub const EDITOR_MAX: usize = 512;
/// **`KT-842`** — trần Clipboard nội bộ (byte).
pub const CLIP_MAX: usize = 256;
/// **`KT-842`** — trần tên tệp Editor giữ (`bytes24` của `fs.vidl` v1).
pub const EDITOR_PATH_MAX: usize = MAX_PATH_BYTES;

/// **`KT-842`** — trạng thái Editor cố định trong `GuestDesktop`: buffer `String` cấp **đúng
/// một lần** (`with_capacity(EDITOR_MAX)`) và chỉ `clear()`/`push_str`/`pop` trong vòng lặp UI
/// (không bao giờ reallocate trên bump heap 64 KiB).
struct Editor {
    open: bool,
    node: Option<NodeId>,
    path: [u8; EDITOR_PATH_MAX],
    path_len: usize,
    text: String,
    dirty: bool,
    status: &'static str,
}

impl Editor {
    fn new() -> Self {
        Self {
            open: false,
            node: None,
            path: [0u8; EDITOR_PATH_MAX],
            path_len: 0,
            text: String::with_capacity(EDITOR_MAX),
            dirty: false,
            status: "",
        }
    }

    fn path_str(&self) -> &str {
        core::str::from_utf8(&self.path[..self.path_len]).unwrap_or("")
    }
}

/// **`KT-842`** — Clipboard nội bộ: mảng cố định, không cấp phát.
struct Clip {
    buf: [u8; CLIP_MAX],
    len: usize,
}

impl Clip {
    fn new() -> Self {
        Self {
            buf: [0u8; CLIP_MAX],
            len: 0,
        }
    }

    /// Chép chuỗi vào clipboard, cắt ở **biên ký tự UTF-8** ≤ [`CLIP_MAX`]; trả số byte đã chép.
    fn set(&mut self, text: &str) -> usize {
        let mut n = text.len().min(CLIP_MAX);
        while n > 0 && !text.is_char_boundary(n) {
            n -= 1;
        }
        self.buf[..n].copy_from_slice(&text.as_bytes()[..n]);
        self.len = n;
        n
    }

    fn as_bytes(&self) -> &[u8] {
        &self.buf[..self.len]
    }
}

fn slice_to_string(bytes: &[u8]) -> String {
    let mut s = String::new();
    for &b in bytes {
        s.push(if b.is_ascii_graphic() || b == b' ' {
            b as char
        } else {
            ' '
        });
    }
    s
}

/// **`KT-841b`** — ghi `cols`/`rows` dạng thập phân `"<cols>x<rows>"` vào `buf`, trả `&str`
/// (0 cấp phát; dùng cho giá trị nút `Label "size"`).
fn format_size(buf: &mut [u8; 24], cols: u32, rows: u32) -> &str {
    fn put_u32(buf: &mut [u8; 24], mut pos: usize, mut value: u32) -> usize {
        let mut digits = [0u8; 10];
        let mut n = 0usize;
        loop {
            digits[n] = b'0' + (value % 10) as u8;
            n += 1;
            value /= 10;
            if value == 0 {
                break;
            }
        }
        while n > 0 {
            n -= 1;
            buf[pos] = digits[n];
            pos += 1;
        }
        pos
    }
    let mut pos = put_u32(buf, 0, cols);
    buf[pos] = b'x';
    pos += 1;
    let pos = put_u32(buf, pos, rows);
    core::str::from_utf8(&buf[..pos]).unwrap_or("")
}

/// **`KT-841b`** — số yêu cầu `Resize` tối đa chờ `termsrv` áp dụng (hàng đợi cố định, **0 heap**).
/// Một slot UART 24 B chứa tối đa vài frame; `termsrv` gom theo lô ngắn nên 16 là dư, mà đầy thì
/// từ chối `busy` (fail-closed) thay vì ghi đè yêu cầu đã `Ack`.
pub const PENDING_RESIZE_MAX: usize = 16;

/// Backend desktop nhỏ cho guest.
pub struct DesktopBackend {
    terminal: NodeId,
    files_window: NodeId,
    selected_file: Option<NodeId>,
    term_text: String,
    /// KT-835: backend Files thật; `None` ⇒ fixture `hello.txt`/`notes.txt` (host test/cũ).
    files: Option<Box<dyn DesktopFs>>,
    /// **`KT-843`** — bộ đệm danh sách `/` tái dùng giữa các lần refresh (0 alloc khi ổn định).
    files_cache: Vec<FileItem>,
    /// **`KT-841b`** — nút `Label "size"` con của `Role::Terminal` (giá trị `"<cols>x<rows>"`).
    size_node: NodeId,
    /// **`KT-841b`** — yêu cầu `Resize` gateway đã duyệt quyền, chờ `termsrv` xác nhận biên và
    /// áp dụng (`termsrv_qemu` lấy ra rồi gọi `TermSrv::resize`, sau đó `finish_resize`).
    /// Hàng đợi **cố định** theo thứ tự frame tới (nhiều frame có thể cùng một slot UART); trước
    /// đây là `Option` nên burst nhiều frame trong một lượt deserialize ghi đè nhau ⇒ mất resize.
    pending_resize: [(u32, u32); PENDING_RESIZE_MAX],
    pending_resize_head: u8,
    pending_resize_len: u8,
}

impl DesktopBackend {
    pub fn new() -> Self {
        Self {
            terminal: 0,
            files_window: 0,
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
    pub fn selected_file(&self) -> Option<NodeId> {
        self.selected_file
    }
    /// **`KT-841b`** — nút `Label "size"` (kích thước logic của terminal trong cây semantic).
    pub fn size_node_id(&self) -> NodeId {
        self.size_node
    }

    /// **`KT-842`** — đọc tệp vào buffer caller (0 cấp phát) cho Editor.
    fn read_file_into(&mut self, name: &str, buf: &mut [u8]) -> Result<usize, FsError> {
        match self.files.as_mut() {
            Some(files) => files.read_file(name, buf),
            None => Err(FsError::BadPath),
        }
    }

    /// **`KT-842`** — ghi đè tệp (0 cấp phát); chặn cứng `audit.log` thêm một lớp ở backend.
    fn write_file(&mut self, name: &str, data: &[u8]) -> Result<(), FsError> {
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
    fn files_generation(&mut self) -> Option<u64> {
        self.files.as_mut().and_then(|files| files.generation())
    }

    /// **`KT-843`** — dựng lại các mục con của cửa sổ Files từ `list_root_into` (tái dùng bộ đệm)
    /// dưới `tree`; **chỉ sửa cây khi danh sách nhìn thấy đổi** (tên hoặc thứ tự). Nội dung tệp
    /// đổi (same-size overwrite) không tạo mutation ⇒ 0 cấp phát/Upsert thừa; Native đọc lại
    /// preview khi mở. Trả `true` nếu cây đổi.
    fn refresh_files(&mut self, tree: &mut TreeStore) -> bool {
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
        // **`KT-840`** — Window Processes **rỗng** như trước: 2 mục demo `shell`/`termsrv` đã thử
        // và **bỏ** vì cây ≥9 nút làm `Gateway` phình thêm **8.192 B** heap (đo: ready 15.200 →
        // 23.392 B; đệm `Vec` 8→16 ô của gateway trên bump heap không thu hồi) ⇒ chặn U4-3
        // (Editor cần < 56 KiB). `panel_counts` của `termsrv` là [0, files, 0].
        let _ = tree.add_node(root, Role::Window, Some("Processes"), Value::None, &[]);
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
        self.term_text = String::from("ViFast desktop\n");
        if self.files.is_none() {
            // Host/không có FS: giữ nguyên fixture cũ (host test + ảnh không FS).
            let hello = tree
                .add_node(
                    files,
                    Role::ListItem,
                    Some("hello.txt"),
                    Value::Text(String::from("hello")),
                    &["open", "delete", "save"],
                )
                .unwrap_or(files);
            let _notes = tree.add_node(
                files,
                Role::ListItem,
                Some("notes.txt"),
                Value::Text(String::from("notes")),
                &["open", "delete", "save"],
            );
            self.selected_file = Some(hello);
            let _ = tree.update_node(hello, |n| n.state |= vifast_ui_proto::state::SELECTED);
        } else {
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
                    let saved = match self.files.as_mut() {
                        Some(files) => files.write_text(&file_name, data.as_bytes()),
                        None => Err(FsError::BadPath),
                    };
                    if saved.is_err() {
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
                Ok(String::from("set"))
            }
            Action::Focus { node } => {
                let _ = self.select_file(*node, tree);
                Ok(String::from("focus"))
            }
            Action::Key { .. } => Ok(String::from("key")),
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

#[derive(Clone, Debug)]
pub struct PendingConfirm {
    pub ticket: u64,
    pub node: Option<NodeId>,
    pub summary: String,
}

#[derive(Clone, Debug, Default)]
pub struct FeedResult {
    pub changed: bool,
    pub text: Vec<u8>,
    pub frames_ok: usize,
    pub frames_bad: usize,
}

/// Guest gateway wrapper dùng bởi `termsrv` desktop.
pub struct GuestDesktop {
    pub gw: Gateway<DesktopBackend>,
    local_client: ClientId,
    remote_client: ClientId,
    next_action_id: ActionId,
    pending: Option<PendingConfirm>,
    /// Khung COBS nối tiếp chờ ghi ra serial — **một** bộ đệm tái dùng (capacity giữ lại khi clear).
    out: Vec<u8>,
    /// Bộ đệm payload tái dùng cho fast path terminal (không `encode_event`/clone).
    payload_buf: Vec<u8>,
    frame_buf: Vec<u8>,
    frame_open: bool,
    frame_overflow: bool,
    /// **`KT-842`** — Editor buffer cố định (`EDITOR_MAX`, cấp 1 lần) + trạng thái.
    editor: Editor,
    /// **`KT-842`** — Clipboard nội bộ (`CLIP_MAX`) + độ dài.
    clip: Clip,
    /// **`KT-843`** (`DM-06`) — thế hệ Files đã xử lý (khởi tạo từ backend sau `init`); chỉ
    /// refresh cây Gateway khi `generation()` đổi. `None` = backend không có watcher.
    files_gen_last: Option<u64>,
    /// **`KT-846b`** — WS server trực tiếp trong guest (`/ws`): 3 slot kết nối + bộ đệm cố định
    /// cấp một lần (`Box`, không phình `GuestDesktop` trên stack).
    ws: Option<Box<ws_guest::WsHub>>,
}

impl GuestDesktop {
    pub fn new() -> Self {
        Self::with_backend(DesktopBackend::new())
    }

    /// KT-835: dựng desktop với Files thật (backend được cắm trước `Gateway::new` để
    /// `AppBackend::init` liệt kê `/` — sau KT-831 không còn `tree_mut()` mở).
    pub fn new_with_files(files: Box<dyn DesktopFs>) -> Self {
        Self::with_backend(DesktopBackend::with_files(files))
    }

    fn with_backend(backend: DesktopBackend) -> Self {
        let mut gw = Gateway::new(backend, "ViFastOs Desktop", 150, Policy::new(120));
        // KT-831: ảnh desktop chạy bump heap 64 KiB — cửa sổ reconnect đủ ngắn (8).
        gw.set_event_log_cap(8);
        // Local đọc thẳng cây gateway (native mirror) ⇒ không cần clone event cho Local.
        gw.set_suppress_local_events(true);
        let (local_client, local_hello) = gw.connect(Actor::Local);
        let (remote_client, remote_hello) = gw.connect(Actor::Agent(1));
        let mut s = Self {
            gw,
            local_client,
            remote_client,
            next_action_id: 1,
            pending: None,
            out: Vec::new(),
            payload_buf: Vec::new(),
            frame_buf: Vec::new(),
            frame_open: false,
            frame_overflow: false,
            editor: Editor::new(),
            clip: Clip::new(),
            files_gen_last: None,
            // **`KT-846b`** — cấp trễ ở lần `ws_alloc` đầu (boot desktop không tốn heap/stack WS).
            ws: None,
        };
        // local attach
        let _ = local_hello;
        let local_attach = Envelope {
            action_id: s.next_action_id,
            expected_version: None,
            // Local đọc thẳng cây nên attach bằng empty-delta (không tạo Snapshot thừa).
            action: Action::Session(SessionOp::Attach {
                last_seq: Some(s.gw.seq()),
            }),
        };
        s.next_action_id += 1;
        let _ = s.gw.handle_envelope(s.local_client, local_attach);

        // remote attach + emit hello/snapshot to serial
        s.capture_delivery(remote_hello, None);
        let remote_attach = Envelope {
            action_id: s.next_action_id,
            expected_version: None,
            action: Action::Session(SessionOp::Attach { last_seq: None }),
        };
        s.next_action_id += 1;
        let ds = s.gw.handle_envelope(s.remote_client, remote_attach);
        s.capture_deliveries(ds, None);
        s.files_gen_last = s.gw.backend_mut().files_generation();
        s
    }

    pub fn nodes(&self) -> Vec<Node> {
        self.gw.tree().snapshot()
    }

    /// **`KT-840`** — cây hiện tại **mượn** (0 clone/0 cấp phát) cho renderer thường trú guest.
    pub fn tree(&self) -> &TreeStore {
        self.gw.tree()
    }

    /// `seq` hiện tại của Gateway (evidence/marker `[UIGW]`).
    pub fn seq(&self) -> u64 {
        self.gw.seq()
    }

    /// Actor đang giữ writer lease (dạng ngắn cho marker serial).
    pub fn lease_kind(&self) -> &'static str {
        match self.gw.lease_holder() {
            None => "none",
            Some((_, Actor::Local)) => "local",
            Some((_, Actor::Agent(_))) => "agent",
            Some((_, Actor::Remote(_))) => "remote",
        }
    }

    /// Số bản ghi audit hiện có trong guest authority (evidence/marker `[UIGW]`).
    pub fn audit_len(&self) -> usize {
        self.gw.policy().audit_log().len()
    }

    /// Đọc trực tiếp AuditLog của guest authority (marker/trace; KT-742 sẽ ghi bền).
    pub fn audit_log(&self) -> &[AuditEntry] {
        self.gw.policy().audit_log()
    }

    /// Số tệp hiện có trong panel Files — **không clone Node** (heap desktop nhỏ).
    pub fn file_count(&self) -> usize {
        let files = self.gw.backend().files_window_id();
        let Some(win) = self.gw.tree().get(files) else {
            return 0;
        };
        win.children
            .iter()
            .filter(|&&cid| {
                self.gw
                    .tree()
                    .get(cid)
                    .map(|n| n.role == Role::ListItem)
                    .unwrap_or(false)
            })
            .count()
    }

    /// `NodeId` của mục Files thứ `index` — **không clone Node**.
    pub fn find_file_index(&self, index: usize) -> Option<NodeId> {
        let files = self.gw.backend().files_window_id();
        let win = self.gw.tree().get(files)?;
        let mut seen = 0usize;
        for &cid in &win.children {
            if let Some(n) = self.gw.tree().get(cid) {
                if n.role == Role::ListItem {
                    if seen == index {
                        return Some(cid);
                    }
                    seen += 1;
                }
            }
        }
        None
    }

    /// Vị trí của một `NodeId` trong panel Files (nếu có).
    pub fn file_index(&self, node: NodeId) -> Option<usize> {
        let files = self.gw.backend().files_window_id();
        let win = self.gw.tree().get(files)?;
        let mut seen = 0usize;
        for &cid in &win.children {
            if let Some(n) = self.gw.tree().get(cid) {
                if n.role == Role::ListItem {
                    if cid == node {
                        return Some(seen);
                    }
                    seen += 1;
                }
            }
        }
        None
    }

    pub fn pending_confirm(&self) -> Option<&PendingConfirm> {
        self.pending.as_ref()
    }
    pub fn take_pending_node(&self) -> Option<NodeId> {
        self.pending.as_ref().and_then(|p| p.node)
    }
    pub fn clear_pending(&mut self) {
        self.pending = None;
    }

    pub fn has_out(&self) -> bool {
        !self.out.is_empty()
    }

    /// Lấy toàn bộ khung (chuỗi COBS nối tiếp) — dùng cho test; termsrv dùng [`flush_out`].
    pub fn drain_out(&mut self) -> Vec<u8> {
        core::mem::take(&mut self.out)
    }

    /// **KT-831** — ghi toàn bộ khung đang chờ qua `sink` rồi `clear()` (giữ capacity, 0 cấp phát
    /// mỗi lần flush).
    pub fn flush_out(&mut self, sink: impl FnOnce(&[u8])) {
        if !self.out.is_empty() {
            sink(&self.out);
            self.out.clear();
        }
    }

    fn capture_delivery(&mut self, d: Delivery, origin_node: Option<NodeId>) {
        let ws_slot = self
            .ws
            .as_ref()
            .and_then(|hub| hub.slot_of_client(d.client));
        if d.client == self.remote_client || ws_slot.is_some() {
            // **`KT-846b`** — tái dùng MỘT bộ đệm cho mọi Delivery ra serial/WS (bump heap 64 KiB).
            self.payload_buf.clear();
            encode_event_into(&d.event, &mut self.payload_buf);
            if d.client == self.remote_client {
                self.out.push(0x00);
                frame::encode_into(&self.payload_buf, &mut self.out);
            } else if let Some(slot) = ws_slot {
                if let Some(hub) = self.ws.as_mut() {
                    ws_guest::push_event(hub, slot, &self.payload_buf);
                }
            }
        }
        match &d.event {
            Event::ConfirmRequest {
                ticket, summary, ..
            } => {
                self.pending = Some(PendingConfirm {
                    ticket: *ticket,
                    node: origin_node.or_else(|| self.pending.as_ref().and_then(|p| p.node)),
                    summary: summary.clone(),
                });
            }
            Event::Ack { .. } => {
                // A confirm approve/reject ack to local is fine; pending cleared by explicit methods.
            }
            _ => {}
        }
    }

    fn capture_deliveries(&mut self, ds: Vec<Delivery>, origin_node: Option<NodeId>) {
        for d in ds {
            self.capture_delivery(d, origin_node);
        }
    }

    pub fn push_snapshot_to_remote(&mut self) {
        let nodes = self.gw.tree().snapshot();
        let root = self.gw.tree().root();
        let ev = Event::Snapshot {
            seq: self.gw.seq(),
            root,
            nodes,
        };
        self.payload_buf.clear();
        encode_event_into(&ev, &mut self.payload_buf);
        self.push_frame_buf();
    }

    /// Ghép `payload_buf` (đã encode_event_into) thành khung COBS vào `out` — tái dùng bộ đệm.
    fn push_frame_buf(&mut self) {
        self.out.push(0x00);
        frame::encode_into(&self.payload_buf, &mut self.out);
    }

    fn next_action(&mut self) -> ActionId {
        let id = self.next_action_id;
        self.next_action_id += 1;
        id
    }

    fn send_local_action(&mut self, action: Action, origin_node: Option<NodeId>) {
        if action.is_write() {
            self.ensure_local_lease();
        }
        let env = Envelope {
            action_id: self.next_action(),
            expected_version: None,
            action,
        };
        let ds = self.gw.handle_envelope(self.local_client, env);
        self.capture_deliveries(ds, origin_node);
    }

    /// **KT-831** — Local (bàn phím vật lý) phải xin lease trước khi ghi; `RequestWrite` của
    /// `Actor::Local` được phép giành lại lease từ Agent/Remote (kill switch chống chiếm phiên).
    pub fn ensure_local_lease(&mut self) {
        if self.gw.lease_holder().map(|(c, _)| c) == Some(self.local_client) {
            return;
        }
        let env = Envelope {
            action_id: self.next_action(),
            expected_version: None,
            action: Action::Session(SessionOp::RequestWrite),
        };
        let ds = self.gw.handle_envelope(self.local_client, env);
        self.capture_deliveries(ds, None);
    }

    fn send_remote_envelope(&mut self, env: Envelope) {
        let origin_node = match &env.action {
            Action::Invoke { node, .. }
            | Action::SetValue { node, .. }
            | Action::Focus { node }
            | Action::Key { node, .. } => Some(*node),
            Action::Resize { .. } | Action::Session(_) => None,
        };
        let ds = self.gw.handle_envelope(self.remote_client, env);
        self.capture_deliveries(ds, origin_node);
    }

    /// Cập nhật text terminal trong cây qua action local.
    pub fn sync_terminal_text(&mut self, text: &str) {
        let terminal = self.gw.backend().terminal_id();
        if terminal == 0 {
            return;
        }
        // Giữ đúng trần `MAX_TEXT` của DesktopBackend (node terminal ≤ 256 B) — node text
        // là phần tốn heap nhất mỗi lần Upsert.
        let start = text.len().saturating_sub(MAX_TEXT);
        let tail = text.get(start..).unwrap_or("");
        // Fast path guest: không clone Node, không Delivery/Vec — mã hoá thẳng từ cây vào bộ
        // đệm tái dùng (heap bump 64 KiB). Có client khác ⇒ rơi về đường chung.
        match self.gw.apply_backend_text_single_target(
            terminal,
            tail,
            Some(self.local_client),
            self.remote_client,
        ) {
            BackendTextOutcome::Changed(seq) => {
                self.payload_buf.clear();
                if let Some(node) = self.gw.tree().get(terminal) {
                    encode_upsert_into(seq, node, &mut self.payload_buf);
                    self.out.push(0x00);
                    frame::encode_into(&self.payload_buf, &mut self.out);
                }
            }
            BackendTextOutcome::Unchanged => {}
            BackendTextOutcome::NotSingleTarget => {
                let ds = self
                    .gw
                    .apply_backend_text_ex(terminal, tail, Some(self.local_client));
                self.capture_deliveries(ds, None);
            }
        }
    }

    /// **KT-831** — tiến đồng hồ gateway (`now_tick`, 10 Hz từ `SYS_CLOCK_READ`).
    /// Hết TTL ⇒ gateway thu hồi writer lease và trả `Lease` event để đẩy ra serial.
    pub fn tick(&mut self, now_tick: u64) {
        let ds = self.gw.tick(now_tick);
        self.capture_deliveries(ds, None);
    }

    pub fn set_terminal_text(&mut self, text: &str) {
        self.sync_terminal_text(text);
    }

    /// **`KT-841b`** — lấy yêu cầu `Resize` đã qua lease/policy/biên (chờ `termsrv` áp dụng).
    pub fn take_pending_resize(&mut self) -> Option<(u32, u32)> {
        let b = self.gw.backend_mut();
        if b.pending_resize_len == 0 {
            return None;
        }
        let head = usize::from(b.pending_resize_head);
        let item = b.pending_resize[head];
        b.pending_resize_head = ((head + 1) % PENDING_RESIZE_MAX) as u8;
        b.pending_resize_len -= 1;
        Some(item)
    }

    /// **`KT-841b`** — `termsrv` đã gọi `TermSrv::resize`; nếu `status == 0` cập nhật nút
    /// `Label "size"` bằng fast path 1 client đích (tái dùng `String` capacity 16, 0 clone
    /// `Node`/0 `Delivery`) và phát `Upsert` cho remote. `status != 0` ⇒ không đổi cây.
    pub fn finish_resize(&mut self, cols: u32, rows: u32, status: u32) -> bool {
        if status != 0 {
            return false;
        }
        let size_node = self.gw.backend().size_node_id();
        if size_node == 0 {
            return false;
        }
        let mut buf = [0u8; 24];
        let text = format_size(&mut buf, cols, rows);
        match self.gw.apply_backend_text_single_target(
            size_node,
            text,
            Some(self.local_client),
            self.remote_client,
        ) {
            BackendTextOutcome::Changed(seq) => {
                let mut payload = core::mem::take(&mut self.payload_buf);
                payload.clear();
                if let Some(node) = self.gw.tree().get(size_node) {
                    encode_upsert_into(seq, node, &mut payload);
                    self.out.push(0x00);
                    frame::encode_into(&payload, &mut self.out);
                }
                self.payload_buf = payload;
                true
            }
            BackendTextOutcome::Unchanged => true,
            BackendTextOutcome::NotSingleTarget => {
                let ds = self
                    .gw
                    .apply_backend_text_ex(size_node, text, Some(self.local_client));
                self.capture_deliveries(ds, None);
                true
            }
        }
    }

    /// **`KT-841b`** — xử lý `Action::Resize` từ remote: gọi `Gateway::handle_resize` (0 cấp
    /// phát trên đường thành công) rồi mã hoá `Event` trả về thẳng vào `out` tái dùng.
    fn handle_remote_resize(
        &mut self,
        action_id: ActionId,
        expected_version: Option<u64>,
        cols: u32,
        rows: u32,
    ) {
        let Some(event) =
            self.gw
                .handle_resize(self.remote_client, action_id, expected_version, cols, rows)
        else {
            return;
        };
        let mut payload = core::mem::take(&mut self.payload_buf);
        payload.clear();
        encode_event_into(&event, &mut payload);
        self.out.push(0x00);
        frame::encode_into(&payload, &mut self.out);
        self.payload_buf = payload;
    }

    pub fn select_file_node(&mut self, node: NodeId) {
        // Đã chọn đúng nút ⇒ chỉ cần bảo đảm Local có writer lease (preempt khi cần), không
        // phát thêm action/Upsert/audit (mỗi lần Tab ngang Files là một write thừa tốn heap).
        if self.gw.backend().selected_file() == Some(node) {
            self.ensure_local_lease();
            return;
        }
        let action = Action::Invoke {
            node,
            name: String::from("open"),
            arg: Value::None,
        };
        self.send_local_action(action, Some(node));
    }

    /// **`KT-842`** — mở tệp `node` (ListItem của panel Files) vào Editor. Đọc vào buffer
    /// stack `EDITOR_MAX` rồi `clear()`+`push_str` vào `String` đã cấp 1 lần ⇒ **0 cấp phát**.
    /// `true` ⇔ mở được; lỗi ghi vào `editor_status()` (`too large`/`read failed`/…).
    pub fn editor_open_node(&mut self, node: NodeId) -> bool {
        let mut name_buf = [0u8; EDITOR_PATH_MAX];
        let name_len;
        {
            let Some(n) = self.gw.tree().get(node) else {
                self.editor.open = false;
                self.editor.status = "not found";
                return false;
            };
            if n.role != Role::ListItem {
                self.editor.open = false;
                self.editor.status = "not a file";
                return false;
            }
            let Some(label) = n.label.as_deref() else {
                self.editor.open = false;
                self.editor.status = "no name";
                return false;
            };
            let bytes = label.as_bytes();
            if bytes.is_empty() || bytes.len() + 1 > EDITOR_PATH_MAX {
                self.editor.open = false;
                self.editor.status = "too long";
                return false;
            }
            name_buf[..bytes.len()].copy_from_slice(bytes);
            name_len = bytes.len();
        }
        let Ok(name) = core::str::from_utf8(&name_buf[..name_len]) else {
            self.editor.open = false;
            self.editor.status = "bad name";
            return false;
        };
        let mut stack = [0u8; EDITOR_MAX];
        let read = self.gw.backend_mut().read_file_into(name, &mut stack);
        match read {
            Ok(n) => {
                let Ok(text) = core::str::from_utf8(&stack[..n]) else {
                    self.editor.open = false;
                    self.editor.status = "invalid utf8";
                    return false;
                };
                self.editor.text.clear();
                self.editor.text.push_str(text);
                self.editor.path[..name_len].copy_from_slice(&name_buf[..name_len]);
                self.editor.path_len = name_len;
                self.editor.node = Some(node);
                self.editor.open = true;
                self.editor.dirty = false;
                self.editor.status = "opened";
                true
            }
            Err(FsError::TooLarge) => {
                self.editor.open = false;
                self.editor.status = "too large";
                false
            }
            Err(_) => {
                self.editor.open = false;
                self.editor.status = "read failed";
                false
            }
        }
    }

    /// **`KT-842`** — đóng Editor (Esc); nội dung buffer bị xoá nhưng capacity giữ nguyên.
    pub fn editor_close(&mut self) {
        self.editor.open = false;
        self.editor.node = None;
        self.editor.dirty = false;
        self.editor.text.clear();
        self.editor.status = "closed";
    }

    /// **`KT-842`** — chèn byte UTF-8 (gõ phím/dán) vào cuối buffer; chặn êm ở `EDITOR_MAX`
    /// **không cắt giữa ký tự UTF-8** (`status = full`/`truncated`).
    pub fn editor_insert_bytes(&mut self, bytes: &[u8]) {
        if !self.editor.open {
            return;
        }
        let Ok(text) = core::str::from_utf8(bytes) else {
            self.editor.status = "bad utf8";
            return;
        };
        let mut accepted = false;
        let mut overflow = false;
        for ch in text.chars() {
            if ch != '\n' && ch.is_control() {
                continue;
            }
            if self.editor.text.len() + ch.len_utf8() > EDITOR_MAX {
                overflow = true;
                break;
            }
            self.editor.text.push(ch);
            accepted = true;
        }
        if accepted {
            self.editor.dirty = true;
        }
        if overflow {
            self.editor.status = if accepted { "truncated" } else { "full" };
        } else if accepted {
            self.editor.status = "editing";
        }
    }

    /// **`KT-842`** — xoá một ký tự cuối buffer (backspace).
    pub fn editor_backspace(&mut self) {
        if !self.editor.open {
            return;
        }
        if self.editor.text.pop().is_some() {
            self.editor.dirty = true;
            self.editor.status = "editing";
        }
    }

    /// **`KT-842`** — lưu Editor xuống FS. Local giữ/giành writer lease rồi ghi **trực tiếp**
    /// (0 cấp phát, khuôn fast-path terminal); Agent đi đường `Action::Invoke("save")` qua
    /// Policy ⇒ `pending_confirm` (xem `DesktopBackend::handle`).
    pub fn editor_save(&mut self) -> bool {
        if !self.editor.open {
            return false;
        }
        if self.pending.is_some() {
            self.editor.status = "blocked";
            return false;
        }
        self.ensure_local_lease();
        if self.lease_kind() != "local" {
            self.editor.status = "lease";
            return false;
        }
        // **`KT-849`** — không có thay đổi kể từ lần mở/lưu trước ⇒ không cần ghi fs (0 IPC):
        // 10 chu kỳ mở/lưu/đóng của `editor.sh` phải xong trong TTL lease 15 s; mỗi lệnh lưu cũ
        // tốn 1 IPC đọc kiểm tồn tại + 1 IPC ghi, dưới tải hai IPC đó làm chuỗi vượt TTL ⇒
        // gateway cấp lại lease ⇒ cấp phát audit ⇒ heap tăng (check 11 đỏ).
        if !self.editor.dirty {
            self.editor.status = "saved";
            return true;
        }
        let mut name_buf = [0u8; EDITOR_PATH_MAX];
        let len = self.editor.path_len;
        name_buf[..len].copy_from_slice(&self.editor.path[..len]);
        let Ok(name) = core::str::from_utf8(&name_buf[..len]) else {
            self.editor.status = "bad name";
            return false;
        };
        // **`KT-843`** — tệp có thể đã bị xoá từ shell trong lúc Editor mở (DM-06): kiểm tồn
        // tại trước khi ghi; thiếu ⇒ `missing`, **không** recreate tệp một cách im lặng.
        let mut probe = [0u8; EDITOR_MAX];
        let probe_len = match self.gw.backend_mut().read_file_into(name, &mut probe) {
            Ok(n) => Some(n),
            Err(FsError::TooLarge) => None,
            Err(_) => {
                self.editor.dirty = true;
                self.editor.status = "missing";
                return false;
            }
        };
        // **`KT-849`** — nội dung đã đúng như trên đĩa ⇒ khỏi ghi lại (vẫn đã kiểm tồn tại).
        if let Some(n) = probe_len {
            if &probe[..n] == self.editor.text.as_bytes() {
                self.editor.dirty = false;
                self.editor.status = "saved";
                return true;
            }
        }
        let result = self
            .gw
            .backend_mut()
            .write_file(name, self.editor.text.as_bytes());
        match result {
            Ok(()) => {
                self.editor.dirty = false;
                self.editor.status = "saved";
                true
            }
            Err(_) => {
                self.editor.status = "write failed";
                false
            }
        }
    }

    /// **`KT-842`** — `Alt+C`: Editor đang mở ⇒ copy buffer (cắt biên UTF-8 ≤ `CLIP_MAX`);
    /// ngược lại copy **tên** tệp đang chọn trong panel Files. Trả `true` nếu có nội dung.
    pub fn editor_copy(&mut self) -> bool {
        if self.editor.open {
            let text = core::str::from_utf8(self.editor.text.as_bytes()).unwrap_or("");
            let n = self.clip.set(text);
            self.editor.status = "copied";
            return n > 0 || self.editor.text.is_empty();
        }
        self.copy_selected_file()
    }

    /// **`KT-842`** — copy tên tệp đang chọn (panel Files) vào clipboard.
    pub fn copy_selected_file(&mut self) -> bool {
        let Some(node) = self.gw.backend().selected_file() else {
            return false;
        };
        let mut buf = [0u8; EDITOR_PATH_MAX];
        let len = {
            let Some(n) = self.gw.tree().get(node) else {
                return false;
            };
            let Some(label) = n.label.as_deref() else {
                return false;
            };
            let bytes = label.as_bytes();
            if bytes.is_empty() || bytes.len() > EDITOR_PATH_MAX {
                return false;
            }
            buf[..bytes.len()].copy_from_slice(bytes);
            bytes.len()
        };
        let Ok(name) = core::str::from_utf8(&buf[..len]) else {
            return false;
        };
        self.clip.set(name) > 0
    }

    /// **`KT-842`** — `Alt+V`: dán clipboard vào cuối buffer Editor.
    pub fn editor_paste(&mut self) -> bool {
        if !self.editor.open || self.clip.len == 0 {
            return false;
        }
        let mut buf = [0u8; CLIP_MAX];
        let len = self.clip.len;
        buf[..len].copy_from_slice(self.clip.as_bytes());
        self.editor_insert_bytes(&buf[..len]);
        true
    }

    /// **`KT-842`** — Editor đang mở.
    pub fn editor_open(&self) -> bool {
        self.editor.open
    }
    /// **`KT-842`** — tên tệp Editor đang sửa.
    pub fn editor_path(&self) -> &str {
        self.editor.path_str()
    }
    /// **`KT-842`** — nội dung buffer Editor.
    pub fn editor_text(&self) -> &str {
        &self.editor.text
    }
    /// **`KT-842`** — sức chứa buffer Editor (chẩn đoán 0-realloc; cấp 1 lần = `EDITOR_MAX`).
    pub fn editor_capacity(&self) -> usize {
        self.editor.text.capacity()
    }
    /// **`KT-842`** — Editor có thay đổi chưa lưu.
    pub fn editor_dirty(&self) -> bool {
        self.editor.dirty
    }
    /// **`KT-842`** — trạng thái ngắn (`opened`/`editing`/`saved`/`full`/`truncated`/…).
    pub fn editor_status(&self) -> &'static str {
        self.editor.status
    }

    /// **`KT-843`** (`DM-06`) — một lượt poll thưa của termsrv: 1 IPC `generation()`; gen không
    /// đổi ⇒ `None` (không list_root/refresh/Upsert/alloc); gen đổi ⇒ refresh panel Files dưới
    /// gateway (Native đọc thẳng cây, Web nhận `Upsert`/`Remove`) và trả `Some(gen)`.
    pub fn poll_files_generation(&mut self) -> Option<u64> {
        let generation = self.gw.backend_mut().files_generation()?;
        if self.files_gen_last == Some(generation) {
            return None;
        }
        self.files_gen_last = Some(generation);
        let deliveries = self.gw.with_backend_and_tree(|backend, tree| {
            backend.refresh_files(tree);
        });
        self.capture_deliveries(deliveries, None);
        Some(generation)
    }

    /// **`KT-843`** — thế hệ Files hiện tại (đọc 1 IPC; dùng cho chẩn đoán/host test).
    pub fn files_generation(&mut self) -> Option<u64> {
        self.gw.backend_mut().files_generation()
    }
    /// **`KT-842`** — nội dung clipboard nội bộ.
    pub fn clipboard_bytes(&self) -> &[u8] {
        self.clip.as_bytes()
    }

    pub fn delete_file_node(&mut self, node: NodeId) {
        let action = Action::Invoke {
            node,
            name: String::from("delete"),
            arg: Value::None,
        };
        self.send_local_action(action, Some(node));
    }

    pub fn confirm_approve(&mut self) {
        let Some(p) = self.pending.take() else {
            return;
        };
        let action = Action::Session(SessionOp::Confirm {
            ticket: p.ticket,
            approve: true,
        });
        self.send_local_action(action, p.node);
    }

    pub fn confirm_reject(&mut self) {
        let Some(p) = self.pending.take() else {
            return;
        };
        let action = Action::Session(SessionOp::Confirm {
            ticket: p.ticket,
            approve: false,
        });
        self.send_local_action(action, p.node);
    }

    pub fn file_nodes(&self) -> Vec<Node> {
        let mut out = Vec::new();
        let files = self.gw.backend().files_window_id();
        if let Some(win) = self.gw.tree().get(files) {
            for &cid in &win.children {
                if let Some(n) = self.gw.tree().get(cid) {
                    if n.role == Role::ListItem {
                        out.push(n.clone());
                    }
                }
            }
        }
        out
    }

    pub fn selected_file_node(&self) -> Option<NodeId> {
        self.gw.backend().selected_file()
    }

    pub fn find_file_node(&self, index: usize) -> Option<NodeId> {
        self.find_file_index(index)
    }

    /// Feed raw serial bytes. Returns plain text bytes to forward to shell.
    ///
    /// **`KT-841b`** — giải COBS vào `decode_buf` tái dùng (0 `Vec` mỗi khung) và tách
    /// `Action::Resize` sang đường nóng `handle_remote_resize` (0 `Vec<Delivery>`/0 cấp phát).
    pub fn feed_serial(&mut self, bytes: &[u8]) -> FeedResult {
        let mut res = FeedResult::default();
        for &b in bytes {
            if b == 0 {
                if self.frame_open {
                    if self.frame_overflow {
                        res.frames_bad += 1;
                    } else if !self.frame_buf.is_empty() {
                        // **`KT-841b`** — giải COBS tại chỗ (0 cấp phát; không cần `Vec` thứ hai).
                        let mut fb = core::mem::take(&mut self.frame_buf);
                        if frame::decode_in_place(&mut fb).is_ok() {
                            match decode_envelope(&fb) {
                                Ok(env) => {
                                    let resize = match &env.action {
                                        Action::Resize { cols, rows } => Some((*cols, *rows)),
                                        _ => None,
                                    };
                                    if let Some((cols, rows)) = resize {
                                        self.handle_remote_resize(
                                            env.action_id,
                                            env.expected_version,
                                            cols,
                                            rows,
                                        );
                                    } else {
                                        self.send_remote_envelope(env);
                                    }
                                    res.frames_ok += 1;
                                    res.changed = true;
                                }
                                Err(_) => {
                                    res.frames_bad += 1;
                                }
                            }
                        } else {
                            res.frames_bad += 1;
                        }
                        fb.clear();
                        self.frame_buf = fb;
                    }
                    self.frame_buf.clear();
                    self.frame_open = false;
                    self.frame_overflow = false;
                } else {
                    self.frame_open = true;
                    self.frame_buf.clear();
                    self.frame_overflow = false;
                }
                continue;
            }
            if self.frame_open {
                if self.frame_buf.len() < frame::MAX_FRAME + frame::MAX_FRAME / 254 + 2 {
                    self.frame_buf.push(b);
                } else {
                    self.frame_overflow = true;
                }
            } else {
                res.text.push(b);
            }
        }
        res
    }
}

impl Default for GuestDesktop {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;
    use vifast_gateway_core::{AppBackend, FsError, TreeStore};
    use vifast_ui_proto::{decode_event, encode_envelope, frame, Event, RejectReason, Value};

    struct MockFiles {
        hello: bool,
    }

    impl DesktopFs for MockFiles {
        fn list_root(&mut self) -> Result<Vec<FileItem>, FsError> {
            let mut items = vec![
                FileItem {
                    name: String::from("hello.txt"),
                    size: 5,
                },
                FileItem {
                    name: String::from("notes.txt"),
                    size: 18,
                },
            ];
            if !self.hello {
                items.remove(0);
            }
            Ok(items)
        }

        fn read_preview(&mut self, name: &str, _max: usize) -> Result<Vec<u8>, FsError> {
            match name {
                "hello.txt" => Ok(b"hello".to_vec()),
                "notes.txt" => Ok(b"real-notes-content".to_vec()),
                _ => Err(FsError::Abi(8)),
            }
        }

        fn delete_root(&mut self, name: &str) -> Result<(), FsError> {
            if name == "hello.txt" {
                self.hello = false;
                Ok(())
            } else {
                Err(FsError::Abi(8))
            }
        }

        fn read_file(&mut self, name: &str, buf: &mut [u8]) -> Result<usize, FsError> {
            let data: &[u8] = match name {
                "hello.txt" => b"hello",
                "notes.txt" => b"real-notes-content",
                _ => return Err(FsError::Abi(8)),
            };
            if data.len() > buf.len() {
                return Err(FsError::TooLarge);
            }
            buf[..data.len()].copy_from_slice(data);
            Ok(data.len())
        }

        fn write_text(&mut self, _name: &str, _data: &[u8]) -> Result<(), FsError> {
            Ok(())
        }
    }

    /// **KT-842** — vế đỏ-trước: Agent gửi `save` phải dừng ở `pending_confirm` (chưa ghi
    /// FS), chỉ `confirm_approve` (Local) mới ghi đè thật. Trên mã cũ `save` không có trong
    /// danh sách action của node ⇒ gateway từ chối `UnknownAction`, không có phiếu xác nhận.
    #[test]
    fn kt842_agent_save_requires_confirm_then_writes() {
        use alloc::rc::Rc;
        use core::cell::RefCell;

        type Writes = Rc<RefCell<Vec<(String, Vec<u8>)>>>;

        struct RecordingFiles {
            writes: Writes,
        }

        impl DesktopFs for RecordingFiles {
            fn list_root(&mut self) -> Result<Vec<FileItem>, FsError> {
                Ok(vec![FileItem {
                    name: String::from("hello.txt"),
                    size: 5,
                }])
            }

            fn read_preview(&mut self, _name: &str, _max: usize) -> Result<Vec<u8>, FsError> {
                Ok(b"hello".to_vec())
            }

            fn delete_root(&mut self, _name: &str) -> Result<(), FsError> {
                Ok(())
            }

            fn read_file(&mut self, _name: &str, _buf: &mut [u8]) -> Result<usize, FsError> {
                Ok(0)
            }

            fn write_text(&mut self, name: &str, data: &[u8]) -> Result<(), FsError> {
                self.writes
                    .borrow_mut()
                    .push((String::from(name), data.to_vec()));
                Ok(())
            }
        }

        let writes = Rc::new(RefCell::new(Vec::new()));
        let mut d = GuestDesktop::new_with_files(Box::new(RecordingFiles {
            writes: Rc::clone(&writes),
        }));
        let hello = d.find_file_index(0).expect("hello.txt phải có trong Files");
        d.send_remote_envelope(Envelope {
            action_id: 9001,
            expected_version: None,
            action: Action::Session(SessionOp::RequestWrite),
        });
        assert_eq!(d.lease_kind(), "agent", "Agent phải giữ writer lease");
        d.send_remote_envelope(Envelope {
            action_id: 9002,
            expected_version: None,
            action: Action::Invoke {
                node: hello,
                name: String::from("save"),
                arg: Value::Text(String::from("new-text")),
            },
        });
        assert!(
            d.pending_confirm().is_some(),
            "Agent save phải mở pending_confirm, chưa được ghi FS"
        );
        assert!(
            writes.borrow().is_empty(),
            "chưa Local duyệt ⇒ MockFs chưa được ghi"
        );
        d.confirm_approve();
        assert_eq!(
            writes.borrow().as_slice(),
            &[(String::from("hello.txt"), b"new-text".to_vec())],
            "Local confirm_approve mới ghi đè nội dung mới vào MockFs"
        );
    }

    #[test]
    fn real_files_backend_lists_opens_and_deletes() {
        let mut backend = DesktopBackend::with_files(Box::new(MockFiles { hello: true }));
        let mut tree = TreeStore::new("ViFastOs Desktop");
        backend.init(&mut tree);
        let windows = tree.snapshot();
        let hello = windows
            .iter()
            .find(|n| n.role == Role::ListItem && n.label.as_deref() == Some("hello.txt"))
            .expect("hello.txt phải có trong tree");
        let notes = windows
            .iter()
            .find(|n| n.role == Role::ListItem && n.label.as_deref() == Some("notes.txt"))
            .expect("notes.txt phải có trong tree");
        assert_eq!(backend.selected_file(), Some(hello.id));
        let open = Action::Invoke {
            node: notes.id,
            name: String::from("open"),
            arg: Value::None,
        };
        assert_eq!(
            backend.handle(&open, Actor::Local, &mut tree),
            Ok(String::from("selected"))
        );
        let notes_after = tree.get(notes.id).expect("notes còn sau open");
        assert_eq!(
            notes_after.value,
            Value::Text(String::from("real-notes-content"))
        );
        let delete = Action::Invoke {
            node: hello.id,
            name: String::from("delete"),
            arg: Value::None,
        };
        assert_eq!(
            backend.handle(&delete, Actor::Local, &mut tree),
            Ok(String::from("deleted"))
        );
        assert!(
            tree.get(hello.id).is_none(),
            "hello.txt phải bị xoá khỏi tree"
        );
    }

    /// **KT-831 / A2** — `sync_terminal_text` phải tăng `seq`, phát `Event::Upsert` (incremental)
    /// cho remote đã attach, và no-op khi text không đổi. Trên mã trước A2 (`tree_mut()`),
    /// `seq` đứng yên và `out` rỗng ⇒ ca ĐỎ.
    #[test]
    fn terminal_sync_updates_seq_and_delivers_delta() {
        let mut d = GuestDesktop::new();
        let _ = d.drain_out();
        let seq0 = d.seq();

        d.sync_terminal_text("ViFast desktop\nhello sync\n");
        assert_eq!(d.seq(), seq0 + 1, "terminal sync phải tăng seq đúng 1");
        let bytes = d.drain_out();
        assert!(
            !bytes.is_empty(),
            "terminal sync phải phát khung tới remote"
        );
        let mut seen = 0usize;
        for encoded in bytes.split(|b| *b == 0).filter(|s| !s.is_empty()) {
            let payload = frame::decode(encoded).expect("COBS payload terminal phải hợp lệ");
            if let Event::Upsert { seq, node } = decode_event(&payload).expect("Event hợp lệ") {
                assert_eq!(seq, seq0 + 1);
                if let Value::Text(text) = &node.value {
                    if text.contains("hello sync") {
                        seen += 1;
                    }
                }
            }
        }
        assert_eq!(seen, 1, "remote phải nhận đúng 1 Upsert chứa text terminal");

        // Text giống hệt ⇒ no-op: không tăng seq, không phát khung.
        d.sync_terminal_text("ViFast desktop\nhello sync\n");
        assert_eq!(d.seq(), seq0 + 1);
        assert!(d.drain_out().is_empty());
    }

    /// **`KT-841b`** — nút `Label "size"` khởi tạo `80x24`; `Resize` không lease bị
    /// `NoWriteLease`; có lease → `pending_resize` chờ `termsrv`, `finish_resize` cập nhật cây
    /// và phát `Upsert`; biên sai `Rejected(App("InvalidArgument"))`; 200 lần luân phiên giữ
    /// bất biến (host không đo bump heap — QEMU harness `term-resize.sh` đo).
    #[test]
    fn kt841b_size_node_va_resize_qua_gateway() {
        fn frame_env(d: &mut GuestDesktop, env: &Envelope) -> FeedResult {
            let payload = encode_envelope(env);
            let mut bytes = alloc::vec![0u8];
            bytes.extend_from_slice(&frame::encode(&payload));
            d.feed_serial(&bytes)
        }
        fn env(action_id: u64, action: Action) -> Envelope {
            Envelope {
                action_id,
                expected_version: None,
                action,
            }
        }
        fn events(bytes: &[u8]) -> Vec<Event> {
            let mut out = Vec::new();
            for encoded in bytes.split(|b| *b == 0).filter(|s| !s.is_empty()) {
                let payload = frame::decode(encoded).expect("COBS hop le");
                out.push(decode_event(&payload).expect("Event hop le"));
            }
            out
        }
        fn size_value(d: &GuestDesktop, id: NodeId) -> String {
            match &d.gw.tree().get(id).expect("size node").value {
                Value::Text(text) => text.clone(),
                other => panic!("size node phai Text, duoc {other:?}"),
            }
        }

        let mut d = GuestDesktop::new();
        let size_id = d.gw.backend().size_node_id();
        assert_ne!(size_id, 0, "phai co nut size");
        let node = d.gw.tree().get(size_id).expect("size node");
        assert_eq!(node.role, Role::Label);
        assert_eq!(node.label.as_deref(), Some("size"));
        assert_eq!(node.value, Value::Text(String::from("80x24")));
        assert_eq!(size_value(&d, size_id), "80x24");
        let _ = d.drain_out();

        // Chưa lease: Resize bị từ chối NoWriteLease, không xếp pending, cây giữ 80x24.
        let r = frame_env(
            &mut d,
            &env(
                10,
                Action::Resize {
                    cols: 120,
                    rows: 40,
                },
            ),
        );
        assert_eq!((r.frames_ok, r.frames_bad), (1, 0));
        assert!(r.changed);
        assert!(d.take_pending_resize().is_none());
        assert_eq!(size_value(&d, size_id), "80x24");
        let evs = events(&d.drain_out());
        assert!(evs.iter().any(|e| matches!(
            e,
            Event::Rejected {
                action_id: 10,
                reason: RejectReason::NoWriteLease
            }
        )));

        // Remote xin lease (RequestWrite) ⇒ lease Agent; Resize ⇒ pending, cây chưa đổi.
        let _ = frame_env(&mut d, &env(11, Action::Session(SessionOp::RequestWrite)));
        let _ = d.drain_out();
        assert_eq!(
            d.gw.lease_holder().map(|(_, actor)| actor),
            Some(Actor::Agent(1))
        );
        let r = frame_env(
            &mut d,
            &env(
                12,
                Action::Resize {
                    cols: 120,
                    rows: 40,
                },
            ),
        );
        assert_eq!((r.frames_ok, r.frames_bad), (1, 0));
        assert_eq!(d.take_pending_resize(), Some((120, 40)));
        assert!(d.take_pending_resize().is_none());
        assert_eq!(size_value(&d, size_id), "80x24");
        let evs = events(&d.drain_out());
        assert!(evs
            .iter()
            .any(|e| matches!(e, Event::Ack { action_id: 12, .. })));

        // termsrv xác nhận: finish_resize(120, 40, 0) ⇒ Upsert size=120x40, seq +1.
        let seq0 = d.seq();
        assert!(d.finish_resize(120, 40, 0));
        assert_eq!(d.seq(), seq0 + 1);
        assert_eq!(size_value(&d, size_id), "120x40");
        let evs = events(&d.drain_out());
        assert!(evs.iter().any(|e| matches!(
            e,
            Event::Upsert { seq, node }
                if *seq == seq0 + 1
                    && node.id == size_id
                    && node.value == Value::Text(String::from("120x40"))
        )));

        // Biên sai do authority: Rejected(App("InvalidArgument")), không pending/cây giữ nguyên.
        let before = size_value(&d, size_id);
        let r = frame_env(&mut d, &env(13, Action::Resize { cols: 0, rows: 24 }));
        assert_eq!((r.frames_ok, r.frames_bad), (1, 0));
        assert!(d.take_pending_resize().is_none());
        let evs = events(&d.drain_out());
        assert!(evs.iter().any(|e| matches!(
            e,
            Event::Rejected {
                action_id: 13,
                reason: RejectReason::App(msg)
            } if msg == "InvalidArgument"
        )));
        assert_eq!(size_value(&d, size_id), before);
        // status != 0 từ termsrv: không đổi cây, không phát gì thêm.
        assert!(!d.finish_resize(0, 24, 5));
        assert_eq!(size_value(&d, size_id), before);
        assert!(d.drain_out().is_empty());

        // 200 lần finish_resize luân phiên (biên 256×128/1×1): cây cập nhật đúng, không panic.
        for i in 0..200u32 {
            let cols = 1 + (i % 256);
            let rows = 1 + (i % 128);
            assert!(d.finish_resize(cols, rows, 0));
            assert_eq!(size_value(&d, size_id), alloc::format!("{cols}x{rows}"));
        }
        let _ = d.drain_out();
        // Biên 257×24 vẫn bị từ chối.
        let r = frame_env(
            &mut d,
            &env(
                14,
                Action::Resize {
                    cols: 257,
                    rows: 24,
                },
            ),
        );
        assert_eq!((r.frames_ok, r.frames_bad), (1, 0));
        assert!(d.take_pending_resize().is_none());
        let before = size_value(&d, size_id);
        assert_eq!(size_value(&d, size_id), before);
    }

    /// **KT-841b** — hàng đợi resize cố định (16 ô) nhận **nhiều frame trong một lần feed**
    /// (một slot ring có thể chứa >1 envelope): mọi resize đã `Ack` được xếp theo thứ tự, lấy ra
    /// FIFO; ô thứ 17 (chưa lấy) bị `Rejected(App("busy"))` chứ không ghi đè ô cũ.
    #[test]
    fn kt841b_pending_resize_xep_hang_nhieu_frame() {
        fn env(action_id: u64, action: Action) -> Envelope {
            Envelope {
                action_id,
                expected_version: None,
                action,
            }
        }
        fn frame_bytes(env: &Envelope) -> Vec<u8> {
            let mut bytes = alloc::vec![0u8];
            bytes.extend_from_slice(&frame::encode(&encode_envelope(env)));
            bytes
        }
        fn events(bytes: &[u8]) -> Vec<Event> {
            let mut out = Vec::new();
            for encoded in bytes.split(|b| *b == 0).filter(|s| !s.is_empty()) {
                let payload = frame::decode(encoded).expect("COBS hop le");
                out.push(decode_event(&payload).expect("Event hop le"));
            }
            out
        }

        let mut d = GuestDesktop::new();
        let _ = d.feed_serial(&frame_bytes(&env(
            11,
            Action::Session(SessionOp::RequestWrite),
        )));
        let _ = d.drain_out();
        assert_eq!(
            d.gw.lease_holder().map(|(_, actor)| actor),
            Some(Actor::Agent(1))
        );

        // Hai envelope Resize nối nhau trong **một** buffer ⇒ 2 frame, 2 pending theo thứ tự.
        let mut both = frame_bytes(&env(
            20,
            Action::Resize {
                cols: 120,
                rows: 40,
            },
        ));
        both.extend_from_slice(&frame_bytes(&env(
            21,
            Action::Resize { cols: 80, rows: 24 },
        )));
        let r = d.feed_serial(&both);
        assert_eq!((r.frames_ok, r.frames_bad), (2, 0));
        assert_eq!(d.take_pending_resize(), Some((120, 40)));
        assert_eq!(d.take_pending_resize(), Some((80, 24)));
        assert!(d.take_pending_resize().is_none());

        // Đổ đầy 16 ô, ô thứ 17 bị từ chối "busy"; không ô nào bị ghi đè.
        for i in 0..16u64 {
            let r = d.feed_serial(&frame_bytes(&env(
                30 + i,
                Action::Resize {
                    cols: 10 + i as u32,
                    rows: 10 + i as u32,
                },
            )));
            assert_eq!((r.frames_ok, r.frames_bad), (1, 0));
        }
        let mut overflow = frame_bytes(&env(
            60,
            Action::Resize {
                cols: 200,
                rows: 100,
            },
        ));
        // Cùng buffer thêm 1 resize nữa để chắc chỉ frame dư bị từ chối.
        overflow.extend_from_slice(&frame_bytes(&env(
            61,
            Action::Resize {
                cols: 201,
                rows: 101,
            },
        )));
        let r = d.feed_serial(&overflow);
        assert_eq!((r.frames_ok, r.frames_bad), (2, 0));
        let evs = events(&d.drain_out());
        assert!(evs.iter().any(|e| matches!(
            e,
            Event::Rejected {
                action_id: 60,
                reason: RejectReason::App(msg)
            } if msg == "busy"
        )));
        assert!(evs.iter().any(|e| matches!(
            e,
            Event::Rejected {
                action_id: 61,
                reason: RejectReason::App(msg)
            } if msg == "busy"
        )));
        for i in 0..16u32 {
            assert_eq!(d.take_pending_resize(), Some((10 + i, 10 + i)));
        }
        assert!(d.take_pending_resize().is_none());
    }

    /// **KT-842** — mock Files trong bộ nhớ cho test Editor (đọc/ghi thật nội dung).
    struct EditorFiles {
        data: alloc::rc::Rc<core::cell::RefCell<Vec<u8>>>,
    }

    impl EditorFiles {
        fn new(initial: &[u8]) -> (Self, alloc::rc::Rc<core::cell::RefCell<Vec<u8>>>) {
            let data = alloc::rc::Rc::new(core::cell::RefCell::new(initial.to_vec()));
            (
                Self {
                    data: alloc::rc::Rc::clone(&data),
                },
                data,
            )
        }
    }

    impl DesktopFs for EditorFiles {
        fn list_root(&mut self) -> Result<Vec<FileItem>, FsError> {
            Ok(vec![FileItem {
                name: String::from("hello.txt"),
                size: self.data.borrow().len() as u64,
            }])
        }

        fn read_preview(&mut self, _name: &str, _max: usize) -> Result<Vec<u8>, FsError> {
            Ok(self.data.borrow().clone())
        }

        fn delete_root(&mut self, _name: &str) -> Result<(), FsError> {
            Ok(())
        }

        fn read_file(&mut self, _name: &str, buf: &mut [u8]) -> Result<usize, FsError> {
            let data = self.data.borrow();
            if data.len() > buf.len() {
                return Err(FsError::TooLarge);
            }
            buf[..data.len()].copy_from_slice(&data);
            Ok(data.len())
        }

        fn write_text(&mut self, _name: &str, data: &[u8]) -> Result<(), FsError> {
            *self.data.borrow_mut() = data.to_vec();
            Ok(())
        }
    }

    /// **KT-842** — Local mở/sửa/lưu/backspace hết ⇒ 0 byte ghi đúng; tệp > 512 B và UTF-8
    /// hỏng bị từ chối (Editor không cắt ngầm rồi ghi đè).
    #[test]
    fn kt842_local_editor_open_edit_save_truncate_and_reject_bad_files() {
        let (files, disk) = EditorFiles::new(b"hello");
        let mut d = GuestDesktop::new_with_files(Box::new(files));
        let hello = d.find_file_index(0).expect("hello.txt");
        assert!(d.editor_open_node(hello));
        assert!(d.editor_open());
        assert_eq!(d.editor_path(), "hello.txt");
        assert_eq!(d.editor_text(), "hello");
        assert_eq!(d.editor_status(), "opened");
        d.editor_insert_bytes(b"!");
        assert!(d.editor_dirty());
        assert_eq!(d.editor_text(), "hello!");
        assert_eq!(d.editor_status(), "editing");
        assert!(d.editor_save());
        assert_eq!(d.editor_status(), "saved");
        assert!(!d.editor_dirty());
        assert_eq!(disk.borrow().as_slice(), b"hello!");

        // Xoá hết ký tự ⇒ ghi 0 byte (truncate đúng).
        for _ in 0..d.editor_text().len() {
            d.editor_backspace();
        }
        assert_eq!(d.editor_text(), "");
        assert!(d.editor_save());
        assert!(disk.borrow().is_empty(), "lưu rỗng ⇒ tệp 0 byte");
        d.editor_close();
        assert!(!d.editor_open());
        assert!(d.editor_open_node(hello));
        assert_eq!(d.editor_text(), "", "mở lại thấy tệp rỗng đã lưu");

        // Tệp > EDITOR_MAX ⇒ từ chối mở ('too large'), buffer không bị cắt ngầm.
        *disk.borrow_mut() = vec![b'x'; EDITOR_MAX + 1];
        assert!(!d.editor_open_node(hello));
        assert_eq!(d.editor_status(), "too large");
        assert!(!d.editor_open());

        // UTF-8 hỏng ⇒ từ chối ('invalid utf8').
        *disk.borrow_mut() = vec![0xff, 0xfe];
        assert!(!d.editor_open_node(hello));
        assert_eq!(d.editor_status(), "invalid utf8");
        assert!(!d.editor_open());
    }

    /// **KT-842** — chặn nhập vượt `EDITOR_MAX` êm ái, không cắt giữa ký tự UTF-8.
    #[test]
    fn kt842_editor_caps_at_512_without_splitting_utf8() {
        let (files, _disk) = EditorFiles::new(b"hello");
        let mut d = GuestDesktop::new_with_files(Box::new(files));
        let hello = d.find_file_index(0).unwrap();
        assert!(d.editor_open_node(hello));
        let fill = [b'a'; EDITOR_MAX - 5];
        d.editor_insert_bytes(&fill);
        assert_eq!(d.editor_text().len(), EDITOR_MAX);
        assert_eq!(d.editor_status(), "editing");

        // Còn 0 byte: ký tự 2 byte không vừa ⇒ 'full', không ghi byte nào.
        d.editor_insert_bytes("é".as_bytes());
        assert_eq!(d.editor_text().len(), EDITOR_MAX);
        assert_eq!(d.editor_status(), "full");
        assert!(core::str::from_utf8(d.editor_text().as_bytes()).is_ok());

        // Nhả 2 byte ⇒ 'é' (2 byte) vừa trọn vẹn.
        d.editor_backspace();
        d.editor_backspace();
        assert_eq!(d.editor_text().len(), EDITOR_MAX - 2);
        d.editor_insert_bytes("é".as_bytes());
        assert_eq!(d.editor_text().len(), EDITOR_MAX);
        assert!(d.editor_text().ends_with('é'));
        assert!(core::str::from_utf8(d.editor_text().as_bytes()).is_ok());
        assert_eq!(d.editor_status(), "editing");
    }

    /// **KT-842** — `Alt+C`/`Alt+V`: copy buffer Editor, paste nối vào buffer; copy tên tệp
    /// đang chọn khi Editor đóng (rồi dán vào Editor).
    #[test]
    fn kt842_editor_copy_paste_and_browse_copy() {
        let (files, _disk) = EditorFiles::new(b"hello");
        let mut d = GuestDesktop::new_with_files(Box::new(files));
        let hello = d.find_file_index(0).unwrap();
        assert!(d.editor_open_node(hello));
        d.editor_insert_bytes(b"abc");
        assert!(d.editor_copy());
        assert_eq!(d.clipboard_bytes(), b"helloabc");
        assert_eq!(d.editor_status(), "copied");
        assert!(d.editor_paste());
        assert_eq!(d.editor_text(), "helloabchelloabc");
        d.editor_close();

        assert!(d.copy_selected_file());
        assert_eq!(d.clipboard_bytes(), b"hello.txt");
        assert!(d.editor_open_node(hello));
        assert!(d.editor_paste());
        assert_eq!(d.editor_text(), "hellohello.txt");
    }

    /// **KT-842** — 10 chu kỳ mở/sửa/lưu/đóng: buffer `String` KHÔNG reallocate (cùng con
    /// trỏ + capacity); mock không cấp phát trong read_file/write_text. Bộ đếm heap thật
    /// (bump 64 KiB) đo bằng QEMU (`test/boot/editor.sh`).
    #[test]
    fn kt842_editor_ten_cycles_keep_capacity_and_pointer() {
        use alloc::rc::Rc;
        use core::cell::Cell;

        struct NoAllocFiles {
            data: [u8; EDITOR_MAX],
            len: usize,
            writes: Rc<Cell<usize>>,
        }

        impl DesktopFs for NoAllocFiles {
            fn list_root(&mut self) -> Result<Vec<FileItem>, FsError> {
                Ok(vec![FileItem {
                    name: String::from("hello.txt"),
                    size: self.len as u64,
                }])
            }

            fn read_preview(&mut self, _name: &str, _max: usize) -> Result<Vec<u8>, FsError> {
                Ok(self.data[..self.len].to_vec())
            }

            fn delete_root(&mut self, _name: &str) -> Result<(), FsError> {
                Ok(())
            }

            fn read_file(&mut self, _name: &str, buf: &mut [u8]) -> Result<usize, FsError> {
                if self.len > buf.len() {
                    return Err(FsError::TooLarge);
                }
                buf[..self.len].copy_from_slice(&self.data[..self.len]);
                Ok(self.len)
            }

            fn write_text(&mut self, _name: &str, data: &[u8]) -> Result<(), FsError> {
                if data.len() > self.data.len() {
                    return Err(FsError::TooLarge);
                }
                self.data[..data.len()].copy_from_slice(data);
                self.len = data.len();
                self.writes.set(self.writes.get() + 1);
                Ok(())
            }
        }

        let writes = Rc::new(Cell::new(0usize));
        let mut d = GuestDesktop::new_with_files(Box::new(NoAllocFiles {
            data: [0u8; EDITOR_MAX],
            len: 5,
            writes: Rc::clone(&writes),
        }));
        {
            let data = *b"hello";
            d.gw.backend_mut()
                .files
                .as_mut()
                .unwrap()
                .write_text("hello.txt", &data)
                .unwrap();
        }
        let hello = d.find_file_index(0).unwrap();
        // Warm-up: mở + lưu một lần để Local giữ writer lease (lần xin lease đầu cấp phát
        // audit/action một lần, ngoài chu kỳ đo).
        assert!(d.editor_open_node(hello));
        d.editor_insert_bytes(b"w");
        assert!(d.editor_save());
        d.editor_close();
        assert_eq!(writes.get(), 2, "init + warm-up");
        assert_eq!(d.editor_capacity(), EDITOR_MAX);

        let cap0 = d.editor_capacity();
        let ptr0 = d.editor_text().as_ptr() as usize;
        for i in 0..10 {
            assert!(d.editor_open_node(hello), "mở lần {i}");
            d.editor_insert_bytes(b"x");
            assert!(d.editor_save(), "lưu lần {i}");
            assert_eq!(d.editor_status(), "saved");
            d.editor_close();
            assert_eq!(d.editor_capacity(), cap0, "capacity đổi ở lần {i}");
            assert_eq!(
                d.editor_text().as_ptr() as usize,
                ptr0,
                "buffer Editor reallocate ở lần {i}"
            );
        }
        assert_eq!(writes.get(), 12, "2 + 10 lần ghi");
        assert!(d.editor_open_node(hello));
        assert_eq!(d.editor_text(), "hellowxxxxxxxxxx");
    }

    /// **`KT-843`** — mock Files có generation đổi được từ "shell" (thread chính test).
    struct WatchState {
        entries: Vec<(String, Vec<u8>)>,
        generation: u64,
        lists: usize,
    }

    struct WatchFiles {
        state: alloc::rc::Rc<core::cell::RefCell<WatchState>>,
    }

    impl DesktopFs for WatchFiles {
        fn list_root(&mut self) -> Result<Vec<FileItem>, FsError> {
            self.list_root_into(&mut Vec::new())?;
            Ok(self
                .state
                .borrow()
                .entries
                .iter()
                .map(|(name, data)| FileItem {
                    name: name.clone(),
                    size: data.len() as u64,
                })
                .collect())
        }

        fn list_root_into(&mut self, out: &mut Vec<FileItem>) -> Result<(), FsError> {
            let mut state = self.state.borrow_mut();
            state.lists += 1;
            out.clear();
            for (name, data) in &state.entries {
                out.push(FileItem {
                    name: name.clone(),
                    size: data.len() as u64,
                });
            }
            Ok(())
        }

        fn read_preview(&mut self, name: &str, _max: usize) -> Result<Vec<u8>, FsError> {
            let state = self.state.borrow();
            state
                .entries
                .iter()
                .find(|(entry, _)| entry == name)
                .map(|(_, data)| data.clone())
                .ok_or(FsError::Abi(8))
        }

        fn delete_root(&mut self, name: &str) -> Result<(), FsError> {
            let mut state = self.state.borrow_mut();
            let before = state.entries.len();
            state.entries.retain(|(entry, _)| entry != name);
            if state.entries.len() == before {
                return Err(FsError::Abi(8));
            }
            state.generation += 1;
            Ok(())
        }

        fn read_file(&mut self, name: &str, buf: &mut [u8]) -> Result<usize, FsError> {
            let state = self.state.borrow();
            let (_, data) = state
                .entries
                .iter()
                .find(|(entry, _)| entry == name)
                .ok_or(FsError::Abi(8))?;
            if data.len() > buf.len() {
                return Err(FsError::TooLarge);
            }
            buf[..data.len()].copy_from_slice(data);
            Ok(data.len())
        }

        fn write_text(&mut self, name: &str, data: &[u8]) -> Result<(), FsError> {
            let mut state = self.state.borrow_mut();
            match state.entries.iter_mut().find(|(entry, _)| entry == name) {
                Some((_, content)) => *content = data.to_vec(),
                None => state.entries.push((String::from(name), data.to_vec())),
            }
            state.generation += 1;
            Ok(())
        }

        fn generation(&mut self) -> Option<u64> {
            Some(self.state.borrow().generation)
        }
    }

    /// **`KT-843`** (`DM-06`) — `poll_files_generation`: gen không đổi ⇒ `None` + **0** `list_root`
    /// và 0 mutation/Upsert; ghi đè cùng kích thước ⇒ `Some(gen)` nhưng danh sách không đổi nên
    /// không mutation; tạo tệp mới ⇒ cây Files có thêm mục + Web nhận khung (`seq` tăng).
    #[test]
    fn kt843_poll_chi_refresh_khi_generation_doi() {
        use alloc::rc::Rc;
        use core::cell::RefCell;
        let state = Rc::new(RefCell::new(WatchState {
            entries: vec![
                (String::from("hello.txt"), b"hello".to_vec()),
                (String::from("notes.txt"), b"notes".to_vec()),
            ],
            generation: 1,
            lists: 0,
        }));
        let mut d = GuestDesktop::new_with_files(Box::new(WatchFiles {
            state: Rc::clone(&state),
        }));
        assert_eq!(d.file_count(), 2);
        let lists0 = state.borrow().lists;
        let seq0 = d.seq();
        // Bỏ khung Hello/Snapshot ban đầu mà `with_backend` đẩy cho remote.
        let _ = d.drain_out();

        // Gen không đổi: không list_root, không seq/khung, không cấp phát mới.
        assert_eq!(d.poll_files_generation(), None);
        assert_eq!(state.borrow().lists, lists0, "gen không đổi ⇒ 0 list_root");
        assert_eq!(d.seq(), seq0);
        assert!(d.drain_out().is_empty());

        // Ghi đè cùng kích thước (5 B) từ "shell": gen đổi, danh sách y nguyên.
        state.borrow_mut().entries[0].1 = b"HELLO".to_vec();
        state.borrow_mut().generation += 1;
        assert_eq!(d.poll_files_generation(), Some(2));
        assert_eq!(
            state.borrow().lists,
            lists0 + 1,
            "gen đổi ⇒ đúng 1 lượt list"
        );
        assert_eq!(d.file_count(), 2);
        assert_eq!(d.seq(), seq0, "danh sách không đổi ⇒ 0 Upsert");
        assert!(d.drain_out().is_empty());

        // Tạo tệp mới từ "shell": cây Files có mục thứ 3 + Web nhận Upsert.
        state
            .borrow_mut()
            .entries
            .push((String::from("watch.txt"), b"abc".to_vec()));
        state.borrow_mut().generation += 1;
        assert_eq!(d.poll_files_generation(), Some(3));
        assert_eq!(state.borrow().lists, lists0 + 2);
        assert_eq!(d.file_count(), 3);
        assert!(
            d.find_file_index(2).is_some(),
            "watch.txt phải vào panel Files"
        );
        assert!(d.seq() > seq0, "Web nhận Upsert/Remove qua gateway");
        assert!(!d.drain_out().is_empty(), "có khung COBS cho Web");

        // Poll lại: gen không đổi ⇒ không list, không việc.
        let seq1 = d.seq();
        assert_eq!(d.poll_files_generation(), None);
        assert_eq!(state.borrow().lists, lists0 + 2);
        assert_eq!(d.seq(), seq1);
        assert!(d.drain_out().is_empty());
    }

    /// **`KT-843`** — edge (c): tệp đang mở trong Editor bị xoá từ shell (gen đổi, refresh bỏ nút);
    /// `editor_save` phải trả `false` + `status=missing`, không recreate/panic.
    #[test]
    fn kt843_editor_save_bao_missing_khi_tep_bi_xoa() {
        use alloc::rc::Rc;
        use core::cell::RefCell;
        let state = Rc::new(RefCell::new(WatchState {
            entries: vec![(String::from("hello.txt"), b"hello".to_vec())],
            generation: 1,
            lists: 0,
        }));
        let mut d = GuestDesktop::new_with_files(Box::new(WatchFiles {
            state: Rc::clone(&state),
        }));
        let node = d.find_file_index(0).expect("hello.txt");
        assert!(d.editor_open_node(node));
        d.editor_insert_bytes(b"!");
        assert!(d.editor_dirty());

        // "shell" xoá tệp + gen tăng; termsrv poll thấy gen đổi ⇒ refresh panel Files.
        state.borrow_mut().entries.clear();
        state.borrow_mut().generation += 1;
        assert_eq!(d.poll_files_generation(), Some(2));
        assert_eq!(d.file_count(), 0, "panel Files không còn hello.txt");

        assert!(!d.editor_save(), "lưu tệp đã bị xoá phải fail");
        assert_eq!(d.editor_status(), "missing");
        assert!(d.editor_open(), "Editor vẫn mở, không panic");
        assert!(d.editor_dirty(), "nội dung chưa lưu vẫn giữ");
        assert!(
            state.borrow().entries.is_empty(),
            "không được recreate tệp đã xoá một cách im lặng"
        );
        d.editor_close();
        assert!(!d.editor_open());
    }
}
