<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# KT-698 — persist bảy pha thành bước T2 thường trực (C8)

**Trạng thái**: DONE phần mã + T1; chờ Lead commit và chạy T2 đầy đủ. Nhánh
`task/kt698-persist-gate`, base `ea406c64`; đã `git add -A`, chưa commit.
**Chi tiết và số đo**: [`agent/JOURNAL/kt698-persist-gate.md`](../JOURNAL/kt698-persist-gate.md).

- Thêm **một** bước T2 chạy `test/boot/persist-umode.sh` với `--phases` bảy pha: tám boot QEMU
  trên một ảnh đĩa, kiểm host độc lập sau mỗi boot. Bước nằm ở làn `sau` — làn đuôi tuần tự, chạy
  một mình, giữ nguyên cơ chế độc quyền có sẵn của cổng (không thêm khoá mới).
- `GATE_FAST_EXTRA_EXPECTED` tăng một; `T2_ONLY_STEPS_EXPECTED` tăng một;
  `CHECK_STEPS_EXPECTED` giữ nguyên. Không thêm bước vào `check`, không retry, không bỏ qua khi
  thiếu QEMU hay khoá máy đo.
- `gate --dev` **PASS**: đăng ký đủ số bước kỳ vọng, bỏ đúng số bước chỉ T2, bước mới in `BỎ QUA`
  như thiết kế.
- Chạy trực tiếp runner bảy pha: **PASS** toàn bộ TAP, tám PID QEMU khác nhau, host `get`/`fsck`
  khớp từng byte. Thời gian bước mới khoảng năm mươi giây; T2 mới kỳ vọng khoảng hai mươi lăm
  phút. T1 mất hơn nửa giờ vì worktree chưa có cache `target/` — không phải đỏ, không sửa ngoài
  phạm vi.
- **Nợ**: chưa chạy T2 đầy đủ; runner luôn rebuild ảnh `product-all` (không tái dùng bản ấm của
  bước `--crash` trước đó); T1 cold-cache lâu.
