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
//! # fs: ipc stats mode=blocking calls=1 turns=0 err=Abi(5) reply=1 ok=1
//! # u1b: fs ipc open=ok fd=1 ep=7 write=12 read=12 match=1
//! # fs: ipc stats calls=6 turns=6 avg_x100=100
//! # u1b: file big write=4096 read=4096 match=1 chunks=8
//! # u1b: file big eof read=0 ok=1
//! # u1b: fs ipc absent slot=18 err=InvalidCapability ok=1
//! # u1b: fs ipc badcap cap=20 err=InvalidCapability ok=1
//! # u1b: file big badcap write err=InvalidCapability ok=1
//! # u1b: fs ipc fds open=16 err=Busy ok=1
//! # fs: ipc stats mode=silent calls=1 turns=200 budget=200 elapsed_ms=≈2000 err=TimedOut ok=1
//! # u1b: mutex kernel_lock=4 value=4
//! # u1b: thread coop tasks=2 turns=2 waits=1 values=5,6 total=6
//! # u1b: thread spawn ok tasks=1 slot=0 running=1
//! # u1b: thread join ok tasks=1 value=42
//! # u1b: thread join twice err=BadState ok=1
//! # u1b: done
//! ```
//!
//! # Ngân sách trang của ảnh (`MAX_MAPPINGS = 64`)
//!
//! **`KT-428`/`KT-429`** — đo lại ngân sách: lúc `exec` VM đã giữ **42/64** mapping (đo ở dòng
//! `# product exec bundle: … mappings=`), nên ảnh mới chỉ được ≤ **8 trang** (ảnh + stack 1 +
//! IPC buffer 1) — `new_pages=10`, `check=1`. Trần này là lý do `format!` (tiện ích fmt, không
//! phải PAL) **không** có trong **bin**; `File`/`Dir` **có** (bằng chứng QEMU của client
//! `fs.vidl` nói với **server thật**), còn loopback `MockFs` **đã bỏ khỏi ảnh** (`KT-429`: chỉ
//! host test dùng) và bản `Heap` trên `PageSource` cũng chỉ chạy ở host.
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
use vifast_u1b_std::fs::{Fs, FsError, IpcMode, KernelIpc, REPLY_EP};
use vifast_u1b_std::println_u1b;
use vifast_u1b_std::thread::{
    Coop, CoopFutex, CoopStep, Futex, KernelFutex, KernelThreads, Mutex, System, TaskCtx,
    ThreadConfig, ThreadError,
};

/// Ô endpoint FS của ảnh (`ns_layout::ROWS` slot 7) — bản sao **có canh** của `ep::FS`; `KT-425`
/// (namesrv) chưa merge nên client giữ endpoint tĩnh như hiện tại.
const FS_EP: u64 = 7;

// **`KT-428`** (`D2-283`) — ô cap bundle do `proc_exec::bundle_exec_caps` cấp **sau** `Tcb.Exec`
// (ảnh mới có VSpace mới nên cap phải cấp lúc đó, không phải cap boot). Các hằng dưới đây là
// **bản sao** có canh của `proc_exec::EXEC_*` (cùng khuôn `check-boot-abi.py`); `KT-429` dời
// buffer 41 → **49** và IPC buffer 40 → **50** vì `/nvmesrv.elf` dùng 40/41 làm ô nháp `Retype`.
const CAP_SELF_VSPACE: u64 = 35;
const CAP_BUF_FRAME: u64 = 49;
const CAP_THREAD_TCB: u64 = 42;
/// VA ảnh PAL map Frame buffer dữ liệu (`proc_exec::DATA_FRAME_VA`).
const DATA_FRAME_VA: u64 = 0x4008_0000;
/// Cỡ Frame buffer của bundle (`Frame` 4 KiB — `Untyped.Retype(…, 12)`).
const BUF_FRAME_BYTES: usize = 4096;
/// Ô cap **trống** trong cspace của ảnh — ca âm "server vắng": `NBSend` vào ô trống trả
/// `InvalidCapability` (1) **ngay**, không qua IPC, không treo.
///
/// **63** = ô cuối của root cnode 64 ô: ảnh `exec` thừa hưởng cap boot (≤ 39), endpoint
/// `ep::*` (≤ 48) và bundle `KT-429` (49/50). **Không** dùng ô 18: đó là kênh `exec` của
/// shell — gửi vào đó thì kernel *nhận* rồi trả lỗi `err=15` (đo được, không phải ca "vắng").
const EMPTY_CAP_SLOT: u64 = 63;
/// Ô cap **không phải Frame** (CNode self, `proc_abi::SLOT_CSPACE`) — ca âm "buffer cap sai":
/// server trả `ERR + InvalidCapability` (1).
const NON_FRAME_CAP: u64 = 20;
/// Đường dẫn tệp của PoC — `open` của `fs.vidl` là **O_CREAT** nên tệp có thể chưa tồn tại.
const DEMO_FILE: &[u8] = b"/u1b-demo.txt";
/// **`KT-442`** — tệp lớn của ca buffer > `MAX_IO` (4 KiB = **8 lô** × 512 B).
const BIG_FILE: &[u8] = b"/u1b-big.txt";
/// Số byte của ca tệp lớn — cố định để dòng evidence `write=4096 read=4096 chunks=8` có neo.
const BIG_FILE_BYTES: usize = 4096;
/// Trần fd của `fssrv` (`fssrv::MAX_FDS = 16`) — **bản sao có canh** cho ca âm "fd quá bảng".
const MAX_FDS: u32 = 16;

/// **`KT-438`** — ngân sách **thu nhỏ có khai báo** cho phép đo "server im" trên QEMU:
/// production vẫn là `fs::REPLY_BUDGET = 200_000` (không đổi); 200k vòng `Yield` vượt thời gian
/// boot của runner nên phép đo dùng một ngân sách nhỏ để chứng minh **cơ chế** cạn ngân sách ⇒
/// `TimedOut`.
///
/// **`KT-447`** (`D2-314`) hạ **2000 → 200** vì **đo được** hệ quả của `Call` chặn: `fs_qemu` nay
/// **ngủ** trong `Recv` khi rảnh (thay vì poll `NBRecv` + `Yield`) nên mỗi `Yield` của client
/// **không còn TCB sẵn sàng** để đổi lượt ⇒ chờ trọn một tick 10 ms. Đo được: 2000 vòng =
/// `elapsed_ms=20359` (20,4 s ảo; trước `KT-447` là 6669 ms vì server polling đổi lượt liên tục)
/// ⇒ vượt cửa chờ của runner. 200 vòng ≈ 2 s ảo, vẫn **xa** mọi độ trễ server thật (0 vòng ở chế
/// độ mặc định `blocking`) và vẫn chứng minh đúng cơ chế cạn ngân sách. Ngân sách **giảm**, không
/// nới; `fs::REPLY_BUDGET` (production) không đổi.
const REPLY_PROBE_BUDGET: u32 = 200;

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
    // **`KT-471`** (`D2-321`, Tường #2a) — luồng U-mode `loop {}` **vô hạn, 0 syscall**: chứng
    // minh ngắt timer cắt lượt **thật** rồi OS vẫn sống (trước `KT-471` dòng `spin alive` không
    // bao giờ in và ảnh bị watchdog `PANIC`).
    log_spin();
    println_u1b!("# u1b: done");
}

/// **`KT-429`** (`D2-286`) — client `fs.vidl` nói với **server thật** (`fs_qemu`), không loopback:
///
/// 1. **map Frame buffer** của bundle (cap [`CAP_BUF_FRAME`]) vào VSpace của ảnh tại
///    [`DATA_FRAME_VA`] — `DmaRegion::map_from_cap` = `Frame.Map` + `Frame.GetAddress`, **một**
///    mapping (trần `MAX_MAPPINGS` là hằng cứng — đo ở dòng `# product exec bundle:`);
/// 2. `open`/`write`/`close` rồi `open`/`read`/`close` trên `/u1b-demo.txt` **của đĩa thật**,
///    in `# fs: ipc stats calls=… turns=…` (**`KT-438`**: số request + vòng chờ đã đo);
/// 3. ba ca âm **có tên**, không treo: server vắng (ô cap trống), buffer cap sai (ô cap không
///    phải `Frame`), fd quá bảng (`MAX_FDS + 1` lần `open`);
/// 4. **`KT-438`** — hai phép đo IPC: `Call` chặn tới server thật (kết quả **đo được**: chưa
///    dùng được vì server không có reply cap) và ca "server im" cạn `REPLY_BUDGET`
///    ⇒ `TimedOut` **có tên** (không treo).
///
/// `MockFs` (loopback) **đã bỏ khỏi ảnh QEMU**: nó chỉ còn là mock của host test, đúng kế hoạch
/// trang của `KT-428`/`KT-429` (ảnh `exec` chỉ được ≈ 8 trang).
fn log_fs() {
    // (0) **`KT-438`** — đo `Call` chặn **trước** mọi request khác: vùng nhận IPC của TCB còn
    //     trống nên phép đo tất định; reply thừa (server vẫn thi hành request rồi `NBSend`) được
    //     vét sạch trước ca dương.
    probe_blocking_call();

    // (1) Buffer cap → mapping **một** trang: đây là `Frame` của bundle, do ảnh tự map (bundle
    //     không thêm mapping nào). Lỗi ⇒ in lý do và bỏ phần IPC (không đoán dữ liệu).
    let mapped = vifast_rt::DmaRegion::map_from_cap(
        CAP_SELF_VSPACE,
        CAP_BUF_FRAME,
        DATA_FRAME_VA as usize,
        BUF_FRAME_BYTES,
    );
    let mut window = match mapped {
        Ok((region, pa)) => vifast_rt::DmaBuf::new(region, 0, BUF_FRAME_BYTES, pa).ok(),
        Err(error) => {
            println_u1b!("# u1b: fs ipc map err={:?}", error);
            None
        }
    };
    let mut fs = match window.as_mut() {
        Some(buf) => Fs::new(
            KernelIpc::with_window(buf.as_mut_slice()),
            FS_EP,
            CAP_BUF_FRAME,
        ),
        None => Fs::new(KernelIpc::new(REPLY_EP), FS_EP, CAP_BUF_FRAME),
    };

    // (2) Ca dương: ghi rồi đọc lại **cùng** tệp qua server (byte so khớp từng byte).
    let payload: &[u8] = b"u1b-pal-data";
    let mut fd = 0u32;
    let mut written = 0usize;
    if let Ok(mut file) = fs.file(DEMO_FILE) {
        fd = file.fd();
        if let Ok(count) = file.write(payload) {
            written = count;
        }
        let _ = file.close();
    }
    let mut read = 0usize;
    let mut matched = false;
    if written == payload.len() {
        let mut buffer = [0u8; 32];
        if let Ok(mut file) = fs.file(DEMO_FILE) {
            if let Ok(count) = file.read(&mut buffer) {
                read = count;
                matched = count == payload.len() && &buffer[..count] == payload;
            }
            let _ = file.close();
        }
    }
    println_u1b!(
        "# u1b: fs ipc open=ok fd={} ep={} write={} read={} match={}",
        fd,
        FS_EP,
        written,
        read,
        matched as u8
    );
    // **`KT-438`** — số đo IPC của đúng luồng `open+write+close, open+read+close` (6 request):
    // `calls` = request, `turns` = vòng `NBRecv`/`Yield` đã chờ, `avg_x100` = turns/calls × 100.
    let stats = fs.stats();
    println_u1b!(
        "# fs: ipc stats calls={} turns={} avg_x100={}",
        stats.calls,
        stats.turns,
        stats.avg_turns_x100()
    );

    // (2b) **`KT-442`** — tệp **lớn**: `File::write`/`File::read` nhận buffer 4 KiB **liền mạch**
    //      (client tự chia 8 lô 512 B theo `off`; `fs.vidl`/`MAX_IO` không đổi). Buffer nằm trên
    //      **heap** (ảnh `exec` chỉ có 1 trang stack — lý do `MAX_IO` bị hạ ở `KT-428`).
    log_big_file(&mut fs);

    // (3a) Ca âm — **server vắng**: ô cap **trống** trong cspace của ảnh ⇒ `NBSend` trả
    //      `InvalidCapability` (1) ngay tại kernel, không chờ, không treo.
    let mut absent = Fs::new(KernelIpc::new(REPLY_EP), EMPTY_CAP_SLOT, CAP_BUF_FRAME);
    let absent_err = match absent.open(DEMO_FILE) {
        Err(FsError::Abi(code)) if code == 1 => {
            println_u1b!(
                "# u1b: fs ipc absent slot={} err=InvalidCapability ok=1",
                EMPTY_CAP_SLOT
            );
            true
        }
        Err(_) => false,
        Ok(_) => false,
    };
    if !absent_err {
        println_u1b!(
            "# u1b: fs ipc absent slot={} err=other ok=0",
            EMPTY_CAP_SLOT
        );
    }

    // (3b) Ca âm — **buffer cap sai**: ô cap không phải `Frame` (CNode self) ⇒ server không map
    //      được, trả `ERR + InvalidCapability` (1) — client nhận mã có tên, không nhận dữ liệu.
    let mut badcap = Fs::new(KernelIpc::new(REPLY_EP), FS_EP, NON_FRAME_CAP);
    match badcap.read(fd, 0, &mut [0u8; 8]) {
        Err(FsError::Abi(code)) if code == 1 => {
            println_u1b!(
                "# u1b: fs ipc badcap cap={} err=InvalidCapability ok=1",
                NON_FRAME_CAP
            )
        }
        Err(_) => println_u1b!("# u1b: fs ipc badcap cap={} err=other ok=0", NON_FRAME_CAP),
        Ok(_) => println_u1b!("# u1b: fs ipc badcap cap={} err=none ok=0", NON_FRAME_CAP),
    }

    // (3b2) **`KT-442`** — ca âm **ghi** khi FS không phục vụ buffer: `open` (0 cap) vẫn qua,
    //       nhưng `write` mang cap sai ⇒ server trả `ERR + InvalidCapability` (1) **có tên**;
    //       `write_file` vẫn `close` fd (không bỏ fd) và **không** giả vờ thành công.
    match badcap.write_file(BIG_FILE, b"x") {
        Err(FsError::Abi(code)) if code == 1 => {
            println_u1b!("# u1b: file big badcap write err=InvalidCapability ok=1")
        }
        Err(error) => println_u1b!("# u1b: file big badcap write err={} ok=0", error.name()),
        Ok(_) => println_u1b!("# u1b: file big badcap write err=none ok=0"),
    }

    // (3c) Ca âm — **fd quá bảng**: mở `MAX_FDS + 1` lần ⇒ lần cuối `Busy` (14), đúng `fs.vidl`.
    let mut opened = 0u32;
    let mut last = 0u64;
    let mut index = 0u32;
    while index <= MAX_FDS {
        match fs.open(DEMO_FILE) {
            Ok(_) => opened += 1,
            Err(FsError::Abi(code)) => last = code,
            Err(_) => last = u64::MAX,
        }
        index += 1;
    }
    if opened == MAX_FDS && last == 14 {
        println_u1b!("# u1b: fs ipc fds open={} err=Busy ok=1", opened);
    } else {
        println_u1b!("# u1b: fs ipc fds open={} err={} ok=0", opened, last);
    }

    // (4) **`KT-438`** — ca âm **có tên**: endpoint **hợp lệ** nhưng **không có ai phục vụ**
    //     (`ep::REPLY` không có tiến trình `Recv`). Client gửi rồi chờ trên `ep::FS`; hết
    //     `REPLY_BUDGET` vòng ⇒ `TimedOut` (không treo boot, không nhận dữ liệu giả).
    //
    //     Chạy **cuối** mục FS: request của ca này nằm lại hàng `ep::REPLY` (không ai đọc) nên
    //     không được làm lệch các ca phía trên. Thời gian đo bằng `ClockRead` (syscall 11) để
    //     biết chi phí thật của một vòng chờ trên QEMU.
    // **`KT-447`** — ca âm này **phải** giữ đường `Bounded` (mặc định nay là `Blocking`): nó đo
    // `TimedOut` sau `REPLY_PROBE_BUDGET` vòng `NBRecv`, tức đường duy nhất còn phát hiện được
    // "server vắng/im" mà không treo. `Call` chặn ở đây sẽ **treo** (không ai `Recv` `ep::REPLY`).
    let mut silent = Fs::new(
        KernelIpc::new(FS_EP)
            .with_mode(IpcMode::Bounded)
            .with_budget(REPLY_PROBE_BUDGET),
        REPLY_EP,
        CAP_BUF_FRAME,
    );
    let start_ns = ClockRead::read_ns().unwrap_or(0);
    let silent_outcome = silent.open(DEMO_FILE);
    let elapsed_ms = ClockRead::read_ns()
        .unwrap_or(start_ns)
        .saturating_sub(start_ns)
        / 1_000_000;
    let silent_stats = silent.stats();
    match silent_outcome {
        Err(error) if error.name() == "TimedOut" => println_u1b!(
            "# fs: ipc stats mode=silent calls={} turns={} budget={} elapsed_ms={} err={} ok=1",
            silent_stats.calls,
            silent_stats.turns,
            REPLY_PROBE_BUDGET,
            elapsed_ms,
            error.name()
        ),
        Err(error) => println_u1b!(
            "# fs: ipc stats mode=silent calls={} turns={} budget={} elapsed_ms={} err={}({}) ok=0",
            silent_stats.calls,
            silent_stats.turns,
            REPLY_PROBE_BUDGET,
            elapsed_ms,
            error.name(),
            error.abi()
        ),
        Ok(_) => println_u1b!(
            "# fs: ipc stats mode=silent calls={} turns={} budget={} elapsed_ms={} err=none ok=0",
            silent_stats.calls,
            silent_stats.turns,
            REPLY_PROBE_BUDGET,
            elapsed_ms
        ),
    }
}

/// **`KT-442`** — ca **tệp lớn**: ghi 4 KiB rồi đọc lại so **từng byte** qua server thật.
///
/// `File::write`/`File::read` nhận buffer > `MAX_IO` (512 B) và chia **lô nội bộ** theo `off`
/// tăng dần (khung dây/`fs.vidl` không đổi). `chunks` in ra là số message `write` **đo được**
/// (`IpcStats.calls` sau − trước, trừ `open` + `close`) — không suy từ hằng số.
///
/// Hai ca âm in dòng riêng (mỗi dòng một khẳng định):
/// * đọc **quá** EOF ⇒ `0` byte, **không** lỗi (quy ước `File::read`);
/// * ghi khi FS **không phục vụ** buffer (cap sai) ⇒ `InvalidCapability` **có tên** — không giả
///   vờ thành công (dòng in ở nhánh `badcap` của [`log_fs`]).
fn log_big_file(fs: &mut Fs<KernelIpc<'_>>) {
    // Buffer trên **heap** (ảnh `exec` chỉ có 1 trang stack): Vec 4 KiB vừa arena 8 KiB.
    let mut data: Vec<u8> = Vec::with_capacity(BIG_FILE_BYTES);
    for index in 0..BIG_FILE_BYTES {
        data.push(((index * 7 + 3) & 0xFF) as u8);
    }
    let calls_before = fs.stats().calls;
    let mut written = 0usize;
    if let Ok(mut file) = fs.file(BIG_FILE) {
        if let Ok(count) = file.write(&data) {
            written = count;
        }
        let _ = file.close();
    }
    // `open` + `close` mỗi lượt **một** request; phần còn lại là số lô `write` thật.
    let chunks = fs
        .stats()
        .calls
        .saturating_sub(calls_before)
        .saturating_sub(2);
    let mut read = 0usize;
    let mut matched = false;
    let mut eof_ok = false;
    if written == BIG_FILE_BYTES {
        for byte in data.iter_mut() {
            *byte = 0;
        }
        if let Ok(mut file) = fs.file(BIG_FILE) {
            if let Ok(count) = file.read(&mut data[..]) {
                read = count;
                matched = read == BIG_FILE_BYTES
                    && data
                        .iter()
                        .enumerate()
                        .all(|(index, byte)| *byte == ((index * 7 + 3) & 0xFF) as u8);
            }
            // Đọc **quá** EOF: `0` byte, **không** lỗi.
            let mut tail = [0u8; 8];
            eof_ok = file.read(&mut tail) == Ok(0);
            let _ = file.close();
        }
    }
    if written == BIG_FILE_BYTES && read == BIG_FILE_BYTES && matched && chunks == 8 {
        println_u1b!(
            "# u1b: file big write={} read={} match=1 chunks={}",
            written,
            read,
            chunks
        );
    } else {
        println_u1b!(
            "# u1b: file big write={} read={} match={} chunks={} ok=0",
            written,
            read,
            matched as u8,
            chunks
        );
    }
    if eof_ok {
        println_u1b!("# u1b: file big eof read=0 ok=1");
    } else {
        println_u1b!("# u1b: file big eof read=err ok=0");
    }
}

/// **`KT-438`** → **`KT-447`** — một `Call` **chặn** thật tới `fs_qemu` và **kết quả reply**.
///
/// `KT-438` đo ở đây `BadReply` (rig **thiếu** `Reply` cap ⇒ kernel `Cancelled` (15), client đọc
/// vùng nhận cũ). `KT-447` cấp `Reply` cap ở rig `proc_fs_srv` (ô 33) và `fs_qemu` `Recv` kèm
/// reply slot ⇒ `Call` nay **có** reply thật: `read` fd=0 bị server từ chối **có tên**
/// (`fs.vidl` trả `ERR` + mã ABI), và số vòng chờ `turns` = **0** (không `NBRecv`/`Yield`).
///
/// Dòng in là **bằng chứng nghiệm thu**: `# fs: ipc stats mode=blocking … turns=0 … ok=1`.
/// `Ok(_)` ⇒ ca âm (fd=0) **không** bị từ chối = server trả dữ liệu giả ⇒ `ok=0` (không đoán).
fn probe_blocking_call() {
    let mut call_fs = Fs::new(
        KernelIpc::new(REPLY_EP).with_mode(IpcMode::Blocking),
        FS_EP,
        CAP_BUF_FRAME,
    );
    // `read` fd=0: fd không hợp lệ ở server ⇒ dù server thi hành cũng **không** đổi trạng thái
    // (không cấp fd, không ghi byte) — phép đo không phá ca dương.
    let mut probe = [0u8; 8];
    let outcome = call_fs.read(0, 0, &mut probe);
    let stats = call_fs.stats();
    let mode = call_fs.ipc().mode().name();
    match outcome {
        // Ca **đúng** của `KT-447`: reply về qua reply cap, mang mã ABI của fd sai.
        Err(error) if error.abi() != 0 && stats.turns == 0 => println_u1b!(
            "# fs: ipc stats mode={} calls={} turns={} err={}({}) reply=1 ok=1",
            mode,
            stats.calls,
            stats.turns,
            error.name(),
            error.abi()
        ),
        // Reply về nhưng **không** có mã ABI (label/length sai) ⇒ fail-closed, ghi số thật.
        Err(error) => println_u1b!(
            "# fs: ipc stats mode={} calls={} turns={} err={}({}) reply=1 ok=0",
            mode,
            stats.calls,
            stats.turns,
            error.name(),
            error.abi()
        ),
        // Không lỗi ⇒ server trả **dữ liệu** cho fd=0: ca âm hỏng, không giả vờ xanh.
        Ok(_) => println_u1b!(
            "# fs: ipc stats mode={} calls={} turns={} err=none stale=1 ok=0",
            mode,
            stats.calls,
            stats.turns
        ),
    }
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
    //
    // **`KT-434`** — rồi `join` **thật**: vòng `proc_rt` cấp một lượt cho TCB dự phòng của bundle
    // khi nó `Running`, luồng con chạy tới `Exit`, `join` poll cờ exit rồi thu hồi slot. Ca âm
    // **join hai lần** phải trả lỗi **có tên** (`BadState`), không treo, không trả giá trị cũ.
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
            Ok(id) => {
                println_u1b!(
                    "# u1b: thread spawn ok tasks=1 slot={} running={}",
                    id.index(),
                    (threads.state(id).ok() == Some(vifast_u1b_std::thread::ThreadState::Running))
                        as u8
                );
                match threads.join(id) {
                    Ok(value) => {
                        println_u1b!("# u1b: thread join ok tasks=1 value={value}");
                        match threads.join(id) {
                            Err(ThreadError::BadState) => {
                                println_u1b!("# u1b: thread join twice err=BadState ok=1")
                            }
                            Err(error) => {
                                println_u1b!("# u1b: thread join twice err={} ok=0", error.name())
                            }
                            Ok(_) => println_u1b!("# u1b: thread join twice err=none ok=0"),
                        }
                    }
                    Err(error) => {
                        println_u1b!("# u1b: thread join err={} ok=0", error.name())
                    }
                }
            }
            Err(ThreadError::Missing(what)) => {
                println_u1b!("# u1b: thread spawn kernel=missing cap={}", what)
            }
            Err(ThreadError::Abi(code)) => {
                println_u1b!("# u1b: thread spawn kernel=abi code={}", code)
            }
            Err(error) => println_u1b!("# u1b: thread spawn kernel=err name={}", error.name()),
        }
    } else {
        println_u1b!(
            "# u1b: thread spawn kernel=missing cap=cap Tcb slot {} (bundle proc_exec)",
            CAP_THREAD_TCB
        );
    }
}

/// **`KT-471`** — `spin` thread: `loop {}` **vô hạn, 0 syscall** (không `Exit`, không `Yield`,
/// không `Recv`) — đúng mẫu tấn công "một tiến trình treo cứng cả OS" mà ngắt timer preemption
/// phải chặn. Không có `unsafe`, không đọc/ghi bộ nhớ: chỉ `spin_loop`.
fn spin_entry() {
    loop {
        core::hint::spin_loop();
    }
}

/// **`KT-471`** — spawn luồng `spin` trên **cùng** TCB dự phòng của bundle `proc_exec` (sau khi
/// luồng `KT-434` đã `join` xong), in bằng chứng rồi **nhường CPU**: luồng `loop {}` chạy trước,
/// nên dòng `spin alive` chỉ xuất hiện nếu ngắt timer **cắt lượt thật**.
fn log_spin() {
    let config = ThreadConfig {
        cspace: 20,
        vspace: CAP_SELF_VSPACE,
        ipc_frame: CAP_BUF_FRAME,
        ipc_va: DATA_FRAME_VA,
        priority: 0,
    };
    // Phiên `KernelThreads` **mới**: cùng cap TCB dự phòng, trạng thái khe sạch (luồng trước đã
    // `join`) — không đụng bảng của phiên `KT-434`.
    let mut threads = KernelThreads::new(System, config);
    if threads.register_tcb(0, CAP_THREAD_TCB).is_err() {
        println_u1b!("# u1b: spin spawn kernel=missing cap=cap Tcb");
        return;
    }
    match threads.spawn(spin_entry) {
        Ok(_) => {
            println_u1b!("# u1b: spin spawn ok loop=1 syscalls=0");
            let mut sys = System;
            let _ = vifast_u1b_std::thread::Syscalls::yield_now(&mut sys);
            println_u1b!("# u1b: spin alive ok");
        }
        Err(ThreadError::Missing(what)) => {
            println_u1b!("# u1b: spin spawn kernel=missing cap={}", what)
        }
        Err(ThreadError::Abi(code)) => {
            println_u1b!("# u1b: spin spawn kernel=abi code={}", code)
        }
        Err(error) => println_u1b!("# u1b: spin spawn kernel=err name={}", error.name()),
    }
}

/// Exit code mà luồng con trả qua `join` (hằng **có tên**, đối chiếu ở `vishell.sh`).
const THREAD_CODE: u32 = 42;

/// Điểm vào của luồng kernel mới — **chạy thật** từ `KT-434`: `proc_rt` cấp một lượt ngắn cho
/// TCB dự phòng của bundle, `Tcb.Resume` đã nạp `sepc` = hàm này. Ghi exit code vào bảng chia sẻ
/// của PAL rồi `Exit` (không quay lại) — `join` của cha đọc đúng giá trị đó.
fn thread_entry() {
    let mut sys = System;
    let _ = vifast_u1b_std::thread::exit_current(
        &mut sys,
        vifast_u1b_std::thread::ThreadId::FIRST,
        THREAD_CODE,
    );
    vifast_user_abi::exit(u64::from(THREAD_CODE));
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
