# soak-aarch64 999/1000 — một boot đỏ do **log UART chen byte** (2026-11-29)

## Hiện tượng (bằng chứng máy)

`nightly --soak` @`cb776706` (cùng `build-inputs=e5bcd045` với T2 @`d04f3c9f`):

- `soak-riscv64 1000/1000` **PASS** (247 s).
- `soak-aarch64 999/1000` **FAIL** — đúng **một** boot `985/1000`:
  `# dòng shootdown không có 'acks=3' (thiếu ack)` / `thiếu 'ok=1'`.
  Log: `boot-985.log` (lưu cùng tệp này).

## Nguyên nhân (đọc log, không suy đoán)

Boot đỏ **không** phải lỗi chức năng TLB. Dòng thật trong log:

```
# ipi: mailbox empty# tlbi: shootdown va=0 intid=2
x60000000 targets=0xe expected=3 acks=3 waited=69520 timeout=0 send_failed=0x0 ok=1
```

So với boot xanh `boot-984.log`:

```
# tlbi: shootdown va=0x60000000 targets=0xe expected=3 acks=3 waited=274 timeout=0 send_failed=0x0 ok=1
```

Tức hai hart **ghi UART xen byte** vào nhau: `# ipi: mailbox empty` (in từ handler IPI ở hart
khác) chen vào giữa dòng `# tlbi: shootdown …`, làm dòng bằng chứng bị chẻ đôi. **Giá trị đúng vẫn
có** (`targets=0xe expected=3 acks=3 ok=1`), chỉ là không còn trên **một dòng** — checker soak
(theo hợp đồng "một dòng evidence") nên đỏ.

## Gốc

- `v2/kernel/vifast-plat-aarch64/src/pl011.rs::write_str` ghi **từng byte** không giữ khoá.
- `v2/kernel/vifast-kbin-aarch64/src/main.rs` (`Console::write_str`) và `smpcore.rs`
  (`SmpPlat::put_str`) gọi thẳng hàm này; nhiều hart in đồng thời (IPI handler, hart phụ, hart 0)
  ⇒ chèn byte ở mức UART, xác suất thấp (~1/1000 boot).
- **Không** do W8c: KT-417e chỉ đổi `vifast-core::vm` (aarch64 dùng động cơ objmem riêng);
  KT-420b chỉ thêm dòng `# build:`; KT-408f chỉ chạm plat-x86_64. Lớp lỗi này **có trước** W8c
  (in đa hart trong test), chỉ nay mới lộ vì soak aarch64 đủ 1.000 boot + checker dòng tuyệt đối.

## Xác nhận "có trước W8c" bằng git (không suy đoán)

`git log` của đường ghi console/hart:

- `v2/kernel/vifast-plat-aarch64/src/pl011.rs` — lần cuối `KT-406` (`6c1accd5`), **trước** W8c.
- `v2/kernel/vifast-kbin-aarch64/src/{smpcore.rs,trap.rs}` — lần cuối `KT-412` (`85e87451`) / `KT-338c`
  (`4d86ba7a`), **trước** W8c.
- Trong `124b84cd..HEAD`, tệp aarch64 duy nhất bị W8c chạm là `vifast-kbin-aarch64/src/main.rs`
  (`KT-420b` thêm dòng `# build:` **trước** khi SMP bật, hart 0) — không đổi đường ghi đa hart.

⇒ Lớp lỗi **có trước** W8c; W8c chỉ làm nó **lộ** vì lần đầu chạy soak aarch64 đủ 1.000 boot với
checker dòng tuyệt đối.

## Phân loại trung thực

- **Không** phải T-INFRA (không phải máy/QEMU treo): guest chạy đúng, bằng chứng đúng nội dung.
- Là **DEFECT log integrity** (thiếu khoá/atomic write cho console aarch64). Cần một task riêng
  (đề xuất `KT-425`-kiểu) để: thêm khoá IRQ-safe quanh `pl011::write_str` (hoặc buffer theo dòng),
  ca âm in đa hart; **không** nới checker soak, **không** retry lấy xanh (D2-07).
- Vì vậy lượt soak aarch64 **không** được tính là `1000/1000`; các lượt còn lại (x86_64, `-cpu max`,
  3 ảnh sản phẩm) chạy riêng để có bằng chứng từng phần, ghi rõ trong STATE.
