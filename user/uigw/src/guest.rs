// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-863`** — `GuestDesktop`: bọc `Gateway<DesktopBackend>`, lease/confirm, COBS serial,
//! fast-path terminal/resize. Authority Policy/Audit/Confirm nằm trong `vifast-gateway-core`.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

use vifast_gateway_core::store::TreeStore;
use vifast_gateway_core::{
    AuditEntry, AuditOutcome, AuthError, BackendTextOutcome, Delivery, Gateway, Policy, TokenGrant,
    TokenProfile, TOKEN_ENTROPY_BYTES,
};
use vifast_ui_proto::{
    decode_envelope, encode_event_into, encode_upsert_into, frame, Action, ActionId, Actor,
    ClientId, Envelope, Event, Node, NodeId, SessionOp,
};

use crate::backend::{DesktopBackend, PENDING_RESIZE_MAX};
use crate::editor::{Clip, Editor};
use crate::files_fs::DesktopFs;
use crate::text::{format_size, MAX_TEXT};
use crate::ws_guest;

#[derive(Clone, Debug)]
pub struct PendingConfirm {
    pub ticket: u64,
    pub node: Option<NodeId>,
    pub summary: String,
}

#[derive(Clone, Debug, Default)]
pub struct FeedResult {
    pub changed: bool,
    pub text: Vec<u8>,
    pub frames_ok: usize,
    pub frames_bad: usize,
}

/// Guest gateway wrapper dùng bởi `termsrv` desktop.
pub struct GuestDesktop {
    pub gw: Gateway<DesktopBackend>,
    local_client: ClientId,
    remote_client: ClientId,
    next_action_id: ActionId,
    pub(crate) pending: Option<PendingConfirm>,
    /// Khung COBS nối tiếp chờ ghi ra serial — **một** bộ đệm tái dùng (capacity giữ lại khi clear).
    out: Vec<u8>,
    /// Bộ đệm payload tái dùng cho fast path terminal (không `encode_event`/clone).
    payload_buf: Vec<u8>,
    frame_buf: Vec<u8>,
    frame_open: bool,
    frame_overflow: bool,
    /// **`KT-842`** — Editor buffer cố định (`EDITOR_MAX`, cấp 1 lần) + trạng thái.
    pub(crate) editor: Editor,
    /// **`KT-842`** — Clipboard nội bộ (`CLIP_MAX`) + độ dài.
    pub(crate) clip: Clip,
    /// **`KT-843`** (`DM-06`) — thế hệ Files đã xử lý (khởi tạo từ backend sau `init`); chỉ
    /// refresh cây Gateway khi `generation()` đổi. `None` = backend không có watcher.
    pub(crate) files_gen_last: Option<u64>,
    /// **`KT-846b`** — WS server trực tiếp trong guest (`/ws`): 3 slot kết nối + bộ đệm cố định
    /// cấp một lần (`Box`, không phình `GuestDesktop` trên stack).
    pub(crate) ws: Option<Box<ws_guest::WsHub>>,
}

impl GuestDesktop {
    pub fn new() -> Self {
        Self::with_backend(DesktopBackend::new())
    }

    /// KT-835: dựng desktop với Files thật (backend được cắm trước `Gateway::new` để
    /// `AppBackend::init` liệt kê `/` — sau KT-831 không còn `tree_mut()` mở).
    pub fn new_with_files(files: Box<dyn DesktopFs>) -> Self {
        Self::with_backend(DesktopBackend::with_files(files))
    }

    /// **`KT-873`** — như [`Self::new_with_files`] nhưng **chưa** dựng app Elm
    /// (`Files`/`Processes`/`Text`/Editor): dùng cho `Desktop::init` (stack 7 trang sát đáy);
    /// caller gọi [`Self::boot_elm`] sau khi khung init trả về. Chỉ khi đó cây mới có 4 cửa sổ.
    pub fn new_with_files_lazy(files: Box<dyn DesktopFs>) -> Self {
        Self::with_backend_lazy(DesktopBackend::with_files(files))
    }

    /// **compat `app-rig-kt872`** — giữ id cây cũ (app root=10; xem `DesktopBackend::set_legacy_ids`).
    pub fn set_legacy_ids(&mut self, on: bool) {
        self.gw.backend_mut().set_legacy_ids(on);
    }

    /// **`KT-873`** — như [`Self::new`] nhưng chưa dựng Elm (xem [`Self::new_with_files_lazy`]).
    pub fn new_lazy() -> Self {
        Self::with_backend_lazy(DesktopBackend::new())
    }

    fn with_backend(backend: DesktopBackend) -> Self {
        let mut s = Self::with_backend_lazy(backend);
        s.boot_elm();
        s
    }

    fn with_backend_lazy(backend: DesktopBackend) -> Self {
        let mut gw = Gateway::new(backend, "ViFastOs Desktop", 150, Policy::new(120));
        // KT-831: ảnh desktop chạy bump heap 64 KiB — cửa sổ reconnect đủ ngắn (8).
        gw.set_event_log_cap(8);
        // **`KT-880b`** — engine ViFastKey vendored cắm vào port `ImeEngine` của gateway: Web
        // (client ngoài cây) gửi raw key → guest compose (preedit/commit/replace); native dùng
        // `ImeService` riêng (`desktop_ime.rs`), không đôi state (không client nào đi cả hai đường).
        gw.set_ime_engine(Box::new(crate::ime::ViFastKeyEngine));
        // Local đọc thẳng cây gateway (native mirror) ⇒ không cần clone event cho Local.
        gw.set_suppress_local_events(true);
        let (local_client, local_hello) = gw.connect(Actor::Local);
        let (remote_client, remote_hello) = gw.connect(Actor::Agent(1));
        let mut s = Self {
            gw,
            local_client,
            remote_client,
            next_action_id: 1,
            pending: None,
            out: Vec::new(),
            payload_buf: Vec::new(),
            frame_buf: Vec::new(),
            frame_open: false,
            frame_overflow: false,
            editor: Editor::new(),
            clip: Clip::new(),
            files_gen_last: None,
            // **`KT-846b`** — cấp trễ ở lần `ws_alloc` đầu (boot desktop không tốn heap/stack WS).
            ws: None,
        };
        // local attach
        let _ = local_hello;
        let local_attach = Envelope {
            action_id: s.next_action_id,
            expected_version: None,
            // Local đọc thẳng cây nên attach bằng empty-delta (không tạo Snapshot thừa).
            action: Action::Session(SessionOp::Attach {
                last_seq: Some(s.gw.seq()),
            }),
        };
        s.next_action_id += 1;
        let _ = s.gw.handle_envelope(s.local_client, local_attach);

        // remote attach + emit hello/snapshot to serial
        s.capture_delivery(remote_hello, None);
        let remote_attach = Envelope {
            action_id: s.next_action_id,
            expected_version: None,
            action: Action::Session(SessionOp::Attach { last_seq: None }),
        };
        s.next_action_id += 1;
        let ds = s.gw.handle_envelope(s.remote_client, remote_attach);
        s.capture_deliveries(ds, None);
        s.files_gen_last = s.gw.backend_mut().files_generation();
        s
    }

    pub fn nodes(&self) -> Vec<Node> {
        self.gw.tree().snapshot()
    }

    /// **`KT-840`** — cây hiện tại **mượn** (0 clone/0 cấp phát) cho renderer thường trú guest.
    pub fn tree(&self) -> &TreeStore {
        self.gw.tree()
    }

    /// `seq` hiện tại của Gateway (evidence/marker `[UIGW]`).
    pub fn seq(&self) -> u64 {
        self.gw.seq()
    }

    /// Actor đang giữ writer lease (dạng ngắn cho marker serial).
    pub fn lease_kind(&self) -> &'static str {
        match self.gw.lease_holder() {
            None => "none",
            Some((_, Actor::Local)) => "local",
            Some((_, Actor::Agent(_))) => "agent",
            Some((_, Actor::Remote(_))) => "remote",
            // **`KT-870`** — app không giữ lease (không phải client); nhánh exhaustive.
            Some((_, Actor::App(_))) => "app",
        }
    }

    /// Số bản ghi audit hiện có trong guest authority (evidence/marker `[UIGW]`).
    pub fn audit_len(&self) -> usize {
        self.gw.policy().audit_log().len()
    }

    /// Đọc trực tiếp AuditLog của guest authority (marker/trace; KT-742 sẽ ghi bền).
    pub fn audit_log(&self) -> &[AuditEntry] {
        self.gw.policy().audit_log()
    }

    /// **`KT-866`** — chuyển gateway sang read-only khi audit không mở được (Tamper/không map).
    pub fn set_audit_read_only(&mut self, reason: &'static str) {
        self.gw.set_audit_read_only(reason);
    }

    /// **`KT-866`** — lý do read-only hiện tại (`None` = audit bền–nguyên vẹn).
    pub fn audit_read_only(&self) -> Option<&'static str> {
        self.gw.audit_read_only()
    }

    pub fn pending_confirm(&self) -> Option<&PendingConfirm> {
        // **`KT-866`** (`D-08`) — chỉ coi là đang chờ nếu gateway vẫn còn phiếu (quá TTL/bị huỷ
        // khi requester rời/thu hồi lease ⇒ gateway đã xoá + audit; UI không được hiện phiếu ma).
        self.pending
            .as_ref()
            .filter(|p| self.gw.has_pending_confirm(p.ticket))
    }
    pub fn take_pending_node(&self) -> Option<NodeId> {
        self.pending_confirm().and_then(|p| p.node)
    }
    pub fn clear_pending(&mut self) {
        self.pending = None;
    }

    pub fn has_out(&self) -> bool {
        !self.out.is_empty()
    }

    /// Lấy toàn bộ khung (chuỗi COBS nối tiếp) — dùng cho test; termsrv dùng [`flush_out`].
    pub fn drain_out(&mut self) -> Vec<u8> {
        core::mem::take(&mut self.out)
    }

    /// **KT-831** — ghi toàn bộ khung đang chờ qua `sink` rồi `clear()` (giữ capacity, 0 cấp phát
    /// mỗi lần flush).
    pub fn flush_out(&mut self, sink: impl FnOnce(&[u8])) {
        if !self.out.is_empty() {
            sink(&self.out);
            self.out.clear();
        }
    }

    pub(crate) fn capture_delivery(&mut self, d: Delivery, origin_node: Option<NodeId>) {
        let ws_slot = self
            .ws
            .as_ref()
            .and_then(|hub| hub.slot_of_client(d.client));
        if d.client == self.remote_client || ws_slot.is_some() {
            // **`KT-846b`** — tái dùng MỘT bộ đệm cho mọi Delivery ra serial/WS (bump heap 64 KiB).
            self.payload_buf.clear();
            encode_event_into(&d.event, &mut self.payload_buf);
            if d.client == self.remote_client {
                self.out.push(0x00);
                frame::encode_into(&self.payload_buf, &mut self.out);
            } else if let Some(slot) = ws_slot {
                if let Some(hub) = self.ws.as_mut() {
                    ws_guest::push_event(hub, slot, &self.payload_buf);
                }
            }
        }
        match &d.event {
            Event::ConfirmRequest {
                ticket, summary, ..
            } => {
                self.pending = Some(PendingConfirm {
                    ticket: *ticket,
                    node: origin_node.or_else(|| self.pending.as_ref().and_then(|p| p.node)),
                    summary: summary.clone(),
                });
            }
            Event::Ack { .. } => {
                // A confirm approve/reject ack to local is fine; pending cleared by explicit methods.
            }
            _ => {}
        }
    }

    pub(crate) fn capture_deliveries(&mut self, ds: Vec<Delivery>, origin_node: Option<NodeId>) {
        for d in ds {
            self.capture_delivery(d, origin_node);
        }
    }

    /// **`KT-872`** — đưa delivery của **app bridge** (`Register`/`Patch`/`Close`/timeout — do
    /// `Gateway::app_*` trả về, actor `Actor::App`) vào **cùng** đường `capture_deliveries` như
    /// request của client: WS nhận `Event` (Upsert/Remove/Rejected…), serial nhận khung COBS;
    /// Local đọc thẳng cây (suppress) và native vẽ lại từ cây gateway. Không đổi policy/audit.
    pub fn deliver_app(&mut self, ds: Vec<Delivery>) {
        self.capture_deliveries(ds, None);
    }

    pub fn push_snapshot_to_remote(&mut self) {
        let nodes = self.gw.tree().snapshot();
        let root = self.gw.tree().root();
        let ev = Event::Snapshot {
            seq: self.gw.seq(),
            root,
            nodes,
        };
        self.payload_buf.clear();
        encode_event_into(&ev, &mut self.payload_buf);
        self.push_frame_buf();
    }

    /// Ghép `payload_buf` (đã encode_event_into) thành khung COBS vào `out` — tái dùng bộ đệm.
    fn push_frame_buf(&mut self) {
        self.out.push(0x00);
        frame::encode_into(&self.payload_buf, &mut self.out);
    }

    fn next_action(&mut self) -> ActionId {
        let id = self.next_action_id;
        self.next_action_id += 1;
        id
    }

    pub(crate) fn send_local_action(&mut self, action: Action, origin_node: Option<NodeId>) {
        if action.is_write() {
            self.ensure_local_lease();
        }
        let env = Envelope {
            action_id: self.next_action(),
            expected_version: None,
            action,
        };
        let ds = self.gw.handle_envelope(self.local_client, env);
        self.capture_deliveries(ds, origin_node);
    }

    /// **`KT-866`** — action ghi của Local qua **cùng** cổng `Gateway::handle_envelope` (lease →
    /// policy → backend → audit), trả `true` ⇔ gateway đã ghi audit `Allowed` cho action này.
    /// Read-only/lỗi sink ⇒ `false` (fail-closed; không coi là đã lưu).
    pub(crate) fn send_local_write(&mut self, action: Action, origin_node: Option<NodeId>) -> bool {
        if action.is_write() {
            self.ensure_local_lease();
        }
        let action_id = self.next_action();
        let env = Envelope {
            action_id,
            expected_version: None,
            action,
        };
        let before = self.gw.policy().audit_log().len();
        let ds = self.gw.handle_envelope(self.local_client, env);
        self.capture_deliveries(ds, origin_node);
        self.gw
            .policy()
            .audit_log()
            .get(before..)
            .is_some_and(|entries| {
                entries
                    .iter()
                    .any(|e| e.action_id == action_id && matches!(e.outcome, AuditOutcome::Allowed))
            })
    }

    /// **KT-831** — Local (bàn phím vật lý) phải xin lease trước khi ghi; `RequestWrite` của
    /// `Actor::Local` được phép giành lại lease từ Agent/Remote (kill switch chống chiếm phiên).
    pub fn ensure_local_lease(&mut self) {
        if self.gw.lease_holder().map(|(c, _)| c) == Some(self.local_client) {
            return;
        }
        let env = Envelope {
            action_id: self.next_action(),
            expected_version: None,
            action: Action::Session(SessionOp::RequestWrite),
        };
        let ds = self.gw.handle_envelope(self.local_client, env);
        self.capture_deliveries(ds, None);
    }

    pub(crate) fn send_remote_envelope(&mut self, env: Envelope) {
        let origin_node = match &env.action {
            Action::Invoke { node, .. }
            | Action::SetValue { node, .. }
            | Action::Focus { node }
            | Action::Key { node, .. } => Some(*node),
            // **`KT-879`** — input/IME: nguồn chưa nối (KT-880); giữ node để chẩn đoán delivery.
            Action::Input(ia) => ia.node(),
            Action::Resize { .. } | Action::Session(_) => None,
        };
        let ds = self.gw.handle_envelope(self.remote_client, env);
        self.capture_deliveries(ds, origin_node);
    }

    /// **`KT-880b`** — ghi giá trị `TextField` node qua đúng cổng gateway (local write
    /// `SetValue`: lease → policy → backend → audit `Allowed` → Upsert tới client khác). Dùng
    /// cho commit/Backspace/ASCII của IME native trên `TextField`; `false` ⇔ node không phải
    /// `TextField` hoặc gateway từ chối (giữ giá trị cũ).
    pub fn set_text_field_value(&mut self, node: NodeId, value: &str) -> bool {
        let is_field = self
            .gw
            .tree()
            .get(node)
            .map(|n| n.role == vifast_ui_proto::Role::TextField)
            .unwrap_or(false);
        if !is_field {
            return false;
        }
        self.send_local_write(
            Action::SetValue {
                node,
                value: vifast_ui_proto::Value::Text(String::from(value)),
            },
            Some(node),
        )
    }

    /// Cập nhật text terminal trong cây qua action local.
    pub fn sync_terminal_text(&mut self, text: &str) {
        let terminal = self.gw.backend().terminal_id();
        if terminal == 0 {
            return;
        }
        // Giữ đúng trần `MAX_TEXT` của DesktopBackend (node terminal ≤ 256 B) — node text
        // là phần tốn heap nhất mỗi lần Upsert.
        let start = text.len().saturating_sub(MAX_TEXT);
        let tail = text.get(start..).unwrap_or("");
        // Fast path guest: không clone Node, không Delivery/Vec — mã hoá thẳng từ cây vào bộ
        // đệm tái dùng (heap bump 64 KiB). Có client khác ⇒ rơi về đường chung.
        match self.gw.apply_backend_text_single_target(
            terminal,
            tail,
            Some(self.local_client),
            self.remote_client,
        ) {
            BackendTextOutcome::Changed(seq) => {
                self.payload_buf.clear();
                if let Some(node) = self.gw.tree().get(terminal) {
                    encode_upsert_into(seq, node, &mut self.payload_buf);
                    self.out.push(0x00);
                    frame::encode_into(&self.payload_buf, &mut self.out);
                }
            }
            BackendTextOutcome::Unchanged => {}
            BackendTextOutcome::NotSingleTarget => {
                let ds = self
                    .gw
                    .apply_backend_text_ex(terminal, tail, Some(self.local_client));
                self.capture_deliveries(ds, None);
            }
        }
    }

    /// **KT-831** — tiến đồng hồ gateway (`now_tick`, 10 Hz từ `SYS_CLOCK_READ`).
    /// Hết TTL ⇒ gateway thu hồi writer lease và trả `Lease` event để đẩy ra serial.
    pub fn tick(&mut self, now_tick: u64) {
        let ds = self.gw.tick(now_tick);
        self.capture_deliveries(ds, None);
        // **`KT-865`** — token hết hạn đã `disconnect` ở gateway ⇒ đóng slot WS tương ứng.
        self.sweep_ws_clients();
    }

    /// **`KT-865`** — Local mint token (pairing): `fill` lấy 32 B từ RNG guest (Desktop nối
    /// `termsrv_rng`); trả `false` ⇒ fail-closed, audit `Rejected("pair_denied")`. Chỉ `Local`
    /// (client nội bộ) gọi được; audit đi qua Policy KT-866 (lỗi ⇒ không cấp token).
    pub fn pair_mint<F>(
        &mut self,
        profile: TokenProfile,
        ttl_ticks: u64,
        fill: F,
    ) -> Result<TokenGrant, AuthError>
    where
        F: FnOnce(&mut [u8; TOKEN_ENTROPY_BYTES]) -> bool,
    {
        self.gw
            .pair_mint(self.local_client, profile, ttl_ticks, fill)
    }

    /// **`KT-865`** — Local thu hồi token: đóng mọi WS của actor, nhả lease/huỷ Confirm, audit
    /// `pair revoke` + `token_revoke`. Trả `Ok(audited)`: audit lỗi ⇒ `Ok(false)` và policy
    /// read-only nhưng token vẫn bị thu hồi (an toàn hơn).
    pub fn pair_revoke(&mut self, token_id: u64) -> Result<bool, AuthError> {
        let rev = self.gw.pair_revoke(self.local_client, token_id)?;
        let audited = rev.audited;
        self.capture_deliveries(rev.deliveries, None);
        self.sweep_ws_clients();
        Ok(audited)
    }

    /// Số token đang sống (Local/UI/chẩn đoán).
    pub fn token_count(&self) -> usize {
        self.gw.token_count()
    }

    /// Id token đang sống (Local thu hồi tất cả).
    pub fn token_ids(&self) -> Vec<u64> {
        self.gw.token_ids()
    }

    pub fn set_terminal_text(&mut self, text: &str) {
        self.sync_terminal_text(text);
    }

    /// **`KT-841b`** — lấy yêu cầu `Resize` đã qua lease/policy/biên (chờ `termsrv` áp dụng).
    pub fn take_pending_resize(&mut self) -> Option<(u32, u32)> {
        let b = self.gw.backend_mut();
        if b.pending_resize_len == 0 {
            return None;
        }
        let head = usize::from(b.pending_resize_head);
        let item = b.pending_resize[head];
        b.pending_resize_head = ((head + 1) % PENDING_RESIZE_MAX) as u8;
        b.pending_resize_len -= 1;
        Some(item)
    }

    /// **`KT-899`** — byte lệnh `Invoke run` Web/Agent đã qua gateway, chờ `termsrv` bơm vào
    /// shell (`TermSrv::push_input`). Trả slice mượn; caller copy ra rồi gọi
    /// [`Self::consume_terminal_run`] đúng số byte đã nhận.
    pub fn pending_terminal_run(&self) -> &[u8] {
        self.gw.backend().pending_run()
    }

    /// **`KT-899`** — bỏ `n` byte đầu lệnh `run` đã bơm vào shell khỏi hàng đợi gateway.
    pub fn consume_terminal_run(&mut self, n: usize) {
        self.gw.backend_mut().consume_run(n);
    }

    /// **`KT-841b`** — `termsrv` đã gọi `TermSrv::resize`; nếu `status == 0` cập nhật nút
    /// `Label "size"` bằng fast path 1 client đích (tái dùng `String` capacity 16, 0 clone
    /// `Node`/0 `Delivery`) và phát `Upsert` cho remote. `status != 0` ⇒ không đổi cây.
    pub fn finish_resize(&mut self, cols: u32, rows: u32, status: u32) -> bool {
        if status != 0 {
            return false;
        }
        let size_node = self.gw.backend().size_node_id();
        if size_node == 0 {
            return false;
        }
        let mut buf = [0u8; 24];
        let text = format_size(&mut buf, cols, rows);
        match self.gw.apply_backend_text_single_target(
            size_node,
            text,
            Some(self.local_client),
            self.remote_client,
        ) {
            BackendTextOutcome::Changed(seq) => {
                let mut payload = core::mem::take(&mut self.payload_buf);
                payload.clear();
                if let Some(node) = self.gw.tree().get(size_node) {
                    encode_upsert_into(seq, node, &mut payload);
                    self.out.push(0x00);
                    frame::encode_into(&payload, &mut self.out);
                }
                self.payload_buf = payload;
                true
            }
            BackendTextOutcome::Unchanged => true,
            BackendTextOutcome::NotSingleTarget => {
                let ds = self
                    .gw
                    .apply_backend_text_ex(size_node, text, Some(self.local_client));
                self.capture_deliveries(ds, None);
                true
            }
        }
    }

    /// **`KT-841b`** — xử lý `Action::Resize` từ remote: gọi `Gateway::handle_resize` (0 cấp
    /// phát trên đường thành công) rồi mã hoá `Event` trả về thẳng vào `out` tái dùng.
    fn handle_remote_resize(
        &mut self,
        action_id: ActionId,
        expected_version: Option<u64>,
        cols: u32,
        rows: u32,
    ) {
        let Some(event) =
            self.gw
                .handle_resize(self.remote_client, action_id, expected_version, cols, rows)
        else {
            return;
        };
        let mut payload = core::mem::take(&mut self.payload_buf);
        payload.clear();
        encode_event_into(&event, &mut payload);
        self.out.push(0x00);
        frame::encode_into(&payload, &mut self.out);
        self.payload_buf = payload;
    }

    pub fn confirm_approve(&mut self) {
        let Some(p) = self.pending.take() else {
            return;
        };
        if !self.gw.has_pending_confirm(p.ticket) {
            return;
        }
        let action = Action::Session(SessionOp::Confirm {
            ticket: p.ticket,
            approve: true,
        });
        self.send_local_action(action, p.node);
    }

    pub fn confirm_reject(&mut self) {
        let Some(p) = self.pending.take() else {
            return;
        };
        if !self.gw.has_pending_confirm(p.ticket) {
            return;
        }
        let action = Action::Session(SessionOp::Confirm {
            ticket: p.ticket,
            approve: false,
        });
        self.send_local_action(action, p.node);
    }

    /// Feed raw serial bytes. Returns plain text bytes to forward to shell.
    ///
    /// **`KT-841b`** — giải COBS vào `decode_buf` tái dùng (0 `Vec` mỗi khung) và tách
    /// `Action::Resize` sang đường nóng `handle_remote_resize` (0 `Vec<Delivery>`/0 cấp phát).
    pub fn feed_serial(&mut self, bytes: &[u8]) -> FeedResult {
        let mut res = FeedResult::default();
        for &b in bytes {
            if b == 0 {
                if self.frame_open {
                    if self.frame_overflow {
                        res.frames_bad += 1;
                    } else if !self.frame_buf.is_empty() {
                        // **`KT-841b`** — giải COBS tại chỗ (0 cấp phát; không cần `Vec` thứ hai).
                        let mut fb = core::mem::take(&mut self.frame_buf);
                        if frame::decode_in_place(&mut fb).is_ok() {
                            match decode_envelope(&fb) {
                                Ok(env) => {
                                    let resize = match &env.action {
                                        Action::Resize { cols, rows } => Some((*cols, *rows)),
                                        _ => None,
                                    };
                                    if let Some((cols, rows)) = resize {
                                        self.handle_remote_resize(
                                            env.action_id,
                                            env.expected_version,
                                            cols,
                                            rows,
                                        );
                                    } else {
                                        self.send_remote_envelope(env);
                                    }
                                    res.frames_ok += 1;
                                    res.changed = true;
                                }
                                Err(_) => {
                                    res.frames_bad += 1;
                                }
                            }
                        } else {
                            res.frames_bad += 1;
                        }
                        fb.clear();
                        self.frame_buf = fb;
                    }
                    self.frame_buf.clear();
                    self.frame_open = false;
                    self.frame_overflow = false;
                } else {
                    self.frame_open = true;
                    self.frame_buf.clear();
                    self.frame_overflow = false;
                }
                continue;
            }
            if self.frame_open {
                if self.frame_buf.len() < frame::MAX_FRAME + frame::MAX_FRAME / 254 + 2 {
                    self.frame_buf.push(b);
                } else {
                    self.frame_overflow = true;
                }
            } else {
                res.text.push(b);
            }
        }
        res
    }
}

impl Default for GuestDesktop {
    fn default() -> Self {
        Self::new()
    }
}
