<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# KT-717 — đo lại G2/G3 trên **kernel cuối** (parity đầy đủ)

**Trạng thái**: staged `git add -A`, **chưa commit** (worktree `/private/tmp/vifast-wt/1`, nhánh
`task/kt717-parity-final`, base `991fb5bf`). T2 **không chạy** (theo yêu cầu task). Chi tiết đầy
đủ (đọc trước, cách dựng ảnh/seed, hai ca âm, kiểm đã chạy):
[`agent/JOURNAL/kt717.md`](../JOURNAL/kt717.md).

## Kết quả

- **Ảnh dựng từ cây hiện tại** (kernel cuối sau KT-715/KT-711b/KT-713) bằng `cargo build
  -p vifast-kbin-riscv64 --release --features product-all`; danh tính bền là dòng `# build:`
  (P20), baseline ghim `build_inputs`/`build_dirty`, máy kiểm so lại với log. Ảnh có shell sản
  phẩm và đĩa seed đúng hình học `df` — trích nguyên văn:

```text scope=agent/JOURNAL/k6r02/parity-product-final-20261212.log
# build: algo=kt134-v6 inputs=c0750201a7eaf562 dirty=0
# shell: up cmds=help/echo/ps/wait/kill/ls/cd/pwd/cat/write/time/uptime/sync/stat/truncate/jobs/mkdir/rm/mv/ln/fsck/uname/free/df/loop/run/runfs/exec/exit
# fs: medium=virtio-blk sectors=96 formatted=1 used=6 total=66
# parity: disk=/private/tmp/kt717/seed-96b.img disk_sha256=287ea1a4a4d21f32ecaaee2eb4772758866f6921c2e9da8189b5d63a24b72c73 disk_bytes=49152 disk_blocks=96 seed_copy_per_boot=1 snapshot=0
# parity: total=28 ok=28 deferred=0 active=28 spec_total=28 extra=0 (active_da_chay=28)
# parity: not_ok=0 timeout=0 khong_co_shell=0 qemu_rc=124
# parity: disk_master_sha256_before=287ea1a4a4d21f32ecaaee2eb4772758866f6921c2e9da8189b5d63a24b72c73 disk_master_sha256_after=287ea1a4a4d21f32ecaaee2eb4772758866f6921c2e9da8189b5d63a24b72c73 unchanged=1 boots=28 mode=copy
# parity: KET_LUAN=ok (exit 0)
```

- **Dựng lại sau `git add -A`** (cây đã stage tài liệu/sổ nhưng build-inputs không đổi) ⇒ dòng
  `# build:` giữ nguyên (dirty bằng không) và cùng sha ảnh ⇒ ảnh đo là ảnh sẽ commit.
- **G2 (parity)**: toàn bộ mục `active` của `spec/v1-parity.toml` đạt trên ảnh sản phẩm **có đĩa
  seed**; mười hai lệnh nhóm FS từng đỏ ở KT-700 nay đạt (`cd`, `ls`, `cat`, `mkdir`, `rm`, `mv`,
  `ln`, `stat`, `sync`, `truncate`, `fsck`, `df`). Không nới `expect`/`serial_min_count`/
  `timeout_ms`; không sửa `spec/`, `kernel/`, `lib/`, `user/`. `run`/`runfs`/`exec` vẫn là PASS
  **yếu** (dòng neo in trước khi đọc FS; seed không có ELF) — y như KT-700/KT-702 đã ghi.
- **G3 ca âm `--negative wrong-expect`** trên cùng ảnh + cùng đĩa: mọi mục `not ok` (byte đã vào
  shell, không mục nào bị xếp `timeout`), kết luận `not_ok` — trích nguyên văn:

```text scope-red=agent/JOURNAL/k6r02/parity-product-final-neg-wrong-expect-20261212.log
# build: algo=kt134-v6 inputs=c0750201a7eaf562 dirty=0
# fs: medium=virtio-blk sectors=96 formatted=1 used=6 total=66
# parity: disk=/private/tmp/kt717/seed-96b.img disk_sha256=287ea1a4a4d21f32ecaaee2eb4772758866f6921c2e9da8189b5d63a24b72c73 disk_bytes=49152 disk_blocks=96 seed_copy_per_boot=1 snapshot=0
not ok 1 - help: byte da vao shell (co 9 dong 'shell: ?') nhung expect khong khop sau 2000 ms (^# shell: echo KHONG-BAO-GIO$)
# parity: total=28 ok=0 deferred=0 active=28 spec_total=28 extra=0 (active_da_chay=28)
# parity: not_ok=28 timeout=0 khong_co_shell=0 qemu_rc=124
# parity: KET_LUAN=not_ok (exit 3)
```

- **G3 ca âm `--negative no-shell`** với ảnh dựng `--no-default-features` (không feature
  `product-shell`/`product-pager`, kernel in `# k3 halt`): mọi mục đỏ với phân loại
  `khong_co_shell`, không có dòng `# shell: up` — trích nguyên văn:

```text scope-red=agent/JOURNAL/k6r02/parity-product-final-noshell-20261212.log
# run.sh: task=KT-77a mode=serial image=custom smp=1 negative=no-shell disk=287ea1a4a4d21f32ecaaee2eb4772758866f6921c2e9da8189b5d63a24b72c73 disk_blocks=96
# parity: image_path=/private/tmp/kt717/target-noshell/riscv64gc-unknown-none-elf/release/vifast-kbin-riscv64 image_sha256=74b94ce47f6a9d17be46498d82b294f5ddc393562514e3228cef0b0c8058714d image_bytes=297536
# build: algo=kt134-v6 inputs=c0750201a7eaf562 dirty=0
# k3 halt
not ok 1 - help: khong thay shell trong log (qemu_rc=0)
# parity: total=28 ok=0 deferred=0 active=28 spec_total=28 extra=0 (active_da_chay=28)
# parity: not_ok=28 timeout=0 khong_co_shell=28 qemu_rc=0
# parity: KET_LUAN=khong_co_shell (exit 5)
```

## Đã sửa (đường đo không đổi; sổ + máy kiểm + tài liệu)

- `agent/JOURNAL/k6r02/baseline.toml`: `run_log` trỏ log mới; **thêm** `build_inputs`/
  `build_dirty` (danh tính ảnh) cho cả baseline dương và `[negative_case.no-shell]`; số theo log
  mới (dương và ca âm).
- `tools/check-parity-baseline.py`: `build_inputs`/`build_dirty` thành trường **bắt buộc**, so với
  dòng `# build:` trong log (mã `E_LOG_BUILD_*`/`E_NEG_LOG_BUILD_*`); thêm ca tự kiểm
  (ba mươi lăm → ba mươi chín), giữ toàn bộ ca cũ.
- `docs/guides/k6-parity.md`: §3/§4 thay bằng phép đo KT-717 (khối `scope=`/`scope-red=` trích
  nguyên văn từ ba log mới); §5/§6/§7 ghi phép đo lại, T-INFRA của lượt đầu, nợ giữ nguyên.
- `agent/JOURNAL/k6r02/README.md`: mục "đo hiện hành" theo KT-717; KT-702/KT-706 giữ làm lịch sử.
- `bin/lib/steps_check.sh`: **chỉ chú thích** bước `step_parity_baseline` (log mới + trường build +
  số ca tự kiểm); lời gọi/hành vi cổng không đổi.
- `test/rules/numbers-policy.toml`: đăng ký log ca âm `no-shell` mới cho `scope-red=` (D2-112c).

## Kiểm đã chạy

- `python3.12 tools/check-parity-baseline.py --selftest` ⇒ **ba mươi chín ca PASS**.
- `python3.12 tools/check-parity-baseline.py --root .` ⇒ **PASS** sau khi `git add -A` (log + baseline
  tracked; trước khi cập nhật baseline thì checker **đỏ** vì thiếu `build_inputs` — đúng fail-closed).
- `python3.12 tools/verify-numbers.py --root .` (luật số một) ⇒ **PASS** (khối `scope=`/`scope-red=`
  trích nguyên văn từ log đã stage).
- `bash -n` cho `test/parity/run.sh`, `tools/kt702-parity-seed.sh`, `bin/lib/steps_check.sh` ⇒ OK.
- Không chạy T2 (`gate --fast`) theo yêu cầu task.

## Nợ

- **`vifast-fsutil mkfs --blocks`** (nợ `lib/`): seed vẫn phải vá superblock ở host; khi có cờ thì
  thay bằng cờ (một nguồn định dạng).
- **Chú thích `df` trong `spec/`** còn theo volume RAM cũ; đề nghị Agent 0 sửa **chú thích**
  (không đổi `expect`).
- **Ca âm `no-fs`** (shell có, FS tắt) vẫn chưa có cờ; **SMP nhiều hart**; **KT-84** đóng băng
  `artifacts/<sha>.bin`.
- **T-INFRA**: một lượt dương đầu bị huỷ sau boot đầu vì `# infra before` thấy QEMU ngoài script
  (không dùng số của lượt đó; không kill PID lạ). Ca âm `no-shell` vẫn ghi nhận **một** QEMU ngoài
  script ở dòng đếm cuối (như KT-706) — hạ tầng trước/sau OK, số đỏ không phụ thuộc tiến trình ấy.
- `agent/JOURNAL/K6-EVIDENCE-CURRENT.md` (dòng G2/G3) do lead đồng bộ sau merge (task này không
  sửa `agent/{QUEUE,DECISIONS,STATE}.md`).
