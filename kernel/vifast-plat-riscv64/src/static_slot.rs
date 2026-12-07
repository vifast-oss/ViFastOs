// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-77c/KT-347** — ô `static` cho object/buffer lớn, cấp phát trong `.bss` của ảnh.
//!
//! # Vì sao cần
//!
//! `Fs` của `vifast-fs` là một struct ≈ 13 KiB (64 inode + bitmap + journal). Dựng nó **trên
//! stack** qua nhiều tầng trả-về-theo-giá-trị (open → mount → empty → sret slot) làm tràn guard
//! page 64 KiB — **đúng lỗi đã đo ở KT-75** (`ktest_persist.rs:915`: "nhét thêm 16 KiB cache vào
//! cùng khung đã tràn guard page 64 KiB"). KT-75 chữa bằng cách tách khung; ở runtime shell của
//! ảnh **sản phẩm** thì `Fs` phải **sống suốt** vòng đọc lệnh, nên cách chắc chắn là để nó trong
//! `.bss` và chỉ chuyển **tham chiếu**.
//!
//! # Vì sao `unsafe` nằm ở **crate này** (không phải `vifast-kbin-riscv64`)
//!
//! Luật R5 (`v2/bin/v2`) chỉ cho `unsafe` trong danh sách đóng D2-17: `kernel/vifast-plat-*`,
//! `boot/`, `vifast-sync`, `vifast-objmem`. `vifast-kbin-riscv64` **không** thuộc danh sách ⇒ ô
//! `static` này là API **an toàn** cho crate đó, `unsafe` nằm gọn ở đây (cùng khuôn với
//! `core_bridge::MACHINE` — `static mut MaybeUninit<Machine>`).
//!
//! # An toàn
//!
//! Người dùng là runtime kernel **tuần tự trên BSP** (hart phụ park trong `rust_secondary_main`),
//! đúng giả định đã dùng cho `Machine` (D2-84) — không có truy cập song song, không giữ hai
//! `&mut` cùng lúc. `StaticSlot` một-lần-ghi của KT-77c **đã xoá** ở `KT-426` khi hết caller;
//! kiểu còn lại là [`Scratch`] — buffer ELF/đường dẫn của `proc_exec`.

use core::cell::UnsafeCell;

/// **KT-347** — ô `static` **tái dùng** cho buffer scratch tuần tự (ví dụ byte ELF đọc từ FS).
///
/// Khác `StaticSlot` (một lần ghi — đã xoá ở `KT-426`): ô này dùng lại được nhiều lượt. Bất biến
/// an toàn: chỉ
/// **một** người dùng tuần tự (vòng lặp chính của kernel trên BSP — cùng giả định D2-84 của
/// `Machine`) và **không** giữ hai `&mut` cùng lúc; `borrow` trả `&mut` trong thời gian ngắn.
pub struct Scratch<T> {
    inner: UnsafeCell<T>,
}

// SAFETY: xem khối "bất biến an toàn" ở trên — một người dùng tuần tự trên BSP.
unsafe impl<T: Send> Sync for Scratch<T> {}

impl<T> Scratch<T> {
    /// Ô chứa `value` — dùng được trong `static` (không cấp phát).
    pub const fn new(value: T) -> Self {
        Self {
            inner: UnsafeCell::new(value),
        }
    }

    /// Mượn **tạm** `&mut T` (bất biến: một người dùng tuần tự, không giữ lâu).
    ///
    /// Tên `borrow_mut` (không phải `borrow`) để không bị nhầm với `core::borrow::Borrow`.
    /// `clippy::mut_from_ref` là **chủ ý** của kiểu này: `Scratch<T>` tồn tại đúng để cho
    /// một `static` (không `static mut`) trả `&mut T` theo bất biến "một người dùng tuần tự
    /// trên BSP" — cùng lý do `UnsafeCell` tồn tại; `Sync` được `unsafe impl` có ghi rõ
    /// khối an toàn ở đầu tệp.
    #[allow(clippy::mut_from_ref)]
    pub fn borrow_mut(&self) -> &mut T {
        // SAFETY: xem khối "bất biến an toàn" ở trên.
        unsafe { &mut *self.inner.get() }
    }
}
