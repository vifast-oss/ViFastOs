// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-460`** (`D2-318`/`D2-321`/`D2-322`) — `ipc2c_server.elf`: tiến trình **thứ hai** của
//! phép đo mốc **2c** parity `x86_64`.
//!
//! # Vì sao là tiến trình **riêng**
//!
//! Tệp này và `ipc2c_client.rs` được liên kết ở **cùng** một VA (`0x7010_0000`) nhưng nạp vào
//! **hai** `VSpace` (hai `CR3`), **hai** CSpace, **hai** TCB. Vì vậy "cùng VA" **không** phải
//! cùng bộ nhớ: kernel đo PA của cùng VA trên hai bảng (`pa_diff=1`) và in `pa_a`/`pa_b`.
//!
//! # Nó làm gì
//!
//! 1. Ghi **địa chỉ hàm resume** vào IPC buffer (offset [`MARK_OFFSET`]) — kernel đọc **PA** của
//!    trang này khi `#PF` để biết resume ở đâu; đây là dữ liệu kernel tự lấy, **không** tin lời
//!    U-mode trong log.
//! 2. `put` banner `.rodata` của **chính** ELF này.
//! 3. Dựng header IPC buffer (magic + receive window `[4,5,6,7]`) rồi `Recv(ep, reply)` — nhận
//!    message `Call` của client **và** cap `Endpoint` client truyền (rơi vào ô 4).
//! 4. `Send(reply)` trả `REQ + 1` cho client (core đánh thức client và nhường CPU).
//! 5. **Ca âm đọc chéo**: đọc `0x701F_D000` — VA **chỉ** map trong `VSpace` của client. `VSpace`
//!    B không map ⇒ `#PF` thật; kernel xác nhận đúng `CR2`/`cs`/tiến trình rồi resume tại
//!    `cross_resume` (mã thoát 0). Nếu phép đọc **thành công** (bảng trang dùng chung / map
//!    nhầm) thì rơi xuống `Exit(93)` ⇒ kernel thấy mã thoát sai ⇒ TAP 47 ĐỎ.
//!
//! # Bố cục CSpace (kernel dựng ở `ipc2c::setup`)
//!
//! | ô | cap | ai dùng |
//! |---|---|---|
//! | 0 | `CNode` của chính CSpace | bất biến |
//! | 1 | `Endpoint` dùng chung | `Recv` |
//! | 2 | `Reply` (bên nhận cấp — QD §3.2) | `Send` = Reply |
//! | 4..7 | receive window | cap client truyền rơi vào ô 4 |

#![no_std]
#![no_main]

extern crate vifast_user_abi;

use vifast_user_abi::{
    exit, info, info_label, init_ipc_buffer, ipc_buffer_addr, peek_u64, poke_u64, put, recv, send,
    set_recv_window,
};

/// Ô CSpace của cap `Endpoint` dùng chung.
const SLOT_EP: u64 = 1;
/// Ô CSpace của cap `Reply` — server **cấp** object này và truyền cho `Recv`.
const SLOT_REPLY: u64 = 2;
/// Bốn ô receive window của header IPC buffer; cap client truyền rơi vào `WINDOW[0] = 4`.
const WINDOW: [u64; 4] = [4, 5, 6, 7];
/// `label` client dùng cho `Call` (server kiểm lại: sai ⇒ mã thoát ĐỎ).
const LABEL_CALL: u32 = 0x1C0;
/// `label` của `Reply` — khác `LABEL_CALL` để kernel phân biệt **chiều** message.
const LABEL_REPLY: u32 = 0x1C1;
/// VA **chỉ** map trong `VSpace` của client (`ipc2c::CROSS_VA`).
const CROSS_VA: u64 = 0x701F_D000;
/// Offset trong trang IPC buffer để ghi địa chỉ resume (ngoài vùng header/MR/dst, vẫn trong 4 KiB).
const MARK_OFFSET: u64 = 0x300;

/// Mã thoát khi `Recv` trả lỗi (đường `Recv` hỏng — kernel coi `exit != 0` là ĐỎ).
const EXIT_RECV_BAD: u64 = 91;
/// Mã thoát khi `label` nhận được **không** phải `LABEL_CALL`.
const EXIT_BAD_LABEL: u64 = 92;
/// Mã thoát khi đọc chéo **thành công** (cô lập bảng trang hỏng ⇒ phải ĐỎ).
const EXIT_CROSS_READ_OK: u64 = 93;
/// Mã thoát khi chương trình panic (kernel coi `exit != 0` là ĐỎ).
const EXIT_PANIC: u64 = 99;

#[no_mangle]
pub extern "C" fn _start() -> ! {
    // ---- 1) Báo cho kernel biết điểm resume của ca âm đọc chéo (kernel đọc **PA** của trang
    // này, không đọc qua VA — cùng lúc `CR3` là bảng của tiến trình đang chạy).
    poke_u64(
        ipc_buffer_addr() + MARK_OFFSET,
        cross_resume as fn() -> ! as usize as u64,
    );

    // ---- 2) Banner từ `.rodata` của **chính** ELF này (cùng VA với banner của client).
    put(b"# ipc: server up\n");

    // ---- 3) Header IPC buffer: magic + receive window — đích cài cap của message `Call`.
    init_ipc_buffer();
    set_recv_window(WINDOW);

    // ---- 4) `Recv(ep, reply)` — giao cap `Reply` cho core để gắn `Reply.caller = client`.
    let got = recv(SLOT_EP, SLOT_REPLY);
    if got[0] != 0 {
        exit(EXIT_RECV_BAD)
    }
    if info_label(got[2]) != LABEL_CALL {
        exit(EXIT_BAD_LABEL)
    }
    let request = got[3];

    // ---- 5) `Reply`: trả `REQ + 1` — client thoát bằng **giá trị này** (đo hai nguồn).
    let _ = send(
        SLOT_REPLY,
        info(LABEL_REPLY, 0, false, 1),
        [request + 1, 0, 0, 0],
    );

    // ---- 6) Ca âm **đọc chéo**: `VSpace` này **không** map `CROSS_VA` ⇒ `#PF`; kernel resume
    // tại `cross_resume`. Nếu đọc **được** (cô lập hỏng) thì rơi xuống `Exit(93)` ⇒ ĐỎ.
    let leaked = peek_u64(CROSS_VA);
    let _ = leaked;
    exit(EXIT_CROSS_READ_OK)
}

/// Điểm resume của ca âm đọc chéo — kernel `iretq` về **đây** sau khi xác nhận `#PF` đúng
/// `CR2`/`cs`/tiến trình. Không trả về: `Exit(0)` sạch là điều kiện của TAP 47.
#[inline(never)]
fn cross_resume() -> ! {
    exit(0)
}

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo<'_>) -> ! {
    exit(EXIT_PANIC)
}
