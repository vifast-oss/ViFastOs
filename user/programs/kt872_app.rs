// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-872`** (`v0.1-17`) — **app ngoài mẫu** chạy trong **process riêng** (rig CNode riêng
//! `KT-886`, ô 11) dùng **SDK Elm `vifast-ui-elm`** (`KT-871`) và **bridge `appbr`** thật
//! (`KT-870`) qua `Frame` 4 KiB dùng chung + 2 `Endpoint` (req 61 app → gateway, evt 62 gateway
//! → app).
//!
//! # Vòng đời (đo được)
//!
//! 1. Probe cô lập (19 ô cấm `present=0`) + 4 cap được phép (in `# app872: probe …`/`caps …`).
//! 2. `Frame.Map` Frame bridge 4 KiB vào VSpace (**ô 35**) tại `APP_BRIDGE_VA` bằng
//!    [`DmaRegion::map_from_cap`] (0 `unsafe`, token `DmaBuf`).
//! 3. `Register{manifest}` (manifest strict: 3 role, 2 action `go`/`sleep`, field `Text`,
//!    quota ≤ hằng) → `Registered{root, id_base, id_count, …}`; tạo
//!    [`Renderer::with_host_root`] + [`Runtime`] (State/Msg/update/view).
//! 4. `render()` frame đầu → `Patch` 4 node (Label `count`, Button `go`, Button `sleep`,
//!    TextField `note`) → `Patched{versions}` cập nhật mirror.
//! 5. Heartbeat định kỳ 500 ms + `NBRecv(evt)` bất đồng bộ: `Invoke{go}` ⇒ `update(Msg::Inc)`
//!    → `ActionDone{ok=true}` + `Patch` (1 Upsert Label + 1 Upsert TextField = `SetValue` theo
//!    nghĩa giá trị node); `Invoke{sleep}` ⇒ ngừng heartbeat 6 s để gateway **timeout 50 tick**
//!    gỡ subtree; app thấy `Heartbeat` bị `Rejected(NotRegistered)` rồi **Register lại** (kênh
//!    mới, block id mới) và hiển thị lại đúng cây.
//!
//! # Transport (không đổi `spec/`/ABI)
//!
//! * `Frame` 4 KiB chia hai vùng: `[0, 3072)` request/response (`APP_REQ_REGION`) và
//!   `[3072, 4096)` event (`APP_EVT_REGION`); mỗi vùng có header 8 B `[len: u32 LE][magic]`.
//! * App → gateway: `NBSend(61, label=REQ_LABEL)`; gateway → app: `NBSend(50, label=RESP_LABEL|
//!   EVT_LABEL)` (phía app `NBRecv(62)`). Label lạ (vd probe `0x6F0` của `app_probe`) bị gateway
//!   bỏ qua. Mỗi request chờ đúng một response; event đọc trước mỗi lần gửi để không ghi đè vùng
//!   event còn chưa đọc.
//! * Trần payload mỗi vùng: request/response 3064 B, event 1016 B (manifest ≤512 B, patch mẫu
//!   ≤4 op — vừa; vượt ⇒ gateway trả `Rejected(TooLarge)`, fail-closed, ghi nợ ở journal).
//!
//! Không `unsafe`, không `asm!`, không phụ thuộc ngoài; `alloc` qua [`vifast_rt::BumpAlloc`] +
//! freelist (8 KiB arena, heap đo được in `# app872: heap`).

#![no_std]
#![no_main]

extern crate alloc;
extern crate vifast_rt;
extern crate vifast_ui_elm;
extern crate vifast_ui_proto;
extern crate vifast_user_abi;

use alloc::string::String;
use alloc::vec::Vec;

use vifast_rt::{BumpAlloc, DmaBuf, DmaRegion};
use vifast_ui_elm::{chunk_ops, App, Elem, IdBlock, Op, Renderer, Runtime, APP_MAX_OPS_PER_PATCH};
use vifast_ui_proto::appbr::{
    decode_app_event, decode_app_response, encode_app_request, AppEvent, AppManifest, AppNode,
    AppOp, AppRejectCode, AppRequest, AppResponse,
};
use vifast_ui_proto::{FieldKind, NodeId, Role, Value};
#[cfg(kt872_fault_mode)]
use vifast_user_abi::peek_u64;
use vifast_user_abi::{
    exit, info, info_label, init_ipc_buffer, nb_recv, nb_send, put, set_recv_window, syscall7,
    yield_now, SYS_CLOCK_READ,
};

/// `#[global_allocator]` — `BumpAlloc` + `rt_freelist` (heap 8 KiB của `vifast-rt`).
#[global_allocator]
static ALLOC: BumpAlloc = BumpAlloc;

/// Ô cap bridge trong CNode app (khớp `proc_app.rs`).
const APP_BRIDGE_REQ_SLOT: u64 = 61;
const APP_BRIDGE_EVT_SLOT: u64 = 62;
const APP_BRIDGE_FRAME_SLOT: u64 = 63;
/// Ô `VSpace` của chính app.
const APP_VSPACE_SLOT: u64 = 35;
/// Method `Frame.GetAddress` / `Frame.Map`.
const FRAME_GET_ADDRESS_METHOD: u32 = 2;
/// VA map Frame bridge 4 KiB (ngoài ELF `0x4000_0000`, stack, IPC buffer `0x400E_0000`).
const APP_BRIDGE_VA: usize = 0x4100_0000;
/// Kích thước Frame bridge.
const FRAME_BYTES: usize = 4096;

/// Vùng request/response `[0, 3072)` và event `[3072, 4096)` — khớp `termsrv_qemu/app_bridge.rs`.
const HDR: usize = 8;
const EVT_OFF: usize = 3072;
const REQ_PAYLOAD_MAX: usize = EVT_OFF - HDR;
const EVT_PAYLOAD_MAX: usize = FRAME_BYTES - EVT_OFF - HDR;
/// Header magic `[len u32 LE][0x8720_0001]`.
const HEADER_MAGIC: u32 = 0x8720_0001;
/// Label `MessageInfo` (khớp `termsrv_qemu/app_bridge.rs`).
const LABEL_REQ: u32 = 0x872;
const LABEL_RESP: u32 = 0x873;
const LABEL_EVT: u32 = 0x874;

/// 19 ô cấm phải rỗng trong CNode app (cùng danh sách `app_probe.rs`).
const FORBIDDEN_SLOTS: [u64; 19] = [
    0, 1, 2, 3, 5, 6, 7, 8, 18, 21, 22, 28, 45, 48, 51, 52, 53, 58, 60,
];

/// Bộ đệm một dòng log (một `DebugPutStr`/dòng ⇒ không xen ký tự với tiến trình khác).
struct Line {
    buf: [u8; 160],
    len: usize,
}

impl Line {
    const fn new() -> Self {
        Self {
            buf: [0u8; 160],
            len: 0,
        }
    }

    fn push(&mut self, bytes: &[u8]) {
        let mut index = 0usize;
        while index < bytes.len() && self.len < self.buf.len() {
            self.buf[self.len] = bytes[index];
            self.len += 1;
            index += 1;
        }
    }

    fn push_u64(&mut self, value: u64) {
        let mut digits = [0u8; 20];
        let mut count = 0usize;
        let mut v = value;
        if v == 0 {
            self.push(b"0");
            return;
        }
        while v > 0 {
            digits[count] = b'0' + (v % 10) as u8;
            v /= 10;
            count += 1;
        }
        while count > 0 {
            count -= 1;
            self.push(&digits[count..=count]);
        }
    }

    fn push_hex(&mut self, value: u64) {
        let mut digits = [0u8; 16];
        let mut count = 0usize;
        let mut v = value;
        if v == 0 {
            self.push(b"0");
            return;
        }
        while v > 0 {
            let nibble = (v & 0xf) as u8;
            digits[count] = if nibble < 10 {
                b'0' + nibble
            } else {
                b'a' + (nibble - 10)
            };
            v >>= 4;
            count += 1;
        }
        while count > 0 {
            count -= 1;
            self.push(&digits[count..=count]);
        }
    }

    /// Gửi `\n` + nội dung + `\n` như **một** `DebugPutStr`.
    fn emit(&mut self) {
        let mut out = [0u8; 162];
        out[0] = b'\n';
        let mut index = 0usize;
        while index < self.len {
            out[index + 1] = self.buf[index];
            index += 1;
        }
        out[self.len + 1] = b'\n';
        put(&out[..self.len + 2]);
        self.len = 0;
    }
}

fn marker(parts: &[&[u8]]) {
    let mut line = Line::new();
    for part in parts {
        line.push(part);
    }
    line.emit();
}

/// Đồng hồ đơn điệu (ns) — `ClockRead` (syscall 11).
fn now_ns() -> u64 {
    let r = syscall7(SYS_CLOCK_READ, 0, 0, 0, 0, 0, 0);
    if r[0] == 0 {
        r[1]
    } else {
        0
    }
}

fn read_u32(bytes: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]])
}

fn write_u32(bytes: &mut [u8], off: usize, value: u32) {
    bytes[off..off + 4].copy_from_slice(&value.to_le_bytes());
}

/// Dò 19 ô cấm (rỗng ⇒ `InvalidCapability` 1; còn cap ⇒ khác 1).
fn probe_forbidden() {
    let mut present = 0u64;
    let mut index = 0usize;
    while index < FORBIDDEN_SLOTS.len() {
        let slot = FORBIDDEN_SLOTS[index];
        let r = nb_recv(slot);
        if r[0] != 1 {
            present += 1;
            let mut line = Line::new();
            line.push(b"# app872: leak slot=");
            line.push_u64(slot);
            line.push(b" err=");
            line.push_u64(r[0]);
            line.emit();
        }
        index += 1;
    }
    let mut line = Line::new();
    line.push(b"# app872: probe slots=");
    line.push_u64(FORBIDDEN_SLOTS.len() as u64);
    line.push(b" present=");
    line.push_u64(present);
    line.emit();
}

/// Bốn cap được phép: req `NBSend` 0 MR, evt `NBRecv` rỗng, Frame `GetAddress`, VSpace method 0.
fn probe_allowed() {
    let req = nb_send(APP_BRIDGE_REQ_SLOT, 0x6F0u64, [0; 4]);
    let evt = nb_recv(APP_BRIDGE_EVT_SLOT);
    let frame = call(APP_BRIDGE_FRAME_SLOT, u64::from(FRAME_GET_ADDRESS_METHOD));
    let vspace = call_method0(APP_VSPACE_SLOT);
    let mut line = Line::new();
    line.push(b"# app872: caps req=");
    line.push_u64(req[0]);
    line.push(b" evt=");
    line.push_u64(evt[0]);
    line.push(b" frame=");
    line.push_u64(frame[0]);
    line.push(b" vspace=");
    line.push_u64(vspace[0]);
    line.push(b" pa=0x");
    line.push_hex(frame[1]);
    line.emit();
}

/// `Call` 0 MR (method 0) — chỉ dùng để dò cap VSpace (`NotSupported` 18).
fn call_method0(slot: u64) -> [u64; 7] {
    call(slot, 0)
}

fn call(slot: u64, method: u64) -> [u64; 7] {
    vifast_user_abi::call(slot, method, [0; 4])
}

/// State nghiệp vụ (SDK `App::State`).
struct SampleState {
    count: u32,
    note: String,
}

/// Message (SDK `App::Msg`).
enum SampleMsg {
    Inc,
}

/// App Elm-style: `update` thuần + `view` keyed.
struct SampleApp;

impl App for SampleApp {
    type State = SampleState;
    type Msg = SampleMsg;

    fn update(&mut self, state: &mut SampleState, msg: SampleMsg) {
        match msg {
            SampleMsg::Inc => {
                state.count = state.count.saturating_add(1);
                let mut note = String::from("ViFastOs");
                if state.count > 0 {
                    note.push(' ');
                    push_u32(&mut note, state.count);
                }
                state.note = note;
            }
        }
    }

    fn view(&self, state: &SampleState) -> Elem {
        let mut count_label = String::from("Count: ");
        push_u32(&mut count_label, state.count);
        Elem::new("root", Role::Window)
            .child(Elem::new("count", Role::Label).label(count_label))
            .child(Elem::new("go", Role::Button).label("Go").action("go"))
            .child(
                Elem::new("sleep", Role::Button)
                    .label("Sleep")
                    .action("sleep"),
            )
            .child(
                Elem::new("note", Role::TextField)
                    .label("Note")
                    .value(Value::Text(state.note.clone())),
            )
    }
}

fn push_u32(text: &mut String, value: u32) {
    let mut digits = [0u8; 10];
    let mut count = 0usize;
    let mut v = value;
    if v == 0 {
        text.push('0');
        return;
    }
    while v > 0 {
        digits[count] = b'0' + (v % 10) as u8;
        v /= 10;
        count += 1;
    }
    while count > 0 {
        count -= 1;
        text.push(digits[count] as char);
    }
}

/// Phiên app sống (SDK runtime + block id được gateway cấp).
struct Session {
    runtime: Runtime<SampleApp>,
}

/// App transport + vòng lặp.
struct App872 {
    buf: DmaBuf,
    pending: Vec<AppEvent>,
    next_msg: u64,
    session: Option<Session>,
    sleeping: bool,
    sleep_until_ns: u64,
    next_heartbeat_ns: u64,
    heartbeats: u64,
}

enum Poll {
    Resp(AppResponse),
    Event(AppEvent),
}

impl App872 {
    fn new(buf: DmaBuf) -> Self {
        Self {
            buf,
            pending: Vec::new(),
            next_msg: 1,
            session: None,
            sleeping: false,
            sleep_until_ns: 0,
            next_heartbeat_ns: 0,
            heartbeats: 0,
        }
    }

    /// Đọc một message từ evt (`NBRecv(62)`); `None` ⇔ rỗng/lỗi/độ dài hỏng.
    fn poll_one(&mut self) -> Option<Poll> {
        let r = nb_recv(APP_BRIDGE_EVT_SLOT);
        if r[0] != 0 {
            return None;
        }
        let label = info_label(r[2]) as u32;
        let bytes = self.buf.as_slice();
        if label == LABEL_RESP {
            let len = read_u32(bytes, 0) as usize;
            let magic = read_u32(bytes, 4);
            if magic != HEADER_MAGIC || len > REQ_PAYLOAD_MAX {
                return None;
            }
            return decode_app_response(&bytes[HDR..HDR + len])
                .ok()
                .map(Poll::Resp);
        }
        if label == LABEL_EVT {
            let len = read_u32(bytes, EVT_OFF) as usize;
            let magic = read_u32(bytes, EVT_OFF + 4);
            if magic != HEADER_MAGIC || len > EVT_PAYLOAD_MAX {
                return None;
            }
            let start = EVT_OFF + HDR;
            return decode_app_event(&bytes[start..start + len])
                .ok()
                .map(Poll::Event);
        }
        None
    }

    /// Vét mọi message đang có: event → `pending`, response lạ (không chờ) bỏ qua.
    fn pump(&mut self) {
        let mut rounds = 0usize;
        while rounds < 16 {
            match self.poll_one() {
                Some(Poll::Event(event)) => self.pending.push(event),
                Some(Poll::Resp(_)) => {}
                None => break,
            }
            rounds += 1;
        }
    }

    /// Gửi request (sau khi đã vét event để không ghi đè vùng event chưa đọc) rồi chờ response;
    /// event tới trong lúc chờ được xếp vào `pending`.
    fn request(&mut self, req: &AppRequest) -> AppResponse {
        self.pump();
        let wire = encode_app_request(req);
        if wire.len() > REQ_PAYLOAD_MAX {
            return AppResponse::Rejected {
                msg_id: 0,
                code: AppRejectCode::TooLarge,
            };
        }
        let bytes = self.buf.as_mut_slice();
        write_u32(bytes, 0, wire.len() as u32);
        write_u32(bytes, 4, HEADER_MAGIC);
        bytes[HDR..HDR + wire.len()].copy_from_slice(&wire);
        let mut sent = false;
        let mut tries = 0usize;
        while tries < 64 {
            let r = nb_send(APP_BRIDGE_REQ_SLOT, u64::from(LABEL_REQ), [0; 4]);
            if r[0] == 0 {
                sent = true;
                break;
            }
            let _ = yield_now();
            tries += 1;
        }
        if !sent {
            return AppResponse::Rejected {
                msg_id: 0,
                code: AppRejectCode::Busy,
            };
        }
        loop {
            match self.poll_one() {
                Some(Poll::Resp(resp)) => return resp,
                Some(Poll::Event(event)) => self.pending.push(event),
                None => {
                    let _ = yield_now();
                }
            }
        }
    }

    /// Gửi `Patch` cho các op của SDK (chia batch ≤16; mẫu ≤4 op).
    fn send_ops(&mut self, ops: &[Op]) -> bool {
        let batches = chunk_ops(ops, APP_MAX_OPS_PER_PATCH);
        let mut all_ok = true;
        for batch in batches {
            let app_ops: Vec<AppOp> = batch.iter().map(to_app_op).collect();
            let msg_id = self.next_msg;
            self.next_msg = self.next_msg.wrapping_add(1);
            let started = now_ns();
            let resp = self.request(&AppRequest::Patch {
                msg_id,
                ops: app_ops,
            });
            match resp {
                AppResponse::Patched {
                    msg_id: got,
                    seq,
                    versions,
                } if got == msg_id => {
                    if let Some(session) = self.session.as_mut() {
                        session.runtime.on_patched(&versions);
                    }
                    let mut line = Line::new();
                    line.push(b"# app872: patched msg=");
                    line.push_u64(msg_id);
                    line.push(b" ops=");
                    line.push_u64(batch.len() as u64);
                    line.push(b" seq=");
                    line.push_u64(seq);
                    line.push(b" versions=");
                    line.push_u64(versions.len() as u64);
                    line.push(b" lat_ns=");
                    line.push_u64(now_ns().saturating_sub(started));
                    line.emit();
                }
                AppResponse::Rejected { code, .. } => {
                    let mut line = Line::new();
                    line.push(b"# app872: patch reject code=");
                    line.push(code.slug().as_bytes());
                    line.emit();
                    all_ok = false;
                }
                _ => {
                    marker(&[b"# app872: patch unexpected response"]);
                    all_ok = false;
                }
            }
        }
        all_ok
    }

    /// Xử lý event gateway → app.
    fn handle_event(&mut self, event: AppEvent) {
        match event {
            AppEvent::Invoke {
                action_id,
                node,
                name,
                arg,
            } => {
                let _ = arg;
                let mut line = Line::new();
                line.push(b"# app872: invoke id=");
                line.push_u64(action_id);
                line.push(b" node=");
                line.push_u64(u64::from(node));
                line.push(b" name=");
                line.push(name.as_bytes());
                line.emit();
                match name.as_str() {
                    "go" => {
                        let mut ops = Vec::new();
                        if let Some(session) = self.session.as_mut() {
                            match session.runtime.dispatch(SampleMsg::Inc) {
                                Ok(list) => ops = list,
                                Err(_) => {
                                    marker(&[b"# app872: view error"]);
                                }
                            }
                        }
                        let done = self.request(&AppRequest::ActionDone {
                            action_id,
                            ok: true,
                        });
                        match done {
                            AppResponse::Ok { .. } => {}
                            AppResponse::Rejected { code, .. } => {
                                let mut line = Line::new();
                                line.push(b"# app872: actiondone reject code=");
                                line.push(code.slug().as_bytes());
                                line.emit();
                            }
                            _ => {}
                        }
                        if !ops.is_empty() {
                            let _ = self.send_ops(&ops);
                        }
                    }
                    "sleep" => {
                        // Ngừng heartbeat 6 s (> 50 tick = 5 s) ⇒ gateway tự teardown subtree;
                        // app phát hiện qua `Heartbeat` → `Rejected(NotRegistered)` rồi Register lại.
                        self.sleep_until_ns = now_ns().saturating_add(6_000_000_000);
                        self.sleeping = true;
                        marker(&[b"# app872: sleep start"]);
                    }
                    _ => {
                        let _ = self.request(&AppRequest::ActionDone {
                            action_id,
                            ok: false,
                        });
                    }
                }
            }
            AppEvent::Revoked { reason } => {
                let mut line = Line::new();
                line.push(b"# app872: revoked reason=");
                line.push(reason.name().as_bytes());
                line.emit();
                self.session = None;
            }
            AppEvent::TreeUpsert { .. } | AppEvent::TreeRemove { .. } => {
                // Echo patch của chính app; mirror version đã cập nhật từ `Patched`.
            }
            AppEvent::Focus { .. } | AppEvent::Blur { .. } => {}
            AppEvent::Commit { node, .. } => {
                let mut line = Line::new();
                line.push(b"# app872: commit node=");
                line.push_u64(u64::from(node));
                line.emit();
            }
            AppEvent::Replace { node, .. } => {
                let mut line = Line::new();
                line.push(b"# app872: replace node=");
                line.push_u64(u64::from(node));
                line.emit();
            }
        }
    }

    fn handle_pending(&mut self) {
        let events: Vec<AppEvent> = self.pending.drain(..).collect();
        for event in events {
            if self.session.is_none() && !matches!(event, AppEvent::Revoked { .. }) {
                continue;
            }
            self.handle_event(event);
        }
    }

    fn register(&mut self) -> bool {
        let started = now_ns();
        let resp = self.request(&AppRequest::Register {
            manifest: manifest(),
        });
        match resp {
            AppResponse::Registered {
                root,
                id_base,
                id_count,
                max_nodes,
                max_bytes,
                max_patch_rate,
            } => {
                let renderer = Renderer::with_host_root(IdBlock::new(id_base, id_count));
                let runtime = Runtime::new(
                    SampleApp,
                    SampleState {
                        count: 0,
                        note: String::from("ViFastOs"),
                    },
                    renderer,
                );
                self.session = Some(Session { runtime });
                self.sleeping = false;
                self.next_heartbeat_ns = now_ns().saturating_add(500_000_000);
                let heap = vifast_rt::heap_stats();
                let mut line = Line::new();
                line.push(b"# app872: registered root=");
                line.push_u64(u64::from(root));
                line.push(b" id_base=");
                line.push_u64(u64::from(id_base));
                line.push(b" id_count=");
                line.push_u64(u64::from(id_count));
                line.push(b" max_nodes=");
                line.push_u64(u64::from(max_nodes));
                line.push(b" max_bytes=");
                line.push_u64(u64::from(max_bytes));
                line.push(b" rate=");
                line.push_u64(u64::from(max_patch_rate));
                line.push(b" lat_ns=");
                line.push_u64(now_ns().saturating_sub(started));
                line.push(b" heap=");
                line.push_u64(heap.0 as u64);
                line.push(b"/");
                line.push_u64(heap.1 as u64);
                line.emit();
                // Frame đầu: render() keyed diff → 4 node con.
                let ops = match self.session.as_mut() {
                    Some(session) => match session.runtime.render() {
                        Ok(list) => list,
                        Err(_) => Vec::new(),
                    },
                    None => Vec::new(),
                };
                if !ops.is_empty() {
                    let _ = self.send_ops(&ops);
                }
                true
            }
            AppResponse::Rejected { code, .. } => {
                let mut line = Line::new();
                line.push(b"# app872: register reject code=");
                line.push(code.slug().as_bytes());
                line.emit();
                false
            }
            _ => {
                marker(&[b"# app872: register unexpected response"]);
                false
            }
        }
    }

    fn heartbeat(&mut self) {
        let msg_id = self.next_msg;
        self.next_msg = self.next_msg.wrapping_add(1);
        let started = now_ns();
        let resp = self.request(&AppRequest::Heartbeat { msg_id });
        match resp {
            AppResponse::Ok { msg_id: got } if got == msg_id => {
                self.heartbeats += 1;
                let mut line = Line::new();
                line.push(b"# app872: heartbeat n=");
                line.push_u64(self.heartbeats);
                line.push(b" lat_ns=");
                line.push_u64(now_ns().saturating_sub(started));
                line.emit();
            }
            AppResponse::Rejected { code, .. } => {
                let mut line = Line::new();
                line.push(b"# app872: channel-closed code=");
                line.push(code.slug().as_bytes());
                line.push(b" lat_ns=");
                line.push_u64(now_ns().saturating_sub(started));
                line.emit();
                self.session = None;
                self.sleeping = false;
            }
            _ => {
                self.session = None;
            }
        }
    }
}

/// Đóng gói `Op` của SDK (Node đầy đủ) → `AppOp` của app bridge (`AppNode` không children/version).
fn to_app_op(op: &Op) -> AppOp {
    match op {
        Op::Upsert {
            node,
            expected_version,
        } => AppOp::Upsert {
            node: AppNode {
                id: node.id,
                parent: node.parent,
                role: node.role,
                label: node.label.clone(),
                value: node.value.clone(),
                actions: node.actions.clone(),
                state: node.state,
                field_kind: if node.role == Role::TextField {
                    Some(FieldKind::Text)
                } else {
                    None
                },
            },
            expected_version: *expected_version,
        },
        Op::Remove {
            id,
            expected_version,
        } => AppOp::Remove {
            id: *id,
            expected_version: *expected_version,
        },
    }
}

/// Manifest strict (app tự khai giới hạn của chính app; gateway là trọng tài).
fn manifest() -> AppManifest {
    let mut roles = Vec::new();
    roles.push(Role::Label);
    roles.push(Role::Button);
    roles.push(Role::TextField);
    let mut actions = Vec::new();
    actions.push((Role::Button, String::from("go")));
    actions.push((Role::Button, String::from("sleep")));
    let mut fields = Vec::new();
    fields.push(FieldKind::Text);
    AppManifest {
        manifest_version: 1,
        app_id: String::from("kt872-sample"),
        title: String::from("Sample"),
        entry: String::from("kt872_app.elf"),
        roles,
        actions,
        fields,
        max_nodes: 8,
        max_bytes: 512,
        max_patch_rate: 10,
    }
}

#[no_mangle]
pub extern "C" fn _start() -> ! {
    init_ipc_buffer();
    set_recv_window([40, 41, 42, 43]);
    marker(&[b"# app872: up"]);
    probe_forbidden();
    probe_allowed();
    // Map Frame bridge 4 KiB vào VSpace của app (Frame.Map + Frame.GetAddress qua DmaRegion).
    let mapped = DmaRegion::map_from_cap(
        APP_VSPACE_SLOT,
        APP_BRIDGE_FRAME_SLOT,
        APP_BRIDGE_VA,
        FRAME_BYTES,
    );
    let (region, pa) = match mapped {
        Ok(pair) => pair,
        Err(error) => {
            let mut line = Line::new();
            line.push(b"# app872: frame map fail code=");
            line.push_u64(match error {
                vifast_rt::DmaError::Denied(code) => code,
                vifast_rt::DmaError::InvalidArgument => 5,
                vifast_rt::DmaError::Size => 6,
                vifast_rt::DmaError::Overflow => 7,
                vifast_rt::DmaError::Bounds => 8,
                vifast_rt::DmaError::Misaligned => 9,
            });
            line.emit();
            exit(90)
        }
    };
    let buf = match DmaBuf::new(region, 0, FRAME_BYTES, pa) {
        Ok(buf) => buf,
        Err(_) => {
            marker(&[b"# app872: frame buf fail"]);
            exit(91)
        }
    };
    let mut app = App872::new(buf);
    loop {
        if app.session.is_none() {
            if !app.register() {
                let _ = yield_now();
                continue;
            }
        }
        app.pump();
        app.handle_pending();
        if app.session.is_none() {
            continue;
        }
        // Biến thể `kt872_fault.elf` (ảnh `app-rig-kt872-fault`): fault U-mode sau 2 heartbeat
        // (sau Register+Patch) ⇒ rig báo `FAULT_EXIT` qua `fault_ep`; gateway timeout gỡ subtree.
        #[cfg(kt872_fault_mode)]
        if app.heartbeats >= 2 {
            marker(&[b"# app872: fault now"]);
            let value = peek_u64(0);
            marker(&[b"# app872: fault LOI con chay tiep"]);
            exit(7 + (value & 1));
        }
        let now = now_ns();
        if app.sleeping {
            if now >= app.sleep_until_ns {
                app.sleeping = false;
                marker(&[b"# app872: sleep wake"]);
                app.heartbeat();
            }
        } else if now >= app.next_heartbeat_ns {
            app.next_heartbeat_ns = now.saturating_add(500_000_000);
            app.heartbeat();
        }
        let _ = yield_now();
    }
}
