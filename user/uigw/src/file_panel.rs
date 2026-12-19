// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-863`** — thao tác panel Files trên `GuestDesktop`: truy vấn nút, chọn/xoá tệp,
//! poll `generation()` và refresh cây (`KT-835`/`KT-843`).

use alloc::string::String;
use alloc::vec::Vec;

use vifast_ui_proto::{Action, Node, NodeId, Role, Value};

use crate::GuestDesktop;

impl GuestDesktop {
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
}
