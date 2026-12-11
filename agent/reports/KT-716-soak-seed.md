<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# KT-716 — seed đĩa cho `test/boot/soak.sh --disk` (đóng nợ KT-714)

**Trạng thái**: REVIEW (stage `git add -A`, chưa commit). **Nhánh**: `task/kt716-soak-seed`.
**Chi tiết + số đo**: [`agent/JOURNAL/kt716-soak-seed.md`](../JOURNAL/kt716-soak-seed.md).

## Vì sao

`KT-714` sửa marker nhưng đĩa `--disk` vẫn do `dd` toàn số không tạo ra: `fs_qemu` đọc block đầu
thấy chưa format nên thoát `EXIT_FORMAT` **trước** khi mount, và dòng marker không bao giờ được in.
Profile `virtio-blk` của nightly vì thế đỏ vì **môi trường**, không vì nhân. Task này seed đĩa theo
khuôn `t26.sh` (KT-705) và `tools/kt702-parity-seed.sh`.

## Sửa gì

- **Seed dựng đúng một lần** trong `test/boot/soak.sh:148`: đĩa bốn MiB, `vifast-fsutil mkfs` +
  sáu block dữ liệu theo thứ tự cố định của `kt702` + `fsck`, rồi neo sha256. Bộ mục cho số block
  dữ liệu đã dùng đúng như hình học `product-riscv64.sh:431` đã ghim; **không** vá hình học (giữ
  tổng số block của `mkfs`, khác đĩa chín mươi sáu block của `kt702`).
- **Mỗi boot đo một bản sao** (`test/boot/soak.sh:174`): `cp seed → $RUNDIR/disk-<i>.raw` rồi QEMU
  mở bản sao bằng `snapshot=on`; xoá sau boot. Seed không bao giờ được QEMU mở; rev-gate dò danh
  tính chỉ mở seed bằng `snapshot=on`.
- **Bằng chứng seed không đổi** (`test/boot/soak.sh:188`, hook `SOAK_EXTRA_CHECK`): in
  `disk_seed_sha256` + `unchanged`; nếu seed khác thì in `SEED-DIRTY` và trả ĐỎ **trước** cả nhánh
  SMOKE (fail-closed).
- `vifast-fsutil` tìm theo `SOAK_FSUTIL` hoặc `${CARGO_TARGET_DIR:-$V2_ROOT/target}/release`, thiếu
  thì build đúng `CARGO_TARGET_DIR` hiện hành (`ensure_fsutil`, `test/boot/soak.sh:127`).
- Tham số QEMU khác, `N`/`LANES`, trần thời gian, `p`, điều kiện marker và lý do `no-virtio-blk-fs`
  **giữ nguyên**. Một chú thích trong `bin/lib/steps_soak.sh` ghi hành vi mới.

## Bằng chứng — một phiên QEMU, hai mươi boot

```text scope=agent/JOURNAL/kt716-soak-seed/run.log
# soak: xong wall=19s (1 boot/s); ok=20 fail=0 tổng=20/20
# soak: BUILD_ID=e8f088fd1cf8042a sha256=2e7ad4f2e8ba66c2f28c4c1877cd1adc4521d72cb5680470f787799d9969d519 git=66bdb061c8e4c44e8349680b975d58db670e273e
# soak: 20/20 lỗi=0 — 0/N chỉ là trần (QD §5.3); không retry (D2-07)
# disk_seed_sha256=47dada6225d9ab777d97213cb05adb4fab782556537c51dc25f086bf4e2061b3 unchanged=1
# soak: SMOKE N=20 < 1000 — KHÔNG phải bằng chứng cổng K3
```

Mỗi boot có dòng FS thật sau `Fs::initialize()` thành công (mọi boot giống nhau):

```text scope=agent/JOURNAL/kt716-soak-seed/boots/session-20261212-022122-35014/boot-1.log
# fs: probe block1_magic=56463034 formatted=1
# fs: mount begin
# fs: medium=virtio-blk sectors=8192 formatted=1 used=6 total=8162
```

Seed tất định: hai lần dựng độc lập cùng bộ lệnh cho cùng sha256 (sha trong `run.log` và
`seed-check.log`), hình học đọc từ superblock/bitmap khớp bộ mục seed. Không còn tệp
`disk-<i>.raw` sau lượt đo; QEMU lạ/mồ côi bằng không và hạ tầng hợp lệ trước và sau.

## Ca âm (không nới)

`soak.sh` không có `--selftest`/`--check-log` (nợ KT-714 #3), nên ca âm chạy **đúng biểu thức**
của `boot_one_shell` trên log thật: bỏ dòng marker ⇒ boot ĐỎ; log đĩa chưa seed của KT-714 cũng ĐỎ.

```text scope=agent/JOURNAL/kt716-soak-seed/marker-check.log
duong: log boot that (agent/JOURNAL/kt716-soak-seed/boots/session-20261212-022122-35014/boot-1.log) -> KHOP (boot XANH)
am: bo dong medium khoi log that -> KHONG-KHOP (DO dung, fail-closed)
am: log dia chua seed (KT-714, formatted=0) -> KHONG-KHOP (DO dung)
```

Chạy **chính hàm** `soak_disk_seed_check`: seed thật xanh; bản sao bị ghi một byte bị ĐỎ.

```text scope=agent/JOURNAL/kt716-soak-seed/seed-check.log
# disk_seed_sha256=47dada6225d9ab777d97213cb05adb4fab782556537c51dc25f086bf4e2061b3 unchanged=1
rc=0
# disk_seed_sha256=47dada6225d9ab777d97213cb05adb4fab782556537c51dc25f086bf4e2061b3 unchanged=0 after=cf58b6043a2bcc0bd465194b5ad7d85edfa3f9da61f969ad7411e4bae9b6986f
# soak: SEED-DIRTY seed=/tmp/kt716-seed-dirty.img before=47dada6225d9ab777d97213cb05adb4fab782556537c51dc25f086bf4e2061b3 after=cf58b6043a2bcc0bd465194b5ad7d85edfa3f9da61f969ad7411e4bae9b6986f — phép đo KHÔNG hợp lệ (KT-716)
rc=1
```

`bash -n` xanh cho `test/boot/soak.sh` và `bin/lib/steps_soak.sh`; `verify-numbers --root .` (luật
về số) xanh sau khi stage; **không** chạy T2.

## Kết luận

Với seed dựng một lần và bản sao mỗi boot, profile `virtio-blk` không còn đỏ vì đĩa chưa format:
hai mươi boot đều mount đĩa thật (đã format, đúng số block đã dùng), seed giữ nguyên sha, thiếu dòng
marker hoặc seed đổi đều ĐỎ. Không đổi `N`/ngưỡng/thời gian, không sửa `spec/`, `kernel/`, `lib/`,
`user/`.

## Nợ

- Chưa chạy `v2 nightly --soak --profile virtio-blk` với N đầy (theo chỉ đạo cấm soak dài).
- `test/boot/shell-edge.sh:2642` vẫn đòi marker chết `# product fs: medium=` (nợ KT-714 #2).
- `soak.sh` chưa có chế độ tự kiểm; ca âm marker/seed hiện chứng minh thủ công.
