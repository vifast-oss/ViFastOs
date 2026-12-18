// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-423c`** — host test của `vifast-inputsrv` (T0, `D2-05`).
//!
//! # Vì sao kiểm được **không** cần QEMU
//!
//! `InputSrv` chạy trên hai trait `MmioBus`/`DmaPool`; ở đây cài bằng **mô hình thiết bị của
//! `KT-420g`** (`vifast_virtio_u::fake::{FakeBus, FakeDma, FakeLayout}`) — **không** chép lại mô
//! hình thanh ghi/ring. Hai thứ **tự viết trong tệp này**:
//!
//! * [`InputModel`] — `DeviceHooks` của **virtio-input**: bơm chuỗi `virtio_input_event` 8 B vào
//!   queue `event`, ghi nhận sự kiện LED driver gửi trên queue `status`, và có một cờ
//!   `wrong_len` để giả lập thiết bị báo `used->len ≠ 8` (ca âm bắt buộc);
//! * [`CfgBus`] — `MmioBus` bọc `FakeBus` và cài **device config ghi được** (`select`/`subsel` rồi
//!   đọc lại header + union) đúng §5.8.4. `FakeBus` của `KT-420g` phục vụ device config **chỉ
//!   đọc** (net/blk/gpu không cần ghi), nên nếu thiếu lớp này driver **không thể** kiểm trait
//!   `select`/`subsel` — và đó đúng là thứ dễ sai nhất của virtio-input.
//!
//! # Phủ (≥ 8 ca của `KT-423c`)
//!
//! | # | Ca | Bất biến |
//! |---|---|---|
//! | 1 | phím `A` + Shift ⇒ `term.get` trả `A` | bảng ASCII + `term.vidl` status word |
//! | 2 | chuột `REL_X`/`REL_Y` + `BTN_LEFT` ⇒ SGR | giải mã `EV_REL` + `EV_SYN/SYN_REPORT` |
//! | 3 | `EV_SYN` rỗng | không sinh byte, không lỗi |
//! | 4 | `used->len = 4` | đếm `len_mismatch`, **arm lại**, sự kiện sau vẫn nhận |
//! | 5 | queue rỗng | `Poll::NoInput`, 0 lỗi |
//! | 6 | device id/class sai | `dev::find` ⇒ `NotFound` (không đoán BDF) |
//! | 7 | hai queue **khác cỡ** | `event=16`, `status=8`, doorbell đúng từng queue |
//! | 8 | LED qua queue `status` | `EV_LED` đúng type/code/value, hoàn tất được thu |
//! | 9 | `select` lệch (view **khác** `(0,0,0)`) | `init` fail-closed `Stage("config_select")` |
//! | 9b | `virtio-keyboard` thật: **không** có `EV_BITS(EV_REL/EV_ABS)` | `init` **xanh**, bitmap vắng ⇒ cờ `false` |
//! | 10 | `term.vidl`/`ns.vidl` | status word, reply, `register` tên `input`, `ns_ep = 28` |
//! | 11 | chuỗi PCI + `Attach` tuỳ chọn | `Retype(Frame,21)`/`GetAddress`/`Map` + `18 ⇒ None` |

use std::collections::VecDeque;

use vifast_inputsrv::dev::{self, DmaMint, Layout};
use vifast_inputsrv::drv::{self, InputReport, InputSrv, LedState, Poll};
use vifast_inputsrv::term::{self, TermIn};
use vifast_inputsrv::{
    SpinClock, SrvError, DMA_FRAME_BYTES, INPUT_CLASS, VIRTIO_INPUT_KEYBOARD_MODERN_ONLY,
};
use vifast_pcidrv::cap::BootCaps;
use vifast_pcidrv::claim::{Claimed, BAR_FLAGS};
use vifast_pcidrv::invoke::{Invoke, GET_ADDRESS, MAP, RETYPE};
use vifast_pcidrv::scan::Bdf;
use vifast_pcidrv::{DriverError, Ecam};
use vifast_user_abi::dma::{DmaError, DmaRegion};
use vifast_user_abi::mmio::MmioRegion;
use vifast_user_abi::page::Frame;
use vifast_virtio::input::{
    InputEvent, CFG_EV_BITS, CFG_ID_DEVIDS, CFG_ID_NAME, EVENT_BYTES, KEY_A, KEY_ENTER,
    KEY_LEFTALT, KEY_LEFTCTRL, KEY_LEFTSHIFT, KEY_UP, SYN_REPORT,
};
use vifast_virtio::mmio::MmioBus;
use vifast_virtio::pci::{BarKind, CapType, VirtioCap, VirtioCaps};
use vifast_virtio::pcibus::PciReport;
use vifast_virtio_u::fake::{DeviceHooks, FakeBus, FakeDma, FakeLayout, Part};

use vifast_inputsrv::drv::{EV_ABS, EV_KEY, EV_REL, EV_SYN};

/// PA gốc của "RAM" DMA giả — căn trang (khung `Retype(Frame,21)` trên ảnh thật).
const BASE_PA: u64 = 0x8000_0000;
/// Pool DMA = đúng một trang 4 KiB (ring + đệm của cả hai queue).
const POOL_BYTES: usize = 4096;
/// BAR index của virtio-pci modern (BAR4 64-bit).
const BAR_INDEX: u8 = 4;
/// Cỡ cửa sổ ECAM 2 MiB (bằng `dev::ECAM_BYTES`).
const ECAM_BYTES: usize = 2 << 20;
/// Giới hạn vòng poll của test — đủ cho mô hình trả lời ngay, nhưng hữu hạn.
const SPIN_LIMIT: u64 = 4_096;

// ---------------------------------------------------------------------------------------------
// Mô hình thiết bị: virtio-input (event queue bơm sự kiện; status queue nhận LED)
// ---------------------------------------------------------------------------------------------

/// `DeviceHooks` của virtio-input — **tự viết trong test** (rig `fake` chỉ có net/blk/gpu).
///
/// * queue `event` (0): lấy sự kiện kế tiếp trong [`Self::pending`] chép vào đệm 8 B mà driver đã
///   arm; `None` ⇒ **hoãn** (mô phỏng thiết bị chưa có dữ liệu — `FakeDma` giữ nguyên entry).
/// * queue `status` (1): ghi lại đúng 8 byte driver gửi (sự kiện `EV_LED`) rồi hoàn tất ngay.
#[derive(Default)]
struct InputModel {
    /// Sự kiện chờ bơm (mỗi `[u8; 8]` là một `virtio_input_event` đã encode).
    pending: VecDeque<[u8; EVENT_BYTES]>,
    /// Giả lập `used->len` sai: `Some(4)` ⇒ thiết bị báo 4 byte (ca âm).
    wrong_len: Option<u32>,
    /// Sự kiện LED driver đã gửi trên queue `status`, theo thứ tự.
    leds: Vec<[u8; EVENT_BYTES]>,
    /// `true` ⇔ **hoãn** phục vụ queue `status` (thiết bị chậm): descriptor dồn lại trong ring —
    /// dùng để chứng minh mỗi descriptor LED trỏ vào **đệm riêng**.
    defer_leds: bool,
}

impl InputModel {
    /// Mô hình rỗng.
    fn new() -> Self {
        Self::default()
    }

    /// Xếp **một** sự kiện vào hàng đợi bơm.
    fn push(&mut self, event: InputEvent) {
        self.pending.push_back(event.encode());
    }

    /// Xếp nhiều sự kiện (một lô `sendkey` của QEMU là 5–6 sự kiện).
    fn push_all(&mut self, events: &[InputEvent]) {
        for event in events {
            self.push(*event);
        }
    }

    /// `(type, code, value)` của sự kiện LED thứ `index` driver đã gửi.
    fn led(&self, index: usize) -> Option<(u16, u16, u32)> {
        let raw = self.leds.get(index)?;
        Some((
            u16::from_le_bytes([raw[0], raw[1]]),
            u16::from_le_bytes([raw[2], raw[3]]),
            u32::from_le_bytes([raw[4], raw[5], raw[6], raw[7]]),
        ))
    }
}

impl DeviceHooks for InputModel {
    fn serve(&mut self, queue: u16, mem: &mut [u8], parts: &[Part]) -> Option<u32> {
        if queue == 0 {
            let event = self.pending.pop_front()?;
            let part = *parts.iter().find(|part| part.device_writes)?;
            if part.len < EVENT_BYTES || part.off + EVENT_BYTES > mem.len() {
                return None;
            }
            mem[part.off..part.off + EVENT_BYTES].copy_from_slice(&event);
            Some(self.wrong_len.unwrap_or(EVENT_BYTES as u32))
        } else {
            if self.defer_leds {
                return None;
            }
            let part = *parts.first()?;
            if part.len < EVENT_BYTES || part.off + EVENT_BYTES > mem.len() {
                return None;
            }
            let mut raw = [0u8; EVENT_BYTES];
            raw.copy_from_slice(&mem[part.off..part.off + EVENT_BYTES]);
            self.leds.push(raw);
            Some(0)
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Device config **ghi được** (select/subsel) — phần `FakeBus` không phục vụ (net/blk/gpu)
// ---------------------------------------------------------------------------------------------

/// Một "view" của `virtio_input_config`: cặp `(select, subsel)` + union.
struct ConfigView {
    select: u8,
    subsel: u8,
    payload: Vec<u8>,
}

/// Mô hình union `virtio_input_config` (8 B header + 128 B union) + trạng thái `select`.
struct ConfigModel {
    views: Vec<ConfigView>,
    select: u8,
    subsel: u8,
    /// `true` ⇔ thiết bị **echo lại** `select`/`subsel` đã ghi (hành vi QEMU thật); `false` ⇒ ca
    /// âm "thiết bị trả view khác" (driver phải fail-closed).
    echo: bool,
}

/// Cỡ cửa sổ device config driver đọc (`virtio_input_config` = 8 + 128).
const CFG_WINDOW: usize = 8 + 128;

impl ConfigModel {
    /// Cấu hình **đúng** của một `virtio-keyboard` kiểu QEMU: tên, devids, `EV_BITS` cho
    /// `EV_KEY`/`EV_REL`/`EV_ABS`.
    fn keyboard() -> Self {
        // `EV_BITS(EV_KEY)`: phím ASCII + Shift + phím điều hướng + nút chuột (BTN_LEFT/RIGHT).
        let mut keys = vec![0u8; 96]; // mã tới 0x2ff (BTN_LEFT = 0x110) ⇒ 96 B
        for code in [
            KEY_A,
            KEY_ENTER,
            KEY_LEFTSHIFT,
            KEY_UP,
            term::KEY_LEFT,
            2,
            drv::BTN_LEFT,
            drv::BTN_RIGHT,
        ] {
            set_bit(&mut keys, code);
        }
        // `EV_BITS(EV_REL)`: REL_X/REL_Y/REL_WHEEL.
        let mut rel = vec![0u8; 8];
        for code in [drv::REL_X, drv::REL_Y, drv::REL_WHEEL] {
            set_bit(&mut rel, code);
        }
        // `EV_BITS(EV_ABS)`: ABS_X/ABS_Y (tablet).
        let mut abs = vec![0u8; 8];
        for code in [drv::ABS_X, drv::ABS_Y] {
            set_bit(&mut abs, code);
        }
        // `virtio_input_devids`: bustype/vendor/product/version (4 × __le16).
        let mut ids = vec![0u8; 8];
        ids[0..2].copy_from_slice(&0x06u16.to_le_bytes()); // BUS_VIRTIO
        ids[2..4].copy_from_slice(&0x1af4u16.to_le_bytes());
        ids[4..6].copy_from_slice(&VIRTIO_INPUT_KEYBOARD_MODERN_ONLY.to_le_bytes());
        ids[6..8].copy_from_slice(&1u16.to_le_bytes());
        Self {
            views: vec![
                ConfigView {
                    select: CFG_ID_NAME,
                    subsel: 0,
                    payload: b"QEMU Virtio Keyboard\0".to_vec(),
                },
                ConfigView {
                    select: CFG_ID_DEVIDS,
                    subsel: 0,
                    payload: ids,
                },
                ConfigView {
                    select: CFG_EV_BITS,
                    subsel: EV_KEY as u8,
                    payload: keys,
                },
                ConfigView {
                    select: CFG_EV_BITS,
                    subsel: EV_REL as u8,
                    payload: rel,
                },
                ConfigView {
                    select: CFG_EV_BITS,
                    subsel: EV_ABS as u8,
                    payload: abs,
                },
            ],
            select: 0,
            subsel: 0,
            echo: true,
        }
    }

    /// Bỏ một view (mô phỏng `virtio-keyboard` thật: **không** có `EV_REL`/`EV_ABS`).
    fn without(mut self, select: u8, subsel: u8) -> Self {
        self.views
            .retain(|view| !(view.select == select && view.subsel == subsel));
        self
    }

    /// View khớp `(select, subsel)` hiện tại.
    fn view(&self) -> Option<&ConfigView> {
        self.views
            .iter()
            .find(|view| view.select == self.select && view.subsel == self.subsel)
    }

    /// Byte thứ `offset` của `virtio_input_config` **như thiết bị trả**.
    fn byte(&self, offset: usize) -> u8 {
        if offset >= CFG_WINDOW {
            return 0;
        }
        let view = self.view();
        if offset < 8 {
            // **QEMU thật** (`hw/input/virtio-input.c`): view **vắng** ⇒ `memset(config, 0)` —
            // header `(0, 0, 0)`, không echo `select`/`subsel` đã ghi. `virtio-keyboard` không có
            // `EV_BITS(EV_REL)`/`EV_BITS(EV_ABS)` nên đây là đường **thường gặp**, không phải lỗi.
            let size = view.map(|view| view.payload.len() as u8).unwrap_or(0);
            return match offset {
                0 => {
                    if view.is_none() {
                        0
                    } else if self.echo {
                        self.select
                    } else {
                        // Ca âm: trả `select` **khác** cái đã ghi (§5.8.4 nói thiết bị phải echo).
                        self.select.wrapping_add(1)
                    }
                }
                1 => {
                    if view.is_none() {
                        0
                    } else {
                        self.subsel
                    }
                }
                2 => size,
                _ => 0, // 5 byte `reserved`
            };
        }
        view.and_then(|view| view.payload.get(offset - 8).copied())
            .unwrap_or(0)
    }
}

/// **Bus bọc** `FakeBus`: chặn cửa sổ device config để cài `select`/`subsel` **ghi được**.
struct CfgBus<H: DeviceHooks> {
    inner: FakeBus<H>,
    cfg: ConfigModel,
    device_cfg: u64,
}

impl<H: DeviceHooks> CfgBus<H> {
    /// Bọc bus giả; cửa sổ device config lấy **từ layout của chính nó** (một nguồn).
    fn new(inner: FakeBus<H>) -> Self {
        let device_cfg = inner.layout().device_cfg;
        Self {
            inner,
            cfg: ConfigModel::keyboard(),
            device_cfg,
        }
    }

    /// Đặt `device_features` (bit 32 = `VIRTIO_F_VERSION_1`).
    fn set_features(&self, features: u64) {
        self.inner.set_features(features);
    }

    /// Đặt `num_queues` thiết bị báo.
    fn set_num_queues(&self, num_queues: u16) {
        self.inner.set_num_queues(num_queues);
    }

    /// Đặt `queue_size` tối đa.
    fn set_queue_size_max(&self, size: u16) {
        self.inner.set_queue_size_max(size);
    }

    /// Số doorbell đã nhận.
    fn doorbells(&self) -> u32 {
        self.inner.doorbells()
    }

    /// Queue của doorbell cuối.
    fn last_notify(&self) -> Option<u16> {
        self.inner.last_notify()
    }

    /// Số truy cập bus bị từ chối (phải 0).
    fn faults(&self) -> u32 {
        self.inner.faults()
    }

    /// Truy cập hook mô hình khi không có `FakeDma` trong tay.
    fn with_hook<R>(&self, f: impl FnOnce(&mut H) -> R) -> R {
        self.inner.with_hook(f)
    }

    /// Dựng RAM DMA dùng chung mô hình.
    fn dma(&self, base_pa: u64, bytes: usize) -> FakeDma<H> {
        self.inner.dma(base_pa, bytes)
    }

    /// Bật/tắt echo `select`/`subsel` (ca âm `config_select`).
    fn set_echo(&mut self, echo: bool) {
        self.cfg.echo = echo;
    }

    /// Thay **toàn bộ** mô hình device config (vd bàn phím QEMU **không** có `EV_REL`/`EV_ABS`).
    fn set_config_model(&mut self, cfg: ConfigModel) {
        self.cfg = cfg;
    }
}

impl<H: DeviceHooks> MmioBus for CfgBus<H> {
    fn read8(&self, addr: u64) -> u8 {
        if let Some(off) = addr.checked_sub(self.device_cfg) {
            let off = off as usize;
            if off < CFG_WINDOW {
                return self.cfg.byte(off);
            }
        }
        self.inner.read8(addr)
    }

    fn read16(&self, addr: u64) -> u16 {
        self.inner.read16(addr)
    }

    fn read32(&self, addr: u64) -> u32 {
        self.inner.read32(addr)
    }

    fn write8(&mut self, addr: u64, value: u8) {
        if let Some(off) = addr.checked_sub(self.device_cfg) {
            match off {
                0 => {
                    self.cfg.select = value;
                    return;
                }
                1 => {
                    self.cfg.subsel = value;
                    return;
                }
                _ => return,
            }
        }
        self.inner.write8(addr, value);
    }

    fn write16(&mut self, addr: u64, value: u16) {
        self.inner.write16(addr, value);
    }

    fn write32(&mut self, addr: u64, value: u32) {
        self.inner.write32(addr, value);
    }

    fn write64(&mut self, addr: u64, value: u64) {
        self.inner.write64(addr, value);
    }

    fn fence(&self) {
        self.inner.fence();
    }

    fn notify(&mut self, addr: u64, queue: u16) {
        self.inner.notify(addr, queue);
    }
}

/// Bật bit `code` trong bitmap `EV_BITS` (little-endian bit order).
fn set_bit(bitmap: &mut [u8], code: u16) {
    let index = (code / 8) as usize;
    if index < bitmap.len() {
        bitmap[index] |= 1 << (code % 8);
    }
}

// ---------------------------------------------------------------------------------------------
// Rig: FakeBus + CfgBus + FakeDma + InputSrv
// ---------------------------------------------------------------------------------------------

/// `PciReport` của một virtio-keyboard trên `layout` — mọi số **đo từ layout**, không chép.
fn pci_report(layout: FakeLayout) -> PciReport {
    PciReport {
        access: 1,
        ecam_base: 0,
        functions_seen: 1,
        bus: 0,
        dev: 6,
        func: 0,
        vendor: 0x1af4,
        device: VIRTIO_INPUT_KEYBOARD_MODERN_ONLY,
        class: INPUT_CLASS,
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
            common: cap(CapType::Common, 0x0000, 0x40),
            notify: cap(CapType::Notify, 0x1000, 0x100),
            isr: cap(CapType::Isr, 0x3000, 0x10),
            device: cap(CapType::Device, 0x2000, 0x80),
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

/// Capability virtio của `layout` (offset trong BAR).
const fn cap(kind: CapType, offset: u32, length: u32) -> VirtioCap {
    VirtioCap {
        cap_type: kind,
        bar: BAR_INDEX,
        offset,
        length,
    }
}

/// Bus giả có feature/`num_queues`/`queue_size` đúng của virtio-keyboard QEMU.
fn base_bus(model: InputModel) -> CfgBus<InputModel> {
    let bus = CfgBus::new(FakeBus::with_layout(model, FakeLayout::default()));
    bus.set_features(1u64 << 32); // chỉ VIRTIO_F_VERSION_1
    bus.set_num_queues(2);
    bus.set_queue_size_max(16);
    bus
}

/// Một "phiên" driver đã init: bus + DMA + driver + report.
struct Rig {
    bus: CfgBus<InputModel>,
    dma: FakeDma<InputModel>,
    srv: InputSrv,
    report: InputReport,
}

impl Rig {
    /// Rig đầy đủ trên mô hình `model`.
    fn new(model: InputModel) -> Self {
        let bus = base_bus(model);
        Rig::from_bus(bus)
    }

    /// Rig từ bus đã cấu hình (dùng cho ca âm cần lệch `select`/feature).
    fn from_bus(bus: CfgBus<InputModel>) -> Self {
        let mut bus = bus;
        let report_pci = pci_report(FakeLayout::default());
        let mut dma = bus.dma(BASE_PA, POOL_BYTES);
        let mut srv = InputSrv::new();
        let report = srv
            .init(&mut bus, &mut dma, &report_pci)
            .expect("InputSrv::init trên rig");
        Self {
            bus,
            dma,
            srv,
            report,
        }
    }

    /// Bơm `events` vào hàng đợi của thiết bị.
    fn pump(&mut self, events: &[InputEvent]) {
        self.bus.with_hook(|model| model.push_all(events));
    }

    /// Bơm + nhận đúng `events.len()` sự kiện, trả về theo thứ tự.
    fn drain(&mut self, events: &[InputEvent]) -> Vec<InputEvent> {
        self.pump(events);
        let mut out = Vec::new();
        for _ in 0..events.len() {
            match self.srv.poll(&mut self.bus, &mut self.dma) {
                Poll::Event(event) => out.push(event),
                Poll::NoInput => break,
            }
        }
        out
    }
}

// ---------------------------------------------------------------------------------------------
// 1. Bàn phím: Shift + A ⇒ 'A' qua `term.get`
// ---------------------------------------------------------------------------------------------

#[test]
fn phim_a_shift_ra_byte_va_term_get() {
    let mut rig = Rig::new(InputModel::new());
    // Hai queue **khác cỡ** (16 và 8) — topology QEMU thật (`num_queues = 2`).
    assert_eq!(rig.report.num_queues, 2);
    assert_eq!(rig.report.event_queue_size, 16);
    assert_eq!(rig.report.status_queue_size, 8);
    assert_eq!(rig.report.armed, 16, "arm đủ 16 đệm trước khi notify");
    assert_eq!(rig.srv.published(), 16);
    assert_eq!(
        rig.report.name(),
        "QEMU Virtio Keyboard",
        "tên đọc từ device config (đã bỏ NUL cuối)"
    );
    assert!(rig.report.key_a_supported, "EV_BITS(EV_KEY) bật KEY_A");
    assert_eq!(rig.report.devids.product, VIRTIO_INPUT_KEYBOARD_MODERN_ONLY);
    assert_eq!(
        rig.report.devids.bustype, 0x06,
        "bustype = BUS_VIRTIO (đọc từ config)"
    );
    assert_eq!(
        rig.report.status & 0x0F,
        0x0F,
        "ACK|DRIVER|FEATURES_OK|DRIVER_OK"
    );
    assert_eq!(rig.bus.faults(), 0, "0 truy cập bus bị từ chối");
    assert_eq!(rig.dma.faults(), 0, "0 truy cập DMA bị từ chối");

    // Một lô `sendkey shift-a` của QEMU: Shift↓ A↓ A↑ Shift↑ SYN.
    let batch = [
        InputEvent::new(EV_KEY, KEY_LEFTSHIFT, 1),
        InputEvent::new(EV_KEY, KEY_A, 1),
        InputEvent::new(EV_KEY, KEY_A, 0),
        InputEvent::new(EV_KEY, KEY_LEFTSHIFT, 0),
        InputEvent::new(EV_SYN, SYN_REPORT, 0),
    ];
    let events = rig.drain(&batch);
    assert_eq!(events.len(), batch.len(), "nhận đủ cả lô (16 đệm)");

    let mut term = TermIn::new();
    let mut written = 0usize;
    for event in events {
        written += term.feed(event);
    }
    assert_eq!(written, 1, "Shift+A chỉ sinh **một** byte");
    let mut out = [0u8; 8];
    let (status, info, mr) = term.serve_get(8, &mut out);
    assert_eq!(status, term::status_ok(1), "status = OK | (1 << 8)");
    assert_eq!(out[0], b'A', "Shift đang giữ ⇒ chữ HOA");
    assert_eq!(
        vifast_idl::term::decode_get_reply(
            term::label_of_info(info),
            term::length_of_info(info),
            &mr
        ),
        Some(status),
        "reply `term.get` giải mã ngược đúng status word"
    );
    assert_eq!(term.pending(), 0);

    let stats = rig.srv.stats();
    assert_eq!(stats.events, 5);
    assert_eq!(stats.syncs, 1);
    assert_eq!(stats.key_downs, 2);
    assert_eq!(stats.key_ups, 2);
    assert_eq!(stats.errors, 0);
    assert_eq!(stats.len_mismatch, 0);
    assert_eq!(stats.id_mismatch, 0);
}

// ---------------------------------------------------------------------------------------------
// 2. Chuột: REL_X/REL_Y + BTN_LEFT ⇒ báo cáo SGR theo `SYN_REPORT`
// ---------------------------------------------------------------------------------------------

#[test]
fn chuot_dx_dy_va_btn_sgr() {
    let mut rig = Rig::new(InputModel::new());
    let (x0, y0) = (40u16, 12u16); // lưới 80×24, con trỏ giữa
    let batch = [
        InputEvent::new(EV_REL, drv::REL_X, 3),
        InputEvent::new(EV_REL, drv::REL_Y, 2),
        InputEvent::new(EV_SYN, SYN_REPORT, 0),
        InputEvent::new(EV_KEY, drv::BTN_LEFT, 1),
        InputEvent::new(EV_SYN, SYN_REPORT, 0),
        InputEvent::new(EV_KEY, drv::BTN_LEFT, 0),
        InputEvent::new(EV_SYN, SYN_REPORT, 0),
    ];
    let events = rig.drain(&batch);
    assert_eq!(events.len(), batch.len());

    let mut term = TermIn::new();
    let mut written = 0usize;
    for event in events {
        written += term.feed(event);
    }
    assert_eq!(
        term.cursor(),
        (x0 + 3, y0 + 2),
        "REL dx/dy áp dụng đúng một lần"
    );
    assert_eq!(term.buttons(), 0, "nhả nút trái ⇒ 0");
    assert_eq!(term.reports(), 3, "ba báo cáo: di chuyển, nhấn, nhả");
    assert_eq!(written, term.pending());

    let mut out = [0u8; 128];
    let status = term.get(out.len(), &mut out);
    let count = ((status >> 8) & 0xFF) as usize;
    assert_eq!(status & 0xFF, term::TERM_OK);
    let text = core::str::from_utf8(&out[..count]).expect("SGR là ASCII");
    // Di chuyển: `b = 32` (không nút đang giữ) + toạ độ sau khi cộng dx/dy.
    assert!(
        text.contains("\u{1b}[<35;43;14M"),
        "báo cáo di chuyển SGR (b = 32 + 3 = 35 khi không nút) đúng toạ độ: {text:?}"
    );
    // Nhấn trái: `b = 0`, kết thúc `M`; nhả trái: `b = 0`, kết thúc `m`.
    assert!(
        text.contains("\u{1b}[<0;43;14M"),
        "nhấn chuột trái: {text:?}"
    );
    assert!(
        text.contains("\u{1b}[<0;43;14m"),
        "nhả chuột trái: {text:?}"
    );
    let stats = rig.srv.stats();
    assert_eq!(stats.rel, 2);
    assert_eq!(stats.syncs, 3);
    assert_eq!(stats.key_downs, 1);
    assert_eq!(stats.key_ups, 1);
    assert_eq!(stats.errors, 0);
}

// ---------------------------------------------------------------------------------------------
// 2b. Tablet: EV_ABS tuyệt đối ⇒ SGR tại toạ độ đã scale (và clamp vào lưới)
// ---------------------------------------------------------------------------------------------

#[test]
fn tablet_abs_sinh_bao_cao_va_clamp() {
    let mut rig = Rig::new(InputModel::new());
    // (1) góc trên-trái: ABS = 0 ⇒ (1,1); (2) góc dưới-phải: 32767 ⇒ clamp (80,24).
    let batch = [
        InputEvent::new(EV_ABS, drv::ABS_X, 0),
        InputEvent::new(EV_ABS, drv::ABS_Y, 0),
        InputEvent::new(EV_SYN, SYN_REPORT, 0),
        InputEvent::new(EV_ABS, drv::ABS_X, term::ABS_MAX as u32),
        InputEvent::new(EV_ABS, drv::ABS_Y, term::ABS_MAX as u32),
        InputEvent::new(EV_SYN, SYN_REPORT, 0),
    ];
    let events = rig.drain(&batch);
    assert_eq!(events.len(), batch.len());
    let mut term = TermIn::new();
    for event in events {
        term.feed(event);
    }
    assert_eq!(term.cursor(), (term::GRID_COLS, term::GRID_ROWS));
    assert_eq!(term.reports(), 2, "hai lô ABS ⇒ hai báo cáo");
    let mut out = [0u8; 64];
    let status = term.get(out.len(), &mut out);
    let count = ((status >> 8) & 0xFF) as usize;
    let text = core::str::from_utf8(&out[..count]).expect("SGR ASCII");
    assert!(
        text.contains("\u{1b}[<35;1;1M"),
        "ABS 0 ⇒ góc trên-trái: {text:?}"
    );
    assert!(
        text.contains("\u{1b}[<35;80;24M"),
        "ABS max ⇒ clamp đúng lưới: {text:?}"
    );
    assert_eq!(rig.srv.stats().abs, 4);
    assert_eq!(rig.srv.stats().errors, 0);
}

// ---------------------------------------------------------------------------------------------
// 3. EV_SYN rỗng: không byte, không lỗi
// ---------------------------------------------------------------------------------------------

#[test]
fn syn_rong_khong_sinh_byte() {
    let mut rig = Rig::new(InputModel::new());
    let events = rig.drain(&[InputEvent::new(EV_SYN, SYN_REPORT, 0)]);
    assert_eq!(events.len(), 1);
    let mut term = TermIn::new();
    let mut written = 0;
    for event in events {
        written += term.feed(event);
    }
    assert_eq!(written, 0);
    assert_eq!(term.pending(), 0);
    assert_eq!(term.reports(), 0, "SYN rỗng không phát báo cáo chuột");
    let stats = rig.srv.stats();
    assert_eq!(stats.syncs, 1);
    assert_eq!(stats.errors, 0);

    // `term.get` khi chưa có byte ⇒ END (không phải lỗi, không chặn).
    let mut out = [0u8; 4];
    assert_eq!(term.get(4, &mut out), term::status_end());
    assert_eq!(term::status_end(), term::TERM_END);
}

// ---------------------------------------------------------------------------------------------
// 4. `used->len = 4`: đếm lỗi, arm lại, sự kiện sau vẫn nhận
// ---------------------------------------------------------------------------------------------

#[test]
fn event_sai_do_dai_dem_loi_va_arm_lai() {
    let mut rig = Rig::new(InputModel::new());
    let armed_after_init = rig.srv.published();
    rig.bus.with_hook(|model| model.wrong_len = Some(4));
    rig.pump(&[InputEvent::new(EV_KEY, KEY_A, 1)]);
    assert_eq!(
        rig.srv.poll(&mut rig.bus, &mut rig.dma),
        Poll::NoInput,
        "`used->len = 4` ⇒ không trả dữ liệu rác"
    );
    let stats = rig.srv.stats();
    assert_eq!(stats.len_mismatch, 1);
    assert_eq!(stats.errors, 1);
    assert_eq!(stats.events, 0);
    assert_eq!(
        rig.srv.published(),
        armed_after_init + 1,
        "descriptor vẫn được arm lại (nếu không, hàng đợi chết dần)"
    );

    // Thiết bị trả lời đúng trở lại ⇒ sự kiện sau vẫn nhận được.
    rig.bus.with_hook(|model| model.wrong_len = None);
    let events = rig.drain(&[InputEvent::new(EV_KEY, KEY_A, 1)]);
    assert_eq!(events.len(), 1);
    assert_eq!(rig.srv.stats().events, 1);
    assert_eq!(rig.bus.faults(), 0);
    assert_eq!(rig.dma.faults(), 0);
}

// ---------------------------------------------------------------------------------------------
// 5. Queue rỗng ⇒ NoInput
// ---------------------------------------------------------------------------------------------

#[test]
fn queue_rong_tra_no_input() {
    let mut rig = Rig::new(InputModel::new());
    assert_eq!(rig.srv.poll(&mut rig.bus, &mut rig.dma), Poll::NoInput);
    assert_eq!(rig.srv.poll(&mut rig.bus, &mut rig.dma), Poll::NoInput);
    let stats = rig.srv.stats();
    assert_eq!(stats.events, 0);
    assert_eq!(stats.errors, 0);
    assert_eq!(stats.timeouts, 0);
    assert_eq!(rig.dma.faults(), 0);

    // Poll **có trần**: hết ngân sách ⇒ NoInput + đếm `timeouts` (không treo).
    let mut clock = SpinClock::new(4);
    assert_eq!(
        rig.srv.poll_bounded(&mut rig.bus, &mut rig.dma, &mut clock),
        Poll::NoInput
    );
    assert_eq!(rig.srv.stats().timeouts, 1);
    assert!(clock.ticks() > 0, "đồng hồ tất định đã chạy");

    // Trần mặc định của rig: cũng dừng (không treo) và đếm thêm **một** lần hết hạn.
    let mut clock = SpinClock::new(SPIN_LIMIT);
    assert_eq!(
        rig.srv.poll_bounded(&mut rig.bus, &mut rig.dma, &mut clock),
        Poll::NoInput
    );
    assert_eq!(rig.srv.stats().timeouts, 2);
    assert!(clock.ticks() >= SPIN_LIMIT);
}

// ---------------------------------------------------------------------------------------------
// 6. `dev::find`: ids + class, BDF không hardcode; id/class sai ⇒ NotFound
// ---------------------------------------------------------------------------------------------

/// Bộ nhớ ECAM 2 MiB (host) — **cùng cỡ** mà kernel cấp (`add_boot_frame(21)`).
///
/// Cấp bằng `Vec` + tự căn (không `Box::new([0u8; 2 MiB])`: cú pháp đó **chép 2 MiB qua stack**
/// ⇒ tràn stack test) và **không** `unsafe` (R5 quét cả `tests/**`).
struct EcamMemory(Vec<u8>);

impl EcamMemory {
    /// Địa chỉ đầu vùng đã căn [`ECAM_ALIGN`].
    fn base(&self) -> usize {
        let raw = self.0.as_ptr() as usize;
        (raw + ECAM_ALIGN - 1) & !(ECAM_ALIGN - 1)
    }
}

/// Căn cửa sổ ECAM trên host (≥ `MMIO_ALIGN = 4` của `MmioRegion`; 4096 cho dễ đọc).
const ECAM_ALIGN: usize = 4096;

/// Dựng ECAM với các function `(dev, func, vendor, device, class24)`; `class24` ghi vào 3 byte
/// `0x09..0x0c` (`prog_if/subclass/class`), đúng cách `read32(0x08) >> 8` đọc lại.
fn ecam_with(devices: &[(u8, u8, u16, u16, u32)]) -> (EcamMemory, Ecam) {
    let buffer = EcamMemory(vec![0u8; ECAM_BYTES + ECAM_ALIGN]);
    let region = MmioRegion::new(buffer.base(), ECAM_BYTES).expect("cửa sổ ECAM");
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
        region.write_u8(at + 0x0e, 0).expect("header_type");
    }
    (buffer, Ecam::new(region).expect("ECAM 2 MiB"))
}

#[test]
fn device_id_sai_tra_not_found() {
    // (1) virtio-net (`0x1001`) — đúng vendor, sai device ⇒ không nhận.
    let (_net, ecam) = ecam_with(&[(6, 0, 0x1af4, 0x1001, 0x0002_0000)]);
    assert_eq!(
        dev::find(&ecam, vifast_pcidrv::SCAN).err(),
        Some(SrvError::NotFound)
    );

    // (2) đúng `0x1052` nhưng class `02:00:00` (network) ⇒ vẫn không nhận (class là điều kiện 2).
    let (_wrong_class, ecam) = ecam_with(&[(6, 0, 0x1af4, 0x1052, 0x0002_0000)]);
    assert_eq!(
        dev::find(&ecam, vifast_pcidrv::SCAN).err(),
        Some(SrvError::NotFound)
    );

    // (3) đúng cả hai ⇒ tìm ra BDF **đọc từ ECAM**, không phải hằng 6/0.
    let (_keyboard, ecam) = ecam_with(&[(4, 1, 0x1af4, 0x1052, INPUT_CLASS)]);
    let found = dev::find(&ecam, vifast_pcidrv::SCAN).expect("virtio-keyboard");
    assert_eq!(found.bdf, Bdf::new(0, 4, 1).expect("bdf"));
    assert_eq!(found.device, 0x1052);
    assert_eq!(found.class, INPUT_CLASS);
    assert_eq!(
        dev::find(&ecam, vifast_pcidrv::SCAN)
            .expect("lần 2")
            .bdf
            .encode(),
        (4 << 3) | 1,
        "BDF encode = (bus<<8)|(dev<<3)|func"
    );
}

// ---------------------------------------------------------------------------------------------
// 7. Hai queue khác cỡ + doorbell đúng từng queue
// ---------------------------------------------------------------------------------------------

#[test]
fn hai_queue_khac_co_va_doorbell_dung() {
    let mut rig = Rig::new(InputModel::new());
    assert_eq!(rig.report.event_queue_size, 16);
    assert_eq!(rig.report.status_queue_size, 8);
    assert_ne!(
        rig.report.event_queue_size, rig.report.status_queue_size,
        "hai queue **khác cỡ** — topology QEMU thật"
    );
    assert_eq!(rig.report.notify_off, 0, "queue event = 0");
    assert_eq!(rig.report.status_notify_off, 1, "queue status = 1");
    assert_eq!(
        rig.report.status_notify_addr,
        rig.report.notify + rig.report.notify_mul as u64,
        "cửa thông báo status = notify + off × multiplier"
    );
    assert_eq!(rig.srv.status_queue_size(), 8);
    assert_eq!(rig.bus.doorbells(), 1, "init notify **một** lần cho 16 đệm");
    assert_eq!(rig.bus.last_notify(), Some(0));

    // Ghi LED ⇒ doorbell của **queue status** (1), không phải event.
    rig.srv
        .set_leds(
            &mut rig.bus,
            &mut rig.dma,
            LedState {
                num: false,
                caps: true,
                scroll: false,
            },
        )
        .expect("ghi LED");
    assert_eq!(rig.bus.last_notify(), Some(1));
    assert_eq!(rig.bus.doorbells(), 2);
    let stats = rig.srv.stats();
    assert_eq!(stats.leds, 1);
    assert_eq!(stats.led_done, 1, "thiết bị đã thu descriptor LED");
    assert!(rig.srv.status_queue_idle(&mut rig.dma));
    assert_eq!(rig.bus.faults(), 0);
}

// ---------------------------------------------------------------------------------------------
// 8. LED qua queue `status`: `EV_LED` đúng type/code/value
// ---------------------------------------------------------------------------------------------

#[test]
fn status_queue_led_ghi_dung() {
    let mut rig = Rig::new(InputModel::new());
    // Ban đầu cả ba đèn tắt: trạng thái reset.
    assert_eq!(rig.srv.leds().bits(), 0);

    // Bật Caps Lock ⇒ **một** sự kiện `EV_LED / LED_CAPSL / 1`.
    rig.srv
        .set_leds(
            &mut rig.bus,
            &mut rig.dma,
            LedState {
                num: false,
                caps: true,
                scroll: false,
            },
        )
        .expect("ghi LED");
    assert_eq!(
        rig.bus.with_hook(|model| model.led(0)),
        Some((drv::EV_LED, drv::LED_CAPSL, 1)),
        "byte trên queue status = một `virtio_input_event` EV_LED"
    );
    assert_eq!(rig.srv.leds().bits(), 0b010);

    // Không đổi gì ⇒ **không** gửi sự kiện (chuyển trạng thái, không poll).
    rig.srv
        .set_leds(
            &mut rig.bus,
            &mut rig.dma,
            LedState {
                num: false,
                caps: true,
                scroll: false,
            },
        )
        .expect("ghi LED");
    assert_eq!(rig.bus.with_hook(|model| model.leds.len()), 1);

    // Tắt Caps Lock ⇒ sự kiện thứ hai, value = 0.
    rig.srv
        .set_leds(&mut rig.bus, &mut rig.dma, LedState::default())
        .expect("ghi LED");
    assert_eq!(
        rig.bus.with_hook(|model| model.led(1)),
        Some((drv::EV_LED, drv::LED_CAPSL, 0))
    );
    assert_eq!(rig.srv.leds().bits(), 0);
    assert_eq!(rig.srv.stats().leds, 2);
    assert_eq!(rig.srv.stats().led_done, 2);
    assert_eq!(rig.dma.faults(), 0);
    assert_eq!(rig.bus.faults(), 0);
}

// ---------------------------------------------------------------------------------------------
// 8b. Ba đèn cùng đổi ⇒ ba descriptor, mỗi cái một **đệm riêng** (không ghi đè)
// ---------------------------------------------------------------------------------------------

#[test]
fn ba_den_cung_doi_dung_dem_rieng() {
    let mut rig = Rig::new(InputModel::new());
    // Thiết bị **chậm**: chưa thu descriptor nào ⇒ ba sự kiện nằm trong ring cùng lúc.
    rig.bus.with_hook(|model| model.defer_leds = true);
    let all_on = LedState {
        num: true,
        caps: true,
        scroll: true,
    };
    rig.srv
        .set_leds(&mut rig.bus, &mut rig.dma, all_on)
        .expect("ghi LED");
    assert_eq!(rig.srv.stats().leds, 3, "ba đèn đổi ⇒ ba sự kiện");
    assert_eq!(
        rig.srv.stats().led_done,
        0,
        "thiết bị chậm chưa thu cái nào"
    );
    assert_eq!(rig.bus.with_hook(|model| model.leds.len()), 0);

    // Thiết bị chạy lại: thu đủ ba descriptor, mỗi cái đọc **đệm của nó**.
    rig.bus.with_hook(|model| model.defer_leds = false);
    let mut done = 0;
    for _ in 0..8 {
        done += rig.srv.poll_status(&mut rig.dma);
    }
    assert_eq!(done, 3, "thu đủ ba hoàn tất");
    assert_eq!(rig.srv.stats().led_done, 3);
    for code in [drv::LED_NUML, drv::LED_CAPSL, drv::LED_SCROLLL] {
        assert_eq!(
            rig.bus.with_hook(|model| model.led(code as usize)),
            Some((drv::EV_LED, code, 1)),
            "descriptor LED {code} giữ **đúng** sự kiện của nó (đệm riêng)"
        );
    }
    assert!(rig.srv.status_queue_idle(&mut rig.dma));
    assert_eq!(rig.dma.faults(), 0);
    assert_eq!(rig.srv.stats().errors, 0);
}

// ---------------------------------------------------------------------------------------------
// 9. `select` lệch ⇒ init fail-closed
// ---------------------------------------------------------------------------------------------

#[test]
fn config_select_lech_fail_closed() {
    let mut bus = base_bus(InputModel::new());
    bus.set_echo(false); // thiết bị không echo `select` ⇒ driver không được tin dữ liệu
    let mut dma = bus.dma(BASE_PA, POOL_BYTES);
    let mut srv = InputSrv::new();
    let error = srv
        .init(&mut bus, &mut dma, &pci_report(FakeLayout::default()))
        .expect_err("phải fail-closed");
    assert_eq!(error.name(), "Stage");
    assert_eq!(error.detail(), "config_select");
    assert!(!srv.ready(), "driver không ở trạng thái ready");
    assert_eq!(srv.stats().events, 0);
}

// ---------------------------------------------------------------------------------------------
// 9b. Bàn phím QEMU thật: **không** có `EV_BITS(EV_REL)`/`EV_BITS(EV_ABS)` ⇒ init vẫn xanh
// ---------------------------------------------------------------------------------------------

#[test]
fn ban_phim_khong_co_ev_rel_abs_van_init_duoc() {
    // Đo trên QEMU thật (`KT-423j`): `virtio_keyboard_config[]` chỉ có `EV_BITS(EV_REP)`,
    // `EV_BITS(EV_LED)` và (thêm động) `EV_BITS(EV_KEY)` — **không** `EV_REL`/`EV_ABS`.
    // View vắng ⇒ thiết bị trả header `(0, 0, 0)`; đó **không** phải lỗi driver.
    let mut bus = base_bus(InputModel::new());
    bus.set_config_model(
        ConfigModel::keyboard()
            .without(CFG_EV_BITS, EV_REL as u8)
            .without(CFG_EV_BITS, EV_ABS as u8),
    );
    let mut dma = bus.dma(BASE_PA, POOL_BYTES);
    let mut srv = InputSrv::new();
    let report = srv
        .init(&mut bus, &mut dma, &pci_report(FakeLayout::default()))
        .expect("init trên bàn phím QEMU phải thành công");
    assert!(srv.ready(), "driver ở trạng thái ready");
    assert_eq!(report.armed, 16, "vẫn arm đủ 16 đệm");
    assert!(report.key_a_supported, "EV_BITS(EV_KEY) vẫn đọc được");
    assert_eq!(report.ev_rel_len, 0, "không có view EV_REL ⇒ 0 byte");
    assert_eq!(report.ev_abs_len, 0, "không có view EV_ABS ⇒ 0 byte");
    assert!(!report.rel_x_supported, "thiếu view ⇒ cờ false, không đoán");
    assert!(!report.abs_x_supported, "thiếu view ⇒ cờ false, không đoán");
    assert_eq!(srv.stats().errors, 0);
}

// ---------------------------------------------------------------------------------------------
// 10. `term.vidl` + `ns.vidl`: status word, reply, tên `input`, `ns_ep = 28`
// ---------------------------------------------------------------------------------------------

#[test]
fn term_va_ns_message_khop_vidl() {
    // `ns_ep` = 28 của `BootCapLayout` v3 — **đọc từ spec**, không chép số trong driver.
    assert_eq!(term::NS_EP, 28);
    assert_eq!(term::NS_EP, vifast_abi::BOOT_CAPS.ns_ep);

    // `ns.register("input", 5)` — decode lại đúng cặp (tên, len), reply mang **1 cap**.
    let (info, mr) = term::register_message();
    assert_eq!(
        vifast_idl::ns::cap_count(vifast_idl::ns::METHOD_REGISTER),
        Some(1)
    );
    assert_eq!(
        ((info >> 20) & 0x7),
        1,
        "MessageInfo.caps = 1 (cap Endpoint)"
    );
    let request =
        vifast_idl::ns::decode(term::label_of_info(info), term::length_of_info(info), &mr)
            .expect("ns.vidl decode");
    match request {
        vifast_idl::ns::Request::Register { name, len } => {
            assert_eq!(len as usize, term::NAME.len());
            assert_eq!(&name[..len as usize], b"input");
            assert_eq!(
                &name[len as usize..],
                &[0u8; 16 - 5][..],
                "đệm 0 phần còn lại"
            );
        }
        other => panic!("phải là Register, nhận {other:?}"),
    }
    // Tên hợp lệ theo `ns.vidl` (`[a-z0-9_-]`, 1..=16) — cùng luật `namesrv::valid_name`.
    assert_eq!(
        vifast_idl::ns::arity(vifast_idl::ns::METHOD_REGISTER),
        Some(3)
    );

    // `term.get` reply: `value` 24 bit = status word; label = METHOD_GET | REPLY_BIT.
    let status = term::status_ok(3);
    assert_eq!(status & 0xFF, term::TERM_OK);
    assert_eq!((status >> 8) & 0xFF, 3);
    let (reply, mr) = term::get_reply(status);
    assert_eq!(
        term::label_of_info(reply),
        vifast_idl::term::METHOD_GET | vifast_idl::term::REPLY_BIT
    );
    assert_eq!(term::length_of_info(reply), 1);
    assert_eq!(
        vifast_idl::term::decode_get_reply(term::label_of_info(reply), 1, &mr),
        Some(status)
    );
    // Request `get`: `len` = số byte tối đa, arity 1 + 1 cap buffer.
    let (request, request_mr) = term::get_message(64);
    assert_eq!(term::length_of_info(request), 1);
    assert_eq!(
        vifast_idl::term::decode(term::label_of_info(request), 1, &request_mr),
        Some(vifast_idl::term::Request::Get { len: 64 })
    );
    // Lỗi: `2 | (mã ABI << 8)` — `term.vidl` quy ước byte 1 là mã lỗi ABI.
    assert_eq!(term::status_err(5), 2 | (5 << 8));
}

// ---------------------------------------------------------------------------------------------
// 11. Chuỗi PCI + `IOSpace.Attach` tuỳ chọn (18 ⇒ PA)
// ---------------------------------------------------------------------------------------------

/// `Invoke` giả: ghi lại `(object, method, args)` và trả mã theo kịch bản.
struct FakeInvoke {
    calls: Vec<(u64, u32, [u64; 4])>,
    results: Vec<Result<(u64, u64), u64>>,
}

impl FakeInvoke {
    fn new(results: Vec<Result<(u64, u64), u64>>) -> Self {
        Self {
            calls: Vec::new(),
            results,
        }
    }
}

impl Invoke for FakeInvoke {
    fn invoke(&mut self, object: u64, method: u32, args: [u64; 4]) -> Result<(u64, u64), u64> {
        self.calls.push((object, method, args));
        if self.results.is_empty() {
            Ok((0, 0))
        } else {
            self.results.remove(0)
        }
    }
}

/// Cap boot đầy đủ của ảnh `rv` (`BootCapLayout` v3: 35..39).
const fn caps() -> BootCaps {
    BootCaps::new(35, 36, 37, 38, 39)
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
    ) -> Result<(DmaRegion, u64), SrvError> {
        self.calls += 1;
        assert_eq!(vspace_cptr, 35);
        assert_eq!(frame_cptr, 42);
        assert_eq!(bytes, DMA_FRAME_BYTES, "cỡ token = khung 2 MiB");
        assert_eq!(va, self.va as usize);
        let frame = Frame::new(va, bytes / 4096).expect("Frame host");
        let region = DmaRegion::from_frame(&frame, va).expect("token host (cfg(test))");
        Ok((region, self.pa))
    }
}

#[test]
fn chuoi_pci_va_attach_tuy_chon() {
    let bdf = Bdf::new(0, 6, 0).expect("bdf");
    // (1) BAR: Retype(pci_mmio, Frame, 21) ⇒ GetAddress ⇒ Map(self_vspace, va, R|W|U|DEVICE).
    let mut invoke = FakeInvoke::new(vec![Ok((0, 41)), Ok((0, 0x4100_0000)), Ok((0, 0))]);
    let claimed = dev::claim_bar(&mut invoke, &caps(), bdf, 0x5020_0000, 41).expect("claim BAR");
    assert_eq!(claimed.pa, 0x4100_0000, "PA **kernel trả**, không hardcode");
    assert_eq!(claimed.size_bits, 21);
    assert_eq!(invoke.calls[0], (39, RETYPE, [41, 11, 21, 0]));
    assert_eq!(invoke.calls[1], (41, GET_ADDRESS, [0; 4]));
    assert_eq!(invoke.calls[2], (41, MAP, [35, 0x5020_0000, BAR_FLAGS, 0]));
    assert_eq!(dev::FRAME_OBJECT, 11, "id `Frame` tra từ spec (D2-11)");
    // `va` lệch căn ⇒ `Alignment` **trước** mọi invocation.
    let mut invoke = FakeInvoke::new(vec![]);
    assert_eq!(
        dev::claim_bar(&mut invoke, &caps(), bdf, 0x5020_1000, 41).err(),
        Some(SrvError::Alignment)
    );
    assert!(invoke.calls.is_empty());

    // (2) `IOSpace.Attach` = 18 (`NotSupported`) ⇒ **tuỳ chọn**: `Ok(None)` (IOVA = PA), không lỗi.
    let mut invoke = FakeInvoke::new(vec![Ok((0, 44)), Err(DriverError::NotSupported.code())]);
    assert_eq!(
        dev::attach_optional(&mut invoke, &caps(), bdf, 44).expect("vắng IOMMU vẫn Ok"),
        None
    );
    assert_eq!(
        invoke.calls[0],
        (36, RETYPE, [44, 14, 0, 0]),
        "Retype(IOSpace, 0)"
    );
    // (3) IOMMU **có** ⇒ trả domain (0..=3) — đường `IOVA ≠ PA`.
    let mut invoke = FakeInvoke::new(vec![Ok((0, 44)), Ok((0, 2))]);
    assert_eq!(
        dev::attach_optional(&mut invoke, &caps(), bdf, 44).expect("attach"),
        Some(2)
    );
    // (4) Lỗi khác 18 **không** bị nuốt thành `Ok(None)`.
    let mut invoke = FakeInvoke::new(vec![Ok((0, 44)), Err(DriverError::NotEnoughMemory.code())]);
    assert_eq!(
        dev::attach_optional(&mut invoke, &caps(), bdf, 44).err(),
        Some(SrvError::Claim(DriverError::NotEnoughMemory)),
        "mã khác 18 **không** bị nuốt thành `Ok(None)`"
    );

    // (5) `reserve`: BAR + khung DMA 2 MiB + `map_from_cap` (kernel trả PA) ⇒ token iova = PA.
    let layout = Layout::new(0x5000_0000, 0x5020_0000, 0x5040_0000, 41, 42);
    layout.check().expect("layout căn 2 MiB");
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
    let reserved = dev::reserve(&mut invoke, &mut mint, &caps(), bdf, &layout).expect("reserve");
    assert_eq!(mint.calls, 1);
    assert_eq!(reserved.dma_pa, BASE_PA);
    assert_eq!(reserved.token.iova(), BASE_PA, "IOVA = PA (vắng IOMMU)");
    assert_eq!(reserved.bar.va, 0x5020_0000);

    // (6) `bind_bar`: BAR lệch khung ⇒ dịch báo cáo về gốc khung; ngoài khung ⇒ fail-closed.
    let report = pci_report(FakeLayout::default());
    let bar = Claimed {
        pa: report.bar_base - 0x2000,
        va: 0x5020_0000,
        frame_slot: 41,
        size_bits: 21,
    };
    let bound = dev::bind_bar(&report, &bar).expect("BAR nằm trong khung");
    assert_eq!(bound.bar_base, bar.pa);
    assert_eq!(bound.caps.common.offset, report.caps.common.offset + 0x2000);
    assert_eq!(bound.bar_size, report.bar_size + 0x2000);
    let outside = Claimed {
        pa: report.bar_base + 0x1000,
        ..bar
    };
    assert_eq!(
        dev::bind_bar(&report, &outside).err(),
        Some(SrvError::Stage("bar_ngoai_frame"))
    );

    // (7) Lỗi cửa DMA: quyền bị từ chối ⇒ `NotSupported`; hỏng cỡ ⇒ `NoMemory`.
    assert_eq!(
        SrvError::from_dma(DmaError::Denied(DriverError::NotSupported.code())),
        SrvError::NotSupported
    );
    assert_eq!(SrvError::from_dma(DmaError::Size), SrvError::NoMemory);
    assert_eq!(SrvError::from_dma(DmaError::Bounds), SrvError::NoMemory);
    // `Attach` khi thiếu cap (`pci_mmio` = 0xFFFF) ⇒ `NotSupported` **trước** mọi invocation.
    let mut invoke = FakeInvoke::new(vec![]);
    let no_mmio = BootCaps::new(35, 36, 37, 38, 0xFFFF);
    assert_eq!(
        dev::claim_bar(&mut invoke, &no_mmio, bdf, 0x5020_0000, 41).err(),
        Some(SrvError::Claim(DriverError::NotSupported))
    );
    assert!(invoke.calls.is_empty());
}

/// **`KT-474`** — line PLIC của PCI INTx trên QEMU `virt` (bus 0): bảng `interrupt-map` của DTB
/// swizzle `pin A..D` theo device: `IRQ = 32 + (dev + pin - 1) % 4`. Hàm phải **thuần** (0 đọc
/// thiết bị) để ca này chạy trên host.
///
/// # Vì sao ca này tồn tại (đỏ-trước)
///
/// Nếu driver tính sai line, `IrqControl.GetLine` vẫn **thành công** trên line không có nguồn
/// (PLIC không báo lỗi) ⇒ driver chờ Notification vô vọng, ảnh QEMU treo tới watchdog. Đó là
/// lỗi im lặng tệ nhất của đường ngắt; bảng dưới đây chốt **từng** cặp (dev, pin) của QEMU
/// `virt` (0x20..0x23) thay vì tin công thức viết tay.
#[test]
fn kt474_intx_line_theo_dtb_qemu_virt() {
    // DTB `interrupt-map` của `/soc/pci@30000000` (dev 0..3, pin 1..4).
    assert_eq!(dev::intx_line(0, 1), Some(32));
    assert_eq!(dev::intx_line(0, 2), Some(33));
    assert_eq!(dev::intx_line(0, 3), Some(34));
    assert_eq!(dev::intx_line(0, 4), Some(35));
    assert_eq!(dev::intx_line(1, 1), Some(33));
    assert_eq!(dev::intx_line(1, 4), Some(32));
    assert_eq!(dev::intx_line(2, 2), Some(35));
    assert_eq!(dev::intx_line(3, 1), Some(35));
    assert_eq!(dev::intx_line(3, 4), Some(34));
    // Ca âm: không dùng INTx (pin 0) / pin ngoài 1..=4 / dev ngoài 0..=31 ⇒ `None`.
    assert_eq!(dev::intx_line(0, 0), None);
    assert_eq!(dev::intx_line(0, 5), None);
    assert_eq!(dev::intx_line(32, 1), None);
}

/// **`KT-842`** — đường phím tắt Editor: `Alt+C`/`Alt+V` phải tới `termsrv` dưới dạng
/// `ESC 'c'`/`ESC 'v'` (không phải chữ thường trần), `Ctrl+S` là byte điều khiển `0x13`.
/// Trước `KT-842` `TermIn` bỏ qua Alt ⇒ `Alt+C` chỉ sinh `'c'` (chữ thường) — ca ĐỎ.
#[test]
fn kt842_alt_c_v_va_ctrl_s_thanh_chuoi_term() {
    const KEY_E: u16 = 18;
    const KEY_S: u16 = 31;
    const KEY_C: u16 = 46;
    const KEY_V: u16 = 47;
    let mut term = TermIn::new();
    // Alt+C: Alt↓ C↓ C↑ Alt↑ (SYN xen giữa không ảnh hưởng).
    for event in [
        InputEvent::new(EV_KEY, KEY_LEFTALT, 1),
        InputEvent::new(EV_KEY, KEY_C, 1),
        InputEvent::new(EV_KEY, KEY_C, 0),
        InputEvent::new(EV_KEY, KEY_LEFTALT, 0),
        InputEvent::new(EV_SYN, SYN_REPORT, 0),
    ] {
        term.feed(event);
    }
    // Alt+V.
    for event in [
        InputEvent::new(EV_KEY, KEY_LEFTALT, 1),
        InputEvent::new(EV_KEY, KEY_V, 1),
        InputEvent::new(EV_KEY, KEY_V, 0),
        InputEvent::new(EV_KEY, KEY_LEFTALT, 0),
        InputEvent::new(EV_SYN, SYN_REPORT, 0),
    ] {
        term.feed(event);
    }
    // Alt+E.
    for event in [
        InputEvent::new(EV_KEY, KEY_LEFTALT, 1),
        InputEvent::new(EV_KEY, KEY_E, 1),
        InputEvent::new(EV_KEY, KEY_E, 0),
        InputEvent::new(EV_KEY, KEY_LEFTALT, 0),
    ] {
        term.feed(event);
    }
    // Ctrl+S ⇒ 0x13 (XOFF) — byte đơn.
    for event in [
        InputEvent::new(EV_KEY, KEY_LEFTCTRL, 1),
        InputEvent::new(EV_KEY, KEY_S, 1),
        InputEvent::new(EV_KEY, KEY_S, 0),
        InputEvent::new(EV_KEY, KEY_LEFTCTRL, 0),
    ] {
        term.feed(event);
    }
    let mut out = [0u8; 16];
    let status = term.get(out.len(), &mut out);
    let n = ((status >> 8) & 0xFF) as usize;
    assert_eq!(
        &out[..n],
        &[0x1b, b'c', 0x1b, b'v', 0x1b, b'e', 0x13],
        "Alt+C/V/E ⇒ ESC+chữ; Ctrl+S ⇒ 0x13; Alt nhả không sinh byte"
    );
    assert_eq!(term.pending(), 0);
}
