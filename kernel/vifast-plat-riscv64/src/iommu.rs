// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-419d`** (`D2-269` Q4/Q5, `D2-271` mục 4, `D2-274`) — **glue IOMMU** của riscv64:
//! driver `virtio-iommu` (`0x1af4:0x1057`) + thiết bị DMA sau nó (`virtio-rng`,
//! `iommu_platform=on`) + cài [`IommuOps`] cho [`SyscallEnv::iommu`].
//!
//! # Vị trí
//!
//! Codec **thuần** (head/tail/`ATTACH`/`DETACH`/`MAP`/`UNMAP`/fault event + hình virtqueue split)
//! ở [`vifast_plat_common::iommu_wire`] — `#![forbid(unsafe_code)]`, test host. Tệp này chỉ còn
//! **MMIO/PCI** (thuộc danh sách đóng `kernel/vifast-plat-*` của `D2-17`) và **chính sách** của
//! nền tảng. Không phụ thuộc crate driver (`v2/lib/`) mới: chỉ dùng lại `pci`/`pcibus` đã có cho BAR/cap
//! (`pci.rs` sẵn có), **không** chép driver nào vào crate driver (`v2/lib/`) (R1 `KT-423i`/`KT-423f`).
//!
//! # Bất biến khoá (`D2-238` / `D2-269`) — **ĐÍNH CHÍNH `F4`** (`KT-419g`, `D2-275` §2)
//!
//! Driver **không** gọi `core_bridge::with_machine`; nó chỉ chạm MMIO + đệm `.bss` của mình nên
//! **không** tự lấy khoá `Machine` lồng. **Nhưng** trên đường syscall sản phẩm, `user.rs` gọi
//! `abi::dispatch` **trong** `with_machine` ⇒ hook `map`/`unmap`/`flush`/`attach`/`detach` chạy
//! **trong** vùng găng (ngắt tắt), không phải "ngoài vùng khoá" như tuyên bố cũ. Vì vậy
//! `D2-275` chốt **PA (b)**: tổ hợp `feature = "user"` + `feature = "iommu"` bị `compile_error!`
//! ở `plat-riscv64/src/lib.rs` (không ảnh nào hiện chạy cả hai). Poll `used` có **hạn** theo
//! `rdtime` (200 ms); hết hạn trả lỗi, **không** treo. Tách pha
//! `prepare → unlock → hook → lock → commit` ở `user.rs` là việc của vòng sau.
//!
//! # Thứ tự teardown F4 (`recon §6`) + **`KT-419g` F2**
//!
//! Core gọi `unmap(domain, iova, size_bits)` → `detach(domain, bdf)` (hook nền tảng) **trước**,
//! rồi mới xoá bảng `IoTable` và trả PA — tệp này không tự ý xoá/khôi phục bảng core. `unmap`
//! gửi `UNMAP` **đúng cỡ `2^size_bits`** (F1: Frame 2 MiB/1 GiB ⇒ một request, không hardcode
//! 4 KiB) và chờ completion; lỗi ⇒ `Err(mã ABI)` để core rollback/giữ bảng (fail-closed). Kế
//! hoạch teardown là `IoTeardownPlan` trên stack của core; hook đi qua `ArchVmOps::iommu()`.
//!
//! # Kênh `attach`/`detach` (`KT-419g` F2)
//!
//! [`IommuOps`] có đủ năm method (`map`/`unmap`/`attach`/`detach`/`flush`): core gọi [`attach`]
//! **giữa** prepare/commit của `IOSpace.Attach` (commit lỗi ⇒ [`detach`] rollback) và gọi
//! [`detach`] trong **mọi** móc teardown chạm `IOSpace` **sau** khi gỡ PTE, **trước** khi xoá
//! bảng. [`detach`] gửi `VIRTIO_IOMMU_T_DETACH` rồi **xoá** `state().attached` (fail-closed: poll
//! hết hạn ⇒ `NotSupported`, core giữ bảng IOVA). Rig `ktest-iommu` gọi thẳng [`attach`]/[`map`]/
//! [`unmap`] như trước (không qua core) — xem TAP 2/4. `flush` của virtio-iommu **không** có
//! request riêng: `MAP`/`UNMAP` được thiết bị áp dụng đồng bộ nên `flush` là **no-op có đếm**.
//!
//! # Mutant
//!
//! Móc `#[cfg(feature = "mut-iommu-no-fault")]` ([`record_fault`]) để `KT-419f`/Lead nối
//! `mut-iommu-no-fault` vào `v2/test/mutants.toml` (tệp thuộc `KT-419f`, `KT-419d` **không** sửa):
//! bật cfg ⇒ fault event **không** được ghi nhận ⇒ TAP `iommu fault` phải ĐỎ.

use core::ptr::{read_volatile, write_volatile};

use vifast_core::core_io::IommuOps;
use vifast_core::syscall::SyscallEnv;
use vifast_plat_common::iommu_wire::{
    self, push_avail, used_elem, used_idx, write_desc, FaultEvent, Req, ReqTail, VqLayout,
    DESC_F_WRITE, MAP_F_MMIO, MAP_F_READ, MAP_F_WRITE, MAX_REQ_BYTES, VIRTIO_F_ACCESS_PLATFORM,
    VIRTIO_IOMMU_PCI_DEVICE, VIRTIO_PCI_VENDOR,
};
use vifast_plat_common::pci_wire::{
    caps_fit, choose_bar, parse_caps, BarKind, PciCfg, VirtioCaps, CFG_BAR0, CFG_COMMAND,
    COMMAND_BUS_MASTER, COMMAND_MEMORY,
};
use vifast_plat_common::Platform;

use crate::pci::{Ecam, PCI_MAP_LEAF_BYTES, PCI_MMIO_WINDOW_BASE};

// ---------------------------------------------------------------------------------------------
// Bit `device_status` của VirtIO 1.2 §2.7.1 — **hằng spec**, khai cục bộ để crate arch không
// phụ thuộc crate driver (`v2/lib/`) (`KT-423f`: crate driver không còn trong kernel). Giá trị y hệt
// crate driver (`v2/lib/`) (cùng spec, không phải bản sao logic driver).
// ---------------------------------------------------------------------------------------------
const ACK: u8 = 1;
const DRIVER: u8 = 2;
const DRIVER_OK: u8 = 4;
const FEATURES_OK: u8 = 8;
/// Bit `FAILED` của `device_status` (spec §2.7.1).
const FAILED: u8 = 128;
/// `VIRTIO_F_VERSION_1` = bit 32 của `device_features` (spec §6).
const F_VERSION_1: u32 = 32;

// ---------------------------------------------------------------------------------------------
// Hằng số thiết bị (Virtio 1.0 §4.1.4.3 — common config; giống `vifast-virtio::blkdev`).
// ---------------------------------------------------------------------------------------------

const C_DEVICE_FEATURE_SELECT: u64 = 0x00;
const C_DEVICE_FEATURE: u64 = 0x04;
const C_DRIVER_FEATURE_SELECT: u64 = 0x08;
const C_DRIVER_FEATURE: u64 = 0x0c;
const C_NUM_QUEUES: u64 = 0x12;
const C_DEVICE_STATUS: u64 = 0x14;
const C_QUEUE_SELECT: u64 = 0x16;
const C_QUEUE_SIZE: u64 = 0x18;
const C_QUEUE_ENABLE: u64 = 0x1c;
const C_QUEUE_NOTIFY_OFF: u64 = 0x1e;
const C_QUEUE_DESC: u64 = 0x20;
const C_QUEUE_DRIVER: u64 = 0x28;
const C_QUEUE_DEVICE: u64 = 0x30;

/// Số hàng đợi bắt buộc của virtio-iommu: `requestq` (0) + `eventq` (1).
const IOMMU_QUEUES: u16 = 2;
/// Cỡ hàng đợi driver chọn (luỹ thừa 2, ≤ cỡ thiết bị).
const QUEUE_SIZE: u16 = 8;
/// Cỡ một trang DMA của driver.
const PAGE_BYTES: usize = 4096;
/// Request queue index.
const Q_REQUEST: u16 = 0;
/// Event queue index.
const Q_EVENT: u16 = 1;
/// Số đệm event đăng trước (QEMU bỏ fault nếu eventq không có đệm).
const EVENT_BUFFERS: usize = 4;
/// Cỡ một fault event (đệm event).
const EVENT_BYTES: usize = 24;
/// Offset đệm request trong trang request (sau hình virtqueue).
const REQ_BUF_OFF: usize = 0x200;
/// Offset đệm completion (tail) trong trang request.
const REQ_TAIL_OFF: usize = 0x280;
/// Offset các đệm event trong trang event.
const EVT_BUF_OFF: usize = 0x200;
/// Base gán BAR của virtio-iommu trong cửa sổ MMIO PCIe.
///
/// **`KT-456`** (`D2-321`) — dời khỏi **leaf 0** (`BAR_ASSIGN_BASE` của `virtio-blk`): leaf 0 là
/// khung **2 MiB** mà driver `fs_qemu` U-mode `claim` nguyên khối và map `Device RW U` vào VSpace
/// của nó, nên đặt BAR của IOMMU trong leaf 0 cho U-mode một cửa ghi thẳng vào thiết bị bảo vệ
/// DMA (đúng thứ `KT-456` đang bảo vệ) — và BAR `Blk`/`IOMMU` cùng leaf cũng làm
/// `mmu_range_conflict` phải dựa vào kích cỡ BAR đo được thay vì rời hẳn.
///
/// Leaf **1** (`BAR_ASSIGN_BASE_CONSOLE = PCI_MMIO_WINDOW_BASE + 2 MiB`) là leaf đã map identity
/// cho **mọi** ảnh có `iommu` (đoạn `map_mmio`: ảnh `net`/`vcon` map leaf 1 cho liền dải; ảnh
/// `iommu` thuần map thêm trong khối `iommu`), không có driver sản phẩm nào claim leaf này, và
/// offset `+0x1_0000` nằm ngoài BAR `virtio-console` (≤ 16 KiB ở đầu leaf). Không đụng
/// `BAR_ASSIGN_BASE*` nào của `pci.rs` (`Blk`/`Console`/`Net`/`Input`/`Gpu`/`Rng`).
const IOMMU_BAR_BASE: u64 = PCI_MMIO_WINDOW_BASE + PCI_MAP_LEAF_BYTES + 0x1_0000;
/// Base gán BAR của thiết bị DMA sau IOMMU (`virtio-rng`) — cùng leaf 0.
const RNG_BAR_BASE: u64 = PCI_MMIO_WINDOW_BASE + 0x2_0000;

/// IOVA của trang ring `virtio-rng` (ngoài dải RAM/PCI, không đụng gì khác).
pub const RNG_IOVA_RING: u64 = 0x1000_0000;
/// IOVA của trang đệm DMA `virtio-rng`.
pub const RNG_IOVA_DATA: u64 = 0x1000_1000;
/// Domain ID rig dùng (core cấp `slot_idx` = 0 cho `IOSpace` đầu tiên).
pub const RIG_DOMAIN: u32 = 0;
/// Số byte một request entropy (đệm DMA).
pub const RNG_REQUEST_BYTES: usize = 16;
/// Canary ghi vào đệm DMA trước ca âm — fault **không** được ghi đè.
pub const RNG_CANARY: u8 = 0xa5;

/// Trần poll một request: 200 ms theo timebase (10 MHz ⇒ 2.000.000 tick) — dưới `-icount` vẫn
/// tiến theo lệnh; hết hạn trả lỗi (không treo boot vô hạn).
const POLL_TICKS: u64 = 2 * 10_000 * 100;

/// `#[derive]` cho phép in evidence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IommuReport {
    /// BDF của virtio-iommu.
    pub iommu_bdf: u16,
    /// BAR (PA) của virtio-iommu.
    pub iommu_bar: u64,
    /// Device id đọc từ config space.
    pub iommu_device: u16,
    /// Feature 64-bit đọc từ thiết bị.
    pub device_features: u64,
    /// Feature driver đã ghi (VERSION_1 | MAP_UNMAP).
    pub driver_features: u64,
    /// `page_size_mask` của thiết bị (granule hỗ trợ).
    pub page_size_mask: u64,
    /// Cỡ `requestq` đọc lại.
    pub requestq_size: u16,
    /// Cỡ `eventq` đọc lại.
    pub eventq_size: u16,
    /// `num_queues` đọc từ thiết bị.
    pub num_queues: u16,
    /// Trạng thái `device_status` sau `DRIVER_OK`.
    pub status: u8,
}

/// Lỗi khởi tạo/probe — fail-closed, in được chặng.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IommuError {
    /// Không thấy thiết bị `0x1af4:0x1057` trên bus.
    NoDevice,
    /// BAR/capability không hợp lệ.
    Bar,
    /// Feature tối thiểu (`VERSION_1`/`MAP_UNMAP`) không có.
    Features,
    /// Thiết bị không giữ `FEATURES_OK` hoặc `DRIVER_OK`.
    Status,
    /// Số hàng đợi < 2 hoặc cỡ hàng đợi sai.
    Queues,
    /// Cỡ hàng đợi đọc lại khác cỡ đã ghi.
    QueueSize,
    /// Hàng đợi không enable được.
    QueueEnable,
    /// Hàng đợi nhỏ hơn dữ liệu driver cần đặt trong trang.
    RingTooBig,
    /// `page_size_mask` không có granule 4 KiB.
    Granule,
}

impl IommuError {
    /// Tên để in evidence.
    pub const fn name(self) -> &'static str {
        match self {
            IommuError::NoDevice => "nodevice",
            IommuError::Bar => "bar",
            IommuError::Features => "features",
            IommuError::Status => "status",
            IommuError::Queues => "queues",
            IommuError::QueueSize => "queuesize",
            IommuError::QueueEnable => "queueenable",
            IommuError::RingTooBig => "ringtoobig",
            IommuError::Granule => "granule",
        }
    }
}

/// Trạng thái driver + bộ đếm (một `static` — `Scratch`, cùng bất biến "một hart tuần tự" của
/// `core_bridge::MACHINE`).
pub struct IommuState {
    /// `true` ⇔ đã `DRIVER_OK` và cấu hình đủ.
    pub ready: bool,
    /// `device_status` đọc lại.
    pub status: u8,
    /// BDF virtio-iommu.
    pub iommu_bdf: u16,
    /// BDF thiết bị sau IOMMU (`virtio-rng`).
    pub rng_bdf: u16,
    /// MMIO common config (địa chỉ tuyệt đối).
    common: u64,
    /// MMIO notify config (địa chỉ tuyệt đối).
    notify: u64,
    /// Địa chỉ notify của requestq.
    requestq_notify: u64,
    /// Địa chỉ notify của eventq.
    eventq_notify: u64,
    /// PA trang request ring.
    req_pa: u64,
    /// PA trang event ring.
    evt_pa: u64,
    /// `avail->idx` đã đẩy vào requestq.
    req_avail: u16,
    /// `used->idx` đã thấy của requestq.
    req_used: u16,
    /// `used->idx` đã thấy của eventq.
    evt_used: u16,
    /// Domain đã `ATTACH`.
    pub domain: u32,
    /// `true` ⇔ đã `ATTACH` endpoint (1:1).
    pub attached: bool,
    /// Số request đã gửi.
    pub requests: u64,
    /// Số `MAP` thành công.
    pub maps: u64,
    /// Số `UNMAP` thành công.
    pub unmaps: u64,
    /// Số `flush` (no-op).
    pub flushes: u64,
    /// Số `ATTACH` thành công.
    pub attaches: u64,
    /// Số `DETACH` thành công (**`KT-419g` F2** — teardown phần cứng).
    pub detaches: u64,
    /// Số fault event đã nhận.
    pub faults: u64,
    /// Timeout poll.
    pub timeouts: u64,
    /// Lượt hook `map`/`unmap` lỗi.
    pub errors: u64,
    /// Fault event gần nhất.
    pub last_fault: Option<FaultEvent>,
    /// `virtio-rng`: `common`/`notify`/`device` config + cỡ queue (0 = chưa init).
    rng_common: u64,
    rng_notify: u64,
    rng_notify_off: u64,
    rng_queue_size: u16,
    /// `used->idx` đã thấy của rng.
    rng_used: u16,
    /// Số request rng đã hoàn tất.
    pub rng_completions: u64,
    /// Chẩn đoán rng: `(used->idx, id, len)` của lượt `rng_fill` gần nhất.
    pub rng_last: (u16, u32, u32),
}

impl IommuState {
    /// Trạng thái rỗng — `const` để nằm trong `.bss`.
    pub const NEW: Self = Self {
        ready: false,
        status: 0,
        iommu_bdf: 0xffff,
        rng_bdf: 0xffff,
        common: 0,
        notify: 0,
        requestq_notify: 0,
        eventq_notify: 0,
        req_pa: 0,
        evt_pa: 0,
        req_avail: 0,
        req_used: 0,
        evt_used: 0,
        domain: 0,
        attached: false,
        requests: 0,
        maps: 0,
        unmaps: 0,
        flushes: 0,
        attaches: 0,
        detaches: 0,
        faults: 0,
        timeouts: 0,
        errors: 0,
        last_fault: None,
        rng_common: 0,
        rng_notify: 0,
        rng_notify_off: 0,
        rng_queue_size: 0,
        rng_used: 0,
        rng_completions: 0,
        rng_last: (0, 0, 0),
    };
}

use crate::static_slot::Scratch;

/// Trang DMA **căn 4 KiB** — bắt buộc: địa chỉ ghi vào descriptor/BAR phải căn theo granule,
/// `Scratch<[u8; 4096]>` trần chỉ có align 1.
#[repr(align(4096))]
pub struct DmaPage(pub [u8; PAGE_BYTES]);

impl DmaPage {
    /// Trang 0 — `const` cho `.bss`.
    pub const fn zero() -> Self {
        Self([0u8; PAGE_BYTES])
    }
}

static STATE: Scratch<IommuState> = Scratch::new(IommuState::NEW);
static REQ_PAGE: Scratch<DmaPage> = Scratch::new(DmaPage::zero());
static EVT_PAGE: Scratch<DmaPage> = Scratch::new(DmaPage::zero());
static RNG_RING_PAGE: Scratch<DmaPage> = Scratch::new(DmaPage::zero());
static RNG_DATA_PAGE: Scratch<DmaPage> = Scratch::new(DmaPage::zero());
static BACKEND: Scratch<Backend> = Scratch::new(Backend);

fn state() -> &'static mut IommuState {
    STATE.borrow_mut()
}

fn req_page() -> &'static mut [u8; PAGE_BYTES] {
    &mut REQ_PAGE.borrow_mut().0
}

fn evt_page() -> &'static mut [u8; PAGE_BYTES] {
    &mut EVT_PAGE.borrow_mut().0
}

fn rng_ring() -> &'static mut [u8; PAGE_BYTES] {
    &mut RNG_RING_PAGE.borrow_mut().0
}

fn rng_data() -> &'static mut [u8; PAGE_BYTES] {
    &mut RNG_DATA_PAGE.borrow_mut().0
}

/// PA của một trang `.bss` kernel — ảnh identity map nên `VA == PA`.
fn page_pa(page: &[u8; PAGE_BYTES]) -> u64 {
    page.as_ptr() as u64
}

// ---------------------------------------------------------------------------------------------
// MMIO an toàn-hoá một chỗ (D2-17: `unsafe` chỉ trong `kernel/vifast-plat-*`).
// ---------------------------------------------------------------------------------------------

#[inline]
fn mmio_read8(addr: u64) -> u8 {
    // SAFETY: `addr` nằm trong BAR virtio đã gán/map Device RW (walk trong TAP).
    unsafe { read_volatile(addr as *const u8) }
}

#[inline]
fn mmio_read16(addr: u64) -> u16 {
    // SAFETY: như `mmio_read8`; căn 2.
    unsafe { read_volatile(addr as *const u16) }
}

#[inline]
fn mmio_read32(addr: u64) -> u32 {
    // SAFETY: như `mmio_read8`; căn 4.
    unsafe { read_volatile(addr as *const u32) }
}

#[inline]
fn mmio_read64(addr: u64) -> u64 {
    // SAFETY: như `mmio_read8`; căn 8.
    unsafe { read_volatile(addr as *const u64) }
}

#[inline]
fn mmio_write8(addr: u64, value: u8) {
    // SAFETY: như `mmio_read8`; thanh ghi thiết bị đã map.
    unsafe { write_volatile(addr as *mut u8, value) };
}

#[inline]
fn mmio_write16(addr: u64, value: u16) {
    // SAFETY: như `mmio_write8`; căn 2.
    unsafe { write_volatile(addr as *mut u16, value) };
}

#[inline]
fn mmio_write32(addr: u64, value: u32) {
    // SAFETY: như `mmio_write8`; căn 4.
    unsafe { write_volatile(addr as *mut u32, value) };
}

#[inline]
fn mmio_write64(addr: u64, value: u64) {
    // SAFETY: như `mmio_write8`; căn 8.
    unsafe { write_volatile(addr as *mut u64, value) };
}

/// Hàng rào thứ tự trước khi báo thiết bị / sau khi đọc `used` (Virtio 1.0 §2.7.13).
#[inline]
fn fence() {
    // SAFETY: `fence` chỉ là hàng rào thứ tự bộ nhớ, không truy cập địa chỉ nào.
    unsafe { core::arch::asm!("fence rw, rw", options(nostack, preserves_flags)) };
}

fn now_ticks() -> u64 {
    crate::Riscv64Virt.now_ticks()
}

// ---------------------------------------------------------------------------------------------
// Probe PCI (ECAM sẵn có của `pci.rs`) — chỉ tìm thiết bị virtio theo `(vendor, device)`.
// ---------------------------------------------------------------------------------------------

/// Quét bus 0..`SCAN_DEVICES`, function 0..8 tìm `(vendor, device)`; trả `Ecam` của function đầu.
fn find_device(vendor: u16, device: u16) -> Option<Ecam> {
    let mut bus = 0u8;
    // QEMU `virt`: ECAM 2 MiB map bus 0..1; quét bus 0 là đủ cho ảnh này.
    let _ = &mut bus;
    let mut dev = 0u8;
    while dev < 32 {
        let mut func = 0u8;
        while func < 8 {
            let cfg = Ecam { bus: 0, dev, func };
            if cfg.read16(0) == vendor && cfg.read16(2) == device {
                return Some(cfg);
            }
            func += 1;
        }
        dev += 1;
    }
    None
}

/// Gán BAR `index` = `assigned` rồi đọc lại (so địa chỉ, che 4 bit thuộc tính — PCI §6.2.5.1).
fn assign_bar(cfg: &mut Ecam, index: u8, kind: BarKind, assigned: u64) -> bool {
    let off = CFG_BAR0 + index * 4;
    cfg.write32(off, assigned as u32);
    if kind == BarKind::Memory64 {
        cfg.write32(off + 4, (assigned >> 32) as u32);
    }
    let readback = ((cfg.read32(off) as u64) & !0xfu64)
        | if kind == BarKind::Memory64 {
            (cfg.read32(off + 4) as u64) << 32
        } else {
            0
        };
    readback == assigned
}

/// Bật decode memory + bus master rồi đọc lại (virtio cần cả hai).
fn enable_command(cfg: &mut Ecam) -> bool {
    let command = cfg.read16(CFG_COMMAND) | COMMAND_MEMORY | COMMAND_BUS_MASTER;
    cfg.write16(CFG_COMMAND, command);
    cfg.read16(CFG_COMMAND) & (COMMAND_MEMORY | COMMAND_BUS_MASTER)
        == COMMAND_MEMORY | COMMAND_BUS_MASTER
}

/// `true` ⇔ `[assign, assign+size)` nằm gọn trong leaf 0 **hoặc** leaf 1 của cửa sổ đã map.
/// Vì sao hai leaf (`KT-456b`): IOMMU ở leaf 1 (xa leaf 0 của `fs_qemu`), rng ở leaf 0 —
/// bản đầu chỉ-nhận-leaf-1 làm `ktest-iommu` đỏ (`0c0764f0`). Ngoài hai leaf ⇒ `false`.
/// Biên bằng `checked_add`: cộng tràn không được "wrap" thành `true`.
const fn bar_in_mapped_leaf(assign: u64, size: u64) -> bool {
    bar_in_window_leaf(assign, size, PCI_MMIO_WINDOW_BASE)
}

/// **`KT-682`** — cùng phép kiểm nhưng theo **cửa sổ runtime** truyền vào
/// (MMIO64 từ DTB ở đường thật; hằng `PCI_MMIO_WINDOW_BASE` ở test host cũ).
const fn bar_in_window_leaf(assign: u64, size: u64, window_base: u64) -> bool {
    let rel = match assign.checked_sub(window_base) {
        Some(rel) => rel,
        None => return false,
    };
    if rel / PCI_MAP_LEAF_BYTES >= 2 {
        return false;
    }
    let offset = rel % PCI_MAP_LEAF_BYTES;
    match offset.checked_add(size) {
        Some(end) => end <= PCI_MAP_LEAF_BYTES,
        None => false,
    }
}

/// **`KT-682` P0-1** — `true` ⇔ BAR nằm gọn trong leaf 0/1 của **cửa sổ theo
/// loại BAR** (MMIO64 cho `Memory64`, MMIO32 cho `Memory32`); I/O ⇒ `false`.
fn bar_in_mapped_window_rt(kind: BarKind, assign: u64, size: u64) -> bool {
    let (win_base, win_bytes) = match kind {
        BarKind::Memory64 => (
            crate::pci::pci_mmio64_window_base(),
            crate::pci::pci_mmio64_window_bytes(),
        ),
        BarKind::Memory32 => (
            crate::platcfg::pci_mmio_base(),
            crate::platcfg::pci_mmio_bytes(),
        ),
        BarKind::Io => return false,
    };
    if win_base == 0 || win_bytes == 0 {
        return false;
    }
    bar_in_window_leaf(assign, size, win_base)
        && crate::iommu_bar::bar_fits_window(assign, size, win_base, win_bytes)
}

/// Probe + gán BAR + đọc capability của một thiết bị virtio; `Err(IommuError::Bar)` fail-closed.
///
/// **`KT-682` P0-1** — base chọn **theo loại BAR đã đo** (`pick_base`): 64→MMIO64
/// runtime, 32→MMIO32 runtime, `Io` ⇒ `Err(Bar)` **trước khi ghi**; `assigned+size`
/// phải trọn cửa sổ đã chọn bằng `checked_add` — không cắt cụt im lặng.
fn probe_virtio(
    cfg: &mut Ecam,
    pick_base: fn(BarKind) -> Option<u64>,
) -> Result<(u64, VirtioCaps), IommuError> {
    let (index, kind, size) = choose_bar(cfg).ok_or(IommuError::Bar)?;
    if kind == BarKind::Io {
        return Err(IommuError::Bar);
    }
    if size < 0x1000 {
        return Err(IommuError::Bar);
    }
    let caps = parse_caps(cfg).map_err(|_| IommuError::Bar)?;
    if !caps_fit(&caps, size) {
        return Err(IommuError::Bar);
    }
    let assign = pick_base(kind).ok_or(IommuError::Bar)?;
    // **`KT-456b`/`KT-682`** — BAR phải nằm gọn trong leaf 0/1 đã map **và** trọn
    // trong cửa sổ theo loại BAR; ngoài ⇒ fail-closed `Bar` (không ghi BAR).
    if !bar_in_mapped_window_rt(kind, assign, size) {
        return Err(IommuError::Bar);
    }
    if !assign_bar(cfg, index, kind, assign) || !enable_command(cfg) {
        return Err(IommuError::Bar);
    }
    Ok((assign, caps))
}

/// `true` ⇔ `(bus, dev, func)` đọc được vendor id khác `0xffff` (ECAM mapped).
pub(crate) fn ecam_ready() -> bool {
    Ecam {
        bus: 0,
        dev: 0,
        func: 0,
    }
    .read16(0)
        != 0xffff
}

// ---------------------------------------------------------------------------------------------
// Khởi tạo virtio-iommu
// ---------------------------------------------------------------------------------------------

fn read_features(common: u64) -> u64 {
    mmio_write32(common + C_DEVICE_FEATURE_SELECT, 0);
    let low = u64::from(mmio_read32(common + C_DEVICE_FEATURE));
    mmio_write32(common + C_DEVICE_FEATURE_SELECT, 1);
    let high = u64::from(mmio_read32(common + C_DEVICE_FEATURE));
    (high << 32) | low
}

fn write_features(common: u64, wanted: u64) {
    mmio_write32(common + C_DRIVER_FEATURE_SELECT, 0);
    mmio_write32(common + C_DRIVER_FEATURE, (wanted & 0xffff_ffff) as u32);
    mmio_write32(common + C_DRIVER_FEATURE_SELECT, 1);
    mmio_write32(common + C_DRIVER_FEATURE, (wanted >> 32) as u32);
    mmio_write32(common + C_DRIVER_FEATURE_SELECT, 0);
}

fn read_driver_features(common: u64) -> u64 {
    mmio_write32(common + C_DRIVER_FEATURE_SELECT, 0);
    let low = u64::from(mmio_read32(common + C_DRIVER_FEATURE));
    mmio_write32(common + C_DRIVER_FEATURE_SELECT, 1);
    let high = u64::from(mmio_read32(common + C_DRIVER_FEATURE));
    (high << 32) | low
}

/// Đặt một hàng đợi: chọn, ghi cỡ + ba địa chỉ (PA), enable, đọc lại. Trả `notify_off`.
fn setup_queue(common: u64, index: u16, size: u16, base_pa: u64) -> Result<(u16, u16), IommuError> {
    let layout = VqLayout::new(size).ok_or(IommuError::Queues)?;
    if !layout.fits(PAGE_BYTES) {
        return Err(IommuError::RingTooBig);
    }
    mmio_write16(common + C_QUEUE_SELECT, index);
    let max = mmio_read16(common + C_QUEUE_SIZE);
    if max < size || !max.is_power_of_two() {
        return Err(IommuError::Queues);
    }
    mmio_write16(common + C_QUEUE_SIZE, size);
    if mmio_read16(common + C_QUEUE_SIZE) != size {
        return Err(IommuError::QueueSize);
    }
    mmio_write64(common + C_QUEUE_DESC, base_pa + layout.desc_off as u64);
    mmio_write64(common + C_QUEUE_DRIVER, base_pa + layout.avail_off as u64);
    mmio_write64(common + C_QUEUE_DEVICE, base_pa + layout.used_off as u64);
    fence();
    mmio_write16(common + C_QUEUE_ENABLE, 1);
    if mmio_read16(common + C_QUEUE_ENABLE) != 1 {
        return Err(IommuError::QueueEnable);
    }
    Ok((size, mmio_read16(common + C_QUEUE_NOTIFY_OFF)))
}

/// Khởi tạo driver IOMMU: reset → feature → queue → DRIVER_OK; đọc lại `page_size_mask`.
pub fn init() -> Result<IommuReport, IommuError> {
    let st = state();
    if st.ready {
        return Err(IommuError::Status);
    }
    // ECAM phải đã map (mmu::init trước) — fail-closed, không đọc bừa.
    if !ecam_ready() {
        return Err(IommuError::NoDevice);
    }
    let mut cfg =
        find_device(VIRTIO_PCI_VENDOR, VIRTIO_IOMMU_PCI_DEVICE).ok_or(IommuError::NoDevice)?;
    let bdf = u16::from(cfg.bus) << 8 | u16::from(cfg.dev) << 3 | u16::from(cfg.func);
    let (bar, caps) = probe_virtio(&mut cfg, crate::iommu_bar::iommu_bar_base_rt)?;
    let common = bar + u64::from(caps.common.offset);
    let notify = bar + u64::from(caps.notify.offset);
    let device_cfg = bar + u64::from(caps.device.offset);

    // ---- reset + đàm phán feature (§2.4.2)
    mmio_write8(common + C_DEVICE_STATUS, 0);
    if mmio_read8(common + C_DEVICE_STATUS) != 0 {
        return Err(IommuError::Status);
    }
    mmio_write8(common + C_DEVICE_STATUS, ACK);
    mmio_write8(common + C_DEVICE_STATUS, ACK | DRIVER);
    let features = read_features(common);
    // Feature tối thiểu: VERSION_1 (bit 32) + `VIRTIO_IOMMU_F_MAP_UNMAP` (bit 2 — mọi IOMMU phải
    // có nếu muốn map/unmap). Feature khác **không** đàm phán (fail-closed: không dùng thứ chưa
    // bật).
    let wanted = (1u64 << F_VERSION_1) | (1u64 << 2);
    if features & wanted != wanted {
        return Err(IommuError::Features);
    }
    write_features(common, wanted);
    if read_driver_features(common) != wanted {
        return Err(IommuError::Features);
    }
    mmio_write8(common + C_DEVICE_STATUS, ACK | DRIVER | FEATURES_OK);
    if mmio_read8(common + C_DEVICE_STATUS) & FEATURES_OK == 0 {
        return Err(IommuError::Features);
    }
    let num_queues = mmio_read16(common + C_NUM_QUEUES);
    if num_queues < IOMMU_QUEUES {
        return Err(IommuError::Queues);
    }
    if read_features(common) & wanted != wanted {
        return Err(IommuError::Features);
    }

    // ---- hai hàng đợi trong hai trang `.bss` (identity map ⇒ PA == VA)
    let req_pa = page_pa(req_page());
    let evt_pa = page_pa(evt_page());
    let (requestq_size, req_notify_off) = setup_queue(common, Q_REQUEST, QUEUE_SIZE, req_pa)?;
    let (eventq_size, evt_notify_off) = setup_queue(common, Q_EVENT, QUEUE_SIZE, evt_pa)?;
    let notify_mul = u64::from(caps.notify_off_multiplier);
    let requestq_notify = notify + u64::from(req_notify_off) * notify_mul;
    let eventq_notify = notify + u64::from(evt_notify_off) * notify_mul;

    // ---- đăng trước đệm event (thiếu đệm ⇒ QEMU bỏ fault)
    {
        let page = evt_page();
        let layout = VqLayout::new(eventq_size).ok_or(IommuError::Queues)?;
        let mut i = 0usize;
        while i < EVENT_BUFFERS {
            let addr = evt_pa + (EVT_BUF_OFF + i * EVENT_BYTES) as u64;
            if !write_desc(
                page,
                &layout,
                i as u16,
                addr,
                EVENT_BYTES as u32,
                DESC_F_WRITE,
                0,
            ) {
                return Err(IommuError::RingTooBig);
            }
            if !push_avail(page, &layout, i as u16) {
                return Err(IommuError::RingTooBig);
            }
            i += 1;
        }
    }

    // ---- DRIVER_OK (§2.4.2 bước 7)
    mmio_write8(
        common + C_DEVICE_STATUS,
        ACK | DRIVER | FEATURES_OK | DRIVER_OK,
    );
    let status = mmio_read8(common + C_DEVICE_STATUS);
    if status & (FEATURES_OK | DRIVER_OK) != FEATURES_OK | DRIVER_OK || status & FAILED != 0 {
        return Err(IommuError::Status);
    }

    // ---- config thiết bị: `page_size_mask` phải có 4 KiB; input/domain range để log.
    let page_size_mask = mmio_read64(device_cfg);
    if page_size_mask & 0x1000 == 0 {
        return Err(IommuError::Granule);
    }

    st.ready = true;
    st.status = status;
    st.iommu_bdf = bdf;
    st.common = common;
    st.notify = notify;
    st.requestq_notify = requestq_notify;
    st.eventq_notify = eventq_notify;
    st.req_pa = req_pa;
    st.evt_pa = evt_pa;
    st.req_avail = 0;
    st.req_used = 0;
    st.evt_used = 0;
    Ok(IommuReport {
        iommu_bdf: bdf,
        iommu_bar: bar,
        iommu_device: cfg.read16(2),
        device_features: features,
        driver_features: wanted,
        page_size_mask,
        requestq_size,
        eventq_size,
        num_queues,
        status,
    })
}

// ---------------------------------------------------------------------------------------------
// Request queue: một request một lượt, chờ completion có hạn.
// ---------------------------------------------------------------------------------------------

/// Gửi một request và chờ tail; `Err(mã ABI)` khi chưa init/hết hạn/thiết bị từ chối.
fn submit(req: Req) -> Result<ReqTail, u64> {
    let st = state();
    if !st.ready {
        return Err(iommu_wire::ABI_NOT_SUPPORTED);
    }
    let notify_addr = st.requestq_notify;
    let base_pa = st.req_pa;
    let mut encoded = [0u8; MAX_REQ_BYTES];
    let n = req
        .encode(&mut encoded)
        .map_err(|_| iommu_wire::ABI_NOT_SUPPORTED)?;

    // Đệm request/tail nằm trong chính trang ring (PA identity) — thiết bị DMA đọc được.
    let req_addr = base_pa + REQ_BUF_OFF as u64;
    let tail_addr = base_pa + REQ_TAIL_OFF as u64;
    {
        let page = req_page();
        page[REQ_BUF_OFF..REQ_BUF_OFF + n].copy_from_slice(&encoded[..n]);
        page[REQ_TAIL_OFF..REQ_TAIL_OFF + 4].copy_from_slice(&[0u8; 4]);
    }
    let layout = VqLayout::new(QUEUE_SIZE).ok_or(iommu_wire::ABI_NOT_SUPPORTED)?;
    {
        let page = req_page();
        // desc 0 = device-readable (head + payload); desc 1 = device-writable (tail).
        // desc 0 phải mang `NEXT` trỏ desc 1 (chuỗi out → in); thiếu `NEXT` thì thiết bị chỉ thấy
        // vùng out và báo "bad head/tail size".
        if !write_desc(
            page,
            &layout,
            0,
            req_addr,
            (n - iommu_wire::TAIL_BYTES) as u32,
            iommu_wire::DESC_F_NEXT,
            1,
        ) {
            return Err(iommu_wire::ABI_NOT_SUPPORTED);
        }
        if !write_desc(
            page,
            &layout,
            1,
            tail_addr,
            iommu_wire::TAIL_BYTES as u32,
            DESC_F_WRITE,
            0,
        ) {
            return Err(iommu_wire::ABI_NOT_SUPPORTED);
        }
        if !push_avail(page, &layout, 0) {
            return Err(iommu_wire::ABI_NOT_SUPPORTED);
        }
        st.req_avail = st.req_avail.wrapping_add(1);
    }
    fence();
    mmio_write16(notify_addr, Q_REQUEST);
    st.requests = st.requests.wrapping_add(1);

    // Poll `used->idx` tới hạn (thời gian ảo `rdtime`).
    let deadline = now_ticks().wrapping_add(POLL_TICKS);
    let wanted = st.req_used.wrapping_add(1);
    loop {
        let page = req_page();
        if used_idx(page, &layout) == wanted {
            let (id, _len) = used_elem(page, &layout, wanted.wrapping_sub(1)).unwrap_or((0, 0));
            let _ = id;
            fence();
            break;
        }
        if now_ticks().wrapping_sub(deadline) < u64::MAX / 2 {
            st.timeouts = st.timeouts.wrapping_add(1);
            return Err(iommu_wire::ABI_NOT_SUPPORTED);
        }
    }
    let tail = {
        let page = req_page();
        let mut raw = [0u8; 4];
        raw.copy_from_slice(&page[REQ_TAIL_OFF..REQ_TAIL_OFF + 4]);
        ReqTail::parse(&raw).map_err(|_| iommu_wire::ABI_NOT_SUPPORTED)?
    };
    st.req_used = wanted;
    Ok(tail)
}

/// `ATTACH(domain, bdf)` — 1:1, chỉ một endpoint cho `KT-419d`.
pub fn attach(domain: u32, bdf: u16) -> Result<(), u64> {
    {
        let st = state();
        if !st.ready {
            return Err(iommu_wire::ABI_NOT_SUPPORTED);
        }
        if st.attached {
            // 1:1 (`D2-274` Q3): `Attach` lần hai ⇒ `Busy` (14) ở core; glue từ chối cứng.
            return Err(u64::from(vifast_core::KError::Busy.id()));
        }
    }
    let req = Req::Attach {
        domain,
        endpoint: u32::from(bdf),
        flags: 0,
    };
    let tail = submit(req)?;
    if !tail.ok() {
        return Err(tail.abi_code());
    }
    let st = state();
    st.domain = domain;
    st.attached = true;
    st.attaches = st.attaches.wrapping_add(1);
    Ok(())
}

/// `DETACH(domain, bdf)` — gỡ endpoint khỏi address space (**`KT-419g` F2**).
///
/// Gửi `VIRTIO_IOMMU_T_DETACH` rồi **xoá** `state().attached` (chỉ sau khi thiết bị xác nhận
/// `OK`): thiếu bước này, `Attach` kế tiếp bị glue từ chối `Busy 14` dù core đã trả slot, và PTE
/// cũ của domain vẫn sống trong address space (domain cấp lại thừa hưởng mapping chủ trước).
/// Fail-closed: chưa `ATTACH`/domain lạ ⇒ `NotSupported`, poll hết hạn ⇒ `NotSupported` (không
/// xoá `attached`, để core giữ bảng IOVA — PA không bị trả khi DMA còn hiệu lực).
pub fn detach(domain: u32, bdf: u16) -> Result<(), u64> {
    {
        let st = state();
        if !st.ready {
            return Err(iommu_wire::ABI_NOT_SUPPORTED);
        }
        if !st.attached || st.domain != domain {
            return Err(iommu_wire::ABI_NOT_SUPPORTED);
        }
    }
    let req = Req::Detach {
        domain,
        endpoint: u32::from(bdf),
    };
    let tail = match submit(req) {
        Ok(tail) => tail,
        Err(code) => {
            let st = state();
            st.errors = st.errors.wrapping_add(1);
            return Err(code);
        }
    };
    if !tail.ok() {
        let st = state();
        st.errors = st.errors.wrapping_add(1);
        return Err(tail.abi_code());
    }
    let st = state();
    st.attached = false;
    st.detaches = st.detaches.wrapping_add(1);
    Ok(())
}

/// Gửi `MAP [iova, iova + 2^size_bits)` → `pa`; `flags` thô của `Frame.MapIo`.
pub fn map(domain: u32, iova: u64, pa: u64, size_bits: u8, flags: u8) -> Result<(), u64> {
    let st = state();
    if !st.ready {
        return Err(iommu_wire::ABI_NOT_SUPPORTED);
    }
    if domain != st.domain || !st.attached {
        return Err(iommu_wire::ABI_NOT_SUPPORTED);
    }
    if size_bits > 30 {
        return Err(iommu_wire::ABI_NOT_SUPPORTED);
    }
    let bytes = 1u64 << size_bits;
    let mut vflags = 0u32;
    if flags & (1 << 0) != 0 {
        vflags |= MAP_F_READ;
    }
    if flags & (1 << 1) != 0 {
        vflags |= MAP_F_WRITE;
    }
    if flags & (1 << 4) != 0 {
        vflags |= MAP_F_MMIO;
    }
    if vflags == 0 {
        // Không quyền nào ⇒ fail-closed (core đã kiểm; glue không đoán).
        return Err(iommu_wire::ABI_NOT_SUPPORTED);
    }
    let req = Req::Map {
        domain,
        virt_start: iova,
        virt_end: iova + bytes - 1,
        phys_start: pa,
        flags: vflags,
    };
    let tail = match submit(req) {
        Ok(tail) => tail,
        Err(code) => {
            let st = state();
            st.errors = st.errors.wrapping_add(1);
            return Err(code);
        }
    };
    if !tail.ok() {
        let st = state();
        st.errors = st.errors.wrapping_add(1);
        return Err(tail.abi_code());
    }
    let st = state();
    st.maps = st.maps.wrapping_add(1);
    Ok(())
}

/// Gửi `UNMAP [iova, iova + 2^size_bits)`.
pub fn unmap(domain: u32, iova: u64, size_bits: u8) -> Result<(), u64> {
    let st = state();
    if !st.ready {
        return Err(iommu_wire::ABI_NOT_SUPPORTED);
    }
    if domain != st.domain || !st.attached {
        return Err(iommu_wire::ABI_NOT_SUPPORTED);
    }
    if size_bits > 30 {
        return Err(iommu_wire::ABI_NOT_SUPPORTED);
    }
    let bytes = 1u64 << size_bits;
    let req = Req::Unmap {
        domain,
        virt_start: iova,
        virt_end: iova + bytes - 1,
    };
    let tail = match submit(req) {
        Ok(tail) => tail,
        Err(code) => {
            let st = state();
            st.errors = st.errors.wrapping_add(1);
            return Err(code);
        }
    };
    if !tail.ok() {
        let st = state();
        st.errors = st.errors.wrapping_add(1);
        return Err(tail.abi_code());
    }
    let st = state();
    st.unmaps = st.unmaps.wrapping_add(1);
    Ok(())
}

/// virtio-iommu **không** có request xả IOTLB riêng: `MAP`/`UNMAP` được áp dụng đồng bộ vào
/// address space của endpoint (QEMU `virtio_iommu_notify_map/unmap`). `flush` ⇒ no-op **có đếm**;
/// chỉ fail-closed khi driver chưa sẵn sàng.
pub fn flush(domain: u32) -> Result<(), u64> {
    let st = state();
    if !st.ready {
        return Err(iommu_wire::ABI_NOT_SUPPORTED);
    }
    if domain != st.domain || !st.attached {
        return Err(iommu_wire::ABI_NOT_SUPPORTED);
    }
    st.flushes = st.flushes.wrapping_add(1);
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Event queue: đọc fault (REPORT_FAULT) — chỉ ghi nhận, KHÔNG gọi `with_machine`.
// ---------------------------------------------------------------------------------------------

fn record_fault(event: FaultEvent) {
    #[cfg(feature = "mut-iommu-no-fault")]
    {
        // **Móc đột biến** (`KT-419f` nối `mut-iommu-no-fault`): không ghi nhận fault ⇒ TAP
        // `iommu fault` phải ĐỎ. Không dùng ở ảnh thường (feature không bật).
        let _ = event;
        return;
    }
    #[cfg(not(feature = "mut-iommu-no-fault"))]
    {
        let st = state();
        st.faults = st.faults.wrapping_add(1);
        st.last_fault = Some(event);
    }
}

/// Rút **mọi** fault event đang có trong eventq (không chờ); trả số event đã rút.
pub fn poll_faults() -> usize {
    let st = state();
    if !st.ready {
        return 0;
    }
    let layout = match VqLayout::new(QUEUE_SIZE) {
        Some(layout) => layout,
        None => return 0,
    };
    let mut drained = 0usize;
    loop {
        let current = {
            let page = evt_page();
            used_idx(page, &layout)
        };
        if current == st.evt_used {
            break;
        }
        let used = st.evt_used;
        let (id, len) = {
            let page = evt_page();
            used_elem(page, &layout, used).unwrap_or((u32::MAX, 0))
        };
        if id == u32::MAX || len as usize != EVENT_BYTES {
            // Hình used hỏng — bỏ qua một mục để không kẹt vòng.
            st.evt_used = st.evt_used.wrapping_add(1);
            continue;
        }
        let mut raw = [0u8; EVENT_BYTES];
        {
            let page = evt_page();
            let at = EVT_BUF_OFF + (id as usize) * EVENT_BYTES;
            if at + EVENT_BYTES > PAGE_BYTES {
                st.evt_used = st.evt_used.wrapping_add(1);
                continue;
            }
            raw.copy_from_slice(&page[at..at + EVENT_BYTES]);
        }
        if let Ok(event) = FaultEvent::decode(&raw) {
            record_fault(event);
            drained += 1;
        }
        // Đăng lại đúng đệm để event sau còn chỗ (QEMU bỏ fault nếu eventq rỗng đệm).
        {
            let page = evt_page();
            let addr = st.evt_pa + (EVT_BUF_OFF + (id as usize) * EVENT_BYTES) as u64;
            let _ = write_desc(
                page,
                &layout,
                id as u16,
                addr,
                EVENT_BYTES as u32,
                DESC_F_WRITE,
                0,
            );
            let _ = push_avail(page, &layout, id as u16);
        }
        fence();
        mmio_write16(st.eventq_notify, Q_EVENT);
        st.evt_used = st.evt_used.wrapping_add(1);
    }
    drained
}

/// BDF của `virtio-rng` (thiết bị DMA sau IOMMU) — quét ECAM, **không** gán BAR.
pub fn find_rng_bdf() -> Option<u16> {
    let cfg = find_device(VIRTIO_PCI_VENDOR, 0x1004)
        .or_else(|| find_device(VIRTIO_PCI_VENDOR, 0x1044))?;
    Some(u16::from(cfg.bus) << 8 | u16::from(cfg.dev) << 3 | u16::from(cfg.func))
}

/// Ảnh chụp fault gần nhất (TAP in).
pub fn last_fault() -> Option<FaultEvent> {
    state().last_fault
}

/// Số fault event đã nhận (TAP in).
pub fn fault_count() -> u64 {
    state().faults
}

/// Số timeout poll (TAP in).
pub fn timeout_count() -> u64 {
    state().timeouts
}

/// Số request đã gửi cho virtio-iommu.
pub fn request_count() -> u64 {
    state().requests
}

/// Số `MAP` thành công.
pub fn map_count() -> u64 {
    state().maps
}

/// Số `UNMAP` thành công.
pub fn unmap_count() -> u64 {
    state().unmaps
}

/// Số `flush` (no-op có đếm).
pub fn flush_count() -> u64 {
    state().flushes
}

/// Số lượt hook lỗi.
pub fn error_count() -> u64 {
    state().errors
}

/// Số request rng đã hoàn tất.
pub fn rng_completions() -> u64 {
    state().rng_completions
}

/// Chẩn đoán rng: `(used->idx, id, len)` của lượt `rng_fill` gần nhất.
pub fn rng_last() -> (u16, u32, u32) {
    state().rng_last
}

// ---------------------------------------------------------------------------------------------
// `IommuOps` — cửa `SyscallEnv::iommu()` cho `invoke_io` (map/unmap/flush).
// ---------------------------------------------------------------------------------------------

/// Backend **rỗng** — toàn bộ trạng thái ở [`STATE`]; đây chỉ là vật mang trait cho `&mut dyn`.
pub struct Backend;

impl IommuOps for Backend {
    fn map(
        &mut self,
        domain: u32,
        iova: u64,
        pa: u64,
        size_bits: u8,
        flags: u8,
    ) -> Result<(), u64> {
        map(domain, iova, pa, size_bits, flags)
    }

    /// **`KT-419g` F1** — `size_bits` **do core truyền** (`IoMapping.size_bits`), không hardcode
    /// `12`: Frame 2 MiB/1 GiB ⇒ **một** request `UNMAP` đúng cỡ (trước bản vá chỉ gỡ 4 KiB ⇒
    /// 511/512 PTE còn sống trong khi core đã mở cổng thu hồi PA).
    fn unmap(&mut self, domain: u32, iova: u64, size_bits: u8) -> Result<(), u64> {
        unmap(domain, iova, size_bits)
    }

    /// **`KT-419g` F2** — gửi `ATTACH` trước commit `IOSpace.Attach` (core gọi giữa prepare và
    /// commit; commit lỗi ⇒ core gọi `detach` rollback).
    fn attach(&mut self, domain: u32, bdf: u16) -> Result<(), u64> {
        attach(domain, bdf)
    }

    /// **`KT-419g` F2** — gửi `DETACH` trong teardown, **sau** `unmap` và **trước** khi core xoá
    /// bảng/trả PA; xoá `state().attached` để slot/domain cấp lại không thừa hưởng mapping.
    fn detach(&mut self, domain: u32, bdf: u16) -> Result<(), u64> {
        detach(domain, bdf)
    }

    fn flush(&mut self, domain: u32, _iova: u64, _len: u64) -> Result<(), u64> {
        flush(domain)
    }
}

/// `&'static mut dyn IommuOps` cho `SyscallEnv::iommu()` — bất biến "một hart tuần tự" của
/// [`Scratch`] (cùng `core_bridge::MACHINE`).
pub fn backend() -> &'static mut dyn IommuOps {
    BACKEND.borrow_mut()
}

/// Môi trường syscall tối thiểu bọc [`backend()`] — rig ảnh `ktest-iommu` dùng để `dispatch` bốn
/// chữ ký của `KT-419b` trên **đường có thiết bị** (mọi hook trả `Ok` thay vì `NotSupported` 18).
/// Năm method bắt buộc còn lại là hook khác (in user/địa chỉ/đồng hồ) — rig không dùng nên trả
/// giá trị trung tính, **không** giả lập thành công của đường khác.
pub struct IommuEnv;

impl SyscallEnv for IommuEnv {
    fn put_str(&mut self, _ptr: u64, len: u64) -> Result<u64, u64> {
        Ok(len)
    }

    fn resolve_addr(&mut self, _va: u64) -> Result<(u32, u32), u64> {
        Err(u64::from(vifast_core::KError::NotMapped.id()))
    }

    fn now_ns(&mut self) -> u64 {
        crate::Riscv64Virt.now_ns()
    }

    fn features(&mut self) -> u64 {
        0
    }

    fn num_harts(&mut self) -> u64 {
        1
    }

    fn iommu(&mut self) -> Option<&mut dyn IommuOps> {
        Some(backend())
    }
}

// ---------------------------------------------------------------------------------------------
// Thiết bị DMA sau IOMMU: virtio-rng (`iommu_platform=on`) — đàm phán `ACCESS_PLATFORM`, mọi địa
// chỉ trong descriptor là **IOVA** đã map qua virtio-iommu.
// ---------------------------------------------------------------------------------------------

/// Lỗi driver rng — fail-closed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RngError {
    /// Không thấy `0x1af4:0x1004`/`0x1044`.
    NoDevice,
    /// BAR/capability/command sai.
    Bar,
    /// Thiếu `VERSION_1` hoặc `ACCESS_PLATFORM` (thiết bị không ở sau IOMMU như dòng QEMU).
    Features,
    /// Không giữ `FEATURES_OK`/`DRIVER_OK`.
    Status,
    /// Cỡ hàng đợi sai/không enable.
    Queue,
    /// Poll `used` hết hạn (thiết bị bị IOMMU chặn/không phản hồi).
    Timeout,
    /// `used` không khớp (id/len).
    Io,
}

impl RngError {
    /// Tên để in evidence.
    pub const fn name(self) -> &'static str {
        match self {
            RngError::NoDevice => "nodevice",
            RngError::Bar => "bar",
            RngError::Features => "features",
            RngError::Status => "status",
            RngError::Queue => "queue",
            RngError::Timeout => "timeout",
            RngError::Io => "io",
        }
    }
}

/// Probe + init `virtio-rng` với hàng đợi/đệm ở **IOVA** đã map; trả BDF.
///
/// `iova_ring`/`iova_data` phải đã được [`map`] vào `domain` (rig làm trước). Trả `Err` fail-closed
/// — không panic, không treo.
pub fn rng_init(iova_ring: u64, iova_data: u64, domain: u32) -> Result<u16, RngError> {
    if !state().ready || !state().attached || state().domain != domain {
        return Err(RngError::NoDevice);
    }
    if !ecam_ready() {
        return Err(RngError::NoDevice);
    }
    let mut cfg = find_device(VIRTIO_PCI_VENDOR, 0x1004)
        .or_else(|| find_device(VIRTIO_PCI_VENDOR, 0x1044))
        .ok_or(RngError::NoDevice)?;
    let bdf = u16::from(cfg.bus) << 8 | u16::from(cfg.dev) << 3 | u16::from(cfg.func);
    let (bar, caps) =
        probe_virtio(&mut cfg, crate::iommu_bar::rng_bar_base_rt).map_err(|_| RngError::Bar)?;
    let common = bar + u64::from(caps.common.offset);
    let notify = bar + u64::from(caps.notify.offset);
    let _device_cfg = bar + u64::from(caps.device.offset);

    mmio_write8(common + C_DEVICE_STATUS, 0);
    if mmio_read8(common + C_DEVICE_STATUS) != 0 {
        return Err(RngError::Status);
    }
    mmio_write8(common + C_DEVICE_STATUS, ACK);
    mmio_write8(common + C_DEVICE_STATUS, ACK | DRIVER);
    let features = read_features(common);
    let wanted = (1u64 << F_VERSION_1) | (1u64 << VIRTIO_F_ACCESS_PLATFORM);
    if features & wanted != wanted {
        return Err(RngError::Features);
    }
    write_features(common, wanted);
    if read_driver_features(common) != wanted {
        return Err(RngError::Features);
    }
    mmio_write8(common + C_DEVICE_STATUS, ACK | DRIVER | FEATURES_OK);
    if mmio_read8(common + C_DEVICE_STATUS) & FEATURES_OK == 0 {
        return Err(RngError::Features);
    }
    if mmio_read16(common + C_NUM_QUEUES) < 1 {
        return Err(RngError::Queue);
    }
    // Hàng đợi 0 nằm trong `RNG_RING_PAGE` — mọi địa chỉ ghi vào thiết bị là **IOVA**.
    let layout = VqLayout::new(QUEUE_SIZE).ok_or(RngError::Queue)?;
    if !layout.fits(PAGE_BYTES) {
        return Err(RngError::Queue);
    }
    mmio_write16(common + C_QUEUE_SELECT, Q_REQUEST);
    let max = mmio_read16(common + C_QUEUE_SIZE);
    if max < QUEUE_SIZE || !max.is_power_of_two() {
        return Err(RngError::Queue);
    }
    mmio_write16(common + C_QUEUE_SIZE, QUEUE_SIZE);
    if mmio_read16(common + C_QUEUE_SIZE) != QUEUE_SIZE {
        return Err(RngError::Queue);
    }
    mmio_write64(common + C_QUEUE_DESC, iova_ring + layout.desc_off as u64);
    mmio_write64(common + C_QUEUE_DRIVER, iova_ring + layout.avail_off as u64);
    mmio_write64(common + C_QUEUE_DEVICE, iova_ring + layout.used_off as u64);
    fence();
    mmio_write16(common + C_QUEUE_ENABLE, 1);
    if mmio_read16(common + C_QUEUE_ENABLE) != 1 {
        return Err(RngError::Queue);
    }
    let notify_off = u64::from(mmio_read16(common + C_QUEUE_NOTIFY_OFF));
    let notify_addr = notify + notify_off * u64::from(caps.notify_off_multiplier);
    mmio_write8(
        common + C_DEVICE_STATUS,
        ACK | DRIVER | FEATURES_OK | DRIVER_OK,
    );
    let status = mmio_read8(common + C_DEVICE_STATUS);
    if status & (FEATURES_OK | DRIVER_OK) != FEATURES_OK | DRIVER_OK {
        return Err(RngError::Status);
    }
    // Đệm DMA phải nằm trong trang đã map; zero + canary do rig lo trước ca dương.
    {
        let page = rng_ring();
        page[..PAGE_BYTES].fill(0);
    }
    let st = state();
    st.rng_bdf = bdf;
    st.rng_common = common;
    st.rng_notify = notify_addr;
    st.rng_notify_off = notify_off;
    st.rng_queue_size = QUEUE_SIZE;
    st.rng_used = 0;
    let _ = iova_data;
    Ok(bdf)
}

/// Một request entropy qua IOMMU: descriptor 0 = device-writable (16 B) tại `iova_data`.
///
/// Trả `used.len` (số byte thật) khi xong; `Err(Timeout)` khi thiết bị không hoàn tất (đường ca
/// âm: DMA bị IOMMU chặn).
pub fn rng_fill() -> Result<usize, RngError> {
    let st = state();
    if !st.ready || st.rng_queue_size == 0 {
        return Err(RngError::Queue);
    }
    let layout = VqLayout::new(QUEUE_SIZE).ok_or(RngError::Queue)?;
    {
        let page = rng_ring();
        if !write_desc(
            page,
            &layout,
            0,
            RNG_IOVA_DATA,
            RNG_REQUEST_BYTES as u32,
            DESC_F_WRITE,
            0,
        ) {
            return Err(RngError::Queue);
        }
        if !push_avail(page, &layout, 0) {
            return Err(RngError::Queue);
        }
    }
    fence();
    mmio_write16(st.rng_notify, Q_REQUEST);
    let deadline = now_ticks().wrapping_add(POLL_TICKS);
    let wanted = st.rng_used.wrapping_add(1);
    loop {
        let current = {
            let page = rng_ring();
            used_idx(page, &layout)
        };
        if current == wanted {
            break;
        }
        if now_ticks().wrapping_sub(deadline) < u64::MAX / 2 {
            st.timeouts = st.timeouts.wrapping_add(1);
            return Err(RngError::Timeout);
        }
    }
    fence();
    let (id, len) = {
        let page = rng_ring();
        used_elem(page, &layout, st.rng_used).ok_or(RngError::Io)?
    };
    st.rng_last = (used_idx(rng_ring(), &layout), id, len);
    if id != 0 || len as usize > RNG_REQUEST_BYTES {
        return Err(RngError::Io);
    }
    st.rng_used = wanted;
    st.rng_completions = st.rng_completions.wrapping_add(1);
    Ok(len as usize)
}

/// PA của đệm DMA (map vào IOVA bằng [`map`]).
pub fn rng_data_pa() -> u64 {
    page_pa(rng_data())
}

/// Đệm DMA dạng slice an toàn (rig ghi canary/đọc byte thiết bị ghi) — `&'static mut` theo bất
/// biến "một hart tuần tự" của [`Scratch`].
pub fn rng_data_slice() -> &'static mut [u8] {
    &mut rng_data()[..]
}

/// PA của trang ring rng.
pub fn rng_ring_pa() -> u64 {
    page_pa(rng_ring())
}

#[cfg(test)]
mod tests {
    //! Glue là MMIO/PCI — chạy **không** được trên host (không có ECAM). Codec + hình virtqueue
    //! đã test host ở `vifast_plat_common::iommu_wire`; ở đây chỉ chốt các hằng/logic thuần.

    use super::*;

    #[test]
    fn queue_layouts_fit_pages() {
        let layout = VqLayout::new(QUEUE_SIZE).unwrap();
        assert!(layout.fits(PAGE_BYTES));
        assert!(REQ_BUF_OFF + MAX_REQ_BYTES <= PAGE_BYTES);
        assert!(REQ_TAIL_OFF + 4 <= PAGE_BYTES);
        assert!(EVT_BUF_OFF + EVENT_BUFFERS * EVENT_BYTES <= PAGE_BYTES);
    }

    #[test]
    fn io_va_ranges_do_not_collide() {
        assert!(RNG_IOVA_RING + 0x1000 <= RNG_IOVA_DATA);
        assert_eq!(RNG_IOVA_RING & 0xfff, 0);
        assert_eq!(RNG_IOVA_DATA & 0xfff, 0);
        // **`KT-456`** — BAR IOMMU **rời** leaf 0 (`virtio-blk`) và nằm trong leaf 1 đã map.
        assert_ne!(IOMMU_BAR_BASE, RNG_BAR_BASE);
        assert_ne!(IOMMU_BAR_BASE, crate::pci::BAR_ASSIGN_BASE);
        assert!(IOMMU_BAR_BASE >= PCI_MMIO_WINDOW_BASE + crate::pci::PCI_MAP_LEAF_BYTES);
        assert!(
            IOMMU_BAR_BASE + 0x10000 <= PCI_MMIO_WINDOW_BASE + 2 * crate::pci::PCI_MAP_LEAF_BYTES
        );
        // Bất biến BAR `Blk`: leaf 0 — IOMMU **không** được rơi vào đó.
        assert!(IOMMU_BAR_BASE - PCI_MMIO_WINDOW_BASE >= crate::pci::PCI_MAP_LEAF_BYTES);
        assert!(RNG_BAR_BASE - PCI_MMIO_WINDOW_BASE < 2 << 20);
    }

    /// **`KT-456b`** (`D2-323`) — ca host cho cửa sổ leaf của `probe_virtio`: leaf 0 **hoặc**
    /// leaf 1 của `PCI_MMIO_WINDOW_BASE`, không vượt biên 2 MiB của chính leaf đó.
    ///
    /// Ca đầu là **ca đỏ-trước** của lỗi ở `0c0764f0`: `rng_init` gán BAR `virtio-rng` ở leaf 0
    /// (`RNG_BAR_BASE = 0x4002_0000`), bản `probe_virtio` chỉ-nhận-leaf-1 trả `Err(Bar)` **trước
    /// mọi MMIO** ⇒ `ktest-iommu` đỏ (`len=0 wrote=0 canary_intact=0`).
    #[test]
    fn bar_in_mapped_leaf_cases() {
        // 0x4002_0000 / 0x4000 → true: BAR `virtio-rng` (leaf 0) — ca đỏ-trước của lỗi này.
        assert!(bar_in_mapped_leaf(0x4002_0000, 0x4000));
        assert_eq!(RNG_BAR_BASE, 0x4002_0000);
        // 0x4021_0000 / 0x4000 → true: BAR `virtio-iommu` (leaf 1).
        assert!(bar_in_mapped_leaf(0x4021_0000, 0x4000));
        assert_eq!(IOMMU_BAR_BASE, 0x4021_0000);
        // 0x4000_0000 / 0x1000 → true: đầu cửa sổ (leaf 0).
        assert!(bar_in_mapped_leaf(0x4000_0000, 0x1000));
        // 0x403f_f000 / 0x2000 → false: vượt **biên** leaf 1 (kết thúc 0x4040_1000).
        assert!(!bar_in_mapped_leaf(0x403f_f000, 0x2000));
        // 0x4040_0000 / 0x1000 → false: leaf 2 — ngoài cửa sổ đã map.
        assert!(!bar_in_mapped_leaf(0x4040_0000, 0x1000));
        // 0x3fff_f000 / 0x1000 → false: trước cửa sổ.
        assert!(!bar_in_mapped_leaf(0x3fff_f000, 0x1000));
    }

    #[test]
    fn error_names_are_stable() {
        assert_eq!(IommuError::NoDevice.name(), "nodevice");
        assert_eq!(IommuError::Granule.name(), "granule");
        assert_eq!(RngError::Timeout.name(), "timeout");
        assert_eq!(vifast_plat_common::iommu_wire::T_ATTACH, 0x01);
        assert_eq!(vifast_plat_common::iommu_wire::S_OK, 0);
        assert_eq!(VIRTIO_IOMMU_PCI_DEVICE, 0x1057);
    }
}
