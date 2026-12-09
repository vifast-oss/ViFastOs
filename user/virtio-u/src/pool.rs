// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-420g`** (`D2-275` §3) — [`DmaArena`]: cài [`vifast_virtio::dma::DmaPool`] trên **token**
//! [`vifast_user_abi::dma::DmaBuf`] (vùng DMA do runtime cấp).
//!
//! # Vì sao **không** viết lại bộ cấp phát
//!
//! `vifast_virtio::dma::DmaArena` (bump allocator, 0 `unsafe`, 0 dependency) đã là **một** nguồn
//! của quy tắc `off = align_up(cursor, align)`, `end ≤ capacity`, LIFO `free` — dùng lại
//! **nguyên** (`D2-110A`). Lớp này chỉ thêm thứ mà kernel không có:
//!
//! 1. **Chủ sở hữu token**: `DmaArena` **tiêu thụ** [`vifast_user_abi::dma::DmaBuf`] (không `Copy`) ⇒
//!    một vùng DMA ↔ một arena ↔ một driver (bất biến của `KT-420d` giữ nguyên ở tầng adapter).
//! 2. **PA/iova gốc** của vùng: `iova` mà `DmaRegion::map_from_cap` trả (`= PA` khi ảnh vắng
//!    IOMMU — `D2-275` Q5) là mốc để mọi `vifast_virtio::dma::DmaBuf.pa` do `alloc` sinh ra đúng
//!    địa chỉ thiết bị thấy.
//! 3. **Truy cập volatile qua API sẵn có** của token (`read_u8_at`/`read_u16_at`) — driver poll
//!    `used->idx` không bị compiler hoist; 0 `unsafe` ở crate này.
//! 4. **Bộ đếm lỗi** (`faults`): offset ngoài vùng ⇒ **không** đọc, trả `0`, tăng bộ đếm (cùng
//!    khuôn `mmio_faults` của [`crate::bus::BarWindow`]) để evidence W9 in `dma_faults=0`.
//!
//! # Vì sao arena phải ≥ một trang DMA
//!
//! Cả ba driver W9 xin **một trang 4 KiB** làm ring + request/status (`DmaPool::alloc(4096,
//! 4096)`), và `alloc` trả `None` nếu pool không đủ ⇒ arena nhỏ hơn 4 KiB luôn hỏng ở dòng đầu
//! của `init`. [`DmaArena::new`] từ chối sớm (`OpenError::ArenaTooSmall`) thay vì để driver chết
//! ở giữa chuỗi khởi tạo.
#![forbid(unsafe_code)]

use core::cell::Cell;

use vifast_user_abi::dma::DmaBuf as Token;
use vifast_virtio::dma::{DmaArena as Bump, DmaBuf as Slice, DmaPool, DMA_PAGE_BYTES};

use crate::open::OpenError;

/// **Vùng DMA** của một driver U-mode: bump allocator `vifast_virtio` + token sở hữu + PA gốc.
///
/// `DmaPool` là trait **duy nhất** mà `netdev`/`blkdev`/`gpudev`/`rndev` nhận (`D: DmaPool`) nên
/// driver W9 không cần biết token/volatile — chỉ cần `&mut DmaArena`.
#[derive(Debug)]
pub struct DmaArena {
    /// Token (không `Copy`) — chủ duy nhất của `[va, va + len)`: mọi lát ghi đi qua đây.
    buf: Token,
    /// Bộ cấp phát **thuần** của `vifast-virtio` (tái dùng nguyên trạng).
    inner: Bump,
    /// Địa chỉ **thiết bị** của byte đầu vùng (iova; `= pa` khi vắng IOMMU).
    base: u64,
    /// Số truy cập DMA **bị từ chối** (offset ngoài vùng).
    faults: Cell<u32>,
}

impl DmaArena {
    /// Arena trên token `buf`, dùng `buf.iova()` làm địa chỉ thiết bị gốc.
    ///
    /// `DmaBuf::new(region, 0, bytes, iova)` do driver dựng từ `(region, pa)` của
    /// [`vifast_user_abi::dma::DmaRegion::map_from_cap`]; khi ảnh vắng IOMMU thì `iova = pa` (`D2-275`
    /// Q5) nên `base_pa()` của arena **chính là** PA mà thiết bị DMA tới.
    ///
    /// `Err` ⇔ token rỗng (không thể qua `DmaBuf::new`), `base == 0` (0 là "chưa cấp", không thể
    /// là địa chỉ thiết bị hợp lệ), hoặc vùng nhỏ hơn một trang DMA.
    pub fn new(buf: Token) -> Result<Self, OpenError> {
        let base = buf.iova();
        Self::with_base(buf, base)
    }

    /// Như [`Self::new`] nhưng **chỉ định** địa chỉ thiết bị gốc (IOMMU: iova ≠ pa).
    pub fn with_base(buf: Token, base: u64) -> Result<Self, OpenError> {
        if buf.is_empty() {
            return Err(OpenError::ArenaEmpty);
        }
        if base == 0 {
            return Err(OpenError::ArenaBaseZero);
        }
        if buf.len() < DMA_PAGE_BYTES {
            return Err(OpenError::ArenaTooSmall);
        }
        let capacity = buf.len();
        Ok(Self {
            buf,
            inner: Bump::new(capacity),
            base,
            faults: Cell::new(0),
        })
    }

    /// Địa chỉ **thiết bị** của byte đầu arena (iova; `= pa` khi vắng IOMMU).
    pub const fn base(&self) -> u64 {
        self.base
    }

    /// Cỡ arena (byte).
    pub const fn len(&self) -> usize {
        self.buf.len()
    }

    /// Arena rỗng? Luôn `false` (`new` từ chối vùng rỗng).
    pub const fn is_empty(&self) -> bool {
        self.buf.len() == 0
    }

    /// VA (user) của byte đầu arena — chỉ để in evidence, **không** phải cửa truy cập.
    pub const fn va(&self) -> usize {
        self.buf.va()
    }

    /// Số byte đã cấp (dùng cho evidence `arena_used=…`).
    pub const fn used(&self) -> usize {
        self.inner.used()
    }

    /// **`KT-456`** — xoá toàn bộ cấp phát của bump allocator (giữ token + `base` IOVA).
    ///
    /// Dùng cho **init lại** driver sau ca âm bảo vệ DMA: `Blk::init` xin lại đúng trang 4 KiB
    /// (offset 0) trên **cùng** vùng IOVA đã map lại — queue sạch, không để `avail`/`used` lệch
    /// vì request dang dở. Không đụng token/VA/mapping nào.
    pub fn reset(&mut self) {
        self.inner.reset();
    }

    /// Tổng số truy cập DMA bị từ chối từ lúc dựng — **phải bằng 0** trong evidence W9.
    pub fn faults(&self) -> u32 {
        self.faults.get()
    }

    /// Đọc và **xoá** bộ đếm (evidence in một lần — `D2-102`).
    pub fn take_faults(&self) -> u32 {
        let faults = self.faults.get();
        self.faults.set(0);
        faults
    }

    /// Ghi nhận **một** truy cập bị từ chối (bão hoà để bộ đếm không tràn).
    fn fault(&self) {
        self.faults.set(self.faults.get().saturating_add(1));
    }

    /// `[off, off + len)` có nằm trong arena? Tràn số ⇒ `false` (fail-closed).
    fn range_ok(&self, off: usize, len: usize) -> bool {
        off.checked_add(len)
            .is_some_and(|end| end <= self.buf.len())
    }
}

impl DmaPool for DmaArena {
    fn base_pa(&self) -> u64 {
        self.base
    }

    fn capacity(&self) -> usize {
        self.buf.len()
    }

    /// Toàn bộ arena dưới dạng lát ghi được — **chủ duy nhất** là token đã bị tiêu thụ.
    fn bytes(&mut self) -> &mut [u8] {
        self.buf.as_mut_slice()
    }

    /// Cấp `len` byte căn `align` (luỹ thừa 2) — **nguyên** `vifast_virtio::dma::DmaArena::alloc`
    /// trên `base` của arena; `None` ⇔ hết chỗ/tham số sai (fail-closed, driver đổi thành lỗi
    /// `dma_align`/`dma` của mình).
    fn alloc(&mut self, len: usize, align: usize) -> Option<Slice> {
        self.inner.alloc(self.base, len, align)
    }

    fn free(&mut self, buf: Slice) -> bool {
        self.inner.free(buf)
    }

    /// Hàng rào **SeqCst** + (tương lai) bảo trì cache của token (`HW1` aarch64 — nợ đã ghi ở
    /// `vifast_user_abi::dma`). Offset ngoài arena ⇒ **không** gọi xuống, tăng `faults`.
    fn sync_for_device(&mut self, off: usize, len: usize) {
        if !self.range_ok(off, len) {
            self.fault();
            return;
        }
        self.buf.sync_for_device();
    }

    /// Như [`Self::sync_for_device`] cho chiều thiết bị → CPU.
    fn sync_for_cpu(&mut self, off: usize, len: usize) {
        if !self.range_ok(off, len) {
            self.fault();
            return;
        }
        self.buf.sync_for_cpu();
    }

    /// `used->idx` (poll) — **volatile** qua token, không bị compiler hoist; ngoài biên ⇒ `0` +
    /// `faults` (fail-closed **có đếm**, không panic).
    fn read_u16(&self, off: usize) -> u16 {
        match self.buf.read_u16_at(off) {
            Some(value) => value,
            None => {
                self.fault();
                0
            }
        }
    }

    /// Byte trạng thái do thiết bị ghi — volatile; ngoài biên ⇒ `0` + `faults`.
    fn read_u8(&self, off: usize) -> u8 {
        match self.buf.read_u8_at(off) {
            Some(value) => value,
            None => {
                self.fault();
                0
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::DmaArena;
    use vifast_user_abi::dma::{DmaBuf as Token, DmaRegion};
    use vifast_user_abi::page::Frame;
    use vifast_virtio::dma::{DmaPool, DMA_PAGE_BYTES};

    /// Khung 4 KiB căn trang trên host (token test-only — đường sản phẩm là `map_from_cap`).
    #[repr(align(4096))]
    struct Page([u8; 4096]);

    /// Token 4 KiB trên bộ đệm host, iova = `pa` (vắng IOMMU).
    fn token(page: &mut Page, pa: u64) -> Token {
        let base = page.0.as_mut_ptr() as usize;
        let frame = Frame::new(base, 1).expect("khung 4 KiB căn trang");
        let region = DmaRegion::from_frame(&frame, base).expect("token host");
        match Token::new(region, 0, 4096, pa) {
            Ok(buf) => buf,
            Err(error) => panic!("cửa sổ DMA host phải hợp lệ: {error:?}"),
        }
    }

    #[test]
    fn arena_cap_phat_dung_pa_va_lat_ghi() {
        let mut page = Page([0u8; 4096]);
        let pa = 0x8000_0000u64;
        let mut arena = DmaArena::new(token(&mut page, pa)).expect("arena 4 KiB");
        assert_eq!(arena.base(), pa);
        assert_eq!(arena.capacity(), DMA_PAGE_BYTES);
        assert_eq!(arena.base_pa(), pa, "DmaPool::base_pa = iova gốc");
        assert_eq!(arena.len(), 4096);
        assert!(!arena.is_empty());
        // `alloc(4096, 4096)` như `Net::init`/`Blk::init` ⇒ đúng cỡ, `pa` căn trang.
        let buf = arena.alloc(4096, 4096).expect("cấp đủ một trang");
        assert_eq!(buf.off, 0);
        assert_eq!(buf.len, 4096);
        assert_eq!(buf.pa, pa);
        assert_eq!(arena.used(), 4096);
        // Hết chỗ ⇒ `None` (fail-closed, không cấp chồng).
        assert!(arena.alloc(1, 1).is_none());
        // Lát ghi của pool nhìn thấy cùng bộ nhớ với token.
        let bytes = arena.bytes();
        bytes[0] = 0x11;
        bytes[4095] = 0x22;
        assert_eq!(arena.read_u8(0), 0x11);
        assert_eq!(arena.read_u8(4095), 0x22);
        // Trả vùng đỉnh (LIFO) rồi cấp lại được.
        assert!(arena.free(buf));
        assert!(arena.alloc(4096, 4096).is_some());
    }

    #[test]
    fn arena_volatile_va_sync_bien() {
        let mut page = Page([0u8; 4096]);
        let mut arena = DmaArena::new(token(&mut page, 0x9000_0000)).expect("arena 4 KiB");
        let _ring = arena.alloc(4096, 4096).expect("một trang");
        // Volatile round-trip (compiler không khử) — đúng API token mà `netdev`/`blkdev` dùng.
        assert_eq!(arena.read_u16(0), 0);
        arena.bytes()[0..2].copy_from_slice(&0x1234u16.to_le_bytes());
        assert_eq!(arena.read_u16(0), 0x1234);
        arena.bytes()[3] = 0x7F;
        assert_eq!(arena.read_u8(3), 0x7F);
        // `sync_for_*` trong biên: hàng rào, không đổi byte, **0** fault.
        arena.sync_for_device(0, 4096);
        arena.sync_for_cpu(0, 4096);
        arena.sync_for_device(4095, 1);
        assert_eq!(arena.faults(), 0);
        assert_eq!(arena.read_u8(3), 0x7F, "sync không được đổi dữ liệu");
        // Ngoài biên ⇒ fail-closed **có đếm**, trả 0, không panic.
        assert_eq!(arena.read_u16(4096), 0);
        assert_eq!(arena.read_u8(4096), 0);
        assert_eq!(arena.read_u16(4095), 0, "u16 vắt qua cuối arena");
        // Dải **rỗng** ngay sau byte cuối là hợp lệ (`end == len`); dải rỗng **vượt** mốc cuối
        // thì không ⇒ vẫn fail-closed.
        arena.sync_for_device(4096, 0);
        assert_eq!(arena.faults(), 3, "dải rỗng tại `end` không phải lỗi");
        arena.sync_for_cpu(4097, 0);
        arena.sync_for_cpu(4090, 8);
        assert_eq!(arena.faults(), 5, "5 truy cập bị từ chối, mỗi lần 1 fault");
        assert_eq!(arena.take_faults(), 5);
        assert_eq!(arena.faults(), 0, "take_faults xoá bộ đếm");
    }

    #[test]
    fn arena_tu_choi_vung_qua_nho_hoac_base_0() {
        // Vùng 1 trang là sàn; token 4 KiB đã là sàn nên ca "quá nhỏ" kiểm qua base 0 và vùng
        // rỗng (không dựng được token rỗng: `DmaBuf::new` đã từ chối) — chốt hợp đồng `OpenError`.
        let mut page = Page([0u8; 4096]);
        assert_eq!(
            DmaArena::new(token(&mut page, 0)).err().map(|e| e as u8),
            Some(crate::OpenError::ArenaBaseZero as u8)
        );
        let mut page = Page([0u8; 4096]);
        let arena = DmaArena::with_base(token(&mut page, 0x8000_0000), 0x1_0000);
        assert!(arena.is_ok());
        assert_eq!(arena.map(|a| a.base()), Ok(0x1_0000));
    }
}
