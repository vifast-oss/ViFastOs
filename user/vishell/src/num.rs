// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-424b`** — số học **không cấp phát** cho ViScript gọn: `parse_i64` (chặt: chỉ chữ số,
//! dấu `-` đầu, có kiểm tràn) và `write_i64` (in thập phân vào đệm tĩnh).
//!
//! Không hỗ trợ `+5`, `0x…`, `1_000`: tập con gọn, sai ⇒ `None` ⇒ lỗi `BadNumber` **có tên**
//! (không đoán giá trị).

/// Parse số nguyên thập phân có dấu (`-`). `None` nếu rỗng, sai ký tự hoặc tràn `i64`.
pub fn parse_i64(bytes: &[u8]) -> Option<i64> {
    if bytes.is_empty() {
        return None;
    }
    let negative = bytes[0] == b'-';
    let digits = if negative { &bytes[1..] } else { bytes };
    if digits.is_empty() {
        return None;
    }
    // Cộng dồn **độ lớn** bằng `u64` để nhận được cả `i64::MIN`
    // (`9223372036854775808` = `i64::MAX + 1`), rồi mới áp dấu + kiểm trần.
    let mut magnitude: u64 = 0;
    let mut index = 0usize;
    while index < digits.len() {
        let byte = digits[index];
        if !byte.is_ascii_digit() {
            return None;
        }
        magnitude = magnitude
            .checked_mul(10)?
            .checked_add(u64::from(byte - b'0'))?;
        index += 1;
    }
    if negative {
        if magnitude == (i64::MAX as u64) + 1 {
            Some(i64::MIN)
        } else {
            let value = i64::try_from(magnitude).ok()?;
            Some(-value)
        }
    } else {
        i64::try_from(magnitude).ok()
    }
}

/// In `value` thập phân vào `buf` (đệm ≥ 21 B), trả số byte đã ghi.
pub fn write_i64(value: i64, buf: &mut [u8]) -> usize {
    let negative = value < 0;
    let mut magnitude = if negative {
        value.unsigned_abs()
    } else {
        value as u64
    };
    // Chữ số thuận trong `tmp`, rồi đảo ra `buf`.
    let mut tmp = [0u8; 20];
    let mut digits = 0usize;
    if magnitude == 0 {
        tmp[0] = b'0';
        digits = 1;
    } else {
        while magnitude > 0 {
            tmp[digits] = b'0' + (magnitude % 10) as u8;
            magnitude /= 10;
            digits += 1;
        }
    }
    let mut out = 0usize;
    if negative && out < buf.len() {
        buf[out] = b'-';
        out += 1;
    }
    while digits > 0 {
        digits -= 1;
        if out < buf.len() {
            buf[out] = tmp[digits];
            out += 1;
        } else {
            return out;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_chat_va_tran() {
        assert_eq!(parse_i64(b"0"), Some(0));
        assert_eq!(parse_i64(b"42"), Some(42));
        assert_eq!(parse_i64(b"-7"), Some(-7));
        assert_eq!(parse_i64(b""), None);
        assert_eq!(parse_i64(b"-"), None);
        assert_eq!(parse_i64(b"+5"), None);
        assert_eq!(parse_i64(b"1x"), None);
        assert_eq!(parse_i64(b"9223372036854775808"), None);
        assert_eq!(parse_i64(b"-9223372036854775808"), Some(i64::MIN));
    }

    #[test]
    fn in_lai_parse_duoc() {
        for value in [0i64, 1, -1, 42, -42, i64::MAX, i64::MIN] {
            let mut buf = [0u8; 24];
            let len = write_i64(value, &mut buf);
            assert_eq!(parse_i64(&buf[..len]), Some(value));
        }
    }
}
