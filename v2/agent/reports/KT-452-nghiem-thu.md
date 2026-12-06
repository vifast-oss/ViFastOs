# `KT-452` — parity x86_64 mốc 2a: ramdisk + `run <tên>` ở CPL3

**Trạng thái**: DONE (ứng viên `5fd1f6c3`).

## Đã làm

- `ramdisk.rs` cho x86_64: bảng tĩnh hai chương trình (`hello` là probe cũ, `hi` tái dùng nguồn của
  aarch64), nạp vào **cùng** VSpace của probe (không dựng VSpace thứ hai), chạy ở CPL3.
- Sau mỗi `Exit` in evidence rồi cấp lệnh kế, **quay lại `shellpath`**; hết script mới đi tiếp chuỗi
  boot (máy không halt). Tên lạ ⇒ `NoSuchProgram` **có tên**, không PANIC.
- `umode.rs` định tuyến `ramdisk` trước `elfprobe`, kiểm `cs` và `rip` nằm trong dải đã nạp.

## Bằng chứng

```text scope=kt452-2026-12-06/boot.log
# umode: ramdisk run name=hi bytes=8520 pages=3 entry=0x70800000 exit=0 puts=2 clock1=51449000 clock2=51474000 tcb=25 state=Inactive frames_left=21 ok=1
```

```text scope=kt452-2026-12-06/run-x86_64.log
ok 6 - boot 1: TAP 45/45 + 6 dòng '# exc:' + marker 1 lần + halt sạch
```

## Kiểm

`run-x86_64.sh` bốn mươi bảy trên bốn mươi bảy kiểm sạch (bốn mươi hai ca âm), `hardening-max` hai trên
hai với SMEP+SMAP thật, `soak-x86_64 --selftest` bảy mươi bảy trên bảy mươi bảy (tap-parity aarch64
ba mươi bảy, x86_64 bốn mươi lăm), `v2 check` PASS. Khung arena tăng thêm bốn frame (còn dư hai mươi mốt frame sau khi nạp hai chương trình).
