// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-844a** — test host cho **TCP passive-open** (`vifast_net::tcp_server`), D2-05: viết
//! trước, đỏ rồi mới xanh.
//!
//! # Vì sao test ở đây
//!
//! `DM-07` cần phía **server** của TCP (`listen`/`accept`): nhận `SYN` trên một cổng, trả
//! `SYN+ACK`, hoàn tất bắt tay ba bước, xếp kết nối đã `Established` vào hàng chờ `accept` cố
//! định — toàn bộ nằm trong crate thuần `vifast-net` (`no_std`, 0 cấp phát, 0 `unsafe`) để host
//! test chạy được, còn `user/netsrv` (`KT-844b`) chỉ còn phần demux 4-tuple + ánh xạ vào
//! `SocketServer`.
//!
//! # `FakePump` — mô phỏng đúng `Pump` của `user/netsrv`
//!
//! [`FakePump`] có đúng bốn mặt của `user/netsrv::stack::Pump` (`send_frame`/`recv_frame`/`now`/
//! `mac`) và giữ **frame Ethernet thật** (Ethernet II + IPv4 + TCP, checksum thật qua codec của
//! crate). [`Rig::pump_once`] là **ví dụ driver demux** cho `KT-844b`:
//!
//! 1. nhận một frame từ pump, parse Ethernet → IPv4 → TCP (**kiểm checksum**, frame hỏng bị bỏ);
//! 2. thử các kết nối server đã được `accept` (bảng phiên của `SocketServer`) theo 4-tuple;
//! 3. còn lại giao cho [`TcpServer::on_segment`] (listener + `SynReceived` + hàng chờ `accept`);
//! 4. các `TcpHeader` trả về được encode lại thành **frame thật** và gửi qua pump.
//!
//! # Các ca (đúng danh sách DoD của `KT-844a`)
//!
//! Bắt tay ba bước + `SYN+ACK` đúng (`seq`/`ack`/checksum); `SYN` trùng (idempotent); payload
//! trên `ACK` thứ ba và ngay sau; `RST` xoá entry; `FIN` phía peer + đọc cạn đệm rồi EOF; timeout
//! `SynReceived`; trần backlog + hàng chờ `accept`; nhiều kết nối tuần tự tái dùng bộ nhớ cố
//! định; `ISS` lấy từ clock + bộ đếm (không hằng số khi nối lại cùng 4-tuple); fail-closed khi
//! checksum sai / cửa sổ peer / MSS.

use std::collections::VecDeque;

use vifast_net::addr::{Ipv4Addr, MacAddr};
use vifast_net::client::LinkError;
use vifast_net::eth::{EthHeader, ETHERTYPE_IPV4, ETH_HEADER_LEN};
use vifast_net::frame::EthernetFrame;
use vifast_net::ipv4::{Ipv4Header, PROTO_TCP};
use vifast_net::tcp::{
    TcpError, TcpHeader, FLAG_ACK, FLAG_FIN, FLAG_PSH, FLAG_RST, FLAG_SYN, MAX_RETRANSMITS,
};
use vifast_net::tcp_server::{
    ServerActions, ServerConfig, ServerConn, ServerEmits, ServerState, TcpServer, MAX_ACCEPT_QUEUE,
    MAX_SYN_BACKLOG, RCV_BUF_CAP,
};

// ---------------------------------------------------------------- bốn đầu địa chỉ cố định

/// IP của guest (server passive-open).
const OUR_IP: Ipv4Addr = Ipv4Addr::new(10, 0, 2, 15);
/// IP phía host (slirp gateway đóng vai client trong test).
const CLIENT_IP: Ipv4Addr = Ipv4Addr::new(10, 0, 2, 2);
/// MAC của guest.
const OUR_MAC: [u8; 6] = [0x52, 0x54, 0x00, 0x12, 0x34, 0x56];
/// MAC phía host.
const CLIENT_MAC: [u8; 6] = [0x52, 0x55, 0x0a, 0x00, 0x02, 0x02];
/// Cổng server lắng nghe.
const SERVER_PORT: u16 = 8080;
/// Trần thời gian `SynReceived` (ns — cùng đơn vị `Pump::now` trên ảnh sản phẩm).
const SYN_TIMEOUT: u64 = 3_000_000_000;
/// Seed ISS do caller cấp (tất định cho test).
const SEED: u32 = 0x4b54_0844;
/// Cửa sổ client quảng bá trong phần lớn ca.
const CLIENT_WINDOW: u16 = 4096;

// ---------------------------------------------------------------- mock Pump

/// Mock `Pump` (cùng bốn mặt với `user/netsrv::stack::Pump`): frame vào `inbox`, frame ra
/// `sent`, đồng hồ giả `time`.
struct FakePump {
    time: u64,
    inbox: VecDeque<Vec<u8>>,
    sent: Vec<Vec<u8>>,
}

impl FakePump {
    fn new() -> Self {
        Self {
            time: 1_000,
            inbox: VecDeque::new(),
            sent: Vec::new(),
        }
    }

    fn send_frame(&mut self, frame: &[u8]) -> Result<(), LinkError> {
        self.sent.push(frame.to_vec());
        Ok(())
    }

    fn recv_frame(&mut self, out: &mut [u8], timeout: u64) -> Option<usize> {
        if let Some(frame) = self.inbox.pop_front() {
            let n = frame.len().min(out.len());
            out[..n].copy_from_slice(&frame[..n]);
            return Some(n);
        }
        if timeout > 0 {
            // Đồng hồ chỉ nhích khi chờ hữu hạn và không có frame — pitch của driver thật.
            self.time = self.time.wrapping_add(timeout);
        }
        None
    }

    fn now(&mut self) -> u64 {
        self.time
    }

    fn mac(&self) -> [u8; 6] {
        OUR_MAC
    }
}

// ---------------------------------------------------------------- frame trên dây

/// Một segment server/client đã parse từ frame thật (đã kiểm checksum).
struct WireSeg {
    src_ip: Ipv4Addr,
    dst_ip: Ipv4Addr,
    header: TcpHeader,
    payload: Vec<u8>,
}

/// Parse frame Ethernet → IPv4 → TCP, **kiểm checksum** ở cả hai tầng.
fn parse_frame(frame: &[u8]) -> WireSeg {
    let eth = EthernetFrame::parse(frame).expect("Ethernet hợp lệ");
    assert_eq!(eth.header.ethertype, ETHERTYPE_IPV4);
    let ip = Ipv4Header::parse(eth.payload, true).expect("IPv4 checksum hợp lệ");
    assert_eq!(ip.header.protocol, PROTO_TCP);
    let seg = TcpHeader::parse(ip.header.src, ip.header.dst, ip.payload(), true)
        .expect("TCP checksum hợp lệ");
    WireSeg {
        src_ip: ip.header.src,
        dst_ip: ip.header.dst,
        header: seg.header,
        payload: seg.payload().to_vec(),
    }
}

/// Ghép frame Ethernet/IPv4/TCP hoàn chỉnh (checksum thật qua codec của crate).
#[allow(clippy::too_many_arguments)]
fn build_frame(
    src_mac: [u8; 6],
    dst_mac: [u8; 6],
    src_ip: Ipv4Addr,
    dst_ip: Ipv4Addr,
    src_port: u16,
    dst_port: u16,
    seq: u32,
    ack: u32,
    flags: u8,
    window: u16,
    payload: &[u8],
) -> Vec<u8> {
    let mut tcp = [0u8; 1514];
    let header = TcpHeader::new(src_port, dst_port, seq, ack, flags, window);
    let tcp_len = header
        .encode(src_ip, dst_ip, payload, &mut tcp)
        .expect("đệm TCP đủ chỗ");
    let mut ip = [0u8; 1514];
    let ip_header_len = Ipv4Header::new(PROTO_TCP, src_ip, dst_ip, tcp_len)
        .encode(&mut ip)
        .expect("đệm IPv4 đủ chỗ");
    ip[ip_header_len..ip_header_len + tcp_len].copy_from_slice(&tcp[..tcp_len]);
    let ip_len = ip_header_len + tcp_len;
    let mut frame = [0u8; 1514];
    let len = EthernetFrame {
        header: EthHeader::new(MacAddr::new(dst_mac), MacAddr::new(src_mac), ETHERTYPE_IPV4),
        payload: &ip[..ip_len],
    }
    .encode(&mut frame)
    .expect("đệm Ethernet đủ chỗ");
    frame[..len].to_vec()
}

// ---------------------------------------------------------------- rig: server + pump + bảng phiên

/// `TcpServer` + mock pump + bảng phiên đã `accept` (mô phỏng `SocketServer` của `KT-844b`).
struct Rig {
    server: TcpServer,
    pump: FakePump,
    accepted: Vec<Option<ServerConn>>,
    last_error: Option<TcpError>,
}

impl Rig {
    fn new(cfg: ServerConfig) -> Self {
        Self {
            server: TcpServer::new(cfg).expect("cấu hình server hợp lệ"),
            pump: FakePump::new(),
            accepted: Vec::new(),
            last_error: None,
        }
    }

    fn default_config() -> ServerConfig {
        ServerConfig::new(OUR_IP, SERVER_PORT, SYN_TIMEOUT, SEED)
    }

    /// Frame client → server với cửa sổ cho trước.
    fn client_frame(
        &self,
        peer_port: u16,
        seq: u32,
        ack: u32,
        flags: u8,
        window: u16,
        payload: &[u8],
    ) -> Vec<u8> {
        build_frame(
            CLIENT_MAC,
            OUR_MAC,
            CLIENT_IP,
            OUR_IP,
            peer_port,
            SERVER_PORT,
            seq,
            ack,
            flags,
            window,
            payload,
        )
    }

    fn send_with_window(
        &mut self,
        peer_port: u16,
        seq: u32,
        ack: u32,
        flags: u8,
        window: u16,
        payload: &[u8],
    ) {
        let frame = self.client_frame(peer_port, seq, ack, flags, window, payload);
        self.pump.inbox.push_back(frame);
    }

    fn send_from_client(&mut self, peer_port: u16, seq: u32, ack: u32, flags: u8, payload: &[u8]) {
        self.send_with_window(peer_port, seq, ack, flags, CLIENT_WINDOW, payload);
    }

    /// Encode các `TcpHeader` server trả về thành frame thật rồi gửi qua pump.
    fn emit_headers(&mut self, peer_ip: Ipv4Addr, actions: ServerActions) {
        for header in actions.iter() {
            self.emit_header_with_payload(peer_ip, header, &[]);
        }
    }

    fn emit_header_with_payload(&mut self, peer_ip: Ipv4Addr, header: TcpHeader, payload: &[u8]) {
        let mut tcp = [0u8; 1514];
        let tcp_len = header
            .encode(OUR_IP, peer_ip, payload, &mut tcp)
            .expect("đệm TCP đủ chỗ");
        let mut ip = [0u8; 1514];
        let ip_header_len = Ipv4Header::new(PROTO_TCP, OUR_IP, peer_ip, tcp_len)
            .encode(&mut ip)
            .expect("đệm IPv4 đủ chỗ");
        ip[ip_header_len..ip_header_len + tcp_len].copy_from_slice(&tcp[..tcp_len]);
        let ip_len = ip_header_len + tcp_len;
        let mut frame = [0u8; 1514];
        let len = EthernetFrame {
            header: EthHeader::new(
                MacAddr::new(CLIENT_MAC),
                MacAddr::new(OUR_MAC),
                ETHERTYPE_IPV4,
            ),
            payload: &ip[..ip_len],
        }
        .encode(&mut frame)
        .expect("đệm Ethernet đủ chỗ");
        self.pump
            .send_frame(&frame[..len])
            .expect("gửi frame qua pump");
    }

    /// Một lượt driver: lấy một frame từ pump, parse + kiểm checksum, demux theo 4-tuple.
    fn pump_once(&mut self) -> bool {
        let mut buf = [0u8; 1514];
        let Some(n) = self.pump.recv_frame(&mut buf, 0) else {
            return false;
        };
        let frame = &buf[..n];
        let Ok(eth) = EthernetFrame::parse(frame) else {
            return true;
        };
        if eth.header.dst.octets() != self.pump.mac() || eth.header.ethertype != ETHERTYPE_IPV4 {
            return true;
        }
        let Ok(ip) = Ipv4Header::parse(eth.payload, true) else {
            return true;
        };
        if ip.header.protocol != PROTO_TCP || ip.header.dst != OUR_IP {
            return true;
        }
        let Ok(seg) = TcpHeader::parse(ip.header.src, ip.header.dst, ip.payload(), true) else {
            self.last_error = Some(TcpError::BadChecksum);
            return true;
        };
        let src_ip = ip.header.src;
        let src_port = seg.header.src_port;

        // 1) kết nối đã accept (bảng phiên của SocketServer).
        let matched = self.accepted.iter().position(|slot| match slot {
            Some(conn) => conn.remote_ip() == src_ip && conn.remote_port() == src_port,
            None => false,
        });
        if let Some(index) = matched {
            let result = self.accepted[index]
                .as_mut()
                .expect("ô phiên còn sống")
                .on_segment(src_ip, &seg);
            match result {
                Ok(result) => self.emit_headers(src_ip, result.actions),
                Err(error) => self.last_error = Some(error),
            }
            return true;
        }

        // 2) listener + SynReceived + hàng chờ accept.
        match self.server.on_segment(self.pump.now(), src_ip, &seg) {
            Ok(result) => self.emit_headers(src_ip, result.actions),
            Err(error) => self.last_error = Some(error),
        }
        true
    }

    fn last_sent(&self) -> WireSeg {
        parse_frame(self.pump.sent.last().expect("đã gửi frame này"))
    }

    /// Gửi SYN rồi kiểm `SYN+ACK`; trả `(iss, SYN+ACK)`.
    fn syn(&mut self, peer_port: u16, isn: u32) -> (u32, WireSeg) {
        self.send_from_client(peer_port, isn, 0, FLAG_SYN, &[]);
        assert!(self.pump_once(), "SYN phải được pump xử lý");
        let synack = self.last_sent();
        assert_eq!(synack.header.flags, FLAG_SYN | FLAG_ACK);
        assert_eq!(synack.header.ack, isn.wrapping_add(1));
        (synack.header.seq, synack)
    }

    /// Bắt tay đầy đủ tới `Established` (SYN, SYN+ACK, ACK thuần). Trả `(iss, isn)`.
    fn handshake(&mut self, peer_port: u16, isn: u32) -> (u32, u32) {
        let (iss, _) = self.syn(peer_port, isn);
        self.send_from_client(
            peer_port,
            isn.wrapping_add(1),
            iss.wrapping_add(1),
            FLAG_ACK,
            &[],
        );
        assert!(self.pump_once());
        (iss, isn)
    }

    /// Lấy kết nối đầu hàng chờ `accept` vào bảng phiên; trả chỉ số ô.
    fn accept(&mut self) -> Option<usize> {
        let conn = self.server.accept()?;
        self.accepted.push(Some(conn));
        Some(self.accepted.len() - 1)
    }

    /// `SocketServer::close` = `sessions[index].take()`: thu hồi ô phiên (giả lập).
    fn session_close(&mut self, index: usize) {
        let conn = self.accepted[index].take().expect("ô phiên còn sống");
        assert!(
            conn.state() == ServerState::Closed || conn.reset(),
            "chỉ thu hồi phiên đã đóng"
        );
    }

    fn conn(&self, index: usize) -> &ServerConn {
        self.accepted[index].as_ref().expect("ô phiên còn sống")
    }

    fn conn_recv(&mut self, index: usize, out: &mut [u8]) -> usize {
        self.accepted[index]
            .as_mut()
            .expect("ô phiên còn sống")
            .recv(out)
    }

    fn conn_send(&mut self, index: usize, payload: &[u8]) -> Result<TcpHeader, TcpError> {
        let remote_ip = self.conn(index).remote_ip();
        let header = self.accepted[index]
            .as_mut()
            .expect("ô phiên còn sống")
            .send(payload)?;
        self.emit_header_with_payload(remote_ip, header, payload);
        Ok(header)
    }

    fn conn_close(&mut self, index: usize) -> Result<TcpHeader, TcpError> {
        let remote_ip = self.conn(index).remote_ip();
        let header = self.accepted[index]
            .as_mut()
            .expect("ô phiên còn sống")
            .close()?;
        self.emit_header_with_payload(remote_ip, header, &[]);
        Ok(header)
    }
}

// ================================================================ 1. bắt tay ba bước + SYN+ACK

#[test]
fn handshake_three_way_synack_dung_seq_ack_checksum() {
    let mut rig = Rig::new(Rig::default_config());
    let isn = 0x1000_0001u32;
    let peer_port = 40001;

    rig.send_from_client(peer_port, isn, 0, FLAG_SYN, &[]);
    assert!(rig.pump_once());
    assert_eq!(rig.pump.sent.len(), 1, "SYN ⇒ đúng một SYN+ACK");

    // `parse_frame` đã kiểm checksum IPv4 + TCP bằng `TcpHeader::parse(..., true)`.
    let synack = rig.last_sent();
    assert_eq!(synack.src_ip, OUR_IP);
    assert_eq!(synack.dst_ip, CLIENT_IP);
    assert_eq!(synack.header.src_port, SERVER_PORT);
    assert_eq!(synack.header.dst_port, peer_port);
    assert_eq!(synack.header.flags, FLAG_SYN | FLAG_ACK);
    assert_eq!(synack.header.ack, isn.wrapping_add(1), "ack = IRS + 1");
    assert!(synack.payload.is_empty(), "SYN+ACK không mang payload");
    assert_eq!(
        synack.header.window, RCV_BUF_CAP as u16,
        "cửa sổ nhận quảng bá = rcv_window mặc định"
    );
    assert_eq!(rig.server.stats().syns, 1);
    assert_eq!(rig.server.syn_pending(), 1);

    // ACK thứ ba: ack = ISS + 1, seq = IRS + 1.
    let iss = synack.header.seq;
    rig.send_from_client(
        peer_port,
        isn.wrapping_add(1),
        iss.wrapping_add(1),
        FLAG_ACK,
        &[],
    );
    assert!(rig.pump_once());
    assert_eq!(rig.pump.sent.len(), 1, "ACK thuần không sinh ACK");
    assert_eq!(rig.server.syn_pending(), 0);
    assert_eq!(rig.server.pending(), 1);
    assert_eq!(rig.server.stats().established, 1);

    let index = rig.accept().expect("kết nối Established chờ accept");
    let conn = rig.conn(index);
    assert_eq!(conn.state(), ServerState::Established);
    assert_eq!(conn.local_ip(), OUR_IP);
    assert_eq!(conn.local_port(), SERVER_PORT);
    assert_eq!(conn.remote_ip(), CLIENT_IP);
    assert_eq!(conn.remote_port(), peer_port);
    assert_eq!(conn.iss(), iss);
    assert_eq!(conn.irs(), isn);
    assert_eq!(conn.snd_una(), iss.wrapping_add(1));
    assert_eq!(conn.rcv_nxt(), isn.wrapping_add(1));
    assert_eq!(conn.snd_wnd(), CLIENT_WINDOW);
    assert_eq!(conn.buffered(), 0);
    assert!(!conn.peer_fin());
    assert!(!conn.is_eof());
    assert_eq!(rig.server.stats().accepted, 1);
    assert!(
        rig.server.accept().is_none(),
        "accept non-blocking: rỗng ⇒ None"
    );
}

#[test]
fn bad_checksum_frame_is_ignored() {
    let mut rig = Rig::new(Rig::default_config());
    let mut frame = rig.client_frame(40002, 0x2000_0001, 0, FLAG_SYN, 0, &[]);
    // Lật byte checksum TCP (Ethernet 14 + IPv4 20 + offset 16 trong header TCP).
    let tcp_checksum_off = ETH_HEADER_LEN + 20 + 16;
    frame[tcp_checksum_off] ^= 0xff;
    rig.pump.inbox.push_back(frame);
    assert!(rig.pump_once());
    assert_eq!(rig.last_error, Some(TcpError::BadChecksum));
    assert_eq!(
        rig.server.syn_pending(),
        0,
        "checksum sai bị bỏ trước máy trạng thái"
    );
    assert_eq!(rig.pump.sent.len(), 0, "không trả lời gói hỏng");
}

// ================================================================ 2. SYN trùng

#[test]
fn duplicate_syn_resends_identical_synack() {
    let mut rig = Rig::new(Rig::default_config());
    let isn = 0x3000_0001u32;
    let peer_port = 40003;

    rig.send_from_client(peer_port, isn, 0, FLAG_SYN, &[]);
    assert!(rig.pump_once());
    let first = rig.last_sent();
    assert_eq!(rig.pump.sent.len(), 1);

    // SYN trùng nguyên văn (client chưa thấy SYN+ACK): phải gửi lại SYN+ACK y hệt.
    rig.send_from_client(peer_port, isn, 0, FLAG_SYN, &[]);
    assert!(rig.pump_once());
    assert_eq!(rig.pump.sent.len(), 2);
    let second = rig.last_sent();
    assert_eq!(second.header.seq, first.header.seq, "cùng ISS");
    assert_eq!(second.header.ack, first.header.ack, "cùng ack = IRS + 1");
    assert_eq!(second.header.flags, first.header.flags);
    assert_eq!(second.payload, first.payload);
    assert_eq!(
        rig.pump.sent[0], rig.pump.sent[1],
        "SYN+ACK gửi lại idempotent từng byte (kể cả checksum)"
    );
    assert_eq!(rig.server.syn_pending(), 1, "SYN trùng không tạo entry mới");
    assert_eq!(rig.server.stats().syns, 1);
    assert_eq!(rig.server.stats().syn_retransmits, 1);

    // ACK thứ ba vẫn hoàn tất bình thường.
    let iss = first.header.seq;
    rig.send_from_client(
        peer_port,
        isn.wrapping_add(1),
        iss.wrapping_add(1),
        FLAG_ACK,
        &[],
    );
    assert!(rig.pump_once());
    assert_eq!(rig.server.pending(), 1);
    assert_eq!(rig.server.syn_pending(), 0);
    assert_eq!(rig.server.stats().syn_retransmits, 1);
}

// ================================================================ 3. payload trên ACK3 + ngay sau

#[test]
fn payload_piggyback_on_third_ack_and_next_segment() {
    let mut rig = Rig::new(Rig::default_config());
    let isn = 0x4000_0001u32;
    let peer_port = 40004;
    let (iss, _) = rig.syn(peer_port, isn);

    // Payload nằm ngay trong gói ACK thứ ba (HTTP/WebSocket client thật hay làm vậy).
    let first = b"GET /ws HTTP/1.1\r\nHost: guest\r\n";
    rig.send_from_client(
        peer_port,
        isn.wrapping_add(1),
        iss.wrapping_add(1),
        FLAG_ACK | FLAG_PSH,
        first,
    );
    assert!(rig.pump_once());
    assert_eq!(rig.pump.sent.len(), 2, "SYN+ACK + ACK cho payload");
    let ack = rig.last_sent();
    assert_eq!(ack.header.flags, FLAG_ACK);
    assert_eq!(ack.header.seq, iss.wrapping_add(1), "seq = snd_nxt");
    assert_eq!(
        ack.header.ack,
        isn.wrapping_add(1).wrapping_add(first.len() as u32),
        "ACK bao payload của ACK3"
    );
    assert_eq!(
        ack.header.window,
        (RCV_BUF_CAP - first.len()) as u16,
        "cửa sổ nhận còn lại sau đệm"
    );
    assert_eq!(rig.server.pending(), 1);
    let index = rig.accept().expect("estab");
    let mut out = [0u8; 512];
    let n = rig.conn_recv(index, &mut out);
    assert_eq!(&out[..n], first);
    assert_eq!(rig.conn(index).buffered(), 0);

    // Segment kế tiếp tới ngay sau ACK3, khi kết nối đã được accept.
    let second = b"Upgrade: websocket\r\n\r\n";
    rig.send_from_client(
        peer_port,
        isn.wrapping_add(1).wrapping_add(first.len() as u32),
        iss.wrapping_add(1),
        FLAG_ACK | FLAG_PSH,
        second,
    );
    assert!(rig.pump_once());
    let ack2 = rig.last_sent();
    assert_eq!(
        ack2.header.ack,
        isn.wrapping_add(1)
            .wrapping_add(first.len() as u32)
            .wrapping_add(second.len() as u32)
    );
    let n = rig.conn_recv(index, &mut out);
    assert_eq!(&out[..n], second);
    // Bộ đếm của listener chỉ thấy segment trên kết nối còn trong hàng chờ (ACK3); segment
    // thứ hai đã đi qua `ServerConn` phía tầng phiên nên không cộng vào `TcpServer::stats`.
    assert_eq!(rig.server.stats().data_segments, 1);
    assert_eq!(rig.server.stats().bytes_received, first.len() as u32);
}

// ================================================================ 4. RST xoá entry

#[test]
fn rst_removes_half_open_and_queued_entries() {
    let mut rig = Rig::new(Rig::default_config());

    // (a) RST tới entry `SynReceived`.
    let isn_a = 0x5000_0001u32;
    rig.send_from_client(40101, isn_a, 0, FLAG_SYN, &[]);
    assert!(rig.pump_once());
    assert_eq!(rig.server.syn_pending(), 1);
    let sent_before = rig.pump.sent.len();
    rig.send_from_client(40101, isn_a.wrapping_add(1), 0, FLAG_RST | FLAG_ACK, &[]);
    assert!(rig.pump_once());
    assert_eq!(rig.server.syn_pending(), 0, "RST xoá entry SynReceived");
    assert_eq!(
        rig.pump.sent.len(),
        sent_before,
        "RST không sinh gói trả lời"
    );
    assert_eq!(rig.server.stats().rst_received, 1);

    // (b) RST tới kết nối đã Established còn trong hàng chờ accept.
    let isn_b = 0x6000_0001u32;
    let (iss_b, _) = rig.handshake(40102, isn_b);
    assert_eq!(rig.server.pending(), 1);
    let sent_before = rig.pump.sent.len();
    rig.send_from_client(
        40102,
        isn_b.wrapping_add(1),
        iss_b.wrapping_add(1),
        FLAG_RST | FLAG_ACK,
        &[],
    );
    assert!(rig.pump_once());
    assert_eq!(rig.server.pending(), 0, "RST xoá entry khỏi accept queue");
    assert!(rig.server.accept().is_none());
    assert_eq!(rig.pump.sent.len(), sent_before);
    assert_eq!(rig.server.stats().rst_received, 2);

    // (c) RST tới kết nối đã accept: đánh dấu Closed + reset, không trả lời.
    let isn_c = 0x7000_0001u32;
    let (iss_c, _) = rig.handshake(40103, isn_c);
    let index = rig.accept().expect("estab");
    let sent_before = rig.pump.sent.len();
    rig.send_from_client(
        40103,
        isn_c.wrapping_add(1),
        iss_c.wrapping_add(1),
        FLAG_RST | FLAG_ACK,
        &[],
    );
    assert!(rig.pump_once());
    let conn = rig.conn(index);
    assert_eq!(conn.state(), ServerState::Closed);
    assert!(conn.reset());
    assert_eq!(rig.pump.sent.len(), sent_before, "RST không trả lời");
    assert_eq!(
        rig.server.stats().rst_received,
        2,
        "RST của kết nối đã accept do tầng phiên xử lý (conn.reset())"
    );
}

// ================================================================ 5. FIN phía peer + đọc cạn đệm

#[test]
fn peer_fin_drains_buffer_then_reports_eof() {
    let mut rig = Rig::new(Rig::default_config());
    let isn = 0x8000_0001u32;
    let peer_port = 40201;
    let (iss, _) = rig.handshake(peer_port, isn);
    let index = rig.accept().expect("estab");
    let mut out = [0u8; 32];

    // Dữ liệu bình thường.
    let first = b"hello";
    rig.send_from_client(
        peer_port,
        isn.wrapping_add(1),
        iss.wrapping_add(1),
        FLAG_ACK | FLAG_PSH,
        first,
    );
    assert!(rig.pump_once());
    assert_eq!(
        rig.last_sent().header.ack,
        isn.wrapping_add(1).wrapping_add(first.len() as u32)
    );

    // Dữ liệu cuối + FIN trong cùng một segment.
    let second = b"world";
    let seq2 = isn.wrapping_add(1).wrapping_add(first.len() as u32);
    rig.send_from_client(
        peer_port,
        seq2,
        iss.wrapping_add(1),
        FLAG_ACK | FLAG_PSH | FLAG_FIN,
        second,
    );
    assert!(rig.pump_once());
    let ack = rig.last_sent();
    assert_eq!(ack.header.flags, FLAG_ACK);
    assert_eq!(
        ack.header.ack,
        seq2.wrapping_add(second.len() as u32).wrapping_add(1),
        "ACK bao dữ liệu + FIN"
    );
    assert!(rig.conn(index).peer_fin());
    assert_eq!(rig.conn(index).state(), ServerState::CloseWait);
    assert!(
        !rig.conn(index).is_eof(),
        "còn 10 byte trong đệm ⇒ chưa EOF"
    );

    // Đọc từng phần: phải đọc **cạn** đệm trước khi EOF.
    let n = rig.conn_recv(index, &mut out[..2]);
    assert_eq!(&out[..n], b"he");
    assert!(!rig.conn(index).is_eof());
    let n = rig.conn_recv(index, &mut out[..3]);
    assert_eq!(&out[..n], b"llo");
    assert!(!rig.conn(index).is_eof());
    let n = rig.conn_recv(index, &mut out);
    assert_eq!(&out[..n], b"world");
    assert!(rig.conn(index).is_eof());
    assert_eq!(rig.conn(index).buffered(), 0);
    assert_eq!(
        rig.conn_recv(index, &mut out),
        0,
        "hết đệm + peer FIN ⇒ EOF (0 byte)"
    );

    // Half-close: server vẫn gửi được sau FIN của peer, rồi close gửi FIN.
    let data = rig
        .conn_send(index, b"bye")
        .expect("gửi được trong CloseWait");
    assert_eq!(data.flags, FLAG_ACK | FLAG_PSH);
    assert_eq!(data.seq, iss.wrapping_add(1));
    assert_eq!(
        data.ack,
        seq2.wrapping_add(second.len() as u32).wrapping_add(1)
    );
    let client_seq = seq2.wrapping_add(second.len() as u32).wrapping_add(1);
    rig.send_from_client(
        peer_port,
        client_seq,
        data.seq.wrapping_add(3),
        FLAG_ACK,
        &[],
    );
    assert!(rig.pump_once());

    let fin = rig.conn_close(index).expect("close trong CloseWait");
    assert_eq!(fin.flags, FLAG_FIN | FLAG_ACK);
    assert_eq!(fin.seq, iss.wrapping_add(4));
    assert_eq!(rig.conn(index).state(), ServerState::LastAck);
    rig.send_from_client(
        peer_port,
        client_seq,
        fin.seq.wrapping_add(1),
        FLAG_ACK,
        &[],
    );
    assert!(rig.pump_once());
    assert_eq!(rig.conn(index).state(), ServerState::Closed);
    rig.session_close(index);
}

// ================================================================ 6. timeout SynReceived

#[test]
fn syn_received_expires_after_timeout() {
    let mut rig = Rig::new(Rig::default_config());
    let t0 = rig.pump.time;
    let peer_port = 40301;
    let isn = 0x9000_0001u32;

    rig.send_from_client(peer_port, isn, 0, FLAG_SYN, &[]);
    assert!(rig.pump_once());
    assert_eq!(rig.server.syn_pending(), 1);
    let iss1 = rig.last_sent().header.seq;

    assert_eq!(
        rig.server.tick(t0 + SYN_TIMEOUT - 1),
        0,
        "chưa tới hạn ⇒ chưa dọn"
    );
    assert_eq!(rig.server.syn_pending(), 1);
    assert_eq!(rig.server.tick(t0 + SYN_TIMEOUT), 1);
    assert_eq!(rig.server.syn_pending(), 0, "hết hạn ⇒ dọn SynReceived");
    assert_eq!(rig.server.stats().syn_timeouts, 1);

    // SYN mới từ **cùng 4-tuple**: entry cũ đã bị dọn, ISS phải khác.
    rig.send_from_client(peer_port, isn, 0, FLAG_SYN, &[]);
    assert!(rig.pump_once());
    assert_eq!(rig.server.syn_pending(), 1);
    let iss2 = rig.last_sent().header.seq;
    assert_ne!(iss1, iss2, "ISS không là hằng số khi nối lại cùng 4-tuple");

    // `on_segment` cũng tự dọn entry hết hạn (không cần caller gọi `tick`).
    rig.pump.time = t0 + SYN_TIMEOUT + 1;
    rig.send_from_client(40302, 0x9100_0001, 0, FLAG_SYN, &[]);
    assert!(rig.pump_once());
    assert_eq!(rig.server.syn_pending(), 1, "entry 40301 hết hạn đã bị dọn");
    assert_eq!(rig.server.stats().syn_timeouts, 2);
    assert_eq!(rig.server.stats().syns, 3);
}

// ================================================================ 6b. abort/SYN lạ trên tuple đã có

#[test]
fn syn_khac_isn_tren_half_open_bi_rst_va_cho_phep_bat_tay_lai() {
    let mut rig = Rig::new(Rig::default_config());
    let peer_port = 40501;
    let isn = 0x9300_0001u32;
    rig.send_from_client(peer_port, isn, 0, FLAG_SYN, &[]);
    assert!(rig.pump_once());
    let first = rig.last_sent();
    assert_eq!(first.header.flags, FLAG_SYN | FLAG_ACK);
    assert_eq!(rig.server.syn_pending(), 1);

    // SYN cùng 4-tuple nhưng ISN khác (client restart/abort): reset entry cũ bằng RST.
    let new_isn = isn.wrapping_add(0x1000);
    rig.send_from_client(peer_port, new_isn, 0, FLAG_SYN, &[]);
    assert!(rig.pump_once());
    let rst = rig.last_sent();
    assert_eq!(rst.header.flags, FLAG_RST | FLAG_ACK);
    assert_eq!(rst.header.seq, 0);
    assert_eq!(rst.header.ack, new_isn.wrapping_add(1));
    assert_eq!(rig.server.syn_pending(), 0, "entry cũ phải bị xoá");
    assert_eq!(rig.server.stats().rst_sent, 1);
    assert_eq!(rig.server.stats().syn_resets, 1);

    // SYN mới sau reset được nhận với ISS mới, không kẹt 4-tuple.
    rig.send_from_client(peer_port, new_isn, 0, FLAG_SYN, &[]);
    assert!(rig.pump_once());
    let synack = rig.last_sent();
    assert_eq!(synack.header.flags, FLAG_SYN | FLAG_ACK);
    assert_ne!(
        synack.header.seq, first.header.seq,
        "entry mới phải có ISS mới"
    );
    assert_eq!(rig.server.syn_pending(), 1);
    rig.send_from_client(
        peer_port,
        new_isn.wrapping_add(1),
        synack.header.seq.wrapping_add(1),
        FLAG_ACK,
        &[],
    );
    assert!(rig.pump_once());
    assert_eq!(rig.server.pending(), 1);
}

#[test]
fn syn_tren_conn_dang_cho_accept_reset_va_giai_phong_hang_cho() {
    let mut rig = Rig::new(Rig::default_config());
    let peer_port = 40601;
    let isn = 0x9400_0001u32;
    rig.handshake(peer_port, isn);
    assert_eq!(rig.server.pending(), 1);

    // SYN thuần trên tuple đã Established (còn trong hàng accept): RFC 793 reset.
    rig.send_from_client(peer_port, isn, 0, FLAG_SYN, &[]);
    assert!(rig.pump_once());
    let rst = rig.last_sent();
    assert_eq!(rst.header.flags, FLAG_RST | FLAG_ACK);
    assert_eq!(rst.header.seq, 0);
    assert_eq!(rst.header.ack, isn.wrapping_add(1));
    assert_eq!(rig.server.pending(), 0, "conn trong hàng accept bị xoá");
    assert_eq!(rig.server.stats().rst_sent, 1);
    assert_eq!(rig.server.stats().syn_resets, 1);

    // Tuple dùng lại được ngay, không chờ timeout.
    let new_isn = isn.wrapping_add(0x2000);
    rig.send_from_client(peer_port, new_isn, 0, FLAG_SYN, &[]);
    assert!(rig.pump_once());
    let synack = rig.last_sent();
    assert_eq!(synack.header.flags, FLAG_SYN | FLAG_ACK);
    assert_eq!(synack.header.ack, new_isn.wrapping_add(1));
    assert_eq!(rig.server.syn_pending(), 1);
}

// ================================================================ 6c. RTO/retransmit (KT-868)

#[test]
fn synack_rto_co_tran_va_het_han_dung_luc() {
    let mut cfg = Rig::default_config();
    cfg.retransmit = 100;
    let mut rig = Rig::new(cfg);
    let t0 = rig.pump.time;
    let peer_port = 40701;
    rig.send_from_client(peer_port, 0x9500_0001, 0, FLAG_SYN, &[]);
    assert!(rig.pump_once());
    let first = rig.last_sent();
    let mut total = 0usize;
    for round in 1..=u64::from(MAX_RETRANSMITS) + 2 {
        let mut emits = ServerEmits::new();
        let expired = rig.server.poll_timers(t0 + round * 100, &mut emits);
        assert_eq!(expired, 0, "chưa tới syn_timeout");
        for emit in emits.iter() {
            assert_eq!(emit.peer_ip, CLIENT_IP);
            assert_eq!(emit.header.flags, FLAG_SYN | FLAG_ACK);
            assert_eq!(emit.header.seq, first.header.seq, "cùng ISS khi gửi lại");
            assert_eq!(emit.header.ack, first.header.ack);
            total += 1;
        }
    }
    assert_eq!(total, MAX_RETRANSMITS as usize, "chỉ gửi lại tối đa 3 lần");
    assert_eq!(
        rig.server.stats().syn_rto_retransmits,
        u32::from(MAX_RETRANSMITS)
    );
    assert_eq!(
        rig.server.syn_pending(),
        1,
        "hết lượt thử vẫn chờ syn_timeout"
    );
    let mut emits = ServerEmits::new();
    assert_eq!(
        rig.server.poll_timers(t0 + SYN_TIMEOUT, &mut emits),
        1,
        "syn_timeout dọn entry"
    );
    assert_eq!(rig.server.syn_pending(), 0);
    assert!(emits.is_empty());
}

#[test]
fn fin_trong_hang_cho_retransmit_theo_rto_va_dung_khi_ack() {
    let mut cfg = Rig::default_config();
    cfg.retransmit = 100;
    let mut rig = Rig::new(cfg);
    let peer_port = 40801;
    let isn = 0x9600_0001u32;
    rig.handshake(peer_port, isn);
    let t0 = rig.pump.time;
    let fin = rig
        .server
        .queued_mut(0)
        .expect("conn trong hàng chờ")
        .close()
        .expect("FIN hợp lệ");
    assert_eq!(fin.flags, FLAG_FIN | FLAG_ACK);

    // Lần poll đầu chỉ hẹn giờ; chưa gửi lại.
    let mut emits = ServerEmits::new();
    assert_eq!(rig.server.poll_timers(t0 + 1, &mut emits), 0);
    assert!(emits.is_empty());

    let mut emits = ServerEmits::new();
    assert_eq!(rig.server.poll_timers(t0 + 1 + 100, &mut emits), 0);
    assert_eq!(emits.len(), 1, "FIN phải được gửi lại theo RTO");
    let retx = emits.get(0).expect("emit");
    assert_eq!(retx.peer_ip, CLIENT_IP);
    assert_eq!(retx.header.flags, FLAG_FIN | FLAG_ACK);
    assert_eq!(retx.header.seq, fin.seq, "cùng seq của FIN");
    assert_eq!(retx.header.ack, fin.ack);
    assert_eq!(rig.server.stats().fin_retransmits, 1);
    assert_eq!(
        rig.server
            .queued(0)
            .expect("conn trong hàng chờ")
            .fin_retries(),
        1
    );

    // ACK FIN ⇒ dừng gửi lại.
    rig.send_from_client(
        peer_port,
        isn.wrapping_add(1),
        fin.seq.wrapping_add(1),
        FLAG_ACK,
        &[],
    );
    assert!(rig.pump_once());
    assert!(rig
        .server
        .queued(0)
        .expect("conn trong hàng chờ")
        .fin_acked());
    let mut emits = ServerEmits::new();
    rig.server.poll_timers(t0 + 1 + 200, &mut emits);
    assert!(emits.is_empty(), "FIN đã ACK thì không gửi lại");
}

// ================================================================ 7. trần backlog + hàng chờ accept

#[test]
fn backlog_and_accept_queue_limits_refuse_with_rst() {
    let mut cfg = Rig::default_config();
    cfg.backlog = 2;
    let mut rig = Rig::new(cfg);

    // Hai SYN đầu vào SynReceived (đầy backlog = 2).
    rig.send_from_client(41001, 0xa000_0001, 0, FLAG_SYN, &[]);
    assert!(rig.pump_once());
    let iss_a = rig.last_sent().header.seq;
    rig.send_from_client(41002, 0xa100_0001, 0, FLAG_SYN, &[]);
    assert!(rig.pump_once());
    let iss_b = rig.last_sent().header.seq;
    assert_eq!(rig.server.syn_pending(), 2);

    // SYN thứ ba bị từ chối bằng RST|ACK (ack = seq + 1), không tạo entry.
    rig.send_from_client(41003, 0xa200_0001, 0, FLAG_SYN, &[]);
    assert!(rig.pump_once());
    let rst = rig.last_sent();
    assert_eq!(rst.header.flags, FLAG_RST | FLAG_ACK);
    assert_eq!(rst.header.ack, 0xa200_0002);
    assert_eq!(rst.header.dst_port, 41003);
    assert_eq!(rst.header.seq, 0, "RST cho SYN không ACK: seq = 0");
    assert_eq!(rig.server.syn_pending(), 2);
    assert_eq!(rig.server.stats().syn_refused, 1);
    assert_eq!(rig.server.stats().rst_sent, 1);

    // Hoàn tất A và B ⇒ hàng chờ accept đầy (MAX_ACCEPT_QUEUE = 2).
    rig.send_from_client(41001, 0xa000_0002, iss_a.wrapping_add(1), FLAG_ACK, &[]);
    assert!(rig.pump_once());
    rig.send_from_client(41002, 0xa100_0002, iss_b.wrapping_add(1), FLAG_ACK, &[]);
    assert!(rig.pump_once());
    assert_eq!(rig.server.syn_pending(), 0);
    assert_eq!(rig.server.pending(), MAX_ACCEPT_QUEUE);

    // C thử lại: SYN được nhận (backlog trống) nhưng ACK3 khi queue đầy ⇒ RST.
    rig.send_from_client(41003, 0xa200_0001, 0, FLAG_SYN, &[]);
    assert!(rig.pump_once());
    let synack_c = rig.last_sent();
    assert_eq!(synack_c.header.flags, FLAG_SYN | FLAG_ACK);
    assert_eq!(rig.server.syn_pending(), 1);
    rig.send_from_client(
        41003,
        0xa200_0002,
        synack_c.header.seq.wrapping_add(1),
        FLAG_ACK,
        &[],
    );
    assert!(rig.pump_once());
    let rst_c = rig.last_sent();
    assert_eq!(rst_c.header.flags, FLAG_RST | FLAG_ACK);
    assert_eq!(rst_c.header.ack, 0xa200_0002);
    assert_eq!(rst_c.header.seq, synack_c.header.seq.wrapping_add(1));
    assert_eq!(rig.server.syn_pending(), 0);
    assert_eq!(rig.server.pending(), 2, "queue vẫn giữ A, B");
    assert_eq!(rig.server.stats().refused_accept, 1);
    assert_eq!(rig.server.stats().rst_sent, 2);

    // accept FIFO: A rồi B; C không bao giờ được accept.
    let a = rig.accept().expect("A");
    assert_eq!(rig.conn(a).remote_port(), 41001);
    let b = rig.accept().expect("B");
    assert_eq!(rig.conn(b).remote_port(), 41002);
    assert!(rig.accept().is_none());
}

#[test]
fn stray_segment_to_listening_port_gets_rst() {
    let mut rig = Rig::new(Rig::default_config());
    rig.send_from_client(42001, 0x1111_0001, 0x2222_0002, FLAG_ACK, &[]);
    assert!(rig.pump_once());
    let rst = rig.last_sent();
    assert_eq!(rst.header.flags, FLAG_RST | FLAG_ACK);
    assert_eq!(rst.header.seq, 0x2222_0002, "RST cho ACK: seq = SEG.ACK");
    assert_eq!(rst.header.ack, 0x1111_0001, "ack = SEG.SEQ");
    assert_eq!(rig.server.syn_pending(), 0);
    assert_eq!(rig.server.pending(), 0);
    assert_eq!(rig.server.stats().rst_sent, 1);
}

// ================================================================ 8. ISS từ clock + bộ đếm

#[test]
fn iss_mixes_clock_into_handshake() {
    // Cùng seed/now/tuple/counter ⇒ cùng ISS (hàm thuần của clock + bộ đếm).
    let mut a = Rig::new(Rig::default_config());
    a.pump.time = 5_000;
    a.send_from_client(44001, 0x5555_0001, 0, FLAG_SYN, &[]);
    assert!(a.pump_once());
    let iss_a = a.last_sent().header.seq;

    let mut b = Rig::new(Rig::default_config());
    b.pump.time = 5_000;
    b.send_from_client(44001, 0x5555_0001, 0, FLAG_SYN, &[]);
    assert!(b.pump_once());
    let iss_b = b.last_sent().header.seq;
    assert_eq!(iss_a, iss_b, "cùng đầu vào ⇒ cùng ISS");

    let mut c = Rig::new(Rig::default_config());
    c.pump.time = 6_000;
    c.send_from_client(44001, 0x5555_0001, 0, FLAG_SYN, &[]);
    assert!(c.pump_once());
    let iss_c = c.last_sent().header.seq;
    assert_ne!(iss_c, iss_a, "clock khác ⇒ ISS khác");
}

// ================================================================ 9. nhiều kết nối tuần tự

#[test]
fn sequential_connections_reuse_fixed_memory_and_change_iss() {
    let mut rig = Rig::new(Rig::default_config());
    let peer_port = 43001;
    let rounds = 12u32;
    let mut previous_iss: Option<u32> = None;
    let mut isn = 0x1000_0001u32;
    // Đồng hồ giữ nguyên suốt vòng lặp ⇒ ISS đổi là nhờ **bộ đếm** trong server.
    let fixed_time = rig.pump.time;

    for round in 0..rounds {
        rig.send_from_client(peer_port, isn, 0, FLAG_SYN, &[]);
        assert!(rig.pump_once(), "round {round}: SYN được xử lý");
        let synack = rig.last_sent();
        assert_eq!(synack.header.flags, FLAG_SYN | FLAG_ACK);
        assert_eq!(synack.header.ack, isn.wrapping_add(1));
        let iss = synack.header.seq;
        if let Some(previous) = previous_iss {
            assert_ne!(
                iss, previous,
                "round {round}: ISS phải đổi khi nối lại cùng 4-tuple"
            );
        }
        previous_iss = Some(iss);
        assert_eq!(rig.pump.time, fixed_time);

        let payload = format!("ping-{round}");
        rig.send_from_client(
            peer_port,
            isn.wrapping_add(1),
            iss.wrapping_add(1),
            FLAG_ACK | FLAG_PSH,
            payload.as_bytes(),
        );
        assert!(rig.pump_once());
        assert_eq!(
            rig.last_sent().header.ack,
            isn.wrapping_add(1).wrapping_add(payload.len() as u32)
        );
        assert_eq!(rig.server.pending(), 1);
        let index = rig.accept().expect("accept");
        assert_eq!(rig.conn(index).state(), ServerState::Established);
        let mut out = [0u8; 32];
        let n = rig.conn_recv(index, &mut out);
        assert_eq!(&out[..n], payload.as_bytes());

        let reply = b"pong";
        let data = rig.conn_send(index, reply).expect("send");
        assert_eq!(data.seq, iss.wrapping_add(1));
        assert_eq!(
            data.ack,
            isn.wrapping_add(1).wrapping_add(payload.len() as u32)
        );
        let client_seq = isn.wrapping_add(1).wrapping_add(payload.len() as u32);
        let server_next = data.seq.wrapping_add(reply.len() as u32);

        // Client ACK dữ liệu server rồi FIN.
        rig.send_from_client(peer_port, client_seq, server_next, FLAG_ACK, &[]);
        assert!(rig.pump_once());
        rig.send_from_client(peer_port, client_seq, server_next, FLAG_ACK | FLAG_FIN, &[]);
        assert!(rig.pump_once());
        let ack_fin = rig.last_sent();
        assert_eq!(ack_fin.header.flags, FLAG_ACK);
        assert_eq!(ack_fin.header.ack, client_seq.wrapping_add(1));
        assert_eq!(rig.conn(index).state(), ServerState::CloseWait);

        // Server close (peer FIN rồi) → LastAck + FIN; client ACK ⇒ Closed.
        let fin = rig.conn_close(index).expect("close");
        assert_eq!(fin.flags, FLAG_FIN | FLAG_ACK);
        assert_eq!(fin.seq, server_next);
        let client_after_fin = client_seq.wrapping_add(1);
        rig.send_from_client(
            peer_port,
            client_after_fin,
            fin.seq.wrapping_add(1),
            FLAG_ACK,
            &[],
        );
        assert!(rig.pump_once());
        assert_eq!(rig.conn(index).state(), ServerState::Closed);

        // `SocketServer::close` = `sessions[index].take()` — thu hồi ô phiên.
        rig.session_close(index);
        assert_eq!(rig.server.pending(), 0, "round {round}: accept queue rỗng");
        assert_eq!(rig.server.syn_pending(), 0, "round {round}: backlog rỗng");
        assert!(rig.server.accept().is_none());
        assert_eq!(rig.accepted.iter().filter(|slot| slot.is_some()).count(), 0);

        isn = isn.wrapping_add(0x0101_0101);
    }

    let stats = rig.server.stats();
    assert_eq!(stats.syns, rounds);
    assert_eq!(stats.established, rounds);
    assert_eq!(stats.accepted, rounds);
    assert_eq!(stats.syn_retransmits, 0);
    assert_eq!(stats.syn_refused, 0);
    assert_eq!(stats.syn_timeouts, 0);
    assert_eq!(stats.refused_accept, 0);
    assert_eq!(stats.rst_received, 0);
    assert_eq!(stats.rst_sent, 0);

    // Bộ nhớ cố định vẫn dùng được sau 12 lượt: một kết nối mới nữa trên tuple khác.
    let final_port = 43002;
    let (iss, _) = rig.handshake(final_port, 0x2222_0001);
    assert_ne!(Some(iss), previous_iss, "ISS đổi sau vòng lặp");
    assert_eq!(rig.server.pending(), 1);
    let last = rig.accept().expect("kết nối thứ 13");
    assert_eq!(rig.conn(last).remote_port(), final_port);
}

// ================================================================ 10. send / close fail-closed

#[test]
fn send_is_fail_closed_on_window_and_mss() {
    let mut rig = Rig::new(Rig::default_config());
    let peer_port = 45001;
    let isn = 0x1234_0001u32;
    let (iss, _) = rig.syn(peer_port, isn);
    // ACK3 quảng bá cửa sổ peer = 2 byte.
    rig.send_with_window(
        peer_port,
        isn.wrapping_add(1),
        iss.wrapping_add(1),
        FLAG_ACK,
        2,
        &[],
    );
    assert!(rig.pump_once());
    let index = rig.accept().expect("estab");
    assert_eq!(rig.conn(index).snd_wnd(), 2);
    let sent_before = rig.pump.sent.len();

    // Lớn hơn cửa sổ peer ⇒ WindowTooSmall, không gửi gì.
    assert_eq!(
        rig.conn_send(index, b"abc").expect_err("vượt cửa sổ"),
        TcpError::WindowTooSmall
    );
    assert_eq!(
        rig.pump.sent.len(),
        sent_before,
        "không gửi frame khi từ chối"
    );
    // Vừa cửa sổ ⇒ gửi được.
    let data = rig.conn_send(index, b"ab").expect("vừa cửa sổ");
    assert_eq!(data.seq, iss.wrapping_add(1));
    assert_eq!(rig.pump.sent.len(), sent_before + 1);

    // Cửa sổ 0 ⇒ ZeroWindow.
    rig.send_with_window(
        peer_port,
        isn.wrapping_add(1),
        data.seq.wrapping_add(2),
        FLAG_ACK,
        0,
        &[],
    );
    assert!(rig.pump_once());
    assert_eq!(rig.conn(index).snd_wnd(), 0);
    assert_eq!(
        rig.conn_send(index, b"x").expect_err("cửa sổ 0"),
        TcpError::ZeroWindow
    );

    // Cửa sổ mở lại: payload rỗng / quá MSS ⇒ PayloadTooLarge.
    rig.send_with_window(
        peer_port,
        isn.wrapping_add(1),
        data.seq.wrapping_add(2),
        FLAG_ACK,
        CLIENT_WINDOW,
        &[],
    );
    assert!(rig.pump_once());
    assert_eq!(
        rig.conn_send(index, &[]).expect_err("payload rỗng"),
        TcpError::PayloadTooLarge
    );
    let big = vec![0u8; 1461];
    assert_eq!(
        rig.conn_send(index, &big).expect_err("quá MSS"),
        TcpError::PayloadTooLarge
    );
    // close gửi FIN đúng một lần; close lần hai ⇒ NotEstablished.
    let fin = rig.conn_close(index).expect("close");
    assert_eq!(fin.flags, FLAG_FIN | FLAG_ACK);
    assert_eq!(rig.conn(index).state(), ServerState::FinWait1);
    assert_eq!(
        rig.conn_close(index).expect_err("đã gửi FIN"),
        TcpError::NotEstablished
    );
    assert_eq!(
        rig.conn_send(index, b"z").expect_err("đã gửi FIN"),
        TcpError::NotEstablished
    );
}

#[test]
fn active_close_finwait_and_closing_paths() {
    let mut rig = Rig::new(Rig::default_config());

    // (a) FinWait1 → FinWait2 (ACK FIN) → Closed (FIN peer).
    let isn_a = 0x0a0a_0001u32;
    let (iss_a, _) = rig.handshake(46001, isn_a);
    let a = rig.accept().expect("estab A");
    let fin_a = rig.conn_close(a).expect("close A");
    assert_eq!(fin_a.seq, iss_a.wrapping_add(1));
    assert_eq!(rig.conn(a).state(), ServerState::FinWait1);
    rig.send_from_client(
        46001,
        isn_a.wrapping_add(1),
        fin_a.seq.wrapping_add(1),
        FLAG_ACK,
        &[],
    );
    assert!(rig.pump_once());
    assert_eq!(rig.conn(a).state(), ServerState::FinWait2);
    rig.send_from_client(
        46001,
        isn_a.wrapping_add(1),
        fin_a.seq.wrapping_add(1),
        FLAG_ACK | FLAG_FIN,
        &[],
    );
    assert!(rig.pump_once());
    let ack = rig.last_sent();
    assert_eq!(ack.header.flags, FLAG_ACK);
    assert_eq!(ack.header.ack, isn_a.wrapping_add(2));
    assert_eq!(rig.conn(a).state(), ServerState::Closed);
    assert!(rig.conn(a).peer_fin());
    assert!(rig.conn(a).is_eof());

    // (b) FinWait1 + FIN peer trước khi FIN ta được ACK ⇒ Closing; ACK FIN ta ⇒ Closed.
    let isn_b = 0x0b0b_0001u32;
    let (iss_b, _) = rig.handshake(46002, isn_b);
    let b = rig.accept().expect("estab B");
    let fin_b = rig.conn_close(b).expect("close B");
    assert_eq!(rig.conn(b).state(), ServerState::FinWait1);
    rig.send_from_client(
        46002,
        isn_b.wrapping_add(1),
        iss_b.wrapping_add(1),
        FLAG_ACK | FLAG_FIN,
        &[],
    );
    assert!(rig.pump_once());
    assert_eq!(rig.conn(b).state(), ServerState::Closing);
    rig.send_from_client(
        46002,
        isn_b.wrapping_add(2),
        fin_b.seq.wrapping_add(1),
        FLAG_ACK,
        &[],
    );
    assert!(rig.pump_once());
    assert_eq!(rig.conn(b).state(), ServerState::Closed);
    assert!(rig.conn(b).peer_fin());
    assert!(rig.conn(b).is_eof());
}

/// Đệm nhận vòng: ghi/đọc qua điểm cuối mảng vẫn giữ đúng thứ tự byte và cửa sổ quảng bá.
#[test]
fn ring_buffer_keeps_order_across_wrap() {
    let mut rig = Rig::new(Rig::default_config());
    let peer_port = 47001;
    let isn = 0x0c0c_0001u32;
    let (iss, _) = rig.handshake(peer_port, isn);
    let index = rig.accept().expect("estab");

    let first: Vec<u8> = (0..700).map(|i| (i % 251) as u8).collect();
    rig.send_from_client(
        peer_port,
        isn.wrapping_add(1),
        iss.wrapping_add(1),
        FLAG_ACK | FLAG_PSH,
        &first,
    );
    assert!(rig.pump_once());
    assert_eq!(
        rig.last_sent().header.window,
        (RCV_BUF_CAP - first.len()) as u16
    );
    let mut out = vec![0u8; 900];
    let n = rig.conn_recv(index, &mut out[..500]);
    assert_eq!(&out[..n], &first[..500]);
    assert_eq!(rig.conn(index).buffered(), 200);

    // 700 byte nữa: 200 byte còn lại của `first` + 700 = 900 ≤ 1024, đệm ghi vòng qua cuối mảng.
    let second: Vec<u8> = (0..700).map(|i| (i % 251) as u8 ^ 0x5a).collect();
    let seq2 = isn.wrapping_add(1).wrapping_add(first.len() as u32);
    rig.send_from_client(
        peer_port,
        seq2,
        iss.wrapping_add(1),
        FLAG_ACK | FLAG_PSH,
        &second,
    );
    assert!(rig.pump_once());
    assert_eq!(
        rig.last_sent().header.window,
        (RCV_BUF_CAP - 900) as u16,
        "cửa sổ = đệm trống còn lại"
    );
    assert_eq!(rig.conn(index).buffered(), 900);
    let n = rig.conn_recv(index, &mut out);
    assert_eq!(n, 900);
    assert_eq!(&out[..200], &first[500..]);
    assert_eq!(&out[200..900], &second[..]);
    assert_eq!(rig.conn(index).buffered(), 0);
    let update = rig.conn(index).window_update();
    assert_eq!(update.flags, FLAG_ACK);
    assert_eq!(
        update.window, RCV_BUF_CAP as u16,
        "cửa sổ mở lại sau khi đọc"
    );
    assert_eq!(update.ack, seq2.wrapping_add(second.len() as u32));

    // Đệm đã rỗng sau khi vòng: ghi thêm một segment nhỏ vẫn đúng thứ tự.
    let third = b"after-wrap";
    let seq3 = seq2.wrapping_add(second.len() as u32);
    rig.send_from_client(
        peer_port,
        seq3,
        iss.wrapping_add(1),
        FLAG_ACK | FLAG_PSH,
        third,
    );
    assert!(rig.pump_once());
    let n = rig.conn_recv(index, &mut out);
    assert_eq!(&out[..n], third);
    assert_eq!(rig.conn(index).buffered(), 0);
}

/// Các hằng phải giữ đúng quan hệ (thứ tự bộ nhớ cố định tái dùng).
#[test]
fn constants_are_consistent() {
    assert_eq!(MAX_SYN_BACKLOG, 4);
    assert_eq!(MAX_ACCEPT_QUEUE, 2);
    assert!(RCV_BUF_CAP <= u16::MAX as usize);
    assert_eq!(RCV_BUF_CAP % 2, 0);
}

/// Kích thước struct/queue (in ra để báo cáo `KT-844b`: `MAX_INIT_PAGES = 96`, stack 32 KiB).
#[test]
fn struct_sizes_stay_within_fixed_budget() {
    let conn = std::mem::size_of::<ServerConn>();
    let server = std::mem::size_of::<TcpServer>();
    println!(
        "size: ServerConn={conn} TcpServer={server} ServerConfig={} ServerResult={} ServerActions={} ServerStats={} queue_bytes={}",
        std::mem::size_of::<ServerConfig>(),
        std::mem::size_of::<vifast_net::tcp_server::ServerResult>(),
        std::mem::size_of::<ServerActions>(),
        std::mem::size_of::<vifast_net::tcp_server::ServerStats>(),
        conn * MAX_ACCEPT_QUEUE,
    );
    assert!(
        conn <= RCV_BUF_CAP + 128,
        "ServerConn phải chỉ là metadata nhỏ + đệm RCV_BUF_CAP"
    );
    assert!(
        server <= conn * MAX_ACCEPT_QUEUE + 512,
        "TcpServer phải là config + SynEntry tĩnh + hàng chờ cố định"
    );
}
