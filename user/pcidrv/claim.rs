// SPDX-License-Identifier: MIT OR Apache-2.0
//! `claim` / `attach` / `line` — ba bước ABI mà driver PCI W9 cần, **không** hardcode PA.
//!
//! # `claim(bdf)` — chuỗi 3 invocation (thứ tự là hợp đồng, `D2-274` §2)
//!
//! 1. `Untyped.Retype(pci_mmio, Frame, size_bits)` → ô đích `dst` (`a1 = dst`) — Frame **2 MiB**
//!    cấp **tuần tự** theo watermark PA của Untyped (`D2-99(f)`: KHÔNG chọn offset);
//! 2. `Frame.GetAddress(dst)` → **PA thật** của vùng MMIO (`KT-420e`) — thay cho hằng PA nền tảng;
//! 3. `Frame.Map(dst, self_vspace, va, R|W|U|DEVICE)` → cửa sổ ở `va` của **chính** tiến trình.
//!
//! Trả [`Claimed`] `{ pa, va, frame_slot, size_bits }`. Cờ Device là **bắt buộc** (BAR là MMIO):
//! `R|W|DEVICE|U`; **không** bao giờ `X` (Device + `X` ⇒ kernel trả `WxViolation` 4 — `KT-56`).
//!
//! # `attach(bdf)` — `IOSpace` cho DMA (`KT-419b`)
//!
//! 1. `Untyped.Retype(ram_untyped, IOSpace, 0)` → ô `ios_slot`;
//! 2. `IOSpace.Attach(ios_slot, bdf.encode())` → `a1 = domain` (0..=3, **chỉ để chẩn đoán**: quyền
//!    luôn là cap `IOSpace`).
//!
//! Nền tảng **không** có IOMMU ⇒ kernel trả `NotSupported` 18 — driver dừng đường DMA (0 `Ok` giả).
//!
//! # `line(bdf, vector)` — chuẩn bị `KT-419c` `GetMsi`
//!
//! `IrqControl.GetMsi(irq_ctrl, <msi_request = BDF>, vector)` → `a1 = irq_handler_slot`. `KT-419e`
//! (`D2-273`) đã có contract 3 tham số; ở đây chỉ **gọi** đúng chữ ký, không mở ABI mới.
//!
//! # Vì sao `dst`/`va`/`ios_slot` do **caller** chọn
//!
//! Driver quyết định ô CPTR nào của mình dùng (không đè cap khác) và `va` trong cửa sổ user của
//! mình. `pcidrv` **không** giữ bảng ô toàn cục — tránh hai driver cùng ghi một ô.

use crate::cap::BootCaps;
use crate::error::DriverError;
use crate::invoke::{
    map_err, Invoke, ATTACH, GET_ADDRESS, GET_MSI, MAP, MAPIO, MAP_DEVICE, MAP_READ, MAP_USER,
    MAP_WRITE, RETYPE, SIZE_BITS_2M, UNMAPIO,
};
use crate::scan::Bdf;

/// Kết quả `claim`: vùng MMIO **đã** map vào VSpace của tiến trình.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Claimed {
    /// PA **thật** của Frame (từ `Frame.GetAddress` — không hardcode).
    pub pa: u64,
    /// VA trong VSpace của chính tiến trình (nơi BAR được map).
    pub va: u64,
    /// Ô CPTR giữ cap `Frame` (để `Frame.Unmap`/`Revoke` sau này).
    pub frame_slot: u64,
    /// `size_bits` của Frame (12/21) — caller phải biết để kiểm biên.
    pub size_bits: u64,
}

/// Cờ `Frame.Map` cho MMIO của một BAR: `R | W | U | DEVICE` (**không** `X`).
pub const BAR_FLAGS: u64 = MAP_READ | MAP_WRITE | MAP_USER | MAP_DEVICE;

/// `id` của `ObjType::Frame` theo `spec/abi.toml [object]` — **sinh từ spec**, không chép số.
fn object_id(name: &str) -> u64 {
    let mut i = 0;
    while i < vifast_abi::CORE_OBJECTS.len() {
        if vifast_abi::CORE_OBJECTS[i].0.len() == name.len() {
            let want = name.as_bytes();
            let got = vifast_abi::CORE_OBJECTS[i].0.as_bytes();
            let mut j = 0;
            let mut same = true;
            while j < want.len() {
                if got[j] != want[j] {
                    same = false;
                    break;
                }
                j += 1;
            }
            if same {
                return vifast_abi::CORE_OBJECTS[i].1 as u64;
            }
        }
        i += 1;
    }
    0
}

/// `Untyped.Retype` cấp một object vào ô `dst`; trả ô đích mà kernel báo (`a1`).
fn retype<I: Invoke>(
    inv: &mut I,
    untyped_slot: u16,
    type_name: &str,
    size_bits: u64,
    dst: u64,
) -> Result<u64, DriverError> {
    let ty = object_id(type_name);
    if ty == 0 {
        return Err(DriverError::NotSupported);
    }
    // `params = ["untyped", "type", "size_bits", "flags"]` — 4 MR.
    let (_, slot) = inv
        .invoke(u64::from(untyped_slot), RETYPE, [dst, ty, size_bits, 0])
        .map_err(map_err)?;
    Ok(slot)
}

/// `claim` — xem đầu tệp. `Err(NotSupported)` **trước** mọi invocation nếu thiếu cap
/// (`BootCaps::require_claim`) hoặc nền tảng không cấp Frame/không có IOMMU.
pub fn claim<I: Invoke>(
    inv: &mut I,
    caps: &BootCaps,
    bdf: Bdf,
    va: u64,
    dst: u64,
    size_bits: u64,
) -> Result<Claimed, DriverError> {
    caps.require_claim()?;
    if size_bits != SIZE_BITS_2M && size_bits != crate::invoke::SIZE_BITS_4K {
        return Err(DriverError::InvalidArgument);
    }
    if !va.is_multiple_of(1u64 << size_bits) {
        return Err(DriverError::Alignment);
    }
    // (1) Frame từ Untyped **Device** (`pci_mmio`) — PA tuần tự theo watermark, không chọn offset.
    let frame_slot = retype(inv, caps.pci_mmio, "Frame", size_bits, dst)?;
    // (2) PA thật của Frame (`Frame.GetAddress`, `KT-420e`) — 0 MR.
    let pa = match inv.invoke(frame_slot, GET_ADDRESS, [0; 4]) {
        Ok((_, pa)) => pa,
        Err(code) => {
            // Không có PA ⇒ không được map (fail-closed); trả mã ABI gốc (1/2/3/18).
            return Err(DriverError::from_abi(code));
        }
    };
    // (3) Map vào **VSpace của chính mình** (`self_vspace`), cờ Device RW U.
    let (_, _) = inv
        .invoke(
            frame_slot,
            MAP,
            [u64::from(caps.self_vspace), va, BAR_FLAGS, 0],
        )
        .map_err(map_err)?;
    // `bdf` chưa dùng ở bước này (BAR nằm trong Frame của cửa sổ MMIO); giữ tham số để API đọc
    // được *thiết bị nào* đang claim (log/evidence) mà không cần bảng ngoài.
    let _ = bdf;
    Ok(Claimed {
        pa,
        va,
        frame_slot,
        size_bits,
    })
}

/// `attach` — dựng `IOSpace` từ `ram_untyped` rồi `IOSpace.Attach(bdf)`; trả `domain` (chẩn đoán).
pub fn attach<I: Invoke>(
    inv: &mut I,
    caps: &BootCaps,
    bdf: Bdf,
    ios_slot: u64,
) -> Result<u64, DriverError> {
    caps.require_claim()?;
    // `IOSpace` tiêu **0 byte** arena (bảng IOVA 816 B nằm trong `Machine` — `KT-419b`), nên
    // `size_bits = 0`.
    let ios = retype(inv, caps.ram_untyped, "IOSpace", 0, ios_slot)?;
    let (_, domain) = inv
        .invoke(ios, ATTACH, [bdf.encode(), 0, 0, 0])
        .map_err(map_err)?;
    Ok(domain)
}

/// **`KT-456`** — cờ `Frame.MapIo`: `R | W` (cùng bit với `Frame.Map`; **không** `U`/`Device` —
/// bảng IOVA không phải PTE của VSpace).
pub const IO_RW: u64 = MAP_READ | MAP_WRITE;

/// **`KT-456`** — `Frame.MapIo(frame, ios_slot, iova, flags)`: map **cả** khung `Frame` vào bảng
/// IOVA của `IOSpace` ở ô `ios_slot` tại `iova`. `iova` do **caller** chọn và phải căn
/// `1 << size_bits` của Frame (4 KiB cho arena DMA của driver) — driver chọn IOVA **khác PA**
/// khi IOMMU có mặt (DMA qua dịch địa chỉ thật).
///
/// MR0 = cap `IOSpace` (phải có `RIGHT_WRITE`), MR1 = `iova`, MR2 = `flags` — đúng
/// `[method_signature."Frame.MapIo"]` của `spec/abi.toml`.
pub fn map_io<I: Invoke>(
    inv: &mut I,
    ios_slot: u64,
    frame_slot: u64,
    iova: u64,
    flags: u64,
) -> Result<(), DriverError> {
    inv.invoke(frame_slot, MAPIO, [ios_slot, iova, flags, 0])
        .map(|_| ())
        .map_err(map_err)
}

/// **`KT-456`** — `Frame.UnmapIo(frame, ios_slot, iova)`: gỡ mapping tại `iova` của **đúng**
/// `frame` (sai chủ ⇒ `InvalidCapability` 1). MR0 = cap `IOSpace`, MR1 = `iova`.
pub fn unmap_io<I: Invoke>(
    inv: &mut I,
    ios_slot: u64,
    frame_slot: u64,
    iova: u64,
) -> Result<(), DriverError> {
    inv.invoke(frame_slot, UNMAPIO, [ios_slot, iova, 0, 0])
        .map(|_| ())
        .map_err(map_err)
}

/// `line` — `IrqControl.GetMsi(bdf, vector)`; trả ô cap `IrqHandler` do kernel cấp (`a1`).
pub fn line<I: Invoke>(
    inv: &mut I,
    caps: &BootCaps,
    bdf: Bdf,
    vector: u64,
) -> Result<u64, DriverError> {
    caps.require_irq()?;
    // `params = ["irq_control", "msi_request", "vector"]` — `msi_request` = BDF (16 bit thấp).
    let (_, handler) = inv
        .invoke(
            u64::from(caps.irq_ctrl),
            GET_MSI,
            [bdf.encode(), vector, 0, 0],
        )
        .map_err(map_err)?;
    Ok(handler)
}

// ---------------------------------------------------------------------------------------------
// Test host — `Invoke` giả ghi lại chuỗi invocation (0 syscall thật)
// ---------------------------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;
    use std::vec::Vec;

    /// Invocation giả: ghi `(cap, method, args)` **theo thứ tự** và trả kịch bản đã xếp sẵn
    /// (`VecDeque`). Nhờ vậy ca test chứng minh **đúng chuỗi** `Retype → GetAddress → Map` chứ
    /// không chỉ "có 3 lần gọi": `Untyped.Retype` và `Frame.Map` **cùng** method 0, nên phân biệt
    /// bằng thứ tự là cách duy nhất đúng.
    struct FakeInvoke {
        calls: Vec<(u64, u32, [u64; 4])>,
        script: VecDeque<Result<(u64, u64), u64>>,
    }

    impl FakeInvoke {
        fn new(script: Vec<Result<(u64, u64), u64>>) -> Self {
            Self {
                calls: Vec::new(),
                script: script.into_iter().collect(),
            }
        }
    }

    impl Invoke for FakeInvoke {
        fn invoke(&mut self, cap: u64, method: u32, args: [u64; 4]) -> Result<(u64, u64), u64> {
            self.calls.push((cap, method, args));
            self.script.pop_front().unwrap_or(Ok((0, 0)))
        }
    }

    /// (5) **Map device**: `claim` đi **đúng thứ tự** `Retype → GetAddress → Map`, cờ
    /// `R|W|U|DEVICE` (**không** `X`), `va`/`self_vspace` đúng tham số, và PA trả về **là** PA mà
    /// `Frame.GetAddress` trả (không phải hằng số).
    #[test]
    fn claim_map_device_dung_thu_tu_va_co() {
        let mut inv = FakeInvoke::new(std::vec![
            Ok((0, 40)),          // Retype ⇒ ô đích 40
            Ok((0, 0x4000_0000)), // GetAddress ⇒ PA
            Ok((0, 0)),           // Map
        ]);
        let caps = BootCaps::new(35, 36, 37, 38, 39);
        let bdf = Bdf::new(0, 6, 0).expect("bdf");
        let out = claim(&mut inv, &caps, bdf, 0x5000_0000, 40, SIZE_BITS_2M).expect("claim");
        assert_eq!(out.pa, 0x4000_0000, "PA lấy từ Frame.GetAddress");
        assert_eq!(out.va, 0x5000_0000);
        assert_eq!(out.frame_slot, 40);
        assert_eq!(out.size_bits, 21);
        assert_eq!(inv.calls.len(), 3, "đúng 3 invocation");
        // (1) Retype trên `pci_mmio` (39): type = id Frame, size_bits = 21, dst = 40.
        let (cap, method, args) = inv.calls[0];
        assert_eq!((cap, method), (39, RETYPE));
        assert_eq!(args[0], 40, "MR0 = ô đích");
        assert_eq!(args[1], object_id("Frame"), "MR1 = id Frame (sinh từ spec)");
        assert_eq!(args[2], SIZE_BITS_2M);
        // (2) GetAddress trên **ô vừa cấp** (kernel trả `a1` = 40), 0 MR.
        let (cap, method, args) = inv.calls[1];
        assert_eq!((cap, method), (40, GET_ADDRESS));
        assert_eq!(args, [0; 4]);
        // (3) Map: MR0 = self_vspace (35), MR1 = va, MR2 = R|W|U|DEVICE.
        let (cap, method, args) = inv.calls[2];
        assert_eq!((cap, method), (40, MAP));
        assert_eq!(args[0], 35, "MR0 = VSpace của chính mình");
        assert_eq!(args[1], 0x5000_0000);
        assert_eq!(args[2], BAR_FLAGS);
        assert_eq!(
            args[2] & crate::invoke::MAP_DEVICE,
            crate::invoke::MAP_DEVICE,
            "BAR là MMIO ⇒ buộc cờ Device"
        );
        assert_eq!(
            args[2] & (1 << 2),
            0,
            "Device **cấm** cờ X (WxViolation 4 ở kernel)"
        );
    }

    /// (6) **Fail-closed**: `GetAddress` lỗi ⇒ `claim` trả **đúng** mã ABI, **0** lần `Map`
    /// (không map khi chưa biết PA); `Attach`/`GetMsi` lỗi 18 ⇒ `NotSupported`.
    #[test]
    fn claim_getaddress_loi_thi_khong_map_va_fail_closed() {
        let bdf = Bdf::new(0, 6, 0).expect("bdf");
        let caps = BootCaps::new(35, 36, 37, 38, 39);

        let mut inv = FakeInvoke::new(std::vec![Ok((0, 40)), Err(18)]);
        let err = claim(&mut inv, &caps, bdf, 0x5000_0000, 40, SIZE_BITS_2M)
            .expect_err("GetAddress lỗi 18 ⇒ claim lỗi");
        assert_eq!(err, DriverError::NotSupported);
        assert_eq!(err.code(), 18);
        assert_eq!(inv.calls.len(), 2, "Retype + GetAddress, **0** Map");
        assert_eq!(inv.calls[1].1, GET_ADDRESS);

        // Lỗi khác (cap chết) giữ **nguyên** mã ABI thay vì gộp thành 18.
        let mut inv = FakeInvoke::new(std::vec![Ok((0, 40)), Err(1)]);
        assert_eq!(
            claim(&mut inv, &caps, bdf, 0x5000_0000, 40, SIZE_BITS_2M).unwrap_err(),
            DriverError::InvalidCapability
        );

        // `IOSpace.Attach` không có IOMMU ⇒ NotSupported 18 (Retype IOSpace rồi Attach lỗi).
        let mut inv = FakeInvoke::new(std::vec![Ok((0, 41)), Err(18)]);
        assert_eq!(
            attach(&mut inv, &caps, bdf, 41).unwrap_err(),
            DriverError::NotSupported,
            "nền tảng không có IOMMU ⇒ NotSupported"
        );
        assert_eq!(inv.calls[1].1, ATTACH);
        assert_eq!(inv.calls[1].2[0], bdf.encode(), "MR0 = BDF (16 bit)");

        // `line` khi **không** có cap `irq_ctrl` ⇒ 18 và **0** invocation.
        let no_irq = BootCaps::new(35, 36, crate::cap::BOOT_CAP_NONE, 38, 39);
        let mut inv = FakeInvoke::new(std::vec![]);
        assert_eq!(
            line(&mut inv, &no_irq, bdf, 0x31).unwrap_err(),
            DriverError::NotSupported
        );
        assert!(inv.calls.is_empty());
        // `line` khi có cap ⇒ gọi `GetMsi(irq_ctrl=37, [bdf, vector, 0, 0])`.
        let mut inv = FakeInvoke::new(std::vec![Ok((0, 42))]);
        assert_eq!(line(&mut inv, &caps, bdf, 0x31).expect("GetMsi"), 42);
        assert_eq!(inv.calls[0], (37, GET_MSI, [bdf.encode(), 0x31, 0, 0]));

        // `claim` cũng **không** gọi kernel khi thiếu cap (`pci_mmio` = 0xFFFF).
        let mut inv = FakeInvoke::new(std::vec![]);
        let no_mmio = BootCaps::new(35, 36, 37, 38, crate::cap::BOOT_CAP_NONE);
        assert_eq!(
            claim(&mut inv, &no_mmio, bdf, 0x5000_0000, 40, SIZE_BITS_2M).unwrap_err(),
            DriverError::NotSupported
        );
        assert!(inv.calls.is_empty(), "thiếu cap ⇒ 0 invocation");

        // `va` lệch căn cỡ Frame ⇒ `Alignment` **trước** mọi invocation.
        let mut inv = FakeInvoke::new(std::vec![]);
        assert_eq!(
            claim(&mut inv, &caps, bdf, 0x5000_1000, 40, SIZE_BITS_2M).unwrap_err(),
            DriverError::Alignment
        );
        assert!(inv.calls.is_empty(), "lệch căn ⇒ 0 invocation");
    }
}
