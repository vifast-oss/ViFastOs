# `KT-441` — mở `MAX_ELF_BYTES` lên sáu mươi ba KiB

**Trạng thái**: DONE (ứng viên `dd8c5e80`).

## Đã làm

- `MAX_ELF_BYTES` từ bốn mươi lên **sáu mươi ba** KiB; `shell::MAX_RUN_BYTES` công bố sáu mươi tư KiB.
- Thêm dò reply sớm sau `EXEC_BEGIN` để shell không chuyển cả tệp khi kernel từ chối.
- `.data+.bss` kernel **tăng hai mươi ba KiB** (đo: tám mươi lăm nghìn không trăm sáu mươi tư lên một
  trăm lẻ tám nghìn sáu trăm mười sáu, vẫn dưới ngân sách hai trăm sáu mươi hai nghìn một trăm bốn
  mươi tư). Không nới `MAX_MAPPINGS`.

## Bằng chứng

```text scope=kt441-2026-12-06/exec-budget.log
ok 26 - exec-budget.sh: ảnh exec lớn hơn trần cũ chạy, vượt trần báo NotEnoughMemory, rollback giữ ảnh cũ, tệp 56 KiB chạy, tệp 64 KiB báo TooLarge
```

## Ghi chú

Trần mapping hai mươi tư ô **không** phải nút thắt ở năm mươi sáu KiB (ảnh chỉ dùng mười lăm trang);
nút thắt là trần tệp. Tệp sáu mươi tư KiB bị kernel từ chối `TooLarge` có tên, ảnh cũ nguyên vẹn.
