<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# KT-706 — G3: ca âm **"tắt shell"** (parity phải đỏ khi ảnh **không** có shell)

**Trạng thái**: `git add -A`, **chưa commit** (worktree `/private/tmp/vifast-wt/1`, nhánh
`task/kt706-g3-noshell`, base `90b5697a`). T2 **không chạy** (theo yêu cầu task).

## 0. Đọc trước và mục tiêu

Đọc trước: `test/parity/run.sh` (cờ `--mode serial`, `--image`, `--disk`, `--negative`,
`--timeout-ds`), `agent/JOURNAL/kt702-parity-disk.md` (28/28 + đĩa seed 96 block),
`agent/JOURNAL/k6r02/baseline.toml` + `tools/check-parity-baseline.py`, `docs/guides/k6-parity.md`,
`kernel/vifast-kbin-riscv64/build.rs` + `Cargo.toml`, `agent/JOURNAL/kt700-parity.md` (ca âm
`wrong-expect`).

**Mục tiêu G3**: chứng minh phép đo parity **có răng** — khi ảnh **không** có shell thì kết quả
**phải đỏ**, không được xanh. Không sửa `spec/`, `kernel/`, `lib/`, `user/`; không nới
`expect`/`serial_min_count`/`timeout_ms`; QEMU chỉ PID của task, tối đa 3 phiên (thực tế chạy
**tuần tự một phiên** mỗi lượt).

## 1. Ảnh **không shell** (feature mặc định)

`Cargo.toml` của crate ảnh: `default = []`; shell chỉ có khi bật `product-shell` (hoặc
`product-pager`). `src/main.rs:442-446` in `# k3 halt` rồi `halt(0)` khi
`not(any(product-shell, product-pager))`. Vì vậy ảnh ca âm là build **mặc định**, **không** bật
feature sản phẩm nào:

```bash
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:$PATH"
CARGO_TARGET_DIR=/tmp/kt706/target cargo build --manifest-path kernel/Cargo.toml \
  -p vifast-kbin-riscv64 --bin vifast-kbin-riscv64 \
  --target riscv64gc-unknown-none-elf --release --no-default-features
# Finished release profile ... in 11.26s
```

- Ảnh: `/tmp/kt706/target/riscv64gc-unknown-none-elf/release/vifast-kbin-riscv64`, **297536 B**,
  sha256 **ca2e9c0a49a86caba881b9867317a9b69694f10962c24f61c3f89686189dae07**.
- Danh tính bền (P20): `# build: algo=kt134-v6 inputs=b749dd93095618b1 dirty=0` — **cùng**
  build-inputs với ảnh `product-all` của KT-702 (khác **feature**, nên khác sha/byte; đừng dùng
  sha ảnh ca âm làm danh tính ảnh sản phẩm).
- `strings` ảnh: có `# build:` + `# k3 halt`; **không** có chuỗi `# shell: up`.
- Boot thử **một** phiên (qua `test/boot/qemu_guard.sh`, cùng `-machine virt,aia=none,aclint=on`,
  `-cpu rv64 -m 128M -smp 1 -no-reboot`): `qemu_rc=0`, log có `# k3 halt`, **0** dòng
  `# shell: up`; log đã stage: `agent/JOURNAL/k6r02/noshell-boot-smoke-20261211.log` (90 dòng,
  5004 B). Dòng `# conf image: build=30828e76a659b467 text=80442` là self-hash của **ảnh ca âm**
  (khác ảnh sản phẩm vì khác feature), không phải danh tính phép đo.

## 2. Đo ca âm trên đĩa seed 96 block

**Lệnh đo** (chạy thật; 28 mục `active` = 28 boot tuần tự, mỗi boot thoát ngay sau `# k3 halt`):

```bash
bash test/parity/run.sh --mode serial \
  --image /tmp/kt706/target/riscv64gc-unknown-none-elf/release/vifast-kbin-riscv64 \
  --disk /tmp/kt702/seed-96b.img --disk-blocks 96 --negative no-shell \
  --send-delay-ms 3000 --timeout-ds 400 --logdir /tmp/kt706/run-noshell
```

**Kết quả máy** (log đầy đủ: `agent/JOURNAL/k6r02/parity-product-noshell-20261211.log`,
2591 dòng, 150894 B, sha256 `503ad248c6e2453593748a473c79a74516a0cfc262df962a47c6550df7dc9867`;
runner thoát **5**):

- `# run.sh: task=KT-77a mode=serial image=custom smp=1 negative=no-shell disk=287ea1a4… disk_blocks=96`
- `# parity: image_sha256=ca2e9c0a… image_bytes=297536`; dòng `# build:` xuất hiện 28 lần.
- `# parity: total=28 ok=0 deferred=0 active=28 spec_total=28 extra=0 (active_da_chay=28)`
- `# parity: not_ok=28 timeout=0 khong_co_shell=28 qemu_rc=0`
- `# parity: disk_master_sha256_before=287ea1a4… after=287ea1a4… unchanged=1 boots=28 mode=copy`
- `# parity: KET_LUAN=khong_co_shell (exit 5)`
- Đếm độc lập trên log: **0** dòng `# shell: up`, **28** dòng `# k3 halt`, **28** dòng
  `not ok` (mỗi dòng đúng lý do `khong thay shell trong log (qemu_rc=0)`), **0** mục `ok` của
  runner (28 dòng `ok 1 - k3 boot` là TAP của kernel, mỗi boot một bộ — checker bỏ đúng marker
  này).
- **Exit 5**, không phải 3: runner phân loại "không thấy shell" (`khong_co_shell`) **trước**
  nhánh `not_ok`; đây là hợp đồng exit đã ghi ở đầu `run.sh` (3 = có mục không khớp; 5 = không
  thấy shell trong log). Không sửa hợp đồng để "ra 3".
- Đĩa seed **không bị ghi** (`unchanged=1`); mỗi boot dùng bản sao 96 block (`seed_copy_per_boot=1`).

**Trung thực — hạ tầng**: `# infra before/after … verdict=OK`, `qemu_cua_script=0`, `qemu_ppid1=0`.
Dòng đếm cuối của runner ghi `qemu_con_sot_total=1 qemu_cua_script=0`: tại **thời điểm đếm cuối**
có một tiến trình QEMU **không thuộc script** (không do task này tạo; kiểm lại sau lượt đo: 0
QEMU). Không `pkill` toàn cục, không kill PID lạ; số đỏ của ca âm không phụ thuộc tiến trình ấy.
Ghi nhận để lần đo sau chạy lúc máy trống.

## 3. Runner: thêm `--negative no-shell` (chỉ đổi đường đo, không đổi ngưỡng)

Trước KT-706 runner **không** có cờ ca âm "no-shell"; chú thích cũ mô tả ca này bằng
`--image product` ("ảnh sản phẩm **chưa có shell**") — mô tả **sai** từ KT-77b (ảnh sản phẩm đã
có shell). Đã thêm:

- `--negative no-shell` (chỉ hợp lệ với `--mode serial`): đánh dấu đường đo ở dòng `# run.sh:`
  (`negative=no-shell`), payload rỗng (không có shell để gửi), vẫn **một boot cho mỗi mục
  `active`**.
- **Kiểm tiền đề** (fail-closed): nếu bất kỳ boot nào có `# shell: up` thì kết luận riêng
  `ca_am_no_shell_khong_dung` + exit 2 (phép đo không hợp lệ) — không được đọc là parity
  xanh/đỏ. Nếu không có shell: giữ nguyên đường phân loại cũ (`not ok` + `khong_co_shell`, exit 5).
- **Không đổi**: `expect`, `serial_min_count`, `timeout_ms` của `spec/v1-parity.toml`; không
  thêm/bớt mục `active`; không retry.
- **Tự kiểm tiền đề trên ảnh CÓ shell** (không phải phép đo parity): dùng ảnh `product-all`
  `/tmp/kt700/product-all.bin` (sha256 `26dc2892…`, đúng ảnh KT-702) + một mục `help` qua
  `--extra --extra-only`, cờ `--negative no-shell`. Kết quả: runner thoát **2**,
  `# parity: ca_am_no_shell_shell_seen=1 (phai 0)` +
  `# parity: KET_LUAN=ca_am_no_shell_khong_dung (exit 2)` — tiền đề sai bị chặn, **không** đọc
  là xanh. Lượt này có `qemu_foreign=1` lúc `qg_infra after` ⇒ `verdict=KHONG_HOP_LE`: chỉ dùng
  **phân loại/exit** (quyết định bởi `shell_up`), **không** dùng số thời gian.
- `bash -n test/parity/run.sh` ⇒ OK.

## 4. Baseline + máy kiểm

- `agent/JOURNAL/k6r02/baseline.toml`: thêm bảng con `[negative_case.no-shell]` với
  `status="expected-red"`, `total=28`, `ok=0`, `not_ok=28`, `deferred=0`, `mode="serial"`,
  `image="custom"`, `negative="no-shell"`, `disk=287ea1a4…`, `disk_blocks=96`,
  `seed="tools/kt702-parity-seed.sh"`, `expect_ket_luan="khong_co_shell"`, `expect_exit=5`,
  `run_log` trỏ log ca âm. Baseline dương (28/28, `product-all`) **giữ nguyên**.
- `tools/check-parity-baseline.py`:
  - `ALLOWED_NEGATIVE` thêm `no-shell`; `negative_case` là bảng con **bắt buộc** (thiếu ⇒
    `E_NEG_CASE_MISSING`, fail-closed).
  - `check_negative_case()` đòi: `status=expected-red`; `ok=0`; `not_ok=total`; log có đúng
    header `mode/image/negative/disk/disk_blocks`; `khong_co_shell=not_ok`; `timeout=0`;
    `KET_LUAN=khong_co_shell`; `exit=5`; **không** có `# shell: up`; mọi dòng `not ok` đúng
    phân loại "khong thay shell trong log"; TAP thân 0 xanh + đúng `total` đỏ + số thứ tự
    1..total; log phải tracked trong git. Mã lỗi mới có tên (`E_NEG_*`).
  - `parse_log` đọc thêm `khong_co_shell`/`timeout` cho ca âm (baseline dương không đổi hành vi).
  - `--selftest`: **28 → 35 ca** (giữ toàn bộ ca cũ + 7 ca mới: thiếu bảng ca âm, thiếu log ca
    âm, log ca âm untracked, log ca âm có `# shell: up`, ca âm kết luận `ok` thay vì
    `khong_co_shell`, baseline ca âm khai `ok` khác 0, một dòng `not ok` bị phân loại `timeout`).
    Kết quả: `# parity-baseline-selftest: cases=35 PASS (1 dương + 34 âm, 0 QEMU)`.
  - `--root .` ⇒ **PASS**: baseline dương `status=green total=28 ok=28 not_ok=0 deferred=0
    disk_blocks=96 run_log=agent/JOURNAL/k6r02/parity-product-disk-20261211.log (tracked)`; ca âm
    qua toàn bộ `E_NEG_*` (không mã đỏ), hai dòng `W_TAP_BOOT` bỏ 28 TAP boot của kernel mỗi log.

## 5. Tài liệu

- `docs/guides/k6-parity.md`: §1 thêm phép đo ca âm hiện hành; §2 thêm cờ `--negative no-shell`
  + tiền đề; §4 thêm khối **`scope-red=`** trích nguyên văn log ca âm (đăng ký log trong
  `test/rules/numbers-policy.toml` `[[negative_log]]` vì tên tệp không tự chứa `neg` — D2-112c);
  §5/§7 ghi ca "tắt shell" đã đóng, giữ nợ `no-fs`, ghi nhận QEMU ngoài script ở §7.
- `test/rules/numbers-policy.toml`: thêm `[[negative_log]]` cho
  `parity-product-noshell-20261211.log` (lý do + ngày), để `scope-red=` kiểm được và `scope=`
  **không** dùng log ca âm làm nguồn số dương.
- `agent/reports/KT-706-g3-noshell.md`: báo cáo ngắn, mọi số nằm trong khối `scope-red=`/`scope=`.

## 6. Kiểm đã chạy

- `bash -n test/parity/run.sh` ⇒ OK.
- `python3.12 -m py_compile tools/check-parity-baseline.py` ⇒ OK.
- `python3.12 tools/check-parity-baseline.py --selftest` ⇒ **35 ca PASS**.
- `python3.12 tools/check-parity-baseline.py --root .` ⇒ **PASS** (log + baseline tracked).
- `python3.12 tools/verify-numbers.py --root . --law 1` ⇒ **PASS** (`docs_checked=80`).
- **Không chạy T2** (`gate --fast`) theo yêu cầu task.
- QEMU: 3 lượt thật (1 boot smoke + 28 boot của runner + 1 boot tự kiểm tiền đề), tuần tự, chỉ
  PID của task; kiểm sau cùng: 0 QEMU của task.

## 7. Nợ / ghi nhận

1. **`qemu_con_sot_total=1`** tại dòng đếm cuối: một QEMU ngoài script (hạ tầng trước/sau OK,
   `qemu_cua_script=0`); muốn ảnh chụp QEMU toàn máy bằng 0 phải đo lại lúc máy trống. Không nới
   ngưỡng, không kill PID lạ.
2. **Ảnh ca âm không đóng băng `artifacts/<sha>.bin`** (KT-84 vẫn mở): danh tính bền là dòng
   `# build:`; sha tệp phụ thuộc thư mục build (P20), nên log ghi `image_path` + `image_sha256`
   của chính lượt đo.
3. **Ca âm `no-fs`** (shell có, FS tắt) vẫn chưa có cờ — nợ từ KT-702, giữ nguyên.
4. **SMP nhiều hart** cho parity (nợ P4) và **KT-84** đóng băng artifact: không thuộc task này.
5. Ảnh ca âm **dùng chung build-inputs** với ảnh dương; đừng gộp sha ảnh ca âm vào bằng chứng
   ảnh sản phẩm. `agent/JOURNAL/K6-EVIDENCE-CURRENT.md` do lead đồng bộ sau merge (task này
   không sửa `agent/{QUEUE,DECISIONS,STATE}.md`).
