<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# KT-700 — đo parity trên **ảnh sản phẩm thật** (G2/G3)

**Trạng thái**: `git add -A`, **chưa commit** (worktree `/private/tmp/vifast-wt/1`, nhánh
`task/kt700-parity-product`, base `20175a96`). T2 **không chạy** (theo yêu cầu task).

## 0. Mục tiêu và ràng buộc

- **G2**: đo lại parity `spec/v1-parity.toml` trên **ảnh sản phẩm** (`product-all`) bằng đường
  **serial**, thay cho phép đo cũ `--mode transcript --image ktest-proc` (ảnh test, script nội bộ
  kernel `proc_demo`) từng bị đọc như "năng lực shell sản phẩm".
- **G3**: ca âm `wrong-expect` trên **cùng ảnh sản phẩm**, phải kết luận `not_ok`.
- **Ràng buộc đã giữ**: không sửa `spec/`, `kernel/`, `lib/`, `user/`, `agent/{QUEUE,DECISIONS,STATE}.md`;
  không nới ngưỡng harness (chỉ dùng `--timeout-ds` và `--send-delay-ms` theo recon/KT-243, có lý do
  dưới đây); QEMU chỉ một phiên tại một thời điểm của task; không `pkill` toàn cục.

## 1. Dựng ảnh `product-all`

- Lệnh: `cargo build --manifest-path kernel/Cargo.toml -p vifast-kbin-riscv64 --bin
  vifast-kbin-riscv64 --target riscv64gc-unknown-none-elf --release --features product-all`
  (`CARGO_TARGET_DIR=kernel/target`) ⇒ `Finished release profile in 40.95s`.
- Ảnh: `kernel/target/riscv64gc-unknown-none-elf/release/vifast-kbin-riscv64`, **936120 B**,
  sha256 **26dc2892999274f4650a8793d96b42ee01728c4f19d8612744743c5039f0dbde**; bản ghim ngoài
  `target/`: `/tmp/kt700/product-all.bin` (P20: danh tính bền là dòng `# build:`, không phải sha).
- Kiểm ảnh **có shell sản phẩm** (không phải ảnh test):
  - `strings` ảnh: `# build: algo=kt134-v6 inputs=b749dd93095618b1 dirty=0`;
  - boot in `# shell: up cmds=help/echo/ps/wait/kill/ls/cd/pwd/cat/write/time/uptime/sync/stat/
    truncate/jobs/mkdir/rm/mv/ln/fsck/uname/free/df/loop/run/runfs/exec/exit` (31 lệnh = 28 lệnh
    spec + `wait`/`write`/`exit`; `user/programs/shell.rs:173`), 28 lần trong log đo;
  - boot in `# k3 image=product` (D2-348) 28 lần.
- Không dùng `--image ktest-proc`; không dùng ảnh trong `target/` của cây khác.

## 2. G2 — parity serial trên ảnh sản phẩm

**Lệnh đo** (chạy thật):

```bash
bash test/parity/run.sh --mode serial --image product \
  --send-delay-ms 3000 --timeout-ds 400 --logdir /tmp/kt700/run1
```

**Vì sao hai cờ thời gian** (không phải nới ngưỡng đạt):

- `--send-delay-ms 3000`: shell của ảnh sản phẩm là **U-mode**, byte bơm ở mốc mặc định (dùng cho
  ảnh test) bị mất; KT-243 đã phải dùng 3000 ms. Đây là **thời điểm bơm byte**, `expect`/
  `serial_min_count` **không đổi**.
- `--timeout-ds 400`: recon đề xuất cho boot `product-all` (boot dài hơn ảnh test). Đo được: mỗi
  boot bị `qemu_guard` cắt ở ngưỡng tuyệt đối `tmax = 2*(400/10)+5 = 85 s` (vì `sleep 0.1` trên
  macOS chạy chậm hơn 0,1 s, guard chạm `tmax` trước khi đếm đủ `tds`); **không** đổi tiêu chí
  khớp, chỉ là hạn tối đa mỗi boot.

**Kết quả máy** (log đầy đủ: `agent/JOURNAL/k6r02/parity-product-20261211.log`, 3891 dòng,
223506 B):

- `# parity: total=28 ok=16 deferred=0 active=28 spec_total=28 extra=0 (active_da_chay=28)`
- `# parity: not_ok=12 timeout=12 khong_co_shell=0 qemu_rc=124`
- `# parity: KET_LUAN=timeout (exit 4)` — 12 mục `not ok` đều bị xếp vào nhóm `timeout` vì shell
  **không** in dấu hiệu byte đã vào (`# shell: ?` / `# shell: echo K77A`); với nhóm lệnh FS, shell
  in `# shell: fs khong san sang ...` nên `expect` không khớp, đúng phân loại của runner.
- Hạ tầng: `# infra before ... verdict=OK`, `# infra after ... verdict=OK`,
  `qemu_con_sot_total=0 qemu_cua_script=0` (không QEMU mồ côi).

**Danh sách PASS (16)** — trích log:
`help`, `echo`, `ps`, `kill`, `pwd`, `time`, `free`, `uptime`, `uname`, `run`, `runfs`, `exec`,
`jobs`, `loop`, `history`, `!!`.

**Danh sách FAIL (12)** — trích log:
`cd`, `ls`, `cat`, `mkdir`, `rm`, `mv`, `ln`, `stat`, `sync`, `truncate`, `fsck`, `df`.

**Vì sao 12 mục fail** (không phải thiếu lệnh):

1. Runner parity **chưa có `--disk`** ⇒ QEMU không có `-drive`; sau KT-422c FS U-mode (`fs_qemu`)
   **không còn volume RAM** ⇒ `fs_qemu` in `# fs: no device` rồi `exit(0)`
   (`user/programs/fs_qemu.rs`), shell in `# shell: fs khong san sang ...` (`user/programs/shell_fs.rs:350`).
2. `df` còn ghim dung lượng volume RAM cũ (`spec/v1-parity.toml`), thứ đã bị KT-422c xoá — không
   thể đạt nếu không có đĩa + seed đúng; **không** được nới `expect`.
3. `run`/`runfs`/`exec` **đạt yếu**: shell in dòng neo `# shell: <verb> path=...` **trước** khi
   kiểm FS (`user/programs/shell.rs:617-621`); PASS này **không** chứng minh đọc được ELF từ FS.

**So với dự đoán recon (§1.3 kịch bản A)**: dự đoán 16/28 với đúng 12 lệnh FS fail — **khớp**.
Vì vậy không có "bất ngờ" về năng lực shell; khoảng trống là **đường đo** (thiếu đĩa).

## 3. G3 — ca âm trên ảnh sản phẩm

**Lệnh đo**:

```bash
bash test/parity/run.sh --mode serial --image product --negative wrong-expect \
  --send-delay-ms 3000 --timeout-ds 400 --logdir /tmp/kt700/run2
```

**Kết quả máy** (log đầy đủ: `agent/JOURNAL/k6r02/parity-product-neg-wrong-expect-20261211.log`):

- `# parity: total=28 ok=0 deferred=0 active=28 spec_total=28 extra=0 (active_da_chay=28)`
- `# parity: not_ok=28 timeout=0 khong_co_shell=0 qemu_rc=124`
- `# parity: KET_LUAN=not_ok (exit 3)` — **cả 28 mục** `not ok` với lý do "byte da vao shell (co 9
  dong 'shell: ?') nhung expect khong khop"; **không** mục nào bị xếp timeout, không
  `khong_co_shell`.
- Hạ tầng: `# infra before ... verdict=OK`, `# infra after ... verdict=OK`,
  `qemu_con_sot_total=0 qemu_cua_script=0` (không QEMU mồ côi).
- Log đầy đủ: 4185 dòng, 213101 B; runner thoát mã 3.

- Payload ca âm: `echo K77A` + `zzz` (zzz là lệnh sai) ⇒ shell in `# shell: ?`; runner đếm được
  dấu hiệu byte đã vào shell nên xếp `not ok` (không phải timeout) và kết luận `not_ok`.
- Ca âm **shell tắt** (`khong_co_shell`) và ca **no-send**: xem §6 (nợ); runner không có cờ
  `no-fs`.

## 4. Sửa sổ đúng + máy kiểm

- `agent/JOURNAL/k6r02/baseline.toml`: số mới `total=28 ok=16 not_ok=12 deferred=0`, `run_log`
  trỏ log mới, `date=2026-12-11`; **thêm ba trường danh tính phép đo** `mode="serial"`,
  `image="product"`, `negative="none"`; `note` nói rõ ảnh **product-all** (không phải
  `ktest-proc`) và 12 fail là nợ `--disk`.
- `tools/check-parity-baseline.py`: thêm kiểm ba trường trên bằng **dòng `# run.sh:`** đầu log
  (mã `E_LOG_HEADER`, `E_LOG_MODE_MISMATCH`, `E_LOG_IMAGE_MISMATCH`, `E_LOG_NEGATIVE_MISMATCH`,
  `E_MODE_UNKNOWN`, `E_NEGATIVE_UNKNOWN`); bỏ đúng dòng TAP boot của kernel `ok N - k3 boot`
  (mỗi boot một bộ TAP riêng, không phải TAP của runner) — nếu không, log aggregate 28 boot sẽ
  trùng số thứ tự TAP. `--selftest` nâng 17 → **24 ca** (giữ toàn bộ ca cũ + ca dương
  "kernel-boot-tap-ignored" + 6 ca âm mới).
- `agent/JOURNAL/k6r02/README.md`: đính chính hai câu sai ảnh (README dòng cũ nói "ảnh
  product-shell chỉ chạy 7 lệnh"; baseline cũ nói "khoảng trống năng lực ảnh demo") — sự thật:
  log cũ là `--mode transcript --image ktest-proc`, `proc_demo` chỉ có trong ảnh test; shell sản
  phẩm đăng ký đủ 28 lệnh.
- `docs/guides/k6-parity.md`: viết lại thành **một nguồn số** cho phép đo hiện hành (ảnh
  product-all + serial), các khối `scope=` trích **nguyên văn** từ log mới; bỏ các khối số cũ
  (ktest-proc/transcript) khỏi vị trí "kết quả"; lịch sử KT-77a chỉ còn một đoạn định tính.

## 5. Kiểm đã chạy

- `python3.12 tools/check-parity-baseline.py --selftest` ⇒ **24 ca PASS**.
- `python3.12 tools/check-parity-baseline.py --root .` ⇒ **PASS** (baseline khớp log, log tracked,
  `W_TAP_BOOT` bỏ 28 dòng TAP boot của kernel).
- `python3.12 tools/verify-numbers.py --root . --law 1` ⇒ **PASS**.
- `bash -n`: task **không sửa tệp `.sh` nào** (chỉ `.py`, `.toml`, `.md`), nên không có tệp shell
  cần `bash -n`; `python3.12 -m py_compile tools/check-parity-baseline.py` ⇒ OK.
- **Không chạy T2** (`gate --fast`) theo yêu cầu task.

## 6. Nợ và đề xuất task tối thiểu

1. **Nợ chính — `--disk` + seed (đề xuất task ~2–3 h)**: thêm `--disk` cho
   `test/parity/run.sh` (kèm `-snapshot` hoặc copy đĩa mỗi boot để 28 boot không làm bẩn nhau);
   thêm `--blocks` cho `vifast-fsutil mkfs` (hiện luôn `TOTAL_BLOCKS=8192`); seed đúng số block
   dữ liệu mà `df` ghim (spec: 6 block với `/README` rỗng) ⇒ kỳ vọng 28/28. **Không** sửa
   `spec/`; nếu seed không ra đúng `6/66` thì xin Agent 0 một dòng quyết định, không "làm tròn".
2. **Ca âm `no-fs`**: runner chưa có cờ; cần thêm cờ/mode hoặc runner ảnh `product-shell` riêng.
3. **Ca `no-send`** và **shell-tắt**: không chạy lại trong task này (đã có log lịch sử; ca
   `wrong-expect` đã chứng minh đường phân loại `not ok` trên ảnh sản phẩm).
4. **SMP nhiều hart**; **KT-84** đóng băng `artifacts/<sha>.bin`.
5. Ghi nhận: mỗi boot bị cắt ở ~85 s wall do `--timeout-ds 400` + `sleep 0.1` chậm trên macOS;
   28 boot mất ~45 phút/lượt. Không đổi guard (D2-116); nếu muốn nhanh hơn thì dùng
   `--timeout-ds` nhỏ hơn **sau khi đo** thời gian boot thật, không đoán.

## 7. Vì sao không sửa `shell/kernel`

Task này **chỉ sửa đường đo + sổ + máy kiểm**. Shell sản phẩm đã có đủ lệnh; 12 mục đỏ do thiếu
đĩa, không do thiếu builtin. Sửa `kernel/`/`user/` để "cho xanh" sẽ là nới tiêu chí đo (trái
AGENTS §4.2/§4.4) và che mất nợ `--disk` thật.
