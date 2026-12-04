// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-421b`** — host e2e của **ngăn xếp** `vifast-net` + server `socket.vidl` + client `ns.vidl`,
//! chạy trên **rig virtio giả** của `vifast-virtio-u::fake` (`NetHook`): mỗi ca bơm/đọc **frame
//! Ethernet thật** qua đúng ring/queue/descriptor của driver `KT-421`, không mock tầng mạng.
//!
//! # Vì sao đây là e2e thật (không phải "unit test giả")
//!
//! Chuỗi chạy trong mỗi ca: `Stack`/`SocketServer` → `vifast_net::*` (DHCP/ARP/ICMP/UDP/DNS/TCP)
//! → [`Rig`] (adapter [`Pump`]) → `vifast_netsrv::dev::{send,recv_wait}` (driver `KT-421`) →
//! `FakeBus`/`FakeDma` (`NetHook`). Frame hai chiều do **chính codec của `vifast-net`** dựng
//! (checksum thật), nên phép kiểm không thể "xanh oan" do mock giao thức.
//!
//! # Danh sách ca (≥ 12 theo DoD `KT-421b`, gồm 6 ca âm bắt buộc)
//!
//! | # | Ca | Loại |
//! |---|---|---|
//! | 1 | DHCP lease → `ifconfig` (IP/gw/mask/DNS/lease) | dương |
//! | 2 | DHCP **timeout** ⇒ lỗi đóng, không cấu hình nửa vời, hồi phục được | **âm** |
//! | 3 | Frame **sai độ dài**/ethertype lạ bị bỏ rồi vẫn lấy lease | **âm** |
//! | 4 | ARP resolve gateway + trúng cache | dương |
//! | 5 | ARP **không trả** ⇒ `Timeout` (fail-closed) | **âm** |
//! | 6 | ICMP `ping` (echo reply khớp id/seq/payload) | dương |
//! | 7 | `ping` khi ARP **không trả** | **âm** |
//! | 8 | UDP echo (gương UDP) | dương |
//! | 9 | DNS query `A` (`localhost` → `127.0.0.1`) | dương |
//! | 10 | TCP bắt tay/gửi/nhận/đóng | dương |
//! | 11 | TCP **RST** ⇒ `Io` | **âm** |
//! | 12 | `socket.vidl` proto ICMP: `open/connect/send/recv/poll/close` | dương |
//! | 13 | `socket.vidl` proto TCP: 6 method | dương |
//! | 14 | `socket.vidl` **chưa OPEN**/arity sai/thiếu cap ⇒ mã lỗi | **âm** |
//! | 15 | `socket.vidl` bảng phiên **đầy** ⇒ `Busy` (14) | **âm** |
//! | 16 | `namesrv`: đăng ký/tra cứu/gỡ tên qua `ns.vidl` + `ns_ep = 28` | dương |
//! | 17 | `namesrv` **trùng tên** ⇒ `SlotOccupied` (7), không đè cap | **âm** |
//! | 18 | In số ca **từ nguồn test** (`include_str!`) + danh sách ca | evidence |
//! | 19 | `socket.vidl` **hai caller** cùng lúc (badge 7 + 8, hai phiên sống song song) | dương |
//!
//! `unwrap`/`expect` **được phép trong test** (ràng buộc "0 `unwrap`" chỉ áp mã sản phẩm).

use vifast_idl::ns;
use vifast_idl::socket;
use vifast_namesrv::NameService;
use vifast_net::addr::{Ipv4Addr, MacAddr};
use vifast_net::arp::ArpPacket;
use vifast_net::client::{udp_frame, LinkError, RetryBudget};
use vifast_net::dhcp::{
    DHCPACK, DHCPOFFER, DHCP_FIXED_LEN, HLEN_ETHERNET, HTYPE_ETHERNET, MAGIC, OPT_DNS,
    OPT_LEASE_TIME, OPT_MSG_TYPE, OPT_ROUTER, OPT_SERVER_ID, OPT_SUBNET_MASK, OP_REPLY,
};
use vifast_net::dns::{DnsQuery, CLASS_IN, TYPE_A};
use vifast_net::dns_client::{DNS_CLIENT_PORT, DNS_MAX_LEN};
use vifast_net::eth::{EthHeader, ETHERTYPE_ARP, ETHERTYPE_IPV4};
use vifast_net::frame::EthernetFrame;
use vifast_net::icmp_client::{icmp_reply_frame, ICMP_ECHO_ID, ICMP_ECHO_SEQ, ICMP_PAYLOAD_BYTES};
use vifast_net::ipv4::{Ipv4Header, PROTO_TCP as IP_PROTO_TCP};
use vifast_net::tcp::{State, TcpHeader, FLAG_ACK, FLAG_FIN, FLAG_PSH, FLAG_RST, FLAG_SYN};
use vifast_net::tcp_client::TcpConn;
use vifast_net::udp::{UdpHeader, DHCP_CLIENT_PORT, DHCP_SERVER_PORT};
use vifast_net::udp_client::{UDP_CLIENT_PORT, UDP_ECHO_PORT};
use vifast_netsrv::dev::{
    init as net_init, recv_wait as net_recv_wait, send as net_send, ARENA_BYTES,
};
use vifast_netsrv::ns::{self as ns_client, NsClient, NsError, NsReply, NsTransport};
use vifast_netsrv::socket::{
    reply_status, reply_value, SocketServer, MAX_SESSIONS, POLL_READABLE, POLL_WRITABLE,
    PROTO_ICMP as SOCK_PROTO_ICMP, PROTO_TCP as SOCK_PROTO_TCP,
};
use vifast_netsrv::stack::{
    link_error, DnsParams, IfConfig, PingReport, Pump, Stack, StackError, TcpParams, UdpParams,
};
use vifast_virtio::blkdev::Transport;
use vifast_virtio::net::{F_MAC, F_VERSION_1, VIRTIO_NET_MODERN};
use vifast_virtio::netdev::{Clock as NetClock, Net};
use vifast_virtio::pci::VENDOR_VIRTIO;
use vifast_virtio_u::fake::{FakeBus, FakeDma, NetHook};

// ---------------------------------------------------------------------------------------------
// Bốn đầu địa chỉ cố định của phép kiểm (không phải hằng của sản phẩm)
// ---------------------------------------------------------------------------------------------

/// MAC của ta — **đúng** `virtio_net_config` của rig giả.
const OUR_MAC: MacAddr = MacAddr::new([0x52, 0x54, 0x00, 0x12, 0x34, 0x56]);
/// IP được DHCP cấp.
const OUR_IP: Ipv4Addr = Ipv4Addr::new(10, 0, 2, 15);
/// Gateway của slirp (đóng vai server DHCP/TCP).
const GW_IP: Ipv4Addr = Ipv4Addr::new(10, 0, 2, 2);
/// MAC gateway.
const GW_MAC: MacAddr = MacAddr::new([0x52, 0x55, 0x0a, 0x00, 0x02, 0x02]);
/// DNS server của slirp.
const DNS_IP: Ipv4Addr = Ipv4Addr::new(10, 0, 2, 3);
/// MAC DNS server.
const DNS_MAC: MacAddr = MacAddr::new([0x52, 0x55, 0x0a, 0x00, 0x02, 0x03]);
/// `xid` DHCP của phép kiểm.
const XID: u32 = 0x4b54_421b;
/// Mặt nạ DHCP cấp (`/24`).
const NET_MASK: [u8; 4] = [255, 255, 255, 0];
/// Gateway dạng byte (cho danh sách option DHCP hằng).
const GW_OCT: [u8; 4] = [10, 0, 2, 2];
/// DNS dạng byte.
const DNS_OCT: [u8; 4] = [10, 0, 2, 3];
/// Thời hạn lease (giây).
const LEASE: [u8; 4] = 3600u32.to_be_bytes();
/// Trần gửi frame của rig (đơn vị thời gian giả — `Tick` +1 000 mỗi lần đọc).
const TX: u64 = 10_000;
/// Trần ARP của các bước tầng trên.
const ARP_TIMEOUT: u64 = 20_000;
/// Trần một bước I/O của server socket.
const IO_TIMEOUT: u64 = 50_000;
/// `id` DNS của phép kiểm.
const DNS_ID: u16 = 0x4b55;
/// Tên mà DNS giả trả `127.0.0.1`.
const DNS_NAME: &[u8] = b"localhost";
/// Địa chỉ kỳ vọng cho [`DNS_NAME`].
const EXPECT_A: Ipv4Addr = Ipv4Addr::new(127, 0, 0, 1);
/// Cổng TCP server của phép kiểm.
const TCP_SRV_PORT: u16 = 45678;

// ---------------------------------------------------------------------------------------------
// Rig: một thiết bị virtio-net giả + driver `KT-421`
// ---------------------------------------------------------------------------------------------

/// `virtio_net_config` 12 byte đúng mô hình rig của `KT-421` (`tests/net.rs`).
const NET_CONFIG: [u8; 12] = [
    0x52, 0x54, 0x00, 0x12, 0x34, 0x56, 0x01, 0x00, 0x01, 0x00, 0xdc, 0x05,
];
/// Hai feature driver cần (`VIRTIO_F_VERSION_1` + `VIRTIO_NET_F_MAC`).
const FEATURES: u64 = (1u64 << F_VERSION_1) | (1u64 << F_MAC);
/// PA gốc arena DMA giả (căn 4 KiB).
const DMA_PA: u64 = 0x8000_0000;
/// BAR chứa 4 capability của mô hình.
const BAR_INDEX: u8 = 4;

/// Đồng hồ tất định: mỗi lần đọc +`step` ⇒ mọi `deadline` hữu hạn hết hạn trong ≤ `timeout/step`
/// vòng, không phụ thuộc thời gian thật.
struct Tick {
    now: u64,
    step: u64,
}

impl Tick {
    fn new() -> Self {
        Self {
            now: 1_000,
            step: 1_000,
        }
    }
}

impl NetClock for Tick {
    fn now(&mut self) -> u64 {
        self.now = self.now.saturating_add(self.step);
        self.now
    }
}

/// Rig host e2e: driver `virtio-net` (`KT-421`) + thiết bị giả `NetHook` + đồng hồ [`Tick`].
struct Rig {
    net: Net,
    bus: FakeBus<NetHook>,
    dma: FakeDma<NetHook>,
    transport: Transport,
    tick: Tick,
}

impl Rig {
    /// Dựng thiết bị + chạy `Net::init` (đúng chuỗi `thiet_bi()` của `tests/net.rs`).
    fn new() -> Self {
        let bus = FakeBus::new(NetHook::new());
        bus.set_features(FEATURES);
        bus.set_device_config(&NET_CONFIG);
        let dma = bus.dma(DMA_PA, ARENA_BYTES);
        let transport = bus.transport(VENDOR_VIRTIO, VIRTIO_NET_MODERN, BAR_INDEX);
        let mut rig = Self {
            net: Net::new(),
            bus,
            dma,
            transport,
            tick: Tick::new(),
        };
        net_init(&rig.net, &mut rig.bus, &rig.transport, &mut rig.dma)
            .expect("Net::init phải thành công trên rig chuẩn");
        rig
    }

    /// Bơm **một** frame để thiết bị trả ở lần poll `used` kế tiếp.
    fn push(&mut self, frame: &[u8]) {
        self.bus.with_hook(|hook| hook.push_frame(frame));
    }

    /// Các frame driver đã gửi (đã bỏ `virtio_net_hdr`).
    fn sent(&self) -> Vec<Vec<u8>> {
        self.bus.with_hook(|hook| hook.sent().to_vec())
    }

    /// Số frame driver đã gửi.
    fn sent_len(&self) -> usize {
        self.bus.with_hook(|hook| hook.sent().len())
    }
}

impl Pump for Rig {
    fn send_frame(&mut self, frame: &[u8]) -> Result<(), LinkError> {
        net_send(
            &self.net,
            &mut self.bus,
            &mut self.dma,
            &mut self.tick,
            frame,
            TX,
        )
        .map_err(link_error)
    }

    fn recv_frame(&mut self, out: &mut [u8], timeout: u64) -> Option<usize> {
        net_recv_wait(
            &self.net,
            &mut self.bus,
            &mut self.dma,
            &mut self.tick,
            out,
            timeout,
        )
    }

    fn now(&mut self) -> u64 {
        NetClock::now(&mut self.tick)
    }

    fn mac(&self) -> [u8; 6] {
        self.net.mac()
    }
}

// ---------------------------------------------------------------------------------------------
// Dựng frame phía server bằng chính codec của `vifast-net`
// ---------------------------------------------------------------------------------------------

/// Payload 32 byte mà `icmp_client::ping_with` gửi (`payload[i] = i`).
fn icmp_payload() -> [u8; ICMP_PAYLOAD_BYTES] {
    let mut payload = [0u8; ICMP_PAYLOAD_BYTES];
    for (index, byte) in payload.iter_mut().enumerate() {
        *byte = index as u8;
    }
    payload
}

/// Thân BOOTP/DHCP của OFFER/ACK (`op=2`, `yiaddr=10.0.2.15`, options 53/1/3/6/51/54).
fn dhcp_body(msg_type: u8, xid: u32, server: Ipv4Addr) -> Vec<u8> {
    let mut body = [0u8; 320];
    body[0] = OP_REPLY;
    body[1] = HTYPE_ETHERNET;
    body[2] = HLEN_ETHERNET;
    body[4..8].copy_from_slice(&xid.to_be_bytes());
    body[16..20].copy_from_slice(&OUR_IP.octets());
    body[28..34].copy_from_slice(&OUR_MAC.octets());
    body[236..240].copy_from_slice(&MAGIC);
    let host = server.octets();
    let options: [(u8, &[u8]); 6] = [
        (OPT_MSG_TYPE, &[msg_type]),
        (OPT_SUBNET_MASK, &NET_MASK),
        (OPT_ROUTER, &GW_OCT),
        (OPT_DNS, &DNS_OCT),
        (OPT_LEASE_TIME, &LEASE),
        (OPT_SERVER_ID, &host),
    ];
    let mut offset = DHCP_FIXED_LEN;
    for (code, data) in options {
        body[offset] = code;
        body[offset + 1] = data.len() as u8;
        body[offset + 2..offset + 2 + data.len()].copy_from_slice(data);
        offset += 2 + data.len();
    }
    body[offset] = vifast_net::dhcp::OPT_END;
    offset += 1;
    body[..offset].to_vec()
}

/// Frame DHCP server → client (broadcast, cổng 67 → 68).
fn dhcp_frame(msg_type: u8, xid: u32, server: Ipv4Addr) -> Vec<u8> {
    let body = dhcp_body(msg_type, xid, server);
    let mut frame = [0u8; 512];
    let len = udp_frame(
        GW_MAC,
        MacAddr::BROADCAST,
        server,
        Ipv4Addr::BROADCAST,
        DHCP_SERVER_PORT,
        DHCP_CLIENT_PORT,
        &body,
        &mut frame,
    )
    .expect("frame DHCP vừa đệm");
    frame[..len].to_vec()
}

/// Frame ARP **reply** `ip ↦ mac` (Ethernet + ARP 28 byte).
fn arp_reply_frame(ip: Ipv4Addr, mac: MacAddr) -> Vec<u8> {
    let mut arp = [0u8; 28];
    ArpPacket::reply(mac, ip, OUR_MAC, OUR_IP)
        .encode(&mut arp)
        .expect("ARP vừa đệm");
    let mut frame = [0u8; 64];
    let len = EthernetFrame {
        header: EthHeader::new(OUR_MAC, mac, ETHERTYPE_ARP),
        payload: &arp,
    }
    .encode(&mut frame)
    .expect("frame ARP vừa đệm");
    frame[..len].to_vec()
}

/// Frame ICMP echo **reply** từ gateway (checksum thật qua codec).
fn icmp_reply(seq: u16, payload: &[u8]) -> Vec<u8> {
    let mut frame = [0u8; 160];
    let len = icmp_reply_frame(
        OUR_IP,
        OUR_MAC,
        GW_IP,
        GW_MAC,
        ICMP_ECHO_ID,
        seq,
        payload,
        &mut frame,
    )
    .expect("frame ICMP vừa đệm");
    frame[..len].to_vec()
}

/// Frame UDP **reply** (gương UDP), checksum thật.
fn udp_reply_frame(
    src_ip: Ipv4Addr,
    src_mac: MacAddr,
    src_port: u16,
    dst_port: u16,
    payload: &[u8],
) -> Vec<u8> {
    let mut frame = [0u8; 1024];
    let len = udp_frame(
        src_mac, OUR_MAC, src_ip, OUR_IP, src_port, dst_port, payload, &mut frame,
    )
    .expect("frame UDP vừa đệm");
    frame[..len].to_vec()
}

/// Message reply DNS `A` dựng từ chính query (server chép question — RFC 1035 §4.1.2).
fn dns_reply_message(id: u16, name: &[u8], addr: Ipv4Addr) -> Vec<u8> {
    let query = DnsQuery::new(id, name, TYPE_A).expect("query DNS hợp lệ");
    let mut message = [0u8; DNS_MAX_LEN];
    let len = query.encode(&mut message).expect("query DNS vừa đệm");
    message[2..4].copy_from_slice(&0x8180u16.to_be_bytes());
    message[6..8].copy_from_slice(&1u16.to_be_bytes());
    let mut out = message[..len].to_vec();
    out.extend_from_slice(&[0xc0, 0x0c]);
    out.extend_from_slice(&TYPE_A.to_be_bytes());
    out.extend_from_slice(&CLASS_IN.to_be_bytes());
    out.extend_from_slice(&3600u32.to_be_bytes());
    out.extend_from_slice(&4u16.to_be_bytes());
    out.extend_from_slice(&addr.octets());
    out
}

/// Frame DNS server → client (UDP 53 → cổng client).
fn dns_reply_frame(id: u16, name: &[u8], addr: Ipv4Addr) -> Vec<u8> {
    let message = dns_reply_message(id, name, addr);
    udp_reply_frame(DNS_IP, DNS_MAC, 53, DNS_CLIENT_PORT, &message)
}

/// Ghép frame Ethernet/IPv4/TCP (checksum thật qua codec) — server → ta.
#[allow(clippy::too_many_arguments)]
fn tcp_frame(
    src_ip: Ipv4Addr,
    src_mac: MacAddr,
    src_port: u16,
    dst_port: u16,
    seq: u32,
    ack: u32,
    flags: u8,
    payload: &[u8],
) -> Vec<u8> {
    let mut tcp = [0u8; 256];
    let header = TcpHeader::new(src_port, dst_port, seq, ack, flags, 4096);
    let tcp_len = header
        .encode(src_ip, OUR_IP, payload, &mut tcp)
        .expect("segment TCP vừa đệm");
    let mut ip = [0u8; 320];
    let ip_len = Ipv4Header::new(IP_PROTO_TCP, src_ip, OUR_IP, tcp_len)
        .encode(&mut ip)
        .expect("IPv4 vừa đệm");
    ip[ip_len..ip_len + tcp_len].copy_from_slice(&tcp[..tcp_len]);
    let mut frame = [0u8; 384];
    let len = EthernetFrame {
        header: EthHeader::new(OUR_MAC, src_mac, ETHERTYPE_IPV4),
        payload: &ip[..ip_len + tcp_len],
    }
    .encode(&mut frame)
    .expect("frame TCP vừa đệm");
    frame[..len].to_vec()
}

// ---------------------------------------------------------------------------------------------
// Đọc frame đã gửi (để khẳng định **đúng** gói đi ra, không chỉ "không lỗi")
// ---------------------------------------------------------------------------------------------

/// `(src_port, dst_port)` của một frame UDP hợp lệ.
fn udp_ports(frame: &[u8]) -> Option<(u16, u16)> {
    let eth = EthernetFrame::parse(frame).ok()?;
    let ip = Ipv4Header::parse(eth.payload, true).ok()?;
    let udp = UdpHeader::parse(ip.header.src, ip.header.dst, ip.payload(), true).ok()?;
    Some((udp.header.src_port, udp.header.dst_port))
}

/// `oper` của một frame ARP hợp lệ.
fn arp_oper(frame: &[u8]) -> Option<u16> {
    let eth = EthernetFrame::parse(frame).ok()?;
    if eth.header.ethertype != ETHERTYPE_ARP {
        return None;
    }
    Some(ArpPacket::parse(eth.payload).ok()?.oper)
}

/// `flags` của một frame TCP hợp lệ.
fn tcp_flags(frame: &[u8]) -> Option<u8> {
    let eth = EthernetFrame::parse(frame).ok()?;
    let ip = Ipv4Header::parse(eth.payload, true).ok()?;
    if ip.header.protocol != IP_PROTO_TCP {
        return None;
    }
    Some(
        TcpHeader::parse(ip.header.src, ip.header.dst, ip.payload(), true)
            .ok()?
            .header
            .flags,
    )
}

// ---------------------------------------------------------------------------------------------
// Tiện ích chung của các ca
// ---------------------------------------------------------------------------------------------

/// Ba trần DHCP/ICMP/DNS của phép kiểm (đơn vị [`Tick`]).
fn budget() -> RetryBudget {
    RetryBudget::new(200_000, 20_000, 3)
}

/// Ngăn xếp mới trên rig giả, trần gửi `TX`.
fn stack() -> Stack<Rig> {
    Stack::with_tx_timeout(Rig::new(), TX)
}

/// Đưa ngăn xếp lên bằng OFFER/ACK thật; trả `ifconfig`.
fn dhcp_up(stack: &mut Stack<Rig>) -> IfConfig {
    stack.pump_mut().push(&dhcp_frame(DHCPOFFER, XID, GW_IP));
    stack.pump_mut().push(&dhcp_frame(DHCPACK, XID, GW_IP));
    stack.bring_up(XID, budget()).expect("phải lấy được lease")
}

/// Gọi một method `socket.vidl` đã encode (`info` + `mr`) với cap `buf` tuỳ chọn.
fn socket_call(
    server: &mut SocketServer<Rig>,
    client: u64,
    info: u64,
    mr: [u64; 4],
    buf: Option<&mut [u8]>,
) -> u32 {
    let label = (info & u64::from(socket::LABEL_MASK)) as u32;
    let length = ((info >> socket::INFO_LENGTH_SHIFT) & 0x7f) as u8;
    server.handle(client, label, length, &mr, buf)
}

/// `open` một phiên và trả `handle` (`> 0`) — panic nếu server từ chối.
fn socket_open(server: &mut SocketServer<Rig>, client: u64, proto: u32) -> u32 {
    let (info, mr) = socket::encode_open(proto, 0);
    let word = socket_call(server, client, info, mr, None);
    assert_eq!(reply_status(word), 0, "open phải thành công");
    let handle = reply_value(word);
    assert!(handle > 0, "handle phải > 0");
    handle
}

// =============================================================================================
// 1..3 — DHCP
// =============================================================================================

/// DHCP DISCOVER → OFFER → REQUEST → ACK, rồi `ifconfig` trả đúng lease.
#[test]
fn ca_01_dhcp_lease_va_ifconfig() {
    println!("# ca 01: dhcp lease + ifconfig");
    let mut stack = stack();
    let cfg = dhcp_up(&mut stack);
    assert_eq!(cfg.mac, OUR_MAC);
    assert_eq!(cfg.ip, OUR_IP);
    assert_eq!(cfg.gw, GW_IP);
    assert_eq!(cfg.dns, DNS_IP);
    assert_eq!(cfg.server, GW_IP);
    assert_eq!(cfg.mask, Ipv4Addr::new(255, 255, 255, 0));
    assert_eq!(cfg.prefix, 24);
    assert_eq!(cfg.lease_secs, 3600);
    assert!(cfg.attempts >= 2, "DISCOVER + REQUEST");
    println!(
        "# dhcp: ip={:?} gw={:?} mask=/{ } dns={:?} lease_s={} attempts={}",
        cfg.ip.octets(),
        cfg.gw.octets(),
        cfg.prefix,
        cfg.dns.octets(),
        cfg.lease_secs,
        cfg.attempts
    );
    assert!(stack.is_up());
    assert_eq!(stack.ifconfig().expect("đã cấu hình"), cfg);
    assert_eq!(stack.stats().dhcp_leases, 1);
    // Hai frame gửi đi: DISCOVER rồi REQUEST, đều là UDP 68 → 67.
    let sent = stack.pump().sent();
    assert_eq!(sent.len(), 2, "DISCOVER + REQUEST");
    for frame in &sent {
        assert_eq!(
            udp_ports(frame),
            Some((DHCP_CLIENT_PORT, DHCP_SERVER_PORT)),
            "mọi frame DHCP client → server phải là 68 → 67"
        );
    }
}

/// Không có OFFER/ACK ⇒ `Timeout` sau đúng `max_attempts` lần gửi; **không** cấu hình nửa
/// vời; lấy lease lại được (không kẹt trạng thái).
#[test]
fn ca_02_dhcp_timeout_dong_loi() {
    println!("# ca 02: dhcp timeout (âm)");
    let mut stack = stack();
    let error = stack
        .bring_up(XID, RetryBudget::new(60_000, 10_000, 3))
        .expect_err("không có server ⇒ phải timeout");
    assert_eq!(error, StackError::Link(LinkError::Timeout));
    assert_eq!(error.name(), "Timeout");
    assert!(!stack.is_up(), "timeout không được cấu hình nửa vời");
    assert_eq!(stack.ifconfig(), Err(StackError::NotConfigured));
    assert_eq!(stack.stats().dhcp_leases, 0);
    assert_eq!(stack.pump().sent_len(), 3, "đúng max_attempts=3 DISCOVER");
    // Hồi phục: bơm OFFER/ACK rồi lấy lease — KHÔNG kẹt trạng thái sau timeout.
    let cfg = dhcp_up_in_place(&mut stack);
    assert_eq!(cfg.ip, OUR_IP);
}

/// Giúp [`ca_02`] lấy lease trên **cùng** ngăn xếp đã timeout một lần.
fn dhcp_up_in_place(stack: &mut Stack<Rig>) -> IfConfig {
    stack.pump_mut().push(&dhcp_frame(DHCPOFFER, XID, GW_IP));
    stack.pump_mut().push(&dhcp_frame(DHCPACK, XID, GW_IP));
    stack.bring_up(XID, budget()).expect("lấy lease lại")
}

/// Frame **sai độ dài**/ethertype lạ đứng trước OFFER phải bị bỏ (không panic, không nhận
/// bừa) rồi vẫn lấy được lease.
#[test]
fn ca_03_goi_sai_do_dai_bi_bo() {
    println!("# ca 03: frame sai độ dài (âm)");
    let mut stack = stack();
    // (a) frame Ethernet cụt 8 byte; (b) header toàn 0 (ethertype lạ); (c) ARP cụt.
    stack.pump_mut().push(&[0u8; 8]);
    stack.pump_mut().push(&[0u8; 14]);
    let mut arp_short = [0u8; 14 + 6];
    arp_short[12..14].copy_from_slice(&ETHERTYPE_ARP.to_be_bytes());
    stack.pump_mut().push(&arp_short);
    let cfg = dhcp_up_in_place(&mut stack);
    assert_eq!(cfg.ip, OUR_IP);
    assert_eq!(stack.stats().dhcp_leases, 1);
    // Chỉ DISCOVER + REQUEST đi ra — gói rác không kích hoạt gửi lại vô ích.
    assert_eq!(stack.pump().sent_len(), 2);
}

// =============================================================================================
// 4..7 — ARP + ICMP
// =============================================================================================

/// ARP resolve gateway rồi **trúng cache** ở lần thứ hai.
#[test]
fn ca_04_arp_resolve_va_cache() {
    println!("# ca 04: arp resolve + cache");
    let mut stack = stack();
    dhcp_up(&mut stack);
    stack.pump_mut().push(&arp_reply_frame(GW_IP, GW_MAC));
    assert_eq!(stack.resolve(GW_IP, ARP_TIMEOUT), Ok(GW_MAC));
    assert_eq!(stack.stats().arp_queries, 1);
    assert_eq!(stack.stats().arp_hits, 0);
    assert_eq!(stack.resolve(GW_IP, ARP_TIMEOUT), Ok(GW_MAC));
    assert_eq!(stack.stats().arp_queries, 1, "lần hai phải trúng cache");
    assert_eq!(stack.stats().arp_hits, 1);
    // Frame ARP đã gửi là **request** (oper = 1), đúng codec.
    let sent = stack.pump().sent();
    assert_eq!(sent.len(), 3, "DISCOVER + REQUEST + 1 ARP request");
    assert_eq!(arp_oper(&sent[2]), Some(1));
}

/// ARP không có reply ⇒ `Timeout` (fail-closed, vòng chờ có trần).
#[test]
fn ca_05_arp_khong_tra_timeout() {
    println!("# ca 05: arp không trả (âm)");
    let mut stack = stack();
    dhcp_up(&mut stack);
    assert_eq!(
        stack.resolve(GW_IP, 10_000),
        Err(StackError::Link(LinkError::Timeout))
    );
    assert_eq!(stack.stats().arp_queries, 1);
    assert_eq!(stack.stats().arp_hits, 0);
    assert_eq!(
        stack.pump().sent_len(),
        3,
        "DISCOVER + REQUEST + 1 ARP request"
    );
}

/// `ping` gateway: echo reply khớp `id`/`seq`/payload ⇒ `received = 1`, filter tự kiểm đạt.
#[test]
fn ca_06_ping_icmp_echo() {
    println!("# ca 06: ping icmp echo");
    let mut stack = stack();
    dhcp_up(&mut stack);
    stack.pump_mut().push(&arp_reply_frame(GW_IP, GW_MAC));
    stack
        .pump_mut()
        .push(&icmp_reply(ICMP_ECHO_SEQ, &icmp_payload()));
    let report: PingReport = stack
        .ping(GW_IP, 1, budget(), ARP_TIMEOUT)
        .expect("phải có echo reply");
    assert_eq!(report.peer_ip, GW_IP);
    assert_eq!(report.peer_mac, GW_MAC);
    assert_eq!(report.stats.received, 1);
    assert_eq!(report.stats.sent, 1);
    assert_eq!(report.stats.payload_bytes, ICMP_PAYLOAD_BYTES);
    assert!(
        report.stats.filter_ok(),
        "bộ lọc id/seq/payload phải tự kiểm đạt"
    );
    assert_eq!(stack.stats().pings, 1);
    println!(
        "# ping: sent={} received={} rtt_us={} payload={} filter_ok={}",
        report.stats.sent,
        report.stats.received,
        report.stats.rtt_us,
        report.stats.payload_bytes,
        report.stats.filter_ok()
    );
}

/// `ping` khi ARP **không** trả ⇒ `Timeout` ở bước resolve, **không** phát echo nào.
#[test]
fn ca_07_ping_arp_khong_tra() {
    println!("# ca 07: ping khi arp không trả (âm)");
    let mut stack = stack();
    dhcp_up(&mut stack);
    assert_eq!(
        stack.ping(GW_IP, 1, budget(), 10_000),
        Err(StackError::Link(LinkError::Timeout))
    );
    assert_eq!(stack.stats().pings, 0);
    // Chỉ DISCOVER + REQUEST + 1 ARP request — **0** frame ICMP.
    assert_eq!(stack.pump().sent_len(), 3);
}

// =============================================================================================
// 8..11 — UDP/DNS/TCP
// =============================================================================================

/// UDP echo: payload quay lại **đúng** từng byte.
#[test]
fn ca_08_udp_echo() {
    println!("# ca 08: udp echo");
    let mut stack = stack();
    dhcp_up(&mut stack);
    stack.pump_mut().push(&arp_reply_frame(GW_IP, GW_MAC));
    let payload = b"vifast-udp-echo";
    stack.pump_mut().push(&udp_reply_frame(
        GW_IP,
        GW_MAC,
        UDP_ECHO_PORT,
        UDP_CLIENT_PORT,
        payload,
    ));
    let echo = stack
        .udp_echo(
            UdpParams {
                dst_ip: GW_IP,
                dst_port: UDP_ECHO_PORT,
                src_port: UDP_CLIENT_PORT,
                timeout: 50_000,
                arp_timeout: ARP_TIMEOUT,
            },
            payload,
        )
        .expect("phải có echo UDP");
    assert_eq!(echo.len, payload.len());
    assert_eq!(stack.stats().udp_echos, 1);
}

/// DNS `A`: `localhost` → `127.0.0.1` ở chế độ **chặt** (`expect_a = Some`).
#[test]
fn ca_09_dns_query_a() {
    println!("# ca 09: dns query a");
    let mut stack = stack();
    dhcp_up(&mut stack);
    stack.pump_mut().push(&arp_reply_frame(DNS_IP, DNS_MAC));
    stack
        .pump_mut()
        .push(&dns_reply_frame(DNS_ID, DNS_NAME, EXPECT_A));
    let answer = stack
        .dns_lookup(DnsParams {
            name: DNS_NAME,
            id: DNS_ID,
            expect_a: Some(EXPECT_A),
            budget: budget(),
            arp_timeout: ARP_TIMEOUT,
        })
        .expect("phải có bản ghi A");
    assert_eq!(answer.id, DNS_ID);
    assert_eq!(answer.a.map(|record| record.addr), Some(EXPECT_A));
    assert_eq!(answer.rcode, 0);
    assert_eq!(stack.stats().dns_queries, 1);
}

/// TCP: bắt tay 3 bước → gửi "ping" → nhận "pong" → đóng (FIN/ACK).
#[test]
fn ca_10_tcp_connect_send_recv_close() {
    println!("# ca 10: tcp connect/send/recv/close");
    let mut stack = stack();
    dhcp_up(&mut stack);
    stack.pump_mut().push(&arp_reply_frame(GW_IP, GW_MAC));
    let (client_port, iss, irs) = (0x4b60u16, 0x1000u32, 0x2000_0000u32);
    stack.pump_mut().push(&tcp_frame(
        GW_IP,
        GW_MAC,
        TCP_SRV_PORT,
        client_port,
        irs,
        iss + 1,
        FLAG_SYN | FLAG_ACK,
        &[],
    ));
    stack.pump_mut().push(&tcp_frame(
        GW_IP,
        GW_MAC,
        TCP_SRV_PORT,
        client_port,
        irs + 1,
        iss + 1 + 4,
        FLAG_ACK,
        &[],
    ));
    stack.pump_mut().push(&tcp_frame(
        GW_IP,
        GW_MAC,
        TCP_SRV_PORT,
        client_port,
        irs + 1,
        iss + 1 + 4,
        FLAG_ACK | FLAG_PSH,
        b"pong",
    ));
    stack.pump_mut().push(&tcp_frame(
        GW_IP,
        GW_MAC,
        TCP_SRV_PORT,
        client_port,
        irs + 1 + 4,
        iss + 1 + 4 + 1,
        FLAG_FIN | FLAG_ACK,
        &[],
    ));
    let params = TcpParams {
        dst_ip: GW_IP,
        dst_port: TCP_SRV_PORT,
        client_port,
        iss,
        rcv_window: 4096,
        max_payload: 1460,
        retransmit: 2_500,
        timeout: IO_TIMEOUT,
        arp_timeout: ARP_TIMEOUT,
    };
    let mut conn: TcpConn = stack.tcp_connect(params).expect("bắt tay TCP");
    assert_eq!(conn.state(), State::Established);
    let sent_bytes = stack.tcp_send(&mut conn, b"ping", IO_TIMEOUT).expect("gửi");
    assert_eq!(sent_bytes, 4);
    let mut buf = [0u8; 8];
    let got = stack
        .tcp_recv(&mut conn, &mut buf, IO_TIMEOUT)
        .expect("nhận");
    assert_eq!(&buf[..got], b"pong");
    stack.tcp_close(&mut conn, IO_TIMEOUT).expect("đóng");
    assert_eq!(stack.stats().tcp_connects, 1);
    assert_eq!(stack.stats().tcp_sends, 1);
    assert_eq!(stack.stats().tcp_recvs, 1);
    assert_eq!(stack.stats().tcp_closes, 1);
    println!(
        "# tcp: state={:?} data_out={} data_in={} sends={} recvs={} closes={}",
        conn.state(),
        sent_bytes,
        got,
        stack.stats().tcp_sends,
        stack.stats().tcp_recvs,
        stack.stats().tcp_closes
    );
    // Frame client gửi có đủ SYN rồi FIN.
    let sent = stack.pump().sent();
    let flags: Vec<u8> = sent.iter().filter_map(|frame| tcp_flags(frame)).collect();
    assert!(flags.iter().any(|flag| flag & FLAG_SYN != 0), "phải có SYN");
    assert!(flags.iter().any(|flag| flag & FLAG_FIN != 0), "phải có FIN");
}

/// TCP bị **RST** ngay khi bắt tay ⇒ `LinkError::Io` (không treo, không "gần đúng").
#[test]
fn ca_11_tcp_rst_tra_io() {
    println!("# ca 11: tcp rst (âm)");
    let mut stack = stack();
    dhcp_up(&mut stack);
    stack.pump_mut().push(&arp_reply_frame(GW_IP, GW_MAC));
    let (client_port, iss) = (0x4b61u16, 0x4000u32);
    stack.pump_mut().push(&tcp_frame(
        GW_IP,
        GW_MAC,
        TCP_SRV_PORT,
        client_port,
        0,
        iss + 1,
        FLAG_RST | FLAG_ACK,
        &[],
    ));
    let error = stack
        .tcp_connect(TcpParams {
            dst_ip: GW_IP,
            dst_port: TCP_SRV_PORT,
            client_port,
            iss,
            rcv_window: 4096,
            max_payload: 1460,
            retransmit: 2_500,
            timeout: IO_TIMEOUT,
            arp_timeout: ARP_TIMEOUT,
        })
        .expect_err("RST phải làm connect thất bại");
    assert_eq!(error, StackError::Link(LinkError::Io));
    assert_eq!(stack.stats().tcp_connects, 0);
}

// =============================================================================================
// 12..15 — server `socket.vidl`
// =============================================================================================

/// Server mới trên rig giả, trần I/O `IO_TIMEOUT`.
fn socket_server() -> SocketServer<Rig> {
    SocketServer::with_timeouts(Rig::new(), IO_TIMEOUT, ARP_TIMEOUT)
}

/// `socket.vidl` **proto ICMP**: `open → connect → send → recv → poll → close`, rồi `handle`
/// cũ phải trả `InvalidCapability` (1).
#[test]
fn ca_12_socket_icmp_tron_vong() {
    println!("# ca 12: socket.vidl proto icmp");
    let mut server = socket_server();
    server
        .stack_mut()
        .pump_mut()
        .push(&dhcp_frame(DHCPOFFER, XID, GW_IP));
    server
        .stack_mut()
        .pump_mut()
        .push(&dhcp_frame(DHCPACK, XID, GW_IP));
    server.bring_up(XID, budget()).expect("lease");
    server
        .stack_mut()
        .pump_mut()
        .push(&arp_reply_frame(GW_IP, GW_MAC));
    let handle = socket_open(&mut server, 7, SOCK_PROTO_ICMP);
    // connect: chỉ resolve MAC của đích.
    let (info, mr) = socket::encode_connect(handle, GW_IP.to_u32_be(), 0);
    let word = socket_call(&mut server, 7, info, mr, None);
    assert_eq!(reply_status(word), 0, "ICMP connect phải OK");
    // send với `len` vượt sức chứa `buf` ⇒ InvalidArgument (5), **trước** khi gửi gì.
    let (info, mr) = socket::encode_send(handle, 32);
    let mut too_small = [0u8; 4];
    assert_eq!(
        reply_status(socket_call(&mut server, 7, info, mr, Some(&mut too_small))),
        5
    );
    // send: phát echo request mang payload của client.
    let payload = b"vifast-socket-icmp";
    let (info, mr) = socket::encode_send(handle, payload.len() as u32);
    let mut send_buf = [0u8; 32];
    send_buf[..payload.len()].copy_from_slice(payload);
    let word = socket_call(&mut server, 7, info, mr, Some(&mut send_buf));
    assert_eq!(reply_status(word), 0, "send phải OK");
    // Server đã gửi **một** echo request (đếm bằng codec trên frame).
    let sent = server.stack().pump().sent();
    assert_eq!(
        sent.len(),
        4,
        "DISCOVER + REQUEST + ARP request + ICMP echo"
    );
    let plain = sent
        .iter()
        .filter(|frame| udp_ports(frame).is_none() && tcp_flags(frame).is_none())
        .count();
    assert_eq!(plain, 2, "hai frame không UDP/TCP: ARP request + ICMP echo");
    server
        .stack_mut()
        .pump_mut()
        .push(&icmp_reply(ICMP_ECHO_SEQ, payload));
    let (info, mr) = socket::encode_recv(handle, payload.len() as u32);
    let mut recv_buf = [0u8; 32];
    let word = socket_call(&mut server, 7, info, mr, Some(&mut recv_buf));
    assert_eq!(reply_status(word), 0, "recv phải OK");
    assert_eq!(reply_value(word) as usize, payload.len());
    assert_eq!(&recv_buf[..payload.len()], payload);
    // poll: phiên đã connect ⇒ đọc/ghi được.
    let (info, mr) = socket::encode_poll(handle);
    let word = socket_call(&mut server, 7, info, mr, None);
    assert_eq!(reply_status(word), 0);
    assert_eq!(
        reply_value(word),
        POLL_READABLE | POLL_WRITABLE,
        "poll phải bật readable+writable"
    );
    // close: handle hết hiệu lực.
    let (info, mr) = socket::encode_close(handle);
    assert_eq!(reply_status(socket_call(&mut server, 7, info, mr, None)), 0);
    let (info, mr) = socket::encode_connect(handle, GW_IP.to_u32_be(), 0);
    assert_eq!(
        reply_status(socket_call(&mut server, 7, info, mr, None)),
        1,
        "handle đã đóng ⇒ InvalidCapability (1)"
    );
    assert_eq!(server.live_sessions(), 0);
    // Badge khác dùng handle cũng bị từ chối **thống nhất** (không lộ oracle).
    let handle2 = socket_open(&mut server, 8, SOCK_PROTO_ICMP);
    let (info, mr) = socket::encode_poll(handle2);
    assert_eq!(
        reply_status(socket_call(&mut server, 9, info, mr, None)),
        1,
        "handle của badge 8 dùng bởi badge 9 ⇒ InvalidCapability"
    );
    assert_eq!(server.session(0).map(|s| s.client), Some(8));
    assert!(server.stats().sends >= 1);
}

/// `socket.vidl` **proto TCP**: 6 method trên kết nối thật (SYN/ACK/dữ liệu/FIN).
#[test]
fn ca_13_socket_tcp_tron_vong() {
    println!("# ca 13: socket.vidl proto tcp");
    let mut server = socket_server();
    server
        .stack_mut()
        .pump_mut()
        .push(&dhcp_frame(DHCPOFFER, XID, GW_IP));
    server
        .stack_mut()
        .pump_mut()
        .push(&dhcp_frame(DHCPACK, XID, GW_IP));
    server.bring_up(XID, budget()).expect("lease");
    server
        .stack_mut()
        .pump_mut()
        .push(&arp_reply_frame(GW_IP, GW_MAC));
    let handle = socket_open(&mut server, 3, SOCK_PROTO_TCP);
    let client_port = server.client_port_for(handle);
    let iss = server.initial_seq_for(handle);
    let irs = 0x3000_0000u32;
    server.stack_mut().pump_mut().push(&tcp_frame(
        GW_IP,
        GW_MAC,
        TCP_SRV_PORT,
        client_port,
        irs,
        iss + 1,
        FLAG_SYN | FLAG_ACK,
        &[],
    ));
    server.stack_mut().pump_mut().push(&tcp_frame(
        GW_IP,
        GW_MAC,
        TCP_SRV_PORT,
        client_port,
        irs + 1,
        iss + 1 + 3,
        FLAG_ACK,
        &[],
    ));
    server.stack_mut().pump_mut().push(&tcp_frame(
        GW_IP,
        GW_MAC,
        TCP_SRV_PORT,
        client_port,
        irs + 1,
        iss + 1 + 3,
        FLAG_ACK | FLAG_PSH,
        b"ack",
    ));
    server.stack_mut().pump_mut().push(&tcp_frame(
        GW_IP,
        GW_MAC,
        TCP_SRV_PORT,
        client_port,
        irs + 1 + 3,
        iss + 1 + 3 + 1,
        FLAG_FIN | FLAG_ACK,
        &[],
    ));
    let (info, mr) = socket::encode_connect(handle, GW_IP.to_u32_be(), u32::from(TCP_SRV_PORT));
    assert_eq!(
        reply_status(socket_call(&mut server, 3, info, mr, None)),
        0,
        "connect TCP phải OK"
    );
    let (info, mr) = socket::encode_send(handle, 3);
    let mut out = [0u8; 8];
    out[..3].copy_from_slice(b"syn");
    assert_eq!(
        reply_status(socket_call(&mut server, 3, info, mr, Some(&mut out))),
        0,
        "send TCP phải OK"
    );
    let (info, mr) = socket::encode_recv(handle, 3);
    let mut inbound = [0u8; 8];
    let word = socket_call(&mut server, 3, info, mr, Some(&mut inbound));
    assert_eq!(reply_status(word), 0);
    assert_eq!(reply_value(word), 3);
    assert_eq!(&inbound[..3], b"ack");
    let (info, mr) = socket::encode_poll(handle);
    assert_eq!(
        reply_value(socket_call(&mut server, 3, info, mr, None)),
        POLL_READABLE | POLL_WRITABLE
    );
    let (info, mr) = socket::encode_close(handle);
    assert_eq!(
        reply_status(socket_call(&mut server, 3, info, mr, None)),
        0,
        "close TCP phải OK"
    );
    assert_eq!(server.stats().closed, 1);
    assert_eq!(server.live_sessions(), 0);
}

/// Ca âm: `handle` **chưa OPEN**/arity sai/thiếu cap `buf` ⇒ mã lỗi ABI **có tên**.
#[test]
fn ca_14_socket_chua_open_loi() {
    println!("# ca 14: socket chưa open (âm)");
    let mut server = socket_server();
    // (a) connect/send/recv/poll/close trên handle chưa từng cấp ⇒ InvalidCapability (1).
    let (info, mr) = socket::encode_connect(999, GW_IP.to_u32_be(), 80);
    assert_eq!(reply_status(socket_call(&mut server, 1, info, mr, None)), 1);
    let (info, mr) = socket::encode_send(999, 4);
    let mut buf = [0u8; 4];
    assert_eq!(
        reply_status(socket_call(&mut server, 1, info, mr, Some(&mut buf))),
        1
    );
    let (info, mr) = socket::encode_poll(999);
    assert_eq!(reply_status(socket_call(&mut server, 1, info, mr, None)), 1);
    let (info, mr) = socket::encode_close(999);
    assert_eq!(reply_status(socket_call(&mut server, 1, info, mr, None)), 1);
    // (b) arity sai (POLL cần length 1) ⇒ InvalidArgument (5), không panic.
    assert_eq!(
        reply_status(server.handle(1, socket::METHOD_POLL, 3, &[0, 0, 0, 0], None)),
        5
    );
    // (c) label lạ ⇒ InvalidArgument (5).
    assert_eq!(
        reply_status(server.handle(1, 0x7ff, 1, &[0, 0, 0, 0], None)),
        5
    );
    // (d) `open` proto lạ ⇒ InvalidArgument (5); không cấp handle.
    let (info, mr) = socket::encode_open(9, 0);
    assert_eq!(reply_status(socket_call(&mut server, 1, info, mr, None)), 5);
    assert_eq!(server.live_sessions(), 0);
    // (e) send/recv thiếu cap `buf` ⇒ InvalidCapability (1) — dù handle hợp lệ.
    let handle = socket_open(&mut server, 1, SOCK_PROTO_ICMP);
    let (info, mr) = socket::encode_send(handle, 1);
    assert_eq!(reply_status(socket_call(&mut server, 1, info, mr, None)), 1);
    // (f) send khi phiên **chưa** connect ⇒ IllegalOperation (17) — không gửi gì.
    let (info, mr) = socket::encode_send(handle, 1);
    let mut one = [0u8; 1];
    assert_eq!(
        reply_status(socket_call(&mut server, 1, info, mr, Some(&mut one))),
        17
    );
    assert!(server.stats().refused >= 8);
}

/// Bảng phiên **đầy** ⇒ `Busy` (14); đóng một ô rồi mở lại được (không đè ô sống).
#[test]
fn ca_15_socket_bang_day_busy() {
    println!("# ca 15: socket bảng đầy (âm)");
    let mut server = socket_server();
    let mut handles = Vec::new();
    for _ in 0..MAX_SESSIONS {
        handles.push(socket_open(&mut server, 1, SOCK_PROTO_ICMP));
    }
    let (info, mr) = socket::encode_open(SOCK_PROTO_ICMP, 0);
    assert_eq!(
        reply_status(socket_call(&mut server, 1, info, mr, None)),
        14,
        "bảng đầy ⇒ Busy (14)"
    );
    assert_eq!(server.live_sessions(), MAX_SESSIONS);
    // Đóng một ô rồi mở lại: ô được tái dùng, các phiên còn lại **không** bị đụng.
    let (info, mr) = socket::encode_close(handles[0]);
    assert_eq!(reply_status(socket_call(&mut server, 1, info, mr, None)), 0);
    assert_eq!(server.live_sessions(), MAX_SESSIONS - 1);
    let new_handle = socket_open(&mut server, 1, SOCK_PROTO_TCP);
    assert_ne!(
        new_handle, handles[0],
        "handle đơn điệu tăng, không tái dùng"
    );
    assert_eq!(server.live_sessions(), MAX_SESSIONS);
}

// =============================================================================================
// 16..17 — namesrv qua `ns.vidl` (`ns_ep = 28`)
// =============================================================================================

/// Mock **`vifast-namesrv` thật** sau trait `NsTransport`: decode `ns::Request`, gọi
/// `NameService::handle`, encode reply (kèm cap cho `lookup`). Đây là "xử lý NS request" của
/// phép kiểm — dùng chính lõi namesrv của `KT-420`, không có bản sao thứ hai.
struct NsEndpoint {
    service: NameService,
    calls: u32,
    caps_seen: Vec<u32>,
}

impl NsEndpoint {
    fn new() -> Self {
        Self {
            service: NameService::new(),
            calls: 0,
            caps_seen: Vec::new(),
        }
    }
}

impl NsTransport for NsEndpoint {
    fn call(&mut self, ep: u64, info: u64, mr: [u64; 4], cap: Option<u32>) -> Result<NsReply, u32> {
        assert_eq!(ep, ns_client::NS_EP, "phải gọi đúng ns_ep của spec");
        self.calls += 1;
        if let Some(slot) = cap {
            self.caps_seen.push(slot);
        }
        let label = (info & u64::from(ns::LABEL_MASK)) as u32;
        let length = ((info >> ns::INFO_LENGTH_SHIFT) & 0x7f) as u8;
        let request = ns::decode(label, length, &mr).ok_or(1u32)?;
        let response = self.service.handle(&request, cap);
        let (info, mr) = match request {
            ns::Request::Register { .. } => ns::encode_register_reply(response.status),
            ns::Request::Lookup { .. } => {
                let (mut info, mr) = ns::encode_lookup_reply(response.status);
                if response.cap_slot.is_some() {
                    info |= 1 << ns::INFO_CAPS_SHIFT;
                }
                (info, mr)
            }
            ns::Request::Unregister { .. } => ns::encode_unregister_reply(response.status),
        };
        Ok(NsReply {
            info,
            mr,
            cap: response.cap_slot,
        })
    }
}

/// Đăng ký `socket` với cap `Endpoint` = 7, tra cứu lại **đúng cap**, gỡ tên, và `ns_ep` = 28.
#[test]
fn ca_16_namesrv_dang_ky_tra_cuu() {
    println!("# ca 16: namesrv đăng ký/tra cứu/gỡ");
    assert_eq!(ns_client::NS_EP, 28, "ns_ep của spec là 28");
    assert_eq!(ns_client::NS_BOOT_SLOT, 28);
    let mut client = NsClient::new(NsEndpoint::new());
    assert_eq!(client.ep(), 28);
    client.register_self(7).expect("đăng ký tên socket phải OK");
    assert_eq!(client.transport().service.len(), 1);
    assert_eq!(client.transport().caps_seen, vec![7]);
    let cap = client.lookup(ns_client::SERVICE_NAME).expect("tra cứu");
    assert_eq!(cap, 7);
    println!(
        "# ns: ep={} name={:?} cap={} calls={} live={}",
        client.ep(),
        ns_client::SERVICE_NAME,
        cap,
        client.calls(),
        client.transport().service.len()
    );
    // Tra cứu tên chưa đăng ký ⇒ SlotEmpty (8).
    assert_eq!(
        client.lookup(b"khong-co"),
        Err(NsError::Refused(ns_client::status::EMPTY))
    );
    client
        .unregister(ns_client::SERVICE_NAME)
        .expect("gỡ tên phải OK");
    assert_eq!(
        client.lookup(ns_client::SERVICE_NAME),
        Err(NsError::Refused(ns_client::status::EMPTY))
    );
    assert_eq!(
        client.calls(),
        5,
        "register + lookup + lookup trượt + unregister + lookup"
    );
    assert_eq!(client.transport().calls, 5);
}

/// Tên **trùng** ⇒ `SlotOccupied` (7), cap cũ **không** bị đè; tên sai bị từ chối **trước khi
/// gửi** (không tốn lời gọi IPC).
#[test]
fn ca_17_namesrv_trung_ten() {
    println!("# ca 17: namesrv trùng tên (âm)");
    let mut client = NsClient::new(NsEndpoint::new());
    client.register(b"socket", 7).expect("lần đầu OK");
    assert_eq!(
        client.register(b"socket", 9),
        Err(NsError::Refused(ns_client::status::OCCUPIED)),
        "trùng tên ⇒ SlotOccupied (7)"
    );
    assert_eq!(
        client.lookup(b"socket"),
        Ok(7),
        "cap cũ không bị đè bởi lần đăng ký trùng"
    );
    // Tên rỗng/quá 16 byte bị từ chối cục bộ: **không** phát lời gọi IPC nào.
    let before = client.calls();
    assert_eq!(client.register(b"", 1), Err(NsError::BadName));
    assert_eq!(
        client.register(&[b'a'; ns_client::NAME_MAX + 1], 1),
        Err(NsError::BadName)
    );
    assert_eq!(client.calls(), before, "BadName không được gửi IPC");
    assert_eq!(client.transport().service.len(), 1);
}

// =============================================================================================
// 18 — evidence: số ca in ra **từ chính nguồn test**
// =============================================================================================

/// In số ca e2e + tên từng ca, đếm **từ nguồn** (`include_str!` chính tệp này) — không có danh
/// sách chép tay để lệch với số test thật. DoD `KT-421b`: **≥ 12 ca**.
#[test]
fn ca_18_so_ca_va_evidence() {
    let source = include_str!("e2e.rs");
    // Dấu hiệu của ca **âm** trong tên ca (cùng bộ từ vựng của bảng đầu tệp): đếm từ nguồn,
    // không giữ số chép tay (DoD yêu cầu >= 6 ca âm, gồm đúng 6 nhóm bắt buộc).
    let negative_marks = [
        "dong_loi",
        "sai_do_dai",
        "khong_tra",
        "tra_io",
        "chua_open",
        "bang_day",
        "trung_ten",
    ];
    let mut cases = 0u32;
    let mut negative = 0u32;
    for line in source.lines() {
        if let Some(rest) = line.strip_prefix("fn ca_") {
            cases += 1;
            let name = rest.split('(').next().unwrap_or("");
            if negative_marks.iter().any(|mark| rest.contains(mark)) {
                negative += 1;
            }
            println!("# ca {cases:02}: ca_{name}");
        }
    }
    assert!(
        cases >= 12,
        "DoD KT-421b yêu cầu >= 12 ca host e2e, nguồn chỉ có {cases}"
    );
    assert!(
        negative >= 6,
        "DoD KT-421b yêu cầu >= 6 ca âm, nguồn chỉ có {negative}"
    );
    println!("# netsrv e2e: cases={cases} negative={negative} rig=virtio-fake stack=vifast-net");
}

/// **`KT-427`** (`D2-280`) — `socket.vidl` phục vụ **nhiều caller**: hai badge khác nhau mở hai
/// phiên ICMP **sống song song**, mỗi phiên đi trọn `send → recv`, rồi đóng bằng chính badge của
/// mình. Đột biến `mut-net-one-caller` (server giả định chỉ một caller, badge thứ hai bị `Busy`)
/// ⇒ ca này ĐỎ — tương đương ca U-mode cũ (`client=1` = 0 lần phục vụ khi bật đột biến).
#[test]
fn ca_19_socket_hai_caller_cung_luc() {
    println!("# ca 19: socket.vidl hai caller cùng lúc");
    let mut server = socket_server();
    server
        .stack_mut()
        .pump_mut()
        .push(&dhcp_frame(DHCPOFFER, XID, GW_IP));
    server
        .stack_mut()
        .pump_mut()
        .push(&dhcp_frame(DHCPACK, XID, GW_IP));
    server.bring_up(XID, budget()).expect("lease");
    server
        .stack_mut()
        .pump_mut()
        .push(&arp_reply_frame(GW_IP, GW_MAC));

    // Caller 7: phiên ICMP sống (connect xong) và **giữ nguyên** khi caller 8 vào.
    let h7 = socket_open(&mut server, 7, SOCK_PROTO_ICMP);
    let (info, mr) = socket::encode_connect(h7, GW_IP.to_u32_be(), 0);
    assert_eq!(
        reply_status(socket_call(&mut server, 7, info, mr, None)),
        0,
        "caller 7 connect"
    );

    // Caller 8 — **badge khác** — phải được cấp handle riêng và connect được trong khi phiên 7 sống.
    let h8 = socket_open(&mut server, 8, SOCK_PROTO_ICMP);
    let (info, mr) = socket::encode_connect(h8, GW_IP.to_u32_be(), 0);
    assert_eq!(
        reply_status(socket_call(&mut server, 8, info, mr, None)),
        0,
        "caller 8 connect"
    );
    assert_eq!(server.live_sessions(), 2, "hai badge ⇒ hai phiên sống");
    assert_eq!(server.session(0).map(|s| s.client), Some(7));
    assert_eq!(server.session(1).map(|s| s.client), Some(8));

    // Trọn vòng send → recv của caller 8 trong khi phiên caller 7 vẫn mở.
    let payload = b"hai-caller-cung-luc";
    let (info, mr) = socket::encode_send(h8, payload.len() as u32);
    let mut send_buf = [0u8; 32];
    send_buf[..payload.len()].copy_from_slice(payload);
    assert_eq!(
        reply_status(socket_call(&mut server, 8, info, mr, Some(&mut send_buf))),
        0,
        "caller 8 send"
    );
    server
        .stack_mut()
        .pump_mut()
        .push(&icmp_reply(ICMP_ECHO_SEQ, payload));
    let (info, mr) = socket::encode_recv(h8, payload.len() as u32);
    let mut recv_buf = [0u8; 32];
    let word = socket_call(&mut server, 8, info, mr, Some(&mut recv_buf));
    assert_eq!(reply_status(word), 0, "caller 8 recv");
    assert_eq!(reply_value(word) as usize, payload.len());
    assert_eq!(&recv_buf[..payload.len()], payload);

    // Phiên caller 7 **không** bị caller 8 đè: poll vẫn đọc/ghi được.
    let (info, mr) = socket::encode_poll(h7);
    assert_eq!(
        reply_value(socket_call(&mut server, 7, info, mr, None)),
        POLL_READABLE | POLL_WRITABLE,
        "phiên caller 7 vẫn sống sau khi caller 8 làm việc"
    );

    // Mỗi badge đóng đúng handle của mình (không đóng hộ caller khác).
    let (info, mr) = socket::encode_close(h8);
    assert_eq!(reply_status(socket_call(&mut server, 8, info, mr, None)), 0);
    let (info, mr) = socket::encode_close(h7);
    assert_eq!(reply_status(socket_call(&mut server, 7, info, mr, None)), 0);
    assert_eq!(server.live_sessions(), 0);
}
