// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-419c`** (`D2-269` Q3/Q4) — cầu **IOAPIC/LAPIC + PCI MSI** ⇄ core `IrqTable` cho x86_64.
//!
//! # Namespace line = **vector IDT** `32..=255`
//!
//! `IrqControl.GetLine(vector)` nhận **vector** thật (`[calling.x86_64]`): vector `32..=255` là
//! dải ngắt phần cứng (dưới `32` là exception, SDM Vol 3A Bảng 6-1). Vì vậy
//! [`line_min`]`= 32`, [`line_count`]`= 255`. Với **ISA IRQ** (`0..=23`) vector = `32 + irq`:
//! IOAPIC redirection entry `pin = vector - 32` (COM1 = IRQ 4 ⇒ vector `36` = `0x24` — đúng
//! [`crate::exc::VEC_SERIAL`] của KT-406).
//!
//! # Bốn mắt xích của đường ngắt
//!
//! 1. **IOAPIC** (`0xFEC0_0000`, `IOREGSEL`/`IOWIN`): ghi redirection `pin` — thứ tự **an toàn**
//!    "ghi destination (word cao) trước, word thấp (vector, mask) sau"; mask = bit 16;
//! 2. **LAPIC** (`0xFEE0_0000`): EOI (offset `0xB0`) sau khi xử lý — thiếu EOI thì LAPIC không
//!    chuyển ngắt kế và phép đo treo thay vì đỏ;
//! 3. **PCI MSI/MSI-X**: capability walk `0x05`/`0x11`, ghi địa chỉ MSI `0xFEE0_0000 | dest<<12`,
//!    data = vector. **Bảng routing `(bdf, vector)` của nền tảng** nằm ở [`MSI_ROUTES`] —
//!    **ngoài** `Machine` (`D2-269`: `Machine` phải giữ `180112 B`);
//! 4. **pending bitmap**: handler ngắt chỉ set bit + mask (`note_claimed`); [`drain`] chạy ở điểm
//!    an toàn **ngoài** ngắt mới lấy `core_bridge::with_machine` ⇒ 0 `with_machine` trong ngắt
//!    (D2-238).
//!
//! # MSI-X: chỉ số bảng = `vector - 32`
//!
//! ABI `IrqControl.GetMsi(msi_request = BDF, vector)` **không** có trường "chỉ số bảng MSI-X"
//! (`D2-269` chốt đúng 2 tham số), nên nền tảng dùng quy ước **tường minh**: entry `vector - 32`
//! của bảng MSI-X (`vector ∈ 32..=255`, bảng phải đủ lớn; thiếu ⇒ `NotSupported` 18). Driver
//! U-mode vì thế chọn vector = `32 + entry`. Quy ước này ghi trong JOURNAL + doc-comment; nếu
//! `KT-423g` cần nhiều hơn thì đó là ca nâng ABI có chủ đích, không phải đoán tại chỗ.
//!
//! `unsafe` (MMIO/cổng I/O) nằm trong danh sách đóng `kernel/vifast-plat-*` (D2-17).

use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use crate::apic;
use crate::asm;
#[cfg(feature = "core")]
use crate::core_bridge;
use crate::exc;

/// Vector IDT nhỏ nhất của ngắt phần cứng (`0..31` là exception).
pub const IRQ_LINE_MIN: u16 = 32;
/// Vector IDT lớn nhất (`255` là spurious của LAPIC — vẫn hợp lệ làm line nhưng không khuyến
/// nghị; `drain` chỉ giao khi có handler).
pub const IRQ_LINE_COUNT: u16 = 255;
/// IRQ ISA lớn nhất ánh xạ được sang IOAPIC pin (`0..23`).
pub const ISA_IRQ_MAX: u16 = 23;
/// Số hart tối đa của mô hình.
const HARTS: usize = 8;
/// Số word bitmap mỗi hart (256 line / 64).
const WORDS: usize = 4;
/// Số ô **bảng routing MSI** của nền tảng (ngoài `Machine` — `D2-269`).
pub const MAX_MSI_ROUTES: usize = 16;

/// Bitmap vector **có handler sống**.
static REGISTERED: [AtomicU32; 8] = [const { AtomicU32::new(0) }; 8];
/// Pending **per-hart** (`hart * WORDS + word`).
static PENDING: [AtomicU64; HARTS * WORDS] = [const { AtomicU64::new(0) }; HARTS * WORDS];
/// Bảng routing MSI của nền tảng: `bdf << 16 | vector`, `0` = trống (BDF `0` hợp lệ về lý thuyết
/// nhưng `0000:00:00.0` là host bridge — không có MSI; `bdf == 0` vẫn được từ chối ở `msi_route`
/// vì không có capability).
static MSI_ROUTES: [AtomicU64; MAX_MSI_ROUTES] = [const { AtomicU64::new(0) }; MAX_MSI_ROUTES];

/// Bộ đếm TAP `# irq:`.
static DELIVERED: AtomicU64 = AtomicU64::new(0);
static MASKED: AtomicU64 = AtomicU64::new(0);
static DRAINS: AtomicU64 = AtomicU64::new(0);
/// Số lượt `set_line` đọc lại thấy đúng trạng thái mong muốn (bằng chứng ảnh).
static PROGRAMMED: AtomicU64 = AtomicU64::new(0);
/// Số lượt routing MSI thành công (bằng chứng ảnh).
static MSI_ROUTED: AtomicU64 = AtomicU64::new(0);

/// Ảnh chụp bộ đếm cầu nối IRQ.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IrqReport {
    /// Số lượt claim có handler (đã mask).
    pub claimed: u64,
    /// Số lượt `irq_deliver` giao được.
    pub delivered: u64,
    /// Số lượt drain.
    pub drains: u64,
    /// Số lượt `set_line` đọc lại đúng.
    pub programmed: u64,
    /// Số lượt routing MSI thành công.
    pub msi_routed: u64,
}

/// Ảnh chụp bộ đếm.
pub fn report() -> IrqReport {
    IrqReport {
        claimed: MASKED.load(Ordering::Relaxed),
        delivered: DELIVERED.load(Ordering::Relaxed),
        drains: DRAINS.load(Ordering::Relaxed),
        programmed: PROGRAMMED.load(Ordering::Relaxed),
        msi_routed: MSI_ROUTED.load(Ordering::Relaxed),
    }
}

/// Vector lớn nhất hợp lệ.
pub fn line_count() -> u16 {
    IRQ_LINE_COUNT
}

/// Vector nhỏ nhất hợp lệ.
pub fn line_min() -> u16 {
    IRQ_LINE_MIN
}

// ---------------------------------------------------------------------------------------------
// MMIO — LAPIC / IOAPIC (dời từ `kbin-x86_64/src/comirq.rs`, `D2-269`)
// ---------------------------------------------------------------------------------------------

/// Đọc thanh ghi LAPIC (MMIO 32-bit).
pub fn lapic_read(offset: u32) -> u32 {
    asm::read_u32(apic::LAPIC_DEFAULT_BASE + offset as u64)
}

/// Ghi thanh ghi LAPIC.
pub fn lapic_write(offset: u32, value: u32) {
    asm::write_u32(apic::LAPIC_DEFAULT_BASE + offset as u64, value);
}

/// EOI LAPIC — gọi **sau** khi xử lý xong một ngắt (SDM §10.6.1).
pub fn lapic_eoi() {
    lapic_write(apic::LAPIC_EOI, 0);
}

/// ID của LAPIC BSP (đọc thanh ghi — không hardcode 0).
pub fn bsp_lapic_id() -> u8 {
    apic::lapic_id(lapic_read(apic::LAPIC_ID))
}

/// Đọc thanh ghi IOAPIC qua `IOREGSEL`/`IOWIN`.
pub fn ioapic_read(reg: u32) -> u32 {
    asm::write_u32(apic::IOAPIC_DEFAULT_BASE + apic::IOAPIC_REGSEL as u64, reg);
    asm::read_u32(apic::IOAPIC_DEFAULT_BASE + apic::IOAPIC_WIN as u64)
}

/// Ghi thanh ghi IOAPIC.
pub fn ioapic_write(reg: u32, value: u32) {
    asm::write_u32(apic::IOAPIC_DEFAULT_BASE + apic::IOAPIC_REGSEL as u64, reg);
    asm::write_u32(apic::IOAPIC_DEFAULT_BASE + apic::IOAPIC_WIN as u64, value);
}

/// Số redirection entry của IOAPIC (`IOAPICVER`).
pub fn ioapic_entries() -> u32 {
    apic::ioapic_redirection_count(ioapic_read(apic::IOAPIC_VER_REG))
}

/// Lập trình redirection `pin` → `vector`, destination = LAPIC BSP, **không** mask.
///
/// Thứ tự an toàn: ghi **destination (word cao)** trước rồi mới ghi word thấp (vector + mask = 0)
/// — nếu ngược, một ngắt có thể tới với destination cũ. ISA IRQ là **edge**, polarity **high**
/// ⇒ bit 13/15 = 0 (giữ nguyên mặc định của QEMU).
pub fn program_redirection(pin: u32, vector: u8) -> bool {
    let Some(reg) = apic::ioapic_redtbl_reg(pin) else {
        return false;
    };
    let dest = u32::from(bsp_lapic_id());
    // 1) mask pin trước khi đổi vector/destination.
    let low = ioapic_read(reg);
    ioapic_write(reg, apic::ioapic_redir_low_masked(low));
    // 2) destination (word cao, bit 24..31).
    ioapic_write(reg + 1, dest << 24);
    // 3) vector + bỏ mask.
    ioapic_write(reg, u32::from(vector));
    // 4) đọc lại: không mask, đúng vector, đúng destination.
    let low = ioapic_read(reg);
    let high = ioapic_read(reg + 1);
    !apic::ioapic_redir_is_masked(low)
        && (low & apic::LVT_VECTOR_MASK) == u32::from(vector)
        && (high >> 24) == dest
}

/// Mask một `pin` IOAPIC (không đổi vector/destination).
pub fn mask_pin(pin: u32) {
    if let Some(reg) = apic::ioapic_redtbl_reg(pin) {
        let low = ioapic_read(reg);
        ioapic_write(reg, apic::ioapic_redir_low_masked(low));
    }
}

/// `true` ⇔ redirection `pin` đang **không** mask.
pub fn pin_unmasked(pin: u32) -> bool {
    apic::ioapic_redtbl_reg(pin)
        .map(|reg| !apic::ioapic_redir_is_masked(ioapic_read(reg)))
        .unwrap_or(false)
}

// ---------------------------------------------------------------------------------------------
// Line (vector) — bật/mask qua IOAPIC cho dải ISA
// ---------------------------------------------------------------------------------------------

/// `true` ⇔ `vector` có handler sống (handler ISR rẽ nhánh theo đây).
pub fn is_registered(vector: u64) -> bool {
    if vector < u64::from(IRQ_LINE_MIN) || vector > u64::from(IRQ_LINE_COUNT) {
        return false;
    }
    let w = (vector / 32) as usize;
    let bit = 1u32 << (vector % 32);
    REGISTERED[w].load(Ordering::Relaxed) & bit != 0
}

/// Pin IOAPIC của `vector` (`vector - 32`) nếu thuộc dải ISA `0..=23`; `None` ⇔ không ánh xạ được
/// (vector `56..=255` không có nguồn IOAPIC — đăng ký handler ở đó là hợp lệ nhưng line chỉ bật
/// được khi là MSI).
pub fn isa_pin(vector: u16) -> Option<u32> {
    let irq = u32::from(vector).checked_sub(u32::from(IRQ_LINE_MIN))?;
    (irq <= u32::from(ISA_IRQ_MAX)).then_some(irq)
}

/// Bật/tắt line `vector`: dải ISA ⇒ mask/unmask IOAPIC pin thật; ngoài dải ⇒ chỉ ghi bitmap
/// (MSI: địa chỉ MSI do thiết bị phát, không qua IOAPIC). `false` ⇔ IOAPIC không đọc lại đúng.
pub fn set_line(vector: u16, enabled: bool) -> bool {
    if !(IRQ_LINE_MIN..=IRQ_LINE_COUNT).contains(&vector) {
        return false;
    }
    let w = (vector as usize) / 32;
    let bit = 1u32 << (u32::from(vector) % 32);
    if enabled {
        REGISTERED[w].fetch_or(bit, Ordering::Relaxed);
    }
    let ok = match isa_pin(vector) {
        Some(pin) => {
            if enabled {
                program_redirection(pin, vector as u8)
            } else {
                mask_pin(pin);
                true
            }
        }
        // Không có nguồn IOAPIC: trạng thái "bật" chỉ là core (MSI), không có thanh ghi để đọc.
        None => true,
    };
    if ok {
        PROGRAMMED.fetch_add(1, Ordering::Relaxed);
    }
    ok
}

/// `true` ⇔ line đang bật (đọc lại IOAPIC cho dải ISA).
pub fn line_enabled(vector: u16) -> bool {
    match isa_pin(vector) {
        Some(pin) => pin_unmasked(pin),
        None => is_registered(u64::from(vector)),
    }
}

// ---------------------------------------------------------------------------------------------
// Pending + drain (0 `with_machine` trong ngắt — D2-238)
// ---------------------------------------------------------------------------------------------

/// Hart hiện tại — ảnh `KT-419c` ghim BSP (`SetAffinity` ghim `hart = 0`); đọc LAPIC ID làm
/// bằng chứng thay vì hằng.
fn current_hart() -> usize {
    usize::from(bsp_lapic_id()).min(HARTS - 1)
}

/// **Trong handler ngắt** — vector vừa claim: đẩy pending + **mask** pin IOAPIC.
///
/// Không chạm core, không lấy khoá (xem đầu tệp). Trả `true` ⇔ có handler.
pub fn note_claimed(vector: u64) -> bool {
    if !is_registered(vector) {
        return false;
    }
    let hart = current_hart();
    let w = (vector as usize / 64).min(WORDS - 1);
    PENDING[hart * WORDS + w].fetch_or(1u64 << (vector % 64), Ordering::Release);
    if let Some(pin) = isa_pin(vector as u16) {
        mask_pin(pin);
    }
    MASKED.fetch_add(1, Ordering::Relaxed);
    true
}

/// **Ngoài ngắt** — giao pending của hart hiện tại cho core (`irq_deliver`).
pub fn drain() -> usize {
    #[cfg(not(feature = "core"))]
    {
        0
    }
    #[cfg(feature = "core")]
    {
        let hart = current_hart();
        let mut n = 0usize;
        for w in 0..WORDS {
            let bits = PENDING[hart * WORDS + w].swap(0, Ordering::AcqRel);
            if bits == 0 {
                continue;
            }
            DRAINS.fetch_add(1, Ordering::Relaxed);
            for b in 0..64u32 {
                if bits & (1u64 << b) == 0 {
                    continue;
                }
                let vector = (w as u32) * 64 + b;
                let delivered =
                    core_bridge::with_machine(|m| m.irq_deliver(vector as u16).is_some());
                if delivered {
                    n += 1;
                    DELIVERED.fetch_add(1, Ordering::Relaxed);
                }
            }
        }
        n
    }
}

/// Số bit pending của hart hiện tại.
pub fn pending_count() -> u32 {
    let hart = current_hart();
    let mut n = 0u32;
    for w in 0..WORDS {
        n += PENDING[hart * WORDS + w]
            .load(Ordering::Relaxed)
            .count_ones();
    }
    n
}

// ---------------------------------------------------------------------------------------------
// PCI MSI / MSI-X — routing ở **bảng của nền tảng**
// ---------------------------------------------------------------------------------------------

/// Địa chỉ địa chỉ MSI của LAPIC: `0xFEE0_0000 | dest << 12` (SDM Vol 3A §10.11).
pub const fn msi_address(dest: u8) -> u32 {
    0xFEE0_0000 | ((dest as u32) << 12)
}

/// `true` ⇔ nền tảng có MSI (LAPIC + PCI config). Ảnh này **có** (không ITS như aarch64).
pub fn msi_supported() -> bool {
    true
}

/// Dải vector MSI — cùng dải vector IDT `32..=255`.
pub fn msi_vector() -> (u16, u16) {
    (IRQ_LINE_MIN, IRQ_LINE_COUNT)
}

/// Đọc 32 bit config space PCI qua legacy `0xCF8`/`0xCFC`.
fn cfg_read32(bus: u8, dev: u8, func: u8, off: u8) -> u32 {
    let addr = crate::pci::legacy_cf8(bus, dev, func, off);
    asm::outl(crate::pci::CF8_PORT, addr);
    asm::inl(crate::pci::CFC_PORT + u16::from(off & 0x3))
}

/// Ghi 32 bit config space PCI.
fn cfg_write32(bus: u8, dev: u8, func: u8, off: u8, value: u32) {
    let addr = crate::pci::legacy_cf8(bus, dev, func, off);
    asm::outl(crate::pci::CF8_PORT, addr);
    asm::outl(crate::pci::CFC_PORT + u16::from(off & 0x3), value);
}

/// Tách **BDF nén** `(bus<<8)|(dev<<3)|fn` (cùng mã hoá `IOSpace.Attach`, `D2-274`).
pub const fn bdf_parts(bdf: u16) -> (u8, u8, u8) {
    (
        (bdf >> 8) as u8,
        ((bdf >> 3) & 0x1F) as u8,
        (bdf & 0x07) as u8,
    )
}

/// Ghép BDF nén từ ba trường (đối chiếu test).
pub const fn bdf_pack(bus: u8, dev: u8, func: u8) -> u16 {
    ((bus as u16) << 8) | (((dev as u16) & 0x1F) << 3) | ((func as u16) & 0x07)
}

/// Duyệt danh sách capability của function; trả `(cap_id, offset)` của **MSI** `0x05` hoặc
/// **MSI-X** `0x11` (ưu tiên MSI-X). `None` ⇔ không có capability MSI/MSI-X.
fn find_msi_cap(bus: u8, dev: u8, func: u8) -> Option<(u8, u8)> {
    let status = cfg_read32(bus, dev, func, 0x04) >> 16;
    // STATUS bit 4 (Capabilities List) — thiếu thì config space không có danh sách cap.
    if status & 0x10 == 0 {
        return None;
    }
    let mut cap = (cfg_read32(bus, dev, func, 0x34) & 0xFF) as u8;
    let mut guard = 0u32;
    let mut msi = None;
    while cap >= 0x40 && u32::from(cap) < 0x100 && guard < 64 {
        guard += 1;
        let id = (cfg_read32(bus, dev, func, cap) & 0xFF) as u8;
        match id {
            0x05 => msi = Some((0x05u8, cap)),
            0x11 => return Some((0x11, cap)),
            _ => {}
        }
        cap = ((cfg_read32(bus, dev, func, cap) >> 8) & 0xFF) as u8;
    }
    msi
}

/// Lập trình capability **MSI** (id `0x05`): address `0xFEE0_0000 | dest<<12`, data = vector,
/// enable (bit 0), clear các bit mask per-vector.
fn program_msi_cap(bus: u8, dev: u8, func: u8, cap: u8, vector: u8) -> Result<(), u64> {
    let ctrl_off = cap.wrapping_add(2);
    let ctrl = cfg_read32(bus, dev, func, ctrl_off);
    let dest = bsp_lapic_id();
    // Message Address (offset cap+4), Message Data (cap+12); 64-bit address nếu Multiple Message
    // Enable bit 7 (cap+2).
    cfg_write32(bus, dev, func, cap.wrapping_add(4), msi_address(dest));
    let wide = ctrl & 0x0080_0000 != 0;
    if wide {
        cfg_write32(bus, dev, func, cap.wrapping_add(8), 0);
        cfg_write32(bus, dev, func, cap.wrapping_add(12), u32::from(vector));
    } else {
        cfg_write32(bus, dev, func, cap.wrapping_add(8), u32::from(vector));
    }
    // Enable + clear mask bits (bit 16.. của word điều khiển).
    cfg_write32(
        bus,
        dev,
        func,
        ctrl_off,
        (ctrl & !0x0009_0000) | 0x0001_0000 | 0x1,
    );
    let back = cfg_read32(bus, dev, func, ctrl_off);
    if back & 0x1 == 0 {
        return Err(18);
    }
    let addr = cfg_read32(bus, dev, func, cap.wrapping_add(4));
    let data = if wide {
        cfg_read32(bus, dev, func, cap.wrapping_add(12))
    } else {
        cfg_read32(bus, dev, func, cap.wrapping_add(8))
    };
    if addr == msi_address(dest) && data == u32::from(vector) {
        Ok(())
    } else {
        Err(18)
    }
}

/// Lập trình bảng **MSI-X** (id `0x11`), entry = `vector - 32` (quy ước đầu tệp).
fn program_msix_cap(bus: u8, dev: u8, func: u8, cap: u8, vector: u8) -> Result<(), u64> {
    let entry = u32::from(vector) - u32::from(IRQ_LINE_MIN);
    let ctrl = cfg_read32(bus, dev, func, cap.wrapping_add(2));
    let table_size = (ctrl & 0x7FF) + 1;
    if entry >= table_size {
        // Bảng không đủ lớn cho vector đã chọn ⇒ fail-closed (`NotSupported` 18).
        return Err(18);
    }
    let bir = cfg_read32(bus, dev, func, cap.wrapping_add(4));
    let bar_index = (bir & 0x7) as u8;
    let table_offset = bir & !0x7;
    // BAR: 32-bit nếu bit 2 = 0; 64-bit nếu bit 2 = 1 (đọc BAR kế làm nửa cao — không hỗ trợ vì
    // cửa sổ MMIO của ảnh là 32-bit; fail-closed thay vì đoán).
    let bar = cfg_read32(bus, dev, func, 0x10 + bar_index * 4);
    if bar & 0x1 != 0 || bar & 0x4 != 0 {
        return Err(18);
    }
    let table_va = u64::from(bar & !0xF) + u64::from(table_offset) + u64::from(entry) * 16;
    let dest = bsp_lapic_id();
    asm::write_u32(table_va, msi_address(dest));
    asm::write_u32(table_va + 4, 0);
    asm::write_u32(table_va + 8, u32::from(vector));
    // Vector Control = 0 (không mask entry).
    asm::write_u32(table_va + 12, 0);
    // Bỏ mask chức năng (bit 14) + enable (bit 15), giữ Table Size.
    let ctrl = cfg_read32(bus, dev, func, cap.wrapping_add(2));
    cfg_write32(
        bus,
        dev,
        func,
        cap.wrapping_add(2),
        (ctrl & !0x0000_C000) | 0x0000_8000,
    );
    let back = cfg_read32(bus, dev, func, cap.wrapping_add(2));
    let addr = asm::read_u32(table_va);
    let data = asm::read_u32(table_va + 8);
    if back & 0x8000 != 0 && addr == msi_address(dest) && data == u32::from(vector) {
        Ok(())
    } else {
        Err(18)
    }
}

/// Tìm ô bảng routing của `bdf` (`None` ⇔ chưa route).
fn route_index(bdf: u16) -> Option<usize> {
    let mut i = 0usize;
    while i < MAX_MSI_ROUTES {
        let v = MSI_ROUTES[i].load(Ordering::Relaxed);
        if v != 0 && (v >> 16) as u16 == bdf {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// Ô trống của bảng routing (`None` ⇔ bảng đầy).
fn free_route() -> Option<usize> {
    let mut i = 0usize;
    while i < MAX_MSI_ROUTES {
        if MSI_ROUTES[i].load(Ordering::Relaxed) == 0 {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// **`KT-419c`** — routing MSI cho `bdf` tới `vector` (bảng của nền tảng, ngoài `Machine`).
///
/// Mã lỗi (đã chiếu về tập `errors` của `IrqControl.GetMsi`): `Busy` 14 (BDF/vector đã route),
/// `InvalidArgument` 5 (function không tồn tại), `NotSupported` 18 (không có capability
/// MSI/MSI-X, bảng MSI-X không đủ lớn, BAR không hỗ trợ).
pub fn msi_route(bdf: u16, vector: u16) -> Result<(), u64> {
    let (bus, dev, func) = bdf_parts(bdf);
    if cfg_read32(bus, dev, func, 0x00) == 0xFFFF_FFFF {
        // Không có function (vendor/device = 0xFFFF) ⇒ BDF sai.
        return Err(5);
    }
    for slot in MSI_ROUTES.iter() {
        let v = slot.load(Ordering::Relaxed);
        if v == 0 {
            continue;
        }
        if (v >> 16) as u16 == bdf || (v & 0xFFFF) as u16 == vector {
            return Err(14);
        }
    }
    let Some((id, cap)) = find_msi_cap(bus, dev, func) else {
        return Err(18);
    };
    let slot = free_route().ok_or(14u64)?;
    match id {
        0x11 => program_msix_cap(bus, dev, func, cap, vector as u8)?,
        _ => program_msi_cap(bus, dev, func, cap, vector as u8)?,
    }
    MSI_ROUTES[slot].store(
        (u64::from(bdf) << 16) | u64::from(vector),
        Ordering::Release,
    );
    MSI_ROUTED.fetch_add(1, Ordering::Relaxed);
    Ok(())
}

/// **Rollback** routing `bdf` (idempotent — `GetMsi` gọi khi core không commit được handler):
/// mask capability MSI/MSI-X rồi xoá ô bảng.
pub fn msi_unroute(bdf: u16) {
    let (bus, dev, func) = bdf_parts(bdf);
    if let Some((id, cap)) = find_msi_cap(bus, dev, func) {
        let ctrl = cfg_read32(bus, dev, func, cap.wrapping_add(2));
        let masked = if id == 0x11 {
            ctrl | 0x0000_4000 // MSI-X: Function Mask = 1 (che toàn bộ).
        } else {
            ctrl | 0x0001_0000 // MSI: bit 16 = mask toàn bộ vector.
        };
        cfg_write32(bus, dev, func, cap.wrapping_add(2), masked);
    }
    if let Some(i) = route_index(bdf) {
        MSI_ROUTES[i].store(0, Ordering::Release);
    }
}

/// `true` ⇔ `bdf` đang route MSI (TAP/ảnh kiểm).
pub fn msi_routed(bdf: u16) -> bool {
    route_index(bdf).is_some()
}

/// `true` ⇔ vector của ảnh kiểm là vector IDT phần cứng hợp lệ (dùng cho `# irq:` evidence).
pub const fn vector_ok(vector: u16) -> bool {
    vector >= IRQ_LINE_MIN && vector <= IRQ_LINE_COUNT && (vector as u8) != exc::VEC_SPURIOUS
}

// ---------------------------------------------------------------------------------------------
// **`KT-419c`** — bằng chứng phần cứng cho runner (`# irq:`), đo bằng **đọc lại thanh ghi**
// ---------------------------------------------------------------------------------------------

/// Kết quả đo phần cứng của cầu nối IRQ x86_64 — **không** phải ABI.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IrqEvidence {
    /// `LAPIC_ID` → id BSP.
    pub lapic_id: u8,
    /// `LAPIC.SVR` đọc lại (bit 8 = APIC bật; có thể 0 nếu ảnh kiểm chưa bật APIC).
    pub svr: u32,
    /// Số redirection entry của IOAPIC (`IOAPICVER`).
    pub ioapic_entries: u32,
    /// Vector đã lập trình.
    pub vector: u16,
    /// Redirection `pin = vector - 32` đọc lại: đúng vector + destination + **không** mask.
    pub redir_ok: bool,
    /// `set_line(vector, true)` đọc lại `pin_unmasked` ⇒ bật thật.
    pub line_ok: bool,
    /// `set_line(vector, false)` đọc lại ⇒ mask thật (ngữ nghĩa `Clear`).
    pub masked: bool,
    /// Bật lại line (ngữ nghĩa `Ack`) đọc lại thấy **không** mask.
    pub unmasked: bool,
    /// `note_claimed(vector)` nhận đúng vector có handler (đẩy pending).
    pub claimed: bool,
    /// Số lượt `drain` đã chạy trong phép đo (phải ≥ 1).
    pub drains: u64,
    /// `msi_supported()` — 1 ⇔ nền tảng có LAPIC + PCI config.
    pub msi_supported: u8,
    /// Kết quả `msi_route` cho BDF host bridge (`0x0000`): 18 = fail-closed "không có capability
    /// MSI/MSI-X" (ảnh không có `-device nvme`); 0 sẽ là **Ok giả** ⇒ runner ĐỎ.
    pub msi_probe: u64,
    /// Tất cả điều kiện trên cùng đúng.
    pub ok: bool,
}

/// **`KT-419c`** — phép đo IRQ trên **IOAPIC/LAPIC thật** cho ảnh kiểm (runner `check_irq`).
///
/// Dùng vector `0x24` (COM1, `exc::VEC_SERIAL`) ⇒ pin ISA 4. Trình tự: lập trình redirection →
/// đọc lại → mask (`Clear`) → bật lại → `note_claimed` → `drain` → mask lại (dọn). `msi_probe`
/// gọi `msi_route(0x0000, 0x30)` trên host bridge (không có capability MSI): phải trả 18, chứng
/// minh `GetMsi` **fail-closed** trên ảnh không có thiết bị MSI.
pub fn hardware_evidence(vector: u16) -> IrqEvidence {
    let lapic_id = bsp_lapic_id();
    let svr = lapic_read(apic::LAPIC_SVR);
    let ioapic_entries = ioapic_entries();
    let redir_ok = match isa_pin(vector) {
        Some(pin) => program_redirection(pin, vector as u8),
        None => false,
    };
    let line_ok = set_line(vector, true) && pin_unmasked(isa_pin(vector).unwrap_or(u32::MAX));
    let masked = {
        let ok = set_line(vector, false);
        let pin_masked = isa_pin(vector)
            .map(|pin| !pin_unmasked(pin))
            .unwrap_or(true);
        ok && pin_masked
    };
    // Ngữ nghĩa **Ack** ở tầng nền tảng: bật lại line rồi đọc thanh ghi.
    let unmasked = set_line(vector, true) && line_enabled(vector);
    let claimed = note_claimed(u64::from(vector));
    let before = report();
    let _ = drain();
    let after = report();
    // Dọn: tắt line + mask pin (dọn cả bitmap REGISTERED để không ảnh hưởng pha sau).
    let _ = set_line(vector, false);
    if let Some(pin) = isa_pin(vector) {
        mask_pin(pin);
    }
    // Fail-closed của MSI: host bridge không có capability MSI/MSI-X ⇒ 18.
    let msi_probe = match msi_route(0x0000, 0x30) {
        Ok(()) => {
            msi_unroute(0x0000);
            0
        }
        Err(code) => code,
    };
    let ok = ioapic_entries > 4
        && redir_ok
        && line_ok
        && masked
        && unmasked
        && claimed
        && after.drains > before.drains
        && msi_supported()
        && msi_probe == 18;
    IrqEvidence {
        lapic_id,
        svr,
        ioapic_entries,
        vector,
        redir_ok,
        line_ok,
        masked,
        unmasked,
        claimed,
        drains: after.drains - before.drains,
        msi_supported: u8::from(msi_supported()),
        msi_probe,
        ok,
    }
}
