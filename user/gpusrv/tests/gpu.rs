// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-423`** — host test của `vifast-gpusrv` (T0, `D2-05`).
//!
//! # Vì sao kiểm được **không** cần QEMU
//!
//! `GpuSrv` chạy trên hai trait `MmioBus`/`DmaPool`; ở đây cài bằng **mô hình thiết bị của
//! `KT-420g`** (`vifast_virtio_u::fake::{FakeBus, FakeDma, GpuHook, FakeLayout}`) — **không** chép
//! lại mô hình. Phần PCI (`dev::*`) chạy qua `vifast_pcidrv::Invoke` giả + ECAM 2 MiB trên bộ nhớ
//! host, nên kiểm được cả **thứ tự invocation** và **tham số** (`Retype(Frame,21)`, cờ `device`,
//! `IOSpace.Attach` = 18 ⇒ `None`).
//!
//! PPM `screendump` sống, `term.vidl`/`namesrv`, nối ảnh QEMU thuộc **`KT-423f`** — không có
//! `.ppm` trong repo nên **không** kiểm được trên host.

use std::collections::VecDeque;

use vifast_gpusrv::dev::{self, DmaMint, Layout};
use vifast_gpusrv::{check_rect, GpuError, GpuSrv, SpinClock};
use vifast_gpusrv::{
    ATTACH_CHUNK_BYTES, CMD_OFF, CTRL_HDR_BYTES, DMA_FRAME_BYTES, FB_BYTES, FB_HEIGHT, FB_OFFSET,
    FB_STRIDE, FB_WIDTH, GPU_CLASS, GPU_CLASS_VGA, MAX_ATTACH_ENTRIES, MAX_BAR_BYTES, RESOURCE_ID,
};
use vifast_pcidrv::cap::BootCaps;
use vifast_pcidrv::claim::{Claimed, BAR_FLAGS};
use vifast_pcidrv::invoke::{Invoke, GET_ADDRESS, MAP, RETYPE};
use vifast_pcidrv::scan::Bdf;
use vifast_pcidrv::{DriverError, Ecam};
use vifast_user_abi::dma::{DmaBuf, DmaError, DmaRegion};
use vifast_user_abi::mmio::MmioRegion;
use vifast_user_abi::page::Frame;
use vifast_virtio::blkdev::Clock;
use vifast_virtio::gpu::{
    MemEntry, Rect, ResourceAttachBacking, ResourceCreate2d, ResourceFlush, SetScanout,
    TransferToHost2d, VIRTIO_GPU_CMD_GET_DISPLAY_INFO, VIRTIO_GPU_CMD_RESOURCE_ATTACH_BACKING,
    VIRTIO_GPU_CMD_RESOURCE_CREATE_2D, VIRTIO_GPU_CMD_RESOURCE_DETACH_BACKING,
    VIRTIO_GPU_CMD_RESOURCE_FLUSH, VIRTIO_GPU_CMD_RESOURCE_UNREF, VIRTIO_GPU_CMD_SET_SCANOUT,
    VIRTIO_GPU_CMD_TRANSFER_TO_HOST_2D, VIRTIO_GPU_FORMAT_B8G8R8A8_UNORM,
    VIRTIO_GPU_RESP_OK_NODATA,
};
use vifast_virtio::mmio::MmioBus;
use vifast_virtio::pci::{BarKind, CapType, VirtioCap, VirtioCaps};
use vifast_virtio::pcibus::{PciReport, ScanRange};
use vifast_virtio_u::fake::{DeviceHooks, FakeBus, FakeDma, FakeLayout, GpuHook, Part};
use vifast_virtio_u::BarWindow;

/// PA gốc của "RAM" DMA giả — căn 2 MiB (khung `Retype(Frame,21)`).
const BASE_PA: u64 = 0x8000_0000;
/// Cỡ pool DMA của driver = đúng khung 2 MiB.
const DMA_BYTES: usize = DMA_FRAME_BYTES;
/// BAR index của virtio-pci modern (BAR4 64-bit).
const BAR_INDEX: u8 = 4;
/// Cỡ cửa sổ ECAM 2 MiB (bằng `dev::ECAM_BYTES`).
const ECAM_BYTES: usize = 2 << 20;
/// Giới hạn vòng poll của test — đủ cho mô hình trả lời ngay (không chờ), nhưng hữu hạn.
const SPIN_LIMIT: u64 = 50_000;

// ---------------------------------------------------------------------------------------------
// Hook thiết bị: ghi lại **byte** từng lệnh + 3 ca đặc biệt (ERR_UNSPEC/UNREF/không trả lời)
// ---------------------------------------------------------------------------------------------

/// Bọc `GpuHook` (mô hình 6 lệnh 2D của `KT-420g`) và thêm ba khả năng cần cho ca âm:
///
/// * ghi lại **byte** của mọi lệnh driver gửi (để giải mã lại `CtrlHdr`/struct — "mã hoá đúng"),
/// * `corrupt_at` — đổi `type` của lệnh thứ N thành rác ⇒ thiết bị trả `RESP_ERR_UNSPEC`,
/// * `unref_ok` — trả `RESP_OK_NODATA` cho `RESOURCE_UNREF` (QEMU thật trả đúng mã này; `GpuHook`
///   của `KT-420g` chỉ cài 6 lệnh 2D nên mặc định coi `UNREF` là lệnh lạ),
/// * `silent` — **không** trả lời (hook trả `None`) ⇒ kiểm poll có trần.
struct ScriptHook {
    inner: GpuHook,
    seen: Vec<Vec<u8>>,
    corrupt_at: Option<usize>,
    unref_ok: bool,
    silent: bool,
}

impl ScriptHook {
    fn new(inner: GpuHook) -> Self {
        Self {
            inner,
            seen: Vec::new(),
            corrupt_at: None,
            unref_ok: false,
            silent: false,
        }
    }

    fn with_mode(width: u32, height: u32) -> Self {
        Self::new(GpuHook::new().with_mode(width, height))
    }

    /// `type` của từng lệnh **theo thứ tự driver gửi**.
    fn types(&self) -> Vec<u32> {
        self.seen.iter().map(|cmd| le32(cmd, 0)).collect()
    }

    /// Byte của lệnh thứ `index`.
    fn command(&self, index: usize) -> &[u8] {
        &self.seen[index]
    }
}

impl DeviceHooks for ScriptHook {
    fn serve(&mut self, queue: u16, mem: &mut [u8], parts: &[Part]) -> Option<u32> {
        let cmd = *parts.first()?;
        let bytes = mem.get(cmd.off..cmd.off + cmd.len)?.to_vec();
        self.seen.push(bytes);
        if self.silent {
            return None;
        }
        let mut type_ = le32(self.seen.last()?, 0);
        if self.corrupt_at == Some(self.seen.len() - 1) {
            type_ = 0xDEAD_DEAD;
            mem[cmd.off..cmd.off + 4].copy_from_slice(&type_.to_le_bytes());
        }
        if self.unref_ok && type_ == VIRTIO_GPU_CMD_RESOURCE_UNREF {
            let resp = *parts.get(1)?;
            if resp.len < CTRL_HDR_BYTES {
                return None;
            }
            let at = resp.off;
            mem[at..at + 4].copy_from_slice(&VIRTIO_GPU_RESP_OK_NODATA.to_le_bytes());
            return Some(CTRL_HDR_BYTES as u32);
        }
        self.inner.serve(queue, mem, parts)
    }
}

fn le32(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

// ---------------------------------------------------------------------------------------------
// Rig: `PciReport` (đủ để `Gpu::init`) + bus/dma/pool giả
// ---------------------------------------------------------------------------------------------

const fn cap(cap_type: CapType, offset: u32, length: u32) -> VirtioCap {
    VirtioCap {
        cap_type,
        bar: BAR_INDEX,
        offset,
        length,
    }
}

/// `PciReport` trỏ vào [`FakeLayout`] — số **đọc từ mô hình** (`bar_base` = `layout.common`).
fn gpu_report(layout: FakeLayout) -> PciReport {
    PciReport {
        access: 1,
        ecam_base: 0,
        functions_seen: 1,
        bus: 0,
        dev: 6,
        func: 0,
        vendor: 0x1af4,
        device: 0x1050,
        class: GPU_CLASS,
        revision: 0,
        subclass: 0,
        prog_if: 0,
        header_type: 0,
        bar_index: BAR_INDEX,
        bar_kind: BarKind::Memory64,
        bar_size: 0x4000,
        bar_base: layout.common,
        bar_assigned: layout.common,
        bar_readback: layout.common,
        command: 0x0006,
        caps: VirtioCaps {
            common: cap(CapType::Common, 0, 0x40),
            notify: cap(CapType::Notify, 0x1000, 0x100),
            isr: cap(CapType::Isr, 0x3000, 0x10),
            device: cap(CapType::Device, 0x2000, 0x40),
            notify_off_multiplier: layout.notify_mul,
            bar: BAR_INDEX,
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

/// Bus giả với feature/queue/device config đúng của virtio-gpu (QEMU: 2 queue, 16 descriptor).
fn rig(hook: ScriptHook) -> (FakeBus<ScriptHook>, FakeLayout) {
    let layout = FakeLayout::default();
    let bus = FakeBus::with_layout(hook, layout);
    bus.set_features(1u64 << 32); // chỉ VIRTIO_F_VERSION_1
    bus.set_num_queues(2);
    bus.set_queue_size_max(16);
    // `virtio_gpu_config`: num_scanouts = 1 (QEMU `-display none`).
    let mut config = [0u8; 16];
    config[8..12].copy_from_slice(&1u32.to_le_bytes());
    bus.set_device_config(&config);
    (bus, layout)
}

fn pool(bus: &FakeBus<ScriptHook>, bytes: usize) -> FakeDma<ScriptHook> {
    bus.dma(BASE_PA, bytes)
}

/// Khởi tạo `GpuSrv` trên rig — trả `(bus, dma, clock, srv)`.
fn started(hook: ScriptHook) -> (FakeBus<ScriptHook>, FakeDma<ScriptHook>, SpinClock, GpuSrv) {
    let (mut bus, layout) = rig(hook);
    let mut dma = pool(&bus, DMA_BYTES);
    let mut clock = SpinClock::new(SPIN_LIMIT);
    let report = gpu_report(layout);
    let srv = GpuSrv::init(&mut bus, &mut dma, &mut clock, &report).expect("GpuSrv::init trên rig");
    (bus, dma, clock, srv)
}

// ---------------------------------------------------------------------------------------------
// 1. Tìm thiết bị: ids + class, BDF **không** hardcode
// ---------------------------------------------------------------------------------------------

/// Bộ nhớ ECAM 2 MiB căn 2 MiB (host) — cùng cỡ/khoảng căn mà kernel cấp (`add_boot_frame(21)`).
#[repr(align(2097152))]
struct AlignedEcam([u8; ECAM_BYTES]);

/// Dựng ECAM với các function `(dev, func, vendor, device, class24)` — `class24` ghi vào 3 byte
/// `0x09..0x0c` (`prog_if/subclass/class`), đúng cách `read32(0x08) >> 8` đọc lại.
fn ecam_with(devices: &[(u8, u8, u16, u16, u32)]) -> (Box<AlignedEcam>, Ecam) {
    let mut buffer = Box::new(AlignedEcam([0u8; ECAM_BYTES]));
    let region = MmioRegion::new(buffer.0.as_mut_ptr() as usize, ECAM_BYTES).expect("cửa sổ ECAM");
    for &(dev, func, vendor, device, class) in devices {
        let bdf = Bdf::new(0, dev, func).expect("bdf hợp lệ");
        let at = bdf.ecam_offset();
        region.write_u16(at, vendor).expect("vendor_id");
        region.write_u16(at + 2, device).expect("device_id");
        region
            .write_u8(at + 0x0b, (class >> 16) as u8)
            .expect("class");
        region
            .write_u8(at + 0x0a, (class >> 8) as u8)
            .expect("subclass");
        region.write_u8(at + 0x09, class as u8).expect("prog_if");
    }
    let ecam = Ecam::new(region).expect("ECAM 2 MiB");
    (buffer, ecam)
}

const SCAN: ScanRange = ScanRange::new(1, 32, 8);

#[test]
fn tim_thiet_bi_theo_ids_va_class_khong_hardcode_bdf() {
    // GPU **modern** ở dev 7 (không phải slot quen thuộc) — BDF phải đọc từ ECAM.
    let (_buffer, ecam) = ecam_with(&[(7, 0, 0x1af4, 0x1050, GPU_CLASS)]);
    let found = dev::find(&ecam, SCAN).expect("phải tìm ra virtio-gpu");
    assert_eq!(found.bdf, Bdf::new(0, 7, 0).expect("bdf"));
    assert_eq!(found.vendor, 0x1af4);
    assert_eq!(found.device, 0x1050);
    assert_eq!(found.class, GPU_CLASS);

    // Bản **transitional** 0x1010 cũng phải nhận (cùng driver, khác device id).
    let (_buffer, ecam) = ecam_with(&[(3, 0, 0x1af4, 0x1010, GPU_CLASS)]);
    assert_eq!(dev::find(&ecam, SCAN).expect("transitional").device, 0x1010);

    // `virtio-vga` cùng id nhưng subclass `0x00` (`0x03_0000`) — cũng là display ⇒ nhận.
    let (_buffer, ecam) = ecam_with(&[(5, 0, 0x1af4, 0x1050, GPU_CLASS_VGA)]);
    assert_eq!(
        dev::find(&ecam, SCAN)
            .expect("virtio-vga (class 03:00)")
            .class,
        GPU_CLASS_VGA
    );
}

#[test]
fn device_id_sai_hoac_class_sai_tra_not_found() {
    // (a) virtio-blk (0x1001) — đúng vendor, **sai** device id ⇒ không nhận.
    let (_buffer, ecam) = ecam_with(&[(6, 0, 0x1af4, 0x1001, 0x0001_0000)]);
    assert_eq!(dev::find(&ecam, SCAN).err(), Some(GpuError::NotFound));

    // (b) đúng id virtio-gpu nhưng **class** 02:00:00 (network) ⇒ vẫn NotFound (class là bộ lọc).
    let (_buffer, ecam) = ecam_with(&[(4, 0, 0x1af4, 0x1050, 0x0002_0000)]);
    assert_eq!(dev::find(&ecam, SCAN).err(), Some(GpuError::NotFound));

    // (c) bus rỗng ⇒ NotFound (không đoán BDF).
    let (_buffer, ecam) = ecam_with(&[]);
    assert_eq!(dev::find(&ecam, SCAN).err(), Some(GpuError::NotFound));
}

#[test]
fn find_rng_la_tin_hieu_kich_ban_cua_ca_ui() {
    // **`KT-760`**: `find_rng` là tín hiệu "máy này vẽ cây Semantic UI" — phải đọc **ids** trên
    // ECAM, nhận cả hai device id của virtio-rng, và **không** nhận nhầm thiết bị khác.
    // (a) bản modern-only `0x1044` (QEMU `disable-legacy=on`) ở dev 9.
    let (_buffer, ecam) = ecam_with(&[(9, 0, 0x1af4, 0x1044, 0x0000_0000)]);
    let found = dev::find_rng(&ecam, SCAN).expect("phải tìm ra virtio-rng 0x1044");
    assert_eq!(found.bdf, Bdf::new(0, 9, 0).expect("bdf"));
    assert_eq!(found.device, 0x1044);
    // (b) bản transitional `0x1005` cũng nhận (`0x1004` là **virtio-scsi**, không phải rng —
    //     bảng id legacy của virtio không cộng đều `0x1000 + device_id`).
    let (_buffer, ecam) = ecam_with(&[(2, 0, 0x1af4, 0x1005, 0x0000_0000)]);
    assert_eq!(dev::find_rng(&ecam, SCAN).expect("0x1005").device, 0x1005);
    // (c) ca âm riêng: virtio-scsi `0x1004` **không** được nhận là rng (bẫy id liền kề).
    let (_buffer, ecam) = ecam_with(&[(3, 0, 0x1af4, 0x1004, 0x0001_0000)]);
    assert!(
        dev::find_rng(&ecam, SCAN).is_none(),
        "0x1004 là virtio-scsi, không phải virtio-rng"
    );
    // (d) ca âm: GPU / blk / bàn phím **không** phải RNG ⇒ None (tín hiệu không nhập nhằng).
    for (device, class) in [
        (0x1050u16, GPU_CLASS),
        (0x1001, 0x0001_0000),
        (0x1052, 0x0009_0000),
    ] {
        let (_buffer, ecam) = ecam_with(&[(4, 0, 0x1af4, device, class)]);
        assert!(
            dev::find_rng(&ecam, SCAN).is_none(),
            "device 0x{device:04x} không được nhận là RNG"
        );
    }
    // (e) bus rỗng ⇒ None.
    let (_buffer, ecam) = ecam_with(&[]);
    assert!(dev::find_rng(&ecam, SCAN).is_none());
}

// ---------------------------------------------------------------------------------------------
// 2. init + display_info; 3. mode lệch ⇒ cảnh báo, vẫn chạy
// ---------------------------------------------------------------------------------------------

#[test]
fn init_va_display_info_640x480() {
    let (mut bus, mut dma, mut clock, mut srv) = started(ScriptHook::new(GpuHook::new()));
    let report = srv.report();
    assert_eq!(report.vendor, 0x1af4);
    assert_eq!(report.device, 0x1050);
    assert_eq!(report.status, 0x0f, "ACK|DRIVER|FEATURES_OK|DRIVER_OK");
    assert_eq!(report.queue_size, 16);
    assert_eq!(report.num_queues, 2, "controlq + cursorq");
    assert_eq!(
        report.driver_features,
        1u64 << 32,
        "chỉ đàm phán VERSION_1 (không VIRGL/EDID/BLOB)"
    );
    assert_eq!(report.config.num_scanouts, 1);
    // Framebuffer nằm **trong** khung DMA 2 MiB, sau trang điều khiển.
    assert_eq!(srv.fb_pa(), BASE_PA + FB_OFFSET as u64);
    assert_eq!(srv.page_off(), 0, "Gpu::init cấp trang điều khiển đầu tiên");
    assert_eq!(clock.ticks(), 0, "mô hình trả lời ngay — 0 vòng poll thừa");
    assert_eq!(bus.faults(), 0);

    let mode = srv
        .display_info(&mut bus, &mut dma, &mut clock)
        .expect("GET_DISPLAY_INFO");
    assert_eq!((mode.width, mode.height, mode.enabled), (640, 480, true));
    assert!(!srv.mode_warn(), "đúng mode FB ⇒ không cảnh báo");
    assert_eq!(srv.stats().commands, 1, "chỉ display_info đã gửi");
    assert_eq!(dma.faults(), 0);
}

#[test]
fn display_info_lech_mode_chi_canh_bao_va_van_chay() {
    let (mut bus, mut dma, mut clock, mut srv) = started(ScriptHook::with_mode(800, 600));
    let mode = srv
        .display_info(&mut bus, &mut dma, &mut clock)
        .expect("mode lạ vẫn Ok");
    assert_eq!((mode.width, mode.height), (800, 600));
    assert!(srv.mode_warn(), "lệch 640×480 ⇒ cờ cảnh báo");
    // Không dừng: vẫn tạo được resource 640×480 (PPM sống thuộc KT-423f).
    srv.create_2d(&mut bus, &mut dma, &mut clock)
        .expect("vẫn chạy tiếp sau cảnh báo mode");
}

// ---------------------------------------------------------------------------------------------
// 4. RESOURCE_CREATE_2D → RESP_OK_NODATA; 5. mã hoá đủ 6 lệnh 2D
// ---------------------------------------------------------------------------------------------

#[test]
fn create_2d_nhan_resp_ok_nodata_va_ma_hoa_dung() {
    let (mut bus, mut dma, mut clock, mut srv) = started(ScriptHook::new(GpuHook::new()));
    srv.create_2d(&mut bus, &mut dma, &mut clock)
        .expect("RESOURCE_CREATE_2D trả RESP_OK_NODATA");
    let raw = dma.with_hook(|hook| hook.command(0).to_vec());
    let create = ResourceCreate2d::parse(&raw).expect("giải mã RESOURCE_CREATE_2D");
    assert_eq!(create.hdr.type_, VIRTIO_GPU_CMD_RESOURCE_CREATE_2D);
    assert_eq!(create.resource_id, RESOURCE_ID);
    assert_eq!(
        create.format, VIRTIO_GPU_FORMAT_B8G8R8A8_UNORM,
        "RGBA (B8G8R8A8) — 1 pixel = 4 B"
    );
    assert_eq!((create.width, create.height), (FB_WIDTH, FB_HEIGHT));
    assert_eq!(create.hdr.flags, 0, "không fence");
    assert_eq!(create.hdr.ctx_id, 0, "không context 3D");
    assert_eq!(srv.stats().errors, 0);
    assert_eq!(bus.faults(), 0);
    assert_eq!(dma.faults(), 0);
}

#[test]
fn sau_lenh_2d_ma_hoa_dung_va_attach_19_manh_64k() {
    let (mut bus, mut dma, mut clock, mut srv) = started(ScriptHook::new(GpuHook::new()));
    srv.display_info(&mut bus, &mut dma, &mut clock)
        .expect("display");
    srv.create_2d(&mut bus, &mut dma, &mut clock)
        .expect("create");
    let entries = srv
        .attach_backing(&mut bus, &mut dma, &mut clock)
        .expect("attach");
    assert_eq!(entries as usize, MAX_ATTACH_ENTRIES);
    srv.set_scanout(&mut bus, &mut dma, &mut clock)
        .expect("scanout");
    let rect = Rect::full(FB_WIDTH, FB_HEIGHT);
    srv.flush(rect, &mut bus, &mut dma, &mut clock)
        .expect("flush");

    let types = dma.with_hook(|hook| hook.types());
    assert_eq!(
        types,
        vec![
            VIRTIO_GPU_CMD_GET_DISPLAY_INFO,
            VIRTIO_GPU_CMD_RESOURCE_CREATE_2D,
            VIRTIO_GPU_CMD_RESOURCE_ATTACH_BACKING,
            VIRTIO_GPU_CMD_SET_SCANOUT,
            VIRTIO_GPU_CMD_TRANSFER_TO_HOST_2D,
            VIRTIO_GPU_CMD_RESOURCE_FLUSH,
        ],
        "đúng 6 lệnh 2D theo thứ tự chuẩn"
    );

    // -- ATTACH_BACKING: 19 mảnh ≤ 64 KiB, PA liên tục, mảnh cuối 49.152 B.
    let raw = dma.with_hook(|hook| hook.command(2).to_vec());
    let attach = ResourceAttachBacking::parse(&raw).expect("attach");
    assert_eq!(attach.resource_id, RESOURCE_ID);
    assert_eq!(attach.nr_entries as usize, MAX_ATTACH_ENTRIES);
    let fb_pa = BASE_PA + FB_OFFSET as u64;
    for index in 0..MAX_ATTACH_ENTRIES {
        let at = 32 + index * 16;
        let entry = MemEntry::parse(&raw[at..]).expect("mem_entry");
        assert_eq!(entry.addr, fb_pa + (index * ATTACH_CHUNK_BYTES) as u64);
        let expected = (FB_BYTES - index * ATTACH_CHUNK_BYTES).min(ATTACH_CHUNK_BYTES);
        assert_eq!(entry.length as usize, expected);
        assert!(entry.length as usize <= ATTACH_CHUNK_BYTES);
    }
    assert_eq!(
        FB_BYTES - (MAX_ATTACH_ENTRIES - 1) * ATTACH_CHUNK_BYTES,
        49_152,
        "1.228.800 = 18 × 65.536 + 49.152"
    );

    // -- SET_SCANOUT: scanout 0 ← resource 1, nguồn là toàn bộ FB.
    let raw = dma.with_hook(|hook| hook.command(3).to_vec());
    let scanout = SetScanout::parse(&raw).expect("set_scanout");
    assert_eq!(scanout.scanout_id, 0);
    assert_eq!(scanout.resource_id, RESOURCE_ID);
    assert_eq!(scanout.r, rect);

    // -- TRANSFER_TO_HOST_2D: offset = byte_offset(rect) = 0 khi rect ở gốc.
    let raw = dma.with_hook(|hook| hook.command(4).to_vec());
    let transfer = TransferToHost2d::parse(&raw).expect("transfer");
    assert_eq!(transfer.resource_id, RESOURCE_ID);
    assert_eq!(transfer.r, rect);
    assert_eq!(transfer.offset, rect.byte_offset(FB_STRIDE));
    assert_eq!(transfer.offset, 0);

    // -- RESOURCE_FLUSH: cùng rect, cùng resource.
    let raw = dma.with_hook(|hook| hook.command(5).to_vec());
    let flush = ResourceFlush::parse(&raw).expect("flush");
    assert_eq!(flush.resource_id, RESOURCE_ID);
    assert_eq!(flush.r, rect);

    assert_eq!(srv.stats().commands, 6);
    assert_eq!(srv.stats().errors, 0);
    assert_eq!(bus.faults(), 0, "0 truy cập ngoài BAR");
    assert_eq!(dma.faults(), 0, "0 descriptor trỏ ngoài vùng DMA");
}

// ---------------------------------------------------------------------------------------------
// 6. ERR_UNSPEC cưỡng bức ⇒ lỗi đóng
// ---------------------------------------------------------------------------------------------

#[test]
fn err_unspec_cuong_buc_loi_dong() {
    let mut hook = ScriptHook::new(GpuHook::new());
    hook.corrupt_at = Some(0);
    let (mut bus, mut dma, mut clock, mut srv) = started(hook);
    let error = srv
        .create_2d(&mut bus, &mut dma, &mut clock)
        .expect_err("thiết bị trả ERR_UNSPEC ⇒ phải Err");
    assert_eq!(
        error,
        GpuError::Device("Unspec"),
        "resp_error_name(0x1200) = \"Unspec\""
    );
    assert_eq!(srv.stats().errors, 1, "driver đếm lỗi, không im lặng");
    // Fail-closed: chưa có resource ⇒ attach/flush bị chặn **trước** khi chạm thiết bị.
    assert_eq!(
        srv.attach_backing(&mut bus, &mut dma, &mut clock)
            .expect_err("attach trước create"),
        GpuError::Order("attach_truoc_create")
    );
    assert_eq!(
        srv.flush(
            Rect::full(FB_WIDTH, FB_HEIGHT),
            &mut bus,
            &mut dma,
            &mut clock
        )
        .expect_err("flush trước create"),
        GpuError::Order("flush_truoc_create")
    );
}

// ---------------------------------------------------------------------------------------------
// 7. DMA > 2 MiB / hết mảnh ⇒ NoMemory
// ---------------------------------------------------------------------------------------------

#[test]
fn dma_khong_du_2mib_hoac_het_manh_tra_no_memory() {
    // (a) Pool DMA nhỏ hơn `FB_OFFSET + FB_BYTES` ⇒ `GpuSrv::init` từ chối **trước** khi chạm
    //     thiết bị (framebuffer không thể liên tục trong một Frame 2 MiB).
    let (mut bus, layout) = rig(ScriptHook::new(GpuHook::new()));
    let mut small = pool(&bus, 1024 * 1024);
    let mut clock = SpinClock::new(SPIN_LIMIT);
    assert_eq!(
        GpuSrv::init(&mut bus, &mut small, &mut clock, &gpu_report(layout)).err(),
        Some(GpuError::NoMemory)
    );
    assert_eq!(bus.doorbells(), 0, "chưa gửi lệnh nào");

    // (b) `ram_untyped` hết mảnh: `Retype(Frame,21)` trả NotEnoughMemory 9 ⇒ NoMemory.
    let mut invoke = FakeInvoke::new(vec![Err(DriverError::NotEnoughMemory.code())]);
    assert_eq!(
        dev::dma_frame(&mut invoke, &caps(), 41).expect_err("hết mảnh"),
        GpuError::NoMemory
    );

    // (c) Cỡ khung lạ ở cửa mint (không thuộc {4 KiB, 2 MiB, 1 GiB}) ⇒ NoMemory.
    assert_eq!(GpuError::from_dma(DmaError::Size), GpuError::NoMemory);
    assert_eq!(GpuError::from_dma(DmaError::Bounds), GpuError::NoMemory);
    // Bị kernel từ chối quyền ⇒ NotSupported (fail-closed, không đoán).
    assert_eq!(
        GpuError::from_dma(DmaError::Denied(DriverError::NotSupported.code())),
        GpuError::NotSupported
    );
}

// ---------------------------------------------------------------------------------------------
// 8. flush_rect biên
// ---------------------------------------------------------------------------------------------

#[test]
fn flush_rect_bien() {
    // Hình học: kiểm **trước** khi tới thiết bị.
    assert!(check_rect(Rect::full(FB_WIDTH, FB_HEIGHT)).is_ok());
    assert!(check_rect(Rect::new(FB_WIDTH - 1, FB_HEIGHT - 1, 1, 1)).is_ok());
    assert_eq!(
        check_rect(Rect::new(FB_WIDTH, 0, 1, 1)),
        Err(GpuError::Geometry("rect_right"))
    );
    assert_eq!(
        check_rect(Rect::new(0, FB_HEIGHT, 1, 1)),
        Err(GpuError::Geometry("rect_bottom"))
    );
    assert_eq!(
        check_rect(Rect::new(0, 0, 0, 1)),
        Err(GpuError::Geometry("rect_empty"))
    );
    assert_eq!(
        check_rect(Rect::new(u32::MAX, 0, 2, 1)),
        Err(GpuError::Geometry("rect_right")),
        "tràn `x + width` phải bị bắt (không wrap)"
    );

    // Qua driver: rect sát biên vẫn gửi đúng `rect` + `offset = byte_offset`.
    let (mut bus, mut dma, mut clock, mut srv) = started(ScriptHook::new(GpuHook::new()));
    srv.create_2d(&mut bus, &mut dma, &mut clock)
        .expect("create");
    let edge = Rect::new(FB_WIDTH - 1, FB_HEIGHT - 1, 1, 1);
    srv.flush(edge, &mut bus, &mut dma, &mut clock)
        .expect("flush sát biên");
    let raw = dma.with_hook(|hook| hook.command(hook.seen.len() - 1).to_vec());
    let flush = ResourceFlush::parse(&raw).expect("flush");
    assert_eq!(flush.r, edge);
    // Rect ngoài biên **không** làm tăng số lệnh gửi thiết bị.
    let before = dma.with_hook(|hook| hook.seen.len());
    assert_eq!(
        srv.flush(Rect::new(FB_WIDTH, 0, 1, 1), &mut bus, &mut dma, &mut clock)
            .expect_err("ngoài biên"),
        GpuError::Geometry("rect_right")
    );
    assert_eq!(dma.with_hook(|hook| hook.seen.len()), before);
}

// ---------------------------------------------------------------------------------------------
// 9. Teardown: tắt scanout → detach → unref (theo đúng thứ tự)
// ---------------------------------------------------------------------------------------------

#[test]
fn destroy_gui_lui_scanout_detach_va_unref() {
    let mut hook = ScriptHook::new(GpuHook::new());
    hook.unref_ok = true; // QEMU thật trả RESP_OK_NODATA cho RESOURCE_UNREF
    let (mut bus, mut dma, mut clock, mut srv) = started(hook);
    srv.create_2d(&mut bus, &mut dma, &mut clock)
        .expect("create");
    srv.attach_backing(&mut bus, &mut dma, &mut clock)
        .expect("attach");
    srv.set_scanout(&mut bus, &mut dma, &mut clock)
        .expect("scanout");
    let teardown = srv
        .destroy(&mut bus, &mut dma, &mut clock)
        .expect("teardown");
    assert!(teardown.scanout_off && teardown.detached && teardown.unrefed);
    let types = dma.with_hook(|hook| hook.types());
    assert_eq!(
        &types[3..],
        &[
            VIRTIO_GPU_CMD_SET_SCANOUT,
            VIRTIO_GPU_CMD_RESOURCE_DETACH_BACKING,
            VIRTIO_GPU_CMD_RESOURCE_UNREF,
        ],
        "teardown đúng thứ tự spec"
    );
    // `SET_SCANOUT` teardown phải mang `resource_id = 0` (tắt scanout).
    let raw = dma.with_hook(|hook| hook.command(3).to_vec());
    let off = SetScanout::parse(&raw).expect("scanout off");
    assert_eq!(off.resource_id, 0);
    assert_eq!(off.r, Rect::full(FB_WIDTH, FB_HEIGHT));
    assert_eq!(bus.faults(), 0);
    assert_eq!(dma.faults(), 0);
}

// ---------------------------------------------------------------------------------------------
// 10. Poll có trần: thiết bị không trả lời ⇒ timeout, không treo
// ---------------------------------------------------------------------------------------------

#[test]
fn poll_co_tran_thiet_bi_khong_tra_loi_thi_timeout() {
    let mut hook = ScriptHook::new(GpuHook::new());
    hook.silent = true;
    let (mut bus, mut dma, clock, mut srv) = started(hook);
    assert_eq!(clock.spin_limit(), SPIN_LIMIT);
    // Đặt trần nhỏ để ca test kết thúc nhanh nhưng vẫn chứng minh **có** trần.
    let mut clock = SpinClock::new(16);
    assert_eq!(
        srv.create_2d(&mut bus, &mut dma, &mut clock)
            .expect_err("không có response ⇒ timeout"),
        GpuError::Device("timeout")
    );
    assert_eq!(srv.stats().timeouts, 1);
    // Mô hình thử phục vụ ở **mỗi** lần đọc `used->idx`; driver dừng đúng ở trần vòng lặp ⇒
    // số lần thử = `spin_limit + 1` (không treo, không retry vô hạn).
    assert_eq!(dma.with_hook(|hook| hook.seen.len()), 16 + 1);
}

// ---------------------------------------------------------------------------------------------
// 11. PCI/DMA: thứ tự + tham số invocation (`pcidrv::Invoke` giả)
// ---------------------------------------------------------------------------------------------

/// Invocation giả: ghi lại `(cap, method, args)` và trả **theo kịch bản**.
struct FakeInvoke {
    calls: Vec<(u64, u32, [u64; 4])>,
    answers: VecDeque<Result<(u64, u64), u64>>,
}

impl FakeInvoke {
    fn new(answers: Vec<Result<(u64, u64), u64>>) -> Self {
        Self {
            calls: Vec::new(),
            answers: answers.into(),
        }
    }

    fn methods(&self) -> Vec<u32> {
        self.calls.iter().map(|call| call.1).collect()
    }
}

impl Invoke for FakeInvoke {
    fn invoke(&mut self, cap: u64, method: u32, args: [u64; 4]) -> Result<(u64, u64), u64> {
        self.calls.push((cap, method, args));
        self.answers.pop_front().unwrap_or(Ok((0, 0)))
    }
}

/// Năm ô cap boot chuẩn (`proc_abi.rs`: `self_vspace=35 … pci_mmio=39`).
fn caps() -> BootCaps {
    BootCaps::new(35, 36, 37, 38, 39)
}

fn layout(dma_va: u64) -> Layout {
    Layout::new(0x5000_0000, 0x5020_0000, dma_va, 41, 42)
}

#[test]
fn open_ecam_claim_va_retype_dung_thu_tu_va_tham_so() {
    // ECAM: `Frame.GetAddress(38)` rồi `Frame.Map(38, self_vspace, va, device RW U)`.
    let mut buffer = Box::new(AlignedEcam([0u8; ECAM_BYTES]));
    let ecam_va = buffer.0.as_mut_ptr() as u64;
    let mut invoke = FakeInvoke::new(vec![Ok((0, 0x3000_0000)), Ok((0, 0))]);
    let ecam = dev::open_ecam(&mut invoke, &caps(), ecam_va).expect("map ECAM");
    assert_eq!(invoke.methods(), vec![GET_ADDRESS, MAP]);
    assert_eq!(invoke.calls[0].0, 38, "cap `pci_ecam`");
    assert_eq!(
        invoke.calls[1].2,
        [35, ecam_va, BAR_FLAGS, 0],
        "Map(vspace, va, R|W|U|DEVICE, 0)"
    );
    assert_eq!(ecam.region().len(), ECAM_BYTES);

    // BAR: `Retype(Frame,21)` từ `pci_mmio` → `GetAddress` → `Map(device)`.
    let mut invoke = FakeInvoke::new(vec![Ok((0, 41)), Ok((0, 0x4100_0000)), Ok((0, 0))]);
    let bdf = Bdf::new(0, 6, 0).expect("bdf");
    let claimed = dev::claim_bar(&mut invoke, &caps(), bdf, 0x5020_0000, 41).expect("claim");
    assert_eq!(claimed.pa, 0x4100_0000, "PA **kernel trả**, không hardcode");
    assert_eq!(claimed.va, 0x5020_0000);
    assert_eq!(claimed.size_bits, 21);
    assert_eq!(
        invoke.calls[0],
        (39, RETYPE, [41, 11, 21, 0]),
        "Retype(pci_mmio, Frame=11, size_bits=21, flags=0)"
    );
    assert_eq!(invoke.calls[1], (41, GET_ADDRESS, [0; 4]));
    assert_eq!(invoke.calls[2], (41, MAP, [35, 0x5020_0000, BAR_FLAGS, 0]));

    // `va` lệch căn 2 MiB ⇒ `Alignment` **trước** mọi invocation.
    let mut invoke = FakeInvoke::new(vec![]);
    assert_eq!(
        dev::claim_bar(&mut invoke, &caps(), bdf, 0x5020_1000, 41).err(),
        Some(GpuError::Alignment)
    );
    assert!(invoke.calls.is_empty());

    // DMA: `Retype(ram_untyped, Frame, 21)` — cap 36, cùng object id từ spec.
    let mut invoke = FakeInvoke::new(vec![Ok((0, 42))]);
    assert_eq!(dev::dma_frame(&mut invoke, &caps(), 42).expect("frame"), 42);
    assert_eq!(invoke.calls[0], (36, RETYPE, [42, 11, 21, 0]));
    assert_eq!(
        dev::FRAME_OBJECT,
        11,
        "id `Frame` tra từ `vifast_abi::CORE_OBJECTS` (D2-11)"
    );
}

/// Khung 2 MiB căn 2 MiB trên host — dùng cho `bind_bar`/`BarWindow`.
#[repr(align(2097152))]
struct AlignedFrame([u8; DMA_FRAME_BYTES]);

#[test]
fn bind_bar_dich_bao_cao_ve_goc_khung() {
    let mut frame = Box::new(AlignedFrame([0u8; DMA_FRAME_BYTES]));
    let region =
        MmioRegion::new(frame.0.as_mut_ptr() as usize, DMA_FRAME_BYTES).expect("vùng 2 MiB");
    let report = gpu_report(FakeLayout::default());
    // Watermark `Retype` không cho chọn offset ⇒ khung nhận được có thể **lệch** 8 KiB so với BAR.
    let bar = Claimed {
        pa: report.bar_base - 0x2000,
        va: region.base() as u64,
        frame_slot: 41,
        size_bits: 21,
    };
    let bound = dev::bind_bar(&report, &bar).expect("BAR nằm trong khung");
    assert_eq!(bound.bar_base, bar.pa, "báo cáo dịch về gốc khung đã map");
    assert_eq!(
        bound.bar_size,
        report.bar_size + 0x2000,
        "cửa sổ = delta + BAR"
    );
    assert_eq!(bound.caps.common.offset, report.caps.common.offset + 0x2000);
    assert_eq!(bound.caps.notify.offset, report.caps.notify.offset + 0x2000);
    assert_eq!(bound.caps.device.offset, report.caps.device.offset + 0x2000);
    assert_eq!(bound.caps.isr.offset, report.caps.isr.offset + 0x2000);
    // Ghi thanh ghi status (common + 0x14) qua cửa sổ ⇒ rơi đúng byte `delta + 0x14` của khung.
    let mut window = BarWindow::new(&region, bound.bar_base);
    window.write8(
        bound.bar_base + bound.caps.common.offset as u64 + 0x14,
        0x5A,
    );
    assert_eq!(frame.0[0x2014], 0x5A);
    assert_eq!(frame.0[0x14], 0, "không ghi nhầm vào gốc khung");
    assert_eq!(window.faults(), 0);

    // BAR vượt khỏi khung 2 MiB ⇒ fail-closed (không đọc rác).
    let outside = Claimed {
        pa: report.bar_base - (DMA_FRAME_BYTES as u64 - 0x1000),
        ..bar
    };
    assert_eq!(
        dev::bind_bar(&report, &outside).err(),
        Some(GpuError::Geometry("bar_ngoai_frame"))
    );
    // Khung nằm **trên** BAR ⇒ `bar_base - pa` tràn ⇒ cùng chặng lỗi.
    let above = Claimed {
        pa: report.bar_base + 0x1000,
        ..bar
    };
    assert_eq!(
        dev::bind_bar(&report, &above).err(),
        Some(GpuError::Geometry("bar_ngoai_frame"))
    );
    // `delta` không căn trang ⇒ báo cáo hỏng.
    let unaligned = Claimed {
        pa: report.bar_base - 0x800,
        ..bar
    };
    assert_eq!(
        dev::bind_bar(&report, &unaligned).err(),
        Some(GpuError::Alignment)
    );
}

/// Mint giả: token trên bộ đệm host, **đúng** hình dạng `DmaRegion::from_frame` chấp nhận.
struct HostMint {
    va: u64,
    pa: u64,
    calls: usize,
}

impl DmaMint for HostMint {
    fn mint(
        &mut self,
        vspace_cptr: u64,
        frame_cptr: u64,
        va: usize,
        bytes: usize,
    ) -> Result<(DmaRegion, u64), GpuError> {
        self.calls += 1;
        assert_eq!(vspace_cptr, 35);
        assert_eq!(frame_cptr, 42);
        assert_eq!(bytes, DMA_FRAME_BYTES, "cỡ token = khung 2 MiB");
        assert_eq!(va, self.va as usize);
        let pages = bytes / 4096;
        let frame = Frame::new(va, pages).expect("Frame host");
        let region = DmaRegion::from_frame(&frame, va).expect("token host (cfg(test))");
        Ok((region, self.pa))
    }
}

#[test]
fn reserve_va_attach_optional() {
    // `reserved.token` = 2 MiB, `iova = PA` (không IOMMU), BAR lấy từ `claim`.
    let mut mint = HostMint {
        va: 0x5040_0000,
        pa: BASE_PA,
        calls: 0,
    };
    let mut invoke = FakeInvoke::new(vec![
        Ok((0, 41)),
        Ok((0, 0x4100_0000)),
        Ok((0, 0)),
        Ok((0, 42)),
    ]);
    let reserved = dev::reserve(
        &mut invoke,
        &mut mint,
        &caps(),
        Bdf::new(0, 6, 0).expect("bdf"),
        &layout(0x5040_0000),
    )
    .expect("reserve");
    assert_eq!(mint.calls, 1);
    assert_eq!(reserved.token.len(), DMA_FRAME_BYTES);
    assert_eq!(reserved.token.iova(), BASE_PA);
    assert_eq!(reserved.dma_pa, BASE_PA);
    assert_eq!(reserved.bar.pa, 0x4100_0000);
    assert_eq!(invoke.methods(), vec![RETYPE, GET_ADDRESS, MAP, RETYPE]);

    // `IOSpace.Attach` = NotSupported 18 ⇒ `None` (đường `IOVA = PA`), **không** phải lỗi.
    let mut invoke = FakeInvoke::new(vec![Ok((0, 40)), Err(DriverError::NotSupported.code())]);
    assert_eq!(
        dev::attach_optional(&mut invoke, &caps(), Bdf::new(0, 6, 0).expect("bdf"), 40)
            .expect("NotSupported là tuỳ chọn"),
        None
    );
    // Có IOMMU ⇒ domain thật.
    let mut invoke = FakeInvoke::new(vec![Ok((0, 40)), Ok((0, 2))]);
    assert_eq!(
        dev::attach_optional(&mut invoke, &caps(), Bdf::new(0, 6, 0).expect("bdf"), 40)
            .expect("attach"),
        Some(2)
    );
    // Mã khác 18 vẫn là lỗi (fail-closed).
    let mut invoke = FakeInvoke::new(vec![
        Ok((0, 40)),
        Err(DriverError::InsufficientRights.code()),
    ]);
    assert_eq!(
        dev::attach_optional(&mut invoke, &caps(), Bdf::new(0, 6, 0).expect("bdf"), 40).err(),
        Some(GpuError::Claim(DriverError::InsufficientRights))
    );
}

#[test]
fn report_tu_choi_thiet_bi_thieu_capability_virtio() {
    // ECAM có id virtio-gpu nhưng **không** capability list ⇒ `probe_assigned` fail-closed
    // (`GpuError::Pci`), driver không nhận một PciReport rỗng.
    let (_buffer, ecam) = ecam_with(&[(6, 0, 0x1af4, 0x1050, GPU_CLASS)]);
    let error = dev::report(&ecam, Bdf::new(0, 6, 0).expect("bdf")).expect_err("thiếu caps");
    assert!(
        matches!(error, GpuError::Pci(_)),
        "lỗi phải ở chặng PCI, đo được stage: {error:?}"
    );
}

#[test]
fn hang_so_hop_dong_phan_cung() {
    // Số đo của hợp đồng mà task phải giữ đúng (in ra trong báo cáo).
    assert_eq!(FB_BYTES, 1_228_800, "640 × 480 × 4 = 1.200 KiB");
    assert_eq!(FB_STRIDE, 2560);
    assert_eq!(MAX_ATTACH_ENTRIES, 19);
    assert_eq!(ATTACH_CHUNK_BYTES, 64 * 1024);
    assert_eq!(DMA_FRAME_BYTES, 2 * 1024 * 1024, "Retype(Frame,21)");
    const { assert!(FB_OFFSET + FB_BYTES <= DMA_FRAME_BYTES) };
    assert_eq!(MAX_BAR_BYTES, DMA_FRAME_BYTES as u64, "BAR ≤ 1 Frame 2 MiB");
    assert_eq!(
        DmaBuf::new(
            DmaRegion::from_frame(&Frame::new(0x5040_0000, 512).expect("frame"), 0x5040_0000)
                .expect("region"),
            0,
            DMA_FRAME_BYTES,
            BASE_PA
        )
        .expect("token")
        .len(),
        DMA_FRAME_BYTES
    );
    // `CMD_OFF` đủ chỗ cho header + 19 mem_entry (32 + 19 × 16 = 336 B).
    const { assert!(32 + MAX_ATTACH_ENTRIES * 16 <= 0x400) };
    assert_eq!(CMD_OFF, 0x200);
}
