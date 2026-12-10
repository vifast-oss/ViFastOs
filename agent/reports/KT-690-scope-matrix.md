<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# KT-690 — ma trận kiểm theo phạm vi, máy đọc được

**Trạng thái**: xong phần mã + cổng; `check` đỏ **một** bước khác (ghi rõ bên dưới, không retry).
**Nhánh**: `task/kt690-scope-matrix`, base `9f1e2296`. **Chi tiết + số đo**:
[`agent/JOURNAL/kt690-scope-matrix.md`](../JOURNAL/kt690-scope-matrix.md).

- `bin/lib/scope-matrix.sh`: nguồn duy nhất của ma trận `D2-342` — chín hàng, API `--list`
  (TSV), `--scope` (mỗi dòng một lệnh), `--selftest` (mười một ca, không chạy lệnh nặng), ba mã thoát (thành công / lỗi / dùng sai) tài liệu hoá trong header.
- `docs/guides/scope-matrix.md`: giải thích ma trận, nói rõ **script là nguồn**, mọi sửa phải
  vào script; bảng in từ `--list` trong khối `text scope=scope-matrix`.
- Cổng: bước thứ chín mươi bảy (`step_scope_matrix`, làn `E`) chạy `--selftest` + `--list`;
  `CHECK_STEPS_EXPECTED` từ năm mươi tư lên năm mươi lăm; không thêm miễn trừ `E_ORPHAN`;
  `check-selftest-wiring.py` PASS.
- Đếm thêm ba bước chín lăm, chín sáu, chín bảy vào tổng FAIL của `check`: trước đó hai bước đầu bị bỏ sót nên đỏ mà cổng vẫn
  xanh — đây là **siết** đếm, không nới ngưỡng.
- `check` chạy **một** lượt: bước thứ chín mươi bảy xanh; đỏ đúng bước chín mươi sáu với
  `E_EVIDENCE_LINE: G5: agent/STATE.md:38 ngoài phạm vi` (STATE đã bị nén còn ít dòng hơn sau
  lượt T2 trước). Log: `target-task/KT-690/check.log`. Không chạy lại (D2-07).
- Ràng buộc: không chạm `spec/`, `docs/v1`, `docs/v2`, `kernel/`, `test/boot/`,
  `agent/QUEUE|DECISIONS|STATE`; không QEMU.
