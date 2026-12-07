# `KT-439` — ảnh không NIC vẫn có FS

**Trạng thái**: DONE (ứng viên `437aa0bb`).

## Đã làm

- Nguyên nhân đo được: ảnh không NIC dùng đủ sáu khe `Untyped` (core + ba loader + probe RAM + DEV),
  FS cần khe thứ bảy nên dựng arena thất bại rồi shell treo tới watchdog sáu trăm giây.
- Sửa: khi không NIC, cấp **một** arena RAM tám MiB **trước** probe và đặt vào cnode chia sẻ; probe
  và `fs_qemu` cùng `copy` từ đó — vẫn sáu trên sáu khe. Chuyển khối nạp `fs_qemu` sang `proc_fs_srv`
  (R1 về một nghìn bốn trăm tám mươi chín dòng).
- Đường suy giảm: in `# product fs: no arena (reason=… untypeds=N)` và boot tiếp, không PANIC.

## Bằng chứng

```text scope=kt439-2026-12-06/no-net-boot.log
# product fs: arena shared=probe untypeds=6 max=6
```

## Ghi chú

`product-riscv64.sh --negative no-net` nay **xanh** với mười tám phép kiểm trong khoảng bốn giây
(trước là bảy kiểm, hai đỏ, mười phút) — hợp đồng mới là "không NIC vẫn phải có FS"; mọi bất thường
vẫn đỏ bằng dòng **có tên**, không bao giờ bằng timeout.
