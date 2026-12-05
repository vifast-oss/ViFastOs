# `KT-435` — terminal đồ hoạ trên GPU

**Trạng thái**: DONE (ứng viên `e87d888a`); phần "phím → pixel trong **một** tiến trình" mở `KT-435b`.

## Đã làm

- `gpusrv/src/term.rs`: lưới tám mươi cột × hai mươi bốn dòng, ô tám × tám, scrollback một trăm sáu mươi dòng (đo: hai trăm
  năm mươi sáu dòng tràn stack U-mode), API `write`/`puts`/`putc` + `line(back)` + `ink_pixels()`/`render()` cùng nguồn font
  `FONT_8X8`; phím virtio → `term.vidl` → `term.get`.
- `gpu.sh` ca thêm vẽ màn hình ba chục dòng, `term_ppm.py` chấm **toàn bộ** pixel: số pixel chữ
  phải bằng mô hình.

## Bằng chứng

```text scope=kt435-2026-12-05/gpu.log
ok 2 - gpu.sh: terminal đồ hoạ 80×24 vẽ bằng glyph 8×8 (PPM có chữ, số pixel khớp mô hình)
```

```text scope=kt435-2026-12-05/term.log
# term: screen cols=80 rows=24 lines=30 scrollback=30 capacity=160 scrolls=6 chars=752 wraps=0 ink=7786 model=7786 sha=2afdafe3593859bd kbd=0x1052 ok=1
```

```text scope=kt435-2026-12-05/input.log
ok 1 - input.sh: virtio-keyboard chạy ở U-mode, phím 'a' thật từ sendkey + ca âm vắng thiết bị
```

## Chưa xong

Con trỏ nhấp nháy (U-mode không có cap timer — `D2-275` Q5#2) ⇒ gạch chân tĩnh.
