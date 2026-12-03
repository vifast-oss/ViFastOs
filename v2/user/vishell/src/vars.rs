// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-424b`** — bảng biến **tĩnh** của ViScript gọn: `MAX_VARS` ô, mỗi ô tên ≤ 16 B, giá trị
//! ≤ 48 B. Không cấp phát, không `HashMap` (crate lõi không `extern crate alloc`).
//!
//! Quy ước: tên `[A-Za-z_][A-Za-z0-9_]*`; `set` lên tên đã có **thay** giá trị (không tạo ô
//! mới); hết ô ⇒ [`VsError::TooManyVariables`] fail-closed. Giá trị là **byte**, không đòi UTF-8
//! (kịch bản có thể ghi chuỗi ASCII bất kỳ lên FS).

use crate::error::VsError;
use crate::{MAX_VARS, MAX_VAR_NAME, MAX_VAR_VALUE};

/// Một biến: tên + giá trị trong hai mảng tĩnh.
#[derive(Clone, Copy)]
struct Var {
    name: [u8; MAX_VAR_NAME],
    name_len: u8,
    value: [u8; MAX_VAR_VALUE],
    value_len: u8,
}

impl Var {
    const EMPTY: Self = Self {
        name: [0; MAX_VAR_NAME],
        name_len: 0,
        value: [0; MAX_VAR_VALUE],
        value_len: 0,
    };
}

/// Bảng biến — `const fn new()` để đặt trong `.bss`/static của probe nếu cần.
#[derive(Clone, Copy)]
pub struct Vars {
    entries: [Var; MAX_VARS],
    len: u8,
}

impl Vars {
    /// Bảng rỗng.
    pub const fn new() -> Self {
        Self {
            entries: [Var::EMPTY; MAX_VARS],
            len: 0,
        }
    }

    /// Số biến đã đặt.
    pub const fn len(&self) -> usize {
        self.len as usize
    }

    /// `true` ⇔ chưa có biến nào.
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Tên có hợp lệ không: chữ cái/`_` đầu, sau đó chữ/số/`_`, độ dài `1..=MAX_VAR_NAME`.
    pub fn valid_name(name: &[u8]) -> bool {
        if name.is_empty() || name.len() > MAX_VAR_NAME {
            return false;
        }
        let first = name[0];
        if !(first.is_ascii_alphabetic() || first == b'_') {
            return false;
        }
        let mut index = 1usize;
        while index < name.len() {
            let byte = name[index];
            if !(byte.is_ascii_alphanumeric() || byte == b'_') {
                return false;
            }
            index += 1;
        }
        true
    }

    /// Đọc giá trị của `name` (`None` ⇔ chưa đặt).
    pub fn get(&self, name: &[u8]) -> Option<&[u8]> {
        let mut index = 0usize;
        while index < self.len as usize {
            let entry = &self.entries[index];
            if entry.name_len as usize == name.len() && &entry.name[..name.len()] == name {
                return Some(&entry.value[..entry.value_len as usize]);
            }
            index += 1;
        }
        None
    }

    /// Gán `name = value`. Tên đã có ⇒ thay; chưa có ⇒ thêm nếu còn ô.
    ///
    /// Lỗi: `BadVariableName`, `TooManyVariables`, `ValueTooLong`.
    pub fn set(&mut self, name: &[u8], value: &[u8], line: u16) -> Result<(), VsError> {
        if !Self::valid_name(name) {
            return Err(VsError::BadVariableName { line });
        }
        if value.len() > MAX_VAR_VALUE {
            return Err(VsError::ValueTooLong { line });
        }
        // 1) Tìm ô đã có.
        let mut slot = None;
        let mut index = 0usize;
        while index < self.len as usize {
            let entry = &self.entries[index];
            if entry.name_len as usize == name.len() && &entry.name[..name.len()] == name {
                slot = Some(index);
                break;
            }
            index += 1;
        }
        let index = match slot {
            Some(existing) => existing,
            None => {
                if self.len as usize == MAX_VARS {
                    return Err(VsError::TooManyVariables { line });
                }
                let fresh = self.len as usize;
                self.len = self.len.saturating_add(1);
                fresh
            }
        };
        let entry = &mut self.entries[index];
        entry.name = [0; MAX_VAR_NAME];
        entry.name[..name.len()].copy_from_slice(name);
        entry.name_len = name.len() as u8;
        entry.value = [0; MAX_VAR_VALUE];
        entry.value[..value.len()].copy_from_slice(value);
        entry.value_len = value.len() as u8;
        Ok(())
    }
}

impl Default for Vars {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dat_doc_va_thay_bien() {
        let mut vars = Vars::new();
        assert!(vars.is_empty());
        vars.set(b"x", b"1", 1).expect("dat x");
        assert_eq!(vars.get(b"x"), Some(&b"1"[..]));
        vars.set(b"x", b"hai hai", 2).expect("thay x");
        assert_eq!(vars.get(b"x"), Some(&b"hai hai"[..]));
        assert_eq!(vars.len(), 1);
        assert_eq!(vars.get(b"y"), None);
    }

    #[test]
    fn ten_khong_hop_le_bi_bat() {
        let mut vars = Vars::new();
        for bad in [
            &b""[..],
            b"1x",
            b"a-b",
            b"a b",
            &[b'x'; MAX_VAR_NAME + 1][..],
        ] {
            assert_eq!(
                vars.set(bad, b"v", 3).unwrap_err(),
                VsError::BadVariableName { line: 3 }
            );
        }
        assert!(Vars::valid_name(b"_x9"));
        assert!(!Vars::valid_name(b"x!"));
    }

    #[test]
    fn tran_so_bien_va_gia_tri_qua_dai() {
        let mut vars = Vars::new();
        for index in 0..MAX_VARS {
            let name = [
                if index < 10 { b'v' } else { b'w' },
                b'0' + (index as u8 % 10),
            ];
            vars.set(&name, b"x", 1).expect("dat bien");
        }
        assert_eq!(
            vars.set(b"z", b"x", 4).unwrap_err(),
            VsError::TooManyVariables { line: 4 }
        );
        let long = [b'q'; MAX_VAR_VALUE + 1];
        assert_eq!(
            vars.set(b"w", &long, 5).unwrap_err(),
            VsError::ValueTooLong { line: 5 }
        );
    }
}
