// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-472** (`D2-321` Tường #3) — tác vụ U-mode của **ca (b): crash isolation**.
//!
//! Đọc `NULL` (`va = 0`) ⇒ trap `scause=13` thật. Pager **từ chối** phục vụ VA ngoài cửa sổ
//! demand và kết liễu **đúng** tác vụ này (`transition_tcb → Inactive`) — kernel + các tác vụ
//! khác sống tiếp, **0 PANIC**.
//!
//! Nếu tác vụ còn chạy tiếp được (tức pager đã map/cho qua sai), in dòng `LOI` rồi `Exit(7)` để
//! runner đỏ **trước** mọi dòng evidence khác.
#![no_std]
#![no_main]

extern crate vifast_user_abi;
use vifast_user_abi::{exit, peek_u64, put};

#[no_mangle]
pub extern "C" fn _start() -> ! {
    put(b"# pager app: kill read null\n");
    let value = peek_u64(0);
    // Không được tới đây: pager phải kết liễu tác vụ này (va=0 ngoài cửa sổ demand).
    put(b"# pager app: kill LOI con chay tiep\n");
    exit(7 + (value & 1))
}

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo<'_>) -> ! {
    exit(99)
}
