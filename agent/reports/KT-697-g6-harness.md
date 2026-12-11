<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# KT-697 — G6: ảnh sản phẩm sạch harness theo định nghĩa **hai lớp**

**Trạng thái**: **DONE** trên nhánh `task/kt697-g6-harness` (stage `git add -A`, chưa commit).
Số đo, log và bảng quét chéo: [`agent/JOURNAL/kt697-g6.md`](../JOURNAL/kt697-g6.md); log runner:
[`agent/JOURNAL/kt697-product.log`](../JOURNAL/kt697-product.log).

## Định nghĩa đã thi hành (`D2-348`)

- **Lớp CẤM** (harness ktest) phải **vắng** trong `strings -a` của ảnh: `# harness`, `not ok`,
  `# TAP `, `# ktest`, và kế hoạch TAP của suite — mỗi nhóm một **mã lỗi có tên**.
- **Lớp BẮT BUỘC**: log boot có **đúng một** báo cáo boot sản phẩm (dòng `TAP version …`, dòng
  `ok … - k3 boot`, dòng `# k3 image=product`); thiếu ⇒ `*_MISSING`, thừa ⇒ `*_DUPLICATE`.
- Trace vận hành `# <subsystem>:` **không** bị cấm (`D2-09`); bộ tiền tố D2-08 **không** sửa.
  Định nghĩa này **chặt hơn** phép đếm marker hẹp cũ (thêm marker + kế hoạch suite + báo cáo boot
  đúng một), **không** nới ngưỡng.

## Kết quả

- Máy kiểm mới [`tools/check-product-image.py`](../../tools/check-product-image.py) (stdlib,
  fail-closed: ảnh/log không đọc được, ảnh rỗng, thiếu `strings` ⇒ ĐỎ có tên) + `--selftest` chốt
  `SELFTEST_CASES_EXPECTED`.
- Runner `product-riscv64` gọi máy kiểm trên **ảnh thật + log boot thật** sau mỗi boot (thay phép
  đếm 4-marker): **PASS**, không đỏ; dòng G6 xác nhận lớp CẤM vắng và báo cáo boot đúng một.
- **Ca âm** (không QEMU/không build): ảnh giả có `# harness` ⇒ ĐỎ `E_FORBIDDEN_HARNESS`; ảnh giả có kế hoạch suite
  ⇒ ĐỎ `E_FORBIDDEN_SUITE_PLAN`; cùng ca âm chạy trên **ảnh/log thật** cũng ĐỎ đúng mã.
- `test/rules/validator-fixtures.sh` gọi `--selftest` của máy kiểm ⇒ không còn script tự kiểm mồ
  côi (`check-selftest-wiring.py`).

## Nợ

- Bảng K6 (`G6`) cần task có quyền cập nhật — task này **không** tuyên bố K6 đạt.
- Hai runner `product-aarch64`/`product-x86_64` vẫn dùng phép đếm tiền tố cũ; áp cùng lớp cho hai
  arch đó là task riêng (không tự mở rộng phạm vi).
- Chưa chạy T2/cổng đầy đủ trong task này; Lead chạy trên cây hợp nhất.

## Đính chính sau audit độc lập (2026-12-11)

Audit chỉ-đọc phát hiện **P1** trong bản đầu: lớp CẤM thiếu needle trần `ktest` và `TAP_TESTS`, thiếu plan của suite, so khớp phân biệt hoa/thường; thêm **P2** `--strings-cmd` rỗng vẫn PASS. Đã vá
trong `D2-351`: bổ sung đủ needle/plan (đủ mọi plan trong `ktest*.rs`), so khớp không phân biệt
hoa/thường, thêm `E_STRINGS_EMPTY`; selftest thêm ca cho `ktest` trần, `TAP_TESTS`, plan bốn mục,
`NOT OK` và strings rỗng (số ca ghi ở journal). Ảnh sản phẩm thật được chạy lại sau vá; kết quả ghi ở journal.
