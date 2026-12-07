// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-423c`** — `elf-probe`: ELF U-mode **tối thiểu** để cổng `objdump-no-privileged.sh`
//! (`D2-101`) quét được.
//!
//! # Vì sao phải có tệp này
//!
//! `vifast-inputsrv` là crate **lib**: nó không sinh ELF, mà bằng chứng "0 lệnh đặc quyền" của
//! `D2-101` chỉ đo được trên **mã máy** (một macro/`asm!` lén sinh `csrrw`/`sret` không lộ ra ở
//! nguồn). Bin này liên kết **đúng** `vifast-rt` (panic handler + `_start` fail-closed) và không
//! làm gì khác — cái được quét là đúng bề mặt runtime mà driver thật dùng.
//!
//! # Vì sao bin **vẫn** khai `#[global_allocator]`
//!
//! Bin nằm trong package `vifast-inputsrv` nên cargo **luôn** dựng lib của package trước; lib đó
//! (`vifast_virtio_u`) đòi `--cfg rt_alloc`, và `vifast-rt` dưới cờ đó kéo đường heap ⇒ linker cần
//! một allocator. Bin chỉ **khai** allocator của shim (`BumpAlloc`, phần `unsafe` nằm ở
//! `v2/user/runtime`, allowlist `D2-17`) — nó không cấp phát byte nào khi chạy (ELF này chỉ để
//! disassemble).
//!
//! ```text
//! RUSTFLAGS="--cfg rt_alloc" cargo build --features probe --bin elf-probe \
//!     --target riscv64gc-unknown-none-elf
//! bash v2/user/rt/tests/objdump-no-privileged.sh <elf>
//! ```
// Không `forbid(unsafe_code)` ở **tệp bin**: `#[no_mangle]` cho `_start` là thuộc tính unsafe
// trong edition 2021/2024 (cùng lý do `v2/user/programs/u1a.rs`). Bề mặt an toàn nằm ở **lib**:
// `src/lib.rs` + `src/{dev,drv,term}.rs` đều `#![forbid(unsafe_code)]`, và
// `check-user-raw-bypass.py` (R5) quét cả `src/bin/**`.
#![no_std]
#![no_main]

extern crate vifast_rt;

/// `#[global_allocator]` của shim (xem đầu tệp) — chỉ để liên kết được, không cấp phát.
#[global_allocator]
static ALLOC: vifast_rt::BumpAlloc = vifast_rt::BumpAlloc;

/// Entry U-mode: chỉ chạy `vifast_rt::entry` (IPC buffer + exit 0) — không chạm thiết bị nào.
#[no_mangle]
pub extern "C" fn _start() -> ! {
    vifast_rt::entry(|| {})
}
