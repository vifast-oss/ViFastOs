// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-460`** (`D2-318`/`D2-321`/`D2-322`) — `ipc2c_client.elf`: tiến trình **thứ nhất** của
//! phép đo mốc **2c** parity `x86_64` (ngang `KT-453` aarch64).
//!
//! # Nó chứng minh gì (từ phía CPL3, kernel mới là bên kết luận)
//!
//! 1. In banner `.rodata` **của chính ELF này** — ELF được liên kết ở **cùng** VA với
//!    `ipc2c_server.elf` (`0x7010_0000`) nhưng nạp vào **hai** `VSpace`/`CR3` khác nhau, nên
//!    banner là bằng chứng **nội dung** còn `pa_diff`/`cr3_diff` của kernel là bằng chứng
//!    **cấu trúc**.
//! 2. **Ca âm có tên**: `Call` trên **hai** ô CSpace **rỗng** (ô 6 và ô 7) ⇒ core trả
//!    `InvalidCapability` (1), chương trình **đi tiếp** — không PANIC. Hai ô khác nhau chứng minh
//!    kernel in **ô thật** từ `arg0`, không phải hằng (`KT-678`).
//! 3. **`Call` thật + truyền cap**: gửi `REQ` kèm **cap `Endpoint` thật** (ô 1, có `RIGHT_GRANT`
//!    kế thừa từ cap gốc `RIGHTS_ALL` của `Machine`) qua **IPC buffer** (header magic + receive
//!    window + send caps). Server nhận cap trong receive window — kernel đối chiếu từ `Machine`.
//! 4. **Đọc canary của chính nó**: trang `0x701F_D000` chỉ map trong `VSpace` của client; đọc
//!    đúng `CANARY` ⇒ chứng minh trang "riêng" tồn tại thật ở phía A (server đọc cùng VA ⇒
//!    `#PF` vì `VSpace` B **không** map nó).
//! 5. **`Exit(reply)`** — mã thoát là **MR0 của Reply** do server tính `REQ + 1`; kernel đối
//!    chiếu mã thoát với vùng nhận IPC (hai nguồn độc lập, không thể là hằng một phía).
//!
//! # Bố cục CSpace (kernel dựng ở `ipc2c::setup`)
//!
//! | ô | cap | ai dùng |
//! |---|---|---|
//! | 0 | `CNode` của chính CSpace | bất biến |
//! | 1 | `Endpoint` dùng chung | `Call` + **nguồn cap truyền** |
//! | 2 | `Reply` (chỉ server) | `Send` = Reply |
//! | 4..7 | receive window (rỗng) | đích cap nhận |
//! | 6 | **rỗng** | ca âm `InvalidCapability` (ô thứ nhất) |
//! | 7 | **rỗng** | ca âm `InvalidCapability` (ô thứ hai — `KT-678`) |

#![no_std]
#![no_main]

extern crate vifast_user_abi;

use vifast_user_abi::{
    call, exit, info, init_ipc_buffer, peek_u64, put, set_recv_window, set_send_caps,
};

/// Ô CSpace của cap `Endpoint` dùng chung (cũng là **nguồn cap truyền**).
const SLOT_EP: u64 = 1;
/// Bốn ô receive window của header IPC buffer (`spec [message].max_caps = 4`).
const WINDOW: [u64; 4] = [4, 5, 6, 7];
/// Ô CSpace **cố ý để rỗng** — ca âm `InvalidCapability`.
const SLOT_EMPTY: u64 = 6;
/// Ô CSpace **cố ý để rỗng** thứ **hai** (`KT-678`) — ca âm thứ hai chứng minh kernel in **ô
/// thật** lấy từ `arg0` của `Call` (hai dòng log phải mang hai số khác nhau 6/7, không phải hằng).
const SLOT_EMPTY_B: u64 = 7;
/// `label` của message `Call` (kernel ghi lại để đối chiếu).
const LABEL_CALL: u32 = 0x1C0;
/// Giá trị gửi đi trong MR0; server trả `REQ + 1` nên giá trị quay về **không** phải hằng client.
const REQ: u64 = 42;
/// Canary của trang riêng phía client (`CROSS_VA` chỉ map trong `VSpace` A).
const CANARY: u64 = 0x5A5A_0F0F_1234_5678;
/// VA mà **chỉ** `VSpace` của client map (server đọc cùng VA ⇒ `#PF`, xem `ipc2c_server.rs`).
const CROSS_VA: u64 = 0x701F_D000;

/// Mã thoát khi ca âm **không** bị từ chối (ô rỗng mà `Call` thành công ⇒ phải ĐỎ).
const EXIT_NEG_NOT_REJECTED: u64 = 90;
/// Mã thoát khi không đọc được canary của **chính** mình (trang riêng không map ⇒ ĐỎ).
const EXIT_CANARY_BAD: u64 = 91;
/// Mã thoát khi chương trình panic (kernel coi `exit != 0` là ĐỎ).
const EXIT_PANIC: u64 = 99;

#[no_mangle]
pub extern "C" fn _start() -> ! {
    // ---- 1) Banner từ `.rodata` của **chính** ELF này (cùng VA với banner của server).
    put(b"# ipc: client up\n");

    // ---- 2) Header IPC buffer: receive window + **cap nguồn** (ô `Endpoint`) để `Call` truyền.
    // `init_ipc_buffer` bật magic; thiếu nó ⇒ core trả `InvalidArgument` cho message có cap
    // (fail-closed) — nghĩa là TAP 47 ĐỎ chứ không im lặng.
    init_ipc_buffer();
    set_recv_window(WINDOW);
    set_send_caps(&[SLOT_EP]);

    // ---- 3) Ca âm **có tên**: `Call` trên ô rỗng ⇒ `InvalidCapability` (1), không PANIC.
    let negative = call(SLOT_EMPTY, info(LABEL_CALL, 0, false, 1), [REQ, 0, 0, 0]);
    if negative[0] == 0 {
        exit(EXIT_NEG_NOT_REJECTED)
    }
    // ---- 3b) **`KT-678`** — ca âm thứ hai trên **ô rỗng khác** (ô 7): kernel ghi **ô thật** từ
    // `arg0`; nếu kernel in hằng `CS_EMPTY` thì hai dòng `# ipc2c: neg cap` sẽ **cùng số** và bộ
    // kiểm (đòi hai số khác nhau + khớp hằng của chương trình) ĐỎ.
    let negative_b = call(SLOT_EMPTY_B, info(LABEL_CALL, 0, false, 1), [REQ, 0, 0, 0]);
    if negative_b[0] == 0 {
        exit(EXIT_NEG_NOT_REJECTED)
    }

    // ---- 4) `Call` thật: `caps = 1` ⇒ truyền cap `Endpoint` ở ô 1 cho server.
    let reply = call(SLOT_EP, info(LABEL_CALL, 1, false, 1), [REQ, 0, 0, 0]);

    // ---- 5) Trang riêng của client: đọc canary (map `USER_RW` ở `VSpace` A; B không map).
    if peek_u64(CROSS_VA) != CANARY {
        exit(EXIT_CANARY_BAD)
    }

    // ---- 6) Mã thoát = MR0 của Reply (server tính `REQ + 1`).
    exit(reply[3])
}

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo<'_>) -> ! {
    exit(EXIT_PANIC)
}
