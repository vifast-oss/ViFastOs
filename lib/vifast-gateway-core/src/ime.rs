// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-879** — port engine IME (trung lập ngôn ngữ, **không** kéo ViFastKey vào crate này).
//!
//! `InputHub` gọi engine qua [`ImeEngine`]/[`ImeSession`]; KT-880/885 cắm adapter ViFastKey
//! (`vfk-core` + `vi-syllable`, `no_std + alloc`) vào đây. Engine nhận **ký tự** đã ánh xạ từ
//! `KeyCode` sau khi gateway đã quyết định nhánh compose; mọi chỉ số (`start`/`end`) tính bằng
//! `char` (Unicode scalar) — khớp `vfk-core::diff` (KT-878).
//!
//! Đây chỉ là **port + engine mặc định tắt** (`NoEngine`): không có bảng tiếng Việt nào trong
//! gateway-core; test cắm engine giả (`tests/input_ime.rs`).

use alloc::boxed::Box;
use alloc::string::String;

use vifast_ui_proto::{FieldKind, ImeMode};

/// Kết quả một bước engine, đủ cho hợp đồng preedit/commit/replace của protocol.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EngineUpdate {
    /// Preedit hiển thị tạm (text rỗng = xoá preedit). Không vào cây/`seq`/audit.
    Preedit { text: String },
    /// Chốt văn bản (thay preedit đang hiển thị); gateway phát `InputEvent::Commit` một lần.
    Commit { text: String },
    /// Thay khoảng `[start, end)` (chỉ số `char` trong `Surrounding.text`) bằng `text`.
    Replace { start: u32, end: u32, text: String },
    /// Engine không xử lý phím này ⇒ gateway đi nhánh pass-through (key không mất).
    Ignore,
}

/// Ngữ cảnh engine cần cho một phím (surrounding/cursor chỉ có khi field compose đã gửi).
pub struct EngineContext<'a> {
    /// Cửa sổ text quanh con trỏ (đã kiểm biên bởi gateway); `None` nếu target chưa gửi.
    pub surrounding: Option<&'a str>,
    /// Vị trí con trỏ trong `surrounding` (chỉ số `char`).
    pub cursor: u32,
    pub field_kind: FieldKind,
    pub mode: ImeMode,
}

/// Một phiên engine (mỗi client một composer riêng; không dùng chung state giữa các client).
pub trait ImeSession: Send {
    /// Nạp một ký tự in được (ASCII chữ/số sau khi gateway quyết định compose).
    fn push(&mut self, ch: char, ctx: &EngineContext<'_>) -> EngineUpdate;
    /// Xoá phím gốc cuối (Backspace trong preedit).
    fn backspace(&mut self, ctx: &EngineContext<'_>) -> EngineUpdate;
    /// Chốt từ hiện tại (dấu cách/Enter/punctuation); `None` nếu không có gì để chốt.
    fn finish(&mut self) -> Option<String>;
    /// Huỷ composition (Esc, focus mất, tắt IME); xoá state, **không** trả text.
    fn cancel(&mut self);
}

/// Cổng engine: tạo phiên cho một client theo chế độ (`Telex`/`Vni`).
pub trait ImeEngine: Send {
    fn spawn(&self, mode: ImeMode) -> Box<dyn ImeSession>;
    /// Tên chẩn đoán (không vào audit/log nội dung).
    fn name(&self) -> &'static str;
}

/// Phiên rỗng của engine mặc định: không xử lý phím nào ⇒ gateway pass-through.
pub struct NoSession;

impl ImeSession for NoSession {
    fn push(&mut self, _ch: char, _ctx: &EngineContext<'_>) -> EngineUpdate {
        EngineUpdate::Ignore
    }
    fn backspace(&mut self, _ctx: &EngineContext<'_>) -> EngineUpdate {
        EngineUpdate::Ignore
    }
    fn finish(&mut self) -> Option<String> {
        None
    }
    fn cancel(&mut self) {}
}

/// Engine mặc định: chưa cắm ViFastKey ⇒ IME tắt hành vi compose (raw key pass-through).
#[derive(Clone, Copy, Debug, Default)]
pub struct NoEngine;

impl ImeEngine for NoEngine {
    fn spawn(&self, _mode: ImeMode) -> Box<dyn ImeSession> {
        Box::new(NoSession)
    }
    fn name(&self) -> &'static str {
        "off"
    }
}
