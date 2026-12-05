# `KT-435` — terminal đồ hoạ trên GPU

**Trạng thái**: DONE (ứng viên `e87d888a`); phần "phím → pixel trong **một** tiến trình" mở `KT-435b`.

## Đã làm

- `gpusrv/src/term.rs`: lưới 80×24 ô 8×8, scrollback **160 dòng** (đo: 256 tràn stack U-mode
  32 KiB), API `write`/`puts`/`putc` + `line(back)` + `ink_pixels()`/`render()` cùng nguồn font
  `FONT_8X8`; phím virtio → `term.vidl` → `term.get`.
- `gpu.sh` ca 3 vẽ màn hình 30 dòng, `term_ppm.py` chấm **toàn bộ** pixel: `ink` phải bằng mô hình.

## Bằng chứng

```text scope=kt435-2026-12-05/t2.log
# term-ppm: PASS checks=13 ink=7786
```

```text scope=kt435-2026-12-05/vishell.log
ok 26 - kernel: nạp /u1b-demo.elf TỪ ĐĨA FS (bytes=24928)
```

## Chưa xong

Con trỏ nhấp nháy (U-mode không có cap timer — `D2-275` Q5#2) ⇒ gạch chân tĩnh.
