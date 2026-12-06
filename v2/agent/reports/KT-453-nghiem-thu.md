# `KT-453` — parity `aarch64` mốc 2c: hai tiến trình EL0 độc lập nói IPC

**Trạng thái**: DONE (ứng viên `e0986eca`).

## Đã làm

- Hai tiến trình EL0 **độc lập**: mỗi bên VSpace riêng (gốc bảng trang riêng, `ASID` riêng), CSpace
  riêng, TCB riêng; kernel **đổi `TTBR0`/`ASID` thật** giữa hai bên (đọc lại từ thanh ghi).
- IPC thật qua `Endpoint` của core: client `Call` chặn, server `Recv` rồi `Reply`; client nhận đúng giá
  trị server tính, kiểm bằng **hai nguồn độc lập** (vùng nhận và mã thoát).
- Giải phóng dải VA của ảnh cũ khi `run` xong (ba dải) để tái dùng ngân sách `MAX_USER_RANGES`.
- Hai khối asm mới nằm trong crate `vifast-plat-aarch64` (crate đã có sẵn toàn bộ asm và nằm trong danh
  sách đóng `D2-17`); crate ảnh vẫn **không** có `unsafe` nào.

## Bằng chứng

```text scope=kt453-2026-12-06/boot.log
# umode: ipc procs=2 asid_a=1 asid_b=2 ttbr0_a=0x10000401b5000 ttbr0_b=0x20000401e6000 ttbr0_diff=1 same_va=0x71a00000 pa_a=0x401ee000 pa_b=0x401ea000 pa_diff=1 cs_a=68 cs_b=69 cs_distinct=1 tcb_a=64 tcb_b=65 neg=1 unbound=1 recv=1 puts_a=1 puts_b=1 ranges_freed=3 ranges_used=6 ranges_max=8 req=42 call=ok reply=43 exit_a=43 exit_b=0 switch=3 ok=1
```

```text scope=kt453-2026-12-06/run-aarch64.log
# 38/38 kiểm sạch (boot=1, tests=38)
```

## Ca âm

`InvalidCapability` cho cap sai ô; `BlockedOnSend` cho `Endpoint` chưa bind — đều **có tên**, không PANIC.

## Cổng

`run-aarch64.sh` ba mươi tám trên ba mươi tám (hai mươi tám ca âm đỏ đúng như phải); `soak-aarch64
--selftest` PASS với `tap-parity` (aarch64 ba mươi tám, x86_64 bốn mươi lăm); `hardening-max --selftest`
hai mươi sáu trên hai mươi sáu; plat aarch64 bốn mươi bảy ca; clippy và fmt sạch.

## Nợ ghi nhận

Ngân sách frame gần cạn sau mốc này (còn hai frame) vì `bootmem::free_frame` là no-op; cần cài giải
phóng thật hoặc tăng `BOOT_FRAMES` ở task sau. `VSpace::create` luôn cấp cả gốc bảng nửa cao (một frame
không dùng cho tiến trình chỉ dùng nửa thấp).
