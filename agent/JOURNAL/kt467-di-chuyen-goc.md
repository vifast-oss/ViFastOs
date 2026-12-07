# KT-467 — `git mv v2/*` ra gốc repo (Đợt B, `D2-320` bước 2)

- **Nhánh**: `task/kt467-move` (base `43939e8f`), worktree `/private/tmp/vifast-wt/3`.
- **Trạng thái**: đã `git add -A` **chờ lead commit** (hook `vifast-guard` đòi `VIFAST_ROLE=lead`;
  agent **không** đặt biến, **không** `--no-verify`).
- **0 đổi ngữ nghĩa/ngưỡng**; chỉ đường dẫn + một lần tăng `VBREV_ALGO` (xem dưới).

## Đã làm

1. `git mv v2/{kernel,user,lib,sim,boot,bin,test,tools,agent}` → gốc; `v2/docs/*` → `docs/guides/`;
   thay `Cargo.toml`/`Cargo.lock`/`rust-toolchain.toml` gốc bằng bản của `v2/`; `git rm`
   `v2/{README.md,LICENSE,LICENSE.license,AGENTS.md}`; nội dung `v2/AGENTS.md` sáp nhập vào
   `AGENTS.md` §12 (**giữ đủ luật**, chỉ đổi đường dẫn). `git ls-files v2/` = **0**.
2. `bin/lib/os-root.sh`: dò gốc bằng cách **đi lên** tới thư mục có `Cargo.toml` + `spec/`, tôn trọng
   `OS_ROOT`; `OS_SRC = OS_ROOT` (bố cục mới), `v2_path <rel>` giữ tương thích. `bin/vifast` là
   dispatcher chính (`git mv` từ `bin/v2`), `bin/v2` = wrapper tương thích 9 dòng.
3. Đường dẫn trong mã (shell/Python/Rust/build.rs/`spec/`/rules/allowlist) đổi theo bố cục mới;
   `tools/check-no-v2-prefix.py` thêm `--strict-paths` (bước 93 của `vifast check`), allowlist
   `tools/no-v2-prefix-allow.txt` **rỗng**.
4. `.gitignore`: bỏ `v2/` khỏi các mục `target*`, thêm `target-rv*/`, `target-a64/`, `target-x64/`.
   **Không** cài hook trong worktree (lead cài sau merge).
5. `test/boot/build-rev.sh`: `VBREV_ALGO` `kt134-v5` → **`kt134-v6`** — `git mv` đổi **chuỗi đường
   dẫn** đi vào dấu vân tay nên dấu vân tay cũ/mới không so được; `check-algo-pin.sh --update` đã
   ghim lại (kèm `product-{aarch64,x86_64}.sh` cập nhật kỳ vọng). Đây là hành động cổng
   `check-algo-pin.sh` buộc, **không** nới ngưỡng nào.

## T0 (worktree, trạng thái staged — chưa commit)

- `./bin/vifast check`: `gate-steps registered=52 ran=52 skipped=0 failed=3`. **49/52 xanh**, gồm
  bước 93 `--strict-paths` (`files=968 hits=0 paths=0`), fmt, clippy 3 workspace, 5 luật cấu trúc,
  NTFS, báo cáo R1-v2, giấy phép/`THIRD-PARTY.md`, gen-check/idl, ghim thuật toán + selftest.
- **3 bước đỏ đều do "đã `git add` nhưng chưa commit"** (không phải lỗi mã):
  1. `luật máy K6` — 19 mục `[[legacy]]` báo `E1_LEGACY_STAGED` vì HEAD chưa có đường dẫn mới;
     **đã chứng minh** sha256 của cả 19 tệp khớp đúng pin VÀ khớp blob HEAD ở đường dẫn cũ.
  2. `selftest danh tính ảnh` — `missing-input` đúng 4 tệp ghim (`Cargo.lock`,
     `rust-toolchain.toml`, `tools/repro-build.sh`, `tools/rustc-canon.rs`) vì `git ls-tree HEAD`
     chưa có đường dẫn mới.
  3. `api boundary` — "tệp sẽ chạm đã bẩn" (`A kernel/vifast-core/src/lib.rs`, do rename đang staged).
- **Bản sao hậu-commit** (`git clone --shared` → `/tmp/kt467-verify`, commit tạm, **không** hook,
  **không** đụng nhánh task, **không** push — chỉ để **đo** trạng thái sau khi lead commit):
  `./bin/vifast check` → **PASS**, `gate-steps registered=52 ran=52 skipped=0 failed=0`;
  `verify-numbers` → `ok=5 fail=0`; `build-identity.sh --selftest` → PASS (l1..l6);
  `test/rules/selfbreak.sh` → 5/5 ca phá ĐỎ đúng mã, md5 cây thật không đổi
  (log `/tmp/kt467-check-replica3.log`, `/tmp/kt467-selfbreak-replica.log`).
- `python3.12 tools/verify-numbers.py` (worktree): `ok=4 fail=1` — chỉ 19 `E1_LEGACY_STAGED` ở trên.
- `./bin/vifast-agentctl lint --project v2 --strict-state`: `PASS (0 lỗi, 14 cảnh báo dữ liệu cũ)`
  (đã cập nhật dòng `HEAD` của `agent/STATE.md` từ `2ab75b59` → `43939e8f`).
- `python3.12 tools/check-no-v2-prefix.py --strict-paths`: `hits=0 paths=0`; `--selftest` 9/9.
- Selftest: `test/boot/soak-aarch64.sh` PASS (53/53), `tools/l1-tier.sh` PASS (27/27),
  `bin/lib/lane.sh` PASS, `test/boot/build-rev.sh` PASS (a..m), `bin/lib/os-root.sh` PASS (9/9),
  `tools/check-algo-pin.sh` PASS (12 ca), `tools/check-filenames.py` 23/23,
  `tools/check-wake-paths.py` 461/461.
- `bash -n` toàn bộ `.sh` + `bin/v2`: 0 lỗi; `python3.12 -m py_compile` toàn bộ `.py`: 0 lỗi.

## Còn `v2/` (có lý do)

- `docs/v1/`, `docs/v2/`, `docs/QUYET-DINH-sau-review.md`: **đóng băng**, không sửa.
- 9 tài liệu `docs/guides/k6-*.md` trong `[[legacy]]`: giữ nguyên văn để **không đổi sha256** pin.
- `agent/{JOURNAL,reports,archive}`: log/báo cáo lịch sử — không viết lại.
- `README.md`, `KE-HOACH-KIEN-TRUC.md`, `AGENTS.md` (phần ngoài §12), `spec/v1-parity.toml`:
  chuyển **KT-468** (kiểm toán tài liệu; `spec/v1-parity.toml` ngoài phạm vi `D2-320`).
- Comment/docstring trong `kernel/user/lib/sim/boot/tools/test` + `bin/lib/os-root.sh` (nhánh
  tương thích bố cục cũ): chỉ là chữ, không thực thi — checker `hits=0`.

## T2-only (không đo được trước commit — cùng gốc `missing-input` của HEAD)

- `test/boot/selftest.sh` (bước 44 `selftest runner ktest`) từ chối đo vì rev-gate không thấy
  4 tệp ghim trong HEAD; sau commit dùng chung `build-rev.sh` đã chứng minh XANH ở bản sao.
- 3 bước `ca âm git-guard`: hook đã cài ở `git-common-dir` là **bản cũ** (còn đường dẫn `v2/`),
  nên `install.sh --check` báo lệch 4 hook. **Sau merge phải chạy lại `tools/git-guard/install.sh`**
  (không cài từ worktree vì hook dùng chung với cây chính còn ở bố cục cũ).
- QEMU/soak 3 arch: thuộc T2 của lead.

## Lead cần làm sau merge

1. Commit `[KT-467] ...` với `VIFAST_ROLE=lead`, rồi chạy lại `./bin/vifast check` (3 bước đỏ trên
   phải xanh) + `python3.12 tools/verify-numbers.py` (`ok=5`).
2. **T2 `./bin/vifast gate --fast`** (87 bước) trên cây đã merge + QEMU/soak 3 arch — **bắt buộc**
   vì đường dẫn đầu vào build đổi ⇒ mọi bằng chứng ảnh/soak cũ **không còn so được**
   (`algo` đã tăng `kt134-v6`).
3. `KT-468`: kiểm toán tài liệu/comment còn `v2/` (danh sách ở trên), cập nhật
   `spec/v1-parity.toml` nếu được phép, và Mức D A/B.
