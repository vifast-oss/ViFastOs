// SPDX-License-Identifier: MIT OR Apache-2.0
//! Authoritative Semantic Tree Store: `NodeId` ổn định (không tái sử dụng), `version` tăng đơn điệu,
//! ghi lại từng biến đổi (`Mutation`) để Gateway phát sự kiện `Upsert`/`Remove` nhất quán.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use vifast_ui_proto::{Node, NodeId, Role, Value};

/// Biến đổi cấp nút phát sinh sau một thao tác trên `TreeStore`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mutation {
    Upsert(Node),
    Remove(NodeId),
}

/// Cây ngữ nghĩa chuẩn duy nhất (một nguồn sự thật).
pub struct TreeStore {
    root: NodeId,
    next_id: NodeId,
    nodes: BTreeMap<NodeId, Node>,
    pending: Vec<Mutation>,
}

impl TreeStore {
    pub fn new(root_label: &str) -> Self {
        let mut root = Node::new(1, None, Role::Root);
        root.label = Some(String::from(root_label));
        root.version = 1;
        let mut nodes = BTreeMap::new();
        nodes.insert(1, root);
        Self {
            root: 1,
            next_id: 2,
            nodes,
            pending: Vec::new(),
        }
    }

    pub fn root(&self) -> NodeId {
        self.root
    }

    pub fn get(&self, id: NodeId) -> Option<&Node> {
        self.nodes.get(&id)
    }

    /// **`KT-840`** — duyệt cây **mượn** theo `NodeId` tăng (`BTreeMap::values`), không clone như
    /// [`TreeStore::snapshot`]: renderer thường trú guest vẽ mỗi khung trên heap bump không thu hồi.
    pub fn iter(&self) -> impl Iterator<Item = &Node> {
        self.nodes.values()
    }

    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// Trả ảnh chụp sắp xếp theo `NodeId` (tất định).
    pub fn snapshot(&self) -> Vec<Node> {
        self.nodes.values().cloned().collect()
    }

    /// Lấy và xoá hàng đợi `Mutation` vừa phát sinh.
    pub fn drain_mutations(&mut self) -> Vec<Mutation> {
        core::mem::take(&mut self.pending)
    }

    /// Cấp `NodeId` mới tăng đơn điệu (không bao giờ tái sử dụng), gắn dưới `parent`.
    pub fn add_node(
        &mut self,
        parent: NodeId,
        role: Role,
        label: Option<&str>,
        value: Value,
        actions: &[&str],
    ) -> Option<NodeId> {
        if !self.nodes.contains_key(&parent) {
            return None;
        }
        let id = self.next_id;
        self.next_id = self.next_id.checked_add(1)?;
        let mut node = Node::new(id, Some(parent), role);
        node.label = label.map(String::from);
        node.value = value;
        node.actions = actions.iter().map(|s| String::from(*s)).collect();
        node.version = 1;

        self.nodes.insert(id, node.clone());
        self.pending.push(Mutation::Upsert(node));

        if let Some(p) = self.nodes.get_mut(&parent) {
            p.children.push(id);
            p.version += 1;
            let p_clone = p.clone();
            self.pending.push(Mutation::Upsert(p_clone));
        }
        Some(id)
    }

    /// Cập nhật một nút hiện có, tự tăng `version` và ghi nhận `Mutation::Upsert`.
    pub fn update_node(&mut self, id: NodeId, f: impl FnOnce(&mut Node)) -> bool {
        let Some(node) = self.nodes.get_mut(&id) else {
            return false;
        };
        f(node);
        node.version += 1;
        let cloned = node.clone();
        self.pending.push(Mutation::Upsert(cloned));
        true
    }

    /// **`KT-870`** — id kế tiếp sẽ cấp (chẩn đoán; block app không bao giờ trùng id hệ thống).
    pub fn next_id(&self) -> NodeId {
        self.next_id
    }

    /// **`KT-870`** — cấp nguyên một block `[base, base+count)` cho subtree app (không giao lại
    /// cho `add_node` hệ thống); trả `base`.
    pub fn reserve_id_block(&mut self, count: u32) -> Option<NodeId> {
        let base = self.next_id;
        let end = base.checked_add(count)?;
        self.next_id = end;
        Some(base)
    }

    /// **`KT-870`** — thêm node với `NodeId` định trước trong block đã cấp (root/node app);
    /// tăng `version` parent + đẩy `Mutation` chuẩn như [`add_node`].
    #[allow(clippy::too_many_arguments)]
    pub fn add_node_with_id(
        &mut self,
        id: NodeId,
        parent: NodeId,
        role: Role,
        label: Option<&str>,
        value: Value,
        actions: &[String],
        state: u32,
    ) -> bool {
        if self.nodes.contains_key(&id) || !self.nodes.contains_key(&parent) {
            return false;
        }
        let mut node = Node::new(id, Some(parent), role);
        node.label = label.map(String::from);
        node.value = value;
        node.actions = actions.to_vec();
        node.state = state;
        node.version = 1;
        self.nodes.insert(id, node.clone());
        self.pending.push(Mutation::Upsert(node));
        if let Some(p) = self.nodes.get_mut(&parent) {
            p.children.push(id);
            p.version += 1;
            let p_clone = p.clone();
            self.pending.push(Mutation::Upsert(p_clone));
        }
        true
    }

    /// **`KT-870`** — xoá một node **lá** (không phải root); tăng `version`/bỏ khỏi `children`
    /// của parent + đẩy `Remove` rồi `Upsert(parent)` chuẩn.
    pub fn remove_leaf(&mut self, id: NodeId) -> bool {
        let Some(node) = self.nodes.get(&id) else {
            return false;
        };
        if id == self.root || !node.children.is_empty() {
            return false;
        }
        let Some(parent) = node.parent else {
            return false;
        };
        self.nodes.remove(&id);
        if let Some(p) = self.nodes.get_mut(&parent) {
            p.children.retain(|&c| c != id);
            p.version += 1;
            self.pending.push(Mutation::Remove(id));
            let p_clone = p.clone();
            self.pending.push(Mutation::Upsert(p_clone));
            true
        } else {
            false
        }
    }

    /// **KT-831** — cập nhật `Value::Text` tại chỗ (tái dùng `String`), tăng `version`, trả bản
    /// clone Node cho `Event::Upsert`. Không đẩy `Mutation` — dùng cho mirror terminal trên ảnh
    /// U-mode heap nhỏ (tránh clone thừa trong `pending`).
    pub fn set_text_node(&mut self, id: NodeId, text: &str) -> Option<Node> {
        if !self.set_text_plain(id, text) {
            return None;
        }
        self.nodes.get(&id).cloned()
    }

    /// **KT-831** — như [`set_text_node`] nhưng **không clone Node** (fast path U-mode: caller
    /// mã hoá `Upsert` thẳng từ cây). Trả `true` nếu nội dung đổi (và `version` tăng).
    pub fn set_text_plain(&mut self, id: NodeId, text: &str) -> bool {
        let Some(node) = self.nodes.get_mut(&id) else {
            return false;
        };
        match &mut node.value {
            Value::Text(s) => {
                if s == text {
                    return false;
                }
                s.clear();
                s.push_str(text);
            }
            _ => node.value = Value::Text(String::from(text)),
        }
        node.version += 1;
        true
    }

    /// Xoá đệ quy nút và toàn bộ cây con; không cho xoá nút gốc (`root`).
    pub fn remove_subtree(&mut self, id: NodeId) -> bool {
        if id == self.root {
            return false;
        }
        let Some(parent_id) = self.nodes.get(&id).and_then(|n| n.parent) else {
            return false;
        };
        let mut order = Vec::new();
        self.collect_postorder(id, &mut order);
        for nid in order {
            self.nodes.remove(&nid);
            self.pending.push(Mutation::Remove(nid));
        }
        if let Some(parent) = self.nodes.get_mut(&parent_id) {
            parent.children.retain(|&c| c != id);
            parent.version += 1;
            let p_clone = parent.clone();
            self.pending.push(Mutation::Upsert(p_clone));
        }
        true
    }

    fn collect_postorder(&self, id: NodeId, out: &mut Vec<NodeId>) {
        if let Some(n) = self.nodes.get(&id) {
            for &c in &n.children {
                self.collect_postorder(c, out);
            }
            out.push(id);
        }
    }

    /// Thay toàn bộ cây bằng ảnh chụp từ nguồn ngoài (G1: `Event::Snapshot` của guest qua bridge).
    ///
    /// Kiểm **trước** khi cài nên lỗi không để lại trạng thái nửa vời: `root` phải tồn tại, chỉ nút
    /// gốc không có parent, quan hệ cha↔con đối xứng, không `NodeId` trùng, mọi nút đi tới được từ gốc.
    pub fn replace_from_snapshot(
        &mut self,
        root: NodeId,
        nodes: Vec<Node>,
    ) -> Result<(), &'static str> {
        let mut map: BTreeMap<NodeId, Node> = BTreeMap::new();
        for n in nodes {
            if map.insert(n.id, n).is_some() {
                return Err("snapshot: NodeId trùng");
            }
        }
        let Some(r) = map.get(&root) else {
            return Err("snapshot: thiếu nút gốc");
        };
        if r.parent.is_some() {
            return Err("snapshot: nút gốc có parent");
        }
        if r.role != Role::Root {
            return Err("snapshot: nút gốc không mang Role::Root");
        }
        for (&id, n) in &map {
            if id != root {
                let Some(pid) = n.parent else {
                    return Err("snapshot: nút thường thiếu parent");
                };
                let Some(p) = map.get(&pid) else {
                    return Err("snapshot: parent không tồn tại");
                };
                if !p.children.contains(&id) {
                    return Err("snapshot: parent không liệt kê con");
                }
            }
            for &cid in &n.children {
                let Some(c) = map.get(&cid) else {
                    return Err("snapshot: con không tồn tại");
                };
                if c.parent != Some(id) {
                    return Err("snapshot: con không trỏ ngược về cha");
                }
            }
        }
        // Đếm nút đi tới được từ gốc bằng ngăn xếp (không đệ quy: ảnh chụp ngoài có thể sâu).
        let mut seen: Vec<NodeId> = Vec::with_capacity(map.len());
        let mut stack: Vec<NodeId> = alloc::vec![root];
        while let Some(id) = stack.pop() {
            if seen.contains(&id) {
                return Err("snapshot: có vòng lặp");
            }
            seen.push(id);
            if let Some(n) = map.get(&id) {
                stack.extend(n.children.iter().copied());
            }
        }
        if seen.len() != map.len() {
            return Err("snapshot: có nút mồ côi");
        }
        let next_id = map
            .keys()
            .next_back()
            .copied()
            .unwrap_or(root)
            .checked_add(1)
            .ok_or("snapshot: tràn NodeId")?;
        self.nodes = map;
        self.root = root;
        self.next_id = next_id;
        self.pending.clear();
        Ok(())
    }

    /// Kiểm bất biến cấu trúc cây: gốc tồn tại, mọi quan hệ cha↔con đối xứng, không vòng lặp.
    pub fn check_invariants(&self) -> Result<(), &'static str> {
        let Some(root) = self.nodes.get(&self.root) else {
            return Err("thiếu nút gốc");
        };
        if root.parent.is_some() {
            return Err("nút gốc có parent");
        }
        for (&id, n) in &self.nodes {
            if n.id != id {
                return Err("lệch key/node.id");
            }
            if id != self.root {
                let Some(pid) = n.parent else {
                    return Err("nút thường thiếu parent");
                };
                let Some(p) = self.nodes.get(&pid) else {
                    return Err("parent không tồn tại");
                };
                if !p.children.contains(&id) {
                    return Err("parent không liệt kê con");
                }
            }
            for &cid in &n.children {
                let Some(c) = self.nodes.get(&cid) else {
                    return Err("con không tồn tại");
                };
                if c.parent != Some(id) {
                    return Err("con không trỏ ngược về cha");
                }
            }
        }
        // Đếm số nút đi tới được từ gốc (chống vòng lặp & nút mồ côi)
        let mut visited = Vec::new();
        self.collect_postorder(self.root, &mut visited);
        if visited.len() != self.nodes.len() {
            return Err("có nút mồ côi hoặc vòng lặp");
        }
        Ok(())
    }
}
