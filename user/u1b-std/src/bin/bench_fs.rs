// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-445`** (`D2-313`) — phép đo **thông lượng client `fs.vidl`**: ghi **64 KiB** rồi đọc lại
//! **64 KiB** theo lô **512 B** (128 lô mỗi chiều) trên ảnh `product-all` thật, chạy dưới QEMU
//! `-icount shift=6` (cùng khung `D2-74` mà `ktest.sh` dùng) để phép đo **tái lập được**:
//!
//! ```text
//! # fs bench: plan bytes=65536 chunk=512 chunks=128 mode=blocking icount=1
//! # fs bench: write bytes=65536 chunks=128 turns=… ns=… ms=… thr_kb_s=… ok=1
//! # fs bench: read bytes=65536 chunks=128 turns=… ns=… ms=… thr_kb_s=… ok=1
//! # fs: ipc stats mode=blocking calls=… turns=0 ok=1
//! # fs bench: verify bytes=65536 match=1 stat=65536 chunks_write=128 chunks_read=128 ok=1
//! # fs bench: bytes=65536 chunks=128 ms=… thr_kb_s=… ok=1
//! # fs bench: done
//! ```
//!
//! # Số đo là gì, không là gì
//!
//! * `chunks` = số message `write`/`read` **đo được** từ [`Fs::stats`] (`IpcStats.calls` sau −
//!   trước, không trừ hằng số nào): 65536 B / 512 B = **128**. Đây là **số chính** của phép đo
//!   (theo lô, không suy từ hằng).
//! * `turns` = số vòng `NBRecv` **Busy** + `Yield` đã chờ (cùng nguồn `IpcStats.turns`).
//! * `ns` = hiệu hai mốc `ClockRead` (syscall 11) **ngay trước lô đầu và ngay sau lô cuối** —
//!   dưới `-icount shift=6`, đồng hồ ảo tiến theo **số lệnh đã thi hành** (64 ns/lệnh), nên con
//!   số **không** phụ thuộc tải của máy đo. `open`/`close`/`sync` **không** nằm trong vòng đo.
//! * `thr_kb_s` của từng dòng `write`/`read` = 64 KiB / `ns` (một chiều). Dòng tổng
//!   `# fs bench: bytes=… chunks=… ms=… thr_kb_s=… ok=1` cộng **cả hai** chiều: `ms` = write+read,
//!   `thr_kb_s` = 128 KiB / tổng `ns` (một vòng ghi-rồi-đọc 64 KiB).
//!
//! # Vì sao lô 512 B, không phải buffer 64 KiB
//!
//! `MAX_IO = 512 B` là trần **một message** của `fs.vidl` (`KT-428`/`KT-442`, không đổi ở đây).
//! Ảnh `exec` chỉ có **1 trang stack** + heap 8 KiB nên buffer liền 64 KiB không tồn tại được;
//! phép đo vì thế phát **đúng** 128 message 512 B (cùng đường dây mà `File::write(&[u8; 65536])`
//! sẽ phát — `KT-442` đã chứng minh chia lô nội bộ; host test của `fs.rs` kiểm đúng 128 lô).
//!
//! # Chế độ IPC
//!
//! **`KT-447`** (`D2-314`) — mặc định nay là **`IpcMode::Blocking`** (`Call` chặn): rig
//! `proc_fs_srv` cấp `Reply` cap ở ô 33 và `fs_qemu` `Recv` kèm reply slot, nên client **ngủ**
//! trong kernel tới khi có reply ⇒ `turns = 0` (0 vòng `NBRecv`). Dòng
//! `# fs: ipc stats mode=… calls=… turns=… ok=1` in **đúng** chế độ kênh (`KernelIpc::mode()`)
//! và số vòng chờ đo được — đây là bằng chứng A/B với mốc `KT-445` (`mode=bounded`, `turns≈132`
//! mỗi chiều vì client phải poll `ep::REPLY`).
//!
//! # Không `unsafe`, không `unwrap`
//!
//! Thân tệp **0 `unsafe`** (chỉ `#[no_mangle]` của `_start` là unsafe *attribute* — cùng khuôn
//! `u1b-demo.rs`, `#![allow(unsafe_code)]` đúng một chỗ) và **0 `unwrap`/`expect`**: mọi nhánh
//! lỗi in `ok=0` **có tên** (`error=open|clock|write|short|read|mismatch|sync|close`), không panic.
//! 0 cấp phát: buffer 512 B nằm trên stack, 0 `Vec`/`String`.

#![no_std]
#![no_main]
#![deny(unsafe_code)]

extern crate vifast_rt;
extern crate vifast_u1b_std;
extern crate vifast_user_abi;

use vifast_u1b_std::clock::ClockRead;
use vifast_u1b_std::fs::{Fs, IpcMode, KernelIpc};
use vifast_u1b_std::println_u1b;

/// Ô endpoint FS của ảnh (`ns_layout::ROWS` slot 7) — bản sao **có canh** của `ep::FS`, cùng giá
/// trị `u1b-demo.rs` dùng (không phải cửa ABI mới).
const FS_EP: u64 = 7;
/// Ô cap **VSpace của chính ảnh** do bundle `proc_exec` cấp (`EXEC_SELF_VSPACE`).
const CAP_SELF_VSPACE: u64 = 35;
/// Ô cap **Frame buffer dữ liệu** của bundle (`proc_exec::EXEC_BUF_FRAME`, `KT-429`).
const CAP_BUF_FRAME: u64 = 49;
/// VA ảnh tự map Frame buffer (`proc_exec::DATA_FRAME_VA`).
const DATA_FRAME_VA: u64 = 0x4008_0000;
/// Cỡ Frame buffer của bundle (`Frame` 4 KiB).
const BUF_FRAME_BYTES: usize = 4096;
/// Lô **một message** — đúng trần `fs.vidl`/`MAX_IO` (không nới).
const CHUNK_BYTES: usize = 512;
/// Số lô mỗi chiều: 64 KiB / 512 B = 128.
const CHUNKS: usize = 128;
/// Tổng byte mỗi chiều: **giữ đúng** 65.536 (neo của dòng evidence).
const BENCH_BYTES: usize = CHUNK_BYTES * CHUNKS;
/// Tệp đo trên đĩa FS (0 cấp phát; đường dẫn ≤ `PATH_MAX` = 24 B).
const BENCH_FILE: &[u8] = b"/bench-fs.dat";
/// Cửa sổ nhận IPC 4 CPTR khác nhau — kernel từ chối window toàn 0 (`u1b-demo.rs` dùng cùng ô).
const RECV_WINDOW: [u64; 4] = [15, 16, 17, 19];

// Hai bất biến của phép đo khoá bằng **máy**, không bằng comment: sai một hằng là lỗi biên dịch.
const _: () = assert!(CHUNK_BYTES == 512);
const _: () = assert!(CHUNKS == 128);
const _: () = assert!(BENCH_BYTES == 65_536);

/// `#[global_allocator]` — `BumpAlloc` của `vifast-rt` (shim `unsafe` trong danh sách đóng
/// `D2-17`/`D2-253`; phép đo này **không** cấp phát byte nào).
#[global_allocator]
static ALLOC: vifast_rt::BumpAlloc = vifast_rt::BumpAlloc;

#[allow(unsafe_code)]
#[no_mangle]
pub extern "C" fn _start() -> ! {
    // Hợp đồng `_start` của mọi ELF U-mode: IPC buffer init **trước** syscall IPC đầu tiên.
    vifast_user_abi::init_ipc_buffer();
    run();
    vifast_user_abi::exit(0)
}

/// Kết quả **một** chiều đo (ghi hoặc đọc 128 lô 512 B).
struct Pass {
    /// Byte client nhận/ghi thành công trên đường dây.
    bytes: usize,
    /// Số message `write`/`read` **đo được** (`IpcStats.calls` quanh đúng vòng lô).
    chunks: u32,
    /// Số vòng chờ `NBRecv` (`IpcStats.turns` quanh đúng vòng lô).
    turns: u32,
    /// Thời gian ảo (ns) của đúng vòng lô.
    ns: u64,
    /// `"none"` = sạch; ngược lại là tên lỗi **có tên**.
    error: &'static str,
}

impl Pass {
    const fn new() -> Self {
        Self {
            bytes: 0,
            chunks: 0,
            turns: 0,
            ns: 0,
            error: "none",
        }
    }

    /// Đạt: đủ 65.536 B, đúng 128 message, 0 lỗi.
    fn ok(&self) -> bool {
        self.error == "none" && self.bytes == BENCH_BYTES && self.chunks as usize == CHUNKS
    }

    /// Mili-giây (làm tròn xuống) từ `ns` — số **phụ** (số chính là `chunks`/`turns`).
    fn ms(&self) -> u64 {
        self.ns / 1_000_000
    }

    /// Thông lượng một chiều: 64 KiB / giây (0 khi chưa đo được).
    fn thr_kb_s(&self) -> u64 {
        if self.ns == 0 {
            0
        } else {
            (BENCH_BYTES as u64 / 1024) * 1_000_000_000 / self.ns
        }
    }

    /// Lượt chờ trung bình mỗi message, nhân 100 (0 khi chưa có message).
    fn turns_x100(&self) -> u32 {
        if self.chunks == 0 {
            0
        } else {
            self.turns.saturating_mul(100) / self.chunks
        }
    }
}

/// Byte thứ `offset` của lô `chunk` — mẫu tất định, mỗi vị trí một giá trị khác nhau.
const fn pattern(chunk: usize, offset: usize) -> u8 {
    ((chunk * 7 + offset * 13 + 3) & 0xFF) as u8
}

/// Nạp mẫu của lô `chunk` vào `buf` (512 B).
fn fill_chunk(buf: &mut [u8; CHUNK_BYTES], chunk: usize) {
    let mut offset = 0usize;
    while offset < CHUNK_BYTES {
        buf[offset] = pattern(chunk, offset);
        offset += 1;
    }
}

/// `buf` có khớp **từng byte** mẫu của lô `chunk` không.
fn chunk_matches(buf: &[u8; CHUNK_BYTES], chunk: usize) -> bool {
    let mut offset = 0usize;
    while offset < CHUNK_BYTES {
        if buf[offset] != pattern(chunk, offset) {
            return false;
        }
        offset += 1;
    }
    true
}

fn run() {
    // **`KT-447`** — in **đúng** chế độ kênh sẽ dùng (không chép tay chuỗi): `KernelIpc` dựng ở
    // dưới bằng `with_window` ⇒ chế độ = `IpcMode::default()`, nay là `blocking` (`Call` chặn).
    println_u1b!(
        "# fs bench: plan bytes={} chunk={} chunks={} mode={} icount=1",
        BENCH_BYTES,
        CHUNK_BYTES,
        CHUNKS,
        IpcMode::default().name()
    );
    // (0) Receive window: 4 CPTR khác nhau (kernel từ chối window toàn 0 — cùng hợp đồng
    //     `u1b-demo.rs`; 0 cửa ABI mới).
    vifast_user_abi::set_recv_window(RECV_WINDOW);

    // (1) Map **một** Frame buffer của bundle vào VSpace của ảnh — đường `fs.vidl` mang buffer cap
    //     `Frame` (server đọc/ghi đúng byte vật lý). Lỗi ⇒ in tên và dừng (ok=0), không đoán.
    let mapped = vifast_rt::DmaRegion::map_from_cap(
        CAP_SELF_VSPACE,
        CAP_BUF_FRAME,
        DATA_FRAME_VA as usize,
        BUF_FRAME_BYTES,
    );
    let mut window = match mapped {
        Ok((region, pa)) => match vifast_rt::DmaBuf::new(region, 0, BUF_FRAME_BYTES, pa) {
            Ok(buffer) => buffer,
            Err(error) => {
                println_u1b!("# fs bench: fault error=dmabuf({:?}) ok=0", error);
                println_u1b!("# fs bench: done");
                return;
            }
        },
        Err(error) => {
            println_u1b!("# fs bench: fault error=map({:?}) ok=0", error);
            println_u1b!("# fs bench: done");
            return;
        }
    };
    let mut fs = Fs::new(
        KernelIpc::with_window(window.as_mut_slice()),
        FS_EP,
        CAP_BUF_FRAME,
    );

    // (2) 128 lô × 512 B ghi, rồi (3) 128 lô × 512 B đọc lại + so từng byte.
    let mut buf = [0u8; CHUNK_BYTES];
    let write = write_pass(&mut fs, &mut buf);
    println_u1b!(
        "# fs bench: write bytes={} chunks={} turns={} turns_x100={} ns={} ms={} thr_kb_s={} ok={}",
        write.bytes,
        write.chunks,
        write.turns,
        write.turns_x100(),
        write.ns,
        write.ms(),
        write.thr_kb_s(),
        write.ok() as u8
    );

    let read = read_pass(&mut fs, &mut buf);
    println_u1b!(
        "# fs bench: read bytes={} chunks={} turns={} turns_x100={} ns={} ms={} thr_kb_s={} ok={}",
        read.bytes,
        read.chunks,
        read.turns,
        read.turns_x100(),
        read.ns,
        read.ms(),
        read.thr_kb_s(),
        read.ok() as u8
    );

    // (3b) **`KT-447`** — số đo IPC **của cả phiên bench** (dòng bằng chứng nghiệm thu):
    //      `mode` = chế độ kênh thật, `turns` = số vòng `NBRecv` đã chờ. `turns=0` ⇔ `Call`
    //      chặn thật (kernel giữ client, server `Send` trên reply cap ô 33) — không poll.
    let stats = fs.stats();
    let ipc_ok = stats.turns == 0 && write.ok() && read.ok();
    println_u1b!(
        "# fs: ipc stats mode={} calls={} turns={} ok={}",
        fs.ipc().mode().name(),
        stats.calls,
        stats.turns,
        ipc_ok as u8
    );

    // (4) Một `stat` **sau** vòng đo (không tính vào chunks): server phải báo đúng 65.536 B.
    let stat_size = match fs.file(BENCH_FILE) {
        Ok(mut file) => {
            let size = match file.stat() {
                Ok(stat) => stat.size,
                Err(_) => 0,
            };
            let _ = file.close();
            size
        }
        Err(_) => 0,
    };
    let verify_ok = write.ok() && read.ok() && stat_size == BENCH_BYTES as u64;
    println_u1b!(
        "# fs bench: verify bytes={} match={} stat={} chunks_write={} chunks_read={} ok={}",
        BENCH_BYTES,
        (write.ok() && read.ok()) as u8,
        stat_size,
        write.chunks,
        read.chunks,
        verify_ok as u8
    );

    // (5) Dòng tổng — neo nghiệm thu `bytes=65536 chunks=128 ms=… thr_kb_s=… ok=1`.
    //     `ms` = write + read (một vòng 64 KiB); `thr_kb_s` = 128 KiB / tổng ns.
    let total_ns = write.ns.saturating_add(read.ns);
    let total_ms = total_ns / 1_000_000;
    let total_thr_kb_s = if total_ns == 0 {
        0
    } else {
        128u64 * 1_000_000_000 / total_ns
    };
    let total_ok = write.ok() && read.ok() && verify_ok;
    if !total_ok && (write.error != "none" || read.error != "none") {
        println_u1b!(
            "# fs bench: fault error_write={} error_read={}",
            write.error,
            read.error
        );
    }
    println_u1b!(
        "# fs bench: bytes={} chunks={} ms={} thr_kb_s={} ok={}",
        BENCH_BYTES,
        CHUNKS,
        total_ms,
        total_thr_kb_s,
        total_ok as u8
    );
    println_u1b!("# fs bench: done");
}

/// Ghi **128** lô 512 B (`Fs::write` = **một** message `write` mỗi lô, đúng đường dây
/// `File::write` phát ở `KT-442`), rồi `sync` + `close` **ngoài** vòng đo.
fn write_pass(fs: &mut Fs<KernelIpc<'_>>, buf: &mut [u8; CHUNK_BYTES]) -> Pass {
    let mut pass = Pass::new();
    let fd = match fs.open(BENCH_FILE) {
        Ok(fd) => fd,
        Err(_) => {
            pass.error = "open";
            return pass;
        }
    };
    let calls_before = fs.stats().calls;
    let turns_before = fs.stats().turns;
    let start = match ClockRead::read_ns() {
        Ok(ns) => ns,
        Err(_) => {
            pass.error = "clock";
            0
        }
    };
    if pass.error == "none" {
        let mut index = 0usize;
        while index < CHUNKS {
            fill_chunk(buf, index);
            let offset = (index * CHUNK_BYTES) as u64;
            match fs.write(fd, offset, &buf[..]) {
                Ok(count) if count == CHUNK_BYTES => pass.bytes += count,
                Ok(_) => {
                    pass.error = "short";
                    break;
                }
                Err(_) => {
                    pass.error = "write";
                    break;
                }
            }
            index += 1;
        }
    }
    let end = match ClockRead::read_ns() {
        Ok(ns) => ns,
        Err(_) => {
            pass.error = "clock";
            start
        }
    };
    pass.ns = end.saturating_sub(start);
    pass.chunks = fs.stats().calls.saturating_sub(calls_before);
    pass.turns = fs.stats().turns.saturating_sub(turns_before);
    // Bền hoá **ngoài** vòng đo (dòng `ms` không gồm `sync`) — để host kiểm được 64 KiB thật
    // trên ảnh đĩa sau khi QEMU tắt.
    if fs.sync(fd).is_err() && pass.error == "none" {
        pass.error = "sync";
    }
    if fs.close(fd).is_err() && pass.error == "none" {
        pass.error = "close";
    }
    pass
}

/// Đọc **128** lô 512 B (`Fs::read`) và so **từng byte** với mẫu đã ghi.
fn read_pass(fs: &mut Fs<KernelIpc<'_>>, buf: &mut [u8; CHUNK_BYTES]) -> Pass {
    let mut pass = Pass::new();
    let fd = match fs.open(BENCH_FILE) {
        Ok(fd) => fd,
        Err(_) => {
            pass.error = "open";
            return pass;
        }
    };
    let calls_before = fs.stats().calls;
    let turns_before = fs.stats().turns;
    let start = match ClockRead::read_ns() {
        Ok(ns) => ns,
        Err(_) => {
            pass.error = "clock";
            0
        }
    };
    if pass.error == "none" {
        let mut index = 0usize;
        while index < CHUNKS {
            for byte in buf.iter_mut() {
                *byte = 0;
            }
            let offset = (index * CHUNK_BYTES) as u64;
            match fs.read(fd, offset, &mut buf[..]) {
                Ok(count) if count == CHUNK_BYTES => {
                    pass.bytes += count;
                    if !chunk_matches(buf, index) {
                        pass.error = "mismatch";
                        break;
                    }
                }
                Ok(_) => {
                    pass.error = "short";
                    break;
                }
                Err(_) => {
                    pass.error = "read";
                    break;
                }
            }
            index += 1;
        }
    }
    let end = match ClockRead::read_ns() {
        Ok(ns) => ns,
        Err(_) => {
            pass.error = "clock";
            start
        }
    };
    pass.ns = end.saturating_sub(start);
    pass.chunks = fs.stats().calls.saturating_sub(calls_before);
    pass.turns = fs.stats().turns.saturating_sub(turns_before);
    if fs.close(fd).is_err() && pass.error == "none" {
        pass.error = "close";
    }
    pass
}
