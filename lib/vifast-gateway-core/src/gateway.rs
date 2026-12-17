// SPDX-License-Identifier: MIT OR Apache-2.0
//! Động cơ `Gateway<B: AppBackend>`: quản lý phiên, hàng đợi sự kiện có `seq`, snapshot/delta,
//! writer lease có timeout, khử trùng `action_id`, lạc quan `expected_version`, luồng xác nhận
//! hai pha (`NeedsConfirmation` → `Local` `Confirm`) và `ClientMirror` cho kiểm chứng/client.

use alloc::collections::{BTreeMap, VecDeque};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use vifast_ui_proto::{
    Action, ActionId, Actor, ClientId, Envelope, Event, Node, NodeId, RejectReason, Seq, SessionOp,
};

use crate::policy::{AuditEntry, AuditOutcome, AuditSink, Decision, Policy};
use crate::store::{Mutation, TreeStore};

/// Số sự kiện gần nhất giữ trong vòng đệm để phục vụ reconnect bằng delta `[TK]`.
pub const MAX_EVENT_LOG: usize = 256;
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
    tree: TreeStore,
    policy: Policy,
    seq: Seq,
    log: VecDeque<(Seq, Event)>,
    next_client: ClientId,
    clients: BTreeMap<ClientId, ClientState>,
    lease: Option<(ClientId, Actor)>,
    lease_ttl: u64,
    now_tick: u64,
    dedupe: BTreeMap<(Actor, ClientId), VecDeque<(ActionId, Event)>>,
    next_ticket: u64,
    pending_confirm: BTreeMap<u64, PendingConfirm>,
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
            now_tick: 0,
            dedupe: BTreeMap::new(),
            next_ticket: 1,
            pending_confirm: BTreeMap::new(),
        }
    }

    pub fn tree(&self) -> &TreeStore {
        &self.tree
    }

    pub fn tree_mut(&mut self) -> &mut TreeStore {
        &mut self.tree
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

    pub fn seq(&self) -> Seq {
        self.seq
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

    /// Backend của gateway (host cần cắm `CommandSink` khi nối console thật).
    pub fn backend_mut(&mut self) -> &mut B {
        &mut self.backend
    }

    /// Xử lý một `Envelope` từ `client` đã kết nối.
    pub fn handle_envelope(&mut self, client: ClientId, env: Envelope) -> Vec<Delivery> {
        let mut out = Vec::new();
        let Some((actor, attached)) = self.clients.get(&client).map(|c| (c.actor, c.attached))
        else {
            return out;
        };
        if let Some(c) = self.clients.get_mut(&client) {
            c.last_heartbeat = self.now_tick;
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

        // 4. Focus là hành động chỉ-cục-bộ / không ghi dữ liệu nghiệp vụ ⇒ cho phép nếu nút tồn tại
        if let Action::Focus { node } = env.action {
            if self.tree.get(node).is_none() {
                self.reject(
                    client,
                    actor,
                    env.action_id,
                    Some(node),
                    "focus",
                    RejectReason::UnknownNode,
                    "unknown_node",
                    &mut out,
                );
                return out;
            }
            let ack = Event::Ack {
                action_id: env.action_id,
                seq: self.seq,
            };
            self.remember_dedupe(client, actor, env.action_id, ack.clone());
            out.push(Delivery { client, event: ack });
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
        if env.action.is_write()
            && !matches!(actor, Actor::Local)
            && self.lease.map(|(c, _)| c) != Some(client)
        {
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
                    for (s, ev) in &self.log {
                        if *s > ls {
                            out.push(Delivery {
                                client,
                                event: ev.clone(),
                            });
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
    fn reject(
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
        self.log.push_back((self.seq, ev.clone()));
        while self.log.len() > MAX_EVENT_LOG {
            self.log.pop_front();
        }
        for (&cid, st) in &self.clients {
            if st.attached {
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

    fn remember_dedupe(&mut self, client: ClientId, actor: Actor, action_id: ActionId, ev: Event) {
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
