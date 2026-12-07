// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-424`** (`D2-274` R4, `D2-275` Q4) — **bảng tên → ô cspace** của ảnh, có biên: *một*
//! nguồn cho bố cục cspace mà kernel dựng và mọi chương trình U-mode dùng.
//!
//! # Vì sao tệp này tồn tại (thay cho 12 hằng hằng endpoint hardcode)
//!
//! `KT-420b` mở **Ratchet Sunset** cho các hằng endpoint legacy: từ `boot_abi = 2` chúng **không
//! còn** thuộc `[boot_caps]`/`BootCapLayout`, chỉ là bảng nội bộ **kernel ↔ userland** bị chép tay
//! ở hai phía rồi canh bằng `v2/tools/check-boot-abi.py` (so **từng giá trị** của bản sao U-mode).
//! Cách đó vẫn là **hai nguồn**: đổi một ô ở kernel là phải sửa bản sao ở 3–4 chương trình, và
//! `KT-424` đã xoá 12 hằng đó khỏi `proc_abi.rs`.
//!
//! Nay **một** bảng có biên (đúng khuôn `NameTable` đã merge ở `v2/user/namesrv` — `MAX_ENTRIES`
//! ô, tên `[a-z0-9_-]{1,16}` theo `spec/protocols/ns.vidl` `bytes16`, tra cứu theo **tên**) là
//! nguồn duy nhất: kernel **và** chương trình U-mode `#[path]`-include **cùng** tệp này (khuôn
//! `init/ring_common.rs`/`init/pager_common.rs` đã dùng), nên không còn bản sao nào để trôi.
//!
//! # Vì sao là bảng *tên*, không phải hằng số rời
//!
//! * Mã nguồn không còn viết `ep::PROC = 2`; nó viết `ep::PROC` — **tra cứu theo tên** qua
//!   [`lookup`], và giá trị chỉ tồn tại **một lần** trong [`ROWS`]. Hằng [`ep::PROC`] là kết quả
//!   `const`-eval của [`lookup`] (`const fn`), nên tên sai là **lỗi biên dịch**, không phải lỗi
//!   lúc chạy.
//! * `v2/tools/check-boot-abi.py` đọc **chính** [`ROWS`] (parse dòng `Row { name: …, slot: … }`)
//!   và canh: tên hợp lệ/không trùng, ô trong `0..max_caps`, không thiếu dòng cho hằng nào, và
//!   **không** tệp kernel/U-mode nào được mọc lại `const endpoint`/số literal của bảng.
//!
//! # `namesrv` chưa là tiến trình độc lập
//!
//! `KT-423h` để `fssrv` giữ **tạm** bảng tên trong ảnh (`fssrv::ns`, đúng ngữ nghĩa `ns.vidl`:
//! `register`/`lookup`/`unregister`) vì `MAX_PROCS` là hằng bố cục (chưa có tiến trình thứ 6).
//! Bảng dưới đây là **phần bố cục** mà kernel dựng cspace: nó gieo tên cho các endpoint **do
//! kernel cấp phát ô** (fault/proc/reply/ps/ctl/events/echo/fs/exec/mem/loop/uart), còn endpoint
//! **do dịch vụ tự đăng ký** (`blk`, `rng`, `net`, `fs` server) vẫn đi qua `ns.register` runtime
//! của `fssrv::ns`/`vifast-namesrv` — hai bảng **cùng ngữ nghĩa tên** (`ns.vidl`), cùng fail-closed
//! (`SlotEmpty`/`SlotOccupied`/`Busy`).
//!
//! Không logic, không `unsafe`, không cấp phát; `no_std` + host-testable.

#![allow(dead_code)]

/// Số byte tối đa của một tên — trùng `bytes16` của `ns.vidl`/`vifast-namesrv::NAME_MAX`.
pub const NAME_MAX: usize = 16;

/// Số dòng tối đa của bảng (biên cứng — đầy thì **không** thêm âm thầm).
pub const MAX_NAMES: usize = 24;

/// Một dòng: **tên** dịch vụ/endpoint + ô cspace mà kernel đặt cap của nó.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    /// Tên theo `ns.vidl` (`[a-z0-9_-]`, `1..=16` byte).
    pub name: &'static [u8],
    /// Ô cspace (CPTR) của cap `Endpoint`/`SchedControl` tương ứng.
    pub slot: usize,
}

/// **Nguồn duy nhất** của bố cục cspace dùng chung (kernel ↔ U-mode, mọi arch).
///
/// Ô `7` (`fs`) là endpoint request **FS U-mode** trong cspace gốc của ảnh sản phẩm (`KT-422c`);
/// ô `9` (`echo`) chỉ ảnh `ktest` aarch64 dùng (`k5user`), giữ trong bảng để mọi arch đọc **một**
/// nguồn. Hai ô này **không** đụng nhau (`7` ≠ `9`) và không trùng ô nào khác.
#[rustfmt::skip]
pub const ROWS: [Row; 14] = [
    Row { name: b"fault",  slot: 1 },
    Row { name: b"proc",   slot: 2 },
    Row { name: b"uart",   slot: 3 },
    Row { name: b"reply",  slot: 4 },
    Row { name: b"ps",     slot: 5 },
    Row { name: b"ctl",    slot: 6 },
    Row { name: b"fs",     slot: 7 },
    Row { name: b"events", slot: 8 },
    Row { name: b"echo",   slot: 9 },
    Row { name: b"exec",   slot: 18 },
    Row { name: b"mem",    slot: 21 },
    Row { name: b"loop",   slot: 22 },
    // **`KT-423h`** — hai ô endpoint `blk.vidl` trong **cnode riêng** của `nvmesrv`
    // (kernel `proc_nvme::build` cấp cap vào đúng 46/47; `fs_qemu` gửi request qua đó).
    Row { name: b"blk_req", slot: 46 },
    Row { name: b"blk_rep", slot: 47 },
];

/// Tên hợp lệ theo `ns.vidl` (`bytes16`): `1..=`[`NAME_MAX`]` byte ASCII `[a-z0-9_-]`.
///
/// Cùng luật với `vifast-namesrv::valid_name` (một ngữ nghĩa, hai chỗ cài — `KT-420`).
pub const fn valid_name(name: &[u8]) -> bool {
    if name.is_empty() || name.len() > NAME_MAX {
        return false;
    }
    let mut i = 0;
    while i < name.len() {
        let byte = name[i];
        let ok = (byte >= b'a' && byte <= b'z')
            || (byte >= b'0' && byte <= b'9')
            || byte == b'_'
            || byte == b'-';
        if !ok {
            return false;
        }
        i += 1;
    }
    true
}

/// Tra cứu **động** tên → ô cspace. `None` = không có tên trong bảng (fail-closed, không đoán).
///
/// `const fn` để hằng trong [`ep`] chốt lúc biên dịch; vẫn gọi được lúc chạy (cùng một mã).
pub const fn lookup(name: &[u8]) -> Option<usize> {
    let mut i = 0;
    while i < ROWS.len() {
        if bytes_eq(ROWS[i].name, name) {
            return Some(ROWS[i].slot);
        }
        i += 1;
    }
    None
}

/// Tra cứu theo tên, **panic có tên** khi thiếu — chỉ dùng cho hằng `const` của [`ep`]
/// (lỗi lúc biên dịch, không phải lúc chạy).
pub(crate) const fn must(name: &[u8]) -> usize {
    match lookup(name) {
        Some(slot) => slot,
        None => panic!("ns_layout: ten khong co trong bang"),
    }
}

/// So sánh hai lát `u8` trong `const fn` (`==` của slice không const-stable).
const fn bytes_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// Hằng tra cứu **theo tên** cho mã kernel (`usize`) và cho chương trình U-mode (`u64`).
///
/// Mỗi hằng là `must(b"<tên>")` ⇒ tên không có trong [`ROWS`] là **lỗi biên dịch**; giá trị không
/// được viết lại ở bất kỳ tệp nào khác (máy kiểm `check-boot-abi.py` bắt cả `const endpoint` mọc lại
/// lẫn số literal của bảng).
pub mod ep {
    /// `fault` — endpoint kernel chuyển tiếp `FaultKind` (D2-25).
    pub const FAULT: usize = super::must(b"fault");
    /// `proc` — endpoint yêu cầu `wait`/`kill` của `procsrv`.
    pub const PROC: usize = super::must(b"proc");
    /// `uart` — ô `LINE` legacy của KT-65/73 (giữ ô để bố cục không đổi; đường dây đã bỏ).
    pub const UART: usize = super::must(b"uart");
    /// `reply` — endpoint trả lời của `procsrv`/FS server.
    pub const REPLY: usize = super::must(b"reply");
    /// `ps` — endpoint `PS_REQ` shell → kernel.
    pub const PS: usize = super::must(b"ps");
    /// `ctl` — cap `SchedControl` (không phải endpoint).
    pub const CTL: usize = super::must(b"ctl");
    /// `fs` — endpoint request FS U-mode trong cspace gốc (`KT-422c`).
    pub const FS: usize = super::must(b"fs");
    /// `events` — endpoint sự kiện `procsrv` → kernel (`EV_*`).
    pub const EVENTS: usize = super::must(b"events");
    /// `echo` — endpoint echo của ảnh `ktest` aarch64 (`k5user`).
    pub const ECHO: usize = super::must(b"echo");
    /// `exec` — endpoint `run <path>` shell → kernel (`KT-342`, exec kernel-mediated).
    pub const EXEC: usize = super::must(b"exec");
    /// `mem` — endpoint dịch vụ `meminfo.vidl` của kernel (`KT-345b`).
    pub const MEM: usize = super::must(b"mem");
    /// `loop` — endpoint dịch vụ `loop` của kernel (`KT-345b`).
    pub const LOOP: usize = super::must(b"loop");
    /// `blk_req` — endpoint request `blk.vidl` trong cnode của `nvmesrv` (`KT-423h`).
    pub const BLK_REQ: usize = super::must(b"blk_req");
    /// `blk_rep` — endpoint reply `blk.vidl` trong cnode của `nvmesrv` (`KT-423h`).
    pub const BLK_REPLY: usize = super::must(b"blk_rep");

    /// `fault` cho mã U-mode (`u64` — tham số `NBSend`/`NBRecv`, không cần cast ở call site).
    pub const FAULT_U64: u64 = super::must(b"fault") as u64;
    /// `proc` cho mã U-mode (`u64`).
    pub const PROC_U64: u64 = super::must(b"proc") as u64;
    /// `reply` cho mã U-mode (`u64`).
    pub const REPLY_U64: u64 = super::must(b"reply") as u64;
    /// `ps` cho mã U-mode (`u64`).
    pub const PS_U64: u64 = super::must(b"ps") as u64;
    /// `uart` cho mã U-mode (`u64`) — ô legacy của KT-65/73, giữ cho bố cục không đổi.
    pub const UART_U64: u64 = super::must(b"uart") as u64;
    /// `ctl` cho mã U-mode (`u64`) — cap `SchedControl`, không phải endpoint.
    pub const CTL_U64: u64 = super::must(b"ctl") as u64;
    /// `fs` cho mã U-mode (`u64`).
    pub const FS_U64: u64 = super::must(b"fs") as u64;
    /// `events` cho mã U-mode (`u64`).
    pub const EVENTS_U64: u64 = super::must(b"events") as u64;
    /// `echo` cho mã U-mode (`u64`).
    pub const ECHO_U64: u64 = super::must(b"echo") as u64;
    /// `exec` cho mã U-mode (`u64`).
    pub const EXEC_U64: u64 = super::must(b"exec") as u64;
    /// `mem` cho mã U-mode (`u64`).
    pub const MEM_U64: u64 = super::must(b"mem") as u64;
    /// `loop` cho mã U-mode (`u64`).
    pub const LOOP_U64: u64 = super::must(b"loop") as u64;
    /// `blk_req` cho mã U-mode (`u64`).
    pub const BLK_REQ_U64: u64 = super::must(b"blk_req") as u64;
    /// `blk_rep` cho mã U-mode (`u64`).
    pub const BLK_REPLYLY_U64: u64 = super::must(b"blk_rep") as u64;
}
