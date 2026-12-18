// SPDX-License-Identifier: MIT OR Apache-2.0
//! Test **host** cho logic chọn cửa sổ MMIO theo loại BAR (**KT-682**, D2-340).
//!
//! ```text
//! cargo test -p vifast-plat-common --test pci_mmio64_window
//! ```
//!
//! Các ca tối thiểu (brief KT-682): BAR64 → MMIO64 runtime, BAR32 → MMIO32
//! runtime, tràn địa chỉ (`checked_add`), chồng lấn bị từ chối, thiếu/hỏng
//! `ranges` ở DTB ⇒ cửa sổ 64-bit rỗng (fallback hằng kèm cảnh báo
//! `source=const` ở tầng bootinfo), cộng với `validate_mmio64_window` (tràn /
//! cỡ 0 / lệch căn 2 MiB / chồng RAM / chồng MMIO32).
//!
//! **`KT-691`** — thêm `validate_mmio64_window_sized` (cỡ ≥ `min_leaves × leaf_bytes`,
//! cỡ bội `leaf_bytes`): cửa sổ nhỏ hơn một leaf / lệch căn leaf / thiếu leaf ⇒ `Err` có
//! tên thay vì để `mmu::map_mmio` panic lúc boot; cửa sổ đủ leaf vẫn PASS.
//!
//! Phần **map page table thật** (`mmu::map_mmio` riscv64) và **ghi BAR lên
//! ECAM thật** không viết được ở host (cần Sv39/QEMU) — chúng chỉ là lớp mỏng
//! gọi đúng các hàm thuần đã chốt ở đây; ca âm DTB trên phần cứng thuộc phần
//! QEMU chưa chạy của KT-682 (Lead chạy sau khi nightly nhả khoá).

use vifast_plat_common::bootinfo::{
    parse_fdt_pci, validate_mmio64_window, validate_mmio64_window_sized, BootArch,
    Mmio64WindowError, PciRangesStatus,
};
use vifast_plat_common::pci_wire::{
    assign_at_for_leaf, checked_bar_end, discover, label_base, relocate_to_window64,
    select_assign_at, select_window, AssignAt, BarKind, DriverAssign, PciBus, PciCfg, PciPolicy,
    ScanRange, VirtioKind, CAP_ID_VENDOR, CFG_BAR0, CFG_CAP_PTR, CFG_STATUS, CFG_VENDOR_ID,
    STATUS_CAP_LIST, VENDOR_VIRTIO, VIRTIO_BLK_MODERN,
};

const MMIO32: (u64, u64) = (0x4000_0000, 0x4000_0000);
const MMIO64: (u64, u64) = (0x4_0000_0000, 0x4_0000_0000);
const RAM: [(u64, u64); 1] = [(0x8000_0000, 0x8000_0000)];

#[test]
fn bar64_chon_cua_so_mmio64_runtime() {
    // BAR Memory64 (virtio hiện đại, BAR4) phải rơi vào cửa sổ MMIO64 runtime
    // từ DTB — không phải cửa sổ 32-bit.
    let (base, bytes) = select_window(BarKind::Memory64, MMIO32, MMIO64);
    assert_eq!(base, 0x4_0000_0000);
    assert_eq!(bytes, 0x4_0000_0000);
    // Gán ở leaf đầu cửa sổ 64-bit nằm trọn trong cửa sổ.
    let end = checked_bar_end(base, 0x4000).expect("khong tran");
    assert!(end <= base + bytes);
}

#[test]
fn bar32_chon_cua_so_mmio32_runtime() {
    let (base, bytes) = select_window(BarKind::Memory32, MMIO32, MMIO64);
    assert_eq!(base, 0x4000_0000);
    assert_eq!(bytes, 0x4000_0000);
}

/// Fake PCI config space cho ca `discover` (KT-682 P1-4): mô phỏng quy tắc
/// BAR của QEMU (ghi toàn 1 ⇒ mask cỡ; ghi địa chỉ ⇒ lưu địa chỉ).
struct FakeCfg {
    bytes: [u8; 256],
    bar_mask: [u32; 6],
    bar_writes: u32,
}

impl FakeCfg {
    fn new() -> Self {
        FakeCfg {
            bytes: [0u8; 256],
            bar_mask: [0u32; 6],
            bar_writes: 0,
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
    fn cap(&mut self, at: u8, cfg_type: u8, bar: u8, offset: u32, length: u32, next: u8) {
        self.set8(at, CAP_ID_VENDOR);
        self.set8(at + 1, next);
        self.set8(at + 2, 16);
        self.set8(at + 3, cfg_type);
        self.set8(at + 4, bar);
        self.set32(at + 8, offset);
        self.set32(at + 12, length);
    }
    /// virtio-blk với **một** BAR memory tại `index` (loại/kích cỡ theo mask)
    /// + capability list đầy đủ trỏ vào BAR đó. BAR I/O legacy (index 0) giữ
    ///   nguyên như `virtio_blk_cfg` của `tests/pci_wire.rs`.
    fn blk_with_bar(index: u8, low_mask: u32, high_mask: u32) -> Self {
        Self::virtio_with_bar(VIRTIO_BLK_MODERN, index, low_mask, high_mask)
    }

    /// **`KT-840`** — như `blk_with_bar` nhưng device id tuỳ ý (bàn phím `0x1052`/tablet cùng id).
    fn virtio_with_bar(device: u16, index: u8, low_mask: u32, high_mask: u32) -> Self {
        let mut c = FakeCfg::new();
        c.set16(CFG_VENDOR_ID, VENDOR_VIRTIO);
        c.set16(0x02, device);
        c.set16(CFG_STATUS, STATUS_CAP_LIST);
        c.set8(CFG_CAP_PTR, 0x40);
        c.bar_mask = [0xffff_ff01, 0, 0, 0, 0, 0];
        c.bar_mask[index as usize] = low_mask;
        if index + 1 < 6 {
            c.bar_mask[(index + 1) as usize] = high_mask;
        }
        c.set32(CFG_BAR0, 0x1);
        let off = CFG_BAR0 + index * 4;
        // Thuộc tính cố định: memory64 = giá trị 4 / memory32 = giá trị 0 ở 4 bit thấp.
        let attr = low_mask & 0xf;
        c.set32(off, attr);
        c.cap(0x40, 1, index, 0x0000, 0x1000, 0x60);
        c.cap(0x60, 2, index, 0x3000, 0x1000, 0x80);
        c.set8(0x62, 20);
        c.set32(0x70, 4);
        c.cap(0x80, 4, index, 0x2000, 0x1000, 0xa0);
        c.cap(0xa0, 3, index, 0x1000, 0x1000, 0);
        c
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
        // Chỉ ghi vào BAR (0x10..0x28) mới đếm; ghi mask probe
        // (`0xffff_ffff`) không tính là "ghi BAR gán".
        let in_bar = (CFG_BAR0..CFG_BAR0 + 4 * 6).contains(&off);
        if in_bar && value == 0xffff_ffff {
            let index = ((off - CFG_BAR0) / 4) as usize;
            let attr = self.bar_mask[index] & 0xf;
            self.set32(off, (self.bar_mask[index] & !0xf) | attr);
            return;
        }
        if in_bar {
            self.bar_writes += 1;
        }
        self.set32(off, value);
    }
}

/// Bus ảo một function blk duy nhất (bus/dev/func 0/0/0).
struct FakeBus {
    cfg: FakeCfg,
}

impl PciBus for FakeBus {
    type Cfg<'a> = &'a mut FakeCfg;
    fn cfg(&mut self, _bus: u8, _dev: u8, _func: u8) -> Self::Cfg<'_> {
        &mut self.cfg
    }
}

/// **`KT-840`** — bus ảo **hai** thiết bị input cùng device id (`0x1052`): bàn phím ở dev 1,
/// tablet ở dev 2, dev 0 trống — đúng hình QEMU `-device virtio-keyboard-pci -device virtio-tablet-pci`.
struct TwoInputBus {
    empty: FakeCfg,
    kbd: FakeCfg,
    tablet: FakeCfg,
}

impl PciBus for TwoInputBus {
    type Cfg<'a> = &'a mut FakeCfg;
    fn cfg(&mut self, _bus: u8, dev: u8, func: u8) -> Self::Cfg<'_> {
        if func != 0 {
            return &mut self.empty;
        }
        match dev {
            1 => &mut self.kbd,
            2 => &mut self.tablet,
            _ => &mut self.empty,
        }
    }
}

/// **`KT-840`** — `PciPolicy::skip` chọn function khớp thứ hai (tablet) sau khi bàn phím đã
/// được gán ở leaf gốc: `skip=0` ⇒ dev 1 (keyboard), `skip=1` ⇒ dev 2 (tablet).
#[test]
fn discover_skip_chon_thiet_bi_input_thu_hai() {
    use vifast_plat_common::pci_wire::VIRTIO_INPUT_KEYBOARD_MODERN_ONLY;
    let make = || TwoInputBus {
        empty: FakeCfg::new(),
        kbd: FakeCfg::virtio_with_bar(
            VIRTIO_INPUT_KEYBOARD_MODERN_ONLY,
            4,
            0xffff_c00c,
            0xffff_ffff,
        ),
        tablet: FakeCfg::virtio_with_bar(
            VIRTIO_INPUT_KEYBOARD_MODERN_ONLY,
            4,
            0xffff_c00c,
            0xffff_ffff,
        ),
    };
    let mut bus = make();
    let mut policy = policy_for(MMIO64.1);
    policy.kind = VirtioKind::Input;
    policy.scan = ScanRange::new(1, 3, 1);
    let first = discover(&mut bus, &policy).expect("keyboard phải tìm thấy");
    assert_eq!(first.bar_assigned, MMIO64.0);
    policy.skip = 1;
    let mut bus = make();
    let second = discover(&mut bus, &policy).expect("tablet (khớp thứ hai) phải tìm thấy");
    assert_eq!(second.bar_assigned, MMIO64.0);
    // `skip` quá số thiết bị ⇒ NoDevice có tên (fail-closed, không đoán).
    policy.skip = 2;
    let mut bus = make();
    let fail = discover(&mut bus, &policy).expect_err("skip=2 vượt 2 thiết bị");
    assert!(fail.error.name() == "NoDevice");

    // `skip=0` mặc định: policy thường vẫn chọn function khớp đầu (dev 1) — không đổi hành vi cũ.
    let mut bus = make();
    let mut plain = policy_for(MMIO64.1);
    plain.kind = VirtioKind::Input;
    plain.scan = ScanRange::new(1, 3, 1);
    assert_eq!(discover(&mut bus, &plain).unwrap().bar_assigned, MMIO64.0);
}

/// Chính sách kiểu riscv64 qua callback nhận `BarKind` (KT-682 P1-1):
/// BAR64 → MMIO64 runtime, BAR32 → MMIO32 runtime.
fn policy_for(window64_bytes: u64) -> PciPolicy {
    PciPolicy {
        kind: VirtioKind::Blk,
        skip: 0,
        scan: ScanRange::new(1, 1, 1),
        assign: DriverAssign {
            base: |_kind, bar_kind| match bar_kind {
                BarKind::Memory64 => MMIO64.0,
                _ => MMIO32.0,
            },
            window_base: MMIO32.0,
            window_bytes: MMIO32.1,
            window64_base: MMIO64.0,
            window64_bytes,
            max_bar: 2 << 20,
        },
        reserved: &[],
        extra_conflict: None,
    }
}

#[test]
fn discover_bar_io_fail_closed_assign_io_khong_ghi() {
    // Chỉ có BAR I/O (mask 0xffff_ff01 cỡ 0x100 tại index 1): `choose_bar`
    // chỉ chọn BAR memory ⇒ không còn BAR nào hợp lệ ở tầng này; ca `assign-io`
    // thật sự của `discover` cần BAR memory được chọn nhưng kind là Io — không
    // xảy ra qua `choose_bar` hiện tại. Ở đây chốt phần chạm được: thiết bị
    // chỉ-I/O ⇒ `BarUnassigned/chosen` và **không ghi** BAR nào.
    let mut bus = FakeBus {
        cfg: FakeCfg::blk_with_bar(1, 0xffff_ff01, 0),
    };
    // Xóa BAR memory: attr I/O ⇒ choose_bar bỏ qua ⇒ chosen None.
    let out = discover(&mut bus, &policy_for(MMIO64.1));
    let fail = out.expect_err("chỉ BAR I/O ⇒ phải fail-closed");
    assert_eq!(fail.stage, "chosen");
    // `probe_bar` ghi mask rồi **khôi phục** giá trị cũ là hành vi hợp lệ
    // (không phải ghi gán); bằng chứng fail-closed nằm ở chỗ BAR không bao
    // giờ nhận địa chỉ cửa sổ: giá trị đọc lại vẫn là thuộc tính ban đầu.
    assert_eq!(
        bus.cfg.read32(CFG_BAR0 + 4),
        0x1,
        "BAR I/O không bị ghi đè địa chỉ"
    );
}

#[test]
fn discover_bar64_mmio64_rong_fail_closed_assign64_nowindow() {
    // Ca âm bắt buộc KT-682: BAR64 hợp lệ nhưng cửa sổ 64 rỗng (DTB thiếu
    // ranges) ⇒ stage `assign64-nowindow`, không ghi BAR.
    let mut bus = FakeBus {
        cfg: FakeCfg::blk_with_bar(4, 0xffff_c00c, 0xffff_ffff),
    };
    let out = discover(&mut bus, &policy_for(0));
    let fail = out.expect_err("MMIO64 rỗng ⇒ BAR64 phải fail-closed");
    assert_eq!(fail.stage, "assign64-nowindow");
    // BAR4 vẫn giữ thuộc tính ban đầu (mask của nó là `0xc`: prefetch64 —
    // giá trị đọc lại sau probe-khôi-phục), không nhận địa chỉ MMIO64 hằng.
    assert_eq!(bus.cfg.read32(CFG_BAR0 + 16) & 0xf, 0xc);
}

#[test]
fn discover_bar32_vao_mmio32_du_mmio64_kha_dung() {
    // **KT-682 P1-1**: BAR32 (mask cỡ 0x4000, attr memory32) + MMIO64 khả
    // dụng ⇒ phải gán đúng MMIO32 (không `assign-outside` oan).
    let mut bus = FakeBus {
        cfg: FakeCfg::blk_with_bar(1, 0xffff_c000, 0),
    };
    let out = discover(&mut bus, &policy_for(MMIO64.1)).expect("BAR32 vào MMIO32 phải thành công");
    assert_eq!(out.bar_kind, BarKind::Memory32);
    assert_eq!(out.bar_assigned, MMIO32.0);
    assert!(bus.cfg.bar_writes >= 1, "BAR phải được ghi thật");
}

#[test]
fn discover_bar64_vao_mmio64_runtime() {
    // BAR64 hiện đại (BAR4, cỡ 0x4000) + MMIO64 khả dụng ⇒ gán vào MMIO64.
    let mut bus = FakeBus {
        cfg: FakeCfg::blk_with_bar(4, 0xffff_c00c, 0xffff_ffff),
    };
    let out = discover(&mut bus, &policy_for(MMIO64.1)).expect("BAR64 vào MMIO64 phải thành công");
    assert_eq!(out.bar_kind, BarKind::Memory64);
    assert_eq!(out.bar_assigned, MMIO64.0);
}

#[test]
fn tran_dia_chi_bi_checked_add_chan() {
    // Base sát trần địa chỉ + size ⇒ tràn ⇒ None (fail-closed, không wrap).
    assert_eq!(checked_bar_end(u64::MAX - 0xfff, 0x2000), None);
    assert_eq!(checked_bar_end(0x4_0000_0000, 0x4000), Some(0x4_0000_4000));
}

#[test]
fn validate_mmio64_hop_le() {
    // Cửa sổ DTB QEMU virt đúng hình: căn 2 MiB, không chồng RAM/MMIO32.
    assert_eq!(
        validate_mmio64_window(MMIO64.0, MMIO64.1, &RAM, Some(MMIO32)),
        Ok(())
    );
}

#[test]
fn validate_mmio64_tran_va_zero_va_lech_can() {
    assert_eq!(
        validate_mmio64_window(u64::MAX - 0x1f_ffff, 0x20_0000, &RAM, Some(MMIO32)),
        Err(Mmio64WindowError::Overflow)
    );
    assert_eq!(
        validate_mmio64_window(MMIO64.0, 0, &RAM, Some(MMIO32)),
        Err(Mmio64WindowError::Zero)
    );
    // Base lệch căn 2 MiB ⇒ không map bằng leaf 2 MiB được.
    assert_eq!(
        validate_mmio64_window(MMIO64.0 + 0x1000, MMIO64.1, &RAM, Some(MMIO32)),
        Err(Mmio64WindowError::Unaligned)
    );
}

#[test]
fn validate_mmio64_chong_ram_va_mmio32_bi_tu_choi() {
    // Chồng RAM usable [0x8000_0000, +128 MiB).
    assert_eq!(
        validate_mmio64_window(0x8000_0000, 0x20_0000, &RAM, Some(MMIO32)),
        Err(Mmio64WindowError::OverlapsRam)
    );
    // Chồng cửa sổ MMIO32 [0x4000_0000, +1 GiB).
    assert_eq!(
        validate_mmio64_window(0x6000_0000, 0x20_0000, &RAM, Some(MMIO32)),
        Err(Mmio64WindowError::OverlapsMmio32)
    );
    // Kề biên (end == bên kia bắt đầu) KHÔNG tính chồng lấn — kiểm với
    // mmio32=None vì cửa sổ MMIO32 thật (1 GiB) kết thúc đúng tại gốc RAM.
    assert_eq!(
        validate_mmio64_window(0x8000_0000 - 0x20_0000, 0x20_0000, &RAM, None),
        Ok(())
    );
}

/// Chính sách gán kiểu riscv64 sau KT-682: BAR64 chỉ qua cửa sổ 64-bit.
fn policy_like(window64_bytes: u64) -> DriverAssign {
    DriverAssign {
        base: |kind, bar_kind| match bar_kind {
            BarKind::Memory64 => MMIO64.0,
            _ => match kind {
                VirtioKind::Blk => MMIO32.0,
                _ => MMIO32.0,
            },
        },
        window_base: MMIO32.0,
        window_bytes: MMIO32.1,
        window64_base: MMIO64.0,
        window64_bytes,
        max_bar: 2 << 20,
    }
}

#[test]
fn chinh_sach_bar64_thieu_ranges_la_cua_so_rong() {
    // Ca âm của KT-682 ở tầng thuần: DTB thiếu/hỏng `ranges` ⇒ platform đặt
    // `window64_bytes == 0` (nguồn hằng dự phòng + cảnh báo `source=const` ở
    // bootinfo) ⇒ BAR64 fail-closed `assign64-nowindow` trong `discover`.
    // Hàm thuần ở đây chốt điều kiện kích hoạt của nhánh đó.
    let empty = policy_like(0);
    let (base, bytes) = select_window(
        BarKind::Memory64,
        (empty.window_base, empty.window_bytes),
        (empty.window64_base, empty.window64_bytes),
    );
    assert_eq!(bytes, 0, "cửa sổ 64 rỗng ⇔ discover trả assign64-nowindow");
    assert_eq!(base, MMIO64.0);
    let full = policy_like(MMIO64.1);
    let (_, bytes) = select_window(
        BarKind::Memory64,
        (full.window_base, full.window_bytes),
        (full.window64_base, full.window64_bytes),
    );
    assert_eq!(bytes, MMIO64.1);
}

// ---------------------------------------------------------------------------------------------
// Ca âm DTB qua parser thật (dùng lại khuôn dựng DTB của `tests/bootinfo.rs` tối thiểu)
// ---------------------------------------------------------------------------------------------

/// Dựng DTB riscv64 tối thiểu có node PCI (đủ PLIC/UART/ECAM để `validate` qua),
/// với `ranges` tuỳ chọn — chép khuôn tối thiểu của `bootinfo::tests`.
fn dtb_with_ranges(ranges: Option<&[u32]>) -> Vec<u8> {
    // FDT builder tối giản (big-endian, 4-byte aligned) — tự chứa trong test này
    // để không phụ thuộc thứ tự khai báo của module test khác.
    struct B {
        s: Vec<u8>,
        strs: Vec<u8>,
        offs: Vec<(String, u32)>,
    }
    impl B {
        fn new() -> Self {
            B {
                s: Vec::new(),
                strs: Vec::new(),
                offs: Vec::new(),
            }
        }
        fn w32(&mut self, v: u32) {
            self.s.extend(v.to_be_bytes());
        }
        fn begin(&mut self, name: &str) {
            self.w32(1);
            self.s.extend(name.as_bytes());
            self.s.push(0);
            while !self.s.len().is_multiple_of(4) {
                self.s.push(0);
            }
        }
        fn end(&mut self) {
            self.w32(2);
        }
        fn str_off(&mut self, name: &str) -> u32 {
            if let Some((_, o)) = self.offs.iter().find(|(n, _)| n == name) {
                return *o;
            }
            let o = self.strs.len() as u32;
            self.strs.extend(name.as_bytes());
            self.strs.push(0);
            self.offs.push((name.to_string(), o));
            o
        }
        fn prop(&mut self, name: &str, value: &[u8]) {
            let off = self.str_off(name);
            self.w32(3);
            self.w32(value.len() as u32);
            self.w32(off);
            self.s.extend(value);
            while !self.s.len().is_multiple_of(4) {
                self.s.push(0);
            }
        }
        fn prop_u32(&mut self, name: &str, v: u32) {
            self.prop(name, &v.to_be_bytes());
        }
        fn prop_cells(&mut self, name: &str, cells: &[u32]) {
            let mut v = Vec::new();
            for c in cells {
                v.extend(c.to_be_bytes());
            }
            self.prop(name, &v);
        }
        fn finish(mut self, boot_cpuid: u32) -> Vec<u8> {
            self.w32(9);
            let off_struct = 56u32;
            let off_strings = off_struct + self.s.len() as u32;
            let size_strings = self.strs.len() as u32;
            let size_struct = self.s.len() as u32;
            let total = off_strings + size_strings;
            let mut out = Vec::new();
            for v in [
                0xd00d_feed,
                total,
                off_struct,
                off_strings,
                40,
                17,
                16,
                boot_cpuid,
                size_strings,
                size_struct,
            ] {
                out.extend(v.to_be_bytes());
            }
            out.extend([0u8; 16]); // rsvmap terminator (đủ cho kiểm >=16)
            assert_eq!(out.len(), off_struct as usize);
            out.extend(&self.s);
            out.extend(&self.strs);
            out
        }
    }

    fn reg2(base: u64, size: u64) -> Vec<u8> {
        let mut v = Vec::new();
        v.extend(((base >> 32) as u32).to_be_bytes());
        v.extend((base as u32).to_be_bytes());
        v.extend(((size >> 32) as u32).to_be_bytes());
        v.extend((size as u32).to_be_bytes());
        v
    }

    let mut b = B::new();
    b.begin("");
    b.prop_u32("#address-cells", 2);
    b.prop_u32("#size-cells", 2);
    b.begin("cpus");
    b.prop_u32("#address-cells", 1);
    b.prop_u32("#size-cells", 0);
    b.prop_u32("timebase-frequency", 10_000_000);
    b.begin("cpu@0");
    b.prop("reg", &0u32.to_be_bytes());
    b.end();
    b.end();
    b.begin("memory@80000000");
    b.prop("device_type", b"memory\0");
    b.prop("reg", &reg2(0x8000_0000, 0x8000_0000));
    b.end();
    b.begin("soc");
    b.prop_u32("#address-cells", 2);
    b.prop_u32("#size-cells", 2);
    b.begin("plic@c000000");
    b.prop("compatible", b"riscv,plic0\0");
    b.prop("reg", &reg2(0x0c00_0000, 0x0400_0000));
    b.end();
    b.begin("serial@10000000");
    b.prop("compatible", b"ns16550a\0");
    b.prop("reg", &reg2(0x1000_0000, 0x100));
    b.end();
    b.begin("pci@30000000");
    if let Some(r) = ranges {
        b.prop_cells("ranges", r);
    }
    b.prop_u32("#address-cells", 3);
    b.prop_u32("#size-cells", 2);
    b.prop("compatible", b"pci-host-ecam-generic\0");
    b.prop("reg", &reg2(0x3000_0000, 0x1000_0000));
    b.end();
    b.end();
    b.begin("chosen");
    b.prop("stdout-path", b"/soc/serial@10000000\0");
    b.end();
    b.end();
    b.finish(0)
}

/// Một entry `ranges` PCI 7 cell: space code ở cell 0.
fn pci_range(space: u32, bus: u64, cpu: u64, size: u64) -> Vec<u32> {
    vec![
        space << 24,
        (bus >> 32) as u32,
        bus as u32,
        (cpu >> 32) as u32,
        cpu as u32,
        (size >> 32) as u32,
        size as u32,
    ]
}

#[test]
fn dtb_thieu_ranges_mmio64_la_none() {
    // Ca âm nền của KT-682: không có `ranges` ⇒ `mmio64 == None` + trạng thái
    // `NoRanges`; tầng platform khi đó KHÔNG được map/gán cửa sổ 64 (nguồn
    // bootinfo in `source=const`) — `validate_mmio64_window` với size 0 ⇒ Zero.
    let dtb = dtb_with_ranges(None);
    let (_info, pci) = parse_fdt_pci(&dtb, BootArch::Riscv64).expect("DTB tối thiểu parse được");
    assert_eq!(pci.status, PciRangesStatus::NoRanges);
    assert_eq!(pci.mmio64, None);
    assert_eq!(
        validate_mmio64_window(0x4_0000_0000, 0, &RAM, Some(MMIO32)),
        Err(Mmio64WindowError::Zero)
    );
}

#[test]
fn dtb_ranges_hong_mmio64_la_none() {
    // `ranges` hỏng độ dài (6 cell, không chia hết cho 7) ⇒ Invalid, không đoán.
    let bad = [0x0300_0000u32, 0, 0, 4, 0, 0];
    let dtb = dtb_with_ranges(Some(&bad));
    let (_info, pci) = parse_fdt_pci(&dtb, BootArch::Riscv64).expect("parse được, ranges hỏng");
    assert!(matches!(pci.status, PciRangesStatus::Invalid(_)));
    assert_eq!(pci.mmio64, None);
}

#[test]
fn dtb_ranges_day_du_mmio64_vao_validate_ok() {
    // DTB đầy đủ 3 entry như QEMU virt ⇒ cửa sổ 64 qua `validate_mmio64_window`.
    let mut r = pci_range(0x01, 0, 0x0300_0000, 0x1_0000);
    r.extend(pci_range(0x02, 0x4000_0000, 0x4000_0000, 0x4000_0000));
    r.extend(pci_range(0x03, 0x4_0000_0000, 0x4_0000_0000, 0x4_0000_0000));
    let dtb = dtb_with_ranges(Some(&r));
    let (_info, pci) = parse_fdt_pci(&dtb, BootArch::Riscv64).expect("parse được");
    assert_eq!(pci.status, PciRangesStatus::Parsed);
    let w = pci.mmio64.expect("có cửa sổ 64");
    assert_eq!(
        validate_mmio64_window(
            w.cpu,
            w.size,
            &RAM,
            pci.mmio32.map(|w32| (w32.cpu, w32.size))
        ),
        Ok(())
    );
    // Và nó chính là cửa sổ mà `select_window` chọn cho BAR64.
    let (base, bytes) = select_window(BarKind::Memory64, MMIO32, (w.cpu, w.size));
    assert_eq!((base, bytes), (0x4_0000_0000, 0x4_0000_0000));
    // **`KT-691`** — cửa sổ **thật** của DTB QEMU virt (16 GiB, căn 2 MiB) đủ cho ảnh `net`
    // (6 leaf) ⇒ validator siết cỡ **không** từ chối oan cửa sổ đang chạy trên QEMU.
    assert_eq!(
        validate_mmio64_window_sized(
            w.cpu,
            w.size,
            &RAM,
            pci.mmio32.map(|w32| (w32.cpu, w32.size)),
            LEAF,
            LEAVES_NET
        ),
        Ok(())
    );
}

// **`KT-691`** — cửa sổ phải đủ leaf (nợ audit P2-9 sau KT-682). `leaf_bytes` là hằng của
// **arch** (riscv64: leaf lớn Sv39 2 MiB) — `plat-common` không biết nó, test truyền vào.
// ---------------------------------------------------------------------------------------------

/// Cỡ leaf lớn Sv39 của riscv64 (giá trị **caller** truyền; plat-common không có hằng này).
const LEAF: u64 = 2 << 20;
/// Số leaf mà ảnh `net` cần (`virtio-rng` ở leaf 5 ⇒ 6 leaf — KT-682 P1-3b).
const LEAVES_NET: u64 = 6;

#[test]
fn validate_mmio64_sized_nho_hon_mot_leaf_bi_tu_choi() {
    // Cửa sổ 1 MiB: nhỏ hơn **một** leaf 2 MiB ⇒ TooSmall (trước KT-691 "hợp lệ" rồi
    // `mmu::map_mmio` panic lúc boot).
    assert_eq!(
        validate_mmio64_window_sized(MMIO64.0, 1 << 20, &RAM, Some(MMIO32), LEAF, 1),
        Err(Mmio64WindowError::TooSmall)
    );
}

#[test]
fn validate_mmio64_sized_size_lech_can_leaf_bi_tu_choi() {
    // 3 MiB: đủ 1 leaf nhưng leaf thứ hai chỉ nằm một nửa trong cửa sổ ⇒ SizeUnaligned
    // (map một phần = BAR ghi ra vùng chưa map).
    assert_eq!(
        validate_mmio64_window_sized(MMIO64.0, 3 << 20, &RAM, Some(MMIO32), LEAF, 1),
        Err(Mmio64WindowError::SizeUnaligned)
    );
    // Đối chứng dương: 2 leaf đúng cỡ ⇒ PASS.
    assert_eq!(
        validate_mmio64_window_sized(MMIO64.0, 2 * LEAF, &RAM, Some(MMIO32), LEAF, 2),
        Ok(())
    );
}

#[test]
fn validate_mmio64_sized_thieu_leaf_bi_tu_choi() {
    // Ảnh `net` cần 6 leaf nhưng DTB cho 4 MiB = 2 leaf ⇒ TooSmall (fail-closed có tên,
    // không panic, không map 2 leaf rồi bỏ dở).
    assert_eq!(
        validate_mmio64_window_sized(MMIO64.0, 4 * LEAF, &RAM, Some(MMIO32), LEAF, LEAVES_NET),
        Err(Mmio64WindowError::TooSmall)
    );
    // Đúng 6 leaf ⇒ PASS (biên dưới của yêu cầu, không dư).
    assert_eq!(
        validate_mmio64_window_sized(MMIO64.0, 6 * LEAF, &RAM, Some(MMIO32), LEAF, LEAVES_NET),
        Ok(())
    );
}

#[test]
fn validate_mmio64_sized_tran_va_lech_can_leaf() {
    // `base + size` tràn địa chỉ 64-bit ⇒ Overflow (kiểm `checked_add`, không wrap).
    assert_eq!(
        validate_mmio64_window_sized(u64::MAX - 0x1f_ffff, LEAF, &RAM, Some(MMIO32), LEAF, 1),
        Err(Mmio64WindowError::Overflow)
    );
    // Base lệch căn leaf ⇒ Unaligned (leaf 2 MiB không phủ được).
    assert_eq!(
        validate_mmio64_window_sized(MMIO64.0 + 0x1000, MMIO64.1, &RAM, Some(MMIO32), LEAF, 1),
        Err(Mmio64WindowError::Unaligned)
    );
}

#[test]
fn validate_mmio64_sized_du_leaf_van_pass() {
    // Cửa sổ DTB QEMU virt: 16 GiB, căn leaf, đủ cho 6 leaf ⇒ PASS (không siết oan ảnh thật).
    assert_eq!(
        validate_mmio64_window_sized(MMIO64.0, MMIO64.1, &RAM, Some(MMIO32), LEAF, LEAVES_NET),
        Ok(())
    );
}

#[test]
fn validate_mmio64_khong_leaf_giu_hanh_vi_cu() {
    // `leaf_bytes == 0` ⇔ caller không có khái niệm leaf ⇒ **giữ đúng hành vi KT-682**:
    // cửa sổ 3 MiB vẫn Ok; truyền leaf thật thì bị từ chối `mmio64-size-unaligned`.
    assert_eq!(
        validate_mmio64_window(MMIO64.0, 3 << 20, &RAM, Some(MMIO32)),
        Ok(())
    );
    assert_eq!(
        validate_mmio64_window_sized(MMIO64.0, 3 << 20, &RAM, Some(MMIO32), LEAF, 1),
        Err(Mmio64WindowError::SizeUnaligned)
    );
}

#[test]
fn mmio64_error_name_on_dinh_cho_dong_evidence() {
    // Mã chữ in ở `# mmu: mmio64 skip reason=…` / `# pci: mmio64 … err=…` — đổi là đổi
    // evidence của runner, nên chốt ở đây.
    assert_eq!(Mmio64WindowError::TooSmall.name(), "mmio64-too-small");
    assert_eq!(
        Mmio64WindowError::SizeUnaligned.name(),
        "mmio64-size-unaligned"
    );
}

#[test]
fn cua_so_64_nho_hon_leaf_fail_closed_assign64_nowindow() {
    // **`KT-691`** — nối tầng thuần: cửa sổ DTB thiếu leaf ⇒ validator từ chối ⇒ platform
    // đặt `window64_bytes = 0` (nhánh `pci_mmio64_window_ok() == false`) ⇒ `discover`
    // fail-closed đúng stage `assign64-nowindow`, không ghi BAR64 vào đâu.
    let window_ok =
        validate_mmio64_window_sized(MMIO64.0, 4 * LEAF, &RAM, Some(MMIO32), LEAF, LEAVES_NET)
            .is_ok();
    assert!(!window_ok, "cửa sổ 4 MiB không đủ cho 6 leaf");
    let mut bus = FakeBus {
        cfg: FakeCfg::blk_with_bar(4, 0xffff_c00c, 0xffff_ffff),
    };
    let out = discover(&mut bus, &policy_for(if window_ok { MMIO64.1 } else { 0 }));
    let fail = out.expect_err("cửa sổ 64 thiếu leaf ⇒ BAR64 phải fail-closed");
    assert_eq!(fail.stage, "assign64-nowindow");
}

// ---------------------------------------------------------------------------------------------
// **`KT-694`** — `init_for_at` nhận **cả** PA cửa sổ 32-bit và 64-bit (audit P2-9 mục 11)
// ---------------------------------------------------------------------------------------------

/// PA leaf 3 (thiết bị `input`) của **cửa sổ 32-bit** — dạng chữ ký cũ `init_for_at(kind, base)`.
const AT32_INPUT_LEAF: u64 = MMIO32.0 + 3 * LEAF;
/// PA **cùng leaf** trong **cửa sổ 64-bit** — BAR64 phải nhận PA này, không nhận PA 32-bit.
const AT64_INPUT_LEAF: u64 = MMIO64.0 + 3 * LEAF;

/// `assign.base` kiểu `KT-694` khi cửa sổ 64 **khả dụng**: BAR32 → PA 32-bit (hành vi cũ),
/// BAR64 → PA 64-bit.
fn assign_at_win64_ok(_kind: VirtioKind, bar_kind: BarKind) -> u64 {
    select_assign_at(
        bar_kind,
        AssignAt {
            mmio32: AT32_INPUT_LEAF,
            mmio64: AT64_INPUT_LEAF,
        },
        true,
    )
    .unwrap_or_default()
}

/// Cùng `assign.base` nhưng cửa sổ 64 **vắng** ⇒ BAR64 nhận 0 (fail-closed có tên ở `discover`).
fn assign_at_win64_absent(_kind: VirtioKind, bar_kind: BarKind) -> u64 {
    select_assign_at(
        bar_kind,
        AssignAt {
            mmio32: AT32_INPUT_LEAF,
            mmio64: AT64_INPUT_LEAF,
        },
        false,
    )
    .unwrap_or_default()
}

/// Chính sách kiểu riscv64 với `assign.base` của KT-694.
fn policy_at(base: fn(VirtioKind, BarKind) -> u64, window64_bytes: u64) -> PciPolicy {
    PciPolicy {
        kind: VirtioKind::Blk,
        skip: 0,
        scan: ScanRange::new(1, 1, 1),
        assign: DriverAssign {
            base,
            window_base: MMIO32.0,
            window_bytes: MMIO32.1,
            window64_base: MMIO64.0,
            window64_bytes,
            max_bar: 2 << 20,
        },
        reserved: &[],
        extra_conflict: None,
    }
}

#[test]
fn kt694_bar64_nhan_pa_cua_so_64_khong_nhan_pa_32() {
    // BAR `Memory64` + cửa sổ 64 khả dụng ⇒ gán đúng PA 64-bit (leaf input), không PA 32-bit.
    let mut bus = FakeBus {
        cfg: FakeCfg::blk_with_bar(4, 0xffff_c00c, 0xffff_ffff),
    };
    let out = discover(&mut bus, &policy_at(assign_at_win64_ok, MMIO64.1))
        .expect("BAR64 + PA trong cửa sổ 64 phải gán được");
    assert_eq!(out.bar_kind, BarKind::Memory64);
    assert_eq!(out.bar_assigned, AT64_INPUT_LEAF);
}

#[test]
fn kt694_bar32_giu_pa_cu_khi_cua_so_64_kha_dung() {
    // Hồi quy hành vi cũ: BAR32 **luôn** PA 32-bit kể cả khi cửa sổ 64 khả dụng.
    let mut bus = FakeBus {
        cfg: FakeCfg::blk_with_bar(1, 0xffff_c000, 0),
    };
    let out = discover(&mut bus, &policy_at(assign_at_win64_ok, MMIO64.1))
        .expect("BAR32 vào PA 32-bit phải gán được");
    assert_eq!(out.bar_kind, BarKind::Memory32);
    assert_eq!(out.bar_assigned, AT32_INPUT_LEAF);
}

#[test]
fn kt694_bar64_cua_so_vang_fail_closed_co_ten() {
    // Cửa sổ 64 vắng ⇒ selector trả `None` ⇒ base 0 ⇒ `discover` fail-closed
    // `assign64-nowindow` **trước** khi ghi BAR; PA 32-bit không bị dùng cho BAR64.
    let mut bus = FakeBus {
        cfg: FakeCfg::blk_with_bar(4, 0xffff_c00c, 0xffff_ffff),
    };
    let out = discover(&mut bus, &policy_at(assign_at_win64_absent, 0));
    let fail = out.expect_err("cửa sổ 64 vắng ⇒ BAR64 phải fail-closed");
    assert_eq!(fail.stage, "assign64-nowindow");
    assert_eq!(
        bus.cfg.read32(CFG_BAR0 + 16) & 0xf,
        0xc,
        "BAR4 không bị ghi PA nào"
    );
}

#[test]
fn kt694_select_assign_at_theo_loai_bar() {
    // Tầng chọn PA thuần: BAR32 → PA32 (không phụ thuộc cửa sổ 64); BAR64 → PA64 chỉ khi
    // cửa sổ 64 khả dụng; I/O → `None` (không có cửa sổ MMIO nào).
    let at = AssignAt {
        mmio32: AT32_INPUT_LEAF,
        mmio64: AT64_INPUT_LEAF,
    };
    assert_eq!(
        select_assign_at(BarKind::Memory32, at, true),
        Some(AT32_INPUT_LEAF)
    );
    assert_eq!(
        select_assign_at(BarKind::Memory32, at, false),
        Some(AT32_INPUT_LEAF)
    );
    assert_eq!(
        select_assign_at(BarKind::Memory64, at, true),
        Some(AT64_INPUT_LEAF)
    );
    assert_eq!(select_assign_at(BarKind::Memory64, at, false), None);
    assert_eq!(select_assign_at(BarKind::Io, at, true), None);
    // `both` = chữ ký cũ một PA: cả hai cửa sổ cùng giá trị.
    assert_eq!(
        AssignAt::both(0x1000),
        AssignAt {
            mmio32: 0x1000,
            mmio64: 0x1000
        }
    );
}

#[test]
fn kt694_relocate_pa_32_sang_cua_so_64() {
    // `init_for_at(kind, base)` cũ nhận PA cửa sổ 32-bit; BAR64 phải nhận **cùng leaf**
    // trong cửa sổ 64 (không gán PA 32-bit cho BAR64), PA đã ở cửa sổ 64 giữ nguyên.
    let w32 = MMIO32;
    assert_eq!(
        relocate_to_window64(AT32_INPUT_LEAF, w32, MMIO64.0),
        AT64_INPUT_LEAF
    );
    assert_eq!(
        relocate_to_window64(AT64_INPUT_LEAF, w32, MMIO64.0),
        AT64_INPUT_LEAF
    );
    // Ngoài cả hai cửa sổ: giữ nguyên — `discover` sẽ từ chối `assign-outside`.
    assert_eq!(relocate_to_window64(0x1234, w32, MMIO64.0), 0x1234);
    // Cửa sổ 32 rỗng ⇒ không dời (fail-closed ở tầng chọn, không đoán địa chỉ).
    assert_eq!(
        relocate_to_window64(AT32_INPUT_LEAF, (MMIO32.0, 0), 0),
        AT32_INPUT_LEAF
    );
}

// ---------------------------------------------------------------------------------------------
// **`KT-715`** — caller có **cả hai** PA: `assign_at_for_leaf` (leaf của thiết bị trong hai cửa
// sổ) + `label_base` (nhãn arena = PA **đã gán**), thay chữ ký một-PA `init_for_at(kind, base)`
// ---------------------------------------------------------------------------------------------

/// `assign.base` kiểu riscv64 dựng từ [`assign_at_for_leaf`] — đúng khuôn
/// `vifast-plat-riscv64::pci::assign_at_for(kind)` (leaf 3 = thiết bị `input`), cửa sổ 64 khả dụng.
fn assign_kt715_win64_ok(_kind: VirtioKind, bar_kind: BarKind) -> u64 {
    select_assign_at(
        bar_kind,
        assign_at_for_leaf(MMIO32.0, MMIO64.0, 3, LEAF),
        true,
    )
    .unwrap_or_default()
}

/// Cùng `assign.base` nhưng cửa sổ 64 **vắng** (DTB thiếu `ranges`) ⇒ BAR64 nhận 0.
fn assign_kt715_win64_absent(_kind: VirtioKind, bar_kind: BarKind) -> u64 {
    select_assign_at(bar_kind, assign_at_for_leaf(MMIO32.0, 0, 3, LEAF), false).unwrap_or_default()
}

#[test]
fn kt715_assign_at_for_leaf_moi_cua_so_mot_leaf() {
    // Một lời gọi cho **cả** cặp PA: leaf 3 của cửa sổ 32-bit và **cùng leaf** của cửa sổ 64-bit.
    assert_eq!(
        assign_at_for_leaf(MMIO32.0, MMIO64.0, 3, LEAF),
        AssignAt {
            mmio32: AT32_INPUT_LEAF,
            mmio64: AT64_INPUT_LEAF
        }
    );
    // Leaf 0 = đúng base mỗi cửa sổ; leaf 5 (`rng`) = +5 leaf — không lẫn cửa sổ.
    assert_eq!(
        assign_at_for_leaf(MMIO32.0, MMIO64.0, 0, LEAF),
        AssignAt {
            mmio32: MMIO32.0,
            mmio64: MMIO64.0
        }
    );
    assert_eq!(
        assign_at_for_leaf(MMIO32.0, MMIO64.0, 5, LEAF),
        AssignAt {
            mmio32: MMIO32.0 + 5 * LEAF,
            mmio64: MMIO64.0 + 5 * LEAF
        }
    );
    // Tràn ⇒ bão hoà ở trần (không panic); `discover` từ chối `assign-outside`/`assign-overflow`.
    assert_eq!(
        assign_at_for_leaf(u64::MAX, 0, 1, LEAF),
        AssignAt {
            mmio32: u64::MAX,
            mmio64: LEAF
        }
    );
}

#[test]
fn kt715_label_base_bang_pa_da_gan() {
    // Nhãn arena = PA **đã ghi** (đo được) khi khác 0 — đúng cho BAR32 lẫn BAR64; chưa gán ⇒
    // dự phòng (không nhãn rác).
    assert_eq!(
        label_base(AT32_INPUT_LEAF, AT64_INPUT_LEAF),
        AT32_INPUT_LEAF
    );
    assert_eq!(
        label_base(AT64_INPUT_LEAF, AT32_INPUT_LEAF),
        AT64_INPUT_LEAF
    );
    assert_eq!(label_base(0, AT64_INPUT_LEAF), AT64_INPUT_LEAF);
    assert_eq!(label_base(0, 0), 0);
}

#[test]
fn kt715_discover_chon_pa_theo_assign_at_for_leaf() {
    // BAR32 → leaf cửa sổ 32-bit; BAR64 → **cùng leaf** cửa sổ 64-bit: PA không lẫn cửa sổ.
    let mut bus = FakeBus {
        cfg: FakeCfg::blk_with_bar(1, 0xffff_c000, 0),
    };
    let out = discover(&mut bus, &policy_at(assign_kt715_win64_ok, MMIO64.1))
        .expect("BAR32 + PA leaf cửa sổ 32 phải gán được");
    assert_eq!(out.bar_kind, BarKind::Memory32);
    assert_eq!(out.bar_assigned, AT32_INPUT_LEAF);

    let mut bus = FakeBus {
        cfg: FakeCfg::blk_with_bar(4, 0xffff_c00c, 0xffff_ffff),
    };
    let out = discover(&mut bus, &policy_at(assign_kt715_win64_ok, MMIO64.1))
        .expect("BAR64 + PA leaf cửa sổ 64 phải gán được");
    assert_eq!(out.bar_kind, BarKind::Memory64);
    assert_eq!(out.bar_assigned, AT64_INPUT_LEAF);

    // Cửa sổ 64 vắng ⇒ fail-closed **có tên**, không ghi PA nào (PA 32-bit không bị dùng cho BAR64).
    let mut bus = FakeBus {
        cfg: FakeCfg::blk_with_bar(4, 0xffff_c00c, 0xffff_ffff),
    };
    let fail = discover(&mut bus, &policy_at(assign_kt715_win64_absent, 0))
        .expect_err("cửa sổ 64 vắng ⇒ BAR64 fail-closed");
    assert_eq!(fail.stage, "assign64-nowindow");
    assert_eq!(
        bus.cfg.read32(CFG_BAR0 + 16) & 0xf,
        0xc,
        "BAR4 không bị ghi PA nào"
    );
}
