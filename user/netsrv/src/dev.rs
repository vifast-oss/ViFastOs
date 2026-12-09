// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-421`** (`D2-274`/`D2-275`) — lõi driver `virtio-net` **U-mode**: tìm thiết bị trên
//! ECAM bằng [`vifast_pcidrv`], `claim` BAR, cấp arena DMA từ `ram_untyped`, rồi chạy
//! [`vifast_virtio::netdev`] qua hai cổng **đã kiểm** của U-mode
//! ([`vifast_virtio_u::BarWindow`] cho MMIO, [`vifast_virtio_u::DmaArena`] cho DMA).
//!
//! # Hai tầng, một nguồn quyết định
//!
//! | Tầng | Nội dung | Kiểm trên host? |
//! |---|---|---|
//! | **Engine** ([`init`]/[`send`]/[`recv_wait`]/[`recv`]) | chính sách của driver trên trait `MmioBus`/`DmaPool`/`Clock`: ánh xạ **chặng** lỗi thành [`NetsrvError`], giữ nguyên chuỗi `avail→used` của `netdev` | **Có** — `vifast_virtio_u::fake::{FakeBus, FakeDma, NetHook}` (`tests/net.rs`) |
//! | **Product** ([`Netsrv`]) | chuỗi bring-up thật: [`find_net`] → [`read_window`] → `pcidrv::claim` → [`bar_region`] → `probe_assigned` → [`own_token`] → `vifast_virtio_u::open` → [`init`] → [`accept_attach`] | Chỉ **type-check** trên host (cần cap/MMIO thật) — bằng chứng phần cứng ở `KT-421c` (QEMU) |
//!
//! Tầng engine là **một** chỗ duy nhất ánh xạ lỗi của `netdev` (`&'static str` chặng) và của
//! `NetError` sang kiểu lỗi của crate; [`Netsrv`] không tự viết lại chuỗi nào — nó chỉ dựng đối
//! tượng rồi gọi engine (cùng khuôn `KT-420g`: adapter một chỗ, driver ba chỗ dùng).
//!
//! # Hợp đồng phần cứng (`D2-275` Q5)
//!
//! * **`IOVA = PA`**: ảnh sản phẩm `rv` **không** có IOMMU ⇒ `IOSpace.Attach` trả
//!   `NotSupported (18)`. [`accept_attach`] coi `18` là **đường bình thường** (trả `Ok(None)`),
//!   mọi mã khác là lỗi ABI thật; PA lấy từ `Frame.GetAddress` bên trong
//!   [`vifast_user_abi::dma::DmaRegion::map_from_cap`] (`D2-275` §3 Q4 — driver **không** tự khai
//!   VA/PA, token chỉ mint khi **cả hai** invocation kernel trả `Ok`).
//! * **Poll, không ngắt**: `IrqHandler`/`GetMsi` **không** dùng (`D2-275` Q5 #2) — mọi lời gọi
//!   `used->idx` đều có **trần** ([`TX_TIMEOUT_NS`]/[`RX_TIMEOUT_NS`], đồng hồ [`SysClock`]).
//! * **BAR 2 MiB**: `pci_mmio` là `Untyped` **Device** cấp theo watermark 2 MiB (`D2-99(f)`:
//!   driver **không** chọn offset) ⇒ `pcidrv::claim(..., SIZE_BITS_2M)` rồi [`bar_region`] cắt
//!   cửa sổ `bar_size` **bên trong** Frame vừa claim; BAR ngoài Frame ⇒ [`NetsrvError::NotSupported`]
//!   (fail-closed, không đọc rác).
//! * **BDF không hardcode**: [`find_net`] quét `(vendor, device) = (0x1af4, 0x1000 | 0x1041)` trên
//!   dải ECAM do caller truyền (`pcidrv::SCAN`); QEMU gán slot theo thứ tự `-device` nên hardcode
//!   BDF là flaky (recon W9 §2.2).
//!
//! # Vì sao hai `static` nguyên tử cho `probe_assigned`
//!
//! `vifast_virtio::pcibus::probe_assigned` nhận `mapped: fn(u64, u64) -> bool` (con trỏ hàm,
//! **không** capture) để kiểm "BAR có nằm trong vùng đã map". Cửa sổ đã claim chỉ biết **sau**
//! `pcidrv::claim`, nên nó được ghi vào hai `AtomicU64` (một tiến trình **một** driver — đúng mô
//! hình W9) rồi đọc lại trong [`claim_window_contains`]. Nhờ vậy phép kiểm **vẫn nằm trong**
//! `probe_assigned` (không bị hạ xuống thành kiểm sau, không `Ok` giả).
#![forbid(unsafe_code)]

use core::sync::atomic::{AtomicU64, Ordering};

use vifast_abi::{CORE_OBJECTS, SYS_CLOCK_READ};
use vifast_pcidrv::cap::BootCaps;
use vifast_pcidrv::claim::{attach, claim, Claimed};
use vifast_pcidrv::ecam::{Ecam, EcamCfg};
use vifast_pcidrv::error::DriverError;
use vifast_pcidrv::invoke::{Invoke, SysInvoke, RETYPE, SIZE_BITS_2M, SIZE_BITS_4K};
use vifast_pcidrv::scan::{find, Bdf, Match};
use vifast_user_abi::dma::{DmaBuf, DmaRegion};
use vifast_user_abi::mmio::MmioRegion;
use vifast_virtio::blkdev::Transport;
use vifast_virtio::dma::DmaPool;
use vifast_virtio::mmio::MmioBus;
use vifast_virtio::net::{
    NetError, MAX_FRAME_BYTES, QUEUE_SIZE, VIRTIO_NET_MODERN, VIRTIO_NET_MODERN_ONLY,
};
use vifast_virtio::netdev::{Clock, Net, NetReport, Stats, DMA_PAGE_BYTES};
use vifast_virtio::pci::{self, PciCfg, PciError, VirtioCaps, VirtioKind};
use vifast_virtio::pcibus::{
    probe_assigned, PciBus, PciFail, ScanRange, CFG_CLASS, CFG_PROG_IF, CFG_SUBCLASS,
};
use vifast_virtio_u::bus::BarWindow;
use vifast_virtio_u::open::{open, OpenError};
use vifast_virtio_u::pool::DmaArena;

// ---------------------------------------------------------------------------------------------
// Hằng số — **0** số ABI chép tay (`D2-11`): số method/`size_bits` đến từ `vifast_pcidrv`,
// id object từ `vifast_abi::CORE_OBJECTS`, class PCI là dữ liệu của chuẩn PCI (cùng khuôn
// `pcidrv::Match::NVME`).
// ---------------------------------------------------------------------------------------------

/// Cỡ arena DMA của driver: **một** trang 4 KiB — đủ hai ring + hai đệm của `netdev`
/// (`netdev::DMA_PAGE_BYTES`, tự kiểm `layout` trong `Net::init`).
pub const ARENA_BYTES: usize = DMA_PAGE_BYTES;

/// Cỡ **lớn nhất** của một BAR mà driver nhận: đúng một Frame Device 2 MiB (`SIZE_BITS_2M`).
pub const MAX_BAR_BYTES: u64 = 1 << SIZE_BITS_2M;

/// Class code PCI 24 bit của `virtio-net`: Network controller / Ethernet / `02:00:00`
/// (PCI Code and ID Assignment Spec). Không phải hằng ABI ⇒ khai ở driver, **không** chép từ spec.
pub const NET_CLASS: u32 = 0x0002_0000;

/// Trần thời gian **mặc định** cho một lần gửi (ns) — `netdev` nhận timeout **tương đối**.
pub const TX_TIMEOUT_NS: u64 = 10_000_000;

/// Trần thời gian **mặc định** cho một lần [`Netsrv::poll`] (ns).
pub const RX_TIMEOUT_NS: u64 = 10_000_000;

/// Bước nhảy của [`SysClock`] khi syscall `ClockRead` hỏng: 1 ms. Nhờ nó mọi `deadline` hữu hạn
/// vẫn hết hạn trong ≤ `timeout / 1 ms` vòng — **không** treo vô hạn (`D2-53` Q11 fail-closed).
const CLOCK_FALLBACK_STEP: u64 = 1_000_000;

/// Số parity của `dev`/`func` khi dựng `Bdf` từ vòng quét (vòng quét chỉ đi trong dải hợp lệ;
/// nhánh `min` là phòng thủ để **không** panic nếu ai gọi `PciBus::cfg` bằng số sai).
const MAX_DEV: u8 = 31;
const MAX_FUNC: u8 = 7;

// ---------------------------------------------------------------------------------------------
// Lỗi
// ---------------------------------------------------------------------------------------------

/// Lỗi của driver — **mỗi biến thể là một quyết định fail-closed**, không có "lỗi khác".
///
/// Ánh xạ lỗi `netdev` giữ **nguyên** chặng (`Startup(&'static str)`): không đoán, không gộp —
/// TAP/`KT-421c` in được đúng chặng đỏ của `Net::init` (`vifast_virtio::netdev`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NetsrvError {
    /// Không có function `0x1af4:0x1000|0x1041` (class `02:00:00`) trên dải ECAM đã quét.
    NotFound,
    /// Thiếu cap boot / thiếu capability virtio / BAR ngoài Frame đã claim / `open` từ chối
    /// (mã tinh thần `NotSupported` = 18 của `spec/abi.toml`).
    NotSupported,
    /// Thiết bị **thiếu feature bắt buộc** (`VIRTIO_F_VERSION_1`) hoặc không đàm phán được
    /// `VIRTIO_NET_F_MAC` — đường không có ý nghĩa với driver này.
    Unsupported,
    /// Bố cục hai ring + hai đệm **không** gọn trong một trang DMA ([`ARENA_BYTES`]).
    Layout,
    /// `queue_size` thiết bị **nhỏ hơn** `MIN_QUEUE_SIZE` hoặc không phải luỹ thừa 2 (hoặc đọc
    /// lại sau khi ghi không khớp) — `netdev` dừng ở chặng `queue_size`.
    QueueSize,
    /// DMA: cấp phát/căn lề/biên hỏng (token không mint được, arena < 1 trang, `alloc` trả `None`).
    Dma,
    /// Frame sai độ dài (`netdev` kiểm **trước** khi chạm ring).
    BadFrame,
    /// Poll `used` quá hạn — **có trần** theo [`TX_TIMEOUT_NS`].
    Timeout,
    /// `used->id` lệch head hoặc `used->len` vô lý (`netdev` đếm `errors`).
    Io,
    /// Chưa `init` xong (gọi `send`/`recv` trước [`Netsrv::new`] — chỉ xảy ra khi dùng engine trực tiếp).
    NotReady,
    /// Queue đầy (chưa kịp thu hồi descriptor).
    QueueFull,
    /// `Net::init` dừng ở chặng **khác** các chặng đã có biến thể riêng — giữ nguyên tên chặng của
    /// `vifast-virtio` (`reset`/`features`/`features_ok`/`config`/`arm`/…).
    Startup(&'static str),
    /// Invocation kernel trả **mã ABI** (giữ mã gốc để `KT-421c` in `err=<mã>`).
    Abi(DriverError),
}

impl NetsrvError {
    /// Tên để in evidence (`D2-102`: in **tên**, không in số trần).
    pub const fn name(self) -> &'static str {
        match self {
            NetsrvError::NotFound => "NotFound",
            NetsrvError::NotSupported => "NotSupported",
            NetsrvError::Unsupported => "Unsupported",
            NetsrvError::Layout => "Layout",
            NetsrvError::QueueSize => "QueueSize",
            NetsrvError::Dma => "Dma",
            NetsrvError::BadFrame => "BadFrame",
            NetsrvError::Timeout => "Timeout",
            NetsrvError::Io => "Io",
            NetsrvError::NotReady => "NotReady",
            NetsrvError::QueueFull => "QueueFull",
            NetsrvError::Startup(_) => "Startup",
            NetsrvError::Abi(_) => "Abi",
        }
    }

    /// Chặng chi tiết khi có (`Startup(stage)` → `stage`, `Abi(error)` → tên lỗi ABI), ngược lại
    /// trùng [`Self::name`]. Chỉ để in evidence; **không** phải khoá so sánh.
    pub const fn detail(self) -> &'static str {
        match self {
            NetsrvError::Startup(stage) => stage,
            NetsrvError::Abi(error) => error.name(),
            other => other.name(),
        }
    }

    /// Mã ABI **gốc** khi lỗi đến từ invocation kernel; `None` cho lỗi thuần của driver.
    ///
    /// Số lấy từ `vifast_abi::ERRORS` qua [`DriverError::code`] — **không** chép tay (`D2-11`).
    pub const fn abi_code(self) -> Option<u64> {
        match self {
            NetsrvError::Abi(error) => Some(error.code()),
            _ => None,
        }
    }
}

/// `Net::init` trả **tên chặng** (`&'static str`) — ánh xạ **một** chỗ, không đoán.
fn from_stage(stage: &'static str) -> NetsrvError {
    match stage {
        "layout" => NetsrvError::Layout,
        "dma_align" => NetsrvError::Dma,
        "queue_size" => NetsrvError::QueueSize,
        // Ba chặng này đều là "thiết bị không đáp ứng hợp đồng tối thiểu của driver".
        "version1" | "features_ok" | "queues" | "mac" => NetsrvError::Unsupported,
        other => NetsrvError::Startup(other),
    }
}

/// `NetError` → [`NetsrvError`] (1:1, không gộp: mỗi biến thể là một kết luận khác nhau).
fn from_net(error: NetError) -> NetsrvError {
    match error {
        NetError::NotReady => NetsrvError::NotReady,
        NetError::NoDevice => NetsrvError::NotFound,
        NetError::BadFrame => NetsrvError::BadFrame,
        NetError::Io => NetsrvError::Io,
        NetError::Timeout => NetsrvError::Timeout,
        NetError::QueueFull => NetsrvError::QueueFull,
    }
}

/// `PciFail` của `pcibus`: chỉ `NoDevice` là "không có thiết bị"; còn lại là "thiết bị/cấu hình
/// không dùng được" ⇒ `NotSupported` (fail-closed, không thử đoán BAR khác).
fn from_pci(fail: PciFail) -> NetsrvError {
    match fail.error {
        PciError::NoDevice => NetsrvError::NotFound,
        _ => NetsrvError::NotSupported,
    }
}

/// `OpenError` của `vifast-virtio-u::open`: ba lỗi **arena** là DMA, còn lại là cấu hình PCI/BAR.
fn from_open(error: OpenError) -> NetsrvError {
    match error {
        OpenError::ArenaEmpty | OpenError::ArenaBaseZero | OpenError::ArenaTooSmall => {
            NetsrvError::Dma
        }
        _ => NetsrvError::NotSupported,
    }
}

// ---------------------------------------------------------------------------------------------
// Tìm thiết bị + đọc capability (thuần trên trait `PciBus`/`PciCfg` ⇒ host test được)
// ---------------------------------------------------------------------------------------------

/// Một thiết bị `virtio-net` đã **xác minh danh tính** + bốn capability đọc từ config space.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NetWindow {
    /// Địa chỉ function tìm được (không hardcode).
    pub bdf: Bdf,
    /// Vendor id (`0x1af4`).
    pub vendor: u16,
    /// Device id (`0x1000` hoặc `0x1041`).
    pub device: u16,
    /// Class code 24 bit (phải bằng [`NET_CLASS`]).
    pub class: u32,
    /// Bốn capability + `notify_off_multiplier` — đọc bởi `pci::parse_caps`.
    pub caps: VirtioCaps,
}

/// Tìm function `virtio-net` trên một [`PciBus`]: thử device id `0x1000` (modern) rồi `0x1041`
/// (modern-only) — **cả hai** là id mà `KT-245`/`net::is_virtio_net` chấp nhận.
///
/// Quét **hai lượt** thay vì một `Match` hỗn hợp vì `pcidrv::Match` so **một** cặp id; sai id ⇒
/// [`NetsrvError::NotFound`] (không PANIC, không đoán function khác).
pub fn find_net<B: PciBus>(link: &mut B, scan: ScanRange) -> Result<Bdf, NetsrvError> {
    for device in [VIRTIO_NET_MODERN, VIRTIO_NET_MODERN_ONLY] {
        let want = Match::Ids {
            vendor: pci::VENDOR_VIRTIO,
            device,
        };
        if let Some(bdf) = find(link, want, scan) {
            return Ok(bdf);
        }
    }
    Err(NetsrvError::NotFound)
}

/// Đọc/kiểm một function **đã biết**: ids phải là virtio-net (`0x1af4:0x1000|0x1041`), class phải
/// `02:00:00`, và `pci::parse_caps` phải thấy **đủ** bốn capability trong **một** BAR.
///
/// Gọi **trước** `pcidrv::claim` để mọi lỗi "thiết bị không phải virtio-net"/"thiếu capability"
/// dừng lại **trước** khi tiêu một Frame Device 2 MiB.
pub fn read_window<C: PciCfg>(cfg: &C, bdf: Bdf) -> Result<NetWindow, NetsrvError> {
    let (vendor, device) = pci::read_ids(cfg);
    if !pci::is_virtio_net(vendor, device) {
        return Err(NetsrvError::NotFound);
    }
    let class = ((cfg.read8(CFG_CLASS) as u32) << 16)
        | ((cfg.read8(CFG_SUBCLASS) as u32) << 8)
        | cfg.read8(CFG_PROG_IF) as u32;
    if class != NET_CLASS {
        return Err(NetsrvError::NotFound);
    }
    let caps = pci::parse_caps(cfg).map_err(|_| NetsrvError::NotSupported)?;
    Ok(NetWindow {
        bdf,
        vendor,
        device,
        class,
        caps,
    })
}

// ---------------------------------------------------------------------------------------------
// BAR + DMA arena (product-only: cần invocation kernel thật)
// ---------------------------------------------------------------------------------------------

/// Cửa sổ PA của Frame Device 2 MiB vừa `claim` — hai `AtomicU64` cho [`claim_window_contains`]
/// (con trỏ hàm của `probe_assigned` không capture được; xem đầu tệp).
static WINDOW_PA: AtomicU64 = AtomicU64::new(0);
static WINDOW_BYTES: AtomicU64 = AtomicU64::new(0);

/// Ghi cửa sổ vừa claim (PA + cỡ) để `probe_assigned` kiểm "BAR có nằm trong vùng đã map".
fn set_claim_window(pa: u64, bytes: u64) {
    WINDOW_PA.store(pa, Ordering::Relaxed);
    WINDOW_BYTES.store(bytes, Ordering::Relaxed);
}

/// `true` ⇔ `[base, base + size)` nằm **gọn** trong cửa sổ đã claim. Cửa sổ rỗng (chưa claim) ⇒
/// `false` — fail-closed, không coi "chưa biết" là "đã map".
fn claim_window_contains(base: u64, size: u64) -> bool {
    let pa = WINDOW_PA.load(Ordering::Relaxed);
    let bytes = WINDOW_BYTES.load(Ordering::Relaxed);
    if pa == 0 || bytes == 0 || base == 0 || size == 0 {
        return false;
    }
    let (Some(end), Some(window_end)) = (base.checked_add(size), pa.checked_add(bytes)) else {
        return false;
    };
    base >= pa && end <= window_end
}

/// Cắt cửa sổ [`MmioRegion`] của **BAR** ra khỏi Frame Device đã claim.
///
/// `claimed.pa` là PA của Frame 2 MiB (watermark của `pci_mmio`), `claimed.va` là VA tương ứng;
/// BAR nằm **bên trong** Frame ở offset `bar_base - claimed.pa` ⇒ VA của BAR là
/// `claimed.va + offset`, dài đúng `bar_size` (KHÔNG map rộng hơn: `MmioRegion` là cửa sổ biên).
///
/// `Err(NotSupported)` khi BAR **trước** Frame, vượt Frame, cỡ 0, hoặc VA/PA không đổi được
/// thành `usize` — fail-closed, không đọc ngoài vùng đã map.
pub fn bar_region(
    claimed: &Claimed,
    bar_base: u64,
    bar_size: u64,
) -> Result<MmioRegion, NetsrvError> {
    if bar_size == 0 {
        return Err(NetsrvError::NotSupported);
    }
    let frame_bytes = 1u64
        .checked_shl(u32::try_from(claimed.size_bits).map_err(|_| NetsrvError::NotSupported)?)
        .ok_or(NetsrvError::NotSupported)?;
    let offset = bar_base
        .checked_sub(claimed.pa)
        .ok_or(NetsrvError::NotSupported)?;
    let end = offset
        .checked_add(bar_size)
        .ok_or(NetsrvError::NotSupported)?;
    if end > frame_bytes {
        return Err(NetsrvError::NotSupported);
    }
    let va = claimed
        .va
        .checked_add(offset)
        .ok_or(NetsrvError::NotSupported)?;
    let va = usize::try_from(va).map_err(|_| NetsrvError::NotSupported)?;
    let len = usize::try_from(bar_size).map_err(|_| NetsrvError::NotSupported)?;
    MmioRegion::new(va, len).map_err(|_| NetsrvError::NotSupported)
}

/// Chỗ đặt trong **không gian của chương trình gọi**: ba ô CPTR nháp + hai VA.
///
/// Driver **không** giữ bảng ô toàn cục (cùng quyết định `pcidrv:31-34`): caller quyết định ô
/// CPTR nào của mình dùng, nên hai driver trong một tiến trình không đè cap của nhau.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placement {
    /// Ô CPTR nhận `Retype(Frame, 21)` cho BAR (Device Untyped, khe `pci_mmio`).
    pub bar_frame_slot: u64,
    /// Ô CPTR nhận `Retype(Frame, 12)` cho arena DMA (RAM Untyped, khe `ram_untyped`).
    pub dma_frame_slot: u64,
    /// Ô CPTR nhận `Retype(IOSpace, 0)` — chỉ dùng khi `attach` thành công (IOMMU có mặt).
    pub ios_slot: u64,
    /// VA của BAR trong VSpace của chương trình — **phải căn 2 MiB** (`Frame.Map` của Frame 21).
    pub bar_va: u64,
    /// VA của arena DMA — **phải căn 4 KiB** (`DmaRegion::map_from_cap` kiểm lại).
    pub dma_va: u64,
}

impl Placement {
    /// Dựng bộ chỗ đặt; không kiểm căn lề ở đây (kernel/`map_from_cap` là nơi **thẩm quyền**).
    pub const fn new(
        bar_frame_slot: u64,
        dma_frame_slot: u64,
        ios_slot: u64,
        bar_va: u64,
        dma_va: u64,
    ) -> Self {
        Self {
            bar_frame_slot,
            dma_frame_slot,
            ios_slot,
            bar_va,
            dma_va,
        }
    }
}

/// `id` object theo **tên** từ `spec/abi.toml` qua `vifast_abi::CORE_OBJECTS` — không hardcode số
/// (`D2-11`); `0` ⇔ tên không có trong spec (caller từ chối, không đoán).
fn object_id(want: &str) -> u64 {
    let mut index = 0;
    while index < CORE_OBJECTS.len() {
        let (name, id) = CORE_OBJECTS[index];
        if name == want {
            return id as u64;
        }
        index += 1;
    }
    0
}

/// `Untyped.Retype(ram_untyped, Frame, 12)` — cấp **một** Frame RAM 4 KiB vào `dst`; trả ô đích.
fn retype_frame<I: Invoke>(inv: &mut I, untyped: u16, dst: u64) -> Result<u64, NetsrvError> {
    let ty = object_id("Frame");
    if ty == 0 {
        return Err(NetsrvError::NotSupported);
    }
    inv.invoke(u64::from(untyped), RETYPE, [dst, ty, SIZE_BITS_4K, 0])
        .map(|(_, slot)| slot)
        .map_err(|code| NetsrvError::Abi(DriverError::from_abi(code)))
}

/// Cấp arena DMA 4 KiB từ `ram_untyped` và **mint** token qua
/// [`DmaRegion::map_from_cap`] — đường phát hành **duy nhất** cho driver (`D2-275` §3 Q4).
///
/// Chuỗi: `Retype(Frame,12)` → `Frame.Map` + `Frame.GetAddress` (bên trong `map_from_cap`) →
/// [`DmaBuf::new`] với `iova = pa` (vắng IOMMU). Bất kỳ bước nào hỏng ⇒ [`NetsrvError::Dma`] và
/// **không** có token (không `Ok` giả).
pub fn own_token<I: Invoke>(
    inv: &mut I,
    caps: &BootCaps,
    placement: &Placement,
) -> Result<DmaBuf, NetsrvError> {
    let slot = retype_frame(inv, caps.ram_untyped, placement.dma_frame_slot)?;
    let va = usize::try_from(placement.dma_va).map_err(|_| NetsrvError::Dma)?;
    let (region, pa) = DmaRegion::map_from_cap(u64::from(caps.self_vspace), slot, va, ARENA_BYTES)
        .map_err(|_| NetsrvError::Dma)?;
    DmaBuf::new(region, 0, ARENA_BYTES, pa).map_err(|_| NetsrvError::Dma)
}

/// `IOSpace.Attach` **tuỳ chọn** (`D2-275` Q5 #2): `NotSupported (18)` là **đường bình thường**
/// trên ảnh sản phẩm `rv` (không IOMMU) ⇒ `Ok(None)` và DMA đi `IOVA = PA`; mã ABI khác là lỗi
/// thật; thành công trả `Some(domain)` (chẩn đoán — driver vẫn dùng PA, `IOSpace.Map` chưa thuộc
/// phạm vi `KT-421`).
pub fn accept_attach<I: Invoke>(
    inv: &mut I,
    caps: &BootCaps,
    bdf: Bdf,
    ios_slot: u64,
) -> Result<Option<u64>, NetsrvError> {
    match attach(inv, caps, bdf, ios_slot) {
        Ok(domain) => Ok(Some(domain)),
        Err(DriverError::NotSupported) => Ok(None),
        Err(error) => Err(NetsrvError::Abi(error)),
    }
}

// ---------------------------------------------------------------------------------------------
// Đồng hồ
// ---------------------------------------------------------------------------------------------

/// **`KT-474c`** (`D2-327`) — nguồn chờ **một request**: chương trình U-mode cài bằng
/// `Notification.Wait` (`recv(NTFN_SLOT)`). Trả `true` ⇔ thức bởi **ngắt thật** (`badge ≠ 0`),
/// `false` ⇔ **deadline timer notification** của kernel (`badge = 0`, `proc_irq::deadline_signal`)
/// — driver khi đó rơi về poll có trần, không treo.
pub type IrqWait = fn() -> bool;

/// **`KT-474c`** — line PLIC đã bind cho PCI INTx của `virtio-net` + ô cap `IrqHandler`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NetIrq {
    /// Line PLIC (theo `interrupt-map` của QEMU `virt`, bus 0).
    pub line: u16,
    /// Byte `Interrupt Pin` của config space (`1..=4` = INTx A..D).
    pub pin: u8,
    /// Ô cap `IrqHandler` do `IrqControl.GetLine` cấp (`Ack` gọi trên nó).
    pub handler: u64,
}

/// Byte `Interrupt Pin` của config space PCI (PCI Local Bus 3.0 §6.2.2): `1..=4` = INTx A..D.
pub const CFG_INTERRUPT_PIN: u8 = 0x3D;

/// **`KT-474c`** — line PLIC của **PCI INTx** trên QEMU `virt` (bus 0) từ `(dev, pin)`.
///
/// Cùng bảng `interrupt-map` mà `KT-474` đã kiểm cho `virtio-input` và `KT-474b` cho
/// `virtio-blk`: swizzle pin A..D theo device ⇒ `IRQ = 32 + (dev + pin - 1) % 4`.
/// `pin == 0` (không dùng INTx), `pin > 4`, `dev > 31` ⇒ `None` — fail-closed, **không đoán**
/// line (một line ma vẫn `GetLine` được trên PLIC và driver sẽ chờ vô vọng).
pub const fn intx_line(dev: u8, pin: u8) -> Option<u16> {
    if pin == 0 || pin > 4 || dev > 31 {
        return None;
    }
    Some(32 + ((dev as u16 + pin as u16 - 1) % 4))
}

/// Đồng hồ **đơn điệu** của nền tảng qua syscall `ClockRead` (11, ns — `D2-88(b)`, **không** mở ABI).
///
/// Khi syscall hỏng (chưa có nền tảng cấp), đồng hồ **bước** 1 ms mỗi lần đọc thay vì đứng yên:
/// `netdev` tính `deadline = now + timeout` rồi so `now` với nó, nên một đồng hồ kẹt sẽ làm vòng
/// poll **không bao giờ** hết hạn (treo ảnh). Bước nhảy giữ mọi `timeout` hữu hạn ⇒ hết hạn trong
/// ≤ `timeout / 1 ms` vòng (fail-closed theo hướng "timeout", không treo).
#[derive(Clone, Copy, Debug, Default)]
pub struct SysClock {
    fallback: u64,
    /// **`KT-474c`** — mốc "một request bắt đầu" đã arm chưa tiêu (xem [`Self::arm`]).
    armed: bool,
    /// **`KT-474c`** — nguồn chờ của request khi ảnh có **ngắt thật**; `None` = poll cũ.
    wait: Option<IrqWait>,
    /// **`KT-474c`** — lần chờ gần nhất thức bởi **ngắt thật** (badge ≠ 0), không phải deadline.
    woke: bool,
    /// **`KT-474c`** — số lần `Notification.Wait` thức bởi ngắt thật.
    wakes: u32,
    /// **`KT-474c`** — số lần `Notification.Wait` thức bởi **deadline timer notification**.
    timeouts: u32,
    /// **`KT-474d`** (`D2-335`) — số lần đã **arm** nhưng request **hoàn tất trước** lần đọc
    /// đồng hồ đầu ⇒ không chờ: pre-check `used->idx` của engine đã trả kết quả ngay (không mở
    /// cửa sổ ngắt, không thể cạn hạn `deadline_signal`). Đếm ở [`Self::disarm`] khi cờ arm còn
    /// nguyên — đây là phép **đo** A/B của `KT-474d` (trước: 0; sau: > 0).
    prechecks: u32,
}

impl SysClock {
    /// Đồng hồ mới (chưa đọc lần nào).
    pub const fn new() -> Self {
        Self {
            fallback: 0,
            armed: false,
            wait: None,
            woke: false,
            wakes: 0,
            timeouts: 0,
            prechecks: 0,
        }
    }

    /// Số lần đã dùng nhánh dự phòng (evidence: phải 0 khi nền tảng có `ClockRead`).
    pub const fn fallbacks(&self) -> u64 {
        self.fallback
    }

    /// **`KT-474c`** — cài nguồn chờ (chỉ sau khi `IrqHandler.SetNotification` thành công).
    ///
    /// `wait` trả `true` ⇔ được đánh thức bởi **ngắt thật** (`badge ≠ 0`); `false` ⇔ kernel gửi
    /// **deadline timer notification** (`badge = 0`, `proc_irq::deadline_signal`) — driver rơi về
    /// poll có trần thay vì treo vĩnh viễn.
    pub fn set_irq_wait(&mut self, wait: IrqWait) {
        self.wait = Some(wait);
    }

    /// `true` ⇔ đã cài nguồn chờ (`IrqHandler` đã bind).
    pub const fn has_irq(&self) -> bool {
        self.wait.is_some()
    }

    /// **`KT-474c`** — **mốc một request bắt đầu**: lần [`Clock::now`] kế tiếp chặn trên
    /// [`IrqWait`]. Driver gọi đúng **một lần** ở đầu mỗi request, trước khi engine đẩy
    /// frame/đọc `used->idx` — cùng chỗ `blksrv::IrqClock::deadline` (khuôn `KT-474b`).
    pub fn arm(&mut self) {
        if self.wait.is_some() {
            self.armed = true;
        }
    }

    /// **`KT-474c`** — lần chờ gần nhất có ngắt thật không (tự xoá cờ).
    pub fn take_woke(&mut self) -> bool {
        core::mem::take(&mut self.woke)
    }

    /// **`KT-474c`** — bỏ mốc arm chưa tiêu (request thoát sớm: frame sai/`NotReady` trước lần
    /// `now()` đầu) — tránh lần đọc đồng hồ **kế tiếp** chặn oan trên `Notification`.
    ///
    /// **`KT-474d`** — nếu cờ còn nguyên khi kết thúc request nghĩa là engine **đã** pre-check
    /// `used->idx` thấy request hoàn tất và trả ngay: đếm vào [`Self::irq_prechecks`] (bằng chứng
    /// "không arm khi request đã xong").
    pub fn disarm(&mut self) {
        if self.armed {
            self.armed = false;
            self.prechecks = self.prechecks.saturating_add(1);
        }
    }

    /// Số lần thức bởi ngắt thật.
    pub const fn irq_wakes(&self) -> u32 {
        self.wakes
    }

    /// Số lần thức bởi deadline của kernel (phải 0 ở đường I/O bình thường).
    pub const fn irq_timeouts(&self) -> u32 {
        self.timeouts
    }

    /// **`KT-474d`** — số request đã **hoàn tất trước khi arm** (engine pre-check `used->idx`
    /// ⇒ không gọi `now()` ⇒ không chờ, không mở cửa sổ ngắt). `0` trên ảnh không bind ngắt.
    pub const fn irq_prechecks(&self) -> u32 {
        self.prechecks
    }
}

impl Clock for SysClock {
    fn now(&mut self) -> u64 {
        // **`KT-474c`** — mốc "một request bắt đầu": `netdev` gọi `now()` **đúng một lần** ngay
        // sau khi đẩy request (TX) hoặc trước vòng chờ (RX), nên đây là điểm chặn đúng chỗ.
        if self.armed {
            self.armed = false;
            if let Some(wait) = self.wait {
                if wait() {
                    self.wakes = self.wakes.saturating_add(1);
                    self.woke = true;
                } else {
                    self.timeouts = self.timeouts.saturating_add(1);
                }
            }
        }
        let out = vifast_user_abi::syscall7(SYS_CLOCK_READ, 0, 0, 0, 0, 0, 0);
        if out[0] == 0 && out[1] != 0 {
            return out[1];
        }
        self.fallback = self.fallback.saturating_add(CLOCK_FALLBACK_STEP);
        self.fallback
    }
}

// ---------------------------------------------------------------------------------------------
// Engine — chính sách driver trên trait (host test 100 %)
// ---------------------------------------------------------------------------------------------

/// `Net::init` qua engine: `Err(stage)` của `netdev` được ánh xạ **một chỗ** ([`from_stage`]).
pub fn init<B: MmioBus, D: DmaPool>(
    net: &Net,
    bus: &mut B,
    transport: &Transport,
    dma: &mut D,
) -> Result<NetReport, NetsrvError> {
    net.init(bus, transport, dma).map_err(from_stage)
}

/// Gửi **một** frame Ethernet (không kể `virtio_net_hdr`), chờ tối đa `timeout` (đơn vị [`Clock`]).
pub fn send<B: MmioBus, D: DmaPool, C: Clock>(
    net: &Net,
    bus: &mut B,
    dma: &mut D,
    clock: &mut C,
    frame: &[u8],
    timeout: u64,
) -> Result<(), NetsrvError> {
    net.send_frame(bus, dma, clock, frame, timeout)
        .map_err(from_net)
}

/// Nhận **một** frame, chờ tối đa `timeout`; `None` = hết hạn/chưa có (không phải lỗi).
pub fn recv_wait<B: MmioBus, D: DmaPool, C: Clock>(
    net: &Net,
    bus: &mut B,
    dma: &mut D,
    clock: &mut C,
    out: &mut [u8],
    timeout: u64,
) -> Option<usize> {
    net.recv_frame_wait(bus, dma, clock, out, timeout)
}

/// Nhận **một** frame nếu thiết bị đã hoàn tất — **không** chờ (`timeout = 0`).
pub fn recv<B: MmioBus, D: DmaPool, C: Clock>(
    net: &Net,
    bus: &mut B,
    dma: &mut D,
    clock: &mut C,
    out: &mut [u8],
) -> Option<usize> {
    net.recv_frame(bus, dma, clock, out)
}

// ---------------------------------------------------------------------------------------------
// Product — một phiên driver hoàn chỉnh
// ---------------------------------------------------------------------------------------------

/// Driver `virtio-net` U-mode **đã init**: `Net` + transport + cửa sổ BAR + arena DMA + đồng hồ.
///
/// Cấu trúc **không** giữ `BarWindow` (nó mượn `MmioRegion`): mỗi lời gọi dựng lại một cửa sổ
/// mỏng trên `&self.bar` (`Cell` đếm lỗi nằm trong cửa sổ) rồi cộng `take_faults()` vào
/// [`Self::mmio_faults`] — nhờ vậy bộ đếm sống **qua** từng lời gọi mà không cần `unsafe`/`Rc`.
pub struct Netsrv {
    net: Net,
    transport: Transport,
    /// Cửa sổ BAR **của chính** thiết bị (VA tại `bar_pa`), luôn `len >= bar_size`.
    bar: MmioRegion,
    /// PA gốc của BAR — mốc dịch địa chỉ của `Transport` thành offset trong `bar`.
    bar_pa: u64,
    dma: DmaArena,
    clock: SysClock,
    /// `IOSpace.Attach` trả `domain` (chỉ khi nền tảng **có** IOMMU); `None` = `NotSupported 18`.
    ioas: Option<u64>,
    /// Báo cáo `Net::init` (queue/feature/MAC/status — evidence, không đọc lại thiết bị).
    report: NetReport,
    /// Tổng số truy cập MMIO bị từ chối (phải 0; `mmio_faults` của evidence W9).
    mmio_faults: u32,
    /// Tổng số truy cập DMA bị từ chối (phải 0).
    dma_faults: u32,
    /// **`KT-474c`** — device number PCI **thật** của NIC (`PciReport` của `probe_assigned`
    /// hardcode `dev = 0` nên **không** lấy từ `Transport`; `bdf` do `find_net` trả).
    pci_dev: u8,
    /// **`KT-474c`** — `Interrupt Pin` đọc từ config space lúc `new` (0 = không dùng INTx).
    pin: u8,
    /// **`KT-474c`** — line/handler đã bind (`None` = đường poll cũ).
    irq: Option<NetIrq>,
    /// **`KT-474c`** — số `Ack` (unmask) thành công.
    irq_acks: u32,
    /// **`KT-474c`** — số lần đọc ISR thấy bit nguồn (thiết bị báo thật).
    irq_isr_hits: u32,
    /// **`KT-474c`** — mã lỗi **đầu tiên** của `IrqHandler.Ack` (0 = chưa lỗi).
    irq_ack_err: u32,
}

impl Netsrv {
    /// Bring-up đầy đủ: ECAM → tìm `virtio-net` → claim BAR → arena DMA → `open` → `Net::init`
    /// → `IOSpace.Attach` (tuỳ chọn).
    ///
    /// `ecam` là cửa sổ **2 MiB** đã map `Device RW U` của ECAM (caller dựng bằng
    /// `Frame.GetAddress(pci_ecam)` + `Frame.Map(..., MAP_DEVICE)` — khuôn `pci_probe.elf`,
    /// `KT-420e`); [`Ecam::new`] từ chối cửa sổ hẹp hơn nên sai cỡ là [`NetsrvError::Abi`].
    ///
    /// Thứ tự **cố định** (mỗi bước fail-closed, không bước nào bỏ qua):
    /// 1. `BootCaps::require_scan`/`require_claim` — thiếu cap ⇒ `NotSupported` **trước** khi chạm;
    /// 2. [`find_net`] (`0x1000` rồi `0x1041`) + [`read_window`] (ids/class/4 capability);
    /// 3. `pcidrv::claim(..., SIZE_BITS_2M)` — `Retype(Frame)` + `GetAddress` + `Map(device)`;
    /// 4. `pcibus::probe_assigned` — kiểm BAR nằm **trong** Frame vừa claim, đo `bar_size`, bật
    ///    `command` (memory + bus master) — đúng đường "firmware đã gán BAR" của U-mode;
    /// 5. [`bar_region`] cắt cửa sổ BAR; [`own_token`] mint token DMA từ `ram_untyped`;
    /// 6. `vifast_virtio_u::open` (kiểm capability/BAR/arena) + [`init`] (`Net::init`);
    /// 7. [`accept_attach`] — `NotSupported 18` ⇒ `Ok(None)` (vắng IOMMU là **bình thường**).
    pub fn new<I: Invoke>(
        inv: &mut I,
        caps: BootCaps,
        ecam: &MmioRegion,
        placement: Placement,
    ) -> Result<Self, NetsrvError> {
        caps.require_scan().map_err(NetsrvError::Abi)?;
        caps.require_claim().map_err(NetsrvError::Abi)?;
        let ecam = Ecam::new(*ecam).map_err(NetsrvError::Abi)?;
        let mut link = EcamLink { ecam: &ecam };
        let bdf = find_net(&mut link, vifast_pcidrv::SCAN)?;
        // **`KT-474c`** — `dev` thật của BDF cho `interrupt-map` (xem `pci_dev`).
        let pci_dev = bdf.dev;
        // (2) Danh tính + capability **trước** khi tiêu một Frame Device 2 MiB.
        let window = read_window(&ecam.cfg(bdf), bdf)?;
        // **`KT-474c`** — `Interrupt Pin` (0x3D) đọc **một lần** từ config space thật: bind line
        // sau `new` không cần Ecam nữa (cùng khuôn `blksrv::interrupt_pin` của `KT-474b`).
        let pin = ecam.cfg(bdf).read8(CFG_INTERRUPT_PIN) & 0x07;
        // (3) BAR: Frame Device 2 MiB kế tiếp của watermark `pci_mmio`.
        let claimed = claim(
            inv,
            &caps,
            bdf,
            placement.bar_va,
            placement.bar_frame_slot,
            SIZE_BITS_2M,
        )
        .map_err(NetsrvError::Abi)?;
        // (4) `probe_assigned` kiểm BAR **trong** cửa sổ đã claim (qua `claim_window_contains`).
        set_claim_window(claimed.pa, MAX_BAR_BYTES);
        let mut cfg = ecam.cfg(bdf);
        let report = probe_assigned(
            &mut cfg,
            VirtioKind::Net,
            claim_window_contains,
            MAX_BAR_BYTES,
        )
        .map_err(from_pci)?;
        if report.caps != window.caps {
            // Đọc hai lần phải ra **cùng** capability; lệch ⇒ Bus/ECAM không ổn định ⇒ dừng.
            return Err(NetsrvError::NotSupported);
        }
        let bar = bar_region(&claimed, report.bar_base, report.bar_size)?;
        // (5) Arena DMA 4 KiB từ `ram_untyped` (token chỉ mint sau 2 invocation kernel).
        let token = own_token(inv, &caps, &placement)?;
        // (6) `open` kiểm capability nằm trong BAR + arena ≥ 1 trang, rồi `Net::init`.
        let (transport, mut bus, mut dma) = open(&report, &bar, token).map_err(from_open)?;
        let net = Net::new();
        let net_report = init(&net, &mut bus, &transport, &mut dma)?;
        let mmio_faults = bus.take_faults();
        let dma_faults = dma.take_faults();
        // (7) `IOSpace` **tuỳ chọn**: 18 = vắng IOMMU (đường PA), giữ nguyên để in evidence.
        let ioas = accept_attach(inv, &caps, bdf, placement.ios_slot)?;
        Ok(Self {
            net,
            transport,
            bar,
            bar_pa: report.bar_base,
            dma,
            clock: SysClock::new(),
            ioas,
            report: net_report,
            mmio_faults,
            dma_faults,
            pci_dev,
            pin,
            irq: None,
            irq_acks: 0,
            irq_isr_hits: 0,
            irq_ack_err: 0,
        })
    }

    /// Gửi **một** frame (không kể `virtio_net_hdr`), poll `used` tối đa `timeout` (ns).
    pub fn send_frame(&mut self, frame: &[u8], timeout: u64) -> Result<(), NetsrvError> {
        // Cửa sổ mượn **đúng** trường `bar` (không mượn cả `self`) để `&mut self.dma`/
        // `&mut self.clock` vẫn rời nhau ở cùng lời gọi.
        let mut bus = BarWindow::new(&self.bar, self.bar_pa);
        // **`KT-474c`** — **mốc "một request bắt đầu"**: lần `clock.now()` đầu của engine (đúng
        // sau khi đẩy descriptor + notify) chặn trên `Notification` thay vì quay vòng `used->idx`.
        self.clock.arm();
        let result = send(
            &self.net,
            &mut bus,
            &mut self.dma,
            &mut self.clock,
            frame,
            timeout,
        );
        self.mmio_faults = self.mmio_faults.saturating_add(bus.take_faults());
        self.dma_faults = self.dma_faults.saturating_add(self.dma.take_faults());
        self.finish_irq();
        result
    }

    /// Nhận **một** frame, poll `used` tối đa `timeout` (ns); `None` = hết hạn/chưa có.
    pub fn recv_frame_wait(&mut self, out: &mut [u8], timeout: u64) -> Option<usize> {
        // Cửa sổ mượn **đúng** trường `bar` (không mượn cả `self`) để `&mut self.dma`/
        // `&mut self.clock` vẫn rời nhau ở cùng lời gọi.
        let mut bus = BarWindow::new(&self.bar, self.bar_pa);
        // **`KT-474c`** — mốc request bắt đầu: chờ **một** ngắt trước vòng poll `used->idx`.
        // `timeout == 0` là poll **không chờ** (`recv_frame`) ⇒ không arm.
        if timeout > 0 {
            self.clock.arm();
        }
        let result = recv_wait(
            &self.net,
            &mut bus,
            &mut self.dma,
            &mut self.clock,
            out,
            timeout,
        );
        self.mmio_faults = self.mmio_faults.saturating_add(bus.take_faults());
        self.dma_faults = self.dma_faults.saturating_add(self.dma.take_faults());
        self.finish_irq();
        result
    }

    /// Nhận **một** frame nếu đã có — **không** chờ (`timeout = 0`).
    pub fn recv_frame(&mut self, out: &mut [u8]) -> Option<usize> {
        self.recv_frame_wait(out, 0)
    }

    /// Vòng phục vụ **bounded**: nhận một frame với trần [`RX_TIMEOUT_NS`] (poll `used->idx`,
    /// không ngắt — `D2-275` Q5 #2). `None` = không có frame trong trần đó.
    pub fn poll(&mut self, out: &mut [u8]) -> Option<usize> {
        self.recv_frame_wait(out, RX_TIMEOUT_NS)
    }

    /// MAC đã đàm phán (toàn 0 ⇔ chưa `init` — không thể xảy ra với giá trị dựng bởi [`Self::new`]).
    pub fn mac(&self) -> [u8; 6] {
        self.net.mac()
    }

    /// Bộ đếm của `netdev` (tx/rx frame+byte, notify, lỗi, timeout, `id_mismatch`).
    pub fn stats(&self) -> Stats {
        self.net.stats()
    }

    /// Cỡ frame Ethernet lớn nhất driver nhận/gửi (không kể header virtio).
    pub const fn max_frame_bytes() -> usize {
        MAX_FRAME_BYTES
    }

    /// `domain` của `IOSpace` khi nền tảng **có** IOMMU; `None` ⇔ `Attach` trả `NotSupported 18`
    /// (ảnh sản phẩm `rv`) ⇒ DMA đang dùng `IOVA = PA`.
    pub fn ioas(&self) -> Option<u64> {
        self.ioas
    }

    /// Siêu dữ liệu transport (địa chỉ 4 vùng capability + `notify_off_multiplier`).
    pub fn transport(&self) -> &Transport {
        &self.transport
    }

    /// PA gốc của arena DMA (= `iova` khi vắng IOMMU).
    pub fn arena_pa(&self) -> u64 {
        self.dma.base()
    }

    /// Tổng số truy cập MMIO bị từ chối từ lúc init (evidence: **phải 0**).
    pub fn mmio_faults(&self) -> u32 {
        self.mmio_faults
    }

    /// Tổng số truy cập DMA bị từ chối từ lúc init (evidence: **phải 0**).
    pub fn dma_faults(&self) -> u32 {
        self.dma_faults
    }

    /// Số lần [`SysClock`] phải dùng nhánh dự phòng (evidence: **phải 0** khi có `ClockRead`).
    pub fn clock_fallbacks(&self) -> u64 {
        self.clock.fallbacks()
    }

    /// **`KT-474c`** (`D2-327`) — bind **ngắt thật** cho `virtio-net`: `IrqControl.GetLine` →
    /// `IrqHandler.SetNotification` (khuôn `blksrv` của `KT-474b`; `GetLine`/`SetNotification` mở
    /// line ở PLIC **trong cùng invocation**, `KT-419-fix`).
    ///
    /// Thành công ⇒ cài `wait` làm nguồn chờ của mọi request ([`SysClock::set_irq_wait`]) — mỗi
    /// request chặn **một** lần trên `Notification` thay vì quay `used->idx`. Hỏng ⇒ trả
    /// `(chặng, mã)` **có tên**; caller in fail-closed và **giữ poll** (line chưa enable nên
    /// không nuốt ngắt).
    pub fn bind_irq<I: Invoke>(
        &mut self,
        inv: &mut I,
        irq_ctrl: u64,
        ntfn_slot: u64,
        wait: IrqWait,
    ) -> Result<NetIrq, (&'static str, u64)> {
        let Some(line) = intx_line(self.pci_dev, self.pin) else {
            return Err(("interrupt_pin", u64::from(self.pin)));
        };
        let handler = match inv.invoke(
            irq_ctrl,
            vifast_abi::IRQCONTROL_GETLINE,
            [u64::from(line), 0, 0, 0],
        ) {
            Ok((_, slot)) => slot,
            Err(code) => return Err(("get_line", code)),
        };
        match inv.invoke(
            handler,
            vifast_abi::IRQHANDLER_SETNOTIFICATION,
            [ntfn_slot, 0, 0, 0],
        ) {
            Ok(_) => {}
            Err(code) => return Err(("set_notification", code)),
        }
        let irq = NetIrq {
            line,
            pin: self.pin,
            handler,
        };
        self.irq = Some(irq);
        self.clock.set_irq_wait(wait);
        Ok(irq)
    }

    /// **`KT-474c`** — kết thúc một request **có ngắt thật**: đọc (xoá) `ISR` của thiết bị **rồi**
    /// `Ack` (unmask). Thứ tự **bắt buộc** với PLIC level-triggered: `Ack` trước khi đọc ISR ⇒
    /// nguồn INTx còn mức cao ⇒ PLIC báo lại ngay (bão ngắt — bài học `KT-474`/`KT-474b`).
    ///
    /// Không làm gì khi request thức bởi **deadline** (không có ngắt nào bị mask để `Ack`) hoặc
    /// khi chưa bind.
    fn finish_irq(&mut self) {
        self.clock.disarm();
        let Some(irq) = self.irq else {
            return;
        };
        if !self.clock.take_woke() {
            return;
        }
        let (isr, faults) = {
            let bus = BarWindow::new(&self.bar, self.bar_pa);
            let byte = bus.read8(self.net.isr_addr());
            (byte, bus.take_faults())
        };
        self.mmio_faults = self.mmio_faults.saturating_add(faults);
        if isr != 0 {
            self.irq_isr_hits = self.irq_isr_hits.saturating_add(1);
        }
        let mut inv = SysInvoke;
        match inv.invoke(irq.handler, vifast_abi::IRQHANDLER_ACK, [0; 4]) {
            Ok(_) => self.irq_acks = self.irq_acks.saturating_add(1),
            Err(code) => {
                if self.irq_ack_err == 0 {
                    self.irq_ack_err = code as u32;
                }
            }
        }
    }

    /// Line/handler INTx đã bind (`None` = đường poll).
    pub const fn irq(&self) -> Option<NetIrq> {
        self.irq
    }

    /// Số lần `Notification.Wait` thức bởi **ngắt thật** (`> 0` ⇔ đường ngắt sống).
    pub const fn irq_wakes(&self) -> u32 {
        self.clock.irq_wakes()
    }

    /// Số lần `Notification.Wait` thức bởi **deadline timer notification** của kernel.
    pub const fn irq_timeouts(&self) -> u32 {
        self.clock.irq_timeouts()
    }

    /// **`KT-474d`** — số request đã hoàn tất **trước** khi arm (`used->idx` pre-check của
    /// engine) ⇒ không chờ/không sinh cửa sổ ngắt. Bằng chứng A/B của `KT-474d`.
    pub const fn irq_prechecks(&self) -> u32 {
        self.clock.irq_prechecks()
    }

    /// Số `Ack` (unmask) thành công.
    pub const fn irq_acks(&self) -> u32 {
        self.irq_acks
    }

    /// Số lần đọc `ISR` thấy bit nguồn (thiết bị báo thật).
    pub const fn irq_isr_hits(&self) -> u32 {
        self.irq_isr_hits
    }

    /// Mã lỗi **đầu tiên** của `IrqHandler.Ack` (0 = chưa lỗi lần nào).
    pub const fn irq_ack_err(&self) -> u32 {
        self.irq_ack_err
    }

    /// Đồng hồ của driver (syscall `ClockRead`, cùng đơn vị ns) — `KT-421b` cần nó cho ngăn xếp
    /// [`crate::stack`] (`vifast-net` nhận `Clock::now(&self)` tách khỏi `Link`).
    pub fn now(&mut self) -> u64 {
        self.clock.now()
    }

    /// Ảnh chụp evidence cho TAP/`KT-421c`: mọi số **đọc lại từ trạng thái driver**, không hằng.
    pub fn evidence(&self) -> NetsrvEvidence {
        NetsrvEvidence {
            mac: self.net.mac(),
            status: self.report.status,
            queue_size_rx: self.report.queue_size_rx,
            queue_size_tx: self.report.queue_size_tx,
            device_features: self.report.device_features,
            driver_features: self.report.driver_features,
            bar_pa: self.report.bar_base,
            bar_size: self.report.bar_size,
            arena_pa: self.dma.base(),
            arena_va: self.dma.va(),
            ioas: self.ioas,
            mmio_faults: self.mmio_faults,
            dma_faults: self.dma_faults,
            clock_fallbacks: self.clock.fallbacks(),
            stats: self.net.stats(),
        }
    }
}

/// Ảnh chụp số đo của một phiên [`Netsrv`] — dùng cho dòng evidence `# netsrv: …` ở `KT-421c`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NetsrvEvidence {
    /// MAC đọc từ `virtio_net_config`.
    pub mac: [u8; 6],
    /// `device_status` sau `DRIVER_OK`.
    pub status: u8,
    /// Cỡ queue `rx` driver đặt.
    pub queue_size_rx: u16,
    /// Cỡ queue `tx` driver đặt.
    pub queue_size_tx: u16,
    /// Feature thiết bị (hai trang 32 bit).
    pub device_features: u64,
    /// Feature driver đã đàm phán.
    pub driver_features: u64,
    /// PA gốc của BAR.
    pub bar_pa: u64,
    /// Cỡ BAR.
    pub bar_size: u64,
    /// PA gốc arena DMA (= `iova` khi vắng IOMMU).
    pub arena_pa: u64,
    /// VA của arena (chẩn đoán).
    pub arena_va: usize,
    /// `domain` `IOSpace` nếu có IOMMU (ảnh `rv`: `None`).
    pub ioas: Option<u64>,
    /// Truy cập MMIO bị từ chối (phải 0).
    pub mmio_faults: u32,
    /// Truy cập DMA bị từ chối (phải 0).
    pub dma_faults: u32,
    /// Số lần đồng hồ dùng nhánh dự phòng (phải 0).
    pub clock_fallbacks: u64,
    /// Bộ đếm `netdev`.
    pub stats: Stats,
}

/// `PciBus` trên [`Ecam`] của `pcidrv` — chỉ 15 dòng keo để dùng **cùng** vòng quét
/// `pcidrv::scan::find` mà không chép lại quy tắc PCI (`D2-110A`).
struct EcamLink<'a> {
    ecam: &'a Ecam,
}

impl PciBus for EcamLink<'_> {
    type Cfg<'b>
        = EcamCfg<'b>
    where
        Self: 'b;

    fn cfg(&mut self, bus: u8, dev: u8, func: u8) -> EcamCfg<'_> {
        // Vòng quét chỉ đi trong dải hợp lệ; `min` là phòng thủ để **không** panic nếu ai gọi
        // `cfg` bằng số ngoài không gian PCI (cùng khuôn `pcidrv::ecam::EcamBus`).
        let bdf = match Bdf::new(bus, dev.min(MAX_DEV), func.min(MAX_FUNC)) {
            Some(bdf) => bdf,
            None => Bdf {
                bus,
                dev: 0,
                func: 0,
            },
        };
        self.ecam.cfg(bdf)
    }
}

/// Cỡ queue driver **đặt** (`net::QUEUE_SIZE`) — tái xuất để test/TAP không chép số (`D2-11`).
pub const NET_QUEUE_SIZE: u16 = QUEUE_SIZE;

#[cfg(test)]
mod tests {
    //! Ca **thuần** (không cần fake bus) — phần lớn host test nằm ở `tests/net.rs`.

    use super::*;

    /// `id` object `Frame` đọc từ spec qua `vifast_abi` — không hardcode 11 (`D2-11`).
    #[test]
    fn object_id_lay_tu_spec() {
        let frame = object_id("Frame");
        assert_ne!(frame, 0, "Frame phải có trong CORE_OBJECTS");
        assert_eq!(frame, 11, "spec/abi.toml: Frame = 11");
        assert_eq!(object_id("IOSpace"), 14);
        assert_eq!(object_id("KhongCo"), 0, "tên lạ ⇒ 0 (caller từ chối)");
    }

    /// Ánh xạ **chặng** của `netdev` — mỗi chặng một kết luận, chặng lạ giữ nguyên tên.
    #[test]
    fn anh_xa_chang_init() {
        assert_eq!(from_stage("layout"), NetsrvError::Layout);
        assert_eq!(from_stage("dma_align"), NetsrvError::Dma);
        assert_eq!(from_stage("queue_size"), NetsrvError::QueueSize);
        for stage in ["version1", "features_ok", "queues", "mac"] {
            assert_eq!(from_stage(stage), NetsrvError::Unsupported);
        }
        assert_eq!(
            from_stage("config_generation"),
            NetsrvError::Startup("config_generation"),
            "chặng chưa có biến thể riêng phải giữ nguyên tên"
        );
        assert_eq!(NetsrvError::Startup("reset").name(), "Startup");
        assert_eq!(NetsrvError::Startup("reset").detail(), "reset");
    }

    /// **`KT-474d`** (`D2-335`) — bộ đếm pre-check: chỉ đếm lần **arm còn nguyên** khi request
    /// kết thúc (engine đã thấy `used->idx` hoàn tất ⇒ không chờ); ảnh **không** bind ngắt
    /// (`wait = None`) không bao giờ arm nên `precheck = 0` (đường `net-no-irq`).
    #[test]
    fn kt474d_precheck_dem_arm_chua_tieu() {
        let mut bound = SysClock::new();
        bound.set_irq_wait(|| true);
        bound.arm();
        assert!(bound.has_irq());
        bound.disarm();
        assert_eq!(
            bound.irq_prechecks(),
            1,
            "request xong trước lần now() ⇒ arm bị bỏ ⇒ +1 (không chờ, không cửa sổ)"
        );
        assert_eq!(bound.irq_wakes(), 0, "pre-check không phải ngắt thật");
        assert_eq!(bound.irq_timeouts(), 0, "pre-check không phải deadline");

        let mut poll_only = SysClock::new();
        poll_only.arm();
        poll_only.disarm();
        assert_eq!(
            poll_only.irq_prechecks(),
            0,
            "không bind ngắt ⇒ không arm ⇒ không đếm (ca âm net-no-irq)"
        );
    }

    /// Mã lỗi ABI chỉ có khi lỗi đến từ invocation — lấy từ spec, không chép số.
    #[test]
    fn ma_abi_chi_khi_invocation_loi() {
        assert_eq!(NetsrvError::NotSupported.abi_code(), None);
        let abi = NetsrvError::Abi(DriverError::NotSupported);
        assert_eq!(abi.abi_code(), Some(18));
        assert_eq!(abi.name(), "Abi");
        assert_eq!(abi.detail(), "NotSupported");
    }
}
