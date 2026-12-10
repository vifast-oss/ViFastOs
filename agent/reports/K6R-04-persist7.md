<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# K6R-04 — persist bảy pha (C8)

**Trạng thái**: DONE phần runner + đo (Lead/Agent 0, `D2-345`, chờ T2). **Commit**: `73359aed`, merge `f791180f`.
**Chi tiết thiết kế + số TAP**: [`agent/JOURNAL/k6r04-persist7.md`](../JOURNAL/k6r04-persist7.md).

- Thêm chế độ bảy pha (`--phases`) vào `test/boot/persist-umode.sh`: chuỗi bảy pha qua đĩa thật, mỗi pha một
  tiến trình QEMU mới; sau mỗi boot kiểm host bằng `vifast-fsutil get` + fsck độc lập kernel.
- Đã chạy thật: chế độ bảy pha **PASS toàn bộ TAP**, tám boot, tám PID QEMU khác nhau; chế độ
  mặc định (không cờ) vẫn PASS, không hồi quy.
- `--red-selftest` (không QEMU) đột biến bộ bằng chứng: mọi ca âm bị từ chối có tên.
- Giới hạn trung thực: chưa nối chế độ bảy pha vào T1/T2 (cần quyết định ngân sách cổng); pha
  double-indirect tách riêng (`C5`), chưa gộp; chưa sửa dòng `C8` trong bảng bằng chứng.
- Không tuyên bố K6 ĐẠT; đây là bằng chứng cho một tiêu chí.
