<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# KT-694 — `init_for_at`/`bar_assign_base` nhận `BarKind` (nợ audit P2-9 mục 11)

**Trạng thái**: staged `git add -A`, **chưa commit** (Lead commit; HEAD giữ `86f51395`), nhánh
`task/kt694-barkind`, worktree `/private/tmp/vifast-wt/2`.
**Chi tiết + lệnh + số đo**: [`agent/JOURNAL/kt694-barkind.md`](../JOURNAL/kt694-barkind.md).

- `plat-common` (thuần, host-testable): `AssignAt` (**hai** PA ứng viên), `select_assign_at` (theo
  `BarKind` đã đo; cửa sổ 64 vắng ⇒ `None`), `relocate_to_window64` (PA cửa sổ 32 → cùng offset
  cửa sổ 64).
- riscv64: `bar_assign_base_kind` là **một nguồn** PA theo loại BAR; `bar_assign_base` giữ **chữ
  ký cũ** (wrapper cửa sổ 32-bit); `assign_base_default`/`runtime_bar_base` đi qua cùng hàm đó.
- `init_for_at(kind, base)` giữ **chữ ký cũ** (BAR32 → PA cũ, BAR64 → PA dời sang cửa sổ 64);
  thêm `init_for_at_bars(kind, AssignAt)` cho caller có sẵn cả hai PA. `assign_at_base` đọc hai
  static và chọn theo `BarKind` + `pci_mmio64_window_ok()`.
- BAR64 khi cửa sổ 64 vắng ⇒ PA `0` ⇒ `discover` fail-closed **có tên** `assign64-nowindow`,
  không ghi BAR, không gán PA ngoài cửa sổ; BAR32 giữ nguyên hành vi cũ.
- Test host: thêm năm ca trong `pci_mmio64_window` (BAR64 → PA cửa sổ 64, BAR32 → PA cũ, cửa sổ
  vắng → từ chối có tên, tầng chọn PA, phép dời PA); toàn bộ `vifast-plat-common` xanh.
  `cargo test -p vifast-plat-riscv64` **không chạy được** trên host (crate bare-metal, asm RISC-V).
- `cargo check` riscv64 xanh cho `product-general`, `product-input`, `product-gpu`,
  `product-gpu-input`, `product-rng`; clippy `-D warnings` và `cargo fmt --check` xanh.
- QEMU: `product-riscv64.sh` **mọi check xanh, không fail**, nhưng cổng nguồn gốc **TỪ CHỐI ĐO**
  vì cây staged còn bẩn (`dirty`) — đúng tiền lệ staged-not-committed, Lead chạy lại sau commit để
  ACCEPT; `input.sh`, `gpu.sh`, `rng.sh` **PASS** (BAR input/gpu/rng vẫn là PA leaf cửa sổ 64 như
  trước, `# pci: mmio64=… kind=mem64 status=assigned` không đổi).
- Hành vi QEMU `virt` mặc định **không đổi** (BAR64 cửa sổ 16 GiB): chỉ thêm đường PA 64-bit cho
  chữ ký cũ và fail-closed khi cửa sổ 64 vắng.
- Nợ: `init_for_at` "một PA" vẫn có thể lệch nhãn arena nếu caller truyền PA cửa sổ 32-bit cho
  thiết bị BAR64 (dùng `init_for_at_bars`); rig sản phẩm vẫn giả định BAR64. Clippy plat có
  `iommu` đỏ bốn lỗi **có từ trước** (audit P2-2), ngoài phạm vi.
