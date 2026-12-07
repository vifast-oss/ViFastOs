# `KT-446` — xả R1 cho `proc_rt.rs` bằng cách tách `proc_boot.rs`

**Trạng thái**: DONE (ứng viên `51bb142e`).

## Đã làm

- Tách toàn bộ phần **khởi tạo**: hằng/static chỉ dùng lúc boot, sáu ảnh ELF nhúng, arena, dựng rig
  thiết bị, bảng tác vụ — sang `proc_boot.rs`; `proc_rt.rs` còn vòng U-mode và chính sách.
- Chỉ di chuyển mã: **không** đổi thứ tự khởi tạo, **không** đổi một dòng evidence nào, `unsafe` và
  `unwrap` không tăng (vẫn không có).
- `main.rs` khai báo `mod` ở **cuối tệp** để ảnh không bật feature giữ nguyên vị trí panic.

## Bằng chứng

```text scope=kt446-2026-12-06/nvme.log
# nvme: log=boot.log elf=24928B checks=31 fails=0
```

```text scope=kt446-2026-12-06/vishell.log
ok 56 - vishell.sh: vishell + u1b-demo + bigfile chạy thật trên ảnh product-all (7 boot, ca âm)
```

## Số đo

`proc_rt.rs` từ một nghìn bốn trăm tám mươi chín dòng xuống **tám trăm sáu mươi tám**; `proc_boot.rs`
mới **bảy trăm bảy mươi bốn** — cả hai dưới trần chín trăm của task. Mười một tổ hợp feature build sạch, tập cảnh báo trùng khớp bản nền.
