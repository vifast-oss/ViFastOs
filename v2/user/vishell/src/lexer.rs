// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-424b`** — lexer của ViScript gọn: tách một dòng thành tối đa [`crate::MAX_WORDS`] word,
//! hiểu `"..."` là **một** word, và báo lỗi **có tên** thay vì cắt âm thầm.
//!
//! Word được giữ dưới dạng **span** `(start, end)` trên dòng gốc: lõi không cấp phát, không sao
//! chép; interpreter thay `$NAME` vào một đệm tĩnh khi chạy. Dấu `"` bao ngoài bị bóc khỏi span
//! (`quoted = true`); ký tự `#` **không** mở chú thích ở đây — parser chỉ coi dòng bắt đầu bằng
//! `#` là chú thích (một `#` giữa dòng là dữ liệu, cùng lựa chọn tối giản đã ghi ở lib.rs).

use crate::error::VsError;
use crate::MAX_WORDS;

/// Một word trên dòng: span byte trong dòng (đã bỏ dấu `"` bao ngoài) + cờ có quote hay không.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Word {
    /// Offset byte bắt đầu (tính trên **dòng** được truyền vào `lex`).
    pub start: u16,
    /// Offset byte kết thúc (không gồm).
    pub end: u16,
    /// `true` ⇔ word được viết trong `"..."` (cho phép dấu cách; `$NAME` vẫn được thay).
    pub quoted: bool,
}

impl Word {
    /// Độ dài byte của word (chưa thay biến).
    pub const fn len(self) -> usize {
        (self.end - self.start) as usize
    }

    /// `true` ⇔ word rỗng (`""`).
    pub const fn is_empty(self) -> bool {
        self.start == self.end
    }
}

/// Tập word của một dòng — mảng tĩnh, `len` ≤ [`crate::MAX_WORDS`].
#[derive(Clone, Copy, Debug)]
pub struct Words {
    words: [Word; MAX_WORDS],
    len: usize,
}

impl Words {
    /// Số word.
    pub const fn len(&self) -> usize {
        self.len
    }

    /// `true` ⇔ dòng rỗng (không có word).
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Word thứ `index` (`None` nếu ngoài trần — caller đã kiểm `len`).
    pub fn get(&self, index: usize) -> Option<Word> {
        if index < self.len {
            Some(self.words[index])
        } else {
            None
        }
    }

    /// Lát cắt tĩnh các word (chỉ `len` phần tử đầu có nghĩa).
    pub fn as_slice(&self) -> &[Word] {
        &self.words[..self.len]
    }

    /// Nội dung byte của word thứ `index` (span trên `line` đã truyền cho [`lex`]).
    pub fn text<'a>(&self, line: &'a [u8], index: usize) -> Option<&'a [u8]> {
        let word = self.get(index)?;
        Some(&line[word.start as usize..word.end as usize])
    }
}

/// Tách `line` thành word. `line_no` chỉ dùng để gắn số dòng vào lỗi.
///
/// Lỗi: `UnterminatedQuote`, `BadQuote` (`"a"b`), `TooManyWords`.
pub fn lex(line: &[u8], line_no: u16) -> Result<Words, VsError> {
    let mut words = [Word {
        start: 0,
        end: 0,
        quoted: false,
    }; MAX_WORDS];
    let mut len = 0usize;
    let mut index = 0usize;
    while index < line.len() {
        // Bỏ dấu cách/tab giữa các word.
        while index < line.len() && (line[index] == b' ' || line[index] == b'\t') {
            index += 1;
        }
        if index >= line.len() {
            break;
        }
        if len == MAX_WORDS {
            return Err(VsError::TooManyWords { line: line_no });
        }
        if line[index] == b'"' {
            // Word có quote: tìm dấu đóng; span **không** gồm hai dấu `"`.
            let start = index + 1;
            let mut end = start;
            loop {
                if end >= line.len() {
                    return Err(VsError::UnterminatedQuote { line: line_no });
                }
                if line[end] == b'"' {
                    break;
                }
                end += 1;
            }
            // Sau dấu đóng chỉ được có khoảng trắng hoặc hết dòng (không hỗ trợ `"a"b`).
            let after = end + 1;
            if after < line.len() && line[after] != b' ' && line[after] != b'\t' {
                return Err(VsError::BadQuote { line: line_no });
            }
            words[len] = Word {
                start: clamp_u16(start),
                end: clamp_u16(end),
                quoted: true,
            };
            len += 1;
            index = after;
        } else {
            let start = index;
            while index < line.len() && line[index] != b' ' && line[index] != b'\t' {
                index += 1;
            }
            words[len] = Word {
                start: clamp_u16(start),
                end: clamp_u16(index),
                quoted: false,
            };
            len += 1;
        }
    }
    Ok(Words { words, len })
}

/// Dòng dài hơn `u16::MAX` không thể xảy ra: parser cắt dòng theo
/// [`crate::MAX_SCRIPT_BYTES`] = 2048 B. Giữ hàm `const`-friendly và fail-closed bằng bão hoà
/// (không panic).
const fn clamp_u16(value: usize) -> u16 {
    if value > u16::MAX as usize {
        u16::MAX
    } else {
        value as u16
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tach_word_thuong_va_quote() {
        let words = lex(b"echo xin chao", 1).expect("lex hop le");
        assert_eq!(words.len(), 3);
        assert_eq!(words.text(b"echo xin chao", 0), Some(&b"echo"[..]));
        assert_eq!(words.text(b"echo xin chao", 2), Some(&b"chao"[..]));
        assert!(!words.get(0).expect("word").quoted);

        let line = br#"write /a.txt "xin chao""#;
        let words = lex(line, 2).expect("lex quote");
        assert_eq!(words.len(), 3);
        assert!(words.get(2).expect("word").quoted);
        assert_eq!(words.text(line, 2), Some(&b"xin chao"[..]));
    }

    #[test]
    fn quote_rong_va_loi_quote() {
        let words = lex(b"echo \"\"", 1).expect("quote rong");
        assert_eq!(words.len(), 2);
        assert_eq!(words.text(b"echo \"\"", 1), Some(&b""[..]));

        assert_eq!(
            lex(b"echo \"abc", 3).unwrap_err(),
            VsError::UnterminatedQuote { line: 3 }
        );
        assert_eq!(
            lex(b"echo \"a\"b", 4).unwrap_err(),
            VsError::BadQuote { line: 4 }
        );
    }

    #[test]
    fn tran_so_word_bi_bat() {
        // MAX_WORDS + 1 word cách nhau một dấu cách.
        let mut line = Vec::new();
        for index in 0..=crate::MAX_WORDS {
            if index > 0 {
                line.push(b' ');
            }
            line.push(b'x');
        }
        assert_eq!(
            lex(&line, 9).unwrap_err(),
            VsError::TooManyWords { line: 9 }
        );
    }
}
