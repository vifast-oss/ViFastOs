<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# K6R-03 — tái neo bằng chứng K6 vào cây hiện tại

**Ngày**: 2026-12-10 · **HEAD**: `671d47fe` · **Nhánh**: `task/k6r03-evidence` · **Trạng thái**: xong
phần tái neo + máy kiểm; **K6 vẫn KHÔNG ĐẠT trên HEAD** (không có tuyên bố ngược lại).

## Đã tạo / sửa

| Tệp | Việc |
|---|---|
| `agent/reports/K6-EVIDENCE-CURRENT.md` | Bảng mới **22 dòng**: 6 tiêu chí cổng `G1..G6`, `C1..C8`, `S1`, `N1..N7`; mỗi dòng có trạng thái + `path:dòng` có thật trên cây |
| `agent/reports/K6-CLOSURE.md` | Thêm **banner cảnh báo** ngay dưới tiêu đề (không sửa nội dung lịch sử) |
| `agent/reports/K6-DOD.md` | Thêm **banner cảnh báo** ngay dưới tiêu đề (không sửa nội dung lịch sử) |
| `tools/check-k6-evidence.py` | Máy kiểm stdlib: đủ mã, trạng thái hợp lệ, bằng chứng trỏ tệp/dòng có thật; `--selftest` **12 ca** |
| `tools/check-selftest-wiring.py` | Thêm **một mục miễn trừ tạm** cho checker mới (chưa nối cổng vì KT-685 giữ `steps_check.sh`); xoá ngay khi Lead nối bước 96 |
| `agent/JOURNAL/k6r03-evidence.md` | Chi tiết: phương pháp, bảng trạng thái, ca tự kiểm, số đo, nợ |

## Kết quả chạy

- `python3.12 tools/check-k6-evidence.py --selftest` → `SELFTEST OK cases=12/12`.
- `python3.12 tools/check-k6-evidence.py --root .` → `rows=22 codes=22 dat=9 mot_phan=9 khong=3 na=1 errors=0`.
- Không chạy QEMU/build; không sửa `spec/`, `kernel/`, `test/boot/`, `agent/QUEUE.md`,
  `agent/DECISIONS.md`, `agent/STATE.md`, `bin/lib/steps_check.sh`.

## Số neo

- Chứng chỉ cũ gắn ảnh `a0287e4b` / cây `f4d1dd5f`; khoảng cách tới HEAD là **1623** commit.
- Parity đo trên HEAD: **4/28** (`total=28 ok=4`, `KET_LUAN=not_ok`), log ở
  `agent/JOURNAL/k6r02/parity-run-20261210.log`.
- T2 **89/89** `@5eb4a84d` dùng được cho mã HEAD vì `git diff` chỉ đổi **13 tệp `agent/`**; đây
  không phải lượt đo HEAD.

## Các mã chưa ĐẠT

`G2` (KHÔNG, parity 4/28) · `C8` (KHÔNG, mất runner 7 pha) · `N3` (KHÔNG, bỏ checker giao đúng
một lần) · `G3`, `G4`, `G6`, `C4`, `C5`, `C6`, `N1`, `N2`, `N7` (MỘT PHẦN).

Nợ: **K6R-04** (persist 7 pha), **K6R-05** (quét đủ 23 marker trên riscv64), **K6R-02/KT-688**
(parity 28/28).

## Wiring cho Lead (3 dòng — KHÔNG sửa `bin/lib/steps_check.sh`, KT-685 đang giữ)

```bash
step_k6_evidence() { step_py "$V2_ROOT/tools/check-k6-evidence.py" --selftest &&
    step_py "$V2_ROOT/tools/check-k6-evidence.py" --root "$REPO_ROOT"; }
lane_step E 96 "bằng chứng K6 hiện tại (K6R-03, fail-closed)" step_k6_evidence
```

Khi nối: thêm hàm vào `bin/lib/steps_check.sh` và dòng `lane_step` vào `bin/lib/check.sh`, rồi tăng
`CHECK_STEPS_EXPECTED` 53 → 54 (id 95 đã dùng cho K6R-01).
