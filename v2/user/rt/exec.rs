// SPDX-License-Identifier: Apache-2.0 OR MIT
//! **`KT-420c` (`D2-269` Q2/Q3)** `exec_at()` + **`KT-422b` (`D2-274` R1/R2)** `exec(path)`: U-mode
//! yêu cầu **nạp một ảnh ELF** vào một `VSpace` đích qua invocation `Tcb.Exec` (method **16** của
//! object `Tcb`), ảnh đọc từ **hệ thống tệp U-mode** (`fssrv`, `fs.vidl`).
//!
//! # Hai tầng, đúng `D2-269` Q3
//!
//! | Hàm | Ảnh lấy từ đâu | Ai gọi |
//! |---|---|---|
//! | [`exec_at`] / [`exec_at_via`] | cap `Frame` **đã có** (`MR0`) | `KT-420c` (progsrv, ktest) |
//! | [`exec`] | **tệp** qua [`FsClient`] (thực tế: client `fs.vidl` của `fssrv`) | `shell`/`procsrv` — `KT-422b` |
//!
//! Kernel **không** đọc tệp: `path` chưa bao giờ đi vào `Tcb.Exec`. `exec(path)` vì vậy là hàm
//! **U-mode**: mở tệp → đọc byte ảnh vào vùng `Frame` đã map của caller → gọi `exec_at` với
//! **CPTR** của Frame đó ([`FrameImage`]).
//!
//! # Hợp đồng `Tcb.Exec` (một nguồn: `spec/abi.toml`)
//!
//! | MR | Giá trị | Nghĩa |
//! |---|---|---|
//! | — | `tcb` (cap của `Call`) | cap `Tcb` của tiến trình được `exec` |
//! | `MR0` | CPTR `Frame` | ảnh ELF (kernel đọc PA của Frame) |
//! | `MR1` | CPTR `VSpace` | VSpace **đích** (kernel cấp Frame + map vào đây) |
//! | `MR2` | `entry_arg?` | giá trị `a0` của ảnh mới (`length = 3`; bỏ ⇒ `length = 2`) |
//!
//! Trả `Ok(entry)` = `a1` của kernel (đúng `TcbData.entry`); `Err(code)` = `a0` (1..19 — mã lỗi
//! `[error]`), ví dụ `WxViolation` **4**, `InvalidArgument` **5**, `NotEnoughMemory` **9**,
//! `AlreadyMapped` **10**, `NotSupported` **18** (arch chưa có bố cục ảnh user: aarch64/x86_64).
//!
//! # Ràng buộc **của kernel** mà `exec(path)` phải tôn trọng (đọc từ `invoke_exec.rs`)
//!
//! * **Trọn ảnh trong MỘT Frame**: `plan()` so `image_bytes ≤ frame_bytes` (byte cuối của segment
//!   xa nhất); Frame 1 GiB bị `Frame.Map` cấm (`D2-66`). Vì thế `exec` nhận **một** vùng
//!   `image: &mut [u8]` thuộc **một** cap `Frame` — không tự cấp frame, không tự map (việc của
//!   `KT-422c`/procsrv khi cấp cap `Frame` cho tiến trình con).
//! * Kernel kiểm **W^X/cửa sổ user/stack** bằng `vifast_elf::parse_metadata` **trước** khi cấp
//!   trang. `exec` chỉ kiểm **tối thiểu** (magic/class/endian) để trả lỗi sớm cho người dùng —
//!   **không** parse lại bố cục (hai nguồn sự thật là lỗi, D2-11).
//!
//! # `fs.vidl` **không** có cờ `O_EXCL` (ghi rõ, không giấu)
//!
//! `open` của `fssrv` là **O_CREAT** (giao thức không có method `create`), nên `exec("/sai")` có
//! thể để lại **tệp rỗng** vừa được tạo. `exec` vì thế coi **0 byte ⇒ [`ExecError::NotFound`]**
//! — đúng kỳ vọng "đường dẫn sai ⇒ NotFound" của `KT-422b`, không cần sửa `spec/`. Tệp **không
//! rỗng** mà magic sai ⇒ [`ExecError::BadMagic`].
//!
//! Tệp **0 `unsafe`** (crate đã `#![forbid(unsafe_code)]`): toàn bộ `ecall`/`svc`/`int 0x80` nằm
//! trong shim [`vifast_user_abi`].

use vifast_user_abi::{call, info};

/// Method **16** của object `Tcb` (`spec/abi.toml` `[object].Tcb`).
///
/// Vì sao là hằng **chép tay**: shim `vifast_user_abi` **không** phụ thuộc crate nào (mọi ảnh
/// U-mode link nó, kể cả `hello.elf` 33 dòng) nên không kéo `vifast-abi` vào ảnh; còn `vifast-rt`
/// là crate **tuỳ chọn** (chỉ ảnh chọn dùng). Cùng khuôn các hằng endpoint của `proc_abi.rs` — máy kiểm
/// `check-boot-abi.py` canh bản sao; giá trị dưới đây khớp `vifast_abi::TCB_EXEC`.
pub const EXEC_METHOD: u32 = 16;

/// `e_ident` của một ELF hợp lệ: `\x7fELF`.
pub const ELF_MAGIC: [u8; 4] = [0x7F, b'E', b'L', b'F'];

/// `EI_CLASS` = `ELFCLASS64` (2) — ViFastOs chỉ có ảnh 64-bit.
pub const ELF_CLASS_64: u8 = 2;

/// `EI_DATA` = `ELFDATA2LSB` (1) — ảnh RISC-V/aarch64/x86_64 little-endian.
pub const ELF_DATA_LSB: u8 = 1;

/// Mã ABI `InsufficientRights` (3) — client FS thiếu quyền đọc tệp (`spec/abi.toml [error]`).
pub const ABI_INSUFFICIENT_RIGHTS: u64 = 3;

/// Mã ABI `InvalidArgument` (5) — ELF hỏng/ảnh lớn hơn Frame (`Tcb.Exec` cũng trả mã này).
pub const ABI_INVALID_ARGUMENT: u64 = 5;

/// Mã ABI `SlotEmpty` (8) — **hợp đồng** với `fssrv`: `status::code(FsError::NotFound) = 8`
/// (`v2/user/fssrv/src/status.rs`), nên client `fs.vidl` chiếu `8 ⇒ [`FsError::NotFound`]`.
pub const ABI_SLOT_EMPTY: u64 = 8;

// ---------------------------------------------------------------------------------------------
// `exec_at` — tầng invocation thuần
// ---------------------------------------------------------------------------------------------

/// Nạp ảnh ELF trong `elf_frame` vào `vspace` cho TCB `tcb`, `entry_arg` (nếu có) vào `a0` của ảnh
/// mới. Trả **entry** đã dùng (`a1` của kernel).
///
/// `tcb`/`elf_frame`/`vspace` là **CPTR** trong CSpace **caller** (cap `Tcb` là cap của `Call`,
/// hai cap kia là `MR0`/`MR1`).
///
/// # Lỗi
///
/// `Err(a0)` với `a0` là mã `[error]` (1..19). Hàm **không** đoán nghĩa: mã nào kernel trả, trả
/// nguyên.
pub fn exec_at(tcb: u64, elf_frame: u64, vspace: u64, entry_arg: Option<u64>) -> Result<u64, u64> {
    exec_at_via(&mut KernelSyscall, tcb, elf_frame, vspace, entry_arg)
}

/// Như [`exec_at`] nhưng đi qua trait [`Syscall`] (host test thay kernel bằng mock — `D2-05`).
pub fn exec_at_via<S: Syscall + ?Sized>(
    sys: &mut S,
    tcb: u64,
    elf_frame: u64,
    vspace: u64,
    entry_arg: Option<u64>,
) -> Result<u64, u64> {
    let (length, arg) = match entry_arg {
        Some(value) => (3u8, value),
        None => (2u8, 0),
    };
    // `caps = 0`, `no_reply = false` — invocation, không chuyển cap (`D2-99(g)`).
    let raw_info = info(EXEC_METHOD, 0, false, length);
    let reply = sys.call(tcb, raw_info, [elf_frame, vspace, arg, 0]);
    if reply[0] == 0 {
        Ok(reply[1])
    } else {
        Err(reply[0])
    }
}

// ---------------------------------------------------------------------------------------------
// `exec(path)` — đọc tệp qua `fssrv` rồi `exec_at` (`KT-422b`)
// ---------------------------------------------------------------------------------------------

/// Lỗi của client FS (`fs.vidl` ⇒ U-mode). Tối thiểu để `exec` không phụ thuộc crate FS nào.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FsError {
    /// Tệp không có (`status = ERR`, mã ABI `SlotEmpty` **8**).
    NotFound,
    /// Thiếu quyền (`status = ERR`, mã ABI `InsufficientRights` **3**).
    NoAccess,
    /// Lỗi phương tiện (`IllegalOperation` **17**).
    Io,
    /// Tham số/buffer sai (`InvalidArgument` **5**).
    Invalid,
    /// Mã ABI khác do server trả — giữ nguyên, không đoán.
    Abi(u64),
}

impl FsError {
    /// Chiếu **ngược** từ mã ABI của `fs.vidl` (`status = ERR`, byte 1). Đây là chỗ **duy nhất**
    /// client cần để biến reply thành lỗi có kiểu.
    pub const fn from_abi(code: u64) -> Self {
        match code {
            ABI_SLOT_EMPTY => FsError::NotFound,
            ABI_INSUFFICIENT_RIGHTS => FsError::NoAccess,
            ABI_INVALID_ARGUMENT => FsError::Invalid,
            17 => FsError::Io,
            other => FsError::Abi(other),
        }
    }

    /// Mã ABI của lỗi (nghịch đảo của [`FsError::from_abi`] cho các mã đã biết).
    pub const fn abi_code(self) -> u64 {
        match self {
            FsError::NotFound => ABI_SLOT_EMPTY,
            FsError::NoAccess => ABI_INSUFFICIENT_RIGHTS,
            FsError::Io => 17,
            FsError::Invalid => ABI_INVALID_ARGUMENT,
            FsError::Abi(code) => code,
        }
    }
}

/// Client tệp tối thiểu mà [`exec`] cần — **ba** method của `fs.vidl`.
///
/// Đường sản phẩm: `KT-422c` cài trait này bằng client `fs.vidl` (stub `vifast_idl::fs` + `Call`
/// tới endpoint `fs` lấy từ `namesrv`, buffer cap = vùng `image`). Host test cài bằng mock.
pub trait FsClient {
    /// `open(path)` → fd (đã tạo nếu chưa có — `fssrv` là O_CREAT).
    fn open(&mut self, path: &[u8]) -> Result<u64, FsError>;
    /// `read(fd, off, out)` → số byte đọc (0 = hết tệp).
    fn read(&mut self, fd: u64, off: u64, out: &mut [u8]) -> Result<usize, FsError>;
    /// `close(fd)` — **luôn** được gọi sau khi mở xong (kể cả khi `exec` hỏng).
    fn close(&mut self, fd: u64);
}

/// Syscall `Call` (một method) — tách ra để host test thay kernel (`D2-05`), không `unsafe`.
pub trait Syscall {
    /// Gửi invocation/IPC: trả `[a0(error), a1(value), MessageInfo, MR0..MR3]` — **đúng** độ rộng
    /// `[u64; 7]` của shim, để client `fs.vidl` sau này đọc được cả `value` lẫn MR của reply.
    fn call(&mut self, target: u64, info: u64, mr: [u64; 4]) -> [u64; 7];
}

/// [`Syscall`] thật — `ecall`/`svc`/`int 0x80` nằm trong shim [`vifast_user_abi`].
pub struct KernelSyscall;

impl Syscall for KernelSyscall {
    fn call(&mut self, target: u64, info: u64, mr: [u64; 4]) -> [u64; 7] {
        call(target, info, mr)
    }
}

/// Đích của một lần [`exec`]: cap `Frame` (kernel đọc PA) + `VSpace` đích + **cửa sổ byte** đã map
/// của chính frame đó.
///
/// Gom ba thứ đi cùng nhau để `exec` không phải nhận 3 tham số rời (và để không ai truyền nhầm
/// vùng nhớ **không** thuộc `frame` — đó là lỗi im lặng nguy hiểm nhất của loader).
pub struct FrameImage<'a> {
    /// CPTR cap `Frame` chứa byte ảnh (`MR0` của `Tcb.Exec`).
    pub frame: u64,
    /// CPTR `VSpace` **đích** (`MR1`).
    pub vspace: u64,
    /// Vùng byte đã map của `frame` — nơi `exec` đọc ảnh vào; sức chứa = `frame_bytes`.
    pub bytes: &'a mut [u8],
}

/// Lỗi của [`exec`] — mỗi biến thể là một quyết định **có tên** (fail-closed).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExecError {
    /// Tệp không có **hoặc rỗng** (O_CREAT của `fs.vidl` để lại tệp 0 B — xem doc đầu tệp).
    NotFound,
    /// Byte đầu không phải `\x7fELF` + lớp 64 + little-endian.
    BadMagic,
    /// Ảnh lớn hơn vùng Frame đã cấp (kernel cũng trả `InvalidArgument` **5** ở ca này).
    TooLarge,
    /// Lỗi khác của client FS (I/O, tham số).
    Fs(FsError),
    /// Lớp dưới trả **mã ABI**: `Tcb.Exec` (4/5/9/10/18) hoặc FS (3 thiếu quyền).
    Abi(u64),
}

impl ExecError {
    /// Mã ABI để chương trình in/so sánh — **không** bịa số: 3/5/8/17 có tên trong
    /// `spec/abi.toml [error]`.
    pub const fn abi_code(self) -> u64 {
        match self {
            ExecError::NotFound => ABI_SLOT_EMPTY,
            ExecError::BadMagic | ExecError::TooLarge => ABI_INVALID_ARGUMENT,
            ExecError::Fs(error) => error.abi_code(),
            ExecError::Abi(code) => code,
        }
    }
}

/// **`exec(path)`** — đọc ảnh ELF của tệp `path` vào cửa sổ byte của `target` (vùng đã map của
/// **một** cap `Frame`), rồi `Tcb.Exec(tcb, target.frame, target.vspace, entry_arg)`.
///
/// * `fs` — client `fs.vidl`; `sys` — syscall `Call` (mock được trên host);
/// * `target` — [`FrameImage`]: cap `Frame` (CPTR) + `VSpace` đích + cửa sổ byte của frame; sức
///   chứa = `frame_bytes`, ảnh dài hơn ⇒ [`ExecError::TooLarge`] (kernel cũng từ chối
///   `image_bytes > frame_bytes` — kiểm sớm ở đây cho lỗi rõ ràng, không gửi invocation vô ích);
/// * `entry_arg` — `a0` của ảnh mới (bỏ ⇒ `length = 2`).
///
/// # Trình tự (đúng, kể cả khi lỗi)
///
/// `open` → đọc tới khi đầy/EOF → **`close` luôn** → kiểm 0 byte (NotFound) → kiểm magic
/// (BadMagic) → `exec_at_via`. `fd` **không** rò khi bất kỳ bước nào hỏng.
pub fn exec<F: FsClient + ?Sized, S: Syscall + ?Sized>(
    fs: &mut F,
    sys: &mut S,
    path: &[u8],
    tcb: u64,
    target: FrameImage<'_>,
    entry_arg: Option<u64>,
) -> Result<u64, ExecError> {
    let FrameImage {
        frame,
        vspace,
        bytes: image,
    } = target;
    let fd = match fs.open(path) {
        Ok(fd) => fd,
        // Thiếu quyền ⇒ mã ABI **3**, không phải lỗi "không tìm thấy".
        Err(FsError::NoAccess) => return Err(ExecError::Abi(ABI_INSUFFICIENT_RIGHTS)),
        // Đường dẫn sai ⇒ **`NotFound`** (biến thể riêng, đúng kỳ vọng của `KT-422b`) — không
        // gộp vào `Fs(..)` để caller phân biệt được "tệp không có" với lỗi I/O.
        Err(FsError::NotFound) => return Err(ExecError::NotFound),
        Err(error) => return Err(ExecError::Fs(error)),
    };
    let filled = read_image(fs, fd, image);
    fs.close(fd);
    let filled = filled?;
    if filled == 0 {
        // Tệp rỗng: hoặc tệp 0 B thật, hoặc `open` O_CREAT vừa tạo vì đường dẫn sai.
        return Err(ExecError::NotFound);
    }
    if !is_elf64_le(&image[..filled]) {
        return Err(ExecError::BadMagic);
    }
    match exec_at_via(sys, tcb, frame, vspace, entry_arg) {
        Ok(entry) => Ok(entry),
        Err(code) => Err(ExecError::Abi(code)),
    }
}

/// Đọc `image.len()` byte vào `image`; trả số byte **thật** (EOF sớm ⇒ nhỏ hơn).
///
/// Phân biệt "vừa khít" với "còn nữa" bằng **một** byte dò sau khi đầy — nếu không, ảnh lớn hơn
/// Frame sẽ bị **cắt âm thầm** và kernel nạp một ảnh hỏng.
fn read_image<F: FsClient + ?Sized>(
    fs: &mut F,
    fd: u64,
    image: &mut [u8],
) -> Result<usize, ExecError> {
    let mut filled = 0usize;
    while filled < image.len() {
        let offset = match u64::try_from(filled) {
            Ok(offset) => offset,
            Err(_) => return Err(ExecError::Fs(FsError::Invalid)),
        };
        match fs.read(fd, offset, &mut image[filled..]) {
            Ok(0) => return Ok(filled),
            Ok(count) => {
                // Client hỏng trả quá sức chứa ⇒ fail-closed, không tràn biên.
                if count > image.len() - filled {
                    return Err(ExecError::Fs(FsError::Invalid));
                }
                filled += count;
            }
            Err(error) => return Err(ExecError::Fs(error)),
        }
    }
    let offset = match u64::try_from(filled) {
        Ok(offset) => offset,
        Err(_) => return Err(ExecError::Fs(FsError::Invalid)),
    };
    let mut probe = [0u8; 1];
    match fs.read(fd, offset, &mut probe) {
        Ok(0) => Ok(filled),
        Ok(_) => Err(ExecError::TooLarge),
        Err(error) => Err(ExecError::Fs(error)),
    }
}

/// Kiểm **tối thiểu** một ảnh ELF64 little-endian (magic + `EI_CLASS` + `EI_DATA`).
///
/// Bố cục segment/W^X/cửa sổ user do **kernel** kiểm (`vifast_elf::parse_metadata`) — một nguồn.
pub fn is_elf64_le(bytes: &[u8]) -> bool {
    bytes.len() >= 6
        && bytes[..4] == ELF_MAGIC
        && bytes[4] == ELF_CLASS_64
        && bytes[5] == ELF_DATA_LSB
}

#[cfg(test)]
mod tests {
    //! Test host **thuần** (không gọi syscall): đóng gói `MessageInfo`/MR của `exec_at`, và
    //! `exec(path)` trên mock [`FsClient`] + mock [`Syscall`] (`D2-05`: đỏ-trước, `D2-101`: 0
    //! `unsafe`).

    use super::{
        exec, exec_at, exec_at_via, is_elf64_le, ExecError, FrameImage, FsClient, FsError, Syscall,
        EXEC_METHOD,
    };
    use alloc::vec::Vec;
    use vifast_user_abi::{info, info_label, info_length};

    /// `MessageInfo` của `exec_at` phải đúng `label = 16`, `caps = 0`, `no_reply = false`, và
    /// `length` = 2 (không `entry_arg`) hoặc 3 (có) — layout `spec/abi.toml` `[message_info]`.
    #[test]
    fn dong_goi_message_info() {
        let with = info(EXEC_METHOD, 0, false, 3);
        assert_eq!(info_label(with), 16);
        assert_eq!(info_length(with), 3);
        let without = info(EXEC_METHOD, 0, false, 2);
        assert_eq!(info_label(without), 16);
        assert_eq!(info_length(without), 2);
        assert_eq!(EXEC_METHOD, 16);
    }

    /// Chữ ký `exec_at` **không** nhận `path` (`D2-269` Q3): kiểm bằng kiểu — con trỏ hàm một từ.
    #[test]
    fn khong_co_tham_so_path() {
        let f: fn(u64, u64, u64, Option<u64>) -> Result<u64, u64> = exec_at;
        assert_eq!(
            core::mem::size_of_val(&f),
            core::mem::size_of::<fn(u64, u64, u64, Option<u64>) -> Result<u64, u64>>()
        );
        assert_eq!(
            core::mem::size_of::<fn(u64, u64, u64, Option<u64>) -> Result<u64, u64>>(),
            core::mem::size_of::<usize>()
        );
    }

    // -----------------------------------------------------------------------------------------
    // Mock: client FS + syscall
    // -----------------------------------------------------------------------------------------

    /// Client FS giả: phát `chunks` theo từng lần đọc tối đa `chunk` byte; ghi lại **mọi** lời
    /// gọi (bằng chứng: offset/độ dài/close).
    struct MockFs {
        chunks: Vec<u8>,
        chunk: usize,
        open_error: Option<FsError>,
        read_error: Option<FsError>,
        opened: Vec<Vec<u8>>,
        reads: Vec<(u64, usize)>,
        closed: Vec<u64>,
    }

    impl MockFs {
        fn new(chunks: &[u8]) -> Self {
            Self {
                chunks: chunks.to_vec(),
                chunk: usize::MAX,
                open_error: None,
                read_error: None,
                opened: Vec::new(),
                reads: Vec::new(),
                closed: Vec::new(),
            }
        }
    }

    impl FsClient for MockFs {
        fn open(&mut self, path: &[u8]) -> Result<u64, FsError> {
            if let Some(error) = self.open_error {
                return Err(error);
            }
            self.opened.push(path.to_vec());
            Ok(7)
        }

        fn read(&mut self, fd: u64, off: u64, out: &mut [u8]) -> Result<usize, FsError> {
            assert_eq!(fd, 7, "exec chỉ đọc trên fd của lần open");
            self.reads.push((off, out.len()));
            if let Some(error) = self.read_error {
                return Err(error);
            }
            let start = off as usize;
            if start >= self.chunks.len() {
                return Ok(0);
            }
            let available = self.chunks.len() - start;
            let count = core::cmp::min(core::cmp::min(self.chunk, available), out.len());
            out[..count].copy_from_slice(&self.chunks[start..start + count]);
            Ok(count)
        }

        fn close(&mut self, fd: u64) {
            self.closed.push(fd);
        }
    }

    /// Syscall giả: ghi lại `(target, info, mr)` và trả `reply` đã đặt.
    struct MockSys {
        calls: Vec<(u64, u64, [u64; 4])>,
        reply: [u64; 7],
    }

    impl MockSys {
        fn ok(entry: u64) -> Self {
            Self {
                calls: Vec::new(),
                reply: [0, entry, 0, 0, 0, 0, 0],
            }
        }

        fn fail(code: u64) -> Self {
            Self {
                calls: Vec::new(),
                reply: [code, 0, 0, 0, 0, 0, 0],
            }
        }
    }

    impl Syscall for MockSys {
        fn call(&mut self, target: u64, info: u64, mr: [u64; 4]) -> [u64; 7] {
            self.calls.push((target, info, mr));
            self.reply
        }
    }

    /// Ảnh ELF64 little-endian giả: magic + class/endian + payload đánh dấu.
    fn elf_image(payload: usize) -> Vec<u8> {
        let mut image = alloc::vec![0u8; 6 + payload];
        image[..4].copy_from_slice(b"\x7fELF");
        image[4] = 2;
        image[5] = 1;
        for (index, byte) in image.iter_mut().enumerate().skip(6) {
            *byte = (index % 241) as u8;
        }
        image
    }

    // -----------------------------------------------------------------------------------------
    // `exec(path)` — đường dương
    // -----------------------------------------------------------------------------------------

    /// Đọc **đúng byte** ảnh vào vùng frame và gọi `Tcb.Exec` với **đúng tham số**:
    /// `label = 16`, `length = 3`, `MR0 = elf_frame`, `MR1 = vspace`, `MR2 = entry_arg`.
    #[test]
    fn exec_doc_dung_byte_va_goi_tcb_exec_dung_tham_so() {
        let image_bytes = elf_image(200);
        let mut fs = MockFs::new(&image_bytes);
        let mut sys = MockSys::ok(0x8000_0001);
        let mut window = alloc::vec![0u8; 512];
        let entry = exec(
            &mut fs,
            &mut sys,
            b"/bin/hello",
            0x11,
            FrameImage {
                frame: 0x33,
                vspace: 0x44,
                bytes: &mut window,
            },
            Some(0xAA),
        )
        .expect("exec phải xanh");
        assert_eq!(entry, 0x8000_0001);
        assert_eq!(&window[..image_bytes.len()], &image_bytes[..]);
        assert_eq!(fs.opened, alloc::vec![b"/bin/hello".to_vec()]);
        assert_eq!(fs.closed, alloc::vec![7], "close đúng một lần");
        assert_eq!(sys.calls.len(), 1);
        let (target, raw_info, mr) = sys.calls[0];
        assert_eq!(target, 0x11, "cap Tcb");
        assert_eq!(info_label(raw_info), EXEC_METHOD);
        assert_eq!(info_length(raw_info), 3);
        assert_eq!((raw_info >> 20) & 0x7, 0, "caps = 0");
        assert_eq!((raw_info >> 34) & 1, 0, "no_reply = false");
        assert_eq!(mr, [0x33, 0x44, 0xAA, 0], "MR0/MR1/MR2 đúng CPTR");
    }

    /// Không `entry_arg` ⇒ `length = 2`, `MR2 = 0` (arity chính xác — `D2-104`).
    #[test]
    fn exec_khong_entry_arg_arity_2() {
        let image_bytes = elf_image(16);
        let mut fs = MockFs::new(&image_bytes);
        let mut sys = MockSys::ok(1);
        let mut window = alloc::vec![0u8; 64];
        exec(
            &mut fs,
            &mut sys,
            b"/bin/x",
            9,
            FrameImage {
                frame: 0x33,
                vspace: 0x44,
                bytes: &mut window,
            },
            None,
        )
        .expect("exec phải xanh");
        let (_, raw_info, mr) = sys.calls[0];
        assert_eq!(info_length(raw_info), 2);
        assert_eq!(mr, [0x33, 0x44, 0, 0]);
    }

    /// Đọc **theo nhiều lát** (client trả 3 byte/lần) vẫn ghép đúng ảnh; offset tăng dần, và có
    /// **một** lần dò cuối ở `len` để phát hiện "còn nữa".
    #[test]
    fn exec_doc_theo_nhieu_lat_ghep_dung_anh() {
        let image_bytes = elf_image(10);
        let mut fs = MockFs::new(&image_bytes);
        fs.chunk = 3;
        let mut sys = MockSys::ok(2);
        let mut window = alloc::vec![0u8; image_bytes.len()];
        exec(
            &mut fs,
            &mut sys,
            b"/bin/y",
            1,
            FrameImage {
                frame: 2,
                vspace: 3,
                bytes: &mut window,
            },
            None,
        )
        .expect("exec phải xanh");
        assert_eq!(&window[..], &image_bytes[..]);
        let offsets: Vec<u64> = fs.reads.iter().map(|(off, _)| *off).collect();
        // 16 byte, 3 byte/lát ⇒ đọc ở 0,3,6,9,12,15 rồi **dò** ở 16 (EOF) — 7 lời gọi.
        assert_eq!(
            offsets,
            alloc::vec![0, 3, 6, 9, 12, 15, 16],
            "offset tăng theo byte đã đọc"
        );
        assert_eq!(sys.calls.len(), 1);
    }

    /// Ảnh **vừa khít** frame: lần dò ở `len` trả 0 ⇒ `OK`, không báo `TooLarge`.
    #[test]
    fn exec_anh_vua_khit_frame() {
        let image_bytes = elf_image(26);
        let mut fs = MockFs::new(&image_bytes);
        let mut sys = MockSys::ok(3);
        let mut window = alloc::vec![0u8; image_bytes.len()];
        exec(
            &mut fs,
            &mut sys,
            b"/bin/z",
            1,
            FrameImage {
                frame: 2,
                vspace: 3,
                bytes: &mut window,
            },
            None,
        )
        .expect("vừa khít phải xanh");
        assert_eq!(sys.calls.len(), 1);
    }

    // -----------------------------------------------------------------------------------------
    // `exec(path)` — ca âm
    // -----------------------------------------------------------------------------------------

    /// Đường dẫn sai ⇒ `NotFound`; **không** gọi `Tcb.Exec`, **không** `close` (chưa mở được).
    #[test]
    fn exec_duong_dan_sai_tra_notfound() {
        let mut fs = MockFs::new(&[]);
        fs.open_error = Some(FsError::NotFound);
        let mut sys = MockSys::ok(1);
        let mut window = [0u8; 64];
        let error = exec(
            &mut fs,
            &mut sys,
            b"/khong-co",
            1,
            FrameImage {
                frame: 2,
                vspace: 3,
                bytes: &mut window,
            },
            None,
        )
        .expect_err("phải lỗi");
        assert_eq!(error, ExecError::NotFound);
        assert_eq!(error.abi_code(), 8);
        assert!(sys.calls.is_empty(), "không gửi invocation khi chưa có ảnh");
        assert!(fs.closed.is_empty(), "chưa open thì không close");
    }

    /// Tệp **rỗng** (hoặc vừa được `open` O_CREAT tạo) ⇒ `NotFound`, có `close` (không rò fd).
    #[test]
    fn exec_tep_rong_tra_notfound_va_dong_fd() {
        let mut fs = MockFs::new(&[]);
        let mut sys = MockSys::ok(1);
        let mut window = [0u8; 64];
        let error = exec(
            &mut fs,
            &mut sys,
            b"/empty",
            1,
            FrameImage {
                frame: 2,
                vspace: 3,
                bytes: &mut window,
            },
            None,
        )
        .expect_err("phải lỗi");
        assert_eq!(error, ExecError::NotFound);
        assert_eq!(fs.closed, alloc::vec![7]);
        assert!(sys.calls.is_empty());
    }

    /// ELF sai magic ⇒ `BadMagic` (mã ABI 5), `close` vẫn chạy, không invocation.
    #[test]
    fn exec_magic_sai_tra_badmagic() {
        let mut fs = MockFs::new(b"#!/not-an-elf-but-long-enough");
        let mut sys = MockSys::ok(1);
        let mut window = [0u8; 64];
        let error = exec(
            &mut fs,
            &mut sys,
            b"/bad",
            1,
            FrameImage {
                frame: 2,
                vspace: 3,
                bytes: &mut window,
            },
            None,
        )
        .expect_err("phải lỗi");
        assert_eq!(error, ExecError::BadMagic);
        assert_eq!(error.abi_code(), 5);
        assert_eq!(fs.closed, alloc::vec![7]);
        assert!(sys.calls.is_empty());
    }

    /// Ảnh lớn hơn frame ⇒ `TooLarge` (không cắt âm thầm), `close` vẫn chạy.
    #[test]
    fn exec_anh_lon_hon_frame_tra_toolarge() {
        let image_bytes = elf_image(600);
        let mut fs = MockFs::new(&image_bytes);
        let mut sys = MockSys::ok(1);
        let mut window = alloc::vec![0u8; 256];
        let error = exec(
            &mut fs,
            &mut sys,
            b"/big",
            1,
            FrameImage {
                frame: 2,
                vspace: 3,
                bytes: &mut window,
            },
            None,
        )
        .expect_err("phải lỗi");
        assert_eq!(error, ExecError::TooLarge);
        assert_eq!(error.abi_code(), 5);
        assert_eq!(fs.closed, alloc::vec![7]);
        assert!(sys.calls.is_empty());
    }

    /// Thiếu quyền đọc tệp ⇒ **mã ABI** `InsufficientRights` (3), không phải `NotFound`.
    #[test]
    fn exec_thieu_quyen_tra_ma_abi_3() {
        let mut fs = MockFs::new(&[]);
        fs.open_error = Some(FsError::NoAccess);
        let mut sys = MockSys::ok(1);
        let mut window = [0u8; 64];
        let error = exec(
            &mut fs,
            &mut sys,
            b"/secret",
            1,
            FrameImage {
                frame: 2,
                vspace: 3,
                bytes: &mut window,
            },
            None,
        )
        .expect_err("phải lỗi");
        assert_eq!(error, ExecError::Abi(3));
        assert_eq!(error.abi_code(), 3);
        assert!(sys.calls.is_empty());
    }

    /// Lỗi giữa lúc đọc (I/O) ⇒ `Fs(Io)`, `close` vẫn chạy (không rò fd).
    #[test]
    fn exec_loi_doc_giua_chung_van_dong_fd() {
        let image_bytes = elf_image(40);
        let mut fs = MockFs::new(&image_bytes);
        fs.read_error = Some(FsError::Io);
        let mut sys = MockSys::ok(1);
        let mut window = alloc::vec![0u8; 64];
        let error = exec(
            &mut fs,
            &mut sys,
            b"/io",
            1,
            FrameImage {
                frame: 2,
                vspace: 3,
                bytes: &mut window,
            },
            None,
        )
        .expect_err("phải lỗi");
        assert_eq!(error, ExecError::Fs(FsError::Io));
        assert_eq!(fs.closed, alloc::vec![7]);
        assert!(sys.calls.is_empty());
    }

    /// Kernel từ chối `Tcb.Exec` (W^X **4**, hết bộ nhớ **9**, arch **18**…) ⇒ trả **nguyên** mã.
    #[test]
    fn exec_bi_kernel_tu_choi_tra_nguyen_ma_abi() {
        for code in [4u64, 5, 9, 10, 18] {
            let image_bytes = elf_image(24);
            let mut fs = MockFs::new(&image_bytes);
            let mut sys = MockSys::fail(code);
            let mut window = alloc::vec![0u8; 64];
            let error = exec(
                &mut fs,
                &mut sys,
                b"/x",
                1,
                FrameImage {
                    frame: 2,
                    vspace: 3,
                    bytes: &mut window,
                },
                None,
            )
            .expect_err("phải lỗi");
            assert_eq!(error, ExecError::Abi(code));
            assert_eq!(error.abi_code(), code);
            assert_eq!(
                sys.calls.len(),
                1,
                "invocation vẫn được gửi (kernel là nơi từ chối)"
            );
        }
    }

    /// `exec_at_via` giữ đúng nghĩa `Ok(entry)`/`Err(code)` của kernel trên mock.
    #[test]
    fn exec_at_via_doc_ket_qua_thanh_entry_va_ma_loi() {
        let mut sys = MockSys::ok(0xDEAD_BEEF);
        assert_eq!(exec_at_via(&mut sys, 1, 2, 3, Some(4)), Ok(0xDEAD_BEEF));
        assert_eq!(sys.calls[0].2, [2, 3, 4, 0]);
        let mut sys = MockSys::fail(9);
        assert_eq!(exec_at_via(&mut sys, 1, 2, 3, None), Err(9));
        assert_eq!(sys.calls[0].2, [2, 3, 0, 0]);
    }

    /// `is_elf64_le` chấp nhận ELF64 LSB và từ chối short/magic/class/endian sai.
    #[test]
    fn kiem_elf_toi_thieu() {
        let image = elf_image(1);
        assert!(is_elf64_le(&image));
        assert!(!is_elf64_le(&[]));
        assert!(!is_elf64_le(b"\x7fELF"));
        let mut wrong_class = image.clone();
        wrong_class[4] = 1;
        assert!(!is_elf64_le(&wrong_class));
        let mut wrong_data = image;
        wrong_data[5] = 2;
        assert!(!is_elf64_le(&wrong_data));
    }

    /// `FsError::from_abi`/`abi_code` là **nghịch đảo** trên các mã đã biết và giữ mã lạ.
    #[test]
    fn fs_error_anh_xa_hai_chieu() {
        for error in [
            FsError::NotFound,
            FsError::NoAccess,
            FsError::Io,
            FsError::Invalid,
            FsError::Abi(14),
        ] {
            assert_eq!(FsError::from_abi(error.abi_code()), error);
        }
        assert_eq!(FsError::from_abi(8), FsError::NotFound);
        assert_eq!(FsError::from_abi(3), FsError::NoAccess);
        assert_eq!(FsError::from_abi(99), FsError::Abi(99));
    }
}
