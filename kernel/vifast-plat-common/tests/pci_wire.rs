// SPDX-License-Identifier: MIT OR Apache-2.0
//! Test **host** cho [`vifast_plat_common::pci_wire`] — wire PCI ECAM/BAR (`KT-423i`).
//!
//! ```text
//! cargo test --manifest-path v2/kernel/Cargo.toml -p vifast-plat-common --test pci_wire
//! ```
//!
//! Cùng khuôn `vifast-plat-aarch64/tests/pci.rs`: phần **thuần** (mask → cỡ BAR, capability
//! list, tìm chồng lấn) được chốt trên mảng 256 byte mô phỏng quy tắc BAR của QEMU trước khi
//! chạm phần cứng (D2-05). Nguồn logic: `v2/lib/vifast-virtio/tests/logic.rs` (KT-72) — chép
//! nguyên kỳ vọng, không nới ngưỡng.

#![allow(clippy::assertions_on_constants)]

use vifast_plat_common::pci_wire::*;

/// 256 byte config space của một function PCI, mô phỏng quy tắc BAR của QEMU:
/// ghi `0xffff_ffff` ⇒ đọc lại mask cỡ (bit thuộc tính giữ nguyên); ghi địa chỉ ⇒ lưu địa chỉ.
struct FakeCfg {
    bytes: [u8; 256],
    bar_mask: [u32; 6],
}

impl FakeCfg {
    fn new() -> Self {
        Self {
            bytes: [0u8; 256],
            bar_mask: [0u32; 6],
        }
    }

    fn set16(&mut self, off: u8, value: u16) {
        let i = off as usize;
        self.bytes[i..i + 2].copy_from_slice(&value.to_le_bytes());
    }
    fn set32(&mut self, off: u8, value: u32) {
        let i = off as usize;
        self.bytes[i..i + 4].copy_from_slice(&value.to_le_bytes());
    }
    fn set8(&mut self, off: u8, value: u8) {
        self.bytes[off as usize] = value;
    }
    /// Ghi một vendor capability (16 byte) tại `at`.
    fn cap(&mut self, at: u8, cfg_type: u8, bar: u8, offset: u32, length: u32, next: u8) {
        self.set8(at, CAP_ID_VENDOR);
        self.set8(at + 1, next);
        self.set8(at + 2, 16);
        self.set8(at + 3, cfg_type);
        self.set8(at + 4, bar);
        self.set32(at + 8, offset);
        self.set32(at + 12, length);
    }
}

impl PciCfg for FakeCfg {
    fn read8(&self, off: u8) -> u8 {
        self.bytes[off as usize]
    }
    fn read16(&self, off: u8) -> u16 {
        let i = off as usize;
        u16::from_le_bytes([self.bytes[i], self.bytes[i + 1]])
    }
    fn read32(&self, off: u8) -> u32 {
        let i = off as usize;
        u32::from_le_bytes([
            self.bytes[i],
            self.bytes[i + 1],
            self.bytes[i + 2],
            self.bytes[i + 3],
        ])
    }
    fn write32(&mut self, off: u8, value: u32) {
        // **`Q-11`** — thanh ghi **không phải BAR** (command/bus/cửa sổ cầu/slot) chỉ cần lưu
        // nguyên giá trị: trước đây nhánh dưới tính `(off - CFG_BAR0)` cho mọi offset nên
        // `write32(CFG_COMMAND, …)` tràn u8 ở test mới.
        if !(CFG_BAR0..CFG_BAR0 + 24).contains(&off) {
            self.set32(off, value);
            return;
        }
        let index = ((off - CFG_BAR0) / 4) as usize;
        if index < 6 && value == 0xffff_ffff {
            // QEMU: ghi toàn 1 ⇒ BAR giữ bit thuộc tính, phần còn lại là mask cỡ.
            let attr = self.bar_mask[index] & 0xf;
            self.set32(off, (self.bar_mask[index] & !0xf) | attr);
            return;
        }
        // Ghi địa chỉ (hoặc khôi phục giá trị cũ): lưu nguyên, đọc lại đúng như đã ghi.
        self.set32(off, value);
    }
}

/// Config space của virtio-blk hiện đại: BAR0 = I/O legacy (0x1000), BAR4 = 64-bit
/// prefetchable 0x4000 (common/isr/device/notify, mỗi cái 4 KiB).
fn virtio_blk_cfg() -> FakeCfg {
    let mut c = FakeCfg::new();
    c.set16(CFG_VENDOR_ID, VENDOR_VIRTIO);
    c.set16(CFG_DEVICE_ID, VIRTIO_BLK_MODERN);
    c.set16(CFG_STATUS, STATUS_CAP_LIST);
    c.set8(CFG_CAP_PTR, 0x40);
    c.bar_mask = [0xffff_ff01, 0xffff_f00c, 0, 0, 0xffff_c00c, 0xffff_ffff];
    // BAR0 = I/O bar (bit 0 = 1) ⇒ `choose_bar` bỏ qua.
    c.set32(CFG_BAR0, 0x1);
    // BAR 4 (offset 0x20) là 64-bit (bit 2:1 = 10), địa chỉ chưa gán; BAR5 là nửa cao.
    c.set32(0x20, 0x4);
    c.set32(0x24, 0);
    // Capability list: common 0x40 → notify 0x60 → device 0x80 → isr 0xa0.
    c.cap(0x40, 1, 4, 0x0000, 0x1000, 0x60);
    c.cap(0x60, 2, 4, 0x3000, 0x1000, 0x80);
    c.set8(0x62, 20); // cap_len của notify = 20 (có notify_off_multiplier)
    c.set32(0x70, 4); // notify_off_multiplier (cap + 16)
    c.cap(0x80, 4, 4, 0x2000, 0x1000, 0xa0);
    c.cap(0xa0, 3, 4, 0x1000, 0x1000, 0);
    c
}

#[test]
fn bar_mask_thanh_co_va_kieu() {
    // BAR 64-bit prefetchable, cỡ 0x4000: ghi 0xffff_ffff vào CẢ HAI dword ⇒ mask
    // 0xffff_ffff_ffff_c00c (đúng thứ tự driver làm khi probe).
    let bar = bar_probe(4, 0xffff_c00c, 0xffff_ffff).expect("mask hop le");
    assert_eq!(bar.kind, BarKind::Memory64);
    assert_eq!(bar.size, 0x4000);
    assert!(bar.prefetchable);
    // BAR I/O cỡ 0x100: mask 0xffff_ff01 ⇒ giữ bit 0 = 1.
    let io = bar_probe(0, 0xffff_ff01, 0).expect("io hop le");
    assert_eq!(io.kind, BarKind::Io);
    assert_eq!(io.size, 0x100);
    // BAR 32-bit memory cỡ 0x1000.
    let mem = bar_probe(1, 0xffff_f000, 0).expect("mem hop le");
    assert_eq!(mem.kind, BarKind::Memory32);
    assert_eq!(mem.size, 0x1000);
    // Mask 0 (không implement BAR) ⇒ None, không panic.
    assert_eq!(bar_probe(2, 0, 0), None);
    // Mask không đúng dạng (0xdead_beef) ⇒ None (không đoán cỡ).
    assert_eq!(bar_probe(3, 0xdead_beef, 0), None);
}

#[test]
fn nhan_dien_thiet_bi_theo_vendor_device() {
    let cfg = virtio_blk_cfg();
    assert_eq!(cfg.read16(CFG_VENDOR_ID), VENDOR_VIRTIO);
    assert_eq!(cfg.read16(CFG_DEVICE_ID), VIRTIO_BLK_MODERN);
    assert!(VirtioKind::Blk.matches(VENDOR_VIRTIO, VIRTIO_BLK_MODERN));
    assert!(VirtioKind::Blk.matches(VENDOR_VIRTIO, VIRTIO_BLK_MODERN_ONLY));
    assert!(
        !VirtioKind::Blk.matches(VENDOR_VIRTIO, VIRTIO_NET_MODERN),
        "0x1000 không phải virtio-blk"
    );
    assert!(
        !VirtioKind::Blk.matches(0x1b36, 0x0008),
        "host bridge không phải virtio-blk"
    );
    // Sáu loại thiết bị, mỗi loại một cặp id — không lẫn loại.
    assert!(VirtioKind::Console.matches(VENDOR_VIRTIO, 0x1003));
    assert!(VirtioKind::Net.matches(VENDOR_VIRTIO, 0x1041));
    assert!(VirtioKind::Input.matches(VENDOR_VIRTIO, 0x1052));
    assert!(VirtioKind::Gpu.matches(VENDOR_VIRTIO, 0x1010));
    assert!(VirtioKind::Rng.matches(VENDOR_VIRTIO, 0x1005));
    assert_eq!(VirtioKind::Rng.name(), "rng");
}

#[test]
fn capability_du_bon_loai_va_multiplier() {
    let mut cfg = virtio_blk_cfg();
    let caps = parse_caps(&cfg).expect("cap list hop le");
    assert_eq!(caps.common.cap_type, CapType::Common);
    assert_eq!(caps.common.offset, 0x0000);
    assert_eq!(caps.notify.cap_type, CapType::Notify);
    assert_eq!(caps.notify.offset, 0x3000);
    assert_eq!(caps.device.offset, 0x2000);
    assert_eq!(caps.isr.offset, 0x1000);
    assert_eq!(caps.notify_off_multiplier, 4);
    assert_eq!(caps.bar, 4);
    assert!(caps_fit(&caps, 0x4000));
    // Cap list gãy (next trỏ vào chính nó) ⇒ Err, không treo vòng lặp.
    cfg.set8(0x40 + 1, 0x40);
    assert!(matches!(parse_caps(&cfg), Err(PciError::CapLoop)));
    // Thiếu capability device ⇒ Err (không đoán offset).
    let mut c2 = virtio_blk_cfg();
    c2.set8(0x80 + 3, 5); // PCI_CFG, không phải DEVICE
    assert!(matches!(parse_caps(&c2), Err(PciError::CapMissing)));
}

#[test]
fn chon_bar_lon_nhat_va_do_khoi_phuc() {
    let mut cfg = virtio_blk_cfg();
    // BAR4 64-bit cỡ 0x4000 là memory lớn nhất; BAR0 I/O bị bỏ qua.
    assert_eq!(choose_bar(&mut cfg), Some((4, BarKind::Memory64, 0x4000)));
    // `probe_bar` khôi phục nguyên giá trị cũ sau khi đo (không phá cấu hình firmware).
    let before = cfg.read32(0x20);
    let (base, bar) = probe_bar(&mut cfg, 4).expect("bar 4 do duoc");
    assert_eq!(base, 0);
    assert_eq!(bar.size, 0x4000);
    assert_eq!(cfg.read32(0x20), before);
}

#[test]
fn first_conflict_bat_chong_lan_va_cho_phep_ke_nhau() {
    let other = [(0x4000_0000u64, 0x4000u64)];
    let reserved = [(0x8000_0000u64, 0x1000u64)];
    assert_eq!(
        first_conflict(0x4000_2000, 0x4000, &other, &reserved),
        Some(CONFLICT_OTHER_BAR)
    );
    assert_eq!(
        first_conflict(0x8000_0000, 0x1000, &other, &reserved),
        Some(CONFLICT_RESERVED)
    );
    assert_eq!(first_conflict(0x4000_4000, 0x4000, &other, &reserved), None);
    assert_eq!(
        first_conflict(0x4000_0000, 0, &other, &reserved),
        Some(CONFLICT_RESERVED)
    );
}

// ---------------------------------------------------------------------------------------------
// **`Q-11`** — PCIe native hotplug: đọc slot capability + mã hoá cửa sổ cầu (nấc A).
//
// Fixture mô phỏng **đúng byte** mà QEMU `pcie-root-port` (PCIe cap ở 0x40, có Slot Implemented,
// port type 4, HPC+HPS, physical slot 1) và cầu sau `pci_bridge_reset` (base = 0xfff0, limit = 0
// ⇒ cửa sổ **tắt**) đọc ra. Phép kiểm chốt phần **thuần** trước khi chạm ECAM thật (D2-05).
// ---------------------------------------------------------------------------------------------

/// Config space 64 byte kiểu 1: PCIe cap tại 0x40 có slot (root port, HPC).
fn root_port_cfg() -> FakeCfg {
    let mut c = FakeCfg::new();
    c.set16(CFG_VENDOR_ID, 0x1b36); // Red Hat
    c.set16(CFG_DEVICE_ID, 0x000c); // qemu-xhci-less: pcie-root-port
    c.set8(CFG_HEADER_TYPE, HEADER_TYPE_BRIDGE);
    c.set16(CFG_STATUS, STATUS_CAP_LIST);
    c.set8(CFG_CAP_PTR, 0x40);
    // Như `pci_bridge_reset` + `pci_bridge_disable_base_limit`: cửa sổ tắt (limit < base).
    c.set16(CFG_MEMORY_BASE, 0xfff0);
    c.set16(CFG_MEMORY_LIMIT, 0x0000);
    c.set16(CFG_PREF_MEMORY_BASE, 0xfff0);
    c.set16(CFG_PREF_MEMORY_LIMIT, 0x0000);
    // PCIe capability: flags = Slot Implemented | port type 4 (root port).
    c.set8(0x40, CAP_ID_PCIE);
    c.set8(0x41, 0);
    c.set16(
        0x40 + PCIE_FLAGS,
        PCIE_FLAGS_SLOT | (u16::from(PCIE_PORT_TYPE_ROOT) << 4),
    );
    c.set32(
        0x40 + PCIE_SLOT_CAP,
        SLOT_CAP_HPC | SLOT_CAP_HPS | (1u32 << SLOT_CAP_PSN_SHIFT),
    );
    c.set16(0x40 + PCIE_SLOT_CTL, 0);
    c.set16(0x40 + PCIE_SLOT_STA, SLOT_STA_PDS | SLOT_STA_PDC);
    c.set16(0x40 + PCIE_LINK_STATUS, LINK_STA_DLLLA);
    c
}

#[test]
fn doc_slot_pcie_cua_root_port() {
    let cfg = root_port_cfg();
    assert_eq!(find_cap(&cfg, CAP_ID_PCIE), Ok(0x40));
    let slot = read_pcie_slot(&cfg).expect("pcie cap hop le");
    assert!(slot.slot_implemented());
    assert!(slot.root_port(), "port type phai la root port (4)");
    assert!(slot.hotplug_capable(), "HPC phai bat");
    assert!(slot.hotplug_surprise(), "HPS phai bat");
    assert_eq!(slot.physical_slot(), 1);
    assert!(slot.presence(), "PDS phai doc ra 1");
    assert!(slot.link_active(), "DLLLA phai doc ra 1");
    assert_eq!(read_slot_status(&cfg), Ok(SLOT_STA_PDS | SLOT_STA_PDC));
    // Không có cap PCIe nào ⇒ `CapMissing`, không đoán offset.
    let mut plain = virtio_blk_cfg();
    assert_eq!(find_cap(&plain, CAP_ID_PCIE), Err(PciError::CapMissing));
    // Bật HPIE|PDCE: đọc lại phải thấy cả hai bit.
    let mut cfg = root_port_cfg();
    let ctl = enable_slot_hotplug(&mut cfg).expect("slot control ghi duoc");
    assert_eq!(
        ctl & (SLOT_CTL_HPIE | SLOT_CTL_PDCE),
        SLOT_CTL_HPIE | SLOT_CTL_PDCE
    );
    assert_eq!(
        cfg.read16(0x40 + PCIE_SLOT_CTL) & (SLOT_CTL_HPIE | SLOT_CTL_PDCE),
        SLOT_CTL_HPIE | SLOT_CTL_PDCE
    );
    let _ = &mut plain;
}

#[test]
fn ma_hoa_va_doc_lai_cua_so_cau() {
    let mut cfg = root_port_cfg();
    // Chưa lập trình: mọi cửa sổ **tắt**, không chứa BAR nào.
    let off = read_bridge_state(&cfg);
    assert_eq!(off.mem32, MmioWindow::OFF);
    assert_eq!(off.pref64, MmioWindow::OFF);
    assert_eq!(off.window_containing(0x4_0000_0000, 0x4000), None);

    // Cùng cỡ/khe với chính sách gán BAR của `pci.rs`: leaf 0 của hai cửa sổ, 2 MiB.
    let plan = BridgePlan {
        bus: BusRange::new(1, 1).expect("dai bus hop le"),
        mem32: MmioWindow {
            base: 0x4000_0000,
            size: 0x20_0000,
        },
        pref64: MmioWindow {
            base: 0x4_0000_0000,
            size: 0x20_0000,
        },
    };
    let state = program_bridge(&mut cfg, &plan).expect("lap trinh cau");
    assert!(state.enabled, "command.MEMORY phai bat");
    assert_eq!(state.bus, plan.bus);
    assert!(
        state.pref64_is64,
        "cua so prefetchable phai o che do 64-bit"
    );
    assert_eq!(state.mem32, plan.mem32);
    assert_eq!(state.pref64, plan.pref64);
    // BAR 64-bit 16 KiB tại leaf 0 rơi đúng vào cửa sổ prefetchable; BAR ngoài cửa sổ thi không.
    assert_eq!(
        state.window_containing(0x4_0000_0000, 0x4000),
        Some("pref64")
    );
    assert_eq!(
        state.window_containing(0x4_001f_f000, 0x1000),
        Some("pref64")
    );
    assert_eq!(state.window_containing(0x4_001f_f000, 0x2000), None);
    assert_eq!(state.window_containing(0x4_0020_0000, 0x4000), None);
    assert_eq!(state.window_containing(0x4000_0000, 0x4000), Some("mem32"));
    // Mã hoá cửa sổ đã ghi đúng bit 31:20 / 64-bit (không phụ thuộc QEMU cộng 0xfffff khi đọc).
    assert_eq!(cfg.read16(CFG_MEMORY_BASE), window_word_32(0x4000_0000));
    assert_eq!(cfg.read16(CFG_MEMORY_LIMIT), window_word_32(0x401f_ffff));
    assert_eq!(cfg.read16(CFG_PREF_MEMORY_BASE), pref_word(0x4_0000_0000));
    assert_eq!(cfg.read16(CFG_PREF_MEMORY_LIMIT), pref_word(0x4_001f_ffff));
    assert_eq!(cfg.read32(CFG_PREF_MEMORY_BASE_UPPER), 0x0000_0004);
    assert_eq!(cfg.read32(CFG_PREF_MEMORY_LIMIT_UPPER), 0x0000_0004);
    assert_eq!(cfg.read8(CFG_SECONDARY_BUS), 1);
    assert_eq!(cfg.read8(CFG_SUBORDINATE_BUS), 1);
    // Giữ primary bus (0) — không ghi đè byte 0x18.
    assert_eq!(cfg.read8(CFG_PRIMARY_BUS), 0);
}

#[test]
fn ke_hoach_cua_so_vo_nghia_bi_tu_choi() {
    let mut cfg = root_port_cfg();
    let mut plan = BridgePlan {
        bus: BusRange::new(1, 1).expect("dai bus hop le"),
        mem32: MmioWindow {
            base: 0x4000_0000,
            size: 0x20_0000,
        },
        pref64: MmioWindow {
            base: 0x4_0000_0000,
            size: 0x20_0000,
        },
    };
    // Size 0 ⇒ `NoWindow`, **không** ghi thanh nào (cửa sổ đọc lại vẫn tắt).
    plan.mem32.size = 0;
    assert_eq!(program_bridge(&mut cfg, &plan), Err(BridgeError::NoWindow));
    assert_eq!(read_bridge_state(&cfg).mem32, MmioWindow::OFF);
    // Base chưa căn 1 MiB ⇒ `NoWindow`.
    let plan2 = BridgePlan {
        bus: plan.bus,
        mem32: MmioWindow {
            base: 0x4000_1000,
            size: 0x20_0000,
        },
        pref64: plan.pref64,
    };
    assert_eq!(program_bridge(&mut cfg, &plan2), Err(BridgeError::NoWindow));
    // Cửa sổ 32-bit vượt 4 GiB không mã hoá được.
    let plan3 = BridgePlan {
        bus: plan.bus,
        mem32: MmioWindow {
            base: 0x4_0000_0000,
            size: 0x20_0000,
        },
        pref64: plan.pref64,
    };
    assert_eq!(program_bridge(&mut cfg, &plan3), Err(BridgeError::NoWindow));
    // `BusRange::new` từ chối secondary = 0 và secondary > subordinate.
    assert_eq!(BusRange::new(0, 1), None);
    assert_eq!(BusRange::new(2, 1), None);
    assert!(BusRange::new(1, 1).expect("hop le").contains(1));
    assert!(!BusRange::new(1, 1).expect("hop le").contains(2));
    // Header kiểu 1 (kể cả multi-function) là cầu; kiểu 0/2 thì không.
    assert!(header_is_bridge(HEADER_TYPE_BRIDGE));
    assert!(header_is_bridge(HEADER_TYPE_BRIDGE | 0x80));
    assert!(!header_is_bridge(0x00));
    assert!(!header_is_bridge(0x02));
}
