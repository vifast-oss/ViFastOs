# `KT-435b` — một tiến trình "phím → pixel"

**Trạng thái**: DONE (ứng viên `ee982637`).

## Đã làm

- Feature mới `product-gpu-input` dựng **một** rig U-mode mở **cả** virtio-gpu **lẫn** virtio-keyboard
  (BAR GPU `0x40000000`, BAR phím `0x40200000`), DMA bàn phím bốn KiB `Retype` từ `Untyped` RAM.
- `spec/abi.toml` **không đổi**; `Untyped` vẫn đủ sáu; không nới `MAX_*`.

## Bằng chứng

```text scope=kt435b-2026-12-05/gpu.log
ok 3 - gpu.sh: ảnh gộp product-gpu-input — phím 'a' thành pixel trong MỘT tiến trình (PPM đúng glyph ở ô 23,7)
```

```text scope=kt435b-2026-12-05/gpukey.log
# term: key a code=30 ascii=0x61 ink_before=7786 ink_after=7806 sha_before=2afdafe3593859bd sha_after=5659a5f73fda9345 chars_before=752 chars_after=753 rounds=1 events=1 key_downs=1 errors=0 fed=1 get=0x100 bytes=1 ok=1
```

## Ghi chú

`proc_rt.rs` chạm trần R1 (một nghìn bốn trăm chín mươi chín trên một nghìn năm trăm dòng) ⇒ lần thêm mã tiếp theo phải tách sang `proc_gpu.rs` trước.
