// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-423d`** — lõi driver `virtio-rng` **U-mode**: tìm thiết bị trên ECAM bằng
//! [`vifast_pcidrv`], `claim` BAR, cấp arena DMA từ `ram_untyped`, rồi chạy
//! [`vifast_virtio::rngdev`] qua hai cổng **đã kiểm** của U-mode
//! ([`vifast_virtio_u::BarWindow`] cho MMIO, [`vifast_virtio_u::DmaArena`] cho DMA).
//!
//! # Hai tầng, một nguồn quyết định
//!
//! | Tầng | Nội dung | Kiểm trên host? |
//! |---|---|---|
//! | **Engine** ([`init`]/[`fill`]) | chính sách driver trên trait `MmioBus`/`DmaPool`/`Clock`: ánh xạ **1:1** `RngError` thành [`RngsrvError`] | **Có** — rig `vifast_virtio_u::fake::{FakeBus, FakeDma}` + hook entropy riêng của test |
//! | **Product** ([`Rngsrv`]) | chuỗi bring-up thật: [`find_rng`] → [`read_window`] → `pcidrv::claim` → [`bar_region`] → `probe_assigned` → [`own_token`] → `vifast_virtio_u::open` → [`init`] → [`accept_attach`] | Chỉ **type-check** trên host (cần cap/MMIO thật) — bằng chứng phần cứng ở `KT-423f` (QEMU) |
//!
//! Tầng engine là **một** chỗ duy nhất ánh xạ lỗi của `rngdev` và giữ trần poll; [`Rngsrv`]
//! không tự viết lại chuỗi nào — nó chỉ dựng đối tượng rồi gọi engine (cùng khuôn `KT-420g`:
//! adapter một chỗ, driver nhiều chỗ dùng).
//!
//! # Hợp đồng phần cứng (`D2-275` Q5)
//!
//! * **`IOVA = PA`**: ảnh sản phẩm `rv` **không** có IOMMU ⇒ `IOSpace.Attach` trả
//!   `NotSupported (18)`. [`accept_attach`] coi `18` là **đường bình thường** (trả `Ok(None)`),
//!   mọi mã khác là lỗi ABI thật; PA lấy từ `Frame.GetAddress` bên trong
//!   [`vifast_user_abi::dma::DmaRegion::map_from_cap`] (`D2-275` §3 Q4 — driver **không** tự khai
//!   VA/PA, token chỉ mint khi **cả hai** invocation kernel trả `Ok`).
//! * **Poll, không ngắt**: `IrqHandler`/`GetMsi` **không** dùng (`D2-275` Q5 #2) — mọi lời gọi
//!   `used->idx` đều có **trần** ([`FILL_TIMEOUT_NS`], đồng hồ [`SysClock`]).
//! * **BAR 2 MiB**: `pci_mmio` là `Untyped` **Device** cấp theo watermark 2 MiB (`D2-99(f)`:
//!   driver **không** chọn offset) ⇒ `pcidrv::claim(..., SIZE_BITS_2M)` rồi [`bar_region`] cắt
//!   cửa sổ `bar_size` **bên trong** Frame vừa claim; BAR ngoài Frame ⇒
//!   [`RngsrvError::NotSupported`] (fail-closed, không đọc rác).
//! * **BDF không hardcode**: [`find_rng`] quét `(vendor, device) = (0x1af4, 0x1005 | 0x1044)` trên
//!   dải ECAM do caller truyền (`pcidrv::SCAN`); QEMU gán slot theo thứ tự `-device` nên hardcode
//!   BDF là flaky (recon W9 §2.2). Class `00:ff:00` là **phần của danh tính**
//!   ([`read_window`] kiểm trước khi tiêu một Frame Device 2 MiB).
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
use vifast_pcidrv::invoke::{Invoke, RETYPE, SIZE_BITS_2M, SIZE_BITS_4K};
use vifast_pcidrv::scan::{find, Bdf, Match};
use vifast_user_abi::dma::{DmaBuf, DmaRegion};
use vifast_user_abi::mmio::MmioRegion;
use vifast_virtio::blkdev::Transport;
use vifast_virtio::dma::DmaPool;
use vifast_virtio::mmio::MmioBus;
use vifast_virtio::pci::{self, PciCfg, PciError, VirtioCaps, VirtioKind};
use vifast_virtio::pcibus::{
    probe_assigned, PciBus, PciFail, ScanRange, CFG_CLASS, CFG_PROG_IF, CFG_SUBCLASS,
};
use vifast_virtio::rng::{
    RngError, RngReport, MAX_REQUEST_BYTES, MIN_REQUEST_BYTES, QUEUE_SIZE, VIRTIO_RNG_MODERN,
    VIRTIO_RNG_MODERN_ONLY,
};
use vifast_virtio::rngdev::{Clock, Rng, DMA_PAGE_BYTES};
use vifast_virtio_u::bus::BarWindow;
use vifast_virtio_u::open::{open, OpenError};
use vifast_virtio_u::pool::DmaArena;

// ---------------------------------------------------------------------------------------------
// Hằng số — **0** số ABI chép tay (`D2-11`): số method/`size_bits` đến từ `vifast_pcidrv`,
// id object từ `vifast_abi::CORE_OBJECTS`; offset thanh ghi là dữ liệu của chuẩn virtio/PCI
// (cùng khuôn `rngdev`, không phải ABI kernel).
// ---------------------------------------------------------------------------------------------

/// Cỡ arena DMA của driver: **một** trang 4 KiB — đủ ring + đệm entropy của `rngdev`
/// (`rngdev::DMA_PAGE_BYTES`, tự kiểm `layout` trong `Rng::init`).
pub const ARENA_BYTES: usize = DMA_PAGE_BYTES;

/// Số byte entropy **mặc định** của một request (nằm trong `[MIN_REQUEST_BYTES,
/// MAX_REQUEST_BYTES]` của `rngdev`; đủ mẫu cho cổng chất lượng `entropy_ok`).
pub const ENTROPY_BYTES: usize = 64;

/// Số byte entropy **tối thiểu** cho seed của `vifast-core` (`ENTROPY_MIN_SEED_BYTES = 32`).
pub const ENTROPY32_BYTES: usize = 32;

/// Cỡ **lớn nhất** của một BAR mà driver nhận: đúng một Frame Device 2 MiB (`SIZE_BITS_2M`).
pub const MAX_BAR_BYTES: u64 = 1 << SIZE_BITS_2M;

/// Class code PCI 24 bit của `virtio-rng`: Unclassified / Other / `00:ff:00` (PCI Code and ID
/// Assignment Spec; virtio §4.1.2 — rng không có lớp chức năng riêng).
pub const RNG_CLASS: u32 = 0x0000_FF00;

/// Trần thời gian **mặc định** cho một lần [`Rngsrv::fill`] (ns) — `rngdev` nhận timeout tương
/// đối theo đơn vị của [`Clock`] (`SysClock` = ns, `D2-88(b)`).
pub const FILL_TIMEOUT_NS: u64 = 10_000_000;

/// Bước nhảy của [`SysClock`] khi syscall `ClockRead` hỏng: 1 ms. Nhờ nó mọi `deadline` hữu hạn
/// vẫn hết hạn trong ≤ `timeout / 1 ms` vòng — **không** treo vô hạn (`D2-53` Q11 fail-closed).
const CLOCK_FALLBACK_STEP_NS: u64 = 1_000_000;

/// Offset thanh ghi `device_status` trong common config (virtio §4.1.4.3) — đọc **sau** `init`
/// để evidence "health" có `status` thật từ thiết bị, không suy từ trạng thái driver.
const C_DEVICE_STATUS: u64 = 0x14;
/// Offset thanh ghi `queue_enable` (16 bit) — evidence sức khoẻ queue 0 (phải `1`).
const C_QUEUE_ENABLE: u64 = 0x1c;

/// Số parity của `dev`/`func` khi dựng `Bdf` từ vòng quét (vòng quét chỉ đi trong dải hợp lệ;
/// nhánh `min` là phòng thủ để **không** panic nếu ai gọi `PciBus::cfg` bằng số sai).
const MAX_DEV: u8 = 31;
const MAX_FUNC: u8 = 7;

// ---------------------------------------------------------------------------------------------
// Lỗi
// ---------------------------------------------------------------------------------------------

/// Lỗi của driver — **mỗi biến thể là một quyết định fail-closed**, không có "lỗi khác".
///
/// Ánh xạ `RngError` giữ **nguyên** kết luận (không gộp): `LowEntropy` khác `Io` khác `Timeout`,
/// vì mỗi cái đòi một hành động điều tra khác nhau ở `KT-423f`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RngsrvError {
    /// Không có function `0x1af4:0x1005|0x1044` (class `00:ff:00`) trên dải ECAM đã quét.
    NotFound,
    /// Thiếu cap boot / thiếu capability virtio / BAR ngoài Frame đã claim / `open` từ chối
    /// (mã tinh thần `NotSupported` = 18 của `spec/abi.toml`).
    NotSupported,
    /// Thiết bị **thiếu feature bắt buộc** (`VIRTIO_F_VERSION_1`), từ chối `FEATURES_OK`, báo
    /// thiếu queue, hoặc `device_status` sau `DRIVER_OK` sai chuỗi — đường không dùng được.
    Unsupported,
    /// `queue_size` thiết bị **nhỏ hơn** `MIN_QUEUE_SIZE` hoặc không phải luỹ thừa 2 (hoặc đọc
    /// lại sau khi ghi không khớp) — `rngdev` dừng ở chặng `queue_size`.
    QueueSize,
    /// DMA: token không mint được, arena < 1 trang, `alloc(4096, 4096)` trả `None`/lệch căn.
    Dma,
    /// Độ dài yêu cầu ngoài `[MIN_REQUEST_BYTES, MAX_REQUEST_BYTES]` — **trước** khi chạm ring.
    BadLen,
    /// Poll `used->idx` quá hạn — **có trần** theo timeout caller truyền.
    Timeout,
    /// `used->id` lệch head hoặc `used->len` vô lý (`rngdev` đếm `errors`).
    Io,
    /// Mẫu trả về **không** qua cổng chất lượng `entropy_ok` (toàn 0 / gần như hằng) — fail-closed,
    /// byte rác **không** được coi là entropy.
    LowEntropy,
    /// Chưa `init` xong (gọi [`fill`] trước [`init`] — chỉ xảy ra khi dùng engine trực tiếp).
    NotReady,
    /// `Tcb.Exec`/invocation kernel trả **mã ABI** (giữ mã gốc để `KT-423f` in `err=<mã>`).
    Abi(DriverError),
}

impl RngsrvError {
    /// Tên để in evidence (`D2-102`: in **tên**, không in số trần).
    pub const fn name(self) -> &'static str {
        match self {
            RngsrvError::NotFound => "NotFound",
            RngsrvError::NotSupported => "NotSupported",
            RngsrvError::Unsupported => "Unsupported",
            RngsrvError::QueueSize => "QueueSize",
            RngsrvError::Dma => "Dma",
            RngsrvError::BadLen => "BadLen",
            RngsrvError::Timeout => "Timeout",
            RngsrvError::Io => "Io",
            RngsrvError::LowEntropy => "LowEntropy",
            RngsrvError::NotReady => "NotReady",
            RngsrvError::Abi(_) => "Abi",
        }
    }

    /// Chặng chi tiết khi có (`Abi(error)` → tên lỗi ABI), ngược lại trùng [`Self::name`]. Chỉ để
    /// in evidence; **không** phải khoá so sánh.
    pub const fn detail(self) -> &'static str {
        match self {
            RngsrvError::Abi(error) => error.name(),
            other => other.name(),
        }
    }

    /// Mã ABI **gốc** khi lỗi đến từ invocation kernel; `None` cho lỗi thuần của driver.
    ///
    /// Số lấy từ `vifast_abi::ERRORS` qua [`DriverError::code`] — **không** chép tay (`D2-11`).
    pub const fn abi_code(self) -> Option<u64> {
        match self {
            RngsrvError::Abi(error) => Some(error.code()),
            _ => None,
        }
    }
}

/// `RngError` → [`RngsrvError`] (1:1, không gộp: mỗi biến thể là một kết luận khác nhau).
fn from_rng(error: RngError) -> RngsrvError {
    match error {
        RngError::NotReady => RngsrvError::NotReady,
        RngError::NoDevice => RngsrvError::NotFound,
        RngError::Version1 => RngsrvError::Unsupported,
        RngError::Features => RngsrvError::Unsupported,
        RngError::FeaturesOk => RngsrvError::Unsupported,
        RngError::Queues => RngsrvError::Unsupported,
        RngError::QueueSize => RngsrvError::QueueSize,
        RngError::QueueEnable => RngsrvError::Unsupported,
        RngError::DriverOk => RngsrvError::Unsupported,
        RngError::BadLen => RngsrvError::BadLen,
        RngError::Timeout => RngsrvError::Timeout,
        RngError::Io => RngsrvError::Io,
        RngError::LowEntropy => RngsrvError::LowEntropy,
    }
}

/// `PciFail` của `pcibus`: chỉ `NoDevice` là "không có thiết bị"; còn lại là "thiết bị/cấu hình
/// không dùng được" ⇒ `NotSupported` (fail-closed, không thử đoán BAR khác).
fn from_pci(fail: PciFail) -> RngsrvError {
    match fail.error {
        PciError::NoDevice => RngsrvError::NotFound,
        _ => RngsrvError::NotSupported,
    }
}

/// `OpenError` của `vifast-virtio-u::open`: ba lỗi **arena** là DMA, còn lại là cấu hình PCI/BAR.
fn from_open(error: OpenError) -> RngsrvError {
    match error {
        OpenError::ArenaEmpty | OpenError::ArenaBaseZero | OpenError::ArenaTooSmall => {
            RngsrvError::Dma
        }
        _ => RngsrvError::NotSupported,
    }
}

// ---------------------------------------------------------------------------------------------
// Tìm thiết bị + đọc capability (thuần trên trait `PciBus`/`PciCfg` ⇒ host test được)
// ---------------------------------------------------------------------------------------------

/// Một thiết bị `virtio-rng` đã **xác minh danh tính** + bốn capability đọc từ config space.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RngWindow {
    /// Địa chỉ function tìm được (không hardcode).
    pub bdf: Bdf,
    /// Vendor id (`0x1af4`).
    pub vendor: u16,
    /// Device id (`0x1005` hoặc `0x1044`).
    pub device: u16,
    /// Class code 24 bit (phải bằng [`RNG_CLASS`]).
    pub class: u32,
    /// Bốn capability + `notify_off_multiplier` — đọc bởi `pci::parse_caps`.
    pub caps: VirtioCaps,
}

/// Tìm function `virtio-rng` trên một [`PciBus`]: thử device id `0x1005` (transitional) rồi
/// `0x1044` (modern-only) — **cả hai** là id mà `rng::is_virtio_rng` chấp nhận.
///
/// Quét **hai lượt** thay vì một `Match` hỗn hợp vì `pcidrv::Match` so **một** cặp id; sai id ⇒
/// [`RngsrvError::NotFound`] (không PANIC, không đoán function khác).
pub fn find_rng<B: PciBus>(link: &mut B, scan: ScanRange) -> Result<Bdf, RngsrvError> {
    for device in [VIRTIO_RNG_MODERN, VIRTIO_RNG_MODERN_ONLY] {
        let want = Match::Ids {
            vendor: pci::VENDOR_VIRTIO,
            device,
        };
        if let Some(bdf) = find(link, want, scan) {
            return Ok(bdf);
        }
    }
    Err(RngsrvError::NotFound)
}

/// Đọc/kiểm một function **đã biết**: ids phải là virtio-rng (`0x1af4:0x1005|0x1044`), class phải
/// `00:ff:00`, và `pci::parse_caps` phải thấy **đủ** bốn capability trong **một** BAR.
///
/// Gọi **trước** `pcidrv::claim` để mọi lỗi "thiết bị không phải virtio-rng"/"thiếu capability"
/// dừng lại **trước** khi tiêu một Frame Device 2 MiB.
pub fn read_window<C: PciCfg>(cfg: &C, bdf: Bdf) -> Result<RngWindow, RngsrvError> {
    let (vendor, device) = pci::read_ids(cfg);
    if !pci::is_virtio_rng(vendor, device) {
        return Err(RngsrvError::NotFound);
    }
    let class = ((cfg.read8(CFG_CLASS) as u32) << 16)
        | ((cfg.read8(CFG_SUBCLASS) as u32) << 8)
        | cfg.read8(CFG_PROG_IF) as u32;
    if class != RNG_CLASS {
        return Err(RngsrvError::NotFound);
    }
    let caps = pci::parse_caps(cfg).map_err(|_| RngsrvError::NotSupported)?;
    Ok(RngWindow {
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
) -> Result<MmioRegion, RngsrvError> {
    if bar_size == 0 {
        return Err(RngsrvError::NotSupported);
    }
    let frame_bytes = 1u64
        .checked_shl(u32::try_from(claimed.size_bits).map_err(|_| RngsrvError::NotSupported)?)
        .ok_or(RngsrvError::NotSupported)?;
    let offset = bar_base
        .checked_sub(claimed.pa)
        .ok_or(RngsrvError::NotSupported)?;
    let end = offset
        .checked_add(bar_size)
        .ok_or(RngsrvError::NotSupported)?;
    if end > frame_bytes {
        return Err(RngsrvError::NotSupported);
    }
    let va = claimed
        .va
        .checked_add(offset)
        .ok_or(RngsrvError::NotSupported)?;
    let va = usize::try_from(va).map_err(|_| RngsrvError::NotSupported)?;
    let len = usize::try_from(bar_size).map_err(|_| RngsrvError::NotSupported)?;
    MmioRegion::new(va, len).map_err(|_| RngsrvError::NotSupported)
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
pub fn retype_frame<I: Invoke>(inv: &mut I, untyped: u16, dst: u64) -> Result<u64, RngsrvError> {
    let ty = object_id("Frame");
    if ty == 0 {
        return Err(RngsrvError::NotSupported);
    }
    inv.invoke(u64::from(untyped), RETYPE, [dst, ty, SIZE_BITS_4K, 0])
        .map(|(_, slot)| slot)
        .map_err(|code| RngsrvError::Abi(DriverError::from_abi(code)))
}

/// Cấp arena DMA 4 KiB từ `ram_untyped` và **mint** token qua
/// [`DmaRegion::map_from_cap`] — đường phát hành **duy nhất** cho driver (`D2-275` §3 Q4).
///
/// Chuỗi: `Retype(Frame,12)` → `Frame.Map` + `Frame.GetAddress` (bên trong `map_from_cap`) →
/// [`DmaBuf::new`] với `iova = pa` (vắng IOMMU). Bất kỳ bước nào hỏng ⇒ [`RngsrvError::Dma`] và
/// **không** có token (không `Ok` giả).
pub fn own_token<I: Invoke>(
    inv: &mut I,
    caps: &BootCaps,
    placement: &Placement,
) -> Result<DmaBuf, RngsrvError> {
    let slot = retype_frame(inv, caps.ram_untyped, placement.dma_frame_slot)?;
    let va = usize::try_from(placement.dma_va).map_err(|_| RngsrvError::Dma)?;
    let (region, pa) = DmaRegion::map_from_cap(u64::from(caps.self_vspace), slot, va, ARENA_BYTES)
        .map_err(|_| RngsrvError::Dma)?;
    DmaBuf::new(region, 0, ARENA_BYTES, pa).map_err(|_| RngsrvError::Dma)
}

/// `IOSpace.Attach` **tuỳ chọn** (`D2-275` Q5 #2): `NotSupported (18)` là **đường bình thường**
/// trên ảnh sản phẩm `rv` (không IOMMU) ⇒ `Ok(None)` và DMA đi `IOVA = PA`; mã ABI khác là lỗi
/// thật; thành công trả `Some(domain)` (chẩn đoán — driver vẫn dùng PA, `IOSpace.Map` chưa thuộc
/// phạm vi `KT-423d`).
pub fn accept_attach<I: Invoke>(
    inv: &mut I,
    caps: &BootCaps,
    bdf: Bdf,
    ios_slot: u64,
) -> Result<Option<u64>, RngsrvError> {
    match attach(inv, caps, bdf, ios_slot) {
        Ok(domain) => Ok(Some(domain)),
        Err(DriverError::NotSupported) => Ok(None),
        Err(error) => Err(RngsrvError::Abi(error)),
    }
}

// ---------------------------------------------------------------------------------------------
// Đồng hồ
// ---------------------------------------------------------------------------------------------

/// Đồng hồ **đơn điệu** của nền tảng qua syscall `ClockRead` (11, ns — `D2-88(b)`, **không** mở
/// ABI).
///
/// Khi syscall hỏng (chưa có nền tảng cấp), đồng hồ **bước** 1 ms mỗi lần đọc thay vì đứng yên:
/// `rngdev` tính `deadline = now + timeout` rồi so `now` với nó, nên một đồng hồ kẹt sẽ làm vòng
/// poll **không bao giờ** hết hạn (treo ảnh). Bước nhảy giữ mọi `timeout` hữu hạn ⇒ hết hạn trong
/// ≤ `timeout / 1 ms` vòng (fail-closed theo hướng "timeout", không treo).
#[derive(Clone, Copy, Debug, Default)]
pub struct SysClock {
    fallback: u64,
}

impl SysClock {
    /// Đồng hồ mới (chưa đọc lần nào).
    pub const fn new() -> Self {
        Self { fallback: 0 }
    }

    /// Số lần đã dùng nhánh dự phòng (evidence: phải 0 khi nền tảng có `ClockRead`).
    pub const fn fallbacks(&self) -> u64 {
        self.fallback
    }
}

impl Clock for SysClock {
    fn now(&mut self) -> u64 {
        let out = vifast_user_abi::syscall7(SYS_CLOCK_READ, 0, 0, 0, 0, 0, 0);
        if out[0] == 0 && out[1] != 0 {
            return out[1];
        }
        self.fallback = self.fallback.saturating_add(CLOCK_FALLBACK_STEP_NS);
        self.fallback
    }
}

// ---------------------------------------------------------------------------------------------
// Engine — chính sách driver trên trait (host test 100 %)
// ---------------------------------------------------------------------------------------------

/// `Rng::init` qua engine: `RngError` được ánh xạ **một chỗ** ([`from_rng`]).
pub fn init<B: MmioBus, D: DmaPool>(
    rng: &Rng,
    bus: &mut B,
    transport: &Transport,
    dma: &mut D,
) -> Result<RngReport, RngsrvError> {
    rng.init(bus, transport, dma).map_err(from_rng)
}

/// Lấy `out.len()` byte entropy **đã qua cổng chất lượng**, poll tối đa `timeout` (đơn vị
/// [`Clock`]). Trả số byte thực nhận (bằng `out.len()` ở đường thành công).
pub fn fill<B: MmioBus, D: DmaPool, C: Clock>(
    rng: &Rng,
    bus: &mut B,
    dma: &mut D,
    out: &mut [u8],
    timeout: u64,
    clock: &mut C,
) -> Result<usize, RngsrvError> {
    rng.fill(bus, dma, out, timeout, clock).map_err(from_rng)
}

// ---------------------------------------------------------------------------------------------
// Product — một phiên driver hoàn chỉnh
// ---------------------------------------------------------------------------------------------

/// Driver `virtio-rng` U-mode **đã init**: `Rng` + transport + cửa sổ BAR + arena DMA + đồng hồ.
///
/// Cấu trúc **không** giữ `BarWindow` (nó mượn `MmioRegion`): mỗi lời gọi dựng lại một cửa sổ
/// mỏng trên `&self.bar` (`Cell` đếm lỗi nằm trong cửa sổ) rồi cộng `take_faults()` vào
/// [`Self::mmio_faults`] — nhờ vậy bộ đếm sống **qua** từng lời gọi mà không cần `unsafe`/`Rc`.
pub struct Rngsrv {
    rng: Rng,
    transport: Transport,
    /// Cửa sổ BAR **của chính** thiết bị (VA tại `bar_pa`), luôn `len >= bar_size`.
    bar: MmioRegion,
    /// PA gốc của BAR — mốc dịch địa chỉ của `Transport` thành offset trong `bar`.
    bar_pa: u64,
    dma: DmaArena,
    clock: SysClock,
    /// `IOSpace.Attach` trả `domain` (chỉ khi nền tảng **có** IOMMU); `None` = `NotSupported 18`.
    ioas: Option<u64>,
    /// Báo cáo `Rng::init` (queue/feature/entropy — evidence, không đọc lại thiết bị).
    report: RngReport,
    /// `device_status` đọc từ thiết bị **sau** `DRIVER_OK` (health; phải `0x0f`).
    status: u8,
    /// `queue_enable` của queue 0 đọc lại sau init (health; phải `1`).
    queue_enable: u16,
    /// Tổng số truy cập MMIO bị từ chối (phải 0; `mmio_faults` của evidence W9).
    mmio_faults: u32,
    /// Tổng số truy cập DMA bị từ chối (phải 0).
    dma_faults: u32,
}

impl Rngsrv {
    /// Bring-up đầy đủ: ECAM → tìm `virtio-rng` → claim BAR → arena DMA → `open` → `Rng::init`
    /// → `IOSpace.Attach` (tuỳ chọn).
    ///
    /// `ecam` là cửa sổ **2 MiB** đã map `Device RW U` của ECAM (caller dựng bằng
    /// `Frame.GetAddress(pci_ecam)` + `Frame.Map(..., MAP_DEVICE)` — khuôn `pci_probe.elf`,
    /// `KT-420e`); [`Ecam::new`] từ chối cửa sổ hẹp hơn nên sai cỡ là [`RngsrvError::Abi`].
    ///
    /// Thứ tự **cố định** (mỗi bước fail-closed, không bước nào bỏ qua):
    /// 1. `BootCaps::require_scan`/`require_claim` — thiếu cap ⇒ `NotSupported` **trước** khi chạm;
    /// 2. [`find_rng`] (`0x1005` rồi `0x1044`) + [`read_window`] (ids/class/4 capability);
    /// 3. `pcidrv::claim(..., SIZE_BITS_2M)` — `Retype(Frame)` + `GetAddress` + `Map(device)`;
    /// 4. `pcibus::probe_assigned` — kiểm BAR nằm **trong** Frame vừa claim, đo `bar_size`, bật
    ///    `command` (memory + bus master) — đúng đường "firmware đã gán BAR" của U-mode;
    /// 5. [`bar_region`] cắt cửa sổ BAR; [`own_token`] mint token DMA từ `ram_untyped`;
    /// 6. `vifast_virtio_u::open` (kiểm capability/BAR/arena) + [`init`] (`Rng::init`);
    /// 7. [`accept_attach`] — `NotSupported 18` ⇒ `Ok(None)` (vắng IOMMU là **bình thường**).
    pub fn new<I: Invoke>(
        inv: &mut I,
        caps: BootCaps,
        ecam: &MmioRegion,
        placement: Placement,
    ) -> Result<Self, RngsrvError> {
        caps.require_scan().map_err(RngsrvError::Abi)?;
        caps.require_claim().map_err(RngsrvError::Abi)?;
        let ecam = Ecam::new(*ecam).map_err(RngsrvError::Abi)?;
        let mut link = EcamLink { ecam: &ecam };
        let bdf = find_rng(&mut link, vifast_pcidrv::SCAN)?;
        // (2) Danh tính + capability **trước** khi tiêu một Frame Device 2 MiB.
        let window = read_window(&ecam.cfg(bdf), bdf)?;
        // (3) BAR: Frame Device 2 MiB kế tiếp của watermark `pci_mmio`.
        let claimed = claim(
            inv,
            &caps,
            bdf,
            placement.bar_va,
            placement.bar_frame_slot,
            SIZE_BITS_2M,
        )
        .map_err(RngsrvError::Abi)?;
        // (4) `probe_assigned` kiểm BAR **trong** cửa sổ đã claim (qua `claim_window_contains`).
        set_claim_window(claimed.pa, MAX_BAR_BYTES);
        let mut cfg = ecam.cfg(bdf);
        let report = probe_assigned(
            &mut cfg,
            VirtioKind::Rng,
            claim_window_contains,
            MAX_BAR_BYTES,
        )
        .map_err(from_pci)?;
        if report.caps != window.caps {
            // Đọc hai lần phải ra **cùng** capability; lệch ⇒ Bus/ECAM không ổn định ⇒ dừng.
            return Err(RngsrvError::NotSupported);
        }
        let bar = bar_region(&claimed, report.bar_base, report.bar_size)?;
        // (5) Arena DMA 4 KiB từ `ram_untyped` (token chỉ mint sau 2 invocation kernel).
        let token = own_token(inv, &caps, &placement)?;
        // (6) `open` kiểm capability nằm trong BAR + arena ≥ 1 trang, rồi `Rng::init`.
        let (transport, mut bus, mut dma) = open(&report, &bar, token).map_err(from_open)?;
        let rng = Rng::new();
        let rng_report = init(&rng, &mut bus, &transport, &mut dma)?;
        let mmio_faults = bus.take_faults();
        let dma_faults = dma.take_faults();
        // (6b) Health: đọc lại **từ thiết bị** sau `DRIVER_OK` (không suy từ trạng thái driver).
        let status = bus.read8(transport.common + C_DEVICE_STATUS);
        let queue_enable = bus.read16(transport.common + C_QUEUE_ENABLE);
        // (7) `IOSpace` **tuỳ chọn**: 18 = vắng IOMMU (đường PA), giữ nguyên để in evidence.
        let ioas = accept_attach(inv, &caps, bdf, placement.ios_slot)?;
        Ok(Self {
            rng,
            transport,
            bar,
            bar_pa: report.bar_base,
            dma,
            clock: SysClock::new(),
            ioas,
            report: rng_report,
            status,
            queue_enable,
            mmio_faults,
            dma_faults,
        })
    }

    /// Lấy entropy vào `out`, poll tối đa `timeout` (ns). Byte ra **đã** qua cổng chất lượng
    /// `rng::entropy_ok`; mọi bất thường ⇒ `Err` và `out` **không** bị coi là entropy hợp lệ.
    pub fn fill(&mut self, out: &mut [u8], timeout: u64) -> Result<usize, RngsrvError> {
        // Cửa sổ mượn **đúng** trường `bar` (không mượn cả `self`) để `&mut self.dma`/
        // `&mut self.clock` vẫn rời nhau ở cùng lời gọi.
        let mut bus = BarWindow::new(&self.bar, self.bar_pa);
        let result = fill(
            &self.rng,
            &mut bus,
            &mut self.dma,
            out,
            timeout,
            &mut self.clock,
        );
        self.mmio_faults = self.mmio_faults.saturating_add(bus.take_faults());
        self.dma_faults = self.dma_faults.saturating_add(self.dma.take_faults());
        result
    }

    /// Một mẫu entropy [`ENTROPY_BYTES`] (64 B) với trần [`FILL_TIMEOUT_NS`] — đường dùng chính
    /// của dịch vụ endpoint (`wire::serve_read`).
    pub fn entropy64(&mut self) -> Result<[u8; ENTROPY_BYTES], RngsrvError> {
        let mut out = [0u8; ENTROPY_BYTES];
        self.fill(&mut out, FILL_TIMEOUT_NS)?;
        Ok(out)
    }

    /// Một mẫu entropy [`ENTROPY32_BYTES`] (32 B) — sàn seed của `vifast-core`
    /// (`ENTROPY_MIN_SEED_BYTES`).
    pub fn entropy32(&mut self) -> Result<[u8; ENTROPY32_BYTES], RngsrvError> {
        let mut out = [0u8; ENTROPY32_BYTES];
        self.fill(&mut out, FILL_TIMEOUT_NS)?;
        Ok(out)
    }

    /// `true` ⇔ `Rng::init` đã xong (mọi đối tượng dựng bởi [`Self::new`] đều `true`).
    pub fn ready(&self) -> bool {
        self.report.queue_size != 0 && self.report.version1
    }

    /// Báo cáo **lúc init** (queue/feature/status lúc `DRIVER_OK`) — evidence tách khỏi bộ đếm
    /// sống của [`Self::stats`].
    pub const fn init_report(&self) -> RngReport {
        self.report
    }

    /// Bộ đếm của `rngdev` (request/byte/entropy/notify/timeout/error — evidence, không đọc lại
    /// thiết bị).
    pub fn stats(&self) -> RngReport {
        self.rng.report()
    }

    /// `device_status` sau `DRIVER_OK` (health: phải `0x0f`).
    pub const fn status(&self) -> u8 {
        self.status
    }

    /// `queue_enable` của queue 0 đọc lại sau init (health: phải `1`).
    pub const fn queue_enable(&self) -> u16 {
        self.queue_enable
    }

    /// Cỡ queue driver **đặt** (`rng::QUEUE_SIZE`) — tái xuất để test/TAP không chép số.
    pub const fn queue_size() -> u16 {
        QUEUE_SIZE
    }

    /// Số byte một request của `rngdev` — sàn/trần của hợp đồng driver (từ `vifast-virtio`).
    pub const fn request_range() -> (usize, usize) {
        (MIN_REQUEST_BYTES, MAX_REQUEST_BYTES)
    }

    /// `domain` của `IOSpace` khi nền tảng **có** IOMMU; `None` ⇔ `Attach` trả `NotSupported 18`
    /// (ảnh sản phẩm `rv`) ⇒ DMA đang dùng `IOVA = PA`.
    pub const fn ioas(&self) -> Option<u64> {
        self.ioas
    }

    /// Siêu dữ liệu transport (địa chỉ 4 vùng capability + `notify_off_multiplier`).
    pub const fn transport(&self) -> &Transport {
        &self.transport
    }

    /// PA gốc của arena DMA (= `iova` khi vắng IOMMU).
    pub fn arena_pa(&self) -> u64 {
        self.dma.base()
    }

    /// Tổng số truy cập MMIO bị từ chối từ lúc init (evidence: **phải 0**).
    pub const fn mmio_faults(&self) -> u32 {
        self.mmio_faults
    }

    /// Tổng số truy cập DMA bị từ chối từ lúc init (evidence: **phải 0**).
    pub const fn dma_faults(&self) -> u32 {
        self.dma_faults
    }

    /// Số lần [`SysClock`] phải dùng nhánh dự phòng (evidence: **phải 0** khi có `ClockRead`).
    pub fn clock_fallbacks(&self) -> u64 {
        self.clock.fallbacks()
    }

    /// Ảnh chụp evidence cho TAP/`KT-423f`: mọi số **đọc lại từ trạng thái driver**, không hằng.
    pub fn evidence(&self) -> RngsrvEvidence {
        let report = self.rng.report();
        RngsrvEvidence {
            device_id: report.device_id,
            version1: report.version1,
            queue_size: report.queue_size,
            status: self.status,
            queue_enable: self.queue_enable,
            requests: report.requests,
            bytes: report.bytes,
            distinct: report.distinct,
            longest_run: report.longest_run,
            entropy_ok: report.entropy_ok,
            notifies: report.notifies,
            timeouts: report.timeouts,
            errors: report.errors,
            bar_pa: report_bar_pa(self),
            bar_size: self.transport.bar_size,
            arena_pa: self.dma.base(),
            arena_va: self.dma.va(),
            ioas: self.ioas,
            mmio_faults: self.mmio_faults,
            dma_faults: self.dma_faults,
            clock_fallbacks: self.clock.fallbacks(),
        }
    }
}

/// PA gốc của BAR đã claim — tách hàm để [`Rngsrv::evidence`] không mượn đôi `self`.
fn report_bar_pa(server: &Rngsrv) -> u64 {
    server.bar_pa
}

/// Ảnh chụp số đo của một phiên [`Rngsrv`] — dùng cho dòng evidence `# rng: …` ở `KT-423f`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RngsrvEvidence {
    /// Device id đọc từ PCI config (`0x1005`/`0x1044`).
    pub device_id: u16,
    /// `VIRTIO_F_VERSION_1` đã đàm phán.
    pub version1: bool,
    /// Cỡ queue `requestq` driver đặt.
    pub queue_size: u16,
    /// `device_status` sau `DRIVER_OK` (health; phải `0x0f`).
    pub status: u8,
    /// `queue_enable` của queue 0 (health; phải `1`).
    pub queue_enable: u16,
    /// Số request **thành công**.
    pub requests: u64,
    /// Số byte entropy **đã nhận**.
    pub bytes: u64,
    /// Số giá trị byte khác nhau của mẫu **gần nhất**.
    pub distinct: u16,
    /// Run dài nhất của mẫu **gần nhất**.
    pub longest_run: usize,
    /// Mẫu gần nhất có qua `entropy_ok` không.
    pub entropy_ok: bool,
    /// Số doorbell đã ghi.
    pub notifies: u64,
    /// Số lần poll quá hạn (phải 0 ở đường thành công).
    pub timeouts: u64,
    /// Số lỗi driver (mẫu rác, `used` vô lý, thiết bị trả lời sai).
    pub errors: u64,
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

#[cfg(test)]
mod tests {
    //! Ca **thuần** (không cần fake bus) — phần lớn host test nằm ở `tests/rng.rs`.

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

    /// Ánh xạ **1:1** `RngError` → `RngsrvError`: mỗi kết luận giữ riêng (không gộp về một lỗi).
    #[test]
    fn anh_xa_loi_rng() {
        assert_eq!(from_rng(RngError::NoDevice), RngsrvError::NotFound);
        assert_eq!(from_rng(RngError::QueueSize), RngsrvError::QueueSize);
        assert_eq!(from_rng(RngError::BadLen), RngsrvError::BadLen);
        assert_eq!(from_rng(RngError::Timeout), RngsrvError::Timeout);
        assert_eq!(from_rng(RngError::Io), RngsrvError::Io);
        assert_eq!(from_rng(RngError::LowEntropy), RngsrvError::LowEntropy);
        for stage in [
            RngError::Version1,
            RngError::Features,
            RngError::FeaturesOk,
            RngError::Queues,
            RngError::QueueEnable,
            RngError::DriverOk,
        ] {
            assert_eq!(from_rng(stage), RngsrvError::Unsupported);
        }
        assert_eq!(from_rng(RngError::NotReady), RngsrvError::NotReady);
    }

    /// Mã lỗi ABI chỉ có khi lỗi đến từ invocation — lấy từ spec, không chép số.
    #[test]
    fn ma_abi_chi_khi_invocation_loi() {
        assert_eq!(RngsrvError::NotSupported.abi_code(), None);
        let abi = RngsrvError::Abi(DriverError::NotSupported);
        assert_eq!(abi.abi_code(), Some(18));
        assert_eq!(abi.name(), "Abi");
        assert_eq!(abi.detail(), "NotSupported");
    }
}
