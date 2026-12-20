// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-863`** — Editor/Clipboard cố định của `GuestDesktop`: buffer cấp một lần
//! (`EDITOR_MAX`/`CLIP_MAX`), thao tác mở/sửa/lưu/copy/paste không reallocate.

use alloc::string::String;
use alloc::vec::Vec;

use vifast_gateway_core::fs::MAX_PATH_BYTES;
use vifast_gateway_core::FsError;
use vifast_ui_proto::{Action, NodeId, Role, Value};

use crate::GuestDesktop;

/// **`KT-842`** — trần buffer Editor cố định (byte, cấp **một lần** lúc khởi tạo).
/// **`KT-873`** — nâng **512 → 4096 B (4 KiB)** `[ƯL]` đo thật: buffer `String` 4 KiB + đệm đọc
/// 4 KiB (cấp một lần); sửa/tệp ≤ 4 KiB; mở tệp lớn hơn ⇒ `too large`.
pub const EDITOR_MAX: usize = 4096;
/// **`KT-842`** — trần Clipboard nội bộ (byte).
pub const CLIP_MAX: usize = 256;
/// **`KT-842`** — trần tên tệp Editor giữ (`bytes24` của `fs.vidl` v1).
pub const EDITOR_PATH_MAX: usize = MAX_PATH_BYTES;

/// **`KT-842`** — trạng thái Editor cố định trong `GuestDesktop`: buffer `String` cấp **đúng
/// một lần** (`with_capacity(EDITOR_MAX)`) và chỉ `clear()`/`push_str`/`pop` trong vòng lặp UI
/// (không bao giờ reallocate trên bump heap 64 KiB).
pub(crate) struct Editor {
    pub(crate) open: bool,
    node: Option<NodeId>,
    path: [u8; EDITOR_PATH_MAX],
    path_len: usize,
    text: String,
    /// **`KT-873`** — đệm đọc dùng lại (cấp một lần `EDITOR_MAX`; mở/lưu 0 cấp phát mỗi lần).
    pub(crate) buf: Vec<u8>,
    dirty: bool,
    pub(crate) status: &'static str,
}

impl Editor {
    pub(crate) fn new() -> Self {
        Self {
            open: false,
            node: None,
            path: [0u8; EDITOR_PATH_MAX],
            path_len: 0,
            // **`KT-873`** — cấp trễ ở lần mở Editor đầu tiên (`ensure_buffers`): boot không
            // giữ 8 KiB (text+buf) khi chưa mở Editor ⇒ ảnh app-rig/kt872 ít áp lực heap/fragment.
            text: String::new(),
            buf: Vec::new(),
            dirty: false,
            status: "",
        }
    }

    /// **`KT-873`** — cấp buffer 2×4 KiB một lần (text + probe); idempotent, giữ capacity.
    fn ensure_buffers(&mut self) {
        if self.text.capacity() < EDITOR_MAX {
            self.text.reserve_exact(EDITOR_MAX - self.text.len());
        }
        if self.buf.len() < EDITOR_MAX {
            self.buf.resize(EDITOR_MAX, 0u8);
        }
    }

    pub(crate) fn path_str(&self) -> &str {
        core::str::from_utf8(&self.path[..self.path_len]).unwrap_or("")
    }
}

/// **`KT-842`** — Clipboard nội bộ: mảng cố định, không cấp phát.
pub(crate) struct Clip {
    buf: [u8; CLIP_MAX],
    len: usize,
}

impl Clip {
    pub(crate) fn new() -> Self {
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

impl GuestDesktop {
    /// **`KT-842`** — mở tệp `node` (ListItem của panel Files) vào Editor. Đọc vào buffer
    /// stack `EDITOR_MAX` rồi `clear()`+`push_str` vào `String` đã cấp 1 lần ⇒ **0 cấp phát**.
    /// `true` ⇔ mở được; lỗi ghi vào `editor_status()` (`too large`/`read failed`/…).
    pub fn editor_open_node(&mut self, node: NodeId) -> bool {
        let opened = self.editor_open_node_inner(node);
        self.sync_editor_meta();
        opened
    }

    fn editor_open_node_inner(&mut self, node: NodeId) -> bool {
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
            // **`KT-873`** — thư mục (nhãn kết thúc `/`) không mở vào Editor; tệp trong thư mục
            // con dùng đường dẫn tương đối gốc (`docs/a.txt`) từ state Elm.
            if label.ends_with('/') {
                self.editor.open = false;
                self.editor.status = "not a file";
                return false;
            }
            let Some(index) = self.gw.backend().file_index_of(node) else {
                self.editor.open = false;
                self.editor.status = "not found";
                return false;
            };
            let Some(path) = self.gw.backend().file_path_of(index) else {
                self.editor.open = false;
                self.editor.status = "no name";
                return false;
            };
            let bytes = path.as_bytes();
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
        self.editor.ensure_buffers();
        let mut buf = core::mem::take(&mut self.editor.buf);
        let read = self.gw.backend_mut().read_file_into(name, &mut buf);
        match read {
            Ok(n) => {
                let Ok(text) = core::str::from_utf8(&buf[..n]) else {
                    self.editor.buf = buf;
                    self.editor.open = false;
                    self.editor.status = "invalid utf8";
                    return false;
                };
                let mut text_owned = String::with_capacity(text.len());
                text_owned.push_str(text);
                self.editor.buf = buf;
                self.editor.text.clear();
                self.editor.text.push_str(&text_owned);
                self.editor.path[..name_len].copy_from_slice(&name_buf[..name_len]);
                self.editor.path_len = name_len;
                self.editor.node = Some(node);
                self.editor.open = true;
                self.editor.dirty = false;
                self.editor.status = "opened";
                true
            }
            Err(FsError::TooLarge) => {
                self.editor.buf = buf;
                self.editor.open = false;
                self.editor.status = "too large";
                false
            }
            Err(_) => {
                self.editor.buf = buf;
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
        self.sync_editor_meta();
    }

    /// **`KT-842`** — chèn byte UTF-8 (gõ phím/dán) vào cuối buffer; chặn êm ở `EDITOR_MAX`
    /// **không cắt giữa ký tự UTF-8** (`status = full`/`truncated`).
    pub fn editor_insert_bytes(&mut self, bytes: &[u8]) {
        self.editor_insert_bytes_inner(bytes);
        self.sync_editor_meta();
    }

    fn editor_insert_bytes_inner(&mut self, bytes: &[u8]) {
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
        self.editor_backspace_inner();
        self.sync_editor_meta();
    }

    /// **`KT-880` fix (KT-873 merge)** — backspace buffer **không** phát metadata ngay (dùng
    /// trong IME preedit: marker `ime:` phải thấy `dseq=0`; caller gọi
    /// [`Self::sync_editor_meta_now`] sau khi in marker).
    pub fn editor_backspace_quiet(&mut self) {
        self.editor_backspace_inner();
    }

    /// **`KT-880` fix** — chèn byte buffer **không** phát metadata ngay (IME preedit); xem
    /// [`Self::editor_backspace_quiet`].
    pub fn editor_insert_bytes_quiet(&mut self, bytes: &[u8]) {
        self.editor_insert_bytes_inner(bytes);
    }

    /// **`KT-880` fix (KT-873 merge)** — đồng bộ metadata Label `editor` theo trạng thái buffer
    /// hiện tại (sau khi IME đã in marker `dseq=0`).
    pub fn sync_editor_meta_now(&mut self) {
        self.sync_editor_meta();
    }

    fn editor_backspace_inner(&mut self) {
        if !self.editor.open {
            return;
        }
        if self.editor.text.pop().is_some() {
            self.editor.dirty = true;
            self.editor.status = "editing";
        }
    }

    /// **`KT-842`** — lưu Editor xuống FS. **`KT-866`** — Local đi **cùng cổng** như mọi action
    /// ghi: `Gateway::handle_envelope` (lease → policy `Allow` → backend → audit `Allowed`);
    /// không còn ghi thẳng `backend_mut().write_file`. Agent đi đường `Action::Invoke("save")`
    /// qua Policy ⇒ `pending_confirm` (xem `DesktopBackend::handle`).
    pub fn editor_save(&mut self) -> bool {
        let saved = self.editor_save_inner();
        self.sync_editor_meta();
        saved
    }

    fn editor_save_inner(&mut self) -> bool {
        if !self.editor.open {
            return false;
        }
        if self.pending.is_some() {
            self.editor.status = "blocked";
            return false;
        }
        // **`KT-866`** (`D-06`/`AUD-07`) — audit read-only ⇒ từ chối lưu trước backend.
        if self.gw.audit_read_only().is_some() {
            self.editor.status = "read-only";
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
        self.editor.ensure_buffers();
        let mut probe = core::mem::take(&mut self.editor.buf);
        let probe_len = match self.gw.backend_mut().read_file_into(name, &mut probe) {
            Ok(n) => Some(n),
            Err(FsError::TooLarge) => None,
            Err(_) => {
                self.editor.buf = probe;
                self.editor.dirty = true;
                self.editor.status = "missing";
                return false;
            }
        };
        // **`KT-849`** — nội dung đã đúng như trên đĩa ⇒ khỏi ghi lại (vẫn đã kiểm tồn tại).
        if let Some(n) = probe_len {
            let same = &probe[..n] == self.editor.text.as_bytes();
            self.editor.buf = probe;
            if same {
                self.editor.dirty = false;
                self.editor.status = "saved";
                return true;
            }
        } else {
            self.editor.buf = probe;
        }
        // **`KT-866`** (`AUD-02`/`AUD-09`) — Local save là một action ghi có policy/audit qua
        // gateway (không ghi thẳng backend). Nội dung tệp chỉ đi trong `Action::Invoke.save`
        // tới backend; summary audit tối thiểu (tên tệp + độ dài, xem `summarize_with_label`).
        let Some(node) = self.editor.node else {
            self.editor.status = "not found";
            return false;
        };
        let action = Action::Invoke {
            node,
            name: String::from("save"),
            arg: Value::Text(String::from(self.editor.text.as_str())),
        };
        if self.send_local_write(action, Some(node)) {
            self.editor.dirty = false;
            self.editor.status = "saved";
            true
        } else if self.gw.audit_read_only().is_some() {
            self.editor.status = "read-only";
            false
        } else {
            self.editor.status = "write failed";
            false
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

    /// **`KT-842`** — nội dung clipboard nội bộ.
    pub fn clipboard_bytes(&self) -> &[u8] {
        self.clip.as_bytes()
    }
}
