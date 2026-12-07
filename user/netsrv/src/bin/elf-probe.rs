// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-421`** (`D2-275`) — `elf-probe`: ELF **tối thiểu** của crate `vifast-netsrv`.
//!
//! # Vì sao có tệp này
//!
//! `KT-421` là crate **thư viện** (không phải dịch vụ chạy được — `KT-421b`/`421c` mới nối ảnh),
//! nên nó **không** sinh ra ELF nào. Nhưng DoD của task đòi
//! `v2/user/rt/tests/objdump-no-privileged.sh <elf>` ⇒ **0 lệnh đặc quyền** (`D2-101`: ranh giới
//! an ninh là **mức đặc quyền**, không phải cú pháp `unsafe`) — không có ELF thì không có gì để
//! quét. `elf-probe` chỉ để **sinh artefact** đó:
//!
//! * `vifast_rt::entry(|| {})` — `init_ipc_buffer()` rồi `main()` rỗng rồi `Exit(0)`: đúng đường
//!   vào của mọi chương trình U-mode dùng `vifast-rt` (`KT-347`/`KT-420`), nên disassembly có
//!   **cả** syscall `ecall` (hợp lệ ở U-mode) lẫn mã runtime thật;
//! * **không** dùng `alloc`: probe không cấp phát byte nào. Vẫn phải khai
//!   `#[global_allocator]` vì **toàn bộ** crate `v2/user/` (kể cả `vifast-virtio-u` mà package
//!   này phụ thuộc) chỉ biên dịch với `--cfg rt_alloc`, mà `vifast_rt::entry` khi đó gọi
//!   `heap::announce_source()` — rustc đòi allocator toàn cục. Phần `unsafe` của `GlobalAlloc`
//!   nằm ở shim (`v2/user/runtime/lib.rs`, allowlist `D2-17`), **không** ở tệp này;
//! * **không** `unsafe`/`asm!`: `_start` chỉ là `#[no_mangle]` (thuộc tính FFI, cùng khuôn
//!   `v2/user/programs/u1a.rs`) — `check-user-raw-bypass.py` (R5) quét `v2/user/netsrv/**/*.rs`
//!   nên tệp này cũng phải 0 từ khoá `unsafe`.
//!
//! Lệnh build (T0, `--cfg rt_alloc` như mọi crate `v2/user/`):
//!
//! ```text
//! RUSTFLAGS="--cfg rt_alloc" cargo build --manifest-path v2/user/Cargo.toml \
//!     -p vifast-netsrv --features probe --bin elf-probe --target riscv64gc-unknown-none-elf
//! bash v2/user/rt/tests/objdump-no-privileged.sh \
//!     target/riscv64gc-unknown-none-elf/debug/elf-probe
//! ```
//!
//! `--features probe` là feature **chỉ** bật target này (mặc định tắt): harness test host của
//! `cargo test` link `std`, mà bin kéo `vifast-rt` có `#[panic_handler]` ⇒ `E0152 duplicate
//! lang_item panic_impl` (bài học `KT-420g`). `build.rs` của crate đặt `-Ttext=0x4000_0000` cho
//! riêng bin (ảnh U-mode thật được loader map từ `0x4000_0000`) — cần cho định dạng cột địa chỉ
//! của `objdump-no-privileged.sh` (xem `build.rs`).
#![no_std]
#![no_main]

extern crate vifast_rt;

/// Allocator toàn cục **duy nhất** của ELF probe: arena bump 8 KiB của shim (`KT-420`), cùng
/// khuôn mọi chương trình dùng `vifast-rt` (`u1a.rs`); probe **không** gọi `alloc` ⇒ 0 byte bị dùng.
#[global_allocator]
static ALLOC: vifast_rt::BumpAlloc = vifast_rt::BumpAlloc;

#[no_mangle]
pub extern "C" fn _start() -> ! {
    // Không có việc gì để làm: mục tiêu duy nhất là **mã máy** của runtime + `ecall` exit để
    // `objdump` quét. Không in gì (không có UART/không có harness cho probe).
    vifast_rt::entry(|| {})
}
