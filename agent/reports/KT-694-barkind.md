<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# KT-694 — `BarKind` cho `init_for_at` / `assign_at_base`

**Trạng thái**: DONE (Lead/Agent 0, `D2-350`, chờ T2 xác nhận). **Commit**: `01be48f1`, merge `2f7f5ff5`.
**Chi tiết + số đo**: [`agent/JOURNAL/kt694-barkind.md`](../JOURNAL/kt694-barkind.md).

- `plat-common`: thêm `AssignAt { mmio32, mmio64 }`, `select_assign_at(bar_kind, …)` và
  `relocate_to_window64` — một nguồn cho việc chọn PA theo `BarKind`.
- riscv64: `bar_assign_base_kind(kind, BarKind)` là một nguồn; `init_for_at_bars(kind, AssignAt)`;
  `init_for_at` cũ giữ chữ ký (với BAR kiểu Memory64 thì dời cùng offset sang cửa sổ địa chỉ lớn);
  `assign_at_base` chọn theo `BarKind` **và** `pci_mmio64_window_ok()`.
- BAR kiểu Memory64 chỉ dùng base cửa sổ lớn khi cửa sổ hợp lệ; vắng cửa sổ ⇒ PA không, `discover`
  fail-closed có tên `assign64-nowindow`, không ghi BAR. BAR kiểu Memory32 giữ nguyên PA cũ.
- Test: thêm các ca trong `pci_mmio64_window` (BAR lớn → cửa sổ lớn, BAR nhỏ → PA cũ, cửa sổ vắng →
  từ chối có tên, tầng chọn, phép dời); toàn bộ `vifast-plat-common` xanh; các biến thể
  `cargo check` riscv64 xanh; clippy/fmt xanh; QEMU `product/input/gpu/rng` xanh.
- Nợ: `init_for_at` một-PA vẫn có thể lệch nếu caller truyền PA cửa sổ nhỏ cho thiết bị BAR lớn
  (dùng `init_for_at_bars`); clippy plat feature `iommu` còn lỗi **có từ trước** (audit P2-2).
