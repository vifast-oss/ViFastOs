// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-863`** — helper chuỗi/kích thước thuần của `vifast-uigw-guest`, 0 cấp phát.

use alloc::string::String;

/// Trần text terminal giữ trong cây ngữ nghĩa (byte).
pub(crate) const MAX_TEXT: usize = 256;

/// Chép bytes thành chuỗi ASCII; byte không in được thay bằng dấu cách.
pub(crate) fn slice_to_string(bytes: &[u8]) -> String {
    let mut s = String::new();
    for &b in bytes {
        s.push(if b.is_ascii_graphic() || b == b' ' {
            b as char
        } else {
            ' '
        });
    }
    s
}

/// **`KT-841b`** — ghi `cols`/`rows` dạng thập phân `"<cols>x<rows>"` vào `buf`, trả `&str`
/// (0 cấp phát; dùng cho giá trị nút `Label "size"`).
pub(crate) fn format_size(buf: &mut [u8; 24], cols: u32, rows: u32) -> &str {
    fn put_u32(buf: &mut [u8; 24], mut pos: usize, mut value: u32) -> usize {
        let mut digits = [0u8; 10];
        let mut n = 0usize;
        loop {
            digits[n] = b'0' + (value % 10) as u8;
            n += 1;
            value /= 10;
            if value == 0 {
                break;
            }
        }
        while n > 0 {
            n -= 1;
            buf[pos] = digits[n];
            pos += 1;
        }
        pos
    }
    let mut pos = put_u32(buf, 0, cols);
    buf[pos] = b'x';
    pos += 1;
    let pos = put_u32(buf, pos, rows);
    core::str::from_utf8(&buf[..pos]).unwrap_or("")
}
