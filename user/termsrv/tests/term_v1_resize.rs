// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-841b** (`DM-04`) — host test đỏ-trước cho `term.vidl` append-only:
//! `resize(cols, rows) -> u32` (method id 2) và `get_size() -> u64` (method id 3).
//!
//! Quy ước dây (chốt trong spec + journal DoD):
//!   * `resize` trả **status** trần: `0` OK; biên sai ⇒ `InvalidArgument (5)` (mã ABI), state
//!     cũ không đổi;
//!   * `get_size` trả `u64` = `status (bits 0..7) | cols (bits 8..23) | rows (bits 24..39)`
//!     (status 0 = OK; mặc định `80×24`);
//!   * biên `[TK]`: `MAX_TERM_COLS = 256`, `MAX_TERM_ROWS = 128`; từ chối `0`/vượt trần.
//!
//! Trên mã trước KT-841b tệp này **không biên dịch** (API/spec chưa có) — đó là vế đỏ-trước
//! theo D2-05; sau khi append spec + sinh stub + thêm lõi, các ca dưới phải xanh.

use vifast_idl::term;
use vifast_termsrv::{
    size_cols, size_rows, size_status, size_word, valid_size, Reply, TermError, TermSrv,
    ABI_INVALID_ARGUMENT, DEFAULT_COLS, DEFAULT_ROWS, MAX_TERM_COLS, MAX_TERM_ROWS,
};

/// Tách `(label, length)` từ `MessageInfo` — đúng bit `spec/abi.toml [message_info]`.
fn info_parts(info: u64) -> (u32, u8) {
    let label = (info & u64::from(term::LABEL_MASK)) as u32;
    let length = ((info >> term::INFO_LENGTH_SHIFT) & 0x7F) as u8;
    (label, length)
}

fn client_put_reply(reply: Reply) -> Option<()> {
    let (info, _mr) = reply.encode();
    let (label, length) = info_parts(info);
    term::decode_put_reply(label, length)
}

fn client_get_reply(reply: Reply) -> Option<u32> {
    let (info, mr) = reply.encode();
    let (label, length) = info_parts(info);
    term::decode_get_reply(label, length, &mr)
}

fn client_resize_reply(reply: Reply) -> Option<u32> {
    let (info, mr) = reply.encode();
    let (label, length) = info_parts(info);
    term::decode_resize_reply(label, length, &mr)
}

fn client_get_size_reply(reply: Reply) -> Option<u64> {
    let (info, mr) = reply.encode();
    let (label, length) = info_parts(info);
    term::decode_get_size_reply(label, length, &mr)
}

/// Ca 1 — mặc định `80×24`, `get_size` qua đúng dây trả `status=0 | cols<<8 | rows<<24`.
#[test]
fn mac_dinh_80x24_va_get_size_qua_day() {
    let mut server = TermSrv::new();
    assert_eq!((server.cols(), server.rows()), (DEFAULT_COLS, DEFAULT_ROWS));
    assert_eq!((server.cols(), server.rows()), (80, 24));
    assert_eq!(server.get_size(), size_word(80, 24));
    assert_eq!(size_word(80, 24), (80u64 << 8) | (24u64 << 24));
    assert_eq!(size_status(server.get_size()), 0);
    assert_eq!(size_cols(server.get_size()), 80);
    assert_eq!(size_rows(server.get_size()), 24);

    let (info, mr) = term::encode_get_size();
    let (label, length) = info_parts(info);
    let reply = server
        .handle(label, length, &mr, None)
        .expect("get_size khong cap");
    assert_eq!(reply, Reply::GetSize(size_word(80, 24)));
    assert_eq!(client_get_size_reply(reply), Some(size_word(80, 24)));
    assert_eq!(server.errors(), 0);
    // get_size không đụng hai hàng đợi.
    assert_eq!(server.input_len(), 0);
    assert_eq!(server.output_len(), 0);
    // Hằng method của stub sinh từ IDL (append-only, id 0..1 giữ nguyên).
    assert_eq!(term::METHOD_PUT, 0);
    assert_eq!(term::METHOD_GET, 1);
    assert_eq!(term::METHOD_RESIZE, 2);
    assert_eq!(term::METHOD_GET_SIZE, 3);
    assert_eq!(term::IFACE_VERSION, 1);
    assert_eq!(term::METHOD_COUNT, 4);
}

/// Ca 2 — `resize` hợp lệ qua đúng dây: reply status 0, `get_size` phản ánh ngay; biên trên
/// (`256×128`) và dưới (`1×1`) chấp nhận.
#[test]
fn resize_hop_le_cap_nhat_va_get_size() {
    let mut server = TermSrv::new();
    let (info, mr) = term::encode_resize(120, 40);
    let (label, length) = info_parts(info);
    let reply = server
        .handle(label, length, &mr, None)
        .expect("resize hop le");
    assert_eq!(reply, Reply::Resize(0));
    assert_eq!(client_resize_reply(reply), Some(0));
    assert_eq!((server.cols(), server.rows()), (120, 40));
    assert_eq!(server.get_size(), size_word(120, 40));
    assert_eq!(size_status(server.get_size()), 0);
    assert_eq!(size_cols(server.get_size()), 120);
    assert_eq!(size_rows(server.get_size()), 40);

    let (ginfo, gmr) = term::encode_get_size();
    let (glabel, glength) = info_parts(ginfo);
    let reply = server
        .handle(glabel, glength, &gmr, None)
        .expect("get_size sau resize");
    assert_eq!(reply, Reply::GetSize(size_word(120, 40)));

    // Biên trên [TK] và biên dưới.
    assert_eq!(server.resize(MAX_TERM_COLS, MAX_TERM_ROWS), 0);
    assert_eq!((MAX_TERM_COLS, MAX_TERM_ROWS), (256, 128));
    assert_eq!(server.get_size(), size_word(256, 128));
    assert_eq!(server.resize(1, 1), 0);
    assert_eq!(server.get_size(), size_word(1, 1));
    assert_eq!(server.errors(), 0);
}

/// Ca 3 — biên sai (`0`, vượt trần, `u32::MAX`) ⇒ `InvalidArgument (5)` qua cả `resize` trực
/// tiếp lẫn `handle` (reply status 5), **state cũ không đổi**, `errors` tăng đúng số lần.
#[test]
fn bien_sai_bi_tu_choi_va_giu_nguyen_state() {
    let mut server = TermSrv::new();
    assert_eq!(server.resize(120, 40), 0);
    let cases: [(u32, u32); 6] = [
        (0, 40),
        (120, 0),
        (MAX_TERM_COLS + 1, 24),
        (80, MAX_TERM_ROWS + 1),
        (u32::MAX, 24),
        (80, u32::MAX),
    ];
    let mut expected_errors = 0u32;
    for (cols, rows) in cases {
        let (info, mr) = term::encode_resize(cols, rows);
        let (label, length) = info_parts(info);
        let reply = server
            .handle(label, length, &mr, None)
            .expect("resize sai bien van co reply");
        assert_eq!(
            reply,
            Reply::Resize(u32::from(ABI_INVALID_ARGUMENT)),
            "resize({cols},{rows}) phai tra InvalidArgument"
        );
        assert_eq!(client_resize_reply(reply), Some(5));
        assert_eq!((server.cols(), server.rows()), (120, 40), "state khong doi");
        assert_eq!(server.get_size(), size_word(120, 40));
        expected_errors += 1;
        assert_eq!(server.errors(), expected_errors);
    }
    // Gọi thẳng API lõi cũng fail-closed, state giữ nguyên.
    assert_eq!(server.resize(0, 0), 5);
    assert_eq!(server.resize(257, 128), 5);
    assert_eq!(server.resize(256, 129), 5);
    assert_eq!((server.cols(), server.rows()), (120, 40));
    assert_eq!(server.get_size(), size_word(120, 40));
    assert_eq!(server.errors(), expected_errors + 3);
    // `get_size` không bao giờ báo lỗi sau các lần từ chối trên.
    assert_eq!(size_status(server.get_size()), 0);

    // Bảng quyết định `valid_size` (dùng chung với gateway guest).
    assert!(valid_size(1, 1));
    assert!(valid_size(80, 24));
    assert!(valid_size(MAX_TERM_COLS, MAX_TERM_ROWS));
    assert!(!valid_size(0, 24));
    assert!(!valid_size(80, 0));
    assert!(!valid_size(0, 0));
    assert!(!valid_size(MAX_TERM_COLS + 1, 24));
    assert!(!valid_size(80, MAX_TERM_ROWS + 1));
    assert!(!valid_size(u32::MAX, u32::MAX));
    assert_eq!(u32::from(ABI_INVALID_ARGUMENT), 5);
}

/// Ca 4 — decode từ chối arity sai / MR tràn `u32` / label lạ cho hai method mới; state và
/// `get_size` không đổi; không panic.
#[test]
fn decode_tu_choi_arity_va_tran_u32() {
    let mut server = TermSrv::new();
    let (info, mr) = term::encode_resize(120, 40);
    let (label, length) = info_parts(info);
    assert_eq!(length, 2);
    assert_eq!(server.handle(label, 1, &mr, None), Err(TermError::BadRequest));
    assert_eq!(server.handle(label, 3, &mr, None), Err(TermError::BadRequest));
    assert_eq!(server.handle(label, 0, &mr, None), Err(TermError::BadRequest));
    let mut big = mr;
    big[0] = u64::from(u32::MAX) + 1;
    assert_eq!(server.handle(label, length, &big, None), Err(TermError::BadRequest));
    let mut big_rows = mr;
    big_rows[1] = u64::from(u32::MAX) + 1;
    assert_eq!(
        server.handle(label, length, &big_rows, None),
        Err(TermError::BadRequest)
    );

    let (ginfo, gmr) = term::encode_get_size();
    let (glabel, glength) = info_parts(ginfo);
    assert_eq!(glength, 0);
    assert_eq!(server.handle(glabel, 1, &gmr, None), Err(TermError::BadRequest));
    assert_eq!(
        server.handle(term::METHOD_GET_SIZE + 5, 0, &gmr, None),
        Err(TermError::BadRequest)
    );

    assert_eq!((server.cols(), server.rows()), (80, 24));
    assert_eq!(server.get_size(), size_word(80, 24));
    assert_eq!(server.errors(), 7);
    // Reply `get_size` vẫn đúng sau các lần decode hỏng.
    let reply = server.handle(glabel, glength, &gmr, None).expect("get_size");
    assert_eq!(client_get_size_reply(reply), Some(size_word(80, 24)));
    // Reply lạ/không khớp không bao giờ được nhận nhầm.
    assert_eq!(term::decode_resize_reply(glabel, glength, &gmr), None);
    assert_eq!(term::decode_get_size_reply(label, length, &mr), None);
}

/// Ca 5 — `resize`/`get_size` không mang cap: `handle` bỏ qua `buf` (không ghi/không tiêu thụ),
/// và 200 lần resize liên tiếp giữ đúng bất biến state (không đụng input/output/errors).
#[test]
fn resize_khong_dung_cap_va_200_lan_giu_bat_bien() {
    let mut server = TermSrv::new();
    let (info, mr) = term::encode_resize(120, 40);
    let (label, length) = info_parts(info);
    let mut untouched = [7u8; 8];
    assert_eq!(
        server.handle(label, length, &mr, Some(&mut untouched)),
        Ok(Reply::Resize(0))
    );
    assert_eq!(untouched, [7u8; 8], "resize khong duoc cham cap text");
    let mut out = [0u8; 8];
    assert_eq!(server.drain_output(&mut out), 0);
    assert_eq!(server.input_len(), 0);
    assert_eq!(server.output_len(), 0);

    for i in 0..200u32 {
        let cols = 1 + (i % MAX_TERM_COLS);
        let rows = 1 + (i % MAX_TERM_ROWS);
        assert_eq!(server.resize(cols, rows), 0);
        assert_eq!(server.get_size(), size_word(cols, rows));
        assert_eq!((server.cols(), server.rows()), (cols, rows));
    }
    assert_eq!(server.errors(), 0);
    assert_eq!(server.input_len(), 0);
    assert_eq!(server.output_len(), 0);

    // `put`/`get` cũ không đổi hành vi sau resize.
    let (pinfo, pmr) = term::encode_put(2);
    let (plabel, plength) = info_parts(pinfo);
    let mut text = *b"hi";
    let reply = server
        .handle(plabel, plength, &pmr, Some(&mut text))
        .expect("put sau resize");
    assert_eq!(reply, Reply::Put);
    assert_eq!(client_put_reply(reply), Some(()));
    assert_eq!(server.output_len(), 2);
}
