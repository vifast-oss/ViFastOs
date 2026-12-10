# K6R-04 — `test-persist` bảy pha (KT-696, tiêu chí C8)

**Trạng thái: DONE phần runner + đo QEMU; C8 đo được PASS trên nhánh `task/k6r04-persist7`.**
Không tuyên bố K6 ĐẠT — các tiêu chí khác còn nợ.

## Kết quả

- `--phases 7`: tám boot QEMU trên một ảnh đĩa, bảy pha ghi/sửa rồi đọc lại ở tiến trình sau,
  boot cuối đọc toàn bộ + ca âm "chưa từng ghi thì vắng". TAP xanh toàn bộ, exit 0.
- Mặc định (không cờ) giữ nguyên hai boot / chín TAP: PASS, exit 0 — không hồi quy.
- `--red-selftest` (không QEMU, không build): bộ bằng chứng tốt được chấp nhận; mọi đột biến
  (thiếu log, host fsck lỗi, đọc sai, mất dữ liệu cũ, ca âm bị "có", PID trùng) bị từ chối
  **có tên**; xanh.

## Thiết kế bảy pha

Tạo `p1` → tạo `p2` → ghi mở rộng `p1` → truncate `p2` → tạo `p3` → rename `p3` → xoá rồi tạo lại
`p2`; boot thứ tám đọc lại toàn bộ. Sau **mỗi** boot: fsck trong khách + `vifast-fsutil get`
(so từng byte) và `fsck` trên chính ảnh đĩa, độc lập kernel.

## Bằng chứng

- TAP và log chạy: [`k6r04-persist7.log`](../JOURNAL/k6r04-persist7.log),
  [`k6r04-persist7-default.log`](../JOURNAL/k6r04-persist7-default.log),
  [`k6r04-persist7-red-selftest.log`](../JOURNAL/k6r04-persist7-red-selftest.log).
- Chi tiết, dòng trích, giới hạn: [`k6r04-persist7.md`](../JOURNAL/k6r04-persist7.md).
- Log thô tám boot + host: [`k6r04-persist7/README.md`](../JOURNAL/k6r04-persist7/README.md).

## Chưa đạt / bàn giao

- Bảy pha phủ vòng đời ghi/đọc qua reboot; **không** có pha double-indirect vì shell U-mode chỉ
  nhận dòng ngắn — C5 vẫn tách riêng, không gộp vào C8.
- Chưa nối `--phases 7` vào bước cổng T1/T2; chưa chạy `gate --fast` trong task này.
- Chưa sửa dòng C8 của `K6-EVIDENCE-CURRENT.md` (ngoài phạm vi) — đề nghị Lead cập nhật sau duyệt.
