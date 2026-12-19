// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-866`** — cổng policy/audit cho action phiên, vòng đời writer lease và phiếu Confirm.
//!
//! Tách khỏi `gateway.rs` để giữ R1 ≤ 1500 dòng/tệp; hành vi/API không đổi. Mọi action ghi vẫn
//! đi qua `Gateway::handle_envelope`/`handle_resize`/`handle_input`; phần ở đây là:
//! - `handle_session`: Attach/Detach/Heartbeat/RequestWrite/ReleaseWrite/Confirm (audit
//!   `LeaseGranted`/`lease_release`/`lease_preempt`, Confirm TTL/cancel, audit trước khi cấp lease
//!   hoặc thực thi backend);
//! - `audit_lease_event`/`cancel_pending_for_client`/`expire_pending_confirms`: ghi audit vòng đời
//!   lease + huỷ phiếu Confirm (requester rời/preempt/hết TTL), không nội dung/secret.

use alloc::string::String;
use alloc::vec::Vec;

use vifast_ui_proto::{ActionId, Actor, ClientId, Event, RejectReason, SessionOp};

use crate::gateway::{AppBackend, Delivery, Gateway, LogEntry};
use crate::policy::{AuditEntry, AuditOutcome};

impl<B: AppBackend> Gateway<B> {
    /// **`KT-866`** — ghi audit một sự kiện vòng đời lease (`lease_release`/`lease_expire`/
    /// `lease_disconnect`/`lease_preempt`), outcome `Allowed` + summary tiền tố (D-09).
    pub(crate) fn audit_lease_event(
        &mut self,
        client: ClientId,
        actor: Actor,
        action_id: ActionId,
        summary: &'static str,
    ) {
        let _ = self.policy.record_audit(AuditEntry {
            seq: self.seq,
            tick: self.now_tick,
            client,
            actor,
            action_id,
            node: None,
            summary: String::from(summary),
            outcome: AuditOutcome::Allowed,
        });
    }

    /// **`KT-866`** (`AUD-22`) — huỷ mọi phiếu Confirm của `client` (requester rời, nhả lease,
    /// bị preempt) + audit `Rejected(code)`; báo `Rejected` cho requester nếu còn kết nối.
    pub(crate) fn cancel_pending_for_client(
        &mut self,
        client: ClientId,
        code: &'static str,
        out: &mut Vec<Delivery>,
    ) {
        if self.pending_confirm.is_empty() {
            return;
        }
        let mut tickets = Vec::new();
        for (ticket, pending) in &self.pending_confirm {
            if pending.requester == client {
                tickets.push(*ticket);
            }
        }
        for ticket in tickets {
            let Some(pending) = self.pending_confirm.remove(&ticket) else {
                continue;
            };
            let _ = self.policy.record_audit(AuditEntry {
                seq: self.seq,
                tick: self.now_tick,
                client: pending.requester,
                actor: pending.actor,
                action_id: pending.envelope.action_id,
                node: pending.envelope.action.node(),
                summary: pending.summary,
                outcome: AuditOutcome::Rejected(code),
            });
            if self.clients.contains_key(&pending.requester) {
                out.push(Delivery {
                    client: pending.requester,
                    event: Event::Rejected {
                        action_id: pending.envelope.action_id,
                        reason: RejectReason::Denied,
                    },
                });
            }
        }
    }

    /// **`KT-866`** (`D-08`) — huỷ các phiếu Confirm quá TTL tại `now_tick` + audit
    /// `Rejected("confirm_expired")`; báo requester nếu còn kết nối.
    pub(crate) fn expire_pending_confirms(&mut self, out: &mut Vec<Delivery>) {
        if self.pending_confirm.is_empty() {
            return;
        }
        let now = self.now_tick;
        let ttl = self.confirm_ttl;
        let mut expired = Vec::new();
        for (ticket, pending) in &self.pending_confirm {
            if now.saturating_sub(pending.created_tick) >= ttl {
                expired.push(*ticket);
            }
        }
        for ticket in expired {
            let Some(pending) = self.pending_confirm.remove(&ticket) else {
                continue;
            };
            let _ = self.policy.record_audit(AuditEntry {
                seq: self.seq,
                tick: self.now_tick,
                client: pending.requester,
                actor: pending.actor,
                action_id: pending.envelope.action_id,
                node: pending.envelope.action.node(),
                summary: pending.summary,
                outcome: AuditOutcome::Rejected("confirm_expired"),
            });
            if self.clients.contains_key(&pending.requester) {
                out.push(Delivery {
                    client: pending.requester,
                    event: Event::Rejected {
                        action_id: pending.envelope.action_id,
                        reason: RejectReason::Denied,
                    },
                });
            }
        }
    }

    pub(crate) fn handle_session(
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
                // **`KT-866`** (`AUD-22`/`AUD-06`) — rời phiên ⇒ huỷ phiếu Confirm của client
                // + audit `lease_release` nếu đang giữ writer lease.
                self.cancel_pending_for_client(client, "confirm_cancelled", out);
                if let Some((holder, holder_actor)) = self.lease {
                    if holder == client {
                        self.lease = None;
                        self.audit_lease_event(holder, holder_actor, action_id, "lease_release");
                        self.emit_log(
                            Event::Lease {
                                seq: self.seq + 1,
                                holder: None,
                            },
                            out,
                        );
                    }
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
                // **`KT-866`** — audit chưa bền/nguyên vẹn ⇒ không cấp lease (mọi ghi sau bị chặn).
                if !self.policy.write_allowed() {
                    self.reject(
                        client,
                        actor,
                        action_id,
                        None,
                        "request_write",
                        RejectReason::Forbidden,
                        "audit_read_only",
                        out,
                    );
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
                    // **`KT-866`** — audit grant phải bền trước khi cấp lease; lỗi ⇒ không cấp.
                    let recorded = self.policy.record_audit(AuditEntry {
                        seq: self.seq,
                        tick: self.now_tick,
                        client,
                        actor,
                        action_id,
                        node: None,
                        summary: String::from("request_write"),
                        outcome: AuditOutcome::LeaseGranted,
                    });
                    if recorded.is_err() {
                        self.reject(
                            client,
                            actor,
                            action_id,
                            None,
                            "request_write",
                            RejectReason::Forbidden,
                            "audit_read_only",
                            out,
                        );
                        return;
                    }
                    let previous = self.lease;
                    if let Some((prev_client, _)) = previous {
                        if prev_client != client {
                            // **`KT-866`** (`AUD-06`/`AUD-22`) — Local preempt: huỷ phiếu của
                            // người bị preempt + audit `lease_preempt` (D-09).
                            self.cancel_pending_for_client(prev_client, "confirm_cancelled", out);
                            let _ = self.policy.record_audit(AuditEntry {
                                seq: self.seq,
                                tick: self.now_tick,
                                client,
                                actor,
                                action_id,
                                node: None,
                                summary: String::from("lease_preempt"),
                                outcome: AuditOutcome::Allowed,
                            });
                        }
                    }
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
                // **`KT-866`** (`AUD-06`/`AUD-22`) — nhả lease ⇒ huỷ phiếu Confirm của client +
                // audit `lease_release`.
                self.cancel_pending_for_client(client, "confirm_cancelled", out);
                if let Some((holder, holder_actor)) = self.lease {
                    if holder == client {
                        self.lease = None;
                        self.audit_lease_event(holder, holder_actor, action_id, "lease_release");
                        self.emit_log(
                            Event::Lease {
                                seq: self.seq + 1,
                                holder: None,
                            },
                            out,
                        );
                    }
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
                // **`KT-866`** (`D-08`) — kiểm TTL tại now_tick trước khi tra phiếu.
                self.expire_pending_confirms(out);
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
                // **`KT-866`** — phòng vệ: requester không còn giữ writer lease ⇒ phiếu bị huỷ,
                // không thực thi backend (mọi đường mất lease đã huỷ phiếu; đây là lớp chặn cuối).
                if self.lease.map(|(c, _)| c) != Some(pending.requester) {
                    let _ = self.policy.record_audit(AuditEntry {
                        seq: self.seq,
                        tick: self.now_tick,
                        client: pending.requester,
                        actor: pending.actor,
                        action_id: pending.envelope.action_id,
                        node: pending.envelope.action.node(),
                        summary: pending.summary,
                        outcome: AuditOutcome::Rejected("confirm_cancelled"),
                    });
                    if self.clients.contains_key(&pending.requester) {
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
                        event: Event::Rejected {
                            action_id,
                            reason: RejectReason::App(String::from("phiếu đã bị huỷ")),
                        },
                    });
                    return;
                }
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
                    let _ = self.policy.record_audit(AuditEntry {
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
}
