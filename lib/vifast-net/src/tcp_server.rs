// SPDX-License-Identifier: MIT OR Apache-2.0
//! TCP **passive-open** — phía **server** của RFC 793 trên bảng cố định, không cấp phát.
//!
//! # Vì sao tệp này tồn tại (`KT-844a`, `DM-07` phần 1)
//!
//! `crate::tcp` chỉ có máy trạng thái **client** (`connect` chủ động). `DM-07` cần server
//! nhận kết nối vào (`listen`/`accept` của `socket.vidl`): `SYN` → `SYN+ACK` → `ACK` thứ ba →
//! hàng chờ `accept`. Toàn bộ **quyết định** giao thức nằm ở đây (crate thuần, host test được),
//! còn `user/netsrv` (`KT-844b`) chỉ còn phần demux 4-tuple + ánh xạ vào `SocketServer`.
//!
//! # Máy trạng thái
//!
//! ```text
//! Listen (TcpServer, cổng) ──SYN──▶ SynReceived (mảng cố định MAX_SYN_BACKLOG)
//!        ▲                              │  ▲ SYN trùng cùng ISN, hoặc RTO: gửi lại SYN+ACK
//!        │ timeout (tick/on_segment)    │  │
//!        └──────────────────────────────┤  │
//!                                       ▼  │
//!                                 ACK thứ ba
//!                                       │
//!                                       ▼
//!                          Established (hàng chờ accept cố định MAX_ACCEPT_QUEUE)
//!                                       │
//!          peer FIN ──▶ CloseWait        │ ta gọi close()
//!          (đọc cạn đệm rồi EOF)         ▼
//!                                    FinWait1 ──ACK FIN──▶ FinWait2 ──FIN peer──▶ Closed
//!                                       │                                      ▲
//!                                       └──── FIN peer (chưa ACK FIN ta) ──▶ Closing ┘
//!          CloseWait ──close()──▶ LastAck ──ACK FIN──▶ Closed
//! ```
//!
//! `SynReceived` chỉ là **metadata** (40 byte/entry, không có đệm nhận); `Established` mới có
//! [`ServerConn`] với đệm nhận cố định [`RCV_BUF_CAP`]. Hàng chờ `accept` giữ [`ServerConn`] đã
//! `Established` (kể cả payload tới trên `ACK` thứ ba hoặc ngay sau, trước khi tầng trên kịp
//! `accept`), nên không mất byte nào.
//!
//! # Luật fail-closed (cùng khuôn [`crate::tcp`])
//!
//! - **Không** option TCP/cửa sổ scale/SACK/timestamp: header luôn 20 byte; gói có option bị
//!   [`TcpHeader::parse`] chấp nhận nhưng payload đã cắt theo `data offset`; crate không ghi option.
//! - Checksum, `data offset`, reserved bit, tổ hợp cờ do [`TcpHeader::parse`] kiểm **trước**
//!   (caller truyền `verify_checksum = true`); gói hỏng không bao giờ tới máy trạng thái.
//! - `SYN` kèm `ACK` hoặc payload ⇒ [`TcpError::BadFlags`]; `ACK` thứ ba sai ⇒
//!   [`TcpError::BadAck`]; dữ liệu/FIN sau khi đã nhận FIN của peer ⇒ [`TcpError::BadState`] —
//!   **không** đổi trạng thái. `SYN` thuần cùng 4-tuple khác `ISN` (half-open) hoặc tới conn
//!   đang trong hàng chờ ⇒ **reset**: xoá entry/conn, trả `RST|ACK`, tăng `syn_resets`.
//! - Gói ngoài cửa sổ / trùng / lỗ hổng: bỏ dữ liệu và **ACK lại** (RFC 793 §3.9), không phải lỗi.
//! - Dữ liệu **vượt cửa sổ quảng bá** hoặc đệm đầy: **không** nhận một phần — bỏ cả segment,
//!   ACK lại `rcv_nxt` (client sẽ gửi lại); không bao giờ ghi quá [`RCV_BUF_CAP`].
//! - `ACK` vượt `snd_nxt` ⇒ [`TcpError::BadAck`]; `send` khi chưa mở/đã gửi FIN ⇒
//!   [`TcpError::NotEstablished`]; payload rỗng/quá MSS ⇒ [`TcpError::PayloadTooLarge`];
//!   cửa sổ peer 0/quá hẹp ⇒ [`TcpError::ZeroWindow`]/[`TcpError::WindowTooSmall`].
//! - **Từ chối khi đầy** (ghi rõ vì `KT-844b` cần in evidence):
//!   * `SynReceived` đầy (đủ `backlog`): `SYN` ⇒ trả **`RST|ACK`** (`seq = 0`, `ack = seq + 1`),
//!     tăng `syn_refused`/`rst_sent`;
//!   * hàng chờ `accept` đầy khi `ACK` thứ ba tới: xoá entry `SynReceived`, trả **`RST|ACK`**
//!     (`seq = SEG.ACK`, `ack = SEG.SEQ + payload + FIN`), tăng `refused_accept`/`rst_sent`;
//!   * gói lạc (không khớp 4-tuple nào) tới cổng listen (trừ `RST`): `RST|ACK` theo RFC 793;
//!   * `RST` khớp 4-tuple: **xoá im lặng** entry `SynReceived`/hàng chờ; với [`ServerConn`] đã
//!     `accept`: `state = Closed`, `reset = true`.
//! - **RTO/retransmit** ([`TcpServer::poll_timers`], `KT-868`): `SYN+ACK` được gửi lại idempotent
//!   khi `SYN` trùng cùng `ISN` **hoặc** quá `retransmit` (tối đa [`MAX_RETRANSMITS`] lần) rồi
//!   hết hạn ở `syn_timeout`; `FIN` trên conn còn trong hàng chờ (và [`ServerConn::poll_timer`]
//!   cho conn đã `accept` nếu tầng trên giữ lại) được gửi lại tối đa [`MAX_RETRANSMITS`] lần.
//!   **Không** có RTO/retransmit cho **dữ liệu** gửi đi: [`ServerConn`] không có đệm TX (giữ
//!   ngân sách `ServerConn <= RCV_BUF_CAP + 128`); mất một segment dữ liệu server gửi là mất
//!   thật cho tới khi có đệm TX/budget mới.
//!
//! # ISS
//!
//! `ISS` **không** là hằng số: [`TcpServer::on_segment`] trộn `clock` của caller (`now`), bộ đếm
//! nội bộ tăng mỗi lần tạo entry, `seed` của caller và 4-tuple — nối lại cùng 4-tuple ở cùng
//! thời điểm vẫn ra `ISS` khác. Crate không có RNG riêng (không dependency, `no_std`).
//!
//! # Bộ nhớ (0 cấp phát, 0 `unsafe`)
//!
//! | Thành phần | Kích thước (trên máy test 64-bit) |
//! |---|---|
//! | `SynEntry` | 40 byte (mảng tối đa [`MAX_SYN_BACKLOG`] = 4 ⇒ 160 byte) |
//! | `ServerConn` | 1.096 byte (metadata + đệm nhận [`RCV_BUF_CAP`] = 1024 + timer RTO) |
//! | `TcpServer` | 2.464 byte (`config` + `SynEntry` 4 + hàng chờ 2 × `ServerConn`) |
//!
//! `TcpServer` **không** chứa kết nối đã `accept`: [`TcpServer::accept`] **chuyển** `ServerConn`
//! sang bảng phiên của tầng trên (`SocketServer`: 1 ô `Listening` giữ `TcpServer`, tối đa 3 ô
//! `Connected` giữ `ServerConn` — `MAX_SESSIONS = 4` không tăng).
//!
//! # API cho `KT-844b` (demux 4-tuple + `SocketServer`)
//!
//! 1. `listen(handle, port, backlog)` → `TcpServer::new(ServerConfig { our_ip, port, backlog:
//!    backlog.min(MAX_SYN_BACKLOG), rcv_window, max_payload, syn_timeout, retransmit, seed })` —
//!    `retransmit` là RTO `> 0` (mặc định `syn_timeout / 4`, như `io_timeout / 4` của netsrv);
//!    lỗi cấu hình là [`ServerError::name`] (`InvalidArgument`); trùng cổng do `SocketServer`
//!    kiểm (`Busy`).
//! 2. Demux gói TCP đến: parse `TcpHeader::parse(src, dst, buf, true)`; **trước** gọi
//!    [`TcpServer::on_segment`] thử các `ServerConn` đã `accept` khớp 4-tuple (`remote_ip`/
//!    `remote_port`/`dst_port`), mỗi cái gọi [`ServerConn::on_segment`]; không khớp thì giao
//!    `TcpServer::on_segment(now, src_ip, &seg)`. Cả hai trả [`ServerResult`] với tối đa 2
//!    [`TcpHeader`] cần encode (`header.encode(our_ip, peer_ip, payload, &mut buf)`) rồi bọc
//!    IPv4/Ethernet + MAC (ARP cache của `Stack`).
//! 3. Mỗi vòng event loop gọi `TcpServer::poll_timers(now, &mut ServerEmits)` rồi encode + gửi
//!    từng [`ServerEmit`] (`peer_ip` + `header`, payload rỗng) bằng MAC tra ARP; `tick(now)` chỉ
//!    dọn `SynReceived` hết hạn (không phát retransmit). `poll_timers` cũng gửi lại `FIN` của
//!    conn đang chờ `accept`; với conn đã `accept` gọi [`ServerConn::poll_timer`] mỗi vòng.
//!    `accept` là **non-blocking**: [`TcpServer::accept`] trả `Some(conn)` ngay nếu hàng chờ có
//!    kết nối, `None` nếu rỗng — nhét `conn` vào ô `SessionState::Connected` (cùng `badge` của
//!    listener), cấp `new_handle`; `ServerConn::recv` đọc đệm (0 = chưa có dữ liệu, xem
//!    [`ServerConn::is_eof`]), `ServerConn::send`/`close` trả `TcpHeader` để encode.
//! 4. `close(listen_handle)`: bỏ `TcpServer` (mọi `SynReceived`/hàng chờ bị huỷ theo) — listener
//!    mở lại cùng cổng được. `close(conn_handle)`: gọi [`ServerConn::close`] (gửi `FIN`), rồi
//!    `sessions[index].take()` như hiện tại; `ServerConn` bị drop ⇒ ô nhớ cố định tái dùng.

use core::fmt;

use crate::addr::Ipv4Addr;
use crate::tcp::{
    TcpError, TcpHeader, TcpSegment, DEFAULT_MSS, FLAG_ACK, FLAG_FIN, FLAG_PSH, FLAG_RST, FLAG_SYN,
    MAX_RETRANSMITS,
};
use crate::tcp_client::past_deadline;

/// Số entry `SynReceived` tối đa (backlog tĩnh cố định).
pub const MAX_SYN_BACKLOG: usize = 4;
/// Số kết nối `Established` tối đa trong hàng chờ `accept` (tính cả payload tới sớm).
pub const MAX_ACCEPT_QUEUE: usize = 2;
/// Sức chứa đệm nhận của **một** kết nối `Established` (byte).
pub const RCV_BUF_CAP: usize = 1024;
/// Số hành động tối đa một segment trả về (SYN+ACK/ACK/RST; chừa một chỗ).
pub const SERVER_MAX_ACTIONS: usize = 2;
/// Số emit tối đa một listener trả về trong một lượt [`TcpServer::poll_timers`]
/// (`SYN+ACK` của backlog + `FIN` của hàng chờ `accept`).
pub const SERVER_MAX_EMITS: usize = MAX_SYN_BACKLOG + MAX_ACCEPT_QUEUE;

/// Lỗi cấu hình `listen` — mỗi biến thể là một kết luận, in qua [`ServerError::name`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServerError {
    /// `our_ip` là `0.0.0.0` hoặc broadcast — không phải IP unicast dùng được.
    OurIp,
    /// Cổng đích `0` — không hợp lệ (TCP).
    Port,
    /// `backlog` `0` hoặc lớn hơn [`MAX_SYN_BACKLOG`].
    Backlog,
    /// `rcv_window` `0` hoặc lớn hơn [`RCV_BUF_CAP`] (không quảng bá quá đệm thật).
    Window,
    /// `max_payload` `0` hoặc lớn hơn [`DEFAULT_MSS`].
    MaxPayload,
    /// `syn_timeout` `0` — entry `SynReceived` sẽ không bao giờ hết hạn.
    SynTimeout,
    /// `retransmit` `0` — RTO `0` sẽ gửi lại vô hạn trong cùng một mốc thời gian.
    Retransmit,
}

impl ServerError {
    /// Tên ổn định để in trong evidence (D2-102: không in số trần).
    pub const fn name(self) -> &'static str {
        match self {
            Self::OurIp => "tcp-server-our-ip",
            Self::Port => "tcp-server-port",
            Self::Backlog => "tcp-server-backlog",
            Self::Window => "tcp-server-window",
            Self::MaxPayload => "tcp-server-max-payload",
            Self::SynTimeout => "tcp-server-syn-timeout",
            Self::Retransmit => "tcp-server-retransmit",
        }
    }
}

/// Cấu hình một listener passive-open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ServerConfig {
    /// IP của ta (đích của mọi gói tới listener).
    pub our_ip: Ipv4Addr,
    /// Cổng lắng nghe (`!= 0`).
    pub port: u16,
    /// Trần số entry `SynReceived` đồng thời (`1..=MAX_SYN_BACKLOG`).
    pub backlog: usize,
    /// Cửa sổ nhận quảng bá tối đa (`1..=RCV_BUF_CAP`).
    pub rcv_window: u16,
    /// MSS một segment dữ liệu gửi đi (`1..=DEFAULT_MSS`).
    pub max_payload: usize,
    /// Hạn `SynReceived` chưa nhận `ACK` thứ ba (cùng đơn vị `now` của caller).
    pub syn_timeout: u64,
    /// RTO gửi lại gói điều khiển (`SYN+ACK`/`FIN`, cùng đơn vị `now` của caller); phải `> 0`.
    pub retransmit: u64,
    /// Seed trộn `ISS` do caller cấp (cùng bộ đếm nội bộ + clock + 4-tuple).
    pub seed: u32,
}

impl ServerConfig {
    /// Cấu hình mặc định an toàn: backlog đầy, cửa sổ bằng [`RCV_BUF_CAP`], MSS = [`DEFAULT_MSS`],
    /// RTO = `syn_timeout / 4` (tối thiểu 1 — cùng tinh thần `io_timeout / 4` của netsrv).
    pub const fn new(our_ip: Ipv4Addr, port: u16, syn_timeout: u64, seed: u32) -> Self {
        Self {
            our_ip,
            port,
            backlog: MAX_SYN_BACKLOG,
            rcv_window: RCV_BUF_CAP as u16,
            max_payload: DEFAULT_MSS,
            syn_timeout,
            retransmit: if syn_timeout / 4 == 0 {
                1
            } else {
                syn_timeout / 4
            },
            seed,
        }
    }

    /// Kiểm cấu hình — sai ⇒ [`ServerError`] (fail-closed, không tự sửa số).
    pub const fn validate(&self) -> Result<(), ServerError> {
        if self.our_ip.is_unspecified() || self.our_ip.is_broadcast() {
            return Err(ServerError::OurIp);
        }
        if self.port == 0 {
            return Err(ServerError::Port);
        }
        if self.backlog == 0 || self.backlog > MAX_SYN_BACKLOG {
            return Err(ServerError::Backlog);
        }
        if self.rcv_window == 0 || self.rcv_window as usize > RCV_BUF_CAP {
            return Err(ServerError::Window);
        }
        if self.max_payload == 0 || self.max_payload > DEFAULT_MSS {
            return Err(ServerError::MaxPayload);
        }
        if self.syn_timeout == 0 {
            return Err(ServerError::SynTimeout);
        }
        if self.retransmit == 0 {
            return Err(ServerError::Retransmit);
        }
        Ok(())
    }
}

/// Trạng thái một kết nối đã qua bắt tay (phía server).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServerState {
    /// Hai chiều mở (đã nhận `ACK` thứ ba).
    Established,
    /// Peer đã gửi `FIN` (đã ACK); ta còn gửi được cho tới khi gọi [`ServerConn::close`].
    CloseWait,
    /// Ta đã gửi `FIN`, chờ `ACK`.
    FinWait1,
    /// `FIN` của ta đã được ACK, chờ `FIN` của peer.
    FinWait2,
    /// Peer gửi `FIN` trước khi `FIN` của ta được ACK.
    Closing,
    /// Hai `FIN` đã trao đổi, chờ `ACK` cuối cho `FIN` của ta.
    LastAck,
    /// Đã đóng (hoặc bị `RST` — xem [`ServerConn::reset`]).
    Closed,
}

/// Danh sách `TcpHeader` cần gửi (cỡ cố định, không cấp phát).
#[derive(Clone, Copy, Debug)]
pub struct ServerActions {
    items: [Option<TcpHeader>; SERVER_MAX_ACTIONS],
    len: usize,
}

impl ServerActions {
    /// Danh sách rỗng.
    pub const fn new() -> Self {
        Self {
            items: [None; SERVER_MAX_ACTIONS],
            len: 0,
        }
    }

    /// Thêm một header; đầy thì bỏ (không xảy ra với `SERVER_MAX_ACTIONS` = 2).
    fn push(&mut self, header: TcpHeader) {
        debug_assert!(self.len < SERVER_MAX_ACTIONS, "ServerActions đầy");
        if self.len < SERVER_MAX_ACTIONS {
            self.items[self.len] = Some(header);
            self.len += 1;
        }
    }

    /// Số header.
    pub const fn len(&self) -> usize {
        self.len
    }

    /// `true` nếu không có header nào.
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Header thứ `index`.
    pub fn get(&self, index: usize) -> Option<TcpHeader> {
        if index < self.len {
            self.items[index]
        } else {
            None
        }
    }

    /// Duyệt các header theo thứ tự.
    pub fn iter(&self) -> impl Iterator<Item = TcpHeader> + '_ {
        self.items[..self.len].iter().filter_map(|item| *item)
    }
}

impl Default for ServerActions {
    fn default() -> Self {
        Self::new()
    }
}

impl PartialEq for ServerActions {
    fn eq(&self, other: &Self) -> bool {
        self.len == other.len && self.iter().eq(other.iter())
    }
}

impl Eq for ServerActions {}

/// Một gói tầng trên phải encode + gửi tới `peer_ip` (header đã có đủ cổng/seq/ack/cờ).
#[derive(Clone, Copy, Debug)]
pub struct ServerEmit {
    /// IP peer nhận gói (MAC do caller tra ARP).
    pub peer_ip: Ipv4Addr,
    /// Header cần gửi (payload rỗng).
    pub header: TcpHeader,
}

/// Danh sách emit cố định của một listener trong một lượt timer (0 cấp phát).
#[derive(Clone, Copy, Debug, Default)]
pub struct ServerEmits {
    items: [Option<ServerEmit>; SERVER_MAX_EMITS],
    len: usize,
}

impl ServerEmits {
    /// Danh sách rỗng.
    pub const fn new() -> Self {
        Self {
            items: [None; SERVER_MAX_EMITS],
            len: 0,
        }
    }

    /// Thêm một emit; đầy thì bỏ (không xảy ra khi capacity = backlog + hàng chờ).
    fn push(&mut self, emit: ServerEmit) {
        debug_assert!(self.len < SERVER_MAX_EMITS, "ServerEmits đầy");
        if self.len < SERVER_MAX_EMITS {
            self.items[self.len] = Some(emit);
            self.len += 1;
        }
    }

    /// Số emit.
    pub const fn len(&self) -> usize {
        self.len
    }

    /// `true` nếu không có emit nào.
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Emit thứ `index`.
    pub fn get(&self, index: usize) -> Option<ServerEmit> {
        if index < self.len {
            self.items[index]
        } else {
            None
        }
    }

    /// Duyệt các emit theo thứ tự (SYN+ACK trước, rồi FIN hàng chờ).
    pub fn iter(&self) -> impl Iterator<Item = ServerEmit> + '_ {
        self.items[..self.len].iter().filter_map(|item| *item)
    }
}

/// Kết quả xử lý **một** segment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ServerResult {
    /// Các `TcpHeader` phải encode + gửi tới peer của segment (payload luôn rỗng ở đây).
    pub actions: ServerActions,
    /// Số byte payload đã chép vào đệm nhận của kết nối.
    pub delivered: usize,
    /// `true` ⇔ segment vừa hoàn tất bắt tay và đẩy một kết nối mới vào hàng chờ `accept`.
    pub queued: bool,
}

impl ServerResult {
    /// Kết quả rỗng.
    pub const fn new() -> Self {
        Self {
            actions: ServerActions::new(),
            delivered: 0,
            queued: false,
        }
    }
}

impl Default for ServerResult {
    fn default() -> Self {
        Self::new()
    }
}

/// Bộ đếm evidence của listener (chỉ các sự kiện `TcpServer` **tự thấy**: listener, `SynReceived`,
/// hàng chờ `accept`; kết nối đã `accept` do tầng trên giữ — xem [`ServerConn`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ServerStats {
    /// `SYN` hợp lệ đã tạo entry `SynReceived`.
    pub syns: u32,
    /// `SYN` trùng (cùng `ISN`) ⇒ gửi lại `SYN+ACK` idempotent.
    pub syn_retransmits: u32,
    /// `SYN` bị từ chối vì backlog đầy.
    pub syn_refused: u32,
    /// Entry `SynReceived` bị dọn vì hết hạn.
    pub syn_timeouts: u32,
    /// `ACK` thứ ba hợp lệ ⇒ kết nối vào hàng chờ `accept` (kể cả nếu sau đó bị RST).
    pub established: u32,
    /// `ACK` thứ ba bị từ chối vì hàng chờ `accept` đầy.
    pub refused_accept: u32,
    /// `RST` khớp 4-tuple đã xoá entry/queue.
    pub rst_received: u32,
    /// `RST` do server gửi (backlog đầy, queue đầy, gói lạc).
    pub rst_sent: u32,
    /// `FIN` của peer đã nhận trên kết nối còn trong hàng chờ.
    pub fins_received: u32,
    /// `SYN+ACK` gửi lại do hết RTO trên entry `SynReceived` (không phải do `SYN` trùng).
    pub syn_rto_retransmits: u32,
    /// `FIN` gửi lại do hết RTO trên kết nối còn trong hàng chờ `accept`.
    pub fin_retransmits: u32,
    /// `SYN` tới 4-tuple đã có (half-open khác `ISN` hoặc conn trong hàng chờ) ⇒ reset + RST.
    pub syn_resets: u32,
    /// Segment mang dữ liệu đã nhận trên kết nối còn trong hàng chờ.
    pub data_segments: u32,
    /// Tổng byte dữ liệu đã chép vào đệm nhận trên kết nối còn trong hàng chờ.
    pub bytes_received: u32,
    /// Số kết nối đã giao cho tầng trên qua [`TcpServer::accept`].
    pub accepted: u32,
}

/// Một entry `SynReceived` (half-open) — chỉ metadata, **không** có đệm nhận.
#[derive(Clone, Copy)]
struct SynEntry {
    remote_ip: Ipv4Addr,
    remote_port: u16,
    irs: u32,
    iss: u32,
    created: u64,
    last_sent: u64,
    retransmits: u8,
}

/// `true` ⇔ `a` không đứng trước `b` trong không gian số thứ tự (so sánh có wrap).
const fn seq_ge(a: u32, b: u32) -> bool {
    a.wrapping_sub(b) < u32::MAX / 2
}

/// `true` ⇔ `a` đứng **sau** `b` (so sánh có wrap).
const fn seq_gt(a: u32, b: u32) -> bool {
    a != b && seq_ge(a, b)
}

/// Header RST|ACK trả lời một segment bị từ chối (RFC 793: `SEQ = SEG.ACK` nếu có ACK,
/// ngược lại `0`; `ACK = SEG.SEQ + SEG.LEN`).
fn refusal_rst(local_port: u16, seg: &TcpSegment<'_>) -> TcpHeader {
    let header = seg.header;
    let flags_len = u32::from(header.has(FLAG_SYN) || header.has(FLAG_FIN));
    let ack = header
        .seq
        .wrapping_add(seg.payload().len() as u32)
        .wrapping_add(flags_len);
    let seq = if header.has(FLAG_ACK) { header.ack } else { 0 };
    TcpHeader::new(
        local_port,
        header.src_port,
        seq,
        ack,
        FLAG_RST | FLAG_ACK,
        0,
    )
}

/// Một kết nối TCP phía server đã qua bắt tay — **sở hữu** đệm nhận cố định.
///
/// `TcpServer::accept` **chuyển** giá trị này cho tầng trên; từ đó tầng trên gọi
/// [`ServerConn::on_segment`], [`ServerConn::recv`], [`ServerConn::send`],
/// [`ServerConn::close`]. Đệm nhận là mảng `[u8; RCV_BUF_CAP]` trong struct — 0 cấp phát.
pub struct ServerConn {
    state: ServerState,
    local_ip: Ipv4Addr,
    local_port: u16,
    remote_ip: Ipv4Addr,
    remote_port: u16,
    iss: u32,
    irs: u32,
    snd_una: u32,
    snd_nxt: u32,
    snd_wnd: u16,
    rcv_nxt: u32,
    rcv_window: u16,
    max_payload: usize,
    retransmit: u64,
    rto_at: u64,
    rto_retries: u8,
    rto_armed: bool,
    fin_sent: bool,
    fin_acked: bool,
    peer_fin: bool,
    reset: bool,
    rejected: bool,
    buf: [u8; RCV_BUF_CAP],
    head: u16,
    len: u16,
}

impl fmt::Debug for ServerConn {
    /// In metadata (không in 1024 byte đệm) — đủ cho `Session`/evidence của `KT-844b`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ServerConn")
            .field("state", &self.state)
            .field("local_ip", &self.local_ip)
            .field("local_port", &self.local_port)
            .field("remote_ip", &self.remote_ip)
            .field("remote_port", &self.remote_port)
            .field("snd_una", &self.snd_una)
            .field("snd_nxt", &self.snd_nxt)
            .field("rcv_nxt", &self.rcv_nxt)
            .field("buffered", &self.len)
            .field("peer_fin", &self.peer_fin)
            .field("fin_sent", &self.fin_sent)
            .field("fin_retries", &self.rto_retries)
            .field("reset", &self.reset)
            .field("rejected", &self.rejected)
            .finish()
    }
}

impl ServerConn {
    /// Dựng từ entry `SynReceived` (chỉ gọi sau khi `ACK` thứ ba đã hợp lệ).
    fn from_syn(cfg: &ServerConfig, entry: &SynEntry) -> Self {
        Self {
            state: ServerState::Established,
            local_ip: cfg.our_ip,
            local_port: cfg.port,
            remote_ip: entry.remote_ip,
            remote_port: entry.remote_port,
            iss: entry.iss,
            irs: entry.irs,
            snd_una: entry.iss,
            snd_nxt: entry.iss.wrapping_add(1),
            snd_wnd: 0,
            rcv_nxt: entry.irs.wrapping_add(1),
            rcv_window: cfg.rcv_window,
            max_payload: cfg.max_payload,
            retransmit: cfg.retransmit,
            rto_at: 0,
            rto_retries: 0,
            rto_armed: false,
            fin_sent: false,
            fin_acked: false,
            peer_fin: false,
            reset: false,
            rejected: false,
            buf: [0u8; RCV_BUF_CAP],
            head: 0,
            len: 0,
        }
    }

    /// Trạng thái hiện tại.
    pub const fn state(&self) -> ServerState {
        self.state
    }

    /// IP của ta.
    pub const fn local_ip(&self) -> Ipv4Addr {
        self.local_ip
    }

    /// Cổng của ta (cổng listener).
    pub const fn local_port(&self) -> u16 {
        self.local_port
    }

    /// IP peer.
    pub const fn remote_ip(&self) -> Ipv4Addr {
        self.remote_ip
    }

    /// Cổng peer.
    pub const fn remote_port(&self) -> u16 {
        self.remote_port
    }

    /// `ISS` của ta.
    pub const fn iss(&self) -> u32 {
        self.iss
    }

    /// `IRS` của peer.
    pub const fn irs(&self) -> u32 {
        self.irs
    }

    /// Số thứ tự gửi chưa được ACK.
    pub const fn snd_una(&self) -> u32 {
        self.snd_una
    }

    /// Số thứ tự gửi kế tiếp.
    pub const fn snd_nxt(&self) -> u32 {
        self.snd_nxt
    }

    /// Cửa sổ gửi mà peer quảng bá.
    pub const fn snd_wnd(&self) -> u16 {
        self.snd_wnd
    }

    /// Số thứ tự nhận kế tiếp.
    pub const fn rcv_nxt(&self) -> u32 {
        self.rcv_nxt
    }

    /// Cửa sổ nhận tối đa đã cấu hình.
    pub const fn rcv_window(&self) -> u16 {
        self.rcv_window
    }

    /// Cửa sổ nhận **hiện tại** đang quảng bá (đã trừ byte trong đệm).
    pub fn advertised_window(&self) -> u16 {
        let free = RCV_BUF_CAP - usize::from(self.len);
        let window = usize::from(self.rcv_window).min(free);
        window as u16
    }

    /// MSS một segment dữ liệu gửi đi.
    pub const fn max_payload(&self) -> usize {
        self.max_payload
    }

    /// Số byte đang nằm trong đệm nhận.
    pub const fn buffered(&self) -> usize {
        self.len as usize
    }

    /// `true` ⇔ peer đã gửi `FIN` (đã ACK); đọc cạn đệm rồi [`ServerConn::is_eof`] mới `true`.
    pub const fn peer_fin(&self) -> bool {
        self.peer_fin
    }

    /// `true` ⇔ peer đã đóng (FIN) **và** đệm nhận đã cạn — lần [`ServerConn::recv`] kế tiếp trả `0`.
    pub const fn is_eof(&self) -> bool {
        self.peer_fin && self.len == 0
    }

    /// `true` ⇔ kết nối bị peer huỷ bằng `RST`.
    pub const fn reset(&self) -> bool {
        self.reset
    }

    /// **`KT-853`** — `true` ⇔ conn đã bị đánh dấu từ chối (`mark_rejected`); `accept` phải bỏ.
    pub const fn rejected(&self) -> bool {
        self.rejected
    }

    /// **`KT-853`** — đánh dấu conn đã bị từ chối tầng trên (`503` + `FIN`) để
    /// [`TcpServer::accept`] không bao giờ trả nó lại cho tầng trên.
    pub fn mark_rejected(&mut self) {
        self.rejected = true;
    }

    /// `true` ⇔ ta đã gửi `FIN`.
    pub const fn fin_sent(&self) -> bool {
        self.fin_sent
    }

    /// `true` ⇔ `FIN` của ta đã được ACK.
    pub const fn fin_acked(&self) -> bool {
        self.fin_acked
    }

    /// Số lần đã gửi lại `FIN` vì hết RTO (tối đa [`MAX_RETRANSMITS`]).
    pub const fn fin_retries(&self) -> u8 {
        self.rto_retries
    }

    /// Ghép `payload` vào cuối đệm (vòng); yêu cầu `payload.len() <= C - len`.
    fn append(&mut self, payload: &[u8]) {
        debug_assert!(payload.len() <= RCV_BUF_CAP - usize::from(self.len));
        let head = usize::from(self.head);
        let len = usize::from(self.len);
        let tail = (head + len) % RCV_BUF_CAP;
        let first = payload.len().min(RCV_BUF_CAP - tail);
        self.buf[tail..tail + first].copy_from_slice(&payload[..first]);
        if first < payload.len() {
            self.buf[..payload.len() - first].copy_from_slice(&payload[first..]);
        }
        self.len = (len + payload.len()) as u16;
    }

    /// Header `ACK`/`FIN|ACK` với `seq = snd_nxt`, `ack = rcv_nxt`, cửa sổ hiện tại.
    fn ack_header(&self, flags: u8) -> TcpHeader {
        TcpHeader::new(
            self.local_port,
            self.remote_port,
            self.snd_nxt,
            self.rcv_nxt,
            flags,
            self.advertised_window(),
        )
    }

    /// Xử lý **một** segment peer gửi tới kết nối đã `accept`.
    ///
    /// Trả [`ServerResult`] (tối đa một `ACK`/`FIN` cần gửi; payload đã chép vào đệm và đếm ở
    /// `delivered`). Lỗi codec/trạng thái ⇒ [`TcpError`] và **không** đổi trạng thái.
    pub fn on_segment(
        &mut self,
        src_ip: Ipv4Addr,
        seg: &TcpSegment<'_>,
    ) -> Result<ServerResult, TcpError> {
        let header = seg.header;
        if src_ip != self.remote_ip
            || header.src_port != self.remote_port
            || header.dst_port != self.local_port
        {
            return Err(TcpError::WrongPort);
        }
        let mut result = ServerResult::new();

        // SYN bất ngờ trên kết nối đã mở: fail-closed, không phá kết nối.
        if header.has(FLAG_SYN) {
            return Err(TcpError::BadState);
        }
        // RST: huỷ (RFC 793 §3.4) — không trả lời.
        if header.has(FLAG_RST) {
            if self.state != ServerState::Closed {
                self.state = ServerState::Closed;
                self.reset = true;
            }
            return Ok(result);
        }

        // ACK: kiểm và cập nhật; chuyển trạng thái do FIN của ta được ACK.
        if header.has(FLAG_ACK) {
            if seq_gt(header.ack, self.snd_nxt) {
                return Err(TcpError::BadAck);
            }
            if seq_gt(header.ack, self.snd_una) {
                self.snd_una = header.ack;
            }
            self.snd_wnd = header.window;
            if self.fin_sent && self.snd_una == self.snd_nxt {
                self.fin_acked = true;
                self.rto_armed = false;
                self.rto_retries = 0;
            }
            match self.state {
                ServerState::FinWait1 if self.fin_acked => self.state = ServerState::FinWait2,
                ServerState::Closing if self.fin_acked => self.state = ServerState::Closed,
                ServerState::LastAck if self.fin_acked => self.state = ServerState::Closed,
                _ => {}
            }
        }

        let payload = seg.payload();
        let has_fin = header.has(FLAG_FIN);
        if payload.is_empty() && !has_fin {
            return Ok(result);
        }
        if self.state == ServerState::Closed {
            return Err(TcpError::BadState);
        }
        if self.peer_fin {
            // Peer đã FIN: chỉ ACK lại bản trùng (kết thúc <= rcv_nxt); dữ liệu mới là sai.
            let end = header
                .seq
                .wrapping_add(payload.len() as u32)
                .wrapping_add(u32::from(has_fin));
            if seq_ge(self.rcv_nxt, end) {
                result.actions.push(self.ack_header(FLAG_ACK));
                return Ok(result);
            }
            return Err(TcpError::BadState);
        }
        if header.seq != self.rcv_nxt {
            // Ngoài cửa sổ / gói trùng / lỗ hổng: bỏ dữ liệu và ACK lại (RFC 793 §3.9).
            result.actions.push(self.ack_header(FLAG_ACK));
            return Ok(result);
        }
        if payload.len() > usize::from(self.advertised_window()) {
            // Vượt cửa sổ quảng bá (hoặc đệm đầy): không nhận một phần — bỏ cả segment, ACK lại.
            result.actions.push(self.ack_header(FLAG_ACK));
            return Ok(result);
        }
        if !payload.is_empty() {
            self.append(payload);
            self.rcv_nxt = self.rcv_nxt.wrapping_add(payload.len() as u32);
            result.delivered = payload.len();
        }
        if has_fin {
            self.rcv_nxt = self.rcv_nxt.wrapping_add(1);
            self.peer_fin = true;
            match self.state {
                ServerState::Established => self.state = ServerState::CloseWait,
                ServerState::FinWait1 => self.state = ServerState::Closing,
                ServerState::FinWait2 => self.state = ServerState::Closed,
                _ => {}
            }
            result.actions.push(self.ack_header(FLAG_ACK));
        } else if !payload.is_empty() {
            result.actions.push(self.ack_header(FLAG_ACK));
        }
        Ok(result)
    }

    /// Đọc tối đa `out.len()` byte đã đệm (FIFO); `0` = chưa có dữ liệu (xem [`ServerConn::is_eof`]).
    pub fn recv(&mut self, out: &mut [u8]) -> usize {
        let available = usize::from(self.len).min(out.len());
        if available == 0 {
            return 0;
        }
        let head = usize::from(self.head);
        let first = available.min(RCV_BUF_CAP - head);
        out[..first].copy_from_slice(&self.buf[head..head + first]);
        if first < available {
            out[first..available].copy_from_slice(&self.buf[..available - first]);
        }
        self.head = ((head + available) % RCV_BUF_CAP) as u16;
        self.len = (usize::from(self.len) - available) as u16;
        available
    }

    /// Cấp số thứ tự cho `payload` và trả `TcpHeader` (`ACK|PSH`) để caller encode + gửi.
    ///
    /// Cho phép ở `Established` và `CloseWait` (half-close: peer đã FIN nhưng ta còn gửi được).
    /// Lỗi: chưa mở/đã gửi FIN ⇒ [`TcpError::NotEstablished`]; rỗng/quá MSS ⇒
    /// [`TcpError::PayloadTooLarge`]; cửa sổ peer 0/quá hẹp ⇒ [`TcpError::ZeroWindow`]/
    /// [`TcpError::WindowTooSmall`]. Header trả về có `seq = snd_nxt` (đã tiến), `ack = rcv_nxt`;
    /// caller encode với `payload` **đúng** đã truyền vào.
    pub fn send(&mut self, payload: &[u8]) -> Result<TcpHeader, TcpError> {
        if !matches!(
            self.state,
            ServerState::Established | ServerState::CloseWait
        ) {
            return Err(TcpError::NotEstablished);
        }
        if payload.is_empty() || payload.len() > self.max_payload {
            return Err(TcpError::PayloadTooLarge);
        }
        if self.snd_wnd == 0 {
            return Err(TcpError::ZeroWindow);
        }
        if payload.len() > usize::from(self.snd_wnd) {
            return Err(TcpError::WindowTooSmall);
        }
        let header = self.ack_header(FLAG_ACK | FLAG_PSH);
        self.snd_nxt = self.snd_nxt.wrapping_add(payload.len() as u32);
        Ok(header)
    }

    /// Header `ACK` thuần với `seq = snd_nxt`, `ack = rcv_nxt`, cửa sổ nhận hiện tại.
    ///
    /// Dùng cho `KT-844b`: sau khi [`ServerConn::recv`] đọc cạn đệm (cửa sổ mở lại từ `0`),
    /// caller gửi một `window_update` để peer biết có thể gửi tiếp — không phải chờ zero-window
    /// probe. Không đổi trạng thái/số thứ tự.
    pub fn window_update(&self) -> TcpHeader {
        self.ack_header(FLAG_ACK)
    }

    /// Gửi `FIN` (cấp số thứ tự cho FIN) và trả `TcpHeader` (`FIN|ACK`) để caller encode + gửi.
    ///
    /// Cho phép ở `Established` và `CloseWait`. `Established` ⇒ `FinWait1`; `CloseWait` (peer
    /// đã FIN) ⇒ `LastAck`. Gọi lần hai ⇒ [`TcpError::NotEstablished`].
    pub fn close(&mut self) -> Result<TcpHeader, TcpError> {
        if !matches!(
            self.state,
            ServerState::Established | ServerState::CloseWait
        ) {
            return Err(TcpError::NotEstablished);
        }
        let header = self.ack_header(FLAG_FIN | FLAG_ACK);
        self.snd_nxt = self.snd_nxt.wrapping_add(1);
        self.fin_sent = true;
        self.rto_armed = false;
        self.rto_retries = 0;
        self.state = if self.peer_fin {
            ServerState::LastAck
        } else {
            ServerState::FinWait1
        };
        Ok(header)
    }

    /// Hết hạn RTO cho `FIN` chưa được ACK: gửi lại tối đa [`MAX_RETRANSMITS`] lần.
    ///
    /// Lần gọi đầu sau [`ServerConn::close`] chỉ **hẹn giờ** (`None`); các lần sau, khi `now`
    /// qua `rto_at`, trả header `FIN|ACK` với `seq` của FIN (`snd_nxt - 1`) để caller encode +
    /// gửi. `FIN` đã ACK/huỷ/chưa gửi ⇒ `None`. Không đổi trạng thái; hết lượt thử thì thôi
    /// (tầng trên quyết định reap) — **không** có retransmit vô hạn.
    pub fn poll_timer(&mut self, now: u64) -> Option<TcpHeader> {
        if !self.fin_sent || self.fin_acked {
            return None;
        }
        if !matches!(
            self.state,
            ServerState::FinWait1 | ServerState::Closing | ServerState::LastAck
        ) {
            return None;
        }
        if !self.rto_armed {
            self.rto_armed = true;
            self.rto_at = now.wrapping_add(self.retransmit);
            return None;
        }
        if !past_deadline(now, self.rto_at) || self.rto_retries >= MAX_RETRANSMITS {
            return None;
        }
        self.rto_retries = self.rto_retries.saturating_add(1);
        self.rto_at = now.wrapping_add(self.retransmit);
        let seq = self.snd_nxt.wrapping_sub(1);
        Some(TcpHeader::new(
            self.local_port,
            self.remote_port,
            seq,
            self.rcv_nxt,
            FLAG_FIN | FLAG_ACK,
            self.advertised_window(),
        ))
    }
}

/// Listener TCP passive-open trên **một** cổng: `SynReceived` + hàng chờ `accept` cố định.
pub struct TcpServer {
    cfg: ServerConfig,
    syn: [Option<SynEntry>; MAX_SYN_BACKLOG],
    queue: [Option<ServerConn>; MAX_ACCEPT_QUEUE],
    iss_counter: u32,
    stats: ServerStats,
}

impl fmt::Debug for TcpServer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TcpServer")
            .field("config", &self.cfg)
            .field("syn_pending", &self.syn_pending())
            .field("pending", &self.pending())
            .field("stats", &self.stats)
            .finish()
    }
}

impl TcpServer {
    /// Dựng listener từ cấu hình; cấu hình sai ⇒ [`ServerError`] (không tự sửa số).
    pub fn new(cfg: ServerConfig) -> Result<Self, ServerError> {
        cfg.validate()?;
        Ok(Self {
            cfg,
            syn: [None; MAX_SYN_BACKLOG],
            queue: [const { None }; MAX_ACCEPT_QUEUE],
            iss_counter: 0,
            stats: ServerStats::default(),
        })
    }

    /// Cấu hình listener.
    pub fn config(&self) -> ServerConfig {
        self.cfg
    }

    /// Cổng đang lắng nghe.
    pub fn port(&self) -> u16 {
        self.cfg.port
    }

    /// Số entry `SynReceived` đang sống.
    pub fn syn_pending(&self) -> usize {
        self.syn.iter().filter(|slot| slot.is_some()).count()
    }

    /// Số kết nối `Established` đang chờ `accept`.
    pub fn pending(&self) -> usize {
        self.queue.iter().filter(|slot| slot.is_some()).count()
    }

    /// **`KT-852`** — kết nối `Established` đang chờ `accept` tại `index` (đọc). Hàng chờ vẫn
    /// thuộc listener; `index` ngoài [`MAX_ACCEPT_QUEUE`] ⇒ `None`. Không đổi thứ tự/FIFO.
    pub fn queued(&self, index: usize) -> Option<&ServerConn> {
        self.queue.get(index).and_then(|slot| slot.as_ref())
    }

    /// Như [`TcpServer::queued`] nhưng mutable: caller tầng trên có thể gửi phản hồi rồi
    /// `close()` trên chính conn đang chờ (ví dụ từ chối `KT-852`) mà không cần `accept`.
    pub fn queued_mut(&mut self, index: usize) -> Option<&mut ServerConn> {
        self.queue.get_mut(index).and_then(|slot| slot.as_mut())
    }

    /// **`KT-852`** — bỏ kết nối đang chờ `accept` tại `index` (dồn FIFO, giữ thứ tự các conn
    /// sau). Trả `None` nếu ô trống. Không tăng `stats.accepted` (đây không phải `accept`).
    pub fn take_queued(&mut self, index: usize) -> Option<ServerConn> {
        if index >= MAX_ACCEPT_QUEUE {
            return None;
        }
        let conn = self.queue[index].take()?;
        self.remove_queued(index);
        Some(conn)
    }

    /// Bộ đếm evidence.
    pub fn stats(&self) -> ServerStats {
        self.stats
    }

    /// Dọn các entry `SynReceived` quá hạn `syn_timeout`; trả số entry đã xoá.
    ///
    /// Chỉ là phép dọn (tương thích `KT-844a`); **không** phát retransmit — dùng
    /// [`TcpServer::poll_timers`] để vừa dọn vừa nhận các gói cần gửi lại theo RTO.
    pub fn tick(&mut self, now: u64) -> usize {
        self.expire(now)
    }

    /// Một lượt timer của listener: dọn `SynReceived` hết hạn, rồi gom các gói phải gửi lại
    /// (`SYN+ACK` quá RTO chưa có `ACK` thứ ba; `FIN` quá RTO trên conn còn trong hàng chờ).
    ///
    /// Trả số entry `SynReceived` đã hết hạn. Caller encode từng [`ServerEmit::header`] (payload
    /// rỗng) tới [`ServerEmit::peer_ip`] bằng MAC tra từ ARP/Ethernet. Mỗi gói gửi lại tối đa
    /// [`MAX_RETRANSMITS`] lần; **không** đổi kích thước session/listener/backlog/hàng chờ.
    pub fn poll_timers(&mut self, now: u64, out: &mut ServerEmits) -> usize {
        let expired = self.expire(now);
        let rto = self.cfg.retransmit;
        for index in 0..MAX_SYN_BACKLOG {
            let Some(mut entry) = self.syn[index] else {
                continue;
            };
            if !past_deadline(now, entry.last_sent.wrapping_add(rto))
                || entry.retransmits >= MAX_RETRANSMITS
            {
                continue;
            }
            entry.retransmits = entry.retransmits.saturating_add(1);
            entry.last_sent = now;
            let header = self.synack_header(&entry);
            self.syn[index] = Some(entry);
            self.stats.syn_rto_retransmits = self.stats.syn_rto_retransmits.saturating_add(1);
            out.push(ServerEmit {
                peer_ip: entry.remote_ip,
                header,
            });
        }
        for index in 0..MAX_ACCEPT_QUEUE {
            let (peer_ip, header) = {
                let Some(conn) = self.queue[index].as_mut() else {
                    continue;
                };
                let peer_ip = conn.remote_ip();
                let Some(header) = conn.poll_timer(now) else {
                    continue;
                };
                (peer_ip, header)
            };
            self.stats.fin_retransmits = self.stats.fin_retransmits.saturating_add(1);
            out.push(ServerEmit { peer_ip, header });
        }
        expired
    }

    fn expire(&mut self, now: u64) -> usize {
        let timeout = self.cfg.syn_timeout;
        let mut removed = 0usize;
        for slot in self.syn.iter_mut() {
            if let Some(entry) = *slot {
                if past_deadline(now, entry.created.wrapping_add(timeout)) {
                    *slot = None;
                    removed += 1;
                }
            }
        }
        if removed > 0 {
            self.stats.syn_timeouts = self.stats.syn_timeouts.saturating_add(removed as u32);
        }
        removed
    }

    /// `ISS` kế tiếp: trộn `seed` + bộ đếm + `now` + 4-tuple (không hằng số, không RNG).
    fn next_iss(&mut self, now: u64, remote_ip: Ipv4Addr, remote_port: u16) -> u32 {
        self.iss_counter = self.iss_counter.wrapping_add(1);
        let mut x = self.cfg.seed
            ^ self.iss_counter.wrapping_mul(0x9e37_79b9)
            ^ (now as u32).wrapping_mul(0x85eb_ca6b)
            ^ remote_ip.to_u32_be().rotate_left(13)
            ^ u32::from(remote_port);
        x ^= x >> 16;
        x = x.wrapping_mul(0x7feb_352d);
        x ^= x >> 15;
        x = x.wrapping_mul(0x846c_a68b);
        x ^= x >> 16;
        x
    }

    fn find_syn(&self, remote_ip: Ipv4Addr, remote_port: u16) -> Option<usize> {
        self.syn.iter().position(|slot| {
            matches!(
                slot,
                Some(entry) if entry.remote_ip == remote_ip && entry.remote_port == remote_port
            )
        })
    }

    fn find_queued(&self, remote_ip: Ipv4Addr, remote_port: u16) -> Option<usize> {
        self.queue.iter().position(|slot| {
            matches!(
                slot,
                Some(conn) if conn.remote_ip == remote_ip && conn.remote_port == remote_port
            )
        })
    }

    /// Xoá và dồn hàng chờ (giữ thứ tự FIFO).
    fn remove_queued(&mut self, index: usize) {
        if index >= MAX_ACCEPT_QUEUE {
            return;
        }
        self.queue[index] = None;
        let mut i = index;
        while i + 1 < MAX_ACCEPT_QUEUE {
            self.queue[i] = self.queue[i + 1].take();
            i += 1;
        }
    }

    fn synack_header(&self, entry: &SynEntry) -> TcpHeader {
        TcpHeader::new(
            self.cfg.port,
            entry.remote_port,
            entry.iss,
            entry.irs.wrapping_add(1),
            FLAG_SYN | FLAG_ACK,
            self.cfg.rcv_window,
        )
    }

    /// Ghi nhận dữ liệu/FIN của kết nối còn trong hàng chờ (bộ đếm của listener).
    fn count_queued(&mut self, delivered: usize, fin_seen: bool) {
        if delivered > 0 {
            self.stats.data_segments = self.stats.data_segments.saturating_add(1);
            self.stats.bytes_received = self.stats.bytes_received.saturating_add(delivered as u32);
        }
        if fin_seen {
            self.stats.fins_received = self.stats.fins_received.saturating_add(1);
        }
    }

    /// Xử lý **một** segment TCP tới cổng listener (hàm demux của `KT-844b` gọi sau khi thử các
    /// kết nối đã `accept`).
    ///
    /// `Err(TcpError::WrongPort)` nếu `dst_port` không phải cổng listener (không đổi trạng thái).
    /// Segment thuộc listener/`SynReceived`/hàng chờ được xử lý và trả [`ServerResult`] với các
    /// `TcpHeader` cần gửi tới **peer của segment này**; gói lạc nhận `RST|ACK` (trong `actions`).
    /// `now` là đồng hồ của caller (cùng đơn vị `syn_timeout`); hàm tự dọn entry hết hạn trước.
    pub fn on_segment(
        &mut self,
        now: u64,
        src_ip: Ipv4Addr,
        seg: &TcpSegment<'_>,
    ) -> Result<ServerResult, TcpError> {
        let header = seg.header;
        if header.dst_port != self.cfg.port {
            return Err(TcpError::WrongPort);
        }
        let _ = self.expire(now);
        let mut result = ServerResult::new();

        // RST: xoá entry khớp 4-tuple (im lặng); RST vô chủ bị bỏ qua.
        if header.has(FLAG_RST) {
            if let Some(index) = self.find_syn(src_ip, header.src_port) {
                self.syn[index] = None;
                self.stats.rst_received = self.stats.rst_received.saturating_add(1);
            } else if let Some(index) = self.find_queued(src_ip, header.src_port) {
                self.remove_queued(index);
                self.stats.rst_received = self.stats.rst_received.saturating_add(1);
            }
            return Ok(result);
        }

        if header.has(FLAG_SYN) {
            // Chỉ chấp nhận SYN thuần (không ACK, không payload) trên cổng listen.
            if header.has(FLAG_ACK) || !seg.payload().is_empty() {
                return Err(TcpError::BadFlags);
            }
            if let Some(index) = self.find_syn(src_ip, header.src_port) {
                let Some(mut entry) = self.syn[index] else {
                    return Err(TcpError::BadState);
                };
                if header.seq != entry.irs {
                    // SYN cùng 4-tuple nhưng ISN khác (client restart/abort): RFC 793 reset
                    // entry cũ bằng RST để tuple không kẹt tới `syn_timeout`.
                    self.syn[index] = None;
                    self.stats.syn_resets = self.stats.syn_resets.saturating_add(1);
                    self.stats.rst_sent = self.stats.rst_sent.saturating_add(1);
                    result.actions.push(refusal_rst(self.cfg.port, seg));
                    return Ok(result);
                }
                // SYN trùng (client chưa thấy SYN+ACK): gửi lại y hệt, idempotent.
                let synack = self.synack_header(&entry);
                entry.last_sent = now;
                self.syn[index] = Some(entry);
                self.stats.syn_retransmits = self.stats.syn_retransmits.saturating_add(1);
                result.actions.push(synack);
                return Ok(result);
            }
            if let Some(index) = self.find_queued(src_ip, header.src_port) {
                // Tuple đã Established (kết nối cũ chưa accept): SYN mới ⇒ RFC 793 reset conn
                // cũ, trả RST và giải phóng ô hàng chờ (client restart/abort không kẹt tuple).
                self.remove_queued(index);
                self.stats.syn_resets = self.stats.syn_resets.saturating_add(1);
                self.stats.rst_sent = self.stats.rst_sent.saturating_add(1);
                result.actions.push(refusal_rst(self.cfg.port, seg));
                return Ok(result);
            }
            if self.syn_pending() >= self.cfg.backlog {
                self.stats.syn_refused = self.stats.syn_refused.saturating_add(1);
                self.stats.rst_sent = self.stats.rst_sent.saturating_add(1);
                result.actions.push(refusal_rst(self.cfg.port, seg));
                return Ok(result);
            }
            let Some(slot) = self.syn.iter().position(|slot| slot.is_none()) else {
                // Không xảy ra khi backlog <= MAX_SYN_BACKLOG; vẫn fail-closed bằng RST.
                self.stats.syn_refused = self.stats.syn_refused.saturating_add(1);
                self.stats.rst_sent = self.stats.rst_sent.saturating_add(1);
                result.actions.push(refusal_rst(self.cfg.port, seg));
                return Ok(result);
            };
            let iss = self.next_iss(now, src_ip, header.src_port);
            let entry = SynEntry {
                remote_ip: src_ip,
                remote_port: header.src_port,
                irs: header.seq,
                iss,
                created: now,
                last_sent: now,
                retransmits: 0,
            };
            self.syn[slot] = Some(entry);
            self.stats.syns = self.stats.syns.saturating_add(1);
            result.actions.push(self.synack_header(&entry));
            return Ok(result);
        }

        // ACK thứ ba cho một entry SynReceived.
        if let Some(index) = self.find_syn(src_ip, header.src_port) {
            let Some(entry) = self.syn[index] else {
                return Err(TcpError::BadState);
            };
            if !header.has(FLAG_ACK) {
                return Err(TcpError::BadState);
            }
            if header.ack != entry.iss.wrapping_add(1) {
                return Err(TcpError::BadAck);
            }
            if self.pending() >= MAX_ACCEPT_QUEUE {
                self.syn[index] = None;
                self.stats.refused_accept = self.stats.refused_accept.saturating_add(1);
                self.stats.rst_sent = self.stats.rst_sent.saturating_add(1);
                result.actions.push(refusal_rst(self.cfg.port, seg));
                return Ok(result);
            }
            let Some(slot) = self.queue.iter().position(|slot| slot.is_none()) else {
                self.syn[index] = None;
                self.stats.refused_accept = self.stats.refused_accept.saturating_add(1);
                self.stats.rst_sent = self.stats.rst_sent.saturating_add(1);
                result.actions.push(refusal_rst(self.cfg.port, seg));
                return Ok(result);
            };
            self.syn[index] = None;
            self.queue[slot] = Some(ServerConn::from_syn(&self.cfg, &entry));
            self.stats.established = self.stats.established.saturating_add(1);
            result.queued = true;
            let (inner, fin_seen) = {
                let Some(conn) = self.queue[slot].as_mut() else {
                    return Err(TcpError::BadState);
                };
                let was_fin = conn.peer_fin();
                let inner = conn.on_segment(src_ip, seg)?;
                (inner, !was_fin && conn.peer_fin())
            };
            self.count_queued(inner.delivered, fin_seen);
            result.actions = inner.actions;
            result.delivered = inner.delivered;
            return Ok(result);
        }

        // Segment cho kết nối đã Established còn trong hàng chờ accept.
        if let Some(index) = self.find_queued(src_ip, header.src_port) {
            let (inner, fin_seen) = {
                let Some(conn) = self.queue[index].as_mut() else {
                    return Err(TcpError::BadState);
                };
                let was_fin = conn.peer_fin();
                let inner = conn.on_segment(src_ip, seg)?;
                (inner, !was_fin && conn.peer_fin())
            };
            self.count_queued(inner.delivered, fin_seen);
            result.actions = inner.actions;
            result.delivered = inner.delivered;
            return Ok(result);
        }

        // Gói lạc (không khớp 4-tuple nào) tới cổng listen ⇒ RST|ACK (RFC 793).
        self.stats.rst_sent = self.stats.rst_sent.saturating_add(1);
        result.actions.push(refusal_rst(self.cfg.port, seg));
        Ok(result)
    }

    /// Lấy kết nối `Established` **đầu tiên** khỏi hàng chờ `accept` (FIFO, **non-blocking**).
    ///
    /// `None` nếu hàng chờ rỗng. Kết nối trả về đã có thể có sẵn payload (từ `ACK` thứ ba hoặc
    /// segment tới trước lúc `accept`) trong đệm nhận — xem [`ServerConn::recv`].
    /// **`KT-853`** — conn đã bị đánh dấu từ chối (`ServerConn::mark_rejected`) bị loại khỏi hàng
    /// và **không bao giờ** được trả; conn hợp lệ kế tiếp (FIFO) được xét tiếp.
    pub fn accept(&mut self) -> Option<ServerConn> {
        loop {
            let head = self.queue[0].take()?;
            let mut i = 0;
            while i + 1 < MAX_ACCEPT_QUEUE {
                self.queue[i] = self.queue[i + 1].take();
                i += 1;
            }
            if head.rejected() {
                continue;
            }
            self.stats.accepted = self.stats.accepted.saturating_add(1);
            return Some(head);
        }
    }
}

const _: () = {
    // Hàng chờ phải có ít nhất một ô và backlog không vượt quá mảng tĩnh.
    assert!(MAX_ACCEPT_QUEUE >= 1);
    assert!(MAX_SYN_BACKLOG >= 1);
    assert!(RCV_BUF_CAP <= u16::MAX as usize);
};
