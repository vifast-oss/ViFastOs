// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-863`** — thao tác panel Files trên `GuestDesktop`: truy vấn nút, chọn/xoá tệp,
//! poll `generation()` và refresh cây (`KT-835`/`KT-843`).

use alloc::string::String;
use alloc::vec::Vec;

use vifast_ui_proto::{Action, Node, NodeId, Value};

use crate::GuestDesktop;

impl GuestDesktop {
    /// Số tệp hiện có trong panel Files — **không clone Node** (heap desktop nhỏ).
    pub fn file_count(&self) -> usize {
        self.gw.backend().file_len()
    }

    /// `NodeId` của mục Files thứ `index` — **không clone Node**.
    pub fn find_file_index(&self, index: usize) -> Option<NodeId> {
        self.gw.backend().file_node_id(index)
    }

    /// Vị trí của một `NodeId` trong panel Files (nếu có).
    pub fn file_index(&self, node: NodeId) -> Option<usize> {
        self.gw.backend().file_index_of(node)
    }

    pub fn select_file_node(&mut self, node: NodeId) {
        // Đã chọn đúng nút ⇒ chỉ cần bảo đảm Local có writer lease (preempt khi cần), không
        // phát thêm action/Upsert/audit (mỗi lần Tab ngang Files là một write thừa tốn heap).
        if self.gw.backend().selected_file() == Some(node) {
            self.ensure_local_lease();
            return;
        }
        // **`KT-873`** — mục thư mục (nhãn kết thúc `/`): `select` chỉ chọn (không điều hướng,
        // không đọc preview); tệp thường: `open` như cũ (preview + chọn).
        let is_dir = self
            .gw
            .tree()
            .get(node)
            .and_then(|n| n.label.as_deref())
            .is_some_and(|label| label.ends_with('/'));
        let name = if is_dir { "select" } else { "open" };
        let action = Action::Invoke {
            node,
            name: String::from(name),
            arg: Value::None,
        };
        self.send_local_action(action, Some(node));
    }

    /// **`KT-873`** — mở mục đang chọn (tệp: preview; thư mục: đi vào thư mục con).
    pub fn open_file_node(&mut self, node: NodeId) {
        let action = Action::Invoke {
            node,
            name: String::from("open"),
            arg: Value::None,
        };
        self.send_local_action(action, Some(node));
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

    /// **`KT-873`** — dựng app Elm Files/Processes/Text + render lần đầu **sau** `Desktop::init`
    /// (stack termsrv sát đáy; xem `DesktopBackend::ensure_elm`). Fail-closed nếu render lỗi.
    pub fn boot_elm(&mut self) {
        let deliveries = self.gw.with_backend_and_tree(|backend, tree| {
            backend.ensure_elm(tree);
        });
        self.capture_deliveries(deliveries, None);
    }

    /// **`KT-843`** — thế hệ Files hiện tại (đọc 1 IPC; dùng cho chẩn đoán/host test).
    pub fn files_generation(&mut self) -> Option<u64> {
        self.gw.backend_mut().files_generation()
    }

    pub fn delete_file_node(&mut self, node: NodeId) {
        let action = Action::Invoke {
            node,
            name: String::from("delete"),
            arg: Value::None,
        };
        self.send_local_action(action, Some(node));
    }

    pub fn file_nodes(&self) -> Vec<Node> {
        let mut out = Vec::new();
        for i in 0..self.gw.backend().file_len() {
            if let Some(id) = self.gw.backend().file_node_id(i) {
                if let Some(n) = self.gw.tree().get(id) {
                    out.push(n.clone());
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
}
