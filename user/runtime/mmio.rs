// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-420d** (`D2-269` Q1, `D2-272`) — `MmioRegion`: **cửa sổ MMIO an toàn** cho driver U-mode.
//!
//! # Mô hình mối đe dọa (threat model) — `KT-420d` F1
//!
//! * Driver W9 (`netsrv`/`blksrv`/`gpusrv`/`nvmesrv`) là **tin cậy ở mức logic** (không cố ý phá
//!   hệ thống), nhưng **không** được phép tạo UB bằng API **an toàn**; chúng **bắt buộc**
//!   `#![forbid(unsafe_code)]` (`D2-269` mục 3).
//! * Vì vậy mọi truy cập bộ nhớ thô (volatile, `core::slice::from_raw_parts*`) phải đi qua
//!   [`MmioRegion`]/[`crate::dma::DmaBuf`] — nơi **biên + căn lề + tràn số** được kiểm **trước**
//!   mỗi lần chạm.
//! * Backend volatile **không** nằm trong API công khai của crate: không có trait `MmioAccess`,
//!   không có `VolatileBus`; driver không thể gọi `read_volatile(va_bất_kỳ)` bằng API an toàn.
//!   (Bản F1 bị review đối kháng bắt đúng lỗ này: trait + `VolatileBus` từng `pub`, nên driver
//!   `forbid(unsafe)` vẫn gọi được volatile **chưa kiểm/căn lề** — tức UB qua API an toàn.)
//!
//! # Vì sao tệp này `#![forbid(unsafe_code)]`
//!
//! Phần nguy hiểm duy nhất của userland là đọc/ghi volatile và tạo lát cắt từ `(va, len)`; chúng
//! nằm **một chỗ**: [`crate::dma`] (allowlist `D2-17`). Tệp này chỉ giữ **chính sách** (cửa sổ,
//! biên, tràn, căn lề) và gọi các hàm **an toàn** `pub(crate)` của backend — nhờ vậy `#![forbid
//! (unsafe_code)]` ở đây là **bằng chứng biên dịch**, không phải lời hứa.
//!
//! # Hợp đồng
//!
//! * [`MmioRegion::new`] từ chối **trước** khi tạo: cửa sổ rỗng (`len == 0`), địa chỉ `0` (giá
//!   trị dành riêng "chưa map"), `len > isize::MAX`/`base + len` tràn `usize`, hoặc `base` không
//!   căn [`MMIO_ALIGN`]. Hai mã lỗi đúng ngữ nghĩa ABI: [`MmioError::InvalidArgument`] và
//!   [`MmioError::Alignment`].
//! * Mọi `read_*`/`write_*` chỉ chạm `[base, base + len)`: `offset + size` tràn hoặc vượt `len`
//!   ⇒ `InvalidArgument`; địa chỉ tuyệt đối không căn **tự nhiên** của kiểu (`u16` → 2, `u32` →
//!   4, `u64` → 8) ⇒ `Alignment`. Truy cập bị từ chối **không** gọi xuống backend.
//! * `Err` **không** đổi trạng thái vùng: `MmioRegion` là bất biến sau khi tạo.
//!
//! # Vì sao cửa sổ phải căn [`MMIO_ALIGN`] (4) chứ không phải 8
//!
//! BAR PCI map theo trang (4 KiB) nên thực tế luôn căn hơn 8; nhưng một số khối con (MSI-X
//! table/PBA) có thể chỉ căn 4. Chọn 4 là **sàn** kiểm được, còn truy cập `u64` vẫn đòi căn 8
//! **tại thời điểm truy cập** — đúng nơi kiến trúc có thể sinh lỗi (RISC-V/aarch64 không cho
//! truy cập MMIO lệch căn).
//!
//! # Vì sao `base` do driver truyền (không phải token)
//!
//! *Địa chỉ* MMIO là dữ kiện phần cứng (BAR/ECAM/UART) do `pcidrv`/`Frame.GetAddress` cấp ở W9;
//! driver **phải** mô tả được cửa sổ của mình. Ranh giới an ninh thật của U-mode là **mức đặc
//! quyền** (`D2-101`): mọi truy cập chỉ chạm VA user của chính tiến trình — sai `base` ⇒ page
//! fault, **không** đọc được bộ nhớ kernel/tiến trình khác. Cái mà API này **cấm** là *bỏ qua*
//! kiểm biên/căn lề trong một cửa sổ (lỗi F1 của bản trước).
#![forbid(unsafe_code)]

/// Căn lề tối thiểu của một cửa sổ MMIO: 4 byte (thanh ghi 32 bit).
pub const MMIO_ALIGN: usize = 4;

/// Lỗi tạo/truy cập một [`MmioRegion`] — **đúng hai mã** mà W9 cần ánh xạ ra ABI.
///
/// * [`MmioError::InvalidArgument`] — tham số vô nghĩa (cửa sổ rỗng, địa chỉ `0`, tràn `usize`,
///   offset/vùng vượt biên).
/// * [`MmioError::Alignment`] — địa chỉ không căn lề tự nhiên của kiểu truy cập.
///
/// Không có biến thể thứ ba: mã ABI (5/6) do tầng gọi ánh xạ, tệp này **không** chép số của
/// `spec/abi.toml` (D2-11: spec là nguồn sự thật duy nhất).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MmioError {
    /// Tham số vô nghĩa / vượt biên / tràn số.
    InvalidArgument,
    /// Địa chỉ không căn lề tự nhiên của kiểu truy cập.
    Alignment,
}

/// **Cửa sổ MMIO** `[base, base + len)` — mọi truy cập đi qua backend volatile **sau** khi kiểm
/// biên + căn lề; không thể tạo cửa sổ sai (xem [`MmioRegion::new`]).
///
/// Trường private ⇒ giá trị chỉ đến từ [`Self::new`]. Không có tham số kiểu/backend công khai:
/// backend là chi tiết `pub(crate)` của crate (xem đầu tệp).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MmioRegion {
    base: usize,
    len: usize,
}

impl MmioRegion {
    /// Cửa sổ `[base, base + len)`; `Err` **trước** khi có giá trị.
    ///
    /// Từ chối khi: `len == 0` (cửa sổ rỗng không có ngữ nghĩa), `base == 0` (giá trị dành riêng
    /// "chưa map" của loader), `len > isize::MAX` hoặc `base + len` tràn `usize` (con trỏ không
    /// hợp lệ) ⇒ [`MmioError::InvalidArgument`]; `base` không chia hết [`MMIO_ALIGN`] ⇒
    /// [`MmioError::Alignment`].
    pub fn new(base: usize, len: usize) -> Result<Self, MmioError> {
        if len == 0 || base == 0 || len > isize::MAX as usize {
            return Err(MmioError::InvalidArgument);
        }
        if !base.is_multiple_of(MMIO_ALIGN) {
            return Err(MmioError::Alignment);
        }
        if base.checked_add(len).is_none() {
            return Err(MmioError::InvalidArgument);
        }
        Ok(Self { base, len })
    }

    /// Địa chỉ VA của byte đầu cửa sổ.
    pub const fn base(&self) -> usize {
        self.base
    }

    /// Cỡ cửa sổ (byte) — luôn `> 0` với giá trị dựng qua [`Self::new`].
    pub const fn len(&self) -> usize {
        self.len
    }

    /// Cửa sổ rỗng? Luôn `false` (constructor từ chối `len == 0`); có mặt để thoả hợp đồng
    /// `len()`/`is_empty()` của thư viện chuẩn.
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// VA **ngay sau** byte cuối (`base + len`) — không tràn (đã kiểm trong [`Self::new`]).
    pub const fn end(&self) -> usize {
        self.base + self.len
    }

    /// Đổi `offset`/`size` thành VA tuyệt đối **sau khi** kiểm biên + căn lề tự nhiên.
    ///
    /// Thứ tự kiểm: tràn `offset + size` → vượt `len` → tràn `base + offset` → căn `size`.
    /// `size` là hằng của kiểu gọi (1/2/4/8) nên khác 0.
    fn checked_va(&self, offset: usize, size: usize) -> Result<usize, MmioError> {
        let end = offset.checked_add(size).ok_or(MmioError::InvalidArgument)?;
        if end > self.len {
            return Err(MmioError::InvalidArgument);
        }
        let va = self
            .base
            .checked_add(offset)
            .ok_or(MmioError::InvalidArgument)?;
        if !va.is_multiple_of(size) {
            return Err(MmioError::Alignment);
        }
        Ok(va)
    }

    /// Đọc 8 bit tại `offset` (0 ≤ offset < [`Self::len`]).
    pub fn read_u8(&self, offset: usize) -> Result<u8, MmioError> {
        Ok(backend::volatile_read_u8(self.checked_va(offset, 1)?))
    }

    /// Đọc 16 bit tại `offset` (căn 2).
    pub fn read_u16(&self, offset: usize) -> Result<u16, MmioError> {
        Ok(backend::volatile_read_u16(self.checked_va(offset, 2)?))
    }

    /// Đọc 32 bit tại `offset` (căn 4).
    pub fn read_u32(&self, offset: usize) -> Result<u32, MmioError> {
        Ok(backend::volatile_read_u32(self.checked_va(offset, 4)?))
    }

    /// Đọc 64 bit tại `offset` (căn 8).
    pub fn read_u64(&self, offset: usize) -> Result<u64, MmioError> {
        Ok(backend::volatile_read_u64(self.checked_va(offset, 8)?))
    }

    /// Ghi 8 bit tại `offset`.
    pub fn write_u8(&self, offset: usize, value: u8) -> Result<(), MmioError> {
        let va = self.checked_va(offset, 1)?;
        backend::volatile_write_u8(va, value);
        Ok(())
    }

    /// Ghi 16 bit tại `offset` (căn 2).
    pub fn write_u16(&self, offset: usize, value: u16) -> Result<(), MmioError> {
        let va = self.checked_va(offset, 2)?;
        backend::volatile_write_u16(va, value);
        Ok(())
    }

    /// Ghi 32 bit tại `offset` (căn 4).
    pub fn write_u32(&self, offset: usize, value: u32) -> Result<(), MmioError> {
        let va = self.checked_va(offset, 4)?;
        backend::volatile_write_u32(va, value);
        Ok(())
    }

    /// Ghi 64 bit tại `offset` (căn 8).
    pub fn write_u64(&self, offset: usize, value: u64) -> Result<(), MmioError> {
        let va = self.checked_va(offset, 8)?;
        backend::volatile_write_u64(va, value);
        Ok(())
    }
}

// ---------------------------------------------------------------------------------------------
// Backend volatile — **không** thuộc API công khai.
//
// * Build sản phẩm (`cfg(not(test))`): gọi thẳng các hàm `pub(crate)` của [`crate::dma`] — nơi
//   duy nhất có `unsafe` (`D2-17`/`D2-269` Q1).
// * Build test (`cargo test -p vifast-urt`, hoặc `rustc --test mmio.rs` độc lập theo bước cổng):
//   dùng backend **giả an toàn** ghi lại VA/value. Nhờ vậy ca âm chứng minh được "truy cập bị từ
//   chối **không** chạm thiết bị" và `mmio.rs` vẫn biên dịch độc lập (không có `crate::dma`).
// ---------------------------------------------------------------------------------------------

#[cfg(not(test))]
use crate::dma as backend;

#[cfg(test)]
mod backend {
    //! Backend giả **chỉ test**: ghi lại lần truy cập cuối, trả giá trị tất định theo VA.
    //!
    //! Trạng thái trong `thread_local` để các ca chạy song song của harness không giẫm nhau.

    use std::cell::Cell;
    use std::thread_local;

    thread_local! {
        static READS: Cell<usize> = const { Cell::new(0) };
        static WRITES: Cell<usize> = const { Cell::new(0) };
        static LAST_VA: Cell<usize> = const { Cell::new(0) };
        static LAST_VALUE: Cell<u64> = const { Cell::new(0) };
    }

    /// Xoá bộ đếm của **thread hiện tại** (gọi đầu mỗi ca).
    pub(super) fn reset() {
        READS.with(|cell| cell.set(0));
        WRITES.with(|cell| cell.set(0));
        LAST_VA.with(|cell| cell.set(0));
        LAST_VALUE.with(|cell| cell.set(0));
    }

    /// Số lần backend đã được gọi để đọc.
    pub(super) fn read_count() -> usize {
        READS.with(Cell::get)
    }

    /// Số lần backend đã được gọi để ghi.
    pub(super) fn write_count() -> usize {
        WRITES.with(Cell::get)
    }

    /// VA tuyệt đối của lần truy cập cuối.
    pub(super) fn last_va() -> usize {
        LAST_VA.with(Cell::get)
    }

    /// Giá trị của lần ghi cuối.
    pub(super) fn last_value() -> u64 {
        LAST_VALUE.with(Cell::get)
    }

    fn record_read(va: usize) {
        READS.with(|cell| cell.set(cell.get() + 1));
        LAST_VA.with(|cell| cell.set(va));
    }

    fn record_write(va: usize, value: u64) {
        WRITES.with(|cell| cell.set(cell.get() + 1));
        LAST_VA.with(|cell| cell.set(va));
        LAST_VALUE.with(|cell| cell.set(value));
    }

    pub(super) fn volatile_read_u8(va: usize) -> u8 {
        record_read(va);
        (va & 0xFF) as u8
    }

    pub(super) fn volatile_read_u16(va: usize) -> u16 {
        record_read(va);
        (va & 0xFFFF) as u16
    }

    pub(super) fn volatile_read_u32(va: usize) -> u32 {
        record_read(va);
        (va & 0xFFFF_FFFF) as u32
    }

    pub(super) fn volatile_read_u64(va: usize) -> u64 {
        record_read(va);
        va as u64
    }

    pub(super) fn volatile_write_u8(va: usize, value: u8) {
        record_write(va, u64::from(value));
    }

    pub(super) fn volatile_write_u16(va: usize, value: u16) {
        record_write(va, u64::from(value));
    }

    pub(super) fn volatile_write_u32(va: usize, value: u32) {
        record_write(va, u64::from(value));
    }

    pub(super) fn volatile_write_u64(va: usize, value: u64) {
        record_write(va, value);
    }
}

#[cfg(test)]
mod tests {
    use super::backend;
    use super::{MmioError, MmioRegion, MMIO_ALIGN};

    /// Cửa sổ hợp lệ mẫu: `[0x1000, 0x1100)`.
    fn window() -> MmioRegion {
        match MmioRegion::new(0x1000, 0x100) {
            Ok(region) => region,
            Err(error) => panic!("cửa sổ mẫu phải dựng được: {:?}", error),
        }
    }

    #[test]
    fn cua_so_hop_le_doc_ghi_dung_va_tuyet_doi() {
        backend::reset();
        let region = window();
        assert_eq!(region.base(), 0x1000);
        assert_eq!(region.len(), 0x100);
        assert_eq!(region.end(), 0x1100);
        assert!(!region.is_empty(), "cửa sổ 0x100 byte không rỗng");
        // offset 0 là biên dưới **hợp lệ** (ca dương của "0 và > len").
        assert_eq!(
            region.read_u32(0),
            Ok(0x1000),
            "phải đọc ở VA tuyệt đối base + offset"
        );
        assert_eq!(backend::last_va(), 0x1000);
        // Byte cuối cửa sổ vẫn hợp lệ.
        assert!(region.read_u8(0xFF).is_ok(), "byte cuối phải đọc được");
        assert_eq!(backend::last_va(), 0x10FF);
        // Ghi: giá trị + VA đến đúng backend.
        assert!(region.write_u16(0x10, 0xBEEF).is_ok());
        assert_eq!(backend::write_count(), 1);
        assert_eq!(backend::last_va(), 0x1010);
        assert_eq!(backend::last_value(), 0xBEEF);
    }

    #[test]
    fn cua_so_rong_hoac_dia_chi_0_bi_tu_choi() {
        assert_eq!(
            MmioRegion::new(0x1000, 0).err(),
            Some(MmioError::InvalidArgument),
            "cửa sổ rỗng không có ngữ nghĩa"
        );
        assert_eq!(
            MmioRegion::new(0, 0x100).err(),
            Some(MmioError::InvalidArgument),
            "VA 0 là giá trị dành riêng 'chưa map'"
        );
    }

    #[test]
    fn can_le_sai_bi_tu_choi() {
        // `base` lệch 2 byte so với sàn MMIO_ALIGN = 4.
        assert_eq!(
            MmioRegion::new(0x1002, 0x100).err(),
            Some(MmioError::Alignment)
        );
        assert_eq!(MMIO_ALIGN, 4, "sàn căn lề là thanh ghi 32 bit");
        // Căn 8 vẫn hợp lệ (mạnh hơn sàn).
        assert!(MmioRegion::new(0x1008, 0x100).is_ok());
    }

    #[test]
    fn tran_usize_khi_tao_bi_tu_choi() {
        assert_eq!(
            MmioRegion::new(0x1000, usize::MAX).err(),
            Some(MmioError::InvalidArgument),
            "len > isize::MAX là con trỏ không hợp lệ"
        );
        assert_eq!(
            MmioRegion::new(usize::MAX - 0x7, 0x10).err(),
            Some(MmioError::InvalidArgument),
            "base + len tràn usize phải bị từ chối"
        );
    }

    #[test]
    fn doc_vuot_bien_bi_tu_choi_va_khong_cham_backend() {
        backend::reset();
        let region = window();
        // `offset == len` (ngay sau byte cuối) — biên trên **không** thuộc cửa sổ.
        assert_eq!(
            region.read_u8(0x100).err(),
            Some(MmioError::InvalidArgument)
        );
        // `offset > len`.
        assert_eq!(
            region.read_u8(0x101).err(),
            Some(MmioError::InvalidArgument)
        );
        // `u32` bắt đầu trong cửa sổ nhưng kết thúc ngoài (0xFE + 4 > 0x100).
        assert_eq!(
            region.read_u32(0xFE).err(),
            Some(MmioError::InvalidArgument)
        );
        // Tràn `offset + size`.
        assert_eq!(
            region.read_u64(usize::MAX - 3).err(),
            Some(MmioError::InvalidArgument)
        );
        assert_eq!(
            backend::read_count(),
            0,
            "truy cập bị từ chối KHÔNG được chạm backend"
        );
        assert_eq!(backend::write_count(), 0);
    }

    #[test]
    fn can_le_tung_truy_cap_bi_tu_choi_va_khong_cham_backend() {
        backend::reset();
        // Cửa sổ căn 4 (0x1004) nhưng `u64` tại offset 0 đòi căn 8 ⇒ 0x1004 % 8 != 0.
        let region = MmioRegion::new(0x1004, 0x100).expect("căn 4 hợp lệ");
        assert_eq!(region.read_u64(0).err(), Some(MmioError::Alignment));
        // `u32` tại offset 2: 0x1006 % 4 != 0.
        assert_eq!(region.read_u32(2).err(), Some(MmioError::Alignment));
        // `u16` tại offset 1: 0x1005 % 2 != 0.
        assert_eq!(region.write_u16(1, 7).err(), Some(MmioError::Alignment));
        assert_eq!(backend::read_count(), 0, "lệch căn KHÔNG được chạm backend");
        assert_eq!(backend::write_count(), 0);
        // Cùng cửa sổ nhưng căn 8 đầy đủ ⇒ u64 hợp lệ.
        let aligned = MmioRegion::new(0x1008, 0x100).expect("căn 8 hợp lệ");
        assert!(aligned.read_u64(0).is_ok(), "u64 căn 8 phải đọc được");
        assert!(
            aligned.write_u64(8, u64::MAX).is_ok(),
            "u64 căn 8 phải ghi được"
        );
        assert_eq!(backend::last_value(), u64::MAX);
    }

    #[test]
    fn ghi_vuot_bien_va_lech_can_khong_doi_backend() {
        backend::reset();
        let region = window();
        assert_eq!(
            region.write_u8(0x100, 0).err(),
            Some(MmioError::InvalidArgument)
        );
        assert_eq!(
            region.write_u32(0xFD, 0).err(),
            Some(MmioError::InvalidArgument),
            "0xFD + 4 = 0x101 > 0x100"
        );
        assert_eq!(region.write_u32(1, 0).err(), Some(MmioError::Alignment));
        assert_eq!(backend::write_count(), 0);
    }

    #[test]
    fn moi_do_rong_doc_ghi_trong_bien_deu_hop_le() {
        backend::reset();
        // Mọi offset căn lề hợp lệ trong cửa sổ 0x40 phải đọc/ghi được (không chặn oan).
        let region = MmioRegion::new(0x2000, 0x40).expect("cửa sổ hợp lệ");
        for offset in [0, 2, 4, 8, 0x10, 0x38] {
            assert!(region.read_u16(offset).is_ok(), "u16 @ {:#x}", offset);
        }
        for offset in [0, 4, 8, 0x3C] {
            assert!(region.read_u32(offset).is_ok(), "u32 @ {:#x}", offset);
            assert!(region.write_u32(offset, offset as u32).is_ok());
        }
        for offset in [0, 8, 0x38] {
            assert!(region.read_u64(offset).is_ok(), "u64 @ {:#x}", offset);
        }
        assert!(region.read_u8(0x3F).is_ok(), "byte cuối u8");
        assert_eq!(backend::last_va(), 0x203F, "u8 cuối phải tới đúng VA");
    }

    #[test]
    fn backend_tra_gia_tri_theo_va_da_kiem() {
        backend::reset();
        let region = window();
        assert_eq!(region.read_u8(0x11), Ok(0x11), "u8 = byte thấp của VA");
        assert_eq!(region.read_u16(0x12), Ok(0x1012));
        assert_eq!(region.read_u32(0x14), Ok(0x1014));
        assert_eq!(region.read_u64(0x18), Ok(0x1018));
        assert_eq!(backend::read_count(), 4);
    }
}
