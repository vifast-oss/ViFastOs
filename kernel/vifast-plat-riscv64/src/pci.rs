// SPDX-License-Identifier: MIT OR Apache-2.0
//! **Adapter PCI riscv64** — ECAM + chính sách gán BAR riêng của nền tảng (KT-334).
//!
//! Trước KT-334 tệp này chứa **toàn bộ** quy trình quét/đo BAR/capability (và bản sao gần y hệt
//! nằm ở aarch64). Nay quy trình ấy ở [`vifast_plat_common::pci_wire`] — crate **thuần**, test
//! host được (`KT-423i` dời từ `vifast-virtio` để kernel không phụ thuộc crate driver).
//! Ở đây chỉ còn phần thuộc nền tảng:
//!
//! - [`Ecam`] — truy cập config space qua cửa sổ ECAM 2 MiB đã map Device RW (con trỏ thô,
//!   `unsafe` thuộc D2-17);
//! - [`policy`] — dải quét, địa chỉ gán BAR theo từng loại thiết bị, vùng nền tảng bị cấm;
//! - [`mmu_range_conflict`] — kiểm **riêng của riscv64**: trang đã map bởi mapping khác thì không
//!   được gán BAR vào (walk bảng trang của chính ảnh).
//!
//! Báo cáo [`PciReport`] dùng chung 3 arch; TAP của `ktest-vblk` in cùng các trường như trước.

use core::ptr::{read_volatile, write_volatile};
use core::sync::atomic::{AtomicU64, Ordering};

use vifast_plat_common::pci_wire::{
    assign_at_for_leaf, discover, label_base, relocate_to_window64, select_assign_at, DriverAssign,
    PciBus, PciCfg, PciPolicy, ScanRange, CFG_VENDOR_ID,
};

// **`KT-423i`** — re-export nguyên bộ kiểu/hằng mà **ảnh**/test dùng (một chiều: ảnh chỉ phụ
// thuộc crate arch, D2-17). Nguồn duy nhất là wire PCI ở `vifast-plat-common`.
pub use vifast_plat_common::pci_wire::{
    bar_kind_name, AssignAt, BarKind, PciError, PciFail, PciReport, VirtioKind, COMMAND_BUS_MASTER,
    COMMAND_MEMORY,
};

use crate::mmu::{
    PLIC_WINDOW_BYTES, PLIC_WINDOW_HIGH_BASE, PLIC_WINDOW_LOW_BASE, RAM_BYTES, RAM_PHYS_BASE,
};

/// Base PA của ECAM (PCIe host bridge của QEMU `virt`).
pub const ECAM_BASE: u64 = vifast_plat_common::resources::PCI_ECAM.base;
/// Cửa sổ ECAM driver map (2 MiB = bus 0..2).
pub const ECAM_MAP_BYTES: u64 = 2 << 20;
/// Base cửa sổ MMIO 32-bit cấp cho BAR.
pub const PCI_MMIO_WINDOW_BASE: u64 = vifast_plat_common::resources::PCI_MMIO32.base;
/// Cỡ cửa sổ MMIO 32-bit.
pub const PCI_MMIO_WINDOW_BYTES: u64 = vifast_plat_common::resources::PCI_MMIO32.size;
/// Cỡ một leaf 2 MiB dùng cho mỗi loại thiết bị.
pub const PCI_MAP_LEAF_BYTES: u64 = 2 << 20;

const _: () = assert!(ECAM_MAP_BYTES <= vifast_plat_common::resources::PCI_ECAM.size);
const _: () = assert!(PCI_MMIO_WINDOW_BYTES == vifast_plat_common::resources::PCI_MMIO32.size);
const _: () = assert!(PCI_MMIO_WINDOW_BASE == vifast_plat_common::resources::PCI_MMIO32.base);

/// **`KT-682`** — **chỉ số leaf** của từng thiết bị trong cửa sổ của nó (BAR
/// 64-bit ở MMIO64, BAR 32-bit ở MMIO32 — xem [`bar_assign_base`]).
pub const fn bar_leaf_index(kind: VirtioKind) -> u64 {
    match kind {
        VirtioKind::Blk => 0,
        VirtioKind::Console => 1,
        VirtioKind::Net => 2,
        VirtioKind::Input => 3,
        VirtioKind::Gpu => 4,
        VirtioKind::Rng => 5,
    }
}

/// **`KT-682`** — base cửa sổ MMIO64 runtime **dùng cho gán BAR** (0 ⇔ không
/// dùng được ⇒ `discover` fail-closed `assign64-nowindow`).
pub fn pci_mmio64_window_base() -> u64 {
    if crate::platcfg::pci_mmio64_window_ok() {
        crate::platcfg::pci_mmio64_base()
    } else {
        0
    }
}

/// **`KT-682`** — cỡ cửa sổ MMIO64 runtime dùng cho gán BAR (0 ⇔ không dùng được).
pub fn pci_mmio64_window_bytes() -> u64 {
    if crate::platcfg::pci_mmio64_window_ok() {
        crate::platcfg::pci_mmio64_bytes()
    } else {
        0
    }
}

/// BAR của virtio-blk ở leaf đầu cửa sổ PCIe — **hằng biên dịch cũ, chỉ còn là
/// nhãn PA dự phòng**; đường gán thật đọc [`bar_assign_base`] (runtime).
pub const BAR_ASSIGN_BASE: u64 = PCI_MMIO_WINDOW_BASE;
/// BAR của virtio-console (leaf kế).
pub const BAR_ASSIGN_BASE_CONSOLE: u64 = PCI_MMIO_WINDOW_BASE + PCI_MAP_LEAF_BYTES;
/// BAR của virtio-net.
pub const BAR_ASSIGN_BASE_NET: u64 = PCI_MMIO_WINDOW_BASE + 2 * PCI_MAP_LEAF_BYTES;
/// BAR của virtio-input.
pub const BAR_ASSIGN_BASE_INPUT: u64 = PCI_MMIO_WINDOW_BASE + 3 * PCI_MAP_LEAF_BYTES;
/// BAR của virtio-gpu.
pub const BAR_ASSIGN_BASE_GPU: u64 = PCI_MMIO_WINDOW_BASE + 4 * PCI_MAP_LEAF_BYTES;
/// **KT-418b** — `virtio-rng` (device id `0x1005`/`0x1044`): leaf thứ **6** của cửa sổ MMIO PCI.
pub const BAR_ASSIGN_BASE_RNG: u64 = PCI_MMIO_WINDOW_BASE + 5 * PCI_MAP_LEAF_BYTES;

/// Số leaf 2 MiB của cửa sổ PCIe mà driver **identity-map** (`mmu::map_mmio`).
///
/// Cửa sổ phải **liền một dải** từ [`PCI_MMIO_WINDOW_BASE`] vì [`mmu_range_conflict`] kiểm leaf
/// đã map bằng một khoảng duy nhất. Số leaf theo feature của ảnh (blk 1, console 2, net 3,
/// input 4, gpu 5) — giữ nguyên giá trị đã đo của các ảnh trước KT-334.
pub const PCI_DRIVER_LEAVES: u64 = if cfg!(feature = "gpu") {
    5
} else if cfg!(feature = "input") {
    4
} else if cfg!(feature = "net") {
    3
} else if cfg!(feature = "vcon") {
    2
} else {
    1
};
/// Cỡ cửa sổ PCIe driver map (dùng cho `mmu_range_conflict`).
pub const PCI_DRIVER_WINDOW_BYTES: u64 = PCI_DRIVER_LEAVES * PCI_MAP_LEAF_BYTES;

/// **`KT-691`** — số leaf 2 MiB **tối thiểu** của cửa sổ MMIO64: đủ cho **mọi** BAR64 mà ảnh này
/// gán (`KT-682` P1-3b: ảnh có `net` cần tới leaf 5 cho `virtio-rng`; ảnh có `iommu` cần ít nhất
/// 2 leaf).
///
/// **Một nguồn** cho `mmu::map_mmio` (số leaf map) và `platcfg::pci_mmio64_block_reason` (cửa sổ
/// phải **đủ lớn** mới map). Trước KT-691 hai chỗ tự tính: validator không biết leaf nên cửa sổ
/// nhỏ/lệch vẫn "hợp lệ" rồi `mmu::map_mmio` panic lúc boot.
pub fn mmio64_min_leaves() -> u64 {
    let leaves = if cfg!(feature = "iommu") {
        PCI_DRIVER_LEAVES.max(2)
    } else {
        PCI_DRIVER_LEAVES
    };
    if cfg!(feature = "net") {
        leaves.max(bar_leaf_index(VirtioKind::Rng) + 1)
    } else {
        leaves
    }
}

/// Số bus quét (chỉ bus 0 — `virt` không có cầu nối sau).
pub const SCAN_BUSES: u8 = 1;
/// **`Q-11`** — số bus quét khi tìm thiết bị **sau cầu** (bus 0 = cầu, bus 1 = thiết bị sau cầu).
///
/// Cửa sổ ECAM driver map là **2 MiB = bus 0..2** ([`ECAM_MAP_BYTES`]) nên quét tới bus 1 vẫn
/// nằm trong cửa sổ đã map; `discover` chỉ đọc config của bus đã có trong ECAM.
pub const HOTPLUG_SCAN_BUSES: u16 = 2;
/// Số device mỗi bus.
pub const SCAN_DEVICES: u8 = 32;
/// Số function của **function khác** khi kiểm chồng lấn BAR (multi-function).
pub const SCAN_OTHER_FUNCTIONS: u8 = 8;
/// Số function của chính thiết bị đích (quét function 0; virtio-blk là single-function).
pub const SCAN_FUNCTIONS: u8 = 1;
/// Số function khác tối đa đã đối chiếu BAR (giữ tên cũ cho tài liệu/TAP).
pub const MAX_OTHER_BARS: usize = 8;

/// Vùng nền tảng **cấm** gán BAR vào: UART, PLIC (hai cửa sổ), ECAM, RAM.
pub const RESERVED_RANGES: [(u64, u64); 5] = [
    (
        vifast_plat_common::resources::UART0.base,
        vifast_plat_common::resources::UART0.size,
    ),
    (PLIC_WINDOW_LOW_BASE, PLIC_WINDOW_BYTES),
    (PLIC_WINDOW_HIGH_BASE, PLIC_WINDOW_BYTES),
    (ECAM_BASE, ECAM_MAP_BYTES),
    (RAM_PHYS_BASE, RAM_BYTES),
];

/// Một function PCI: ba tham số định vị trong ECAM.
#[derive(Clone, Copy, Debug)]
pub struct Ecam {
    /// Bus.
    pub bus: u8,
    /// Device (0..31).
    pub dev: u8,
    /// Function (0..7).
    pub func: u8,
}

impl Ecam {
    /// Địa chỉ MMIO của `reg` (byte offset) trong config space của function này.
    #[inline]
    fn addr(&self, reg: u8) -> u64 {
        // **`KT-475`** — ECAM **đang dùng** của lần boot này (`platcfg`: DTB OpenSBI); hằng
        // `ECAM_BASE` chỉ còn là dự phòng có cảnh báo khi DTB thiếu node.
        crate::platcfg::ecam_base()
            + ((self.bus as u64) << 20)
            + ((self.dev as u64) << 15)
            + ((self.func as u64) << 12)
            + reg as u64
    }

    /// Đọc 8 bit config space.
    #[inline]
    pub fn read8(&self, off: u8) -> u8 {
        // SAFETY: địa chỉ nằm trong cửa sổ ECAM đã map Device RW (`mmu::map_mmio`); offset < 256.
        unsafe { read_volatile(self.addr(off) as *const u8) }
    }
    /// Đọc 16 bit config space.
    #[inline]
    pub fn read16(&self, off: u8) -> u16 {
        // SAFETY: như `read8`; căn 2.
        unsafe { read_volatile(self.addr(off) as *const u16) }
    }
    /// Đọc 32 bit config space.
    #[inline]
    pub fn read32(&self, off: u8) -> u32 {
        // SAFETY: như `read8`; căn 4.
        unsafe { read_volatile(self.addr(off) as *const u32) }
    }
    /// Ghi 32 bit config space (BAR probe/gán).
    #[inline]
    pub fn write32(&self, off: u8, value: u32) {
        // SAFETY: như `read32`; thanh ghi cấu hình của thiết bị, không phải RAM.
        unsafe { write_volatile(self.addr(off) as *mut u32, value) };
    }
}

impl PciCfg for Ecam {
    fn read8(&self, off: u8) -> u8 {
        Ecam::read8(self, off)
    }
    fn read16(&self, off: u8) -> u16 {
        Ecam::read16(self, off)
    }
    fn read32(&self, off: u8) -> u32 {
        Ecam::read32(self, off)
    }
    fn write32(&mut self, off: u8, value: u32) {
        Ecam::write32(self, off, value)
    }
}

/// Bus ECAM của ảnh: mọi `(bus, dev, func)` đều đọc/ghi qua cùng cửa sổ PA.
pub struct EcamBus;

impl PciBus for EcamBus {
    type Cfg<'a> = Ecam;

    fn cfg(&mut self, bus: u8, dev: u8, func: u8) -> Ecam {
        Ecam { bus, dev, func }
    }

    fn evidence(&self, bus: u8, dev: u8, func: u8) -> (u64, u64, u64) {
        let ecam = Ecam { bus, dev, func };
        (ecam.addr(CFG_VENDOR_ID), 0, 0)
    }
}

/// `true` ⇔ có trang nào trong `[assigned, assigned+size)` **đã map** mà **không** phải leaf
/// identity của chính cửa sổ PCIe driver map (`mmu::map_mmio`) — tức gán BAR vào đó sẽ đè lên
/// mapping khác (image/RAM/ECAM/PLIC…). Trang **chưa map** không tính là xung đột (chưa có gì để
/// đè); lớp kiểm còn lại là `RESERVED_RANGES` + BAR function khác.
pub(crate) fn mmu_range_conflict(assigned: u64, size: u64) -> bool {
    let end = assigned.saturating_add(size);
    let mut page = assigned & !0xfff;
    while page < end {
        let walk = crate::mmu::walk_sw(page);
        if walk.valid {
            let leaf_bytes = 4096u64 << (9 * walk.level as u32);
            let window = crate::platcfg::pci_mmio_base();
            let own32 = walk.leaf
                && (window..window + PCI_DRIVER_WINDOW_BYTES).contains(&page)
                && walk.phys <= page
                && page - walk.phys < leaf_bytes;
            // **KT-682** — leaf identity của chính cửa sổ MMIO64 runtime cũng là
            // "của mình": BAR64 gán trong cửa sổ đã map không tính xung đột.
            let own64 = walk.leaf && {
                let w64 = pci_mmio64_window_base();
                w64 != 0
                    && (w64..w64.saturating_add(pci_mmio64_window_bytes())).contains(&page)
                    && walk.phys <= page
                    && page - walk.phys < leaf_bytes
            };
            if !own32 && !own64 {
                return true;
            }
        }
        page += 0x1000;
    }
    false
}

/// Địa chỉ gán BAR cho từng loại thiết bị (mỗi loại một leaf 2 MiB).
///
/// **`KT-682` P1-1**/**`KT-694`** — giữ **chữ ký cũ** (không `BarKind`) với ngữ nghĩa
/// **cửa sổ MMIO32 runtime**; đường gán thật dùng [`bar_assign_base_kind`] (nhận cả loại
/// BAR đã đo) và [`runtime_bar_base`] (PA nhãn của BAR64).
pub fn bar_assign_base(kind: VirtioKind) -> u64 {
    bar_assign_base_kind(kind, BarKind::Memory32)
}

/// **`KT-694`** — PA gán BAR cho `kind` theo **loại BAR đã đo** — **một nguồn** cho đường
/// `discover` và cho các rig đọc PA nhãn:
///
/// - `Memory32` → leaf của cửa sổ **MMIO32** runtime (hành vi cũ của [`bar_assign_base`]);
/// - `Memory64` → leaf của cửa sổ **MMIO64** runtime, **chỉ** khi
///   [`crate::platcfg::pci_mmio64_window_ok`] (DTB có `ranges` hợp lệ, `KT-682`/`KT-691`);
///   cửa sổ vắng ⇒ `0` ⇒ `discover` fail-closed **có tên** `assign64-nowindow`, không bao giờ
///   gán PA ngoài cửa sổ;
/// - `Io` ⇒ `0` (`discover` từ chối `assign-io` trước khi dùng PA).
pub fn bar_assign_base_kind(kind: VirtioKind, bar_kind: BarKind) -> u64 {
    select_assign_at(
        bar_kind,
        assign_at_for(kind),
        crate::platcfg::pci_mmio64_window_ok(),
    )
    .unwrap_or_default()
}

/// **`KT-715`** — **hai** PA ứng viên của `kind`, mỗi PA là leaf của `kind`
/// ([`bar_leaf_index`]) trong **một** cửa sổ runtime: `mmio32` ở cửa sổ MMIO32,
/// `mmio64` ở cửa sổ MMIO64. Cửa sổ 64 vắng ⇒ `mmio64` chỉ là leaf offset trên nền `0`; tầng
/// chọn ([`select_assign_at`]) vẫn fail-closed bằng cờ
/// [`crate::platcfg::pci_mmio64_window_ok`] nên giá trị đó **không** được dùng.
///
/// **Một nguồn** với [`bar_assign_base_kind`] ⇒ caller có **cả hai** PA (rig đọc cửa sổ runtime)
/// gọi [`init_for_at_bars`] thay vì tự tính leaf; chữ ký một-PA [`init_for_at`] giữ cho caller
/// **thật sự** một-PA (PA cửa sổ 32-bit, tự dời sang cửa sổ 64 cùng offset).
pub fn assign_at_for(kind: VirtioKind) -> AssignAt {
    assign_at_for_leaf(
        crate::platcfg::pci_mmio_base(),
        pci_mmio64_window_base(),
        bar_leaf_index(kind),
        PCI_MAP_LEAF_BYTES,
    )
}

/// **`KT-682`** — địa chỉ gán BAR trong `window_base` tại leaf của `kind`
/// (`checked_add`; tràn ⇒ bão hoà ở trần — `discover` vẫn kiểm nằm-trọn trong
/// cửa sổ bằng `checked_add` và sẽ fail-closed `assign-overflow`).
pub fn bar_assign_base_for(window_base: u64, kind: VirtioKind) -> u64 {
    window_base.saturating_add(bar_leaf_index(kind).saturating_mul(PCI_MAP_LEAF_BYTES))
}

/// **`KT-682` P1-1**/**`KT-694`** — `assign.base`: chọn cửa sổ theo **loại BAR đã đo**
/// (`Memory32` → MMIO32 runtime, `Memory64` → MMIO64 runtime, cửa sổ 64 vắng ⇒ `0` để
/// `discover` fail-closed `assign64-nowindow`). Một nguồn với [`bar_assign_base_kind`];
/// không từ chối oan BAR32 khi MMIO64 khả dụng và không ép BAR64 xuống cửa sổ 32-bit.
fn assign_base_default(kind: VirtioKind, bar_kind: BarKind) -> u64 {
    bar_assign_base_kind(kind, bar_kind)
}

/// **`KT-682`** — PA nhãn runtime của một thiết bị: đúng địa chỉ mà
/// `discover` sẽ gán BAR của `kind` theo loại BAR của thiết bị đó trong
/// thực tế (virtio hiện đại = `Memory64` ⇒ MMIO64 runtime khi dùng được).
/// Mọi rig sản phẩm (fs/net/rng/input/gpu/probe) đọc PA nhãn qua đây thay
/// hằng cũ `BAR_ASSIGN_BASE*` / `PCI_MMIO_WINDOW_BASE`.
pub fn runtime_bar_base(kind: VirtioKind) -> u64 {
    assign_base_default(kind, BarKind::Memory64)
}

/// **`KT-715`** — PA **nhãn** runtime của arena `pci_mmio` của `kind`: PA mà `discover` **đã ghi**
/// vào BAR (ghi lại sau mỗi lần gán thành công), ngược lại [`runtime_bar_base`] (dự phòng khi
/// chưa gán / thiết bị vắng). Nhãn vì thế **luôn bằng** BAR đã gán cho **cả** `Memory32` (leaf
/// cửa sổ 32-bit) lẫn `Memory64` (leaf cửa sổ 64-bit) — hết nguồn lệch nhãn của chữ ký một-PA
/// `init_for_at(kind, base)`.
pub fn bar_base(kind: VirtioKind) -> u64 {
    let measured = ASSIGNED_BAR[bar_leaf_index(kind) as usize].load(Ordering::Relaxed);
    label_base(measured, runtime_bar_base(kind))
}

/// Chính sách PCI của riscv64: quét 2 bus, driver tự gán BAR, kiểm leaf page table.
fn policy(kind: VirtioKind) -> PciPolicy {
    PciPolicy {
        kind,
        scan: ScanRange::new(SCAN_BUSES as u16, SCAN_DEVICES, SCAN_FUNCTIONS),
        assign: DriverAssign {
            base: assign_base_default,
            // **`KT-475`/`KT-476c`/`KT-682`** — cửa sổ MMIO của PCIe: nguồn chạy
            // là `platcfg` (đọc từ `ranges` của node PCI; hằng dự phòng + cảnh
            // báo khi DTB thiếu/hỏng). BAR `Memory32` → cửa sổ 32-bit runtime;
            // BAR `Memory64` (virtio hiện đại) → cửa sổ **64-bit runtime** của
            // chính sách này — `discover` chọn cửa sổ theo loại BAR đã đo và
            // kiểm nằm-trọn bằng `checked_add` (fail-closed có tên).
            window_base: crate::platcfg::pci_mmio_base(),
            window_bytes: crate::platcfg::pci_mmio_bytes(),
            window64_base: pci_mmio64_window_base(),
            window64_bytes: pci_mmio64_window_bytes(),
            max_bar: PCI_MAP_LEAF_BYTES,
        },
        reserved: &RESERVED_RANGES,
        extra_conflict: Some(mmu_range_conflict),
    }
}

/// **`KT-682`** — in dòng chứng minh tại **điểm tiêu thụ thật** (ngay sau khi
/// `discover` ghi BAR thành công, hoặc ngay trước khi trả lỗi): cửa sổ 64-bit
/// đang dùng + nguồn của nó. Không in ở bootinfo nữa (đó là nơi KT-476c in
/// chơi); dòng này chỉ chạy khi thật sự có thiết bị được gán/kiểm BAR64.
fn log_mmio64_consumption(report: &Result<PciReport, PciFail>) {
    use core::fmt::Write as _;
    let mut w = vifast_plat_common::PlatformWriter(&crate::Riscv64Virt);
    let source = if crate::platcfg::pci_mmio64_from_dtb() {
        "dtb"
    } else {
        "const"
    };
    let win = pci_mmio64_window_base();
    let win_bytes = pci_mmio64_window_bytes();
    match report {
        Ok(r) => {
            let _ = writeln!(
                w,
                "# pci: mmio64=0x{:x} source={} size=0x{:x} bar=0x{:x} kind={} status=assigned",
                win,
                source,
                win_bytes,
                r.bar_assigned,
                bar_kind_name(r.bar_kind)
            );
        }
        Err(f) => {
            let stage = f.stage;
            let _ = writeln!(
                w,
                "# pci: mmio64=0x{:x} source={} size=0x{:x} status=fail-closed err={} stage={}",
                win,
                source,
                win_bytes,
                f.error.name(),
                stage
            );
        }
    }
}

/// **`KT-715`** — PA **đã gán** thật của `kind` (`None` ⇔ chưa có lần gán thành công nào).
///
/// **`Q-11`** — dùng cho nấc A: trước khi lập trình cửa sổ cầu, kiểm leaf BAR mà thiết bị **boot**
/// đã chiếm (nếu có). Không có getter này thì chỉ đọc được **nhãn** (`bar_base` trả PA dự phòng
/// ngay cả khi chưa gán), không phân biệt được "leaf còn trống" với "leaf đã có thiết bị".
pub fn assigned_bar(kind: VirtioKind) -> Option<u64> {
    match ASSIGNED_BAR[bar_leaf_index(kind) as usize].load(Ordering::Relaxed) {
        0 => None,
        pa => Some(pa),
    }
}

/// **`Q-11`** — `discover` tìm thiết bị `kind` **sau cầu** (bus 0..=1): cùng chính sách gán BAR/leaf
/// như [`init_for`] nhưng dải quét mở tới [`HOTPLUG_SCAN_BUSES`].
///
/// Đây là phần **nền tảng** của nấc A (không driver, không cấp động): thiết bị vừa được HMP
/// `device_add` nằm sau cầu, bus number do chính kernel lập trình trước khi gọi hàm này. Lỗi trả
/// [`PciFail`] có `stage` — caller in fail-closed, không PANIC.
pub fn discover_behind_bridge(kind: VirtioKind) -> Result<PciReport, PciFail> {
    let mut policy = policy(kind);
    policy.scan = ScanRange::new(HOTPLUG_SCAN_BUSES, SCAN_DEVICES, SCAN_FUNCTIONS);
    let out = discover(&mut EcamBus, &policy);
    // Cùng một nguồn ghi nhận PA đã gán với `init_for` ⇒ `bar_base`/`assigned_bar` đọc đúng leaf.
    record_assigned_bar(kind, &out);
    out
}

/// Quét bus/device, tìm **virtio-blk**, gán BAR và đọc capability (giữ API cũ của KT-72).
pub fn init() -> Result<PciReport, PciFail> {
    init_for(VirtioKind::Blk)
}

/// Quét bus/device cho **loại thiết bị** `kind`, gán BAR và đọc capability.
///
/// **`KT-715`** — PA mà `discover` vừa ghi được ghi lại vào ``ASSIGNED_BAR`` ⇒ [`bar_base`] trả
/// **đúng** PA nhãn của arena (BAR32 lẫn BAR64), không đoán.
pub fn init_for(kind: VirtioKind) -> Result<PciReport, PciFail> {
    let out = discover(&mut EcamBus, &policy(kind));
    record_assigned_bar(kind, &out);
    log_mmio64_consumption(&out);
    out
}

/// **`KT-422c`**/**`KT-694`** — gán BAR tại **leaf chỉ định** thay vì `bar_assign_base(kind)`.
///
/// Ảnh `product-all` dùng **6/6** khe `Untyped`; `fs_qemu` **dùng lại** cap `Untyped` Device của
/// netsrv (ô 39) nên leaf BAR của `virtio-blk` phải **dịch** sang leaf netsrv đã dùng. Kernel
/// gọi hàm này **sau** khi netsrv thoát: (1) dời `virtio-net` về leaf blk (`BAR_ASSIGN_BASE`,
/// net đã chết — BAR của nó không còn ai chạm), (2) gán `virtio-blk` tại leaf net — hai BAR
/// **rời nhau** (không chồng lấn). `base` phải nằm trong cửa sổ MMIO PCI (`discover` kiểm).
///
/// **`KT-694`** — `base` là PA trong **cửa sổ 32-bit** (chữ ký cũ): khi BAR đo được là
/// `Memory64`, PA được dời **cùng offset** sang cửa sổ MMIO64 runtime
/// ([`relocate_to_window64`]) — không gán PA 32-bit cho BAR64; cửa sổ 64 vắng ⇒ fail-closed
/// có tên `assign64-nowindow`. Caller có sẵn **cả hai** PA dùng [`init_for_at_bars`].
pub fn init_for_at(kind: VirtioKind, base: u64) -> Result<PciReport, PciFail> {
    init_for_at_bars(
        kind,
        AssignAt {
            mmio32: base,
            mmio64: relocate_to_window64(
                base,
                (
                    crate::platcfg::pci_mmio_base(),
                    crate::platcfg::pci_mmio_bytes(),
                ),
                pci_mmio64_window_base(),
            ),
        },
    )
}

/// **`KT-694`** — như [`init_for_at`] nhưng nhận **cả** PA 32-bit và PA 64-bit ([`AssignAt`]);
/// `discover` đo loại BAR của thiết bị rồi chọn đúng PA ([`select_assign_at`]): BAR32 → PA
/// 32-bit (hành vi cũ), BAR64 → PA 64-bit **chỉ khi** cửa sổ MMIO64 runtime khả dụng. Cửa sổ
/// vắng hoặc PA nằm ngoài cửa sổ ⇒ `discover` fail-closed **có tên**
/// (`assign64-nowindow`/`assign-outside`) — không ghi BAR, không đoán.
///
/// **`KT-715`** — cặp PA cho `kind` lấy **một nguồn** từ [`assign_at_for`] (leaf của `kind`
/// trong hai cửa sổ runtime); caller đọc nhãn arena qua [`bar_base`] để nhãn **luôn** bằng PA
/// đã gán. PA ghi lại sau `discover` vào ``ASSIGNED_BAR``.
pub fn init_for_at_bars(kind: VirtioKind, at: AssignAt) -> Result<PciReport, PciFail> {
    ASSIGN_AT_32.store(at.mmio32, Ordering::Relaxed);
    ASSIGN_AT_64.store(at.mmio64, Ordering::Relaxed);
    let mut policy = policy(kind);
    policy.assign.base = assign_at_base;
    let out = discover(&mut EcamBus, &policy);
    record_assigned_bar(kind, &out);
    log_mmio64_consumption(&out);
    out
}

/// PA ghi đè cho [`init_for_at`]/[`init_for_at_bars`] — **hai** giá trị (32-bit/64-bit), đặt
/// rồi dùng ngay trong cùng lời gọi (kernel đơn luồng ở đường boot; `discover` không gọi lại
/// `init_for_at*`).
static ASSIGN_AT_32: AtomicU64 = AtomicU64::new(0);
static ASSIGN_AT_64: AtomicU64 = AtomicU64::new(0);

/// **`KT-715`** — PA **đã gán** thật của từng `VirtioKind`, ô theo [`bar_leaf_index`] (6 loại);
/// `0` ⇔ chưa có lần gán thành công nào. Ghi ngay sau `discover` ở [`init_for`]/
/// [`init_for_at_bars`], đọc bởi [`bar_base`] — nhãn arena **luôn** khớp BAR đã ghi.
static ASSIGNED_BAR: [AtomicU64; 6] = [
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
];

/// **`KT-715`** — ghi PA đã gán khi `discover` thành công; lỗi/không thiết bị ⇒ **không** ghi
/// (`bar_base` giữ PA dự phòng, không nhãn rác).
fn record_assigned_bar(kind: VirtioKind, out: &Result<PciReport, PciFail>) {
    if let Ok(report) = out {
        ASSIGNED_BAR[bar_leaf_index(kind) as usize].store(report.bar_assigned, Ordering::Relaxed);
    }
}

/// `assign.base` là **fn pointer** (không bắt biến) nên giá trị đi qua static ở trên.
///
/// **`KT-694`** — chọn PA theo **loại BAR đã đo**: BAR32 giữ PA cũ; BAR64 dùng PA 64-bit
/// **chỉ khi** [`crate::platcfg::pci_mmio64_window_ok`], ngược lại trả `0` để `discover`
/// fail-closed `assign64-nowindow` (không gán PA ngoài cửa sổ).
fn assign_at_base(_kind: VirtioKind, bar_kind: BarKind) -> u64 {
    let at = AssignAt {
        mmio32: ASSIGN_AT_32.load(Ordering::Relaxed),
        mmio64: ASSIGN_AT_64.load(Ordering::Relaxed),
    };
    select_assign_at(bar_kind, at, crate::platcfg::pci_mmio64_window_ok()).unwrap_or_default()
}
