// SPDX-License-Identifier: MIT OR Apache-2.0
//! Kênh **invocation** của driver — một trait, hai impl: [`SysInvoke`] (gọi `ecall` thật qua shim
//! `vifast_user_abi::call`, `D2-97`: `label` = method) và **impl giả** trong test host.
//!
//! Vì sao phải có trait: phần *logic* của driver (thứ tự `Retype → GetAddress → Map`, cờ
//! `device/RW/U`, chiếu lỗi) là thứ dễ sai nhất và phải kiểm được **trên host** — không thể chạy
//! QEMU cho từng ca. Nhờ trait, test host chứng minh **chuỗi thứ tự** và **tham số** đúng ABI mà
//! 0 dòng `unsafe`/0 syscall thật.
//!
//! Cap được gọi = **số ô CPTR** (`u64`) như `MR0` của `Frame.Map`/`Untyped.Retype`: kernel đọc
//! CPTR theo cspace của caller, không cần con trỏ cap.

use vifast_abi::{
    FRAME_GETADDRESS, FRAME_MAP, FRAME_MAPIO, FRAME_UNMAPIO, IOSPACE_ATTACH, IRQCONTROL_GETMSI,
    UNTYPED_RETYPE,
};
use vifast_user_abi::call;

use crate::error::DriverError;

/// Một invocation: gọi **method** trên cap ở ô CPTR `cap`, `args` = `MR0..MR3`.
///
/// Kết quả `Ok((a0, a1))` (giá trị trả của method nằm ở `a1` theo hợp đồng `spec/abi.toml`,
/// cùng khuôn `Untyped.Retype` trả slot đích); `Err(code)` = **mã ABI** của kernel.
pub trait Invoke {
    /// Gọi `method` trên cap ô `cap` với `args`; trả `(a0, a1)` hoặc mã lỗi ABI.
    fn invoke(&mut self, cap: u64, method: u32, args: [u64; 4]) -> Result<(u64, u64), u64>;
}

/// Impl thật cho U-mode riscv64: `label` = method, `length` = 0..4 (tham số nào khác 0 mới tính —
/// `spec/abi.toml`: `params` của method quyết định số MR mà kernel đọc).
#[derive(Clone, Copy, Debug, Default)]
pub struct SysInvoke;

impl SysInvoke {
    /// `MessageInfo` của invocation: `label = method`, `caps = 0`, `no_reply = false`,
    /// `length = số MR có nghĩa`.
    const fn info(method: u32, len: usize) -> u64 {
        // `INFO_LENGTH_SHIFT = 28`; `INFO_LABEL_BITS = 20` (shim ABI, `runtime/lib.rs`).
        ((len as u64) << vifast_user_abi::INFO_LENGTH_SHIFT) | method as u64
    }
}

impl Invoke for SysInvoke {
    fn invoke(&mut self, cap: u64, method: u32, args: [u64; 4]) -> Result<(u64, u64), u64> {
        // `length` = số MR **liên tiếp khác 0 tính từ đầu** (giống cách U-mode khác gọi
        // invocation): kernel kiểm `length` theo chữ ký nên thừa MR là `InvalidArgument`.
        let mut len = 0usize;
        while len < 4 && args[len] != 0 {
            len += 1;
        }
        let out = call(cap, Self::info(method, len), args);
        // `call` trả `[a0, a1, …]`; mã lỗi nằm ở `a0` khi `a1` mang giá trị trả (khuôn `KT-419e`).
        if out[0] != 0 {
            return Err(out[0]);
        }
        Ok((out[0], out[1]))
    }
}

// ---------------------------------------------------------------------------------------------
// Bảng method — **sinh từ spec** (`vifast_abi`), không chép số tay (`D2-11`)
// ---------------------------------------------------------------------------------------------

/// `Untyped.Retype` — method 0 của object `Untyped`.
pub const RETYPE: u32 = UNTYPED_RETYPE;
/// `Frame.GetAddress` — method 2 của object `Frame` (**ĐÃ CÀI** ở `KT-420e`, `D2-274` Q4).
pub const GET_ADDRESS: u32 = FRAME_GETADDRESS;
/// `Frame.Map` — method 0 của object `Frame`.
pub const MAP: u32 = FRAME_MAP;
/// `IOSpace.Attach` — method 1 của object `IOSpace` (`KT-419b`).
pub const ATTACH: u32 = IOSPACE_ATTACH;
/// **`KT-456`** — `Frame.MapIo` — method 3 của object `Frame` (map Frame vào bảng IOVA; MR0 =
/// cap `IOSpace`, MR1 = `iova`, MR2 = cờ). Id **sinh từ `spec/abi.toml`** (`D2-11`).
pub const MAPIO: u32 = FRAME_MAPIO;
/// **`KT-456`** — `Frame.UnmapIo` — method 4 của object `Frame` (MR0 = cap `IOSpace`, MR1 =
/// `iova`); dùng cho ca âm của phép kiểm bảo vệ DMA.
pub const UNMAPIO: u32 = FRAME_UNMAPIO;
/// `IrqControl.GetMsi` — method 1 của object `IrqControl` (`KT-419c`; `line()` chuẩn bị đường này).
pub const GET_MSI: u32 = IRQCONTROL_GETMSI;

// ---------------------------------------------------------------------------------------------
// Hằng cờ/loại **dùng chung với kernel** — lấy từ spec, không chép số
// ---------------------------------------------------------------------------------------------

/// `size_bits` của Frame 4 KiB (`Untyped.Retype`).
pub const SIZE_BITS_4K: u64 = 12;
/// `size_bits` của Frame 2 MiB — **đơn vị cấp của `pci_mmio`/`pci_ecam`** (`D2-274` §2).
pub const SIZE_BITS_2M: u64 = 21;
/// Bit cờ `Frame.Map`: `R`.
pub const MAP_READ: u64 = 1 << 0;
/// Bit cờ `Frame.Map`: `W`.
pub const MAP_WRITE: u64 = 1 << 1;
/// Bit cờ `Frame.Map`: `U` (mapping U-mode).
pub const MAP_USER: u64 = 1 << 3;
/// Bit cờ `Frame.Map`: `device` (MMIO — cấm `X`, `KT-56`).
pub const MAP_DEVICE: u64 = 1 << 4;

/// Chiếu mã lỗi ABI của một invocation về [`DriverError`] (mã lạ ⇒ `NotSupported`, fail-closed).
pub fn map_err(code: u64) -> DriverError {
    DriverError::from_abi(code)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Bảng method phải **đúng** `spec/abi.toml` (sinh qua `vifast_abi`) — sai một số là
    /// `NotSupported` 18 im lặng ở ảnh thật.
    #[test]
    fn method_va_co_sinh_tu_spec() {
        assert_eq!(RETYPE, 0);
        assert_eq!(MAP, 0);
        assert_eq!(GET_ADDRESS, 2, "Frame.GetAddress = method 2");
        assert_eq!(ATTACH, 1, "IOSpace.Attach = method 1");
        assert_eq!(GET_MSI, 1, "IrqControl.GetMsi = method 1");
        assert_eq!(SIZE_BITS_2M, 21);
        assert_eq!(MAP_READ | MAP_WRITE | MAP_USER | MAP_DEVICE, 0b0001_1011);
        assert_eq!(map_err(18), DriverError::NotSupported);
        assert_eq!(map_err(1), DriverError::InvalidCapability);
        assert_eq!(
            map_err(9999),
            DriverError::NotSupported,
            "mã lạ ⇒ fail-closed"
        );
    }
}
