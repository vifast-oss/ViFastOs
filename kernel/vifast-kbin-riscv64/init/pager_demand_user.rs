// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-472** (`D2-321` Tường #3) — tác vụ U-mode của **ca (a): demand page fault thật**.
//!
//! Chạm [`DEMAND_VA`] — một VA **chưa** có PTE trong VSpace của chính nó (ảnh/stack/IPC buffer
//! của `load_init_slot` đều nằm dưới `0x4010_0000`) ⇒ trap `scause=13` thật. Kernel **không**
//! PANIC: `on_u_exception` → `Machine::inject_fault` → `fault_ep`; pager `Frame.Map` + `Reply`
//! rồi instruction lỗi **chạy lại** — đọc được mẫu [`MAGIC`] pager ghi vào trang trước khi map.
//!
//! Sai lệch nào cũng `Exit` mã khác 0 (runner đỏ), **không** giả xanh: (1) không fault (đọc được
//! giá trị lạ), (2) trang map nhưng nội dung sai, (3) trang map thiếu quyền ghi.
#![no_std]
#![no_main]

extern crate vifast_user_abi;
use vifast_user_abi::{exit, peek_u64, poke_u64, put};

/// VA **chưa map** trong VSpace của ảnh này — trùng [`crate::proc_pager::DEMAND_VA`] (một nguồn
/// số: kernel ghi/đọc đúng VA này, xem hằng bên `proc_pager`).
const DEMAND_VA: u64 = 0x6000_0000;
/// Mẫu pager ghi vào trang demand trước `Frame.Map` — **một nguồn**, trùng
/// [`crate::proc_pager::DEMAND_MAGIC`].
const MAGIC: u64 = 0x344b_4735_3732_4444;

#[no_mangle]
pub extern "C" fn _start() -> ! {
    put(b"# pager app: demand touch va=0x60000000\n");
    let value = peek_u64(DEMAND_VA);
    if value != MAGIC {
        put(b"# pager app: demand gia tri sai (khong duoc map dung)\n");
        exit(1)
    }
    // Trang phải map `R|W|U` (pager dùng `MapFlags` RW): ghi rồi đọc lại.
    let other = MAGIC ^ 0x5a5a;
    poke_u64(DEMAND_VA + 64, other);
    if peek_u64(DEMAND_VA + 64) != other {
        put(b"# pager app: demand thieu quyen ghi\n");
        exit(2)
    }
    put(b"# pager app: demand resumed exact instr ok\n");
    exit(0)
}

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo<'_>) -> ! {
    exit(99)
}
