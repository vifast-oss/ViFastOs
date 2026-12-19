// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-421b`** (`D2-271`/`D2-275` Q3) — **ngăn xếp mạng** `vifast-net` chạy *trên* driver
//! virtio-net U-mode của `KT-421`.
//!
//! # Vì sao chỉ có một tầng mỏng ở đây
//!
//! Toàn bộ máy trạng thái giao thức **đã** nằm trong `v2/lib/vifast-net` (DHCP/ARP/ICMP/UDP/DNS/
//! TCP — `KT-244`/`KT-335`/`KT-335b`, một nguồn cho cả 3 arch). Crate này **không** viết lại
//! codec, không đọc chép số cổng/`id`/`tran`: nó chỉ
//!
//! * nối **một** đường frame ([`Pump`]) vào hai trait biên [`Link`] + [`Clock`] của `vifast-net`;
//! * giữ **cấu hình lease** (DHCP) và **cache ARP** có biên (một IP ⇒ một MAC, tối đa
//!   [`ARP_CACHE`] ô, không cấp phát);
//! * cung cấp API tầng trên cho `socket.vidl` ([`Stack::bring_up`], [`Stack::ifconfig`],
//!   [`Stack::ping`], UDP/DNS/TCP) và đếm evidence.
//!
//! Nhờ vậy `KT-421c` (nối QEMU thật) **không** phải sửa một dòng logic mạng nào: chỉ cài
//! [`Pump`] cho `Netsrv` (đã cài sẵn — [`impl Pump for Netsrv`]) rồi gọi [`Stack::bring_up`].
//!
//! # Ai cấp thời gian (và vì sao cần [`ClockCell`])
//!
//! `vifast-net` nhận `clock: &C` (`Clock::now(&self)`) **tách** khỏi `link: &mut L` để vòng
//! retransmit của DHCP/TCP có một mốc thời gian chung. Driver của ta lại có đồng hồ cần
//! `&mut` (`SysClock` đọc syscall `ClockRead`). [`DevLink`] giải bài toán đó bằng **một ô
//! `Cell<u64>`**: mỗi lời gọi frame đồng bộ ô này từ `Pump::now`, và khi `recv_frame` hết hạn mà
//! đồng hồ phần cứng **không** nhích (đồng hồ thô, `timeout = 0`), ô được cộng đúng `timeout`
//! để vòng lặp luôn tiến — **không** treo vô hạn (`D2-53` Q11 fail-closed).
//!
//! # Ranh giới an toàn
//!
//! * `#![forbid(unsafe_code)]` ở `lib.rs` — không có `unsafe` để "đọc thẳng" ring/MMIO.
//! * [`Pump`] **không** nhận VA/PA thô: bản sản phẩm là [`Netsrv`] (cap + token do kernel cấp),
//!   bản host là rig `vifast-virtio-u::fake` (không có phần cứng thật).
//! * Mọi lỗi của driver được ánh xạ **một chỗ** ([`link_error`]) sang [`LinkError`] của
//!   `vifast-net`: `Timeout`/`BadFrame` giữ nguyên nghĩa, còn lại là `Io` (fail-closed).

#![forbid(unsafe_code)]

use core::cell::Cell;

use vifast_net::addr::{Ipv4Addr, MacAddr, SubnetMask};
use vifast_net::arp_client::arp_resolve;
use vifast_net::client::{Clock, Link, LinkError, NetPeer, RetryBudget};
use vifast_net::dhcp_client::{dhcp_acquire_with, DhcpLease};
use vifast_net::dns::DnsRetry;
use vifast_net::dns_client::{dns_query_with, DnsAnswer, DNS_MAX_LEN};
use vifast_net::eth::{EthHeader, ETHERTYPE_IPV4, ETH_HEADER_LEN};
use vifast_net::frame::EthernetFrame;
use vifast_net::icmp_client::{icmp_reply_accept, PingStats, ICMP_ECHO_ID, ICMP_PAYLOAD_BYTES};
use vifast_net::ipv4::{Ipv4Header, IPV4_MIN_HEADER_LEN, PROTO_TCP};
use vifast_net::tcp::{TcpHeader, DEFAULT_MSS, TCP_HEADER_LEN};
use vifast_net::tcp_client::{self, ClientConfig, TcpConn};
use vifast_net::udp_client::{self, UdpEcho};

use crate::dev::{Netsrv, NetsrvError, TX_TIMEOUT_NS};
use crate::socket::{Session, TcpResource, TcpStore};

/// Số ô cache ARP (biên cứng, không cấp phát): vượt ⇒ ghi đè vòng tròn ô cũ nhất.
pub const ARP_CACHE: usize = 4;

/// Trần payload một lần ICMP echo ở API tầng trên — cùng trần `icmp_client` (`KT-335b`).
pub const ICMP_MAX_PAYLOAD: usize = 64;

/// Trần thời gian mặc định cho **một** lần gửi frame (ns) — trùng driver `KT-421`.
pub const DEFAULT_TX_TIMEOUT_NS: u64 = TX_TIMEOUT_NS;

/// Cỡ đệm một frame ICMP echo request (Ethernet + IPv4 + ICMP 8 B + payload tối đa).
pub const ICMP_FRAME_BYTES: usize = ETH_HEADER_LEN + IPV4_MIN_HEADER_LEN + 8 + ICMP_MAX_PAYLOAD;

/// Cỡ một frame TCP tối đa (Ethernet + IPv4 + TCP + MSS) — đệm của demux/encode server-side.
pub const TCP_FRAME_BYTES: usize =
    ETH_HEADER_LEN + IPV4_MIN_HEADER_LEN + TCP_HEADER_LEN + DEFAULT_MSS;

/// Số frame RX tối đa một lượt [`Stack::poll_tcp`] (công bằng với vòng IPC của `netsrv`).
pub const POLL_FRAMES: usize = 8;

// ---------------------------------------------------------------------------------------------
// Đường frame — một trait, hai bản cài (sản phẩm: `Netsrv`; host: rig `fake`)
// ---------------------------------------------------------------------------------------------

/// Một đường frame Ethernet của driver: gửi/nhận **một** frame + đọc đồng hồ + MAC.
///
/// Đây là **toàn bộ** bề mặt mà ngăn xếp cần từ driver — nhờ vậy host test chạy đúng chuỗi
/// `vifast-net` trên `FakeBus`/`FakeDma` mà không cần phần cứng (`KT-421` đã kiểm driver riêng).
pub trait Pump {
    /// Gửi một frame Ethernet hoàn chỉnh.
    fn send_frame(&mut self, frame: &[u8]) -> Result<(), LinkError>;
    /// Nhận một frame, chờ tối đa `timeout` (cùng đơn vị với [`Pump::now`]); `None` = hết hạn.
    fn recv_frame(&mut self, out: &mut [u8], timeout: u64) -> Option<usize>;
    /// Đồng hồ đơn điệu của driver (ns trên ảnh sản phẩm).
    fn now(&mut self) -> u64;
    /// MAC đã đàm phán với thiết bị (6 byte).
    fn mac(&self) -> [u8; 6];
}

/// Ánh xạ lỗi driver → [`LinkError`] của `vifast-net`, **một chỗ duy nhất**.
///
/// `Timeout`/`BadFrame` giữ nguyên nghĩa (vòng retry của DHCP/TCP phân biệt chúng); mọi lỗi
/// cấu hình/DMA/ABI còn lại là `Io` — fail-closed, không đoán đường "gần đúng".
pub const fn link_error(error: NetsrvError) -> LinkError {
    match error {
        NetsrvError::Timeout => LinkError::Timeout,
        NetsrvError::BadFrame => LinkError::BadFrame,
        _ => LinkError::Io,
    }
}

impl Pump for Netsrv {
    fn send_frame(&mut self, frame: &[u8]) -> Result<(), LinkError> {
        // Gọi **method gốc** (2 tham số) — tên trùng method trait nhưng khác arity.
        Netsrv::send_frame(self, frame, TX_TIMEOUT_NS).map_err(link_error)
    }

    fn recv_frame(&mut self, out: &mut [u8], timeout: u64) -> Option<usize> {
        Netsrv::recv_frame_wait(self, out, timeout)
    }

    fn now(&mut self) -> u64 {
        Netsrv::now(self)
    }

    fn mac(&self) -> [u8; 6] {
        Netsrv::mac(self)
    }
}

// ---------------------------------------------------------------------------------------------
// Đồng hồ dùng chung giữa `Link` và `Clock` của `vifast-net`
// ---------------------------------------------------------------------------------------------

/// Ô thời gian `Cell<u64>` — cài [`Clock`] (`&self`) trên đồng hồ `&mut` của driver.
#[derive(Debug)]
pub struct ClockCell {
    t: Cell<u64>,
}

impl ClockCell {
    /// Ô thời gian bắt đầu từ 0.
    pub const fn new() -> Self {
        Self { t: Cell::new(0) }
    }

    /// Giá trị hiện tại.
    pub fn get(&self) -> u64 {
        self.t.get()
    }

    /// Ghi giá trị mới (chỉ tiến; lùi là bất thường của đồng hồ ⇒ giữ mốc cũ).
    pub fn set(&self, value: u64) {
        if value > self.t.get() {
            self.t.set(value);
        }
    }
}

impl Default for ClockCell {
    fn default() -> Self {
        Self::new()
    }
}

impl Clock for ClockCell {
    fn now(&self) -> u64 {
        self.t.get()
    }
}

/// Cầu `Link` + `Clock` trên một [`Pump`]: đồng bộ [`ClockCell`] trước/sau mỗi lời gọi frame.
pub struct DevLink<'a, P: Pump> {
    pump: &'a mut P,
    clock: &'a ClockCell,
}

impl<'a, P: Pump> DevLink<'a, P> {
    /// Đồng bộ ô thời gian từ đồng hồ của driver (gọi trước **và** sau mỗi lời gọi frame).
    fn sync(&mut self) {
        let now = self.pump.now();
        self.clock.set(now);
    }
}

impl<P: Pump> Link for DevLink<'_, P> {
    fn send_frame(&mut self, frame: &[u8]) -> Result<(), LinkError> {
        self.sync();
        let result = self.pump.send_frame(frame);
        self.sync();
        result
    }

    fn recv_frame(&mut self, out: &mut [u8], timeout: u64) -> Option<usize> {
        self.sync();
        let before = self.clock.get();
        let result = self.pump.recv_frame(out, timeout);
        self.sync();
        if result.is_none() && self.clock.get() == before {
            // Đồng hồ phần cứng **không** nhích trong hạn này (đồng hồ thô/`timeout = 0`):
            // cộng đúng `timeout` để mọi vòng `deadline` hữu hạn vẫn hết hạn (không treo).
            let step = if timeout == 0 { 1 } else { timeout };
            self.clock.set(before.saturating_add(step));
        }
        result
    }
}

// ---------------------------------------------------------------------------------------------
// Cấu hình sau DHCP (`ifconfig`)
// ---------------------------------------------------------------------------------------------

/// Kết quả `ifconfig`: lease DHCP + MAC + mặt nạ dạng tiền tố.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IfConfig {
    /// MAC đàm phán với thiết bị.
    pub mac: MacAddr,
    /// IP được cấp.
    pub ip: Ipv4Addr,
    /// Mặt nạ mạng (dạng địa chỉ).
    pub mask: Ipv4Addr,
    /// Tiền tố `/n` của mặt nạ (`0` nếu mặt nạ không liên tục — fail-closed khi dùng `same_subnet`).
    pub prefix: u8,
    /// Gateway mặc định.
    pub gw: Ipv4Addr,
    /// DNS server.
    pub dns: Ipv4Addr,
    /// DHCP server.
    pub server: Ipv4Addr,
    /// Thời hạn lease (giây).
    pub lease_secs: u32,
    /// Số lần gửi (DISCOVER+REQUEST) đã dùng — evidence.
    pub attempts: u32,
}

impl IfConfig {
    /// Dựng từ lease; mặt nạ không liên tục ⇒ `prefix = 0` (không đoán tiền tố).
    fn from_lease(mac: MacAddr, lease: DhcpLease) -> Self {
        let prefix = match SubnetMask::from_addr(lease.mask) {
            Some(mask) => mask.prefix(),
            None => 0,
        };
        Self {
            mac,
            ip: lease.ip,
            mask: lease.mask,
            prefix,
            gw: lease.gw,
            dns: lease.dns,
            server: lease.server,
            lease_secs: lease.lease_secs,
            attempts: lease.attempts,
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Lỗi
// ---------------------------------------------------------------------------------------------

/// Lỗi của ngăn xếp: **mỗi biến thể là một kết luận**, không có "lỗi khác".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StackError {
    /// Chưa `bring_up` (chưa có lease) — mọi bước cần IP/MAC của ta đều dừng ở đây.
    NotConfigured,
    /// Thiết bị trả MAC toàn 0/broadcast — không phải MAC unicast dùng được.
    NoMac,
    /// Lease không có DNS server (hoặc DNS = `0.0.0.0`) — không có resolver để hỏi.
    NoResolver,
    /// Tên DNS rỗng/quá dài — từ chối **trước** khi gửi (không đoán).
    BadName,
    /// Lỗi của `vifast-net` (giữ nguyên biến thể `Timeout`/`BadFrame`/`Io`).
    Link(LinkError),
}

impl StackError {
    /// Tên để in evidence (`D2-102`: in tên, không in số trần).
    pub const fn name(self) -> &'static str {
        match self {
            StackError::NotConfigured => "NotConfigured",
            StackError::NoMac => "NoMac",
            StackError::NoResolver => "NoResolver",
            StackError::BadName => "BadName",
            StackError::Link(LinkError::Timeout) => "Timeout",
            StackError::Link(LinkError::BadFrame) => "BadFrame",
            StackError::Link(LinkError::Io) => "Io",
        }
    }
}

impl From<LinkError> for StackError {
    fn from(error: LinkError) -> Self {
        StackError::Link(error)
    }
}

// ---------------------------------------------------------------------------------------------
// Tham số các bước mạng
// ---------------------------------------------------------------------------------------------

/// Tham số một lần UDP echo (hai cổng + hai trần thời gian).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UdpParams {
    /// IP đích.
    pub dst_ip: Ipv4Addr,
    /// Cổng đích (vd `udp_client::UDP_ECHO_PORT` của gói tự kiểm).
    pub dst_port: u16,
    /// Cổng nguồn của ta.
    pub src_port: u16,
    /// Trần **cả bước** (gửi + chờ) — cùng đơn vị [`Pump::now`].
    pub timeout: u64,
    /// Trần ARP resolve MAC đích.
    pub arp_timeout: u64,
}

/// Tham số một truy vấn DNS `A`.
#[derive(Clone, Copy, Debug)]
pub struct DnsParams<'a> {
    /// Tên cần hỏi (ASCII, ≤ 255 byte theo RFC 1035; codec kiểm lại).
    pub name: &'a [u8],
    /// `id` truy vấn (16 bit).
    pub id: u16,
    /// `Some(ip)` ⇒ chế độ **chặt** (đòi bản ghi `A` đúng `ip`); `None` ⇒ chế độ "đọc được".
    pub expect_a: Option<Ipv4Addr>,
    /// Ba trần của `vifast-net` (tổng/lần/số lần).
    pub budget: RetryBudget,
    /// Trần ARP resolve MAC của DNS server.
    pub arp_timeout: u64,
}

/// Tham số một kết nối TCP client (đích + định danh phía ta + ba trần).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TcpParams {
    /// IP đích.
    pub dst_ip: Ipv4Addr,
    /// Cổng đích.
    pub dst_port: u16,
    /// Cổng nguồn của ta (chưa có RNG ⇒ caller chọn số tất định).
    pub client_port: u16,
    /// `ISS` của ta (tất định — chưa có RNG).
    pub iss: u32,
    /// Cửa sổ nhận quảng bá.
    pub rcv_window: u16,
    /// MSS một segment.
    pub max_payload: usize,
    /// Khoảng retransmit (cùng đơn vị [`Pump::now`]).
    pub retransmit: u64,
    /// Trần một bước (connect/gửi/nhận/đóng) — cùng đơn vị [`Pump::now`].
    pub timeout: u64,
    /// Trần ARP resolve MAC đích.
    pub arp_timeout: u64,
}

/// Kết quả `ping`: hai đầu + số đo của `icmp_client`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PingReport {
    /// IP đích.
    pub peer_ip: Ipv4Addr,
    /// MAC đích (đã ARP resolve).
    pub peer_mac: MacAddr,
    /// Số đo `ping_with` (sent/received/rtt/filter — **đọc từ codec**, không hằng).
    pub stats: PingStats,
}

/// Bộ đếm evidence của ngăn xếp — mọi số **tăng thật** theo lời gọi, không hằng của bài test.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StackStats {
    /// Số lần DHCP lấy lease thành công.
    pub dhcp_leases: u32,
    /// Số lần ARP **gửi** request (cache miss).
    pub arp_queries: u32,
    /// Số lần ARP **trúng cache**.
    pub arp_hits: u32,
    /// Số lần `ping` thành công.
    pub pings: u32,
    /// Số lần UDP echo thành công.
    pub udp_echos: u32,
    /// Số truy vấn DNS thành công.
    pub dns_queries: u32,
    /// Số kết nối TCP mở thành công.
    pub tcp_connects: u32,
    /// Số segment TCP đã gửi thành công.
    pub tcp_sends: u32,
    /// Số lần nhận dữ liệu TCP thành công.
    pub tcp_recvs: u32,
    /// Số lần đóng TCP thành công.
    pub tcp_closes: u32,
}

// ---------------------------------------------------------------------------------------------
// Ngăn xếp
// ---------------------------------------------------------------------------------------------

/// Một ô cache ARP.
#[derive(Clone, Copy)]
struct ArpSlot {
    ip: Ipv4Addr,
    mac: MacAddr,
    used: bool,
}

impl ArpSlot {
    const EMPTY: ArpSlot = ArpSlot {
        ip: Ipv4Addr::UNSPECIFIED,
        mac: MacAddr::ZERO,
        used: false,
    };
}

/// Ngăn xếp mạng đầy đủ trên **một** đường frame: lease DHCP + cache ARP + DHCP/ARP/ICMP/UDP/
/// DNS/TCP của `vifast-net`.
///
/// `P` là [`Pump`] (sản phẩm: [`Netsrv`]; host test: rig virtio giả) — ngăn xếp **không** biết
/// gì về PCI/MMIO/DMA, đúng ranh giới `KT-421` (driver) / `KT-421b` (stack).
pub struct Stack<P: Pump> {
    pump: P,
    clock: ClockCell,
    cfg: Option<IfConfig>,
    arp: [ArpSlot; ARP_CACHE],
    arp_next: usize,
    tx_timeout: u64,
    stats: StackStats,
}

impl<P: Pump> Stack<P> {
    /// Ngăn xếp trên một đường frame, trần gửi mặc định [`DEFAULT_TX_TIMEOUT_NS`].
    pub fn new(pump: P) -> Self {
        Self::with_tx_timeout(pump, DEFAULT_TX_TIMEOUT_NS)
    }

    /// Ngăn xếp với trần gửi tuỳ chọn (host test dùng đơn vị thời gian giả).
    pub fn with_tx_timeout(pump: P, tx_timeout: u64) -> Self {
        Self {
            pump,
            clock: ClockCell::new(),
            cfg: None,
            arp: [ArpSlot::EMPTY; ARP_CACHE],
            arp_next: 0,
            tx_timeout,
            stats: StackStats::default(),
        }
    }

    /// Đường frame bên dưới.
    pub fn pump(&self) -> &P {
        &self.pump
    }

    /// Đường frame bên dưới (mutable — dùng để bơm/nhận frame ngoài luồng ở host test).
    pub fn pump_mut(&mut self) -> &mut P {
        &mut self.pump
    }

    /// Trần gửi frame.
    pub fn tx_timeout(&self) -> u64 {
        self.tx_timeout
    }

    /// **`KT-852`** — đồng hồ của ngăn xếp (cùng đơn vị với `Pump::now`, ns trên ảnh sản phẩm);
    /// được `DevLink` đồng bộ mỗi lượt frame. Dùng cho ngân sách thời gian của từ chối `503`.
    pub fn now(&self) -> u64 {
        self.clock.get()
    }

    /// Bộ đếm evidence.
    pub fn stats(&self) -> StackStats {
        self.stats
    }

    /// `true` ⇔ đã có lease (đã `bring_up`).
    pub fn is_up(&self) -> bool {
        self.cfg.is_some()
    }

    /// Chạy **một** lượt frame trên hai trait biên của `vifast-net` (đồng bộ [`ClockCell`]).
    fn with_link<R>(&mut self, f: impl FnOnce(&ClockCell, &mut DevLink<'_, P>) -> R) -> R {
        let Self { pump, clock, .. } = self;
        let clock: &ClockCell = clock;
        let mut link = DevLink { pump, clock };
        f(clock, &mut link)
    }

    // -----------------------------------------------------------------------------------------
    // DHCP — `ifconfig`
    // -----------------------------------------------------------------------------------------

    /// `ifconfig`: chạy DHCP client (DISCOVER/OFFER/REQUEST/ACK) với `xid` (do caller chọn —
    /// chưa có RNG) và ba trần `budget`; lưu lease và trả [`IfConfig`].
    ///
    /// `Err(Link(Timeout))` khi không có OFFER/ACK trong ngân sách (ca âm: **không** cấu hình
    /// nửa vời — `cfg` giữ nguyên `None`/lease cũ, không đoán IP).
    pub fn bring_up(&mut self, xid: u32, budget: RetryBudget) -> Result<IfConfig, StackError> {
        let mac = MacAddr::new(self.pump.mac());
        if mac.is_zero() || mac.is_broadcast() {
            return Err(StackError::NoMac);
        }
        let lease = self
            .with_link(|clock, link| dhcp_acquire_with(clock, link, mac, xid, budget))
            .map_err(StackError::Link)?;
        let cfg = IfConfig::from_lease(mac, lease);
        self.cfg = Some(cfg);
        self.stats.dhcp_leases = self.stats.dhcp_leases.saturating_add(1);
        Ok(cfg)
    }

    /// `ifconfig`: lease hiện tại (`Err(NotConfigured)` nếu chưa `bring_up`).
    pub fn ifconfig(&self) -> Result<IfConfig, StackError> {
        self.cfg.ok_or(StackError::NotConfigured)
    }

    // -----------------------------------------------------------------------------------------
    // ARP
    // -----------------------------------------------------------------------------------------

    fn cache_get(&self, ip: Ipv4Addr) -> Option<MacAddr> {
        for slot in &self.arp {
            if slot.used && slot.ip == ip {
                return Some(slot.mac);
            }
        }
        None
    }

    fn cache_put(&mut self, ip: Ipv4Addr, mac: MacAddr) {
        for slot in &mut self.arp {
            if slot.used && slot.ip == ip {
                slot.mac = mac;
                return;
            }
        }
        let index = self.arp_next % ARP_CACHE;
        self.arp[index] = ArpSlot {
            ip,
            mac,
            used: true,
        };
        self.arp_next = self.arp_next.wrapping_add(1);
    }

    /// Resolve MAC của `ip`: trúng cache ⇒ trả ngay; trượt ⇒ **một** ARP request (fail-closed:
    /// không reply ⇒ `Link(Timeout)`).
    pub fn resolve(&mut self, ip: Ipv4Addr, timeout: u64) -> Result<MacAddr, StackError> {
        let cfg = self.cfg.ok_or(StackError::NotConfigured)?;
        if let Some(mac) = self.cache_get(ip) {
            self.stats.arp_hits = self.stats.arp_hits.saturating_add(1);
            return Ok(mac);
        }
        self.stats.arp_queries = self.stats.arp_queries.saturating_add(1);
        let mac = self
            .with_link(|clock, link| arp_resolve(clock, link, cfg.ip, cfg.mac, ip, timeout))
            .map_err(StackError::Link)?;
        self.cache_put(ip, mac);
        Ok(mac)
    }

    // -----------------------------------------------------------------------------------------
    // ICMP — `ping`
    // -----------------------------------------------------------------------------------------

    /// `ping ip`: resolve MAC (ARP) rồi `icmp_client::ping_with` với ba trần `budget`.
    pub fn ping(
        &mut self,
        ip: Ipv4Addr,
        count: u32,
        budget: RetryBudget,
        arp_timeout: u64,
    ) -> Result<PingReport, StackError> {
        let cfg = self.cfg.ok_or(StackError::NotConfigured)?;
        let mac = self.resolve(ip, arp_timeout)?;
        let peer = NetPeer::new(cfg.ip, cfg.mac, ip, mac);
        let stats = self
            .with_link(|clock, link| {
                vifast_net::icmp_client::ping_with(clock, link, peer, count, budget)
            })
            .map_err(StackError::Link)?;
        self.stats.pings = self.stats.pings.saturating_add(1);
        Ok(PingReport {
            peer_ip: ip,
            peer_mac: mac,
            stats,
        })
    }

    /// Gửi **một** ICMP echo request với payload của caller (≤ [`ICMP_MAX_PAYLOAD`]).
    ///
    /// Tách khỏi [`Stack::icmp_recv`] để `socket.vidl` (proto 0) có đúng ngữ nghĩa
    /// `send`/`recv`; codec/checksum vẫn của `vifast-net` (`icmp_client`).
    pub fn icmp_send(
        &mut self,
        ip: Ipv4Addr,
        seq: u16,
        payload: &[u8],
        arp_timeout: u64,
    ) -> Result<SockAddrPair, StackError> {
        if payload.len() > ICMP_MAX_PAYLOAD {
            return Err(StackError::Link(LinkError::BadFrame));
        }
        let cfg = self.cfg.ok_or(StackError::NotConfigured)?;
        let mac = self.resolve(ip, arp_timeout)?;
        let mut frame = [0u8; ICMP_FRAME_BYTES];
        let len = vifast_net::icmp_client::icmp_echo_frame(
            cfg.ip,
            cfg.mac,
            ip,
            mac,
            ICMP_ECHO_ID,
            seq,
            payload,
            &mut frame,
        )
        .ok_or(StackError::Link(LinkError::BadFrame))?;
        self.with_link(|_, link| link.send_frame(&frame[..len]))
            .map_err(StackError::Link)?;
        Ok(SockAddrPair { ip, mac })
    }

    /// Chờ **một** echo reply khớp `(seq, payload)` trong `timeout`; trả số byte payload nhận lại
    /// và copy vào `out` (không nhận "gần đúng": `icmp_reply_accept` kiểm cả `id`/`seq`/payload).
    pub fn icmp_recv(
        &mut self,
        peer: SockAddrPair,
        seq: u16,
        payload: &[u8],
        out: &mut [u8],
        timeout: u64,
    ) -> Result<usize, StackError> {
        let cfg = self.cfg.ok_or(StackError::NotConfigured)?;
        let net_peer = NetPeer::new(cfg.ip, cfg.mac, peer.ip, peer.mac);
        let deadline = self.clock.get().wrapping_add(timeout);
        let mut frame = [0u8; 1514];
        loop {
            let now = self.clock.get();
            if vifast_net::tcp_client::past_deadline(now, deadline) {
                return Err(StackError::Link(LinkError::Timeout));
            }
            let remaining = deadline.wrapping_sub(now);
            let Some(got) = self.with_link(|_, link| link.recv_frame(&mut frame, remaining)) else {
                continue;
            };
            if !icmp_reply_accept(&frame[..got], net_peer, ICMP_ECHO_ID, seq, payload) {
                continue;
            }
            let n = payload.len().min(out.len());
            out[..n].copy_from_slice(&payload[..n]);
            return Ok(n);
        }
    }

    // -----------------------------------------------------------------------------------------
    // UDP
    // -----------------------------------------------------------------------------------------

    /// Gửi payload UDP và chờ **đúng** payload đó quay lại (echo) — `udp_client::echo`.
    pub fn udp_echo(&mut self, params: UdpParams, payload: &[u8]) -> Result<UdpEcho, StackError> {
        let cfg = self.cfg.ok_or(StackError::NotConfigured)?;
        let mac = self.resolve(params.dst_ip, params.arp_timeout)?;
        let echo = self
            .with_link(|clock, link| {
                udp_client::echo(
                    clock,
                    link,
                    cfg.ip,
                    cfg.mac,
                    params.dst_ip,
                    mac,
                    params.src_port,
                    params.dst_port,
                    payload,
                    params.timeout,
                )
            })
            .map_err(StackError::Link)?;
        self.stats.udp_echos = self.stats.udp_echos.saturating_add(1);
        Ok(echo)
    }

    // -----------------------------------------------------------------------------------------
    // DNS
    // -----------------------------------------------------------------------------------------

    /// Hỏi bản ghi `A` của `params.name` qua DNS server trong lease (`ifconfig.dns`).
    ///
    /// `expect_a = Some(ip)` ⇒ chế độ chặt (đúng `ip`); `None` ⇒ chế độ "đọc được" của
    /// `vifast-net` (reply NXDOMAIN/NODATA vẫn đọc được, `a = None`).
    pub fn dns_lookup(&mut self, params: DnsParams<'_>) -> Result<DnsAnswer, StackError> {
        let cfg = self.cfg.ok_or(StackError::NotConfigured)?;
        if cfg.dns.is_unspecified() || cfg.dns.is_broadcast() {
            return Err(StackError::NoResolver);
        }
        if params.name.is_empty() {
            return Err(StackError::BadName);
        }
        let mac = self.resolve(cfg.dns, params.arp_timeout)?;
        let peer = NetPeer::new(cfg.ip, cfg.mac, cfg.dns, mac);
        let mut reply = [0u8; DNS_MAX_LEN];
        let mut retry = DnsRetry::new();
        let answer = self
            .with_link(|clock, link| {
                dns_query_with(
                    clock,
                    link,
                    peer,
                    params.id,
                    params.name,
                    params.expect_a,
                    params.budget,
                    &mut reply,
                    &mut retry,
                )
            })
            .map_err(StackError::Link)?;
        self.stats.dns_queries = self.stats.dns_queries.saturating_add(1);
        Ok(answer)
    }

    // -----------------------------------------------------------------------------------------
    // TCP
    // -----------------------------------------------------------------------------------------

    /// Bắt tay TCP tới `params.dst_ip:params.dst_port` (SYN/SYN+ACK/ACK) — `tcp_client::connect`.
    pub fn tcp_connect(&mut self, params: TcpParams) -> Result<TcpConn, StackError> {
        let cfg = self.cfg.ok_or(StackError::NotConfigured)?;
        if params.dst_port == 0 || params.client_port == 0 {
            return Err(StackError::Link(LinkError::BadFrame));
        }
        let dst_mac = self.resolve(params.dst_ip, params.arp_timeout)?;
        let client = ClientConfig {
            our_ip: cfg.ip,
            our_mac: cfg.mac,
            dst_ip: params.dst_ip,
            dst_mac,
            dst_port: params.dst_port,
            client_port: params.client_port,
            iss: params.iss,
            rcv_window: params.rcv_window,
            max_payload: params.max_payload,
            retransmit: params.retransmit,
        };
        let conn = self
            .with_link(|clock, link| tcp_client::connect(clock, link, &client, params.timeout))
            .map_err(StackError::Link)?;
        self.stats.tcp_connects = self.stats.tcp_connects.saturating_add(1);
        Ok(conn)
    }

    /// Gửi `payload` trên kết nối (chờ ACK bao hết) — `tcp_client::send`.
    pub fn tcp_send(
        &mut self,
        conn: &mut TcpConn,
        payload: &[u8],
        timeout: u64,
    ) -> Result<usize, StackError> {
        let n = self
            .with_link(|clock, link| tcp_client::send(clock, link, conn, payload, timeout))
            .map_err(StackError::Link)?;
        self.stats.tcp_sends = self.stats.tcp_sends.saturating_add(1);
        Ok(n)
    }

    /// Nhận tối đa `out.len()` byte — `tcp_client::recv`; `0` = peer đã đóng (FIN).
    pub fn tcp_recv(
        &mut self,
        conn: &mut TcpConn,
        out: &mut [u8],
        timeout: u64,
    ) -> Result<usize, StackError> {
        let n = self
            .with_link(|clock, link| tcp_client::recv(clock, link, conn, out, timeout))
            .map_err(StackError::Link)?;
        self.stats.tcp_recvs = self.stats.tcp_recvs.saturating_add(1);
        Ok(n)
    }

    /// Đóng kết nối (FIN + chờ ACK) — `tcp_client::close`; kết nối đã đóng ⇒ `Ok(())`.
    pub fn tcp_close(&mut self, conn: &mut TcpConn, timeout: u64) -> Result<(), StackError> {
        self.with_link(|clock, link| tcp_client::close(clock, link, conn, timeout))
            .map_err(StackError::Link)?;
        self.stats.tcp_closes = self.stats.tcp_closes.saturating_add(1);
        Ok(())
    }

    // -----------------------------------------------------------------------------------------
    // TCP server-side (`KT-844b`) — demux + encode frame trả lời
    // -----------------------------------------------------------------------------------------

    /// MAC đã biết của `ip` (cache ARP; `None` nếu chưa resolve).
    pub fn mac_for(&self, ip: Ipv4Addr) -> Option<MacAddr> {
        self.cache_get(ip)
    }

    /// **Demux một lượt** frame TCP tới cho bảng phiên `sessions` + kho TCP `tcp`
    /// ([`TcpStore`], `KT-851`: nhiều listener cùng lúc) (`KT-844b`).
    ///
    /// * Dọn `SynReceived` quá hạn + phát `SYN+ACK`/`FIN` gửi lại theo RTO (`poll_timers`) của
    ///   **mọi** listener **mỗi lượt** (kể cả khi không có frame) — `KT-844a`/`KT-868`. MAC
    ///   peer lấy từ cache ARP (đã học khi nhận frame); cache trượt ⇒ bỏ lượt gửi này.
    /// * Poll RTO `FIN` của các [`ServerConn`](vifast_net::tcp_server::ServerConn) đã `accept`
    ///   còn trong bảng phiên (tầng trên giữ conn tới khi đóng).
    /// * Nhận tối đa [`POLL_FRAMES`] frame đang chờ (`timeout = 0`, không chờ).
    /// * Với mỗi segment TCP: thử **4-tuple** `(src_ip, src_port, local_port)` tới `ServerConn`
    ///   đã `accept` trước; không khớp ⇒ `TcpServer::on_segment` của listener **đúng cổng đích**
    ///   (mỗi listener một cổng; trùng cổng bị `SocketServer::listen` từ chối `Busy`).
    ///   `ServerResult.actions` được encode thành frame IPv4/Ethernet qua MAC nguồn học từ frame
    ///   tới (ARP cache của [`Stack`]).
    /// * Frame lỗi/không thuộc giao thức hoặc không có phiên nhận bị bỏ **an toàn** (không panic,
    ///   không đổi bảng phiên).
    ///
    /// Trả số frame RX đã nhận ở lượt này.
    pub fn poll_tcp(&mut self, sessions: &mut [Option<Session>], tcp: &mut TcpStore) -> usize {
        let now = self.clock.get();
        // Dọn `SynReceived` quá hạn + RTO gửi lại (SYN+ACK/queued FIN) của mọi listener mỗi
        // vòng (kể cả khi không có frame). MAC peer đã được học vào cache khi nhận SYN/frame.
        tcp.poll_timers(now, |peer_ip, header| {
            if let Some(mac) = self.cache_get(peer_ip) {
                let _ = self.send_tcp_header(peer_ip, mac, &header, &[]);
            }
        });
        // RTO FIN của các kết nối server-side đã accept còn trong bảng phiên.
        for session in sessions.iter_mut() {
            let Some(session) = session.as_mut() else {
                continue;
            };
            let TcpResource::Server(server_slot) = session.tcp else {
                continue;
            };
            let Some(conn) = tcp.conn_mut(server_slot) else {
                continue;
            };
            if let Some(header) = conn.poll_timer(now) {
                let peer_ip = conn.remote_ip();
                let _ = self.send_tcp_header(peer_ip, session.peer_mac, &header, &[]);
            }
        }
        let mut processed = 0usize;
        let mut frame = [0u8; TCP_FRAME_BYTES];
        for _ in 0..POLL_FRAMES {
            let Some(len) = self.with_link(|_, link| link.recv_frame(&mut frame, 0)) else {
                break;
            };
            processed += 1;
            self.route_tcp_frame(&frame[..len], sessions, tcp);
        }
        processed
    }

    /// Định tuyến một frame Ethernet tới đã nhận (demux TCP server-side).
    fn route_tcp_frame(
        &mut self,
        frame: &[u8],
        sessions: &mut [Option<Session>],
        tcp: &mut TcpStore,
    ) {
        let Ok(eth) = EthernetFrame::parse(frame) else {
            return;
        };
        if eth.header.ethertype != ETHERTYPE_IPV4 {
            return;
        }
        let Ok(ip) = Ipv4Header::parse(eth.payload, true) else {
            return;
        };
        let Some(cfg) = self.cfg else {
            return;
        };
        if ip.header.protocol != PROTO_TCP || ip.header.dst != cfg.ip {
            return;
        }
        let Ok(seg) = TcpHeader::parse(ip.header.src, ip.header.dst, ip.payload(), true) else {
            return;
        };
        let src_ip = ip.header.src;
        let peer_mac = eth.header.src;
        let header = seg.header;
        // Học MAC nguồn (cache ARP có biên) để trả lời không cần ARP request mới.
        self.cache_put(src_ip, peer_mac);
        let now = self.clock.get();

        // (1) 4-tuple tới kết nối đã accept trước (kho `servers`, chỉ số từ `Session.tcp`).
        for slot in sessions.iter_mut() {
            let Some(session) = slot.as_mut() else {
                continue;
            };
            let TcpResource::Server(server_slot) = session.tcp else {
                continue;
            };
            let Some(conn) = tcp.conn_mut(server_slot) else {
                continue;
            };
            if conn.remote_ip() == src_ip
                && conn.remote_port() == header.src_port
                && conn.local_port() == header.dst_port
            {
                if let Ok(result) = conn.on_segment(src_ip, &seg) {
                    session.peer_mac = peer_mac;
                    for action in result.actions.iter() {
                        let _ = self.send_tcp_header(src_ip, peer_mac, &action, &[]);
                    }
                }
                return;
            }
        }

        // (2) Không khớp ⇒ listener **đúng cổng đích** (nhiều listener cùng lúc — `KT-851`);
        // không có cổng khớp thì bỏ an toàn.
        let Some(listener) = tcp.listener_for_port_mut(header.dst_port) else {
            return;
        };
        if let Ok(result) = listener.on_segment(now, src_ip, &seg) {
            for action in result.actions.iter() {
                let _ = self.send_tcp_header(src_ip, peer_mac, &action, &[]);
            }
        }
    }

    /// Encode một `TcpHeader` (+ `payload` tuỳ chọn) thành frame IPv4/Ethernet và gửi qua
    /// [`Pump`] (`KT-844b`). Dùng cho `ServerResult.actions`, `ServerConn::send`,
    /// `window_update()` và `FIN` của kết nối server-side.
    pub fn send_tcp_header(
        &mut self,
        peer_ip: Ipv4Addr,
        peer_mac: MacAddr,
        header: &TcpHeader,
        payload: &[u8],
    ) -> Result<(), StackError> {
        let cfg = self.cfg.ok_or(StackError::NotConfigured)?;
        if payload.len() > DEFAULT_MSS {
            return Err(StackError::Link(LinkError::BadFrame));
        }
        let mut tcp = [0u8; TCP_HEADER_LEN + DEFAULT_MSS];
        let tcp_len = header
            .encode(cfg.ip, peer_ip, payload, &mut tcp)
            .map_err(|_| StackError::Link(LinkError::BadFrame))?;
        let mut frame = [0u8; TCP_FRAME_BYTES];
        let ip_len = Ipv4Header::new(PROTO_TCP, cfg.ip, peer_ip, tcp_len)
            .encode(&mut frame[ETH_HEADER_LEN..])
            .map_err(|_| StackError::Link(LinkError::BadFrame))?;
        let tcp_at = ETH_HEADER_LEN + ip_len;
        if tcp_at + tcp_len > frame.len() {
            return Err(StackError::Link(LinkError::BadFrame));
        }
        frame[tcp_at..tcp_at + tcp_len].copy_from_slice(&tcp[..tcp_len]);
        EthHeader::new(peer_mac, cfg.mac, ETHERTYPE_IPV4)
            .encode(&mut frame)
            .map_err(|_| StackError::Link(LinkError::BadFrame))?;
        if !peer_mac.is_zero() {
            self.cache_put(peer_ip, peer_mac);
        }
        self.with_link(|_, link| link.send_frame(&frame[..tcp_at + tcp_len]))
            .map_err(StackError::Link)?;
        Ok(())
    }
}

/// Hai đầu địa chỉ của một bước ICMP (đích đã resolve MAC).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SockAddrPair {
    /// IP đích.
    pub ip: Ipv4Addr,
    /// MAC đích.
    pub mac: MacAddr,
}

const _: () = {
    // Payload một echo phải vừa đệm frame của ngăn xếp (cùng kiểm với `icmp_client`).
    assert!(ICMP_MAX_PAYLOAD >= ICMP_PAYLOAD_BYTES);
    assert!(ICMP_FRAME_BYTES <= vifast_net::client::MAX_FRAME_BYTES);
};
