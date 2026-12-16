// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-741`** (`DM-16`, G3) — `fsbridge_qemu.elf`: tiến trình thường trú **ô 11**
//! (`MAX_PROCS` = 12 trên `profile-general`) nối **Files có cấu trúc** (`fs.vidl`, 10 method)
//! vào **hub/gateway trên host**: nhận dòng `#fsreq …` từ `shell` (forwarder `shell_fsbridge`,
//! `Call` ô gốc 58, nhãn `0x7F1`, chunk 24 B/message), thi hành bằng
//! `vifast_gateway_core::FilesService` long-lived trên [`GuestFsVidl`] (raw `Call(FS_EP)` +
//! `vifast_idl::fs::encode_*` — KHÔNG bọc `Fs` lossy của `u1b-std` vì `END` bị nuốt thành
//! `Ok(0)`), rồi trả reply **text** qua `term.vidl` (`put`, ô 8):
//!
//! ```text
//! # fsreply op=list path=/ ok=1
//! # fsentry f 12 7 README
//! # fsend
//! # fsreply op=read path=/README ok=1 bytes=5
//! # fsdata 68656c6c6f
//! # fsend
//! # fsreply op=write path=/x err=BadPath
//! # fsend
//! ```
//!
//! Host (`tools/vifast-uigw`, cờ `--fs-bridge` mặc định OFF) parse các dòng này bằng
//! `FsReplyParser` rồi gọi `ingest_guest_fs_listing/content` sẵn có. Request đi ngược:
//! `#fsreq list|read|write|mkdir|rm|rename|sync …`, thân `write` đi `#fsdata <hex>`…
//! `#fsend`.
//!
//! # Heap theo lượt (bắt buộc)
//!
//! `FilesService` cấp `Vec` mỗi request; `BumpAlloc` 8 KiB không thu hồi từng khối ⇒
//! cuối **mỗi lượt** (sau khi reply đã gửi) gọi `vifast_rt::heap_reset()` — mọi `String`/
//! `Vec` của lượt phải chết trước đó (chỉ giữ mảng cố định trên stack; backend `GuestFsVidl`
//! stateless). Đọc tệp trần [`READ_MAX`] byte (fits heap 8 KiB sau reset; lớn hơn ⇒
//! `# fsreply op=read err=TooLarge`, không chết allocator).
//!
//! # Bố cục cspace (rig `proc_fsbridge::build`)
//!
//! | ô | cap |
//! |---:|---|
//! | 7 | `Endpoint` FS (copy `ep::FS` từ gốc — `fssrv`) |
//! | 8 | `Endpoint` term (copy ô gốc 53 — `termsrv` cho `put`) |
//! | 9 | `Endpoint` dịch vụ (kernel copy sang gốc ô 58 cho `shell`) |
//! | 10 | `Tcb` self |
//! | 20 | `CNode` self |
//! | 29 | `Reply` |
//! | 30 | `SchedContext` |
//! | 35 | `VSpace` self |
//! | 44 | `Frame` 4 KiB data (buffer cap `fs.vidl` + vùng `put`; tự `Frame.Map` → `0x6060_0000`) |
//! | 45 | `Frame` IPC buffer |
//! | 13..16 | receive window (khai như các server khác; shell không gửi cap) |
#![no_std]
#![no_main]
#![deny(unsafe_code)]

extern crate alloc;
extern crate vifast_gateway_core;
extern crate vifast_idl;
extern crate vifast_rt;
extern crate vifast_user_abi;

use alloc::vec::Vec;

use vifast_gateway_core::{FilesService, FsError, FsKind, FsVidl};
use vifast_idl::{fs as wire, term};
use vifast_rt::{entry, heap_reset, BumpAlloc};
use vifast_user_abi::{
    call, info, info_label, info_length, init_ipc_buffer, peek_u64, poke_u64, put, send,
    set_recv_window, set_send_caps, syscall7, yield_now, SYS_CALL, SYS_RECV,
};

#[global_allocator]
static ALLOC: BumpAlloc = BumpAlloc;

/// Ô `Endpoint` FS (`ep::FS` — rig copy từ cnode gốc).
const FS_EP: u64 = 7;
/// Ô `Endpoint` term (rig copy ô gốc 53 từ `termsrv`).
const TERM_EP: u64 = 8;
/// Ô `Endpoint` dịch vụ của `fsbridge` (shell `Call` qua bản copy ô gốc 58).
const SVC_EP: u64 = 9;
/// Ô `Reply` — kernel cài reply cap của shell mỗi `Recv`.
const REPLY_SLOT: u64 = 29;
/// Ô `VSpace` self (đích `Frame.Map`).
const SELF_VSPACE: u64 = 35;
/// Ô `Frame` data 4 KiB (buffer cap + vùng `put`).
const DATA_CAP: u64 = 44;
/// VA map `Frame` data (ngoài segment/stack/IPC buffer/ring, khuôn `termsrv`).
const DATA_VA: u64 = 0x6060_0000;
/// Offset vùng `text` trong data frame cho `term.put` (cùng `BUF_OFF` phía shell/termsrv).
const TEXT_OFF: usize = 128;
/// Trần một lượt `term.put` (1.024 B staging của lõi termsrv trừ biên an toàn).
const PUT_MAX: usize = 384;
/// Nhãn IPC shell → fsbridge (0x7F1; bit REPLY của stub sinh không dùng ở đường này).
const LABEL_REQ: u32 = 0x7F1;
/// Cờ trong `mr3` của chunk: bit 0 = chunk cuối của dòng (thi hành + ack sau dòng này).
const FLAG_LAST: u64 = 1;
/// Trần một dòng lệnh (đường đi + hex gộp vẫn theo từng dòng ≤ trần shell 64 B khi qua
/// forwarder; trần này là lưới an toàn cho `rename` hai đường).
const MAX_LINE: usize = 512;
/// Trần đọc một tệp trong một lượt (heap 8 KiB sau `heap_reset`).
const READ_MAX: usize = 6_000;
/// Reply thô khi IPC/id ép hỏng: `ERR | 2 << 8` (`error_of` ⇒ `FsError::Abi(2)` — không đoán).
const RAW_ERR: u32 = 2 | (2 << 8);
/// Cờ `Frame.Map` RAM: R|W|U (khớp `termsrv_qemu`).
const MAP_FLAGS: u64 = (1 << 0) | (1 << 1) | (1 << 3);
/// Method `Frame.Map` (`spec/abi.toml`).
const FRAME_MAP_METHOD: u32 = 0;

/// Backend `fs.vidl` thật: mỗi method = một `Call` chặn tới `FS_EP` bằng stub sinh
/// `vifast_idl::fs` (đúng khuôn `u1b_std::fs::KernelIpc` nhưng giữ nguyên `u32` reply —
/// `END`/`ERR` đi thẳng về `FilesService`, không qua lớp lossy).
pub struct GuestFs;

fn pack24(path: &[u8]) -> [u8; 24] {
    let mut out = [0u8; 24];
    let n = path.len().min(24);
    out[..n].copy_from_slice(&path[..n]);
    out
}

/// Chép `bytes` vào data frame tại `off` (word LE qua shim — không deref thô).
fn frame_store(off: usize, bytes: &[u8]) {
    let mut i = 0usize;
    while i < bytes.len() {
        let mut word = [0u8; 8];
        let take = (bytes.len() - i).min(8);
        word[..take].copy_from_slice(&bytes[i..take + i]);
        poke_u64(DATA_VA + (off + i) as u64, u64::from_le_bytes(word));
        i += 8;
    }
}

/// Đọc `out.len()` byte từ data frame tại `off`.
fn frame_load(off: usize, out: &mut [u8]) {
    let mut i = 0usize;
    while i < out.len() {
        let word = peek_u64(DATA_VA + (off + i) as u64).to_le_bytes();
        let take = (out.len() - i).min(8);
        out[i..i + take].copy_from_slice(&word[..take]);
        i += 8;
    }
}

/// Một `Call(FS_EP)`: đặt send caps (buffer cap ô 44 khi method cần), gọi, giải reply thô
/// `status | value << 8` bằng stub sinh (sai label/length ⇒ [`RAW_ERR`], fail-closed).
fn call_fs(raw_info: u64, mr: [u64; 4], with_buffer: bool) -> u32 {
    if with_buffer {
        set_send_caps(&[DATA_CAP]);
    } else {
        set_send_caps(&[]);
    }
    let r = call(FS_EP, raw_info, mr);
    if r[0] != 0 {
        return RAW_ERR;
    }
    let reply = [r[3], r[4], r[5], r[6]];
    match wire::decode_reply(info_label(r[2]), info_length(r[2]), &reply) {
        Some((_, v)) => v as u32,
        None => RAW_ERR,
    }
}

impl FsVidl for GuestFs {
    fn open(&mut self, path: &[u8]) -> u32 {
        let (raw, mr) = wire::encode_open(pack24(path), path.len() as u32);
        call_fs(raw, mr, false)
    }
    fn read(&mut self, fd: u32, off: u64, buf: &mut [u8]) -> u32 {
        let (raw, mr) = wire::encode_read(fd, off, buf.len() as u32);
        let reply = call_fs(raw, mr, true);
        if reply & 0xFF == 0 {
            let n = ((reply >> 8) & 0xFF_FFFF) as usize;
            let cap = buf.len();
            frame_load(0, &mut buf[..n.min(cap)]);
        }
        reply
    }
    fn write(&mut self, fd: u32, off: u64, buf: &[u8]) -> u32 {
        frame_store(0, buf);
        let (raw, mr) = wire::encode_write(fd, off, buf.len() as u32);
        call_fs(raw, mr, true)
    }
    fn close(&mut self, fd: u32) -> u32 {
        let (raw, mr) = wire::encode_close(fd);
        call_fs(raw, mr, false)
    }
    fn mkdir(&mut self, path: &[u8]) -> u32 {
        let (raw, mr) = wire::encode_mkdir(pack24(path), path.len() as u32);
        call_fs(raw, mr, false)
    }
    fn unlink(&mut self, path: &[u8]) -> u32 {
        let (raw, mr) = wire::encode_unlink(pack24(path), path.len() as u32);
        call_fs(raw, mr, false)
    }
    fn rename(&mut self, from: &[u8], to: &[u8]) -> u32 {
        frame_store(0, &pack24(from));
        frame_store(24, &pack24(to));
        let (raw, mr) = wire::encode_rename(0, from.len() as u32, 24, to.len() as u32);
        call_fs(raw, mr, true)
    }
    fn readdir(&mut self, fd: u32, index: u32, name: &mut [u8]) -> u32 {
        let (raw, mr) = wire::encode_readdir(fd, index);
        let reply = call_fs(raw, mr, true);
        if reply & 0xFF == 0 {
            let n = ((reply >> 8) & 0xFF_FFFF) as usize;
            let cap = name.len();
            frame_load(0, &mut name[..n.min(cap)]);
        }
        reply
    }
    fn stat(&mut self, fd: u32, info: &mut [u8; 16]) -> u32 {
        let (raw, mr) = wire::encode_stat(fd);
        let reply = call_fs(raw, mr, true);
        if reply & 0xFF == 0 {
            frame_load(0, info);
        }
        reply
    }
    fn sync(&mut self, fd: u32) -> u32 {
        let (raw, mr) = wire::encode_sync(fd);
        call_fs(raw, mr, false)
    }
}

/// Tên lỗi ngắn cho dòng `# fsreply … err=<slug>` (đủ phân biệt, không số bịa).
fn err_slug(e: &FsError) -> &'static str {
    match e {
        FsError::Abi(_) => "Abi",
        FsError::NoFs => "NoFs",
        FsError::End => "End",
        FsError::Protocol => "Protocol",
        FsError::BadPath => "BadPath",
        FsError::PathTooLong => "PathTooLong",
        FsError::TooLarge => "TooLarge",
        FsError::TooManyEntries => "TooManyEntries",
    }
}

/// `term.put` một lát ≤ [`PUT_MAX`] qua buffer cap data frame (offset [`TEXT_OFF`]).
/// `false` ⇔ termsrv vắng/Call hỏng — caller in thẳng `DebugPutStr` (không mất chữ).
fn term_put_once(bytes: &[u8]) -> bool {
    frame_store(TEXT_OFF, bytes);
    set_send_caps(&[DATA_CAP]);
    let (raw, mr) = term::encode_put(bytes.len() as u32);
    let r = call(TERM_EP, raw, mr);
    if r[0] != 0 {
        return false;
    }
    let label = info_label(r[2]);
    let length = info_length(r[2]);
    term::decode_put_reply(label, length).is_some()
}

/// Gửi reply text (chia lô ≤ [`PUT_MAX`]); termsrv vắng ⇒ rơi về `DebugPutStr` nguyên văn.
fn put_text(bytes: &[u8]) {
    let mut sent = 0usize;
    while sent < bytes.len() {
        let end = (sent + PUT_MAX).min(bytes.len());
        if !term_put_once(&bytes[sent..end]) {
            put(&bytes[sent..]);
            return;
        }
        sent = end;
    }
}

/// Một dòng reply dựng trên stack (đủ cho header/entry; tên dài đi thẳng bằng nhiều `put`).
struct Out {
    buf: [u8; 200],
    len: usize,
}

impl Out {
    fn new() -> Self {
        Self { buf: [0; 200], len: 0 }
    }
    fn push(&mut self, b: &[u8]) {
        let take = (self.buf.len() - self.len).min(b.len());
        self.buf[self.len..self.len + take].copy_from_slice(&b[..take]);
        self.len += take;
    }
    fn flush(&self) {
        put_text(&self.buf[..self.len]);
    }
}

fn push_u64(out: &mut Out, mut v: u64) {
    let mut tmp = [0u8; 20];
    let mut n = 0usize;
    if v == 0 {
        tmp[0] = b'0';
        n = 1;
    }
    while v > 0 {
        tmp[n] = b'0' + (v % 10) as u8;
        n += 1;
        v /= 10;
    }
    let mut i = 0usize;
    while i < n {
        let b = tmp[n - 1 - i];
        out.push(&[b]);
        i += 1;
    }
}

fn hex_digit(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Thi hành một dòng đã lắp-complete; trả `true` ⇔ đã chạy xong một **lệnh trọn**
/// (dòng `#fsreq` đơn lẻ hoặc `#fsend` của `write`) — điểm gọi `heap_reset` + ack chỉ khi
/// `true` (các dòng `write`/`#fsdata` trung gian không ack riêng: shell chờ ack theo dòng
/// mình gửi nên thực ra ack **mỗi dòng** ở vòng chính; hàm này báo lỗi mềm qua slug).
struct Session {
    svc: FilesService<GuestFs>,
    write_path: [u8; 24],
    write_len: usize,
    write_acc: Vec<u8>,
}

impl Session {
    fn reply_err(&self, op: &[u8], slug: &[u8]) {
        let mut o = Out::new();
        o.push(b"# fsreply op=");
        o.push(op);
        o.push(b" err=");
        o.push(slug);
        o.push(b"\n# fsend\n");
        o.flush();
    }

    fn handle_line(&mut self, line: &[u8]) {
        if line.starts_with(b"#fsreq ") {
            self.handle_req(&line[7..]);
        } else if line.starts_with(b"#fsdata ") {
            self.handle_data(&line[8..]);
        } else if line == b"#fsend" {
            self.finish_write();
        }
    }

    fn handle_data(&mut self, hex: &[u8]) {
        if self.write_len == 0 {
            return; // dữ liệu mồ côi — bỏ qua có chủ ý (không có lệnh write mở)
        }
        let mut i = 0usize;
        while i + 1 < hex.len() {
            if let (Some(h), Some(l)) = (hex_digit(hex[i]), hex_digit(hex[i + 1])) {
                self.write_acc.push((h << 4) | l);
            }
            i += 2;
        }
    }

    fn finish_write(&mut self) {
        if self.write_len == 0 {
            return;
        }
        let path = &self.write_path[..self.write_len];
        let path_str = core::str::from_utf8(path).unwrap_or("");
        let data = core::mem::take(&mut self.write_acc);
        match self.svc.write_file(path_str, &data, true) {
            Ok(n) => {
                let mut o = Out::new();
                o.push(b"# fsreply op=write path=");
                o.push(path);
                o.push(b" ok=1 bytes=");
                push_u64(&mut o, n as u64);
                o.push(b"\n# fsend\n");
                o.flush();
            }
            Err(e) => self.reply_err(b"write", err_slug(&e).as_bytes()),
        }
        self.write_len = 0;
    }

    fn handle_req(&mut self, rest: &[u8]) {
        // Tách theo khoảng trắng: <op> [arg1 [arg2]] (đường dẫn không chứa khoảng trắng là
        // hợp đồng của đường text này; `fs.vidl` tự kiểm phần còn lại).
        let mut parts: [&[u8]; 3] = [&[], &[], &[]];
        let mut count = 0usize;
        let mut i = 0usize;
        while i < rest.len() && count < 3 {
            while i < rest.len() && rest[i] == b' ' {
                i += 1;
            }
            if i >= rest.len() {
                break;
            }
            let start = i;
            while i < rest.len() && rest[i] != b' ' {
                i += 1;
            }
            parts[count] = &rest[start..i];
            count += 1;
        }
        if count == 0 {
            return;
        }
        let op = parts[0];
        let arg = parts[1];
        let arg2 = parts[2];
        let arg_str = core::str::from_utf8(arg).unwrap_or("");
        if op == b"list" {
            match self.svc.list_dir(arg_str) {
                Ok(entries) => {
                    let mut o = Out::new();
                    o.push(b"# fsreply op=list path=");
                    o.push(arg);
                    o.push(b" ok=1\n");
                    o.flush();
                    for e in &entries {
                        let mut eout = Out::new();
                        eout.push(b"# fsentry ");
                        eout.push(&[e.kind.ui_char() as u8]);
                        eout.push(b" ");
                        push_u64(&mut eout, e.size);
                        eout.push(b" ");
                        push_u64(&mut eout, e.ino);
                        eout.push(b" ");
                        eout.push(e.name.as_bytes());
                        eout.push(b"\n");
                        eout.flush();
                    }
                    put_text(b"# fsend\n");
                }
                Err(e) => self.reply_err(op, err_slug(&e).as_bytes()),
            }
        } else if op == b"read" {
            match self.svc.read_file(arg_str, READ_MAX) {
                Ok(data) => {
                    let mut o = Out::new();
                    o.push(b"# fsreply op=read path=");
                    o.push(arg);
                    o.push(b" ok=1 bytes=");
                    push_u64(&mut o, data.len() as u64);
                    o.push(b"\n");
                    o.flush();
                    let mut at = 0usize;
                    while at < data.len() {
                        let take = (data.len() - at).min(24);
                        let mut line = Out::new();
                        line.push(b"# fsdata ");
                        for &b in &data[at..at + take] {
                            line.push(&[hex_char(b >> 4)]);
                            line.push(&[hex_char(b & 0xF)]);
                        }
                        line.push(b"\n");
                        line.flush();
                        at += take;
                    }
                    put_text(b"# fsend\n");
                }
                Err(e) => self.reply_err(op, err_slug(&e).as_bytes()),
            }
        } else if op == b"write" {
            let n = arg.len().min(24);
            self.write_path[..n].copy_from_slice(&arg[..n]);
            self.write_len = n;
            self.write_acc.clear();
        } else if op == b"mkdir" {
            match self.svc.mkdir(arg_str) {
                Ok(()) => self.reply_ok(op, arg),
                Err(e) => self.reply_err(op, err_slug(&e).as_bytes()),
            }
        } else if op == b"rm" {
            match self.svc.remove(arg_str) {
                Ok(()) => self.reply_ok(op, arg),
                Err(e) => self.reply_err(op, err_slug(&e).as_bytes()),
            }
        } else if op == b"rename" {
            let a = core::str::from_utf8(arg).unwrap_or("");
            let b = core::str::from_utf8(arg2).unwrap_or("");
            match self.svc.rename(a, b) {
                Ok(()) => self.reply_ok(op, arg),
                Err(e) => self.reply_err(op, err_slug(&e).as_bytes()),
            }
        } else if op == b"sync" {
            match self.svc.sync_all() {
                Ok(()) => {
                    let mut o = Out::new();
                    o.push(b"# fsreply op=sync ok=1\n# fsend\n");
                    o.flush();
                }
                Err(e) => self.reply_err(op, err_slug(&e).as_bytes()),
            }
        } else {
            self.reply_err(op, b"BadOp");
        }
    }

    fn reply_ok(&self, op: &[u8], path: &[u8]) {
        let mut o = Out::new();
        o.push(b"# fsreply op=");
        o.push(op);
        o.push(b" path=");
        o.push(path);
        o.push(b" ok=1\n# fsend\n");
        o.flush();
    }
}

fn hex_char(v: u8) -> u8 {
    match v & 0xF {
        0..=9 => b'0' + (v & 0xF),
        _ => b'a' + (v & 0xF) - 10,
    }
}

fn rt_main() {
    init_ipc_buffer();
    set_recv_window([13, 14, 15, 16]);
    // Tự map Frame data (ô 44) — nguồn của mọi buffer `fs.vidl` + vùng `term.put`.
    let map = syscall7(
        SYS_CALL,
        DATA_CAP,
        info(FRAME_MAP_METHOD, 0, false, 3),
        SELF_VSPACE,
        DATA_VA,
        MAP_FLAGS,
        0,
    );
    let map_ok = map[0] == 0;
    put(b"# fsbridge: up fs=7 term=8 svc=9 data=44 map_ok=");
    put(if map_ok { b"1\n" } else { b"0\n" });
    if !map_ok {
        // Không có buffer/data ⇒ mọi Call fs/term đều hỏng — vẫn ack lỗi từng dòng
        // (shell không treo) thay vì chết im lặng.
    }
    let mut session = Session {
        svc: FilesService::new(GuestFs),
        write_path: [0; 24],
        write_len: 0,
        write_acc: Vec::new(),
    };
    let mut line = [0u8; MAX_LINE];
    let mut len = 0usize;
    loop {
        let r = syscall7(SYS_RECV, SVC_EP, REPLY_SLOT, 0, 0, 0, 0);
        if r[0] != 0 {
            yield_now();
            continue;
        }
        let label = info_label(r[2]);
        let mr = [r[3], r[4], r[5], r[6]];
        let mut status: u64 = 0;
        if label == LABEL_REQ {
            // mr0..2 = 24 B chunk (3 word LE), mr3 = len | flags<<8.
            let chunk_len = (mr[3] & 0xFFFF) as usize;
            let last = (mr[3] >> 8) & FLAG_LAST != 0;
            let words = [mr[0], mr[1], mr[2]];
            let mut flat = [0u8; 24];
            for (i, w) in words.iter().enumerate() {
                flat[i * 8..i * 8 + 8].copy_from_slice(&w.to_le_bytes());
            }
            let take = chunk_len.min(24).min(MAX_LINE - len);
            line[len..len + take].copy_from_slice(&flat[..take]);
            len += take;
            if last {
                // Đầu vào shell đệm `\0` tới cuối ô đọc và giữ `\r` khi CRLF (đo được trên
                // máy: dòng tới dài hơn text thật kèm NUL ⇒ `BadPath`, `#fsend` không khớp)
                // ⇒ cắt mọi ký tự đệm ở đuôi trước khi thi hành.
                while len > 0 && matches!(line[len - 1], b'\0' | b'\r' | b'\n') {
                    len -= 1;
                }
                session.handle_line(&line[..len]);
                len = 0;
                // Mọi Vec/String của lượt đã chết (reply đã gửi) ⇒ thu hồi toàn heap.
                // `write_acc` là ngoại lệ có chủ ý: giữ qua các dòng của một lệnh write
                // ⇒ chỉ reset khi không có write đang mở.
                if session.write_len == 0 {
                    heap_reset();
                }
            }
        } else {
            status = 1;
        }
        let (raw, ack) = (info(LABEL_REQ, 0, false, 1), [status, 0, 0, 0]);
        let _ = send(REPLY_SLOT, raw, ack);
    }
}

#[allow(unsafe_code)]
#[no_mangle]
pub extern "C" fn _start() -> ! {
    entry(rt_main)
}
