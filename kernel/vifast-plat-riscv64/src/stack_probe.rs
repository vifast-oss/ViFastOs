// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-892`** (`DM-21b`) — feature chẩn đoán **`stack-probe`** (không default, ngoài T2): đo
//! watermark `0xA5` trên **stack S-mode per-hart** (64 KiB) của các đường boot/exec thật.
//!
//! # Vì sao
//!
//! `DM-21` (cap `MAX_INIT_PAGES` 96→160) chỉ GO nếu stack đỉnh ≤ `49.152 B` (biên ≥ 16 KiB trên
//! 64 KiB). KT-887/KT-891 dựng dự phóng từ frame disassembly; feature này cho **bằng chứng đo**:
//! tô `0xA5` phần chưa dùng của stack ngay đầu boot (`arm`), rồi trước `halt(0)` quét từ đáy lên
//! byte đầu khác `0xA5` ⇒ `used = top - first_dirty` (in dòng `# stack: …`, `proc_halt::evidence`).
//!
//! # Bất biến / an toàn
//!
//! `unsafe` nằm ở **crate nền tảng** (`vifast-plat-riscv64`, thuộc D2-17) — `vifast-kbin-*`
//! **không** thêm `unsafe`; `vifast-core` **không** có static nào. Feature **không default** ⇒
//! ảnh T2/ảnh sản phẩm thường (không bật) 0 đổi hành vi. Vùng `[bottom, sp)` là phần **chưa
//! dùng** của stack hart đang chạy (`mmu::stack_range_of`, linker thật), ghi `u8` một lượt, không
//! chạm frame đang chạy. `arm`/`scan`/`overflow` đều `#[inline(never)]` để không làm phồng frame
//! của hàm đo.
use core::arch::asm;
use core::fmt;
use core::sync::atomic::{AtomicBool, Ordering};

use vifast_plat_common::smp::MAX_HARTS;

/// Byte watermark.
const FILL: u8 = 0xA5;

/// Hart đã `arm` (chỉ những hart này mới được `scan`/in — hart chưa tô không có watermark).
static ARMED: [AtomicBool; MAX_HARTS] = [const { AtomicBool::new(false) }; MAX_HARTS];

/// `sp` hiện tại (đọc thanh ghi, không cấp phát).
fn current_sp() -> u64 {
    let sp: u64;
    // SAFETY: chỉ đọc thanh ghi `sp`; không đổi bộ nhớ/cờ.
    unsafe {
        asm!("mv {sp}, sp", sp = out(reg) sp, options(nomem, nostack, preserves_flags));
    }
    sp
}

/// **Arm** watermark cho hart hiện tại: tô `0xA5` toàn bộ `[bottom, sp)` (phần stack chưa dùng).
///
/// Gọi ở đầu `rust_main` (BSP) và đầu `rust_secondary_main` (AP) — trước mọi khung lớn nào của
/// đường boot. Trả `sp` đã kẹp (bằng chứng phụ cho log nếu cần).
#[inline(never)]
pub fn arm_current() -> u64 {
    let hart = crate::smp::hart_index();
    let (bottom, top) = crate::mmu::stack_range_of(hart);
    let sp = current_sp();
    let hi = sp.clamp(bottom, top);
    if hi > bottom {
        // SAFETY: `[bottom, sp)` là phần chưa dùng của stack S-mode của **chính** hart này
        // (`stack_range_of` đọc layout linker thật); ghi 1 byte/lần, không chạm frame đang chạy.
        unsafe {
            core::ptr::write_bytes(bottom as *mut u8, FILL, (hi - bottom) as usize);
        }
    }
    if let Some(slot) = ARMED.get(hart) {
        slot.store(true, Ordering::Release);
    }
    hi
}

/// **`KT-892`** — `true` ⇔ hart `hart` đã được `arm` (feature `stack-probe`).
pub fn armed(hart: usize) -> bool {
    ARMED
        .get(hart)
        .map(|slot| slot.load(Ordering::Acquire))
        .unwrap_or(false)
}

/// Quét watermark của hart `hart`: `(bottom, top, used)`, `used = top - first_dirty` với
/// `first_dirty` là byte **đầu tiên** khác `0xA5` tính từ `bottom` (0 = chưa có trang nào bị chạm).
#[inline(never)]
pub fn scan(hart: usize) -> (u64, u64, u64) {
    let (bottom, top) = crate::mmu::stack_range_of(hart);
    let bytes = (top - bottom) as usize;
    let mut first_dirty = bytes;
    let mut index = 0usize;
    // SAFETY: `[bottom, top)` là stack S-mode RW đã map của hart (linker layout); đọc volatile để
    // trình biên dịch không gộp/loại bỏ phép quét.
    unsafe {
        let base = bottom as *const u8;
        while index < bytes {
            if core::ptr::read_volatile(base.add(index)) != FILL {
                first_dirty = index;
                break;
            }
            index += 1;
        }
    }
    (bottom, top, (bytes - first_dirty) as u64)
}

/// In một dòng ổn định: `# stack: hart=<h> top=0x… bottom=0x… used=<N> free=<M> pct=<N*100/64636>…`.
///
/// `pct` = `used * 100 / (top - bottom)` (phần trăm, số nguyên) — không phụ thuộc hằng viết tay.
pub fn write_line<W: fmt::Write>(w: &mut W, hart: usize) -> fmt::Result {
    let (bottom, top, used) = scan(hart);
    let total = top.saturating_sub(bottom).max(1);
    let free = total.saturating_sub(used);
    writeln!(
        w,
        "# stack: hart={} top=0x{:x} bottom=0x{:x} used={} free={} pct={}",
        hart,
        top,
        bottom,
        used,
        free,
        used.saturating_mul(100) / total
    )
}

/// **`KT-892`** — feature `stack-guard-probe`: đệ quy `#[inline(never)]` với mảng 4 KiB/frame để
/// tràn vào **guard page** phía dưới stack (sau khi đã in watermark) ⇒ trap guard thật
/// `PANIC: guard page fault scause=0xf …` + `halt(1)`; dùng để chứng minh guard còn hiệu lực.
#[cfg(feature = "stack-guard-probe")]
#[inline(never)]
pub fn overflow(salt: u8) -> u64 {
    let mut frame = [salt; 4096];
    let _ = core::hint::black_box(&mut frame);
    let child = overflow(core::hint::black_box(salt.wrapping_add(1)));
    // Đọc lại `frame` SAU lời gọi đệ quy ⇒ frame 4 KiB phải sống trên stack suốt đệ quy (không
    // bị tối ưu thành tail-call), nhờ vậy mỗi tầng chiếm một trang và chạm guard thật.
    child.wrapping_add(u64::from(core::hint::black_box(&frame)[4095]))
}
