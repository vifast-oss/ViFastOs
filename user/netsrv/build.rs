// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-421`** — build script **duy nhất** của crate: đặt link address cho ELF `elf-probe`.
//!
//! # Vì sao cần
//!
//! `v2/user/rt/tests/objdump-no-privileged.sh` đếm lệnh bằng `^[0-9a-f]+:` — llvm-objdump **căn
//! phải** cột địa chỉ theo bề rộng lớn nhất của ảnh, nên một ảnh link ở địa chỉ thấp
//! (`0x1_1750`) sinh dòng có **dấu cách đầu dòng** (`   11750:`) và bộ đếm ra `insns=0` ⇒ script
//! đỏ dù ELF sạch (đo được ở lần chạy đầu: `insns=0 privileged=0`).
//!
//! Ảnh U-mode thật của ViFastOs được loader map từ `0x4000_0000` (`IPC_BUFFER_VA = 0x400E_0000` (KT-831; trước đây 0x4002_0000)
//! — `spec/abi.toml`), nên probe link **cùng** địa chỉ đó: vừa khớp định dạng objdump, vừa quét
//! đúng chế độ địa chỉ của ảnh sản phẩm (`D2-101`).
//!
//! Chỉ áp cho target `riscv64` + bin `elf-probe`; mọi target khác (host test) **không** đổi gì.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let arch = std::env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    if arch == "riscv64" {
        println!("cargo:rustc-link-arg-bin=elf-probe=-Ttext=0x40000000");
    }
}
