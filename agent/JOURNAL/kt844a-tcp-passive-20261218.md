# KT-844a — TCP passive-open trong `lib/vifast-net` (2026-12-18)

Trạng thái: **DONE** — merge `178105e7` (nhánh `task/kt-844a`: `40a33b36` code + `1e9c3679` đỏ-trước).
Task: `KT-844a` (`U5-1a`, `DM-07` phần 1; 0-spec, 0-kernel; base `d1ff0b0b`).

## Tệp
- MỚI `lib/vifast-net/src/tcp_server.rs` (1086 dòng ≤ R1 1500; SPDX; 0 unsafe; 0 dependency; no_std) — `TcpServer`/`ServerConn`, `ServerConfig`, `MAX_SYN_BACKLOG=4`, `MAX_ACCEPT_QUEUE=2`, `RCV_BUF_CAP=1024`, hàng chờ cố định, 0 cấp phát.
- SỬA `lib/vifast-net/src/lib.rs` (+5: `pub mod tcp_server` + bảng module).
- MỚI `lib/vifast-net/tests/tcp_server.rs` (1273 dòng; 16 test host).
- Không sửa `tcp.rs`/test cũ, không chạm `user/netsrv`, `spec/`, `kernel/`.

## Đỏ-trước (compile-red hợp lệ vì module/API chưa tồn tại)
- Commit test-only `1e9c3679`; `cargo test -p vifast-net --test tcp_server` ⇒ exit 101, log `/tmp/kt844a-red.log`:
  `error[E0432]: unresolved import vifast_net::tcp_server ... could not find tcp_server in vifast_net`
- `git grep -nE "tcp_server|SynReceived|pub fn listen|pub fn accept" d1ff0b0b -- lib/vifast-net/src` rỗng (mã cũ không có passive-open).

## Xanh (host; lead kiểm lại `cargo test -p vifast-net` 10:17 UTC: 43+10+16 passed)
- `cargo test -p vifast-net` ⇒ **164 passed; 0 failed; 0 ignored** (baseline 148 + 16 mới; `tcp.rs` 43, `tcp_client.rs` 10 giữ nguyên); log `/tmp/kt844a-green.log`.
- Suite mới: bắt tay 3 bước + SYN+ACK đúng seq/ack/checksum, checksum sai bỏ; SYN trùng ⇒ SYN+ACK idempotent; payload trên ACK3 + segment ngay sau; RST xoá SynReceived/accept-queue/accepted; FIN peer + đọc cạn đệm rồi EOF + half-close; timeout SynReceived (`tick` + quét trong `on_segment`); trần backlog/accept queue (RST|ACK); gói lạc → RST; ISS trộn clock + bộ đếm; 12 vòng cùng 4-tuple tái dùng bộ nhớ; send fail-closed (`WindowTooSmall`/`ZeroWindow`/`PayloadTooLarge`/`NotEstablished`); active close; ring buffer wrap; kích thước struct.
- `cargo clippy -p vifast-net --all-targets -- -D warnings` sạch; `cargo fmt --check -p vifast-net` sạch; `cargo check -p vifast-net --target riscv64gc-unknown-none-elf` OK (no_std).

## API handoff cho `KT-844b`
- `ServerConfig { our_ip, port, backlog, rcv_window, max_payload, syn_timeout, seed }`; `ServerConfig::new(our_ip, port, syn_timeout, seed)`; `validate()`.
- `TcpServer::new(cfg)`; `port()`, `syn_pending()`, `pending()`, `stats()`, `tick(now) -> usize`; `on_segment(now, src_ip, &TcpSegment) -> Result<ServerResult, TcpError>`; `accept() -> Option<ServerConn>` (non-blocking, FIFO).
- `ServerConn`: `on_segment`, `recv(&mut [u8]) -> usize`, `is_eof()`, `send(&[u8]) -> Result<TcpHeader, TcpError>`, `close() -> Result<TcpHeader, TcpError>`, `window_update() -> TcpHeader`; accessors `state()`, `peer_fin()`, `reset()`, `buffered()`, `local_ip/local_port/remote_ip/remote_port`, `iss/irs/snd_una/snd_nxt/rcv_nxt/snd_wnd`, `max_payload()`, `fin_sent()/fin_acked()`.
- `ServerState::{Established,CloseWait,FinWait1,FinWait2,Closing,LastAck,Closed}`; `ServerResult { actions: ServerActions, delivered, queued }`; `ServerActions` = list cố định `TcpHeader`; caller encode `header.encode(our_ip, peer_ip, payload, &mut tcp_buf)` rồi bọc IPv4/Ethernet (MAC qua ARP/Ethernet của `Stack`).
- Demux: parse IPv4+TCP; thử `ServerConn` đã accept theo 4-tuple `(src_ip, src_port, local_port)`; không khớp thì `TcpServer::on_segment(now, src_ip, &seg)` (tự xử lý SynReceived/queue/SYN mới/gói lạc; `Err(WrongPort)` = không thuộc listener); encode `actions` gửi qua `Pump`; mỗi vòng event loop gọi `tick(now)`.
- `SessionState::Listening` giữ `Option<TcpServer>`; `Connected` phía server giữ `Option<ServerConn>`; `MAX_SESSIONS=4` (1 Listening + tối đa 3 Connected). `listen(handle, port, backlog)`: validate port 1..=65535/backlog≥1; `backlog = min(MAX_SYN_BACKLOG)`; trùng cổng do `SocketServer` kiểm ⇒ `Busy`. `accept(handle)`: kiểm ô phiên trống **trước** khi `server.accept()` (đầy ⇒ `Busy`, không pop). `poll(listener)`: READABLE nếu `pending()>0`. `close(listener)`: drop `TcpServer`; `close(conn)`: `ServerConn::close()` (Established/CloseWait → gửi FIN) rồi `sessions[index].take()`. `recv` server: `n>0`; `n==0 && is_eof()` = peer đóng; `n==0 && !is_eof()` = chưa có dữ liệu (map quy ước non-blocking hiện có); nếu đọc mở lại cửa sổ từ nhỏ/0 ⇒ gửi `window_update()`.
- Kích thước (host 64-bit): `ServerConn=1080`, `TcpServer=2384`, `ServerConfig=40`, `ServerResult=72`, `ServerActions=56`, `ServerStats=48`, `queue_bytes=2160`; `SynEntry` 24 B × 4 = 96 B. 1 `TcpServer` + 3 `ServerConn` ≈ 5,6 KiB thêm — cân nhắc đặt tĩnh/cấp một lần hoặc đo stack (U-mode 32 KiB). `TcpServer`/`ServerConn` không `Copy` ⇒ `KT-844b` phải bỏ `Copy` của `Session` (Debug đã cài thủ công).
- Đệm nhận 1024 B/kết nối; header HTTP/WS >1024 B vẫn nhận dần được nếu app `recv` + `window_update`.

## Giới hạn/nợ
- Không RTO/retransmit dữ liệu/FIN tự động (chỉ SYN trùng → gửi lại SYN+ACK); không TIMEWAIT/2MSL (hai FIN xong → Closed ngay).
- Không ghép out-of-order: seq phải bằng `rcv_nxt`; lệch/trùng ⇒ bỏ dữ liệu + ACK lại. Segment vượt cửa sổ/đệm bị bỏ cả gói.
- Cửa sổ gửi như `tcp.rs`: chỉ kiểm `payload.len() <= snd_wnd`, không trừ byte in-flight.
- RST khớp 4-tuple được nhận không kiểm seq; SYN+ACK/SYN có payload tới listener ⇒ `BadFlags`; SYN trên tuple Established bị bỏ; SYN khác ISN trên tuple half-open ⇒ `BadState`.
- `TcpServer::on_segment` chỉ kiểm `dst_port` (caller lọc IP); một `TcpServer` = một cổng; trùng cổng nhiều listener do `SocketServer`.
- `TcpServer::stats()` không đếm sự kiện trên `ServerConn` đã accept; `ServerConn` không có byte counter; `recv` trả 0 cho cả "chưa có dữ liệu" và EOF (phân biệt `is_eof()`).
- Chưa chạm `user/netsrv`/`spec` (để `KT-844b`); lead kiểm lại test 10:17 UTC (43+10+16 passed), xong 10:15 UTC.
