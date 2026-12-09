// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-458`** — `ns_server.elf`: tiến trình EL0 **đăng ký dịch vụ** với `namesrv` thật rồi
//! phục vụ **một** `Call` của client trên `Endpoint` của chính nó (mốc 3 parity aarch64).
//!
//! # Chuỗi bằng chứng mà chương trình này tham gia
//!
//! ```text
//!   server  Call(NS_EP, register("srv", cap=SLOT_EP))   → namesrv giữ cap (CNode.Move 13→48)
//!   client  Call(NS_EP, lookup("srv"))                  → reply mang cap Endpoint (RIGHT_GRANT)
//!   client  Call(<cap vừa nhận>, REQ)                   → server Recv(EP) / Send(Reply, REQ+1)
//! ```
//!
//! Mọi kết luận (cap thật, đúng object, nhãn, giá trị) do **kernel** đọc từ `Machine`; chương
//! trình này chỉ in hai dòng `# ns3:` để log dễ đọc, **không** tự khai TAP.
//!
//! # Bố cục CSpace do rig `ns3::setup` dựng
//!
//! | ô | cap |
//! |---:|---|
//! | 0 | `CNode` của chính CSpace |
//! | 1 | `Endpoint` `NS_EP` (call vào namesrv) |
//! | 2 | `Endpoint` dịch vụ của server (đăng ký với namesrv, `Recv` của client) |
//! | 3 | `Reply` (ô kernel cài reply cap của client mỗi lượt `Recv`) |
//! | 4 | `Frame` IPC buffer (`0x7000_2000`) |
//! | 5..8 | receive window (4 ô trống, khác nhau) |
//!
//! # Mã thoát (kernel đối chiếu; khác 0 ⇒ TAP 39 ĐỎ)
//!
//! | mã | nghĩa |
//! |---:|---|
//! | 0 | đăng ký OK + phục vụ đúng 1 `Call` + `Reply` thành công |
//! | 0x91 | `Call(NS_EP)` trả lỗi |
//! | 0x92 | reply `register` không mang nhãn `register|REPLY_BIT` |
//! | 0x93 | `register` trả status khác 0 (`OK`) |
//! | 0x94 | `Recv(EP)` trả lỗi |
//! | 0x95 | message nhận được không đúng nhãn của client |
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
    read_received_caps, recv, send, set_recv_window, set_send_caps, MAX_CAPS,
};

/// Ô `Endpoint` `NS_EP` trong CSpace của server (`ns3::setup`).
const SLOT_NS_EP: u64 = 1;
/// Ô `Endpoint` dịch vụ của server — cap **được đăng ký** với namesrv.
const SLOT_EP: u64 = 2;
/// Ô `Reply` — kernel cài reply cap của người gọi vào đây mỗi lượt `Recv`.
const SLOT_REPLY: u64 = 3;
/// Receive window: **bốn ô khác nhau**, trống trong cnode của server.
/// Receive window: **cùng bốn số ô** với `namesrv_qemu.rs` (`13..16`). Lý do **có tên**: shim
/// aarch64 ghi header vào **một** trang IPC buffer dùng chung (`0x7000_2000`) cho mọi ELF U-mode;
/// ba tiến trình chạy tuần tự nên header có thể mang window của tiến trình vừa chạy. Nếu ba
/// window **cùng số ô** và cả ba CSpace đều để trống các ô ấy, `read_received_caps()` vẫn đọc ra
/// **đúng** CPTR mà kernel đã cài (window thật của TCB do core giữ); nếu khác số ô, tiến trình
/// đọc nhầm window của tiến trình khác (đo được: `SlotEmpty` ở `CNode.Move`).
const WINDOW: [u64; MAX_CAPS] = [13, 14, 15, 16];

/// Nhãn `Call`/`Reply` của phép đo — **không** phải hằng của `ns.vidl` (chỉ dùng để phân biệt
/// chiều message trong log/bằng chứng kernel-side).
const LABEL_CLIENT: u32 = 0x2C0;
const LABEL_REPLY: u32 = 0x2C1;

/// Tên dịch vụ đăng ký (`[a-z0-9_-]`, ≤ 16 byte — đúng `valid_name` của `vifast_namesrv`).
const NAME: [u8; 16] = *b"srv\0\0\0\0\0\0\0\0\0\0\0\0\0";
/// Độ dài tên hợp lệ.
const NAME_LEN: u32 = 3;

/// Mã thoát (xem bảng ở đầu tệp).
const EXIT_CALL: u64 = 0x91;
const EXIT_LABEL: u64 = 0x92;
const EXIT_STATUS: u64 = 0x93;
const EXIT_RECV: u64 = 0x94;
const EXIT_BAD_LABEL: u64 = 0x95;
const EXIT_PANIC: u64 = 0x99;

#[allow(unsafe_code)]
#[no_mangle]
pub extern "C" fn _start() -> ! {
    init_ipc_buffer();
    set_recv_window(WINDOW);
    put(b"# ns3: server up\n");

    // ---- 1) Đăng ký `srv` với namesrv: `Call(NS_EP)` mang **một** cap `Endpoint` của server.
    let (raw, mr) = ns::encode_register(NAME, NAME_LEN);
    set_send_caps(&[SLOT_EP]);
    let reply = call(SLOT_NS_EP, raw, mr);
    if reply[0] != 0 {
        exit(EXIT_CALL)
    }
    note_received(reply[2]);
    if info_label(reply[2]) != (ns::METHOD_REGISTER | ns::REPLY_BIT) || info_length(reply[2]) != 1 {
        exit(EXIT_LABEL)
    }
    if ns::decode_register_reply(
        info_label(reply[2]),
        info_length(reply[2]),
        &[reply[3], reply[4], reply[5], reply[6]],
    ) != Some(0)
    {
        exit(EXIT_STATUS)
    }
    // Reply `register` **không** mang cap — kiểm để phép đo "đúng chiều" không bị bỏ qua.
    let caps = read_received_caps();
    if caps.count != 0 {
        exit(EXIT_LABEL)
    }
    put(b"# ns3: server registered\n");

    // ---- 2) Phục vụ đúng một `Call` của client trên `Endpoint` của chính server.
    let got = recv(SLOT_EP, SLOT_REPLY);
    if got[0] != 0 {
        exit(EXIT_RECV)
    }
    note_received(got[2]);
    if info_label(got[2]) != LABEL_CLIENT || info_length(got[2]) != 1 {
        exit(EXIT_BAD_LABEL)
    }
    let request = got[3];
    // `Reply` = `request + 1`: client thoát bằng **giá trị này** nên "reply đúng" được đo hai lần
    // (vùng nhận của client + mã thoát của client) và không thể là hằng client tự đặt.
    let _ = send(
        SLOT_REPLY,
        info(LABEL_REPLY, 0, false, 1),
        [request + 1, 0, 0, 0],
    );
    put(b"# ns3: server served\n");
    exit(0)
}

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo<'_>) -> ! {
    put(b"# ns3: server panic\n");
    exit(EXIT_PANIC)
}
