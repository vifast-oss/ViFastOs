// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-703 (C5)** — double-indirect trên **đĩa 4 MiB** (không đại tu, không sửa logic FS).
//!
//! Vì sao có tệp này: `lib/vifast-fs/src/tests/part2.rs` và `part3.rs` chứng minh bảng hai cấp
//! được dùng bằng **test nội bộ crate** (đọc `fs.inodes`), còn `kt75_persist_host.rs` chỉ khẳng
//! định `blocks[V4_DOUBLE_INDIRECT_INDEX] != 0`. Thiếu một chỗ đo độc lập, chạy từ **ngoài** crate
//! (chỉ API công khai), trên **ảnh đĩa 4 MiB thật** (`TOTAL_BLOCKS * BLOCK_SIZE`), với cỡ tệp do
//! C5 nêu: **300 KiB** — vượt ngưỡng `(10 + 512) * 512 B` nên buộc cả single lẫn double.
//!
//! Tệp này chứng minh **5** điều, đọc từ **cấu trúc trên đĩa** chứ không tin API:
//!
//! 1. ghi 300 KiB vào một tệp trên đĩa 4 MiB ⇒ inode có **single** *và* **double** khác 0;
//! 2. đọc khối **root double** từ thiết bị ⇒ trỏ **bảng L2** khác 0; đọc bảng L2 ⇒ đủ số ô trỏ
//!    data cho các block vượt vùng single (và ô ngay sau tệp = 0, không cấp thừa);
//! 3. đọc lại **toàn bộ** 300 KiB từ đĩa (không chỉ 4 byte như test nội bộ) ⇒ byte-for-byte;
//! 4. `fsck` sạch trước/sau khi **mount lại** (RAM của lần trước không còn — chỉ ảnh đĩa);
//! 5. `truncate` **giải phóng** cả hai cấp: về vùng single ⇒ double = 0; về vùng direct ⇒
//!    single = 0; `usage()` giảm theo, `fsck` vẫn sạch.
//!
//! Payload **tất định** (in được, không khoảng trắng) — cùng công thức với
//! `tools/kt703-double-indirect.sh` và `test/boot/c5-double.sh` (seed cùng một tệp cho QEMU), nên
//! chữ ký byte ở log khách so được với tệp host tạo ra.
//!
//! Thiết bị là **tệp 4 MiB thật** trong `TMPDIR`; không `unsafe`, không sửa `vifast-fs`.

#![deny(unsafe_code)]

use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::vec::Vec;

use vifast_fs::*;

/// C5: "tệp ≥300 KiB". Ngưỡng hai cấp là `(V4_DIRECT_BLOCKS + INDIRECT_ENTRIES) * BLOCK_SIZE`
/// (một bảng single chỉ `INDIRECT_ENTRIES = BLOCK_SIZE / 4` ô), nên 300 KiB vượt ngưỡng với biên
/// rõ ràng mà vẫn < `MAX_FILE_SIZE`.
const FILE_BYTES: usize = 300 * 1024;
/// Đĩa đúng bằng hình học của FS: 8192 sector × 512 B = 4 MiB.
const DISK_BYTES: usize = TOTAL_BLOCKS as usize * BLOCK_SIZE;
/// Tiền tố in được, 8 byte — trùng `cat ... first=` mà shell sản phẩm in.
const PREFIX: &[u8; 8] = b"KT703C5:";

/// Payload tất định: 8 byte tiền tố + dãy in được `0x21..=0x7e` (không khoảng trắng, không `\n`).
fn payload() -> Vec<u8> {
    let mut data = vec![0u8; FILE_BYTES];
    data[..PREFIX.len()].copy_from_slice(PREFIX);
    for (index, byte) in data.iter_mut().enumerate().skip(PREFIX.len()) {
        *byte = 0x21 + ((index * 7 + 11) % 94) as u8;
    }
    data
}

/// Thiết bị khối trên **tệp ảnh đĩa** (cùng hợp đồng với `vifast-fsutil`).
struct FileDev {
    file: File,
    blocks: u32,
}

impl FileDev {
    fn open(path: &Path, write: bool) -> Self {
        let file = OpenOptions::new()
            .read(true)
            .write(write)
            .open(path)
            .expect("mở ảnh đĩa");
        let len = file.metadata().expect("metadata ảnh đĩa").len();
        Self {
            file,
            blocks: (len / BLOCK_SIZE as u64) as u32,
        }
    }
}

impl BlockDev for FileDev {
    fn read(&mut self, lba: u32, out: &mut [u8; BLOCK_SIZE]) -> Result<(), FsError> {
        if lba >= self.blocks {
            return Err(FsError::Invalid);
        }
        self.file
            .seek(SeekFrom::Start(u64::from(lba) * BLOCK_SIZE as u64))
            .map_err(|_| FsError::Io)?;
        self.file.read_exact(out).map_err(|_| FsError::Io)
    }

    fn write(&mut self, lba: u32, data: &[u8; BLOCK_SIZE]) -> Result<(), FsError> {
        if lba >= self.blocks {
            return Err(FsError::Invalid);
        }
        self.file
            .seek(SeekFrom::Start(u64::from(lba) * BLOCK_SIZE as u64))
            .map_err(|_| FsError::Io)?;
        self.file.write_all(data).map_err(|_| FsError::Io)
    }

    fn block_count(&self) -> u32 {
        self.blocks
    }

    fn flush(&mut self) -> Result<(), FsError> {
        self.file.sync_data().map_err(|_| FsError::Io)
    }
}

/// Ảnh đĩa tạm, dọn ở cuối test (kể cả khi panic: `Drop`).
struct TempDisk {
    path: PathBuf,
}

impl TempDisk {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("kt703-c5-{}.img", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let file = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(true)
            .open(&path)
            .expect("tạo ảnh đĩa 4 MiB");
        file.set_len(DISK_BYTES as u64).expect("đặt cỡ ảnh đĩa");
        drop(file);
        Self { path }
    }
}

impl Drop for TempDisk {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// Đọc một khối **thẳng từ thiết bị** (bỏ qua cache của `Fs`) — dùng để kiểm cấu trúc bảng.
fn dev_block(fs: &mut Fs<FileDev>, lba: u32) -> [u8; BLOCK_SIZE] {
    let mut block = [0u8; BLOCK_SIZE];
    fs.dev_mut()
        .read(lba, &mut block)
        .expect("đọc khối thiết bị");
    block
}

fn le32(block: &[u8; BLOCK_SIZE], index: usize) -> u32 {
    let at = index * 4;
    u32::from_le_bytes([block[at], block[at + 1], block[at + 2], block[at + 3]])
}

/// Đọc hết tệp qua API công khai, trả về đúng `size` byte.
fn read_all(fs: &mut Fs<FileDev>, ino: u16, size: usize) -> Vec<u8> {
    let mut out = vec![0u8; size];
    let mut offset = 0usize;
    while offset < size {
        let count = fs
            .read(ino, offset, &mut out[offset..], 1)
            .expect("đọc tệp");
        assert!(count > 0, "read trả 0 byte ở offset {offset}");
        offset += count;
    }
    out
}

#[test]
fn double_indirect_300kib_tren_dia_4mib() {
    let disk = TempDisk::new();
    let data = payload();
    assert_eq!(data.len(), FILE_BYTES);
    // Ngưỡng: cỡ tệp phải **vượt** vùng direct + single để double thật sự được dùng.
    let single_cap = (V4_DIRECT_BLOCKS + INDIRECT_ENTRIES) * BLOCK_SIZE;
    assert!(
        FILE_BYTES > single_cap,
        "300 KiB phải vượt vùng direct+single ({single_cap} B)"
    );
    // Khối đầu tiên của vùng double (chỉ số block), số khối trong vùng double, số bảng L2 cần có
    // (root double trỏ **bảng các bảng L2**: `INDIRECT_ENTRIES` ô mỗi bảng).
    let blocks = FILE_BYTES.div_ceil(BLOCK_SIZE);
    let first_double_index = V4_DIRECT_BLOCKS + INDIRECT_ENTRIES;
    let double_blocks = blocks - first_double_index;
    let l2_count = double_blocks.div_ceil(INDIRECT_ENTRIES);

    // ---- format + mount trên ảnh 4 MiB
    let mut dev = FileDev::open(&disk.path, true);
    assert_eq!(dev.block_count(), TOTAL_BLOCKS);
    format(&mut dev).expect("format ảnh 4 MiB");
    let mut fs = Fs::mount(dev).expect("mount ảnh vừa format");
    assert_eq!(
        fs.usage().1,
        TOTAL_BLOCKS - DATA_START,
        "dung lượng dữ liệu"
    );

    // ---- ghi 300 KiB (một lệnh `write`, FS tự chia 512 B + journal từng khối)
    let ino = fs.create(b"/big.bin", 1, INODE_FILE).expect("create");
    assert_eq!(
        fs.write(ino, 0, &data, 1).expect("write 300 KiB"),
        FILE_BYTES
    );
    fs.fsync().expect("fsync");
    assert_eq!(fs.info(ino).expect("info").size as usize, FILE_BYTES);

    // ---- (1) inode **thô** trên đĩa: single + double khác 0
    let raw = fs.inode_blocks_raw(ino).expect("raw inode");
    assert_ne!(
        raw[V4_SINGLE_INDIRECT_INDEX], 0,
        "single-indirect phải được cấp cho 300 KiB"
    );
    let double_root = raw[V4_DOUBLE_INDIRECT_INDEX];
    assert_ne!(
        double_root, 0,
        "V4_DOUBLE_INDIRECT_INDEX phải khác 0 cho 300 KiB"
    );

    // ---- (2) root double trỏ **bảng L2** (một cấp nữa xuống data); đúng số bảng, đúng số ô
    let root = dev_block(&mut fs, double_root);
    assert_ne!(
        le32(&root, 0),
        0,
        "root double phải trỏ bảng L2 đầu (khác 0)"
    );
    let mut used_slots = 0usize;
    let mut seen = std::collections::BTreeSet::new();
    for l1 in 0..INDIRECT_ENTRIES {
        let l2 = le32(&root, l1);
        if l1 >= l2_count {
            assert_eq!(l2, 0, "root double không được cấp bảng L2 thừa ở ô {l1}");
            continue;
        }
        assert_ne!(l2, 0, "root double phải trỏ bảng L2 ở ô {l1}");
        let table = dev_block(&mut fs, l2);
        let want = if l1 + 1 == l2_count {
            double_blocks - l1 * INDIRECT_ENTRIES
        } else {
            INDIRECT_ENTRIES
        };
        let mut count = 0usize;
        for slot in 0..INDIRECT_ENTRIES {
            let ptr = le32(&table, slot);
            if ptr != 0 {
                count += 1;
                assert!(
                    seen.insert(ptr),
                    "một khối data bị trỏ hai lần (bảng {l1}, ô {slot})"
                );
            }
        }
        assert_eq!(
            count, want,
            "bảng L2 {l1} phải trỏ đúng số khối data của tệp"
        );
        used_slots += count;
    }
    assert_eq!(
        used_slots, double_blocks,
        "tổng ô L2 khác 0 phải đúng bằng số khối vượt vùng single"
    );

    // ---- (3) đọc lại toàn bộ 300 KiB từ đĩa
    assert_eq!(read_all(&mut fs, ino, FILE_BYTES), data);

    // ---- (4) fsck sạch; mount lại từ **cùng ảnh đĩa** vẫn đọc đúng + sạch
    fs.fsck().expect("fsck sạch sau khi ghi 300 KiB");
    let dev = fs.into_dev();
    let mut fs = Fs::mount(dev).expect("mount lại");
    let ino = fs.lookup(b"/big.bin", 1).expect("lookup sau mount lại");
    assert_eq!(read_all(&mut fs, ino, FILE_BYTES), data);
    fs.fsck().expect("fsck sạch sau mount lại");

    // ---- (5) truncate giải phóng: về vùng single ⇒ double = 0, single còn
    let used_full = fs.usage().0;
    fs.truncate(ino, 20 * BLOCK_SIZE, 1)
        .expect("truncate 20 block");
    assert_eq!(fs.info(ino).expect("info").size as usize, 20 * BLOCK_SIZE);
    let raw = fs.inode_blocks_raw(ino).expect("raw inode sau truncate");
    assert_eq!(
        raw[V4_DOUBLE_INDIRECT_INDEX], 0,
        "double-indirect phải được giải phóng khi cắt về vùng single"
    );
    assert_ne!(
        raw[V4_SINGLE_INDIRECT_INDEX], 0,
        "single-indirect phải còn khi tệp vẫn vượt vùng direct"
    );
    fs.fsck().expect("fsck sạch sau truncate 20 block");
    let used_single = fs.usage().0;
    assert!(
        used_single < used_full,
        "truncate phải trả block: {used_full} → {used_single}"
    );

    // ---- về vùng direct ⇒ single = 0; dữ liệu còn lại vẫn đúng
    fs.truncate(ino, 2 * BLOCK_SIZE, 1)
        .expect("truncate 2 block");
    let raw = fs.inode_blocks_raw(ino).expect("raw inode sau truncate 2");
    assert_eq!(
        raw[V4_SINGLE_INDIRECT_INDEX], 0,
        "single-indirect phải được giải phóng khi cắt về vùng direct"
    );
    assert_eq!(raw[V4_DOUBLE_INDIRECT_INDEX], 0);
    fs.fsck().expect("fsck sạch sau truncate 2 block");
    let used_direct = fs.usage().0;
    assert!(
        used_direct < used_single,
        "truncate phải trả block: {used_single} → {used_direct}"
    );
    let head = read_all(&mut fs, ino, 2 * BLOCK_SIZE);
    assert_eq!(head, data[..2 * BLOCK_SIZE].to_vec());
}
