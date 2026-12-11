# KT-716 — seed đĩa cho `test/boot/soak.sh --disk` (đóng nợ seed của KT-714)

**Ngày**: 2026-12-12 · **Nhánh**: `task/kt716-soak-seed` · **Worktree**: `/private/tmp/vifast-wt/1`
**Base**: `66bdb061` · **Stage**: `git add -A`, **không commit**. **QEMU**: **một** phiên soak
(rev-gate một boot dò danh tính + hai mươi boot đo, `LANES=1`); **không** soak nghìn boot,
**không** T2.

**Phạm vi**: `test/boot/soak.sh` + một chú thích trong `bin/lib/steps_soak.sh`. Không sửa
`spec/`, `kernel/`, `lib/`, `user/`; không nới `N`/`LANES`/trần thời gian/điều kiện marker.

## 1. Vì sao

`KT-714` sửa marker nhưng để nợ: `soak.sh --disk` tạo đĩa bằng `dd` toàn số không, **không**
`vifast-fsutil mkfs`/seed. `fs_qemu` đọc block 1 thấy `formatted=0`, in
`# fs: unformatted block1 khong phai VF04 (runner phai seed bang vifast-fsutil)` rồi
`exit(EXIT_FORMAT)` — **trước** `Fs::initialize()`, nên dòng `# fs: medium=virtio-blk …` không bao
giờ được in. Hệ quả: profile `virtio-blk` của `v2 nightly --soak` đỏ vì **môi trường**, không vì
nhân. Task này đóng đúng nợ đó theo khuôn `t26.sh` (KT-705) / `tools/kt702-parity-seed.sh`.

## 2. Sửa gì

Chỉ `test/boot/soak.sh` (+ một chú thích `bin/lib/steps_soak.sh`):

- **Seed dựng đúng một lần** (`prepare_seed_disk`, `soak.sh:148`): 4 MiB (4194304 B),
  `vifast-fsutil mkfs` + **sáu block dữ liệu** theo thứ tự cố định của `kt702`
  (`mkdir /d1`, `put /README hello77`, `put /f1 a`, `put /f2 b`, `mkdir /d1/x`, `mkdir /d2`,
  `mkdir /d2/y`) + `fsck`; neo sha256 trước lượt đo. Bộ mục này cho `used=6` — đúng dòng
  `# fs: medium=virtio-blk sectors=8192 formatted=1 used=6 total=8162` mà `product-riscv64.sh:431`
  đã ghim. **Không** vá hình học: giữ `total=8192` của `mkfs` (khác `kt702` 96 block — runner này
  cần đĩa 4 MiB như `--disk` cũ).
- **Mỗi boot đo một bản sao** (`soak_boot_disk_make`, `soak.sh:174`):
  `cp seed → $RUNDIR/disk-<i>.raw`, QEMU mở
  `-drive file=…,if=none,id=d0,format=raw,snapshot=on` + `virtio-blk-pci`; xoá sau boot. Seed
  **không** bao giờ được QEMU mở (kể cả rev-gate chỉ mở seed bằng `snapshot=on`, rồi đóng).
  Ba luồng vẫn không tranh khoá ghi (bài học KT-273).
- **Bằng chứng seed không đổi**: hook `soak_disk_seed_check` (`soak.sh:188`) chạy qua
  `SOAK_EXTRA_CHECK` của `soak_common_finish` — **trước** cả nhánh SMOKE nên fail-closed. In
  `# disk_seed_sha256=<sha> unchanged=1`; nếu khác in `unchanged=0 after=<sha>` + `SEED-DIRTY` và
  trả 1 (phép đo KHÔNG hợp lệ).
- `vifast-fsutil` tìm theo `SOAK_FSUTIL` (thắng) hoặc `${CARGO_TARGET_DIR:-$V2_ROOT/target}/release`,
  thiếu thì build **đúng** `CARGO_TARGET_DIR` hiện hành (`ensure_fsutil`, `soak.sh:127`) — cùng
  khuôn `t26.sh`/`product-riscv64.sh`, "đường kiểm == đường dựng".
- `QEMU_ARGS` không còn nhúng đĩa; đĩa của từng boot do `soak_boot_disk_make` thêm. Tham số QEMU
  khác, `N`/`LANES` mặc định, `TIMEOUT_DS`, `P_NUM/P_DEN`, điều kiện marker và chuỗi lý do
  `no-virtio-blk-fs` **giữ nguyên**.

## 3. Seed tất định

Hai lần dựng độc lập cùng bộ lệnh cho **cùng** sha256:

```
47dada6225d9ab777d97213cb05adb4fab782556537c51dc25f086bf4e2061b3
```

Hình học đọc từ chính superblock/bitmap của seed: `blocks=8192 total=8192 data_total=8162 used=6`
(khớp `ls /` = `README d1 d2 f1 f2`, `/README` 7 B `hello77`). Seed của lượt đo:
`agent/JOURNAL/kt716-soak-seed/boots/kt716-seed.img` (đã xoá sau khi ghi sha vào log; sha nằm
trong `run.log` và `seed-mkfs.log` không có nội dung lỗi).

## 4. Lượt đo (một phiên QEMU)

```
CARGO_TARGET_DIR=/private/tmp/kt716-target \
KT_LOGDIR=$PWD/agent/JOURNAL/kt716-soak-seed/boots \
  bash test/boot/soak.sh \
    --image /private/tmp/kt716-target/riscv64gc-unknown-none-elf/release/vifast-kbin-riscv64 \
    --features product-shell,product-fs --disk --smoke 20 1
```

- Ảnh: `# build: algo=kt134-v6 inputs=a56be22d0e1a4231 dirty=0`, sha256
  `2e7ad4f2e8ba66c2f28c4c1877cd1adc4521d72cb5680470f787799d9969d519`, BUILD_ID
  `e8f088fd1cf8042a` (text=203376). Rev-gate `ACCEPT inputs=a56be22d0e1a4231 head_rev=66bdb061c8e4`.
- Kết quả: `# soak: xong wall=19s (1 boot/s); ok=20 fail=0 tổng=20/20`;
  `# soak: 20/20 lỗi=0`; **0** boot đỏ; `qemu_own=0 qemu_foreign=0 verdict=OK` (infra trước/sau).
- **20/20** log boot có đúng
  `# fs: probe block1_magic=56463034 formatted=1` (magic `VF04` = 0x56 0x46 0x30 0x34) và
  `# fs: medium=virtio-blk sectors=8192 formatted=1 used=6 total=8162`; **0** log có
  `no-virtio-blk-fs`; **0** dòng `PANIC`.
- **Seed**: `# disk_seed_sha256=47dada…061b3 unchanged=1`; không còn tệp `disk-<i>.raw` sau lượt
  (20 bản sao đã xoá). Log: `agent/JOURNAL/kt716-soak-seed/run.log`,
  `boots/session-20261212-022122-35014/boot-<i>.log`, `results.txt` (bản sao của thư mục
  `run-*` do `.gitignore:29` bỏ qua `agent/JOURNAL/**/run-*/`; bản gốc giữ tại chỗ, không stage).
- Smoke **luôn exit 1** theo hợp đồng cũ (`--smoke` không phải bằng chứng cổng K3); đây là lý do
  mã thoát của lệnh là 1 dù 20/20 xanh.

## 5. Ca âm (không nới)

`soak.sh` **không** có `--selftest`/`--check-log` (nợ KT-714 #3 vẫn còn) nên ca âm chứng minh
bằng **đúng biểu thức** của `boot_one_shell` trên log thật:

- `agent/JOURNAL/kt716-soak-seed/marker-check.log`: log thật → KHỚP; **bỏ** dòng
  `# fs: medium=virtio-blk ` khỏi chính log đó → KHÔNG-KHỚP (boot sẽ ĐỎ `no-virtio-blk-fs`);
  log đĩa chưa seed của KT-714 (`formatted=0`, `u-mode_exit=95`) → KHÔNG-KHỚP. Tổng hợp:
  `20/20` log có `formatted=1 used=6 total=8162`, `0` log thiếu marker.
- `agent/JOURNAL/kt716-soak-seed/seed-check.log`: chạy **chính hàm** `soak_disk_seed_check`:
  seed thật → `unchanged=1` rc=0; bản sao bị ghi một byte → `unchanged=0` + `SEED-DIRTY` rc=1.
- `t26.sh` (g5) và `product-riscv64.sh` (`fs-medium-sai`) đã có ca âm cùng lớp; **không sửa**
  (ngoài phạm vi, marker/đĩa của chúng không đổi).

## 6. Chứng minh gì / không chứng minh gì

**Chứng minh**: với seed `mkfs` + sáu block, mỗi boot đo FS U-mode mount **đĩa thật**
(`medium=virtio-blk formatted=1 used=6`), không PANIC, halt sạch; seed không bị ghi bẩn; thiếu
dòng marker hoặc seed đổi đều **ĐỎ** (fail-closed); N/ngưỡng/thời gian không đổi.

**Không chứng minh**: (a) 1.000 boot/3 luồng của profile `virtio-blk` nightly — chỉ chạy 20 boot
theo chỉ đạo, không đủ điều kiện nghiệm thu; (b) bền qua reboot/cắt điện (thuộc persist/C8, không
phải soak); (c) ca âm tự động trong chính `soak.sh` (không có chế độ tự kiểm; nếu muốn nối cổng
phải theo khuôn `check-selftest-wiring.py`); (d) hành vi khi `vifast-fsutil` host không build được
— `ensure_fsutil` fail-closed `die` (exit 2), chưa có ca âm riêng.

## 7. Nợ / việc tiếp

1. Chạy `v2 nightly --soak --profile virtio-blk` với N đầy (1.000 × 3 luồng) ở khung Cao điểm —
   task này **không** chạy theo chỉ đạo "cấm soak dài".
2. `test/boot/shell-edge.sh:2642` vẫn đòi marker chết `# product fs: medium=` trên ảnh (nợ
   KT-714 #2, ngoài phạm vi).
3. `soak.sh` chưa có `--selftest`/`--check-log`; ca âm marker/seed hiện chứng minh thủ công.
4. Seed giờ phụ thuộc `vifast-fsutil` host; `SOAK_FSUTIL` cho phép ghim bản dựng nếu cần tái lập.
