// SPDX-License-Identifier: MIT OR Apache-2.0
//! **Cap boot** mà driver PCI cần — đọc từ `BootCapLayout` **v3** (`boot_abi = 3`) của chính tiến
//! trình, **không** hardcode PA/ô cap của nền tảng.
//!
//! Năm ô này là hợp đồng ABI với kernel (`spec/abi.toml [boot_caps.self]`, `D2-274` §2):
//! `self_vspace = 35`, `ram_untyped = 36`, `irq_ctrl = 37`, `pci_ecam = 38`, `pci_mmio = 39`.
//! Ảnh/nền tảng **không** cấp cap nào trong số đó ghi `0xFFFF` (sentinel vắng) — driver đọc
//! [`BootCaps::present`] và **dừng** (fail-closed) thay vì đoán ô cap.
//!
//! Giá trị do chương trình U-mode truyền vào (nó giữ bản sao hằng `proc_abi.rs` — hai bên canh
//! bởi `v2/tools/check-boot-abi.py`); ở đây **không** chép số của `proc_abi.rs` (U-mode không
//! link crate kernel — `D2-11`).

use crate::error::DriverError;

/// `BOOT_CAP_NONE` — sentinel "vắng" của một ô cap boot (`BootCapLayout` v3, `0xFFFF`).
pub const BOOT_CAP_NONE: u16 = 0xFFFF;

/// Năm ô cap hạ tầng PCI của tiến trình (đúng thứ tự `BOOT_CAPS_SELF_ORDER` của `gen.py`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BootCaps {
    /// Ô cap `VSpace` của **chính** tác vụ (`MR0` của `Frame.Map`) — `35`.
    pub self_vspace: u16,
    /// Ô cap `Untyped` **RAM** độc lập của driver (nguồn `Untyped.Retype`) — `36`.
    pub ram_untyped: u16,
    /// Ô cap `IrqControl` (`GetLine`/`GetMsi`) — `37`.
    pub irq_ctrl: u16,
    /// Ô cap `Frame` 2 MiB của ECAM — `38`.
    pub pci_ecam: u16,
    /// Ô cap `Untyped` **Device** phủ cửa sổ PA MMIO PCI — `39`.
    pub pci_mmio: u16,
}

impl BootCaps {
    /// Dựng từ 5 ô (thường là bản sao hằng `proc_abi.rs` ở chương trình — xem đầu tệp).
    pub const fn new(
        self_vspace: u16,
        ram_untyped: u16,
        irq_ctrl: u16,
        pci_ecam: u16,
        pci_mmio: u16,
    ) -> Self {
        Self {
            self_vspace,
            ram_untyped,
            irq_ctrl,
            pci_ecam,
            pci_mmio,
        }
    }

    /// `true` ⇔ ô đó **có** cap (khác sentinel `0xFFFF`).
    pub const fn has(slot: u16) -> bool {
        slot != BOOT_CAP_NONE
    }

    /// Kiểm **trước** khi chạm phần cứng: quét ECAM cần [`Self::pci_ecam`]; `claim` cần
    /// [`Self::ram_untyped`] + [`Self::self_vspace`]; MMIO cần [`Self::pci_mmio`]; IRQ cần
    /// [`Self::irq_ctrl`].
    ///
    /// Trả đúng **ô đầu tiên** thiếu, dưới dạng [`DriverError::NotSupported`] (nền tảng không cấp
    /// cap đó — fail-closed, `D2-53` Q11: cấm `Ok` giả).
    pub const fn require_scan(self) -> Result<(), DriverError> {
        if !Self::has(self.pci_ecam) {
            return Err(DriverError::NotSupported);
        }
        Ok(())
    }

    /// Như [`Self::require_scan`] nhưng cho đường `claim` (Retype + Map vào VSpace của mình, rồi
    /// map BAR qua cửa sổ Device).
    pub const fn require_claim(self) -> Result<(), DriverError> {
        if !Self::has(self.ram_untyped) || !Self::has(self.self_vspace) {
            return Err(DriverError::NotSupported);
        }
        if !Self::has(self.pci_mmio) {
            return Err(DriverError::NotSupported);
        }
        Ok(())
    }

    /// Như [`Self::require_scan`] nhưng cho đường IRQ (`GetLine`/`GetMsi`).
    pub const fn require_irq(self) -> Result<(), DriverError> {
        if !Self::has(self.irq_ctrl) {
            return Err(DriverError::NotSupported);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ca âm **thiếu cap**: ô `0xFFFF` (app thường, `a64`/`x64`) ⇒ `NotSupported` **trước** mọi
    /// lần gọi kernel; ô đủ ⇒ `Ok`.
    #[test]
    fn thieu_cap_tra_not_supported_truoc_khi_goi() {
        // App **thường** (`u1a`/`shell`): chỉ có 3 cap self ⇒ cả 5 ô PCI là `0xFFFF`.
        let ordinary = BootCaps::new(
            BOOT_CAP_NONE,
            BOOT_CAP_NONE,
            BOOT_CAP_NONE,
            BOOT_CAP_NONE,
            BOOT_CAP_NONE,
        );
        assert_eq!(ordinary.require_scan(), Err(DriverError::NotSupported));
        assert_eq!(ordinary.require_claim(), Err(DriverError::NotSupported));
        assert_eq!(ordinary.require_irq(), Err(DriverError::NotSupported));
        // `a64`/`x64` (`KT-420f`) — cùng bố cục, vẫn `0xFFFF` ⇒ fail-closed y nguyên.
        assert!(!BootCaps::has(BOOT_CAP_NONE));
        assert!(BootCaps::has(0));
        // Driver PCI đầy đủ (riscv64): 5 ô `35..39` ⇒ cả ba đường mở.
        let full = BootCaps::new(35, 36, 37, 38, 39);
        assert_eq!(full.require_scan(), Ok(()));
        assert_eq!(full.require_claim(), Ok(()));
        assert_eq!(full.require_irq(), Ok(()));
        // Thiếu **một** ô giữa: `claim` đóng (không "gần đủ").
        let no_mmio = BootCaps::new(35, 36, 37, 38, BOOT_CAP_NONE);
        assert_eq!(no_mmio.require_scan(), Ok(()), "scan chỉ cần ECAM");
        assert_eq!(no_mmio.require_claim(), Err(DriverError::NotSupported));
        assert_eq!(
            DriverError::NotSupported.code(),
            18,
            "NotSupported = 18 (spec)"
        );
    }
}
