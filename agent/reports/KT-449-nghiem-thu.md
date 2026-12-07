# `KT-449` — ảnh `product-general` chạy nhiều dịch vụ đồng thời

**Trạng thái**: DONE (ứng viên `198124ad` + hạ tầng cổng `b704ddc0`); đóng Đợt cuối của Giai đoạn bốn.

## Đã làm

- Thêm feature `profile-general` cho `plat-riscv64`/`kbin-riscv64`: đặt `Machine<UntypedStore>` trong
  vùng NOLOAD `.corespace`; ảnh mặc định (`ViFastOs-Mission`, `StaticStore`) **không đổi byte nào**.
- Feature `product-general` = `product-all` + `profile-general`: `netsrv` chạy **daemon** (không
  `unregister`, không thoát) nên nó sống **đồng thời** với `namesrv`, `fs_qemu`, `vishell`, `bigfile`.
- Tham số hoá `syscall`/`invoke` của core theo `Machine<S, O>` để U-mode chạy được trên **cả hai** mô
  hình; `StaticStore` **không nới**.
- Runner mới `v2/test/boot/product-general.sh`: ca dương + **hai ca âm** (không NIC, sai thứ tự) và
  **đã nối vào T2** (`b704ddc0`, theo `D2-318`/`D2-319`).
- Sửa hai hồi quy sau hợp nhất (`198124ad`): khai báo `CORE_PIN_BYTES` mặc định **trước** để spec đọc
  đúng; nâng arena `aarch64` cho mốc 2c.

## Bằng chứng

Worktree sạch tại `198124ad`; lệnh `bash v2/test/boot/product-general.sh` (log trong
`JOURNAL/kt449-2026-12-06/`).

Ca dương — `netsrv` sống đồng thời, `namesrv` giữ tên `net`, đỉnh mapping vượt trần mô hình Mission:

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
```

```text scope=kt449-2026-12-06/positive.runner.log
# product-general: checks=12 fails=0 logdir=/Users/mps/dvchd/ViFastOs/v2/agent/JOURNAL/kt449-2026-12-06
```

Ca âm (chạy **cùng** runner, mặc định không cờ):

```text scope=kt449-2026-12-06/none.log
# product net: no device (chạy tiếp không mạng)
```

```text scope=kt449-2026-12-06/none.log
# product halt net: u-mode_exit=-1 device=0 ran=0
```

```text scope=kt449-2026-12-06/none.log
# general: model=machine_untyped bytes=635088 mappings_peak=47 untypeds=6 ok=0
```

```text scope=kt449-2026-12-06/none.runner.log
ok 1 - âm không NIC: không có '# ns: lookup name=net ok=1' (không đăng ký)
```

Ca âm thứ tự (`--negative order-selftest`, không mở QEMU — chứng minh phép kiểm thứ tự **có răng**):

```text scope=kt449-2026-12-06/order-broken.log
# ns: lookup name=net ok=1
```

```text scope=kt449-2026-12-06/order.runner.log
ok 1 - âm thứ tự: dời ns lên trước vishell/bigfile ⇒ ĐỎ đúng lý do thứ tự
```

## Cổng

T2 trên `b704ddc0` (worktree sạch; hai bước mới `product-general`/`iommu-user` đã nối theo `D2-318`):

```text scope=kt449-2026-12-06/t2.log
# gate-steps registered=86 ran=86 skipped=0 failed=0
```

```text scope=kt449-2026-12-06/t2.log
v2 gate --fast: PASS (gen-check ON từ KT-05; L1 sim 1.000 seed)
```

```text scope=kt449-2026-12-06/t2.log
ok - ktest-iommu smp=1 boot 1 (4 TAP, 1s) log /var/folders/jp/05hgrzxj65bgh355l2zs2zz80000gn/T//v2run.63kZCd/k3-ktest/ktest-iommu-smp1-1.log
```

```text scope=kt449-2026-12-06/t2.log
--- QEMU product-general nhiều dịch vụ (KT-449): OK
```

```text scope=kt449-2026-12-06/t2.log
# product-general: checks=12 fails=0 logdir=/var/folders/jp/05hgrzxj65bgh355l2zs2zz80000gn/T//v2run.63kZCd/kt449-product-general.63512
```

```text scope=kt449-2026-12-06/t2.log
# step-time QEMU product-general nhiều dịch vụ (KT-449) 54170 ms
```

Bộ nặng Mức D chạy trên cùng ứng viên (mã `68067e63`, tài liệu sau đó là `371992eb`; không đổi mã):

```text scope=nightly/nightly-20261207-060733-68067e63/summary.log
# step=l1 rc=0 wall_ms=561000 label=L1-full (hợp đồng K6: 100.000 seed × smp 1,2,4,8 = 400.000) log=step-1-l1.log
# step=miri rc=0 wall_ms=7375000 label=Miri (tập chọn KT-17/KT-23..KT-43, D2-47(a)) log=step-2-miri.log
# step=mutation rc=0 wall_ms=3526000 label=Đột biến (`v2 mutants --all`: 24 mục = selfbreak + 23 đột biến / 43 khai báo đã thay thế, §9.9) log=step-3-mutation.log
# result=PASS
```

```text scope=nightly/nightly-20261207-092246-371992eb/summary.log
# step=soak rc=0 wall_ms=159000 label=Soak riscv64 ảnh sản phẩm (N=1000 × 3 luồng) log=step-1-soak.log
# step=soak rc=0 wall_ms=641000 label=Soak aarch64 ảnh sản phẩm (N=1000 × 3 luồng) log=step-2-soak.log
# step=soak rc=0 wall_ms=897000 label=Soak x86_64 ảnh sản phẩm (N=600 × 3 luồng) log=step-3-soak.log
# step=soak rc=0 wall_ms=902000 label=Soak x86_64 -cpu max ảnh sản phẩm (N=600 × 3 luồng) log=step-4-soak.log
# step=product rc=0 wall_ms=14000 label=Ảnh sản phẩm aarch64 (boot thật + ca âm) log=step-5-product.log
# step=product rc=0 wall_ms=14000 label=Ảnh sản phẩm x86_64 (boot thật + ca âm) log=step-6-product.log
# step=product rc=0 wall_ms=19000 label=pmemsave-ring (ring đã pmemsave, ca âm) log=step-7-product.log
# result=PASS
```

Ghi chú phân loại: lượt soak đầu tiên hỏng ở `aarch64` vì harness không gửi được phím (`T-INFRA`,
không phải lỗi nhân — log `JOURNAL/nightly/nightly-20261207-091920-68067e63/`); chạy lại một lượt
trên cây sạch PASS như khối trên.

## Ghi chú cho Lead

- `sha256` ảnh Mission **đổi** (`.text`/`.rodata` tăng nhẹ) vì `syscall`/`invoke` buộc generic theo
  `Machine<S, O>`; `.corespace` và `data+bss` không đổi, `StaticStore` không nới ⇒ bằng chứng nặng cũ
  **không** tái dùng được, bộ Mức D phải chạy lại trên ứng viên mới.
- Runner `product-general.sh` **đã** nối vào T2; `iommu-user.sh` **đã** nối — khoá chống hồi quy vĩnh
  viễn theo `D2-318`.
