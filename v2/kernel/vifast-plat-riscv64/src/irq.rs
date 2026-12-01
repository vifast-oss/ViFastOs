// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-419`** (`D2-269`) — cầu nối **IRQ theo line** giữa PLIC và core `IrqTable`.
//!
//! # Vì sao phải có "pending bitmap + drain" (chống deadlock, `D2-238`)
//!
//! Handler ngắt **không được** gọi [`crate::core_bridge::with_machine`]: nếu hart đang giữ khoá
//! `IrqMcsLock` mà bị ngắt (cửa sổ hẹp trước khi guard tắt `sstatus.SIE`) thì handler sẽ quay lại
//! **cùng** khoá của chính hart ⇒ self-deadlock (tiền lệ KT-316 COM1, `D2-238`). Vì vậy:
//!
//! 1. [`note_claimed`] (chạy **trong** handler ngắt) chỉ **set bit** pending của hart (atomic) +
//!    **mask** line ở PLIC — không chạm core, không lấy khoá nào;
//! 2. [`drain`] (chạy **sau** handler, ở điểm an toàn ngoài `with_machine`) đổi pending thành
//!    [`Machine::irq_deliver`] — kernel mask + `notification_signal` cho driver U-mode.
//!
//! # Ghim BSP `hart = 0`
//!
//! `KT-419` (`D2-269`, recon risk 3) chỉ bật line trên **hart đang chạy** (`2*hart+1`) và
//! `SetAffinity` ghim `hart = 0`; đa hart đầy đủ để `KT-419c`. Bit pending vẫn **per-hart** để
//! drain của hart nào chỉ nhìn việc của hart đó.
//!
//! # UART loopback cho ca ảnh thật
//!
//! [`enable_loopback_rx`] đặt `MCR.LOOPBACK` + `IER.RX_AVAILABLE`: ghi một byte vào THR là nguồn
//! RX lên mức cao ⇒ PLIC line [`UART0_IRQ`] pending **thật** (không phải IRQ giả). `LSR` đọc từ
//! mapping MMIO CPU-side (TAP `irq mmio`) được dùng làm bằng chứng thứ hai.
//!
//! `unsafe` (MMIO + atomic) nằm trong danh sách đóng `kernel/vifast-plat-*` của `D2-17`.

use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use crate::core_bridge;
use crate::{PLIC_BASE, UART0_BASE, UART0_IRQ};

/// **Line tối đa hợp lệ** (PLIC cổ điển: nguồn `1..=1023`; `0` = "không có nguồn") — trả cho
/// [`SyscallEnv::irq_line_count`](vifast_core::syscall::SyscallEnv::irq_line_count). `GetLine(0)`
/// và `GetLine(1024)` đều bị core từ chối `RangeError` 19 (`KT-419-fix`).
pub const IRQ_LINE_COUNT: u16 = 1023;
/// Số word bitmap của 1024 line.
const WORDS: usize = IRQ_LINE_COUNT as usize / 32;
/// Số hart tối đa của mô hình (`MAX_HARTS = 8`, KT-49).
const HARTS: usize = 8;

/// Bitmap line **có handler sống** (kernel cấp) — handler PLIC dùng để rẽ nhánh.
static REGISTERED: [AtomicU32; WORDS] = [const { AtomicU32::new(0) }; WORDS];
/// Số word 64-bit của bitmap pending mỗi hart.
const PEND_WORDS: usize = WORDS * 32 / 64;
/// Pending bitmap **per-hart** (bit = line đã claim, chờ drain) — mảng phẳng
/// `hart * PEND_WORDS + word` (mảng lồng của atomic không `Copy` để lặp hằng).
static PENDING: [AtomicU64; HARTS * PEND_WORDS] = [const { AtomicU64::new(0) }; HARTS * PEND_WORDS];

/// Số liệu cho TAP `# irq:` (không phải ABI).
static DELIVERED: AtomicU64 = AtomicU64::new(0);
static MASKED: AtomicU64 = AtomicU64::new(0);
static DRAINS: AtomicU64 = AtomicU64::new(0);
static SPURIOUS: AtomicU64 = AtomicU64::new(0);

/// `# irq:` — ảnh chụp bộ đếm cầu nối IRQ.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IrqReport {
    /// Số lần line có handler được claim (đã mask + đẩy pending).
    pub claimed: u64,
    /// Số lần `irq_deliver` thực sự giao cho một handler.
    pub delivered: u64,
    /// Số lượt drain (mỗi lượt = một lần rời handler external).
    pub drains: u64,
    /// Claim = 0 (spurious PLIC) — không complete theo spec.
    pub spurious: u64,
}

/// Ảnh chụp bộ đếm (TAP đọc — không in trong handler).
pub fn report() -> IrqReport {
    IrqReport {
        claimed: MASKED.load(Ordering::Relaxed),
        delivered: DELIVERED.load(Ordering::Relaxed),
        drains: DRAINS.load(Ordering::Relaxed),
        spurious: SPURIOUS.load(Ordering::Relaxed),
    }
}

/// Số line nền tảng hỗ trợ (`SyscallEnv::irq_line_count`).
pub fn line_count() -> u16 {
    IRQ_LINE_COUNT
}

/// `true` ⇔ `line` có handler sống (handler PLIC rẽ nhánh sang pending thay vì UART TX-empty).
pub fn is_registered(line: u32) -> bool {
    if line == 0 || line > u32::from(IRQ_LINE_COUNT) {
        return false;
    }
    let w = (line / 32) as usize;
    let bit = 1u32 << (line % 32);
    REGISTERED[w].load(Ordering::Relaxed) & bit != 0
}

/// Bật/tắt line ở PLIC (không đổi bitmap "có handler" — handler vẫn sở hữu line khi masked).
/// `true` ⇔ đọc lại thấy trạng thái mong muốn.
pub fn set_line(line: u16, enabled: bool) -> bool {
    let irq = u32::from(line);
    if irq == 0 || irq > u32::from(IRQ_LINE_COUNT) {
        return false;
    }
    let w = (irq / 32) as usize;
    let bit = 1u32 << (irq % 32);
    if enabled {
        REGISTERED[w].fetch_or(bit, Ordering::Relaxed);
        crate::plic::enable_irq(irq)
    } else {
        crate::plic::disable_irq(irq)
    }
}

/// `true` ⇔ line đang bật ở PLIC (đọc register thật).
pub fn line_enabled(line: u16) -> bool {
    crate::plic::irq_enabled(u32::from(line))
}

/// Hart hiện tại (từ `tp`, đặt bởi `_start`) — cùng nguồn `Platform::hart_id`.
fn current_hart() -> usize {
    use vifast_plat_common::Platform;
    crate::Riscv64Virt.hart_id()
}

/// **Trong handler ngắt** — `line` vừa được claim: đẩy pending của hart + **mask** line.
///
/// Không chạm core, không lấy khoá (xem đầu tệp). Trả `true` ⇔ là line có handler (caller đã
/// `complete` claim).
pub fn note_claimed(line: u32) -> bool {
    if !is_registered(line) {
        return false;
    }
    let hart = current_hart().min(HARTS - 1);
    let w = (line as usize / 64).min(PEND_WORDS - 1);
    PENDING[hart * PEND_WORDS + w].fetch_or(1u64 << (line % 64), Ordering::Release);
    let _ = crate::plic::disable_irq(line);
    MASKED.fetch_add(1, Ordering::Relaxed);
    true
}

/// Đếm claim = 0 (spurious) — TAP đọc.
pub fn note_spurious() {
    SPURIOUS.fetch_add(1, Ordering::Relaxed);
}

/// **Ngoài `with_machine`** — giao mọi ngắt đang pending của hart hiện tại cho core
/// (`irq_deliver`): kernel mask + `notification_signal`. Trả số ngắt đã giao.
///
/// Mỗi line một lượt [`core_bridge::with_machine`] **riêng** (không giữ khoá qua nhiều line, không
/// gọi lồng trong handler).
pub fn drain() -> usize {
    let hart = current_hart().min(HARTS - 1);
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
            let line = (w as u32) * 64 + b;
            let delivered = core_bridge::with_machine(|m| m.irq_deliver(line as u16).is_some());
            if delivered {
                n += 1;
                DELIVERED.fetch_add(1, Ordering::Relaxed);
            }
        }
    }
    n
}

/// Số bit đang pending của hart hiện tại (chẩn đoán/TAP).
pub fn pending_count() -> u32 {
    let hart = current_hart().min(HARTS - 1);
    let mut n = 0u32;
    for w in 0..PEND_WORDS {
        n += PENDING[hart * PEND_WORDS + w]
            .load(Ordering::Relaxed)
            .count_ones();
    }
    n
}

// ------------------------------------------------------------------ UART loopback (nguồn thật)

/// Thanh ghi 16550A (offset trong trang UART0).
const UART_RBR: usize = 0;
const UART_IER: usize = 1;
const UART_IIR: usize = 2;
const UART_MCR: usize = 4;
const UART_LSR: usize = 5;
/// `MCR` bit 4 — loopback.
const MCR_LOOPBACK: u8 = 0x10;
/// `IER` bit 0 — RX data available.
const IER_RX: u8 = 0x01;

fn uart_read(offset: usize) -> u8 {
    // SAFETY: `UART0_BASE + offset` nằm trong trang UART 4 KiB đã map Device RW ở `mmu::map_mmio`
    // (KT-46); `offset < 8`.
    unsafe { core::ptr::read_volatile((UART0_BASE + offset) as *const u8) }
}

fn uart_write(offset: usize, value: u8) {
    // SAFETY: như `uart_read`; chỉ ghi trong trang UART.
    unsafe { core::ptr::write_volatile((UART0_BASE + offset) as *mut u8, value) };
}

/// Bật loopback + ngắt RX: ghi THR ⇒ nguồn RX lên mức cao ⇒ PLIC line `UART0_IRQ` pending **thật**.
pub fn enable_loopback_rx() {
    uart_write(UART_MCR, MCR_LOOPBACK);
    uart_write(UART_IER, IER_RX);
}

/// Tắt loopback + ngắt RX và **đọc sạch** RBR (hạ mức nguồn → không còn pending giả).
pub fn disable_loopback_rx() {
    uart_write(UART_MCR, 0);
    uart_write(UART_IER, 0);
    let _ = uart_read(UART_RBR);
    let _ = uart_read(UART_IIR);
}

/// Ghi một byte vào THR (trong loopback ⇒ thành byte RX) để tạo một ngắt RX thật.
pub fn loopback_write_byte(value: u8) {
    uart_write(UART_RBR, value);
}

/// Đọc và **tiêu thụ** byte RX trong loopback (hạ mức nguồn `RX data available`).
pub fn loopback_read_byte() -> Option<u8> {
    if uart_read(UART_LSR) & 0x01 == 0 {
        return None;
    }
    Some(uart_read(UART_RBR))
}

/// Tạo **level transition** cho nguồn RX trong loopback: đọc sạch RBR (mức xuống thấp) rồi ghi
/// một byte mới (mức lên cao). PLIC cổ điển level-triggered không tự pending lại khi nguồn còn
/// cao sau `complete` — cùng lý do `uart_rearm_tx_irq` của KT-48.
pub fn loopback_rearm(value: u8) {
    let mut n = 0;
    while n < 16 && loopback_read_byte().is_some() {
        n += 1;
    }
    loopback_write_byte(value);
}

/// Đọc `LSR` (line status) qua MMIO kernel — 0x60 = THR empty + TEMT.
pub fn uart_lsr() -> u8 {
    uart_read(UART_LSR)
}

/// Địa chỉ PLIC (nhãn nền tảng) — dùng cho TAP evidence.
pub const fn plic_base() -> u64 {
    PLIC_BASE as u64
}

/// Line UART0 của QEMU `virt` — nguồn IRQ thật duy nhất của ảnh P1a.
pub const fn uart_line() -> u16 {
    UART0_IRQ as u16
}
