# KT-719 — marker chết trong `shell-edge.sh` + `--selftest` cho `soak.sh`

**Ngày**: 2026-12-12 · **Nhánh**: `task/kt719-marker-selftest` · **Worktree**: `/private/tmp/vifast-wt/1`
· **Base**: `9321a584` · Stage `git add -A`, **không commit**. QEMU: **không** phiên nào; **không**
soak dài; **không** T2. Trả nợ `KT-714` §5 mục hai (marker trong `shell-edge.sh`) và mục ba
(`--selftest` cho `soak.sh`).

## Marker trong `shell-edge.sh`

- **Cũ — đã chết**: `# product fs: medium=`. Sau cutover FS U-mode (`KT-422c`) kernel không còn in
  dòng ấy (chỉ `no device` / `arena` / `no arena` / `u-mode rig`), nên `preflight_image` từ chối
  **mọi** ảnh đúng và chế độ `--image` không chạy được.
- **Hiện hành — dòng log thật**: `# fs: medium=virtio-blk sectors=…`, do `fs_qemu` in **sau**
  `Fs::initialize()` thành công (`user/programs/fs_qemu.rs:1506`) — chỉ có khi FS mount **thật**.
- **Ở mức ảnh**: `ev_line!` in phần `# fs: ` bằng một `write!` **riêng**
  (`user/programs/fs_qemu.rs:462`), nên ELF chỉ chứa literal `medium=virtio-blk sectors=`; đòi
  nguyên dòng log trên ảnh là **luôn** trượt (khối dưới: chính ảnh có FS vẫn không khớp
  `# fs: medium=`). Vì vậy phép kiểm đổi sang đúng literal trong `.rodata` — vẫn `die` **trước**
  khi boot, cùng vị trí, không nới ngưỡng, không đổi kỳ vọng nào khác.
- Ảnh **không** có FS thì không khớp (ca âm, khối dưới).

## `--selftest` cho `soak.sh`

- Phán quyết **thuần** trên log tách thành `soak_log_why`: **một** nguồn cho `boot_one_shell` và
  `--selftest`, nên ca tự kiểm kiểm **đúng** logic soak dùng. Chuỗi lý do và thứ tự giữ nguyên
  (`build-line=…`, `no-virtio-blk-fs`, `panic=…`); không đổi trần mỗi boot, `N`/`LANES`, tham số
  QEMU, seed bốn MiB, retry.
- `--selftest` chạy **trước** `qemu_guard`, khoá máy đo và mọi bước cần cargo/QEMU ⇒ chạy được
  trên máy **không** toolchain (máy làm task không có cargo — khối `checks.log` dưới).
- Mười sáu ca trên log giả trong `mktemp -d` (**không** QEMU, **không** build, **không** đụng cây):
  - **dương** (năm ca): log đủ dòng + đĩa thật; không đĩa thì **không** đòi dòng FS; boot không đĩa
    (`KT-342a`) vẫn hợp lệ; seed không đổi; mỗi boot một **bản sao** seed và sửa bản sao **không**
    đổi seed (`KT-716`).
  - **âm** (mười một ca, mỗi ca đòi **đúng** chuỗi lý do): thiếu dòng FS; marker cũ không được
    nhận; medium khác (`nvme`) không thay `virtio-blk`; dòng FS thụt đầu (neo `^`); thiếu
    `# build:`; hai dòng `# build:`; `# build:` có `dirty` khác không; `PANIC` (kể cả thụt đầu
    dòng); thiếu FS **kèm** `PANIC` (đủ hai lý do, đúng thứ tự); `PANIC` khi không đĩa; seed đổi.
- `SELFTEST_CASES_EXPECTED` chốt số ca **fail-closed**: thêm/bớt ca mà không cập nhật ⇒ tự kiểm ĐỎ.
- Vì cổng chưa nối (nợ dưới), `tools/check-selftest-wiring.py` có **một** ngoại lệ tạm thời cho
  `test/boot/soak.sh`, kèm lý do và dặn xoá khi nối — checker vẫn xanh, đúng khuôn `KT-265`.

## Kiểm ngắn (không QEMU)

```text scope=agent/JOURNAL/kt719/checks.log
bash -n test/boot/soak.sh -> rc=0
bash -n test/boot/shell-edge.sh -> rc=0
ast.parse tools/check-selftest-wiring.py -> OK
command -v cargo -> (khong co) rc=1
check-selftest-wiring: PASS (61 script tự kiểm: 58 có cổng, 3 ngoại lệ, 0 mồ côi; 8 cảnh báo)
# selftest: 9/9 ca đúng như kỳ vọng
```

```text scope=agent/JOURNAL/kt719/soak-selftest.log
  ok   12 âm: thiếu FS + PANIC (đủ hai lý do, đúng thứ tự)
  ok   13 âm: PANIC vẫn bị bắt khi không đĩa
  ok   14 dương: seed không đổi
  ok   15 âm: seed đổi sau phép đo
  ok   16 dương: mỗi boot một bản sao; sửa bản sao không đổi seed
soak.sh --selftest: PASS (16/16)
```

```text scope=agent/JOURNAL/kt719/shell-edge-selftest.log
# shell-edge-selftest: PASS (11/11 ca, 51/51 kiểm: 30 sai→ĐỎ + 21 đúng→XANH)
```

`shell-edge.sh --selftest` **không** phủ `preflight_image` (chỉ `run_real` gọi nó), nên marker được
chứng minh bằng ảnh thật dưới đây, không bằng selftest ấy.

## Marker trên ảnh thật + log thật (không QEMU)

Ảnh có FS (khớp literal của `fs_qemu`): marker cũ **không** khớp, literal mới **khớp**, và nguyên
dòng log **không** khớp (đúng lý do phải dùng literal trong `.rodata`).

```text scope=agent/JOURNAL/kt719/marker-images.log
image=/Users/mps/dvchd/ViFastOs/target-task/slot-2/riscv64gc-unknown-none-elf/release/vifast-kbin-riscv64
image_sha256=2c7869e62b51cc7e733e9965a25dae410074b618f81eeed3661fe54590701ab9
image_bytes=749896
grep 'CU' '# product fs: medium=' -> rc=1
grep 'MOI' 'medium=virtio-blk sectors=' -> rc=0
grep '# fs: medium=' (nguyen dong log) -> rc=1
```

Ảnh **không** có FS: không khớp literal mới (ca âm của phép kiểm ảnh).

```text scope=agent/JOURNAL/kt719/marker-images.log
image=/Users/mps/dvchd/ViFastOs/target-task/slot-4/riscv64gc-unknown-none-elf/release/vifast-kbin-riscv64
image_sha256=d1f9aa2fd6cd10b45a1da3b034b5e6521d1f16521c3548ae77dde085ac8596fe
image_bytes=294240
grep 'CU' '# product fs: medium=' -> rc=1
grep 'MOI' 'medium=virtio-blk sectors=' -> rc=1
grep '# fs: medium=' (nguyen dong log) -> rc=1
```

Dòng danh tính build hiện hành và dòng FS thật, trích từ log đã commit:

```text scope=agent/JOURNAL/k6r05-logs/kt343-product.log
# build: algo=kt134-v6 inputs=8e8542e83795ec09 dirty=0
```

```text scope=agent/JOURNAL/k6r05-logs/kt343-product.log
# fs: medium=virtio-blk sectors=8192 formatted=1 used=53 total=8162
```

## Chứng minh / không chứng minh

- **Chứng minh**: marker cũ chết; marker mới phân biệt được **ở mức ảnh** (dương trên ảnh có FS,
  âm trên ảnh không FS, âm cả với nguyên dòng log); tự kiểm bắt được marker sai/thiếu, dòng build
  thiếu/trùng/dirty, `PANIC`, seed đổi — mỗi ca âm đòi **đúng** chuỗi lý do. Không QEMU, không nới
  ngưỡng, không đổi kỳ vọng nào khác.
- **Không** chứng minh `shell-edge.sh --image` xanh đầu-cuối: sau cutover, ca `cat`/`write` cần FS
  U-mode **có đĩa**, mà `shell-edge.sh` boot **không** `-drive`; thiếu đĩa thì shell in
  `# shell: fs khong san sang …` (`user/programs/shell_fs.rs:351`) và các ca ấy đỏ **vì môi
  trường**, không vì marker (nợ dưới). Marker chỉ bỏ chốt chặn sai để harness **chạy** được.
- **Không** chứng minh profile `soak --disk` xanh: đĩa soak đã seed từ `KT-716`, nhưng task này
  không chạy soak (ngân sách QEMU) và không chạy T2 theo chỉ đạo.

## Nợ

- **`shell-edge.sh` thiếu đĩa**: nối seed bốn MiB (`vifast-fsutil`, khuôn `test/boot/t26.sh` /
  `KT-716`) + `-drive …,snapshot=on` vào `run_real`; nếu không, ca `cat`/`write` vẫn đỏ dù marker
  đúng. Lỗ hổng **có trước** `KT-714`, không do task này.
- **Nối cổng cho `soak.sh --selftest`**: thêm một bước `v2 check` (kèm `CHECK_STEPS_EXPECTED`) hoặc
  preflight `nightly --soak`, rồi **xoá** ngoại lệ trong `tools/check-selftest-wiring.py` (để lại
  sẽ sinh `W_EXEMPT_UNUSED`). Task này không đổi bố cục cổng.
- **`shell-edge.sh --selftest` không phủ `preflight_image`**: marker ảnh vẫn có thể chết âm thầm;
  đề xuất ca tự kiểm trên **tệp giả** (có/không có literal) — cần cập nhật `SELFTEST_CASES` của
  script ấy, việc riêng của task sau.
