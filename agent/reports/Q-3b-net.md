# Q-3b — mở khoá mạng cho shell (nối tiếp KT-724 BLOCKED)

**Trạng thái**: hoàn thành phần mở khoá ba tầng + vòng phục vụ netsrv + `nc`; QEMU dương và âm
xanh trên ảnh `product-general`; **chưa** chạy T2 (việc của Lead). Nhánh `task/q3b-net`, base
`ac3e891d`; thay đổi **stage, không commit**.

Phạm vi Agent 0 duyệt (`D2-361`): `kernel/vifast-kbin-riscv64/src/{proc_rt,proc_boot}.rs`,
`user/netsrv/**`, `user/programs/shell.rs`, `test/boot/**` — không `spec/`, không
`kernel/vifast-core`. Vòng phục vụ nằm ở `user/programs/netsrv_qemu.rs` (chương trình U-mode của
netsrv; thư viện `user/netsrv/**` không sở hữu cửa sổ IPC/cap nên không phải sửa) — ghi rõ trong
`agent/JOURNAL/q3b-net.md`.

## Ba tầng đã mở

| tầng | trước (KT-724) | sau (Q-3b) |
|---|---|---|
| **endpoint `net`** | shell không có cap tới netsrv | `CNode.Copy` endpoint request/reply từ cnode riêng của netsrv sang cspace gốc của shell (hai ô mới ngoài bố cục cũ) |
| **`Frame` cho `buf`** | shell không có `Frame`; ô `RAM_UNTYPED` = `BOOT_CAP_NONE` | cap `Frame` một trang từ **trang IPC buffer có sẵn** của shell, đặt ở ô buffer mới; payload ở offset sau header (không đốt `Untyped`/mapping mới) |
| **`Stop::Blocked` trước `exec`** | `Blocked` của shell trước `exec` đầu ⇒ PANIC | nhánh riêng `Blocked` cho shell là nghỉ hợp lệ (watchdog vẫn canh); không PANIC ở cả ba phiên QEMU |

## netsrv và shell

- **netsrv**: `product-general` không còn vòng `yield` rỗng; vòng
  `NBRecv → note_received → read_received_caps → Frame.Map → SocketServer::handle →
  Frame.Unmap + CNode.Delete → reply`. Window nhận đổi sang bốn ô **trống** sau bố cục cũ
  (window cũ toàn ô đã có cap nên cap `Frame` bị bỏ mềm); reply đúng **method** thay vì luôn
  nhãn `open`. Giữ dòng hợp đồng daemon/không `unregister` của runner cũ.
- **shell**: lệnh `nc <ip> <port>` chỉ biên dịch ở tổ hợp **cả** FS + exec; dùng `socket.vidl`
  sáu method (mã chép từ stub sinh, không sửa `build.rs`). Dương tính in
  `# shell: nc ok sent=… recv=…`; lỗi in `# shell: nc err=<mã> name=<Tên> stage=<bước>`
  (hết hạn chờ có hạn, không treo). Ảnh test/FS-only/exec-only giữ nguyên số lệnh và byte ELF.

## Kết quả QEMU

Ba phiên `product-general` (đúng ngân sách), target riêng, `-netdev user` + `virtio-net-pci`:
phiên đầu dương tính xanh và ca âm in đúng lỗi nhưng regex runner còn thiếu hậu tố `handle=…`;
phiên hai xanh toàn bộ trên cây trước khi dời hằng số; phiên cuối (cây cuối) toàn bộ phép kiểm
xanh. Log `agent/JOURNAL/q3b/nc.log`:

```text scope=agent/JOURNAL/q3b/nc.log
# product net: shell ep=45 reply=48 buf=51 buf_pa=0x82010000 req=1 rep=1
# net: daemon=1 keepalive=1 unregister=0 (product-general)
# net: serve client=shell served=1 unmapped=0 cap_bad=0
# shell: nc ok sent=5 recv=5
# shell: nc err=17 name=IllegalOperation stage=connect handle=5
# product halt net: u-mode_exit=-1 device=1 ran=1
```

Ca âm chạy **cùng phiên** sau khi tắt echo server trên cùng cổng: lỗi có tên, không PANIC, prompt
còn sống, `exit` halt sạch. Runner: `test/boot/net-nc.sh` (dựng echo server host, một phiên QEMU
cho cả dương và âm).

## Đã kiểm

`cargo check` feature `product-all`, `product-shell`; `cargo clippy --features product-all --
-D warnings`; `cargo fmt --check`; `bash -n test/boot/net-nc.sh`; `verify-numbers` luật một;
ba phiên QEMU dọn sạch (không còn QEMU/python sống).

## Nợ

`nc` không dùng được trên ảnh `product-all` Mission vì `netsrv` buộc `Exit` trước `fs_qemu`
(trần mapping, `KT-449`) — gọi sẽ trả lỗi có tên; payload một request giới hạn trong một trang
IPC; runner chưa nối vào T2; nhánh `Blocked` là phòng ngự (đường `nc` hiện dùng `NBSend` +
`NBRecv` có hạn nên không chặn).
