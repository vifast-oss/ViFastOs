// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-453`** (`D2-314`, mốc **2c** parity aarch64) — `ipc_server.elf`: tiến trình EL0 **thứ
//! hai** của phép đo "hai tiến trình độc lập trao đổi IPC qua `Endpoint`".
//!
//! # Vì sao là một **tiến trình riêng**, không phải "nửa sau" của client
//!
//! `ipc_client.rs` và tệp này được liên kết ở **cùng một VA** (`0x71A0_0000`) nhưng nằm trong
//! **hai** VSpace (hai bảng trang, hai `ASID`) và **hai** CSpace khác nhau — do `ipc2c::load`
//! nạp và `ipc2c::setup` dựng cap. Vì vậy "cùng VA" ở đây **không** phải cùng bộ nhớ: kernel đo
//! PA của cùng VA ấy trên **hai** bảng (`pa_a`/`pa_b`) và in `pa_diff=1`.
//!
//! # Nó làm gì
//!
//! 1. **`put` banner** từ `.rodata` của **chính** ELF này (17 byte, cùng độ dài banner client).
//! 2. **`Recv(ep, reply)`** — chặn (`BlockedOnRecv`) tới khi client `Call`: core giao message vào
//!    vùng nhận của TCB này **và** gắn `Reply.caller = client`; khi chạy lại, kernel phục hồi
//!    `x0..x6` từ vùng nhận ⇒ `r[3]` = **MR0 của `Call`** (`REQ`).
//! 3. **`Send(reply)`** — trên cap `Reply` đây là **`Reply`** của seL4: giao `REQ + 1` cho client
//!    đang `BlockedOnReply` rồi đánh thức nó; core nhường CPU cho client (`yield_to_ready`).
//! 4. **`Exit(0)`** — sau khi client thoát, kernel chạy lại tiến trình này từ **đúng** điểm sau
//!    `Send`; `Exit(0)` sạch là điều kiện của bằng chứng "hai tiến trình chạy xong **tuần tự**
//!    trên hai VSpace".
//!
//! # Bố cục CSpace mà chương trình **giả định** (kernel dựng ở `ipc2c::setup`)
//!
//! | ô | cap | ai dùng |
//! |---|---|---|
//! | 0 | `CNode` của chính CSpace (`CS_SELF`) | bất biến `[cspace].slot0` |
//! | 1 | `Endpoint` dùng chung | `Recv` của server |
//! | 2 | `Reply` (bên nhận cấp — QD §3.2) | `Send` = Reply |
//!
//! # Không đọc giá trị trả về của `Send`
//!
//! `Send` trên `Reply` đánh thức client rồi **nhường** CPU (core `yield_to_ready`), nên syscall
//! này trả `Switched{Ready}` — **không** có `SyscallReturn` nào được ghi vào khung của tiến trình
//! (cùng lý do `Call` chặn). Vì vậy tệp này **không** dùng giá trị trả về của `Send`; mọi thứ nó
//! cần đã nằm ở message `Recv` phía trên. `Exit(0)` là hằng, không phụ thuộc thanh ghi nào.

#![no_std]
#![no_main]

extern crate vifast_user_abi;

use vifast_user_abi::{exit, info, info_label, put, recv, send};

/// Ô CSpace của cap `Endpoint` dùng chung (xem bảng ở đầu tệp).
const SLOT_EP: u64 = 1;
/// Ô CSpace của cap `Reply` — server **cấp** object này (QD §3.2) và truyền cho `Recv`.
const SLOT_REPLY: u64 = 2;
/// `label` mà client dùng cho `Call` (server kiểm lại: sai ⇒ mã thoát ĐỎ).
const LABEL_CALL: u32 = 0x1C0;
/// `label` của `Reply` — khác `LABEL_CALL` để log kernel phân biệt được **chiều** message.
const LABEL_REPLY: u32 = 0x1C1;

/// Mã thoát khi `Recv` trả lỗi (đường `Recv` hỏng — kernel coi `exit != 0` là ĐỎ).
const EXIT_RECV_BAD: u64 = 91;
/// Mã thoát khi `label` nhận được **không** phải `LABEL_CALL` (nhận nhầm message ⇒ ĐỎ).
const EXIT_BAD_LABEL: u64 = 92;
/// Mã thoát khi chương trình panic (kernel coi `exit != 0` là ĐỎ).
const EXIT_PANIC: u64 = 99;

#[no_mangle]
pub extern "C" fn _start() -> ! {
    // ---- 1) Banner từ `.rodata` của **chính** ELF này (cùng VA với banner của client ở VSpace kia).
    put(b"# ipc: server up\n");

    // ---- 2) `Recv(ep, reply)` — giao `Reply` cho core để nó gắn `Reply.caller` = client.
    let got = recv(SLOT_EP, SLOT_REPLY);
    if got[0] != 0 {
        exit(EXIT_RECV_BAD)
    }
    // `got[2]` = `MessageInfo` đã đóng gói: `label` phải **đúng** message của client.
    if info_label(got[2]) != LABEL_CALL {
        exit(EXIT_BAD_LABEL)
    }
    let request = got[3];

    // ---- 3) `Reply`: trả `REQ + 1` — client thoát bằng **giá trị này**, nên "reply đúng giá trị"
    // được đo **hai lần** (vùng nhận của client + mã thoát của client), và **không** thể là hằng
    // client tự đặt.
    let _ = send(
        SLOT_REPLY,
        info(LABEL_REPLY, 0, false, 1),
        [request + 1, 0, 0, 0],
    );

    // ---- 4) Xong: kernel chạy lại tiến trình này **sau** khi client thoát (xem `ipc2c::switch_entry`).
    exit(0)
}

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo<'_>) -> ! {
    exit(EXIT_PANIC)
}
