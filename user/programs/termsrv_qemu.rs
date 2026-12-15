// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-825`** (`DM-02`, nền cho `KT-740` M2/M3) — `termsrv_qemu.elf`: tiến trình U-mode
//! **thứ 7** (ô `6` của bảng `user::MAX_PROCS` = 12 trên `profile-general`) phục vụ lõi
//! `vifast-termsrv` (`term.vidl` v1 `put`/`get`, `KT-814`) và đăng ký tên **`term`** với
//! `namesrv` qua `ns.vidl`.
//!
//! # Bằng chứng (ảnh sản phẩm — không TAP, D2-08)
//!
//! ```text
//! # term: up ok=1
//! # term: core put=1 get_end=1 out=2 ok=1
//! # term: register name=term ep=9 ok=1 cap=ok
//! ```
//!
//! * `up ok=1` — chương trình **thật** đã `sret` xuống U-mode ở ô `6` (dòng kernel
//!   `# product term: u-mode rig … slot=6 max=12` đi kèm);
//! * `core … ok=1` — lõi `vifast_termsrv` (`#![forbid(unsafe_code)]`) chạy **trong U-mode**:
//!   `term.put` qua stub sinh từ `spec/protocols/term.vidl` (`vifast_idl::term`) rồi `get`
//!   trả `END` khi input rỗng;
//! * `register … ok=1` — `ns.register(name="term")` qua `NS_EP` ô 28 (`ns.vidl`), trao cap
//!   `Endpoint` ô 9 (service endpoint của chính tiến trình này).
//!
//! # Vòng phục vụ (M2/M3 nối tiếp)
//!
//! Sau đăng ký, chương trình `Yield` vô hạn — **chưa** là server `Recv`/`Reply` của `term.vidl`
//! (việc của `KT-740` M2/M3: nhận request trên ô 9, gọi `TermSrv::handle`, `Reply` bằng
//! `Reply::encode()`). Ô cspace: `9` = `Endpoint` dịch vụ, `10` = `Tcb` self, `20` = `CNode` self,
//! `28` = `NS_EP` (copy), `29` = `Reply`, `30` = `SchedContext`, `35` = `VSpace` self,
//! `45` = `Frame` IPC buffer, `48..51` = receive window.
//!
//! Không `unsafe` (mọi syscall qua shim `vifast_user_abi`); không cấp phát, không `asm!`.
#![no_std]
#![no_main]
#![deny(unsafe_code)]

extern crate vifast_idl;
extern crate vifast_termsrv;
extern crate vifast_user_abi;

use core::fmt::{self, Write};

use vifast_idl::{ns, term};
use vifast_termsrv::{status_of, Reply, TermSrv, STATUS_END};
use vifast_user_abi::{
    init_ipc_buffer, put, set_recv_window, set_send_caps, syscall7, yield_now, SYS_CALL,
};

/// Ô `Endpoint` `namesrv` trong bố cục boot (`BootCapLayout.ns_ep`, `KT-420b`).
const NS_EP: u64 = 28;
/// Ô `Endpoint` **dịch vụ** của `termsrv` trong cspace riêng (rig `proc_termsrv::build`).
const TERM_EP_SLOT: u64 = 9;
/// Bốn ô **trống** của receive window (`Call(NS_EP)` cần window hợp lệ — `KT-436b`).
const WINDOW: [u64; 4] = [48, 49, 50, 51];
/// Tên dịch vụ đăng ký với `namesrv` (`ns.vidl` `bytes16`, tên theo *thành phần*).
const SERVICE_NAME: &[u8] = b"term";

/// Đệm một dòng ≤ 160 B — một `put`/dòng (cùng khuôn `namesrv_qemu.rs`).
struct Line {
    buf: [u8; 160],
    len: usize,
}

impl Line {
    fn new() -> Self {
        Self {
            buf: [0; 160],
            len: 0,
        }
    }

    fn flush(&self) {
        put(&self.buf[..self.len]);
    }
}

impl Write for Line {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        let room = self.buf.len() - self.len;
        let bytes = text.as_bytes();
        let take = room.min(bytes.len());
        self.buf[self.len..self.len + take].copy_from_slice(&bytes[..take]);
        self.len += take;
        if take < bytes.len() {
            Err(fmt::Error)
        } else {
            Ok(())
        }
    }
}

macro_rules! term_line {
    ($($arg:expr),* $(,)?) => {{
        let mut line = Line::new();
        let _ = write!(line, "# term: ");
        let _ = write!(line, $($arg),*);
        let _ = writeln!(line);
        line.flush();
    }};
}

/// Lõi `vifast_termsrv` **chạy trong U-mode**: một `put` qua stub `term.vidl` rồi `get` khi
/// input rỗng phải trả `END` (1) — không chạm cap/IPC nào, chứng minh crate link được vào ảnh.
fn core_selftest() {
    let mut srv = TermSrv::new();
    let mut buf = [0u8; 8];
    buf[..2].copy_from_slice(b"hi");
    let (info, mr) = term::encode_put(2);
    let label = (info & term::LABEL_MASK as u64) as u32;
    let length = ((info >> term::INFO_LENGTH_SHIFT) & 0x7f) as u8;
    let put_ok = matches!(
        srv.handle(label, length, &mr, Some(&mut buf)),
        Ok(Reply::Put)
    );
    let mut out = [0u8; 8];
    let drained = srv.drain_output(&mut out);
    let (ginfo, gmr) = term::encode_get(2);
    let glabel = (ginfo & term::LABEL_MASK as u64) as u32;
    let glength = ((ginfo >> term::INFO_LENGTH_SHIFT) & 0x7f) as u8;
    let get_end = matches!(
        srv.handle(glabel, glength, &gmr, Some(&mut buf)),
        Ok(Reply::Get(word)) if status_of(word) == STATUS_END
    );
    let ok = put_ok && get_end && drained == 2 && out[0] == b'h' && out[1] == b'i';
    term_line!(
        "core put={} get_end={} out={} ok={}",
        put_ok as u8,
        get_end as u8,
        drained,
        ok as u8
    );
}

/// `ns.register(name="term", cap=Endpoint ô 9)` một lần; in evidence cả hai nhánh.
fn register_name() {
    let mut name = [0u8; 16];
    name[..SERVICE_NAME.len()].copy_from_slice(SERVICE_NAME);
    let (info, mr) = ns::encode_register(name, SERVICE_NAME.len() as u32);
    set_send_caps(&[TERM_EP_SLOT]);
    let r = syscall7(SYS_CALL, NS_EP, info, mr[0], mr[1], mr[2], mr[3]);
    if r[0] != 0 {
        term_line!(
            "register name=term ep={} ok=0 err=Transport({})",
            TERM_EP_SLOT,
            r[0]
        );
        return;
    }
    let rinfo = r[2];
    let rmr = [r[3], r[4], r[5], r[6]];
    let label = (rinfo & ns::LABEL_MASK as u64) as u32;
    let length = ((rinfo >> ns::INFO_LENGTH_SHIFT) & 0x7f) as u8;
    match ns::decode_register_reply(label, length, &rmr) {
        Some(0) => term_line!("register name=term ep={} ok=1 cap=ok", TERM_EP_SLOT),
        Some(code) => term_line!(
            "register name=term ep={} ok=0 err=Status({})",
            TERM_EP_SLOT,
            code
        ),
        None => term_line!("register name=term ep={} ok=0 err=BadReply", TERM_EP_SLOT),
    }
}

#[allow(unsafe_code)]
#[no_mangle]
pub extern "C" fn _start() -> ! {
    init_ipc_buffer();
    set_recv_window(WINDOW);
    put(b"# term: up ok=1\n");
    core_selftest();
    register_name();
    loop {
        yield_now();
    }
}

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo<'_>) -> ! {
    // `panic` trong U-mode ⇒ mã thoát khác 0 (kernel coi tác vụ đã chết bất thường).
    vifast_user_abi::exit(99)
}
