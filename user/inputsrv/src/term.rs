// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-423c`** — đóng gói input thành **`term.vidl`** (`termsrv`/ViTerm) + đăng ký tên qua
//! **`ns.vidl`** (`namesrv`, `ns_ep = 28`).
//!
//! # Vì sao input phải đi qua `term.vidl`
//!
//! `spec/protocols/term.vidl` chốt: byte đi qua **buffer cap của người gọi** (`text`), `len` = số
//! byte có nghĩa; `get` trả `u32 = status | (value << 8)` (`0` OK, `1` END — chưa có byte nào,
//! `2` ERR + mã lỗi ABI ở byte 1), `value` 24 bit = số byte đã ghi. Vì vậy driver **không** tự
//! định nghĩa một "kênh input" riêng: nó dịch sự kiện virtio-input thành **byte terminal** rồi
//! trả lời `term.get` — cùng một hợp đồng cho UART/PS2/virtio, không phụ thuộc nền tảng.
//!
//! ```text
//! virtio_input_event{EV_KEY}  ─► key_to_ascii/KeyState (vifast_virtio::input)  ─► byte ASCII
//! virtio_input_event{EV_KEY,BTN_*} + {EV_REL}/{EV_ABS} + {EV_SYN,SYN_REPORT}
//!                             ─► báo cáo chuột SGR (xterm §mouse tracking)      ─► ESC [ < b ; x ; y M
//! ```
//!
//! # Vì sao chuột ở đây, không phải driver riêng
//!
//! QEMU `-device virtio-keyboard-pci` chỉ gửi `EV_KEY`; `virtio-mouse`/`virtio-tablet` gửi
//! `EV_REL`/`EV_ABS` + `BTN_*` trên **cùng** loại thiết bị (cùng `virtio_input_event`). Bộ dịch
//! này nhận cả hai họ sự kiện trên một queue `event`, nên ảnh chỉ cần **một** thiết bị input là đủ
//! cho bàn phím + con trỏ; `ABS_INFO` (scale tuyệt đối chính xác) thuộc `KT-423f` — ở đây dùng
//! thang tuyến tính `0..=32767` của QEMU (`virtio-tablet` mặc định).
//!
//! # `namesrv`
//!
//! `ns.vidl` (`register(name, len, cap ep) -> u32`) và ô cap `ns_ep` = **28** của `BootCapLayout`
//! v3. Tên dịch vụ: **`input`** (ASCII `[a-z0-9_-]`, ≤ 16 byte — đúng `bytes16` của `ns.vidl`).
//! [`NS_EP`] đọc từ [`vifast_abi::BOOT_CAPS`] (**sinh từ `spec/abi.toml`**), không chép số.

use vifast_virtio::input::{key_to_ascii, InputEvent, KeyState};

use crate::drv;

/// Ô cap `ns_ep` của `BootCapLayout` v3 — **đọc từ spec** (`vifast_abi::BOOT_CAPS`), `28`.
pub const NS_EP: u16 = vifast_abi::BOOT_CAPS.ns_ep;

/// Tên dịch vụ đăng ký với `namesrv` (`bytes16`, ASCII `[a-z0-9_-]`).
pub const NAME: &[u8] = b"input";

/// Cỡ trường tên của `ns.vidl` (`bytes16` = 2 word MR).
pub const NAME_MAX: usize = 16;

/// Trạng thái `term.get`: OK — `value` byte đã ghi vào `text`.
pub const TERM_OK: u32 = 0;
/// Trạng thái `term.get`: END — chưa có byte nào (không chặn, không lỗi).
pub const TERM_END: u32 = 1;
/// Trạng thái `term.get`: ERR — mã lỗi ABI ở byte 1.
pub const TERM_ERR: u32 = 2;

/// Số cột mặc định của lưới terminal (báo cáo chuột SGR).
pub const GRID_COLS: u16 = 80;
/// Số hàng mặc định.
pub const GRID_ROWS: u16 = 24;
/// Thang tuyệt đối của `virtio-tablet` (QEMU mặc định `ABS_X/ABS_Y ∈ 0..=32767`).
pub const ABS_MAX: i32 = 32_767;
/// Sức chứa bộ đệm byte chờ `term.get` (trước khi `BufferFull`).
pub const QUEUE_BYTES: usize = 256;

// ---------------------------------------------------------------- mã phím không sinh ASCII
// Linux `input-event-codes.h` — **chỉ** các mã driver dịch thành chuỗi escape; bảng ASCII vẫn nằm
// ở `vifast_virtio::input` (một nguồn, `D2-110A`).
/// `KEY_HOME`.
pub const KEY_HOME: u16 = 102;
/// `KEY_UP` (trùng hằng của `vifast-virtio`; khai lại để bảng dưới đọc được cùng một chỗ).
pub const KEY_UP: u16 = vifast_virtio::input::KEY_UP;
/// `KEY_PAGEUP`.
pub const KEY_PAGEUP: u16 = 104;
/// `KEY_LEFT`.
pub const KEY_LEFT: u16 = 105;
/// `KEY_RIGHT`.
pub const KEY_RIGHT: u16 = 106;
/// `KEY_END`.
pub const KEY_END: u16 = 107;
/// `KEY_DOWN`.
pub const KEY_DOWN: u16 = 108;
/// `KEY_PAGEDOWN`.
pub const KEY_PAGEDOWN: u16 = 109;
/// `KEY_INSERT`.
pub const KEY_INSERT: u16 = 110;
/// `KEY_DELETE`.
pub const KEY_DELETE: u16 = 111;
/// `KEY_LEFTCTRL`.
pub const KEY_LEFTCTRL: u16 = 29;
/// `KEY_RIGHTCTRL`.
pub const KEY_RIGHTCTRL: u16 = 97;

/// `true` ⇔ `code` là phím Ctrl (trái **hoặc** phải).
pub const fn is_ctrl(code: u16) -> bool {
    code == KEY_LEFTCTRL || code == KEY_RIGHTCTRL
}

/// Chuỗi escape của phím điều hướng (Linux `input-event-codes.h`), `None` nếu phím không có.
///
/// Đây là **VT100/xterm** — cùng bảng mà `termsrv`/ViTerm giả định; phím không nằm trong bảng
/// (F1, Meta, …) ⇒ `None` (không bịa byte).
pub const fn escape_key(code: u16) -> Option<&'static [u8]> {
    match code {
        KEY_UP => Some(b"\x1b[A"),
        KEY_DOWN => Some(b"\x1b[B"),
        KEY_RIGHT => Some(b"\x1b[C"),
        KEY_LEFT => Some(b"\x1b[D"),
        KEY_HOME => Some(b"\x1b[H"),
        KEY_END => Some(b"\x1b[F"),
        KEY_INSERT => Some(b"\x1b[2~"),
        KEY_DELETE => Some(b"\x1b[3~"),
        KEY_PAGEUP => Some(b"\x1b[5~"),
        KEY_PAGEDOWN => Some(b"\x1b[6~"),
        _ => None,
    }
}

/// `status` của `term.get` khi đã ghi `bytes` byte (24 bit thấp của `u32`).
pub const fn status_ok(bytes: usize) -> u32 {
    TERM_OK | (((bytes as u32) & 0x00FF_FFFF) << 8)
}

/// `status` của `term.get` khi chưa có byte nào.
pub const fn status_end() -> u32 {
    TERM_END
}

/// `status` của `term.get` khi lỗi: `2 | (mã ABI << 8)` (`term.vidl` quy ước).
pub const fn status_err(abi_code: u8) -> u32 {
    TERM_ERR | ((abi_code as u32) << 8)
}

/// `label` 20 bit của `MessageInfo` (`spec/abi.toml [message_info].label_bits = 20`).
pub const fn label_of_info(info: u64) -> u32 {
    (info & 0xF_FFFF) as u32
}

/// `length` 7 bit của `MessageInfo` (`[message_info].length:28..34`) — số **word MR**.
pub const fn length_of_info(info: u64) -> u8 {
    ((info >> 28) & 0x7F) as u8
}

/// MessageInfo + MR của **request** `term.get` (`encode_get` sinh từ `spec/protocols/term.vidl`).
pub fn get_message(len: u32) -> (u64, [u64; 4]) {
    vifast_idl::term::encode_get(len)
}

/// MessageInfo + MR của **reply** `term.get` — `value` = `status | (số byte << 8)`.
pub fn get_reply(status: u32) -> (u64, [u64; 4]) {
    vifast_idl::term::encode_get_reply(status)
}

/// MessageInfo + MR của **request** `ns.register` cho tên [`NAME`] (`bytes16` + `len`).
///
/// `cap_count = 1` (cap `Endpoint` của dịch vụ) — `namesrv` từ chối `register` không cap
/// (`status::INVALID_CAP`), nên chương trình gọi **phải** đưa cap vào send window.
pub fn register_message() -> (u64, [u64; 4]) {
    let mut field = [0u8; NAME_MAX];
    let mut index = 0;
    while index < NAME.len() && index < NAME_MAX {
        field[index] = NAME[index];
        index += 1;
    }
    vifast_idl::ns::encode_register(field, NAME.len() as u32)
}

/// Bộ dịch **sự kiện virtio-input → byte terminal** + đệm byte cho `term.get`.
///
/// Trạng thái nhỏ và tất định (0 cấp phát): Shift/Ctrl/Alt (bàn phím), vị trí con trỏ + nút (chuột),
/// dx/dy/wheel tích luỹ tới `EV_SYN/SYN_REPORT`.
#[derive(Clone, Copy, Debug)]
pub struct TermIn {
    keys: KeyState,
    ctrl: bool,
    /// **`KT-842`** — Alt đang giữ: phím ký tự sinh `ESC` + ký tự (đường `Alt+C`/`Alt+V`/`Alt+E`).
    alt: bool,
    queue: [u8; QUEUE_BYTES],
    head: usize,
    tail: usize,
    len: usize,
    dropped: u32,
    cols: u16,
    rows: u16,
    x: u16,
    y: u16,
    buttons: u8,
    last_buttons: u8,
    dx: i32,
    dy: i32,
    wheel: i32,
    abs_x: Option<u16>,
    abs_y: Option<u16>,
    reports: u32,
}

impl Default for TermIn {
    fn default() -> Self {
        Self::new()
    }
}

impl TermIn {
    /// Bộ dịch trên lưới [`GRID_COLS`]×[`GRID_ROWS`], con trỏ ở giữa.
    pub const fn new() -> Self {
        Self::with_grid(GRID_COLS, GRID_ROWS)
    }

    /// Bộ dịch trên lưới `cols`×`rows` (0 ⇒ 1 — lưới rỗng vô nghĩa, không panic).
    pub const fn with_grid(cols: u16, rows: u16) -> Self {
        let cols = if cols == 0 { 1 } else { cols };
        let rows = if rows == 0 { 1 } else { rows };
        Self {
            keys: KeyState::new(),
            ctrl: false,
            alt: false,
            queue: [0u8; QUEUE_BYTES],
            head: 0,
            tail: 0,
            len: 0,
            dropped: 0,
            cols,
            rows,
            x: cols.div_ceil(2),
            y: rows.div_ceil(2),
            buttons: 0,
            last_buttons: 0,
            dx: 0,
            dy: 0,
            wheel: 0,
            abs_x: None,
            abs_y: None,
            reports: 0,
        }
    }

    /// Số byte đang chờ `get`.
    pub const fn pending(&self) -> usize {
        self.len
    }

    /// Số byte **rơi** vì bộ đệm đầy (người gọi chưa `get`) — evidence, không im lặng.
    pub const fn dropped(&self) -> u32 {
        self.dropped
    }

    /// Số báo cáo chuột đã phát (bằng chứng `SYN_REPORT` có hiệu lực).
    pub const fn reports(&self) -> u32 {
        self.reports
    }

    /// Vị trí con trỏ hiện tại (1-based, trong lưới) — evidence cho ca test chuột.
    pub const fn cursor(&self) -> (u16, u16) {
        (self.x, self.y)
    }

    /// Trạng thái nút chuột (bit 0 trái, 1 giữa, 2 phải).
    pub const fn buttons(&self) -> u8 {
        self.buttons
    }

    /// Đẩy `bytes` vào đệm chờ `get`; trả số byte **thực sự** nhận (phần dư bị đếm `dropped`).
    pub fn push(&mut self, bytes: &[u8]) -> usize {
        let mut accepted = 0;
        for &byte in bytes {
            if self.len == QUEUE_BYTES {
                self.dropped += 1;
                continue;
            }
            self.queue[self.tail] = byte;
            self.tail = (self.tail + 1) % QUEUE_BYTES;
            self.len += 1;
            accepted += 1;
        }
        accepted
    }

    /// Lấy tối đa `max` byte (theo `term.get`) vào `out`; trả **status word** của `term.vidl`:
    /// `END` khi rỗng, `OK | (n << 8)` khi có byte, `ERR` nếu `out` rỗng mà `max > 0`.
    pub fn get(&mut self, max: usize, out: &mut [u8]) -> u32 {
        if self.len == 0 {
            return status_end();
        }
        if out.is_empty() || max == 0 {
            return status_err(5); // `InvalidArgument` (5) — `spec/abi.toml [error]`
        }
        let count = self.len.min(max).min(out.len());
        for slot in out.iter_mut().take(count) {
            *slot = self.queue[self.head];
            self.head = (self.head + 1) % QUEUE_BYTES;
        }
        self.len -= count;
        status_ok(count)
    }

    /// Như [`Self::get`] nhưng trả **luôn** cặp `(status, MessageInfo, MR)` của `term.get` reply —
    /// đóng gói `term.vidl` một lần, không để người gọi tự ghép (`D2-110A`).
    pub fn serve_get(&mut self, len: u32, out: &mut [u8]) -> (u32, u64, [u64; 4]) {
        let max = usize::try_from(len).unwrap_or(usize::MAX);
        let status = self.get(max, out);
        let (info, mr) = get_reply(status);
        (status, info, mr)
    }

    /// Nuốt **một** sự kiện; trả số byte đã đẩy vào đệm (0 nếu sự kiện không sinh byte).
    pub fn feed(&mut self, event: InputEvent) -> usize {
        match event.event_type {
            drv::EV_KEY => self.feed_key(event),
            drv::EV_REL => {
                self.feed_rel(event);
                0
            }
            drv::EV_ABS => {
                self.feed_abs(event);
                0
            }
            drv::EV_SYN => self.flush(),
            _ => 0,
        }
    }

    /// `EV_KEY`: phím ASCII / chuỗi escape / nút chuột / Shift / Ctrl.
    fn feed_key(&mut self, event: InputEvent) -> usize {
        // Nút chuột (BTN_*) — trạng thái, phát báo cáo ở `SYN_REPORT`.
        let bit = match event.code {
            drv::BTN_LEFT => Some(1u8),
            drv::BTN_MIDDLE => Some(2),
            drv::BTN_RIGHT => Some(4),
            _ => None,
        };
        if let Some(bit) = bit {
            if event.value == 0 {
                self.buttons &= !bit;
            } else {
                self.buttons |= bit;
            }
            return 0;
        }
        if is_ctrl(event.code) {
            self.ctrl = event.value != 0;
            return 0;
        }
        if vifast_virtio::input::is_alt(event.code) {
            self.alt = event.value != 0;
            return 0;
        }
        // Shift do `KeyState` của crate thuần giữ (một nguồn với kernel).
        if vifast_virtio::input::is_shift(event.code) {
            let _ = self.keys.feed(event);
            return 0;
        }
        if event.value == 0 {
            return 0;
        }
        // Ctrl + chữ cái ⇒ mã điều khiển ASCII 0x01..0x1a (Ctrl-C = 0x03).
        if self.ctrl {
            if let Some(ascii) = key_to_ascii(event.code, false) {
                if ascii.is_ascii_lowercase() {
                    // **`KT-849`** — Ctrl là **một lần**: sau khi sinh mã điều khiển thì nhả
                    // trạng thái Ctrl. Nếu lô key-up (`ctrl-up`) bị QEMU huỷ vì tràn 8/16 đệm
                    // `virtio-input`, Ctrl không "dính" lại và làm hỏng các phím sau.
                    self.ctrl = false;
                    return self.push(&[ascii - b'a' + 1]);
                }
            }
        }
        // **`KT-842`** — Alt + ký tự in được ⇒ `ESC` + UTF-8 của ký tự (VT100 xterm; `Alt+C`
        // ⇒ `0x1b 'c'` để `termsrv` nhận bằng `ui_key_from_bytes`). Alt+Enter/... không sinh
        // byte (không bịa tổ hợp phím không có mã).
        if self.alt {
            if let Some(ascii) = key_to_ascii(event.code, self.keys.shift()) {
                // **`KT-849`** — Alt là **một lần** (như Ctrl ở trên): mất `alt-up` không làm
                // các ký tự sau thành `ESC+chữ` (đo được dưới tải: "edit-ok" thành các
                // chuỗi escape và Editor không nhận ký tự nào).
                self.alt = false;
                return self.push(&[0x1b, ascii]);
            }
            return 0;
        }
        if let Some(sequence) = escape_key(event.code) {
            return self.push(sequence);
        }
        match key_to_ascii(event.code, self.keys.shift()) {
            Some(ascii) => self.push(&[ascii]),
            None => 0,
        }
    }

    /// `EV_REL`: dx/dy/wheel tích luỹ (áp dụng ở `SYN_REPORT`, đúng một báo cáo một lô).
    fn feed_rel(&mut self, event: InputEvent) {
        let value = event.value as i32; // hai bù: `REL_X = -3` là `0xFFFF_FFFD`
        match event.code {
            drv::REL_X => self.dx = self.dx.saturating_add(value),
            drv::REL_Y => self.dy = self.dy.saturating_add(value),
            drv::REL_WHEEL => self.wheel = self.wheel.saturating_add(value),
            _ => {}
        }
    }

    /// `EV_ABS`: toạ độ tuyệt đối (tablet) — áp dụng ở `SYN_REPORT`, scale tuyến tính về lưới.
    fn feed_abs(&mut self, event: InputEvent) {
        let value = event.value as i32;
        let normalized = value.clamp(0, ABS_MAX) as u32;
        match event.code {
            drv::ABS_X => {
                let x = (normalized * self.cols as u32) / ABS_MAX as u32 + 1;
                self.abs_x = Some(x.min(self.cols as u32) as u16);
            }
            drv::ABS_Y => {
                let y = (normalized * self.rows as u32) / ABS_MAX as u32 + 1;
                self.abs_y = Some(y.min(self.rows as u32) as u16);
            }
            _ => {}
        }
    }

    /// `EV_SYN/SYN_REPORT`: áp dụng dx/dy/ABS rồi phát **một** báo cáo chuột nếu có thay đổi.
    fn flush(&mut self) -> usize {
        // `EV_ABS` (tablet) đặt con trỏ **tuyệt đối**; `EV_REL` cộng dồn từ vị trí hiện tại.
        let abs_moved = self.abs_x.is_some() || self.abs_y.is_some();
        if let Some(x) = self.abs_x.take() {
            self.x = x;
        }
        if let Some(y) = self.abs_y.take() {
            self.y = y;
        }
        let relative = self.dx != 0 || self.dy != 0;
        if relative {
            let x = (self.x as i32 + self.dx).clamp(1, self.cols as i32);
            let y = (self.y as i32 + self.dy).clamp(1, self.rows as i32);
            self.x = x as u16;
            self.y = y as u16;
        }
        let moved = relative || abs_moved;
        let changed = self.buttons ^ self.last_buttons;
        let mut written = 0usize;
        if changed != 0 {
            for (bit, code) in [(1u8, 0u32), (2, 1), (4, 2)] {
                if changed & bit != 0 {
                    let pressed = self.buttons & bit != 0;
                    written += self.report(code, pressed);
                }
            }
            self.last_buttons = self.buttons;
        } else if moved {
            // Báo cáo di chuyển: `b = 32 + (nút đang giữ hoặc 3 = không nút)`.
            let held = match self.buttons & 0b111 {
                1 => 0,
                2 => 1,
                4 => 2,
                _ => 3,
            };
            written += self.report(32 + held, true);
        }
        self.dx = 0;
        self.dy = 0;
        let wheel = self.wheel;
        self.wheel = 0;
        for _ in 0..wheel.abs().min(8) {
            // `64` = lăn lên, `65` = lăn xuống (xterm SGR, wheel chỉ có "nhấn").
            written += self.report(if wheel > 0 { 64 } else { 65 }, true);
        }
        written
    }

    /// Phát **một** báo cáo SGR: `ESC [ < b ; x ; y M|m`. Trả số byte đã đẩy.
    fn report(&mut self, button: u32, press: bool) -> usize {
        let mut buf = [0u8; 24];
        let mut at = 0usize;
        buf[at..at + 3].copy_from_slice(b"\x1b[<");
        at += 3;
        at = put_decimal(&mut buf, at, button);
        buf[at] = b';';
        at += 1;
        at = put_decimal(&mut buf, at, self.x as u32);
        buf[at] = b';';
        at += 1;
        at = put_decimal(&mut buf, at, self.y as u32);
        buf[at] = if press { b'M' } else { b'm' };
        at += 1;
        self.reports += 1;
        self.push(&buf[..at])
    }
}

/// Ghi `value` thập phân vào `buf[at..]`; trả vị trí sau chữ số cuối (không tràn: `24` byte đủ
/// cho `b;x;y` của lưới ≤ 65535).
fn put_decimal(buf: &mut [u8], at: usize, value: u32) -> usize {
    let mut digits = [0u8; 10];
    let mut count = 0usize;
    let mut rest = value;
    loop {
        digits[count] = b'0' + (rest % 10) as u8;
        rest /= 10;
        count += 1;
        if rest == 0 || count == digits.len() {
            break;
        }
    }
    let mut out = at;
    while count > 0 {
        count -= 1;
        if out < buf.len() {
            buf[out] = digits[count];
            out += 1;
        }
    }
    out
}
