// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-423i`** (`D2-274` R1 PA (a)) — wire **PCI ECAM/BAR** tối giản dùng chung cho kernel.
//!
//! # Nguồn
//!
//! Tệp này chép **nguyên logic** phần transport PCI mà kernel đang dùng từ hai tệp của
//! `v2/lib/vifast-virtio`: `src/pci.rs` (config space, BAR, capability list — KT-72) và
//! `src/pcibus.rs` (quét bus/device/function, đo/gán BAR, `discover`/`probe_assigned` — KT-334,
//! `D2-231`/`D2-239`). Đây **không phải** codec VirtIO: nó là wire PCIe dùng chung
//! (`#![forbid(unsafe_code)]` của `vifast-plat-common`, test host được), nên thuộc tầng platform
//! giống [`crate::iommu_wire`]. Dời sang đây để `KT-423f` xoá được `vifast-virtio` khỏi
//! `Cargo.toml` của 6 crate kernel.
//!
//! # Vì sao `pci_wire` (không `virtio_*`)
//!
//! Ratchet B1.1 (KT-423f) cấm tên tệp/module khớp mẫu driver `virtio_*` trong kernel; tên
//! `pci_wire` nói đúng bản chất: **wire** PCI (địa chỉ ECAM, offset thanh ghi, mask BAR,
//! capability list) — không phải driver. Phần **chạm phần cứng** (MMIO ECAM, `0xCF8/0xCFC`,
//! physmap) vẫn nằm ở `vifast-plat-{riscv64,aarch64,x86_64}/src/pci.rs`; crate này chỉ nhận
//! `&mut impl PciCfg` / `impl PciBus` và trả kết quả **thuần**.
//!
//! # Chế độ gán BAR (giữ nguyên KT-334)
//!
//! - [`discover`] — **driver tự gán** BAR (riscv64, aarch64): đo cỡ → chọn BAR memory lớn nhất →
//!   kiểm chồng lấn (BAR function khác + vùng nền tảng + kiểm riêng của platform) → ghi → đọc lại.
//! - [`probe_assigned`] — **firmware đã gán** BAR (x86_64/SeaBIOS): chỉ đọc, kiểm BAR nằm trong
//!   cửa sổ MMIO đã map, **không** ghi đè cấu hình firmware.
//!
//! Cả hai **không PANIC**: lỗi trả [`PciFail`] kèm `stage` để TAP in ra chặng đo được. Hành vi
//! và byte của ảnh không đổi so với bản ở `vifast-virtio`.

/// Vendor của mọi thiết bị virtio (Red Hat / QEMU).
pub const VENDOR_VIRTIO: u16 = 0x1af4;
/// `virtio-blk` bản transitional (legacy + modern).
pub const VIRTIO_BLK_MODERN: u16 = 0x1001;
/// `virtio-blk` bản modern-only (`disable-legacy=on`), cùng driver.
pub const VIRTIO_BLK_MODERN_ONLY: u16 = 0x1042;
/// `virtio-console`/`virtio-serial` bản transitional.
pub const VIRTIO_CONSOLE_MODERN: u16 = 0x1003;
/// `virtio-console`/`virtio-serial` bản modern-only.
pub const VIRTIO_CONSOLE_MODERN_ONLY: u16 = 0x1043;
/// `virtio-net` bản transitional.
pub const VIRTIO_NET_MODERN: u16 = 0x1000;
/// `virtio-net` bản modern-only.
pub const VIRTIO_NET_MODERN_ONLY: u16 = 0x1041;
/// `virtio-keyboard` bản transitional.
pub const VIRTIO_INPUT_KEYBOARD: u16 = 0x1012;
/// `virtio-keyboard` bản modern-only.
pub const VIRTIO_INPUT_KEYBOARD_MODERN_ONLY: u16 = 0x1052;
/// `virtio-gpu` bản modern.
pub const VIRTIO_GPU_MODERN: u16 = 0x1050;
/// `virtio-gpu` bản transitional.
pub const VIRTIO_GPU_TRANSITIONAL: u16 = 0x1010;
/// `virtio-rng` bản modern.
pub const VIRTIO_RNG_MODERN: u16 = 0x1005;
/// `virtio-rng` bản modern-only.
pub const VIRTIO_RNG_MODERN_ONLY: u16 = 0x1044;

/// Offset `vendor_id` trong header kiểu 0.
pub const CFG_VENDOR_ID: u8 = 0x00;
/// Offset `device_id`.
pub const CFG_DEVICE_ID: u8 = 0x02;
/// Offset `command` (bit 1 = memory space, bit 2 = bus master).
pub const CFG_COMMAND: u8 = 0x04;
/// Offset `status` (bit 4 = cap list có).
pub const CFG_STATUS: u8 = 0x06;
/// Offset `revision_id` trong header kiểu 0.
pub const CFG_REVISION: u8 = 0x08;
/// Offset `prog_if` (class code byte thấp).
pub const CFG_PROG_IF: u8 = 0x09;
/// Offset `subclass`.
pub const CFG_SUBCLASS: u8 = 0x0a;
/// Offset `class_code` (byte cao của class 24 bit).
pub const CFG_CLASS: u8 = 0x0b;
/// Offset `header_type` (bit 7 = nhiều function).
pub const CFG_HEADER_TYPE: u8 = 0x0e;
/// Offset BAR0; BAR thứ `i` ở `CFG_BAR0 + 4*i`.
pub const CFG_BAR0: u8 = 0x10;
/// Offset capability pointer (chỉ hợp lệ khi `status & 0x10`).
pub const CFG_CAP_PTR: u8 = 0x34;
/// `command` bit 1 — bật decode memory space (không bật ⇒ đọc BAR ra `0xffff_ffff`).
pub const COMMAND_MEMORY: u16 = 1 << 1;
/// `command` bit 2 — bật bus master (virtio DMA **cần**).
pub const COMMAND_BUS_MASTER: u16 = 1 << 2;
/// `status` bit 4 — có capability list.
pub const STATUS_CAP_LIST: u16 = 1 << 4;
/// Capability id cho vendor-specific (virtio dùng id này cho mọi cap).
pub const CAP_ID_VENDOR: u8 = 0x09;
/// Số BAR của header kiểu 0.
pub const BAR_COUNT: usize = 6;
/// Trần số vòng đi capability list (chống vòng lặp vô hạn trên thiết bị hỏng).
pub const CAP_WALK_LIMIT: usize = 64;
/// Cỡ BAR nhỏ nhất driver chấp nhận (dưới nữa là BAR hỏng/rác).
pub const BAR_MIN_BYTES: u64 = 0x1000;

/// Tên loại xung đột khi gán BAR — in evidence, **không** in số (D2-102).
pub const CONFLICT_OTHER_BAR: &str = "other_bar";
/// Xung đột với vùng nền tảng (UART/PLIC/ECAM/RAM…).
pub const CONFLICT_RESERVED: &str = "reserved";

/// Lỗi đọc/giải mã config space. Không có biến thể "đoán": thiếu cap ⇒ lỗi.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PciError {
    /// Không thấy function virtio nào trên bus đã quét (không PANIC: driver báo lỗi).
    NoDevice,
    /// Không có capability list (`status` thiếu bit 4) hoặc con trỏ 0.
    NoCapList,
    /// Đi quá [`CAP_WALK_LIMIT`] vòng — chain hỏng.
    CapWalkLimit,
    /// `next` trỏ về chính nó / về offset đã thăm — chain có vòng.
    CapLoop,
    /// Thiếu một trong bốn capability bắt buộc (common/notify/device/isr).
    CapMissing,
    /// BAR của capability chưa được gán địa chỉ (0) — chưa enumerate.
    BarUnassigned,
    /// Địa chỉ định gán **chồng lấn** BAR của function khác / vùng đã map / vùng nền tảng.
    BarConflict,
}

impl PciError {
    /// Tên để in evidence (D2-102: không in số trần).
    pub const fn name(self) -> &'static str {
        match self {
            PciError::NoDevice => "NoDevice",
            PciError::NoCapList => "NoCapList",
            PciError::CapWalkLimit => "CapWalkLimit",
            PciError::CapLoop => "CapLoop",
            PciError::CapMissing => "CapMissing",
            PciError::BarUnassigned => "BarUnassigned",
            PciError::BarConflict => "BarConflict",
        }
    }
}

/// Truy cập config space 256 byte của **một** function (bus/dev/func đã chọn từ trước).
pub trait PciCfg {
    /// Đọc 8 bit tại `off` (byte offset trong 256 byte đầu).
    fn read8(&self, off: u8) -> u8;
    /// Đọc 16 bit little-endian.
    fn read16(&self, off: u8) -> u16;
    /// Đọc 32 bit little-endian.
    fn read32(&self, off: u8) -> u32;
    /// Ghi 32 bit (dùng cho BAR probe/gán; mọi offset khác chỉ ghi khi test).
    fn write32(&mut self, off: u8, value: u32);

    /// Ghi 16 bit — mặc định đọc-sửa-ghi 32 bit (impl chỉ cần cài [`PciCfg::write32`]).
    fn write16(&mut self, off: u8, value: u16) {
        let aligned = off & !0x3;
        let shift = ((off & 0x3) as u32) * 8;
        let word = self.read32(aligned);
        let mask = 0xffffu32 << shift;
        self.write32(aligned, (word & !mask) | ((value as u32) << shift));
    }
}

impl<T: PciCfg + ?Sized> PciCfg for &mut T {
    fn read8(&self, off: u8) -> u8 {
        (**self).read8(off)
    }
    fn read16(&self, off: u8) -> u16 {
        (**self).read16(off)
    }
    fn read32(&self, off: u8) -> u32 {
        (**self).read32(off)
    }
    fn write32(&mut self, off: u8, value: u32) {
        (**self).write32(off, value)
    }
}

/// Loại BAR theo bit thuộc tính đọc lại từ mask.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarKind {
    /// BAR không gian I/O (bit 0 = 1) — legacy, driver **không** dùng.
    Io,
    /// BAR memory 32 bit.
    Memory32,
    /// BAR memory 64 bit (chiếm hai thanh ghi liền nhau).
    Memory64,
}

/// Một BAR đã đo cỡ từ mask.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bar {
    /// Chỉ số BAR (0..5).
    pub index: u8,
    /// Loại không gian/độ rộng.
    pub kind: BarKind,
    /// Cỡ (byte) suy từ mask — luỹ thừa 2.
    pub size: u64,
    /// Bit prefetchable (bit 3) — BAR của virtio đặt bit này.
    pub prefetchable: bool,
}

/// Loại thiết bị virtio mà driver tìm (blk/console/net/input/gpu/rng).
///
/// Một enum thay cho hai hàm quét riêng: driver PCI quét **một** vòng bus/device/function và so
/// khớp theo `(vendor, device)` — thêm thiết bị thứ hai **không** nhân đôi code ECAM/BAR
/// (D2-110A tinh thần "một chỗ quyết định").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VirtioKind {
    /// `virtio-blk` (0x1001/0x1042).
    Blk,
    /// `virtio-console`/`virtio-serial` (0x1003/0x1043).
    Console,
    /// `virtio-net` (0x1000/0x1041).
    Net,
    /// `virtio-keyboard` (0x1012/0x1052).
    Input,
    /// `virtio-gpu` (0x1050/0x1010).
    Gpu,
    /// `virtio-rng` (0x1005/0x1044).
    Rng,
}

impl VirtioKind {
    /// Tên để in evidence.
    pub const fn name(self) -> &'static str {
        match self {
            VirtioKind::Blk => "blk",
            VirtioKind::Console => "console",
            VirtioKind::Net => "net",
            VirtioKind::Input => "input",
            VirtioKind::Gpu => "gpu",
            VirtioKind::Rng => "rng",
        }
    }

    /// `true` ⇔ `(vendor, device)` là thiết bị của loại này.
    pub const fn matches(self, vendor: u16, device: u16) -> bool {
        if vendor != VENDOR_VIRTIO {
            return false;
        }
        match self {
            VirtioKind::Blk => device == VIRTIO_BLK_MODERN || device == VIRTIO_BLK_MODERN_ONLY,
            VirtioKind::Console => {
                device == VIRTIO_CONSOLE_MODERN || device == VIRTIO_CONSOLE_MODERN_ONLY
            }
            VirtioKind::Net => device == VIRTIO_NET_MODERN || device == VIRTIO_NET_MODERN_ONLY,
            VirtioKind::Input => {
                device == VIRTIO_INPUT_KEYBOARD || device == VIRTIO_INPUT_KEYBOARD_MODERN_ONLY
            }
            VirtioKind::Gpu => device == VIRTIO_GPU_MODERN || device == VIRTIO_GPU_TRANSITIONAL,
            VirtioKind::Rng => device == VIRTIO_RNG_MODERN || device == VIRTIO_RNG_MODERN_ONLY,
        }
    }
}

/// Đọc `(vendor_id, device_id)` từ config space.
fn read_ids(cfg: &impl PciCfg) -> (u16, u16) {
    (cfg.read16(CFG_VENDOR_ID), cfg.read16(CFG_DEVICE_ID))
}

/// Hai khoảng `[a, a+alen)` và `[b, b+blen)` có chồng lấn không (khoảng rỗng ⇒ không).
const fn range_overlaps(a: u64, alen: u64, b: u64, blen: u64) -> bool {
    if alen == 0 || blen == 0 {
        return false;
    }
    a < b.saturating_add(blen) && b < a.saturating_add(alen)
}

/// Kiểm **chồng lấn** của khoảng định gán với BAR các function khác và các vùng nền tảng.
///
/// `None` ⇒ an toàn để ghi BAR. `Some(name)` ⇒ **không** được ghi (driver fail-closed, không đè
/// im lặng). Đây là phần **thuần** của D2-110C: kernel đo BAR/vùng rồi gọi hàm này; host test
/// chứng minh nó bắt được đúng ca chồng lấn (và không bắt oan ca kề nhau).
pub fn first_conflict(
    assigned: u64,
    size: u64,
    other_bars: &[(u64, u64)],
    reserved: &[(u64, u64)],
) -> Option<&'static str> {
    if size == 0 {
        return Some(CONFLICT_RESERVED);
    }
    for (base, len) in other_bars.iter() {
        if range_overlaps(assigned, size, *base, *len) {
            return Some(CONFLICT_OTHER_BAR);
        }
    }
    for (base, len) in reserved.iter() {
        if range_overlaps(assigned, size, *base, *len) {
            return Some(CONFLICT_RESERVED);
        }
    }
    None
}

/// Suy **cỡ** BAR từ giá trị mask đọc lại sau khi ghi `0xffff_ffff` (quy tắc PCI §6.2.5.1):
/// bit thuộc tính (4 bit thấp) giữ nguyên, phần còn lại là mask cỡ ⇒ `size = (!mask)+1`.
///
/// `None` nếu mask 0 (BAR không cài) hoặc cỡ không phải luỹ thừa 2 (thiết bị trả rác — **không**
/// đoán, không làm tròn).
pub fn bar_probe(index: u8, mask_low: u32, mask_high: u32) -> Option<Bar> {
    if index as usize >= BAR_COUNT {
        return None;
    }
    let io = mask_low & 1 != 0;
    let kind = if io {
        BarKind::Io
    } else if mask_low & 0b110 == 0b100 {
        BarKind::Memory64
    } else {
        BarKind::Memory32
    };
    let keep = if io { 0x3 } else { 0xf };
    // Cỡ phải tính trong **đúng độ rộng** của BAR: BAR I/O/32-bit dùng 32 bit, BAR 64-bit dùng
    // 64 bit. `!(mask) + 1` trên u64 với mask 32 bit sẽ ra số 64 bit khổng lồ (lỗi KT-72 bắt
    // được ở test host trước khi chạy QEMU).
    let size = if kind == BarKind::Memory64 {
        let mask = ((mask_high as u64) << 32) | (mask_low as u64 & !keep);
        if mask == 0 {
            return None;
        }
        (!mask).wrapping_add(1)
    } else {
        let mask = mask_low & !(keep as u32);
        if mask == 0 {
            return None;
        }
        (!mask).wrapping_add(1) as u64
    };
    if !size.is_power_of_two() || !(16..=(1u64 << 40)).contains(&size) {
        return None;
    }
    Some(Bar {
        index,
        kind,
        size,
        prefetchable: !io && mask_low & 0b1000 != 0,
    })
}

/// Loại capability virtio.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CapType {
    /// `VIRTIO_PCI_CAP_COMMON_CFG` = 1.
    Common,
    /// `VIRTIO_PCI_CAP_NOTIFY_CFG` = 2.
    Notify,
    /// `VIRTIO_PCI_CAP_ISR_CFG` = 3.
    Isr,
    /// `VIRTIO_PCI_CAP_DEVICE_CFG` = 4.
    Device,
    /// `VIRTIO_PCI_CAP_PCI_CFG` = 5 (không dùng).
    PciCfg,
}

impl CapType {
    /// Giải mã byte `cfg_type`.
    pub const fn from_u8(value: u8) -> Option<Self> {
        match value {
            1 => Some(CapType::Common),
            2 => Some(CapType::Notify),
            3 => Some(CapType::Isr),
            4 => Some(CapType::Device),
            5 => Some(CapType::PciCfg),
            _ => None,
        }
    }
}

/// Một capability virtio đã đọc (địa chỉ **tương đối** trong BAR `bar`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VirtioCap {
    /// Loại.
    pub cap_type: CapType,
    /// Chỉ số BAR chứa vùng này.
    pub bar: u8,
    /// Offset trong BAR.
    pub offset: u32,
    /// Cỡ vùng (byte).
    pub length: u32,
}

/// Bốn capability bắt buộc + `notify_off_multiplier` + BAR chứa chúng.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VirtioCaps {
    /// Common config (feature/status/queue).
    pub common: VirtioCap,
    /// Notify (doorbell).
    pub notify: VirtioCap,
    /// ISR (đọc 1 byte, chỉ đọc chẩn đoán).
    pub isr: VirtioCap,
    /// Device-specific config (capacity/size_max/…).
    pub device: VirtioCap,
    /// `notify_off_multiplier` (byte) — địa chỉ doorbell = notify.offset + off*multiplier.
    pub notify_off_multiplier: u32,
    /// BAR chứa các vùng (driver dùng **một** BAR cho cả bốn; khác BAR ⇒ lỗi `CapMissing`).
    pub bar: u8,
}

/// Đọc capability list và lấy bốn vùng của virtio-pci.
///
/// Từ chối (không đoán): thiếu `status.cap_list`, chain có vòng, chain quá dài, thiếu vùng bắt
/// buộc, hoặc các vùng không cùng một BAR (driver chỉ map một BAR).
pub fn parse_caps(cfg: &impl PciCfg) -> Result<VirtioCaps, PciError> {
    let status = cfg.read16(CFG_STATUS);
    let ptr = cfg.read8(CFG_CAP_PTR);
    if status & STATUS_CAP_LIST == 0 || ptr == 0 || ptr & 0x3 != 0 {
        return Err(PciError::NoCapList);
    }
    let mut common: Option<VirtioCap> = None;
    let mut notify: Option<(VirtioCap, u32)> = None;
    let mut isr: Option<VirtioCap> = None;
    let mut device: Option<VirtioCap> = None;
    let mut visited: u64 = 0;
    let mut off = ptr;
    let mut steps = 0usize;
    loop {
        steps += 1;
        if steps > CAP_WALK_LIMIT {
            return Err(PciError::CapWalkLimit);
        }
        let bit = (off >> 2) as u32;
        if off & 0x3 != 0 || bit >= 64 || visited & (1u64 << bit) != 0 {
            return Err(PciError::CapLoop);
        }
        visited |= 1u64 << bit;
        let id = cfg.read8(off);
        let next = cfg.read8(off.wrapping_add(1));
        if id == CAP_ID_VENDOR {
            if let Some(cap_type) = CapType::from_u8(cfg.read8(off.wrapping_add(3))) {
                let cap = VirtioCap {
                    cap_type,
                    bar: cfg.read8(off.wrapping_add(4)),
                    offset: cfg.read32(off.wrapping_add(8)),
                    length: cfg.read32(off.wrapping_add(12)),
                };
                match cap_type {
                    CapType::Common => common = Some(cap),
                    CapType::Notify => {
                        let multiplier = cfg.read32(off.wrapping_add(16));
                        notify = Some((cap, multiplier));
                    }
                    CapType::Isr => isr = Some(cap),
                    CapType::Device => device = Some(cap),
                    CapType::PciCfg => {}
                }
            }
        }
        if next == 0 {
            break;
        }
        // PCI **không** bắt buộc `next` tăng dần (cap list chỉ là danh sách liên kết trong 256
        // byte) ⇒ chỉ chống vòng bằng tập offset đã thăm, **không** đòi thứ tự tăng.
        off = next;
    }
    let (common, notify, isr, device) = match (common, notify, isr, device) {
        (Some(c), Some(n), Some(i), Some(d)) => (c, n, i, d),
        _ => return Err(PciError::CapMissing),
    };
    let bar = common.bar;
    if notify.0.bar != bar || isr.bar != bar || device.bar != bar {
        return Err(PciError::CapMissing);
    }
    Ok(VirtioCaps {
        common,
        notify: notify.0,
        isr,
        device,
        notify_off_multiplier: notify.1,
        bar,
    })
}

/// Lỗi khởi tạo PCI kèm **chặng** — fail-closed, in được lý do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PciFail {
    /// Mã lỗi.
    pub error: PciError,
    /// Chặng: `nodevice`/`chosen`/`size`/`caps`/`capbar`/`caprange`/`assign`/`conflict`/`mmu`/
    /// `bar-index`/`bar-io`/`bar-zero`/`bar-size`/`bar-unmapped`/`readback`/`command`.
    pub stage: &'static str,
}

impl PciFail {
    /// Dựng lỗi tại một chặng.
    pub const fn at(error: PciError, stage: &'static str) -> Self {
        Self { error, stage }
    }

    /// Chặng (tiện cho TAP in `stage=`).
    pub const fn stage(self) -> &'static str {
        self.stage
    }
}

/// Toàn bộ số đo của lần tìm thiết bị + gán/kiểm BAR — **giá trị đọc lại từ thiết bị**, không hằng.
///
/// Đây là **hợp** các trường mà ba platform từng khai riêng; trường không áp dụng (ví dụ
/// `ecam_pa` trên x86_64) để 0 — fail-closed: 0 không thể bị đọc nhầm thành địa chỉ hợp lệ.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PciReport {
    /// Đường truy cập (mã do platform quy ước; x86_64: ECAM/legacy).
    pub access: u8,
    /// Gốc ECAM (0 nếu dùng CF8/legacy).
    pub ecam_base: u64,
    /// Số function **có mặt** đã thấy trước khi dừng quét.
    pub functions_seen: u32,
    /// Bus của thiết bị.
    pub bus: u8,
    /// Device.
    pub dev: u8,
    /// Function.
    pub func: u8,
    /// Vendor id.
    pub vendor: u16,
    /// Device id.
    pub device: u16,
    /// Class code 24 bit.
    pub class: u32,
    /// Revision id.
    pub revision: u8,
    /// Subclass.
    pub subclass: u8,
    /// Programming interface.
    pub prog_if: u8,
    /// `header_type`.
    pub header_type: u8,
    /// Chỉ số BAR chứa capability.
    pub bar_index: u8,
    /// Loại BAR.
    pub bar_kind: BarKind,
    /// Cỡ BAR đo từ mask.
    pub bar_size: u64,
    /// Địa chỉ BAR dùng để truy cập (driver gán **hoặc** firmware đã gán).
    pub bar_base: u64,
    /// Địa chỉ driver **gán** (bằng `bar_base` với chế độ firmware).
    pub bar_assigned: u64,
    /// Giá trị **đọc lại** sau khi gán (bằng `bar_base` với chế độ firmware).
    pub bar_readback: u64,
    /// `command` đọc lại sau khi bật memory + bus master.
    pub command: u16,
    /// Bốn capability + `notify_off_multiplier`.
    pub caps: VirtioCaps,
    /// Địa chỉ ECAM của function (0 nếu không áp dụng).
    pub ecam_addr: u64,
    /// Địa chỉ **PA** của ECAM (0 nếu không áp dụng).
    pub ecam_pa: u64,
    /// Địa chỉ **VA** của ECAM (0 nếu không áp dụng).
    pub ecam_va: u64,
    /// Số BAR **có địa chỉ** của function khác đã đối chiếu chồng lấn.
    pub other_bars: u16,
    /// Số vùng nền tảng đã đối chiếu.
    pub reserved_ranges: u16,
    /// `true` ⇔ đã kiểm chồng lấn trước khi gán.
    pub overlap_checked: bool,
    /// `true` ⇔ mọi capability có `offset + length <= bar_size`.
    pub cap_ranges_ok: bool,
}

/// Dải quét bus/device/function của một platform.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScanRange {
    /// Số bus (aarch64 suy từ cửa sổ ECAM đã map; riscv64 = 1).
    pub buses: u16,
    /// Số device mỗi bus.
    pub devices: u8,
    /// Số function mỗi device.
    pub functions: u8,
}

impl ScanRange {
    /// Dải quét tường minh.
    pub const fn new(buses: u16, devices: u8, functions: u8) -> Self {
        Self {
            buses,
            devices,
            functions,
        }
    }
}

/// Truy cập config space PCI **theo địa chỉ (bus, device, function)** của một platform.
///
/// `Cfg` là kiểu `PciCfg` của platform (`Ecam` trên riscv64/aarch64, `Function` trên x86_64).
/// Nhờ trait này, vòng quét và phép đo BAR nằm **một chỗ** trong crate thuần.
pub trait PciBus {
    /// Kiểu truy cập config space của một function.
    type Cfg<'a>: PciCfg
    where
        Self: 'a;

    /// Truy cập config space của `(bus, dev, func)`.
    fn cfg(&mut self, bus: u8, dev: u8, func: u8) -> Self::Cfg<'_>;

    /// Địa chỉ bằng chứng của function: `(ecam_addr, ecam_pa, ecam_va)`.
    ///
    /// Mặc định `(0, 0, 0)` cho platform không dùng ECAM (hoặc không muốn in).
    fn evidence(&self, _bus: u8, _dev: u8, _func: u8) -> (u64, u64, u64) {
        (0, 0, 0)
    }
}

/// **KT-682 (D2-340)** — chọn cửa sổ MMIO theo **loại BAR** đo được từ PCI config:
///
/// - BAR `Memory64` (virtio hiện đại) → cửa sổ **MMIO64** runtime đọc từ DTB
///   (`platcfg::pci_mmio64_*`); cửa sổ này rỗng (`window64_bytes == 0`, tức DTB
///   thiếu/hỏng `ranges` ⇒ nguồn rơi về hằng dự phòng) ⇒ **fail-closed có tên**
///   `assign64-nowindow`, tuyệt đối không ép BAR 64-bit xuống cửa sổ 32-bit.
/// - BAR `Memory32` → cửa sổ **MMIO32** runtime (`platcfg::pci_mmio_*`).
/// - BAR I/O / cửa sổ rỗng / `base + size` tràn hoặc không nằm trọn trong cửa
///   sổ đã chọn (`checked_add`) ⇒ lỗi có tên, không ghi BAR.
///
/// Logic thuần này nằm ở [`select_window`] (host-test được); platform chỉ cung
/// cấp các cửa sổ runtime qua [`DriverAssign`]. Điểm áp: `discover` kiểm ngay
/// trước khi ghi BAR; `vifast-plat-riscv64::pci::init_for*` + `mmu::map_mmio`
/// là điểm tiêu thụ thật (gán + map + in dòng
/// `# pci: mmio64=0x… source=dtb|const`).
pub const ASSIGN64_LEAF_BYTES: u64 = 2 << 20;

/// Chọn cửa sổ cho BAR theo loại — trả một trong hai cửa sổ của chính sách.
///
/// Chỉ là phép chọn; kiểm tràn/nằm-trọn diễn ra ở `discover` bằng
/// `checked_add` (xem [`checked_bar_end`]).
pub const fn select_window(
    kind: BarKind,
    window32: (u64, u64),
    window64: (u64, u64),
) -> (u64, u64) {
    match kind {
        BarKind::Memory64 => window64,
        _ => window32,
    }
}

/// `base + size` có tràn không — `None` ⇔ tràn 64-bit (fail-closed, không wrap).
pub const fn checked_bar_end(base: u64, size: u64) -> Option<u64> {
    base.checked_add(size)
}

/// **`KT-694`** — **hai** PA ứng viên cho một lần gán BAR "tại chỗ" (`init_for_at*` của
/// `vifast-plat-riscv64`): `mmio32` dùng khi BAR đo được là `Memory32`, `mmio64` khi là
/// `Memory64`. Một trường `0` ⇔ **không** có PA cho cửa sổ ấy ⇒ nơi gọi trả 0 và `discover`
/// fail-closed **có tên**, tuyệt đối không rơi sang cửa sổ kia.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AssignAt {
    /// PA khi BAR là `Memory32` (cửa sổ MMIO32 runtime).
    pub mmio32: u64,
    /// PA khi BAR là `Memory64` (cửa sổ MMIO64 runtime).
    pub mmio64: u64,
}

impl AssignAt {
    /// Cùng **một** PA cho mọi loại BAR — ngữ nghĩa chữ ký cũ `init_for_at(kind, base)`
    /// (trước KT-694).
    pub const fn both(pa: u64) -> Self {
        AssignAt {
            mmio32: pa,
            mmio64: pa,
        }
    }
}

/// **`KT-694`** — chọn PA gán BAR theo **loại BAR đã đo** (audit P2-9 mục 11):
///
/// - `Memory32` → `at.mmio32` (hành vi cũ, không đổi);
/// - `Memory64` → `at.mmio64` **chỉ khi** cửa sổ 64-bit dùng được (`window64_ok`,
///   tức `platcfg::pci_mmio64_window_ok()`); cửa sổ vắng ⇒ `None` ⇒ nơi gọi trả 0 ⇒
///   `discover` fail-closed `assign64-nowindow` — không gán PA ngoài cửa sổ;
/// - `Io` ⇒ `None` (`discover` từ chối `assign-io` trước khi dùng PA).
pub const fn select_assign_at(bar_kind: BarKind, at: AssignAt, window64_ok: bool) -> Option<u64> {
    match bar_kind {
        BarKind::Memory64 => {
            if window64_ok {
                Some(at.mmio64)
            } else {
                None
            }
        }
        BarKind::Memory32 => Some(at.mmio32),
        BarKind::Io => None,
    }
}

/// **`KT-694`** — dời PA nằm **trong** cửa sổ MMIO32 sang **cùng offset** của cửa sổ MMIO64
/// (BAR `Memory64` phải nhận PA 64-bit, không nhận PA 32-bit của chữ ký cũ `init_for_at(kind,
/// base)`). PA **ngoài** cửa sổ 32 — đã là PA cửa sổ 64 hoặc rác — giữ nguyên; `discover` kiểm
/// nằm-trọn và từ chối `assign-outside`.
pub const fn relocate_to_window64(pa: u64, window32: (u64, u64), window64_base: u64) -> u64 {
    match pa.checked_sub(window32.0) {
        Some(off) if window32.1 != 0 && off < window32.1 => match window64_base.checked_add(off) {
            Some(moved) => moved,
            None => pa,
        },
        _ => pa,
    }
}

/// **`KT-715`** — cặp PA ứng viên cho **một leaf** của **hai** cửa sổ MMIO: `mmio32` = leaf
/// trong cửa sổ 32-bit, `mmio64` = **cùng leaf** trong cửa sổ 64-bit (bão hoà ở trần —
/// [`discover`](fn@discover) kiểm nằm-trọn bằng [`checked_bar_end`]).
///
/// **Một nguồn** cho `vifast-plat-riscv64::pci::assign_at_for`: caller có sẵn **cả hai** PA (rig
/// đọc cửa sổ runtime) không phải tự tính leaf, và **không** phải đoán loại BAR của thiết bị —
/// `discover` đo rồi [`select_assign_at`] chọn. Cửa sổ vắng ⇒ một trường nhận offset trên nền
/// `0`; tầng chọn PA của nền tảng vẫn fail-closed (`assign64-nowindow`) vì cờ
/// `platcfg::pci_mmio64_window_ok()` là `false`.
pub const fn assign_at_for_leaf(
    window32: u64,
    window64: u64,
    leaf_index: u64,
    leaf_bytes: u64,
) -> AssignAt {
    AssignAt {
        mmio32: window32.saturating_add(leaf_index.saturating_mul(leaf_bytes)),
        mmio64: window64.saturating_add(leaf_index.saturating_mul(leaf_bytes)),
    }
}

/// **`KT-715`** — PA **nhãn** của arena `pci_mmio`: PA mà `discover` **đã ghi** (`measured`) khi
/// khác `0`, ngược lại `fallback` (thiết bị vắng hoặc lần gán hỏng). Nhãn vì thế luôn **bằng**
/// PA đã gán — hết nguồn lệch nhãn của chữ ký một-PA `init_for_at(kind, base)` khi thiết bị là
/// `Memory32` **hoặc** `Memory64`.
pub const fn label_base(measured: u64, fallback: u64) -> u64 {
    if measured != 0 {
        measured
    } else {
        fallback
    }
}

/// Chính sách gán BAR khi **driver tự gán** (riscv64, aarch64).
#[derive(Clone, Copy, Debug)]
pub struct DriverAssign {
    /// Địa chỉ gán cho từng loại thiết bị (mỗi loại một leaf), **theo loại BAR
    /// đã đo** (**KT-682** P1-1): callback nhận cả [`BarKind`] để BAR32 luôn
    /// rơi vào cửa sổ MMIO32 và BAR64 vào MMIO64 — một callback mù `BarKind`
    /// sẽ từ chối oan BAR32 khi MMIO64 khả dụng (`assign-outside`).
    pub base: fn(VirtioKind, BarKind) -> u64,
    /// Base cửa sổ MMIO 32-bit đã map.
    pub window_base: u64,
    /// Cỡ cửa sổ MMIO 32-bit.
    pub window_bytes: u64,
    /// Base cửa sổ MMIO 64-bit (**KT-682**: BAR `Memory64` gán vào đây).
    ///
    /// `0` + `window64_bytes == 0` ⇔ cửa sổ 64-bit không khả dụng (DTB thiếu/hỏng
    /// `ranges` ở riscv64) ⇒ BAR 64-bit fail-closed `assign64-nowindow`. aarch64
    /// chưa tiêu thụ MMIO64 nên để 0 (BAR64 của aarch64 vẫn fail-closed có tên
    /// thay vì âm thầm ép vào cửa sổ 32-bit như trước KT-682).
    pub window64_base: u64,
    /// Cỡ cửa sổ MMIO 64-bit khả dụng (0 ⇔ không khả dụng).
    pub window64_bytes: u64,
    /// Cỡ BAR lớn nhất chấp nhận.
    pub max_bar: u64,
}

/// Chính sách tìm thiết bị của một platform.
#[derive(Clone, Copy)]
pub struct PciPolicy {
    /// Loại thiết bị virtio cần tìm.
    pub kind: VirtioKind,
    /// **`KT-840`** — bỏ qua `skip` function **khớp đầu tiên** trước khi nhận: `0` = function
    /// khớp đầu (mọi caller cũ), `1` = function khớp **thứ hai** (tablet sau bàn phím — hai loại
    /// dùng chung device id `0x1012/0x1052` nên không thể phân biệt bằng id).
    pub skip: u32,
    /// Dải quét.
    pub scan: ScanRange,
    /// Cách gán/kiểm BAR.
    pub assign: DriverAssign,
    /// Vùng nền tảng **cấm** gán BAR vào (base, size).
    pub reserved: &'static [(u64, u64)],
    /// Kiểm chồng lấn riêng của platform (ví dụ leaf page table của riscv64).
    pub extra_conflict: Option<fn(u64, u64) -> bool>,
}

/// Đo một BAR **đang có** của function rồi **khôi phục nguyên giá trị cũ**.
///
/// Trả `(base, Bar)`; `None` nếu BAR I/O, mask rác, hoặc cỡ không phải luỹ thừa 2 (không đoán).
/// Việc khôi phục giá trị cũ là bắt buộc với chế độ firmware (x86_64): driver **không** được
/// phá cấu hình SeaBIOS đã gán khi chỉ đi đo.
pub fn probe_bar(cfg: &mut impl PciCfg, index: u8) -> Option<(u64, Bar)> {
    if index as usize >= BAR_COUNT {
        return None;
    }
    let off = CFG_BAR0 + index * 4;
    let raw_low = cfg.read32(off);
    if raw_low & 1 != 0 {
        return None;
    }
    let is_64 = raw_low & 0b110 == 0b100;
    let raw_high = if is_64 { cfg.read32(off + 4) } else { 0 };
    let base = ((raw_low as u64) & !0xf) | ((raw_high as u64) << 32);
    cfg.write32(off, 0xffff_ffff);
    let mask_low = cfg.read32(off);
    let mask_high = if is_64 {
        cfg.write32(off + 4, 0xffff_ffff);
        let high = cfg.read32(off + 4);
        cfg.write32(off + 4, raw_high);
        high
    } else {
        0
    };
    cfg.write32(off, raw_low);
    let bar = bar_probe(index, mask_low, mask_high)?;
    Some((base, bar))
}

/// Chọn BAR memory **lớn nhất** của function (modern virtio-pci: BAR4 64-bit).
pub fn choose_bar(cfg: &mut impl PciCfg) -> Option<(u8, BarKind, u64)> {
    let mut chosen: Option<(u8, BarKind, u64)> = None;
    let mut index = 0u8;
    while (index as usize) < BAR_COUNT {
        let off = CFG_BAR0 + index * 4;
        let raw = cfg.read32(off);
        let is_io = raw & 1 != 0;
        let is_64 = !is_io && raw & 0b110 == 0b100;
        if !is_io {
            if let Some((_, bar)) = probe_bar(cfg, index) {
                let better = match chosen {
                    None => true,
                    Some((_, _, size)) => bar.size > size,
                };
                if better {
                    chosen = Some((bar.index, bar.kind, bar.size));
                }
            }
        }
        index += if is_64 { 2 } else { 1 };
    }
    chosen
}

/// `true` ⇔ mọi capability nằm **trọn** trong BAR (`offset + length <= bar_size`).
pub fn caps_fit(caps: &VirtioCaps, bar_size: u64) -> bool {
    let fits = |cap: &VirtioCap| cap.offset as u64 + cap.length as u64 <= bar_size;
    fits(&caps.common) && fits(&caps.notify) && fits(&caps.device) && fits(&caps.isr)
}

/// Bật decode memory + bus master (DMA) rồi đọc lại — virtio cần **cả hai**.
fn enable_command(cfg: &mut impl PciCfg) -> Result<u16, PciFail> {
    let command = cfg.read16(CFG_COMMAND) | COMMAND_MEMORY | COMMAND_BUS_MASTER;
    cfg.write16(CFG_COMMAND, command);
    let command = cfg.read16(CFG_COMMAND);
    if command & (COMMAND_MEMORY | COMMAND_BUS_MASTER) != COMMAND_MEMORY | COMMAND_BUS_MASTER {
        return Err(PciFail::at(PciError::BarUnassigned, "command"));
    }
    Ok(command)
}

/// Ghi BAR `index` = `assigned` rồi đọc lại; so sánh trên **địa chỉ** (che 4 bit thuộc tính).
fn assign_bar(
    cfg: &mut impl PciCfg,
    index: u8,
    kind: BarKind,
    assigned: u64,
) -> Result<u64, PciFail> {
    let off = CFG_BAR0 + index * 4;
    cfg.write32(off, assigned as u32);
    if kind == BarKind::Memory64 {
        cfg.write32(off + 4, (assigned >> 32) as u32);
    }
    // Thanh ghi BAR giữ 4 bit thuộc tính (prefetchable/kind/space) ở lần đọc lại — địa chỉ thật
    // là phần đã che 4 bit thấp (PCI §6.2.5.1). So sánh trên địa chỉ, không trên raw.
    let attr_mask = 0xfu64;
    let readback = ((cfg.read32(off) as u64) & !attr_mask)
        | if kind == BarKind::Memory64 {
            (cfg.read32(off + 4) as u64) << 32
        } else {
            0
        };
    if readback != assigned {
        return Err(PciFail::at(PciError::BarUnassigned, "readback"));
    }
    Ok(readback)
}

/// Quét **mọi function khác** trong dải quét, đo BAR memory đã có địa chỉ và kiểm chồng lấn với
/// `[assigned, assigned+size)`.
///
/// Trả số BAR đã đối chiếu. Ghi mask rồi **khôi phục** giá trị cũ (xem [`probe_bar`]) — không phá
/// cấu hình thiết bị khác. Fail-closed: chồng lấn ⇒ `BarConflict`.
fn conflict_with_other_bars<B: PciBus>(
    link: &mut B,
    scan: ScanRange,
    target: (u8, u8, u8),
    assigned: u64,
    size: u64,
    reserved: &[(u64, u64)],
) -> Result<u16, PciFail> {
    let mut count = 0u16;
    for bus in 0..scan.buses {
        // Dải quét do `ScanRange` chặn; ép sau khi biên do vòng lặp bảo đảm.
        let bus = bus as u8;
        for dev in 0..scan.devices {
            for func in 0..scan.functions {
                if (bus, dev, func) == target {
                    continue;
                }
                let mut cfg = link.cfg(bus, dev, func);
                if cfg.read16(CFG_VENDOR_ID) == 0xffff {
                    continue;
                }
                let mut index = 0u8;
                while (index as usize) < BAR_COUNT {
                    let off = CFG_BAR0 + index * 4;
                    let raw = cfg.read32(off);
                    let is_io = raw & 1 != 0;
                    let is_64 = !is_io && raw & 0b110 == 0b100;
                    if !is_io && raw & !0xf != 0 {
                        if let Some((base, bar)) = probe_bar(&mut cfg, index) {
                            if base != 0 {
                                count = count.saturating_add(1);
                                if range_overlaps(assigned, size, base, bar.size) {
                                    return Err(PciFail::at(PciError::BarConflict, "other_bar"));
                                }
                            }
                        }
                    }
                    index += if is_64 { 2 } else { 1 };
                }
            }
        }
    }
    if let Some(name) = first_conflict(assigned, size, &[], reserved) {
        return Err(PciFail::at(PciError::BarConflict, name));
    }
    Ok(count)
}

/// Quét dải, tìm thiết bị `policy.kind`, **tự gán** BAR rồi đọc capability.
pub fn discover<B: PciBus>(link: &mut B, policy: &PciPolicy) -> Result<PciReport, PciFail> {
    let mut functions_seen = 0u32;
    let mut matched = 0u32;
    let mut found: Option<(u8, u8, u8)> = None;
    'scan: for bus in 0..policy.scan.buses {
        // Dải quét đã bị `ScanRange` chặn ở `u16`; ép sau khi biên do vòng lặp bảo đảm.
        let bus = bus as u8;
        for dev in 0..policy.scan.devices {
            for func in 0..policy.scan.functions {
                let cfg = link.cfg(bus, dev, func);
                if cfg.read16(CFG_VENDOR_ID) == 0xffff {
                    continue;
                }
                functions_seen += 1;
                let (vendor, device) = read_ids(&cfg);
                if policy.kind.matches(vendor, device) {
                    // **`KT-840`** — `skip` chọn function khớp thứ `skip+1` (0 = đầu tiên).
                    if matched == policy.skip {
                        found = Some((bus, dev, func));
                        break 'scan;
                    }
                    matched += 1;
                }
            }
        }
    }
    let (bus, dev, func) = found.ok_or(PciFail::at(PciError::NoDevice, "nodevice"))?;
    // Giai đoạn 1: đọc nhận dạng + chọn BAR + capability (chỉ cần `cfg`, không cần `link`).
    let facts = {
        let mut cfg = link.cfg(bus, dev, func);
        let (vendor, device) = read_ids(&cfg);
        let revision = cfg.read8(CFG_REVISION);
        let prog_if = cfg.read8(CFG_PROG_IF);
        let subclass = cfg.read8(CFG_SUBCLASS);
        let class =
            ((cfg.read8(CFG_CLASS) as u32) << 16) | ((subclass as u32) << 8) | prog_if as u32;
        let header_type = cfg.read8(CFG_HEADER_TYPE);
        let (bar_index, bar_kind, bar_size) =
            choose_bar(&mut cfg).ok_or(PciFail::at(PciError::BarUnassigned, "chosen"))?;
        if !(BAR_MIN_BYTES..=policy.assign.max_bar).contains(&bar_size) {
            return Err(PciFail::at(PciError::BarUnassigned, "size"));
        }
        // Capability **trước** khi gán: cần biết BAR chứa common/notify/device/isr có đúng BAR này.
        let caps = parse_caps(&cfg).map_err(|error| PciFail::at(error, "caps"))?;
        if caps.bar != bar_index || caps.common.bar != bar_index {
            return Err(PciFail::at(PciError::CapMissing, "capbar"));
        }
        let cap_ranges_ok = caps_fit(&caps, bar_size);
        if !cap_ranges_ok {
            return Err(PciFail::at(PciError::CapMissing, "caprange"));
        }
        (
            vendor,
            device,
            class,
            revision,
            subclass,
            prog_if,
            header_type,
            bar_index,
            bar_kind,
            bar_size,
            caps,
        )
    };
    let (
        vendor,
        device,
        class,
        revision,
        subclass,
        prog_if,
        header_type,
        bar_index,
        bar_kind,
        bar_size,
        caps,
    ) = facts;
    let cap_ranges_ok = caps_fit(&caps, bar_size);
    let assigned = (policy.assign.base)(policy.kind, bar_kind);
    // **KT-682** — BAR I/O không có cửa sổ MMIO nào chứa được: fail-closed có tên,
    // không ép vào cửa sổ 32-bit như cách cũ.
    if bar_kind == BarKind::Io {
        return Err(PciFail::at(PciError::BarUnassigned, "assign-io"));
    }
    // **KT-682** — chọn cửa sổ theo loại BAR: `Memory64` → MMIO64 runtime,
    // `Memory32` → MMIO32 runtime. Cửa sổ 64-bit rỗng (DTB thiếu/hỏng `ranges`,
    // nguồn là hằng dự phòng) ⇒ fail-closed `assign64-nowindow`; không ghi BAR 64-bit
    // vào hằng biên dịch hay cửa sổ 32-bit.
    let (win_base, win_bytes) = select_window(
        bar_kind,
        (policy.assign.window_base, policy.assign.window_bytes),
        (policy.assign.window64_base, policy.assign.window64_bytes),
    );
    if bar_kind == BarKind::Memory64 && win_bytes == 0 {
        return Err(PciFail::at(PciError::BarUnassigned, "assign64-nowindow"));
    }
    let win_end = match win_base.checked_add(win_bytes) {
        Some(end) => end,
        None => return Err(PciFail::at(PciError::BarUnassigned, "assign-overflow")),
    };
    let assigned_end = match checked_bar_end(assigned, bar_size) {
        Some(end) => end,
        None => return Err(PciFail::at(PciError::BarUnassigned, "assign-overflow")),
    };
    if assigned < win_base || assigned_end > win_end {
        return Err(PciFail::at(PciError::BarUnassigned, "assign-outside"));
    }
    // CAO-2 (D2-110C): kiểm chồng lấn **trước** khi ghi BAR; chồng lấn ⇒ fail-closed.
    let other_bars = conflict_with_other_bars(
        link,
        policy.scan,
        (bus, dev, func),
        assigned,
        bar_size,
        policy.reserved,
    )?;
    if let Some(conflict) = policy.extra_conflict {
        if conflict(assigned, bar_size) {
            return Err(PciFail::at(PciError::BarConflict, "mmu"));
        }
    }
    // Giai đoạn 2: ghi BAR + đọc lại + bật command (cần `cfg` mới, `link` đã hết mượn).
    let (readback, command) = {
        let mut cfg = link.cfg(bus, dev, func);
        let readback = assign_bar(&mut cfg, bar_index, bar_kind, assigned)?;
        let command = enable_command(&mut cfg)?;
        (readback, command)
    };
    let (ecam_addr, ecam_pa, ecam_va) = link.evidence(bus, dev, func);
    Ok(PciReport {
        access: 0,
        ecam_base: 0,
        functions_seen,
        bus,
        dev,
        func,
        vendor,
        device,
        class,
        revision,
        subclass,
        prog_if,
        header_type,
        bar_index,
        bar_kind,
        bar_size,
        bar_base: assigned,
        bar_assigned: assigned,
        bar_readback: readback,
        command,
        caps,
        ecam_addr,
        ecam_pa,
        ecam_va,
        other_bars,
        reserved_ranges: policy.reserved.len() as u16,
        overlap_checked: true,
        cap_ranges_ok,
    })
}

/// Tìm thiết bị `kind` trong một function **đã biết**, kiểm BAR **firmware đã gán** và đọc
/// capability (x86_64/SeaBIOS — **không** ghi đè địa chỉ firmware).
pub fn probe_assigned<C: PciCfg>(
    cfg: &mut C,
    kind: VirtioKind,
    mapped: fn(u64, u64) -> bool,
    max_bar: u64,
) -> Result<PciReport, PciFail> {
    let (vendor, device) = read_ids(cfg);
    if !kind.matches(vendor, device) {
        return Err(PciFail::at(PciError::NoDevice, "nodevice"));
    }
    let revision = cfg.read8(CFG_REVISION);
    let prog_if = cfg.read8(CFG_PROG_IF);
    let subclass = cfg.read8(CFG_SUBCLASS);
    let class = ((cfg.read8(CFG_CLASS) as u32) << 16) | ((subclass as u32) << 8) | prog_if as u32;
    let header_type = cfg.read8(CFG_HEADER_TYPE);
    let caps = parse_caps(cfg).map_err(|error| PciFail::at(error, "caps"))?;
    let bar_index = caps.bar;
    if bar_index as usize >= BAR_COUNT {
        return Err(PciFail::at(PciError::BarUnassigned, "bar-index"));
    }
    let off = CFG_BAR0 + bar_index * 4;
    let raw_low = cfg.read32(off);
    if raw_low & 1 != 0 {
        // BAR không gian I/O: virtio-pci modern dùng BAR memory — không đoán.
        return Err(PciFail::at(PciError::BarUnassigned, "bar-io"));
    }
    let is_64 = raw_low & 0b110 == 0b100;
    let raw_high = if is_64 { cfg.read32(off + 4) } else { 0 };
    let bar_base = ((raw_low as u64) & !0xf) | ((raw_high as u64) << 32);
    if bar_base == 0 {
        return Err(PciFail::at(PciError::BarUnassigned, "bar-zero"));
    }
    let (_, bar) =
        probe_bar(cfg, bar_index).ok_or(PciFail::at(PciError::BarUnassigned, "bar-size"))?;
    if !(BAR_MIN_BYTES..=max_bar).contains(&bar.size) {
        return Err(PciFail::at(PciError::BarUnassigned, "bar-size"));
    }
    if !mapped(bar_base, bar.size) {
        return Err(PciFail::at(PciError::BarUnassigned, "bar-unmapped"));
    }
    let cap_ranges_ok = caps_fit(&caps, bar.size);
    if !cap_ranges_ok {
        return Err(PciFail::at(PciError::CapMissing, "caprange"));
    }
    let command = enable_command(cfg)?;
    Ok(PciReport {
        access: 0,
        ecam_base: 0,
        functions_seen: 0,
        bus: 0,
        dev: 0,
        func: 0,
        vendor,
        device,
        class,
        revision,
        subclass,
        prog_if,
        header_type,
        bar_index,
        bar_kind: bar.kind,
        bar_size: bar.size,
        bar_base,
        bar_assigned: bar_base,
        bar_readback: bar_base,
        command,
        caps,
        ecam_addr: 0,
        ecam_pa: 0,
        ecam_va: 0,
        other_bars: 0,
        reserved_ranges: 0,
        overlap_checked: true,
        cap_ranges_ok,
    })
}

/// Tên kiểu BAR để in evidence (D2-102: in từ biến, không chép chuỗi trong test).
pub const fn bar_kind_name(kind: BarKind) -> &'static str {
    match kind {
        BarKind::Io => "io",
        BarKind::Memory32 => "mem32",
        BarKind::Memory64 => "mem64",
    }
}
