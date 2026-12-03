// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-424b`** (`--features probe`) — adapter **dây** của ELF probe U-mode: nói giao thức FS
//! **đang được nối thật** trong ảnh sản phẩm (`KT-422c`: `fs_qemu` phục vụ `OP_PATH/OP_LS/
//! OP_CAT/OP_WRITE/OP_TRUNC/OP_STAT/OP_SYNC/OP_MKDIR/OP_RM` trên endpoint slot 7, reply slot 4)
//! và đường `exec` streaming của kernel (`EXEC_BEGIN/DATA/END` trên slot 18, reply `EXEC_REPLY`).
//!
//! # Vì sao adapter này **không** phải `fs.vidl`
//!
//! Xem `src/lib.rs` §"Vì sao chưa dùng `.vidl` ở đường chạy thật": ảnh hôm nay **không** có server
//! `fs.vidl` và **không** có tiến trình `namesrv`; `fs_qemu` chỉ phục vụ giao thức `OP_*` của
//! `KT-422c`. Lõi interpreter đã tách sau trait `Vfs`/`Exec` **đúng bề mặt** `fs.vidl`, nên khi
//! `KT-424` nối `.vidl` vào ảnh chỉ thay **tệp này**.
//!
//! # Vì sao dùng **slot cứng** 7/4/18
//!
//! `run /vishell.elf` là `Tcb.Exec` từ shell: kernel **giữ** CSpace và IPC buffer của TCB (chỉ
//! thay ảnh/VSpace — `vifast-core/src/invoke_exec.rs`), nên probe thừa hưởng đúng các endpoint mà
//! shell đang dùng: slot 7 (`EP_FS` request của `fs_qemu`), slot 4 (`EP_REPLY`), slot 18
//! (`EP_EXEC`). Đây là bố cục `KT-77b`/`KT-422c`, không mở ABI mới.
//!
//! # Bất biến
//!
//! * **0 `unsafe`**, **0 panic**: mọi lỗi dây ⇒ `FsError`/`ExecError` có tên; mọi vòng chờ có
//!   **hạn** (`SEND_RETRY_BUDGET`/`REPLY_BUDGET`) ⇒ treo server không treo ảnh.
//! * Mọi phép cắt mảng đều kiểm biên trước (`unpack` kẹp theo `len` và số byte thật trong MR).

use vifast_user_abi::{put, syscall7, yield_now, SYS_NB_RECV, SYS_NB_SEND};

use crate::error::{ExecError, FsError};
use crate::interp::{EntryKind, Exec, Output, Vfs};

// ---------------------------------------------------------------------------------------------
// Bố cục CSpace của ảnh sản phẩm (`KT-77b` / `KT-422c`) — hằng chép, có `check-boot-abi.py`
// canh bản gốc trong kernel khi Lead nối cổng.
// ---------------------------------------------------------------------------------------------

/// Slot 7 — endpoint request FS (`EP_FS`) của shell/probe trong cnode gốc.
pub const FS_EP: u64 = 7;
/// Slot 4 — endpoint reply dùng chung (`EP_REPLY`).
pub const EP_REPLY: u64 = 4;

/// Hai ô **trống** của cnode 64 ô (bố cục `KT-77b`) — CPTR dự phòng của receive window; kernel
/// đòi 4 CPTR **khác nhau** nên không lặp ô 7/4.
const SLOT_WINDOW_SPARE0: u64 = 11;
const SLOT_WINDOW_SPARE1: u64 = 12;
/// Slot 18 — endpoint `run <path>` của kernel (`EP_EXEC`).
pub const EP_EXEC: u64 = 18;

/// Label request FS (khớp `proc_abi::FS_REQ`).
const FS_REQ: u64 = 0x612;
/// Label reply FS (khớp `proc_abi::FS_REPLY`).
const FS_REPLY: u64 = 0x613;

/// Label bắt đầu ảnh (`EXEC_BEGIN`).
const EXEC_BEGIN: u64 = 0x622;
/// Label một khối ảnh (`EXEC_DATA`).
const EXEC_DATA: u64 = 0x623;
/// Label kết thúc ảnh (`EXEC_END`).
const EXEC_END: u64 = 0x624;
/// Label reply **lỗi** của exec (`EXEC_REPLY`; thành công thì ảnh bị thay, không có reply).
const EXEC_REPLY: u64 = 0x621;

/// Opcode giao thức FS của shell (`shell_fs.rs`/`fs_qemu.rs`).
mod op {
    pub const PATH: u64 = 0x10;
    pub const LS: u64 = 0x11;
    pub const CAT: u64 = 0x12;
    pub const WRITE: u64 = 0x13;
    pub const TRUNC: u64 = 0x14;
    pub const STAT: u64 = 0x15;
    pub const SYNC: u64 = 0x16;
    pub const MKDIR: u64 = 0x17;
    pub const RM: u64 = 0x18;
}

/// Trạng thái reply trên dây FS (`ST_OK/ST_END/ST_ERR/ST_NOFS`).
const ST_OK: u64 = 0;
const ST_END: u64 = 1;
const ST_ERR: u64 = 2;
const ST_NOFS: u64 = 3;

/// `kind` của `stat`/`ls`: 1 tệp, 2 thư mục, 3 symlink (`vifast_fs`).
const KIND_FILE: u64 = 1;
const KIND_DIR: u64 = 2;
const KIND_SYMLINK: u64 = 3;

/// Số byte mỗi request/reply FS (3 MR word) — cùng `FS_BYTES` của shell.
const FS_BYTES: usize = 24;
/// Dịch bit `length` của `MessageInfo` (khớp `spec/abi.toml`).
const INFO_LEN_SHIFT: u64 = 28;
/// Hạn gửi lại khi server chưa tới lượt `Recv` (`Busy`).
const SEND_RETRY_BUDGET: u32 = 20_000;
/// Hạn chờ reply (số lượt `Yield`) — ảnh không FS trả lỗi có tên, không treo.
const REPLY_BUDGET: u32 = 20_000;
/// Trần ảnh `run` — bằng `proc_exec::MAX_ELF_BYTES = 40 KiB` (kernel từ chối ảnh lớn hơn).
pub const MAX_ELF_BYTES: u64 = 40 * 1024;
/// Trần độ dài đường dẫn của `run` — kernel mang path trong hai MR word (16 B).
pub const MAX_RUN_PATH: usize = 16;

/// FS dây: request trên [`FS_EP`], reply trên [`EP_REPLY`].
pub struct FsWire;

impl FsWire {
    /// Gửi một request FS (4 MR) và chờ **một** reply 4 MR. `None` ⇔ timeout/lỗi syscall.
    fn call(words: [u64; 4]) -> Option<[u64; 4]> {
        if !send_retry(FS_EP, FS_REQ, words) {
            return None;
        }
        let mut budget = REPLY_BUDGET;
        while budget > 0 {
            let (error, info, mr) = recv(EP_REPLY);
            if error == 0 && info & 0xF_FFFF == FS_REPLY {
                return Some(mr);
            }
            budget -= 1;
            yield_cpu();
        }
        None
    }

    /// Kết quả một reply FS đã phân loại.
    fn classify(reply: [u64; 4]) -> Reply {
        match reply[0] & 0xff {
            ST_OK => Reply::Ok((reply[0] >> 8) & 0xFF_FFFF),
            ST_END => Reply::End,
            ST_NOFS => Reply::Err(FsError::NoService),
            ST_ERR => Reply::Err(legacy_error((reply[0] >> 8) & 0xff)),
            _ => Reply::Err(FsError::Io),
        }
    }

    /// `OP_PATH`: reset rồi nạp `path` từng khối 24 B (server đòi reset trước mỗi đường dẫn).
    fn set_path(&mut self, path: &[u8]) -> Result<(), FsError> {
        match Self::call([op::PATH, 0, 0, 0]) {
            Some(reply) => match Self::classify(reply) {
                Reply::Ok(_) => {}
                Reply::End => return Err(FsError::Invalid),
                Reply::Err(error) => return Err(error),
            },
            None => return Err(FsError::Io),
        }
        let mut offset = 0usize;
        while offset < path.len() {
            let count = core::cmp::min(FS_BYTES, path.len() - offset);
            let words = pack_bytes(&path[offset..offset + count]);
            let head = op::PATH | ((count as u64) << 40);
            match Self::call([head, words[0], words[1], words[2]]) {
                Some(reply) => match Self::classify(reply) {
                    Reply::Ok(_) => {}
                    Reply::End => return Err(FsError::Invalid),
                    Reply::Err(error) => return Err(error),
                },
                None => return Err(FsError::Io),
            }
            offset += count;
        }
        Ok(())
    }

    /// `OP_STAT` (đường dẫn phải đã nạp bằng [`Self::set_path`]) → `(kind, size)`.
    fn stat_loaded(&mut self) -> Result<(u64, u64), FsError> {
        match Self::call([op::STAT, 0, 0, 0]) {
            Some(reply) => match Self::classify(reply) {
                Reply::Ok(value) => Ok((value, reply[1])),
                Reply::End => Err(FsError::NotFound),
                Reply::Err(error) => Err(error),
            },
            None => Err(FsError::Io),
        }
    }

    /// Đọc tại `offset` khi đường dẫn **đã nạp**; trả số byte đã nhận (`0` = hết tệp).
    fn cat_loaded(&mut self, offset: usize, out: &mut [u8]) -> Result<usize, FsError> {
        if offset > 0xFFFF_FFFF {
            return Err(FsError::Invalid);
        }
        let head = op::CAT | ((offset as u64) << 8);
        match Self::call([head, 0, 0, 0]) {
            Some(reply) => match Self::classify(reply) {
                Reply::Ok(value) => {
                    let count = (value & 0xff) as usize;
                    if count > FS_BYTES || count > out.len() {
                        return Err(FsError::Invalid);
                    }
                    unpack([reply[1], reply[2], reply[3]], &mut out[..count]);
                    Ok(count)
                }
                Reply::End => Ok(0),
                Reply::Err(error) => Err(error),
            },
            None => Err(FsError::Io),
        }
    }

    /// Đọc cả tệp vào `out`; trả độ dài. `NotFound` nếu tệp không có (hoặc là thư mục).
    pub fn load(&mut self, path: &[u8], out: &mut [u8]) -> Result<usize, FsError> {
        self.set_path(path)?;
        let (kind, size) = self.stat_loaded()?;
        if kind != KIND_FILE {
            return Err(FsError::NotFound);
        }
        let size = usize::try_from(size).map_err(|_| FsError::Invalid)?;
        if size > out.len() {
            return Err(FsError::Invalid);
        }
        let mut total = 0usize;
        while total < size {
            let read = self.cat_loaded(total, &mut out[total..size])?;
            if read == 0 {
                break;
            }
            total += read;
        }
        Ok(total)
    }
}

impl Vfs for FsWire {
    fn ls(&mut self, path: &[u8], sink: &mut dyn FnMut(&[u8], EntryKind)) -> Result<(), FsError> {
        self.set_path(path)?;
        let mut index: u64 = 0;
        loop {
            if index > 0x3FFF_FFFF {
                return Err(FsError::Invalid);
            }
            let head = op::LS | (index << 8);
            let Some(reply) = Self::call([head, 0, 0, 0]) else {
                return Err(FsError::Io);
            };
            match Self::classify(reply) {
                Reply::End => return Ok(()),
                Reply::Ok(value) => {
                    let ino = reply[0] >> 24;
                    if ino != 0 {
                        let len = (value & 0xff) as usize;
                        let kind = match (value >> 8) & 0xff {
                            KIND_DIR => EntryKind::Dir,
                            KIND_SYMLINK => EntryKind::Symlink,
                            _ => EntryKind::File,
                        };
                        if len > FS_BYTES {
                            return Err(FsError::Invalid);
                        }
                        let mut name = [0u8; FS_BYTES];
                        unpack([reply[1], reply[2], reply[3]], &mut name[..len]);
                        sink(&name[..len], kind);
                    }
                }
                Reply::Err(error) => return Err(error),
            }
            index += 1;
        }
    }

    fn read(&mut self, path: &[u8], offset: usize, out: &mut [u8]) -> Result<usize, FsError> {
        self.set_path(path)?;
        self.cat_loaded(offset, out)
    }

    fn write(&mut self, path: &[u8], data: &[u8]) -> Result<(), FsError> {
        self.set_path(path)?;
        let mut offset = 0usize;
        while offset < data.len() {
            let count = core::cmp::min(FS_BYTES, data.len() - offset);
            let words = pack_bytes(&data[offset..offset + count]);
            let head = op::WRITE | ((offset as u64) << 8) | ((count as u64) << 40);
            match Self::call([head, words[0], words[1], words[2]]) {
                Some(reply) => match Self::classify(reply) {
                    Reply::Ok(_) => {}
                    Reply::End => return Err(FsError::Invalid),
                    Reply::Err(error) => return Err(error),
                },
                None => return Err(FsError::Io),
            }
            offset += count;
        }
        // `TRUNC` về đúng cỡ (ghi đè tệp cũ dài hơn) rồi `SYNC` (journal + flush thiết bị).
        let trunc = op::TRUNC | ((data.len() as u64) << 8);
        match Self::call([trunc, 0, 0, 0]) {
            Some(reply) => match Self::classify(reply) {
                Reply::Ok(_) => {}
                Reply::End => return Err(FsError::Invalid),
                Reply::Err(error) => return Err(error),
            },
            None => return Err(FsError::Io),
        }
        match Self::call([op::SYNC, 0, 0, 0]) {
            Some(reply) => match Self::classify(reply) {
                Reply::Ok(_) => Ok(()),
                Reply::End => Err(FsError::Invalid),
                Reply::Err(error) => Err(error),
            },
            None => Err(FsError::Io),
        }
    }

    fn mkdir(&mut self, path: &[u8]) -> Result<(), FsError> {
        self.set_path(path)?;
        match Self::call([op::MKDIR, 0, 0, 0]) {
            Some(reply) => match Self::classify(reply) {
                Reply::Ok(_) => Ok(()),
                Reply::End => Err(FsError::Invalid),
                Reply::Err(error) => Err(error),
            },
            None => Err(FsError::Io),
        }
    }

    fn rm(&mut self, path: &[u8]) -> Result<(), FsError> {
        self.set_path(path)?;
        match Self::call([op::RM, 0, 0, 0]) {
            Some(reply) => match Self::classify(reply) {
                Reply::Ok(_) => Ok(()),
                Reply::End => Err(FsError::Invalid),
                Reply::Err(error) => Err(error),
            },
            None => Err(FsError::Io),
        }
    }
}

/// Exec dây: `run <path>` bằng streaming `EXEC_BEGIN/DATA/END` của kernel.
pub struct ExecWire;

impl Exec for ExecWire {
    fn run(&mut self, path: &[u8]) -> Result<u8, ExecError> {
        if path.is_empty() || path.len() > MAX_RUN_PATH {
            return Err(ExecError::NotFound);
        }
        // 1) Kích thước + loại tệp (shell cũng `OP_STAT` trước).
        let mut fs = FsWire;
        fs.set_path(path).map_err(exec_fs_error)?;
        let (kind, size) = fs.stat_loaded().map_err(exec_fs_error)?;
        if kind != KIND_FILE || size == 0 {
            return Err(ExecError::NotFound);
        }
        if size > MAX_ELF_BYTES {
            return Err(ExecError::BadImage);
        }
        // 2) `EXEC_BEGIN` — MR0 = size; MR1/MR2 = path (len | tối đa 16 byte).
        let mut mr1 = path.len() as u64;
        let mut mr2 = 0u64;
        let mut index = 0usize;
        while index < path.len() {
            if index < 7 {
                mr1 |= (path[index] as u64) << (8 + index * 8);
            } else {
                mr2 |= (path[index] as u64) << ((index - 7) * 8);
            }
            index += 1;
        }
        if !send_retry(EP_EXEC, EXEC_BEGIN, [size, mr1, mr2, 0]) {
            return Err(ExecError::Refused);
        }
        // 3) Chuyển ảnh: mỗi khối 24 B đọc bằng `OP_CAT` (đường dẫn đã nạp).
        let mut offset = 0usize;
        while (offset as u64) < size {
            let head = op::CAT | ((offset as u64) << 8);
            let Some(reply) = FsWire::call([head, 0, 0, 0]) else {
                return Err(ExecError::Refused);
            };
            let count = match FsWire::classify(reply) {
                Reply::Ok(value) => (value & 0xff) as usize,
                Reply::End => break,
                Reply::Err(_) => return Err(ExecError::Refused),
            };
            if count == 0 {
                break;
            }
            if !send_retry(
                EP_EXEC,
                EXEC_DATA,
                [count as u64, reply[1], reply[2], reply[3]],
            ) {
                return Err(ExecError::Refused);
            }
            offset += count;
        }
        if !send_retry(EP_EXEC, EXEC_END, [0, 0, 0, 0]) {
            return Err(ExecError::Refused);
        }
        // 4) Chỉ có reply khi **lỗi** (thành công ⇒ kernel đã thay ảnh, hàm này không trở lại).
        let mut budget = REPLY_BUDGET;
        while budget > 0 {
            let (error, info, mr) = recv(EP_REPLY);
            if error == 0 && info & 0xF_FFFF == EXEC_REPLY {
                return Err(exec_kernel_error(mr[0]));
            }
            budget -= 1;
            yield_cpu();
        }
        Err(ExecError::Refused)
    }
}

/// Đích in thật: syscall `DebugPutStr` qua shim (không cấp phát).
pub struct Console;

impl Output for Console {
    fn out(&mut self, bytes: &[u8]) {
        put(bytes);
    }
}

/// Bind **receive window** hợp lệ cho header IPC buffer (4 CPTR **khác nhau**, đều là ô có thật
/// của cnode 64 ô của ảnh sản phẩm).
///
/// **Vì sao bắt buộc**: `init_ipc_buffer()` của shim ghi magic + window **toàn 0**; kernel
/// (`syscall.rs::apply_ipc_header` → `Machine::set_recv_window_for`) từ chối window có **hai ô
/// trùng nhau** bằng `InvalidArgument` (5) — *trước khi* chạm hàng đợi. Đây đúng là lỗi đã đo ở
/// probe đầu tiên (`# vishell: loi FsError` ngay sau `# vishell: up`): `NBSend` trả 5 dù endpoint
/// còn sống. `shell`/`procsrv` không gặp vì `_start` của chúng **không** gọi `init_ipc_buffer`;
/// `fs_qemu` gọi `set_recv_window` với 4 ô khác nhau (cùng cách). Probe **nhận cap?** Không —
/// giao thức FS không chuyển cap — nên 2 ô dự phòng 11/12 chỉ cần hợp lệ, không cần nội dung.
pub fn init_window() {
    vifast_user_abi::set_recv_window([FS_EP, EP_REPLY, SLOT_WINDOW_SPARE0, SLOT_WINDOW_SPARE1]);
}

/// Nạp tệp kịch bản vào `out` (dùng cho `/vishell.vs`).
pub fn load_file(fs: &mut FsWire, path: &[u8], out: &mut [u8]) -> Result<usize, FsError> {
    fs.load(path, out)
}

// ---------------------------------------------------------------------------------------------
// Nguyên thuỷ dây
// ---------------------------------------------------------------------------------------------

/// Reply FS đã phân loại (giá trị 24 bit của `ST_OK`).
enum Reply {
    /// `ST_OK` với `value`.
    Ok(u64),
    /// `ST_END` (hết entry).
    End,
    /// Lỗi dây.
    Err(FsError),
}

/// Mã lỗi **legacy** của `fs_qemu` (`err_code`) → [`FsError`]. Bảng chép từ
/// `fs_qemu.rs::err_code` (KHÔNG phải bảng ABI của `fs.vidl` — ảnh đang nói giao thức legacy).
const fn legacy_error(code: u64) -> FsError {
    match code {
        5 => FsError::NotFound,
        6 => FsError::Exists,
        7 | 8 => FsError::NotDir,
        9 => FsError::NotEmpty,
        10 => FsError::Denied,
        11..=14 => FsError::Invalid,
        _ => FsError::Io,
    }
}

/// Chiếu lỗi FS của đường `run` sang `ExecError`.
const fn exec_fs_error(error: FsError) -> ExecError {
    match error {
        FsError::NotFound | FsError::NotDir => ExecError::NotFound,
        FsError::NoService => ExecError::Refused,
        _ => ExecError::BadImage,
    }
}

/// Mã lỗi kernel của `Tcb.Exec` → [`ExecError`] (8 `SlotEmpty` = không có tệp; 4/5 = ảnh hỏng).
const fn exec_kernel_error(code: u64) -> ExecError {
    match code {
        8 => ExecError::NotFound,
        4 | 5 => ExecError::BadImage,
        _ => ExecError::Refused,
    }
}

/// `NBSend` có hạn: thử tới khi server tới lượt `Recv` (kernel trả `Busy` 14 khi chưa).
fn send_retry(ep: u64, label: u64, mr: [u64; 4]) -> bool {
    let words = if mr[3] != 0 {
        4
    } else if mr[2] != 0 {
        3
    } else if mr[1] != 0 {
        2
    } else if mr[0] != 0 {
        1
    } else {
        0
    };
    let info = label | (words << INFO_LEN_SHIFT);
    let mut budget = SEND_RETRY_BUDGET;
    while budget > 0 {
        let reply = syscall7(SYS_NB_SEND, ep, info, mr[0], mr[1], mr[2], mr[3]);
        if reply[0] == 0 {
            return true;
        }
        budget -= 1;
        yield_cpu();
    }
    false
}

/// `NBRecv` không chặn: `(error, info, MR0..MR3)`.
fn recv(ep: u64) -> (u64, u64, [u64; 4]) {
    let reply = syscall7(SYS_NB_RECV, ep, 0, 0, 0, 0, 0);
    (reply[0], reply[2], [reply[3], reply[4], reply[5], reply[6]])
}

/// Nhường CPU (syscall 8) — cần trước mỗi lượt thử lại.
fn yield_cpu() {
    let _ = yield_now();
}

/// Đóng gói tối đa 24 B little-endian vào 3 MR word (đệm 0).
fn pack_bytes(bytes: &[u8]) -> [u64; 3] {
    let mut words = [0u64; 3];
    let mut index = 0usize;
    while index < bytes.len() && index < FS_BYTES {
        words[index / 8] |= (bytes[index] as u64) << ((index % 8) * 8);
        index += 1;
    }
    words
}

/// Bóc `bytes.len()` byte đầu từ 3 MR word vào `out` (caller đã kiểm `out.len() ≤ 24`).
fn unpack(words: [u64; 3], out: &mut [u8]) {
    let mut index = 0usize;
    while index < out.len() {
        out[index] = ((words[index / 8] >> ((index % 8) * 8)) & 0xff) as u8;
        index += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pack_va_unpack_lai_dung_byte() {
        let data = b"hello, vi-shell 24 B!!";
        let words = pack_bytes(data);
        let mut out = [0u8; FS_BYTES];
        unpack(words, &mut out[..data.len()]);
        assert_eq!(&out[..data.len()], data);
        // Đệm ngoài `len` phải là 0 (không rò byte của MR khác).
        assert_eq!(&out[data.len()..], &[0u8; FS_BYTES - data.len()][..]);
    }

    #[test]
    fn ma_loi_legacy_chieu_co_ten() {
        assert_eq!(legacy_error(5), FsError::NotFound);
        assert_eq!(legacy_error(6), FsError::Exists);
        assert_eq!(legacy_error(10), FsError::Denied);
        assert_eq!(legacy_error(99), FsError::Io);
        assert_eq!(exec_fs_error(FsError::NotFound), ExecError::NotFound);
        assert_eq!(exec_kernel_error(8), ExecError::NotFound);
        assert_eq!(exec_kernel_error(4), ExecError::BadImage);
        assert_eq!(exec_kernel_error(9), ExecError::Refused);
    }

    #[test]
    fn hang_so_boc_lay_khop_anh() {
        // Bố cục cspace của ảnh sản phẩm — nếu ai đó đổi, test này buộc đọc lại `proc_abi`.
        assert_eq!(FS_EP, 7);
        assert_eq!(EP_REPLY, 4);
        assert_eq!(EP_EXEC, 18);
        assert_eq!(FS_REQ, 0x612);
        assert_eq!(FS_REPLY, 0x613);
        assert_eq!(MAX_RUN_PATH, 16);
        assert_eq!(MAX_ELF_BYTES, 40 * 1024);
    }
}
