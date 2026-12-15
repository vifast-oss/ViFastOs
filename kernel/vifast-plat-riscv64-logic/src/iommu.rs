// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-810`** — ngữ nghĩa **thuần** của glue IOMMU riscv64 (`KT-419d`/`KT-456`/`KT-682`):
//! hằng hình học hàng đợi/trang/IOVA/BAR, kiểm cửa sổ leaf, chọn base BAR theo loại và tên
//! lỗi ổn định.
//!
//! Vì sao **không** ở `vifast-plat-riscv64` (nơi glue thật sống): crate đó có `asm!`/MMIO/ECAM
//! nên **không** biên dịch trên host (cùng lý do 5 module kia ở đây — xem `lib.rs`), nên 4 ca
//! host của `iommu.rs` + 1 ca của `iommu_bar.rs` từng **không** chạy ở cổng nào. Phần
//! **MMIO/PCI/ECAM/driver** vẫn ở `vifast-plat-riscv64` (`D2-17`); crate đó **re-export** nguyên
//! tên công khai (`IommuError`, `RngError`, `RNG_IOVA_*`, `RIG_DOMAIN`, …) nên call site cũ
//! không đổi.

use vifast_plat_common::pci_wire::BarKind;

// ---------------------------------------------------------------------------------------------
// Hình học hàng đợi/trang DMA + IOVA — một nguồn cho driver và test host.
// ---------------------------------------------------------------------------------------------

/// Cỡ hàng đợi driver chọn (luỹ thừa 2, ≤ cỡ thiết bị).
pub const QUEUE_SIZE: u16 = 8;
/// Cỡ một trang DMA của driver.
pub const PAGE_BYTES: usize = 4096;
/// Số đệm event đăng trước (QEMU bỏ fault nếu eventq không có đệm).
pub const EVENT_BUFFERS: usize = 4;
/// Cỡ một fault event (đệm event).
pub const EVENT_BYTES: usize = 24;
/// Offset đệm request trong trang request (sau hình virtqueue).
pub const REQ_BUF_OFF: usize = 0x200;
/// Offset đệm completion (tail) trong trang request.
pub const REQ_TAIL_OFF: usize = 0x280;
/// Offset các đệm event trong trang event.
pub const EVT_BUF_OFF: usize = 0x200;

/// IOVA của trang ring `virtio-rng` (ngoài dải RAM/PCI, không đụng gì khác).
pub const RNG_IOVA_RING: u64 = 0x1000_0000;
/// IOVA của trang đệm DMA `virtio-rng`.
pub const RNG_IOVA_DATA: u64 = 0x1000_1000;
/// Domain ID rig dùng (core cấp `slot_idx` = 0 cho `IOSpace` đầu tiên).
pub const RIG_DOMAIN: u32 = 0;
/// Số byte một request entropy (đệm DMA).
pub const RNG_REQUEST_BYTES: usize = 16;
/// Canary ghi vào đệm DMA trước ca âm — fault **không** được ghi đè.
pub const RNG_CANARY: u8 = 0xa5;

// ---------------------------------------------------------------------------------------------
// Hình học cửa sổ MMIO PCIe — phải khớp `vifast-plat-riscv64::pci` (assert biên dịch ở
// `iommu_bar.rs` của crate đó).
// ---------------------------------------------------------------------------------------------

/// Base cửa sổ MMIO 32-bit cấp cho BAR (nguồn duy nhất `resources::PCI_MMIO32`).
pub const PCI_MMIO_WINDOW_BASE: u64 = vifast_plat_common::resources::PCI_MMIO32.base;
/// Cỡ một leaf 2 MiB dùng cho mỗi loại thiết bị.
pub const PCI_MAP_LEAF_BYTES: u64 = 2 << 20;
/// Base gán BAR của `virtio-blk` ở leaf đầu cửa sổ.
pub const BAR_ASSIGN_BASE: u64 = PCI_MMIO_WINDOW_BASE;

/// Độ lệch trong cửa sổ của BAR virtio-iommu (leaf 1 + 64 KiB).
pub const IOMMU_BAR_OFFSET: u64 = PCI_MAP_LEAF_BYTES + 0x1_0000;
/// Độ lệch trong cửa sổ của BAR virtio-rng sau IOMMU (leaf 0 + 128 KiB).
pub const RNG_BAR_OFFSET: u64 = 0x2_0000;

/// Base gán BAR của virtio-iommu trong cửa sổ MMIO PCIe.
///
/// **`KT-456`** (`D2-321`) — ở **leaf 1** (`+0x1_0000`), không phải leaf 0 (`BAR_ASSIGN_BASE` của
/// `virtio-blk`): leaf 0 là khung 2 MiB mà `fs_qemu` U-mode `claim` nguyên khối ⇒ đặt BAR IOMMU ở
/// đó cho U-mode cửa ghi thẳng vào thiết bị bảo vệ DMA. Leaf 1 đã map identity cho mọi ảnh có
/// `iommu` và offset `+0x1_0000` nằm ngoài BAR `virtio-console` (≤ 16 KiB đầu leaf); không đụng
/// `BAR_ASSIGN_BASE*` nào của `pci.rs` (`Blk`/`Console`/`Net`/`Input`/`Gpu`/`Rng`).
/// (`KT-685`: đường thật dùng `iommu_bar`; hằng chỉ còn ca host đọc.)
pub const IOMMU_BAR_BASE: u64 = PCI_MMIO_WINDOW_BASE + IOMMU_BAR_OFFSET;
/// Base gán BAR của thiết bị DMA sau IOMMU (`virtio-rng`) — cùng leaf 0; chỉ ca host dùng.
pub const RNG_BAR_BASE: u64 = PCI_MMIO_WINDOW_BASE + RNG_BAR_OFFSET;

/// `true` ⇔ `[assign, assign+size)` nằm gọn trong leaf 0 **hoặc** leaf 1 của cửa sổ đã map
/// (`KT-456b`: bản đầu chỉ-nhận-leaf-1 làm `ktest-iommu` đỏ `0c0764f0`; ngoài hai leaf ⇒ `false`;
/// biên bằng `checked_add` để cộng tràn không "wrap" thành `true`).
pub const fn bar_in_mapped_leaf(assign: u64, size: u64) -> bool {
    bar_in_window_leaf(assign, size, PCI_MMIO_WINDOW_BASE)
}

/// **`KT-682`** — cùng phép kiểm nhưng theo **cửa sổ runtime** truyền vào
/// (MMIO64/MMIO32 từ DTB ở đường thật; hằng `PCI_MMIO_WINDOW_BASE` ở ca host cũ).
pub const fn bar_in_window_leaf(assign: u64, size: u64, window_base: u64) -> bool {
    let rel = match assign.checked_sub(window_base) {
        Some(rel) => rel,
        None => return false,
    };
    if rel / PCI_MAP_LEAF_BYTES >= 2 {
        return false;
    }
    let offset = rel % PCI_MAP_LEAF_BYTES;
    match offset.checked_add(size) {
        Some(end) => end <= PCI_MAP_LEAF_BYTES,
        None => false,
    }
}

/// **`KT-682` P0-1** — hàm thuần chọn cửa sổ + base theo **loại BAR** (host-test
/// được): `Memory64` → MMIO64 runtime, `Memory32` → MMIO32 runtime, `Io` →
/// `None` (caller fail-closed `Bar` **trước khi ghi**). `offset` là độ lệch
/// trong cửa sổ (leaf của thiết bị). Base tính bằng `checked_add`; tràn ⇒ `None`.
pub const fn select_bar_base(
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
    base.checked_add(offset)
}

/// **`KT-682` P0-1** — `true` ⇔ `[base, base+size)` nằm trọn trong cửa sổ
/// `[win_base, win_base+win_bytes)` bằng `checked_add` (tràn ⇒ `false`).
pub const fn bar_fits_window(base: u64, size: u64, win_base: u64, win_bytes: u64) -> bool {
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

// ---------------------------------------------------------------------------------------------
// Lỗi fail-closed + tên in evidence (crate sản phẩm re-export nguyên tên).
// ---------------------------------------------------------------------------------------------

/// Lỗi khởi tạo/probe — fail-closed, in được chặng.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IommuError {
    /// Không thấy thiết bị `0x1af4:0x1057` trên bus.
    NoDevice,
    /// BAR/capability không hợp lệ.
    Bar,
    /// Feature tối thiểu (`VERSION_1`/`MAP_UNMAP`) không có.
    Features,
    /// Thiết bị không giữ `FEATURES_OK` hoặc `DRIVER_OK`.
    Status,
    /// Số hàng đợi < 2 hoặc cỡ hàng đợi sai.
    Queues,
    /// Cỡ hàng đợi đọc lại khác cỡ đã ghi.
    QueueSize,
    /// Hàng đợi không enable được.
    QueueEnable,
    /// Hàng đợi nhỏ hơn dữ liệu driver cần đặt trong trang.
    RingTooBig,
    /// `page_size_mask` không có granule 4 KiB.
    Granule,
}

impl IommuError {
    /// Tên để in evidence.
    pub const fn name(self) -> &'static str {
        match self {
            IommuError::NoDevice => "nodevice",
            IommuError::Bar => "bar",
            IommuError::Features => "features",
            IommuError::Status => "status",
            IommuError::Queues => "queues",
            IommuError::QueueSize => "queuesize",
            IommuError::QueueEnable => "queueenable",
            IommuError::RingTooBig => "ringtoobig",
            IommuError::Granule => "granule",
        }
    }
}

/// Lỗi driver rng — fail-closed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RngError {
    /// Không thấy `0x1af4:0x1004`/`0x1044`.
    NoDevice,
    /// BAR/capability/command sai.
    Bar,
    /// Thiếu `VERSION_1` hoặc `ACCESS_PLATFORM` (thiết bị không ở sau IOMMU như dòng QEMU).
    Features,
    /// Không giữ `FEATURES_OK`/`DRIVER_OK`.
    Status,
    /// Cỡ hàng đợi sai/không enable.
    Queue,
    /// Poll `used` hết hạn (thiết bị bị IOMMU chặn/không phản hồi).
    Timeout,
    /// `used` không khớp (id/len).
    Io,
}

impl RngError {
    /// Tên để in evidence.
    pub const fn name(self) -> &'static str {
        match self {
            RngError::NoDevice => "nodevice",
            RngError::Bar => "bar",
            RngError::Features => "features",
            RngError::Status => "status",
            RngError::Queue => "queue",
            RngError::Timeout => "timeout",
            RngError::Io => "io",
        }
    }
}
