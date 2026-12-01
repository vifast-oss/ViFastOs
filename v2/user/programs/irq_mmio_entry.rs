// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-419e`** — shim `_start` cho chương trình U-mode `#![forbid(unsafe_code)]` của ảnh
//! `ktest-irq` (`v2/user/programs/irq_mmio.rs`).
//!
//! # Vì sao cần một rlib riêng (và vì sao nó vẫn 0 `unsafe`)
//!
//! `_start` là **ký hiệu vào** của ELF (`ENTRY(_start)` trong `init/init.ld`) nên bắt buộc phải
//! có `#[no_mangle]`. Từ Rust 1.82, `#[no_mangle]` là **thuộc tính unsafe**: viết nó **trong**
//! crate `#![forbid(unsafe_code)]` là lỗi biên dịch (`usage of the unsafe no_mangle attribute`),
//! kể cả dạng `#[unsafe(no_mangle)]`. Macro định nghĩa ở **crate khác** có span thuộc crate định
//! nghĩa, nên chỗ mở rộng **không** bị `unsafe_code` của crate gọi bắt — nhờ vậy chương trình giữ
//! nguyên `#![forbid(unsafe_code)]` ở cấp crate (bằng chứng biên dịch: không thể viết `unsafe`
//! trong thân chương trình) mà vẫn có `_start` đúng `ENTRY`.
//!
//! Shim này **không** chứa `unsafe`, **không** `asm!`, **không** logic: nó chỉ là **hai dòng**
//! `#[no_mangle] pub extern "C" fn _start() -> ! { $main() }`. Thân chương trình (mọi quyết định
//! `Retype`/`Map`/đọc `LSR`/ca âm) nằm trong `irq_mmio.rs`.
#![no_std]
#![forbid(unsafe_code)]

/// Khai báo `_start` (ký hiệu `ENTRY` của `init/init.ld`) gọi `$main`.
///
/// `$main:path` là hàm `-> !` của chương trình (đã lo `init_ipc_buffer` + mã thoát).
#[macro_export]
macro_rules! entry {
    ($main:path) => {
        #[no_mangle]
        pub extern "C" fn _start() -> ! {
            $main()
        }
    };
}
