// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-682` P0-1** — glue chọn base BAR theo loại đã đo cho `virtio-iommu`/`virtio-rng`.
//!
//! **`KT-810`** — phần **thuần** (`select_bar_base`/`bar_fits_window` + offset + ca host) đã
//! dời sang [`vifast_plat_riscv64_logic::iommu`] (host-test trong `step_l0_kernel`); tệp này chỉ
//! còn phần **runtime** đọc cửa sổ MMIO32/MMIO64 của ảnh (`iommu_bar_base_rt`/
//! `rng_bar_base_rt`). Quy tắc: `Memory64` → cửa sổ MMIO64 runtime từ DTB, `Memory32` → cửa sổ
//! MMIO32 runtime, `Io`/cửa sổ rỗng/tràn `checked_add` → `None` (caller fail-closed có tên
//! **trước khi ghi BAR**).

use vifast_plat_common::pci_wire::BarKind;
use vifast_plat_riscv64_logic::iommu::{select_bar_base, IOMMU_BAR_OFFSET, RNG_BAR_OFFSET};

// **`KT-810`** — hằng hình học mà crate logic test host đọc phải **một giá trị** với `pci.rs`
// (đường thật); lệch ⇒ đỏ biên dịch, không để test host xanh nhờ bản sao trôi.
const _: () =
    assert!(crate::pci::PCI_MAP_LEAF_BYTES == vifast_plat_riscv64_logic::iommu::PCI_MAP_LEAF_BYTES);
const _: () = assert!(
    crate::pci::PCI_MMIO_WINDOW_BASE == vifast_plat_riscv64_logic::iommu::PCI_MMIO_WINDOW_BASE
);
const _: () =
    assert!(crate::pci::BAR_ASSIGN_BASE == vifast_plat_riscv64_logic::iommu::BAR_ASSIGN_BASE);

/// **`KT-682` P0-1** — base BAR runtime của virtio-iommu theo loại BAR đã đo:
/// `Memory64` → MMIO64 runtime, `Memory32` → MMIO32 runtime, `Io`/không khả
/// dụng → `None`. Các hằng `IOMMU_BAR_BASE`/`RNG_BAR_BASE` của crate logic chỉ còn là
/// hình học test host (offset của chúng = hằng số ở đây).
pub(crate) fn iommu_bar_base_rt(kind: BarKind) -> Option<u64> {
    select_bar_base(
        kind,
        IOMMU_BAR_OFFSET,
        (
            crate::platcfg::pci_mmio_base(),
            crate::platcfg::pci_mmio_bytes(),
        ),
        (
            crate::pci::pci_mmio64_window_base(),
            crate::pci::pci_mmio64_window_bytes(),
        ),
    )
}

pub(crate) fn rng_bar_base_rt(kind: BarKind) -> Option<u64> {
    select_bar_base(
        kind,
        RNG_BAR_OFFSET,
        (
            crate::platcfg::pci_mmio_base(),
            crate::platcfg::pci_mmio_bytes(),
        ),
        (
            crate::pci::pci_mmio64_window_base(),
            crate::pci::pci_mmio64_window_bytes(),
        ),
    )
}
