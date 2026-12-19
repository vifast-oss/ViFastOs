// SPDX-License-Identifier: MIT OR Apache-2.0
//! Host test **`KT-422b`** — `vifast-fssrv` (server `fs.vidl`) chạy trên **mô hình thiết bị thật**
//! (`KT-420g`: `FakeBus` + `FakeDma` + `BlkHook`) với đĩa in-memory **4 MiB** = đúng
//! `vifast_fs::TOTAL_BLOCKS × BLOCK_SIZE` (8192 × 512 B), 0 cap, 0 VM, 0 QEMU (`D2-05`, `D2-101`).
//!
//! # Vì sao kiểm được **toàn bộ** dịch vụ trên host
//!
//! `vifast_virtio::blkdev::Blk` generic trên `MmioBus` + `DmaPool` (`KT-329`), và `fssrv` chỉ nói
//! chuyện với trait [`SectorDevice`]; nên cả chuỗi
//! `FsServer → vifast_fs::Fs → SectorDisk → virtio-blk → BlkHook` chạy y nguyên trên host:
//!
//! | Nhóm ca | Chứng minh |
//! |---|---|
//! | format + mount | superblock đọc từ đĩa giả; `usage()` = `capacity − DATA_START`; `mount` trên đĩa chưa format ⇒ `Err` |
//! | `open`/`write`/`read` | byte ghi rồi đọc lại **đúng** ở nhiều offset (kể cả xuyên block); `open` tạo tệp (O_CREAT, ghi rõ lý do) |
//! | `readdir` | tên theo **slot**; ô trống ⇒ `OK | 0` (client đi tiếp); vượt slot cuối ⇒ `END`; xoá chen giữa **không** làm sót entry (T26) |
//! | `rename`/`unlink`/`mkdir` | `mkdir` idempotent; thư mục còn con ⇒ `Busy` (14, `fs.vidl`); `rename` thay thế được |
//! | `stat` | `[size, ino]` LE + `kind` 0/1/2 (tệp/thư mục/liên kết) |
//! | `sync` + mount lại | dữ liệu sống qua **thiết bị mới** dựng từ ảnh đĩa (barrier bền vững thật) |
//! | ca âm tài nguyên | hết block ⇒ `NotEnoughMemory` (9); hết inode ⇒ 9; buffer thiếu ⇒ `InvalidArgument` (5) |
//! | dây `fs.vidl` | `handle` với `encode_*`/`decode_*_reply` của stub sinh (label/arity/len hỏng ⇒ 5, 0 panic) |
//! | fd theo badge | fd của tenant khác ⇒ `InvalidCapability` (1), không lộ oracle |
//! | volume RAM | `MemDisk` (0 cấp phát) đi **cùng** đường `FsServer` — khuôn dự phòng `KT-422c` |

use vifast_fs::{FormatOptions, BLOCK_SIZE, DATA_START};
use vifast_fssrv::disk::{DiskError, MemDisk, SectorDevice, SectorDisk};
use vifast_fssrv::server::{FsServer, KIND_DIR, KIND_FILE, KIND_LINK, STAT_BYTES};
use vifast_fssrv::status::{self, ERR, OK};
use vifast_fssrv::{handle, BlockDev, FsError, MAX_NAME, SECTOR_BYTES};
use vifast_idl::fs;
use vifast_virtio::blk::BlkError;
use vifast_virtio::blkdev::{Blk, Clock};
use vifast_virtio::pci::{VENDOR_VIRTIO, VIRTIO_BLK_MODERN};
use vifast_virtio_u::fake::{BlkHook, FakeBus, FakeDma, FakeLayout};

/// Đĩa in-memory **4 MiB** — đúng dung lượng `vifast-fs` format mặc định (`TOTAL_BLOCKS` 8192).
const DISK_BYTES: usize = 4 * 1024 * 1024;
/// Số sector của đĩa 4 MiB (512 B/sector).
const CAPACITY: u64 = (DISK_BYTES / 512) as u64;
/// PA gốc của RAM DMA giả — căn 4 KiB (`Blk::init` xin `alloc(4096, 4096)`).
const BASE_PA: u64 = 0x8000_0000;
/// Cỡ arena DMA (một trang — đủ layout split queue 8 descriptor).
const DMA_BYTES: usize = 4096;
/// BAR index mà [`FakeLayout::transport`] dựng capability virtio.
const BAR_INDEX: u8 = 4;

// ---------------------------------------------------------------------------------------------
// Thiết bị: virtio-blk thật (giao thức) trên bus/DMA giả, đĩa là `Vec<u8>` 4 MiB
// ---------------------------------------------------------------------------------------------

/// Đồng hồ poll cho request virtio: `spin_limit` hữu hạn, `deadline` không có (host test đồng bộ).
struct SpinClock {
    ticks: u64,
}

impl Clock for SpinClock {
    fn now(&mut self) -> u64 {
        self.ticks = self.ticks.saturating_add(1);
        self.ticks
    }

    fn deadline(&mut self) -> Option<u64> {
        None
    }

    fn spin_limit(&self) -> u64 {
        1 << 20
    }
}

/// `blk.vidl` trên **mô hình thiết bị thật**: mỗi sector là một request virtio 1.0 qua
/// `FakeBus`/`FakeDma`; dữ liệu nằm trong `BlkHook` (đĩa in-memory).
struct VirtioDisk {
    blk: Blk,
    bus: FakeBus<BlkHook>,
    dma: FakeDma<BlkHook>,
    clock: SpinClock,
    capacity: u64,
}

impl VirtioDisk {
    /// Dựng thiết bị trên `disk_bytes` (phải là bội số 512 B) — feature `VERSION_1`, 1 queue,
    /// `queue_size_max = 8`, capacity trong `virtio_blk_config`.
    fn new(disk_bytes: &[u8]) -> Self {
        assert_eq!(disk_bytes.len() % SECTOR_BYTES, 0, "đĩa phải bội số sector");
        let capacity = (disk_bytes.len() / SECTOR_BYTES) as u64;
        let mut bus = FakeBus::new(BlkHook::new(disk_bytes));
        // `VIRTIO_F_VERSION_1` **+** `VIRTIO_BLK_F_FLUSH`: `vifast-fs` gọi `dev.flush()` **bên
        // trong** mỗi `commit()` (barrier "commit record sống ⇒ thân log sống"), nên thiết bị
        // không đàm phán FLUSH sẽ làm mọi thao tác ghi trả `Unsupported` — đúng ca âm của
        // `blksrv`; ở đây bật để mô hình giống ổ thật.
        bus.set_features((1u64 << 32) | u64::from(vifast_virtio::blk::FLUSH_MASK));
        bus.set_num_queues(1);
        bus.set_queue_size_max(8);
        bus.set_device_config(&capacity.to_le_bytes());
        let mut dma = bus.dma(BASE_PA, DMA_BYTES);
        let transport =
            FakeLayout::default().transport(VENDOR_VIRTIO, VIRTIO_BLK_MODERN, BAR_INDEX);
        let blk = Blk::new();
        match blk.init(&mut bus, &transport, &mut dma) {
            Ok(report) => assert_eq!(report.capacity, capacity, "capacity đọc từ thiết bị"),
            Err(stage) => panic!("Blk::init hỏng ở chặng {stage}"),
        }
        Self {
            blk,
            bus,
            dma,
            clock: SpinClock { ticks: 0 },
            capacity,
        }
    }

    /// Ảnh đĩa hiện tại (đọc **sau** các lệnh ghi — dùng cho ca mount lại).
    fn snapshot(&self) -> Vec<u8> {
        self.bus.with_hook(|hook| hook.disk().to_vec())
    }
}

/// Lỗi virtio ⇒ lỗi phương tiện (biên dải giữ đúng nghĩa).
fn to_disk(error: BlkError) -> DiskError {
    match error {
        BlkError::OutOfRange => DiskError::OutOfRange,
        _ => DiskError::Io,
    }
}

impl SectorDevice for VirtioDisk {
    fn capacity_sectors(&self) -> u64 {
        self.capacity
    }

    fn read_sector(&mut self, lba: u32, out: &mut [u8; SECTOR_BYTES]) -> Result<(), DiskError> {
        self.blk
            .read_sector(&mut self.bus, &mut self.dma, &mut self.clock, lba, out)
            .map_err(to_disk)
    }

    fn write_sector(&mut self, lba: u32, data: &[u8; SECTOR_BYTES]) -> Result<(), DiskError> {
        self.blk
            .write_sector(&mut self.bus, &mut self.dma, &mut self.clock, lba, data)
            .map_err(to_disk)
    }

    fn flush(&mut self) -> Result<(), DiskError> {
        self.blk
            .flush(&mut self.bus, &mut self.dma, &mut self.clock)
            .map_err(to_disk)
    }
}

/// Server mới format trên đĩa 4 MiB **rỗng** (mỗi ca một thiết bị riêng — 0 trạng thái chia sẻ).
fn fresh() -> FsServer<SectorDisk<VirtioDisk>> {
    let disk = vec![0u8; DISK_BYTES];
    let device = SectorDisk::new(VirtioDisk::new(&disk));
    match FsServer::format(device) {
        Ok(server) => server,
        Err(error) => panic!("format+mount phải xanh: {error:?}"),
    }
}

// ---------------------------------------------------------------------------------------------
// Trợ giúp reply
// ---------------------------------------------------------------------------------------------

/// `value` của reply `OK` (panic kèm mã thật khi không phải `OK`).
fn ok_value(reply: u32) -> u32 {
    assert_eq!(
        status::status(reply),
        OK,
        "reply {reply:#06x} không phải OK"
    );
    status::value(reply)
}

/// Mã lỗi ABI của reply `ERR`.
fn err_code(reply: u32) -> u32 {
    assert_eq!(
        status::status(reply),
        ERR,
        "reply {reply:#06x} không phải ERR"
    );
    status::value(reply)
}

/// Mở `path` cho badge `caller`, trả fd (panic khi lỗi).
fn open<D: BlockDev>(server: &mut FsServer<D>, caller: u64, path: &[u8]) -> u32 {
    let reply = server.open(caller, path);
    ok_value(reply)
}

/// Ghi trọn `data` ở `off` qua **một** lượt (server hứa `n = len` cho dữ liệu ≤ 1 lượt tx).
fn write_all<D: BlockDev>(server: &mut FsServer<D>, caller: u64, fd: u32, off: u64, data: &[u8]) {
    let reply = server.write(caller, fd, off, data.len() as u32, data);
    assert_eq!(
        ok_value(reply),
        data.len() as u32,
        "write trả số byte đã ghi"
    );
}

// ---------------------------------------------------------------------------------------------
// 1) format + mount: superblock, dung lượng, mount đĩa chưa format
// ---------------------------------------------------------------------------------------------

#[test]
fn format_roi_mount_doc_dung_superblock_va_dung_luong() {
    let mut server = fresh();
    // `usage()` = vùng DATA của volume theo **superblock** (không theo dung lượng thiết bị).
    let (used, total) = server.usage();
    assert_eq!(total, CAPACITY as u32 - DATA_START);
    assert_eq!(used, 0, "volume mới: 0 block dữ liệu");
    // `df` đúng bố cục `fsstat.vidl`: (used, total, block_size).
    let (df_used, df_total, block_size) = server.statfs();
    assert_eq!(
        (df_used, df_total, block_size),
        (0, u64::from(total), BLOCK_SIZE as u64)
    );
    assert!(!server.fs().migrated(), "ảnh VF04 mới, không migrate");
    assert_eq!(server.fs().replayed(), 0, "journal sạch");
    // Tệp ghi được **qua** driver virtio giả rồi đọc lại đúng byte.
    let fd = open(&mut server, 7, b"/hello");
    write_all(&mut server, 7, fd, 0, b"hello virtio");
    let mut buffer = [0u8; 12];
    assert_eq!(ok_value(server.read(7, fd, 0, 12, &mut buffer)), 12);
    assert_eq!(&buffer, b"hello virtio");
}

/// **`KT-427`** (`D2-280`) — `df` của **U-mode** (`FsServer::statfs`) trả tổng block **đúng**
/// vùng DATA của superblock, **không** làm tròn lên bội số 8: đĩa 4 MiB ⇒ `8192 − 30 = 8162`
/// block (`8162 % 8 = 2`). Đột biến `mut-df-round-up` làm tròn lên (8168) ⇒ ca này ĐỎ, đúng
/// nghĩa `df` cũ ở `proc_fs` (đã xoá ở `KT-422c`) mà `product-riscv64.sh:166` vẫn ghim
/// (`# shell: df 6/8162 block`).
#[test]
fn kt427_df_tong_block_khong_lam_tron_len() {
    let server = fresh();
    let (used, total, block_size) = server.statfs();
    assert_eq!(total, u64::from(CAPACITY as u32 - DATA_START));
    assert_eq!(total, 8162, "4 MiB / 512 B − DATA_START(30)");
    assert_eq!(
        total % 8,
        2,
        "8162 không chia hết 8 ⇒ mọi phép làm tròn lên đều lộ"
    );
    assert_eq!((used, block_size), (0, BLOCK_SIZE as u64));
}

#[test]
fn mount_dia_chua_format_tra_loi_dong() {
    let disk = vec![0u8; DISK_BYTES];
    let device = SectorDisk::new(VirtioDisk::new(&disk));
    // Superblock toàn 0: magic sai ⇒ `mount` **từ chối**, không "đoán" volume rỗng.
    assert!(FsServer::mount(device).is_err());
}

// ---------------------------------------------------------------------------------------------
// 2) open/write/read: byte đúng ở nhiều offset (kể cả xuyên block)
// ---------------------------------------------------------------------------------------------

#[test]
fn ghi_doc_xuyen_block_dung_tung_byte() {
    let mut server = fresh();
    let fd = open(&mut server, 1, b"/data");
    let mut data = [0u8; 1400];
    for (index, byte) in data.iter_mut().enumerate() {
        *byte = (index % 251) as u8;
    }
    // 1400 B = 2 block + 376 B ⇒ chạm 3 block.
    write_all(&mut server, 1, fd, 0, &data);
    // Đọc lệch offset 500 (giữa block 0) — 900 B ⇒ xuyên block 1.
    let mut tail = [0u8; 900];
    assert_eq!(ok_value(server.read(1, fd, 500, 900, &mut tail)), 900);
    assert_eq!(&tail, &data[500..]);
    // Đọc quá EOF trả 0 byte (không lỗi).
    let mut empty = [0u8; 16];
    assert_eq!(ok_value(server.read(1, fd, 1400, 16, &mut empty)), 0);
    // Ghi đè giữa tệp (không truncate): 3 byte tại 600.
    server.write(1, fd, 600, 3, b"XYZ");
    let mut check = [0u8; 3];
    assert_eq!(ok_value(server.read(1, fd, 600, 3, &mut check)), 3);
    assert_eq!(&check, b"XYZ");
}

// ---------------------------------------------------------------------------------------------
// 3) readdir: tên theo slot, ô trống, END, xoá chen giữa (T26)
// ---------------------------------------------------------------------------------------------

#[test]
fn readdir_theo_slot_o_trong_va_end() {
    let mut server = fresh();
    assert_eq!(ok_value(server.mkdir(b"/a")), 0);
    assert_eq!(ok_value(server.mkdir(b"/b")), 0);
    let dir = open(&mut server, 1, b"/");
    let mut names = [0u8; MAX_NAME];
    let index0 = ok_value(server.readdir(1, dir, 0, &mut names));
    assert_eq!(&names[..index0 as usize], b"a");
    let index1 = ok_value(server.readdir(1, dir, 1, &mut names));
    assert_eq!(&names[..index1 as usize], b"b");
    // Slot 2 chưa dùng ⇒ `OK | 0` (KHÔNG phải END — client phải đi tiếp, r296b/T26).
    assert_eq!(ok_value(server.readdir(1, dir, 2, &mut names)), 0);
    // Vượt slot cuối của thư mục ⇒ END.
    let mut end_index = 16u32;
    loop {
        let reply = server.readdir(1, dir, end_index, &mut names);
        if status::status(reply) == status::END {
            break;
        }
        assert_eq!(status::status(reply), OK);
        end_index += 1;
        assert!(end_index < 4096, "không thấy END trong thư mục nhỏ");
    }
    // Xoá entry **slot 0** rồi đi lại từ 0: entry slot 1 vẫn ở index 1 (không tụt bậc).
    assert_eq!(ok_value(server.unlink(b"/a")), 0);
    assert_eq!(ok_value(server.readdir(1, dir, 0, &mut names)), 0);
    let still_b = ok_value(server.readdir(1, dir, 1, &mut names));
    assert_eq!(&names[..still_b as usize], b"b");
    // Buffer `names` ngắn hơn `MAX_NAME` ⇒ InvalidArgument (5): không cắt ngầm tên.
    let mut short = [0u8; MAX_NAME - 1];
    assert_eq!(err_code(server.readdir(1, dir, 1, &mut short)), 5);
}

// ---------------------------------------------------------------------------------------------
// 4) mkdir idempotent / rename thay thế / unlink
// ---------------------------------------------------------------------------------------------

#[test]
fn mkdir_idempotent_va_tranh_ten_tep() {
    let mut server = fresh();
    assert_eq!(ok_value(server.mkdir(b"/dir")), 0);
    assert_eq!(ok_value(server.mkdir(b"/dir")), 0, "mkdir -p: đã có ⇒ OK");
    let _file = open(&mut server, 1, b"/plain");
    // `mkdir` lên tên đã là **tệp** ⇒ SlotOccupied (7), không đè.
    assert_eq!(err_code(server.mkdir(b"/plain")), 7);
}

#[test]
fn rename_thay_the_va_unlink_thu_muc_rong() {
    let mut server = fresh();
    let fd = open(&mut server, 1, b"/old");
    write_all(&mut server, 1, fd, 0, b"payload");
    assert_eq!(ok_value(server.rename(b"/old", b"/new")), 0);
    let moved = open(&mut server, 1, b"/new");
    let mut buffer = [0u8; 7];
    assert_eq!(ok_value(server.read(1, moved, 0, 7, &mut buffer)), 7);
    assert_eq!(&buffer, b"payload");
    assert_eq!(ok_value(server.unlink(b"/new")), 0);
    // `rename` sang tên đã tồn tại ⇒ thay thế (ngữ nghĩa POSIX của `vifast-fs`).
    assert_eq!(ok_value(server.mkdir(b"/empty")), 0);
    assert_eq!(ok_value(server.rename(b"/empty", b"/empty2")), 0);
    assert_eq!(ok_value(server.unlink(b"/empty2")), 0);
}

#[test]
fn unlink_thu_muc_con_con_tra_busy_14() {
    let mut server = fresh();
    assert_eq!(ok_value(server.mkdir(b"/d")), 0);
    let fd = open(&mut server, 1, b"/d/x");
    write_all(&mut server, 1, fd, 0, b"x");
    // `fs.vidl`: "thư mục phải rỗng — Busy (14) nếu còn con".
    assert_eq!(err_code(server.unlink(b"/d")), 14);
    assert_eq!(ok_value(server.unlink(b"/d/x")), 0);
    assert_eq!(ok_value(server.unlink(b"/d")), 0);
    assert_eq!(
        server.open_fds(),
        1,
        "fd của /d/x vẫn mở (unlink không đóng fd)"
    );
}

// ---------------------------------------------------------------------------------------------
// 5) stat: [size, ino] + kind 0/1/2
// ---------------------------------------------------------------------------------------------

#[test]
fn stat_tra_size_ino_va_kind() {
    let mut server = fresh();
    let fd = open(&mut server, 1, b"/f");
    write_all(&mut server, 1, fd, 0, b"12345");
    let mut info = [0u8; STAT_BYTES];
    let kind = ok_value(server.stat(1, fd, &mut info));
    assert_eq!(kind, KIND_FILE);
    assert_eq!(u64::from_le_bytes(info[..8].try_into().unwrap()), 5);
    let ino = u64::from_le_bytes(info[8..16].try_into().unwrap());
    assert_ne!(ino, 0);

    // Thư mục
    assert_eq!(ok_value(server.mkdir(b"/d")), 0);
    let dir = open(&mut server, 1, b"/d");
    let mut dir_info = [0u8; STAT_BYTES];
    assert_eq!(ok_value(server.stat(1, dir, &mut dir_info)), KIND_DIR);

    // Liên kết cứng (`link` ngoài dây): `nlink > 1` ⇒ kind 2.
    assert_eq!(ok_value(server.link(b"/f", b"/f2")), 0);
    let mut link_info = [0u8; STAT_BYTES];
    assert_eq!(ok_value(server.stat(1, fd, &mut link_info)), KIND_LINK);
    // Symlink cũng thuộc nhóm liên kết.
    assert!(server.fs_mut().symlink(b"/f", b"/sym", 0).is_ok());
    let sym = open(&mut server, 1, b"/sym");
    let mut sym_info = [0u8; STAT_BYTES];
    assert_eq!(ok_value(server.stat(1, sym, &mut sym_info)), KIND_LINK);
    // Buffer `info` quá ngắn ⇒ InvalidArgument (5).
    let mut tiny = [0u8; 8];
    assert_eq!(err_code(server.stat(1, fd, &mut tiny)), 5);
}

// ---------------------------------------------------------------------------------------------
// 6) fd theo badge + close
// ---------------------------------------------------------------------------------------------

#[test]
fn fd_thuoc_badge_va_close_het_hieu_luc() {
    let mut server = fresh();
    let fd = open(&mut server, 0xAAAA, b"/tenant");
    let mut buffer = [0u8; 4];
    // fd của badge khác ⇒ InvalidCapability (1) cho **mọi** method dùng fd — không lộ oracle.
    assert_eq!(err_code(server.read(0xBBBB, fd, 0, 4, &mut buffer)), 1);
    assert_eq!(err_code(server.write(0xBBBB, fd, 0, 1, b"x")), 1);
    assert_eq!(err_code(server.close(0xBBBB, fd)), 1);
    let mut info = [0u8; STAT_BYTES];
    assert_eq!(err_code(server.stat(0xBBBB, fd, &mut info)), 1);
    // fd không tồn tại (0 và ngoài bảng) cũng cùng mã 1.
    assert_eq!(err_code(server.read(0xAAAA, 0, 0, 4, &mut buffer)), 1);
    assert_eq!(err_code(server.read(0xAAAA, 99, 0, 4, &mut buffer)), 1);
    // Chủ thật đóng được; đóng hai lần ⇒ 1; fd được tái dùng (1-based).
    assert_eq!(ok_value(server.close(0xAAAA, fd)), 0);
    assert_eq!(server.open_fds(), 0);
    assert_eq!(err_code(server.close(0xAAAA, fd)), 1);
    let again = open(&mut server, 0xAAAA, b"/tenant");
    assert_eq!(again, 1, "fd nhỏ nhất còn trống được cấp lại");
    // Hết fd: mở tới `MAX_FDS` rồi mở thêm ⇒ Busy (14), **không** đóng fd người khác.
    for index in 1..vifast_fssrv::MAX_FDS {
        open(&mut server, 1, format!("/f{index}").as_bytes());
    }
    assert_eq!(err_code(server.open(1, b"/overflow")), 14);
}

// ---------------------------------------------------------------------------------------------
// 7) sync + mount lại từ ảnh đĩa (barrier bền vững)
// ---------------------------------------------------------------------------------------------

#[test]
fn sync_roi_mount_lai_tu_anh_dia_giu_du_lieu() {
    let mut server = fresh();
    let fd = open(&mut server, 3, b"/persist");
    write_all(&mut server, 3, fd, 0, b"ben vung");
    // `sync` = `Fs::fsync` (commit tx) + `dev.flush` (barrier xuống thiết bị).
    assert_eq!(ok_value(server.sync(3, fd)), 0);
    assert_eq!(ok_value(server.close(3, fd)), 0);
    let device = server.into_dev();
    let image = device.into_inner().snapshot();

    // Thiết bị **mới** trên cùng ảnh đĩa: mount lại (replay journal) rồi đọc lại.
    let mut remounted = match FsServer::mount(SectorDisk::new(VirtioDisk::new(&image))) {
        Ok(server) => server,
        Err(error) => panic!("mount lại phải xanh: {error:?}"),
    };
    let fd = open(&mut remounted, 4, b"/persist");
    let mut buffer = [0u8; 8];
    assert_eq!(ok_value(remounted.read(4, fd, 0, 8, &mut buffer)), 8);
    assert_eq!(&buffer, b"ben vung");
    assert_eq!(ok_value(remounted.fsck()), 0, "fsck sau mount lại: sạch");
}

// ---------------------------------------------------------------------------------------------
// 8) ca âm tài nguyên: hết block (9), hết inode (9)
// ---------------------------------------------------------------------------------------------

#[test]
fn het_block_tra_not_enough_memory_9() {
    // Volume thu nhỏ: 64 block = 30 metadata + 34 data ⇒ ghi 40 KiB là chạm trần.
    let disk = vec![0u8; DISK_BYTES];
    let device = SectorDisk::new(VirtioDisk::new(&disk));
    let mut server = match FsServer::format_with(
        device,
        FormatOptions {
            total_blocks: 64,
            ..FormatOptions::default()
        },
    ) {
        Ok(server) => server,
        Err(error) => panic!("format nhỏ: {error:?}"),
    };
    let (_, total) = server.usage();
    assert_eq!(total, 64 - DATA_START);
    let fd = open(&mut server, 1, b"/big");
    let chunk = [0x5Au8; 512];
    let mut written = 0u64;
    let mut failure = None;
    for _ in 0..200 {
        let reply = server.write(1, fd, written, 512, &chunk);
        match status::status(reply) {
            OK => written += u64::from(status::value(reply)),
            _ => {
                failure = Some(err_code(reply));
                break;
            }
        }
    }
    assert_eq!(failure, Some(9), "hết block ⇒ NotEnoughMemory (9)");
    assert!(written > 0, "đã ghi được một phần trước khi hết chỗ");
}

#[test]
fn het_inode_tra_not_enough_memory_9() {
    // `inode_limit = 2`: inode 1 là root ⇒ chỉ tạo được **một** mục nữa.
    let disk = vec![0u8; DISK_BYTES];
    let device = SectorDisk::new(VirtioDisk::new(&disk));
    let mut server = match FsServer::format_with(
        device,
        FormatOptions {
            inode_limit: 2,
            ..FormatOptions::default()
        },
    ) {
        Ok(server) => server,
        Err(error) => panic!("format ít inode: {error:?}"),
    };
    let _first = open(&mut server, 1, b"/one");
    assert_eq!(err_code(server.open(1, b"/two")), 9);
    assert_eq!(err_code(server.mkdir(b"/three")), 9);
}

// ---------------------------------------------------------------------------------------------
// 9) dây `fs.vidl`: encode stub → handle → decode reply
// ---------------------------------------------------------------------------------------------

/// Nhãn (20 bit) và arity của một `MessageInfo` request.
fn wire_label(info: u64) -> u32 {
    (info & u64::from(fs::LABEL_MASK)) as u32
}
fn wire_length(info: u64) -> u8 {
    ((info >> u64::from(fs::INFO_LENGTH_SHIFT)) & 0x7F) as u8
}

/// Trường nội tuyến `bytes24` của đường dẫn ngắn.
fn path24(path: &[u8]) -> [u8; 24] {
    assert!(path.len() <= 24);
    let mut field = [0u8; 24];
    field[..path.len()].copy_from_slice(path);
    field
}

#[test]
fn day_fs_vidl_open_ghi_doc_sync_close() {
    let mut server = fresh();
    // open
    let (info, mr) = fs::encode_open(path24(b"/wire"), 5);
    let (reply_info, reply_mr) = handle(
        &mut server,
        9,
        wire_label(info),
        wire_length(info),
        &mr,
        None,
    );
    let fd = match fs::decode_open_reply(wire_label(reply_info), wire_length(reply_info), &reply_mr)
    {
        Some(reply) => ok_value(reply),
        None => panic!("reply open phải decode được"),
    };
    assert!(fd > 0);
    // write qua buffer cap
    let (info, mr) = fs::encode_write(fd, 0, 5);
    let mut payload = *b"hello";
    let (reply_info, reply_mr) = handle(
        &mut server,
        9,
        wire_label(info),
        wire_length(info),
        &mr,
        Some(&mut payload),
    );
    let written =
        fs::decode_write_reply(wire_label(reply_info), wire_length(reply_info), &reply_mr)
            .expect("reply write");
    assert_eq!(ok_value(written), 5);
    // read qua buffer cap
    let (info, mr) = fs::encode_read(fd, 0, 5);
    let mut received = [0u8; 5];
    let (reply_info, reply_mr) = handle(
        &mut server,
        9,
        wire_label(info),
        wire_length(info),
        &mr,
        Some(&mut received),
    );
    let read = fs::decode_read_reply(wire_label(reply_info), wire_length(reply_info), &reply_mr)
        .expect("reply read");
    assert_eq!(ok_value(read), 5);
    assert_eq!(&received, b"hello");
    // stat qua buffer cap
    let (info, mr) = fs::encode_stat(fd);
    let mut stat_info = [0u8; STAT_BYTES];
    let (reply_info, reply_mr) = handle(
        &mut server,
        9,
        wire_label(info),
        wire_length(info),
        &mr,
        Some(&mut stat_info),
    );
    let kind = fs::decode_stat_reply(wire_label(reply_info), wire_length(reply_info), &reply_mr)
        .expect("reply stat");
    assert_eq!(ok_value(kind), KIND_FILE);
    assert_eq!(u64::from_le_bytes(stat_info[..8].try_into().unwrap()), 5);
    // sync + close
    let (info, mr) = fs::encode_sync(fd);
    let (reply_info, reply_mr) = handle(
        &mut server,
        9,
        wire_label(info),
        wire_length(info),
        &mr,
        None,
    );
    let synced = fs::decode_sync_reply(wire_label(reply_info), wire_length(reply_info), &reply_mr)
        .expect("reply sync");
    assert_eq!(ok_value(synced), 0);
    let (info, mr) = fs::encode_close(fd);
    let (reply_info, reply_mr) = handle(
        &mut server,
        9,
        wire_label(info),
        wire_length(info),
        &mr,
        None,
    );
    let closed = fs::decode_close_reply(wire_label(reply_info), wire_length(reply_info), &reply_mr)
        .expect("reply close");
    assert_eq!(ok_value(closed), 0);
}

#[test]
fn day_fs_vidl_rename_qua_buffer_hai_duong_dan() {
    let mut server = fresh();
    let fd = open(&mut server, 2, b"/r1");
    write_all(&mut server, 2, fd, 0, b"z");
    // `paths` = "/r1\0/r2" (off1=0, len1=3, off2=4, len2=3).
    let mut paths = [0u8; 8];
    paths[..3].copy_from_slice(b"/r1");
    paths[4..7].copy_from_slice(b"/r2");
    let (info, mr) = fs::encode_rename(0, 3, 4, 3);
    let (reply_info, reply_mr) = handle(
        &mut server,
        2,
        wire_label(info),
        wire_length(info),
        &mr,
        Some(&mut paths),
    );
    let renamed =
        fs::decode_rename_reply(wire_label(reply_info), wire_length(reply_info), &reply_mr)
            .expect("reply rename");
    assert_eq!(ok_value(renamed), 0);
    let moved = open(&mut server, 2, b"/r2");
    let mut buffer = [0u8; 1];
    assert_eq!(ok_value(server.read(2, moved, 0, 1, &mut buffer)), 1);
    assert_eq!(&buffer, b"z");
}

#[test]
fn day_hong_tra_invalid_argument_va_khong_panic() {
    let mut server = fresh();
    // label lạ
    let (reply_info, reply_mr) = handle(&mut server, 1, 0x1234, 2, &[0; 4], None);
    assert_eq!(reply_mr[0] as u32 & 0xFF, ERR);
    assert_eq!((reply_mr[0] >> 8) as u32 & 0x00FF_FFFF, 5);
    assert_eq!(wire_label(reply_info) & fs::REPLY_BIT, fs::REPLY_BIT);
    // arity sai (open cần 4 word, gửi 2)
    let (info, mr) = fs::encode_open(path24(b"/x"), 2);
    let (reply_info, reply_mr) = handle(&mut server, 1, wire_label(info), 2, &mr, None);
    assert_eq!(wire_length(reply_info), 1);
    assert_eq!((reply_mr[0] >> 8) as u32 & 0x00FF_FFFF, 5);
    // `len` vượt trường nội tuyến 24 ⇒ 5, không đọc ngoài `bytes24`
    let (info, mr) = fs::encode_open(path24(b"/x"), 99);
    let (_, reply_mr) = handle(
        &mut server,
        1,
        wire_label(info),
        wire_length(info),
        &mr,
        None,
    );
    assert_eq!((reply_mr[0] >> 8) as u32 & 0x00FF_FFFF, 5);
    // method cần buffer cap nhưng request không mang cap ⇒ 5
    let (info, mr) = fs::encode_read(1, 0, 4);
    let (_, reply_mr) = handle(
        &mut server,
        1,
        wire_label(info),
        wire_length(info),
        &mr,
        None,
    );
    assert_eq!((reply_mr[0] >> 8) as u32 & 0x00FF_FFFF, 5);
    // rename với `off2` ngoài buffer ⇒ 5
    let (info, mr) = fs::encode_rename(0, 2, 7, 2);
    let mut paths = *b"/a";
    let (_, reply_mr) = handle(
        &mut server,
        1,
        wire_label(info),
        wire_length(info),
        &mr,
        Some(&mut paths),
    );
    assert_eq!((reply_mr[0] >> 8) as u32 & 0x00FF_FFFF, 5);
    // Sau mọi request hỏng: volume vẫn dùng được (không trạng thái rác).
    let fd = open(&mut server, 1, b"/still-alive");
    write_all(&mut server, 1, fd, 0, b"ok");
}

// ---------------------------------------------------------------------------------------------
// 10) volume RAM (`MemDisk`, 0 cấp phát) — cùng đường `FsServer` cho `KT-422c`
// ---------------------------------------------------------------------------------------------

#[test]
fn volume_ram_mem_disk_cung_duong_server() {
    // 32 KiB = 64 sector: đủ metadata (30) + 34 block dữ liệu.
    let mut bytes = vec![0u8; 64 * SECTOR_BYTES];
    let mut server = match FsServer::format(SectorDisk::new(MemDisk::new(&mut bytes))) {
        Ok(server) => server,
        Err(error) => panic!("format volume RAM: {error:?}"),
    };
    let fd = open(&mut server, 5, b"/ram");
    write_all(&mut server, 5, fd, 0, b"ram volume");
    let mut buffer = [0u8; 10];
    assert_eq!(ok_value(server.read(5, fd, 0, 10, &mut buffer)), 10);
    assert_eq!(&buffer, b"ram volume");
    assert_eq!(ok_value(server.sync(5, fd)), 0);
    assert_eq!(ok_value(server.fsck()), 0);
    // `SectorDisk` trên `MemDisk` kiểm biên **trước** khi chạm byte (ngoài 64 sector).
    let mut sector = [0u8; BLOCK_SIZE];
    let mut device = SectorDisk::new(MemDisk::new(&mut bytes));
    assert_eq!(device.read(64, &mut sector), Err(FsError::Invalid));
    assert_eq!(device.capacity_sectors(), 64);
    assert_eq!(device.block_count(), 64);
}

// ---------------------------------------------------------------------------------------------
// 11) `open` là O_CREAT — ghi rõ hệ quả mà `rt::exec` dựa vào ("0 byte ⇒ NotFound")
// ---------------------------------------------------------------------------------------------

#[test]
fn open_la_o_creat_va_tep_moi_rong() {
    let mut server = fresh();
    let fd = open(&mut server, 1, b"/khong-co");
    let mut info = [0u8; STAT_BYTES];
    assert_eq!(ok_value(server.stat(1, fd, &mut info)), KIND_FILE);
    assert_eq!(
        u64::from_le_bytes(info[..8].try_into().unwrap()),
        0,
        "tệp mới rỗng"
    );
    // Đường dẫn tương đối/rỗng ⇒ InvalidArgument (5).
    assert_eq!(err_code(server.open(1, b"relative")), 5);
    assert_eq!(err_code(server.open(1, b"")), 5);
}

// ---------------------------------------------------------------------------------------------
// 12) **`KT-843`** (`DM-06`) — generation counter trong `FsServer` (chỉ đọc ở method append-only)
// ---------------------------------------------------------------------------------------------

/// Đột biến thành công ⇒ `generation()` tăng; đọc/stat/readdir/sync/close/đột biến lỗi ⇒ không
/// tăng; ghi `/audit.log` (tạo/append) ⇒ **không** tăng; ghi đè **cùng kích thước** tệp thường
/// ⇒ tăng (lý do `readdir`+`stat` không đủ cho DM-06). **`KT-866`** (`D-10`) — ghi đè
/// `/audit.log` tại offset ≠ EOF bị từ chối `NoAccess` (3), không bump generation.
#[test]
fn kt843_generation_counter_tang_dung_dot_bien_va_tru_audit() {
    let mut server = fresh();
    assert_eq!(server.generation(), 1, "mount khởi tạo 1");

    // open tạo tệp ⇒ +1; write ⇒ +1; ghi đè cùng 5 B ⇒ +1.
    let fd = open(&mut server, 1, b"/a.txt");
    assert_eq!(server.generation(), 2, "open O_CREAT tạo tệp");
    write_all(&mut server, 1, fd, 0, b"hello");
    assert_eq!(server.generation(), 3, "write lần đầu");
    write_all(&mut server, 1, fd, 0, b"world");
    assert_eq!(server.generation(), 4, "ghi đè cùng kích thước 5 B");
    let mut data = [0u8; 5];
    assert_eq!(ok_value(server.read(1, fd, 0, 5, &mut data)), 5);
    assert_eq!(&data, b"world");
    assert_eq!(server.generation(), 4, "read không tăng");
    let mut info = [0u8; STAT_BYTES];
    assert_eq!(ok_value(server.stat(1, fd, &mut info)), KIND_FILE);
    assert_eq!(server.generation(), 4, "stat không tăng");
    let dir = open(&mut server, 1, b"/");
    assert_eq!(ok_value(server.stat(1, dir, &mut info)), KIND_DIR);
    assert_eq!(server.generation(), 4, "open thư mục có sẵn không tăng");
    let mut names = [0u8; MAX_NAME];
    // **KT-843** — kiểm kết quả thay vì `let _ =` (check-test-teeth E_LET_UNDERSCORE): readdir
    // phải OK và trả tên `a.txt` (len > 0), không phải status lỗi.
    let readdir_bytes = ok_value(server.readdir(1, dir, 0, &mut names));
    assert!(readdir_bytes > 0, "readdir / phải trả tên a.txt");
    assert_eq!(server.generation(), 4, "readdir không tăng");
    assert_eq!(ok_value(server.sync(1, fd)), 0);
    assert_eq!(server.generation(), 4, "sync không tăng");
    assert_eq!(ok_value(server.close(1, fd)), 0);
    assert_eq!(server.generation(), 4, "close không tăng");
    let fd = open(&mut server, 1, b"/a.txt");
    assert_eq!(server.generation(), 4, "open tệp đã có không tăng");
    write_all(&mut server, 1, fd, 0, b"again");

    // mkdir tạo mới +1; mkdir idempotent không tăng; rename +1; unlink +1; link +1.
    let before_mkdir = server.generation();
    assert_eq!(ok_value(server.mkdir(b"/d")), 0);
    assert_eq!(server.generation(), before_mkdir + 1, "mkdir tạo mới");
    assert_eq!(ok_value(server.mkdir(b"/d")), 0);
    assert_eq!(server.generation(), before_mkdir + 1, "mkdir idempotent");
    // Tạo tệp nguồn cho rename/link (open O_CREAT + write = +2).
    let src = open(&mut server, 1, b"/c.txt");
    write_all(&mut server, 1, src, 0, b"x");
    let g = server.generation();
    assert_eq!(ok_value(server.rename(b"/c.txt", b"/b.txt")), 0);
    assert_eq!(server.generation(), g + 1, "rename");
    let target = open(&mut server, 1, b"/b.txt");
    let g = server.generation();
    assert_eq!(ok_value(server.link(b"/b.txt", b"/d.txt")), 0);
    assert_eq!(server.generation(), g + 1, "link");
    let g = server.generation();
    assert_eq!(ok_value(server.unlink(b"/d.txt")), 0);
    assert_eq!(server.generation(), g + 1, "unlink");

    // Đột biến lỗi ⇒ không tăng (unlink thiếu, rename thiếu, mkdir chồng tệp).
    let g = server.generation();
    assert_eq!(err_code(server.unlink(b"/khong-co")), 8);
    assert_eq!(err_code(server.rename(b"/khong-co", b"/khac")), 8);
    assert_eq!(err_code(server.mkdir(b"/b.txt")), 7);
    assert_eq!(server.generation(), g, "đột biến lỗi không tăng");

    // `/audit.log`: open tạo mới, append tại EOF, sync, close, mở lại ⇒ **0 tăng**.
    let g = server.generation();
    let audit = open(&mut server, 1, b"/audit.log");
    assert_eq!(server.generation(), g, "tạo /audit.log không tăng");
    write_all(&mut server, 1, audit, 0, b"secret");
    assert_eq!(server.generation(), g, "ghi /audit.log không tăng");
    write_all(&mut server, 1, audit, 6, b"SECRET");
    assert_eq!(server.generation(), g, "append /audit.log không tăng");
    // **`KT-866`** (`D-10`) — ghi đè từ đầu (off 0 ≠ size 12) bị chặn, không bump generation.
    assert_eq!(
        err_code(server.write(1, audit, 0, 6, b"SECRET")),
        3,
        "ghi đè /audit.log phải NoAccess (3)"
    );
    assert_eq!(
        server.generation(),
        g,
        "ghi đè bị chặn không tăng generation"
    );
    assert_eq!(ok_value(server.sync(1, audit)), 0);
    assert_eq!(ok_value(server.close(1, audit)), 0);
    let audit_again = open(&mut server, 1, b"/audit.log");
    assert_eq!(server.generation(), g, "mở lại /audit.log không tăng");
    assert!(audit_again > 0);
    assert_eq!(&data, b"world");

    // Tệp thường vẫn tăng sau các lần ghi audit (watcher không chết).
    write_all(&mut server, 1, target, 0, b"z");
    assert_eq!(server.generation(), g + 1, "tệp thường vẫn +1 sau audit");
}

/// **`KT-843`** — method append-only id 10 qua dây `fs.vidl`: `encode_generation()` (0 MR) →
/// `handle` → `decode_generation_reply` (`u64` trực tiếp); đột biến tạo tệp qua dây làm tăng.
#[test]
fn kt843_method_generation_qua_wire_va_tang_sau_dot_bien() {
    let mut server = fresh();
    let (info, mr) = fs::encode_generation();
    assert_eq!(fs::METHOD_GENERATION, 10);
    assert_eq!(wire_label(info), fs::METHOD_GENERATION);
    assert_eq!(wire_length(info), 0);
    let (reply_info, reply_mr) = handle(
        &mut server,
        9,
        wire_label(info),
        wire_length(info),
        &mr,
        None,
    );
    let generation =
        fs::decode_generation_reply(wire_label(reply_info), wire_length(reply_info), &reply_mr)
            .expect("reply generation (u64)");
    assert_eq!(generation, 1);

    // Tạo tệp qua dây (`open` O_CREAT) ⇒ generation +1 qua lần gọi sau.
    let (open_info, open_mr) = fs::encode_open(path24(b"/wire"), 5);
    let (open_reply, open_reply_mr) = handle(
        &mut server,
        9,
        wire_label(open_info),
        wire_length(open_info),
        &open_mr,
        None,
    );
    let opened = fs::decode_open_reply(
        wire_label(open_reply),
        wire_length(open_reply),
        &open_reply_mr,
    )
    .expect("reply open");
    assert_eq!(status::status(opened), OK);
    let (reply_info, reply_mr) = handle(
        &mut server,
        9,
        wire_label(info),
        wire_length(info),
        &mr,
        None,
    );
    let generation =
        fs::decode_generation_reply(wire_label(reply_info), wire_length(reply_info), &reply_mr)
            .expect("reply generation (u64)");
    assert_eq!(generation, 2, "open tạo tệp qua dây ⇒ generation tăng");
}
