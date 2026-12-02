// SPDX-License-Identifier: MIT OR Apache-2.0
//! Quét **config space** PCI theo `(vendor,device)` **hoặc** `(class,subclass,prog_if)`.
//!
//! Vì sao **không** dùng `vifast_virtio::pcibus::discover`/`probe_assigned`: hai hàm đó đòi một
//! [`vifast_virtio::pci::VirtioKind`] và **bốn** capability virtio (common/notify/isr/device) —
//! NVMe (class `01/08/02`) không có bốn capability đó. Ở đây chỉ dùng phần **thuần** dùng chung
//! được: [`PciCfg`] (đọc/ghi config space) + [`ScanRange`] (dải quét) + các offset
//! `CFG_VENDOR_ID`/`CFG_CLASS`/… của [`vifast_virtio::pcibus`] (`D2-110A`: một nguồn quy tắc PCI).

use vifast_virtio::pci::{PciCfg, CFG_DEVICE_ID, CFG_VENDOR_ID};
use vifast_virtio::pcibus::{PciBus, ScanRange, CFG_CLASS, CFG_PROG_IF, CFG_SUBCLASS};

/// Địa chỉ một **function** PCI: `(bus, device, function)` — đủ để tính offset ECAM.
///
/// Không phải `u32` trần: kiểu riêng để không ai truyền nhầm `(bdf << 8)` hay `vendor<<16`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Bdf {
    /// Bus (0..=255).
    pub bus: u8,
    /// Device (0..=31).
    pub dev: u8,
    /// Function (0..=7).
    pub func: u8,
}

impl Bdf {
    /// `None` nếu `dev > 31` hoặc `func > 7` (ngoài không gian địa chỉ PCI) — fail-closed, không
    /// cắt bit im lặng.
    pub const fn new(bus: u8, dev: u8, func: u8) -> Option<Self> {
        if dev > 31 || func > 7 {
            return None;
        }
        Some(Self { bus, dev, func })
    }

    /// Mã 16 bit kiểu `(bus << 8) | (dev << 3) | func` (dạng `IOSpace.Attach`/`GetMsi` nhận —
    /// `spec/abi.toml [method_signature."IOSpace.Attach"]`: `args[1] >> 16 != 0 ⇒ InvalidArgument`,
    /// nên BDF **phải** nằm trong 16 bit thấp).
    pub const fn encode(self) -> u64 {
        ((self.bus as u64) << 8) | ((self.dev as u64) << 3) | (self.func as u64)
    }

    /// Offset trong cửa sổ ECAM của function này: `(bus << 20) | (dev << 15) | (func << 12)`.
    ///
    /// 4 KiB/function (256 B config space + phần mở rộng PCIe) — công thức PCIe §7.2.2.
    pub const fn ecam_offset(self) -> usize {
        ((self.bus as usize) << 20) | ((self.dev as usize) << 15) | ((self.func as usize) << 12)
    }
}

/// Tiêu chí khớp một function khi quét.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Match {
    /// Theo **danh tính thiết bị** (`vendor_id`/`device_id`).
    Ids { vendor: u16, device: u16 },
    /// Theo **lớp chức năng** (`class`/`subclass`/`prog_if`) — cách driver tổng quát tìm thiết bị
    /// mà không cần biết `device_id` (NVMe: `01/08/02`, `D2-274` §2).
    Class {
        class: u8,
        subclass: u8,
        prog_if: u8,
    },
}

impl Match {
    /// **NVMe** — `(class, subclass, prog_if) = (0x01, 0x08, 0x02)` (PCI Code and ID Assignment
    /// Spec: Mass Storage / Non-Volatile memory / NVMHCI).
    pub const NVME: Match = Match::Class {
        class: 0x01,
        subclass: 0x08,
        prog_if: 0x02,
    };

    /// `true` ⇔ function của `cfg` khớp tiêu chí. Đọc **đúng** trường cần: `Ids` không chạm
    /// `class` (0 phụ thuộc header type), `Class` không chạm `vendor`.
    pub fn matches<C: PciCfg>(self, cfg: &C) -> bool {
        match self {
            Match::Ids { vendor, device } => {
                cfg.read16(CFG_VENDOR_ID) == vendor && cfg.read16(CFG_DEVICE_ID) == device
            }
            Match::Class {
                class,
                subclass,
                prog_if,
            } => {
                cfg.read8(CFG_CLASS) == class
                    && cfg.read8(CFG_SUBCLASS) == subclass
                    && cfg.read8(CFG_PROG_IF) == prog_if
            }
        }
    }
}

/// Dải quét mặc định của một **host bridge** ECAM: 1 bus × 32 device × 8 function.
///
/// Cùng giá trị `SCAN_*` mà `vifast-plat-riscv64/src/pci.rs` dùng cho QEMU `virt` — nhưng đây là
/// **tham số do driver truyền**, không đọc hằng của nền tảng (U-mode không link kernel).
pub const SCAN: ScanRange = ScanRange::new(1, 32, 8);

/// Quét dải và trả function **đầu tiên** khớp `want` (0 nếu không có).
///
/// `0xFFFF` ở `vendor_id` = "không có function" (PCI §6.1) ⇒ bỏ qua **trước** khi so lớp, nên
/// một bus rỗng (QEMU không có NVMe) trả `None` nhanh và **không** khớp oan `class = 0xFF`.
pub fn find<B: PciBus>(bus: &mut B, want: Match, scan: ScanRange) -> Option<Bdf> {
    let mut b = 0u16;
    while b < scan.buses {
        let mut dev = 0u8;
        while dev < scan.devices {
            let mut func = 0u8;
            while func < scan.functions {
                let addr = Bdf::new(b as u8, dev, func)?;
                let cfg = bus.cfg(addr.bus, addr.dev, addr.func);
                if cfg.read16(CFG_VENDOR_ID) != 0xFFFF && want.matches(&cfg) {
                    return Some(addr);
                }
                // Function 0 không có ⇒ device chỉ có một function (PCI §6.1) ⇒ bỏ 7 function còn
                // lại của device đó, tránh 7× đọc rác trên mọi thiết bị vắng mặt.
                if func == 0 && cfg.read16(CFG_VENDOR_ID) == 0xFFFF {
                    func = scan.functions;
                } else {
                    func += 1;
                }
            }
            dev += 1;
        }
        b += 1;
    }
    None
}

// ---------------------------------------------------------------------------------------------
// Test host — bus giả từ một mảng config space
// ---------------------------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    /// Bus giả: mảng `u8` phẳng, offset = `(slot << 8)`, mỗi slot một config space 256 B của
    /// function `(dev, func)` với `bus = 0`.
    struct FakeBus {
        mem: std::vec::Vec<u8>,
    }

    impl FakeBus {
        fn new() -> Self {
            Self {
                mem: std::vec![0xFFu8; 32 * 8 * 256],
            }
        }

        /// Ghi `(vendor, device, class, subclass, prog_if)` cho function `(dev, func)`.
        fn add(&mut self, dev: u8, func: u8, vendor: u16, device: u16, class: (u8, u8, u8)) {
            let base = ((dev as usize) * 8 + func as usize) * 256;
            self.mem[base..base + 2].copy_from_slice(&vendor.to_le_bytes());
            self.mem[base + 2..base + 4].copy_from_slice(&device.to_le_bytes());
            self.mem[base + CFG_CLASS as usize] = class.0;
            self.mem[base + CFG_SUBCLASS as usize] = class.1;
            self.mem[base + CFG_PROG_IF as usize] = class.2;
        }
    }

    struct FakeCfg<'a> {
        mem: &'a mut [u8],
    }

    impl PciCfg for FakeCfg<'_> {
        fn read8(&self, off: u8) -> u8 {
            self.mem[off as usize]
        }

        fn read16(&self, off: u8) -> u16 {
            u16::from_le_bytes([self.mem[off as usize], self.mem[off as usize + 1]])
        }

        fn read32(&self, off: u8) -> u32 {
            let mut buf = [0u8; 4];
            buf.copy_from_slice(&self.mem[off as usize..off as usize + 4]);
            u32::from_le_bytes(buf)
        }

        fn write32(&mut self, off: u8, value: u32) {
            self.mem[off as usize..off as usize + 4].copy_from_slice(&value.to_le_bytes());
        }
    }

    impl PciBus for FakeBus {
        type Cfg<'a> = FakeCfg<'a>;

        fn cfg(&mut self, _bus: u8, dev: u8, func: u8) -> FakeCfg<'_> {
            let base = ((dev as usize) * 8 + func as usize) * 256;
            FakeCfg {
                mem: &mut self.mem[base..base + 256],
            }
        }
    }

    /// (1) **Quét theo `(vendor,device)`** — thấy đúng function, và bus rỗng trả `None` (không
    /// khớp oan `0xFFFF`).
    #[test]
    fn scan_ids_thay_dung_function() {
        let mut bus = FakeBus::new();
        bus.add(3, 0, 0x1b36, 0x0010, (0x02, 0x00, 0x00));
        // Device **nhiều function**: function 0 phải có mặt thì function 1 mới được quét (PCI
        // §6.1: function 0 vắng ⇒ device chỉ có một function, 7 ô còn lại bị bỏ).
        bus.add(4, 0, 0x8086, 0x0001, (0x06, 0x00, 0x00));
        bus.add(4, 1, 0x0abc, 0x1234, (0x01, 0x08, 0x02));
        let want = Match::Ids {
            vendor: 0x0abc,
            device: 0x1234,
        };
        assert_eq!(
            find(&mut bus, want, SCAN),
            Some(Bdf::new(0, 4, 1).expect("bdf hợp lệ"))
        );
        // Không có ⇒ `None`; `0xFFFF` không khớp oan một `Match::Class{class: 0xFF,..}`.
        let miss = Match::Ids {
            vendor: 0x1af4,
            device: 0x1000,
        };
        assert_eq!(find(&mut bus, miss, SCAN), None);
        let any_ff = Match::Class {
            class: 0xFF,
            subclass: 0xFF,
            prog_if: 0xFF,
        };
        assert_eq!(
            find(&mut bus, any_ff, SCAN),
            None,
            "0xFFFF không phải thiết bị"
        );
    }

    /// (2) **Quét theo lớp** — NVMe `01/08/02` khớp; cùng `class`/`subclass` nhưng `prog_if`
    /// khác **không** khớp (đúng trường, không "gần đúng").
    #[test]
    fn scan_class_thay_nvme_va_khong_khop_gan_dung() {
        let mut bus = FakeBus::new();
        bus.add(5, 0, 0x15ad, 0x07b0, (0x01, 0x08, 0x01));
        bus.add(6, 0, 0x1b36, 0x0010, (0x01, 0x08, 0x02));
        assert_eq!(
            find(&mut bus, Match::NVME, SCAN),
            Some(Bdf::new(0, 6, 0).expect("bdf")),
            "prog_if 0x01 (không phải NVMe) phải bị bỏ qua"
        );
        // Cùng `class`/`subclass` nhưng `prog_if` khác ⇒ `None` (không "gần đúng").
        let mut only_ahci = FakeBus::new();
        only_ahci.add(7, 0, 0x8086, 0x2829, (0x01, 0x08, 0x01));
        assert_eq!(find(&mut only_ahci, Match::NVME, SCAN), None);
    }
}
