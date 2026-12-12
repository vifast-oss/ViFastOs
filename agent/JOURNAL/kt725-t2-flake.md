# KT-725 — T2 #27 flake `product-smp` (T-INFRA)

- **#27** (`/tmp/t2-run27.log`) `@42eddfd9`: 98 bước, đỏ **một** bước `QEMU product-smp (KT-473c)`:
  `smp4: # tlb timeouts=2 ≠ 0` (shootdowns=45 acks=131). Các bước mới `product-fault`, `C5 double`,
  `RTC + date`, `net nc TCP` đều **OK**.
- **#28** cùng commit: **PASS 98/98**, `smp4 timeouts=0`, wall 1474,5 s.
- Kết luận: **T-INFRA** (timeout IPI dưới tải máy đo), không phải hồi quy; không nới ngưỡng,
  không sửa test. Chạy lại **một lần** đúng luật §4.5 để phân loại (không phải để lấy xanh).
