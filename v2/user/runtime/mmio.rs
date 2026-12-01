// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-420d** (`D2-269` Q1, `D2-272`) — `MmioRegion`: **cửa sổ MMIO an toàn** cho driver U-mode.
//!
//! # Vì sao có tệp này (và vì sao nó `#![forbid(unsafe_code)]`)
//!
//! Driver W9 (`netsrv`/`blksrv`/`gpusrv`/`nvmesrv`) **bắt buộc** giữ `#![forbid(unsafe_code)]`
//! (D2-269 mục 3, `D2-17`): mọi truy cập MMIO/DMA phải đi qua `v2/user/runtime/` — crate **đã**
//! nằm trong allowlist `unsafe` — và `vifast-rt` tái xuất. Tệp này giữ **toàn bộ chính sách**
//! (biên, tràn số, căn lề, cửa sổ) mà **không** một dòng `unsafe` nào: phần truy cập volatile nằm
//! ở [`crate::dma::VolatileBus`] — **nơi duy nhất** của crate được phép `unsafe` (`D2-269` Q1).
//! Nhờ vậy:
//!
//! * driver chỉ cầm `MmioRegion<VolatileBus>` (giá trị **an toàn**, không con trỏ thô);
//! * phần nguy hiểm (đọc/ghi volatile, `core::slice::from_raw_parts`) bị **khoá một chỗ**, kiểm
//!   bằng `llvm-objdump` theo `D2-101`;
//! * toàn bộ ca kiểm của tệp này chạy trên host **không cần** quyền đặc biệt, không cần QEMU —
//!   dùng một [`MmioAccess`] giả ghi lại đúng VA đã truy cập.
//!
//! # Hợp đồng
//!
//! * [`MmioRegion::new`] từ chối **trước** khi tạo: cửa sổ rỗng (`len == 0`), địa chỉ `0` (giá
//!   trị dành riêng "chưa map"), `base + len` tràn `usize`, hoặc `base` không căn [`MMIO_ALIGN`].
//!   Hai mã lỗi đúng ngữ nghĩa ABI: [`MmioError::InvalidArgument`] và [`MmioError::Alignment`].
//! * Mọi `read_*`/`write_*` chỉ chạm `[base, base + len)`: `offset + size` tràn hoặc vượt `len`
//!   ⇒ `InvalidArgument`; địa chỉ tuyệt đối không căn **tự nhiên** của kiểu (`u16` → 2, `u32` →
//!   4, `u64` → 8) ⇒ `Alignment`. Truy cập bị từ chối **không** gọi xuống [`MmioAccess`].
//! * `None`/`Err` **không** đổi trạng thái vùng: `MmioRegion` là bất biến sau khi tạo.
//!
//! # Vì sao cửa sổ phải căn [`MMIO_ALIGN`] (4) chứ không phải 8
//!
//! BAR PCI map theo trang (4 KiB) nên thực tế luôn căn hơn 8; nhưng một số khối con (MSI-X
//! table/PBA) có thể chỉ căn 4. Chọn 4 là **sàn** kiểm được, còn truy cập `u64` vẫn đòi căn 8
//! **tại thời điểm truy cập** — đúng nơi kiến trúc có thể sinh lỗi (RISC-V/aarch64 không cho
//! truy cập MMIO lệch căn).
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

/// Truy cập **volatile** cấp thấp của một cửa sổ MMIO (địa chỉ tuyệt đối, đã kiểm bởi
/// [`MmioRegion`]).
///
/// Tách thành trait để [`MmioRegion`] **0 `unsafe`**: bản thật là
/// [`crate::dma::VolatileBus`] (nơi duy nhất được `unsafe` theo `D2-269` Q1); bản giả trong test
/// chỉ ghi lại VA/value — nhờ vậy ca âm chứng minh được "truy cập bị từ chối **không** chạm
/// thiết bị", điều mà một con trỏ thô không kiểm được trên host.
///
/// Mọi phương thức nhận **địa chỉ tuyệt đối** (`base + offset`) do [`MmioRegion`] tính sau khi
/// kiểm biên/căn lề. Ghi dùng `&self`: quyền ghi là thuộc tính của **vùng**, không của borrow
/// (MMIO là tác dụng phụ, không phải bộ nhớ Rust).
pub trait MmioAccess {
    /// Đọc volatile 8 bit.
    fn read_u8(&self, va: usize) -> u8;
    /// Đọc volatile 16 bit (đòi căn 2 — [`MmioRegion`] đã kiểm).
    fn read_u16(&self, va: usize) -> u16;
    /// Đọc volatile 32 bit (đòi căn 4).
    fn read_u32(&self, va: usize) -> u32;
    /// Đọc volatile 64 bit (đòi căn 8).
    fn read_u64(&self, va: usize) -> u64;
    /// Ghi volatile 8 bit.
    fn write_u8(&self, va: usize, value: u8);
    /// Ghi volatile 16 bit (đòi căn 2).
    fn write_u16(&self, va: usize, value: u16);
    /// Ghi volatile 32 bit (đòi căn 4).
    fn write_u32(&self, va: usize, value: u32);
    /// Ghi volatile 64 bit (đòi căn 8).
    fn write_u64(&self, va: usize, value: u64);
}

/// **Cửa sổ MMIO** `[base, base + len)` — mọi truy cập đi qua [`MmioAccess`] **sau** khi kiểm
/// biên + căn lề; không thể tạo cửa sổ sai (xem [`MmioRegion::new`]).
///
/// `A` là backend truy cập (thật: [`crate::dma::VolatileBus`]; test: bản giả trong `mod tests`).
/// Không có constructor "bỏ kiểm": trường private ⇒ giá trị `MmioRegion` chỉ đến từ [`Self::new`].
#[derive(Debug)]
pub struct MmioRegion<A> {
    base: usize,
    len: usize,
    access: A,
}

impl<A: MmioAccess> MmioRegion<A> {
    /// Cửa sổ `[base, base + len)` với backend `access`; `Err` **trước** khi có giá trị.
    ///
    /// Từ chối khi: `len == 0` (cửa sổ rỗng không có ngữ nghĩa), `base == 0` (giá trị dành riêng
    /// "chưa map" của loader), `len > isize::MAX` hoặc `base + len` tràn `usize` (con trỏ không
    /// hợp lệ) ⇒ [`MmioError::InvalidArgument`]; `base` không chia hết [`MMIO_ALIGN`] ⇒
    /// [`MmioError::Alignment`].
    pub fn new(base: usize, len: usize, access: A) -> Result<Self, MmioError> {
        if len == 0 || base == 0 || len > isize::MAX as usize {
            return Err(MmioError::InvalidArgument);
        }
        if !base.is_multiple_of(MMIO_ALIGN) {
            return Err(MmioError::Alignment);
        }
        if base.checked_add(len).is_none() {
            return Err(MmioError::InvalidArgument);
        }
        Ok(Self { base, len, access })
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

    /// Backend truy cập (để test/kiểm tra; driver không cần).
    pub const fn access(&self) -> &A {
        &self.access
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
        if va % size != 0 {
            return Err(MmioError::Alignment);
        }
        Ok(va)
    }

    /// Đọc 8 bit tại `offset` (0 ≤ offset < [`Self::len`]).
    pub fn read_u8(&self, offset: usize) -> Result<u8, MmioError> {
        Ok(self.access.read_u8(self.checked_va(offset, 1)?))
    }

    /// Đọc 16 bit tại `offset` (căn 2).
    pub fn read_u16(&self, offset: usize) -> Result<u16, MmioError> {
        Ok(self.access.read_u16(self.checked_va(offset, 2)?))
    }

    /// Đọc 32 bit tại `offset` (căn 4).
    pub fn read_u32(&self, offset: usize) -> Result<u32, MmioError> {
        Ok(self.access.read_u32(self.checked_va(offset, 4)?))
    }

    /// Đọc 64 bit tại `offset` (căn 8).
    pub fn read_u64(&self, offset: usize) -> Result<u64, MmioError> {
        Ok(self.access.read_u64(self.checked_va(offset, 8)?))
    }

    /// Ghi 8 bit tại `offset`.
    pub fn write_u8(&self, offset: usize, value: u8) -> Result<(), MmioError> {
        let va = self.checked_va(offset, 1)?;
        self.access.write_u8(va, value);
        Ok(())
    }

    /// Ghi 16 bit tại `offset` (căn 2).
    pub fn write_u16(&self, offset: usize, value: u16) -> Result<(), MmioError> {
        let va = self.checked_va(offset, 2)?;
        self.access.write_u16(va, value);
        Ok(())
    }

    /// Ghi 32 bit tại `offset` (căn 4).
    pub fn write_u32(&self, offset: usize, value: u32) -> Result<(), MmioError> {
        let va = self.checked_va(offset, 4)?;
        self.access.write_u32(va, value);
        Ok(())
    }

    /// Ghi 64 bit tại `offset` (căn 8).
    pub fn write_u64(&self, offset: usize, value: u64) -> Result<(), MmioError> {
        let va = self.checked_va(offset, 8)?;
        self.access.write_u64(va, value);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{MmioAccess, MmioError, MmioRegion, MMIO_ALIGN};
    use core::cell::Cell;

    /// Backend giả: **ghi lại** lần truy cập cuối + đếm số lần — đủ để chứng minh "bị từ chối
    /// thì không chạm thiết bị". Giá trị trả về là hàm của VA (tất định, không đọc bộ nhớ).
    struct Fake {
        reads: Cell<usize>,
        writes: Cell<usize>,
        last_va: Cell<usize>,
        last_value: Cell<u64>,
    }

    impl Fake {
        const fn new() -> Self {
            Self {
                reads: Cell::new(0),
                writes: Cell::new(0),
                last_va: Cell::new(0),
                last_value: Cell::new(0),
            }
        }
    }

    impl MmioAccess for Fake {
        fn read_u8(&self, va: usize) -> u8 {
            self.reads.set(self.reads.get() + 1);
            self.last_va.set(va);
            (va & 0xFF) as u8
        }

        fn read_u16(&self, va: usize) -> u16 {
            self.reads.set(self.reads.get() + 1);
            self.last_va.set(va);
            (va & 0xFFFF) as u16
        }

        fn read_u32(&self, va: usize) -> u32 {
            self.reads.set(self.reads.get() + 1);
            self.last_va.set(va);
            (va & 0xFFFF_FFFF) as u32
        }

        fn read_u64(&self, va: usize) -> u64 {
            self.reads.set(self.reads.get() + 1);
            self.last_va.set(va);
            va as u64
        }

        fn write_u8(&self, va: usize, value: u8) {
            self.writes.set(self.writes.get() + 1);
            self.last_va.set(va);
            self.last_value.set(u64::from(value));
        }

        fn write_u16(&self, va: usize, value: u16) {
            self.writes.set(self.writes.get() + 1);
            self.last_va.set(va);
            self.last_value.set(u64::from(value));
        }

        fn write_u32(&self, va: usize, value: u32) {
            self.writes.set(self.writes.get() + 1);
            self.last_va.set(va);
            self.last_value.set(u64::from(value));
        }

        fn write_u64(&self, va: usize, value: u64) {
            self.writes.set(self.writes.get() + 1);
            self.last_va.set(va);
            self.last_value.set(value);
        }
    }

    /// Cửa sổ hợp lệ: `[0x1000, 0x1100)`.
    fn window() -> MmioRegion<Fake> {
        match MmioRegion::new(0x1000, 0x100, Fake::new()) {
            Ok(region) => region,
            Err(error) => panic!("cửa sổ mẫu phải dựng được: {:?}", error),
        }
    }

    #[test]
    fn cua_so_hop_le_doc_ghi_dung_va_tuyet_doi() {
        let region = window();
        assert_eq!(region.base(), 0x1000);
        assert_eq!(region.len(), 0x100);
        assert_eq!(region.end(), 0x1100);
        assert!(!region.is_empty(), "cửa sổ 0x100 byte không rỗng");
        // offset 0 là biên dưới **hợp lệ** (ca dương của "0 và > len").
        let value = region.read_u32(0).expect("offset 0 phải đọc được");
        assert_eq!(value, 0x1000, "phải đọc ở VA tuyệt đối base + offset");
        assert_eq!(region.access().last_va.get(), 0x1000);
        // Byte cuối cửa sổ vẫn hợp lệ.
        assert!(region.read_u8(0xFF).is_ok(), "byte cuối phải đọc được");
        assert_eq!(region.access().last_va.get(), 0x10FF);
        // Ghi: giá trị + VA đến đúng backend.
        assert!(region.write_u16(0x10, 0xBEEF).is_ok());
        assert_eq!(region.access().writes.get(), 1);
        assert_eq!(region.access().last_va.get(), 0x1010);
        assert_eq!(region.access().last_value.get(), 0xBEEF);
    }

    #[test]
    fn cua_so_rong_hoac_dia_chi_0_bi_tu_choi() {
        assert_eq!(
            MmioRegion::new(0x1000, 0, Fake::new()).err(),
            Some(MmioError::InvalidArgument),
            "cửa sổ rỗng không có ngữ nghĩa"
        );
        assert_eq!(
            MmioRegion::new(0, 0x100, Fake::new()).err(),
            Some(MmioError::InvalidArgument),
            "VA 0 là giá trị dành riêng 'chưa map'"
        );
    }

    #[test]
    fn can_le_sai_bi_tu_choi() {
        // `base` lệch 2 byte so với sàn MMIO_ALIGN = 4.
        assert_eq!(
            MmioRegion::new(0x1002, 0x100, Fake::new()).err(),
            Some(MmioError::Alignment)
        );
        assert_eq!(MMIO_ALIGN, 4, "sàn căn lề là thanh ghi 32 bit");
        // Căn 8 vẫn hợp lệ (mạnh hơn sàn).
        assert!(MmioRegion::new(0x1008, 0x100, Fake::new()).is_ok());
    }

    #[test]
    fn tran_usize_khi_tao_bi_tu_choi() {
        assert_eq!(
            MmioRegion::new(0x1000, usize::MAX, Fake::new()).err(),
            Some(MmioError::InvalidArgument),
            "len > isize::MAX là con trỏ không hợp lệ"
        );
        assert_eq!(
            MmioRegion::new(usize::MAX - 0x7, 0x10, Fake::new()).err(),
            Some(MmioError::InvalidArgument),
            "base + len tràn usize phải bị từ chối"
        );
    }

    #[test]
    fn doc_vuot_bien_bi_tu_choi_va_khong_cham_backend() {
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
            region.access().reads.get(),
            0,
            "truy cập bị từ chối KHÔNG được chạm backend"
        );
        assert_eq!(region.access().writes.get(), 0);
    }

    #[test]
    fn can_le_tung_truy_cap_bi_tu_choi() {
        // Cửa sổ căn 4 (0x1004) nhưng `u64` tại offset 0 đòi căn 8 ⇒ 0x1004 % 8 != 0.
        let region = MmioRegion::new(0x1004, 0x100, Fake::new()).expect("căn 4 hợp lệ");
        assert_eq!(region.read_u64(0).err(), Some(MmioError::Alignment));
        // `u32` tại offset 2: 0x1006 % 4 != 0.
        assert_eq!(region.read_u32(2).err(), Some(MmioError::Alignment));
        // `u16` tại offset 1: 0x1005 % 2 != 0.
        assert_eq!(region.write_u16(1, 7).err(), Some(MmioError::Alignment));
        assert_eq!(
            region.access().reads.get(),
            0,
            "lệch căn KHÔNG được chạm backend"
        );
        assert_eq!(region.access().writes.get(), 0);
        // Cùng cửa sổ nhưng căn 8 đầy đủ ⇒ u64 hợp lệ.
        let aligned = MmioRegion::new(0x1008, 0x100, Fake::new()).expect("căn 8 hợp lệ");
        assert!(aligned.read_u64(0).is_ok(), "u64 căn 8 phải đọc được");
        assert!(
            aligned.write_u64(8, u64::MAX).is_ok(),
            "u64 căn 8 phải ghi được"
        );
        assert_eq!(aligned.access().last_value.get(), u64::MAX);
    }

    #[test]
    fn ghi_vuot_bien_va_lech_can_khong_doi_backend() {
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
        assert_eq!(region.access().writes.get(), 0);
    }

    #[test]
    fn moi_do_rong_doc_ghi_trong_bien_deu_hop_le() {
        // Mọi offset căn lề hợp lệ trong cửa sổ 0x40 phải đọc/ghi được (không chặn oan).
        let region = MmioRegion::new(0x2000, 0x40, Fake::new()).expect("cửa sổ hợp lệ");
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
    }

    #[test]
    fn access_tra_ve_backend_da_dung() {
        let region = window();
        assert_eq!(region.access().reads.get(), 0);
        assert!(region.read_u8(1).is_ok());
        assert_eq!(region.access().reads.get(), 1);
        assert_eq!(region.access().last_va.get(), 0x1001);
    }
}
