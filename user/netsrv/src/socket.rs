// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-421b`** (`D2-275` Q3a) — **server `spec/protocols/socket.vidl`** (`vifast_idl::socket`)
//! chạy trong `netsrv` U-mode, phía trên ngăn xếp [`crate::stack`].
//!
//! # Giao thức — 0 mở `.vidl` mới
//!
//! Sáu method `open/connect/send/recv/poll/close` đã có stub typed trong `vifast_idl::socket`
//! (sinh từ `spec/`, `KT-345a`). Tệp này **không** định nghĩa lại số method/tham số: mọi lời gọi
//! đi qua [`socket::decode`], reply đi qua đúng bộ mã hoá của stub; sai `label`/`arity` ⇒
//! `InvalidArgument` (5) — không panic, không đọc `mr` ngoài phạm vi.
//!
//! # Quy ước `u32` trả về (ghi ở đây vì `socket.vidl` chỉ nói "returns u32")
//!
//! Cùng khuôn `fs.vidl`/`ns.vidl` của `KT-420`: **một từ** =
//! `status | (value << 8)`, với `status` là **mã lỗi ABI có tên** của `spec/abi.toml`
//! ([`status`]) — `0` = OK. Nhờ vậy:
//!
//! | Method | `value` |
//! |---|---|
//! | `open` | `handle` (> 0) do server cấp; `0` = không cấp |
//! | `connect`/`send`/`close` | `0` |
//! | `recv` | số byte đã ghi vào `buf`; `0` = peer đã đóng (FIN) |
//! | `poll` | bitmask [`POLL_READABLE`]/[`POLL_WRITABLE`]/[`POLL_CLOSED`] |
//!
//! Không bịa số trạng thái mới: mọi `status != 0` là **mã có tên** trong bảng `[error]`, và test
//! host đối chiếu từng mã với `vifast_abi::ERRORS` (đổi spec mà quên crate này ⇒ ĐỎ).
//!
//! # Phiên: `(badge, handle)` + bảng biên
//!
//! * Bảng [`MAX_SESSIONS`] ô, **không cấp phát**; đầy ⇒ `Busy` (14) — fail-closed, không đè ô.
//! * `handle` do server cấp, **đơn điệu tăng**, không bao giờ `0`.
//! * `handle` không tồn tại **hoặc** thuộc badge khác ⇒ **thống nhất** `InvalidCapability` (1)
//!   — không lộ oracle "handle có tồn tại hay không" (`D2-242` nhóm 6A, cùng khuôn `KT-345b`).
//! * `proto = 0` (ICMP/echo): `connect(ip)` chỉ resolve MAC; `send` phát **một** echo request
//!   mang payload của client; `recv` chờ **đúng** reply đó rồi chép payload trả lại.
//! * `proto = 1` (TCP): `connect` bắt tay thật qua [`crate::stack::Stack::tcp_connect`];
//!   `send`/`recv`/`close` giữ đúng máy trạng thái của `vifast-net`.
//!
//! # `buf` của `send`/`recv`
//!
//! `socket.vidl` khai `cap buf frame`; tầng IPC đã map Frame của **client**. Ở đây server nhận
//! **lát byte đã map** (`Option<&mut [u8]>`) — đúng ranh giới `D2-275` Q4: crate không nhận
//! VA/PA thô, không `unsafe`; `KT-421c` chỉ cần truyền lát đã map vào cùng hàm [`SocketServer::handle`].

#![forbid(unsafe_code)]

use vifast_idl::socket::{self, Request};
use vifast_net::addr::Ipv4Addr;
use vifast_net::client::{LinkError, RetryBudget};
use vifast_net::tcp_client::{self, TcpConn, RCV_WINDOW};

use crate::stack::{IfConfig, PingReport, Pump, Stack, StackError, TcpParams, ICMP_MAX_PAYLOAD};

/// Số phiên tối đa (biên cứng, không cấp phát): đầy ⇒ `Busy` (14), **không** ghi đè.
pub const MAX_SESSIONS: usize = 4;

/// `proto` của phiên ICMP/echo (`socket.vidl` ghi "0 = ICMP/echo, mức hiện có").
pub const PROTO_ICMP: u32 = 0;

/// `proto` của phiên TCP.
pub const PROTO_TCP: u32 = 1;

/// Bit `poll`: phiên có dữ liệu đọc được (hoặc ICMP đang có reply chờ).
pub const POLL_READABLE: u32 = 1 << 0;

/// Bit `poll`: phiên ghi được (TCP đã `Established`).
pub const POLL_WRITABLE: u32 = 1 << 1;

/// Bit `poll`: phiên đã đóng (peer FIN/RST hoặc `close` đã gọi).
pub const POLL_CLOSED: u32 = 1 << 2;

/// Trần thời gian mặc định cho một bước `connect`/`send`/`recv`/`close` (ns).
pub const DEFAULT_IO_TIMEOUT_NS: u64 = 3_000_000_000;

/// Trần ARP mặc định (ns) khi `connect` cần resolve MAC đích.
pub const DEFAULT_ARP_TIMEOUT_NS: u64 = 1_000_000_000;

/// Cổng nguồn TCP gốc của phiên — chưa có RNG nên chọn số **tất định** theo `handle`.
pub const TCP_CLIENT_PORT_BASE: u16 = 0x4b60;

/// Mã trạng thái — **mã có tên** của `spec/abi.toml` `[error]` (test host đối chiếu từng số).
pub mod status {
    /// Thành công (`0` không nằm trong bảng `[error]`).
    pub const OK: u32 = 0;
    /// `InvalidCapability` (1): `handle` lạ/khác badge, hoặc method cần `cap buf` mà thiếu.
    pub const INVALID_CAPABILITY: u32 = 1;
    /// `InvalidArgument` (5): `proto`/cổng/IP sai, `len` vượt sức chứa `buf`, `label`/`arity` sai.
    pub const INVALID_ARGUMENT: u32 = 5;
    /// `Busy` (14): bảng phiên đầy.
    pub const BUSY: u32 = 14;
    /// `Timeout` (16): một bước mạng hết hạn (DHCP/ARP/ICMP/TCP).
    pub const TIMEOUT: u32 = 16;
    /// `IllegalOperation` (17): chưa `bring_up` hoặc peer đã huỷ kết nối (`LinkError::Io`).
    pub const ILLEGAL_OPERATION: u32 = 17;
    /// `NotSupported` (18): thiết bị không có MAC hợp lệ / lease không có DNS server.
    pub const NOT_SUPPORTED: u32 = 18;
}

/// Đóng gói `u32` trả về: `status` (mã ABI) ở byte thấp, `value` 24 bit ở phần cao.
pub const fn pack_reply(status: u32, value: u32) -> u32 {
    (status & 0xff) | (value << 8)
}

/// Mã trạng thái của một từ reply.
pub const fn reply_status(word: u32) -> u32 {
    word & 0xff
}

/// Giá trị của một từ reply.
pub const fn reply_value(word: u32) -> u32 {
    word >> 8
}

/// Ánh xạ [`StackError`] → mã trạng thái ABI (**một chỗ duy nhất**, không bịa số).
pub const fn stack_status(error: StackError) -> u32 {
    match error {
        StackError::Link(LinkError::Timeout) => status::TIMEOUT,
        StackError::Link(LinkError::BadFrame) => status::INVALID_ARGUMENT,
        StackError::Link(LinkError::Io) => status::ILLEGAL_OPERATION,
        StackError::BadName => status::INVALID_ARGUMENT,
        StackError::NoMac | StackError::NoResolver => status::NOT_SUPPORTED,
        StackError::NotConfigured => status::ILLEGAL_OPERATION,
    }
}

/// Trạng thái một ô phiên.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionState {
    /// `open` đã cấp `handle`, chưa `connect`.
    Opened,
    /// Đã `connect` (ICMP resolve MAC xong / TCP bắt tay xong).
    Connected,
    /// Peer đã đóng (FIN/RST) hoặc lỗi đường dây — `recv` trả `0`, `poll` bật [`POLL_CLOSED`].
    Closed,
}

/// Một phiên `socket.vidl` — **mọi trường đọc được** (evidence/test), không có trạng thái ẩn.
#[derive(Clone, Copy, Debug)]
pub struct Session {
    /// Badge/danh tính caller (tầng IPC cấp; host test truyền số).
    pub client: u64,
    /// `handle` server cấp (> 0).
    pub handle: u32,
    /// `0` = ICMP/echo, `1` = TCP.
    pub proto: u32,
    /// `flags` của `open` (hiện chưa dùng — giữ đúng wire, không đoán nghĩa).
    pub flags: u32,
    /// Trạng thái phiên.
    pub state: SessionState,
    /// IP đích đã `connect`.
    pub peer_ip: Ipv4Addr,
    /// MAC đích đã resolve.
    pub peer_mac: vifast_net::addr::MacAddr,
    /// Cổng đích (TCP; ICMP giữ `0`).
    pub peer_port: u16,
    /// ICMP: `seq` của echo đang chờ reply.
    pub icmp_seq: u16,
    /// ICMP: số byte payload của echo đang chờ (`0` = không chờ).
    pub icmp_len: u8,
    /// ICMP: payload của echo đang chờ (reply phải chép **nguyên** — RFC 792).
    pub icmp_payload: [u8; ICMP_MAX_PAYLOAD],
    /// TCP: kết nối đang mở (máy trạng thái của `vifast-net`).
    pub tcp: Option<TcpConn>,
    /// TCP: `true` ⇔ peer đã đóng/lỗi đã thấy — `recv` trả `0`, `poll` bật [`POLL_CLOSED`].
    pub tcp_closed: bool,
}

impl Session {
    /// Phiên mới từ `open` (chưa `connect`).
    fn opened(client: u64, handle: u32, proto: u32, flags: u32) -> Self {
        Self {
            client,
            handle,
            proto,
            flags,
            state: SessionState::Opened,
            peer_ip: Ipv4Addr::UNSPECIFIED,
            peer_mac: vifast_net::addr::MacAddr::ZERO,
            peer_port: 0,
            icmp_seq: vifast_net::icmp_client::ICMP_ECHO_SEQ,
            icmp_len: 0,
            icmp_payload: [0; ICMP_MAX_PAYLOAD],
            tcp: None,
            tcp_closed: false,
        }
    }
}

/// Bộ đếm evidence của server — mọi số tăng theo lời gọi thật.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SocketStats {
    /// Số phiên đã cấp `handle`.
    pub opened: u32,
    /// Số lần `connect` thành công.
    pub connected: u32,
    /// Số lần `send` thành công.
    pub sends: u32,
    /// Số lần `recv` thành công (kể cả `0` byte = FIN).
    pub recvs: u32,
    /// Số lần `close` (kể cả peer đã đóng trước).
    pub closed: u32,
    /// Số lời gọi bị từ chối (mã lỗi ABI).
    pub refused: u32,
    /// Số lời gọi `poll`.
    pub polls: u32,
}

/// Server `socket.vidl` trên ngăn xếp [`Stack`].
///
/// Sở hữu ngăn xếp (server mạng U-mode là **một** tiến trình): mọi method `socket.vidl` đi qua
/// [`SocketServer::handle`], không có cửa sau nào khác chạm [`Stack`] trong ảnh sản phẩm.
pub struct SocketServer<P: Pump> {
    stack: Stack<P>,
    sessions: [Option<Session>; MAX_SESSIONS],
    next_handle: u32,
    io_timeout: u64,
    arp_timeout: u64,
    stats: SocketStats,
}

impl<P: Pump> SocketServer<P> {
    /// Server với hai trần thời gian mặc định của ảnh sản phẩm.
    pub fn new(pump: P) -> Self {
        Self::with_timeouts(pump, DEFAULT_IO_TIMEOUT_NS, DEFAULT_ARP_TIMEOUT_NS)
    }

    /// Server với hai trần thời gian tuỳ chọn (host test dùng đơn vị thời gian giả).
    pub fn with_timeouts(pump: P, io_timeout: u64, arp_timeout: u64) -> Self {
        Self {
            stack: Stack::new(pump),
            sessions: [None; MAX_SESSIONS],
            next_handle: 1,
            io_timeout,
            arp_timeout,
            stats: SocketStats::default(),
        }
    }

    /// Ngăn xếp bên dưới (đọc).
    pub fn stack(&self) -> &Stack<P> {
        &self.stack
    }

    /// Ngăn xếp bên dưới (ghi — `bring_up`/`ping` của tầng điều khiển).
    pub fn stack_mut(&mut self) -> &mut Stack<P> {
        &mut self.stack
    }

    /// `ifconfig` của server.
    pub fn ifconfig(&self) -> Result<IfConfig, StackError> {
        self.stack.ifconfig()
    }

    /// `ping` của server (dùng chung trần ARP).
    pub fn ping(
        &mut self,
        ip: Ipv4Addr,
        count: u32,
        budget: RetryBudget,
    ) -> Result<PingReport, StackError> {
        self.stack.ping(ip, count, budget, self.arp_timeout)
    }

    /// `ifconfig`: chạy DHCP (uỷ quyền ngăn xếp), giữ nguyên `xid`/`budget` của caller.
    pub fn bring_up(&mut self, xid: u32, budget: RetryBudget) -> Result<IfConfig, StackError> {
        self.stack.bring_up(xid, budget)
    }

    /// Bộ đếm evidence.
    pub fn stats(&self) -> SocketStats {
        self.stats
    }

    /// Phiên theo chỉ số ô (0..[`MAX_SESSIONS`]).
    pub fn session(&self, index: usize) -> Option<&Session> {
        self.sessions.get(index).and_then(|slot| slot.as_ref())
    }

    /// Số phiên đang sống.
    pub fn live_sessions(&self) -> usize {
        self.sessions.iter().filter(|slot| slot.is_some()).count()
    }

    /// **Cửa duy nhất** của `socket.vidl`: `label`/`length`/`MR0..MR3` + cap `buf` (nếu có).
    ///
    /// Trả `u32` theo quy ước [`pack_reply`]. Mọi đầu vào sai đều trả **mã ABI có tên** và
    /// **không** thay đổi bảng phiên (trừ đúng nhánh đã xử lý thành công).
    pub fn handle(
        &mut self,
        client: u64,
        label: u32,
        length: u8,
        mr: &[u64; 4],
        buf: Option<&mut [u8]>,
    ) -> u32 {
        let Some(request) = socket::decode(label, length, mr) else {
            return self.refuse(status::INVALID_ARGUMENT);
        };
        match request {
            Request::Open { proto, flags } => self.open(client, proto, flags),
            Request::Connect { handle, ip, port } => self.connect(client, handle, ip, port),
            Request::Send { handle, len } => match buf {
                Some(buf) => self.send(client, handle, len, buf),
                None => self.refuse(status::INVALID_CAPABILITY),
            },
            Request::Recv { handle, len } => match buf {
                Some(buf) => self.recv(client, handle, len, buf),
                None => self.refuse(status::INVALID_CAPABILITY),
            },
            Request::Poll { handle } => self.poll(client, handle),
            Request::Close { handle } => self.close(client, handle),
        }
    }

    /// Từ chối một lời gọi: đếm + trả một từ reply **chỉ có** `status`.
    fn refuse(&mut self, code: u32) -> u32 {
        self.stats.refused = self.stats.refused.saturating_add(1);
        pack_reply(code, 0)
    }

    /// `handle` kế tiếp (bỏ `0` khi bộ đếm quay vòng — `0` là "không cấp" theo IDL).
    fn alloc_handle(&mut self) -> u32 {
        let handle = self.next_handle;
        self.next_handle = self.next_handle.wrapping_add(1);
        if self.next_handle == 0 {
            self.next_handle = 1;
        }
        handle
    }

    /// Ô của phiên `(client, handle)`; `None` nếu không tồn tại **hoặc** của tenant khác.
    fn find(&self, client: u64, handle: u32) -> Option<usize> {
        if handle == 0 {
            return None;
        }
        for (index, slot) in self.sessions.iter().enumerate() {
            if let Some(session) = slot {
                if session.client == client && session.handle == handle {
                    return Some(index);
                }
            }
        }
        None
    }

    /// `open`: cấp `handle` mới cho badge `client`.
    fn open(&mut self, client: u64, proto: u32, flags: u32) -> u32 {
        if proto != PROTO_ICMP && proto != PROTO_TCP {
            return self.refuse(status::INVALID_ARGUMENT);
        }
        let Some(index) = self.sessions.iter().position(|slot| slot.is_none()) else {
            return self.refuse(status::BUSY);
        };
        let handle = self.alloc_handle();
        self.sessions[index] = Some(Session::opened(client, handle, proto, flags));
        self.stats.opened = self.stats.opened.saturating_add(1);
        pack_reply(status::OK, handle)
    }

    /// `connect`: ICMP resolve MAC / TCP bắt tay thật.
    fn connect(&mut self, client: u64, handle: u32, ip: u32, port: u32) -> u32 {
        let Some(index) = self.find(client, handle) else {
            return self.refuse(status::INVALID_CAPABILITY);
        };
        let Some(session) = self.sessions[index] else {
            return self.refuse(status::INVALID_CAPABILITY);
        };
        if session.state != SessionState::Opened {
            return self.refuse(status::INVALID_ARGUMENT);
        }
        if ip == 0 || ip == u32::MAX {
            return self.refuse(status::INVALID_ARGUMENT);
        }
        let dst_ip = Ipv4Addr::from_u32_be(ip);
        match session.proto {
            PROTO_ICMP => {
                // ICMP không có cổng — bỏ qua `port`, chỉ resolve MAC của đích.
                match self.stack.resolve(dst_ip, self.arp_timeout) {
                    Ok(mac) => {
                        if let Some(slot) = self.sessions[index].as_mut() {
                            slot.peer_ip = dst_ip;
                            slot.peer_mac = mac;
                            slot.state = SessionState::Connected;
                        }
                        self.stats.connected = self.stats.connected.saturating_add(1);
                        pack_reply(status::OK, 0)
                    }
                    Err(error) => self.refuse(stack_status(error)),
                }
            }
            PROTO_TCP => {
                if port == 0 || port > u16::MAX as u32 {
                    return self.refuse(status::INVALID_ARGUMENT);
                }
                let params = TcpParams {
                    dst_ip,
                    dst_port: port as u16,
                    client_port: self.client_port_for(handle),
                    iss: self.initial_seq_for(handle),
                    rcv_window: RCV_WINDOW,
                    max_payload: tcp_client::MAX_PAYLOAD,
                    retransmit: self.retransmit(),
                    timeout: self.io_timeout,
                    arp_timeout: self.arp_timeout,
                };
                match self.stack.tcp_connect(params) {
                    Ok(conn) => {
                        if let Some(slot) = self.sessions[index].as_mut() {
                            slot.peer_ip = dst_ip;
                            slot.peer_mac = conn.config().dst_mac;
                            slot.peer_port = port as u16;
                            slot.tcp = Some(conn);
                            slot.state = SessionState::Connected;
                        }
                        self.stats.connected = self.stats.connected.saturating_add(1);
                        pack_reply(status::OK, 0)
                    }
                    Err(error) => self.refuse(stack_status(error)),
                }
            }
            _ => self.refuse(status::INVALID_ARGUMENT),
        }
    }

    /// Cổng nguồn TCP **tất định** của phiên (chưa có RNG — cùng lý do của `vifast-net`).
    ///
    /// `pub` để `KT-421c`/test dựng frame đối chiếu **cùng** nguồn số, không chép hằng.
    pub fn client_port_for(&self, handle: u32) -> u16 {
        let offset = (handle & 0xff) as u16;
        TCP_CLIENT_PORT_BASE.wrapping_add(offset)
    }

    /// `ISS` **tất định** của phiên (chưa có RNG).
    ///
    /// `pub` cùng lý do [`SocketServer::client_port_for`].
    pub fn initial_seq_for(&self, handle: u32) -> u32 {
        0x4b54_0000 ^ handle.wrapping_mul(0x9e37_79b9)
    }

    /// Khoảng retransmit = một phần tư trần I/O (đúng tinh thần `vifast-net`: 3 lần trong trần).
    fn retransmit(&self) -> u64 {
        if self.io_timeout == 0 {
            1
        } else {
            self.io_timeout / 4
        }
    }

    /// `send`: ICMP echo request / TCP segment.
    fn send(&mut self, client: u64, handle: u32, len: u32, buf: &[u8]) -> u32 {
        let Some(index) = self.find(client, handle) else {
            return self.refuse(status::INVALID_CAPABILITY);
        };
        let Some(session) = self.sessions[index] else {
            return self.refuse(status::INVALID_CAPABILITY);
        };
        if session.state != SessionState::Connected {
            return self.refuse(status::ILLEGAL_OPERATION);
        }
        let len = len as usize;
        if len > buf.len() {
            return self.refuse(status::INVALID_ARGUMENT);
        }
        // Trần payload: ICMP có trần cố định; TCP có MSS của chính kết nối.
        let cap = match session.proto {
            PROTO_ICMP => ICMP_MAX_PAYLOAD,
            PROTO_TCP => match session.tcp {
                Some(conn) => conn.config().max_payload,
                None => return self.refuse(status::ILLEGAL_OPERATION),
            },
            _ => return self.refuse(status::INVALID_ARGUMENT),
        };
        if len > cap {
            return self.refuse(status::INVALID_ARGUMENT);
        }
        match session.proto {
            PROTO_ICMP => {
                let payload = &buf[..len];
                match self.stack.icmp_send(
                    session.peer_ip,
                    session.icmp_seq,
                    payload,
                    self.arp_timeout,
                ) {
                    Ok(_) => {
                        if let Some(slot) = self.sessions[index].as_mut() {
                            slot.icmp_len = len as u8;
                            let n = len.min(ICMP_MAX_PAYLOAD);
                            slot.icmp_payload[..n].copy_from_slice(&payload[..n]);
                        }
                        self.stats.sends = self.stats.sends.saturating_add(1);
                        pack_reply(status::OK, 0)
                    }
                    Err(error) => self.refuse(stack_status(error)),
                }
            }
            PROTO_TCP => {
                let Some(mut conn) = session.tcp else {
                    return self.refuse(status::ILLEGAL_OPERATION);
                };
                match self.stack.tcp_send(&mut conn, &buf[..len], self.io_timeout) {
                    Ok(_) => {
                        if let Some(slot) = self.sessions[index].as_mut() {
                            slot.tcp = Some(conn);
                        }
                        self.stats.sends = self.stats.sends.saturating_add(1);
                        pack_reply(status::OK, 0)
                    }
                    Err(error) => {
                        if let Some(slot) = self.sessions[index].as_mut() {
                            slot.tcp = Some(conn);
                            slot.state = SessionState::Closed;
                            slot.tcp_closed = true;
                        }
                        self.refuse(stack_status(error))
                    }
                }
            }
            _ => self.refuse(status::INVALID_ARGUMENT),
        }
    }

    /// `recv`: ICMP chờ reply của echo vừa gửi / TCP nhận tối đa `len` byte vào `buf`.
    fn recv(&mut self, client: u64, handle: u32, len: u32, buf: &mut [u8]) -> u32 {
        let Some(index) = self.find(client, handle) else {
            return self.refuse(status::INVALID_CAPABILITY);
        };
        let Some(session) = self.sessions[index] else {
            return self.refuse(status::INVALID_CAPABILITY);
        };
        let len = len as usize;
        if len > buf.len() {
            return self.refuse(status::INVALID_ARGUMENT);
        }
        match session.proto {
            PROTO_ICMP => {
                if session.icmp_len == 0 {
                    // Không có echo nào đang chờ ⇒ không có dữ liệu (không phải lỗi).
                    self.stats.recvs = self.stats.recvs.saturating_add(1);
                    return pack_reply(status::OK, 0);
                }
                let mut payload = [0u8; ICMP_MAX_PAYLOAD];
                let n = session.icmp_len as usize;
                payload[..n].copy_from_slice(&session.icmp_payload[..n]);
                let pair = crate::stack::SockAddrPair {
                    ip: session.peer_ip,
                    mac: session.peer_mac,
                };
                match self.stack.icmp_recv(
                    pair,
                    session.icmp_seq,
                    &payload[..n],
                    &mut buf[..len],
                    self.io_timeout,
                ) {
                    Ok(got) => {
                        if let Some(slot) = self.sessions[index].as_mut() {
                            slot.icmp_len = 0;
                        }
                        self.stats.recvs = self.stats.recvs.saturating_add(1);
                        pack_reply(status::OK, got as u32)
                    }
                    Err(error) => self.refuse(stack_status(error)),
                }
            }
            PROTO_TCP => {
                let Some(mut conn) = session.tcp else {
                    return self.refuse(status::ILLEGAL_OPERATION);
                };
                match self
                    .stack
                    .tcp_recv(&mut conn, &mut buf[..len], self.io_timeout)
                {
                    Ok(0) => {
                        if let Some(slot) = self.sessions[index].as_mut() {
                            slot.tcp = Some(conn);
                            slot.state = SessionState::Closed;
                            slot.tcp_closed = true;
                        }
                        self.stats.recvs = self.stats.recvs.saturating_add(1);
                        pack_reply(status::OK, 0)
                    }
                    Ok(got) => {
                        if let Some(slot) = self.sessions[index].as_mut() {
                            slot.tcp = Some(conn);
                        }
                        self.stats.recvs = self.stats.recvs.saturating_add(1);
                        pack_reply(status::OK, got as u32)
                    }
                    Err(error) => {
                        if let Some(slot) = self.sessions[index].as_mut() {
                            slot.tcp = Some(conn);
                            slot.state = SessionState::Closed;
                            slot.tcp_closed = true;
                        }
                        self.refuse(stack_status(error))
                    }
                }
            }
            _ => self.refuse(status::INVALID_ARGUMENT),
        }
    }

    /// `poll`: bitmask trạng thái phiên (không quan sát mạng — chỉ trạng thái đã biết).
    fn poll(&mut self, client: u64, handle: u32) -> u32 {
        let Some(index) = self.find(client, handle) else {
            return self.refuse(status::INVALID_CAPABILITY);
        };
        let Some(session) = self.sessions[index] else {
            return self.refuse(status::INVALID_CAPABILITY);
        };
        self.stats.polls = self.stats.polls.saturating_add(1);
        let mut mask = 0u32;
        match session.state {
            SessionState::Connected => {
                if session.tcp_closed {
                    mask |= POLL_CLOSED;
                } else {
                    mask |= POLL_READABLE | POLL_WRITABLE;
                }
            }
            SessionState::Closed => mask |= POLL_CLOSED,
            SessionState::Opened => {}
        }
        if session.proto == PROTO_ICMP && session.icmp_len > 0 {
            mask |= POLL_READABLE;
        }
        pack_reply(status::OK, mask)
    }

    /// `close`: đóng TCP (FIN) rồi giải phóng ô phiên — `handle` hết hiệu lực ngay.
    fn close(&mut self, client: u64, handle: u32) -> u32 {
        let Some(index) = self.find(client, handle) else {
            return self.refuse(status::INVALID_CAPABILITY);
        };
        let Some(mut session) = self.sessions[index].take() else {
            return self.refuse(status::INVALID_CAPABILITY);
        };
        let mut result = status::OK;
        if session.proto == PROTO_TCP {
            if let Some(mut conn) = session.tcp.take() {
                if let Err(error) = self.stack.tcp_close(&mut conn, self.io_timeout) {
                    result = stack_status(error);
                }
            }
        }
        self.stats.closed = self.stats.closed.saturating_add(1);
        if result == status::OK {
            pack_reply(status::OK, 0)
        } else {
            self.refuse(result)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vifast_abi::ERRORS;

    /// Mã trạng thái của crate **phải** trùng bảng `[error]` của `spec/abi.toml` (sinh vào
    /// `vifast_abi::ERRORS`) — đổi spec mà quên crate này là **ĐỎ**, không phải "niềm tin".
    #[test]
    fn ma_trang_thai_khop_bang_abi() {
        fn code(name: &str) -> u32 {
            let mut found = None;
            for (index, (entry, value)) in ERRORS.iter().enumerate() {
                if *entry == name {
                    found = Some((index, *value));
                }
            }
            let (index, value) = found.expect("mã phải có trong bảng [error]");
            assert_eq!(index + 1, value as usize, "số hiệu phải bằng vị trí");
            value as u32
        }
        assert_eq!(status::INVALID_CAPABILITY, code("InvalidCapability"));
        assert_eq!(status::INVALID_ARGUMENT, code("InvalidArgument"));
        assert_eq!(status::BUSY, code("Busy"));
        assert_eq!(status::TIMEOUT, code("Timeout"));
        assert_eq!(status::ILLEGAL_OPERATION, code("IllegalOperation"));
        assert_eq!(status::NOT_SUPPORTED, code("NotSupported"));
        assert_eq!(status::OK, 0);
    }

    /// `pack_reply`/`reply_status`/`reply_value` là **nghịch đảo** trên miền `value` 24 bit.
    #[test]
    fn dong_goi_reply_tron_vong() {
        for status in [status::OK, status::INVALID_CAPABILITY, status::TIMEOUT] {
            for value in [0u32, 1, 255, 0x00ff_ffff] {
                let word = pack_reply(status, value);
                assert_eq!(reply_status(word), status);
                assert_eq!(reply_value(word), value);
            }
        }
        assert_eq!(reply_value(u32::MAX), 0x00ff_ffff);
    }
}
