// SPDX-License-Identifier: MIT OR Apache-2.0
//! `Ecam` — cửa sổ config space PCIe của U-mode, trên [`MmioRegion`] (`KT-420d`: **0 `unsafe`**).
//!
//! # Hợp đồng với kernel
//!
//! Kernel cấp cap `Frame` 2 MiB của ECAM ở ô [`BootCaps::pci_ecam`](crate::BootCaps::pci_ecam)
//! (`add_boot_frame(ECAM_BASE, 21)`, `D2-274` §2). Driver:
//!
//! 1. `Frame.GetAddress(pci_ecam)` ⇒ **PA thật** của ECAM (`KT-420e`; không hardcode `0x3000_0000`);
//! 2. `Frame.Map(pci_ecam, self_vspace, va, R|W|U|DEVICE)` ⇒ 2 MiB ở `va`;
//! 3. `Ecam::new(MmioRegion::new(va, 2 MiB)?)` ⇒ quét bằng [`crate::find`].
//!
//! # Vì sao `EcamCfg` đọc/ghi qua `MmioRegion` **từng** truy cập
//!
//! `MmioRegion` kiểm **biên + căn lề** trước mỗi lần chạm (trả `Err` chứ không UB). Ở đây offset
//! config space là `(bdf_offset + reg)`; nếu ngoài 2 MiB thì `MmioRegion` trả
//! [`vifast_user_abi::MmioError`] và ta trả `0xFF`/bỏ ghi (giá trị "không có thiết bị" của PCI) —
//! **không** panic, **không** chạm ngoài cửa sổ.

use vifast_user_abi::mmio::{MmioError, MmioRegion};

use crate::error::DriverError;
use crate::scan::{find, Bdf, Match, SCAN};
use vifast_virtio::pci::PciCfg;
use vifast_virtio::pcibus::ScanRange;

/// Cửa sổ ECAM 2 MiB — **đúng** cỡ `add_boot_frame(ECAM_BASE, 21)` (`size_bits = 21`) và
/// `vifast_plat_riscv64::pci::ECAM_MAP_BYTES`; khai ở driver để không phụ thuộc crate kernel.
pub const ECAM_BYTES: usize = 2 << 20;

/// Cửa sổ config space PCIe (2 MiB) trên một [`MmioRegion`] đã map `Device RW U`.
#[derive(Clone, Copy, Debug)]
pub struct Ecam {
    region: MmioRegion,
}

impl Ecam {
    /// Từ một cửa sổ MMIO **đã** map. `Err(NotSupported)` nếu cửa sổ nhỏ hơn [`ECAM_BYTES`]
    /// (thiếu bus ⇒ quét ra thiết bị ma — fail-closed, không đoán).
    pub fn new(region: MmioRegion) -> Result<Self, DriverError> {
        if region.len() < ECAM_BYTES {
            return Err(DriverError::NotSupported);
        }
        Ok(Self { region })
    }

    /// Cửa sổ (đọc lại để in evidence/chẩn đoán).
    pub const fn region(&self) -> MmioRegion {
        self.region
    }

    /// Truy cập config space của **một** function: `EcamCfg` giữ `(region, bdf_offset)`.
    pub fn cfg(&self, bdf: Bdf) -> EcamCfg<'_> {
        EcamCfg {
            region: &self.region,
            base: bdf.ecam_offset(),
        }
    }

    /// Quét **toàn** dải [`SCAN`] tìm function khớp `want` — trả `None` nếu bus rỗng (QEMU
    /// `product` không có NVMe ⇒ `found=0`, hợp lệ).
    pub fn find(&self, want: Match) -> Option<Bdf> {
        self.find_in(want, SCAN)
    }

    /// Quét dải tuỳ chọn (`ScanRange` do caller quyết — không đọc hằng của nền tảng).
    pub fn find_in(&self, want: Match, scan: ScanRange) -> Option<Bdf> {
        let mut bus = EcamBus { ecam: self };
        find(&mut bus, want, scan)
    }

    /// `(vendor, device, class_rev)` của `bdf` — ba trường evidence mà chương trình in ra
    /// (không cần import `PciCfg` ở chương trình).
    pub fn ids(&self, bdf: Bdf) -> (u16, u16, u32) {
        let cfg = self.cfg(bdf);
        (
            cfg.read16(vifast_virtio::pci::CFG_VENDOR_ID),
            cfg.read16(vifast_virtio::pci::CFG_DEVICE_ID),
            cfg.read32(vifast_virtio::pcibus::CFG_REVISION),
        )
    }

    /// `(base hiện tại, Bar)` của BAR thứ `index` của `bdf`.
    pub fn bar(&self, bdf: Bdf, index: u8) -> Option<(u64, vifast_virtio::pci::Bar)> {
        let mut cfg = self.cfg(bdf);
        crate::bar::bar_of(&mut cfg, index)
    }
}

/// `PciBus` trên một [`Ecam`] — để dùng **chung** vòng quét với [`vifast_virtio::pcibus`].
struct EcamBus<'a> {
    ecam: &'a Ecam,
}

impl vifast_virtio::pcibus::PciBus for EcamBus<'_> {
    type Cfg<'b>
        = EcamCfg<'b>
    where
        Self: 'b;

    fn cfg(&mut self, bus: u8, dev: u8, func: u8) -> EcamCfg<'_> {
        // `find` đã kiểm `dev`/`func` qua `Bdf::new`; đây là đường phòng thủ (bus > 255 không xảy
        // ra vì `u8`), nên `unwrap_or` về BDF 0 chỉ khi tham số không hợp lệ — vòng quét không
        // bao giờ đi tới đó.
        let bdf = Bdf::new(bus, dev.min(31), func.min(7)).unwrap_or(Bdf {
            bus,
            dev: 0,
            func: 0,
        });
        self.ecam.cfg(bdf)
    }
}

/// Truy cập config space **một** function qua [`MmioRegion`] (`PciCfg`).
pub struct EcamCfg<'a> {
    region: &'a MmioRegion,
    base: usize,
}

impl EcamCfg<'_> {
    /// Đọc 32 bit ở `off` trong config space; ngoài cửa sổ/không căn ⇒ `0xFFFF_FFFF` (đúng giá
    /// trị "không có thiết bị" — vòng quét bỏ qua, không panic).
    const NO_DEVICE: u32 = 0xFFFF_FFFF;

    fn read32_at(&self, off: u8) -> u32 {
        match self.region.read_u32(self.base + off as usize) {
            Ok(v) => v,
            Err(MmioError::Alignment) | Err(MmioError::InvalidArgument) => Self::NO_DEVICE,
        }
    }
}

impl PciCfg for EcamCfg<'_> {
    fn read8(&self, off: u8) -> u8 {
        let word = self.read32_at(off & !0x3);
        (word >> ((off & 0x3) * 8)) as u8
    }

    fn read16(&self, off: u8) -> u16 {
        let word = self.read32_at(off & !0x3);
        (word >> ((off & 0x2) * 8)) as u16
    }

    fn read32(&self, off: u8) -> u32 {
        self.read32_at(off)
    }

    fn write32(&mut self, off: u8, value: u32) {
        // Ghi **hỏng/ngoài cửa sổ** bị bỏ (không panic): BAR không đổi ⇒ `bar_of` trả `None` và
        // driver báo lỗi thay vì tiếp tục với giá trị rác.
        let _ = self.region.write_u32(self.base + off as usize, value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `Ecam::new` **fail-closed** trên cửa sổ nhỏ hơn 2 MiB (thiếu bus) và `Bdf::ecam_offset`
    /// đúng công thức PCIe §7.2.2. Ca này **không** dựng `MmioRegion` (cần phần cứng) — chỉ kiểm
    /// phần thuần sinh ra từ nó.
    #[test]
    fn ecam_bdf_offset_va_co_cua_so() {
        assert_eq!(ECAM_BYTES, 2 << 20);
        // (bus 0, dev 0, func 0) ⇒ 0; (0, 0, 1) ⇒ 0x1000; (0, 1, 0) ⇒ 0x8000; (1, 0, 0) ⇒ 0x10_0000.
        assert_eq!(Bdf::new(0, 0, 0).expect("bdf").ecam_offset(), 0);
        assert_eq!(Bdf::new(0, 0, 1).expect("bdf").ecam_offset(), 0x1000);
        assert_eq!(Bdf::new(0, 1, 0).expect("bdf").ecam_offset(), 0x8000);
        assert_eq!(Bdf::new(1, 0, 0).expect("bdf").ecam_offset(), 0x10_0000);
        // Bus 1 nằm **trong** cửa sổ 2 MiB (2 bus × 1 MiB) nhưng QEMU `virt` chỉ có bus 0.
        assert!(Bdf::new(1, 31, 7).expect("bdf").ecam_offset() < ECAM_BYTES);
        // Mã hoá 16 bit cho `IOSpace.Attach`: `(bus<<8)|(dev<<3)|func` và **luôn** < 0x1_0000.
        let bdf = Bdf::new(0, 6, 0).expect("bdf");
        assert_eq!(bdf.encode(), 0x30);
        assert!(Bdf::new(255, 31, 7).expect("bdf").encode() < 0x1_0000);
    }
}
