<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# K6R-05 — quét harness đủ bộ trên ảnh sản phẩm riscv64

**Trạng thái**: **BLOCKED** — phép quét mới hoàn tất nhưng **phát hiện đỏ thật**; chưa hợp nhất runner.
**Chi tiết + số marker**: [`agent/JOURNAL/k6r05-harness.md`](../JOURNAL/k6r05-harness.md);
log quét: [`agent/JOURNAL/k6r05-product-riscv64.log`](../JOURNAL/k6r05-product-riscv64.log).

- Đã sửa runner (nhánh `task/k6r05-harness-riscv`) dùng **một nguồn** `lib/harness-scan.sh` với
  đủ bộ tiền tố D2-08 (không chép danh sách), thêm ca âm chứng minh phép quét có răng.
- Chạy thật trên ảnh sản phẩm riscv64: phép quét **ĐỎ** — ảnh chứa cả tiền tố harness từ ELF
  U-mode nhúng (`TAP version`, `ok …`) lẫn dòng chẩn đoán kernel (`# smp:`, `# pci:`, `# mmu:`…).
  Đây là **phát hiện thật về ảnh**, không phải lỗi runner; aarch64 sạch.
- Vì runner sẽ làm `product-riscv64` đỏ trong T2, nhánh **không được hợp nhất**; bằng chứng
  (log + journal + report) đã đưa vào `main`.
- **Quyết định cần Agent 0**: tách ELF kiểm thử/chẩn đoán khỏi ảnh sản phẩm, hoặc định nghĩa lại
  lớp quét có văn bản (không nới ngưỡng). Mở `KT-697` cho việc này; `G6` giữ trạng thái **KHÔNG**.
- Không sửa ảnh/kernel/ngưỡng; không tuyên bố G6 đạt.
