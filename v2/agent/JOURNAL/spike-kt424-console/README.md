# Spike `KT-424` — log UART aarch64 nguyên tử theo dòng (**CHƯA hợp nhất, chưa xong**)

Nhánh **`spike/kt424-console`** @ `586b9597` (base `43816218`). Mục tiêu: hết cảnh `soak-aarch64
999/1000` đỏ vì hai hart chen byte giữa dòng `# tlbi: shootdown`.

## Đã làm (3 tệp, +437/−5)

- `pl011.rs`: `LineBuf` 256 B/hart, `absorb`/`flush_pending` (logic thuần host-testable);
  `static TX: [McsLock<LineBuf>; 8]` + `UART_FLUSH: McsLock<()>`; `write_str` chép vào buffer của
  hart đang chạy dưới `IrqState::save_and_disable()` (chống tự deadlock với handler IPI in cùng
  hart); dòng chỉ ra UART khi `\n`/đầy trần, một lần ghi nguyên tử dưới khoá; assert biên dịch
  `.data+.bss` bảng khoá ≤ 8 KiB (đo **4.776 B**). **0 call site đổi.**
- `ipi.rs`: `current_hart()` → `pub(crate)` (chỉ visibility).
- `tests/pl011_line.rs` (mới, **10 ca host**): ghép mảnh, hai dòng liền, dòng >256 B chia theo
  trần, byte cuối không newline khi `flush_pending`, kịch bản `# tlbi`/`# ipi` xen mảnh.
- T0 xanh: `cargo test -p vifast-plat-aarch64` 29 binary (pl011_line 10/10), check 3 target + host,
  fmt, clippy `-D warnings`; ngân sách product/ktest đo lại vẫn dưới trần.

## T1 ĐỎ — và đây **không** phải lỗi chức năng console

`gate --dev` trên nhánh: **68 bước OK, 1 bước đỏ** = `QEMU aarch64 (K4' bước 3)`.
Chạy lại riêng `run-aarch64.sh` trên nhánh: **36/38**, đỏ vì *một* TAP: `not ok 6 - high: PC at high
VA, translate matches PA`; các ca sau (blk/nonet/sendkey) đỏ **kéo theo** vì boot dừng sau TAP 6.

Nguyên nhân: **test mảnh manh theo offset trong trang** — không phải console:

| | base `43816218` | spike `586b9597` |
|---|---|---|
| `# conf image: text=` (ảnh ktest) | 228316 | **225840** (−2476) |
| `high_entry` VA | `0x…18a80` (trang 0x18000, offset 0xa80) | `0x…17fe4` (**trang 0x17000, offset 0xfe4**) |
| `same_page = (pc>>12)==(expect_va>>12)` | 1 | **0** — `pc` = `0x…18030` (trang kế) |

Tức chỉ cần **dịch layout** (ở đây `text` còn **giảm** 2,4 KiB) làm `high_entry` rơi sát ranh trang
(0xfe4: chỉ còn 28 B), hàm vắt qua trang ⇒ `pc` ở trang sau ⇒ check `same_page` sai. Trên base, chạy
lại `run-aarch64.sh` hôm nay: **39/39 PASS**, entry offset 0xa80 (headroom 0x580) — nên lỗi **không
tái hiện trên base**, đúng là hệ quả layout của nhánh.

⇒ Nhánh này **không merge-ready** không phải vì console, mà vì một **check dễ vỡ có trước**. Muốn
nghiệm thu phải quyết một trong hai (Agent 0):

1. **Sửa check cho độc lập trang** (đề xuất): thay `(pc>>12)==(expect_va>>12)` bằng
   `translate(pc & !0xfff) == ((text_start + (pc - KERNEL_HIGH_BASE)) & !0xfff)` + vẫn kiểm PC nằm ở
   nửa cao; giữ nguyên mục đích (PC chạy VA cao, dịch đúng PA), không nới bất kỳ ngưỡng nào — nhưng
   **là thay đổi kỳ vọng test**, phải được duyệt.
2. **Ép `high_entry` nằm gọn một trang** (linker script/`link_section` + align 4096) — chạm
   layout/linker ⇒ T2 + bằng chứng ảnh mới; không đẹp bằng (1).

## Việc còn thiếu để nghiệm thu task thật (sau khi quyết)

- T1/T2 trên **main** (bắt buộc — chạm đường in đa hart).
- **`soak-aarch64 1000/1000`** với checker dòng tuyệt đối, không nới (bằng chứng chính của defect).
- Quyết `DebugPutStr` (`syscall_env.rs:147`) có đi qua buffer không (đường shell U-mode hiện ghi byte
  trực tiếp — lỗ còn lại cùng lớp, xem báo cáo sub-agent).
- Dòng > 256 B bị chia khối (cùng lớp, xác suất thấp hơn) — ghi nhận, không chặn.

## Bằng chứng kèm

`t1-586b9597.log` (T1), `run-aarch64-spike.log` + `boot-1-spike.log` (đỏ), `run-aarch64-base.log` +
`boot-1-base.log` (base xanh) — tất cả trong thư mục này.
