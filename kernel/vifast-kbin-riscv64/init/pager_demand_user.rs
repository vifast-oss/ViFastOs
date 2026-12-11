// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-472** (`D2-321` Tường #3) — tác vụ U-mode của **ca (a): demand page fault thật**.
//!
//! Chạm [`pages::DEMAND_VA`] — một VA **chưa** có PTE trong VSpace của chính nó (ảnh/stack/IPC
//! buffer của `load_init_slot` đều nằm dưới `0x4010_0000`) ⇒ trap `scause=13` thật. Kernel
//! **không** PANIC: `on_u_exception` → `Machine::inject_fault` → `fault_ep`; pager `Frame.Map` +
//! `Reply` rồi instruction lỗi **chạy lại** — đọc được mẫu [`pages::MAGIC`] pager ghi vào trang
//! trước khi map.
//!
//! **`KT-711b`** — client A kiểm **toàn bộ** 512 word của trang backend (không chỉ word 0), rồi
//! ghi marker [`pages::A_MARKER`] vào [`pages::A_WORD`] để client B (lượt hit cùng Frame PA) đọc
//! lại. Mã `Exit` khác 0 ở mọi sai lệch ⇒ runner đỏ, không giả xanh.
#![no_std]
#![no_main]

extern crate vifast_user_abi;
use vifast_user_abi::{exit, peek_u64, poke_u64, put};

#[path = "pager_page_common.rs"]
mod pages;

#[no_mangle]
pub extern "C" fn _start() -> ! {
    put(b"# pager app: demand touch va=0x60000000\n");
    // Chạm word 0: PTE chưa có ⇒ fault thật; lượt chạy lại mới đọc được.
    if peek_u64(pages::DEMAND_VA) != pages::MAGIC {
        put(b"# pager app: demand gia tri sai (khong duoc map dung)\n");
        exit(1)
    }
    // Kiểm **toàn bộ** trang: pager chép nguyên trang backend ở lượt miss.
    let mut index = 0usize;
    while index < pages::PAGE_WORDS {
        if peek_u64(pages::DEMAND_VA + index as u64 * 8) != pages::word(index) {
            put(b"# pager app: demand trang sai noi dung\n");
            exit(1)
        }
        index += 1;
    }
    // Trang phải map `R|W|U`: ghi marker rồi đọc lại; B sẽ thấy marker này.
    poke_u64(pages::DEMAND_VA + pages::A_WORD as u64 * 8, pages::A_MARKER);
    if peek_u64(pages::DEMAND_VA + pages::A_WORD as u64 * 8) != pages::A_MARKER {
        put(b"# pager app: demand thieu quyen ghi\n");
        exit(2)
    }
    put(b"# pager app: demand full page ok words=512\n");
    put(b"# pager app: demand resumed exact instr ok\n");
    exit(0)
}

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo<'_>) -> ! {
    exit(99)
}
