// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-423h`** — **`blk.vidl` server** của `nvmesrv`: `capacity`/`sector_size`/`read`/`write`/
//! `flush` trên **một** namespace NVMe (LBA 512 B, `nsze`), cùng hợp đồng byte với `blksrv`.
//!
//! # Vì sao tách khỏi driver
//!
//! `dev.rs` biết thanh ghi/queue NVMe nhưng **không** biết `blk.vidl`; `blksrv` biết virtio-blk
//! nhưng không biết NVMe. Tệp này là tầng **dịch vụ** ở giữa, generic trên [`SectorIo`] để:
//!
//! * ảnh sản phẩm cài [`SectorIo`] bằng [`crate::dev::Nvme`] (phần cứng thật);
//! * host test cài bằng một mảng byte — **0 cap, 0 QEMU** (`D2-05`: đỏ trước).
//!
//! Nhờ vậy `fssrv` chỉ thấy đúng hợp đồng `spec/protocols/blk.vidl`: đơn vị **sector**, reply
//! `status | value << 8`, mã lỗi ABI ở byte 1 — không phụ thuộc thiết bị.
//!
//! # Trạng thái / lỗi (không bịa số)
//!
//! | `status` | nghĩa | khi nào |
//! |---:|---|---|
//! | `0` [`status::OK`] | thành công | `value` = số sector đã xử lý |
//! | `2` [`status::ERR`] | lỗi | byte 1 = mã `spec/abi.toml [error]`: `InvalidArgument` (5) cho tham số/dải/buffer; `IllegalOperation` (17) cho lỗi I/O |
//! | `3` [`status::NOFS`] | chưa sẵn sàng | gọi **trước** `init` (`ready = false`) hoặc `nsze = 0` |
//!
//! # Biên (fail-closed)
//!
//! * `count = 0`, `sector + count` tràn/ngoài `nsze`, buffer ngắn hơn `count × sector_size`, hoặc
//!   đệm vắng ⇒ **từ chối trước** khi chạm thiết bị;
//! * mọi lỗi tăng `stats.errors`; READ/WRITE thành công cộng sector đã xử lý;
//! * không panics, không cấp phát, không `unsafe`.

use vifast_idl::blk;

/// Trạng thái `blk.vidl` (bảng KT-77c).
pub mod status {
    /// `0` — thành công.
    pub const OK: u32 = 0;
    /// `2` — lỗi; byte 1 là mã lỗi ABI.
    pub const ERR: u32 = 2;
    /// `3` — thiết bị chưa sẵn sàng.
    pub const NOFS: u32 = 3;
}

/// Mã ABI `InvalidArgument` (5) — **tra bảng** `spec/abi.toml` (sinh vào `vifast_abi::ERRORS`),
/// không chép số (`D2-11`).
pub const ABI_INVALID_ARGUMENT: u32 = abi_u32("InvalidArgument");

/// Mã ABI `IllegalOperation` (17) — lỗi I/O (bảng `[error]` không có mã riêng cho I/O; chiếu sang
/// mã **có tên** gần nhất, cùng khuôn `fssrv::status::ABI_ILLEGAL_OPERATION`).
pub const ABI_IO: u32 = abi_u32("IllegalOperation");

/// Tra mã lỗi theo **tên** trong bảng sinh từ `spec/abi.toml`; `0` nếu spec đổi tên (lỗi lộ ra
/// ngay ở test `ma_loi_khop_abi`, không im lặng nhận số sai).
const fn abi_u32(name: &str) -> u32 {
    let mut index = 0;
    while index < vifast_abi::ERRORS.len() {
        if str_eq(vifast_abi::ERRORS[index].0, name) {
            return vifast_abi::ERRORS[index].1 as u32;
        }
        index += 1;
    }
    0
}

/// So `&str` trong `const fn`.
const fn str_eq(left: &str, right: &str) -> bool {
    let (left, right) = (left.as_bytes(), right.as_bytes());
    if left.len() != right.len() {
        return false;
    }
    let mut index = 0;
    while index < left.len() {
        if left[index] != right[index] {
            return false;
        }
        index += 1;
    }
    true
}

/// Lỗi I/O của phương tiện — biến thể duy nhất vì `blk.vidl` chỉ cần "đọc/ghi hỏng".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlkIoError {
    /// Thiết bị trả lỗi/timeout/trạng thái lạ (chi tiết do driver in riêng).
    Io,
}

/// Phương tiện sector mà [`BlkService`] phục vụ — **cửa duy nhất** tới phần cứng.
///
/// `ready = false` (chưa `Nvme::new`) ⇒ mọi `read`/`write`/`flush` trả `NOFS`; `capacity_sectors
/// = 0` cũng là "chưa lên" (đúng `blk.vidl`: "thiết bị chưa lên ⇒ 0").
pub trait SectorIo {
    /// `true` ⇔ controller đã init xong và namespace dùng được.
    fn ready(&self) -> bool;
    /// Số sector của namespace (`nsze`), đơn vị `sector_size` byte.
    fn capacity_sectors(&self) -> u64;
    /// Cỡ sector (byte) — NVMe namespace của `KT-423h` là 512.
    fn sector_size(&self) -> u32;
    /// Đọc `count` sector từ `lba` vào `out` (dài **ít nhất** `count × sector_size`).
    fn read_blocks(&mut self, lba: u64, count: u32, out: &mut [u8]) -> Result<(), BlkIoError>;
    /// Ghi `count` sector từ `data` tại `lba`.
    fn write_blocks(&mut self, lba: u64, count: u32, data: &[u8]) -> Result<(), BlkIoError>;
    /// Đẩy cache ghi xuống phương tiện (barrier của `fsync`).
    fn flush(&mut self) -> Result<(), BlkIoError>;
}

/// Bộ đếm của dịch vụ — evidence `# nvme: blk read/write ok=1 reads=… writes=…`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BlkStats {
    /// Số request `read` thành công.
    pub reads: u32,
    /// Số request `write` thành công.
    pub writes: u32,
    /// Số request `flush` thành công.
    pub flushes: u32,
    /// Tổng sector đã đọc.
    pub sectors_read: u64,
    /// Tổng sector đã ghi.
    pub sectors_written: u64,
    /// Số request bị từ chối (mọi lý do).
    pub errors: u32,
}

impl BlkStats {
    /// `true` ⇔ đã phục vụ **cả** đọc lẫn ghi (điều kiện in evidence `read/write ok=1`).
    pub const fn both_directions(&self) -> bool {
        self.reads > 0 && self.writes > 0
    }
}

/// Dịch vụ `blk.vidl`: một [`SectorIo`] + bộ đếm. Không biết IPC (vòng `Recv/Reply` ở chương
/// trình), không biết NVMe (adapter [`crate::dev::Nvme`]).
#[derive(Clone, Copy, Debug)]
pub struct BlkService<S: SectorIo> {
    store: S,
    stats: BlkStats,
}

impl<S: SectorIo> BlkService<S> {
    /// Dịch vụ trên phương tiện `store` (có thể chưa `ready` — đúng ca âm "gọi trước init").
    pub const fn new(store: S) -> Self {
        Self {
            store,
            stats: BlkStats {
                reads: 0,
                writes: 0,
                flushes: 0,
                sectors_read: 0,
                sectors_written: 0,
                errors: 0,
            },
        }
    }

    /// Phương tiện bên dưới.
    pub const fn store(&self) -> &S {
        &self.store
    }

    /// Phương tiện bên dưới (ghi — adapter đổi trần poll khi test).
    pub fn store_mut(&mut self) -> &mut S {
        &mut self.store
    }

    /// Bộ đếm hiện tại (`Copy`).
    pub const fn stats(&self) -> BlkStats {
        self.stats
    }

    /// `true` ⇔ thiết bị sẵn sàng và có namespace.
    pub fn ready(&self) -> bool {
        self.store.ready() && self.store.capacity_sectors() > 0
    }

    /// Phục vụ **một** request đã giải mã từ `label`/`length`/`MR0..MR3`; trả **MR0** của reply.
    ///
    /// `capacity`/`sector_size` trả giá trị `u64` trần (đúng `returns u64`/`u32` của `blk.vidl`);
    /// ba method còn lại trả `status | value << 8`. `buf` là buffer của người gọi (ảnh: Frame
    /// dùng chung; test: mảng byte) — `None`/ngắn hơn ⇒ `ERR` + `InvalidArgument` (5).
    pub fn handle(&mut self, label: u32, length: u8, mr: &[u64; 4], buf: Option<&mut [u8]>) -> u64 {
        let request = match blk::decode(label, length, mr) {
            Some(request) => request,
            None => return self.fail(ABI_INVALID_ARGUMENT),
        };
        match request {
            blk::Request::Capacity => {
                if self.ready() {
                    self.store.capacity_sectors()
                } else {
                    0
                }
            }
            blk::Request::SectorSize => {
                if self.store.capacity_sectors() > 0 {
                    u64::from(self.store.sector_size())
                } else {
                    0
                }
            }
            blk::Request::Read { sector, count } => match buf {
                Some(buf) => self.read(sector, count, buf),
                None => self.fail(ABI_INVALID_ARGUMENT),
            },
            blk::Request::Write { sector, count } => match buf {
                Some(buf) => self.write(sector, count, buf),
                None => self.fail(ABI_INVALID_ARGUMENT),
            },
            blk::Request::Flush => self.flush(),
        }
    }

    /// Reply lỗi `ERR | code << 8` (+ đếm lỗi).
    fn fail(&mut self, code: u32) -> u64 {
        self.stats.errors = self.stats.errors.saturating_add(1);
        u64::from(status::ERR | (code << 8))
    }

    /// Reply `NOFS` (thiết bị chưa init) — không phải lỗi tham số nhưng vẫn đếm.
    fn nofs(&mut self) -> u64 {
        self.stats.errors = self.stats.errors.saturating_add(1);
        u64::from(status::NOFS)
    }

    /// Kiểm chung `(sector, count, buf_len)`: `Ok(wanted)` hoặc `Err(reply)`.
    fn check(&mut self, sector: u64, count: u32, buf_len: usize) -> Result<usize, u64> {
        if !self.ready() {
            return Err(self.nofs());
        }
        if count == 0 {
            return Err(self.fail(ABI_INVALID_ARGUMENT));
        }
        let sector_size = usize::try_from(self.store.sector_size())
            .map_err(|_| self.fail(ABI_INVALID_ARGUMENT))?;
        let wanted = (count as usize)
            .checked_mul(sector_size)
            .ok_or_else(|| self.fail(ABI_INVALID_ARGUMENT))?;
        let end = sector
            .checked_add(u64::from(count))
            .ok_or_else(|| self.fail(ABI_INVALID_ARGUMENT))?;
        if end > self.store.capacity_sectors() {
            return Err(self.fail(ABI_INVALID_ARGUMENT));
        }
        if buf_len < wanted {
            return Err(self.fail(ABI_INVALID_ARGUMENT));
        }
        Ok(wanted)
    }

    /// `read`: kiểm biên **trước** khi chạm thiết bị; reply `OK | count << 8` khi đủ sector.
    fn read(&mut self, sector: u64, count: u32, buf: &mut [u8]) -> u64 {
        let wanted = match self.check(sector, count, buf.len()) {
            Ok(wanted) => wanted,
            Err(reply) => return reply,
        };
        if self
            .store
            .read_blocks(sector, count, &mut buf[..wanted])
            .is_err()
        {
            return self.fail(ABI_IO);
        }
        self.stats.reads = self.stats.reads.saturating_add(1);
        self.stats.sectors_read = self.stats.sectors_read.saturating_add(u64::from(count));
        u64::from(status::OK | (count << 8))
    }

    /// `write`: cùng biên như `read`; reply `OK | count << 8`.
    fn write(&mut self, sector: u64, count: u32, buf: &[u8]) -> u64 {
        let wanted = match self.check(sector, count, buf.len()) {
            Ok(wanted) => wanted,
            Err(reply) => return reply,
        };
        if self
            .store
            .write_blocks(sector, count, &buf[..wanted])
            .is_err()
        {
            return self.fail(ABI_IO);
        }
        self.stats.writes = self.stats.writes.saturating_add(1);
        self.stats.sectors_written = self.stats.sectors_written.saturating_add(u64::from(count));
        u64::from(status::OK | (count << 8))
    }

    /// `flush`: chưa init ⇒ `NOFS`; thiết bị lỗi ⇒ `ERR` + `IllegalOperation` 17.
    fn flush(&mut self) -> u64 {
        if !self.ready() {
            return self.nofs();
        }
        if self.store.flush().is_err() {
            return self.fail(ABI_IO);
        }
        self.stats.flushes = self.stats.flushes.saturating_add(1);
        u64::from(status::OK)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Phương tiện giả 8 sector 512 B (4 KiB) — đủ cho mọi ca của dịch vụ.
    struct FakeStore {
        bytes: [u8; 4096],
        ready: bool,
        fail: bool,
        reads: u32,
        writes: u32,
        flushes: u32,
    }

    impl FakeStore {
        fn new(ready: bool) -> Self {
            Self {
                bytes: [0u8; 4096],
                ready,
                fail: false,
                reads: 0,
                writes: 0,
                flushes: 0,
            }
        }

        fn range(&self, lba: u64, count: u32) -> Option<core::ops::Range<usize>> {
            let start = usize::try_from(lba).ok()?.checked_mul(512)?;
            let end = start.checked_add(count as usize * 512)?;
            if end > self.bytes.len() {
                return None;
            }
            Some(start..end)
        }
    }

    impl SectorIo for FakeStore {
        fn ready(&self) -> bool {
            self.ready
        }
        fn capacity_sectors(&self) -> u64 {
            if self.ready {
                (self.bytes.len() / 512) as u64
            } else {
                0
            }
        }
        fn sector_size(&self) -> u32 {
            512
        }
        fn read_blocks(&mut self, lba: u64, count: u32, out: &mut [u8]) -> Result<(), BlkIoError> {
            if self.fail {
                return Err(BlkIoError::Io);
            }
            let range = self.range(lba, count).ok_or(BlkIoError::Io)?;
            out[..range.len()].copy_from_slice(&self.bytes[range]);
            self.reads += 1;
            Ok(())
        }
        fn write_blocks(&mut self, lba: u64, count: u32, data: &[u8]) -> Result<(), BlkIoError> {
            if self.fail {
                return Err(BlkIoError::Io);
            }
            let range = self.range(lba, count).ok_or(BlkIoError::Io)?;
            let len = range.len();
            self.bytes[range].copy_from_slice(&data[..len]);
            self.writes += 1;
            Ok(())
        }
        fn flush(&mut self) -> Result<(), BlkIoError> {
            if self.fail {
                return Err(BlkIoError::Io);
            }
            self.flushes += 1;
            Ok(())
        }
    }

    fn request(
        service: &mut BlkService<FakeStore>,
        method: u32,
        mr: [u64; 4],
        buf: Option<&mut [u8]>,
    ) -> u64 {
        let length = blk::arity(method).expect("method");
        let label = (blk::encode_info(method, 0, length) as u32) & blk::LABEL_MASK;
        service.handle(label, length, &mr, buf)
    }

    fn decode_status(reply: u64) -> (u32, u32) {
        let reply = reply as u32;
        (reply & 0xFF, (reply >> 8) & 0xFF)
    }

    /// `capacity`/`sector_size` trả **đúng** số của namespace (512 B, `nsze`), cả khi chưa init
    /// thì `capacity = 0` (đúng `blk.vidl`: "thiết bị chưa lên ⇒ 0").
    #[test]
    fn info_tra_dung_nsze_va_sector_size() {
        let mut service = BlkService::new(FakeStore::new(true));
        assert_eq!(request(&mut service, blk::METHOD_CAPACITY, [0; 4], None), 8);
        assert_eq!(
            request(&mut service, blk::METHOD_SECTOR_SIZE, [0; 4], None),
            512
        );
        let mut cold = BlkService::new(FakeStore::new(false));
        assert_eq!(request(&mut cold, blk::METHOD_CAPACITY, [0; 4], None), 0);
        assert_eq!(request(&mut cold, blk::METHOD_SECTOR_SIZE, [0; 4], None), 0);
    }

    /// **Ca âm bắt buộc**: gọi `read`/`write`/`flush` **trước** init ⇒ `NOFS` (3) có tên, không
    /// chạm phương tiện.
    #[test]
    fn goi_truoc_init_tra_nofs_co_ten() {
        let mut service = BlkService::new(FakeStore::new(false));
        let mut buf = [0u8; 512];
        let reply = request(&mut service, blk::METHOD_READ, [0, 1, 0, 0], Some(&mut buf));
        assert_eq!(reply as u32 & 0xFF, status::NOFS);
        assert_eq!(
            request(
                &mut service,
                blk::METHOD_WRITE,
                [0, 1, 0, 0],
                Some(&mut buf)
            ) as u32
                & 0xFF,
            status::NOFS
        );
        assert_eq!(
            request(&mut service, blk::METHOD_FLUSH, [0; 4], None) as u32 & 0xFF,
            status::NOFS
        );
        assert_eq!(service.stats().errors, 3);
        assert_eq!(service.store().reads, 0);
    }

    /// **Ca âm bắt buộc**: `sector + count` ngoài `nsze` ⇒ `ERR` + `InvalidArgument` (5), **trước**
    /// khi phát lệnh; `count = 0` cũng bị từ chối.
    #[test]
    fn lba_ngoai_nsze_va_count_0_bi_tu_choi() {
        let mut service = BlkService::new(FakeStore::new(true));
        let mut buf = [0u8; 4096];
        let reply = request(&mut service, blk::METHOD_READ, [7, 2, 0, 0], Some(&mut buf));
        assert_eq!(decode_status(reply), (status::ERR, ABI_INVALID_ARGUMENT));
        let reply = request(
            &mut service,
            blk::METHOD_WRITE,
            [u64::MAX, 2, 0, 0],
            Some(&mut buf),
        );
        assert_eq!(decode_status(reply), (status::ERR, ABI_INVALID_ARGUMENT));
        let reply = request(&mut service, blk::METHOD_READ, [0, 0, 0, 0], Some(&mut buf));
        assert_eq!(decode_status(reply), (status::ERR, ABI_INVALID_ARGUMENT));
        assert_eq!(service.store().reads, 0, "chưa chạm phương tiện");
        assert_eq!(service.stats().errors, 3);
    }

    /// Buffer ngắn hơn `count × sector_size` / vắng buffer ⇒ `ERR` + 5 (fail-closed).
    #[test]
    fn buffer_ngan_hoac_vang_bi_tu_choi() {
        let mut service = BlkService::new(FakeStore::new(true));
        let mut one = [0u8; 512];
        let reply = request(&mut service, blk::METHOD_READ, [0, 2, 0, 0], Some(&mut one));
        assert_eq!(decode_status(reply), (status::ERR, ABI_INVALID_ARGUMENT));
        let reply = request(&mut service, blk::METHOD_READ, [0, 1, 0, 0], None);
        assert_eq!(decode_status(reply), (status::ERR, ABI_INVALID_ARGUMENT));
        assert_eq!(service.store().reads, 0);
    }

    /// Read → write → read lại khớp **từng byte**, reply `OK | count << 8`, bộ đếm đúng; `flush`
    /// gọi xuống phương tiện.
    #[test]
    fn doc_ghi_roundtrip_va_bo_dem() {
        let mut service = BlkService::new(FakeStore::new(true));
        let mut data = [0u8; 1024];
        for (index, byte) in data.iter_mut().enumerate() {
            *byte = (index as u8).wrapping_mul(13).wrapping_add(5);
        }
        let reply = request(
            &mut service,
            blk::METHOD_WRITE,
            [3, 2, 0, 0],
            Some(&mut data),
        );
        assert_eq!(reply as u32 & 0xFF, status::OK);
        assert_eq!((reply as u32 >> 8) & 0xFF_FFFF, 2);
        let mut back = [0u8; 1024];
        let reply = request(
            &mut service,
            blk::METHOD_READ,
            [3, 2, 0, 0],
            Some(&mut back),
        );
        assert_eq!((reply as u32 >> 8) & 0xFF_FFFF, 2);
        assert_eq!(back, data);
        assert_eq!(
            request(&mut service, blk::METHOD_FLUSH, [0; 4], None) as u32 & 0xFF,
            status::OK
        );
        let stats = service.stats();
        assert_eq!((stats.reads, stats.writes, stats.flushes), (1, 1, 1));
        assert_eq!((stats.sectors_read, stats.sectors_written), (2, 2));
        assert!(stats.both_directions());
        assert_eq!(service.store().flushes, 1);
    }

    /// Lỗi phương tiện ⇒ `ERR` + `IllegalOperation` (17); không tăng bộ đếm thành công.
    #[test]
    fn loi_phuong_tien_tra_err_io() {
        let mut service = BlkService::new(FakeStore::new(true));
        service.store_mut().fail = true;
        let mut buf = [0u8; 512];
        let reply = request(&mut service, blk::METHOD_READ, [0, 1, 0, 0], Some(&mut buf));
        assert_eq!(decode_status(reply), (status::ERR, ABI_IO));
        assert_eq!(
            request(&mut service, blk::METHOD_FLUSH, [0; 4], None) as u32 & 0xFF,
            status::ERR
        );
        assert_eq!(service.stats().reads, 0);
        assert_eq!(service.stats().errors, 2);
    }

    /// Decode hỏng (label lạ/arity sai) ⇒ `ERR` + 5; **không** đụng phương tiện.
    #[test]
    fn decode_hong_tra_err_khong_cham_phuong_tien() {
        let mut service = BlkService::new(FakeStore::new(true));
        let mut buf = [0u8; 512];
        let reply = service.handle(0x777, 0, &[0; 4], Some(&mut buf));
        assert_eq!(decode_status(reply), (status::ERR, ABI_INVALID_ARGUMENT));
        // `read` khai `length = 1` (thiếu `count`) ⇒ decode từ chối (arity chính xác).
        let reply = service.handle(blk::METHOD_READ, 1, &[0, 1, 0, 0], Some(&mut buf));
        assert_eq!(decode_status(reply), (status::ERR, ABI_INVALID_ARGUMENT));
        assert_eq!(service.store().reads, 0);
    }

    /// Mã lỗi phải khớp bảng `spec/abi.toml [error]` — không bịa số.
    #[test]
    fn ma_loi_khop_bang_abi() {
        fn code(name: &str) -> u32 {
            let mut index = 0;
            while index < vifast_abi::ERRORS.len() {
                let (entry, value) = vifast_abi::ERRORS[index];
                if entry.as_bytes() == name.as_bytes() {
                    return u32::from(value);
                }
                index += 1;
            }
            panic!("spec/abi.toml [error] thiếu mã {name}");
        }
        assert_eq!(ABI_INVALID_ARGUMENT, code("InvalidArgument"));
        assert_eq!(ABI_IO, code("IllegalOperation"));
        assert_ne!(status::NOFS, status::ERR);
    }
}
