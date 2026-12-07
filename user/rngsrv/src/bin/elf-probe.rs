// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-423d`** — `elf-probe`: ELF U-mode **tối thiểu** để `objdump` chứng minh crate
//! `vifast-rngsrv` liên kết ra mã **0 lệnh đặc quyền** (`D2-101`, `D2-269` Q1 rào chắn (iii)).
//!
//! # Vì sao cần một `[[bin]]` riêng
//!
//! `vifast-rngsrv` là **thư viện** (không phải chương trình chạy trên ảnh — `KT-423f` mới nối ảnh
//! QEMU), nên `cargo check`/`cargo test` **không** sinh ELF nào để quét. Bin này chỉ để có
//! artefact:
//!
//! ```text
//! RUSTFLAGS="--cfg rt_alloc" cargo build --manifest-path v2/user/rngsrv/Cargo.toml \
//!     --features probe --target riscv64gc-unknown-none-elf
//! bash v2/user/rt/tests/objdump-no-privileged.sh \
//!     v2/user/rngsrv/target/riscv64gc-unknown-none-elf/debug/elf-probe
//! ```
//!
//! # Vì sao `#![forbid(unsafe_code)]` vẫn giữ được
//!
//! `_start` (`ENTRY` của `init/init.ld`) bắt buộc `#[no_mangle]`, mà đó là **thuộc tính unsafe**
//! từ Rust 1.82 — nhưng macro [`vifast_rngsrv::elf_entry`] được **định nghĩa ở crate khác**, nên
//! span của nó không thuộc crate này ⇒ lint `unsafe_code` của bin **không** bắt (cùng khuôn
//! `vifast_blksrv::elf_entry!` của `KT-422`). Nhờ vậy toàn bộ `v2/user/rngsrv/**` giữ
//! `forbid(unsafe_code)` và R5 (`v2/tools/check-user-raw-bypass.py`) quét **0** vi phạm.
#![no_std]
#![no_main]
#![forbid(unsafe_code)]

extern crate vifast_rngsrv;
extern crate vifast_rt;

/// `#[global_allocator]` — `vifast-rt` khai `extern crate alloc`; phần `unsafe` của `GlobalAlloc`
/// nằm ở shim (`v2/user/runtime/lib.rs`, allowlist `D2-17`), **không** ở tệp này.
#[global_allocator]
static ALLOC: vifast_rt::BumpAlloc = vifast_rt::BumpAlloc;

// `_start` do macro của **crate khác** phát ra — xem đầu tệp.
vifast_rngsrv::elf_entry!(rt_start);

/// Thân ELF: runtime dựng IPC buffer rồi `Exit(0)`; không chạm phần cứng (driver cần cap boot).
fn rt_start() -> ! {
    vifast_rt::entry(|| {})
}
