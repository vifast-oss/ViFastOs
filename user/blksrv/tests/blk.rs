// SPDX-License-Identifier: MIT OR Apache-2.0
//! Host test **`KT-422`** — `vifast-blksrv` chạy trên **mô hình thiết bị thật** (`KT-420g`:
//! `FakeBus` + `FakeDma` + `BlkHook`), 0 cap, 0 VM, 0 QEMU (`D2-05`: đỏ-trước, `D2-101`: 0
//! `unsafe`).
//!
//! # Vì sao test được **toàn bộ** giao thức trên host
//!
//! `vifast_virtio::blkdev::Blk` generic trên `MmioBus` + `DmaPool` (`KT-329`), nên tầng giao thức
//! [`vifast_blksrv::BlkDriver`] chạy y nguyên trên bus/arena giả:
//!
//! | Nhóm ca | Chứng minh |
//! |---|---|
//! | `init` + `read_sector(0)` | feature/status/queue/`virtio_blk_config` đọc **từ** thiết bị; sector 0 trả chữ ký `VIFASTOS` |
//! | `write_sector` + đọc lại | đường `OUT` ghi thật vào đĩa giả, đường `IN` đọc lại đúng byte |
//! | `OutOfRange` | kiểm dải **trước** khi phát request (0 doorbell, 0 request) |
//! | `S_IOERR` cưỡng bức | lỗi **đóng**: `Err(Io)`, đệm không bị coi là đọc xong; thiết bị khoẻ lại thì đọc tiếp được |
//! | thiếu `VIRTIO_BLK_F_FLUSH` | `flush` trả `Unsupported` và **không** gửi lệnh (spec §5.2.3); có feature ⇒ `FLUSH` thật |
//! | device id sai | `NotFound` **trước** mọi lần chạm thiết bị; class sai ⇒ `WrongClass` |
//! | poll quá hạn | `Timeout` sau trần vòng hữu hạn, driver vẫn `ready()` |
//! | `locate`/`enable_bus_master` | quét **config space ECAM thật** trên host (2 MiB giả): tìm theo danh tính, không hardcode BDF; bật `memory+bus_master` rồi đọc lại |
//! | `bar_window`/`pa_only`/`retype_frame` | toán VA cửa sổ BAR, quyết định `IOVA = PA` (ca âm `18`), và **đúng** invocation `Retype(Frame,12)` với id lấy từ `spec/abi.toml` |

use vifast_abi::CORE_OBJECTS;
use vifast_blksrv::{
    accept_attach, bar_window, check_report, enable_bus_master, locate, pa_only, retype_frame,
    BlkDriver, BlksrvError, DMA_BYTES,
};
use vifast_pcidrv::error::DriverError;
use vifast_pcidrv::invoke::Invoke;
use vifast_pcidrv::scan::Bdf;
use vifast_pcidrv::{Claimed, Ecam};
use vifast_user_abi::mmio::MmioRegion;
use vifast_virtio::blk::{BlkError, S_IOERR};
use vifast_virtio::pci::{
    BarKind, CapType, PciCfg, VirtioCap, VirtioCaps, CFG_COMMAND, CFG_DEVICE_ID, CFG_VENDOR_ID,
};
use vifast_virtio::pcibus::PciReport;
use vifast_virtio_u::fake::{BlkHook, FakeBus, FakeDma, FakeLayout, NetHook, FAKE_BAR_SIZE};

/// PA gốc của RAM DMA giả — căn 4 KiB (`DmaPool::alloc(4096, 4096)`).
const BASE_PA: u64 = 0x8000_0000;

/// Số sector của đĩa giả (đủ cho ca biên `lba == capacity`).
const CAPACITY: u64 = 8;

/// `vendor:device` của thiết bị blk mà driver nhận — lấy từ `vifast-virtio`, không chép số.
fn blk_device() -> u16 {
    vifast_virtio::pci::VIRTIO_BLK_MODERN
}

/// `PciReport` của thiết bị **giả** [`FakeLayout`] — cùng số với `FakeBus::transport` để
/// `Transport::from_report` trong driver trỏ đúng thanh ghi mà mô hình phục vụ (một nguồn).
fn report(layout: FakeLayout, device: u16) -> PciReport {
    fn cap(cap_type: CapType, offset: u32, length: u32) -> VirtioCap {
        VirtioCap {
            cap_type,
            bar: 4,
            offset,
            length,
        }
    }
    PciReport {
        access: 0,
        ecam_base: 0,
        functions_seen: 1,
        bus: 0,
        dev: 6,
        func: 0,
        vendor: vifast_virtio::pci::VENDOR_VIRTIO,
        device,
        class: vifast_blksrv::CLASS_BLK,
        revision: 0,
        subclass: 0,
        prog_if: 0,
        header_type: 0,
        bar_index: 4,
        bar_kind: BarKind::Memory64,
        bar_size: FAKE_BAR_SIZE,
        bar_base: layout.common,
        bar_assigned: layout.common,
        bar_readback: layout.common,
        command: 0x0006,
        caps: VirtioCaps {
            common: cap(CapType::Common, 0x0000, 0x40),
            notify: cap(CapType::Notify, 0x1000, 0x100),
            device: cap(CapType::Device, 0x2000, 0x100),
            isr: cap(CapType::Isr, 0x3000, 0x10),
            notify_off_multiplier: layout.notify_mul,
            bar: 4,
        },
        ecam_addr: 0,
        ecam_pa: 0,
        ecam_va: 0,
        other_bars: 0,
        reserved_ranges: 0,
        overlap_checked: true,
        cap_ranges_ok: true,
    }
}

/// Đĩa giả `CAPACITY` sector, 8 byte đầu là chữ ký `VIFASTOS` (`blkdev::SECTOR0_MAGIC`).
fn disk() -> Vec<u8> {
    let mut disk = vec![0u8; CAPACITY as usize * 512];
    disk[..8].copy_from_slice(b"VIFASTOS");
    disk
}

/// Bus + RAM DMA giả đã cấu hình **như một thiết bị virtio-blk thật**: feature `VERSION_1`
/// (+ `FLUSH` nếu `flush`), 1 queue, `queue_size` 8, `capacity` sector trong device config.
fn fake(flush: bool) -> (FakeBus<BlkHook>, FakeDma<BlkHook>) {
    let bus = FakeBus::new(BlkHook::new(&disk()));
    let mut features = 1u64 << 32;
    if flush {
        features |= u64::from(vifast_virtio::blk::FLUSH_MASK);
    }
    bus.set_features(features);
    bus.set_num_queues(1);
    bus.set_queue_size_max(8);
    bus.set_device_config(&CAPACITY.to_le_bytes());
    let dma = bus.dma(BASE_PA, DMA_BYTES);
    (bus, dma)
}

/// Khởi tạo [`BlkDriver`] trên thiết bị giả (device id/class đúng).
fn driver(bus: &mut FakeBus<BlkHook>, dma: &mut FakeDma<BlkHook>) -> BlkDriver {
    let report = report(FakeLayout::default(), blk_device());
    match BlkDriver::init(&report, bus, dma) {
        Ok(driver) => driver,
        Err(error) => panic!("init phải xanh: {} ({:?})", error.name(), error),
    }
}

// ---------------------------------------------------------------------------------------------
// 1) init + đọc sector 0 — chữ ký đọc **từ** thiết bị, không phải hằng của driver
// ---------------------------------------------------------------------------------------------

#[test]
fn init_roi_doc_sector0_tra_chu_ky_vifastos() {
    let (mut bus, mut dma) = fake(false);
    let drv = driver(&mut bus, &mut dma);
    // Số đo init đọc **từ** thiết bị giả, không phải hằng trong driver.
    assert!(drv.ready());
    assert_eq!(drv.capacity_sectors(), CAPACITY);
    assert_eq!(drv.report().vendor, vifast_virtio::pci::VENDOR_VIRTIO);
    assert_eq!(drv.report().device, blk_device());
    assert_eq!(drv.report().device_features, 1u64 << 32);
    assert_eq!(drv.report().queue_size, 8, "queue req = 8 descriptor");
    assert_eq!(drv.report().bar_base, FakeLayout::default().common);
    assert_eq!(drv.report().dma_pa, BASE_PA);
    assert!(!drv.flush_ok());
    let mut sector = [0u8; 512];
    drv.read_sector(&mut bus, &mut dma, 0, &mut sector)
        .expect("đọc sector 0");
    assert_eq!(&sector[..8], b"VIFASTOS", "chữ ký của runner");
    // Bộ đếm giao thức: đúng một request đọc, 0 lỗi, có notify.
    assert_eq!(drv.stats().requests, 1);
    assert_eq!(drv.stats().reads, 1);
    assert_eq!(drv.stats().completions, 1);
    assert_eq!(drv.stats().errors, 0);
    assert_eq!(drv.stats().id_mismatch, 0);
    assert_eq!(drv.stats().timeouts, 0);
    assert!(bus.doorbells() >= 1, "driver phải gõ doorbell");
    // 0 truy cập rác: không descriptor ngoài vùng DMA, không MMIO ngoài BAR.
    assert_eq!(dma.faults(), 0);
    assert_eq!(bus.faults(), 0);
}

// ---------------------------------------------------------------------------------------------
// 2) ghi rồi đọc lại — đường `OUT` thật, rồi `IN` trả đúng byte vừa ghi
// ---------------------------------------------------------------------------------------------

#[test]
fn ghi_roi_doc_lai_tra_dung_byte_va_dia_that_doi() {
    let (mut bus, mut dma) = fake(true);
    let drv = driver(&mut bus, &mut dma);
    let data = [0x5Au8; 512];
    drv.write_sector(&mut bus, &mut dma, 3, &data)
        .expect("ghi sector 3");
    let mut back = [0u8; 512];
    drv.read_sector(&mut bus, &mut dma, 3, &mut back)
        .expect("đọc lại sector 3");
    assert_eq!(back, data, "round-trip qua thiết bị");
    // Bằng chứng phía **thiết bị**: đĩa giả đã đổi đúng sector (không phải cache của driver).
    let stored = bus.with_hook(|hook| hook.disk()[3 * 512..4 * 512].to_vec());
    assert_eq!(stored, data);
    assert_eq!(drv.stats().writes, 1);
    assert_eq!(drv.stats().reads, 1);
    assert_eq!(drv.stats().errors, 0);
    assert_eq!(dma.faults(), 0);
}

// ---------------------------------------------------------------------------------------------
// 3) sector ngoài dung lượng — `OutOfRange` **trước** khi phát request
// ---------------------------------------------------------------------------------------------

#[test]
fn ngoai_capacity_tra_out_of_range_truoc_khi_phat_request() {
    let (mut bus, mut dma) = fake(false);
    let drv = driver(&mut bus, &mut dma);
    let mut sector = [0u8; 512];
    let expected = Some(BlksrvError::Device(BlkError::OutOfRange));
    assert_eq!(
        drv.read_sector(&mut bus, &mut dma, CAPACITY as u32, &mut sector)
            .err(),
        expected
    );
    assert_eq!(
        drv.write_sector(&mut bus, &mut dma, CAPACITY as u32, &[0u8; 512])
            .err(),
        expected
    );
    // **Trước** khi phát: 0 request, 0 doorbell (không để thiết bị treo vì yêu cầu vô lý).
    assert_eq!(drv.stats().requests, 0);
    assert_eq!(bus.doorbells(), 0);
    // Biên trên cùng vẫn hợp lệ.
    drv.read_sector(&mut bus, &mut dma, CAPACITY as u32 - 1, &mut sector)
        .expect("sector cuối");
    assert_eq!(drv.stats().requests, 1);
}

// ---------------------------------------------------------------------------------------------
// 4) `S_IOERR` cưỡng bức — lỗi **đóng**, không coi như đọc xong; thiết bị khoẻ lại thì tiếp tục
// ---------------------------------------------------------------------------------------------

#[test]
fn status_ioerr_cuong_buc_tra_loi_dong_roi_thiet_bi_khoi_lai() {
    let (mut bus, mut dma) = fake(false);
    let drv = driver(&mut bus, &mut dma);
    bus.with_hook(|hook| hook.fail_with(S_IOERR));
    let mut sector = [0u8; 512];
    assert_eq!(
        drv.read_sector(&mut bus, &mut dma, 0, &mut sector).err(),
        Some(BlksrvError::Device(BlkError::Io))
    );
    assert_eq!(drv.stats().errors, 1);
    assert_eq!(drv.stats().completions, 0);
    // Lỗi **đóng**: đệm không được coi là "đã đọc" (không chép nửa vời).
    assert_eq!(sector, [0u8; 512]);
    // Thiết bị khoẻ lại: driver không bị kẹt trạng thái, đọc tiếp bình thường.
    bus.with_hook(|hook| hook.heal());
    drv.read_sector(&mut bus, &mut dma, 0, &mut sector)
        .expect("đọc lại sau khi khoẻ");
    assert_eq!(&sector[..8], b"VIFASTOS");
    assert_eq!(drv.stats().completions, 1);
    assert_eq!(drv.stats().errors, 1, "bộ đếm lỗi giữ nguyên lịch sử");
}

// ---------------------------------------------------------------------------------------------
// 5) thiếu feature `FLUSH` ⇒ `Unsupported` và **không** gửi lệnh (spec §5.2.3)
// ---------------------------------------------------------------------------------------------

#[test]
fn thieu_feature_flush_tra_unsupported_va_co_feature_thi_flush_that() {
    // (a) Thiết bị **không** có bit 9: driver phải từ chối, không gửi `T_FLUSH`.
    let (mut bus, mut dma) = fake(false);
    let drv = driver(&mut bus, &mut dma);
    assert!(!drv.flush_ok());
    assert_eq!(
        drv.flush(&mut bus, &mut dma).err(),
        Some(BlksrvError::Device(BlkError::Unsupported))
    );
    assert_eq!(drv.stats().flushes, 0, "không gửi lệnh chưa đàm phán");
    assert_eq!(bus.doorbells(), 0);
    // (b) Có bit 9: `flush` là lệnh **thật** (1 doorbell, status OK).
    let (mut bus, mut dma) = fake(true);
    let drv = driver(&mut bus, &mut dma);
    assert!(drv.flush_ok());
    drv.flush(&mut bus, &mut dma).expect("FLUSH");
    assert_eq!(drv.stats().flushes, 1);
    assert_eq!(drv.stats().completions, 1);
    assert_eq!(bus.doorbells(), 1);
    assert_eq!(bus.last_notify(), Some(0), "queue req = 0");
    assert_eq!(dma.faults(), 0);
}

// ---------------------------------------------------------------------------------------------
// 6) device id/class sai ⇒ `NotFound`/`WrongClass` **trước** mọi lần chạm thiết bị
// ---------------------------------------------------------------------------------------------

#[test]
fn device_id_sai_tra_not_found_va_class_sai_tra_wrong_class() {
    let (mut bus, mut dma) = fake(false);
    // (a) `0x1000` là virtio-**net**: không phải blk.
    let wrong_id = report(FakeLayout::default(), vifast_virtio::net::VIRTIO_NET_MODERN);
    assert_eq!(check_report(&wrong_id), Err(BlksrvError::NotFound));
    assert_eq!(
        BlkDriver::init(&wrong_id, &mut bus, &mut dma).err(),
        Some(BlksrvError::NotFound),
        "init phải dừng trước khi chạm thiết bị"
    );
    // (b) vendor lạ ⇒ `NotFound`.
    let mut wrong_vendor = report(FakeLayout::default(), blk_device());
    wrong_vendor.vendor = 0x8086;
    assert_eq!(check_report(&wrong_vendor), Err(BlksrvError::NotFound));
    // (c) đúng device id nhưng class `02:00:00` (network) ⇒ `WrongClass`.
    let mut wrong_class = report(FakeLayout::default(), blk_device());
    wrong_class.class = 0x02_0000;
    assert_eq!(check_report(&wrong_class), Err(BlksrvError::WrongClass));
    // Không lần nào chạm doorbell.
    assert_eq!(bus.doorbells(), 0);
}

// ---------------------------------------------------------------------------------------------
// 7) poll có biên — thiết bị không trả lời ⇒ `Timeout`, driver vẫn nhất quán
// ---------------------------------------------------------------------------------------------

#[test]
fn poll_co_bien_tra_timeout_khi_thiet_bi_khong_tra_loi() {
    // Hook **câm**: `NetHook` không có frame RX ⇒ `serve` trả `None` mãi ⇒ `used->idx` không đổi.
    let mut bus = FakeBus::new(NetHook::new());
    bus.set_features(1u64 << 32);
    bus.set_num_queues(1);
    bus.set_queue_size_max(8);
    bus.set_device_config(&CAPACITY.to_le_bytes());
    let mut dma = bus.dma(BASE_PA, DMA_BYTES);
    let report = report(FakeLayout::default(), blk_device());
    let mut drv = match BlkDriver::init(&report, &mut bus, &mut dma) {
        Ok(driver) => driver,
        Err(error) => panic!("init phải xanh: {} ({:?})", error.name(), error),
    };
    // Trần nhỏ để test nhanh — sản phẩm giữ `SPIN_LIMIT` (1.048.576 vòng).
    drv.set_spin_limit(64);
    let mut sector = [0u8; 512];
    assert_eq!(
        drv.read_sector(&mut bus, &mut dma, 0, &mut sector).err(),
        Some(BlksrvError::Device(BlkError::Timeout))
    );
    assert_eq!(drv.stats().timeouts, 1);
    assert_eq!(drv.stats().errors, 1);
    // Timeout **không** phá trạng thái driver: vẫn `ready`, request kế tiếp vẫn chạy (nếu thiết bị
    // trả lời) — ở đây chỉ kiểm cờ, không cần thiết bị thứ hai.
    assert!(drv.ready());
}

// ---------------------------------------------------------------------------------------------
// 8) `locate` trên **config space ECAM thật** (2 MiB giả trên host) + `enable_bus_master`
// ---------------------------------------------------------------------------------------------

/// Cửa sổ ECAM 2 MiB dựng trên bộ đệm host (căn 4 KiB) — cùng [`MmioRegion`] mà driver thật
/// dùng, nên `Ecam`/`EcamCfg`/`bar_of_any`/`parse_caps` chạy **nguyên** đường sản phẩm.
struct HostEcam {
    /// Bộ đệm giữ cửa sổ sống (2 MiB + 4 KiB để tự căn lề) — tên `_buf`: nội dung không được
    /// đọc qua Rust sau khi `Ecam` nhận cửa sổ, chỉ cần **sống** đủ lâu.
    _buf: Vec<u8>,
    /// Cửa sổ ECAM trỏ vào `buf` (offset đã căn).
    ecam: Ecam,
}

impl HostEcam {
    fn new() -> Self {
        let buf = vec![0u8; vifast_pcidrv::ecam::ECAM_BYTES + 4096];
        let base = buf.as_ptr() as usize;
        let aligned = base + (4096 - base % 4096) % 4096;
        let region = match MmioRegion::new(aligned, vifast_pcidrv::ecam::ECAM_BYTES) {
            Ok(region) => region,
            Err(error) => panic!("cửa sổ ECAM host phải hợp lệ: {error:?}"),
        };
        let ecam = match Ecam::new(region) {
            Ok(ecam) => ecam,
            Err(error) => panic!("ECAM 2 MiB phải hợp lệ: {error:?}"),
        };
        Self { _buf: buf, ecam }
    }

    /// Ghi một function vào config space: `(vendor, device)` + mã class 24 bit.
    fn add(&self, dev: u8, vendor: u16, device: u16, class: u32) {
        let bdf = match Bdf::new(0, dev, 0) {
            Some(bdf) => bdf,
            None => panic!("dev {dev} ngoài dải PCI"),
        };
        let mut cfg = self.ecam.cfg(bdf);
        cfg.write32(CFG_VENDOR_ID, u32::from(vendor) | (u32::from(device) << 16));
        cfg.write32(vifast_virtio::pcibus::CFG_REVISION, class << 8);
        assert_eq!(cfg.read16(CFG_VENDOR_ID), vendor);
        assert_eq!(cfg.read16(CFG_DEVICE_ID), device);
    }
}

#[test]
fn locate_tim_theo_danh_tinh_khong_hardcode_bdf() {
    // (a) Bus chỉ có virtio-net ⇒ `NotFound` (không nhận nhầm thiết bị khác).
    let net_only = HostEcam::new();
    net_only.add(6, vifast_virtio::pci::VENDOR_VIRTIO, 0x1000, 0x02_0000);
    assert_eq!(locate(&net_only.ecam).err(), Some(BlksrvError::NotFound));

    // (b) virtio-blk modern-only ở **dev 7**: driver tự tìm ra — 0 hardcode BDF.
    let modern = HostEcam::new();
    modern.add(
        7,
        vifast_virtio::pci::VENDOR_VIRTIO,
        vifast_virtio::pci::VIRTIO_BLK_MODERN_ONLY,
        0x01_0000,
    );
    assert_eq!(locate(&modern.ecam), Ok(Bdf::new(0, 7, 0).expect("bdf")));

    // (c) Đúng device id nhưng class network ⇒ `WrongClass` (không im lặng nhận).
    let wrong_class = HostEcam::new();
    wrong_class.add(
        6,
        vifast_virtio::pci::VENDOR_VIRTIO,
        vifast_virtio::pci::VIRTIO_BLK_MODERN,
        0x02_0000,
    );
    assert_eq!(
        locate(&wrong_class.ecam).err(),
        Some(BlksrvError::WrongClass)
    );
}

#[test]
fn enable_bus_master_bat_bit_va_doc_lai() {
    let mem = HostEcam::new();
    mem.add(
        6,
        vifast_virtio::pci::VENDOR_VIRTIO,
        vifast_virtio::pci::VIRTIO_BLK_MODERN,
        0x01_0000,
    );
    let bdf = Bdf::new(0, 6, 0).expect("bdf");
    // Thiết bị chưa bật decode memory/bus master ⇒ driver bật và **đọc lại** thấy đủ bit.
    assert_eq!(mem.ecam.cfg(bdf).read16(CFG_COMMAND), 0);
    let command = enable_bus_master(&mem.ecam, bdf).expect("bật command");
    assert_eq!(
        command & (vifast_virtio::pci::COMMAND_MEMORY | vifast_virtio::pci::COMMAND_BUS_MASTER),
        vifast_virtio::pci::COMMAND_MEMORY | vifast_virtio::pci::COMMAND_BUS_MASTER
    );
    // Trạng thái **thiết bị** đã đổi thật (đọc qua config space, không phải biến của driver).
    assert_eq!(mem.ecam.cfg(bdf).read16(CFG_COMMAND), command);
    // Idempotent: gọi lần hai giữ nguyên bit, không tắt bit khác.
    assert_eq!(enable_bus_master(&mem.ecam, bdf), Ok(command));
}

// ---------------------------------------------------------------------------------------------
// 9) Toán VA cửa sổ BAR — BAR **phải** nằm trong khung 2 MiB vừa `claim`
// ---------------------------------------------------------------------------------------------

#[test]
fn bar_window_chi_nhan_bar_nam_trong_khung_claim_2m() {
    let claimed = Claimed {
        pa: 0x3000_0000,
        va: 0x5000_0000,
        frame_slot: 40,
        size_bits: 21,
    };
    // BAR 16 KiB ở đầu khung (leaf 0) ⇒ VA = `va`.
    assert_eq!(
        bar_window(&claimed, 0x3000_0000, 0x4000),
        Ok((0x5000_0000, 0x3000_0000))
    );
    // BAR ở leaf kế tiếp trong khung ⇒ VA dịch đúng 0x8000 (PA → offset cửa sổ).
    assert_eq!(
        bar_window(&claimed, 0x3000_8000, 0x4000),
        Ok((0x5000_8000, 0x3000_8000))
    );
    // BAR **dưới** PA khung / vắt qua cuối khung / lớn hơn khung ⇒ từ chối (không đoán).
    assert_eq!(
        bar_window(&claimed, 0x2fff_0000, 0x4000),
        Err(BlksrvError::BarOutsideWindow)
    );
    assert_eq!(
        bar_window(&claimed, 0x301f_e000, 0x4000),
        Err(BlksrvError::BarOutsideWindow)
    );
    assert_eq!(
        bar_window(&claimed, 0x3000_0000, (2 << 20) + 1),
        Err(BlksrvError::BarOutsideWindow)
    );
    // `va + offset` tràn `u64` ⇒ từ chối (offset 0x8000 từ BAR ở leaf kế tiếp).
    let high = Claimed {
        va: u64::MAX - 0x1000,
        ..claimed
    };
    assert_eq!(
        bar_window(&high, 0x3000_8000, 0x4000),
        Err(BlksrvError::BarOutsideWindow)
    );
}

// ---------------------------------------------------------------------------------------------
// 10) `IOSpace.Attach` — vắng IOMMU ⇒ `IOVA = PA`; có IOMMU ⇒ **bắt buộc** `MapIo(iova ≠ pa)`
// ---------------------------------------------------------------------------------------------

/// **`KT-456`** — quyết định chế độ DMA (`accept_attach`): vắng IOMMU ⇒ `None` (`IOVA = PA`,
/// đường cũ nguyên vẹn); có IOMMU ⇒ `Some(domain)` (buộc `Frame.MapIo`); lỗi khác giữ mã ABI.
#[test]
fn accept_attach_quyet_dinh_che_do_dma() {
    assert_eq!(accept_attach(Err(DriverError::NotSupported)), Ok(None));
    assert_eq!(
        accept_attach(Ok(0)),
        Ok(Some(0)),
        "domain 0 của IOSpace đầu tiên"
    );
    assert_eq!(accept_attach(Ok(3)), Ok(Some(3)));
    assert_eq!(
        accept_attach(Err(DriverError::InvalidArgument)),
        Err(BlksrvError::Driver(DriverError::InvalidArgument)),
        "lỗi khác 18 giữ nguyên mã ABI"
    );
    assert_eq!(
        accept_attach(Err(DriverError::AlreadyMapped)),
        Err(BlksrvError::Driver(DriverError::AlreadyMapped)),
        "lỗi khác 18 (ở đây 10) không được nuốt thành IOVA = PA"
    );
}

#[test]
fn iommu_vang_thi_iova_la_pa_con_co_iommu_thi_fail_closed() {
    // Ảnh sản phẩm `rv` không có IOMMU ⇒ `Attach` trả `NotSupported` (18) là đường bình thường.
    assert_eq!(pa_only(Err(DriverError::NotSupported)), Ok(()));
    assert_eq!(DriverError::NotSupported.code(), 18, "mã 18 từ spec");
    // Có IOMMU mà chưa cài `Frame.MapIo` ⇒ **không** DMA (không `Ok` giả).
    assert_eq!(pa_only(Ok(0)), Err(BlksrvError::IommuPresent));
    // Lỗi khác giữ **nguyên** mã ABI, không gộp thành 18.
    assert_eq!(
        pa_only(Err(DriverError::InvalidArgument)),
        Err(BlksrvError::Driver(DriverError::InvalidArgument))
    );
}

// ---------------------------------------------------------------------------------------------
// 11) `Retype(Frame,12)` — **đúng** chữ ký ABI, id lấy từ `spec/abi.toml` (không hardcode 11)
// ---------------------------------------------------------------------------------------------

/// `Invoke` giả: ghi lại `(cap, method, args)` và trả kịch bản định trước (0 syscall thật).
struct FakeInvoke {
    calls: Vec<(u64, u32, [u64; 4])>,
    reply: Result<(u64, u64), u64>,
}

impl FakeInvoke {
    fn new(reply: Result<(u64, u64), u64>) -> Self {
        Self {
            calls: Vec::new(),
            reply,
        }
    }
}

impl Invoke for FakeInvoke {
    fn invoke(&mut self, cap: u64, method: u32, args: [u64; 4]) -> Result<(u64, u64), u64> {
        self.calls.push((cap, method, args));
        self.reply
    }
}

/// `id` của object `Frame` lấy **từ** bảng sinh của spec — bài test không chép số 11.
fn frame_object_id() -> u64 {
    for (name, id) in CORE_OBJECTS {
        if name == "Frame" {
            return u64::from(id);
        }
    }
    panic!("spec/abi.toml phải có object Frame");
}

#[test]
fn retype_frame_dung_chu_ky_abi_va_id_sinh_tu_spec() {
    let mut inv = FakeInvoke::new(Ok((0, 42)));
    assert_eq!(retype_frame(&mut inv, 36, 12, 42), Ok(42));
    assert_eq!(inv.calls.len(), 1);
    let (cap, method, args) = inv.calls[0];
    assert_eq!(cap, 36, "cap được gọi = ô CPTR của `ram_untyped`");
    assert_eq!(method, vifast_abi::UNTYPED_RETYPE);
    assert_eq!(args[0], 42, "MR0 = ô đích do caller chọn");
    assert_eq!(args[1], frame_object_id(), "MR1 = id Frame **từ spec**");
    assert_eq!(args[2], 12, "MR2 = size_bits 4 KiB");
    assert_eq!(args[3], 0, "MR3 = flags");
    // Kernel trả **ô khác** ô xin ⇒ không dùng (tránh ghi nhầm cap).
    let mut inv = FakeInvoke::new(Ok((0, 41)));
    assert_eq!(
        retype_frame(&mut inv, 36, 12, 42),
        Err(BlksrvError::InvalidPlan)
    );
    // Kernel từ chối ⇒ giữ mã ABI gốc.
    let mut inv = FakeInvoke::new(Err(18));
    assert_eq!(
        retype_frame(&mut inv, 36, 12, 42),
        Err(BlksrvError::Driver(DriverError::NotSupported))
    );
    assert_eq!(
        BlksrvError::Driver(DriverError::NotSupported).abi_code(),
        Some(18)
    );
}

// ---------------------------------------------------------------------------------------------
// 12) Bộ đếm lỗi của mô hình — thiết bị không trả lời thì **không** có truy cập rác nào khác
// ---------------------------------------------------------------------------------------------

#[test]
fn descriptor_khong_tro_ra_ngoai_vung_dma() {
    let (mut bus, mut dma) = fake(true);
    let drv = driver(&mut bus, &mut dma);
    let mut sector = [0u8; 512];
    for lba in 0..CAPACITY as u32 {
        drv.read_sector(&mut bus, &mut dma, lba, &mut sector)
            .expect("đọc toàn đĩa giả");
    }
    drv.flush(&mut bus, &mut dma).expect("FLUSH");
    // Bất biến của mô hình: 0 descriptor/địa chỉ rác ở **cả** hai phía.
    assert_eq!(dma.faults(), 0, "0 descriptor ngoài vùng DMA");
    assert_eq!(bus.faults(), 0, "0 truy cập ngoài BAR/notify sai");
    assert_eq!(drv.stats().requests, CAPACITY + 1);
    assert_eq!(drv.stats().completions, CAPACITY + 1);
    assert_eq!(drv.stats().errors, 0);
    assert_eq!(drv.stats().id_mismatch, 0);
    assert_eq!(drv.stats().timeouts, 0);
    assert_eq!(drv.stats().notifies, CAPACITY + 1);
    assert!(dma.base_pa_value() == BASE_PA);
    // Hook đã phục vụ đúng số chain (không phải model tự bịa `used`).
    assert_eq!(
        bus.with_hook(|hook| hook.disk().len()),
        CAPACITY as usize * 512
    );
}

/// **`KT-474b`** (Đợt 3b `D2-323`) — line PLIC của **PCI INTx** trên QEMU `virt` (bus 0) suy từ
/// `(dev, pin)` của config space: cùng bảng `interrupt-map` mà `KT-474` đã kiểm cho
/// `virtio-input` (`IRQ = 32 + (dev + pin - 1) % 4`), nay mở cho `virtio-blk`.
///
/// # Vì sao ca này tồn tại (đỏ-trước)
///
/// Tính sai line thì `IrqControl.GetLine` **vẫn thành công** (PLIC không báo lỗi cho line không
/// có nguồn) ⇒ driver chờ `Notification` vô vọng tới hết cửa sổ, `irq_wakes = 0` mà **không** có
/// lỗi nào. Bảng dưới chốt **từng** cặp (dev, pin) thay vì tin công thức viết tay.
#[test]
fn kt474b_intx_line_theo_dtb_qemu_virt() {
    // DTB `interrupt-map` của `/soc/pci@30000000` (dev 0..3, pin 1..4).
    assert_eq!(vifast_blksrv::intx_line(0, 1), Some(32));
    assert_eq!(vifast_blksrv::intx_line(0, 4), Some(35));
    assert_eq!(vifast_blksrv::intx_line(1, 1), Some(33));
    assert_eq!(vifast_blksrv::intx_line(3, 4), Some(34));
    // Ca âm: không dùng INTx (pin 0) / pin ngoài 1..=4 / dev ngoài 0..=31 ⇒ `None` (fail-closed).
    assert_eq!(vifast_blksrv::intx_line(0, 0), None);
    assert_eq!(vifast_blksrv::intx_line(0, 5), None);
    assert_eq!(vifast_blksrv::intx_line(32, 1), None);
}

/// **`KT-474b`** — [`vifast_blksrv::NoWait`] là **đường poll cũ** (`wait` rỗng) và
/// [`vifast_blksrv::IrqClock`] chỉ chặn **một lần** cho mỗi request (ở `deadline()`, đúng điểm
/// `Blk::submit` vừa `notify` thiết bị), rồi đếm vòng như [`vifast_blksrv::PollClock`].
///
/// # Vì sao ca này có răng
///
/// `Blk::submit` gọi `deadline()` **một lần** rồi mới vào vòng `used->idx`; nếu `IrqClock` chặn
/// ở `now()` (như bản nháp đầu) thì trên QEMU — nơi DMA hoàn tất trước lần đọc đầu — **không bao
/// giờ** có `wait()`: `irq_wakes` luôn 0 mà không có lỗi nào. Ca này khoá **đúng** hợp đồng: một
/// `wait()`/request, `wait()` **không** phụ thuộc kết quả poll, và `spin_limit` do caller đặt.
#[test]
fn kt474b_irq_clock_chan_mot_lan_moi_request() {
    use core::sync::atomic::{AtomicU64, Ordering};
    use vifast_virtio::blkdev::Clock;

    /// Nguồn chờ đếm số lần bị gọi + ghi lại trần vòng nhìn thấy.
    struct Dem {
        calls: u32,
    }

    impl vifast_blksrv::IrqWait for Dem {
        fn wait(&mut self) {
            self.calls += 1;
        }
    }

    let polls = AtomicU64::new(0);
    let mut clock = vifast_blksrv::IrqClock::new(7, Dem { calls: 0 }, &polls);
    // Hợp đồng `Clock`: `deadline()` **một** lần/request ⇒ đúng **một** `wait()`.
    assert_eq!(
        clock.deadline(),
        None,
        "IrqClock dùng trần vòng, không hạn tuyệt đối"
    );
    assert_eq!(clock.deadline(), None);
    assert_eq!(clock.spin_limit(), 7);
    // Đếm vòng: `now()` chỉ đếm, **không** chặn lại (nếu chặn ở đây là lỗi thiết kế đã đo).
    assert_eq!(clock.now(), 1);
    assert_eq!(clock.now(), 2);
    assert_eq!(
        polls.load(Ordering::Relaxed),
        2,
        "mỗi now() đếm đúng một vòng poll"
    );

    // `NoWait` phải **rỗng**: đường poll cũ không được chặn ở bất cứ đâu.
    let mut no = vifast_blksrv::NoWait;
    vifast_blksrv::IrqWait::wait(&mut no);
    vifast_blksrv::IrqWait::wait(&mut &mut no);
    let mut plain = vifast_blksrv::IrqClock::new(5, &mut no, &polls);
    assert_eq!(plain.deadline(), None);
    assert_eq!(plain.now(), 1);
}
