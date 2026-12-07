// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-423d`** host test — driver `virtio-rng` U-mode trên **một** mô hình thiết bị virtio-pci
//! dùng chung (`vifast_virtio_u::fake`, `KT-420g`): 0 cap, 0 VM, 0 QEMU (`D2-05`: đỏ trước).
//!
//! ```text
//! RUSTFLAGS="--cfg rt_alloc" cargo test --manifest-path v2/user/rngsrv/Cargo.toml
//! ```
//!
//! # Vì sao kiểm được **toàn bộ** logic trên host
//!
//! `vifast_virtio::rngdev::Rng` generic trên ba trait — `MmioBus`, `DmaPool`, `Clock` — nên thay
//! thiết bị thật bằng `FakeBus`/`FakeDma` + hook entropy là kiểm được **đúng** chuỗi mà ảnh sản
//! phẩm chạy: `reset → ACK/DRIVER → VERSION_1 → FEATURES_OK → queue 0 requestq → DRIVER_OK →
//! notify → poll used`.
//!
//! | Nhóm | Ca |
//! |---|---|
//! | Tìm thiết bị / capability (`find_rng`/`read_window`) | `tim_thiet_bi_theo_hai_device_id`, `thiet_bi_khong_phai_rng_hoac_class_sai` |
//! | Dương (init/fill/chain) | `init_va_fill_lay_entropy_tu_thiet_bi`, `request_chain_dung_hai_lan_lien_tiep` |
//! | Âm (bit rác / timeout) | `thiet_bi_tra_toan_0_thi_fill_do`, `queue_rong_thi_timeout_co_tran` |
//! | Âm (độ dài đóng) | `do_dai_0_hoac_qua_lon_thi_dong` |
//! | Health (status/queue) | `health_status_va_queue_enable_dung`, `thieu_version1_hoac_tu_choi_features_ok` |
//! | Dây endpoint nội bộ (`wire`) | `wire_request_reply_roundtrip_32_va_64`, `serve_read_tu_nguon_gia`, `ns_dang_ky_ten_rng` |
//! | BRIDGE (BAR/attach) | `bar_region_cat_dung_cua_so`, `attach_18_la_duong_pa`, `retype_frame_dung_invocation` |
//!
//! `unwrap`/`expect` **được phép trong test** (ràng buộc "0 `unwrap`" chỉ áp mã sản phẩm).

use vifast_pcidrv::cap::BootCaps;
use vifast_pcidrv::claim::Claimed;
use vifast_pcidrv::invoke::{Invoke, ATTACH, RETYPE, SIZE_BITS_2M};
use vifast_pcidrv::scan::Bdf;
use vifast_rngsrv::dev::{
    accept_attach, bar_region, fill, find_rng, init, read_window, RngsrvError, ARENA_BYTES,
    ENTROPY_BYTES, MAX_BAR_BYTES,
};
use vifast_rngsrv::wire::{
    decode_reply, decode_request, encode_error, encode_reply, encode_request, ns_register,
    serve_read, MAX_BYTES, MIN_BYTES, STATUS_INVALID_ARGUMENT, STATUS_OK, STATUS_SHORT,
    STATUS_TIMEOUT, SVC_NAME, SVC_NAME_LEN,
};
use vifast_virtio::blkdev::Transport;
use vifast_virtio::mmio::MmioBus;
use vifast_virtio::pci::{PciCfg, VENDOR_VIRTIO};
use vifast_virtio::pcibus::{PciBus, ScanRange};
use vifast_virtio::rng::{F_VERSION_1, QUEUE_SIZE, VIRTIO_RNG_MODERN, VIRTIO_RNG_MODERN_ONLY};
use vifast_virtio::rngdev::{Clock, Rng, RNG_BUF_OFF};
use vifast_virtio_u::fake::{DeviceHooks, FakeBus, FakeDma, Part};

// ---------------------------------------------------------------------------------------------
// Thiết bị giả dựng sẵn: feature VERSION_1, queue 8, hook entropy điều khiển được.
// ---------------------------------------------------------------------------------------------

/// `VIRTIO_F_VERSION_1` (bit 32) — feature bắt buộc của virtio 1.0.
const FEATURES: u64 = 1u64 << F_VERSION_1;
/// PA gốc của RAM giả (căn 4 KiB) — `DmaArena::alloc(4096, 4096)` của driver.
const DMA_PA: u64 = 0x8000_0000;
/// Chỉ số BAR giả của mô hình (`FakeLayout` đặt 4 capability trong BAR 16 KiB).
const BAR_INDEX: u8 = 4;
/// Offset thanh ghi `device_status` (virtio §4.1.4.3) — dữ liệu chuẩn, không phải ABI kernel.
const C_DEVICE_STATUS: u64 = 0x14;
/// Offset thanh ghi `queue_enable` (16 bit, virtio §4.1.4.3).
const C_QUEUE_ENABLE: u64 = 0x1c;

/// Cách thiết bị giả trả entropy — mỗi biến thể là một ca của cổng chất lượng.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fill {
    /// Dãy giả ngẫu nhiên (LCG) — **phải** qua cổng `entropy_ok`.
    Random,
    /// Toàn 0 — thiết bị hỏng; **phải** bị từ chối.
    Zeros,
    /// **Không** bao giờ hoàn tất — ca timeout.
    Never,
}

/// Hook **thiết bị** của `virtio-rng`: ghi entropy vào descriptor device-writable và ghi lại
/// **chuỗi descriptor** của từng request (bằng chứng "request chain đúng", không chỉ "có byte").
struct RngHook {
    fill: Fill,
    served: u32,
    bytes: u64,
    lcg: u64,
    /// `(queue, parts)` của từng request đã phục vụ — đọc ở test để chứng minh chain.
    chains: Vec<(u16, Vec<Part>)>,
}

impl RngHook {
    fn new(fill: Fill) -> Self {
        Self {
            fill,
            served: 0,
            bytes: 0,
            lcg: 0x2545_f491_4f6c_dd1d,
            chains: Vec::new(),
        }
    }

    fn chains(&self) -> &[(u16, Vec<Part>)] {
        &self.chains
    }

    fn served(&self) -> u32 {
        self.served
    }

    fn bytes(&self) -> u64 {
        self.bytes
    }
}

impl DeviceHooks for RngHook {
    fn serve(&mut self, queue: u16, mem: &mut [u8], parts: &[Part]) -> Option<u32> {
        if self.fill == Fill::Never {
            // Chưa có dữ liệu ⇒ `rngdev` **giữ** entry và poll tiếp (tới trần).
            return None;
        }
        self.chains.push((queue, parts.to_vec()));
        let mut written = 0u32;
        for part in parts {
            if !part.device_writes {
                continue;
            }
            let end = part.off.checked_add(part.len)?;
            let slice = mem.get_mut(part.off..end)?;
            for byte in slice.iter_mut() {
                *byte = match self.fill {
                    Fill::Random => {
                        self.lcg = self
                            .lcg
                            .wrapping_mul(6364136223846793005)
                            .wrapping_add(1442695040888963407);
                        (self.lcg >> 33) as u8
                    }
                    Fill::Zeros => 0,
                    Fill::Never => unreachable!(),
                };
            }
            written = written.wrapping_add(part.len as u32);
        }
        self.served = self.served.wrapping_add(1);
        self.bytes = self.bytes.wrapping_add(u64::from(written));
        Some(written)
    }
}

/// Đồng hồ **tất định**: mỗi lần đọc +`step` ⇒ mọi vòng poll hết hạn sau hữu hạn bước, test
/// không phụ thuộc thời gian thật và **chứng minh trần** bằng `calls`.
struct StepClock {
    now: u64,
    step: u64,
    calls: u64,
}

impl StepClock {
    fn new(step: u64) -> Self {
        Self {
            now: 0,
            step,
            calls: 0,
        }
    }
}

impl Clock for StepClock {
    fn now(&mut self) -> u64 {
        self.calls += 1;
        self.now = self.now.wrapping_add(self.step);
        self.now
    }
}

/// Bộ ba `(bus, dma, transport)` của **một** thiết bị virtio-rng giả đã cấu hình đúng.
fn thiet_bi(fill: Fill) -> (FakeBus<RngHook>, FakeDma<RngHook>, Transport) {
    let bus = FakeBus::new(RngHook::new(fill));
    bus.set_features(FEATURES);
    let dma = bus.dma(DMA_PA, ARENA_BYTES);
    let transport = bus.transport(VENDOR_VIRTIO, VIRTIO_RNG_MODERN, BAR_INDEX);
    (bus, dma, transport)
}

// ---------------------------------------------------------------------------------------------
// Config space giả cho `find_rng`/`read_window` (thuần, không chạm thiết bị)
// ---------------------------------------------------------------------------------------------

/// 256 byte config space PCI của một function — đủ cho `pcidrv::scan::find` + `pci::parse_caps`.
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

/// Config space của **một** virtio-rng hiện đại: ids, class `00:ff:00`, 4 capability trong BAR 4.
fn cfg_virtio_rng(vendor: u16, device: u16, class: u8, co_cap: bool) -> FakeCfg {
    let mut cfg = FakeCfg::zero();
    cfg.put16(0x00, vendor);
    cfg.put16(0x02, device);
    cfg.put8(0x09, 0x00); // prog_if
    cfg.put8(0x0a, 0xff); // subclass = Other
    cfg.put8(0x0b, class); // class = Unclassified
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

/// Invocation giả cho đường `IOSpace.Attach`/`Untyped.Retype` (không có kernel trên host).
struct FakeInvoke {
    calls: Vec<(u64, u32, [u64; 4])>,
    script: Vec<Result<(u64, u64), u64>>,
}

impl FakeInvoke {
    fn new(script: Vec<Result<(u64, u64), u64>>) -> Self {
        Self {
            calls: Vec::new(),
            script,
        }
    }
}

impl Invoke for FakeInvoke {
    fn invoke(&mut self, cap: u64, method: u32, args: [u64; 4]) -> Result<(u64, u64), u64> {
        self.calls.push((cap, method, args));
        self.script.remove(0)
    }
}

fn bdf() -> Bdf {
    Bdf::new(0, 6, 0).expect("BDF hợp lệ")
}

fn scan() -> ScanRange {
    ScanRange::new(1, 32, 8)
}

// =============================================================================================
// Nhóm 1 — tìm thiết bị + capability (không cần fake bus)
// =============================================================================================

/// `find_rng` thử device id `0x1005` **rồi** `0x1044`; BDF lấy từ vòng quét, không hardcode.
#[test]
fn tim_thiet_bi_theo_hai_device_id() {
    let mut modern = FakeLink::co(cfg_virtio_rng(VENDOR_VIRTIO, VIRTIO_RNG_MODERN, 0x00, true));
    assert_eq!(find_rng(&mut modern, scan()), Ok(bdf()));

    // Chỉ có `0x1044` (modern-only): lượt quét thứ hai phải tìm ra.
    let mut modern_only = FakeLink::co(cfg_virtio_rng(
        VENDOR_VIRTIO,
        VIRTIO_RNG_MODERN_ONLY,
        0x00,
        true,
    ));
    assert_eq!(find_rng(&mut modern_only, scan()), Ok(bdf()));

    // Bus rỗng: mọi function trả `0xFFFF` ⇒ `NotFound` (không PANIC, không treo).
    let mut empty = FakeLink {
        present: None,
        cfg: FakeCfg::ABSENT,
    };
    assert_eq!(find_rng(&mut empty, scan()), Err(RngsrvError::NotFound));
}

/// **Ca âm**: sai device id ⇒ `NotFound`; class sai ⇒ `NotFound`; thiếu capability ⇒
/// `NotSupported` — tất cả **trước** khi tiêu một Frame Device 2 MiB.
#[test]
fn thiet_bi_khong_phai_rng_hoac_class_sai() {
    // Vendor khác hẳn (e1000 của QEMU: 0x8086:0x100e).
    let e1000 = cfg_virtio_rng(0x8086, 0x100e, 0x00, true);
    assert_eq!(read_window(&e1000, bdf()), Err(RngsrvError::NotFound));

    // Đúng vendor virtio nhưng device id của virtio-scsi (`0x1004`) — **không** phải rng. Đây là
    // bẫy đã mắc ở bản đầu `KT-418b` ("0x1000 + 4" không đúng cho rng).
    for wrong in [0x1004u16, 0x1001, 0x1000, 0x1041] {
        let cfg = cfg_virtio_rng(VENDOR_VIRTIO, wrong, 0x00, true);
        assert_eq!(
            read_window(&cfg, bdf()),
            Err(RngsrvError::NotFound),
            "id 0x{wrong:04x} không phải rng"
        );
    }

    // Ids đúng nhưng class không phải `00:ff:00` ⇒ `NotFound` (class là phần của danh tính).
    let wrong_class = cfg_virtio_rng(VENDOR_VIRTIO, VIRTIO_RNG_MODERN, 0x02, true);
    assert_eq!(read_window(&wrong_class, bdf()), Err(RngsrvError::NotFound));

    // Thiếu capability virtio (không có cap list) ⇒ `NotSupported`.
    let khong_cap = cfg_virtio_rng(VENDOR_VIRTIO, VIRTIO_RNG_MODERN, 0x00, false);
    assert_eq!(
        read_window(&khong_cap, bdf()),
        Err(RngsrvError::NotSupported)
    );

    // Cấu hình đủ: `read_window` trả đúng ids/class + 4 capability cùng BAR 4.
    let du = cfg_virtio_rng(VENDOR_VIRTIO, VIRTIO_RNG_MODERN, 0x00, true);
    let window = read_window(&du, bdf()).expect("config space hợp lệ");
    assert_eq!(
        (window.vendor, window.device),
        (VENDOR_VIRTIO, VIRTIO_RNG_MODERN)
    );
    assert_eq!(window.class, vifast_rngsrv::RNG_CLASS);
    assert_eq!(window.caps.bar, BAR_INDEX);
    assert_eq!(window.caps.notify_off_multiplier, 4);
}

// =============================================================================================
// Nhóm 2 — dương: init + fill + request chain
// =============================================================================================

/// `Rng::init` qua engine + `fill` 64 B: entropy **từ thiết bị**, qua cổng chất lượng, chain đúng
/// (1 descriptor device-writable ở `RNG_BUF_OFF`), health (status/queue_enable) đọc từ thiết bị.
#[test]
fn init_va_fill_lay_entropy_tu_thiet_bi() {
    let (mut bus, mut dma, transport) = thiet_bi(Fill::Random);
    let rng = Rng::new();
    let report = init(&rng, &mut bus, &transport, &mut dma).expect("init phải xanh");
    assert_eq!(report.device_id, VIRTIO_RNG_MODERN);
    assert!(report.version1, "VERSION_1 phải đàm phán được");
    assert_eq!(report.queue_size, QUEUE_SIZE);
    assert_eq!(report.requests, 0);

    let mut clock = StepClock::new(1);
    let mut out = [0u8; ENTROPY_BYTES];
    let got = fill(&rng, &mut bus, &mut dma, &mut out, 1_000, &mut clock).expect("fill phải xanh");
    assert_eq!(got, ENTROPY_BYTES, "thiết bị trả đủ số byte yêu cầu");
    assert!(
        vifast_virtio::rng::entropy_ok(&out),
        "entropy thiết bị trả phải qua cổng chất lượng"
    );

    // Chain: **một** descriptor device-writable, đúng offset đệm, đúng cỡ yêu cầu, queue 0.
    let chains = dma.with_hook(|hook| hook.chains().to_vec());
    assert_eq!(chains.len(), 1, "một request ⇒ một chain");
    let (queue, parts) = &chains[0];
    assert_eq!(*queue, 0, "rng chỉ có một queue: requestq = 0");
    assert_eq!(parts.len(), 1, "request một descriptor (spec §5.4)");
    assert_eq!(
        parts[0],
        Part {
            off: RNG_BUF_OFF,
            len: ENTROPY_BYTES,
            device_writes: true,
        },
        "descriptor phải device-writable, đúng đệm entropy"
    );
    // Thiết bị **thật sự** nhận request (không phải driver tự bịa byte).
    assert_eq!(dma.with_hook(|hook| hook.served()), 1);
    assert_eq!(dma.with_hook(|hook| hook.bytes()), ENTROPY_BYTES as u64);
    assert_eq!(bus.doorbells(), 1, "mỗi request đúng một doorbell");
    assert_eq!(bus.last_notify(), Some(0));

    let stats = rng.report();
    assert_eq!(stats.requests, 1);
    assert_eq!(stats.bytes, ENTROPY_BYTES as u64);
    assert_eq!(stats.notifies, 1);
    assert_eq!(stats.errors, 0);
    assert_eq!(stats.timeouts, 0);
    assert!(stats.entropy_ok);
    assert_eq!(stats.distinct, vifast_virtio::rng::distinct_bytes(&out));

    // Health: `device_status` và `queue_enable` đọc lại **từ thiết bị**.
    assert_eq!(
        bus.read8(transport.common + C_DEVICE_STATUS),
        0x0f,
        "ACK|DRIVER|FEATURES_OK|DRIVER_OK"
    );
    assert_eq!(bus.read16(transport.common + C_QUEUE_ENABLE), 1);
    assert_eq!(bus.faults(), 0, "driver không chạm MMIO ngoài BAR");
    assert_eq!(dma.faults(), 0, "driver không chạm DMA ngoài arena");
}

/// Hai request liên tiếp: chain **mỗi lần một** descriptor, `used->idx` tiến, byte tăng, và hai
/// mẫu phải khác nhau (không lặp).
#[test]
fn request_chain_dung_hai_lan_lien_tiep() {
    let (mut bus, mut dma, transport) = thiet_bi(Fill::Random);
    let rng = Rng::new();
    init(&rng, &mut bus, &transport, &mut dma).expect("init");
    let mut clock = StepClock::new(1);
    let mut first = [0u8; 32];
    let mut second = [0u8; 64];
    fill(&rng, &mut bus, &mut dma, &mut first, 1_000, &mut clock).expect("fill 1");
    fill(&rng, &mut bus, &mut dma, &mut second, 1_000, &mut clock).expect("fill 2");
    assert_ne!(first, second[..32], "hai request phải là hai mẫu khác nhau");

    let chains = dma.with_hook(|hook| hook.chains().to_vec());
    assert_eq!(chains.len(), 2);
    for (index, (queue, parts)) in chains.iter().enumerate() {
        assert_eq!(*queue, 0);
        assert_eq!(parts.len(), 1, "chain {index} phải đúng một descriptor");
        assert!(parts[0].device_writes);
        assert_eq!(parts[0].off, RNG_BUF_OFF);
    }
    assert_eq!(chains[0].1[0].len, 32);
    assert_eq!(chains[1].1[0].len, 64);
    assert_eq!(dma.with_hook(|hook| hook.served()), 2);
    assert_eq!(bus.doorbells(), 2);
    assert_eq!(rng.report().requests, 2);
    assert_eq!(rng.report().bytes, 96);
    assert_eq!(rng.report().errors, 0);
}

// =============================================================================================
// Nhóm 3 — âm: entropy rác / timeout có trần
// =============================================================================================

/// **Ca âm**: thiết bị trả **toàn 0** ⇒ `LowEntropy`, đếm lỗi, **không** byte nào được tính là
/// entropy (fail-closed hai lớp: driver + cổng chất lượng).
#[test]
fn thiet_bi_tra_toan_0_thi_fill_do() {
    let (mut bus, mut dma, transport) = thiet_bi(Fill::Zeros);
    let rng = Rng::new();
    init(&rng, &mut bus, &transport, &mut dma).expect("init");
    let mut clock = StepClock::new(1);
    let mut out = [0u8; 64];
    assert_eq!(
        fill(&rng, &mut bus, &mut dma, &mut out, 1_000, &mut clock),
        Err(RngsrvError::LowEntropy)
    );
    let stats = rng.report();
    assert_eq!(stats.errors, 1);
    assert_eq!(stats.bytes, 0, "byte rác **không** là entropy");
    assert!(!stats.entropy_ok);
    assert_eq!(stats.requests, 0);
}

/// **Ca âm**: thiết bị **không** hoàn tất ⇒ `Timeout` sau **trần hữu hạn** (đếm `calls` để chứng
/// minh không treo), `bytes = 0`, `timeouts = 1`.
#[test]
fn queue_rong_thi_timeout_co_tran() {
    let (mut bus, mut dma, transport) = thiet_bi(Fill::Never);
    let rng = Rng::new();
    init(&rng, &mut bus, &transport, &mut dma).expect("init");
    // Đồng hồ nhảy 1.000 mỗi lần đọc, trần 10.000 ⇒ hết hạn sau ~11 lần đọc.
    let timeout = 10_000u64;
    let step = 1_000u64;
    let mut clock = StepClock::new(step);
    let mut out = [0u8; 64];
    assert_eq!(
        fill(&rng, &mut bus, &mut dma, &mut out, timeout, &mut clock),
        Err(RngsrvError::Timeout)
    );
    assert!(
        clock.calls <= timeout / step + 2,
        "poll phải dừng trong trần: calls={} timeout/step={}",
        clock.calls,
        timeout / step
    );
    let stats = rng.report();
    assert_eq!(stats.timeouts, 1);
    assert_eq!(stats.errors, 1);
    assert_eq!(stats.bytes, 0);
    assert_eq!(stats.requests, 0);
}

/// **Ca âm**: độ dài **0** hoặc **quá lớn** bị từ chối `BadLen` **trước** khi chạm ring — không
/// doorbell, không descriptor nào bị đẩy.
#[test]
fn do_dai_0_hoac_qua_lon_thi_dong() {
    let (mut bus, mut dma, transport) = thiet_bi(Fill::Random);
    let rng = Rng::new();
    init(&rng, &mut bus, &transport, &mut dma).expect("init");
    let doorbells = bus.doorbells();
    let mut clock = StepClock::new(1);

    let mut empty = [0u8; 0];
    assert_eq!(
        fill(&rng, &mut bus, &mut dma, &mut empty, 1_000, &mut clock),
        Err(RngsrvError::BadLen),
        "độ dài 0 phải bị từ chối"
    );
    let mut big = [0u8; 257];
    assert_eq!(
        fill(&rng, &mut bus, &mut dma, &mut big, 1_000, &mut clock),
        Err(RngsrvError::BadLen),
        "> MAX_REQUEST_BYTES (256) phải bị từ chối"
    );
    assert_eq!(bus.doorbells(), doorbells, "không được notify request sai");
    assert_eq!(dma.with_hook(|hook| hook.served()), 0);
    assert_eq!(rng.report().errors, 0);
    assert_eq!(rng.report().requests, 0);
    assert_eq!(rng.report().bytes, 0);
}

// =============================================================================================
// Nhóm 4 — health (status/queue) + feature
// =============================================================================================

/// Health: status `0x0f`, queue 0 được **enable**, cỡ queue đúng `QUEUE_SIZE`; rồi **ca âm**
/// thiếu `VIRTIO_F_VERSION_1` ⇒ `Unsupported`.
#[test]
fn health_status_va_queue_enable_dung() {
    let (mut bus, mut dma, transport) = thiet_bi(Fill::Random);
    let rng = Rng::new();
    let report = init(&rng, &mut bus, &transport, &mut dma).expect("init");
    assert_eq!(report.queue_size, QUEUE_SIZE);
    assert_eq!(bus.read8(transport.common + C_DEVICE_STATUS), 0x0f);
    assert_eq!(bus.read16(transport.common + C_QUEUE_ENABLE), 1);
    assert_eq!(
        bus.read16(transport.common + 0x18),
        QUEUE_SIZE,
        "queue_size"
    );

    // **Ca âm**: thiết bị không báo VERSION_1 ⇒ `Unsupported`, không PANIC.
    let bus = FakeBus::new(RngHook::new(Fill::Random));
    let mut dma = bus.dma(DMA_PA, ARENA_BYTES);
    let mut bus = bus;
    let transport = bus.transport(VENDOR_VIRTIO, VIRTIO_RNG_MODERN, BAR_INDEX);
    let rng = Rng::new();
    assert_eq!(
        init(&rng, &mut bus, &transport, &mut dma),
        Err(RngsrvError::Unsupported)
    );
}

/// **Ca âm**: thiết bị **từ chối** `FEATURES_OK` (gỡ bit 3) ⇒ `Unsupported` — dừng trước queue.
#[test]
fn thieu_version1_hoac_tu_choi_features_ok() {
    let bus = FakeBus::new(RngHook::new(Fill::Random));
    bus.set_features(FEATURES);
    bus.refuse_features_ok();
    let mut dma = bus.dma(DMA_PA, ARENA_BYTES);
    let mut bus = bus;
    let transport = bus.transport(VENDOR_VIRTIO, VIRTIO_RNG_MODERN, BAR_INDEX);
    let rng = Rng::new();
    assert_eq!(
        init(&rng, &mut bus, &transport, &mut dma),
        Err(RngsrvError::Unsupported)
    );
    assert_eq!(bus.faults(), 0);
}

// =============================================================================================
// Nhóm 5 — dây endpoint nội bộ (`wire`)
// =============================================================================================

/// `encode_request`/`decode_request` + `encode_reply`/`decode_reply` round-trip 32 B và 64 B;
/// reply lỗi chỉ một word; request hỏng bị từ chối (không đoán field thiếu).
#[test]
fn wire_request_reply_roundtrip_32_va_64() {
    for len in [MIN_BYTES, 33, 48, MAX_BYTES] {
        let (info, mrs) = encode_request(len);
        assert_eq!(decode_request(info, mrs[0]), Ok(len), "len = {len}");
        assert_eq!(mrs[1..], [0, 0, 0]);
    }
    // Request hỏng: ngoài [MIN, MAX], label lạ, caps khác 0, length khác 1.
    assert_eq!(
        decode_request(encode_request(16).0, 16),
        Err(STATUS_INVALID_ARGUMENT)
    );
    assert_eq!(
        decode_request(encode_request(65).0, 65),
        Err(STATUS_INVALID_ARGUMENT)
    );
    let (info, _) = encode_request(32);
    assert_eq!(
        decode_request(info | (1u64 << 19), 32),
        Err(STATUS_INVALID_ARGUMENT),
        "bit reply trên request là sai"
    );
    assert_eq!(
        decode_request(info | (1u64 << 20), 32),
        Err(STATUS_INVALID_ARGUMENT),
        "caps != 0 là sai"
    );

    // Reply thành công 64 B: 16 B inline + 48 B qua 6 word IPC buffer.
    let mut pattern = [0u8; MAX_BYTES as usize];
    for (index, byte) in pattern.iter_mut().enumerate() {
        *byte = (index as u8).wrapping_mul(31).wrapping_add(7);
    }
    let reply = encode_reply(&pattern);
    assert_eq!(reply.words(), 2 + 2 + 6);
    assert_eq!(reply.extra_words(), 6);
    let (status, len, bytes) =
        decode_reply(reply.info, reply.mrs, &reply.extra).expect("decode reply 64");
    assert_eq!((status, len), (STATUS_OK, 64));
    assert_eq!(&bytes[..len], &pattern[..]);

    // Reply 32 B: 16 B inline + 16 B qua 2 word.
    let reply = encode_reply(&pattern[..MIN_BYTES as usize]);
    assert_eq!(reply.words(), 2 + 2 + 2);
    let (status, len, bytes) =
        decode_reply(reply.info, reply.mrs, &reply.extra).expect("decode reply 32");
    assert_eq!((status, len), (STATUS_OK, 32));
    assert_eq!(&bytes[..len], &pattern[..32]);

    // Reply lỗi: một word, `decode_reply` trả **đúng** mã.
    let reply = encode_error(STATUS_TIMEOUT);
    assert_eq!(reply.words(), 1);
    assert_eq!(
        decode_reply(reply.info, reply.mrs, &reply.extra),
        Err(STATUS_TIMEOUT)
    );
    // Reply thành công nhưng `length` lệch số word cần ⇒ từ chối, không đọc rác.
    let reply = encode_reply(&pattern[..32]);
    let bad_info = reply.info.wrapping_add(1u64 << 28);
    assert_eq!(
        decode_reply(bad_info, reply.mrs, &reply.extra),
        Err(STATUS_INVALID_ARGUMENT)
    );
    // Độ dài ngoài khoảng ⇒ `encode_reply` đóng thành lỗi, không trả reply dị dạng.
    let rejected = encode_reply(&[0u8; 8]);
    assert_eq!(
        decode_reply(rejected.info, rejected.mrs, &rejected.extra),
        Err(STATUS_INVALID_ARGUMENT)
    );
}

/// `serve_read`: nguồn giả đúng ⇒ reply giải mã được **đúng byte**; nguồn trả lỗi ⇒ đúng mã;
/// nguồn trả **ngắn** ⇒ `IllegalOperation`; request hỏng ⇒ **không gọi** nguồn.
#[test]
fn serve_read_tu_nguon_gia() {
    let (info, mrs) = encode_request(MAX_BYTES);
    let reply = serve_read(info, mrs[0], |buf| {
        assert_eq!(buf.len(), MAX_BYTES as usize);
        for (index, byte) in buf.iter_mut().enumerate() {
            *byte = (index as u8).wrapping_add(0x40);
        }
        Ok(MAX_BYTES as usize)
    });
    let (status, len, bytes) = decode_reply(reply.info, reply.mrs, &reply.extra).expect("reply OK");
    assert_eq!((status, len), (STATUS_OK, MAX_BYTES as usize));
    for (index, byte) in bytes[..len].iter().enumerate() {
        assert_eq!(*byte, (index as u8).wrapping_add(0x40));
    }

    // Nguồn lỗi (thiết bị/vắng rngsrv): giữ **nguyên** mã ABI trong reply.
    let reply = serve_read(info, mrs[0], |_| {
        Err(vifast_rngsrv::wire::STATUS_NOT_SUPPORTED)
    });
    assert_eq!(
        decode_reply(reply.info, reply.mrs, &reply.extra),
        Err(vifast_rngsrv::wire::STATUS_NOT_SUPPORTED)
    );

    // Nguồn trả ngắn ⇒ không trả nửa mẫu.
    let reply = serve_read(info, mrs[0], |_| Ok(16));
    assert_eq!(
        decode_reply(reply.info, reply.mrs, &reply.extra),
        Err(STATUS_SHORT)
    );

    // Request hỏng: nguồn **không** được gọi (0 byte rác nào bị đọc).
    let called = std::cell::Cell::new(false);
    let reply = serve_read(info, 16, |_| {
        called.set(true);
        Ok(0)
    });
    assert!(!called.get(), "request sai không được chạm nguồn entropy");
    assert_eq!(
        decode_reply(reply.info, reply.mrs, &reply.extra),
        Err(STATUS_INVALID_ARGUMENT)
    );
}

/// Đăng ký tên `rng` bằng **codec của `vifast-idl`** (`ns.vidl`) — không tự chép layout
/// `bytes16`; `register` mang đúng 1 cap (`cap ep endpoint`).
#[test]
fn ns_dang_ky_ten_rng() {
    let (info, mrs) = ns_register();
    assert_eq!(SVC_NAME, *b"rng\0\0\0\0\0\0\0\0\0\0\0\0\0");
    assert_eq!(SVC_NAME_LEN, 3);
    let caps = ((info >> vifast_idl::ns::INFO_CAPS_SHIFT) & 0x7) as u32;
    assert_eq!(caps, 1, "register mang cap Endpoint");
    let request =
        vifast_idl::ns::decode(vifast_idl::ns::METHOD_REGISTER, 3, &mrs).expect("decode register");
    assert_eq!(
        request,
        vifast_idl::ns::Request::Register {
            name: SVC_NAME,
            len: SVC_NAME_LEN,
        }
    );
}

// =============================================================================================
// Nhóm 6 — BRIDGE: BAR + attach 18 ⇒ PA + invocation
// =============================================================================================

/// `bar_region` cắt cửa sổ BAR **bên trong** Frame Device đã claim; BAR trước/vượt Frame hoặc cỡ
/// 0 ⇒ `NotSupported` (fail-closed, không đọc ngoài vùng đã map).
#[test]
fn bar_region_cat_dung_cua_so() {
    #[repr(align(4096))]
    struct Window([u8; 0x4000]);

    let bar_base = 0x4000_0000u64;
    let window = Window([0u8; 0x4000]);
    let va = window.0.as_ptr() as u64;
    assert_eq!(va % 4096, 0, "bộ đệm host phải căn trang");
    let claimed = Claimed {
        pa: bar_base,
        va,
        frame_slot: 7,
        size_bits: SIZE_BITS_2M,
    };
    let region = bar_region(&claimed, bar_base, 0x4000).expect("BAR nằm trong Frame 2 MiB");
    assert_eq!(region.base(), va as usize);
    assert_eq!(region.len(), 0x4000);
    assert_eq!(MAX_BAR_BYTES, 2 << 20);

    // BAR **trước** Frame, **vượt** Frame, hoặc cỡ 0 ⇒ đóng.
    assert_eq!(
        bar_region(&claimed, bar_base - 0x1000, 0x4000),
        Err(RngsrvError::NotSupported)
    );
    assert_eq!(
        bar_region(&claimed, bar_base + MAX_BAR_BYTES - 0x1000, 0x4000),
        Err(RngsrvError::NotSupported)
    );
    assert_eq!(
        bar_region(&claimed, bar_base, 0),
        Err(RngsrvError::NotSupported)
    );
    // `size_bits` vô lý (≥ 64) ⇒ đóng, không panic.
    let bad = Claimed {
        pa: bar_base,
        va,
        frame_slot: 7,
        size_bits: 64,
    };
    assert_eq!(
        bar_region(&bad, bar_base, 0x4000),
        Err(RngsrvError::NotSupported)
    );
}

/// `IOSpace.Attach` trả `NotSupported (18)` ⇒ `Ok(None)` (vắng IOMMU là **đường bình thường**,
/// `IOVA = PA`); `domain` khác `18` thật ⇒ `Some(domain)`; chuỗi invocation đúng thứ tự.
#[test]
fn attach_18_la_duong_pa() {
    let caps = BootCaps::new(35, 36, 37, 38, 39);
    let address = bdf();

    // Vắng IOMMU: `Retype(IOSpace, 0)` rồi `Attach` trả 18.
    let mut inv = FakeInvoke::new(vec![Ok((0, 9)), Err(18)]);
    assert_eq!(
        accept_attach(&mut inv, &caps, address, 9),
        Ok(None),
        "18 ⇒ đường PA, không phải lỗi"
    );
    assert_eq!(inv.calls.len(), 2);
    assert_eq!(inv.calls[0], (36, RETYPE, [9, 14, 0, 0]));
    assert_eq!(inv.calls[1], (9, ATTACH, [address.encode(), 0, 0, 0]));

    // Có IOMMU: trả `domain` (chẩn đoán; driver vẫn dùng PA).
    let mut inv = FakeInvoke::new(vec![Ok((0, 9)), Ok((0, 2))]);
    assert_eq!(accept_attach(&mut inv, &caps, address, 9), Ok(Some(2)));
}

/// `retype_frame` gọi `Untyped.Retype(ram_untyped, Frame, 12, 0)` với **id Frame lấy từ spec**
/// (`vifast_abi::CORE_OBJECTS`, không hardcode 11) và trả ô đích kernel báo.
#[test]
fn retype_frame_dung_invocation() {
    use vifast_rngsrv::retype_frame;

    let mut inv = FakeInvoke::new(vec![Ok((0, 5))]);
    assert_eq!(retype_frame(&mut inv, 36, 2), Ok(5));
    assert_eq!(inv.calls.len(), 1);
    assert_eq!(
        inv.calls[0],
        (36, RETYPE, [2, 11, 12, 0]),
        "Frame = 11, size_bits = 12 (4 KiB) — từ spec"
    );

    // Kernel từ chối ⇒ giữ **mã ABI gốc** (18 = NotSupported) để evidence in được `err=18`.
    let mut inv = FakeInvoke::new(vec![Err(18)]);
    let error = retype_frame(&mut inv, 36, 2).expect_err("kernel từ chối");
    assert_eq!(
        error,
        RngsrvError::Abi(vifast_pcidrv::error::DriverError::NotSupported)
    );
    assert_eq!(error.abi_code(), Some(18));
}
