// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-475`** (`D2-321` Tường #6) — cấu hình nền tảng **đọc từ DTB lúc boot**, một nguồn cho
//! RAM/UART/PLIC/PCIe.
//!
//! # Vì sao có tệp này
//!
//! Trước `KT-475`, `plat-riscv64` dùng thẳng hằng số của QEMU `virt` (`RAM_BYTES = 128 MiB`,
//! `PLIC_BASE = 0x0c00_0000`, `UART0_BASE = 0x1000_0000`, `PCI_ECAM.base = 0x3000_0000`). Sai
//! một hằng thì **MMU map một địa chỉ, driver đọc một địa chỉ khác** — không có lỗi biên dịch,
//! chỉ có MMIO sai. `KT-402` đã có parser DTB (`BootInfo`); `KT-475` nối nó vào **đường chạy**.
//!
//! # Hợp đồng
//!
//! 1. [`set_from_bootinfo`] ghi **nguồn** (DTB) + giá trị đọc được **trước** `mmu::init` (lúc
//!    `satp` còn tắt) và trả **bitmask node thiếu** để ảnh in cảnh báo.
//! 2. Mọi accessor (`ram_base`, `uart_base`, `plic_base`, `ecam_base`, `pci_mmio_base`,
//!    `pci_mmio64_base`) trả giá trị **DTB** khi có, ngược lại **hằng số dự phòng**
//!    [`vifast_plat_common::resources`] — fail-closed: không đoán, không suy diễn, và node thiếu
//!    **luôn** để lại bit cảnh báo.
//! 3. PCIe `MMIO32`/`MMIO64` không có node riêng trong DTB (chúng nằm trong `ranges` của node
//!    PCI) — **`KT-476c`** parse `ranges` ([`vifast_plat_common::bootinfo::PciRanges`]) và đặt cả
//!    hai cửa sổ **trước** `mmu::init`; `ranges` thiếu/hỏng ⇒ cửa sổ tương ứng dùng hằng dự phòng
//!    + cảnh báo [`FB_PCI_MMIO`], **không đoán**.
//! 4. `# bootinfo:` in `source=dtb` khi `detect` thành công; cảnh báo in **tên node** + giá trị
//!    đang dùng, không in số trần không nguồn (D2-102).

use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use vifast_plat_common::bootinfo::{BootInfo, PciRanges, PciRangesError, PciRangesStatus};
use vifast_plat_common::resources;

/// Chưa đặt (ảnh chưa parse DTB) — mọi accessor trả hằng dự phòng.
pub const SRC_UNSET: u32 = 0;
/// Giá trị lấy từ DTB của lần boot này.
pub const SRC_DTB: u32 = 1;
/// DTB có nhưng thiếu node ⇒ có giá trị đang dùng là hằng dự phòng (có cảnh báo); dựng sẵn cho
/// `source_name` nếu sau này nguồn hỗn hợp được tách riêng (hiện cảnh báo đi qua [`fallback_mask`]).
pub const SRC_CONST: u32 = 2;

/// Bit cảnh báo: RAM không đọc được từ DTB.
pub const FB_RAM: u32 = 1 << 0;
/// Bit cảnh báo: UART không đọc được từ DTB.
pub const FB_UART: u32 = 1 << 1;
/// Bit cảnh báo: PLIC không đọc được từ DTB.
pub const FB_PLIC: u32 = 1 << 2;
/// Bit cảnh báo: PCIe ECAM không đọc được từ DTB.
pub const FB_ECAM: u32 = 1 << 3;
/// Bit cảnh báo: PCIe `ranges` thiếu/hỏng (`MMIO32` hoặc `MMIO64` đang dùng hằng dự phòng).
pub const FB_PCI_MMIO: u32 = 1 << 4;

/// RAM base **dự phòng** (QEMU `virt` `-m 128M`) — chỉ dùng khi DTB không có `/memory`.
pub const DEFAULT_RAM_BASE: u64 = 0x8000_0000;
/// Cỡ RAM **dự phòng** (QEMU `virt` `-m 128M`).
pub const DEFAULT_RAM_BYTES: u64 = 128 << 20;

static SOURCE: AtomicU32 = AtomicU32::new(SRC_UNSET);
static FALLBACK: AtomicU32 = AtomicU32::new(0);
static RAM_BASE: AtomicU64 = AtomicU64::new(0);
static RAM_BYTES: AtomicU64 = AtomicU64::new(0);
static UART_BASE: AtomicU64 = AtomicU64::new(0);
static PLIC_BASE: AtomicU64 = AtomicU64::new(0);
static ECAM_BASE: AtomicU64 = AtomicU64::new(0);
static PCI_MMIO_BASE: AtomicU64 = AtomicU64::new(0);
static PCI_MMIO_BYTES: AtomicU64 = AtomicU64::new(0);
static PCI_MMIO64_BASE: AtomicU64 = AtomicU64::new(0);
static PCI_MMIO64_BYTES: AtomicU64 = AtomicU64::new(0);

// **`KT-476c`** — trạng thái `ranges` của node PCI, mã hoá thành số để không cần `unsafe`/`static
// mut`: bit 0 = cửa sổ 32 đang dùng hằng dự phòng, bit 1 = cửa sổ 64 đang dùng hằng dự phòng.
static PCI_FB: AtomicU32 = AtomicU32::new(0b11);
/// Trạng thái parse (`PCI_ST_*`).
static PCI_STATUS: AtomicU32 = AtomicU32::new(0);
/// Lý do hỏng (`PCI_REASON_*`).
static PCI_REASON: AtomicU32 = AtomicU32::new(0);

const PCI_ST_NO_NODE: u32 = 1;
const PCI_ST_NO_RANGES: u32 = 2;
const PCI_ST_PARSED: u32 = 3;
const PCI_ST_INVALID: u32 = 4;

const PCI_REASON_NONE: u32 = 0;
const PCI_REASON_CELLS: u32 = 1;
const PCI_REASON_LENGTH: u32 = 2;
const PCI_REASON_COUNT: u32 = 3;
const PCI_REASON_ZERO: u32 = 4;
const PCI_REASON_OVERFLOW: u32 = 5;
const PCI_REASON_DUPLICATE: u32 = 6;
const PCI_REASON_TOO_BIG: u32 = 7;
const PCI_REASON_MULTI: u32 = 8;

/// Ghi cấu hình nền tảng từ `BootInfo` đã parse; trả **bitmask node thiếu** ([`FB_*`]).
///
/// Gọi **trước** `mmu::init()`: `map_physmap`/`map_mmio` đọc đúng các accessor này.
pub fn set_from_bootinfo(info: &BootInfo) -> u32 {
    let mut fb = 0u32;
    // RAM: **span** của mọi vùng usable (QEMU `virt` khai một vùng `/memory`). Physmap phủ span
    // (khoảng trống giữa các vùng cũng thành alias NX RW vô hại — không phải MMIO).
    let mut lo = u64::MAX;
    let mut hi = 0u64;
    for r in info.usable_ram() {
        if !r.is_valid() {
            continue;
        }
        lo = lo.min(r.base);
        hi = hi.max(r.end());
    }
    if hi > lo {
        RAM_BASE.store(lo, Ordering::Release);
        RAM_BYTES.store(hi - lo, Ordering::Release);
    } else {
        fb |= FB_RAM;
    }
    match info.uart {
        Some(u) => UART_BASE.store(u.base, Ordering::Release),
        None => fb |= FB_UART,
    }
    match info.plic {
        Some(base) => PLIC_BASE.store(base, Ordering::Release),
        None => fb |= FB_PLIC,
    }
    match info.pcie_ecam {
        Some(base) => ECAM_BASE.store(base, Ordering::Release),
        None => fb |= FB_ECAM,
    }
    // **`KT-476c`** — PCIe `MMIO32`/`MMIO64` nằm trong `ranges` của node PCI, do
    // [`set_pci_ranges`] đặt **ngay sau** lời gọi này. Ở đây đặt **dự phòng + cảnh báo** để
    // fail-closed nếu ai quên gọi `set_pci_ranges` (không bao giờ mặc định "đọc được").
    fb |= FB_PCI_MMIO;
    PCI_MMIO_BASE.store(resources::PCI_MMIO32.base, Ordering::Release);
    PCI_MMIO_BYTES.store(resources::PCI_MMIO32.size, Ordering::Release);
    PCI_MMIO64_BASE.store(resources::PCI_MMIO64.base, Ordering::Release);
    PCI_MMIO64_BYTES.store(resources::PCI_MMIO64.size, Ordering::Release);
    FALLBACK.store(fb, Ordering::Release);
    // Nguồn của **năm giá trị in trong dòng compact `# bootinfo: source=…`** là DTB khi parser
    // thành công: RAM/UART/PLIC/ECAM đọc từ cây. PCIe `ranges` (MMIO32/64) có **dòng riêng** và
    // cảnh báo riêng ([`FB_PCI_MMIO`]) nên không làm sai nguồn của dòng compact.
    SOURCE.store(SRC_DTB, Ordering::Release);
    fb
}

/// **`KT-476c`** — đặt cửa sổ PCIe từ `ranges` của node PCI; gọi **ngay sau**
/// [`set_from_bootinfo`] và **trước** `mmu::init` (BAR driver đọc giá trị này).
///
/// Cửa sổ nào có giá trị DTB hợp lệ ⇒ dùng giá trị ấy và **xoá** cảnh báo tương ứng; `None` ⇒
/// giữ hằng dự phòng + bật cảnh báo [`FB_PCI_MMIO`]. Không nhánh nào suy ra giá trị: `ranges`
/// thiếu/hỏng chỉ làm cảnh báo mạnh hơn, đúng "fail-closed, không đoán".
pub fn set_pci_ranges(ranges: &PciRanges) {
    let mut fb = 0u32;
    match ranges.mmio32 {
        Some(w) if w.size > 0 && w.cpu.checked_add(w.size).is_some() => {
            PCI_MMIO_BASE.store(w.cpu, Ordering::Release);
            PCI_MMIO_BYTES.store(w.size, Ordering::Release);
        }
        _ => {
            fb |= 1;
            PCI_MMIO_BASE.store(resources::PCI_MMIO32.base, Ordering::Release);
            PCI_MMIO_BYTES.store(resources::PCI_MMIO32.size, Ordering::Release);
        }
    }
    match ranges.mmio64 {
        Some(w) if w.size > 0 && w.cpu.checked_add(w.size).is_some() => {
            PCI_MMIO64_BASE.store(w.cpu, Ordering::Release);
            PCI_MMIO64_BYTES.store(w.size, Ordering::Release);
        }
        _ => {
            fb |= 2;
            PCI_MMIO64_BASE.store(resources::PCI_MMIO64.base, Ordering::Release);
            PCI_MMIO64_BYTES.store(resources::PCI_MMIO64.size, Ordering::Release);
        }
    }
    PCI_FB.store(fb, Ordering::Release);
    let (status, reason) = match ranges.status {
        PciRangesStatus::NoPciNode => (PCI_ST_NO_NODE, PCI_REASON_NONE),
        PciRangesStatus::NoRanges => (PCI_ST_NO_RANGES, PCI_REASON_NONE),
        PciRangesStatus::Parsed => (PCI_ST_PARSED, PCI_REASON_NONE),
        PciRangesStatus::Invalid(e) => (PCI_ST_INVALID, reason_code(e)),
    };
    PCI_STATUS.store(status, Ordering::Release);
    PCI_REASON.store(reason, Ordering::Release);
    let mut mask = FALLBACK.load(Ordering::Acquire) & !FB_PCI_MMIO;
    if fb != 0 {
        mask |= FB_PCI_MMIO;
    }
    FALLBACK.store(mask, Ordering::Release);
}

/// Mã lý do hỏng của `ranges` (khớp [`PciRangesError::name`]).
const fn reason_code(e: PciRangesError) -> u32 {
    match e {
        PciRangesError::Cells => PCI_REASON_CELLS,
        PciRangesError::Length => PCI_REASON_LENGTH,
        PciRangesError::Count => PCI_REASON_COUNT,
        PciRangesError::Zero => PCI_REASON_ZERO,
        PciRangesError::Overflow => PCI_REASON_OVERFLOW,
        PciRangesError::Duplicate => PCI_REASON_DUPLICATE,
        PciRangesError::TooBig => PCI_REASON_TOO_BIG,
        PciRangesError::Multi => PCI_REASON_MULTI,
    }
}

/// Nguồn cấu hình đang dùng ([`SRC_UNSET`]/[`SRC_DTB`]/[`SRC_CONST`]).
pub fn source() -> u32 {
    SOURCE.load(Ordering::Acquire)
}

/// Tên chữ của nguồn — dùng cho dòng `# bootinfo: … source=…`.
pub fn source_name() -> &'static str {
    match source() {
        SRC_DTB => "dtb",
        SRC_CONST => "dtb+const",
        _ => "const",
    }
}

/// Bitmask node thiếu (0 ⇔ mọi giá trị dùng được đều đọc từ DTB).
pub fn fallback_mask() -> u32 {
    FALLBACK.load(Ordering::Acquire)
}

/// Giá trị đã đặt hay chưa (`false` ⇔ accessor trả hằng dự phòng).
fn cell(v: &AtomicU64, default: u64) -> u64 {
    let got = v.load(Ordering::Acquire);
    if got == 0 {
        default
    } else {
        got
    }
}

/// RAM base đang dùng (DTB, hoặc hằng dự phòng khi DTB thiếu `/memory`).
pub fn ram_base() -> u64 {
    cell(&RAM_BASE, DEFAULT_RAM_BASE)
}

/// Cỡ RAM đang dùng (tổng span usable).
pub fn ram_bytes() -> u64 {
    cell(&RAM_BYTES, DEFAULT_RAM_BYTES)
}

/// Cuối dải RAM (bão hoà khi tràn).
pub fn ram_end() -> u64 {
    ram_base().saturating_add(ram_bytes())
}

/// UART base đang dùng.
pub fn uart_base() -> u64 {
    cell(&UART_BASE, resources::UART0.base)
}

/// PLIC base đang dùng.
pub fn plic_base() -> u64 {
    cell(&PLIC_BASE, resources::PLIC.base)
}

/// ECAM base đang dùng.
pub fn ecam_base() -> u64 {
    cell(&ECAM_BASE, resources::PCI_ECAM.base)
}

/// Base cửa sổ MMIO 32-bit của PCIe (`ranges` của node PCI; hằng dự phòng khi thiếu/hỏng).
pub fn pci_mmio_base() -> u64 {
    cell(&PCI_MMIO_BASE, resources::PCI_MMIO32.base)
}

/// Cỡ cửa sổ MMIO 32-bit của PCIe.
pub fn pci_mmio_bytes() -> u64 {
    cell(&PCI_MMIO_BYTES, resources::PCI_MMIO32.size)
}

/// **`KT-476c`** — base cửa sổ MMIO 64-bit của PCIe (`ranges`, entry space code `0b11`).
pub fn pci_mmio64_base() -> u64 {
    cell(&PCI_MMIO64_BASE, resources::PCI_MMIO64.base)
}

/// Cỡ cửa sổ MMIO 64-bit của PCIe.
pub fn pci_mmio64_bytes() -> u64 {
    cell(&PCI_MMIO64_BYTES, resources::PCI_MMIO64.size)
}

/// Nguồn của **hai** cửa sổ PCI: `dtb` ⇔ cả hai đọc từ `ranges`; `const` ⇔ ít nhất một cửa sổ
/// đang dùng hằng dự phòng (in ở dòng `# bootinfo: pci_mmio32=… pci_mmio64=… source=…`).
pub fn pci_source_name() -> &'static str {
    if PCI_FB.load(Ordering::Acquire) == 0 {
        "dtb"
    } else {
        "const"
    }
}

/// `true` ⇔ cửa sổ MMIO 32-bit đọc từ DTB (không phải hằng dự phòng).
pub fn pci_mmio32_from_dtb() -> bool {
    PCI_FB.load(Ordering::Acquire) & 1 == 0
}

/// `true` ⇔ cửa sổ MMIO 64-bit đọc từ DTB (không phải hằng dự phòng).
pub fn pci_mmio64_from_dtb() -> bool {
    PCI_FB.load(Ordering::Acquire) & 2 == 0
}

/// **`KT-691`** — cỡ leaf 2 MiB của cửa sổ MMIO64 (leaf lớn Sv39). Một nguồn với
/// [`crate::pci::PCI_MAP_LEAF_BYTES`] khi ảnh có module PCI; ảnh **không** có PCI (không gán BAR
/// nào) giữ hằng 2 MiB để không kéo module PCI vào ảnh.
#[cfg(any(feature = "fs", feature = "net", feature = "iommu"))]
const MMIO64_LEAF_BYTES: u64 = crate::pci::PCI_MAP_LEAF_BYTES;
#[cfg(not(any(feature = "fs", feature = "net", feature = "iommu")))]
const MMIO64_LEAF_BYTES: u64 = 2 << 20;

/// **`KT-691`** — số leaf 2 MiB **tối thiểu** cửa sổ MMIO64 phải có: **cùng nguồn** với
/// `mmu::map_mmio` ([`crate::pci::mmio64_min_leaves`]). Ảnh không có module PCI không gán BAR
/// nào ⇒ 1 leaf (không siết oan cửa sổ của ảnh không dùng PCI).
#[cfg(any(feature = "fs", feature = "net", feature = "iommu"))]
fn mmio64_min_leaves() -> u64 {
    crate::pci::mmio64_min_leaves()
}
#[cfg(not(any(feature = "fs", feature = "net", feature = "iommu")))]
fn mmio64_min_leaves() -> u64 {
    1
}

/// **`KT-682`/`KT-691`** — cửa sổ MMIO64 **dùng được để map/gán BAR**: chỉ khi đọc từ DTB
/// (`source=dtb`) và qua [`validate_mmio64_window_sized`] (tràn / căn leaf / **cỡ lệch leaf** /
/// **cỡ < số leaf cần** / chồng RAM / chồng MMIO32). Thiếu/hỏng `ranges` ⇒ `false` (nguồn hằng
/// dự phòng kèm cảnh báo `source=const`) ⇒ mọi gán BAR 64-bit fail-closed có tên ở
/// `pci_wire::discover` (`assign64-nowindow`), không map im lặng.
pub fn pci_mmio64_window_ok() -> bool {
    pci_mmio64_block_reason().is_empty()
}

/// **`KT-682`/`KT-691`** — mã lý do cửa sổ MMIO64 không dùng được (`""` ⇔ dùng được); dùng cho
/// dòng `# mmu: mmio64 skip reason=…` tại điểm map thật và cho `assign64-nowindow` ở
/// `pci_wire::discover`. Mã chữ ổn định, không số trần.
pub fn pci_mmio64_block_reason() -> &'static str {
    if !pci_mmio64_from_dtb() {
        return "mmio64-source-const";
    }
    let ram = [(ram_base(), ram_bytes())];
    match vifast_plat_common::bootinfo::validate_mmio64_window_sized(
        pci_mmio64_base(),
        pci_mmio64_bytes(),
        &ram,
        Some((pci_mmio_base(), pci_mmio_bytes())),
        MMIO64_LEAF_BYTES,
        mmio64_min_leaves(),
    ) {
        Ok(()) => "",
        Err(e) => e.name(),
    }
}

/// Tên trạng thái parse `ranges` (`no-node`/`no-ranges`/`parsed`/`invalid`).
pub fn pci_status_name() -> &'static str {
    match PCI_STATUS.load(Ordering::Acquire) {
        PCI_ST_NO_NODE => "no-node",
        PCI_ST_NO_RANGES => "no-ranges",
        PCI_ST_PARSED => "parsed",
        PCI_ST_INVALID => "invalid",
        _ => "unset",
    }
}

/// Mã lý do `ranges` hỏng (`ranges-length`, …); `""` khi không hỏng/không áp dụng.
pub fn pci_reason_name() -> &'static str {
    match PCI_REASON.load(Ordering::Acquire) {
        PCI_REASON_CELLS => "ranges-cells",
        PCI_REASON_LENGTH => "ranges-length",
        PCI_REASON_COUNT => "ranges-count",
        PCI_REASON_ZERO => "ranges-zero",
        PCI_REASON_OVERFLOW => "ranges-overflow",
        PCI_REASON_DUPLICATE => "ranges-duplicate",
        PCI_REASON_TOO_BIG => "ranges-too-big",
        PCI_REASON_MULTI => "pci-multi",
        _ => "",
    }
}

/// `true` ⇔ `pa` thuộc RAM thật đã đặt (dùng cho kiểm biên trước khi tạo alias physmap).
pub fn ram_contains(pa: u64) -> bool {
    (ram_base()..ram_end()).contains(&pa)
}

/// Tên node thiếu tương ứng bit `FB_*` (in cảnh báo `# bootinfo: fallback node=…`).
pub fn fallback_nodes(mask: u32) -> [&'static str; 5] {
    let mut out = [""; 5];
    if mask & FB_RAM != 0 {
        out[0] = "memory";
    }
    if mask & FB_UART != 0 {
        out[1] = "uart";
    }
    if mask & FB_PLIC != 0 {
        out[2] = "plic";
    }
    if mask & FB_ECAM != 0 {
        out[3] = "pcie-ecam";
    }
    if mask & FB_PCI_MMIO != 0 {
        out[4] = "pci-ranges";
    }
    out
}
