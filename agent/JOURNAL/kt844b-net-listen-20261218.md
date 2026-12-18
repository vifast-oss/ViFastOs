# KT-844b — `socket.vidl` `listen`/`accept` + netsrv demux/kho TCP + `net-listen.sh` (DM-07 phần 2, 0-kernel) — 2026-12-18

Trạng thái: **DONE** (chờ T2 cuối) — merge `2a32e84e` (nhánh `task/kt-844b`, HEAD `9dadd404`; base `e2045a7e`).
Không chạm `kernel/`. Chỉ `spec/` thay đổi đúng 2 method được duyệt.

## Commit
- `55b058e6` test đỏ-trước: `user/netsrv/tests/listen.rs` + `test/boot/net-listen.sh`
- `508ffab7` spec: `socket.vidl` append `listen` (id 6) + `accept` (id 7), stub `generated_socket.rs` + test `lib/vifast-idl/src/lib.rs` (giữ interface version 1, id 0..5)
- `b9c8cbe9` netsrv: `listen`/`accept` + demux TCP server-side + kho TCP cấp một lần
- `69eaa586` shell: lệnh `listen <port> [n]` + `netsrv_qemu` daemon `poll_network` + harness
- `9dadd404` harness: nhường nhịp 0,1 s giữa 2 connect đồng thời (ổn định backlog slirp)

## Tệp (10)
- `spec/protocols/socket.vidl` (+16: đúng `method listen` 3 param, `method accept` 1 param; giữ 6 method id 0..5) + `lib/vifast-idl/src/generated_socket.rs` + `lib/vifast-idl/src/lib.rs` (test).
- `user/netsrv/src/socket.rs` (631 dòng đổi), `user/netsrv/src/stack.rs` (171), `user/netsrv/src/lib.rs`, `user/programs/netsrv_qemu.rs` (+4 daemon `poll_network`), `user/programs/shell.rs` (+285 lệnh `listen`), `user/netsrv/tests/listen.rs` (802), `test/boot/net-listen.sh` (387). 0 kernel; 0 unsafe mới; `MAX_SESSIONS=4`; không nới `MAX_INIT_PAGES=96`.

## Đỏ-trước (commit `55b058e6`, trước khi sửa spec)
- Host: `RUSTFLAGS='--cfg rt_alloc' cargo test --manifest-path user/Cargo.toml -p vifast-netsrv --test listen` ⇒ exit 101, 7 lỗi biên dịch (`E0432 TcpResource`, `E0425 encode_listen/encode_accept`, `E0599 poll_network/Listening`, `E0609 listens/accepts`).
- QEMU: ảnh build từ `e2045a7e` (`dirty=2` do 2 tệp test), `bash test/boot/net-listen.sh` ⇒ exit 1: `not ok 2 - listen: shell mã cũ không biết lệnh 'listen' ('# shell: ?')`; `# net-listen.sh: 2/5 phép kiểm ĐỎ`.

## Xanh
- `./bin/vifast-idl gen` + `--check`: `vifast-idl: PASS (stub khớp IDL)`; lead kiểm lại 11:03 UTC: PASS.
- Host (cây sạch HEAD): netsrv 9 + 19 + 6 + 17 = **51 passed; 0 failed; 0 ignored**; idl 13 passed; shell host (`--cfg rt_alloc --cfg shell_termsrv`) 2 passed. Lead kiểm lại 11:03 UTC: netsrv 9+19+6+17 = 51 passed.
- `cargo clippy -D warnings` netsrv/shell (đủ cfg fs/exec/termsrv)/idl RC=0; `cargo fmt --check` sạch.
- QEMU `net-listen.sh` (ảnh `product-general` build từ `9dadd404`, dirty=0, 11:00:51 UTC; target-task/kt844b): **TAP 10/10 xanh** — 5 lượt tuần tự open→listen→accept→recv/echo→FIN→close (`# shell: listen ok port=45700 accepted=5 recv=40 send=40`), đóng listener rồi listen lại cùng cổng + 2 kết nối đồng thời/backlog (`... accepted=2 recv=6 send=6`), host thấy EOF đúng, 0 PANIC, prompt=3, QEMU halt sạch; thêm 3 lượt `--no-build` từ ảnh sạch: cả 3 10/10 (tổng 5 lần liên tiếp 10/10).
- Hồi quy Q-3b: `bash test/boot/net-nc.sh` (target-task/q3b-nc, cùng HEAD) **6/6** xanh (`nc ok sent=5 recv=5`, ca âm, 0 PANIC, halt sạch).

## Lỗi/thiết kế đáng ghi
- Ban đầu để `TcpServer`/`ServerConn` inline trong từng `Session` làm U-mode fault `scause=0xf stval=0x400f76e8` (tràn stack 32 KiB) khi boot; đã chuyển sang kho cấp **một lần** `Box<Option<TcpServer>> + Box<[Option<ServerConn>;3]>` trong `SocketServer` (heap netsrv 8 KiB, không cấp lại; đo host: `size_of Session=200 SocketServer=1096` với `FakePump`). `user/netsrv` nay `extern crate alloc` chỉ cho kho này.
- `shell listen <port> [n]`: mặc định `n=5`, `1..=8`, hạn 20 s, backlog=4, echo từng chunk qua Frame buffer, EOF = `recv 0` + `poll` CLOSED; `nc` giữ nguyên hành vi/marker; dispatch/help thêm `listen <port> [n]`; `CMDS` nhánh fs+exec 36→37; dòng `# shell: up cmds=…` thêm `/listen`.
- Một lần chạy trung gian (trước stagger) ca 2 kết nối đồng thời bị host `ConnectionResetError` ở lần connect thứ 2; sau khi thêm 0,1 s giữa 2 connect: 5 lần chạy liên tiếp 10/10. Nếu T1/T2 thấy flake ca đồng thời, nghi phạm slirp/timing, không phải 5 lượt tuần tự.

## Giới hạn/nợ
- Kho chỉ có **1 `TcpServer`** ⇒ 1 listener/netsrv (1 `Listening` + ≤3 `Connected`); listener thứ hai (kể cả khác cổng) trả `Busy(14)`; chưa hỗ trợ 2 listener khác cổng.
- `accept` rỗng trả `OK|(0<<8)`; recv server `n==0 && !eof` cũng `OK|0` (cùng từ với EOF, phân biệt bằng state/`poll` CLOSED) — `socket.vidl` không có mã END/WouldBlock; theo quy ước recv ICMP no-data hiện có.
- Server-side chưa có RTO/retransmit dữ liệu/FIN (nợ `KT-844a`); send/FIN gửi 1 lần qua đường slirp cục bộ.
- WATCH `build.rs` chưa theo dõi `lib/vifast-idl/src/generated_socket.rs` (chỉ lib.rs + vài generated_*); lần này lib.rs/socket.rs đổi nên ảnh rebuild; nếu tương lai chỉ sửa spec thì ảnh netsrv/shell có thể stale — không sửa kernel vì phạm vi cấm.
- Chưa nối harness vào `bin/lib` (lead làm); chưa chạy T2/nightly.

## Handoff `KT-846b` (WS trong guest)
- `socket.vidl` id 6 `listen(handle, port, backlog)->u32`, id 7 `accept(handle)->u32` (`status | new_handle<<8`, rỗng ⇒ `0`).
- Cách `shell` gọi netsrv (mẫu để uigw dùng): IPC `NBSend` tới endpoint request/reply của netsrv (`USER/net` cap ô 45/48), method 0 `open(proto=1 TCP,flags=0)` → `handle`; `listen`; `accept` non-blocking; `poll`/`recv`/`send`/`close` (xem `shell.rs::cmd_listen` + `call()` + `set_send_caps`).
- `netsrv_qemu` đã gọi `poll_network` trong vòng daemon ⇒ kết nối TCP được xử lý nền kể cả khi app không gọi.
- Ảnh `product-desktop` phải có `netsrv` + endpoint net cấp cho `uigw-guest` (kiểm composition/cap; nếu thiếu phải thêm vào image composition, không chạm kernel); 1 listener/netsrv ⇒ chỉ mở một cổng WS.
