// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`FsServer`** — lõi nghiệp vụ của `fssrv`: `vifast-fs` (FS v3 journaled) trên một
//! [`BlockDev`] bất kỳ, phục vụ đúng 10 method của `spec/protocols/fs.vidl`.
//!
//! # Tầng nào ở đâu
//!
//! ```text
//! wire.rs   handle(caller, label, length, MR, buffer cap)   ← stub vifast_idl::fs
//!    │
//!    ▼
//! server.rs FsServer<D: BlockDev>   open/read/write/close/mkdir/unlink/rename/readdir/stat/sync
//!    │                             + link/fsck/statfs (không trên dây, cho shell/fsck/df)
//!    ▼
//! vifast_fs::Fs<D>                  journal + bitmap/inode + superblock (KT-422c gỡ khỏi kernel)
//!    │
//!    ▼
//! disk.rs   SectorDisk<SectorDevice>  ← blk.vidl (Blksrv ở KT-422c)
//! ```
//!
//! # Những quyết định **phải** ghi (vì `fs.vidl` không nói, hoặc nói một nửa)
//!
//! | Vấn đề | Quyết định | Vì sao |
//! |---|---|---|
//! | `open` có tạo tệp? | **Có** (O_CREAT), tệp thường | `fs.vidl` **không** có method `create`; nếu `open` không tạo thì giao thức **không có đường nào** tạo tệp (chỉ `mkdir` tạo thư mục). Hệ quả: `open("/khong-co")` để lại tệp rỗng — `rt::exec` xử lý bằng "0 byte ⇒ `NotFound`" (`v2/user/rt/exec.rs`). Cờ `O_EXCL`/`O_TRUNC` là **đề xuất v2**, không tự sửa `spec/`. |
//! | fd thuộc ai? | `(badge, fd)` — badge là `caller` của IPC | `fs.vidl`: "fd thuộc **badge** của người gọi: fd không tồn tại hoặc của tenant khác ⇒ `InvalidCapability` (1), không lộ oracle". Bảng fd **tĩnh** [`MAX_FDS`], 0 cấp phát. |
//! | `uid` dùng khi kiểm quyền | [`SERVER_UID`] = 0 | `fs.vidl` **không** có tham số `uid`; ánh xạ badge→uid là việc của `KT-422c` (procsrv). Ghi rõ thay vì đoán ngầm. |
//! | `readdir` gặp ô trống | `OK` + `value = 0` | `vifast_fs::read_dir_entry` dùng **chỉ số slot** (r296b, sửa gốc T26): ô trống trả `ino == 0`, `None` chỉ khi **vượt slot cuối**. Client đi `index = 0,1,2,…` và dừng ở `END` ⇒ **không** bỏ sót entry khi có xoá chen giữa. |
//! | `readdir` cần buffer nào? | `names ≥ MAX_NAME` (28 B) | Tên dài nhất của FS v3 là 28 B. Thiếu ⇒ `InvalidArgument` (5): **không** cắt ngầm tên (fail-closed). |
//! | `stat` trả `kind` nào? | `0` tệp, `1` thư mục, `2` liên kết | Đúng `fs.vidl`. `vifast-fs` có `INODE_SYMLINK`; liên kết cứng là tệp thường `nlink > 1` ⇒ cùng nhóm `2`. |
//! | `sync(fd)` khác `close(fd)`? | `Fs::fsync()` (commit + `dev.flush()`) rồi `OK` | `fs.vidl`: "`sync` của fd đóng là no-op" ⇒ không kiểm fd sau khi đóng. Commit **trước** flush mới là barrier bền vững (`vifast-fs` `#11`). |
//!
//! # Không cấp phát động
//!
//! `FsServer` chỉ có `Fs<D>` (metadata trong `.bss`/`Fs`) + bảng fd tĩnh [`MAX_FDS`] + 2 bộ đếm.
//! Buffer dữ liệu là **của người gọi** (buffer cap của `fs.vidl`) — server không giữ, không sao
//! chép cả khối: `vifast_fs::read/write` nhận `&mut [u8]` của caller.

use vifast_fs::{
    BlockDev, FormatOptions, Fs, FsError, BLOCK_SIZE, INODE_DIR, INODE_FILE, INODE_SYMLINK,
    MAX_NAME, MAX_PATH,
};

use crate::protect::{self, AUDIT_LOG_PATH};
use crate::status::{self, ABI_BUSY, ABI_INVALID_ARGUMENT, ABI_INVALID_CAPABILITY};

/// `uid` mà server dùng khi gọi `vifast-fs` (uid 0 = toàn quyền trong `can_read`/`can_write`).
///
/// `fs.vidl` **không** mang `uid`; phân quyền theo tenant là việc của `KT-422c` (procsrv ánh xạ
/// badge → uid). Ghi thành hằng để không có "quyền ngầm" rải rác trong code.
pub const SERVER_UID: u16 = 0;

/// Số fd đồng thời của **một** server (bảng tĩnh, `.bss`, 0 cấp phát).
///
/// `fs.vidl` không nói trần; 16 đủ cho `ls`/`cat`/`write` của shell một tiến trình và rẻ
/// (`16 × 16 B = 256 B`). Đầy ⇒ `Busy` (14), **không** đóng fd của người khác.
pub const MAX_FDS: usize = 16;

/// Số byte `stat` ghi vào buffer: `[size u64, ino u64]` little-endian (đúng `fs.vidl`).
pub const STAT_BYTES: usize = 16;

/// Mã `kind` của `stat`: tệp thường (`fs.vidl`).
pub const KIND_FILE: u32 = 0;
/// Mã `kind` của `stat`: thư mục (`fs.vidl`).
pub const KIND_DIR: u32 = 1;
/// Mã `kind` của `stat`: liên kết (`fs.vidl`) — symlink, hoặc tệp có `nlink > 1`.
pub const KIND_LINK: u32 = 2;

/// Một ô bảng fd.
#[derive(Clone, Copy, Debug)]
struct Slot {
    /// Ô đang được cấp.
    used: bool,
    /// Badge của người gọi đã `open` (fd không dùng chéo tenant).
    badge: u64,
    /// Inode đang mở.
    ino: u16,
    /// `kind` của inode lúc `open` (`INODE_DIR` ⇒ `readdir` hợp lệ).
    kind: u8,
    /// **`KT-843`** — fd của `/audit.log` (kênh audit hệ thống): ghi vào đây **không** tăng
    /// `root_gen` để không kích vòng reload Files (audit.log bị ẩn khỏi panel). **`KT-866`**
    /// — cũng là inode audit (kể cả hard-link alias): chỉ cho append tại EOF (D-10).
    audit: bool,
}

impl Slot {
    const FREE: Self = Self {
        used: false,
        badge: 0,
        ino: 0,
        kind: 0,
        audit: false,
    };
}

/// Server `fs.vidl` trên một volume đã mount.
pub struct FsServer<D: BlockDev> {
    fs: Fs<D>,
    fds: [Slot; MAX_FDS],
    ops: u64,
    opened: u64,
    /// **`KT-843`** (`DM-06`) — thế hệ cây tệp trong bộ nhớ (khởi tạo 1, +1 sau mỗi đột biến
    /// thành công, **trừ** ghi `/audit.log`). Trả qua method append-only `generation` của
    /// `fs.vidl`; UI poll thưa để tự cập nhật panel Files (Native & Web).
    root_gen: u64,
}

impl<D: BlockDev> FsServer<D> {
    /// Format volume rồi mount (đường `mkfs` của host: `vifast-fsutil mkfs` dùng đúng hàm
    /// [`vifast_fs::format`] này — một nguồn hình học, không chép hằng).
    pub fn format(dev: D) -> Result<Self, FsError> {
        Self::format_with(dev, FormatOptions::default())
    }

    /// Format với hình học riêng (ca `NoSpace`/`NoInode` của host test dùng để thu nhỏ volume
    /// **không** cần đĩa lớn; sản phẩm giữ [`FormatOptions::default`]).
    pub fn format_with(mut dev: D, options: FormatOptions) -> Result<Self, FsError> {
        vifast_fs::format_with_options(&mut dev, options)?;
        Self::mount(dev)
    }

    /// Mount volume đã format (`Fs::mount` kiểm superblock + replay journal — đúng `KT-422b`).
    pub fn mount(dev: D) -> Result<Self, FsError> {
        let fs = Fs::mount(dev)?;
        Ok(Self {
            fs,
            fds: [Slot::FREE; MAX_FDS],
            ops: 0,
            opened: 0,
            root_gen: 1,
        })
    }

    /// Volume bên dưới (evidence: `sector_count`, `replayed`, `migrated`).
    pub const fn fs(&self) -> &Fs<D> {
        &self.fs
    }

    /// Volume bên dưới (đổi trần poll của driver, đóng volume).
    pub const fn fs_mut(&mut self) -> &mut Fs<D> {
        &mut self.fs
    }

    /// **`KT-429`** — dựng server **tại chỗ** từ một `Fs` đã có (`const`): ảnh U-mode giữ
    /// [`FsServer`] trong `.bss` qua `StaticSlot` và gắn đĩa **sau** khi driver chạy
    /// ([`Self::attach`]) — `Fs::mount` trả-theo-giá-trị sẽ copy 13,4 KiB qua stack (đã đo tràn
    /// guard page ở `KT-422c`), nên đường `const` + `attach` là đường duy nhất của ảnh.
    pub const fn from_parts(fs: Fs<D>) -> Self {
        Self {
            fs,
            fds: [Slot::FREE; MAX_FDS],
            ops: 0,
            opened: 0,
            root_gen: 1,
        }
    }

    /// Tháo volume ra khỏi server (ca `sync` → mount lại của host test; `KT-422c` đóng dịch vụ).
    pub fn into_dev(self) -> D {
        self.fs.into_dev()
    }

    /// Số request đã phục vụ (evidence `# fs: ops=…`).
    pub const fn ops(&self) -> u64 {
        self.ops
    }

    /// Số lần `open` thành công (evidence `# fs: opened=…`).
    pub const fn opened(&self) -> u64 {
        self.opened
    }

    /// **`KT-843`** — thế hệ cây tệp hiện tại (chỉ đọc; `1` lúc mount). Tăng sau mỗi đột biến
    /// thành công qua `fs.vidl` (và đường legacy của shell — `fs_qemu` gọi [`Self::bump_generation`]).
    pub const fn generation(&self) -> u64 {
        self.root_gen
    }

    /// **`KT-843`** — ghi nhận một đột biến cây tệp **thành công** (đường legacy `OP_*` của
    /// `fs_qemu` gọi sau khi `Svc` trả `ST_OK`). Bão hoà, không panic.
    pub fn bump_generation(&mut self) {
        self.root_gen = self.root_gen.saturating_add(1);
    }

    /// Số fd đang mở — đọc **từ bảng**, không phải bộ đếm (bất biến kiểm được).
    pub fn open_fds(&self) -> usize {
        self.fds.iter().filter(|slot| slot.used).count()
    }

    /// **`KT-866`** (`D-10`) — inode hiện tại của `/audit.log` (nếu có). Dùng để nhận diện cả
    /// hard-link alias: ghi qua alias vẫn bị rule append-only/không ghi đè.
    fn audit_ino(&mut self) -> Option<u16> {
        self.fs.lookup(AUDIT_LOG_PATH, SERVER_UID).ok()
    }

    /// Dung lượng còn dùng: `(đã dùng, tổng)` block vùng DATA (`df`; một nguồn với `fsstat.vidl`).
    pub fn usage(&self) -> (u32, u32) {
        self.fs.usage()
    }

    /// `df` — `(used, total, block_size)` đúng bố cục `fsstat.vidl` (`OP_STATFS` của KT-345b).
    pub fn statfs(&self) -> (u64, u64, u64) {
        let (used, total) = self.fs.usage();
        (u64::from(used), u64::from(total), BLOCK_SIZE as u64)
    }

    // -----------------------------------------------------------------------------------------
    // Protocol `fs.vidl`
    // -----------------------------------------------------------------------------------------

    /// `open(path)` → `OK | fd<<8`; tạo tệp thường nếu chưa có (xem doc đầu tệp: `fs.vidl`
    /// không có `create`). Lỗi: đường dẫn sai ⇒ `InvalidArgument` (5); bảng fd đầy ⇒ `Busy` (14).
    pub fn open(&mut self, caller: u64, path: &[u8]) -> u32 {
        self.ops = self.ops.saturating_add(1);
        let path = match check_path(path) {
            Ok(path) => path,
            Err(reply) => return reply,
        };
        let mut created = false;
        let ino = match self.fs.lookup(path, SERVER_UID) {
            Ok(ino) => ino,
            Err(FsError::NotFound) => {
                // O_CREAT: chưa có ⇒ tạo tệp thường. `Exists` chỉ xảy ra khi đua (không có đa
                // luồng trong server) — vẫn xử lý bằng `lookup` thay vì lỗi mù.
                match self.fs.create(path, SERVER_UID, INODE_FILE) {
                    Ok(ino) => {
                        created = true;
                        ino
                    }
                    Err(FsError::Exists) => match self.fs.lookup(path, SERVER_UID) {
                        Ok(ino) => ino,
                        Err(error) => return status::err(error),
                    },
                    Err(error) => return status::err(error),
                }
            }
            Err(error) => return status::err(error),
        };
        // **`KT-866`** (`D-10`) — nhận diện audit theo đường dẫn hoặc inode (hard-link alias).
        let audit = path == AUDIT_LOG_PATH || self.audit_ino() == Some(ino);
        // Tạo tệp mới là đột biến cây tệp — trừ `/audit.log` (kênh audit hệ thống).
        if created && !audit {
            self.bump_generation();
        }
        let kind = match self.fs.info(ino) {
            Ok(info) => info.kind,
            Err(error) => return status::err(error),
        };
        let index = match self.free_slot() {
            Some(index) => index,
            None => return status::err_code(ABI_BUSY),
        };
        self.fds[index] = Slot {
            used: true,
            badge: caller,
            ino,
            kind,
            audit,
        };
        self.opened = self.opened.saturating_add(1);
        status::ok(fd_of(index))
    }

    /// `read(fd, off, len, buf)` → `OK | n<<8`; `n = 0` = hết tệp (`off ≥ size`).
    ///
    /// Buffer ngắn hơn `len` ⇒ `InvalidArgument` (5) — **không** đọc quá `len` byte (fail-closed
    /// đúng `fs.vidl`).
    pub fn read(&mut self, caller: u64, fd: u32, off: u64, len: u32, buf: &mut [u8]) -> u32 {
        self.ops = self.ops.saturating_add(1);
        let slot = match self.slot(caller, fd) {
            Ok(slot) => slot,
            Err(reply) => return reply,
        };
        if buf.len() < len as usize {
            return status::err_code(ABI_INVALID_ARGUMENT);
        }
        let offset = match usize::try_from(off) {
            Ok(offset) => offset,
            Err(_) => return status::err_code(ABI_INVALID_ARGUMENT),
        };
        match self
            .fs
            .read(slot.ino, offset, &mut buf[..len as usize], SERVER_UID)
        {
            Ok(count) => status::ok(count as u32),
            Err(error) => status::err(error),
        }
    }

    /// `write(fd, off, len, buf)` → `OK | n<<8` (số byte **đã** ghi; `n < len` ⇒ client gọi
    /// tiếp ở `off + n` — `vifast-fs` chẻ giao dịch theo block, không hứa ghi trọn một lượt).
    pub fn write(&mut self, caller: u64, fd: u32, off: u64, len: u32, buf: &[u8]) -> u32 {
        self.ops = self.ops.saturating_add(1);
        let slot = match self.slot(caller, fd) {
            Ok(slot) => slot,
            Err(reply) => return reply,
        };
        if buf.len() < len as usize {
            return status::err_code(ABI_INVALID_ARGUMENT);
        }
        let offset = match usize::try_from(off) {
            Ok(offset) => offset,
            Err(_) => return status::err_code(ABI_INVALID_ARGUMENT),
        };
        // **`KT-866`** (`D-10`) — `/audit.log` (hoặc alias cùng inode) chỉ cho **append tại EOF**:
        // audit service có đường append, không có đường ghi đè/ghi giữa/truncate.
        let audit = slot.audit || self.audit_ino() == Some(slot.ino);
        if audit {
            let size = match self.fs.info(slot.ino) {
                Ok(info) => u64::from(info.size),
                Err(error) => return status::err(error),
            };
            if protect::deny_write_at(true, off, size) {
                return status::err(FsError::NoAccess);
            }
        }
        let reply = match self
            .fs
            .write(slot.ino, offset, &buf[..len as usize], SERVER_UID)
        {
            Ok(count) => status::ok(count as u32),
            Err(error) => status::err(error),
        };
        // Ghi đè (kể cả cùng kích thước) là đột biến — trừ ghi `/audit.log`.
        if status::status(reply) == status::OK && len > 0 && !audit {
            self.bump_generation();
        }
        reply
    }

    /// `close(fd)` → `OK`; fd không còn hiệu lực (dùng lại ⇒ `InvalidCapability` (1)).
    pub fn close(&mut self, caller: u64, fd: u32) -> u32 {
        self.ops = self.ops.saturating_add(1);
        // `slot` đã kiểm `fd` hợp lệ + đúng badge ⇒ `fd_index` chắc chắn `Some`.
        if let Err(reply) = self.slot(caller, fd) {
            return reply;
        }
        match fd_index(fd) {
            Some(index) => {
                self.fds[index] = Slot::FREE;
                status::ok(0)
            }
            None => status::err_code(ABI_INVALID_ARGUMENT),
        }
    }

    /// `mkdir(path)` → `OK`; **idempotent** (đã có thư mục ⇒ `OK`, đúng "mkdir -p"); tên đã là
    /// tệp ⇒ `SlotOccupied` (7).
    pub fn mkdir(&mut self, path: &[u8]) -> u32 {
        self.ops = self.ops.saturating_add(1);
        let path = match check_path(path) {
            Ok(path) => path,
            Err(reply) => return reply,
        };
        // **`KT-866`** (`D-10`) — không để `mkdir /audit.log` chiếm đường dẫn của kênh audit.
        if protect::deny_mkdir(path) {
            return status::err(FsError::NoAccess);
        }
        match self.fs.lookup(path, SERVER_UID) {
            Ok(ino) => match self.fs.info(ino) {
                Ok(info) if info.kind == INODE_DIR => status::ok(0),
                Ok(_) => status::err(FsError::Exists),
                Err(error) => status::err(error),
            },
            Err(FsError::NotFound) => match self.fs.mkdir(path, SERVER_UID) {
                Ok(_) => {
                    self.bump_generation();
                    status::ok(0)
                }
                Err(error) => status::err(error),
            },
            Err(error) => status::err(error),
        }
    }

    /// `unlink(path)` → `OK`; thư mục còn con ⇒ `Busy` (14) (đúng `fs.vidl`).
    pub fn unlink(&mut self, path: &[u8]) -> u32 {
        self.ops = self.ops.saturating_add(1);
        let path = match check_path(path) {
            Ok(path) => path,
            Err(reply) => return reply,
        };
        // **`KT-866`** (`D-10`) — không có đường xoá im lặng `/audit.log`.
        if protect::deny_unlink(path) {
            return status::err(FsError::NoAccess);
        }
        match self.fs.unlink(path, SERVER_UID) {
            Ok(()) => {
                self.bump_generation();
                status::ok(0)
            }
            Err(error) => status::err(error),
        }
    }

    /// `rename(old, new)` → `OK`; `fs.vidl` không nói ngữ nghĩa đích đã tồn tại ⇒ theo
    /// `vifast-fs` (POSIX: thay thế; dir↔dir rỗng; khác loại ⇒ `NotDir`/`IsDir`).
    pub fn rename(&mut self, old: &[u8], new: &[u8]) -> u32 {
        self.ops = self.ops.saturating_add(1);
        let old = match check_path(old) {
            Ok(path) => path,
            Err(reply) => return reply,
        };
        let new = match check_path(new) {
            Ok(path) => path,
            Err(reply) => return reply,
        };
        // **`KT-866`** (`D-10`) — không cho đổi tên `/audit.log` (nguồn hoặc đích).
        if protect::deny_rename(old, new) {
            return status::err(FsError::NoAccess);
        }
        match self.fs.rename(old, new, SERVER_UID) {
            Ok(()) => {
                self.bump_generation();
                status::ok(0)
            }
            Err(error) => status::err(error),
        }
    }

    /// `readdir(fd, index, names)` → `OK | len<<8` (tên tại **slot** `index`), `OK | 0` cho ô
    /// trống, `END` khi vượt slot cuối. Không phải thư mục ⇒ `WrongObjectType` (2).
    pub fn readdir(&mut self, caller: u64, fd: u32, index: u32, names: &mut [u8]) -> u32 {
        self.ops = self.ops.saturating_add(1);
        let slot = match self.slot(caller, fd) {
            Ok(slot) => slot,
            Err(reply) => return reply,
        };
        if slot.kind != INODE_DIR {
            return status::err(FsError::NotDir);
        }
        if names.len() < MAX_NAME {
            return status::err_code(ABI_INVALID_ARGUMENT);
        }
        let index = match usize::try_from(index) {
            Ok(index) => index,
            Err(_) => return status::err_code(ABI_INVALID_ARGUMENT),
        };
        match self.fs.read_dir_entry(slot.ino, index) {
            Ok(None) => status::end(),
            Ok(Some((_ino, name, len))) => {
                if len == 0 {
                    // Ô trống của thư mục (slot chưa dùng) — KHÔNG phải hết: client đi tiếp.
                    return status::ok(0);
                }
                if len > names.len() {
                    return status::err_code(ABI_INVALID_ARGUMENT);
                }
                names[..len].copy_from_slice(&name[..len]);
                status::ok(len as u32)
            }
            Err(error) => status::err(error),
        }
    }

    /// `stat(fd, info)` → `OK | kind<<8`; `info` = `[size u64, ino u64]` LE.
    pub fn stat(&mut self, caller: u64, fd: u32, info: &mut [u8]) -> u32 {
        self.ops = self.ops.saturating_add(1);
        let slot = match self.slot(caller, fd) {
            Ok(slot) => slot,
            Err(reply) => return reply,
        };
        if info.len() < STAT_BYTES {
            return status::err_code(ABI_INVALID_ARGUMENT);
        }
        match self.fs.info(slot.ino) {
            Ok(inode) => {
                info[..8].copy_from_slice(&u64::from(inode.size).to_le_bytes());
                info[8..16].copy_from_slice(&u64::from(slot.ino).to_le_bytes());
                status::ok(kind_code(inode.kind, inode.nlink))
            }
            Err(error) => status::err(error),
        }
    }

    /// `sync(fd)` → `OK`: commit giao dịch đang mở rồi `dev.flush()` (barrier bền vững).
    pub fn sync(&mut self, caller: u64, fd: u32) -> u32 {
        self.ops = self.ops.saturating_add(1);
        if let Err(reply) = self.slot(caller, fd) {
            return reply;
        }
        match self.fs.fsync() {
            Ok(()) => status::ok(0),
            Err(error) => status::err(error),
        }
    }

    // -----------------------------------------------------------------------------------------
    // Ngoài dây — cho `ln`, `fsck`, `df` của shell (QUEUE `KT-422b`: đủ ls/cat/write/mkdir/rm/
    // mv/ln/fsck/df). Không method nào mở `spec/`.
    // -----------------------------------------------------------------------------------------

    /// `ln target new_path` → `OK` (liên kết cứng, `nlink++`). `fs.vidl` không có method `link`.
    pub fn link(&mut self, target: &[u8], new_path: &[u8]) -> u32 {
        let target = match check_path(target) {
            Ok(path) => path,
            Err(reply) => return reply,
        };
        let new_path = match check_path(new_path) {
            Ok(path) => path,
            Err(reply) => return reply,
        };
        // **`KT-866`** (`D-10`) — không tạo alias mới trỏ tới `/audit.log` hoặc đặt tên audit.
        if protect::deny_link(target, new_path) {
            return status::err(FsError::NoAccess);
        }
        match self.fs.link(target, new_path, SERVER_UID) {
            Ok(()) => {
                self.bump_generation();
                status::ok(0)
            }
            Err(error) => status::err(error),
        }
    }

    /// `fsck` → `OK` hoặc mã lỗi ABI của lỗi đầu tiên (`vifast_fs::FsckReport` đi qua `Err`).
    pub fn fsck(&mut self) -> u32 {
        match self.fs.fsck() {
            Ok(()) => status::ok(0),
            Err(error) => status::err(error),
        }
    }

    // -----------------------------------------------------------------------------------------
    // Nội bộ
    // -----------------------------------------------------------------------------------------

    /// Ô trống đầu tiên của bảng fd.
    fn free_slot(&self) -> Option<usize> {
        self.fds.iter().position(|slot| !slot.used)
    }

    /// Ô fd của **đúng** `caller`; fd lạ/của tenant khác ⇒ `InvalidCapability` (1) — cùng một
    /// reply cho hai nguyên nhân, không lộ oracle (`fs.vidl`).
    fn slot(&self, caller: u64, fd: u32) -> Result<Slot, u32> {
        let index = fd_index(fd).ok_or_else(|| status::err_code(ABI_INVALID_CAPABILITY))?;
        let slot = self.fds[index];
        if !slot.used || slot.badge != caller {
            return Err(status::err_code(crate::status::ABI_INVALID_CAPABILITY));
        }
        Ok(slot)
    }
}

/// `fd` trên dây của ô `index` (1-based; `0` = "không cấp", đúng `fs.vidl`).
fn fd_of(index: usize) -> u32 {
    index as u32 + 1
}

/// Nghịch đảo của [`fd_of`]: chỉ số bảng của `fd`, `None` khi `0`/ngoài [`MAX_FDS`].
fn fd_index(fd: u32) -> Option<usize> {
    let index = usize::try_from(fd.checked_sub(1)?).ok()?;
    (index < MAX_FDS).then_some(index)
}

/// `kind` của `stat`: thư mục ⇒ 1; liên kết (`INODE_SYMLINK` hoặc tệp `nlink > 1`) ⇒ 2; còn lại
/// (tệp thường) ⇒ 0.
fn kind_code(kind: u8, nlink: u16) -> u32 {
    match kind {
        INODE_DIR => KIND_DIR,
        INODE_SYMLINK => KIND_LINK,
        INODE_FILE if nlink > 1 => KIND_LINK,
        _ => KIND_FILE,
    }
}

/// Đường dẫn hợp lệ: tuyệt đối, không rỗng, ≤ [`MAX_PATH`]. `fs.vidl` giới hạn 24 B trên dây
/// (`bytes24`); tầng server nhận tới `MAX_PATH` để `rename`/`exec` không phải cắt, và để host
/// test gọi thẳng bằng đường dài.
fn check_path(path: &[u8]) -> Result<&[u8], u32> {
    if path.is_empty() || path.len() > MAX_PATH || path[0] != b'/' {
        return Err(status::err_code(ABI_INVALID_ARGUMENT));
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `fd_of`/`fd_index` là **nghịch đảo** trên toàn miền fd hợp lệ, và fd 0 không bao giờ được
    /// cấp (`0` = "không cấp" theo `fs.vidl`).
    #[test]
    fn fd_tren_day_la_1_based_va_nghich_dao() {
        assert_eq!(fd_of(0), 1);
        assert_eq!(fd_of(MAX_FDS - 1), MAX_FDS as u32);
        for index in 0..MAX_FDS {
            assert_eq!(Some(index), fd_index(fd_of(index)));
        }
        assert_eq!(fd_index(0), None);
        assert_eq!(fd_index(MAX_FDS as u32 + 1), None);
        assert_eq!(fd_index(u32::MAX), None);
    }

    /// `kind_code`: tệp thường ⇒ 0, thư mục ⇒ 1, symlink/hard-link ⇒ 2 (đúng `fs.vidl`).
    #[test]
    fn kind_code_dung_ba_nhom_cua_fs_vidl() {
        assert_eq!(kind_code(INODE_FILE, 1), KIND_FILE);
        assert_eq!(kind_code(INODE_FILE, 2), KIND_LINK);
        assert_eq!(kind_code(INODE_DIR, 1), KIND_DIR);
        assert_eq!(kind_code(INODE_SYMLINK, 1), KIND_LINK);
        assert_eq!(kind_code(0, 0), KIND_FILE);
    }

    /// `check_path` từ chối đường rỗng/tương đối/quá dài bằng **một** mã (InvalidArgument 5).
    #[test]
    fn check_path_tu_choi_duong_sai() {
        assert_eq!(check_path(b"/a"), Ok(&b"/a"[..]));
        assert_eq!(check_path(b""), Err(status::err_code(ABI_INVALID_ARGUMENT)));
        assert_eq!(
            check_path(b"a/b"),
            Err(status::err_code(ABI_INVALID_ARGUMENT))
        );
        let long = [b'/'; MAX_PATH + 1];
        assert_eq!(
            check_path(&long),
            Err(status::err_code(ABI_INVALID_ARGUMENT))
        );
    }
}
