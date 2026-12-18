// SPDX-License-Identifier: MIT OR Apache-2.0
//! `virtio_input` — **logic thuần** của thiết bị virtio-input (bàn phím): device id, feature,
//! `virtio_input_config`, `virtio_input_event`, và **bảng chuyển mã phím → ASCII** — KT-255 (D1).
//!
//! # Phạm vi
//!
//! Chỉ phần **quyết định trên byte**: giải mã `virtio_input_config` (select/subsel/size + union),
//! mã hoá/giải mã `virtio_input_event` 8 byte, đọc bitmap `EV_BITS`, ánh xạ mã phím Linux
//! (`input-event-codes.h`) sang ASCII, cùng máy trạng thái modifier + [`KeyEvent`] đầy đủ và
//! chuỗi byte terminal (KT-828). Không MMIO, không `unsafe`, không cấp phát ⇒ chạy host test
//! (D2-05: đỏ trước rồi mới xanh). Driver thật ở
//! `kernel/vifast-plat-riscv64/src/virtio_input.rs` chỉ còn phần chạm thanh ghi + ring.
//!
//! # Nguồn
//!
//! Virtio 1.2 §5.8 (Input device): §5.8.3 feature, §5.8.4 `virtio_input_config`, §5.8.5
//! `virtio_input_absinfo`/`virtio_input_devids`, §5.8.6 `virtio_input_event`. Mã phím lấy từ
//! Linux `include/uapi/linux/input-event-codes.h` (cùng bảng QEMU dùng cho `virtio-keyboard`).
//!
//! # Vì sao **không** đàm phán `VIRTIO_INPUT_F_REP`
//!
//! `VIRTIO_INPUT_F_REP` (bit 0) là feature **duy nhất** riêng của thiết bị input: nó cho phép
//! thiết bị báo **tự lặp** bằng `value = 2`. Driver KT-255 chỉ cần "phím xuống → một ký tự", nên
//! **không** đàm phán bit này (D2-110B: chỉ dùng ngữ nghĩa của feature **đã** đàm phán). Nếu một
//! thiết bị vẫn gửi `value = 2`, [`KeyState::feed`] coi như **nhấn** — không im lặng bỏ ký tự.
//!
//! # Vì sao bảng chuyển mã nằm ở crate **thuần**
//!
//! Đây là chỗ dễ sai nhất của cả driver (lệch một phím, quên `Shift`, `KEY_0` nằm **sau**
//! `KEY_9`…). Đặt ở crate `no_std` không `unsafe` nghĩa là **mọi** ca biên chạy được trên host
//! trước khi chạm QEMU; kernel chỉ gọi [`key_to_ascii`]/[`KeyState`].

/// `virtio-keyboard` bản transitional (device id `0x1012`) — KT-255 nhắm id này.
pub const VIRTIO_INPUT_KEYBOARD: u16 = 0x1012;
/// `virtio-keyboard` bản modern-only (`disable-legacy=on`, device id `0x1052`) — cùng driver.
pub const VIRTIO_INPUT_KEYBOARD_MODERN_ONLY: u16 = 0x1052;
/// Device id mà driver KT-255 tìm trên bus PCI (`0x1012`).
pub const DEVICE_ID_INPUT: u16 = VIRTIO_INPUT_KEYBOARD;

/// `VIRTIO_F_VERSION_1` (bit 32) — feature **chung** bắt buộc của mọi thiết bị virtio 1.0.
///
/// Tên ở đây nhắc "input" vì đây là feature duy nhất driver input đàm phán; giá trị **phải** bằng
/// [`crate::features::F_VERSION_1`] (có `const` assert bên dưới — một nguồn, không hai số lệch).
pub const VIRTIO_INPUT_F_VERSION_1: u32 = 32;
/// `VIRTIO_INPUT_F_REP` (bit 0) — thiết bị báo tự lặp (`value = 2`). **Không** đàm phán (xem đầu
/// tệp); hằng số vẫn ở đây để test/evidence đọc được bit và lần mở sau không phải đoán số.
pub const VIRTIO_INPUT_F_REP: u32 = 0;

// `const` assert: hai hằng phải khớp. Nếu ai đó đổi một bên, ảnh **không biên dịch được** thay vì
// driver đàm phán nhầm trang feature (bit ≥ 32 nằm ở `device_feature_select = 1`).
const _: () = assert!(VIRTIO_INPUT_F_VERSION_1 == crate::features::F_VERSION_1);

/// `select` chưa đặt (spec 1.2 §5.8.4).
pub const CFG_UNSET: u8 = 0x00;
/// `select` = tên thiết bị (`u.string`, không NUL-terminated theo spec; QEMU gửi kèm NUL).
pub const CFG_ID_NAME: u8 = 0x01;
/// `select` = số sê-ri (`u.string`).
pub const CFG_ID_SERIAL: u8 = 0x02;
/// `select` = `virtio_input_devids` (`u.ids`).
pub const CFG_ID_DEVIDS: u8 = 0x03;
/// `select` = bitmap thuộc tính (`u.bitmap`, `subsel` = 0).
pub const CFG_PROP_BITS: u8 = 0x10;
/// `select` = bitmap mã sự kiện của **một** loại (`subsel` = loại: `EV_KEY`…).
pub const CFG_EV_BITS: u8 = 0x11;
/// `select` = `virtio_input_absinfo` của **một** trục (`subsel` = trục).
pub const CFG_ABS_INFO: u8 = 0x12;

/// Offset `select` trong `virtio_input_config` (spec 1.2 §5.8.4).
pub const CFG_SELECT_OFF: usize = 0;
/// Offset `subsel`.
pub const CFG_SUBSEL_OFF: usize = 1;
/// Offset `size` — số byte **có nghĩa** của union.
pub const CFG_SIZE_OFF: usize = 2;
/// Offset union (`string`/`bitmap`/`abs`/`ids`) — sau 5 byte `reserved`.
pub const CFG_U_OFF: usize = 8;
/// Cỡ phần đầu (select/subsel/size/reserved) của `virtio_input_config`.
pub const CFG_HEADER_BYTES: usize = 8;
/// Cỡ union của `virtio_input_config` (`char string[128]` / `u8 bitmap[128]`).
pub const CFG_U_BYTES: usize = 128;
/// Cỡ **đầy đủ** `virtio_input_config` = 8 + 128.
pub const CFG_BYTES: usize = CFG_HEADER_BYTES + CFG_U_BYTES;
/// Cỡ `virtio_input_absinfo` (5 × `__le32`: min/max/fuzz/flat/res).
pub const ABSINFO_BYTES: usize = 20;
/// Cỡ `virtio_input_devids` (4 × `__le16`: bustype/vendor/product/version).
pub const DEVIDS_BYTES: usize = 8;

/// `EV_SYN` — sự kiện đồng bộ (spec 1.2 §5.8.6).
pub const EV_SYN: u16 = 0;
/// `EV_KEY` — phím/nút.
pub const EV_KEY: u16 = 1;
/// `EV_REL` — trục tương đối (chuột).
pub const EV_REL: u16 = 2;
/// `EV_ABS` — trục tuyệt đối (tablet).
pub const EV_ABS: u16 = 3;
/// `SYN_REPORT` — mã của `EV_SYN` kết thúc một lô sự kiện.
pub const SYN_REPORT: u16 = 0;

/// Cỡ `virtio_input_event` (u16 type + u16 code + u32 value).
pub const EVENT_BYTES: usize = 8;

// ------------------------------------------------------------------ **`KT-840`** con trỏ tablet
// Cùng họ với bàn phím: `virtio-tablet` gửi `EV_ABS ABS_X/ABS_Y` (0..=32767) + `EV_KEY BTN_LEFT`
// trên cùng `virtio_input_event`. Ở đây chỉ phần **thuần** quyết định trên byte: scale toạ độ
// tuyệt đối về pixel màn hình + máy trạng thái nút — test host được, không MMIO/`unsafe`/cấp phát.

/// `ABS_X` — trục X tuyệt đối (Linux `input-event-codes.h`, tablet).
pub const ABS_X: u16 = 0x00;
/// `ABS_Y` — trục Y tuyệt đối.
pub const ABS_Y: u16 = 0x01;
/// `BTN_LEFT` — nút trái chuột/tablet.
pub const BTN_LEFT: u16 = 0x110;
/// Thang tuyệt đối của `virtio-tablet` (QEMU mặc định `ABS_X/ABS_Y ∈ 0..=32767`).
pub const ABS_MAX: u16 = 32_767;

/// **`KT-840`** — sự kiện con trỏ đã chuẩn hoá về **pixel màn hình** (0..width-1, 0..height-1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerEvent {
    /// Di chuyển tới `(x, y)` pixel.
    Move {
        /// Toạ độ X (pixel).
        x: u16,
        /// Toạ độ Y (pixel).
        y: u16,
    },
    /// Nút trái nhấn (`true`) / nhả (`false`) tại vị trí hiện tại.
    Left {
        /// `true` = đang giữ nút trái.
        pressed: bool,
    },
}

/// **`KT-840`** — máy trạng thái con trỏ tablet: scale `ABS_X/ABS_Y` tuyến tính về khung
/// `width×height`, nhớ vị trí + nút trái, phát [`PointerEvent`] theo từng sự kiện. `Copy`,
/// 0 cấp phát (guest `termsrv` giữ nó trong `Desktop`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PointerState {
    width: u16,
    height: u16,
    x: u16,
    y: u16,
    left: bool,
}

impl PointerState {
    /// Trạng thái ban đầu tại `(0, 0)`, không nút, cho khung `width×height` pixel.
    pub const fn new(width: u16, height: u16) -> Self {
        Self {
            width,
            height,
            x: 0,
            y: 0,
            left: false,
        }
    }

    /// Vị trí hiện tại `(x, y)` (pixel).
    pub const fn position(&self) -> (u16, u16) {
        (self.x, self.y)
    }

    /// `true` ⇔ nút trái đang giữ.
    pub const fn left_pressed(&self) -> bool {
        self.left
    }

    /// Nạp một `virtio_input_event`; trả [`PointerEvent`] nếu sự kiện làm đổi con trỏ.
    /// `EV_ABS` (ABS_X/ABS_Y) → [`PointerEvent::Move`] đã scale; `EV_KEY BTN_LEFT` →
    /// [`PointerEvent::Left`]; bỏ qua `EV_SYN`/trục khác/nút khác (0 đoán).
    pub fn feed(&mut self, event: InputEvent) -> Option<PointerEvent> {
        match (event.event_type, event.code) {
            (EV_ABS, ABS_X) => {
                self.x = scale_abs(event.value, self.width);
                Some(PointerEvent::Move {
                    x: self.x,
                    y: self.y,
                })
            }
            (EV_ABS, ABS_Y) => {
                self.y = scale_abs(event.value, self.height);
                Some(PointerEvent::Move {
                    x: self.x,
                    y: self.y,
                })
            }
            (EV_KEY, BTN_LEFT) => {
                self.left = event.value != 0;
                Some(PointerEvent::Left { pressed: self.left })
            }
            _ => None,
        }
    }
}

/// Scale `ABS` (`0..=32767`) → `0..=span-1` (đầu mút khớp đúng mép màn hình); `value` vượt
/// thang bị kẹp, `span == 0` trả `0` (không panic).
fn scale_abs(value: u32, span: u16) -> u16 {
    if span == 0 {
        return 0;
    }
    let v = value.min(ABS_MAX as u32);
    ((v * (span as u32 - 1)) / ABS_MAX as u32) as u16
}

/// Queue `event` (thiết bị → driver) — spec 1.2 §5.8.2.
pub const Q_EVENT: u16 = 0;
/// Queue `status` (driver → thiết bị: LED…) — KT-255 **không** dùng.
pub const Q_STATUS: u16 = 1;
/// Số queue driver **cần**: đúng một (`event`).
pub const QUEUES_REQUIRED: u16 = 1;
/// Cỡ queue driver đặt (luỹ thừa 2). 16 đủ cho một lô `sendkey` + dư, rẻ về `.bss`.
pub const QUEUE_SIZE: u16 = 16;
/// Cỡ queue tối thiểu dùng được (spec: luỹ thừa 2, ≥ 2).
pub const MIN_QUEUE_SIZE: u16 = 2;
/// Số đệm **8 byte** driver arm sẵn trên queue `event`.
///
/// **Vì sao > 1**: QEMU gom sự kiện tới khi thấy `EV_SYN`/`SYN_REPORT` rồi mới lấy **một đệm cho
/// mỗi sự kiện** trong lô; thiếu đệm thì cả lô bị **huỷ** (`virtqueue_unpop`) — mất phím. Một lô
/// `sendkey shift-a` là 5 sự kiện (Shift↓ A↓ A↑ Shift↑ SYN) ⇒ phải arm ≥ 5; 8 là mức rẻ và dư.
pub const EVENT_BUFS: usize = 8;

// Bất biến **lúc biên dịch** của hai hằng trên: arm quá cỡ queue là publish tràn ring; arm < 5 là
// mất lô `sendkey shift-a` của QEMU (5 sự kiện). Đổi một hằng mà vi phạm ⇒ ảnh không biên dịch.
const _: () = assert!(EVENT_BUFS >= 5);
const _: () = assert!(EVENT_BUFS as u16 <= QUEUE_SIZE);

// ---------------------------------------------------------------- mã phím (Linux input-event-codes.h)
/// `KEY_ESC`.
pub const KEY_ESC: u16 = 1;
/// `KEY_1` (hàng số bắt đầu ở 2).
pub const KEY_1: u16 = 2;
/// `KEY_9`.
pub const KEY_9: u16 = 10;
/// `KEY_0` — **sau** `KEY_9` trong bảng Linux (bẫy hay gặp khi viết bảng chuyển mã).
pub const KEY_0: u16 = 11;
/// `KEY_MINUS`.
pub const KEY_MINUS: u16 = 12;
/// `KEY_EQUAL`.
pub const KEY_EQUAL: u16 = 13;
/// `KEY_BACKSPACE`.
pub const KEY_BACKSPACE: u16 = 14;
/// `KEY_TAB`.
pub const KEY_TAB: u16 = 15;
/// `KEY_Q` (hàng chữ trên bắt đầu ở 16).
pub const KEY_Q: u16 = 16;
/// `KEY_P` — cuối dải `KEY_Q..=KEY_P` (16..=25).
pub const KEY_P: u16 = 25;
/// `KEY_LEFTBRACE`.
pub const KEY_LEFTBRACE: u16 = 26;
/// `KEY_RIGHTBRACE`.
pub const KEY_RIGHTBRACE: u16 = 27;
/// `KEY_ENTER`.
pub const KEY_ENTER: u16 = 28;
/// `KEY_LEFTCTRL`.
pub const KEY_LEFTCTRL: u16 = 29;
/// `KEY_RIGHTCTRL` — mã 97 (không liền `KEY_LEFTCTRL` = 29).
pub const KEY_RIGHTCTRL: u16 = 97;
/// `KEY_A` — đầu dải `KEY_A..=KEY_L` (30..=38).
pub const KEY_A: u16 = 30;
/// `KEY_L` — cuối dải `KEY_A..=KEY_L`.
pub const KEY_L: u16 = 38;
/// `KEY_SEMICOLON`.
pub const KEY_SEMICOLON: u16 = 39;
/// `KEY_APOSTROPHE`.
pub const KEY_APOSTROPHE: u16 = 40;
/// `KEY_GRAVE`.
pub const KEY_GRAVE: u16 = 41;
/// `KEY_LEFTSHIFT`.
pub const KEY_LEFTSHIFT: u16 = 42;
/// `KEY_BACKSLASH`.
pub const KEY_BACKSLASH: u16 = 43;
/// `KEY_Z` — đầu dải `KEY_Z..=KEY_M` (44..=50).
pub const KEY_Z: u16 = 44;
/// `KEY_M` — cuối dải `KEY_Z..=KEY_M`.
pub const KEY_M: u16 = 50;
/// `KEY_COMMA`.
pub const KEY_COMMA: u16 = 51;
/// `KEY_DOT`.
pub const KEY_DOT: u16 = 52;
/// `KEY_SLASH`.
pub const KEY_SLASH: u16 = 53;
/// `KEY_RIGHTSHIFT`.
pub const KEY_RIGHTSHIFT: u16 = 54;
/// `KEY_LEFTALT`.
pub const KEY_LEFTALT: u16 = 56;
/// `KEY_RIGHTALT` — mã 100.
pub const KEY_RIGHTALT: u16 = 100;
/// `KEY_SPACE`.
pub const KEY_SPACE: u16 = 57;
/// `KEY_CAPSLOCK`.
pub const KEY_CAPSLOCK: u16 = 58;
/// `KEY_F1` — phím **không** sinh ASCII (dùng cho ca "mã lạ" của TAP).
pub const KEY_F1: u16 = 59;
/// `KEY_HOME` — phím **không** sinh ASCII (chuỗi escape `ESC [ H`).
pub const KEY_HOME: u16 = 102;
/// `KEY_UP` — phím **không** sinh ASCII.
pub const KEY_UP: u16 = 103;
/// `KEY_PAGEUP` — phím **không** sinh ASCII.
pub const KEY_PAGEUP: u16 = 104;
/// `KEY_LEFT` — phím **không** sinh ASCII.
pub const KEY_LEFT: u16 = 105;
/// `KEY_RIGHT` — phím **không** sinh ASCII.
pub const KEY_RIGHT: u16 = 106;
/// `KEY_END` — phím **không** sinh ASCII.
pub const KEY_END: u16 = 107;
/// `KEY_DOWN` — phím **không** sinh ASCII.
pub const KEY_DOWN: u16 = 108;
/// `KEY_PAGEDOWN` — phím **không** sinh ASCII.
pub const KEY_PAGEDOWN: u16 = 109;
/// `KEY_INSERT` — không có biến thể trong [`KeyEvent`] của KT-828 (giữ hằng theo bảng Linux).
pub const KEY_INSERT: u16 = 110;
/// `KEY_DELETE` — phím **không** sinh ASCII.
pub const KEY_DELETE: u16 = 111;
/// `KEY_LEFTMETA`.
pub const KEY_LEFTMETA: u16 = 125;

/// `true` ⇔ `(vendor, device)` là virtio-keyboard mà KT-255 chấp nhận (`0x1012`/`0x1052`).
pub const fn is_virtio_input(vendor: u16, device: u16) -> bool {
    vendor == crate::pci::VENDOR_VIRTIO
        && (device == VIRTIO_INPUT_KEYBOARD || device == VIRTIO_INPUT_KEYBOARD_MODERN_ONLY)
}

/// `true` ⇔ `code` là phím Shift (trái **hoặc** phải) — phím **đổi trạng thái**, không sinh ký tự.
pub const fn is_shift(code: u16) -> bool {
    code == KEY_LEFTSHIFT || code == KEY_RIGHTSHIFT
}

/// `true` ⇔ `code` là phím Ctrl (trái **hoặc** phải) — phím **đổi trạng thái**, không sinh ký tự.
pub const fn is_ctrl(code: u16) -> bool {
    code == KEY_LEFTCTRL || code == KEY_RIGHTCTRL
}

/// `true` ⇔ `code` là phím Alt (trái **hoặc** phải) — phím **đổi trạng thái**, không sinh ký tự.
pub const fn is_alt(code: u16) -> bool {
    code == KEY_LEFTALT || code == KEY_RIGHTALT
}

/// `true` ⇔ `code` là phím CapsLock — toggle trạng thái hoa/thường.
pub const fn is_caps_lock(code: u16) -> bool {
    code == KEY_CAPSLOCK
}

/// Bộ feature driver **chọn** từ `device_features`: **chỉ** `VIRTIO_F_VERSION_1` (bit 32).
///
/// **Không** bật `VIRTIO_INPUT_F_REP` kể cả khi thiết bị báo có (xem đầu tệp). Hàm là **một** chỗ
/// quyết định để "driver có bit X" và "driver dùng đường của X" không lệch nhau (D2-110B).
/// Trả `0` khi thiết bị **không** có `VERSION_1` ⇒ người gọi fail-closed.
pub const fn negotiated_features(device_features: u64) -> u64 {
    if device_features & (1u64 << VIRTIO_INPUT_F_VERSION_1) != 0 {
        1u64 << VIRTIO_INPUT_F_VERSION_1
    } else {
        0
    }
}

/// `virtio_input_event` (§5.8.6) — 8 byte, little-endian.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InputEvent {
    /// `type` (`EV_SYN`/`EV_KEY`/`EV_REL`/`EV_ABS`…). Tên `event_type` vì `type` là từ khoá Rust.
    pub event_type: u16,
    /// `code` — mã phím/trục (bảng Linux).
    pub code: u16,
    /// `value` — 1 = nhấn, 0 = nhả, 2 = tự lặp (chỉ khi đàm phán `REP`).
    pub value: u32,
}

impl InputEvent {
    /// Dựng một sự kiện.
    pub const fn new(event_type: u16, code: u16, value: u32) -> Self {
        Self {
            event_type,
            code,
            value,
        }
    }

    /// Mã hoá little-endian thành 8 byte.
    pub const fn encode(&self) -> [u8; EVENT_BYTES] {
        let kind = self.event_type.to_le_bytes();
        let code = self.code.to_le_bytes();
        let value = self.value.to_le_bytes();
        [
            kind[0], kind[1], code[0], code[1], value[0], value[1], value[2], value[3],
        ]
    }

    /// Giải mã. `None` nếu `raw` ngắn hơn [`EVENT_BYTES`] — **không** đọc tràn, không đoán.
    pub fn parse(raw: &[u8]) -> Option<Self> {
        if raw.len() < EVENT_BYTES {
            return None;
        }
        Some(Self {
            event_type: u16::from_le_bytes([raw[0], raw[1]]),
            code: u16::from_le_bytes([raw[2], raw[3]]),
            value: u32::from_le_bytes([raw[4], raw[5], raw[6], raw[7]]),
        })
    }

    /// `true` ⇔ là sự kiện phím/nút.
    pub const fn is_key(&self) -> bool {
        self.event_type == EV_KEY
    }

    /// `true` ⇔ là sự kiện đồng bộ.
    pub const fn is_syn(&self) -> bool {
        self.event_type == EV_SYN
    }

    /// `true` ⇔ phím **đang xuống** (`value != 0`, gồm cả tự lặp `2`).
    pub const fn is_key_down(&self) -> bool {
        self.is_key() && self.value != 0
    }

    /// `true` ⇔ phím **vừa nhả** (`value == 0`).
    pub const fn is_key_up(&self) -> bool {
        self.is_key() && self.value == 0
    }
}

/// Phần đầu `virtio_input_config` mà driver **ghi** (select/subsel) rồi **đọc lại** (size).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InputConfigHeader {
    /// `select` — loại thông tin muốn đọc.
    pub select: u8,
    /// `subsel` — chỉ số phụ (loại event/trục), 0 nếu không dùng.
    pub subsel: u8,
    /// `size` — số byte **có nghĩa** của union (thiết bị ghi).
    pub size: u8,
}

impl InputConfigHeader {
    /// Dựng header để **ghi** vào device config (5 byte `reserved` = 0).
    pub const fn new(select: u8, subsel: u8) -> Self {
        Self {
            select,
            subsel,
            size: 0,
        }
    }

    /// Mã hoá 8 byte (select/subsel/size + 5 byte `reserved` = 0).
    pub const fn encode(&self) -> [u8; CFG_HEADER_BYTES] {
        [self.select, self.subsel, self.size, 0, 0, 0, 0, 0]
    }

    /// Giải mã 8 byte đầu. `None` nếu ngắn hơn [`CFG_HEADER_BYTES`].
    pub fn parse(raw: &[u8]) -> Option<Self> {
        if raw.len() < CFG_HEADER_BYTES {
            return None;
        }
        Some(Self {
            select: raw[CFG_SELECT_OFF],
            subsel: raw[CFG_SUBSEL_OFF],
            size: raw[CFG_SIZE_OFF],
        })
    }

    /// Số byte union **có nghĩa** = `min(size, 128)` — `size` là `u8` nên có thể vượt union; driver
    /// **không** đọc quá union (spec: `size` ≤ 128).
    pub const fn payload_bytes(&self) -> usize {
        if self.size as usize > CFG_U_BYTES {
            CFG_U_BYTES
        } else {
            self.size as usize
        }
    }
}

/// `virtio_input_devids` (§5.8.5) — danh tính thiết bị, đọc bằng `select = ID_DEVIDS`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InputDevIds {
    /// `bustype` (`BUS_VIRTUAL` = 0x06 trên Linux; QEMU gửi 0).
    pub bustype: u16,
    /// `vendor`.
    pub vendor: u16,
    /// `product`.
    pub product: u16,
    /// `version`.
    pub version: u16,
}

/// Giải mã `virtio_input_devids` (8 byte). `None` nếu ngắn hơn [`DEVIDS_BYTES`].
pub fn decode_devids(raw: &[u8]) -> Option<InputDevIds> {
    if raw.len() < DEVIDS_BYTES {
        return None;
    }
    Some(InputDevIds {
        bustype: u16::from_le_bytes([raw[0], raw[1]]),
        vendor: u16::from_le_bytes([raw[2], raw[3]]),
        product: u16::from_le_bytes([raw[4], raw[5]]),
        version: u16::from_le_bytes([raw[6], raw[7]]),
    })
}

/// Giải mã **tên** thiết bị (`select = ID_NAME`): bỏ NUL cuối, đòi ASCII in được.
///
/// `None` nếu rỗng, toàn NUL, hoặc có byte ngoài `0x20..=0x7e` — fail-closed: một "tên" chứa byte
/// điều khiển không phải tên, và in nó ra log là làm hỏng bằng chứng.
pub fn decode_name(raw: &[u8]) -> Option<&str> {
    let mut end = raw.len();
    while end > 0 && raw[end - 1] == 0 {
        end -= 1;
    }
    if end == 0 {
        return None;
    }
    let bytes = &raw[..end];
    for &byte in bytes {
        if !(0x20..=0x7e).contains(&byte) {
            return None;
        }
    }
    core::str::from_utf8(bytes).ok()
}

/// `true` ⇔ bit `code` bật trong bitmap `EV_BITS` (byte `code/8`, bit `code%8`).
///
/// Bitmap ngắn hơn chỉ số ⇒ `false` (không đọc tràn). Dùng để chứng minh thiết bị **có** phím ta
/// sắp bơm, thay vì tin lời khai.
pub fn key_bit(bitmap: &[u8], code: u16) -> bool {
    let index = code as usize / 8;
    if index >= bitmap.len() {
        return false;
    }
    bitmap[index] & (1 << (code % 8)) != 0
}

/// Độ dài một sự kiện từ `used->len` của queue `event`: **phải đúng** [`EVENT_BYTES`].
///
/// Thiết bị ghi một `virtio_input_event` vào mỗi đệm 8 byte ⇒ `len` khác 8 là bất thường; driver
/// **không** kẹp im lặng mà trả [`InputError::Io`] (D2-110: dùng `qsize`/`len` thật, không đoán).
pub const fn event_len(used_len: u32) -> Result<usize, InputError> {
    if used_len == EVENT_BYTES as u32 {
        Ok(EVENT_BYTES)
    } else {
        Err(InputError::Io)
    }
}

/// Bảng ký tự **Shift** của hàng số `KEY_1..KEY_9` (US layout).
const SHIFTED_DIGITS: [u8; 9] = *b"!@#$%^&*(";

/// Ba hàng chữ cái của bàn phím US, **đúng thứ tự mã** của bảng Linux.
///
/// **Bẫy đã tự gặp (KT-255)**: mã phím **không** theo thứ tự alphabet — `KEY_Q..=KEY_P` là
/// `q w e r t y u i o p` (QWERTY), `KEY_A..=KEY_L` là `a s d f g h j k l`, `KEY_Z..=KEY_M` là
/// `z x c v b n m`. Và `KEY_A..=KEY_Z` **không** phải một dải liên tiếp: 30..=50 còn chứa
/// `KEY_SEMICOLON` (39), `KEY_APOSTROPHE` (40), `KEY_GRAVE` (41), `KEY_LEFTSHIFT` (42),
/// `KEY_BACKSLASH` (43). Hai bản sai đầu tiên (`base + (code - first)`) cho `w`→`r`, `;`→`j`,
/// `M`(77)→`M` — test host bắt **trước** khi chạm QEMU (D2-05).
const ROW_TOP: [u8; 10] = *b"qwertyuiop";
const ROW_HOME: [u8; 9] = *b"asdfghjkl";
const ROW_BOTTOM: [u8; 7] = *b"zxcvbnm";

/// Dịch một chữ thường sang chữ hoa khi `shift` (chênh 32 — chỉ đúng cho ASCII chữ cái).
const fn letter(lower: u8, shift: bool) -> u8 {
    if shift {
        lower - 32
    } else {
        lower
    }
}

/// **Bảng chuyển mã phím → ASCII** (layout US, không dead-key, không compose).
///
/// `shift` là trạng thái Shift **tại lúc phím xuống** (driver theo dõi bằng [`KeyState`]).
/// `None` ⇔ phím **không** sinh byte ASCII (F1, mũi tên, Ctrl/Alt/Meta, mã ngoài bảng) — ca âm
/// bắt buộc của bảng này.
///
/// Quy ước có chủ đích: `Enter` → `\n` (0x0a), `Backspace` → 0x08, `Tab` → `\t`, `Esc` → 0x1b,
/// `Space` → `' '` (Shift **không** đổi). Đây là các mã ASCII điều khiển chuẩn, không phải "ký tự
/// in được" — nhưng chúng là byte ASCII thật mà một shell cần.
pub const fn key_to_ascii(code: u16, shift: bool) -> Option<u8> {
    // Chữ cái: **ba** hàng rời, tra bảng theo đúng thứ tự mã (xem `ROW_*`).
    if code >= KEY_Q && code <= KEY_P {
        return Some(letter(ROW_TOP[(code - KEY_Q) as usize], shift));
    }
    if code >= KEY_A && code <= KEY_L {
        return Some(letter(ROW_HOME[(code - KEY_A) as usize], shift));
    }
    if code >= KEY_Z && code <= KEY_M {
        return Some(letter(ROW_BOTTOM[(code - KEY_Z) as usize], shift));
    }
    // Hàng số: `KEY_1..=KEY_9` = 2..=10; `KEY_0` = 11 nằm **sau** `KEY_9`.
    if code >= KEY_1 && code <= KEY_9 {
        let index = (code - KEY_1) as usize;
        return Some(if shift {
            SHIFTED_DIGITS[index]
        } else {
            b'1' + index as u8
        });
    }
    match code {
        KEY_0 => Some(if shift { b')' } else { b'0' }),
        KEY_SPACE => Some(b' '),
        KEY_ENTER => Some(b'\n'),
        KEY_BACKSPACE => Some(0x08),
        KEY_TAB => Some(b'\t'),
        KEY_ESC => Some(0x1b),
        KEY_MINUS => Some(if shift { b'_' } else { b'-' }),
        KEY_EQUAL => Some(if shift { b'+' } else { b'=' }),
        KEY_LEFTBRACE => Some(if shift { b'{' } else { b'[' }),
        KEY_RIGHTBRACE => Some(if shift { b'}' } else { b']' }),
        KEY_SEMICOLON => Some(if shift { b':' } else { b';' }),
        KEY_APOSTROPHE => Some(if shift { b'"' } else { b'\'' }),
        KEY_GRAVE => Some(if shift { b'~' } else { b'`' }),
        KEY_BACKSLASH => Some(if shift { b'|' } else { b'\\' }),
        KEY_COMMA => Some(if shift { b'<' } else { b',' }),
        KEY_DOT => Some(if shift { b'>' } else { b'.' }),
        KEY_SLASH => Some(if shift { b'?' } else { b'/' }),
        _ => None,
    }
}

/// Số byte tối đa của chuỗi terminal của một [`KeyEvent`] — `ESC` + 4 byte UTF-8 (`Alt` + ký tự
/// ngoài ASCII, xem [`KeyEvent::term_bytes`]).
pub const KEY_EVENT_MAX_BYTES: usize = 5;

/// Một phím **đã giải mã** từ `virtio_input_event` (KT-828) — kiểu thuần, không cấp phát.
///
/// `KeyState::feed` cũ (ASCII đơn) giữ nguyên; [`KeyState::feed_event`] trả kiểu này cho phím
/// điều hướng, phím điều khiển và tổ hợp Ctrl/Alt. Quy ước ký tự:
///
/// - [`KeyEvent::Char`] đã áp Shift/CapsLock: chữ cái theo `Shift XOR CapsLock`, số/ký hiệu theo
///   Shift.
/// - [`KeyEvent::Ctrl`] mang ký tự **gốc** của phím (không Shift/CapsLock; chữ cái là chữ thường)
///   vì mã điều khiển ASCII phụ thuộc phím, không phụ thuộc hoa/thường (`Ctrl+C` ⇒ `Ctrl('c')`).
/// - [`KeyEvent::Alt`] mang ký tự **hiệu lực** như [`KeyEvent::Char`] (`Alt+Shift+1` ⇒ `Alt('!')`).
/// - Phím điều hướng/điều khiển (`Enter`, `Backspace`, `Tab`, `Esc`, mũi tên, `Home`/`End`,
///   `PgUp`/`PgDn`, `Delete`) giữ nguyên biến thể khi modifier đang giữ (đặc tả KT-828 không có
///   biến thể `Ctrl(Left)`…).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyEvent {
    /// Ký tự in được (đã áp Shift/CapsLock).
    Char(char),
    /// `KEY_ENTER`.
    Enter,
    /// `KEY_BACKSPACE`.
    Backspace,
    /// `KEY_TAB`.
    Tab,
    /// `KEY_ESC`.
    Esc,
    /// `KEY_UP`.
    Up,
    /// `KEY_DOWN`.
    Down,
    /// `KEY_LEFT`.
    Left,
    /// `KEY_RIGHT`.
    Right,
    /// `KEY_HOME`.
    Home,
    /// `KEY_END`.
    End,
    /// `KEY_PAGEUP`.
    PgUp,
    /// `KEY_PAGEDOWN`.
    PgDn,
    /// `KEY_DELETE`.
    Delete,
    /// Ctrl + phím ký tự: ký tự **gốc** (không Shift/CapsLock; chữ cái là chữ thường).
    Ctrl(char),
    /// Alt + phím ký tự: ký tự **hiệu lực** (như [`KeyEvent::Char`]).
    Alt(char),
}

/// Chuỗi byte terminal (VT100/xterm) của một [`KeyEvent`] — tối đa [`KEY_EVENT_MAX_BYTES`] byte.
///
/// `no_std`, không cấp phát: bộ đệm cố định nằm trong giá trị trả về.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyBytes {
    bytes: [u8; KEY_EVENT_MAX_BYTES],
    len: usize,
}

impl KeyBytes {
    /// Số byte có nghĩa.
    pub const fn len(&self) -> usize {
        self.len
    }

    /// `true` ⇔ rỗng.
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Các byte có nghĩa.
    pub fn as_slice(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

/// Byte điều khiển ASCII của `Ctrl(c)`: `'a'..='z'`/`'A'..='Z'` và `'@'..='_'` ⇒ `c & 0x1f`
/// (`Ctrl+C` ⇒ `0x03`), `'?'` ⇒ `0x7f` (DEL). Ký tự khác ⇒ `None` (không có mã điều khiển).
const fn ctrl_byte(c: char) -> Option<u8> {
    let value = c as u32;
    if value > 0x7f {
        return None;
    }
    let byte = value as u8;
    if matches!(byte, b'a'..=b'z' | b'@'..=b'_') {
        Some(byte & 0x1f)
    } else if byte == b'?' {
        Some(0x7f)
    } else {
        None
    }
}

impl KeyEvent {
    /// Byte ASCII **đơn** của sự kiện, nếu có — cùng quy ước với [`key_to_ascii`] cho phím cũ.
    ///
    /// `None` cho phím điều hướng (chuỗi escape nhiều byte), [`KeyEvent::Alt`] và `Ctrl` không
    /// map được thành một byte điều khiển/ASCII.
    pub const fn as_ascii(&self) -> Option<u8> {
        match *self {
            KeyEvent::Char(c) => {
                let value = c as u32;
                if value <= 0x7f {
                    Some(value as u8)
                } else {
                    None
                }
            }
            KeyEvent::Enter => Some(b'\n'),
            KeyEvent::Backspace => Some(0x08),
            KeyEvent::Tab => Some(b'\t'),
            KeyEvent::Esc => Some(0x1b),
            KeyEvent::Ctrl(c) => ctrl_byte(c),
            KeyEvent::Alt(_) => None,
            KeyEvent::Up
            | KeyEvent::Down
            | KeyEvent::Left
            | KeyEvent::Right
            | KeyEvent::Home
            | KeyEvent::End
            | KeyEvent::PgUp
            | KeyEvent::PgDn
            | KeyEvent::Delete => None,
        }
    }

    /// Chuỗi byte terminal (VT100/xterm) của sự kiện.
    ///
    /// - `Char(c)` → UTF-8 của `c`; `Enter` → `"\n"`; `Backspace` → `0x08`; `Tab` → `"\t"`;
    ///   `Esc` → `0x1b`.
    /// - Mũi tên → `ESC [ A..D`; `Home`/`End` → `ESC [ H`/`ESC [ F`; `PgUp`/`PgDn`/`Delete` →
    ///   `ESC [ 5~`/`ESC [ 6~`/`ESC [ 3~`.
    /// - `Ctrl(c)` → byte điều khiển ASCII (`'a'..='z'`/`'@'..='_'` ⇒ `c & 0x1f`, `'?'` ⇒ `0x7f`);
    ///   ký tự không có mã điều khiển giữ UTF-8 của `c` (như `TermIn` cũ với `Ctrl+1`).
    /// - `Alt(c)` → `ESC` + UTF-8 của `c`.
    pub fn term_bytes(&self) -> KeyBytes {
        let mut out = KeyBytes {
            bytes: [0u8; KEY_EVENT_MAX_BYTES],
            len: 0,
        };
        match *self {
            KeyEvent::Char(c) => out.push_char(c),
            KeyEvent::Enter => out.push_bytes(b"\n"),
            KeyEvent::Backspace => out.push_bytes(&[0x08]),
            KeyEvent::Tab => out.push_bytes(b"\t"),
            KeyEvent::Esc => out.push_bytes(&[0x1b]),
            KeyEvent::Up => out.push_bytes(b"\x1b[A"),
            KeyEvent::Down => out.push_bytes(b"\x1b[B"),
            KeyEvent::Right => out.push_bytes(b"\x1b[C"),
            KeyEvent::Left => out.push_bytes(b"\x1b[D"),
            KeyEvent::Home => out.push_bytes(b"\x1b[H"),
            KeyEvent::End => out.push_bytes(b"\x1b[F"),
            KeyEvent::PgUp => out.push_bytes(b"\x1b[5~"),
            KeyEvent::PgDn => out.push_bytes(b"\x1b[6~"),
            KeyEvent::Delete => out.push_bytes(b"\x1b[3~"),
            KeyEvent::Ctrl(c) => match ctrl_byte(c) {
                Some(byte) => out.push_bytes(&[byte]),
                None => out.push_char(c),
            },
            KeyEvent::Alt(c) => {
                out.push_bytes(&[0x1b]);
                out.push_char(c);
            }
        }
        out
    }
}

impl KeyBytes {
    /// Đẩy một byte (bỏ qua nếu đầy — mọi biến thể của [`KeyEvent`] đều nằm trong
    /// [`KEY_EVENT_MAX_BYTES`]).
    fn push_byte(&mut self, byte: u8) {
        if self.len < KEY_EVENT_MAX_BYTES {
            self.bytes[self.len] = byte;
            self.len += 1;
        }
    }

    /// Đẩy nhiều byte.
    fn push_bytes(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.push_byte(byte);
        }
    }

    /// Đẩy UTF-8 của một ký tự.
    fn push_char(&mut self, c: char) {
        let mut buf = [0u8; 4];
        self.push_bytes(c.encode_utf8(&mut buf).as_bytes());
    }
}

/// Ánh xạ mã phím điều hướng/điều khiển Linux → [`KeyEvent`] (không phụ thuộc modifier đang giữ).
const fn navigation_key(code: u16) -> Option<KeyEvent> {
    match code {
        KEY_ENTER => Some(KeyEvent::Enter),
        KEY_BACKSPACE => Some(KeyEvent::Backspace),
        KEY_TAB => Some(KeyEvent::Tab),
        KEY_ESC => Some(KeyEvent::Esc),
        KEY_UP => Some(KeyEvent::Up),
        KEY_DOWN => Some(KeyEvent::Down),
        KEY_LEFT => Some(KeyEvent::Left),
        KEY_RIGHT => Some(KeyEvent::Right),
        KEY_HOME => Some(KeyEvent::Home),
        KEY_END => Some(KeyEvent::End),
        KEY_PAGEUP => Some(KeyEvent::PgUp),
        KEY_PAGEDOWN => Some(KeyEvent::PgDn),
        KEY_DELETE => Some(KeyEvent::Delete),
        _ => None,
    }
}

/// Sự kiện ký tự của một phím in được theo trạng thái modifier hiện tại.
///
/// - Không modifier / chỉ Shift/CapsLock ⇒ [`KeyEvent::Char`] (chữ cái theo `Shift XOR CapsLock`,
///   số/ký hiệu theo Shift).
/// - Ctrl ⇒ [`KeyEvent::Ctrl`] với ký tự **gốc** (`key_to_ascii(code, false)` — chữ cái thường).
/// - Alt (không Ctrl) ⇒ [`KeyEvent::Alt`] với ký tự **hiệu lực** như `Char`.
fn char_event(code: u16, shift: bool, ctrl: bool, alt: bool, caps_lock: bool) -> Option<KeyEvent> {
    let base = key_to_ascii(code, false)?;
    if ctrl {
        return Some(KeyEvent::Ctrl(base as char));
    }
    let shifted = key_to_ascii(code, true)?;
    let letter = base.is_ascii_lowercase();
    let upper = if letter { shift ^ caps_lock } else { shift };
    let effective = if upper { shifted } else { base };
    if alt {
        Some(KeyEvent::Alt(effective as char))
    } else {
        Some(KeyEvent::Char(effective as char))
    }
}

/// Máy trạng thái modifier + chuyển mã: nuốt sự kiện, trả ký tự ASCII (API cũ [`KeyState::feed`])
/// hoặc [`KeyEvent`] đầy đủ ([`KeyState::feed_event`] — KT-828).
///
/// Vì sao cần trạng thái: `virtio_input_event` **không** mang cờ Shift; thiết bị chỉ gửi
/// `EV_KEY KEY_LEFTSHIFT 1` rồi `EV_KEY KEY_A 1`. Driver phải nhớ Shift giữa hai sự kiện — và
/// phải nhớ **theo đúng thứ tự** (Shift↑ trước A↓ ⇒ 'a').
///
/// Mỗi cặp modifier trái/phải dùng chung một cờ (`LeftShift`/`RightShift` cùng `shift`, …) —
/// đúng hành vi cũ của `feed` với Shift: nhả một phím khi phím kia còn giữ sẽ tắt trạng thái.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KeyState {
    shift: bool,
    ctrl: bool,
    alt: bool,
    caps_lock: bool,
}

impl KeyState {
    /// Trạng thái đầu: Shift **không** bật.
    pub const fn new() -> Self {
        Self {
            shift: false,
            ctrl: false,
            alt: false,
            caps_lock: false,
        }
    }

    /// `true` ⇔ Shift đang giữ.
    pub const fn shift(&self) -> bool {
        self.shift
    }

    /// `true` ⇔ Ctrl (trái **hoặc** phải) đang giữ.
    pub const fn ctrl(&self) -> bool {
        self.ctrl
    }

    /// `true` ⇔ Alt (trái **hoặc** phải) đang giữ.
    pub const fn alt(&self) -> bool {
        self.alt
    }

    /// `true` ⇔ CapsLock đang bật (đã toggle).
    pub const fn caps_lock(&self) -> bool {
        self.caps_lock
    }

    /// Nuốt **một** sự kiện; trả byte ASCII khi sự kiện là **phím xuống** của phím có ASCII.
    ///
    /// - `EV_SYN`/`EV_REL`/`EV_ABS` ⇒ `None` (không đổi trạng thái).
    /// - Shift xuống/nhả ⇒ cập nhật trạng thái, `None`.
    /// - Phím nhả (`value == 0`) ⇒ `None`.
    /// - Phím xuống (`value != 0`, gồm tự lặp `2`) ⇒ [`key_to_ascii`] với Shift hiện tại.
    pub fn feed(&mut self, event: InputEvent) -> Option<u8> {
        if !event.is_key() {
            return None;
        }
        if is_shift(event.code) {
            self.shift = event.value != 0;
            return None;
        }
        if event.value == 0 {
            return None;
        }
        key_to_ascii(event.code, self.shift)
    }

    /// Nuốt **một** sự kiện; trả [`KeyEvent`] đầy đủ (KT-828) hoặc `None` khi chỉ đổi trạng thái
    /// modifier / phím nhả / sự kiện không phải phím.
    ///
    /// - `EV_SYN`/`EV_REL`/`EV_ABS` ⇒ `None` (không đổi trạng thái).
    /// - Shift/Ctrl/Alt (trái **hoặc** phải): trạng thái = `value != 0` (gồm tự lặp `2`), `None`.
    /// - CapsLock: toggle **một lần** trên phím xuống thật (`value == 1`); nhả (`0`) và tự lặp
    ///   (`2`) không đổi trạng thái.
    /// - Phím nhả (`value == 0`) ⇒ `None`; phím xuống (`value != 0`) ⇒ [`KeyEvent`].
    ///
    /// Lưu ý: [`KeyState::feed`] cũ chỉ theo dõi Shift và không áp CapsLock/Ctrl/Alt — giữ nguyên
    /// hành vi đó; `feed_event` dùng chung trạng thái Shift/Ctrl/Alt/CapsLock ở trên.
    pub fn feed_event(&mut self, event: InputEvent) -> Option<KeyEvent> {
        if !event.is_key() {
            return None;
        }
        let down = event.value != 0;
        if is_shift(event.code) {
            self.shift = down;
            return None;
        }
        if is_ctrl(event.code) {
            self.ctrl = down;
            return None;
        }
        if is_alt(event.code) {
            self.alt = down;
            return None;
        }
        if is_caps_lock(event.code) {
            // Toggle **một lần** trên phím xuống thật (value=1); nhả (0) và tự lặp (2) không đổi.
            if event.value == 1 {
                self.caps_lock = !self.caps_lock;
            }
            return None;
        }
        if !down {
            return None;
        }
        if let Some(key) = navigation_key(event.code) {
            return Some(key);
        }
        char_event(event.code, self.shift, self.ctrl, self.alt, self.caps_lock)
    }
}

/// Lỗi của driver virtio-input — có **tên** để in evidence (D2-102), không in số trần.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputError {
    /// Chưa init / chưa `DRIVER_OK`.
    NotReady,
    /// Không thấy thiết bị virtio-input trên bus (fail-closed, **không** PANIC).
    NoDevice,
    /// Sự kiện sai cỡ (`used->len` ≠ 8) hoặc không giải mã được.
    BadEvent,
    /// `used->len`/`used->id` vô lý.
    Io,
    /// Poll `used` quá hạn (không có ngắt ở KT-255).
    Timeout,
    /// Queue đầy (chưa kịp thu hồi descriptor).
    QueueFull,
}

impl InputError {
    /// Tên để in evidence.
    pub const fn name(self) -> &'static str {
        match self {
            InputError::NotReady => "NotReady",
            InputError::NoDevice => "NoDevice",
            InputError::BadEvent => "BadEvent",
            InputError::Io => "Io",
            InputError::Timeout => "Timeout",
            InputError::QueueFull => "QueueFull",
        }
    }
}
