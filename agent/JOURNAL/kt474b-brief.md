# Brief KT-474b — IRQ thật cho `blksrv`/`netsrv`/UART RX + nối pager vào `product-general`

Base: `main` sau `KT-473b` (0 % chồng `KT-475`). Nguồn: `KT-474` (`proc_irq.rs`), `KT-472` (`proc_pager.rs`),
`D2-323`/`D2-324`. Ngân sách **2,5 h**.

## Việc
1. Áp khuôn `proc_irq.rs` cho `user/blksrv` và `user/netsrv`: `IrqControl.GetLine` → `SetNotification` →
   `Notification::Wait` thay busy-poll (`PollClock`/`SPIN_LIMIT`); deadline timer notification cho timeout;
   ack/re-arm sau mỗi ISR. Giữ ca âm `no-irq` fail-closed (không bind được ⇒ không bật line, không nuốt ngắt).
2. UART RX: đăng ký line UART, wake shell khi có byte; bỏ `Yield`/spin chờ bàn phím.
3. Nối `proc_pager.rs` vào `product-general`: app U-mode crash ⇒ `fault_killed=1`, `kernel_alive=1`, 0 PANIC kernel.
4. Đo A/B: `irq_wakes` trên 3 driver > 0; spin/`Yield` giảm **> 90 %** (đếm trong log, không nới ngưỡng).
5. Chạy `nvme.sh`, `vishell.sh`, `product-general.sh`, `input.sh` xanh.

## Bẫy
- `NTFN_SLOT = 43` hardcode ở 2 nơi của `KT-474`; mở rộng phải giữ ràng buộc ô nháp 40..42.
- PLIC: `set_line` phải priority **trước** enable; QEMU `sifive_plic` cần ghi lại priority sau enable (bài học `KT-474`).
- Không sửa `test/boot/product-general.sh` của `KT-456` (ca `--negative iommu-dma`) theo cách phá ca đó.

## Bàn giao
stage + báo T0, số `irq_wakes`/spin trước-sau, log QEMU, rủi ro.
