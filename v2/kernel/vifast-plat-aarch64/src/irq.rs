// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-419c`** (`D2-269` Q3/Q4) — cầu **GICv3 SPI** ⇄ core `IrqTable`: bật/mask SPI thật trên
//! distributor, gom ngắt đã claim vào bitmap pending per-hart, rồi **drain** ngoài handler.
//!
//! # Vì sao handler **không** được lấy `with_machine` (D2-238)
//!
//! Cùng luật `plat-riscv64/src/irq.rs`: [`note_claimed`] chạy **trong** handler ngắt GIC — chỉ
//! set bit pending (atomic) + **mask** SPI ở `GICD_ICENABLER`; nó **không** chạm core, **không**
//! lấy khoá. [`drain`] chạy ở **điểm an toàn** (đầu mỗi `svc` từ EL0 — xem
//! `kbin-aarch64/src/umode.rs`) mới gọi [`vifast_core::Machine::irq_deliver`] dưới
//! `core_bridge::with_machine`. Nhờ vậy 0 lần `with_machine` **trong** ngắt — nếu hart đang giữ
//! `IrqMcsLock` mà bị ngắt, handler chỉ set bit nên không tự khoá lồng.
//!
//! # Namespace line = **INTID** (SPI `32..=1023`)
//!
//! `IrqControl.GetLine` của aarch64 nhận **INTID** thật: SPI `n` là INTID `32 + n`
//! (IHI 0069 §2.2.1). SGI/PPI `0..31` **không** phải SPI ⇒ `irq_line_min() = 32` để core từ chối
//! `RangeError` 19 (một handler ở dải đó không bao giờ nhận ngắt — đúng lỗi `KT-419-fix`) và
//! `irq_line_count() = 1023` (INTID đặc biệt `1020..1023` bị `set_line` từ chối thêm một lần).
//!
//! # MSI
//!
//! GICv3 **không có ITS** trên QEMU `virt` của ảnh này (DTB không có `its@…`) ⇒ **không** có MSI
//! địa chỉ MSI. [`msi_supported`] trả `false` để `IrqControl.GetMsi` fail-closed `NotSupported` 18
//! (KHÔNG `Ok` giả — D2-53 Q11); routing `(bdf, vector)` vì thế không được lập trình ở đây.
//!
//! `unsafe` (MMIO qua [`crate::gic`]) nằm trong danh sách đóng `kernel/vifast-plat-*` (D2-17).

use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

#[cfg(feature = "core")]
use crate::core_bridge;
use crate::gic;
use crate::resources::{GIC, UART0_IRQ};

/// **INTID nhỏ nhất** hợp lệ (SPI đầu tiên — SGI/PPI `0..31` loại trừ).
pub const IRQ_LINE_MIN: u16 = 32;
/// **INTID lớn nhất** hợp lệ (IHI 0069: SPI tới `1019`; `1020..1023` là INTID đặc biệt).
pub const IRQ_LINE_COUNT: u16 = 1023;
/// Số word 32-bit của bitmap INTID `0..1024`.
const WORDS: usize = 32;
/// Số hart tối đa của mô hình (`MAX_HARTS = 8`, KT-49) — pending tách theo hart.
const HARTS: usize = 8;
/// Số word 64-bit pending mỗi hart.
const PEND_WORDS: usize = 16;

/// Bitmap INTID **có handler sống** (kernel cấp) — handler GIC rẽ nhánh theo đây.
static REGISTERED: [AtomicU32; WORDS] = [const { AtomicU32::new(0) }; WORDS];
/// Pending bitmap **per-hart** (bit = INTID đã claim, chờ drain) — mảng phẳng
/// `hart * PEND_WORDS + word`.
static PENDING: [AtomicU64; HARTS * PEND_WORDS] = [const { AtomicU64::new(0) }; HARTS * PEND_WORDS];

/// Số liệu TAP `# irq:` (không phải ABI).
static DELIVERED: AtomicU64 = AtomicU64::new(0);
static MASKED: AtomicU64 = AtomicU64::new(0);
static DRAINS: AtomicU64 = AtomicU64::new(0);
static SPURIOUS: AtomicU64 = AtomicU64::new(0);
/// Số lượt `set_line` **thật** đổi được thanh ghi GIC (bằng chứng ảnh).
static PROGRAMMED: AtomicU64 = AtomicU64::new(0);

/// Ảnh chụp bộ đếm cầu nối IRQ (TAP đọc — không in trong handler).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IrqReport {
    /// Số lần INTID có handler được claim (đã mask + đẩy pending).
    pub claimed: u64,
    /// Số lần `irq_deliver` thực sự giao cho một handler.
    pub delivered: u64,
    /// Số lượt drain.
    pub drains: u64,
    /// Claim spurious (`>= 1020`).
    pub spurious: u64,
    /// Số lượt `set_line` đọc lại thấy đúng trạng thái mong muốn.
    pub programmed: u64,
}

/// Ảnh chụp bộ đếm.
pub fn report() -> IrqReport {
    IrqReport {
        claimed: MASKED.load(Ordering::Relaxed),
        delivered: DELIVERED.load(Ordering::Relaxed),
        drains: DRAINS.load(Ordering::Relaxed),
        spurious: SPURIOUS.load(Ordering::Relaxed),
        programmed: PROGRAMMED.load(Ordering::Relaxed),
    }
}

/// Số INTID nền tảng hỗ trợ (`SyscallEnv::irq_line_count`).
pub fn line_count() -> u16 {
    IRQ_LINE_COUNT
}

/// INTID nhỏ nhất hợp lệ (`SyscallEnv::irq_line_min`).
pub fn line_min() -> u16 {
    IRQ_LINE_MIN
}

/// `true` ⇔ GICv3 có ITS (địa chỉ MSI) — **luôn `false`** trên ảnh QEMU `virt` này (không ITS).
pub fn msi_supported() -> bool {
    false
}

/// Dải vector MSI — `(0, 0)` ⇔ không hỗ trợ (`IrqControl.GetMsi` fail-closed `NotSupported`).
pub fn msi_vector() -> (u16, u16) {
    (0, 0)
}

/// `true` ⇔ `intid` thuộc dải SPI và có handler sống.
pub fn is_registered(intid: u64) -> bool {
    if intid < u64::from(IRQ_LINE_MIN) || intid > u64::from(IRQ_LINE_COUNT) {
        return false;
    }
    let w = (intid / 32) as usize;
    let bit = 1u32 << (intid % 32);
    REGISTERED[w].load(Ordering::Relaxed) & bit != 0
}

/// Hart hiện tại (từ `MPIDR_EL1`) — pending tách theo hart như PLIC.
fn current_hart() -> usize {
    crate::smp::hart_index(crate::asm::read_mpidr_el1())
        .unwrap_or(0)
        .min(HARTS - 1)
}

/// Bật/tắt SPI ở distributor (đọc lại thanh ghi). `false` ⇔ INTID ngoài dải SPI hoặc GIC lỗi.
///
/// Cập nhật bitmap "có handler" **trước** khi chạm GIC: handler GIC chỉ rẽ nhánh theo bitmap nên
/// line phải được đánh dấu trước khi nó có thể tới CPU.
pub fn set_line(line: u16, enabled: bool) -> bool {
    let intid = u64::from(line);
    if intid < u64::from(IRQ_LINE_MIN) || intid > u64::from(IRQ_LINE_COUNT) {
        return false;
    }
    let w = (intid / 32) as usize;
    let bit = 1u32 << (intid % 32);
    if enabled {
        REGISTERED[w].fetch_or(bit, Ordering::Relaxed);
    }
    let hart = current_hart() as u8;
    let ok = if enabled {
        match gic::enable_spi(GIC.base, intid, hart) {
            Ok(info) => info.enabled,
            Err(_) => false,
        }
    } else {
        gic::disable_spi(GIC.base, intid).unwrap_or_default()
    };
    if ok {
        PROGRAMMED.fetch_add(1, Ordering::Relaxed);
    }
    ok
}

/// `true` ⇔ SPI đang bật (đọc `GICD_ISENABLER` thật).
pub fn line_enabled(line: u16) -> bool {
    gic::spi_enabled(GIC.base, u64::from(line))
}

/// **Trong handler GIC** — INTID vừa claim: đẩy pending của hart + **mask** SPI.
///
/// Không chạm core, không lấy khoá (xem đầu tệp). Trả `true` ⇔ là INTID có handler (caller đã
/// `end_irq`).
pub fn note_claimed(intid: u64) -> bool {
    if !is_registered(intid) {
        return false;
    }
    let hart = current_hart();
    let w = (intid as usize / 64).min(PEND_WORDS - 1);
    PENDING[hart * PEND_WORDS + w].fetch_or(1u64 << (intid % 64), Ordering::Release);
    let _ = gic::disable_spi(GIC.base, intid);
    MASKED.fetch_add(1, Ordering::Relaxed);
    true
}

/// Đếm claim spurious — TAP đọc.
pub fn note_spurious() {
    SPURIOUS.fetch_add(1, Ordering::Relaxed);
}

/// **Ngoài ngắt** — giao mọi ngắt đang pending của hart hiện tại cho core (`irq_deliver`).
///
/// Mỗi INTID một lượt [`core_bridge::with_machine`] **riêng** (không giữ khoá qua nhiều INTID,
/// không gọi trong handler). Trả số ngắt đã giao.
pub fn drain() -> usize {
    #[cfg(not(feature = "core"))]
    {
        // Không có `Machine` trong ảnh (feature `core` tắt): không có gì để giao — 0 = không ngắt.
        0
    }
    #[cfg(feature = "core")]
    {
        let hart = current_hart();
        let mut n = 0usize;
        for w in 0..PEND_WORDS {
            let bits = PENDING[hart * PEND_WORDS + w].swap(0, Ordering::AcqRel);
            if bits == 0 {
                continue;
            }
            DRAINS.fetch_add(1, Ordering::Relaxed);
            for b in 0..64u32 {
                if bits & (1u64 << b) == 0 {
                    continue;
                }
                let intid = (w as u32) * 64 + b;
                let delivered =
                    core_bridge::with_machine(|m| m.irq_deliver(intid as u16).is_some());
                if delivered {
                    n += 1;
                    DELIVERED.fetch_add(1, Ordering::Relaxed);
                }
            }
        }
        n
    }
}

/// Số bit đang pending của hart hiện tại (chẩn đoán/TAP).
pub fn pending_count() -> u32 {
    let hart = current_hart();
    let mut n = 0u32;
    for w in 0..PEND_WORDS {
        n += PENDING[hart * PEND_WORDS + w]
            .load(Ordering::Relaxed)
            .count_ones();
    }
    n
}

/// INTID của PL011 UART0 — nguồn SPI thật duy nhất của ảnh (KL-406), dùng cho ca ảnh.
pub const fn uart_intid() -> u16 {
    UART0_IRQ as u16
}

// ---------------------------------------------------------------------------------------------
// **`KT-419c`** — bằng chứng phần cứng cho runner (`# irq:`), đo bằng **đọc lại thanh ghi**
// ---------------------------------------------------------------------------------------------

/// Kết quả đo phần cứng của cầu nối IRQ aarch64 — **không** phải ABI.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GicEvidence {
    /// `GICD_CTLR` đọc lại (phải có `ARE_NS|EnableGrp1NS`, `RWP = 0`).
    pub ctlr: u32,
    /// `GICR_WAKER` của hart 0 (phải `ChildrenAsleep = 0`).
    pub waker: u32,
    /// INTID SPI đã dùng cho phép đo.
    pub spi: u16,
    /// `set_line(spi, true)` + đọc lại `GICD_ISENABLER` ⇒ bật thật.
    pub enabled: bool,
    /// `set_line(spi, false)` + đọc lại ⇒ mask thật (ngữ nghĩa `Clear`/mask của handler).
    pub masked: bool,
    /// `set_line(spi, true)` lại sau mask ⇒ unmask thật (ngữ nghĩa `Ack` mở lại line).
    pub unmasked: bool,
    /// `note_claimed(spi)` nhận đúng là line có handler (đẩy pending).
    pub claimed: bool,
    /// Số lượt `drain` đã chạy trong phép đo (phải tăng ≥ 1).
    pub drains: u64,
    /// `msi_supported()` (aarch64 **không ITS** ⇒ 0).
    pub msi: u8,
    /// Tất cả điều kiện trên cùng đúng.
    pub ok: bool,
}

/// **`KT-419c`** — phép đo IRQ trên **GIC thật** cho ảnh kiểm (runner `check_irq` khẳng định
/// dòng `# irq:` in từ đây). Không đụng `Machine` ngoài `drain()` (đọc/ghi GIC + bitmap của
/// cầu nối); gọi **sau** `core_bridge::init` (drain cần `with_machine`).
///
/// Thứ tự: enable → đọc lại → mask → đọc lại → enable lại (Ack) → `note_claimed` → `drain` →
/// mask lại (dọn). Line dùng là **SPI của PL011** (`uart_intid()` = 33) — nguồn SPI thật duy
/// nhất của ảnh; PL011 vẫn tắt `IMSC.RXIM` nên không có ngắt thật nào được bắn trong phép đo.
pub fn hardware_evidence(spi: u16) -> GicEvidence {
    let ctlr = crate::gic::distributor_ctlr(GIC.base);
    let waker = crate::gic::redistributor_waker(0).unwrap_or(0);
    let enabled = set_line(spi, true) && line_enabled(spi);
    let masked = set_line(spi, false) && !line_enabled(spi);
    // Ngữ nghĩa **Ack** (mở lại line) ở tầng nền tảng: bật lại rồi đọc thanh ghi.
    let unmasked = set_line(spi, true) && line_enabled(spi);
    let claimed = note_claimed(u64::from(spi));
    let before = report();
    let _ = drain();
    let after = report();
    // Dọn: mask lại + xoá pending còn sót của phép đo (không để ngắt giả cho pha sau).
    let _ = set_line(spi, false);
    let _ = gic::disable_spi(GIC.base, u64::from(spi));
    let ok = ctlr & gic::GICD_CTLR_ENABLE_GRP1NS != 0
        && ctlr & gic::GICD_CTLR_ARE_NS != 0
        && waker & gic::GICR_WAKER_CHILDREN_ASLEEP == 0
        && enabled
        && masked
        && unmasked
        && claimed
        && after.drains > before.drains
        && !msi_supported();
    GicEvidence {
        ctlr,
        waker,
        spi,
        enabled,
        masked,
        unmasked,
        claimed,
        drains: after.drains - before.drains,
        msi: u8::from(msi_supported()),
        ok,
    }
}
