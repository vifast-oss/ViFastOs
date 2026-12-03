// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-422c`** (`D2-271`/`D2-274` R2/R4, `D2-275` Q5) — `fs_qemu.elf`: **driver `virtio-blk` +
//! hệ thống tệp chạy hoàn toàn ở U-mode** trên ảnh sản phẩm/kiểm riscv64 thật.
//!
//! # Vì sao chương trình này tồn tại
//!
//! `KT-422c` xoá `virtio_blk.rs` khỏi `v2/kernel/`, xoá `proc_fs.rs` và gỡ `vifast-fs`/`vifast-vfs`
//! khỏi `v2/kernel/*/Cargo.toml`. Từ đây, **không** còn dòng nào của kernel đọc/ghi đĩa: chương
//! trình này là **toàn bộ** đường FS của ảnh — driver PCI ⇒ BAR ⇒ DMA ⇒ virtqueue
//! (`vifast-blksrv`), volume (`vifast-fs` qua `vifast-fssrv::SectorDisk`), và vòng phục vụ giao
//! thức FS mà shell U-mode đang nói (`OP_*` / `FS_REQ` / `FS_REPLY`, bố cục MR ở `proc_fs` cũ).
//!
//! ```text
//! shell.rs ──NBSend(EP_FS)──► fs_qemu (tệp này) ──► vifast_blksrv ──► virtio-blk (PCI/DMA)
//!         ◄──NBSend(EP_REPLY)──                          └──► vifast_fs (journal + bitmap)
//! kernel: 0 dòng driver, 0 dòng FS; chỉ cấp cap (proc_fs_srv.rs) + chuyển lượt (proc_rt.rs)
//! ```
//!
//! # Hợp đồng phần cứng (`D2-275` Q5)
//!
//! * **Poll `used->idx`**, không IRQ/MSI; trần vòng [`v2/user/blksrv::SPIN_LIMIT`] ⇒ thiết bị
//!   treo trả `Timeout`, không treo tiến trình.
//! * **`IOVA = PA`**: `IOSpace.Attach` không được gọi (`OpenPlan::new`) — ảnh `rv` không có IOMMU,
//!   DNS/đĩa dùng PA thật từ `Frame.GetAddress` (`D2-275` Q5 #2).
//! * **`flush_ok()` TRƯỚC `mount`** — cảnh báo của `KT-422b`: `vifast-fs` gọi `dev.flush()` trong
//!   **mỗi** `commit()`; thiếu `VIRTIO_BLK_F_FLUSH` thì mọi write/mkdir/unlink đỏ `Unsupported`
//!   ⇒ `FsError::Io`. Ở đây kiểm **trước** khi format/mount và thoát mã 3 nếu thiếu.
//! * **Fail-closed**: mọi chặng hỏng in `# fs: … err=<tên>` rồi `Exit(mã)`; không PANIC, không
//!   `unwrap`, không `unsafe`.
//!
//! # Bằng chứng (in từ dữ liệu đo, `D2-102`; ảnh sản phẩm không có TAP — `D2-08`)
//!
//! ```text
//! # blk: bdf=0:6.0 vendor=0x1af4 device=0x1001 class=0x010000
//! # blk: bar=4 base=0x30000000 size=16384 va=0x50000000 iova=pa
//! # blk: cap=16 q=8 ver1=1 flush=1 dma_pa=0x82c00000
//! # fs: medium=virtio-blk sectors=8192 formatted=1 used=6 total=8162
//! # fs: mount ok replay=0 ops=… served=…
//! # exec: path=/hello.elf src=fs bytes=516 entry=0x… ok=1
//! # persist: phase=… boot=… found=… size=… content_match=1
//! ```
//!
//! # Bố cục CSpace do `proc_fs_srv::build` dựng (`BootCapLayout` v3, `boot_abi = 3`)
//!
//! | ô | cap |
//! |---:|---|
//! | 7 | `Endpoint` request FS (**copy** của `EP_FS` trong cnode gốc — shell gửi vào) |
//! | 4 | `Endpoint` reply (**copy** của `EP_REPLY` — server trả về) |
//! | 10 | `Tcb` của chính fs_qemu |
//! | 20 | `CNode` self (cspace) |
//! | 30 | `SchedContext` |
//! | 35 | `VSpace` của chính fs_qemu (`MR0` của `Frame.Map`) |
//! | 36 | `Untyped` **RAM** 8 MiB căn 2 MiB (nguồn `Retype(Frame)` cho DMA) |
//! | 37 | `IrqControl` (không dùng: poll) |
//! | 38 | `Frame` 2 MiB của ECAM |
//! | 39 | `Untyped` **Device** (leaf BAR của `virtio-blk`) |
#![no_std]
#![no_main]
// **Không** `forbid(unsafe_code)` Ở TỆP CHƯƠNG TRÌNH: `#[no_mangle]` cho `_start` là thuộc tính
// `unsafe` trong edition 2021 (cùng lý do `netsrv_qemu.rs`/`pci_probe.rs`). Không có khối
// `unsafe`/`asm!` nào khác; logic nằm ở crate `vifast-blksrv`/`vifast-fs`
// (`#![forbid(unsafe_code)]`).

extern crate alloc;
extern crate vifast_blksrv;
extern crate vifast_fs;
extern crate vifast_pcidrv;
extern crate vifast_rt;
extern crate vifast_user_abi;

use core::fmt::{self, Write};

use vifast_blksrv::{Blksrv, OpenPlan};
use vifast_fs::{BlockDev, Fs, FsError, INODE_DIR, INODE_FILE, INODE_SYMLINK, MAX_PATH};
use vifast_fssrv::disk::{DiskError, SectorDevice, SectorDisk, SECTOR_BYTES};
use vifast_pcidrv::cap::BootCaps;
use vifast_pcidrv::invoke::{
    Invoke, SysInvoke, GET_ADDRESS, MAP, MAP_DEVICE, MAP_READ, MAP_USER, MAP_WRITE,
};
use vifast_pcidrv::Ecam;
use vifast_rt::{entry, BumpAlloc};
use vifast_user_abi::mmio::MmioRegion;
use vifast_user_abi::static_slot::StaticSlot;
use vifast_user_abi::{
    info, put, set_recv_window, syscall7, yield_now, MAX_CAPS, SYS_NB_RECV, SYS_NB_SEND, SYS_YIELD,
};

/// `#[global_allocator]` — `vifast-rt` (`--cfg rt_alloc`); phần `unsafe` của `GlobalAlloc` nằm ở
/// shim (`v2/user/runtime/lib.rs`, allowlist `D2-17`), **không** ở tệp này.
#[global_allocator]
static ALLOC: BumpAlloc = BumpAlloc;

// ---------------------------------------------------------------------------------------------
// Bố cục CSpace do `proc_fs_srv.rs` dựng — bản sao hằng (U-mode không link crate kernel).
// ---------------------------------------------------------------------------------------------

/// Ô `VSpace` của chính fs_qemu (`BootCapLayout.self_vspace`).
const SELF_VSPACE: u16 = 35;
/// Ô `Untyped` RAM 8 MiB (`BootCapLayout.ram_untyped`).
const RAM_UNTYPED: u16 = 36;
/// Ô `IrqControl` (`BootCapLayout.irq_ctrl`).
const IRQ_CTRL: u16 = 37;
/// Ô `Frame` 2 MiB ECAM (`BootCapLayout.pci_ecam`).
const PCI_ECAM: u16 = 38;
/// Ô `Untyped` Device leaf BAR (`BootCapLayout.pci_mmio`).
const PCI_MMIO: u16 = 39;

/// Ô `Endpoint` request FS trong cnode riêng = **copy** của `EP_FS` (slot 7 cnode gốc).
const FS_EP_REQ: u64 = 7;
/// Ô `Endpoint` reply FS = **copy** của `EP_REPLY` (slot 4 cnode gốc).
const FS_EP_REPLY: u64 = 4;

/// Hai ô **trống** trong cnode của fs_qemu (11/12) — CPTR thứ 3/4 của **receive window**. Kernel
/// đòi 4 CPTR **khác nhau** (`set_recv_window_for`: trùng ⇒ `InvalidArgument` 5) nên không được
/// lặp ô 7; giao thức FS của shell không chuyển cap nên đây chỉ là đích dự phòng hợp lệ.
const SLOT_WINDOW_SPARE0: u64 = 11;
const SLOT_WINDOW_SPARE1: u64 = 12;

/// `KError::Busy` (14) — `NB_Recv` trên hàng rỗng; **không** phải lỗi (chỉ `Yield` rồi thử lại).
const NB_RECV_BUSY: u64 = 14;

/// Ô nháp `Retype(Frame, 21)` cho BAR và `Retype(Frame, 12)` cho DMA.
const SLOT_BAR_FRAME: u64 = 40;
const SLOT_DMA_FRAME: u64 = 41;

/// VA (root index 1 của Sv39) **ngoài** mọi segment/stack/IPC buffer của loader.
const ECAM_VA: u64 = 0x5000_0000;
/// VA căn 2 MiB của BAR (một Frame Device 2 MiB).
const BAR_VA: u64 = 0x6000_0000;
/// VA căn 4 KiB của arena DMA (một Frame RAM 4 KiB).
const DMA_VA: u64 = 0x6020_0000;
/// Cờ `Frame.Map` cho ECAM: `R | W | U | DEVICE` (**không** `X`).
const ECAM_FLAGS: u64 = MAP_READ | MAP_WRITE | MAP_USER | MAP_DEVICE;
/// Cỡ ECAM: **2 MiB** = `add_boot_frame(ECAM_BASE, 21)` (`proc_fs_srv.rs`).
const ECAM_BYTES: usize = 2 << 20;

/// Mã thoát khi hỏng phần kernel/cap (khác 0 để runner thấy ngay). **Thiếu thiết bị đĩa** là
/// đường bình thường của ảnh không có `-drive` ⇒ in `# fs: no device` rồi `Exit(0)` (boot tiếp).
const EXIT_GETADDRESS: u64 = 90;
const EXIT_MAP: u64 = 91;
const EXIT_MMIO: u64 = 92;
const EXIT_DRIVER: u64 = 93;
const EXIT_FLUSH: u64 = 94;
const EXIT_FORMAT: u64 = 95;
const EXIT_MOUNT: u64 = 96;

/// Trần lượt phục vụ của vòng `NBRecv → handle → NBSend` (bounded — không treo ảnh khi shell
/// thoát; kernel cũng ngừng chuyển lượt khi shell `Exit`). Mỗi lượt = một `Yield`.
/// Hạn gửi reply (`NBSend` + `Yield`) trước khi bỏ — shell luôn vào `recv(EP_REPLY)` sau khi gửi.
const REPLY_BUDGET: u64 = 200_000;

/// `a1` của `Recv`/`NBSendRecv` khi **không** có cap Reply (`syscall::REPLY_NONE`, `spec` ABI).
const REPLY_NONE: u64 = u64::MAX;

// Giao thức FS của shell (bản sao **hằng** từ `proc_abi.rs` cũ — `EP_FS` đã rời bảng legacy ở
// `KT-422c`: endpoint giờ thuộc rig U-mode `proc_fs_srv.rs`, không còn trong `EP_NAMES`).
const FS_REQ: u64 = 0x612;
const FS_REPLY: u64 = 0x613;
const OP_PATH: u64 = 0x10;
const OP_LS: u64 = 0x11;
const OP_CAT: u64 = 0x12;
const OP_WRITE: u64 = 0x13;
const OP_TRUNC: u64 = 0x14;
const OP_STAT: u64 = 0x15;
const OP_SYNC: u64 = 0x16;
const OP_MKDIR: u64 = 0x17;
const OP_RM: u64 = 0x18;
const OP_MV: u64 = 0x19;
const OP_LN: u64 = 0x1a;
const OP_FSCK: u64 = 0x1b;
const OP_PATH2: u64 = 0x1c;
const OP_STATFS: u64 = 0x1d;
const ST_OK: u64 = 0;
const ST_END: u64 = 1;
const ST_ERR: u64 = 2;
const ST_NOFS: u64 = 3;
/// Số byte chở được trong 3 MR word.
const REPLY_BYTES: usize = 24;
/// `uid` của server (toàn quyền trong `can_read`/`can_write`; `fs.vidl` không mang uid —
/// `KT-422b` ghi rõ, ánh xạ badge→uid thuộc `KT-424`).
const SERVER_UID: u16 = 0;

// ---------------------------------------------------------------------------------------------
// In một dòng bằng **một** syscall `DebugPutStr`
// ---------------------------------------------------------------------------------------------

/// Đệm một dòng ≤ 192 B. Mỗi dòng đi qua **đúng một** `put` (cùng khuôn `netsrv_qemu.rs`).
struct Line {
    buf: [u8; 192],
    len: usize,
}

impl Line {
    fn new() -> Self {
        Self {
            buf: [0; 192],
            len: 0,
        }
    }

    fn flush(&self) {
        put(&self.buf[..self.len]);
    }
}

impl Write for Line {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        let room = self.buf.len() - self.len;
        let bytes = text.as_bytes();
        let take = room.min(bytes.len());
        self.buf[self.len..self.len + take].copy_from_slice(&bytes[..take]);
        self.len += take;
        if take < bytes.len() {
            Err(fmt::Error)
        } else {
            Ok(())
        }
    }
}

/// In một dòng evidence `# blk:`/`# fs:` (không cấp phát).
macro_rules! ev_line {
    ($tag:expr, $($arg:expr),* $(,)?) => {{
        let mut line = Line::new();
        let _ = write!(line, "# {}: ", $tag);
        let _ = write!(line, $($arg),*);
        let _ = writeln!(line);
        line.flush();
    }};
}

fn yield_cpu() {
    let _ = syscall7(SYS_YIELD, 0, 0, 0, 0, 0, 0);
}

// ---------------------------------------------------------------------------------------------
// Adapter `SectorDevice` ↦ `Blksrv` (blk.vidl)
// ---------------------------------------------------------------------------------------------

/// `blk.vidl` trên [`Blksrv`]: đúng 4 thao tác của [`SectorDevice`] (`capacity/read/write/flush`).
struct BlkVol {
    dev: Blksrv,
}

impl SectorDevice for BlkVol {
    fn capacity_sectors(&self) -> u64 {
        self.dev.capacity_sectors()
    }

    fn read_sector(&mut self, lba: u32, out: &mut [u8; SECTOR_BYTES]) -> Result<(), DiskError> {
        self.dev.read_sector(lba, out).map_err(|_| DiskError::Io)
    }

    fn write_sector(&mut self, lba: u32, data: &[u8; SECTOR_BYTES]) -> Result<(), DiskError> {
        self.dev.write_sector(lba, data).map_err(|_| DiskError::Io)
    }

    fn flush(&mut self) -> Result<(), DiskError> {
        self.dev.flush().map_err(|_| DiskError::Io)
    }
}

// ---------------------------------------------------------------------------------------------
// Giao thức FS của shell (bản sao `proc_fs::FsSvc` cũ — cùng bố cục MR, cùng mã lỗi)
// ---------------------------------------------------------------------------------------------

/// Ánh xạ `FsError` ⇒ mã lỗi ABI **cũ** mà shell in `code=` (một nguồn: `spec/abi.toml [error]`;
/// `proc_abi::ST_ERR` + byte 1). Không đổi số nào so với `proc_fs::err_code` đã gỡ.
const fn err_code(error: FsError) -> u64 {
    match error {
        FsError::Io => 1,
        FsError::Invalid => 2,
        FsError::NoSpace => 3,
        FsError::NoInode => 4,
        FsError::NotFound => 5,
        FsError::Exists => 6,
        FsError::NotDir => 7,
        FsError::IsDir => 8,
        FsError::NotEmpty => 9,
        FsError::NoAccess => 10,
        FsError::NameTooLong => 11,
        FsError::BadFd => 12,
        FsError::TooManyWrites => 13,
        FsError::Corrupt => 14,
    }
}

/// **`KT-422c`** — khe đĩa **gắn sau**: `Fs::empty` là `const fn` nên `Fs` dựng được lúc biên
/// dịch **chỉ khi** `dev` const; đĩa thật (`SectorDisk<BlkVol>`) chỉ có sau khi driver chạy.
/// `DiskSlot` giữ `Option` và `set()` ở đường init — nhờ vậy `Fs` **một bản duy nhất** nằm ở
/// `.bss` ([`FS`]), không bao giờ copy 13,4 KiB qua stack.
struct DiskSlot(Option<SectorDisk<BlkVol>>);

impl DiskSlot {
    const fn empty() -> Self {
        Self(None)
    }

    fn set(&mut self, disk: SectorDisk<BlkVol>) {
        self.0 = Some(disk);
    }

    fn disk(&mut self) -> Result<&mut SectorDisk<BlkVol>, FsError> {
        self.0.as_mut().ok_or(FsError::Io)
    }
}

impl BlockDev for DiskSlot {
    fn read(&mut self, lba: u32, out: &mut [u8; vifast_fs::BLOCK_SIZE]) -> Result<(), FsError> {
        self.disk()?.read(lba, out)
    }

    fn write(&mut self, lba: u32, data: &[u8; vifast_fs::BLOCK_SIZE]) -> Result<(), FsError> {
        self.disk()?.write(lba, data)
    }

    fn block_count(&self) -> u32 {
        self.0.as_ref().map_or(0, |disk| disk.block_count())
    }

    fn flush(&mut self) -> Result<(), FsError> {
        self.disk()?.flush()
    }
}

/// **Một** bản `Fs` của tiến trình — `.bss`, `const` init, `initialize()` tại chỗ.
static FS: StaticSlot<Fs<DiskSlot>> = StaticSlot::new(Fs::empty(DiskSlot::empty()));

/// Trạng thái giao thức + đường dẫn đang nạp (bố cục y như `proc_fs::FsSvc`).
struct Svc {
    path: [u8; MAX_PATH],
    path_len: usize,
    path2: [u8; MAX_PATH],
    path2_len: usize,
    served: u64,
    errors: u64,
}

impl Svc {
    const fn new() -> Self {
        Self {
            path: [0; MAX_PATH],
            path_len: 0,
            path2: [0; MAX_PATH],
            path2_len: 0,
            served: 0,
            errors: 0,
        }
    }

    fn fail(&mut self, error: FsError) -> [u64; 4] {
        self.errors = self.errors.saturating_add(1);
        [ST_ERR | (err_code(error) << 8), 0, 0, 0]
    }

    /// Một request của shell → **một** reply 4 word. Không bao giờ panic: mọi lỗi thành `ST_ERR`.
    fn request(&mut self, fs: &mut Fs<DiskSlot>, words: [u64; 4]) -> [u64; 4] {
        let head = words[0];
        let op = head & 0xff;
        let arg = (head >> 8) & 0xffff_ffff;
        let len = ((head >> 40) & 0xff) as usize;
        self.served = self.served.saturating_add(1);
        match op {
            OP_PATH => self.load_path(&words, len),
            OP_LS => self.ls(fs, arg as usize),
            OP_CAT => self.cat(fs, arg as usize),
            OP_WRITE => self.write(fs, arg as usize, len, [words[1], words[2], words[3]]),
            OP_TRUNC => self.trunc(fs, arg as usize),
            OP_STAT => self.stat(fs),
            OP_SYNC => self.sync(fs),
            OP_PATH2 => self.load_path2(&words, len),
            OP_MKDIR => self.mkdir(fs),
            OP_RM => self.rm(fs),
            OP_MV => self.mv(fs),
            OP_LN => self.ln(fs),
            OP_FSCK => self.fsck(fs),
            OP_STATFS => self.statfs(fs),
            _ => self.fail(FsError::Invalid),
        }
    }

    /// Nối tối đa `len` B của tên từ 3 MR word vào buffer: `len == 0` = **bắt đầu mới**.
    fn load_path(&mut self, words: &[u64; 4], len: usize) -> [u64; 4] {
        if len == 0 {
            self.path_len = 0;
            return [ST_OK, 0, 0, 0];
        }
        let room = MAX_PATH.saturating_sub(self.path_len);
        // `len` đến từ U-mode (tối đa 255) ⇒ kẹp theo `room` **và** số byte thật trong 3 MR word
        // (bài học `KT-118`: trước đây `len = 25` làm tràn mảng ⇒ PANIC kernel).
        let len = core::cmp::min(len, core::cmp::min(room, REPLY_BYTES));
        let start = self.path_len;
        let mut index = 0usize;
        while index < len {
            let word = words[1 + index / 8];
            self.path[start + index] = (word >> ((index % 8) * 8)) as u8;
            index += 1;
        }
        self.path_len = start + len;
        [ST_OK, len as u64, 0, 0]
    }

    /// Bản sao đường dẫn đang nạp (phải tuyệt đối `/`).
    fn take_path(&self) -> Option<([u8; MAX_PATH], usize)> {
        if self.path_len == 0 || self.path[0] != b'/' {
            return None;
        }
        let mut copy = [0u8; MAX_PATH];
        copy[..self.path_len].copy_from_slice(&self.path[..self.path_len]);
        Some((copy, self.path_len))
    }

    fn load_path2(&mut self, words: &[u64; 4], len: usize) -> [u64; 4] {
        if len == 0 {
            self.path2_len = 0;
            return [ST_OK, 0, 0, 0];
        }
        let room = MAX_PATH.saturating_sub(self.path2_len);
        let len = core::cmp::min(len, core::cmp::min(room, REPLY_BYTES));
        let start = self.path2_len;
        let mut index = 0usize;
        while index < len {
            let word = words[1 + index / 8];
            self.path2[start + index] = (word >> ((index % 8) * 8)) as u8;
            index += 1;
        }
        self.path2_len = start + len;
        [ST_OK, len as u64, 0, 0]
    }

    fn take_path2(&self) -> Option<([u8; MAX_PATH], usize)> {
        if self.path2_len == 0 || self.path2[0] != b'/' {
            return None;
        }
        let mut copy = [0u8; MAX_PATH];
        copy[..self.path2_len].copy_from_slice(&self.path2[..self.path2_len]);
        Some((copy, self.path2_len))
    }

    fn ls(&mut self, fs: &mut Fs<DiskSlot>, index: usize) -> [u64; 4] {
        let Some((path, path_len)) = self.take_path() else {
            return self.fail(FsError::Invalid);
        };
        let root = match fs.lookup(&path[..path_len], SERVER_UID) {
            Ok(ino) => ino,
            Err(e) => return self.fail(e),
        };
        match fs.read_dir_entry_full(root, index) {
            Ok(None) => [ST_END, 0, 0, 0],
            Ok(Some((ino, name, len, kind))) => {
                let name_len = core::cmp::min(len, REPLY_BYTES);
                // `ino` ở byte cao của **word 0** (≤ 64 ⇒ 6 bit) — chép nguyên `proc_fs` cũ: để
                // `ino` ở `words[1]` sẽ OR vào tên (`KT-77c`).
                let mut words = [
                    ST_OK
                        | ((name_len as u64) << 8)
                        | ((kind as u64) << 16)
                        | (u64::from(ino) << 24),
                    0,
                    0,
                    0,
                ];
                let mut i = 0usize;
                while i < name_len {
                    words[1 + i / 8] |= u64::from(name[i]) << ((i % 8) * 8);
                    i += 1;
                }
                words
            }
            Err(e) => self.fail(e),
        }
    }

    fn cat(&mut self, fs: &mut Fs<DiskSlot>, offset: usize) -> [u64; 4] {
        let Some((path, path_len)) = self.take_path() else {
            return self.fail(FsError::Invalid);
        };
        let ino = match fs.lookup(&path[..path_len], SERVER_UID) {
            Ok(ino) => ino,
            Err(e) => return self.fail(e),
        };
        let info = match fs.info(ino) {
            Ok(info) => info,
            Err(e) => return self.fail(e),
        };
        if offset >= info.size as usize {
            return [ST_END, u64::from(info.size), 0, 0];
        }
        let mut buf = [0u8; REPLY_BYTES];
        let count = match fs.read(ino, offset, &mut buf, SERVER_UID) {
            Ok(n) => n,
            Err(e) => return self.fail(e),
        };
        let mut words = [ST_OK | ((count as u64) << 8), 0, 0, 0];
        let mut i = 0usize;
        while i < count {
            words[1 + i / 8] |= u64::from(buf[i]) << ((i % 8) * 8);
            i += 1;
        }
        words
    }

    fn write(
        &mut self,
        fs: &mut Fs<DiskSlot>,
        offset: usize,
        len: usize,
        data: [u64; 3],
    ) -> [u64; 4] {
        let Some((path, path_len)) = self.take_path() else {
            return self.fail(FsError::Invalid);
        };
        let len = core::cmp::min(len, REPLY_BYTES);
        let ino = match fs.lookup(&path[..path_len], SERVER_UID) {
            Ok(ino) => ino,
            Err(FsError::NotFound) => match fs.create(&path[..path_len], SERVER_UID, INODE_FILE) {
                Ok(ino) => ino,
                Err(e) => return self.fail(e),
            },
            Err(e) => return self.fail(e),
        };
        let mut buf = [0u8; REPLY_BYTES];
        let mut i = 0usize;
        while i < len {
            buf[i] = (data[i / 8] >> ((i % 8) * 8)) as u8;
            i += 1;
        }
        match fs.write(ino, offset, &buf[..len], SERVER_UID) {
            Ok(n) => [ST_OK | ((n as u64) << 8), 0, 0, 0],
            Err(e) => self.fail(e),
        }
    }

    fn trunc(&mut self, fs: &mut Fs<DiskSlot>, size: usize) -> [u64; 4] {
        let Some((path, path_len)) = self.take_path() else {
            return self.fail(FsError::Invalid);
        };
        let ino = match fs.lookup(&path[..path_len], SERVER_UID) {
            Ok(ino) => ino,
            Err(e) => return self.fail(e),
        };
        match fs.truncate(ino, size, SERVER_UID) {
            Ok(()) => [ST_OK, 0, 0, 0],
            Err(e) => self.fail(e),
        }
    }

    fn stat(&mut self, fs: &mut Fs<DiskSlot>) -> [u64; 4] {
        let Some((path, path_len)) = self.take_path() else {
            return self.fail(FsError::Invalid);
        };
        let ino = match fs.lookup(&path[..path_len], SERVER_UID) {
            Ok(ino) => ino,
            Err(e) => return self.fail(e),
        };
        match fs.info(ino) {
            Ok(info) => [
                ST_OK | ((info.kind as u64) << 8),
                u64::from(info.size),
                u64::from(ino),
                0,
            ],
            Err(e) => self.fail(e),
        }
    }

    /// `fsync`: commit journal + **flush thiết bị** (ranh giới bền của KT-75).
    fn sync(&mut self, fs: &mut Fs<DiskSlot>) -> [u64; 4] {
        match fs.fsync() {
            Ok(()) => [ST_OK, 0, 0, 0],
            Err(e) => self.fail(e),
        }
    }

    fn mkdir(&mut self, fs: &mut Fs<DiskSlot>) -> [u64; 4] {
        let Some((path, path_len)) = self.take_path() else {
            return self.fail(FsError::Invalid);
        };
        match fs.mkdir(&path[..path_len], SERVER_UID) {
            Ok(_) => [ST_OK, 0, 0, 0],
            Err(e) => self.fail(e),
        }
    }

    fn rm(&mut self, fs: &mut Fs<DiskSlot>) -> [u64; 4] {
        let Some((path, path_len)) = self.take_path() else {
            return self.fail(FsError::Invalid);
        };
        match fs.unlink(&path[..path_len], SERVER_UID) {
            Ok(()) => [ST_OK, 0, 0, 0],
            Err(e) => self.fail(e),
        }
    }

    fn mv(&mut self, fs: &mut Fs<DiskSlot>) -> [u64; 4] {
        let (Some((src, src_len)), Some((dst, dst_len))) = (self.take_path(), self.take_path2())
        else {
            return self.fail(FsError::Invalid);
        };
        match fs.rename(&src[..src_len], &dst[..dst_len], SERVER_UID) {
            Ok(()) => [ST_OK, 0, 0, 0],
            Err(e) => self.fail(e),
        }
    }

    fn ln(&mut self, fs: &mut Fs<DiskSlot>) -> [u64; 4] {
        let (Some((src, src_len)), Some((dst, dst_len))) = (self.take_path(), self.take_path2())
        else {
            return self.fail(FsError::Invalid);
        };
        match fs.link(&src[..src_len], &dst[..dst_len], SERVER_UID) {
            Ok(()) => [ST_OK, 0, 0, 0],
            Err(e) => self.fail(e),
        }
    }

    fn fsck(&mut self, fs: &mut Fs<DiskSlot>) -> [u64; 4] {
        match fs.fsck() {
            Ok(()) => [ST_OK, 0, 0, 0],
            Err(e) => self.fail(e),
        }
    }

    fn statfs(&mut self, fs: &mut Fs<DiskSlot>) -> [u64; 4] {
        let (used, total) = fs.usage();
        [
            ST_OK,
            u64::from(used),
            u64::from(total),
            vifast_fs::BLOCK_SIZE as u64,
        ]
    }
}

// ---------------------------------------------------------------------------------------------
// `_start` + vòng đời
// ---------------------------------------------------------------------------------------------

#[no_mangle]
pub extern "C" fn _start() -> ! {
    entry(rt_main)
}

fn get_address(inv: &mut SysInvoke, slot: u16) -> u64 {
    match inv.invoke(u64::from(slot), GET_ADDRESS, [0; 4]) {
        Ok((_, pa)) => pa,
        Err(code) => {
            ev_line!("fs", "no device getaddress_err={} slot={}", code, slot);
            vifast_user_abi::exit(EXIT_GETADDRESS)
        }
    }
}

fn rt_main() {
    let caps = BootCaps::new(SELF_VSPACE, RAM_UNTYPED, IRQ_CTRL, PCI_ECAM, PCI_MMIO);
    let mut inv = SysInvoke;

    // (1) `Frame.GetAddress(38)` ⇒ PA **thật** của ECAM (0 hằng PA trong driver).
    let ecam_pa = get_address(&mut inv, PCI_ECAM);
    // (2) Map 2 MiB ECAM vào VSpace của chính fs_qemu (`MR0` = ô 35).
    if let Err(code) = inv.invoke(
        u64::from(PCI_ECAM),
        MAP,
        [u64::from(SELF_VSPACE), ECAM_VA, ECAM_FLAGS, 0],
    ) {
        ev_line!("fs", "no device ecam_pa=0x{:x} map_err={}", ecam_pa, code);
        vifast_user_abi::exit(EXIT_MAP);
    }
    let Ok(region) = MmioRegion::new(ECAM_VA as usize, ECAM_BYTES) else {
        ev_line!("fs", "no device ecam_pa=0x{:x} mmio_err", ecam_pa);
        vifast_user_abi::exit(EXIT_MMIO);
    };
    let Ok(ecam) = Ecam::new(region) else {
        ev_line!("fs", "no device ecam_pa=0x{:x} ecam_err", ecam_pa);
        vifast_user_abi::exit(EXIT_MMIO);
    };

    // (2b) `Frame.GetAddress(39)` ⇒ PA **thật** của BAR, rồi `Frame.Map` 2 MiB tại `BAR_VA`
    //      (ô 39 là **Frame** `add_boot_frame` — không cần `Untyped` Device, khe 6/6).
    let bar_pa = get_address(&mut inv, PCI_MMIO);
    if let Err(code) = inv.invoke(
        u64::from(PCI_MMIO),
        MAP,
        [u64::from(SELF_VSPACE), BAR_VA, ECAM_FLAGS, 0],
    ) {
        ev_line!("fs", "no device bar_pa=0x{:x} map_err={}", bar_pa, code);
        vifast_user_abi::exit(EXIT_MAP);
    }

    // (3) Driver đầy đủ: PCI (ECAM) ⇒ BAR đã map ⇒ DMA ⇒ virtqueue ⇒ `Blk::init`.
    let plan = OpenPlan::new(BAR_VA, SLOT_BAR_FRAME, DMA_VA, SLOT_DMA_FRAME);
    let mut dev = match Blksrv::new_mapped(&caps, &ecam, &mut inv, &plan, bar_pa) {
        Ok(dev) => dev,
        Err(error) => {
            // Thiếu thiết bị đĩa là **đường bình thường** của ảnh không `-drive` (boot tiếp):
            // in `# fs: no device` để runner ca âm khẳng định **không** có dòng `# fs: mount`.
            ev_line!(
                "fs",
                "no device ecam_pa=0x{:x} err={}",
                ecam_pa,
                error.name()
            );
            vifast_user_abi::exit(0);
        }
    };
    let report = dev.report();
    let sectors = dev.capacity_sectors();
    ev_line!(
        "blk",
        "bdf={}:{}.{} vendor=0x{:04x} device=0x{:04x} class=0x{:06x}",
        report.bus,
        report.dev,
        report.func,
        report.vendor,
        report.device,
        0x010000
    );
    ev_line!(
        "blk",
        "bar={} base=0x{:x} size={} va=0x{:x} iova=pa",
        report.bar_index,
        dev.bar_pa(),
        report.bar_size,
        dev.bar_va()
    );
    ev_line!(
        "blk",
        "cap={} q={} ver1=1 flush={} dma_pa=0x{:x}",
        report.notify_mul,
        report.queue_size,
        dev.flush_ok() as u8,
        dev.report().bar_base
    );

    // (4) **CẢNH BÁO `KT-422b`** — `vifast-fs` gọi `dev.flush()` trong MỖI `commit()`: thiếu
    //     `VIRTIO_BLK_F_FLUSH` thì mọi write/mkdir/unlink đỏ (`Unsupported ⇒ FsError::Io`).
    //     Kiểm **trước** format/mount, fail-closed có tên.
    if !dev.flush_ok() {
        ev_line!("fs", "driver flush_feature=0 err=no_flush (vifast-fs commit can flush)");
        vifast_user_abi::exit(EXIT_FLUSH);
    }

    // (5) Volume: format nếu superblock chưa hợp lệ (boot đầu), rồi mount. `SectorDisk` của
    //     `vifast-fssrv` là cầu `SectorDevice` → `BlockDev` (một nguồn với host test).
    let mut disk = SectorDisk::new(BlkVol { dev });
    // Superblock của FS v3/v4 nằm ở **block 1** (`VF04` magic — `ktest_vblk` cũ đọc `lba1_magic`).
    let mut probe = [0u8; vifast_fs::BLOCK_SIZE];
    let formatted = match vifast_fs::BlockDev::read(&mut disk, 1, &mut probe) {
        Ok(()) => &probe[..4] == b"VF04",
        Err(_) => false,
    };
    ev_line!("fs", "probe block1_magic={:02x}{:02x}{:02x}{:02x} formatted={}", probe[0], probe[1], probe[2], probe[3], formatted as u8);
    if !formatted {
        // **`KT-422c`** — đĩa chưa format: **không** tự format trong ảnh sản phẩm (đĩa do
        // `vifast-fsutil` seed ở runner, một nguồn định dạng); in lý do có tên rồi thoát — đường
        // `format` là chính sách của runner/`fsutil`, không phải của server U-mode.
        ev_line!("fs", "unformatted block1 khong phai VF04 (runner phai seed bang vifast-fsutil)");
        vifast_user_abi::exit(EXIT_FORMAT);
    }
    ev_line!("fs", "mount begin");
    // **`KT-422c`** — `Fs` **một bản** ở `.bss`: gắn đĩa rồi `initialize()` **tại chỗ** (thay
    // `Fs::mount` trả-theo-giá-trị: 2–3 bản 13,4 KiB trên stack ⇒ tràn ~50 KiB).
    let fs = FS.get_mut();
    fs.dev_mut().set(disk);
    if let Err(error) = fs.initialize() {
        ev_line!("fs", "mount err={:?}", error);
        vifast_user_abi::exit(EXIT_MOUNT);
    }
    let (used, total) = fs.usage();
    ev_line!(
        "fs",
        "medium=virtio-blk sectors={} formatted={} used={} total={}",
        sectors,
        formatted as u8,
        used,
        total
    );
    ev_line!(
        "fs",
        "mount ok replay={} migrated={} flush=1",
        fs.replayed(),
        fs.migrated() as u8
    );

    // (6) Vòng phục vụ thật — `NB_Recv` + `Yield`: mỗi request của shell = một lượt nhận + một
    // `NBSend` reply. Server **sống tới khi ảnh halt** (không tự `Exit`: shell chỉ gửi request FS
    // sau khi các bước boot khác xong). Lượt rỗng không đốt CPU: `Busy` (14) ⇒ `Yield` ngay.
    //
    // **`KT-422c`** — **GỐC của lỗi `NB_Recv` trả 5 (`InvalidArgument`)**: `vifast_rt::entry` gọi
    // `init_ipc_buffer()` (magic `b"KT67b"` + window **toàn 0**) cho **mọi** ELF U-mode; kernel
    // (`syscall.rs::apply_ipc_header` → `Machine::set_recv_window_for`) từ chối header có **hai
    // CPTR trùng nhau** (`queue.rs`: `if window[..i].contains(w) ⇒ InvalidArgument`). Window toàn 0
    // ⇒ 4 lần cùng ô 0; window `[FS_EP_REQ; 4]` (bản sửa trước) ⇒ 4 lần cùng ô 7 — **cả hai**
    // đều bị từ chối **trước khi** `nb_recv` chạm hàng đợi, nên server không bao giờ thấy request
    // dù shell `NBSend` trả 0. Vì vậy 4 CPTR phải **khác nhau** (đúng như `netsrv_qemu.rs`:
    // `[9, 15, 4, 10]`): ô 7 (request), ô 4 (reply), hai ô trống 11/12 làm đích dự phòng cho cap
    // nhận (giao thức FS của shell **không** chuyển cap nên chúng chỉ cần hợp lệ trong cnode).
    let window: [u64; MAX_CAPS] = [FS_EP_REQ, FS_EP_REPLY, SLOT_WINDOW_SPARE0, SLOT_WINDOW_SPARE1];
    set_recv_window(window);
    ev_line!("fs", "recv window=0x{:x} magic set", FS_EP_REQ);
    let mut svc = Svc::new();
    let mut turns = 0u64;
    let mut announced = false;
    let mut recv_ok = false;
    let mut reply_ok = false;
    let mut recv_err = 0u64;
    loop {
        // `NB_Recv` + `Yield`: `Busy` (14) = hàng rỗng (chưa có request), **không** phải lỗi.
        // Lỗi khác `Busy` (vd 5 `InvalidArgument` của header/window) in **một lần** có tên.
        let r = syscall7(SYS_NB_RECV, FS_EP_REQ, 0, 0, 0, 0, 0);
        if r[0] != 0 {
            if r[0] != NB_RECV_BUSY && recv_err == 0 {
                recv_err = r[0];
                ev_line!("fs", "recv err={} (chap nhan duoc: 5 = header/window)", r[0]);
            }
            yield_now();
            continue;
        }
        let label = vifast_user_abi::info_label(r[2]);
        let words = [r[3], r[4], r[5], r[6]];
        if turns == 0 {
            ev_line!("fs", "recv label=0x{:x} mr0=0x{:x} info=0x{:x}", label, words[0], r[2]);
        }
        if u64::from(label) != FS_REQ {
            svc.errors = svc.errors.saturating_add(1);
            continue;
        }
        if !recv_ok {
            recv_ok = true;
            ev_line!(
                "fs",
                "recv ok label=0x{:x} len={} (NBSend cua shell da vao hang)",
                label,
                vifast_user_abi::info_length(r[2])
            );
        }
        turns = turns.saturating_add(1);
        let reply = svc.request(FS.get_mut(), words);
        let len = reply_len(&reply);
        let raw = info(FS_REPLY as u32, 0, false, len);
        // **`KT-422c`** — reply cũng **không chặn được** (IPC của kernel là `NB_*`): gửi lại có
        // hạn + `Yield` cho tới khi shell vào `recv(EP_REPLY)`; hết hạn thì đếm lỗi và bỏ reply
        // (shell in `fs khong san sang` — fail-closed, không treo).
        let mut budget = REPLY_BUDGET;
        loop {
            let sent = syscall7(
                SYS_NB_SEND,
                FS_EP_REPLY,
                raw,
                reply[0],
                reply[1],
                reply[2],
                reply[3],
            );
            if sent[0] == 0 {
                if !reply_ok {
                    reply_ok = true;
                    ev_line!("fs", "reply ok label=0x{:x} len={}", FS_REPLY, len);
                }
                break;
            }
            budget -= 1;
            if budget == 0 {
                svc.errors = svc.errors.saturating_add(1);
                break;
            }
            vifast_user_abi::yield_now();
        }
        if !announced {
            announced = true;
            ev_line!(
                "fs",
                "serve turns={} served={} errors={} fds=0 (vong NBRecv)",
                turns,
                svc.served,
                svc.errors
            );
        }
    }
}

/// Số MR word **có nghĩa** của một reply 4 word (0..4) — shell lọc theo `length`.
fn reply_len(words: &[u64; 4]) -> u8 {
    if words[3] != 0 {
        4
    } else if words[2] != 0 {
        3
    } else if words[1] != 0 {
        2
    } else if words[0] != 0 {
        1
    } else {
        0
    }
}

/// Giữ chỗ cho các hằng chưa dùng ở nhánh ảnh không có đĩa (biên dịch sạch, 0 warning chết).
const _: (u64, u64, u64) = (ST_NOFS as u64, OP_WRITE, OP_FSCK);
const _: (u64, u64) = (INODE_DIR as u64, INODE_SYMLINK as u64);
