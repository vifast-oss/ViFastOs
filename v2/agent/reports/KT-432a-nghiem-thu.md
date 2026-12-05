# `KT-432a` — parity aarch64 (mốc 1): nạp ELF user + chạy EL0 + 3 syscall

**Trạng thái**: DONE (ứng viên `e87d888a`).

## Đã làm

- Probe `elfprobe` (DebugPutStr → 2× ClockRead → Exit) nhúng bằng `include_bytes!` (mốc 1, **chưa**
  nạp từ FS/đĩa); loader dùng chung `vifast-elf` + `userload::load_elf`, stack 1 trang.
- Dùng lại TCB pha core (đã `Inactive`) ⇒ **0** `MAX_TCBS` mới; **0** `unsafe` mới; 0
  `cfg(target_arch)` mới trong `vifast-core`.
- 3 ca âm ELF (magic/machine/rỗng) bị từ chối **trước** vòng map ⇒ 0 frame tiêu.

## Bằng chứng

```text scope=kt435-2026-12-05/run-aarch64.log
ok 8 - boot 1: TAP 35/35 + marker 1 lần + hash ảnh khớp ELF
```

```text scope=kt435-2026-12-05/run-aarch64.log
# umode: exec entry=0x71600000 bytes=8520 segs=2 clock=334028992 ok=1
```

## Chưa xong

Chưa có `exec` thay ảnh / FS / tiến trình riêng — thuộc `KT-432c`.
