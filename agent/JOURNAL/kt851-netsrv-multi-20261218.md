# KT-851 — netsrv đa listener (U5.2, `D2-383`; 2026-12-18)

Trạng thái: **REVIEW** (merge `016325b6`; chờ T2/nightly/soak cuối U5.2).
Nhánh `task/kt-851-netsrv`: `868baa4c` (test đỏ-trước host), `bb277e39` (code),
`3f993c0e` (chú thích kho TCP). Worktree sạch; 0 chạm `kernel/`, `spec/`, `agent/`.

## Vì sao

`KT-844b` chỉ có 1 listener/netsrv: `listen` cổng thứ 2 khác cổng trả `Busy`. Nợ ở `QUEUE.md`,
`kt844b-net-listen-20261218.md`. U5.2 mở `KT-851` (user, 0-spec) để netsrv giữ ≥2 listener.

## Thiết kế

- `MAX_LISTENERS = 2`; `MAX_SESSIONS = 4` **giữ nguyên** (không nới ngưỡng; test guard
  `assert_eq!(MAX_SESSIONS, 4)` không sửa); `MAX_SERVER_CONNS = 3` giữ nguyên.
- `TcpStore`: 2 ô lớn (`Empty`/`Listener(TcpServer)`/`Conn(ServerConn)`) + 2 ô `ServerConn` dự phòng,
  cấp một lần; cấp xen kẽ từng cặp (ô lớn + dự phòng ≤ 1 trang 4 KiB) để vừa heap 8 KiB; unit test
  `kho_tcp_vua_heap_8k` khoá biên. Khi 1 listener + 3 conn mà mở listener thứ hai, `ServerConn` trong ô
  lớn được dời sang ô dự phòng (logical slot/handle không đổi).
- `TcpResource::Listener(usize)` + `accept(handle)` chỉ lấy từ đúng listener; trùng cổng ⇒ `Busy(14)`;
  hết 2 ô listener ⇒ `Busy(14)`; đóng listener giải phóng cổng + ô; demux theo cổng đích;
  `poll_network` tick mọi listener.
- Shell: `listen <port> [n] [port2]` (tương thích ngược; `port2` mở listener thứ hai cùng lúc, marker
  `listen start`/`listen ok` theo từng cổng; đóng mọi handle trên nhánh lỗi/hết hạn).
- Harness `test/boot/net-listen.sh`: 2 hostfwd, client mode `dual`, thêm 5 phép kiểm ⇒ **15 TAP**
  (số bước cổng T2 không đổi).

## Đỏ-trước

- Host (`/tmp/kt851-red-host.log`, commit `868baa4c`): `test result: FAILED. 6 passed; 2 failed; 0 ignored`
  — `listen_hai_cong_khac_nhau_cung_luc_accept_dung_listener`: `listen cổng thứ hai khác cổng phải OK` —
  `left: 14 right: 0`; `hai_listener_dung_chung_max_sessions_va_tran_listener`: `left: 14 right: 0`.
- QEMU (`/tmp/kt851-red-qemu.log`, ảnh build từ base `2689efa8`, chỉ copy harness test nên `dirty=1`):
  `not ok 9 - listen đa: thiếu marker 'listen start port=45701' (netsrv chỉ 1 listener?)`;
  `# net-listen.sh: 1/12 phép kiểm ĐỎ` (exit 1).

## Xanh

- Host netsrv (`/tmp/kt851-green-netsrv-final.log`): lib **10**, e2e **19**, listen **9**, net **17** =
  **55 passed; 0 failed; 0 ignored** (đỏ→xanh 2 ca mới, thêm ca dời ô
  `doi_o_conn_sang_du_phong_khi_mo_listener_thu_hai`).
- Host `vifast-net`: **180 passed; 0 failed** (không sửa `lib/vifast-net`).
- Shell host (`--cfg rt_alloc --cfg shell_termsrv`): **2 passed; 0 failed**.
- Clippy `-D warnings`: netsrv `--all-targets` PASS; shell bộ cờ product PASS. `cargo fmt --check` PASS;
  `./bin/vifast rules` **PASS**.
- QEMU (ảnh sạch):
  - `net-listen.sh` ảnh sạch `bb277e39 dirty=0` (`target-task/kt851/logs-clean/listen.log`): **15/15**,
    `listen ok port=45700 accepted=1 recv=4 send=4` + `port=45701 accepted=1 recv=4 send=4`, 0 PANIC, halt sạch.
  - `net-nc.sh` (`target-task/kt851/logs-nc/nc.log`): **6/6**.
  - `guest-ws-direct.sh` ảnh sạch `bb277e39 dirty=0` (`target-task/kt851/logs-ws`): **12/12** (1 listener
    + 3 WS conns vẫn chạy; kết nối 4 không accept).
  - `desktop-actor-roles.sh` (`target-task/kt851/logs-actor`): **checks=6 fails=0 driver_rc=0** (1 SKIP đã biết).

## Tệp

- `user/netsrv/src/socket.rs`, `user/netsrv/src/stack.rs`, `user/netsrv/src/lib.rs`
- `user/netsrv/tests/listen.rs`
- `user/programs/shell.rs`
- `test/boot/net-listen.sh`

## Giới hạn / nợ

- `MAX_LISTENERS = 2` do heap `netsrv_qemu` 8 KiB (2 trang 4 KiB, bump allocator); listener thứ ba (cổng
  khác) trả `Busy(14)` — chưa hỗ trợ >2.
- `TcpResource::Listener` đổi từ unit sang tuple `(usize)` (chỉ test nội bộ cập nhật; không phải ABI/spec).
- `TcpSlot` dùng `#[allow(clippy::large_enum_variant)]` có chủ đích để giữ kích thước cố định vừa heap 8 KiB.
- Giữ nợ cũ: server-side chưa có RTO/retransmit; accept queue mỗi `TcpServer` vẫn 2.
- Không chạy `gate --fast`/`nightly`/full `check` trong nhánh (lead chạy sau merge).
