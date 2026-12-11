// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-711b`** — client **B** của pager nhiều client trên ảnh `product-pager`.
//!
//! B là **VSpace thứ hai** chạm cùng [`pages::DEMAND_VA`]. Lượt fault của B **trượt cache** ở
//! client nhưng **hit** page cache của pager: pager map lại **đúng Frame PA** đã cấp cho A, không
//! đọc backend lần hai. Vì vậy B phải thấy:
//!
//! 1. toàn bộ trang backend (512 word), và
//! 2. marker [`pages::A_MARKER`] do A ghi ở [`pages::A_WORD`] — bằng chứng **cùng PA**.
//!
//! B ghi [`pages::B_MARKER`] vào [`pages::B_WORD`]; kernel đọc PA thật sau khi B `Exit(0)` để
//! chứng minh ghi của B cũng nằm trên Frame chung. Sai lệch nào cũng `Exit` mã khác 0.
#![no_std]
#![no_main]

extern crate vifast_user_abi;
use vifast_user_abi::{exit, peek_u64, poke_u64, put};

#[path = "pager_page_common.rs"]
mod pages;

#[no_mangle]
pub extern "C" fn _start() -> ! {
    put(b"# pager app: share touch va=0x60000000\n");
    // Chạm word 0 ⇒ fault thật; pager phục vụ lượt **hit** (cùng Frame PA với A).
    if peek_u64(pages::DEMAND_VA) != pages::MAGIC {
        put(b"# pager app: share gia tri sai (khong duoc map dung)\n");
        exit(1)
    }
    // Toàn bộ trang phải đúng: backend, trừ word A đã ghi marker.
    let mut index = 0usize;
    while index < pages::PAGE_WORDS {
        let expected = pages::expected_after_a(index);
        if peek_u64(pages::DEMAND_VA + index as u64 * 8) != expected {
            put(b"# pager app: share khong thay du lieu chung\n");
            exit(3)
        }
        index += 1;
    }
    // Ghi vào Frame chung rồi đọc lại (quyền W) — kernel kiểm PA sau khi B thoát.
    poke_u64(pages::DEMAND_VA + pages::B_WORD as u64 * 8, pages::B_MARKER);
    if peek_u64(pages::DEMAND_VA + pages::B_WORD as u64 * 8) != pages::B_MARKER {
        put(b"# pager app: share thieu quyen ghi\n");
        exit(2)
    }
    if peek_u64(pages::DEMAND_VA + pages::A_WORD as u64 * 8) != pages::A_MARKER {
        put(b"# pager app: share marker A bien mat\n");
        exit(4)
    }
    put(b"# pager app: share hit ok words=512 shared=1\n");
    exit(0)
}

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo<'_>) -> ! {
    exit(99)
}
