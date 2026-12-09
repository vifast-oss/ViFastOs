// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-422`** (`D2-275` §3, W9-2a) — driver **virtio-blk U-mode** cho ViFastOs.
//!
//! # Vì sao có crate này
//!
//! `KT-422c` sẽ xoá `virtio_blk.rs` khỏi `v2/kernel/`, nên driver phải sống ở User Space với
//! **0 dòng kernel**: tự tìm thiết bị trên PCI, tự `claim` BAR, tự cấp DMA từ cap `Untyped` RAM,
//! tự chạy giao thức virtio 1.0. Toàn bộ *quyết định* giao thức đã nằm ở crate thuần
//! [`vifast_virtio::blkdev`] (một nguồn với kernel — `D2-110A`); crate này **chỉ** là lớp U-mode:
//!
//! ```text
//! vifast_pcidrv (Ecam/claim/attach)                  vifast_virtio_u (BarWindow/DmaArena/open)
//!         │                                                    │
//!         └──────────────►  vifast_blksrv (tệp này)  ◄─────────┘
//!                                   │
//!                                   ▼
//!                     vifast_virtio::blkdev::Blk  (giao thức, 0 unsafe)
//! ```
//!
//! # Hai tầng, để host test được **toàn bộ** giao thức (`D2-05`)
//!
//! | Tầng | Kiểu | Làm gì | Kiểm ở đâu |
//! |---|---|---|---|
//! | Giao thức | [`BlkDriver`] | `Blk::init` + `read_sector`/`write_sector`/`flush` trên **bất kỳ** `MmioBus` + `DmaPool` | `tests/blk.rs` với [`vifast_virtio_u::fake`] (`FakeBus`/`FakeDma`/`BlkHook`) — 0 cap, 0 QEMU |
//! | Thiết bị | [`Blksrv`] | `Blksrv::new(caps, ecam, inv, plan)`: tìm BDF → `claim` BAR → `Retype(Frame,12)` + `map_from_cap` → `open` → [`BlkDriver`] | `KT-422c` (QEMU thật); phần **thuần** (locate/probe/bar_window/pa_only) kiểm trên host bằng ECAM giả |
//!
//! `Blksrv::new` **không** hardcode BDF: nó quét ECAM qua [`vifast_pcidrv::Ecam`] và nhận dạng
//! bằng `(vendor, device)` lấy **từ** [`vifast_virtio::pci`] (`VIRTIO_BLK_MODERN` /
//! `VIRTIO_BLK_MODERN_ONLY` — `D2-11`: không chép số tay ở driver).
//!
//! # Hợp đồng phần cứng (`D2-275` Q5)
//!
//! * **Poll `used->idx`**, không IRQ/MSI: mỗi request có trần [`SPIN_LIMIT`] vòng
//!   ([`PollClock`]) ⇒ thiết bị treo trả `Timeout`, **không** treo tiến trình.
//! * **`IOVA = PA`**: ảnh sản phẩm `rv` không có IOMMU ⇒ `IOSpace.Attach` trả `NotSupported` (18)
//!   là **đường bình thường**; driver ghi `pa` của `Frame.GetAddress` làm địa chỉ thiết bị.
//!   `Attach` **thành công** ⇒ `IommuPresent` fail-closed: KT-422 **chưa** cài `Frame.MapIo`, nên
//!   DMA qua bảng IOVA chưa được phép (không đoán, không `Ok` giả — `D2-53` Q11).
//! * **Fail-closed**: mọi chặng hỏng trả [`BlksrvError`] có tên; không PANIC, không `unwrap`.
//!
//! # Vì sao `#![forbid(unsafe_code)]` ở **crate**, không chỉ ở tệp
//!
//! Mọi truy cập bộ nhớ thô đi qua hai cửa đã kiểm của shim — [`vifast_user_abi::MmioRegion`]
//! (biên + căn lề) và [`vifast_user_abi::DmaBuf`] (token `!Copy` + volatile) — bọc bởi
//! [`vifast_virtio_u::BarWindow`] / [`vifast_virtio_u::DmaArena`]. Không có API nào của crate này
//! nhận VA thô, nên "0 `unsafe`" ở đây là **bằng chứng biên dịch** (R5:
//! `v2/tools/check-user-raw-bypass.py`), không phải lời hứa.
//!
//! # Bằng chứng cho `KT-422c` (khuôn `D2-102`: in từ dữ liệu, không chép số)
//!
//! ```text
//! # blk: bdf=0:6.0 vendor=0x1af4 device=0x1001 class=0x010000
//! # blk: bar=4 base=0x30000000 size=16384 va=0x50000000 iova=pa
//! # blk: cap=16 q=8 ver1=1 flush=1 dma_pa=0x80200000
//! # blk: rd=1 wr=1 flush_ok=1 mmio_faults=0 dma_faults=0
//! ```
//!
//! Ba dòng đầu lấy từ [`BlkDriver::report`] + [`Blksrv::capacity_sectors`]; `mmio_faults` /
//! `dma_faults` là **bộ đếm** của [`BarWindow`]/[`DmaArena`] cộng dồn qua từng thao tác — sai địa
//! chỉ MMIO/DMA **không** im lặng.
#![no_std]
#![forbid(unsafe_code)]

use vifast_abi::CORE_OBJECTS;
use vifast_pcidrv::cap::BootCaps;
use vifast_pcidrv::claim::{map_io, unmap_io, IO_RW};
use vifast_pcidrv::error::DriverError;
use vifast_pcidrv::invoke::{Invoke, RETYPE, SIZE_BITS_2M, SIZE_BITS_4K};
use vifast_pcidrv::scan::Bdf;
use vifast_pcidrv::{attach, claim, Claimed, Ecam};
use vifast_user_abi::dma::{DmaBuf as Token, DmaError, DmaRegion};
use vifast_user_abi::mmio::{MmioError, MmioRegion};
use vifast_virtio::blk::BlkError;
use vifast_virtio::blkdev::{Blk, BlkReport, Clock, Stats, Transport, DATA_OFF, QUEUE_SIZE};
// `blkdev::Clock` và `blk::*`: hằng số/kiểu **một nguồn** với kernel (`D2-110A`).
use vifast_virtio::dma::DmaPool;
use vifast_virtio::mmio::MmioBus;
use vifast_virtio::pci::{
    is_virtio_blk, parse_caps, BarKind, PciCfg, CFG_COMMAND, CFG_HEADER_TYPE, COMMAND_BUS_MASTER,
    COMMAND_MEMORY, VENDOR_VIRTIO, VIRTIO_BLK_MODERN, VIRTIO_BLK_MODERN_ONLY,
};
use vifast_virtio::pcibus::{PciReport, BAR_MIN_BYTES, CFG_PROG_IF, CFG_REVISION, CFG_SUBCLASS};
// Tái xuất: caller (`KT-422c`/`fssrv`) không phải import `vifast-virtio` để đọc cỡ sector.
pub use vifast_virtio::blkdev::SECTOR_BYTES;
pub use vifast_virtio_u::{BarWindow, DmaArena, OpenError};

/// Trần số vòng poll `used->idx` của một request khi ảnh không có ngắt (K6: poll).
///
/// 1.048.576 vòng ≈ vài ms trên QEMU `rv` — đủ cho một sector, nhưng **hữu hạn**: thiết bị treo
/// trả [`BlkError::Timeout`] thay vì treo tiến trình (`D2-53` Q11: fail-closed, không treo mù).
pub const SPIN_LIMIT: u64 = 1 << 20;

/// Cỡ tối thiểu của arena DMA driver xin (`DmaPool::alloc(4096, 4096)` ở dòng đầu `Blk::init`).
pub const DMA_BYTES: usize = 4096;

/// **`KT-456`** — sector dùng cho ca âm/đối chứng dương của bảo vệ DMA (sector 0 luôn có mặt
/// khi thiết bị khai dung lượng > 0; request **đọc**, không ghi đĩa).
pub const PROBE_LBA: u32 = 0;

/// **`KT-456`** — canary ghi vào **đệm dữ liệu** DMA trước ca âm; giá trị khác mọi byte của
/// superblock (`VF04`/0x00) để "nguyên vẹn" là phép đo chứ không phải trùng hợp.
pub const DMA_CANARY: u8 = 0xa5;

/// Lớp chức năng PCI của `virtio-blk` (Mass Storage / SCSI controller) — PCI Code and ID
/// Assignment Spec. Thiết bị `(vendor, device)` đúng mà **class** khác ⇒ không phải virtio-blk.
pub const CLASS_BLK: u32 = 0x01_00_00;

// ---------------------------------------------------------------------------------------------
// Lỗi
// ---------------------------------------------------------------------------------------------

/// Lỗi của driver — **mỗi biến thể là một bất biến bị vi phạm**, không có "lỗi khác".
///
/// `Copy` và không cấp phát: evidence in được tên ([`BlksrvError::name`]) mà không cần `Display`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlksrvError {
    /// Không có function nào là `virtio-blk` (`0x1af4:0x1001|0x1042`) trên bus đã quét.
    NotFound,
    /// Đúng device id nhưng **class** ≠ [`CLASS_BLK`] — không phải ổ đĩa virtio.
    WrongClass,
    /// BAR chưa được gán (`base == 0`), cỡ 0/quá nhỏ, hoặc là BAR I/O (driver chỉ dùng memory).
    BarUnassigned,
    /// BAR **không** nằm trong khung [`SIZE_BITS_2M`] vừa `claim` — sai `pci_mmio`/watermark ⇒
    /// driver **không** đoán địa chỉ, dừng.
    BarOutsideWindow,
    /// Capability virtio thiếu/sai BAR/vượt `bar_size` — không dựng được `Transport`.
    Capability,
    /// Không bật được `command.{memory,bus_master}`: thiết bị **không** DMA được ⇒ fail-closed.
    EnableFailed,
    /// `bar_va`/`dma_va`/slot trong [`OpenPlan`] không hợp lệ, hoặc kernel trả ô đích lạ.
    InvalidPlan,
    /// `IOSpace.Attach` **thành công** ⇒ phải `Frame.MapIo`; KT-422 chưa cài đường đó nên DMA
    /// chưa được phép (fail-closed, không `Ok` giả).
    IommuPresent,
    /// Cửa sổ MMIO của shim từ chối (`MmioError`) — VA/cỡ sai.
    Mmio(MmioError),
    /// Token/vùng DMA của shim từ chối (`DmaError`) — cỡ khung/PA/căn lề sai.
    Dma(DmaError),
    /// Adapter virtio U-mode từ chối (`OpenError`) — BAR/capability không khớp.
    Open(OpenError),
    /// `pcidrv`/invocation kernel từ chối (mã ABI gốc, `D2-11`).
    Driver(DriverError),
    /// Thiết bị/giao thức virtio-blk từ chối ([`BlkError`]: `Io`/`Unsupported`/`OutOfRange`/
    /// `Timeout`/`NotReady`).
    Device(BlkError),
    /// `Blk::init` dừng ở một **chặng có tên** của `vifast_virtio::blkdev` (vd `"version1"`,
    /// `"queue_size"`, `"dma_align"`) — không PANIC, không lỗi mù; xem [`BlksrvError::stage`].
    Stage(&'static str),
}

impl BlksrvError {
    /// Tên để in evidence (`D2-102`: in tên, không in số trần).
    pub const fn name(self) -> &'static str {
        match self {
            BlksrvError::NotFound => "NotFound",
            BlksrvError::WrongClass => "WrongClass",
            BlksrvError::BarUnassigned => "BarUnassigned",
            BlksrvError::BarOutsideWindow => "BarOutsideWindow",
            BlksrvError::Capability => "Capability",
            BlksrvError::EnableFailed => "EnableFailed",
            BlksrvError::InvalidPlan => "InvalidPlan",
            BlksrvError::IommuPresent => "IommuPresent",
            BlksrvError::Mmio(_) => "Mmio",
            BlksrvError::Dma(_) => "Dma",
            BlksrvError::Open(_) => "Open",
            BlksrvError::Driver(_) => "Driver",
            BlksrvError::Device(_) => "Device",
            BlksrvError::Stage(_) => "Stage",
        }
    }

    /// Tên chặng khi lỗi là [`BlksrvError::Stage`] (`vifast_virtio::blkdev` trả `&'static str`);
    /// `None` với mọi biến thể khác — evidence in cả tên biến thể **và** chặng.
    pub const fn stage(self) -> Option<&'static str> {
        match self {
            BlksrvError::Stage(stage) => Some(stage),
            _ => None,
        }
    }

    /// Mã ABI gốc khi lỗi đến từ kernel (invocation) — `None` nếu là lỗi phía driver.
    ///
    /// Có mã gốc để `KT-422c` in `err=18` (NotSupported) thay vì một số tự chế; **không** đoán
    /// mã cho các biến thể không đi qua kernel.
    pub const fn abi_code(self) -> Option<u64> {
        match self {
            BlksrvError::Driver(error) => Some(error.code()),
            BlksrvError::Dma(DmaError::Denied(code)) => Some(code),
            _ => None,
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Kế hoạch định vị (caller chọn VA + ô CPTR — driver KHÔNG hardcode địa chỉ/ô cap)
// ---------------------------------------------------------------------------------------------

/// Địa chỉ VA + ô CPTR mà **chương trình gọi** chọn cho `Blksrv::new`.
///
/// Vì sao caller chọn: `pcidrv` không giữ bảng ô cap toàn cục (`attach`/`claim` nhận `dst`/`va`
/// từ caller) — hai driver trong cùng tiến trình không thể vô tình ghi đè một ô.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OpenPlan {
    /// VA (căn 2 MiB) để kernel map khung MMIO 2 MiB chứa BAR.
    pub bar_va: u64,
    /// Ô CPTR đích giữ cap `Frame` của khung MMIO (kernel trả lại qua `a1`).
    pub bar_slot: u64,
    /// VA (căn 4 KiB) để kernel map khung RAM 4 KiB làm arena DMA.
    pub dma_va: u64,
    /// Ô CPTR đích giữ cap `Frame` của arena DMA.
    pub dma_slot: u64,
    /// Ô CPTR đích cho `IOSpace` (chỉ dùng khi caller muốn thử `Attach`); `None` ⇒ bỏ qua
    /// `Attach` và dùng thẳng `IOVA = PA` (đường của ảnh không có IOMMU, `D2-275` Q5).
    pub ios_slot: Option<u64>,
    /// **`KT-456`** — IOVA map arena DMA khi **có** IOMMU thật (`ios_slot` + `Attach` thành
    /// công). `None` ⇒ không có kế hoạch IOVA: driver **fail-closed** (`InvalidPlan`) nếu
    /// `Attach` lại thành công, thay vì lặng lẽ DMA bằng PA khi thiết bị đã nằm sau IOMMU.
    pub dma_iova: Option<u64>,
}

impl OpenPlan {
    /// Kế hoạch **không** thử `IOMMU` (mặc định của ảnh `rv`: `IOVA = PA`).
    pub const fn new(bar_va: u64, bar_slot: u64, dma_va: u64, dma_slot: u64) -> Self {
        Self {
            bar_va,
            bar_slot,
            dma_va,
            dma_slot,
            ios_slot: None,
            dma_iova: None,
        }
    }

    /// Bật phép thử `IOSpace.Attach` ở ô `slot` (ca âm `NotSupported 18` của `KT-422c`).
    pub const fn with_ios(mut self, slot: u64) -> Self {
        self.ios_slot = Some(slot);
        self
    }

    /// **`KT-456`** — bật **bảo vệ DMA**: khi `Attach` thành công, arena DMA được map ở `iova`
    /// (caller chọn, `iova & 0xfff == 0` và `iova != pa` — driver kiểm lại) qua `Frame.MapIo`,
    /// rồi chạy ca âm canary + đối chứng dương. Vắng IOMMU (`NotSupported 18`) ⇒ `IOVA = PA`
    /// như cũ (`dma_iova` không dùng tới).
    pub const fn with_iova(mut self, iova: u64) -> Self {
        self.dma_iova = Some(iova);
        self
    }
}

// ---------------------------------------------------------------------------------------------
// Tầng giao thức — host test được với `FakeBus` + `FakeDma`
// ---------------------------------------------------------------------------------------------

/// **Đồng hồ poll có biên** — cài [`Clock`] mà `Blk::submit` dùng để cắt vòng chờ.
///
/// `deadline()` trả `None` ⇒ `blkdev` đếm vòng theo [`Clock::spin_limit`] (không cần syscall
/// đồng hồ, không phụ thuộc tốc độ máy): thiết bị treo ⇒ `Timeout` sau [`SPIN_LIMIT`] vòng.
struct PollClock<'a> {
    /// Số vòng đã trôi (chỉ tăng, bão hoà).
    ticks: u64,
    /// Trần vòng của request.
    limit: u64,
    /// **`KT-474b`** — bộ đếm **vòng poll thật** của driver (một nguồn cho phép đo A/B
    /// `spin` trước/sau khi có ngắt): `now()` chỉ được gọi khi `used->idx` **chưa** đổi, nên đếm
    /// ở đây đúng bằng số vòng quay vô ích của request.
    polls: &'a core::sync::atomic::AtomicU64,
}

impl<'a> PollClock<'a> {
    const fn new(limit: u64, polls: &'a core::sync::atomic::AtomicU64) -> Self {
        Self {
            ticks: 0,
            limit,
            polls,
        }
    }
}

impl Clock for PollClock<'_> {
    fn now(&mut self) -> u64 {
        self.polls
            .fetch_add(1, core::sync::atomic::Ordering::Relaxed);
        TOTAL_POLLS.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
        self.ticks = self.ticks.saturating_add(1);
        self.ticks
    }

    fn deadline(&mut self) -> Option<u64> {
        None
    }

    fn spin_limit(&self) -> u64 {
        self.limit
    }
}

impl Default for PollClock<'_> {
    fn default() -> Self {
        static POLLS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
        Self::new(SPIN_LIMIT, &POLLS)
    }
}

/// **`KT-474b`** (Đợt 3b, `D2-323`) — **nguồn chờ** của một request khi ảnh có **ngắt thật**.
///
/// Trước `KT-474b` mọi request **quay vòng** `used->idx` tới [`SPIN_LIMIT`] vòng (busy-poll): đúng
/// nhưng đốt CPU và **không** dùng được đường ngắt mà `IrqControl`/`IrqHandler` đã cấp từ `KT-419`.
/// Nay `Blk::submit` vẫn giữ trần vòng (fail-closed, `Timeout` hữu hạn), nhưng lần `now()` **đầu**
/// của mỗi request **chặn** trên [`IrqWait`] — kernel giao ngắt của line PCI INTx vào
/// `Notification` của driver, driver chạy lại và thấy `used->idx` đã tăng (1–2 vòng thay vì hàng
/// nghìn).
///
/// `#![forbid(unsafe_code)]`: trait thuần, impl do chương trình (được gọi syscall) cung cấp —
/// crate này **không** biết `Notification`/PLIC, đúng khuôn tách của [`Clock`].
pub trait IrqWait {
    /// Chặn tới khi thiết bị báo **một** ngắt (hoặc nền tảng hết hạn cửa sổ và đánh thức).
    fn wait(&mut self);
}

/// Không chờ — đường poll cũ (`0` syscall); dùng cho ảnh **không** có ngắt và cho host test.
pub struct NoWait;

impl IrqWait for NoWait {
    fn wait(&mut self) {}
}

impl<W: IrqWait + ?Sized> IrqWait for &mut W {
    fn wait(&mut self) {
        (**self).wait();
    }
}

/// Đồng hồ của đường **ngắt thật**: lần `now()` **đầu** của mỗi request chặn trên [`IrqWait`],
/// sau đó đếm vòng y như [`PollClock`] — trần [`SPIN_LIMIT`] **giữ nguyên** nên thiết bị treo vẫn
/// trả `Timeout` chứ không treo tiến trình.
pub struct IrqClock<'a, W: IrqWait> {
    /// Số vòng đã trôi của request hiện tại.
    ticks: u64,
    /// Đã chặn trên ngắt của request này chưa (`deadline()` gọi **một** lần/request).
    waited: bool,
    /// Trần vòng (cùng nghĩa [`PollClock`]).
    limit: u64,
    /// Nguồn chờ (Notification của driver).
    wait: W,
    /// **`KT-474b`** — bộ đếm vòng poll (đo A/B với [`PollClock`]).
    polls: &'a core::sync::atomic::AtomicU64,
}

impl<'a, W: IrqWait> IrqClock<'a, W> {
    /// Đồng hồ mới quanh `wait`, trần `limit` vòng.
    pub const fn new(limit: u64, wait: W, polls: &'a core::sync::atomic::AtomicU64) -> Self {
        Self {
            ticks: 0,
            waited: false,
            limit,
            wait,
            polls,
        }
    }
}

impl<W: IrqWait> Clock for IrqClock<'_, W> {
    fn now(&mut self) -> u64 {
        self.polls
            .fetch_add(1, core::sync::atomic::Ordering::Relaxed);
        TOTAL_POLLS.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
        self.ticks = self.ticks.saturating_add(1);
        self.ticks
    }

    /// **`KT-474b`** — điểm chặn **đúng chỗ**: `Blk::submit` gọi `deadline()` **một lần** ngay
    /// sau khi đã đẩy request lên queue + `notify` thiết bị, **trước** vòng poll — đó mới là lúc
    /// driver phải chờ ngắt (chờ sau khi đã quay vòng là đo sai: QEMU hoàn tất DMA rất nhanh nên
    /// `used->idx` thường đã đổi ngay lần đọc đầu). Trả `None` ⇒ trần vòng [`SPIN_LIMIT`] vẫn áp
    /// dụng **sau** khi thức (fail-closed như cũ).
    fn deadline(&mut self) -> Option<u64> {
        if !self.waited {
            self.waited = true;
            self.wait.wait();
        }
        None
    }

    fn spin_limit(&self) -> u64 {
        self.limit
    }
}

/// **`KT-474b`** — byte `Interrupt Pin` (`0x3D`) của **config space thật** cho `bdf`: `1..=4` =
/// INTx A..D, `0` = thiết bị không dùng INTx (`PCI Local Bus 3.0` §6.2.2).
///
/// Vì sao phải đi qua crate này: trait `PciCfg` là của `vifast-virtio` — chương trình U-mode
/// (`fs_qemu`) **không** link crate đó (danh sách `--extern` của `build.rs`), nên cửa đọc config
/// space được mở ở đây thay vì chép trait/hằng số sang chương trình.
pub fn interrupt_pin(ecam: &Ecam, bdf: Bdf) -> u8 {
    use vifast_virtio::pci::PciCfg;
    /// `Interrupt Pin` trong cấu hình PCI.
    const CFG_INTERRUPT_PIN: u8 = 0x3D;
    ecam.cfg(bdf).read8(CFG_INTERRUPT_PIN) & 0x07
}

/// **`KT-474b`** — **tổng** số vòng poll `used->idx` của **mọi** request từ lúc nạp ảnh.
///
/// Một biến `static` (không `unsafe`, chỉ `AtomicU64`) để **chương trình** in được phép đo A/B mà
/// không cần giữ `&Blksrv` (nó bị chuyển vào `Fs`): đường poll cũ tăng hàng nghìn/request, đường
/// ngắt thật gần như đứng yên.
static TOTAL_POLLS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// Số vòng poll `used->idx` **tích luỹ** từ lúc nạp ảnh (xem [`TOTAL_POLLS`]).
pub fn total_polls() -> u64 {
    TOTAL_POLLS.load(core::sync::atomic::Ordering::Relaxed)
}

/// **`KT-474b`** — line PLIC của **PCI INTx** trên QEMU `virt` (bus 0) từ `(dev, pin)`.
///
/// Cùng bảng `interrupt-map` mà `KT-474` đã kiểm cho `virtio-input`
/// (`/soc/pci@30000000`): swizzle pin A..D theo device ⇒ `IRQ = 32 + (dev + pin - 1) % 4`.
/// `pin == 0` (không dùng INTx), `pin > 4`, `dev > 31` ⇒ `None` — fail-closed, **không đoán**
/// line (một line ma vẫn `GetLine` được trên PLIC và driver sẽ chờ vô vọng).
pub const fn intx_line(dev: u8, pin: u8) -> Option<u16> {
    if pin == 0 || pin > 4 || dev > 31 {
        return None;
    }
    Some(32 + ((dev as u16 + pin as u16 - 1) % 4))
}

/// Tầng **giao thức** của driver: bọc [`vifast_virtio::blkdev::Blk`] và **không** giữ tài nguyên
/// phần cứng nào (BAR/DMA do caller truyền vào từng thao tác).
///
/// Nhờ chữ ký generic (`B: MmioBus`, `D: DmaPool`) đúng như `blkdev` yêu cầu, cùng **một** đoạn
/// mã chạy được trên:
///
/// * ảnh thật: `B = BarWindow`, `D = DmaArena` (qua [`Blksrv`]);
/// * host test: `B = FakeBus`, `D = FakeDma` (`vifast-virtio-u --features fake`) — `KT-422` kiểm
///   `init`/`read`/`write`/`flush`/`OutOfRange`/`IOERR`/`Timeout` mà 0 cap, 0 QEMU.
pub struct BlkDriver {
    /// Giao thức + bộ đếm của `vifast-virtio` (một nguồn với kernel).
    blk: Blk,
    /// Bốn địa chỉ capability + định danh PCI đọc lúc init.
    transport: Transport,
    /// Số đo init (capacity/queue/feature/BAR) — `Copy`, in evidence.
    report: BlkReport,
    /// Trần vòng poll của từng request.
    spin_limit: u64,
    /// **`KT-474b`** — tổng **vòng poll** đã tiêu cho mọi request (đo A/B: ngắt thật ⇒ về ~0).
    polls: core::sync::atomic::AtomicU64,
}

impl BlkDriver {
    /// Khởi tạo trên `transport` + cặp `(bus, dma)` đã dựng; **không** đụng tài nguyên nào khác.
    ///
    /// `report` là báo cáo PCI **đã kiểm** (dùng [`check_report`] để kiểm id/class trước). Đường
    /// sản phẩm đi qua [`Blksrv::new`]; đường host test dựng `PciReport` của thiết bị giả rồi gọi
    /// trực tiếp hàm này.
    pub fn init<B: MmioBus, D: DmaPool>(
        report: &PciReport,
        bus: &mut B,
        dma: &mut D,
    ) -> Result<Self, BlksrvError> {
        check_report(report)?;
        let transport = Transport::from_report(report);
        Self::bring_up(&transport, bus, dma)
    }

    /// Init trên một `Transport` cụ thể (dùng bởi [`Blksrv::new`] sau khi `open` đã kiểm
    /// capability). `report` của `Blk::init` được giữ lại để in evidence.
    fn bring_up<B: MmioBus, D: DmaPool>(
        transport: &Transport,
        bus: &mut B,
        dma: &mut D,
    ) -> Result<Self, BlksrvError> {
        Self::bring_up_platform(transport, bus, dma, false)
    }

    /// **`KT-456`** — [`Self::bring_up`] với khai báo **bảng IOVA** (`accept_platform`): khi
    /// `true`, driver nhận `VIRTIO_F_ACCESS_PLATFORM` (bit 33) nếu thiết bị chào — bắt buộc với
    /// thiết bị nằm sau `virtio-iommu` (QEMU từ chối `FEATURES_OK` nếu thiếu; đo ở `KT-456`) và
    /// mọi địa chỉ ring là **IOVA** (arena đã `Frame.MapIo`, xem [`IommuProof`]).
    fn bring_up_platform<B: MmioBus, D: DmaPool>(
        transport: &Transport,
        bus: &mut B,
        dma: &mut D,
        accept_platform: bool,
    ) -> Result<Self, BlksrvError> {
        let blk = Blk::new();
        let report = blk
            .init_with_platform(bus, transport, dma, accept_platform)
            .map_err(BlksrvError::Stage)?;
        Ok(Self {
            blk,
            transport: *transport,
            report,
            spin_limit: SPIN_LIMIT,
            polls: core::sync::atomic::AtomicU64::new(0),
        })
    }

    /// Đổi trần vòng poll (host test ca `Timeout` dùng trần nhỏ; sản phẩm giữ [`SPIN_LIMIT`]).
    pub fn set_spin_limit(&mut self, limit: u64) {
        self.spin_limit = limit;
    }

    /// `true` ⇔ `Blk::init` đã xong (`DRIVER_OK` + queue bật).
    pub fn ready(&self) -> bool {
        self.blk.ready()
    }

    /// Dung lượng thiết bị theo sector 512 B (đọc từ `virtio_blk_config` lúc init).
    pub fn capacity_sectors(&self) -> u64 {
        self.blk.capacity_sectors()
    }

    /// `true` ⇔ đã đàm phán `VIRTIO_BLK_F_FLUSH` (bit 9) — thiếu thì [`Self::flush`] trả
    /// [`BlkError::Unsupported`] (**không** gửi lệnh của feature chưa đàm phán, spec §5.2.3).
    pub fn flush_ok(&self) -> bool {
        self.blk.flush_ok()
    }

    /// Bộ đếm giao thức (`requests`/`reads`/`writes`/`flushes`/`errors`/`notifies`/`timeouts`/…).
    pub fn stats(&self) -> Stats {
        self.blk.stats()
    }

    /// Số đo init (vendor/device/BAR/caps/capacity/queue/feature/PA vùng DMA).
    pub fn report(&self) -> BlkReport {
        self.report
    }

    /// Địa chỉ bốn vùng capability (PA gốc của BAR + offset).
    pub fn transport(&self) -> Transport {
        self.transport
    }

    /// **`KT-474b`** — tổng số **vòng poll** `used->idx` đã tiêu từ lúc init (phép đo A/B: đường
    /// poll cũ tăng theo hàng nghìn/request; đường ngắt thật gần như đứng yên).
    pub fn polls(&self) -> u64 {
        self.polls.load(core::sync::atomic::Ordering::Relaxed)
    }

    /// Đọc **một** sector 512 B; `lba` ngoài dung lượng ⇒ [`BlkError::OutOfRange`] **trước** khi
    /// phát request (không để thiết bị treo vì yêu cầu vô lý).
    pub fn read_sector<B: MmioBus, D: DmaPool>(
        &self,
        bus: &mut B,
        dma: &mut D,
        lba: u32,
        out: &mut [u8; SECTOR_BYTES],
    ) -> Result<(), BlksrvError> {
        let mut clock = PollClock::new(self.spin_limit, &self.polls);
        self.blk
            .read_sector(bus, dma, &mut clock, lba, out)
            .map_err(BlksrvError::Device)
    }

    /// Ghi **một** sector 512 B; kiểm dải trước như [`Self::read_sector`].
    pub fn write_sector<B: MmioBus, D: DmaPool>(
        &self,
        bus: &mut B,
        dma: &mut D,
        lba: u32,
        data: &[u8; SECTOR_BYTES],
    ) -> Result<(), BlksrvError> {
        let mut clock = PollClock::new(self.spin_limit, &self.polls);
        self.blk
            .write_sector(bus, dma, &mut clock, lba, data)
            .map_err(BlksrvError::Device)
    }

    /// `VIRTIO_BLK_T_FLUSH` — **thật** (không no-op) và chỉ gửi khi đã đàm phán `FLUSH`
    /// (spec §5.2.3).
    pub fn flush<B: MmioBus, D: DmaPool>(
        &self,
        bus: &mut B,
        dma: &mut D,
    ) -> Result<(), BlksrvError> {
        let mut clock = PollClock::new(self.spin_limit, &self.polls);
        self.blk
            .flush(bus, dma, &mut clock)
            .map_err(BlksrvError::Device)
    }

    /// **`KT-474b`** — [`Self::read_sector`] trên đồng hồ **ngắt thật** ([`IrqClock`]): lần poll
    /// đầu của request chặn trên `wait` thay vì quay vòng. Trần vòng **không đổi**
    /// ([`SPIN_LIMIT`]) nên thiết bị treo vẫn `Timeout`.
    pub fn read_sector_wait<B: MmioBus, D: DmaPool, W: IrqWait>(
        &self,
        bus: &mut B,
        dma: &mut D,
        wait: &mut W,
        lba: u32,
        out: &mut [u8; SECTOR_BYTES],
    ) -> Result<(), BlksrvError> {
        let mut clock = IrqClock::new(self.spin_limit, wait, &self.polls);
        self.blk
            .read_sector(bus, dma, &mut clock, lba, out)
            .map_err(BlksrvError::Device)
    }

    /// **`KT-474b`** — [`Self::write_sector`] trên đồng hồ ngắt thật.
    pub fn write_sector_wait<B: MmioBus, D: DmaPool, W: IrqWait>(
        &self,
        bus: &mut B,
        dma: &mut D,
        wait: &mut W,
        lba: u32,
        data: &[u8; SECTOR_BYTES],
    ) -> Result<(), BlksrvError> {
        let mut clock = IrqClock::new(self.spin_limit, wait, &self.polls);
        self.blk
            .write_sector(bus, dma, &mut clock, lba, data)
            .map_err(BlksrvError::Device)
    }

    /// **`KT-474b`** — [`Self::flush`] trên đồng hồ ngắt thật.
    pub fn flush_wait<B: MmioBus, D: DmaPool, W: IrqWait>(
        &self,
        bus: &mut B,
        dma: &mut D,
        wait: &mut W,
    ) -> Result<(), BlksrvError> {
        let mut clock = IrqClock::new(self.spin_limit, wait, &self.polls);
        self.blk
            .flush(bus, dma, &mut clock)
            .map_err(BlksrvError::Device)
    }
}

/// Kiểm **thuần** báo cáo PCI trước mọi lần chạm thiết bị: đúng `virtio-blk` + đúng class ổ đĩa.
pub fn check_report(report: &PciReport) -> Result<(), BlksrvError> {
    if !is_virtio_blk(report.vendor, report.device) {
        return Err(BlksrvError::NotFound);
    }
    if report.class != CLASS_BLK {
        return Err(BlksrvError::WrongClass);
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Tầng thiết bị — tìm/claim/BAR/DMA rồi uỷ thác cho `BlkDriver`
// ---------------------------------------------------------------------------------------------

/// **Driver virtio-blk U-mode hoàn chỉnh**: BAR đã claim + arena DMA + [`BlkDriver`] + bộ đếm lỗi.
///
/// Sở hữu tài nguyên (không `Copy`): `MmioRegion` của BAR, [`DmaArena`] (token `!Copy` — 1 vùng
/// DMA ↔ 1 driver, `KT-420d`), và tay nắm giao thức. Mỗi thao tác dựng lại
/// [`BarWindow`] trên đúng cửa sổ BAR đó (rẻ: 2 trường), nên không có `self`-referential borrow.
///
/// **Không có `Drop`**: U-mode không có syscall `Unmap`/`Revoke` cho driver (và ABI chưa mở), nên
/// vòng đời cap/mapping do **kernel** thu hồi khi tiến trình thoát — `KT-422c` kiểm bằng
/// `cspace`/PTE sau khi chương trình kết thúc (khuôn `KT-419e`). Driver chỉ cần fail-closed khi
/// khởi tạo; không tự "dọn" nửa vời.
pub struct Blksrv {
    /// Cửa sổ MMIO của BAR (`[bar_pa, bar_pa + bar_size)` ánh xạ tại `bar_va`).
    bar: MmioRegion,
    /// PA gốc của BAR — mốc dịch địa chỉ tuyệt đối của `Transport` sang offset cửa sổ.
    bar_pa: u64,
    /// Arena DMA (token đã tiêu thụ): ring + request/status + đệm dữ liệu.
    arena: DmaArena,
    /// Tầng giao thức dùng chung với host test.
    driver: BlkDriver,
    /// Truy cập MMIO bị `BarWindow` từ chối, cộng dồn qua mọi thao tác — **phải 0**.
    mmio_faults: u32,
    /// Truy cập DMA bị `DmaArena` từ chối, cộng dồn qua mọi thao tác — **phải 0**.
    dma_faults: u32,
    /// PA **thật** của arena DMA (`Frame.GetAddress`/`map_from_cap`) — luôn là PA, kể cả khi
    /// thiết bị thấy IOVA khác (`KT-456`).
    dma_pa: u64,
    /// Địa chỉ **thiết bị** của arena DMA: `= dma_pa` khi vắng IOMMU, `= iova` khi có.
    device_base: u64,
    /// **`KT-456`** — bằng chứng bảo vệ DMA (`Some` ⇔ `IOSpace` do U-mode cấp + `Attach` +
    /// `MapIo(iova ≠ pa)` + ca âm canary + đối chứng dương đã chạy).
    iommu: Option<IommuProof>,
}

/// **`KT-456`** (`D2-321` Đợt 3a Slot 3) — bằng chứng **bảo vệ DMA thật** bằng
/// `virtio-iommu` của một driver U-mode:
///
/// * `domain` — `domain` core cấp cho `IOSpace` (chỉ chẩn đoán; quyền uỷ thác luôn là cap
///   `IOSpace`, `D2-274`);
/// * `iova`/`pa` — **khác nhau** (điều kiện của `KT-456`: DMA đi qua **dịch địa chỉ** thật, không
///   phải trùng PA);
/// * `blocked`/`canary_intact` — ca âm: gỡ mapping ⇒ request **không** hoàn tất và **không** byte
///   nào trong đệm dữ liệu bị ghi (thiết bị bị IOMMU chặn);
/// * `positive` — đối chứng dương: map lại **cùng** IOVA ⇒ **cùng** request đọc **thành công**
///   (phép chặn ở trên là do mapping, không phải thiết bị/queue chết).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IommuProof {
    /// `domain` của `IOSpace` do core cấp.
    pub domain: u64,
    /// IOVA mà arena DMA được map vào.
    pub iova: u64,
    /// PA thật của arena DMA.
    pub pa: u64,
    /// Request trong ca âm **không** hoàn tất (thiết bị không DMA được).
    pub blocked: bool,
    /// Canary trong đệm dữ liệu còn **nguyên vẹn** sau ca âm.
    pub canary_intact: bool,
    /// Đối chứng dương sau khi map lại IOVA + reset queue.
    pub positive: bool,
}

impl Blksrv {
    /// Dựng driver từ cap boot + cửa sổ ECAM đã map + kênh invocation.
    ///
    /// Chuỗi (thứ tự là hợp đồng — `D2-274` §2 / `D2-275` §3):
    ///
    /// 1. `BootCaps::{require_scan,require_claim}` — thiếu cap ⇒ [`DriverError::NotSupported`]
    ///    **trước** mọi lần chạm phần cứng;
    /// 2. [`locate`] — quét ECAM tìm `0x1af4:0x1001|0x1042` (**không** hardcode BDF), class
    ///    `01:00:00`;
    /// 3. [`probe`] — đo BAR + đọc 4 capability virtio + bật `command.{memory,bus_master}` ⇒
    ///    `PciReport` (một nguồn cho `Transport`/`open`);
    /// 4. `IOSpace.Attach` **tuỳ chọn** (`plan.ios_slot`) — vắng IOMMU (`NotSupported 18`) là
    ///    đường bình thường (`IOVA = PA`); có IOMMU mà chưa `MapIo` ⇒ fail-closed **trước** khi
    ///    tiêu tài nguyên;
    /// 5. `pcidrv::claim` — `Retype(Frame,21)` từ `pci_mmio` → `GetAddress` → `Map(device,RW,U)`;
    /// 6. [`bar_window`] — BAR **phải** nằm trong khung 2 MiB vừa claim ⇒ `bar_va`;
    /// 7. DMA: `Retype(Frame,12)` từ `ram_untyped` → [`DmaRegion::map_from_cap`] → token
    ///    (`IOVA = PA`, `pa` do `Frame.GetAddress` trả);
    /// 8. `vifast_virtio_u::open` + [`BlkDriver`] — `Blk::init` đàm phán feature/queue.
    pub fn new<I: Invoke>(
        caps: &BootCaps,
        ecam: &Ecam,
        inv: &mut I,
        plan: &OpenPlan,
    ) -> Result<Self, BlksrvError> {
        // (0)..(4) giống hệt [`Self::new_mapped`] — tách để hai đường không lệch nhau.
        let (bdf, report, iommu_domain) = Self::prepare(caps, ecam, inv, plan)?;
        // (5) BAR: Frame 2 MiB từ Untyped **Device**, PA thật từ `Frame.GetAddress`.
        let claimed = claim(inv, caps, bdf, plan.bar_va, plan.bar_slot, SIZE_BITS_2M)
            .map_err(BlksrvError::Driver)?;
        Self::finish(caps, inv, plan, &report, &claimed, iommu_domain)
    }

    /// **`KT-422c`** — như [`Self::new`] nhưng **BAR đã map sẵn** từ cap `Frame` 2 MiB (ô
    /// `pci_mmio` của ảnh sản phẩm là **Frame** sau cutover: kernel tạo `add_boot_frame` ở leaf
    /// BAR — không cần `Untyped` Device, tiết kiệm 1 khe `Untyped` cho `fs_qemu` khi ảnh có
    /// **cả** netsrv: 6/6 khe đã dùng).
    ///
    /// `bar_pa` = `Frame.GetAddress(ô 39)` từ chương trình (PA **thật**, không hằng). Bước (6)
    /// vẫn kiểm BAR nằm trong khung 2 MiB như đường `claim` — cùng `bar_window`, cùng fail-closed.
    pub fn new_mapped<I: Invoke>(
        caps: &BootCaps,
        ecam: &Ecam,
        inv: &mut I,
        plan: &OpenPlan,
        bar_pa: u64,
    ) -> Result<Self, BlksrvError> {
        let (_bdf, report, iommu_domain) = Self::prepare(caps, ecam, inv, plan)?;
        let claimed = Claimed {
            pa: bar_pa,
            va: plan.bar_va,
            frame_slot: plan.bar_slot,
            size_bits: SIZE_BITS_2M,
        };
        Self::finish(caps, inv, plan, &report, &claimed, iommu_domain)
    }

    /// Bước (0)..(4) dùng chung: kiểm kế hoạch/cap, tìm thiết bị, đo cấu hình, IOMMU tuỳ chọn.
    ///
    /// Trả thêm `Option<domain>`: `Some` ⇔ **có** IOMMU thật (`Attach` thành công) — bước (7b)
    /// **buộc** phải `MapIo` ở `iova != pa` rồi mới cho DMA.
    fn prepare<I: Invoke>(
        caps: &BootCaps,
        ecam: &Ecam,
        inv: &mut I,
        plan: &OpenPlan,
    ) -> Result<(Bdf, PciReport, Option<u64>), BlksrvError> {
        // (0) Kế hoạch phải **không** tự chồng ô: hai cap ghi cùng một ô là lỗi lập trình của
        //     caller (driver không tự chọn ô — `D2-274` §2), phát hiện **trước** mọi invocation.
        if plan.bar_slot == plan.dma_slot
            || plan.ios_slot == Some(plan.bar_slot)
            || plan.ios_slot == Some(plan.dma_slot)
        {
            return Err(BlksrvError::InvalidPlan);
        }
        // (1) Cap boot — fail-closed trước mọi invocation/MMIO.
        caps.require_scan().map_err(BlksrvError::Driver)?;
        caps.require_claim().map_err(BlksrvError::Driver)?;
        // (2)+(3) Tìm thiết bị theo danh tính (không hardcode BDF) rồi đo/đọc cấu hình.
        let bdf = locate(ecam)?;
        let report = probe(ecam, bdf)?;
        // (4) IOMMU **tuỳ chọn** — hỏi **trước** khi tiêu tài nguyên: vắng (`NotSupported 18`)
        //     là đường bình thường ⇒ `IOVA = PA`; có IOMMU ⇒ bước (7b) **buộc** `MapIo`
        //     (`iova != pa`), không DMA bằng PA khi thiết bị đã nằm sau IOMMU (`KT-456`).
        let iommu_domain = match plan.ios_slot {
            Some(slot) => accept_attach(attach(inv, caps, bdf, slot))?,
            None => None,
        };
        Ok((bdf, report, iommu_domain))
    }

    /// Bước (5)..(8) dùng chung sau khi đã có `Claimed` (từ `claim` **hoặc** từ Frame đã map).
    fn finish<I: Invoke>(
        caps: &BootCaps,
        inv: &mut I,
        plan: &OpenPlan,
        report: &PciReport,
        claimed: &Claimed,
        iommu_domain: Option<u64>,
    ) -> Result<Self, BlksrvError> {
        // (6) BAR phải nằm trong khung 2 MiB đã claim — sai ⇒ không đoán VA.
        let (bar_va, bar_pa) = bar_window(claimed, report.bar_base, report.bar_size)?;
        let bar = MmioRegion::new(bar_va as usize, report.bar_size as usize)
            .map_err(BlksrvError::Mmio)?;
        // (7) Arena DMA từ `ram_untyped`: `Retype(Frame,12)` rồi mint token qua `map_from_cap`
        //     (kernel cấp **cả** VA mapping lẫn PA — `D2-275` §3, không nhận VA thô).
        let frame = retype_frame(inv, caps.ram_untyped, SIZE_BITS_4K, plan.dma_slot)?;
        let (region, dma_pa) = DmaRegion::map_from_cap(
            u64::from(caps.self_vspace),
            frame,
            plan.dma_va as usize,
            DMA_BYTES,
        )
        .map_err(BlksrvError::Dma)?;
        // (7b) **`KT-456`** — IOMMU thật: `Frame.MapIo` arena DMA ở **IOVA khác PA** *trước* khi
        //      lập trình thiết bị, rồi mọi địa chỉ thiết bị thấy (`queue_desc`/`driver`/`device`,
        //      `req_pa`, `data_pa`, `status_pa`) là IOVA — DMA đi qua **dịch địa chỉ** của
        //      `virtio-iommu`, không phải trùng PA.
        let mut device_base = dma_pa;
        let mut mapped: Option<(u64, u64, u64, u64)> = None;
        if let Some(domain) = iommu_domain {
            let ios_slot = plan.ios_slot.ok_or(BlksrvError::InvalidPlan)?;
            let iova = plan.dma_iova.ok_or(BlksrvError::InvalidPlan)?;
            if iova & ((1u64 << SIZE_BITS_4K) - 1) != 0 || iova == dma_pa {
                return Err(BlksrvError::InvalidPlan);
            }
            map_io(inv, ios_slot, frame, iova, IO_RW).map_err(BlksrvError::Driver)?;
            device_base = iova;
            mapped = Some((domain, ios_slot, frame, iova));
        }
        let token = Token::new(region, 0, DMA_BYTES, device_base).map_err(BlksrvError::Dma)?;
        // (8) Adapter dựng `BarWindow`/`DmaArena` đã kiểm BAR/capability (một chỗ, `D2-110A`).
        let (transport, mut window, mut arena) =
            vifast_virtio_u::open(report, &bar, token).map_err(BlksrvError::Open)?;
        // **`KT-456`** — có IOMMU ⇒ thiết bị nằm sau `virtio-iommu`: nhận
        // `VIRTIO_F_ACCESS_PLATFORM` (bit 33) và mọi địa chỉ ring là IOVA (`device_base`).
        let mut driver = BlkDriver::bring_up_platform(
            &transport,
            &mut window,
            &mut arena,
            iommu_domain.is_some(),
        )?;
        // (9) **`KT-456`** — ca âm canary + đối chứng dương của **bảo vệ DMA** (0 đổi khi vắng
        //     IOMMU: `iommu_domain` = `None` ⇒ bỏ toàn bộ khối).
        let iommu = match mapped {
            Some((domain, ios_slot, frame, iova)) => Some(dma_protection_probe(
                inv,
                &mut driver,
                &transport,
                &mut window,
                &mut arena,
                ios_slot,
                frame,
                iova,
                domain,
                dma_pa,
            )?),
            None => None,
        };
        Ok(Self {
            bar,
            bar_pa,
            arena,
            driver,
            mmio_faults: 0,
            dma_faults: 0,
            dma_pa,
            device_base,
            iommu,
        })
    }

    /// Đổi trần vòng poll của từng request (giữ [`SPIN_LIMIT`] ở ảnh sản phẩm).
    pub fn set_spin_limit(&mut self, limit: u64) {
        self.driver.set_spin_limit(limit);
    }

    /// Đọc một sector 512 B (kiểm dải trước; poll có biên).
    pub fn read_sector(
        &mut self,
        lba: u32,
        out: &mut [u8; SECTOR_BYTES],
    ) -> Result<(), BlksrvError> {
        let mut window = BarWindow::new(&self.bar, self.bar_pa);
        let result = self
            .driver
            .read_sector(&mut window, &mut self.arena, lba, out);
        self.collect_faults(window.take_faults(), self.arena.take_faults());
        result
    }

    /// Ghi một sector 512 B, rồi (tuỳ caller) [`Self::flush`] để thiết bị đẩy cache xuống.
    pub fn write_sector(&mut self, lba: u32, data: &[u8; SECTOR_BYTES]) -> Result<(), BlksrvError> {
        let mut window = BarWindow::new(&self.bar, self.bar_pa);
        let result = self
            .driver
            .write_sector(&mut window, &mut self.arena, lba, data);
        self.collect_faults(window.take_faults(), self.arena.take_faults());
        result
    }

    /// `FLUSH` — trả [`BlkError::Unsupported`] nếu thiết bị **không** có feature `FLUSH`.
    pub fn flush(&mut self) -> Result<(), BlksrvError> {
        let mut window = BarWindow::new(&self.bar, self.bar_pa);
        let result = self.driver.flush(&mut window, &mut self.arena);
        self.collect_faults(window.take_faults(), self.arena.take_faults());
        result
    }

    /// **`KT-474b`** — [`Self::read_sector`] trên đường **ngắt thật** ([`IrqWait`]).
    pub fn read_sector_wait<W: IrqWait>(
        &mut self,
        wait: &mut W,
        lba: u32,
        out: &mut [u8; SECTOR_BYTES],
    ) -> Result<(), BlksrvError> {
        let mut window = BarWindow::new(&self.bar, self.bar_pa);
        let result = self
            .driver
            .read_sector_wait(&mut window, &mut self.arena, wait, lba, out);
        self.collect_faults(window.take_faults(), self.arena.take_faults());
        result
    }

    /// **`KT-474b`** — [`Self::write_sector`] trên đường **ngắt thật**.
    pub fn write_sector_wait<W: IrqWait>(
        &mut self,
        wait: &mut W,
        lba: u32,
        data: &[u8; SECTOR_BYTES],
    ) -> Result<(), BlksrvError> {
        let mut window = BarWindow::new(&self.bar, self.bar_pa);
        let result = self
            .driver
            .write_sector_wait(&mut window, &mut self.arena, wait, lba, data);
        self.collect_faults(window.take_faults(), self.arena.take_faults());
        result
    }

    /// **`KT-474b`** — [`Self::flush`] trên đường **ngắt thật**.
    pub fn flush_wait<W: IrqWait>(&mut self, wait: &mut W) -> Result<(), BlksrvError> {
        let mut window = BarWindow::new(&self.bar, self.bar_pa);
        let result = self.driver.flush_wait(&mut window, &mut self.arena, wait);
        self.collect_faults(window.take_faults(), self.arena.take_faults());
        result
    }

    /// **`KT-474b`** — đọc (và do đó **xoá**) thanh `ISR` của thiết bị: `virtio-pci` legacy
    /// `ISR_STATUS` là nguồn mức của INTx — phải đọc **sau** khi completion đã về và **trước**
    /// `IrqHandler.Ack` (unmask), đúng thứ tự `KT-474` đã kiểm cho `virtio-input`. Ack trước khi
    /// đọc ISR ⇒ line level còn cao ⇒ PLIC báo lại ngay (bão ngắt).
    pub fn read_isr(&mut self) -> u8 {
        let window = BarWindow::new(&self.bar, self.bar_pa);
        let isr = self.driver.transport().isr;
        let byte = window.read8(isr);
        window.take_faults();
        byte
    }

    /// Cộng dồn bộ đếm lỗi của cửa sổ BAR + arena DMA vào bộ đếm **của driver** (evidence
    /// `mmio_faults=0 dma_faults=0` phủ **mọi** thao tác, không chỉ thao tác cuối).
    fn collect_faults(&mut self, mmio: u32, dma: u32) {
        self.mmio_faults = self.mmio_faults.saturating_add(mmio);
        self.dma_faults = self.dma_faults.saturating_add(dma);
    }

    /// Dung lượng theo sector 512 B (đọc từ thiết bị).
    pub fn capacity_sectors(&self) -> u64 {
        self.driver.capacity_sectors()
    }

    /// `true` ⇔ đã init xong.
    pub fn ready(&self) -> bool {
        self.driver.ready()
    }

    /// `true` ⇔ đã đàm phán `VIRTIO_BLK_F_FLUSH`.
    pub fn flush_ok(&self) -> bool {
        self.driver.flush_ok()
    }

    /// Bộ đếm giao thức.
    pub fn stats(&self) -> Stats {
        self.driver.stats()
    }

    /// **`KT-474b`** — tổng số vòng poll `used->idx` (xem [`BlkDriver::polls`]).
    pub fn polls(&self) -> u64 {
        self.driver.polls()
    }

    /// Số đo init.
    pub fn report(&self) -> BlkReport {
        self.driver.report()
    }

    /// Truy cập MMIO bị từ chối từ lúc init (phải 0).
    pub fn mmio_faults(&self) -> u32 {
        self.mmio_faults
    }

    /// Truy cập DMA bị từ chối từ lúc init (phải 0).
    pub fn dma_faults(&self) -> u32 {
        self.dma_faults
    }

    /// `true` ⇔ địa chỉ thiết bị dùng cho DMA là **PA** (ảnh không có IOMMU — `D2-275` Q5).
    ///
    /// **`KT-456`** — có IOMMU thật (`iommu()` = `Some`) thì `false`: mọi địa chỉ thiết bị là
    /// IOVA của arena đã `Frame.MapIo`, **không** phải PA.
    pub const fn iova_pa(&self) -> bool {
        self.iommu.is_none()
    }

    /// **`KT-456`** — PA **thật** của arena DMA (`Frame.GetAddress`/`map_from_cap`): khi có IOMMU
    /// con số này **khác** [`Self::device_base`] (đó là toàn bộ bằng chứng `iova != pa`).
    pub const fn dma_pa(&self) -> u64 {
        self.dma_pa
    }

    /// **`KT-456`** — địa chỉ **thiết bị** của arena DMA (`= dma_pa` khi vắng IOMMU, `= iova`
    /// khi `IOSpace`/`Attach`/`MapIo` đã chạy).
    pub const fn device_base(&self) -> u64 {
        self.device_base
    }

    /// **`KT-456`** — bằng chứng bảo vệ DMA (`None` ⇔ ảnh không có IOMMU: `IOVA = PA`).
    pub const fn iommu(&self) -> Option<IommuProof> {
        self.iommu
    }

    /// Cỡ BAR đã claim (byte).
    pub const fn bar_size(&self) -> usize {
        self.bar.len()
    }

    /// PA gốc của BAR (evidence `bar base=…`).
    pub const fn bar_pa(&self) -> u64 {
        self.bar_pa
    }

    /// VA của cửa sổ BAR trong VSpace của tiến trình (evidence `bar va=…`).
    pub const fn bar_va(&self) -> usize {
        self.bar.base()
    }
}

// ---------------------------------------------------------------------------------------------
// Phần thuần: tìm thiết bị, đo BAR, toán VA cửa sổ, quyết định IOVA — host test được 100 %
// ---------------------------------------------------------------------------------------------

/// Quét ECAM tìm `virtio-blk` — **không** hardcode BDF (`D2-275` §2.2).
///
/// Thử hai device id mà `vifast_virtio::pci` chấp nhận (`0x1001` transitional, `0x1042`
/// modern-only) rồi **kiểm class**: đúng id mà class ≠ [`CLASS_BLK`] ⇒ [`BlksrvError::WrongClass`]
/// (không im lặng nhận một thiết bị khác).
pub fn locate(ecam: &Ecam) -> Result<Bdf, BlksrvError> {
    for device in [VIRTIO_BLK_MODERN, VIRTIO_BLK_MODERN_ONLY] {
        if let Some(bdf) = ecam.find(vifast_pcidrv::Match::Ids {
            vendor: VENDOR_VIRTIO,
            device,
        }) {
            // `ids()` trả `(vendor, device, class_rev)`; `class_rev` = `revision | prog_if<<8 |
            // subclass<<16 | class<<24` ⇒ dịch 8 bit là **mã class 24 bit** đúng thứ tự PCI.
            let class = ecam.ids(bdf).2 >> 8;
            if class != CLASS_BLK {
                return Err(BlksrvError::WrongClass);
            }
            return Ok(bdf);
        }
    }
    Err(BlksrvError::NotFound)
}

/// Đo BAR + đọc 4 capability virtio + bật `command` của function `bdf` ⇒ [`PciReport`].
///
/// Tái dùng **nguyên** quy tắc PCI của `vifast-virtio` (`bar_of_any`/`Ecam::bar`/`parse_caps` —
/// `D2-110A`): driver không tự mask BAR, không tự đi danh sách capability. `PciReport` là đầu vào
/// duy nhất của `vifast_virtio_u::open`, nên "cái driver đo" và "cái adapter kiểm" là **một**.
pub fn probe(ecam: &Ecam, bdf: Bdf) -> Result<PciReport, BlksrvError> {
    let (vendor, device, class_rev) = ecam.ids(bdf);
    if !is_virtio_blk(vendor, device) {
        return Err(BlksrvError::NotFound);
    }
    let class = class_rev >> 8;
    if class != CLASS_BLK {
        return Err(BlksrvError::WrongClass);
    }
    let (bar_index, bar_kind, bar_size) = {
        let mut cfg = ecam.cfg(bdf);
        vifast_pcidrv::bar_of_any(&mut cfg).ok_or(BlksrvError::BarUnassigned)?
    };
    if bar_size < BAR_MIN_BYTES || bar_kind == BarKind::Io {
        return Err(BlksrvError::BarUnassigned);
    }
    let (bar_base, bar) = ecam.bar(bdf, bar_index).ok_or(BlksrvError::BarUnassigned)?;
    if bar_base == 0 || bar.size != bar_size || bar.kind != bar_kind {
        return Err(BlksrvError::BarUnassigned);
    }
    let cfg = ecam.cfg(bdf);
    let caps = parse_caps(&cfg).map_err(|_| BlksrvError::Capability)?;
    if caps.bar != bar_index {
        return Err(BlksrvError::Capability);
    }
    for cap in [caps.common, caps.notify, caps.device, caps.isr] {
        let end = u64::from(cap.offset)
            .checked_add(u64::from(cap.length))
            .ok_or(BlksrvError::Capability)?;
        if cap.bar != bar_index || end > bar_size || cap.length == 0 {
            return Err(BlksrvError::Capability);
        }
    }
    let revision = cfg.read8(CFG_REVISION);
    let prog_if = cfg.read8(CFG_PROG_IF);
    let subclass = cfg.read8(CFG_SUBCLASS);
    let header_type = cfg.read8(CFG_HEADER_TYPE);
    let command = enable_bus_master(ecam, bdf)?;
    Ok(PciReport {
        access: 0,
        ecam_base: 0,
        functions_seen: 1,
        bus: bdf.bus,
        dev: bdf.dev,
        func: bdf.func,
        vendor,
        device,
        class,
        revision,
        subclass,
        prog_if,
        header_type,
        bar_index,
        bar_kind: bar.kind,
        bar_size,
        bar_base,
        bar_assigned: bar_base,
        bar_readback: bar_base,
        command,
        caps,
        ecam_addr: 0,
        ecam_pa: 0,
        ecam_va: 0,
        other_bars: 0,
        reserved_ranges: 0,
        overlap_checked: false,
        cap_ranges_ok: true,
    })
}

/// Bật `command.memory_space | command.bus_master` (PCI §6.2.2) rồi **đọc lại**.
///
/// Thiết bị virtio **cần** bus master để DMA; firmware/kernel có thể đã bật (idempotent), nhưng
/// driver U-mode không được giả định: đọc lại không đủ bit ⇒ [`BlksrvError::EnableFailed`]
/// (thiết bị sẽ DMA vào hư không — fail-closed **trước** khi phát request).
pub fn enable_bus_master(ecam: &Ecam, bdf: Bdf) -> Result<u16, BlksrvError> {
    let required = COMMAND_MEMORY | COMMAND_BUS_MASTER;
    let mut cfg = ecam.cfg(bdf);
    let command = cfg.read16(CFG_COMMAND);
    if command & required != required {
        cfg.write16(CFG_COMMAND, command | required);
    }
    let after = cfg.read16(CFG_COMMAND);
    if after & required != required {
        return Err(BlksrvError::EnableFailed);
    }
    Ok(after)
}

/// Địa chỉ VA của BAR trong khung 2 MiB vừa `claim` — kiểm **BAR nằm trong khung** bằng số học
/// có tràn (không đoán địa chỉ).
///
/// Trả `(bar_va, bar_pa)`: `bar_pa` = `report.bar_base` (địa chỉ **thiết bị** mà
/// `Transport::from_report` dùng), `bar_va` = VA mà driver thật sự đọc/ghi.
pub fn bar_window(
    claimed: &Claimed,
    bar_base: u64,
    bar_size: u64,
) -> Result<(u64, u64), BlksrvError> {
    let bytes = 1u64
        .checked_shl(u32::try_from(claimed.size_bits).map_err(|_| BlksrvError::InvalidPlan)?)
        .ok_or(BlksrvError::InvalidPlan)?;
    if bar_size == 0 || bar_size > bytes {
        return Err(BlksrvError::BarOutsideWindow);
    }
    let offset = bar_base
        .checked_sub(claimed.pa)
        .ok_or(BlksrvError::BarOutsideWindow)?;
    let end = offset
        .checked_add(bar_size)
        .ok_or(BlksrvError::BarOutsideWindow)?;
    if end > bytes {
        return Err(BlksrvError::BarOutsideWindow);
    }
    let bar_va = claimed
        .va
        .checked_add(offset)
        .ok_or(BlksrvError::BarOutsideWindow)?;
    Ok((bar_va, bar_base))
}

/// **`KT-456`** — quyết định chế độ DMA từ kết quả `IOSpace.Attach`:
///
/// * `Err(NotSupported 18)` — nền tảng/ảnh **không** có IOMMU ⇒ `Ok(None)`: `IOVA = PA` là
///   đường **bình thường** (`D2-275` Q5), 0 đổi hành vi so với trước `KT-456`;
/// * `Ok(domain)` — có IOMMU thật ⇒ `Ok(Some(domain))`: bước (7b) **buộc** `Frame.MapIo` ở
///   `iova != pa` trước khi DMA (fail-closed nếu caller không đưa `dma_iova`);
/// * lỗi khác — giữ **nguyên** mã ABI (không gộp thành 18).
///
/// Hàm **thuần** (không chạm phần cứng) nên host test đo được cả ba nhánh 0 syscall.
pub fn accept_attach(attached: Result<u64, DriverError>) -> Result<Option<u64>, BlksrvError> {
    match attached {
        Ok(domain) => Ok(Some(domain)),
        Err(DriverError::NotSupported) => Ok(None),
        Err(error) => Err(BlksrvError::Driver(error)),
    }
}

/// **`KT-456`** — ca âm **canary** + đối chứng dương của bảo vệ DMA trên arena đã map IOVA:
///
/// 1. ghi [`DMA_CANARY`] vào **đệm dữ liệu** (offset [`DATA_OFF`] — chỗ thiết bị ghi khi
///    `VIRTIO_BLK_T_IN`);
/// 2. `Frame.UnmapIo(iova)` — gỡ **cả** khung khỏi bảng IOVA (hook IOMMU UNMAP thật);
/// 3. phát **một** request đọc: thiết bị **không** DMA được (IOMMU chặn) ⇒ request không hoàn
///    tất (`Timeout`) hoặc hoàn tất mà **không** ghi byte nào;
/// 4. canary còn **nguyên vẹn** ⇒ bằng chứng `canary_intact`;
/// 5. `Frame.MapIo(iova)` lại + **reset thiết bị + init lại queue** (`Blk::init` zero trang DMA
///    và đàm phán lại) — không để `avail`/`used` lệch vì request dang dở ở bước 3;
/// 6. **đối chứng dương**: cùng request, cùng IOVA, lần này **thành công** — chứng minh phép
///    chặn ở bước 3 là do **mapping**, không phải thiết bị/queue chết.
#[allow(clippy::too_many_arguments)]
fn dma_protection_probe<I: Invoke>(
    inv: &mut I,
    driver: &mut BlkDriver,
    transport: &Transport,
    window: &mut BarWindow<'_>,
    arena: &mut DmaArena,
    ios_slot: u64,
    frame: u64,
    iova: u64,
    domain: u64,
    dma_pa: u64,
) -> Result<IommuProof, BlksrvError> {
    let data = DATA_OFF;
    let end = data + SECTOR_BYTES;
    if end > arena.capacity() {
        return Err(BlksrvError::InvalidPlan);
    }
    // (1) Canary vào đệm dữ liệu (CPU ghi qua VA — không phải DMA).
    arena.bytes()[data..end].fill(DMA_CANARY);
    // (2) Gỡ mapping IOVA — hook UNMAP của `virtio-iommu`.
    unmap_io(inv, ios_slot, frame, iova).map_err(BlksrvError::Driver)?;
    // (3) Request trong lúc IOVA đã gỡ: thiết bị **không** chạm được trang DMA.
    let mut out = [0u8; SECTOR_BYTES];
    let blocked = driver
        .read_sector(window, arena, PROBE_LBA, &mut out)
        .is_err();
    // (4) Canary còn nguyên ⇔ không byte nào bị thiết bị ghi.
    let canary_intact = arena.bytes()[data..end].iter().all(|b| *b == DMA_CANARY);
    // (5a) Map lại **cùng** IOVA.
    map_io(inv, ios_slot, frame, iova, IO_RW).map_err(BlksrvError::Driver)?;
    // (5b) Reset thiết bị + init lại queue trên **cùng** trang DMA (`arena.reset()` cho bump
    //      allocator cấp lại đúng offset 0 ⇒ cùng IOVA, `Blk::init` zero + đàm phán lại).
    arena.reset();
    *driver = BlkDriver::bring_up_platform(transport, window, arena, true)?;
    // (6) Đối chứng dương — cùng request, cùng IOVA.
    let mut out2 = [0u8; SECTOR_BYTES];
    let positive = driver
        .read_sector(window, arena, PROBE_LBA, &mut out2)
        .is_ok();
    Ok(IommuProof {
        domain,
        iova,
        pa: dma_pa,
        blocked,
        canary_intact,
        positive,
    })
}

/// Quyết định chế độ IOVA từ kết quả `IOSpace.Attach` (`D2-275` Q5, ca âm `18`).
///
/// * `Err(NotSupported)` — nền tảng **không** có IOMMU (ảnh sản phẩm `rv`) ⇒ `IOVA = PA` là
///   đường **bình thường**, `Ok(())`;
/// * `Ok(domain)` — có IOMMU. KT-422 **chưa** cài `Frame.MapIo`, nên DMA qua bảng IOVA chưa được
///   phép: [`BlksrvError::IommuPresent`] (fail-closed — không `Ok` giả rồi DMA sai địa chỉ);
/// * lỗi khác — giữ **nguyên** mã ABI (không gộp thành 18).
pub fn pa_only(attached: Result<u64, DriverError>) -> Result<(), BlksrvError> {
    match attached {
        Ok(_domain) => Err(BlksrvError::IommuPresent),
        Err(DriverError::NotSupported) => Ok(()),
        Err(error) => Err(BlksrvError::Driver(error)),
    }
}

/// `Untyped.Retype(Frame, size_bits)` từ `untyped_slot` vào ô `dst`; trả ô đích kernel báo.
///
/// Tra `id` của object `Frame` **từ** `vifast_abi::CORE_OBJECTS` (sinh từ `spec/abi.toml` —
/// `D2-11`: driver không chép số 11), và dùng method id `UNTYPED_RETYPE` của spec.
///
/// Tách `pub` khỏi [`Blksrv::new`] để **host test** chứng minh **đúng chuỗi** invocation
/// `(cap, method, args)` của bước cấp Frame DMA (0 syscall thật) — cùng khuôn `pcidrv::claim`.
pub fn retype_frame<I: Invoke>(
    inv: &mut I,
    untyped_slot: u16,
    size_bits: u64,
    dst: u64,
) -> Result<u64, BlksrvError> {
    let frame = object_id("Frame").ok_or(BlksrvError::Capability)?;
    let (_, slot) = inv
        .invoke(u64::from(untyped_slot), RETYPE, [dst, frame, size_bits, 0])
        .map_err(|code| BlksrvError::Driver(DriverError::from_abi(code)))?;
    // Kernel trả ô đích ở `a1`; lệch ô caller xin ⇒ không dùng (tránh ghi nhầm cap).
    if slot != dst {
        return Err(BlksrvError::InvalidPlan);
    }
    Ok(slot)
}

/// `id` của một object lõi theo **tên** trong `spec/abi.toml` (qua `vifast-abi`).
fn object_id(name: &str) -> Option<u64> {
    let mut index = 0;
    while index < CORE_OBJECTS.len() {
        if CORE_OBJECTS[index].0.len() == name.len() && CORE_OBJECTS[index].0 == name {
            return Some(u64::from(CORE_OBJECTS[index].1));
        }
        index += 1;
    }
    None
}

// ---------------------------------------------------------------------------------------------
// Shim `_start` cho ELF chẩn đoán (`src/bin/elf-probe.rs`)
// ---------------------------------------------------------------------------------------------

/// Khai báo `_start` (`ENTRY` của `init/init.ld`) gọi `$main` cho crate `#![forbid(unsafe_code)]`.
///
/// `#[no_mangle]` là **thuộc tính unsafe** từ Rust 1.82: viết nó **trong** crate
/// `forbid(unsafe_code)` là lỗi biên dịch. Macro định nghĩa ở **crate này** có span thuộc crate
/// định nghĩa, nên chỗ mở rộng **không** bị `unsafe_code` của crate gọi bắt — cùng khuôn
/// `vifast_irq_entry` của `KT-419e`. Nhờ vậy `elf-probe` (ELF cho `objdump`) giữ nguyên
/// `#![forbid(unsafe_code)]` ở cấp crate: **0 `unsafe`** trong toàn bộ `v2/user/blksrv/**`.
#[macro_export]
macro_rules! elf_entry {
    ($main:path) => {
        #[no_mangle]
        pub extern "C" fn _start() -> ! {
            $main()
        }
    };
}

// ---------------------------------------------------------------------------------------------
// Hằng số dùng chung — tái xuất để `KT-422c`/test không chép số (`D2-11`)
// ---------------------------------------------------------------------------------------------

/// Số descriptor của queue `req` mà driver đặt (qua `Blk::init`).
pub const QUEUE: u16 = QUEUE_SIZE;
