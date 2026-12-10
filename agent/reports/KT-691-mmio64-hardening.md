<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# KT-691 — siết cửa sổ MMIO64 (nợ audit P2-9 sau KT-682)

**Trạng thái**: staged trên `task/kt691-mmio64-hardening` @ `671d47fe` (worktree slot 3),
**chưa commit** (Lead commit; T2 bắt buộc vì chạm boot/map/page-table). **Không QEMU**.
**Chi tiết + số đo**: [`agent/JOURNAL/kt691-mmio64.md`](../JOURNAL/kt691-mmio64.md).

- **API**: `plat-common` thêm `validate_mmio64_window_sized(…, leaf_bytes, min_leaves)` — cỡ đủ
  `min_leaves × leaf_bytes` **và** là bội `leaf_bytes`; hằng leaf do **arch** truyền nên
  `plat-common` không biết hằng riscv. Lỗi mới có tên: `mmio64-too-small`,
  `mmio64-size-unaligned`. `validate_mmio64_window` cũ **giữ nguyên chữ ký** (delegate
  `leaf_bytes = 0`) ⇒ hành vi KT-682 và test cũ không đổi. riscv64: `pci::mmio64_min_leaves()` là
  **một nguồn** cho số leaf map + ngưỡng validator; `pci_mmio64_window_ok()` nay =
  `pci_mmio64_block_reason().is_empty()`.
- **Panic → fail-closed có tên**: `mmu::map_mmio` bỏ **6** chỗ `panic!`/`expect`. Nay cửa sổ hỏng
  / thiếu leaf / `source=const` ⇒ in **một** dòng `# mmu: mmio64 skip reason=<tên>`, **không map
  leaf nào** (kiểm `leaves_fit` trước khi map ⇒ không map một phần), boot tiếp tục. Cùng validator
  ⇒ `window64_bytes = 0` ⇒ `pci_wire::discover` fail-closed `assign64-nowindow` (đọc mã:
  `pci_wire.rs:918`) và `pci.rs:366` in `# pci: mmio64=… status=fail-closed err=BarUnassigned
  stage=assign64-nowindow`.
- **Test**: **8** ca mới trong `pci_mmio64_window.rs` (tổng **22**): nhỏ hơn một leaf, cỡ lệch căn,
  thiếu leaf, tràn `checked_add` + base lệch căn (một ca), ca dương đủ leaf, tương thích `leaf_bytes = 0`,
  tên lỗi cho evidence, nối `discover` ⇒ `assign64-nowindow`. Ca DTB QEMU virt thật (16 GiB) qua
  validator siết ⇒ `Ok` — chứng minh không đỏ boot do siết.

| Lệnh | Exit |
|---|---|
| `cargo test -p vifast-plat-common` | **0** — 146 passed, 0 failed |
| `cargo test -p vifast-plat-common --test pci_mmio64_window` | **0** — 22 passed |
| `cargo check -p vifast-kbin-riscv64 --target riscv64gc-unknown-none-elf --features product-general` | **0** |
| `cargo fmt --check` (kernel) | **0** |
| `cargo clippy -p vifast-plat-riscv64 --target riscv64gc-unknown-none-elf --lib -- -D warnings` | **0** |

Không có test đỏ. Lượt clippy plat **có feature** `fs,net,iommu` còn 4 lỗi **có từ trước** ở
`iommu.rs`/`iommu_bar.rs` (audit P2-2) — không phải mã KT-691.

**Nợ `KT-694`**: `pci::init_for_at` / `bar_assign_base` chưa nhận `BarKind` (audit P2-9 mục 11) —
ngoài phạm vi, đã ghi nợ trong journal, không sửa.
