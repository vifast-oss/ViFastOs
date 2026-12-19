// SPDX-License-Identifier: MIT OR Apache-2.0
//! KT-65 — **procsrv** chạy U-mode (Rust, ELF riêng nạp như `init`).
//!
//! Giao thức (không thêm syscall; chỉ `NBRecv`/`NBSend`/`Yield`/`DebugPutStr`/`Exit`):
//!
//! - `NBRecv(fault_ep)`: nhận **message chuyển tiếp fault** do kernel dựng từ
//!   `FaultKind::Exit{code}` mà core đã ghi vào `Tcb.last_fault` (label [`FAULT_EXIT`], MR0 =
//!   pid, MR1 = mã thoát). Sau lượt `NBRecv` này core đã đưa TCB chết về `Inactive` (D2-25);
//!   **procsrv không in trạng thái** — TAP ở phía kernel đọc `Machine` để chứng minh `Inactive`
//!   (D2-93/kt65 review: không in chữ mà chương trình không đọc).
//! - `NBRecv(proc_ep)`: nhận yêu cầu `WAIT pid` / `KILL pid` từ shell (giao thức procsrv, không
//!   phải syscall), trả lời qua `reply_ep` bằng `NBSend`.
//! - `NBSend(events_ep)`: báo sự kiện cho kernel (TAP/evidence), dùng đúng kênh IPC.
//!
//! Vòng lặp là **polling + `Yield`**: ảnh K3.5 chưa có scheduler U-mode trong core, kernel đóng
//! vai scheduler tuần tự (xem `docs/k35-procsrv.md` §2); như vậy không cần syscall mới và không
//! có procsrv-in-kernel.
#![no_std]
#![no_main]

#[path = "../../kernel/vifast-plat-common/src/ns_layout.rs"]
mod ns_layout;
use core::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use ns_layout::ep;

extern crate vifast_user_abi;
use vifast_user_abi::{
    exit, put, syscall7, REPLY_NONE, SYS_NB_RECV, SYS_NB_SEND, SYS_RECV_TIMEOUT, SYS_YIELD,
};

// Cspace dùng chung của ảnh demo (kernel dựng; xem `proc_demo.rs`).

/// Label của message chuyển tiếp `FaultKind::Exit` từ kernel sang procsrv.
const FAULT_EXIT: u64 = 0x608;
const WAIT_REQ: u64 = 0x604;
const KILL_REQ: u64 = 0x605;
const REPLY_WAIT: u64 = 0x606;
const REPLY_KILL: u64 = 0x607;
const EV_FAULT: u64 = 0x502;
const EV_WAIT: u64 = 0x503;
const EV_KILL: u64 = 0x504;
const EV_UP: u64 = 0x501;
const INFO_LEN_SHIFT: u64 = 28;
/// **`KT-826`** (`DM-13`, `proc_abi::KILL_RESULT`) — reply nội bộ ảnh: kernel trả `MR0 = pid`,
/// `MR1 = code` (`0` đã kết liễu, `2` không có pid, `3` từ chối vì là dịch vụ lõi/không phải con
/// `spawn`) trên `ep::FAULT` khi `procsrv_kill_ack` (chỉ ảnh `profile-general`). Không phải ABI.
#[cfg(procsrv_kill_ack)]
const KILL_RESULT: u64 = 0x609;

fn put_u64(mut value: u64) {
    let mut buf = [0u8; 20];
    let mut i = buf.len();
    if value == 0 {
        i -= 1;
        buf[i] = b'0';
    }
    while value > 0 {
        i -= 1;
        buf[i] = b'0' + (value % 10) as u8;
        value /= 10;
    }
    put(&buf[i..]);
}

fn yield_cpu() {
    // Ghi chú: syscall 8 không tham số; trong pha đa nhiệm kernel dùng làm điểm nhường CPU.

    let _ = syscall7(SYS_YIELD, 0, 0, 0, 0, 0, 0);
}

/// `NBSend(endpoint, label, MR0..MR3)` — message 0 cap, tối đa 4 MR thanh ghi.
fn send(ep: u64, label: u64, mr: [u64; 4]) {
    // Luôn gửi đủ **4 MR** (kể cả 0) để bên nhận phân biệt "giá trị 0" với "không gửi".
    let words = 4u64;
    let info = label | (words << INFO_LEN_SHIFT);
    // Ghi chú: syscall 2 với cap Endpoint trong cspace của chính tiến trình.

    let _ = syscall7(SYS_NB_SEND, ep, info, mr[0], mr[1], mr[2], mr[3]);
}

/// `NBRecv(endpoint)` → `(error, info, MR0..MR3)`. `error != 0` ⇔ `Busy` (14).
fn recv(ep: u64) -> (u64, u64, [u64; 4]) {
    // Ghi chú: syscall 4 với cap Endpoint; kernel trả info a2 + MR a3..a6.
    let r = syscall7(SYS_NB_RECV, ep, 0, 0, 0, 0, 0);
    (r[0], r[2], [r[3], r[4], r[5], r[6]])
}

/// **`KT-858`** (`DM-18c`) — `RecvTimeout` (16) trên `ep` với hạn tương đối `ns`: chặn khi hàng
/// rỗng (TCB `BlockedOnRecv` có deadline ⇒ không giữ `Ready` vĩnh viễn làm `has_runnable_tcb()`
/// luôn true), hết hạn trả `err = 16` (`Timeout`), message tới trước hạn thắng. Không kèm Reply.
fn recv_timeout(ep: u64, ns: u64) -> (u64, u64, [u64; 4]) {
    let r = syscall7(SYS_RECV_TIMEOUT, ep, REPLY_NONE, ns, 0, 0, 0);
    (r[0], r[2], [r[3], r[4], r[5], r[6]])
}

/// **`KT-858`** — chu kỳ poll `ep::PROC` (yêu cầu `wait`/`kill` của shell) khi đang chờ
/// `ep::FAULT`: 20 ms = 50 Hz. Trước đây vòng `NBRecv`×2 + `Yield` luôn `Ready`; nay chỉ thức
/// theo hạn này (hoặc ngay khi có fault) — `wait`/`kill` trễ ≤ 20 ms, harness chờ theo giây.
const PROC_POLL_NS: u64 = 20_000_000;

/// Bảng (pid, mã thoát) — tuyến tính, tối đa 8 mục; không phụ thuộc dải `ObjId`.
/// Dùng `AtomicU64` thay `static mut` để nguồn U-mode **không cần `unsafe`** (luật R5).
static EXIT_PID: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];
static EXIT_CODE: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];
static EXIT_N: AtomicUsize = AtomicUsize::new(0);

fn record_exit(pid: u64, code: u64) {
    // Một tiến trình U-mode một hart; cập nhật tuần tự sau khi `Recv` fault.
    let n = EXIT_N.load(Ordering::Relaxed);
    let mut i = 0;
    while i < n {
        if EXIT_PID[i].load(Ordering::Relaxed) == pid {
            EXIT_CODE[i].store(code, Ordering::Relaxed);
            return;
        }
        i += 1;
    }
    if n < 8 {
        EXIT_PID[n].store(pid, Ordering::Relaxed);
        EXIT_CODE[n].store(code, Ordering::Relaxed);
        EXIT_N.store(n + 1, Ordering::Relaxed);
    }
}

fn exit_code_of(pid: u64) -> u64 {
    // Như `record_exit` — chỉ đọc sau khi ghi tuần tự.
    let n = EXIT_N.load(Ordering::Relaxed);
    let mut i = 0;
    while i < n {
        if EXIT_PID[i].load(Ordering::Relaxed) == pid {
            return EXIT_CODE[i].load(Ordering::Relaxed);
        }
        i += 1;
    }
    0xFFFF
}

/// **`KT-826`** (`procsrv_kill_ack`, ảnh `profile-general`) — báo `EV_KILL(pid)` rồi **chờ**
/// kernel `KILL_RESULT` cho đúng `pid`; trong lúc chờ vẫn thụ lý `FAULT_EXIT` của con khác như
/// vòng chính (exit table + `EV_FAULT`). Trần `budget` vòng `Yield` (fail-closed: hết hạn ⇒ mã
/// `3` Refused, không treo shell vĩnh viễn). Mission không bật cfg này ⇒ `procsrv.elf` y hệt.
#[cfg(procsrv_kill_ack)]
fn kill_wait(pid: u64) -> u64 {
    let mut budget = 512u64;
    while budget > 0 {
        budget -= 1;
        let (err, info, mr) = recv(ep::FAULT_U64);
        if err == 0 {
            let label = info & 0xFFFFF;
            if label == KILL_RESULT && mr[0] == pid {
                return mr[1];
            }
            if label == FAULT_EXIT {
                let p = mr[0];
                let c = mr[1];
                put(b"# proc: recv exit pid=");
                put_u64(p);
                put(b" code=");
                put_u64(c);
                put(b"\n");
                record_exit(p, c);
                send(ep::EVENTS_U64, EV_FAULT, [p, c, 0, 0]);
            }
        }
        yield_cpu();
    }
    3
}

#[no_mangle]
pub extern "C" fn _start() -> ! {
    put(b"# proc: up proto=wait/kill\n");
    send(ep::EVENTS_U64, EV_UP, [0, 0, 0, 0]);
    loop {
        // ---------------------------------------------------------- fault (Exit của con)
        // **`KT-858`** — chờ **có hạn** (20 ms) thay `NBRecv`+`Yield` vô hạn: rỗng ⇒
        // `BlockedOnRecv` có deadline (TCB không còn `Ready` vĩnh viễn ⇒ kernel vào được `wfi`);
        // fault tới trước hạn thắng nên độ trễ `# proc: recv exit` không đổi.
        let (err, info, mr) = if vifast_user_abi::HAS_RECV_TIMEOUT {
            recv_timeout(ep::FAULT_U64, PROC_POLL_NS)
        } else {
            // Backend chưa cài `RecvTimeout` (aarch64/x86_64): giữ `NBRecv` + `Yield` cũ.
            recv(ep::FAULT_U64)
        };
        if err == 0 {
            let label = info & 0xFFFFF;
            if label == FAULT_EXIT {
                let pid = mr[0];
                let code = mr[1];
                put(b"# proc: recv exit pid=");
                put_u64(pid);
                put(b" code=");
                put_u64(code);
                put(b"\n");
                record_exit(pid, code);
                send(ep::EVENTS_U64, EV_FAULT, [pid, code, 0, 0]);
            }
        }
        // `Tcb.last_fault` bị core xoá ở **đầu** mọi lệnh IPC kế (reset_ipc_error), nên kernel
        // phải có cơ hội đọc ngay sau lượt nhận fault: nhường CPU ở đây. riscv64 (`RecvTimeout`)
        // **chỉ khi vừa có message** — hết hạn không có fault để đọc; backend khác giữ `Yield`
        // mỗi vòng như cũ.
        if err == 0 || !vifast_user_abi::HAS_RECV_TIMEOUT {
            yield_cpu();
        }
        // ---------------------------------------------------------- yêu cầu shell (wait/kill)
        // **KT-858** — cũng chờ **có hạn** khi backend có `RecvTimeout`: `recv` vô hạn ở đây
        // từng làm `procsrv` không quay lại `FAULT` khi fault `Exit` tới trong lúc đang chờ
        // lệnh shell (T2: `ktest-proc` mất `# proc: exit recv ... captured=1`). Hạn 20 ms giữ
        // nhịp poll nhỏ, không busy-loop; backend cũ giữ `recv` như trước.
        let (err, info, mr) = if vifast_user_abi::HAS_RECV_TIMEOUT {
            recv_timeout(ep::PROC_U64, PROC_POLL_NS)
        } else {
            recv(ep::PROC_U64)
        };
        if err == 0 {
            let label = info & 0xFFFFF;
            let pid = mr[0];
            if label == WAIT_REQ {
                let code = exit_code_of(pid);
                put(b"# proc: wait pid=");
                put_u64(pid);
                put(b" code=");
                put_u64(code);
                put(b"\n");
                send(ep::REPLY_U64, REPLY_WAIT, [pid, code, 0, 0]);
                send(ep::EVENTS_U64, EV_WAIT, [pid, code, 0, 0]);
            } else if label == KILL_REQ {
                #[cfg(procsrv_kill_ack)]
                {
                    // **`KT-826`** — gửi yêu cầu cho kernel trước, reply cho shell **sau** khi
                    // kernel xác nhận đã kết liễu đúng con (hay từ chối có tên).
                    send(ep::EVENTS_U64, EV_KILL, [pid, 0, 0, 0]);
                    let code = kill_wait(pid);
                    put(b"# proc: kill pid=");
                    put_u64(pid);
                    put(b" code=");
                    put_u64(code);
                    put(b"\n");
                    send(ep::REPLY_U64, REPLY_KILL, [pid, code, 0, 0]);
                }
                #[cfg(not(procsrv_kill_ack))]
                {
                    put(b"# proc: kill pid=");
                    put_u64(pid);
                    put(b" code=0\n");
                    send(ep::REPLY_U64, REPLY_KILL, [pid, 0, 0, 0]);
                    send(ep::EVENTS_U64, EV_KILL, [pid, 0, 0, 0]);
                }
            }
        }
        // **`KT-858`** — riscv64: KHÔNG `yield_cpu()` cuối vòng: vòng kế chặn ở
        // `recv_timeout(FAULT)` (`BlockedOnRecv` + deadline 20 ms) ⇒ nhường CPU cho kernel
        // `wfi` khi idle. Backend khác giữ `Yield` cũ.
        if !vifast_user_abi::HAS_RECV_TIMEOUT {
            yield_cpu();
        }
    }
}

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo<'_>) -> ! {
    // Panic U-mode là lỗi không phục hồi; thoát mã 99 để kernel đỏ.
    exit(99)
}
