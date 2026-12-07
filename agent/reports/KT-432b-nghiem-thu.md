# `KT-432b` — parity x86_64, mốc đầu: nạp ELF người dùng + chạy CPL3 + ba syscall

**Trạng thái**: DONE (ứng viên `ee982637`).

## Đã làm

- Cùng nguồn probe `elfprobe` như aarch64; loader dùng lại `vifast_plat_x86_64::userload`
  (không parser thứ hai), VSpace riêng + một trang stack, `iretq` xuống CPL3.
- Ba syscall `DebugPutStr`/`ClockRead`/`Exit` qua **đúng** cửa `int 0x80` sẵn có, không thêm cửa thứ hai.
- Ba ca âm ELF (magic/sai machine/rỗng) bị từ chối trước vòng map.
- `BOOT_ARENA_FRAMES` tăng từ sáu mươi tư lên tám mươi vì dãy **đo được** đã đầy sau PCI/W^X/TLB
  (duyệt `D2-300`); `.data+.bss` sản phẩm không đổi.

## Bằng chứng

```text scope=kt432b-2026-12-05/run-x86_64.log
ok 6 - boot 1: TAP 44/44 + 6 dòng '# exc:' + marker 1 lần + halt sạch
```

## Chưa xong

Chưa có `exec` thay ảnh / FS / tiến trình riêng — thuộc `KT-432c`.
