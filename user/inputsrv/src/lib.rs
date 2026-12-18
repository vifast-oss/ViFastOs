// SPDX-License-Identifier: MIT OR Apache-2.0
// **`KT-423c`** (`D2-275` §3 Q3, `D2-274` R2) — crate này **0 `unsafe`** ⇒ khoá bằng máy: mọi
// `unsafe` thêm vào (kể cả trong macro) là lỗi biên dịch, không chỉ là luật R5.
#![no_std]
#![forbid(unsafe_code)]
//! **`KT-423c`** — `vifast-inputsrv`: driver **virtio-input** chạy ở **User Space**
//! (`#![no_std]`, `#![forbid(unsafe_code)]`), 0 dòng `v2/kernel/`.
//!
//! # Vì sao crate này **không** viết lại giao thức virtio
//!
//! Toàn bộ quyết định **trên byte** đã nằm trong [`vifast_virtio::input`] — crate **thuần**
//! (`no_std`, 0 dependency, 0 `unsafe`) mà driver kernel `KT-255` đang dùng: hằng `virtio_input_event`
//! (8 B), `virtio_input_config` (`select`/`subsel`/`size` + union), giải mã `EV_BITS`/`devids`, và
//! **bảng chuyển mã phím US → ASCII** (chỗ dễ sai nhất — `KEY_0` nằm *sau* `KEY_9`, ba hàng chữ
//! không liên tục). Crate này chỉ là lớp **U-mode** quanh nó:
//!
//! ```text
//! vifast_rt (ảnh U-mode) ─┐
//! vifast_pcidrv           ├─►  inputsrv (tệp này)
//!   BootCaps / Ecam /     │      ├─ dev:  tìm 0x1af4:0x1052|0x1012 + class 09:00:00, claim BAR,
//!   claim / Invoke        │      │       Retype(Frame,21), map_from_cap, Attach tuỳ chọn
//! vifast_virtio_u         │      ├─ drv:  virtio-input U-mode: 2 queue (event=0, status=1),
//!   BarWindow / DmaArena  │      │       arm 16 đệm 8 B, poll `used` có trần, LED qua status queue
//! vifast_virtio::input   ─┘      └─ term: `term.vidl` (`get` trả byte) + `namesrv` (`ns_ep = 28`)
//! ```
//!
//! # Hợp đồng phần cứng (`D2-275` Q3/Q5, đo bằng số)
//!
//! * **Thiết bị**: vendor `0x1af4`, device `0x1052` (modern-only) **hoặc** `0x1012` (transitional),
//!   class `09:00:00` (Input controller / Other) — [`dev::find`]. BDF **không** hardcode (QEMU đổi
//!   slot theo thứ tự `-device`) — quét ECAM 2 MiB.
//! * **BAR**: claim **một** `Frame` 2 MiB từ `pci_mmio` (`Retype(Frame,21)` + `Frame.GetAddress` +
//!   `Frame.Map(device, RW, U)`), rồi [`dev::bind_bar`] dịch báo cáo về gốc khung (watermark
//!   `Retype` không cho chọn offset — BAR thật 16 KiB nằm gọn trong khung).
//! * **DMA**: `Retype(Frame,21)` từ `ram_untyped` ⇒ 2 MiB PA liên tục; `DmaRegion::map_from_cap`
//!   **do kernel** trả PA (driver không khai địa chỉ — `D2-275` Q4). `IOVA = PA` (ảnh `rv` không
//!   IOMMU: `IOSpace.Attach` = `NotSupported 18` ⇒ [`dev::attach_optional`] trả `Ok(None)`).
//! * **Queue**: `event` = 0 (thiết bị → driver, 16 descriptor) **và** `status` = 1 (driver →
//!   thiết bị, LED, **8** descriptor ⇒ hai queue **khác cỡ** — đúng topology `num_queues = 2` của
//!   QEMU). Cả hai ring nằm trong **một** trang DMA 4 KiB ([`drv::RING_OFF`]/[`drv::STATUS_RING_OFF`]).
//! * **Sự kiện**: mỗi đệm 8 B = `u16 type + u16 code + u32 value` (`virtio_input_event`), arm **8** đệm trước
//!   khi notify (QEMU huỷ **cả lô** nếu thiếu đệm — `EVENT_BUFS`), `used->len` **phải đúng 8**.
//! * **Poll bounded**: `used->idx` có trần vòng lặp qua [`vifast_virtio::blkdev::Clock`] — không
//!   treo ([`SpinClock`]); U-mode không có cap timer (`boot_abi = 3`, `D2-274` Q3).
//! * **`term.vidl`**: byte input đi qua buffer cap của người gọi; `get` trả
//!   `status | (value << 8)` (`0` OK, `1` END khi rỗng, `2` ERR + mã lỗi ABI) — [`term`].
//! * **`namesrv`**: đăng ký tên `input` bằng `ns.vidl` (`register`), ô cap `ns_ep = 28`
//!   ([`term::NS_EP`] — đọc từ `vifast_abi::BOOT_CAPS`, không chép số).
//!
//! # Fail-closed
//!
//! Mọi chặng hỏng trả [`SrvError`] **có tên**: thiếu thiết bị ⇒ [`SrvError::NotFound`],
//! `ram_untyped` không đủ 2 MiB ⇒ [`SrvError::NoMemory`], nền tảng không có cap ⇒
//! [`SrvError::NotSupported`], sai chặng giao thức ⇒ [`SrvError::Stage`] mang đúng **tên chặng**
//! (`reset`/`version1`/`features`/`queues`/`config_select`/…). Không `panic`, không `Ok` giả.
//!
//! # Phần **không** thuộc task này (`KT-423f`)
//!
//! Nối ảnh QEMU thật + `sendkey`/screendump (`v2/test/boot/*`), xoá `plat-*/src/virtio_input.rs`
//! khỏi kernel, và đọc `ABS_INFO` (scale tuyệt đối chính xác) — trên host chỉ kiểm được mô hình.

pub mod dev;
pub mod drv;
pub mod term;

pub use dev::{Found, Layout, Reserved};
pub use drv::{InputReport, InputSrv, LedState, Poll, Stats};
pub use term::{TermIn, NAME, NS_EP};

/// Class code PCI của **input controller**: `09:00:00` (`class 0x09`, subclass `0x00`,
/// `prog_if 0x00`).
///
/// `probe_assigned` trả `class = (class << 16) | (subclass << 8) | prog_if`; đây là **bộ lọc thứ
/// hai** sau `is_virtio_input` — một thiết bị virtio khác (net/blk/gpu) không được nhận nhầm.
pub const INPUT_CLASS: u32 = 0x0009_0000;

/// `vendor_id` của mọi thiết bị virtio (`spec` virtio 1.2 §4.1.2).
pub use vifast_virtio::pci::VENDOR_VIRTIO;

/// Device id **transitional** của `virtio-keyboard` (`0x1012`) — cùng driver.
pub use vifast_virtio::input::VIRTIO_INPUT_KEYBOARD;
/// Device id **modern-only** của `virtio-keyboard` (`0x1052`) — id chính trên QEMU 9.x.
pub use vifast_virtio::input::VIRTIO_INPUT_KEYBOARD_MODERN_ONLY;

/// Cỡ khung DMA cấp cho driver = **2 MiB** (`Retype(Frame, 21)`, `D2-275` Q5).
///
/// Vì sao 2 MiB: kernel chỉ cấp Frame ở `size_bits ∈ {12, 21, 30}` và `pci_mmio` cấp **một**
/// khung 2 MiB (BAR 16 KiB nằm gọn trong đó) — đúng đơn vị cấp của `KT-420e`.
pub const DMA_FRAME_BYTES: usize = 2 * 1024 * 1024;

/// `size_bits` của khung DMA ([`DMA_FRAME_BYTES`] = `2^21`).
pub const DMA_FRAME_SIZE_BITS: u64 = 21;

/// Cỡ tối đa của BAR mà driver nhận: BAR phải nằm gọn trong **một** khung 2 MiB.
pub const MAX_BAR_BYTES: u64 = DMA_FRAME_BYTES as u64;

// Bất biến biên dịch: hằng số hình học không được lệch nhau.
const _: () = assert!(DMA_FRAME_BYTES == 1 << DMA_FRAME_SIZE_BITS);
const _: () = assert!(INPUT_CLASS == 0x0009_0000);

// ---------------------------------------------------------------------------------------------
// Lỗi
// ---------------------------------------------------------------------------------------------

/// Lỗi của driver — **mỗi biến thể là một bất biến bị vi phạm**, không có "lỗi khác".
///
/// `name()`/`detail()` là chuỗi **ổn định** để evidence in ra (`# input: … err=Stage detail=queues`),
/// không phải `Debug`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SrvError {
    /// Không có thiết bị `0x1af4:0x1052|0x1012` (hoặc có id nhưng class ≠ `09:00:00`).
    NotFound,
    /// Nền tảng/cap không có (IOMMU vắng: `IOSpace.Attach` = 18; thiếu 5 cap boot) — fail-closed.
    NotSupported,
    /// `ram_untyped` không đủ 2 MiB / hết mảnh / DMA không phủ nổi vùng cần.
    NoMemory,
    /// Tham số vô nghĩa (`InvalidArgument` 5).
    InvalidArgument,
    /// Căn lề sai (`Alignment` 6) — `va`/PA không căn cỡ Frame.
    Alignment,
    /// Lỗi ở chặng **PCI**; chuỗi là `stage` của [`vifast_virtio::pcibus::PciFail`].
    Pci(&'static str),
    /// Lỗi ABI do `pcidrv` trả (claim/attach), giữ **đúng** biến thể của nó.
    Claim(vifast_pcidrv::DriverError),
    /// Lỗi của cửa DMA (`DmaRegion::map_from_cap`/`DmaBuf::new`).
    Dma(vifast_user_abi::dma::DmaError),
    /// Sai **chặng** của giao thức virtio-input; chuỗi là tên chặng (`reset`, `queues`, …).
    Stage(&'static str),
    /// Không còn chỗ trong bộ đệm byte của `term.vidl` (người gọi chưa `get`).
    BufferFull,
}

impl SrvError {
    /// Tên **ổn định** để in evidence.
    pub const fn name(self) -> &'static str {
        match self {
            SrvError::NotFound => "NotFound",
            SrvError::NotSupported => "NotSupported",
            SrvError::NoMemory => "NoMemory",
            SrvError::InvalidArgument => "InvalidArgument",
            SrvError::Alignment => "Alignment",
            SrvError::Pci(_) => "Pci",
            SrvError::Claim(error) => error.name(),
            SrvError::Dma(_) => "Dma",
            SrvError::Stage(_) => "Stage",
            SrvError::BufferFull => "BufferFull",
        }
    }

    /// Chi tiết (chặng/stage) — `""` nếu lỗi không mang chuỗi.
    pub const fn detail(self) -> &'static str {
        match self {
            SrvError::Pci(stage) | SrvError::Stage(stage) => stage,
            _ => "",
        }
    }

    /// Mã lỗi ABI (`u64`) nếu có — dùng cho `Exit(code)` của chương trình U-mode; `0` nếu lỗi
    /// không ánh xạ một mã ABI (lỗi giao thức/hình học).
    pub const fn code(self) -> u64 {
        match self {
            SrvError::NotFound => vifast_pcidrv::DriverError::NotSupported.code(),
            SrvError::NotSupported => vifast_pcidrv::DriverError::NotSupported.code(),
            SrvError::NoMemory => vifast_pcidrv::DriverError::NotEnoughMemory.code(),
            SrvError::InvalidArgument => vifast_pcidrv::DriverError::InvalidArgument.code(),
            SrvError::Alignment => vifast_pcidrv::DriverError::Alignment.code(),
            SrvError::Claim(error) => error.code(),
            SrvError::Pci(_) | SrvError::Dma(_) | SrvError::Stage(_) | SrvError::BufferFull => 0,
        }
    }

    /// Chiếu **mã ABI** kernel trả về lỗi gần nhất: `9` ⇒ [`SrvError::NoMemory`] (hết mảnh),
    /// `18` ⇒ [`SrvError::NotSupported`], còn lại giữ nguyên qua `DriverError::from_abi`.
    pub fn from_abi(code: u64) -> Self {
        let abi = |error: vifast_pcidrv::DriverError| error.code();
        if code == abi(vifast_pcidrv::DriverError::NotEnoughMemory) {
            SrvError::NoMemory
        } else if code == abi(vifast_pcidrv::DriverError::NotSupported) {
            SrvError::NotSupported
        } else if code == abi(vifast_pcidrv::DriverError::Alignment) {
            SrvError::Alignment
        } else if code == abi(vifast_pcidrv::DriverError::InvalidArgument) {
            SrvError::InvalidArgument
        } else {
            SrvError::Claim(vifast_pcidrv::DriverError::from_abi(code))
        }
    }

    /// Chiếu lỗi cửa DMA: bị từ chối quyền ⇒ [`SrvError::NotSupported`] (fail-closed); hỏng
    /// cỡ/tràn biên ⇒ [`SrvError::NoMemory`] (không đủ vùng liên tục).
    pub fn from_dma(error: vifast_user_abi::dma::DmaError) -> Self {
        match error {
            vifast_user_abi::dma::DmaError::InvalidArgument => SrvError::InvalidArgument,
            vifast_user_abi::dma::DmaError::Misaligned => SrvError::Alignment,
            vifast_user_abi::dma::DmaError::Size
            | vifast_user_abi::dma::DmaError::Bounds
            | vifast_user_abi::dma::DmaError::Overflow => SrvError::NoMemory,
            vifast_user_abi::dma::DmaError::Denied(code) => SrvError::from_abi(code),
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Clock — poll **có trần** (U-mode không có cap timer: ngân sách vòng lặp tất định)
// ---------------------------------------------------------------------------------------------

/// Đồng hồ **tất định** cho poll: mỗi lần `now()` tăng 1 tick, `deadline()` = `None` ⇒ driver dùng
/// `spin_limit` (số vòng tối đa).
///
/// Vì sao không dùng thời gian thật: `boot_abi = 3` **không** cấp cap timer (`D2-274` Q3 chỉ có
/// `self_vspace`/`ram_untyped`/`irq_ctrl`/`pci_ecam`/`pci_mmio`). Ngân sách vòng lặp là thứ đo
/// được, tất định và không treo — đúng yêu cầu "poll bounded"; trần mặc định lấy từ
/// [`vifast_virtio::blkdev::DEFAULT_SPIN_LIMIT`] (một nguồn với driver kernel).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpinClock {
    tick: u64,
    limit: u64,
}

impl SpinClock {
    /// Đồng hồ với trần `limit` vòng (`0` ⇒ dùng [`vifast_virtio::blkdev::DEFAULT_SPIN_LIMIT`]).
    pub const fn new(limit: u64) -> Self {
        Self { tick: 0, limit }
    }

    /// Số tick đã trôi (**đo được** — in vào evidence).
    pub const fn ticks(self) -> u64 {
        self.tick
    }
}

impl Default for SpinClock {
    fn default() -> Self {
        Self::new(vifast_virtio::blkdev::DEFAULT_SPIN_LIMIT)
    }
}

impl vifast_virtio::blkdev::Clock for SpinClock {
    fn now(&mut self) -> u64 {
        self.tick = self.tick.wrapping_add(1);
        self.tick
    }

    fn deadline(&mut self) -> Option<u64> {
        None
    }

    fn spin_limit(&self) -> u64 {
        self.limit
    }
}
