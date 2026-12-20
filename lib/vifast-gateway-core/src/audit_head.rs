// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-866b`** — head ngoài/checkpoint: marker serial `audit-head` + trích head (tag pin).
//!
//! Định dạng dòng (đặc tả §4.4, `no_std`, 0 cấp phát, không `unsafe`):
//!
//! ```text
//! # [UIGW] audit-head v=1 tag=<64 hex> seq=<u64> hash=<64 hex> len=<u64>
//! ```
//!
//! - `tag` = 32 B CSPRNG **theo boot** (chỉ TCB guest + serial log; không vào `audit.log`/cây/
//!   Event/HTTP/summary).
//! - `hash` = tail hash 32 B của hash-chain VFAU v1; `len` = offset kết thúc bản ghi bền cuối
//!   (`AuditHead::EMPTY` cho log rỗng: `seq=0`, `hash=GENESIS_HASH`, `len=0`).
//! - [`extract_head`] **pin tag của marker hợp lệ đầu tiên** trong serial log (phát trước khi
//!   WS listener nhận kết nối), sau đó chỉ nhận marker cùng tag và lấy head `seq` cao nhất:
//!   marker giả in qua terminal/serial với tag khác bị bỏ (AUD-18). Không tin marker khác tag.
//! - Dòng cũ `audit-recover`/`audit-durable`/`audit` không đổi; marker head là dòng riêng
//!   (AUD-28), dài tối đa [`HEAD_MARKER_MAX`] = 213 B (vừa `Line` 224 B của `termsrv`).

use crate::audit_store::GENESIS_HASH;

/// Số byte của boot tag (CSPRNG).
pub const TAG_BYTES: usize = 32;
/// Số byte hash chuỗi (SHA-256).
pub const HASH_BYTES: usize = 32;
/// Phiên bản marker head.
pub const HEAD_VERSION: u32 = 1;
/// Tiền tố dòng marker (không gồm `tag=`).
pub const HEAD_MARKER_PREFIX: &[u8] = b"# [UIGW] audit-head v=1 ";
/// Độ dài tối đa của marker đầy đủ (mọi trường `u64` cực đại) — 213 B.
pub const HEAD_MARKER_MAX: usize = 213;

/// Audit head: `(record_seq, record_hash, log_len)` của bản ghi bền cuối.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AuditHead {
    pub seq: u64,
    pub hash: [u8; 32],
    pub len: u64,
}

impl AuditHead {
    /// Head của log rỗng: `seq=0`, `hash=GENESIS_HASH`, `len=0`.
    pub const EMPTY: Self = Self {
        seq: 0,
        hash: GENESIS_HASH,
        len: 0,
    };
}

/// Marker head đã parse: tag boot + head.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HeadMarker {
    pub tag: [u8; 32],
    pub head: AuditHead,
}

fn hex_val(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn decode_hex32(input: &[u8]) -> Option<[u8; 32]> {
    if input.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    for (index, slot) in out.iter_mut().enumerate() {
        let hi = hex_val(*input.get(index * 2)?)?;
        let lo = hex_val(*input.get(index * 2 + 1)?)?;
        *slot = (hi << 4) | lo;
    }
    Some(out)
}

fn push(out: &mut [u8], pos: &mut usize, bytes: &[u8]) -> Option<()> {
    let end = pos.checked_add(bytes.len())?;
    let dst = out.get_mut(*pos..end)?;
    dst.copy_from_slice(bytes);
    *pos = end;
    Some(())
}

fn push_hex32(out: &mut [u8], pos: &mut usize, bytes: &[u8; 32]) -> Option<()> {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut hex = [0u8; 64];
    for (index, byte) in bytes.iter().enumerate() {
        hex[index * 2] = HEX[usize::from(byte >> 4)];
        hex[index * 2 + 1] = HEX[usize::from(byte & 0x0f)];
    }
    push(out, pos, &hex)
}

fn push_u64(out: &mut [u8], pos: &mut usize, mut value: u64) -> Option<()> {
    let mut digits = [0u8; 20];
    let mut count = 0usize;
    loop {
        digits[count] = b'0' + (value % 10) as u8;
        count += 1;
        value /= 10;
        if value == 0 {
            break;
        }
    }
    let mut normal = [0u8; 20];
    for index in 0..count {
        normal[index] = digits[count - 1 - index];
    }
    push(out, pos, &normal[..count])
}

/// Ghi marker head vào `out` (kèm `\n`); trả số byte đã ghi hoặc `None` nếu `out` quá nhỏ.
pub fn write_head_marker(tag: &[u8; 32], head: &AuditHead, out: &mut [u8]) -> Option<usize> {
    let mut pos = 0usize;
    push(out, &mut pos, HEAD_MARKER_PREFIX)?;
    push(out, &mut pos, b"tag=")?;
    push_hex32(out, &mut pos, tag)?;
    push(out, &mut pos, b" seq=")?;
    push_u64(out, &mut pos, head.seq)?;
    push(out, &mut pos, b" hash=")?;
    push_hex32(out, &mut pos, &head.hash)?;
    push(out, &mut pos, b" len=")?;
    push_u64(out, &mut pos, head.len)?;
    push(out, &mut pos, b"\n")?;
    Some(pos)
}

fn take_digits(input: &[u8]) -> Option<(&[u8], &[u8])> {
    let count = input.iter().take_while(|b| b.is_ascii_digit()).count();
    if count == 0 {
        return None;
    }
    Some((input.get(..count)?, input.get(count..)?))
}

fn parse_u64_dec(bytes: &[u8]) -> Option<u64> {
    if bytes.is_empty() {
        return None;
    }
    let mut value = 0u64;
    for &byte in bytes {
        if !byte.is_ascii_digit() {
            return None;
        }
        value = value.checked_mul(10)?.checked_add(u64::from(byte - b'0'))?;
    }
    Some(value)
}

/// Parse một dòng marker head (có/không newline cuối); `None` nếu sai định dạng.
pub fn parse_head_line(line: &[u8]) -> Option<HeadMarker> {
    let mut line = line;
    if line.last() == Some(&b'\n') {
        line = line.get(..line.len() - 1)?;
    }
    if line.last() == Some(&b'\r') {
        line = line.get(..line.len() - 1)?;
    }
    let rest = line.strip_prefix(HEAD_MARKER_PREFIX)?;
    let rest = rest.strip_prefix(b"tag=")?;
    let tag = decode_hex32(rest.get(..64)?)?;
    let rest = rest.get(64..)?;
    let rest = rest.strip_prefix(b" seq=")?;
    let (seq_bytes, rest) = take_digits(rest)?;
    let seq = parse_u64_dec(seq_bytes)?;
    let rest = rest.strip_prefix(b" hash=")?;
    let hash = decode_hex32(rest.get(..64)?)?;
    let rest = rest.get(64..)?;
    let rest = rest.strip_prefix(b" len=")?;
    let (len_bytes, rest) = take_digits(rest)?;
    let len = parse_u64_dec(len_bytes)?;
    if !rest.is_empty() {
        return None;
    }
    Some(HeadMarker {
        tag,
        head: AuditHead { seq, hash, len },
    })
}

/// Trích head từ serial log: pin tag của marker hợp lệ **đầu tiên**, sau đó chỉ nhận marker
/// cùng tag và lấy `seq` cao nhất; marker khác tag (in giả qua terminal/serial) bị bỏ.
pub fn extract_head(serial: &[u8]) -> Option<HeadMarker> {
    let mut tag: Option<[u8; 32]> = None;
    let mut best: Option<HeadMarker> = None;
    for line in serial.split(|&byte| byte == b'\n') {
        let Some(marker) = parse_head_line(line) else {
            continue;
        };
        match tag {
            None => {
                tag = Some(marker.tag);
                best = Some(marker);
            }
            Some(pinned) if pinned == marker.tag => {
                let replace = match best {
                    Some(prev) => marker.head.seq >= prev.head.seq,
                    None => true,
                };
                if replace {
                    best = Some(marker);
                }
            }
            Some(_) => {}
        }
    }
    best
}
