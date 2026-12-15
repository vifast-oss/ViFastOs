// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-810`** — 5 ca host của glue IOMMU riscv64, dời nguyên từ
//! `vifast-plat-riscv64/src/iommu.rs` (4 ca) + `iommu_bar.rs` (1 ca) sang đây để chạy thật
//! trong `step_l0_kernel` (`vifast-plat-riscv64-logic`). Khẳng định giữ nguyên, không nới:
//! hình học hàng đợi/trang, IOVA/BAR không đụng nhau, cửa sổ leaf 0/1, tên lỗi ổn định và
//! chọn base BAR theo loại (`Memory64`/`Memory32`/`Io`).

use vifast_plat_common::iommu_wire::{VqLayout, MAX_REQ_BYTES, VIRTIO_IOMMU_PCI_DEVICE};
use vifast_plat_common::pci_wire::BarKind;
use vifast_plat_riscv64_logic::iommu::{
    bar_fits_window, bar_in_mapped_leaf, select_bar_base, IommuError, RngError, BAR_ASSIGN_BASE,
    EVENT_BUFFERS, EVENT_BYTES, EVT_BUF_OFF, IOMMU_BAR_BASE, PAGE_BYTES, PCI_MAP_LEAF_BYTES,
    PCI_MMIO_WINDOW_BASE, QUEUE_SIZE, REQ_BUF_OFF, REQ_TAIL_OFF, RNG_BAR_BASE, RNG_BAR_OFFSET,
    RNG_IOVA_DATA, RNG_IOVA_RING,
};

#[test]
fn queue_layouts_fit_pages() {
    let layout = VqLayout::new(QUEUE_SIZE).unwrap();
    assert!(layout.fits(PAGE_BYTES));
    let req_buf_end = REQ_BUF_OFF + MAX_REQ_BYTES;
    let req_tail_end = REQ_TAIL_OFF + 4;
    let evt_end = EVT_BUF_OFF + EVENT_BUFFERS * EVENT_BYTES;
    assert!(req_buf_end <= PAGE_BYTES);
    assert!(req_tail_end <= PAGE_BYTES);
    assert!(evt_end <= PAGE_BYTES);
}

#[test]
fn io_va_ranges_do_not_collide() {
    let ring_end = RNG_IOVA_RING + 0x1000;
    assert!(ring_end <= RNG_IOVA_DATA);
    assert_eq!(RNG_IOVA_RING & 0xfff, 0);
    assert_eq!(RNG_IOVA_DATA & 0xfff, 0);
    // **`KT-456`** — BAR IOMMU **rời** leaf 0 (`virtio-blk`) và nằm trong leaf 1 đã map.
    assert_ne!(IOMMU_BAR_BASE, RNG_BAR_BASE);
    assert_ne!(IOMMU_BAR_BASE, BAR_ASSIGN_BASE);
    let leaf1_base = PCI_MMIO_WINDOW_BASE + PCI_MAP_LEAF_BYTES;
    let window_end = PCI_MMIO_WINDOW_BASE + 2 * PCI_MAP_LEAF_BYTES;
    let iommu_end = IOMMU_BAR_BASE + 0x10000;
    assert!(IOMMU_BAR_BASE >= leaf1_base);
    assert!(iommu_end <= window_end);
    // Bất biến BAR `Blk`: leaf 0 — IOMMU **không** được rơi vào đó.
    let iommu_rel = IOMMU_BAR_BASE - PCI_MMIO_WINDOW_BASE;
    let rng_rel = RNG_BAR_BASE - PCI_MMIO_WINDOW_BASE;
    assert!(iommu_rel >= PCI_MAP_LEAF_BYTES);
    assert!(rng_rel < 2 << 20);
}

/// **`KT-456b`** (`D2-323`) — ca host cho cửa sổ leaf của `probe_virtio`: leaf 0 **hoặc**
/// leaf 1 của `PCI_MMIO_WINDOW_BASE`, không vượt biên 2 MiB của chính leaf đó.
///
/// Ca đầu là **ca đỏ-trước** của lỗi ở `0c0764f0`: `rng_init` gán BAR `virtio-rng` ở leaf 0
/// (`RNG_BAR_BASE = 0x4002_0000`), bản `probe_virtio` chỉ-nhận-leaf-1 trả `Err(Bar)` **trước
/// mọi MMIO** ⇒ `ktest-iommu` đỏ (`len=0 wrote=0 canary_intact=0`).
#[test]
fn bar_in_mapped_leaf_cases() {
    // 0x4002_0000 / 0x4000 → true: BAR `virtio-rng` (leaf 0) — ca đỏ-trước của lỗi này.
    assert!(bar_in_mapped_leaf(0x4002_0000, 0x4000));
    assert_eq!(RNG_BAR_BASE, 0x4002_0000);
    // 0x4021_0000 / 0x4000 → true: BAR `virtio-iommu` (leaf 1).
    assert!(bar_in_mapped_leaf(0x4021_0000, 0x4000));
    assert_eq!(IOMMU_BAR_BASE, 0x4021_0000);
    // 0x4000_0000 / 0x1000 → true: đầu cửa sổ (leaf 0).
    assert!(bar_in_mapped_leaf(0x4000_0000, 0x1000));
    // 0x403f_f000 / 0x2000 → false: vượt **biên** leaf 1 (kết thúc 0x4040_1000).
    assert!(!bar_in_mapped_leaf(0x403f_f000, 0x2000));
    // 0x4040_0000 / 0x1000 → false: leaf 2 — ngoài cửa sổ đã map.
    assert!(!bar_in_mapped_leaf(0x4040_0000, 0x1000));
    // 0x3fff_f000 / 0x1000 → false: trước cửa sổ.
    assert!(!bar_in_mapped_leaf(0x3fff_f000, 0x1000));
}

#[test]
fn error_names_are_stable() {
    assert_eq!(IommuError::NoDevice.name(), "nodevice");
    assert_eq!(IommuError::Granule.name(), "granule");
    assert_eq!(RngError::Timeout.name(), "timeout");
    assert_eq!(vifast_plat_common::iommu_wire::T_ATTACH, 0x01);
    assert_eq!(vifast_plat_common::iommu_wire::S_OK, 0);
    assert_eq!(VIRTIO_IOMMU_PCI_DEVICE, 0x1057);
}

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
