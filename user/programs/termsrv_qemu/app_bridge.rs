// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-872`** (`v0.1-17`) — **transport app bridge thật** trong `termsrv_desktop.elf`:
//! app process (CNode riêng `KT-886`, ô 11) gửi `AppRequest` qua `Endpoint` 61 → `NBRecv(ô 49
//! cnode termsrv)`; gateway gọi authority `KT-870` (`app_register`/`app_patch`/`app_heartbeat`/
//! `app_action_done`/`app_close`/`app_surrounding`) rồi trả `AppResponse`/`AppEvent` qua
//! `Endpoint` 62 (`NBSend(ô 50 cnode termsrv)`). Dữ liệu nằm trong `Frame` 4 KiB dùng chung
//! (app ô 63, termsrv ô 51) — map tại `APP_BRIDGE_VA` phía termsrv.
//!
//! # Vùng Frame (4096 B) — khớp `user/programs/kt872_app.rs`
//!
//! ```text
//! [0, 3072)    request (app→gw) / response (gw→app): header 8 B [len u32 LE][magic 0x8720_0001]
//! [3072, 4096) event   (gw→app):                    header 8 B [len u32 LE][magic 0x8720_0001]
//! ```
//!
//! * Request/response và event tách vùng ⇒ response cho request không ghi đè event chưa đọc.
//! * Gateway chỉ gửi event mới sau khi app gửi **một request** kế (app đọc vét evt trước mỗi
//!   request) ⇒ không ghi đè vùng event còn trong hàng; event quá 1016 B / request quá 3064 B
//!   bị từ chối fail-closed (`Rejected(TooLarge)`/`BadMessage`), ghi nợ ở journal.
//! * Label `MessageInfo`: `0x872` request (probe `0x6F0` của `app_probe` bị bỏ qua),
//!   `0x873` response, `0x874` event.
//!
//! # Vòng đời
//!
//! * `Register` khi chưa có app sống ⇒ kênh mới (`5, 6, …`; self-test `KT-870` đã dùng 1/2) →
//!   `app_register` (manifest strict, quota, audit) → `Registered{root, id_base, id_count, …}`.
//! * `Patch`/`Heartbeat`/`ActionDone`/`Close`/`Surrounding` → đúng kênh đang sống; kết quả
//!   `Patched`/`Ok`/`Rejected` + `deliver_app` (WS/serial nhận `Event`; Local đọc cây; native
//!   vẽ lại `mark_render_dirty`).
//! * App chết/timeout 50 tick (gateway `tick`) ⇒ `app_live` giảm ⇒ marker `teardown` (gateway
//!   **không** PANIC), gỡ subtree/focus/pending + audit đã do `KT-870` làm.
//! * 0 `unsafe` (chép Frame bằng `peek_u64`/`poke_u64`), 0 ABI/`spec/` mới.

use super::*;

use alloc::vec::Vec;

use vifast_ui_proto::appbr::{
    decode_app_request, encode_app_event, encode_app_response, AppEvent, AppRejectCode, AppRequest,
    AppResponse,
};

/// Ô cnode `termsrv` do `proc_app::attach_bridge` copy 3 cap bridge (KT-886/870).
const APP_REQ_SLOT: u64 = 49;
const APP_EVT_SLOT: u64 = 50;
const APP_FRAME_SLOT: u64 = 51;
/// VA map `Frame` 4 KiB bridge trong VSpace `termsrv` — trống giữa `0x6070_0000` (audit) và
/// `0x8000_0000` (hết cửa sổ user), ngoài mọi BAR/DMA (RNG 0x50C0/0x50E0, GPU/input 0x50xx).
pub(super) const APP_BRIDGE_VA: u64 = 0x6080_0000;
/// Method `Frame.Map` = 0 (`spec/abi.toml`, method 3 MR: vspace, va, flags).
const FRAME_MAP_METHOD: u32 = 0;
const FRAME_BYTES: usize = 4096;
const HDR: usize = 8;
const EVT_OFF: usize = 3072;
const REQ_PAYLOAD_MAX: usize = EVT_OFF - HDR;
const EVT_PAYLOAD_MAX: usize = FRAME_BYTES - EVT_OFF - HDR;
const HEADER_MAGIC: u32 = 0x8720_0001;
const LABEL_REQ: u32 = 0x872;
const LABEL_RESP: u32 = 0x873;
const LABEL_EVT: u32 = 0x874;
/// Kênh đầu tiên của transport thật (self-test KT-870 dùng 1/2 nên tránh).
const FIRST_CHANNEL: u32 = 5;

/// Trạng thái transport app bridge (một app sống; `Box` bên trong `Desktop`).
pub(super) struct AppBridge {
    init: bool,
    ready: bool,
    channel: u32,
    next_channel: u32,
    was_live: bool,
    event_inflight: bool,
    pending: Vec<AppEvent>,
    requests: u64,
    patches: u64,
    heartbeats: u64,
    events_sent: u64,
    rejected: u64,
}

impl AppBridge {
    pub(super) const fn new() -> Self {
        Self {
            init: false,
            ready: false,
            channel: 0,
            next_channel: FIRST_CHANNEL,
            was_live: false,
            event_inflight: false,
            pending: Vec::new(),
            requests: 0,
            patches: 0,
            heartbeats: 0,
            events_sent: 0,
            rejected: 0,
        }
    }
}

/// Chép `out.len()` byte trong Frame tại `off` (căn 8) vào `out`.
fn frame_read(off: usize, out: &mut [u8]) {
    let mut index = 0usize;
    while index < out.len() {
        let word = peek_u64(APP_BRIDGE_VA + (off + index) as u64).to_le_bytes();
        let take = (out.len() - index).min(8);
        out[index..index + take].copy_from_slice(&word[..take]);
        index += 8;
    }
}

/// Chép `data` vào Frame tại `off` (căn 8; byte dư của word cuối zero).
fn frame_write(off: usize, data: &[u8]) {
    let mut index = 0usize;
    while index < data.len() {
        let mut word = [0u8; 8];
        let take = (data.len() - index).min(8);
        word[..take].copy_from_slice(&data[index..index + take]);
        poke_u64(
            APP_BRIDGE_VA + (off + index) as u64,
            u64::from_le_bytes(word),
        );
        index += 8;
    }
}

fn header(len: usize) -> u64 {
    u64::from(HEADER_MAGIC) << 32 | len as u64
}

impl Desktop {
    /// Một nhịp transport: nhận request (tối đa 8/lượt), gọi authority, gửi response; sau đó
    /// phát hiện teardown + đẩy tối đa một `AppEvent` (khi app đã nhận event trước).
    pub(super) fn poll_app_bridge(&mut self) {
        {
            let bridge = &mut self.app_bridge;
            if !bridge.init {
                bridge.init = true;
                // Không có bridge (ảnh không bật `app-rig`) ⇒ tắt im lặng (0 marker/0 chi phí).
                if !super::app_selftest::bridge_present() {
                    return;
                }
                let map = syscall7(
                    SYS_CALL,
                    APP_FRAME_SLOT,
                    info(FRAME_MAP_METHOD, 0, false, 3),
                    SELF_VSPACE,
                    APP_BRIDGE_VA,
                    CLIENT_BUF_FLAGS,
                    0,
                );
                if map[0] != 0 {
                    uigw_line!("app bridge map ok=0 abi={}", map[0]);
                    return;
                }
                bridge.ready = true;
                uigw_line!(
                    "app bridge map ok=1 va=0x{:x} req={} evt={} frame={}",
                    APP_BRIDGE_VA,
                    APP_REQ_SLOT,
                    APP_EVT_SLOT,
                    APP_FRAME_SLOT
                );
            }
            if !bridge.ready {
                return;
            }
        }
        let mut handled = 0usize;
        while handled < 8 {
            let r = nb_recv(APP_REQ_SLOT);
            if r[0] != 0 {
                break;
            }
            handled += 1;
            // Label khác `LABEL_REQ` (vd probe 0x6F0 của `app_probe`) ⇒ bỏ, không phải request.
            if info_label(r[2]) as u32 != LABEL_REQ {
                continue;
            }
            self.app_bridge.requests = self.app_bridge.requests.saturating_add(1);
            self.app_bridge.event_inflight = false;
            self.handle_app_request();
        }
        self.poll_app_bridge_events();
    }

    fn send_app_response(&mut self, resp: &AppResponse) {
        let wire = encode_app_response(resp);
        if wire.len() > REQ_PAYLOAD_MAX {
            self.app_bridge.rejected = self.app_bridge.rejected.saturating_add(1);
            return;
        }
        poke_u64(APP_BRIDGE_VA, header(wire.len()));
        frame_write(HDR, &wire);
        set_send_caps(&[]);
        let sent = syscall7(
            SYS_NB_SEND,
            APP_EVT_SLOT,
            info(LABEL_RESP, 0, false, 0),
            0,
            0,
            0,
            0,
        );
        if sent[0] != 0 {
            uigw_line!("app bridge response send err={}", sent[0]);
        }
    }

    fn reject_app(&mut self, msg_id: u64, code: AppRejectCode) {
        self.app_bridge.rejected = self.app_bridge.rejected.saturating_add(1);
        self.send_app_response(&AppResponse::Rejected { msg_id, code });
    }

    fn handle_app_request(&mut self) {
        let hdr = peek_u64(APP_BRIDGE_VA);
        let len = (hdr & 0xffff_ffff) as usize;
        let magic = (hdr >> 32) as u32;
        if magic != HEADER_MAGIC || len > REQ_PAYLOAD_MAX {
            self.reject_app(0, AppRejectCode::BadMessage);
            return;
        }
        let mut bytes = Vec::with_capacity(len.max(1));
        bytes.resize(len, 0u8);
        frame_read(HDR, &mut bytes);
        let req = match decode_app_request(&bytes) {
            Ok(req) => req,
            Err(code) => {
                self.reject_app(0, code);
                return;
            }
        };
        let channel = self.app_bridge.channel;
        match req {
            AppRequest::Register { manifest } => {
                let ch = if self.gw.gw.app_live() == 0 {
                    let next = self.app_bridge.next_channel;
                    let following = if next == u32::MAX {
                        FIRST_CHANNEL
                    } else {
                        next + 1
                    };
                    self.app_bridge.next_channel = following.max(FIRST_CHANNEL);
                    next
                } else {
                    channel
                };
                let (res, ds) = self.gw.gw.app_register(ch, manifest);
                self.gw.deliver_app(ds);
                match res {
                    Ok(grant) => {
                        self.app_bridge.channel = ch;
                        self.app_bridge.was_live = true;
                        self.app_bridge.event_inflight = false;
                        self.app_bridge.pending.clear();
                        self.mark_render_dirty();
                        uigw_line!(
                            "app bridge register ch={} instance={} root={} id_count={} max_nodes={} max_bytes={} rate={} windows={} ok=1",
                            ch,
                            grant.instance,
                            grant.root,
                            grant.id_count,
                            grant.max_nodes,
                            grant.max_bytes,
                            grant.max_patch_rate,
                            self.app_bridge_windows()
                        );
                        self.send_app_response(&AppResponse::Registered {
                            root: grant.root,
                            id_base: grant.id_base,
                            id_count: grant.id_count,
                            max_nodes: grant.max_nodes,
                            max_bytes: grant.max_bytes,
                            max_patch_rate: grant.max_patch_rate,
                        });
                    }
                    Err(code) => {
                        uigw_line!("app bridge register ch={} ok=0 code={}", ch, code.slug());
                        self.reject_app(0, code);
                    }
                }
            }
            AppRequest::Patch { msg_id, ops } => {
                if channel == 0 {
                    self.reject_app(msg_id, AppRejectCode::NotRegistered);
                    return;
                }
                let op_count = ops.len();
                let (res, ds) = self.gw.gw.app_patch(channel, msg_id, ops);
                self.gw.deliver_app(ds);
                match res {
                    Ok(patched) => {
                        self.app_bridge.patches = self.app_bridge.patches.saturating_add(1);
                        self.mark_render_dirty();
                        uigw_line!(
                            "app bridge patch ch={} msg={} ops={} seq={} versions={} windows={} ok=1",
                            channel,
                            patched.msg_id,
                            op_count,
                            patched.seq,
                            patched.versions.len(),
                            self.app_bridge_windows()
                        );
                        self.send_app_response(&AppResponse::Patched {
                            msg_id: patched.msg_id,
                            seq: patched.seq,
                            versions: patched.versions,
                        });
                    }
                    Err(code) => {
                        uigw_line!(
                            "app bridge patch ch={} msg={} ops={} ok=0 code={}",
                            channel,
                            msg_id,
                            op_count,
                            code.slug()
                        );
                        self.reject_app(msg_id, code);
                    }
                }
            }
            AppRequest::Heartbeat { msg_id } => {
                if channel == 0 {
                    self.reject_app(msg_id, AppRejectCode::NotRegistered);
                    return;
                }
                match self.gw.gw.app_heartbeat(channel, msg_id) {
                    Ok(()) => {
                        self.app_bridge.heartbeats = self.app_bridge.heartbeats.saturating_add(1);
                        uigw_line!("app bridge heartbeat ch={} msg={} ok=1", channel, msg_id);
                        self.send_app_response(&AppResponse::Ok { msg_id });
                    }
                    Err(code) => {
                        uigw_line!(
                            "app bridge heartbeat ch={} msg={} ok=0 code={}",
                            channel,
                            msg_id,
                            code.slug()
                        );
                        self.reject_app(msg_id, code);
                    }
                }
            }
            AppRequest::ActionDone { action_id, ok } => {
                if channel == 0 {
                    self.reject_app(0, AppRejectCode::NotRegistered);
                    return;
                }
                let (res, ds) = self.gw.gw.app_action_done(channel, action_id, ok);
                self.gw.deliver_app(ds);
                match res {
                    Ok(()) => {
                        uigw_line!(
                            "app bridge action-done ch={} action={} ok={}",
                            channel,
                            action_id,
                            ok as u8
                        );
                        self.send_app_response(&AppResponse::Ok { msg_id: 0 });
                    }
                    Err(code) => {
                        uigw_line!(
                            "app bridge action-done ch={} action={} ok=0 code={}",
                            channel,
                            action_id,
                            code.slug()
                        );
                        self.reject_app(0, code);
                    }
                }
            }
            AppRequest::Close { msg_id } => {
                if channel == 0 {
                    self.reject_app(msg_id, AppRejectCode::NotRegistered);
                    return;
                }
                let (res, ds) = self.gw.gw.app_close(channel, msg_id);
                self.gw.deliver_app(ds);
                match res {
                    Ok(()) => {
                        uigw_line!("app bridge close ch={} msg={} ok=1", channel, msg_id);
                        self.send_app_response(&AppResponse::Ok { msg_id });
                    }
                    Err(code) => {
                        uigw_line!(
                            "app bridge close ch={} msg={} ok=0 code={}",
                            channel,
                            msg_id,
                            code.slug()
                        );
                        self.reject_app(msg_id, code);
                    }
                }
            }
            AppRequest::Surrounding {
                session,
                node,
                cursor,
                text,
            } => {
                if channel == 0 {
                    self.reject_app(0, AppRejectCode::NotRegistered);
                    return;
                }
                match self
                    .gw
                    .gw
                    .app_surrounding(channel, session, node, cursor, text)
                {
                    Ok(()) => self.send_app_response(&AppResponse::Ok { msg_id: 0 }),
                    Err(code) => self.reject_app(0, code),
                }
            }
        }
    }

    fn app_bridge_windows(&self) -> usize {
        self.gw
            .tree()
            .iter()
            .filter(|n| n.role == vifast_ui_proto::Role::Window)
            .count()
    }

    /// Teardown (app chết/timeout/Close/Revoke — gateway `tick` đã gỡ cây) + đẩy event.
    fn poll_app_bridge_events(&mut self) {
        let live = self.gw.gw.app_live() > 0;
        if self.app_bridge.was_live && !live {
            self.app_bridge.was_live = false;
            self.app_bridge.pending.clear();
            self.app_bridge.event_inflight = false;
            self.mark_render_dirty();
            uigw_line!(
                "app bridge teardown ch={} live=0 requests={} patches={} heartbeats={} events={} rejected={} windows={}",
                self.app_bridge.channel,
                self.app_bridge.requests,
                self.app_bridge.patches,
                self.app_bridge.heartbeats,
                self.app_bridge.events_sent,
                self.app_bridge.rejected,
                self.app_bridge_windows()
            );
        }
        let channel = self.app_bridge.channel;
        if channel == 0 {
            return;
        }
        let events = self.gw.gw.take_app_events(channel);
        for event in events {
            self.app_bridge.pending.push(event);
        }
        if self.app_bridge.event_inflight || self.app_bridge.pending.is_empty() {
            return;
        }
        let event = self.app_bridge.pending[0].clone();
        let wire = encode_app_event(&event);
        if wire.len() > EVT_PAYLOAD_MAX {
            self.app_bridge.pending.remove(0);
            self.app_bridge.rejected = self.app_bridge.rejected.saturating_add(1);
            uigw_line!("app bridge event too-large bytes={}", wire.len());
            return;
        }
        poke_u64(APP_BRIDGE_VA + EVT_OFF as u64, header(wire.len()));
        frame_write(EVT_OFF + HDR, &wire);
        set_send_caps(&[]);
        let sent = syscall7(
            SYS_NB_SEND,
            APP_EVT_SLOT,
            info(LABEL_EVT, 0, false, 0),
            0,
            0,
            0,
            0,
        );
        if sent[0] == 0 {
            self.app_bridge.pending.remove(0);
            self.app_bridge.event_inflight = true;
            self.app_bridge.events_sent = self.app_bridge.events_sent.saturating_add(1);
            uigw_line!(
                "app bridge event ch={} queued={} bytes={} ok=1",
                channel,
                self.app_bridge.pending.len(),
                wire.len()
            );
        }
    }
}
