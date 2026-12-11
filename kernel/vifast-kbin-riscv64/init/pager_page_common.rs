// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-711b`** — một nguồn cho **trang backend** của pager nhiều client trên ảnh
//! `product-pager`: kernel (`proc_pager.rs`), client A (`pager_demand_user.rs`) và client B
//! (`pager_share_user.rs`) cùng đọc tệp này, nên VA / mẫu dữ liệu / vị trí marker / cách tính
//! từng word chỉ có **một** định nghĩa.
//!
//! # Vì sao dữ liệu là hàm `word(i)` chứ không phải mảng chép tay
//!
//! Kernel dựng `BACKEND_PAGE` bằng [`backend_page`] (mảng `[u64; 512]` const) rồi chép sang Frame
//! demand **một lần** ở lượt miss; hai client kiểm lại **toàn bộ** 512 word. Mọi sai lệch nội
//! dung (map sai PA, chép thiếu, hit trả trang khác) đều làm client `Exit` mã khác 0 — runner đỏ.
//!
//! # Marker chia sẻ
//!
//! Client A ghi [`A_MARKER`] vào word [`A_WORD`]; client B (lượt **hit**, cùng Frame PA) phải đọc
//! lại đúng marker đó rồi ghi [`B_MARKER`] vào word [`B_WORD`]. Kernel đọc PA thật sau khi cả hai
//! `Exit(0)` ⇒ chứng minh hai VSpace cùng một Frame PA và ghi của client này thấy ở client kia.

#![allow(dead_code)]

/// VA **chưa map** mà cả hai client chạm — cửa sổ demand của ảnh `product-pager`.
pub const DEMAND_VA: u64 = 0x6000_0000;
/// Cỡ trang demand (4 KiB).
pub const PAGE_BYTES: usize = 4096;
/// Số word 8 B của một trang.
pub const PAGE_WORDS: usize = PAGE_BYTES / 8;
/// Word đầu của trang backend — client A cũ đọc hằng này (giữ nguyên giá trị của `KT-472`).
pub const MAGIC: u64 = 0x344b_4735_3732_4444;
/// Word client A ghi đè (offset 64 B, giữ đúng vị trí `pager_demand_user.rs` cũ).
pub const A_WORD: usize = 8;
/// Marker client A ghi vào [`A_WORD`].
pub const A_MARKER: u64 = MAGIC ^ 0x5a5a;
/// Word client B ghi (offset 128 B — tách khỏi marker của A).
pub const B_WORD: usize = 16;
/// Marker client B ghi vào [`B_WORD`].
pub const B_MARKER: u64 = MAGIC ^ 0x1234_5678;

/// Word `index` của trang backend — hàm thuần, cùng kết quả ở kernel và hai client.
pub const fn word(index: usize) -> u64 {
    MAGIC.wrapping_add((index as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15))
}

/// Toàn bộ trang backend (512 word) — kernel chép **một lần** ở lượt miss.
pub const fn backend_page() -> [u64; PAGE_WORDS] {
    let mut page = [0u64; PAGE_WORDS];
    let mut index = 0usize;
    while index < PAGE_WORDS {
        page[index] = word(index);
        index += 1;
    }
    page
}

/// Giá trị client B **phải** thấy ở word `index`: word backend, trừ vị trí A đã ghi.
pub const fn expected_after_a(index: usize) -> u64 {
    if index == A_WORD {
        A_MARKER
    } else {
        word(index)
    }
}
