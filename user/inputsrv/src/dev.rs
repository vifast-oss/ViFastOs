// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-423c`** — chặng **PCI + DMA** của `inputsrv`: tìm `virtio-input`, `claim` BAR, cấp **Frame
//! 2 MiB** cho virtqueue, và dựng cửa sổ `BarWindow`/`DmaArena` của `vifast-virtio-u`.
//!
//! # Chuỗi (đúng thứ tự ABI, `D2-274` §2, `D2-275` Q5)
//!
//! ```text
//! (38) pci_ecam  ── GetAddress ─► PA thật ── Map(device,RW,U) ─► MmioRegion 2 MiB ─► Ecam
//!        └─► find(0x1af4:0x1052|0x1012, class 09:00:00) ─► probe_assigned ─► PciReport
//! (39) pci_mmio  ── Retype(Frame,21) ─► GetAddress ─► Map(device,RW,U) ─► claim (BAR)
//!        └─► bind_bar: BAR phải nằm **trong** khung 2 MiB vừa claim (watermark `D2-99(f)` không
//!            cho chọn offset) rồi dịch `PciReport` về gốc khung ⇒ `BarWindow`/`Transport` trỏ
//!            đúng PA của BAR
//! (36) ram_untyped ── Retype(Frame,21) ─► map_from_cap(vspace, frame, va, 2 MiB) ─► token DMA
//! (36) ram_untyped ── Retype(IOSpace,0) ─► IOSpace.Attach(bdf) ─► **tuỳ chọn** (ảnh `rv` không IOMMU)
//! ```
//!
//! # Vì sao **không** hardcode BDF/PA/object id
//!
//! * BDF: QEMU `riscv64` gán slot theo thứ tự `-device` ⇒ quét ECAM ([`find`]).
//! * PA: kernel trả qua `Frame.GetAddress`/`DmaRegion::map_from_cap` (`D2-274` Q4 — chặn
//!   soundness `from_frame`).
//! * Object `Frame`: [`FRAME_OBJECT`] tra **từ `spec`** (`vifast_abi::CORE_OBJECTS`), không chép
//!   số `11` (`D2-11`).
//!
//! # U-mode ⇄ kernel
//!
//! Mọi invocation đi qua [`vifast_pcidrv::Invoke`] (một trait, hai impl: `SysInvoke` thật và impl
//! giả trong host test) ⇒ **kiểm được thứ tự + tham số** của cả chuỗi trên host, 0 syscall thật.

use vifast_abi::{CORE_OBJECTS, UNTYPED_RETYPE};
use vifast_pcidrv::cap::BootCaps;
use vifast_pcidrv::claim::{Claimed, BAR_FLAGS};
use vifast_pcidrv::invoke::{Invoke, GET_ADDRESS, MAP, RETYPE};
use vifast_pcidrv::scan::{Bdf, Match};
use vifast_pcidrv::{DriverError, Ecam};
use vifast_user_abi::dma::{DmaBuf, DmaRegion};
use vifast_user_abi::mmio::MmioRegion;
use vifast_virtio::input::is_virtio_input;
use vifast_virtio::pci::{PciCfg, VirtioKind, CFG_VENDOR_ID, VENDOR_VIRTIO};
use vifast_virtio::pcibus::{probe_assigned, PciReport, ScanRange};
use vifast_virtio_u::{DmaArena, OpenError};

use crate::{
    SrvError, DMA_FRAME_BYTES, DMA_FRAME_SIZE_BITS, INPUT_CLASS, MAX_BAR_BYTES,
    VIRTIO_INPUT_KEYBOARD, VIRTIO_INPUT_KEYBOARD_MODERN_ONLY,
};

/// Cỡ cửa sổ ECAM mà `pcidrv`/kernel cấp (`add_boot_frame(ECAM_BASE, 21)` — 2 MiB).
pub const ECAM_BYTES: usize = 2 << 20;

/// Id object `Frame` theo `spec/abi.toml [object]` — tra **tại thời điểm biên dịch** từ
/// [`vifast_abi::CORE_OBJECTS`], không chép số (`D2-11`).
pub const FRAME_OBJECT: u64 = object_id("Frame");

// `RETYPE` của `pcidrv` phải **đúng** method `Untyped.Retype` của spec (`D2-11`): lệch một số
// là lệnh rác im lặng trên thiết bị thật.
const _: () = assert!(RETYPE == UNTYPED_RETYPE);

/// Tên → id object trong `CORE_OBJECTS`; `0` nếu spec đổi tên mà driver chưa cập nhật
/// (caller coi `0` là "không hỗ trợ" — fail-closed, không đoán id).
const fn object_id(name: &str) -> u64 {
    let mut index = 0;
    while index < CORE_OBJECTS.len() {
        if str_eq(CORE_OBJECTS[index].0, name) {
            return CORE_OBJECTS[index].1 as u64;
        }
        index += 1;
    }
    0
}

/// So hai `&str` trong `const fn` (không có `==` cho `str` ở const context).
const fn str_eq(left: &str, right: &str) -> bool {
    let (left, right) = (left.as_bytes(), right.as_bytes());
    if left.len() != right.len() {
        return false;
    }
    let mut index = 0;
    while index < left.len() {
        if left[index] != right[index] {
            return false;
        }
        index += 1;
    }
    true
}

/// Thiết bị tìm được: BDF + danh tính + class **đọc từ config space** (không phải hằng).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Found {
    /// Địa chỉ function trên bus PCI.
    pub bdf: Bdf,
    /// `vendor_id` (phải là [`VENDOR_VIRTIO`]).
    pub vendor: u16,
    /// `device_id` (`0x1052` hoặc `0x1012`).
    pub device: u16,
    /// Class code 24 bit (`0x09_0000` cho thiết bị input).
    pub class: u32,
}

/// VA + ô CPTR mà **chương trình gọi** chọn cho từng vùng (driver U-mode không giữ bảng ô toàn cục
/// — tránh hai driver cùng ghi một ô).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    /// VA map ECAM 2 MiB (cửa sổ config space).
    pub ecam_va: u64,
    /// VA map BAR (Frame 2 MiB lấy từ `pci_mmio`).
    pub bar_va: u64,
    /// VA map khung DMA 2 MiB (virtqueue + đệm sự kiện).
    pub dma_va: u64,
    /// Ô CPTR đích của `Retype(Frame,21)` cho BAR.
    pub bar_slot: u64,
    /// Ô CPTR đích của `Retype(Frame,21)` cho DMA.
    pub dma_slot: u64,
}

impl Layout {
    /// Bố cục cho một tiến trình.
    pub const fn new(ecam_va: u64, bar_va: u64, dma_va: u64, bar_slot: u64, dma_slot: u64) -> Self {
        Self {
            ecam_va,
            bar_va,
            dma_va,
            bar_slot,
            dma_slot,
        }
    }

    /// Kiểm căn lề **trước** mọi invocation: ECAM/BAR/DMA đều map bằng Frame 2 MiB
    /// (`Frame.Map` đòi `va` căn đúng cỡ Frame; kiểm sớm cho lỗi lập trình lộ ra ở `InvalidArgument`
    /// thay vì một mã ABI khó đoán).
    pub fn check(&self) -> Result<(), SrvError> {
        let align = 1u64 << DMA_FRAME_SIZE_BITS;
        if self.ecam_va == 0 || self.bar_va == 0 || self.dma_va == 0 {
            return Err(SrvError::InvalidArgument);
        }
        if !self.ecam_va.is_multiple_of(align)
            || !self.bar_va.is_multiple_of(align)
            || !self.dma_va.is_multiple_of(align)
        {
            return Err(SrvError::Alignment);
        }
        Ok(())
    }
}

/// Kết quả [`reserve`]: BAR đã `claim` + token DMA 2 MiB (virtqueue + đệm sự kiện).
///
/// Token là `!Copy` (`D2-275` Q4): đưa ngay vào [`attach_device`] — không giữ hai bản.
pub struct Reserved {
    /// BAR đã map vào VSpace của tiến trình (`pa`/`va`/ô Frame).
    pub bar: Claimed,
    /// Token DMA 2 MiB (iova = PA — ảnh `rv` không IOMMU).
    pub token: DmaBuf,
    /// PA của khung DMA (kernel trả, không phải hằng).
    pub dma_pa: u64,
}

/// Cửa **mint token DMA** — một trait, hai impl: [`SysMint`] (gọi `DmaRegion::map_from_cap` thật)
/// và impl giả trong host test (dựng token trên bộ đệm host).
///
/// Vì sao cần trait: `map_from_cap` **tự** gọi hai syscall nên không chạy được trên host; phần
/// *logic* của [`reserve`] (thứ tự, tham số, cỡ 2 MiB, kiểm `pa`) vẫn phải kiểm được (`D2-05`).
pub trait DmaMint {
    /// Mint token DMA cho `[va, va + bytes)` từ cap `Frame` ở ô `frame_cptr`
    /// (kernel tự map + trả PA). Trả `(region, pa)`.
    fn mint(
        &mut self,
        vspace_cptr: u64,
        frame_cptr: u64,
        va: usize,
        bytes: usize,
    ) -> Result<(DmaRegion, u64), SrvError>;
}

/// Impl thật: [`DmaRegion::map_from_cap`] (`KT-420g` — cửa phát hành **duy nhất** của token).
#[derive(Clone, Copy, Debug, Default)]
pub struct SysMint;

impl DmaMint for SysMint {
    fn mint(
        &mut self,
        vspace_cptr: u64,
        frame_cptr: u64,
        va: usize,
        bytes: usize,
    ) -> Result<(DmaRegion, u64), SrvError> {
        DmaRegion::map_from_cap(vspace_cptr, frame_cptr, va, bytes).map_err(SrvError::from_dma)
    }
}

/// Map ECAM 2 MiB vào VSpace của **chính** tiến trình rồi bọc [`Ecam`].
///
/// Hai invocation: `Frame.GetAddress(38)` (PA thật — không hardcode `0x3000_0000`) rồi
/// `Frame.Map(38, self_vspace, va, R|W|U|DEVICE)` (`KT-420e`; cờ `DEVICE` bắt buộc cho MMIO).
pub fn open_ecam<I: Invoke>(inv: &mut I, caps: &BootCaps, va: u64) -> Result<Ecam, SrvError> {
    caps.require_scan().map_err(SrvError::Claim)?;
    if va == 0 || !va.is_multiple_of(1 << DMA_FRAME_SIZE_BITS) {
        return Err(SrvError::Alignment);
    }
    inv.invoke(u64::from(caps.pci_ecam), GET_ADDRESS, [0; 4])
        .map_err(SrvError::from_abi)?;
    inv.invoke(
        u64::from(caps.pci_ecam),
        MAP,
        [u64::from(caps.self_vspace), va, BAR_FLAGS, 0],
    )
    .map_err(SrvError::from_abi)?;
    let at = usize::try_from(va).map_err(|_| SrvError::InvalidArgument)?;
    let region = MmioRegion::new(at, ECAM_BYTES).map_err(|_| SrvError::InvalidArgument)?;
    Ecam::new(region).map_err(SrvError::Claim)
}

/// Tìm **virtio-input** trên ECAM: `vendor 0x1af4` + device `0x1052` **hoặc** `0x1012`, **và**
/// class `09:00:00`.
///
/// Hai bộ lọc là **hai** điều kiện: id virtio-input nhưng class lạ ⇒ **không** nhận (một thiết bị
/// khác gắn cùng id là bất khả thi về lý thuyết, nhưng class mới là thứ spec định nghĩa cho
/// "input controller"); không thấy gì ⇒ [`SrvError::NotFound`] — **không** đoán BDF.
///
/// # Phạm vi id (giới hạn **có chủ đích**)
///
/// Chỉ **bàn phím** `0x1052`/`0x1012` — đúng `VirtioKind::Input` của [`vifast_virtio::pci`] (một
/// nguồn, `D2-110A`) và đúng thiết bị của ảnh QEMU (`-device virtio-keyboard-pci`). Thiết bị
/// **chuột/tablet** riêng (`0x1053`/`0x1054`) cần một biến thể `VirtioKind` mới (hoặc probe PCI
/// riêng) — quyết định đó thuộc `KT-423f` khi nối ảnh thật; bộ **giải mã** `EV_REL`/`EV_ABS`/
/// `BTN_*` ở [`crate::term`] đã sẵn sàng và được kiểm trên host bằng mô hình.
pub fn find(ecam: &Ecam, scan: ScanRange) -> Result<Found, SrvError> {
    for device in [VIRTIO_INPUT_KEYBOARD_MODERN_ONLY, VIRTIO_INPUT_KEYBOARD] {
        let want = Match::Ids {
            vendor: VENDOR_VIRTIO,
            device,
        };
        let Some(bdf) = ecam.find_in(want, scan) else {
            continue;
        };
        let (vendor, found_device, class_revision) = ecam.ids(bdf);
        if !is_virtio_input(vendor, found_device) {
            continue;
        }
        // `read32(0x08)` = revision | prog_if<<8 | subclass<<16 | class<<24 ⇒ `>> 8` = class 24 bit.
        let class = class_revision >> 8;
        if class != INPUT_CLASS {
            continue;
        }
        return Ok(Found {
            bdf,
            vendor,
            device: found_device,
            class,
        });
    }
    Err(SrvError::NotFound)
}

/// **`KT-840`** — tìm **thiết bị input thứ hai** (virtual tablet): cùng vendor + device id với
/// bàn phím (`0x1012/0x1052`) nên `find` luôn trả bàn phím; hàm này quét toàn dải, bỏ qua
/// function `except` (bàn phím) và trả function input kế tiếp. `NotFound` khi ảnh/harness chỉ
/// có một thiết bị input (fail-soft — desktop vẫn chạy không con trỏ).
pub fn find_other(ecam: &Ecam, scan: ScanRange, except: Bdf) -> Result<Found, SrvError> {
    let mut bus = 0u16;
    while bus < scan.buses {
        let mut dev = 0u8;
        while dev < scan.devices {
            let mut func = 0u8;
            while func < scan.functions {
                let bdf = Bdf::new(bus as u8, dev, func).ok_or(SrvError::InvalidArgument)?;
                let present = ecam.cfg(bdf).read16(CFG_VENDOR_ID) != 0xffff;
                // Function 0 không có ⇒ device chỉ một function (PCI §6.1) — cùng luật `scan::find`.
                let skip_rest = func == 0 && !present;
                if present && bdf != except {
                    let (vendor, device, class_revision) = ecam.ids(bdf);
                    // `read32(0x08)` ⇒ `>> 8` = class 24 bit (cùng công thức `find`).
                    let class = class_revision >> 8;
                    // **`KT-840`** — tablet QEMU mang class `09:80:00` (Input/Other, `info pci`:
                    // "Class 2432") còn bàn phím `09:00:00` ⇒ so **lớp** `0x09` (byte cao), không
                    // so đủ 3 byte như `find` (nếu không, tablet không bao giờ khớp).
                    if vendor == VENDOR_VIRTIO
                        && is_virtio_input(vendor, device)
                        && (class >> 16) == (INPUT_CLASS >> 16)
                    {
                        return Ok(Found {
                            bdf,
                            vendor,
                            device,
                            class,
                        });
                    }
                }
                if skip_rest {
                    func = scan.functions;
                } else {
                    func += 1;
                }
            }
            dev += 1;
        }
        bus += 1;
    }
    Err(SrvError::NotFound)
}

/// Đọc **toàn bộ** số đo PCI của `bdf` bằng `pcibus::probe_assigned` (`VirtioKind::Input`): bốn
/// capability virtio, BAR đã gán, cỡ BAR (mask → size), command register.
///
/// `mapped` = `|_, _| true`: kiểm "BAR nằm trong cửa sổ PA của nền tảng" là việc của **kernel**;
/// U-mode tự `claim` + map BAR nên cửa sổ đó không tồn tại ở đây. `max_bar` = [`MAX_BAR_BYTES`]
/// (BAR phải nằm gọn trong Frame 2 MiB mà `claim` cấp).
pub fn report(ecam: &Ecam, bdf: Bdf) -> Result<PciReport, SrvError> {
    let mut cfg = ecam.cfg(bdf);
    probe_assigned(&mut cfg, VirtioKind::Input, bar_mapped, MAX_BAR_BYTES)
        .map_err(|fail| SrvError::Pci(fail.stage()))
}

/// `true` cho mọi `(pa, size)` — xem [`report`].
fn bar_mapped(_pa: u64, _size: u64) -> bool {
    true
}

/// `claim` BAR: `Retype(Frame,21)` từ `pci_mmio` + `Frame.GetAddress` + `Frame.Map(device,RW,U)`.
///
/// Frame 21 vì `pcidrv::claim` cấp **một** Frame 2 MiB (đơn vị cấp của `pci_mmio` — `D2-274` §2);
/// BAR thật (16 KiB) nằm gọn trong đó.
pub fn claim_bar<I: Invoke>(
    inv: &mut I,
    caps: &BootCaps,
    bdf: Bdf,
    va: u64,
    slot: u64,
) -> Result<Claimed, SrvError> {
    if va == 0 || !va.is_multiple_of(1 << DMA_FRAME_SIZE_BITS) {
        return Err(SrvError::Alignment);
    }
    vifast_pcidrv::claim(inv, caps, bdf, va, slot, DMA_FRAME_SIZE_BITS).map_err(SrvError::Claim)
}

/// `Untyped.Retype(ram_untyped, Frame, 21)` — cấp **Frame 2 MiB liên tục** cho virtqueue; trả ô
/// CPTR của Frame.
///
/// `ram_untyped` **không** đủ 2 MiB (hết mảnh) ⇒ kernel trả `NotEnoughMemory 9` ⇒
/// [`SrvError::NoMemory`] (ca âm bắt buộc của task).
pub fn dma_frame<I: Invoke>(inv: &mut I, caps: &BootCaps, slot: u64) -> Result<u64, SrvError> {
    caps.require_claim().map_err(SrvError::Claim)?;
    if FRAME_OBJECT == 0 {
        // `spec` đổi tên object `Frame` ⇒ không đoán id (fail-closed).
        return Err(SrvError::NotSupported);
    }
    let (_, frame) = inv
        .invoke(
            u64::from(caps.ram_untyped),
            RETYPE,
            [slot, FRAME_OBJECT, DMA_FRAME_SIZE_BITS, 0],
        )
        .map_err(SrvError::from_abi)?;
    Ok(frame)
}

/// Ghép `PciReport` (đọc từ ECAM) với **Frame đã claim** và dịch báo cáo về gốc khung.
///
/// # Vì sao bắt buộc
///
/// `Untyped.Retype(Frame, 21)` cấp **tuần tự theo watermark** (`D2-99(f)`: driver **không** chọn
/// offset), nên `Frame` nhận được có thể **không** bắt đầu đúng tại `bar_base` mà firmware đã gán
/// cho BAR. `drv`/`Transport` lại tính địa chỉ thanh ghi = `report.bar_base + cap.offset`; nếu
/// khung lệch `delta` byte thì địa chỉ đó rơi vào **PA khác** — đọc/ghi rác **không** báo lỗi.
/// Hàm này fail-closed nếu BAR không nằm gọn trong khung, rồi **dịch** `bar_base` về PA khung và
/// cộng `delta` vào offset từng capability ⇒ mọi địa chỉ tuyệt đối vẫn trỏ đúng PA.
pub fn bind_bar(report: &PciReport, bar: &Claimed) -> Result<PciReport, SrvError> {
    if report.bar_size == 0 || report.bar_size > MAX_BAR_BYTES {
        return Err(SrvError::Pci("bar-size"));
    }
    let delta = report
        .bar_base
        .checked_sub(bar.pa)
        .ok_or(SrvError::Stage("bar_ngoai_frame"))?;
    let end = delta
        .checked_add(report.bar_size)
        .ok_or(SrvError::Stage("bar_ngoai_frame"))?;
    if end > DMA_FRAME_BYTES as u64 {
        return Err(SrvError::Stage("bar_ngoai_frame"));
    }
    // BAR căn trang (PCI §6.2.5.1) ⇒ `delta` cũng phải căn trang; lệch là báo cáo hỏng.
    if !delta.is_multiple_of(4096) {
        return Err(SrvError::Alignment);
    }
    let shift = u32::try_from(delta).map_err(|_| SrvError::InvalidArgument)?;
    let add = |offset: u32| -> Result<u32, SrvError> {
        offset.checked_add(shift).ok_or(SrvError::InvalidArgument)
    };
    let mut caps = report.caps;
    caps.common.offset = add(caps.common.offset)?;
    caps.notify.offset = add(caps.notify.offset)?;
    caps.isr.offset = add(caps.isr.offset)?;
    caps.device.offset = add(caps.device.offset)?;
    let mut out = *report;
    out.caps = caps;
    out.bar_base = bar.pa;
    out.bar_assigned = bar.pa;
    out.bar_readback = bar.pa;
    // `bar_size` của báo cáo đã dịch = **cửa sổ đã map** (delta + BAR thật) để `open()` kiểm
    // `bar.len() >= bar_size` và `cap.offset + cap.length <= bar_size` vẫn đúng.
    out.bar_size = end;
    Ok(out)
}

/// Cấp **cả** BAR **và** khung DMA 2 MiB: [`claim_bar`] → [`dma_frame`] → `mint` (kernel map +
/// trả PA) → [`DmaBuf::new`] với `iova = pa` (ảnh `rv` không IOMMU).
pub fn reserve<I: Invoke, M: DmaMint>(
    inv: &mut I,
    mint: &mut M,
    caps: &BootCaps,
    bdf: Bdf,
    layout: &Layout,
) -> Result<Reserved, SrvError> {
    layout.check()?;
    let bar = claim_bar(inv, caps, bdf, layout.bar_va, layout.bar_slot)?;
    let frame = dma_frame(inv, caps, layout.dma_slot)?;
    let va = usize::try_from(layout.dma_va).map_err(|_| SrvError::InvalidArgument)?;
    let (region, dma_pa) = mint.mint(u64::from(caps.self_vspace), frame, va, DMA_FRAME_BYTES)?;
    let token = DmaBuf::new(region, 0, DMA_FRAME_BYTES, dma_pa).map_err(SrvError::from_dma)?;
    Ok(Reserved { bar, token, dma_pa })
}

/// Chuẩn bị đường DMA qua IOMMU — **tuỳ chọn**: ảnh sản phẩm `rv` không có IOMMU nên
/// `IOSpace.Attach` trả `NotSupported 18`; [`attach_optional`] biến đúng mã đó thành `Ok(None)`
/// (đường mặc định `IOVA = PA`), mọi mã khác vẫn là lỗi (**không** `Ok` giả).
pub fn attach_optional<I: Invoke>(
    inv: &mut I,
    caps: &BootCaps,
    bdf: Bdf,
    slot: u64,
) -> Result<Option<u64>, SrvError> {
    match vifast_pcidrv::attach(inv, caps, bdf, slot) {
        Ok(domain) => Ok(Some(domain)),
        Err(DriverError::NotSupported) => Ok(None),
        Err(error) => Err(SrvError::Claim(error)),
    }
}

/// Bọc cửa sổ BAR + token DMA thành adapter **dùng chung** của `vifast-virtio-u`:
/// [`DmaArena`] (`DmaPool`) và `BarWindow` (`MmioBus`), qua [`vifast_virtio_u::open()`] — **không**
/// chép lại kiểm capability/BAR/arena ở đây (`D2-110A`).
///
/// `region` phải phủ **toàn bộ** BAR (driver map Frame 2 MiB nên luôn đủ; `open` fail-closed nếu
/// không). `Err` **tiêu thụ** token (fail-closed — không thử lại trên vùng mơ hồ).
pub fn attach_device<'a>(
    region: &'a MmioRegion,
    report: &PciReport,
    token: DmaBuf,
) -> Result<(vifast_virtio_u::BarWindow<'a>, DmaArena), SrvError> {
    let (_transport, window, arena) = vifast_virtio_u::open(report, region, token)
        .map_err(|error| SrvError::Stage(open_name(error)))?;
    Ok((window, arena))
}

/// Cửa sổ [`MmioRegion`] cho BAR đã claim: VA của `Frame` 2 MiB (`Frame.Map` đã cấp quyền
/// device/RW/U). `bar_va` được người gọi truyền lại qua [`Claimed::va`].
pub fn bar_region(bar: &Claimed) -> Result<MmioRegion, SrvError> {
    let at = usize::try_from(bar.va).map_err(|_| SrvError::InvalidArgument)?;
    MmioRegion::new(at, DMA_FRAME_BYTES).map_err(|_| SrvError::InvalidArgument)
}

/// Tên lỗi của [`vifast_virtio_u::open()`] để evidence in ra (`D2-102`: in tên, không in số trần).
pub const fn open_name(error: OpenError) -> &'static str {
    match error {
        OpenError::EmptyBar => "open_empty_bar",
        OpenError::BarBaseZero => "open_bar_base_zero",
        OpenError::CapWrongBar => "open_cap_wrong_bar",
        OpenError::CapOutOfBar => "open_cap_out_of_bar",
        OpenError::BarTooSmall => "open_bar_too_small",
        OpenError::ArenaEmpty => "open_arena_empty",
        OpenError::ArenaBaseZero => "open_arena_base_zero",
        OpenError::ArenaTooSmall => "open_arena_too_small",
    }
}

/// Ba bước **đầu** của chặng chuẩn bị (dùng được cả trên host test nhờ [`Invoke`] giả):
/// map ECAM → tìm thiết bị → đọc toàn bộ số đo PCI.
///
/// Phần sau (`reserve` → [`bind_bar`] → [`attach_device`]) cần kernel map thật nên do chương trình
/// gọi (`KT-423f`) ghép nối theo đúng thứ tự đó — xem [`reserve`]/[`bind_bar`]/[`attach_device`].
pub fn probe<I: Invoke>(
    inv: &mut I,
    caps: &BootCaps,
    layout: &Layout,
) -> Result<(Ecam, Found, PciReport), SrvError> {
    let ecam = open_ecam(inv, caps, layout.ecam_va)?;
    let found = find(&ecam, vifast_pcidrv::SCAN)?;
    let pci = report(&ecam, found.bdf)?;
    Ok((ecam, found, pci))
}

/// Đồng hồ mặc định cho ảnh (poll có trần) — tiện cho chương trình gọi.
pub const fn clock() -> crate::SpinClock {
    crate::SpinClock::new(0)
}

/// **`KT-474`** — line PLIC của **PCI INTx** trên QEMU `virt` (bus 0) từ `(dev, pin)`.
///
/// Bảng `interrupt-map` của DTB (`/soc/pci@30000000`) swizzle pin A..D theo device:
/// `IRQ = 32 + (dev + pin - 1) % 4` (dev 0 pin A ⇒ 32 … dev 3 pin D ⇒ 34). `pin == 0` (thiết bị
/// không dùng INTx), `pin > 4`, `dev > 31` ⇒ `None` — fail-closed, **không đoán** line (một line
/// ma vẫn `GetLine` được trên PLIC và driver sẽ chờ vô vọng).
pub const fn intx_line(dev: u8, pin: u8) -> Option<u16> {
    if pin == 0 || pin > 4 || dev > 31 {
        return None;
    }
    Some(32 + ((dev as u16 + pin as u16 - 1) % 4))
}
