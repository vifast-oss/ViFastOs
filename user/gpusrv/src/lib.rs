// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-423`** (`D2-275` §3 Q3/Q5, `D2-274` Q5) — `vifast-gpusrv`: driver **virtio-gpu 2D** chạy
//! ở **User Space** (`#![no_std]`, `#![forbid(unsafe_code)]`), 0 dòng `v2/kernel/`.
//!
//! # Vì sao crate này **không** viết lại driver
//!
//! Toàn bộ quyết định giao thức (`status`/feature/queue/ring/poll/sáu lệnh 2D/response) đã nằm
//! trong [`vifast_virtio::gpudev`] — crate **thuần** (`no_std`, 0 dependency, 0 `unsafe`) mà ba
//! platform kernel đang dùng. Crate này chỉ là lớp **U-mode** quanh nó:
//!
//! ```text
//! vifast_rt (ảnh U-mode) ─┐
//! vifast_pcidrv           ├─►  gpusrv (tệp này)
//!   BootCaps / Ecam /     │      ├─ dev: tìm thiết bị 0x1af4:0x1050|0x1010 + class 03:00:00,
//!   claim / Invoke        │      │        claim BAR, Retype(Frame,21) 2 MiB, map_from_cap
//! vifast_virtio_u         │      └─ GpuSrv: init + display_info + 6 lệnh 2D + teardown
//!   BarWindow / DmaArena  │             (gọi thẳng vifast_virtio::gpudev)
//! vifast_virtio::gpudev  ─┘
//! ```
//!
//! # Hợp đồng phần cứng (`D2-275` Q5, đo bằng số)
//!
//! * **Thiết bị**: vendor `0x1af4`, device `0x1050` (modern-only) **hoặc** `0x1010`
//!   (transitional), class `03:00:00` (Display controller / VGA) — [``dev::find``].
//! * **BDF không hardcode**: quét ECAM 2 MiB (`BootCaps::pci_ecam`) — QEMU đổi slot theo thứ tự
//!   `-device`, nên hằng BDF là flaky ([``dev::find``]).
//! * **BAR**: claim một `Frame` **2 MiB** từ `pci_mmio` (`Retype(Frame, 21)` + `Frame.GetAddress` +
//!   `Frame.Map(device, RW, U)`) — [``dev::claim_bar``]; `BAR` thật của virtio-gpu là 16 KiB nên
//!   phải ≤ [`MAX_BAR_BYTES`] (cùng Frame 2 MiB), kiểm **trước** khi map.
//! * **DMA**: `Retype(Frame, 21)` từ `ram_untyped` ⇒ **2 MiB PA liên tục** rồi
//!   `DmaRegion::map_from_cap` (kernel trả PA — driver **không** khai địa chỉ) — [``dev::reserve``].
//!   `IOVA = PA` vì ảnh sản phẩm `rv` **không** có IOMMU (`IOSpace.Attach` = `NotSupported 18`);
//!   `Attach` là **tuỳ chọn** — [``dev::attach_optional``].
//! * **Framebuffer**: 640×480×4 = **1.200 KiB** ([`FB_BYTES`]) nằm **trong** Frame 2 MiB, đặt sau
//!   trang điều khiển virtqueue ở offset [`FB_OFFSET`]; `attach_backing` gửi **19** mảnh
//!   ≤ 64 KiB ([`MAX_ATTACH_ENTRIES`], mảnh cuối 49.152 B).
//! * **Queue**: `controlq` = 0 (16 descriptor); `cursorq` = 1 **không** dùng (không có con trỏ).
//! * **Feature**: đúng `VIRTIO_F_VERSION_1` — **không** VIRGL/EDID/RESOURCE_BLOB (quyết định ở
//!   `vifast_virtio::gpu::negotiated_features`).
//! * **Poll bounded**: `used->idx` có trần vòng lặp qua [`vifast_virtio::blkdev::Clock`] — không
//!   treo ([`SpinClock`]).
//!
//! # Fail-closed
//!
//! Mọi chặng hỏng trả [`GpuError`] **có tên**: thiếu thiết bị ⇒ [`GpuError::NotFound`], `ram_untyped`
//! không đủ 2 MiB/hết mảnh ⇒ [`GpuError::NoMemory`], response lỗi của thiết bị ⇒
//! [`GpuError::Device`] mang đúng tên `ERR_*` (`resp_error_name`), hình học sai ⇒
//! [`GpuError::Geometry`]. Không `panic`, không `Ok` giả.
//!
//! # Phần **không** thuộc task này (`KT-423f`)
//!
//! PPM `screendump` sống (`gpu.sh` + `gpu_ppm.py`), `term.vidl`/`namesrv`, nối ảnh QEMU và xoá
//! `virtio_gpu.rs` khỏi kernel — **không** kiểm được trên host (không có `.ppm` trong repo;
//! so sánh sống thuộc `KT-423f`).
//!
//! # `KT-435` — terminal đồ hoạ ([`term`])
//!
//! [`term::Term`] dựng **trên** driver này: cùng framebuffer, cùng bảng font 8×8 của
//! `vifast_virtio::gpu` (một nguồn, `D2-110A`), thêm lưới 80×24, vòng scrollback 160 dòng và API
//! `write`/`puts`. `gpu_qemu` vẽ màn hình mẫu rồi `gpu.sh` chấm **từng pixel** (ảnh chụp PPM) +
//! **số pixel chữ** khớp với mô hình — xem `v2/test/boot/term_ppm.py`.

#![no_std]
#![forbid(unsafe_code)]
#![allow(clippy::too_many_arguments)]
// KT-754: `render` dùng `alloc` (String/Vec cho cây mẫu nhỏ, vẽ một lần) — allocator toàn cục do
// ảnh chủ cung cấp (`vifast-runtime` BumpAlloc khi `--cfg rt_alloc`, std khi host test).
extern crate alloc;

pub mod dev;
/// **`KT-435`** — terminal đồ hoạ trên framebuffer: lưới 8×8 ASCII 32..126, vòng scrollback
/// 160 dòng × 80 cột, API `write`/`puts`. Không đổi ABI (`term.vidl` vẫn là hợp đồng `put`/`get`
/// của `termsrv`; terminal này là **thêm một đường hiển thị** cạnh console UART).
pub mod render;
pub mod term;

use vifast_virtio::blkdev::{Clock, DEFAULT_SPIN_LIMIT};
use vifast_virtio::dma::DmaPool;
use vifast_virtio::gpu::{
    is_error_response, resp_error_name, CtrlHdr, Rect, RespDisplayInfo, SetScanout,
    VIRTIO_GPU_CMD_RESOURCE_DETACH_BACKING, VIRTIO_GPU_CMD_RESOURCE_UNREF,
    VIRTIO_GPU_RESP_OK_NODATA,
};
use vifast_virtio::gpudev::{Gpu, GpuReport, Stats};
use vifast_virtio::mmio::MmioBus;
use vifast_virtio::pcibus::PciReport;
use vifast_virtio::queue::{Desc, DescFlags, SplitQueue, VqLayout};

/// Cỡ `virtio_gpu_ctrl_hdr` (24 B) — mọi lệnh/response bắt đầu bằng nó.
pub use vifast_virtio::gpu::CTRL_HDR_BYTES;
/// Cỡ `virtio_gpu_resp_display_info` (408 B = 24 + 16 × 24).
pub use vifast_virtio::gpu::RESP_DISPLAY_INFO_BYTES;
/// Device id **modern-only** của virtio-gpu (`0x1050`).
pub use vifast_virtio::gpu::VIRTIO_GPU_MODERN;
/// Device id **transitional** của virtio-gpu (`0x1010`) — cùng driver.
pub use vifast_virtio::gpu::VIRTIO_GPU_TRANSITIONAL;
/// `resource_id` duy nhất driver dùng (màn hình chính).
pub use vifast_virtio::gpudev::RESOURCE_ID;
/// `scanout_id` duy nhất driver dùng (QEMU `-display none`: 0).
pub use vifast_virtio::gpudev::SCANOUT_ID;
/// Cỡ một mảnh `RESOURCE_ATTACH_BACKING` (64 KiB) và số mảnh (19).
pub use vifast_virtio::gpudev::{ATTACH_CHUNK_BYTES, MAX_ATTACH_ENTRIES};
/// Offset ring / vùng lệnh / vùng response **trong** trang điều khiển 4 KiB.
pub use vifast_virtio::gpudev::{
    CMD_BYTES, CMD_OFF, DMA_PAGE_BYTES, RESP_BYTES, RESP_OFF, RING_OFF,
};
/// Độ phân giải framebuffer driver tạo (pixel).
pub use vifast_virtio::gpudev::{FB_BYTES, FB_HEIGHT, FB_PAGES, FB_STRIDE, FB_WIDTH};
/// `vendor_id` của mọi thiết bị virtio (`spec` virtio 1.2 §4.1.2).
pub use vifast_virtio::pci::VENDOR_VIRTIO;

/// Class code PCI của thiết bị hiển thị — subclass `0x80` (**Other display**): đây là class
/// **thật** của `virtio-gpu-pci` (QEMU `hw/display/virtio-gpu-pci.c`: `PCI_CLASS_DISPLAY_OTHER`,
/// đo lại trên QEMU 11: `0x03_8000`; bản đầu của crate đoán `0x03_0000` nên `find` trả
/// `NotFound` dù kernel đã gán BAR — nợ `KT-423j-b`).
///
/// `probe_assigned` trả `class = (class << 16) | (subclass << 8) | prog_if`; giá trị này là **bộ
/// lọc thứ hai** sau `is_virtio_gpu` — một thiết bị virtio khác (net/blk) không được nhận nhầm.
pub const GPU_CLASS: u32 = 0x0003_8000;

/// Class code PCI của `virtio-vga` — subclass `0x00` (Display controller / VGA), **cùng**
/// device id `0x1050` và cùng driver 2D. Nhận cả hai subclass hiển thị; bộ lọc chỉ loại class
/// **không phải** `0x03` (vd network `0x02`).
pub const GPU_CLASS_VGA: u32 = 0x0003_0000;

/// `true` ⇔ `class` (24 bit) là **Display controller** mà driver nhận: `0x0380` (virtio-gpu-pci)
/// hoặc `0x0300` (virtio-vga).
pub const fn is_display_class(class: u32) -> bool {
    class == GPU_CLASS || class == GPU_CLASS_VGA
}

/// Cỡ khung DMA cấp cho driver = **2 MiB** (`Retype(Frame, 21)`, `D2-275` Q5).
///
/// Vì sao 2 MiB: framebuffer 1.200 KiB **phải liên tục vật lý** (mỗi mảnh `attach_backing` là một
/// dải PA liên tục) và kernel chỉ cấp Frame ở `size_bits ∈ {12, 21, 30}` (`single.rs:56`).
pub const DMA_FRAME_BYTES: usize = 2 * 1024 * 1024;

/// `size_bits` của khung DMA ([`DMA_FRAME_BYTES`] = `2^21`).
pub const DMA_FRAME_SIZE_BITS: u64 = 21;

/// Cỡ tối đa của BAR mà driver nhận: BAR phải nằm gọn trong **một** Frame [`DMA_FRAME_BYTES`]
/// (claim cấp đúng một khung 2 MiB — `D2-275` Q5). Virtio-gpu thật dùng 16 KiB.
pub const MAX_BAR_BYTES: u64 = DMA_FRAME_BYTES as u64;

/// Offset của framebuffer **trong** khung DMA 2 MiB.
///
/// Trang điều khiển virtqueue do `Gpu::init` cấp ở offset 0 (4 KiB); framebuffer đặt sau một khe
/// 64 KiB để (a) không chồng trang điều khiển, (b) chừa chỗ cho cấp phát khác nếu sau này driver
/// cần thêm trang. `FB_OFFSET + FB_BYTES = 1.294.336 B < 2 MiB` ⇒ vừa một Frame 2 MiB.
pub const FB_OFFSET: usize = 64 * 1024;

/// Bất biến biên dịch: framebuffer **phải** nằm gọn trong khung DMA `Retype(Frame, 21)`.
const _: () = assert!(FB_OFFSET + FB_BYTES <= DMA_FRAME_BYTES);
const _: () = assert!(DMA_FRAME_BYTES == 1 << DMA_FRAME_SIZE_BITS);
const _: () = assert!(MAX_ATTACH_ENTRIES == 19);

// ---------------------------------------------------------------------------------------------
// Lỗi
// ---------------------------------------------------------------------------------------------

/// Lỗi của driver — **mỗi biến thể là một bất biến bị vi phạm**, không có "lỗi khác".
///
/// `name()` là chuỗi **ổn định** để evidence in ra (`# gpu: … err=NoMemory`), không phải `Debug`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GpuError {
    /// Không có thiết bị `0x1af4:0x1050|0x1010` (hoặc có id nhưng class ≠ `03:00:00`).
    NotFound,
    /// `ram_untyped` không đủ 2 MiB / hết mảnh / DMA không phủ nổi framebuffer.
    NoMemory,
    /// Nền tảng/cap không có (IOMMU vắng: `IOSpace.Attach` = 18) — fail-closed.
    NotSupported,
    /// Tham số vô nghĩa (`InvalidArgument` 5).
    InvalidArgument,
    /// Căn lề sai (`Alignment` 6) — `va`/PA không căn cỡ Frame.
    Alignment,
    /// Lỗi ở chặng **PCI**; chuỗi là `stage` của [`vifast_virtio::pcibus::PciFail`].
    Pci(&'static str),
    /// Lỗi ABI do `pcidrv` trả (claim/attach/…), giữ **đúng** biến thể của nó.
    Claim(vifast_pcidrv::DriverError),
    /// Lỗi của cửa DMA (`DmaRegion::map_from_cap`/`DmaBuf::new`).
    Dma(vifast_user_abi::dma::DmaError),
    /// Lỗi ở chặng driver virtio-gpu; chuỗi là **chặng** của `gpudev` hoặc tên `ERR_*` của thiết bị.
    Device(&'static str),
    /// Hình học sai (rect rỗng/ngoài framebuffer).
    Geometry(&'static str),
    /// Gọi sai thứ tự (attach/flush trước create).
    Order(&'static str),
}

impl GpuError {
    /// Tên **ổn định** để in evidence.
    pub const fn name(self) -> &'static str {
        match self {
            GpuError::NotFound => "NotFound",
            GpuError::NoMemory => "NoMemory",
            GpuError::NotSupported => "NotSupported",
            GpuError::InvalidArgument => "InvalidArgument",
            GpuError::Alignment => "Alignment",
            GpuError::Pci(_) => "Pci",
            GpuError::Claim(error) => error.name(),
            GpuError::Dma(_) => "Dma",
            GpuError::Device(_) => "Device",
            GpuError::Geometry(_) => "Geometry",
            GpuError::Order(_) => "Order",
        }
    }

    /// Chi tiết (chặng/stage) — `""` nếu lỗi không mang chuỗi.
    pub const fn detail(self) -> &'static str {
        match self {
            GpuError::Pci(stage) | GpuError::Device(stage) | GpuError::Geometry(stage) => stage,
            GpuError::Order(stage) => stage,
            _ => "",
        }
    }

    /// Mã lỗi ABI (`u64`) nếu có — dùng cho `Exit(code)` của chương trình U-mode; `0` nếu lỗi
    /// không ánh xạ một mã ABI (lỗi giao thức/hình học).
    pub const fn code(self) -> u64 {
        match self {
            GpuError::NotFound => vifast_pcidrv::DriverError::NotSupported.code(),
            GpuError::NoMemory => vifast_pcidrv::DriverError::NotEnoughMemory.code(),
            GpuError::NotSupported => vifast_pcidrv::DriverError::NotSupported.code(),
            GpuError::InvalidArgument => vifast_pcidrv::DriverError::InvalidArgument.code(),
            GpuError::Alignment => vifast_pcidrv::DriverError::Alignment.code(),
            GpuError::Claim(error) => error.code(),
            GpuError::Pci(_) | GpuError::Dma(_) | GpuError::Device(_) | GpuError::Geometry(_) => 0,
            GpuError::Order(_) => vifast_pcidrv::DriverError::InvalidArgument.code(),
        }
    }

    /// Chiếu **mã ABI** kernel trả về lỗi gần nhất: `9` ⇒ [`GpuError::NoMemory`] (hết mảnh),
    /// `18` ⇒ [`GpuError::NotSupported`], còn lại giữ nguyên qua `DriverError::from_abi`.
    pub fn from_abi(code: u64) -> Self {
        let abi = |error: vifast_pcidrv::DriverError| error.code();
        if code == abi(vifast_pcidrv::DriverError::NotEnoughMemory) {
            GpuError::NoMemory
        } else if code == abi(vifast_pcidrv::DriverError::NotSupported) {
            GpuError::NotSupported
        } else if code == abi(vifast_pcidrv::DriverError::Alignment) {
            GpuError::Alignment
        } else if code == abi(vifast_pcidrv::DriverError::InvalidArgument) {
            GpuError::InvalidArgument
        } else {
            GpuError::Claim(vifast_pcidrv::DriverError::from_abi(code))
        }
    }

    /// Chiếu lỗi cửa DMA: thiếu/hỏng cỡ khung hoặc tràn biên ⇒ [`GpuError::NoMemory`] (không đủ
    /// vùng liên tục), bị từ chối quyền ⇒ [`GpuError::NotSupported`] (fail-closed).
    pub fn from_dma(error: vifast_user_abi::dma::DmaError) -> Self {
        match error {
            vifast_user_abi::dma::DmaError::InvalidArgument => GpuError::InvalidArgument,
            vifast_user_abi::dma::DmaError::Misaligned => GpuError::Alignment,
            vifast_user_abi::dma::DmaError::Size
            | vifast_user_abi::dma::DmaError::Bounds
            | vifast_user_abi::dma::DmaError::Overflow => GpuError::NoMemory,
            vifast_user_abi::dma::DmaError::Denied(code) => GpuError::from_abi(code),
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Clock — poll **có trần** (U-mode không có cap timer: dùng ngân sách vòng lặp tất định)
// ---------------------------------------------------------------------------------------------

/// Đồng hồ **tất định** cho poll: mỗi lần `now()` tăng 1 tick, `deadline()` = `None` ⇒ driver dùng
/// `spin_limit` (số vòng tối đa).
///
/// Vì sao không dùng thời gian thật: `boot_abi = 3` **không** cấp cap timer (`D2-274` Q3 chỉ có
/// `self_vspace`/`ram_untyped`/`irq_ctrl`/`pci_ecam`/`pci_mmio`). Ngân sách vòng lặp là thứ đo
/// được, tất định và không treo — đúng yêu cầu "poll bounded"; trần mặc định lấy từ
/// `blkdev::DEFAULT_SPIN_LIMIT` (một nguồn với driver kernel).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpinClock {
    tick: u64,
    limit: u64,
}

impl SpinClock {
    /// Đồng hồ với trần `limit` vòng (`0` ⇒ dùng [`DEFAULT_SPIN_LIMIT`] của `gpudev`).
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
        Self::new(DEFAULT_SPIN_LIMIT)
    }
}

impl Clock for SpinClock {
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

// ---------------------------------------------------------------------------------------------
// Hình học
// ---------------------------------------------------------------------------------------------

/// Mode hiển thị đo được từ `GET_DISPLAY_INFO` (một scanout).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DisplayMode {
    /// Rộng (pixel).
    pub width: u32,
    /// Cao (pixel).
    pub height: u32,
    /// `enabled != 0` — scanout đang bật.
    pub enabled: bool,
}

impl DisplayMode {
    /// `true` ⇔ đúng mode driver tạo (`640×480`, đang bật).
    pub const fn matches_fb(self) -> bool {
        self.enabled && self.width == FB_WIDTH && self.height == FB_HEIGHT
    }
}

/// Kiểm **hình học** của một `rect` trước khi gửi `TRANSFER_TO_HOST_2D`/`RESOURCE_FLUSH`.
///
/// Vì sao phải kiểm ở driver U-mode: `gpudev::flush_rect` chỉ tính `offset = byte_offset(stride)`
/// từ `rect`; một `rect` vượt framebuffer sẽ khiến thiết bị đọc ngoài backing (19 mảnh PA) —
/// QEMU cắt bớt im lặng còn driver thì "thành công". Fail-closed ở đây là **rẻ** và đo được.
pub fn check_rect(rect: Rect) -> Result<(), GpuError> {
    if rect.is_empty() {
        return Err(GpuError::Geometry("rect_empty"));
    }
    if rect.right() > FB_WIDTH {
        return Err(GpuError::Geometry("rect_right"));
    }
    if rect.bottom() > FB_HEIGHT {
        return Err(GpuError::Geometry("rect_bottom"));
    }
    Ok(())
}

/// Kết quả teardown — bằng chứng đã gửi **đúng** lệnh nào (không suy đoán).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Teardown {
    /// Đã tắt scanout (`SET_SCANOUT` với `resource_id = 0`).
    pub scanout_off: bool,
    /// Đã `RESOURCE_DETACH_BACKING`.
    pub detached: bool,
    /// Đã `RESOURCE_UNREF`.
    pub unrefed: bool,
}

// ---------------------------------------------------------------------------------------------
// GpuSrv — vòng đời một resource của virtio-gpu 2D
// ---------------------------------------------------------------------------------------------

/// Driver virtio-gpu 2D ở U-mode: **một** resource 640×480 RGBA, một scanout.
///
/// `GpuSrv` **sở hữu** `vifast_virtio::gpudev::Gpu` (không cần `static`/`UnsafeCell`) và chạy trên
/// hai trait `MmioBus`/`DmaPool` — nhờ vậy host test dùng `FakeBus`/`FakeDma` của
/// `vifast_virtio_u::fake`, ảnh thật dùng `BarWindow`/`DmaArena` của `vifast_virtio_u`.
///
/// Thứ tự chuẩn (mỗi bước kiểm tiền điều kiện):
///
/// ```text
/// init → display_info → create_2d → attach_backing → set_scanout → flush(rect) → destroy
/// ```
pub struct GpuSrv {
    gpu: Gpu,
    report: GpuReport,
    /// Offset trang điều khiển trong pool DMA (`report.dma_pa - dma.base_pa()`).
    page_off: usize,
    mode: DisplayMode,
    mode_seen: bool,
    mode_warn: bool,
    created: bool,
    attached: bool,
    scanout: bool,
}

impl GpuSrv {
    /// Khởi tạo driver trên một pool DMA **đã** cấp (Frame 2 MiB).
    ///
    /// Framebuffer được đặt tại `dma.base_pa() + FB_OFFSET` **trong cùng** Frame 2 MiB với trang
    /// điều khiển virtqueue ⇒ `attach_backing` gửi được 19 mảnh PA liên tục. Pool nhỏ hơn
    /// [`FB_OFFSET`] + [`FB_BYTES`] ⇒ [`GpuError::NoMemory`] **trước** mọi lần chạm thiết bị
    /// (đây là ca âm "DMA > 2 MiB / hết mảnh" của task).
    pub fn init<B: MmioBus, D: DmaPool, C: Clock>(
        bus: &mut B,
        dma: &mut D,
        clock: &mut C,
        pci: &PciReport,
    ) -> Result<Self, GpuError> {
        let base = dma.base_pa();
        // `base == 0` = token chưa map (DmaBuf::new từ chối iova 0 ở tầng trên); fail-closed.
        if base == 0 {
            return Err(GpuError::NoMemory);
        }
        let capacity = dma.capacity();
        let need = FB_OFFSET.checked_add(FB_BYTES).ok_or(GpuError::NoMemory)?;
        if need > capacity {
            return Err(GpuError::NoMemory);
        }
        let fb_pa = base
            .checked_add(FB_OFFSET as u64)
            .ok_or(GpuError::NoMemory)?;
        if !fb_pa.is_multiple_of(4096) {
            return Err(GpuError::Alignment);
        }
        let gpu = Gpu::new();
        let report = gpu
            .init(bus, dma, clock, pci, fb_pa)
            .map_err(GpuError::Device)?;
        let page_off = usize::try_from(report.dma_pa.checked_sub(base).ok_or(GpuError::NoMemory)?)
            .map_err(|_| GpuError::NoMemory)?;
        if page_off
            .checked_add(DMA_PAGE_BYTES)
            .is_none_or(|end| end > capacity)
        {
            return Err(GpuError::NoMemory);
        }
        Ok(Self {
            gpu,
            report,
            page_off,
            mode: DisplayMode::default(),
            mode_seen: false,
            mode_warn: false,
            created: false,
            attached: false,
            scanout: false,
        })
    }

    /// `GET_DISPLAY_INFO` — đọc mode của scanout 0.
    ///
    /// Lệch `640×480` **không** phải lỗi: driver ghi cờ [`GpuSrv::mode_warn`] rồi **vẫn chạy**
    /// (QEMU trả mode của host, không phải mode khách — bằng chứng PPM sống thuộc `KT-423f`).
    pub fn display_info<B: MmioBus, D: DmaPool, C: Clock>(
        &mut self,
        bus: &mut B,
        dma: &mut D,
        clock: &mut C,
    ) -> Result<DisplayMode, GpuError> {
        let info: RespDisplayInfo = self
            .gpu
            .get_display_info(bus, dma, clock)
            .map_err(GpuError::Device)?;
        let one = info.pmodes[SCANOUT_ID as usize];
        let mode = DisplayMode {
            width: one.r.width,
            height: one.r.height,
            enabled: one.enabled != 0,
        };
        self.mode = mode;
        self.mode_seen = true;
        self.mode_warn = !mode.matches_fb();
        Ok(mode)
    }

    /// `RESOURCE_CREATE_2D` — 640×480, format `B8G8R8A8_UNORM` (RGBA byte order của pixman).
    pub fn create_2d<B: MmioBus, D: DmaPool, C: Clock>(
        &mut self,
        bus: &mut B,
        dma: &mut D,
        clock: &mut C,
    ) -> Result<(), GpuError> {
        self.gpu
            .create_resource(bus, dma, clock, FB_WIDTH, FB_HEIGHT)
            .map_err(GpuError::Device)?;
        self.created = true;
        Ok(())
    }

    /// `RESOURCE_ATTACH_BACKING` — 19 mảnh ≤ 64 KiB của framebuffer (mảnh cuối 49.152 B).
    ///
    /// Trả số mảnh thiết bị đã nhận; lệch [`MAX_ATTACH_ENTRIES`] ⇒ [`GpuError::Device`] (không
    /// chấp nhận một con số khác — driver và `gpudev` phải cùng một kế hoạch mảnh).
    pub fn attach_backing<B: MmioBus, D: DmaPool, C: Clock>(
        &mut self,
        bus: &mut B,
        dma: &mut D,
        clock: &mut C,
    ) -> Result<u32, GpuError> {
        if !self.created {
            return Err(GpuError::Order("attach_truoc_create"));
        }
        let entries = self
            .gpu
            .attach_backing(bus, dma, clock)
            .map_err(GpuError::Device)?;
        if entries as usize != MAX_ATTACH_ENTRIES {
            return Err(GpuError::Device("attach_entries"));
        }
        self.attached = true;
        Ok(entries)
    }

    /// `SET_SCANOUT` — gắn resource vào scanout 0, nguồn là toàn bộ 640×480.
    pub fn set_scanout<B: MmioBus, D: DmaPool, C: Clock>(
        &mut self,
        bus: &mut B,
        dma: &mut D,
        clock: &mut C,
    ) -> Result<(), GpuError> {
        if !self.created {
            return Err(GpuError::Order("scanout_truoc_create"));
        }
        let rect = Rect::full(FB_WIDTH, FB_HEIGHT);
        self.gpu
            .set_scanout(bus, dma, clock, rect)
            .map_err(GpuError::Device)?;
        self.scanout = true;
        Ok(())
    }

    /// Flush **một vùng đã đổi**: `TRANSFER_TO_HOST_2D` + `RESOURCE_FLUSH` (đúng hai lệnh).
    ///
    /// `rect` được kiểm biên **trước** ([`check_rect`]) — rect rỗng/vượt framebuffer không bao
    /// giờ tới thiết bị.
    pub fn flush<B: MmioBus, D: DmaPool, C: Clock>(
        &mut self,
        rect: Rect,
        bus: &mut B,
        dma: &mut D,
        clock: &mut C,
    ) -> Result<(), GpuError> {
        if !self.created {
            return Err(GpuError::Order("flush_truoc_create"));
        }
        check_rect(rect)?;
        self.gpu
            .flush_rect(bus, dma, clock, rect)
            .map_err(GpuError::Device)
    }

    /// Teardown **đúng thứ tự spec** — tiêu thụ `self` (sau đây không thể gửi lệnh nào nữa):
    ///
    /// 1. `SET_SCANOUT` với `resource_id = 0` (tắt scanout — spec §5.7.6.4),
    /// 2. `RESOURCE_DETACH_BACKING`,
    /// 3. `RESOURCE_UNREF`.
    ///
    /// # Vì sao phải tự dựng ba lệnh này
    ///
    /// `vifast_virtio::gpudev` chỉ cài **sáu** lệnh 2D của driver kernel (không có teardown) và
    /// không mở API gửi lệnh thô. Ba lệnh ở đây **không** chép layout ring: chúng dùng
    /// `vifast_virtio::queue::{SplitQueue, VqLayout, Desc}` + `CtrlHdr`/`SetScanout` **đã có**
    /// (`D2-110A`: một nguồn cho layout/encoding), chỉ thêm phần "publish + notify + poll" mà
    /// `gpudev` giữ private. `self` bị tiêu thụ nên bộ đếm private của `Gpu` không thể lệch.
    pub fn destroy<B: MmioBus, D: DmaPool, C: Clock>(
        self,
        bus: &mut B,
        dma: &mut D,
        clock: &mut C,
    ) -> Result<Teardown, GpuError> {
        let mut out = Teardown::default();
        if self.scanout {
            let cmd = SetScanout::new(SCANOUT_ID, 0, Rect::full(FB_WIDTH, FB_HEIGHT)).encode();
            let used = self.submit_ctl(bus, dma, clock, &cmd, CTRL_HDR_BYTES)?;
            self.check_ctl_nodata(dma, used)?;
            out.scanout_off = true;
        }
        if self.attached {
            let cmd = CtrlHdr::new(VIRTIO_GPU_CMD_RESOURCE_DETACH_BACKING).encode();
            let used = self.submit_ctl(bus, dma, clock, &cmd, CTRL_HDR_BYTES)?;
            self.check_ctl_nodata(dma, used)?;
            out.detached = true;
        }
        if self.created {
            let cmd = CtrlHdr::new(VIRTIO_GPU_CMD_RESOURCE_UNREF).encode();
            let used = self.submit_ctl(bus, dma, clock, &cmd, CTRL_HDR_BYTES)?;
            self.check_ctl_nodata(dma, used)?;
            out.unrefed = true;
        }
        Ok(out)
    }

    // -- truy cập ----------------------------------------------------------------

    /// Báo cáo khởi tạo **đọc lại từ thiết bị** (feature/queue/BAR/PA).
    pub const fn report(&self) -> &GpuReport {
        &self.report
    }

    /// Bộ đếm của `gpudev` (`commands`/`errors`/`timeouts`/…).
    pub fn stats(&self) -> Stats {
        self.gpu.stats()
    }

    /// Mode đo được lần cuối (`None` = chưa gọi [`GpuSrv::display_info`]).
    pub const fn mode(&self) -> Option<DisplayMode> {
        if self.mode_seen {
            Some(self.mode)
        } else {
            None
        }
    }

    /// `true` ⇔ mode đo được **khác** 640×480 (cảnh báo, **không** phải lỗi).
    pub const fn mode_warn(&self) -> bool {
        self.mode_warn
    }

    /// PA framebuffer (= `dma.base_pa() + FB_OFFSET`) — giá trị đã gửi trong `attach_backing`.
    pub const fn fb_pa(&self) -> u64 {
        self.report.fb_pa
    }

    /// Offset trang điều khiển trong pool DMA.
    pub const fn page_off(&self) -> usize {
        self.page_off
    }

    // -- teardown: publish + notify + poll trên controlq -------------------------

    /// Gửi **một** lệnh trên `controlq` đã cấu hình bởi `Gpu::init` và chờ đúng một `used` entry.
    ///
    /// Chỉ dùng cho teardown (sau khi `Gpu` không còn được gọi). Mọi offset lấy từ
    /// [`GpuReport`] (PA trang, cỡ queue, `notify_addr`) — không hardcode.
    fn submit_ctl<B: MmioBus, D: DmaPool, C: Clock>(
        &self,
        bus: &mut B,
        dma: &mut D,
        clock: &mut C,
        cmd: &[u8],
        resp_len: usize,
    ) -> Result<u32, GpuError> {
        let size = self.report.queue_size;
        let layout = VqLayout::new(size).ok_or(GpuError::Device("layout"))?;
        if cmd.is_empty() || cmd.len() > CMD_BYTES || resp_len == 0 || resp_len > RESP_BYTES {
            return Err(GpuError::Device("cmd_len"));
        }
        let page = self.page_off;
        let ring = page
            .checked_add(RING_OFF)
            .ok_or(GpuError::Device("layout"))?;
        let ring_end = ring
            .checked_add(layout.total_bytes())
            .ok_or(GpuError::Device("layout"))?;
        if ring_end > dma.capacity() {
            return Err(GpuError::NoMemory);
        }
        let cmd_pa = self.report.dma_pa + CMD_OFF as u64;
        let resp_pa = self.report.dma_pa + RESP_OFF as u64;
        // `used->idx` **trước** khi publish: mô hình thiết bị (và thiết bị thật) có thể hoàn tất
        // entry ngay ở lần đọc `used->idx` kế tiếp, nên đọc sau `push_avail` sẽ so với giá trị đã
        // tăng ⇒ timeout oan.
        let used_idx_off = ring + layout.used_idx_off;
        let before = dma.read_u16(used_idx_off);
        dma.bytes()[page + CMD_OFF..page + CMD_OFF + cmd.len()].copy_from_slice(cmd);
        {
            let mem = &mut dma.bytes()[ring..ring_end];
            let mut queue = SplitQueue::new(mem, size).ok_or(GpuError::Device("desc"))?;
            let head_ok = queue.set_desc(
                0,
                Desc {
                    addr: cmd_pa,
                    len: cmd.len() as u32,
                    flags: DescFlags::NEXT,
                    next: 1,
                },
            );
            let tail_ok = queue.set_desc(
                1,
                Desc {
                    addr: resp_pa,
                    len: resp_len as u32,
                    flags: DescFlags::WRITE,
                    next: 0,
                },
            );
            if !head_ok || !tail_ok {
                return Err(GpuError::Device("desc"));
            }
            queue.push_avail(0);
        }
        dma.sync_for_device(page, DMA_PAGE_BYTES);
        bus.fence();
        bus.notify(self.report.notify_addr, vifast_virtio::gpu::Q_CONTROL);
        let deadline = clock.deadline();
        let spin_limit = match clock.spin_limit() {
            0 => DEFAULT_SPIN_LIMIT,
            limit => limit,
        };
        let mut spins = 0u64;
        loop {
            dma.sync_for_cpu(used_idx_off, 2);
            if dma.read_u16(used_idx_off) != before {
                dma.sync_for_cpu(page, DMA_PAGE_BYTES);
                bus.fence();
                let mem = &mut dma.bytes()[ring..ring_end];
                let queue = SplitQueue::new(mem, size).ok_or(GpuError::Device("desc"))?;
                let (id, len) = queue.used_elem(before & (size - 1));
                if id != 0 {
                    return Err(GpuError::Device("used_id"));
                }
                return Ok(len);
            }
            match deadline {
                Some(limit) => {
                    if clock.now() > limit {
                        return Err(GpuError::Device("timeout"));
                    }
                }
                None => {
                    spins = spins.wrapping_add(1);
                    if spins > spin_limit {
                        return Err(GpuError::Device("timeout"));
                    }
                }
            }
            core::hint::spin_loop();
        }
    }

    /// Đòi response của lệnh teardown là `RESP_OK_NODATA`; lỗi thiết bị ⇒ tên `ERR_*` (D2-102).
    fn check_ctl_nodata<D: DmaPool>(&self, dma: &mut D, used: u32) -> Result<(), GpuError> {
        if used < CTRL_HDR_BYTES as u32 {
            return Err(GpuError::Device("resp_len"));
        }
        let at = self.page_off + RESP_OFF;
        let bytes = dma.bytes();
        let hdr =
            CtrlHdr::parse(&bytes[at..at + CTRL_HDR_BYTES]).ok_or(GpuError::Device("resp_hdr"))?;
        if hdr.type_ == VIRTIO_GPU_RESP_OK_NODATA {
            return Ok(());
        }
        if is_error_response(hdr.type_) {
            return Err(GpuError::Device(resp_error_name(hdr.type_)));
        }
        Err(GpuError::Device("resp_type"))
    }
}
