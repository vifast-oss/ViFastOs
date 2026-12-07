// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-453`** (`D2-314`, mốc **2c** parity aarch64) — `ipc_client.elf`: tiến trình EL0 **thứ
//! nhất** của phép đo "hai tiến trình độc lập trao đổi IPC qua `Endpoint`".
//!
//! # Nó chứng minh gì (và **không** tự khai gì)
//!
//! Chương trình này là **bên gọi** của một `Call` thật:
//!
//! 1. **`put` banner** — in một chuỗi trong `.rodata` của **chính** ELF này. Banner **dài bằng**
//!    banner của `ipc_server.rs` (17 byte) và hai ELF được liên kết ở **cùng một VA**
//!    (`ipc2c::IPC_VA` = `0x71A0_0000`) trong **hai** VSpace khác nhau: nếu bảng trang không thật
//!    sự đổi theo `TTBR0`, hai tiến trình sẽ in **cùng** một nội dung (cùng VA + cùng PA) — nên
//!    hai dòng `# ipc: client up` / `# ipc: server up` trong log là bằng chứng **content-level**,
//!    còn số đo PA của hai bảng (`pa_a != pa_b`) do **kernel** đọc (`ipc2c::load`).
//! 2. **Ca âm có tên** — `Call` trên một ô CSpace **rỗng** (`SLOT_EMPTY`): core phải trả
//!    `InvalidCapability` (1), kernel ghi lại **mã có tên**, chương trình **đi tiếp** (không
//!    PANIC). Đây là ca "Call tới Endpoint **chưa bind**/không có cap" của nghiệm thu.
//! 3. **`Call` thật** — gửi `REQ` tới `Endpoint` (ô 1) rồi **chặn** (`BlockedOnSend`/`BlockedOnReply`);
//!    khi server `Reply`, kernel phục hồi `x0..x6` từ vùng nhận IPC (`SyscallOutcome::Switched`
//!    không mang `SyscallReturn` — xem `ipc2c::switch_entry`) nên `r[3]` là **MR0 của Reply**.
//! 4. **`Exit(r[3])`** — mã thoát **chính là** giá trị nhận được: kernel đọc mã thoát của TCB
//!    (`exit_code`) và đối chiếu với MR0 trong vùng nhận ⇒ hai phép đo **độc lập** cho cùng một
//!    giá trị, không thể là hằng ghi đè ở một phía.
//!
//! # Bố cục CSpace mà chương trình **giả định** (kernel dựng ở `ipc2c::setup`)
//!
//! | ô | cap | ai dùng |
//! |---|---|---|
//! | 0 | `CNode` của chính CSpace (`CS_SELF`) | bất biến `[cspace].slot0` |
//! | 1 | `Endpoint` dùng chung | `Call` của client, `Recv` của server |
//! | 2 | `Reply` (chỉ server cần) | `Send` = Reply của server |
//! | 6 | **rỗng** | ca âm "không có cap" của client |
//!
//! Chương trình **không** in trạng thái "đã xong" của riêng nó: mọi số đo nằm ở kernel
//! (`ipc2c::observe`/`Machine`), đúng nguyên tắc `KT-432a`/`KT-432c` (không tin lời U-mode).

#![no_std]
#![no_main]

extern crate vifast_user_abi;

use vifast_user_abi::{call, exit, info, put};

/// Ô CSpace của cap `Endpoint` dùng chung (xem bảng ở đầu tệp).
const SLOT_EP: u64 = 1;
/// Ô CSpace **cố ý để rỗng** — ca âm `InvalidCapability`.
const SLOT_EMPTY: u64 = 6;
/// `label` của message `Call` (kernel ghi lại để đối chiếu, không phải hằng của ABI).
const LABEL_CALL: u32 = 0x1C0;
/// Giá trị **gửi đi** trong MR0; server trả `REQ + 1` nên giá trị quay về **không** thể là hằng
/// của phía client.
const REQ: u64 = 42;

/// Mã thoát khi ca âm **không** trả lỗi (core nhận `Call` trên ô rỗng ⇒ ảnh phải ĐỎ).
const EXIT_NEG_NOT_REJECTED: u64 = 90;
/// Mã thoát khi chương trình panic (kernel coi `exit != 0` là ĐỎ).
const EXIT_PANIC: u64 = 99;

#[no_mangle]
pub extern "C" fn _start() -> ! {
    // ---- 1) Banner từ `.rodata` của **chính** ELF này (cùng VA với banner của server ở VSpace kia).
    put(b"# ipc: client up\n");

    // ---- 2) Ca âm **có tên**: `Call` trên ô rỗng ⇒ `InvalidCapability` (1), **không** PANIC.
    // Message 1 MR để đường đi giống hệt `Call` thật (khác duy nhất ở cap).
    let negative = call(SLOT_EMPTY, info(LABEL_CALL, 0, false, 1), [REQ, 0, 0, 0]);
    if negative[0] == 0 {
        // Không có lỗi ⇒ phép đo "cap thiếu phải bị từ chối" vô nghĩa ⇒ thoát mã ĐỎ.
        exit(EXIT_NEG_NOT_REJECTED)
    }

    // ---- 3) `Call` thật: gửi `REQ` rồi **chặn** tới khi server `Reply`.
    // Trả về sau khi kernel đánh thức (server đã `Send` trên cap `Reply`): `x0 = 0` (error),
    // `x1` = số MR, `x2` = `MessageInfo` đã đóng gói, `x3..x6` = MR0..MR3 của Reply.
    let reply = call(SLOT_EP, info(LABEL_CALL, 0, false, 1), [REQ, 0, 0, 0]);

    // ---- 4) Mã thoát = **MR0 của Reply** (server tính `REQ + 1`): kernel đối chiếu hai nguồn.
    exit(reply[3])
}

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo<'_>) -> ! {
    exit(EXIT_PANIC)
}
