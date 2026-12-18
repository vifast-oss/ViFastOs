// SPDX-License-Identifier: MIT OR Apache-2.0
//! Khung COBS cho kênh byte không có ranh giới thông điệp (UART/virtio-console, G1).
//!
//! Mỗi khung = COBS(payload) + byte `0x00`. Ưu điểm: đồng bộ lại sau byte rác/mất byte chỉ cần chờ
//! `0x00` kế tiếp; log console thường (không chứa `0x00`) có thể đi cùng kênh mà không phá khung.

use alloc::vec::Vec;

/// Kích thước payload tối đa một khung `[TK]`.
pub const MAX_FRAME: usize = 256 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameError {
    /// Khung chứa byte `0x00` ở giữa hoặc mã nhóm trỏ quá cuối.
    Corrupt,
    /// Khung dài quá `MAX_FRAME`.
    TooLong,
}

/// Mã hoá COBS + byte kết thúc `0x00`.
pub fn encode(payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(payload.len() + payload.len() / 254 + 2);
    encode_into(payload, &mut out);
    out
}

/// **KT-831** — nối khung COBS + byte kết thúc vào cuối `out` (tái dùng bộ đệm, không cấp
/// phát trung gian). Byte sinh ra khớp từng byte với [`encode`].
pub fn encode_into(payload: &[u8], out: &mut Vec<u8>) {
    let mut code_pos = out.len();
    out.push(0);
    let mut code: u8 = 1;
    for &b in payload {
        if b == 0 {
            out[code_pos] = code;
            code_pos = out.len();
            out.push(0);
            code = 1;
        } else {
            out.push(b);
            code += 1;
            if code == 0xff {
                out[code_pos] = code;
                code_pos = out.len();
                out.push(0);
                code = 1;
            }
        }
    }
    out[code_pos] = code;
    out.push(0);
}

/// Giải mã một khung (không gồm byte `0x00` kết thúc).
pub fn decode(frame: &[u8]) -> Result<Vec<u8>, FrameError> {
    let mut out = Vec::with_capacity(frame.len().min(MAX_FRAME + MAX_FRAME / 254 + 2));
    decode_into(frame, &mut out)?;
    Ok(out)
}

/// **`KT-841b`** — như [`decode`] nhưng giải vào `out` **sẵn có** (`out.clear()` rồi nối byte;
/// tái dùng capacity, 0 cấp phát cho mỗi khung trên đường nóng guest).
pub fn decode_into(frame: &[u8], out: &mut Vec<u8>) -> Result<(), FrameError> {
    if frame.len() > MAX_FRAME + MAX_FRAME / 254 + 2 {
        return Err(FrameError::TooLong);
    }
    out.clear();
    let mut i = 0;
    while i < frame.len() {
        let code = frame[i] as usize;
        if code == 0 {
            return Err(FrameError::Corrupt);
        }
        let end = i + code;
        if end > frame.len() {
            return Err(FrameError::Corrupt);
        }
        for &b in &frame[i + 1..end] {
            if b == 0 {
                return Err(FrameError::Corrupt);
            }
            out.push(b);
        }
        i = end;
        if code != 0xff && i < frame.len() {
            out.push(0);
        }
    }
    if out.len() > MAX_FRAME {
        out.clear();
        return Err(FrameError::TooLong);
    }
    Ok(())
}

/// **`KT-841b`** — giải COBS **tại chỗ** trên `buf` (độ dài kết quả ≤ độ dài khung ⇒ ghi đè
/// an toàn vì chỉ số ghi luôn ≤ chỉ số đọc); rút `buf` về payload. Không cấp phát, không cần
/// bộ đệm thứ hai trên bump heap 64 KiB.
pub fn decode_in_place(buf: &mut Vec<u8>) -> Result<(), FrameError> {
    let len = buf.len();
    if len > MAX_FRAME + MAX_FRAME / 254 + 2 {
        buf.clear();
        return Err(FrameError::TooLong);
    }
    let mut out_len = 0usize;
    let mut i = 0usize;
    while i < len {
        let code = buf[i] as usize;
        if code == 0 {
            buf.clear();
            return Err(FrameError::Corrupt);
        }
        let end = i + code;
        if end > len {
            buf.clear();
            return Err(FrameError::Corrupt);
        }
        let mut j = i + 1;
        while j < end {
            let b = buf[j];
            if b == 0 {
                buf.clear();
                return Err(FrameError::Corrupt);
            }
            buf[out_len] = b;
            out_len += 1;
            j += 1;
        }
        i = end;
        if code != 0xff && i < len {
            buf[out_len] = 0;
            out_len += 1;
        }
    }
    if out_len > MAX_FRAME {
        buf.clear();
        return Err(FrameError::TooLong);
    }
    buf.truncate(out_len);
    Ok(())
}

/// Bộ tách khung từ luồng byte: nạp dần, lấy ra từng khung đã giải mã.
#[derive(Default)]
pub struct Deframer {
    buf: Vec<u8>,
    overflow: bool,
}

impl Deframer {
    pub fn new() -> Self {
        Self::default()
    }

    /// Nạp byte; gọi `f` cho mỗi khung hoàn chỉnh (kể cả khung hỏng: `Err`).
    pub fn push(&mut self, bytes: &[u8], mut f: impl FnMut(Result<Vec<u8>, FrameError>)) {
        for &b in bytes {
            if b == 0 {
                if self.overflow {
                    f(Err(FrameError::TooLong));
                } else if !self.buf.is_empty() {
                    f(decode(&self.buf));
                }
                self.buf.clear();
                self.overflow = false;
            } else if self.buf.len() < MAX_FRAME + MAX_FRAME / 254 + 2 {
                self.buf.push(b);
            } else {
                self.overflow = true;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    fn rt(p: &[u8]) {
        let e = encode(p);
        assert_eq!(*e.last().unwrap(), 0);
        assert!(!e[..e.len() - 1].contains(&0));
        assert_eq!(decode(&e[..e.len() - 1]).unwrap(), p);
    }

    #[test]
    fn round_trip_edges() {
        rt(&[]);
        rt(&[0]);
        rt(&[0, 0]);
        rt(&[1, 2, 0, 3]);
        rt(&[7u8; 253]);
        rt(&[7u8; 254]);
        rt(&[7u8; 255]);
        rt(&[7u8; 1000]);
        let mut v = vec![0u8; 600];
        for (i, b) in v.iter_mut().enumerate() {
            *b = (i % 7) as u8;
        }
        rt(&v);
    }

    #[test]
    fn deframer_resyncs_after_garbage() {
        let mut stream = b"log line without nul\n".to_vec();
        stream.push(0); // kết thúc rác ⇒ một khung hỏng hoặc dữ liệu vô nghĩa
        stream.extend(encode(b"hello"));
        stream.extend(encode(&[0, 1, 0]));
        let mut d = Deframer::new();
        let mut ok = alloc::vec::Vec::new();
        d.push(&stream, |r| {
            if let Ok(p) = r {
                ok.push(p);
            }
        });
        assert_eq!(ok.last().unwrap(), &vec![0u8, 1, 0]);
        assert!(ok.contains(&b"hello".to_vec()));
    }

    #[test]
    fn corrupt_rejected() {
        assert_eq!(decode(&[5, 1]), Err(FrameError::Corrupt));
        assert_eq!(decode(&[0]), Err(FrameError::Corrupt));
    }
}
