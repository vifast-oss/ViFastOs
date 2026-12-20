// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-870`** (`KT-869`/`D2-393`) — app bridge user-space: app ngoài nhận **subtree riêng**
//! (root `Role::Window` + block `NodeId`) dưới `Root`, patch nguyên khối có
//! `expected_version`/quota/rate, echo `AppEvent`, vòng đời `Register → Active → Close |
//! timeout(50 tick) | Revoke`, tự gỡ subtree + huỷ focus/preedit/Confirm/pending khi app chết,
//! audit `Actor::App(instance)`.
//!
//! Bất biến: app **không phải client** (policy deny tuyệt đối; `handle_envelope`/`handle_resize`
//! chặn trước mọi nhánh); `Upsert`/`Remove` chỉ chạm `[id_base, id_base + id_count)`, node mới
//! `> high_water` (id không tái dùng), root chỉ đổi label/value/state, `Remove` chỉ lá; một op
//! lỗi ⇒ 0 đổi cây/seq (validate bản nháp trước, audit Allowed trước mutation); quota node/byte
//! sau patch, rate 30/120 tick kiểm trước validate, dedupe 16 `msg_id`; teardown gửi `Remove`
//! chuẩn + `Rejected` pending/Confirm, reconcile input, tombstone giữ actor; event có biên, không
//! gửi `Snapshot`/node ngoài subtree/preedit.
use alloc::collections::{BTreeMap, VecDeque};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use vifast_ui_proto::appbr::{
    is_app_role, node_bytes, validate_manifest, AppEvent, AppManifest, AppNode, AppOp,
    AppRejectCode, AppRevokeReason, APP_ACTION_NAME_MAX, APP_DEDUPE_PER_APP,
    APP_HEARTBEAT_DEADLINE, APP_LABEL_MAX, APP_MAX_ACTIONS_PER_NODE, APP_MAX_INSTANCES,
    APP_MAX_OPS_PER_PATCH, APP_MAX_PENDING_ACTIONS, APP_PATCH_WINDOW_TICKS, APP_SURROUNDING_MAX,
    APP_TEXT_MAX,
};
use vifast_ui_proto::{
    ActionId, Actor, ClientId, FieldKind, InputSessionId, NodeId, RejectReason, Role, Seq,
    Surrounding, Value,
};

use crate::gateway::{AppBackend, Delivery, Gateway};
use crate::input::InputReject;
use crate::policy::{AuditEntry, AuditOutcome};
use crate::store::Mutation;

const KIND_PATCH: u8 = 0;
const KIND_HEARTBEAT: u8 = 1;
const KIND_CLOSE: u8 = 2;
/// Số kênh đã đóng được giữ tombstone (actor/audit + dedupe); bounded, cũ nhất bị bỏ.
const APP_CLOSED_CHANNELS_MAX: usize = 32;
/// Trần hàng đợi `AppEvent` (không drop im lặng: patch/pending kiểm trước khi nhận).
pub const APP_EVENT_QUEUE_MAX: usize = 64;

/// Kết quả đã trả cho app, giữ để khử trùng lặp `msg_id` (tối đa `APP_DEDUPE_PER_APP`).
#[derive(Clone, Debug)]
enum Cached {
    Patched(Result<AppPatched, AppRejectCode>),
    Heartbeat,
    Closed,
}

/// Phản hồi `Registered` trả cho app (API host): root + block + quota được cấp.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppRegistered {
    pub instance: u32,
    pub root: NodeId,
    pub id_base: NodeId,
    pub id_count: u32,
    pub max_nodes: u32,
    pub max_bytes: u32,
    pub max_patch_rate: u32,
}

/// Phản hồi `Patched` trả cho app (API host).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppPatched {
    pub msg_id: u64,
    pub seq: Seq,
    pub versions: Vec<(NodeId, u64)>,
}
struct PendingInvoke {
    client: ClientId,
    actor: Actor,
    action_id: ActionId,
    node: NodeId,
    summary: String,
    confirmed_ticket: Option<u64>,
    created_tick: u64,
}
struct AppInstance {
    instance: u32,
    channel: u32,
    manifest: AppManifest,
    root: NodeId,
    id_base: NodeId,
    id_count: u32,
    max_nodes: u32,
    max_bytes: u32,
    max_patch_rate: u32,
    high_water: NodeId,
    last_seen: u64,
    window_start: u64,
    rate_count: u32,
    dedupe: VecDeque<(u8, u64, Cached)>,
    events: VecDeque<AppEvent>,
    pending: BTreeMap<u64, PendingInvoke>,
    next_invoke: u64,
}
struct ClosedChannel {
    instance: u32,
    reason: Option<AppRevokeReason>,
    dedupe: VecDeque<(u8, u64, Cached)>,
    events: VecDeque<AppEvent>,
}
enum ChannelState {
    Live(u32),
    Closed(ClosedChannel),
}
/// **`KT-870`** — registry app bridge của một `Gateway` (mặc định `APP_MAX_INSTANCES = 1`).
pub struct AppRegistry {
    max_live: usize,
    next_instance: u32,
    live: BTreeMap<u32, AppInstance>,
    channels: BTreeMap<u32, ChannelState>,
    closed_order: VecDeque<u32>,
}
impl Default for AppRegistry {
    fn default() -> Self {
        Self {
            max_live: APP_MAX_INSTANCES,
            next_instance: 0,
            live: BTreeMap::new(),
            channels: BTreeMap::new(),
            closed_order: VecDeque::new(),
        }
    }
}
fn find_cached(dedupe: &VecDeque<(u8, u64, Cached)>, kind: u8, msg_id: u64) -> Option<Cached> {
    dedupe
        .iter()
        .rev()
        .find(|(k, m, _)| *k == kind && *m == msg_id)
        .map(|(_, _, c)| c.clone())
}
fn push_cached(dedupe: &mut VecDeque<(u8, u64, Cached)>, kind: u8, msg_id: u64, cached: Cached) {
    if dedupe.len() >= APP_DEDUPE_PER_APP {
        dedupe.pop_front();
    }
    dedupe.push_back((kind, msg_id, cached));
}
#[derive(Clone)]
struct DraftNode {
    parent: Option<NodeId>,
    role: Role,
    label: Option<String>,
    value: Value,
    actions: Vec<String>,
    state: u32,
    version: u64,
    children: Vec<NodeId>,
}
enum TeardownKind {
    Close,
    Revoke(AppRevokeReason),
    Timeout,
}
impl<B: AppBackend> Gateway<B> {
    // ------------------------------------------------------------ API app bridge (host/guest)
    /// **`KT-870`** — cho phép tối đa `max` app instance sống (test nội bộ; production giữ
    /// `APP_MAX_INSTANCES = 1`, không có API transport nào nâng giá trị này).
    pub fn set_app_max_instances(&mut self, max: usize) {
        self.apps.max_live = max.max(1);
    }
    pub fn app_live(&self) -> usize {
        self.apps.live.len()
    }
    /// Actor chủ của node nếu node thuộc subtree app đang sống.
    pub fn app_actor_of_node(&self, node: NodeId) -> Option<Actor> {
        self.apps
            .live
            .values()
            .find(|i| self.apps.owns(i, node) && self.tree.get(node).is_some())
            .map(|i| Actor::App(i.instance))
    }
    /// Lấy (và xoá) hàng đợi `AppEvent` của kênh (kể cả `Revoked` còn trong tombstone).
    pub fn take_app_events(&mut self, channel: u32) -> Vec<AppEvent> {
        let AppRegistry { live, channels, .. } = &mut self.apps;
        match channels.get_mut(&channel) {
            Some(ChannelState::Live(id)) => live
                .get_mut(id)
                .map(|i| i.events.drain(..).collect())
                .unwrap_or_default(),
            Some(ChannelState::Closed(c)) => c.events.drain(..).collect(),
            None => Vec::new(),
        }
    }
    pub fn app_register(
        &mut self,
        channel: u32,
        manifest: AppManifest,
    ) -> (Result<AppRegistered, AppRejectCode>, Vec<Delivery>) {
        // Kênh đã dùng (sống/đã đóng) ⇒ không mở lại; kênh lỗi bị đóng fail-closed.
        match self.apps.channels.get(&channel) {
            Some(ChannelState::Live(id)) => {
                let id = *id;
                self.op_reject_at(id, "app_register", AppRejectCode::AlreadyRegistered);
                return (Err(AppRejectCode::AlreadyRegistered), Vec::new());
            }
            Some(ChannelState::Closed(c)) => {
                let (inst, rev) = (c.instance, c.reason);
                let code = if rev.is_some() {
                    AppRejectCode::Revoked
                } else {
                    AppRejectCode::NotRegistered
                };
                self.op_reject_at(inst, "app_register", code);
                return (Err(code), Vec::new());
            }
            None => {}
        }
        // Validate manifest trước (kể cả app_id trùng instance sống), rồi mới kiểm slot.
        if let Err(code) = validate_manifest(&manifest) {
            self.apps.close_fresh(channel, 0);
            self.op_reject_at(0, "app_register", code);
            return (Err(code), Vec::new());
        }
        if self.apps.live.len() >= self.apps.max_live || self.apps.next_instance == u32::MAX {
            self.apps.close_fresh(channel, 0);
            self.op_reject_at(0, "app_register", AppRejectCode::Busy);
            return (Err(AppRejectCode::Busy), Vec::new());
        }
        if self
            .apps
            .live
            .values()
            .any(|i| i.manifest.app_id == manifest.app_id)
        {
            self.apps.close_fresh(channel, 0);
            self.op_reject_at(0, "app_register", AppRejectCode::BadManifest);
            return (Err(AppRejectCode::BadManifest), Vec::new());
        }
        let instance = self.apps.next_instance + 1;
        // **Quyết định KT-870**: block `NodeId` cấp dư gấp đôi trần node (`max_nodes * 2`):
        // id không bao giờ tái dùng nên nếu block chỉ đúng `max_nodes` thì `QuotaNodes` không
        // bao giờ chạm được và xoá node không thể tạo lại (mâu thuẫn T-869-Q1). `max_nodes` vẫn
        // là trần quota node do gateway áp; `id_count` báo đúng kích thước block thực đã cấp.
        let block = manifest.max_nodes.saturating_mul(2);
        let Some(base) = self.tree.reserve_id_block(block) else {
            self.apps.close_fresh(channel, 0);
            self.op_reject_at(0, "app_register", AppRejectCode::Forbidden);
            return (Err(AppRejectCode::Forbidden), Vec::new());
        };
        let count = block;
        let summary = format!(
            "app_register ch={channel} app={} id={instance} root={base} nodes={} bytes={}",
            manifest.app_id, manifest.max_nodes, manifest.max_bytes
        );
        if !self.app_audit(instance, summary, AuditOutcome::Allowed) {
            self.apps.close_fresh(channel, 0);
            return (Err(AppRejectCode::Forbidden), Vec::new());
        }
        self.apps.next_instance = instance;
        let root = base;
        if !self.tree.add_node_with_id(
            root,
            self.tree.root(),
            Role::Window,
            Some(&manifest.title),
            Value::None,
            &[],
            0,
        ) {
            let _ = self.tree.drain_mutations();
            self.apps.close_fresh(channel, 0);
            return (Err(AppRejectCode::Forbidden), Vec::new());
        }
        let grant = AppRegistered {
            instance,
            root,
            id_base: base,
            id_count: count,
            max_nodes: manifest.max_nodes,
            max_bytes: manifest.max_bytes,
            max_patch_rate: manifest.max_patch_rate,
        };
        let inst = AppInstance {
            instance,
            channel,
            root,
            id_base: base,
            id_count: count,
            max_nodes: manifest.max_nodes,
            max_bytes: manifest.max_bytes,
            max_patch_rate: manifest.max_patch_rate,
            manifest,
            high_water: base,
            last_seen: self.now_tick,
            window_start: self.now_tick,
            rate_count: 0,
            dedupe: VecDeque::new(),
            events: VecDeque::new(),
            pending: BTreeMap::new(),
            next_invoke: 0,
        };
        self.apps.live.insert(instance, inst);
        self.apps
            .channels
            .insert(channel, ChannelState::Live(instance));
        let mut out = Vec::new();
        let muts = self.tree.drain_mutations();
        for m in muts {
            let seq = self.seq + 1;
            match m {
                Mutation::Upsert(n) => {
                    let in_block = n.id >= base && n.id < base + count;
                    if in_block {
                        self.push_tree_upsert(instance, seq, &n);
                    }
                    self.emit_log(vifast_ui_proto::Event::Upsert { seq, node: n }, &mut out);
                }
                Mutation::Remove(id) => {
                    if id >= base && id < base + count {
                        self.push_tree_remove(instance, seq, id);
                    }
                    self.emit_log(vifast_ui_proto::Event::Remove { seq, id }, &mut out);
                }
            }
        }
        (Ok(grant), out)
    }
    pub fn app_patch(
        &mut self,
        channel: u32,
        msg_id: u64,
        ops: Vec<AppOp>,
    ) -> (Result<AppPatched, AppRejectCode>, Vec<Delivery>) {
        let instance_id = match self.apps.channels.get(&channel) {
            Some(ChannelState::Live(id)) => *id,
            Some(ChannelState::Closed(c)) => {
                if let Some(Cached::Patched(r)) = find_cached(&c.dedupe, KIND_PATCH, msg_id) {
                    return (r, Vec::new());
                }
                let code = self.apps.closed_code(c);
                let inst = c.instance;
                self.op_reject_at(inst, "app_patch", code);
                return (Err(code), Vec::new());
            }
            None => {
                self.op_reject_at(0, "app_patch", AppRejectCode::NotRegistered);
                return (Err(AppRejectCode::NotRegistered), Vec::new());
            }
        };
        let Some(mut inst) = self.apps.live.remove(&instance_id) else {
            self.op_reject_at(instance_id, "app_patch", AppRejectCode::NotRegistered);
            return (Err(AppRejectCode::NotRegistered), Vec::new());
        };
        inst.last_seen = self.now_tick;
        if let Some(Cached::Patched(r)) = find_cached(&inst.dedupe, KIND_PATCH, msg_id) {
            let out = Vec::new();
            self.apps.live.insert(instance_id, inst);
            return (r, out);
        }
        // Hình thức packet rồi mới tới rate (T-869-Q3/Q4).
        if ops.is_empty() {
            return self.reject_patch(inst, msg_id, AppRejectCode::BadMessage);
        }
        if ops.len() > APP_MAX_OPS_PER_PATCH {
            return self.reject_patch(inst, msg_id, AppRejectCode::TooLarge);
        }
        if self.now_tick.saturating_sub(inst.window_start) >= APP_PATCH_WINDOW_TICKS {
            inst.window_start = self.now_tick;
            inst.rate_count = 0;
        }
        if inst.rate_count >= inst.max_patch_rate {
            return self.reject_patch(inst, msg_id, AppRejectCode::RateLimited);
        }
        inst.rate_count += 1;
        if inst.events.len() + ops.len() * 2 > APP_EVENT_QUEUE_MAX {
            return self.reject_patch(inst, msg_id, AppRejectCode::Busy);
        }
        let root = inst.root;
        let id_base = inst.id_base;
        let id_end = id_base.saturating_add(inst.id_count);
        let mut draft: BTreeMap<NodeId, DraftNode> = BTreeMap::new();
        for n in self.tree.iter() {
            if n.id >= id_base && n.id < id_end {
                draft.insert(
                    n.id,
                    DraftNode {
                        parent: n.parent,
                        role: n.role,
                        label: n.label.clone(),
                        value: n.value.clone(),
                        actions: n.actions.clone(),
                        state: n.state,
                        version: n.version,
                        children: n.children.clone(),
                    },
                );
            }
        }
        let mut high_water = inst.high_water;
        for op in &ops {
            let code = match op {
                AppOp::Upsert {
                    node,
                    expected_version,
                } => {
                    let id = node.id;
                    if !draft.contains_key(&id) && draft.len() >= inst.max_nodes as usize {
                        Err(AppRejectCode::QuotaNodes)
                    } else if id < id_base || id >= id_end {
                        Err(AppRejectCode::OutOfScope)
                    } else if id == root {
                        let Some(cur) = draft.get(&id) else {
                            return self.reject_patch(inst, msg_id, AppRejectCode::Forbidden);
                        };
                        if *expected_version != Some(cur.version) {
                            Err(AppRejectCode::VersionMismatch {
                                current: cur.version,
                            })
                        } else if node.parent.is_some()
                            || node.role != Role::Window
                            || !node.actions.is_empty()
                            || node.field_kind.is_some()
                        {
                            Err(AppRejectCode::Forbidden)
                        } else if node
                            .label
                            .as_ref()
                            .map(|l| l.len() > APP_LABEL_MAX)
                            .unwrap_or(false)
                            || matches!(&node.value, Value::Text(t) if t.len() > APP_TEXT_MAX)
                        {
                            Err(AppRejectCode::TooLarge)
                        } else {
                            if let Some(cur) = draft.get_mut(&id) {
                                cur.label = node.label.clone();
                                cur.value = node.value.clone();
                                cur.state = node.state;
                                cur.version += 1;
                            }
                            Ok(())
                        }
                    } else {
                        if let Err(code) = validate_upsert_node(&inst.manifest, node) {
                            return self.reject_patch(inst, msg_id, code);
                        }
                        match draft.get(&id).cloned() {
                            Some(cur) => {
                                if *expected_version != Some(cur.version) {
                                    Err(AppRejectCode::VersionMismatch {
                                        current: cur.version,
                                    })
                                } else if node.role != cur.role || node.parent != cur.parent {
                                    Err(AppRejectCode::Forbidden)
                                } else {
                                    if let Some(d) = draft.get_mut(&id) {
                                        d.label = node.label.clone();
                                        d.value = node.value.clone();
                                        d.actions = node.actions.clone();
                                        d.state = node.state;
                                        d.version += 1;
                                    }
                                    Ok(())
                                }
                            }
                            None => {
                                if expected_version.is_some() {
                                    Err(AppRejectCode::VersionMismatch { current: 0 })
                                } else if id <= high_water {
                                    Err(AppRejectCode::Forbidden)
                                } else {
                                    let Some(parent) = node.parent else {
                                        return self.reject_patch(
                                            inst,
                                            msg_id,
                                            AppRejectCode::Forbidden,
                                        );
                                    };
                                    if parent < id_base || parent >= id_end {
                                        Err(AppRejectCode::OutOfScope)
                                    } else if parent == id {
                                        Err(AppRejectCode::Forbidden)
                                    } else if !draft.contains_key(&parent) {
                                        Err(AppRejectCode::UnknownNode)
                                    } else {
                                        if let Some(p) = draft.get_mut(&parent) {
                                            p.children.push(id);
                                            p.version += 1;
                                        }
                                        draft.insert(
                                            id,
                                            DraftNode {
                                                parent: Some(parent),
                                                role: node.role,
                                                label: node.label.clone(),
                                                value: node.value.clone(),
                                                actions: node.actions.clone(),
                                                state: node.state,
                                                version: 1,
                                                children: Vec::new(),
                                            },
                                        );
                                        high_water = id;
                                        Ok(())
                                    }
                                }
                            }
                        }
                    }
                }
                AppOp::Remove {
                    id,
                    expected_version,
                } => {
                    let id = *id;
                    if id < id_base || id >= id_end {
                        Err(AppRejectCode::OutOfScope)
                    } else if id == root {
                        Err(AppRejectCode::Forbidden)
                    } else {
                        match draft.get(&id).cloned() {
                            None => Err(AppRejectCode::UnknownNode),
                            Some(cur) => {
                                if *expected_version != Some(cur.version) {
                                    Err(AppRejectCode::VersionMismatch {
                                        current: cur.version,
                                    })
                                } else if !cur.children.is_empty() {
                                    Err(AppRejectCode::Forbidden)
                                } else {
                                    let Some(parent) = cur.parent else {
                                        return self.reject_patch(
                                            inst,
                                            msg_id,
                                            AppRejectCode::Forbidden,
                                        );
                                    };
                                    draft.remove(&id);
                                    if let Some(p) = draft.get_mut(&parent) {
                                        p.children.retain(|&c| c != id);
                                        p.version += 1;
                                    }
                                    Ok(())
                                }
                            }
                        }
                    }
                }
            };
            if let Err(code) = code {
                return self.reject_patch(inst, msg_id, code);
            }
        }
        // Quota byte sau toàn bộ patch (node count đã kiểm theo từng op).
        let mut total: u64 = 0;
        for d in draft.values() {
            let appn = AppNode {
                id: 0,
                parent: d.parent,
                role: d.role,
                label: d.label.clone(),
                value: d.value.clone(),
                actions: d.actions.clone(),
                state: d.state,
                field_kind: None,
            };
            let Some(bytes) = node_bytes(&appn) else {
                return self.reject_patch(inst, msg_id, AppRejectCode::QuotaBytes);
            };
            let Some(sum) = total.checked_add(u64::from(bytes)) else {
                return self.reject_patch(inst, msg_id, AppRejectCode::QuotaBytes);
            };
            total = sum;
        }
        if total > u64::from(inst.max_bytes) {
            return self.reject_patch(inst, msg_id, AppRejectCode::QuotaBytes);
        }
        let summary = format!("app_patch ops={}", ops.len());
        if !self.app_audit(instance_id, summary, AuditOutcome::Allowed) {
            self.apps.live.insert(instance_id, inst);
            return (Err(AppRejectCode::Forbidden), Vec::new());
        }
        // Áp lên cây thật (đã kiểm toàn bộ).
        for op in &ops {
            match op {
                AppOp::Upsert { node, .. } => {
                    if node.id == root {
                        self.tree.update_node(root, |n| {
                            n.label = node.label.clone();
                            n.value = node.value.clone();
                            n.state = node.state;
                        });
                    } else if self.tree.get(node.id).is_some() {
                        self.tree.update_node(node.id, |n| {
                            n.label = node.label.clone();
                            n.value = node.value.clone();
                            n.actions = node.actions.clone();
                            n.state = node.state;
                        });
                        if let Some(FieldKind::Text) = node.field_kind {
                            self.input
                                .set_field_kind(&self.tree, node.id, FieldKind::Text);
                        }
                    } else if let Some(parent) = node.parent {
                        let _ = self.tree.add_node_with_id(
                            node.id,
                            parent,
                            node.role,
                            node.label.as_deref(),
                            node.value.clone(),
                            &node.actions,
                            node.state,
                        );
                        if let Some(FieldKind::Text) = node.field_kind {
                            self.input
                                .set_field_kind(&self.tree, node.id, FieldKind::Text);
                        }
                    }
                }
                AppOp::Remove { id, .. } => {
                    let _ = self.tree.remove_leaf(*id);
                }
            }
        }
        inst.high_water = high_water;
        self.apps.live.insert(instance_id, inst);
        let mut out = Vec::new();
        let mut touched: Vec<NodeId> = Vec::new();
        let muts = self.tree.drain_mutations();
        for m in muts {
            let seq = self.seq + 1;
            match m {
                Mutation::Upsert(n) => {
                    if n.id >= id_base && n.id < id_end {
                        if !touched.contains(&n.id) {
                            touched.push(n.id);
                        }
                        if n.id != root && n.role == Role::TextField {
                            self.input.set_field_kind(&self.tree, n.id, FieldKind::Text);
                        }
                        self.push_tree_upsert(instance_id, seq, &n);
                    }
                    self.emit_log(vifast_ui_proto::Event::Upsert { seq, node: n }, &mut out);
                }
                Mutation::Remove(id) => {
                    if id >= id_base && id < id_end {
                        self.push_tree_remove(instance_id, seq, id);
                    }
                    self.emit_log(vifast_ui_proto::Event::Remove { seq, id }, &mut out);
                }
            }
        }
        let versions: Vec<(NodeId, u64)> = touched
            .iter()
            .filter_map(|id| self.tree.get(*id).map(|n| (*id, n.version)))
            .collect();
        let patched = AppPatched {
            msg_id,
            seq: self.seq,
            versions,
        };
        if let Some(inst) = self.apps.live.get_mut(&instance_id) {
            push_cached(
                &mut inst.dedupe,
                KIND_PATCH,
                msg_id,
                Cached::Patched(Ok(patched.clone())),
            );
        }
        self.reconcile_input(&mut out);
        (Ok(patched), out)
    }
    pub fn app_action_done(
        &mut self,
        channel: u32,
        action_id: u64,
        ok: bool,
    ) -> (Result<(), AppRejectCode>, Vec<Delivery>) {
        let instance_id = match self.apps.channels.get(&channel) {
            Some(ChannelState::Live(id)) => *id,
            Some(ChannelState::Closed(c)) => {
                let code = self.apps.closed_code(c);
                let inst = c.instance;
                self.op_reject_at(inst, "app_action_done", code);
                return (Err(code), Vec::new());
            }
            None => {
                self.op_reject_at(0, "app_action_done", AppRejectCode::NotRegistered);
                return (Err(AppRejectCode::NotRegistered), Vec::new());
            }
        };
        let now = self.now_tick;
        let pending = self.apps.live.get_mut(&instance_id).and_then(|inst| {
            inst.last_seen = now;
            inst.pending.remove(&action_id)
        });
        let Some(pending) = pending else {
            self.op_reject_at(
                instance_id,
                "app_action_done",
                AppRejectCode::UnknownPending,
            );
            return (Err(AppRejectCode::UnknownPending), Vec::new());
        };
        let mut out = Vec::new();
        if ok && self.tree.get(pending.node).is_none() {
            let _ = self.policy.record_audit(AuditEntry {
                seq: self.seq,
                tick: self.now_tick,
                client: pending.client,
                actor: pending.actor,
                action_id: pending.action_id,
                node: Some(pending.node),
                summary: pending.summary,
                outcome: AuditOutcome::Rejected("unknown_node"),
            });
            if self.clients.contains_key(&pending.client) {
                let rej = vifast_ui_proto::Event::Rejected {
                    action_id: pending.action_id,
                    reason: RejectReason::UnknownNode,
                };
                self.remember_dedupe(
                    pending.client,
                    pending.actor,
                    pending.action_id,
                    rej.clone(),
                );
                out.push(Delivery {
                    client: pending.client,
                    event: rej,
                });
            }
            return (Ok(()), out);
        }
        if ok {
            let outcome = match pending.confirmed_ticket {
                Some(t) => AuditOutcome::Confirmed(t),
                None => AuditOutcome::Allowed,
            };
            if self
                .policy
                .record_audit(AuditEntry {
                    seq: self.seq,
                    tick: self.now_tick,
                    client: pending.client,
                    actor: pending.actor,
                    action_id: pending.action_id,
                    node: Some(pending.node),
                    summary: pending.summary,
                    outcome,
                })
                .is_err()
            {
                if self.clients.contains_key(&pending.client) {
                    let rej = vifast_ui_proto::Event::Rejected {
                        action_id: pending.action_id,
                        reason: RejectReason::Forbidden,
                    };
                    self.remember_dedupe(
                        pending.client,
                        pending.actor,
                        pending.action_id,
                        rej.clone(),
                    );
                    out.push(Delivery {
                        client: pending.client,
                        event: rej,
                    });
                }
                return (Err(AppRejectCode::Forbidden), out);
            }
            let ack = vifast_ui_proto::Event::Ack {
                action_id: pending.action_id,
                seq: self.seq,
            };
            self.remember_dedupe(
                pending.client,
                pending.actor,
                pending.action_id,
                ack.clone(),
            );
            if self.clients.contains_key(&pending.client) {
                out.push(Delivery {
                    client: pending.client,
                    event: ack,
                });
            }
            (Ok(()), out)
        } else {
            let _ = self.policy.record_audit(AuditEntry {
                seq: self.seq,
                tick: self.now_tick,
                client: pending.client,
                actor: pending.actor,
                action_id: pending.action_id,
                node: Some(pending.node),
                summary: pending.summary,
                outcome: AuditOutcome::Rejected("app_rejected"),
            });
            let rej = vifast_ui_proto::Event::Rejected {
                action_id: pending.action_id,
                reason: RejectReason::App(String::from("app_rejected")),
            };
            self.remember_dedupe(
                pending.client,
                pending.actor,
                pending.action_id,
                rej.clone(),
            );
            if self.clients.contains_key(&pending.client) {
                out.push(Delivery {
                    client: pending.client,
                    event: rej,
                });
            }
            (Ok(()), out)
        }
    }
    pub fn app_heartbeat(&mut self, channel: u32, msg_id: u64) -> Result<(), AppRejectCode> {
        let instance_id = match self.apps.channels.get(&channel) {
            Some(ChannelState::Live(id)) => *id,
            Some(ChannelState::Closed(c)) => {
                if matches!(
                    find_cached(&c.dedupe, KIND_HEARTBEAT, msg_id),
                    Some(Cached::Heartbeat)
                ) {
                    return Ok(());
                }
                let code = self.apps.closed_code(c);
                let inst = c.instance;
                self.op_reject_at(inst, "app_heartbeat", code);
                return Err(code);
            }
            None => {
                self.op_reject_at(0, "app_heartbeat", AppRejectCode::NotRegistered);
                return Err(AppRejectCode::NotRegistered);
            }
        };
        let Some(inst) = self.apps.live.get_mut(&instance_id) else {
            return Err(AppRejectCode::NotRegistered);
        };
        inst.last_seen = self.now_tick;
        if matches!(
            find_cached(&inst.dedupe, KIND_HEARTBEAT, msg_id),
            Some(Cached::Heartbeat)
        ) {
            return Ok(());
        }
        push_cached(&mut inst.dedupe, KIND_HEARTBEAT, msg_id, Cached::Heartbeat);
        Ok(())
    }
    pub fn app_close(
        &mut self,
        channel: u32,
        msg_id: u64,
    ) -> (Result<(), AppRejectCode>, Vec<Delivery>) {
        match self.apps.channels.get(&channel) {
            Some(ChannelState::Live(id)) => {
                let id = *id;
                let Some(inst) = self.apps.live.remove(&id) else {
                    return (Err(AppRejectCode::NotRegistered), Vec::new());
                };
                if matches!(
                    find_cached(&inst.dedupe, KIND_CLOSE, msg_id),
                    Some(Cached::Closed)
                ) {
                    self.apps.live.insert(id, inst);
                    return (Ok(()), Vec::new());
                }
                let mut out = Vec::new();
                self.teardown_instance(inst, TeardownKind::Close, Some(msg_id), &mut out);
                (Ok(()), out)
            }
            Some(ChannelState::Closed(c)) => {
                if matches!(
                    find_cached(&c.dedupe, KIND_CLOSE, msg_id),
                    Some(Cached::Closed)
                ) {
                    return (Ok(()), Vec::new());
                }
                let code = self.apps.closed_code(c);
                let inst = c.instance;
                self.op_reject_at(inst, "app_close", code);
                (Err(code), Vec::new())
            }
            None => {
                self.op_reject_at(0, "app_close", AppRejectCode::NotRegistered);
                (Err(AppRejectCode::NotRegistered), Vec::new())
            }
        }
    }
    pub fn app_revoke(
        &mut self,
        channel: u32,
        reason: AppRevokeReason,
    ) -> (Result<(), AppRejectCode>, Vec<Delivery>) {
        match self.apps.channels.get(&channel) {
            Some(ChannelState::Live(id)) => {
                let id = *id;
                let Some(inst) = self.apps.live.remove(&id) else {
                    return (Err(AppRejectCode::NotRegistered), Vec::new());
                };
                let mut out = Vec::new();
                self.teardown_instance(inst, TeardownKind::Revoke(reason), None, &mut out);
                (Ok(()), out)
            }
            Some(ChannelState::Closed(c)) => {
                let code = self.apps.closed_code(c);
                let inst = c.instance;
                self.op_reject_at(inst, "app_revoke", code);
                (Err(code), Vec::new())
            }
            None => {
                self.op_reject_at(0, "app_revoke", AppRejectCode::NotRegistered);
                (Err(AppRejectCode::NotRegistered), Vec::new())
            }
        }
    }
    pub fn app_surrounding(
        &mut self,
        channel: u32,
        session: u64,
        node: NodeId,
        cursor: u32,
        text: String,
    ) -> Result<(), AppRejectCode> {
        let instance_id = match self.apps.channels.get(&channel) {
            Some(ChannelState::Live(id)) => *id,
            Some(ChannelState::Closed(c)) => {
                let code = self.apps.closed_code(c);
                let inst = c.instance;
                self.op_reject_at(inst, "app_surrounding", code);
                return Err(code);
            }
            None => {
                self.op_reject_at(0, "app_surrounding", AppRejectCode::NotRegistered);
                return Err(AppRejectCode::NotRegistered);
            }
        };
        let Some(inst) = self.apps.live.get(&instance_id) else {
            return Err(AppRejectCode::NotRegistered);
        };
        if text.len() > APP_SURROUNDING_MAX {
            self.op_reject_at(instance_id, "app_surrounding", AppRejectCode::TooLarge);
            return Err(AppRejectCode::TooLarge);
        }
        if !self.apps.owns(inst, node) || self.tree.get(node).is_none() {
            self.op_reject_at(instance_id, "app_surrounding", AppRejectCode::NotFocused);
            return Err(AppRejectCode::NotFocused);
        }
        let Ok(session_u32) = u32::try_from(session) else {
            self.op_reject_at(instance_id, "app_surrounding", AppRejectCode::NotFocused);
            return Err(AppRejectCode::NotFocused);
        };
        let session_id = InputSessionId(session_u32);
        let owner = self.clients.keys().copied().find(|c| {
            self.input
                .focus(*c)
                .map(|f| f.node == node && f.session.0 == session_u32)
                .unwrap_or(false)
        });
        let Some(client) = owner else {
            self.op_reject_at(instance_id, "app_surrounding", AppRejectCode::NotFocused);
            return Err(AppRejectCode::NotFocused);
        };
        let s = Surrounding {
            node,
            session: session_id,
            cursor,
            text,
        };
        match self.input.set_surrounding(client, &s) {
            Ok(()) => Ok(()),
            Err(rej) => {
                let code = match rej {
                    InputReject::NotFocused | InputReject::StaleSession => {
                        AppRejectCode::NotFocused
                    }
                    InputReject::Unsupported => AppRejectCode::Unsupported,
                    InputReject::BadSurrounding("surrounding_too_long") => AppRejectCode::TooLarge,
                    InputReject::BadSurrounding(_) | InputReject::QueueFull => {
                        AppRejectCode::BadMessage
                    }
                };
                self.op_reject_at(instance_id, "app_surrounding", code);
                Err(code)
            }
        }
    }
    // ------------------------------------------------------------ hooks nội bộ (gateway/input)
    /// **`KT-870`** — `execute_backend` gọi trước backend: `Invoke` trên node app được chuyển
    /// thành `AppEvent::Invoke` + pending (không Ack/Rejected ngay); `true` = đã xử lý.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn intercept_app_invoke(
        &mut self,
        client: ClientId,
        actor: Actor,
        action_id: ActionId,
        node: NodeId,
        name: &str,
        arg: &Value,
        summary: &str,
        confirmed_ticket: Option<u64>,
        out: &mut Vec<Delivery>,
    ) -> bool {
        let Some(inst_id) = self
            .apps
            .live
            .values()
            .find(|i| self.apps.owns(i, node) && self.tree.get(node).is_some())
            .map(|i| i.instance)
        else {
            return false;
        };
        let Some(inst) = self.apps.live.get_mut(&inst_id) else {
            return false;
        };
        if inst.pending.len() >= APP_MAX_PENDING_ACTIONS || inst.events.len() >= APP_EVENT_QUEUE_MAX
        {
            self.op_reject_at(inst_id, "app_invoke", AppRejectCode::Busy);
            self.reject(
                client,
                actor,
                action_id,
                Some(node),
                summary,
                RejectReason::App(String::from("busy")),
                "app_busy",
                out,
            );
            return true;
        }
        inst.next_invoke += 1;
        let invoke_id = inst.next_invoke;
        inst.events.push_back(AppEvent::Invoke {
            action_id: invoke_id,
            node,
            name: String::from(name),
            arg: arg.clone(),
        });
        inst.pending.insert(
            invoke_id,
            PendingInvoke {
                client,
                actor,
                action_id,
                node,
                summary: String::from(summary),
                confirmed_ticket,
                created_tick: self.now_tick,
            },
        );
        true
    }
    /// Định tuyến `InputEvent` phát sinh cho client tới app sở hữu node (`Focus/Blur/Commit/
    /// Replace`; không bao giờ Preedit). Trả `true` nếu đã gửi/không có chủ.
    pub(crate) fn route_input_events_to_apps(&mut self, events: &[vifast_ui_proto::InputEvent]) {
        for ev in events {
            match ev {
                vifast_ui_proto::InputEvent::Focus {
                    session,
                    node,
                    field_kind,
                } => {
                    if let Some(id) = self.app_owner(*node) {
                        self.push_app_event(
                            id,
                            AppEvent::Focus {
                                session: u64::from(session.0),
                                node: *node,
                                field_kind: *field_kind,
                            },
                        );
                    }
                }
                vifast_ui_proto::InputEvent::Blur { session, node } => {
                    if let Some(id) = self.app_owner(*node) {
                        self.push_app_event(
                            id,
                            AppEvent::Blur {
                                session: u64::from(session.0),
                            },
                        );
                    }
                }
                vifast_ui_proto::InputEvent::Commit {
                    session,
                    node,
                    text,
                } => {
                    if let Some(id) = self.app_owner(*node) {
                        self.push_app_event(
                            id,
                            AppEvent::Commit {
                                session: u64::from(session.0),
                                node: *node,
                                text: text.clone(),
                            },
                        );
                    }
                }
                vifast_ui_proto::InputEvent::Replace {
                    session,
                    node,
                    start,
                    end,
                    text,
                } => {
                    if let Some(id) = self.app_owner(*node) {
                        self.push_app_event(
                            id,
                            AppEvent::Replace {
                                session: u64::from(session.0),
                                node: *node,
                                start: *start,
                                end: *end,
                                text: text.clone(),
                            },
                        );
                    }
                }
                _ => {}
            }
        }
    }
    /// **`KT-870`** — timeout app/pending gọi từ `Gateway::tick` (sau lease/confirm).
    pub(crate) fn expire_apps(&mut self, out: &mut Vec<Delivery>) {
        if self.apps.live.is_empty() {
            return;
        }
        let now = self.now_tick;
        let ids: Vec<u32> = self.apps.live.keys().copied().collect();
        for id in ids {
            let dead = self
                .apps
                .live
                .get(&id)
                .map(|i| now.saturating_sub(i.last_seen) >= APP_HEARTBEAT_DEADLINE)
                .unwrap_or(false);
            if dead {
                if let Some(inst) = self.apps.live.remove(&id) {
                    self.teardown_instance(inst, TeardownKind::Timeout, None, out);
                }
                continue;
            }
            let stale: Vec<u64> = match self.apps.live.get(&id) {
                Some(inst) => inst
                    .pending
                    .iter()
                    .filter(|(_, p)| now.saturating_sub(p.created_tick) >= APP_HEARTBEAT_DEADLINE)
                    .map(|(k, _)| *k)
                    .collect(),
                None => continue,
            };
            if stale.is_empty() {
                continue;
            }
            let mut rejected = Vec::new();
            if let Some(inst) = self.apps.live.get_mut(&id) {
                for k in stale {
                    if let Some(p) = inst.pending.remove(&k) {
                        rejected.push(p);
                    }
                }
            }
            for p in rejected {
                let _ = self.policy.record_audit(AuditEntry {
                    seq: self.seq,
                    tick: now,
                    client: p.client,
                    actor: p.actor,
                    action_id: p.action_id,
                    node: Some(p.node),
                    summary: p.summary,
                    outcome: AuditOutcome::Rejected("app_action_timeout"),
                });
                if self.clients.contains_key(&p.client) {
                    let rej = vifast_ui_proto::Event::Rejected {
                        action_id: p.action_id,
                        reason: RejectReason::App(String::from("app_timeout")),
                    };
                    self.remember_dedupe(p.client, p.actor, p.action_id, rej.clone());
                    out.push(Delivery {
                        client: p.client,
                        event: rej,
                    });
                }
            }
        }
    }
    // ------------------------------------------------------------ nội bộ
    fn app_audit(&mut self, instance: u32, summary: String, outcome: AuditOutcome) -> bool {
        self.policy
            .record_audit(AuditEntry {
                seq: self.seq,
                tick: self.now_tick,
                client: 0,
                actor: Actor::App(instance),
                action_id: 0,
                node: None,
                summary,
                outcome,
            })
            .is_ok()
    }
    fn op_reject_at(&mut self, instance: u32, op: &str, code: AppRejectCode) {
        let summary = format!("{op} reject={}", code.name());
        let _ = self.app_audit(instance, summary, AuditOutcome::Rejected(code.slug()));
    }

    fn app_owner(&self, node: NodeId) -> Option<u32> {
        self.apps
            .live
            .values()
            .find(|i| self.apps.owns(i, node))
            .map(|i| i.instance)
    }

    fn push_app_event(&mut self, instance: u32, ev: AppEvent) {
        if let Some(inst) = self.apps.live.get_mut(&instance) {
            if inst.events.len() >= APP_EVENT_QUEUE_MAX {
                inst.events.pop_front();
            }
            inst.events.push_back(ev);
        }
    }

    fn push_tree_upsert(&mut self, instance: u32, seq: Seq, n: &vifast_ui_proto::Node) {
        let Some((root, count, base)) = self
            .apps
            .live
            .get(&instance)
            .map(|i| (i.root, i.id_count, i.id_base))
        else {
            return;
        };
        if n.id < base || n.id >= base.saturating_add(count) {
            return;
        }
        let field_kind = if n.role == Role::TextField {
            Some(self.input.field_kind_for(&self.tree, n.id))
        } else {
            None
        };
        let node = AppNode {
            id: n.id,
            parent: if n.id == root { None } else { n.parent },
            role: n.role,
            label: n.label.clone(),
            value: n.value.clone(),
            actions: n.actions.clone(),
            state: n.state,
            field_kind,
        };
        self.push_app_event(instance, AppEvent::TreeUpsert { seq, node });
    }

    fn push_tree_remove(&mut self, instance: u32, seq: Seq, id: NodeId) {
        self.push_app_event(instance, AppEvent::TreeRemove { seq, id });
    }

    fn reject_patch(
        &mut self,
        mut inst: AppInstance,
        msg_id: u64,
        code: AppRejectCode,
    ) -> (Result<AppPatched, AppRejectCode>, Vec<Delivery>) {
        let failure = Err(code);
        let inst_id = inst.instance;
        self.op_reject_at(inst_id, "app_patch", code);
        push_cached(
            &mut inst.dedupe,
            KIND_PATCH,
            msg_id,
            Cached::Patched(failure.clone()),
        );
        self.apps.live.insert(inst_id, inst);
        (failure, Vec::new())
    }

    fn teardown_instance(
        &mut self,
        mut inst: AppInstance,
        kind: TeardownKind,
        close_msg: Option<u64>,
        out: &mut Vec<Delivery>,
    ) {
        let inst_id = inst.instance;
        let channel = inst.channel;
        let base = inst.id_base;
        let end = base.saturating_add(inst.id_count);
        let root = inst.root;
        // 1. Huỷ phiếu Confirm của node app (audit confirm_cancelled, báo requester).
        let mut tickets: Vec<u64> = self
            .pending_confirm
            .iter()
            .filter(|(_, p)| {
                p.envelope
                    .action
                    .node()
                    .map(|n| n >= base && n < end)
                    .unwrap_or(false)
            })
            .map(|(t, _)| *t)
            .collect();
        tickets.sort_unstable();
        for t in tickets {
            if let Some(p) = self.pending_confirm.remove(&t) {
                let _ = self.policy.record_audit(AuditEntry {
                    seq: self.seq,
                    tick: self.now_tick,
                    client: p.requester,
                    actor: p.actor,
                    action_id: p.envelope.action_id,
                    node: p.envelope.action.node(),
                    summary: p.summary,
                    outcome: AuditOutcome::Rejected("confirm_cancelled"),
                });
                if self.clients.contains_key(&p.requester) {
                    out.push(Delivery {
                        client: p.requester,
                        event: vifast_ui_proto::Event::Rejected {
                            action_id: p.envelope.action_id,
                            reason: RejectReason::Denied,
                        },
                    });
                }
            }
        }
        // 2. Huỷ pending Invoke (audit app_removed, báo client gốc).
        let pending = core::mem::take(&mut inst.pending);
        for (_, p) in pending {
            let _ = self.policy.record_audit(AuditEntry {
                seq: self.seq,
                tick: self.now_tick,
                client: p.client,
                actor: p.actor,
                action_id: p.action_id,
                node: Some(p.node),
                summary: p.summary,
                outcome: AuditOutcome::Rejected("app_removed"),
            });
            if self.clients.contains_key(&p.client) {
                let rej = vifast_ui_proto::Event::Rejected {
                    action_id: p.action_id,
                    reason: RejectReason::App(String::from("app_removed")),
                };
                self.remember_dedupe(p.client, p.actor, p.action_id, rej.clone());
                out.push(Delivery {
                    client: p.client,
                    event: rej,
                });
            }
        }
        // 3. Gỡ toàn bộ subtree (Remove postorder + Upsert root hệ thống) cho client.
        let before = self.tree.len();
        let _ = self.tree.remove_subtree(root);
        let removed = before.saturating_sub(self.tree.len());
        let muts = self.tree.drain_mutations();
        for m in muts {
            let seq = self.seq + 1;
            match m {
                Mutation::Upsert(n) => {
                    self.emit_log(vifast_ui_proto::Event::Upsert { seq, node: n }, out)
                }
                Mutation::Remove(id) => {
                    self.emit_log(vifast_ui_proto::Event::Remove { seq, id }, out)
                }
            }
        }
        // 4. Tombstone kênh (giữ sự kiện Revoked cho app nếu revoke chủ động).
        let revoke_reason = match &kind {
            TeardownKind::Revoke(r) => Some(*r),
            _ => None,
        };
        let mut events = if revoke_reason.is_some() {
            core::mem::take(&mut inst.events)
        } else {
            VecDeque::new()
        };
        if let Some(reason) = revoke_reason {
            events.push_back(AppEvent::Revoked { reason });
        }
        let mut dedupe = core::mem::take(&mut inst.dedupe);
        if let Some(msg) = close_msg {
            push_cached(&mut dedupe, KIND_CLOSE, msg, Cached::Closed);
        }
        self.apps.channels.insert(
            channel,
            ChannelState::Closed(ClosedChannel {
                instance: inst_id,
                reason: revoke_reason,
                dedupe,
                events,
            }),
        );
        self.apps.closed_order.push_back(channel);
        while self.apps.closed_order.len() > APP_CLOSED_CHANNELS_MAX {
            if let Some(old) = self.apps.closed_order.pop_front() {
                if matches!(self.apps.channels.get(&old), Some(ChannelState::Closed(_))) {
                    self.apps.channels.remove(&old);
                }
            }
        }
        // 5. Dọn focus/preedit/surrounding của client trên node đã mất.
        self.reconcile_input(out);
        // 6. Audit vòng đời (sau dọn dẹp; lỗi sink ⇒ policy read-only, không panic).
        let summary = match kind {
            TeardownKind::Close => format!("app_close nodes={removed}"),
            TeardownKind::Revoke(r) => {
                format!("app_revoke reason={} nodes={removed}", r.name())
            }
            TeardownKind::Timeout => format!("app_timeout nodes={removed}"),
        };
        let _ = self.app_audit(inst_id, summary, AuditOutcome::Allowed);
    }
}

impl AppRegistry {
    fn owns(&self, inst: &AppInstance, node: NodeId) -> bool {
        let _ = self;
        node >= inst.id_base && node < inst.id_base.saturating_add(inst.id_count)
    }

    fn closed_code(&self, c: &ClosedChannel) -> AppRejectCode {
        if c.reason.is_some() {
            AppRejectCode::Revoked
        } else {
            AppRejectCode::NotRegistered
        }
    }

    fn close_fresh(&mut self, channel: u32, instance: u32) {
        self.channels.insert(
            channel,
            ChannelState::Closed(ClosedChannel {
                instance,
                reason: None,
                dedupe: VecDeque::new(),
                events: VecDeque::new(),
            }),
        );
        self.closed_order.push_back(channel);
        while self.closed_order.len() > APP_CLOSED_CHANNELS_MAX {
            if let Some(old) = self.closed_order.pop_front() {
                if matches!(self.channels.get(&old), Some(ChannelState::Closed(_))) {
                    self.channels.remove(&old);
                }
            }
        }
    }
}

fn validate_upsert_node(manifest: &AppManifest, node: &AppNode) -> Result<(), AppRejectCode> {
    if !manifest.roles.contains(&node.role) || !is_app_role(node.role) {
        return Err(AppRejectCode::Forbidden);
    }
    if node
        .label
        .as_ref()
        .map(|l| l.len() > APP_LABEL_MAX)
        .unwrap_or(false)
    {
        return Err(AppRejectCode::TooLarge);
    }
    if matches!(&node.value, Value::Text(t) if t.len() > APP_TEXT_MAX) {
        return Err(AppRejectCode::TooLarge);
    }
    if node.actions.len() > APP_MAX_ACTIONS_PER_NODE {
        return Err(AppRejectCode::TooLarge);
    }
    for (i, a) in node.actions.iter().enumerate() {
        if a.is_empty() || a.len() > APP_ACTION_NAME_MAX {
            return Err(AppRejectCode::TooLarge);
        }
        if node.actions[..i].contains(a) {
            return Err(AppRejectCode::BadMessage);
        }
        if !manifest
            .actions
            .iter()
            .any(|(r, n)| *r == node.role && n == a)
        {
            return Err(AppRejectCode::Forbidden);
        }
    }
    if node.role == Role::TextField {
        match node.field_kind {
            Some(FieldKind::Text) => {}
            Some(_) => return Err(AppRejectCode::Forbidden),
            None => return Err(AppRejectCode::BadMessage),
        }
    } else if node.field_kind.is_some() {
        return Err(AppRejectCode::BadMessage);
    }
    Ok(())
}
