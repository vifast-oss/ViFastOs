// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-420d** (`D2-269` Q1, `D2-272`) — `DmaBuf` an toàn + **primitive volatile** của userland.
//!
//! # Đây là **nơi duy nhất** của `v2/user/` được phép `unsafe`
//!
//! `D2-17` cho phép `unsafe` trong `v2/user/runtime/**` (shim ABI dời từ
//! `kernel/vifast-plat-user/`, `D2-253`); `D2-269` Q1 **duyệt** thêm đúng hai dạng mới **chỉ
//! trong tệp này**:
//!
//! * `core::slice::from_raw_parts` / `from_raw_parts_mut` để biến `(va, len)` của một vùng DMA đã
//!   kiểm thành `&[u8]` / `&mut [u8]` — **có 4 rào chắn** (mục dưới);
//! * `core::ptr::{read_volatile, write_volatile}` trên **địa chỉ user** — cùng điều kiện
//!   `D2-101`: shim chạy U-mode với page table của chính chương trình, **không** lệnh đặc quyền,
//!   không CSR, không truy cập vật lý.
//!
//! Driver W9 (`netsrv`/`blksrv`/`gpusrv`/`nvmesrv`) **bắt buộc** `#![forbid(unsafe_code)]`
//! (`D2-269` mục 3): chúng chỉ cầm [`DmaBuf`], [`VolatileBus`] và
//! [`MmioRegion`](crate::mmio::MmioRegion) — toàn bộ con trỏ thô bị khoá trong tệp này.
//!
//! # 4 rào chắn của `DmaBuf` (`D2-269` Q1)
//!
//! 1. **Biên:** [`DmaBuf::from_raw_parts`] / [`DmaBuf::from_raw_parts_mut`] từ chối `va == 0`
//!    (giá trị dành riêng "chưa map"), `len == 0`, `len > cap` ([`DmaError::Bounds`]) và
//!    `len`/`cap` > `isize::MAX` (vùng mà Rust không được phép tạo).
//! 2. **Tràn số:** `va + len` **và** `iova + len` phải không tràn `usize`/`u64`
//!    ([`DmaError::Overflow`]) — trước khi bất kỳ `unsafe` nào chạy.
//! 3. **`// SAFETY:`:** mỗi lời gọi `unsafe` có đúng một khối `SAFETY` giải thích vì sao hợp lệ
//!    **với các bất biến đã kiểm ở constructor**, không dựa vào lời hứa miệng của caller.
//! 4. **Bằng chứng máy:** `llvm-objdump` trên ELF `vifast-rt` mẫu phải có **0 lệnh đặc quyền**
//!    (`D2-101`; lệnh + kết quả ghi trong báo cáo/`v2/user/rt/tests/objdump-no-privileged.sh`).
//!
//! `DmaBuf` **KHÔNG `Copy`, KHÔNG `Clone`** (điều kiện riêng (ii) của `D2-269` Q1): một vùng DMA là quyền
//! sở hữu **duy nhất** trên `[va, va + len)` đã bàn giao cho thiết bị; nhân bản nó là hai chủ
//! cùng ghi/đọc một cửa sổ — đúng lớp lỗi `&mut` aliasing mà Rust cấm, và trên thực tế là hai
//! driver cùng lập trình một vòng ring.
//!
//! # `sync_for_device` / `sync_for_cpu`
//!
//! Hai hook bắt buộc của `D2-239(1)` (giữ nguyên hợp đồng `vifast-virtio::dma::DmaPool`): bàn
//! giao vùng cho thiết bị / nhận lại từ thiết bị. Bản userland dùng **hàng rào `SeqCst`**
//! (`core::sync::atomic::fence`) để không một truy cập bộ nhớ nào của chương trình bị xếp lại
//! qua ranh giới bàn giao — trên RISC-V là `fence iorw, iorw`, trên aarch64 `dmb ish`, trên
//! x86_64 `mfence`; **không** lệnh nào trong số đó là đặc quyền.
//!
//! **Nợ `HW1` (cache non-coherent aarch64):** `dc civac`/`dc ivac` là lệnh **đặc quyền ở
//! U-mode** không có đường syscall trong ABI hiện tại ⇒ bản này **chưa** làm maintenance cache;
//! trên `a64` có cache không nhất quán với DMA, driver W9 phải coi `sync_for_*` là hàng rào
//! thứ tự **chưa đủ** cho tới khi `HW1` mở đường (syscall/`Frame` cache-op hoặc map non-cacheable
//! qua `MAIR`). Ghi nợ đúng chỗ này thay vì thêm `#[cfg(target_arch)]` — `AGENTS.md` §4.8 **cấm**
//! thêm `cfg(target_arch)` vào kernel/runtime.
use core::sync::atomic::{self, Ordering};

/// Lỗi dựng [`DmaBuf`] — tách đúng 4 rào chắn để test âm chỉ đích danh cái bị vi phạm.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DmaError {
    /// Tham số vô nghĩa: `va == 0`, `len == 0`, hoặc vùng vượt `isize::MAX`.
    InvalidArgument,
    /// `len > cap` — cửa sổ dùng vượt sức chứa thật của vùng đã cấp.
    Bounds,
    /// `va + len` hoặc `iova + len` tràn `usize`/`u64`.
    Overflow,
    /// Ghi vào vùng chỉ đọc (dựng bằng [`DmaBuf::from_raw_parts`], không phải `…_mut`).
    ReadOnly,
}

/// **Vùng DMA** `[va, va + len)` mà thiết bị thấy ở `iova`, trong một vùng đã cấp `cap` byte.
///
/// * `va` — địa chỉ **user** (chương trình đọc/ghi).
/// * `len` — cửa sổ đang dùng (≤ `cap`); `cap` là sức chứa thật của vùng đã cấp.
/// * `iova` — địa chỉ **phía thiết bị** (IOVA do `IOSpace.Attach` cấp ở W9; tệp này **không**
///   map DMA, **không** đụng IOMMU — đúng ranh giới `KT-419b`).
///
/// Không `Copy`/`Clone` (xem đầu tệp). Trường private ⇒ chỉ có hai constructor đã kiểm.
#[derive(Debug, PartialEq, Eq)]
pub struct DmaBuf {
    va: usize,
    len: usize,
    iova: u64,
    cap: usize,
    writable: bool,
}

impl DmaBuf {
    /// Vùng DMA **dùng chung** (driver chỉ đọc: `used` ring, completion, config thiết bị ghi).
    ///
    /// Kiểm đủ **hai** rào chắn đầu (biên + tràn, mục 1–2 đầu tệp) **trước khi** trả giá trị;
    /// `Err` không tạo gì.
    pub fn from_raw_parts(va: usize, len: usize, iova: u64, cap: usize) -> Result<Self, DmaError> {
        Self::checked(va, len, iova, cap, false)
    }

    /// Vùng DMA **ghi được** (driver ghi request/descriptor vào ring).
    ///
    /// Hợp đồng của caller (kiểm bằng tài liệu, không thể kiểm bằng máy): `[va, va + len)` là
    /// vùng **duy nhất** chương trình sở hữu, không có `&`/`&mut` Rust nào khác trỏ vào cùng
    /// byte trong thời gian `DmaBuf` sống — đúng luật `from_raw_parts_mut` của thư viện chuẩn.
    pub fn from_raw_parts_mut(
        va: usize,
        len: usize,
        iova: u64,
        cap: usize,
    ) -> Result<Self, DmaError> {
        Self::checked(va, len, iova, cap, true)
    }

    /// Thân kiểm dùng chung cho hai constructor — **chạy trước** mọi `unsafe`.
    fn checked(
        va: usize,
        len: usize,
        iova: u64,
        cap: usize,
        writable: bool,
    ) -> Result<Self, DmaError> {
        // Rào chắn 1 (biên/phạm vi): `va`/`len`/`cap` phải tạo được một lát cắt hợp lệ.
        if va == 0 || len == 0 || len > isize::MAX as usize || cap > isize::MAX as usize {
            return Err(DmaError::InvalidArgument);
        }
        if len > cap {
            return Err(DmaError::Bounds);
        }
        // Rào chắn 2 (tràn số): cả hai không gian địa chỉ đều phải cộng được.
        if va.checked_add(len).is_none() {
            return Err(DmaError::Overflow);
        }
        if iova.checked_add(len as u64).is_none() {
            return Err(DmaError::Overflow);
        }
        Ok(Self {
            va,
            len,
            iova,
            cap,
            writable,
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

    /// Sức chứa thật của vùng đã cấp (≥ [`Self::len`]).
    pub const fn cap(&self) -> usize {
        self.cap
    }

    /// Vùng có ghi được không (dựng bằng [`Self::from_raw_parts_mut`]).
    pub const fn is_writable(&self) -> bool {
        self.writable
    }

    /// VA ngay sau byte cuối — không tràn (đã kiểm ở constructor).
    pub const fn end_va(&self) -> usize {
        self.va + self.len
    }

    /// Lát cắt **chỉ đọc** trên vùng DMA.
    ///
    /// # Safety (nội bộ — đã bảo đảm bằng constructor)
    ///
    /// `va != 0`, `len > 0`, `len ≤ isize::MAX`, `va + len` không tràn ⇒ `va` là con trỏ hợp lệ
    /// cho `len` byte theo đúng hợp đồng của `core::slice::from_raw_parts`. Bộ nhớ phải đã được
    /// map bởi loader/kernel — điều kiện của **caller** khi dựng `DmaBuf` (một `va` chưa map sẽ
    /// fault ở U-mode, không phải UB im lặng).
    pub fn as_slice(&self) -> &[u8] {
        // SAFETY: 4 bất biến `va != 0`, `len > 0`, `len <= isize::MAX`, không tràn `va + len`
        // được kiểm **một lần** ở `checked()`; trường private nên không giá trị `DmaBuf` nào
        // khác đi tới đây. `u8` có căn 1 nên mọi `va` đều hợp lệ; thời gian sống `&self` chặn
        // `as_mut_slice` chạy song song.
        unsafe { core::slice::from_raw_parts(self.va as *const u8, self.len) }
    }

    /// Lát cắt **ghi được** trên vùng DMA; `ReadOnly` nếu vùng dựng bằng [`Self::from_raw_parts`].
    ///
    /// # Safety (nội bộ — đã bảo đảm bằng constructor + `&mut self`)
    ///
    /// Như [`Self::as_slice`], cộng thêm: `&mut self` bảo đảm không có `&`/`&mut` Rust nào khác
    /// tới `[va, va + len)` **từ phía chương trình** trong thời gian lát cắt sống. Thiết bị vẫn
    /// có thể ghi bất đồng bộ — đó là lý do có [`Self::sync_for_cpu`] và là ranh giới trách nhiệm
    /// của driver (một `&mut` chỉ tồn tại giữa hai lần `sync_*`).
    pub fn as_mut_slice(&mut self) -> Result<&mut [u8], DmaError> {
        if !self.writable {
            return Err(DmaError::ReadOnly);
        }
        // SAFETY: như `as_slice`; `from_raw_parts_mut` đòi thêm quyền ghi **duy nhất** —
        // `&mut self` (không `Copy`/`Clone`) là chủ duy nhất của vùng do constructor khẳng định,
        // và `len <= isize::MAX`.
        Ok(unsafe { core::slice::from_raw_parts_mut(self.va as *mut u8, self.len) })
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

/// Backend [`MmioAccess`](crate::mmio::MmioAccess) **thật**: đọc/ghi volatile trên địa chỉ user.
///
/// Driver W9 dựng `MmioRegion<VolatileBus>` (xem `vifast_rt::MmioRegion`); không tự gọi
/// `read_volatile` (cấm `unsafe`). `VolatileBus` là ZST nên dùng làm tham số kiểu, không cấp phát.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VolatileBus;

/// # Vì sao `cfg(not(test))`
///
/// `dma.rs` biên dịch **độc lập** được bằng `rustc --test` (khuôn `page.rs` của bước cổng
/// `step_user_workspace`), mà khi đó `crate::mmio` **không tồn tại** (tệp là crate root). Impl
/// thật vì thế chỉ có trong build sản phẩm — nơi `cargo build`/`clippy` kiểm nó; test host dùng
/// backend giả ở `mmio.rs` (không cần gọi xuống thiết bị thật).
#[cfg(not(test))]
impl crate::mmio::MmioAccess for VolatileBus {
    #[inline]
    fn read_u8(&self, va: usize) -> u8 {
        volatile_read_u8(va)
    }

    #[inline]
    fn read_u16(&self, va: usize) -> u16 {
        volatile_read_u16(va)
    }

    #[inline]
    fn read_u32(&self, va: usize) -> u32 {
        volatile_read_u32(va)
    }

    #[inline]
    fn read_u64(&self, va: usize) -> u64 {
        volatile_read_u64(va)
    }

    #[inline]
    fn write_u8(&self, va: usize, value: u8) {
        volatile_write_u8(va, value);
    }

    #[inline]
    fn write_u16(&self, va: usize, value: u16) {
        volatile_write_u16(va, value);
    }

    #[inline]
    fn write_u32(&self, va: usize, value: u32) {
        volatile_write_u32(va, value);
    }

    #[inline]
    fn write_u64(&self, va: usize, value: u64) {
        volatile_write_u64(va, value);
    }
}

/// Đọc **volatile** 8 bit tại `va` (địa chỉ user).
pub(crate) fn volatile_read_u8(va: usize) -> u8 {
    // SAFETY: `D2-101` cho phép volatile trên địa chỉ user; caller (`MmioRegion` đã kiểm biên +
    // căn lề, hoặc test host với mảng cục bộ) bảo đảm `va` đã map và đúng kiểu.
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

/// Ghi **volatile** 8 bit tại `va` (địa chỉ user).
pub(crate) fn volatile_write_u8(va: usize, value: u8) {
    // SAFETY: như `volatile_read_u8`, quyền ghi thuộc về caller qua `DmaBuf`/`MmioRegion`.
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
        DmaError,
    };

    /// Dựng một `DmaBuf` ghi được trên mảng cục bộ `mem`; trả `(buf, va)`.
    ///
    /// `va` lấy **an toàn** (`as_mut_ptr` là hàm an toàn); không có `unsafe` nào ở phía test.
    fn writable(mem: &mut [u8], len: usize) -> (DmaBuf, usize) {
        let va = mem.as_mut_ptr() as usize;
        let cap = mem.len();
        match DmaBuf::from_raw_parts_mut(va, len, 0x1000, cap) {
            Ok(buf) => (buf, va),
            Err(error) => panic!("dựng DmaBuf mẫu phải được: {:?}", error),
        }
    }

    #[test]
    fn vung_ghi_duoc_roundtrip_qua_lat_cat() {
        let mut mem = [0u8; 64];
        let (mut buf, va) = writable(&mut mem, 16);
        assert_eq!(buf.va(), va);
        assert_eq!(buf.len(), 16);
        assert_eq!(buf.cap(), 64);
        assert_eq!(buf.iova(), 0x1000);
        assert_eq!(buf.end_va(), va + 16);
        assert!(buf.is_writable());
        assert!(!buf.is_empty());
        {
            let slice = buf.as_mut_slice().expect("vùng ghi được phải trả &mut");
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
    fn vung_chi_doc_khong_ghi_duoc() {
        let mut mem = [7u8; 32];
        let va = mem.as_mut_ptr() as usize;
        let mut buf = DmaBuf::from_raw_parts(va, 8, 0x2000, 32).expect("vùng đọc hợp lệ");
        assert!(!buf.is_writable());
        assert_eq!(buf.as_slice(), &[7u8; 8]);
        assert_eq!(buf.as_mut_slice().err(), Some(DmaError::ReadOnly));
    }

    #[test]
    fn bien_va_tran_so_bi_tu_choi() {
        assert_eq!(
            DmaBuf::from_raw_parts_mut(0, 8, 0, 64).err(),
            Some(DmaError::InvalidArgument),
            "va 0 là 'chưa map'"
        );
        assert_eq!(
            DmaBuf::from_raw_parts_mut(0x1000, 0, 0, 64).err(),
            Some(DmaError::InvalidArgument),
            "len 0 là vùng rỗng"
        );
        assert_eq!(
            DmaBuf::from_raw_parts_mut(0x1000, 17, 0, 16).err(),
            Some(DmaError::Bounds),
            "len > cap phải là Bounds, không phải InvalidArgument"
        );
        assert_eq!(
            DmaBuf::from_raw_parts_mut(0x1000, usize::MAX, 0, usize::MAX).err(),
            Some(DmaError::InvalidArgument),
            "len > isize::MAX là vùng Rust không được phép tạo"
        );
        // Tràn `va + len` — kiểm **trước** mọi `unsafe`.
        assert_eq!(
            DmaBuf::from_raw_parts_mut(usize::MAX - 3, 8, 0, 64).err(),
            Some(DmaError::Overflow)
        );
        // Tràn `iova + len` (không gian địa chỉ thiết bị cũng phải kiểm).
        assert_eq!(
            DmaBuf::from_raw_parts_mut(0x1000, 8, u64::MAX - 3, 64).err(),
            Some(DmaError::Overflow)
        );
    }

    #[test]
    fn bien_duoi_va_bien_tren_deu_hop_le() {
        let mut mem = [0u8; 64];
        let va = mem.as_mut_ptr() as usize;
        // `len == cap` là biên trên hợp lệ.
        assert!(DmaBuf::from_raw_parts_mut(va, 64, 0, 64).is_ok());
        // `len == 1` là biên dưới hợp lệ.
        assert!(DmaBuf::from_raw_parts_mut(va, 1, 0, 64).is_ok());
        // `iova + len` đúng `u64::MAX` không tràn ⇒ hợp lệ.
        assert!(DmaBuf::from_raw_parts(va, 8, u64::MAX - 8, 64).is_ok());
    }

    #[test]
    fn sync_hai_chieu_khong_lam_mat_du_lieu() {
        let mut mem = [0u8; 16];
        let (mut buf, _va) = writable(&mut mem, 8);
        buf.as_mut_slice().expect("vùng ghi được")[0] = 0x42;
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
        let mut bytes = [0u8; 8];
        let base = bytes.as_mut_ptr() as usize;
        volatile_write_u8(base, 0x11);
        volatile_write_u16(base + 2, 0x2233);
        volatile_write_u32(base + 4, 0x4455_6677);
        assert_eq!(volatile_read_u8(base), 0x11);
        assert_eq!(volatile_read_u16(base + 2), 0x2233);
        assert_eq!(volatile_read_u32(base + 4), 0x4455_6677);

        // `u64` đòi căn 8 ⇒ dùng mảng `u64`.
        let mut words = [0u64; 2];
        let word_base = words.as_mut_ptr() as usize;
        volatile_write_u64(word_base, 0x0102_0304_0506_0708);
        volatile_write_u64(word_base + 8, u64::MAX);
        assert_eq!(volatile_read_u64(word_base), 0x0102_0304_0506_0708);
        assert_eq!(volatile_read_u64(word_base + 8), u64::MAX);
    }
}
