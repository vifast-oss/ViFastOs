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

// `dma.rs` được biên dịch **hai** đường: (a) thành phần của lib `vifast-urt` khi `--cfg rt_alloc`
// (có `crate::page`), (b) `rustc --test dma.rs` độc lập (không có `page`) — nên `from_frame`
// chỉ tồn tại ở đường (a); test host của nó chạy qua `cargo test -p vifast-urt`.
#[cfg(rt_alloc)]
use crate::page::Frame;

/// Căn lề của một vùng DMA: một **khung** luôn căn trang 4 KiB (`D2-101`/`D2-274`).
pub const FRAME_ALIGN: usize = 4096;
/// Cỡ khung 4 KiB (`Frame` nhỏ nhất ABI cấp).
pub const FRAME_4K: usize = 4096;
/// Cỡ khung 2 MiB (`size_bits = 21` — `pci_ecam`/`pci_mmio`).
pub const FRAME_2M: usize = 2 << 20;
/// Cỡ khung 1 GiB (`size_bits = 30` — `Untyped` cửa sổ PA).
pub const FRAME_1G: usize = 1 << 30;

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
    #[allow(clippy::question_mark)] // `?` chưa ổn định trong `const fn` (E0658) — giữ `if` tường minh
    pub(crate) const fn from_mapped(va: usize, bytes: usize) -> Option<Self> {
        if va == 0 || bytes == 0 || bytes > isize::MAX as usize {
            return None;
        }
        if va.checked_add(bytes).is_none() {
            return None;
        }
        Some(Self { va, bytes })
    }

    /// **`KT-420e`** (`D2-274` §2, chặn P0 của W9) — mint token DMA từ một [`Frame`] **caller đã
    /// map** vào VSpace của chính nó (chuỗi `Frame.GetAddress` + `Frame.Map` của `pcidrv`).
    ///
    /// # Vì sao an toàn (và vì sao **không** nhận VA thô)
    ///
    /// * `frame` là kiểu [`Frame`] của runtime — **chỉ** dựng được từ `Frame::new`/`alloc_pages`
    ///   trên vùng runtime đã map, nên `base` đã là VA user hợp lệ của chính chương trình
    ///   (`D2-101`: U-mode không chạm được bộ nhớ kernel/tiến trình khác).
    /// * `va` (VA runtime của khung) **phải bằng** `frame.base()` và căn **4 KiB**; `bytes =
    ///   pages × page_size` phải đúng một trong ba cỡ khung mà ABI cấp (`4 KiB`, `2 MiB`,
    ///   `1 GiB`) — mọi cỡ khác ⇒ `None` (fail-closed, không đoán).
    /// * `va + bytes` không tràn `usize`; `bytes > 0`. Token vẫn **`!Copy`/`!Clone`** ⇒
    ///   **1 token ↔ 1 arena**, cấp đúng một [`DmaBuf`].
    ///
    /// Đây là **cửa phát hành công khai duy nhất** (bản `KT-420d` chỉ có `from_mapped` `cfg(test)`
    /// nên driver W9 **không có đường** tạo token — P0 do recon W9 phát hiện).
    #[cfg(rt_alloc)]
    #[allow(clippy::question_mark)] // `?` không dùng được ở đây vì nhánh `const` kế cận; giữ `if` rõ ràng
    pub fn from_frame(frame: &Frame, va: usize) -> Option<Self> {
        let bytes = frame.pages().checked_mul(frame.page_size())?;
        if va != frame.base() || bytes == 0 || !va.is_multiple_of(FRAME_ALIGN) {
            return None;
        }
        if !matches!(bytes, FRAME_4K | FRAME_2M | FRAME_1G) {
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

    // -----------------------------------------------------------------------------------------
    // **`KT-420e`** (chặn P0 của W9) — truy cập **volatile** trên cửa sổ DMA: virtqueue
    // (`used->idx`, `avail->idx`, doorbell KHÔNG thuộc đây) cần compiler **không** hoist/khử lần
    // đọc-ghi. Bốn hàm dưới kiểm **biên + căn lề tự nhiên** trước rồi mới gọi primitive của tệp
    // này (nơi duy nhất có `unsafe` của userland DMA, `D2-17`); nhờ vậy crate `virtio-u` giữ được
    // `#![forbid(unsafe_code)]` mà vẫn poll ring đúng.
    // -----------------------------------------------------------------------------------------

    /// Đọc **volatile** `u8` tại `off` trong cửa sổ; `None` ⇔ `off + 1 > len` (ngoài biên).
    pub fn read_u8_at(&self, off: usize) -> Option<u8> {
        let va = self.volatile_va(off, 1)?;
        Some(volatile_read_u8(va))
    }

    /// Đọc **volatile** `u16` (căn 2) tại `off`; `None` ⇔ ngoài biên hoặc `off` lẻ.
    pub fn read_u16_at(&self, off: usize) -> Option<u16> {
        let va = self.volatile_va(off, 2)?;
        Some(volatile_read_u16(va))
    }

    /// Ghi **volatile** `u16` (căn 2) tại `off`; `None` ⇔ ngoài biên hoặc `off` lẻ.
    pub fn write_u16_at(&self, off: usize, value: u16) -> Option<()> {
        let va = self.volatile_va(off, 2)?;
        volatile_write_u16(va, value);
        Some(())
    }

    /// Ghi **volatile** `u32` (căn 4) tại `off`; `None` ⇔ ngoài biên hoặc `off` không căn 4.
    pub fn write_u32_at(&self, off: usize, value: u32) -> Option<()> {
        let va = self.volatile_va(off, 4)?;
        volatile_write_u32(va, value);
        Some(())
    }

    /// VA tuyệt đối của `[off, off + size)` **sau khi** kiểm biên (tràn `off + size`, vượt
    /// `len`), tràn `va + off`, và căn **tự nhiên** của `size` — đúng ba rào chắn của
    /// [`crate::mmio::MmioRegion::checked_va`], để hai cửa truy cập có **cùng** ngữ nghĩa lỗi.
    fn volatile_va(&self, off: usize, size: usize) -> Option<usize> {
        let end = off.checked_add(size)?;
        if end > self.len {
            return None;
        }
        let va = self.va.checked_add(off)?;
        if !va.is_multiple_of(size) {
            return None;
        }
        Some(va)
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
        DmaError, DmaRegion, FRAME_1G, FRAME_2M, FRAME_4K,
    };
    #[cfg(rt_alloc)]
    use crate::page::Frame;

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
    // -----------------------------------------------------------------------------------------
    // **`KT-420e`** — mint `DmaRegion` từ `Frame` (chặn P0 của W9) + volatile trên `DmaBuf`.
    // -----------------------------------------------------------------------------------------

    /// Khung 1 trang tại VA căn 4 KiB của mảng tĩnh (giả "khung đã map" của runtime).
    #[repr(align(4096))]
    struct Page([u8; 4096]);

    #[cfg(rt_alloc)]
    #[test]
    fn from_frame_dung_can_le_va_co() {
        let mut page = Page([0u8; 4096]);
        let base = page.0.as_mut_ptr() as usize;
        let frame = Frame::new(base, 1).expect("khung 4 KiB hợp lệ");
        // Đúng: VA runtime = base khung, cỡ 4 KiB.
        let region = DmaRegion::from_frame(&frame, base).expect("khung 4 KiB phải mint được");
        assert_eq!(region.va(), base);
        assert_eq!(region.bytes(), FRAME_4K);
        assert_eq!(FRAME_4K, 4096);
        assert_eq!(FRAME_2M, 2 * 1024 * 1024);
        // Token từ Frame cắt được cửa sổ như token thường (cùng `DmaBuf::new`).
        let mut buf = DmaBuf::new(region, 8, 16, 0x2000).expect("cửa sổ hợp lệ");
        buf.as_mut_slice()[0] = 0x77;
        assert_eq!(buf.as_slice()[0], 0x77);
        assert_eq!(buf.iova(), 0x2000);
        let _ = FRAME_1G;
    }

    /// Khung 2 MiB: **một byte** nhưng căn 2 MiB (đủ để `Frame::with_page_size` nhận).
    #[repr(align(2097152))]
    struct BigPage([u8; 1]);

    #[cfg(rt_alloc)]
    #[test]
    fn from_frame_tu_choi_sai_va_va_co_khong_abi() {
        let mut page = Page([0u8; 4096]);
        let base = page.0.as_mut_ptr() as usize;
        let frame = Frame::new(base, 1).expect("khung 4 KiB hợp lệ");
        // `va` **khác** `frame.base()` ⇒ không phải VA runtime của khung ⇒ `None`.
        assert!(DmaRegion::from_frame(&frame, base + 4096).is_none());
        assert!(DmaRegion::from_frame(&frame, 0).is_none());
        // Cỡ khung **không** thuộc ba cỡ ABI cấp: 3 trang × 4 KiB = 12 KiB ⇒ `None`.
        let weird = Frame::new(base, 3).expect("khung 12 KiB hợp lệ về hình dạng");
        assert!(DmaRegion::from_frame(&weird, base).is_none());
        // Hai bất biến còn lại (VA lệch căn, `va + bytes` tràn) **không dựng được** qua `Frame`:
        // `Frame::new`/`with_page_size` đã từ chối base lệch cỡ trang và `base + bytes` tràn —
        // nên hai phép kiểm đó trong `from_frame` là **phòng thủ** (không có giá trị công khai
        // nào chạm tới). Ca này chốt đúng các bất biến của `Frame` thay vì bịa giá trị.
        assert!(
            Frame::new(base + 1, 1).is_none(),
            "Frame từ chối base lệch căn"
        );
        assert!(
            Frame::with_page_size(usize::MAX - FRAME_1G + 1, 1, FRAME_1G).is_none(),
            "Frame từ chối base + bytes tràn usize"
        );
        // Cỡ 2 MiB: 1 trang 2 MiB (căn 2 MiB ở trên) ⇒ mint được, `bytes = 2 MiB`.
        let big_page = BigPage([0u8; 1]);
        let big_base = big_page.0.as_ptr() as usize;
        let big = Frame::with_page_size(big_base, 1, FRAME_2M).expect("1 trang 2 MiB hợp lệ");
        let region = DmaRegion::from_frame(&big, big_base).expect("cỡ 2 MiB thuộc ABI");
        assert_eq!(region.bytes(), FRAME_2M);
        // 1 GiB: bất biến cỡ (không cấp 1 GiB thật trong test) — hằng số phải khớp ba cỡ ABI.
        assert_eq!(FRAME_1G, 1 << 30);
    }

    #[test]
    fn volatile_tren_dmabuf_kiem_bien_va_roundtrip() {
        let mut mem = [0u8; 64];
        let mut buf = DmaBuf::new(region(&mut mem), 0, 16, 0).expect("cửa sổ hợp lệ");
        // Round-trip qua volatile (compiler không khử được): u8 / u16 / u32.
        assert_eq!(buf.write_u32_at(0, 0xDEAD_BEEF), Some(()));
        assert_eq!(buf.read_u16_at(0), Some(0xBEEF), "nửa thấp little-endian");
        assert_eq!(buf.write_u16_at(2, 0x1234), Some(()));
        assert_eq!(buf.read_u8_at(2), Some(0x34));
        assert_eq!(buf.read_u16_at(2), Some(0x1234));
        // Biên: `off + size == len` hợp lệ; vượt 1 byte ⇒ None (không panic, không chạm).
        assert_eq!(buf.read_u8_at(15), Some(0));
        assert_eq!(buf.read_u8_at(16), None);
        assert_eq!(buf.read_u16_at(15), None, "u16 vượt biên");
        assert_eq!(buf.write_u16_at(16, 1), None);
        assert_eq!(buf.write_u32_at(13, 0), None, "u32 lệch căn + vượt biên");
        // Căn lề tự nhiên: `off` lẻ với u16 ⇒ None; `off % 4 != 0` với u32 ⇒ None.
        assert_eq!(buf.read_u16_at(3), None);
        assert_eq!(buf.write_u32_at(2, 0), None);
        // Cửa sổ 16 B nên `off = 14` + u32 vượt biên và lệch căn — vẫn `None` (không panic).
        assert_eq!(buf.write_u32_at(14, 0), None);
        // Tràn số học `off + size` ⇒ None chứ không wrap.
        assert_eq!(buf.read_u16_at(usize::MAX), None);
        assert_eq!(buf.write_u32_at(usize::MAX - 1, 0), None);
    }
}
