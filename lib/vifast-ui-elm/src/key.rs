// SPDX-License-Identifier: MIT OR Apache-2.0
//! Key ngữ nghĩa (`Key`) và cây view keyed (`Elem`).
//!
//! `Key` **không** phải `NodeId`: nó là danh tính ngữ nghĩa do app khai (ví dụ `row-42`,
//! `item-<tên>`). SDK ánh xạ `(parent_id, key)` → `NodeId` cấp phát đơn điệu một lần và giữ ổn
//! định qua các frame; key trùng trong cùng cha là lỗi view (`DiffError::DuplicateKey`).

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use vifast_ui_proto::{state, Role, Value};

/// Danh tính ngữ nghĩa của một node trong view.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Key(String);

impl Key {
    /// Tạo key từ chuỗi/`&str` (không cắt, không chuẩn hoá).
    pub fn new(key: impl Into<String>) -> Self {
        Key(key.into())
    }

    /// Xem nội dung key.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for Key {
    fn from(key: &str) -> Self {
        Key(String::from(key))
    }
}

impl From<String> for Key {
    fn from(key: String) -> Self {
        Key(key)
    }
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Một node trong cây view do app dựng (không chứa `NodeId`/`version` — SDK cấp hai thứ đó).
///
/// Bất biến: key của các con **trong cùng một `Elem`** phải khác nhau; root phải giữ nguyên key
/// qua các frame. Key được phép đổi ở con (node cũ bị `Remove`, node mới nhận `NodeId` mới).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Elem {
    /// Key ngữ nghĩa (duy nhất giữa các con cùng cha).
    pub key: Key,
    /// Vai trò ngữ nghĩa (`vifast_ui_proto::Role`).
    pub role: Role,
    /// Nhãn hiển thị.
    pub label: Option<String>,
    /// Giá trị.
    pub value: Value,
    /// Tên hành động node chấp nhận.
    pub actions: Vec<String>,
    /// Bit trạng thái (`vifast_ui_proto::state::*`); mặc định `ENABLED`.
    pub state: u32,
    /// Các node con, theo đúng thứ tự hiển thị.
    pub children: Vec<Elem>,
}

impl Elem {
    /// Node rỗng với role cho trước (state = `ENABLED`, không label/action/con).
    pub fn new(key: impl Into<Key>, role: Role) -> Self {
        Elem {
            key: key.into(),
            role,
            label: None,
            value: Value::None,
            actions: Vec::new(),
            state: state::ENABLED,
            children: Vec::new(),
        }
    }

    /// Gán nhãn.
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// Gán giá trị.
    pub fn value(mut self, value: Value) -> Self {
        self.value = value;
        self
    }

    /// Thêm một tên hành động.
    pub fn action(mut self, name: impl Into<String>) -> Self {
        self.actions.push(name.into());
        self
    }

    /// Gán toàn bộ danh sách hành động.
    pub fn actions<I, S>(mut self, names: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.actions = names.into_iter().map(Into::into).collect();
        self
    }

    /// Gán bit trạng thái.
    pub fn state(mut self, state: u32) -> Self {
        self.state = state;
        self
    }

    /// Thêm một con (nối cuối danh sách).
    pub fn child(mut self, child: Elem) -> Self {
        self.children.push(child);
        self
    }

    /// Thêm nhiều con (theo thứ tự lặp).
    pub fn children<I: IntoIterator<Item = Elem>>(mut self, children: I) -> Self {
        self.children.extend(children);
        self
    }
}
