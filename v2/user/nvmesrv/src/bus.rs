// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-423b`** — cổng **thanh ghi 32/64 bit** cho controller NVMe (phần **thuần**, 0 `unsafe`).
//!
//! # Vì sao có một trait thay vì gọi thẳng `MmioRegion`
//!
//! `KT-422b` chốt khuôn cho driver U-mode: phần *giao thức* phải kiểm được **trên host** (0 cap,
//! 0 QEMU) nên nó chỉ nói chuyện với thiết bị qua một **trait**; adapter thật
//! ([`Regs`] cho `MmioRegion`, `KT-420d`) và rig giả của test (`FakeMmio`) là hai impl.
//! Với NVMe, "thiết bị" là **thanh ghi BAR0** (CAP/VS/CC/CSTS/AQA/ASQ/ACQ + doorbell 32 bit)
//! và MSI-X table ([`crate::msix`]) — cả hai đều 32/64 bit, nên một trait 4 hàm là đủ.
//!
//! # Hợp đồng
//!
//! * Tham số `off` là **offset trong BAR0** (byte, tính từ đầu cửa sổ BAR đã map).
//! * Mọi `read*`/`write*` **trả `Result`**: cửa sổ MMIO của shim từ chối offset ngoài biên hoặc
//!   lệch căn tự nhiên (`MmioError`) — driver **không** được coi "đọc ra 0" là "thanh ghi rỗng"
//!   (`D2-53` Q11: fail-closed, không `Ok` giả). Rig giả đếm `faults` theo cùng hợp đồng.
//! * [`Regs::fence`] là hàng rào thứ tự **trước khi báo thiết bị** (ghi doorbell): NVMe spec
//!   §3.3.1 đòi ghi command vào SQ **xong** rồi mới ghi doorbell; thiếu rào, thiết bị có thể đọc
//!   entry nửa vời. Mặc định `SeqCst` (không lệnh đặc quyền — `D2-93`/`D2-101`), adapter thật
//!   giữ nguyên.
//!
//! # `write64` = hai `write32`
//!
//! `ASQ`/`ACQ` là thanh ghi 64 bit, nhưng BAR PCI chỉ **bảo đảm** truy cập 32 bit trên mọi nền
//! tảng (cùng lý do `BarWindow::write64` của `KT-420g`). Adapter `MmioRegion` vì thế ghi **hai**
//! nửa little-endian; `FakeMmio` của test ghi đúng như vậy nên ca kiểm bắt được lệch thứ tự nửa.
#![forbid(unsafe_code)]

use core::sync::atomic::{self, Ordering};

/// Lỗi của một truy cập MMIO.
///
/// Chỉ **một** biến thể: mọi trường hợp hỏng của `MmioRegion` (`MmioError::InvalidArgument` =
/// ngoài biên/tràn, `MmioError::Alignment` = lệch căn) đều là "cửa sổ từ chối" — driver dừng
/// đường đó. Tên biến thể giữ **nguyên nhân gốc** trong doc thay vì đoán một mã ABI không có
/// (`D2-11`: mã ABI lấy từ `spec/abi.toml`, không tự chế).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegError {
    /// Ngoài `[0, len)` của cửa sổ BAR **hoặc** lệch căn tự nhiên (4 B cho `read32`, 8 B cho
    /// `read64`).
    OutOfWindow,
}

impl RegError {
    /// Tên để in evidence (`D2-102`: in **tên**, không in số trần).
    pub const fn name(self) -> &'static str {
        match self {
            RegError::OutOfWindow => "OutOfWindow",
        }
    }
}

/// Cổng thanh ghi của một controller NVMe (BAR0) — do adapter cài.
///
/// `&self` cho **cả** ghi: cửa sổ MMIO của shim dùng backend volatile sau con trỏ nội bộ
/// (`KT-420d` đã đóng backend khỏi API công khai), nên ghi không cần `&mut`; nhờ vậy driver giữ
/// `regs` cạnh `dma` mà không phải tách đôi vòng mượn.
pub trait Regs {
    /// Đọc 32 bit tại offset `off`.
    fn read32(&self, off: usize) -> Result<u32, RegError>;
    /// Ghi 32 bit tại offset `off`.
    fn write32(&self, off: usize, value: u32) -> Result<(), RegError>;
    /// Đọc 64 bit tại offset `off` (căn 8).
    fn read64(&self, off: usize) -> Result<u64, RegError>;
    /// Ghi 64 bit tại offset `off` (căn 8; adapter thật ghi hai nửa 32 bit little-endian).
    fn write64(&self, off: usize, value: u64) -> Result<(), RegError>;

    /// Hàng rào thứ tự trước khi báo thiết bị (ghi doorbell) — NVMe spec §3.3.1.
    fn fence(&self) {
        atomic::fence(Ordering::SeqCst);
    }
}

// ---------------------------------------------------------------------------------------------
// Adapter thật: `MmioRegion` của shim (`KT-420d`) — feature `mmio`
// ---------------------------------------------------------------------------------------------
//
// Gate bằng **feature** (không phải `#[cfg(target_os)]`): module `mmio` của `vifast-urt` chỉ biên
// dịch khi `--cfg rt_alloc` (ảnh U-mode), nên test host mặc định phải không thấy impl này —
// `cargo test`/`clippy` chạy được **không** cần RUSTFLAGS, còn ảnh bật `--features probe` (=
// `mmio`) + `--cfg rt_alloc` như `build.rs` của mọi ảnh U-mode (bài học `KT-420e`/`KT-422`).
#[cfg(feature = "mmio")]
impl Regs for vifast_user_abi::mmio::MmioRegion {
    fn read32(&self, off: usize) -> Result<u32, RegError> {
        self.read_u32(off).map_err(|_| RegError::OutOfWindow)
    }

    fn write32(&self, off: usize, value: u32) -> Result<(), RegError> {
        self.write_u32(off, value)
            .map_err(|_| RegError::OutOfWindow)
    }

    fn read64(&self, off: usize) -> Result<u64, RegError> {
        self.read_u64(off).map_err(|_| RegError::OutOfWindow)
    }

    fn write64(&self, off: usize, value: u64) -> Result<(), RegError> {
        // Hai nửa 32 bit: BAR PCI chỉ bảo đảm truy cập 32 bit (xem đầu tệp).
        self.write_u32(off, value as u32)
            .map_err(|_| RegError::OutOfWindow)?;
        self.write_u32(off + 4, (value >> 32) as u32)
            .map_err(|_| RegError::OutOfWindow)
    }
}
