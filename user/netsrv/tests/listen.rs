// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-844b`** (`DM-07` phần 2) — host test cho `socket.vidl` `listen`/`accept` và demux TCP
//! phía server trong `user/netsrv`.
//!
//! # Vì sao test này là đỏ-trước hợp lệ (khuôn `KT-844a`)
//!
//! Tệp được commit **trước** khi `spec/protocols/socket.vidl` thêm `listen`/`accept`: nó gọi
//! `vifast_idl::socket::encode_listen`/`encode_accept` (chưa sinh) và dùng
//! `SessionState::Listening`/`TcpResource` (chưa có) ⇒ `cargo test -p vifast-netsrv --test listen`
//! đỏ ở bước biên dịch (`E0425`/`E0433`/`E0599`), không phải test xanh oan.
//!
//! # Phạm vi
//!
//! * `FakePump` chỉ thay **đường frame** (`Pump`); codec Ethernet/IPv4/TCP, kiểm checksum, máy
//!   trạng thái `vifast_net::tcp_server` và `SocketServer` đều là mã thật.
//! * Hàng đợi `accept` rỗng ⇒ `accept` **non-blocking** trả `OK | (0 << 8)` (đúng quy ước
//!   "không có dữ liệu, không phải lỗi" của `recv` ICMP trong `socket.rs`; không có mã `END`/
//!   `WouldBlock` trong `socket.vidl` — test khoá hành vi này).
//! * Bảng đầy ⇒ `accept` trả `Busy` (14) **trước khi** pop khỏi hàng chờ (không mất kết nối).
//! * Vòng `open → listen → accept → send/recv → close` 12 lượt trên `MAX_SESSIONS = 4`; trùng
//!   cổng ⇒ `Busy`; đóng listener giải phóng cổng; 4-tuple tái dùng; gói lạc ⇒ `RST|ACK`.
//!
//! `unwrap`/`expect` được phép trong test (ràng buộc "0 `unwrap`" chỉ áp mã sản phẩm).

use std::collections::VecDeque;

use vifast_idl::socket;
use vifast_net::addr::{Ipv4Addr, MacAddr};
use vifast_net::client::{udp_frame, LinkError, RetryBudget};
use vifast_net::dhcp::{
    DHCPACK, DHCPOFFER, DHCP_FIXED_LEN, HLEN_ETHERNET, HTYPE_ETHERNET, MAGIC, OPT_DNS,
    OPT_LEASE_TIME, OPT_MSG_TYPE, OPT_ROUTER, OPT_SERVER_ID, OPT_SUBNET_MASK, OP_REPLY,
};
use vifast_net::eth::{EthHeader, ETHERTYPE_IPV4};
use vifast_net::frame::EthernetFrame;
use vifast_net::ipv4::{Ipv4Header, PROTO_TCP as IP_PROTO_TCP};
use vifast_net::tcp::{TcpHeader, DEFAULT_MSS, FLAG_ACK, FLAG_FIN, FLAG_PSH, FLAG_RST, FLAG_SYN};
use vifast_net::tcp_server::{MAX_SYN_BACKLOG, RCV_BUF_CAP};
use vifast_net::udp::{DHCP_CLIENT_PORT, DHCP_SERVER_PORT};
use vifast_netsrv::socket::{
    reply_status, reply_value, SessionState, SocketServer, TcpResource, MAX_SESSIONS,
    OVERFLOW_WAIT_NS, POLL_CLOSED, POLL_READABLE, PROTO_ICMP, PROTO_TCP,
};
use vifast_netsrv::stack::Pump;

// ---------------------------------------------------------------------------------------------
// Đầu địa chỉ cố định của phép kiểm (không phải hằng của sản phẩm)
// ---------------------------------------------------------------------------------------------

const OUR_MAC: MacAddr = MacAddr::new([0x52, 0x54, 0x00, 0x12, 0x34, 0x56]);
const OUR_IP: Ipv4Addr = Ipv4Addr::new(10, 0, 2, 15);
const GW_IP: Ipv4Addr = Ipv4Addr::new(10, 0, 2, 2);
const GW_MAC: MacAddr = MacAddr::new([0x52, 0x55, 0x0a, 0x00, 0x02, 0x02]);
const XID: u32 = 0x4b54_4b21;
const NET_MASK: [u8; 4] = [255, 255, 255, 0];
const GW_OCT: [u8; 4] = [10, 0, 2, 2];
const DNS_OCT: [u8; 4] = [10, 0, 2, 3];
const LEASE: [u8; 4] = 3600u32.to_be_bytes();
const ARP_TIMEOUT: u64 = 20_000;
const IO_TIMEOUT: u64 = 50_000;
const SERVER_PORT: u16 = 46000;

// ---------------------------------------------------------------------------------------------
// FakePump — chỉ thay đường frame
// ---------------------------------------------------------------------------------------------

struct FakePump {
    rx: VecDeque<Vec<u8>>,
    tx: Vec<Vec<u8>>,
    now: u64,
    mac: [u8; 6],
}

impl FakePump {
    fn new() -> Self {
        Self {
            rx: VecDeque::new(),
            tx: Vec::new(),
            now: 1_000,
            mac: OUR_MAC.octets(),
        }
    }

    fn push(&mut self, frame: &[u8]) {
        self.rx.push_back(frame.to_vec());
    }

    fn set_now(&mut self, now: u64) {
        self.now = now;
    }

    fn sent(&self) -> &[Vec<u8>] {
        &self.tx
    }
}

impl Pump for FakePump {
    fn send_frame(&mut self, frame: &[u8]) -> Result<(), LinkError> {
        self.tx.push(frame.to_vec());
        Ok(())
    }

    fn recv_frame(&mut self, out: &mut [u8], timeout: u64) -> Option<usize> {
        if let Some(frame) = self.rx.pop_front() {
            let n = frame.len().min(out.len());
            out[..n].copy_from_slice(&frame[..n]);
            Some(n)
        } else {
            // Giống đồng hồ thật: hết hạn thì thời gian trôi để mọi `deadline` hữu hạn chấm dứt.
            if timeout > 0 {
                self.now = self.now.saturating_add(timeout);
            }
            None
        }
    }

    fn now(&mut self) -> u64 {
        self.now = self.now.saturating_add(1);
        self.now
    }

    fn mac(&self) -> [u8; 6] {
        self.mac
    }
}

// ---------------------------------------------------------------------------------------------
// Dựng frame bằng chính codec của `vifast-net`
// ---------------------------------------------------------------------------------------------

fn dhcp_body(msg_type: u8, server: Ipv4Addr) -> Vec<u8> {
    let mut body = [0u8; 320];
    body[0] = OP_REPLY;
    body[1] = HTYPE_ETHERNET;
    body[2] = HLEN_ETHERNET;
    body[4..8].copy_from_slice(&XID.to_be_bytes());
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

fn dhcp_frame(msg_type: u8) -> Vec<u8> {
    let body = dhcp_body(msg_type, GW_IP);
    let mut frame = [0u8; 512];
    let len = udp_frame(
        GW_MAC,
        MacAddr::BROADCAST,
        GW_IP,
        Ipv4Addr::BROADCAST,
        DHCP_SERVER_PORT,
        DHCP_CLIENT_PORT,
        &body,
        &mut frame,
    )
    .expect("frame DHCP vừa đệm");
    frame[..len].to_vec()
}

fn budget() -> RetryBudget {
    RetryBudget::new(200_000, 20_000, 3)
}

fn tcp_frame(
    src_port: u16,
    dst_port: u16,
    seq: u32,
    ack: u32,
    flags: u8,
    window: u16,
    payload: &[u8],
) -> Vec<u8> {
    let mut tcp = [0u8; 256];
    let header = TcpHeader::new(src_port, dst_port, seq, ack, flags, window);
    let tcp_len = header
        .encode(GW_IP, OUR_IP, payload, &mut tcp)
        .expect("segment TCP vừa đệm");
    let mut ip = [0u8; 320];
    let ip_len = Ipv4Header::new(IP_PROTO_TCP, GW_IP, OUR_IP, tcp_len)
        .encode(&mut ip)
        .expect("IPv4 vừa đệm");
    ip[ip_len..ip_len + tcp_len].copy_from_slice(&tcp[..tcp_len]);
    let mut frame = [0u8; 384];
    let len = EthernetFrame {
        header: EthHeader::new(OUR_MAC, GW_MAC, ETHERTYPE_IPV4),
        payload: &ip[..ip_len + tcp_len],
    }
    .encode(&mut frame)
    .expect("frame TCP vừa đệm");
    frame[..len].to_vec()
}

fn parse_tcp(frame: &[u8]) -> Option<(TcpHeader, Vec<u8>)> {
    let eth = EthernetFrame::parse(frame).ok()?;
    if eth.header.ethertype != ETHERTYPE_IPV4 {
        return None;
    }
    let ip = Ipv4Header::parse(eth.payload, true).ok()?;
    if ip.header.protocol != IP_PROTO_TCP {
        return None;
    }
    let seg = TcpHeader::parse(ip.header.src, ip.header.dst, ip.payload(), true).ok()?;
    Some((seg.header, seg.payload().to_vec()))
}

fn tcp_sent(
    pump: &FakePump,
    from: usize,
    src_port: u16,
    dst_port: u16,
) -> Vec<(TcpHeader, Vec<u8>)> {
    pump.sent()[from..]
        .iter()
        .filter_map(|frame| parse_tcp(frame))
        .filter(|(header, _)| header.src_port == src_port && header.dst_port == dst_port)
        .collect()
}

// ---------------------------------------------------------------------------------------------
// Tiện ích gọi `socket.vidl`
// ---------------------------------------------------------------------------------------------

fn socket_call(
    server: &mut SocketServer<FakePump>,
    client: u64,
    info: u64,
    mr: [u64; 4],
    buf: Option<&mut [u8]>,
) -> u32 {
    let label = (info & u64::from(socket::LABEL_MASK)) as u32;
    let length = ((info >> socket::INFO_LENGTH_SHIFT) & 0x7f) as u8;
    server.handle(client, label, length, &mr, buf)
}

fn open(server: &mut SocketServer<FakePump>, client: u64, proto: u32) -> u32 {
    let (info, mr) = socket::encode_open(proto, 0);
    let word = socket_call(server, client, info, mr, None);
    assert_eq!(reply_status(word), 0, "open phải thành công");
    let handle = reply_value(word);
    assert!(handle > 0);
    handle
}

fn listen(
    server: &mut SocketServer<FakePump>,
    client: u64,
    handle: u32,
    port: u32,
    backlog: u32,
) -> u32 {
    let (info, mr) = socket::encode_listen(handle, port, backlog);
    socket_call(server, client, info, mr, None)
}

fn accept(server: &mut SocketServer<FakePump>, client: u64, handle: u32) -> u32 {
    let (info, mr) = socket::encode_accept(handle);
    socket_call(server, client, info, mr, None)
}

fn poll(server: &mut SocketServer<FakePump>, client: u64, handle: u32) -> u32 {
    let (info, mr) = socket::encode_poll(handle);
    socket_call(server, client, info, mr, None)
}

fn close(server: &mut SocketServer<FakePump>, client: u64, handle: u32) -> u32 {
    let (info, mr) = socket::encode_close(handle);
    socket_call(server, client, info, mr, None)
}

fn send(server: &mut SocketServer<FakePump>, client: u64, handle: u32, payload: &[u8]) -> u32 {
    let (info, mr) = socket::encode_send(handle, payload.len() as u32);
    let mut buf = [0u8; 128];
    buf[..payload.len()].copy_from_slice(payload);
    socket_call(server, client, info, mr, Some(&mut buf))
}

fn recv(server: &mut SocketServer<FakePump>, client: u64, handle: u32, len: u32) -> (u32, Vec<u8>) {
    let (info, mr) = socket::encode_recv(handle, len);
    let mut buf = [0u8; 128];
    let word = socket_call(server, client, info, mr, Some(&mut buf));
    let status = reply_status(word);
    let count = reply_value(word) as usize;
    (status, buf[..count.min(buf.len())].to_vec())
}

fn up_server() -> SocketServer<FakePump> {
    let mut server = SocketServer::with_timeouts(FakePump::new(), IO_TIMEOUT, ARP_TIMEOUT);
    server.stack_mut().pump_mut().push(&dhcp_frame(DHCPOFFER));
    server.stack_mut().pump_mut().push(&dhcp_frame(DHCPACK));
    server.bring_up(XID, budget()).expect("lease DHCP");
    server
}

fn push(server: &mut SocketServer<FakePump>, frame: &[u8]) {
    server.stack_mut().pump_mut().push(frame);
}

fn pump_net(server: &mut SocketServer<FakePump>) -> usize {
    server.poll_network()
}

/// Bắt tay 3 bước tới đúng cổng `dst_port` từ peer `src_port` với `iss`; trả `iss` của server
/// (đọc từ SYN+ACK thật).
fn handshake_port(
    server: &mut SocketServer<FakePump>,
    dst_port: u16,
    src_port: u16,
    peer_iss: u32,
) -> u32 {
    let before = server.stack().pump().sent().len();
    push(
        server,
        &tcp_frame(src_port, dst_port, peer_iss, 0, FLAG_SYN, 4096, &[]),
    );
    let processed = pump_net(server);
    assert_eq!(processed, 1, "SYN phải được demux vào listener đúng cổng");
    let frames = tcp_sent(server.stack().pump(), before, dst_port, src_port);
    let synack = frames
        .iter()
        .find(|(header, _)| header.flags == FLAG_SYN | FLAG_ACK)
        .expect("listener đúng cổng phải trả SYN+ACK");
    assert_eq!(synack.0.ack, peer_iss.wrapping_add(1));
    let server_iss = synack.0.seq;
    push(
        server,
        &tcp_frame(
            src_port,
            dst_port,
            peer_iss.wrapping_add(1),
            server_iss.wrapping_add(1),
            FLAG_ACK,
            4096,
            &[],
        ),
    );
    assert_eq!(pump_net(server), 1, "ACK thứ ba phải vào hàng chờ accept");
    server_iss
}

/// Bắt tay 3 bước tới cổng mặc định [`SERVER_PORT`] (khuôn cũ của các ca `KT-844b`).
fn handshake(server: &mut SocketServer<FakePump>, src_port: u16, peer_iss: u32) -> u32 {
    handshake_port(server, SERVER_PORT, src_port, peer_iss)
}

// =============================================================================================
// Ca 1 — listen/accept non-blocking, send/recv/FIN/poll/close, cổng trùng ⇒ Busy
// =============================================================================================

#[test]
fn listen_accept_echo_close_va_poll() {
    println!("# listen 01: listen/accept/echo/poll/close");
    let mut server = up_server();
    let listener = open(&mut server, 5, PROTO_TCP);
    assert_eq!(
        listen(&mut server, 5, listener, u32::from(SERVER_PORT), 4),
        0,
        "listen phải OK"
    );
    let session = server.session(0).expect("ô listener");
    assert_eq!(session.state, SessionState::Listening);
    assert!(matches!(session.tcp, TcpResource::Listener(_)));
    let tcp = server.listener_at(0).expect("listener phải giữ TcpServer");
    assert_eq!(tcp.port(), SERVER_PORT);
    assert_eq!(tcp.config().backlog, 4);
    assert_eq!(tcp.config().rcv_window as usize, RCV_BUF_CAP);
    assert_eq!(tcp.config().max_payload, DEFAULT_MSS);
    // Hàng chờ rỗng ⇒ non-blocking: OK | (0 << 8) — không có mã END/WouldBlock trong spec.
    let empty = accept(&mut server, 5, listener);
    assert_eq!(reply_status(empty), 0, "accept rỗng không phải lỗi");
    assert_eq!(reply_value(empty), 0, "chưa có handle nào được cấp");
    // Cùng cổng ở listener khác ⇒ Busy (14), không có AlreadyExists.
    let other = open(&mut server, 5, PROTO_TCP);
    assert_eq!(
        reply_status(listen(&mut server, 5, other, u32::from(SERVER_PORT), 2)),
        14,
        "trùng cổng listen ⇒ Busy"
    );
    assert_eq!(reply_status(close(&mut server, 5, other)), 0);

    let peer_iss = 0x3000_0000u32;
    let server_iss = handshake(&mut server, 40_000, peer_iss);
    assert_eq!(server.listener_at(0).expect("listener").pending(), 1);
    // poll(listener): READABLE (có kết nối chờ), không WRITABLE/CLOSED.
    let mask = poll(&mut server, 5, listener);
    assert_eq!(reply_status(mask), 0);
    assert_eq!(
        reply_value(mask),
        POLL_READABLE,
        "listener chỉ READABLE khi pending()>0"
    );

    // accept: cấp handle mới đơn điệu tăng, cùng badge, Connected, value = handle.
    let accepted = accept(&mut server, 5, listener);
    assert_eq!(reply_status(accepted), 0, "accept phải OK");
    let conn = reply_value(accepted);
    assert!(conn > listener, "handle mới phải đơn điệu tăng");
    {
        let session = server.session(1).expect("ô kết nối server-side");
        assert_eq!(session.client, 5, "cùng badge của listener");
        assert_eq!(session.handle, conn);
        assert_eq!(session.state, SessionState::Connected);
        assert_eq!(session.peer_ip, GW_IP);
        assert_eq!(session.peer_port, 40_000);
        assert!(matches!(session.tcp, TcpResource::Server(_)));
    }
    // Listener vẫn sống sau accept; hàng chờ rỗng ⇒ poll(listener) = 0.
    let mask = poll(&mut server, 5, listener);
    assert_eq!(reply_status(mask), 0);
    assert_eq!(reply_value(mask), 0, "hàng chờ đã rỗng");

    // `send` phía server-side: PSH|ACK + payload "reply".
    let before = server.stack().pump().sent().len();
    assert_eq!(reply_status(send(&mut server, 5, conn, b"reply")), 0);
    let frames = tcp_sent(server.stack().pump(), before, SERVER_PORT, 40_000);
    let (header, payload) = frames
        .iter()
        .find(|(header, _)| header.flags == FLAG_ACK | FLAG_PSH)
        .expect("phải gửi PSH|ACK");
    assert_eq!(payload.as_slice(), b"reply");
    assert_eq!(header.ack, peer_iss.wrapping_add(1));

    // Peer gửi dữ liệu: demux tới ServerConn đã accept (không vào listener).
    push(
        &mut server,
        &tcp_frame(
            40_000,
            SERVER_PORT,
            peer_iss.wrapping_add(1),
            server_iss.wrapping_add(1),
            FLAG_ACK | FLAG_PSH,
            4096,
            b"hello",
        ),
    );
    assert_eq!(pump_net(&mut server), 1);
    // Đọc mở lại cửa sổ ⇒ ACK window_update với cửa sổ đầy.
    let before = server.stack().pump().sent().len();
    let (status, data) = recv(&mut server, 5, conn, 16);
    assert_eq!(status, 0, "recv phải OK");
    assert_eq!(data, b"hello");
    let frames = tcp_sent(server.stack().pump(), before, SERVER_PORT, 40_000);
    assert!(
        frames
            .iter()
            .any(|(header, payload)| header.flags == FLAG_ACK
                && payload.is_empty()
                && header.window == RCV_BUF_CAP as u16),
        "đọc hết đệm phải gửi window_update với cửa sổ {RCV_BUF_CAP}"
    );
    // Hàng đợi vẫn rỗng, accept vẫn non-blocking.
    let empty = accept(&mut server, 5, listener);
    assert_eq!(reply_status(empty), 0);
    assert_eq!(reply_value(empty), 0);

    // Peer FIN ⇒ recv đọc cạn đệm rồi báo EOF (0) + poll CLOSED.
    push(
        &mut server,
        &tcp_frame(
            40_000,
            SERVER_PORT,
            peer_iss.wrapping_add(1 + 5),
            server_iss.wrapping_add(1),
            FLAG_FIN | FLAG_ACK,
            4096,
            &[],
        ),
    );
    assert_eq!(pump_net(&mut server), 1);
    let (status, data) = recv(&mut server, 5, conn, 16);
    assert_eq!(status, 0, "EOF phải OK | 0");
    assert!(data.is_empty(), "FIN không mang dữ liệu");
    assert_eq!(
        server.session(1).map(|s| s.state),
        Some(SessionState::Closed)
    );
    let mask = poll(&mut server, 5, conn);
    assert_eq!(reply_status(mask), 0);
    assert_eq!(reply_value(mask) & POLL_CLOSED, POLL_CLOSED, "phải CLOSED");

    // close(conn) giải phóng ô; close(listener) giải phóng cổng.
    assert_eq!(reply_status(close(&mut server, 5, conn)), 0);
    assert_eq!(server.live_sessions(), 1);
    assert_eq!(reply_status(close(&mut server, 5, listener)), 0);
    assert_eq!(server.live_sessions(), 0);
}

// =============================================================================================
// Ca 2 — 12 vòng open→listen→accept→send/recv→close trên MAX_SESSIONS=4 (slot-reuse)
// =============================================================================================

#[test]
fn listen_accept_reuse_muoi_hai_vong() {
    println!("# listen 02: slot-reuse 12 vòng");
    let mut server = up_server();
    let mut last_handle = 0u32;
    for round in 0..12u32 {
        let listener = open(&mut server, 7, PROTO_TCP);
        assert!(listener > last_handle, "handle đơn điệu tăng");
        last_handle = listener;
        assert_eq!(
            listen(&mut server, 7, listener, u32::from(SERVER_PORT), 4),
            0,
            "vòng {round}: listen cùng cổng phải OK sau khi listener trước đã đóng"
        );
        let src_port = 41_000 + round as u16;
        let peer_iss = 0x5000_0000u32.wrapping_add(round * 0x1000);
        let server_iss = handshake(&mut server, src_port, peer_iss);
        let accepted = accept(&mut server, 7, listener);
        assert_eq!(reply_status(accepted), 0, "vòng {round}: accept OK");
        let conn = reply_value(accepted);
        assert!(conn > listener);
        assert!(conn > last_handle, "handle nhận kết nối đơn điệu tăng");
        last_handle = conn;

        // Peer gửi "ping" → server recv đúng 4 byte → echo "pong".
        push(
            &mut server,
            &tcp_frame(
                src_port,
                SERVER_PORT,
                peer_iss.wrapping_add(1),
                server_iss.wrapping_add(1),
                FLAG_ACK | FLAG_PSH,
                4096,
                b"ping",
            ),
        );
        assert_eq!(pump_net(&mut server), 1);
        let (status, data) = recv(&mut server, 7, conn, 8);
        assert_eq!(status, 0);
        assert_eq!(data, b"ping");
        assert_eq!(reply_status(send(&mut server, 7, conn, b"pong")), 0);

        // Peer FIN → EOF → close cả hai handle.
        push(
            &mut server,
            &tcp_frame(
                src_port,
                SERVER_PORT,
                peer_iss.wrapping_add(1 + 4),
                server_iss.wrapping_add(1),
                FLAG_FIN | FLAG_ACK,
                4096,
                &[],
            ),
        );
        assert_eq!(pump_net(&mut server), 1);
        let (status, data) = recv(&mut server, 7, conn, 8);
        assert_eq!(status, 0);
        assert!(data.is_empty());
        assert_eq!(reply_status(close(&mut server, 7, conn)), 0);
        assert_eq!(reply_status(close(&mut server, 7, listener)), 0);
        assert_eq!(server.live_sessions(), 0, "vòng {round}: 0 leak ô phiên");
    }
    let stats = server.stats();
    assert_eq!(stats.listens, 12, "mọi listen thành công được đếm");
    assert_eq!(stats.accepts, 12, "mọi accept thành công được đếm");
}

// =============================================================================================
// Ca 3 — bảng đầy ⇒ Busy TRƯỚC khi pop (không mất kết nối); còn ô thì accept được
// =============================================================================================

#[test]
fn accept_bang_day_busy_khong_pop() {
    println!("# listen 03: accept đầy bảng ⇒ Busy, không pop");
    let mut server = up_server();
    let listener = open(&mut server, 9, PROTO_TCP);
    assert_eq!(
        listen(&mut server, 9, listener, u32::from(SERVER_PORT), 4),
        0
    );
    // Lấp 3 ô còn lại.
    let mut fillers = Vec::new();
    for _ in 0..MAX_SESSIONS - 1 {
        fillers.push(open(&mut server, 9, PROTO_ICMP));
    }
    assert_eq!(server.live_sessions(), MAX_SESSIONS);
    let peer_iss = 0x6000_0000u32;
    let _server_iss = handshake(&mut server, 42_000, peer_iss);
    assert_eq!(server.listener_at(0).expect("listener").pending(), 1);
    // Bảng đầy: Busy (14), kết nối phải còn trong hàng chờ.
    let blocked = accept(&mut server, 9, listener);
    assert_eq!(reply_status(blocked), 14, "bảng đầy ⇒ Busy");
    assert_eq!(reply_value(blocked), 0);
    assert_eq!(
        server.listener_at(0).expect("listener").pending(),
        1,
        "không được pop khi bảng đầy"
    );
    assert_eq!(server.live_sessions(), MAX_SESSIONS);
    // Giải phóng một ô ⇒ accept lấy đúng kết nối còn nguyên.
    assert_eq!(reply_status(close(&mut server, 9, fillers[0])), 0);
    let accepted = accept(&mut server, 9, listener);
    assert_eq!(reply_status(accepted), 0, "còn ô ⇒ accept OK");
    assert!(reply_value(accepted) > 0);
    assert_eq!(
        server.listener_at(0).map(|listener| listener.pending()),
        Some(0)
    );
    assert_eq!(server.live_sessions(), MAX_SESSIONS);
}

// =============================================================================================
// Ca 4 — validate listen/accept (mã ABI có tên) và đóng listener giải phóng cổng
// =============================================================================================

#[test]
fn listen_accept_kiem_bien_va_ma_loi() {
    println!("# listen 04: validate listen/accept + lỗi có tên");
    // Chưa bring_up ⇒ IllegalOperation (17).
    let mut unconfigured = SocketServer::with_timeouts(FakePump::new(), IO_TIMEOUT, ARP_TIMEOUT);
    let handle = open(&mut unconfigured, 1, PROTO_TCP);
    assert_eq!(
        reply_status(listen(&mut unconfigured, 1, handle, 8080, 2)),
        17,
        "chưa có lease ⇒ IllegalOperation"
    );

    let mut server = up_server();
    let tcp = open(&mut server, 1, PROTO_TCP);
    let icmp = open(&mut server, 1, PROTO_ICMP);
    // Badge khác ⇒ InvalidCapability (1).
    assert_eq!(
        reply_status(listen(&mut server, 2, tcp, 8080, 2)),
        1,
        "sai badge ⇒ InvalidCapability"
    );
    // proto ICMP ⇒ InvalidArgument (5).
    assert_eq!(
        reply_status(listen(&mut server, 1, icmp, 8080, 2)),
        5,
        "listen trên phiên ICMP ⇒ InvalidArgument"
    );
    // port sai ⇒ InvalidArgument.
    for port in [0u32, 65536, u32::MAX] {
        assert_eq!(
            reply_status(listen(&mut server, 1, tcp, port, 2)),
            5,
            "port {port} phải InvalidArgument"
        );
    }
    // backlog 0 ⇒ InvalidArgument; backlog lớn được kẹp về MAX_SYN_BACKLOG.
    assert_eq!(
        reply_status(listen(&mut server, 1, tcp, 8080, 0)),
        5,
        "backlog 0 ⇒ InvalidArgument"
    );
    assert_eq!(
        listen(&mut server, 1, tcp, 8080, 99),
        0,
        "backlog lớn phải được kẹp, không lỗi"
    );
    assert_eq!(
        server.listener_at(0).expect("listener").config().backlog,
        MAX_SYN_BACKLOG,
        "backlog = min(MAX_SYN_BACKLOG)"
    );
    // Gọi listen lần hai trên cùng handle (đã Listening) ⇒ InvalidArgument (5).
    assert_eq!(
        reply_status(listen(&mut server, 1, tcp, 8081, 2)),
        5,
        "listen khi không còn Opened ⇒ InvalidArgument"
    );
    // accept trên phiên Opened/không phải listener ⇒ InvalidArgument; sai badge ⇒ 1.
    assert_eq!(reply_status(accept(&mut server, 1, icmp)), 5);
    assert_eq!(reply_status(accept(&mut server, 2, tcp)), 1);
    // accept rỗng ⇒ OK 0 (non-blocking).
    let empty = accept(&mut server, 1, tcp);
    assert_eq!(reply_status(empty), 0);
    assert_eq!(reply_value(empty), 0);
    // Đóng listener ⇒ cổng được giải phóng; listen lại cùng cổng trên handle mới OK.
    assert_eq!(reply_status(close(&mut server, 1, tcp)), 0);
    let tcp2 = open(&mut server, 1, PROTO_TCP);
    assert_eq!(
        listen(&mut server, 1, tcp2, 8080, 2),
        0,
        "đóng listener trước phải giải phóng cổng"
    );
}

// =============================================================================================
// Ca 5 — demux: 4-tuple ưu tiên ServerConn, gói lạc ⇒ RST, gói rác bị bỏ an toàn
// =============================================================================================

#[test]
fn demux_uu_tien_server_conn_va_goi_lac() {
    println!("# listen 05: demux 4-tuple + gói lạc + gói rác");
    let mut server = up_server();
    let listener = open(&mut server, 3, PROTO_TCP);
    assert_eq!(
        listen(&mut server, 3, listener, u32::from(SERVER_PORT), 4),
        0
    );
    let peer_iss = 0x7000_0000u32;
    let server_iss = handshake(&mut server, 43_000, peer_iss);
    let accepted = accept(&mut server, 3, listener);
    assert_eq!(reply_status(accepted), 0);
    let conn = reply_value(accepted);

    // Dữ liệu trên 4-tuple đã accept phải tới ServerConn (và không tạo kết nối mới).
    push(
        &mut server,
        &tcp_frame(
            43_000,
            SERVER_PORT,
            peer_iss.wrapping_add(1),
            server_iss.wrapping_add(1),
            FLAG_ACK | FLAG_PSH,
            4096,
            b"abc",
        ),
    );
    assert_eq!(pump_net(&mut server), 1);
    let (status, data) = recv(&mut server, 3, conn, 8);
    assert_eq!(status, 0);
    assert_eq!(data, b"abc");

    // Đóng conn phía server, 4-tuple cũ giờ là lạ ⇒ gói dữ liệu lạc nhận RST|ACK.
    assert_eq!(reply_status(close(&mut server, 3, conn)), 0);
    let before = server.stack().pump().sent().len();
    push(
        &mut server,
        &tcp_frame(
            43_000,
            SERVER_PORT,
            peer_iss.wrapping_add(1 + 3),
            server_iss.wrapping_add(1),
            FLAG_ACK | FLAG_PSH,
            4096,
            b"late",
        ),
    );
    assert_eq!(pump_net(&mut server), 1);
    let frames = tcp_sent(server.stack().pump(), before, SERVER_PORT, 43_000);
    assert!(
        frames
            .iter()
            .any(|(header, _)| header.flags == FLAG_RST | FLAG_ACK),
        "gói lạc tới cổng listen ⇒ RST|ACK"
    );

    // Cùng 4-tuple với ISN mới: SYN mới được chấp nhận (listener còn sống).
    let before = server.stack().pump().sent().len();
    push(
        &mut server,
        &tcp_frame(43_000, SERVER_PORT, 0x7100_0000, 0, FLAG_SYN, 4096, &[]),
    );
    assert_eq!(pump_net(&mut server), 1);
    let synack = tcp_sent(server.stack().pump(), before, SERVER_PORT, 43_000)
        .into_iter()
        .find(|(header, _)| header.flags == FLAG_SYN | FLAG_ACK)
        .expect("SYN mới trên 4-tuple cũ phải nhận SYN+ACK");
    push(
        &mut server,
        &tcp_frame(
            43_000,
            SERVER_PORT,
            0x7100_0001,
            synack.0.seq.wrapping_add(1),
            FLAG_ACK,
            4096,
            &[],
        ),
    );
    assert_eq!(pump_net(&mut server), 1);
    assert_eq!(server.listener_at(0).expect("listener").pending(), 1);
    let accepted = accept(&mut server, 3, listener);
    assert_eq!(reply_status(accepted), 0);
    assert!(reply_value(accepted) > 0);

    // Gói rác/sai độ dài bị bỏ an toàn, không panic, không đổi bảng.
    let live = server.live_sessions();
    push(&mut server, &[0u8; 7]);
    push(&mut server, &[0xffu8; 64]);
    let _ = pump_net(&mut server);
    assert_eq!(server.live_sessions(), live, "gói rác không đổi bảng phiên");
}

// =============================================================================================
// **`KT-851`** — đa listener: ≥2 cổng cùng lúc, accept đúng listener/handle, đóng/mở lại,
// MAX_SESSIONS=4 dùng chung cho mọi listener (đỏ-trước: `listen` cổng 2 từng trả `Busy` 14)
// =============================================================================================

const SECOND_PORT: u16 = 46_001;
const THIRD_PORT: u16 = 46_002;

#[test]
fn listen_hai_cong_khac_nhau_cung_luc_accept_dung_listener() {
    println!("# listen 07: hai listener khác cổng cùng lúc");
    let mut server = up_server();
    let first = open(&mut server, 5, PROTO_TCP);
    assert_eq!(
        listen(&mut server, 5, first, u32::from(SERVER_PORT), 4),
        0,
        "listener thứ nhất phải OK"
    );
    let second = open(&mut server, 5, PROTO_TCP);
    // ĐỎ-TRƯỚC (`KT-851`): mã cũ chỉ có một ô `TcpServer` nên cổng thứ hai (khác cổng) trả
    // `Busy` (14) dù hàng phiên còn trống. Đa listener phải cho cả hai sống đồng thời.
    assert_eq!(
        listen(&mut server, 5, second, u32::from(SECOND_PORT), 4),
        0,
        "listen cổng thứ hai khác cổng phải OK (netsrv giữ ≥2 listener)"
    );
    assert_eq!(
        server.session(0).map(|s| s.state),
        Some(SessionState::Listening)
    );
    assert_eq!(
        server.session(1).map(|s| s.state),
        Some(SessionState::Listening)
    );
    assert_eq!(
        server.listener_at(0).map(|tcp| tcp.port()),
        Some(SERVER_PORT),
        "listener ô 0 vẫn ở cổng thứ nhất"
    );
    assert_eq!(
        server.listener_at(1).map(|tcp| tcp.port()),
        Some(SECOND_PORT),
        "listener ô 1 ở cổng thứ hai"
    );

    // Trùng cổng giữa hai listener vẫn `Busy` (14) như cũ.
    let third = open(&mut server, 5, PROTO_TCP);
    assert_eq!(
        reply_status(listen(&mut server, 5, third, u32::from(SECOND_PORT), 2)),
        14,
        "trùng cổng thứ hai ⇒ Busy"
    );
    assert_eq!(
        reply_status(listen(&mut server, 5, third, u32::from(SERVER_PORT), 2)),
        14,
        "trùng cổng thứ nhất ⇒ Busy"
    );
    assert_eq!(reply_status(close(&mut server, 5, third)), 0);

    // Kết nối tới cổng thứ hai chỉ vào hàng chờ của listener thứ hai.
    let peer_iss = 0x8000_0000u32;
    let server_iss = handshake_port(&mut server, SECOND_PORT, 44_000, peer_iss);
    assert_eq!(
        server.listener_at(0).expect("listener 1").pending(),
        0,
        "kết nối cổng 2 không được lẫn vào listener cổng 1"
    );
    assert_eq!(server.listener_at(1).expect("listener 2").pending(), 1);
    let mask = poll(&mut server, 5, first);
    assert_eq!(reply_status(mask), 0);
    assert_eq!(
        reply_value(mask),
        0,
        "poll(listener 1) không thấy kết nối của listener 2"
    );
    let mask = poll(&mut server, 5, second);
    assert_eq!(reply_status(mask), 0);
    assert_eq!(reply_value(mask) & POLL_READABLE, POLL_READABLE);

    // accept(handle listener 1) khi listener 2 có kết nối chờ: rỗng ⇒ OK|0, không lấy nhầm.
    let empty = accept(&mut server, 5, first);
    assert_eq!(reply_status(empty), 0);
    assert_eq!(
        reply_value(empty),
        0,
        "accept chỉ lấy từ đúng listener handle"
    );
    assert_eq!(
        server.listener_at(1).expect("listener 2").pending(),
        1,
        "accept nhầm không được pop kết nối của listener 2"
    );
    let accepted2 = accept(&mut server, 5, second);
    assert_eq!(reply_status(accepted2), 0, "accept listener 2 phải OK");
    let conn2 = reply_value(accepted2);
    assert!(conn2 > 0, "accept phải cấp handle mới");
    assert_eq!(
        server.session(2).map(|s| (s.peer_port, s.state)),
        Some((44_000, SessionState::Connected))
    );

    // Kết nối tới cổng thứ nhất vào đúng listener thứ nhất.
    let server_iss1 = handshake_port(&mut server, SERVER_PORT, 40_000, 0x8100_0000);
    let accepted1 = accept(&mut server, 5, first);
    assert_eq!(reply_status(accepted1), 0, "accept listener 1 phải OK");
    let conn1 = reply_value(accepted1);
    assert!(conn1 > conn2, "handle kết nối đơn điệu tăng");
    assert_eq!(
        server.session(3).map(|s| (s.peer_port, s.state)),
        Some((40_000, SessionState::Connected))
    );

    // Mỗi kết nối trả lời trên đúng cổng nguồn của listener nó thuộc về.
    let before = server.stack().pump().sent().len();
    assert_eq!(reply_status(send(&mut server, 5, conn1, b"one")), 0);
    let frames1 = tcp_sent(server.stack().pump(), before, SERVER_PORT, 40_000);
    assert!(frames1
        .iter()
        .any(|(header, payload)| header.flags == FLAG_ACK | FLAG_PSH && payload == b"one"));
    assert!(
        tcp_sent(server.stack().pump(), before, SECOND_PORT, 40_000).is_empty(),
        "không trả lời nhầm cổng của listener kia"
    );
    let before = server.stack().pump().sent().len();
    assert_eq!(reply_status(send(&mut server, 5, conn2, b"two")), 0);
    let frames2 = tcp_sent(server.stack().pump(), before, SECOND_PORT, 44_000);
    assert!(frames2
        .iter()
        .any(|(header, payload)| header.flags == FLAG_ACK | FLAG_PSH && payload == b"two"));

    // Dữ liệu peer tới mỗi kết nối đi đúng ServerConn của nó.
    push(
        &mut server,
        &tcp_frame(
            44_000,
            SECOND_PORT,
            peer_iss.wrapping_add(1),
            server_iss.wrapping_add(1),
            FLAG_ACK | FLAG_PSH,
            4096,
            b"hi2",
        ),
    );
    assert_eq!(pump_net(&mut server), 1);
    let (status, data) = recv(&mut server, 5, conn2, 8);
    assert_eq!(status, 0);
    assert_eq!(data, b"hi2");
    push(
        &mut server,
        &tcp_frame(
            40_000,
            SERVER_PORT,
            0x8100_0000u32.wrapping_add(1),
            server_iss1.wrapping_add(1),
            FLAG_ACK | FLAG_PSH,
            4096,
            b"hi1",
        ),
    );
    assert_eq!(pump_net(&mut server), 1);
    let (status, data) = recv(&mut server, 5, conn1, 8);
    assert_eq!(status, 0);
    assert_eq!(data, b"hi1");

    // Đóng listener thứ nhất giải phóng cổng + ô listener; listener thứ hai vẫn sống.
    assert_eq!(reply_status(close(&mut server, 5, first)), 0);
    let reopened = open(&mut server, 5, PROTO_TCP);
    assert_eq!(
        listen(&mut server, 5, reopened, u32::from(THIRD_PORT), 2),
        0,
        "mở cổng thứ ba sau khi đóng listener thứ nhất phải OK (tái dùng ô listener)"
    );
    assert_eq!(
        server.listener_at(1).map(|tcp| tcp.port()),
        Some(SECOND_PORT),
        "listener thứ hai vẫn giữ cổng của nó"
    );
    // Đóng nốt hai listener + kết nối ⇒ 0 rò rỉ ô.
    assert_eq!(reply_status(close(&mut server, 5, reopened)), 0);
    assert_eq!(reply_status(close(&mut server, 5, second)), 0);
    assert_eq!(reply_status(close(&mut server, 5, conn1)), 0);
    assert_eq!(reply_status(close(&mut server, 5, conn2)), 0);
    assert_eq!(server.live_sessions(), 0, "không rò rỉ ô phiên");
}

#[test]
fn hai_listener_dung_chung_max_sessions_va_tran_listener() {
    println!("# listen 08: MAX_SESSIONS=4 dùng chung + trần số listener");
    let mut server = up_server();
    let first = open(&mut server, 7, PROTO_TCP);
    let second = open(&mut server, 7, PROTO_TCP);
    assert_eq!(listen(&mut server, 7, first, u32::from(SERVER_PORT), 4), 0);
    assert_eq!(listen(&mut server, 7, second, u32::from(SECOND_PORT), 4), 0);
    // Hai listener sống + còn 2 ô phiên. Handle thứ ba mở được nhưng listener thứ ba không
    // được vì trần listener cố định (busy, fail-closed — không đè lên listener đang sống).
    let third = open(&mut server, 7, PROTO_TCP);
    assert_eq!(
        reply_status(listen(&mut server, 7, third, u32::from(THIRD_PORT), 2)),
        14,
        "trần 2 listener ⇒ listener thứ ba Busy"
    );
    assert_eq!(
        server.session(2).map(|s| s.state),
        Some(SessionState::Opened)
    );
    assert_eq!(server.live_sessions(), 3);
    assert_eq!(reply_status(close(&mut server, 7, third)), 0);

    // Hai kết nối (mỗi listener một cái) ⇒ đủ 4 phiên: 2 Listening + 2 Connected.
    let _iss_a = handshake_port(&mut server, SERVER_PORT, 45_000, 0x9000_0000);
    let _iss_b = handshake_port(&mut server, SECOND_PORT, 45_001, 0x9001_0000);
    let accepted_a = accept(&mut server, 7, first);
    assert_eq!(reply_status(accepted_a), 0);
    let conn_a = reply_value(accepted_a);
    let accepted_b = accept(&mut server, 7, second);
    assert_eq!(reply_status(accepted_b), 0);
    let conn_b = reply_value(accepted_b);
    assert_eq!(server.live_sessions(), MAX_SESSIONS);

    // Kết nối thứ tư chờ trong listener thứ nhất: bảng đầy ⇒ Busy (14), không pop.
    let _iss_c = handshake_port(&mut server, SERVER_PORT, 45_002, 0x9002_0000);
    assert_eq!(server.listener_at(0).expect("listener").pending(), 1);
    let blocked = accept(&mut server, 7, first);
    assert_eq!(reply_status(blocked), 14, "bảng đầy ⇒ Busy");
    assert_eq!(reply_value(blocked), 0);
    assert_eq!(
        server.listener_at(0).expect("listener").pending(),
        1,
        "không pop khi bảng đầy"
    );
    assert_eq!(server.live_sessions(), MAX_SESSIONS);

    // Giải phóng một ô ⇒ accept lấy đúng kết nối còn nguyên; đóng nốt ⇒ 0 rò rỉ.
    assert_eq!(reply_status(close(&mut server, 7, conn_a)), 0);
    let accepted_c = accept(&mut server, 7, first);
    assert_eq!(reply_status(accepted_c), 0, "còn ô ⇒ accept OK");
    let conn_c = reply_value(accepted_c);
    assert!(conn_c > 0);
    assert_eq!(server.live_sessions(), MAX_SESSIONS);
    assert_eq!(reply_status(close(&mut server, 7, conn_b)), 0);
    assert_eq!(reply_status(close(&mut server, 7, conn_c)), 0);
    assert_eq!(reply_status(close(&mut server, 7, first)), 0);
    assert_eq!(reply_status(close(&mut server, 7, second)), 0);
    assert_eq!(server.live_sessions(), 0, "không rò rỉ ô phiên");
}

#[test]
fn doi_o_conn_sang_du_phong_khi_mo_listener_thu_hai() {
    println!("# listen 09: 1 listener + 3 conn → dời conn sang ô dự phòng → listener 2");
    let mut server = up_server();
    let first = open(&mut server, 11, PROTO_TCP);
    assert_eq!(listen(&mut server, 11, first, u32::from(SERVER_PORT), 4), 0);
    // 3 kết nối lần lượt: hàng chờ accept của TcpServer chỉ 2 ô nên phải accept ngay sau mỗi
    // bắt tay (2 ô dự phòng + 1 ô lớn còn trống của TcpStore).
    let peers = [46_000u16, 46_001, 46_002];
    let iss = [0xa000_0000u32, 0xa001_0000, 0xa002_0000];
    let mut server_iss = Vec::new();
    let mut conns = Vec::new();
    for (peer, iss) in peers.iter().zip(iss) {
        server_iss.push(handshake_port(&mut server, SERVER_PORT, *peer, iss));
        let accepted = accept(&mut server, 11, first);
        assert_eq!(reply_status(accepted), 0);
        let handle = reply_value(accepted);
        assert!(handle > 0, "accept phải cấp handle");
        conns.push(handle);
    }
    assert_eq!(server.live_sessions(), MAX_SESSIONS);
    // Đóng conn đầu (ô dự phòng 0) rồi mở handle mới; listener thứ hai phải mở được bằng cách
    // dời conn thứ ba (đang nằm trong ô lớn 1) sang ô dự phòng vừa trống.
    assert_eq!(reply_status(close(&mut server, 11, conns[0])), 0);
    let second = open(&mut server, 11, PROTO_TCP);
    assert_eq!(
        listen(&mut server, 11, second, u32::from(SECOND_PORT), 4),
        0,
        "listener 2 phải mở được sau khi dời ServerConn khỏi ô lớn"
    );
    assert_eq!(
        server.listener_at(0).map(|tcp| tcp.port()),
        Some(SERVER_PORT)
    );
    assert_eq!(
        server.listener_at(1).map(|tcp| tcp.port()),
        Some(SECOND_PORT)
    );
    assert_eq!(server.live_sessions(), MAX_SESSIONS);
    // Conn thứ ba (đã bị dời ô vật lý) vẫn giữ đúng handle/4-tuple: gửi được và nhận đúng dữ liệu.
    let before = server.stack().pump().sent().len();
    assert_eq!(reply_status(send(&mut server, 11, conns[2], b"moved")), 0);
    let frames = tcp_sent(server.stack().pump(), before, SERVER_PORT, peers[2]);
    assert!(frames
        .iter()
        .any(|(header, payload)| header.flags == FLAG_ACK | FLAG_PSH && payload == b"moved"));
    push(
        &mut server,
        &tcp_frame(
            peers[2],
            SERVER_PORT,
            iss[2].wrapping_add(1),
            server_iss[2].wrapping_add(1),
            FLAG_ACK | FLAG_PSH,
            4096,
            b"still",
        ),
    );
    assert_eq!(pump_net(&mut server), 1);
    let (status, data) = recv(&mut server, 11, conns[2], 8);
    assert_eq!(status, 0);
    assert_eq!(data, b"still", "conn đã dời ô vẫn nhận đúng dữ liệu");

    // Giải phóng một conn (ô dự phòng 1) + một ô phiên rồi accept listener thứ hai.
    assert_eq!(reply_status(close(&mut server, 11, conns[1])), 0);
    let _ = handshake_port(&mut server, SECOND_PORT, 47_000, 0xa100_0000);
    let accepted = accept(&mut server, 11, second);
    assert_eq!(reply_status(accepted), 0, "accept listener 2 sau khi dời ô");
    let conn = reply_value(accepted);
    assert!(conn > 0);
    assert_eq!(server.live_sessions(), MAX_SESSIONS);
    // Đóng nốt: 0 rò rỉ handle/session.
    assert_eq!(reply_status(close(&mut server, 11, conn)), 0);
    assert_eq!(reply_status(close(&mut server, 11, conns[2])), 0);
    assert_eq!(reply_status(close(&mut server, 11, first)), 0);
    assert_eq!(reply_status(close(&mut server, 11, second)), 0);
    assert_eq!(server.live_sessions(), 0, "không rò rỉ ô phiên");
}

// =============================================================================================
// Ca 6 — kích thước bảng phiên có biên (2 ô lớn + 2 dự phòng ≤ 8 KiB; không nới MAX_SESSIONS)
// =============================================================================================

// =============================================================================================
// **`KT-852`** — bảng phiên đầy (1 listener + 3 kết nối đã `accept` = `MAX_SESSIONS=4`): kết
// nối thứ 4 còn trong hàng `accept` phải nhận `HTTP/1.1 503` + `FIN` trên chính `ServerConn`
// của nó; 3 phiên đã `accept` không bị chạm; peer đóng ⇒ ô hàng chờ được thu hồi.
// =============================================================================================

#[test]
fn accept_bang_day_tra_503_tren_conn_cho() {
    println!("# listen 07: bảng đầy ⇒ conn chờ nhận 503 + FIN, không chạm 3 phiên đã accept");
    let mut server = up_server();
    let listener = open(&mut server, 9, PROTO_TCP);
    assert_eq!(
        listen(&mut server, 9, listener, u32::from(SERVER_PORT), 4),
        0
    );
    let mut accepted = Vec::new();
    for i in 0..MAX_SESSIONS - 1 {
        let port = 41_000 + i as u16;
        let _ = handshake(&mut server, port, 0x7000_0000 + i as u32);
        let reply = accept(&mut server, 9, listener);
        assert_eq!(reply_status(reply), 0, "accept {i} phải OK");
        accepted.push(reply_value(reply));
    }
    assert_eq!(server.live_sessions(), MAX_SESSIONS, "bảng phiên đã đầy");
    // Kết nối thứ 4: bắt tay xong nằm trong hàng `accept` (không còn ô phiên/handle).
    let fourth_port = 42_000u16;
    let peer_iss = 0x7100_0000u32;
    let server_iss = handshake(&mut server, fourth_port, peer_iss);
    assert_eq!(server.listener_at(0).expect("listener").pending(), 1);
    // Chưa có dữ liệu ⇒ giữ conn, không gửi gì (không busy-poll/quay vòng trong hàm).
    let before = server.stack().pump().sent().len();
    let _ = pump_net(&mut server);
    assert!(
        tcp_sent(server.stack().pump(), before, SERVER_PORT, fourth_port).is_empty(),
        "chưa có request line ⇒ chưa phản hồi"
    );
    // Request line tới ⇒ 503 + FIN trên chính `ServerConn` thứ 4.
    let request = b"GET /ws?role=remote&id=4 HTTP/1.1\r\nHost: 10.0.2.2\r\n\r\n";
    push(
        &mut server,
        &tcp_frame(
            fourth_port,
            SERVER_PORT,
            peer_iss.wrapping_add(1),
            server_iss.wrapping_add(1),
            FLAG_ACK | FLAG_PSH,
            4096,
            request,
        ),
    );
    let before = server.stack().pump().sent().len();
    assert_eq!(pump_net(&mut server), 1);
    let fin_seq = {
        let frames = tcp_sent(server.stack().pump(), before, SERVER_PORT, fourth_port);
        let (_, resp) = frames
            .iter()
            .find(|(_, payload)| !payload.is_empty())
            .expect("conn thứ 4 phải nhận phản hồi 503");
        assert!(
            resp.starts_with(b"HTTP/1.1 503 Service Unavailable\r\n"),
            "phải là HTTP/1.1 503"
        );
        assert!(
            resp.windows(19).any(|w| w == b"Connection: close\r\n"),
            "503 phải kèm Connection: close"
        );
        let (fin, payload) = frames
            .iter()
            .find(|(header, _)| header.flags & FLAG_FIN != 0)
            .expect("phải gửi FIN sau 503");
        assert!(payload.is_empty(), "FIN không mang payload");
        fin.seq
    };
    assert_eq!(
        server.live_sessions(),
        MAX_SESSIONS,
        "không cấp thêm ô phiên"
    );
    for handle in &accepted {
        assert_eq!(
            reply_status(poll(&mut server, 9, *handle)),
            0,
            "3 phiên đã accept không bị chạm"
        );
    }
    // Peer ACK + FIN ⇒ conn `Closed`, ô hàng chờ được thu hồi.
    push(
        &mut server,
        &tcp_frame(
            fourth_port,
            SERVER_PORT,
            peer_iss.wrapping_add(1 + request.len() as u32),
            fin_seq.wrapping_add(1),
            FLAG_ACK | FLAG_FIN,
            4096,
            &[],
        ),
    );
    let _ = pump_net(&mut server);
    assert_eq!(
        server.listener_at(0).expect("listener").pending(),
        0,
        "conn thứ 4 đóng ⇒ ô hàng chờ được thu hồi"
    );
    assert_eq!(server.live_sessions(), MAX_SESSIONS);
}

#[test]
fn accept_bang_day_het_han_cho_tra_503() {
    println!("# listen 08: hết hạn chờ request (không có dữ liệu) ⇒ vẫn trả 503 + FIN");
    let mut server = up_server();
    let listener = open(&mut server, 9, PROTO_TCP);
    assert_eq!(
        listen(&mut server, 9, listener, u32::from(SERVER_PORT), 4),
        0
    );
    for i in 0..MAX_SESSIONS - 1 {
        let port = 43_000 + i as u16;
        let _ = handshake(&mut server, port, 0x7200_0000 + i as u32);
        assert_eq!(reply_status(accept(&mut server, 9, listener)), 0);
    }
    let fourth_port = 44_000u16;
    let _ = handshake(&mut server, fourth_port, 0x7300_0000);
    assert_eq!(server.listener_at(0).expect("listener").pending(), 1);
    // Chưa tới hạn, chưa có byte ⇒ giữ conn, không gửi 503.
    let before = server.stack().pump().sent().len();
    let _ = pump_net(&mut server);
    assert!(tcp_sent(server.stack().pump(), before, SERVER_PORT, fourth_port).is_empty());
    // Tua đồng hồ quá ngân sách chờ ⇒ 503 + FIN dù chưa có request line.
    let now = server.stack().now();
    server
        .stack_mut()
        .pump_mut()
        .set_now(now.saturating_add(OVERFLOW_WAIT_NS).saturating_add(1));
    let before = server.stack().pump().sent().len();
    let _ = pump_net(&mut server);
    let frames = tcp_sent(server.stack().pump(), before, SERVER_PORT, fourth_port);
    assert!(
        frames
            .iter()
            .any(|(_, payload)| payload.starts_with(b"HTTP/1.1 503 Service Unavailable\r\n")),
        "hết hạn ⇒ phải trả 503"
    );
    assert!(
        frames
            .iter()
            .any(|(header, _)| header.flags & FLAG_FIN != 0),
        "hết hạn ⇒ phải gửi FIN"
    );
    assert_eq!(
        server.live_sessions(),
        MAX_SESSIONS,
        "không cấp thêm ô phiên"
    );
}

// **`KT-852` × `KT-851`** — 2 listener + 2 conn = `MAX_SESSIONS=4`: kết nối thứ 3 chờ ở
// **listener thứ hai** vẫn nhận `503` + `FIN` đúng cổng của listener đó; listener thứ nhất
// (hàng chờ rỗng) và 2 conn đã accept không bị chạm; `TcpStore` dự phòng không bị chiếm thêm.
#[test]
fn hai_listener_bang_day_tra_503_tren_conn_cho() {
    println!("# listen 10: 2 listener + 2 conn (bảng đầy) ⇒ conn chờ ở listener 2 nhận 503 + FIN");
    let mut server = up_server();
    let first = open(&mut server, 7, PROTO_TCP);
    let second = open(&mut server, 7, PROTO_TCP);
    assert_eq!(listen(&mut server, 7, first, u32::from(SERVER_PORT), 4), 0);
    assert_eq!(listen(&mut server, 7, second, u32::from(SECOND_PORT), 4), 0);
    let _ = handshake_port(&mut server, SERVER_PORT, 45_100, 0x9100_0000);
    let _ = handshake_port(&mut server, SECOND_PORT, 45_101, 0x9101_0000);
    assert_eq!(reply_status(accept(&mut server, 7, first)), 0);
    assert_eq!(reply_status(accept(&mut server, 7, second)), 0);
    assert_eq!(
        server.live_sessions(),
        MAX_SESSIONS,
        "2 listener + 2 conn đầy"
    );
    // Kết nối thứ 3 tới listener 2: bắt tay xong nằm trong hàng accept (không còn ô).
    let peer_iss = 0x9102_0000u32;
    let server_iss = handshake_port(&mut server, SECOND_PORT, 45_102, peer_iss);
    assert_eq!(server.listener_at(0).expect("listener 1").pending(), 0);
    assert_eq!(server.listener_at(1).expect("listener 2").pending(), 1);
    let request = b"GET /ws?role=agent&id=9 HTTP/1.1\r\nHost: 10.0.2.2\r\n\r\n";
    push(
        &mut server,
        &tcp_frame(
            45_102,
            SECOND_PORT,
            peer_iss.wrapping_add(1),
            server_iss.wrapping_add(1),
            FLAG_ACK | FLAG_PSH,
            4096,
            request,
        ),
    );
    let before = server.stack().pump().sent().len();
    assert_eq!(pump_net(&mut server), 1);
    let frames = tcp_sent(server.stack().pump(), before, SECOND_PORT, 45_102);
    assert!(
        frames
            .iter()
            .any(|(_, payload)| payload.starts_with(b"HTTP/1.1 503 Service Unavailable\r\n")),
        "conn thừa ở listener 2 phải nhận 503"
    );
    assert!(
        frames
            .iter()
            .any(|(header, _)| header.flags & FLAG_FIN != 0),
        "phải gửi FIN sau 503"
    );
    assert!(
        tcp_sent(server.stack().pump(), before, SERVER_PORT, 45_102).is_empty(),
        "không trả lời nhầm cổng listener 1"
    );
    assert_eq!(
        server.live_sessions(),
        MAX_SESSIONS,
        "không chiếm thêm ô/conn"
    );
    assert_eq!(server.listener_at(0).expect("listener 1").pending(), 0);
}

// =============================================================================================
// **`KT-853`** — nợ của `KT-852`: conn thứ 4 đã gửi `503` + `FIN` vẫn còn trong hàng `accept`;
// nếu một phiên WS rời đi đúng lúc đó, `accept` **không được** trả conn đã bị từ chối.
// =============================================================================================

#[test]
fn accept_khong_tra_conn_da_bi_tu_choi() {
    println!("# listen 11: conn thứ 4 đã bị từ chối 503+FIN ⇒ accept không trả nó");
    let mut server = up_server();
    let listener = open(&mut server, 9, PROTO_TCP);
    assert_eq!(
        listen(&mut server, 9, listener, u32::from(SERVER_PORT), 4),
        0
    );
    let mut accepted = Vec::new();
    for i in 0..MAX_SESSIONS - 1 {
        let port = 46_000 + i as u16;
        let _ = handshake(&mut server, port, 0x7400_0000 + i as u32);
        let reply = accept(&mut server, 9, listener);
        assert_eq!(reply_status(reply), 0, "accept {i} phải OK");
        accepted.push(reply_value(reply));
    }
    assert_eq!(server.live_sessions(), MAX_SESSIONS);
    // Kết nối thứ 4: bắt tay xong nằm trong hàng accept; request line tới ⇒ 503 + FIN.
    let fourth_port = 47_000u16;
    let peer_iss = 0x7500_0000u32;
    let server_iss = handshake(&mut server, fourth_port, peer_iss);
    let request = b"GET /ws?role=remote&id=4 HTTP/1.1\r\nHost: 10.0.2.2\r\n\r\n";
    push(
        &mut server,
        &tcp_frame(
            fourth_port,
            SERVER_PORT,
            peer_iss.wrapping_add(1),
            server_iss.wrapping_add(1),
            FLAG_ACK | FLAG_PSH,
            4096,
            request,
        ),
    );
    let before = server.stack().pump().sent().len();
    assert_eq!(pump_net(&mut server), 1);
    let frames = tcp_sent(server.stack().pump(), before, SERVER_PORT, fourth_port);
    assert!(
        frames
            .iter()
            .any(|(_, payload)| payload.starts_with(b"HTTP/1.1 503 Service Unavailable\r\n")),
        "conn thứ 4 phải nhận 503"
    );
    assert!(
        frames
            .iter()
            .any(|(header, _)| header.flags & FLAG_FIN != 0),
        "phải gửi FIN sau 503"
    );
    assert_eq!(
        server.listener_at(0).expect("listener").pending(),
        1,
        "conn đã bị từ chối vẫn nằm trong hàng accept"
    );
    // Giải phóng 1 phiên: bảng không còn đầy nên làn từ chối không dọn conn này nữa.
    assert_eq!(reply_status(close(&mut server, 9, accepted[0])), 0);
    assert_eq!(server.live_sessions(), MAX_SESSIONS - 1);
    // Hàng chỉ còn conn đã bị từ chối ⇒ accept phải trả None (OK | 0), không cấp ô/handle.
    let reply = accept(&mut server, 9, listener);
    assert_eq!(reply_status(reply), 0, "accept rỗng vẫn OK");
    assert_eq!(
        reply_value(reply),
        0,
        "accept không được trả conn đã bị từ chối"
    );
    assert_eq!(
        server.live_sessions(),
        MAX_SESSIONS - 1,
        "không cấp ô phiên/handle cho conn bị từ chối"
    );
    assert_eq!(
        server.listener_at(0).expect("listener").pending(),
        0,
        "conn bị từ chối phải bị loại khỏi hàng"
    );
}

#[test]
fn accept_nhay_conn_da_bi_tu_choi_giu_fifo() {
    println!("# listen 12: rejected ở đầu hàng, conn hợp lệ kế sau ⇒ accept trả conn hợp lệ");
    let mut server = up_server();
    let listener = open(&mut server, 9, PROTO_TCP);
    assert_eq!(
        listen(&mut server, 9, listener, u32::from(SERVER_PORT), 4),
        0
    );
    let mut accepted = Vec::new();
    for i in 0..MAX_SESSIONS - 1 {
        let port = 48_000 + i as u16;
        let _ = handshake(&mut server, port, 0x7600_0000 + i as u32);
        let reply = accept(&mut server, 9, listener);
        assert_eq!(reply_status(reply), 0, "accept {i} phải OK");
        accepted.push(reply_value(reply));
    }
    let fourth_port = 49_000u16;
    let peer_iss = 0x7700_0000u32;
    let server_iss = handshake(&mut server, fourth_port, peer_iss);
    let request = b"GET /ws?role=remote&id=4 HTTP/1.1\r\nHost: 10.0.2.2\r\n\r\n";
    push(
        &mut server,
        &tcp_frame(
            fourth_port,
            SERVER_PORT,
            peer_iss.wrapping_add(1),
            server_iss.wrapping_add(1),
            FLAG_ACK | FLAG_PSH,
            4096,
            request,
        ),
    );
    let before = server.stack().pump().sent().len();
    assert_eq!(pump_net(&mut server), 1);
    let frames = tcp_sent(server.stack().pump(), before, SERVER_PORT, fourth_port);
    assert!(
        frames
            .iter()
            .any(|(_, payload)| payload.starts_with(b"HTTP/1.1 503 Service Unavailable\r\n")),
        "conn thứ 4 phải nhận 503"
    );
    assert!(
        frames
            .iter()
            .any(|(header, _)| header.flags & FLAG_FIN != 0),
        "phải gửi FIN sau 503"
    );
    // Giải phóng 1 phiên rồi thêm conn hợp lệ thứ 5 **sau** conn bị từ chối.
    assert_eq!(reply_status(close(&mut server, 9, accepted[0])), 0);
    let fifth_port = 49_001u16;
    let _ = handshake(&mut server, fifth_port, 0x7800_0000);
    assert_eq!(
        server.listener_at(0).expect("listener").pending(),
        2,
        "hàng: rejected rồi conn hợp lệ thứ 5"
    );
    let reply = accept(&mut server, 9, listener);
    assert_eq!(reply_status(reply), 0, "accept phải OK");
    let handle = reply_value(reply);
    assert_ne!(handle, 0, "phải trả conn hợp lệ thứ 5, không phải None");
    let peer_port = (0..MAX_SESSIONS)
        .find_map(|i| {
            server
                .session(i)
                .filter(|session| session.handle == handle)
                .map(|session| session.peer_port)
        })
        .expect("handle mới phải có phiên");
    assert_eq!(
        peer_port, fifth_port,
        "accept phải bỏ qua conn đã bị từ chối và trả conn hợp lệ kế tiếp"
    );
    assert_eq!(
        server.listener_at(0).expect("listener").pending(),
        0,
        "conn bị từ chối bị loại, conn hợp lệ được trả"
    );
    assert_eq!(server.live_sessions(), MAX_SESSIONS);
}

#[test]
fn bang_phien_co_bien_va_max_sessions_khong_doi() {
    println!("# listen 06: biên bộ nhớ");
    assert_eq!(MAX_SESSIONS, 4, "không nới MAX_SESSIONS=4");
    let session = std::mem::size_of::<vifast_netsrv::Session>();
    let server = std::mem::size_of::<SocketServer<FakePump>>();
    println!("# listen 06: size_of Session={session} SocketServer={server}");
    assert!(
        session <= 3 * 1024,
        "Session phải ≤ 3 KiB (enum TcpResource chỉ giữ một biến thể), đo được {session}"
    );
    assert!(
        server <= 14 * 1024,
        "SocketServer (4 ô phiên) phải ≤ 14 KiB, đo được {server}"
    );
}

// =============================================================================================
// **`KT-868`** — packet-loss/abort: SYN+ACK mất/ACK thứ ba mất phải được RTO gửi lại; ACK thứ
// ba tới muộn vẫn hoàn tất bắt tay (đúng hành vi client `tcp.rs`: SYN+ACK trùng ⇒ ACK lại).
// =============================================================================================

#[test]
fn synack_rto_va_ack3_mat_duoc_khoi_phuc() {
    println!("# listen 15: SYN+ACK RTO + ACK3 mất");
    let mut server = up_server();
    let listener = open(&mut server, 13, PROTO_TCP);
    assert_eq!(
        listen(&mut server, 13, listener, u32::from(SERVER_PORT), 4),
        0
    );
    let peer_port = 50_000u16;
    let peer_isn = 0x7900_0001u32;
    let before = server.stack().pump().sent().len();
    push(
        &mut server,
        &tcp_frame(peer_port, SERVER_PORT, peer_isn, 0, FLAG_SYN, 4096, &[]),
    );
    assert_eq!(pump_net(&mut server), 1);
    let first = tcp_sent(server.stack().pump(), before, SERVER_PORT, peer_port)
        .into_iter()
        .find(|(header, _)| header.flags == FLAG_SYN | FLAG_ACK)
        .expect("SYN phải được trả SYN+ACK");
    assert_eq!(first.0.ack, peer_isn.wrapping_add(1));
    assert_eq!(server.listener_at(0).expect("listener").syn_pending(), 1);

    // Chưa tới RTO: không gửi lại.
    let rto = IO_TIMEOUT / 4;
    let now = server.stack().now();
    server
        .stack_mut()
        .pump_mut()
        .set_now(now.saturating_add(rto / 2));
    let before_early = server.stack().pump().sent().len();
    let _ = pump_net(&mut server);
    let _ = pump_net(&mut server);
    assert!(
        tcp_sent(server.stack().pump(), before_early, SERVER_PORT, peer_port).is_empty(),
        "trước RTO không được gửi lại SYN+ACK"
    );

    // Tới RTO: SYN+ACK y hệt được gửi lại dù client không gửi SYN trùng.
    let now = server.stack().now();
    server
        .stack_mut()
        .pump_mut()
        .set_now(now.saturating_add(rto).saturating_add(1));
    let before_retx = server.stack().pump().sent().len();
    let _ = pump_net(&mut server);
    let _ = pump_net(&mut server);
    let retx: Vec<(TcpHeader, Vec<u8>)> =
        tcp_sent(server.stack().pump(), before_retx, SERVER_PORT, peer_port)
            .into_iter()
            .filter(|(header, _)| header.flags == FLAG_SYN | FLAG_ACK)
            .collect();
    assert_eq!(retx.len(), 1, "phải có đúng một SYN+ACK gửi lại theo RTO");
    assert_eq!(retx[0].0.seq, first.0.seq, "cùng ISS");
    assert_eq!(retx[0].0.ack, first.0.ack, "cùng ack");
    assert_eq!(retx[0].0.window, first.0.window);
    assert_eq!(
        server
            .listener_at(0)
            .expect("listener")
            .stats()
            .syn_rto_retransmits,
        1
    );

    // ACK thứ ba (đã mất trước đó) tới muộn ⇒ vào hàng accept, accept được, không đổi giới hạn.
    push(
        &mut server,
        &tcp_frame(
            peer_port,
            SERVER_PORT,
            peer_isn.wrapping_add(1),
            first.0.seq.wrapping_add(1),
            FLAG_ACK,
            4096,
            &[],
        ),
    );
    let accepted_before = server.stats().accepts;
    assert_eq!(pump_net(&mut server), 1);
    let listener_ref = server.listener_at(0).expect("listener");
    assert_eq!(listener_ref.syn_pending(), 0);
    assert_eq!(listener_ref.pending(), 1);
    let reply = accept(&mut server, 13, listener);
    assert_eq!(reply_status(reply), 0, "accept phải OK");
    assert!(reply_value(reply) > 0);
    assert_eq!(server.stats().accepts, accepted_before + 1);
    assert_eq!(MAX_SESSIONS, 4);
}

#[test]
fn rst_huy_bat_tay_khong_retransmit_va_mo_lai_duoc() {
    println!("# listen 16: RST abort handshake không gửi lại SYN+ACK");
    let mut server = up_server();
    let listener = open(&mut server, 14, PROTO_TCP);
    assert_eq!(
        listen(&mut server, 14, listener, u32::from(SERVER_PORT), 4),
        0
    );
    let peer_port = 50_001u16;
    let peer_isn = 0x7a00_0001u32;
    let before = server.stack().pump().sent().len();
    push(
        &mut server,
        &tcp_frame(peer_port, SERVER_PORT, peer_isn, 0, FLAG_SYN, 4096, &[]),
    );
    assert_eq!(pump_net(&mut server), 1);
    let synack = tcp_sent(server.stack().pump(), before, SERVER_PORT, peer_port)
        .into_iter()
        .find(|(header, _)| header.flags == FLAG_SYN | FLAG_ACK)
        .expect("SYN phải được trả SYN+ACK");
    assert_eq!(server.listener_at(0).expect("listener").syn_pending(), 1);

    // Peer huỷ giữa bắt tay.
    let before_rst = server.stack().pump().sent().len();
    push(
        &mut server,
        &tcp_frame(
            peer_port,
            SERVER_PORT,
            peer_isn.wrapping_add(1),
            synack.0.seq.wrapping_add(1),
            FLAG_RST | FLAG_ACK,
            0,
            &[],
        ),
    );
    assert_eq!(pump_net(&mut server), 1);
    let listener_ref = server.listener_at(0).expect("listener");
    assert_eq!(listener_ref.syn_pending(), 0, "RST phải xoá SynReceived");
    assert_eq!(listener_ref.stats().rst_received, 1);
    assert!(
        tcp_sent(server.stack().pump(), before_rst, SERVER_PORT, peer_port).is_empty(),
        "RST không được trả lời"
    );

    // Quá RTO: entry đã bị RST xoá nên không có SYN+ACK gửi lại.
    let rto = IO_TIMEOUT / 4;
    let now = server.stack().now();
    server
        .stack_mut()
        .pump_mut()
        .set_now(now.saturating_add(rto).saturating_add(10));
    let before_timeout = server.stack().pump().sent().len();
    let _ = pump_net(&mut server);
    let _ = pump_net(&mut server);
    assert!(
        tcp_sent(
            server.stack().pump(),
            before_timeout,
            SERVER_PORT,
            peer_port
        )
        .iter()
        .all(|(header, _)| header.flags != FLAG_SYN | FLAG_ACK),
        "conn đã abort không được gửi lại SYN+ACK"
    );

    // Cùng 4-tuple mở lại được ngay với ISN mới.
    let new_isn = peer_isn.wrapping_add(0x100);
    let before_new = server.stack().pump().sent().len();
    push(
        &mut server,
        &tcp_frame(peer_port, SERVER_PORT, new_isn, 0, FLAG_SYN, 4096, &[]),
    );
    assert_eq!(pump_net(&mut server), 1);
    let synack2 = tcp_sent(server.stack().pump(), before_new, SERVER_PORT, peer_port)
        .into_iter()
        .find(|(header, _)| header.flags == FLAG_SYN | FLAG_ACK)
        .expect("SYN mới phải được trả SYN+ACK");
    assert_eq!(synack2.0.ack, new_isn.wrapping_add(1));
    push(
        &mut server,
        &tcp_frame(
            peer_port,
            SERVER_PORT,
            new_isn.wrapping_add(1),
            synack2.0.seq.wrapping_add(1),
            FLAG_ACK,
            4096,
            &[],
        ),
    );
    assert_eq!(pump_net(&mut server), 1);
    assert_eq!(server.listener_at(0).expect("listener").pending(), 1);
    let reply = accept(&mut server, 14, listener);
    assert_eq!(reply_status(reply), 0, "accept sau abort phải OK");
    assert!(reply_value(reply) > 0);
}

#[test]
fn overflow_fin_duoc_gui_lai_theo_rto() {
    println!("# listen 17: FIN của 503 trong hàng chờ gửi lại theo RTO");
    let mut server = up_server();
    let listener = open(&mut server, 15, PROTO_TCP);
    assert_eq!(
        listen(&mut server, 15, listener, u32::from(SERVER_PORT), 4),
        0
    );
    for i in 0..MAX_SESSIONS - 1 {
        let port = 51_000 + i as u16;
        handshake(&mut server, port, 0x7b00_0000 + i as u32);
        assert_eq!(reply_status(accept(&mut server, 15, listener)), 0);
    }
    let fourth_port = 51_100u16;
    let peer_isn = 0x7c00_0001u32;
    let server_isn = handshake(&mut server, fourth_port, peer_isn);
    assert_eq!(server.listener_at(0).expect("listener").pending(), 1);
    let request = b"GET /ws?role=remote&id=4 HTTP/1.1\r\nHost: 10.0.2.2\r\n\r\n";
    push(
        &mut server,
        &tcp_frame(
            fourth_port,
            SERVER_PORT,
            peer_isn.wrapping_add(1),
            server_isn.wrapping_add(1),
            FLAG_ACK | FLAG_PSH,
            4096,
            request,
        ),
    );
    let before_503 = server.stack().pump().sent().len();
    assert_eq!(pump_net(&mut server), 1);
    let fin = tcp_sent(server.stack().pump(), before_503, SERVER_PORT, fourth_port)
        .into_iter()
        .find(|(header, _)| header.flags & FLAG_FIN != 0)
        .expect("conn thứ 4 phải nhận 503 + FIN");
    assert!(fin.1.is_empty());
    let fin_seq = fin.0.seq;

    // Lượt kế hẹn giờ FIN; sau RTO phải gửi lại đúng FIN cũ.
    let _ = pump_net(&mut server);
    let rto = IO_TIMEOUT / 4;
    let now = server.stack().now();
    server
        .stack_mut()
        .pump_mut()
        .set_now(now.saturating_add(rto).saturating_add(10));
    let before_retx = server.stack().pump().sent().len();
    let _ = pump_net(&mut server);
    let _ = pump_net(&mut server);
    let retx = tcp_sent(server.stack().pump(), before_retx, SERVER_PORT, fourth_port);
    assert!(
        retx.iter().any(|(header, payload)| {
            header.flags == FLAG_FIN | FLAG_ACK && payload.is_empty() && header.seq == fin_seq
        }),
        "FIN của 503 phải được gửi lại theo RTO"
    );
    assert_eq!(
        server
            .listener_at(0)
            .expect("listener")
            .stats()
            .fin_retransmits,
        1
    );

    // Peer ACK FIN + FIN ⇒ conn đóng, ô hàng chờ được thu hồi.
    push(
        &mut server,
        &tcp_frame(
            fourth_port,
            SERVER_PORT,
            peer_isn.wrapping_add(1 + request.len() as u32),
            fin_seq.wrapping_add(1),
            FLAG_ACK | FLAG_FIN,
            4096,
            &[],
        ),
    );
    let _ = pump_net(&mut server);
    assert_eq!(server.listener_at(0).expect("listener").pending(), 0);
}

#[test]
fn client_retransmit_sau_khi_ack_mat_khong_nhan_trung() {
    println!("# listen 18: peer gửi lại data vì ACK mất — không nhận trùng");
    let mut server = up_server();
    let listener = open(&mut server, 16, PROTO_TCP);
    assert_eq!(
        listen(&mut server, 16, listener, u32::from(SERVER_PORT), 4),
        0
    );
    let peer_port = 52_000u16;
    let peer_isn = 0x7d00_0001u32;
    let server_isn = handshake(&mut server, peer_port, peer_isn);
    let accepted = accept(&mut server, 16, listener);
    assert_eq!(reply_status(accepted), 0);
    let conn = reply_value(accepted);

    let first = b"abc";
    let before = server.stack().pump().sent().len();
    push(
        &mut server,
        &tcp_frame(
            peer_port,
            SERVER_PORT,
            peer_isn.wrapping_add(1),
            server_isn.wrapping_add(1),
            FLAG_ACK | FLAG_PSH,
            4096,
            first,
        ),
    );
    assert_eq!(pump_net(&mut server), 1);
    let ack = tcp_sent(server.stack().pump(), before, SERVER_PORT, peer_port)
        .into_iter()
        .find(|(header, _)| header.flags == FLAG_ACK)
        .expect("data phải được ACK");
    let ack_nxt = peer_isn.wrapping_add(1 + first.len() as u32);
    assert_eq!(ack.0.ack, ack_nxt);
    let (status, got) = recv(&mut server, 16, conn, 64);
    assert_eq!(status, 0);
    assert_eq!(got, first);

    // ACK của server bị mất: peer gửi lại y hệt segment cũ. Server phải ACK lại, KHÔNG chép
    // thêm byte vào đệm.
    let before_retx = server.stack().pump().sent().len();
    push(
        &mut server,
        &tcp_frame(
            peer_port,
            SERVER_PORT,
            peer_isn.wrapping_add(1),
            server_isn.wrapping_add(1),
            FLAG_ACK | FLAG_PSH,
            4096,
            first,
        ),
    );
    assert_eq!(pump_net(&mut server), 1);
    let ack2 = tcp_sent(server.stack().pump(), before_retx, SERVER_PORT, peer_port)
        .into_iter()
        .find(|(header, _)| header.flags == FLAG_ACK)
        .expect("segment trùng phải được ACK lại (RFC 793)");
    assert_eq!(ack2.0.ack, ack_nxt, "ACK cùng rcv_nxt");
    let (status, got) = recv(&mut server, 16, conn, 64);
    assert_eq!(status, 0);
    assert!(got.is_empty(), "retransmit của peer không được nhận trùng");

    // Segment kế tiếp vẫn vào đúng số thứ tự sau retransmit.
    push(
        &mut server,
        &tcp_frame(
            peer_port,
            SERVER_PORT,
            ack_nxt,
            server_isn.wrapping_add(1),
            FLAG_ACK | FLAG_PSH,
            4096,
            b"def",
        ),
    );
    assert_eq!(pump_net(&mut server), 1);
    let (status, got) = recv(&mut server, 16, conn, 64);
    assert_eq!(status, 0);
    assert_eq!(got, b"def");
}
