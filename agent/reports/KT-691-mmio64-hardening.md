<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# KT-691 — siết cửa sổ MMIO64, thay panic bằng fail-closed có tên

**Trạng thái**: DONE (Lead/Agent 0, `D2-344`, chờ T2 đợt này). **Commit**: nhánh `task/kt691-mmio64-hardening`, merge `36f8e9aa`.
**Chi tiết + số đo**: [`agent/JOURNAL/kt691-mmio64.md`](../JOURNAL/kt691-mmio64.md).

- `plat-common`: thêm `validate_mmio64_window_sized` (cỡ ≥ `min_leaves × leaf_bytes`, cỡ bội leaf);
  hàm cũ giữ nguyên chữ ký nên hành vi `KT-682` không đổi.
- riscv64: `pci::mmio64_min_leaves()` là **một nguồn** cho cả số leaf map lẫn ngưỡng validator;
  `pci_mmio64_window_ok()` dùng chung `block_reason` (hết bản sao logic).
- `mmu::map_mmio`: bỏ toàn bộ `panic!`/`expect` ở đường cửa sổ 64-bit; cửa sổ hỏng ⇒ in **một**
  dòng `# mmu: mmio64 skip reason=<tên>` và **không map leaf nào**; BAR64 fail-closed
  `assign64-nowindow` (đúng `D2-343`).
- Test host: thêm ca nhỏ hơn một leaf, lệch căn, thiếu leaf, tràn, ca dương QEMU virt; toàn bộ
  `vifast-plat-common` xanh; clippy/check riscv xanh.
- Nợ chuyển tiếp: `KT-694` (`init_for_at`/`bar_assign_base` chưa nhận `BarKind`).
