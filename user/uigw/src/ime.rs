// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-880`** — IME service cho native Terminal/Editor (bắc cầu `vifast-ui-proto` ↔
//! `vfk-core` + `vi-syllable` vendored). Dùng chung được cho `KT-880b`:
//!
//! * `ViFastKeyEngine` cài `ImeEngine`/`ImeSession` của `vifast-gateway-core` (port KT-879);
//!   gateway có thể `set_ime_engine(Box::new(ViFastKeyEngine))` khi nối TextField/Web.
//! * `ImeService` giữ trạng thái native: mode (Off/Telex/VNI), field kind (gating),
//!   modifier, preedit/commit/replace; **không** chạm cây/`seq`/audit và không log nội dung.
//!
//! # Phím toggle
//! `Alt+I` vòng `Off → Telex → VNI → Off` (không đụng `Alt+P/T/O/R`/pairing hay `Alt+E/C/V/S`).
//!
//! # Gating
//! Chỉ `FieldKind::{Terminal, Editor, Text}` compose; `Password/Url/Number/None` đi thẳng
//! raw key (không preedit/commit, engine không được gọi). Native UI hiện chưa có ô
//! Password/Url/Number — hợp đồng được chứng minh ở tầng service + host test.
//!
//! # Heap
//! Một `Box<dyn ImeSession>` + `Composer` (raw ≤ `MAX_RAW` = 24) cho mỗi lần bật mode; chuỗi
//! preedit/commit cấp theo lời gọi engine và được free-list tái dùng (không giữ lịch sử).

use alloc::boxed::Box;
use alloc::string::String;

use vfk_core::{Composer, InputMethodSpec, ToneStyle, TransformOptions, TELEX, VNI};
use vifast_gateway_core::ime::{EngineContext, EngineUpdate, ImeEngine, ImeSession};
use vifast_gateway_core::MAX_PREEDIT_CHARS;
use vifast_ui_proto::input::MAX_PREEDIT_BYTES;
use vifast_ui_proto::{FieldKind, ImeMode, KeyCode, KeyPhase, Modifiers};

/// Quyết định cho một phím thô: `pass` = đưa tiếp vào đường byte/UI; `toggled` = phím là
/// `Alt+I` vừa đổi mode (caller in marker `ime: mode=…`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImeKey {
    pub pass: bool,
    pub toggled: bool,
}

/// Engine ViFastKey (vendored `vfk-core` `no_std`) cài port IME của gateway-core.
#[derive(Clone, Copy, Debug, Default)]
pub struct ViFastKeyEngine;

impl ImeEngine for ViFastKeyEngine {
    fn spawn(&self, mode: ImeMode) -> Box<dyn ImeSession> {
        Box::new(VfkSession::new(mode))
    }

    fn name(&self) -> &'static str {
        "vifastkey"
    }
}

struct VfkSession {
    mode: ImeMode,
    composer: Option<Composer>,
}

impl VfkSession {
    fn new(mode: ImeMode) -> Self {
        Self {
            mode,
            composer: None,
        }
    }

    fn spec(&self) -> Option<&'static InputMethodSpec> {
        match self.mode {
            ImeMode::Telex => Some(&TELEX),
            ImeMode::Vni => Some(&VNI),
            ImeMode::Off => None,
        }
    }

    fn ensure(&mut self) -> Option<&mut Composer> {
        if self.composer.is_none() {
            let spec = self.spec()?;
            let opts = TransformOptions {
                tone_style: ToneStyle::Old,
                ..Default::default()
            };
            self.composer = Some(Composer::new(spec, opts));
        }
        self.composer.as_mut()
    }
}

impl ImeSession for VfkSession {
    fn push(&mut self, ch: char, ctx: &EngineContext<'_>) -> EngineUpdate {
        // Thứ tự phòng thủ: field không compose hoặc mode lệch ⇒ không gọi engine.
        if self.mode == ImeMode::Off || !ctx.field_kind.compose() || ctx.mode != self.mode {
            return EngineUpdate::Ignore;
        }
        let Some(composer) = self.ensure() else {
            return EngineUpdate::Ignore;
        };
        composer.push(ch);
        EngineUpdate::Preedit {
            text: composer.result(false).text,
        }
    }

    fn backspace(&mut self, ctx: &EngineContext<'_>) -> EngineUpdate {
        if self.mode == ImeMode::Off || !ctx.field_kind.compose() || ctx.mode != self.mode {
            return EngineUpdate::Ignore;
        }
        let Some(composer) = self.composer.as_mut() else {
            return EngineUpdate::Preedit {
                text: String::new(),
            };
        };
        if composer.raw().is_empty() {
            return EngineUpdate::Preedit {
                text: String::new(),
            };
        }
        composer.pop();
        EngineUpdate::Preedit {
            text: composer.result(false).text,
        }
    }

    fn finish(&mut self) -> Option<String> {
        let composer = self.composer.take()?;
        if composer.raw().is_empty() {
            return None;
        }
        Some(composer.result(true).text)
    }

    fn cancel(&mut self) {
        self.composer = None;
    }
}

/// IME service native (dùng lại được cho gateway/TextField ở `KT-880b`).
pub struct ImeService<E: ImeEngine = ViFastKeyEngine> {
    engine: E,
    session: Option<Box<dyn ImeSession>>,
    mode: ImeMode,
    field: FieldKind,
    modifiers: Modifiers,
    preedit: String,
    compose_keys: usize,
    commit: Option<String>,
    replace: Option<(u32, u32, String)>,
    toggles: u32,
    commits: u32,
    replaces: u32,
    cancels: u32,
}

impl<E: ImeEngine> ImeService<E> {
    pub fn new(engine: E) -> Self {
        Self {
            engine,
            session: None,
            mode: ImeMode::Off,
            field: FieldKind::None,
            modifiers: Modifiers::NONE,
            preedit: String::new(),
            compose_keys: 0,
            commit: None,
            replace: None,
            toggles: 0,
            commits: 0,
            replaces: 0,
            cancels: 0,
        }
    }

    pub fn mode(&self) -> ImeMode {
        self.mode
    }

    pub fn field(&self) -> FieldKind {
        self.field
    }

    pub fn preedit(&self) -> &str {
        &self.preedit
    }

    pub fn compose_keys(&self) -> usize {
        self.compose_keys
    }

    pub fn toggles(&self) -> u32 {
        self.toggles
    }

    pub fn commits(&self) -> u32 {
        self.commits
    }

    pub fn replaces(&self) -> u32 {
        self.replaces
    }

    pub fn cancels(&self) -> u32 {
        self.cancels
    }

    pub fn is_composing(&self) -> bool {
        self.compose_keys > 0 || !self.preedit.is_empty()
    }

    /// Đổi field kind; mất field/đổi field ⇒ huỷ preedit (không commit). `true` ⇔ có đổi.
    pub fn set_field(&mut self, kind: FieldKind) -> bool {
        if kind == self.field {
            return false;
        }
        self.cancel();
        self.field = kind;
        true
    }

    /// Đặt mode; đổi mode ⇒ huỷ preedit và tạo/huỷ phiên engine. `true` ⇔ có đổi.
    pub fn set_mode(&mut self, mode: ImeMode) -> bool {
        if mode == self.mode {
            return false;
        }
        self.cancel();
        self.mode = mode;
        self.session = if mode.enabled() {
            Some(self.engine.spawn(mode))
        } else {
            None
        };
        true
    }

    /// `Alt+I`: `Off → Telex → VNI → Off`; trả mode mới.
    pub fn toggle(&mut self) -> ImeMode {
        let next = match self.mode {
            ImeMode::Off => ImeMode::Telex,
            ImeMode::Telex => ImeMode::Vni,
            ImeMode::Vni => ImeMode::Off,
        };
        let _ = self.set_mode(next);
        self.toggles += 1;
        next
    }

    /// Huỷ preedit (mất focus/cửa sổ/đóng Editor/tắt toggle); không commit. `true` ⇔ có gì đó.
    pub fn cancel(&mut self) -> bool {
        let had = self.is_composing();
        if let Some(session) = self.session.as_mut() {
            session.cancel();
        }
        self.preedit.clear();
        self.compose_keys = 0;
        if had {
            self.cancels += 1;
        }
        had
    }

    /// Lấy commit đã sinh (một lần; không giữ lịch sử).
    pub fn take_commit(&mut self) -> Option<String> {
        self.commit.take()
    }

    /// Lấy `Replace(start,end,text)` engine đã sinh (char, tương đối surrounding).
    pub fn take_replace(&mut self) -> Option<(u32, u32, String)> {
        self.replace.take()
    }

    fn update_modifier(&mut self, code: KeyCode, down: bool) -> bool {
        let bit = if code == KeyCode::LEFTSHIFT || code == KeyCode::RIGHTSHIFT {
            Modifiers::SHIFT
        } else if code == KeyCode::LEFTCTRL || code == KeyCode::RIGHTCTRL {
            Modifiers::CTRL
        } else if code == KeyCode::LEFTALT || code == KeyCode::RIGHTALT {
            Modifiers::ALT
        } else if code == KeyCode::LEFTMETA || code == KeyCode::RIGHTMETA {
            Modifiers::META
        } else {
            return false;
        };
        self.modifiers = if down {
            self.modifiers.union(bit)
        } else {
            self.modifiers.without(bit)
        };
        true
    }

    fn set_preedit(&mut self, mut text: String) {
        if text.len() > MAX_PREEDIT_BYTES {
            let mut n = MAX_PREEDIT_BYTES;
            while n > 0 && !text.is_char_boundary(n) {
                n -= 1;
            }
            text.truncate(n);
        }
        self.preedit = text;
    }

    fn apply_update(&mut self, update: EngineUpdate) -> bool {
        match update {
            EngineUpdate::Preedit { text } => {
                self.set_preedit(text);
                true
            }
            EngineUpdate::Commit { text } => {
                self.preedit.clear();
                self.compose_keys = 0;
                self.commit = Some(text);
                self.commits += 1;
                true
            }
            EngineUpdate::Replace { start, end, text } => {
                self.preedit.clear();
                self.compose_keys = 0;
                self.replace = Some((start, end, text));
                self.replaces += 1;
                true
            }
            EngineUpdate::Ignore => false,
        }
    }

    /// Chốt từ đang gõ (nếu có phím thô): `finish` của phiên engine → `commit`.
    fn finish(&mut self) {
        if self.compose_keys == 0 {
            self.preedit.clear();
            return;
        }
        if let Some(session) = self.session.as_mut() {
            if let Some(text) = session.finish() {
                self.commit = Some(text);
                self.commits += 1;
            }
        }
        self.preedit.clear();
        self.compose_keys = 0;
    }

    fn shift(&self) -> bool {
        self.modifiers.contains(Modifiers::SHIFT)
    }

    fn compose_char(&self, code: KeyCode) -> Option<char> {
        if let Some(ch) = letter_for(code) {
            return Some(if self.shift() {
                ch.to_ascii_uppercase()
            } else {
                ch
            });
        }
        // VNI: 1..9 là dấu; Telex: số là ranh giới từ (chốt + pass).
        if self.mode == ImeMode::Vni && !self.shift() {
            if let Some(digit) = digit_for(code) {
                if digit != '0' {
                    return Some(digit);
                }
            }
        }
        None
    }

    /// Xử lý một phím thô (`phase` Release chỉ cập nhật modifier và pass).
    pub fn on_key(&mut self, code: KeyCode, phase: KeyPhase) -> ImeKey {
        let down = !phase.is_release();
        if self.update_modifier(code, down) {
            if down
                && (self.modifiers.contains(Modifiers::CTRL)
                    || self.modifiers.contains(Modifiers::ALT)
                    || self.modifiers.contains(Modifiers::META))
                && self.is_composing()
            {
                self.cancel();
            }
            return ImeKey {
                pass: true,
                toggled: false,
            };
        }
        if !down {
            return ImeKey {
                pass: true,
                toggled: false,
            };
        }
        // `Alt+I` — toggle (chỉ lần nhấn thật, không tự lặp).
        if self.modifiers.contains(Modifiers::ALT) && code == KeyCode::I && phase == KeyPhase::Press
        {
            let _ = self.toggle();
            return ImeKey {
                pass: false,
                toggled: true,
            };
        }
        // Ctrl/Alt/Meta: huỷ preedit, để phím tắt đi tiếp.
        if self.modifiers.contains(Modifiers::CTRL)
            || self.modifiers.contains(Modifiers::ALT)
            || self.modifiers.contains(Modifiers::META)
        {
            let _ = self.cancel();
            return ImeKey {
                pass: true,
                toggled: false,
            };
        }
        if self.mode == ImeMode::Off || !self.field.compose() {
            let _ = self.cancel();
            return ImeKey {
                pass: true,
                toggled: false,
            };
        }
        // Esc: huỷ preedit + pass cho UI.
        if code == KeyCode::ESC {
            let _ = self.cancel();
            return ImeKey {
                pass: true,
                toggled: false,
            };
        }
        // Tab = đổi cửa sổ native ⇒ huỷ preedit (mất focus) rồi pass Tab.
        if code == KeyCode::TAB {
            let _ = self.cancel();
            return ImeKey {
                pass: true,
                toggled: false,
            };
        }
        // Enter/chốt dòng: chốt preedit, phím đi tiếp.
        if code == KeyCode::ENTER {
            self.finish();
            return ImeKey {
                pass: true,
                toggled: false,
            };
        }
        // Backspace trong preedit: xoá phím thô cuối; hết preedit thì pass.
        if code == KeyCode::BACKSPACE {
            if self.compose_keys == 0 {
                return ImeKey {
                    pass: true,
                    toggled: false,
                };
            }
            let ctx = EngineContext {
                surrounding: None,
                cursor: 0,
                field_kind: self.field,
                mode: self.mode,
            };
            let commits_before = self.commits;
            let replaces_before = self.replaces;
            if let Some(session) = self.session.as_mut() {
                let update = session.backspace(&ctx);
                let _ = self.apply_update(update);
            }
            if self.commits == commits_before && self.replaces == replaces_before {
                self.compose_keys = self.compose_keys.saturating_sub(1);
            }
            if self.compose_keys == 0 {
                self.preedit.clear();
            }
            return ImeKey {
                pass: false,
                toggled: false,
            };
        }
        // Điều hướng/Delete/Insert/Home/End...: chốt preedit (KT-879) rồi pass.
        if is_navigation_or_delete(code) {
            self.finish();
            return ImeKey {
                pass: true,
                toggled: false,
            };
        }
        if let Some(ch) = self.compose_char(code) {
            // Biên 24 phím thô: tự chốt từ trước rồi nạp phím mới (không mất phím).
            if self.compose_keys >= MAX_PREEDIT_CHARS {
                self.finish();
                if self.session.is_none() {
                    self.session = Some(self.engine.spawn(self.mode));
                }
            }
            if self.session.is_none() {
                self.session = Some(self.engine.spawn(self.mode));
            }
            let ctx = EngineContext {
                surrounding: None,
                cursor: 0,
                field_kind: self.field,
                mode: self.mode,
            };
            let update = match self.session.as_mut() {
                Some(session) => session.push(ch, &ctx),
                None => EngineUpdate::Ignore,
            };
            let commits_before = self.commits;
            let replaces_before = self.replaces;
            let composed = self.apply_update(update);
            if composed {
                // Chỉ `Preedit` mới cộng thêm phím thô; `Commit`/`Replace` đã đặt lại 0.
                if self.commits == commits_before && self.replaces == replaces_before {
                    self.compose_keys += 1;
                }
                return ImeKey {
                    pass: false,
                    toggled: false,
                };
            }
            return ImeKey {
                pass: true,
                toggled: false,
            };
        }
        // Dấu câu / số Telex / phím khác: nếu là ranh giới từ thì chốt rồi pass.
        if is_boundary(code) {
            self.finish();
        }
        ImeKey {
            pass: true,
            toggled: false,
        }
    }
}

fn letter_for(code: KeyCode) -> Option<char> {
    const LETTERS: [(KeyCode, char); 26] = [
        (KeyCode::Q, 'q'),
        (KeyCode::W, 'w'),
        (KeyCode::E, 'e'),
        (KeyCode::R, 'r'),
        (KeyCode::T, 't'),
        (KeyCode::Y, 'y'),
        (KeyCode::U, 'u'),
        (KeyCode::I, 'i'),
        (KeyCode::O, 'o'),
        (KeyCode::P, 'p'),
        (KeyCode::A, 'a'),
        (KeyCode::S, 's'),
        (KeyCode::D, 'd'),
        (KeyCode::F, 'f'),
        (KeyCode::G, 'g'),
        (KeyCode::H, 'h'),
        (KeyCode::J, 'j'),
        (KeyCode::K, 'k'),
        (KeyCode::L, 'l'),
        (KeyCode::Z, 'z'),
        (KeyCode::X, 'x'),
        (KeyCode::C, 'c'),
        (KeyCode::V, 'v'),
        (KeyCode::B, 'b'),
        (KeyCode::N, 'n'),
        (KeyCode::M, 'm'),
    ];
    for (key, ch) in LETTERS {
        if code == key {
            return Some(ch);
        }
    }
    None
}

fn digit_for(code: KeyCode) -> Option<char> {
    const DIGITS: [(KeyCode, char); 10] = [
        (KeyCode::DIGIT_1, '1'),
        (KeyCode::DIGIT_2, '2'),
        (KeyCode::DIGIT_3, '3'),
        (KeyCode::DIGIT_4, '4'),
        (KeyCode::DIGIT_5, '5'),
        (KeyCode::DIGIT_6, '6'),
        (KeyCode::DIGIT_7, '7'),
        (KeyCode::DIGIT_8, '8'),
        (KeyCode::DIGIT_9, '9'),
        (KeyCode::DIGIT_0, '0'),
    ];
    for (key, ch) in DIGITS {
        if code == key {
            return Some(ch);
        }
    }
    None
}

fn is_navigation_or_delete(code: KeyCode) -> bool {
    code == KeyCode::UP
        || code == KeyCode::DOWN
        || code == KeyCode::LEFT
        || code == KeyCode::RIGHT
        || code == KeyCode::HOME
        || code == KeyCode::END
        || code == KeyCode::PAGEUP
        || code == KeyCode::PAGEDOWN
        || code == KeyCode::DELETE
        || code == KeyCode::INSERT
}

fn is_boundary(code: KeyCode) -> bool {
    code == KeyCode::SPACE
        || code == KeyCode::MINUS
        || code == KeyCode::EQUAL
        || code == KeyCode::LEFTBRACE
        || code == KeyCode::RIGHTBRACE
        || code == KeyCode::SEMICOLON
        || code == KeyCode::APOSTROPHE
        || code == KeyCode::GRAVE
        || code == KeyCode::BACKSLASH
        || code == KeyCode::COMMA
        || code == KeyCode::DOT
        || code == KeyCode::SLASH
        || digit_for(code).is_some()
}
