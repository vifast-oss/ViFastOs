# KT-690 — ma trận kiểm theo phạm vi (JOURNAL)

**Ngày**: 2026-12-11 (JST) · **Nhánh**: `task/kt690-scope-matrix` · **Base**: `9f1e2296`
**Task**: KT-690 (`D2-342` máy-đọc) · **Host-only, 0 QEMU**.

## 1. Kết quả

- `bin/lib/scope-matrix.sh`: **9 hàng**, đúng thứ tự `D2-342`:
  `docs`, `host-tooling`, `runner-message`, `runner-expect`, `kbin`, `core`,
  `plat-mmu-pci-sched`, `boot-linker-toolchain`, `spec`.
- `--selftest`: **PASS 11/11** (`SELFTEST_CASES_EXPECTED=11`), wall ~0,2 s, không chạy cargo/QEMU/test.
- `python3.12 tools/check-selftest-wiring.py --root .`: **PASS** (57 script tự kiểm: 55 có cổng,
  2 ngoại lệ, 0 mồ côi; 8 cảnh báo — 3 cảnh báo `W_FAKE_SELFTEST` là dương-tính-giả do chính
  script/bảng chứa chuỗi `--selftest`; không đỏ).
- `python3.12 tools/verify-numbers.py --root .`: **PASS** (5/5 luật, 87 tài liệu).
- `./bin/vifast check`: chạy **một** lượt, **RC=1**, wall **469 s** (7 m 49 s), log
  `target-task/KT-690/check.log`. **Bước 97 PASS 200 ms**. Đỏ đúng **bước 96** (không phải bước
  của task này); không retry (D2-07).
- Đăng ký bước: `lane_count` = **55**, `CHECK_STEPS_EXPECTED` = 55.

## 2. Tệp thay đổi

| Tệp | Nội dung |
|---|---|
| `bin/lib/scope-matrix.sh` (mới) | bảng + `--list` TSV + `--scope` + `--selftest`; `set -u`; exit `0/1/2` trong header |
| `docs/guides/scope-matrix.md` (mới) | giải thích, script là nguồn, bảng in từ `--list` (khối `text scope=scope-matrix`) |
| `bin/lib/steps_check.sh` | thêm `step_scope_matrix` (gọi `bash ... --selftest` rồi `--list >/dev/null`) |
| `bin/lib/check.sh` | `lane_step E 97`; cộng thêm `lane_failed 95/96/97` vào tổng FAIL |
| `bin/lib/consts.sh` | `CHECK_STEPS_EXPECTED` 54 → 55 + chú thích id 95/96/97 |
| `agent/reports/KT-690-scope-matrix.md` (mới) | báo cáo ngắn, số để JOURNAL |
| `agent/JOURNAL/kt690-scope-matrix.md` (mới) | tệp này |

## 3. Lệnh T0 đã chạy

```bash
bash -n bin/lib/scope-matrix.sh
bash bin/lib/scope-matrix.sh --selftest
bash bin/lib/scope-matrix.sh --list
bash bin/lib/scope-matrix.sh --scope core
bash bin/lib/scope-matrix.sh --scope khong-co   # rc=2
python3.12 tools/check-selftest-wiring.py --root .
python3.12 tools/check-no-v2-prefix.py --root . --strict-paths
python3.12 tools/verify-numbers.py --root .
bash bin/vifast rules --root .
./bin/vifast check                              # 1 lượt, RC=1 do bước 96
```

## 4. Bước 96 đỏ (không phải bước của KT-690)

Log `target-task/KT-690/check.log` (dòng 3354, 3356):

```text
E_EVIDENCE_LINE: G5: `agent/STATE.md` có 35 dòng, trích `agent/STATE.md:38` ngoài phạm vi (dòng 66)
# k6-evidence: rows=22 codes=22 dat=9 mot_phan=9 khong=3 na=1 errors=1
--- bằng chứng K6 hiện tại (K6R-03, fail-closed): FAIL
```

Nguyên nhân: `agent/JOURNAL/K6-EVIDENCE-CURRENT.md:66` (hàng `G5`) còn trích
`agent/STATE.md:38`, nhưng STATE đã được nén còn **35 dòng** sau lượt T2 trước (mốc cập nhật
`01:35 JST` ghi trong chính STATE). Đây là **drift tài liệu của KT-693/lead**, không do tệp của
KT-690 và không do bước 97. Không sửa bằng chứng của task khác trong lượt này; báo Lead xử lý
(cập nhật dòng trích hoặc nới đúng cách — không nới checker).

Lưu ý: trước KT-690, dòng tổng FAIL của `check` **bỏ sót** id 95/96, nên bước 96 đỏ mà `check`
vẫn có thể in PASS. KT-690 cộng đủ `95/96/97` (siết đếm, không đổi phép kiểm); vì vậy lượt chạy
này **phơi** đúng lỗi đang có thay vì che nó.

## 5. Thiết kế bảng

- Cột 2 gộp **T0 trong lúc sửa** + **cổng chốt** của `D2-342`; điều kiện "T1 nếu…", "T2 khi hợp
  nhất" nằm ở cột ghi chú. Có lệnh trong danh sách **không** miễn `T2` khi `AGENTS.md` §6.1 buộc.
- Hàng `spec`: `D2-342` ghi "—"; ma trận giữ `./bin/vifast check` làm lưới canh tối thiểu, ghi
  chú nói rõ **cấm** sửa `spec/` ngoài cửa sổ Agent 0 duyệt (§4.1) — không phải giấy phép sửa.
- Placeholder `<...>` (runner, biến thể kbin, crate plat/arch) là chỗ điền theo ngữ cảnh;
  `--selftest` chỉ kiểm **token đầu** (binary) phân giải được, đúng yêu cầu task.
- `--list` in **một** dòng tiêu đề + đúng 9 hàng TSV; `--scope` chỉ in cột lệnh.
- Exit: `0` xanh, `1` selftest FAIL/lỗi nội bộ, `2` dùng sai (`--scope` lạ nêu tên).

## 6. Nợ / chuyển tiếp

- **P1 (không thuộc KT-690)**: bước 96 đỏ vì `K6-EVIDENCE-CURRENT.md:66` trích
  `agent/STATE.md:38` đã ngoài phạm vi (STATE còn 35 dòng). Cần lead/KT-693 cập nhật dòng trích;
  sau đó chạy `check`/T2 để xác nhận. Không nới `check-k6-evidence.py`.
- **Cảnh báo `W_FAKE_SELFTEST`** (3 dòng) do `bin/lib/scope-matrix.sh` chứa chuỗi `--selftest`
  trong usage/bảng và bị checker coi là tệp cổng; là dương-tính-giả, checker vẫn PASS. Không
  thêm miễn trừ.
- Không có thay đổi `spec/`, `docs/v1`, `docs/v2`, `kernel/`, `test/boot/`,
  `agent/QUEUE|DECISIONS|STATE`; không QEMU; không nới ngưỡng.
