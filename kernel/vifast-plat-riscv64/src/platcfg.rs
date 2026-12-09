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
//! 2. Mọi accessor (`ram_base`, `uart_base`, `plic_base`, `ecam_base`, `pci_mmio_base`) trả giá
//!    trị **DTB** khi có, ngược lại **hằng số dự phòng** [`vifast_plat_common::resources`] —
//!    fail-closed: không đoán, không suy diễn, và node thiếu **luôn** để lại bit cảnh báo.
//! 3. PCIe `MMIO32` không có node riêng trong DTB (nó nằm trong `ranges` của node PCI); bản này
//!    **chưa** parse `ranges` nên `MMIO32` **luôn** là hằng dự phòng + cảnh báo [`FB_PCI_MMIO`]
//!    (nợ đã ghi trong báo cáo `KT-475`, không giả làm "đọc được").
//! 4. `# bootinfo:` in `source=dtb` khi `detect` thành công; cảnh báo in **tên node** + giá trị
//!    đang dùng, không in số trần không nguồn (D2-102).

use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use vifast_plat_common::bootinfo::BootInfo;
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
/// Bit cảnh báo: PCIe `MMIO32` (nằm trong `ranges`, chưa parse) ⇒ hằng dự phòng.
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
    // `MMIO32` nằm trong `ranges` của node PCI — **chưa** parse (nợ `KT-475`) ⇒ luôn cảnh báo.
    fb |= FB_PCI_MMIO;
    PCI_MMIO_BASE.store(resources::PCI_MMIO32.base, Ordering::Release);
    PCI_MMIO_BYTES.store(resources::PCI_MMIO32.size, Ordering::Release);
    FALLBACK.store(fb, Ordering::Release);
    // Nguồn của **năm giá trị in trong dòng `# bootinfo: source=…`** là DTB khi parser thành công:
    // RAM/UART/PLIC/ECAM đều đọc từ cây; riêng PCIe `MMIO32` không có node riêng (`ranges`) nên
    // nó có cảnh báo **riêng** ([`FB_PCI_MMIO`]) — không làm sai nguồn của dòng compact.
    SOURCE.store(SRC_DTB, Ordering::Release);
    fb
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

/// Base cửa sổ MMIO 32-bit của PCIe (hiện là hằng dự phòng + cảnh báo — xem đầu tệp).
pub fn pci_mmio_base() -> u64 {
    cell(&PCI_MMIO_BASE, resources::PCI_MMIO32.base)
}

/// Cỡ cửa sổ MMIO 32-bit của PCIe.
pub fn pci_mmio_bytes() -> u64 {
    cell(&PCI_MMIO_BYTES, resources::PCI_MMIO32.size)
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
