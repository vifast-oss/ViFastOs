// SPDX-License-Identifier: MIT OR Apache-2.0
// **KT-404** (`D2-259`) — crate này **0 `unsafe`** ⇒ khoá bằng máy: mọi `unsafe`
// thêm vào (kể cả trong macro) là lỗi biên dịch, không chỉ là luật cấu trúc R5.
#![forbid(unsafe_code)]
//! **KT-347 (U1a)** — `vifast-rt`: runtime `no_std + alloc` cho chương trình U-mode của
//! ViFastOs, biên dịch bằng **stable 1.100.0** (toolchain ghim `v2/rust-toolchain.toml`).
//!
//! # Vì sao có crate này (và vì sao ở `v2/user/rt/`)
//!
//! Trước KT-347, mỗi chương trình U-mode (`shell`, `hello`, `procsrv`, …) tự viết `_start`,
//! `#[panic_handler]` và **không** có `alloc` — `hello.rs` 33 dòng chỉ gọi 3 syscall. D2-252
//! Pha A đặt userland sản phẩm vào cây `v2/user/`; KT-362 (`U1a-Full`) sẽ cần một runtime có
//! `Vec`/`String`/`println!` để port `ViShell`. Task này là **PoC** của runtime đó:
//!
//! | Thành phần | Ở đâu | Ghi chú |
//! |---|---|---|
//! | `alloc` + `GlobalAlloc` | `v2/user/runtime/lib.rs` (`mod heap`, `#[cfg(rt_alloc)]`) | phần `unsafe` nằm trong danh sách đóng D2-17 (D2-253); lõi bump **an toàn** ở `v2/user/runtime/bump.rs` (test host) |
//! | `main` entry | [`entry`] | `init_ipc_buffer` → `main()` → `Exit(0)` — cùng hợp đồng `_start` của `hello.rs` |
//! | `println!`/`print!` | [`_print`] + macro | đi syscall `DebugPutStr` (12) đã có, **không** mở ABI |
//! | panic handler | [`panic`] | fail-closed: in `# u1a: panic …` rồi `Exit(98)` — không treo |
//! | OOM | `heap::fail_named` | fail-closed: in `# u1a: alloc fail …` rồi `Exit(95)` — **có tên**, không panic mù |
//!
//! **Vì sao không đặt trong `v2/user/runtime/`**: shim ABI là crate `vifast_user_abi` mà **mọi**
//! chương trình U-mode link (kể cả `hello.elf` 33 dòng); nhét `alloc`/`main`/`panic` vào đó sẽ
//! làm mọi ảnh cũ phình to và trùng `#[panic_handler]`. Runtime tách riêng (`vifast-rt`) chỉ được
//! link khi chương trình **chọn** dùng — `u1a.elf` của PoC là chương trình đầu tiên.
//!
//! # Bộ nhớ: nguồn `Frame` qua `PageSource`, chưa phải `Untyped` (nói thẳng)
//!
//! U-mode hiện **chưa** có cap `Untyped`/`Frame` để tự map trang (đường cấp phát của kernel là
//! `Untyped.Retype`, chưa mở cho U-mode; cap `Frame` cho driver chỉ tới ở `KT-420e`/W9). PoC
//! `u1a.elf` cấp phát trên **hai khung 4 KiB** của arena `.bss` **đã map** — từ **KT-420d** arena
//! đó được chia bởi [`vifast_user_abi::page::PageArena`] với **nguồn** [`vifast_user_abi::page::FramePages`]
//! (mỗi khung một [`vifast_user_abi::page::Frame`] kiểm căn trang/tràn số; `alloc_pages(n)` cấp
//! dải `n` trang liền trong **một** khung). API [`heap_stats`] trả `(used, cap)` để chương trình
//! tự in bằng chứng; `entry()` in thêm **một** dòng `# u1a: heap src=frame frames=2` lấy số đo từ
//! nguồn (D2-102). Khi W9 có cap `Frame` thật, cùng kiểu [`vifast_user_abi::page::Frame`] nhận
//! cap đó — **hợp đồng API của crate này không đổi** (PA (a) `D2-269` Q5: `heap_bytes = 8192`).
//!
//! # Trạng thái
//!
//! | | |
//! |---|---|
//! | Toolchain | **stable 1.100.0**, `-C panic=abort`, target `riscv64gc-unknown-none-elf` |
//! | Dùng `alloc` | `Vec`, `String`, `format!` (qua `#[global_allocator]` của chương trình) |
//! | `unsafe` | **không có** trong tệp này; `v2/user/runtime/lib.rs` (`mod heap` + shim ABI) và **chỉ** `v2/user/runtime/dma.rs` cho `DmaBuf`/volatile (`KT-420d`, `D2-269` Q1) |
//! | Đích chạy | ảnh sản phẩm riscv64: `run /u1a.elf` — **exec nạp ELF từ FS** (KT-347 nợ a/b/c) |

// **KT-420** — `not(test)`: ảnh giữ nguyên `no_std` (byte-identical); build **test host**
// (`cargo test -p vifast-rt`) cần `std` của harness. Không `#[cfg(test)]` nào lọt vào ảnh
// (`check-no-cfg-test.py` canh dòng lệnh rustc thật của ảnh sản phẩm).
#![cfg_attr(not(test), no_std)]

extern crate alloc;

// Phần `heap`/`page` của shim chỉ được biên dịch khi ảnh bật `--cfg rt_alloc`; build test host
// không có `alloc` nên tái xuất cũng theo cùng điều kiện (hợp đồng của crate khi build ảnh
// **không đổi** — `KT-347`/`KT-420`).
/// **KT-420d** — **vùng DMA an toàn**: [`DmaBuf::new`] đòi token [`DmaRegion`] do runtime phát
/// hành (không `Copy`/`Clone`, không dựng được từ VA thô — F1 review đối kháng); 4 rào chắn
/// biên/tràn/`SAFETY`/objdump; `sync_for_device`/`sync_for_cpu` dùng hàng rào `SeqCst`; cache
/// non-coherent `a64` là **nợ `HW1`** (xem đầu `runtime/dma.rs`). Backend volatile **không** nằm
/// trong API công khai.
///
/// **`KT-420g`** (`D2-275` §3) — **đường mint cho driver W9** là
/// `DmaRegion::map_from_cap(vspace_cptr, frame_cptr, va, bytes) -> Result<(DmaRegion, u64), DmaError>`:
/// nó tự gọi `Frame.Map` + `Frame.GetAddress` rồi mới phát token (PA do kernel trả), và **rollback**
/// `Frame.Unmap` nếu bước sau hỏng. `DmaRegion::from_frame` **giữ cho test host** — **không** dùng
/// làm đường phát hành của driver (nó nhận `Frame` dựng từ VA thô).
#[cfg(rt_alloc)]
pub use vifast_user_abi::dma::{DmaBuf, DmaError, DmaRegion};
#[cfg(rt_alloc)]
pub use vifast_user_abi::heap::{
    heap_reset, heap_stats, heap_stats_detailed, BumpAlloc, HeapStats, HEAP_BYTES, HEAP_FRAMES,
    HEAP_PAGES,
};
/// **KT-420d** (`D2-269` Q1) — **cửa sổ MMIO an toàn** cho driver U-mode W9: `0 unsafe` trong
/// tệp, kiểm biên/tràn/căn lề trước mọi truy cập. API công khai đúng `MmioRegion::{new, read*,
/// write*}` (F1: backend volatile đã bị đóng, không còn trait/`VolatileBus` công khai).
#[cfg(rt_alloc)]
pub use vifast_user_abi::mmio::{MmioError, MmioRegion};
/// **KT-420** (D2-262) — hợp đồng **cấp trang** của allocator, tái xuất ở crate công khai này
/// (`vifast_rt::PageSource`) để chương trình không phải biết shim.
///
/// **KT-420d** (PA (a) `D2-269` Q5): nguồn thật hôm nay là [`FramePages`] — các [`Frame`] đã map
/// (PoC: hai khung 4 KiB của arena, in `src=frame frames=2`); `StaticPages` giữ cho test/đối
/// chiếu. `PageSource` có `alloc_pages(n)` (dải `n` trang liền **trong một** khung) từ `KT-420d`.
#[cfg(rt_alloc)]
pub use vifast_user_abi::page::{
    ArenaState, Frame, FramePages, PageArena, PageSource, StaticPages, PAGE_SIZE,
};

/// **`KT-420c` (`D2-269` Q2/Q3)** — `exec_at()`: nạp ảnh ELF vào `VSpace` đích qua invocation
/// `Tcb.Exec` (method 16). `exec(path)` (đọc tệp qua FS U-mode) để **`KT-422b`** — kernel không
/// đọc tệp, nên chữ ký **chỉ** có cap `Frame`.
pub mod exec;

use core::fmt::{self, Write};

use vifast_user_abi::{exit, init_ipc_buffer, put};

/// Đích của `core::fmt` — in qua syscall `DebugPutStr` (12), **không** mở ABI mới.
struct Sink;

impl Write for Sink {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        put(text.as_bytes());
        Ok(())
    }
}

/// In một `core::fmt::Arguments` (nền của [`print!`]/[`println!`]). Không cấp phát.
pub fn _print(args: fmt::Arguments<'_>) {
    let _ = Sink.write_fmt(args);
}

/// `print!("…")` — không cấp phát, không panic; in qua `DebugPutStr` (12).
///
/// Mảnh macro là **`expr`** (không phải `tt` passthrough): checker `check-wake-paths.py`
/// (KT-194/KT-202) cấm `$…:tt` trong thân macro vì nó có thể chở `mod`/`include!`/`#[path]`
/// từ lời gọi; `expr` không chở được item nên giữ đúng bất biến.
#[macro_export]
macro_rules! print {
    ($($arg:expr),+ $(,)?) => {{
        $crate::_print(::core::format_args!($($arg),+));
    }};
}

/// `println!("…")` — như [`print!`] rồi thêm `\n`.
#[macro_export]
macro_rules! println {
    () => {{
        $crate::_print(::core::format_args!("\n"));
    }};
    ($($arg:expr),+ $(,)?) => {{
        $crate::_print(::core::format_args!("{}\n", ::core::format_args!($($arg),+)));
    }};
}

/// `main` entry của chương trình `vifast-rt`: dựng IPC buffer, in nguồn heap, chạy `main`, rồi
/// `Exit(0)`.
///
/// Cùng thứ tự với `_start` của các chương trình cũ (`hello.rs`): buffer IPC phải có **trước**
/// khi chương trình gọi syscall IPC đầu tiên; `Exit(0)` để kernel thấy `shell_exit=0` sau `exec`.
///
/// **KT-420d**: `announce_source()` in **một** dòng `# u1a: heap src=frame frames=2` (số đo từ
/// nguồn [`vifast_user_abi::page::FramePages`], D2-102) trước `main` — ảnh `shell`/`hello` không
/// link `vifast-rt` nên **0 đổi byte** (`D2-109`/`D2-111`).
pub fn entry(main: fn()) -> ! {
    init_ipc_buffer();
    #[cfg(rt_alloc)]
    vifast_user_abi::heap::announce_source();
    main();
    exit(0)
}

/// Panic handler **duy nhất** của chương trình dùng `vifast-rt` (D2-05: bỏ nó ⇒ không link).
///
/// Fail-closed: in một dòng **có tên** (`# u1a: panic …`) rồi `Exit(98)` — không bỏ qua, không
/// treo, không `loop {}`. Ô exit khác 0 để kernel/harness thấy ảnh chết có kiểm soát.
///
/// `not(test)`: harness host có `panic_handler` của `std` — hai định nghĩa là lỗi link, nên ca
/// `cargo test -p vifast-rt` (không có test nào) bỏ handler này. Ảnh thật **luôn** có (`cfg(test)`
/// không bao giờ được bật khi build ảnh — `check-no-cfg-test.py` kiểm dòng lệnh rustc thật).
#[cfg(not(test))]
#[panic_handler]
fn panic(info: &core::panic::PanicInfo<'_>) -> ! {
    let _ = writeln!(&mut Sink, "# u1a: panic {} ", info);
    exit(98)
}
