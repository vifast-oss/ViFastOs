# KT-714 — sửa marker chết trong `test/boot/soak.sh`

**Ngày**: 2026-12-11 · **Nhánh**: `task/kt714-soak-marker` · **Base**: `3dc1ddb4` · Stage
`git add -A`, **không commit**.

**Phạm vi**: chỉ `test/boot/soak.sh` + chú thích `bin/lib/steps_soak.sh`. Không `spec/`, `kernel/`,
`lib/`, `user/`; không nới ngưỡng; không chạy soak nghìn boot; **không** chạy T2.

## Marker cũ / mới

- **Cũ**: `^# product fs: medium=virtio-blk ` — **chết**. Kernel chỉ in `# product fs: no device …`,
  `# product fs: arena …`, `# product fs: no arena …`, `# product fs: u-mode rig …`; không còn
  chuỗi `medium=` trong `kernel/` hay `lib/` (khối bằng chứng dưới).
- **Mới**: `^# fs: medium=virtio-blk ` — dòng FS thật do `fs_qemu` in **sau** `Fs::initialize()`
  thành công (`user/programs/fs_qemu.rs:1506`); đĩa chưa format hoặc mount lỗi thoát
  `EXIT_FORMAT`/`EXIT_MOUNT` **trước** đó (`fs_qemu.rs:1492`, `fs_qemu.rs:1501`), nên thiếu dòng
  này = FS U-mode **không** mount đĩa. Đây đúng marker `t26.sh:147` đã dùng từ KT-705.

## Sửa gì

- `test/boot/soak.sh:552`: đổi phép kiểm sang `^# fs: medium=virtio-blk `; giữ nguyên mọi ngưỡng
  và điều kiện khác (trần mỗi boot, `N`/`LANES` mặc định, tham số QEMU, đĩa bốn MiB
  `snapshot=on`, chuỗi lý do `no-virtio-blk-fs`, không retry).
- `test/boot/soak.sh:37` và `bin/lib/steps_soak.sh:17`: chú thích ghi marker hiện hành.
- Soak **không** có `--selftest`/`--check-log` (khác `t26.sh`); ca âm chứng minh bằng phép kiểm
  trên log thật (khối dưới).

## Kiểm ngắn

- `bash -n test/boot/soak.sh` PASS; `bash -n bin/lib/steps_soak.sh` PASS.
- Một phiên QEMU ngắn đúng trần (rev-gate một boot + mười chín boot đo), ảnh sản phẩm có sẵn,
  cùng dấu vân tay build với log KT-705:

```text scope=agent/JOURNAL/kt714-soak-marker/run.log
# soak: SMOKE N=19 < 1000 — KHÔNG phải bằng chứng cổng K3 (D2-24), luôn exit 1
# soak: xong wall=17s (1 boot/s); ok=0 fail=19 tổng=19/19
```

- Lượt đo **đỏ** `no-virtio-blk-fs` vì **đĩa chưa seed**, không phải vì marker: `soak.sh` tạo đĩa
  bằng `dd` số không và chưa seed `vifast-fsutil`, FS U-mode thoát `EXIT_FORMAT` trước mount nên
  không bao giờ in dòng `# fs: medium=` (khối dưới). Đây là lỗ hổng **có trước** KT-714; phép
  kiểm mới **đỏ đúng** (fail-closed), đúng ý đồ KT-347b.

## Bằng chứng

Phép kiểm marker trên log thật (không QEMU): dương tính, âm tính, và marker cũ.

```text scope=agent/JOURNAL/kt714-soak-marker/marker-check.log
CU  '^# product fs: medium=virtio-blk ' tren A -> KHONG-KHOP (marker da chet)
MOI '^# fs: medium=virtio-blk ' tren A -> KHOP
MOI '^# fs: medium=virtio-blk ' tren A-bo-dong -> KHONG-KHOP (dung fail-closed)
grep 'medium=' kernel/ lib/ (*.rs) -> 0 dong
```

Dòng FS thật trên ảnh hiện tại (log KT-705, đĩa đã seed) và log KT-703:

```text scope=agent/JOURNAL/kt705-n2/boots/boot-1.log
# build: algo=kt134-v6 inputs=b749dd93095618b1 dirty=0
# fs: medium=virtio-blk sectors=8192 formatted=1 used=0 total=8162
```

```text scope=agent/JOURNAL/kt703-c5/c5-double.log
# fs: medium=virtio-blk sectors=8192 formatted=1 used=607 total=8162
```

Nguyên nhân đỏ của lượt soak ngắn (đĩa chưa seed, không phải marker):

```text scope=agent/JOURNAL/kt714-soak-marker/boots/kt714-boot-1.log
# build: algo=kt134-v6 inputs=b749dd93095618b1 dirty=0
# fs: probe block1_magic=00000000 formatted=0
# fs: unformatted block1 khong phai VF04 (runner phai seed bang vifast-fsutil)
# product halt fs: u-mode_exit=95 device=1 ran=1
```

## Kết luận

Marker đã đúng và phép kiểm phân biệt được: xanh trên log FS U-mode mount thật, đỏ khi thiếu dòng
(không đĩa, đĩa chưa format, FS không mount); không retry, không nới ngưỡng. `verify-numbers`
(luật về số, `--law`) PASS; T2 không chạy theo chỉ đạo.

## Nợ

- Seed đĩa cho `soak.sh --disk` (khuôn `ensure_fsutil`/`prepare_seed_disk` của `t26.sh`); nếu
  không, profile `virtio-blk` của nightly **vẫn đỏ** dù marker đã đúng.
- `test/boot/shell-edge.sh:2642` còn đòi marker chết `# product fs: medium=` trên ảnh ⇒ chế độ
  `--image` không chạy được (cùng lớp lỗi, ngoài phạm vi KT-714).
- Soak không có chế độ tự kiểm ⇒ ca âm hiện chứng minh thủ công, chưa nối cổng.
