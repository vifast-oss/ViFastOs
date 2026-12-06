# `KT-445` — đo thông lượng `fs.vidl` với tệp sáu mươi tư KiB

**Trạng thái**: DONE (ứng viên `3ba351c6`).

## Đã làm

- Bin đo `bench_fs` (Rust, `u1b-std`): ghi rồi đọc sáu mươi tư KiB theo lô năm trăm mười hai byte, in
  số lô, số lượt và thời gian; runner chạy ba lần và kiểm bất biến, đồng thời host đọc lại tệp để so byte.

## Bằng chứng

```text scope=kt445-2026-12-06/run1.log
# fs bench: bytes=65536 chunks=128 ms=17373 thr_kb_s=7 ok=1
```

```text scope=kt445-2026-12-06/run1.log
# fs bench: verify bytes=65536 match=1 stat=65536 chunks_write=128 chunks_read=128 ok=1
```

## Kết quả đo

Số **chính** là số lô và số lượt: **một trăm hai mươi tám** lô mỗi chiều, **một trăm ba mươi hai** lượt,
**bất biến** qua cả chín phép đo (ba lần × hai chiều). Thời gian **không ổn định** (độ tản ba mươi sáu
phần trăm) do hậu tố I/O của host lọt vào đồng hồ ảo — runner tự đặt cờ `time_unstable`; không nới
ngưỡng nào.

## Không hồi quy

`vishell.sh` bốn mươi mốt dòng ok, `nvme.sh --fs` ba mươi mốt trên ba mươi mốt, host `u1b-std` sáu mươi
lăm ca, `v2 check` PASS. `bench-fs.sh` hai mươi chín trên hai mươi chín.
