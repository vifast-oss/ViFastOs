// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-432a** (`D2-296`) — `elfprobe.elf`, chương trình U-mode **nhỏ nhất** của **mốc 1** parity
//! aarch64: một ELF64 thật (do `vifast-kbuild` biên dịch cho `aarch64-unknown-none`), được
//! `vifast_plat_aarch64::userload::load_elf` nạp từ `include_bytes!` và chạy ở **EL0**, gọi
//! **đúng ba** syscall của ABI hiện có:
//!
//! | # | Syscall | Số hiệu | Bằng chứng kernel-side |
//! |---|---|---|---|
//! | 1 | `DebugPutStr` | 12 | số lần `put` + độ dài trả về (`vifast-core::syscall::dispatch`) |
//! | 2 | `ClockRead` | 11 | **hai** giá trị `CNTPCT_EL0`/`CNTFRQ_EL0` do kernel giữ |
//! | 3 | `Exit` | 14 | mã thoát + trạng thái `TCB = Inactive` đọc từ `Machine` |
//!
//! # Vì sao chương trình **không** tự khai "đã chạy"
//!
//! Bằng chứng của TAP 35 nằm ở kernel (`vifast-kbin-aarch64/src/elfprobe.rs`): kernel đọc kết quả
//! `dispatch` của **chính ba** syscall dưới đây và chỉ phát TAP khi các số ấy đúng. Vì vậy tệp này
//! không in số đo, không giữ trạng thái — nó chỉ gọi đúng ABI `[calling.aarch64]` (`x8` = số hiệu,
//! `svc #0`), nên cùng nguồn chạy được trên mọi arch mà shim hỗ trợ.
//!
//! # Vì sao **không** `init_ipc_buffer()`
//!
//! Ba syscall trên **không** đọc/ghi trang IPC buffer (chỉ `Call`/`Send`/`Recv` mới dùng), nên
//! mốc 1 giữ chương trình ở mức tối thiểu: không thêm trang, không thêm phụ thuộc.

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
    // ---- 1) `DebugPutStr` (12): in từ `.rodata` của **chính** ELF này (VA đã đăng ký với
    // `userload`, nên hook `put_str` fail-closed chấp nhận).
    put(b"# elfprobe: EL0 up\n");

    // ---- 2) `ClockRead` (11): hai lần đọc để kernel chứng minh **đơn điệu** (không lùi) và
    // khác 0. Trả `[error, value]` theo `[calling.aarch64]`.
    let first = syscall2(SYS_CLOCK_READ, 0, 0);
    let second = syscall2(SYS_CLOCK_READ, 0, 0);
    let clock_ok = first[0] == 0 && second[0] == 0 && first[1] != 0 && second[1] >= first[1];
    put(b"# elfprobe: clock ok\n");

    // ---- 3) `Exit` (14): mã 0 ⇔ hai lần đọc đồng hồ hợp lệ. `Exit` không trả về — kernel
    // chuyển `ELR_EL1` sang hàm EL1 của nó (cùng khuôn `Exit` của KT-338b/KT-339).
    exit(if clock_ok { 0 } else { EXIT_CLOCK_BAD })
}

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo<'_>) -> ! {
    exit(EXIT_PANIC)
}
