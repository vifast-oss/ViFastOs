// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-423d`** — giao thức **endpoint nội bộ** của `rngsrv` (đề xuất; **không** mở `spec/`).
//!
//! # Vì sao có tệp này
//!
//! `v2/kernel/vifast-core/src/entropy.rs` (độc quyền `KT-423d`) chuyển việc lấy entropy sang
//! **đường IPC tới `rngsrv`**. `spec/protocols/` chưa có `rng.vidl` và `KT-423d` **bị cấm** chạm
//! `spec/`, nên giao thức này được chốt ở **đây** (mã + host test) và đăng ký tên dịch vụ bằng
//! [`vifast_idl::ns`] — đúng `ns.vidl` đã có (`bytes16` + `lookup` trả cap `Endpoint`):
//!
//! | Bước | Dây | Ai |
//! |---|---|---|
//! | đăng ký | `ns.register(name = "rng", cap = ep)` | `rngsrv` (`KT-423f` nối `Recv`/`Send`) |
//! | tra cứu | `ns.lookup(name = "rng")` → reply cap `Endpoint` | client entropy (kernel/IPC) |
//! | đọc | method [`METHOD_READ`] dưới đây | `serve_read` |
//!
//! # Dây của `read` (1 method, 1 cap 0, không mở ABI)
//!
//! ```text
//! request  : label = METHOD_READ, caps = 0, length = 1 word
//!            MR0 = len (u32, [MIN_BYTES, MAX_BYTES] = 32..=64)
//! reply OK : label = METHOD_READ | REPLY_BIT, length = 2 + 2 + extra_words
//!            MR0 = status (0), MR1 = len
//!            MR2..MR3 = 16 byte đầu (little-endian)
//!            MR4..    = phần còn lại (tối đa 48 B = 6 word), đọc/ghi qua IPC buffer
//!            (`vifast_urt::set_mrs`/`mrs`, [message].max_words = 64 — không mở ABI)
//! reply lỗi: label như trên, length = 1, MR0 = mã lỗi ABI (`spec/abi.toml [error]`)
//! ```
//!
//! `status` lấy **từ** `vifast_abi::ERRORS` (không chép số — `D2-11`): `0` = OK,
//! `InvalidArgument (5)` = request hỏng/độ dài ngoài `[32, 64]`, `IllegalOperation (17)` =
//! nguồn trả **ngắn** (server không trả nửa mẫu), `Timeout (16)` = poll quá hạn,
//! `NotSupported (18)` = chưa có thiết bị/rngsrv.
//!
//! # Vì sao **không** copy entropy qua MR0..MR3 của request
//!
//! Request chỉ mang **độ dài** (1 word); byte entropy đi **một chiều** trong reply (client không
//! gửi đệm), nên không có đường để client ghi đè/đọc nhầm vùng của server. Server **không** nhận
//! VA/PA thô — nó tự cấp đệm trong `.bss` và trả byte qua MR/IPC buffer đã được kernel sao chép.
#![forbid(unsafe_code)]

use vifast_abi::ERRORS;
use vifast_idl::ns;

/// Tên dịch vụ trong `namesrv` — `bytes16` (little-endian, đệm 0) của `ns.vidl`.
pub const SVC_NAME: [u8; 16] = *b"rng\0\0\0\0\0\0\0\0\0\0\0\0\0";
/// Số byte có nghĩa của [`SVC_NAME`] (`1..=16`, ASCII thường).
pub const SVC_NAME_LEN: u32 = 3;

/// Method `read` — id sinh **tuần tự** từ giao thức nội bộ (0; `spec/` không có `rng.vidl`).
pub const METHOD_READ: u32 = 0;

/// Số byte **tối thiểu** của một request endpoint — sàn seed của `vifast-core`
/// (`entropy::ENTROPY_MIN_SEED_BYTES = 32`).
pub const MIN_BYTES: u32 = 32;
/// Số byte **tối đa** của một request endpoint — trần một request của `rngdev`
/// (`rng::MAX_REQUEST_BYTES = 256`, nhưng endpoint chốt 64 B = một mẫu 64 B/một reply).
pub const MAX_BYTES: u32 = 64;

/// Số byte đi trong MR2..MR3 (2 word).
pub const INLINE_BYTES: usize = 16;
/// Số word tối đa đi qua IPC buffer (MR4..MR9 = 48 B).
pub const MAX_EXTRA_WORDS: usize = (MAX_BYTES as usize - INLINE_BYTES).div_ceil(8);

/// Số word MR của request (`MR0 = len`).
const REQUEST_WORDS: u8 = 1;
/// Số word tối thiểu của reply thành công: `status` + `len`.
const REPLY_HEAD_WORDS: u8 = 2;

/// Mã lỗi **từ spec** — tra `vifast_abi::ERRORS`, không chép số (`D2-11`).
const fn abi_code(want: &str) -> u32 {
    let mut index = 0;
    while index < ERRORS.len() {
        let (name, code) = ERRORS[index];
        if name.len() == want.len() {
            let left = name.as_bytes();
            let right = want.as_bytes();
            let mut at = 0;
            let mut same = true;
            while at < left.len() {
                if left[at] != right[at] {
                    same = false;
                    break;
                }
                at += 1;
            }
            if same {
                return code as u32;
            }
        }
        index += 1;
    }
    0
}

/// `status = 0` — reply thành công.
pub const STATUS_OK: u32 = 0;
/// `InvalidArgument (5)` — request hỏng hoặc `len` ngoài `[MIN_BYTES, MAX_BYTES]`.
pub const STATUS_INVALID_ARGUMENT: u32 = abi_code("InvalidArgument");
/// `IllegalOperation (17)` — nguồn trả **ngắn** (server không trả nửa mẫu).
pub const STATUS_SHORT: u32 = abi_code("IllegalOperation");
/// `Timeout (16)` — thiết bị không hoàn tất trong trần poll.
pub const STATUS_TIMEOUT: u32 = abi_code("Timeout");
/// `NotSupported (18)` — chưa có thiết bị/rngsrv (`vifast-core` ánh xạ thành `EntropyUnavailable`).
pub const STATUS_NOT_SUPPORTED: u32 = abi_code("NotSupported");

/// Reply đã đóng gói: `MessageInfo` + `MR0..MR3` + các word **MR4..MR9** (IPC buffer).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reply {
    /// `MessageInfo` 35 bit (label/caps/length — layout `spec/abi.toml`).
    pub info: u64,
    /// `MR0..MR3` (thanh ghi).
    pub mrs: [u64; 4],
    /// `MR4..MR9` — chỉ số word `[0]` là MR4; word thừa = 0.
    pub extra: [u64; MAX_EXTRA_WORDS],
}

impl Reply {
    /// Số word MR của reply (`MessageInfo.length`).
    pub const fn words(&self) -> u8 {
        ((self.info >> ns::INFO_LENGTH_SHIFT) & 0x7f) as u8
    }

    /// Số word `MR4..` **có nghĩa** (phần `length` vượt 4 word thanh ghi).
    pub const fn extra_words(&self) -> usize {
        (self.words() as usize).saturating_sub(4)
    }
}

/// Client encode `read`: trả `(MessageInfo, MR0..MR3)` — `MR0 = len`, còn lại 0.
pub const fn encode_request(len: u32) -> (u64, [u64; 4]) {
    (
        ns::encode_info(METHOD_READ, 0, REQUEST_WORDS),
        [len as u64, 0, 0, 0],
    )
}

/// Server decode request: trả `len` hoặc `status` lỗi (không panic, **không** đoán field thiếu).
///
/// Từ chối: label khác [`METHOD_READ`] (kể cả bit reply), `caps != 0`, `length != 1`,
/// `MR0` vượt `u32`, hoặc `len` ngoài `[MIN_BYTES, MAX_BYTES]`.
pub fn decode_request(info: u64, mr0: u64) -> Result<u32, u32> {
    let label = (info as u32) & ns::LABEL_MASK;
    let caps = ((info >> ns::INFO_CAPS_SHIFT) & 0x7) as u32;
    let length = ((info >> ns::INFO_LENGTH_SHIFT) & 0x7f) as u32;
    if label != METHOD_READ || caps != 0 || length != u32::from(REQUEST_WORDS) {
        return Err(STATUS_INVALID_ARGUMENT);
    }
    let Ok(len) = u32::try_from(mr0) else {
        return Err(STATUS_INVALID_ARGUMENT);
    };
    if !(MIN_BYTES..=MAX_BYTES).contains(&len) {
        return Err(STATUS_INVALID_ARGUMENT);
    }
    Ok(len)
}

/// Server encode **reply lỗi**: `length = 1`, `MR0 = status` (không mang byte).
pub const fn encode_error(status: u32) -> Reply {
    Reply {
        info: ns::encode_info(METHOD_READ | ns::REPLY_BIT, 0, 1),
        mrs: [status as u64, 0, 0, 0],
        extra: [0u64; MAX_EXTRA_WORDS],
    }
}

/// Server encode **reply thành công**: `MR0 = 0`, `MR1 = len`, 16 B đầu ở `MR2..MR3`, phần còn
/// lại ở `MR4..` (tối đa [`MAX_EXTRA_WORDS`] word).
///
/// `bytes.len()` ngoài `[MIN_BYTES, MAX_BYTES]` ⇒ [`encode_error`]`(InvalidArgument)` (fail-closed;
/// server **không** trả một reply dị dạng).
pub fn encode_reply(bytes: &[u8]) -> Reply {
    let len = bytes.len();
    if !(MIN_BYTES as usize..=MAX_BYTES as usize).contains(&len) {
        return encode_error(STATUS_INVALID_ARGUMENT);
    }
    let inline = len.min(INLINE_BYTES);
    let rest = len - inline;
    let extra_words = rest.div_ceil(8);
    let words = REPLY_HEAD_WORDS + ((INLINE_BYTES / 8) as u8) + extra_words as u8;
    let mut mrs = [0u64; 4];
    mrs[1] = len as u64;
    let mut head = [0u8; INLINE_BYTES];
    head[..inline].copy_from_slice(&bytes[..inline]);
    mrs[2] = u64::from_le_bytes(head[0..8].try_into().unwrap_or([0; 8]));
    mrs[3] = u64::from_le_bytes(head[8..16].try_into().unwrap_or([0; 8]));
    let mut extra = [0u64; MAX_EXTRA_WORDS];
    for (index, word) in extra.iter_mut().take(extra_words).enumerate() {
        let start = inline + index * 8;
        let end = (start + 8).min(len);
        let mut chunk = [0u8; 8];
        chunk[..end - start].copy_from_slice(&bytes[start..end]);
        *word = u64::from_le_bytes(chunk);
    }
    Reply {
        info: ns::encode_info(METHOD_READ | ns::REPLY_BIT, 0, words),
        mrs,
        extra,
    }
}

/// Client decode reply: trả `(status, len, bytes)` hoặc `status` lỗi.
///
/// Reply lỗi (`length = 1`) ⇒ `Err(status)`. Reply thành công phải có `MR0 = 0`, `MR1 = len`
/// trong `[MIN_BYTES, MAX_BYTES]`, `length` đúng số word cần cho `len` — lệch một word ⇒
/// `InvalidArgument` (fail-closed, không đọc rác ngoài vùng có nghĩa).
pub fn decode_reply(
    info: u64,
    mrs: [u64; 4],
    extra: &[u64],
) -> Result<(u32, usize, [u8; MAX_BYTES as usize]), u32> {
    let label = (info as u32) & ns::LABEL_MASK;
    let caps = ((info >> ns::INFO_CAPS_SHIFT) & 0x7) as u32;
    let length = ((info >> ns::INFO_LENGTH_SHIFT) & 0x7f) as usize;
    if label != (METHOD_READ | ns::REPLY_BIT) || caps != 0 {
        return Err(STATUS_INVALID_ARGUMENT);
    }
    if length == 1 {
        let status = mrs[0] as u32;
        if status == STATUS_OK {
            return Err(STATUS_INVALID_ARGUMENT);
        }
        return Err(status);
    }
    if length < usize::from(REPLY_HEAD_WORDS) + INLINE_BYTES / 8 {
        return Err(STATUS_INVALID_ARGUMENT);
    }
    let status = mrs[0] as u32;
    if status != STATUS_OK {
        return Err(status);
    }
    let Ok(len) = u32::try_from(mrs[1]) else {
        return Err(STATUS_INVALID_ARGUMENT);
    };
    if !(MIN_BYTES..=MAX_BYTES).contains(&len) {
        return Err(STATUS_INVALID_ARGUMENT);
    }
    let inline = (len as usize).min(INLINE_BYTES);
    let rest = len as usize - inline;
    let extra_words = rest.div_ceil(8);
    let wanted = usize::from(REPLY_HEAD_WORDS) + INLINE_BYTES / 8 + extra_words;
    if length != wanted || extra.len() < extra_words {
        return Err(STATUS_INVALID_ARGUMENT);
    }
    let mut bytes = [0u8; MAX_BYTES as usize];
    let head = {
        let mut head = [0u8; INLINE_BYTES];
        head[0..8].copy_from_slice(&mrs[2].to_le_bytes());
        head[8..16].copy_from_slice(&mrs[3].to_le_bytes());
        head
    };
    bytes[..inline].copy_from_slice(&head[..inline]);
    for (index, value) in extra.iter().take(extra_words).enumerate() {
        let word = value.to_le_bytes();
        let start = inline + index * 8;
        let end = (start + 8).min(len as usize);
        bytes[start..end].copy_from_slice(&word[..end - start]);
    }
    Ok((status, len as usize, bytes))
}

/// Server **phục vụ một** request `read` đã decode: gọi `fill` trên đệm `.bss` cục bộ rồi đóng
/// gói reply. `fill` trả **ngắn** (≠ `len`) ⇒ `IllegalOperation` — không trả nửa mẫu.
///
/// Hàm **thuần**: không syscall, không MMIO — `KT-423f` chỉ cần ghép `Recv` → `serve_read` →
/// `Send`/`set_mrs`, nên toàn bộ logic dây kiểm được trên host.
pub fn serve_read<F>(info: u64, mr0: u64, fill: F) -> Reply
where
    F: FnOnce(&mut [u8]) -> Result<usize, u32>,
{
    let len = match decode_request(info, mr0) {
        Ok(len) => len as usize,
        Err(status) => return encode_error(status),
    };
    let mut buf = [0u8; MAX_BYTES as usize];
    match fill(&mut buf[..len]) {
        Ok(written) if written == len => encode_reply(&buf[..written]),
        Ok(_) => encode_error(STATUS_SHORT),
        Err(status) => encode_error(status),
    }
}

/// `ns.vidl` `register("rng")` — trả `(MessageInfo, MR0..MR3)` do **cùng** codec của
/// `vifast-idl` sinh (không chép tay layout `bytes16`).
///
/// `rngsrv` gọi `ns.lookup`-của-client khi cần đăng ký; `KT-423f` nối `Recv`/`Send` + cap
/// `Endpoint` thật (task này **0 boot**).
pub fn ns_register() -> (u64, [u64; 4]) {
    ns::encode_register(SVC_NAME, SVC_NAME_LEN)
}

// `MIN_BYTES`/`MAX_BYTES` phải nằm trong hợp đồng `rngdev` ([16, 256]) — kiểm ở compile time
// (không `assert!` trong test để lệch hằng là lỗi build, không phải lỗi chạy).
const _: () = assert!(MIN_BYTES as usize >= vifast_virtio::rng::MIN_REQUEST_BYTES);
const _: () = assert!(MAX_BYTES as usize <= vifast_virtio::rng::MAX_REQUEST_BYTES);
const _: () = assert!(MAX_BYTES > MIN_BYTES);
const _: () = assert!(INLINE_BYTES / 8 == 2);
const _: () = assert!(MAX_EXTRA_WORDS == 6);
