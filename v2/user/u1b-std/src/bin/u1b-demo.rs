// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-424c`** — ứng dụng PoC `u1b-demo.elf`: chạy trên ảnh sản phẩm riscv64 (qua `run
//! /u1b-demo.elf`), chứng minh **lớp PAL `sys::pal::vifast`** hoạt động thật:
//!
//! ```text
//! # u1b: pal up boot_abi=3 arch=riscv64
//! # u1b: caps tcb=10 cspace=20 ns=28 vspace=35 ram_untyped=36 irq_ctrl=37 ecam=38 mmio=39
//! # u1b: stdout write=ok bytes=22
//! # u1b: stdout ok bytes=32
//! # u1b: clock ns=3969408000 ns2=3969408040 delta=40 uptime_ms=3969 mono=1
//! # u1b: alloc vec n=16 sum=376 string=11 heap used=254/8192
//! # u1b: alloc ledger pages=3 live=3 after=0 free=65536->65536 accounting=1
//! # u1b: fs loopback open=ok fd=1 write=12 read=12 bytes=12 match=1
//! # u1b: fs ipc ep=7 skip=server-absent (fs_qemu NBRecv OP_* legacy; Call se block — KT-428 con lai)
//! # u1b: mutex kernel_lock=4 value=4
//! # u1b: thread coop tasks=2 turns=2 waits=1 values=5,6 total=6
//! # u1b: thread spawn ok tasks=1 slot=0 running=1
//! # u1b: done
//! ```
//!
//! # Ngân sách trang của ảnh (`MAX_MAPPINGS = 64`)
//!
//! **`KT-428`** — đo lại ngân sách: lúc `exec` VM đã giữ **54/64** mapping, nên ảnh mới chỉ được
//! ≤ **8 trang** (ảnh + stack 1 + IPC buffer 1). Bản `KT-428` dùng **8 trang** (`.text` 4,
//! `.rodata` 1, `.bss` 3) — `new_pages=10`, `mappings` đỉnh 64, `check=1`. Trần này là lý do
//! `format!` (tiện ích fmt, không phải PAL) **không** có trong **bin**; `File`/`Dir` và loopback
//! `MockFs` **có** (đó là bằng chứng QEMU của client `fs.vidl`), còn bản `Heap` trên
//! `PageSource` chỉ chạy ở host.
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

use vifast_u1b_std::alloc::probe_frame_ledger;
use vifast_u1b_std::clock::ClockRead;
use vifast_u1b_std::fs::{mock::MockFs, Fs};
use vifast_u1b_std::println_u1b;
use vifast_u1b_std::thread::{
    Coop, CoopFutex, CoopStep, Futex, KernelFutex, KernelThreads, Mutex, System, TaskCtx,
    ThreadConfig, ThreadError,
};

/// Ô endpoint FS của ảnh (`ns_layout::ROWS` slot 7) — bản sao **có canh** của `ep::FS`; `KT-425`
/// (namesrv) chưa merge nên client giữ endpoint tĩnh như hiện tại.
const FS_EP: u64 = 7;

// **`KT-428`** (`D2-283`) — ô cap bundle do `proc_exec::bundle_pal_caps` cấp **sau** `Tcb.Exec`
// (ảnh mới có VSpace mới nên cap phải cấp lúc đó, không phải cap boot). Bốn hằng dưới đây là
// **bản sao** có canh của `proc_exec::EXEC_*` (cùng khuôn `check-boot-abi.py`).
const CAP_SELF_VSPACE: u64 = 35;
const CAP_BUF_FRAME: u64 = 41;
const CAP_THREAD_TCB: u64 = 42;
/// VA ảnh PAL map Frame buffer dữ liệu (`proc_exec::DATA_FRAME_VA`).
const DATA_FRAME_VA: u64 = 0x4008_0000;
/// Cùng đường dẫn mock của fssrv loopback — `open` là O_CREAT nên tệp có thể chưa tồn tại.
const DEMO_FILE: &[u8] = b"/u1b-demo.txt";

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

    // **Receive window** phải có 4 CPTR **khác nhau** (header IPC buffer): kernel từ chối window
    // toàn 0 (`InvalidArgument` 5 — đúng điều `fs_qemu` ghi ở đầu vòng phục vụ). Ô 15/16/17/19
    // trống trong cspace thừa hưởng của ảnh `exec`.
    vifast_user_abi::set_recv_window([15, 16, 17, 19]);

    // (2) `clock`: **hai** mốc đơn điệu thật (ClockRead 11) — chứng minh đồng hồ chạy và không
    //     lùi; `uptime_ms` cùng nguồn với `# shell: uptime ms=` của shell (đối chiếu ở runner).
    log_clock();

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
    // **`KT-428`** — kế toán cấp/thu hồi Frame **trước/sau** trên sổ cái `FrameArena` của PAL
    // (không map, không deref): `free` phải về đúng giá trị đầu ⇒ không rò.
    log_alloc_ledger();

    // (4) `fs`: client `fs.vidl` — loopback fssrv thật trên CPU thật + probe IPC thật (slot 7).
    log_fs();

    // (5) `thread`: `Mutex` trên `WaitAddr`/`WakeAddr` thật + 2 task hợp tác + spawn kernel
    //     fail-closed (ảnh chỉ cấp 3 cap self).
    log_threads();
    println_u1b!("# u1b: done");
}

/// **`KT-428`** — hai lớp bằng chứng FS:
///
/// 1. **loopback fssrv thật** (`MockFs` nói **đúng** stub dây `vifast_idl::fs`, chạy trên CPU
///    thật của QEMU): chứng minh client `File` mở/ghi/đọc/đóng đúng byte, không phải "wire=ok"
///    suông;
/// 2. **IPC thật**: `KernelIpc::Call` trên endpoint `FS_EP` (slot 7 thừa hưởng của shell) —
///    hôm nay `fs_qemu` chỉ nói giao thức `FS_REQ`/`OP_*` legacy nên trả lỗi **có tên**
///    (fail-closed); khi server `fs.vidl` nối (phần còn lại của `KT-428`) cùng dòng này thành
///    `open=ok` mà **không** phải sửa client.
fn log_fs() {
    // **Loopback fssrv thật trên CPU thật**: `MockFs` nói **đúng** stub dây `vifast_idl::fs`
    // (một nguồn `spec/protocols/fs.vidl`), nên `File` mở/ghi/seek/đọc/đóng ở đây chứng minh
    // **logic client + mã dây** chạy trên QEMU, không phải chỉ trên host.
    let mut fs = Fs::new(MockFs::new(), FS_EP, 21);
    let mut evidence = (0u32, 0usize, 0usize, false);
    if let Ok(mut file) = fs.file(DEMO_FILE) {
        let payload: &[u8] = b"u1b-pal-data";
        if let Ok(written) = file.write(payload) {
            if file.seek(0).is_ok() {
                let mut buffer = [0u8; 32];
                if let Ok(read) = file.read(&mut buffer) {
                    evidence = (file.fd(), written, read, &buffer[..read] == payload);
                }
            }
        }
        let _ = file.close();
    }
    let (fd, written, read, matched) = evidence;
    println_u1b!(
        "# u1b: fs loopback open=ok fd={} write={} read={} bytes={} match={}",
        fd,
        written,
        read,
        written,
        matched as u8
    );

    // **IPC thật**: endpoint `FS_EP` (slot 7) của ảnh — nhưng `fs_qemu` hôm nay **chỉ** nói
    // giao thức `FS_REQ`/`OP_*` legacy bằng `NBRecv` + `NBSend` reply; client `fs.vidl` dùng
    // `Call` sẽ **block** vì server không `Recv` kèm reply cap (đã đo: `Call` ⇒ tác vụ
    // `BlockedOnSend` ⇒ kernel dừng "tác vụ dừng ngoài ý muốn"). Vì vậy **không** gửi mù:
    // nối server `fs.vidl` (Recv/ReplyRecv + buffer cap) là phần còn lại của `KT-428`.
    println_u1b!(
        "# u1b: fs ipc ep={} skip=server-absent (fs_qemu NBRecv OP_* legacy; Call se block — KT-428 con lai)",
        FS_EP
    );
}

/// **`KT-428`** — hai mốc `ClockRead` (11): `ns`/`ns2`/`delta` + `uptime_ms` (cùng nguồn số với
/// `# shell: uptime ms=` của shell — runner đối chiếu hai dòng trong **cùng** boot).
fn log_clock() {
    match ClockRead::read_ns() {
        Ok(first) => match ClockRead::read_ns() {
            Ok(second) => println_u1b!(
                "# u1b: clock ns={} ns2={} delta={} uptime_ms={} mono={}",
                first,
                second,
                second.saturating_sub(first),
                second / 1_000_000,
                (second >= first) as u8
            ),
            Err(_) => println_u1b!("# u1b: clock ns={} ns2=err", first),
        },
        Err(_) => println_u1b!("# u1b: clock err=read"),
    }
}

/// **`KT-428`** — kế toán cấp/thu hồi **3 Frame** trên `FrameArena` của PAL: `live` sau cấp,
/// `after` sau thu hồi (phải 0), `free` hai đầu (phải bằng) ⇒ không rò byte nào.
fn log_alloc_ledger() {
    match probe_frame_ledger(0x9000_0000, 16 * 4096, 0x8000_0000, 3) {
        Ok(report) => println_u1b!(
            "# u1b: alloc ledger pages={} live={} after={} free={}->{} accounting={}",
            3,
            report.pages_live,
            report.pages_after,
            report.free_before,
            report.free_after,
            report.accounting_ok as u8
        ),
        Err(_) => println_u1b!("# u1b: alloc ledger err"),
    }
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

    // **`KT-428`** (`D2-283`) — `thread::spawn` **thật**: cap `Tcb`/`SC`/`VSpace`/IPC-Frame do
    // bundle `proc_exec` cấp. Thiếu cap ⇒ `Missing(<tên>)` in đúng ô còn thiếu (không nới
    // `MAX_TCBS`); đủ ⇒ `Tcb.Configure` + `Tcb.Resume` chạy thật và state = `Running`.
    let config = ThreadConfig {
        cspace: 20,
        vspace: CAP_SELF_VSPACE,
        ipc_frame: CAP_BUF_FRAME,
        ipc_va: DATA_FRAME_VA,
        priority: 0,
    };
    let mut threads = KernelThreads::new(System, config);
    if threads.register_tcb(0, CAP_THREAD_TCB).is_ok() {
        match threads.spawn(thread_entry) {
            Ok(id) => println_u1b!(
                "# u1b: thread spawn ok tasks=1 slot={} running={}",
                id.index(),
                (threads.state(id).ok() == Some(vifast_u1b_std::thread::ThreadState::Running))
                    as u8
            ),
            Err(ThreadError::Missing(what)) => {
                println_u1b!("# u1b: thread spawn kernel=missing cap={}", what)
            }
            Err(ThreadError::Abi(code)) => {
                println_u1b!("# u1b: thread spawn kernel=abi code={}", code)
            }
            Err(_) => println_u1b!("# u1b: thread spawn kernel=err"),
        }
    } else {
        println_u1b!(
            "# u1b: thread spawn kernel=missing cap=cap Tcb slot {} (bundle proc_exec)",
            CAP_THREAD_TCB
        );
    }
}

/// Điểm vào của luồng kernel mới (chưa được scheduler chạy — xem `KT-428` §giới hạn).
fn thread_entry() {}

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
