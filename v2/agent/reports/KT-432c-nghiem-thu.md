# `KT-432c` — aarch64, mốc 2a: ramdisk + `run <tên>`

**Trạng thái**: DONE mốc 2a (ứng viên `dd8c5e80`).

## Đã làm

- Bảng ramdisk tĩnh **hai** chương trình (`hello` là probe cũ, `hi` mới) nhúng trong ảnh; loader ELF thứ
  hai chạy ở EL0, in evidence rồi **quay lại pshell** (script chạy tiếp lệnh kế), hết script mới halt.
- Lệnh `run <tên>` trên pshell; tên lạ ⇒ `NoSuchProgram` **có tên**, không PANIC.
- Sửa thêm `soak-aarch64.sh` và `hardening-max.sh` (chỉ số TAP + fixture) vì `tap-parity` cưỡng chế
  `soak == run == kbin` — duyệt `D2-311`.

## Bằng chứng

```text scope=kt432c-2026-12-06/boot.log
# umode: ramdisk run name=hi bytes=8504 pages=3 entry=0x71800000 exit=0 puts=2 clock1=303994992 clock2=304116000 tcb=Inactive frames_left=28 ok=1
```

```text scope=kt432c-2026-12-06/run-aarch64.log
ok 8 - boot 1: TAP 36/36 + marker 1 lần + hash ảnh khớp ELF
```

## Đo

Arena chín mươi sáu frame: mỗi lần nạp tốn **bốn** frame (ba trang + một bảng trang), còn **hai mươi
tám** sau hai chương trình; `MAX_USER_RANGES` tám ô đã dùng hết. TCB pha core dùng lại cho cả ba lần
chạy (không cấp TCB mới).

## Chưa xong (mốc 2b)

Quay lại **shell U-mode** sau `run` cần TCB riêng + scheduler trên aarch64; nạp **lúc chạy** theo tên
cần cấp cap `VSpace` cho U-mode; dịch vụ `fs` thật cần driver `virtio-blk` cho aarch64.
