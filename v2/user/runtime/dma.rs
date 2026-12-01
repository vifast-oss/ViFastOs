// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-420d** (`D2-269` Q1, `D2-272`) — `DmaBuf` an toàn + **primitive volatile** của userland.
//!
//! # Mô hình mối đe dọa (threat model) — `KT-420d` F1
//!
//! Driver W9 (`netsrv`/`blksrv`/`gpusrv`/`nvmesrv`) là **tin cậy ở mức logic**, nhưng **bắt buộc**
//! `#![forbid(unsafe_code)]` (`D2-269` mục 3): chúng **không được phép** tạo UB bằng API **an
//! toàn**. Vì vậy mọi truy cập bộ nhớ thô của userland đi qua **đúng hai** cửa đã kiểm:
//! [`crate::mmio::MmioRegion`] (cửa sổ MMIO) và [`DmaBuf`] (vùng DMA) — cả hai **không** nhận
//! `va` thô từ driver.
//!
//! # `D2-269` Q1 — 4 rào chắn của `DmaBuf` (bản F1 đã vá)
//!
//! 1. **Token duy nhất:** [`DmaBuf::new`] nhận [`DmaRegion`] — handle **chỉ runtime phát hành**
//!    (`from_mapped` là `pub(crate)`, trường private, **không `Copy`/`Clone`**). Driver **không**
//!    thể dựng `DmaRegion` từ VA bất kỳ, nên không thể tạo `&mut [u8]` ngoài vùng runtime đã map.
//!    (Bản F1 bị review bắt: constructor an toàn nhận `va` thô + `DmaBuf` nhận `va` thô ⇒ driver
//!    `forbid(unsafe)` vẫn tạo được lát ghi trên VA tuỳ ý.)
//! 2. **Biên + tràn số:** token kiểm `va != 0`, `bytes > 0`, `va + bytes` không tràn ngay khi
//!    phát hành; [`DmaBuf::new`] kiểm `len > 0`, `offset + len ≤ bytes` ([`DmaError::Bounds`]),
//!    `va + offset` và `iova + len` không tràn ([`DmaError::Overflow`]) — **trước** mọi `unsafe`.
//! 3. **`// SAFETY:`** mỗi lời gọi `unsafe` (lát cắt, volatile) có khối `SAFETY` giải thích vì sao
//!    hợp lệ **theo bất biến đã kiểm ở constructor**.
//! 4. **Bằng chứng máy:** `llvm-objdump` trên ELF `vifast-rt` mẫu phải có **0 lệnh đặc quyền**
//!    (`D2-101`; script `v2/user/rt/tests/objdump-no-privileged.sh`, kết quả ghi trong báo cáo).
//!
//! `DmaBuf` **KHÔNG `Copy`, KHÔNG `Clone`** (điều kiện (ii) `D2-269` Q1): một vùng DMA là quyền
//! sở hữu **duy nhất** trên `[va, va + len)`; bản F1 cho phép nhân bản ⇒ hai `&mut [u8]` trên cùng
//! byte = UB. Giờ token bị **tiêu thụ** khi dựng và không thể sao chép.
//!
//! # Vì sao backend volatile nằm trong API **private** (`pub(crate)`)
//!
//! `volatile_read_*`/`volatile_write_*` là các hàm **an toàn** (unsafe bên trong) trên **địa chỉ
//! tuyệt đối**; nếu chúng `pub`, driver `forbid(unsafe)` gọi được `volatile_read_u64(va_bất_kỳ)`
//! — bỏ qua toàn bộ kiểm biên/căn lề = lỗ F1. Chúng vì thế chỉ `pub(crate)` và **chỉ**
//! [`crate::mmio::MmioRegion`] gọi (sau khi đã kiểm). `mmio.rs` vẫn `#![forbid(unsafe_code)]`.
//!
//! # `sync_for_device` / `sync_for_cpu`
//!
//! Hai hook bắt buộc của `D2-239(1)` (giữ hợp đồng `vifast-virtio::dma::DmaPool`): bàn giao vùng
//! cho thiết bị / nhận lại. Bản userland dùng **hàng rào `SeqCst`** (`core::sync::atomic::fence`)
//! — RISC-V `fence iorw, iorw`, aarch64 `dmb ish`, x86_64 `mfence`; **không** lệnh nào đặc quyền.
//!
//! **Nợ `HW1` (cache non-coherent aarch64):** `dc civac`/`dc ivac` là lệnh **đặc quyền ở U-mode**
//! và ABI hiện tại không có syscall cache-op ⇒ bản này **chưa** làm maintenance cache; trên `a64`
//! có cache không nhất quán với DMA, driver W9 phải coi `sync_for_*` là hàng rào **chưa đủ** cho
//! tới khi `HW1` mở đường (syscall cache-op hoặc map non-cacheable qua `MAIR`). Ghi nợ đúng chỗ
//! thay vì `#[cfg(target_arch)]` — `AGENTS.md` §4.8 **cấm** thêm `cfg(target_arch)` vào runtime.
use core::sync::atomic::{self, Ordering};

/// Lỗi dựng [`DmaBuf`] — tách đúng rào chắn để test âm chỉ đích danh cái bị vi phạm.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DmaError {
    /// Tham số vô nghĩa: `len == 0`, hoặc `offset`/`len` vượt `isize::MAX`.
    InvalidArgument,
    /// Cửa sổ `[offset, offset + len)` vượt quá vùng đã cấp (`bytes` của [`DmaRegion`]).
    Bounds,
    /// `offset + len`, `va + offset` hoặc `iova + len` tràn `usize`/`u64`.
    Overflow,
}

/// Handle **duy nhất** cho một vùng nhớ **đã map** mà runtime bảo chứng (hôm nay: vùng của
/// `page::Frame`/arena; `KT-420e` sẽ phát hành từ cap `Frame` sau `Frame.GetAddress`).
///
/// * Trường private, constructor `pub(crate)` ⇒ ngoài crate **không** dựng được từ VA thô.
/// * **Không `Copy`/`Clone`** ⇒ mỗi handle chỉ cấp được **một** [`DmaBuf`] (token bị tiêu thụ).
/// * Chỉ runtime (cùng crate) phát hành; W9 sẽ nhận handle qua API runtime ở `KT-420e`.
#[derive(Debug, PartialEq, Eq)]
pub struct DmaRegion {
    va: usize,
    bytes: usize,
}

impl DmaRegion {
    /// Phát hành handle cho vùng `[va, va + bytes)` **đã map**; `None` ⇔ tham số không hợp lệ.
    ///
    /// `pub(crate)` là **rào chắn 1**: chỉ mã runtime (đã biết mình map gì) gọi được. Kiểm ngay
    /// tại đây `va != 0`, `bytes > 0`, `bytes ≤ isize::MAX`, `va + bytes` không tràn — để mọi
    /// `DmaBuf` dựng từ handle đều có vùng hợp lệ.
    ///
    /// **`cfg(test)` hiện tại:** production chưa có driver DMA nào (W9 mở ở `KT-421`) nên *đường
    /// phát hành công khai* (từ cap `Frame` sau `Frame.GetAddress`, `KT-420e`) chưa tồn tại —
    /// giai đoạn này chỉ test host mint token. Khi `KT-420e` cắm cap thật, mint chuyển sang
    /// `pub` **an toàn** (chỉ nhận `Frame` do runtime map, không nhận VA thô) và `cfg(test)` này
    /// biến mất; `DmaBuf::new`/kích thước token/`DmaBuf` **không đổi**.
    #[cfg(test)]
    pub(crate) const fn from_mapped(va: usize, bytes: usize) -> Option<Self> {
        if va == 0 || bytes == 0 || bytes > isize::MAX as usize {
            return None;
        }
        if va.checked_add(bytes).is_none() {
            return None;
        }
        Some(Self { va, bytes })
    }

    /// Địa chỉ user của byte đầu vùng.
    pub const fn va(&self) -> usize {
        self.va
    }

    /// Cỡ vùng đã map (byte).
    pub const fn bytes(&self) -> usize {
        self.bytes
    }
}

/// **Vùng DMA** `[va, va + len)` mà thiết bị thấy ở `iova`, cắt ra từ một [`DmaRegion`] đã cấp.
///
/// * `va` — địa chỉ **user** (chương trình đọc/ghi).
/// * `len` — cửa sổ đang dùng (≤ `cap`); `cap` là cỡ vùng đã map.
/// * `iova` — địa chỉ **phía thiết bị** (IOVA do `IOSpace.Attach` cấp ở W9; tệp này **không** map
///   DMA, **không** đụng IOMMU — đúng ranh giới `KT-419b`).
///
/// Không `Copy`/`Clone`; trường private; chỉ dựng qua [`DmaBuf::new`] **tiêu thụ** token.
#[derive(Debug, PartialEq, Eq)]
pub struct DmaBuf {
    va: usize,
    len: usize,
    iova: u64,
    cap: usize,
}

impl DmaBuf {
    /// Cắt cửa sổ `[offset, offset + len)` từ `region` (token **bị tiêu thụ**, kể cả khi `Err`).
    ///
    /// Rào chắn 2: `len > 0`, `len/offset ≤ isize::MAX`; `offset + len` không tràn và `≤` cỡ vùng
    /// ([`DmaError::Bounds`]); `va + offset` và `iova + len` không tràn ([`DmaError::Overflow`]).
    /// `Err` không tạo `DmaBuf`; token đã mất là **fail-closed** (không thử lại trên vùng mơ hồ).
    pub fn new(region: DmaRegion, offset: usize, len: usize, iova: u64) -> Result<Self, DmaError> {
        if len == 0 || len > isize::MAX as usize || offset > isize::MAX as usize {
            return Err(DmaError::InvalidArgument);
        }
        let end = offset.checked_add(len).ok_or(DmaError::Overflow)?;
        if end > region.bytes {
            return Err(DmaError::Bounds);
        }
        let va = region.va.checked_add(offset).ok_or(DmaError::Overflow)?;
        if iova.checked_add(len as u64).is_none() {
            return Err(DmaError::Overflow);
        }
        Ok(Self {
            va,
            len,
            iova,
            cap: region.bytes,
        })
    }

    /// Địa chỉ user của byte đầu vùng.
    pub const fn va(&self) -> usize {
        self.va
    }

    /// IOVA phía thiết bị của byte đầu vùng.
    pub const fn iova(&self) -> u64 {
        self.iova
    }

    /// Cỡ cửa sổ đang dùng (byte) — luôn `> 0`.
    pub const fn len(&self) -> usize {
        self.len
    }

    /// Vùng rỗng? Luôn `false` (constructor từ chối `len == 0`).
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Cỡ vùng đã map mà cửa sổ cắt ra (≥ [`Self::len`]).
    pub const fn cap(&self) -> usize {
        self.cap
    }

    /// VA ngay sau byte cuối — không tràn (đã kiểm ở constructor).
    pub const fn end_va(&self) -> usize {
        self.va + self.len
    }

    /// Lát cắt **chỉ đọc** trên vùng DMA.
    ///
    /// # Safety (nội bộ — đã bảo đảm bằng token + constructor)
    ///
    /// `va` đến từ `DmaRegion` do runtime phát hành cho vùng **đã map**; `len > 0`,
    /// `len ≤ isize::MAX`, `va + len` không tràn (kiểm ở `DmaRegion::from_mapped` + `DmaBuf::new`).
    /// Token **không Copy** bị tiêu thụ ⇒ đây là chủ duy nhất của vùng do handle cấp. Thời gian
    /// sống `&self` chặn `as_mut_slice` chạy song song trên cùng `DmaBuf`.
    pub fn as_slice(&self) -> &[u8] {
        // SAFETY: `va != 0`, `len > 0`, `len <= isize::MAX`, `va + len` không tràn — bốn bất biến
        // được kiểm ở `DmaRegion::from_mapped`/`DmaBuf::new`; trường private nên không giá trị
        // nào khác đi tới đây. `u8` căn 1 nên mọi `va` hợp lệ; token không Copy bảo đảm một chủ.
        unsafe { core::slice::from_raw_parts(self.va as *const u8, self.len) }
    }

    /// Lát cắt **ghi được** trên vùng DMA.
    ///
    /// # Safety (nội bộ — đã bảo đảm bằng token + `&mut self`)
    ///
    /// Như [`Self::as_slice`], cộng thêm: `&mut self` (và `DmaBuf` **không `Copy`/`Clone`**) bảo
    /// đảm không có `&`/`&mut` Rust nào khác tới `[va, va + len)` **từ phía chương trình** trong
    /// thời gian lát cắt sống. Thiết bị vẫn ghi bất đồng bộ — đó là lý do có [`Self::sync_for_cpu`]
    /// và là ranh giới trách nhiệm của driver (một `&mut` chỉ tồn tại giữa hai lần `sync_*`).
    pub fn as_mut_slice(&mut self) -> &mut [u8] {
        // SAFETY: như `as_slice`; `from_raw_parts_mut` đòi quyền ghi **duy nhất** — `&mut self`
        // trên `DmaBuf` không Copy/Clone là chủ duy nhất của vùng do token khẳng định,
        // và `len <= isize::MAX`.
        unsafe { core::slice::from_raw_parts_mut(self.va as *mut u8, self.len) }
    }

    /// Bàn giao `[va, va + len)` cho thiết bị: hàng rào **SeqCst** chặn mọi truy cập bộ nhớ của
    /// chương trình bị xếp lại sau thời điểm này (spec virtio §2.7.13).
    ///
    /// Trên aarch64 **chưa** có `dc civac` (nợ `HW1`, xem đầu tệp).
    pub fn sync_for_device(&self) {
        atomic::fence(Ordering::SeqCst);
    }

    /// Nhận lại `[va, va + len)` từ thiết bị: hàng rào **SeqCst** chặn truy cập bộ nhớ bị xếp
    /// lại **trước** khi driver đọc kết quả thiết bị đã ghi.
    ///
    /// Trên aarch64 **chưa** có `dc ivac` (nợ `HW1`, xem đầu tệp).
    pub fn sync_for_cpu(&self) {
        atomic::fence(Ordering::SeqCst);
    }
}

// ---------------------------------------------------------------------------------------------
// Primitive volatile — **không** thuộc API công khai (`pub(crate)`), chỉ `mmio::MmioRegion` gọi.
// Nếu để `pub`, driver `forbid(unsafe_code)` gọi được trên VA bất kỳ ⇒ bỏ qua mọi kiểm (F1).
// ---------------------------------------------------------------------------------------------

/// Đọc **volatile** 8 bit tại `va` (địa chỉ user **đã kiểm** bởi caller trong crate).
pub(crate) fn volatile_read_u8(va: usize) -> u8 {
    // SAFETY: `D2-101` cho phép volatile trên địa chỉ user; caller duy nhất (`MmioRegion`) đã
    // kiểm biên + căn lề; test host dùng mảng cục bộ đã map.
    unsafe { core::ptr::read_volatile(va as *const u8) }
}

/// Đọc **volatile** 16 bit tại `va` (căn 2).
pub(crate) fn volatile_read_u16(va: usize) -> u16 {
    // SAFETY: như `volatile_read_u8`; `MmioRegion` đã kiểm căn 2.
    unsafe { core::ptr::read_volatile(va as *const u16) }
}

/// Đọc **volatile** 32 bit tại `va` (căn 4).
pub(crate) fn volatile_read_u32(va: usize) -> u32 {
    // SAFETY: như `volatile_read_u8`; `MmioRegion` đã kiểm căn 4.
    unsafe { core::ptr::read_volatile(va as *const u32) }
}

/// Đọc **volatile** 64 bit tại `va` (căn 8).
pub(crate) fn volatile_read_u64(va: usize) -> u64 {
    // SAFETY: như `volatile_read_u8`; `MmioRegion` đã kiểm căn 8.
    unsafe { core::ptr::read_volatile(va as *const u64) }
}

/// Ghi **volatile** 8 bit tại `va` (địa chỉ user **đã kiểm** bởi caller trong crate).
pub(crate) fn volatile_write_u8(va: usize, value: u8) {
    // SAFETY: như `volatile_read_u8`; caller duy nhất (`MmioRegion`) đã kiểm biên + căn lề.
    unsafe { core::ptr::write_volatile(va as *mut u8, value) }
}

/// Ghi **volatile** 16 bit tại `va` (căn 2).
pub(crate) fn volatile_write_u16(va: usize, value: u16) {
    // SAFETY: như `volatile_write_u8`; `MmioRegion` đã kiểm căn 2.
    unsafe { core::ptr::write_volatile(va as *mut u16, value) }
}

/// Ghi **volatile** 32 bit tại `va` (căn 4).
pub(crate) fn volatile_write_u32(va: usize, value: u32) {
    // SAFETY: như `volatile_write_u8`; `MmioRegion` đã kiểm căn 4.
    unsafe { core::ptr::write_volatile(va as *mut u32, value) }
}

/// Ghi **volatile** 64 bit tại `va` (căn 8).
pub(crate) fn volatile_write_u64(va: usize, value: u64) {
    // SAFETY: như `volatile_write_u8`; `MmioRegion` đã kiểm căn 8.
    unsafe { core::ptr::write_volatile(va as *mut u64, value) }
}

#[cfg(test)]
mod tests {
    use super::{
        volatile_read_u16, volatile_read_u32, volatile_read_u64, volatile_read_u8,
        volatile_write_u16, volatile_write_u32, volatile_write_u64, volatile_write_u8, DmaBuf,
        DmaError, DmaRegion,
    };

    /// Phát hành token cho mảng cục bộ `mem` (giống runtime phát hành cho vùng đã map).
    fn region(mem: &mut [u8]) -> DmaRegion {
        let va = mem.as_mut_ptr() as usize;
        match DmaRegion::from_mapped(va, mem.len()) {
            Some(region) => region,
            None => panic!("vùng cục bộ phải là token hợp lệ"),
        }
    }

    #[test]
    fn vung_dma_tu_token_roundtrip_qua_lat_cat() {
        let mut mem = [0u8; 64];
        let region = region(&mut mem);
        let base = region.va();
        assert_eq!(region.bytes(), 64);
        let mut buf = DmaBuf::new(region, 8, 16, 0x1000).expect("cửa sổ hợp lệ");
        assert_eq!(buf.va(), base + 8);
        assert_eq!(buf.len(), 16);
        assert_eq!(buf.cap(), 64);
        assert_eq!(buf.iova(), 0x1000);
        assert_eq!(buf.end_va(), base + 24);
        assert!(!buf.is_empty());
        {
            let slice = buf.as_mut_slice();
            assert_eq!(slice.len(), 16);
            slice[0] = 0xA5;
            slice[15] = 0x5A;
            assert_eq!(
                &slice[..],
                &[0xA5, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x5A]
            );
        }
        // Chỉ đọc sau khi borrow `&mut` kết thúc — thấy đúng byte đã ghi.
        assert_eq!(buf.as_slice()[0], 0xA5);
        assert_eq!(buf.as_slice()[15], 0x5A);
    }

    #[test]
    fn token_tu_choi_vung_khong_hop_le() {
        assert!(
            DmaRegion::from_mapped(0, 64).is_none(),
            "VA 0 là 'chưa map'"
        );
        assert!(
            DmaRegion::from_mapped(0x1000, 0).is_none(),
            "vùng 0 byte vô nghĩa"
        );
        assert!(
            DmaRegion::from_mapped(0x1000, usize::MAX).is_none(),
            "bytes > isize::MAX"
        );
        assert!(
            DmaRegion::from_mapped(usize::MAX - 3, 8).is_none(),
            "va + bytes tràn usize"
        );
        // Biên trên hợp lệ: `va + bytes` đúng `usize::MAX` không tràn.
        assert!(
            DmaRegion::from_mapped(usize::MAX - 8, 8).is_some(),
            "va + bytes = usize::MAX là hợp lệ"
        );
    }

    #[test]
    fn cua_so_vuot_vung_bi_tu_choi() {
        let mut mem = [0u8; 32];
        // `offset + len` vượt `bytes` ⇒ Bounds (không phải InvalidArgument).
        assert_eq!(
            DmaBuf::new(region(&mut mem), 24, 16, 0).err(),
            Some(DmaError::Bounds)
        );
        // Bắt đầu đúng cuối vùng, xin 1 byte ⇒ Bounds.
        assert_eq!(
            DmaBuf::new(region(&mut mem), 32, 1, 0).err(),
            Some(DmaError::Bounds)
        );
        // `len == 0` ⇒ InvalidArgument.
        assert_eq!(
            DmaBuf::new(region(&mut mem), 0, 0, 0).err(),
            Some(DmaError::InvalidArgument)
        );
        // `offset` vượt `isize::MAX` ⇒ InvalidArgument **trước** mọi phép cộng (vùng Rust không
        // được phép tạo); vì cả `offset` lẫn `len` đều ≤ `isize::MAX`, `offset + len` không thể
        // tràn `usize` — nhánh `Overflow` chỉ còn đến từ `iova + len` (ca dưới).
        assert_eq!(
            DmaBuf::new(region(&mut mem), usize::MAX - 3, 16, 0).err(),
            Some(DmaError::InvalidArgument)
        );
        // `len > isize::MAX` ⇒ InvalidArgument (vùng Rust không được phép tạo).
        assert_eq!(
            DmaBuf::new(region(&mut mem), 0, usize::MAX, 0).err(),
            Some(DmaError::InvalidArgument)
        );
    }

    #[test]
    fn iova_tran_bi_tu_choi() {
        let mut mem = [0u8; 32];
        assert_eq!(
            DmaBuf::new(region(&mut mem), 0, 8, u64::MAX - 3).err(),
            Some(DmaError::Overflow)
        );
        // `iova + len` đúng `u64::MAX` không tràn ⇒ hợp lệ.
        assert!(DmaBuf::new(region(&mut mem), 0, 8, u64::MAX - 8).is_ok());
    }

    #[test]
    fn bien_duoi_va_bien_tren_deu_hop_le() {
        let mut mem = [0u8; 64];
        // `len == cap` (offset 0) là biên trên hợp lệ.
        let full = DmaBuf::new(region(&mut mem), 0, 64, 0).expect("cả vùng hợp lệ");
        assert_eq!(full.len(), 64);
        // `offset = cap - 1`, `len = 1` là biên trên hợp lệ.
        let last = DmaBuf::new(region(&mut mem), 63, 1, 0).expect("byte cuối hợp lệ");
        assert_eq!(last.len(), 1);
        assert_eq!(last.va(), region_va(&mem) + 63);
    }

    /// VA của mảng `mem` (không cần token — chỉ để so sánh trong test).
    fn region_va(mem: &[u8]) -> usize {
        mem.as_ptr() as usize
    }

    #[test]
    fn sync_hai_chieu_khong_lam_mat_du_lieu() {
        let mut mem = [0u8; 16];
        let mut buf = DmaBuf::new(region(&mut mem), 0, 8, 0x42).expect("cửa sổ hợp lệ");
        buf.as_mut_slice()[0] = 0x42;
        buf.sync_for_device();
        assert_eq!(
            buf.as_slice()[0],
            0x42,
            "sync_for_device là hàng rào, không được đổi byte"
        );
        buf.sync_for_cpu();
        assert_eq!(buf.as_slice()[0], 0x42, "sync_for_cpu không được đổi byte");
    }

    #[test]
    fn volatile_primitive_doc_ghi_dung_kieu_va_can_le() {
        // Mảng `u64` bảo đảm căn 8 ⇒ mọi offset 1/2/4/8 dùng dưới đây đều căn tự nhiên.
        let mut words = [0u64; 2];
        let base = words.as_mut_ptr() as usize;
        volatile_write_u8(base, 0x11);
        volatile_write_u16(base + 2, 0x2233);
        volatile_write_u32(base + 4, 0x4455_6677);
        assert_eq!(volatile_read_u8(base), 0x11);
        assert_eq!(volatile_read_u16(base + 2), 0x2233);
        assert_eq!(volatile_read_u32(base + 4), 0x4455_6677);

        volatile_write_u64(base, 0x0102_0304_0506_0708);
        volatile_write_u64(base + 8, u64::MAX);
        assert_eq!(volatile_read_u64(base), 0x0102_0304_0506_0708);
        assert_eq!(volatile_read_u64(base + 8), u64::MAX);
    }
}
