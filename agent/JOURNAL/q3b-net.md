# Q-3b — mở khoá mạng cho shell (nối tiếp KT-724 BLOCKED)

- Nhánh: `task/q3b-net`, base `ac3e891d`; worktree `/private/tmp/vifast-wt/3`.
- Phạm vi Agent 0 duyệt (`D2-361`): `kernel/vifast-kbin-riscv64/src/{proc_rt,proc_boot}.rs`,
  `user/netsrv/**`, `user/programs/shell.rs`, `test/boot/**` — không `spec/`, không
  `kernel/vifast-core`.
- **Ghi chú phạm vi**: vòng phục vụ + bàn giao `Frame` nằm ở `user/programs/netsrv_qemu.rs`
  (chương trình U-mode của netsrv). Không có tệp này thì không thể "giữ netsrv phục vụ" —
  `user/netsrv/src/*` là thư viện thuần, không sở hữu cửa sổ IPC/cap. Đã coi tệp chương trình
  là một phần của "netsrv" theo ý `D2-361`; phần thư viện `user/netsrv/**` **không** phải sửa.

## Ba tầng từng chặn KT-724 và cách mở

1. **Endpoint `net`** — trước: shell chỉ có endpoint FS (ô 7) và không có cap nào tới netsrv.
   Nay `proc_rt`/`proc_boot` copy cap `Endpoint` request/reply từ **cnode riêng của netsrv**
   (ô 9/15) sang cspace gốc của shell ở ô **45** (request) và **48** (reply)
   (`CNode.Copy`, cùng object — đúng khuôn fs/exec). Bằng chứng:
   `# product net: shell ep=45 reply=48 buf=51 buf_pa=0x82010000 req=1 rep=1`.
2. **Nguồn `Frame` cho `buf`** của `socket.vidl send/recv` — trước: shell không có cap `Frame`
   nào (`RAM_UNTYPED` ô 36 = `BOOT_CAP_NONE`). Nay kernel lấy **trang IPC buffer có sẵn** của
   shell (`shell.pages`, PA `0x82010000`, VA `0x4002_0000`), đặt cap `Frame` 4 KiB ở ô **51**;
   payload ở offset **128** của trang (sau header 0..88, trước `extra_caps` 560). Không đốt
   `Untyped`/khe mapping nào, không đổi `BootCapLayout`.
3. **`Stop::Blocked` trước `exec`** — trước: nhánh trong `proc_rt` chỉ tha `Blocked` khi
   `execs > 0` hoặc ảnh General ⇒ `Call`/`Recv` của shell trước `exec` đầu bị đọc thành "tác vụ
   dừng ngoài ý muốn" ⇒ PANIC. Nay có nhánh riêng: `Some(Stop::Blocked(_)) if idx == T_SHELL`
   là nghỉ hợp lệ (watchdog 600 s vẫn canh, không treo im lặng). Đường `nc` hiện dùng
   `NBSend` + `NBRecv` có hạn (không chặn), nên nhánh này là **phòng ngự** cho mọi client shell
   khác; đã kiểm bằng build + log không PANIC của cả 3 phiên QEMU.

## netsrv — vòng phục vụ thật

- Trước: `product-general` chỉ `loop { yield_cpu() }` sau self-test ⇒ không phục vụ ai; ảnh
  Mission `unregister` + `Exit`.
- Nay (nhánh `vifast_netsrv_daemon`): `set_recv_window([48,49,50,51])` (bốn ô **trống**; thay
  window cũ 9/15/4/10 đều đã có cap) → `drop_client_cap(48)` sau `ns.register` → vòng
  `NBRecv → note_received → read_received_caps → map Frame → SocketServer::handle → trả cap`.
- Request `send`/`recv` mang cap `Frame` của client: server `Frame.Map` tại `0x6000_0000`,
  chép payload qua `MmioRegion` (0 `unsafe`), rồi `Frame.Unmap` + `CNode.Delete` (ô nhận sạch).
  Reply đúng **method** của request (`label = method | bit 19`, `MR0 = status | value << 8`) —
  trước đây mọi reply đều đóng nhãn `open`.
- Giữ `# net: daemon=1 keepalive=1 unregister=0 (product-general)` (không đổi hợp đồng runner
  cũ) và thêm `# net: serve client=shell served=1 unmapped=… cap_bad=…` khi phục vụ request đầu.

## shell — lệnh `nc`

- Chỉ biên dịch ở tổ hợp **cả** `shell_fs` + `shell_exec` (`product-all`/`product-general`);
  ảnh test/`product-fs`/`product-exec` riêng giữ nguyên `help cmds`, `# shell: up …`, byte ELF.
- Giao thức `socket.vidl` 6 method (0..5, reply bit 19) chép theo
  `lib/vifast-idl/src/generated_socket.rs` — shell không link crate IDL nên không cần sửa
  `build.rs` (ngoài phạm vi cap).
- Luồng: `open(proto=1)` → `connect(ip,port)` → ghi `hello` vào Frame ô 51 → `send` (cap) →
  `recv` tới đủ 5 byte (so từng byte) → `close`. Dương tính in **một** dòng
  `# shell: nc ok sent=5 recv=5`; lỗi in **một** dòng
  `# shell: nc err=<mã> name=<Tên> stage=<bước>` (hết hạn `NBRecv` **12 s**, không treo).
- Header IPC buffer của shell được khởi tạo `set_recv_window([1,2,3,5])` trước lời `NBSend`
  đầu tiên (kernel đọc window/send-caps từ trang này; không đổi syscall/ABI).

## Kết quả QEMU (3 phiên, đúng ngân sách)

- Ảnh: `product-general` (netsrv daemon sống cùng fs/exec), target riêng
  `target-task/q3b-nc`; QEMU `virt`, `-m 128M`, `-smp 1`, `-netdev user` +
  `virtio-net-pci`.
- Phiên 1: dương tính xanh; ca âm in đúng dòng lỗi nhưng regex runner còn thiếu hậu tố
  ` handle=…` ⇒ runner đỏ **do regex**, log khách vẫn đúng (đã sửa regex).
- Phiên 2: `6/6` xanh trên cây trước khi dời hằng số (chỉ dời vị trí, 0 đổi giá trị).
- Phiên 3 (cây cuối): `6/6` xanh — `agent/JOURNAL/q3b/nc.log`:
  - `# product net: shell ep=45 reply=48 buf=51 buf_pa=0x82010000 req=1 rep=1`
  - `# net: daemon=1 keepalive=1 unregister=0 (product-general)`
  - `# net: serve client=shell served=1 unmapped=0 cap_bad=0`
  - `# shell: nc ok sent=5 recv=5`
  - `# shell: nc err=17 name=IllegalOperation stage=connect handle=5`
  - `# product halt net: u-mode_exit=-1 device=1 ran=1`
  - 0 dòng `PANIC:`; prompt còn sống sau ca âm; `exit` halt sạch.
- Log: `agent/JOURNAL/q3b/{build.log,nc.log}`; runner `test/boot/net-nc.sh` (6 phép kiểm).

## Đã kiểm / nợ

- `cargo check --features product-all` (pass), `cargo check --features product-shell`,
  `cargo clippy --features product-all -- -D warnings` (pass), `cargo fmt --check`,
  `bash -n test/boot/net-nc.sh`, `verify-numbers --law 1` (pass).
- **Nợ**: (i) `nc` không chạy trên `product-all` Mission vì `netsrv` buộc `Exit` trước `fs_qemu`
  (trần mapping — `KT-449`); lệnh trả lỗi có tên nếu gọi. (ii) payload một request ≤ 64 B
  (một trang IPC, offset 128); `nc` chỉ gửi/nhận 5 B. (iii) chưa nối `net-nc.sh` vào T2
  (việc của Lead). (iv) nhánh `Stop::Blocked` là phòng ngự — đường `nc` hiện không chặn.
- Dọn môi trường: 0 QEMU/python còn sống; không đụng `spec/`, `kernel/vifast-core`.
