# Chạy nặng 2026-11-29 trên cây W8c

- **T2 hợp nhất**: `d04f3c9f` — PASS `84/84`, 813,6 s, `build-inputs=e5bcd045`.
- **Nightly/nặng chạy trên** `53ad370f`/`cb776706` (chỉ khác `d04f3c9f` bởi commit tài liệu/bằng chứng;
  `build-inputs` **giữ nguyên** `e5bcd045` — lý do tái dùng §6.3).

| Phép đo | Kết quả | Ghi chú |
|---|---|---|
| L1-full (hợp đồng K6, 400k seed) | **PASS** 1441 s | `JOURNAL/nightly/nightly-20261129-042530-53ad370f/step-1-l1.log` |
| Miri (tập chọn) | **PASS** 7519 s | `…/step-2-miri.log` |
| `mutants --all` | **PASS** 5143 s — 36/36 KILLED, 0 survived/wrong-reason | `…/step-3-mutation.log` |
| soak riscv64 (1000 × 3 luồng) | **PASS 1000/1000** 247 s | `…/nightly-20261129-082529-cb776706/step-1-soak.log` |
| soak aarch64 (1000 × 3) | **999/1000** — 1 boot đỏ do log UART chen byte | xem `JOURNAL/soak-aarch64-interleave-2026-11-29/` (**defect log**, không phải TLB) |
| soak x86_64 (600 × 3) | **PASS 600/600 lỗi=0** | `soak-x64.log` (tệp này) |
| soak x86_64 `-cpu max` (600 × 3) | **TỪ CHỐI ĐO** — probe `rc=124` sau TAP 13 | nợ **known blocker** `-cpu max` + `CR4.SMAP` (đã ghi ở `hardening-max.sh`, đề xuất `KT-418d`); **không** phải hồi quy W8c |
| product-aarch64 | **PASS** checks=10 fails=0 | `g1-product-aarch64.log` |
| product-x86_64 | **PASS** checks=11 fails=0 | `g1-product-x86_64.log` |
| pmemsave-ring | **PASS** | `g1-pmemsave-ring.log` |
| product-riscv64 (`product-all`) | **PASS** trong T2 bước 88 (34,9 s) | `JOURNAL/t2-20261128/t2-gate-fast-w8c-d04f3c9f.log` |
| hardening `-cpu max` (2 leg) | **PASS** trong T2 bước 87 | cùng log T2 |

## Phụ lục — thử tái hiện hiện tượng `--all` chỉ chạy 3 bước (09:18 UTC 29/11)

Lượt `--all` lúc 04:25 UTC chỉ chạy 3 bước (l1/miri/mutation) dù `--dry-run` hiện 10. Lượt thử 09:18
UTC (cùng lệnh, cùng HEAD `9fded9d1`) **không tái hiện**: `plan.tsv` đúng **10 dòng**
(l1, miri, mutation, 4 soak, 3 product). Đã dừng ngay sau khi đọc plan (không chạy bước nào, xoá
bằng chứng dở). ⇒ Hiện tượng **chưa tái hiện được**, không đủ dữ liệu kết luận; bằng chứng nặng
vẫn dùng các lượt tách (L1/Miri/mutants ở lượt 04:25; soak/product ở lượt riêng) — cùng fingerprint
`build-inputs=e5bcd045`. Nếu tái diễn, thêm kiểm cứng trong `nightly_run` (đếm dòng plan so với
số bước kỳ vọng) — **chưa làm** vì cần một task/T2 riêng.

## Kết luận trung thực

- Phủ **đủ** các phép đo nặng theo §6.3 cho W8c **trừ hai điểm có tên**:
  1. soak-aarch64 đạt `999/1000` (một boot đỏ vì log bị chen byte; guest đúng — cần task sửa khoá
     console aarch64, **không** nới checker, **không** retry lấy xanh).
  2. `soak-x86_64-max` **không chạy được** vì nợ `-cpu max`/SMAP đã biết (hardening-max vẫn PASS
     hợp đồng hardening theo chính sách known-blocker).
- Không có hồi quy nào do W8c: 3 lỗi bắt trong hợp nhất (sàn L0, clippy, race bộ đếm) đã vá trước T2;
  hai điểm trên đều **có trước** W8c.
