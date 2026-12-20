// SPDX-License-Identifier: MIT OR Apache-2.0
//! **Shim ABI U-mode** cho các chương trình Rust của KT-65 (`procsrv`/`shell`/`con`).
//!
//! Vì sao có crate này: `core::arch::asm!` là `unsafe`, mà luật cấu trúc R5 (D2-17) chỉ cho
//! `unsafe` trong danh sách đóng — `kernel/vifast-plat-*` nằm trong danh sách. Gom toàn bộ asm
//! `ecall` vào **một** crate nền tảng, các chương trình U-mode chỉ còn lời gọi an toàn:
//! [`syscall7`]/[`syscall2`]/[`put`]/[`exit`]. ABI đúng bảng syscall hiện có (không thêm syscall).
//!
//! # KT-67b — header **IPC buffer** của U-mode (D2-98)
//!
//! `spec/abi.toml` `[calling.riscv64].ipc_buffer` đã chốt: *"Frame bind qua Tcb.Configure; header
//! chứa receive window (CPTR, ≤4 cap)"*. KT-63 đã có cơ chế chuyển cap ở kernel
//! (`plan_cap_transfer`/`deliver_caps`) nhưng phía U-mode **chưa** ghi/đọc header đó. Task này
//! cài phần còn thiếu:
//!
//! - loader kernel map **một trang 4 KiB** tại VA cố định [`IPC_BUFFER_VA`] (`R|W|U|NX`) cho
//!   **mọi** chương trình U-mode (không phải ABI mới — chỉ là nơi đặt buffer);
//! - 10 word đầu của buffer là **header** `[TK]`:
//!
//! ```text
//! word 0     : magic [`HEADER_MAGIC`]  (0 = header chưa dùng ⇒ kernel bỏ qua)
//! word 1     : MessageInfo 35 bit (bản ghi của shim: info gửi đi hoặc info **nhận** được)
//! word 2..5  : receive window — 4 CPTR (đích cài cap khi **nhận**; spec dòng 58)
//! word 6..9  : send caps — 4 CPTR nguồn cap của message đang **gửi**
//! ```
//!
//! [`set_recv_window`] ghi window + magic; [`read_received_caps`] đọc số cap đã cài
//! (`MessageInfo.caps` do kernel cập nhật theo số cap **thật sự** cài được) và các CPTR tương ứng.
//! Kernel (`vifast-core/src/syscall.rs`, `build_message`) đọc header qua hook `SyscallEnv`
//! (`build_message` **lấy window từ đây**, không lấy từ `Machine` trực tiếp) và giải mã
//! `MessageInfo.caps` + CPTR nguồn thành `CapId` trong CSpace của caller.
//!
//! `MessageInfo` **vẫn** là thanh ghi `a2` theo ABI đóng băng (D2-15); header chỉ là **bản ghi**
//! giúp shim/kernel trao đổi window + cap slot, không đổi layout 35 bit.
//!
//! # KT-339 — **một** shim, **hai** backend nền tảng
//!
//! `procsrv`/`shell` là **cùng một nguồn Rust** cho riscv64 và aarch64 (`programs/` trong crate
//! này); khác biệt nền tảng **chỉ** nằm sau trait [`Sys`] với đúng **một** `mod` được biên dịch
//! theo `cfg(target_arch)`:
//!
//! | | riscv64 | aarch64 |
//! |---|---|---|
//! | lệnh vào kernel | `ecall` | `svc #0` |
//! | số hiệu | `a7` | `x8` |
//! | tham số chung | `a0..a5` | `x0..x5` |
//! | **gửi IPC** | cap `a0`, `MessageInfo` **`a1`**, MR0..3 `a2..a5` | cap `x0`, `MessageInfo` **`x2`**, MR0..3 `x3..x6` |
//! | trả về | `a0..a6` = `(error, value, info, MR0..MR3)` | `x0..x6` = cùng thứ tự |
//! | VA IPC buffer | `0x400E_0000` | `0x7000_2000` (ảnh aarch64 bind sẵn cho mọi TCB K5) |
//!
//! Không chương trình U-mode nào thấy `cfg(target_arch)`: chúng chỉ `use vifast_user_abi::…`.
//! Backend **không** dùng lệnh đặc quyền nào ngoài `ecall`/`svc` (D2-93): chỉ gọi syscall + đọc
//! kết quả trả về. `unsafe` chỉ nằm trong hai `mod` backend, đúng danh sách đóng `kernel/
//! vifast-plat-*` của D2-17.
//!
//! Crate được `build.rs` của `vifast-kbin-riscv64` / `vifast-kbin-aarch64` biên dịch thành `rlib`
//! cho target tương ứng rồi truyền `--extern` cho từng ELF user; **không** là thành viên
//! workspace (không build cho host).
// **KT-420** — `not(test)`: build ảnh giữ nguyên `no_std` (byte-identical), còn build **test
// host** (`cargo test -p vifast-urt`) cần `std` của harness để chạy ca `page.rs` (tầng trang).
#![cfg_attr(not(test), no_std)]

use core::sync::atomic::Ordering;

/// **KT-347** — lõi bump **thuần an toàn** (`bump.rs` cùng thư mục): số học offset/căn lề/
/// fail-closed khi hết chỗ. Chỉ biên dịch khi chương trình dùng `vifast-rt` (`--cfg rt_alloc`)
/// ⇒ **không** đổi byte ELF của `shell`/`hello`/`procsrv`. Tệp `bump.rs` được test **trên host**
/// bằng `rustc --test` (`v2/test/boot/kt347-u1a.sh`), không cần ảnh/QEMU.
#[cfg(rt_alloc)]
pub mod bump;

/// **KT-862** — lõi free-list **thu hồi được** (`freelist.rs` cùng thư mục), thuần an toàn
/// (`#![forbid(unsafe_code)]`), test host độc lập/qua cargo. Khai báo dưới cfg đã biết
/// (`rt_alloc`/`test`) để ảnh shim thuần không thấy module; **mã** bên trong chỉ biên dịch khi
/// `test` hoặc ảnh bật `--cfg rt_freelist` (desktop dùng qua `GlobalAlloc` trong `mod heap`), nên
/// ảnh dịch vụ khác giữ nguyên đường bump và không kéo mã chết vào ELF.
#[cfg(any(test, rt_alloc))]
pub mod freelist;

/// **KT-420** (D2-262) — nguồn cấp trang (`PageSource`) + arena trang cho allocator. Biên dịch
/// khi ảnh dùng `alloc` (`--cfg rt_alloc`) **hoặc** khi test host; ảnh không dùng `alloc` giữ
/// nguyên byte (module không được biên dịch). Tái xuất cho chương trình qua `vifast_rt::PageSource`.
#[cfg(any(test, rt_alloc))]
pub mod page;

/// **KT-420d** (D2-269 Q1) — `DmaBuf` an toàn + primitive volatile (`D2-101`). Đây là **tệp duy
/// nhất** của `v2/user/` chứa `unsafe` mới (`D2-17`/`D2-253`); gate `#[cfg(any(test, rt_alloc))]`
/// để ảnh không dùng `vifast-rt` giữ **0 đổi byte** (`D2-109`/`D2-111`).
///
/// **F1** (review đối kháng `W8h-1`): backend volatile là `pub(crate)`; `DmaBuf::new` đòi token
/// [`dma::DmaRegion`] (chỉ runtime phát hành) — driver `#![forbid(unsafe_code)]` không thể tạo
/// lát ghi từ VA thô. Test âm ở `mod surface_tests` cuối tệp.
#[cfg(any(test, rt_alloc))]
pub mod dma;

/// **KT-420d** — `MmioRegion`: cửa sổ MMIO **0 `unsafe`** (kiểm biên/căn lề) cho driver U-mode W9.
/// Gate như `dma`/`page`: 0 đổi byte ELF của `shell`/`hello`/`procsrv`.
///
/// **F1**: không còn trait backend công khai; `MmioRegion` gọi backend `pub(crate)` của [`dma`].
#[cfg(any(test, rt_alloc))]
pub mod mmio;

/// **Hợp đồng nền tảng** của shim: mọi khác biệt riscv64/aarch64 nằm ở đây.
///
/// Bốn nhóm thao tác (đúng phạm vi KT-339): `invoke` (một lời gọi syscall 6 tham số),
/// `yield_now`, `exit`, và `ipc_send`/`ipc_recv` (vì **vị trí `MessageInfo` khác nhau** giữa hai
/// ABI). Các wrapper công khai của crate (`syscall7`, `send`, `recv`, …) giữ nguyên chữ ký cho
/// chương trình U-mode; chúng chỉ chuyển tiếp xuống backend.
pub trait Sys {
    /// VA trang **IPC buffer** của tiến trình (do loader kernel map cho mọi ELF U-mode).
    const IPC_BUFFER_VA: u64;

    /// **`KT-858`** (`DM-18c`) — backend có cài syscall `RecvTimeout` (16) + timer quét deadline?
    /// `false` (mặc định: aarch64/x86_64) ⇒ chương trình giữ nhánh `NBRecv`+`Yield` cũ;
    /// `true` (riscv64 — `KT-857` cài deadline per TCB + tick 100 Hz) ⇒ dùng `RecvTimeout`.
    const HAS_RECV_TIMEOUT: bool = false;

    /// **KT-343** — tên kiến trúc cho lệnh `uname` (`ViFastOs <arch> bootinfo-v3`). Đây là
    /// **một** chỗ biết target; chương trình U-mode dùng chung nguồn không có `cfg(target_arch)`.
    const ARCH_NAME: &'static [u8];

    /// Gọi syscall `nr` với 6 tham số chung; trả `(error, value, info, MR0..MR3)`.
    fn invoke(nr: u64, args: [u64; 6]) -> [u64; 7];

    /// Gửi `cap`/`MessageInfo`/4 MR trên thanh ghi — **đặt `MessageInfo` đúng thanh ghi ABI**.
    fn ipc_send(nr: u64, cap: u64, info: u64, mrs: [u64; 4]) -> [u64; 7];

    /// Nhận trên `cap` (`reply` = CPTR Reply hoặc [`REPLY_NONE`]).
    fn ipc_recv(nr: u64, cap: u64, reply: u64) -> [u64; 7];

    /// `Yield` — điểm nhường CPU (syscall 8, không tham số).
    fn yield_now() -> [u64; 7] {
        Self::invoke(SYS_YIELD, [0; 6])
    }

    /// `Exit` rồi chờ kernel thu hồi; **không** trả về U-mode.
    fn exit(code: u64) -> ! {
        let _ = Self::invoke(SYS_EXIT, [code, 0, 0, 0, 0, 0]);
        loop {
            core::hint::spin_loop();
        }
    }
}

/// Backend **riscv64** — `ecall`, số hiệu `a7`, `MessageInfo` ở `a1` khi gửi
/// (`spec/abi.toml [calling.riscv64]`, D2-15).
#[cfg(target_arch = "riscv64")]
#[allow(unsafe_code)]
mod riscv64 {
    use core::arch::asm;

    use super::Sys;

    /// Backend duy nhất được biên dịch cho target riscv64.
    pub struct Backend;

    impl Sys for Backend {
        /// **KT-831**: dời 0x4002_0000 → 0x400E_0000 để ELF desktop lớn không đè lên trang IPC.
        const IPC_BUFFER_VA: u64 = 0x400E_0000;
        const ARCH_NAME: &'static [u8] = b"riscv64";
        /// **`KT-858`** — riscv64 là nền tảng duy nhất đã cài `RecvTimeout` (16) + deadline
        /// per TCB + tick 100 Hz (`KT-856`/`KT-857`, `D2-389`).
        const HAS_RECV_TIMEOUT: bool = true;

        #[inline(always)]
        fn invoke(nr: u64, args: [u64; 6]) -> [u64; 7] {
            let mut r0 = args[0];
            let mut r1 = args[1];
            let mut r2 = args[2];
            let mut r3 = args[3];
            let mut r4 = args[4];
            let mut r5 = args[5];
            let mut r6 = 0u64;
            // SAFETY: `ecall` vào kernel đã kiểm; `a0..a6`/`a7` đúng ABI syscall K3 của
            // riscv64 (D2-15). Không lệnh đặc quyền nào ngoài `ecall` (D2-93).
            unsafe {
                asm!(
                    "ecall",
                    inlateout("a0") r0,
                    inlateout("a1") r1,
                    inlateout("a2") r2,
                    inlateout("a3") r3,
                    inlateout("a4") r4,
                    inlateout("a5") r5,
                    inlateout("a6") r6,
                    in("a7") nr,
                    options(nostack)
                );
            }
            [r0, r1, r2, r3, r4, r5, r6]
        }

        #[inline(always)]
        fn ipc_send(nr: u64, cap: u64, info: u64, mrs: [u64; 4]) -> [u64; 7] {
            // riscv64: `a0` = cap, **`a1` = MessageInfo**, `a2..a5` = MR0..MR3.
            Self::invoke(nr, [cap, info, mrs[0], mrs[1], mrs[2], mrs[3]])
        }

        #[inline(always)]
        fn ipc_recv(nr: u64, cap: u64, reply: u64) -> [u64; 7] {
            Self::invoke(nr, [cap, reply, 0, 0, 0, 0])
        }
    }
}

/// Backend **aarch64** — `svc #0`, số hiệu `x8`, `MessageInfo` ở **`x2`** khi gửi
/// (`spec/abi.toml [calling.aarch64]`, D2-206/D2-233).
#[cfg(target_arch = "aarch64")]
#[allow(unsafe_code)]
mod aarch64 {
    use core::arch::asm;

    use super::Sys;

    /// Backend duy nhất được biên dịch cho target aarch64.
    pub struct Backend;

    impl Sys for Backend {
        // **KT-339**: ảnh aarch64 bind **một** trang IPC buffer cho mọi TCB K5 (xem
        // `vifast-kbin-aarch64/src/coretest.rs::IPC_BUF_VA`); cùng VA với shim để `mrs()`/
        // `set_mrs()` đọc đúng trang kernel ghi.
        const IPC_BUFFER_VA: u64 = 0x7000_2000;
        const ARCH_NAME: &'static [u8] = b"aarch64";

        #[inline(always)]
        #[allow(unused_mut)]
        fn invoke(nr: u64, args: [u64; 6]) -> [u64; 7] {
            let mut r0 = args[0];
            let mut r1 = args[1];
            let mut r2 = args[2];
            let mut r3 = args[3];
            let mut r4 = args[4];
            let mut r5 = args[5];
            let mut r6 = 0u64;
            // **Đột biến (ii) của KT-339** — `in("x0")` thay `inlateout("x0")`: stub **không**
            // ghi lại `x0` (error) ⇒ chương trình đọc `error` cũ (cap/tham số) và coi mọi
            // syscall thành công là lỗi. TAP procsrv phải ĐỎ. Chỉ dùng cho đột biến.
            #[cfg(mut_no_x0_out)]
            // SAFETY: `svc #0` vào vector EL1 đã kiểm; `x0..x6`/`x8` đúng ABI syscall aarch64
            // (D2-206). Không lệnh đặc quyền nào ngoài `svc`.
            unsafe {
                asm!(
                    "svc #0",
                    in("x0") r0,
                    inlateout("x1") r1,
                    inlateout("x2") r2,
                    inlateout("x3") r3,
                    inlateout("x4") r4,
                    inlateout("x5") r5,
                    inlateout("x6") r6,
                    in("x8") nr,
                    options(nostack)
                );
            }
            #[cfg(not(mut_no_x0_out))]
            // SAFETY: như trên.
            unsafe {
                asm!(
                    "svc #0",
                    inlateout("x0") r0,
                    inlateout("x1") r1,
                    inlateout("x2") r2,
                    inlateout("x3") r3,
                    inlateout("x4") r4,
                    inlateout("x5") r5,
                    inlateout("x6") r6,
                    in("x8") nr,
                    options(nostack)
                );
            }
            [r0, r1, r2, r3, r4, r5, r6]
        }

        #[inline(always)]
        #[allow(unused_mut)]
        fn ipc_send(nr: u64, cap: u64, info: u64, mrs: [u64; 4]) -> [u64; 7] {
            let mut r0 = cap;
            // **Đột biến (i) của KT-339** — đặt `MessageInfo` ở `x1` và MR0..3 ở `x2..x5`
            // (giả lập riscv64): kernel aarch64 đọc `MessageInfo` ở `x2` ⇒ label/length sai ⇒
            // TAP 44 phải ĐỎ. Chỉ dùng cho đột biến; khởi tạo **một lần** theo cfg để
            // `unused_assignments` (build shim dùng `-D warnings`) không bắt oan.
            #[cfg(mut_info_x1)]
            let (mut r1, mut r2, mut r3, mut r4, mut r5, mut r6) =
                (info, mrs[0], mrs[1], mrs[2], mrs[3], 0u64);
            #[cfg(not(mut_info_x1))]
            let (mut r1, mut r2, mut r3, mut r4, mut r5, mut r6) =
                (0u64, info, mrs[0], mrs[1], mrs[2], mrs[3]);
            // SAFETY: `svc #0` với ABI gửi của aarch64: `x0` cap, `x2` `MessageInfo`,
            // `x3..x6` MR0..MR3 (D2-206). Không lệnh đặc quyền nào ngoài `svc`.
            unsafe {
                asm!(
                    "svc #0",
                    inlateout("x0") r0,
                    inlateout("x1") r1,
                    inlateout("x2") r2,
                    inlateout("x3") r3,
                    inlateout("x4") r4,
                    inlateout("x5") r5,
                    inlateout("x6") r6,
                    in("x8") nr,
                    options(nostack)
                );
            }
            [r0, r1, r2, r3, r4, r5, r6]
        }

        #[inline(always)]
        fn ipc_recv(nr: u64, cap: u64, reply: u64) -> [u64; 7] {
            Self::invoke(nr, [cap, reply, 0, 0, 0, 0])
        }
    }
}

/// Backend **x86_64** — `int 0x80`, số hiệu `rax`, `MessageInfo` ở **`rdx`** khi gửi, MR0..3 ở
/// `r10/r8/r9/r12`, `MessageInfo` trả về ở **`r13`** (`7C-r13`, D2-242), MR trả về ở
/// `r10/r8/r9/r12` (`spec/abi.toml [calling.x86_64]`).
#[cfg(target_arch = "x86_64")]
#[allow(unsafe_code)]
mod x86_64 {
    use core::arch::asm;

    use super::Sys;

    /// Backend duy nhất được biên dịch cho target x86_64.
    pub struct Backend;

    impl Sys for Backend {
        // **KT-341**: trang IPC buffer do loader x86_64 bind cho TCB shell/procsrv
        // (`vifast-plat-x86_64::userload` + `vifast-kbin-x86_64::shellpath`); cùng VA để
        // `mrs()`/`set_mrs()` đọc đúng trang kernel ghi.
        const IPC_BUFFER_VA: u64 = 0x7000_9000;
        /// **KT-343** — tên kiến trúc cho `uname` (shell dùng chung nguồn cho cả 3 arch).
        const ARCH_NAME: &'static [u8] = b"x86_64";

        #[inline(always)]
        fn invoke(nr: u64, args: [u64; 6]) -> [u64; 7] {
            let mut rax = nr;
            let mut rdx = args[2];
            let mut r10 = args[3];
            let mut r8 = args[4];
            let mut r9 = args[5];
            let mut r12: u64 = 0;
            let mut r13: u64 = 0;
            let rdi = args[0];
            let rsi = args[1];
            // SAFETY: `int 0x80` vào handler `vifast_isr_syscall` đã kiểm (IDT gate DPL=3);
            // `rax`/`rdi`/`rsi`/`rdx`/`r10`/`r8`/`r9`/`r12` đúng `[calling.x86_64]` (D2-242).
            // Không lệnh đặc quyền nào ngoài `int 0x80`.
            unsafe {
                asm!(
                    "int 0x80",
                    inlateout("rax") rax,
                    inlateout("rdx") rdx,
                    inlateout("r10") r10,
                    inlateout("r8") r8,
                    inlateout("r9") r9,
                    inlateout("r12") r12,
                    inlateout("r13") r13,
                    in("rdi") rdi,
                    in("rsi") rsi,
                    options(nostack)
                );
            }
            [rax, rdx, r13, r10, r8, r9, r12]
        }

        #[inline(always)]
        fn ipc_send(nr: u64, cap: u64, info: u64, mrs: [u64; 4]) -> [u64; 7] {
            // x86_64: `rdi` = cap, **`rdx` = MessageInfo**, `r10/r8/r9/r12` = MR0..MR3.
            let mut rax = nr;
            let mut rdx = info;
            let mut r10 = mrs[0];
            let mut r8 = mrs[1];
            let mut r9 = mrs[2];
            let mut r12 = mrs[3];
            let mut r13: u64 = 0;
            let rdi = cap;
            let rsi: u64 = 0;
            // SAFETY: như [`Sys::invoke`] — đúng vị trí `MessageInfo`/MR của ABI gửi x86_64.
            unsafe {
                asm!(
                    "int 0x80",
                    inlateout("rax") rax,
                    inlateout("rdx") rdx,
                    inlateout("r10") r10,
                    inlateout("r8") r8,
                    inlateout("r9") r9,
                    inlateout("r12") r12,
                    inlateout("r13") r13,
                    in("rdi") rdi,
                    in("rsi") rsi,
                    options(nostack)
                );
            }
            [rax, rdx, r13, r10, r8, r9, r12]
        }

        #[inline(always)]
        fn ipc_recv(nr: u64, cap: u64, reply: u64) -> [u64; 7] {
            Self::invoke(nr, [cap, reply, 0, 0, 0, 0])
        }
    }
}

#[cfg(target_arch = "aarch64")]
use aarch64::Backend;
#[cfg(target_arch = "riscv64")]
use riscv64::Backend;
#[cfg(target_arch = "x86_64")]
use x86_64::Backend;
#[cfg(not(any(
    target_arch = "riscv64",
    target_arch = "aarch64",
    target_arch = "x86_64"
)))]
compile_error!("vifast-plat-user: chỉ hỗ trợ riscv64, aarch64 hoặc x86_64 (KT-339/KT-341)");

/// `true` ⇔ ELF này được biên dịch cho aarch64 (dùng cho chương trình cần biết, không rải `cfg`).
pub const IS_AARCH64: bool = cfg!(target_arch = "aarch64");

/// **`KT-858`** (`DM-18c`) — `true` ⇔ backend đã cài `RecvTimeout` (16) + timer deadline
/// (riscv64); `false` ⇒ chương trình giữ nhánh `NBRecv`+`Yield` cũ (aarch64/x86_64).
pub const HAS_RECV_TIMEOUT: bool = <Backend as Sys>::HAS_RECV_TIMEOUT;

/// Syscall `Call` — Endpoint: IPC; object khác: invocation (D2-97).
pub const SYS_CALL: u64 = 0;
/// Syscall `Send` — Endpoint/Reply/Notification (spec `:107`). **KT-280**: server U-mode dùng
/// `Send` trên cap `Reply` để trả lời `Call` (đường `Reply` của seL4).
pub const SYS_SEND: u64 = 1;
/// Syscall `NBSend`.
pub const SYS_NB_SEND: u64 = 2;
/// Syscall `Recv`.
pub const SYS_RECV: u64 = 3;
/// Syscall `RecvTimeout` (16) — **KT-856/KT-857** (`D2-389`): như `Recv` nhưng `a2 = timeout_ns`
/// **tương đối** (0 = vô hạn như `Recv`); hết hạn ⇒ `Timeout` (16) qua cờ `timed_out`, message
/// đến trước deadline thắng. Số hiệu khớp `vifast-abi::generated::SYS_RECV_TIMEOUT` (16);
/// **KT-858** dùng từ U-mode (termsrv/procsrv/netsrv) để bỏ vòng poll + `Yield`.
pub const SYS_RECV_TIMEOUT: u64 = 16;
/// Syscall `NBRecv` — không chặn (`Busy` = 14 khi không có message; vòng poll KT-68).
pub const SYS_NB_RECV: u64 = 4;
/// Syscall `Yield`.
pub const SYS_YIELD: u64 = 8;
/// Syscall `ClockRead` — đồng hồ **đơn điệu** của nền tảng (`rdtime`, ns; D2-88(b)).
/// **KT-114**: shell sản phẩm dùng cho `time`/`uptime`; số hiệu khớp
/// `vifast-abi::generated::SYS_CLOCK_READ` (11) — không mở ABI mới.
pub const SYS_CLOCK_READ: u64 = 11;
/// Syscall `DebugPutStr` — kernel đọc vùng nhớ user và in ra UART.
pub const SYS_DEBUG_PUT_STR: u64 = 12;
/// Syscall `Exit` — core ghi `FaultKind::Exit{code}` vào `fault_ep` (QD §1 Q-A).
pub const SYS_EXIT: u64 = 14;

/// `a1` của `Recv` khi **không** có cap Reply (`vifast-core::syscall::REPLY_NONE`).
pub const REPLY_NONE: u64 = u64::MAX;

// ---------------------------------------------------------------------------------------------
// KT-67b — header IPC buffer (spec dòng 58: header chứa receive window CPTR, ≤4 cap)
// ---------------------------------------------------------------------------------------------

/// VA cố định của trang **IPC buffer** — loader map `R|W|U|NX` cho mọi ELF U-mode.
///
/// **KT-339**: giá trị do **backend nền tảng** quyết định (`Sys::IPC_BUFFER_VA`); riscv64 giữ
/// `0x400E_0000` (KT-831; trước đây 0x4002_0000 D2-98), aarch64 dùng `0x7000_2000` (trang mà ảnh bind cho TCB K5).
pub const IPC_BUFFER_VA: u64 = <Backend as Sys>::IPC_BUFFER_VA;

/// **KT-343** — tên kiến trúc cho `uname` (xem [`Sys::ARCH_NAME`]).
pub const ARCH_NAME: &[u8] = <Backend as Sys>::ARCH_NAME;
/// Cỡ IPC buffer — `spec/abi.toml` `[message].ipc_buffer_bytes = 4096`.
pub const IPC_BUFFER_BYTES: usize = 4096;
/// Số CPTR của receive window — `spec/abi.toml` `[message].max_caps = 4`.
pub const MAX_CAPS: usize = 4;
/// Số word của header (magic + info + window 4 + send caps 4).
pub const HEADER_WORDS: usize = 10;
/// Magic `b"KT67b"` little-endian — kernel chỉ đọc header khi khớp (vùng zero = chưa dùng).
pub const HEADER_MAGIC: u64 = 0x0000_0062_3736_544b;

/// Vị trí word của `MessageInfo` trong header.
const W_INFO: usize = 1;
/// Vị trí word đầu của receive window.
const W_WINDOW: usize = 2;
/// Vị trí word đầu của send caps.
const W_SEND_CAPS: usize = 6;

/// Bit `label` trong `MessageInfo` (spec `[message_info].label_bits = 20`).
pub const INFO_LABEL_BITS: u32 = 20;
/// Dịch bit của `caps` (spec `[message_info].caps:20..22`).
pub const INFO_CAPS_SHIFT: u32 = 20;
/// Dịch bit của `no_reply` (spec `[message_info].no_reply = 23`).
pub const INFO_NO_REPLY_SHIFT: u32 = 23;
/// Dịch bit của `length` (spec `[message_info].length:28..34`).
pub const INFO_LENGTH_SHIFT: u32 = 28;

fn read_word(index: usize) -> u64 {
    // SAFETY: trang IPC buffer đã được loader map `R|W|U|NX` tại VA cố định cho **mọi** ELF
    // U-mode; `index < HEADER_WORDS` nên địa chỉ nằm trong 10 word đầu của trang. Một tiến trình
    // U-mode một luồng ⇒ không có writer đồng thời.
    unsafe { core::ptr::read_volatile((IPC_BUFFER_VA + (index as u64) * 8) as *const u64) }
}

fn write_word(index: usize, value: u64) {
    // SAFETY: như [`read_word`] — ghi trong 10 word đầu của trang RW của chính tiến trình.
    unsafe { core::ptr::write_volatile((IPC_BUFFER_VA + (index as u64) * 8) as *mut u64, value) }
}

/// Địa chỉ IPC buffer của tiến trình (bằng [`IPC_BUFFER_VA`]; có hàm để chương trình in/log).
pub const fn ipc_buffer_addr() -> u64 {
    IPC_BUFFER_VA
}

// ---------------------------------------------------------------------------------------------
// KT-282 — vùng **MR4..MR63** trong IPC buffer (frame 4 KiB bind qua `Tcb.Configure`)
// ---------------------------------------------------------------------------------------------

/// Byte offset của vùng **MR4..MR63** trong IPC buffer — `[TK]` KT-282: ngay sau header 10 word
/// (80 B, đã căn 16 theo `spec/abi.toml` `[message].ipc_buffer_align`). Cùng hằng với kernel
/// (`vifast_core::ipc::IPC_BUFFER_MR_OFFSET`) — một layout, hai phía đọc/ghi.
pub const MR_OFFSET: usize = HEADER_WORDS * 8;
/// Số word của vùng MR4..MR63 — `spec/abi.toml` `[message].words_in_ipc_buffer = 60`.
pub const MR_WORDS: usize = 60;

fn read_mr_word(index: usize) -> u64 {
    // SAFETY: `MR_OFFSET + index*8` nằm trong trang IPC buffer 4 KiB đã map `R|W|U|NX` cho mọi
    // ELF U-mode; `index < MR_WORDS` ⇒ địa chỉ < 80 + 480 = 560 < 4096. Một tiến trình một
    // luồng ⇒ không có writer đồng thời.
    unsafe {
        core::ptr::read_volatile((IPC_BUFFER_VA + (MR_OFFSET + index * 8) as u64) as *const u64)
    }
}

fn write_mr_word(index: usize, value: u64) {
    // SAFETY: như [`read_mr_word`] — ghi trong vùng MR của trang RW của chính tiến trình.
    unsafe {
        core::ptr::write_volatile(
            (IPC_BUFFER_VA + (MR_OFFSET + index * 8) as u64) as *mut u64,
            value,
        )
    }
}

/// Ghi **MR4..** vào vùng buffer (word 0 = MR4, word 1 = MR5, …). Trả số word đã ghi
/// (≤ [`MR_WORDS`] = 60; phần thừa của `words` bị bỏ — biên `max_words = 64`).
///
/// Chương trình U-mode gọi hàm này **trước** `call`/`send` khi `MessageInfo.length > 4`; kernel
/// đọc đúng vùng này qua hook `SyscallEnv::ipc_buffer_words` (D2-83).
pub fn set_mrs(words: &[u64]) -> usize {
    let n = if words.len() > MR_WORDS {
        MR_WORDS
    } else {
        words.len()
    };
    let mut index = 0;
    while index < n {
        write_mr_word(index, words[index]);
        index += 1;
    }
    n
}

/// Đọc **MR4..MR63** từ vùng buffer (word 0 = MR4). Kernel ghi vùng này khi giao message có
/// `length > 4` (đường `Recv`/`ReplyRecv`/resume sau `Call`).
pub fn mrs() -> [u64; MR_WORDS] {
    let mut words = [0u64; MR_WORDS];
    let mut index = 0;
    while index < MR_WORDS {
        words[index] = read_mr_word(index);
        index += 1;
    }
    words
}

/// MR thứ `index` (0..60) của vùng buffer = **MR(index + 4)** của message vừa nhận/gửi.
pub fn mr(index: usize) -> u64 {
    if index >= MR_WORDS {
        return 0;
    }
    read_mr_word(index)
}

/// Ghi **một** MR vào vùng buffer: `index` 0..60 = MR(index+4). Trả `false` nếu ngoài biên.
pub fn set_mr(index: usize, value: u64) -> bool {
    if index >= MR_WORDS {
        return false;
    }
    write_mr_word(index, value);
    true
}

// ---------------------------------------------------------------------------------------------
// KT-309 — vùng **extra caps** trong IPC buffer (cap transfer **qua buffer**, > 4 cap)
// ---------------------------------------------------------------------------------------------

/// Byte offset của word **`n`** (số extra cap) — `[TK]` KT-309: ngay sau vùng MR4..MR63
/// (`MR_OFFSET + MR_WORDS*8` = 560). Cùng hằng với kernel
/// (`vifast_core::ipc::IPC_BUFFER_EXTRA_CAPS_OFFSET`) — một layout, hai phía đọc/ghi.
pub const EXTRA_CAPS_OFFSET: usize = MR_OFFSET + MR_WORDS * 8;
/// Số **extra cap** tối đa — `spec/abi.toml` `[message].max_caps = 4` (biên **không nới**).
pub const MAX_EXTRA_CAPS: usize = 4;
/// Byte offset của word **`dst`** (slot đích trong CSpace **của chính tiến trình này** khi nó là
/// bên nhận) — `560 + (1 + 4)*8 = 600`.
pub const EXTRA_CAPS_DST_OFFSET: usize = EXTRA_CAPS_OFFSET + (1 + MAX_EXTRA_CAPS) * 8;

fn read_extra_word(index: usize) -> u64 {
    // SAFETY: `EXTRA_CAPS_OFFSET + index*8` nằm trong trang IPC buffer 4 KiB đã map `R|W|U|NX`
    // cho mọi ELF U-mode; `index < 6` ⇒ địa chỉ < 560 + 48 = 608 < 4096. Một tiến trình một
    // luồng ⇒ không có writer đồng thời.
    unsafe {
        core::ptr::read_volatile(
            (IPC_BUFFER_VA + (EXTRA_CAPS_OFFSET + index * 8) as u64) as *const u64,
        )
    }
}

fn write_extra_word(index: usize, value: u64) {
    // SAFETY: như [`read_extra_word`] — ghi trong vùng extra caps của trang RW của chính nó.
    unsafe {
        core::ptr::write_volatile(
            (IPC_BUFFER_VA + (EXTRA_CAPS_OFFSET + index * 8) as u64) as *mut u64,
            value,
        )
    }
}

/// **KT-309** — khai **extra cap** cho message **đang gửi**: `cptrs` = CPTR trong CSpace **của
/// chính tiến trình** (≤ [`MAX_EXTRA_CAPS`] = 4). Kernel đọc vùng này ở `Call`/`Send`/`NBSend`
/// qua hook `SyscallEnv::ipc_buffer_extra_caps` (D2-83) và **copy** cap sang CSpace bên nhận.
///
/// Trả số CPTR đã ghi (phần thừa của `cptrs` bị bỏ — biên `max_caps = 4`, **không** nới).
pub fn set_extra_caps(cptrs: &[u64]) -> usize {
    // `n` = **đúng** số caller khai (kể cả > 4): shim **không** che giấu lời khai — kernel là
    // bên phán quyết (`n > max_caps = 4` ⇒ `InvalidArgument` 5). Chỉ **4** CPTR đầu được ghi
    // (biên vùng), phần thừa không có chỗ trong buffer.
    let n = if cptrs.len() > MAX_EXTRA_CAPS {
        MAX_EXTRA_CAPS
    } else {
        cptrs.len()
    };
    let mut index = 0;
    while index < n {
        write_extra_word(1 + index, cptrs[index]);
        index += 1;
    }
    write_extra_word(0, cptrs.len() as u64);
    n
}

/// **KT-309** — số extra cap đã khai (word `n` của vùng extra caps).
pub fn extra_caps() -> u64 {
    read_extra_word(0)
}

/// **KT-309** — CPTR extra cap thứ `index` (0..4) đã khai.
pub fn extra_cap(index: usize) -> u64 {
    if index >= MAX_EXTRA_CAPS {
        return 0;
    }
    read_extra_word(1 + index)
}

/// **KT-309** — khai **slot đích** trong CSpace **của chính tiến trình** cho extra cap khi nó là
/// **bên nhận** (`Recv`/`NBRecv`/`ReplyRecv`/…). `0` = "slot trống đầu tiên" (kernel quét từ ô 1).
/// Cap thứ `i` vào `dst + i`.
pub fn set_extra_caps_dst(slot: u64) {
    // SAFETY: word `dst` nằm trong cùng trang IPC buffer RW của chính tiến trình.
    unsafe {
        core::ptr::write_volatile(
            (IPC_BUFFER_VA + EXTRA_CAPS_DST_OFFSET as u64) as *mut u64,
            slot,
        )
    }
}

/// **KT-309** — slot đích đã khai (0 = "slot trống đầu tiên").
pub fn extra_caps_dst() -> u64 {
    // SAFETY: như [`set_extra_caps_dst`].
    unsafe {
        core::ptr::read_volatile((IPC_BUFFER_VA + EXTRA_CAPS_DST_OFFSET as u64) as *const u64)
    }
}

// ---------------------------------------------------------------------------------------------
// KT-311 — vùng **tham số mở rộng** của `Tcb.Configure` trong IPC buffer
// ---------------------------------------------------------------------------------------------

/// Byte offset của vùng **tham số mở rộng** của `Tcb.Configure` — `[TK]` KT-311: ngay sau vùng
/// extra caps (`EXTRA_CAPS_DST_OFFSET + 8` = 608). Cùng hằng với kernel
/// (`vifast_core::ipc::IPC_BUFFER_CONFIGURE_OFFSET`) — một layout, hai phía đọc/ghi.
pub const CONFIGURE_OFFSET: usize = EXTRA_CAPS_DST_OFFSET + 8;
/// Số word của vùng tham số mở rộng: `cspace`, `vspace`, `entry`, `priority` = **4**.
pub const CONFIGURE_WORDS: usize = 4;
/// Mask bit của `cspace?` trong `MR2` của `Tcb.Configure` (kênh đầy đủ, `length = 3`).
pub const CONFIGURE_MASK_CSPACE: u64 = 1 << 0;
/// Mask bit của `vspace?` — **KT-320** đã cài: giá trị là **CPTR cap `VSpace`** trong CSpace
/// caller, core kiểm **loại** rồi lưu `TcbData.vspace`; arch tiêu thụ khi vào U-mode (D2-83).
pub const CONFIGURE_MASK_VSPACE: u64 = 1 << 1;
/// Mask bit của `entry?`.
pub const CONFIGURE_MASK_ENTRY: u64 = 1 << 2;
/// Mask bit của `priority?`.
pub const CONFIGURE_MASK_PRIORITY: u64 = 1 << 3;

fn write_configure_word(index: usize, value: u64) {
    // SAFETY: `CONFIGURE_OFFSET + index*8` nằm trong trang IPC buffer 4 KiB đã map `R|W|U|NX`
    // cho mọi ELF U-mode; `index < 4` ⇒ địa chỉ < 608 + 32 = 640 < 4096. Một tiến trình một
    // luồng ⇒ không có writer đồng thời.
    unsafe {
        core::ptr::write_volatile(
            (IPC_BUFFER_VA + (CONFIGURE_OFFSET + index * 8) as u64) as *mut u64,
            value,
        )
    }
}

/// **KT-311** — ghi **tham số mở rộng** của `Tcb.Configure` vào vùng dự phòng của IPC buffer
/// (byte 608..640, `[TK]` KT-311): `cspace` CPTR, `vspace` CPTR (dự phòng), `entry` VA,
/// `priority`. Kernel đọc vùng này khi `length = 3` và `MR2` (mask) bật bit tương ứng — qua hook
/// `SyscallEnv::ipc_buffer_configure` (D2-83: core không đọc bộ nhớ user).
///
/// Thứ tự word **khớp** `vifast_core::ipc::IPC_BUFFER_CONFIGURE_OFFSET`:
/// `[cspace, vspace, entry, priority]`.
pub fn set_configure_params(cspace: u64, vspace: u64, entry: u64, priority: u64) {
    write_configure_word(0, cspace);
    write_configure_word(1, vspace);
    write_configure_word(2, entry);
    write_configure_word(3, priority);
}

/// **KT-311** — đọc lại word tham số mở rộng thứ `index` (0 = `cspace`, 1 = `vspace`,
/// 2 = `entry`, 3 = `priority`); `0` nếu ngoài biên.
pub fn configure_param(index: usize) -> u64 {
    if index >= CONFIGURE_WORDS {
        return 0;
    }
    // SAFETY: như [`write_configure_word`] — đọc trong vùng 608..640 của trang RW của chính nó.
    unsafe {
        core::ptr::read_volatile(
            (IPC_BUFFER_VA + (CONFIGURE_OFFSET + index * 8) as u64) as *const u64,
        )
    }
}

/// Đặt header về 0 rồi bật magic (chưa có window ⇒ kernel sẽ **từ chối** IPC cho tới khi
/// [`set_recv_window`] được gọi — fail-closed, không im lặng).
pub fn init_ipc_buffer() {
    let mut index = 1;
    while index < HEADER_WORDS {
        write_word(index, 0);
        index += 1;
    }
    write_word(0, HEADER_MAGIC);
}

/// Ghi **receive window** (4 CPTR) vào header và bật magic — đây là 4 ô CSpace nơi kernel cài
/// cap của message **nhận** (`spec` dòng 58). Bốn CPTR phải **khác nhau** và hợp lệ trong CSpace
/// của tiến trình; kernel kiểm lại (`tcb_set_recv_window`) và trả lỗi nếu sai.
pub fn set_recv_window(window: [u64; MAX_CAPS]) {
    let mut index = 0;
    while index < MAX_CAPS {
        write_word(W_WINDOW + index, window[index]);
        index += 1;
    }
    write_word(0, HEADER_MAGIC);
}

/// Receive window hiện tại trong header.
pub fn recv_window() -> [u64; MAX_CAPS] {
    let mut window = [0u64; MAX_CAPS];
    let mut index = 0;
    while index < MAX_CAPS {
        window[index] = read_word(W_WINDOW + index);
        index += 1;
    }
    window
}

/// Ghi CPTR nguồn cho `MessageInfo.caps` cap của message **đang gửi** (word 6..9), phần thừa
/// zero-hoá. Trả số cap đã ghi (≤ 4, biên `spec` `max_caps = 4`).
pub fn set_send_caps(caps: &[u64]) -> usize {
    let n = if caps.len() > MAX_CAPS {
        MAX_CAPS
    } else {
        caps.len()
    };
    let mut index = 0;
    while index < MAX_CAPS {
        write_word(W_SEND_CAPS + index, if index < n { caps[index] } else { 0 });
        index += 1;
    }
    n
}

/// CPTR nguồn cap đang ghi trong header (word 6..9).
pub fn send_caps() -> [u64; MAX_CAPS] {
    let mut caps = [0u64; MAX_CAPS];
    let mut index = 0;
    while index < MAX_CAPS {
        caps[index] = read_word(W_SEND_CAPS + index);
        index += 1;
    }
    caps
}

/// Đóng gói `MessageInfo` 35 bit (layout `spec/abi.toml` `[message_info]`): `label` bit 0..19,
/// `caps` 20..22, `no_reply` 23, `length` 28..34.
pub const fn info(label: u32, caps: u8, no_reply: bool, length: u8) -> u64 {
    let mut value = (label as u64) & 0xF_FFFF;
    value |= ((caps as u64) & 0x7) << INFO_CAPS_SHIFT;
    if no_reply {
        value |= 1 << INFO_NO_REPLY_SHIFT;
    }
    value |= ((length as u64) & 0x7F) << INFO_LENGTH_SHIFT;
    value
}

/// `label` của một `MessageInfo` đã đóng gói.
pub const fn info_label(raw: u64) -> u32 {
    (raw & 0xF_FFFF) as u32
}

/// Số cap của một `MessageInfo` đã đóng gói.
pub const fn info_caps(raw: u64) -> u8 {
    ((raw >> INFO_CAPS_SHIFT) & 0x7) as u8
}

/// Số MR (`length`) của một `MessageInfo` đã đóng gói.
pub const fn info_length(raw: u64) -> u8 {
    ((raw >> INFO_LENGTH_SHIFT) & 0x7F) as u8
}

/// Ghi `MessageInfo` của message **vừa nhận** vào header (sau `Recv`/`NBRecv`/`ReplyRecv`), để
/// [`read_received_caps`] đọc được **số cap đã cài thật**.
pub fn note_received(raw_info: u64) {
    write_word(W_INFO, raw_info);
}

/// `MessageInfo` của message vừa nhận (0 = chưa nhận).
pub fn received_info() -> u64 {
    read_word(W_INFO)
}

/// Cap **nhận được** trong message gần nhất: `count` = `MessageInfo.caps` (kernel cập nhật theo
/// số cap **thật sự** cài vào window), `slots[..count]` = CPTR đích trong CSpace của tiến trình.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReceivedCaps {
    /// Số cap nhận được (0..=4).
    pub count: usize,
    /// CPTR nơi cap được cài (`slots[..count]` có nghĩa).
    pub slots: [u64; MAX_CAPS],
}

/// Đọc cap nhận được từ header (xem [`ReceivedCaps`]).
pub fn read_received_caps() -> ReceivedCaps {
    let count = usize::from(info_caps(received_info())).min(MAX_CAPS);
    let window = recv_window();
    ReceivedCaps {
        count,
        slots: window,
    }
}

/// Gọi syscall 7 tham số; trả `[error, value, info, MR0..MR3]` theo façade hiện có.
///
/// **KT-339**: thân hàm **không** còn asm — nó chuyển tiếp xuống [`Sys::invoke`] của backend
/// nền tảng (riscv64: `ecall`/`a7`; aarch64: `svc #0`/`x8`). Chương trình U-mode không đổi.
#[inline(always)]
pub fn syscall7(nr: u64, a0: u64, a1: u64, a2: u64, a3: u64, a4: u64, a5: u64) -> [u64; 7] {
    // **KT-339** — `procsrv`/`shell` gọi thẳng `syscall7(SYS_NB_SEND, cap, info, MR0..MR3)`
    // (chữ ký **một** cap + `MessageInfo`), nên façade này phải **dịch theo ABI gửi của arch**:
    // riscv64 giữ nguyên vị trí (`a0` cap, `a1` info); aarch64 đặt `MessageInfo` ở `x2` và MR0..3
    // ở `x3..x6`. Gọi `invoke` chay sẽ đặt info ở `x1` ⇒ kernel đọc `x2` = MR0 ⇒ message sai
    // (đúng lỗi mà TAP 42/43 đã bắt trong lượt chạy 2026-11-23). Syscall **không gửi** giữ
    // mapping tham số chung `a0..a5` (vd `Recv`: `a1` = cap Reply).
    match nr {
        SYS_CALL | SYS_SEND | SYS_NB_SEND => {
            <Backend as Sys>::ipc_send(nr, a0, a1, [a2, a3, a4, a5])
        }
        _ => <Backend as Sys>::invoke(nr, [a0, a1, a2, a3, a4, a5]),
    }
}

/// Gọi syscall 2 tham số (dùng cho `DebugPutStr`/`Exit` của chương trình tối giản).
#[inline(always)]
pub fn syscall2(nr: u64, a0: u64, a1: u64) -> [u64; 2] {
    let r = <Backend as Sys>::invoke(nr, [a0, a1, 0, 0, 0, 0]);
    [r[0], r[1]]
}

/// `Call(cap, MessageInfo, MR0..MR3)` — IPC trên Endpoint hoặc invocation (D2-97).
pub fn call(cap: u64, raw_info: u64, mrs: [u64; 4]) -> [u64; 7] {
    <Backend as Sys>::ipc_send(SYS_CALL, cap, raw_info, mrs)
}

/// `NBSend(cap, MessageInfo, MR0..MR3)` — không chặn.
pub fn nb_send(cap: u64, raw_info: u64, mrs: [u64; 4]) -> [u64; 7] {
    <Backend as Sys>::ipc_send(SYS_NB_SEND, cap, raw_info, mrs)
}

/// `Send(cap, MessageInfo, MR0..MR3)` — **KT-280**: trên cap `Reply` đây là `Reply` của seL4
/// (giao message cho caller đang `BlockedOnReply` và đánh thức nó).
pub fn send(cap: u64, raw_info: u64, mrs: [u64; 4]) -> [u64; 7] {
    <Backend as Sys>::ipc_send(SYS_SEND, cap, raw_info, mrs)
}

/// `Recv(cap, reply_cptr?)` — `reply = `[`REPLY_NONE`] khi không có cap Reply.
pub fn recv(cap: u64, reply: u64) -> [u64; 7] {
    <Backend as Sys>::ipc_recv(SYS_RECV, cap, reply)
}

/// `RecvTimeout(cap, reply_cptr?, timeout_ns)` — **KT-858** (`DM-18c`): `Recv` có hạn; `reply =
/// [`REPLY_NONE`] khi không có cap Reply; `timeout_ns = 0` = vô hạn (như `Recv`); hết hạn trả
/// `r[0] = 16` (`Timeout`). Cùng vị trí tham số `a0/a1/a2` với `ipc_recv` + `a2` của syscall 16
/// (`spec/abi.toml [syscall].16`) nên 3 arch dùng chung lời gọi này.
pub fn recv_timeout(cap: u64, reply: u64, timeout_ns: u64) -> [u64; 7] {
    <Backend as Sys>::invoke(SYS_RECV_TIMEOUT, [cap, reply, timeout_ns, 0, 0, 0])
}

/// `NBRecv(cap)` — không chặn; `[0] = Busy` (14) khi Endpoint rỗng (KT-68). Dùng vòng
/// `NBRecv` + `Yield` thay cho `Recv` để chương trình test không bị chặn cứng.
pub fn nb_recv(cap: u64) -> [u64; 7] {
    <Backend as Sys>::ipc_recv(SYS_NB_RECV, cap, 0)
}

/// In một lát `&[u8]` của chính tiến trình (vùng đã map `U|R`) qua syscall `DebugPutStr`.
pub fn put(bytes: &[u8]) {
    if bytes.is_empty() {
        return;
    }
    let _ = syscall7(
        SYS_DEBUG_PUT_STR,
        bytes.as_ptr() as u64,
        bytes.len() as u64,
        0,
        0,
        0,
        0,
    );
}

/// Đọc 8 B tại `va` của **chính** tiến trình — dùng cho chương trình test cần chứng minh
/// Frame vừa map đọc/ghi được mà không phải viết `asm!`/`unsafe` ngoài danh sách D2-17.
///
/// # Safety nội bộ
/// `va` phải là địa chỉ **đã map và đọc được** trong VSpace của tiến trình gọi (caller chịu
/// trách nhiệm); đọc địa chỉ chưa map ⇒ fault U-mode (kernel xử lý theo chính sách của ảnh).
pub fn peek_u64(va: u64) -> u64 {
    // SAFETY: xem trên — caller bảo đảm `va` đã map trong VSpace của chính tiến trình.
    unsafe { core::ptr::read_volatile(va as *const u64) }
}

/// Ghi 8 B tại `va` của **chính** tiến trình (cùng điều kiện an toàn như [`peek_u64`]).
pub fn poke_u64(va: u64, value: u64) {
    // SAFETY: xem [`peek_u64`] — caller bảo đảm `va` đã map **ghi được** (R|W) trong VSpace.
    unsafe { core::ptr::write_volatile(va as *mut u64, value) };
}

/// `Yield` — nhường CPU theo đúng syscall 8 (dùng khi chương trình cần **giữ nguyên** trạng thái
/// sống của mình, vd. giữ message đang chờ trong hàng Endpoint; `Exit` sẽ huỷ hàng chờ — D2-25).
pub fn yield_now() -> [u64; 7] {
    <Backend as Sys>::yield_now()
}

// ---------------------------------------------------------------------------------------------
// KT-69 — truy cập **nguyên tử** trên vùng nhớ user (ring chia sẻ)
// ---------------------------------------------------------------------------------------------

/// Đọc 8 B kiểu **Acquire** tại `va` của **chính** tiến trình (D2-101: chỉ bộ nhớ user, không
/// CSR/không lệnh đặc quyền). Dùng cho ring 1 producer/1 consumer: consumer thấy slot trước khi
/// thấy `head` tăng.
///
/// # Safety nội bộ
/// `va` phải **căn 8** và nằm trong vùng đã map `R` của tiến trình gọi; caller bảo đảm (ring
/// dùng offset hằng trong Frame đã map). Không có writer đồng thời cùng ô (SPSC).
pub fn atomic_load_acquire(va: u64) -> u64 {
    // SAFETY: xem trên — `AtomicU64` chỉ yêu cầu căn lề + vùng nhớ hợp lệ; đây là bộ nhớ user
    // của chính tiến trình, không phải CSR/physmap.
    unsafe { (*(va as *const core::sync::atomic::AtomicU64)).load(Ordering::Acquire) }
}

/// Ghi 8 B kiểu **Release** tại `va` (cùng điều kiện như [`atomic_load_acquire`]) — publish
/// `head`/`tail` sau khi slot đã ghi/đọc xong.
pub fn atomic_store_release(va: u64, value: u64) {
    // SAFETY: xem [`atomic_load_acquire`] — chỉ ghi bộ nhớ user đã map `R|W`, ô 8 B căn lề.
    unsafe {
        (*(va as *const core::sync::atomic::AtomicU64)).store(value, Ordering::Release);
    }
}

/// Đọc 8 B thường (Relaxed) tại `va` — cho word payload của slot (không phải điểm đồng bộ).
pub fn atomic_load_relaxed(va: u64) -> u64 {
    // SAFETY: như [`atomic_load_acquire`].
    unsafe { (*(va as *const core::sync::atomic::AtomicU64)).load(Ordering::Relaxed) }
}

/// Ghi 8 B thường (Relaxed) tại `va` — cho word payload của slot.
pub fn atomic_store_relaxed(va: u64, value: u64) {
    // SAFETY: như [`atomic_load_acquire`].
    unsafe {
        (*(va as *const core::sync::atomic::AtomicU64)).store(value, Ordering::Relaxed);
    }
}

/// `Exit(code)` rồi chờ kernel thu hồi — không quay lại U-mode.
pub fn exit(code: u64) -> ! {
    <Backend as Sys>::exit(code)
}

// =============================================================================================
// **KT-347 (U1a)** — `alloc` cho chương trình U-mode: `#[global_allocator]` trên **arena tĩnh**.
//
// Vì sao ở tệp này: `GlobalAlloc::alloc` là `unsafe fn` và `unsafe impl GlobalAlloc` chỉ được
// phép trong danh sách đóng R5/D2-17. Tệp shim ABI U-mode **đã** nằm trong danh sách đó
// (D2-253: `user/runtime/*`), còn crate mới `v2/user/rt/` **không** — nên phần `unsafe` sống ở
// đây, `vifast-rt` chỉ còn API an toàn (`Vec`/`String`/`println!`). Lõi cấp phát (số học offset,
// căn lề, fail-closed khi hết chỗ) là `vifast_rt::bump::Bump` — **không** `unsafe`, có test host.
//
// Chỉ biên dịch khi build shim với `--cfg rt_alloc` (chương trình dùng `vifast-rt`) ⇒ **không**
// đổi một byte ELF của `shell`/`hello`/`procsrv` (D2-109/D2-111).
// =============================================================================================
#[cfg(any(test, rt_alloc))]
#[allow(unexpected_cfgs)]
pub mod heap {
    //! **KT-420** — `GlobalAlloc` trên **hai trang 4 KiB** của arena tĩnh, chia bởi
    //! [`super::page::PageArena`] với nguồn [`super::page::FramePages`] (**`KT-420d`**: nguồn
    //! "khung" thật — [`super::page::Frame`] kiểm căn trang/tràn số khi dựng). Đây là chỗ **duy
    //! nhất** có `unsafe` (D2-17/D2-253); toàn bộ số học trang/căn lề là mã **an toàn** ở
    //! `page.rs` (có test host). Hợp đồng `heap_stats()`/`HEAP_BYTES` và hành vi fail-closed
    //! **không đổi** so với `KT-420` — chỉ **nguồn** trang được thay (`D2-269` Q5 PA (a):
    //! `heap_bytes = 8192` giữ nguyên, in thêm `src=frame frames=2`).
    //!
    //! # KT-862 — hai đường cấp phát sau `#[cfg(rt_freelist)]`
    //!
    //! * **`!rt_freelist`** (shell/hello/procsrv/dịch vụ khác + test mặc định): giữ nguyên đường
    //!   bump/`PageArena` — `dealloc` no-op, `heap_reset()` đưa arena về đầu, ELF cũ không đổi.
    //! * **`rt_freelist`** (desktop/product: `termsrv_desktop.elf`): dùng [`super::freelist::Heap`]
    //!   — `dealloc` trả khối, tái dùng, split/coalesce, `alloc_zeroed`; arena tĩnh và
    //!   `HEAP_PAGES`/`HEAP_BYTES`/dòng evidence `src=frame` **không đổi**. `heap_stats()` giữ
    //!   hình dạng `(used, HEAP_BYTES)`; trên đường này `used` là byte thuộc khối đang cấp (giảm
    //!   khi free), còn số đo free/lớn nhất/tích luỹ nằm ở [`heap_stats_detailed`].
    //!   `heap_reset()` vẫn có nghĩa "bỏ mọi thứ, arena về một khối rảnh" (caller bảo đảm không
    //!   còn con trỏ sống).
    //!
    //! # Fail-closed
    //!
    //! Hết chỗ ⇒ in **một** dòng có tên `# u1a: alloc fail size=… align=… used=…/…` rồi
    //! `Exit(95)` — **không** trả con trỏ null cho `alloc` đoán tiếp, **không** panic mù, không
    //! treo. Đây là đột biến (ii) của KT-347: hạ `HEAP_BYTES`/xin quá cỡ phải thấy đúng dòng này.

    use core::alloc::{GlobalAlloc, Layout};
    use core::cell::UnsafeCell;
    use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    #[cfg(rt_freelist)]
    use super::freelist;
    #[cfg(not(rt_freelist))]
    use super::page::{ArenaState, PageArena};
    use super::page::{Frame, FramePages, PageSource, PAGE_SIZE};
    use super::{exit, put};

    /// Số trang của arena PoC.
    /// Mặc định 2 trang (8 KiB) để giữ bằng chứng `# u1a: heap used=…/8192`.
    /// `rt_heap_64k` = **16 trang = 64 KiB** cho termsrv desktop có Gateway (KT-831: tên cfg lịch
    /// sử; bump không free nên 24 trang từng cạn; KT-862 bật thêm `rt_freelist` trên cùng arena
    /// 64 KiB để thu hồi/tái dùng).
    /// **`KT-872`** — heap **96 KiB** (24 trang) cho **app ngoài mẫu** (process riêng, bump):
    /// chỉ ảnh `app-rig-kt872*` bật; cần >64 KiB cho relaunch (2 phiên Register) nhưng 128 KiB
    /// làm termsrv `Obj(NotEnoughMemory)` lúc boot. `.bss` nên 0 byte thêm vào file ELF.
    #[allow(unexpected_cfgs)]
    #[cfg(rt_heap_96k)]
    pub const HEAP_PAGES: usize = 24;
    #[allow(unexpected_cfgs)]
    #[cfg(all(rt_heap_64k, not(rt_heap_96k)))]
    pub const HEAP_PAGES: usize = 16;
    #[allow(unexpected_cfgs)]
    #[cfg(not(any(rt_heap_64k, rt_heap_96k)))]
    pub const HEAP_PAGES: usize = 2;

    /// Số **khung** của arena PoC: mỗi khung [`PAGE_SIZE`] byte (một trang) — đây là số được in
    /// thành `frames=…` trong dòng evidence `src=frame frames=2` (`KT-420d`).
    pub const HEAP_FRAMES: usize = HEAP_PAGES;

    /// Dung lượng arena (byte) = `HEAP_PAGES * PAGE_SIZE`. Mặc định 8 KiB để giữ dòng evidence
    /// `# u1a: heap used=…/8192` (`KT-347`/`D2-269` Q5); `rt_heap_64k` cho desktop dùng arena lớn hơn.
    pub const HEAP_BYTES: usize = HEAP_PAGES * PAGE_SIZE;

    /// `repr(align)` chỉ nhận literal: arena phải **căn trang** để mô tả được bằng [`Frame`].
    /// Bất biến này khoá bằng máy (đổi `PAGE_SIZE` mà quên sửa literal ⇒ lỗi biên dịch).
    const _: () = assert!(PAGE_SIZE == 4096);

    /// Vùng đệm cấp phát; `UnsafeCell` để `GlobalAlloc` (nhận `&self`) ghi được. `repr(align)`
    /// bảo đảm `base()` căn [`PAGE_SIZE`] ⇒ hai [`Frame`] 1 trang mô tả đúng hai nửa arena.
    #[repr(align(4096))]
    struct Arena(UnsafeCell<[u8; HEAP_BYTES]>);

    // SAFETY: `BumpAlloc` chỉ cấp các vùng **rời nhau** bằng CAS trên `USED` (một hart U-mode
    // trong PoC; CAS giữ bất biến cả khi có nhiều hart), nên chia sẻ `&Arena` giữa các lần gọi
    // là an toàn — mỗi byte chỉ thuộc đúng một vùng đã cấp.
    unsafe impl Sync for Arena {}

    static ARENA: Arena = Arena(UnsafeCell::new([0u8; HEAP_BYTES]));
    /// Trạng thái [`PageArena`] nằm trong **atomic** (không `static mut`) — `alloc` dựng lại arena
    /// từ 4 số dưới đây dưới khoá `LOCK`, đúng khuôn `Bump::restore` cũ (chỉ đường bump).
    #[cfg(not(rt_freelist))]
    static PAGE_VA: AtomicUsize = AtomicUsize::new(0);
    #[cfg(not(rt_freelist))]
    static CURSOR: AtomicUsize = AtomicUsize::new(0);
    #[cfg(not(rt_freelist))]
    static PAGES: AtomicUsize = AtomicUsize::new(0);
    /// Tổng byte đã tiêu (bump) / thuộc khối đang cấp (freelist) — số `used` của `heap_stats`.
    static USED: AtomicUsize = AtomicUsize::new(0);
    /// Khoá một-hart cho trạng thái arena (PoC: U-mode tuần tự; giữ đúng cả khi kernel xếp 2 hart).
    static LOCK: AtomicBool = AtomicBool::new(false);
    /// **KT-862** — trạng thái free-list của đường desktop. Chỉ truy cập dưới [`LOCK`] nên
    /// `UnsafeCell` là một cell duy nhất (không `static mut`, không alias `&mut`).
    #[cfg(rt_freelist)]
    struct FreeHeapCell(UnsafeCell<Option<freelist::Heap>>);
    // SAFETY: mọi truy cập đi qua `LOCK` (một writer; U-mode một hart, CAS giữ khi nhiều hart);
    // hàm nào lấy `&mut` cũng chỉ giữ trong thân đã khoá.
    #[cfg(rt_freelist)]
    unsafe impl Sync for FreeHeapCell {}
    #[cfg(rt_freelist)]
    static FREE_HEAP: FreeHeapCell = FreeHeapCell(UnsafeCell::new(None));

    /// `#[global_allocator]` của chương trình dùng `vifast-rt` (đặt `static` ở chương trình để
    /// linker luôn thấy; kiểu này chỉ là unit struct nên `Sync`).
    pub struct BumpAlloc;

    /// `(đã cấp, dung lượng)` — số đo cho dòng evidence `# u1a: heap used=…/…`.
    ///
    /// **KT-862**: đường bump (`!rt_freelist`) giữ nghĩa cũ (`used` = byte arena đã tiêu, không
    /// giảm tới `heap_reset`); đường freelist (`rt_freelist`) `used` = byte thuộc các khối **đang
    /// cấp** (header + đệm + payload + đuôi hấp thụ) và giảm khi `dealloc`. Hình dạng và dòng
    /// evidence không đổi; số đo chi tiết ở [`heap_stats_detailed`].
    pub fn heap_stats() -> (usize, usize) {
        (USED.load(Ordering::Relaxed), HEAP_BYTES)
    }

    /// **KT-862** — số đo chi tiết (accessor **mới**, không thay nghĩa `heap_stats()` cũ).
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct HeapStats {
        /// Byte thuộc khối đang cấp (cùng số `used` của [`heap_stats`]).
        pub used: usize,
        /// Dung lượng arena (`HEAP_BYTES`).
        pub capacity: usize,
        /// Byte rảnh trong free list (`capacity - used` trên đường freelist; phần còn dùng được
        /// trên đường bump).
        pub free_bytes: usize,
        /// Số khối đang cấp sống (freelist; đường bump = 0 vì không theo dõi).
        pub blocks: usize,
        /// Số khối rảnh trong free list (freelist; đường bump = 0).
        pub free_blocks: usize,
        /// Kích thước khối rảnh lớn nhất (freelist; đường bump = 0).
        pub largest_free: usize,
        /// Tổng số lần cấp thành công (freelist; đường bump = 0).
        pub allocations: usize,
        /// Tổng số lần free thành công (freelist; đường bump = 0).
        pub deallocations: usize,
        /// Tổng số mảnh rảnh tách ra (freelist; đường bump = 0).
        pub splits: usize,
        /// Tổng số lần gộp khối kề (freelist; đường bump = 0).
        pub coalesces: usize,
        /// `used` lớn nhất từng đạt.
        pub high_water: usize,
    }

    /// **KT-862** — đọc số đo chi tiết dưới khoá; đường bump chỉ điền `used`/`capacity`/
    /// `free_bytes`/`high_water` (các bộ đếm freelist để 0 = không theo dõi), đường freelist điền
    /// đủ từ `freelist::Heap::stats`. Trạng thái hỏng/thiếu ⇒ trả số an toàn (used từ
    /// atomic, phần còn lại 0) — không panic, không đoán free list.
    pub fn heap_stats_detailed() -> HeapStats {
        #[cfg(rt_freelist)]
        {
            lock();
            let result = {
                // SAFETY: đang giữ LOCK; `&mut` duy nhất tới FREE_HEAP.
                let slot = unsafe { &mut *FREE_HEAP.0.get() };
                match slot.as_mut() {
                    Some(heap) => {
                        let mem = ArenaMem::new(base());
                        let used = heap.used();
                        match heap.stats(&mem) {
                            Some(stats) => HeapStats {
                                used: stats.used,
                                capacity: HEAP_BYTES,
                                free_bytes: stats.free_bytes,
                                blocks: stats.blocks,
                                free_blocks: stats.free_blocks,
                                largest_free: stats.largest_free,
                                allocations: stats.allocations,
                                deallocations: stats.deallocations,
                                splits: stats.splits,
                                coalesces: stats.coalesces,
                                high_water: stats.high_water,
                            },
                            None => HeapStats {
                                used,
                                capacity: HEAP_BYTES,
                                free_bytes: HEAP_BYTES.saturating_sub(used),
                                blocks: 0,
                                free_blocks: 0,
                                largest_free: 0,
                                allocations: 0,
                                deallocations: 0,
                                splits: 0,
                                coalesces: 0,
                                high_water: used,
                            },
                        }
                    }
                    None => HeapStats {
                        used: 0,
                        capacity: HEAP_BYTES,
                        free_bytes: HEAP_BYTES,
                        blocks: 0,
                        free_blocks: 0,
                        largest_free: 0,
                        allocations: 0,
                        deallocations: 0,
                        splits: 0,
                        coalesces: 0,
                        high_water: 0,
                    },
                }
            };
            unlock();
            result
        }
        #[cfg(not(rt_freelist))]
        {
            let used = USED.load(Ordering::Relaxed);
            HeapStats {
                used,
                capacity: HEAP_BYTES,
                free_bytes: HEAP_BYTES.saturating_sub(used),
                blocks: 0,
                free_blocks: 0,
                largest_free: 0,
                allocations: 0,
                deallocations: 0,
                splits: 0,
                coalesces: 0,
                high_water: used,
            }
        }
    }

    /// **`KT-741`** — thu hồi **toàn bộ** arena về đầu (cursor/trang/used = 0 dưới cùng khoá
    /// quay như [`alloc_offset`]). Bump allocator không thu hồi từng khối (`dealloc` no-op) nên
    /// tiến trình thường trú dùng heap theo **lượt** (mỗi request cấp rồi trả hết ở cuối lượt)
    /// bắt buộc có đường này — không thì hết 8 KiB sau vài chục request rồi `Exit(95)`.
    /// Chỉ an toàn khi **không còn con trỏ sống** nào trỏ vào arena ở thời điểm gọi (caller tự
    /// chịu trách nhiệm — `fsbridge_qemu` gọi sau khi đã gửi reply và bỏ mọi `String`/`Vec`).
    pub fn heap_reset() {
        lock();
        #[cfg(not(rt_freelist))]
        {
            PAGE_VA.store(0, Ordering::Relaxed);
            CURSOR.store(0, Ordering::Relaxed);
            PAGES.store(0, Ordering::Relaxed);
        }
        #[cfg(rt_freelist)]
        {
            // SAFETY: đang giữ LOCK; `&mut` duy nhất tới FREE_HEAP.
            let slot = unsafe { &mut *FREE_HEAP.0.get() };
            let base_addr = base() as usize;
            if slot.is_none() {
                *slot = freelist::Heap::new(base_addr, HEAP_BYTES);
            }
            if let Some(heap) = slot.as_mut() {
                let mut mem = ArenaMem::new(base());
                // Reset xoá arena + dựng lại một khối rảnh; bỏ qua lỗi bounds (không thể với
                // arena thật) — lần alloc sau sẽ fail-closed nếu trạng thái chưa dựng được.
                let _ = heap.reset(&mut mem);
            }
        }
        USED.store(0, Ordering::Relaxed);
        unlock();
    }

    /// Khoá quay cho trạng thái heap (một-hart; CAS giữ khi kernel xếp nhiều hart).
    fn lock() {
        while LOCK
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            core::hint::spin_loop();
        }
    }

    /// Nhả [`LOCK`].
    fn unlock() {
        LOCK.store(false, Ordering::SeqCst);
    }

    /// Địa chỉ đầu arena (không `unsafe`: `UnsafeCell::get` là hàm an toàn).
    fn base() -> *mut u8 {
        ARENA.0.get() as *mut u8
    }

    /// Nguồn [`FramePages`] trên `HEAP_FRAMES` khung **1 trang** của arena đã map (`KT-420d`).
    ///
    /// `issued` là số trang đã cấp (từ `PAGES`) — dựng lại **đúng** vị trí cấp kế tiếp. `None` ⇔
    /// arena không mô tả được thành khung (sai căn lề/tràn số — bất biến `#[repr(align(4096))]`
    /// canh) ⇒ caller đi đường fail-closed, **không** cấp bừa.
    fn source(issued: usize) -> Option<FramePages<HEAP_FRAMES>> {
        let base = base() as usize;
        // **KT-831**: heap lớn (rt_heap_64k) dùng **một khung** `HEAP_FRAMES` trang để
        // `alloc_pages(n)` cấp được dải liền cho allocation > 4 KiB (FramePages không cắt
        // ngang khung). Heap mặc định giữ 2 khung 1 trang để giữ evidence `src=frame frames=2`.
        #[cfg(any(rt_heap_64k, rt_heap_96k))]
        {
            // FramePages<N> cần N khung; với N=HEAP_FRAMES ta chỉ dùng khung đầu ⇒ count=1.
            let mut arr = [Frame::new(PAGE_SIZE, 1)?; HEAP_FRAMES];
            arr[0] = Frame::new(base, HEAP_FRAMES)?;
            FramePages::restore(arr, 1, issued)
        }
        #[cfg(not(any(rt_heap_64k, rt_heap_96k)))]
        {
            let mut frames = [Frame::new(PAGE_SIZE, 1)?; HEAP_FRAMES];
            let mut index = 0;
            while index < HEAP_FRAMES {
                let offset = index.checked_mul(PAGE_SIZE)?;
                let va = base.checked_add(offset)?;
                frames[index] = Frame::new(va, 1)?;
                index += 1;
            }
            FramePages::restore(frames, HEAP_FRAMES, issued)
        }
    }

    /// `(nhãn nguồn, số khung)` cho dòng evidence — **số đo từ nguồn thật**, không phải hằng chép
    /// vào chuỗi in (D2-102).
    ///
    /// `src` lấy từ [`FramePages::source_tag`] và `frames` từ [`FramePages::frames_total`]; nguồn
    /// hỏng trả `("none", 0)` để log **nói thẳng** thay vì che (nhánh cấp phát đã fail-closed).
    pub fn source_evidence() -> (&'static str, usize) {
        match source(0) {
            Some(source) => (source.source_tag(), source.frames_total()),
            None => ("none", 0),
        }
    }

    /// Ghi **đúng** dòng evidence nguồn heap (`KT-420d`, PA (a) `D2-269` Q5) ra `out`.
    ///
    /// `tag`/`frames` là **tham số đo được** (từ [`source_evidence`]) — hàm này chỉ là định dạng,
    /// tách ra để test host so khớp **nguyên văn** dòng mà log sản phẩm sẽ có (regex của
    /// `product-riscv64.sh` do Lead nối ở bước merge).
    fn write_evidence_line(
        out: &mut impl core::fmt::Write,
        tag: &str,
        frames: usize,
    ) -> core::fmt::Result {
        writeln!(out, "# u1a: heap src={} frames={}", tag, frames)
    }

    /// In dòng evidence **nguồn heap**: `# u1a: heap src=frame frames=2`. `vifast_rt::entry` gọi
    /// đúng **một lần** trước `main`.
    pub fn announce_source() {
        let (tag, frames) = source_evidence();
        let mut line = Line {
            buf: [0u8; 80],
            len: 0,
        };
        let _ = write_evidence_line(&mut line, tag, frames);
        put(&line.buf[..line.len]);
    }

    /// Cấp `size`B căn `align` — trả **VA tuyệt đối** của khối, `None` ⇔ hết chỗ (fail-closed).
    ///
    /// **KT-420d**: chia bằng [`PageArena`] trên nguồn [`FramePages`] (khung thật, `PageSource`);
    /// trạng thái nằm trong các `AtomicUsize` nên `&self` của `GlobalAlloc` vẫn dùng được (không
    /// `static mut`, không thêm `unsafe` ngoài phần con trỏ). Khoá quay như cũ — PoC U-mode tuần tự.
    /// Chỉ đường bump (`!rt_freelist`); đường desktop dùng `alloc_offset_freelist`.
    #[cfg(not(rt_freelist))]
    fn alloc_offset(size: usize, align: usize) -> Option<usize> {
        lock();
        let result = allocate_locked(size, align);
        if let Some(start) = result {
            USED.store(start.1, Ordering::Relaxed);
        }
        unlock();
        result.map(|(va, _used)| va)
    }

    /// Thân cấp phát dưới khoá: trả `(VA, used)`; `None` ⇔ trạng thái hỏng **hoặc** hết chỗ.
    ///
    /// Trạng thái hỏng (`PageArena::restore`/`FramePages::restore` trả `None`) cũng đi đường
    /// fail-closed của caller ⇒ `# u1a: alloc fail …` rồi `Exit(95)`, không cấp bừa.
    #[cfg(not(rt_freelist))]
    fn allocate_locked(size: usize, align: usize) -> Option<(usize, usize)> {
        let issued = PAGES.load(Ordering::Relaxed);
        let mut source = source(issued)?;
        let state = ArenaState {
            page: PAGE_VA.load(Ordering::Relaxed),
            cursor: CURSOR.load(Ordering::Relaxed),
            pages: issued,
            used: USED.load(Ordering::Relaxed),
        };
        let mut arena = PageArena::restore(PAGE_SIZE, state)?;
        let start = arena.alloc(size, align, &mut source)?;
        let after = arena.state();
        PAGE_VA.store(after.page, Ordering::Relaxed);
        CURSOR.store(after.cursor, Ordering::Relaxed);
        PAGES.store(source.issued(), Ordering::Relaxed);
        Some((start, after.used))
    }

    /// **KT-862** — `Memory` trên arena tĩnh đã map cho lõi free-list: đọc/ghi word qua con trỏ,
    /// kiểm biên trước mỗi lần chạm. **Chỗ duy nhất** của đường freelist chạm bộ nhớ (vùng
    /// `unsafe` cho phép của `user/runtime/`, D2-17); lõi `freelist.rs` thuần an toàn.
    #[cfg(rt_freelist)]
    struct ArenaMem {
        base: *mut u8,
    }

    #[cfg(rt_freelist)]
    impl ArenaMem {
        fn new(base: *mut u8) -> Self {
            Self { base }
        }
    }

    #[cfg(rt_freelist)]
    impl freelist::Memory for ArenaMem {
        fn words(&self) -> usize {
            HEAP_BYTES / freelist::WORD
        }

        fn load_word(&self, index: usize) -> Option<usize> {
            if index >= self.words() {
                return None;
            }
            // SAFETY: `index < HEAP_BYTES/WORD`; `base` trỏ `ARENA` `[u8; HEAP_BYTES]`; word tại
            // `base + index*WORD` nằm trọn trong arena; `read_unaligned` không đòi căn lề và
            // không đọc ra ngoài.
            Some(unsafe { self.base.cast::<usize>().add(index).read_unaligned() })
        }

        fn store_word(&mut self, index: usize, value: usize) -> bool {
            if index >= self.words() {
                return false;
            }
            // SAFETY: như `load_word`; chỉ allocator ghi dưới `LOCK` (một writer, không alias với
            // payload đang sống vì `freelist` chỉ ghi header/footer/liên kết trong khối rảnh).
            unsafe {
                self.base.cast::<usize>().add(index).write_unaligned(value);
            }
            true
        }

        fn zero(&mut self, offset: usize, len: usize) -> bool {
            let end = match offset.checked_add(len) {
                Some(end) => end,
                None => return false,
            };
            if end > HEAP_BYTES {
                return false;
            }
            // SAFETY: `[offset, offset+len)` nằm trong `ARENA`; được gọi cho payload của khối vừa
            // cấp (hoặc toàn arena lúc `reset`), `write_bytes` với `u8` hợp lệ mọi căn lề.
            unsafe {
                core::ptr::write_bytes(self.base.add(offset), 0, len);
            }
            true
        }
    }

    /// **KT-862** — cấp phát đường freelist: trả VA tuyệt đối; `None` ⇔ OOM/trạng thái hỏng.
    #[cfg(rt_freelist)]
    fn alloc_offset_freelist(size: usize, align: usize) -> Option<usize> {
        lock();
        let result = {
            // SAFETY: đang giữ `LOCK`; đây là chỗ duy nhất lấy `&mut` tới `FREE_HEAP`, không alias.
            let slot = unsafe { &mut *FREE_HEAP.0.get() };
            let base_addr = base() as usize;
            if slot.is_none() {
                *slot = freelist::Heap::new(base_addr, HEAP_BYTES);
            }
            match slot.as_mut() {
                Some(heap) => {
                    let mut mem = ArenaMem::new(base());
                    let offset = heap.alloc(&mut mem, size, align);
                    USED.store(heap.used(), Ordering::Relaxed);
                    offset.map(|offset| base_addr + offset)
                }
                None => None,
            }
        };
        unlock();
        result
    }

    /// **KT-862** — như [`alloc_offset_freelist`] nhưng payload được zero trong khoá.
    #[cfg(rt_freelist)]
    fn alloc_zeroed_offset_freelist(size: usize, align: usize) -> Option<usize> {
        lock();
        let result = {
            // SAFETY: như `alloc_offset_freelist`.
            let slot = unsafe { &mut *FREE_HEAP.0.get() };
            let base_addr = base() as usize;
            if slot.is_none() {
                *slot = freelist::Heap::new(base_addr, HEAP_BYTES);
            }
            match slot.as_mut() {
                Some(heap) => {
                    let mut mem = ArenaMem::new(base());
                    let offset = heap.alloc_zeroed(&mut mem, size, align);
                    USED.store(heap.used(), Ordering::Relaxed);
                    offset.map(|offset| base_addr + offset)
                }
                None => None,
            }
        };
        unlock();
        result
    }

    /// **KT-862** — trả khối về freelist; VA ngoài arena/hỏng bị **bỏ qua** (fail-closed: không
    /// sửa trạng thái; `GlobalAlloc::dealloc` không có kênh báo lỗi). Free lần hai của khối chưa
    /// cấp lại do lõi từ chối (`freelist::Heap::dealloc -> false`).
    #[cfg(rt_freelist)]
    fn dealloc_offset_freelist(va: usize) {
        lock();
        let base_addr = base() as usize;
        if va >= base_addr && va < base_addr + HEAP_BYTES {
            let offset = va - base_addr;
            // SAFETY: đang giữ `LOCK`; `&mut` duy nhất tới `FREE_HEAP`.
            let slot = unsafe { &mut *FREE_HEAP.0.get() };
            if let Some(heap) = slot.as_mut() {
                let mut mem = ArenaMem::new(base());
                let _ = heap.dealloc(&mut mem, offset);
                USED.store(heap.used(), Ordering::Relaxed);
            }
        }
        unlock();
    }

    /// Bộ đệm dòng lỗi trên **stack** (không dùng `alloc` — allocator đang hỏng).
    struct Line {
        buf: [u8; 80],
        len: usize,
    }

    impl core::fmt::Write for Line {
        fn write_str(&mut self, text: &str) -> core::fmt::Result {
            for byte in text.bytes() {
                if self.len < self.buf.len() {
                    self.buf[self.len] = byte;
                    self.len += 1;
                }
            }
            Ok(())
        }
    }

    /// Hết chỗ ⇒ in tên lỗi rồi `Exit(95)`: fail-closed, **không** trả null.
    fn fail_named(size: usize, align: usize) -> ! {
        use core::fmt::Write;
        let mut line = Line {
            buf: [0u8; 80],
            len: 0,
        };
        let _ = write!(
            line,
            "# u1a: alloc fail size={} align={} used={}/{}",
            size,
            align,
            USED.load(Ordering::Relaxed),
            HEAP_BYTES
        );
        if line.len < line.buf.len() {
            line.buf[line.len] = b'\n';
            line.len += 1;
        }
        put(&line.buf[..line.len]);
        exit(95)
    }

    // SAFETY: `alloc` trả VA của vùng **chưa cấp** trong `ARENA` (địa chỉ hợp lệ, đã căn
    // `layout.align()` **tuyệt đối**, đủ `layout.size()` byte) hoặc không trả về. Đường bump:
    // `allocate_locked` chạy dưới `LOCK` và chỉ tiến con trỏ (`PageArena::alloc` không cấp chồng
    // lấn), `dealloc` no-op. Đường `rt_freelist` (KT-862): mọi thao tác dưới `LOCK`; `alloc` chỉ
    // trả khối đã gỡ khỏi free list, `dealloc` chỉ nhận payload của khối đang cấp (lõi kiểm
    // header/back/footer trước khi sửa) ⇒ không cấp chồng lấn, không giải phóng khối sống khác.
    unsafe impl GlobalAlloc for BumpAlloc {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            // `alloc_offset` trả **VA tuyệt đối** (arena căn theo địa chỉ thật, không theo offset)
            // ⇒ chỉ còn đổi số → con trỏ ở đúng chỗ `unsafe` duy nhất này.
            #[cfg(rt_freelist)]
            {
                match alloc_offset_freelist(layout.size(), layout.align()) {
                    Some(va) => va as *mut u8,
                    None => fail_named(layout.size(), layout.align()),
                }
            }
            #[cfg(not(rt_freelist))]
            {
                match alloc_offset(layout.size(), layout.align()) {
                    Some(va) => va as *mut u8,
                    None => fail_named(layout.size(), layout.align()),
                }
            }
        }

        unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
            #[cfg(rt_freelist)]
            {
                let _ = layout;
                dealloc_offset_freelist(ptr as usize);
            }
            #[cfg(not(rt_freelist))]
            {
                let _ = (ptr, layout);
                // Bump: không thu hồi từng khối (chương trình U-mode sống ngắn; KT-362 thay lõi).
            }
        }

        /// **KT-862** — đường freelist zero payload dưới khoá qua lõi `alloc_zeroed` (có test
        /// host); đường bump giữ nguyên hành vi mặc định của `GlobalAlloc` (default `alloc_zeroed`).
        #[cfg(rt_freelist)]
        unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
            match alloc_zeroed_offset_freelist(layout.size(), layout.align()) {
                Some(va) => va as *mut u8,
                None => fail_named(layout.size(), layout.align()),
            }
        }
    }

    #[cfg(test)]
    mod tests {
        //! **KT-420d** — bất biến evidence đo được **trên host**: nguồn heap là 2 khung 4 KiB của
        //! arena đã map và dòng `# u1a: heap src=frame frames=2` lấy đúng số đo đó (PA (a)
        //! `D2-269` Q5: `heap_bytes` giữ **8192**).
        //!
        //! Ca này chạy trong `cargo test -p vifast-urt` (module `heap` mở với
        //! `#[cfg(any(test, rt_alloc))]`); `announce_source()` chỉ in qua syscall nên **không**
        //! gọi ở đây — kiểm đúng **dữ liệu** mà nó sẽ in.

        use super::{source_evidence, write_evidence_line, Line, HEAP_BYTES, HEAP_FRAMES};

        #[test]
        fn nguon_heap_la_hai_khung_4kib_va_giu_8192() {
            assert_eq!(
                HEAP_BYTES, 8192,
                "PA (a) D2-269 Q5: heap_bytes = 8192 giữ nguyên"
            );
            assert_eq!(HEAP_FRAMES, 2, "hai khung 4 KiB = 8192 B");
            assert_eq!(
                source_evidence(),
                ("frame", 2),
                "dòng evidence phải là src=frame frames=2 (số đo từ nguồn)"
            );
        }

        #[test]
        fn dong_evidence_dung_nguyen_van_khuon_test_san_pham() {
            let (tag, frames) = source_evidence();
            // Đi **đúng** đường in của ảnh: cùng `Line` 80 B (không cấp phát) + cùng format.
            let mut line = Line {
                buf: [0u8; 80],
                len: 0,
            };
            write_evidence_line(&mut line, tag, frames).expect("Line 80 B đủ cho dòng evidence");
            assert_eq!(
                &line.buf[..line.len],
                b"# u1a: heap src=frame frames=2\n",
                "dòng evidence phải đúng khuôn `src=frame frames=2`"
            );
        }

        /// **KT-862** — accessor chi tiết trên đường bump giữ đúng nghĩa cũ (không theo dõi
        /// freelist ⇒ các bộ đếm đó = 0); chạy trong lượt `cargo test -p vifast-urt --lib` mặc định.
        #[cfg(not(rt_freelist))]
        #[test]
        fn chi_tiet_tren_duong_bump_giu_nghia_cu() {
            let (used, cap) = super::heap_stats();
            let detail = super::heap_stats_detailed();
            assert_eq!(detail.used, used);
            assert_eq!(detail.capacity, cap);
            assert_eq!(detail.capacity, HEAP_BYTES);
            assert_eq!(detail.free_bytes, cap - used);
            assert_eq!(detail.high_water, used);
            assert_eq!(detail.blocks, 0);
            assert_eq!(detail.free_blocks, 0);
            assert_eq!(detail.largest_free, 0);
            assert_eq!(detail.allocations, 0);
            assert_eq!(detail.deallocations, 0);
        }
    }

    /// **KT-862** — test host của đường tích hợp `GlobalAlloc` + freelist (`--cfg rt_freelist`).
    /// Chạy: `RUSTFLAGS="--cfg rt_alloc --cfg rt_freelist" cargo test -p vifast-urt --lib`. Mọi ca
    /// dùng chung `ARENA` tĩnh nên tuần tự hoá bằng `TEST_LOCK`; mỗi ca kết thúc bằng `heap_reset`.
    #[cfg(all(test, rt_freelist))]
    mod freelist_tests {
        use core::alloc::{GlobalAlloc, Layout};
        use std::sync::{Mutex, MutexGuard};

        use super::{base, heap_reset, heap_stats, heap_stats_detailed, BumpAlloc, HEAP_BYTES};

        static TEST_LOCK: Mutex<()> = Mutex::new(());

        fn serial() -> MutexGuard<'static, ()> {
            TEST_LOCK
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
        }

        fn as_slice(ptr: *mut u8, len: usize) -> &'static [u8] {
            // SAFETY: `ptr` từ `BumpAlloc::alloc` với `len` byte còn sống, test tuần tự.
            unsafe { core::slice::from_raw_parts(ptr, len) }
        }

        fn as_slice_mut(ptr: *mut u8, len: usize) -> &'static mut [u8] {
            // SAFETY: như `as_slice`; test không tạo bản sao thứ hai cùng lúc.
            unsafe { core::slice::from_raw_parts_mut(ptr, len) }
        }

        #[test]
        fn tai_dung_khoi_qua_global_alloc_va_stats_chi_tiet() {
            let _guard = serial();
            heap_reset();
            let cap = HEAP_BYTES;
            assert_eq!(heap_stats(), (0, cap));
            let start = heap_stats_detailed();
            assert_eq!(start.used, 0);
            assert_eq!(start.capacity, cap);
            assert_eq!(start.free_bytes, cap);
            assert_eq!(start.free_blocks, 1);
            assert_eq!(start.largest_free, cap);

            let layout = Layout::from_size_align(128, 16).expect("layout hợp lệ");
            let p1 = unsafe { BumpAlloc.alloc(layout) };
            assert!(!p1.is_null());
            assert_eq!((p1 as usize) % 16, 0);
            let arena_base = base() as usize;
            assert!(p1 as usize >= arena_base && (p1 as usize) < arena_base + cap);
            let used = heap_stats_detailed();
            assert!(used.used >= 128);
            assert_eq!(used.blocks, 1);
            assert_eq!(used.allocations, 1);
            assert_eq!(used.deallocations, 0);
            assert_eq!(used.free_bytes, cap - used.used);
            assert_eq!(heap_stats().0, used.used);

            as_slice_mut(p1, 128).fill(0x5A);
            unsafe { BumpAlloc.dealloc(p1, layout) };
            let freed = heap_stats_detailed();
            assert_eq!(freed.used, 0);
            assert_eq!(freed.blocks, 0);
            assert_eq!(freed.deallocations, 1);
            assert_eq!(freed.free_blocks, 1);
            assert_eq!(freed.largest_free, cap);
            assert_eq!(heap_stats(), (0, cap));

            // Tái dùng đúng VA vừa trả.
            let p2 = unsafe { BumpAlloc.alloc(layout) };
            assert_eq!(p2, p1);
            as_slice_mut(p2, 128).fill(0x33);
            assert_eq!(as_slice(p2, 128), &[0x33u8; 128][..]);
            unsafe { BumpAlloc.dealloc(p2, layout) };
            assert_eq!(heap_stats(), (0, cap));
            heap_reset();
        }

        #[test]
        fn alloc_zeroed_va_realloc_mac_dinh_qua_global_alloc() {
            let _guard = serial();
            heap_reset();
            let layout = Layout::from_size_align(64, 16).expect("layout hợp lệ");
            let p = unsafe { BumpAlloc.alloc(layout) };
            as_slice_mut(p, 64).fill(0xAA);
            unsafe { BumpAlloc.dealloc(p, layout) };

            let q = unsafe { BumpAlloc.alloc_zeroed(layout) };
            assert_eq!(q, p, "alloc_zeroed phải tái dùng khối vừa free");
            assert!(as_slice(q, 64).iter().all(|&byte| byte == 0));

            for (index, byte) in as_slice_mut(q, 64).iter_mut().enumerate() {
                *byte = index as u8;
            }
            // `GlobalAlloc::realloc` mặc định (alloc + copy + dealloc) phải giữ nguyên 64 B đầu.
            let grown = unsafe { BumpAlloc.realloc(q, layout, 192) };
            assert!(!grown.is_null());
            assert_eq!((grown as usize) % 16, 0);
            assert!(grown != q);
            let expected: [u8; 64] = core::array::from_fn(|i| i as u8);
            assert_eq!(as_slice(grown, 64), &expected[..]);
            let grown_layout = Layout::from_size_align(192, 16).expect("layout hợp lệ");
            unsafe { BumpAlloc.dealloc(grown, grown_layout) };
            let stats = heap_stats_detailed();
            assert_eq!(stats.used, 0);
            assert_eq!(stats.blocks, 0);
            assert_eq!(stats.free_blocks, 1);
            assert_eq!(stats.largest_free, HEAP_BYTES);
            heap_reset();
        }

        #[test]
        fn align_4096_qua_global_alloc_va_tra_lai_toan_bo() {
            let _guard = serial();
            heap_reset();
            let layout = Layout::from_size_align(17, 4096).expect("layout hợp lệ");
            let p = unsafe { BumpAlloc.alloc(layout) };
            assert!(!p.is_null());
            assert_eq!((p as usize) % 4096, 0);
            as_slice_mut(p, 17).fill(0x7E);
            let used = heap_stats_detailed();
            assert!(used.used >= 17 && used.free_bytes == HEAP_BYTES - used.used);
            unsafe { BumpAlloc.dealloc(p, layout) };
            let stats = heap_stats_detailed();
            assert_eq!(stats.used, 0);
            assert_eq!(stats.free_blocks, 1);
            assert_eq!(stats.largest_free, HEAP_BYTES);
            heap_reset();
        }

        #[test]
        fn nhieu_khoi_gop_va_reset_qua_global_alloc() {
            let _guard = serial();
            heap_reset();
            let layout = Layout::from_size_align(256, 8).expect("layout hợp lệ");
            let mut blocks = [core::ptr::null_mut::<u8>(); 3];
            for block in &mut blocks {
                *block = unsafe { BumpAlloc.alloc(layout) };
                assert!(!block.is_null());
                for (index, byte) in as_slice_mut(*block, 256).iter_mut().enumerate() {
                    *byte = index as u8;
                }
            }
            assert_eq!(heap_stats_detailed().blocks, 3);
            for block in [blocks[1], blocks[2], blocks[0]] {
                unsafe { BumpAlloc.dealloc(block, layout) };
            }
            let stats = heap_stats_detailed();
            assert_eq!(stats.used, 0);
            assert_eq!(stats.blocks, 0);
            assert_eq!(stats.free_blocks, 1);
            assert_eq!(stats.largest_free, HEAP_BYTES);
            // B+C gộp (1), C gộp luôn khối đuôi rảnh (2), A gộp cả vùng (3).
            assert_eq!(stats.coalesces, 3);

            // `heap_reset()` vẫn có nghĩa "arena về một khối rảnh"; con trỏ cũ bị bỏ qua an toàn.
            let stale = unsafe { BumpAlloc.alloc(layout) };
            assert!(!stale.is_null());
            heap_reset();
            assert_eq!(heap_stats(), (0, HEAP_BYTES));
            assert_eq!(heap_stats_detailed().free_blocks, 1);
            assert_eq!(heap_stats_detailed().largest_free, HEAP_BYTES);
            unsafe { BumpAlloc.dealloc(stale, layout) };
            assert_eq!(heap_stats(), (0, HEAP_BYTES));
            let fresh = unsafe { BumpAlloc.alloc(layout) };
            assert!(!fresh.is_null());
            unsafe { BumpAlloc.dealloc(fresh, layout) };
            assert_eq!(heap_stats(), (0, HEAP_BYTES));
            heap_reset();
        }
    }
}

#[cfg(test)]
mod surface_tests {
    //! **KT-420d F1** — biên giới **API**, không chỉ quy ước tài liệu.
    //!
    //! Review đối kháng `W8h-1` bắt lỗ soundness: `pub trait MmioAccess` + impl **an toàn** cho
    //! `VolatileBus` + `DmaBuf::from_raw_parts(va, …)` an toàn ⇒ driver `#![forbid(unsafe_code)]`
    //! vẫn gọi được volatile/`&mut [u8]` trên VA bất kỳ (UB, bỏ qua `MmioRegion`).
    //!
    //! Vá: backend volatile thành `pub(crate)`, không còn trait công khai; `DmaBuf::new` đòi token
    //! `DmaRegion` (constructor `pub(crate)`), `DmaBuf`/`DmaRegion` không `Copy`/`Clone`. Test này
    //! là vế **âm** ở mức nguồn (khuôn Lead cho phép: grep API surface trong CI): ai `pub` lại
    //! backend hoặc thêm constructor nhận `va` thô, các chuỗi dưới đây sẽ xuất hiện và test đỏ.

    const MMIO: &str = include_str!("mmio.rs");
    const DMA: &str = include_str!("dma.rs");

    #[test]
    fn mmio_khong_lo_backend_volatile_ra_ngoai() {
        assert!(
            MMIO.contains("#![forbid(unsafe_code)]"),
            "mmio.rs phải khoá bằng máy: forbid(unsafe_code)"
        );
        assert!(
            !MMIO.contains("pub trait MmioAccess"),
            "backend volatile KHÔNG được là trait công khai (F1)"
        );
        assert!(
            !MMIO.contains("pub struct VolatileBus") && !DMA.contains("pub struct VolatileBus"),
            "VolatileBus KHÔNG được `pub` (F1)"
        );
        // Backend thật vẫn tồn tại nhưng chỉ trong crate:
        assert!(
            DMA.contains("pub(crate) fn volatile_read_u8"),
            "primitive volatile phải còn, chỉ `pub(crate)`"
        );
    }

    #[test]
    fn dmabuf_chi_dung_tu_token_do_runtime_phat_hanh() {
        assert!(
            !DMA.contains("pub fn from_raw_parts"),
            "constructor nhận `va` thô bị cấm (F1)"
        );
        assert!(
            DMA.contains("pub(crate) const fn from_mapped("),
            "token DmaRegion chỉ runtime phát hành (`pub(crate)`)"
        );
        assert!(
            DMA.contains("pub fn new("),
            "phải có constructor công khai `DmaBuf::new`"
        );
        assert!(
            DMA.contains("region: DmaRegion"),
            "constructor công khai phải đòi token DmaRegion"
        );
        // Không `Copy`/`Clone`: token/vùng chỉ có MỘT chủ (chống hai `&mut [u8]` cùng byte).
        assert!(
            !DMA.contains("impl Copy for DmaBuf") && !DMA.contains("impl Clone for DmaBuf"),
            "DmaBuf không được Copy/Clone"
        );
        assert!(
            !DMA.contains("#[derive(Clone, Copy, Debug, PartialEq, Eq)]\npub struct DmaBuf"),
            "DmaBuf không được derive Copy"
        );
    }
}

pub mod static_slot {
    //! Ô `static` **an toàn** cho trạng thái lớn (`.bss`) của chương trình U-mode — **`KT-422c`**.
    //!
    //! Vì sao: `Fs` của `vifast-fs` là **13,4 KiB**; dựng nó bằng giá trị trả về khiến 2–3 bản
    //! cùng sống trên stack (đo trên QEMU rv64: tràn **~50 KiB** > trần 48 KiB của loader) ⇒
    //! mount đỏ. Đặt **một** bản trong `.bss` (`Fs::empty` là `const fn`) rồi `initialize()` **tại
    //! chỗ** (`&mut self`) — đỉnh stack còn buffer superblock (~1 KiB).
    //!
    //! An toàn: ảnh U-mode chạy **một hart**, ô chỉ dùng ở đường boot đơn luồng (không có
    //! interrupt handler nào chạm trạng thái này) — cùng lập luận `Sync` với [`heap::Arena`].
    use core::cell::UnsafeCell;

    /// Ô chứa **một** giá trị, khởi tạo `const`, truy cập `&`/`&mut` không `unsafe` ở chỗ dùng.
    pub struct StaticSlot<T> {
        value: UnsafeCell<T>,
    }

    // SAFETY: ảnh U-mode một hart; chỉ đường boot (đơn luồng) chạm ô — xem doc module.
    #[allow(unsafe_code)]
    unsafe impl<T> Sync for StaticSlot<T> {}

    impl<T> StaticSlot<T> {
        /// Khởi tạo lúc biên dịch (`static SLOT: StaticSlot<T> = StaticSlot::new(T::new())`).
        pub const fn new(value: T) -> Self {
            Self {
                value: UnsafeCell::new(value),
            }
        }

        /// Tham chiếu chia sẻ.
        ///
        /// # An toàn
        /// Không được gọi khi đang có `&mut` sống khác (cùng luật `UnsafeCell`); chương trình
        /// dùng ô **tuần tự**: `get_mut()` ở đường init rồi `get_mut()` trong vòng phục vụ.
        #[allow(unsafe_code)]
        pub fn get(&self) -> &T {
            // SAFETY: xem doc module (một hart, đơn luồng, không alias `&mut`).
            unsafe { &*self.value.get() }
        }

        /// Tham chiếu **thay đổi** (đường init/serve tuần tự).
        ///
        /// # An toàn
        /// Như [`Self::get`].
        #[allow(unsafe_code)]
        // `mut_from_ref` là **hợp đồng có chủ ý** của shim U-mode: ô `StaticSlot` chỉ dùng tuần tự
        // (một hart, init rồi serve), không tạo hai `&mut` cùng lúc — xem doc module + SAFETY.
        #[allow(clippy::mut_from_ref)]
        pub fn get_mut(&self) -> &mut T {
            // SAFETY: xem doc module.
            unsafe { &mut *self.value.get() }
        }
    }
}
