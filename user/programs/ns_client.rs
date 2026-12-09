// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-458`** — `ns_client.elf`: tiến trình EL0 **tra cứu** `namesrv` thật rồi gọi IPC tới
//! `Endpoint` **vừa nhận** (mốc 3 parity aarch64).
//!
//! # Chuỗi
//!
//! ```text
//!   Call(NS_EP, lookup("srv"))   → reply mang 1 cap `Endpoint` (RIGHT_GRANT) trong window
//!   read_received_caps()          → CPTR **thật** do kernel cài (không đoán ô)
//!   Call(<CPTR ấy>, REQ)          → server Recv/Send(Reply, REQ+1) ⇒ `r[3]` = REQ+1
//!   Exit(r[3])                    → kernel đối chiếu mã thoát với vùng nhận
//! ```
//!
//! # Bố cục CSpace do rig `ns3::setup` dựng
//!
//! | ô | cap |
//! |---:|---|
//! | 0 | `CNode` của chính CSpace |
//! | 1 | `Endpoint` `NS_EP` |
//! | 4 | `Frame` IPC buffer (`0x7000_2000`) |
//! | 8..11 | receive window (4 ô trống, khác nhau) — nơi kernel cài cap của `lookup` |
//!
//! # Mã thoát
//!
//! | mã | nghĩa |
//! |---:|---|
//! | `REQ+1` | thành công: MR0 của `Reply` (server tính) — giá trị **không** thể là hằng của client |
//! | 0xA1 | `Call(NS_EP)` trả lỗi |
//! | 0xA2 | reply `lookup` không mang **đúng một** cap |
//! | 0xA3 | reply `lookup` sai nhãn/độ dài hoặc status khác 0 |
//! | 0xA4 | `Call` trên cap vừa nhận trả lỗi |
//! | 0xA5 | reply cuối sai nhãn/độ dài |
//!
//! Không `unsafe` (mọi syscall qua shim `vifast_user_abi`), không `unwrap`, không cấp phát.

#![no_std]
#![no_main]
#![deny(unsafe_code)]

extern crate vifast_idl;
extern crate vifast_user_abi;

use vifast_idl::ns;
use vifast_user_abi::{
    call, exit, info, info_label, info_length, init_ipc_buffer, note_received, put,
    read_received_caps, set_recv_window, MAX_CAPS,
};

/// Ô `Endpoint` `NS_EP` trong CSpace của client (`ns3::setup`).
const SLOT_NS_EP: u64 = 1;
/// Receive window — nơi kernel cài cap trả về của `lookup`.
/// Receive window: **cùng bốn số ô** với `namesrv_qemu.rs` (`13..16`). Lý do **có tên**: shim
/// aarch64 ghi header vào **một** trang IPC buffer dùng chung (`0x7000_2000`) cho mọi ELF U-mode;
/// ba tiến trình chạy tuần tự nên header có thể mang window của tiến trình vừa chạy. Nếu ba
/// window **cùng số ô** và cả ba CSpace đều để trống các ô ấy, `read_received_caps()` vẫn đọc ra
/// **đúng** CPTR mà kernel đã cài (window thật của TCB do core giữ); nếu khác số ô, tiến trình
/// đọc nhầm window của tiến trình khác (đo được: `SlotEmpty` ở `CNode.Move`).
const WINDOW: [u64; MAX_CAPS] = [13, 14, 15, 16];

/// Nhãn `Call`/`Reply` của phép đo (trùng `ns_server.rs`).
const LABEL_CLIENT: u32 = 0x2C0;
const LABEL_REPLY: u32 = 0x2C1;

/// Tên tra cứu (`srv`, 3 byte).
const NAME: [u8; 16] = *b"srv\0\0\0\0\0\0\0\0\0\0\0\0\0";
/// Độ dài tên.
const NAME_LEN: u32 = 3;

/// Giá trị gửi đi trong `Call` thứ hai; server trả `REQ + 1`.
const REQ: u64 = 42;

/// Mã thoát (xem bảng ở đầu tệp).
const EXIT_CALL: u64 = 0xA1;
const EXIT_CAPS: u64 = 0xA2;
const EXIT_LOOKUP: u64 = 0xA3;
const EXIT_CLIENT_CALL: u64 = 0xA4;
const EXIT_BAD_LABEL: u64 = 0xA5;
const EXIT_PANIC: u64 = 0xA9;

#[allow(unsafe_code)]
#[no_mangle]
pub extern "C" fn _start() -> ! {
    init_ipc_buffer();
    set_recv_window(WINDOW);
    put(b"# ns3: client up\n");

    // ---- 1) Tra cứu `srv` với namesrv u-mode thật.
    let (raw, mr) = ns::encode_lookup(NAME, NAME_LEN);
    let reply = call(SLOT_NS_EP, raw, mr);
    if reply[0] != 0 {
        exit(EXIT_CALL)
    }
    note_received(reply[2]);
    // **Cap thật**: kernel cài cap trả về vào window của client (`spec` dòng 58).
    let caps = read_received_caps();
    if caps.count != 1 {
        exit(EXIT_CAPS)
    }
    if info_label(reply[2]) != (ns::METHOD_LOOKUP | ns::REPLY_BIT) || info_length(reply[2]) != 1 {
        exit(EXIT_LOOKUP)
    }
    if ns::decode_lookup_reply(
        info_label(reply[2]),
        info_length(reply[2]),
        &[reply[3], reply[4], reply[5], reply[6]],
    ) != Some(0)
    {
        exit(EXIT_LOOKUP)
    }
    let service = caps.slots[0];
    put(b"# ns3: client looked up\n");

    // ---- 2) `Call` tới **chính cap vừa nhận** — không đoán ô, không có endpoint hardcode.
    let served = call(service, info(LABEL_CLIENT, 0, false, 1), [REQ, 0, 0, 0]);
    if served[0] != 0 {
        exit(EXIT_CLIENT_CALL)
    }
    note_received(served[2]);
    if info_label(served[2]) != LABEL_REPLY || info_length(served[2]) != 1 {
        exit(EXIT_BAD_LABEL)
    }
    if served[3] != REQ + 1 {
        exit(EXIT_BAD_LABEL)
    }
    put(b"# ns3: client got reply\n");
    // Mã thoát = MR0 của `Reply`: kernel đọc **hai** nguồn (mã thoát + vùng nhận).
    exit(served[3])
}

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo<'_>) -> ! {
    put(b"# ns3: client panic\n");
    exit(EXIT_PANIC)
}
