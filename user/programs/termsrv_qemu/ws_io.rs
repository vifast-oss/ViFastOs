// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-890`** — transport WS của `termsrv_desktop`, tách nguyên văn từ `termsrv_qemu.rs`:
//! `WsIo` + lời gọi `socket.vidl` (mở/listen/accept/recv/send/poll/close).
//!
//! Nạp bằng `mod ws_io;` ở crate root `termsrv_qemu/main.rs`; `use super::*` lấy hằng/import của root.
use super::*;

#[cfg(desktop_gpu)]
impl WsIo {
    pub(super) fn new() -> Self {
        Self {
            ready: false,
            failed: false,
            listener: 0,
            handles: [0; WS_MAX_CLIENTS],
            hsbuf: alloc::vec![0u8; WS_HANDSHAKE_MAX].into_boxed_slice(),
            last_tick: u64::MAX,
            full_logged: false,
        }
    }
}

#[cfg(desktop_gpu)]
pub(super) fn ws_now_ns() -> u64 {
    syscall7(SYS_CLOCK_READ, 0, 0, 0, 0, 0, 0)[1]
}

#[cfg(desktop_gpu)]
pub(super) fn ws_yield() {
    let _ = syscall7(SYS_YIELD, 0, 0, 0, 0, 0, 0);
}

/// Một lời `socket.vidl` từ `termsrv` (cùng khuôn `shell::call`): `NBSend` tới endpoint request
/// (ô 46) + `NBRecv` trên endpoint reply (ô 47), lọc đúng `method | REPLY_BIT`/length=1.
/// `None` ⇔ lỗi IPC/hết hạn.
#[cfg(desktop_gpu)]
pub(super) fn ws_net_call(
    method: u32,
    len: u8,
    mr: [u64; 4],
    cap: Option<u64>,
    deadline: u64,
) -> Option<u32> {
    if let Some(slot) = cap {
        set_send_caps(&[slot]);
    } else {
        set_send_caps(&[]);
    }
    let caps = u8::from(cap.is_some());
    let raw_info = info(method, caps, false, len);
    let mut budget = 20_000u32;
    loop {
        let r = syscall7(
            SYS_NB_SEND,
            WS_NET_REQ,
            raw_info,
            mr[0],
            mr[1],
            mr[2],
            mr[3],
        );
        if r[0] == 0 {
            break;
        }
        budget -= 1;
        if budget == 0 {
            return None;
        }
        ws_yield();
    }
    let want = u64::from(method) | u64::from(socket::REPLY_BIT);
    loop {
        let r = nb_recv(WS_NET_REPLY);
        if r[0] == 0 {
            let label = r[2] & 0xF_FFFF;
            let length = (r[2] >> 28) & 0x7f;
            if label == want && length == 1 {
                return Some(r[3] as u32);
            }
        } else if r[0] != 14 {
            // 14 = Busy (endpoint reply rỗng) — chờ tới hạn; mã khác ⇒ lỗi IPC.
            return None;
        }
        if ws_now_ns() >= deadline {
            return None;
        }
        ws_yield();
    }
}

/// Chép ≤ `WS_NET_CHUNK` byte vào payload của buffer IPC (offset 128) bằng `poke_u64`.
#[cfg(desktop_gpu)]
pub(super) fn ws_buf_write(bytes: &[u8]) {
    let base = IPC_BUFFER_VA + WS_BUF_OFF;
    let mut i = 0usize;
    while i < bytes.len() {
        let n = (bytes.len() - i).min(8);
        let mut word = [0u8; 8];
        word[..n].copy_from_slice(&bytes[i..i + n]);
        poke_u64(base + i as u64, u64::from_le_bytes(word));
        i += 8;
    }
}

/// Đọc `n` byte payload từ buffer IPC (offset 128) bằng `peek_u64`.
#[cfg(desktop_gpu)]
pub(super) fn ws_buf_read(dst: &mut [u8]) {
    let base = IPC_BUFFER_VA + WS_BUF_OFF;
    let mut i = 0usize;
    while i < dst.len() {
        let n = (dst.len() - i).min(8);
        let word = peek_u64(base + i as u64).to_le_bytes();
        dst[i..i + n].copy_from_slice(&word[..n]);
        i += 8;
    }
}

/// `socket.vidl send` (method 2) một chunk ≤ [`WS_NET_CHUNK`] byte. `true` ⇔ status OK.
#[cfg(desktop_gpu)]
pub(super) fn ws_send_chunk(handle: u32, bytes: &[u8], deadline: u64) -> bool {
    if bytes.len() > WS_NET_CHUNK {
        return false;
    }
    ws_buf_write(bytes);
    match ws_net_call(
        socket::METHOD_SEND,
        2,
        [u64::from(handle), bytes.len() as u64, 0, 0],
        Some(WS_NET_BUF),
        deadline,
    ) {
        Some(word) => word & 0xff == 0,
        None => false,
    }
}

/// `socket.vidl recv` (method 3) tối đa 64 byte. `Some(n)` (0 = chưa có byte/EOF),
/// `None` = lỗi IPC hoặc status khác 0.
#[cfg(desktop_gpu)]
pub(super) fn ws_recv_chunk(
    handle: u32,
    out: &mut [u8; WS_NET_CHUNK],
    deadline: u64,
) -> Option<usize> {
    let word = ws_net_call(
        socket::METHOD_RECV,
        2,
        [u64::from(handle), WS_NET_CHUNK as u64, 0, 0],
        Some(WS_NET_BUF),
        deadline,
    )?;
    let code = word & 0xff;
    let n = (word >> 8) as usize;
    if code != 0 || n > WS_NET_CHUNK {
        return None;
    }
    if n > 0 {
        ws_buf_read(&mut out[..n]);
    }
    Some(n)
}

#[cfg(desktop_gpu)]
pub(super) fn ws_header_end(buf: &[u8]) -> Option<usize> {
    let mut i = 0usize;
    while i + 4 <= buf.len() {
        if &buf[i..i + 4] == b"\r\n\r\n" {
            return Some(i + 4);
        }
        i += 1;
    }
    None
}
