// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-421`** host test — driver `virtio-net` U-mode trên **một** mô hình thiết bị virtio-pci
//! dùng chung (`vifast_virtio_u::fake`, `KT-420g`): 0 cap, 0 VM, 0 QEMU (`D2-05`: đỏ trước).
//!
//! # Vì sao kiểm được **toàn bộ** logic trên host
//!
//! `vifast_virtio::netdev::Net` generic trên ba trait — `MmioBus`, `DmaPool`, `Clock` — nên thay
//! thiết bị thật bằng `FakeBus`/`FakeDma` là kiểm được **đúng** chuỗi mà ảnh sản phẩm chạy:
//! `reset → ACK/DRIVER → feature (VERSION_1 + MAC) → FEATURES_OK → 2 queue RX/TX → DRIVER_OK →
//! arm rx → notify → poll used`.
//!
//! | Nhóm | Ca |
//! |---|---|
//! | Tìm thiết bị / capability (`find_net`/`read_window`) | `tim_thiet_bi_theo_ids`, `thiet_bi_khong_phai_virtio_net`, `class_sai`, `thieu_capability` |
//! | Dương (init/gửi/nhận) | `init_hai_queue_va_mac`, `gui_frame_hook_thay_frame`, `nhan_frame_duoc_bom` |
//! | Âm (hợp đồng thiết bị) | `queue_size_sai`, `thieu_version1`, `thieu_feature_mac`, `frame_qua_dai` |
//! | Âm (DMA/MMIO/timeout) | `dma_lech_can`, `mmio_ngoai_bar_ghi_fault`, `hook_khong_tra_timeout_co_tran` |
//! | BRIDGE (BAR/IOSpace) | `bar_region_cat_dung_cua_so`, `attach_18_la_duong_pa` |
//!
//! `unwrap`/`expect` **được phép trong test** (ràng buộc "0 `unwrap`" chỉ áp mã sản phẩm).

use vifast_netsrv as netsrv;

use vifast_netsrv::dev::{
    accept_attach, bar_region, find_net, init, read_window, recv_wait, send, NetsrvError,
    ARENA_BYTES, MAX_BAR_BYTES,
};
use vifast_pcidrv::cap::BootCaps;
use vifast_pcidrv::claim::Claimed;
use vifast_pcidrv::invoke::Invoke;
use vifast_pcidrv::scan::Bdf;
use vifast_virtio::blkdev::Transport;
use vifast_virtio::net::{
    F_MAC, F_VERSION_1, MAX_FRAME_BYTES, QUEUE_SIZE, VIRTIO_NET_MODERN, VIRTIO_NET_MODERN_ONLY,
};
use vifast_virtio::netdev::Clock;
use vifast_virtio::pci::{PciCfg, VENDOR_VIRTIO};
use vifast_virtio::pcibus::{PciBus, ScanRange};
use vifast_virtio_u::fake::{FakeBus, FakeDma, FakeLayout, NetHook};

// ---------------------------------------------------------------------------------------------
// Thiết bị giả dựng sẵn: feature VERSION_1 + MAC, MAC unicast hợp lệ, queue 16.
// ---------------------------------------------------------------------------------------------

/// MAC unicast hợp lệ (không toàn 0, không broadcast — `NetConfig::mac_hop_le`).
const MAC: [u8; 6] = [0x52, 0x54, 0x00, 0x12, 0x34, 0x56];
/// `virtio_net_config` 12 byte: mac[6] + status u16 + max_virtqueue_pairs u16 + mtu u16.
const NET_CONFIG: [u8; 12] = [
    0x52, 0x54, 0x00, 0x12, 0x34, 0x56, 0x01, 0x00, 0x01, 0x00, 0xdc, 0x05,
];
/// Hai feature driver cần: `VIRTIO_F_VERSION_1` (32) + `VIRTIO_NET_F_MAC` (5) — đọc từ crate
/// `vifast-virtio` (không chép số, `D2-11`).
const FEATURES: u64 = (1u64 << F_VERSION_1) | (1u64 << F_MAC);
/// PA gốc của RAM giả (căn 4 KiB).
const DMA_PA: u64 = 0x8000_0000;
/// Chỉ số BAR giả của mô hình (`FakeLayout` đặt 4 capability trong BAR 16 KiB).
const BAR_INDEX: u8 = 4;

/// Bộ ba `(bus, dma, transport)` của **một** thiết bị virtio-net giả đã cấu hình đúng.
fn thiet_bi() -> (FakeBus<NetHook>, FakeDma<NetHook>, Transport) {
    let bus = FakeBus::new(NetHook::new());
    bus.set_features(FEATURES);
    bus.set_device_config(&NET_CONFIG);
    let dma = bus.dma(DMA_PA, ARENA_BYTES);
    let transport = bus.transport(VENDOR_VIRTIO, VIRTIO_NET_MODERN, BAR_INDEX);
    (bus, dma, transport)
}

/// Đồng hồ **tất định**: mỗi lần đọc +1 (hoặc +`step`) ⇒ mọi vòng poll hết hạn sau `timeout`
/// bước, không phụ thuộc thời gian thật.
struct Tick {
    calls: u64,
    step: u64,
}

impl Tick {
    fn new() -> Self {
        Self { calls: 0, step: 1 }
    }
}

impl Clock for Tick {
    fn now(&mut self) -> u64 {
        self.calls += 1;
        self.calls * self.step
    }
}

// ---------------------------------------------------------------------------------------------
// Config space giả cho `find_net`/`read_window` (thuần, không chạm thiết bị)
// ---------------------------------------------------------------------------------------------

/// 256 byte config space PCI của một function — đủ cho `pcidrv::scan::find` + `parse_caps`.
#[derive(Clone, Copy)]
struct FakeCfg {
    bytes: [u8; 256],
}

impl FakeCfg {
    const ABSENT: Self = Self { bytes: [0xff; 256] };

    fn zero() -> Self {
        Self { bytes: [0; 256] }
    }

    fn put8(&mut self, off: usize, value: u8) {
        self.bytes[off] = value;
    }

    fn put16(&mut self, off: usize, value: u16) {
        self.bytes[off..off + 2].copy_from_slice(&value.to_le_bytes());
    }

    fn put32(&mut self, off: usize, value: u32) {
        self.bytes[off..off + 4].copy_from_slice(&value.to_le_bytes());
    }
}

impl PciCfg for FakeCfg {
    fn read8(&self, off: u8) -> u8 {
        self.bytes.get(off as usize).copied().unwrap_or(0xff)
    }

    fn read16(&self, off: u8) -> u16 {
        u16::from_le_bytes([self.read8(off), self.read8(off.wrapping_add(1))])
    }

    fn read32(&self, off: u8) -> u32 {
        u32::from_le_bytes([
            self.read8(off),
            self.read8(off.wrapping_add(1)),
            self.read8(off.wrapping_add(2)),
            self.read8(off.wrapping_add(3)),
        ])
    }

    fn write32(&mut self, off: u8, value: u32) {
        self.put32(off as usize, value);
    }
}

/// Một capability virtio tại `at` (16 byte: id/next/len/type/bar/offset/len + `mul` ở +16).
fn dat_cap(cfg: &mut FakeCfg, at: usize, next: u8, cfg_type: u8, offset: u32, len: u32, mul: u32) {
    cfg.put8(at, 0x09);
    cfg.put8(at + 1, next);
    cfg.put8(at + 2, 16);
    cfg.put8(at + 3, cfg_type);
    cfg.put8(at + 4, BAR_INDEX);
    cfg.put32(at + 8, offset);
    cfg.put32(at + 12, len);
    cfg.put32(at + 16, mul);
}

/// Config space của **một** virtio-net hiện đại: ids, class `02:00:00`, 4 capability trong BAR 4.
fn cfg_virtio_net(vendor: u16, device: u16, class: u8, co_cap: bool) -> FakeCfg {
    let mut cfg = FakeCfg::zero();
    cfg.put16(0x00, vendor);
    cfg.put16(0x02, device);
    cfg.put8(0x0b, class);
    if co_cap {
        cfg.put16(0x06, 1 << 4); // status: cap list
        cfg.put8(0x34, 0x40); // cap_ptr
        dat_cap(&mut cfg, 0x40, 0x60, 1, 0x0000, 0x1000, 0);
        dat_cap(&mut cfg, 0x60, 0x80, 2, 0x1000, 0x1000, 4);
        dat_cap(&mut cfg, 0x80, 0xa0, 3, 0x2000, 0x1000, 0);
        dat_cap(&mut cfg, 0xa0, 0x00, 4, 0x3000, 0x1000, 0);
    }
    cfg
}

/// `PciBus` một function: `(bus, dev, func)` khớp `present` thì trả config space, còn lại `0xFFFF`.
struct FakeLink {
    present: Option<(u8, u8, u8)>,
    cfg: FakeCfg,
}

impl FakeLink {
    fn co(cfg: FakeCfg) -> Self {
        Self {
            present: Some((0, 6, 0)),
            cfg,
        }
    }
}

impl PciBus for FakeLink {
    type Cfg<'a>
        = FakeCfg
    where
        Self: 'a;

    fn cfg(&mut self, bus: u8, dev: u8, func: u8) -> FakeCfg {
        match self.present {
            Some((b, d, f)) if (b, d, f) == (bus, dev, func) => self.cfg,
            _ => FakeCfg::ABSENT,
        }
    }
}

/// Invocation giả cho đường `IOSpace.Attach` (không có kernel trên host).
struct FakeInvoke {
    attach: Result<u64, u64>,
}

impl Invoke for FakeInvoke {
    fn invoke(&mut self, _cap: u64, _method: u32, _args: [u64; 4]) -> Result<(u64, u64), u64> {
        self.attach.map(|domain| (0, domain))
    }
}

fn bdf() -> Bdf {
    Bdf::new(0, 6, 0).expect("BDF hợp lệ")
}

// =============================================================================================
// Nhóm 1 — tìm thiết bị + capability (không cần fake bus)
// =============================================================================================

/// `find_net` thử device id `0x1000` **rồi** `0x1041`; BDF lấy từ vòng quét, không hardcode.
#[test]
fn tim_thiet_bi_theo_ids() {
    let mut modern = FakeLink::co(cfg_virtio_net(VENDOR_VIRTIO, VIRTIO_NET_MODERN, 0x02, true));
    assert_eq!(find_net(&mut modern, ScanRange::new(1, 32, 8)), Ok(bdf()));

    // Chỉ có `0x1041` (modern-only): lượt quét thứ hai phải tìm ra.
    let mut modern_only = FakeLink::co(cfg_virtio_net(
        VENDOR_VIRTIO,
        VIRTIO_NET_MODERN_ONLY,
        0x02,
        true,
    ));
    assert_eq!(
        find_net(&mut modern_only, ScanRange::new(1, 32, 8)),
        Ok(bdf())
    );

    // Bus rỗng: mọi function trả `0xFFFF` ⇒ `NotFound` (không PANIC, không treo).
    let mut empty = FakeLink {
        present: None,
        cfg: FakeCfg::ABSENT,
    };
    assert_eq!(
        find_net(&mut empty, ScanRange::new(1, 32, 8)),
        Err(NetsrvError::NotFound)
    );
}

/// **Ca âm**: function không phải `virtio-net` ⇒ `NotFound` (không nhận theo "gần giống").
#[test]
fn thiet_bi_khong_phai_virtio_net() {
    // Vendor khác hẳn (e1000 của QEMU: 0x8086:0x100e).
    let e1000 = cfg_virtio_net(0x8086, 0x100e, 0x02, true);
    assert_eq!(read_window(&e1000, bdf()), Err(NetsrvError::NotFound));

    // Đúng vendor virtio nhưng device id của virtio-blk — **không** phải net.
    let blk = cfg_virtio_net(VENDOR_VIRTIO, 0x1001, 0x01, true);
    assert_eq!(read_window(&blk, bdf()), Err(NetsrvError::NotFound));
}

/// **Ca âm**: ids đúng nhưng class không phải `02:00:00` ⇒ `NotFound` (QUEUE `KT-421`: class
/// `02:00:00` là một phần của danh tính, không chỉ id).
#[test]
fn class_sai_tra_not_found() {
    let cfg = cfg_virtio_net(VENDOR_VIRTIO, VIRTIO_NET_MODERN, 0x01, true);
    assert_eq!(read_window(&cfg, bdf()), Err(NetsrvError::NotFound));
}

/// **Ca âm**: thiếu **capability** virtio (`status.cap_list = 0`) ⇒ `NotSupported` — dừng
/// **trước** khi `claim` tiêu một Frame Device 2 MiB.
#[test]
fn thieu_capability_virtio_tra_not_supported() {
    let khong_cap = cfg_virtio_net(VENDOR_VIRTIO, VIRTIO_NET_MODERN, 0x02, false);
    assert_eq!(
        read_window(&khong_cap, bdf()),
        Err(NetsrvError::NotSupported)
    );

    // Chỉ 3 capability (thiếu ISR) ⇒ `parse_caps` trả `CapMissing` ⇒ vẫn `NotSupported`.
    let mut thieu_isr = cfg_virtio_net(VENDOR_VIRTIO, VIRTIO_NET_MODERN, 0x02, true);
    thieu_isr.put8(0x80, 0x00); // cap @0x80 không còn là vendor cap 0x09
    assert_eq!(
        read_window(&thieu_isr, bdf()),
        Err(NetsrvError::NotSupported)
    );

    // Cấu hình đủ: `read_window` trả đúng ids/class + 4 capability cùng BAR 4.
    let du = cfg_virtio_net(VENDOR_VIRTIO, VIRTIO_NET_MODERN, 0x02, true);
    let window = read_window(&du, bdf()).expect("config space hợp lệ");
    assert_eq!(
        (window.vendor, window.device),
        (VENDOR_VIRTIO, VIRTIO_NET_MODERN)
    );
    assert_eq!(window.class, netsrv::NET_CLASS);
    assert_eq!(window.caps.bar, BAR_INDEX);
    assert_eq!(window.caps.notify_off_multiplier, 4);
}

// =============================================================================================
// Nhóm 2 — dương: init hai queue, gửi, nhận
// =============================================================================================

/// `Net::init` qua engine: **2 queue** (rx=0/tx=1) cỡ [`QUEUE_SIZE`] = 16, MAC đàm phán được,
/// `DRIVER_OK` + `ready`.
#[test]
fn init_hai_queue_va_mac() {
    let (mut bus, mut dma, transport) = thiet_bi();
    let net = vifast_virtio::netdev::Net::new();
    let report = init(&net, &mut bus, &transport, &mut dma).expect("init phải thành công");

    assert_eq!(report.num_queues, 2);
    assert_eq!(report.queue_size_rx, QUEUE_SIZE);
    assert_eq!(report.queue_size_tx, QUEUE_SIZE);
    assert_eq!(report.queue_max_rx, QUEUE_SIZE);
    assert!(report.mac_ok, "VIRTIO_NET_F_MAC phải được đàm phán");
    assert_eq!(report.config.mac, MAC);
    assert_eq!(net.mac(), MAC);
    assert!(net.ready());
    assert_eq!(net.dma_pa(), DMA_PA, "PA arena do DmaPool trả");
    // `DRIVER_OK` = bit 3, và đủ 4 bit ACK|DRIVER|FEATURES_OK|DRIVER_OK.
    assert_eq!(report.status & 0x0f, 0x0f, "status = 0x{:x}", report.status);
    // Driver **không** làm rơi truy cập MMIO/DMA nào.
    assert_eq!(bus.faults(), 0);
    assert_eq!(dma.faults(), 0);
    // Arm rx ngay sau init ⇒ có doorbell cho queue 0.
    assert_eq!(bus.last_notify(), Some(0));
}

/// `send_frame` → hook **thấy** đúng frame (đã bỏ `virtio_net_hdr`), bộ đếm tx tăng, 0 fault.
#[test]
fn gui_frame_hook_thay_frame() {
    let (mut bus, mut dma, transport) = thiet_bi();
    let net = vifast_virtio::netdev::Net::new();
    init(&net, &mut bus, &transport, &mut dma).expect("init");

    // Frame Ethernet hợp lệ: 14 B header + 46 B payload = 60 B (tối thiểu của một frame Ethernet).
    let mut frame = [0u8; 60];
    frame[0..6].copy_from_slice(&[0xff; 6]); // dest: broadcast
    frame[6..12].copy_from_slice(&MAC); // src
    frame[12..14].copy_from_slice(&[0x08, 0x06]); // ARP
    for (index, byte) in frame[14..].iter_mut().enumerate() {
        *byte = index as u8;
    }

    let mut clock = Tick::new();
    send(&net, &mut bus, &mut dma, &mut clock, &frame, 64).expect("gửi được");

    let sent = dma.with_hook(|hook| hook.sent().to_vec());
    assert_eq!(sent.len(), 1, "hook phải thấy đúng một frame");
    assert_eq!(sent[0], frame, "payload phải nguyên vẹn (header đã bị bỏ)");
    assert_eq!(net.stats().tx_frames, 1);
    assert_eq!(net.stats().tx_bytes, frame.len() as u64);
    assert_eq!(net.stats().errors, 0);
    assert_eq!(bus.faults(), 0);
    assert_eq!(dma.faults(), 0);
    assert!(bus.doorbells() >= 2, "init arm rx + send notify tx");
}

/// `recv_frame_wait` trả **đúng** frame mà hook bơm vào RX, rồi arm lại descriptor.
#[test]
fn nhan_frame_duoc_bom() {
    let (mut bus, mut dma, transport) = thiet_bi();
    let net = vifast_virtio::netdev::Net::new();
    init(&net, &mut bus, &transport, &mut dma).expect("init");

    let mut frame = [0u8; 64];
    frame[0..6].copy_from_slice(&MAC);
    frame[6..12].copy_from_slice(&[0x52; 6]);
    frame[12..14].copy_from_slice(&[0x08, 0x00]); // IPv4
    for (index, byte) in frame[14..].iter_mut().enumerate() {
        *byte = 0xa0 ^ index as u8;
    }
    dma.with_hook(|hook| hook.push_frame(&frame));
    assert_eq!(dma.with_hook(|hook| hook.pending_rx()), 1);

    let mut out = [0u8; MAX_FRAME_BYTES];
    let mut clock = Tick::new();
    let got = recv_wait(&net, &mut bus, &mut dma, &mut clock, &mut out, 64).expect("có frame");
    assert_eq!(got, frame.len());
    assert_eq!(&out[..got], &frame[..]);
    assert_eq!(net.stats().rx_frames, 1);
    assert_eq!(net.stats().rx_bytes, frame.len() as u64);
    // Arm lại sau khi nhận: không còn frame ⇒ poll kế tiếp hết hạn, không trả rác.
    assert_eq!(
        recv_wait(&net, &mut bus, &mut dma, &mut clock, &mut out, 0),
        None
    );
    assert_eq!(dma.faults(), 0);
}

// =============================================================================================
// Nhóm 3 — âm: hợp đồng thiết bị
// =============================================================================================

/// **Ca âm**: `queue_size` thiết bị không luỹ thừa 2 / nhỏ hơn `MIN_QUEUE_SIZE` ⇒ `QueueSize`.
#[test]
fn queue_size_sai_tra_queue_size() {
    for size in [1u16, 3, 6] {
        let bus = FakeBus::new(NetHook::new());
        bus.set_features(FEATURES);
        bus.set_device_config(&NET_CONFIG);
        bus.set_queue_size_max(size);
        let mut dma = bus.dma(DMA_PA, ARENA_BYTES);
        let mut bus = bus;
        let transport = bus.transport(VENDOR_VIRTIO, VIRTIO_NET_MODERN, BAR_INDEX);
        let net = vifast_virtio::netdev::Net::new();
        assert_eq!(
            init(&net, &mut bus, &transport, &mut dma).err(),
            Some(NetsrvError::QueueSize),
            "queue_size = {size} phải bị từ chối"
        );
        assert!(!net.ready());
    }
}

/// **Ca âm**: thiếu `VIRTIO_F_VERSION_1` ⇒ `Unsupported` (driver 1.0 không chạy legacy).
#[test]
fn thieu_version1_tra_unsupported() {
    let bus = FakeBus::new(NetHook::new());
    bus.set_features(1u64 << F_MAC); // chỉ MAC, không VERSION_1
    bus.set_device_config(&NET_CONFIG);
    let mut dma = bus.dma(DMA_PA, ARENA_BYTES);
    let mut bus = bus;
    let transport = bus.transport(VENDOR_VIRTIO, VIRTIO_NET_MODERN, BAR_INDEX);
    let net = vifast_virtio::netdev::Net::new();
    assert_eq!(
        init(&net, &mut bus, &transport, &mut dma).err(),
        Some(NetsrvError::Unsupported)
    );
}

/// **Ca âm**: thiếu `VIRTIO_NET_F_MAC` ⇒ `Unsupported` — không đoán MAC (MAC toàn 0 là "chưa có").
#[test]
fn thieu_feature_mac_tra_unsupported() {
    let bus = FakeBus::new(NetHook::new());
    bus.set_features(1u64 << F_VERSION_1);
    bus.set_device_config(&NET_CONFIG);
    let mut dma = bus.dma(DMA_PA, ARENA_BYTES);
    let mut bus = bus;
    let transport = bus.transport(VENDOR_VIRTIO, VIRTIO_NET_MODERN, BAR_INDEX);
    let net = vifast_virtio::netdev::Net::new();
    assert_eq!(
        init(&net, &mut bus, &transport, &mut dma).err(),
        Some(NetsrvError::Unsupported),
        "không đàm phán được MAC ⇒ dừng, không dùng MAC rác"
    );
}

/// **Ca âm**: frame dài hơn `MAX_FRAME_BYTES` bị từ chối **trước** khi chạm ring (0 doorbell mới).
#[test]
fn frame_qua_dai_tra_bad_frame() {
    let (mut bus, mut dma, transport) = thiet_bi();
    let net = vifast_virtio::netdev::Net::new();
    init(&net, &mut bus, &transport, &mut dma).expect("init");
    let doorbells = bus.doorbells();

    let frame = [0u8; MAX_FRAME_BYTES + 1];
    let mut clock = Tick::new();
    assert_eq!(
        send(&net, &mut bus, &mut dma, &mut clock, &frame, 64),
        Err(NetsrvError::BadFrame)
    );
    assert_eq!(bus.doorbells(), doorbells, "không được notify frame sai");
    assert_eq!(net.stats().errors, 1, "lỗi phải được đếm");
    assert_eq!(dma.with_hook(|hook| hook.sent().len()), 0);
}

// =============================================================================================
// Nhóm 4 — âm: DMA / MMIO / timeout
// =============================================================================================

/// **Ca âm**: DMA biên/căn lề — (a) arena **nhỏ hơn** một trang DMA ⇒ `alloc(4096,4096)` trả
/// `None`; (b) arena không căn 4 KiB ⇒ `pa` lệch căn. Cả hai ⇒ `Err(Dma)` (fail-closed: driver
/// **không** đưa descriptor trỏ vào vùng thiết bị không được phép ghi).
#[test]
fn dma_bien_va_lech_can_tra_dma() {
    // (a) Arena 2 KiB: không đủ một trang DMA 4 KiB cho hai ring + hai đệm.
    let nho = FakeBus::new(NetHook::new());
    nho.set_features(FEATURES);
    nho.set_device_config(&NET_CONFIG);
    let mut dma_nho = nho.dma(DMA_PA, ARENA_BYTES / 2);
    let mut nho = nho;
    let transport_nho = nho.transport(VENDOR_VIRTIO, VIRTIO_NET_MODERN, BAR_INDEX);
    let net_nho = vifast_virtio::netdev::Net::new();
    assert_eq!(
        init(&net_nho, &mut nho, &transport_nho, &mut dma_nho).err(),
        Some(NetsrvError::Dma),
        "arena nhỏ hơn một trang DMA phải bị từ chối"
    );
    assert!(!net_nho.ready());

    let bus = FakeBus::new(NetHook::new());
    bus.set_features(FEATURES);
    bus.set_device_config(&NET_CONFIG);
    // PA gốc lệch 2 KiB: mọi `DmaBuf.pa` sinh ra đều lệch căn trang.
    let mut dma = bus.dma(DMA_PA + 0x800, ARENA_BYTES);
    let mut bus = bus;
    let transport = bus.transport(VENDOR_VIRTIO, VIRTIO_NET_MODERN, BAR_INDEX);
    let net = vifast_virtio::netdev::Net::new();
    assert_eq!(
        init(&net, &mut bus, &transport, &mut dma).err(),
        Some(NetsrvError::Dma),
        "arena lệch căn 4 KiB phải bị từ chối"
    );
    assert!(!net.ready());
}

/// Bố cục BAR **khác mặc định** (bốn capability đảo thứ tự + `notify_off_multiplier = 8`): driver
/// phải đọc địa chỉ từ `Transport`/capability, **không** giả định "common ở đầu BAR" và **không**
/// bỏ qua hệ số nhân của doorbell (mô hình đếm `faults` nếu địa chỉ notify sai).
#[test]
fn bo_cuc_bar_khac_van_dung() {
    let layout = FakeLayout {
        common: 0x4000_0000,
        notify: 0x4000_3000,
        device_cfg: 0x4000_1000,
        isr: 0x4000_2000,
        notify_mul: 8,
    };
    let bus = FakeBus::with_layout(NetHook::new(), layout);
    bus.set_features(FEATURES);
    bus.set_device_config(&NET_CONFIG);
    let mut dma = bus.dma(DMA_PA, ARENA_BYTES);
    let mut bus = bus;
    let transport = bus.transport(VENDOR_VIRTIO, VIRTIO_NET_MODERN, BAR_INDEX);
    let net = vifast_virtio::netdev::Net::new();
    init(&net, &mut bus, &transport, &mut dma).expect("init với bố cục khác");

    let mut frame = [0u8; 60];
    frame[0..6].copy_from_slice(&[0xff; 6]);
    frame[6..12].copy_from_slice(&MAC);
    frame[12..14].copy_from_slice(&[0x08, 0x06]);
    let mut clock = Tick::new();
    send(&net, &mut bus, &mut dma, &mut clock, &frame, 64).expect("gửi được");
    assert_eq!(dma.with_hook(|hook| hook.sent().len()), 1);
    assert_eq!(
        bus.faults(),
        0,
        "doorbell phải dùng notify_off × multiplier"
    );
    assert_eq!(bus.doorbells(), 2, "arm rx + notify tx");
}

/// **Ca âm**: `Transport` trỏ **ngoài** BAR (địa chỉ dưới `common`) ⇒ mọi truy cập MMIO bị mô
/// hình từ chối, `bus.faults() > 0` — sai địa chỉ **không** im lặng, `init` dừng.
#[test]
fn mmio_ngoai_bar_ghi_fault() {
    let (mut bus, mut dma, transport) = thiet_bi();
    // Dịch `common` xuống dưới cửa sổ của mô hình: mọi đọc/ghi rơi ngoài BAR.
    let mut sai = transport;
    sai.common -= 0x1000;
    let net = vifast_virtio::netdev::Net::new();
    assert!(init(&net, &mut bus, &sai, &mut dma).is_err());
    assert!(!net.ready());
    assert!(bus.faults() > 0, "truy cập ngoài BAR phải được đếm");
}

/// **Ca âm**: hook **không** trả frame ⇒ `recv_frame_wait` trả `None` sau **trần** hữu hạn
/// (`Tick` đếm số lần đọc đồng hồ) — không treo vô hạn.
#[test]
fn hook_khong_tra_timeout_co_tran() {
    let (mut bus, mut dma, transport) = thiet_bi();
    let net = vifast_virtio::netdev::Net::new();
    init(&net, &mut bus, &transport, &mut dma).expect("init");

    let mut out = [0u8; MAX_FRAME_BYTES];
    let mut clock = Tick::new();
    assert_eq!(
        recv_wait(&net, &mut bus, &mut dma, &mut clock, &mut out, 8),
        None
    );
    // Trần: deadline = 1 + 8 ⇒ vòng lặp dừng ở lần đọc thứ ≤ 11 (mỗi vòng đọc 2 lần).
    assert!(
        clock.calls <= 8 * 2 + 2,
        "poll phải bounded, đọc đồng hồ {} lần",
        clock.calls
    );
    assert_eq!(net.stats().rx_frames, 0);
    assert_eq!(dma.faults(), 0);
}

// =============================================================================================
// Nhóm 5 — cầu nối BAR/IOSpace (logic thuần của `Netsrv::new`)
// =============================================================================================

/// `bar_region` cắt cửa sổ BAR **bên trong** Frame Device đã claim; ra ngoài ⇒ `NotSupported`.
#[test]
fn bar_region_cat_dung_cua_so() {
    // Frame 2 MiB tại PA 0x3000_0000, map tại VA 0x5020_0000 (căn 2 MiB).
    let claimed = Claimed {
        pa: 0x3000_0000,
        va: 0x5020_0000,
        frame_slot: 41,
        size_bits: 21,
    };
    // BAR 16 KiB ở offset 0x8000 trong cửa sổ ⇒ VA = 0x5020_8000.
    let bar = bar_region(&claimed, 0x3000_8000, 0x4000).expect("BAR nằm trong Frame");
    assert_eq!(bar.base(), 0x5020_8000);
    assert_eq!(bar.len(), 0x4000);
    // BAR ở **đầu** Frame.
    let dau = bar_region(&claimed, claimed.pa, 0x1000).expect("BAR ở đầu Frame");
    assert_eq!(dau.base(), 0x5020_0000);

    // Sai: BAR **trước** Frame (PA thấp hơn), vượt cuối Frame, cỡ 0.
    assert_eq!(
        bar_region(&claimed, 0x2fff_f000, 0x1000),
        Err(NetsrvError::NotSupported)
    );
    assert_eq!(
        bar_region(&claimed, claimed.pa, MAX_BAR_BYTES + 1),
        Err(NetsrvError::NotSupported)
    );
    assert_eq!(
        bar_region(&claimed, claimed.pa + 0x10_0000, 0x10_0001),
        Err(NetsrvError::NotSupported)
    );
    assert_eq!(
        bar_region(&claimed, claimed.pa, 0),
        Err(NetsrvError::NotSupported)
    );
}

/// `IOSpace.Attach` **tuỳ chọn**: `NotSupported (18)` = vắng IOMMU ⇒ `Ok(None)` (DMA đi PA);
/// mã khác = lỗi thật; thành công giữ `domain` để in evidence.
#[test]
fn attach_18_la_duong_pa() {
    let caps = BootCaps::new(35, 36, 37, 38, 39);

    let mut khong_iommu = FakeInvoke { attach: Err(18) };
    assert_eq!(
        accept_attach(&mut khong_iommu, &caps, bdf(), 42),
        Ok(None),
        "18 = NotSupported ⇒ đường IOVA = PA, không phải lỗi"
    );

    let mut loi_that = FakeInvoke { attach: Err(1) };
    assert_eq!(
        accept_attach(&mut loi_that, &caps, bdf(), 42),
        Err(NetsrvError::Abi(
            vifast_pcidrv::error::DriverError::InvalidCapability
        ))
    );

    let mut co_iommu = FakeInvoke { attach: Ok(3) };
    assert_eq!(
        accept_attach(&mut co_iommu, &caps, bdf(), 42),
        Ok(Some(3)),
        "có IOMMU: giữ domain (KT-421 vẫn dùng PA — MapIo thuộc vòng sau)"
    );
}
