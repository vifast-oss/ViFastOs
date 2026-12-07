// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-451`** — shim `_start` **có tham số** cho chương trình U-mode
//! `init/iommu_user.rs` (ảnh kiểm `ktest-iommu-user`).
//!
//! # Vì sao cần crate riêng (cùng khuôn `KT-419e`)
//!
//! `_start` là **ký hiệu vào** của ELF (`ENTRY(_start)` trong `init/init.ld`) nên bắt buộc phải
//! có `#[no_mangle]`; từ Rust 1.82 đó là **thuộc tính unsafe**, viết **trong** crate
//! `#![forbid(unsafe_code)]` là lỗi biên dịch. Macro định nghĩa ở **crate khác** có span thuộc
//! crate định nghĩa nên chỗ mở rộng không bị lint `unsafe_code` của crate gọi bắt — nhờ vậy
//! chương trình giữ `#![forbid(unsafe_code)]` ở cấp crate (bằng chứng biên dịch, không phải lời
//! hứa).
//!
//! # Khác `irq_mmio_entry` (KT-419e)
//!
//! Chương trình `iommu_user` cần **BDF của `virtio-rng`** (rig quét ECAM lúc boot, U-mode không
//! được tự quét PCI). Kernel hạ `sret` với `a0 = mode` (`user::enter(loaded, mode)`), nên shim
//! truyền `a0` vào `$main` — **một** tham số `u64`, không đụng CSR/thanh ghi nào khác.
#![no_std]
#![forbid(unsafe_code)]

extern crate vifast_user_abi;

/// **`#[panic_handler]` duy nhất** của chương trình (crate `#![no_std]` cần đúng một handler;
/// đặt ở crate shim này để `iommu_user.rs` không phải kéo `vifast-rt`/`alloc`/`GlobalAlloc` —
/// chương trình không cấp phát). Fail-closed: `Exit(98)` để kernel/harness thấy ảnh chết **có
/// kiểm soát**, không treo im lặng.
#[panic_handler]
fn panic(_info: &core::panic::PanicInfo<'_>) -> ! {
    vifast_user_abi::exit(98)
}

/// Khai báo `_start` (ký hiệu `ENTRY` của `init/init.ld`) gọi `$main(a0)`.
///
/// `$main:path` là hàm `-> !` nhận **một** `u64` (BDF nén của `virtio-rng`) và tự lo
/// `init_ipc_buffer` + mã thoát.
#[macro_export]
macro_rules! entry_arg {
    ($main:path) => {
        #[no_mangle]
        pub extern "C" fn _start(arg: u64) -> ! {
            $main(arg)
        }
    };
}
