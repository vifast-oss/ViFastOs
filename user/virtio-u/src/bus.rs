// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-420g`** (`D2-275` §3) — [`BarWindow`]: cài [`vifast_virtio::mmio::MmioBus`] trên
//! [`vifast_user_abi::mmio::MmioRegion`] (cửa sổ BAR của `pcidrv`).
//!
//! # Vì sao cần lớp keo này
//!
//! `MmioBus` (`vifast-virtio` — crate thuần, 0 `unsafe`) nhận **địa chỉ tuyệt đối** do
//! `Transport::from_report` tính (`bar_base + capabilities.offset`) và **không** trả `Result`:
//! chữ ký đó là hợp đồng với 3 `vifast-plat-*` của kernel nên **không** đổi được. Phía U-mode,
//! mọi truy cập MMIO bắt buộc đi qua [`MmioRegion`] **trả `Result`** (biên + căn lề + tràn số).
//! `BarWindow` là cầu nối duy nhất giữa hai hợp đồng, và là nơi **fail-closed có đếm**:
//!
//! * truy cập ngoài `[bar_pa, bar_pa + len)` (hoặc lệch căn tự nhiên) ⇒ **tăng `faults`**, trả `0`,
//!   **không** chạm thiết bị — đúng khuôn `KT-420d` (không panic, không im lặng);
//! * driver in `mmio_faults=…` vào evidence (W9): một lỗi địa chỉ **không** thể bị đọc như
//!   "thanh ghi đọc ra 0".
//!
//! # Vì sao có `bar_pa` (dịch PA → offset cửa sổ)
//!
//! `Transport` giữ địa chỉ **PA** của BAR (giá trị firmware/driver gán vào cấu hình PCI); cửa sổ
//! MMIO của tiến trình U-mode là một **VA** do `pcidrv::claim` chọn (`va = win_va + (bar_pa −
//! window_base)`), **không** nhất thiết `VA == PA`. `BarWindow` vì thế giữ **PA gốc** của BAR và
//! đổi `addr → off = addr − bar_pa`, rồi `MmioRegion` kiểm biên trên `off`. Với kernel
//! (`VA == PA`, identity) đặt `bar_pa = region.base() as u64` — [`BarWindow::identity`].
//!
//! # `fence` và `write64`
//!
//! * [`vifast_virtio::mmio::MmioBus::fence`] = `atomic::fence(SeqCst)` (spec virtio §2.7.13: rào
//!   trước khi bàn giao ring) — không lệnh đặc quyền (`D2-93`).
//! * [`vifast_virtio::mmio::MmioBus::write64`] = **hai** `write_u32` little-endian (`queue_desc`/
//!   `queue_driver`/`queue_device` của virtio-pci là 64 bit; BAR PCI hỗ trợ ghi 32 bit ở mọi nền
//!   tảng). Cửa sổ 8 B được kiểm **một lần** trước khi ghi ⇒ một truy cập bị từ chối = **một**
//!   fault (không đếm đôi).
#![forbid(unsafe_code)]

use core::cell::Cell;
use core::sync::atomic::{self, Ordering};

use vifast_user_abi::mmio::MmioRegion;
use vifast_virtio::mmio::MmioBus;

/// **Cửa sổ BAR** của một thiết bị virtio-pci: `MmioRegion` (VA) + PA gốc của BAR + bộ đếm lỗi.
///
/// Trường private ⇒ cửa sổ chỉ dựng qua [`BarWindow::new`]/[`BarWindow::identity`]; `MmioRegion`
/// đã kiểm biên/căn lề khi dựng nên `BarWindow` không thể trỏ ra ngoài vùng đã map.
#[derive(Debug)]
pub struct BarWindow<'a> {
    /// Cửa sổ MMIO thật (VA + biên) do `pcidrv` map từ cap `Frame` device.
    bar: &'a MmioRegion,
    /// PA gốc của BAR — mốc để đổi địa chỉ tuyệt đối của `Transport` thành offset trong cửa sổ.
    bar_pa: u64,
    /// Số truy cập **bị từ chối** (biên/căn lề). `Cell` để `read*` (nhận `&self` theo trait) đếm được
    /// mà không cần `&mut` — `Cell` là `core`, 0 `unsafe`.
    faults: Cell<u32>,
}

impl<'a> BarWindow<'a> {
    /// Cửa sổ trên `bar`, dịch từ PA gốc `bar_pa`.
    ///
    /// `bar_pa` là địa chỉ **PA** mà `Transport` dùng (`report.bar_base`); `bar` là cửa sổ VA đã map
    /// cho đúng BAR đó. Không kiểm quan hệ PA/VA ở đây: quan hệ đó do `pcidrv::claim` bảo đảm, còn
    /// `BarWindow` chỉ dịch **offset** — sai PA ⇒ mọi truy cập rơi ngoài `[0, len)` ⇒ `faults`.
    pub const fn new(bar: &'a MmioRegion, bar_pa: u64) -> Self {
        Self {
            bar,
            bar_pa,
            faults: Cell::new(0),
        }
    }

    /// Cửa sổ **identity** (`VA == PA`) — khuôn của kernel và của host test (bộ đệm thật).
    pub fn identity(bar: &'a MmioRegion) -> Self {
        Self::new(bar, bar.base() as u64)
    }

    /// Cỡ cửa sổ (byte) — luôn `> 0`.
    pub const fn len(&self) -> usize {
        self.bar.len()
    }

    /// Cửa sổ rỗng? Luôn `false` (`MmioRegion::new` từ chối `len == 0`).
    pub const fn is_empty(&self) -> bool {
        self.bar.len() == 0
    }

    /// PA gốc của BAR (mốc dịch địa chỉ).
    pub const fn base_pa(&self) -> u64 {
        self.bar_pa
    }

    /// Tổng số truy cập bị từ chối từ lúc dựng — **phải bằng 0** trong evidence W9.
    pub fn faults(&self) -> u32 {
        self.faults.get()
    }

    /// Đọc và **xoá** bộ đếm (evidence in một lần, không tách rời từng số — `D2-102`).
    pub fn take_faults(&self) -> u32 {
        let faults = self.faults.get();
        self.faults.set(0);
        faults
    }

    /// Ghi nhận **một** truy cập bị từ chối (`saturating` để bộ đếm không tràn — bão hoà vẫn ≠ 0).
    fn fault(&self) {
        self.faults.set(self.faults.get().saturating_add(1));
    }

    /// `addr` (địa chỉ PA của `Transport`) → offset trong cửa sổ, sau khi kiểm `[off, off + size)`
    /// nằm trong `[0, len)`. `None` ⇔ dưới `bar_pa`, tràn `u64`, hoặc vượt cửa sổ.
    fn offset(&self, addr: u64, size: u64) -> Option<usize> {
        let off = addr.checked_sub(self.bar_pa)?;
        let end = off.checked_add(size)?;
        if end > self.bar.len() as u64 {
            return None;
        }
        usize::try_from(off).ok()
    }

    /// Đọc 8 bit tại `addr`; lỗi ⇒ `faults += 1`, trả `0` (fail-closed **có đếm**).
    fn read8_at(&self, addr: u64) -> u8 {
        match self.offset(addr, 1).map(|off| self.bar.read_u8(off)) {
            Some(Ok(value)) => value,
            _ => {
                self.fault();
                0
            }
        }
    }

    /// Đọc 16 bit tại `addr` (căn 2); lỗi ⇒ `faults += 1`, trả `0`.
    fn read16_at(&self, addr: u64) -> u16 {
        match self.offset(addr, 2).map(|off| self.bar.read_u16(off)) {
            Some(Ok(value)) => value,
            _ => {
                self.fault();
                0
            }
        }
    }

    /// Đọc 32 bit tại `addr` (căn 4); lỗi ⇒ `faults += 1`, trả `0`.
    fn read32_at(&self, addr: u64) -> u32 {
        match self.offset(addr, 4).map(|off| self.bar.read_u32(off)) {
            Some(Ok(value)) => value,
            _ => {
                self.fault();
                0
            }
        }
    }
}

impl MmioBus for BarWindow<'_> {
    fn read8(&self, addr: u64) -> u8 {
        self.read8_at(addr)
    }

    fn read16(&self, addr: u64) -> u16 {
        self.read16_at(addr)
    }

    fn read32(&self, addr: u64) -> u32 {
        self.read32_at(addr)
    }

    fn write8(&mut self, addr: u64, value: u8) {
        let Some(off) = self.offset(addr, 1) else {
            self.fault();
            return;
        };
        if self.bar.write_u8(off, value).is_err() {
            self.fault();
        }
    }

    fn write16(&mut self, addr: u64, value: u16) {
        let Some(off) = self.offset(addr, 2) else {
            self.fault();
            return;
        };
        if self.bar.write_u16(off, value).is_err() {
            self.fault();
        }
    }

    fn write32(&mut self, addr: u64, value: u32) {
        let Some(off) = self.offset(addr, 4) else {
            self.fault();
            return;
        };
        if self.bar.write_u32(off, value).is_err() {
            self.fault();
        }
    }

    /// Ghi 64 bit = hai `write_u32` little-endian. Cửa sổ 8 B được kiểm **một lần** ở đây để một
    /// truy cập sai chỉ sinh **một** fault (không đếm đôi thành 2).
    fn write64(&mut self, addr: u64, value: u64) {
        let Some(off) = self.offset(addr, 8) else {
            self.fault();
            return;
        };
        let mut failed = false;
        if self.bar.write_u32(off, value as u32).is_err() {
            failed = true;
        }
        if self.bar.write_u32(off + 4, (value >> 32) as u32).is_err() {
            failed = true;
        }
        if failed {
            self.fault();
        }
    }

    /// Rào thứ tự `SeqCst` trước khi bàn giao ring cho thiết bị (spec virtio §2.7.13).
    fn fence(&self) {
        atomic::fence(Ordering::SeqCst);
    }

    // `notify` **không** override: mặc định của trait ghi 16 bit index queue vào cửa thông báo —
    // đúng layout virtio-pci §4.1.4.5 (`notify.offset + queue_notify_off × multiplier`).
}

#[cfg(test)]
mod tests {
    use super::BarWindow;
    use vifast_user_abi::mmio::MmioRegion;
    use vifast_virtio::mmio::MmioBus;

    /// Bộ đệm 64 B căn 8 — "BAR" trên host cho `MmioRegion` (volatile thật của shim).
    #[repr(align(8))]
    struct Bar([u8; 64]);

    impl Bar {
        fn new() -> Self {
            Self([0u8; 64])
        }

        fn region(&self) -> MmioRegion {
            match MmioRegion::new(self.0.as_ptr() as usize, self.0.len()) {
                Ok(region) => region,
                Err(error) => panic!("cửa sổ host phải hợp lệ: {error:?}"),
            }
        }
    }

    #[test]
    fn doc_ghi_trong_bien_khong_fault() {
        let bar = Bar::new();
        let region = bar.region();
        let mut window = BarWindow::identity(&region);
        // Cửa sổ 64 B: mọi truy cập trong `[0, 64)` đi qua, đúng little-endian.
        window.write8(region.base() as u64, 0xA5);
        window.write16(region.base() as u64 + 2, 0x1234);
        window.write32(region.base() as u64 + 4, 0xDEAD_BEEF);
        window.write64(region.base() as u64 + 8, 0x0102_0304_0506_0708);
        assert_eq!(window.read8(region.base() as u64), 0xA5);
        assert_eq!(window.read16(region.base() as u64 + 2), 0x1234);
        assert_eq!(window.read32(region.base() as u64 + 4), 0xDEAD_BEEF);
        assert_eq!(
            window.read32(region.base() as u64 + 8),
            0x0506_0708,
            "nửa thấp của write64"
        );
        assert_eq!(
            window.read32(region.base() as u64 + 12),
            0x0102_0304,
            "nửa cao của write64 (little-endian)"
        );
        assert_eq!(window.faults(), 0, "mọi truy cập hợp lệ ⇒ 0 fault");
        assert_eq!(window.take_faults(), 0);
        assert_eq!(window.len(), 64);
        assert!(!window.is_empty());
        assert_eq!(window.base_pa(), region.base() as u64);
    }

    #[test]
    fn vuot_bien_fail_closed_co_dem_khong_panic() {
        let bar = Bar::new();
        let region = bar.region();
        let mut window = BarWindow::identity(&region);
        let base = region.base() as u64;
        // (1) đọc ngay sau byte cuối, (2) đọc **dưới** đáy cửa sổ (u64 underflow), (3) ghi vượt biên.
        assert_eq!(window.read8(base + 64), 0);
        assert_eq!(window.read8(base - 1), 0, "địa chỉ dưới bar_pa");
        assert_eq!(window.read16(base + 63), 0, "u16 vắt qua biên");
        assert_eq!(window.read32(base + 62), 0);
        window.write8(base + 64, 0xFF);
        window.write16(base + 63, 0xFFFF);
        window.write32(base + 62, 0xFFFF_FFFF);
        window.write64(base + 60, u64::MAX);
        assert_eq!(
            window.faults(),
            8,
            "8 truy cập bị từ chối, mỗi lần đúng 1 fault (write64 không đếm đôi)"
        );
        // Bao nhiêu fault thì bấy nhiêu lần **không** chạm thiết bị: byte cuối vẫn nguyên 0.
        assert_eq!(window.read8(base + 63), 0);
        // Tràn `addr + size` với địa chỉ sát trần ⇒ fail-closed, không wrap.
        assert_eq!(window.read32(u64::MAX - 1), 0);
        assert!(window.take_faults() >= 1);
    }

    #[test]
    fn lech_can_tinh_dung_mot_fault() {
        let bar = Bar::new();
        let region = bar.region();
        let mut window = BarWindow::identity(&region);
        let base = region.base() as u64;
        // `MmioRegion` từ chối căn lề tự nhiên ⇒ `BarWindow` đếm fault và trả 0.
        assert_eq!(window.read32(base + 2), 0, "u32 tại offset lẻ");
        assert_eq!(window.faults(), 1);
        assert_eq!(window.read16(base + 1), 0, "u16 tại offset lẻ");
        assert_eq!(window.faults(), 2);
        window.write32(base + 2, 0);
        assert_eq!(window.faults(), 3);
        // Cùng địa chỉ nhưng truy cập 8 bit là hợp lệ ⇒ **không** fault.
        let before = window.faults();
        assert_eq!(window.read8(base + 2), 0);
        assert_eq!(window.faults(), before);
    }

    #[test]
    fn dich_pa_khac_va_cua_so() {
        let bar = Bar::new();
        let region = bar.region();
        // PA gốc của BAR khác VA của cửa sổ (đúng thực tế `pcidrv::claim`): `Transport` giữ PA
        // `0x1000_0000`, cửa sổ VA là bộ đệm host ⇒ `addr = PA + off` phải chạm `mem[off]`.
        let bar_pa = 0x1000_0000u64;
        let mut window = BarWindow::new(&region, bar_pa);
        window.write8(bar_pa + 7, 0x5A);
        window.write16(bar_pa + 8, 0x00FF);
        assert_eq!(window.read8(bar_pa + 7), 0x5A);
        assert_eq!(window.read16(bar_pa + 8), 0x00FF);
        assert_eq!(window.faults(), 0);
        // Địa chỉ **dưới** PA gốc và **quá** cửa sổ đều bị từ chối.
        assert_eq!(window.read8(bar_pa - 1), 0);
        assert_eq!(window.read8(bar_pa + 64), 0);
        assert_eq!(window.faults(), 2);
    }

    #[test]
    fn fence_va_notify_dung_layout() {
        let bar = Bar::new();
        let region = bar.region();
        let mut window = BarWindow::identity(&region);
        let base = region.base() as u64;
        // `fence` = rào SeqCst, không panic, không đổi state.
        window.fence();
        assert_eq!(window.faults(), 0);
        // `notify` mặc định = ghi 16 bit index queue (spec §4.1.4.5) tại cửa sổ thông báo.
        window.notify(base + 16, 1);
        assert_eq!(window.read16(base + 16), 1);
        window.notify(base + 16, 0);
        assert_eq!(window.read16(base + 16), 0);
        assert_eq!(window.faults(), 0);
        // `notify` ngoài cửa sổ cũng fail-closed **có đếm** (không panic).
        window.notify(base + 64, 3);
        assert_eq!(window.faults(), 1);
    }
}
