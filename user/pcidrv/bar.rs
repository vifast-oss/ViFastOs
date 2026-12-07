// SPDX-License-Identifier: MIT OR Apache-2.0
//! Đo **BAR** của một function — không chép lại quy tắc PCI §6.2.5.1.
//!
//! Dùng [`vifast_virtio::pcibus::probe_bar`] (ghi `0xFFFF_FFFF` rồi đọc mask, **khôi phục** giá trị
//! cũ — bắt buộc với firmware `x64` đã gán BAR) và [`vifast_virtio::pcibus::choose_bar`] (chọn
//! BAR memory **lớn nhất** — modern virtio/NVMe đều ở BAR lớn). Trả cả `base` **hiện tại** để
//! driver quyết định map BAR firmware hay tự gán (rv/a64 kernel tự gán 6 leaf 2 MiB).

use vifast_virtio::pci::{Bar, PciCfg};
use vifast_virtio::pcibus::{choose_bar, probe_bar};

/// Số BAR của header kiểu 0 (`spec` PCI: 6 thanh ghi 32 bit ở `0x10..0x28`).
pub const BAR_COUNT: u8 = 6;

/// `(base hiện tại, Bar)` của BAR thứ `index`; `None` nếu BAR I/O, không cài (mask 0) hoặc mask
/// rác (không phải luỹ thừa 2) — **không** đoán cỡ.
pub fn bar_of<C: PciCfg>(cfg: &mut C, index: u8) -> Option<(u64, Bar)> {
    if index >= BAR_COUNT {
        return None;
    }
    probe_bar(cfg, index)
}

/// BAR memory **lớn nhất** của function (`choose_bar` của crate thuần): `(index, kind, size)`.
pub fn bar_of_any<C: PciCfg>(cfg: &mut C) -> Option<(u8, vifast_virtio::pci::BarKind, u64)> {
    choose_bar(cfg)
}

#[cfg(test)]
mod tests {
    use super::*;
    use vifast_virtio::pci::BarKind;

    /// Config space giả 256 B (64 word 32 bit) — **mô phỏng đúng quy tắc BAR của QEMU**: ghi
    /// `0xFFFF_FFFF` vào một word ⇒ lần đọc kế trả **mask** của word đó; ghi lại giá trị thật ⇒
    /// đọc ra giá trị thật (tức `probe_bar` phải **khôi phục** được BAR firmware).
    struct Cfg {
        words: [u32; 64],
        masks: [u32; 64],
        probed: [bool; 64],
    }

    impl Cfg {
        fn new() -> Self {
            Self {
                words: [0u32; 64],
                masks: [0u32; 64],
                probed: [false; 64],
            }
        }

        /// Đặt giá trị **thật** + mask đọc-lại của word tại `off`.
        fn install(&mut self, off: u8, value: u32, mask: u32) {
            let i = off as usize / 4;
            self.words[i] = value;
            self.masks[i] = mask;
        }
    }

    impl PciCfg for Cfg {
        fn read8(&self, off: u8) -> u8 {
            self.read32(off & !3).to_le_bytes()[(off & 3) as usize]
        }

        fn read16(&self, off: u8) -> u16 {
            let word = self.read32(off & !3).to_le_bytes();
            let i = (off & 3) as usize;
            u16::from_le_bytes([word[i], word[i + 1]])
        }

        fn read32(&self, off: u8) -> u32 {
            let i = off as usize / 4;
            if self.probed[i] {
                self.masks[i]
            } else {
                self.words[i]
            }
        }

        fn write32(&mut self, off: u8, value: u32) {
            let i = off as usize / 4;
            if value == u32::MAX {
                self.probed[i] = true;
            } else {
                self.words[i] = value;
                self.probed[i] = false;
            }
        }
    }

    /// **BAR0 64 bit**: mask hai thanh ghi ⇒ `Memory64`, `size = 16 KiB`, `base` ghép đủ 64 bit;
    /// sau khi đo, `probe_bar` **khôi phục** nguyên giá trị (bắt buộc với BAR firmware `x64`).
    /// Ca phụ: `index` ngoài dải và BAR I/O ⇒ `None` (không đoán).
    #[test]
    fn bar0_64_bit_do_dung_co_va_base() {
        let mut cfg = Cfg::new();
        // BAR0 (64 bit): base 0x0000_0000_4000_0000, cỡ 16 KiB ⇒ mask thấp 0xFFFF_C004 (bit
        // thuộc tính 0b100 = 64-bit), mask cao 0xFFFF_FFFF.
        cfg.install(0x10, 0x4000_0004, 0xFFFF_C004);
        cfg.install(0x14, 0x0000_0000, 0xFFFF_FFFF);
        let (base, bar) = bar_of(&mut cfg, 0).expect("BAR0 64-bit đo được");
        assert_eq!(base, 0x0000_0000_4000_0000, "base ghép đủ 64 bit");
        assert_eq!(bar.kind, BarKind::Memory64);
        assert_eq!(bar.size, 16 * 1024, "mask 16 KiB");
        assert!(bar.occupies_two(), "BAR 64 bit chiếm hai thanh ghi");
        // Giá trị **khôi phục** sau khi đo: đọc lại = base gốc (không để mask lại trên BAR).
        assert_eq!(cfg.read32(0x10), 0x4000_0004, "probe phải khôi phục BAR0");
        assert_eq!(cfg.read32(0x14), 0x0000_0000, "probe phải khôi phục BAR1");
        // Ngoài dải BAR của header kiểu 0 ⇒ `None`.
        assert_eq!(bar_of(&mut cfg, BAR_COUNT), None);
        // BAR I/O (bit 0 = 1) ⇒ `None` (K6/W9 không dùng BAR I/O).
        cfg.install(0x18, 0x0000_C001, 0);
        assert_eq!(bar_of(&mut cfg, 2), None);
    }

    /// **`KT-420f`** — BAR 32-bit **đa kích thước**: 4 KiB (BAR2) và 64 KiB (BAR3) đo **đúng cỡ**
    /// + đúng base, `probe_bar` khôi phục nguyên giá trị firmware đã gán (x64: SeaBIOS gán trước),
    /// và `choose_bar` chọn BAR **lớn nhất** (64 KiB) — đường `pcidrv` của driver W9 dùng.
    #[test]
    fn bar_32_bit_4k_va_64k_do_dung_co_khoi_phuc() {
        let mut cfg = Cfg::new();
        // BAR2 = 4 KiB @ 0xFD00_0000 (mask 0xFFFF_F000); BAR3 = 64 KiB @ 0xFD80_0000
        // (mask 0xFFFF_0000). Cả hai là BAR memory 32-bit (bit 2 = 0).
        cfg.install(0x18, 0xFD00_0000, 0xFFFF_F000);
        cfg.install(0x1C, 0xFD80_0000, 0xFFFF_0000);

        let (base4k, bar4k) = bar_of(&mut cfg, 2).expect("BAR2 4 KiB đo được");
        assert_eq!(base4k, 0xFD00_0000, "base 32-bit giữ đúng");
        assert_eq!(bar4k.kind, BarKind::Memory32);
        assert_eq!(bar4k.size, 4 * 1024, "mask 4 KiB");
        assert!(!bar4k.occupies_two(), "BAR 32 bit chỉ chiếm một thanh ghi");

        let (base64k, bar64k) = bar_of(&mut cfg, 3).expect("BAR3 64 KiB đo được");
        assert_eq!(base64k, 0xFD80_0000);
        assert_eq!(bar64k.kind, BarKind::Memory32);
        assert_eq!(bar64k.size, 64 * 1024, "mask 64 KiB");

        // Khôi phục **nguyên** giá trị firmware sau khi đo (bắt buộc: ghi đè BAR là phá thiết bị).
        assert_eq!(cfg.read32(0x18), 0xFD00_0000, "probe phải khôi phục BAR2");
        assert_eq!(cfg.read32(0x1C), 0xFD80_0000, "probe phải khôi phục BAR3");

        // `choose_bar` chọn BAR **lớn nhất** trong các BAR memory đo được (64 KiB > 4 KiB).
        let (index, kind, size) = bar_of_any(&mut cfg).expect("phải chọn được BAR lớn nhất");
        assert_eq!((index, kind, size), (3, BarKind::Memory32, 64 * 1024));
    }
}
