// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-461** — bin **ảnh kernel UEFI 64-bit Long Mode** của `x86_64`.
//!
//! Ảnh này **không** đi qua `-kernel`/Multiboot2/PVH: `boot/uefi-x86_64` đọc
//! `\EFI\VIFAST\KERNEL.ELF` từ ESP, cấp trang đúng `p_paddr` (linker `linker-uefi.ld`, base
//! `0x0040_0000`), đặt bản ghi `UefiHandoffV1` trên trang **reserved**, rồi sau
//! `ExitBootServices` nhảy **`sysv64`** vào `_uefi_entry` với `rdi = handoff_pa`.
//!
//! `src/main.rs` (ảnh `-kernel`/ktest/sản phẩm) **không** được include ở đây — hai đường boot có
//! chế độ CPU khác nhau (protected mode 32-bit vs Long Mode 64-bit) và link script khác nhau.
//! Chỉ phần dùng chung (`vifast-plat-x86_64`) được tái dùng.

#![no_std]
#![no_main]

mod uefi_entry;
