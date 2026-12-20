// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-879** — lớp input/IME của gateway (user-space, host-testable; chưa nối Terminal/Editor).
//!
//! Luồng dữ liệu:
//! ```text
//! RawKey (KeyCode + Modifiers + KeyPhase + session/node)
//!   ├─ modifier/release/control/escape/navigation → PassThrough (ASCII/escape ở ĐẦU RA)
//!   ├─ field không compose (Password/Url/Number) / IME tắt / không engine → PassThrough
//!   ├─ field compose + IME bật + engine: ký tự chữ/số → engine.push → Preedit/Commit/Replace
//!   └─ dấu cách/Enter/punctuation khi có preedit → engine.finish → Commit + PassThrough
//! ```
//!
//! Bất biến đã cài:
//! - **Raw key trước ASCII**: quyết định compose/nhánh xong mới ánh xạ ký tự (`base_ascii`).
//! - **Preedit** chỉ nằm trong state của client + `InputEvent::Preedit`; không vào cây/`seq`/audit.
//! - **Focus** do gateway cấp `InputSessionId` + `FieldKind`; node mất/đổi focus/blur/tắt IME ⇒
//!   huỷ preedit (không commit phần dở).
//! - **Password/Url/Number** không gọi engine, không preedit; raw key pass-through.
//! - **Key không mất**: hàng đợi có biên [`MAX_PENDING_KEYS`], tràn ⇒ `InputReject::QueueFull`
//!   + đếm (`queue_overflows`), key cũ không bị ghi đè; burst xử lý tuần tự đủ.
//! - **Engine là port** (`crate::ime`): không bảng tiếng Việt nào trong gateway-core.
//! - **Bounded preedit**: tự chốt ở [`MAX_PREEDIT_CHARS`] `char` để raw/engine không phình vô hạn.
//!
//! Chỉ số `cursor`/`start`/`end` tính bằng `char` (Unicode scalar). `Replace` có `[start, end)`
//! tương đối với **`Surrounding.text`** đã gửi (gateway kiểm biên trước khi phát).

use alloc::boxed::Box;
use alloc::collections::{BTreeMap, VecDeque};
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use vifast_ui_proto::{
    ActionId, Actor, ClientId, Event, FieldKind, ImeMode, InputAction, InputEvent, InputSessionId,
    KeyCode, KeyPhase, Modifiers, NodeId, RawKey, RejectReason, Surrounding, MAX_INPUT_TEXT_BYTES,
    MAX_PREEDIT_BYTES, MAX_SURROUNDING_BYTES,
};

use crate::gateway::Delivery;
use crate::ime::{EngineContext, EngineUpdate, ImeEngine, ImeSession, NoEngine};
use crate::policy::{AuditEntry, AuditOutcome};
use crate::store::TreeStore;

/// Hàng đợi raw key mỗi client (có biên) `[TK]`.
pub const MAX_PENDING_KEYS: usize = 64;
/// Trần preedit theo `char` `[TK]` (khớp `MAX_RAW = 24` của ViFastKey — KT-878); chạm trần ⇒ tự
/// chốt từ hiện tại rồi mới nạp phím kế (key không mất, heap/raw có biên).
pub const MAX_PREEDIT_CHARS: usize = 24;

/// Lỗi input có tên ở tầng service (gateway map sang `RejectReason`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputReject {
    /// Không có focus, hoặc node/session không khớp focus.
    NotFocused,
    /// Session cũ (đã đổi focus) — có đếm `stale_sessions`.
    StaleSession,
    /// Field kind không nhận text/compose cho hành động này.
    Unsupported,
    /// Hàng đợi raw key đầy — có đếm `queue_overflows`.
    QueueFull,
    /// Surrounding sai biên (mã ổn định, không chứa nội dung).
    BadSurrounding(&'static str),
}

/// Bộ đếm chẩn đoán input/IME (chỉ số liệu, **không** nội dung phím/text/preedit).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InputCounters {
    /// Số raw key action đến lớp input (kể cả bị từ chối/tràn).
    pub keys_received: u64,
    /// Số raw key bị từ chối (lease/rate/not-focused/unsupported/queue-full).
    pub keys_rejected: u64,
    /// Số phím press/repeat đi qua engine (preedit/commit/replace, kể cả phím chốt từ).
    pub keys_composed: u64,
    /// Số phím press/repeat đi nhánh pass-through (kể cả modifier/unknown).
    pub keys_passthrough: u64,
    /// Số phím phase `Release` đã đi qua (không sinh text).
    pub key_releases: u64,
    /// Số keycode ngoài bảng đã biết (giữ nguyên, không đoán ký tự).
    pub unknown_keys: u64,
    /// Số lần hàng đợi đầy.
    pub queue_overflows: u64,
    /// Số lần focus thành công (session mới).
    pub focus_changes: u64,
    /// Số lần gỡ focus (đổi focus/blur/node mất).
    pub blurs: u64,
    /// Số `InputEvent::Preedit` đã phát.
    pub preedits: u64,
    /// Số lần preedit bị gỡ khỏi state (commit/replace/huỷ/focus mất/tắt IME).
    pub preedit_cancels: u64,
    /// Số `InputEvent::Commit` đã phát.
    pub commits: u64,
    /// Số `InputEvent::Replace` đã phát.
    pub replaces: u64,
    /// Số cập nhật engine bị từ chối (vượt biên/surrounding không hợp lệ) — fallback pass-through.
    pub engine_errors: u64,
    /// Số raw key mang session cũ (lệch focus).
    pub stale_sessions: u64,
}

/// Ảnh chụp focus input của một client (test/chẩn đoán).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InputFocus {
    pub node: NodeId,
    pub session: InputSessionId,
    pub field_kind: FieldKind,
}

#[derive(Clone, Copy, Debug)]
struct FocusState {
    node: NodeId,
    session: InputSessionId,
    field_kind: FieldKind,
}

struct PreeditState {
    text: String,
}

struct ClientInput {
    focus: Option<FocusState>,
    mode: ImeMode,
    engine: Option<Box<dyn ImeSession>>,
    modifiers: Modifiers,
    preedit: Option<PreeditState>,
    /// Số phím compose đã nạp vào engine cho preedit hiện tại (biên `MAX_PREEDIT_CHARS`).
    preedit_keys: usize,
    surrounding: Option<Surrounding>,
    queue: VecDeque<RawKey>,
}

impl Default for ClientInput {
    fn default() -> Self {
        Self {
            focus: None,
            mode: ImeMode::Off,
            engine: None,
            modifiers: Modifiers::NONE,
            preedit: None,
            preedit_keys: 0,
            surrounding: None,
            queue: VecDeque::new(),
        }
    }
}

/// Hub input/IME: một `ClientInput` cho mỗi client (nhiều client có state riêng), một engine port.
pub struct InputHub {
    engine: Box<dyn ImeEngine>,
    clients: BTreeMap<ClientId, ClientInput>,
    field_kinds: BTreeMap<NodeId, FieldKind>,
    counters: InputCounters,
    next_session: u32,
}

impl Default for InputHub {
    fn default() -> Self {
        Self::new(Box::new(NoEngine))
    }
}

impl InputHub {
    pub fn new(engine: Box<dyn ImeEngine>) -> Self {
        Self {
            engine,
            clients: BTreeMap::new(),
            field_kinds: BTreeMap::new(),
            counters: InputCounters::default(),
            next_session: 1,
        }
    }

    /// Thay engine (test/KT-880): huỷ preedit/engine state hiện có, spawn lại theo mode từng client.
    pub fn set_engine(&mut self, engine: Box<dyn ImeEngine>) {
        let InputHub {
            clients, counters, ..
        } = self;
        for ci in clients.values_mut() {
            if ci.preedit.take().is_some() {
                counters.preedit_cancels += 1;
            }
            if let Some(e) = ci.engine.as_mut() {
                e.cancel();
            }
            ci.engine = if ci.mode.enabled() {
                Some(engine.spawn(ci.mode))
            } else {
                None
            };
        }
        self.engine = engine;
    }

    pub fn counters(&self) -> InputCounters {
        self.counters
    }

    /// Field kind lấy từ metadata gateway (ghi đè) hoặc mặc định theo `Role` của node.
    pub fn field_kind_for(&self, tree: &TreeStore, node: NodeId) -> FieldKind {
        if let Some(k) = self.field_kinds.get(&node) {
            return *k;
        }
        tree.get(node)
            .map(|n| FieldKind::from_role(n.role))
            .unwrap_or(FieldKind::None)
    }

    /// Ghi metadata field kind (authority gateway; client/app không ghi đè được). `false` nếu node
    /// không tồn tại.
    pub fn set_field_kind(&mut self, tree: &TreeStore, node: NodeId, kind: FieldKind) -> bool {
        if tree.get(node).is_none() {
            return false;
        }
        self.field_kinds.insert(node, kind);
        true
    }

    pub fn focus(&self, client: ClientId) -> Option<InputFocus> {
        self.clients.get(&client).and_then(|ci| {
            ci.focus.map(|f| InputFocus {
                node: f.node,
                session: f.session,
                field_kind: f.field_kind,
            })
        })
    }

    pub fn mode(&self, client: ClientId) -> ImeMode {
        self.clients
            .get(&client)
            .map(|ci| ci.mode)
            .unwrap_or(ImeMode::Off)
    }

    pub fn preedit(&self, client: ClientId) -> Option<String> {
        self.clients
            .get(&client)
            .and_then(|ci| ci.preedit.as_ref().map(|p| p.text.clone()))
    }

    pub fn queued_len(&self, client: ClientId) -> usize {
        self.clients
            .get(&client)
            .map(|ci| ci.queue.len())
            .unwrap_or(0)
    }

    /// Raw key bị từ chối trước khi vào hàng đợi (lease/rate ở gateway) — vẫn đếm đã nhận/loại.
    pub fn note_rejected_key(&mut self) {
        self.counters.keys_received += 1;
        self.counters.keys_rejected += 1;
    }

    /// Đặt text focus cho client (gateway đã xác thực node). Huỷ preedit/focus cũ (không commit),
    /// cấp `InputSessionId` mới, phát Blur/PreeditClear cũ + `Focus` mới.
    pub fn set_focus(
        &mut self,
        client: ClientId,
        node: NodeId,
        field_kind: FieldKind,
    ) -> Vec<InputEvent> {
        let session = InputSessionId(self.next_session);
        self.next_session = self.next_session.wrapping_add(1);
        if self.next_session == 0 {
            self.next_session = 1;
        }
        let engine = &self.engine;
        let ci = self.clients.entry(client).or_default();
        let counters = &mut self.counters;
        let mut out = end_focus(ci, counters);
        ci.focus = Some(FocusState {
            node,
            session,
            field_kind,
        });
        ci.modifiers = Modifiers::NONE;
        ci.preedit_keys = 0;
        ci.surrounding = None;
        if ci.mode.enabled() && ci.engine.is_none() {
            ci.engine = Some(engine.spawn(ci.mode));
        }
        out.push(InputEvent::Focus {
            session,
            node,
            field_kind,
        });
        counters.focus_changes += 1;
        out
    }

    /// Gỡ text focus (Blur) — huỷ preedit, không commit phần dở.
    pub fn blur(&mut self, client: ClientId) -> Vec<InputEvent> {
        let Some(ci) = self.clients.get_mut(&client) else {
            return Vec::new();
        };
        end_focus(ci, &mut self.counters)
    }

    /// Bật/tắt/đổi chế độ IME của client. Đổi mode ⇒ huỷ preedit (không commit) và reset engine.
    pub fn toggle(&mut self, client: ClientId, mode: ImeMode) -> Vec<InputEvent> {
        let engine = &self.engine;
        let ci = self.clients.entry(client).or_default();
        let counters = &mut self.counters;
        let mut out = Vec::new();
        if ci.mode == mode {
            if mode.enabled() && ci.engine.is_none() {
                ci.engine = Some(engine.spawn(mode));
            }
            return out;
        }
        if let Some(ev) = clear_preedit(ci, counters) {
            out.push(ev);
        }
        if let Some(e) = ci.engine.as_mut() {
            e.cancel();
        }
        ci.mode = mode;
        ci.engine = if mode.enabled() {
            Some(engine.spawn(mode))
        } else {
            None
        };
        out
    }

    /// Nạp cửa sổ text quanh con trỏ (target → gateway). Chỉ cho field compose đang focus đúng
    /// session/node; không audit/log nội dung.
    pub fn set_surrounding(
        &mut self,
        client: ClientId,
        s: &Surrounding,
    ) -> Result<(), InputReject> {
        let Some(ci) = self.clients.get_mut(&client) else {
            return Err(InputReject::NotFocused);
        };
        let Some(focus) = ci.focus else {
            return Err(InputReject::NotFocused);
        };
        if focus.node != s.node || focus.session != s.session {
            if focus.session != s.session {
                self.counters.stale_sessions += 1;
            }
            return Err(InputReject::NotFocused);
        }
        if !focus.field_kind.compose() {
            return Err(InputReject::Unsupported);
        }
        if s.text.len() > MAX_SURROUNDING_BYTES {
            return Err(InputReject::BadSurrounding("surrounding_too_long"));
        }
        if s.cursor as usize > s.text.chars().count() {
            return Err(InputReject::BadSurrounding("surrounding_bad_cursor"));
        }
        ci.surrounding = Some(s.clone());
        Ok(())
    }

    /// Đưa raw key vào hàng đợi có biên của client. Tràn ⇒ `QueueFull` + đếm, không ghi đè.
    pub fn push_key(&mut self, client: ClientId, raw: RawKey) -> Result<(), InputReject> {
        self.counters.keys_received += 1;
        let ci = self.clients.entry(client).or_default();
        if ci.queue.len() >= MAX_PENDING_KEYS {
            self.counters.queue_overflows += 1;
            self.counters.keys_rejected += 1;
            return Err(InputReject::QueueFull);
        }
        ci.queue.push_back(raw);
        Ok(())
    }

    /// Xử lý toàn bộ hàng đợi raw key của client theo thứ tự FIFO. Lỗi từng phím có tên; key
    /// trước/sau không bị bỏ.
    pub fn process_queued(
        &mut self,
        client: ClientId,
    ) -> Vec<Result<Vec<InputEvent>, InputReject>> {
        let mut out = Vec::new();
        loop {
            let raw = self
                .clients
                .get_mut(&client)
                .and_then(|ci| ci.queue.pop_front());
            let Some(raw) = raw else {
                break;
            };
            let r = self.handle_raw_key(client, raw);
            if r.is_err() {
                self.counters.keys_rejected += 1;
            }
            out.push(r);
        }
        out
    }

    /// Reconciler: focus node không còn trong cây ⇒ huỷ preedit + Blur (không commit), dọn
    /// metadata field kind của node đã mất. Gateway gọi sau mọi action.
    pub fn reconcile(&mut self, tree: &TreeStore) -> Vec<(ClientId, InputEvent)> {
        let InputHub {
            clients, counters, ..
        } = self;
        let mut out = Vec::new();
        for (&client, ci) in clients.iter_mut() {
            let lost = ci
                .focus
                .map(|f| tree.get(f.node).is_none())
                .unwrap_or(false);
            if !lost {
                continue;
            }
            if let Some(ev) = clear_preedit(ci, counters) {
                out.push((client, ev));
            }
            if let Some(f) = ci.focus.take() {
                if let Some(e) = ci.engine.as_mut() {
                    e.cancel();
                }
                counters.blurs += 1;
                out.push((
                    client,
                    InputEvent::Blur {
                        session: f.session,
                        node: f.node,
                    },
                ));
            }
            ci.surrounding = None;
        }
        self.field_kinds.retain(|id, _| tree.get(*id).is_some());
        out
    }

    pub fn disconnect(&mut self, client: ClientId) {
        self.clients.remove(&client);
    }

    fn handle_raw_key(
        &mut self,
        client: ClientId,
        raw: RawKey,
    ) -> Result<Vec<InputEvent>, InputReject> {
        let InputHub {
            clients, counters, ..
        } = self;
        let Some(ci) = clients.get_mut(&client) else {
            return Err(InputReject::NotFocused);
        };
        // Modifier state cập nhật từ chính sự kiện press/release của phím modifier.
        if let Some(bit) = raw.key.modifier_bit() {
            match raw.phase {
                KeyPhase::Press | KeyPhase::Repeat => ci.modifiers = ci.modifiers.union(bit),
                KeyPhase::Release => ci.modifiers = ci.modifiers.without(bit),
            }
        }
        let effective = ci.modifiers.union(raw.modifiers);
        let Some(focus) = ci.focus else {
            return Err(InputReject::NotFocused);
        };
        if focus.node != raw.node || focus.session != raw.session {
            if focus.session != raw.session {
                counters.stale_sessions += 1;
            }
            return Err(InputReject::NotFocused);
        }
        if !focus.field_kind.accepts_text() {
            return Err(InputReject::Unsupported);
        }

        let mut out = Vec::new();
        // Release: không sinh text, không đổi preedit; modifier release vẫn đi qua đây.
        if raw.phase.is_release() {
            out.push(pass_through(&focus, &raw, effective, ""));
            counters.key_releases += 1;
            return Ok(out);
        }
        // Modifier press/repeat: không sinh text, không đụng preedit.
        if raw.key.is_modifier() {
            out.push(pass_through(&focus, &raw, effective, ""));
            counters.keys_passthrough += 1;
            return Ok(out);
        }

        let key = raw.key;
        let shift = effective.contains(Modifiers::SHIFT);
        let control = effective.contains(Modifiers::CTRL)
            || effective.contains(Modifiers::ALT)
            || effective.contains(Modifiers::META);

        // Ctrl/Alt/Meta: nhánh control, không compose; huỷ preedit (không commit phần dở).
        if control {
            if let Some(ev) = clear_preedit(ci, counters) {
                out.push(ev);
            }
            if let Some(e) = ci.engine.as_mut() {
                e.cancel();
            }
            if !key.is_known() {
                counters.unknown_keys += 1;
            }
            out.push(pass_through(
                &focus,
                &raw,
                effective,
                &output_text(key, effective),
            ));
            counters.keys_passthrough += 1;
            return Ok(out);
        }

        // Escape: huỷ preedit, passthrough ESC.
        if key.0 == KeyCode::ESC.0 {
            if let Some(ev) = clear_preedit(ci, counters) {
                out.push(ev);
            }
            if let Some(e) = ci.engine.as_mut() {
                e.cancel();
            }
            out.push(pass_through(&focus, &raw, effective, "\u{1b}"));
            counters.keys_passthrough += 1;
            return Ok(out);
        }

        // Backspace: trong preedit thì đưa cho engine; không preedit ⇒ passthrough 0x08.
        if key.0 == KeyCode::BACKSPACE.0 {
            let engine_path = ci.preedit.is_some()
                && focus.field_kind.compose()
                && ci.mode.enabled()
                && ci.engine.is_some();
            if engine_path {
                ci.preedit_keys = ci.preedit_keys.saturating_sub(1);
                let ctx = EngineContext {
                    surrounding: ci.surrounding.as_ref().map(|s| s.text.as_str()),
                    cursor: ci.surrounding.as_ref().map(|s| s.cursor).unwrap_or(0),
                    field_kind: focus.field_kind,
                    mode: ci.mode,
                };
                let update = match ci.engine.as_mut() {
                    Some(e) => e.backspace(&ctx),
                    None => EngineUpdate::Ignore,
                };
                if matches!(update, EngineUpdate::Ignore) {
                    if let Some(ev) = clear_preedit(ci, counters) {
                        out.push(ev);
                    }
                    if let Some(e) = ci.engine.as_mut() {
                        e.cancel();
                    }
                    out.push(pass_through(&focus, &raw, effective, "\u{8}"));
                    counters.keys_passthrough += 1;
                } else {
                    apply_engine_update(ci, counters, &raw, effective, update, None, &mut out);
                }
            } else {
                out.push(pass_through(&focus, &raw, effective, "\u{8}"));
                counters.keys_passthrough += 1;
            }
            return Ok(out);
        }

        // Enter/Tab/điều hướng: chốt preedit hiện có (nếu có) rồi passthrough phím gốc.
        let nav = nav_text(key).is_some();
        let boundary_key = key.0 == KeyCode::ENTER.0
            || key.0 == KeyCode::TAB.0
            || key.0 == KeyCode::DELETE.0
            || key.0 == KeyCode::INSERT.0
            || nav;
        if boundary_key {
            let had = finalize_preedit(ci, counters, &mut out);
            out.push(pass_through(
                &focus,
                &raw,
                effective,
                &output_text(key, effective),
            ));
            if had {
                counters.keys_composed += 1;
            } else {
                counters.keys_passthrough += 1;
            }
            return Ok(out);
        }

        // Ký tự in được từ keymap US (chỉ sau khi đã quyết định nhánh).
        if let Some(b) = base_ascii(key, shift) {
            let ch = char::from(b);
            if ch.is_ascii_alphanumeric() {
                let compose =
                    focus.field_kind.compose() && ci.mode.enabled() && ci.engine.is_some();
                if compose {
                    // Tự chốt khi preedit chạm trần (key hiện tại sẽ mở từ mới sau commit).
                    let chars = ci
                        .preedit
                        .as_ref()
                        .map(|p| p.text.chars().count())
                        .unwrap_or(0);
                    if ci.preedit_keys >= MAX_PREEDIT_CHARS || chars >= MAX_PREEDIT_CHARS {
                        let _ = finalize_preedit(ci, counters, &mut out);
                    }
                    ci.preedit_keys += 1;
                    let ctx = EngineContext {
                        surrounding: ci.surrounding.as_ref().map(|s| s.text.as_str()),
                        cursor: ci.surrounding.as_ref().map(|s| s.cursor).unwrap_or(0),
                        field_kind: focus.field_kind,
                        mode: ci.mode,
                    };
                    let update = match ci.engine.as_mut() {
                        Some(e) => e.push(ch, &ctx),
                        None => EngineUpdate::Ignore,
                    };
                    if matches!(update, EngineUpdate::Ignore) {
                        ci.preedit_keys = ci.preedit_keys.saturating_sub(1);
                    }
                    let fallback = ch.to_string();
                    apply_engine_update(
                        ci,
                        counters,
                        &raw,
                        effective,
                        update,
                        Some(&fallback),
                        &mut out,
                    );
                } else {
                    // Field không compose / IME tắt / không engine: raw key đi thẳng.
                    if let Some(ev) = clear_preedit(ci, counters) {
                        out.push(ev);
                    }
                    if let Some(e) = ci.engine.as_mut() {
                        e.cancel();
                    }
                    let text = ch.to_string();
                    out.push(pass_through(&focus, &raw, effective, &text));
                    counters.keys_passthrough += 1;
                }
            } else {
                // Dấu cách/punctuation: kết thúc từ đang gõ (commit) rồi passthrough ký tự.
                let started = finalize_preedit(ci, counters, &mut out);
                let text = ch.to_string();
                out.push(pass_through(&focus, &raw, effective, &text));
                if started {
                    counters.keys_composed += 1;
                } else {
                    counters.keys_passthrough += 1;
                }
            }
        } else {
            // Phím không sinh ASCII: giữ nguyên keycode, không đoán; đếm nếu mã lạ.
            if !key.is_known() {
                counters.unknown_keys += 1;
            }
            out.push(pass_through(&focus, &raw, effective, ""));
            counters.keys_passthrough += 1;
        }
        Ok(out)
    }
}

// ---------------------------------------------------------------- helper state

fn end_focus(ci: &mut ClientInput, counters: &mut InputCounters) -> Vec<InputEvent> {
    let mut out = Vec::new();
    // Đọc focus trước khi `clear_preedit` (cần session/node để phát PreeditClear), rồi mới gỡ.
    if let Some(f) = ci.focus {
        if let Some(ev) = clear_preedit(ci, counters) {
            out.push(ev);
        }
        ci.focus = None;
        if let Some(e) = ci.engine.as_mut() {
            e.cancel();
        }
        counters.blurs += 1;
        out.push(InputEvent::Blur {
            session: f.session,
            node: f.node,
        });
    }
    ci.surrounding = None;
    out
}

fn clear_preedit(ci: &mut ClientInput, counters: &mut InputCounters) -> Option<InputEvent> {
    ci.preedit.take()?;
    ci.preedit_keys = 0;
    counters.preedit_cancels += 1;
    let focus = ci.focus?;
    Some(InputEvent::PreeditClear {
        session: focus.session,
        node: focus.node,
    })
}

/// Chốt từ hiện tại qua `engine.finish()`; emit PreeditClear + Commit (một lần). Trả `true` nếu
/// có preedit để chốt.
fn finalize_preedit(
    ci: &mut ClientInput,
    counters: &mut InputCounters,
    out: &mut Vec<InputEvent>,
) -> bool {
    if ci.preedit.is_none() {
        return false;
    }
    let Some(focus) = ci.focus else {
        return false;
    };
    let final_text = ci.engine.as_mut().and_then(|e| e.finish());
    if let Some(ev) = clear_preedit(ci, counters) {
        out.push(ev);
    }
    if let Some(e) = ci.engine.as_mut() {
        e.cancel();
    }
    if let Some(text) = final_text {
        if text.is_empty() {
            // không có gì để chốt
        } else if text.len() > MAX_INPUT_TEXT_BYTES {
            counters.engine_errors += 1;
        } else {
            out.push(InputEvent::Commit {
                session: focus.session,
                node: focus.node,
                text,
            });
            counters.commits += 1;
        }
    }
    true
}

fn pass_through(focus: &FocusState, raw: &RawKey, modifiers: Modifiers, text: &str) -> InputEvent {
    InputEvent::PassThrough {
        session: focus.session,
        node: focus.node,
        key: raw.key,
        modifiers,
        phase: raw.phase,
        text: String::from(text),
    }
}

fn emit_pass(
    ci: &mut ClientInput,
    counters: &mut InputCounters,
    raw: &RawKey,
    effective: Modifiers,
    text: &str,
    out: &mut Vec<InputEvent>,
) {
    let Some(focus) = ci.focus else {
        return;
    };
    out.push(pass_through(&focus, raw, effective, text));
    counters.keys_passthrough += 1;
}

/// Áp kết quả engine vào state/preedit + event; cập nhật biên và đếm lỗi engine.
#[allow(clippy::too_many_arguments)]
fn apply_engine_update(
    ci: &mut ClientInput,
    counters: &mut InputCounters,
    raw: &RawKey,
    effective: Modifiers,
    update: EngineUpdate,
    fallback: Option<&str>,
    out: &mut Vec<InputEvent>,
) {
    let Some(focus) = ci.focus else {
        return;
    };
    match update {
        EngineUpdate::Preedit { text } => {
            if text.chars().count() > MAX_PREEDIT_CHARS || text.len() > MAX_PREEDIT_BYTES {
                counters.engine_errors += 1;
                if let Some(ev) = clear_preedit(ci, counters) {
                    out.push(ev);
                }
                if let Some(e) = ci.engine.as_mut() {
                    e.cancel();
                }
                if let Some(t) = fallback {
                    emit_pass(ci, counters, raw, effective, t, out);
                }
                return;
            }
            if text.is_empty() {
                if let Some(ev) = clear_preedit(ci, counters) {
                    out.push(ev);
                }
                return;
            }
            let cursor = text.chars().count() as u32;
            ci.preedit = Some(PreeditState { text: text.clone() });
            out.push(InputEvent::Preedit {
                session: focus.session,
                node: focus.node,
                text,
                cursor,
                mode: ci.mode,
            });
            counters.preedits += 1;
            counters.keys_composed += 1;
        }
        EngineUpdate::Commit { text } => {
            if text.len() > MAX_INPUT_TEXT_BYTES {
                counters.engine_errors += 1;
                if let Some(ev) = clear_preedit(ci, counters) {
                    out.push(ev);
                }
                if let Some(e) = ci.engine.as_mut() {
                    e.cancel();
                }
                if let Some(t) = fallback {
                    emit_pass(ci, counters, raw, effective, t, out);
                }
                return;
            }
            if let Some(ev) = clear_preedit(ci, counters) {
                out.push(ev);
            }
            out.push(InputEvent::Commit {
                session: focus.session,
                node: focus.node,
                text,
            });
            counters.commits += 1;
            counters.keys_composed += 1;
        }
        EngineUpdate::Replace { start, end, text } => {
            let valid_range = match &ci.surrounding {
                Some(s) => start <= end && (end as usize) <= s.text.chars().count(),
                None => false,
            };
            if !valid_range || text.len() > MAX_INPUT_TEXT_BYTES {
                counters.engine_errors += 1;
                if let Some(ev) = clear_preedit(ci, counters) {
                    out.push(ev);
                }
                if let Some(e) = ci.engine.as_mut() {
                    e.cancel();
                }
                if let Some(t) = fallback {
                    emit_pass(ci, counters, raw, effective, t, out);
                }
                return;
            }
            if let Some(ev) = clear_preedit(ci, counters) {
                out.push(ev);
            }
            out.push(InputEvent::Replace {
                session: focus.session,
                node: focus.node,
                start,
                end,
                text,
            });
            counters.replaces += 1;
            counters.keys_composed += 1;
        }
        EngineUpdate::Ignore => {
            if let Some(t) = fallback {
                emit_pass(ci, counters, raw, effective, t, out);
            }
        }
    }
}

// ---------------------------------------------------------------- keymap US (đầu ra ASCII/escape)

const ROW_TOP: [u8; 10] = *b"qwertyuiop";
const ROW_HOME: [u8; 9] = *b"asdfghjkl";
const ROW_BOTTOM: [u8; 7] = *b"zxcvbnm";
const SHIFTED_DIGITS: [u8; 9] = *b"!@#$%^&*(";

/// Bảng phím → ASCII (US layout; `Shift` qua `shift`; 0 dead-key/compose). Chỉ dùng **sau** khi
/// quyết định nhánh. Quy ước giống `vifast-virtio::input::key_to_ascii`: Enter `\n`, Backspace 0x08,
/// Tab `\t`, Esc 0x1b, Space `' '`.
fn base_ascii(key: KeyCode, shift: bool) -> Option<u8> {
    let code = key.0;
    if (KeyCode::Q.0..=KeyCode::P.0).contains(&code) {
        let lower = ROW_TOP[(code - KeyCode::Q.0) as usize];
        return Some(if shift { lower - 32 } else { lower });
    }
    if (KeyCode::A.0..=KeyCode::L.0).contains(&code) {
        let lower = ROW_HOME[(code - KeyCode::A.0) as usize];
        return Some(if shift { lower - 32 } else { lower });
    }
    if (KeyCode::Z.0..=KeyCode::M.0).contains(&code) {
        let lower = ROW_BOTTOM[(code - KeyCode::Z.0) as usize];
        return Some(if shift { lower - 32 } else { lower });
    }
    if (KeyCode::DIGIT_1.0..=KeyCode::DIGIT_9.0).contains(&code) {
        let index = (code - KeyCode::DIGIT_1.0) as usize;
        return Some(if shift {
            SHIFTED_DIGITS[index]
        } else {
            b'1' + index as u8
        });
    }
    match code {
        x if x == KeyCode::DIGIT_0.0 => Some(if shift { b')' } else { b'0' }),
        x if x == KeyCode::SPACE.0 => Some(b' '),
        x if x == KeyCode::ENTER.0 => Some(b'\n'),
        x if x == KeyCode::BACKSPACE.0 => Some(0x08),
        x if x == KeyCode::TAB.0 => Some(b'\t'),
        x if x == KeyCode::ESC.0 => Some(0x1b),
        x if x == KeyCode::MINUS.0 => Some(if shift { b'_' } else { b'-' }),
        x if x == KeyCode::EQUAL.0 => Some(if shift { b'+' } else { b'=' }),
        x if x == KeyCode::LEFTBRACE.0 => Some(if shift { b'{' } else { b'[' }),
        x if x == KeyCode::RIGHTBRACE.0 => Some(if shift { b'}' } else { b']' }),
        x if x == KeyCode::SEMICOLON.0 => Some(if shift { b':' } else { b';' }),
        x if x == KeyCode::APOSTROPHE.0 => Some(if shift { b'"' } else { b'\'' }),
        x if x == KeyCode::GRAVE.0 => Some(if shift { b'~' } else { b'`' }),
        x if x == KeyCode::BACKSLASH.0 => Some(if shift { b'|' } else { b'\\' }),
        x if x == KeyCode::COMMA.0 => Some(if shift { b'<' } else { b',' }),
        x if x == KeyCode::DOT.0 => Some(if shift { b'>' } else { b'.' }),
        x if x == KeyCode::SLASH.0 => Some(if shift { b'?' } else { b'/' }),
        _ => None,
    }
}

/// Chuỗi escape cho phím điều hướng (VT100/xterm); `None` nếu không phải phím điều hướng.
fn nav_text(key: KeyCode) -> Option<&'static str> {
    let code = key.0;
    if code == KeyCode::UP.0 {
        Some("\u{1b}[A")
    } else if code == KeyCode::DOWN.0 {
        Some("\u{1b}[B")
    } else if code == KeyCode::RIGHT.0 {
        Some("\u{1b}[C")
    } else if code == KeyCode::LEFT.0 {
        Some("\u{1b}[D")
    } else if code == KeyCode::HOME.0 {
        Some("\u{1b}[H")
    } else if code == KeyCode::END.0 {
        Some("\u{1b}[F")
    } else if code == KeyCode::PAGEUP.0 {
        Some("\u{1b}[5~")
    } else if code == KeyCode::PAGEDOWN.0 {
        Some("\u{1b}[6~")
    } else if code == KeyCode::DELETE.0 {
        Some("\u{1b}[3~")
    } else if code == KeyCode::INSERT.0 {
        Some("\u{1b}[2~")
    } else {
        None
    }
}

/// Text đầu ra của nhánh control (Ctrl+chữ ⇒ byte điều khiển; Alt/Meta+ký tự ⇒ ESC + ký tự).
fn control_text(key: KeyCode, mods: Modifiers) -> String {
    let mut s = String::new();
    if mods.contains(Modifiers::CTRL) {
        if let Some(b) = base_ascii(key, false) {
            if b.is_ascii_lowercase() {
                s.push(char::from(b - b'a' + 1));
            } else if b >= 0x20 || b == b'\n' || b == b'\t' || b == 0x1b || b == 0x08 {
                s.push(char::from(b));
            }
        }
        return s;
    }
    if mods.contains(Modifiers::ALT) || mods.contains(Modifiers::META) {
        if let Some(b) = base_ascii(key, mods.contains(Modifiers::SHIFT)) {
            s.push('\u{1b}');
            s.push(char::from(b));
        } else if let Some(t) = nav_text(key) {
            s.push_str(t);
        }
    }
    s
}

/// Chuyển ASCII/escape ở **đầu ra** nhánh non-compose. Không gọi cho phím sẽ feed engine.
fn output_text(key: KeyCode, mods: Modifiers) -> String {
    if mods.contains(Modifiers::CTRL)
        || mods.contains(Modifiers::ALT)
        || mods.contains(Modifiers::META)
    {
        return control_text(key, mods);
    }
    if let Some(t) = nav_text(key) {
        return String::from(t);
    }
    base_ascii(key, mods.contains(Modifiers::SHIFT))
        .map(|b| String::from(char::from(b)))
        .unwrap_or_default()
}

// ---------------------------------------------------------------- Gateway glue (KT-879)

impl<B: crate::gateway::AppBackend> crate::gateway::Gateway<B> {
    /// **`KT-879`** — Focus có state: xác thực node, lấy `FieldKind` từ metadata gateway, cấp
    /// session mới và phát `InputEvent::{Blur,PreeditClear?,Focus}` + `Ack`. Thành công: phi ghi,
    /// không audit, không đổi `seq` (không vào EventLog).
    pub(crate) fn handle_focus(
        &mut self,
        client: ClientId,
        actor: Actor,
        action_id: ActionId,
        node: NodeId,
        out: &mut Vec<Delivery>,
    ) {
        if self.tree.get(node).is_none() {
            self.reject(
                client,
                actor,
                action_id,
                Some(node),
                "focus",
                RejectReason::UnknownNode,
                "unknown_node",
                out,
            );
            return;
        }
        let kind = self.input.field_kind_for(&self.tree, node);
        let events = self.input.set_focus(client, node, kind);
        self.route_input_events_to_apps(&events);
        self.emit_input(client, events, out);
        self.ack_and_dedupe(client, actor, action_id, out);
    }

    /// **`KT-879`** — xử lý `Action::Input`: Blur/ToggleIme/Surrounding (phi ghi) và RawKey
    /// (cần writer lease + rate; hàng đợi có biên; commit/replace audit theo loại, **không** nội
    /// dung; preedit không audit/seq/cây).
    pub(crate) fn handle_input(
        &mut self,
        client: ClientId,
        actor: Actor,
        action_id: ActionId,
        ia: &InputAction,
        out: &mut Vec<Delivery>,
    ) {
        match ia {
            InputAction::Blur => {
                let events = self.input.blur(client);
                self.route_input_events_to_apps(&events);
                self.emit_input(client, events, out);
                self.ack_and_dedupe(client, actor, action_id, out);
            }
            InputAction::ToggleIme { mode } => {
                let events = self.input.toggle(client, *mode);
                self.emit_input(client, events, out);
                self.ack_and_dedupe(client, actor, action_id, out);
            }
            InputAction::Surrounding(s) => match self.input.set_surrounding(client, s) {
                Ok(()) => self.ack_and_dedupe(client, actor, action_id, out),
                Err(rej) => self.reject_input(
                    client,
                    actor,
                    action_id,
                    Some(s.node),
                    "input_surrounding",
                    rej,
                    out,
                ),
            },
            InputAction::RawKey(k) => {
                // **`KT-866`** — audit read-only ⇒ từ chối RawKey trước khi đẩy hàng đợi/engine
                // (không commit/không Ack; Blur/Toggle/Surrounding phi ghi vẫn được).
                if !self.policy.write_allowed() {
                    self.reject(
                        client,
                        actor,
                        action_id,
                        Some(k.node),
                        "input_raw_key",
                        RejectReason::Forbidden,
                        "audit_read_only",
                        out,
                    );
                    return;
                }
                // RawKey có thể dẫn tới commit đổi dữ liệu ⇒ cần writer lease (Local cũng vậy).
                if self.lease.map(|(c, _)| c) != Some(client) {
                    self.input.note_rejected_key();
                    self.reject(
                        client,
                        actor,
                        action_id,
                        Some(k.node),
                        "input_raw_key",
                        RejectReason::NoWriteLease,
                        "no_write_lease",
                        out,
                    );
                    return;
                }
                if !self.policy.check_rate(actor, self.now_tick) {
                    self.input.note_rejected_key();
                    self.reject(
                        client,
                        actor,
                        action_id,
                        Some(k.node),
                        "input_raw_key",
                        RejectReason::RateLimited,
                        "rate_limited",
                        out,
                    );
                    return;
                }
                if let Err(rej) = self.input.push_key(client, k.clone()) {
                    self.reject_input(
                        client,
                        actor,
                        action_id,
                        Some(k.node),
                        "input_raw_key",
                        rej,
                        out,
                    );
                    return;
                }
                let results = self.input.process_queued(client);
                for r in results {
                    match r {
                        Ok(events) => {
                            // **`KT-866`** — audit commit/replace phải bền trước khi phát event/Ack;
                            // lỗi sink ⇒ Rejected, không phát Commit/Replace của lượt này.
                            let mut audited = true;
                            for ev in &events {
                                let (summary, node) = match ev {
                                    InputEvent::Commit { node, .. } => ("input_commit", *node),
                                    InputEvent::Replace { node, .. } => ("input_replace", *node),
                                    _ => continue,
                                };
                                if !self.record_input_audit(client, actor, action_id, node, summary)
                                {
                                    audited = false;
                                    break;
                                }
                            }
                            if !audited {
                                self.reject(
                                    client,
                                    actor,
                                    action_id,
                                    Some(k.node),
                                    "input_raw_key",
                                    RejectReason::Forbidden,
                                    "audit_read_only",
                                    out,
                                );
                                return;
                            }
                            self.route_input_events_to_apps(&events);
                            for ev in events {
                                out.push(Delivery {
                                    client,
                                    event: Event::Input(ev),
                                });
                            }
                        }
                        Err(rej) => {
                            self.reject_input(
                                client,
                                actor,
                                action_id,
                                Some(k.node),
                                "input_raw_key",
                                rej,
                                out,
                            );
                            return;
                        }
                    }
                }
                self.ack_and_dedupe(client, actor, action_id, out);
            }
        }
    }

    fn emit_input(&self, client: ClientId, events: Vec<InputEvent>, out: &mut Vec<Delivery>) {
        for ev in events {
            out.push(Delivery {
                client,
                event: Event::Input(ev),
            });
        }
    }

    /// Audit commit/replace theo **loại** hành động — không bao giờ ghi text/preedit/keys.
    fn record_input_audit(
        &mut self,
        client: ClientId,
        actor: Actor,
        action_id: ActionId,
        node: NodeId,
        summary: &'static str,
    ) -> bool {
        self.policy
            .record_audit(AuditEntry {
                seq: self.seq,
                tick: self.now_tick,
                client,
                actor,
                action_id,
                node: Some(node),
                summary: String::from(summary),
                outcome: AuditOutcome::Allowed,
            })
            .is_ok()
    }

    #[allow(clippy::too_many_arguments)]
    fn reject_input(
        &mut self,
        client: ClientId,
        actor: Actor,
        action_id: ActionId,
        node: Option<NodeId>,
        summary: &str,
        rej: InputReject,
        out: &mut Vec<Delivery>,
    ) {
        let (reason, code) = match rej {
            InputReject::NotFocused => (RejectReason::NotFocused, "input_not_focused"),
            InputReject::StaleSession => (RejectReason::NotFocused, "input_stale_session"),
            InputReject::Unsupported => (RejectReason::Unsupported, "input_unsupported"),
            InputReject::QueueFull => (RejectReason::InputOverflow, "input_queue_full"),
            InputReject::BadSurrounding(c) => (RejectReason::Input(String::from(c)), c),
        };
        self.reject(client, actor, action_id, node, summary, reason, code, out);
    }

    fn ack_and_dedupe(
        &mut self,
        client: ClientId,
        actor: Actor,
        action_id: ActionId,
        out: &mut Vec<Delivery>,
    ) {
        let ack = Event::Ack {
            action_id,
            seq: self.seq,
        };
        self.remember_dedupe(client, actor, action_id, ack.clone());
        out.push(Delivery { client, event: ack });
    }

    /// Reconciler: gỡ focus/preedit nếu node focus đã bị xoá khỏi cây (blur không commit).
    pub(crate) fn reconcile_input(&mut self, out: &mut Vec<Delivery>) {
        let events = self.input.reconcile(&self.tree);
        for (client, ev) in events {
            self.route_input_events_to_apps(core::slice::from_ref(&ev));
            out.push(Delivery {
                client,
                event: Event::Input(ev),
            });
        }
    }
}
