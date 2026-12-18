// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-741`** — đường `Files` **có cấu trúc** trên `fs.vidl` (`fssrv`), thay vì parse text shell.
//!
//! # Vì sao có tệp này
//!
//! `KT-822` dựng File Manager guest bằng lệnh shell (`ls`/`cat`/`write`/`rm`/`mv`) và đọc lại
//! marker text trên console. Cách đó bị chặn bởi `MAX_LINE = 64` của shell, không có `kind`/`size`
//! thật (chỉ suy từ marker `ls`), và mỗi lần đổi cây lại phải chạy một lệnh shell. `KT-741` mở
//! đường semantic: thao tác tệp đi qua **10 method `fs.vidl`** (`open`/`read`/`write`/`close`/
//! `mkdir`/`unlink`/`rename`/`readdir`/`stat`/`sync`) — không thêm method nào, **0 sửa `spec/`**.
//!
//! # Tầng nào ở đâu
//!
//! ```text
//! UI (gateway-core)  ── FsRequest (List/Read/Write/Mkdir/Remove/Rename) ──► FsSink
//!                                                                             │ (adapter: guest uigw / hub)
//! FilesService<B: FsVidl>  ── list_dir/read_file/write_file/mkdir/remove/rename/sync_all
//!         │
//!         ▼ trait FsVidl (đúng 10 method fs.vidl, reply `status | value<<8`)
//!   user/uigw (IPC `Call` + `vifast_idl::fs` encode/decode tới fssrv)  |  test: fssrv thật (`user/fssrv/tests/kt741_structured.rs`)
//! ```
//!
//! `FilesService` **không** tự bịa dữ liệu: mọi câu trả lời đến từ `fs.vidl`; lỗi giữ nguyên
//! `status` và mã ABI (`FsError::Abi(code)`). Hai điểm phải ghi vì `fs.vidl` v1 không nói:
//!
//! * **`open` = O_CREAT** (`server.rs` của `fssrv`): đọc/stat một đường dẫn không được phép tạo
//!   tệp rỗng — [`FilesService`] kiểm tên trong thư mục cha qua `readdir` **trước** khi `open`
//!   (`open_existing`), nên `read_file("/khong-co")` trả `Abi(SlotEmpty=8)` và không để lại rác.
//! * **`write` không truncate**: ghi đè ngắn hơn mà chỉ `open`+`write` sẽ để lại đuôi cũ. Ghi đè
//!   "như `save`" = `unlink` (bỏ qua `SlotEmpty`) + `open` (tạo mới) + `write` theo chunk
//!   [`IO_CHUNK`] + `sync(fd)` + `close(fd)` — đúng ngữ nghĩa `save` của File Manager, không cần
//!   `O_TRUNC`/method mới.
//! * **Đường dẫn nội tuyến `bytes24`**: `open`/`mkdir`/`unlink` chỉ mang tối đa 24 byte đường dẫn
//!   (không phải `MAX_PATH = 128` của `vifast-fs`). [`FilesService`] fail-closed `PathTooLong`
//!   trước khi gọi backend thay vì cắt ngầm; nới giới hạn này là **đề xuất `fs.vidl` v2** cho
//!   Lead (xem báo cáo `KT-741`), không tự sửa `spec/`.
//!
//! # Ai dùng
//!
//! * `DemoWorkspace`/`LiveGuestWorkspace` (host): khi có [`FsSink`], thao tác `Files (guest)` gửi
//!   [`FsRequest`] có cấu trúc; không có sink ⇒ đường shell cũ (`KT-822`) giữ nguyên.
//! * `user/uigw` (guest, dự kiến): cài [`FsVidl`] bằng `Call(FS_EP)` + `vifast_idl::fs` và gọi
//!   [`FilesService`]; không phụ thuộc `std`.
//!
//! `#![no_std] + alloc`, 0 `unsafe`, 0 phụ thuộc ngoài.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

/// `status` thành công (`fs.vidl`).
pub const STATUS_OK: u32 = 0;
/// `status` hết entry/hết tệp (`fs.vidl`).
pub const STATUS_END: u32 = 1;
/// `status` lỗi; mã ABI ở byte 1 (`fs.vidl`).
pub const STATUS_ERR: u32 = 2;
/// `status` dịch vụ FS chưa sẵn sàng (`fs.vidl`).
pub const STATUS_NOFS: u32 = 3;

/// `kind` của `fs.vidl::stat`: tệp thường.
pub const KIND_FILE: u32 = 0;
/// `kind` của `fs.vidl::stat`: thư mục.
pub const KIND_DIR: u32 = 1;
/// `kind` của `fs.vidl::stat`: liên kết (symlink hoặc tệp `nlink > 1`).
pub const KIND_LINK: u32 = 2;

/// Mã ABI `SlotEmpty` (8) — `NotFound` của `fssrv` (`spec/abi.toml [error]`).
pub const ABI_SLOT_EMPTY: u32 = 8;
/// Mã ABI `WrongObjectType` (2) — đọc thư mục như tệp / ngược lại.
pub const ABI_WRONG_OBJECT_TYPE: u32 = 2;

/// Trần đường dẫn nội tuyến của `fs.vidl` (`bytes24` cho `open`/`mkdir`/`unlink`).
pub const MAX_PATH_BYTES: usize = 24;
/// Trần một tên của FS v3 (`MAX_NAME = 28`; `readdir` đòi buffer ≥ ngần này).
pub const MAX_NAME_BYTES: usize = 28;
/// Cỡ một lượt đọc/ghi dữ liệu: bằng `MAX_IO = 512` của `fs::MAX_IO` (client `fs.vidl` thật).
pub const IO_CHUNK: usize = 512;
/// Cỡ bản ghi `stat` (`[size u64, ino u64]` little-endian, đúng `fs.vidl`).
pub const STAT_BYTES: usize = 16;
/// Trần chỉ số `readdir` quét một thư mục (fail-closed, chống vòng lặp vô hạn).
const MAX_READDIR_INDEX: u32 = 4096;
/// Trần số entry một lần `list_dir`.
const MAX_ENTRIES: usize = 1024;

/// Loại một mục trên FS guest (đúng ba `kind` của `fs.vidl::stat`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FsKind {
    File,
    Dir,
    Link,
}

impl FsKind {
    /// Mã `kind` trên dây (`stat`): 0/1/2.
    pub const fn code(self) -> u32 {
        match self {
            FsKind::File => KIND_FILE,
            FsKind::Dir => KIND_DIR,
            FsKind::Link => KIND_LINK,
        }
    }

    /// Đổi mã `kind` của `stat`; mã lạ ⇒ `None` (fail-closed, không đoán).
    pub const fn from_code(code: u32) -> Option<Self> {
        match code {
            KIND_FILE => Some(FsKind::File),
            KIND_DIR => Some(FsKind::Dir),
            KIND_LINK => Some(FsKind::Link),
            _ => None,
        }
    }

    /// Ký tự loại của File Manager guest (`f`/`d`/`l` — cùng nhãn với `KT-822`).
    pub const fn ui_char(self) -> char {
        match self {
            FsKind::File => 'f',
            FsKind::Dir => 'd',
            FsKind::Link => 'l',
        }
    }
}

/// Một mục trong thư mục do `list_dir` trả về (tên + đường dẫn tuyệt đối + `kind`/`size`/`ino`
/// đọc từ `stat` thật, không suy từ text).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FsEntry {
    pub name: String,
    /// Đường dẫn tuyệt đối (`join_path(parent, name)`).
    pub path: String,
    pub kind: FsKind,
    pub size: u64,
    pub ino: u64,
}

/// Kết quả `stat_path` (một tệp/thư mục theo đường dẫn).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FsStat {
    pub kind: FsKind,
    pub size: u64,
    pub ino: u64,
}

/// Lỗi của lớp Files có cấu trúc — giữ nguyên `status`/mã ABI của `fs.vidl`, không đoán.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FsError {
    /// `status = ERR` (2), mã lỗi ABI ở byte 1.
    Abi(u32),
    /// `status = NOFS` (3): `fssrv` chưa sẵn sàng.
    NoFs,
    /// `status = END` (1) ở chỗ không chờ `END`.
    End,
    /// Reply sai bố cục (fd = 0, `kind` lạ, thiếu byte, …).
    Protocol,
    /// Đường dẫn không bắt đầu `/`, chứa `.`/`..`/`//`/NUL/xuống dòng, hoặc `/` cho thao tác tệp.
    BadPath,
    /// Đường dẫn dài hơn `bytes24` ([`MAX_PATH_BYTES`]) của `fs.vidl` v1 — fail-closed.
    PathTooLong,
    /// Tệp lớn hơn trần `max_bytes` người gọi cho phép.
    TooLarge,
    /// Quét `readdir` vượt trần (`MAX_READDIR_INDEX`/`MAX_ENTRIES`).
    TooManyEntries,
}

impl FsError {
    /// Thông báo người đọc được (tiếng Việt, không chứa số đo bịa).
    pub fn describe(self) -> String {
        match self {
            FsError::Abi(code) => format!("fssrv trả lỗi ABI ma={code}"),
            FsError::NoFs => String::from("fssrv chưa sẵn sàng (NOFS)"),
            FsError::End => String::from("fssrv trả END ngoài chỗ chờ"),
            FsError::Protocol => String::from("reply fssrv sai bố cục"),
            FsError::BadPath => String::from("đường dẫn không hợp lệ (cần tuyệt đối, không ..//)"),
            FsError::PathTooLong => format!(
                "đường dẫn dài hơn {} byte — fs.vidl v1 chỉ mang bytes24",
                MAX_PATH_BYTES
            ),
            FsError::TooLarge => String::from("tệp lớn hơn trần đọc cho phép"),
            FsError::TooManyEntries => String::from("thư mục vượt trần entry của lớp Files"),
        }
    }
}

/// `status` (byte 0) của reply `fs.vidl` (`status | value << 8`).
pub const fn status_of(reply: u32) -> u32 {
    reply & 0xFF
}

/// `value` 24 bit (byte 1..3) của reply `fs.vidl`.
pub const fn value_of(reply: u32) -> u32 {
    (reply >> 8) & 0x00FF_FFFF
}

/// Đổi reply lỗi của `fs.vidl` thành [`FsError`]; reply OK ở chỗ gọi phải tự kiểm trước.
fn error_of(reply: u32) -> FsError {
    match status_of(reply) {
        STATUS_ERR => FsError::Abi((reply >> 8) & 0xFF),
        STATUS_NOFS => FsError::NoFs,
        STATUS_END => FsError::End,
        _ => FsError::Protocol,
    }
}

/// **Hợp đồng 10 method `fs.vidl`** (v1) mà lớp Files cần — đúng chữ ký/ngữ nghĩa dây.
///
/// Mỗi hàm trả `u32` = `status | value << 8` như `spec/protocols/fs.vidl` và `fssrv`:
/// `open` → `OK | fd << 8`; `read`/`write` → `OK | bytes << 8`; `readdir` → `OK | len << 8`
/// (`OK | 0` cho ô trống, `END` khi hết); `stat` → `OK | kind << 8` và ghi `[size, ino]` LE vào
/// `info`; `sync`/`close`/`mkdir`/`unlink`/`rename` → `OK`/lỗi.
///
/// Buffer `read`/`write`/`readdir`/`stat`/`rename` là **buffer cap của người gọi** (`&mut [u8]`
/// truyền vào) — đúng quy ước `fs.vidl`. Adapter guest (`user/uigw`) hiện thực trait này bằng
/// `Call(FS_EP)` + `vifast_idl::fs`; test host dùng `FsServer` thật hoặc `wire::handle`.
pub trait FsVidl {
    /// `open(path)` — tạo tệp nếu chưa có (O_CREAT, `fs.vidl` v1).
    fn open(&mut self, path: &[u8]) -> u32;
    /// `read(fd, off, len = buf.len())` vào `buf`.
    fn read(&mut self, fd: u32, off: u64, buf: &mut [u8]) -> u32;
    /// `write(fd, off, buf)` từ `buf`.
    fn write(&mut self, fd: u32, off: u64, buf: &[u8]) -> u32;
    /// `close(fd)`.
    fn close(&mut self, fd: u32) -> u32;
    /// `mkdir(path)` (idempotent, `fs.vidl`).
    fn mkdir(&mut self, path: &[u8]) -> u32;
    /// `unlink(path)`.
    fn unlink(&mut self, path: &[u8]) -> u32;
    /// `rename(from, to)` (hai đường dẫn trong buffer `paths`, ở trait này là hai slice).
    fn rename(&mut self, from: &[u8], to: &[u8]) -> u32;
    /// `readdir(fd, index)` — tên ghi vào `name`, trả `OK | len << 8` / `OK | 0` / `END`.
    fn readdir(&mut self, fd: u32, index: u32, name: &mut [u8]) -> u32;
    /// `stat(fd)` — `[size u64, ino u64]` LE vào `info`, trả `OK | kind << 8`.
    fn stat(&mut self, fd: u32, info: &mut [u8; STAT_BYTES]) -> u32;
    /// `sync(fd)`.
    fn sync(&mut self, fd: u32) -> u32;

    /// **`KT-843`** (`DM-06`) — `generation()` chỉ đọc (method id 10 append-only của `fs.vidl`):
    /// `Some(gen)` khi backend có bộ đếm thế hệ (fssrv thật), `None` cho mock/backend cũ.
    /// **Không** bắt buộc hiện thực ⇒ mọi mock hiện có giữ nguyên biên dịch.
    fn generation(&mut self) -> Option<u64> {
        None
    }
}

/// Kiểm một đường dẫn tuyệt đối trước khi đưa xuống `fs.vidl` (fail-closed, không cắt ngầm).
///
/// * bắt đầu `/`, dài ≤ [`MAX_PATH_BYTES`] byte (trần `bytes24`), không NUL/`\n`/`\r`;
/// * `allow_root = false` từ chối `/` (thao tác trên tệp);
/// * mỗi thành phần khác rỗng, không `.`/`..`, dài ≤ [`MAX_NAME_BYTES`] byte; không `//`, không
///   dấu `/` cuối (trừ gốc `/`).
pub fn check_path(path: &str, allow_root: bool) -> Result<(), FsError> {
    let bytes = path.as_bytes();
    if bytes.is_empty() || bytes[0] != b'/' {
        return Err(FsError::BadPath);
    }
    if bytes.len() > MAX_PATH_BYTES {
        return Err(FsError::PathTooLong);
    }
    if bytes.iter().any(|&b| b == 0 || b == b'\n' || b == b'\r') {
        return Err(FsError::BadPath);
    }
    if path == "/" {
        return if allow_root {
            Ok(())
        } else {
            Err(FsError::BadPath)
        };
    }
    for comp in path[1..].split('/') {
        if comp.is_empty() || comp == "." || comp == ".." {
            return Err(FsError::BadPath);
        }
        if comp.len() > MAX_NAME_BYTES {
            return Err(FsError::PathTooLong);
        }
    }
    Ok(())
}

/// Nối `parent` + `name` thành đường dẫn tuyệt đối (gốc `/` không nhân đôi dấu `/`).
pub fn join_path(parent: &str, name: &str) -> String {
    if name.starts_with('/') {
        return String::from(name);
    }
    let base = parent.trim_end_matches('/');
    if base.is_empty() {
        format!("/{name}")
    } else {
        format!("{base}/{name}")
    }
}

/// Thư mục cha của một đường dẫn tuyệt đối (`/` với gốc và với tên cấp 1).
pub fn parent_of(path: &str) -> String {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        return String::from("/");
    }
    match trimmed.rfind('/') {
        Some(0) | None => String::from("/"),
        Some(i) => String::from(&trimmed[..i]),
    }
}

/// Tên (thành phần cuối) của một đường dẫn tuyệt đối (`"/"` ⇒ `""`).
pub fn base_name(path: &str) -> &str {
    let trimmed = path.trim_end_matches('/');
    match trimmed.rfind('/') {
        Some(i) => &trimmed[i + 1..],
        None => trimmed,
    }
}

/// **Files semantic trên `fs.vidl`** — thao tác mức File Manager dựng trên đúng 10 method
/// `open`/`read`/`write`/`close`/`mkdir`/`unlink`/`rename`/`readdir`/`stat`/`sync`.
///
/// Không giữ trạng thái fd giữa các lời gọi (mỗi thao tác mở/đóng fd của riêng nó, kể cả khi
/// lỗi giữa chừng — không rò bảng fd tĩnh 16 ô của `fssrv`).
pub struct FilesService<B: FsVidl> {
    backend: B,
}

impl<B: FsVidl> FilesService<B> {
    pub fn new(backend: B) -> Self {
        Self { backend }
    }

    pub fn backend(&self) -> &B {
        &self.backend
    }

    pub fn backend_mut(&mut self) -> &mut B {
        &mut self.backend
    }

    pub fn into_backend(self) -> B {
        self.backend
    }

    /// **`KT-843`** — đọc bộ đếm thế hệ của backend (1 IPC/lần poll; `None` nếu backend cũ).
    pub fn generation(&mut self) -> Option<u64> {
        self.backend.generation()
    }

    fn close_quiet(&mut self, fd: u32) {
        let _ = self.backend.close(fd);
    }

    fn open_fd(&mut self, path: &str, allow_root: bool) -> Result<u32, FsError> {
        check_path(path, allow_root)?;
        let reply = self.backend.open(path.as_bytes());
        if status_of(reply) != STATUS_OK {
            return Err(error_of(reply));
        }
        let fd = value_of(reply);
        if fd == 0 {
            return Err(FsError::Protocol);
        }
        Ok(fd)
    }

    /// Mở một đường dẫn **đã tồn tại** mà không kích hoạt O_CREAT của `fs.vidl::open`: quét tên
    /// trong thư mục cha qua `readdir` trước. Thiếu ⇒ `Abi(SlotEmpty=8)`, không tạo tệp rỗng.
    fn open_existing(&mut self, path: &str) -> Result<u32, FsError> {
        check_path(path, false)?;
        // **`KT-842`** — cắt `parent`/`name` bằng **slice** của `path` (0 cấp phát): bản cũ
        // gọi `parent_of` (String `"/"` = 1 B) ⇒ mỗi lần Editor mở tệp rò 1 B bump heap.
        let Some(slash) = path.rfind('/') else {
            return Err(FsError::BadPath);
        };
        let name = &path[slash + 1..];
        if name.is_empty() {
            return Err(FsError::BadPath);
        }
        let parent = if slash == 0 { "/" } else { &path[..slash] };
        let dir = self.open_fd(parent, true)?;
        let mut found = false;
        let mut index: u32 = 0;
        let mut buf = [0u8; MAX_NAME_BYTES];
        loop {
            if index > MAX_READDIR_INDEX {
                self.close_quiet(dir);
                return Err(FsError::TooManyEntries);
            }
            let reply = self.backend.readdir(dir, index, &mut buf);
            match status_of(reply) {
                STATUS_END => break,
                STATUS_OK => {
                    let len = value_of(reply) as usize;
                    if len == 0 {
                        index += 1;
                        continue;
                    }
                    if len > buf.len() {
                        self.close_quiet(dir);
                        return Err(FsError::Protocol);
                    }
                    if &buf[..len] == name.as_bytes() {
                        found = true;
                        break;
                    }
                }
                _ => {
                    self.close_quiet(dir);
                    return Err(error_of(reply));
                }
            }
            index += 1;
        }
        self.close_quiet(dir);
        if !found {
            return Err(FsError::Abi(ABI_SLOT_EMPTY));
        }
        self.open_fd(path, false)
    }

    fn stat_fd(&mut self, fd: u32) -> Result<FsStat, FsError> {
        let mut info = [0u8; STAT_BYTES];
        let reply = self.backend.stat(fd, &mut info);
        if status_of(reply) != STATUS_OK {
            return Err(error_of(reply));
        }
        let kind = FsKind::from_code(value_of(reply)).ok_or(FsError::Protocol)?;
        let mut size_bytes = [0u8; 8];
        let mut ino_bytes = [0u8; 8];
        size_bytes.copy_from_slice(&info[..8]);
        ino_bytes.copy_from_slice(&info[8..16]);
        Ok(FsStat {
            kind,
            size: u64::from_le_bytes(size_bytes),
            ino: u64::from_le_bytes(ino_bytes),
        })
    }

    /// `list_dir(path)` — `open` thư mục → `readdir` từng slot → `open`+`stat`+`close` từng tên.
    /// Trả tên, đường dẫn đầy đủ, `kind`, `size`, `ino` **thật**; bỏ `.`/`..` nếu FS có trả.
    pub fn list_dir(&mut self, path: &str) -> Result<Vec<FsEntry>, FsError> {
        check_path(path, true)?;
        let dir = self.open_fd(path, true)?;
        let mut names: Vec<String> = Vec::new();
        let mut index: u32 = 0;
        let mut buf = [0u8; MAX_NAME_BYTES];
        loop {
            if index > MAX_READDIR_INDEX || names.len() >= MAX_ENTRIES {
                self.close_quiet(dir);
                return Err(FsError::TooManyEntries);
            }
            let reply = self.backend.readdir(dir, index, &mut buf);
            match status_of(reply) {
                STATUS_END => break,
                STATUS_OK => {
                    let len = value_of(reply) as usize;
                    if len > buf.len() {
                        self.close_quiet(dir);
                        return Err(FsError::Protocol);
                    }
                    if len > 0 {
                        let name = core::str::from_utf8(&buf[..len]).map_err(|_| {
                            // Tên không phải UTF-8: UI chuỗi không biểu diễn được — fail-closed,
                            // không thay byte (thay byte sẽ ghi/đọc nhầm tệp).
                            FsError::Protocol
                        });
                        let name = match name {
                            Ok(n) => n,
                            Err(e) => {
                                self.close_quiet(dir);
                                return Err(e);
                            }
                        };
                        if name != "." && name != ".." {
                            names.push(String::from(name));
                        }
                    }
                }
                _ => {
                    self.close_quiet(dir);
                    return Err(error_of(reply));
                }
            }
            index += 1;
        }
        self.close_quiet(dir);

        let mut entries = Vec::with_capacity(names.len());
        for name in names {
            let child = join_path(path, &name);
            let fd = self.open_fd(&child, false)?;
            let stat = match self.stat_fd(fd) {
                Ok(s) => s,
                Err(e) => {
                    self.close_quiet(fd);
                    return Err(e);
                }
            };
            self.close_quiet(fd);
            entries.push(FsEntry {
                name,
                path: child,
                kind: stat.kind,
                size: stat.size,
                ino: stat.ino,
            });
        }
        Ok(entries)
    }

    /// **`KT-843`** — như [`list_dir`](Self::list_dir) nhưng **tái dùng** `out` (Vec + từng
    /// `String`) để refresh Files định kỳ không cấp phát trên bump heap: danh sách không đổi
    /// (cùng tên, cùng độ dài) ⇒ **0 B** cấp phát (chỉ `clear`/`push_str` trong capacity cũ).
    pub fn list_dir_into(&mut self, path: &str, out: &mut Vec<FsEntry>) -> Result<(), FsError> {
        check_path(path, true)?;
        let dir = self.open_fd(path, true)?;
        let mut index: u32 = 0;
        let mut count: usize = 0;
        let mut buf = [0u8; MAX_NAME_BYTES];
        loop {
            if index > MAX_READDIR_INDEX || count >= MAX_ENTRIES {
                self.close_quiet(dir);
                return Err(FsError::TooManyEntries);
            }
            let reply = self.backend.readdir(dir, index, &mut buf);
            match status_of(reply) {
                STATUS_END => break,
                STATUS_OK => {
                    let len = value_of(reply) as usize;
                    if len > buf.len() {
                        self.close_quiet(dir);
                        return Err(FsError::Protocol);
                    }
                    if len > 0 {
                        let name = core::str::from_utf8(&buf[..len]).map_err(|_| FsError::Protocol);
                        let name = match name {
                            Ok(name) => name,
                            Err(error) => {
                                self.close_quiet(dir);
                                return Err(error);
                            }
                        };
                        if name != "." && name != ".." {
                            if count < out.len() {
                                let entry = &mut out[count];
                                entry.name.clear();
                                entry.name.push_str(name);
                            } else {
                                out.push(FsEntry {
                                    name: String::from(name),
                                    path: String::new(),
                                    kind: FsKind::File,
                                    size: 0,
                                    ino: 0,
                                });
                            }
                            count += 1;
                        }
                    }
                }
                _ => {
                    self.close_quiet(dir);
                    return Err(error_of(reply));
                }
            }
            index += 1;
        }
        self.close_quiet(dir);
        out.truncate(count);

        // Lượt 2: dựng đường dẫn trong chính `entry.path` (tái dùng capacity) + `open`/`stat`.
        let base = path.trim_end_matches('/');
        for index in 0..count {
            {
                let entry = &mut out[index];
                entry.path.clear();
                entry.path.push_str(base);
                entry.path.push('/');
                entry.path.push_str(&entry.name);
            }
            let fd = self.open_fd(&out[index].path, false)?;
            let stat = match self.stat_fd(fd) {
                Ok(stat) => stat,
                Err(error) => {
                    self.close_quiet(fd);
                    return Err(error);
                }
            };
            self.close_quiet(fd);
            out[index].kind = stat.kind;
            out[index].size = stat.size;
            out[index].ino = stat.ino;
        }
        Ok(())
    }

    /// `read_file(path, max_bytes)` — từ chối thư mục, từ chối tệp > `max_bytes` **trước** khi
    /// đọc; đọc theo chunk `IO_CHUNK` tới hết `size`; đóng fd kể cả khi lỗi.
    pub fn read_file(&mut self, path: &str, max_bytes: usize) -> Result<Vec<u8>, FsError> {
        check_path(path, false)?;
        let fd = self.open_existing(path)?;
        let stat = match self.stat_fd(fd) {
            Ok(s) => s,
            Err(e) => {
                self.close_quiet(fd);
                return Err(e);
            }
        };
        if stat.kind == FsKind::Dir {
            self.close_quiet(fd);
            return Err(FsError::Abi(ABI_WRONG_OBJECT_TYPE));
        }
        if stat.size > max_bytes as u64 {
            self.close_quiet(fd);
            return Err(FsError::TooLarge);
        }
        let mut out: Vec<u8> = Vec::with_capacity(stat.size as usize);
        let mut off: u64 = 0;
        let mut buf = [0u8; IO_CHUNK];
        let mut error: Option<FsError> = None;
        while off < stat.size {
            let want = core::cmp::min(IO_CHUNK as u64, stat.size - off) as usize;
            let reply = self.backend.read(fd, off, &mut buf[..want]);
            match status_of(reply) {
                STATUS_OK => {
                    let n = value_of(reply) as usize;
                    if n == 0 || n > want {
                        // Không tiến triển: dừng, trả đúng byte đã đọc được (không treo vòng lặp).
                        break;
                    }
                    out.extend_from_slice(&buf[..n]);
                    off += n as u64;
                }
                STATUS_END => break,
                _ => {
                    error = Some(error_of(reply));
                    break;
                }
            }
        }
        self.close_quiet(fd);
        match error {
            Some(e) => Err(e),
            None => Ok(out),
        }
    }

    /// `read_prefix(path, max_bytes)` — như [`Self::read_file`] nhưng **không** từ chối tệp lớn:
    /// đọc tối đa `max_bytes` byte đầu. Dùng cho Preview/UI (không cấp phát theo toàn bộ tệp).
    pub fn read_prefix(&mut self, path: &str, max_bytes: usize) -> Result<Vec<u8>, FsError> {
        check_path(path, false)?;
        let fd = self.open_existing(path)?;
        let stat = match self.stat_fd(fd) {
            Ok(s) => s,
            Err(e) => {
                self.close_quiet(fd);
                return Err(e);
            }
        };
        if stat.kind == FsKind::Dir {
            self.close_quiet(fd);
            return Err(FsError::Abi(ABI_WRONG_OBJECT_TYPE));
        }
        let limit = core::cmp::min(stat.size, max_bytes as u64);
        let mut out: Vec<u8> = Vec::with_capacity(limit as usize);
        let mut off: u64 = 0;
        let mut buf = [0u8; IO_CHUNK];
        let mut error: Option<FsError> = None;
        while off < limit {
            let want = core::cmp::min(IO_CHUNK as u64, limit - off) as usize;
            let reply = self.backend.read(fd, off, &mut buf[..want]);
            match status_of(reply) {
                STATUS_OK => {
                    let n = value_of(reply) as usize;
                    if n == 0 || n > want {
                        break;
                    }
                    out.extend_from_slice(&buf[..n]);
                    off += n as u64;
                }
                STATUS_END => break,
                _ => {
                    error = Some(error_of(reply));
                    break;
                }
            }
        }
        self.close_quiet(fd);
        match error {
            Some(e) => Err(e),
            None => Ok(out),
        }
    }

    /// **`KT-842`** — như [`Self::read_prefix`] nhưng **không cấp phát**: đọc tệp vào buffer do
    /// người gọi cấp (`0` alloc — đường Editor của `GuestDesktop` trên bump heap 64 KiB).
    ///
    /// Tệp lớn hơn `buf.len()` ⇒ `Err(FsError::TooLarge)` **trước** khi đọc (fail-closed: Editor
    /// không bao giờ cắt ngầm nội dung rồi ghi đè lại tệp ngắn hơn). Trả số byte đã đọc.
    pub fn read_file_into(&mut self, path: &str, buf: &mut [u8]) -> Result<usize, FsError> {
        check_path(path, false)?;
        let fd = self.open_existing(path)?;
        let stat = match self.stat_fd(fd) {
            Ok(s) => s,
            Err(e) => {
                self.close_quiet(fd);
                return Err(e);
            }
        };
        if stat.kind == FsKind::Dir {
            self.close_quiet(fd);
            return Err(FsError::Abi(ABI_WRONG_OBJECT_TYPE));
        }
        if stat.size > buf.len() as u64 {
            self.close_quiet(fd);
            return Err(FsError::TooLarge);
        }
        let want_total = stat.size as usize;
        let mut off = 0usize;
        let mut error: Option<FsError> = None;
        while off < want_total {
            let want = core::cmp::min(IO_CHUNK, want_total - off);
            let reply = self.backend.read(fd, off as u64, &mut buf[off..off + want]);
            match status_of(reply) {
                STATUS_OK => {
                    let n = value_of(reply) as usize;
                    if n == 0 || n > want {
                        break;
                    }
                    off += n;
                }
                STATUS_END => break,
                _ => {
                    error = Some(error_of(reply));
                    break;
                }
            }
        }
        self.close_quiet(fd);
        match error {
            Some(e) => Err(e),
            None => Ok(off),
        }
    }

    /// `write_file(path, data, sync)` — **ghi đè** tệp (đúng ngữ nghĩa `save`): `unlink` (bỏ qua
    /// `SlotEmpty`) + `open` (tạo mới) + `write` chunk + (tuỳ chọn) `sync(fd)` + `close(fd)`.
    /// `data` rỗng ⇒ tệp rỗng (truncate). Lỗi giữa chừng vẫn đóng fd, không rò fd của `fssrv`.
    pub fn write_file(&mut self, path: &str, data: &[u8], sync: bool) -> Result<usize, FsError> {
        check_path(path, false)?;
        let reply = self.backend.unlink(path.as_bytes());
        match status_of(reply) {
            STATUS_OK | STATUS_END => {}
            STATUS_ERR if value_of(reply) == ABI_SLOT_EMPTY => {}
            _ => return Err(error_of(reply)),
        }
        let fd = self.open_fd(path, false)?;
        let mut off: usize = 0;
        let mut error: Option<FsError> = None;
        while off < data.len() {
            let end = core::cmp::min(off + IO_CHUNK, data.len());
            let chunk = &data[off..end];
            let reply = self.backend.write(fd, off as u64, chunk);
            match status_of(reply) {
                STATUS_OK => {
                    let n = value_of(reply) as usize;
                    if n == 0 || n > chunk.len() {
                        error = Some(FsError::Protocol);
                        break;
                    }
                    off += n;
                }
                _ => {
                    error = Some(error_of(reply));
                    break;
                }
            }
        }
        if error.is_none() && sync {
            let reply = self.backend.sync(fd);
            if status_of(reply) != STATUS_OK {
                error = Some(error_of(reply));
            }
        }
        let closed = self.backend.close(fd);
        if error.is_none() && status_of(closed) != STATUS_OK {
            error = Some(error_of(closed));
        }
        match error {
            Some(e) => Err(e),
            None => Ok(off),
        }
    }

    /// `mkdir(path)` — idempotent theo `fs.vidl` (đã là thư mục ⇒ OK; là tệp ⇒ `SlotOccupied` 7).
    pub fn mkdir(&mut self, path: &str) -> Result<(), FsError> {
        check_path(path, false)?;
        let reply = self.backend.mkdir(path.as_bytes());
        if status_of(reply) != STATUS_OK {
            return Err(error_of(reply));
        }
        Ok(())
    }

    /// `remove(path)` — `unlink` (thư mục còn con ⇒ `Abi(Busy=14)` từ `fssrv`).
    pub fn remove(&mut self, path: &str) -> Result<(), FsError> {
        check_path(path, false)?;
        let reply = self.backend.unlink(path.as_bytes());
        if status_of(reply) != STATUS_OK {
            return Err(error_of(reply));
        }
        Ok(())
    }

    /// `rename(from, to)` — đổi tên/đổi chỗ; chưa có `from` ⇒ `Abi(SlotEmpty=8)`.
    pub fn rename(&mut self, from: &str, to: &str) -> Result<(), FsError> {
        check_path(from, false)?;
        check_path(to, false)?;
        let reply = self.backend.rename(from.as_bytes(), to.as_bytes());
        if status_of(reply) != STATUS_OK {
            return Err(error_of(reply));
        }
        Ok(())
    }

    /// `sync_all()` — mở gốc `/` rồi `sync(fd)` + `close(fd)` (barrier bền vững của `fssrv`:
    /// `Fs::fsync` + `dev.flush`; `fs.vidl` không có method sync không fd).
    pub fn sync_all(&mut self) -> Result<(), FsError> {
        let fd = self.open_fd("/", true)?;
        let reply = self.backend.sync(fd);
        let closed = self.backend.close(fd);
        if status_of(reply) != STATUS_OK {
            return Err(error_of(reply));
        }
        if status_of(closed) != STATUS_OK {
            return Err(error_of(closed));
        }
        Ok(())
    }

    /// `stat_path(path)` — `open` chỉ sau khi xác nhận tên có trong thư mục cha (`open_existing`),
    /// rồi `stat(fd)` + `close(fd)`.
    pub fn stat_path(&mut self, path: &str) -> Result<FsStat, FsError> {
        let fd = self.open_existing(path)?;
        let stat = self.stat_fd(fd);
        self.close_quiet(fd);
        stat
    }
}

/// Yêu cầu **Files có cấu trúc** từ UI (gateway) tới lớp dịch vụ FS (guest `user/uigw` hoặc
/// adapter host) — thay các lệnh shell `ls`/`cat`/`write`/`rm`/`mv`/`mkdir` của `KT-822`.
///
/// `Write` mang nghĩa **ghi đè** (truncate) + `sync` như nút `Lưu`, không giới hạn `MAX_LINE` của
/// shell. `List` là thao tác làm mới/thư mục (`open` thư mục, `up`, sau mỗi lần ghi/xoá/đổi tên).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FsRequest {
    List { path: String },
    Read { path: String },
    Write { path: String, data: String },
    Mkdir { path: String },
    Remove { path: String },
    Rename { from: String, to: String },
}

impl FsRequest {
    /// Dòng bằng chứng một dòng (`# fs-request: …`, harness `grep -a` được).
    pub fn line(&self) -> String {
        match self {
            FsRequest::List { path } => format!("list {path}"),
            FsRequest::Read { path } => format!("read {path}"),
            FsRequest::Write { path, data } => format!("write {path} bytes={}", data.len()),
            FsRequest::Mkdir { path } => format!("mkdir {path}"),
            FsRequest::Remove { path } => format!("remove {path}"),
            FsRequest::Rename { from, to } => format!("rename {from} {to}"),
        }
    }
}

/// Đích nhận [`FsRequest`] có cấu trúc (adapter cắm vào workspace, cùng khuôn [`CommandSink`]).
/// Không có sink ⇒ workspace dùng đường shell cũ (không hồi quy `KT-822`).
///
/// [`CommandSink`]: crate::CommandSink
pub trait FsSink: Send {
    fn send_fs(&mut self, req: FsRequest);
}
