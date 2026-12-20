// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-886`** (`DM-20`, v0.1-31) — chương trình U-mode **thử cô lập app** (ảnh rig `app-rig`).
//!
//! Chương trình này là **phía U-mode** của ca đỏ-trước/tầng trên cho `DM-20`: nó chạy dưới
//! CNode **riêng** của rig app (`proc_app.rs`, ô 11) và **không được** thấy bất kỳ cap nào của
//! ảnh cha (FS/net/GPU/input/console/Local/procsrv). Vì U-mode không có syscall "hỏi loại cap",
//! phép thử dùng `NBRecv` trên **các ô cspace nguy hiểm của cnode gốc** (`0` Untyped, `1` fault,
//! `2` proc, `3` uart, `5` ps, `6` ctl, `7` fs, `8` events, `18` exec, `21` mem, `22` loop,
//! `28` ns, `45/48` net, `51` shell buf Frame, `52` power, `53` term, `58` fsbridge, `60` ps_reply):
//!
//! * ô rỗng ⇒ `error = 1` (`InvalidCapability`), **không** side effect;
//! * có cap ⇒ `error` khác `1` (endpoint rỗng = `Busy` 14, object khác = `WrongObjectType` 2).
//!
//! Kết quả là dòng `# app: probe slots=19 present=0` (cô lập đạt) hay `# app: leak slot=7
//! err=14` (còn cap ngoài — đúng thứ `DM-20` sửa). App **không** gọi `Call` trên các ô đó để
//! không kích dịch vụ thật khi chạy trên mã cũ (vẫn in bằng chứng rò).
//!
//! Ngoài ra, cùng chương trình kiểm **bốn cap được phép** của cnode app:
//!
//! | ô | cap | phép thử | kỳ vọng |
//! |---:|---|---|---|
//! | 61 | `Endpoint` bridge request (app → gateway) | `NBSend` 0 MR (hàng rỗng) | `0` |
//! | 62 | `Endpoint` bridge event (gateway → app) | `NBRecv` | `14` (`Busy`, chưa có event) |
//! | 63 | `Frame` 4 KiB dùng chung bridge | `Call(Frame.GetAddress = 2)` | `0`, PA khác 0 |
//! | 35 | `VSpace` của chính app | `Call(method 0 — chưa cài)` | `18` (`NotSupported`) |
//!
//! Rồi in `heartbeat` qua vài lượt `Yield` và `exit(0)`; biến thể `--cfg app_fault_mode` (ELF
//! `/app_fault.elf`, ảnh `app-rig-fault`) cố ý đọc VA 0 sau heartbeat để chứng minh rig báo
//! **fault** đúng qua `fault_ep` (procsrv nhận `Exit code=139`, kernel sống tiếp).
//!
//! Không `unsafe`, không cấp phát, không `asm!`; chỉ syscall đã có (`NBRecv` 4, `NBSend` 2,
//! `Call` 0, `Yield` 8, `DebugPutStr` 12, `Exit` 14) — **0 ABI/`spec/`**.
//!
//! Mỗi dòng là **một** `DebugPutStr` (dựng sẵn trong [`Line`]) và bắt đầu bằng `\n` ⇒ không
//! bị dính vào dòng đang in dở của tiến trình khác (shell in banner nhiều syscall); log vì thế
//! có thêm dòng trống giữa các dòng `# app:`.

#![no_std]
#![no_main]

extern crate vifast_user_abi;

use vifast_user_abi::{call, exit, nb_recv, nb_send, put, set_recv_window, yield_now};
#[cfg(app_fault_mode)]
use vifast_user_abi::peek_u64;

/// Ô `Endpoint` bridge request (app → gateway) trong CNode app — khớp `proc_app.rs`.
const APP_BRIDGE_REQ_SLOT: u64 = 61;
/// Ô `Endpoint` bridge event (gateway → app) trong CNode app.
const APP_BRIDGE_EVT_SLOT: u64 = 62;
/// Ô `Frame` 4 KiB dùng chung của bridge trong CNode app.
const APP_BRIDGE_FRAME_SLOT: u64 = 63;
/// Ô `VSpace` của chính app (bố cục boot `self_vspace`).
const APP_VSPACE_SLOT: u64 = 35;

/// Các ô **cấm** phải rỗng trong CNode app — đúng các ô nguy hiểm của cnode gốc ảnh sản phẩm
/// (`ns_layout::ROWS` + hằng nội bộ `proc_boot`/`proc_termsrv`). Mọi ô này nằm ngoài bố cục
/// cnode app (`10/20/30/35/49/61/62/63`) nên không đụng cap hợp lệ của app.
const FORBIDDEN_SLOTS: [u64; 19] = [
    0,  // Untyped core
    1,  // fault endpoint (procsrv)
    2,  // proc endpoint (procsrv)
    3,  // uart endpoint
    5,  // ps endpoint (procsrv/kernel)
    6,  // SchedControl
    7,  // FS endpoint
    8,  // events endpoint
    18, // exec endpoint
    21, // mem endpoint
    22, // loop endpoint
    28, // NS_EP (namesrv)
    45, // net request endpoint
    48, // net reply endpoint
    51, // Frame buffer IPC của shell (console/shell)
    52, // PowerControl
    53, // term endpoint (termsrv)
    58, // fsbridge endpoint
    60, // PS_REPLY endpoint (termsrv desktop)
];

/// `Frame.GetAddress` = method 2 (`spec/abi.toml` `[object].Frame`).
const FRAME_GET_ADDRESS_METHOD: u32 = 2;

/// Bộ đệm một dòng log: dựng xong rồi `put` **một lần** để dòng không bị xen ký tự.
struct Line {
    buf: [u8; 96],
    len: usize,
}

impl Line {
    const fn new() -> Self {
        Self {
            buf: [0u8; 96],
            len: 0,
        }
    }

    fn clear(&mut self) {
        self.len = 0;
    }

    fn push(&mut self, bytes: &[u8]) {
        let mut index = 0usize;
        while index < bytes.len() && self.len < self.buf.len() {
            self.buf[self.len] = bytes[index];
            self.len += 1;
            index += 1;
        }
    }

    fn push_u64(&mut self, value: u64) {
        let mut digits = [0u8; 20];
        let mut count = 0usize;
        let mut v = value;
        if v == 0 {
            self.push(b"0");
            return;
        }
        while v > 0 {
            digits[count] = b'0' + (v % 10) as u8;
            v /= 10;
            count += 1;
        }
        while count > 0 {
            count -= 1;
            self.push(&digits[count..=count]);
        }
    }

    /// In number hex chữ thường, không `0x`.
    fn push_hex(&mut self, value: u64) {
        let mut digits = [0u8; 16];
        let mut count = 0usize;
        let mut v = value;
        if v == 0 {
            self.push(b"0");
            return;
        }
        while v > 0 {
            let nibble = (v & 0xf) as u8;
            digits[count] = if nibble < 10 {
                b'0' + nibble
            } else {
                b'a' + (nibble - 10)
            };
            v >>= 4;
            count += 1;
        }
        while count > 0 {
            count -= 1;
            self.push(&digits[count..=count]);
        }
    }

    /// Gửi `\n` + nội dung + `\n` như **một** syscall `DebugPutStr`: dòng của app luôn đứng
    /// riêng và **không** bị nối vào dòng đang in dở của tiến trình khác.
    fn emit(&mut self) {
        let mut out = [0u8; 98];
        out[0] = b'\n';
        let mut index = 0usize;
        while index < self.len {
            out[index + 1] = self.buf[index];
            index += 1;
        }
        out[self.len + 1] = b'\n';
        put(&out[..self.len + 2]);
        self.clear();
    }
}

#[no_mangle]
pub extern "C" fn _start() -> ! {
    // Receive window 4 ô riêng (40..43) — `NBRecv` đòi header hợp lệ với 4 CPTR **khác nhau**;
    // để 0..3 trống cho phép dò "ô rỗng" ở phần probe. Không cấp cap nào ở 4 ô này.
    set_recv_window([40, 41, 42, 43]);
    let mut line = Line::new();
    line.push(b"# app: up");
    line.emit();
    probe_forbidden();
    probe_allowed();
    run_heartbeat(3);
    #[cfg(app_fault_mode)]
    {
        let mut fault = Line::new();
        fault.push(b"# app: fault now");
        fault.emit();
        // `peek_u64(0)` ⇒ load VA 0 chưa map ⇒ trap U-mode (`Stop::Fault`); rig phải kết liễu
        // đúng TCB này qua `Machine::exit(139)` + `fault_ep` — kernel/shell sống tiếp.
        let value = peek_u64(0);
        let mut loi = Line::new();
        loi.push(b"# app: fault LOI con chay tiep");
        loi.emit();
        exit(7 + (value & 1))
    }
    #[cfg(not(app_fault_mode))]
    {
        let mut done = Line::new();
        done.push(b"# app: exit code=0");
        done.emit();
        exit(0)
    }
}

/// Dò các ô cấm bằng `NBRecv` (non-destructive khi ô rỗng); in dòng `leak` cho ô có cap.
fn probe_forbidden() {
    let mut present = 0u64;
    let mut index = 0usize;
    while index < FORBIDDEN_SLOTS.len() {
        let slot = FORBIDDEN_SLOTS[index];
        let r = nb_recv(slot);
        let err = r[0];
        if err != 1 {
            present += 1;
            let mut line = Line::new();
            line.push(b"# app: leak slot=");
            line.push_u64(slot);
            line.push(b" err=");
            line.push_u64(err);
            line.emit();
        }
        index += 1;
    }
    let mut summary = Line::new();
    summary.push(b"# app: probe slots=");
    summary.push_u64(FORBIDDEN_SLOTS.len() as u64);
    summary.push(b" present=");
    summary.push_u64(present);
    summary.emit();
}

/// Thử bốn cap **được phép** của cnode app (xem bảng đầu tệp).
fn probe_allowed() {
    // (1) bridge request: NBSend 0 MR — hàng rỗng nên enqueue thành công (`0`).
    let info = 0x6F0u64; // label thử nghiệm, 0 MR
    let req = nb_send(APP_BRIDGE_REQ_SLOT, info, [0; 4]);
    // (2) bridge event: NBRecv — chưa có event ⇒ `Busy` 14.
    let evt = nb_recv(APP_BRIDGE_EVT_SLOT);
    // (3) Frame dùng chung: Call method 2 (GetAddress), 0 MR ⇒ `(error=0, pa)`.
    let frame_info = u64::from(FRAME_GET_ADDRESS_METHOD);
    let frame = call(APP_BRIDGE_FRAME_SLOT, frame_info, [0; 4]);
    // (4) VSpace: Call method 0 (chưa cài) ⇒ `NotSupported` 18 nếu cap sống.
    let vspace = call(APP_VSPACE_SLOT, 0, [0; 4]);
    let mut line = Line::new();
    line.push(b"# app: caps req=");
    line.push_u64(req[0]);
    line.push(b" evt=");
    line.push_u64(evt[0]);
    line.push(b" frame=");
    line.push_u64(frame[0]);
    line.push(b" vspace=");
    line.push_u64(vspace[0]);
    line.push(b" pa=0x");
    line.push_hex(frame[1]);
    line.emit();
}

/// `n` lượt heartbeat: in dòng rồi `Yield` — chứng minh rig chuyển lượt thật cho app.
fn run_heartbeat(n: u64) {
    let mut i = 1u64;
    while i <= n {
        let mut line = Line::new();
        line.push(b"# app: heartbeat n=");
        line.push_u64(i);
        line.emit();
        let _ = yield_now();
        i += 1;
    }
}

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo<'_>) -> ! {
    exit(99)
}
