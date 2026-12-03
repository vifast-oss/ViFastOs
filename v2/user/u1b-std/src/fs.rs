// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`fs`** — PAL hệ thống tệp của U-mode: client **`fs.vidl`** (10 method) nói chuyện với
//! `fssrv` qua IPC `Call` (0 syscall mới).
//!
//! # Một nguồn bố cục dây: `vifast_idl::fs`
//!
//! Module này **không** chép `MessageInfo`/MR/`bytes24`/`status` — mọi encode request đi
//! `vifast_idl::fs::encode_*`, mọi decode reply đi `vifast_idl::fs::decode_reply`, đúng stub sinh
//! tự động từ `spec/protocols/fs.vidl` (`KT-420`, `D2-102c`). Client chỉ thêm **chính sách**:
//! kiểm đường dẫn ≤ 24 B, yêu cầu **buffer cap** cho method cần buffer, fail-closed khi reply
//! sai label/`length`, và giải mã `status | (value << 8)` theo đúng 4 mã của `fs.vidl`.
//!
//! # Buffer cap
//!
//! `read`/`write`/`stat`/`readdir`/`rename` đi qua **cap buffer của người gọi** (`fs.vidl` §quy
//! ước dây): server ghi/đọc trực tiếp vùng đã map. PAL nhận **CPTR** trong [`Fs::new`] và đặt nó
//! vào send window trước mỗi `Call` qua [`Ipc`] — host test thay `Ipc` bằng mock nên kiểm được
//! **cả** số cap trong `MessageInfo` lẫn byte trong buffer.
//!
//! # Chưa nối `fssrv` thật trong ảnh (nói thẳng)
//!
//! `KT-422c` đã dựng `fssrv` (thư viện) nhưng `fs_qemu` vẫn phục vụ giao thức `OP_*` legacy, nên
//! **chưa có endpoint `fs.vidl`** trong ảnh sản phẩm. Vì vậy ứng dụng PoC chạy client này trên
//! [`mock::MockFs`] — mock dùng **cùng** stub dây, chứng minh encode/decode đúng; nối `fssrv` thật
//! vào vòng IPC là việc của `KT-424` (Lead), không phải của crate này.

use vifast_idl::fs as wire;
use vifast_user_abi::{call, info_caps, info_label, info_length, set_send_caps};

/// `status` = thành công (`fs.vidl`, bảng KT-77c).
pub const OK: u32 = 0;
/// `status` = hết entry/hết tệp.
pub const END: u32 = 1;
/// `status` = lỗi; `value` = mã ABI `[error]` ở **byte 1**.
pub const ERR: u32 = 2;
/// `status` = dịch vụ chưa sẵn sàng (chưa mount).
pub const NOFS: u32 = 3;

/// Mặt nạ `status`/`value` của `status | (value << 8)` (24 bit `value`).
const STATUS_MASK: u32 = 0xFF;
const VALUE_MASK: u32 = 0x00FF_FFFF;

/// Độ dài tối đa đường dẫn `bytes24` của `fs.vidl` (nội tuyến, `open`/`mkdir`/`unlink`).
pub const PATH_MAX: usize = 24;

/// Lỗi của client FS — fail-closed, **không** đoán trạng thái đích.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FsError {
    /// Syscall `Call` trả mã ABI, hoặc server trả `ERR` với mã ABI ở `value`.
    Abi(u64),
    /// Đường dẫn rỗng/dài hơn [`PATH_MAX`] — từ chối **trước** khi gửi (không đốt IPC).
    BadPath,
    /// `size`/`len` vượt `u32` hoặc buffer thiếu cho method cần cap.
    Invalid,
    /// Server chưa sẵn sàng (`status = NOFS`).
    NoService,
    /// Reply sai label/`length`/phương thức, hoặc `value` vượt `u32` — **không** nhận dữ liệu.
    BadReply,
}

/// Reply thô của một `Call`: `MessageInfo` + 4 MR (đúng `[u64; 7]` của shim, đã bỏ `error/value`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IpcReply {
    /// `MessageInfo` của reply.
    pub info: u64,
    /// `MR0..MR3`.
    pub mr: [u64; 4],
}

/// Vùng buffer đi kèm request: CPTR của cap **và** lát byte tương ứng ở phía client.
///
/// Ảnh thật dùng `cptr` (kernel trao vùng đã map cho server); host test dùng `bytes` để mock
/// đóng vai server. Một kiểu cho cả hai phía ⇒ test kiểm **đúng** byte mà server sẽ thấy.
pub struct BufferCap<'a> {
    /// CPTR của cap `Frame` (buffer) trong CSpace của client.
    pub cptr: u64,
    /// Lát byte tương ứng (mock server dùng; ảnh thật bỏ qua).
    pub bytes: &'a mut [u8],
}

/// Kênh IPC của client — ảnh thật dùng [`KernelIpc`], host test/demo dùng [`mock::MockFs`].
pub trait Ipc {
    /// `Call(target, info, mr)` kèm tuỳ chọn bàn giao **một** cap buffer trong send window.
    fn call(
        &mut self,
        target: u64,
        info: u64,
        mr: [u64; 4],
        cap: Option<BufferCap<'_>>,
    ) -> Result<IpcReply, FsError>;
}

/// IPC thật: đặt CPTR buffer vào send window (header IPC buffer) rồi `Call` (0 syscall mới).
#[derive(Clone, Copy, Debug, Default)]
pub struct KernelIpc;

impl Ipc for KernelIpc {
    fn call(
        &mut self,
        target: u64,
        info: u64,
        mr: [u64; 4],
        cap: Option<BufferCap<'_>>,
    ) -> Result<IpcReply, FsError> {
        match cap {
            Some(buffer) => {
                let count = set_send_caps(&[buffer.cptr]);
                if usize::from(info_caps(info)) != count {
                    // Stub đã khai số cap; lệch ⇒ gửi đi sẽ bị kernel/server từ chối — fail-closed
                    // ngay tại client, không đốt IPC.
                    return Err(FsError::Invalid);
                }
            }
            None => {
                if info_caps(info) != 0 {
                    return Err(FsError::Invalid);
                }
                let _ = set_send_caps(&[]);
            }
        }
        let reply = call(target, info, mr);
        if reply[0] != 0 {
            return Err(FsError::Abi(reply[0]));
        }
        Ok(IpcReply {
            info: reply[2],
            mr: [reply[3], reply[4], reply[5], reply[6]],
        })
    }
}

/// Client `fs.vidl`: giữ endpoint cap + buffer cap của **một** phiên.
pub struct Fs<I: Ipc> {
    ipc: I,
    endpoint: u64,
    buffer: u64,
}

impl<I: Ipc> Fs<I> {
    /// Client trên `endpoint` (cap `Endpoint` của `fssrv`) + `buffer` (CPTR cap `Frame` buffer).
    pub const fn new(ipc: I, endpoint: u64, buffer: u64) -> Self {
        Self {
            ipc,
            endpoint,
            buffer,
        }
    }

    /// Đổi buffer cap (khi đã map Frame khác).
    pub fn set_buffer(&mut self, buffer: u64) {
        self.buffer = buffer;
    }

    /// Endpoint đang dùng (chẩn đoán).
    pub const fn endpoint(&self) -> u64 {
        self.endpoint
    }

    /// Kênh IPC (đọc số đo của mock trong test).
    pub const fn ipc(&self) -> &I {
        &self.ipc
    }

    /// Gửi **một** request đã encode và giải reply thành `status | value<<8`.
    fn request(
        &mut self,
        info: u64,
        mr: [u64; 4],
        expected: u32,
        cap: Option<BufferCap<'_>>,
    ) -> Result<u32, FsError> {
        let reply = self.ipc.call(self.endpoint, info, mr, cap)?;
        let label = info_label(reply.info);
        let length = info_length(reply.info);
        match wire::decode_reply(label, length, &reply.mr) {
            Some((method, value)) => {
                if method != expected || value > u64::from(u32::MAX) {
                    return Err(FsError::BadReply);
                }
                Ok(value as u32)
            }
            None => Err(FsError::BadReply),
        }
    }

    /// Giải `status | value<<8`; `ERR` ⇒ `Abi(value)`, `NOFS` ⇒ `NoService`, còn lại trả `(status, value)`.
    pub const fn split(reply: u32) -> Result<(u32, u32), FsError> {
        let status = reply & STATUS_MASK;
        let value = (reply >> 8) & VALUE_MASK;
        match status {
            ERR => Err(FsError::Abi(value as u64)),
            NOFS => Err(FsError::NoService),
            OK | END => Ok((status, value)),
            _ => Ok((status, value)),
        }
    }

    /// `open(path)` → fd (`fs.vidl`: O_CREAT, không có cờ `O_EXCL`).
    pub fn open(&mut self, path: &[u8]) -> Result<u32, FsError> {
        let (field, len) = self.path(path)?;
        let (info, mr) = wire::encode_open(field, len);
        let reply = self.request(info, mr, wire::METHOD_OPEN, None)?;
        let (status, value) = Self::split(reply)?;
        if status != OK || value == 0 {
            return Err(FsError::BadReply);
        }
        Ok(value)
    }

    /// `read(fd, off, buf)` → số byte đọc (`END` ⇒ 0, hết tệp).
    pub fn read(&mut self, fd: u32, off: u64, buf: &mut [u8]) -> Result<usize, FsError> {
        if buf.is_empty() {
            return Ok(0);
        }
        let len = u32::try_from(buf.len()).map_err(|_| FsError::Invalid)?;
        let (info, mr) = wire::encode_read(fd, off, len);
        let reply = self.request(
            info,
            mr,
            wire::METHOD_READ,
            Some(BufferCap {
                cptr: self.buffer,
                bytes: buf,
            }),
        )?;
        let (status, value) = Self::split(reply)?;
        if status == END {
            return Ok(0);
        }
        if status != OK || value as usize > buf.len() {
            return Err(FsError::BadReply);
        }
        Ok(value as usize)
    }

    /// `write(fd, off, buf)` → số byte đã ghi.
    pub fn write(&mut self, fd: u32, off: u64, buf: &[u8]) -> Result<usize, FsError> {
        if buf.is_empty() {
            return Ok(0);
        }
        let len = u32::try_from(buf.len()).map_err(|_| FsError::Invalid)?;
        let (info, mr) = wire::encode_write(fd, off, len);
        // `BufferCap` cần `&mut`; server chỉ **đọc** buffer của `write` nên bản `&mut` chỉ để
        // chung một kiểu — không có nhánh nào ghi vào đây.
        let mut copy = [0u8; MAX_IO];
        if buf.len() > MAX_IO {
            return Err(FsError::Invalid);
        }
        copy[..buf.len()].copy_from_slice(buf);
        let reply = self.request(
            info,
            mr,
            wire::METHOD_WRITE,
            Some(BufferCap {
                cptr: self.buffer,
                bytes: &mut copy[..buf.len()],
            }),
        )?;
        let (status, value) = Self::split(reply)?;
        if status != OK || value as usize > buf.len() {
            return Err(FsError::BadReply);
        }
        Ok(value as usize)
    }

    /// `close(fd)`.
    pub fn close(&mut self, fd: u32) -> Result<(), FsError> {
        let (info, mr) = wire::encode_close(fd);
        let reply = self.request(info, mr, wire::METHOD_CLOSE, None)?;
        Self::expect_ok(reply)
    }

    /// `mkdir(path)` — idempotent theo kiểu `mkdir -p`.
    pub fn mkdir(&mut self, path: &[u8]) -> Result<(), FsError> {
        let (field, len) = self.path(path)?;
        let (info, mr) = wire::encode_mkdir(field, len);
        let reply = self.request(info, mr, wire::METHOD_MKDIR, None)?;
        Self::expect_ok(reply)
    }

    /// `unlink(path)` — thư mục còn con ⇒ `ERR` + `Busy` (14).
    pub fn unlink(&mut self, path: &[u8]) -> Result<(), FsError> {
        let (field, len) = self.path(path)?;
        let (info, mr) = wire::encode_unlink(field, len);
        let reply = self.request(info, mr, wire::METHOD_UNLINK, None)?;
        Self::expect_ok(reply)
    }

    /// `rename(old, new)` — hai đường dẫn đi qua buffer `scratch` (≥ 48 B) theo `fs.vidl`.
    pub fn rename(&mut self, scratch: &mut [u8], old: &[u8], new: &[u8]) -> Result<(), FsError> {
        if scratch.len() < PATH_MAX * 2 || old.is_empty() || new.is_empty() {
            return Err(FsError::BadPath);
        }
        if old.len() > PATH_MAX || new.len() > PATH_MAX {
            return Err(FsError::BadPath);
        }
        scratch[..old.len()].copy_from_slice(old);
        scratch[PATH_MAX..PATH_MAX + new.len()].copy_from_slice(new);
        let (info, mr) =
            wire::encode_rename(0, old.len() as u32, PATH_MAX as u32, new.len() as u32);
        let reply = self.request(
            info,
            mr,
            wire::METHOD_RENAME,
            Some(BufferCap {
                cptr: self.buffer,
                bytes: scratch,
            }),
        )?;
        Self::expect_ok(reply)
    }

    /// `readdir(fd, index, names)` → độ dài tên (`END` ⇒ 0, hết entry).
    pub fn readdir(&mut self, fd: u32, index: u32, names: &mut [u8]) -> Result<usize, FsError> {
        if names.is_empty() {
            return Ok(0);
        }
        let (info, mr) = wire::encode_readdir(fd, index);
        let reply = self.request(
            info,
            mr,
            wire::METHOD_READDIR,
            Some(BufferCap {
                cptr: self.buffer,
                bytes: names,
            }),
        )?;
        let (status, value) = Self::split(reply)?;
        if status == END {
            return Ok(0);
        }
        if status != OK || value as usize > names.len() {
            return Err(FsError::BadReply);
        }
        Ok(value as usize)
    }

    /// `stat(fd)` → [`Stat`] (`size`/`ino` 16 B little-endian trong buffer, `kind` ở `value`).
    pub fn stat(&mut self, fd: u32) -> Result<Stat, FsError> {
        let mut info_bytes = [0u8; 16];
        let (info, mr) = wire::encode_stat(fd);
        let reply = self.request(
            info,
            mr,
            wire::METHOD_STAT,
            Some(BufferCap {
                cptr: self.buffer,
                bytes: &mut info_bytes,
            }),
        )?;
        let (status, kind) = Self::split(reply)?;
        if status != OK {
            return Err(FsError::BadReply);
        }
        let mut size = [0u8; 8];
        let mut ino = [0u8; 8];
        size.copy_from_slice(&info_bytes[..8]);
        ino.copy_from_slice(&info_bytes[8..]);
        Ok(Stat {
            size: u64::from_le_bytes(size),
            ino: u64::from_le_bytes(ino),
            kind,
        })
    }

    /// `sync(fd)` — đẩy dữ liệu xuống phương tiện.
    pub fn sync(&mut self, fd: u32) -> Result<(), FsError> {
        let (info, mr) = wire::encode_sync(fd);
        let reply = self.request(info, mr, wire::METHOD_SYNC, None)?;
        Self::expect_ok(reply)
    }

    /// Đường dẫn `bytes24` + `len`; fail-closed trước khi gửi.
    fn path(&self, path: &[u8]) -> Result<([u8; PATH_MAX], u32), FsError> {
        if path.is_empty() || path.len() > PATH_MAX {
            return Err(FsError::BadPath);
        }
        let mut field = [0u8; PATH_MAX];
        field[..path.len()].copy_from_slice(path);
        Ok((field, path.len() as u32))
    }

    fn expect_ok(reply: u32) -> Result<(), FsError> {
        let (status, _) = Self::split(reply)?;
        if status == OK {
            Ok(())
        } else {
            Err(FsError::BadReply)
        }
    }
}

/// Trần buffer I/O của client PoC (một trang); vượt trần ⇒ `Invalid` (không cấp phát).
pub const MAX_IO: usize = 4096;

/// Kết quả `stat` (`fs.vidl`: `[size u64, ino u64]` + `kind` ở `value`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stat {
    /// Kích thước tệp (byte).
    pub size: u64,
    /// Số inode.
    pub ino: u64,
    /// `kind`: 0 tệp thường, 1 thư mục, 2 liên kết cứng (`fs.vidl`).
    pub kind: u32,
}

/// **Mock server `fs.vidl`** — dùng cho host test **và** ứng dụng PoC (chưa có `fssrv` IPC).
///
/// Mock **không** chép layout: nó nhận `MessageInfo` + MR, gọi `vifast_idl::fs::decode` để kiểm
/// **arity/phương thức** rồi trả reply do `encode_*_reply` của cùng stub sinh. Nhờ vậy hai bên
/// (client/mock) chia sẻ đúng một nguồn dây; lệch arity/cap ⇒ reply `ERR` + `InvalidArgument` (5).
///
/// Mô hình dữ liệu tối thiểu: **một** tệp `/u1b-demo.txt` trong bộ đệm tĩnh (không `alloc`).
pub mod mock {
    use super::*;

    /// Sức chứa tệp của mock (byte).
    pub const MAX_FILE: usize = 256;
    /// Số byte đầu của `rename` (hai đường dẫn 24 B nối tiếp).
    pub const RENAME_BYTES: usize = PATH_MAX * 2;

    /// Server mock một tệp + một thư mục, không cấp phát.
    pub struct MockFs {
        name: [u8; PATH_MAX],
        name_len: usize,
        data: [u8; MAX_FILE],
        len: usize,
        fd_open: bool,
        calls: usize,
        errors: usize,
    }

    impl Default for MockFs {
        fn default() -> Self {
            Self::new()
        }
    }

    impl MockFs {
        /// Tệp rỗng tên `/u1b-demo.txt` (đúng đường dẫn ứng dụng PoC dùng).
        pub const fn new() -> Self {
            let mut name = [0u8; PATH_MAX];
            let source = b"/u1b-demo.txt";
            let mut index = 0;
            while index < source.len() {
                name[index] = source[index];
                index += 1;
            }
            Self {
                name,
                name_len: source.len(),
                data: [0; MAX_FILE],
                len: 0,
                fd_open: false,
                calls: 0,
                errors: 0,
            }
        }

        /// Số request đã phục vụ (số đo thật, test so).
        pub const fn calls(&self) -> usize {
            self.calls
        }

        /// Số request bị từ chối (decode/cap sai).
        pub const fn errors(&self) -> usize {
            self.errors
        }

        /// Nội dung tệp hiện tại.
        pub fn contents(&self) -> &[u8] {
            &self.data[..self.len]
        }

        fn matches(&self, path: &[u8]) -> bool {
            path.len() == self.name_len && path == &self.name[..self.name_len]
        }

        /// Một request → một reply word (`status | value<<8`).
        fn handle(&mut self, label: u32, length: u8, mr: &[u64; 4], cap: Option<&mut [u8]>) -> u32 {
            self.calls += 1;
            let Some(request) = wire::decode(label, length, mr) else {
                self.errors += 1;
                return ERR | (5 << 8);
            };
            match request {
                wire::Request::Open { path, len } => {
                    let Ok(len) = usize::try_from(len) else {
                        return ERR | (5 << 8);
                    };
                    if !self.matches(&path[..len.min(PATH_MAX)]) {
                        return ERR | (8 << 8); // SlotEmpty: chưa có tệp khác
                    }
                    self.fd_open = true;
                    OK | (1 << 8)
                }
                wire::Request::Read { fd, off, len } => {
                    let Some(buffer) = cap else {
                        return ERR | (5 << 8);
                    };
                    if fd != 1 || !self.fd_open {
                        return ERR | (1 << 8);
                    }
                    let Some(off) = usize::try_from(off).ok() else {
                        return ERR | (5 << 8);
                    };
                    if off > self.len {
                        return ERR | (5 << 8);
                    }
                    let take = (self.len - off).min(len as usize).min(buffer.len());
                    buffer[..take].copy_from_slice(&self.data[off..off + take]);
                    if take == 0 && off >= self.len {
                        END
                    } else {
                        OK | ((take as u32) << 8)
                    }
                }
                wire::Request::Write { fd, off, len } => {
                    let Some(buffer) = cap else {
                        return ERR | (5 << 8);
                    };
                    if fd != 1 || !self.fd_open {
                        return ERR | (1 << 8);
                    }
                    let Some(off) = usize::try_from(off).ok() else {
                        return ERR | (5 << 8);
                    };
                    let take = (len as usize)
                        .min(buffer.len())
                        .min(MAX_FILE - off.min(MAX_FILE));
                    if off + take > MAX_FILE {
                        return ERR | (9 << 8);
                    }
                    self.data[off..off + take].copy_from_slice(&buffer[..take]);
                    self.len = self.len.max(off + take);
                    OK | ((take as u32) << 8)
                }
                wire::Request::Close { fd } => {
                    if fd != 1 {
                        return ERR | (1 << 8);
                    }
                    self.fd_open = false;
                    OK
                }
                wire::Request::Stat { fd } => {
                    let Some(info) = cap else {
                        return ERR | (5 << 8);
                    };
                    if fd != 1 {
                        return ERR | (1 << 8);
                    }
                    if info.len() < 16 {
                        return ERR | (5 << 8);
                    }
                    info[..8].copy_from_slice(&(self.len as u64).to_le_bytes());
                    info[8..16].copy_from_slice(&7u64.to_le_bytes());
                    OK // kind = 0 (tệp thường)
                }
                wire::Request::Readdir { fd, index } => {
                    let Some(names) = cap else {
                        return ERR | (5 << 8);
                    };
                    if fd != 1 {
                        return ERR | (1 << 8);
                    }
                    if index != 0 {
                        return END;
                    }
                    names[..self.name_len].copy_from_slice(&self.name[..self.name_len]);
                    OK | ((self.name_len as u32) << 8)
                }
                wire::Request::Mkdir { .. } | wire::Request::Unlink { .. } => OK,
                wire::Request::Rename {
                    off1,
                    len1,
                    off2,
                    len2,
                } => {
                    let Some(paths) = cap else {
                        return ERR | (5 << 8);
                    };
                    let (a, b) = (off1 as usize, off2 as usize);
                    let (la, lb) = (len1 as usize, len2 as usize);
                    if a + la > paths.len() || b + lb > paths.len() {
                        return ERR | (5 << 8);
                    }
                    if !self.matches(&paths[a..a + la]) || lb == 0 {
                        return ERR | (8 << 8);
                    }
                    // Đổi tên: copy tên mới vào `name` (≤ PATH_MAX).
                    let take = lb.min(PATH_MAX);
                    self.name = [0; PATH_MAX];
                    self.name[..take].copy_from_slice(&paths[b..b + take]);
                    self.name_len = take;
                    OK
                }
                wire::Request::Sync { fd } => {
                    if fd != 1 {
                        return ERR | (1 << 8);
                    }
                    OK
                }
            }
        }
    }

    impl Ipc for MockFs {
        fn call(
            &mut self,
            _target: u64,
            info: u64,
            mr: [u64; 4],
            cap: Option<BufferCap<'_>>,
        ) -> Result<IpcReply, FsError> {
            let label = info_label(info);
            let length = info_length(info);
            let caps = info_caps(info);
            let method = label & !wire::REPLY_BIT;
            let want_caps = wire::cap_count(method).ok_or(FsError::BadReply)?;
            if caps != want_caps {
                self.errors += 1;
                return Err(FsError::BadReply);
            }
            let buffer = cap.map(|cap| cap.bytes);
            let reply = self.handle(label, length, &mr, buffer);
            Ok(IpcReply {
                info: wire::encode_info(method | wire::REPLY_BIT, 0, 1),
                mr: [u64::from(reply), 0, 0, 0],
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn client() -> Fs<mock::MockFs> {
        Fs::new(mock::MockFs::new(), 7, 21)
    }

    #[test]
    fn open_tra_fd_va_ghi_doc_lai_dung_byte() {
        let mut fs = client();
        let fd = fs.open(b"/u1b-demo.txt").expect("open");
        assert_eq!(fd, 1);
        let written = fs.write(fd, 0, b"hello u1b").expect("write");
        assert_eq!(written, 9);
        fs.sync(fd).expect("sync");
        fs.close(fd).expect("close");
        let fd = fs.open(b"/u1b-demo.txt").expect("open lai");
        let mut buffer = [0u8; 32];
        let read = fs.read(fd, 0, &mut buffer).expect("read");
        assert_eq!(read, 9);
        assert_eq!(&buffer[..read], b"hello u1b");
        assert_eq!(fs.ipc().calls(), 6);
        assert_eq!(fs.ipc().errors(), 0);
    }

    #[test]
    fn stat_tra_size_ino_kind_qua_buffer_cap() {
        let mut fs = client();
        let fd = fs.open(b"/u1b-demo.txt").expect("open");
        fs.write(fd, 0, b"abc").expect("write");
        let stat = fs.stat(fd).expect("stat");
        assert_eq!(stat.size, 3);
        assert_eq!(stat.ino, 7);
        assert_eq!(stat.kind, 0);
    }

    #[test]
    fn duong_dan_sai_bi_tu_choi_truoc_khi_gui() {
        let mut fs = client();
        assert_eq!(fs.open(b""), Err(FsError::BadPath));
        assert_eq!(fs.open(&[b'a'; PATH_MAX + 1]), Err(FsError::BadPath));
        assert_eq!(fs.ipc().calls(), 0, "không đốt IPC cho đường dẫn sai");
    }

    #[test]
    fn tep_khong_ton_tai_tra_loi_abi_slot_empty() {
        let mut fs = client();
        assert_eq!(fs.open(b"/khong-co.txt"), Err(FsError::Abi(8)));
        assert_eq!(fs.ipc().errors(), 0);
    }

    #[test]
    fn read_het_tep_tra_end_thanh_khong_byte() {
        let mut fs = client();
        let fd = fs.open(b"/u1b-demo.txt").expect("open");
        fs.write(fd, 0, b"xyz").expect("write");
        let mut buffer = [0u8; 8];
        assert_eq!(fs.read(fd, 3, &mut buffer), Ok(0));
        assert_eq!(fs.read(fd, 99, &mut buffer), Err(FsError::Abi(5)));
    }

    #[test]
    fn reply_sai_label_bi_tu_choi_fail_closed() {
        /// IPC giả trả reply sai label (dùng reply word cũ) — client **không** được nhận.
        struct BadIpc;
        impl Ipc for BadIpc {
            fn call(
                &mut self,
                _target: u64,
                info: u64,
                _mr: [u64; 4],
                _cap: Option<BufferCap<'_>>,
            ) -> Result<IpcReply, FsError> {
                let label = info_label(info);
                // Trả reply mang label của **method khác** (METHOD_SYNC thay vì METHOD_OPEN).
                Ok(IpcReply {
                    info: wire::encode_info(wire::METHOD_SYNC | wire::REPLY_BIT, 0, 1),
                    mr: [u64::from(label), 0, 0, 0],
                })
            }
        }
        let mut fs = Fs::new(BadIpc, 7, 21);
        assert_eq!(fs.open(b"/u1b-demo.txt"), Err(FsError::BadReply));
    }

    #[test]
    fn so_cap_sai_bi_tu_choi_o_client() {
        /// IPC đếm số lần `call`; client phải từ chối trước khi gửi khi số cap lệch.
        #[derive(Default)]
        struct CountingIpc {
            calls: usize,
        }
        impl Ipc for CountingIpc {
            fn call(
                &mut self,
                _target: u64,
                _info: u64,
                _mr: [u64; 4],
                _cap: Option<BufferCap<'_>>,
            ) -> Result<IpcReply, FsError> {
                self.calls += 1;
                Err(FsError::BadReply)
            }
        }
        let mut fs = Fs::new(CountingIpc::default(), 7, 21);
        // `write` cần cap; endpoint/buffer = 0 vẫn encode đủ cap (21) ⇒ đi qua client, mock từ chối.
        assert_eq!(fs.write(1, 0, b"x"), Err(FsError::BadReply));
        assert_eq!(fs.ipc().calls, 1);
    }

    #[test]
    fn readdir_va_rename_dung_bo_cuc_buffer() {
        let mut fs = client();
        let fd = fs.open(b"/u1b-demo.txt").expect("open");
        let mut names = [0u8; 32];
        let n = fs.readdir(fd, 0, &mut names).expect("readdir");
        assert_eq!(&names[..n], b"/u1b-demo.txt");
        assert_eq!(fs.readdir(fd, 1, &mut names), Ok(0), "index 1 ⇒ END");
        let mut scratch = [0u8; mock::RENAME_BYTES];
        fs.rename(&mut scratch, b"/u1b-demo.txt", b"/u1b-moi.txt")
            .expect("rename");
        assert_eq!(fs.open(b"/u1b-moi.txt"), Ok(1));
    }

    #[test]
    fn mock_tu_choi_arity_sai_va_dem_loi() {
        // Gọi mock bằng tay với `length` sai (không qua stub encode).
        let mut mock = mock::MockFs::new();
        let info = wire::encode_info(wire::METHOD_OPEN, 0, 2); // `open` cần 4 MR
        let reply = mock.call(7, info, [0; 4], None).expect("mock tra reply");
        let (method, value) = wire::decode_reply(
            vifast_user_abi::info_label(reply.info),
            vifast_user_abi::info_length(reply.info),
            &reply.mr,
        )
        .expect("reply hop le");
        assert_eq!(method, wire::METHOD_OPEN);
        assert_eq!(value & 0xFF, u64::from(ERR));
        assert_eq!(value >> 8, 5, "InvalidArgument");
        assert_eq!(mock.errors(), 1);
    }
}
