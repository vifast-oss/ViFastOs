// SPDX-License-Identifier: MIT OR Apache-2.0
//! Codec nhị phân tối giản cho protocol UI (0 phụ thuộc ngoài).
//!
//! Vì sao tự viết thay vì MessagePack/postcard: (1) không thêm crate ngoài allowlist (D2-21),
//! (2) chạy `no_std + alloc` trong service U-mode, (3) decoder JS phía web viết được trong
//! khoảng 100 dòng. Định dạng: số nguyên không dấu = LEB128; số có dấu = zigzag + LEB128;
//! chuỗi/bytes = độ dài LEB128 + nội dung; `Option` = byte 0/1 + giá trị; `Vec` = độ dài + phần tử.
//! Mọi giới hạn kích thước kiểm **trước** khi cấp phát ⇒ input xấu không làm cạn bộ nhớ.

use alloc::string::String;
use alloc::vec::Vec;

/// Độ dài chuỗi tối đa `[TK]` (byte UTF-8).
pub const MAX_STR: usize = 64 * 1024;
/// Số phần tử tối đa của một `Vec` `[TK]`.
pub const MAX_LEN: usize = 65_536;

/// Lỗi giải mã. Không bao giờ panic trên input bất kỳ.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecodeError {
    /// Hết dữ liệu giữa chừng.
    Truncated,
    /// Varint dài quá 10 byte hoặc tràn kiểu đích.
    Overflow,
    /// Thẻ biến thể không hợp lệ (ở vị trí bắt buộc biết).
    BadTag(u8),
    /// Chuỗi không phải UTF-8.
    BadUtf8,
    /// Độ dài vượt `MAX_STR`/`MAX_LEN`.
    TooLong,
    /// Còn byte thừa sau thông điệp.
    Trailing,
    /// Phiên bản protocol không hỗ trợ.
    BadVersion(u16),
}

/// Bộ ghi: nối vào `Vec<u8>`.
#[derive(Default)]
pub struct Writer {
    buf: Vec<u8>,
}

impl Writer {
    pub fn new() -> Self {
        Self { buf: Vec::new() }
    }
    /// **KT-831** — đệm trước theo kích thước ước lượng để tránh chuỗi cấp phát đôi trên
    /// heap nhỏ (bump 64 KiB).
    pub fn with_capacity(cap: usize) -> Self {
        Self {
            buf: Vec::with_capacity(cap),
        }
    }
    pub fn into_bytes(self) -> Vec<u8> {
        self.buf
    }
    /// **KT-831** — ghi tiếp vào đệm `Vec` sẵn có (tái dùng capacity, không cấp phát mới).
    pub fn from_vec(buf: Vec<u8>) -> Self {
        Self { buf }
    }
    pub fn u8(&mut self, v: u8) {
        self.buf.push(v);
    }
    pub fn uv(&mut self, mut v: u64) {
        loop {
            let b = (v & 0x7f) as u8;
            v >>= 7;
            if v == 0 {
                self.buf.push(b);
                return;
            }
            self.buf.push(b | 0x80);
        }
    }
    pub fn iv(&mut self, v: i64) {
        self.uv(((v << 1) ^ (v >> 63)) as u64);
    }
    pub fn bool(&mut self, v: bool) {
        self.u8(u8::from(v));
    }
    pub fn str(&mut self, s: &str) {
        self.uv(s.len() as u64);
        self.buf.extend_from_slice(s.as_bytes());
    }
    /// **`KT-870`** — nối byte thô (khung con có độ dài riêng, vd manifest app bridge).
    pub fn extend(&mut self, bytes: &[u8]) {
        self.buf.extend_from_slice(bytes);
    }
    pub fn opt_str(&mut self, s: &Option<String>) {
        match s {
            None => self.u8(0),
            Some(s) => {
                self.u8(1);
                self.str(s);
            }
        }
    }
    pub fn opt_uv(&mut self, v: Option<u64>) {
        match v {
            None => self.u8(0),
            Some(v) => {
                self.u8(1);
                self.uv(v);
            }
        }
    }
}

/// Bộ đọc trên lát byte.
pub struct Reader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    pub fn new(buf: &'a [u8]) -> Self {
        Self { buf, pos: 0 }
    }
    pub fn finish(&self) -> Result<(), DecodeError> {
        if self.pos == self.buf.len() {
            Ok(())
        } else {
            Err(DecodeError::Trailing)
        }
    }
    pub fn u8(&mut self) -> Result<u8, DecodeError> {
        let b = *self.buf.get(self.pos).ok_or(DecodeError::Truncated)?;
        self.pos += 1;
        Ok(b)
    }
    pub fn uv(&mut self) -> Result<u64, DecodeError> {
        let mut out: u64 = 0;
        for i in 0..10u32 {
            let b = self.u8()?;
            let part = u64::from(b & 0x7f);
            if i == 9 && part > 1 {
                return Err(DecodeError::Overflow);
            }
            out |= part << (7 * i);
            if b & 0x80 == 0 {
                return Ok(out);
            }
        }
        Err(DecodeError::Overflow)
    }
    pub fn u32v(&mut self) -> Result<u32, DecodeError> {
        u32::try_from(self.uv()?).map_err(|_| DecodeError::Overflow)
    }
    pub fn u16v(&mut self) -> Result<u16, DecodeError> {
        u16::try_from(self.uv()?).map_err(|_| DecodeError::Overflow)
    }
    pub fn iv(&mut self) -> Result<i64, DecodeError> {
        let u = self.uv()?;
        Ok(((u >> 1) as i64) ^ -((u & 1) as i64))
    }
    pub fn bool(&mut self) -> Result<bool, DecodeError> {
        match self.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            t => Err(DecodeError::BadTag(t)),
        }
    }
    pub fn vec_len(&mut self) -> Result<usize, DecodeError> {
        let n = self.uv()?;
        if n > MAX_LEN as u64 {
            return Err(DecodeError::TooLong);
        }
        Ok(n as usize)
    }
    pub fn str(&mut self) -> Result<String, DecodeError> {
        let n = self.uv()?;
        if n > MAX_STR as u64 {
            return Err(DecodeError::TooLong);
        }
        let n = n as usize;
        let end = self.pos.checked_add(n).ok_or(DecodeError::Overflow)?;
        let bytes = self.buf.get(self.pos..end).ok_or(DecodeError::Truncated)?;
        self.pos = end;
        core::str::from_utf8(bytes)
            .map(String::from)
            .map_err(|_| DecodeError::BadUtf8)
    }
    pub fn opt_str(&mut self) -> Result<Option<String>, DecodeError> {
        Ok(if self.bool()? {
            Some(self.str()?)
        } else {
            None
        })
    }
    pub fn opt_uv(&mut self) -> Result<Option<u64>, DecodeError> {
        Ok(if self.bool()? { Some(self.uv()?) } else { None })
    }

    /// **`KT-870`** — chuỗi có trần riêng của người gọi (vd manifest app bridge): kiểm độ dài
    /// **trước** khi cấp phát; vượt trần ⇒ `TooLong`.
    pub fn str_bounded(&mut self, max: usize) -> Result<String, DecodeError> {
        let n = self.uv()?;
        if n > max as u64 {
            return Err(DecodeError::TooLong);
        }
        let n = n as usize;
        let end = self.pos.checked_add(n).ok_or(DecodeError::Overflow)?;
        let bytes = self.buf.get(self.pos..end).ok_or(DecodeError::Truncated)?;
        self.pos = end;
        core::str::from_utf8(bytes)
            .map(String::from)
            .map_err(|_| DecodeError::BadUtf8)
    }

    /// **`KT-870`** — độ dài `Vec` có trần riêng (kiểm trước khi cấp phát).
    pub fn vec_len_bounded(&mut self, max: usize) -> Result<usize, DecodeError> {
        let n = self.uv()?;
        if n > max as u64 {
            return Err(DecodeError::TooLong);
        }
        Ok(n as usize)
    }

    /// **`KT-870`** — mượn `n` byte kế tiếp (khung con có trần riêng).
    pub fn take(&mut self, n: usize) -> Result<&'a [u8], DecodeError> {
        let end = self.pos.checked_add(n).ok_or(DecodeError::Overflow)?;
        let bytes = self.buf.get(self.pos..end).ok_or(DecodeError::Truncated)?;
        self.pos = end;
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn varint_round_trip_edges() {
        for v in [0u64, 1, 127, 128, 300, u32::MAX as u64, u64::MAX] {
            let mut w = Writer::new();
            w.uv(v);
            let b = w.into_bytes();
            let mut r = Reader::new(&b);
            assert_eq!(r.uv().unwrap(), v);
            r.finish().unwrap();
        }
        for v in [0i64, -1, 1, i64::MIN, i64::MAX, -300] {
            let mut w = Writer::new();
            w.iv(v);
            let b = w.into_bytes();
            assert_eq!(Reader::new(&b).iv().unwrap(), v);
        }
    }

    #[test]
    fn varint_overflow_rejected() {
        let b = [0xffu8; 11];
        assert_eq!(Reader::new(&b).uv(), Err(DecodeError::Overflow));
        let mut b = [0xffu8; 10];
        b[9] = 0x02;
        assert_eq!(Reader::new(&b).uv(), Err(DecodeError::Overflow));
    }

    #[test]
    fn huge_length_rejected_before_alloc() {
        let mut w = Writer::new();
        w.uv(u64::MAX >> 1);
        let b = w.into_bytes();
        assert_eq!(Reader::new(&b).str(), Err(DecodeError::TooLong));
        assert_eq!(Reader::new(&b).vec_len(), Err(DecodeError::TooLong));
    }

    #[test]
    fn bad_utf8_rejected() {
        let b = [2u8, 0xc3, 0x28];
        assert_eq!(Reader::new(&b).str(), Err(DecodeError::BadUtf8));
    }
}
