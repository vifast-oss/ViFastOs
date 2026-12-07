// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-432c** (`D2-309`, mốc 2a parity aarch64) — `hi.elf`, chương trình **thứ hai** của
//! "ramdisk" trong ảnh aarch64 (bảng `{tên, bytes}` ở `vifast-kbin-aarch64/src/ramdisk.rs`).
//!
//! **KT-452** (`D2-314`, mốc 2a parity x86_64) dùng **cùng** tệp này cho bảng của
//! `vifast-kbin-x86_64/src/ramdisk.rs` (mục `hi`, chạy ở **CPL3** khi đường shell gõ `run hi`):
//! ba syscall dưới đây là cùng một ABI (`DebugPutStr`/`ClockRead`/`Exit`) nên **không** cần bản
//! sao mã nguồn cho từng kiến trúc — shim `vifast_user_abi` chọn backend.
//!
//! # Vì sao cần chương trình thứ hai
//!
//! `KT-432a` chứng minh **một** ELF (probe `elfprobe.elf`) nạp được từ ảnh và chạy ở EL0. Mốc 2a
//! đòi chứng minh đường `tra bảng tên → chạy chương trình **theo tên**` — muốn vậy phải có
//! **hơn một** ảnh trong bảng, nếu không "chọn theo tên" chỉ là một đường duy nhất đổi nhãn.
//! Tệp này là mục `hi` của bảng; mục `hello` là probe của `KT-432a` (giữ nguyên).
//!
//! # Vì sao **không** `init_ipc_buffer()`
//!
//! Trang IPC buffer (`0x7000_2000`) là của **pha K5/shell** (`coretest::IPC_BUF_VA`). Pha ramdisk
//! chạy sau khi ảnh shell đã `Exit`, chỉ dùng **ba** syscall không chạm trang ấy
//! (`DebugPutStr`/`ClockRead`/`Exit`) — nên chương trình không gọi `init_ipc_buffer`, và bảng dải
//! user (`MAX_USER_RANGES = 8`) không bị tiêu thêm một ô cho một trang không dùng.
//!
//! # Bằng chứng nằm ở kernel, không phải ở đây
//!
//! Kernel đếm kết quả `dispatch` của **từng** syscall dưới đây (`ramdisk::observe`), đọc mã thoát
//! và trạng thái `TCB` từ `Machine`; tệp này không tự khai "đã chạy" (cùng nguyên tắc `KT-432a`).

#![no_std]
#![no_main]

extern crate vifast_user_abi;

use vifast_user_abi::{exit, put, syscall2, SYS_CLOCK_READ};

/// Mã thoát khi `ClockRead` không đơn điệu (kernel **không** tin mã này — nó giữ hai giá trị
/// riêng; mã chỉ để phân loại nhanh trong log).
const EXIT_CLOCK_BAD: u64 = 97;
/// Mã thoát khi chương trình panic (kernel coi `exit != 0` là ĐỎ).
const EXIT_PANIC: u64 = 99;

#[no_mangle]
pub extern "C" fn _start() -> ! {
    // ---- 1) `DebugPutStr` (12): in từ `.rodata` của **chính** ELF này (VA nằm trong dải ảnh mà
    // `userload::load_elf` đã đăng ký, nên hook `put_str` fail-closed chấp nhận).
    put(b"# hi: EL0 up\n");

    // ---- 2) `ClockRead` (11): hai lần đọc để kernel chứng minh **đơn điệu** và khác 0.
    let first = syscall2(SYS_CLOCK_READ, 0, 0);
    let second = syscall2(SYS_CLOCK_READ, 0, 0);
    let clock_ok = first[0] == 0 && second[0] == 0 && first[1] != 0 && second[1] >= first[1];
    put(b"# hi: clock ok\n");

    // ---- 3) `Exit` (14): mã 0 ⇔ hai lần đọc đồng hồ hợp lệ. `Exit` không trả về — kernel
    // chuyển `ELR_EL1` sang `ramdisk::ramdisk_done` (EL1h) để in bằng chứng + TAP 36.
    exit(if clock_ok { 0 } else { EXIT_CLOCK_BAD })
}

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo<'_>) -> ! {
    exit(EXIT_PANIC)
}
