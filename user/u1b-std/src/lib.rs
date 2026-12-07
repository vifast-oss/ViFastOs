// SPDX-License-Identifier: MIT OR Apache-2.0
// **`KT-424c`** — crate **0 `unsafe`** ⇒ khoá bằng máy: mọi `unsafe` thêm vào (kể cả trong macro)
// là lỗi biên dịch, không chỉ là luật cấu trúc R5 (D2-17/D2-253). Mọi syscall đi qua shim an toàn
// `vifast_user_abi`; mọi bố cục dây đi qua stub sinh tự động `vifast_idl` (không chép layout).
#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]
//! **`KT-424c`** (`D2-274` R5, W10b) — **PoC lớp PAL `sys::pal::vifast`** trên `vifast-rt`: chứng
//! minh **đường tiến tới Rust `std`** cho U-mode ViFastOs (`KT-364a` trong kế hoạch dài hạn).
//!
//! # Lớp `sys::pal::vifast` gồm những gì
//!
//! | Module | API | Nguồn thật (không bịa ABI) |
//! |---|---|---|
//! | [`stdout`] | [`Stdout`] + [`Console`] + macro `println_u1b!` | syscall `DebugPutStr` (12) của [`vifast_user_abi::put`] |
//! | [`clock`] | [`ClockRead`], [`Instant`], [`Duration`] | syscall `ClockRead` (11) — "vDSO" hiện là syscall, **không** trang thời gian |
//! | [`alloc`] | [`Heap`] trên [`PageSource`], [`FrameArenaPages`] | bản PAL-local của `vifast_user_abi::page` (xem `src/page.rs`) + `vifast_alloc::FrameArena` |
//! | [`fs`] | [`Fs`] client **`fs.vidl`** (10 method) | stub `vifast_idl::fs` + IPC `Call` (0 syscall mới) |
//! | [`thread`] | [`Mutex`] trên `WaitAddr`/`WakeAddr`, [`KernelThreads`] (`Tcb.Configure`/`Resume`/`ReadState`), [`Coop`] | syscall 9/10 + invocation `Tcb.*` (`spec/abi.toml`) |
//!
//! # Vì sao là **PAL**, không phải `std`
//!
//! `std` thật cần `#![feature(...)]` + target JSON + `build-std` (chưa có trong repo, `KT-364a`
//! đầy đủ). PoC này giữ **cùng hình dạng API** mà `std` sẽ cần (`Stdout`/`Instant`/`Mutex`/
//! `Thread`/`File`) nhưng chạy trên stable `1.100.0` + `#![no_std]` + `alloc` — đúng giới hạn
//! `D2-274` R5 ("PoC Rust `std` PAL") và **0 chạm** `v2/kernel/**`/`v2/test/**`/`spec/**`.
//!
//! # Giới hạn nói thẳng (đọc trước khi tin)
//!
//! 1. **`Mutex<T>` chỉ nhận payload `u32`** (`Mutex<u32>`), vì `Mutex<T>` tổng quát cần
//!    `UnsafeCell::get` ⇒ `unsafe` (bị `forbid`). Payload nằm trong `AtomicU32` — chia sẻ an toàn
//!    giữa many-thread; `T` khác `u32` là `KT-424` (khi có `unsafe` trong danh sách đóng).
//! 2. **Global allocator vẫn là `vifast_rt::BumpAlloc`** (shim `unsafe` trong danh sách đóng
//!    D2-17/D2-253). PAL cung cấp [`alloc::Heap`] trên [`PageSource`] (0 `unsafe`, kế toán
//!    cấp/thu hồi/OOM) nhưng **không** thay `#[global_allocator]` — thêm `GlobalAlloc` thứ hai cần
//!    Lead duyệt trước (D2-17). Ứng dụng PoC vì thế dùng `Vec`/`String` qua `BumpAlloc` **và**
//!    chứng minh `Heap` trên `FrameArena`.
//! 3. **`WaitAddr` của kernel so **bản ghi từ** (`Machine::addr_words`), không so bộ nhớ user**
//!    (mô hình KT-28 `core_sync.rs::wait_addr_steps`). Hệ quả: `expected` khác 0 ⇒ `InvalidArgument`
//!    (5), nên [`Mutex`] viết lại state = `0` khi unlock và chỉ park với `expected = 0`; một lost
//!    wake là **khả năng thật** khi kernel chưa so bộ nhớ — ghi nợ `KT-424` (§README).
//! 4. **`Tcb.Configure` cần cap `Tcb` + `VSpace` + Frame IPC buffer của luồng mới**; ảnh sản phẩm
//!    hôm nay (`proc_demo`) chỉ cấp `self_tcb`/`cspace`/`ns_ep` ⇒ [`KernelThreads::spawn`] trả
//!    `NotSupported`/`Missing` **fail-closed**; từ `KT-428` rig `proc_exec` cấp đủ cap (VSpace,
//!    IPC buffer, Frame buffer, TCB, SC) nên `spawn` chạy thật trên QEMU.
//!    Đường 2 luồng của PoC là [`thread::Coop`] — cùng `Mutex`/cùng ngữ nghĩa park-wake, 1 TCB.
//! 5. **`fs.vidl` chưa có server IPC trong ảnh**: `fs_qemu` còn nói `OP_*` legacy (`KT-422c`),
//!    `fssrv` là thư viện. Ứng dụng PoC chạy [`fs::Fs`] trên **loopback dây thật** (mock server
//!    cùng stub `vifast_idl::fs`); nối `fssrv` thật vào IPC là việc của `KT-424` (Lead).
//!
//! # Bố cục
//!
//! ```text
//! sys::pal::vifast
//!   ├── stdout  Stdout<Sink> (Console = DebugPutStr) + println_u1b!
//!   ├── clock   ClockRead → Instant/Duration (ns)
//!   ├── alloc   Heap<S: PageSource> + FrameArenaPages (vifast-alloc); page.rs = bản sao PAL-local
//!   ├── fs      Fs<Ipc> — fs.vidl 10 method qua stub sinh tự động
//!   └── thread  Mutex (WaitAddr) + KernelThreads (Tcb.*) + Coop
//! ```

// `page` là **bản PAL-local** (không phải module gated của `vifast-urt`) — xem `src/page.rs`
// đầu tệp: `vifast_user_abi::page` chỉ tồn tại khi ảnh biên dịch với `--cfg rt_alloc`, còn
// crate này phải build/test được làm **dependency** của workspace host (không có cfg đó).
mod page;

pub mod alloc;
pub mod clock;
pub mod fs;
pub mod stdout;
pub mod thread;

/// **`sys::pal::vifast`** — đường dẫn mang tính `std`-parity: `vifast_u1b_std::sys::pal::vifast::x`
/// chính là `crate::x` (một nguồn, 0 bản sao).
pub mod sys {
    /// Lớp nền tảng (`std::sys` tương lai chọn PAL này bằng `cfg(target_os = "vifastos")`).
    pub mod pal {
        /// PAL cụ thể của ViFastOs.
        pub mod vifast {
            pub use crate::alloc;
            pub use crate::clock;
            pub use crate::fs;
            pub use crate::stdout;
            pub use crate::thread;

            pub use crate::alloc::{
                probe_frame_ledger, AllocError, FrameArenaPages, Heap, HeapStats, LedgerReport,
            };
            pub use crate::clock::{Clock, ClockError, ClockRead, Duration, Instant};
            pub use crate::fs::{Dir, File, Fs, FsError, Ipc, IpcReply, Stat};
            pub use crate::stdout::{Console, Sink, Stdout};
            pub use crate::thread::{
                join_word_addr, Coop, CoopFutex, CoopReport, CoopStep, Futex, KernelFutex,
                KernelThreads, Mutex, Syscalls, System, TaskCtx, ThreadConfig, ThreadError,
                ThreadId, ThreadState, WaitOutcome,
            };
        }
    }
}

/// `println_u1b!("…")` — in **một dòng** qua [`stdout::Console`] (syscall `DebugPutStr`, 12).
///
/// Vì sao không dùng `println!` của `vifast-rt`: PAL phải tự chứng minh đường `stdout` của nó
/// (D2-102 — số đo/định dạng lấy từ chính lớp PAL), và tên khác để không đè macro của `std` khi
/// crate được dùng từ một chương trình `std` sau này.
#[macro_export]
macro_rules! println_u1b {
    () => {{
        $crate::stdout::print_line(::core::format_args!(""));
    }};
    ($($arg:expr),+ $(,)?) => {{
        $crate::stdout::print_line(::core::format_args!($($arg),+));
    }};
}

/// `print_u1b!("…")` — như [`println_u1b!`] nhưng **không** thêm `\n`.
#[macro_export]
macro_rules! print_u1b {
    ($($arg:expr),+ $(,)?) => {{
        $crate::stdout::print_raw(::core::format_args!($($arg),+));
    }};
}
