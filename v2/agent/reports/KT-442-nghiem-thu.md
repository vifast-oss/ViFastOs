# `KT-442` — `u1b-std` đọc/ghi tệp lớn hơn năm trăm mười hai byte

**Trạng thái**: DONE (ứng viên `dd8c5e80`).

## Đã làm

- `Fs::read`/`Fs::write` chia **lô năm trăm mười hai byte** theo `off` tăng dần (một message mỗi lô);
  `File::read/write`, `read_at/write_at`, `write_file` dùng chung đường. `MAX_IO` **giữ nguyên** —
  không đổi `fs.vidl`/ABI.
- Quy ước lỗi ghi rõ: **read** lỗi giữa đường trả số byte đã đọc; **write** lỗi trả `Err` ngay.

## Bằng chứng

```text scope=kt442-2026-12-06/u1b.log
# u1b: file big write=4096 read=4096 match=1 chunks=8
```

## Kiểm

Host **sáu mươi ba** ca (mock đếm message: bốn KiB ⇒ tám message, offset tăng đúng, lô cuối ngắn,
buffer rỗng ⇒ không message); QEMU `vishell.sh` bốn mươi mốt dòng ok; `nvme.sh --fs` ba mươi mốt.
