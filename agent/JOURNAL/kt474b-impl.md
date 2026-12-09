# KT-474b — Đợt 3b Slot 2: IRQ thật cho driver khối + đo A/B (worktree slot 2)

Nhánh `task/kt474b-gd5`, base `6a2f6cd5` (sau `KT-473b`). Worktree `/private/tmp/vifast-wt/2`
(cây chính KHÔNG sửa). Ngân sách 2,5 h — **dừng ở phần đã đo được**, phần chưa làm ghi rõ ở §5.

## 1. Đã làm (một driver: `fs_qemu`/`virtio-blk` + khung kernel cho ảnh nhiều driver)

| Tệp | Thay đổi |
|---|---|
| `user/blksrv/src/lib.rs` | `IrqWait`/`NoWait`/`IrqClock` (chờ ngắt trong `Clock::deadline()` — đúng điểm ngay sau `notify`, trước vòng poll); `BlkDriver::{read,write,flush}_wait`; `Blksrv::{read_sector,write_sector,flush}_wait`; `Blksrv::read_isr()` (xoá nguồn INTx **trước** `Ack`); `intx_line(dev,pin)` (bảng swizzle INTx của QEMU `virt`, fail-closed); `interrupt_pin(ecam,bdf)`; bộ đếm `polls`/`total_polls()` (đo A/B) |
| `user/blksrv/tests/blk.rs` | +2 ca host: `kt474b_intx_line_theo_dtb_qemu_virt`, `kt474b_no_wait_giu_duong_poll` (16/16 PASS) |
| `user/programs/fs_qemu.rs` | `bind_blk_irq` (`IrqControl.GetLine` → `IrqHandler.SetNotification(48)`), `BlkWake` (`Notification.Wait` + `read_isr` + `Ack`), `BlkVol { dev, wake }` (mỗi I/O: chờ ngắt → poll 1 lần → ISR → Ack), evidence `# blk: irq …` / `# blk: irq_wakes=… polls=… ack_err=…`; **ca âm fail-closed** `# blk: irq none stage=… code=… mode=poll` |
| `kernel/.../proc_fs_srv.rs` | `FS_NTFN_SLOT = 48` + `Retype(Notification)` cấp cho driver, **chỉ** `profile-general` (ảnh Mission `product-all` giữ nguyên byte) |
| `kernel/.../proc_irq.rs` | `any_window` (cửa sổ ngắt chung cho nhiều driver), `notification_of`, `deadline_signal` (**deadline timer notification**: cửa sổ cạn hạn ⇒ `Signal(badge=0)` đánh thức waiter, `badge=0` không thể trùng ngắt thật vì `irq_deliver` giao `1<<line`) |
| `kernel/.../proc_rt.rs` | `DeviceIrqStats` + `wait_device_irq` (mở cửa sổ **chỉ khi** TCB `fs_qemu`/`netsrv` đang `BlockedOnNotification`), gọi ở đầu vòng chạy chính; evidence `# irq drivers: windows=… irq_wakes=… deadlines=…` |
| `kernel/.../proc_netsrv.rs` | `NETSRV_NTFN_SLOT = 43` + cấp `Notification` (rig đã sẵn; **chưa** nối driver `netsrv_qemu` — §5) |
| `kernel/.../Cargo.toml` | feature ca âm `blk-no-irq`, `net-no-irq` |
| `kernel/.../build.rs` | `--cfg blk_irq` cho `fs_qemu.elf` **chỉ** khi `PROFILE_GENERAL`; xuất `pager_kill.elf` ra `user-elfs/` để runner seed lên đĩa (chỉ ảnh General) |
| `kernel/.../proc_rt.rs` (vòng 2) | **pager cho `product-general`**: `user::set_pager_faults(true)` (chỉ `profile-general`) + nhánh `Stop::Fault` **kết liễu đúng TCB** (`transition_tcb → Inactive`, khuôn `KT-472`) khi đã có `exec`, in `# pager: fault_killed=1 kernel_alive=1 … halt_exit=139`, kết thúc phiên **sạch**; fault của shell trước mọi `exec` giữ nguyên PANIC cũ |
| `test/boot/product-general.sh` (vòng 2) | thêm **hai ca**, không đụng ca cũ: `--negative pager` (seed `/pager_kill.elf`, kịch bản tối thiểu `run /pager_kill.elf`, 5 anchor) và `--negative blk-no-irq` (ảnh `,blk-no-irq`, 6 anchor); `seed_disk` thêm `pager_kill.elf` **khi có** |

Bất biến giữ nguyên: `NTFN` đặt ở ô **48** cho rig FS vì `43..47` đã kín (`43` Frame chia sẻ
`blk.vidl`, `44` `SLOT_BLK_CAP`, `45` IPC frame, `46/47` `ep::BLK_REQ/REPLY`) và ba ô nháp
`40..42` phải trống cho `GetLine`; PLIC vẫn `priority` trước enable (KT-474) + ghi lại priority sau
enable (bài học `sifive_plic`); `Ack` **sau** `read_isr`.

## 2. Số đo A/B nguyên văn (QEMU thật, log `/tmp/kt474b-t0/`)

Hai nhánh **cùng cây, cùng ảnh**, chỉ khác cap `Notification` có/không (`--features
product-general[,blk-no-irq]`), chạy `bash test/boot/product-general.sh`:

**Nhánh B — có ngắt** (`pg-final`, `--image` không dùng; build thường):
```
# blk: irq line=33 pin=1 handler=0 bound=1 mode=notification
# blk: irq_wakes=13 irq_timeouts=0 acks=13 isr_hits=13 polls=0 ack_err=0
# product halt: shell_exit=0 … rx_windows=7153 rx_irqs=1 rx_bytes=17 …
# irq drivers: windows=5254 irq_wakes=5254 deadlines=0 handlers=1 line=33 delivered=5254 acked=5254 enabled=1
```

**Nhánh A — ca âm `blk-no-irq`** (`pg-neg`, ảnh `--features product-general,blk-no-irq`):
```
# blk: irq none stage=set_notification code=8 mode=poll
# blk: irq_wakes=0 irq_timeouts=0 acks=0 isr_hits=0 polls=0 ack_err=0
# product halt: shell_exit=0 … rx_windows=1860 rx_irqs=1 rx_bytes=17 …
# irq drivers: windows=0 irq_wakes=0 deadlines=0 handlers=1 line=33 delivered=0 acked=0 enabled=0
```
Cả hai nhánh: `# product-general: checks=12 fails=0`, 0 `PANIC`, mount + vishell + bigfile + lookup
+ netsrv sống đều xanh.

**Đọc số (trung thực):**
* `irq_wakes` driver: **0 → 13** lúc mount; cả phiên kernel giao **5254** ngắt thật và `Ack` **5254**
  (line 33 còn `enabled=1` sau `Ack` cuối).
* `polls` (số vòng quay `used->idx`): **0 → 0**. Trên `virtio-blk`/QEMU, DMA hoàn tất **trước** lần
  đọc `used->idx` đầu tiên ⇒ cả hai nhánh đều 0 vòng. **Không đo được "spin giảm > 90 %" trên thiết
  bị này** — tiêu chí đó của DoD **chưa đạt** (không phải nới ngưỡng, mà là phép đo suy biến).
* `rx_windows` (số vòng chạy chính): **1860 → 7153** — mỗi I/O nay chặn rồi được đánh thức qua cửa sổ
  kernel (`windows=5254`) ⇒ **nhiều lượt vòng hơn**, không phải ít hơn. Lợi ích của bản vá này là
  *kiến trúc* (driver không quay vòng chờ thiết bị) **không** phải tốc độ trên QEMU.

## 2b. Số đo **pager** (`KT-472` áp cho `product-general`, DoD #3)

`bash test/boot/product-general.sh --negative pager` — **5/5** kiểm xanh (`/tmp/kt474b-t0/pager3/`):
```
# pager: fault kind=Vm va=0x0 asid=0 access=Read reason=NotMapped sepc=0x40000062
# pager: fault_killed=1 kernel_alive=1 slot=1 tcb=43 execs=2 objects=162 caps=160 mappings=78 halt_exit=139
# product halt: shell_exit=139 fault_seen=0 events=1 … rx_windows=5277 rx_irqs=1 rx_bytes=17 …
# product halt net: u-mode_exit=-1 device=1 ran=1
# product halt fs: u-mode_exit=-1 device=1 ran=1
# general: model=machine_untyped bytes=635088 mappings_peak=85 untypeds=6 ok=1
```
0 `PANIC`, `netsrv`/`fs`/`namesrv` **sống** sau ca kill, phiên kết thúc bằng `# product halt:`.
Ứng dụng lỗi là `pager_kill.elf` (`KT-472`, đọc `NULL`) chạy bằng **đường `exec` thật** từ đĩa FS.

Cùng lúc: ca dương **12/12**, `--negative iommu-dma` **4/4** (ca `KT-456` nguyên vẹn),
`--negative blk-no-irq` **6/6** (`/tmp/kt474b-t0/noirq/`):
```
# blk: irq none stage=set_notification code=8 mode=poll
# irq drivers: windows=0 irq_wakes=0 deadlines=0 handlers=1 line=33 delivered=0 acked=0 enabled=0
# fs: mount ok …  /  # bigfile: write=4096 read=4096 match=1 … ok=1
```

## 3. T0 / cổng

| Phép kiểm | Kết quả |
|---|---|
| `cargo test -p vifast-core` (trước khi sửa) | **301 passed**, 0 failed (`/tmp/kt474b-t0/core.log`) |
| `cargo test -p vifast-sim` (trước khi sửa) | toàn bộ xanh (`/tmp/kt474b-t0/sim.log`) |
| `./bin/vifast check` (trước khi sửa) | **52/52 bước OK**, exit 0 (`/tmp/kt474b-t0/check.log`) |
| `./bin/vifast check` (sau khi sửa) | **52/52 bước OK**, exit 0 (`/tmp/kt474b-t0/check-after2.log`) — lần đầu 50/52 vì 2 bước bắt đúng lỗi của bản nháp: `E_STRICT_TEST_ONLY_WAKE` (biến cục bộ tên `wake` trong mã sản phẩm, `D2-144`) và `E_NO_ASSERT` (test mới chưa có khẳng định); đã sửa (đổi tên `irq_wait`, thêm khẳng định cho `IrqClock`) |
| `cargo test -p vifast-blksrv` (host, `--cfg rt_alloc`) | **16 passed** (14 cũ + 2 mới) |
| `bash test/boot/input.sh` | **ok 1**, PASS |
| `bash test/boot/nvme.sh` | **21/21**, fails=0 |
| `bash test/boot/vishell.sh` | **56/56**, 0 `not ok` |
| `bash test/boot/product-general.sh` | **12/12**, fails=0 |
| `… --negative iommu-dma` / `--negative no-net` | xem `/tmp/kt474b-t0/after/round4.log` |
| ca âm `blk-no-irq` | 12/12 xanh, `irq none stage=set_notification code=8`, 0 PANIC |

## 4. Vì sao ảnh Mission không đổi byte

`proc_fs_srv` chỉ cấp `Notification` khi `profile-general`, và `build.rs` chỉ truyền `--cfg blk_irq`
cho `fs_qemu.elf` khi `PROFILE_GENERAL` ⇒ `product-all` (vishell/nvme) chạy **đúng** đường poll cũ,
0 object/cap thêm. Đo được: lần đầu bật vô điều kiện, `vishell.sh` **ĐỎ** ca 34–37 (`/bigfile.elf`
exec không xong vì mount chậm hơn ⇒ shell cạn ngân sách `Yield` chờ reply FS) — đã gỡ bằng cổng
theo feature; sau đó `vishell.sh` 56/56.

## 5. CHƯA LÀM (báo rõ để Lead chia việc)

1. **`netsrv` IRQ** — **nợ kỹ thuật, có điểm chặn cụ thể**: rig `proc_netsrv::build` **đã** cấp
   `NETSRV_NTFN_SLOT = 43` (và feature ca âm `net-no-irq` đã khai), nhưng `netsrv_qemu.rs`
   **chưa** bind. Điểm chặn thật, không phải thiếu thời gian lập kế hoạch: `user/netsrv` chờ
   completion bằng `SysClock` (`Clock::now` ns qua syscall `ClockRead`) **dùng chung cho TX và
   RX**, không có mốc "một request bắt đầu" như `Blk::submit` (`deadline()` gọi **một** lần ngay
   sau `notify`). Muốn chờ ngắt đúng chỗ phải thêm vào `vifast-netsrv` một mốc **đầu request**
   (`Netsrv::send`/`poll` reset cờ) rồi mới `wait()` — tức sửa API crate + giữ 20 ca host của nó
   xanh; đó là việc ≥ 60 phút, **không** nhét vào 25 phút còn lại mà không có nguy cơ làm đỏ
   `product-general`/`product-all`. Hướng vá đã rõ: `IrqWait` (khuôn `vifast_blksrv`) +
   `bind_net_irq` (khuôn `bind_blk_irq`, line INTx của BDF NIC) + `read_isr` của `netdev` +
   `--cfg net_irq` chỉ `profile-general`.
2. **UART RX bằng `Notification`** — nợ: line 10 **thuộc kernel** (`uart_console::on_rx_irq`,
   không qua core `IrqHandler`), nên `IrqControl.GetLine(10)` sẽ trả `Busy`; đường đúng là
   kernel `notification_signal(ntfn_của_shell)` khi `on_rx_irq` đẩy byte (đã có
   `proc_irq::deadline_signal` làm khuôn cho phía kernel) + shell `recv(NTFN)` thay `ring.recv`
   + `Yield`. Chưa làm: cần cấp `Notification` cho rig shell **và** đổi vòng đọc của `shell.rs`
   (dùng chung với ảnh Mission ⇒ phải gate `--cfg`), ước ≥ 60 phút.

## 6. Rủi ro

* **Hiệu năng**: mỗi I/O khối đi qua một cửa sổ ngắt kernel (`windows=5254`) ⇒ vòng chạy chính
  nhiều lượt hơn (7153 vs 1860). Không sai chức năng, nhưng nếu sau này có driver I/O dày thì phải
  gộp cửa sổ (mở cửa sổ **trước** `rx_window` như hiện tại là đúng thứ tự, đừng đảo lại).
* **Mất ngắt**: `Notification.Wait` không có timeout trong ABI; đường thoát duy nhất là
  `deadline_signal` sau `IRQ_WINDOW_TICKS` (2 s). Đo được `deadlines=0` (chưa ca nào mất ngắt),
  nhưng ca "mất ngắt" **chưa** có test tiêm lỗi — chỉ có lý luận + nhánh code.
* **Ô 48 ≠ 43**: ràng buộc "ô nháp 40..42" giữ nguyên, nhưng `NTFN_SLOT` của rig FS **khác** số 43
  mà brief nêu (vì 43..47 đã dùng). Đã ghi trong `proc_fs_srv.rs`; nếu ai đọc brief rồi sửa số phải
  đọc lại bảng ô.
* **`product-all` không có đường ngắt**: nếu DoD đòi `irq_wakes > 0` trên ảnh Mission thì phải mở
  cổng `blk_irq` cho `product-all` **sau khi** vá cuộc đua "shell chạy trước mount" (ngân sách
  `Yield` chờ reply FS).
