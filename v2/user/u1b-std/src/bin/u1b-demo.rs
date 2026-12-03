// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-424c`** — ứng dụng PoC `u1b-demo.elf`: chạy trên ảnh sản phẩm riscv64 (qua `run
//! /u1b-demo.elf`), chứng minh **lớp PAL `sys::pal::vifast`** hoạt động thật:
//!
//! ```text
//! # u1b: pal up boot_abi=3 arch=riscv64
//! # u1b: caps tcb=10 cspace=20 ns=28 vspace=35 ram_untyped=36 irq_ctrl=37 ecam=38 mmio=39
//! # u1b: stdout write=ok bytes=22
//! # u1b: stdout ok bytes=32
//! # u1b: clock ns=3969408000
//! # u1b: alloc vec n=16 sum=376 string=11 heap used=254/8192
//! # u1b: fs wire=ok file=/u1b-demo.txt open=no_service (FsError::NoService)
//! # u1b: fs ipc=none (BootCapLayout v3 khong co o fs ep; fssrv chua noi IPC — Lead KT-424)
//! # u1b: mutex kernel_lock=4 value=4
//! # u1b: thread coop tasks=2 turns=2 waits=1 values=5,6 total=6
//! # u1b: done
//! ```
//!
//! # Ngân sách trang của ảnh (`MAX_MAPPINGS = 64`)
//!
//! Ảnh phải chen vào **8 mapping còn lại** sau khi shell + `fs_qemu` U-mode đã giữ 56/64
//! (`# product exec: err=3` khi vượt — `err=3` là mã chung của `ExecError::Load`). Vì vậy:
//! `.text` ≤ 2 trang (≤ 8 KiB), `.rodata` 1 trang, `.bss` 3 trang (arena 8 KiB + statics), cộng
//! stack + IPC buffer ⇒ **6 trang ảnh**. `Vec`/`String` vẫn dùng global allocator thật; `format!`
//! (tiện ích fmt, không phải PAL) và mock FS loopback (chỉ có nghĩa trên host) bị bỏ khỏi **bin**
//! để giữ trần trang — chúng nằm trong 38 ca host.
//!
//! # Vì sao `_start` tự viết thay `vifast_rt::entry`
//!
//! `entry` in dòng `# u1a: heap src=…` (hợp đồng PoC `U1a`, `KT-347`) trước `main`; ở đây log phải
//! **thuần `# u1b:`** để bộ đọc bằng chứng bắt đúng tiền tố. Dòng "khởi động" vẫn đi **đúng** hợp
//! đồng: `init_ipc_buffer()` (magic `KT67b`) → `main` → `Exit(0)`; `#[global_allocator]` +
//! `#[panic_handler]` vẫn của `vifast-rt` (shim `unsafe` trong danh sách đóng D2-17/D2-253).
//!
//! # Không `unsafe`
//!
//! Thân crate **0 `unsafe`**; lib PAL `#![forbid(unsafe_code)]`. Bin chỉ `#[allow(unsafe_code)]`
//! đúng **một** thuộc tính `#[no_mangle]` của `_start` (từ Rust ≥ 1.82 đây là *unsafe attribute*);
//! mọi syscall/asm nằm trong shim `vifast_user_abi`.

#![no_std]
#![no_main]
// Bin khai `deny` (không `forbid`) vì `#[no_mangle]` của `_start` là **unsafe attribute** từ
// Rust ≥ 1.82: `forbid(unsafe_code)` sẽ từ chối cả thuộc tính này. Đúng **một** chỗ được
// `#[allow(unsafe_code)]` (ký hiệu `_start` cho linker script `init.ld`); **thân hàm 0 unsafe**
// và lib PAL giữ `#![forbid(unsafe_code)]`. (Cùng khuôn `programs/u1a.rs`: `_start` là chỗ duy
// nhất cần `no_mangle`.)
#![deny(unsafe_code)]

extern crate alloc;
extern crate vifast_abi;
extern crate vifast_rt;
extern crate vifast_u1b_std;
extern crate vifast_user_abi;

use alloc::string::String;
use alloc::vec::Vec;

use vifast_u1b_std::fs::{Fs, FsError, Ipc};
use vifast_u1b_std::println_u1b;
use vifast_u1b_std::thread::{
    Coop, CoopFutex, CoopStep, Futex, KernelFutex, Mutex, System, TaskCtx, ThreadError,
};

/// `#[global_allocator]` — `BumpAlloc` của `vifast-rt` (shim `unsafe` trong danh sách đóng).
#[global_allocator]
static ALLOC: vifast_rt::BumpAlloc = vifast_rt::BumpAlloc;

/// Khoá chia sẻ giữa hai task hợp tác (VA chung — `Mutex` là `Sync`, payload `u32`).
static TOTAL: Mutex = Mutex::new(0);

#[allow(unsafe_code)]
#[no_mangle]
pub extern "C" fn _start() -> ! {
    // Hợp đồng `_start` của mọi ELF U-mode: IPC buffer phải init **trước** syscall IPC đầu tiên.
    vifast_user_abi::init_ipc_buffer();
    rt_main();
    vifast_user_abi::exit(0)
}

fn rt_main() {
    let caps = vifast_abi::BOOT_CAPS;
    println_u1b!(
        "# u1b: pal up boot_abi={} arch={}",
        vifast_abi::BOOT_ABI,
        core::str::from_utf8(vifast_user_abi::ARCH_NAME).unwrap_or("?")
    );
    println_u1b!(
        "# u1b: caps tcb={} cspace={} ns={} vspace={} ram_untyped={} irq_ctrl={} ecam={} mmio={}",
        caps.self_tcb,
        caps.self_cspace,
        caps.ns_ep,
        caps.self_vspace,
        caps.ram_untyped,
        caps.irq_ctrl,
        caps.pci_ecam,
        caps.pci_mmio
    );

    // (1) `stdout`: chính các dòng `# u1b:` này là bằng chứng sống; in thêm số đo của PAL.
    let mut out = vifast_u1b_std::stdout::ConsoleOut::console();
    {
        use core::fmt::Write;
        let _ = write!(&mut out, "# u1b: stdout write=ok");
        let stats = out.stats();
        let _ = write!(&mut out, " bytes={}", stats.bytes);
        out.write_bytes(b"\n");
    }
    println_u1b!("# u1b: stdout ok bytes={}", out.stats().bytes);

    // (2) `clock`: đọc mốc đơn điệu thật (ClockRead 11).
    match vifast_u1b_std::clock::ClockRead::read_ns() {
        Ok(ns) => println_u1b!("# u1b: clock ns={}", ns),
        Err(vifast_u1b_std::clock::ClockError::Abi(code)) => {
            println_u1b!("# u1b: clock err abi={}", code)
        }
    }

    // (3) `alloc`: `Vec`/`String` qua global allocator + `Heap` trên `PageSource` thật của PAL.
    let mut values: Vec<u64> = Vec::new();
    for index in 0..16u64 {
        values.push(index * 3 + 1);
    }
    let sum: u64 = values.iter().sum();
    // `String` (không `format!`) — đo allocator thật; `format!` là tiện ích fmt, không phải PAL.
    let mut text: String = String::from("u1b-string");
    text.push(':');
    let (used, cap) = vifast_rt::heap_stats();
    println_u1b!(
        "# u1b: alloc vec n={} sum={} string={} heap used={}/{}",
        values.len(),
        sum,
        text.len(),
        used,
        cap
    );
    // `log_arena` là bằng chứng `Heap` trên `PageSource` — đã có **7 ca host** cho đúng đường này;
    // trên ảnh QEMU bỏ để ảnh ≤ 7 trang mapping (`MAX_MAPPINGS = 64` cạnh shell+fs U-mode —
    // đo `mappings=56`; xem `scripts/run-demo-qemu.sh`). `Vec`/`String` ở trên vẫn chứng minh
    // global allocator thật.

    // (4) `fs`: client `fs.vidl` trên **loopback dây thật** (chưa có server IPC trong ảnh).
    log_fs();

    // (5) `thread`: `Mutex` trên `WaitAddr`/`WakeAddr` thật + 2 task hợp tác + spawn kernel
    //     fail-closed (ảnh chỉ cấp 3 cap self).
    log_threads();
    println_u1b!("# u1b: done");
}

/// Client `fs.vidl` với **không** server trong ảnh: encode request thật rồi in lý do có tên.
///
/// Loopback read/write đầy đủ (`MockFs` + `wire::decode`) là **ca host** — trên ảnh hôm nay
/// `BootCapLayout v3` không có ô endpoint FS và `fs_qemu` vẫn giao thức `OP_*` legacy, nên không
/// có server `fs.vidl` để gọi. In `wire=ok` (stub encode chạy) thay vì im lặng.
struct NoIpc;

impl Ipc for NoIpc {
    fn call(
        &mut self,
        _target: u64,
        _info: u64,
        _mr: [u64; 4],
        _cap: Option<vifast_u1b_std::fs::BufferCap<'_>>,
    ) -> Result<vifast_u1b_std::fs::IpcReply, FsError> {
        Err(FsError::NoService)
    }
}

fn log_fs() {
    let mut fs = Fs::new(NoIpc, 7, 21);
    let path: &[u8] = b"/u1b-demo.txt";
    let open = fs.open(path);
    match open {
        Ok(_) => println_u1b!("# u1b: fs wire=ok file=/u1b-demo.txt open=ok"),
        Err(_) => println_u1b!(
            "# u1b: fs wire=ok file=/u1b-demo.txt open=no_service (FsError::NoService)"
        ),
    }
    println_u1b!(
        "# u1b: fs ipc=none (BootCapLayout v3 khong co o fs ep; fssrv chua noi IPC — Lead KT-424)"
    );
}

/// `Mutex` trên futex thật (không tranh chấp ⇒ không park) + 2 task hợp tác + spawn fail-closed.
fn log_threads() {
    let mut futex = KernelFutex::new(System);
    let mut kernel_value = 0u32;
    let mut kernel_ok = 0u32;
    for _ in 0..4 {
        match TOTAL.with_lock(&mut futex, |value| value + 1) {
            Ok(value) => {
                kernel_value = value;
                kernel_ok += 1;
            }
            Err(_) => break,
        }
    }
    // `TOTAL` là khoá **dùng chung** với 2 task hợp tác bên dưới; `futex` thật ở đây chỉ chạy
    // `WakeAddr` (không có waiter) — đo được trên QEMU, không cần tranh chấp.
    println_u1b!(
        "# u1b: mutex kernel_lock={} value={}",
        kernel_ok,
        kernel_value
    );

    // Hai task "luồng" hợp tác chia sẻ **cùng** `Mutex TOTAL`: task A giữ khoá qua một lượt
    // `Yield`, task B park (`WouldBlock`) rồi thử lại ⇒ tổng phải đúng, không mất cập nhật.
    let mut coop: Coop<(), 2> = Coop::new();
    let _ = coop.spawn(worker_a);
    let _ = coop.spawn(worker_b);
    let mut coop_futex = CoopFutex::new();
    match coop.run(&mut coop_futex, &(), 32) {
        Ok(report) => {
            let a = report.values[0].unwrap_or(0);
            let b = report.values[1].unwrap_or(0);
            println_u1b!(
                "# u1b: thread coop tasks={} turns={} waits={} values={},{} total={}",
                report.joined,
                report.turns,
                report.waits,
                a,
                b,
                TOTAL.value()
            );
        }
        Err(error) => match error {
            ThreadError::Deadlock => println_u1b!("# u1b: thread coop err=deadlock"),
            _ => println_u1b!("# u1b: thread coop err=other"),
        },
    }
}

/// Bit đánh dấu "đang giữ khoá" trong `TaskCtx::state` (31 bit thấp là payload).
const HOLDING: u32 = 0x8000_0000;

/// Task A: giữ khoá qua **một** lượt `Yield` rồi nhả ở lượt sau — tạo tranh chấp thật với B.
fn worker_a(ctx: &mut TaskCtx<'_, ()>) -> CoopStep {
    if ctx.state & HOLDING == 0 {
        match TOTAL.try_acquire() {
            Ok(value) => {
                ctx.state = HOLDING | value;
                CoopStep::Yield
            }
            Err(ThreadError::WouldBlock) => {
                let _ = ctx.futex.wait(TOTAL.address(), 0);
                CoopStep::Yield
            }
            Err(_) => CoopStep::Done(0),
        }
    } else {
        let next = (ctx.state & !HOLDING).wrapping_add(1);
        match TOTAL.release(next, ctx.futex) {
            Ok(value) => CoopStep::Done(value),
            Err(_) => CoopStep::Done(next),
        }
    }
}

/// Task B: cố lấy khoá; bận ⇒ park một lần rồi `Yield` (tranh chấp thật với task A).
fn worker_b(ctx: &mut TaskCtx<'_, ()>) -> CoopStep {
    match TOTAL.try_acquire() {
        Ok(value) => {
            let next = value + 1;
            match TOTAL.release(next, ctx.futex) {
                Ok(value) => CoopStep::Done(value),
                Err(_) => CoopStep::Done(value),
            }
        }
        Err(ThreadError::WouldBlock) => {
            let _ = ctx.futex.wait(TOTAL.address(), 0);
            CoopStep::Yield
        }
        Err(_) => CoopStep::Done(0),
    }
}
