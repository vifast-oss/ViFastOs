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

## KẾT QUẢ SAU KHI SỬA CHECK (nhánh `spike/kt424-console2` @ `2720ce0f`)

Nhánh thứ hai = `586b9597` (console) + commit `2720ce0f` **sửa check độc lập trang**:
`asm::translate_el1_read(va)` (`AT S1E1R` + `isb` + `mrs par_el1`, PAR.F ⇒ `None`, đo **phần cứng**
trang chứa PC), `highentry.rs` TAP 6 = `entry_ok && pc_ok && pc_high` (trang entry vẫn software-walk,
thêm đo thật trang PC; PC phải nửa cao). Đo được `high_entry` = **6.116 B** (> 4 KiB) nên **option 2
(align trang) không cứu được** — check cũ buộc phải sửa.

| Bằng chứng | Kết quả |
|---|---|
| **T1** `gate --dev` @`2720ce0f` | **PASS `85/69/16/0`** (680,6 s) — `QEMU aarch64` xanh, TAP 50/50 |
| **soak-aarch64 1000 × 3** @`2720ce0f` | **PASS 1000/1000, lỗi=0** (878 s), `BUILD_ID=b1b59727d5681474` sha256 `4dfa2e78…`, đủ 1000 tệp log khác rỗng, kbd 1001/1001, tcp 1001/1001 |

⇒ Defect gốc (chen byte) **hết** với checker dòng tuyệt đối **không nới** (chạy đúng 1000 boot như
lượt đỏ 999/1000 trước đó). Còn thiếu: T2 trên **main** sau khi Agent 0 duyệt (chạm đường in +
kỳ vọng test), và quyết `DebugPutStr` U-mode / dòng > 256 B.

## BẢN ĐẦY ĐỦ (nhánh `spike/kt424-console3` @ `9693e12c`) — đã đóng cả đường U-mode

Thêm commit `9693e12c`: `pl011::write_bytes(&[u8])` (IRQ-disable + `UART_FLUSH`, **không** qua buffer
dòng) và `syscall_env::put_str` gom **khối 128 B** rồi ghi một lần (vẫn đọc/hash FNV từng byte) ⇒
khung U-mode cũng nguyên tử với dòng kernel, prompt **không** bị trễ chờ `\n`.

| Bằng chứng | Kết quả |
|---|---|
| **T1** `gate --dev` @`9693e12c` | **PASS `85/69/16/0`** (757,5 s) |
| **soak-aarch64 1000 × 3** @`9693e12c` | **PASS `1000/1000 lỗi=0`** (903 s), `BUILD_ID=839af49c38a2002c` sha256 `afe6aa1c…` |

⇒ Bản đầy đủ gồm 3 phần: (a) buffer dòng/hart, (b) check TAP 6 đo phần cứng `AT S1E1R`, (c) khối
U-mode nguyên tử. Còn lại duy nhất đã biết: dòng **> 256 B** bị chia khối (cùng lớp, xác suất thấp),
không có call site kernel nào in > 256 B ở đường soak kiểm.

### T2 trên nhánh — **PASS 84/84 (failed=0)**
`gate --fast` @`9693e12c` trong worktree (target dir trong cây): **`registered=84 ran=84 failed=0`**,
895,2 s, `inputs=7f8a8da27f98a371 dirty=0`. Toàn bộ bước T2-only (ktest, wake dep-info, product G1,
hardening, soak-shallow, ca âm git-guard…) xanh — khác lượt T2 trên `spike/kt424-console` trước đó
(1 đỏ **môi trường** worktree lồng). ⇒ Chỉ còn **T2 trên main** sau khi merge (bắt buộc theo §6.1).

## Việc còn thiếu để nghiệm thu task thật (sau khi quyết)

- T1/T2 trên **main** (bắt buộc — chạm đường in đa hart).
- **`soak-aarch64 1000/1000`** với checker dòng tuyệt đối, không nới (bằng chứng chính của defect).
- Quyết `DebugPutStr` (`syscall_env.rs:147`) có đi qua buffer không (đường shell U-mode hiện ghi byte
  trực tiếp — lỗ còn lại cùng lớp, xem báo cáo sub-agent).
- Dòng > 256 B bị chia khối (cùng lớp, xác suất thấp hơn) — ghi nhận, không chặn.

## Bằng chứng kèm

`t1-586b9597.log` (T1), `run-aarch64-spike.log` + `boot-1-spike.log` (đỏ), `run-aarch64-base.log` +
`boot-1-base.log` (base xanh) — tất cả trong thư mục này.
