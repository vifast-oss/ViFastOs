// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-423b`** — `elf-probe`: ELF U-mode **tối thiểu** để `objdump` chứng minh crate
//! `vifast-nvmesrv` liên kết ra mã **0 lệnh đặc quyền** (`D2-101`, `D2-269` Q1 rào chắn (iii)).
//!
//! # Vì sao cần một `[[bin]]` riêng
//!
//! `vifast-nvmesrv` là **thư viện** (chương trình probe là `[[bin]] nvmesrv`, feature `probe`;
//! driver chạy thật thuộc `KT-423g`), nên `cargo check`/`cargo test` **không** sinh ELF nào để
//! quét disassembly. Bin này chỉ để có artefact:
//!
//! ```text
//! cargo build --manifest-path v2/user/nvmesrv/Cargo.toml --features elf \
//!     --target riscv64gc-unknown-none-elf
//! bash v2/user/rt/tests/objdump-no-privileged.sh \
//!     <CARGO_TARGET_DIR>/riscv64gc-unknown-none-elf/debug/elf-probe
//! ```
//!
//! # Vì sao `#![forbid(unsafe_code)]` vẫn giữ được
//!
//! `_start` (`ENTRY` của `init/init.ld`) bắt buộc `#[no_mangle]`, mà đó là **thuộc tính unsafe**
//! từ Rust 1.82 — nhưng macro [`vifast_nvmesrv::elf_entry`] được **định nghĩa ở crate khác**, nên
//! span của nó không thuộc crate này ⇒ lint `unsafe_code` của bin **không** bắt (cùng khuôn
//! `vifast_blksrv::elf_entry!` của `KT-422`).
//!
//! Thân ELF chỉ gọi `entry` của `vifast-rt` (dựng IPC buffer rồi `Exit(0)`) — **không** chạm phần
//! cứng (driver cần cap boot mà ELF này cố ý **không** xin).
#![no_std]
#![no_main]
#![forbid(unsafe_code)]

extern crate vifast_nvmesrv;
extern crate vifast_rt;

// `_start` do macro của **crate khác** phát ra — xem đầu tệp.
vifast_nvmesrv::elf_entry!(rt_start);

/// `#[global_allocator]` — `vifast-rt` khai `extern crate alloc`; phần `unsafe` của `GlobalAlloc`
/// nằm ở shim (`v2/user/runtime/lib.rs`, allowlist `D2-17`), **không** ở tệp này. Cần
/// `--cfg rt_alloc` khi build ELF (cùng khuôn `vifast-blksrv`).
#[global_allocator]
static ALLOC: vifast_rt::BumpAlloc = vifast_rt::BumpAlloc;

/// Thân ELF: runtime dựng IPC buffer rồi `Exit(0)`.
fn rt_start() -> ! {
    vifast_rt::entry(|| {})
}
