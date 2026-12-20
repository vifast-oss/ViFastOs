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
    fill_window_counts, hit_test, render_desktop_static, render_desktop_static_with_ime,
    ui_key_from_bytes, ConfirmState, DesktopState, EditorPane, FieldView, ImeView, NodeView,
    UiAction, UiHit, UiKey, MAX_WINDOWS,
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
    decode_ps_reply, Actor, AuditOutcome, GuestDesktop, PromptKind, PromptOutcome, WsState,
    WS_HANDSHAKE_MAX, WS_LISTEN_PORT, WS_MAX_CLIENTS,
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
mod ws_io;
#[cfg(desktop_gpu)]
use ws_io::*;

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

/// **`KT-865`** — dòng hiển thị **Local seat** một lần (vd plaintext token lúc mint); không
/// phải marker log, không đi vào audit/WS/cây. Chỉ gọi từ đường native Local.
#[cfg(desktop_gpu)]
macro_rules! local_line {
    ($($arg:expr),* $(,)?) => {{
        let mut line = Line::new();
        let _ = write!(line, "# [LOCAL] ");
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

mod server;
use server::*;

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
    /// **`KT-880`** — IME native Terminal/Editor (Telex/VNI, preedit/commit, gating field).
    ime: desktop_ime::ImeState,
    /// **`KT-872`** — transport app bridge thật (app process CNode riêng ↔ gateway `KT-870`)
    /// qua 3 cap bridge ô 49/50/51 + `Frame` 4 KiB map tại `app_bridge::APP_BRIDGE_VA`.
    app_bridge: app_bridge::AppBridge,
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
mod app_bridge;
#[cfg(desktop_gpu)]
mod app_selftest;
#[cfg(desktop_gpu)]
mod desktop;
#[cfg(desktop_gpu)]
mod desktop_ime;
#[cfg(desktop_gpu)]
mod desktop_pair;
#[cfg(desktop_gpu)]
mod desktop_ui;
#[cfg(desktop_gpu)]
mod desktop_ws;

#[cfg(desktop_gpu)]
impl Desktop {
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
    // **`KT-880`** — chống nhiễu serial khi có hoạt động bàn phím/terminal: marker `idle tick`
    // chỉ in khi `input_bytes` không đổi kể từ cửa sổ trước (đúng nghĩa idle; `dm18-idle.sh`
    // không gửi input nên vẫn thấy marker; `desktop-sync.sh` check 15 gửi `echo hNN` liên tục
    // nên không còn chen giữa dòng echo của shell — race hạ tầng quan sát được 2026-12-20).
    #[cfg(desktop_gpu)]
    let mut idle_input_bytes = input_bytes;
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
        // **`KT-873`** — Elm (Files/Processes/Text/Editor) dựng ở đây, không trong `Desktop::init`.
        d.boot_elm();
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
    // **`KT-870`** — self-test app bridge **sau khi `Desktop::init` trả về** (khung init đã
    // giải phóng, tránh tràn stack 28 KiB) và **chỉ khi** cnode `termsrv` có cap bridge
    // (`app-rig` copy ô 50/51); ảnh `product-desktop` thường (không `app-rig`) bỏ qua. Chạy sau
    // khi sink audit bền đã cài (trong `init`) ⇒ mọi bản ghi app_* đều `write+sync`.
    #[cfg(desktop_gpu)]
    if let Some(d) = desktop.as_mut() {
        #[cfg(not(app_rig_kt872))]
        if app_selftest::bridge_present() {
            let _ = app_selftest::run(d);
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
                if idle_next_tick != 0 && input_bytes == idle_input_bytes {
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
                idle_input_bytes = input_bytes;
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
    #[cfg(vfk_probe)]
    vfk_probe::run();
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

// **`KT-889`** — probe engine ViFastKey vendored (rig `vfk-probe`, không bật mặc định).
#[cfg(vfk_probe)]
mod vfk_probe;
