// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-421b`** (`D2-275` Q3a) — **server `spec/protocols/socket.vidl`** (`vifast_idl::socket`)
//! chạy trong `netsrv` U-mode, phía trên ngăn xếp [`crate::stack`].
//!
//! # Giao thức — 0 mở `.vidl` mới
//!
//! Sáu method `open/connect/send/recv/poll/close` đã có stub typed trong `vifast_idl::socket`
//! (sinh từ `spec/`, `KT-345a`). **`KT-844b`** (`DM-07` phần 2) append `listen` (id 6) + `accept`
//! (id 7) — 6 id cũ giữ nguyên. Tệp này **không** định nghĩa lại số method/tham số: mọi lời gọi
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
//! | `connect`/`send`/`close`/`listen` | `0` |
//! | `recv` | số byte đã ghi vào `buf`; `0` = peer đã đóng (FIN) |
//! | `accept` | `new_handle` (> 0) của kết nối `Connected`; `0` = chưa có kết nối chờ |
//! | `poll` | bitmask [`POLL_READABLE`]/[`POLL_WRITABLE`]/[`POLL_CLOSED`] |
//!
//! Không bịa số trạng thái mới: mọi `status != 0` là **mã có tên** trong bảng `[error]`, và test
//! host đối chiếu từng mã với `vifast_abi::ERRORS` (đổi spec mà quên crate này ⇒ ĐỎ).
//!
//! # Non-blocking của `accept` (và `recv` phía server)
//!
//! `socket.vidl` **không** có mã `End`/`WouldBlock`. Quy ước sẵn có trong tệp này là nhánh `recv`
//! ICMP khi chưa có reply: `pack_reply(status::OK, 0)` — "không có dữ liệu, không phải lỗi"
//! (ghi rõ ở `recv`). `KT-844b` dùng **đúng** quy ước đó:
//!
//! * `accept(handle)` hàng chờ rỗng ⇒ `OK | (0 << 8)` (`value = 0` = chưa cấp handle, cùng nghĩa
//!   "0 = không cấp" của `open`).
//! * `recv` phía server-side: `n > 0` ⇒ `OK | (n << 8)`; `n == 0 && eof` ⇒ `OK | (0 << 8)` và phiên
//!   sang [`SessionState::Closed`] (`poll` bật [`POLL_CLOSED`]); `n == 0 && !eof` ⇒ `OK | (0 << 8)`
//!   nhưng phiên **vẫn** `Connected` (chưa có byte — caller dùng `poll` để phân biệt).
//!
//! # Phiên: `(badge, handle)` + bảng biên
//!
//! * Bảng [`MAX_SESSIONS`] ô, **không cấp phát**; đầy ⇒ `Busy` (14) — fail-closed, không đè ô.
//!   Một ô là `TcpResource` (enum gắn thẻ, `Copy`) — chỉ giữ client `TcpConn`, marker listener,
//!   **hoặc** chỉ số kho cho kết nối server-side. `TcpServer` (`KT-844a`, ≈ 2,4 KiB) và tối đa
//!   [`MAX_SERVER_CONNS`] `ServerConn` (≈ 1,1 KiB/ô) nằm trong **kho cấp một lần** của
//!   [`SocketServer`] ([`TcpStore`], `Box` trên heap 8 KiB của `netsrv_qemu`, 0 cấp phát lại) —
//!   không đặt ~5,6 KiB lên stack U-mode 32 KiB (đã đo tràn stack khi để inline trong từng ô).
//!   **`KT-851`**: [`MAX_LISTENERS`] = 2 listener (`TcpServer`) cùng lúc trên hai cổng khác
//!   nhau; `MAX_SESSIONS = 4` là trần **chung** (`2 Listening + ≤2 Connected`, hoặc
//!   `1 Listening + ≤3 Connected`). Trùng cổng hoặc hết ô listener ⇒ `Busy` (14); đóng listener
//!   giải phóng cổng + ô listener. `accept(handle)` chỉ lấy kết nối của **đúng** listener.
//! * `handle` do server cấp, **đơn điệu tăng**, không bao giờ `0`.
//! * `handle` không tồn tại **hoặc** thuộc badge khác ⇒ **thống nhất** `InvalidCapability` (1)
//!   — không lộ oracle "handle có tồn tại hay không" (`D2-242` nhóm 6A, cùng khuôn `KT-345b`).
//! * `proto = 0` (ICMP/echo): `connect(ip)` chỉ resolve MAC; `send` phát **một** echo request
//!   mang payload của client; `recv` chờ **đúng** reply đó rồi chép payload trả lại.
//! * `proto = 1` (TCP): `connect` bắt tay thật qua [`crate::stack::Stack::tcp_connect`];
//!   `listen` tạo `TcpServer` passive-open trên `port`; `accept` lấy `ServerConn` đã Established
//!   từ hàng chờ (non-blocking); `send`/`recv`/`close` giữ đúng máy trạng thái của `vifast-net`.
//!
//! # `buf` của `send`/`recv`
//!
//! `socket.vidl` khai `cap buf frame`; tầng IPC đã map Frame của **client**. Ở đây server nhận
//! **lát byte đã map** (`Option<&mut [u8]>`) — đúng ranh giới `D2-275` Q4: crate không nhận
//! VA/PA thô, không `unsafe`; `KT-421c` chỉ cần truyền lát đã map vào cùng hàm [`SocketServer::handle`].

#![forbid(unsafe_code)]

use alloc::boxed::Box;

use vifast_idl::socket::{self, Request};
use vifast_net::addr::{Ipv4Addr, MacAddr};
use vifast_net::client::{LinkError, RetryBudget};
use vifast_net::tcp::{TcpError, TcpHeader, DEFAULT_MSS};
use vifast_net::tcp_client::{self, TcpConn, RCV_WINDOW};
use vifast_net::tcp_server::{
    ServerConfig, ServerConn, ServerEmits, ServerState, TcpServer, MAX_ACCEPT_QUEUE,
    MAX_SYN_BACKLOG, RCV_BUF_CAP,
};

use crate::stack::{IfConfig, PingReport, Pump, Stack, StackError, TcpParams, ICMP_MAX_PAYLOAD};

/// Số phiên tối đa (biên cứng, không cấp phát): đầy ⇒ `Busy` (14), **không** ghi đè.
pub const MAX_SESSIONS: usize = 4;

/// Số kết nối server-side tối đa trong kho cấp một lần = `MAX_SESSIONS - 1` (chung cho mọi
/// listener — `KT-851`).
pub const MAX_SERVER_CONNS: usize = MAX_SESSIONS - 1;

/// Số listener passive-open tối đa (`KT-851`) — 2 cổng cùng lúc, kho cố định, 0 cấp phát lại.
///
/// Chọn 2 vì heap U-mode của `netsrv_qemu` chỉ 8 KiB (2 trang 4 KiB, bump allocator không gộp
/// khoảng trống): 2 ô lớn (`TcpServer` ≈ 2,4 KiB hoặc `ServerConn`) + 2 ô `ServerConn` dự phòng
/// (≈ 1,1 KiB) xếp vừa hai trang (xem [`TcpStore`] + unit test `kho_tcp_vua_heap_8k`).
pub const MAX_LISTENERS: usize = 2;

/// Số ô `ServerConn` dự phòng ngoài 2 ô lớn (đủ `1 Listening + 3 Connected` của `MAX_SESSIONS`).
const SPARE_CONNS: usize = MAX_SESSIONS - MAX_LISTENERS;
const _: () = assert!(SPARE_CONNS == 2);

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

/// **`KT-852`** — ngân sách chờ request line trên kết nối thừa nằm trong hàng `accept` khi bảng
/// phiên đầy (ns): tối đa 1 s kể từ lần đầu thấy; tới hạn ⇒ trả `503` + `FIN` dù chưa đủ dòng.
pub const OVERFLOW_WAIT_NS: u64 = 1_000_000_000;

/// **`KT-852`** — ngân sách thu hồi ô hàng chờ **sau** khi đã gửi `503`+`FIN` (ns): 2 s; peer
/// đóng (`Closed`/RST) thì thu hồi ngay, hết hạn ⇒ bỏ conn khỏi hàng chờ (fail-closed).
pub const OVERFLOW_REAP_NS: u64 = 2_000_000_000;

/// **`KT-852`** — trần đọc request line mỗi lượt (byte) khi quyết định đã "đủ request line".
const OVERFLOW_LINE_MAX: usize = 256;

/// **`KT-852`** — phản hồi từ chối rõ ràng cho kết nối WS thứ 4+ (khi listener đã đầy
/// `MAX_SESSIONS = 4`: 1 listener + 3 kết nối đã `accept`). **HTTP thuộc `user/netsrv`**, không
/// đưa vào `lib/vifast-net` (crate thuần TCP).
const HTTP_503: &[u8] =
    b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";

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
    /// `Busy` (14): bảng phiên đầy hoặc cổng listener đã có người nghe.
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

/// Ánh xạ [`TcpError`] của `vifast-net` → mã ABI có tên (**một chỗ**, không bịa số).
const fn tcp_status(error: TcpError) -> u32 {
    match error {
        TcpError::NotEstablished | TcpError::BadState | TcpError::BadAck | TcpError::WrongPort => {
            status::ILLEGAL_OPERATION
        }
        TcpError::ZeroWindow | TcpError::WindowTooSmall => status::BUSY,
        _ => status::INVALID_ARGUMENT,
    }
}

/// Trạng thái một ô phiên.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionState {
    /// `open` đã cấp `handle`, chưa `connect`/`listen`.
    Opened,
    /// TCP `listen` đã thành công — phiên là listener passive-open.
    Listening,
    /// Đã `connect` (ICMP resolve MAC xong / TCP bắt tay xong) hoặc đã `accept` (server-side).
    Connected,
    /// Peer đã đóng (FIN/RST) hoặc lỗi đường dây — `recv` trả `0`, `poll` bật [`POLL_CLOSED`].
    Closed,
}

/// Tài nguyên TCP của một ô phiên — **một** biến thể tại một thời điểm.
///
/// `TcpServer`/`ServerConn` (≈ 2,4 KiB/1,1 KiB) **không** nằm trong từng ô phiên: chúng ở kho
/// cấp một lần của [`SocketServer`] (`Box`, 0 cấp phát lại — xem [`SocketServer::with_timeouts`])
/// để bảng phiên trên stack U-mode 32 KiB giữ nguyên kích thước cũ. Ô chỉ giữ chỉ số nhỏ.
#[derive(Clone, Copy, Debug)]
pub enum TcpResource {
    /// Không có TCP (phiên ICMP hoặc TCP chưa `connect`/`listen`).
    None,
    /// Kết nối TCP phía client (`connect`).
    Client(TcpConn),
    /// Listener passive-open (`listen`, `KT-851`) — `TcpServer` ở kho `shared[slot]`.
    Listener(usize),
    /// Kết nối phía server đã `accept` (`KT-844b`/`KT-851`) — `ServerConn` ở logical slot `index`
    /// của [`TcpStore`] (`conn_places[index]`).
    Server(usize),
}

/// Một ô lớn của [`TcpStore`] — hoặc `TcpServer` (listener) hoặc `ServerConn` (kết nối đã
/// accept), hoặc trống. Kích thước = `max(TcpServer, ServerConn)` để vừa heap 8 KiB.
// Cố ý: ô lớn có kích thước cố định bằng `TcpServer` (không `Box` thêm — heap 8 KiB chỉ có
// 2 trang 4 KiB); `Conn` nhỏ hơn nằm cùng ô để tái dùng bộ nhớ thay vì mở ô thứ ba.
#[allow(clippy::large_enum_variant)]
enum TcpSlot {
    Empty,
    Listener(TcpServer),
    Conn(ServerConn),
}

/// Vị trí vật lý của một `ServerConn` trong [`TcpStore`] (chỉ số ổn định logic nằm ở
/// `conn_places`, nên `TcpResource::Server(i)` không đổi khi dời ô).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ConnPlace {
    Shared(usize),
    Spare(usize),
}

/// Kho TCP của [`SocketServer`] (`KT-851`) — cấp **một lần**, 0 cấp phát lại, dùng chung cho
/// mọi listener.
///
/// * `shared`: [`MAX_LISTENERS`] ô lớn, mỗi ô là `Empty` / `Listener(TcpServer)` /
///   `Conn(ServerConn)`. Khi 2 listener sống thì hết ô lớn cho kết nối; khi 1 listener sống,
///   ô lớn còn trống có thể giữ `ServerConn` thứ ba.
/// * `spares`: 2 ô `ServerConn` dự phòng ⇒ tổng trần [`MAX_SERVER_CONNS`] = 3
///   kết nối server-side (`1 Listening + 3 Connected`), hoặc 2 kết nối khi có 2 listener
///   (`2 Listening + 2 Connected` = `MAX_SESSIONS`).
/// * `conn_places[i]`: vị trí vật lý của logical slot `i` (`TcpResource::Server(i)`); dời
///   `ServerConn` từ ô lớn sang ô dự phòng chỉ đổi bảng này, không đổi handle/phiên.
///
/// Thứ tự cấp trong [`TcpStore::new`] **có chủ đích**: 1 ô lớn + 1 ô dự phòng mỗi trang 4 KiB
/// (bump allocator không quay lại khoảng trống trang cũ và không cấp khối > 1 trang ở heap 8 KiB).
pub struct TcpStore {
    shared: [Box<TcpSlot>; MAX_LISTENERS],
    spares: [Box<Option<ServerConn>>; SPARE_CONNS],
    conn_places: [Option<ConnPlace>; MAX_SERVER_CONNS],
}

impl TcpStore {
    #[inline(never)]
    fn new() -> Self {
        // Xen kẽ để mỗi trang 4 KiB chứa một cặp (ô lớn ≈ 2,4 KiB + dự phòng ≈ 1,1 KiB).
        let shared0 = Box::new(TcpSlot::Empty);
        let spare0 = Box::new(None);
        let shared1 = Box::new(TcpSlot::Empty);
        let spare1 = Box::new(None);
        Self {
            shared: [shared0, shared1],
            spares: [spare0, spare1],
            conn_places: [None; MAX_SERVER_CONNS],
        }
    }

    fn listener(&self, slot: usize) -> Option<&TcpServer> {
        match self.shared.get(slot).map(|entry| &**entry) {
            Some(TcpSlot::Listener(listener)) => Some(listener),
            _ => None,
        }
    }

    fn port_in_use(&self, port: u16) -> bool {
        self.shared
            .iter()
            .any(|entry| matches!(&**entry, TcpSlot::Listener(listener) if listener.port() == port))
    }

    /// Ô listener trống (tái dùng ô `Empty`, hoặc dời `ServerConn` trong ô lớn sang ô dự phòng
    /// trống). `None` ⇔ đã đủ [`MAX_LISTENERS`] listener (hoặc không còn chỗ dời an toàn).
    fn free_listener_slot(&mut self) -> Option<usize> {
        for index in 0..self.shared.len() {
            if matches!(&*self.shared[index], TcpSlot::Empty) {
                return Some(index);
            }
            if !matches!(&*self.shared[index], TcpSlot::Conn(_)) {
                continue;
            }
            let Some(spare) = self.spares.iter().position(|entry| entry.is_none()) else {
                continue;
            };
            let Some(logical) = self
                .conn_places
                .iter()
                .position(|place| *place == Some(ConnPlace::Shared(index)))
            else {
                continue;
            };
            let conn = match core::mem::replace(&mut *self.shared[index], TcpSlot::Empty) {
                TcpSlot::Conn(conn) => conn,
                other => {
                    *self.shared[index] = other;
                    continue;
                }
            };
            *self.spares[spare] = Some(conn);
            self.conn_places[logical] = Some(ConnPlace::Spare(spare));
            return Some(index);
        }
        None
    }

    fn install_listener(&mut self, slot: usize, listener: TcpServer) {
        if let Some(entry) = self.shared.get_mut(slot) {
            **entry = TcpSlot::Listener(listener);
        }
    }

    fn remove_listener(&mut self, slot: usize) {
        if let Some(entry) = self.shared.get_mut(slot) {
            if matches!(&**entry, TcpSlot::Listener(_)) {
                **entry = TcpSlot::Empty;
            }
        }
    }

    /// Ô logic + vị trí vật lý cho `ServerConn` kế tiếp (ưu tiên ô dự phòng để giữ ô lớn cho
    /// listener). Kiểm **trước** khi `accept` pop kết nối khỏi hàng chờ.
    fn free_conn_slot(&self) -> Option<(usize, ConnPlace)> {
        let logical = (0..MAX_SERVER_CONNS).find(|slot| self.conn_places[*slot].is_none())?;
        let place = if let Some(index) =
            (0..self.spares.len()).find(|index| self.spares[*index].is_none())
        {
            ConnPlace::Spare(index)
        } else {
            let index = (0..self.shared.len())
                .find(|index| matches!(&*self.shared[*index], TcpSlot::Empty))?;
            ConnPlace::Shared(index)
        };
        Some((logical, place))
    }

    fn accept_listener(&mut self, slot: usize) -> Option<ServerConn> {
        match self.shared.get_mut(slot).map(|entry| &mut **entry) {
            Some(TcpSlot::Listener(listener)) => listener.accept(),
            _ => None,
        }
    }

    fn put_conn(&mut self, logical: usize, place: ConnPlace, conn: ServerConn) {
        match place {
            ConnPlace::Shared(index) => {
                if let Some(entry) = self.shared.get_mut(index) {
                    **entry = TcpSlot::Conn(conn);
                    self.conn_places[logical] = Some(place);
                }
            }
            ConnPlace::Spare(index) => {
                if let Some(entry) = self.spares.get_mut(index) {
                    **entry = Some(conn);
                    self.conn_places[logical] = Some(place);
                }
            }
        }
    }

    fn take_conn(&mut self, logical: usize) -> Option<ServerConn> {
        let place = self.conn_places.get_mut(logical)?.take()?;
        match place {
            ConnPlace::Shared(index) => {
                if let Some(entry) = self.shared.get_mut(index).map(|entry| &mut **entry) {
                    if matches!(entry, TcpSlot::Conn(_)) {
                        if let TcpSlot::Conn(conn) = core::mem::replace(entry, TcpSlot::Empty) {
                            return Some(conn);
                        }
                    }
                }
                None
            }
            ConnPlace::Spare(index) => self.spares.get_mut(index).and_then(|entry| entry.take()),
        }
    }

    fn conn(&self, logical: usize) -> Option<&ServerConn> {
        match self.conn_places.get(logical).copied().flatten()? {
            ConnPlace::Shared(index) => match self.shared.get(index).map(|entry| &**entry) {
                Some(TcpSlot::Conn(conn)) => Some(conn),
                _ => None,
            },
            ConnPlace::Spare(index) => self.spares.get(index).and_then(|entry| (**entry).as_ref()),
        }
    }

    pub(crate) fn conn_mut(&mut self, logical: usize) -> Option<&mut ServerConn> {
        match self.conn_places.get(logical).copied().flatten()? {
            ConnPlace::Shared(index) => {
                match self.shared.get_mut(index).map(|entry| &mut **entry) {
                    Some(TcpSlot::Conn(conn)) => Some(conn),
                    _ => None,
                }
            }
            ConnPlace::Spare(index) => self
                .spares
                .get_mut(index)
                .and_then(|entry| (**entry).as_mut()),
        }
    }

    /// Một lượt timer của **mọi** listener (`KT-851`): dọn `SynReceived` quá hạn + phát
    /// `SYN+ACK`/`FIN` cần gửi lại theo RTO (`KT-868`) qua callback của caller (Stack biết MAC).
    pub(crate) fn poll_timers(
        &mut self,
        now: u64,
        mut emit: impl FnMut(Ipv4Addr, TcpHeader),
    ) -> usize {
        let mut expired = 0usize;
        for entry in self.shared.iter_mut() {
            if let TcpSlot::Listener(listener) = &mut **entry {
                let mut emits = ServerEmits::new();
                expired = expired.saturating_add(listener.poll_timers(now, &mut emits));
                for item in emits.iter() {
                    emit(item.peer_ip, item.header);
                }
            }
        }
        expired
    }

    /// Listener đúng cổng đích (duy nhất vì trùng cổng bị từ chối `Busy`).
    pub(crate) fn listener_for_port_mut(&mut self, port: u16) -> Option<&mut TcpServer> {
        for entry in self.shared.iter_mut() {
            if let TcpSlot::Listener(listener) = &mut **entry {
                if listener.port() == port {
                    return Some(listener);
                }
            }
        }
        None
    }
}

/// Một phiên `socket.vidl` — **mọi trường đọc được** (evidence/test), không có trạng thái ẩn.
#[derive(Debug)]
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
    /// IP đích đã `connect` (hoặc IP peer của kết nối `accept`).
    pub peer_ip: Ipv4Addr,
    /// MAC đích đã resolve (hoặc MAC peer học từ frame tới).
    pub peer_mac: MacAddr,
    /// Cổng đích (TCP client) / cổng peer (server-side); ICMP và listener giữ `0`.
    pub peer_port: u16,
    /// ICMP: `seq` của echo đang chờ reply.
    pub icmp_seq: u16,
    /// ICMP: số byte payload của echo đang chờ (`0` = không chờ).
    pub icmp_len: u8,
    /// ICMP: payload của echo đang chờ (reply phải chép **nguyên** — RFC 792).
    pub icmp_payload: [u8; ICMP_MAX_PAYLOAD],
    /// TCP: tài nguyên duy nhất của phiên (client / listener / kết nối server-side).
    pub tcp: TcpResource,
    /// TCP: `true` ⇔ peer đã đóng/lỗi đã thấy — `recv` trả `0`, `poll` bật [`POLL_CLOSED`].
    pub tcp_closed: bool,
}

impl Session {
    /// Phiên mới từ `open` (chưa `connect`/`listen`).
    fn opened(client: u64, handle: u32, proto: u32, flags: u32) -> Self {
        Self {
            client,
            handle,
            proto,
            flags,
            state: SessionState::Opened,
            peer_ip: Ipv4Addr::UNSPECIFIED,
            peer_mac: MacAddr::ZERO,
            peer_port: 0,
            icmp_seq: vifast_net::icmp_client::ICMP_ECHO_SEQ,
            icmp_len: 0,
            icmp_payload: [0; ICMP_MAX_PAYLOAD],
            tcp: TcpResource::None,
            tcp_closed: false,
        }
    }

    /// Phiên server-side từ một `ServerConn` đã `accept` (cùng badge của listener).
    fn server(
        client: u64,
        handle: u32,
        flags: u32,
        slot: usize,
        peer_ip: Ipv4Addr,
        peer_mac: MacAddr,
        peer_port: u16,
    ) -> Self {
        Self {
            client,
            handle,
            proto: PROTO_TCP,
            flags,
            state: SessionState::Connected,
            peer_ip,
            peer_mac,
            peer_port,
            icmp_seq: vifast_net::icmp_client::ICMP_ECHO_SEQ,
            icmp_len: 0,
            icmp_payload: [0; ICMP_MAX_PAYLOAD],
            tcp: TcpResource::Server(slot),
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
    /// Số lần `recv` thành công (kể cả `0` byte = FIN / chưa có dữ liệu non-blocking).
    pub recvs: u32,
    /// Số lần `close` (kể cả peer đã đóng trước).
    pub closed: u32,
    /// Số lời gọi bị từ chối (mã lỗi ABI).
    pub refused: u32,
    /// Số lời gọi `poll`.
    pub polls: u32,
    /// Số lần `listen` thành công (`KT-844b`).
    pub listens: u32,
    /// Số lần `accept` cấp được kết nối (`KT-844b`).
    pub accepts: u32,
}

/// Server `socket.vidl` trên ngăn xếp [`Stack`].
///
/// Sở hữu ngăn xếp (server mạng U-mode là **một** tiến trình): mọi method `socket.vidl` đi qua
/// [`SocketServer::handle`], không có cửa sau nào khác chạm [`Stack`] trong ảnh sản phẩm.
pub struct SocketServer<P: Pump> {
    stack: Stack<P>,
    sessions: [Option<Session>; MAX_SESSIONS],
    /// Kho TCP dùng chung (2 listener + tối đa 3 kết nối server-side) — cấp một lần.
    tcp: TcpStore,
    /// **`KT-852`** — hạn chót của làn từ chối `503` (một mốc chung cho hàng chờ listener; chỉ
    /// dùng khi bảng phiên/kho `ServerConn` đầy và hàng `accept` có kết nối thừa). `None` ⇒
    /// chưa/chẳng còn kết nối thừa nào.
    overflow_deadline: Option<u64>,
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
            sessions: [const { None }; MAX_SESSIONS],
            tcp: TcpStore::new(),
            overflow_deadline: None,
            next_handle: 1,
            io_timeout,
            arp_timeout,
            stats: SocketStats::default(),
        }
    }

    /// Listener của phiên `index` (nếu phiên đang `Listening`).
    pub fn listener_at(&self, index: usize) -> Option<&TcpServer> {
        let session = self.sessions.get(index)?.as_ref()?;
        match session.tcp {
            TcpResource::Listener(slot) => self.tcp.listener(slot),
            _ => None,
        }
    }

    /// Kết nối TCP phía server đã `accept` của phiên `index` (nếu có).
    pub fn server_conn_at(&self, index: usize) -> Option<&ServerConn> {
        let session = self.sessions.get(index)?.as_ref()?;
        match session.tcp {
            TcpResource::Server(slot) => self.tcp.conn(slot),
            _ => None,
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

    /// **Demux một lượt mạng tới** (`KT-844b`): dọn `SynReceived` hết hạn + phát RTO
    /// (`SYN+ACK`/`FIN`, `KT-868`) + nhận/định tuyến frame TCP tới `ServerConn` đã accept trước,
    /// rồi `TcpServer` đúng cổng; trả số frame đã nhận.
    ///
    /// Vòng sự kiện của `netsrv` gọi hàm này mỗi lượt để listener/kết nối server-side tiến triển
    /// cả khi lời gọi `socket.vidl` kế tiếp chưa tới. Frame lỗi/không thuộc phiên bị bỏ an toàn.
    pub fn poll_network(&mut self) -> usize {
        let processed = {
            let Self {
                stack,
                sessions,
                tcp,
                ..
            } = self;
            stack.poll_tcp(sessions, tcp)
        };
        // **`KT-852`** — sau khi phân phối frame: nếu bảng phiên đầy mà listener vẫn có kết nối
        // Established trong hàng chờ `accept` (TCP thứ 4+), trả `503` + `FIN` trên chính
        // `ServerConn` đó (không chiếm ô phiên/handle, không chạm 3 phiên đã `accept`).
        self.reject_overflow_connections();
        processed
    }

    /// **`KT-852`** — từ chối rõ ràng kết nối thừa khi listener đã đầy bảng phiên.
    ///
    /// Điều kiện kích hoạt: **không** còn ô phiên trống hoặc **không** còn ô `ServerConn` trống
    /// (mô hình `1 listener + 3 kết nối = MAX_SESSIONS=4`, hoặc `2 listener + 2 kết nối`), và
    /// một trong các listener (`KT-851`: tối đa [`MAX_LISTENERS`]) có kết nối chờ `accept`.
    /// Khi đó mỗi kết nối thừa trong hàng chờ được xử lý **ngay trên `ServerConn` của nó**
    /// (không cần ô phiên, không gọi `accept`; mọi listener đều được quét):
    ///
    /// * `Established`/`CloseWait` chưa gửi FIN: chờ **đủ request line** (`\n` trong tối đa
    ///   [`OVERFLOW_LINE_MAX`] byte đã đệm) hoặc hết [`OVERFLOW_WAIT_NS`] (1 s) kể từ lần đầu
    ///   thấy; chưa có dữ liệu ⇒ **giữ conn**, mỗi lượt `poll_network` chỉ kiểm một lần (không
    ///   vòng chờ riêng/busy-poll trong hàm này). Khi đủ ⇒ gửi [`HTTP_503`] + `FIN`.
    /// * Đã gửi FIN: chờ peer đóng (`Closed`/RST) rồi thu hồi khỏi hàng chờ; quá
    ///   [`OVERFLOW_REAP_NS`] (2 s) hoặc lỗi gửi ⇒ thu hồi ngay (fail-closed).
    ///
    /// Không đổi thứ tự/trạng thái các phiên đã `accept`, không cấp heap.
    fn reject_overflow_connections(&mut self) {
        let Self {
            stack,
            sessions,
            tcp,
            overflow_deadline,
            ..
        } = self;
        let full = sessions.iter().all(|slot| slot.is_some()) || tcp.free_conn_slot().is_none();
        let pending_any = |tcp: &TcpStore| {
            tcp.shared.iter().any(
                |entry| matches!(&**entry, TcpSlot::Listener(listener) if listener.pending() > 0),
            )
        };
        if !full || !pending_any(tcp) {
            *overflow_deadline = None;
            return;
        }
        let now = stack.now();
        let deadline = match *overflow_deadline {
            Some(deadline) => deadline,
            None => {
                let deadline = now.saturating_add(OVERFLOW_WAIT_NS);
                *overflow_deadline = Some(deadline);
                deadline
            }
        };
        for entry in tcp.shared.iter_mut() {
            let TcpSlot::Listener(listener) = &mut **entry else {
                continue;
            };
            if listener.pending() == 0 {
                continue;
            }
            let mut remove = [false; MAX_ACCEPT_QUEUE];
            for (index, drop_flag) in remove.iter_mut().enumerate() {
                let Some(conn) = listener.queued_mut(index) else {
                    continue;
                };
                let state = conn.state();
                if state == ServerState::Closed || conn.reset() {
                    *drop_flag = true;
                    continue;
                }
                if matches!(state, ServerState::Established | ServerState::CloseWait)
                    && !conn.fin_sent()
                {
                    let mut armed = now >= deadline;
                    if !armed && conn.buffered() > 0 {
                        let mut line = [0u8; OVERFLOW_LINE_MAX];
                        let n = conn.recv(&mut line);
                        armed = line[..n].contains(&b'\n');
                    }
                    if !armed {
                        continue;
                    }
                    let peer_ip = conn.remote_ip();
                    let Some(peer_mac) = stack.mac_for(peer_ip) else {
                        *drop_flag = true;
                        continue;
                    };
                    let sent = match conn.send(HTTP_503) {
                        Ok(header) => stack
                            .send_tcp_header(peer_ip, peer_mac, &header, HTTP_503)
                            .is_ok(),
                        Err(_) => false,
                    };
                    if !sent {
                        *drop_flag = true;
                        continue;
                    }
                    let fin = match conn.close() {
                        Ok(header) => stack
                            .send_tcp_header(peer_ip, peer_mac, &header, &[])
                            .is_ok(),
                        Err(_) => false,
                    };
                    if !fin {
                        *drop_flag = true;
                    } else {
                        // **`KT-853`** — đã gửi `503` + `FIN`: đánh dấu để `accept` không bao giờ
                        // trả conn này nếu một phiên vừa rời đi trước khi peer đóng/hết hạn reap.
                        conn.mark_rejected();
                    }
                } else if conn.fin_sent() && now >= deadline.saturating_add(OVERFLOW_REAP_NS) {
                    *drop_flag = true;
                }
            }
            for index in (0..MAX_ACCEPT_QUEUE).rev() {
                if remove[index] {
                    let _ = listener.take_queued(index);
                }
            }
        }
        if !pending_any(tcp) {
            *overflow_deadline = None;
        }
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
            Request::Listen {
                handle,
                port,
                backlog,
            } => self.listen(client, handle, port, backlog),
            Request::Accept { handle } => self.accept(client, handle),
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

    /// `true` ⇔ đã có listener sống trên `port` (trùng cổng ⇒ `Busy`).
    fn port_in_use(&self, port: u16) -> bool {
        self.tcp.port_in_use(port)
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
        let Some(session) = self.sessions[index].as_ref() else {
            return self.refuse(status::INVALID_CAPABILITY);
        };
        if session.state != SessionState::Opened {
            return self.refuse(status::INVALID_ARGUMENT);
        }
        if ip == 0 || ip == u32::MAX {
            return self.refuse(status::INVALID_ARGUMENT);
        }
        let proto = session.proto;
        let dst_ip = Ipv4Addr::from_u32_be(ip);
        match proto {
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
                        let dst_mac = conn.config().dst_mac;
                        if let Some(slot) = self.sessions[index].as_mut() {
                            slot.peer_ip = dst_ip;
                            slot.peer_mac = dst_mac;
                            slot.peer_port = port as u16;
                            slot.tcp = TcpResource::Client(conn);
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

    /// `listen`: biến phiên TCP đang `Opened` thành listener passive-open trên `port`.
    ///
    /// Validate: `proto == TCP`, `state == Opened`, `1..=65535` cho `port`, `backlog >= 1`
    /// (kẹp về [`MAX_SYN_BACKLOG`]); trùng cổng giữa các listener ⇒ `Busy` (14); chưa có lease
    /// (`bring_up`) ⇒ `IllegalOperation` (17). Thành công ⇒ `OK | (0 << 8)`.
    fn listen(&mut self, client: u64, handle: u32, port: u32, backlog: u32) -> u32 {
        let Some(index) = self.find(client, handle) else {
            return self.refuse(status::INVALID_CAPABILITY);
        };
        let Some(session) = self.sessions[index].as_ref() else {
            return self.refuse(status::INVALID_CAPABILITY);
        };
        if session.proto != PROTO_TCP || session.state != SessionState::Opened {
            return self.refuse(status::INVALID_ARGUMENT);
        }
        if port == 0 || port > u32::from(u16::MAX) || backlog == 0 {
            return self.refuse(status::INVALID_ARGUMENT);
        }
        let port16 = port as u16;
        // `KT-851`: trùng cổng hoặc hết ô listener ([`MAX_LISTENERS`]) ⇒ `Busy` (14);
        // cổng khác còn ô ⇒ listener thứ hai sống song song.
        if self.port_in_use(port16) {
            return self.refuse(status::BUSY);
        }
        let Some(listener_slot) = self.tcp.free_listener_slot() else {
            return self.refuse(status::BUSY);
        };
        let Ok(ifconfig) = self.stack.ifconfig() else {
            return self.refuse(status::ILLEGAL_OPERATION);
        };
        // `syn_timeout` phải > 0 với `ServerConfig::validate` (host test có thể đặt io_timeout=0).
        let syn_timeout = if self.io_timeout == 0 {
            1
        } else {
            self.io_timeout
        };
        let config = ServerConfig {
            our_ip: ifconfig.ip,
            port: port16,
            backlog: backlog.min(MAX_SYN_BACKLOG as u32) as usize,
            rcv_window: RCV_BUF_CAP as u16,
            max_payload: DEFAULT_MSS,
            syn_timeout,
            retransmit: self.retransmit(),
            seed: self.initial_seq_for(handle) ^ port ^ ifconfig.ip.to_u32_be(),
        };
        let Ok(listener) = TcpServer::new(config) else {
            return self.refuse(status::INVALID_ARGUMENT);
        };
        self.tcp.install_listener(listener_slot, listener);
        if let Some(slot) = self.sessions[index].as_mut() {
            slot.tcp = TcpResource::Listener(listener_slot);
            slot.state = SessionState::Listening;
            slot.tcp_closed = false;
        }
        self.stats.listens = self.stats.listens.saturating_add(1);
        pack_reply(status::OK, 0)
    }

    /// `accept`: lấy kết nối `Established` đầu tiên của listener (**non-blocking**).
    ///
    /// Kiểm ô phiên trống **trước** khi pop khỏi hàng chờ (bảng đầy ⇒ `Busy` (14), kết nối còn
    /// nguyên). Hàng chờ rỗng ⇒ `OK | (0 << 8)` (quy ước non-blocking của `recv`, xem đầu tệp).
    fn accept(&mut self, client: u64, handle: u32) -> u32 {
        let Some(index) = self.find(client, handle) else {
            return self.refuse(status::INVALID_CAPABILITY);
        };
        let (proto, flags, state, listener_slot) = match self.sessions[index].as_ref() {
            Some(session) => {
                let listener_slot = match session.tcp {
                    TcpResource::Listener(slot) => Some(slot),
                    _ => None,
                };
                (session.proto, session.flags, session.state, listener_slot)
            }
            None => return self.refuse(status::INVALID_CAPABILITY),
        };
        if proto != PROTO_TCP || state != SessionState::Listening {
            return self.refuse(status::INVALID_ARGUMENT);
        }
        let Some(listener_slot) = listener_slot else {
            return self.refuse(status::INVALID_ARGUMENT);
        };
        // Kiểm ô trống TRƯỚC khi pop: bảng đầy ⇒ Busy, không mất kết nối đang chờ.
        let Some(free) = self.sessions.iter().position(|slot| slot.is_none()) else {
            return self.refuse(status::BUSY);
        };
        // Cùng lý do, kho kết nối server-side phải còn ô trống **trước** khi pop.
        let Some((logical, place)) = self.tcp.free_conn_slot() else {
            return self.refuse(status::BUSY);
        };
        let accepted = self.tcp.accept_listener(listener_slot);
        let Some(conn) = accepted else {
            // Hàng chờ rỗng — không phải lỗi (cùng quy ước nhánh `recv` ICMP chưa có reply).
            return pack_reply(status::OK, 0);
        };
        let peer_ip = conn.remote_ip();
        let peer_port = conn.remote_port();
        let peer_mac = match self.stack.mac_for(peer_ip) {
            Some(mac) => mac,
            None => match self.stack.resolve(peer_ip, self.arp_timeout) {
                Ok(mac) => mac,
                Err(_) => MacAddr::ZERO,
            },
        };
        let new_handle = self.alloc_handle();
        self.tcp.put_conn(logical, place, conn);
        self.sessions[free] = Some(Session::server(
            client, new_handle, flags, logical, peer_ip, peer_mac, peer_port,
        ));
        self.stats.accepts = self.stats.accepts.saturating_add(1);
        pack_reply(status::OK, new_handle)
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
        (self.io_timeout / 4).max(1)
    }

    /// `send`: ICMP echo request / TCP segment (client `TcpConn` hoặc server-side `ServerConn`).
    fn send(&mut self, client: u64, handle: u32, len: u32, buf: &[u8]) -> u32 {
        let Some(index) = self.find(client, handle) else {
            return self.refuse(status::INVALID_CAPABILITY);
        };
        let Some(session) = self.sessions[index].as_ref() else {
            return self.refuse(status::INVALID_CAPABILITY);
        };
        let proto = session.proto;
        let state = session.state;
        let len = len as usize;
        if len > buf.len() {
            return self.refuse(status::INVALID_ARGUMENT);
        }
        match proto {
            PROTO_ICMP => {
                if state != SessionState::Connected {
                    return self.refuse(status::ILLEGAL_OPERATION);
                }
                if len > ICMP_MAX_PAYLOAD {
                    return self.refuse(status::INVALID_ARGUMENT);
                }
                let (peer_ip, seq) = (session.peer_ip, session.icmp_seq);
                let payload = &buf[..len];
                match self
                    .stack
                    .icmp_send(peer_ip, seq, payload, self.arp_timeout)
                {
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
                match session.tcp {
                    TcpResource::Client(_) => {
                        if state != SessionState::Connected {
                            return self.refuse(status::ILLEGAL_OPERATION);
                        }
                        let Some(slot) = self.sessions[index].as_mut() else {
                            return self.refuse(status::INVALID_CAPABILITY);
                        };
                        let TcpResource::Client(mut conn) = slot.tcp else {
                            return self.refuse(status::ILLEGAL_OPERATION);
                        };
                        if len > conn.config().max_payload {
                            return self.refuse(status::INVALID_ARGUMENT);
                        }
                        let outcome = self.stack.tcp_send(&mut conn, &buf[..len], self.io_timeout);
                        if let Some(slot) = self.sessions[index].as_mut() {
                            slot.tcp = TcpResource::Client(conn);
                        }
                        match outcome {
                            Ok(_) => {
                                self.stats.sends = self.stats.sends.saturating_add(1);
                                pack_reply(status::OK, 0)
                            }
                            Err(error) => {
                                // Giữ nguyên hành vi cũ của nhánh client: lỗi đường dây ⇒ Closed.
                                if let Some(slot) = self.sessions[index].as_mut() {
                                    slot.state = SessionState::Closed;
                                    slot.tcp_closed = true;
                                }
                                self.refuse(stack_status(error))
                            }
                        }
                    }
                    TcpResource::Server(server_slot) => {
                        // Server-side: `ServerConn::send` quyết định theo trạng thái (kể cả
                        // `CloseWait` sau FIN của peer) — không chặn bởi `SessionState`.
                        let (peer_ip, peer_mac) = match self.sessions[index].as_ref() {
                            Some(slot) => (slot.peer_ip, slot.peer_mac),
                            None => return self.refuse(status::INVALID_CAPABILITY),
                        };
                        let Some(conn) = self.tcp.conn_mut(server_slot) else {
                            return self.refuse(status::ILLEGAL_OPERATION);
                        };
                        if len > conn.max_payload() {
                            return self.refuse(status::INVALID_ARGUMENT);
                        }
                        let outcome: Result<(), u32> = match conn.send(&buf[..len]) {
                            Ok(header) => match self.stack.send_tcp_header(
                                peer_ip,
                                peer_mac,
                                &header,
                                &buf[..len],
                            ) {
                                Ok(()) => Ok(()),
                                Err(error) => Err(stack_status(error)),
                            },
                            Err(error) => Err(tcp_status(error)),
                        };
                        match outcome {
                            Ok(()) => {
                                self.stats.sends = self.stats.sends.saturating_add(1);
                                pack_reply(status::OK, 0)
                            }
                            Err(code) => self.refuse(code),
                        }
                    }
                    _ => self.refuse(status::ILLEGAL_OPERATION),
                }
            }
            _ => self.refuse(status::INVALID_ARGUMENT),
        }
    }

    /// `recv`: ICMP chờ reply của echo vừa gửi / TCP nhận tối đa `len` byte vào `buf`.
    ///
    /// Với kết nối server-side (`KT-844b`) đọc là **non-blocking** trên đệm của `ServerConn`:
    /// `n > 0` ⇒ `OK | (n << 8)`; `n == 0 && is_eof()` ⇒ phiên `Closed`, `OK | 0`;
    /// `n == 0 && !eof` ⇒ `OK | 0` nhưng phiên vẫn `Connected` (chưa có byte). Đọc làm mở lại
    /// cửa sổ nhận ⇒ gửi `window_update()` để peer biết có thể gửi tiếp.
    fn recv(&mut self, client: u64, handle: u32, len: u32, buf: &mut [u8]) -> u32 {
        let Some(index) = self.find(client, handle) else {
            return self.refuse(status::INVALID_CAPABILITY);
        };
        let Some(session) = self.sessions[index].as_ref() else {
            return self.refuse(status::INVALID_CAPABILITY);
        };
        let len = len as usize;
        if len > buf.len() {
            return self.refuse(status::INVALID_ARGUMENT);
        }
        let proto = session.proto;
        match proto {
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
                let seq = session.icmp_seq;
                match self.stack.icmp_recv(
                    pair,
                    seq,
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
            PROTO_TCP => match session.tcp {
                TcpResource::Client(_) => {
                    // Nhánh client giữ nguyên hành vi cũ (blocking có trần `io_timeout`).
                    let Some(slot) = self.sessions[index].as_mut() else {
                        return self.refuse(status::INVALID_CAPABILITY);
                    };
                    let TcpResource::Client(mut conn) = slot.tcp else {
                        return self.refuse(status::ILLEGAL_OPERATION);
                    };
                    let outcome = self
                        .stack
                        .tcp_recv(&mut conn, &mut buf[..len], self.io_timeout);
                    if let Some(slot) = self.sessions[index].as_mut() {
                        slot.tcp = TcpResource::Client(conn);
                    }
                    match outcome {
                        Ok(0) => {
                            if let Some(slot) = self.sessions[index].as_mut() {
                                slot.state = SessionState::Closed;
                                slot.tcp_closed = true;
                            }
                            self.stats.recvs = self.stats.recvs.saturating_add(1);
                            pack_reply(status::OK, 0)
                        }
                        Ok(got) => {
                            self.stats.recvs = self.stats.recvs.saturating_add(1);
                            pack_reply(status::OK, got as u32)
                        }
                        Err(error) => {
                            if let Some(slot) = self.sessions[index].as_mut() {
                                slot.state = SessionState::Closed;
                                slot.tcp_closed = true;
                            }
                            self.refuse(stack_status(error))
                        }
                    }
                }
                TcpResource::Server(server_slot) => {
                    // Kết nối server-side: đọc đệm `ServerConn` (non-blocking).
                    let (peer_ip, peer_mac) = match self.sessions[index].as_ref() {
                        Some(slot) => (slot.peer_ip, slot.peer_mac),
                        None => return self.refuse(status::INVALID_CAPABILITY),
                    };
                    let mut window_update: Option<TcpHeader> = None;
                    let (got, closed) = {
                        let Some(conn) = self.tcp.conn_mut(server_slot) else {
                            return self.refuse(status::ILLEGAL_OPERATION);
                        };
                        let before = conn.advertised_window();
                        let got = conn.recv(&mut buf[..len]);
                        let eof = conn.is_eof();
                        let closed = eof || conn.reset() || conn.state() == ServerState::Closed;
                        if got > 0 && conn.advertised_window() > before {
                            // Đọc giải phóng đệm ⇒ quảng bá lại cửa sổ cho peer gửi tiếp.
                            window_update = Some(conn.window_update());
                        }
                        (got, closed)
                    };
                    if closed {
                        if let Some(slot) = self.sessions[index].as_mut() {
                            slot.state = SessionState::Closed;
                            slot.tcp_closed = true;
                        }
                    }
                    if let Some(header) = window_update {
                        let _ = self.stack.send_tcp_header(peer_ip, peer_mac, &header, &[]);
                    }
                    self.stats.recvs = self.stats.recvs.saturating_add(1);
                    if got > 0 {
                        pack_reply(status::OK, got as u32)
                    } else if closed {
                        // `n == 0 && eof` (hoặc RST): phiên đã `Closed` ở trên, trả 0.
                        pack_reply(status::OK, 0)
                    } else {
                        // `n == 0 && !eof`: chưa có byte — không phải lỗi (non-blocking).
                        pack_reply(status::OK, 0)
                    }
                }
                _ => self.refuse(status::ILLEGAL_OPERATION),
            },
            _ => self.refuse(status::INVALID_ARGUMENT),
        }
    }

    /// `poll`: bitmask trạng thái phiên (không quan sát mạng — chỉ trạng thái đã biết).
    fn poll(&mut self, client: u64, handle: u32) -> u32 {
        let Some(index) = self.find(client, handle) else {
            return self.refuse(status::INVALID_CAPABILITY);
        };
        let Some(session) = self.sessions[index].as_ref() else {
            return self.refuse(status::INVALID_CAPABILITY);
        };
        let mut mask = 0u32;
        match session.state {
            SessionState::Connected => {
                if session.tcp_closed {
                    mask |= POLL_CLOSED;
                } else {
                    match &session.tcp {
                        TcpResource::Server(server_slot) => {
                            if let Some(conn) = self.tcp.conn(*server_slot) {
                                if conn.reset() || conn.state() == ServerState::Closed {
                                    mask |= POLL_CLOSED;
                                } else {
                                    if conn.buffered() > 0 || conn.is_eof() {
                                        mask |= POLL_READABLE;
                                    }
                                    if matches!(
                                        conn.state(),
                                        ServerState::Established | ServerState::CloseWait
                                    ) {
                                        mask |= POLL_WRITABLE;
                                    }
                                }
                            }
                        }
                        _ => mask |= POLL_READABLE | POLL_WRITABLE,
                    }
                }
            }
            SessionState::Listening => {
                if let TcpResource::Listener(slot) = session.tcp {
                    if self
                        .tcp
                        .listener(slot)
                        .is_some_and(|listener| listener.pending() > 0)
                    {
                        mask |= POLL_READABLE;
                    }
                }
            }
            SessionState::Closed => mask |= POLL_CLOSED,
            SessionState::Opened => {}
        }
        if session.proto == PROTO_ICMP && session.icmp_len > 0 {
            mask |= POLL_READABLE;
        }
        self.stats.polls = self.stats.polls.saturating_add(1);
        pack_reply(status::OK, mask)
    }

    /// `close`: đóng TCP (FIN) / drop listener rồi giải phóng ô phiên — `handle` hết hiệu lực ngay.
    fn close(&mut self, client: u64, handle: u32) -> u32 {
        let Some(index) = self.find(client, handle) else {
            return self.refuse(status::INVALID_CAPABILITY);
        };
        let Some(session) = self.sessions[index].take() else {
            return self.refuse(status::INVALID_CAPABILITY);
        };
        let mut result = status::OK;
        if session.proto == PROTO_TCP {
            match session.tcp {
                TcpResource::Client(mut conn) => {
                    if let Err(error) = self.stack.tcp_close(&mut conn, self.io_timeout) {
                        result = stack_status(error);
                    }
                }
                TcpResource::Server(server_slot) => {
                    let Some(mut conn) = self.tcp.take_conn(server_slot) else {
                        result = status::ILLEGAL_OPERATION;
                        self.stats.closed = self.stats.closed.saturating_add(1);
                        return self.refuse(result);
                    };
                    // Gửi FIN nếu còn gửi được (Established/CloseWait); đã đóng ⇒ không gửi lại.
                    if matches!(
                        conn.state(),
                        ServerState::Established | ServerState::CloseWait
                    ) {
                        match conn.close() {
                            Ok(header) => {
                                if let Err(error) = self.stack.send_tcp_header(
                                    session.peer_ip,
                                    session.peer_mac,
                                    &header,
                                    &[],
                                ) {
                                    result = stack_status(error);
                                }
                            }
                            Err(error) => result = tcp_status(error),
                        }
                    }
                }
                // Listener: drop `TcpServer` — giải phóng cổng + ô listener + hàng chờ ngay.
                TcpResource::Listener(listener_slot) => {
                    self.tcp.remove_listener(listener_slot);
                }
                TcpResource::None => {}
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

    /// **`KT-851`** — kho [`TcpStore`] phải vừa heap 8 KiB (2 trang 4 KiB của `netsrv_qemu`):
    /// mỗi cặp ô lớn + dự phòng ≤ 1 trang (thứ tự cấp trong `TcpStore::new`) và tổng ≤ 2 trang.
    #[test]
    fn kho_tcp_vua_heap_8k() {
        let slot = core::mem::size_of::<TcpSlot>();
        let spare = core::mem::size_of::<Option<ServerConn>>();
        assert!(
            slot + spare <= 4096,
            "một cặp (ô lớn + dự phòng) phải vừa 1 trang 4 KiB: {slot} + {spare}"
        );
        assert!(
            2 * (slot + spare) <= 8192,
            "toàn kho TCP phải vừa heap 8 KiB: 2 × ({slot} + {spare})"
        );
        assert_eq!(MAX_LISTENERS, 2);
        assert_eq!(MAX_SERVER_CONNS, 3);
        assert_eq!(SPARE_CONNS, 2);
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
