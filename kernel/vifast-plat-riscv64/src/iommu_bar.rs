// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-682` P0-1** — hàm thuần chọn base BAR theo loại đã đo cho glue
//! `virtio-iommu`/`virtio-rng` (tách khỏi `iommu.rs` để giữ trần R1 1500 dòng;
//! logic thuần, host-test qua `select_bar_base`/`bar_fits_window` trong tệp này).

//! Quy tắc: `Memory64` → cửa sổ MMIO64 runtime từ DTB, `Memory32` → cửa sổ
//! MMIO32 runtime, `Io`/cửa sổ rỗng/tràn `checked_add` → `None`
//! (caller fail-closed có tên **trước khi ghi BAR**).

use vifast_plat_common::pci_wire::BarKind;

use crate::pci::PCI_MAP_LEAF_BYTES;

/// **`KT-682` P0-1** — hàm thuần chọn cửa sổ + base theo **loại BAR** (host-test
/// được): `Memory64` → MMIO64 runtime, `Memory32` → MMIO32 runtime, `Io` →
/// `None` (caller fail-closed `Bar` **trước khi ghi**). `offset` là độ lệch
/// trong cửa sổ (leaf của thiết bị). Base tính bằng `checked_add`; tràn ⇒ `None`.
pub(crate) const fn select_bar_base(
    kind: BarKind,
    offset: u64,
    win32: (u64, u64),
    win64: (u64, u64),
) -> Option<u64> {
    let (base, bytes) = match kind {
        BarKind::Memory64 => win64,
        BarKind::Memory32 => win32,
        BarKind::Io => return None,
    };
    if bytes == 0 {
        return None;
    }
    match base.checked_add(offset) {
        Some(b) => Some(b),
        None => None,
    }
}

/// **`KT-682` P0-1** — `true` ⇔ `[base, base+size)` nằm trọn trong cửa sổ
/// `[win_base, win_base+win_bytes)` bằng `checked_add` (tràn ⇒ `false`).
pub(crate) const fn bar_fits_window(base: u64, size: u64, win_base: u64, win_bytes: u64) -> bool {
    if win_bytes == 0 {
        return false;
    }
    let win_end = match win_base.checked_add(win_bytes) {
        Some(e) => e,
        None => return false,
    };
    let end = match base.checked_add(size) {
        Some(e) => e,
        None => return false,
    };
    base >= win_base && end <= win_end
}

/// Độ lệch trong cửa sổ của BAR virtio-iommu (leaf 1 + 64 KiB).
pub(crate) const IOMMU_BAR_OFFSET: u64 = PCI_MAP_LEAF_BYTES + 0x1_0000;
/// Độ lệch trong cửa sổ của BAR virtio-rng sau IOMMU (leaf 0 + 128 KiB).
pub(crate) const RNG_BAR_OFFSET: u64 = 0x2_0000;

/// **`KT-682` P0-1** — base BAR runtime của virtio-iommu theo loại BAR đã đo:
/// `Memory64` → MMIO64 runtime, `Memory32` → MMIO32 runtime, `Io`/không khả
/// dụng → `None`. Các hằng [`IOMMU_BAR_BASE`]/[`RNG_BAR_BASE`] chỉ còn là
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

#[cfg(test)]
mod tests {
    use super::*;

    /// **`KT-682` P0-1** — hàm thuần chọn base theo loại BAR: `Memory64` →
    /// MMIO64 runtime, `Memory32` → MMIO32 runtime, `Io` → `None`; tràn
    /// `checked_add` → `None`; cửa sổ rỗng → `None`.
    #[test]
    fn select_bar_base_theo_loai_bar() {
        let win32 = (0x4000_0000u64, 0x4000_0000u64);
        let win64 = (0x4_0000_0000u64, 0x4_0000_0000u64);
        // BAR64 → đầu MMIO64 + offset.
        assert_eq!(
            select_bar_base(BarKind::Memory64, RNG_BAR_OFFSET, win32, win64),
            Some(0x4_0002_0000)
        );
        // BAR32 → đầu MMIO32 + offset (không bị cắt vào MMIO64).
        assert_eq!(
            select_bar_base(BarKind::Memory32, RNG_BAR_OFFSET, win32, win64),
            Some(0x4002_0000)
        );
        // BAR I/O → None (fail-closed trước khi ghi).
        assert_eq!(
            select_bar_base(BarKind::Io, RNG_BAR_OFFSET, win32, win64),
            None
        );
        // Cửa sổ 64 rỗng (nguồn const) → None cho cả BAR64.
        assert_eq!(
            select_bar_base(BarKind::Memory64, 0, win32, (win64.0, 0)),
            None
        );
        // Tràn địa chỉ khi cộng offset → None.
        assert_eq!(
            select_bar_base(
                BarKind::Memory64,
                0x2000,
                (0x4000_0000, 0x4000_0000),
                (u64::MAX - 0xfff, 0x20_0000)
            ),
            None
        );
        // `bar_fits_window`: trọn trong cửa sổ ⇔ true; vượt/tràn ⇔ false.
        assert!(bar_fits_window(0x4_0002_0000, 0x4000, win64.0, win64.1));
        assert!(!bar_fits_window(
            0x4_0002_0000,
            0x4000_0000,
            win64.0,
            0x20_0000
        ));
        assert!(!bar_fits_window(u64::MAX - 0xfff, 0x2000, win64.0, win64.1));
        assert!(!bar_fits_window(win64.0, 0x1000, win64.0, 0));
    }
}
