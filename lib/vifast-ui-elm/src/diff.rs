// SPDX-License-Identifier: MIT OR Apache-2.0
//! Keyed diff: cây view `Elem` → danh sách `Op` tối thiểu; `NodeId` ổn định theo key ngữ nghĩa.
//!
//! # Mô hình
//!
//! * Danh tính node = `(NodeId cha, Key)` ⇒ key cùng cha giữ nguyên `NodeId` qua mọi frame, kể cả
//!   khi thứ tự con đổi hoặc node khác đổi. Key mới (hoặc key đã bị xoá trước đó) nhận `NodeId`
//!   mới **tăng đơn điệu** trong `IdBlock [base, base + count)`; `NodeId` đã phát không bao giờ
//!   được tái sử dụng (khớp `KT-869` §2.5).
//! * Mỗi frame chỉ phát `Op::Upsert` cho node **mới hoặc đổi** (role/label/value/actions/state/
//!   parent/children) và `Op::Remove` cho node biến mất (postorder: con trước cha). Node không
//!   đổi không phát op nào; **không có `Snapshot` toàn cây** trong API này.
//! * `expected_version`: node mới ⇒ `None`; node đổi ⇒ `Some(v)` với `v` là version trong mirror
//!   (khởi tạo 1 khi node được phát, cập nhật lại bằng [`Renderer::on_patched`] /
//!   [`Renderer::on_tree_upsert`] khi gateway trả `Patched.versions`/`TreeUpsert`). Node phát ra
//!   mang `version = v + 1` (dự đoán theo khuôn `TreeStore`; gateway vẫn là trọng tài).
//! * Thứ tự op: `Remove` trước (postorder), rồi `Upsert` (preorder: cha trước con) để host/gateway
//!   áp tuần tự vẫn hợp lệ.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;
use alloc::vec::Vec;

use vifast_ui_proto::{Node, NodeId, Role};

use crate::key::{Elem, Key};

/// Trần node sống của app v0.1 (`KT-869` §3.2 `APP_MAX_NODES`, gồm root). Gateway là trọng tài;
/// SDK chỉ xuất hằng để app khai manifest/kiểm host.
pub const APP_MAX_NODES: u32 = 16;
/// Trần op mỗi `Patch` của app bridge v0.1 (`KT-869` §3.2 `APP_MAX_OPS_PER_PATCH`).
pub const APP_MAX_OPS_PER_PATCH: usize = 16;

/// Block `NodeId` gateway cấp cho app: `[base, base + count)`; `base` là root `Window`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IdBlock {
    /// `NodeId` đầu tiên của block (root).
    pub base: NodeId,
    /// Số id được cấp (gồm root); `0` ⇒ `DiffError::BadBlock`.
    pub count: u32,
}

impl IdBlock {
    /// Dựng block.
    pub const fn new(base: NodeId, count: u32) -> Self {
        IdBlock { base, count }
    }

    fn end(self) -> u64 {
        u64::from(self.base) + u64::from(self.count)
    }
}

/// Một op app gửi cho gateway (`KT-869` §2.3 `AppOp`, dùng `Node` đầy đủ của protocol).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Op {
    /// Tạo mới (`expected_version = None`) hoặc cập nhật node đang sống (`Some(version)`).
    Upsert {
        /// Node đầy đủ (gồm `parent`/`children`/`version`).
        node: Node,
        /// Version app mong node đang có; `None` chỉ cho node mới.
        expected_version: Option<u64>,
    },
    /// Xoá node (key biến mất khỏi view); id bị thu hồi, không tái sử dụng.
    Remove {
        /// `NodeId` bị xoá.
        id: NodeId,
        /// Version app mong node đang có.
        expected_version: Option<u64>,
    },
}

impl Op {
    /// `NodeId` mà op tác động.
    pub fn id(&self) -> NodeId {
        match self {
            Op::Upsert { node, .. } => node.id,
            Op::Remove { id, .. } => *id,
        }
    }
}

/// Lỗi dựng keyed diff — fail-closed, **không panic**; `render` lỗi thì trạng thái renderer, cây
/// đã phát và cấp phát id đều **không đổi**.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DiffError {
    /// `IdBlock.count == 0` — không có id nào (kể cả root).
    BadBlock,
    /// Key của root đổi giữa các frame (root là `Window` cố định của app).
    RootKeyChanged {
        /// Key root ở frame trước.
        was: String,
        /// Key root ở frame này.
        now: String,
    },
    /// Hai con cùng cha (hoặc hai node) dùng trùng key.
    DuplicateKey {
        /// `NodeId` của cha (với xung đột id trùng, là cha đang dựng).
        parent: NodeId,
        /// Key bị trùng.
        key: String,
    },
    /// Block id đã hết (mọi id trong `[base, base + count)` đã cấp) — không tự cấp ngoài block.
    IdBlockExhausted,
    /// `Node.version` chạm `u64::MAX` — không tăng được nữa.
    VersionOverflow,
}

/// Bộ dựng keyed diff: giữ cây frame trước + ánh xạ key → `NodeId` + mirror version.
///
/// Hai chế độ:
/// * [`Renderer::new`] — SDK sở hữu cả root (`NodeId = base`): frame đầu phát `Upsert` cho root
///   và toàn bộ con.
/// * [`Renderer::with_host_root`] — gateway đã tạo root `Window` tại `base` (version 1) theo
///   `KT-869` §2.5: SDK chỉ diff phần con, **không** phát op cho root (thuộc tính root và thứ tự
///   con chỉ-đổi-thứ-tự của root do gateway/manifest quản lý).
pub struct Renderer {
    block: IdBlock,
    own_root: bool,
    next_id: u64,
    root_key: Option<Key>,
    live: BTreeMap<NodeId, Node>,
    keys: BTreeMap<(NodeId, Key), NodeId>,
}

struct BuildState {
    nodes: BTreeMap<NodeId, Node>,
    keys: BTreeMap<(NodeId, Key), NodeId>,
    next_id: u64,
    used: BTreeSet<NodeId>,
}

impl BuildState {
    fn alloc(&mut self, block: IdBlock) -> Result<NodeId, DiffError> {
        let candidate = self.next_id;
        if candidate >= block.end() || candidate > u64::from(u32::MAX) {
            return Err(DiffError::IdBlockExhausted);
        }
        self.next_id = candidate + 1;
        Ok(candidate as NodeId)
    }
}

impl Renderer {
    /// Chế độ thường: SDK sở hữu root (`NodeId = block.base`), frame đầu tạo root bằng `Upsert`.
    pub fn new(block: IdBlock) -> Self {
        Renderer {
            block,
            own_root: true,
            next_id: u64::from(block.base) + 1,
            root_key: None,
            live: BTreeMap::new(),
            keys: BTreeMap::new(),
        }
    }

    /// Chế độ app bridge: gateway đã tạo root `Window` tại `block.base` (version 1). SDK chỉ phát
    /// op cho các node con; root không bao giờ được tạo/xoá/`Upsert` bởi SDK.
    pub fn with_host_root(block: IdBlock) -> Self {
        Self::with_host_root_from(block, block.base.saturating_add(1))
    }

    /// **`KT-873`** — như [`with_host_root`](Self::with_host_root) nhưng id con đầu tiên cấp phát
    /// là `first_child` (host đã tạo sẵn node khác trong cùng dải id sau root — ví dụ Terminal
    /// của desktop — nên SDK bắt đầu cấp id sau các node đó; block vẫn phải phủ hết chúng).
    /// `first_child <= block.base` ⇒ kẹp về `block.base + 1` (hành vi như `with_host_root`).
    pub fn with_host_root_from(block: IdBlock, first_child: NodeId) -> Self {
        let mut live = BTreeMap::new();
        let mut root = Node::new(block.base, None, Role::Window);
        root.version = 1;
        live.insert(block.base, root);
        Renderer {
            block,
            own_root: false,
            next_id: u64::from(first_child).max(u64::from(block.base) + 1),
            root_key: None,
            live,
            keys: BTreeMap::new(),
        }
    }

    /// `NodeId` của root (`block.base`).
    pub fn root_id(&self) -> NodeId {
        self.block.base
    }

    /// `NodeId` kế tiếp Renderer sẽ cấp (chẩn đoán/compat id).
    pub fn next_id(&self) -> NodeId {
        self.next_id as NodeId
    }

    /// **compat `app-rig-kt872`** — nhảy `NodeId` kế tiếp lên `next` (trong block) mà không cấp
    /// node; dùng sau frame boot để id SDK mới rời dải app root thấp. `false` nếu `next` không
    /// tăng hoặc vượt block.
    pub fn skip_ids_to(&mut self, next: NodeId) -> bool {
        let Some(end) = self.block.base.checked_add(self.block.count) else {
            return false;
        };
        let next = u64::from(next);
        if next <= self.next_id || next >= u64::from(end) {
            return false;
        }
        self.next_id = next;
        true
    }

    /// Block id đang dùng.
    pub fn block(&self) -> IdBlock {
        self.block
    }

    /// `NodeId` hiện tại của một con theo `(parent, key)`.
    pub fn child_id(&self, parent: NodeId, key: &str) -> Option<NodeId> {
        self.keys.get(&(parent, Key::from(key))).copied()
    }

    /// `NodeId` theo đường key từ root (phần tử đầu là key root), ví dụ `["win", "items", "row-1"]`.
    pub fn id_of(&self, path: &[&str]) -> Option<NodeId> {
        let first = path.first()?;
        if self.root_key.as_ref().map(Key::as_str) != Some(*first) {
            return None;
        }
        let mut id = self.block.base;
        for key in &path[1..] {
            id = self.child_id(id, key)?;
        }
        Some(id)
    }

    /// Node đang sống trong mirror của SDK theo `NodeId` (kể cả root ở chế độ host-root).
    pub fn node(&self, id: NodeId) -> Option<&Node> {
        self.live.get(&id)
    }

    /// Số node đang sống trong mirror.
    pub fn live_len(&self) -> usize {
        self.live.len()
    }

    /// Cập nhật mirror version từ phản hồi gateway (`Patched.versions`): chỉ đổi version của node
    /// đang sống, không đổi nội dung.
    pub fn on_patched(&mut self, versions: &[(NodeId, u64)]) {
        for &(id, version) in versions {
            if let Some(node) = self.live.get_mut(&id) {
                node.version = version;
            }
        }
    }

    /// Cập nhật mirror version từ `TreeUpsert`/echo của gateway (`node.id`, `node.version`).
    pub fn on_tree_upsert(&mut self, node: &Node) {
        if let Some(live) = self.live.get_mut(&node.id) {
            live.version = node.version;
        }
    }

    /// Tính keyed diff giữa view này và frame trước.
    ///
    /// Lỗi (trùng key, block hết, root key đổi…) được trả về **trước khi** commit: lần gọi sau
    /// vẫn thấy đúng trạng thái của frame hợp lệ gần nhất.
    pub fn render(&mut self, view: &Elem) -> Result<Vec<Op>, DiffError> {
        if self.block.count == 0 {
            return Err(DiffError::BadBlock);
        }
        if let Some(was) = &self.root_key {
            if was != &view.key {
                return Err(DiffError::RootKeyChanged {
                    was: was.as_str().into(),
                    now: view.key.as_str().into(),
                });
            }
        }

        let root_id = self.block.base;
        let mut built = BuildState {
            nodes: BTreeMap::new(),
            keys: BTreeMap::new(),
            next_id: self.next_id,
            used: BTreeSet::new(),
        };
        self.build(view, root_id, None, &mut built)?;

        let mut ops = Vec::new();

        // 1) Remove: node cũ không còn trong cây mới, postorder (con trước cha).
        let mut removed = Vec::new();
        self.collect_removed(root_id, &built.nodes, &mut removed);
        for id in removed {
            if let Some(old) = self.live.get(&id) {
                ops.push(Op::Remove {
                    id,
                    expected_version: Some(old.version),
                });
            }
        }

        // 2) Upsert: preorder (cha trước con); chỉ node mới hoặc node đổi.
        let mut order = Vec::new();
        collect_preorder(root_id, &built.nodes, &mut order);
        for id in order {
            if !self.own_root && id == root_id {
                continue;
            }
            let Some(new_node) = built.nodes.get(&id).cloned() else {
                continue;
            };
            let old = self.live.get(&id).cloned();
            let changed = match &old {
                None => true,
                Some(old) => node_changed(old, &new_node),
            };
            if !changed {
                continue;
            }
            let mut node = new_node;
            let expected = match &old {
                None => {
                    node.version = 1;
                    None
                }
                Some(old) => {
                    node.version = old
                        .version
                        .checked_add(1)
                        .ok_or(DiffError::VersionOverflow)?;
                    Some(old.version)
                }
            };
            built.nodes.insert(id, node.clone());
            ops.push(Op::Upsert {
                node,
                expected_version: expected,
            });
        }

        // 3) Commit trạng thái sau khi mọi bước đã thành công.
        self.next_id = built.next_id;
        self.live = built.nodes;
        self.keys = built.keys;
        self.root_key = Some(view.key.clone());
        Ok(ops)
    }

    fn build(
        &self,
        elem: &Elem,
        id: NodeId,
        parent: Option<NodeId>,
        out: &mut BuildState,
    ) -> Result<(), DiffError> {
        if !out.used.insert(id) {
            return Err(DiffError::DuplicateKey {
                parent: parent.unwrap_or(id),
                key: elem.key.as_str().into(),
            });
        }
        let mut children = Vec::with_capacity(elem.children.len());
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        for child in &elem.children {
            if !seen.insert(child.key.as_str()) {
                return Err(DiffError::DuplicateKey {
                    parent: id,
                    key: child.key.as_str().into(),
                });
            }
            let child_id = match self.keys.get(&(id, child.key.clone())) {
                Some(&existing) => existing,
                None => out.alloc(self.block)?,
            };
            out.keys.insert((id, child.key.clone()), child_id);
            children.push(child_id);
            self.build(child, child_id, Some(id), out)?;
        }
        let version = self.live.get(&id).map_or(0, |node| node.version);
        out.nodes.insert(
            id,
            Node {
                id,
                parent,
                role: elem.role,
                label: elem.label.clone(),
                value: elem.value.clone(),
                actions: elem.actions.clone(),
                state: elem.state,
                children,
                version,
            },
        );
        Ok(())
    }

    fn collect_removed(
        &self,
        id: NodeId,
        new_nodes: &BTreeMap<NodeId, Node>,
        out: &mut Vec<NodeId>,
    ) {
        let Some(old) = self.live.get(&id) else {
            return;
        };
        for &child in &old.children {
            self.collect_removed(child, new_nodes, out);
        }
        if id != self.block.base && !new_nodes.contains_key(&id) {
            out.push(id);
        }
    }
}

fn node_changed(old: &Node, new: &Node) -> bool {
    old.parent != new.parent
        || old.role != new.role
        || old.label != new.label
        || old.value != new.value
        || old.actions != new.actions
        || old.state != new.state
        || old.children != new.children
}

fn collect_preorder(id: NodeId, nodes: &BTreeMap<NodeId, Node>, out: &mut Vec<NodeId>) {
    let Some(node) = nodes.get(&id) else {
        return;
    };
    out.push(id);
    for &child in &node.children {
        collect_preorder(child, nodes, out);
    }
}

/// Chia danh sách op thành từng batch ≤ `max` op (mỗi `Patch` của app bridge ≤
/// `APP_MAX_OPS_PER_PATCH`). `max == 0` ⇒ không có batch nào.
pub fn chunk_ops(ops: &[Op], max: usize) -> Vec<&[Op]> {
    if max == 0 {
        return Vec::new();
    }
    ops.chunks(max).collect()
}
