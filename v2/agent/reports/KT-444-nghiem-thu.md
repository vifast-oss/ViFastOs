# `KT-444` — app `bigfile` (tệp bốn KiB) + `vishell cat` hơn năm trăm byte

**Trạng thái**: DONE (ứng viên `06d3a1c`).

## Đã làm

- Chương trình `bigfile` (Rust, `u1b-std`): ghi tệp bốn KiB theo tám lô năm trăm mười hai byte, đọc lại
  so từng byte, in digest SHA-256.
- `vishell`: builtin `cat` đọc tệp lớn theo lô; ca âm tệp thiếu trả `NotFound` **có tên** và mã thoát
  fail-closed.
- Kernel nạp `bigfile.elf` **từ đĩa FS** (`src=fs`), không nhúng ảnh.

## Bằng chứng

```text scope=kt444-2026-12-06/bigfile.log
# bigfile: write=4096 read=4096 match=1 chunks=8 sha=13d57d3ec3719f18b0826eca03fcbe022f69e5365754052725833c027694ac90 ok=1
```

```text scope=kt444-2026-12-06/main.log
ok 34 - bigfile: ghi 4 KiB (8 lô × 512 B) rồi đọc lại khớp từng byte
```

## Kiểm độc lập

Host `shasum -a 256` trên tệp lấy từ đĩa cho **cùng** digest ⇒ không tin số khách tự khai. `vishell.sh`
từ bốn mươi mốt lên **năm mươi sáu** dòng ok; `nvme.sh --fs` ba mươi mốt trên ba mươi mốt; `v2 check` PASS.
