// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-841b** (`DM-04`) — codec cho action mới `Resize { cols, rows }` (tag 5).
//!
//! Thêm **thẻ mới** (không đổi nghĩa thẻ cũ 0..4, giữ `PROTOCOL_VERSION = 1` và vector vàng
//! `golden/v1.txt` nguyên vẹn): `u8(5) uv(cols) uv(rows)` sau header/envelope.
//! Trên mã trước KT-841b tệp này **không biên dịch** (biến thể `Action::Resize` chưa có) —
//! vế đỏ-trước theo D2-05.

use vifast_ui_proto::*;

#[test]
fn resize_envelope_roundtrip_va_thu_dang_wire() {
    let env = Envelope {
        action_id: 42,
        expected_version: Some(7),
        action: Action::Resize {
            cols: 120,
            rows: 40,
        },
    };
    let bytes = encode_envelope(&env);
    // version=1, action_id=42, expected=Some(7), tag=5, cols=120, rows=40.
    assert_eq!(bytes, vec![1, 42, 1, 7, 5, 120, 40]);
    assert_eq!(decode_envelope(&bytes), Ok(env.clone()));
    assert!(env.action.is_write(), "resize la hanh dong ghi (can lease)");
    assert_eq!(env.action.node(), None, "resize khong mang NodeId");

    // Không expected_version.
    let plain = Envelope {
        action_id: 1,
        expected_version: None,
        action: Action::Resize { cols: 80, rows: 24 },
    };
    let bytes = encode_envelope(&plain);
    assert_eq!(bytes, vec![1, 1, 0, 5, 80, 24]);
    assert_eq!(decode_envelope(&bytes), Ok(plain));
}

#[test]
fn resize_bien_u32_va_loi_giai_ma() {
    let env = Envelope {
        action_id: u64::MAX,
        expected_version: Some(0),
        action: Action::Resize {
            cols: u32::MAX,
            rows: u32::MAX,
        },
    };
    let bytes = encode_envelope(&env);
    assert_eq!(decode_envelope(&bytes), Ok(env));

    // Cụt byte cuối ⇒ Truncated (không panic).
    for cut in 1..=3 {
        assert_eq!(
            decode_envelope(&bytes[..bytes.len() - cut]),
            Err(DecodeError::Truncated)
        );
    }
    // Byte thừa ⇒ Trailing.
    let mut extra = bytes.clone();
    extra.push(0);
    assert_eq!(decode_envelope(&extra), Err(DecodeError::Trailing));
    // Thẻ action lạ (7) vẫn bị từ chối. **KT-879**: thẻ 6 đã cấp cho `Action::Input`
    // (append-only) nên ca "thẻ lạ" dùng thẻ kế tiếp chưa cấp — không nới phép kiểm.
    assert_eq!(decode_envelope(&[1, 1, 0, 7]), Err(DecodeError::BadTag(7)));
    // Thẻ 5 thiếu tham số ⇒ Truncated.
    assert_eq!(
        decode_envelope(&[1, 1, 0, 5, 120]),
        Err(DecodeError::Truncated)
    );
    // `cols`/`rows` tràn u32 ⇒ Overflow (fail-closed, không cắt ngầm).
    let mut over = vec![1, 1, 0, 5];
    // u32::MAX + 1 = 0x1_0000_0000 → LEB128 5 byte: 0x80 0x80 0x80 0x80 0x10.
    over.extend_from_slice(&[0x80, 0x80, 0x80, 0x80, 0x10]);
    over.push(24);
    assert_eq!(decode_envelope(&over), Err(DecodeError::Overflow));
}

#[test]
fn vector_vang_v1_khong_doi() {
    // Thẻ cũ vẫn giữ nguyên byte; thêm biến thể mới không được đổi vector vàng.
    let old = Envelope {
        action_id: 1,
        expected_version: None,
        action: Action::Focus { node: 1 },
    };
    assert_eq!(encode_envelope(&old), vec![1, 1, 0, 2, 1]);
    let term = Envelope {
        action_id: 2,
        expected_version: None,
        action: Action::Key {
            node: 9,
            key: String::from("Enter"),
        },
    };
    assert_eq!(
        encode_envelope(&term),
        vec![1, 2, 0, 3, 9, 5, b'E', b'n', b't', b'e', b'r']
    );
}
