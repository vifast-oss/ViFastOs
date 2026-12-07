# `KT-449` — ảnh `product-general` chạy nhiều dịch vụ đồng thời

**Trạng thái**: DONE (ứng viên `198124ad` + hạ tầng cổng `b704ddc0`); đóng `D2-314` Đợt 3 Slot 1.

## Đã làm

- Thêm feature `profile-general` cho `plat-riscv64`/`kbin-riscv64`: đặt `Machine<UntypedStore>` trong
  vùng NOLOAD `.corespace`; ảnh mặc định (`ViFastOs-Mission`, `StaticStore` `181.424 B`) **0 byte đổi**.
- Feature `product-general` = `product-all` + `profile-general`: `netsrv` chạy **daemon** (không
  `unregister`, không thoát) nên nó sống **đồng thời** với `namesrv`, `fs_qemu`, `vishell`, `bigfile`.
- Tham số hoá `syscall`/`invoke` của core theo `Machine<S, O>` để U-mode chạy được trên **cả hai** mô
  hình; `StaticStore` **không nới** (`PARTS=32`, `scalars=311`, `padding=1`).
- Runner mới `v2/test/boot/product-general.sh`: ca dương + **hai ca âm** (không NIC, sai thứ tự) và
  **đã nối vào T2** (`b704ddc0`, bước 91) theo `D2-318`/`D2-319`.
- Sửa hai hồi quy sau hợp nhất (`198124ad`): khai báo `CORE_PIN_BYTES` mặc định **trước** để spec đọc
  đúng; nâng arena `aarch64` `96 → 128` frame cho mốc 2c.

## Bằng chứng

Worktree sạch tại `198124ad`; lệnh `bash v2/test/boot/product-general.sh` (log trong
`JOURNAL/kt449-2026-12-06/`):

```text scope=kt449-2026-12-06/positive.log
# net: daemon=1 keepalive=1 unregister=0 (product-general)
```

```text scope=kt449-2026-12-06/positive.log
# ns: lookup name=net ok=1
```

```text scope=kt449-2026-12-06/positive.log
# product halt net: u-mode_exit=-1 device=1 ran=1
```

```text scope=kt449-2026-12-06/positive.log
# general: model=machine_untyped bytes=635088 mappings_peak=83 untypeds=6 ok=1
```

```text scope=kt449-2026-12-06/positive.runner.log
ok 12 - budget: .corespace=643408 ≥ 635088 B (Machine<UntypedStore> NOLOAD)
# product-general: checks=12 fails=0
```

Ca âm (chạy **cùng** runner, mặc định không cờ):

```text scope=kt449-2026-12-06/none.log
# product net: no device (chạy tiếp không mạng)
```

```text scope=kt449-2026-12-06/none.log
# general: model=machine_untyped bytes=635088 mappings_peak=47 untypeds=6 ok=0
```

```text scope=kt449-2026-12-06/none.log
# product halt net: u-mode_exit=-1 device=0 ran=0
```

```text scope=kt449-2026-12-06/none.runner.log
ok 1 - âm không NIC: không có '# ns: lookup name=net ok=1' (không đăng ký)
ok 2 - âm không NIC: boot kết thúc sạch, ok=0, không treo
```

Ca âm thứ tự (`--negative order-selftest`, 0 QEMU — chứng minh phép kiểm **có răng**):

```text scope=kt449-2026-12-06/order-broken.log
# ns: lookup name=net ok=1
```

```text scope=kt449-2026-12-06/order.runner.log
ok 1 - âm thứ tự: dời ns lên trước vishell/bigfile ⇒ ĐỎ đúng lý do thứ tự
```

## Đo

- `# general: … bytes=635088 mappings_peak=83 …` — đỉnh mapping **83 > 64** (`MAX_MAPPINGS` của mô
  hình Mission) nên chỉ mô hình General chạy được cảnh này; `.corespace=643408` ≥ `635088 B`.
- `StaticStore` của ảnh Mission **không đổi** (`181.424 B`); `product-riscv64.sh` (Mission) 75/75
  **không hồi quy** (bước 88 của T2, log cổng).

## Cổng

T2 trên `b704ddc0` (worktree sạch, 86 bước — gồm bước 91 `product-general` + bước 92 `iommu-user`
mới nối theo `D2-318`):

```text scope=kt449-2026-12-06/t2.log
# gate-steps registered=86 ran=86 skipped=0 failed=0
v2 gate --fast: PASS (gen-check ON từ KT-05; L1 sim 1.000 seed)
```

```text scope=kt449-2026-12-06/t2.log
ok - ktest-iommu smp=1 boot 1 (4 TAP, 1s) log /var/folders/jp/05hgrzxj65bgh355l2zs2zz80000gn/T//v2run.63kZCd/k3-ktest/ktest-iommu-smp1-1.log
# ktest-iommu 1    1     4/4       PASS     /var/folders/jp/05hgrzxj65bgh355l2zs2zz80000gn/T//v2run.63kZCd/k3-ktest/ktest-iommu-smp1-1.log
```

```text scope=kt449-2026-12-06/t2.log
# product-general: checks=12 fails=0 logdir=/var/folders/jp/05hgrzxj65bgh355l2zs2zz80000gn/T//v2run.63kZCd/kt449-product-general.63512
# step-time QEMU product-general nhiều dịch vụ (KT-449) 54170 ms
```

Bộ nặng Mức D (`mutants 41/41`, `L1-full 400k`, `Miri`, `soak 3 arch`) chạy trên **cùng** ứng viên
`b704ddc0`; số đo dán nguyên văn từ `JOURNAL/nightly/<run-id>/summary.log` sau khi lượt chạy kết thúc.

## Ghi chú cho Lead

- `sha256` ảnh Mission **đổi** (`.text`/`.rodata` tăng nhẹ) vì `syscall`/`invoke` buộc generic theo
  `Machine<S, O>`; `.corespace` và `data+bss` không đổi, `StaticStore` không nới ⇒ bằng chứng nặng cũ
  **không** tái dùng được, bộ Mức D phải chạy lại trên ứng viên mới.
- Runner `product-general.sh` **đã** nối vào T2 (bước 91); `iommu-user.sh` **đã** nối (bước 92) —
  khoá chống hồi quy vĩnh viễn theo `D2-318`.
