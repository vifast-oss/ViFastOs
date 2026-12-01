# Review đối kháng W8h-1 → 5 vá (2026-12-02)

Review `review-w8h1` (chỉ đọc, `main @efd0e1d1`) kết luận: 7 PASS, 2 FAIL (mục 6, 10), phát hiện **F1 soundness**
+ **4 lỗi `KT-419`** + 3 tuyên bố "xanh" thiếu log. Đã vá và chứng nhận:

## `KT-419` — nhánh `task/kt419-fix` (`dac61127`), T1 **PASS 685 s**, merge `a43c2685`
1. `GetLine(0)`/`GetLine(1024)` lọt (core so `line > 1024`, PLIC hợp lệ `1..=1023`) ⇒ `IRQ_LINE_COUNT 1024→1023`
   + `line == 0 || line > max_line` ⇒ `RangeError 19`; test biên `0/1/1023/1024`, `live_handlers` không tăng.
2. Hook nền tảng không nguyên tử ⇒ tách `irq_handler_{bindable,ack_line,clear_line}` kiểm trước; `invoke_irq`
   gọi **hook trước**, commit core sau (rollback hook nếu commit bất khả); test hook lỗi ⇒ core không đổi + retry được.
3. Q5 in **`ObjId` thật** (`n1=202 n2=205 reused=0 monotonic=1`), test ép bảng trỏ id chết ⇒ `check_irqs` ĐỎ.
4. `CNode.Delete`/`Revoke` finalise handler (`Machine::finalise_irq_handler`: gỡ binding + mask + trả slot);
   test xoá cap cuối ⇒ line 10 cấp lại được, `check_caps/check_notifications/check_irqs` xanh; TAP 75 thêm
   `del/dead/slot_freed/line_free/regline/check3`.
5. `ktest.sh` pin cứng **`scalars=311 padding=1`** (cùng `bytes=180112 parts=31 sum=180112`).
Bằng chứng: core **209** (12 ca irq); mutant `mut-irq-no-ack` **KILLED 14,6 s** (log
`/tmp/kt403-mutants-6uj80ikc/mut-irq-no-ack.log`); QEMU 1 boot `ktest` **plan=76 ok=76 109 evidence**; `expected.txt` không đổi.

## `KT-420d` — nhánh `task/kt420d-fix` (`bdf960ba`), T1 **PASS 792 s**, merge `cf6c24ed`
**F1**: xoá `pub trait MmioAccess` + `pub struct VolatileBus`; backend chỉ `pub(crate) fn volatile_*`;
`MmioRegion` không generic; xoá `DmaBuf::from_raw_parts(_mut)`; `DmaBuf::new(region: DmaRegion, offset, len, iova)`
đòi **token opaque `DmaRegion`** (!Copy/!Clone, mint `pub(crate)` — `KT-420e` sẽ thay bằng mint từ cap `Frame`);
3 test âm surface (không lộ backend, không còn constructor tự do) + 43 test `vifast-urt`; `hello.elf` byte-identical.

## Lead nối cổng (F3) — commit `057260ce`
`steps_check` chạy `cargo test -p vifast-urt`; `product-riscv64.sh` thêm `pv_need` **`# u1a: heap src=frame frames=2`**
+ **quét ELF thật** `u1a.elf` bằng `objdump-no-privileged.sh` (2.783 lệnh, 0 đặc quyền); `--red-selftest` **21/21**.

## T2 cuối — `main @cf6c24ed`, 04:33:15–04:46:50 JST
`# gate-steps registered=84 ran=84 skipped=0 failed=0` — **PASS** (816 s) ⇒ W8h-1 chốt (trừ nợ `KT-419e`).
