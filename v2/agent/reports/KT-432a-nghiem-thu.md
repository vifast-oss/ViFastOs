# `KT-432a` — parity aarch64, mốc đầu: nạp ELF người dùng + chạy EL0 + ba syscall

**Trạng thái**: DONE (ứng viên `e87d888a`).

## Đã làm

- Probe `elfprobe` (DebugPutStr → ClockRead hai lần → Exit) nhúng bằng `include_bytes!` (mốc đầu,
  **chưa** nạp từ FS/đĩa); loader dùng chung `vifast-elf` + `userload::load_elf`, stack một trang.
- Dùng lại TCB pha core (đã `Inactive`) ⇒ không thêm `MAX_TCBS`; không `unsafe` mới; không
  `cfg(target_arch)` mới trong `vifast-core`.
- Ba ca âm ELF (magic/sai machine/rỗng) bị từ chối **trước** vòng map ⇒ không tiêu frame.

## Bằng chứng

```text scope=kt435-2026-12-05/run-aarch64.log
ok 8 - boot 1: TAP 35/35 + marker 1 lần + hash ảnh khớp ELF
```

```text scope=kt435-2026-12-05/run-aarch64.log
# ca âm: 22/22 ĐỎ đúng như phải
```

## Chưa xong

Chưa có `exec` thay ảnh / FS / tiến trình riêng — thuộc `KT-432c`.
