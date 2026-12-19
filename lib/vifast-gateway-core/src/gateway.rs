// SPDX-License-Identifier: MIT OR Apache-2.0
//! Động cơ `Gateway<B: AppBackend>`: quản lý phiên, hàng đợi sự kiện có `seq`, snapshot/delta,
//! writer lease có timeout, khử trùng `action_id`, lạc quan `expected_version`, luồng xác nhận
//! hai pha (`NeedsConfirmation` → `Local` `Confirm`) và `ClientMirror` cho kiểm chứng/client.

use alloc::boxed::Box;
use alloc::collections::{BTreeMap, VecDeque};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use vifast_ui_proto::{
    Action, ActionId, Actor, ClientId, Envelope, Event, FieldKind, ImeMode, Node, NodeId,
    RejectReason, Role, Seq, SessionOp,
};

use crate::ime::ImeEngine;
use crate::input::{InputCounters, InputFocus, InputHub};
use crate::policy::{AuditEntry, AuditOutcome, AuditSink, Decision, Policy};
use crate::store::{Mutation, TreeStore};

/// Số sự kiện gần nhất giữ trong vòng đệm để phục vụ reconnect bằng delta `[TK]`.
pub const MAX_EVENT_LOG: usize = 256;

/// **KT-831** — mục EventLog: sự kiện đầy đủ, hoặc con trỏ tới nút cho `Upsert` (replay dựng
/// lại `Upsert` từ cây hiện tại — tránh clone Node trên bump heap 64 KiB).
enum LogEntry {
    Event(Event),
    Node(NodeId),
}

/// **KT-831** — kết quả fast-path cập nhật text backend cho **một** client đích.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackendTextOutcome {
    /// Đã cập nhật cây + `seq` + EventLog; caller mã hoá `Upsert` từ cây cho đúng client đích.
    Changed(Seq),
    /// Text giống hệt ⇒ no-op.
    Unchanged,
    /// Không đúng điều kiện một client đích (có client khác đang attach) ⇒ caller dùng đường
    /// chung `apply_backend_text_ex` để không bỏ sót ai.
    NotSingleTarget,
}
/// Số `action_id` gần nhất lưu theo **(actor, client)** để khử trùng lặp `[TK]`.
///
/// Khoá **phải** gồm `ClientId`: `action_id` là bộ đếm **cục bộ của từng kết nối**, nên hai tiến trình
/// `local` khác nhau đều bắt đầu từ 1..n. Nếu chỉ khoá theo actor, lệnh thứ ba của client thứ hai bị
/// coi là "gửi lại" của client thứ nhất ⇒ **Ack mà không chạy** (lỗi thật: `--cmd 'echo live-a'` sau
/// `--cmd 'rm …'` không hề tới guest).
pub const MAX_DEDUPE_PER_ACTOR: usize = 128;

/// Hợp đồng giữa Gateway và dịch vụ ứng dụng phía sau (giả trên host hoặc IPC `.vidl` trên OS).
pub trait AppBackend {
    fn init(&mut self, tree: &mut TreeStore);
    fn handle(
        &mut self,
        action: &Action,
        actor: Actor,
        tree: &mut TreeStore,
    ) -> Result<String, String>;
}

/// Sự kiện cần chuyển tới một `ClientId` cụ thể.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Delivery {
    pub client: ClientId,
    pub event: Event,
}

struct ClientState {
    actor: Actor,
    attached: bool,
    last_heartbeat: u64,
}

struct PendingConfirm {
    requester: ClientId,
    actor: Actor,
    envelope: Envelope,
    summary: String,
}

/// Lõi Session & UI Gateway. Hoàn toàn tất định theo `now_tick` truyền vào (không đọc đồng hồ hệ thống).
pub struct Gateway<B: AppBackend> {
    backend: B,
    pub(crate) tree: TreeStore,
    pub(crate) policy: Policy,
    pub(crate) seq: Seq,
    log: VecDeque<(Seq, LogEntry)>,
    next_client: ClientId,
    clients: BTreeMap<ClientId, ClientState>,
    pub(crate) lease: Option<(ClientId, Actor)>,
    lease_ttl: u64,
    max_event_log: usize,
    /// Guest U-mode: `Local` đọc thẳng cây nên không cần nhận bản sao sự kiện (trừ `ConfirmRequest`).
    suppress_local_events: bool,
    pub(crate) now_tick: u64,
    dedupe: BTreeMap<(Actor, ClientId), VecDeque<(ActionId, Event)>>,
    next_ticket: u64,
    pending_confirm: BTreeMap<u64, PendingConfirm>,
    /// **`KT-841b`** — cache **một ô** cho `Action::Resize` vừa xử lý (idempotent khi client gửi
    /// lại cùng `action_id`, không đưa resize vào vòng `dedupe` và không audit đường thành công
    /// để đường nóng guest 0 cấp phát trên bump heap 64 KiB). Inline (không `Box`): cấp phát
    /// mới mỗi lần resize sẽ rò bump heap; `Ack`/`Rejected` không mang heap nên `clone` rẻ.
    last_resize: Option<(ClientId, ActionId, Event)>,
    /// **`KT-879`** — state input/IME: focus + `InputSessionId` + field kind + preedit (không vào
    /// cây/`seq`/audit) + hàng đợi raw key có biên + engine port (`NoEngine` mặc định).
    pub(crate) input: InputHub,
}

impl<B: AppBackend> Gateway<B> {
    pub fn new(mut backend: B, root_label: &str, lease_ttl: u64, policy: Policy) -> Self {
        let mut tree = TreeStore::new(root_label);
        backend.init(&mut tree);
        let _ = tree.drain_mutations();
        Self {
            backend,
            tree,
            policy,
            seq: 1,
            log: VecDeque::new(),
            next_client: 1,
            clients: BTreeMap::new(),
            lease: None,
            lease_ttl: lease_ttl.max(1),
            max_event_log: MAX_EVENT_LOG,
            suppress_local_events: false,
            now_tick: 0,
            dedupe: BTreeMap::new(),
            next_ticket: 1,
            pending_confirm: BTreeMap::new(),
            last_resize: None,
            input: InputHub::default(),
        }
    }

    pub fn tree(&self) -> &TreeStore {
        &self.tree
    }

    /// Số khoá khử trùng lặp đang giữ (chẩn đoán/rò rỉ kết nối).
    /// **DM-11 lát host (`KT-753`)**: gắn đích ghi audit đồng bộ vào `Policy` (xem
    /// `Policy::set_audit_sink`). Gọi một lần lúc khởi tạo hub; không gắn = hành vi cũ (chỉ RAM).
    pub fn set_audit_sink(&mut self, sink: AuditSink) {
        self.policy.set_audit_sink(sink);
    }

    pub fn dedupe_len(&self) -> usize {
        self.dedupe.len()
    }

    pub fn policy(&self) -> &Policy {
        &self.policy
    }

    pub fn policy_mut(&mut self) -> &mut Policy {
        &mut self.policy
    }

    // ------------------------------------------------------------ KT-879 input/IME

    /// Cắm engine IME (port `ImeEngine`); mặc định `NoEngine` ⇒ raw key đi nhánh pass-through.
    pub fn set_ime_engine(&mut self, engine: Box<dyn ImeEngine>) {
        self.input.set_engine(engine);
    }

    /// Ghi metadata `FieldKind` cho node (authority gateway; client không ghi đè được).
    pub fn set_field_kind(&mut self, node: NodeId, kind: FieldKind) -> bool {
        self.input.set_field_kind(&self.tree, node, kind)
    }

    /// `FieldKind` hiệu lực của node (metadata ghi đè hoặc mặc định theo `Role`).
    pub fn field_kind(&self, node: NodeId) -> FieldKind {
        self.input.field_kind_for(&self.tree, node)
    }

    /// Bộ đếm input/IME (chỉ số liệu, không nội dung).
    pub fn input_counters(&self) -> InputCounters {
        self.input.counters()
    }

    pub fn input_focus(&self, client: ClientId) -> Option<InputFocus> {
        self.input.focus(client)
    }

    pub fn ime_mode(&self, client: ClientId) -> ImeMode {
        self.input.mode(client)
    }

    pub fn ime_preedit(&self, client: ClientId) -> Option<String> {
        self.input.preedit(client)
    }

    pub fn seq(&self) -> Seq {
        self.seq
    }

    /// **KT-831** — đặt trần vòng đệm sự kiện cho ảnh U-mode heap nhỏ (`bump` 64 KiB).
    /// Mặc định vẫn là [`MAX_EVENT_LOG`] (`256`); chỉ rút ngắn cửa sổ reconnect của tiến trình gọi.
    pub fn set_event_log_cap(&mut self, cap: usize) {
        self.max_event_log = cap.max(1);
        if self.log.is_empty() {
            // Cấp đúng sức chứa ngay từ đầu (tránh các lần tăng 4→8→16 trên bump heap không thu hồi).
            self.log = VecDeque::with_capacity(self.max_event_log);
        } else {
            while self.log.len() > self.max_event_log {
                self.log.pop_front();
            }
        }
    }

    /// **KT-831** — bật chế độ `Local` chỉ đọc cây (guest native): không tạo/clone `Event` cho
    /// client `Local` trong `emit_log` (vẫn gửi `ConfirmRequest` để native mở hộp xác nhận).
    pub fn set_suppress_local_events(&mut self, on: bool) {
        self.suppress_local_events = on;
    }

    pub fn lease_holder(&self) -> Option<(ClientId, Actor)> {
        self.lease
    }

    pub fn backend(&self) -> &B {
        &self.backend
    }

    /// Đăng ký một kết nối mới với `actor` do tầng vận chuyển/xác thực gán (client không tự chọn).
    pub fn connect(&mut self, actor: Actor) -> (ClientId, Delivery) {
        let id = self.next_client;
        self.next_client += 1;
        self.clients.insert(
            id,
            ClientState {
                actor,
                attached: false,
                last_heartbeat: self.now_tick,
            },
        );
        (
            id,
            Delivery {
                client: id,
                event: Event::Hello { client: id, actor },
            },
        )
    }

    /// Ngắt kết nối: nếu đang giữ lease ⇒ thu hồi lease và phát tới các client còn gắn.
    pub fn disconnect(&mut self, client: ClientId) -> Vec<Delivery> {
        self.clients.remove(&client);
        self.input.disconnect(client);
        // Bỏ cache khử trùng lặp của **kết nối này**: hub chạy dài, mỗi lần CLI/agent kết nối rồi rời đi
        // sẽ để lại một khoá `(actor, client)`; không dọn thì bộ nhớ phình mãi dù mỗi khoá có giới hạn.
        self.dedupe.retain(|(_, c), _| *c != client);
        let mut out = Vec::new();
        if self.lease.map(|(c, _)| c) == Some(client) {
            self.lease = None;
            self.emit_log(
                Event::Lease {
                    seq: self.seq + 1,
                    holder: None,
                },
                &mut out,
            );
        }
        out
    }

    /// Đẩy thời gian logic: thu hồi writer lease nếu người giữ không gửi heartbeat quá `lease_ttl`.
    pub fn tick(&mut self, now_tick: u64) -> Vec<Delivery> {
        self.now_tick = now_tick;
        let mut out = Vec::new();
        if let Some((holder, _)) = self.lease {
            let expired = self
                .clients
                .get(&holder)
                .map(|c| now_tick.saturating_sub(c.last_heartbeat) >= self.lease_ttl)
                .unwrap_or(true);
            if expired {
                self.lease = None;
                self.emit_log(
                    Event::Lease {
                        seq: self.seq + 1,
                        holder: None,
                    },
                    &mut out,
                );
            }
        }
        self.reconcile_input(&mut out);
        out
    }

    /// Nạp sự kiện **do tầng ngoài** sinh ra (G1: khung `Snapshot` guest gửi qua bridge).
    ///
    /// `seq` của gateway là nguồn sự thật nên sự kiện được **đánh lại** `seq` hiện tại trước khi
    /// phát; `Snapshot` thay cây rồi phát cho client đã attach (đúng ngữ nghĩa nhánh `Attach`).
    /// Biến thể khác chưa hỗ trợ ⇒ `Err` để tầng gọi đếm là khung hỏng, không đoán ngữ nghĩa.
    pub fn ingest(&mut self, ev: &Event) -> Result<Vec<Delivery>, &'static str> {
        let mut out = Vec::new();
        match ev {
            Event::Snapshot { root, nodes, .. } => {
                self.tree.replace_from_snapshot(*root, nodes.clone())?;
                let snap = Event::Snapshot {
                    seq: self.seq,
                    root: self.tree.root(),
                    nodes: self.tree.snapshot(),
                };
                for (&cid, st) in &self.clients {
                    if st.attached {
                        out.push(Delivery {
                            client: cid,
                            event: snap.clone(),
                        });
                    }
                }
                self.reconcile_input(&mut out);
                Ok(out)
            }
            Event::Upsert { .. } | Event::Remove { .. } | Event::Lease { .. } => {
                Err("ingest: biến thể có seq chưa hỗ trợ (chỉ Snapshot ở G1)")
            }
            _ => Err("ingest: biến thể không áp được (chỉ Snapshot ở G1)"),
        }
    }

    /// Cho **tầng host** sửa cây (vd. nối text console vào nút `Terminal`) rồi phát `Upsert`/`Remove`
    /// cho client đã attach. `seq` vẫn do gateway cấp nên client không thấy hở.
    pub fn with_tree(&mut self, f: impl FnOnce(&mut TreeStore)) -> Vec<Delivery> {
        f(&mut self.tree);
        let mut out = self.drain_tree_mutations();
        self.reconcile_input(&mut out);
        out
    }

    /// **`KT-843`** (`DM-06`) — như [`with_tree`](Self::with_tree) nhưng cho **backend** sửa cây
    /// (refresh danh sách Files khi generation đổi) trong cùng một lượt drain `Mutation`:
    /// Web/Remote nhận `Upsert`/`Remove`, Local (suppress) đọc thẳng cây như cũ.
    pub fn with_backend_and_tree(
        &mut self,
        f: impl FnOnce(&mut B, &mut TreeStore),
    ) -> Vec<Delivery> {
        f(&mut self.backend, &mut self.tree);
        let mut out = self.drain_tree_mutations();
        self.reconcile_input(&mut out);
        out
    }

    /// Drain `Mutation` mà tầng ngoài/backend vừa đẩy vào `TreeStore` → `Delivery` có `seq`.
    fn drain_tree_mutations(&mut self) -> Vec<Delivery> {
        let muts = self.tree.drain_mutations();
        let mut out = Vec::new();
        for m in muts {
            let ev = match m {
                Mutation::Upsert(node) => Event::Upsert {
                    seq: self.seq + 1,
                    node,
                },
                Mutation::Remove(id) => Event::Remove {
                    seq: self.seq + 1,
                    id,
                },
            };
            self.emit_log(ev, &mut out);
        }
        out
    }

    /// **KT-831** — cập nhật `Value::Text` của một nút do backend sinh ra (ví dụ terminal mirror).
    ///
    /// Không cần write lease (stdout của shell là sự kiện hệ thống) và không ghi audit mỗi dòng;
    /// nhưng vẫn tăng `version` + `seq`, ghi vào EventLog và phát `Event::Upsert` (incremental)
    /// cho mọi client đã `Attach`. Text giống hệt ⇒ no-op (0 cấp phát, 0 `seq`).
    pub fn apply_backend_text(&mut self, node: NodeId, text: &str) -> Vec<Delivery> {
        self.apply_backend_text_ex(node, text, None)
    }

    /// Như [`apply_backend_text`], nhưng có thể **bỏ qua một client** (guest dùng để không gửi
    /// bản sao terminal về chính Local — native đọc thẳng cây, tiết kiệm heap 64 KiB).
    pub fn apply_backend_text_ex(
        &mut self,
        node: NodeId,
        text: &str,
        skip_client: Option<ClientId>,
    ) -> Vec<Delivery> {
        let Some(updated) = self.tree.set_text_node(node, text) else {
            return Vec::new();
        };
        let mut targets = Vec::new();
        for (&cid, st) in &self.clients {
            if st.attached && Some(cid) != skip_client {
                targets.push(cid);
            }
        }
        self.seq += 1;
        if self.log.len() >= self.max_event_log {
            self.log.pop_front();
        }
        self.log.push_back((self.seq, LogEntry::Node(node)));
        while self.log.len() > self.max_event_log {
            self.log.pop_front();
        }
        let ev = Event::Upsert {
            seq: self.seq,
            node: updated,
        };
        let count = targets.len();
        if count == 0 {
            return Vec::new();
        }
        let mut out = Vec::with_capacity(count);
        let mut ev = Some(ev);
        for (i, cid) in targets.into_iter().enumerate() {
            let event = if i + 1 == count {
                ev.take().expect("event")
            } else {
                ev.as_ref().expect("event").clone()
            };
            out.push(Delivery { client: cid, event });
        }
        out
    }

    /// **KT-831** — fast path cho guest U-mode: cập nhật text backend khi **đúng một** client
    /// (khác `skip_client`) đang attach và đó là `target`. Không tạo `Delivery`/clone `Node`;
    /// caller mã hoá `Upsert` thẳng từ cây. Có client khác ⇒ `NotSingleTarget` để dùng đường chung.
    pub fn apply_backend_text_single_target(
        &mut self,
        node: NodeId,
        text: &str,
        skip_client: Option<ClientId>,
        target: ClientId,
    ) -> BackendTextOutcome {
        let mut recipient = None;
        for (&cid, st) in &self.clients {
            if st.attached && Some(cid) != skip_client {
                if recipient.is_some() || cid != target {
                    return BackendTextOutcome::NotSingleTarget;
                }
                recipient = Some(cid);
            }
        }
        if recipient != Some(target) {
            return BackendTextOutcome::NotSingleTarget;
        }
        if !self.tree.set_text_plain(node, text) {
            return BackendTextOutcome::Unchanged;
        }
        self.seq += 1;
        if self.log.len() >= self.max_event_log {
            self.log.pop_front();
        }
        self.log.push_back((self.seq, LogEntry::Node(node)));
        while self.log.len() > self.max_event_log {
            self.log.pop_front();
        }
        BackendTextOutcome::Changed(self.seq)
    }

    /// Backend của gateway (host cần cắm `CommandSink` khi nối console thật).
    pub fn backend_mut(&mut self) -> &mut B {
        &mut self.backend
    }

    /// Xử lý một `Envelope` từ `client` đã kết nối. Sau mọi action, reconciler input gỡ focus/
    /// preedit nếu node focus không còn trong cây (KT-879).
    pub fn handle_envelope(&mut self, client: ClientId, env: Envelope) -> Vec<Delivery> {
        let mut out = self.handle_envelope_inner(client, env);
        self.reconcile_input(&mut out);
        out
    }

    fn handle_envelope_inner(&mut self, client: ClientId, env: Envelope) -> Vec<Delivery> {
        let mut out = Vec::new();
        let Some((actor, attached)) = self.clients.get(&client).map(|c| (c.actor, c.attached))
        else {
            return out;
        };
        if let Some(c) = self.clients.get_mut(&client) {
            c.last_heartbeat = self.now_tick;
        }

        // 0. **`KT-841b`** — `Action::Resize` (không mang NodeId): đường riêng để guest gọi
        //    `handle_resize` 0 cấp phát; ở đây vẫn dùng chung một logic (lease/rate/policy/biên).
        let resize_args = match &env.action {
            Action::Resize { cols, rows } => Some((*cols, *rows)),
            _ => None,
        };
        if let Some((cols, rows)) = resize_args {
            if let Some(event) =
                self.handle_resize(client, env.action_id, env.expected_version, cols, rows)
            {
                out.push(Delivery { client, event });
            }
            return out;
        }

        // 1. Thao tác phiên (Attach/Detach/Heartbeat/Lease/Confirm)
        if let Action::Session(op) = env.action {
            self.handle_session(client, actor, env.action_id, op, &mut out);
            return out;
        }

        // 2. Bắt buộc đã attach
        if !attached {
            self.reject(
                client,
                actor,
                env.action_id,
                env.action.node(),
                "unattached",
                RejectReason::NotAttached,
                "not_attached",
                &mut out,
            );
            return out;
        }

        // 3. Khử trùng `action_id` theo actor (idempotent)
        if let Some(cached) = self.find_dedupe(client, actor, env.action_id) {
            out.push(Delivery {
                client,
                event: cached,
            });
            return out;
        }

        // 3b. **`KT-879`** — input raw-key/IME: gateway xử lý toàn bộ (không gửi backend, không
        //     qua policy/lease chung; lease/rate của RawKey kiểm trong `handle_input`).
        if let Action::Input(ia) = &env.action {
            let ia = ia.clone();
            let action_id = env.action_id;
            self.handle_input(client, actor, action_id, &ia, &mut out);
            return out;
        }

        // 4. **`KT-879`** — `Focus` (thẻ 2) giờ là text focus có state: gateway xác thực node,
        //    cấp `InputSessionId` + `FieldKind` (thay ack rỗng cũ); không cần lease/rate, không
        //    audit khi thành công. Nút không tồn tại vẫn `UnknownNode`.
        if let Action::Focus { node } = env.action {
            let action_id = env.action_id;
            self.handle_focus(client, actor, action_id, node, &mut out);
            return out;
        }

        // 5. Giới hạn tần suất
        if !self.policy.check_rate(actor, self.now_tick) {
            self.reject(
                client,
                actor,
                env.action_id,
                env.action.node(),
                &summarize(&env.action),
                RejectReason::RateLimited,
                "rate_limited",
                &mut out,
            );
            return out;
        }

        // 6. Kiểm tra writer lease
        if env.action.is_write() && self.lease.map(|(c, _)| c) != Some(client) {
            self.reject(
                client,
                actor,
                env.action_id,
                env.action.node(),
                &summarize(&env.action),
                RejectReason::NoWriteLease,
                "no_write_lease",
                &mut out,
            );
            return out;
        }

        // 7. Kiểm nút tồn tại + lạc quan `expected_version` + tên hành động hợp lệ
        let Some(node_id) = env.action.node() else {
            return out;
        };
        let Some(target) = self.tree.get(node_id).cloned() else {
            self.reject(
                client,
                actor,
                env.action_id,
                Some(node_id),
                &summarize(&env.action),
                RejectReason::UnknownNode,
                "unknown_node",
                &mut out,
            );
            return out;
        };
        if let Some(exp) = env.expected_version {
            if target.version != exp {
                self.reject(
                    client,
                    actor,
                    env.action_id,
                    Some(node_id),
                    &summarize(&env.action),
                    RejectReason::VersionMismatch {
                        current: target.version,
                    },
                    "version_mismatch",
                    &mut out,
                );
                return out;
            }
        }
        if let Action::Invoke { ref name, .. } = env.action {
            if !target.actions.iter().any(|a| a == name) {
                self.reject(
                    client,
                    actor,
                    env.action_id,
                    Some(node_id),
                    &summarize(&env.action),
                    RejectReason::UnknownAction,
                    "unknown_action",
                    &mut out,
                );
                return out;
            }
        }

        // 8. Policy + Confirmation
        let summary = summarize(&env.action);
        match self.policy.evaluate(actor, target.role, &env.action) {
            Decision::Deny => {
                self.reject(
                    client,
                    actor,
                    env.action_id,
                    Some(node_id),
                    &summary,
                    RejectReason::Forbidden,
                    "forbidden",
                    &mut out,
                );
            }
            Decision::NeedsConfirm => {
                let ticket = self.next_ticket;
                self.next_ticket += 1;
                self.pending_confirm.insert(
                    ticket,
                    PendingConfirm {
                        requester: client,
                        actor,
                        envelope: env.clone(),
                        summary: summary.clone(),
                    },
                );
                self.policy.record_audit(AuditEntry {
                    seq: self.seq,
                    tick: self.now_tick,
                    client,
                    actor,
                    action_id: env.action_id,
                    node: Some(node_id),
                    summary: summary.clone(),
                    outcome: AuditOutcome::PendingConfirm(ticket),
                });
                let rej = Event::Rejected {
                    action_id: env.action_id,
                    reason: RejectReason::NeedsConfirmation { ticket },
                };
                self.remember_dedupe(client, actor, env.action_id, rej.clone());
                out.push(Delivery { client, event: rej });
                // Gửi yêu cầu xác nhận tới mọi client `Local` đang gắn
                for (&cid, st) in &self.clients {
                    if st.attached && matches!(st.actor, Actor::Local) {
                        out.push(Delivery {
                            client: cid,
                            event: Event::ConfirmRequest {
                                ticket,
                                actor,
                                summary: summary.clone(),
                            },
                        });
                    }
                }
            }
            Decision::Allow => {
                self.execute_backend(client, actor, env, &summary, None, &mut out);
            }
        }
        out
    }

    /// **`KT-841b`** (`DM-04`) — xử lý `Action::Resize { cols, rows }` **không** cấp phát trên
    /// đường thành công (guest bump heap 64 KiB): không tạo `Delivery`/`Vec`, không `dedupe`,
    /// không audit entry cho lần thành công (chỉ audit các lần **từ chối** như mọi action khác).
    /// Trả `Event` để caller (`GuestDesktop::feed_serial`) mã hoá thẳng vào bộ đệm tái dùng.
    ///
    /// Thứ tự kiểm giống `handle_envelope`: client tồn tại → đã attach → rate → **writer lease**
    /// (Local cũng phải giữ lease, đúng A2) → có nút `Role::Terminal` → `expected_version` →
    /// policy (`Policy::can_resize`: Local hoặc scope `can_write`) → backend (authority
    /// `termsrv` kiểm biên). Backend **không** được sửa cây trong `handle` của `Resize`: cây
    /// semantic được guest cập nhật sau khi `termsrv` xác nhận (`finish_resize`).
    ///
    /// Cache idempotent **một ô** `(client, action_id)` trả lại đúng `Event` cũ khi client gửi
    /// lại cùng `action_id` (resize vốn idempotent theo giá trị).
    pub fn handle_resize(
        &mut self,
        client: ClientId,
        action_id: ActionId,
        expected_version: Option<u64>,
        cols: u32,
        rows: u32,
    ) -> Option<Event> {
        if let Some((cached_client, cached_action, event)) = &self.last_resize {
            if *cached_client == client && *cached_action == action_id {
                return Some(event.clone());
            }
        }
        let (actor, attached) = self.clients.get(&client).map(|c| (c.actor, c.attached))?;
        if let Some(c) = self.clients.get_mut(&client) {
            c.last_heartbeat = self.now_tick;
        }
        let summary = "resize";
        let event = if !attached {
            self.reject_event(
                client,
                actor,
                action_id,
                None,
                summary,
                RejectReason::NotAttached,
                "not_attached",
            )
        } else if !self.policy.check_rate(actor, self.now_tick) {
            self.reject_event(
                client,
                actor,
                action_id,
                None,
                summary,
                RejectReason::RateLimited,
                "rate_limited",
            )
        } else if self.lease.map(|(c, _)| c) != Some(client) {
            self.reject_event(
                client,
                actor,
                action_id,
                None,
                summary,
                RejectReason::NoWriteLease,
                "no_write_lease",
            )
        } else {
            let terminal = self
                .tree
                .iter()
                .find(|n| n.role == Role::Terminal)
                .map(|n| (n.id, n.version));
            match terminal {
                None => self.reject_event(
                    client,
                    actor,
                    action_id,
                    None,
                    summary,
                    RejectReason::UnknownNode,
                    "unknown_node",
                ),
                Some((node_id, version)) => {
                    if let Some(expected) = expected_version {
                        if expected != version {
                            self.reject_event(
                                client,
                                actor,
                                action_id,
                                Some(node_id),
                                summary,
                                RejectReason::VersionMismatch { current: version },
                                "version_mismatch",
                            )
                        } else {
                            self.resize_backend_event(client, actor, action_id, node_id, cols, rows)
                        }
                    } else {
                        self.resize_backend_event(client, actor, action_id, node_id, cols, rows)
                    }
                }
            }
        };
        self.last_resize = Some((client, action_id, event.clone()));
        Some(event)
    }

    /// Phần backend của `handle_resize`: kiểm policy rồi gọi `AppBackend::handle`; biên sai
    /// (authority `termsrv` trả `Err("InvalidArgument")`) ⇒ `Rejected(App(..))` + audit.
    fn resize_backend_event(
        &mut self,
        client: ClientId,
        actor: Actor,
        action_id: ActionId,
        node: NodeId,
        cols: u32,
        rows: u32,
    ) -> Event {
        if !self.policy.can_resize(actor) {
            return self.reject_event(
                client,
                actor,
                action_id,
                Some(node),
                "resize",
                RejectReason::Forbidden,
                "forbidden",
            );
        }
        match self
            .backend
            .handle(&Action::Resize { cols, rows }, actor, &mut self.tree)
        {
            Ok(_) => {
                // Hợp đồng `Resize`: backend không sửa cây (cây cập nhật sau khi authority xác
                // nhận). Bỏ mutation rỗng (0 cấp phát) để không rò sang Handshake sau.
                let _ = self.tree.drain_mutations();
                Event::Ack {
                    action_id,
                    seq: self.seq,
                }
            }
            Err(msg) => {
                let _ = self.tree.drain_mutations();
                self.reject_event(
                    client,
                    actor,
                    action_id,
                    Some(node),
                    "resize",
                    RejectReason::App(msg),
                    "app_err",
                )
            }
        }
    }

    /// Ghi audit một lần từ chối + trả `Event::Rejected` (không đụng `dedupe`/`out`).
    #[allow(clippy::too_many_arguments)]
    fn reject_event(
        &mut self,
        client: ClientId,
        actor: Actor,
        action_id: ActionId,
        node: Option<NodeId>,
        summary: &str,
        reason: RejectReason,
        code: &'static str,
    ) -> Event {
        self.policy.record_audit(AuditEntry {
            seq: self.seq,
            tick: self.now_tick,
            client,
            actor,
            action_id,
            node,
            summary: String::from(summary),
            outcome: AuditOutcome::Rejected(code),
        });
        Event::Rejected { action_id, reason }
    }

    fn handle_session(
        &mut self,
        client: ClientId,
        actor: Actor,
        action_id: ActionId,
        op: SessionOp,
        out: &mut Vec<Delivery>,
    ) {
        match op {
            SessionOp::Attach { last_seq } => {
                if let Some(c) = self.clients.get_mut(&client) {
                    c.attached = true;
                }
                let can_delta = match (last_seq, self.log.front().map(|(s, _)| *s)) {
                    (Some(ls), _) if ls == self.seq => true,
                    (Some(ls), Some(oldest)) if ls + 1 >= oldest && ls <= self.seq => true,
                    _ => false,
                };
                if can_delta {
                    let ls = last_seq.unwrap_or(0);
                    for (s, entry) in &self.log {
                        if *s > ls {
                            match entry {
                                LogEntry::Event(ev) => out.push(Delivery {
                                    client,
                                    event: ev.clone(),
                                }),
                                LogEntry::Node(id) => {
                                    let event = match self.tree.get(*id) {
                                        Some(node) => Event::Upsert {
                                            seq: *s,
                                            node: node.clone(),
                                        },
                                        // Nút đã bị xoá sau bản ghi text ⇒ `Remove` giữ liền mạch `seq`.
                                        None => Event::Remove { seq: *s, id: *id },
                                    };
                                    out.push(Delivery { client, event });
                                }
                            }
                        }
                    }
                } else {
                    out.push(Delivery {
                        client,
                        event: Event::Snapshot {
                            seq: self.seq,
                            root: self.tree.root(),
                            nodes: self.tree.snapshot(),
                        },
                    });
                    out.push(Delivery {
                        client,
                        event: Event::Lease {
                            seq: self.seq,
                            holder: self.lease,
                        },
                    });
                }
                out.push(Delivery {
                    client,
                    event: Event::Ack {
                        action_id,
                        seq: self.seq,
                    },
                });
            }
            SessionOp::Detach => {
                if let Some(c) = self.clients.get_mut(&client) {
                    c.attached = false;
                }
                if self.lease.map(|(c, _)| c) == Some(client) {
                    self.lease = None;
                    self.emit_log(
                        Event::Lease {
                            seq: self.seq + 1,
                            holder: None,
                        },
                        out,
                    );
                }
                out.push(Delivery {
                    client,
                    event: Event::Ack {
                        action_id,
                        seq: self.seq,
                    },
                });
            }
            SessionOp::Heartbeat => {
                out.push(Delivery {
                    client,
                    event: Event::Ack {
                        action_id,
                        seq: self.seq,
                    },
                });
            }
            SessionOp::RequestWrite => {
                if !self
                    .clients
                    .get(&client)
                    .map(|c| c.attached)
                    .unwrap_or(false)
                {
                    out.push(Delivery {
                        client,
                        event: Event::Rejected {
                            action_id,
                            reason: RejectReason::NotAttached,
                        },
                    });
                    return;
                }
                if !self.policy.can_request_write(actor) {
                    self.reject(
                        client,
                        actor,
                        action_id,
                        None,
                        "request_write",
                        RejectReason::Forbidden,
                        "forbidden",
                        out,
                    );
                    return;
                }
                // Local được phép giành lại lease bất cứ lúc nào (kill switch chống chiếm phiên)
                let can_take = self.lease.is_none()
                    || self.lease.map(|(c, _)| c) == Some(client)
                    || matches!(actor, Actor::Local);
                if !can_take {
                    self.reject(
                        client,
                        actor,
                        action_id,
                        None,
                        "request_write",
                        RejectReason::NoWriteLease,
                        "lease_busy",
                        out,
                    );
                    return;
                }
                if self.lease.map(|(c, _)| c) != Some(client) {
                    self.lease = Some((client, actor));
                    self.emit_log(
                        Event::Lease {
                            seq: self.seq + 1,
                            holder: self.lease,
                        },
                        out,
                    );
                    self.policy.record_audit(AuditEntry {
                        seq: self.seq,
                        tick: self.now_tick,
                        client,
                        actor,
                        action_id,
                        node: None,
                        summary: String::from("request_write"),
                        outcome: AuditOutcome::LeaseGranted,
                    });
                }
                out.push(Delivery {
                    client,
                    event: Event::Ack {
                        action_id,
                        seq: self.seq,
                    },
                });
            }
            SessionOp::ReleaseWrite => {
                if self.lease.map(|(c, _)| c) == Some(client) {
                    self.lease = None;
                    self.emit_log(
                        Event::Lease {
                            seq: self.seq + 1,
                            holder: None,
                        },
                        out,
                    );
                }
                out.push(Delivery {
                    client,
                    event: Event::Ack {
                        action_id,
                        seq: self.seq,
                    },
                });
            }
            SessionOp::Confirm { ticket, approve } => {
                // Chỉ `Actor::Local` mới được duyệt xác nhận (cấm Agent/Remote tự duyệt!)
                if !matches!(actor, Actor::Local) {
                    self.reject(
                        client,
                        actor,
                        action_id,
                        None,
                        "confirm",
                        RejectReason::Forbidden,
                        "confirm_non_local",
                        out,
                    );
                    return;
                }
                let Some(pending) = self.pending_confirm.remove(&ticket) else {
                    out.push(Delivery {
                        client,
                        event: Event::Rejected {
                            action_id,
                            reason: RejectReason::App(String::from("không thấy phiếu xác nhận")),
                        },
                    });
                    return;
                };
                if approve {
                    self.execute_backend(
                        pending.requester,
                        pending.actor,
                        pending.envelope,
                        &pending.summary,
                        Some(ticket),
                        out,
                    );
                } else {
                    self.policy.record_audit(AuditEntry {
                        seq: self.seq,
                        tick: self.now_tick,
                        client: pending.requester,
                        actor: pending.actor,
                        action_id: pending.envelope.action_id,
                        node: pending.envelope.action.node(),
                        summary: pending.summary,
                        outcome: AuditOutcome::ConfirmDenied(ticket),
                    });
                    out.push(Delivery {
                        client: pending.requester,
                        event: Event::Rejected {
                            action_id: pending.envelope.action_id,
                            reason: RejectReason::Denied,
                        },
                    });
                }
                out.push(Delivery {
                    client,
                    event: Event::Ack {
                        action_id,
                        seq: self.seq,
                    },
                });
            }
        }
    }

    fn execute_backend(
        &mut self,
        client: ClientId,
        actor: Actor,
        env: Envelope,
        summary: &str,
        confirmed_ticket: Option<u64>,
        out: &mut Vec<Delivery>,
    ) {
        let node = env.action.node();
        match self.backend.handle(&env.action, actor, &mut self.tree) {
            Ok(_) => {
                let muts = self.tree.drain_mutations();
                for m in muts {
                    let ev = match m {
                        Mutation::Upsert(n) => Event::Upsert {
                            seq: self.seq + 1,
                            node: n,
                        },
                        Mutation::Remove(id) => Event::Remove {
                            seq: self.seq + 1,
                            id,
                        },
                    };
                    self.emit_log(ev, out);
                }
                let outcome = match confirmed_ticket {
                    Some(t) => AuditOutcome::Confirmed(t),
                    None => AuditOutcome::Allowed,
                };
                self.policy.record_audit(AuditEntry {
                    seq: self.seq,
                    tick: self.now_tick,
                    client,
                    actor,
                    action_id: env.action_id,
                    node,
                    summary: String::from(summary),
                    outcome,
                });
                let ack = Event::Ack {
                    action_id: env.action_id,
                    seq: self.seq,
                };
                self.remember_dedupe(client, actor, env.action_id, ack.clone());
                out.push(Delivery { client, event: ack });
            }
            Err(msg) => {
                let _ = self.tree.drain_mutations();
                self.policy.record_audit(AuditEntry {
                    seq: self.seq,
                    tick: self.now_tick,
                    client,
                    actor,
                    action_id: env.action_id,
                    node,
                    summary: String::from(summary),
                    outcome: AuditOutcome::Rejected("app_err"),
                });
                let rej = Event::Rejected {
                    action_id: env.action_id,
                    reason: RejectReason::App(msg),
                };
                self.remember_dedupe(client, actor, env.action_id, rej.clone());
                out.push(Delivery { client, event: rej });
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn reject(
        &mut self,
        client: ClientId,
        actor: Actor,
        action_id: ActionId,
        node: Option<NodeId>,
        summary: &str,
        reason: RejectReason,
        code: &'static str,
        out: &mut Vec<Delivery>,
    ) {
        self.policy.record_audit(AuditEntry {
            seq: self.seq,
            tick: self.now_tick,
            client,
            actor,
            action_id,
            node,
            summary: String::from(summary),
            outcome: AuditOutcome::Rejected(code),
        });
        let ev = Event::Rejected { action_id, reason };
        self.remember_dedupe(client, actor, action_id, ev.clone());
        out.push(Delivery { client, event: ev });
    }

    fn emit_log(&mut self, ev: Event, out: &mut Vec<Delivery>) {
        self.seq += 1;
        debug_assert_eq!(ev.log_seq(), Some(self.seq));
        // KT-831: `Upsert` chỉ giữ NodeId trong EventLog; replay dựng lại từ cây hiện tại.
        let entry = match &ev {
            Event::Upsert { node, .. } => LogEntry::Node(node.id),
            _ => LogEntry::Event(ev.clone()),
        };
        if self.log.len() >= self.max_event_log {
            self.log.pop_front();
        }
        self.log.push_back((self.seq, entry));
        while self.log.len() > self.max_event_log {
            self.log.pop_front();
        }
        for (&cid, st) in &self.clients {
            if st.attached {
                // Guest: Local đọc thẳng cây, không cần clone sự kiện (trừ ConfirmRequest).
                if self.suppress_local_events
                    && matches!(st.actor, Actor::Local)
                    && !matches!(ev, Event::ConfirmRequest { .. })
                {
                    continue;
                }
                out.push(Delivery {
                    client: cid,
                    event: ev.clone(),
                });
            }
        }
    }

    fn find_dedupe(&self, client: ClientId, actor: Actor, action_id: ActionId) -> Option<Event> {
        self.dedupe
            .get(&(actor, client))?
            .iter()
            .find(|(id, _)| *id == action_id)
            .map(|(_, ev)| ev.clone())
    }

    pub(crate) fn remember_dedupe(
        &mut self,
        client: ClientId,
        actor: Actor,
        action_id: ActionId,
        ev: Event,
    ) {
        let q = self.dedupe.entry((actor, client)).or_default();
        if let Some((_, slot)) = q.iter_mut().find(|(id, _)| *id == action_id) {
            *slot = ev;
            return;
        }
        q.push_back((action_id, ev));
        while q.len() > MAX_DEDUPE_PER_ACTOR {
            q.pop_front();
        }
    }
}

fn summarize(action: &Action) -> String {
    match action {
        Action::Invoke { node, name, arg } => format!("invoke({node}, {name}, {arg:?})"),
        Action::SetValue { node, .. } => format!("set_value({node})"),
        Action::Focus { node } => format!("focus({node})"),
        Action::Key { node, key } => format!("key({node}, {key})"),
        Action::Resize { cols, rows } => format!("resize({cols}, {rows})"),
        Action::Input(ia) => String::from(ia.name()),
        Action::Session(op) => format!("session({op:?})"),
    }
}

/// Bản sao phía client: áp `Snapshot`/`Upsert`/`Remove`/`Lease` và phát hiện hở `seq`.
#[derive(Default, Clone, Debug)]
pub struct ClientMirror {
    pub seq: Seq,
    pub root: NodeId,
    pub nodes: BTreeMap<NodeId, Node>,
    pub lease: Option<(ClientId, Actor)>,
    pub gap_detected: bool,
}

impl ClientMirror {
    pub fn new() -> Self {
        Self::default()
    }

    /// Áp một `Event` nhận được. Trả `false` nếu phát hiện hở `seq` (client cần gửi lại `Attach`).
    pub fn apply(&mut self, ev: &Event) -> bool {
        match ev {
            Event::Snapshot { seq, root, nodes } => {
                self.seq = *seq;
                self.root = *root;
                self.nodes.clear();
                for n in nodes {
                    self.nodes.insert(n.id, n.clone());
                }
                self.gap_detected = false;
                true
            }
            Event::Upsert { seq, node } => {
                if self.seq != 0 && *seq != self.seq + 1 {
                    self.gap_detected = true;
                    return false;
                }
                self.seq = *seq;
                self.nodes.insert(node.id, node.clone());
                true
            }
            Event::Remove { seq, id } => {
                if self.seq != 0 && *seq != self.seq + 1 {
                    self.gap_detected = true;
                    return false;
                }
                self.seq = *seq;
                self.nodes.remove(id);
                true
            }
            Event::Lease { seq, holder } => {
                if *seq > self.seq {
                    if self.seq != 0 && *seq != self.seq + 1 {
                        self.gap_detected = true;
                        return false;
                    }
                    self.seq = *seq;
                }
                self.lease = *holder;
                true
            }
            _ => true,
        }
    }

    pub fn sorted_nodes(&self) -> Vec<Node> {
        self.nodes.values().cloned().collect()
    }
}
