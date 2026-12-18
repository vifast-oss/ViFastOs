// SPDX-License-Identifier: MIT OR Apache-2.0
//! KT-255 — test host cho **logic thuần** của virtio-input (bàn phím): không phần cứng, không
//! `unsafe`, không cấp phát.
//!
//! Năm nhóm: (A) `virtio_input_event` 8 byte — encode/parse + ca âm cắt cụt; (B)
//! `virtio_input_config` — offset theo spec 1.2 §5.8.4, `size`/`subsel`, ca âm header ngắn;
//! (C) **bảng chuyển mã phím → ASCII** `key_to_ascii` + máy trạng thái Shift `KeyState`;
//! (D) feature/device id/queue; (E) bitmap `EV_BITS` + `virtio_input_devids`.
//!
//! Mỗi ca âm khẳng định **đúng** lý do từ chối (không chỉ "trả None") để log đỏ tái lập được.

use vifast_virtio::features::F_VERSION_1;
use vifast_virtio::input::{
    decode_devids, decode_name, event_len, is_alt, is_caps_lock, is_ctrl, is_shift,
    is_virtio_input, key_bit, key_to_ascii, negotiated_features, InputConfigHeader, InputDevIds,
    InputError, InputEvent, KeyEvent, KeyState, ABSINFO_BYTES, CFG_BYTES, CFG_EV_BITS,
    CFG_HEADER_BYTES, CFG_ID_DEVIDS, CFG_ID_NAME, CFG_SELECT_OFF, CFG_SIZE_OFF, CFG_SUBSEL_OFF,
    CFG_U_BYTES, CFG_U_OFF, DEVICE_ID_INPUT, DEVIDS_BYTES, EVENT_BUFS, EVENT_BYTES, EV_ABS, EV_KEY,
    EV_REL, EV_SYN, KEY_0, KEY_1, KEY_9, KEY_A, KEY_APOSTROPHE, KEY_BACKSLASH, KEY_BACKSPACE,
    KEY_CAPSLOCK, KEY_COMMA, KEY_DELETE, KEY_DOT, KEY_DOWN, KEY_END, KEY_ENTER, KEY_EQUAL, KEY_ESC,
    KEY_EVENT_MAX_BYTES, KEY_F1, KEY_GRAVE, KEY_HOME, KEY_INSERT, KEY_L, KEY_LEFT, KEY_LEFTALT,
    KEY_LEFTBRACE, KEY_LEFTCTRL, KEY_LEFTSHIFT, KEY_M, KEY_MINUS, KEY_P, KEY_PAGEDOWN, KEY_PAGEUP,
    KEY_Q, KEY_RIGHT, KEY_RIGHTALT, KEY_RIGHTBRACE, KEY_RIGHTCTRL, KEY_RIGHTSHIFT, KEY_SEMICOLON,
    KEY_SLASH, KEY_SPACE, KEY_TAB, KEY_UP, KEY_Z, MIN_QUEUE_SIZE, QUEUES_REQUIRED, QUEUE_SIZE,
    Q_EVENT, SYN_REPORT, VIRTIO_INPUT_F_REP, VIRTIO_INPUT_F_VERSION_1, VIRTIO_INPUT_KEYBOARD,
    VIRTIO_INPUT_KEYBOARD_MODERN_ONLY,
};
use vifast_virtio::pci::{VirtioKind, VENDOR_VIRTIO};

// ---------------------------------------------------------------- (A) virtio_input_event

#[test]
fn event_encode_parse_roundtrip() {
    let event = InputEvent::new(EV_KEY, KEY_A, 1);
    let raw = event.encode();
    assert_eq!(raw.len(), EVENT_BYTES);
    assert_eq!(InputEvent::parse(&raw), Some(event));
    // Ba trường **khác nhau** để hoán vị offset là test đỏ.
    let other = InputEvent::new(EV_REL, 0x1234, 0xdead_beef);
    assert_eq!(InputEvent::parse(&other.encode()), Some(other));
}

#[test]
fn event_parse_dung_offset_little_endian() {
    // `type` u16 @0, `code` u16 @2, `value` u32 @4 — spec 1.2 §5.8.6.
    let raw = [0x01, 0x00, 0x1e, 0x00, 0x01, 0x00, 0x00, 0x00];
    let event = InputEvent::parse(&raw).expect("8 byte phải giải mã được");
    assert_eq!(event.event_type, EV_KEY);
    assert_eq!(event.code, KEY_A);
    assert_eq!(event.value, 1);
}

#[test]
fn event_parse_ngan_hon_8_byte_bi_tu_choi() {
    let raw = InputEvent::new(EV_KEY, KEY_A, 1).encode();
    for len in 0..EVENT_BYTES {
        assert_eq!(
            InputEvent::parse(&raw[..len]),
            None,
            "event {len} byte phải bị từ chối"
        );
    }
    assert!(InputEvent::parse(&raw).is_some());
}

#[test]
fn event_phan_loai_key_va_syn() {
    let down = InputEvent::new(EV_KEY, KEY_A, 1);
    let up = InputEvent::new(EV_KEY, KEY_A, 0);
    let syn = InputEvent::new(EV_SYN, SYN_REPORT, 0);
    assert!(down.is_key() && down.is_key_down() && !down.is_key_up());
    assert!(up.is_key() && up.is_key_up() && !up.is_key_down());
    assert!(syn.is_syn() && !syn.is_key());
    // Ca âm: EV_REL/EV_ABS **không** phải phím.
    assert!(!InputEvent::new(EV_REL, 0, 1).is_key());
    assert!(!InputEvent::new(EV_ABS, 0, 1).is_key());
}

#[test]
fn event_len_chi_nhan_dung_8_byte() {
    assert_eq!(event_len(EVENT_BYTES as u32), Ok(EVENT_BYTES));
    // Ca âm: thiếu/thừa byte đều là lỗi I/O — **không** kẹp im lặng.
    for bad in [0u32, 1, 7, 9, 16, 4096] {
        assert_eq!(event_len(bad), Err(InputError::Io), "used->len={bad}");
    }
}

// ---------------------------------------------------------------- (B) virtio_input_config

#[test]
fn config_header_doc_dung_offset_spec() {
    // select @0, subsel @1, size @2, reserved[5] @3..8, union @8 — spec 1.2 §5.8.4.
    let mut raw = [0u8; CFG_HEADER_BYTES];
    raw[CFG_SELECT_OFF] = CFG_ID_NAME;
    raw[CFG_SUBSEL_OFF] = 0;
    raw[CFG_SIZE_OFF] = 21;
    let header = InputConfigHeader::parse(&raw).expect("8 byte header phải giải mã được");
    assert_eq!(header.select, CFG_ID_NAME);
    assert_eq!(header.subsel, 0);
    assert_eq!(header.size, 21);
    assert_eq!(header.payload_bytes(), 21);
}

#[test]
fn config_header_ngan_hon_8_byte_bi_tu_choi() {
    let raw = [0u8; CFG_HEADER_BYTES];
    for len in 0..CFG_HEADER_BYTES {
        assert_eq!(
            InputConfigHeader::parse(&raw[..len]),
            None,
            "header {len} byte phải bị từ chối"
        );
    }
}

#[test]
fn config_header_size_vuot_union_bi_kep_ve_128() {
    // `size` là u8 nên tối đa 255, nhưng union chỉ 128 byte ⇒ driver **không** đọc quá union.
    let mut raw = [0u8; CFG_HEADER_BYTES];
    raw[CFG_SIZE_OFF] = 255;
    let header = InputConfigHeader::parse(&raw).expect("header hợp lệ");
    assert_eq!(header.payload_bytes(), CFG_U_BYTES);
    assert_eq!(CFG_U_BYTES, 128);
}

#[test]
fn config_hang_so_offset_khop_spec() {
    assert_eq!(CFG_SELECT_OFF, 0);
    assert_eq!(CFG_SUBSEL_OFF, 1);
    assert_eq!(CFG_SIZE_OFF, 2);
    assert_eq!(CFG_U_OFF, 8);
    assert_eq!(CFG_HEADER_BYTES, 8);
    assert_eq!(CFG_BYTES, 136);
    assert_eq!(ABSINFO_BYTES, 20);
    assert_eq!(DEVIDS_BYTES, 8);
    assert_eq!(CFG_U_OFF + CFG_U_BYTES, CFG_BYTES);
}

#[test]
fn config_header_encode_ghi_dung_ba_byte() {
    let header = InputConfigHeader {
        select: CFG_EV_BITS,
        subsel: EV_KEY as u8,
        size: 44,
    };
    let raw = header.encode();
    assert_eq!(raw[CFG_SELECT_OFF], CFG_EV_BITS);
    assert_eq!(raw[CFG_SUBSEL_OFF], EV_KEY as u8);
    assert_eq!(raw[CFG_SIZE_OFF], 44);
    // 5 byte `reserved` phải bằng 0 (spec: driver ghi 0).
    assert_eq!(&raw[3..8], &[0u8; 5]);
    assert_eq!(InputConfigHeader::parse(&raw), Some(header));
}

#[test]
fn decode_name_bo_nul_cuoi() {
    // QEMU gửi `size = sizeof("QEMU Virtio Keyboard")` = 21 ⇒ 20 ký tự + NUL.
    let mut raw = [0u8; 21];
    raw[..20].copy_from_slice(b"QEMU Virtio Keyboard");
    assert_eq!(decode_name(&raw), Some("QEMU Virtio Keyboard"));
    // Không có NUL cuối vẫn đọc được (thiết bị khác có thể không gửi NUL).
    assert_eq!(decode_name(b"keyboard"), Some("keyboard"));
}

#[test]
fn decode_name_rong_hoac_khong_in_duoc_bi_tu_choi() {
    assert_eq!(decode_name(b""), None, "tên rỗng phải bị từ chối");
    assert_eq!(decode_name(&[0u8; 8]), None, "toàn NUL phải bị từ chối");
    // Byte điều khiển / không in được ⇒ không phải tên hợp lệ.
    assert_eq!(decode_name(b"key\x01board"), None);
    assert_eq!(decode_name(&[0xff, 0xfe]), None);
    // Khoảng trắng hai đầu **không** bị cắt (tên là dữ liệu của thiết bị, không phải để làm đẹp).
    assert_eq!(decode_name(b" k "), Some(" k "));
}

// ---------------------------------------------------------------- (C) bảng chuyển mã

#[test]
fn key_to_ascii_chu_thuong_khong_shift() {
    assert_eq!(key_to_ascii(KEY_A, false), Some(b'a'));
    assert_eq!(key_to_ascii(KEY_Q, false), Some(b'q'));
    assert_eq!(key_to_ascii(KEY_Z, false), Some(b'z'));
    // **Ba** hàng rời, thứ tự **QWERTY** (bảng Linux không có `KEY_A..=KEY_Z` liền và không
    // theo alphabet): mỗi hàng phải khớp **nguyên văn** chuỗi chữ thường.
    let rows = [
        (KEY_Q, KEY_P, "qwertyuiop"),
        (KEY_A, KEY_L, "asdfghjkl"),
        (KEY_Z, KEY_M, "zxcvbnm"),
    ];
    for (first, last, want) in rows {
        assert_eq!((last - first) as usize + 1, want.len(), "cỡ hàng");
        for (index, ch) in want.bytes().enumerate() {
            assert_eq!(
                key_to_ascii(first + index as u16, false),
                Some(ch),
                "KEY code {}",
                first + index as u16
            );
        }
    }
    // 26 chữ cái phải phủ **đúng** 26 mã (không dư, không thiếu).
    let mut letters = 0u16;
    for code in 0..=0xff {
        if key_to_ascii(code, false).is_some_and(|b| b.is_ascii_lowercase()) {
            letters += 1;
        }
    }
    assert_eq!(letters, 26);
}

#[test]
fn key_to_ascii_chu_hoa_khi_shift() {
    assert_eq!(key_to_ascii(KEY_A, true), Some(b'A'));
    assert_eq!(key_to_ascii(KEY_Z, true), Some(b'Z'));
    let rows = [
        (KEY_Q, KEY_P, "QWERTYUIOP"),
        (KEY_A, KEY_L, "ASDFGHJKL"),
        (KEY_Z, KEY_M, "ZXCVBNM"),
    ];
    for (first, last, want) in rows {
        assert_eq!((last - first) as usize + 1, want.len(), "cỡ hàng");
        for (index, ch) in want.bytes().enumerate() {
            assert_eq!(
                key_to_ascii(first + index as u16, true),
                Some(ch),
                "KEY code {}",
                first + index as u16
            );
        }
    }
    // Ca âm của bẫy KT-255: `;` (39) và `'` (40) nằm **giữa** dải 30..=50 nhưng **không** phải
    // chữ cái — bản đầu trả 'j'/'k' cho hai mã này.
    assert_eq!(key_to_ascii(KEY_SEMICOLON, false), Some(b';'));
    assert_eq!(key_to_ascii(KEY_APOSTROPHE, false), Some(b'\''));
    assert_eq!(key_to_ascii(KEY_GRAVE, false), Some(b'`'));
    assert_eq!(key_to_ascii(KEY_BACKSLASH, false), Some(b'\\'));
}

#[test]
fn key_to_ascii_so_va_ky_tu_shift_cua_so() {
    // Hàng số: 1..9 rồi 0 (KEY_0 = 11 nằm **sau** KEY_9 = 10).
    assert_eq!(key_to_ascii(KEY_1, false), Some(b'1'));
    assert_eq!(key_to_ascii(KEY_9, false), Some(b'9'));
    assert_eq!(key_to_ascii(KEY_0, false), Some(b'0'));
    // Shift của hàng số là ký tự US: ! @ # $ % ^ & * ( )
    let shifted = *b"!@#$%^&*()";
    for (index, want) in shifted.iter().enumerate() {
        let code = if index == 9 {
            KEY_0
        } else {
            KEY_1 + index as u16
        };
        assert_eq!(key_to_ascii(code, true), Some(*want), "KEY code {code}");
    }
}

#[test]
fn key_to_ascii_dau_cau_co_ban() {
    let cases = [
        (KEY_MINUS, b'-', b'_'),
        (KEY_EQUAL, b'=', b'+'),
        (KEY_LEFTBRACE, b'[', b'{'),
        (KEY_RIGHTBRACE, b']', b'}'),
        (KEY_SEMICOLON, b';', b':'),
        (KEY_APOSTROPHE, b'\'', b'"'),
        (KEY_GRAVE, b'`', b'~'),
        (KEY_BACKSLASH, b'\\', b'|'),
        (KEY_COMMA, b',', b'<'),
        (KEY_DOT, b'.', b'>'),
        (KEY_SLASH, b'/', b'?'),
    ];
    for (code, plain, shifted) in cases {
        assert_eq!(key_to_ascii(code, false), Some(plain), "code {code} thường");
        assert_eq!(key_to_ascii(code, true), Some(shifted), "code {code} shift");
    }
}

#[test]
fn key_to_ascii_dieu_khien_ascii() {
    assert_eq!(key_to_ascii(KEY_ENTER, false), Some(b'\n'));
    assert_eq!(key_to_ascii(KEY_BACKSPACE, false), Some(0x08));
    assert_eq!(key_to_ascii(KEY_TAB, false), Some(b'\t'));
    assert_eq!(key_to_ascii(KEY_ESC, false), Some(0x1b));
    // Space **không** đổi khi Shift (Shift+Space vẫn là space).
    assert_eq!(key_to_ascii(KEY_SPACE, false), Some(b' '));
    assert_eq!(key_to_ascii(KEY_SPACE, true), Some(b' '));
}

#[test]
fn key_to_ascii_ma_la_tra_none() {
    // Ca âm: mã 0 (KEY_RESERVED), phím không sinh ASCII (F1/mũi tên), mã ngoài bảng, mã rác.
    for code in [0u16, KEY_F1, KEY_UP, 0x00ff, 0x02ff, 0xffff] {
        assert_eq!(key_to_ascii(code, false), None, "code {code} thường");
        assert_eq!(key_to_ascii(code, true), None, "code {code} shift");
    }
    // Shift **không** làm một mã lạ thành ASCII.
    assert_eq!(key_to_ascii(KEY_LEFTSHIFT, true), None);
    assert_eq!(key_to_ascii(KEY_RIGHTSHIFT, true), None);
}

#[test]
fn key_state_theo_doi_shift_tra_ascii_dung() {
    let mut state = KeyState::new();
    assert!(!state.shift());
    // `sendkey a`: A xuống, A lên.
    assert_eq!(state.feed(InputEvent::new(EV_KEY, KEY_A, 1)), Some(b'a'));
    assert_eq!(state.feed(InputEvent::new(EV_KEY, KEY_A, 0)), None);
    // `sendkey shift-a`: Shift xuống, A xuống, A lên, Shift lên.
    assert_eq!(state.feed(InputEvent::new(EV_KEY, KEY_LEFTSHIFT, 1)), None);
    assert!(state.shift());
    assert_eq!(state.feed(InputEvent::new(EV_KEY, KEY_A, 1)), Some(b'A'));
    assert_eq!(state.feed(InputEvent::new(EV_KEY, KEY_A, 0)), None);
    assert_eq!(state.feed(InputEvent::new(EV_KEY, KEY_LEFTSHIFT, 0)), None);
    assert!(!state.shift());
    // Sau khi nhả Shift, 'a' lại là chữ thường.
    assert_eq!(state.feed(InputEvent::new(EV_KEY, KEY_A, 1)), Some(b'a'));
}

#[test]
fn key_state_bo_qua_syn_va_khong_co_ban_phim() {
    let mut state = KeyState::new();
    // EV_SYN/SYN_REPORT không sinh ký tự và không đổi trạng thái.
    assert_eq!(state.feed(InputEvent::new(EV_SYN, SYN_REPORT, 0)), None);
    assert!(!state.shift());
    // EV_REL/EV_ABS cũng bị bỏ qua (bàn phím không phát, nhưng driver phải chịu được).
    assert_eq!(state.feed(InputEvent::new(EV_REL, 0, 1)), None);
    assert_eq!(state.feed(InputEvent::new(EV_ABS, 0, 1)), None);
    // Phím không có ASCII ⇒ None nhưng **không** đổi shift.
    assert_eq!(state.feed(InputEvent::new(EV_KEY, KEY_F1, 1)), None);
    assert!(!state.shift());
}

#[test]
fn key_state_autorepeat_value_2_la_nhan() {
    // Không đàm phán `VIRTIO_INPUT_F_REP` nên thiết bị **không** gửi value=2; nếu có thì driver
    // coi như nhấn (value != 0) — không im lặng bỏ ký tự.
    let mut state = KeyState::new();
    assert_eq!(state.feed(InputEvent::new(EV_KEY, KEY_A, 2)), Some(b'a'));
}

#[test]
fn key_state_shift_phai_cung_bat_shift() {
    let mut state = KeyState::new();
    assert_eq!(state.feed(InputEvent::new(EV_KEY, KEY_RIGHTSHIFT, 1)), None);
    assert!(state.shift());
    assert_eq!(state.feed(InputEvent::new(EV_KEY, KEY_A, 1)), Some(b'A'));
    assert_eq!(state.feed(InputEvent::new(EV_KEY, KEY_RIGHTSHIFT, 0)), None);
    assert!(!state.shift());
}

#[test]
fn key_state_chuoi_qemu_that_sendkey_a_va_shift_a() {
    // Đúng chuỗi QEMU phát cho `sendkey a` rồi `sendkey shift-a` (kèm EV_SYN/SYN_REPORT cuối
    // mỗi lô — `virtio_input_handle_sync` của QEMU).
    let events = [
        InputEvent::new(EV_KEY, KEY_A, 1),
        InputEvent::new(EV_KEY, KEY_A, 0),
        InputEvent::new(EV_SYN, SYN_REPORT, 0),
        InputEvent::new(EV_KEY, KEY_LEFTSHIFT, 1),
        InputEvent::new(EV_KEY, KEY_A, 1),
        InputEvent::new(EV_KEY, KEY_A, 0),
        InputEvent::new(EV_KEY, KEY_LEFTSHIFT, 0),
        InputEvent::new(EV_SYN, SYN_REPORT, 0),
    ];
    let mut state = KeyState::new();
    let mut typed = [0u8; 8];
    let mut count = 0usize;
    for event in events {
        if let Some(ascii) = state.feed(event) {
            typed[count] = ascii;
            count += 1;
        }
    }
    assert_eq!(count, 2);
    assert_eq!(&typed[..count], b"aA");
}

// ---------------------------------------------------------------- (D) feature/device/queue

#[test]
fn negotiated_features_luon_version1_va_khong_rep() {
    // Thiết bị báo có REP (bit 0) + VERSION_1 (bit 32) ⇒ driver **chỉ** lấy VERSION_1.
    let device = (1u64 << VIRTIO_INPUT_F_VERSION_1) | (1u64 << VIRTIO_INPUT_F_REP);
    let driver = negotiated_features(device);
    assert_eq!(driver, 1u64 << F_VERSION_1);
    assert_eq!(driver & (1u64 << VIRTIO_INPUT_F_REP), 0);
    // Thiết bị **không** có VERSION_1 ⇒ driver vẫn trả 0 (người gọi fail-closed).
    assert_eq!(negotiated_features(0), 0);
    // Hằng của module phải **khớp** hằng chung (một nguồn, không hai số lệch).
    assert_eq!(VIRTIO_INPUT_F_VERSION_1, F_VERSION_1);
}

#[test]
fn device_id_va_kind_pci_khop() {
    assert_eq!(DEVICE_ID_INPUT, 0x1012);
    assert_eq!(VIRTIO_INPUT_KEYBOARD, 0x1012);
    assert_eq!(VIRTIO_INPUT_KEYBOARD_MODERN_ONLY, 0x1052);
    assert!(is_virtio_input(VENDOR_VIRTIO, VIRTIO_INPUT_KEYBOARD));
    assert!(is_virtio_input(
        VENDOR_VIRTIO,
        VIRTIO_INPUT_KEYBOARD_MODERN_ONLY
    ));
    // Ca âm: blk/net/console **không** phải input; vendor lạ **không** phải input.
    assert!(!is_virtio_input(VENDOR_VIRTIO, 0x1001));
    assert!(!is_virtio_input(VENDOR_VIRTIO, 0x1000));
    assert!(!is_virtio_input(VENDOR_VIRTIO, 0x1003));
    assert!(!is_virtio_input(0x1234, VIRTIO_INPUT_KEYBOARD));
    // `VirtioKind::Input` phải khớp **cùng** tập id (một chỗ quyết định).
    assert!(VirtioKind::Input.matches(VENDOR_VIRTIO, VIRTIO_INPUT_KEYBOARD));
    assert!(VirtioKind::Input.matches(VENDOR_VIRTIO, VIRTIO_INPUT_KEYBOARD_MODERN_ONLY));
    assert!(!VirtioKind::Input.matches(VENDOR_VIRTIO, 0x1001));
    assert_eq!(VirtioKind::Input.name(), "input");
}

#[test]
fn hang_so_queue_dung_duoc() {
    assert_eq!(Q_EVENT, 0);
    assert_eq!(QUEUES_REQUIRED, 1);
    assert!(QUEUE_SIZE.is_power_of_two());
    // Số đệm arm phải ≤ cỡ queue (không publish quá ring) và ≥ 5 (một lô `sendkey shift-a`
    // của QEMU là 5 event: Shift↓ A↓ A↑ Shift↑ SYN). Bất biến **lúc biên dịch** nằm ở
    // `input.rs` (`const _`); ở đây kiểm giá trị cụ thể để đổi hằng là test đỏ.
    assert_eq!(EVENT_BUFS, 8);
    assert_eq!(QUEUE_SIZE, 16);
    assert_eq!(MIN_QUEUE_SIZE, 2);
    assert_eq!(QUEUE_SIZE - MIN_QUEUE_SIZE, 14);
}

#[test]
fn loi_co_ten_de_in_evidence() {
    // D2-102: evidence in **tên**, không in số trần.
    let all = [
        InputError::NotReady,
        InputError::NoDevice,
        InputError::BadEvent,
        InputError::Io,
        InputError::Timeout,
        InputError::QueueFull,
    ];
    for error in all {
        assert!(!error.name().is_empty(), "{error:?} phải có tên");
        assert!(
            error.name().chars().all(|c| c.is_ascii_alphabetic()),
            "tên {} phải là chữ",
            error.name()
        );
    }
    for (index, a) in all.iter().enumerate() {
        for b in &all[index + 1..] {
            assert_ne!(a.name(), b.name(), "hai lỗi trùng tên");
        }
    }
}

// ---------------------------------------------------------------- (E) bitmap + devids

#[test]
fn key_bit_doc_bitmap_ev_bits() {
    // Bitmap `EV_BITS` với subsel = EV_KEY: bit `code` nằm ở byte `code/8`, bit `code%8`.
    let mut bitmap = [0u8; 44];
    bitmap[KEY_A as usize / 8] |= 1 << (KEY_A % 8);
    bitmap[KEY_LEFTSHIFT as usize / 8] |= 1 << (KEY_LEFTSHIFT % 8);
    assert!(key_bit(&bitmap, KEY_A));
    assert!(key_bit(&bitmap, KEY_LEFTSHIFT));
    // Ca âm: phím không có trong bitmap ⇒ false; bitmap ngắn hơn chỉ số ⇒ false (không tràn).
    assert!(!key_bit(&bitmap, KEY_Q));
    assert!(!key_bit(&bitmap, 0x2ff));
    assert!(!key_bit(&[], KEY_A));
    assert!(!key_bit(&bitmap[..2], KEY_A));
}

#[test]
fn decode_devids_dung_offset() {
    // bustype @0, vendor @2, product @4, version @6 — mỗi trường u16 LE (spec 1.2 §5.8.4).
    let raw = [0x00, 0x00, 0x27, 0x06, 0x01, 0x00, 0x01, 0x00];
    let ids = decode_devids(&raw).expect("8 byte devids phải giải mã được");
    assert_eq!(
        ids,
        InputDevIds {
            bustype: 0,
            vendor: 0x0627,
            product: 0x0001,
            version: 0x0001,
        }
    );
    // Ca âm: thiếu byte ⇒ None (không đoán).
    for len in 0..DEVIDS_BYTES {
        assert_eq!(decode_devids(&raw[..len]), None, "devids {len} byte");
    }
}

#[test]
fn hang_so_select_khop_spec() {
    use vifast_virtio::input::{CFG_ABS_INFO, CFG_ID_SERIAL, CFG_PROP_BITS, CFG_UNSET};
    assert_eq!(CFG_UNSET, 0x00);
    assert_eq!(CFG_ID_NAME, 0x01);
    assert_eq!(CFG_ID_SERIAL, 0x02);
    assert_eq!(CFG_ID_DEVIDS, 0x03);
    assert_eq!(CFG_PROP_BITS, 0x10);
    assert_eq!(CFG_EV_BITS, 0x11);
    assert_eq!(CFG_ABS_INFO, 0x12);
    // Bốn loại event mà driver phân biệt (spec 1.2 §5.8.6).
    assert_eq!((EV_SYN, EV_KEY, EV_REL, EV_ABS), (0, 1, 2, 3));
    assert_eq!(SYN_REPORT, 0);
}

// ---------------------------------------------------------------- (F) KeyEvent đầy đủ (KT-828)

/// Sự kiện phím xuống/nhả như QEMU phát (`value = 1` / `0`).
fn down(code: u16) -> InputEvent {
    InputEvent::new(EV_KEY, code, 1)
}

fn up(code: u16) -> InputEvent {
    InputEvent::new(EV_KEY, code, 0)
}

/// Nuốt cả chuỗi sự kiện, gom các `KeyEvent` sinh ra (giữ thứ tự).
fn feed_all(state: &mut KeyState, events: &[InputEvent]) -> Vec<KeyEvent> {
    let mut out = Vec::new();
    for &event in events {
        if let Some(key) = state.feed_event(event) {
            out.push(key);
        }
    }
    out
}

#[test]
fn key_event_phim_dieu_huong_va_nut_dieu_khien() {
    let cases = [
        (KEY_ENTER, KeyEvent::Enter),
        (KEY_BACKSPACE, KeyEvent::Backspace),
        (KEY_TAB, KeyEvent::Tab),
        (KEY_ESC, KeyEvent::Esc),
        (KEY_UP, KeyEvent::Up),
        (KEY_DOWN, KeyEvent::Down),
        (KEY_LEFT, KeyEvent::Left),
        (KEY_RIGHT, KeyEvent::Right),
        (KEY_HOME, KeyEvent::Home),
        (KEY_END, KeyEvent::End),
        (KEY_PAGEUP, KeyEvent::PgUp),
        (KEY_PAGEDOWN, KeyEvent::PgDn),
        (KEY_DELETE, KeyEvent::Delete),
    ];
    for (code, want) in cases {
        let mut state = KeyState::new();
        assert_eq!(
            state.feed_event(down(code)),
            Some(want),
            "phím xuống code {code}"
        );
        assert_eq!(
            state.feed_event(up(code)),
            None,
            "phím nhả code {code} không sinh sự kiện"
        );
        // `EV_SYN`/`EV_REL`/`EV_ABS` không phải phím — không sinh sự kiện, không đổi trạng thái.
        assert_eq!(
            state.feed_event(InputEvent::new(EV_SYN, SYN_REPORT, 0)),
            None
        );
        assert_eq!(state.feed_event(InputEvent::new(EV_REL, 0, 1)), None);
        assert_eq!(state.feed_event(InputEvent::new(EV_ABS, 0, 1)), None);
    }
    // Ca âm: `Insert` không có biến thể trong `KeyEvent` của đặc tả KT-828 nên trả `None`;
    // phím lạ (F1) cũng `None` — không bịa sự kiện.
    let mut state = KeyState::new();
    assert_eq!(state.feed_event(down(KEY_INSERT)), None);
    assert_eq!(state.feed_event(down(KEY_F1)), None);
}

#[test]
fn key_event_shift_va_capslock() {
    let mut state = KeyState::new();
    assert!(!state.shift());
    assert!(!state.caps_lock());
    // Shift trái: A ⇒ 'A'; nhả A ⇒ None; nhả Shift ⇒ 'a' trở lại.
    assert_eq!(state.feed_event(down(KEY_LEFTSHIFT)), None);
    assert!(state.shift());
    assert_eq!(state.feed_event(down(KEY_A)), Some(KeyEvent::Char('A')));
    assert_eq!(state.feed_event(up(KEY_A)), None);
    assert_eq!(state.feed_event(up(KEY_LEFTSHIFT)), None);
    assert!(!state.shift());
    assert_eq!(state.feed_event(down(KEY_A)), Some(KeyEvent::Char('a')));
    // Shift phải cũng bật Shift.
    assert_eq!(state.feed_event(down(KEY_RIGHTSHIFT)), None);
    assert!(state.shift());
    assert_eq!(state.feed_event(down(KEY_A)), Some(KeyEvent::Char('A')));
    assert_eq!(state.feed_event(up(KEY_A)), None);
    assert_eq!(state.feed_event(up(KEY_RIGHTSHIFT)), None);
    // CapsLock: toggle **trên key-down** (value=1) — nhả không toggle.
    assert_eq!(state.feed_event(down(KEY_CAPSLOCK)), None);
    assert!(state.caps_lock());
    assert_eq!(state.feed_event(up(KEY_CAPSLOCK)), None);
    assert!(state.caps_lock(), "nhả CapsLock không toggle lần nữa");
    assert_eq!(state.feed_event(down(KEY_A)), Some(KeyEvent::Char('A')));
    // Tự lặp (value=2) không toggle lại.
    assert_eq!(
        state.feed_event(InputEvent::new(EV_KEY, KEY_CAPSLOCK, 2)),
        None
    );
    assert!(state.caps_lock());
    // Shift + CapsLock ⇒ chữ thường (XOR, như bàn phím thật).
    assert_eq!(state.feed_event(down(KEY_LEFTSHIFT)), None);
    assert_eq!(state.feed_event(down(KEY_A)), Some(KeyEvent::Char('a')));
    assert_eq!(state.feed_event(up(KEY_A)), None);
    assert_eq!(state.feed_event(up(KEY_LEFTSHIFT)), None);
    // CapsLock không đổi số/ký hiệu; Shift vẫn đổi chữ số thành ký hiệu.
    assert_eq!(state.feed_event(down(KEY_1)), Some(KeyEvent::Char('1')));
    assert_eq!(state.feed_event(up(KEY_1)), None);
    assert_eq!(state.feed_event(down(KEY_LEFTSHIFT)), None);
    assert_eq!(state.feed_event(down(KEY_1)), Some(KeyEvent::Char('!')));
    assert_eq!(state.feed_event(up(KEY_1)), None);
    assert_eq!(state.feed_event(up(KEY_LEFTSHIFT)), None);
    // Toggle tắt.
    assert_eq!(state.feed_event(down(KEY_CAPSLOCK)), None);
    assert!(!state.caps_lock());
    assert_eq!(state.feed_event(down(KEY_A)), Some(KeyEvent::Char('a')));
    assert_eq!(state.feed_event(up(KEY_A)), None);
    assert_eq!(state.feed_event(up(KEY_CAPSLOCK)), None);
    assert!(!state.caps_lock());
}

#[test]
fn key_event_ctrl_alt_va_thu_tu_modifier() {
    // KEY_C = 46 (hàng dưới `KEY_Z..=KEY_M`: z x c … — KHÔNG phải `KEY_A + 2` = KEY_D = 32).
    let key_c = KEY_Z + 2;
    let mut state = KeyState::new();
    // Ctrl trái + C ⇒ Ctrl('c') (ký tự gốc, chữ thường).
    assert_eq!(state.feed_event(down(KEY_LEFTCTRL)), None);
    assert!(state.ctrl());
    assert_eq!(state.feed_event(down(key_c)), Some(KeyEvent::Ctrl('c')));
    assert_eq!(state.feed_event(up(key_c)), None);
    assert_eq!(state.feed_event(up(KEY_LEFTCTRL)), None);
    assert!(!state.ctrl());
    // Ctrl phải cũng được theo dõi.
    assert_eq!(state.feed_event(down(KEY_RIGHTCTRL)), None);
    assert!(state.ctrl());
    assert_eq!(state.feed_event(down(key_c)), Some(KeyEvent::Ctrl('c')));
    assert_eq!(state.feed_event(up(key_c)), None);
    assert_eq!(state.feed_event(up(KEY_RIGHTCTRL)), None);
    assert!(!state.ctrl());
    // Ctrl + Shift + A ⇒ Ctrl('a') — Ctrl lấy ký tự **gốc**, bất kể Shift/CapsLock.
    assert_eq!(state.feed_event(down(KEY_LEFTSHIFT)), None);
    assert_eq!(state.feed_event(down(KEY_LEFTCTRL)), None);
    assert_eq!(state.feed_event(down(KEY_A)), Some(KeyEvent::Ctrl('a')));
    assert_eq!(state.feed_event(up(KEY_A)), None);
    assert_eq!(state.feed_event(up(KEY_LEFTCTRL)), None);
    assert_eq!(state.feed_event(up(KEY_LEFTSHIFT)), None);
    // Alt trái + 1 ⇒ Alt('1').
    assert_eq!(state.feed_event(down(KEY_LEFTALT)), None);
    assert!(state.alt());
    assert_eq!(state.feed_event(down(KEY_1)), Some(KeyEvent::Alt('1')));
    assert_eq!(state.feed_event(up(KEY_1)), None);
    assert_eq!(state.feed_event(up(KEY_LEFTALT)), None);
    assert!(!state.alt());
    // Alt phải cũng vậy.
    assert_eq!(state.feed_event(down(KEY_RIGHTALT)), None);
    assert!(state.alt());
    assert_eq!(state.feed_event(down(KEY_1)), Some(KeyEvent::Alt('1')));
    assert_eq!(state.feed_event(up(KEY_1)), None);
    assert_eq!(state.feed_event(up(KEY_RIGHTALT)), None);
    assert!(!state.alt());
    // Alt theo ký tự **hiệu lực** (Shift đổi số → ký hiệu; CapsLock đổi chữ cái như `Char`).
    assert_eq!(state.feed_event(down(KEY_LEFTALT)), None);
    assert_eq!(state.feed_event(down(KEY_LEFTSHIFT)), None);
    assert_eq!(state.feed_event(down(KEY_1)), Some(KeyEvent::Alt('!')));
    assert_eq!(state.feed_event(up(KEY_1)), None);
    assert_eq!(state.feed_event(up(KEY_LEFTSHIFT)), None);
    assert_eq!(state.feed_event(down(KEY_CAPSLOCK)), None);
    assert_eq!(state.feed_event(down(KEY_A)), Some(KeyEvent::Alt('A')));
    assert_eq!(state.feed_event(up(KEY_A)), None);
    assert_eq!(state.feed_event(down(KEY_CAPSLOCK)), None);
    // Ctrl thắng Alt khi cả hai cùng giữ.
    assert_eq!(state.feed_event(down(KEY_LEFTCTRL)), None);
    assert_eq!(state.feed_event(down(key_c)), Some(KeyEvent::Ctrl('c')));
    assert_eq!(state.feed_event(up(key_c)), None);
    assert_eq!(state.feed_event(up(KEY_LEFTCTRL)), None);
    assert_eq!(state.feed_event(up(KEY_LEFTALT)), None);
    assert!(!state.ctrl() && !state.alt());
}

#[test]
fn key_event_term_bytes_va_ascii() {
    let cases: &[(KeyEvent, &[u8])] = &[
        (KeyEvent::Char('A'), "A".as_bytes()),
        (KeyEvent::Char(' '), " ".as_bytes()),
        (KeyEvent::Char('é'), "é".as_bytes()),
        (KeyEvent::Enter, "\n".as_bytes()),
        (KeyEvent::Backspace, &[0x08][..]),
        (KeyEvent::Tab, "\t".as_bytes()),
        (KeyEvent::Esc, &[0x1b][..]),
        (KeyEvent::Up, b"\x1b[A"),
        (KeyEvent::Down, b"\x1b[B"),
        (KeyEvent::Right, b"\x1b[C"),
        (KeyEvent::Left, b"\x1b[D"),
        (KeyEvent::Home, b"\x1b[H"),
        (KeyEvent::End, b"\x1b[F"),
        (KeyEvent::PgUp, b"\x1b[5~"),
        (KeyEvent::PgDn, b"\x1b[6~"),
        (KeyEvent::Delete, b"\x1b[3~"),
        (KeyEvent::Ctrl('c'), &[0x03][..]),
        (KeyEvent::Ctrl('a'), &[0x01][..]),
        (KeyEvent::Ctrl('z'), &[0x1a][..]),
        (KeyEvent::Ctrl('['), &[0x1b][..]),
        (KeyEvent::Alt('1'), b"\x1b1"),
        (KeyEvent::Alt('a'), b"\x1ba"),
        (KeyEvent::Alt('é'), "\x1bé".as_bytes()),
    ];
    for (event, want) in cases {
        let bytes = event.term_bytes();
        assert_eq!(bytes.as_slice(), *want, "term_bytes của {event:?}");
        assert_eq!(bytes.len(), want.len(), "len của {event:?}");
        assert_eq!(bytes.is_empty(), want.is_empty());
    }
    // `as_ascii` — byte ASCII đơn cùng quy ước `key_to_ascii`; phím nhiều byte/modifier ⇒ None.
    let ascii = [
        (KeyEvent::Char('a'), Some(b'a')),
        (KeyEvent::Char('A'), Some(b'A')),
        (KeyEvent::Char(' '), Some(b' ')),
        (KeyEvent::Char('é'), None),
        (KeyEvent::Enter, Some(b'\n')),
        (KeyEvent::Backspace, Some(0x08)),
        (KeyEvent::Tab, Some(b'\t')),
        (KeyEvent::Esc, Some(0x1b)),
        (KeyEvent::Ctrl('c'), Some(0x03)),
        (KeyEvent::Ctrl('['), Some(0x1b)),
        (KeyEvent::Ctrl('1'), None),
        (KeyEvent::Alt('1'), None),
        (KeyEvent::Up, None),
        (KeyEvent::Delete, None),
    ];
    for (event, want) in ascii {
        assert_eq!(event.as_ascii(), want, "as_ascii của {event:?}");
    }
    // Ca biên: Alt + ký tự 4 byte UTF-8 = đúng sức chứa tối đa (ESC + 4).
    let crab = KeyEvent::Alt('🦀');
    assert_eq!(crab.term_bytes().len(), KEY_EVENT_MAX_BYTES);
    assert_eq!(crab.term_bytes().as_slice(), "\x1b🦀".as_bytes());
}

#[test]
fn key_event_hoi_quy_voi_ket_qua_bang_ascii_cu() {
    // Bất biến tương thích ngược: phím nào `key_to_ascii` cũ sinh byte `b` thì `feed_event` sinh
    // `KeyEvent` có `as_ascii() == Some(b)`; phím không có byte thì `KeyEvent` không được bịa
    // byte ASCII (vẫn có thể là phím điều hướng có chuỗi escape).
    for shift in [false, true] {
        for code in 0..=0x2ffu16 {
            let mut state = KeyState::new();
            if shift {
                assert_eq!(state.feed_event(down(KEY_LEFTSHIFT)), None);
                assert!(state.shift());
            }
            let expected = key_to_ascii(code, shift);
            let event = state.feed_event(down(code));
            match expected {
                Some(byte) => assert_eq!(
                    event.and_then(|event| event.as_ascii()),
                    Some(byte),
                    "code {code} shift={shift}: key_to_ascii={byte:#04x}"
                ),
                None => assert_eq!(
                    event.and_then(|event| event.as_ascii()),
                    None,
                    "code {code} shift={shift}: không được bịa byte ASCII"
                ),
            }
        }
    }
}

#[test]
fn key_state_feed_cu_van_giu_nguyen_hanh_vi_ascii() {
    // `feed` cũ chỉ theo dõi Shift và trả ASCII y hệt `key_to_ascii`; CapsLock/Ctrl/Alt không
    // được làm đổi hành vi cũ (hợp đồng tương thích ngược KT-828).
    let mut state = KeyState::new();
    assert_eq!(state.feed_event(down(KEY_CAPSLOCK)), None);
    assert!(state.caps_lock());
    assert_eq!(state.feed_event(down(KEY_LEFTCTRL)), None);
    assert_eq!(state.feed_event(down(KEY_LEFTALT)), None);
    assert_eq!(
        state.feed(down(KEY_A)),
        Some(b'a'),
        "`feed` cũ bỏ qua CapsLock/Ctrl/Alt"
    );
    assert_eq!(state.feed(up(KEY_A)), None);
    assert_eq!(state.feed(down(KEY_1)), Some(b'1'));
    assert_eq!(
        state.feed(down(KEY_UP)),
        None,
        "`feed` cũ vẫn không có phím điều hướng"
    );
    // Shift cũ vẫn hoạt động y nguyên.
    assert_eq!(state.feed(down(KEY_LEFTSHIFT)), None);
    assert!(state.shift());
    assert_eq!(state.feed(down(KEY_A)), Some(b'A'));
    assert_eq!(state.feed(up(KEY_A)), None);
    assert_eq!(state.feed(up(KEY_LEFTSHIFT)), None);
    assert!(!state.shift());
    // `feed` không xoá trạng thái modifier mới; `feed_event` vẫn nhả đúng.
    assert_eq!(state.feed_event(up(KEY_LEFTCTRL)), None);
    assert_eq!(state.feed_event(up(KEY_LEFTALT)), None);
    assert_eq!(state.feed_event(down(KEY_CAPSLOCK)), None);
    assert!(!state.ctrl() && !state.alt() && !state.caps_lock());
}

#[test]
fn key_event_chuoi_qemu_that_shift_caps_ctrl_alt_enter_backspace_mui_ten() {
    // Chuỗi sự kiện QEMU phát (mỗi lô kết thúc `EV_SYN/SYN_REPORT`) cho kịch bản đặc tả KT-828:
    // Shift / CapsLock / Ctrl+C / Alt+1 / Backspace / Enter / bốn phím mũi tên.
    let syn = InputEvent::new(EV_SYN, SYN_REPORT, 0);
    let events = [
        // `sendkey shift-a`
        down(KEY_LEFTSHIFT),
        down(KEY_A),
        up(KEY_A),
        up(KEY_LEFTSHIFT),
        syn,
        // `sendkey caps_lock` rồi `sendkey a`
        down(KEY_CAPSLOCK),
        up(KEY_CAPSLOCK),
        down(KEY_A),
        up(KEY_A),
        syn,
        // `sendkey caps_lock` (tắt lại) rồi `sendkey ctrl-c`
        down(KEY_CAPSLOCK),
        up(KEY_CAPSLOCK),
        down(KEY_LEFTCTRL),
        down(KEY_Z + 2),
        up(KEY_Z + 2),
        up(KEY_LEFTCTRL),
        syn,
        // `sendkey alt-1`
        down(KEY_LEFTALT),
        down(KEY_1),
        up(KEY_1),
        up(KEY_LEFTALT),
        syn,
        // `sendkey backspace`, `sendkey ret`, bốn phím mũi tên
        down(KEY_BACKSPACE),
        up(KEY_BACKSPACE),
        down(KEY_ENTER),
        up(KEY_ENTER),
        down(KEY_UP),
        up(KEY_UP),
        down(KEY_DOWN),
        up(KEY_DOWN),
        down(KEY_LEFT),
        up(KEY_LEFT),
        down(KEY_RIGHT),
        up(KEY_RIGHT),
        syn,
    ];
    let mut state = KeyState::new();
    let got = feed_all(&mut state, &events);
    assert_eq!(
        got,
        vec![
            KeyEvent::Char('A'),
            KeyEvent::Char('A'),
            KeyEvent::Ctrl('c'),
            KeyEvent::Alt('1'),
            KeyEvent::Backspace,
            KeyEvent::Enter,
            KeyEvent::Up,
            KeyEvent::Down,
            KeyEvent::Left,
            KeyEvent::Right,
        ]
    );
    assert!(
        !state.shift() && !state.ctrl() && !state.alt() && !state.caps_lock(),
        "sau cả chuỗi, không modifier nào còn giữ"
    );
}

#[test]
fn hang_so_modifier_va_dieu_huong_khop_linux() {
    // Linux `include/uapi/linux/input-event-codes.h` (cùng bảng QEMU dùng) — khớp `inputsrv::term`.
    assert_eq!(KEY_LEFTCTRL, 29);
    assert_eq!(KEY_RIGHTCTRL, 97);
    assert_eq!(KEY_LEFTALT, 56);
    assert_eq!(KEY_RIGHTALT, 100);
    assert_eq!(KEY_LEFTSHIFT, 42);
    assert_eq!(KEY_RIGHTSHIFT, 54);
    assert_eq!(KEY_CAPSLOCK, 58);
    assert_eq!(KEY_HOME, 102);
    assert_eq!(KEY_UP, 103);
    assert_eq!(KEY_PAGEUP, 104);
    assert_eq!(KEY_LEFT, 105);
    assert_eq!(KEY_RIGHT, 106);
    assert_eq!(KEY_END, 107);
    assert_eq!(KEY_DOWN, 108);
    assert_eq!(KEY_PAGEDOWN, 109);
    assert_eq!(KEY_INSERT, 110);
    assert_eq!(KEY_DELETE, 111);
    assert!(is_shift(KEY_LEFTSHIFT) && is_shift(KEY_RIGHTSHIFT));
    assert!(is_ctrl(KEY_LEFTCTRL) && is_ctrl(KEY_RIGHTCTRL));
    assert!(is_alt(KEY_LEFTALT) && is_alt(KEY_RIGHTALT));
    assert!(is_caps_lock(KEY_CAPSLOCK));
    assert!(!is_shift(KEY_LEFTCTRL));
    assert!(!is_ctrl(KEY_LEFTALT));
    assert!(!is_alt(KEY_LEFTCTRL));
    assert!(!is_caps_lock(KEY_A));
    assert_eq!(KeyState::default(), KeyState::new());
}

// ============================================================================ KT-840: con trỏ tablet

#[test]
fn kt840_pointer_scales_abs_endpoints_and_clamps() {
    use vifast_virtio::input::{PointerEvent, PointerState, ABS_MAX};
    let mut p = PointerState::new(640, 480);
    assert_eq!((p.position(), p.left_pressed()), ((0, 0), false));
    // ABS_X = 0 ⇒ 0; ABS_Y = 0 ⇒ 0.
    assert_eq!(
        p.feed(InputEvent::new(EV_ABS, 0, 0)),
        Some(PointerEvent::Move { x: 0, y: 0 })
    );
    // Đầu mút: 32767 ⇒ width-1 / height-1 (khớp đúng mép phải/đáy).
    assert_eq!(
        p.feed(InputEvent::new(EV_ABS, 0, ABS_MAX as u32)),
        Some(PointerEvent::Move { x: 639, y: 0 })
    );
    assert_eq!(
        p.feed(InputEvent::new(EV_ABS, 1, ABS_MAX as u32)),
        Some(PointerEvent::Move { x: 639, y: 479 })
    );
    // Giữa: 16384 ⇒ 16384*639/32767 = 319.52 ⇒ 319.
    assert_eq!(
        p.feed(InputEvent::new(EV_ABS, 0, 16_384)),
        Some(PointerEvent::Move { x: 319, y: 479 })
    );
    // Vượt thang bị kẹp (không tràn).
    assert_eq!(
        p.feed(InputEvent::new(EV_ABS, 0, 1_000_000)),
        Some(PointerEvent::Move { x: 639, y: 479 })
    );
    assert_eq!(p.position(), (639, 479));
}

#[test]
fn kt840_pointer_left_button_and_ignores_other_events() {
    use vifast_virtio::input::{PointerEvent, PointerState};
    let mut p = PointerState::new(640, 480);
    assert_eq!(
        p.feed(InputEvent::new(EV_KEY, 0x110, 1)),
        Some(PointerEvent::Left { pressed: true })
    );
    assert!(p.left_pressed());
    assert_eq!(
        p.feed(InputEvent::new(EV_KEY, 0x110, 0)),
        Some(PointerEvent::Left { pressed: false })
    );
    assert!(!p.left_pressed());
    // Nút phải/trục REL/EV_SYN/SYN_REPORT: bỏ qua (None), không đổi trạng thái.
    assert_eq!(p.feed(InputEvent::new(EV_KEY, 0x111, 1)), None);
    assert_eq!(p.feed(InputEvent::new(EV_REL, 0, 5)), None);
    assert_eq!(p.feed(InputEvent::new(EV_SYN, 0, 0)), None);
    assert_eq!(p.feed(InputEvent::new(EV_SYN, 1, 0)), None);
    assert_eq!(p.position(), (0, 0));
    // span 0 ⇒ 0 (không chia 0/không panic).
    let mut z = PointerState::new(0, 1);
    assert_eq!(
        z.feed(InputEvent::new(EV_ABS, 1, 32767)),
        Some(PointerEvent::Move { x: 0, y: 0 })
    );
}
