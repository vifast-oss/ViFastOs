// SPDX-License-Identifier: MIT OR Apache-2.0
//! Tầng **phương tiện** của `fssrv`: trait sector thay cho một driver cụ thể.
//!
//! # Vì sao là trait, không phải `Blksrv`
//!
//! `fs.vidl` không biết thiết bị nào bên dưới; `blk.vidl` là giao thức **sector** dùng chung cho
//! `virtio-blk` (`KT-422`) và NVMe (`KT-423b`). `fssrv` vì vậy nói chuyện với **một** trait
//! [`SectorDevice`] (đúng 3 thao tác của `blk.vidl`: `capacity_sectors`/`read_sector`/
//! `write_sector`/`flush`) và `KT-422c` nối `vifast_blksrv::Blksrv` vào bằng một adapter mỏng
//! (0 % chồng tệp với `KT-422`, không thêm dependency `vifast-blksrv`).
//!
//! # Hai backend, một hợp đồng
//!
//! | Backend | Dùng ở đâu | Kiểm ở đâu |
//! |---|---|---|
//! | [`SectorDisk`] bọc [`SectorDevice`] bất kỳ (ảnh thật: `Blksrv`; host: adapter virtio) | sản phẩm | `tests/fs.rs` qua `FakeBus`+`FakeDma`+`BlkHook` 4 MiB |
//! | [`MemDisk`] trên một mảng byte của người gọi | host test biên + khuôn `KT-422c` | `tests/fs.rs` |
//!
//! `MemDisk` **0 cấp phát**: nó mượn `&mut [u8]`, nên chạy được cả trong ảnh `no_std` (không
//! `alloc`) — dùng cho volume RAM khi `KT-422c` cần (khuôn `proc_fs` cũ: `Medium::Ram`).
//!
//! # Fail-closed
//!
//! Mọi truy cập ngoài dung lượng trả [`DiskError::OutOfRange`] **trước** khi chạm byte nào
//! (không đọc/ghi quá biên); `BlkError::OutOfRange` của driver thật chiếu vào cùng biến thể. Không
//! `unwrap`, không panic.

use vifast_fs::{BlockDev, FsError, BLOCK_SIZE};

/// Cỡ sector của `blk.vidl` khi backend không nói khác — bằng `BLOCK_SIZE` của FS nên một block
/// là một sector (0 copy thêm trên đường đọc/ghi).
pub const SECTOR_BYTES: usize = BLOCK_SIZE;

/// Lỗi phương tiện — **mỗi biến thể là một bất biến bị vi phạm**.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiskError {
    /// Sector ngoài dung lượng thiết bị (hoặc dải vượt biên).
    OutOfRange,
    /// Thiết bị báo lỗi I/O / chưa sẵn sàng.
    Io,
}

/// `blk.vidl` thu nhỏ: đơn vị **sector** `SECTOR_BYTES` byte.
///
/// `capacity_sectors` là **giá trị tuyệt đối** (thiết bị chưa lên ⇒ `0`, đúng `blk.vidl`); mọi
/// `read_sector`/`write_sector` phải tự kiểm `lba < capacity_sectors()`.
pub trait SectorDevice {
    /// Số sector của thiết bị.
    fn capacity_sectors(&self) -> u64;
    /// Đọc sector `lba` vào `out`.
    fn read_sector(&mut self, lba: u32, out: &mut [u8; SECTOR_BYTES]) -> Result<(), DiskError>;
    /// Ghi `data` vào sector `lba`.
    fn write_sector(&mut self, lba: u32, data: &[u8; SECTOR_BYTES]) -> Result<(), DiskError>;
    /// Đẩy cache ghi của thiết bị xuống phương tiện (`blk.vidl.flush`).
    fn flush(&mut self) -> Result<(), DiskError> {
        Ok(())
    }
}

/// Ánh xạ lỗi phương tiện ⇒ lỗi FS (`OutOfRange` là **tham số** sai, không phải lỗi I/O).
const fn to_fs(error: DiskError) -> FsError {
    match error {
        DiskError::OutOfRange => FsError::Invalid,
        DiskError::Io => FsError::Io,
    }
}

/// Cầu `SectorDevice` → [`BlockDev`] của `vifast-fs`: một block 512 B = một sector.
///
/// Cầu **không** cache (cache write-through 8 slot của FS là [`vifast_fs::CachedDev`] bọc ngoài
/// — `KT-422c` chọn bọc hay không, `fssrv` không áp đặt).
#[derive(Clone, Copy, Debug)]
pub struct SectorDisk<S: SectorDevice> {
    inner: S,
}

impl<S: SectorDevice> SectorDisk<S> {
    /// Bọc một thiết bị sector.
    pub const fn new(inner: S) -> Self {
        Self { inner }
    }

    /// Thiết bị bên trong (đọc số đo evidence: số sector).
    pub const fn inner(&self) -> &S {
        &self.inner
    }

    /// Thiết bị bên trong (đổi trần/ngắt của `Blksrv` trong `KT-422c`).
    pub const fn inner_mut(&mut self) -> &mut S {
        &mut self.inner
    }

    /// Tháo thiết bị ra (đóng volume).
    pub fn into_inner(self) -> S {
        self.inner
    }

    /// Số sector **từ dưới lên** (evidence `# fs: sectors=…` của `KT-422c`).
    pub fn capacity_sectors(&self) -> u64 {
        self.inner.capacity_sectors()
    }
}

impl<S: SectorDevice> BlockDev for SectorDisk<S> {
    fn read(&mut self, lba: u32, out: &mut [u8; BLOCK_SIZE]) -> Result<(), FsError> {
        self.inner.read_sector(lba, out).map_err(to_fs)
    }

    fn write(&mut self, lba: u32, data: &[u8; BLOCK_SIZE]) -> Result<(), FsError> {
        self.inner.write_sector(lba, data).map_err(to_fs)
    }

    fn block_count(&self) -> u32 {
        // FS dùng `u32` LBA; thiết bị > 2^32 sector (2 TiB @512 B) bị cắt **có kiểm** — FS v3
        // format tối đa `TOTAL_BLOCKS` (4 MiB) nên không ảnh hưởng, nhưng không `as` mù.
        u32::try_from(self.inner.capacity_sectors()).unwrap_or(u32::MAX)
    }

    fn flush(&mut self) -> Result<(), FsError> {
        self.inner.flush().map_err(to_fs)
    }
}

/// Volume RAM **0 cấp phát** trên mảng byte của người gọi (`KT-422c` dùng cho volume dự phòng —
/// cùng đường với `Medium::Ram` của `proc_fs` cũ).
#[derive(Debug)]
pub struct MemDisk<'a> {
    bytes: &'a mut [u8],
}

impl<'a> MemDisk<'a> {
    /// Volume trên `bytes`; dung lượng = `bytes.len() / SECTOR_BYTES` sector (dư byte bị bỏ, có
    /// kiểm — không đọc/ghi phần dư).
    pub fn new(bytes: &'a mut [u8]) -> Self {
        Self { bytes }
    }

    /// Số sector nguyên của volume.
    pub fn capacity_sectors(&self) -> u64 {
        (self.bytes.len() / SECTOR_BYTES) as u64
    }

    /// Dải byte của sector `lba`, hoặc `None` khi ngoài biên.
    fn range(&self, lba: u32) -> Option<core::ops::Range<usize>> {
        let start = (lba as usize).checked_mul(SECTOR_BYTES)?;
        let end = start.checked_add(SECTOR_BYTES)?;
        if end > self.bytes.len() {
            return None;
        }
        Some(start..end)
    }
}

impl SectorDevice for MemDisk<'_> {
    fn capacity_sectors(&self) -> u64 {
        MemDisk::capacity_sectors(self)
    }

    fn read_sector(&mut self, lba: u32, out: &mut [u8; SECTOR_BYTES]) -> Result<(), DiskError> {
        let range = self.range(lba).ok_or(DiskError::OutOfRange)?;
        out.copy_from_slice(&self.bytes[range]);
        Ok(())
    }

    fn write_sector(&mut self, lba: u32, data: &[u8; SECTOR_BYTES]) -> Result<(), DiskError> {
        let range = self.range(lba).ok_or(DiskError::OutOfRange)?;
        self.bytes[range].copy_from_slice(data);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `MemDisk` kiểm biên **trước** khi chạm byte: sector cuối đọc được, sector kế tiếp
    /// `OutOfRange`; đĩa 1000 byte (1 sector nguyên + 488 byte dư) **không** cho đọc sector 1.
    #[test]
    fn mem_disk_kiem_bien_truoc_khi_cham_byte() {
        let mut bytes = [0u8; 1000];
        let mut disk = MemDisk::new(&mut bytes);
        assert_eq!(disk.capacity_sectors(), 1, "dư 488 byte không thành sector");
        let mut sector = [0u8; SECTOR_BYTES];
        assert_eq!(disk.read_sector(0, &mut sector), Ok(()));
        assert_eq!(disk.read_sector(1, &mut sector), Err(DiskError::OutOfRange));
        assert_eq!(disk.write_sector(1, &sector), Err(DiskError::OutOfRange));
    }

    /// `SectorDisk` giữ đúng ánh xạ lỗi và `block_count` = số sector; ghi rồi đọc lại đúng byte
    /// qua **cùng** đường `BlockDev` mà `vifast-fs` dùng.
    #[test]
    fn sector_disk_ghi_doc_lai_va_anh_xa_loi() {
        let mut bytes = [0u8; SECTOR_BYTES * 2];
        let mut disk = SectorDisk::new(MemDisk::new(&mut bytes));
        assert_eq!(disk.block_count(), 2);
        assert_eq!(disk.capacity_sectors(), 2);
        let mut block = [0u8; BLOCK_SIZE];
        block[..4].copy_from_slice(b"kt42");
        assert_eq!(disk.write(1, &block), Ok(()));
        let mut back = [0u8; BLOCK_SIZE];
        assert_eq!(disk.read(1, &mut back), Ok(()));
        assert_eq!(back, block);
        assert_eq!(disk.read(2, &mut back), Err(FsError::Invalid));
        assert_eq!(disk.inner().capacity_sectors(), 2);
        assert_eq!(disk.inner_mut().capacity_sectors(), 2);
        let _ = disk.into_inner();
    }
}
