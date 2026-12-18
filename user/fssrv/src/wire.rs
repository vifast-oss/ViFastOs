// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`wire.rs`** — bộ chuyển `fs.vidl` (10 method + `generation` append-only của `KT-843`) trên
//! stub sinh tự động `vifast_idl::fs`.
//!
//! # Vì sao có tầng này (và vì sao nó **không** biết IPC)
//!
//! Stub sinh từ `spec/protocols/fs.vidl` đã lo encode/decode `MessageInfo` + `MR0..MR3`
//! (`KT-420`, D2-102c). Server chỉ còn **một** việc: `decode` → gọi [`FsServer`] → `encode` reply.
//! Tách khỏi vòng `Recv/ReplyRecv` để:
//!
//! * host test gọi **đúng byte dây** mà không cần kernel (`tests/fs.rs` dùng `encode_*` của stub
//!   rồi `decode_*_reply` — cùng hàm client thật sẽ dùng);
//! * `KT-422c` chỉ nối vòng IPC quanh [`handle`], **0** dòng logic trong `kbin-*`.
//!
//! # Buffer cap
//!
//! `read`/`write`/`readdir`/`stat`/`rename` đi qua **buffer cap của người gọi** (`fs.vidl` §quy
//! ước dây). Trên dây, cap nằm trong receive/send window (`MessageInfo.caps`), không phải MR;
//! tầng IPC trao cho server **vùng nhớ đã map**. Vì vậy [`handle`] nhận `cap: Option<&mut [u8]>`
//! — vùng đó, không phải MR. Thiếu cap cho method cần buffer ⇒ `InvalidArgument` (5), fail-closed.
//!
//! # Lỗi decode
//!
//! `vifast_idl::fs::decode` trả `None` khi `label` lạ / `length` (arity) sai / tham số tràn `u32`
//! (D2-104: **chính xác**, không "ít nhất"). Server trả reply `ERR` + `InvalidArgument` (5) và
//! **không** chạm volume — không có nhánh nào "đoán ý client".

use vifast_fs::BlockDev;
use vifast_idl::fs;

use crate::server::FsServer;
use crate::status::{self, ABI_INVALID_ARGUMENT};

/// Phục vụ **một** request `fs.vidl`: trả `(MessageInfo, MR0..MR3)` của reply.
///
/// * `caller` — badge của người gọi (fd thuộc badge; `fs.vidl`: fd của tenant khác ⇒
///   `InvalidCapability` (1));
/// * `label`/`length`/`mr` — nguyên văn từ `Recv`/`NBRecv`;
/// * `cap` — vùng buffer đã map của **cap** đi kèm request (`None` khi method cần buffer mà
///   request không mang cap).
///
/// Trả reply `status | value<<8` nằm ở `MR0` (`length = 1`, đúng `returns u32` của 10 method
/// cũ). Riêng `generation` (`KT-843`, id 10) trả `u64` trực tiếp ở `MR0` (`length = 1`).
pub fn handle<D: BlockDev>(
    server: &mut FsServer<D>,
    caller: u64,
    label: u32,
    length: u8,
    mr: &[u64; 4],
    cap: Option<&mut [u8]>,
) -> (u64, [u64; 4]) {
    let request = match fs::decode(label, length, mr) {
        Some(request) => request,
        None => return reply_raw(label, status::err_code(ABI_INVALID_ARGUMENT)),
    };
    match request {
        fs::Request::Open { path, len } => {
            let path = match inline(&path, len) {
                Ok(path) => path,
                Err(code) => return reply_raw(label, status::err_code(code)),
            };
            fs::encode_open_reply(server.open(caller, path))
        }
        fs::Request::Read { fd, off, len } => {
            let buffer = match cap {
                Some(buffer) => buffer,
                None => return reply_raw(label, status::err_code(ABI_INVALID_ARGUMENT)),
            };
            fs::encode_read_reply(server.read(caller, fd, off, len, buffer))
        }
        fs::Request::Write { fd, off, len } => {
            let buffer = match cap {
                Some(buffer) => buffer,
                None => return reply_raw(label, status::err_code(ABI_INVALID_ARGUMENT)),
            };
            fs::encode_write_reply(server.write(caller, fd, off, len, buffer))
        }
        fs::Request::Close { fd } => fs::encode_close_reply(server.close(caller, fd)),
        fs::Request::Mkdir { path, len } => {
            let path = match inline(&path, len) {
                Ok(path) => path,
                Err(code) => return reply_raw(label, status::err_code(code)),
            };
            fs::encode_mkdir_reply(server.mkdir(path))
        }
        fs::Request::Unlink { path, len } => {
            let path = match inline(&path, len) {
                Ok(path) => path,
                Err(code) => return reply_raw(label, status::err_code(code)),
            };
            fs::encode_unlink_reply(server.unlink(path))
        }
        fs::Request::Rename {
            off1,
            len1,
            off2,
            len2,
        } => {
            let paths = match cap {
                Some(paths) => paths,
                None => return reply_raw(label, status::err_code(ABI_INVALID_ARGUMENT)),
            };
            let (old, new) = match two_paths(paths, off1, len1, off2, len2) {
                Ok(pair) => pair,
                Err(code) => return reply_raw(label, status::err_code(code)),
            };
            fs::encode_rename_reply(server.rename(old, new))
        }
        fs::Request::Readdir { fd, index } => {
            let names = match cap {
                Some(names) => names,
                None => return reply_raw(label, status::err_code(ABI_INVALID_ARGUMENT)),
            };
            fs::encode_readdir_reply(server.readdir(caller, fd, index, names))
        }
        fs::Request::Stat { fd } => {
            let info = match cap {
                Some(info) => info,
                None => return reply_raw(label, status::err_code(ABI_INVALID_ARGUMENT)),
            };
            fs::encode_stat_reply(server.stat(caller, fd, info))
        }
        fs::Request::Sync { fd } => fs::encode_sync_reply(server.sync(caller, fd)),
        // **`KT-843`** (`DM-06`) — method append-only id 10: đọc generation counter (chỉ đọc).
        fs::Request::Generation => fs::encode_generation_reply(server.generation()),
    }
}

/// Reply `status | value<<8` cho một method **chưa** biết tên (decode hỏng/label lạ): giữ nguyên
/// `label` gốc + bit reply, `length = 1`. Client decode sai ⇒ fail-closed ở phía nó.
fn reply_raw(label: u32, value: u32) -> (u64, [u64; 4]) {
    let info = fs::encode_info(label | fs::REPLY_BIT, 0, 1);
    (info, [u64::from(value), 0, 0, 0])
}

/// Cắt `len` byte đầu của trường nội tuyến `bytes24` (`fs.vidl`: `len` 1..24).
fn inline(bytes: &[u8; 24], len: u32) -> Result<&[u8], u32> {
    let len = usize::try_from(len).map_err(|_| ABI_INVALID_ARGUMENT)?;
    if len == 0 || len > bytes.len() {
        return Err(ABI_INVALID_ARGUMENT);
    }
    Ok(&bytes[..len])
}

/// Hai đường dẫn trong **một** buffer (`rename`): `(off1,len1)` và `(off2,len2)`.
fn two_paths(
    buffer: &[u8],
    off1: u32,
    len1: u32,
    off2: u32,
    len2: u32,
) -> Result<(&[u8], &[u8]), u32> {
    Ok((sub(buffer, off1, len1)?, sub(buffer, off2, len2)?))
}

/// Dải `[off, off+len)` của buffer, kiểm tràn/biên **trước** khi cắt (không panic).
fn sub(buffer: &[u8], off: u32, len: u32) -> Result<&[u8], u32> {
    let off = usize::try_from(off).map_err(|_| ABI_INVALID_ARGUMENT)?;
    let len = usize::try_from(len).map_err(|_| ABI_INVALID_ARGUMENT)?;
    if len == 0 {
        return Err(ABI_INVALID_ARGUMENT);
    }
    let end = off.checked_add(len).ok_or(ABI_INVALID_ARGUMENT)?;
    if end > buffer.len() {
        return Err(ABI_INVALID_ARGUMENT);
    }
    Ok(&buffer[off..end])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `inline` từ chối `len = 0` và `len > 24` (tham số dây hỏng) thay vì cắt ngầm.
    #[test]
    fn truong_noi_tuyen_kiem_len() {
        let path = *b"/abc\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0";
        assert_eq!(inline(&path, 4), Ok(&path[..4]));
        assert_eq!(inline(&path, 0), Err(ABI_INVALID_ARGUMENT));
        assert_eq!(inline(&path, 25), Err(ABI_INVALID_ARGUMENT));
        assert_eq!(inline(&path, u32::MAX), Err(ABI_INVALID_ARGUMENT));
    }

    /// `two_paths`/`sub` không panic với `off+len` tràn biên hay tràn `usize`.
    #[test]
    fn hai_duong_dan_kiem_bien_va_tran() {
        let buffer = b"/a\0/b";
        assert_eq!(two_paths(buffer, 0, 2, 3, 2), Ok((&b"/a"[..], &b"/b"[..])));
        assert_eq!(two_paths(buffer, 0, 2, 3, 9), Err(ABI_INVALID_ARGUMENT));
        assert_eq!(two_paths(buffer, 5, 1, 0, 2), Err(ABI_INVALID_ARGUMENT));
        assert_eq!(
            two_paths(buffer, usize::MAX as u32, 1, 0, 2),
            Err(ABI_INVALID_ARGUMENT)
        );
        assert_eq!(
            two_paths(buffer, u32::MAX, 1, 0, 2),
            Err(ABI_INVALID_ARGUMENT)
        );
        assert_eq!(two_paths(buffer, 6, 0, 0, 2), Err(ABI_INVALID_ARGUMENT));
    }

    /// `reply_raw` giữ `label` + bit reply và `length = 1` (mọi method `returns u32`).
    #[test]
    fn reply_raw_dung_layout_reply() {
        let (info, mr) = reply_raw(fs::METHOD_READ, 0x1234);
        assert_eq!(
            fs::decode_read_reply(fs::METHOD_READ | fs::REPLY_BIT, 1, &mr),
            Some(0x1234)
        );
        assert_eq!(info, fs::encode_info(fs::METHOD_READ | fs::REPLY_BIT, 0, 1));
        assert_ne!(info & 0xFF, 0);
    }
}
