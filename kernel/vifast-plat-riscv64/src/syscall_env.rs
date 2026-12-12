// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-726`** (`D2-362`) — **điện nguồn** của riscv64 QEMU `virt`: thi hành
//! `PowerControl.{SystemOff,SystemReset}` (object 16, method 3/4) đã được core cho phép.
//!
//! # Hai đường, cùng thứ tự
//!
//! 1. **`sifive,test`** tại [`SIFIVE_TEST_BASE`] (`0x0010_0000`, 4 KiB) — thiết bị "test" của
//!    QEMU `virt`: ghi **`0x5555`** ⇒ tắt máy (QEMU thoát mã 0), ghi **`0x7777`** ⇒ khởi động
//!    lại (reset máy; **không** dùng `-no-reboot` ở test để thấy lần boot thứ hai).
//! 2. **SBI SRST** (`EID = 0x53525354`, `FID = 0`, `a0 = 0` shutdown / `a0 = 1` cold reboot) —
//!    dự phòng khi thiết bị test **không** có/không nhận lệnh. Đây cũng là đường
//!    [`crate::debug_halt`] đã dùng cho `DebugHalt` (syscall 13).
//!
//! Đường **không có thiết bị** (`sifive,test` không có **và** SBI trả mã lỗi) ⇒ in **một** dòng
//! **có tên** `# power: <off|reset> err=no-device` rồi trả `NotSupported` **18** — fail-closed,
//! không PANIC, không đoán (D2-53 Q11). Trên `virt` đường này **không** xảy ra (đo ở
//! `test/boot/power.sh`).
//!
//! # Biên giới D2-83/D2-17
//!
//! MMIO/`ecall` SBI **chỉ** ở crate `vifast-plat-*` (danh sách đóng `unsafe`); core quyết định
//! quyền qua [`vifast_core::syscall::SyscallEnv::power`] và không biết địa chỉ thiết bị.
//!
//! # Vì sao marker in **trước** khi ghi
//!
//! Ghi `sifive,test` làm QEMU thoát **ngay** (hoặc reset) — mọi byte in **sau** đó có thể không
//! bao giờ ra khỏi bộ đệm serial. Vì vậy dòng `# power: off ok` / `# power: reset ok` in
//! **trước** lệnh ghi: đó là bằng chứng "đã tới đích", còn việc máy tắt/khởi động lại được đo
//! bằng **mã thoát QEMU** + số dòng `# k3 image=product` (xem `test/boot/power.sh`).

use core::arch::asm;
use core::ptr::write_volatile;

/// Lỗi ABI `NotSupported` 18 (`spec/abi.toml` `[errors]`) — nền tảng không có đường điện nguồn.
pub const ERR_NOT_SUPPORTED: u64 = 18;

/// Địa chỉ `sifive,test` của QEMU `virt` — **một nguồn** với bảng vùng MMIO
/// (`vifast_plat_common::resources::TEST_PAGE`), MMU map chính trang này (`Device RW`, xem
/// `mmu::map_mmio`).
pub const SIFIVE_TEST_BASE: u64 = vifast_plat_common::resources::TEST_PAGE.base;

/// Giá trị ghi `sifive,test` để **tắt máy** (QEMU thoát mã 0).
pub const TEST_PASS_OFF: u32 = 0x5555;
/// Giá trị ghi `sifive,test` để **khởi động lại**.
pub const TEST_PASS_RESET: u32 = 0x7777;

/// Loại reset của SBI SRST: `0` = shutdown, `1` = cold reboot.
const SRST_SHUTDOWN: usize = 0;
const SRST_COLD_REBOOT: usize = 1;
/// `EID`/`FID` của SBI SRST (v0.3/2.0) — `EID` = "SRST" ASCII, `FID 0` = `system_reset`.
const SRST_EID: usize = 0x5352_5354;
const SRST_FID: usize = 0;

/// Ghi một word vào `sifive,test` — `Device RW` đã map ở `mmu::map_mmio` (`0x0010_0000`, 1 leaf
/// 4 KiB). Không đọc lại: thiết bị này ghi là **hành động**, không có trạng thái đọc được.
///
/// # Safety (nội bộ)
/// `SIFIVE_TEST_BASE` là địa chỉ MMIO cố định của `virt`; cửa ghi đã được map `Device RW` trong
/// `mmu::init` **trước** khi U-mode chạy (kernel chỉ gọi hàm này từ đường syscall).
#[inline]
fn write_test(value: u32) {
    // SAFETY: MMIO của thiết bị `sifive,test` (xem tài liệu hàm); không phải con trỏ Rust.
    unsafe {
        write_volatile(SIFIVE_TEST_BASE as *mut u32, value);
    }
}

/// `SBI SRST` — trả `a0` của SBI (`0` = thành công; khác `0` = lỗi, máy **không** đổi trạng thái).
fn sbi_srst(reset_type: usize) -> usize {
    let error: usize;
    // SAFETY: `ecall` SBI hợp lệ (OpenSBI nạp trước khi vào S-mode); SBI bảo toàn mọi thanh ghi
    // trừ `a0`/`a1`; `a6` = FID, `a7` = EID theo SBI v2.0.
    unsafe {
        asm!(
            "ecall",
            in("a7") SRST_EID,
            in("a6") SRST_FID,
            inout("a0") reset_type => error,
            in("a1") 0usize, // reset_reason = none
            options(nostack),
        );
    }
    error
}

/// In marker + tắt máy. **Không trả về** trên `virt` (QEMU thoát mã 0).
///
/// `Err(18)` ⇔ `sifive,test` không nhận lệnh **và** SBI SRST trả lỗi — in dòng **có tên**
/// `# power: off err=no-device` trước khi trả.
pub fn power_off() -> Result<(), u64> {
    crate::debug_put_str("# power: off ok\n");
    write_test(TEST_PASS_OFF);
    // Không thoát (thiết bị test vắng/không nhận): dự phòng SBI SRST **im lặng** — nếu SBI nhận
    // thì máy tắt ngay tại đây, log đã có marker ở trên.
    if sbi_srst(SRST_SHUTDOWN) == 0 {
        // SBI báo thành công nhưng vẫn quay lại (không xảy ra với OpenSBI): không đoán tiếp.
        idle_forever();
    }
    crate::debug_put_str("# power: off err=no-device\n");
    Err(ERR_NOT_SUPPORTED)
}

/// In marker + khởi động lại. **Không trả về** trên `virt` (máy reset, boot lại từ đầu).
///
/// `Err(18)` ⇔ `sifive,test` không nhận lệnh **và** SBI SRST trả lỗi — in dòng **có tên**
/// `# power: reset err=no-device` trước khi trả.
pub fn power_reset() -> Result<(), u64> {
    crate::debug_put_str("# power: reset ok\n");
    write_test(TEST_PASS_RESET);
    if sbi_srst(SRST_COLD_REBOOT) == 0 {
        idle_forever();
    }
    crate::debug_put_str("# power: reset err=no-device\n");
    Err(ERR_NOT_SUPPORTED)
}

/// Chờ máy tắt/reset thay vì quay lại U-mode (không có việc gì đúng để làm sau lệnh điện nguồn
/// đã được thiết bị nhận). Không PANIC, không in thêm: QEMU đang thoát.
fn idle_forever() -> ! {
    loop {
        core::hint::spin_loop();
    }
}
