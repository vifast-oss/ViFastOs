// SPDX-License-Identifier: MIT OR Apache-2.0
//! Codec bản ghi audit bền (KT-742 B1) — `no_std + alloc`, không `unsafe`, không phụ thuộc mới.
//!
//! Khung append-only, tối đa [`MAX_RECORD`] (512 B) — khớp staging 512 B của `fs_qemu` để một
//! bản ghi ghi được trong **một** `write`:
//!
//! ```text
//! [magic 4 = "VFAU"][ver u8 = 1][flags u8][len u16 LE][record_seq u64 LE][payload len][crc32 u32 LE]
//!  0..4              4            5            6..8          8..16                  16+len..+4
//! ```
//!
//! - `len` là độ dài payload (không tính 16 B header và 4 B CRC); trần an toàn là
//!   `MAX_RECORD - HEADER_LEN - 4 = 492` B.
//! - `crc32` = CRC-32 IEEE (đa thức phản xạ `0xEDB88320`, init/final `0xFFFFFFFF`) phủ
//!   `header[0..16] + payload`, để phía host kiểm độc lập bằng `zlib.crc32`.
//! - `record_seq` là **số thứ tự bền riêng** (không đặt lại qua reboot); khác `AuditEntry.seq`
//!   (seq của `Gateway`, đặt lại mỗi boot và tăng theo sự kiện chứ không theo audit).
//! - `flags`: bit 0 ([`FLAG_SUMMARY_TRUNCATED`]) = `summary` đã bị cắt còn ≤
//!   [`MAX_SUMMARY_BYTES`]; bit 1 ([`FLAG_HASH_CHAIN`], **KT-847**) = payload kết thúc bằng
//!   hash chuỗi 32 B; các bit khác phải bằng 0 (phiên bản 1).
//! - **Hash chuỗi (KT-847)**: mỗi bản ghi mới có `hash = SHA256("vifast-audit-chain-v1" ||
//!   prev_hash[32] || header16 || payload_fields)`, với `prev_hash = GENESIS_HASH` cho bản ghi
//!   đầu; `prev_hash` là hash của bản ghi có hash hợp lệ liền trước. Hash nằm **cuối payload**
//!   (header vẫn 16 B, `len` gồm cả hash). Bản ghi cũ không có bit 1 vẫn đọc được (legacy,
//!   không nối chuỗi); `recover` kiểm hash khi bit 1 bật. Sửa payload/CRC hay xoá bản ghi giữa
//!   làm chuỗi đứt ⇒ `corrupt > 0`; cắt **đuôi** vẫn cần neo head bên ngoài (giới hạn trung thực).
//!
//! Payload nhị phân, không serde, encode **không cấp phát**:
//! `gateway_seq` (varint u64), `tick` (varint u64), `client` (varint u32), `actor` (tag 0 Local /
//! 1 Remote + id / 2 Agent + id / **3 App + id (KT-870, append-only)**; id varint u32), `action_id` (varint u64), `node` (tag 0 None /
//! 1 Some + id; id varint u32), `outcome` (tag + dữ liệu), `summary` (varint len + UTF-8, cắt ≤
//! [`MAX_SUMMARY_BYTES`]). Varint là LEB128 không dấu, tối đa 10 byte cho `u64`.
//!
//! Mã `AuditOutcome::Rejected`: bảng gốc 10 mã của `gateway.rs` (`not_attached`, `unknown_node`,
//! `rate_limited`, `no_write_lease`, `version_mismatch`, `unknown_action`, `forbidden`,
//! `lease_busy`, `confirm_non_local`, `app_err`) + index 10 `"unknown"`; **KT-866** append các
//! mã mới **sau** index 10 (`confirm_expired`, `confirm_cancelled`, `audit_read_only`) — không
//! đổi thứ tự/nghĩa mã cũ; **KT-865** append `pair_denied` (index 14) cho mint bị từ chối
//! (RNG/registry/TTL/audit). Mã lạ vẫn ghi/đọc thành `"unknown"` — không đoán mã gần đúng.
//!
//! Giới hạn trung thực: CRC phát hiện **sửa/cụt cục bộ**; hash-chain phát hiện sửa payload,
//! sửa header/CRC và xoá bản ghi **giữa** chuỗi; cắt bớt **đuôi** vẫn không phát hiện nếu không
//! có head tin cậy bên ngoài. Phía gọi nên in `corrupt`/`torn_tail` khi [`recover`] báo khác 0/`true`.
//!
//! [`recover`] đọc từng khối ≤ 1024 B (mỗi khung ≤ 512 B), kiểm magic/ver/len/CRC, và khi gặp
//! lỗi/thiếu byte thì resync tiến **từng byte** tới magic kế tiếp — không panic với file rỗng,
//! toàn rác hay dữ liệu ngẫu nhiên, và không cấp phát theo `file_len`.

use alloc::string::String;

use vifast_ui_proto::{ActionId, Actor, ClientId, NodeId, Seq};

use crate::policy::{AuditEntry, AuditOutcome};

/// Kích thước tối đa của một bản ghi audit (header + payload + CRC).
pub const MAX_RECORD: usize = 512;
/// Độ dài header cố định: magic (4) + ver (1) + flags (1) + len (2) + record_seq (8).
pub const HEADER_LEN: usize = 16;
/// Trần byte của `summary` sau khi cắt (cắt theo biên ký tự UTF-8).
pub const MAX_SUMMARY_BYTES: usize = 300;
/// Bit 0 trong trường `flags`: `summary` đã bị cắt vì dài hơn [`MAX_SUMMARY_BYTES`].
pub const FLAG_SUMMARY_TRUNCATED: u8 = 0x01;
/// Bit 1 trong trường `flags`: payload kết thúc bằng hash chuỗi 32 B (KT-847).
pub const FLAG_HASH_CHAIN: u8 = 0x02;
/// Hash chuỗi của bản ghi đầu tiên (không có bản ghi trước).
pub const GENESIS_HASH: [u8; 32] = [0u8; 32];
/// Domain separation của hash chuỗi audit (KT-847; `KT-866b` mở công khai cho verifier host).
pub const CHAIN_DOMAIN: &[u8] = b"vifast-audit-chain-v1";
/// Độ dài hash chuỗi gắn cuối payload.
const HASH_LEN: usize = 32;

/// Magic nhận dạng đầu khung.
const MAGIC: [u8; 4] = *b"VFAU";
/// Phiên bản định dạng hiện tại.
const VERSION: u8 = 1;
/// Độ dài CRC-32 cuối khung.
const TRAILER_LEN: usize = 4;
/// Trần payload an toàn.
const MAX_PAYLOAD: usize = MAX_RECORD - HEADER_LEN - TRAILER_LEN;
/// Kích thước khối đọc khi quét file (≤ 1024 B theo thiết kế).
const SCAN_BLOCK: usize = 1024;

const ACTOR_LOCAL: u8 = 0;
const ACTOR_REMOTE: u8 = 1;
const ACTOR_AGENT: u8 = 2;
/// **`KT-870`** — `Actor::App(instance)` (append-only, id varint u32; không phải client).
const ACTOR_APP: u8 = 3;
const NODE_NONE: u8 = 0;
const NODE_SOME: u8 = 1;
const OUTCOME_ALLOWED: u8 = 0;
const OUTCOME_LEASE_GRANTED: u8 = 1;
const OUTCOME_PENDING_CONFIRM: u8 = 2;
const OUTCOME_CONFIRMED: u8 = 3;
const OUTCOME_CONFIRM_DENIED: u8 = 4;
const OUTCOME_REJECTED: u8 = 5;

/// Bảng mã ổn định cho `AuditOutcome::Rejected(&'static str)`: chỉ số mảng = byte ghi xuống đĩa.
/// **KT-866**: chỉ append sau `"unknown"` (index 10 giữ nguyên = `REJECT_UNKNOWN`).
/// **KT-865**: append `pair_denied` (index 14).
const REJECT_CODES: [&str; 38] = [
    "not_attached",
    "unknown_node",
    "rate_limited",
    "no_write_lease",
    "version_mismatch",
    "unknown_action",
    "forbidden",
    "lease_busy",
    "confirm_non_local",
    "app_err",
    "unknown",
    "confirm_expired",
    "confirm_cancelled",
    "audit_read_only",
    "pair_denied",
    // **`KT-870`** — mã app bridge append-only sau index 14 (không đổi nghĩa mã cũ):
    // 19 mã `AppRejectCode::slug()` rồi 4 mã vòng đời/pending.
    "app_bad_version",
    "app_bad_message",
    "app_too_large",
    "app_not_registered",
    "app_already_registered",
    "app_busy",
    "app_bad_manifest",
    "app_quota_too_high",
    "app_out_of_scope",
    "app_forbidden",
    "app_unknown_node",
    "app_version_mismatch",
    "app_quota_nodes",
    "app_quota_bytes",
    "app_rate_limited",
    "app_revoked",
    "app_not_focused",
    "app_unsupported",
    "app_unknown_pending",
    "app_removed",
    "app_timeout",
    "app_rejected",
    "app_action_timeout",
];
/// Mã dành cho `"unknown"` và mọi mã `Rejected` lạ.
const REJECT_UNKNOWN: u8 = 10;

/// Lỗi của [`encode_audit`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EncodeError {
    /// `out` ngắn hơn kích thước bản ghi. Không byte nào của `out` bị ghi (không cắt ngầm).
    BufferTooSmall,
    /// Bản ghi vượt quá [`MAX_RECORD`] (phòng vệ; với giới hạn trường hiện tại không xảy ra).
    TooLarge,
}

impl core::fmt::Display for EncodeError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            EncodeError::BufferTooSmall => f.write_str("buffer quá nhỏ cho bản ghi audit"),
            EncodeError::TooLarge => f.write_str("bản ghi audit vượt quá MAX_RECORD"),
        }
    }
}

/// Kết quả quét một file audit append-only bằng [`recover`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Recovery {
    /// `file_len` truyền vào (echo lại; không cấp phát theo giá trị này).
    pub file_len: u64,
    /// Số bản ghi hợp lệ (magic/ver/len/CRC/payload đều đúng).
    pub valid_records: u32,
    /// `record_seq` lớn nhất trong các bản ghi hợp lệ (0 nếu rỗng).
    pub last_seq: u64,
    /// `last_seq + 1` (bão hoà ở `u64::MAX`); file rỗng ⇒ 1.
    pub next_seq: u64,
    /// Có byte nào sau bản ghi hợp lệ cuối cùng: `last_valid_end < file_len`.
    pub torn_tail: bool,
    /// Số ứng viên khung có magic + version 1 + `len` trong trần + đủ byte nhưng CRC sai hoặc
    /// payload không giải mã được. Đuôi cụt (thiếu byte) **không** tính vào đây.
    pub corrupt: u32,
    /// Hash chuỗi của bản ghi có hash hợp lệ cuối cùng; [`GENESIS_HASH`] nếu chưa có (KT-847).
    pub tail_hash: [u8; 32],
    /// **`KT-866b`** — offset kết thúc bản ghi hợp lệ cuối cùng (`0` nếu file rỗng/toàn rác).
    /// Dùng làm `len` của audit head khi có đuôi cụt: byte torn sau `valid_end` **không** thuộc
    /// head; verifier báo `TORN` riêng.
    pub valid_end: u64,
}

/// Nguồn đọc theo offset cho [`recover`] (file thật trên `fssrv`, hoặc bộ nhớ trong test).
pub trait AuditRead {
    /// Đọc tối đa `buf.len()` byte tại offset `off`; trả số byte đã đọc (`Ok(0)` = hết file).
    /// Lỗi I/O trả `Err(())`; [`recover`] dừng quét tại đó, không panic.
    #[allow(clippy::result_unit_err)] // API tối thiểu của KT-742 cố định `Result<usize, ()>`.
    fn read_at(&mut self, off: u64, buf: &mut [u8]) -> Result<usize, ()>;
}

/// CRC-32 IEEE (poly phản xạ `0xEDB88320`, init `0xFFFFFFFF`, final XOR `0xFFFFFFFF`).
pub fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320u32 & mask);
        }
    }
    !crc
}

fn reject_code_index(code: &str) -> u8 {
    REJECT_CODES
        .iter()
        .position(|known| *known == code)
        .map_or(REJECT_UNKNOWN, |index| index as u8)
}

fn reject_code_from_index(index: u8) -> &'static str {
    REJECT_CODES
        .get(usize::from(index))
        .copied()
        .unwrap_or("unknown")
}

/// Cắt `summary` còn ≤ [`MAX_SUMMARY_BYTES`] byte tại biên ký tự UTF-8; trả `(phần giữ, đã cắt)`.
fn truncate_summary(summary: &str) -> (&str, bool) {
    if summary.len() <= MAX_SUMMARY_BYTES {
        return (summary, false);
    }
    let mut end = MAX_SUMMARY_BYTES;
    while end > 0 && !summary.is_char_boundary(end) {
        end -= 1;
    }
    (summary.get(..end).unwrap_or(""), true)
}

/// Ghi tuần tự vào một slice đã biết đủ chỗ; thiếu chỗ ⇒ `TooLarge` (dùng nội bộ cho `frame`).
struct Writer<'a> {
    buf: &'a mut [u8],
    pos: usize,
}

impl<'a> Writer<'a> {
    fn new(buf: &'a mut [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    fn write(&mut self, bytes: &[u8]) -> Result<(), EncodeError> {
        let end = self
            .pos
            .checked_add(bytes.len())
            .ok_or(EncodeError::TooLarge)?;
        let dst = self
            .buf
            .get_mut(self.pos..end)
            .ok_or(EncodeError::TooLarge)?;
        dst.copy_from_slice(bytes);
        self.pos = end;
        Ok(())
    }

    fn write_u8(&mut self, value: u8) -> Result<(), EncodeError> {
        self.write(&[value])
    }

    fn write_u16_le(&mut self, value: u16) -> Result<(), EncodeError> {
        self.write(&value.to_le_bytes())
    }

    fn write_u32_le(&mut self, value: u32) -> Result<(), EncodeError> {
        self.write(&value.to_le_bytes())
    }

    fn write_u64_le(&mut self, value: u64) -> Result<(), EncodeError> {
        self.write(&value.to_le_bytes())
    }

    fn write_varint(&mut self, mut value: u64) -> Result<(), EncodeError> {
        loop {
            let byte = (value & 0x7F) as u8;
            value >>= 7;
            if value == 0 {
                return self.write_u8(byte);
            }
            self.write_u8(byte | 0x80)?;
        }
    }
}

/// Hash chuỗi: `SHA256(domain || prev_hash || header16 || payload_fields)` (KT-847).
fn chain_hash(prev_hash: &[u8; 32], header: &[u8], fields: &[u8]) -> [u8; 32] {
    // **`KT-866b`** — dùng chung engine `crypto::Sha256` với KT-865 (không nhân bản SHA-256).
    let mut hasher = crate::crypto::Sha256::new();
    hasher.update(CHAIN_DOMAIN);
    hasher.update(prev_hash);
    hasher.update(header);
    hasher.update(fields);
    hasher.finish()
}

/// Mã hoá `entry` thành một khung audit có `record_seq = seq` vào `out`, nối từ
/// [`GENESIS_HASH`] (dùng cho test/khung đầu); xem [`encode_audit_chained`].
pub fn encode_audit(seq: u64, entry: &AuditEntry, out: &mut [u8]) -> Result<usize, EncodeError> {
    encode_audit_chained(seq, entry, &GENESIS_HASH, out).map(|(len, _)| len)
}

/// Mã hoá `entry` thành một khung audit có `record_seq = seq` và hash chuỗi nối từ `prev_hash`.
///
/// Trả `(số byte, hash mới)`. Không cấp phát; ghi vào bộ đệm tạm trên stack rồi mới copy sang
/// `out`, nên khi trả [`EncodeError::BufferTooSmall`] thì `out` **không bị đổi** (không cắt
/// ngầm). `summary` dài hơn [`MAX_SUMMARY_BYTES`] được cắt theo biên UTF-8 và bật
/// [`FLAG_SUMMARY_TRUNCATED`]. Luôn bật [`FLAG_HASH_CHAIN`].
pub fn encode_audit_chained(
    seq: u64,
    entry: &AuditEntry,
    prev_hash: &[u8; 32],
    out: &mut [u8],
) -> Result<(usize, [u8; 32]), EncodeError> {
    let (summary, truncated) = truncate_summary(&entry.summary);
    let flags = FLAG_HASH_CHAIN | if truncated { FLAG_SUMMARY_TRUNCATED } else { 0 };

    let mut frame = [0u8; MAX_RECORD];
    let mut w = Writer::new(&mut frame);

    // Header 16 B: magic, ver, flags, len (điền sau), record_seq.
    w.write(&MAGIC)?;
    w.write_u8(VERSION)?;
    w.write_u8(flags)?;
    w.write_u16_le(0)?;
    w.write_u64_le(seq)?;

    // Payload.
    w.write_varint(entry.seq)?;
    w.write_varint(entry.tick)?;
    w.write_varint(u64::from(entry.client))?;
    match entry.actor {
        Actor::Local => w.write_u8(ACTOR_LOCAL)?,
        Actor::Remote(id) => {
            w.write_u8(ACTOR_REMOTE)?;
            w.write_varint(u64::from(id))?;
        }
        Actor::Agent(id) => {
            w.write_u8(ACTOR_AGENT)?;
            w.write_varint(u64::from(id))?;
        }
        Actor::App(id) => {
            w.write_u8(ACTOR_APP)?;
            w.write_varint(u64::from(id))?;
        }
    }
    w.write_varint(entry.action_id)?;
    match entry.node {
        None => w.write_u8(NODE_NONE)?,
        Some(id) => {
            w.write_u8(NODE_SOME)?;
            w.write_varint(u64::from(id))?;
        }
    }
    match &entry.outcome {
        AuditOutcome::Allowed => w.write_u8(OUTCOME_ALLOWED)?,
        AuditOutcome::LeaseGranted => w.write_u8(OUTCOME_LEASE_GRANTED)?,
        AuditOutcome::PendingConfirm(ticket) => {
            w.write_u8(OUTCOME_PENDING_CONFIRM)?;
            w.write_varint(*ticket)?;
        }
        AuditOutcome::Confirmed(ticket) => {
            w.write_u8(OUTCOME_CONFIRMED)?;
            w.write_varint(*ticket)?;
        }
        AuditOutcome::ConfirmDenied(ticket) => {
            w.write_u8(OUTCOME_CONFIRM_DENIED)?;
            w.write_varint(*ticket)?;
        }
        AuditOutcome::Rejected(code) => {
            w.write_u8(OUTCOME_REJECTED)?;
            w.write_u8(reject_code_index(code))?;
        }
    }
    w.write_varint(summary.len() as u64)?;
    w.write(summary.as_bytes())?;

    let fields_len = w.pos.checked_sub(HEADER_LEN).ok_or(EncodeError::TooLarge)?;
    let payload_len = fields_len
        .checked_add(HASH_LEN)
        .ok_or(EncodeError::TooLarge)?;
    if payload_len > MAX_PAYLOAD {
        return Err(EncodeError::TooLarge);
    }
    // Điền `len` (u16 LE) vào header tại offset 6..8; payload_len ≤ 492 nên vừa u16.
    w.buf
        .get_mut(6..8)
        .ok_or(EncodeError::TooLarge)?
        .copy_from_slice(&(payload_len as u16).to_le_bytes());

    let hash = {
        let header = w.buf.get(..HEADER_LEN).ok_or(EncodeError::TooLarge)?;
        let fields = w
            .buf
            .get(HEADER_LEN..HEADER_LEN + fields_len)
            .ok_or(EncodeError::TooLarge)?;
        chain_hash(prev_hash, header, fields)
    };
    w.write(&hash)?;

    // CRC phủ header (đã có len) + payload (fields + hash).
    let crc = {
        let covered = w.buf.get(..w.pos).ok_or(EncodeError::TooLarge)?;
        crc32(covered)
    };
    w.write_u32_le(crc)?;
    let total = w.pos;

    if out.len() < total {
        return Err(EncodeError::BufferTooSmall);
    }
    let dst = out.get_mut(..total).ok_or(EncodeError::BufferTooSmall)?;
    let src = w.buf.get(..total).ok_or(EncodeError::TooLarge)?;
    dst.copy_from_slice(src);
    Ok((total, hash))
}

/// Bộ đọc payload an toàn: mọi thao tác trả `None` thay vì panic khi thiếu byte/vượt trần.
struct Reader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn new(buf: &'a [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    fn read_u8(&mut self) -> Option<u8> {
        let byte = *self.buf.get(self.pos)?;
        self.pos += 1;
        Some(byte)
    }

    fn read_bytes(&mut self, len: usize) -> Option<&'a [u8]> {
        let end = self.pos.checked_add(len)?;
        let bytes = self.buf.get(self.pos..end)?;
        self.pos = end;
        Some(bytes)
    }

    fn read_varint(&mut self) -> Option<u64> {
        let mut value = 0u64;
        let mut shift = 0u32;
        loop {
            let byte = self.read_u8()?;
            let low = u64::from(byte & 0x7F);
            if shift == 63 {
                // Byte thứ 10 chỉ còn 1 bit cho u64; bit tiếp tục (0x80) cũng bị cấm.
                if low > 1 || byte & 0x80 != 0 {
                    return None;
                }
                return Some(value | (low << 63));
            }
            value |= low << shift;
            if byte & 0x80 == 0 {
                return Some(value);
            }
            shift += 7;
        }
    }

    fn read_varint_u32(&mut self) -> Option<u32> {
        u32::try_from(self.read_varint()?).ok()
    }

    fn is_empty(&self) -> bool {
        self.pos >= self.buf.len()
    }
}

fn decode_payload(payload: &[u8]) -> Option<AuditEntry> {
    let mut r = Reader::new(payload);
    let gateway_seq: Seq = r.read_varint()?;
    let tick = r.read_varint()?;
    let client: ClientId = r.read_varint_u32()?;
    let actor = match r.read_u8()? {
        ACTOR_LOCAL => Actor::Local,
        ACTOR_REMOTE => Actor::Remote(r.read_varint_u32()?),
        ACTOR_AGENT => Actor::Agent(r.read_varint_u32()?),
        ACTOR_APP => Actor::App(r.read_varint_u32()?),
        _ => return None,
    };
    let action_id: ActionId = r.read_varint()?;
    let node: Option<NodeId> = match r.read_u8()? {
        NODE_NONE => None,
        NODE_SOME => Some(r.read_varint_u32()?),
        _ => return None,
    };
    let outcome = match r.read_u8()? {
        OUTCOME_ALLOWED => AuditOutcome::Allowed,
        OUTCOME_LEASE_GRANTED => AuditOutcome::LeaseGranted,
        OUTCOME_PENDING_CONFIRM => AuditOutcome::PendingConfirm(r.read_varint()?),
        OUTCOME_CONFIRMED => AuditOutcome::Confirmed(r.read_varint()?),
        OUTCOME_CONFIRM_DENIED => AuditOutcome::ConfirmDenied(r.read_varint()?),
        OUTCOME_REJECTED => AuditOutcome::Rejected(reject_code_from_index(r.read_u8()?)),
        _ => return None,
    };
    let summary_len = usize::try_from(r.read_varint()?).ok()?;
    let summary_bytes = r.read_bytes(summary_len)?;
    let summary = core::str::from_utf8(summary_bytes).ok()?;
    // Payload phải được tiêu thụ đúng hết; byte thừa = bản ghi hỏng.
    if !r.is_empty() {
        return None;
    }
    Some(AuditEntry {
        seq: gateway_seq,
        tick,
        client,
        actor,
        action_id,
        node,
        summary: String::from(summary),
        outcome,
    })
}

/// Bản ghi đã giải mã nhưng chưa kiểm chuỗi (cần `prev_hash`).
struct ParsedRecord<'a> {
    seq: u64,
    entry: AuditEntry,
    payload_fields: &'a [u8],
    hash: Option<[u8; 32]>,
}

/// Giải mã khung và tách hash chuỗi (nếu có); kiểm magic/ver/flags/len/CRC/payload.
fn parse_record(record: &[u8]) -> Option<ParsedRecord<'_>> {
    if record.len() < HEADER_LEN + TRAILER_LEN {
        return None;
    }
    if !record.starts_with(&MAGIC[..]) {
        return None;
    }
    if *record.get(4)? != VERSION {
        return None;
    }
    let flags = *record.get(5)?;
    if flags & !(FLAG_SUMMARY_TRUNCATED | FLAG_HASH_CHAIN) != 0 {
        return None;
    }
    let payload_len = {
        let lo = *record.get(6)?;
        let hi = *record.get(7)?;
        usize::from(u16::from_le_bytes([lo, hi]))
    };
    if payload_len > MAX_PAYLOAD {
        return None;
    }
    let crc_off = HEADER_LEN + payload_len;
    let total = crc_off + TRAILER_LEN;
    if record.len() < total {
        return None;
    }
    let record_seq = u64::from_le_bytes(record.get(8..16)?.try_into().ok()?);
    let stored_crc = u32::from_le_bytes(record.get(crc_off..total)?.try_into().ok()?);
    if crc32(record.get(..crc_off)?) != stored_crc {
        return None;
    }
    let payload = record.get(HEADER_LEN..crc_off)?;
    let (fields, hash) = if flags & FLAG_HASH_CHAIN != 0 {
        if payload.len() < HASH_LEN {
            return None;
        }
        let split = payload.len() - HASH_LEN;
        let hash_bytes: [u8; 32] = payload.get(split..)?.try_into().ok()?;
        (payload.get(..split)?, Some(hash_bytes))
    } else {
        (payload, None)
    };
    let entry = decode_payload(fields)?;
    Some(ParsedRecord {
        seq: record_seq,
        entry,
        payload_fields: fields,
        hash,
    })
}

/// Giải mã một khung audit. Trả `(record_seq, entry)` hoặc `None` nếu magic/ver/flags/len/CRC/
/// payload không hợp lệ. Không kiểm liên kết chuỗi (việc của [`recover`]).
///
/// Chỉ đọc `HEADER_LEN + len + 4` byte đầu của `record`; byte thừa (nếu có) bị bỏ qua.
pub fn decode_audit(record: &[u8]) -> Option<(u64, AuditEntry)> {
    let parsed = parse_record(record)?;
    Some((parsed.seq, parsed.entry))
}

/// Đọc tối đa `buf.len()` byte tại `off`, lặp qua các lần đọc ngắn; dừng ở EOF/lỗi.
fn read_full<R: AuditRead + ?Sized>(reader: &mut R, off: u64, buf: &mut [u8]) -> usize {
    let mut filled = 0usize;
    while filled < buf.len() {
        let Some(at) = off.checked_add(filled as u64) else {
            break;
        };
        match reader.read_at(at, &mut buf[filled..]) {
            Ok(0) | Err(()) => break,
            Ok(n) => {
                let rest = buf.len() - filled;
                let take = n.min(rest);
                filled += take;
                if take < n {
                    break;
                }
            }
        }
    }
    filled
}

/// Kết quả kiểm một ứng viên khung bắt đầu bằng magic.
enum FrameCheck {
    Valid {
        seq: u64,
        total: usize,
        hash: Option<[u8; 32]>,
    },
    Corrupt,
    Skip,
}

/// `buf` bắt đầu tại magic; trả kết quả phân loại mà không panic.
fn check_frame(buf: &[u8], prev_hash: &[u8; 32]) -> FrameCheck {
    if buf.len() < HEADER_LEN + TRAILER_LEN {
        return FrameCheck::Skip;
    }
    if !buf.starts_with(&MAGIC[..]) || buf[4] != VERSION {
        return FrameCheck::Skip;
    }
    let payload_len = usize::from(u16::from_le_bytes([buf[6], buf[7]]));
    if payload_len > MAX_PAYLOAD {
        return FrameCheck::Skip;
    }
    let total = HEADER_LEN + payload_len + TRAILER_LEN;
    if buf.len() < total {
        // Thiếu byte (đuôi cụt): resync nhưng không tính `corrupt`.
        return FrameCheck::Skip;
    }
    let frame = &buf[..total];
    match parse_record(frame) {
        Some(parsed) => {
            if let Some(hash) = parsed.hash {
                let header = &frame[..HEADER_LEN];
                if chain_hash(prev_hash, header, parsed.payload_fields) != hash {
                    return FrameCheck::Corrupt;
                }
            }
            FrameCheck::Valid {
                seq: parsed.seq,
                total,
                hash: parsed.hash,
            }
        }
        // CRC sai, flags lạ, hoặc payload hỏng.
        None => FrameCheck::Corrupt,
    }
}

/// Quét file audit append-only dài `file_len` byte và trả trạng thái phục hồi.
///
/// Đọc theo khối ≤ [`SCAN_BLOCK`] (mỗi khung ≤ [`MAX_RECORD`]); kiểm CRC, và với bản ghi có
/// [`FLAG_HASH_CHAIN`] thì kiểm hash nối tiếp `prev_hash` (bản ghi legacy không hash vẫn được
/// nhận nhưng không nối chuỗi). Khi gặp magic/ver/len/CRC/hash sai hoặc thiếu byte thì resync
/// tiến từng byte tới magic kế tiếp. `next_seq = max(valid seq) + 1`
/// (file rỗng ⇒ 1); `torn_tail = last_valid_end < file_len`; `corrupt` đếm khung có magic,
/// version và `len` hợp lệ, đủ byte nhưng CRC/payload sai (đuôi cụt không tính). Không cấp phát
/// theo `file_len` và không panic với file rỗng, toàn rác hay dữ liệu ngẫu nhiên.
pub fn recover<R: AuditRead + ?Sized>(reader: &mut R, file_len: u64) -> Recovery {
    let mut valid_records: u32 = 0;
    let mut last_seq: u64 = 0;
    let mut corrupt: u32 = 0;
    let mut last_valid_end: u64 = 0;
    let mut scan_off: u64 = 0;
    let mut tail_hash = GENESIS_HASH;
    let mut scan_buf = [0u8; SCAN_BLOCK];
    let mut rec_buf = [0u8; MAX_RECORD];

    'scan: while scan_off < file_len {
        let want = (file_len - scan_off).min(SCAN_BLOCK as u64) as usize;
        let n = read_full(reader, scan_off, &mut scan_buf[..want]);
        if n == 0 {
            break;
        }
        let mut i = 0usize;
        while i + MAGIC.len() <= n {
            if scan_buf.get(i..i + MAGIC.len()) != Some(&MAGIC[..]) {
                i += 1;
                continue;
            }
            let rec_off = scan_off + i as u64;
            let avail = (file_len - rec_off).min(MAX_RECORD as u64) as usize;
            let rec_n = read_full(reader, rec_off, &mut rec_buf[..avail]);
            match check_frame(&rec_buf[..rec_n], &tail_hash) {
                FrameCheck::Valid { seq, total, hash } => {
                    if let Some(next_hash) = hash {
                        tail_hash = next_hash;
                    }
                    valid_records = valid_records.saturating_add(1);
                    if seq > last_seq {
                        last_seq = seq;
                    }
                    last_valid_end = rec_off + total as u64;
                    scan_off = last_valid_end;
                    continue 'scan;
                }
                FrameCheck::Corrupt => {
                    corrupt = corrupt.saturating_add(1);
                }
                FrameCheck::Skip => {}
            }
            i += 1;
        }
        if n < want {
            // Hết file hoặc lỗi đọc: không còn byte nào để quét.
            break;
        }
        // Chồng 3 byte cuối để không bỏ lỡ magic nằm vắt qua ranh giới khối.
        let overlap = MAGIC.len() - 1;
        scan_off += if n > overlap {
            (n - overlap) as u64
        } else {
            n as u64
        };
    }

    Recovery {
        file_len,
        valid_records,
        last_seq,
        next_seq: last_seq.saturating_add(1),
        torn_tail: last_valid_end < file_len,
        corrupt,
        tail_hash,
        valid_end: last_valid_end,
    }
}
