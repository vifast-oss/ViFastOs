# KT-712 — khảo sát N3 (chỉ đọc): có đóng được trong ≤2 h?

- N3 = T31 v1: pager nhận message lặp; đúng = mỗi `pager.fault(client,va)` giao **đúng một lần**,
  xử lý **đúng một lần** (`docs/v1/KNOWN-ISSUES.md:12`).
- Phép kiểm cũ TAP 37 + `DeliveryLedger` + 4 client bị xoá ở `8b81b4b7` (KT-422c); `35e63f22` đưa
  `ktest-pager` về 1 TAP FPU (`ktest_pager.rs:105-109`).
- Host `lib/vifast-vfs/tests/pager.rs` còn 15 test (kể cả 4 client + ca âm phát lại) nhưng đo `PagerCore`
  và đột biến `replay_on_resume` là trường harness ⇒ không đạt vế (iii) (nợ D2-136).
- Kết luận: **khả thi ≤2 h** cho test tối thiểu tầng đường message (`ipc_once_tests.rs`) với 2/3 vế;
  **không đóng được N3** — cần `KT-713` (3 h, ảnh `product-pager` + ledger + đột biến) và/hoặc A0 chấp
  nhận vế (i) lịch sử. Không khôi phục `ktest_vfs*` (1908 dòng).
