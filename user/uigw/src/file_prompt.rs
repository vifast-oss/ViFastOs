// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-873`** — thao tác Files/Editor trên `GuestDesktop` đi qua SDK Elm:
//! prompt nhập tên (tạo tệp/thư mục/đổi tên), lên thư mục cha (`up`), và đồng bộ metadata
//! Editor vào cây (`Label "editor"` dưới Window Files). Mọi thao tác ghi đi qua
//! `send_local_write` (lease → policy → backend → audit, fail-closed) — **không** bypass quyền.

use alloc::string::String;

use vifast_ui_proto::{Action, Value};

use crate::elm_desktop::{EditorMeta, PromptKind, NAME_MAX};
use crate::GuestDesktop;

/// Kết quả một phím trong prompt nhập tên.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PromptOutcome {
    /// Chưa xong (đang gõ/xoá ký tự).
    Pending,
    /// Esc — huỷ prompt.
    Cancel,
    /// Enter — đã gửi action gateway; `ok` = audit `Allowed` (đã thực thi thật).
    Submit { op: &'static str, ok: bool },
}

impl GuestDesktop {
    /// **`KT-873`** — đồng bộ metadata Editor (mở/đường dẫn/status) vào `Label "editor"` của
    /// cây qua SDK (chỉ dispatch khi khác state; `editor.sh` 10 chu kỳ mở/lưu/đóng vẫn 1 node
    /// tại chỗ, buffer Editor 0 realloc).
    pub(crate) fn sync_editor_meta(&mut self) {
        // **`KT-873`** — không đổi (open, path, status) ⇒ 0 cấp phát, 0 dispatch (gõ chữ liên
        // tiếp trong cùng status "editing" không churn heap/free-list).
        if self.gw.backend().editor_meta_matches(
            self.editor.open,
            self.editor.path_str(),
            self.editor.status,
        ) {
            return;
        }
        let meta = EditorMeta {
            open: self.editor.open,
            path: String::from(self.editor.path_str()),
            status: self.editor.status,
        };
        let mut changed = false;
        let deliveries = self.gw.with_backend_and_tree(|backend, tree| {
            changed = backend.set_editor_meta(tree, meta);
        });
        if changed {
            self.capture_deliveries(deliveries, None);
        }
    }

    /// Prompt nhập tên đang mở?
    pub fn file_prompt_active(&self) -> bool {
        self.gw.backend().prompt_active()
    }

    /// Thư mục hiện tại của panel Files (chẩn đoán/marker).
    pub fn files_cwd(&self) -> &str {
        self.gw.backend().files_cwd()
    }

    /// Prompt nhập tên hiện tại `(kind, text)` (nếu đang mở) — host test/chẩn đoán.
    pub fn prompt_snapshot(&self) -> Option<(PromptKind, String)> {
        self.gw.backend().prompt_snapshot()
    }

    /// Mở prompt nhập tên (`create`/`mkdir`/`rename`). `Rename` cần có mục đang chọn.
    pub fn file_prompt_begin(&mut self, kind: PromptKind) -> bool {
        let mut ok = false;
        let deliveries = self.gw.with_backend_and_tree(|backend, tree| {
            ok = backend.prompt_begin(tree, kind);
        });
        if ok {
            self.capture_deliveries(deliveries, None);
        }
        ok
    }

    /// Một phím trong prompt: ký tự ASCII in được thêm vào tên, Backspace xoá, Enter gửi action
    /// gateway, Esc huỷ. Trả [`PromptOutcome`].
    pub fn file_prompt_key(&mut self, bytes: &[u8]) -> PromptOutcome {
        let Some((kind, text)) = self.gw.backend().prompt_snapshot() else {
            return PromptOutcome::Pending;
        };
        let mut code = 0u8;
        let deliveries = self.gw.with_backend_and_tree(|backend, tree| {
            code = backend.prompt_feed(tree, bytes);
        });
        if code == 1 {
            self.capture_deliveries(deliveries, None);
        }
        match code {
            2 => {
                self.clear_file_prompt();
                PromptOutcome::Cancel
            }
            3 => {
                self.clear_file_prompt();
                let op = kind.action();
                let ok = self.submit_file_prompt(kind, &text);
                PromptOutcome::Submit { op, ok }
            }
            _ => PromptOutcome::Pending,
        }
    }

    fn clear_file_prompt(&mut self) {
        let deliveries = self.gw.with_backend_and_tree(|backend, tree| {
            backend.elm_dispatch(tree, crate::elm_desktop::Msg::Prompt(None));
        });
        self.capture_deliveries(deliveries, None);
    }

    /// Gửi action `create`/`mkdir` (đích: node `List "files"`) hoặc `rename` (đích: mục đang
    /// chọn) qua gateway Local (`send_local_write`: lease + policy + backend + audit).
    fn submit_file_prompt(&mut self, kind: PromptKind, text: &str) -> bool {
        if text.is_empty() || text.len() > NAME_MAX {
            return false;
        }
        let node = match kind {
            PromptKind::CreateFile | PromptKind::CreateDir => {
                self.gw.backend().files_list_node_id()
            }
            PromptKind::Rename => self.gw.backend().selected_file(),
        };
        let Some(node) = node else {
            return false;
        };
        let action = Action::Invoke {
            node,
            name: String::from(kind.action()),
            arg: Value::Text(String::from(text)),
        };
        self.send_local_write(action, Some(node))
    }

    /// **`KT-873`** — `Alt+U` khi focus Files: action `up` trên node `List "files"` (lên thư
    /// mục cha) qua gateway Local.
    pub fn files_up_action(&mut self) -> bool {
        let Some(node) = self.gw.backend().files_list_node_id() else {
            return false;
        };
        let action = Action::Invoke {
            node,
            name: String::from("up"),
            arg: Value::None,
        };
        self.send_local_write(action, Some(node))
    }
}
