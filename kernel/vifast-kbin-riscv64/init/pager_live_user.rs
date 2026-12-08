// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-472** (`D2-321` Tường #3) — tác vụ U-mode **sống sót**: chứng minh OS **sống nguyên**
//! sau khi một tác vụ khác bị kết liễu ở ca (b).
//!
//! Chạy **sau** ca kill: `Yield` 3 lượt (scheduler kernel thật cấp lượt lại) rồi `Exit(0)`.
//! Runner đỏ nếu tác vụ này không chạy được hoặc mã thoát khác 0 — nếu kernel đã chết theo app
//! lỗi thì im lặng/treo, và watchdog của runner bắt.
#![no_std]
#![no_main]

extern crate vifast_user_abi;
use vifast_user_abi::{exit, put, yield_now};

#[no_mangle]
pub extern "C" fn _start() -> ! {
    let mut i = 0u64;
    while i < 3 {
        let _ = yield_now();
        i += 1;
    }
    put(b"# pager app: live survives after kill\n");
    exit(0)
}

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo<'_>) -> ! {
    exit(99)
}
