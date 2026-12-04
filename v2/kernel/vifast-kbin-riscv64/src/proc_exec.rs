// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-342 + KT-347** — `run <path>` trên ảnh **SẢN PHẨM** riscv64 (`product-exec`): **exec
//! kernel-mediated** (D2-96, cùng khuôn `KT-74`).
//!
//! # Vì sao exec là kernel-mediated mà không phải syscall
//!
//! `spec/abi.toml` đóng băng 16 syscall (`0..15`) và `[object].Tcb` **không** có method `Exec`
//! (D2-15/D2-74); luật vòng này cấm sửa `spec/` (D2-04). Quyết định *exec tiến trình nào sang
//! ảnh nào* là **policy** (D2-96) — kernel thi hành, shell chỉ gửi yêu cầu trên `Endpoint`
//! `ep::EXEC` bằng `NBSend` (đường IPC đã có, **không** mở ABI).
//!
//! # KT-347 — **đọc ELF từ FS** (đóng nợ KT-346 mục 1)
//!
//! Trước KT-347, `run` tra bảng ảnh **nhúng** (`static HELLO_ELF = include_bytes!(…)`, KT-342).
//! Nay:
//!
//! 1. runner host seed `/hello.elf` + `/u1a.elf` vào **đĩa** FS bằng `vifast-fsutil` (mkfs +
//!    put-file) **trước** khi QEMU boot;
//! 2. kernel đọc **cả tệp** từ `Fs` đã mount qua API [`crate::proc_fs::read_file`] vào buffer
//!    scratch (`Scratch<[u8; MAX_ELF_BYTES]>`, **không** trên stack — KT-73/75 đã đo tràn guard
//!    page 64 KiB với `Fs` 13 KiB; buffer 16 KiB cũng không được nằm trên khung gọi);
//! 3. [`vifast_plat_riscv64::exec::exec_bytes`] nạp chính các byte đó — **không** `include_bytes!`.
//!
//! Fail-closed: FS không sẵn sàng / tệp không có / tệp lớn hơn buffer ⇒ trả `EXEC_REPLY` với mã
//! có tên (shell in `# shell: run err=<n>`, không treo, ảnh cũ nguyên vẹn).
//!
//! # Bằng chứng (ảnh sản phẩm không có TAP — D2-08)
//!
//! Kernel in **một** dòng `# product exec: path=… src=fs bytes=… old_entry=… new_entry=…
//! frames=… objects=… caps=… check=1` (số đo từ `ExecReport`); ảnh đích in `RUN OK` +
//! `# hello: run ok` (hoặc `# u1a: rt done`) rồi `Exit(0)`.

use core::sync::atomic::{AtomicUsize, Ordering};

use vifast_core::CapId;
use vifast_core::{Machine, ObjId, SlotRef};
use vifast_plat_riscv64::exec::{self, ExecError, ExecReport};
use vifast_plat_riscv64::static_slot::Scratch;
use vifast_plat_riscv64::trap::{TrapFrame, REG_SP};
use vifast_plat_riscv64::user::{LoadedInit, USER_STACK_TOP};

use crate::proc_abi::ep;

use crate::proc_abi::{EXEC_BEGIN, EXEC_DATA, EXEC_END, EXEC_REPLY};

/// Số byte đường dẫn tối đa mang trong **hai** MR word (8 + 8).
const MAX_PATH: usize = 16;
/// Cỡ tối đa của một ELF U-mode nạp qua `run` — chặn trên **fail-closed** (không cắt bớt).
///
/// **KT-401** (D2-252/D2-255): nâng 24 KiB → **40 KiB** sau khi mở biên trang ELF user riscv64
/// (`USER_STACK_TOP = 0x4010_0000`, `MAX_INIT_PAGES = 32`), đủ cho user ELF **> 24 KiB** —
/// gồm `shell.elf` hiện tại 32.928 B (bằng
/// chứng biên ở `KT-347`/`ktest.sh`: `# init load … guard=0x400f7000`); buffer nằm trong
/// `.bss` của kernel chứ **không** trên stack, xem đầu tệp. `Machine` đã ra `.corespace`
/// NOLOAD nên `.data+.bss` còn rất nhiều headroom dưới trần 262.144 B (đo ở cổng ngân sách).
pub const MAX_ELF_BYTES: usize = 40 * 1024;

/// **KT-401** — bằng chứng biên ngay lúc biên dịch: `proc_exec` phải nạp được user ELF
/// **lớn hơn 24 KiB** (yêu cầu D2-255); hạ giới hạn lại ⇒ lỗi biên dịch, không phải lỗi lúc chạy.
const _: () = assert!(
    MAX_ELF_BYTES > 24 * 1024,
    "KT-401: MAX_ELF_BYTES phải > 24 KiB (đã mở biên ELF user riscv64)"
);

/// Buffer scratch đọc ELF từ FS — **tái dùng** (nhiều lượt `run` hỏng rồi thử lại).
static ELF_BUF: Scratch<[u8; MAX_ELF_BYTES]> = Scratch::new([0u8; MAX_ELF_BYTES]);

/// Đường IPC `run` shell → kernel: endpoint `ep::EXEC` + object của nó.
pub struct ExecRig {
    /// Slot `ep::EXEC` trong CNode gốc (kernel giữ).
    pub ep: SlotRef,
}

/// Dựng endpoint `ep::EXEC` (16 slot dùng chung cspace sản phẩm).
pub fn build(m: &mut Machine, root: ObjId, us: SlotRef) -> ExecRig {
    let cap = m
        .retype(us, vifast_core::ObjType::Endpoint, 0, 0)
        .expect("KT-342: retype ep::EXEC");
    m.put_cap(root, ep::EXEC, cap)
        .expect("KT-342: put ep::EXEC");
    ExecRig {
        ep: SlotRef::new(root, ep::EXEC),
    }
}

/// Kết quả một lượt phục vụ `ep::EXEC`.
pub enum Outcome {
    /// Không có yêu cầu (endpoint rỗng) — vòng sau thử lại.
    Empty,
    /// Đã `exec` thành công: ảnh shell đã bị thay; `report` là số đo + đường dẫn nguồn.
    Executed(Executed),
    /// Từ chối/lỗi — kernel đã trả `EXEC_REPLY(EXEC_REPLY, err)` cho shell.
    Failed(u64),
    /// Lỗi IPC nội bộ (không phục vụ được).
    Error,
}

/// Số đo + đường dẫn của một lần `exec` thành công (dùng cho dòng evidence).
pub struct Executed {
    /// Số đo của loader (`ExecReport`: entry/vspace/frames/objects/caps).
    pub report: ExecReport,
    /// Đường dẫn **đã dùng** (copy ra khỏi message để in sau khi message bị thu hồi).
    pub path: [u8; MAX_PATH],
    /// Số byte đường dẫn có nghĩa trong [`Self::path`].
    pub path_len: u8,
    /// Số byte ELF đọc được từ FS (bằng chứng "đọc từ FS", không phải bảng nhúng).
    pub bytes: usize,
}

/// Mã lỗi `EXEC_REPLY` (ổn định — shell in số, product script kiểm `err=[0-9]+`).
const ERR_TOO_LARGE: u64 = 3;
const ERR_NO_FS: u64 = 4;
const ERR_READ: u64 = 6;
const ERR_EMPTY: u64 = 7;
const ERR_BAD_PATH: u64 = 8;

// ---------------------------------------------------------------------------------------------
// **`KT-422c`** — ELF đi qua **IPC** từ U-mode FS (`EXEC_BEGIN` → `EXEC_DATA`* → `EXEC_END`).
//
// Trước `KT-422c`, kernel đọc tệp từ `Fs` của chính nó (`proc_fs::read_file`). Driver + FS đã ra
// U-mode, nên đường đọc tệp duy nhất là **shell đọc qua FS server** rồi chuyển từng khối 24 B
// (3 MR word) cho kernel; kernel **không** còn `vifast-fs`/`File`/đĩa. Không mở ABI mới: vẫn là
// `NBSend` trên endpoint `ep::EXEC` đã có (label mới chỉ là **nội bộ ảnh**).
// ---------------------------------------------------------------------------------------------

/// Trần kích thước một ảnh `run` — bằng cỡ buffer scratch ([`MAX_ELF_BYTES`]).
static STREAM_LEN: AtomicUsize = AtomicUsize::new(0);
/// Kích thước shell **khai** ở `EXEC_BEGIN` (kiểm khớp ở `EXEC_END` — không cắt im lặng).
static STREAM_EXPECT: AtomicUsize = AtomicUsize::new(0);
/// Đường dẫn của lần `run` (MR của `EXEC_BEGIN`, ≤ [`MAX_PATH`]) — chỉ để in evidence.
static STREAM_PATH: Scratch<[u8; MAX_PATH]> = Scratch::new([0u8; MAX_PATH]);
/// Số byte có nghĩa của `STREAM_PATH` (ghi bởi `EXEC_BEGIN`).
static STREAM_PATH_LEN: AtomicUsize = AtomicUsize::new(0);
/// Cờ lỗi giữa chừng (tràn/không khớp) — `EXEC_END` trả lỗi **có tên** thay vì exec nửa vời.
static STREAM_ERR: AtomicUsize = AtomicUsize::new(0);

/// Một khối `EXEC_DATA` chở tối đa 3 MR word = 24 B (bằng `OP_CAT` của giao thức FS).
const DATA_BYTES: usize = 24;

/// Kết quả một lượt [`poll`]: `Poll::Run` ⇒ cần [`run`] **ngoài** khoá.
pub enum Poll {
    /// Không có gì để làm (đã ghép thêm byte, hoặc endpoint rỗng).
    Empty,
    /// Yêu cầu sai dạng/không phục vụ được: lỗi **đã** trả cho shell.
    Replied(u64),
    /// Lỗi IPC nội bộ (không trả lời được).
    Error,
    /// Ảnh đã đủ byte: cần `run` **ngoài** khoá.
    Run {
        /// Số byte ELF trong buffer scratch.
        bytes: usize,
    },
}

/// Bước 1 — nhận **một** message của giao thức `EXEC_*` (chạy **trong** vùng găng, không `exec`).
///
/// Trả [`Poll::Run`] khi `EXEC_END` tới và ảnh đã đủ byte; **không** exec ở đây (exec tự lấy
/// khoá object layer/core ⇒ lồng khoá = deadlock, `KT-417k`).
pub fn poll(m: &mut Machine, rig: &ExecRig, tcb_k: ObjId, reply: SlotRef) -> Poll {
    let request = match m.nb_recv(tcb_k, rig.ep) {
        Ok(Some(request)) => request,
        Ok(None) | Err(_) => return Poll::Empty,
    };
    let label = u64::from(request.info.label());
    let words = request.words();
    let head = words.first().copied().unwrap_or(0);
    match label {
        EXEC_BEGIN => {
            STREAM_LEN.store(0, Ordering::Release);
            STREAM_ERR.store(0, Ordering::Release);
            let size = head as usize;
            let path_len = ((words.get(1).copied().unwrap_or(0)) & 0xff) as usize;
            let mr1 = words.get(1).copied().unwrap_or(0) >> 8;
            let mr2 = words.get(2).copied().unwrap_or(0);
            if size == 0 {
                return Poll::Replied(code_or_zero(reply_error(m, tcb_k, reply, ERR_EMPTY)));
            }
            if size > MAX_ELF_BYTES {
                return Poll::Replied(code_or_zero(reply_error(m, tcb_k, reply, ERR_TOO_LARGE)));
            }
            if path_len == 0 || path_len > MAX_PATH || path_len > 16 {
                return Poll::Replied(code_or_zero(reply_error(m, tcb_k, reply, ERR_BAD_PATH)));
            }
            let mut path = STREAM_PATH.borrow_mut();
            for index in 0..path_len {
                path[index] = if index < 7 {
                    (mr1 >> (index * 8)) as u8
                } else {
                    (mr2 >> ((index - 7) * 8)) as u8
                };
            }
            STREAM_PATH_LEN.store(path_len, Ordering::Release);
            STREAM_EXPECT.store(size, Ordering::Release);
            Poll::Empty
        }
        EXEC_DATA => {
            let count = core::cmp::min((head & 0xff) as usize, DATA_BYTES);
            let len = STREAM_LEN.load(Ordering::Acquire);
            let expect = STREAM_EXPECT.load(Ordering::Acquire);
            if len.saturating_add(count) > expect || len.saturating_add(count) > MAX_ELF_BYTES {
                STREAM_ERR.store(1, Ordering::Release);
                return Poll::Empty;
            }
            let mut buf = ELF_BUF.borrow_mut();
            let mut index = 0usize;
            while index < count {
                let word = words.get(1 + index / 8).copied().unwrap_or(0);
                buf[len + index] = (word >> ((index % 8) * 8)) as u8;
                index += 1;
            }
            STREAM_LEN.store(len + count, Ordering::Release);
            Poll::Empty
        }
        EXEC_END => {
            let len = STREAM_LEN.load(Ordering::Acquire);
            let expect = STREAM_EXPECT.load(Ordering::Acquire);
            if STREAM_ERR.load(Ordering::Acquire) != 0 {
                return Poll::Replied(code_or_zero(reply_error(m, tcb_k, reply, ERR_READ)));
            }
            if len != expect || len == 0 {
                return Poll::Replied(code_or_zero(reply_error(m, tcb_k, reply, ERR_READ)));
            }
            Poll::Run { bytes: len }
        }
        _ => Poll::Replied(code_or_zero(reply_error(m, tcb_k, reply, 15))),
    }
}

fn code_or_zero(outcome: Outcome) -> u64 {
    match outcome {
        Outcome::Failed(code) => code,
        _ => 0,
    }
}

/// Bước 2 — **ngoài** vùng găng: `exec` ảnh trong buffer scratch (nguyên tử, hợp đồng `KT-74`),
/// cập nhật trapframe của lần chạy kế tiếp khi thành công.
#[allow(clippy::too_many_arguments)]
pub fn run(
    bytes: usize,
    cur: &mut LoadedInit,
    pid: usize,
    untyped: CapId,
    tcb: SlotRef,
    tf: &mut TrapFrame,
    tcb_k: ObjId,
    reply: SlotRef,
) -> Outcome {
    let path_len = STREAM_PATH_LEN.load(Ordering::Acquire);
    // **`KT-425`** (`D2-280`) — **policy đường dẫn `/namesrv.elf`**: namesrv là **dịch vụ boot**
    // (một `NS_EP` duy nhất). Chạy nó **lần hai** bằng `run` sẽ chia message `register`/`lookup`
    // giữa hai server (đánh tráo dịch vụ ngoài mọi kiểm của `ns.vidl`) ⇒ **từ chối có tên**
    // (`EXEC_REPLY` mã 8 `ERR_BAD_PATH`), không nạp, shell giữ nguyên. Ảnh `product-exec` không
    // có namesrv nên nhánh này chỉ tồn tại khi `product-fs` (nơi namesrv được dựng).
    #[cfg(feature = "product-fs")]
    if crate::proc_namesrv::is_namesrv_path(&STREAM_PATH.borrow_mut()[..path_len]) {
        return reply_outside(tcb_k, reply, ERR_BAD_PATH);
    }
    let buf = ELF_BUF.borrow_mut();
    // **`KT-422c`** — ảnh `exec` con dùng **2 trang stack (8 KiB)**: 1 trang đủ cho `hello` nhưng
    // `u1a.elf` (rt + alloc + fmt) tràn (`scause=0xf` tại `0x400fdfb0`); 8 trang mặc định thì
    // vượt ngân sách mapping 64 (đo `mappings=59` + con 12 = 71).
    match exec::exec_bytes_with_stack(&buf[..bytes], cur, pid, untyped, tcb, 1) {
        Ok(report) => {
            // **`KT-423g`** (`D2-278`) — ảnh **driver** (`/nvmesrv.elf`) cần cap phần cứng
            // (`VSpace` của chính nó + `Untyped` RAM + `Frame` ECAM/BAR); ảnh `exec` thừa hưởng
            // CSpace của **shell** nên 5 ô đó là `0xFFFF` (đo `missing=5` — xem
            // `v2/user/nvmesrv/src/lib.rs`). Rig **cấp cap** là chính sách nền tảng (cùng khuôn
            // `proc_netsrv`/`proc_fs_srv`), **không** phải driver: chỉ **copy** cap của rig FS
            // sang cspace gốc. Đường dẫn khác (`/hello.elf`, `/u1a.elf`, …) **không** đổi hành vi.
            //
            // Không in evidence ở đây: ảnh vừa `exec` tự in `# nvme: caps …` từ **đo** của nó
            // (số đo kernel không thay thế được số đo của chính driver).
            let path_len = STREAM_PATH_LEN.load(Ordering::Acquire);
            if crate::proc_nvme::is_nvme_path(&STREAM_PATH.borrow_mut()[..path_len]) {
                let _ = vifast_plat_riscv64::core_bridge::with_machine(|m| {
                    crate::proc_nvme::lend(m, reply.cnode, cur.vspace)
                });
            }
            *tf = TrapFrame::zeroed();
            tf.x[REG_SP] = USER_STACK_TOP;
            tf.sepc = report.new_entry;
            let mut shown = [0u8; MAX_PATH];
            let path = STREAM_PATH.borrow_mut();
            shown[..path_len].copy_from_slice(&path[..path_len]);
            Outcome::Executed(Executed {
                report,
                path: shown,
                path_len: path_len as u8,
                bytes,
            })
        }
        Err(error) => {
            let code = match error {
                ExecError::NotFound => 2,
                ExecError::Load(_) => ERR_TOO_LARGE,
            };
            reply_outside(tcb_k, reply, code)
        }
    }
}

/// Trả `EXEC_REPLY(err)` từ **ngoài** vùng găng (một lượt khoá riêng, không lồng).
fn reply_outside(tcb_k: ObjId, reply: SlotRef, code: u64) -> Outcome {
    vifast_plat_riscv64::core_bridge::with_machine(|m| reply_error(m, tcb_k, reply, code))
}

/// Trả `EXEC_REPLY(err)` cho shell trên endpoint reply của procsrv (`ep::REPLY`, slot 4) — shell
/// đang `NBRecv` chờ trong `cmd_run`.
fn reply_error(m: &mut Machine, tcb_k: ObjId, reply: SlotRef, code: u64) -> Outcome {
    let info = match vifast_core::MessageInfo::new(EXEC_REPLY as u32, 0, false, 0, 1) {
        Ok(info) => info,
        Err(_) => return Outcome::Error,
    };
    let Ok(message) = vifast_core::Message::new(info, &[code]) else {
        return Outcome::Error;
    };
    let _ = m.nb_send(tcb_k, reply, message);
    Outcome::Failed(code)
}
