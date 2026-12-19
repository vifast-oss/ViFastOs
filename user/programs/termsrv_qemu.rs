// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-825`** (`DM-02`, nền cho `KT-740`) + **`KT-740` M2** (`D2-373`, Chặng U2) —
//! `termsrv_qemu.elf`: tiến trình U-mode **thứ 7** (ô `6` của bảng `user::MAX_PROCS` = 12 trên
//! `profile-general`) phục vụ lõi `vifast-termsrv` (`term.vidl` v1 `put`/`get`, `KT-814`) và
//! đăng ký tên **`term`** với `namesrv` qua `ns.vidl`.
//!
//! # Bằng chứng (ảnh sản phẩm — không TAP, D2-08)
//!
//! ```text
//! # term: up ok=1
//! # term: core put=1 get_end=1 out=2 ok=1
//! # term: register name=term ep=9 ok=1 cap=ok
//! # term: serve ep=9 reply=29 window=13,14,15,16 buf=0x60600000+128
//! # term: put n=<len> bytes=<n> total=<n> dropped=<d> status=ok
//! # term: get status=0 n=<n> total=<n>
//! ```
//!
//! * `up ok=1` — chương trình **thật** đã `sret` xuống U-mode ở ô `6` (dòng kernel
//!   `# product term: u-mode rig … slot=6 max=12` đi kèm);
//! * `core … ok=1` — lõi `vifast_termsrv` (`#![forbid(unsafe_code)]`) chạy **trong U-mode**:
//!   `term.put` qua stub sinh từ `spec/protocols/term.vidl` (`vifast_idl::term`) rồi `get`
//!   trả `END` khi input rỗng;
//! * `register … ok=1` — `ns.register(name="term")` qua `NS_EP` ô 28 (`ns.vidl`), trao cap
//!   `Endpoint` ô 9 (service endpoint của chính tiến trình này). Vắng `NS_EP` (ảnh không NIC —
//!   namesrv nạp trễ sau `exec`) ⇒ `# term: ns=absent (khong dang ky)` rồi **vẫn** phục vụ
//!   `term.vidl` trên ô 9 (khuôn A1: kernel copy cap sang cnode gốc ô 53 cho `shell`).
//!
//! # Vòng phục vụ — server `term.vidl` **thật** (`KT-740` M2)
//!
//! ```text
//! Recv(ô 9, Reply ô 29) → [cap client vào window[0]=13] → Frame.Map(13 → 0x6060_0000)
//!   → chép `text` (offset 128) vào staging → TermSrv::handle(label, length, mr, Some(stage))
//!   → put: drain_output → DebugPutStr + evidence; get: chép `value` byte ra buffer client
//!   → Frame.Unmap → CNode.Delete(window[0]=13) → SYS_SEND(29, Reply::encode())
//! ```
//!
//! * **Luôn reply** mọi request đã `Recv` (kể cả lỗi decode/`InvalidArgument`): `put` lỗi
//!   ⇒ `encode_put_reply()` (spec `put returns unit`) + `# term: err=…`; `get` lỗi đã có
//!   `status=ERR` trong reply của lõi; `Call` của client không bao giờ treo vì im lặng.
//! * **Dọn window mỗi request** (`Frame.Unmap` + `CNode.Delete(13)`): kernel bỏ qua cap khi ô
//!   đích đang bận (`plan_cap_transfer`) ⇒ không dọn thì request thứ hai mất cap **im lặng**
//!   (khuôn `fs_qemu.rs`).
//! * **Consumer duy nhất của ring UART** (`KT-740` M3): kernel map Frame ring vào VSpace này
//!   tại `VA_CON_RING = 0x4300_0000` (`uart_console::attach`); sau mỗi `Recv` trả về (trước khi
//!   xử lý request) tiến trình vét ring (`Ring::recv` → `conchan::unpack` → `TermSrv::push_input`)
//!   ⇒ `term.get` của `shell` đọc được byte vừa gõ. `shell` (`shell_termsrv`) **không** đọc ring.
//! * **0 `unsafe`** ngoài `#[allow(unsafe_code)]` của `_start` (`#[no_mangle]`); chép byte
//!   bằng `peek_u64`/`poke_u64` của shim (0 `alloc`, 0 `asm!`).
//!
//! # Bố cục cspace (rig `proc_termsrv::build`)
//!
//! | ô | cap |
//! |---:|---|
//! | 9 | `Endpoint` dịch vụ (`TERM_EP_SLOT`; kernel copy sang cnode gốc ô 53 cho `shell`) |
//! | 10 | `Tcb` self |
//! | 20 | `CNode` self (`CNode.Delete` cap client) |
//! | 28 | `Endpoint` `NS_EP` (copy — chỉ khi namesrv đã lên) |
//! | 29 | `Reply` — kernel cài reply cap của người gọi `Call` mỗi `Recv` |
//! | 30 | `SchedContext` |
//! | 35 | `VSpace` self (`Frame.Map`/`Unmap`) |
//! | 45 | `Frame` IPC buffer (receive window) |
//! | 13..16 | receive window (cap `Frame` client vào ô 13) |
#![no_std]
#![no_main]
#![deny(unsafe_code)]

#[cfg(desktop_gpu)]
extern crate alloc;
#[cfg(desktop_gpu)]
extern crate vifast_gateway_core;
#[cfg(desktop_gpu)]
extern crate vifast_gpusrv;
extern crate vifast_idl;
#[cfg(desktop_gpu)]
extern crate vifast_inputsrv;
#[cfg(desktop_gpu)]
extern crate vifast_pcidrv;
extern crate vifast_ring;
#[cfg(desktop_gpu)]
extern crate vifast_rngsrv;
#[cfg(desktop_gpu)]
extern crate vifast_rt;
extern crate vifast_termsrv;
#[cfg(desktop_gpu)]
extern crate vifast_ui_proto;
#[cfg(desktop_gpu)]
extern crate vifast_uigw_guest;
extern crate vifast_user_abi;
extern crate vifast_virtio;
#[cfg(desktop_gpu)]
extern crate vifast_virtio_u;

use core::fmt::{self, Write};

#[cfg(desktop_gpu)]
use vifast_idl::socket;
use vifast_idl::{ns, term};
use vifast_ring::{Mem, Ring};
use vifast_termsrv::{
    size_cols, size_rows, size_status, size_word, status_of, valid_size, value_of, Reply, TermSrv,
    ABI_INVALID_ARGUMENT, DEFAULT_COLS, DEFAULT_ROWS, MAX_TERM_COLS, MAX_TERM_ROWS, STATUS_END,
    STATUS_ERR, STATUS_OK,
};
#[cfg(desktop_gpu)]
use vifast_user_abi::SYS_CLOCK_READ;
use vifast_user_abi::{
    atomic_load_acquire, atomic_load_relaxed, atomic_store_relaxed, atomic_store_release, exit,
    info, info_label, info_length, init_ipc_buffer, note_received, peek_u64, poke_u64, put,
    read_received_caps, set_recv_window, set_send_caps, syscall7, REPLY_NONE, SYS_CALL,
    SYS_RECV_TIMEOUT, SYS_SEND,
};
#[cfg(desktop_gpu)]
use vifast_user_abi::{nb_recv, IPC_BUFFER_VA, SYS_NB_SEND, SYS_YIELD};
use vifast_virtio::conchan;

#[cfg(desktop_gpu)]
mod termsrv_rng;

#[cfg(desktop_gpu)]
use alloc::boxed::Box;
#[cfg(desktop_gpu)]
use alloc::vec::Vec;
#[cfg(desktop_gpu)]
use vifast_gpusrv::dev as gdev;
#[cfg(desktop_gpu)]
use vifast_gpusrv::render::{
    hit_test, panel_name, render_desktop_static, ui_key_from_bytes, ConfirmState, DesktopState,
    EditorPane, NodeView, UiAction, UiHit, UiKey, PANEL_COUNT, PANEL_FILES,
};
#[cfg(desktop_gpu)]
use vifast_gpusrv::term::{Term, EMPTY as TERM_EMPTY};
#[cfg(desktop_gpu)]
use vifast_gpusrv::{
    GpuSrv, SpinClock as GpuClock, DMA_FRAME_BYTES, FB_BYTES, FB_HEIGHT, FB_OFFSET, FB_STRIDE,
    FB_WIDTH,
};
#[cfg(desktop_gpu)]
use vifast_inputsrv::dev as idev;
#[cfg(desktop_gpu)]
use vifast_inputsrv::term::TermIn;
#[cfg(desktop_gpu)]
use vifast_inputsrv::{InputSrv, Poll};
#[cfg(desktop_gpu)]
use vifast_pcidrv::cap::BootCaps;
#[cfg(desktop_gpu)]
use vifast_pcidrv::claim::{Claimed, BAR_FLAGS};
#[cfg(desktop_gpu)]
use vifast_pcidrv::invoke::{Invoke, SysInvoke, GET_ADDRESS, MAP, SIZE_BITS_4K};
#[cfg(desktop_gpu)]
use vifast_rngsrv::Rngsrv;
#[cfg(desktop_gpu)]
use vifast_rt::BumpAlloc;
#[cfg(desktop_gpu)]
use vifast_uigw_guest::{
    decode_ps_reply, Actor, AuditOutcome, GuestDesktop, WsState, WS_HANDSHAKE_MAX, WS_LISTEN_PORT,
    WS_MAX_CLIENTS,
};
#[cfg(desktop_gpu)]
use vifast_user_abi::dma::{DmaBuf, DmaRegion};
#[cfg(desktop_gpu)]
use vifast_virtio::dma::DmaPool;
#[cfg(desktop_gpu)]
use vifast_virtio::gpu::Rect;
#[cfg(desktop_gpu)]
use vifast_virtio::input::{PointerEvent, PointerState};
#[cfg(desktop_gpu)]
use vifast_virtio_u::{BarWindow, DmaArena};

/// **`KT-840`** — adapter `NodeView` trên cây `TreeStore` **mượn** (0 clone, 0 cấp phát) cho
/// renderer thường trú: `get_node` tra `BTreeMap`, `window_at` lọc `Role::Window` theo `NodeId`.
#[cfg(desktop_gpu)]
struct TreeNodes<'a>(&'a vifast_gateway_core::store::TreeStore);

#[cfg(desktop_gpu)]
impl NodeView for TreeNodes<'_> {
    fn get_node(&self, id: vifast_ui_proto::NodeId) -> Option<&vifast_ui_proto::Node> {
        self.0.get(id)
    }

    fn window_at(&self, index: usize) -> Option<&vifast_ui_proto::Node> {
        self.0
            .iter()
            .filter(|n| n.role == vifast_ui_proto::Role::Window)
            .nth(index)
    }
}

/// **`KT-742`** B3b — client `fs.vidl` (ô FS 31, buffer cap 32 map tại `0x6070_0000`) +
/// `FssrvAuditStore` cài làm `Policy::set_audit_sink` (audit bền trước Ack/Upsert).
#[cfg(desktop_gpu)]
mod termsrv_audit;

/// `#[global_allocator]` cho biến thể desktop (`--cfg rt_alloc`, khuôn `gpukey_qemu`):
/// driver `gpusrv`/`inputsrv` cần heap; bản `termsrv_qemu` thường giữ 0 alloc.
#[cfg(desktop_gpu)]
#[global_allocator]
static ALLOC: BumpAlloc = BumpAlloc;

/// Ô `Endpoint` `namesrv` trong bố cục boot (`BootCapLayout.ns_ep`, `KT-420b`).
const NS_EP: u64 = 28;
/// Ô `Endpoint` **dịch vụ** của `termsrv` trong cspace riêng (rig `proc_termsrv::build`).
const TERM_EP_SLOT: u64 = 9;
/// Ô `Reply` — kernel cài reply cap của **người gọi `Call`** vào đây mỗi lượt `Recv` (rig ô 29).
const REPLY_SLOT: u64 = 29;
/// Ô `CNode` của chính cspace — nguồn invocation `CNode.Delete` cap client (rig ô 20).
const SLOT_CSPACE: u64 = 20;
/// Ô `VSpace` của chính `termsrv` — đích `Frame.Map`/`Frame.Unmap` (rig ô 35).
pub(crate) const SELF_VSPACE: u64 = 35;
/// Bốn ô **trống** của receive window: kernel cài cap nhận theo thứ tự ⇒ cap `Frame` client
/// (mỗi request có đúng một cap) luôn vào `window[0]` = **13**.
const WINDOW: [u64; 4] = [13, 14, 15, 16];
/// Ô nhận cap buffer client (`WINDOW[0]`) — nguồn `Frame.Map` và đích `CNode.Delete`.
const WINDOW_CAP: u64 = WINDOW[0];
/// VA (root index 1) map **buffer client** — ngoài segment/stack/IPC buffer (`0x4000_…`) và
/// ring (`0x4300_0000`), khuôn `fs_qemu.rs` (`CLIENT_BUF_VA`).
const CLIENT_BUF_VA: u64 = 0x6060_0000;
/// Offset vùng `text` trong buffer client: trang IPC buffer của `shell`, sau header `0..80`
/// (`recv_window`/`send_caps`) — cùng hằng `BUF_OFF = 128` phía client.
const TEXT_OFF: usize = 128;
/// Cỡ **staging** trên stack: bằng `OUTPUT_BYTES` của lõi (`vifast_termsrv::OUTPUT_BYTES` = 1024).
const STAGE_BYTES: usize = 1024;
/// Cờ `Frame.Map` cho buffer RAM: `R | W | U` (không `X`, không `DEVICE`; `spec/abi.toml`
/// `Frame.Map` — cùng bit `vifast_pcidrv::invoke::MAP_*`).
const MAP_READ: u64 = 1 << 0;
const MAP_WRITE: u64 = 1 << 1;
const MAP_USER: u64 = 1 << 3;
const CLIENT_BUF_FLAGS: u64 = MAP_READ | MAP_WRITE | MAP_USER;
/// Method `Frame.Map` / `Frame.Unmap` / `CNode.Delete` (`spec/abi.toml`).
const FRAME_MAP_METHOD: u32 = 0;
const FRAME_UNMAP_METHOD: u32 = 1;
const CNODE_DELETE_METHOD: u32 = 4;
/// VA ring UART trong VSpace của `termsrv` (kernel `uart_console::attach` map; khớp
/// `uart_console::VA_CON_RING`/`VA_CON_RING` của shell — hằng nội bộ ảnh, không phải ABI boot).
const VA_CON_RING: u64 = 0x4300_0000;
/// Trần vòng phục vụ (bounded — kernel ngừng chuyển lượt khi shell `Exit`; không treo ảnh).
const MAX_TURNS: u64 = 8_000_000;
/// Tên dịch vụ đăng ký với `namesrv` (`ns.vidl` `bytes16`, tên theo *thành phần*).
const SERVICE_NAME: &[u8] = b"term";

/// **`KT-829`** — ô cap thiết bị của biến thể desktop (rig `proc_termsrv::build`, khuôn
/// `gpukey_qemu`): RAM 36, IrqControl 37, ECAM 38, BAR GPU 39, BAR bàn phím 40, DMA GPU 43;
/// ô nháp 41 (`Retype` DMA bàn phím) / 42 (`IOSpace` tuỳ chọn). VA cửa sổ nằm ngoài
/// `CLIENT_BUF_VA`/`VA_CON_RING` của đường `term.vidl`.
#[cfg(desktop_gpu)]
pub(crate) const D_RAM_UNTYPED: u16 = 36;
#[cfg(desktop_gpu)]
pub(crate) const D_IRQ_CTRL: u16 = 37;
#[cfg(desktop_gpu)]
pub(crate) const D_PCI_ECAM: u16 = 38;
#[cfg(desktop_gpu)]
const D_GPU_BAR: u16 = 39;
#[cfg(desktop_gpu)]
const D_INPUT_BAR: u16 = 40;
#[cfg(desktop_gpu)]
const D_GPU_DMA: u16 = 43;
#[cfg(desktop_gpu)]
const D_SLOT_INPUT_DMA: u64 = 41;
#[cfg(desktop_gpu)]
const D_SLOT_IOS: u64 = 42;
#[cfg(desktop_gpu)]
pub(crate) const D_ECAM_VA: u64 = 0x5000_0000;
#[cfg(desktop_gpu)]
const D_GPU_BAR_VA: u64 = 0x5020_0000;
#[cfg(desktop_gpu)]
const D_GPU_DMA_VA: u64 = 0x5040_0000;
#[cfg(desktop_gpu)]
const D_INPUT_BAR_VA: u64 = 0x5060_0000;
#[cfg(desktop_gpu)]
const D_INPUT_DMA_VA: u64 = 0x5080_0000;
#[cfg(desktop_gpu)]
const D_INPUT_DMA_BYTES: usize = 4096;
/// **`KT-840`** — ô `Frame` 4 KiB DMA tablet (rig `proc_termsrv::build`, ô 44 trống) + VA map.
#[cfg(desktop_gpu)]
const D_TABLET_DMA: u16 = 44;
#[cfg(desktop_gpu)]
const D_TABLET_DMA_VA: u64 = 0x50A0_0000;
#[cfg(desktop_gpu)]
const D_TABLET_DMA_BYTES: usize = 4096;
#[cfg(desktop_gpu)]
const D_GPU_SPINS: u64 = 8_000_000;

/// **`KT-846b`** (`DM-07`) — cspace `termsrv_desktop` (rig `proc_termsrv::build`): ô `Endpoint`
/// request/reply của `netsrv` (copy từ cnode gốc ô 45/48) — gọi `socket.vidl` cho WS server.
#[cfg(desktop_gpu)]
const WS_NET_REQ: u64 = 46;
#[cfg(desktop_gpu)]
const WS_NET_REPLY: u64 = 47;
/// Ô `Frame` IPC buffer của chính `termsrv` (ô 45, `SLOT_IPC_FRAME`) — buffer cap `socket.vidl`
/// (payload ở offset 128 như `shell`/`netsrv`).
#[cfg(desktop_gpu)]
const WS_NET_BUF: u64 = 45;
#[cfg(desktop_gpu)]
const WS_BUF_OFF: u64 = 128;
/// Số byte payload tối đa một lời `send`/`recv` của `netsrv_qemu` (`NET_PAYLOAD_MAX = 64`).
#[cfg(desktop_gpu)]
const WS_NET_CHUNK: usize = 64;
/// Hạn một lời `socket.vidl` (ns) — đủ cho netsrv xử lý, không treo nếu vắng reply.
#[cfg(desktop_gpu)]
const WS_CALL_DEADLINE_NS: u64 = 2_000_000_000;
/// Hạn đọc HTTP Upgrade của một kết nối mới (ns) — không giữ vòng serve quá lâu.
#[cfg(desktop_gpu)]
const WS_HANDSHAKE_DEADLINE_NS: u64 = 1_000_000_000;

/// **`KT-846b`** — trạng thái transport WS trong `termsrv_desktop` (TCP qua `socket.vidl`):
/// listener handle + 3 handle kết nối (ô slot tương ứng `GuestDesktop::ws_*`) + đệm HTTP
/// handshake cấp một lần. Không chứa logic giao thức (nằm ở `user/uigw/src/ws_guest.rs`).
#[cfg(desktop_gpu)]
struct WsIo {
    ready: bool,
    failed: bool,
    listener: u32,
    handles: [u32; WS_MAX_CLIENTS],
    hsbuf: Box<[u8]>,
    last_tick: u64,
    full_logged: bool,
}

#[cfg(desktop_gpu)]
impl WsIo {
    fn new() -> Self {
        Self {
            ready: false,
            failed: false,
            listener: 0,
            handles: [0; WS_MAX_CLIENTS],
            hsbuf: alloc::vec![0u8; WS_HANDSHAKE_MAX].into_boxed_slice(),
            last_tick: u64::MAX,
            full_logged: false,
        }
    }
}

#[cfg(desktop_gpu)]
fn ws_now_ns() -> u64 {
    syscall7(SYS_CLOCK_READ, 0, 0, 0, 0, 0, 0)[1]
}

#[cfg(desktop_gpu)]
fn ws_yield() {
    let _ = syscall7(SYS_YIELD, 0, 0, 0, 0, 0, 0);
}

/// Một lời `socket.vidl` từ `termsrv` (cùng khuôn `shell::call`): `NBSend` tới endpoint request
/// (ô 46) + `NBRecv` trên endpoint reply (ô 47), lọc đúng `method | REPLY_BIT`/length=1.
/// `None` ⇔ lỗi IPC/hết hạn.
#[cfg(desktop_gpu)]
fn ws_net_call(method: u32, len: u8, mr: [u64; 4], cap: Option<u64>, deadline: u64) -> Option<u32> {
    if let Some(slot) = cap {
        set_send_caps(&[slot]);
    } else {
        set_send_caps(&[]);
    }
    let caps = u8::from(cap.is_some());
    let raw_info = info(method, caps, false, len);
    let mut budget = 20_000u32;
    loop {
        let r = syscall7(
            SYS_NB_SEND,
            WS_NET_REQ,
            raw_info,
            mr[0],
            mr[1],
            mr[2],
            mr[3],
        );
        if r[0] == 0 {
            break;
        }
        budget -= 1;
        if budget == 0 {
            return None;
        }
        ws_yield();
    }
    let want = u64::from(method) | u64::from(socket::REPLY_BIT);
    loop {
        let r = nb_recv(WS_NET_REPLY);
        if r[0] == 0 {
            let label = r[2] & 0xF_FFFF;
            let length = (r[2] >> 28) & 0x7f;
            if label == want && length == 1 {
                return Some(r[3] as u32);
            }
        } else if r[0] != 14 {
            // 14 = Busy (endpoint reply rỗng) — chờ tới hạn; mã khác ⇒ lỗi IPC.
            return None;
        }
        if ws_now_ns() >= deadline {
            return None;
        }
        ws_yield();
    }
}

/// Chép ≤ `WS_NET_CHUNK` byte vào payload của buffer IPC (offset 128) bằng `poke_u64`.
#[cfg(desktop_gpu)]
fn ws_buf_write(bytes: &[u8]) {
    let base = IPC_BUFFER_VA + WS_BUF_OFF;
    let mut i = 0usize;
    while i < bytes.len() {
        let n = (bytes.len() - i).min(8);
        let mut word = [0u8; 8];
        word[..n].copy_from_slice(&bytes[i..i + n]);
        poke_u64(base + i as u64, u64::from_le_bytes(word));
        i += 8;
    }
}

/// Đọc `n` byte payload từ buffer IPC (offset 128) bằng `peek_u64`.
#[cfg(desktop_gpu)]
fn ws_buf_read(dst: &mut [u8]) {
    let base = IPC_BUFFER_VA + WS_BUF_OFF;
    let mut i = 0usize;
    while i < dst.len() {
        let n = (dst.len() - i).min(8);
        let word = peek_u64(base + i as u64).to_le_bytes();
        dst[i..i + n].copy_from_slice(&word[..n]);
        i += 8;
    }
}

/// `socket.vidl send` (method 2) một chunk ≤ [`WS_NET_CHUNK`] byte. `true` ⇔ status OK.
#[cfg(desktop_gpu)]
fn ws_send_chunk(handle: u32, bytes: &[u8], deadline: u64) -> bool {
    if bytes.len() > WS_NET_CHUNK {
        return false;
    }
    ws_buf_write(bytes);
    match ws_net_call(
        socket::METHOD_SEND,
        2,
        [u64::from(handle), bytes.len() as u64, 0, 0],
        Some(WS_NET_BUF),
        deadline,
    ) {
        Some(word) => word & 0xff == 0,
        None => false,
    }
}

/// `socket.vidl recv` (method 3) tối đa 64 byte. `Some(n)` (0 = chưa có byte/EOF),
/// `None` = lỗi IPC hoặc status khác 0.
#[cfg(desktop_gpu)]
fn ws_recv_chunk(handle: u32, out: &mut [u8; WS_NET_CHUNK], deadline: u64) -> Option<usize> {
    let word = ws_net_call(
        socket::METHOD_RECV,
        2,
        [u64::from(handle), WS_NET_CHUNK as u64, 0, 0],
        Some(WS_NET_BUF),
        deadline,
    )?;
    let code = word & 0xff;
    let n = (word >> 8) as usize;
    if code != 0 || n > WS_NET_CHUNK {
        return None;
    }
    if n > 0 {
        ws_buf_read(&mut out[..n]);
    }
    Some(n)
}

#[cfg(desktop_gpu)]
fn ws_header_end(buf: &[u8]) -> Option<usize> {
    let mut i = 0usize;
    while i + 4 <= buf.len() {
        if &buf[i..i + 4] == b"\r\n\r\n" {
            return Some(i + 4);
        }
        i += 1;
    }
    None
}

/// Đệm một dòng ≤ 160 B — một `put`/dòng (cùng khuôn `namesrv_qemu.rs`).
pub(crate) struct Line {
    buf: [u8; 224],
    len: usize,
}

impl Line {
    pub(crate) fn new() -> Self {
        Self {
            buf: [0; 224],
            len: 0,
        }
    }

    pub(crate) fn flush(&self) {
        put(&self.buf[..self.len]);
    }
}

impl Write for Line {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        let room = self.buf.len() - self.len;
        let bytes = text.as_bytes();
        let take = room.min(bytes.len());
        self.buf[self.len..self.len + take].copy_from_slice(&bytes[..take]);
        self.len += take;
        if take < bytes.len() {
            Err(fmt::Error)
        } else {
            Ok(())
        }
    }
}

macro_rules! term_line {
    ($($arg:expr),* $(,)?) => {{
        let mut line = Line::new();
        let _ = write!(line, "# term: ");
        let _ = write!(line, $($arg),*);
        let _ = writeln!(line);
        line.flush();
    }};
}

/// **KT-831** — marker `[UIGW]` trên serial (text ngoài COBS), 1 dòng ≤ 224 B, **0 alloc**.
#[cfg(desktop_gpu)]
macro_rules! uigw_line {
    ($($arg:expr),* $(,)?) => {{
        let mut line = Line::new();
        let _ = write!(line, "# [UIGW] ");
        let _ = write!(line, $($arg),*);
        let _ = writeln!(line);
        line.flush();
    }};
}

/// Lõi `vifast_termsrv` **chạy trong U-mode**: một `put` qua stub `term.vidl` rồi `get` khi
/// input rỗng phải trả `END` (1) — không chạm cap/IPC nào, chứng minh crate link được vào ảnh.
///
/// **`KT-841b`** — `#[inline(never)]`: LTO `opt-level=z` từng inline hàm này vào `_start` ⇒
/// frame chứa `TermSrv` (~1,3 KiB) sống suốt `rt_main` (cùng `Term` 12,8 KiB trên stack 32 KiB);
/// tách frame ra để trả lại stack cho `Desktop::init` (đã đo fault Write ở đáy stack).
#[inline(never)]
fn core_selftest() {
    let mut srv = TermSrv::new();
    let mut buf = [0u8; 8];
    buf[..2].copy_from_slice(b"hi");
    let (info, mr) = term::encode_put(2);
    let label = (info & term::LABEL_MASK as u64) as u32;
    let length = ((info >> term::INFO_LENGTH_SHIFT) & 0x7f) as u8;
    let put_ok = matches!(
        srv.handle(label, length, &mr, Some(&mut buf)),
        Ok(Reply::Put)
    );
    let mut out = [0u8; 8];
    let drained = srv.drain_output(&mut out);
    let (ginfo, gmr) = term::encode_get(2);
    let glabel = (ginfo & term::LABEL_MASK as u64) as u32;
    let glength = ((ginfo >> term::INFO_LENGTH_SHIFT) & 0x7f) as u8;
    let get_end = matches!(
        srv.handle(glabel, glength, &gmr, Some(&mut buf)),
        Ok(Reply::Get(word)) if status_of(word) == STATUS_END
    );
    let ok = put_ok && get_end && drained == 2 && out[0] == b'h' && out[1] == b'i';
    term_line!(
        "core put={} get_end={} out={} ok={}",
        put_ok as u8,
        get_end as u8,
        drained,
        ok as u8
    );

    // **`KT-841b`** (`DM-04`) — `resize`/`get_size` qua stub `term.vidl` trong ảnh thật:
    // mặc định 80×24, `resize(120,40)` trả status 0 + `get_size` đóng gói đúng, biên sai
    // (`0`/`257`/`129`) trả `InvalidArgument` (5) và state cũ giữ nguyên.
    // Dùng lại `srv` (CÙNG `TermSrv`) thay vì tạo thêm biến lớn trên stack: `_start` bị LTO
    // inline `core_selftest` ⇒ một `TermSrv` thứ hai (~1,3 KiB) làm tràn stack 32 KiB khi
    // `rt_main` giữ `Term` 12,8 KiB (đã đo: fault Write tại đáy stack 0x400f8fd8).
    let default_size = srv.get_size() == size_word(DEFAULT_COLS, DEFAULT_ROWS)
        && srv.cols() == DEFAULT_COLS
        && srv.rows() == DEFAULT_ROWS
        && valid_size(DEFAULT_COLS, DEFAULT_ROWS);
    let (rinfo, rmr) = term::encode_resize(120, 40);
    let rlabel = (rinfo & term::LABEL_MASK as u64) as u32;
    let rlength = ((rinfo >> term::INFO_LENGTH_SHIFT) & 0x7f) as u8;
    let resize_ok = matches!(
        srv.handle(rlabel, rlength, &rmr, None),
        Ok(Reply::Resize(0))
    );
    let (sinfo, smr) = term::encode_get_size();
    let slabel = (sinfo & term::LABEL_MASK as u64) as u32;
    let slength = ((sinfo >> term::INFO_LENGTH_SHIFT) & 0x7f) as u8;
    let get_size_ok = matches!(
        srv.handle(slabel, slength, &smr, None),
        Ok(Reply::GetSize(word))
            if word == size_word(120, 40)
                && size_status(word) == 0
                && size_cols(word) == 120
                && size_rows(word) == 40
    );
    let mut bounds_ok = true;
    let mut bi = 0usize;
    while bi < 4 {
        let (cols, rows) = match bi {
            0 => (0u32, 24u32),
            1 => (24, 0),
            2 => (MAX_TERM_COLS + 1, 24),
            _ => (80, MAX_TERM_ROWS + 1),
        };
        let (binfo, bmr) = term::encode_resize(cols, rows);
        let blabel = (binfo & term::LABEL_MASK as u64) as u32;
        let blength = ((binfo >> term::INFO_LENGTH_SHIFT) & 0x7f) as u8;
        if !matches!(
            srv.handle(blabel, blength, &bmr, None),
            Ok(Reply::Resize(5))
        ) {
            bounds_ok = false;
        }
        bi += 1;
    }
    let unchanged = srv.get_size() == size_word(120, 40) && srv.cols() == 120 && srv.rows() == 40;
    let resize_all = default_size && resize_ok && get_size_ok && bounds_ok && unchanged;
    term_line!(
        "core resize={} get_size={} bounds={} default={} ok={}",
        resize_ok as u8,
        get_size_ok as u8,
        bounds_ok as u8,
        if default_size { "80x24" } else { "bad" },
        resize_all as u8
    );
}

/// `ns.register(name="term", cap=Endpoint ô 9)` một lần; in evidence cả hai nhánh.
///
/// Vắng `NS_EP` (ô 28 rỗng — namesrv nạp trễ sau `exec`, ảnh không NIC): `Call` trả
/// `InvalidCapability` (1) **ngay**, in `# term: ns=absent (khong dang ky)` rồi **vẫn** phục vụ
/// `term.vidl` trên ô 9 (fail-soft có tên — `shell` dùng cap ô 53, không cần namesrv).
fn register_name() {
    let mut name = [0u8; 16];
    name[..SERVICE_NAME.len()].copy_from_slice(SERVICE_NAME);
    let (info, mr) = ns::encode_register(name, SERVICE_NAME.len() as u32);
    set_send_caps(&[TERM_EP_SLOT]);
    let r = syscall7(SYS_CALL, NS_EP, info, mr[0], mr[1], mr[2], mr[3]);
    if r[0] != 0 {
        if r[0] == 1 {
            term_line!("ns=absent (khong dang ky) err=InvalidCapability({})", r[0]);
        } else {
            term_line!(
                "register name=term ep={} ok=0 err=Transport({})",
                TERM_EP_SLOT,
                r[0]
            );
        }
        set_send_caps(&[]);
        return;
    }
    let rinfo = r[2];
    let rmr = [r[3], r[4], r[5], r[6]];
    let label = (rinfo & ns::LABEL_MASK as u64) as u32;
    let length = ((rinfo >> ns::INFO_LENGTH_SHIFT) & 0x7f) as u8;
    match ns::decode_register_reply(label, length, &rmr) {
        Some(0) => term_line!("register name=term ep={} ok=1 cap=ok", TERM_EP_SLOT),
        Some(code) => term_line!(
            "register name=term ep={} ok=0 err=Status({})",
            TERM_EP_SLOT,
            code
        ),
        None => term_line!("register name=term ep={} ok=0 err=BadReply", TERM_EP_SLOT),
    }
    set_send_caps(&[]);
}

/// Chép `dst.len()` byte từ buffer client (đã map ở [`CLIENT_BUF_VA`] + [`TEXT_OFF`]) vào
/// staging — 8 B/lần qua `peek_u64` (0 `unsafe`, buffer client nằm trong trang 4 KiB đã map).
fn copy_from_client(va: u64, dst: &mut [u8]) {
    let mut index = 0usize;
    while index < dst.len() {
        let word = peek_u64(va + index as u64).to_le_bytes();
        let take = (dst.len() - index).min(8);
        dst[index..index + take].copy_from_slice(&word[..take]);
        index += 8;
    }
}

/// Chép `src` ra buffer client — word 8 B little-endian, byte dư zero hoá (trong vùng `text`).
fn copy_to_client(va: u64, src: &[u8]) {
    let mut index = 0usize;
    while index < src.len() {
        let mut word = [0u8; 8];
        let take = (src.len() - index).min(8);
        word[..take].copy_from_slice(&src[index..index + take]);
        poke_u64(va + index as u64, u64::from_le_bytes(word));
        index += 8;
    }
}

/// Tên method của một `label` request (evidence `# term: err=… method=…`).
fn method_name(method: u32) -> &'static str {
    match method {
        term::METHOD_PUT => "put",
        term::METHOD_GET => "get",
        term::METHOD_RESIZE => "resize",
        term::METHOD_GET_SIZE => "get_size",
        _ => "unknown",
    }
}

/// Reply cho một request **lỗi decode/`InvalidArgument`** — **luôn** có reply để `Call` không
/// deadlock: `get` ⇒ `encode_get_reply(ERR | 5<<8)`; còn lại (`put`, label lạ) ⇒
/// `encode_put_reply()` (`put returns unit` — spec cho phép server nuốt lỗi + ghi evidence).
fn error_reply(label: u32) -> (u64, [u64; 4]) {
    let method = label & !term::REPLY_BIT;
    if method == term::METHOD_GET {
        term::encode_get_reply(vifast_termsrv::status_err(ABI_INVALID_ARGUMENT))
    } else if method == term::METHOD_RESIZE {
        // **`KT-841b`** — resize lỗi decode/arity ⇒ status trần `InvalidArgument` (5).
        term::encode_resize_reply(u32::from(ABI_INVALID_ARGUMENT))
    } else if method == term::METHOD_GET_SIZE {
        // **`KT-841b`** — get_size lỗi decode ⇒ word đóng gói với status 5 (cols/rows 0).
        term::encode_get_size_reply(u64::from(ABI_INVALID_ARGUMENT))
    } else {
        term::encode_put_reply()
    }
}

/// `SYS_SEND` reply trên [`REPLY_SLOT`] (0 cap); trả `false` ⇔ kernel từ chối.
fn send_reply(raw: u64, mr: [u64; 4]) -> bool {
    set_send_caps(&[]);
    let sent = syscall7(SYS_SEND, REPLY_SLOT, raw, mr[0], mr[1], mr[2], mr[3]);
    sent[0] == 0
}

/// Adapter [`Mem`] trên VA user của ring UART (cùng khuôn `shell.rs`/`Shm` — Acquire/Release
/// đúng cặp của `vifast_ring`, không `unsafe`).
struct Shm {
    base: u64,
}

impl Mem for Shm {
    fn load(&self, offset: usize) -> u64 {
        atomic_load_relaxed(self.base + offset as u64)
    }
    fn store(&self, offset: usize, value: u64) {
        atomic_store_relaxed(self.base + offset as u64, value);
    }
    fn acquire(&self, offset: usize) -> u64 {
        atomic_load_acquire(self.base + offset as u64)
    }
    fn store_rel(&self, offset: usize, value: u64) {
        atomic_store_release(self.base + offset as u64, value);
    }
}

/// Vét **toàn bộ** slot đang có của ring UART vào `TermSrv` input (`push_input`).
///
/// Gọi **sau** mỗi `Recv` trả về (trước khi `handle`): byte vừa vào ring trong cùng vòng kernel
/// (hoặc đã chờ từ vòng trước) được đưa vào hàng đợi **trước** khi `get` của `shell` được trả
/// lời ⇒ `term.get` thấy ngay byte mới gõ; không có đường nào khác để `TermSrv` nhận input.
/// Ring rỗng/`ERR_EMPTY` ⇒ dừng; slot hỏng (`unpack` = 0) ⇒ đếm, không panic.
fn drain_ring(ring: &Ring<Shm>, srv: &mut TermSrv, input_bytes: &mut u64, bad_slots: &mut u64) {
    let mut words = [0u64; 4];
    let mut slot = [0u8; 24];
    loop {
        match ring.recv(&mut words) {
            Ok(()) => {
                let count = conchan::unpack(&words, &mut slot);
                if count == 0 {
                    *bad_slots += 1;
                    continue;
                }
                let accepted = srv.push_input(&slot[..count]);
                *input_bytes += accepted as u64;
            }
            Err(_) => return,
        }
    }
}

/// **`KT-829`** — trạng thái desktop của biến thể `termsrv_desktop.elf`: cùng tiến trình
/// (ô 6) mở thêm `virtio-gpu` + `virtio-keyboard`. Vòng serve gọi [`Desktop::poll_keyboard`]
/// ở hai điểm vét ring (phím → `TermSrv::push_input`, `shell` đọc qua `term.get` như phím
/// UART) và [`Desktop::mirror`] sau mỗi đợt `put` ra serial (output của `shell` ra **cả**
/// màn hình đồ hoạ, chỉ flush dải hàng bẩn). Chuỗi init chép từ `gpukey_qemu` (KT-435b) —
/// một nguồn quy trình thiết bị, không chép bảng font/điều khiển.
///
/// Mô hình [`Term`] (12,8 KiB) **không** nằm trong struct này: `Box<Desktop>` phải vừa heap
/// `BumpAlloc` 8 KiB (`alloc fail size=14152` đã đo ở KT-829) ⇒ `Term` là local trên stack
/// của `rt_main` (khuôn `gpukey_qemu`), truyền `&mut` vào [`Desktop::mirror`].
/// **`KT-840`** — thiết bị input thứ hai (virtual tablet): BAR dùng lại Frame 2 MiB của bàn phím
/// (leaf Input + 64 KiB), DMA riêng 4 KiB; `PointerState` scale `ABS` về pixel 640×480.
#[cfg(desktop_gpu)]
struct Tablet {
    bus: BarWindow<'static>,
    dma: DmaArena,
    input: InputSrv,
    pointer: PointerState,
}

/// **`KT-843`** (`DM-06`) — nhịp poll **thưa** `generation()` của Files: 5 tick × 10 Hz = 500 ms
/// `[TK]` (1 IPC/lần; gen không đổi ⇒ 0 list_root/0 alloc). Không poll mỗi vòng serve.
#[cfg(desktop_gpu)]
const FILES_POLL_TICKS: u64 = 5;

/// **`KT-843`** — sau mỗi sự kiện bàn phím, hoãn poll/refresh Files ít nhất 5 tick = 500 ms
/// `[TK]` để robot QEMU/HMP kịp nhả phím và không mất lô sự kiện vào 16 đệm `virtio-input`.
#[cfg(desktop_gpu)]
const FILES_QUIET_TICKS: u64 = 5;

/// **`KT-849`** — vẽ khung **thưa**: chỉ vẽ lại toàn khung sau khi bàn phím/đầu ra đã im
/// ≥ 30 tick × 10 Hz = 3 s `[TK]`. Vẽ toàn khung 640×480 tốn ~150 ms yên máy và ~500 ms dưới
/// tải T2; vẽ đồng bộ giữa lúc driver gửi phím làm tràn đệm `virtio-input` ⇒ QEMU huỷ **cả
/// lô** (mất phím). Vẽ xảy ra ngay **trước** marker harness chờ (`render_now`) — lúc đó harness
/// đang đợi marker nên không gửi lô phím kế. 3 s cũng đủ để chuỗi 10 chu kỳ QMP của
/// `editor.sh` không chen một lần vẽ nào (10 chu kỳ phải xong trong TTL lease 15 s).
#[cfg(desktop_gpu)]
const RENDER_QUIET_TICKS: u64 = 30;
/// **`KT-858`** — chu kỳ marker chẩn đoán `# term: idle` (100 tick × 10 Hz = 10 s).
#[cfg(desktop_gpu)]
const IDLE_REPORT_TICKS: u64 = 100;
/// **`KT-884`** — ô `Endpoint` `ep::PS` copy trong cspace `termsrv_desktop`
/// (`proc_termsrv::PS_EP_SLOT`) — gửi `PS_REQ_TERM` để lấy bảng TCB thật.
#[cfg(desktop_gpu)]
const PROC_EP_SLOT: u64 = 33;
/// **`KT-884`** — ô `Endpoint` reply **riêng** của termsrv cho `PS_REPLY`
/// (`proc_termsrv::PS_REPLY_SLOT`; kernel trả vào bản sao cnode gốc ô 60, không tranh `ep::REPLY`).
#[cfg(desktop_gpu)]
const PROC_REPLY_SLOT: u64 = 34;
/// **`KT-884`** — nhãn nội bộ ảnh `PS_REQ_TERM` (`proc_termsrv::PS_REQ_TERM`) — không phải ABI.
#[cfg(desktop_gpu)]
const PS_REQ_TERM: u32 = 0x60A;
/// **`KT-884`** — nhãn reply kernel (`proc_abi::PS_REPLY`) — cùng số shell `ps` đọc.
#[cfg(desktop_gpu)]
const PS_REPLY: u32 = 0x603;
/// **`KT-884`** — nhịp refresh Processes: 10 tick × 10 Hz = **1 s** `[TK]`. Chỉ 1 `NBSend` +
/// 1 `NBRecv` (Busy khi chưa có) mỗi giây — không busy-poll, không thêm `poll_gateway`.
#[cfg(desktop_gpu)]
const PROC_POLL_TICKS: u64 = 10;
/// **`KT-884`** — hạn chờ reply (2 tick) trước khi bỏ yêu cầu và gửi lại (fail-soft, không treo
/// nhịp refresh nếu một reply thất lạc).
#[cfg(desktop_gpu)]
const PROC_REPLY_WAIT_TICKS: u64 = 2;

#[cfg(desktop_gpu)]
struct Desktop {
    gpu: GpuSrv,
    gpu_bus: BarWindow<'static>,
    gpu_dma: DmaArena,
    gpu_clock: GpuClock,
    kbd_bus: BarWindow<'static>,
    kbd_dma: DmaArena,
    input: InputSrv,
    term_in: TermIn,
    /// **`KT-830`** — máy trạng thái desktop thường trú (focus/chọn/Confirm) cho phím
    /// điều hướng; panel Terminal giữ đường shell nguyên văn (xem [`Desktop::poll_keyboard`]).
    ui: DesktopState,
    /// **`KT-831`** — gateway chính thức trong guest (1 nguồn sự thật semantic + Policy/Audit).
    gw: GuestDesktop,
    /// Đệm text terminal phản chiếu cho node Terminal của gateway (không cấp phát).
    term_text: [u8; 1024],
    term_text_len: usize,
    /// **KT-831** — gộp đồng bộ terminal: `mirror` chỉ đánh dấu, mỗi vòng poll mới đẩy gateway.
    term_dirty: bool,
    /// Số bản ghi audit đã in marker `[UIGW] audit` (chỉ in phần mới).
    audit_printed: usize,
    /// Kiểu holder lease đã in marker gần nhất (`local|agent|remote|none`).
    lease_printed: &'static str,
    /// Vị trí selection Files đã in marker `native sel` (usize::MAX = chưa in).
    native_sel_printed: usize,
    /// Ticket đang mở đã in marker `confirm=pending` (`None` = chưa có/đã đóng).
    pending_printed: Option<u64>,
    /// **`KT-866`** (`D-08`) — modal Confirm hiện tại do phiếu của gateway mở (không phải UX
    /// local). Khi gateway hết TTL/huỷ phiếu ⇒ đóng modal, không để Enter rơi xuống UX local.
    confirm_from_gateway: bool,
    /// Đầu ra shell gần nhất có đang mở giữa dòng không (để marker/khung không cắt dòng text).
    serial_line_open: bool,
    flush_errors: u64,
    ioas_gpu: i64,
    ioas_kbd: i64,
    /// **`KT-840`** — con trỏ tablet (vắng/hỏng ⇒ `None`, desktop vẫn chạy bằng bàn phím).
    /// `Box` để `Desktop` (đã `Box`) không phình theo struct tablet; đo ready heap `desktop.sh`:
    /// 15.200 B (có/không tablet như nhau — phần cấp sẵn nằm trong đệm tĩnh/runtime).
    tablet: Option<Box<Tablet>>,
    /// **`KT-843`** — gen Files đổi nhưng marker `# [UIGW] files refresh gen=… n=…` chưa in
    /// (chờ `serial_line_open` đóng để không cắt dòng text shell).
    files_refresh_pending: Option<u64>,
    /// **`KT-843`** — tick 10 Hz kế tiếp được phép poll `generation()` (thưa, `FILES_POLL_TICKS`).
    next_files_poll_tick: u64,
    /// **`KT-843`** — marker `native sel=<n>` hoãn lại khi dòng shell đang mở (tránh cắt dòng).
    native_sel_pending: Option<usize>,
    /// **`KT-843`** — có sự kiện bàn phím kể từ lượt poll Files trước ⇒ hoãn 1 nhịp thưa.
    files_poll_defer: bool,
    /// **`KT-849`** — khung đang bẩn (cần vẽ lại). Đường phím/chuột/`mirror` chỉ đánh dấu; vẽ
    /// thật do `render_now` (trước marker) hoặc `render_if_quiet` (im ≥ `RENDER_QUIET_TICKS`).
    render_dirty: bool,
    /// **`KT-849`** — có phím/đầu ra/tablet mới kể từ lượt poll gateway trước (đẩy lùi vẽ thưa).
    render_activity: bool,
    /// **`KT-849`** — tick 10 Hz sớm nhất được phép vẽ thưa (0 = được phép ngay).
    next_render_tick: u64,
    /// **`KT-846b`** — transport WS trực tiếp trong guest: listener cổng 8080 + ≤3 kết nối
    /// (`socket.vidl` qua cap net cnode 46/47); logic giao thức ở `user/uigw/src/ws_guest.rs`.
    ws: Option<Box<WsIo>>,
    /// **`KT-882`** (`DM-19`) — CSPRNG của tiến trình tin cậy (`virtio-rng` U-mode qua
    /// `vifast-rngsrv`). `None` ⇔ vắng/hỏng thiết bị ⇒ auth (KT-865) **phải** từ chối mint
    /// token/pairing (fail-closed, không fallback).
    rng: Option<Box<Rngsrv>>,
    /// **`KT-841b`** — hàng marker `# [UIGW] term resize …` chờ dòng shell đóng (req cols, req
    /// rows, status, cols thực, rows thực từ `get_size` sau khi `termsrv` áp dụng). Hàng đợi
    /// theo lô: một lượt drain ngắn có thể áp nhiều yêu cầu đã `Ack`; **cấp 32 ô một lần** ở lần
    /// resize đầu (trước burst của driver) để đường nóng 0 cấp phát (heap đứng yên).
    resize_markers: Vec<(u32, u32, u32, u32, u32)>,
    /// **`KT-884`** — nhịp kế gửi `PS_REQ_TERM` (tick 10 Hz; 0 = ngay nhịp kế).
    proc_next_tick: u64,
    /// Đã gửi `PS_REQ_TERM` và đang chờ `PS_REPLY` trên [`PROC_REPLY_SLOT`].
    proc_pending: bool,
    /// Tick hết hạn chờ reply (bỏ yêu cầu thất lạc, gửi lại — fail-soft).
    proc_deadline_tick: u64,
    /// Số yêu cầu đã gửi / reply đã nhận / lỗi IPC (chẩn đoán, không phải bằng chứng đơn lẻ).
    proc_requests: u64,
    proc_replies: u64,
    proc_errors: u64,
    /// Thiếu cap/lỗi IPC không phục hồi ⇒ tắt refresh (in `# [UIGW] proc=0 …` một lần).
    proc_failed: bool,
    /// Marker `proc refresh`/`proc item` chờ in trong [`Desktop::flush_gateway_out`]
    /// (chỉ khi cây Processes đổi; 0 spam mỗi nhịp poll).
    proc_refresh_pending: Option<usize>,
}

/// `Frame.Map` một cap `Frame` 2 MiB BAR (khuôn `gpukey_qemu::map_bar_frame`).
#[cfg(desktop_gpu)]
fn d_map_bar_frame(inv: &mut SysInvoke, slot: u16, va: u64) -> Result<Claimed, u64> {
    let (_, pa) = inv.invoke(u64::from(slot), GET_ADDRESS, [0; 4])?;
    inv.invoke(u64::from(slot), MAP, [SELF_VSPACE, va, BAR_FLAGS, 0])?;
    Ok(Claimed {
        pa,
        va,
        frame_slot: u64::from(slot),
        size_bits: 21,
    })
}

/// **`KT-840`** — mở **tablet** (input thứ hai) dùng lại Frame BAR 2 MiB của bàn phím (BAR đã
/// được kernel gán tại leaf Input + 64 KiB): tìm function khác bàn phím, `bind_bar` dịch báo
/// cáo theo `delta = 64 KiB` (cùng `Claimed` ⇒ 0 Frame mới), DMA 4 KiB ở ô 44. Lỗi ⇒ `Err(tên)`
/// để caller **fail-soft** (desktop vẫn chạy bàn phím).
#[cfg(desktop_gpu)]
fn open_tablet(
    inv: &mut SysInvoke,
    caps: &BootCaps,
    ecam: &vifast_pcidrv::Ecam,
    kbd_bdf: vifast_pcidrv::scan::Bdf,
    kbd_bar: &Claimed,
    kbd_region: &'static vifast_user_abi::mmio::MmioRegion,
) -> Result<Tablet, &'static str> {
    let found = idev::find_other(ecam, vifast_pcidrv::SCAN, kbd_bdf).map_err(|e| e.name())?;
    let report = idev::report(ecam, found.bdf).map_err(|e| e.name())?;
    let pci = idev::bind_bar(&report, kbd_bar).map_err(|e| e.name())?;
    let (region_dma, dma_pa) = DmaRegion::map_from_cap(
        SELF_VSPACE,
        u64::from(D_TABLET_DMA),
        D_TABLET_DMA_VA as usize,
        D_TABLET_DMA_BYTES,
    )
    .map_err(|_| "tablet_dma")?;
    let token =
        DmaBuf::new(region_dma, 0, D_TABLET_DMA_BYTES, dma_pa).map_err(|_| "tablet_dma_buf")?;
    let (mut bus, mut dma) = idev::attach_device(kbd_region, &pci, token).map_err(|e| e.name())?;
    // Rv không IOMMU: `IOSpace.Attach` trả NotSupported ⇒ None (IOVA = PA), cùng bàn phím.
    let _ = idev::attach_optional(inv, caps, found.bdf, D_SLOT_IOS).unwrap_or(None);
    let mut input = InputSrv::new();
    input.init(&mut bus, &mut dma, &pci).map_err(|e| e.name())?;
    Ok(Tablet {
        bus,
        dma,
        input,
        pointer: PointerState::new(FB_WIDTH as u16, FB_HEIGHT as u16),
    })
}

#[cfg(desktop_gpu)]
impl Desktop {
    /// Mở GPU + bàn phím; **lỗi bất kỳ ⇒ `None`** kèm dòng `# term: desktop=0 stage=… reason=…`
    /// (fail-soft: vòng serve chạy tiếp serial-only, khác `gpukey_qemu` là `Exit`). Vẽ banner
    /// `ViFast desktop` + flush toàn khung một lần rồi in `# term: desktop=1 …`.
    fn init() -> Option<Box<Desktop>> {
        let caps = BootCaps::new(
            SELF_VSPACE as u16,
            D_RAM_UNTYPED,
            D_IRQ_CTRL,
            D_PCI_ECAM,
            D_GPU_BAR,
        );
        let mut inv = SysInvoke;
        let layout = gdev::Layout::new(D_ECAM_VA, D_GPU_BAR_VA, D_GPU_DMA_VA, 0, 0);
        let (ecam, found_gpu, report_gpu) = match gdev::probe(&mut inv, &caps, &layout) {
            Ok(triple) => triple,
            Err(error) => {
                term_line!("desktop=0 stage=probe reason={}", error.name());
                return None;
            }
        };
        // **`KT-882`** (`DM-19`) — RNG trong tiến trình tin cậy: ECAM đã map bởi probe ở trên;
        // vắng thiết bị ⇒ `None` + `# rng: no device …`, desktop vẫn chạy (auth fail-closed).
        let rng = termsrv_rng::init(&mut inv);
        let gpu_bar = match d_map_bar_frame(&mut inv, D_GPU_BAR, D_GPU_BAR_VA) {
            Ok(bar) => bar,
            Err(code) => {
                term_line!("desktop=0 stage=gpu_bar abi={}", code);
                return None;
            }
        };
        let (gpu_region_dma, gpu_dma_pa) = match DmaRegion::map_from_cap(
            SELF_VSPACE,
            u64::from(D_GPU_DMA),
            D_GPU_DMA_VA as usize,
            DMA_FRAME_BYTES,
        ) {
            Ok(pair) => pair,
            Err(error) => {
                term_line!("desktop=0 stage=gpu_dma detail={:?}", error);
                return None;
            }
        };
        let gpu_token = match DmaBuf::new(gpu_region_dma, 0, DMA_FRAME_BYTES, gpu_dma_pa) {
            Ok(token) => token,
            Err(error) => {
                term_line!("desktop=0 stage=gpu_dma_buf detail={:?}", error);
                return None;
            }
        };
        let reserved = gdev::Reserved {
            bar: gpu_bar,
            token: gpu_token,
            dma_pa: gpu_dma_pa,
        };
        let pci_gpu = match gdev::bind_bar(&report_gpu, &reserved.bar) {
            Ok(pci) => pci,
            Err(error) => {
                term_line!("desktop=0 stage=gpu_bind reason={}", error.name());
                return None;
            }
        };
        let gpu_region_owned = match gdev::bar_region(&reserved.bar) {
            Ok(region) => region,
            Err(error) => {
                term_line!("desktop=0 stage=gpu_region reason={}", error.name());
                return None;
            }
        };
        // `BarWindow<'a>` mượn region ⇒ leak region một lần lúc khởi tạo (tiến trình thường
        // trú, không bao giờ unmap) để cửa sổ sống tới suốt vòng serve.
        let gpu_region: &'static _ = Box::leak(Box::new(gpu_region_owned));
        let (mut gpu_bus, mut gpu_dma) =
            match gdev::attach_device(gpu_region, &pci_gpu, reserved.token) {
                Ok(pair) => pair,
                Err(error) => {
                    term_line!("desktop=0 stage=gpu_attach reason={}", error.name());
                    return None;
                }
            };
        let ioas_gpu =
            gdev::attach_optional(&mut inv, &caps, found_gpu.bdf, D_SLOT_IOS).unwrap_or(None);
        let mut gpu_clock = GpuClock::new(D_GPU_SPINS);
        let mut gpu = match GpuSrv::init(&mut gpu_bus, &mut gpu_dma, &mut gpu_clock, &pci_gpu) {
            Ok(gpu) => gpu,
            Err(error) => {
                term_line!(
                    "desktop=0 stage=gpu_init reason={} detail={}",
                    error.name(),
                    error.detail()
                );
                return None;
            }
        };
        if let Err(error) = gpu.display_info(&mut gpu_bus, &mut gpu_dma, &mut gpu_clock) {
            term_line!(
                "desktop=0 stage=display_info reason={} detail={}",
                error.name(),
                error.detail()
            );
            return None;
        }
        if let Err(error) = gpu.create_2d(&mut gpu_bus, &mut gpu_dma, &mut gpu_clock) {
            term_line!(
                "desktop=0 stage=create_2d reason={} detail={}",
                error.name(),
                error.detail()
            );
            return None;
        }
        if let Err(error) = gpu.attach_backing(&mut gpu_bus, &mut gpu_dma, &mut gpu_clock) {
            term_line!(
                "desktop=0 stage=attach_backing reason={} detail={}",
                error.name(),
                error.detail()
            );
            return None;
        }
        if let Err(error) = gpu.set_scanout(&mut gpu_bus, &mut gpu_dma, &mut gpu_clock) {
            term_line!(
                "desktop=0 stage=set_scanout reason={} detail={}",
                error.name(),
                error.detail()
            );
            return None;
        }
        // ---- bàn phím (chuỗi init chép `gpukey_qemu` mục (2)) -------------------------
        let kbd = match idev::find(&ecam, vifast_pcidrv::SCAN) {
            Ok(found) => found,
            Err(error) => {
                term_line!("desktop=0 stage=kbd_find detail={}", error.detail());
                return None;
            }
        };
        let report_kbd = match idev::report(&ecam, kbd.bdf) {
            Ok(report) => report,
            Err(error) => {
                term_line!(
                    "desktop=0 stage=kbd_report reason={} detail={}",
                    error.name(),
                    error.detail()
                );
                return None;
            }
        };
        let kbd_bar = match d_map_bar_frame(&mut inv, D_INPUT_BAR, D_INPUT_BAR_VA) {
            Ok(bar) => bar,
            Err(code) => {
                term_line!("desktop=0 stage=kbd_bar abi={}", code);
                return None;
            }
        };
        let pci_kbd = match idev::bind_bar(&report_kbd, &kbd_bar) {
            Ok(pci) => pci,
            Err(error) => {
                term_line!("desktop=0 stage=kbd_bind reason={}", error.name());
                return None;
            }
        };
        let kbd_region_owned = match idev::bar_region(&kbd_bar) {
            Ok(region) => region,
            Err(error) => {
                term_line!("desktop=0 stage=kbd_region reason={}", error.name());
                return None;
            }
        };
        let kbd_region: &'static _ = Box::leak(Box::new(kbd_region_owned));
        // KT-831: DMA bàn phím dùng frame boot cấp sẵn ở slot 41 (không retype runtime).
        let kbd_dma_slot = D_SLOT_INPUT_DMA;
        let (kbd_region_dma, kbd_dma_pa) = match DmaRegion::map_from_cap(
            SELF_VSPACE,
            kbd_dma_slot,
            D_INPUT_DMA_VA as usize,
            D_INPUT_DMA_BYTES,
        ) {
            Ok(pair) => pair,
            Err(error) => {
                term_line!("desktop=0 stage=kbd_dma detail={:?}", error);
                return None;
            }
        };
        let kbd_token = match DmaBuf::new(kbd_region_dma, 0, D_INPUT_DMA_BYTES, kbd_dma_pa) {
            Ok(token) => token,
            Err(error) => {
                term_line!("desktop=0 stage=kbd_dma_buf detail={:?}", error);
                return None;
            }
        };
        let (mut kbd_bus, mut kbd_dma) = match idev::attach_device(kbd_region, &pci_kbd, kbd_token)
        {
            Ok(pair) => pair,
            Err(error) => {
                term_line!("desktop=0 stage=kbd_attach reason={}", error.name());
                return None;
            }
        };
        let ioas_kbd = idev::attach_optional(&mut inv, &caps, kbd.bdf, D_SLOT_IOS).unwrap_or(None);
        let mut input = InputSrv::new();
        if let Err(error) = input.init(&mut kbd_bus, &mut kbd_dma, &pci_kbd) {
            term_line!(
                "desktop=0 stage=kbd_init reason={} detail={}",
                error.name(),
                error.detail()
            );
            return None;
        }
        // ---- **`KT-840`** tablet (input thứ hai) — fail-soft: vắng/hỏng ⇒ log + không con trỏ.
        let tablet = match open_tablet(&mut inv, &caps, &ecam, kbd.bdf, &kbd_bar, kbd_region) {
            Ok(tablet) => Some(Box::new(tablet)),
            Err(reason) => {
                term_line!("desktop: tablet=0 reason={}", reason);
                None
            }
        };
        // **KT-835** — map buffer `fs.vidl` một lần, dựng Files backend TRƯỚC `Gateway::new`
        // (sau KT-831 `Gateway` không mở `tree_mut()`): `DesktopBackend::init` cần đọc `/` thật.
        let termsrv_audit::Prepared { files, mapped } = termsrv_audit::prepare();
        let gw = match files {
            Some(files) => GuestDesktop::new_with_files(files),
            None => GuestDesktop::new(),
        };
        let mut desktop = Box::new(Desktop {
            gpu,
            gpu_bus,
            gpu_dma,
            gpu_clock,
            kbd_bus,
            kbd_dma,
            input,
            tablet,
            term_in: TermIn::new(),
            ui: DesktopState::new(),
            gw,
            term_text: [0u8; 1024],
            term_text_len: 0,
            term_dirty: false,
            audit_printed: 0,
            lease_printed: "",
            native_sel_printed: usize::MAX,
            pending_printed: None,
            confirm_from_gateway: false,
            serial_line_open: false,
            flush_errors: 0,
            ioas_gpu: match ioas_gpu {
                Some(domain) => domain as i64,
                None => -1,
            },
            ioas_kbd: match ioas_kbd {
                Some(domain) => domain as i64,
                None => -1,
            },
            files_refresh_pending: None,
            next_files_poll_tick: 0,
            native_sel_pending: None,
            files_poll_defer: false,
            render_dirty: false,
            render_activity: false,
            next_render_tick: 0,
            // **`KT-846b`** — cấp trễ ở lần poll WS đầu (boot không tốn heap/stack WS).
            ws: None,
            rng,
            resize_markers: Vec::new(),
            proc_next_tick: 0,
            proc_pending: false,
            proc_deadline_tick: 0,
            proc_requests: 0,
            proc_replies: 0,
            proc_errors: 0,
            proc_failed: false,
            proc_refresh_pending: None,
        });
        // KT-831: seed terminal text + phát snapshot gateway ban đầu ra serial (COBS).
        desktop.append_term_text(b"ViFast desktop\n");
        desktop.flush_terminal_to_gateway();
        desktop.flush_gateway_out();
        // **`KT-742`** — cài sink audit bền **sau** khi `GuestDesktop` đã dựng (`gw` đã `pub`);
        // buffer ô 32 đã được `prepare()` map (KT-835). Fail-soft: map/store lỗi ⇒ không cài sink, vẫn chạy desktop;
        // marker chẩn đoán (`audit-fs`/`audit-recover`) **không** chứa token `audit-durable`.
        match termsrv_audit::attach_audit(&mut desktop.gw, mapped) {
            Ok(attached) => {
                uigw_line!(
                    "audit-recover records={} torn={} corrupt={}",
                    attached.records,
                    attached.torn as u8,
                    attached.corrupt
                );
            }
            Err(error) => {
                uigw_line!("audit-fs ok=0 err={}", error.slug());
            }
        }
        Some(desktop)
    }

    /// **KT-831** — marker `[UIGW] ready heap=<used>/<cap>` sau khi desktop dựng xong.
    fn emit_ready(&self) {
        let (used, cap) = vifast_user_abi::heap::heap_stats();
        uigw_line!("ready heap={}/{}", used, cap);
    }

    fn actor_name(actor: Actor) -> &'static str {
        match actor {
            Actor::Local => "local",
            Actor::Agent(_) => "agent",
            Actor::Remote(_) => "remote",
        }
    }

    /// In marker audit mới (từ AuditLog guest) — `seq/actor/op/decision/reason/ticket`.
    fn emit_audit_markers(&mut self) {
        let total = self.gw.audit_log().len();
        if total <= self.audit_printed {
            return;
        }
        let entries = self.gw.audit_log();
        for e in &entries[self.audit_printed..] {
            let actor = Self::actor_name(e.actor);
            let (mut op, decision, reason, ticket) = match &e.outcome {
                AuditOutcome::Allowed => ("action", "allow", "-", None),
                AuditOutcome::LeaseGranted => ("req_write", "allow", "-", None),
                AuditOutcome::PendingConfirm(t) => ("action", "pending", "-", Some(*t)),
                AuditOutcome::Confirmed(t) => ("action", "approved", "-", Some(*t)),
                AuditOutcome::ConfirmDenied(t) => ("action", "rejected", "-", Some(*t)),
                AuditOutcome::Rejected(r) => ("action", "deny", *r, None),
            };
            if e.summary == "request_write" {
                op = "req_write";
            } else if e.summary == "confirm" {
                op = "confirm";
            }
            match ticket {
                Some(t) => uigw_line!(
                    "audit seq={} actor={} op={} decision={} reason={} ticket={}",
                    e.seq,
                    actor,
                    op,
                    decision,
                    reason,
                    t
                ),
                None => uigw_line!(
                    "audit seq={} actor={} op={} decision={} reason={} ticket=-",
                    e.seq,
                    actor,
                    op,
                    decision,
                    reason
                ),
            }
        }
        self.audit_printed = total;
    }

    /// **`KT-742`** — in marker `# [UIGW] audit-durable seq=<record_seq> ok=1` (hoặc `ok=0
    /// err=<slug>`) cho các bản ghi sink đã `write+sync` xong; FIFO; 0 cấp phát. Gate
    /// `serial_line_open` do [`Desktop::flush_gateway_out`] giữ như mọi marker `[UIGW]`.
    fn emit_durable_markers(&mut self) {
        while let Some((seq, ok, err)) = termsrv_audit::pop_marker() {
            if ok {
                uigw_line!("audit-durable seq={} ok=1", seq);
            } else {
                uigw_line!(
                    "audit-durable seq={} ok=0 err={}",
                    seq,
                    termsrv_audit::err_slug(err)
                );
            }
        }
    }

    /// In marker khi holder lease đổi (`local|agent|remote|none`).
    fn emit_lease_marker(&mut self) {
        let kind = self.gw.lease_kind();
        if kind != self.lease_printed {
            uigw_line!("lease holder={} seq={}", kind, self.gw.seq());
            self.lease_printed = kind;
        }
    }

    /// In `confirm=pending ticket=<t>` đúng một lần khi gateway mở phiếu mới.
    fn emit_pending_marker(&mut self) {
        let cur = self.gw.pending_confirm().map(|p| p.ticket);
        if let Some(t) = cur {
            if self.pending_printed != Some(t) {
                uigw_line!("confirm=pending ticket={}", t);
                self.pending_printed = Some(t);
            }
        } else {
            self.pending_printed = None;
        }
    }

    /// In `# [UIGW] stats audit=… seq=… heap=<used>/<cap>` (đo để chống OOM bump heap).
    fn emit_stats(&self) {
        let (used, cap) = vifast_user_abi::heap::heap_stats();
        uigw_line!(
            "stats audit={} seq={} heap={}/{}",
            self.gw.audit_len(),
            self.gw.seq(),
            used,
            cap
        );
    }

    /// KT-831: đẩy mọi khung COBS (Event) của gateway ra serial.
    fn flush_gateway_out(&mut self) {
        // Text shell và khung/marker dùng chung UART; nếu dòng output đang mở thì hoãn hết
        // (khung + marker `[UIGW]`) tới khi shell in newline, tránh cắt `# shell: …`/`shell>`.
        if self.serial_line_open {
            return;
        }
        if let Some(next) = self.native_sel_pending.take() {
            if self.native_sel_printed != next {
                uigw_line!("native sel={}", next);
                self.native_sel_printed = next;
            }
        }
        let audit_before = self.gw.audit_len();
        let lease_before = self.lease_printed;
        let pending_before = self.pending_printed;
        self.emit_audit_markers();
        self.emit_durable_markers();
        self.emit_pending_marker();
        self.emit_lease_marker();
        // **`KT-841b`** — marker resize sau khi authority `termsrv` áp dụng (kèm size thực).
        // Nhiều yêu cầu có thể được áp trong một lượt drain ngắn ⇒ in **mọi** marker chờ.
        let mut resize_emitted = false;
        for i in 0..self.resize_markers.len() {
            let (cols, rows, status, actual_cols, actual_rows) = self.resize_markers[i];
            uigw_line!(
                "term resize cols={} rows={} status={} size={}x{}",
                cols,
                rows,
                status,
                actual_cols,
                actual_rows
            );
            resize_emitted = true;
        }
        self.resize_markers.clear();
        let emitted = self.gw.has_out();
        if emitted {
            self.gw.flush_out(|bytes| vifast_user_abi::put(bytes));
        }
        // Giữ marker text thẳng hàng dòng: COBS là byte nhị phân trên cùng UART.
        if emitted {
            vifast_user_abi::put(b"\n");
        }
        // Chỉ in stats khi có hoạt động thật (khung/marker/audit/lease/pending đổi) — tránh
        // spam mỗi vòng poll (hàng chục nghìn dòng) và tránh cắt dòng text shell.
        let mut activity = emitted
            || resize_emitted
            || self.gw.audit_len() != audit_before
            || self.lease_printed != lease_before
            || self.pending_printed != pending_before;
        // **`KT-843`** (`DM-06`) — marker gen Files đổi (in sau khung COBS + newline; 0 alloc).
        if let Some(generation) = self.files_refresh_pending.take() {
            uigw_line!("files refresh gen={} n={}", generation, self.file_count());
            activity = true;
        }
        // **`KT-884`** — marker refresh Processes: chỉ in khi cây đổi (nguồn: `PS_REPLY` thật).
        if let Some(n) = self.proc_refresh_pending.take() {
            uigw_line!("proc refresh n={} seq={}", n, self.gw.seq());
            for i in 0..n {
                if let Some(label) = self.gw.process_label(i) {
                    uigw_line!("proc item i={} {}", i, label);
                }
            }
            activity = true;
        }
        if activity {
            self.emit_stats();
        }
    }

    fn file_count(&self) -> usize {
        self.gw.file_count()
    }

    fn panel_counts(&self) -> [usize; PANEL_COUNT] {
        // Terminal 0 (shell input), Files = dynamic, Processes = dynamic (KT-884: mục thật
        // từ `PS_REPLY` qua `GuestDesktop::process_count`, ≤ 8 ô — không fixture).
        [0, self.file_count(), self.gw.process_count()]
    }

    fn panel_index_for_node(&self, node: Option<u32>) -> (usize, usize) {
        if let Some(n) = node {
            if let Some(i) = self.gw.file_index(n) {
                return (PANEL_FILES, i);
            }
        }
        let count = self.gw.file_count();
        let sel = if count == 0 {
            0
        } else {
            self.ui.selected[PANEL_FILES].min(count - 1)
        };
        (PANEL_FILES, sel)
    }

    fn sync_selection_from_gateway(&mut self) {
        let count = self.gw.file_count();
        let mut next = self.ui.selected[PANEL_FILES];
        if count == 0 {
            next = 0;
        } else if let Some(sel) = self.gw.selected_file_node() {
            if let Some(i) = self.gw.file_index(sel) {
                next = i;
            } else if next >= count {
                next = count - 1;
            }
        } else if next >= count {
            next = count - 1;
        }
        self.ui.selected[PANEL_FILES] = next;
        if self.native_sel_printed != next {
            if self.serial_line_open {
                self.native_sel_pending = Some(next);
            } else {
                uigw_line!("native sel={}", next);
                self.native_sel_printed = next;
            }
        }
    }

    /// Đồng bộ confirm từ gateway vào DesktopState để renderer vẽ hộp thoại trên QEMU.
    fn sync_confirm_from_gateway(&mut self) {
        if let Some(p) = self.gw.pending_confirm() {
            if self.ui.confirm.is_none() {
                let (panel, index) = self.panel_index_for_node(p.node);
                self.ui.confirm = Some(ConfirmState { panel, index });
                self.ui.focus = PANEL_FILES;
                self.confirm_from_gateway = true;
            }
        } else if self.confirm_from_gateway {
            // **`KT-866`** (`D-08`) — phiếu gateway đã hết TTL/bị huỷ: đóng modal. Không để
            // Enter rơi xuống UX local (`ConfirmAccepted` có thể xoá tệp ngoài ý muốn).
            self.ui.confirm = None;
            self.confirm_from_gateway = false;
        }
    }

    /// Vẽ toàn khung desktop đa panel (renderer 0-heap) + flush toàn bộ.
    /// **`KT-840`**: màn hình guest giờ là **desktop 3 panel thật** (`render_desktop_static`),
    /// không còn đường terminal-only `Term::render`.
    fn flush_full(&mut self, _term: &mut Term) -> Result<(), ()> {
        self.render_desktop_full()
    }

    /// Render+flush toàn bộ màn hình theo trạng thái gateway + DesktopState hiện tại.
    fn render_desktop_full(&mut self) -> Result<(), ()> {
        // KT-831: không sync selection từ gateway (gateway là no-op cho terminal/select)
        // để ui.selected giữ giá trị do on_key đặt.
        self.sync_confirm_from_gateway();
        let nodes = TreeNodes(self.gw.tree());
        // **`KT-842`** — Editor (nếu mở) mượn thẳng buffer cố định của `GuestDesktop`.
        let editor = if self.gw.editor_open() {
            Some(EditorPane {
                path: self.gw.editor_path(),
                text: self.gw.editor_text(),
                dirty: self.gw.editor_dirty(),
                status: self.gw.editor_status(),
            })
        } else {
            None
        };
        let screen = &mut self.gpu_dma.bytes()[FB_OFFSET..FB_OFFSET + FB_BYTES];
        render_desktop_static(
            screen,
            FB_WIDTH as usize,
            FB_HEIGHT as usize,
            FB_STRIDE,
            &nodes,
            "ViFastOS Desktop",
            &self.ui,
            editor.as_ref(),
        )
        .map_err(|_| ())?;
        self.gpu_dma.sync_for_device(FB_OFFSET, FB_BYTES);
        self.gpu
            .flush(
                Rect::full(FB_WIDTH, FB_HEIGHT),
                &mut self.gpu_bus,
                &mut self.gpu_dma,
                &mut self.gpu_clock,
            )
            .map_err(|_| ())?;
        Ok(())
    }

    /// Cập nhật text terminal (đệm cố định) và đồng bộ node Terminal trong gateway.
    fn append_term_text(&mut self, bytes: &[u8]) {
        for &b in bytes {
            if self.term_text_len >= self.term_text.len() {
                // trượt cửa sổ: bỏ nửa đầu, giữ nửa cuối
                let keep = self.term_text.len() / 2;
                let start = self.term_text_len - keep;
                let mut i = 0;
                while i < keep {
                    self.term_text[i] = self.term_text[start + i];
                    i += 1;
                }
                self.term_text_len = keep;
            }
            let ch = if b == b'\n' || b == b'\r' || (b >= 0x20 && b < 0x7f) {
                b
            } else {
                b'.'
            };
            self.term_text[self.term_text_len] = ch;
            self.term_text_len += 1;
        }
        // KT-831: gộp đồng bộ terminal — `mirror` chỉ đánh dấu; mỗi vòng poll mới đẩy gateway
        // (tái dùng `String` của Node Terminal, không cấp phát lại mỗi chunk).
        self.term_dirty = true;
    }

    /// KT-831: đẩy text terminal đã gộp vào gateway (delta `Upsert` + `seq`).
    fn flush_terminal_to_gateway(&mut self) {
        if !self.term_dirty {
            return;
        }
        // KT-831: gộp theo **prompt** `shell>\n` — vừa bảo đảm ranh giới dòng (khung COBS không
        // cắt text shell), vừa gộp mọi chunk output của một lệnh/boot thành **một** Upsert
        // (heap bump 64 KiB không chịu nổi 1 event/chunk).
        const PROMPT: &[u8] = b"shell>\n";
        let len = self.term_text_len;
        if len < PROMPT.len() || &self.term_text[len - PROMPT.len()..len] != PROMPT {
            return;
        }
        let text = core::str::from_utf8(&self.term_text[..self.term_text_len]).unwrap_or("");
        self.gw.set_terminal_text(text);
        self.term_dirty = false;
    }

    /// **`KT-841b`** — chỉ **cập nhật tick gateway** (rate-limit/lease TTL) trước khi drain ring.
    /// KHÔNG gọi `poll_files_generation` (fs.vidl): lần poll Files phải chạy **sau**
    /// `poll_keyboard` để cờ `files_poll_defer` (KT-843) hoãn nó khi có phím — nếu không, IPC fs
    /// làm đầy 16 đệm `virtio-input` và QEMU huỷ lô phím kế tiếp (đo được: Editor check 5 mất
    /// `Alt+C`/các phím sau `Ctrl+S`, `files refresh` chạy ngay trong lúc Editor mở).
    fn refresh_gateway_tick(&mut self) {
        let r = syscall7(SYS_CLOCK_READ, 0, 0, 0, 0, 0, 0);
        if r[0] == 0 {
            self.gw.tick(r[1] / 100_000_000);
        }
    }

    /// **`KT-849`** — đánh dấu khung bẩn + có hoạt động (đẩy lùi vẽ thưa).
    fn mark_render_dirty(&mut self) {
        self.render_dirty = true;
        self.render_activity = true;
    }

    /// **`KT-849`** — vẽ khung **ngay** (trước marker harness chờ). Harness chỉ gửi lô phím kế
    /// sau khi thấy marker ⇒ lúc vẽ không có lô phím mới, 16 đệm `virtio-input` không tràn.
    fn render_now(&mut self) {
        let _ = self.render_desktop_full();
        self.render_dirty = false;
    }

    /// **`KT-849`** — vẽ thưa: chỉ khi khung bẩn và bàn phím/đầu ra/tablet đã im
    /// ≥ [`RENDER_QUIET_TICKS`]; mỗi hoạt động mới lại đẩy lùi mốc.
    fn render_if_quiet(&mut self, tick: u64) {
        if self.render_activity {
            self.render_activity = false;
            self.next_render_tick = tick.saturating_add(RENDER_QUIET_TICKS);
        }
        if self.render_dirty && tick >= self.next_render_tick {
            let _ = self.render_desktop_full();
            self.render_dirty = false;
        }
    }

    /// KT-831: một vòng poll gateway — tick TTL, đẩy terminal gộp, xuất khung + marker.
    ///
    /// **`KT-849`** — nhận `srv`/`input_bytes` để vét bàn phím ngay **trước và sau** mỗi IPC
    /// dài (fs `generation()` ~150 ms yên máy, `poll_ws` ~100 ms/lượt): phím tới trong lúc chờ
    /// IPC không nằm lại trong 16 đệm `virtio-input` rồi bị QEMU huỷ cả lô.
    fn poll_gateway(&mut self, srv: &mut TermSrv, input_bytes: &mut u64) -> u64 {
        let mut tick_now = 0u64;
        let r = syscall7(SYS_CLOCK_READ, 0, 0, 0, 0, 0, 0);
        if r[0] == 0 {
            let tick = r[1] / 100_000_000;
            tick_now = tick;
            // `LEASE_TTL=150` tick × 10 Hz = 15 s.
            self.gw.tick(tick);
            // **`KT-843`** — poll `generation()` thưa (1 IPC); chỉ refresh khi gen đổi.
            let mut ws_defer_this_tick = false;
            if tick >= self.next_files_poll_tick {
                // **`KT-849`** — vét bàn phím ngay trước khi quyết định: phím tới sau lượt
                // `poll_keyboard` của vòng serve (nhưng trước lúc gọi fs IPC) vẫn được thấy ⇒
                // hoãn fs/ws poll thay vì làm tràn đệm lúc driver còn đang gửi lô.
                self.poll_keyboard(srv, input_bytes);
                if self.files_poll_defer {
                    // Đang có bàn phím (gồm HMP sendkey giữ phím ~100 ms): nhường input trước,
                    // không để refresh fs.vidl làm đầy 16 đệm virtio-input rồi QEMU huỷ lô.
                    self.files_poll_defer = false;
                    self.next_files_poll_tick = tick.saturating_add(FILES_QUIET_TICKS);
                    // **`KT-841b`** — cùng lý do, hoãn luôn `poll_ws` (socket IPCs) ở tick
                    // "nhường bàn phím" này: trên nền KT-846b, WS poll trước đây chạy ngay sau
                    // file poll đã hoãn và vẫn đủ làm QEMU huỷ lô phím sau Ctrl+S (Editor check 5
                    // đỏ); WS poll lại ở tick sau (last_tick cũ ⇒ need_ws). WS vẫn chạy 10 Hz.
                    ws_defer_this_tick = true;
                } else {
                    self.next_files_poll_tick = tick.saturating_add(FILES_POLL_TICKS);
                    let generation = self.gw.poll_files_generation();
                    // **`KT-849`** — vét bàn phím ngay sau IPC fs: driver HMP gửi lô kế trong
                    // lúc `termsrv` chặn chờ `fs`; không vét thì lô đó nằm lại tới 16 đệm.
                    self.poll_keyboard(srv, input_bytes);
                    if let Some(generation) = generation {
                        // Danh sách có thể đã ngắn lại (xoá từ shell) ⇒ kẹp lại index chọn Native.
                        self.sync_selection_from_gateway();
                        self.files_refresh_pending = Some(generation);
                    }
                }
            }
            // **`KT-846b`** — WS server trong guest: poll thưa 1 lần/tick (10 Hz) — accept ≤3
            // kết nối, recv/send `socket.vidl`, handshake/khung qua `GuestDesktop::ws_*`.
            let need_ws = self.ws.as_ref().is_none_or(|ws| ws.last_tick != tick);
            if need_ws && !ws_defer_this_tick {
                if self.ws.is_none() {
                    self.ws = Some(Box::new(WsIo::new()));
                }
                if let Some(ws) = self.ws.as_mut() {
                    ws.last_tick = tick;
                }
                // **`KT-849`** — vét bàn phím trước/sau lượt WS (nhiều `socket.vidl` IPC/blượt).
                self.poll_keyboard(srv, input_bytes);
                self.poll_ws(srv, input_bytes);
                self.poll_keyboard(srv, input_bytes);
            }
            // **`KT-884`** — nhịp refresh Processes (1 s): `NBSend(PS_REQ_TERM)` + `NBRecv`
            // không chặn; chỉ refresh cây Gateway khi nhận `PS_REPLY` (không thêm poll/không
            // đụng nhịp idle KT-858).
            self.poll_processes(tick);
            // **`KT-849`** — vẽ khung thưa sau khi đã im; xong trước khi in marker của lượt này
            // để ảnh/scanout khớp trạng thái mà harness đọc từ marker.
            self.render_if_quiet(tick);
        }
        self.flush_terminal_to_gateway();
        self.flush_gateway_out();
        tick_now
    }

    /// **`KT-884`** — một nhịp poll nguồn process thật (`PS_REQ_TERM` → `PS_REPLY` trên endpoint
    /// reply riêng của termsrv). Không chặn: `NBSend` (hỏng thiếu cap ⇒ tắt refresh một lần), mỗi
    /// nhịp `NBRecv` (Busy 14 = chưa có reply); nhận reply ⇒ giải mã 4 word (`PS_PANEL_MAX` = 8
    /// ô) và `GuestDesktop::refresh_processes` (chỉ sửa cây khi nhãn/số mục đổi). Reply thất lạc
    /// quá `PROC_REPLY_WAIT_TICKS` ⇒ bỏ và gửi lại (fail-soft, không treo nhịp).
    fn poll_processes(&mut self, tick: u64) {
        if self.proc_failed {
            return;
        }
        if self.proc_pending && tick >= self.proc_deadline_tick {
            // Không có reply trong hạn: bỏ yêu cầu cũ, nhịp kế gửi lại (không chặn vòng chính).
            self.proc_pending = false;
            self.proc_errors += 1;
            self.proc_next_tick = tick;
        }
        if self.proc_pending {
            let r = nb_recv(PROC_REPLY_SLOT);
            if r[0] == 0 {
                let label = (r[2] & 0xF_FFFF) as u32;
                let length = ((r[2] >> 28) & 0x7F) as u8;
                self.proc_pending = false;
                if label == PS_REPLY && length >= 2 {
                    let words = [
                        r[3],
                        r[4],
                        if length >= 3 { r[5] } else { 0 },
                        if length >= 4 { r[6] } else { 0 },
                    ];
                    let (entries, n) = decode_ps_reply(&words);
                    self.proc_replies += 1;
                    if self.gw.refresh_processes(&entries, n) {
                        self.proc_refresh_pending = Some(n);
                        self.mark_render_dirty();
                    }
                } else {
                    self.proc_errors += 1;
                }
                self.proc_next_tick = tick.saturating_add(PROC_POLL_TICKS);
            } else if r[0] != 14 {
                // Lỗi IPC thật (không phải Busy = chưa có message): đếm, thử lại nhịp kế.
                self.proc_errors += 1;
                self.proc_pending = false;
                self.proc_next_tick = tick.saturating_add(PROC_POLL_TICKS);
            }
        }
        if !self.proc_pending && tick >= self.proc_next_tick {
            set_send_caps(&[]);
            let r = syscall7(
                SYS_NB_SEND,
                PROC_EP_SLOT,
                info(PS_REQ_TERM, 0, false, 4),
                0,
                0,
                0,
                0,
            );
            if r[0] == 0 {
                self.proc_requests += 1;
                self.proc_pending = true;
                self.proc_deadline_tick = tick.saturating_add(PROC_REPLY_WAIT_TICKS);
            } else if r[0] != 14 {
                // Thiếu cap `ep::PS` (kernel fail-soft) ⇒ tắt nguồn process, desktop vẫn chạy.
                self.proc_failed = true;
                uigw_line!("proc=0 stage=send err={}", r[0]);
            }
        }
    }

    /// **`KT-846b`** — mở listener WS cổng 8080 một lần (`open(proto=1 TCP)` + `listen`).
    /// Hỏng/vắng cap net ⇒ `failed=1` + marker `ok=0`; desktop vẫn chạy (fail-soft).
    fn ws_setup(&mut self) {
        let (ready, failed) = match &self.ws {
            Some(ws) => (ws.ready, ws.failed),
            None => (false, false),
        };
        if ready || failed {
            return;
        }
        let deadline = ws_now_ns().saturating_add(WS_CALL_DEADLINE_NS);
        let Some(open) = ws_net_call(socket::METHOD_OPEN, 2, [1, 0, 0, 0], None, deadline) else {
            if let Some(ws) = self.ws.as_mut() {
                ws.failed = true;
            }
            uigw_line!("ws listen port={} ok=0 stage=open", WS_LISTEN_PORT);
            return;
        };
        let code = open & 0xff;
        let listener = open >> 8;
        if code != 0 || listener == 0 {
            if let Some(ws) = self.ws.as_mut() {
                ws.failed = true;
            }
            uigw_line!(
                "ws listen port={} ok=0 stage=open code={}",
                WS_LISTEN_PORT,
                code
            );
            return;
        }
        let Some(list) = ws_net_call(
            socket::METHOD_LISTEN,
            3,
            [u64::from(listener), u64::from(WS_LISTEN_PORT), 4, 0],
            None,
            deadline,
        ) else {
            let _ = ws_net_call(
                socket::METHOD_CLOSE,
                1,
                [u64::from(listener), 0, 0, 0],
                None,
                deadline,
            );
            if let Some(ws) = self.ws.as_mut() {
                ws.failed = true;
            }
            uigw_line!("ws listen port={} ok=0 stage=listen", WS_LISTEN_PORT);
            return;
        };
        if list & 0xff != 0 {
            let _ = ws_net_call(
                socket::METHOD_CLOSE,
                1,
                [u64::from(listener), 0, 0, 0],
                None,
                deadline,
            );
            if let Some(ws) = self.ws.as_mut() {
                ws.failed = true;
            }
            uigw_line!(
                "ws listen port={} ok=0 stage=listen code={}",
                WS_LISTEN_PORT,
                list & 0xff
            );
            return;
        }
        if let Some(ws) = self.ws.as_mut() {
            ws.listener = listener;
            ws.ready = true;
        }
        uigw_line!("ws listen port={} ok=1", WS_LISTEN_PORT);
    }

    /// Đóng một slot WS: `close` handle netsrv + `Gateway::disconnect` (nhả lease ngay nếu owner).
    fn ws_close_slot(&mut self, slot: usize, handle: u32, deadline: u64, reason: &str) {
        let _ = ws_net_call(
            socket::METHOD_CLOSE,
            1,
            [u64::from(handle), 0, 0, 0],
            None,
            deadline,
        );
        self.gw.ws_close(slot as u8);
        let clients = match self.ws.as_mut() {
            Some(ws) => {
                ws.handles[slot] = 0;
                (0..WS_MAX_CLIENTS).filter(|i| ws.handles[*i] != 0).count()
            }
            None => 0,
        };
        uigw_line!(
            "ws close slot={} handle={} reason={} clients={}",
            slot,
            handle,
            reason,
            clients
        );
    }

    /// Đọc HTTP Upgrade (≤1 s, 64 B/lời `recv`) rồi giao `GuestDesktop::ws_handshake` (101/403).
    fn ws_handshake_slot(&mut self, slot: usize, handle: u32) {
        let deadline = ws_now_ns().saturating_add(WS_HANDSHAKE_DEADLINE_NS);
        let hsbuf_cap = self.ws.as_ref().map(|ws| ws.hsbuf.len()).unwrap_or(0);
        let mut len = 0usize;
        let mut closed = false;
        loop {
            if hsbuf_cap == 0 {
                closed = true;
                break;
            }
            let have_header = self
                .ws
                .as_ref()
                .is_some_and(|ws| ws_header_end(&ws.hsbuf[..len]).is_some());
            if have_header || len >= hsbuf_cap {
                break;
            }
            let mut chunk = [0u8; WS_NET_CHUNK];
            match ws_recv_chunk(handle, &mut chunk, deadline) {
                Some(n) if n > 0 => {
                    if let Some(ws) = self.ws.as_mut() {
                        let take = n.min(ws.hsbuf.len() - len);
                        ws.hsbuf[len..len + take].copy_from_slice(&chunk[..take]);
                        len += take;
                    }
                }
                Some(0) => {
                    // Chưa có byte: peer đóng (poll bit 2 = CLOSED) hay chờ tiếp.
                    if let Some(word) = ws_net_call(
                        socket::METHOD_POLL,
                        1,
                        [u64::from(handle), 0, 0, 0],
                        None,
                        deadline,
                    ) {
                        if word & 0xff != 0 || ((word >> 8) & 4) != 0 {
                            closed = true;
                            break;
                        }
                    } else {
                        closed = true;
                        break;
                    }
                    if ws_now_ns() >= deadline {
                        break;
                    }
                    ws_yield();
                }
                _ => {
                    closed = true;
                    break;
                }
            }
            if ws_now_ns() >= deadline {
                break;
            }
        }
        if closed && len == 0 {
            // Peer đóng trước khi gửi HTTP — không cần 403, nhả slot ngay.
            self.ws_close_slot(slot, handle, deadline, "handshake-eof");
            return;
        }
        let result = {
            let Some(ws) = self.ws.as_ref() else {
                return;
            };
            self.gw.ws_handshake(slot as u8, &ws.hsbuf[..len])
        };
        match result {
            Ok(()) => {
                let actor = self.gw.ws_actor(slot as u8);
                let client = self.gw.ws_client_id(slot as u8).unwrap_or(0);
                let (kind, id) = match actor {
                    Some(Actor::Remote(i)) => ("remote", i),
                    Some(Actor::Agent(i)) => ("agent", i),
                    Some(Actor::Local) => ("local", 0),
                    None => ("none", 0),
                };
                uigw_line!(
                    "ws hello slot={} actor={} id={} client={}",
                    slot,
                    kind,
                    id,
                    client
                );
            }
            Err(reason) => {
                uigw_line!("ws reject slot={} reason={}", slot, reason.name());
            }
        }
    }

    /// Gửi tối đa 16 chunk × 64 B từ tx của slot (101/Hello/event/403/Close). `false` ⇔ lỗi
    /// `send` (caller đóng kết nối).
    fn ws_flush_slot(&mut self, slot: usize, handle: u32, deadline: u64) -> bool {
        for _ in 0..16 {
            let take = {
                let out = self.gw.ws_out(slot as u8);
                if out.is_empty() {
                    return true;
                }
                let take = out.len().min(WS_NET_CHUNK);
                let mut chunk = [0u8; WS_NET_CHUNK];
                chunk[..take].copy_from_slice(&out[..take]);
                if !ws_send_chunk(handle, &chunk[..take], deadline) {
                    return false;
                }
                take
            };
            self.gw.ws_consume(slot as u8, take);
        }
        true
    }

    /// **`KT-846b`** — một lượt phục vụ WS trong guest (1 lần/tick 10 Hz):
    /// `accept` khi còn slot Free (hết 3 ⇒ **không accept** + marker `ws full`), mỗi kết nối
    /// handshake/recv/send/close qua `socket.vidl`; client ngắt ⇒ `ws_close` nhả lease ngay.
    fn poll_ws(&mut self, srv: &mut TermSrv, input_bytes: &mut u64) {
        if self.ws.is_none() {
            self.ws = Some(Box::new(WsIo::new()));
        }
        let (ready, failed) = match &self.ws {
            Some(ws) => (ws.ready, ws.failed),
            None => (false, false),
        };
        if !ready {
            if failed {
                return;
            }
            self.ws_setup();
            let ready = self.ws.as_ref().is_some_and(|ws| ws.ready);
            if !ready {
                return;
            }
        }
        // **`KT-849`** — vét bàn phím trước lượt socket.vidl (accept có thể ~100 ms).
        self.poll_keyboard(srv, input_bytes);
        let deadline = ws_now_ns().saturating_add(WS_CALL_DEADLINE_NS);
        let listener = self.ws.as_ref().map(|ws| ws.listener).unwrap_or(0);
        let free_exists = (0..WS_MAX_CLIENTS).any(|i| {
            let handle = self.ws.as_ref().map(|ws| ws.handles[i]).unwrap_or(0);
            handle == 0 && self.gw.ws_state(i as u8) == WsState::Free
        });
        if free_exists {
            if let Some(word) = ws_net_call(
                socket::METHOD_ACCEPT,
                1,
                [u64::from(listener), 0, 0, 0],
                None,
                deadline,
            ) {
                let code = word & 0xff;
                let handle = word >> 8;
                if code == 0 && handle != 0 {
                    if let Some(slot) = self.gw.ws_alloc() {
                        let s = slot as usize;
                        let n = match self.ws.as_mut() {
                            Some(ws) => {
                                ws.handles[s] = handle;
                                ws.full_logged = false;
                                (0..WS_MAX_CLIENTS).filter(|i| ws.handles[*i] != 0).count()
                            }
                            None => 0,
                        };
                        uigw_line!("ws accept slot={} handle={} clients={}", s, handle, n);
                    } else {
                        let _ = ws_net_call(
                            socket::METHOD_CLOSE,
                            1,
                            [u64::from(handle), 0, 0, 0],
                            None,
                            deadline,
                        );
                    }
                }
            }
        } else {
            let already = self.ws.as_ref().is_some_and(|ws| ws.full_logged);
            if !already {
                if let Some(ws) = self.ws.as_mut() {
                    ws.full_logged = true;
                }
                uigw_line!("ws full clients=3 khong-accept");
            }
        }
        // **`KT-849`** — vét bàn phím sau accept, trước vòng từng slot.
        self.poll_keyboard(srv, input_bytes);
        for slot in 0..WS_MAX_CLIENTS {
            // **`KT-849`** — mỗi slot là vài `socket.vidl` IPC liên tiếp; vét giữa các slot.
            self.poll_keyboard(srv, input_bytes);
            let handle = self.ws.as_ref().map(|ws| ws.handles[slot]).unwrap_or(0);
            if handle == 0 {
                continue;
            }
            let state = self.gw.ws_state(slot as u8);
            if state == WsState::Handshake {
                self.ws_handshake_slot(slot, handle);
            } else if state == WsState::Open {
                let mut closed = false;
                if let Some(word) = ws_net_call(
                    socket::METHOD_POLL,
                    1,
                    [u64::from(handle), 0, 0, 0],
                    None,
                    deadline,
                ) {
                    let code = word & 0xff;
                    let mask = word >> 8;
                    if code != 0 || (mask & 4) != 0 {
                        closed = true;
                    } else if (mask & 1) != 0 {
                        let mut chunk = [0u8; WS_NET_CHUNK];
                        for _ in 0..8 {
                            // **`KT-849`** — vét bàn phím giữa các lời `recv` (mỗi lời 1 IPC).
                            self.poll_keyboard(srv, input_bytes);
                            match ws_recv_chunk(handle, &mut chunk, deadline) {
                                Some(n) if n > 0 => {
                                    self.gw.ws_feed(slot as u8, &chunk[..n]);
                                    if self.gw.ws_state(slot as u8) != WsState::Open {
                                        break;
                                    }
                                }
                                Some(_) => break,
                                None => {
                                    closed = true;
                                    break;
                                }
                            }
                        }
                        // `recv` 0 có thể là EOF: poll lại để phân biệt với "chưa có byte".
                        if !closed && self.gw.ws_state(slot as u8) == WsState::Open {
                            if let Some(w2) = ws_net_call(
                                socket::METHOD_POLL,
                                1,
                                [u64::from(handle), 0, 0, 0],
                                None,
                                deadline,
                            ) {
                                if w2 & 0xff != 0 || ((w2 >> 8) & 4) != 0 {
                                    closed = true;
                                }
                            } else {
                                closed = true;
                            }
                        }
                    }
                } else {
                    closed = true;
                }
                if closed && self.gw.ws_state(slot as u8) == WsState::Open {
                    // TCP peer đóng: guest là authority ⇒ nhả lease ngay.
                    self.ws_close_slot(slot, handle, deadline, "peer-closed");
                    continue;
                }
            }
            if self.ws.as_ref().map(|ws| ws.handles[slot]).unwrap_or(0) == 0 {
                continue;
            }
            if !self.ws_flush_slot(slot, handle, deadline) {
                self.ws_close_slot(slot, handle, deadline, "send-err");
                continue;
            }
            if self.gw.ws_should_close(slot as u8) && self.gw.ws_out(slot as u8).is_empty() {
                self.ws_close_slot(slot, handle, deadline, "close");
            }
        }
    }
    /// Đẩy mọi sự kiện bàn phím đang chờ vào hàng đợi input của `termsrv`.
    /// KT-831: phím UI đi qua DesktopState để giữ marker UX; hành động destructive
    /// và select được route qua gateway (guest authority) để Audit/Policy/Upsert thống nhất.
    /// **`KT-840`** — xử lý một phím UI (tách khỏi `poll_keyboard` để click chuột dùng lại
    /// đúng đường Confirm gateway/local). `true` ⇔ phím đã bị UI nuốt (không gửi shell).
    fn handle_ui_key(&mut self, key: UiKey, counts: [usize; PANEL_COUNT]) -> bool {
        let confirm_open = self.ui.confirm.is_some();
        let gateway_pending = self.gw.pending_confirm().is_some();
        // **`KT-866`** (`D-08`) — modal của phiếu gateway nhưng phiếu đã bị huỷ/hết hạn ⇒
        // đóng modal, nuốt phím; không chạy nhánh Confirm local (tránh xoá tệp ngoài ý muốn).
        if confirm_open && !gateway_pending && self.confirm_from_gateway {
            self.ui.confirm = None;
            self.confirm_from_gateway = false;
            return true;
        }
        // **`KT-842`** — phím tắt Editor/clipboard chỉ nuốt khi focus Files và không ở modal.
        let browser_cmd = !confirm_open
            && matches!(key, UiKey::Copy | UiKey::Paste | UiKey::Save | UiKey::Edit)
            && self.ui.focus == PANEL_FILES;
        let intercepted = key == UiKey::Tab
            || confirm_open
            || browser_cmd
            || (self.ui.focus != 0 && counts[self.ui.focus] > 0 && key != UiKey::Esc);
        if !intercepted {
            return false;
        }
        // Case 1: gateway confirm pending (remote agent) => approve/reject via gateway.
        if gateway_pending && confirm_open {
            match key {
                UiKey::Enter => {
                    let (panel, index) = (
                        self.ui.confirm.map(|c| c.panel).unwrap_or(PANEL_FILES),
                        self.ui.confirm.map(|c| c.index).unwrap_or(0),
                    );
                    let ticket = self.gw.pending_confirm().map(|p| p.ticket).unwrap_or(0);
                    self.gw.confirm_approve();
                    self.ui.confirm = None;
                    self.confirm_from_gateway = false;
                    // **`KT-849`** — vẽ khung (dialog đã đóng) TRƯỚC marker harness chờ.
                    self.render_now();
                    uigw_line!("confirm=approved ticket={}", ticket);
                    uigw_line!(
                        "audit seq={} actor=local op=confirm decision=approved reason=- ticket={}",
                        self.gw.seq(),
                        ticket
                    );
                    term_line!(
                        "desktop: confirm=ok panel={} index={}",
                        panel_name(panel),
                        index
                    );
                    term_line!(
                        "desktop: audit confirm=approved panel={} index={}",
                        panel_name(panel),
                        index
                    );
                    // Ticket gateway có thể vừa xoá nút Files ⇒ clamp selection native.
                    self.sync_selection_from_gateway();
                    self.flush_gateway_out();
                }
                UiKey::Esc => {
                    let (panel, index) = (
                        self.ui.confirm.map(|c| c.panel).unwrap_or(PANEL_FILES),
                        self.ui.confirm.map(|c| c.index).unwrap_or(0),
                    );
                    let ticket = self.gw.pending_confirm().map(|p| p.ticket).unwrap_or(0);
                    self.gw.confirm_reject();
                    self.ui.confirm = None;
                    self.confirm_from_gateway = false;
                    // **`KT-849`** — vẽ khung (dialog đã đóng) TRƯỚC marker harness chờ.
                    self.render_now();
                    uigw_line!("confirm=rejected ticket={}", ticket);
                    uigw_line!(
                        "audit seq={} actor=local op=confirm decision=rejected reason=- ticket={}",
                        self.gw.seq(),
                        ticket
                    );
                    term_line!(
                        "desktop: confirm=cancel panel={} index={}",
                        panel_name(panel),
                        index
                    );
                    term_line!(
                        "desktop: audit confirm=rejected panel={} index={}",
                        panel_name(panel),
                        index
                    );
                    self.sync_selection_from_gateway();
                    self.flush_gateway_out();
                }
                _ => {
                    // modal: nuốt
                }
            }
            return true;
        }

        // **`KT-842`** — lệnh clipboard/Editor ở chế độ Browse (panel Files), không khi modal.
        if !confirm_open {
            match key {
                UiKey::Copy if self.ui.focus == PANEL_FILES => {
                    self.editor_copy_action();
                    self.flush_gateway_out();
                    return true;
                }
                UiKey::Edit if self.ui.focus == PANEL_FILES => {
                    self.editor_open_selected();
                    return true;
                }
                UiKey::Paste | UiKey::Save if self.ui.focus == PANEL_FILES => {
                    return true;
                }
                _ => {}
            }
        }

        // Case 2: local UX state machine.
        if let Some(action) = self.ui.on_key(key, counts) {
            self.apply_ui_action(action);
        }
        true
    }

    /// **`KT-842`** — marker Editor kèm heap (đo 0 B tăng sau 10 lần mở/lưu bằng QEMU log).
    ///
    /// **`KT-849`** — Editor chỉ đánh dấu bẩn, vẽ thưa (xem `log_editor_open`).
    /// chỉ tới sau khi vẽ xong (không tràn 16 đệm `virtio-input`).
    fn log_editor_open(&mut self, ok: bool) {
        // **`KT-849`** — Editor không có harness chụp ảnh theo marker (chỉ `editor.sh`): chỉ
        // đánh dấu, vẽ thưa; không chặn 150–500 ms trong đường phím (10 chu kỳ QMP phải xong
        // trong TTL lease 15 s).
        self.mark_render_dirty();
        let (used, cap) = vifast_user_abi::heap::heap_stats();
        uigw_line!(
            "editor op=open ok={} path={} status={} heap={}/{}",
            ok as u8,
            self.gw.editor_path(),
            self.gw.editor_status(),
            used,
            cap
        );
        term_line!(
            "desktop: editor open ok={} path={} status={}",
            ok as u8,
            self.gw.editor_path(),
            self.gw.editor_status()
        );
    }

    fn editor_open_selected(&mut self) {
        let node = self
            .gw
            .selected_file_node()
            .or_else(|| self.gw.find_file_index(self.ui.selected[PANEL_FILES]));
        let ok = match node {
            Some(n) => self.gw.editor_open_node(n),
            None => false,
        };
        self.log_editor_open(ok);
    }

    fn editor_save_action(&mut self) {
        let ok = self.gw.editor_save();
        // **`KT-849`** — vẽ thưa (xem `log_editor_open`), không chặn đường phím.
        self.mark_render_dirty();
        let (used, cap) = vifast_user_abi::heap::heap_stats();
        uigw_line!(
            "editor op=save ok={} path={} len={} status={} heap={}/{}",
            ok as u8,
            self.gw.editor_path(),
            self.gw.editor_text().len(),
            self.gw.editor_status(),
            used,
            cap
        );
    }

    fn editor_copy_action(&mut self) {
        let src = if self.gw.editor_open() {
            "edit"
        } else {
            "file"
        };
        let ok = self.gw.editor_copy();
        self.mark_render_dirty();
        let (used, cap) = vifast_user_abi::heap::heap_stats();
        uigw_line!(
            "editor op=copy ok={} src={} len={} heap={}/{}",
            ok as u8,
            src,
            self.gw.clipboard_bytes().len(),
            used,
            cap
        );
    }

    fn editor_paste_action(&mut self) {
        let ok = self.gw.editor_paste();
        self.mark_render_dirty();
        let (used, cap) = vifast_user_abi::heap::heap_stats();
        uigw_line!(
            "editor op=paste ok={} len={} status={} heap={}/{}",
            ok as u8,
            self.gw.editor_text().len(),
            self.gw.editor_status(),
            used,
            cap
        );
    }

    /// **`KT-842`** — byte bàn phím khi Editor đang mở: gõ chữ/Enter/Backspace, `Alt+C`,
    /// `Alt+V`, `Ctrl+S`/`Alt+S`, `Esc` đóng; chuỗi escape khác (mũi tên) bị bỏ qua — **không**
    /// lọt xuống shell (nên `Ctrl+C` 0x03 cũng không tới shell khi đang sửa tệp).
    fn handle_editor_bytes(&mut self, bytes: &[u8]) {
        if bytes.len() >= 2 && bytes[0] == 0x1b {
            match bytes {
                [0x1b, b'c'] => self.editor_copy_action(),
                [0x1b, b'v'] => self.editor_paste_action(),
                [0x1b, b's'] => self.editor_save_action(),
                _ => {}
            }
            return;
        }
        match bytes {
            [0x1b] => {
                self.gw.editor_close();
                // **`KT-849`** — vẽ thưa, không chặn đường phím.
                self.mark_render_dirty();
                let (used, cap) = vifast_user_abi::heap::heap_stats();
                uigw_line!(
                    "editor op=close path={} len={} heap={}/{}",
                    self.gw.editor_path(),
                    self.gw.editor_text().len(),
                    used,
                    cap
                );
            }
            [0x13] => self.editor_save_action(),
            [0x08] | [0x7f] => {
                self.gw.editor_backspace();
                // **`KT-849`** — không có marker ⇒ chỉ đánh dấu, vẽ thưa (không chặn giữa lúc gõ).
                self.mark_render_dirty();
            }
            _ => {
                self.gw.editor_insert_bytes(bytes);
                let status = self.gw.editor_status();
                if status == "full" || status == "truncated" {
                    self.mark_render_dirty();
                    let (used, cap) = vifast_user_abi::heap::heap_stats();
                    uigw_line!(
                        "editor op=input status={} len={} heap={}/{}",
                        status,
                        self.gw.editor_text().len(),
                        used,
                        cap
                    );
                } else {
                    // **`KT-849`** — gõ chữ không in marker: chỉ đánh dấu, gộp mọi ký tự của đợt
                    // gõ vào **một** lần vẽ thưa sau khi phím im — không vẽ 150–500 ms mỗi phím.
                    self.mark_render_dirty();
                }
            }
        }
    }

    /// **`KT-840`** — ghi log + thi hành một `UiAction` local (phím UI và click chuột dùng
    /// chung một đường: chọn/confirm File đi qua gateway, audit/Upsert thống nhất).
    fn apply_ui_action(&mut self, action: UiAction) {
        // **`KT-849`** — vẽ khung trước marker `desktop: <event> …` mà harness chờ.
        self.render_now();
        let (event, panel, index) = action.log_fields();
        term_line!(
            "desktop: {} panel={} index={}",
            event,
            panel_name(panel),
            index
        );
        match action {
            UiAction::SelectionChanged { panel: p, index: i } => {
                if p == PANEL_FILES {
                    if let Some(node) = self.gw.find_file_index(i) {
                        self.gw.select_file_node(node);
                    }
                    self.flush_gateway_out();
                }
            }
            UiAction::ConfirmAccepted { panel: p, index: i } => {
                // Local confirm accepted (no gateway pending ticket): execute via gateway.
                if p == PANEL_FILES {
                    if let Some(node) = self.gw.find_file_index(i) {
                        self.gw.delete_file_node(node);
                    }
                    self.sync_selection_from_gateway();
                    self.flush_gateway_out();
                }
            }
            UiAction::FocusChanged { to, .. } if to == PANEL_FILES => {
                if let Some(node) = self.gw.find_file_index(self.ui.selected[PANEL_FILES]) {
                    self.gw.select_file_node(node);
                    self.sync_selection_from_gateway();
                }
                self.flush_gateway_out();
            }
            UiAction::ConfirmCancelled { .. }
            | UiAction::ConfirmOpened { .. }
            | UiAction::FocusChanged { .. } => {}
        }
    }

    fn poll_keyboard(&mut self, srv: &mut TermSrv, input_bytes: &mut u64) {
        loop {
            match self.input.poll(&mut self.kbd_bus, &mut self.kbd_dma) {
                Poll::Event(event) => {
                    self.files_poll_defer = true;
                    // **`KT-849`** — hoạt động bàn phím đẩy lùi vẽ khung thưa.
                    self.render_activity = true;
                    let _ = self.term_in.feed(event);
                    let mut buf = [0u8; 16];
                    let status = self.term_in.get(buf.len(), &mut buf);
                    let n = usize::try_from((status >> 8) & 0x00FF_FFFF)
                        .unwrap_or(0)
                        .min(buf.len());
                    if n == 0 {
                        continue;
                    }
                    // **`KT-842`** — modal Confirm nuốt mọi phím (chỉ Enter/Esc là UI key).
                    let modal = self.ui.confirm.is_some() || self.gw.pending_confirm().is_some();
                    if modal {
                        if let Some(key) = ui_key_from_bytes(&buf[..n]) {
                            let counts = self.panel_counts();
                            // **`KT-849`** — `handle_ui_key` vẽ trước marker (nếu có); không vẽ
                            // đồng bộ sau mỗi phím.
                            let _ = self.handle_ui_key(key, counts);
                        }
                        continue;
                    }
                    // **`KT-842`** — Editor đang mở: byte tới Editor (gõ/chèn/save/copy/paste/Esc),
                    // không đẩy xuống shell.
                    if self.gw.editor_open() {
                        self.handle_editor_bytes(&buf[..n]);
                        continue;
                    }
                    if let Some(key) = ui_key_from_bytes(&buf[..n]) {
                        let counts = self.panel_counts();
                        if self.handle_ui_key(key, counts) {
                            // **`KT-849`** — phím UI đổi trạng thái đã vẽ trong `apply_ui_action`
                            // (trước marker) hoặc đánh dấu vẽ thưa.
                            continue;
                        }
                    }
                    let accepted = srv.push_input(&buf[..n]);
                    *input_bytes += accepted as u64;
                }
                Poll::NoInput => break,
            }
        }
    }

    /// **`KT-840`** — vét sự kiện tablet: `PointerState` scale `ABS` → pixel, cập nhật con trỏ;
    /// click trái ⇒ [`Desktop::on_click`] (hit-test theo hình học `render_desktop_static`). Vẽ
    /// lại khung khi có di chuyển/click (tối đa một lần mỗi vòng poll).
    fn poll_tablet(&mut self) {
        let Some(mut tablet) = self.tablet.take() else {
            return;
        };
        let mut moved = false;
        let mut click = None;
        loop {
            match tablet.input.poll(&mut tablet.bus, &mut tablet.dma) {
                Poll::Event(event) => {
                    if let Some(pointer_event) = tablet.pointer.feed(event) {
                        match pointer_event {
                            PointerEvent::Move { x, y } => {
                                self.ui.pointer = Some((x, y));
                                moved = true;
                                self.render_activity = true;
                            }
                            PointerEvent::Left { pressed: true } => {
                                click = Some(tablet.pointer.position());
                                moved = true;
                                self.render_activity = true;
                            }
                            PointerEvent::Left { pressed: false } => {}
                        }
                    }
                }
                Poll::NoInput => break,
            }
        }
        self.tablet = Some(tablet);
        if let Some((x, y)) = click {
            self.on_click(x, y);
        } else if moved {
            // **`KT-849`** — di chuột: chỉ đánh dấu, vẽ thưa (không chặn giữa lúc bàn phím gõ).
            self.render_dirty = true;
        }
    }

    /// **`KT-840`** — một cú click chuột tại `(x, y)` pixel: hit-test rồi thi hành **cùng**
    /// đường phím UI (`apply_ui_action`/`handle_ui_key`): panel → đổi focus; mục → chọn; nửa
    /// trái/phải dialog Confirm → OK/Cancel (kể cả ticket gateway đang chờ).
    fn on_click(&mut self, x: u16, y: u16) {
        self.ui.pointer = Some((x, y));
        // **`KT-849`** — con trỏ đổi ⇒ khung bẩn; hành động bên dưới vẽ trước marker của nó
        // (`apply_ui_action`/`handle_ui_key`) hoặc để vẽ thưa nếu chỉ đổi con trỏ.
        self.mark_render_dirty();
        let counts = self.panel_counts();
        let editor = if self.gw.editor_open() {
            Some(EditorPane {
                path: self.gw.editor_path(),
                text: self.gw.editor_text(),
                dirty: self.gw.editor_dirty(),
                status: self.gw.editor_status(),
            })
        } else {
            None
        };
        let hit = {
            let nodes = TreeNodes(self.gw.tree());
            hit_test(
                FB_WIDTH as usize,
                FB_HEIGHT as usize,
                &nodes,
                &self.ui,
                x,
                y,
                editor.as_ref(),
            )
        };
        term_line!(
            "desktop: click x={} y={} hit={}",
            x,
            y,
            match hit {
                Some(UiHit::Panel { panel }) | Some(UiHit::Item { panel, .. }) => panel_name(panel),
                Some(UiHit::ConfirmAccept) => "confirm-ok",
                Some(UiHit::ConfirmCancel) => "confirm-cancel",
                None => "none",
            }
        );
        match hit {
            Some(UiHit::ConfirmAccept) => {
                self.handle_ui_key(UiKey::Enter, counts);
            }
            Some(UiHit::ConfirmCancel) => {
                self.handle_ui_key(UiKey::Esc, counts);
            }
            Some(UiHit::Panel { panel }) => {
                if self.ui.confirm.is_none() && self.ui.focus != panel {
                    let from = self.ui.focus;
                    self.ui.focus = panel;
                    self.apply_ui_action(UiAction::FocusChanged { from, to: panel });
                }
            }
            Some(UiHit::Item { panel, index }) => {
                if self.ui.confirm.is_none() && index < counts[panel] {
                    // Đặt selection trước để FocusChanged (gateway `select_file_node`) chọn đúng nút.
                    self.ui.selected[panel] = index;
                    let from = self.ui.focus;
                    if from != panel {
                        self.ui.focus = panel;
                        self.apply_ui_action(UiAction::FocusChanged { from, to: panel });
                    }
                    if panel == PANEL_FILES {
                        self.apply_ui_action(UiAction::SelectionChanged { panel, index });
                    } else {
                        // **`KT-849`** — marker trực tiếp (không qua `apply_ui_action`): vẽ trước.
                        self.render_now();
                        term_line!(
                            "desktop: select panel={} index={}",
                            panel_name(panel),
                            index
                        );
                    }
                }
            }
            None => {}
        }
    }

    /// Phản chiếu một đợt output của `shell` lên màn hình + gateway.
    fn mirror(&mut self, _term: &mut Term, bytes: &[u8]) {
        // **`KT-840`**: màn hình là desktop 3 panel (renderer 0-heap); text shell vào node
        // Terminal của Gateway ở ranh giới prompt (`shell>\n`), rồi vẽ lại toàn khung.
        self.append_term_text(bytes);
        if !bytes.is_empty() {
            self.serial_line_open = !bytes.ends_with(b"\n");
        }
        self.flush_terminal_to_gateway();
        // **`KT-849`** — đầu ra shell chỉ đánh dấu: gộp mọi mẩu output của một lệnh vào một
        // lần vẽ thưa (không vẽ 150–500 ms sau từng `put`, không chặn lúc bàn phím đang gõ).
        self.mark_render_dirty();
    }

    /// Drain ring UART: demux COBS frames cho gateway, text cho shell.
    fn drain_ring_desktop(
        &mut self,
        ring: &Ring<Shm>,
        srv: &mut TermSrv,
        input_bytes: &mut u64,
        bad_slots: &mut u64,
    ) {
        let mut words = [0u64; 4];
        let mut slot = [0u8; 24];
        let mut changed = false;
        loop {
            match ring.recv(&mut words) {
                Ok(()) => {
                    let count = conchan::unpack(&words, &mut slot);
                    if count == 0 {
                        *bad_slots += 1;
                        continue;
                    }
                    let feed = self.gw.feed_serial(&slot[..count]);
                    if !feed.text.is_empty() {
                        let accepted = srv.push_input(&feed.text);
                        *input_bytes += accepted as u64;
                    }
                    if feed.changed || feed.frames_ok > 0 {
                        changed = true;
                    }
                }
                Err(_) => break,
            }
        }
        if changed {
            // **`KT-841b`** — gateway đã kiểm lease/policy/biên; authority `termsrv` áp dụng
            // **mọi** yêu cầu đã `Ack` theo thứ tự (hàng đợi cố định, 0 heap), rồi cây semantic
            // phản chiếu kết quả (`finish_resize`). Marker in ở `flush_gateway_out`.
            while let Some((cols, rows)) = self.gw.take_pending_resize() {
                let status = srv.resize(cols, rows);
                let _ = self.gw.finish_resize(cols, rows, status);
                let word = srv.get_size();
                if self.resize_markers.capacity() == 0 {
                    // Cấp 32 ô **một lần** (lần resize đầu, trước burst của driver) ⇒ đường nóng
                    // trong burst 0 cấp phát; heapBefore của check 7 đã gồm phần này.
                    self.resize_markers.reserve(32);
                }
                self.resize_markers
                    .push((cols, rows, status, size_cols(word), size_rows(word)));
            }
            self.sync_selection_from_gateway();
            self.sync_confirm_from_gateway();
            self.flush_gateway_out();
        }
    }
}

fn rt_main() -> ! {
    // **`KT-841b`** — `Box` hoá `TermSrv` (~1,3 KiB): stack desktop chỉ 7 trang = 28 KiB
    // (`proc_termsrv::STACK_PAGES`) và `Term` 12,8 KiB + `Desktop::init` đã sát đáy; giữ
    // `TermSrv` trên stack làm `GuestDesktop::new_with_files` tràn guard (fault Write
    // 0x400f8ff8). Heap +~1,3 KiB một lần — vẫn dưới trần ready 57.344 B.
    #[cfg(desktop_gpu)]
    let mut srv = Box::new(TermSrv::new());
    #[cfg(not(desktop_gpu))]
    let mut srv = TermSrv::new();
    let mut stage = [0u8; STAGE_BYTES];
    // Ring UART do kernel map (`uart_console::attach`) — `termsrv` là consumer **duy nhất**.
    let ring = Ring::new(Shm { base: VA_CON_RING });
    let ring_ok = ring.open().is_ok();
    let mut puts = 0u64;
    let mut gets = 0u64;
    let mut resizes = 0u64;
    let mut get_sizes = 0u64;
    let mut errors = 0u64;
    let mut total_out = 0u64;
    let mut total_in = 0u64;
    let mut input_bytes = 0u64;
    let mut bad_slots = 0u64;
    let mut end_logged = false;
    let mut put_logged = false;
    let mut turns = 0u64;
    // **`KT-858`** (`DM-18c`) — bộ đếm chẩn đoán idle (0 cấp phát): số lần gọi `poll_gateway`,
    // số lần `RecvTimeout` hết hạn, mốc cửa sổ báo cáo kế. Marker `# term: idle` mỗi 100 tick
    // (10 s) để harness `dm18-idle.sh` đo trực tiếp thay vì suy từ ring trace.
    #[cfg(desktop_gpu)]
    let mut polls = 0u64;
    #[cfg(desktop_gpu)]
    let mut recv_timeouts = 0u64;
    #[cfg(desktop_gpu)]
    let mut idle_next_tick = 0u64;
    #[cfg(desktop_gpu)]
    let mut idle_prev = (0u64, 0u64, 0u64, 0u64, 0u64);
    #[cfg(desktop_gpu)]
    let mut last_tick = 0u64;
    // **`KT-858`** (`DM-18c`) — một `get` rỗng đang **treo** (đã nhận request, giữ nguyên
    // mapping buffer client + Reply cap ô 29, chưa trả lời) cho tới khi input tới. `(len,
    // mapped, had_cap)`: `len` đã kiểm `1..=STAGE_BYTES`; `mapped` ⇒ `Frame.Unmap` khi xong;
    // `had_cap` ⇒ `CNode.Delete(WINDOW_CAP)`. Chỉ dùng ở biến thể desktop (xem chỗ giữ).
    let mut pending_get: Option<(u64, bool, bool)> = None;
    // **`KT-829`** — biến thể desktop: mở GPU + bàn phím ngay đầu (fail-soft ⇒ `None` ⇒
    // serial-only); `Desktop::init` tự in `# term: desktop=0 …` khi hỏng giữa chừng. Mô
    // hình `Term` (12,8 KiB) ở trên stack của `rt_main` (khuôn `gpukey_qemu`) — ngoài
    // `Box<Desktop>` để vừa heap 8 KiB.
    #[cfg(desktop_gpu)]
    let mut term = TERM_EMPTY;
    #[cfg(desktop_gpu)]
    let mut desktop = Desktop::init();
    #[cfg(desktop_gpu)]
    if let Some(d) = desktop.as_mut() {
        term.puts("ViFast desktop\n");
        if d.flush_full(&mut term).is_err() {
            term_line!("desktop=0 stage=flush_first");
            desktop = None;
        } else {
            term_line!(
                "desktop=1 ioas_gpu={} ioas_kbd={} tablet={}",
                d.ioas_gpu,
                d.ioas_kbd,
                d.tablet.is_some() as u8
            );
            d.emit_ready();
        }
    }
    term_line!(
        "serve ep={} reply={} window=13,14,15,16 buf=0x{:x}+{} stage={} ring={} va=0x{:x}",
        TERM_EP_SLOT,
        REPLY_SLOT,
        CLIENT_BUF_VA,
        TEXT_OFF,
        STAGE_BYTES,
        ring_ok as u8,
        VA_CON_RING
    );
    while turns < MAX_TURNS {
        turns += 1;
        if ring_ok {
            #[cfg(desktop_gpu)]
            {
                if let Some(d) = desktop.as_mut() {
                    // **`KT-841b`** — cập nhật tick gateway **trước** khi xử lý ring: sau
                    // một quãng chờ (driver ngủ qua cửa sổ rate/lease, hoặc Recv chặn lâu), tick
                    // cũ trong `gw.now_tick` sẽ khiến cửa sổ rate-limit/lease TTL của burst đầu
                    // tiên bị đánh giá bằng thời điểm trước khi chờ ⇒ Resize hợp lệ bị
                    // `RateLimited` oan. `drain` ra quyết định policy nên phải đi sau tick mới.
                    // Chỉ tick (không poll Files) — xem `refresh_gateway_tick`.
                    d.refresh_gateway_tick();
                    d.drain_ring_desktop(&ring, &mut srv, &mut input_bytes, &mut bad_slots);
                } else {
                    drain_ring(&ring, &mut srv, &mut input_bytes, &mut bad_slots);
                }
            }
            #[cfg(not(desktop_gpu))]
            {
                drain_ring(&ring, &mut srv, &mut input_bytes, &mut bad_slots);
            }
        }
        #[cfg(desktop_gpu)]
        if let Some(d) = desktop.as_mut() {
            d.poll_keyboard(&mut srv, &mut input_bytes);
            d.poll_tablet();
            polls += 1;
            last_tick = d.poll_gateway(&mut srv, &mut input_bytes);
            // **`KT-858`** — cửa sổ chẩn đoán idle 10 s: in delta polls/get/recv_timeouts/turns.
            // Không đổi đường phục vụ; chỉ thêm một dòng marker mỗi 10 s (harness `dm18-idle.sh`).
            if last_tick > 0 && last_tick >= idle_next_tick {
                if idle_next_tick != 0 {
                    let (pt, pp, pg, pto, ptr) = idle_prev;
                    term_line!(
                        "idle tick={} ticks={} polls={} get_reqs={} recv_timeouts={} turns={}",
                        last_tick,
                        last_tick - pt,
                        polls - pp,
                        gets - pg,
                        recv_timeouts - pto,
                        turns - ptr
                    );
                }
                idle_next_tick = last_tick + IDLE_REPORT_TICKS;
                idle_prev = (last_tick, polls, gets, recv_timeouts, turns);
            }
            // KT-831: bỏ snapshot định kỳ để tiết kiệm heap.
            // if (turns & 0x0FFF) == 0 {
            //     d.gw.push_snapshot_to_remote();
            //     d.flush_gateway_out();
            // }
        }
        // **`KT-858`** — hoàn tất `get` đang treo khi input đã có (ring/keyboard vừa vét ở
        // trên). Dùng lại đúng thao tác của nhánh `Reply::Get` thường: `srv.get` → chép buffer
        // client → `Frame.Unmap` + `CNode.Delete` → `SYS_SEND(REPLY_SLOT)`.
        if let Some((len, mapped, had_cap)) = pending_get {
            if srv.input_len() > 0 {
                let word = srv.get(len as usize, &mut stage);
                gets += 1;
                let status = status_of(word);
                let value = value_of(word);
                if status == STATUS_OK {
                    let n = (value as usize).min(STAGE_BYTES);
                    if mapped {
                        copy_to_client(CLIENT_BUF_VA + TEXT_OFF as u64, &stage[..n]);
                    }
                    total_in += n as u64;
                    term_line!("get status=0 n={} total={}", n, total_in);
                } else if status == STATUS_END {
                    if !end_logged {
                        end_logged = true;
                        term_line!("get status=1 n=0");
                    }
                } else if status == STATUS_ERR {
                    errors += 1;
                    term_line!("get status=2 n={} errors={}", value, errors);
                } else {
                    errors += 1;
                    term_line!("get status={} n={} errors={}", status, value, errors);
                }
                let (raw, reply_mr) = Reply::Get(word).encode();
                if mapped {
                    let _ = syscall7(
                        SYS_CALL,
                        WINDOW_CAP,
                        info(FRAME_UNMAP_METHOD, 0, false, 2),
                        SELF_VSPACE,
                        CLIENT_BUF_VA,
                        0,
                        0,
                    );
                }
                if had_cap {
                    let deleted = syscall7(
                        SYS_CALL,
                        SLOT_CSPACE,
                        info(CNODE_DELETE_METHOD, 0, false, 1),
                        WINDOW_CAP,
                        0,
                        0,
                        0,
                    );
                    if deleted[0] != 0 {
                        errors += 1;
                        term_line!("# term: window delete err={} errors={}", deleted[0], errors);
                    }
                }
                if !send_reply(raw, reply_mr) {
                    errors += 1;
                    term_line!("# term: reply err errors={}", errors);
                }
                pending_get = None;
            }
        }
        // **`KT-858`** — chờ **có hạn** (`RecvTimeout` 16) thay `Recv` vô hạn:
        // * desktop: hạn = tới ranh giới tick 10 Hz (100 ms) kế ⇒ tick gateway/lease, poll WS
        //   (accept/recv/send), files (5 tick), render thưa, bàn phím/tablet vẫn chạy; idle
        //   `poll_gateway` = 10/s thay vì ~340/s (bị shell `get` đánh thức);
        // * ảnh khác: `timeout_ns = 0` = vô hạn (đúng `Recv` cũ, 0 đổi hành vi);
        // * đang giữ một `get` treo: Reply cap ô 29 đã có caller nên `Recv` kèm ô 29 trả `Busy`
        //   ⇒ chờ bằng `REPLY_NONE` (không cài reply cap mới; message lạ duy nhất có thể tới
        //   là client khác — ảnh chỉ có shell và shell đang chờ reply này, nhánh dưới xử lý
        //   phòng thủ). Hết hạn trả `r[0] = 16` (`Timeout`) — KHÔNG phải lỗi, `continue`.
        #[cfg(desktop_gpu)]
        let timeout_ns = {
            let now = ws_now_ns();
            let rem = 100_000_000u64 - (now % 100_000_000u64);
            if rem == 0 {
                1
            } else {
                rem
            }
        };
        #[cfg(not(desktop_gpu))]
        let timeout_ns = 0u64;
        let reply_slot = if pending_get.is_some() {
            REPLY_NONE
        } else {
            REPLY_SLOT
        };
        let r = syscall7(
            SYS_RECV_TIMEOUT,
            TERM_EP_SLOT,
            reply_slot,
            timeout_ns,
            0,
            0,
            0,
        );
        if r[0] != 0 {
            if r[0] == 16 {
                // `Timeout` — nhịp tick có hạn; vòng kế vét ring/bàn phím rồi chờ tiếp.
                #[cfg(desktop_gpu)]
                {
                    recv_timeouts += 1;
                }
            } else {
                errors += 1;
                if errors <= 4 {
                    term_line!("# term: recv err={} (bo qua, tiep tuc)", r[0]);
                }
            }
            continue;
        }
        if pending_get.is_some() {
            // Message lạ khi `get` đang treo: `Recv` với `REPLY_NONE` ⇒ kernel trả `Cancelled`
            // cho người gửi (`send.rs`); ở đây bỏ message + cap vừa nhận (không đụng Reply cap
            // ô 29 của `get` treo). Không thể xảy ra với ảnh hiện tại (client duy nhất: shell
            // đang chờ reply); đếm để thấy nếu có.
            errors += 1;
            let caps = read_received_caps();
            for &slot in caps.slots.iter().take(caps.count) {
                let _ = syscall7(
                    SYS_CALL,
                    SLOT_CSPACE,
                    info(CNODE_DELETE_METHOD, 0, false, 1),
                    slot,
                    0,
                    0,
                    0,
                );
            }
            if errors <= 4 {
                term_line!("# term: stray msg while get pending");
            }
            continue;
        }
        // Vét ring **trước** khi xử lý request: `get` của shell phải thấy byte vừa vào ring
        // (kể cả byte tới trong lúc `termsrv` chặn ở `Recv`). Chỉ consumer này đọc ring.
        if ring_ok {
            #[cfg(desktop_gpu)]
            {
                if let Some(d) = desktop.as_mut() {
                    d.refresh_gateway_tick();
                    d.drain_ring_desktop(&ring, &mut srv, &mut input_bytes, &mut bad_slots);
                } else {
                    drain_ring(&ring, &mut srv, &mut input_bytes, &mut bad_slots);
                }
            }
            #[cfg(not(desktop_gpu))]
            {
                drain_ring(&ring, &mut srv, &mut input_bytes, &mut bad_slots);
            }
        }
        #[cfg(desktop_gpu)]
        if let Some(d) = desktop.as_mut() {
            d.poll_keyboard(&mut srv, &mut input_bytes);
            d.poll_tablet();
            polls += 1;
            last_tick = d.poll_gateway(&mut srv, &mut input_bytes);
            // KT-831: bỏ snapshot định kỳ để tiết kiệm heap.
            // if (turns & 0x0FFF) == 0 {
            //     d.gw.push_snapshot_to_remote();
            //     d.flush_gateway_out();
            // }
        }
        note_received(r[2]);
        let caps = read_received_caps();
        let label = info_label(r[2]);
        let length = info_length(r[2]);
        let mr = [r[3], r[4], r[5], r[6]];
        // (1) Cap `Frame` của client (nếu có) — map vào VSpace **của server** tại
        //     `CLIENT_BUF_VA`; `get` cũng mang cap nên mọi request buffer đi cùng đường này.
        let mut mapped = false;
        if caps.count > 0 {
            let map = syscall7(
                SYS_CALL,
                WINDOW_CAP,
                info(FRAME_MAP_METHOD, 0, false, 3),
                SELF_VSPACE,
                CLIENT_BUF_VA,
                CLIENT_BUF_FLAGS,
                0,
            );
            mapped = map[0] == 0;
        }
        // (2) Chép `text` của request `put` (tối đa `STAGE_BYTES`) vào staging **trước** khi
        //     gọi lõi (`len > STAGE` ⇒ lõi từ chối `InvalidArgument` — fail-closed, không cắt).
        if mapped && label == term::METHOD_PUT {
            let want = if mr[0] > STAGE_BYTES as u64 {
                STAGE_BYTES
            } else {
                mr[0] as usize
            };
            copy_from_client(CLIENT_BUF_VA + TEXT_OFF as u64, &mut stage[..want]);
        }
        // **`KT-858`** (`DM-18c`) — `get` hợp lệ + hàng rỗng + đã có END đầu: **giữ** request
        // (chưa trả END) để shell chặn trên `Call` thay vì quay `get` + `Yield`; hoàn tất ở
        // đầu vòng kế khi input tới. Lần END **đầu** vẫn trả ngay (giữ evidence
        // `# term: get status=1 n=0` của desktop-mouse + cho client biết hàng rỗng).
        // Chỉ biến thể desktop: ảnh khác giữ `get` không chặn nguyên văn (client là shell chờ
        // Notification UART, không gọi `get` khi idle).
        #[cfg(desktop_gpu)]
        if end_logged && srv.input_len() == 0 && mapped {
            let valid_get = matches!(
                term::decode(label, length, &mr),
                Some(term::Request::Get { len })
                    if len >= 1 && (len as usize) <= STAGE_BYTES
            );
            if valid_get {
                pending_get = Some((mr[0], mapped, caps.count > 0));
                continue;
            }
        }
        // (3) **Một** nguồn ngữ nghĩa: lõi `vifast_termsrv` (host-test) — chưa có `Some(stage)`
        //     khi thiếu cap/hỏng map (`get` ⇒ `ERR | 5<<8`, `put` ⇒ `InvalidArgument`).
        let result = srv.handle(
            label,
            length,
            &mr,
            if mapped { Some(&mut stage[..]) } else { None },
        );
        // (4) Reply sẽ gửi **sau** khi buffer client đã ghi xong + window đã dọn.
        let (raw, reply_mr) = match result {
            Ok(Reply::Put) => {
                let n = srv.drain_output(&mut stage);
                puts += 1;
                total_out += n as u64;
                // Evidence **một lần** (request `put` đầu tiên): client (shell) in một dòng qua
                // **nhiều** `put` liên tiếp (vd `# shell: echo ` + text + `\n`) — in evidence
                // xen giữa các lô sẽ cắt dòng output thành hai. In trước output lần đầu ⇒ dòng
                // `# term: put n=…` đứng riêng, các dòng `# shell: …`/`shell>` sau đó liền mạch.
                if !put_logged {
                    put_logged = true;
                    term_line!(
                        "put n={} bytes={} total={} dropped={} status=ok",
                        mr[0],
                        n,
                        total_out,
                        srv.output_dropped()
                    );
                }
                if n > 0 {
                    put(&stage[..n]);
                }
                // **`KT-829`** — phản chiếu cùng đợt output lên màn hình đồ hoạ (chỉ biến
                // thể desktop; bản thường giữ nguyên đường serial).
                #[cfg(desktop_gpu)]
                if n > 0 {
                    if let Some(d) = desktop.as_mut() {
                        d.mirror(&mut term, &stage[..n]);
                    }
                }
                term::encode_put_reply()
            }
            Ok(Reply::Get(word)) => {
                gets += 1;
                let status = status_of(word);
                let value = value_of(word);
                if status == STATUS_OK {
                    let n = (value as usize).min(STAGE_BYTES);
                    if mapped {
                        copy_to_client(CLIENT_BUF_VA + TEXT_OFF as u64, &stage[..n]);
                    }
                    total_in += n as u64;
                    term_line!("get status=0 n={} total={}", n, total_in);
                } else if status == STATUS_END {
                    if !end_logged {
                        end_logged = true;
                        term_line!("get status=1 n=0");
                    }
                } else if status == STATUS_ERR {
                    errors += 1;
                    term_line!("get status=2 n={} errors={}", value, errors);
                } else {
                    errors += 1;
                    term_line!("get status={} n={} errors={}", status, value, errors);
                }
                Reply::Get(word).encode()
            }
            Ok(Reply::Resize(status)) => {
                // **`KT-841b`** — `resize` qua IPC: authority là lõi; evidence kèm size thực.
                resizes += 1;
                term_line!(
                    "resize cols={} rows={} status={} size={}x{}",
                    mr[0],
                    mr[1],
                    status,
                    srv.cols(),
                    srv.rows()
                );
                Reply::Resize(status).encode()
            }
            Ok(Reply::GetSize(word)) => {
                // **`KT-841b`** — `get_size` qua IPC: word đóng gói `status | cols<<8 | rows<<24`.
                get_sizes += 1;
                term_line!(
                    "get_size status={} cols={} rows={}",
                    size_status(word),
                    size_cols(word),
                    size_rows(word)
                );
                Reply::GetSize(word).encode()
            }
            Err(error) => {
                errors += 1;
                let method = label & !term::REPLY_BIT;
                term_line!(
                    "err={} abi={} errors={} method={}",
                    error.name(),
                    error.abi_code(),
                    errors,
                    method_name(method)
                );
                error_reply(label)
            }
        };
        // (5) Dọn **mỗi request**: gỡ mapping rồi trả ô window (kernel bỏ qua cap khi ô bận).
        if mapped {
            let _ = syscall7(
                SYS_CALL,
                WINDOW_CAP,
                info(FRAME_UNMAP_METHOD, 0, false, 2),
                SELF_VSPACE,
                CLIENT_BUF_VA,
                0,
                0,
            );
        }
        if caps.count > 0 {
            let deleted = syscall7(
                SYS_CALL,
                SLOT_CSPACE,
                info(CNODE_DELETE_METHOD, 0, false, 1),
                WINDOW_CAP,
                0,
                0,
                0,
            );
            if deleted[0] != 0 {
                errors += 1;
                term_line!("# term: window delete err={} errors={}", deleted[0], errors);
            }
        }
        // (6) Reply — luôn gửi cho mọi request đã `Recv` (kể cả lỗi), để `Call` không treo.
        if !send_reply(raw, reply_mr) {
            errors += 1;
            term_line!("# term: reply err errors={}", errors);
        }
    }
    term_line!(
        "# term: serve puts={} gets={} errors={} out={} in={} input={} badslots={} ring={} resizes={} get_sizes={} stop=budget",
        puts,
        gets,
        errors,
        total_out,
        total_in,
        input_bytes,
        bad_slots,
        ring_ok as u8,
        resizes,
        get_sizes
    );
    exit(0)
}

#[allow(unsafe_code)]
#[no_mangle]
pub extern "C" fn _start() -> ! {
    init_ipc_buffer();
    set_recv_window(WINDOW);
    put(b"# term: up ok=1\n");
    core_selftest();
    register_name();
    rt_main()
}

// Bản desktop link `vifast_rt` (nó đã có `#[panic_handler]` — trùng lang item nếu giữ
// handler riêng bên dưới, khuôn `gpukey_qemu`); bản thường giữ handler tại chỗ.
#[cfg(not(desktop_gpu))]
#[panic_handler]
fn panic(_info: &core::panic::PanicInfo<'_>) -> ! {
    // `panic` trong U-mode ⇒ mã thoát khác 0 (kernel coi tác vụ đã chết bất thường).
    put(b"# term: panic\n");
    exit(99)
}
