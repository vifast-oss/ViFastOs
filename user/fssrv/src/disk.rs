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

// ---------------------------------------------------------------------------------------------
// **`KT-423h`** — `blk.vidl` qua **IPC** (NVMe `nvmesrv`), cùng hợp đồng byte với `blksrv`.
//
// Ảnh sản phẩm `product-*` có hai chế độ phương tiện:
//   (a) `virtio-blk` — `SectorDisk<BlkVol>` với `Blksrv` gọi **trực tiếp** (mặc định, giữ nguyên);
//   (b) **NVMe** — `nvmesrv` giữ phần cứng, `fssrv` chỉ nói `blk.vidl` qua Endpoint (`IpcBlk`).
//
// Vì sao dữ liệu **không** đi trong MR: một sector = 512 B > 4 MR; gói tin tối đa 64 word cũng
// không mang nổi 512 B **cộng** status. Ảnh `product-*` vì vậy cấp **một** Frame 4 KiB dùng
// chung (`proc_nvme::SHARED_*`, kernel chỉ cấp cap — 0 dòng driver) và `BlkWire` của chương
// trình chép dữ liệu vào/ra vùng đó. **Hợp đồng byte** của request/reply (label, arity, MR,
// `status | value << 8`, mã lỗi ABI) vẫn là `spec/protocols/blk.vidl` — `vifast-idl::blk` sinh
// và `tests` dưới đây đối chiếu từng word.
// ---------------------------------------------------------------------------------------------

/// Trạng thái `blk.vidl` (bảng KT-77c) — **không bịa số**.
pub mod blk_status {
    /// `0` OK.
    pub const OK: u32 = 0;
    /// `2` ERR — byte 1 là mã lỗi ABI.
    pub const ERR: u32 = 2;
    /// `3` NOFS — thiết bị chưa sẵn sàng (chưa init / `nsze = 0`).
    pub const NOFS: u32 = 3;
}

/// Lỗi của tầng dây `blk.vidl` — **mỗi biến thể là một bất biến bị vi phạm**.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WireError {
    /// `namesrv` không có endpoint cho tên `blk` (`SlotEmpty` 8) — `fssrv` **fail-closed**.
    NoEndpoint,
    /// Tầng IPC trả mã ABI (endpoint hỏng, message sai...).
    Transport(u32),
    /// Reply sai `label`/`length`/`arity` (không đoán).
    BadReply,
    /// Server từ chối với mã `blk.vidl` `ERR` (byte 1) hoặc `NOFS` (3).
    Refused(u32),
    /// Hết trần vòng chờ reply (`Yield` có biên) — không treo server.
    Timeout,
}

impl WireError {
    /// Tên để in evidence (`D2-102`: in tên, không in số trần).
    pub const fn name(self) -> &'static str {
        match self {
            WireError::NoEndpoint => "NoEndpoint",
            WireError::Transport(_) => "Transport",
            WireError::BadReply => "BadReply",
            WireError::Refused(_) => "Refused",
            WireError::Timeout => "Timeout",
        }
    }

    /// Mã ABI gốc (nếu có) để evidence in `err=<mã>`.
    pub const fn code(self) -> Option<u32> {
        match self {
            WireError::Transport(code) | WireError::Refused(code) => Some(code),
            _ => None,
        }
    }
}

/// `status` (byte 0) của giá trị `status | value << 8`.
pub const fn reply_status(reply: u32) -> u32 {
    reply & 0xFF
}

/// Mã lỗi ABI ở byte 1 khi `status = ERR` (`blk.vidl` §quy ước dây).
pub const fn reply_code(reply: u32) -> u32 {
    (reply >> 8) & 0xFF
}

/// Số sector đã xử lý (24 bit) khi `status = OK`.
pub const fn reply_sectors(reply: u32) -> u32 {
    (reply >> 8) & 0xFF_FFFF
}

/// Biên **duy nhất** giữa [`IpcBlk`] và IPC của ảnh (syscall `NBSend`/`NBRecv` + Frame dùng
/// chung trong `fs_qemu.rs`). Không biết kernel/CSpace ⇒ host test cài bằng một `MemDisk`.
pub trait BlkWire {
    /// Chép `count × 512` byte `data` vào vùng đệm dây (trước `write`).
    fn stage(&mut self, data: &[u8]) -> Result<(), WireError>;
    /// Chép `count × 512` byte từ vùng đệm dây ra `data` (sau `read`).
    fn fetch(&mut self, data: &mut [u8]) -> Result<(), WireError>;
    /// Gửi một request `blk.vidl` (`sector`, `count`) và trả **MR0 nguyên văn** của reply:
    /// `capacity` là `u64`; `sector_size` là `u32`; `read`/`write`/`flush` là
    /// `status | value << 8` (`blk.vidl` §quy ước dây).
    fn roundtrip(&mut self, label: u32, sector: u64, count: u32) -> Result<u64, WireError>;
}

/// Thiết bị sector `blk.vidl` **qua dây** — cài [`SectorDevice`] nên `SectorDisk`/`vifast-fs`
/// dùng y như `virtio-blk`, không biết bên dưới là NVMe.
///
/// `negotiate` gọi `capacity` + `sector_size` **trước** khi mount: `namesrv`/server chưa lên ⇒
/// [`WireError::NoEndpoint`]/[`WireError::Timeout`] và `fssrv` dừng **có tên**, không mount nửa
/// vời (`fs.vidl` `sync` sẽ ghi vào hư không).
pub struct IpcBlk<W: BlkWire> {
    wire: W,
    capacity: u64,
    sector_size: u32,
}

impl<W: BlkWire> IpcBlk<W> {
    /// Trao đổi `capacity`/`sector_size`; trả lỗi có tên nếu server chưa sẵn sàng.
    pub fn negotiate(mut wire: W) -> Result<Self, WireError> {
        let capacity = wire.roundtrip(vifast_idl::blk::METHOD_CAPACITY, 0, 0)?;
        if capacity == 0 {
            return Err(WireError::Refused(blk_status::NOFS));
        }
        let sector_size = wire.roundtrip(vifast_idl::blk::METHOD_SECTOR_SIZE, 0, 0)? as u32;
        if sector_size as usize != SECTOR_BYTES {
            return Err(WireError::BadReply);
        }
        Ok(Self {
            wire,
            capacity,
            sector_size,
        })
    }

    /// Số sector thiết bị (từ `capacity` lúc negotiate).
    pub fn capacity_sectors(&self) -> u64 {
        self.capacity
    }

    /// Cỡ sector (byte) server khai — phải bằng `SECTOR_BYTES` của FS.
    pub fn sector_size(&self) -> u32 {
        self.sector_size
    }

    /// Transport bên dưới (evidence/đổi trần).
    pub fn wire(&self) -> &W {
        &self.wire
    }

    /// Transport bên dưới (ghi).
    pub fn wire_mut(&mut self) -> &mut W {
        &mut self.wire
    }

    /// `read`/`write`: kiểm dải **trước** khi gửi (fail-closed như `MemDisk`/`SectorDisk`), rồi
    /// đòi reply `OK` với **đúng** `count` sector đã xử lý.
    fn transfer(&mut self, label: u32, lba: u32, count: u32) -> Result<u32, DiskError> {
        let end = u64::from(lba)
            .checked_add(u64::from(count))
            .ok_or(DiskError::OutOfRange)?;
        if end > self.capacity {
            return Err(DiskError::OutOfRange);
        }
        let reply = self
            .wire
            .roundtrip(label, u64::from(lba), count)
            .map_err(|_| DiskError::Io)? as u32;
        if reply_status(reply) != blk_status::OK || reply_sectors(reply) != count {
            return Err(DiskError::Io);
        }
        Ok(reply)
    }
}

impl<W: BlkWire> SectorDevice for IpcBlk<W> {
    fn capacity_sectors(&self) -> u64 {
        IpcBlk::capacity_sectors(self)
    }

    fn read_sector(&mut self, lba: u32, out: &mut [u8; SECTOR_BYTES]) -> Result<(), DiskError> {
        self.transfer(vifast_idl::blk::METHOD_READ, lba, 1)?;
        self.wire.fetch(out).map_err(|_| DiskError::Io)
    }

    fn write_sector(&mut self, lba: u32, data: &[u8; SECTOR_BYTES]) -> Result<(), DiskError> {
        self.wire.stage(data).map_err(|_| DiskError::Io)?;
        self.transfer(vifast_idl::blk::METHOD_WRITE, lba, 1)?;
        Ok(())
    }

    fn flush(&mut self) -> Result<(), DiskError> {
        let reply = self
            .wire
            .roundtrip(vifast_idl::blk::METHOD_FLUSH, 0, 0)
            .map_err(|_| DiskError::Io)? as u32;
        if reply_status(reply) != blk_status::OK {
            return Err(DiskError::Io);
        }
        Ok(())
    }
}

#[cfg(test)]
mod wire_tests {
    use super::*;
    use crate::status::{ABI_ILLEGAL_OPERATION, ABI_INVALID_ARGUMENT};
    use vifast_idl::blk;

    /// `BlkWire` giả: `MemDisk` làm server + đệm dây 512 B — đúng cách server thật dùng Frame
    /// dùng chung. Reply đóng gói `status | value << 8` y hệt `blk.service` của `nvmesrv`.
    struct FakeWire<'a> {
        disk: MemDisk<'a>,
        stage: [u8; SECTOR_BYTES],
        labels: u32,
        fail: Option<u32>,
    }

    impl<'a> FakeWire<'a> {
        fn new(disk: MemDisk<'a>, fail: Option<u32>) -> Self {
            Self {
                disk,
                stage: [0u8; SECTOR_BYTES],
                labels: 0,
                fail,
            }
        }
    }

    impl BlkWire for FakeWire<'_> {
        fn stage(&mut self, data: &[u8]) -> Result<(), WireError> {
            if data.len() != SECTOR_BYTES {
                return Err(WireError::BadReply);
            }
            self.stage.copy_from_slice(data);
            Ok(())
        }

        fn fetch(&mut self, data: &mut [u8]) -> Result<(), WireError> {
            if data.len() != SECTOR_BYTES {
                return Err(WireError::BadReply);
            }
            data.copy_from_slice(&self.stage);
            Ok(())
        }

        fn roundtrip(&mut self, label: u32, sector: u64, count: u32) -> Result<u64, WireError> {
            self.labels += 1;
            if let Some(code) = self.fail {
                return Ok(u64::from(blk_status::ERR | (code << 8)));
            }
            Ok(match label {
                // `capacity`/`sector_size`: `MR0 = giá trị` (không mang status) — tầng dây nội
                // bộ đóng gói lại thành `status | value << 8` để [`IpcBlk`] đọc một kiểu.
                blk::METHOD_CAPACITY => self.disk.capacity_sectors(),
                blk::METHOD_SECTOR_SIZE => SECTOR_BYTES as u64,
                blk::METHOD_READ | blk::METHOD_WRITE => {
                    let lba = sector as u32;
                    let mut bytes = [0u8; SECTOR_BYTES];
                    let result = if label == blk::METHOD_READ {
                        self.disk.read_sector(lba, &mut bytes)
                    } else {
                        self.disk.write_sector(lba, &self.stage)
                    };
                    match result {
                        Ok(()) => {
                            if label == blk::METHOD_READ {
                                self.stage = bytes;
                            }
                            u64::from(blk_status::OK | (count << 8))
                        }
                        Err(DiskError::OutOfRange) => {
                            u64::from(blk_status::ERR | (ABI_INVALID_ARGUMENT << 8))
                        }
                        Err(DiskError::Io) => {
                            u64::from(blk_status::ERR | (ABI_ILLEGAL_OPERATION << 8))
                        }
                    }
                }
                blk::METHOD_FLUSH => u64::from(blk_status::OK),
                _ => u64::from(blk_status::ERR | (ABI_INVALID_ARGUMENT << 8)),
            })
        }
    }

    /// `negotiate` đọc **đúng** capacity/sector_size; ghi rồi đọc lại qua dây khớp từng byte.
    #[test]
    fn ipc_blk_negotiate_va_ghi_doc_lai() {
        let mut bytes = [0u8; SECTOR_BYTES * 4];
        let disk = MemDisk::new(&mut bytes);
        let wire = FakeWire::new(disk, None);
        let mut dev = IpcBlk::negotiate(wire).expect("negotiate");
        assert_eq!(dev.capacity_sectors(), 4);
        assert_eq!(dev.sector_size(), SECTOR_BYTES as u32);
        let mut data = [0u8; SECTOR_BYTES];
        for (index, byte) in data.iter_mut().enumerate() {
            *byte = (index as u8).wrapping_mul(11).wrapping_add(3);
        }
        assert_eq!(dev.write_sector(2, &data), Ok(()));
        let mut back = [0u8; SECTOR_BYTES];
        assert_eq!(dev.read_sector(2, &mut back), Ok(()));
        assert_eq!(back, data);
        assert_eq!(dev.flush(), Ok(()));
        assert_eq!(dev.wire().labels, 5);
    }

    /// Sector ngoài `capacity` bị chặn **trước** khi gửi (0 lời gọi dây) — fail-closed.
    #[test]
    fn ipc_blk_chan_lba_ngoai_dung_luong_truoc_khi_gui() {
        let mut bytes = [0u8; SECTOR_BYTES * 2];
        let disk = MemDisk::new(&mut bytes);
        let wire = FakeWire::new(disk, None);
        let mut dev = IpcBlk::negotiate(wire).expect("negotiate");
        let mut data = [0u8; SECTOR_BYTES];
        assert_eq!(dev.read_sector(2, &mut data), Err(DiskError::OutOfRange));
        assert_eq!(dev.write_sector(9, &data), Err(DiskError::OutOfRange));
        assert_eq!(dev.wire().labels, 2, "chỉ 2 request negotiate");
    }

    /// Server trả `ERR` ⇒ `DiskError::Io` (không mount nửa vời); `capacity = 0` ⇒ `NOFS` **có
    /// tên** (thiết bị chưa init).
    #[test]
    fn ipc_blk_loi_server_va_thiet_bi_chua_san_sang() {
        let mut bytes = [0u8; SECTOR_BYTES];
        let disk = MemDisk::new(&mut bytes);
        let wire = FakeWire::new(disk, None);
        let mut dev = IpcBlk::negotiate(wire).expect("capacity vẫn OK");
        dev.wire_mut().fail = Some(ABI_INVALID_ARGUMENT);
        let mut data = [0u8; SECTOR_BYTES];
        assert_eq!(dev.read_sector(0, &mut data), Err(DiskError::Io));
        assert_eq!(dev.write_sector(0, &data), Err(DiskError::Io));
        let mut empty = [0u8; 0];
        let zero = MemDisk::new(&mut empty);
        assert_eq!(
            IpcBlk::negotiate(FakeWire::new(zero, None)).map(|_| ()),
            Err(WireError::Refused(blk_status::NOFS))
        );
    }

    /// Hợp đồng byte: `encode_read`/`decode_read_reply` của stub sinh từ `blk.vidl` khớp cách
    /// [`IpcBlk`] đọc `status`/`value` (không có bản sao số thứ hai).
    #[test]
    fn hop_dong_byte_khop_stub_blk_vidl() {
        let (info, mr) = blk::encode_read(7, 1);
        assert_eq!((info as u32) & blk::LABEL_MASK, blk::METHOD_READ);
        assert_eq!((info >> 28) & 0x7F, 2);
        assert_eq!(mr, [7, 1, 0, 0]);
        let (info, mr) = blk::encode_read_reply(blk_status::OK | (1 << 8));
        assert_eq!((info >> 32) as u32, 0, "reply label 32 bit cao (kiểm info)");
        let reply = mr[0] as u32;
        assert_eq!(reply_status(reply), blk_status::OK);
        assert_eq!(reply_sectors(reply), 1);
        let (_, mr) = blk::encode_read_reply(blk_status::ERR | (5 << 8));
        let err = mr[0] as u32;
        assert_eq!(reply_status(err), blk_status::ERR);
        assert_eq!(reply_code(err), 5);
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
