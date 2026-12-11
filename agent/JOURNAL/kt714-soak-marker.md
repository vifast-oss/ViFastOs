# KT-714 — sửa marker chết trong `test/boot/soak.sh` (nợ từ KT-705)

**Ngày**: 2026-12-11 · **Nhánh**: `task/kt714-soak-marker` · **Worktree**: `/private/tmp/vifast-wt/1`
**Base**: `3dc1ddb4` · **Stage**: `git add -A`, **không commit**. QEMU: **một** phiên ngắn
(rev-gate một boot + mười chín boot đo); **không** chạy soak nghìn boot, **không** T2.

**Phạm vi**: `test/boot/soak.sh` + chú thích `bin/lib/steps_soak.sh`. Không sửa `spec/`, `kernel/`,
`lib/`, `user/`; không nới ngưỡng.

## 1. Vì sao

`KT-705` (sửa `t26.sh`) để lại nợ: `soak.sh` đòi mỗi boot chế độ `--disk` có dòng
`^# product fs: medium=virtio-blk ` — nhưng sau cutover FS U-mode (`KT-422c`) kernel **không còn
in** marker ấy. Kernel chỉ in `# product fs: no device …`, `# product fs: arena …`,
`# product fs: no arena …`, `# product fs: u-mode rig …`
(`kernel/vifast-kbin-riscv64/src/proc_boot.rs:444`, `:704`, `:722`, `:734`,
`proc_fs_srv.rs:424`); `grep 'medium=' kernel/ lib/ --include=*.rs` = **0 dòng**.

Dòng FS thật của ảnh hiện tại do `fs_qemu` (U-mode) in **sau khi mount thành công**:
`# fs: medium=virtio-blk sectors=…` (`user/programs/fs_qemu.rs:1506`). Trước dòng ấy, đĩa chưa
format ⇒ `exit(EXIT_FORMAT)` (`fs_qemu.rs:1492`; hằng ở `:347`) hoặc mount lỗi ⇒
`exit(EXIT_MOUNT)` (`:1501`). Vì vậy marker này chỉ xuất hiện khi FS U-mode **thực sự** mount đĩa
— mạnh hơn “có `-drive`”.

Bằng chứng “dòng FS thật” trên ảnh hiện tại (log có sẵn, không cần boot lại):

```
# agent/JOURNAL/kt705-n2/boots/boot-1.log
# fs: medium=virtio-blk sectors=8192 formatted=1 used=0 total=8162
# agent/JOURNAL/kt703-c5/c5-double.log
# fs: medium=virtio-blk sectors=8192 formatted=1 used=607 total=8162
```

Cả hai log đều **không** có `# product fs: medium=` (marker cũ) — chỉ có dòng `u-mode rig`.

## 2. Sửa gì

- `test/boot/soak.sh:552`: `^# product fs: medium=virtio-blk ` → `^# fs: medium=virtio-blk `
  (đúng marker `t26.sh:147` dùng từ KT-705). Giữ nguyên ngưỡng/điều kiện khác: trần thời gian
  mỗi boot, `N`/`LANES` mặc định, tham số QEMU, đĩa bốn MiB `snapshot=on`, chuỗi lý do
  `no-virtio-blk-fs`.
- `test/boot/soak.sh:37` và `bin/lib/steps_soak.sh:17`: chú thích nay ghi marker hiện hành.
- Soak **không** có `--selftest`/`--check-log` (khác `t26.sh`), nên ca âm được chứng minh bằng
  phép kiểm trên log thật (§3) chứ không phải bằng một chế độ tự kiểm của chính script.

## 3. Kiểm ngắn (không chạy nghìn boot)

- `bash -n test/boot/soak.sh` PASS; `bash -n bin/lib/steps_soak.sh` PASS.
- Phép kiểm marker trên log thật (`agent/JOURNAL/kt714-soak-marker/marker-check.log`):
  - marker **cũ** trên log thật → **KHÔNG khớp** (đã chết);
  - marker **mới** trên log thật (KT-705, KT-703) → **khớp**;
  - marker mới trên bản sao **đã xoá** dòng → **KHÔNG khớp** (đỏ đúng, fail-closed);
  - `grep 'medium=' kernel/ lib/` → 0 dòng.
- Một phiên QEMU ngắn (đúng trần “một phiên, tối đa hai mươi boot”): rev-gate một boot + mười
  chín boot đo, ảnh sản phẩm có sẵn, cùng dấu vân tay `algo=kt134-v6 inputs=b749dd93095618b1
  dirty=0`:

  ```
  KT_LOGDIR=$PWD/agent/JOURNAL/kt714-soak-marker/boots \
    bash test/boot/soak.sh \
      --image /Users/mps/dvchd/ViFastOs/target-task/slot-2/riscv64gc-unknown-none-elf/release/vifast-kbin-riscv64 \
      --features product-shell,product-fs --disk --smoke 19 1
  ```

  Kết quả: `# soak: xong wall=17s …; ok=0 fail=19 tổng=19/19`; cả mười chín boot đỏ
  `no-virtio-blk-fs`, nhưng **không** phải vì marker: log boot có
  `# fs: probe block1_magic=00000000 formatted=0` +
  `# fs: unformatted block1 khong phai VF04 (runner phai seed bang vifast-fsutil)` +
  `# product halt fs: u-mode_exit=95 device=1 ran=1`. FS U-mode thoát `EXIT_FORMAT` **trước**
  mount nên dòng `# fs: medium=` không bao giờ được in.
- Nguyên nhân: `soak.sh` tạo đĩa bằng `dd` toàn số không và **không seed** `vifast-fsutil`,
  trong khi `t26.sh` (KT-705) đã seed; đây là lỗ hổng **có trước** `KT-714`. Phép kiểm mới **đỏ
  đúng** cho môi trường chưa seed (fail-closed), đúng ý đồ KT-347b.

## 4. Chứng minh gì / không chứng minh gì

- **Chứng minh**: marker cũ đã chết; marker mới là dòng FS thật; phép kiểm phân biệt được (xanh
  khi FS mount thật, đỏ khi thiếu dòng) và không retry, không nới ngưỡng.
- **Không** chứng minh profile `virtio-blk` xanh: đĩa soak chưa seed nên FS không mount — xem nợ.
- **Không** chạy soak nghìn boot (theo chỉ đạo) và **không** chạy T2.

## 5. Nợ

1. `soak.sh` chế độ `--disk` phải **seed** đĩa (`vifast-fsutil mkfs`, khuôn `t26.sh`:
   `ensure_fsutil`/`prepare_seed_disk`). Nếu không, profile `virtio-blk` của nightly **vẫn đỏ**
   dù marker đã đúng. Đề xuất task kế, không nới ngưỡng.
2. `test/boot/shell-edge.sh:2642` còn đòi marker chết `# product fs: medium=` **trên ảnh** ⇒ chế
   độ `--image` không chạy được. Cùng lớp lỗi, ngoài phạm vi `KT-714`.
3. Soak không có `--selftest`/`--check-log`; ca âm hiện chứng minh thủ công. Muốn nối cổng phải
   theo khuôn `check-selftest-wiring.py` (mọi script tự kiểm phải có cổng gọi).
