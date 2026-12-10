<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# K6R-03 — tái neo bằng chứng K6 vào cây hiện tại

**Trạng thái**: DONE (Lead/Agent 0, `D2-344`, chờ T2 đợt này). **Commit**: `58b84a24`, merge `e9374f1e`.
**Bảng bằng chứng + số đo**: [`agent/JOURNAL/K6-EVIDENCE-CURRENT.md`](../JOURNAL/K6-EVIDENCE-CURRENT.md)
(chuyển khỏi `agent/reports/` để tuân luật "số phải có nguồn" — bảng có số đếm/`total=…`).
**Chi tiết phiên**: [`agent/JOURNAL/k6r03-evidence.md`](../JOURNAL/k6r03-evidence.md).

- Bảng tái neo đủ **mã bắt buộc** (sáu tiêu chí cổng, `C1..C8`, `S1`, `N1..N7`); mỗi dòng có trạng
  thái thật trên HEAD + `path:dòng` trỏ tệp có thật.
- Kết luận: **K6 KHÔNG ĐẠT trên HEAD** — chứng chỉ cũ gắn ảnh/cây lịch sử; lượt đo gắn HEAD
  (parity K6R-02) không đạt. Không có tuyên bố ngược lại ở bất kỳ đâu.
- Banner cảnh báo đã thêm đầu `K6-CLOSURE.md`/`K6-DOD.md` (không sửa nội dung lịch sử).
- `tools/check-k6-evidence.py`: `--selftest` xanh toàn bộ; `--root .` đọc bảng mới, không lỗi. Đã nối
  thành bước cổng `check` (tăng `CHECK_STEPS_EXPECTED` đúng một).
- Nợ còn mở: `K6R-04` (persist bảy pha / `C8`), `K6R-05` (quét harness đủ marker trên riscv64 / `G6`).
