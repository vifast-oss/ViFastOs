<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# K6R-03 — nhật ký chi tiết: tái neo bằng chứng K6 vào cây hiện tại

**Ngày**: 2026-12-10 (JST) · **Agent**: K6R-03 (sub-agent) · **Worktree**: `/private/tmp/vifast-wt/2`
· **Nhánh**: `task/k6r03-evidence` · **Base/HEAD**: `671d47fe` · **Chế độ**: chỉ đọc + Python
stdlib; **0** QEMU, **0** cargo build, **0** commit.

**Ràng buộc đã giữ**: không sửa `spec/`, `kernel/`, `test/boot/`, `agent/QUEUE.md`,
`agent/DECISIONS.md`, `agent/STATE.md`, `bin/lib/steps_check.sh`.

---

## 1. Vì sao task này tồn tại

`agent/reports/K6-CLOSURE.md` tuyên bố K6 ĐẠT ngày 2026-11-18, gắn ảnh `a0287e4b…` build từ cây
`f4d1dd5f`. Từ đó tới HEAD `671d47fe` là **1623 commit** (`git rev-list --count f4d1dd5f..HEAD`),
gồm Đại tu kiến trúc, GĐ 4.5 (bố cục `v2/` → gốc), GĐ 5 (lõi thật), GĐ 6 (aarch64/x86_64). Theo
`AGENTS.md` §6.3, bằng chứng cũ **không** được tái dùng cho cây mới nếu đầu vào build đổi. Trước
task này, chưa có bảng nào trả lời: *trên HEAD, từng tiêu chí K6 còn bằng chứng gì, mức nào?*

Task K6R-02 (commit `671d47fe`) đã đo parity trên HEAD: **4/28**, `KET_LUAN=not_ok`, exit 3. Vì
vậy mọi câu "K6 đạt" trên HEAD là **không có cơ sở**; task này chỉ tái neo **bằng chứng**, không
đo lại (trừ việc dùng log K6R-02 đã commit).

## 2. Phương pháp

1. Đọc `K6-CLOSURE.md`, `K6-DOD.md`, `K6-EVIDENCE-INDEX.md`, `QUYET-DINH-A0-K6-2026-11-17.md`,
   `agent/STATE.md`, `agent/QUEUE.md` (các dòng K7), `agent/archive/DECISIONS-pre-D2-200.md`
   (D2-10/118/120/129..132/137/140/143/156), `agent/JOURNAL/kt156-k7-do-lai.md`.
2. Kiểm từng runner/mã kiểm **còn trên cây**: `test/parity/run.sh`, `test/boot/{product-smp,
   product-riscv64,product-general,persist-umode,t26,selftest,ktest,shell-edge,product-fault}.sh`,
   `sim/vifast-sim/tests/{kt151_wake,kt152_n1}.rs`, `lib/vifast-fs/src/tests/part{1,2,3}.rs`,
   `tools/check-wake-paths.py`, `bin/lib/{check,gate,steps_gate}.sh`.
3. Xác định **neo T2**: `agent/STATE.md:26` ghi T2 PASS 89/89 `@5eb4a84d`;
   `git diff --stat 5eb4a84d..HEAD` chỉ có **13 tệp `agent/`** (không tệp mã nào) ⇒ kết quả T2 áp
   cho cùng đầu vào build của HEAD. Đã dùng neo này cho các dòng `ĐẠT`/`MỘT PHẦN`, **không** gọi
   là "đo lại HEAD".
4. Viết bảng 22 dòng, mỗi dòng dẫn `path:dòng` tồn tại trên cây; sau đó viết máy kiểm và chạy.

## 3. Kết quả bảng (22 dòng)

| Nhóm | ĐẠT | MỘT PHẦN | KHÔNG | N/A |
|---|---:|---:|---:|---:|
| `G1..G6` (6 tiêu chí cổng OD-K6-2) | 2 | 3 | 1 | 0 |
| `C1..C8` | 4 | 3 | 1 | 0 |
| `S1` | 1 | 0 | 0 | 0 |
| `N1..N7` | 2 | 3 | 1 | 1 |
| **Tổng** | **9** | **9** | **3** | **1** |

Chi tiết trạng thái + trích dẫn nằm ở `agent/reports/K6-EVIDENCE-CURRENT.md` §2–§5. Tóm tắt lý do
các dòng **không ĐẠT**:

- `G2` **KHÔNG**: log HEAD `total=28 ok=4`, `not_ok=24`, exit 3 (`agent/JOURNAL/k6r02/`). Ảnh dùng
  là `ktest-proc` (`# run.sh: … image=ktest-proc … negative=none`), chỉ có 6 lệnh demo.
- `C8` **KHÔNG**: `persist-umode.sh` còn **2 boot / 9 TAP**; `suite-persist`/`suite-vblk` đã xoá
  cùng driver kernel (`kernel/vifast-kbin-riscv64/Cargo.toml:35`), D2-277 thay `persist.sh` cũ.
  Tiêu chí "7 pha" không còn runner ⇒ nợ **K6R-04**.
- `N3` **KHÔNG**: `ktest_pager.rs:107` ghi 8 TAP pager (gồm checker "giao đúng một lần") đã xoá
  cùng `vifast-vfs`; `ktest-pager` còn 1 TAP FPU (`expected.txt:88`). K7 từng đóng N3 trên cây
  trước cutover FS U-mode — bằng chứng đó không còn áp cho HEAD.
- `G3` **MỘT PHẦN**: runner có `--negative wrong-expect|no-send`, nhưng lượt HEAD chạy
  `negative=none`; ca âm parity chưa chạy lại.
- `G4` **MỘT PHẦN**: T2@5eb4a84d chạy `ktest 1 1` = 9 ảnh × 1 boot (`STATE.md:28`), không còn ma
  trận 3 hart; soak 1000 chỉ có log ở cây `295bdc8b` (25 commit trước HEAD), không neo HEAD.
- `G6` **MỘT PHẦN**: `product-riscv64.sh:745` quét 4 marker, trong khi nguồn đầy đủ
  `harness-scan.sh:59` có 23 ⇒ nợ **K6R-05**.
- `C4` **MỘT PHẦN**: chỉ host test; `shell-edge.sh` trong T2 chỉ chạy `--selftest`, không đo QEMU
  `truncate`.
- `C5` **MỘT PHẦN**: chỉ host test; phép đo QEMU L2 (`index=143`) của K6 không còn ảnh.
- `C6` **MỘT PHẦN**: `product-fault` đo demand-fault **một** khách; 8 TAP pager (hai client cùng
  Frame PA) đã bỏ khỏi `ktest-pager`.
- `N1`, `N7` **MỘT PHẦN**: K7 đã đóng ở mức mô hình/checker (D2-143/D2-140) nhưng đo trên cây
  2026-11-19, trước Đại tu; chưa có lượt đo lại sau Đại tu. Phần cứng x86 của N1 thuộc K5′.
- `N2` **MỘT PHẦN**: harness `t26.sh --boots N` (mặc định 50) còn, nhưng phép đo 50 boot
  `green=50 red=0` là bản ghi K7, không nằm trong cổng và chưa chạy lại sau cutover FS U-mode.

**Không có dòng nào ghi "ĐẠT trên HEAD" dựa trên số của K6/K7 cũ.** Các dòng `ĐẠT` dựa trên runner
còn trên HEAD + kết quả T2 `@5eb4a84d` (mã HEAD≡) hoặc log HEAD.

## 4. Máy kiểm `tools/check-k6-evidence.py`

- **Stdlib**, Python 3.12; không mạng, không QEMU/cargo.
- Kiểm 3 lớp: (i) đủ **22 mã** (`G1..G6`, `C1..C8`, `S1`, `N1..N7`), trùng ⇒ `E_DUPLICATE_CODE`;
  (ii) trạng thái đúng một trong `ĐẠT / MỘT PHẦN / KHÔNG / N/A` ⇒ sai/rỗng `E_BAD_STATUS`;
  (iii) cột bằng chứng có ≥1 token `path[:dòng]`; tệp không tồn tại ⇒ `E_EVIDENCE_PATH`; dòng
  ngoài phạm vi ⇒ `E_EVIDENCE_LINE`; không có token đường dẫn ⇒ `E_EVIDENCE_MISSING`.
- Hằng số `SELFTEST_CASES_EXPECTED = 12`; `--selftest` dựng cây tạm, không đọc repo thật.
- Kết quả chạy thật:
  - `python3.12 tools/check-k6-evidence.py --selftest` → `SELFTEST OK cases=12/12`.
  - `python3.12 tools/check-k6-evidence.py --root .` →
    `# k6-evidence: rows=22 codes=22 dat=9 mot_phan=9 khong=3 na=1 errors=0`.
- 12 ca tự kiểm: dương đủ 22 mã; thiếu `C7`; trạng thái lạ; không bằng chứng; path không tồn tại;
  dòng ngoài phạm vi; mã trùng; ô trạng thái/bằng chứng rỗng; một bằng chứng sai trong nhiều bằng
  chứng; dòng trống xen giữa; khoảng dòng hợp lệ; chỉ path không số dòng.
- **Giới hạn**: checker chỉ xác nhận cấu trúc + tệp/dòng tồn tại; **không** xác thực nội dung dòng
  hay chạy lại phép đo. Nó không cấp lại chứng nhận K6.

## 5. Đối chiếu với recon `/tmp/k6-gap.md` (các điểm lệch)

1. Recon ghi N1 "chưa có kịch bản sim đơn điệu sau migrate", N7 "chưa có test một cơ chế wake
   chung" — **không còn đúng trên cây**: `sim/vifast-sim/tests/kt152_n1.rs` và `kt151_wake.rs` tồn
   tại; K7 đã đóng theo D2-143/D2-140 (dù journal K7 đã bị nén/khỏi cây). Bảng mới ghi `MỘT PHẦN`
   (không `ĐẠT`) vì phép đo K7 cũ hơn Đại tu và N1/N7 còn phần cứng x86/nợ ngữ nghĩa wake.
2. Recon ghi "persist 7 pha mất runner" — **đúng**; bảng mới ghi `C8 = KHÔNG`, nợ K6R-04.
3. Recon ghi parity 28/28 chỉ trong commit message — **đúng**; K6R-02 đã thay bằng log 4/28.
4. Recon ghi "quét harness riscv64 4/23" — **đúng**; bảng mới `G6 = MỘT PHẦN`, nợ K6R-05.
5. Recon chưa thấy `N3` mất checker sau KT-422c (8 TAP pager bị xoá) — bảng mới ghi `N3 = KHÔNG`.
6. Recon ghi "C1..C5 chỉ host / rải rác" — bảng mới tách: C1–C3 `ĐẠT` (host + QEMU thật trong T2),
   C4/C5 `MỘT PHẦN` (chỉ host), C6 `MỘT PHẦN`.
7. `check-selftest-wiring.py` (bước 18/19 của `check`) báo `E_ORPHAN` cho checker mới vì chưa nối
   cổng; đã thêm **một mục miễn trừ tạm** đúng khuôn KT-263/KT-265, kèm lý do và mốc xoá. Chạy
   `python3.12 tools/check-selftest-wiring.py --root .` → `PASS (... 3 ngoại lệ, 0 mồ côi)`;
   `--selftest` → 9/9.

## 6. Tệp đã tạo/sửa + trạng thái git

| Tệp | Loại |
|---|---|
| `agent/reports/K6-EVIDENCE-CURRENT.md` | mới — bảng 22 dòng + kết luận + nợ |
| `agent/reports/K6-CLOSURE.md` | sửa **1 dòng banner** dưới tiêu đề; nội dung lịch sử giữ nguyên |
| `agent/reports/K6-DOD.md` | sửa **1 dòng banner** dưới tiêu đề; nội dung lịch sử giữ nguyên |
| `tools/check-k6-evidence.py` | mới — checker + 12 ca selftest |
| `tools/check-selftest-wiring.py` | thêm 1 mục `NGOAI_LE` **tạm thời** cho checker mới (chưa nối cổng vì KT-685 giữ `steps_check.sh`); xoá khi Lead nối bước 96 |
| `agent/reports/K6R-03-k6-evidence.md` | mới — báo cáo ngắn |
| `agent/JOURNAL/k6r03-evidence.md` | mới — nhật ký này |

**Không commit.** Theo yêu cầu: `git add -A` để Lead duyệt diff; hook `vifast-guard` chỉ cho
`VIFAST_ROLE=lead` commit/push.

## 7. Wiring cho Lead (không sửa `bin/lib/steps_check.sh` — KT-685 đang giữ)

```bash
step_k6_evidence() { step_py "$V2_ROOT/tools/check-k6-evidence.py" --selftest &&
    step_py "$V2_ROOT/tools/check-k6-evidence.py" --root "$REPO_ROOT"; }
lane_step E 96 "bằng chứng K6 hiện tại (K6R-03, fail-closed)" step_k6_evidence
```

Khi nối: thêm 2 dòng đầu vào `bin/lib/steps_check.sh`, dòng `lane_step` vào `bin/lib/check.sh`,
tăng `CHECK_STEPS_EXPECTED` 53 → 54. Id 95 đã dùng cho K6R-01.
