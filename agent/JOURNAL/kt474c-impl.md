# KT-474c — IRQ thật cho `netsrv` + UART RX bằng `Notification`

Base: `5068ca50` (nhánh `task/kt474c-gd6`, worktree `/private/tmp/vifast-wt/4`).
Ngân sách 2 h. Nguồn: `D2-327`/`D2-328`, khuôn `KT-474b` (`blksrv`/`proc_irq`) và `KT-474` (`input_qemu`).

## 1. Thay đổi

| Tệp | Thay đổi |
|---|---|
| `kernel/vifast-plat-riscv64/src/uart_console.rs` | `RX_EPOCH` tăng mỗi lần `push()` có byte thật + `rx_epoch()` (mốc "vừa có byte") |
| `kernel/vifast-kbin-riscv64/src/proc_abi.rs` | `SHELL_NTFN_SLOT = 44` (sau ô nháp 40..42 và `NETSRV_NTFN_SLOT = 43`) |
| `kernel/vifast-kbin-riscv64/src/proc_irq.rs` | `grant_shell_notification`, `signal_shell_uart`, `UartNotifyStats`, `print_uart_notify` (+ dòng `# irq rows:` đọc lại core/PLIC cho từng handler) |
| `kernel/vifast-kbin-riscv64/src/proc_rt.rs` | cấp Notification cho shell (chỉ `profile-general`), gọi `signal_shell_uart` sau `rx_window`, in `# uart:` ở halt; `Stop::Blocked` của shell là bình thường trên ảnh General |
| `kernel/vifast-kbin-riscv64/src/proc_netsrv.rs` | pha nạp `netsrv`: mở cửa sổ ngắt khi TCB chặn `BlockedOnNotification` + deadline signal (bằng chứng `# product net irq:`) |
| `kernel/vifast-kbin-riscv64/src/proc_rt.rs` | (a) cấp Notification ô 44 cho shell + `signal_shell_uart` sau `rx_window` + in `# uart:`; (b) `Stop::Blocked` của shell hợp lệ trên ảnh General; (c) `smp::release()` **trước** khối nạp — nếu để sau, cửa sổ ngắt pha nạp (2 s × 6 lần đo được) vượt `smp::ONLINE_TIMEOUT_TICKS` (2 s) ⇒ hart phụ `park_forever` (`u_harts=1`). Hart phụ vẫn chờ `RT_READY` (đặt sau boot) trước `dispatch`. |
| `kernel/vifast-kbin-riscv64/build.rs` | `--cfg shell_uart_ntfn` chỉ khi `PROFILE_GENERAL` ⇒ shell ELF của Mission (`product-all`) **không** đổi cfg |
| `user/programs/shell.rs` | `Err(ERR_EMPTY)` → `recv(NTFN_SLOT)` thay `yield_cpu()` khi có cfg; ảnh khác giữ nguyên |
| `user/netsrv/src/dev.rs` | `IrqWait = fn() -> bool`, `SysClock` arm/take_woke/disarm, `NetIrq`, `intx_line`, `Netsrv::{bind_irq, finish_irq, read_isr, counters}`; mốc "một request bắt đầu" = `clock.arm()` ở đầu `send_frame`/`recv_frame_wait` (engine gọi `now()` đúng một lần sau submit/trước poll) |
| `user/programs/netsrv_qemu.rs` | bind `GetLine → SetNotification` (chỉ `--cfg vifast_netsrv_daemon` = ảnh General), `wait_net_irq` + dòng `# net: irq`/`# net: irq_stats` |
| `kernel/vifast-plat-riscv64/src/user_run.rs` | `apply_ipc_return`: đọc `tcb.notif` **trước** vùng IPC — sửa lỗi thật: `netsrv` gọi `ns.register` rồi chờ ngắt, `area.info` còn stale nên badge bị nuốt (`(0,0)`) |
| `test/boot/product-general.sh` | 5 phép kiểm dương (`net_irq_wakes>0`, `ack_err=0`, `uart_notify_wakes>0`, `notify_err=0`) + ca âm `--negative net-no-irq` |

## 2. Sửa gốc phát hiện trong lúc chạy (đỏ-trước → xanh)

1. `netsrv` bind theo `Transport.dev` — `probe_assigned` hardcode `dev = 0` ⇒ line 32 (sai). Sửa: lấy
   `bdf.dev` từ `find_net` ⇒ line 34 (đúng `interrupt-map` của QEMU `virt`).
2. Shell `Recv(Notification)` bị vòng chạy chính coi là "tác vụ dừng ngoài ý muốn" ⇒ PANIC. Sửa:
   nhánh `Stop::Blocked` của shell hợp lệ trên `profile-general`.
3. `apply_ipc_return` ưu tiên vùng IPC stale hơn `tcb.notif` ⇒ ngắt đánh thức nhưng badge = 0
   (đo: `state_after=2` = TCB Ready nhưng `irq_wakes=0`). Sửa: `notif` trước, IPC sau.

## 3. Bằng chứng (log `/tmp/kt474c-t0/`)

### Đỏ-trước (base `5068ca50`, chưa sửa)
`baseline-general/positive.log`: **không có** dòng `# net: irq`, **không có** dòng `# uart:`;
`# irq drivers: windows=5254 irq_wakes=5254 deadlines=0 handlers=1 line=33 …` (chỉ handler FS).

### Sau sửa
`final-positive/positive.log` (product-general, `product-general.sh` **17/17**):
```
# net: irq line=34 pin=1 handler=0 bound=1 mode=notification
# net: irq_stats bound=1 irq_wakes=6 irq_timeouts=6 acks=6 isr_hits=6 ack_err=0 waits=12 …
# product net irq: windows=12 got=6 claims_delta=6 last_irq=34 state_after=2
# irq rows: … | line=33 delivered=5254 acked=5254 core_en=1 plic_en=1 | line=34 delivered=6 acked=6 core_en=1 plic_en=1
# uart: rx_epoch=1 notifications=1 notify_wakes=1 notify_pending=0 notify_err=0
```
`final-netnoirq2` (`--negative net-no-irq`, **8/8**): `# net: irq none stage=set_notification code=8 mode=poll bound=0`,
`# net: irq_stats bound=0 irq_wakes=0 …`, `# product net irq: windows=0 got=0 claims_delta=0 last_irq=10`,
DHCP/ping/TCP vẫn đúng bằng poll, 0 PANIC.

### Runner khác
- `test/boot/input.sh`: **ok 1** (dương + ca âm vắng thiết bị).
- `test/boot/vishell.sh`: **56/56**, 0 `not ok` (ảnh Mission `product-all`: shell không cfg, 0 đổi đường).
- `test/boot/nvme.sh`: **21/21**, fails=0.
- `test/boot/product-smp.sh`: **36/36**, fails=0 — `-smp 1` `u_harts=1`; `-smp 2/4` `u_harts=2 switch=1 refuse=0`, `# tlb: timeouts=0`; ca âm `single-hart` `u_harts=1` (phép dương ĐỎ đúng).

## 4. Vì sao ảnh Mission 0 đổi đường UART

`build.rs` chỉ truyền `--cfg shell_uart_ntfn` khi `PROFILE_GENERAL`; `proc_rt::build_rig` chỉ cấp
`Notification` ô 44 khi `profile-general`. `product-all` (vishell/nvme) vì vậy vẫn `ring.recv` +
`Yield` như trước; `netsrv` cũng chỉ bind khi `--cfg vifast_netsrv_daemon` (General).

## 5. Rủi ro / nợ

- Cửa sổ ngắt pha nạp `netsrv` dài tối đa `IRQ_WINDOW_TICKS` (2 s): request không có ngắt (poll
  rỗng) tốn 1 cửa sổ; đo được `irq_timeouts=6/12` nhưng tổng thời gian boot vẫn trong ngưỡng runner.
- `finish_irq` chỉ `Ack` khi wait thức bởi ngắt thật; deadline (badge 0) không `Ack` (line chưa bị
  mask) — đúng, nhưng nghĩa là "mất ngắt" thật vẫn chỉ thoát bằng deadline + poll có trần.
- Hồi quy đã bắt và vá: `product-smp` 2 fails (`u_harts=1` ở `-smp 2/4`) do boot dài hơn timeout
  release 2 s — vá bằng `smp::release()` trước khối nạp (mục 1); sau vá 36/36.
- Dòng `# net: irq_stats` có thêm trường chẩn đoán (`waits=… last_err=… last_mr0/1`): hữu ích để
  phân biệt "không có ngắt" với "ngắt tới nhưng payload mất" (đã dùng để tìm lỗi #3).
