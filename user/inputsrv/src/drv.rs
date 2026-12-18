// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-423c`** — lõi driver **virtio-input U-mode**: 2 queue (`event` = 0, `status` = 1), arm
//! nhiều đệm, poll `used` **có trần**, ghi LED qua queue `status`.
//!
//! # Hành vi **port** từ kernel (`v2/kernel/vifast-plat-*/src/virtio_input.rs` + `vifast_virtio::inputdev`)
//!
//! Trình tự dưới đây giữ **nguyên** các bất biến đã kiểm ở kernel (`KT-255`/`KT-337`), chỉ đổi
//! hai thứ thuộc U-mode: (a) hai trait [`MmioBus`]/[`DmaPool`] được cài bằng
//! `BarWindow`/`DmaArena` của `vifast-virtio-u` (0 `unsafe`), (b) **bật cả hai** queue — `event`
//! để nhận phím/chuột, `status` để gửi LED (kernel `riscv64` chỉ bật `event`; `aarch64` bật cả
//! hai nhưng **không** dùng).
//!
//! ```text
//! 1) reset:  device_status = 0, đọc lại phải 0
//! 2) ACK → ACK|DRIVER
//! 3) feature: đọc 2 trang 32 bit, **chỉ** đàm phán VERSION_1 (quyết định ở `input::negotiated_features`),
//!    ghi lại rồi **đọc lại** — lệch ⇒ `Err("features")`
//! 4) FEATURES_OK: đọc lại status, thiếu bit 3 ⇒ `Err("features_ok")` (thiết bị có quyền từ chối)
//! 5) num_queues ≥ 2; queue `event`: size = min(16, max), ghi/đọc lại; desc/avail/used = PA thật
//! 6) queue `status`: size = min(8, max) — **khác** cỡ queue `event` (topology QEMU thật)
//! 7) DRIVER_OK: đọc lại status
//! 8) device config: name / devids (bắt buộc) + `EV_BITS` từng event class (**tuỳ chọn**:
//!    `virtio-keyboard` thật không có `EV_REL`/`EV_ABS`). `select`/`subsel` ghi rồi **đọc lại
//!    header**: view vắng = `(0,0,0)` ⇒ bỏ qua class đó; mismatch khác `(0,0,0)` ⇒ fail-closed
//!    (`config_select`)
//! 9) arm **16** đệm 8 B trên queue `event` rồi notify **một** lần (QEMU huỷ cả lô nếu thiếu đệm)
//! ```
//!
//! # Bất biến giữ nguyên
//!
//! * Feature đàm phán **duy nhất** `VIRTIO_F_VERSION_1`.
//! * `used->len` khác 8 ⇒ đếm `errors`/`len_mismatch`, **không** trả dữ liệu rác, descriptor
//!   vẫn được arm lại (nếu không, hàng đợi chết dần — mất phím).
//! * `used->id` ngoài queue ⇒ đếm `id_mismatch`/`errors`.
//! * Fail-closed: thiếu VERSION_1 / queue / config view ⇒ `Err(stage)`; không PANIC, không treo.
//!
//! `unsafe` **không** có ở đây (`#![forbid(unsafe_code)]` của crate); mọi truy cập thanh ghi/DMA
//! đi qua trait.

use vifast_virtio::blkdev::Clock;
use vifast_virtio::dma::{DmaPool, DMA_PAGE_BYTES};
use vifast_virtio::features::{
    features_ok, status_sequence_ok, ACK, DRIVER, DRIVER_OK, FEATURES_OK, F_VERSION_1,
};
use vifast_virtio::input::{
    decode_devids, decode_name, event_len, key_bit, negotiated_features, InputConfigHeader,
    InputDevIds, InputEvent, CFG_EV_BITS, CFG_HEADER_BYTES, CFG_ID_DEVIDS, CFG_ID_NAME,
    CFG_SELECT_OFF, CFG_SUBSEL_OFF, CFG_U_BYTES, CFG_U_OFF, EVENT_BYTES, MIN_QUEUE_SIZE,
    QUEUE_SIZE, Q_EVENT, Q_STATUS,
};
/// Bốn mã loại sự kiện (`type` của `virtio_input_event`) — **tái xuất** từ crate thuần để
/// `term.rs`/chương trình gọi không chép số (`D2-110A`).
pub use vifast_virtio::input::{EV_ABS, EV_KEY, EV_REL, EV_SYN};
use vifast_virtio::mmio::MmioBus;
use vifast_virtio::pcibus::PciReport;
use vifast_virtio::queue::{Desc, DescFlags, SplitQueue, VqLayout};

use crate::SrvError;

/// Cỡ trang DMA (căn lề cứng của virtqueue).
pub use vifast_virtio::dma::DMA_PAGE_BYTES as PAGE_BYTES;
/// Cỡ tối đa của tên thiết bị đọc từ `virtio_input_config`.
pub const NAME_MAX_BYTES: usize = CFG_U_BYTES;
/// Cỡ bitmap `EV_BITS`.
pub const EV_BITS_BYTES: usize = CFG_U_BYTES;
/// Offset ring queue `event` trong trang DMA.
pub const RING_OFF: usize = 0x000;
/// Offset ring queue `status` (LED) trong trang DMA.
pub const STATUS_RING_OFF: usize = 0x200;
/// Offset vùng đệm sự kiện trong trang DMA.
pub const BUF_OFF: usize = 0x400;
/// **`KT-849`** — số đệm event driver **U-mode** arm cùng lúc: 16 = đúng cỡ `event` queue
/// (và vừa khít `BUF_OFF..STATUS_BUF_OFF` của trang DMA 4 KiB). Gấp đôi
/// [`vifast_virtio::input::EVENT_BUFS`] = 8 của đường kernel: dưới tải, `termsrv` có thể bị
/// host treo vài trăm ms giữa hai lượt poll (render khung / IPC fs); QEMU huỷ **cả lô** khi
/// thiếu đệm, nên 8 đệm không đủ chứa lô key-down+key-up của `sendkey alt-e` cùng phím kế
/// (đo được: mất `alt-up` ⇒ Alt dính ⇒ mọi ký tự sau thành `ESC+chữ`).
pub const EVENT_BUFS: usize = 16;
/// Offset đệm sự kiện LED (8 B) của queue `status`.
pub const STATUS_BUF_OFF: usize = 0x480;
/// Cỡ queue `status` driver đặt (khác [`QUEUE_SIZE`] của queue `event`).
pub const STATUS_QUEUE_SIZE: u16 = 8;
/// Số đệm LED đồng thời trên queue `status` (mỗi đệm 8 B, một descriptor).
///
/// **Vì sao > 1**: mỗi descriptor trỏ vào **đệm riêng**; nếu cả ba đèn cùng đổi trong một lần
/// `set_leds` mà dùng chung một đệm thì thiết bị chậm sẽ chỉ thấy giá trị cuối (mất hai sự kiện).
pub const STATUS_BUFS: usize = 8;
/// `EV_LED` — sự kiện đèn bàn phím (Linux `input-event-codes.h`).
pub const EV_LED: u16 = 0x11;
/// `LED_NUML` (bit 0 của [`LedState::bits`]).
pub const LED_NUML: u16 = 0;
/// `LED_CAPSL` (bit 1 của [`LedState::bits`]).
pub const LED_CAPSL: u16 = 1;
/// `LED_SCROLLL` (bit 2 của [`LedState::bits`]).
pub const LED_SCROLLL: u16 = 2;

// Bất biến **biên dịch**: hai ring + đệm phải nằm gọn trong **một** trang DMA 4 KiB.
const _: () = {
    let event = match VqLayout::new(QUEUE_SIZE) {
        Some(layout) => layout,
        None => panic!("QUEUE_SIZE phải là luỹ thừa 2 trong [2, 256]"),
    };
    let status = match VqLayout::new(STATUS_QUEUE_SIZE) {
        Some(layout) => layout,
        None => panic!("STATUS_QUEUE_SIZE phải là luỹ thừa 2 trong [2, 256]"),
    };
    assert!(RING_OFF + event.end <= STATUS_RING_OFF);
    assert!(STATUS_RING_OFF + status.end <= BUF_OFF);
    assert!(BUF_OFF + EVENT_BUFS * EVENT_BYTES <= STATUS_BUF_OFF);
    assert!(STATUS_BUF_OFF + STATUS_BUFS * EVENT_BYTES <= DMA_PAGE_BYTES);
};

// ---------------------------------------------------------------- thanh ghi common config
// (§4.1.4.3 — **chép số** từ spec; `vifast-virtio` giữ bản private của nó và không tái xuất.)
const C_DEVICE_FEATURE_SELECT: u64 = 0x00;
const C_DEVICE_FEATURE: u64 = 0x04;
const C_DRIVER_FEATURE_SELECT: u64 = 0x08;
const C_DRIVER_FEATURE: u64 = 0x0c;
const C_NUM_QUEUES: u64 = 0x12;
const C_DEVICE_STATUS: u64 = 0x14;
const C_CONFIG_GENERATION: u64 = 0x15;
const C_QUEUE_SELECT: u64 = 0x16;
const C_QUEUE_SIZE: u64 = 0x18;
const C_QUEUE_ENABLE: u64 = 0x1c;
const C_QUEUE_NOTIFY_OFF: u64 = 0x1e;
const C_QUEUE_DESC: u64 = 0x20;
const C_QUEUE_DRIVER: u64 = 0x28;
const C_QUEUE_DEVICE: u64 = 0x30;

/// Trạng thái đèn bàn phím (LED) — ba bit của `virtio_input_event{EV_LED}`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LedState {
    /// `LED_NUML` — Num Lock.
    pub num: bool,
    /// `LED_CAPSL` — Caps Lock.
    pub caps: bool,
    /// `LED_SCROLLL` — Scroll Lock.
    pub scroll: bool,
}

impl LedState {
    /// Ba bit theo thứ tự `LED_NUML`/`LED_CAPSL`/`LED_SCROLLL` (`0b001`/`0b010`/`0b100`).
    pub const fn from_bits(bits: u8) -> Self {
        Self {
            num: bits & 0b001 != 0,
            caps: bits & 0b010 != 0,
            scroll: bits & 0b100 != 0,
        }
    }

    /// Ba bit (bit 0/1/2) — giá trị evidence và ca test.
    pub const fn bits(self) -> u8 {
        (self.num as u8) | ((self.caps as u8) << 1) | ((self.scroll as u8) << 2)
    }

    /// Trạng thái của `code` (`None` nếu code không phải LED mà driver biết).
    pub const fn value(self, code: u16) -> Option<u8> {
        match code {
            LED_NUML => Some(self.num as u8),
            LED_CAPSL => Some(self.caps as u8),
            LED_SCROLLL => Some(self.scroll as u8),
            _ => None,
        }
    }
}

/// Kết quả **một** lần [`InputSrv::poll`] — `NoInput` **không** phải lỗi (queue rỗng).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Poll {
    /// Có một sự kiện đã giải mã.
    Event(InputEvent),
    /// Queue rỗng / chưa init / sự kiện hỏng đã đếm vào `errors` — gọi lại sau.
    NoInput,
}

/// Bộ đếm của driver — **ảnh chụp** đọc một lần (D2-102: in từ dữ liệu, không chép số).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    /// Số sự kiện đã nhận và giải mã.
    pub events: u64,
    /// Số sự kiện `EV_SYN`.
    pub syncs: u64,
    /// Số lần phím/nút xuống (`EV_KEY value != 0`).
    pub key_downs: u64,
    /// Số lần phím/nút nhả (`EV_KEY value == 0`).
    pub key_ups: u64,
    /// Số sự kiện `EV_REL` (chuột tương đối).
    pub rel: u64,
    /// Số sự kiện `EV_ABS` (tablet tuyệt đối).
    pub abs: u64,
    /// Số lần ghi cửa thông báo (doorbell) — cả hai queue.
    pub notifies: u64,
    /// Số lỗi driver (`used->id`/`used->len` vô lý, event không giải mã được).
    pub errors: u64,
    /// Số sự kiện có `used->len ≠ 8`.
    pub len_mismatch: u64,
    /// Số lần `used->id` ngoài queue (phải 0).
    pub id_mismatch: u64,
    /// Số lần poll quá hạn (chỉ tăng ở [`InputSrv::poll_bounded`]).
    pub timeouts: u64,
    /// Số descriptor LED đã publish trên queue `status`.
    pub leds: u64,
    /// Số descriptor LED thiết bị đã hoàn tất (đọc `used` của queue `status`).
    pub led_done: u64,
}

/// Sự kiện LED ghi vào queue `status` (driver → thiết bị) — giữ để evidence đối chiếu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LedEvent {
    /// Mã LED (`LED_NUML`/`LED_CAPSL`/`LED_SCROLLL`).
    pub code: u16,
    /// `0` tắt, `1` bật.
    pub value: u32,
}

/// Mọi số đo của lần khởi tạo driver — **đọc lại từ thiết bị**, in nguyên văn vào TAP.
#[derive(Clone, Copy, Debug)]
pub struct InputReport {
    /// Vendor/device (từ PCI config).
    pub vendor: u16,
    /// Device id.
    pub device: u16,
    /// BAR driver dùng + địa chỉ đã claim + cỡ đo được.
    pub bar_index: u8,
    /// PA của BAR (kernel trả).
    pub bar_base: u64,
    /// Cỡ cửa sổ BAR đã map.
    pub bar_size: u64,
    /// Địa chỉ common config.
    pub common: u64,
    /// Địa chỉ notify.
    pub notify: u64,
    /// Địa chỉ device config.
    pub device_cfg: u64,
    /// Địa chỉ ISR.
    pub isr: u64,
    /// `notify_off_multiplier` đọc từ capability.
    pub notify_mul: u32,
    /// `queue_notify_off` của queue `event`.
    pub notify_off: u16,
    /// Địa chỉ cửa thông báo `event` = notify + off × multiplier.
    pub notify_addr: u64,
    /// `queue_notify_off` của queue `status`.
    pub status_notify_off: u16,
    /// Địa chỉ cửa thông báo `status`.
    pub status_notify_addr: u64,
    /// `num_queues` thiết bị báo (QEMU: 2 — `event` + `status`).
    pub num_queues: u16,
    /// Cỡ queue tối đa thiết bị cho phép (queue `event`).
    pub event_queue_max: u16,
    /// Cỡ queue `event` driver đặt.
    pub event_queue_size: u16,
    /// Cỡ queue tối đa thiết bị cho phép (queue `status`).
    pub status_queue_max: u16,
    /// Cỡ queue `status` driver đặt.
    pub status_queue_size: u16,
    /// Feature thiết bị (64 bit, đọc hai trang).
    pub device_features: u64,
    /// Feature driver đã ghi (đọc lại).
    pub driver_features: u64,
    /// `device_status` sau DRIVER_OK.
    pub status: u8,
    /// `config_generation` đọc **sau** khi đọc config (chỉ để làm bằng chứng — với input, mỗi lần
    /// ghi `select`/`subsel` **đổi** generation nên **không** dùng để kiểm tính nguyên vẹn).
    pub config_generation: u8,
    /// Tên thiết bị đọc từ `select = ID_NAME` (đã bỏ NUL cuối).
    pub name: [u8; NAME_MAX_BYTES],
    /// Số byte tên có nghĩa.
    pub name_len: u8,
    /// Danh tính thiết bị (`select = ID_DEVIDS`).
    pub devids: InputDevIds,
    /// Bitmap `EV_BITS` với `subsel = EV_KEY`.
    pub ev_key_bits: [u8; EV_BITS_BYTES],
    /// Số byte bitmap có nghĩa.
    pub ev_key_len: u8,
    /// Số byte bitmap `EV_BITS(EV_REL)`.
    pub ev_rel_len: u8,
    /// Số byte bitmap `EV_BITS(EV_ABS)`.
    pub ev_abs_len: u8,
    /// `true` ⇔ bitmap `EV_BITS(EV_KEY)` bật bit `KEY_A`.
    pub key_a_supported: bool,
    /// `true` ⇔ bitmap `EV_BITS(EV_REL)` bật bit `REL_X`.
    pub rel_x_supported: bool,
    /// `true` ⇔ bitmap `EV_BITS(EV_REL)` bật bit `REL_Y`.
    pub rel_y_supported: bool,
    /// `true` ⇔ bitmap `EV_BITS(EV_ABS)` bật bit `ABS_X`.
    pub abs_x_supported: bool,
    /// `true` ⇔ bitmap `EV_BITS(EV_KEY)` bật bit `BTN_LEFT` (272).
    pub btn_left_supported: bool,
    /// PA trang DMA.
    pub dma_pa: u64,
    /// PA bảng descriptor queue `event`.
    pub desc: u64,
    /// PA khối `avail` queue `event`.
    pub avail: u64,
    /// PA khối `used` queue `event`.
    pub used: u64,
    /// PA vùng đệm sự kiện.
    pub buf_pa: u64,
    /// PA bảng descriptor queue `status`.
    pub status_desc: u64,
    /// PA khối `avail` queue `status`.
    pub status_avail: u64,
    /// PA khối `used` queue `status`.
    pub status_used: u64,
    /// PA đệm sự kiện LED.
    pub status_buf_pa: u64,
    /// Số đệm đã arm lúc init.
    pub armed: u16,
}

impl InputReport {
    /// Tên thiết bị dạng `&str` (rỗng nếu thiết bị không có tên — nhưng `init` đã fail-closed).
    pub fn name(&self) -> &str {
        core::str::from_utf8(&self.name[..self.name_len as usize]).unwrap_or("?")
    }
}

/// Trạng thái driver **U-mode** của một thiết bị virtio-input.
///
/// Không dùng `Atomic*` (khác `inputdev::Input` của kernel): ảnh U-mode một luồng giữ
/// `&mut InputSrv` — `forbid(unsafe_code)` cấm `static mut`, và trình gọi tự tuần tự hoá.
pub struct InputSrv {
    common: u64,
    notify: u64,
    device_cfg: u64,
    isr: u64,
    notify_mul: u64,
    notify_off: u64,
    status_notify_off: u64,
    event_size: u16,
    status_size: u16,
    dma_off: usize,
    dma_pa: u64,
    last_used: u16,
    status_last_used: u16,
    status_cursor: u16,
    published: u16,
    ready: bool,
    leds: LedState,
    stats: Stats,
}

impl Default for InputSrv {
    fn default() -> Self {
        Self::new()
    }
}

impl InputSrv {
    /// Trạng thái rỗng (chưa init).
    pub const fn new() -> Self {
        Self {
            common: 0,
            notify: 0,
            device_cfg: 0,
            isr: 0,
            notify_mul: 0,
            notify_off: 0,
            status_notify_off: 0,
            event_size: 0,
            status_size: 0,
            dma_off: 0,
            dma_pa: 0,
            last_used: 0,
            status_last_used: 0,
            status_cursor: 0,
            published: 0,
            ready: false,
            leds: LedState {
                num: false,
                caps: false,
                scroll: false,
            },
            stats: Stats {
                events: 0,
                syncs: 0,
                key_downs: 0,
                key_ups: 0,
                rel: 0,
                abs: 0,
                notifies: 0,
                errors: 0,
                len_mismatch: 0,
                id_mismatch: 0,
                timeouts: 0,
                leds: 0,
                led_done: 0,
            },
        }
    }

    /// Ảnh chụp bộ đếm.
    pub const fn stats(&self) -> Stats {
        self.stats
    }

    /// `true` ⇔ driver đã init thành công.
    pub const fn ready(&self) -> bool {
        self.ready
    }

    /// Trạng thái LED driver đã ghi lần cuối.
    pub const fn leds(&self) -> LedState {
        self.leds
    }

    /// Số descriptor đã publish trên queue `event` (một chiều) — bằng chứng ring quay vòng.
    pub const fn published(&self) -> u16 {
        self.published
    }

    /// Cỡ queue `event` driver đã đặt (0 nếu chưa init).
    pub const fn event_queue_size(&self) -> u16 {
        self.event_size
    }

    /// Cỡ queue `status` driver đã đặt (0 nếu chưa init).
    pub const fn status_queue_size(&self) -> u16 {
        self.status_size
    }

    /// `queue_notify_off` của queue `status` (bằng chứng driver đọc **cả hai** queue).
    pub const fn status_notify_off(&self) -> u16 {
        self.status_notify_off as u16
    }

    /// Địa chỉ ISR (chẩn đoán; chưa dùng ngắt — poll thuần).
    pub const fn isr_addr(&self) -> u64 {
        self.isr
    }

    /// Đọc `device_status` hiện tại.
    pub fn device_status<B: MmioBus>(&self, bus: &B) -> u8 {
        if self.common == 0 {
            return 0;
        }
        bus.read8(self.common + C_DEVICE_STATUS)
    }

    /// Đọc `config_generation` hiện tại.
    pub fn config_generation<B: MmioBus>(&self, bus: &B) -> u8 {
        if self.common == 0 {
            return 0;
        }
        bus.read8(self.common + C_CONFIG_GENERATION)
    }

    /// `true` ⇔ ring `status` đã bật và **không** có descriptor nào đang chờ (LED đã được thiết bị
    /// thu).
    pub fn status_queue_idle<D: DmaPool>(&self, dma: &mut D) -> bool {
        if self.status_size < MIN_QUEUE_SIZE {
            return false;
        }
        let Some(layout) = VqLayout::new(self.status_size) else {
            return false;
        };
        let at = self.dma_off + STATUS_RING_OFF;
        let mem = &mut dma.bytes()[at..at + layout.total_bytes()];
        match SplitQueue::new(mem, self.status_size) {
            Some(queue) => queue.avail_idx() == self.status_last_used,
            None => false,
        }
    }

    /// Ghi `select`/`subsel` vào device config rồi đọc lại 8 byte đầu.
    ///
    /// Thiết bị **phải** trả đúng cặp `(select, subsel)` đã ghi — nếu không, ta đang đọc một view
    /// khác (QEMU trả toàn 0 khi không có config khớp; mô hình host cũng vậy) ⇒ fail-closed thay vì
    /// dùng dữ liệu rác.
    fn select_config<B: MmioBus>(
        bus: &mut B,
        device_cfg: u64,
        select: u8,
        subsel: u8,
    ) -> Result<InputConfigHeader, SrvError> {
        bus.write8(device_cfg + CFG_SELECT_OFF as u64, select);
        bus.write8(device_cfg + CFG_SUBSEL_OFF as u64, subsel);
        let mut raw = [0u8; CFG_HEADER_BYTES];
        bus.read_bytes(device_cfg, &mut raw);
        let header = InputConfigHeader::parse(&raw).ok_or(SrvError::Stage("config"))?;
        if header.select != select || header.subsel != subsel {
            return Err(SrvError::Stage("config_select"));
        }
        Ok(header)
    }

    /// Như [`Self::select_config`] nhưng view **có thể vắng** — dùng cho `EV_BITS`.
    ///
    /// # Vì sao phải có hàm này (đo trên QEMU thật, `KT-423j`)
    ///
    /// `virtio-keyboard` của QEMU **không** có view `EV_BITS(EV_REL)`/`EV_BITS(EV_ABS)` (chỉ
    /// `EV_KEY`, `EV_REP`, `EV_LED`). Với view vắng, spec bắt thiết bị trả header `(0, 0, 0)`;
    /// bản trước coi mọi mismatch là lỗi nên `init` chết ở `config_select` **trước** khi arm
    /// đệm — ảnh thật in `# input: no device … raw=0` dù bàn phím hoàn toàn bình thường.
    ///
    /// Phân biệt **hai** trường hợp (không nới fail-closed):
    /// * `(0, 0, 0)` ⇒ view vắng ⇒ `Ok(None)` (event class đó không được hỗ trợ);
    /// * mismatch **khác** `(0, 0, 0)` (thiết bị trả view khác cái đã ghi) ⇒
    ///   [`SrvError::Stage("config_select")`] — vẫn đỏ.
    fn select_config_optional<B: MmioBus>(
        bus: &mut B,
        device_cfg: u64,
        select: u8,
        subsel: u8,
    ) -> Result<Option<InputConfigHeader>, SrvError> {
        bus.write8(device_cfg + CFG_SELECT_OFF as u64, select);
        bus.write8(device_cfg + CFG_SUBSEL_OFF as u64, subsel);
        let mut raw = [0u8; CFG_HEADER_BYTES];
        bus.read_bytes(device_cfg, &mut raw);
        let header = InputConfigHeader::parse(&raw).ok_or(SrvError::Stage("config"))?;
        if header.select == select && header.subsel == subsel {
            return Ok(Some(header));
        }
        if header.select == 0 && header.subsel == 0 && header.size == 0 {
            return Ok(None);
        }
        Err(SrvError::Stage("config_select"))
    }

    /// Đọc `n` byte union (offset 8) của view đang chọn vào `out`; trả số byte đã đọc.
    fn read_config_payload<B: MmioBus>(
        bus: &B,
        device_cfg: u64,
        header: &InputConfigHeader,
        out: &mut [u8],
    ) -> usize {
        let count = header.payload_bytes().min(out.len());
        for (index, byte) in out.iter_mut().take(count).enumerate() {
            *byte = bus.read8(device_cfg + CFG_U_OFF as u64 + index as u64);
        }
        count
    }

    /// Khởi tạo driver từ kết quả PCI + vùng DMA đã cấp (`BarWindow`/`DmaArena` của
    /// `vifast-virtio-u`).
    ///
    /// Bật **cả hai** queue: `event` (0) và `status` (1) — topology thật của QEMU `virtio-keyboard`,
    /// và là chỗ driver ghi LED ([`Self::set_leds`]).
    pub fn init<B: MmioBus, D: DmaPool>(
        &mut self,
        bus: &mut B,
        dma: &mut D,
        pci: &PciReport,
    ) -> Result<InputReport, SrvError> {
        let event_layout = VqLayout::new(QUEUE_SIZE).ok_or(SrvError::Stage("layout"))?;
        let status_layout = VqLayout::new(STATUS_QUEUE_SIZE).ok_or(SrvError::Stage("layout"))?;
        if RING_OFF + event_layout.end > STATUS_RING_OFF
            || STATUS_RING_OFF + status_layout.end > BUF_OFF
            || BUF_OFF + EVENT_BUFS * EVENT_BYTES > STATUS_BUF_OFF
            || STATUS_BUF_OFF + STATUS_BUFS * EVENT_BYTES > DMA_PAGE_BYTES
        {
            return Err(SrvError::Stage("layout"));
        }
        let page = dma
            .alloc(DMA_PAGE_BYTES, DMA_PAGE_BYTES)
            .ok_or(SrvError::NoMemory)?;
        if page.len < DMA_PAGE_BYTES || page.pa & 0xfff != 0 || page.off & 0xfff != 0 {
            return Err(SrvError::Stage("dma_align"));
        }
        // Vùng DMA sạch trước khi bàn giao (kể cả khi init gọi lại).
        dma.zero(page);
        let bar = pci.bar_base;
        let caps = pci.caps;
        let common = bar + caps.common.offset as u64;
        let notify = bar + caps.notify.offset as u64;
        let device_cfg = bar + caps.device.offset as u64;
        let isr = bar + caps.isr.offset as u64;
        let notify_mul = caps.notify_off_multiplier;

        // ---- 1) reset (§2.4.2 bước 1)
        bus.write8(common + C_DEVICE_STATUS, 0);
        if bus.read8(common + C_DEVICE_STATUS) != 0 {
            return Err(SrvError::Stage("reset"));
        }
        // ---- 2) ACK + DRIVER
        bus.write8(common + C_DEVICE_STATUS, ACK);
        bus.write8(common + C_DEVICE_STATUS, ACK | DRIVER);
        // ---- 3) feature thiết bị (hai trang 32 bit)
        bus.write32(common + C_DEVICE_FEATURE_SELECT, 0);
        let low = bus.read32(common + C_DEVICE_FEATURE) as u64;
        bus.write32(common + C_DEVICE_FEATURE_SELECT, 1);
        let high = bus.read32(common + C_DEVICE_FEATURE) as u64;
        let device_features = (high << 32) | low;
        if device_features & (1u64 << F_VERSION_1) == 0 {
            return Err(SrvError::Stage("version1"));
        }
        // ---- 4) đàm phán: **chỉ** VERSION_1 (quyết định ở hàm thuần `negotiated_features`).
        let wanted = negotiated_features(device_features);
        if wanted & (1u64 << F_VERSION_1) == 0 {
            return Err(SrvError::Stage("version1"));
        }
        bus.write32(common + C_DRIVER_FEATURE_SELECT, 0);
        bus.write32(common + C_DRIVER_FEATURE, (wanted & 0xffff_ffff) as u32);
        bus.write32(common + C_DRIVER_FEATURE_SELECT, 1);
        bus.write32(common + C_DRIVER_FEATURE, (wanted >> 32) as u32);
        // đọc lại cả hai trang
        bus.write32(common + C_DRIVER_FEATURE_SELECT, 0);
        let drv_low = bus.read32(common + C_DRIVER_FEATURE) as u64;
        bus.write32(common + C_DRIVER_FEATURE_SELECT, 1);
        let drv_high = bus.read32(common + C_DRIVER_FEATURE) as u64;
        let driver_features = (drv_high << 32) | drv_low;
        if driver_features != wanted {
            return Err(SrvError::Stage("features"));
        }
        // ---- 5) FEATURES_OK + đọc lại (§2.4.2 bước 5: thiết bị có thể từ chối)
        bus.write8(common + C_DEVICE_STATUS, ACK | DRIVER | FEATURES_OK);
        let status = bus.read8(common + C_DEVICE_STATUS);
        if !features_ok(status) {
            return Err(SrvError::Stage("features_ok"));
        }
        // ---- 6) hai queue: `event` = 0 (thiết bị → driver), `status` = 1 (LED)
        let num_queues = bus.read16(common + C_NUM_QUEUES);
        if num_queues < 2 {
            return Err(SrvError::Stage("queues"));
        }
        bus.write16(common + C_QUEUE_SELECT, Q_EVENT);
        let event_queue_max = bus.read16(common + C_QUEUE_SIZE);
        if event_queue_max < MIN_QUEUE_SIZE || !event_queue_max.is_power_of_two() {
            return Err(SrvError::Stage("queue_size"));
        }
        let event_queue_size = QUEUE_SIZE.min(event_queue_max);
        bus.write16(common + C_QUEUE_SIZE, event_queue_size);
        if bus.read16(common + C_QUEUE_SIZE) != event_queue_size {
            return Err(SrvError::Stage("queue_size"));
        }
        let event_layout = VqLayout::new(event_queue_size).ok_or(SrvError::Stage("layout"))?;
        let event_base = page.pa + RING_OFF as u64;
        let desc_pa = event_base + event_layout.desc_off as u64;
        let avail_pa = event_base + event_layout.avail_off as u64;
        let used_pa = event_base + event_layout.used_off as u64;
        bus.write64(common + C_QUEUE_DESC, desc_pa);
        bus.write64(common + C_QUEUE_DRIVER, avail_pa);
        bus.write64(common + C_QUEUE_DEVICE, used_pa);
        bus.fence();
        bus.write16(common + C_QUEUE_ENABLE, 1);
        if bus.read16(common + C_QUEUE_ENABLE) != 1 {
            return Err(SrvError::Stage("queue_enable"));
        }
        let notify_off = bus.read16(common + C_QUEUE_NOTIFY_OFF);
        let notify_addr = notify + notify_off as u64 * notify_mul as u64;
        // ---- queue `status` (1): **cỡ khác** (`STATUS_QUEUE_SIZE`), ring riêng cùng trang DMA.
        bus.write16(common + C_QUEUE_SELECT, Q_STATUS);
        let status_queue_max = bus.read16(common + C_QUEUE_SIZE);
        if status_queue_max < MIN_QUEUE_SIZE || !status_queue_max.is_power_of_two() {
            return Err(SrvError::Stage("status_queue_size"));
        }
        let status_queue_size = STATUS_QUEUE_SIZE.min(status_queue_max);
        bus.write16(common + C_QUEUE_SIZE, status_queue_size);
        if bus.read16(common + C_QUEUE_SIZE) != status_queue_size {
            return Err(SrvError::Stage("status_queue_size"));
        }
        let status_layout = VqLayout::new(status_queue_size).ok_or(SrvError::Stage("layout"))?;
        let status_base = page.pa + STATUS_RING_OFF as u64;
        let status_desc = status_base + status_layout.desc_off as u64;
        let status_avail = status_base + status_layout.avail_off as u64;
        let status_used = status_base + status_layout.used_off as u64;
        bus.write64(common + C_QUEUE_DESC, status_desc);
        bus.write64(common + C_QUEUE_DRIVER, status_avail);
        bus.write64(common + C_QUEUE_DEVICE, status_used);
        bus.fence();
        bus.write16(common + C_QUEUE_ENABLE, 1);
        if bus.read16(common + C_QUEUE_ENABLE) != 1 {
            return Err(SrvError::Stage("status_queue_enable"));
        }
        let status_notify_off = bus.read16(common + C_QUEUE_NOTIFY_OFF);
        let status_notify_addr = notify + status_notify_off as u64 * notify_mul as u64;
        // ---- 7) DRIVER_OK
        bus.write8(
            common + C_DEVICE_STATUS,
            ACK | DRIVER | FEATURES_OK | DRIVER_OK,
        );
        let status = bus.read8(common + C_DEVICE_STATUS);
        if !status_sequence_ok(status) {
            return Err(SrvError::Stage("driver_ok"));
        }
        // ---- 8) device config: tên + danh tính + bitmap EV_BITS (đọc **từ thiết bị**)
        let name_header = Self::select_config(bus, device_cfg, CFG_ID_NAME, 0)?;
        let mut name = [0u8; NAME_MAX_BYTES];
        let payload_len = Self::read_config_payload(bus, device_cfg, &name_header, &mut name);
        // `size` của QEMU **gồm** NUL cuối (`sizeof("QEMU Virtio Keyboard")` = 21) ⇒ `name_len`
        // phải là số byte **có nghĩa** sau khi bỏ NUL, không phải `size`.
        let name_len = decode_name(&name[..payload_len])
            .ok_or(SrvError::Stage("name"))?
            .len();
        let ids_header = Self::select_config(bus, device_cfg, CFG_ID_DEVIDS, 0)?;
        let mut ids_raw = [0u8; 8];
        let ids_len = Self::read_config_payload(bus, device_cfg, &ids_header, &mut ids_raw);
        let devids = decode_devids(&ids_raw[..ids_len]).ok_or(SrvError::Stage("devids"))?;
        // `EV_BITS` là **tuỳ chọn theo event class**: bàn phím thật của QEMU chỉ có `EV_KEY`
        // (+ `EV_REP`/`EV_LED`), không có `EV_REL`/`EV_ABS` — view vắng trả header `(0,0,0)`.
        let mut ev_key_bits = [0u8; EV_BITS_BYTES];
        let mut ev_rel_bits = [0u8; EV_BITS_BYTES];
        let mut ev_abs_bits = [0u8; EV_BITS_BYTES];
        let ev_key_len =
            match Self::select_config_optional(bus, device_cfg, CFG_EV_BITS, EV_KEY as u8)? {
                Some(header) => {
                    Self::read_config_payload(bus, device_cfg, &header, &mut ev_key_bits)
                }
                None => 0,
            };
        let ev_rel_len =
            match Self::select_config_optional(bus, device_cfg, CFG_EV_BITS, EV_REL as u8)? {
                Some(header) => {
                    Self::read_config_payload(bus, device_cfg, &header, &mut ev_rel_bits)
                }
                None => 0,
            };
        let ev_abs_len =
            match Self::select_config_optional(bus, device_cfg, CFG_EV_BITS, EV_ABS as u8)? {
                Some(header) => {
                    Self::read_config_payload(bus, device_cfg, &header, &mut ev_abs_bits)
                }
                None => 0,
            };
        let config_generation = bus.read8(common + C_CONFIG_GENERATION);
        // ---- 9) lưu trạng thái (khối riêng: không giữ `&mut` qua lời gọi `arm_event`)
        self.common = common;
        self.notify = notify;
        self.device_cfg = device_cfg;
        self.isr = isr;
        self.notify_mul = notify_mul as u64;
        self.notify_off = notify_off as u64;
        self.status_notify_off = status_notify_off as u64;
        self.event_size = event_queue_size;
        self.status_size = status_queue_size;
        self.dma_off = page.off;
        self.dma_pa = page.pa;
        self.last_used = 0;
        self.status_last_used = 0;
        self.status_cursor = 0;
        self.published = 0;
        self.ready = true;
        // ---- 10) arm **nhiều** đệm ngay: sự kiện host gửi tới phải có đệm trước khi người gọi
        // dùng driver (QEMU huỷ **cả lô** nếu thiếu đệm — xem đầu tệp).
        let armed = self.arm_all(bus, dma)?;
        Ok(InputReport {
            vendor: pci.vendor,
            device: pci.device,
            bar_index: pci.bar_index,
            bar_base: bar,
            bar_size: pci.bar_size,
            common,
            notify,
            device_cfg,
            isr,
            notify_mul,
            notify_off,
            notify_addr,
            status_notify_off,
            status_notify_addr,
            num_queues,
            event_queue_max,
            event_queue_size,
            status_queue_max,
            status_queue_size,
            device_features,
            driver_features,
            status,
            config_generation,
            name,
            name_len: name_len as u8,
            devids,
            ev_key_bits,
            ev_key_len: ev_key_len as u8,
            ev_rel_len: ev_rel_len as u8,
            ev_abs_len: ev_abs_len as u8,
            key_a_supported: key_bit(&ev_key_bits[..ev_key_len], vifast_virtio::input::KEY_A),
            rel_x_supported: key_bit(&ev_rel_bits[..ev_rel_len], REL_X),
            rel_y_supported: key_bit(&ev_rel_bits[..ev_rel_len], REL_Y),
            abs_x_supported: key_bit(&ev_abs_bits[..ev_abs_len], ABS_X),
            btn_left_supported: key_bit(&ev_key_bits[..ev_key_len], BTN_LEFT),
            dma_pa: page.pa,
            desc: desc_pa,
            avail: avail_pa,
            used: used_pa,
            buf_pa: page.pa + BUF_OFF as u64,
            status_desc,
            status_avail,
            status_used,
            status_buf_pa: page.pa + STATUS_BUF_OFF as u64,
            armed,
        })
    }

    /// Bọc ring của `queue` (`ring_off` trong trang DMA) thành split queue với cỡ **thật**.
    fn queue_with<'a, D: DmaPool>(
        &self,
        dma: &'a mut D,
        ring_off: usize,
        size: u16,
    ) -> Option<SplitQueue<'a>> {
        if size < MIN_QUEUE_SIZE {
            return None;
        }
        let layout = VqLayout::new(size)?;
        let at = self.dma_off + ring_off;
        let end = at + layout.total_bytes();
        let bytes = dma.bytes();
        if end > bytes.len() {
            return None;
        }
        SplitQueue::new(&mut bytes[at..end], size)
    }

    /// Bàn giao vùng DMA cho thiết bị rồi notify `queue` (`queue_notify_off` của nó).
    ///
    /// Thứ tự là **dữ liệu**: `sync_for_device` (aarch64 `dc civac` + `dsb`) → `fence` → notify.
    fn handoff_and_notify<B: MmioBus, D: DmaPool>(&mut self, bus: &mut B, dma: &mut D, queue: u16) {
        dma.sync_for_device(self.dma_off, DMA_PAGE_BYTES);
        bus.fence();
        let notify_off = if queue == Q_EVENT {
            self.notify_off
        } else {
            self.status_notify_off
        };
        let addr = self.notify + notify_off * self.notify_mul;
        bus.notify(addr, queue);
        self.stats.notifies += 1;
    }

    /// Đăng descriptor `index` (đệm 8 byte device-writable) của queue `event` và publish.
    fn arm_event<B: MmioBus, D: DmaPool>(&mut self, bus: &mut B, dma: &mut D, index: u16) -> bool {
        let size = self.event_size;
        if size < MIN_QUEUE_SIZE || index >= size {
            return false;
        }
        let dma_pa = self.dma_pa;
        {
            let Some(mut queue) = self.queue_with(dma, RING_OFF, size) else {
                return false;
            };
            if !queue.set_desc(
                index,
                Desc {
                    addr: dma_pa + BUF_OFF as u64 + index as u64 * EVENT_BYTES as u64,
                    len: EVENT_BYTES as u32,
                    flags: DescFlags::WRITE,
                    next: 0,
                },
            ) {
                return false;
            }
            queue.push_avail(index);
        }
        self.handoff_and_notify(bus, dma, Q_EVENT);
        self.published = self.published.wrapping_add(1);
        true
    }

    /// Arm [`EVENT_BUFS`] đệm đầu tiên rồi notify **một** lần (init).
    fn arm_all<B: MmioBus, D: DmaPool>(
        &mut self,
        bus: &mut B,
        dma: &mut D,
    ) -> Result<u16, SrvError> {
        let size = self.event_size;
        if size < EVENT_BUFS as u16 {
            return Err(SrvError::Stage("arm"));
        }
        let dma_pa = self.dma_pa;
        {
            let Some(mut queue) = self.queue_with(dma, RING_OFF, size) else {
                return Err(SrvError::Stage("arm"));
            };
            for index in 0..EVENT_BUFS as u16 {
                if !queue.set_desc(
                    index,
                    Desc {
                        addr: dma_pa + BUF_OFF as u64 + index as u64 * EVENT_BYTES as u64,
                        len: EVENT_BYTES as u32,
                        flags: DescFlags::WRITE,
                        next: 0,
                    },
                ) {
                    return Err(SrvError::Stage("arm"));
                }
                queue.push_avail(index);
            }
        }
        self.handoff_and_notify(bus, dma, Q_EVENT);
        self.published = EVENT_BUFS as u16;
        Ok(EVENT_BUFS as u16)
    }

    /// Nhận **một** sự kiện nếu thiết bị đã hoàn tất (không chờ).
    ///
    /// `used->len` khác 8 hoặc `used->id` ngoài queue ⇒ đếm `errors`/`len_mismatch`/`id_mismatch`,
    /// **không** trả dữ liệu rác; descriptor vẫn được arm lại để lần sau nhận được.
    pub fn poll<B: MmioBus, D: DmaPool>(&mut self, bus: &mut B, dma: &mut D) -> Poll {
        if !self.ready {
            return Poll::NoInput;
        }
        let size = self.event_size;
        if size < MIN_QUEUE_SIZE {
            return Poll::NoInput;
        }
        let Some(layout) = VqLayout::new(size) else {
            return Poll::NoInput;
        };
        let used_idx_off = self.dma_off + RING_OFF + layout.used_idx_off;
        // **KT-277**: bỏ dòng chứa `used->idx` trước mỗi lần đọc (aarch64 `dc ivac`) — thiết bị
        // ghi qua DMA không đi qua cache CPU.
        dma.sync_for_cpu(used_idx_off, 2);
        let idx = dma.read_u16(used_idx_off);
        if idx == self.last_used {
            return Poll::NoInput;
        }
        // Thiết bị đã ghi xong — bỏ cache **trước** khi đọc `used->elem` và đệm sự kiện.
        dma.sync_for_cpu(self.dma_off, DMA_PAGE_BYTES);
        bus.fence();
        let last = self.last_used;
        let (id, len) = match self.queue_with(dma, RING_OFF, size) {
            Some(queue) => queue.used_elem(last & (size - 1)),
            None => return Poll::NoInput,
        };
        self.last_used = last.wrapping_add(1);
        if id as u16 >= size {
            self.stats.id_mismatch += 1;
            self.stats.errors += 1;
            return Poll::NoInput;
        }
        let index = id as u16;
        let dma_off = self.dma_off;
        let mut raw = [0u8; EVENT_BYTES];
        let parsed = match event_len(len) {
            Ok(count) => {
                let start = dma_off + BUF_OFF + index as usize * EVENT_BYTES;
                let bytes = dma.bytes();
                if start + count > bytes.len() {
                    None
                } else {
                    raw.copy_from_slice(&bytes[start..start + count]);
                    InputEvent::parse(&raw)
                }
            }
            Err(_) => {
                self.stats.len_mismatch += 1;
                None
            }
        };
        // Arm lại **trước** khi trả: cửa sổ không có đệm là nhỏ nhất (QEMU cần đệm cho **mọi**
        // sự kiện của lô kế tiếp).
        if !self.arm_event(bus, dma, index) {
            self.stats.errors += 1;
        }
        let Some(event) = parsed else {
            self.stats.errors += 1;
            return Poll::NoInput;
        };
        self.stats.events += 1;
        match event.event_type {
            EV_SYN => self.stats.syncs += 1,
            EV_REL => self.stats.rel += 1,
            EV_ABS => self.stats.abs += 1,
            EV_KEY => {
                if event.value == 0 {
                    self.stats.key_ups += 1;
                } else {
                    self.stats.key_downs += 1;
                }
            }
            _ => {}
        }
        Poll::Event(event)
    }

    /// Nhận sự kiện, chờ tối đa `clock.spin_limit()` vòng (hoặc tới `clock.deadline()`).
    ///
    /// `NoInput` ⇒ hết ngân sách (đếm `timeouts`) — **không** treo: U-mode không có cap timer,
    /// ngân sách vòng lặp là thứ đo được và tất định (cùng khuôn `blkdev::Blk::wait_used`).
    pub fn poll_bounded<B: MmioBus, D: DmaPool, C: Clock>(
        &mut self,
        bus: &mut B,
        dma: &mut D,
        clock: &mut C,
    ) -> Poll {
        let deadline = clock.deadline();
        let limit = match clock.spin_limit() {
            0 => vifast_virtio::blkdev::DEFAULT_SPIN_LIMIT,
            limit => limit,
        };
        let mut spins = 0u64;
        loop {
            match self.poll(bus, dma) {
                Poll::Event(event) => return Poll::Event(event),
                Poll::NoInput => {}
            }
            match deadline {
                Some(deadline) => {
                    if clock.now() > deadline {
                        self.stats.timeouts += 1;
                        return Poll::NoInput;
                    }
                }
                None => {
                    // Nhịp của đồng hồ tất định = số vòng đã spin ⇒ `ticks()` là evidence đo được
                    // (không có cap timer ở U-mode, `D2-274` Q3).
                    let _ = clock.now();
                    if spins >= limit {
                        self.stats.timeouts += 1;
                        return Poll::NoInput;
                    }
                }
            }
            spins = spins.wrapping_add(1);
            core::hint::spin_loop();
        }
    }

    /// Ghi **một** sự kiện LED vào queue `status` (driver → thiết bị): descriptor 8 byte + publish
    /// + bàn giao DMA + notify. Trả `Ok(())` ⇔ đã publish.
    fn write_led<B: MmioBus, D: DmaPool>(
        &mut self,
        bus: &mut B,
        dma: &mut D,
        code: u16,
        value: u8,
    ) -> Result<(), SrvError> {
        let size = self.status_size;
        if size < MIN_QUEUE_SIZE {
            return Err(SrvError::Stage("status_not_ready"));
        }
        let index = self.status_cursor % size;
        let dma_pa = self.dma_pa;
        let event = InputEvent::new(EV_LED, code, value as u32);
        let bytes = event.encode();
        // (1) Chép sự kiện vào đệm LED **trước** khi publish descriptor: thiết bị chỉ được thấy
        // `avail->idx` sau khi dữ liệu đã nằm trong bộ nhớ (`fence` ở `handoff_and_notify`).
        // Mỗi descriptor có **đệm riêng** (`index % STATUS_BUFS`) ⇒ ba đèn cùng đổi không ghi đè.
        let slot = (index as usize) % STATUS_BUFS;
        let at = self.dma_off + STATUS_BUF_OFF + slot * EVENT_BYTES;
        let addr = dma_pa + STATUS_BUF_OFF as u64 + (slot * EVENT_BYTES) as u64;
        {
            let mem = dma.bytes();
            if at + EVENT_BYTES > mem.len() {
                return Err(SrvError::Stage("status_buf"));
            }
            mem[at..at + EVENT_BYTES].copy_from_slice(&bytes);
        }
        // (2) Descriptor trỏ vào đệm vừa ghi, rồi publish.
        {
            let Some(mut queue) = self.queue_with(dma, STATUS_RING_OFF, size) else {
                return Err(SrvError::Stage("status_ring"));
            };
            if !queue.set_desc(
                index,
                Desc {
                    addr,
                    len: EVENT_BYTES as u32,
                    flags: DescFlags::NONE,
                    next: 0,
                },
            ) {
                return Err(SrvError::Stage("status_desc"));
            }
            queue.push_avail(index);
        }
        self.status_cursor = self.status_cursor.wrapping_add(1);
        self.handoff_and_notify(bus, dma, Q_STATUS);
        self.stats.leds += 1;
        Ok(())
    }

    /// Lấy **một** hoàn tất của queue `status` (nếu có) — driver thu hồi descriptor LED.
    ///
    /// Trả số sự kiện thiết bị đã báo xong (0 hoặc 1 mỗi lần đọc `used->idx`; mô hình host hoàn
    /// tất đúng một entry mỗi lần đọc, đúng như thể thiết bị chạy khi bị poll).
    pub fn poll_status<D: DmaPool>(&mut self, dma: &mut D) -> usize {
        let size = self.status_size;
        if size < MIN_QUEUE_SIZE {
            return 0;
        }
        let Some(layout) = VqLayout::new(size) else {
            return 0;
        };
        let used_idx_off = self.dma_off + STATUS_RING_OFF + layout.used_idx_off;
        dma.sync_for_cpu(used_idx_off, 2);
        let idx = dma.read_u16(used_idx_off);
        if idx == self.status_last_used {
            return 0;
        }
        dma.sync_for_cpu(self.dma_off, DMA_PAGE_BYTES);
        let last = self.status_last_used;
        let Some(queue) = self.queue_with(dma, STATUS_RING_OFF, size) else {
            return 0;
        };
        let (id, _len) = queue.used_elem(last & (size - 1));
        self.status_last_used = last.wrapping_add(1);
        if id as u16 >= size {
            self.stats.id_mismatch += 1;
            self.stats.errors += 1;
            return 0;
        }
        self.stats.led_done += 1;
        1
    }

    /// Ghi **trạng thái đèn** xuống thiết bị qua queue `status`: chỉ gửi sự kiện
    /// `EV_LED{LED_NUML, LED_CAPSL, LED_SCROLLL}` cho **bit đổi** (mỗi cái một descriptor) — đúng
    /// hành vi `drivers/input` của Linux: bật/tắt đèn là chuyển trạng thái, không phải poll.
    ///
    /// Giả định ban đầu: cả ba đèn **tắt** (trạng thái reset của bàn phím); LED hỏng/không có đèn
    /// thì thiết bị lờ sự kiện — driver không giữ "trạng thái thật" của thiết bị.
    ///
    /// Sau mỗi lần publish, driver **reap** ngay hoàn tất ([`Self::poll_status`]) — không chờ,
    /// không treo (`D2-275` Q5 "poll bounded").
    pub fn set_leds<B: MmioBus, D: DmaPool>(
        &mut self,
        bus: &mut B,
        dma: &mut D,
        leds: LedState,
    ) -> Result<(), SrvError> {
        let before = self.leds.bits();
        let mut sent = 0u8;
        for code in [LED_NUML, LED_CAPSL, LED_SCROLLL] {
            let Some(value) = leds.value(code) else {
                continue;
            };
            let was = 1u8 << code;
            let now = if value != 0 { was } else { 0 };
            if before & was == now {
                continue;
            }
            self.write_led(bus, dma, code, value)?;
            let _ = self.poll_status(dma);
            sent += 1;
        }
        if sent > 0 {
            self.leds = leds;
        }
        Ok(())
    }
}

/// `REL_X` — trục X tương đối (Linux `input-event-codes.h`).
pub const REL_X: u16 = 0x00;
/// `REL_Y` — trục Y tương đối.
pub const REL_Y: u16 = 0x01;
/// `REL_WHEEL` — con lăn dọc.
pub const REL_WHEEL: u16 = 0x08;
/// `ABS_X` — trục X tuyệt đối (tablet).
pub const ABS_X: u16 = 0x00;
/// `ABS_Y` — trục Y tuyệt đối.
pub const ABS_Y: u16 = 0x01;
/// `BTN_LEFT` — nút trái chuột.
pub const BTN_LEFT: u16 = 0x110;
/// `BTN_RIGHT` — nút phải chuột.
pub const BTN_RIGHT: u16 = 0x111;
/// `BTN_MIDDLE` — nút giữa chuột.
pub const BTN_MIDDLE: u16 = 0x112;

/// Tên phím (chẩn đoán) — bằng chứng `# input: key …` dùng chuỗi này thay vì in số trần.
pub const fn key_name(code: u16) -> &'static str {
    match code {
        vifast_virtio::input::KEY_A => "a",
        vifast_virtio::input::KEY_ENTER => "enter",
        vifast_virtio::input::KEY_SPACE => "space",
        vifast_virtio::input::KEY_LEFTSHIFT | vifast_virtio::input::KEY_RIGHTSHIFT => "shift",
        vifast_virtio::input::KEY_UP => "up",
        vifast_virtio::input::KEY_F1 => "f1",
        BTN_LEFT => "btn_left",
        BTN_RIGHT => "btn_right",
        BTN_MIDDLE => "btn_middle",
        _ => "?",
    }
}
