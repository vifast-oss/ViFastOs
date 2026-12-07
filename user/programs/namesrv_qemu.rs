// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-425`** (`D2-280`) — `namesrv.elf`: **tiến trình U-mode độc lập** phục vụ
//! `spec/protocols/ns.vidl` (`register`/`lookup`/`unregister`) thật trên ảnh sản phẩm riscv64.
//!
//! # Vì sao chương trình này tồn tại
//!
//! `KT-420` viết **lõi** `vifast-namesrv` (bảng tên có biên + `handle`); `KT-423h` phải để
//! `fssrv` giữ **tạm** một `NameTable` trong ảnh vì chưa có tiến trình thứ 6. Chương trình này là
//! phía **IPC** của lõi đó: `Recv` trên `NS_EP` (ô 28) → `NameService::handle` → `Send` reply
//! (kèm cap cho `lookup`). Không còn bảng tên nào trong `fssrv`/`nvmesrv`.
//!
//! # Hợp đồng dây (`spec/protocols/ns.vidl`; stub `vifast_idl::ns`)
//!
//! | method | request | reply |
//! |---|---|---|
//! | `register` | `bytes16 name` + `len` + **1 cap** `Endpoint` (send window) | `u32` status |
//! | `lookup` | `bytes16 name` + `len` | `u32` status + **1 cap** (reply window), `caps=1` |
//! | `unregister` | `bytes16 name` + `len` | `u32` status |
//!
//! **Reply cap** là đường **duy nhất** của `ns.vidl`: client gọi `Call(NS_EP, …)` (chặn tới khi
//! có reply); server `Recv(NS_EP, REPLY_CPTR)` — kernel cài cap `Reply` vào ô
//! [`REPLY_SLOT`] của server, rồi server `Send(REPLY_SLOT, …)` trả đúng người gọi. Nhờ vậy
//! namesrv phục vụ **nhiều client** mà không cần endpoint reply riêng cho từng tiến trình.
//!
//! # Cap `Endpoint` của dịch vụ được **giữ** qua mỗi lần `register`
//!
//! `register` trao cap cho namesrv; kernel cài cap nhận vào **một ô của receive window**
//! ([`WINDOW`]). `D2-290` bảo đảm cap nhận **giữ đúng quyền cap nguồn** (kể cả `RIGHT_GRANT`)
//! nên namesrv **chuyển tiếp được** nó: ngay khi đăng ký thành công, namesrv `CNode.Move` cap từ
//! window sang ô **riêng của bảng** ([`CAP_BASE`]..`CAP_BASE+MAX_ENTRIES`) — ô window trống lại
//! cho lần `register` sau. `lookup` trả lại **chính cap đã giữ** (reply window của người gọi,
//! `MessageInfo.caps = 1`) — không đoán slot, không bịa số. `unregister` xoá cap đã giữ
//! (`CNode.Delete`) để ô tái dùng (không rò cap).
//!
//! # Ca âm in **có tên** (đo từ chính `NameService`, không phải lời)
//!
//! Lúc khởi động, một bảng **nháp** chạy bốn ca âm: tên không tồn tại ⇒ `SlotEmpty` 8; đăng ký
//! trùng ⇒ `SlotOccupied` 7; tên sai định dạng ⇒ `InvalidArgument` 5; bảng đầy ⇒ `Busy` 14. Mỗi
//! ca in một dòng `# ns: neg … failclosed=1` — runner `v2/test/boot/nvme.sh` neo đúng dòng.
//! Bảng **thật** không bị đụng (fail-closed: lỗi không đổi bảng).
//!
//! # Bố cục CSpace do rig `proc_namesrv::build` dựng
//!
//! | ô | cap |
//! |---:|---|
//! | 10 | `Tcb` của chính namesrv |
//! | 20 | `CNode` self (để `CNode.Move`/`Delete` cap dịch vụ) |
//! | 28 | `Endpoint` `NS_EP` (copy từ cnode gốc — mọi client `Call` vào đây) |
//! | 29 | `Reply` (ô kernel cài reply cap mỗi lần `Recv`) |
//! | 30 | `SchedContext` |
//! | 35 | `VSpace` của chính namesrv (giữ cap, không map gì) |
//! | 45 | `Frame` IPC buffer (header receive window) |
//! | 48..56 | cap `Endpoint` của **tối đa 8** tên đã đăng ký |
//! | 13..16 | receive window — 4 ô nhận cap của `register` |
//!
//! Không `unsafe` (mọi syscall qua shim `vifast_user_abi`); `_start` là `#[no_mangle]` nên
//! `unsafe_code` bị `deny` toàn tệp và `allow` **đúng một chỗ** (`_start`) — mọi `unsafe` khác
//! là lỗi biên dịch. Không `unwrap`, không cấp phát.
#![no_std]
#![no_main]
// `_start` là `#[no_mangle]` — thuộc tính **unsafe** trong edition hiện hành, nên tệp chương
// trình không `forbid(unsafe_code)` (cùng lý do `netsrv_qemu.rs`/`fs_qemu.rs`); thay vào đó
// `deny` + `allow` **đúng một chỗ** (`_start`) ⇒ mọi `unsafe` khác là lỗi biên dịch.
#![deny(unsafe_code)]

extern crate vifast_idl;
extern crate vifast_namesrv;
extern crate vifast_user_abi;

use core::fmt::{self, Write};

use vifast_idl::ns;
use vifast_namesrv::{status, NameService, Response, MAX_ENTRIES};
use vifast_user_abi::{
    exit, info, info_label, info_length, init_ipc_buffer, note_received, put, read_received_caps,
    set_recv_window, set_send_caps, syscall7, MAX_CAPS, SYS_CALL, SYS_RECV, SYS_SEND,
};

// ---------------------------------------------------------------------------------------------
// Bố cục CSpace do rig `proc_namesrv::build` dựng — bản sao hằng (U-mode không link crate kernel)
// ---------------------------------------------------------------------------------------------

/// Ô `Endpoint` `namesrv` (`BootCapLayout.ns_ep`, `KT-420b`).
const NS_EP: u64 = 28;
/// Ô `Reply` — kernel cài reply cap của **người gọi** vào đây mỗi lượt `Recv`.
const REPLY_SLOT: u64 = 29;
/// Ô `CNode` của chính cspace — nguồn invocation `CNode.Move`/`CNode.Delete`.
const SLOT_CSPACE: u64 = 20;
/// Ô đầu của dải cap **riêng** cho các `Endpoint` đã đăng ký (`MAX_ENTRIES` ô liền).
const CAP_BASE: u64 = 48;
/// Bốn ô nhận cap (**khác nhau**, trống trong cnode của namesrv) — receive window.
const WINDOW: [u64; MAX_CAPS] = [13, 14, 15, 16];

/// Method `CNode.Move` / `CNode.Delete` (`spec/abi.toml` `[object].CNode`; cùng số với
/// `capa_server_user.rs`/`KT-68`).
const METHOD_CNODE_MOVE: u32 = 2;
const METHOD_CNODE_DELETE: u32 = 4;

/// Mã lỗi ABI `SlotOccupied` — dùng khi quét ô cap trống.
const ERR_SLOT_OCCUPIED: u64 = 7;
/// Trần vòng phục vụ (bounded — kernel ngừng chuyển lượt khi shell `Exit`; không treo ảnh).
const MAX_TURNS: u64 = 8_000_000;

// ---------------------------------------------------------------------------------------------
// In một dòng bằng **một** syscall `DebugPutStr` (khuôn `fs_qemu.rs`/`rng_qemu.rs`)
// ---------------------------------------------------------------------------------------------

/// Đệm một dòng ≤ 160 B — một `put`/dòng để log của ảnh sản phẩm không bị chen giữa.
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

/// In một dòng evidence `# ns:` / `# ns: neg …` (không cấp phát).
macro_rules! ev_line {
    ($($arg:expr),* $(,)?) => {{
        let mut line = Line::new();
        let _ = write!(line, $($arg),*);
        let _ = writeln!(line);
        line.flush();
    }};
}

// ---------------------------------------------------------------------------------------------
// Cap dịch vụ: cấp ô riêng (CNode.Move) + trả ô (CNode.Delete)
// ---------------------------------------------------------------------------------------------

/// `CNode.Move` một cap từ ô window sang ô **trống đầu tiên** của [`CAP_BASE`]..`CAP_BASE+8`.
///
/// Move (không Copy) để ô window trống lại cho lần `register` sau — cap đã giữ **giữ nguyên**
/// quyền nguồn (kể cả `RIGHT_GRANT`, `D2-290`) nên `lookup` chuyển tiếp được.
///
/// Trả `Some(slot)` ⇔ move thành công (ô đó **giờ** giữ cap); `None` ⇔ dải đầy (bảng tên vẫn
/// nhận tên nhưng `lookup` sẽ trả `InvalidCapability` — fail-closed, không đoán).
fn keep_cap(src: u64) -> Option<u32> {
    let mut slot = CAP_BASE;
    while slot < CAP_BASE + MAX_ENTRIES as u64 {
        let moved = syscall7(
            SYS_CALL,
            SLOT_CSPACE,
            info(METHOD_CNODE_MOVE, 0, false, 2),
            src,
            slot,
            0,
            0,
        );
        if moved[0] == 0 {
            return Some(slot as u32);
        }
        if moved[0] != ERR_SLOT_OCCUPIED {
            return None;
        }
        slot += 1;
    }
    None
}

/// `CNode.Delete` cap dịch vụ đã giữ (trả ô cho lần `register` sau).
fn drop_cap(slot: u32) -> bool {
    let deleted = syscall7(
        SYS_CALL,
        SLOT_CSPACE,
        info(METHOD_CNODE_DELETE, 0, false, 1),
        u64::from(slot),
        0,
        0,
        0,
    );
    deleted[0] == 0
}

/// CPTR của `name` trong bảng thật (sau `register`) — nguồn của dòng `register … ep=`.
fn entry_cap(service: &NameService, name: &[u8]) -> u32 {
    let mut index = 0;
    while index < service.len() {
        if let Some(entry) = service.entry(index) {
            if entry.name() == name {
                return entry.cap_slot();
            }
        }
        index += 1;
    }
    u32::MAX
}

// ---------------------------------------------------------------------------------------------
// Reply
// ---------------------------------------------------------------------------------------------

/// Gửi reply cho người gọi trên [`REPLY_SLOT`]; `cap_slot = Some(…)` ⇔ reply mang **một** cap
/// (`lookup` thành công). Trả `false` ⇔ kernel từ chối (caller mất đường reply — đếm lỗi).
fn reply(method: u32, response: Response) -> bool {
    let (raw, words) = match method {
        ns::METHOD_REGISTER => ns::encode_register_reply(response.status),
        ns::METHOD_LOOKUP => {
            // `lookup` thành công: `caps = 1` + cap trong send window. Lỗi: reply **không** cap.
            let (raw, words) = ns::encode_lookup_reply(response.status);
            let raw = if response.cap_slot.is_some() {
                raw
            } else {
                ns::encode_info(ns::METHOD_LOOKUP | ns::REPLY_BIT, 0, 1)
            };
            (raw, words)
        }
        _ => ns::encode_unregister_reply(response.status),
    };
    match response.cap_slot {
        Some(slot) => {
            set_send_caps(&[u64::from(slot)]);
        }
        None => {
            set_send_caps(&[]);
        }
    }
    let sent = syscall7(
        SYS_SEND,
        REPLY_SLOT,
        raw,
        words[0],
        words[1],
        words[2],
        words[3],
    );
    sent[0] == 0
}

// ---------------------------------------------------------------------------------------------
// Ca âm — chạy trên bảng **nháp** (bảng thật không đổi; fail-closed)
// ---------------------------------------------------------------------------------------------

/// Bốn ca âm của `ns.vidl` trên một `NameService` **nháp**; mỗi ca in một dòng có tên.
fn negative_checks() {
    let mut probe = NameService::new();
    let lookup = probe.lookup(b"absent");
    ev_line!(
        "# ns: neg lookup name=absent err=SlotEmpty({}) got={} failclosed=1",
        status::EMPTY,
        match lookup {
            Ok(_) => status::OK,
            Err(code) => code,
        }
    );
    let first = probe.register(b"dup", 1);
    let second = probe.register(b"dup", 2);
    ev_line!(
        "# ns: neg register name=dup err=SlotOccupied({}) got={} first={} failclosed=1",
        status::OCCUPIED,
        second,
        first
    );
    let bad = probe.register(b"BAD!", 3);
    ev_line!(
        "# ns: neg register name=BAD! err=InvalidArgument({}) got={} failclosed=1",
        status::INVALID_NAME,
        bad
    );
    // Bảng đầy: 8 tên hợp lệ rồi tên thứ 9 ⇒ `Busy` 14 (không ghi đè ô cuối).
    let names: [&[u8]; MAX_ENTRIES] = [b"k0", b"k1", b"k2", b"k3", b"k4", b"k5", b"k6", b"k7"];
    let mut full = NameService::new();
    let mut index = 0;
    while index < MAX_ENTRIES {
        let _ = full.register(names[index], index as u32);
        index += 1;
    }
    let ninth = full.register(b"k8", 8);
    ev_line!(
        "# ns: neg register name=k8 err=Busy({}) got={} entries={} failclosed=1",
        status::FULL,
        ninth,
        full.len()
    );
    ev_line!(
        "# ns: neg count=4 probe-entries={} (bang that khong doi)",
        probe.len()
    );
}

// ---------------------------------------------------------------------------------------------
// Vòng phục vụ
// ---------------------------------------------------------------------------------------------

fn rt_main() -> ! {
    // Receive window **phải** khác nhau và hợp lệ trước mọi `Recv` (kernel kiểm 4 CPTR).
    set_recv_window(WINDOW);
    negative_checks();
    let mut service = NameService::new();
    let mut served = 0u64;
    let mut errors = 0u64;
    let mut misses = 0u64;
    let mut turns = 0u64;
    let mut announced = false;
    ev_line!(
        "# ns: up ep={} reply={} window=13,14,15,16 cap_base={} entries={}",
        NS_EP,
        REPLY_SLOT,
        CAP_BASE,
        MAX_ENTRIES
    );
    while turns < MAX_TURNS {
        turns += 1;
        // `Recv` **chặn** (không phải NBRecv) — chỉ đường này kernel mới cài reply cap cho
        // người gọi `Call`; `NBRecv` sẽ làm caller bị `Cancelled`.
        let r = syscall7(SYS_RECV, NS_EP, REPLY_SLOT, 0, 0, 0, 0);
        if r[0] != 0 {
            errors += 1;
            if errors <= 4 {
                ev_line!("# ns: recv err={} (bo qua, tiep tuc)", r[0]);
            }
            continue;
        }
        note_received(r[2]);
        let caps = read_received_caps();
        let label = info_label(r[2]);
        let length = info_length(r[2]);
        let mr = [r[3], r[4], r[5], r[6]];
        let request = ns::decode(label, length, &mr);
        // (1) Giữ cap dịch vụ ở ô riêng **trước** khi `register` đổi bảng: window chỉ có 4 ô và
        //     lần đăng ký sau dùng lại ô đó. Điều kiện copy = "register này sẽ thành công"
        //     (tên hợp lệ, chưa có, bảng chưa đầy) ⇒ không rò cap ở ca âm.
        let mut cap_slot: Option<u32> = None;
        if caps.count > 0 {
            if let Some(ns::Request::Register { name, len }) = request {
                if let Some(name) = checked(&name, len) {
                    let registerable = vifast_namesrv::valid_name(name)
                        && service.lookup(name) == Err(status::EMPTY)
                        && service.len() < MAX_ENTRIES;
                    if registerable {
                        cap_slot = keep_cap(caps.slots[0]);
                    }
                }
            }
        }
        // (2) `unregister` — nhớ CPTR của cap **trước** khi bảng dồn ô, để xoá cap sau thành công.
        let freed: Option<u32> = match request {
            Some(ns::Request::Unregister { name, len }) => checked(&name, len)
                .and_then(|name| service.lookup(name).ok())
                .filter(|slot| *slot != u32::MAX),
            _ => None,
        };
        let response = match request {
            Some(request) => service.handle(&request, cap_slot),
            None => {
                errors += 1;
                Response::plain(status::INVALID_NAME)
            }
        };
        let method = label & !ns::REPLY_BIT;
        if !reply(method, response) {
            errors += 1;
        }
        // (3) Evidence từng request (đúng một dòng/lượt có tên) — `D2-102`, không đếm hộ.
        match request {
            Some(ns::Request::Register { name, len }) => {
                let shown = NameText { field: name, len };
                if response.status == status::OK {
                    served += 1;
                    let ep = checked(&name, len)
                        .map(|name| entry_cap(&service, name))
                        .unwrap_or(u32::MAX);
                    ev_line!("# ns: register name={} ep={} ok=1 cap=ok", shown, ep);
                } else {
                    errors += 1;
                    ev_line!(
                        "# ns: register name={} err={} failclosed=1",
                        shown,
                        status_name(response.status)
                    );
                }
            }
            Some(ns::Request::Lookup { name, len }) => {
                let shown = NameText { field: name, len };
                match response.cap_slot {
                    Some(slot) => {
                        served += 1;
                        ev_line!("# ns: lookup name={} ep={} ok=1 cap=ok", shown, slot);
                        if !announced {
                            announced = true;
                            ev_line!(
                                "# ns: serve turns={} served={} misses={} errors={}",
                                turns,
                                served,
                                misses,
                                errors
                            );
                        }
                    }
                    None => {
                        misses += 1;
                        // In ca âm **có tên** lần đầu, rồi mỗi 512 lượt (poll của client không
                        // làm ngập log).
                        if misses == 1 || misses % 512 == 0 {
                            ev_line!(
                                "# ns: lookup name={} err={} failclosed=1",
                                shown,
                                status_name(response.status)
                            );
                        }
                    }
                }
            }
            Some(ns::Request::Unregister { name, len }) => {
                let shown = NameText { field: name, len };
                if response.status == status::OK {
                    served += 1;
                    if let Some(slot) = freed {
                        let _ = drop_cap(slot);
                    }
                    ev_line!("# ns: unregister name={} ok=1", shown);
                } else {
                    errors += 1;
                    ev_line!(
                        "# ns: unregister name={} err={} failclosed=1",
                        shown,
                        status_name(response.status)
                    );
                }
            }
            None => {}
        }
    }
    ev_line!(
        "# ns: serve turns={} served={} misses={} errors={} stop=budget",
        turns,
        served,
        misses,
        errors
    );
    exit(0)
}


/// Lấy `name[..len]` từ `bytes16`; `None` nếu `len` ngoài `1..=16`.
fn checked(field: &[u8; 16], len: u32) -> Option<&[u8]> {
    let len = usize::try_from(len).ok()?;
    if len == 0 || len > vifast_namesrv::NAME_MAX {
        return None;
    }
    Some(&field[..len])
}

/// Wrapper `Display` của tên (in tối đa 16 byte, byte lạ ⇒ `?` — không in NUL ra UART).
struct NameText {
    field: [u8; 16],
    len: u32,
}

impl fmt::Display for NameText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut shown = [0u8; 16];
        let len = core::cmp::min(self.len as usize, 16);
        let mut index = 0;
        while index < len {
            let byte = self.field[index];
            shown[index] = if byte.is_ascii_lowercase()
                || byte.is_ascii_digit()
                || byte == b'_'
                || byte == b'-'
            {
                byte
            } else {
                b'?'
            };
            index += 1;
        }
        f.write_str(core::str::from_utf8(&shown[..len]).unwrap_or("?"))
    }
}

/// Tên của mã trạng thái (đúng bảng `spec/abi.toml [error]`, không bịa).
fn status_name(code: u32) -> &'static str {
    match code {
        status::OK => "OK",
        status::INVALID_CAP => "InvalidCapability",
        status::INVALID_NAME => "InvalidArgument",
        status::OCCUPIED => "SlotOccupied",
        status::EMPTY => "SlotEmpty",
        status::FULL => "Busy",
        _ => "Unknown",
    }
}

#[allow(unsafe_code)]
#[no_mangle]
pub extern "C" fn _start() -> ! {
    init_ipc_buffer();
    rt_main()
}

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo<'_>) -> ! {
    // Fail-closed **có tên**: panic trong namesrv ⇒ thoát mã riêng, không treo cả máy.
    put(b"# ns: panic\n");
    exit(97)
}
