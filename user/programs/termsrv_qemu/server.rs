// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-890`** — server `term.vidl` dùng chung (cả `termsrv_qemu.elf` lẫn `termsrv_desktop.elf`),
//! tách nguyên văn từ `termsrv_qemu.rs`: selftest lõi, `ns.register`, chép buffer client, reply.
//!
//! Nạp bằng `mod server;` ở crate root `termsrv_qemu/main.rs`; `use super::*` lấy hằng/import của root.
use super::*;

/// Lõi `vifast_termsrv` **chạy trong U-mode**: một `put` qua stub `term.vidl` rồi `get` khi
/// input rỗng phải trả `END` (1) — không chạm cap/IPC nào, chứng minh crate link được vào ảnh.
///
/// **`KT-841b`** — `#[inline(never)]`: LTO `opt-level=z` từng inline hàm này vào `_start` ⇒
/// frame chứa `TermSrv` (~1,3 KiB) sống suốt `rt_main` (cùng `Term` 12,8 KiB trên stack 32 KiB);
/// tách frame ra để trả lại stack cho `Desktop::init` (đã đo fault Write ở đáy stack).
#[inline(never)]
pub(super) fn core_selftest() {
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

    // **`KT-841b`** (`DM-04`) — `resize`/`get_size` qua stub `term.vidl` trong ảnh thật:
    // mặc định 80×24, `resize(120,40)` trả status 0 + `get_size` đóng gói đúng, biên sai
    // (`0`/`257`/`129`) trả `InvalidArgument` (5) và state cũ giữ nguyên.
    // Dùng lại `srv` (CÙNG `TermSrv`) thay vì tạo thêm biến lớn trên stack: `_start` bị LTO
    // inline `core_selftest` ⇒ một `TermSrv` thứ hai (~1,3 KiB) làm tràn stack 32 KiB khi
    // `rt_main` giữ `Term` 12,8 KiB (đã đo: fault Write tại đáy stack 0x400f8fd8).
    let default_size = srv.get_size() == size_word(DEFAULT_COLS, DEFAULT_ROWS)
        && srv.cols() == DEFAULT_COLS
        && srv.rows() == DEFAULT_ROWS
        && valid_size(DEFAULT_COLS, DEFAULT_ROWS);
    let (rinfo, rmr) = term::encode_resize(120, 40);
    let rlabel = (rinfo & term::LABEL_MASK as u64) as u32;
    let rlength = ((rinfo >> term::INFO_LENGTH_SHIFT) & 0x7f) as u8;
    let resize_ok = matches!(
        srv.handle(rlabel, rlength, &rmr, None),
        Ok(Reply::Resize(0))
    );
    let (sinfo, smr) = term::encode_get_size();
    let slabel = (sinfo & term::LABEL_MASK as u64) as u32;
    let slength = ((sinfo >> term::INFO_LENGTH_SHIFT) & 0x7f) as u8;
    let get_size_ok = matches!(
        srv.handle(slabel, slength, &smr, None),
        Ok(Reply::GetSize(word))
            if word == size_word(120, 40)
                && size_status(word) == 0
                && size_cols(word) == 120
                && size_rows(word) == 40
    );
    let mut bounds_ok = true;
    let mut bi = 0usize;
    while bi < 4 {
        let (cols, rows) = match bi {
            0 => (0u32, 24u32),
            1 => (24, 0),
            2 => (MAX_TERM_COLS + 1, 24),
            _ => (80, MAX_TERM_ROWS + 1),
        };
        let (binfo, bmr) = term::encode_resize(cols, rows);
        let blabel = (binfo & term::LABEL_MASK as u64) as u32;
        let blength = ((binfo >> term::INFO_LENGTH_SHIFT) & 0x7f) as u8;
        if !matches!(
            srv.handle(blabel, blength, &bmr, None),
            Ok(Reply::Resize(5))
        ) {
            bounds_ok = false;
        }
        bi += 1;
    }
    let unchanged = srv.get_size() == size_word(120, 40) && srv.cols() == 120 && srv.rows() == 40;
    let resize_all = default_size && resize_ok && get_size_ok && bounds_ok && unchanged;
    term_line!(
        "core resize={} get_size={} bounds={} default={} ok={}",
        resize_ok as u8,
        get_size_ok as u8,
        bounds_ok as u8,
        if default_size { "80x24" } else { "bad" },
        resize_all as u8
    );
}

/// `ns.register(name="term", cap=Endpoint ô 9)` một lần; in evidence cả hai nhánh.
///
/// Vắng `NS_EP` (ô 28 rỗng — namesrv nạp trễ sau `exec`, ảnh không NIC): `Call` trả
/// `InvalidCapability` (1) **ngay**, in `# term: ns=absent (khong dang ky)` rồi **vẫn** phục vụ
/// `term.vidl` trên ô 9 (fail-soft có tên — `shell` dùng cap ô 53, không cần namesrv).
pub(super) fn register_name() {
    let mut name = [0u8; 16];
    name[..SERVICE_NAME.len()].copy_from_slice(SERVICE_NAME);
    let (info, mr) = ns::encode_register(name, SERVICE_NAME.len() as u32);
    set_send_caps(&[TERM_EP_SLOT]);
    let r = syscall7(SYS_CALL, NS_EP, info, mr[0], mr[1], mr[2], mr[3]);
    if r[0] != 0 {
        if r[0] == 1 {
            term_line!("ns=absent (khong dang ky) err=InvalidCapability({})", r[0]);
        } else {
            term_line!(
                "register name=term ep={} ok=0 err=Transport({})",
                TERM_EP_SLOT,
                r[0]
            );
        }
        set_send_caps(&[]);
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
    set_send_caps(&[]);
}

/// Chép `dst.len()` byte từ buffer client (đã map ở [`CLIENT_BUF_VA`] + [`TEXT_OFF`]) vào
/// staging — 8 B/lần qua `peek_u64` (0 `unsafe`, buffer client nằm trong trang 4 KiB đã map).
pub(super) fn copy_from_client(va: u64, dst: &mut [u8]) {
    let mut index = 0usize;
    while index < dst.len() {
        let word = peek_u64(va + index as u64).to_le_bytes();
        let take = (dst.len() - index).min(8);
        dst[index..index + take].copy_from_slice(&word[..take]);
        index += 8;
    }
}

/// Chép `src` ra buffer client — word 8 B little-endian, byte dư zero hoá (trong vùng `text`).
pub(super) fn copy_to_client(va: u64, src: &[u8]) {
    let mut index = 0usize;
    while index < src.len() {
        let mut word = [0u8; 8];
        let take = (src.len() - index).min(8);
        word[..take].copy_from_slice(&src[index..index + take]);
        poke_u64(va + index as u64, u64::from_le_bytes(word));
        index += 8;
    }
}

/// Tên method của một `label` request (evidence `# term: err=… method=…`).
pub(super) fn method_name(method: u32) -> &'static str {
    match method {
        term::METHOD_PUT => "put",
        term::METHOD_GET => "get",
        term::METHOD_RESIZE => "resize",
        term::METHOD_GET_SIZE => "get_size",
        _ => "unknown",
    }
}

/// Reply cho một request **lỗi decode/`InvalidArgument`** — **luôn** có reply để `Call` không
/// deadlock: `get` ⇒ `encode_get_reply(ERR | 5<<8)`; còn lại (`put`, label lạ) ⇒
/// `encode_put_reply()` (`put returns unit` — spec cho phép server nuốt lỗi + ghi evidence).
pub(super) fn error_reply(label: u32) -> (u64, [u64; 4]) {
    let method = label & !term::REPLY_BIT;
    if method == term::METHOD_GET {
        term::encode_get_reply(vifast_termsrv::status_err(ABI_INVALID_ARGUMENT))
    } else if method == term::METHOD_RESIZE {
        // **`KT-841b`** — resize lỗi decode/arity ⇒ status trần `InvalidArgument` (5).
        term::encode_resize_reply(u32::from(ABI_INVALID_ARGUMENT))
    } else if method == term::METHOD_GET_SIZE {
        // **`KT-841b`** — get_size lỗi decode ⇒ word đóng gói với status 5 (cols/rows 0).
        term::encode_get_size_reply(u64::from(ABI_INVALID_ARGUMENT))
    } else {
        term::encode_put_reply()
    }
}

/// `SYS_SEND` reply trên [`REPLY_SLOT`] (0 cap); trả `false` ⇔ kernel từ chối.
pub(super) fn send_reply(raw: u64, mr: [u64; 4]) -> bool {
    set_send_caps(&[]);
    let sent = syscall7(SYS_SEND, REPLY_SLOT, raw, mr[0], mr[1], mr[2], mr[3]);
    sent[0] == 0
}
