// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-740** (M1, G2) — host test của `vifast-termsrv` trên **đúng byte dây** `term.vidl`:
//! request dựng bằng `vifast_idl::term::encode_put/encode_get`, reply giải bằng
//! `decode_put_reply`/`decode_get_reply` (cùng hàm client thật dùng). Không QEMU, không kernel.
//!
//! | # | Ca | Kỳ vọng |
//! |---|---|---|
//! | 1 | `put` → output, `push_input` → `get` | đúng byte, đúng `len`; reply unit/`OK\|(n<<8)` |
//! | 2 | `get` khi input rỗng | `status=1` (END); `put` **không** echo vào input |
//! | 3 | `len` > buffer / tràn hàng đợi | `InvalidArgument` (5) / đếm `dropped`, không panic |
//! | 4 | label lạ / arity sai / MR tràn `u32` | `TermError::BadRequest` có tên, không đổi dữ liệu |
//! | 5 | UTF-8 tiếng Việt (nhiều byte) | đi qua nguyên vẹn cả hai chiều |
//! | 6 | `len == 0` | lỗi đã chốt: `put` ⇒ `InvalidArgument`; `get` ⇒ `ERR \| 5` (không phải END) |
//! | 7 | mã lỗi + status | khớp `spec/abi.toml [error]` (`vifast_abi::ERRORS`) và bảng KT-77c |

use vifast_idl::term;
use vifast_termsrv::{
    status_end, status_err, status_of, status_ok, value_of, Reply, TermError, TermSrv,
    ABI_INVALID_ARGUMENT, INPUT_BYTES, OUTPUT_BYTES, STATUS_END, STATUS_ERR, STATUS_OK,
};

/// Tách `(label, length)` từ `MessageInfo` — đúng bit `spec/abi.toml [message_info]`.
fn info_parts(info: u64) -> (u32, u8) {
    let label = (info & u64::from(term::LABEL_MASK)) as u32;
    let length = ((info >> term::INFO_LENGTH_SHIFT) & 0x7F) as u8;
    (label, length)
}

/// Gửi một reply đã encode qua **hàm client thật** (`decode_put_reply`), trả `Option<()>`.
fn client_put_reply(reply: Reply) -> Option<()> {
    let (info, _mr) = reply.encode();
    let (label, length) = info_parts(info);
    term::decode_put_reply(label, length)
}

/// Gửi một reply `get` đã encode qua **hàm client thật** (`decode_get_reply`), trả `Option<u32>`.
fn client_get_reply(reply: Reply) -> Option<u32> {
    let (info, mr) = reply.encode();
    let (label, length) = info_parts(info);
    term::decode_get_reply(label, length, &mr)
}

/// Ca 1 — `put` ghi output đúng byte/len; `push_input` + `get` đọc input đúng byte/len (kể cả
/// đọc từng phần); reply encode/decode đúng stub `term.vidl`.
#[test]
fn put_ghi_output_va_get_doc_input_dung_byte_dung_len() {
    let mut server = TermSrv::new();

    // put: client -> console. Ghi "hello" qua đúng dây.
    let (info, mr) = term::encode_put(5);
    let (label, length) = info_parts(info);
    let mut text = *b"hello";
    let reply = server
        .handle(label, length, &mr, Some(&mut text))
        .expect("put hop le");
    assert_eq!(reply, Reply::Put);
    assert_eq!(client_put_reply(reply), Some(()));
    let (reply_info, reply_mr) = reply.encode();
    assert_eq!(reply_info, term::encode_put_reply().0);
    assert_eq!(reply_mr, [0u64; 4]);
    assert_eq!(server.output_len(), 5);
    let mut out = [0u8; 8];
    let n = server.drain_output(&mut out);
    assert_eq!(n, 5);
    assert_eq!(&out[..n], b"hello");
    assert_eq!(server.output_len(), 0);

    // get: driver -> input queue -> client. Đọc lại đúng byte, đúng len.
    assert_eq!(server.push_input(b"abc"), 3);
    let (info, mr) = term::encode_get(8);
    let (label, length) = info_parts(info);
    let mut text = [0u8; 8];
    let reply = server
        .handle(label, length, &mr, Some(&mut text))
        .expect("get hop le");
    assert_eq!(reply, Reply::Get(status_ok(3)));
    let word = client_get_reply(reply).expect("reply get");
    assert_eq!(status_of(word), STATUS_OK);
    assert_eq!(value_of(word), 3);
    assert_eq!(word, status_ok(3));
    assert_eq!(&text[..3], b"abc");
    assert_eq!(server.input_len(), 0);

    // get một phần: 5 byte, lấy 2 rồi lấy hết.
    assert_eq!(server.push_input(b"abcde"), 5);
    let mut part = [0u8; 2];
    let word = server.get(2, &mut part);
    assert_eq!(word, status_ok(2));
    assert_eq!(&part[..2], b"ab");
    let mut rest = [0u8; 8];
    let word = server.get(8, &mut rest);
    assert_eq!(word, status_ok(3));
    assert_eq!(&rest[..3], b"cde");

    // `get` xin nhiều hơn số byte đang có (nhưng vừa buffer) ⇒ trả đúng số byte có.
    assert_eq!(server.push_input(b"xy"), 2);
    let mut big = [0u8; 16];
    let word = server.get(16, &mut big);
    assert_eq!(word, status_ok(2));
    assert_eq!(&big[..2], b"xy");
}

/// Ca 2 — `get` khi input rỗng trả `status=1` (END), không phải lỗi; `put` **không** echo vào
/// input (hai chiều tách biệt theo `term.vidl`).
#[test]
fn get_khi_rong_tra_end_va_put_khong_echo() {
    let mut server = TermSrv::new();
    let (info, mr) = term::encode_get(4);
    let (label, length) = info_parts(info);
    let mut text = [0u8; 4];
    let reply = server
        .handle(label, length, &mr, Some(&mut text))
        .expect("get rong");
    assert_eq!(reply, Reply::Get(status_end()));
    assert_eq!(client_get_reply(reply), Some(1));
    assert_eq!(status_of(1), STATUS_END);
    assert_eq!(value_of(1), 0);
    assert_eq!(server.errors(), 0, "END khong phai loi");
    assert_eq!(server.input_len(), 0);

    // put ghi output; get vẫn END — `put` không echo ngược vào input.
    assert_eq!(server.put(b"out"), 3);
    let reply = server
        .handle(label, length, &mr, Some(&mut text))
        .expect("get rong sau put");
    assert_eq!(reply, Reply::Get(status_end()), "put khong echo vao input");
    assert_eq!(server.output_len(), 3);
    assert_eq!(server.input_len(), 0);
    assert_eq!(server.errors(), 0);
}

/// Ca 3 — `len` quá buffer ⇒ `InvalidArgument` (5) fail-closed, không tiêu thụ dữ liệu; tràn
/// output/input ⇒ nhận đúng sức chứa, phần dư đếm `dropped`, **không panic**; vòng ring giữ thứ tự.
#[test]
fn len_qua_buf_va_tran_hang_doi_fail_closed_khong_panic() {
    let mut server = TermSrv::new();

    // put: len > buf.len() ⇒ Err(InvalidArgument), output không đổi.
    let (info, mr) = term::encode_put(8);
    let (label, length) = info_parts(info);
    let mut small = *b"abc";
    assert_eq!(
        server.handle(label, length, &mr, Some(&mut small)),
        Err(TermError::InvalidArgument)
    );
    assert_eq!(server.output_len(), 0);
    assert_eq!(server.errors(), 1);
    // put: thiếu cap buffer ⇒ Err(InvalidArgument).
    let (info, mr) = term::encode_put(3);
    let (label, length) = info_parts(info);
    assert_eq!(
        server.handle(label, length, &mr, None),
        Err(TermError::InvalidArgument)
    );
    assert_eq!(server.output_len(), 0);

    // get: len > buf.len() ⇒ reply ERR|5 (byte 1 = InvalidArgument), input KHÔNG bị tiêu thụ.
    assert_eq!(server.push_input(b"abc"), 3);
    let (info, mr) = term::encode_get(8);
    let (label, length) = info_parts(info);
    let mut small = [0u8; 3];
    let reply = server
        .handle(label, length, &mr, Some(&mut small))
        .expect("get van encode reply");
    assert_eq!(reply, Reply::Get(status_err(ABI_INVALID_ARGUMENT)));
    let word = client_get_reply(reply).expect("reply get");
    assert_eq!(status_of(word), STATUS_ERR);
    assert_eq!(value_of(word), u32::from(ABI_INVALID_ARGUMENT));
    assert_eq!(word, 0x0502);
    assert_eq!(server.input_len(), 3, "input khong bi tieu thu khi loi");
    // get: thiếu cap buffer ⇒ ERR|5, input vẫn còn.
    let (info, mr) = term::encode_get(3);
    let (label, length) = info_parts(info);
    let reply = server
        .handle(label, length, &mr, None)
        .expect("get khong cap");
    assert_eq!(reply, Reply::Get(status_err(ABI_INVALID_ARGUMENT)));
    assert_eq!(server.input_len(), 3);
    // Hai lần get lỗi ở trên không tiêu thụ byte nào: get hợp lệ vẫn đọc đủ "abc".
    let mut keep = [0u8; 3];
    assert_eq!(server.get(3, &mut keep), status_ok(3));
    assert_eq!(&keep, b"abc");
    assert_eq!(server.input_len(), 0);

    // Tràn output: nhận đúng OUTPUT_BYTES, phần dư đếm dropped, reply vẫn unit OK.
    let mut big = vec![0u8; OUTPUT_BYTES + 10];
    for (index, byte) in big.iter_mut().enumerate() {
        *byte = (index % 251) as u8;
    }
    let (info, mr) = term::encode_put(big.len() as u32);
    let (label, length) = info_parts(info);
    let reply = server
        .handle(label, length, &mr, Some(&mut big))
        .expect("put tran van ok");
    assert_eq!(reply, Reply::Put);
    assert_eq!(client_put_reply(reply), Some(()));
    assert_eq!(server.output_len(), OUTPUT_BYTES);
    assert_eq!(server.output_dropped(), 10);
    let mut drained = vec![0u8; OUTPUT_BYTES];
    assert_eq!(server.drain_output(&mut drained), OUTPUT_BYTES);
    assert_eq!(drained, big[..OUTPUT_BYTES].to_vec());

    // Tràn input: nhận đúng INPUT_BYTES, phần dư đếm input_dropped, đọc ra đúng prefix.
    let pushed = server.push_input(&big[..INPUT_BYTES + 5]);
    assert_eq!(pushed, INPUT_BYTES);
    assert_eq!(server.input_dropped(), 5);
    assert_eq!(server.input_len(), INPUT_BYTES);
    let mut got = vec![0u8; INPUT_BYTES];
    let word = server.get(INPUT_BYTES, &mut got);
    assert_eq!(status_of(word), STATUS_OK);
    assert_eq!(value_of(word), INPUT_BYTES as u32);
    assert_eq!(got, big[..INPUT_BYTES].to_vec());
    assert_eq!(server.get(INPUT_BYTES, &mut got), status_end());
}

/// Ca 3b — vòng output quay vòng đúng thứ tự (không đọc nhầm/ghi đè sai), đếm đúng `dropped`.
#[test]
fn vong_output_bao_toan_thu_tu() {
    let mut server = TermSrv::new();
    let first: Vec<u8> = (0..1000).map(|index| (index % 251) as u8).collect();
    let second: Vec<u8> = (0..900).map(|index| (index % 241) as u8).collect();
    assert_eq!(server.put(&first), 1000);
    assert_eq!(server.output_len(), 1000);
    let mut skipped = vec![0u8; 900];
    assert_eq!(server.drain_output(&mut skipped), 900);
    assert_eq!(skipped, first[..900].to_vec());
    assert_eq!(server.output_len(), 100);
    // Ring 1024: head=900, len=100 ⇒ tail=1000; ghi 900 byte thì 24 byte vào cuối ring rồi quay
    // vòng ghi tiếp 876 byte vào 0.. ⇒ vừa đủ chỗ, không rơi byte nào, thứ tự vẫn đúng.
    let accepted = server.put(&second);
    assert_eq!(accepted, second.len());
    assert_eq!(server.output_dropped(), 0);
    assert_eq!(server.output_len(), 1000);
    let mut rest = vec![0u8; 1000];
    assert_eq!(server.drain_output(&mut rest), 1000);
    let mut expected = first[900..1000].to_vec();
    expected.extend_from_slice(&second);
    assert_eq!(rest, expected);
    assert_eq!(server.output_len(), 0);
}

/// Ca 4 — decode từ chối label lạ / bit reply lẫn trong request / arity (`length`) sai / MR
/// tràn `u32`; mọi lỗi **có tên**, dữ liệu không đổi, không panic.
#[test]
fn decode_tu_choi_label_la_va_arity_sai() {
    let mut server = TermSrv::new();
    let (info, mr) = term::encode_get(4);
    let (label, length) = info_parts(info);
    let mut text = [0u8; 4];

    assert_eq!(
        server.handle(term::METHOD_GET + 2, length, &mr, Some(&mut text)),
        Err(TermError::BadRequest)
    );
    assert_eq!(
        server.handle(0xF_FFFF, length, &mr, Some(&mut text)),
        Err(TermError::BadRequest)
    );
    assert_eq!(
        server.handle(label | term::REPLY_BIT, length, &mr, Some(&mut text)),
        Err(TermError::BadRequest)
    );
    assert_eq!(
        server.handle(label, 0, &mr, Some(&mut text)),
        Err(TermError::BadRequest)
    );
    assert_eq!(
        server.handle(label, 2, &mr, Some(&mut text)),
        Err(TermError::BadRequest)
    );
    let mut beyond = mr;
    beyond[0] = u64::from(u32::MAX) + 1;
    assert_eq!(
        server.handle(label, length, &beyond, Some(&mut text)),
        Err(TermError::BadRequest)
    );

    let (info, mr) = term::encode_put(4);
    let (put_label, _) = info_parts(info);
    assert_eq!(
        server.handle(put_label, 0, &mr, Some(&mut text)),
        Err(TermError::BadRequest)
    );

    // Tên lỗi + mã ABI; bộ đếm lỗi đúng số lần gọi; dữ liệu không đổi.
    assert_eq!(TermError::BadRequest.name(), "BadRequest");
    assert_eq!(TermError::InvalidArgument.name(), "InvalidArgument");
    assert_eq!(TermError::BadRequest.abi_code(), ABI_INVALID_ARGUMENT);
    assert_eq!(TermError::InvalidArgument.abi_code(), ABI_INVALID_ARGUMENT);
    assert_eq!(server.errors(), 7);
    assert_eq!(server.output_len(), 0);
    assert_eq!(server.input_len(), 0);
}

/// Ca 5 — UTF-8 tiếng Việt (ký tự nhiều byte) đi qua nguyên vẹn cả `put` và `get`, đúng `len`.
#[test]
fn utf8_tieng_viet_di_qua_nguyen_ven() {
    let text = "Xin chào ViFastOs — tiếng Việt có dấu: ắ ằ ẳ ẵ ặ ư ơ đ\n";
    let bytes = text.as_bytes();
    assert!(bytes.len() > 24 && bytes.len() < INPUT_BYTES);

    let mut server = TermSrv::new();
    // output: put qua dây -> drain_output đúng từng byte UTF-8.
    let (info, mr) = term::encode_put(bytes.len() as u32);
    let (label, length) = info_parts(info);
    let mut buf = bytes.to_vec();
    let reply = server
        .handle(label, length, &mr, Some(&mut buf))
        .expect("put utf8");
    assert_eq!(reply, Reply::Put);
    let mut out = vec![0u8; bytes.len() + 4];
    assert_eq!(server.drain_output(&mut out), bytes.len());
    assert_eq!(&out[..bytes.len()], bytes);
    assert_eq!(core::str::from_utf8(&out[..bytes.len()]), Ok(text));

    // input: push_input -> get qua dây -> đúng byte, đúng status.
    assert_eq!(server.push_input(bytes), bytes.len());
    let (info, mr) = term::encode_get(bytes.len() as u32);
    let (label, length) = info_parts(info);
    let mut got = vec![0u8; bytes.len()];
    let reply = server
        .handle(label, length, &mr, Some(&mut got))
        .expect("get utf8");
    let word = client_get_reply(reply).expect("reply get");
    assert_eq!(status_of(word), STATUS_OK);
    assert_eq!(value_of(word), bytes.len() as u32);
    assert_eq!(got, bytes);
    assert_eq!(core::str::from_utf8(&got), Ok(text));
}

/// Ca 6 — `len == 0` (hành vi đã chốt): `put(0)` ⇒ `Err(InvalidArgument)`; `get(0)` ⇒ `ERR|5`
/// kể cả khi input rỗng (END chỉ dành cho `len > 0` mà rỗng) và không tiêu thụ input.
#[test]
fn len_bang_khong_bi_tu_choi() {
    let mut server = TermSrv::new();
    let mut empty: [u8; 0] = [];

    let (info, mr) = term::encode_put(0);
    let (label, length) = info_parts(info);
    assert_eq!(
        server.handle(label, length, &mr, Some(&mut empty)),
        Err(TermError::InvalidArgument)
    );
    assert_eq!(server.output_len(), 0);

    let (info, mr) = term::encode_get(0);
    let (label, length) = info_parts(info);
    let reply = server
        .handle(label, length, &mr, Some(&mut empty))
        .expect("get len 0");
    assert_eq!(reply, Reply::Get(status_err(ABI_INVALID_ARGUMENT)));
    assert_ne!(reply, Reply::Get(status_end()));

    assert_eq!(server.push_input(b"x"), 1);
    let reply = server
        .handle(label, length, &mr, Some(&mut empty))
        .expect("get len 0 co du lieu");
    assert_eq!(reply, Reply::Get(status_err(ABI_INVALID_ARGUMENT)));
    assert_eq!(server.input_len(), 1);

    let mut out = [0u8; 4];
    assert_eq!(server.get(0, &mut out), status_err(ABI_INVALID_ARGUMENT));
    assert_eq!(server.get(5, &mut out), status_err(ABI_INVALID_ARGUMENT));
    assert_eq!(server.input_len(), 1);
    assert_eq!(server.errors(), 5);
}

/// Ca 7 — mã lỗi + status **khớp spec**: `InvalidArgument` đối chiếu `vifast_abi::ERRORS` (sinh
/// từ `spec/abi.toml [error]`); ba status `0 OK`, `1 END`, `2 ERR` đúng KT-77c mà `term.vidl`
/// dẫn; `status | (value << 8)` với `value` 24 bit.
#[test]
fn ma_loi_va_status_khop_bang_abi() {
    fn abi(name: &str) -> u32 {
        let mut index = 0;
        while index < vifast_abi::ERRORS.len() {
            let (abi_name, abi_code) = vifast_abi::ERRORS[index];
            if abi_name.as_bytes() == name.as_bytes() {
                return u32::from(abi_code);
            }
            index += 1;
        }
        panic!("spec/abi.toml [error] thiếu mã {name}");
    }
    assert_eq!(u32::from(ABI_INVALID_ARGUMENT), abi("InvalidArgument"));
    assert_eq!((STATUS_OK, STATUS_END, STATUS_ERR), (0, 1, 2));
    assert_eq!(status_ok(0), 0);
    assert_eq!(status_ok(0x12_3456), 0x1234_5600);
    assert_eq!(status_of(status_ok(77)), STATUS_OK);
    assert_eq!(value_of(status_ok(77)), 77);
    assert_eq!(status_of(status_end()), STATUS_END);
    assert_eq!(value_of(status_end()), 0);
    assert_eq!(status_err(ABI_INVALID_ARGUMENT), 2 | (5 << 8));
    assert_eq!(status_of(status_err(ABI_INVALID_ARGUMENT)), STATUS_ERR);
    assert_eq!(
        value_of(status_err(ABI_INVALID_ARGUMENT)),
        abi("InvalidArgument")
    );
    assert_eq!(status_of(status_ok(usize::MAX)), STATUS_OK);
    assert_eq!(value_of(status_ok(usize::MAX)), 0x00FF_FFFF);
    // Hằng method của stub sinh từ IDL (không chép tay số).
    assert_eq!(term::METHOD_PUT, 0);
    assert_eq!(term::METHOD_GET, 1);
    assert_eq!(term::IFACE_VERSION, 1);
}
