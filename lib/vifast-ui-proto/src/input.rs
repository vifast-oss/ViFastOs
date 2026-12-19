// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-879** — protocol input raw-key/IME (user-space UI protocol, **không** `spec/`).
//!
//! Đặt cạnh `msg.rs` (protocol Semantic UI v1) nhưng tách module để `msg.rs` không phình. Thêm
//! **thẻ mới append-only** (giữ `PROTOCOL_VERSION = 1` và byte cũ):
//! - `Action::Input(InputAction)` — thẻ action `6` (sub-tag: `0` RawKey, `1` Surrounding,
//!   `2` ToggleIme, `3` Blur);
//! - `Event::Input(InputEvent)` — thẻ event `8` (sub-tag: `0` Focus, `1` Blur, `2` Preedit,
//!   `3` PreeditClear, `4` Commit, `5` Replace, `6` PassThrough);
//! - `RejectReason::{NotFocused, Unsupported, InputOverflow, Input(String)}` — thẻ `10..13`.
//!
//! Bất biến:
//! - Raw key mang **mã phím Linux input event code** (`KeyCode`), không phải chuỗi tên phím như
//!   `Action::Key { key: String }` legacy; mã lạ **giữ nguyên**, không đoán.
//! - `modifiers` là bitfield; `phase` gồm `Press`/`Repeat`/`Release` (auto-repeat = `Repeat`).
//! - `InputSessionId` do gateway cấp; client gửi kèm trong RawKey/Surrounding và phải khớp focus.
//! - `FieldKind` do **gateway/tree** quyết (client chỉ đọc trong `InputEvent::Focus`/`Preedit`);
//!   `Password`/`Url`/`Number`/`None` **không compose**.
//! - `Preedit` là sự kiện **không** vào cây/`seq`/audit (`Event::log_seq() == None`); `Event::Input`
//!   không được đưa vào EventLog.
//! - Chỉ số `cursor`/`start`/`end` tính bằng **Unicode scalar (`char`)**, không phải byte
//!   (khớp `vfk-core::diff` — KT-878).

use alloc::string::String;

use crate::codec::{DecodeError, Reader, Writer};
use crate::msg::{NodeId, Role};

/// Độ dài tối đa (byte UTF-8) của cửa sổ `Surrounding` `[TK]` (KT-869 §3/§4: 64 B).
pub const MAX_SURROUNDING_BYTES: usize = 64;
/// Độ dài tối đa (byte UTF-8) của preedit `[TK]`.
pub const MAX_PREEDIT_BYTES: usize = 128;
/// Độ dài tối đa (byte UTF-8) của text Commit/Replace `[TK]`.
pub const MAX_INPUT_TEXT_BYTES: usize = 512;

/// Mã phím ổn định theo **bảng mã Linux input event codes** (cùng nguồn virtio-input).
///
/// Không dùng tên chuỗi/vị trí layout làm định danh; mã lạ được giữ nguyên (`KeyCode(9999)`) —
/// tầng gateway đếm và không đoán thành ký tự.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct KeyCode(pub u16);

impl KeyCode {
    pub const ESC: KeyCode = KeyCode(1);
    pub const DIGIT_1: KeyCode = KeyCode(2);
    pub const DIGIT_2: KeyCode = KeyCode(3);
    pub const DIGIT_3: KeyCode = KeyCode(4);
    pub const DIGIT_4: KeyCode = KeyCode(5);
    pub const DIGIT_5: KeyCode = KeyCode(6);
    pub const DIGIT_6: KeyCode = KeyCode(7);
    pub const DIGIT_7: KeyCode = KeyCode(8);
    pub const DIGIT_8: KeyCode = KeyCode(9);
    pub const DIGIT_9: KeyCode = KeyCode(10);
    pub const DIGIT_0: KeyCode = KeyCode(11);
    pub const MINUS: KeyCode = KeyCode(12);
    pub const EQUAL: KeyCode = KeyCode(13);
    pub const BACKSPACE: KeyCode = KeyCode(14);
    pub const TAB: KeyCode = KeyCode(15);
    pub const Q: KeyCode = KeyCode(16);
    pub const W: KeyCode = KeyCode(17);
    pub const E: KeyCode = KeyCode(18);
    pub const R: KeyCode = KeyCode(19);
    pub const T: KeyCode = KeyCode(20);
    pub const Y: KeyCode = KeyCode(21);
    pub const U: KeyCode = KeyCode(22);
    pub const I: KeyCode = KeyCode(23);
    pub const O: KeyCode = KeyCode(24);
    pub const P: KeyCode = KeyCode(25);
    pub const LEFTBRACE: KeyCode = KeyCode(26);
    pub const RIGHTBRACE: KeyCode = KeyCode(27);
    pub const ENTER: KeyCode = KeyCode(28);
    pub const LEFTCTRL: KeyCode = KeyCode(29);
    pub const A: KeyCode = KeyCode(30);
    pub const S: KeyCode = KeyCode(31);
    pub const D: KeyCode = KeyCode(32);
    pub const F: KeyCode = KeyCode(33);
    pub const G: KeyCode = KeyCode(34);
    pub const H: KeyCode = KeyCode(35);
    pub const J: KeyCode = KeyCode(36);
    pub const K: KeyCode = KeyCode(37);
    pub const L: KeyCode = KeyCode(38);
    pub const SEMICOLON: KeyCode = KeyCode(39);
    pub const APOSTROPHE: KeyCode = KeyCode(40);
    pub const GRAVE: KeyCode = KeyCode(41);
    pub const LEFTSHIFT: KeyCode = KeyCode(42);
    pub const BACKSLASH: KeyCode = KeyCode(43);
    pub const Z: KeyCode = KeyCode(44);
    pub const X: KeyCode = KeyCode(45);
    pub const C: KeyCode = KeyCode(46);
    pub const V: KeyCode = KeyCode(47);
    pub const B: KeyCode = KeyCode(48);
    pub const N: KeyCode = KeyCode(49);
    pub const M: KeyCode = KeyCode(50);
    pub const COMMA: KeyCode = KeyCode(51);
    pub const DOT: KeyCode = KeyCode(52);
    pub const SLASH: KeyCode = KeyCode(53);
    pub const RIGHTSHIFT: KeyCode = KeyCode(54);
    pub const LEFTALT: KeyCode = KeyCode(56);
    pub const SPACE: KeyCode = KeyCode(57);
    pub const CAPSLOCK: KeyCode = KeyCode(58);
    pub const RIGHTCTRL: KeyCode = KeyCode(97);
    pub const RIGHTALT: KeyCode = KeyCode(100);
    pub const HOME: KeyCode = KeyCode(102);
    pub const UP: KeyCode = KeyCode(103);
    pub const PAGEUP: KeyCode = KeyCode(104);
    pub const LEFT: KeyCode = KeyCode(105);
    pub const RIGHT: KeyCode = KeyCode(106);
    pub const END: KeyCode = KeyCode(107);
    pub const DOWN: KeyCode = KeyCode(108);
    pub const PAGEDOWN: KeyCode = KeyCode(109);
    pub const INSERT: KeyCode = KeyCode(110);
    pub const DELETE: KeyCode = KeyCode(111);
    pub const LEFTMETA: KeyCode = KeyCode(125);
    pub const RIGHTMETA: KeyCode = KeyCode(126);

    /// `true` ⇔ phím đổi trạng thái modifier (Shift/Ctrl/Alt/Meta).
    pub const fn is_modifier(self) -> bool {
        self.modifier_bit().is_some()
    }

    /// Bit modifier tương ứng (nếu là phím modifier).
    pub const fn modifier_bit(self) -> Option<Modifiers> {
        match self.0 {
            x if x == Self::LEFTSHIFT.0 || x == Self::RIGHTSHIFT.0 => Some(Modifiers::SHIFT),
            x if x == Self::LEFTCTRL.0 || x == Self::RIGHTCTRL.0 => Some(Modifiers::CTRL),
            x if x == Self::LEFTALT.0 || x == Self::RIGHTALT.0 => Some(Modifiers::ALT),
            x if x == Self::LEFTMETA.0 || x == Self::RIGHTMETA.0 => Some(Modifiers::META),
            _ => None,
        }
    }

    /// Mã phím thuộc bảng đã biết của protocol v0.1 (mã ngoài bảng: giữ nguyên + đếm unknown).
    pub const fn is_known(self) -> bool {
        matches!(
            self.0,
            1..=58 | 97 | 100 | 102..=111 | 125 | 126
        )
    }
}

/// Bit trạng thái modifier. Gateway suy trạng thái từ key press/release của phím modifier (không
/// nhận một action "đặt modifier" tùy ý); raw key vẫn mang snapshot `modifiers` của nguồn phím.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Modifiers(u8);

impl Modifiers {
    pub const NONE: Modifiers = Modifiers(0);
    pub const SHIFT: Modifiers = Modifiers(1);
    pub const CTRL: Modifiers = Modifiers(2);
    pub const ALT: Modifiers = Modifiers(4);
    pub const META: Modifiers = Modifiers(8);
    pub const ALTGR: Modifiers = Modifiers(16);
    pub const ALL: Modifiers = Modifiers(0x1f);

    pub const fn bits(self) -> u8 {
        self.0
    }

    /// `None` nếu có bit ngoài 5 bit đã định nghĩa (decode từ chối, không mask im lặng).
    pub const fn from_bits(bits: u8) -> Option<Modifiers> {
        if bits & !Self::ALL.0 == 0 {
            Some(Modifiers(bits))
        } else {
            None
        }
    }

    pub const fn contains(self, other: Modifiers) -> bool {
        self.0 & other.0 == other.0
    }

    pub const fn union(self, other: Modifiers) -> Modifiers {
        Modifiers(self.0 | other.0)
    }

    pub const fn without(self, other: Modifiers) -> Modifiers {
        Modifiers(self.0 & !other.0)
    }

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }
}

/// Pha của phím: nhấn / tự lặp / nhả. `Release` không bao giờ sinh text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyPhase {
    Press,
    Repeat,
    Release,
}

impl KeyPhase {
    pub const fn code(self) -> u8 {
        match self {
            KeyPhase::Press => 0,
            KeyPhase::Repeat => 1,
            KeyPhase::Release => 2,
        }
    }
    pub const fn from_code(c: u8) -> Option<KeyPhase> {
        match c {
            0 => Some(KeyPhase::Press),
            1 => Some(KeyPhase::Repeat),
            2 => Some(KeyPhase::Release),
            _ => None,
        }
    }
    pub const fn is_release(self) -> bool {
        matches!(self, KeyPhase::Release)
    }
}

/// Loại field cho input/IME. **Gateway/tree quyết** (client chỉ đọc trong event); `Password`,
/// `Url`, `Number`, `None` **không compose**.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldKind {
    None,
    Terminal,
    Editor,
    Text,
    Password,
    Url,
    Number,
}

impl FieldKind {
    pub const fn code(self) -> u8 {
        match self {
            FieldKind::None => 0,
            FieldKind::Terminal => 1,
            FieldKind::Editor => 2,
            FieldKind::Text => 3,
            FieldKind::Password => 4,
            FieldKind::Url => 5,
            FieldKind::Number => 6,
        }
    }
    pub const fn from_code(c: u8) -> Option<FieldKind> {
        match c {
            0 => Some(FieldKind::None),
            1 => Some(FieldKind::Terminal),
            2 => Some(FieldKind::Editor),
            3 => Some(FieldKind::Text),
            4 => Some(FieldKind::Password),
            5 => Some(FieldKind::Url),
            6 => Some(FieldKind::Number),
            _ => None,
        }
    }
    /// Mặc định theo `Role` khi gateway không có metadata ghi đè (`TextField` mặc định `Text`).
    pub const fn from_role(role: Role) -> FieldKind {
        match role {
            Role::Terminal => FieldKind::Terminal,
            Role::TextField => FieldKind::Text,
            _ => FieldKind::None,
        }
    }
    /// Field do IME guest compose (Telex/VNI).
    pub const fn compose(self) -> bool {
        matches!(
            self,
            FieldKind::Terminal | FieldKind::Editor | FieldKind::Text
        )
    }
    /// Field nhận text (kể cả không compose: Password/Url/Number nhận raw key chuyển thẳng).
    pub const fn accepts_text(self) -> bool {
        !matches!(self, FieldKind::None)
    }
    /// Password: không preedit, không echo/audit nội dung.
    pub const fn is_secret(self) -> bool {
        matches!(self, FieldKind::Password)
    }
}

/// Chế độ IME của một client/phiên nhập. `Off` = tắt compose (raw key đi nhánh không-compose).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImeMode {
    Off,
    Telex,
    Vni,
}

impl ImeMode {
    pub const fn code(self) -> u8 {
        match self {
            ImeMode::Off => 0,
            ImeMode::Telex => 1,
            ImeMode::Vni => 2,
        }
    }
    pub const fn from_code(c: u8) -> Option<ImeMode> {
        match c {
            0 => Some(ImeMode::Off),
            1 => Some(ImeMode::Telex),
            2 => Some(ImeMode::Vni),
            _ => None,
        }
    }
    pub const fn enabled(self) -> bool {
        !matches!(self, ImeMode::Off)
    }
}

/// Phiên nhập do gateway cấp khi Focus; raw key/surrounding phải mang đúng session đang focus.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct InputSessionId(pub u32);

/// Một phím thô (client/native/Web → gateway) — **trước** mọi chuyển đổi ASCII.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawKey {
    /// Node đích (field đang focus mà nguồn phím nhắm tới); gateway đối chiếu với focus.
    pub node: NodeId,
    /// Phiên nhập đang focus; lệch ⇒ stale session (`NotFocused`), đếm.
    pub session: InputSessionId,
    pub key: KeyCode,
    /// Snapshot modifier của nguồn phím; gateway vẫn theo dõi press/release của phím modifier.
    pub modifiers: Modifiers,
    pub phase: KeyPhase,
}

/// Cửa sổ text quanh con trỏ của field (target → gateway, phục vụ sửa từ đang gõ).
/// `cursor` tính bằng `char` (Unicode scalar) trong `text`; text ≤ [`MAX_SURROUNDING_BYTES`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Surrounding {
    pub node: NodeId,
    pub session: InputSessionId,
    pub cursor: u32,
    pub text: String,
}

/// Hành động input mới (`Action::Input`). `Action::Key` cũ vẫn là legacy, không dùng ở đây.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InputAction {
    RawKey(RawKey),
    Surrounding(Surrounding),
    ToggleIme { mode: ImeMode },
    Blur,
}

impl InputAction {
    /// RawKey là hành động ghi (cần writer lease vì có thể dẫn tới commit đổi dữ liệu); các hành
    /// động còn lại là phi ghi.
    pub fn is_write(&self) -> bool {
        matches!(self, InputAction::RawKey(_))
    }
    pub fn node(&self) -> Option<NodeId> {
        match self {
            InputAction::RawKey(k) => Some(k.node),
            InputAction::Surrounding(s) => Some(s.node),
            InputAction::ToggleIme { .. } | InputAction::Blur => None,
        }
    }
    /// Tên loại hành động cho audit/summary (không bao giờ chứa nội dung phím/text).
    pub fn name(&self) -> &'static str {
        match self {
            InputAction::RawKey(_) => "input_raw_key",
            InputAction::Surrounding(_) => "input_surrounding",
            InputAction::ToggleIme { .. } => "input_toggle_ime",
            InputAction::Blur => "input_blur",
        }
    }
}

/// Sự kiện input/IME (gateway → renderer/target). Không vào EventLog/`seq`; `Preedit` không vào cây.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InputEvent {
    /// Kết quả Focus: session + field kind do gateway quyết.
    Focus {
        session: InputSessionId,
        node: NodeId,
        field_kind: FieldKind,
    },
    /// Focus của client bị gỡ (blur/focus đổi/node mất/app gỡ).
    Blur {
        session: InputSessionId,
        node: NodeId,
    },
    /// Preedit chỉ cho renderer; `cursor` tính bằng `char`; không ghi cây/seq/audit.
    Preedit {
        session: InputSessionId,
        node: NodeId,
        text: String,
        cursor: u32,
        mode: ImeMode,
    },
    /// Xoá preedit đang hiển thị (commit/replace/huỷ/focus mất/tắt IME).
    PreeditClear {
        session: InputSessionId,
        node: NodeId,
    },
    /// Chèn text đã chốt tại con trỏ field (một lần, atomic); xoá preedit.
    Commit {
        session: InputSessionId,
        node: NodeId,
        text: String,
    },
    /// Thay khoảng `[start, end)` (chỉ số `char` **trong `Surrounding.text`** đã gửi) bằng `text`.
    Replace {
        session: InputSessionId,
        node: NodeId,
        start: u32,
        end: u32,
        text: String,
    },
    /// Nhánh không-compose/điều hướng/escape: key gốc + text ASCII/escape đã chuyển ở **đầu ra**.
    /// Release luôn có `text` rỗng.
    PassThrough {
        session: InputSessionId,
        node: NodeId,
        key: KeyCode,
        modifiers: Modifiers,
        phase: KeyPhase,
        text: String,
    },
}

// ------------------------------------------------------------------ codec (gọi từ msg.rs)

pub(crate) fn write_input_action(w: &mut Writer, a: &InputAction) {
    match a {
        InputAction::RawKey(k) => {
            w.u8(0);
            w.uv(u64::from(k.node));
            w.uv(u64::from(k.session.0));
            w.uv(u64::from(k.key.0));
            w.u8(k.modifiers.bits());
            w.u8(k.phase.code());
        }
        InputAction::Surrounding(s) => {
            w.u8(1);
            w.uv(u64::from(s.node));
            w.uv(u64::from(s.session.0));
            w.uv(u64::from(s.cursor));
            w.str(&s.text);
        }
        InputAction::ToggleIme { mode } => {
            w.u8(2);
            w.u8(mode.code());
        }
        InputAction::Blur => w.u8(3),
    }
}

pub(crate) fn read_input_action(r: &mut Reader<'_>) -> Result<InputAction, DecodeError> {
    Ok(match r.u8()? {
        0 => {
            let node = r.u32v()?;
            let session = InputSessionId(r.u32v()?);
            let key = KeyCode(r.u16v()?);
            let bits = r.u8()?;
            let modifiers = match Modifiers::from_bits(bits) {
                Some(m) => m,
                None => return Err(DecodeError::BadTag(bits)),
            };
            let ph = r.u8()?;
            let phase = match KeyPhase::from_code(ph) {
                Some(p) => p,
                None => return Err(DecodeError::BadTag(ph)),
            };
            InputAction::RawKey(RawKey {
                node,
                session,
                key,
                modifiers,
                phase,
            })
        }
        1 => InputAction::Surrounding(Surrounding {
            node: r.u32v()?,
            session: InputSessionId(r.u32v()?),
            cursor: r.u32v()?,
            text: r.str()?,
        }),
        2 => {
            let c = r.u8()?;
            match ImeMode::from_code(c) {
                Some(mode) => InputAction::ToggleIme { mode },
                None => return Err(DecodeError::BadTag(c)),
            }
        }
        3 => InputAction::Blur,
        t => return Err(DecodeError::BadTag(t)),
    })
}

fn write_session(w: &mut Writer, s: InputSessionId) {
    w.uv(u64::from(s.0));
}

fn read_session(r: &mut Reader<'_>) -> Result<InputSessionId, DecodeError> {
    Ok(InputSessionId(r.u32v()?))
}

pub(crate) fn write_input_event(w: &mut Writer, e: &InputEvent) {
    match e {
        InputEvent::Focus {
            session,
            node,
            field_kind,
        } => {
            w.u8(0);
            write_session(w, *session);
            w.uv(u64::from(*node));
            w.u8(field_kind.code());
        }
        InputEvent::Blur { session, node } => {
            w.u8(1);
            write_session(w, *session);
            w.uv(u64::from(*node));
        }
        InputEvent::Preedit {
            session,
            node,
            text,
            cursor,
            mode,
        } => {
            w.u8(2);
            write_session(w, *session);
            w.uv(u64::from(*node));
            w.str(text);
            w.uv(u64::from(*cursor));
            w.u8(mode.code());
        }
        InputEvent::PreeditClear { session, node } => {
            w.u8(3);
            write_session(w, *session);
            w.uv(u64::from(*node));
        }
        InputEvent::Commit {
            session,
            node,
            text,
        } => {
            w.u8(4);
            write_session(w, *session);
            w.uv(u64::from(*node));
            w.str(text);
        }
        InputEvent::Replace {
            session,
            node,
            start,
            end,
            text,
        } => {
            w.u8(5);
            write_session(w, *session);
            w.uv(u64::from(*node));
            w.uv(u64::from(*start));
            w.uv(u64::from(*end));
            w.str(text);
        }
        InputEvent::PassThrough {
            session,
            node,
            key,
            modifiers,
            phase,
            text,
        } => {
            w.u8(6);
            write_session(w, *session);
            w.uv(u64::from(*node));
            w.uv(u64::from(key.0));
            w.u8(modifiers.bits());
            w.u8(phase.code());
            w.str(text);
        }
    }
}

pub(crate) fn read_input_event(r: &mut Reader<'_>) -> Result<InputEvent, DecodeError> {
    Ok(match r.u8()? {
        0 => {
            let session = read_session(r)?;
            let node = r.u32v()?;
            let c = r.u8()?;
            match FieldKind::from_code(c) {
                Some(field_kind) => InputEvent::Focus {
                    session,
                    node,
                    field_kind,
                },
                None => return Err(DecodeError::BadTag(c)),
            }
        }
        1 => InputEvent::Blur {
            session: read_session(r)?,
            node: r.u32v()?,
        },
        2 => {
            let session = read_session(r)?;
            let node = r.u32v()?;
            let text = r.str()?;
            let cursor = r.u32v()?;
            let c = r.u8()?;
            match ImeMode::from_code(c) {
                Some(mode) => InputEvent::Preedit {
                    session,
                    node,
                    text,
                    cursor,
                    mode,
                },
                None => return Err(DecodeError::BadTag(c)),
            }
        }
        3 => InputEvent::PreeditClear {
            session: read_session(r)?,
            node: r.u32v()?,
        },
        4 => InputEvent::Commit {
            session: read_session(r)?,
            node: r.u32v()?,
            text: r.str()?,
        },
        5 => InputEvent::Replace {
            session: read_session(r)?,
            node: r.u32v()?,
            start: r.u32v()?,
            end: r.u32v()?,
            text: r.str()?,
        },
        6 => {
            let session = read_session(r)?;
            let node = r.u32v()?;
            let key = KeyCode(r.u16v()?);
            let bits = r.u8()?;
            let modifiers = match Modifiers::from_bits(bits) {
                Some(m) => m,
                None => return Err(DecodeError::BadTag(bits)),
            };
            let ph = r.u8()?;
            let phase = match KeyPhase::from_code(ph) {
                Some(p) => p,
                None => return Err(DecodeError::BadTag(ph)),
            };
            InputEvent::PassThrough {
                session,
                node,
                key,
                modifiers,
                phase,
                text: r.str()?,
            }
        }
        t => return Err(DecodeError::BadTag(t)),
    })
}
