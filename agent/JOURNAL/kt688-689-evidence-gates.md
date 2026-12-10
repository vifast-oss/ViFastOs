# KT-688 + KT-689 — máy kiểm bằng chứng (baseline parity + danh tính build)

- Worktree: `/private/tmp/vifast-wt/1`, nhánh `task/kt688-689-evidence-gates`, base/HEAD **`ea406c64`**.
- Host-only, **0 QEMU**. Không chạm `spec/`, `docs/v1/`, `docs/v2/`, `kernel/`, `lib/`, `user/`,
  `test/boot/`, `agent/{QUEUE,DECISIONS,STATE}.md`. Không nới ngưỡng nào.
- Stage đủ (`git add -A`), **không commit** — HEAD vẫn `ea406c64`.
- Nhãn số: `[ĐO]` = đo trong task này; `[CODE]` = đọc từ mã/hằng số.

---

## KT-688 — baseline parity có máy kiểm

### 1. Baseline `agent/JOURNAL/k6r02/baseline.toml` [CODE]

| trường | giá trị |
|---|---|
| `status` | `known-gap` |
| `total` | 28 |
| `ok` | 4 |
| `not_ok` | 24 |
| `deferred` | 0 |
| `run_log` | `agent/JOURNAL/k6r02/parity-run-20261210.log` (đã commit) |
| `date` | `2026-12-10` |

`note`: 4/28 là **khoảng trống năng lực** của ảnh demo — mode transcript của `proc_demo` chỉ chạy
7 lệnh khởi động (`help/echo/ps/wait/kill/exit` + chuỗi `up`), nên 24 lệnh còn lại của
`spec/v1-parity.toml` **không có đường thực thi** trong ảnh (`cd/pwd/time/ls/cat/mkdir/rm/mv/ln/
stat/sync/truncate/fsck/free/df/uptime/uname/run/runfs/exec/jobs/loop/history/!!`). Không phải lỗi
runner, không phải lỗi spec, **không liên quan `KT-697`**. Tuyên bố "28/28" trước đây không có log.

### 2. Máy kiểm `tools/check-parity-baseline.py` [CODE]

- Thuần stdlib (`argparse`, `re`, `subprocess`, `tempfile`, `tomllib`), chặn sớm nếu Python < 3.11.
- Đọc baseline bằng `tomllib`; bắt buộc đủ 8 trường; kiểu int/str; `date` dạng `YYYY-MM-DD`;
  `note` không rỗng; `run_log` tương đối, không `..`, phải có thật; `run_log` **và** baseline phải
  tracked (`git ls-files --error-unmatch`).
- Parse log: các dòng `# parity: …=…` (chỉ lấy `total`, `ok`, `not_ok`, `deferred`, `KET_LUAN`;
  hai giá trị khác nhau cho cùng khoá ⇒ `E_LOG_CONFLICT`) **và** đếm thân TAP (`ok N - …` /
  `not ok N - …`) để chặn việc sửa mỗi dòng tổng kết.
- Mã đỏ (fail-closed, có tên): `E_BASELINE_MISSING`, `E_BASELINE_PARSE`, `E_BASELINE_KEY`,
  `E_BASELINE_TYPE`, `E_BASELINE_NOTE`, `E_BASELINE_UNTRACKED`, `E_DATE_FORMAT`,
  `E_STATUS_UNKNOWN`, `E_STATUS_CONFLICT`, `E_SUM`, `E_LOG_PATH`, `E_LOG_MISSING`,
  `E_LOG_UNTRACKED`, `E_LOG_PARSE`, `E_LOG_CONFLICT`, `E_MISMATCH_{TOTAL,OK,NOT_OK,DEFERRED}`,
  `E_TAP_COUNT`, `E_TAP_SEQ`, `E_KET_LUAN_CONFLICT`, `E_GIT_MISSING`. Cảnh báo (không đỏ):
  `W_BASELINE_KEY_UNKNOWN`, `W_KET_LUAN_ABSENT`.
- Quy tắc then chốt: `# parity: … KET_LUAN=not_ok` (log thật có) mà `status != known-gap` ⇒
  `E_KET_LUAN_CONFLICT`; `not_ok > 0` mà khai `green` ⇒ `E_STATUS_CONFLICT`.
- `--selftest`: **17 ca** [ĐO] (1 dương + 16 âm), `SELFTEST_CASES_EXPECTED=17` chốt fail-closed;
  mỗi ca dựng cây tạm + `git init`/`git add` thật (không reads cây repo).
- `--root`: chạy trên cây thật (mặc định `.`). Exit 0/1 (2 = dùng sai).

### 3. Chạy thật [ĐO]

```
$ python3.12 tools/check-parity-baseline.py --selftest
# parity-baseline-selftest: cases=17 PASS (1 dương + 16 âm, 0 QEMU)

$ python3.12 tools/check-parity-baseline.py --root .
# parity-baseline: status=known-gap total=28 ok=4 not_ok=24 deferred=0 run_log=agent/JOURNAL/k6r02/parity-run-20261210.log (tracked)
# parity-baseline: PASS (baseline khớp log đã commit)
```

### 4. Nối cổng — bước **98** (làn E, chỉ đọc) [CODE]

`bin/lib/steps_check.sh`:

```bash
step_parity_baseline() {
    step_py "$V2_ROOT/tools/check-parity-baseline.py" --selftest &&
        step_py "$V2_ROOT/tools/check-parity-baseline.py" --root "$REPO_ROOT"
}
```

`bin/lib/check.sh`: `lane_step E 98 "baseline parity có máy kiểm (KT-688)" step_parity_baseline`;
`CHECK_STEPS_EXPECTED` 55 → **57**; id **98** thêm vào dòng cộng `lane_failed` (ngoài dải 1..40
nên `lane_fails 40` không đếm tới — thiếu thì bước đỏ mà `check` vẫn in PASS).

---

## KT-689 — máy kiểm danh tính build (nợ P20)

### 1. Vì sao

`AGENTS.md` §6.3 (P20): `sha256` ảnh **phụ thuộc thư mục build** ⇒ không dùng làm danh tính xuyên
thư mục; danh tính bền là dòng `# build: algo=… inputs=… dirty=…`. Trước task này **không** có
máy kiểm nào bắt tệp bằng chứng mang dòng ấy, cũng không có gì chặn nhận bằng chứng `dirty=1`.

### 2. Máy kiểm `tools/check-build-identity.py` [CODE]

Danh sách quét **đóng** (4 nhóm): `agent/JOURNAL/nightly/*/summary.log`,
`agent/JOURNAL/nightly/*/manifest.tsv`, `agent/JOURNAL/k6r02/*.log`, `agent/reports/STATUS.md`.

- Mọi dòng `# build:` (đầu dòng, sau khoảng trắng) phải phân tích được thành cặp `k=v` và có
  `algo=` (không rỗng), `inputs=` (đúng **16 hex thường**), `dirty=` (`0`/`1`). Khoá phụ
  (`rev=`, …) được phép — dòng danh tính trong ảnh có chúng.
- Tệp **nhận chứng** = `summary.log` có `# result=PASS` **hoặc** `STATUS.md`:
  - thiếu dòng `# build:` ⇒ `E_BUILD_MISSING`;
  - `dirty=1` ⇒ `E_BUILD_DIRTY`;
  - cả hai chỉ được miễn khi tệp có tên **chính xác** trong `tools/build-identity-allow.txt`.
- Mã đỏ khác: `E_BUILD_FORMAT`, `E_BUILD_ALGO_MISSING`, `E_BUILD_ALGO_EMPTY`,
  `E_BUILD_ALGO_UNKNOWN` (writer ghi `algo=unknown`), `E_BUILD_INPUTS_MISSING`,
  `E_BUILD_INPUTS_UNKNOWN` (writer ghi `inputs=unknown` — **mã riêng**, không im lặng),
  `E_BUILD_INPUTS`, `E_BUILD_DIRTY_MISSING`, `E_BUILD_DIRTY_VALUE`, `E_BUILD_MULTI` (hai danh
  tính trong một tệp), `E_GROUP_EMPTY` (mất cả nhóm bằng chứng ⇒ fail-closed, không im lặng
  PASS), `E_EVIDENCE_READ`, `E_ALLOW_FORMAT`, `E_ALLOW_PATTERN`, `E_ALLOW_PATH`, `E_ALLOW_REASON`,
  `E_ALLOW_DUP`, `E_ALLOW_READ`. Cảnh báo: `W_ALLOW_UNUSED`, `W_ALLOW_OUTSIDE`.
- `--selftest`: **16 ca** [ĐO] (1 dương + 15 âm), gồm ca `dirty=1` bị bắt, ca allowlist cứu được
  `dirty=1`, ca allowlist dùng pattern bị bắt, ca thiếu dòng, ca mất nhóm, ca hai danh tính, ca
  summary mới **có** dòng danh tính (PASS), ca `inputs=unknown`, ca `algo=unknown`.
- `--root`, exit 0/1 (2 = dùng sai). Chỉ đọc, 0 QEMU.

### 3. Allowlist `tools/build-identity-allow.txt` (**13 mục, theo tên**) [ĐO]

| # | đường dẫn | lý do |
|---|---|---|
| 1..12 | `agent/JOURNAL/nightly/nightly-2026120{7,8,9,10}-*/summary.log` (12 lượt `# result=PASS`) | bằng chứng **lịch sử** (trước K6R-04); runner thời đó chưa phát `# build:` |
| 13 | `agent/reports/STATUS.md` | tệp sinh từ lượt nightly lịch sử, cùng lý do |

Kèm `tools/build-identity-allow.txt.license` (R3: `.txt` không có cú pháp chú thích ⇒ cần sidecar).
**Không** allow theo pattern: ký tự `*?[` trong cột đường dẫn ⇒ `E_ALLOW_PATTERN` (có ca tự kiểm).

### 4. Chạy thật [ĐO]

```
$ python3.12 tools/check-build-identity.py --selftest
# build-identity-selftest: cases=16 PASS (1 dương + 15 âm, 0 QEMU)

$ python3.12 tools/check-build-identity.py --root .
# … 13 dòng ALLOW (in rõ từng tệp + lý do) …
# BUILD_IDENTITY_TOTALS: files=45 receipts=13 build_lines=0 allow=13 exempt=13
# build-identity: PASS (danh tính đúng khuôn; không nhận bằng chứng dirty=1)
```

`build_lines=0` là **sự thật của cây hiện tại**: cả 4 nhóm bằng chứng **chưa** có dòng `# build:`
nào (dòng ấy chỉ có trong ảnh kernel và trong `step-*.log`, ngoài danh sách quét) — vì writer chỉ
bắt đầu phát dòng này từ follow-up K6R-04 bên dưới. Lượt nightly **kế tiếp** sẽ có dòng; khi ấy
phần kiểm định dạng/`dirty` mới có đối tượng thật.

### 5. Nối cổng — bước **99** (làn E, chỉ đọc) [CODE]

```bash
step_build_identity_evidence() {
    step_py "$V2_ROOT/tools/check-build-identity.py" --selftest &&
        step_py "$V2_ROOT/tools/check-build-identity.py" --root "$REPO_ROOT"
}
```

`lane_step E 99 "danh tính build của bằng chứng (KT-689, P20)" step_build_identity_evidence`;
id **99** thêm vào dòng cộng `lane_failed`.

### 6. Follow-up K6R-04 — writer phát dòng danh tính (làm ngay trong task này) [CODE]

Không sửa `test/boot/build-rev.sh` (tệp ấy nằm trong build-inputs: sửa ⇒ đổi fingerprint mọi ảnh)
và **không** sửa `bin/lib/nightly.sh` (đã truyền `--root "$REPO_ROOT"` sẵn).

- `tools/nightly-report.py`: thêm `build_identity(root)` — chạy `bash -c '. build-rev.sh;
  vbrev_prepare_build <root> nightly 1'` trong **subshell riêng** rồi đọc
  `VBREV_ALGO` / `VIFAST_BUILD_INPUTS` / `VIFAST_BUILD_DIRTY` (biến do chính
  `vbrev_prepare_build` export cho `build.rs`). Không tính được ⇒ `("unknown","unknown","1")`.
  `summary_text`/`status_text` nhận một bộ giá trị **tính một lần** cho cả `summary.log` và khối
  `scope=`; dòng `# build: algo=… inputs=… dirty=…` chèn **ngay trước** `# result=`; mọi dòng cũ
  giữ nguyên. `render` in thêm dòng danh tính ra stdout để log nightly có dấu vết.
- `tools/check-nightly-evidence.py` (KT-692): thêm `RE_BUILD` — dòng này **tuỳ chọn** (summary cũ
  không có vẫn PASS), đúng một dòng, sai khuôn ⇒ `E_SUMMARY_SHAPE`; **không** phán xét giá trị
  (việc của bước 99). `SELFTEST_CASES_EXPECTED` 18 → **20** (thêm ca (s) có dòng hợp khuôn và ca
  (t) sai khuôn).
- `tools/check-build-identity.py`: thêm `E_BUILD_INPUTS_UNKNOWN` / `E_BUILD_ALGO_UNKNOWN` (ĐỎ,
  **mã riêng**) + hai ca tự kiểm ⇒ 14 → **16 ca**.
- `bin/lib/nightly.sh`: **không đổi** (không cần).

**Kiểm chứng không chạy nightly** (render trên fixture, dọn sạch sau khi kiểm):

```
# root = repo thật (fixture nằm trong agent/JOURNAL/nightly/<run-id>/ rồi xoá ngay):
# build: algo=kt134-v6 inputs=8e8542e83795ec09 dirty=0
# nightly-report: PASS (khối `scope=` trích nguyên văn; prose không có số đo)

# root = repo tạm không có build-rev.sh ⇒ nói thật là không biết:
# build: algo=unknown inputs=unknown dirty=1
```

Dòng mẫu đúng thứ tự ba khoá bắt buộc; `dirty` lấy từ `vbrev_dirty` (không suy đoán), `inputs`
là 16 hex thường của `VBREV_CALC_SHORT` (`VBREV_INPUTS_LEN=16`).

---

## `./bin/vifast check` [ĐO]

1. **Lần chạy 1** (02:43 JST, ~1113 s): **ĐỎ đúng một bước** — bước 3 `luật cấu trúc` báo
   `R3 tools/build-identity-allow.txt: tệp không có cú pháp chú thích cần sidecar .license`
   (lỗi do tệp mới của task, không phải bước khác). Sửa: thêm
   `tools/build-identity-allow.txt.license`; `bash bin/vifast rules --root .` ⇒ PASS.
2. **Lần chạy 2** (cây trước follow-up, 02:58 JST): **PASS**, exit 0, wall **342614 ms (343 s)**,
   `# gate-steps registered=57 ran=57 skipped=0 failed=0`.
   - bước 98: `4825 ms`, kết quả `OK`.
   - bước 99: `238 ms`, kết quả `OK`.
   - Làn: 6 làn nền + `main` + đuôi `sau`; E = `49150 ms`.
3. `python3.12 tools/check-selftest-wiring.py --root .`: **PASS** — 59 script tự kiểm, 57 có cổng,
   2 ngoại lệ (package `checkers/wake`), **0 mồ côi**; không thêm miễn trừ nào cho hai tệp mới
   (cả hai đều có lời gọi thật kèm `--selftest` trong `bin/lib/steps_check.sh`).
4. **Lần chạy 3** (sau follow-up K6R-04, 03:05 JST, `# gate-wall 368793 ms`): **ĐỎ đúng một bước** —
   bước 5 `luật máy K6 (KT-80)` luật 1: `E1_NUMBER_OUTSIDE`/`E1_NUMBER_ASSIGNED` trên
   `agent/reports/KT-688-689-evidence-gates.md` (báo cáo còn **số viết tay** ngoài khối `scope=`,
   ví dụ `3`, `13`, `4/28`, `dirty=1`). Đây là lỗi của tệp do task này viết, không phải bước khác.
   Sửa: đưa **toàn bộ** số sang journal này, report viết số bằng chữ (đúng luật K6-1: report chỉ
   mang trạng thái, số đo do máy sinh trong khối `scope=`). Kiểm lại riêng:
   `python3.12 tools/verify-numbers.py --root .` ⇒ `ok=5 fail=0`.
5. **Lần chạy 4** (cây cuối): **PASS**, exit 0, wall **391625 ms (392 s)**,
   `# gate-steps registered=57 ran=57 skipped=0 failed=0`.
   - bước 98: `3232 ms`, kết quả `OK`.
   - bước 99: `228 ms`, kết quả `OK`.
6. Sau lần chạy 4 chỉ điền **hai tệp tài liệu** (các con số wall ở trên + `agent/reports/`); mã và
   mọi tệp được kiểm **không đổi**.

## Nợ

1. **K6R-04 đã xong trong task này** (writer `tools/nightly-report.py` phát dòng danh tính; parser
   KT-692 nhận dòng ấy; bước 99 có mã riêng cho `unknown`). Việc còn lại của vòng sau: **theo dõi
   lượt nightly thật đầu tiên** — nếu nó ghi `inputs=unknown`/`algo=unknown` thì bước 99 sẽ ĐỎ
   đúng mã riêng (nghĩa là môi trường nightly không tính được dấu vân tay: thiếu `cargo`, không
   phải git repo, hoặc `cargo metadata` hỏng) — đó là tín hiệu cần sửa môi trường, **không** nới
   luật.
2. **13 allowlist là bằng chứng lịch sử, không phải giấy phép vĩnh viễn**: lượt nightly mới **có**
   `summary.log` sẽ **không** được miễn (không có mục trong tệp) ⇒ buộc phải mang danh tính. Chỉ
   nên xoá dần các mục khi không còn cần đối chiếu lịch sử; đừng thêm mục mới cho lượt mới (đó là
   mở lại đúng nợ mà KT-689 vừa đóng).
3. **KT-688 vẫn là `known-gap` 4/28**: muốn nâng `ok` phải thêm lệnh vào shell U-mode theo task
   riêng rồi đo lại parity (không sửa `spec/`, không sửa baseline cho vừa ý).
4. Bước 98 kiểm **sự thật của lời khai** (baseline ↔ log ↔ TAP), không chạy lại QEMU/parity;
   muốn có `ok` mới phải chạy `bash test/parity/run.sh` thật rồi cập nhật baseline + log.

## Lệnh tái lập

```bash
cd /private/tmp/vifast-wt/1
python3.12 tools/check-parity-baseline.py --selftest && python3.12 tools/check-parity-baseline.py --root .
python3.12 tools/check-build-identity.py --selftest   && python3.12 tools/check-build-identity.py --root .
python3.12 tools/check-selftest-wiring.py --root .
./bin/vifast check        # 57 bước, wall ~392 s trên máy đo này (đo ở lần chạy 4)
```
