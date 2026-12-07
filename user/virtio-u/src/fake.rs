// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-420g`** (`D2-275` §3) — **mô hình thiết bị virtio-pci** cho host test của 3 driver W9
//! (`netsrv`/`blksrv`/`gpusrv`), bật bằng `--features fake`.
//!
//! # Vì sao cần (và vì sao **một** mô hình, không ba)
//!
//! `netdev`/`blkdev`/`gpudev` đều **generic** trên [`MmioBus`] + [`DmaPool`] nên kiểm được toàn bộ
//! giao thức (feature/status, ring `avail→used`, watchdog, ca âm) **trên host**: 0 cap, 0 VM, 0
//! QEMU — đúng `D2-05` (đỏ trước). Ba bản rig riêng sẽ lệch nhau ở đúng chỗ khó nhất (bố cục
//! `used` ring, `id` của `used.elem`, doorbell); ở đây có **một** mô hình + ba **hook**:
//!
//! | Thành phần | Vai |
//! |---|---|
//! | `DeviceModel` (private, chia sẻ `Rc<RefCell<…>>`) | thanh ghi common config + trạng thái ring (`avail→used`) — **đúng layout** virtio-pci §4.1.4, độc lập thiết bị |
//! | [`FakeBus`] | cài [`MmioBus`] trên mô hình — `write64(queue_desc/driver/device)`, `queue_enable`, `notify`, `read device_status/features` |
//! | [`FakeDma`] | cài [`DmaPool`] trên `Vec<u8>` giả làm RAM vật lý — khi driver **poll `used->idx`** thì mô hình xử lý chain rồi ghi `used` |
//! | [`DeviceHooks`] | phần **thiết bị**: [`NetHook`] (bơm/nhận frame), [`BlkHook`] (đĩa sector), [`GpuHook`] (6 lệnh 2D + `display_info`) |
//!
//! # Hợp đồng "thiết bị chạy khi bị poll" (không chia sẻ con trỏ, không `unsafe`)
//!
//! Thiết bị thật hoàn tất request **bất đồng bộ**; trên host single-thread, `FakeDma::read_u16`
//! của `used->idx` là **điểm duy nhất** driver chờ, nên mô hình hoàn tất đúng ở đó (khuôn đã dùng
//! cho `vifast-virtio/tests/netdev.rs`). Bus và DMA **không** chia sẻ bộ nhớ thô: chỉ chia sẻ
//! `Rc<RefCell<DeviceModel>>` (thanh ghi + con trỏ ring), nhờ vậy `DmaPool::bytes()` vẫn trả
//! `&mut [u8]` **an toàn**.
//!
//! # Hook trả `None` = "chưa có dữ liệu"
//!
//! [`DeviceHooks::serve`] trả `Some(số_byte_thiết_bị_ghi)` ⇒ mô hình ghi `used.elem` + tăng
//! `used->idx`; trả `None` ⇒ **giữ nguyên** entry trong `avail` (lần poll sau thử lại). Nhờ vậy
//! `NetHook` bơm frame RX đúng lúc có frame, còn `BlkHook`/`GpuHook` luôn trả lời ngay.
//!
//! # Bộ đếm (evidence)
//!
//! [`FakeBus::doorbells`] / [`FakeDma::faults`] cho ca test khẳng định "driver có notify" và
//! "không descriptor nào trỏ ra ngoài vùng DMA" — một địa chỉ rác **không** làm panic test.
#![forbid(unsafe_code)]

use alloc::rc::Rc;
use alloc::vec::Vec;
use core::cell::RefCell;

use vifast_virtio::blkdev::Transport;
use vifast_virtio::dma::{DmaArena as Bump, DmaBuf as Slice, DmaPool};
use vifast_virtio::mmio::MmioBus;

/// Số queue tối đa mô hình hỗ trợ (net/gpu dùng 2, blk 1).
pub const MAX_QUEUES: usize = 2;
/// Số mảnh tối đa của một descriptor chain (control queue gpu ≤ 3; đệm backing **không** đi qua đây).
pub const MAX_PARTS: usize = 8;
/// Cỡ device config tối đa mô hình phục vụ (`virtio_net_config` 12 B; `virtio_blk_config` 24 B).
pub const DEVICE_CFG_BYTES: usize = 32;

// ---------------------------------------------------------------- thanh ghi common config
// (§4.1.4.3 — **chép số** từ spec; `vifast-virtio` giữ bản private của nó và không tái xuất).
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

/// Bit `device_status` = `FEATURES_OK` (§2.4.2 bước 5).
const STATUS_FEATURES_OK: u8 = 0x08;
/// Bit `desc.flags` = `NEXT` (chain nhiều mảnh).
const DESC_F_NEXT: u16 = 0x01;
/// Bit `desc.flags` = `WRITE` (đệm thiết bị **ghi**).
const DESC_F_WRITE: u16 = 0x02;

/// Một mảnh của chain descriptor, đã đổi sang **offset trong vùng DMA**.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Part {
    /// Offset trong pool DMA.
    pub off: usize,
    /// Cỡ mảnh (byte).
    pub len: usize,
    /// `true` ⇔ thiết bị được **ghi** vào mảnh này (`desc.flags & WRITE`).
    pub device_writes: bool,
}

/// Phần **thiết bị** của mô hình: xử lý một chain vừa lấy từ `avail`.
///
/// `mem` là **toàn bộ** RAM DMA (offset `Part.off` tính từ đầu); hook đọc/ghi trực tiếp. Trả về
/// số byte thiết bị đã ghi (ghi vào `used.elem.len`), hoặc `None` để **hoãn** (chưa có dữ liệu).
pub trait DeviceHooks {
    /// Xử lý chain của `queue`; `Some(written)` ⇔ hoàn tất entry này.
    fn serve(&mut self, queue: u16, mem: &mut [u8], parts: &[Part]) -> Option<u32>;
}

/// Thanh ghi + trạng thái ring — **một** nguồn cho cả [`FakeBus`] và [`FakeDma`].
struct DeviceModel<H: DeviceHooks> {
    features: u64,
    num_queues: u16,
    size_max: u16,
    device_cfg: [u8; DEVICE_CFG_BYTES],
    device_cfg_len: usize,
    status: u8,
    select: u32,
    driver_features: [u32; 2],
    queue_select: u16,
    queue_size: [u16; MAX_QUEUES],
    queue_enable: [u16; MAX_QUEUES],
    queue_desc: [u64; MAX_QUEUES],
    queue_avail: [u64; MAX_QUEUES],
    queue_used: [u64; MAX_QUEUES],
    used_idx: [u16; MAX_QUEUES],
    doorbells: u32,
    last_notify: Option<u16>,
    refuse_features_ok: bool,
    faults: u32,
    hook: H,
}

impl<H: DeviceHooks> DeviceModel<H> {
    fn new(hook: H) -> Self {
        Self {
            features: 0,
            num_queues: MAX_QUEUES as u16,
            size_max: 16,
            device_cfg: [0u8; DEVICE_CFG_BYTES],
            device_cfg_len: 0,
            status: 0,
            select: 0,
            driver_features: [0; 2],
            queue_select: 0,
            queue_size: [16; MAX_QUEUES],
            queue_enable: [0; MAX_QUEUES],
            queue_desc: [0; MAX_QUEUES],
            queue_avail: [0; MAX_QUEUES],
            queue_used: [0; MAX_QUEUES],
            used_idx: [0; MAX_QUEUES],
            doorbells: 0,
            last_notify: None,
            refuse_features_ok: false,
            faults: 0,
            hook,
        }
    }

    /// Queue `queue` có hợp lệ và đã `enable` không.
    fn ready(&self, queue: u16) -> bool {
        let q = queue as usize;
        q < MAX_QUEUES && self.queue_enable[q] != 0 && self.queue_size[q] != 0
    }
}

/// Vị trí bốn vùng capability của thiết bị giả trong "BAR" — mặc định `0x4000_0000` + 4 trang.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FakeLayout {
    /// Địa chỉ common config.
    pub common: u64,
    /// Địa chỉ cửa thông báo (notify).
    pub notify: u64,
    /// Địa chỉ device config.
    pub device_cfg: u64,
    /// Địa chỉ ISR.
    pub isr: u64,
    /// `notify_off_multiplier`.
    pub notify_mul: u32,
}

/// BAR giả mặc định (16 KiB): common/notify/device_cfg/isr ở bốn trang liên tiếp.
pub const FAKE_BAR_BASE: u64 = 0x4000_0000;
/// Cỡ BAR giả mặc định.
pub const FAKE_BAR_SIZE: u64 = 0x4000;

impl FakeLayout {
    /// Bốn vùng capability ở bốn trang liền nhau của một BAR 16 KiB tại `bar_base`.
    pub const fn new(bar_base: u64) -> Self {
        Self {
            common: bar_base,
            notify: bar_base + 0x1000,
            device_cfg: bar_base + 0x2000,
            isr: bar_base + 0x3000,
            notify_mul: 4,
        }
    }

    /// `Transport` trỏ vào thiết bị giả — **cùng** số với [`FakeBus`] đang dùng (một nguồn).
    pub const fn transport(&self, vendor: u16, device: u16, bar_index: u8) -> Transport {
        Transport {
            vendor,
            device,
            bus: 0,
            dev: 6,
            func: 0,
            bar_index,
            bar_base: self.common,
            bar_size: FAKE_BAR_SIZE,
            common: self.common,
            notify: self.notify,
            device_cfg: self.device_cfg,
            isr: self.isr,
            notify_mul: self.notify_mul,
        }
    }
}

impl Default for FakeLayout {
    fn default() -> Self {
        Self::new(FAKE_BAR_BASE)
    }
}

/// **Bus giả** — cài [`MmioBus`] trên `DeviceModel`; ghi `queue_desc/driver/device` 64 bit, đọc
/// `device_status`/feature/`queue_size`; `notify` đếm doorbell (và kiểm địa chỉ theo
/// `queue_notify_off × multiplier`).
pub struct FakeBus<H: DeviceHooks> {
    model: Rc<RefCell<DeviceModel<H>>>,
    layout: FakeLayout,
}

impl<H: DeviceHooks> FakeBus<H> {
    /// Bus trên thiết bị `hook` với [`FakeLayout::default`].
    pub fn new(hook: H) -> Self {
        Self::with_layout(hook, FakeLayout::default())
    }

    /// Bus với bố cục BAR tuỳ chọn (để test BAR lệch/đa kích thước).
    pub fn with_layout(hook: H, layout: FakeLayout) -> Self {
        Self {
            model: Rc::new(RefCell::new(DeviceModel::new(hook))),
            layout,
        }
    }

    /// Bố cục BAR đang dùng.
    pub const fn layout(&self) -> FakeLayout {
        self.layout
    }

    /// `Transport` trỏ vào bus này (cùng layout — không thể lệch).
    pub const fn transport(&self, vendor: u16, device: u16, bar_index: u8) -> Transport {
        self.layout.transport(vendor, device, bar_index)
    }

    /// Đặt `device_features` (bit 32 = `VIRTIO_F_VERSION_1`).
    pub fn set_features(&self, features: u64) {
        self.model.borrow_mut().features = features;
    }

    /// Đặt `num_queues` thiết bị báo (§4.1.4.3 offset `0x12`).
    pub fn set_num_queues(&self, num_queues: u16) {
        self.model.borrow_mut().num_queues = num_queues.min(MAX_QUEUES as u16);
    }

    /// Đặt `queue_size` **tối đa** thiết bị hỗ trợ (mặc định 16).
    pub fn set_queue_size_max(&self, size: u16) {
        let mut model = self.model.borrow_mut();
        model.size_max = size;
        model.queue_size = [size; MAX_QUEUES];
    }

    /// Nạp `device config` (MAC, capacity, …) — trả về như thiết bị thật đọc theo byte.
    pub fn set_device_config(&self, bytes: &[u8]) {
        let mut model = self.model.borrow_mut();
        let len = bytes.len().min(DEVICE_CFG_BYTES);
        model.device_cfg[..len].copy_from_slice(&bytes[..len]);
        model.device_cfg_len = len;
    }

    /// Thiết bị **từ chối** `FEATURES_OK` (bit 3 bị gỡ khi driver ghi) — ca âm §2.4.2 bước 5.
    pub fn refuse_features_ok(&self) {
        self.model.borrow_mut().refuse_features_ok = true;
    }

    /// Số doorbell (`notify`) đã nhận.
    pub fn doorbells(&self) -> u32 {
        self.model.borrow().doorbells
    }

    /// Queue của doorbell **cuối** (chẩn đoán).
    pub fn last_notify(&self) -> Option<u16> {
        self.model.borrow().last_notify
    }

    /// Số truy cập bus **bị từ chối** (ngoài BAR/lệch địa chỉ notify) — phải 0.
    pub fn faults(&self) -> u32 {
        self.model.borrow().faults
    }

    /// Truy cập hook (bơm frame RX, đọc khung TX đã nhận, …) khi `FakeDma` không có trong tay.
    pub fn with_hook<R>(&self, f: impl FnOnce(&mut H) -> R) -> R {
        f(&mut self.model.borrow_mut().hook)
    }

    /// Dựng `FakeDma` **dùng chung** mô hình với bus này (RAM giả `bytes` byte tại `base_pa`).
    pub fn dma(&self, base_pa: u64, bytes: usize) -> FakeDma<H> {
        FakeDma {
            model: Rc::clone(&self.model),
            mem: RefCell::new(alloc::vec![0u8; bytes]),
            base_pa,
            arena: Bump::new(bytes),
        }
    }
}

impl<H: DeviceHooks> MmioBus for FakeBus<H> {
    fn read8(&self, addr: u64) -> u8 {
        if let Some(off) = addr.checked_sub(self.layout.device_cfg) {
            let model = self.model.borrow();
            let index = off as usize;
            return if index < model.device_cfg_len {
                model.device_cfg[index]
            } else {
                0
            };
        }
        let Some(off) = addr.checked_sub(self.layout.common) else {
            self.model.borrow_mut().faults += 1;
            return 0;
        };
        let model = self.model.borrow();
        match off {
            C_DEVICE_STATUS => model.status,
            C_CONFIG_GENERATION => 0,
            C_QUEUE_ENABLE => (model.queue_enable[queue_index(&model)] & 0xFF) as u8,
            C_QUEUE_NOTIFY_OFF => (queue_index(&model) & 0xFF) as u8,
            C_QUEUE_NOTIFY_OFF_1 => ((queue_index(&model) >> 8) & 0xFF) as u8,
            _ => 0,
        }
    }

    fn read16(&self, addr: u64) -> u16 {
        let Some(off) = addr.checked_sub(self.layout.common) else {
            self.model.borrow_mut().faults += 1;
            return 0;
        };
        let model = self.model.borrow();
        match off {
            C_NUM_QUEUES => model.num_queues,
            C_QUEUE_SIZE => model.queue_size[queue_index(&model)],
            C_QUEUE_ENABLE => model.queue_enable[queue_index(&model)],
            // Thiết bị tự gán `notify_off` = chỉ số queue (đủ cho 2 queue, khớp `notify_mul`).
            C_QUEUE_NOTIFY_OFF => queue_index(&model) as u16,
            _ => 0,
        }
    }

    fn read32(&self, addr: u64) -> u32 {
        let Some(off) = addr.checked_sub(self.layout.common) else {
            return 0;
        };
        let model = self.model.borrow();
        match off {
            C_DEVICE_FEATURE => {
                if model.select == 0 {
                    model.features as u32
                } else {
                    (model.features >> 32) as u32
                }
            }
            C_DRIVER_FEATURE => model.driver_features[model.select.min(1) as usize],
            _ => 0,
        }
    }

    fn write8(&mut self, addr: u64, value: u8) {
        let Some(off) = addr.checked_sub(self.layout.common) else {
            self.model.borrow_mut().faults += 1;
            return;
        };
        if off == C_DEVICE_STATUS {
            let mut model = self.model.borrow_mut();
            // §2.4.2 bước 5: thiết bị có quyền **từ chối** `FEATURES_OK` (gỡ bit 3).
            if value & STATUS_FEATURES_OK != 0 && model.refuse_features_ok {
                model.status = value & !STATUS_FEATURES_OK;
            } else {
                model.status = value;
            }
        }
    }

    fn write16(&mut self, addr: u64, value: u16) {
        let Some(off) = addr.checked_sub(self.layout.common) else {
            self.model.borrow_mut().faults += 1;
            return;
        };
        let mut model = self.model.borrow_mut();
        match off {
            C_QUEUE_SELECT => model.queue_select = value,
            C_QUEUE_SIZE => {
                let q = queue_index(&model);
                model.queue_size[q] = value.min(model.size_max);
            }
            C_QUEUE_ENABLE => {
                let q = queue_index(&model);
                model.queue_enable[q] = value & 1;
                if value & 1 != 0 {
                    model.used_idx[q] = 0;
                }
            }
            _ => {}
        }
    }

    fn write32(&mut self, addr: u64, value: u32) {
        let Some(off) = addr.checked_sub(self.layout.common) else {
            self.model.borrow_mut().faults += 1;
            return;
        };
        let mut model = self.model.borrow_mut();
        match off {
            C_DEVICE_FEATURE_SELECT | C_DRIVER_FEATURE_SELECT => model.select = value,
            C_DRIVER_FEATURE => {
                let index = model.select.min(1) as usize;
                model.driver_features[index] = value;
            }
            _ => {}
        }
    }

    fn write64(&mut self, addr: u64, value: u64) {
        let Some(off) = addr.checked_sub(self.layout.common) else {
            self.model.borrow_mut().faults += 1;
            return;
        };
        let mut model = self.model.borrow_mut();
        let q = queue_index(&model);
        match off {
            C_QUEUE_DESC => model.queue_desc[q] = value,
            C_QUEUE_DRIVER => model.queue_avail[q] = value,
            C_QUEUE_DEVICE => model.queue_used[q] = value,
            _ => {}
        }
    }

    fn fence(&self) {}

    /// Doorbell: đếm + kiểm địa chỉ đúng `notify + queue × multiplier` (§4.1.4.5). Sai ⇒ `faults`
    /// (driver gọi `notify` sai offset **không** được bỏ qua im lặng).
    fn notify(&mut self, addr: u64, queue: u16) {
        let mut model = self.model.borrow_mut();
        let expected = self.layout.notify + (queue as u64) * self.layout.notify_mul as u64;
        if addr != expected || queue as usize >= MAX_QUEUES {
            model.faults += 1;
            return;
        }
        model.doorbells = model.doorbells.wrapping_add(1);
        model.last_notify = Some(queue);
    }
}

/// Offset byte thứ hai của thanh ghi `queue_notify_off` (16 bit bắt đầu ở `0x1e`).
const C_QUEUE_NOTIFY_OFF_1: u64 = C_QUEUE_NOTIFY_OFF + 1;

/// Chỉ số queue đang chọn, **kẹp** vào `MAX_QUEUES - 1` để mọi truy cập thanh ghi đều hợp lệ
/// (thanh ghi rác không làm panic; `queue_select` thật của driver luôn < 2).
fn queue_index<H: DeviceHooks>(model: &DeviceModel<H>) -> usize {
    (model.queue_select as usize).min(MAX_QUEUES - 1)
}

/// **RAM DMA giả** — cài [`DmaPool`] trên `Vec<u8>`; đồng thời là **thiết bị** của ring: mỗi lần
/// driver poll `used->idx` thì mô hình xử lý `avail` → hook → ghi `used.elem` + `used->idx`.
pub struct FakeDma<H: DeviceHooks> {
    model: Rc<RefCell<DeviceModel<H>>>,
    mem: RefCell<Vec<u8>>,
    base_pa: u64,
    arena: Bump,
}

impl<H: DeviceHooks> FakeDma<H> {
    /// PA gốc của vùng DMA giả.
    pub const fn base_pa_value(&self) -> u64 {
        self.base_pa
    }

    /// Số truy cập DMA **bị từ chối** (offset ngoài vùng, descriptor trỏ ra ngoài, ring hỏng) —
    /// **phải 0**; một địa chỉ rác không làm panic test.
    pub fn faults(&self) -> u32 {
        self.model.borrow().faults
    }

    /// Truy cập hook (bơm frame RX, đọc khung TX) — cùng mô hình với [`FakeBus`].
    pub fn with_hook<R>(&self, f: impl FnOnce(&mut H) -> R) -> R {
        f(&mut self.model.borrow_mut().hook)
    }

    /// Đọc device config như thiết bị (dùng để so evidence).
    pub fn device_config(&self) -> Vec<u8> {
        let model = self.model.borrow();
        model.device_cfg[..model.device_cfg_len].to_vec()
    }

    /// Offset của `used->idx` của `queue` **trong pool**, nếu queue đã cấu hình.
    fn used_idx_off(&self, queue: usize) -> Option<usize> {
        let model = self.model.borrow();
        let used_pa = model.queue_used[queue];
        let off = used_pa.checked_sub(self.base_pa)?;
        let off = usize::try_from(off).ok()?;
        Some(off + 2)
    }

    /// Thiết bị xử lý **một** entry `avail` của `queue` (nếu có), rồi cập nhật `used` ring.
    ///
    /// Không panic: mọi offset/địa chỉ lấy từ thanh ghi (driver ghi) đều được kiểm biên; sai ⇒
    /// `faults += 1` và bỏ qua (fail-closed, test thấy bằng số đếm).
    fn serve(&self, queue: u16) {
        let mut model = self.model.borrow_mut();
        let q = queue as usize;
        if q >= MAX_QUEUES || !model.ready(queue) {
            return;
        }
        let size = model.queue_size[q] as usize;
        let base_pa = self.base_pa;
        let (Some(desc_off), Some(avail_off), Some(used_off)) = (
            offset_of(base_pa, model.queue_desc[q]),
            offset_of(base_pa, model.queue_avail[q]),
            offset_of(base_pa, model.queue_used[q]),
        ) else {
            model.faults += 1;
            return;
        };
        let mut mem = self.mem.borrow_mut();
        let Some(avail_idx) = read_u16(&mem, avail_off + 2) else {
            model.faults += 1;
            return;
        };
        if avail_idx == model.used_idx[q] {
            return;
        }
        let slot = model.used_idx[q] as usize % size;
        let Some(head) = read_u16(&mem, avail_off + 4 + slot * 2) else {
            model.faults += 1;
            return;
        };
        // Duyệt chain: tối đa MAX_PARTS mảnh, chặn vòng lặp bằng `visited`.
        let mut parts = [Part::default(); MAX_PARTS];
        let mut count = 0usize;
        let mut index = head as usize;
        loop {
            if count == MAX_PARTS || index >= size {
                model.faults += 1;
                return;
            }
            let at = desc_off + index * 16;
            let (Some(addr), Some(len), Some(flags)) = (
                read_u64(&mem, at),
                read_u32(&mem, at + 8),
                read_u16(&mem, at + 12),
            ) else {
                model.faults += 1;
                return;
            };
            let Some(off) = offset_of(base_pa, addr) else {
                model.faults += 1;
                return;
            };
            let len = len as usize;
            if off.checked_add(len).is_none_or(|end| end > mem.len()) {
                model.faults += 1;
                return;
            }
            parts[count] = Part {
                off,
                len,
                device_writes: flags & DESC_F_WRITE != 0,
            };
            count += 1;
            if flags & DESC_F_NEXT == 0 {
                break;
            }
            let Some(next) = read_u16(&mem, at + 14) else {
                model.faults += 1;
                return;
            };
            index = next as usize;
        }
        // Hook thiết bị: `None` = chưa có dữ liệu ⇒ **giữ** entry (lần poll sau thử lại).
        let Some(written) = model.hook.serve(queue, &mut mem, &parts[..count]) else {
            return;
        };
        // Ghi `used.elem` (§2.7.8): `id` = head descriptor, `len` = byte thiết bị đã ghi.
        let elem = used_off + 4 + slot * 8;
        let Some(ring) = mem.get_mut(elem..elem + 8) else {
            model.faults += 1;
            return;
        };
        ring[0..4].copy_from_slice(&(head as u32).to_le_bytes());
        ring[4..8].copy_from_slice(&written.to_le_bytes());
        // Công bố `used->idx` **sau** khi elem xong (spec §2.7.8 / §2.7.13).
        let Some(idx_at) = mem.get_mut(used_off + 2..used_off + 4) else {
            model.faults += 1;
            return;
        };
        model.used_idx[q] = model.used_idx[q].wrapping_add(1);
        idx_at.copy_from_slice(&model.used_idx[q].to_le_bytes());
    }

    /// Nếu `off` là `used->idx` của một queue đã cấu hình ⇒ chạy thiết bị cho queue đó.
    fn poll(&self, off: usize) {
        for queue in 0..MAX_QUEUES as u16 {
            if self.used_idx_off(queue as usize) == Some(off) {
                self.serve(queue);
                return;
            }
        }
    }
}

/// PA → offset trong pool; `None` nếu PA dưới `base_pa` hoặc vượt `u64` (hàm tự do: `serve`
/// đang giữ `RefMut<DeviceModel>` nên **không** được mượn `&self`).
fn offset_of(base_pa: u64, pa: u64) -> Option<usize> {
    usize::try_from(pa.checked_sub(base_pa)?).ok()
}

/// Đọc `u16` little-endian trong biên; `None` nếu vượt (không panic).
fn read_u16(mem: &[u8], off: usize) -> Option<u16> {
    let bytes = mem.get(off..off + 2)?;
    Some(u16::from_le_bytes([bytes[0], bytes[1]]))
}

/// Đọc `u32` little-endian trong biên.
fn read_u32(mem: &[u8], off: usize) -> Option<u32> {
    let bytes = mem.get(off..off + 4)?;
    Some(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

/// Đọc `u64` little-endian trong biên.
fn read_u64(mem: &[u8], off: usize) -> Option<u64> {
    let bytes = mem.get(off..off + 8)?;
    let mut raw = [0u8; 8];
    raw.copy_from_slice(bytes);
    Some(u64::from_le_bytes(raw))
}

impl<H: DeviceHooks> DmaPool for FakeDma<H> {
    fn base_pa(&self) -> u64 {
        self.base_pa
    }

    fn capacity(&self) -> usize {
        self.mem.borrow().len()
    }

    fn bytes(&mut self) -> &mut [u8] {
        self.mem.get_mut()
    }

    fn alloc(&mut self, len: usize, align: usize) -> Option<Slice> {
        self.arena.alloc(self.base_pa, len, align)
    }

    fn free(&mut self, buf: Slice) -> bool {
        self.arena.free(buf)
    }

    fn sync_for_device(&mut self, off: usize, len: usize) {
        if off
            .checked_add(len)
            .is_none_or(|end| end > self.mem.borrow().len())
        {
            self.model.borrow_mut().faults += 1;
        }
    }

    fn sync_for_cpu(&mut self, off: usize, len: usize) {
        self.sync_for_device(off, len);
    }

    /// Poll `used->idx`: đây là **điểm duy nhất** driver chờ thiết bị ⇒ mô hình chạy ở đây.
    fn read_u16(&self, off: usize) -> u16 {
        self.poll(off);
        let mem = self.mem.borrow();
        match read_u16(&mem, off) {
            Some(value) => value,
            None => {
                self.model.borrow_mut().faults += 1;
                0
            }
        }
    }

    fn read_u8(&self, off: usize) -> u8 {
        match self.mem.borrow().get(off) {
            Some(value) => *value,
            None => {
                self.model.borrow_mut().faults += 1;
                0
            }
        }
    }
}

/// Truy cập model **chỉ đọc** từ test (không tái xuất `DeviceModel` — giữ private).
impl<H: DeviceHooks> FakeBus<H> {
    /// `device_status` hiện tại (driver đã ghi gì).
    pub fn status(&self) -> u8 {
        self.model.borrow().status
    }

    /// Feature driver đã đàm phán (hai trang).
    pub fn driver_features(&self) -> u64 {
        let model = self.model.borrow();
        ((model.driver_features[1] as u64) << 32) | model.driver_features[0] as u64
    }
}

// =============================================================================================
// Ba hook thiết bị — mỗi cái vài chục dòng; 3 driver W9 dùng lại không phải viết rig riêng.
// =============================================================================================

/// Hook **virtio-net**: TX nhận frame (bỏ `virtio_net_hdr`), RX **bơm** frame do test xếp hàng.
pub struct NetHook {
    rx: Vec<Vec<u8>>,
    tx: Vec<Vec<u8>>,
    header_bytes: usize,
}

impl NetHook {
    /// Hook với cỡ header modern ([`vifast_virtio::net::HDR_MODERN_BYTES`] = 12 B).
    pub fn new() -> Self {
        Self {
            rx: Vec::new(),
            tx: Vec::new(),
            header_bytes: vifast_virtio::net::HDR_MODERN_BYTES,
        }
    }

    /// Xếp một frame Ethernet để thiết bị bơm vào `rx` ở lần driver poll kế tiếp.
    pub fn push_frame(&mut self, frame: &[u8]) {
        self.rx.push(frame.to_vec());
    }

    /// Số frame đang chờ bơm.
    pub fn pending_rx(&self) -> usize {
        self.rx.len()
    }

    /// Các frame driver đã gửi (đã bỏ header) — bằng chứng `send_frame`.
    pub fn sent(&self) -> &[Vec<u8>] {
        &self.tx
    }
}

impl Default for NetHook {
    fn default() -> Self {
        Self::new()
    }
}

impl DeviceHooks for NetHook {
    fn serve(&mut self, queue: u16, mem: &mut [u8], parts: &[Part]) -> Option<u32> {
        if queue == 0 {
            // RX (0): một descriptor device-writable; ghi header 0 + frame.
            let frame = self.rx.first()?.clone();
            let part = parts.first()?;
            let total = self.header_bytes.checked_add(frame.len())?;
            if part.len < total || !part.device_writes {
                return None;
            }
            let slot = mem.get_mut(part.off..part.off + total)?;
            slot[..self.header_bytes].fill(0);
            slot[self.header_bytes..].copy_from_slice(&frame);
            self.rx.remove(0);
            Some(total as u32)
        } else {
            // TX (1): các mảnh device-readable = header + frame.
            let mut data = Vec::new();
            for part in parts.iter().filter(|part| !part.device_writes) {
                data.extend_from_slice(mem.get(part.off..part.off + part.len)?);
            }
            let total = data.len();
            let payload = if total >= self.header_bytes {
                data.split_off(self.header_bytes)
            } else {
                data
            };
            self.tx.push(payload);
            Some(total as u32)
        }
    }
}

/// Hook **virtio-blk**: đĩa RAM theo sector 512 B, `IN`/`OUT`/`FLUSH`, và mã lỗi cưỡng bức.
pub struct BlkHook {
    disk: Vec<u8>,
    sector_bytes: usize,
    fail: Option<u8>,
}

impl BlkHook {
    /// Đĩa giả đúng `disk` byte, sector 512 B (cỡ `virtio_blk_config` của driver).
    pub fn new(disk: &[u8]) -> Self {
        Self {
            disk: disk.to_vec(),
            sector_bytes: 512,
            fail: None,
        }
    }

    /// Cỡ sector (byte) — mặc định 512.
    pub fn with_sector_bytes(mut self, sector_bytes: usize) -> Self {
        self.sector_bytes = sector_bytes.max(1);
        self
    }

    /// Cưỡng bức status trả về (ca âm: `S_IOERR`/`S_UNSUPP`).
    pub fn fail_with(&mut self, status: u8) {
        self.fail = Some(status);
    }

    /// Bỏ cưỡng bức lỗi (thiết bị khoẻ lại).
    pub fn heal(&mut self) {
        self.fail = None;
    }

    /// Nội dung đĩa hiện tại (đọc sau các lệnh `OUT`).
    pub fn disk(&self) -> &[u8] {
        &self.disk
    }
}

impl DeviceHooks for BlkHook {
    fn serve(&mut self, _queue: u16, mem: &mut [u8], parts: &[Part]) -> Option<u32> {
        // Chain của blkdev: `[header 16B] [data…] [status 1B]` (FLUSH không có data).
        if parts.len() < 2 {
            return None;
        }
        let header = parts.first()?;
        let status = parts.last()?;
        let ty = read_u32(mem, header.off)?;
        let sector = read_u64(mem, header.off + 8)?;
        let data = &parts[1..parts.len() - 1];
        let mut ok = true;
        match ty {
            vifast_virtio::blk::T_IN => {
                let mut at = sector as usize * self.sector_bytes;
                for part in data {
                    match self.disk.get(at..at + part.len) {
                        Some(source) => {
                            let slot = mem.get_mut(part.off..part.off + part.len)?;
                            slot.copy_from_slice(source);
                        }
                        None => ok = false,
                    }
                    at = at.saturating_add(part.len);
                }
            }
            vifast_virtio::blk::T_OUT => {
                let mut at = sector as usize * self.sector_bytes;
                for part in data {
                    let source = mem.get(part.off..part.off + part.len)?;
                    match self.disk.get_mut(at..at + part.len) {
                        Some(slot) => slot.copy_from_slice(source),
                        None => ok = false,
                    }
                    at = at.saturating_add(part.len);
                }
            }
            vifast_virtio::blk::T_FLUSH => {}
            _ => ok = false,
        }
        let code = if !ok {
            vifast_virtio::blk::S_IOERR
        } else {
            self.fail.unwrap_or(vifast_virtio::blk::S_OK)
        };
        *mem.get_mut(status.off)? = code;
        Some(1)
    }
}

/// Hook **virtio-gpu**: 6 lệnh 2D của `KT-263` trả `RESP_OK_NODATA`; `GET_DISPLAY_INFO` trả
/// bảng mode **một** scanout (`width × height`, `enabled = 1`); lệnh lạ trả `RESP_ERR_UNSPEC`.
pub struct GpuHook {
    width: u32,
    height: u32,
    commands: Vec<u32>,
}

impl GpuHook {
    /// Hook trả mode `width × height` (khớp `gpudev::FB_WIDTH`/`FB_HEIGHT` khi gọi [`Self::new`]).
    pub fn new() -> Self {
        Self {
            width: vifast_virtio::gpudev::FB_WIDTH,
            height: vifast_virtio::gpudev::FB_HEIGHT,
            commands: Vec::new(),
        }
    }

    /// Đặt mode trả về (ca `resp_display` lệch kích thước).
    pub fn with_mode(mut self, width: u32, height: u32) -> Self {
        self.width = width;
        self.height = height;
        self
    }

    /// Các `type` lệnh driver đã gửi, theo thứ tự — bằng chứng chuỗi 2D.
    pub fn commands(&self) -> &[u32] {
        &self.commands
    }
}

impl Default for GpuHook {
    fn default() -> Self {
        Self::new()
    }
}

impl DeviceHooks for GpuHook {
    fn serve(&mut self, _queue: u16, mem: &mut [u8], parts: &[Part]) -> Option<u32> {
        // Chain gpu: `[cmd] [resp]` — resp là phần device-writable.
        let cmd = parts.first()?;
        let resp = parts.get(1)?;
        let type_ = read_u32(mem, cmd.off)?;
        self.commands.push(type_);
        let mut out = [0u8; vifast_virtio::gpu::RESP_DISPLAY_INFO_BYTES];
        let (resp_type, bytes) = match type_ {
            vifast_virtio::gpu::VIRTIO_GPU_CMD_GET_DISPLAY_INFO => (
                vifast_virtio::gpu::VIRTIO_GPU_RESP_OK_DISPLAY_INFO,
                vifast_virtio::gpu::RESP_DISPLAY_INFO_BYTES,
            ),
            vifast_virtio::gpu::VIRTIO_GPU_CMD_RESOURCE_CREATE_2D
            | vifast_virtio::gpu::VIRTIO_GPU_CMD_RESOURCE_DETACH_BACKING
            | vifast_virtio::gpu::VIRTIO_GPU_CMD_SET_SCANOUT
            | vifast_virtio::gpu::VIRTIO_GPU_CMD_RESOURCE_FLUSH
            | vifast_virtio::gpu::VIRTIO_GPU_CMD_TRANSFER_TO_HOST_2D
            | vifast_virtio::gpu::VIRTIO_GPU_CMD_RESOURCE_ATTACH_BACKING => (
                vifast_virtio::gpu::VIRTIO_GPU_RESP_OK_NODATA,
                vifast_virtio::gpu::CTRL_HDR_BYTES,
            ),
            _ => (
                vifast_virtio::gpu::VIRTIO_GPU_RESP_ERR_UNSPEC,
                vifast_virtio::gpu::CTRL_HDR_BYTES,
            ),
        };
        if resp.len < bytes {
            return None;
        }
        // `virtio_gpu_ctrl_hdr`: type u32, flags u32, fence u64, ctx_id u32, padding u32.
        out[0..4].copy_from_slice(&resp_type.to_le_bytes());
        if resp_type == vifast_virtio::gpu::VIRTIO_GPU_RESP_OK_DISPLAY_INFO {
            // `virtio_gpu_resp_display_info`: 16 × (`rect` 16 B + `enabled` 4 B + `flags` 4 B).
            let one = vifast_virtio::gpu::CTRL_HDR_BYTES;
            out[one..one + 4].copy_from_slice(&0u32.to_le_bytes()); // x
            out[one + 4..one + 8].copy_from_slice(&0u32.to_le_bytes()); // y
            out[one + 8..one + 12].copy_from_slice(&self.width.to_le_bytes());
            out[one + 12..one + 16].copy_from_slice(&self.height.to_le_bytes());
            out[one + 16..one + 20].copy_from_slice(&1u32.to_le_bytes()); // enabled
        }
        let slot = mem.get_mut(resp.off..resp.off + bytes)?;
        slot.copy_from_slice(&out[..bytes]);
        Some(bytes as u32)
    }
}

#[cfg(test)]
mod tests {
    use super::{BlkHook, DeviceHooks, FakeBus, GpuHook, NetHook, Part, MAX_QUEUES};
    use vifast_virtio::blk::T_IN;
    use vifast_virtio::dma::{DmaPool, DMA_PAGE_BYTES};
    use vifast_virtio::mmio::MmioBus;

    /// Một thiết bị "echo": ghi `0x5A` vào mảnh device-writable đầu tiên.
    struct EchoHook {
        seen: u32,
    }

    impl DeviceHooks for EchoHook {
        fn serve(&mut self, _queue: u16, mem: &mut [u8], parts: &[Part]) -> Option<u32> {
            self.seen += 1;
            let part = parts.iter().find(|part| part.device_writes)?;
            let slot = mem.get_mut(part.off..part.off + part.len)?;
            slot.fill(0x5A);
            Some(part.len as u32)
        }
    }

    const BASE_PA: u64 = 0x8000_0000;
    const DESC_OFF: usize = 0x000;
    const AVAIL_OFF: usize = 0x100;
    const USED_OFF: usize = 0x200;
    const BUF_OFF: usize = 0x300;

    /// Dựng queue 0 (size 8) qua **thanh ghi** như driver thật: trả (bus, dma) sẵn sàng.
    fn setup<H: DeviceHooks>(hook: H) -> (FakeBus<H>, super::FakeDma<H>) {
        let mut bus = FakeBus::new(hook);
        let mut dma = bus.dma(BASE_PA, DMA_PAGE_BYTES);
        // ---- chuỗi status tối thiểu (§2.4.2): ACK | DRIVER, đọc feature, FEATURES_OK, DRIVER_OK.
        let transport = bus.transport(0x1af4, 0x1000, 4);
        bus.write8(transport.common + 0x14, 0); // reset
        bus.write8(transport.common + 0x14, 1); // ACK
        bus.write8(transport.common + 0x14, 3); // ACK | DRIVER
        assert_eq!(bus.status(), 3);
        bus.write32(transport.common, 0);
        let low = bus.read32(transport.common + 0x04);
        bus.write32(transport.common + 0x08, 0);
        bus.write32(transport.common + 0x0c, low & 0xFF);
        bus.write8(transport.common + 0x14, 3 | 0x08); // FEATURES_OK
        assert_eq!(bus.status(), 3 | 0x08, "thiết bị chấp nhận FEATURES_OK");
        // ---- queue 0: size 8, ba vòng ring trong trang DMA.
        bus.write16(transport.common + 0x16, 0); // queue_select = 0
        bus.write16(transport.common + 0x18, 8); // queue_size
        bus.write64(transport.common + 0x20, BASE_PA + DESC_OFF as u64);
        bus.write64(transport.common + 0x28, BASE_PA + AVAIL_OFF as u64);
        bus.write64(transport.common + 0x30, BASE_PA + USED_OFF as u64);
        bus.write16(transport.common + 0x1c, 1); // queue_enable
        bus.write8(transport.common + 0x14, 3 | 0x08 | 0x04); // DRIVER_OK
                                                              // ---- driver publish một chain 2 mảnh: desc0 (read) NEXT → desc1 (write).
        write_u16(dma.bytes(), DESC_OFF + 12, 0x01); // desc0.flags = NEXT
        write_u64(dma.bytes(), DESC_OFF, BASE_PA + BUF_OFF as u64);
        write_u32(dma.bytes(), DESC_OFF + 8, 16);
        write_u16(dma.bytes(), DESC_OFF + 14, 1); // next = 1
        write_u64(dma.bytes(), DESC_OFF + 16, BASE_PA + (BUF_OFF + 64) as u64);
        write_u32(dma.bytes(), DESC_OFF + 16 + 8, 32);
        write_u16(dma.bytes(), DESC_OFF + 16 + 12, 0x02); // desc1.flags = WRITE
        write_u16(dma.bytes(), AVAIL_OFF + 2, 1); // avail->idx = 1
        write_u16(dma.bytes(), AVAIL_OFF + 4, 0); // ring[0] = head 0
        assert_eq!(transport.bar_size, super::FAKE_BAR_SIZE);
        (bus, dma)
    }

    fn write_u16(mem: &mut [u8], off: usize, value: u16) {
        mem[off..off + 2].copy_from_slice(&value.to_le_bytes());
    }

    fn write_u32(mem: &mut [u8], off: usize, value: u32) {
        mem[off..off + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn write_u64(mem: &mut [u8], off: usize, value: u64) {
        mem[off..off + 8].copy_from_slice(&value.to_le_bytes());
    }

    #[test]
    fn fake_mot_luong_hoan_tat_chain_va_ghi_used() {
        let (bus, mut dma) = setup(EchoHook { seen: 0 });
        assert_eq!(MAX_QUEUES, 2);
        // **Lần poll đầu tiên** `used->idx` (offset 0x202) chạy thiết bị: `avail->idx` (1) >
        // `used->idx` (0) ⇒ xử lý chain rồi công bố `used` — đúng chỗ driver thật chờ.
        let used = dma.read_u16(USED_OFF + 2);
        assert_eq!(used, 1, "hoàn tất đúng một entry");
        assert_eq!(
            u32::from_le_bytes(
                dma.bytes()[USED_OFF + 4..USED_OFF + 8]
                    .try_into()
                    .unwrap_or([0; 4])
            ),
            0,
            "used.elem.id = head descriptor (0)"
        );
        assert_eq!(
            u32::from_le_bytes(
                dma.bytes()[USED_OFF + 8..USED_OFF + 12]
                    .try_into()
                    .unwrap_or([0; 4])
            ),
            32,
            "used.elem.len = số byte thiết bị đã ghi"
        );
        // Hook đã ghi 0x5A vào mảnh device-writable (buffer thứ hai).
        assert!(dma.bytes()[BUF_OFF + 64..BUF_OFF + 96]
            .iter()
            .all(|b| *b == 0x5A));
        // Idempotent: `avail->idx == used->idx` ⇒ không hoàn tất lần hai.
        assert_eq!(dma.read_u16(USED_OFF + 2), 1);
        assert_eq!(dma.faults(), 0, "không descriptor nào trỏ ra ngoài");
        // Hook thực sự đã chạy (không phải model tự bịa `used`) — đúng một chain.
        assert_eq!(bus.with_hook(|hook| hook.seen), 1);
        // Doorbell: driver **không** notify trong ca này ⇒ 0 (ca của driver mới kiểm notify).
        assert_eq!(bus.doorbells(), 0);
    }

    #[test]
    fn fake_descriptor_tro_ra_ngoai_dma_fail_closed() {
        let (bus, mut dma) = setup(EchoHook { seen: 0 });
        // Sửa desc0 trỏ ra ngoài vùng DMA ⇒ thiết bị **không** hoàn tất, đếm fault.
        let transport = bus.transport(0x1af4, 0x1000, 4);
        // `Transport` giữ địa chỉ tuyệt đối; ghi lại desc qua DMA (driver sửa ring).
        write_u64(dma.bytes(), DESC_OFF, BASE_PA + 0x1_0000);
        assert_eq!(dma.read_u16(USED_OFF + 2), 0, "không hoàn tất entry hỏng");
        assert_eq!(dma.faults(), 1, "một fault cho descriptor ngoài vùng");
        assert_eq!(transport.common, bus.layout().common);
    }

    #[test]
    fn fake_refuse_features_ok_va_reset() {
        let mut bus = FakeBus::new(EchoHook { seen: 0 });
        let transport = bus.transport(0x1af4, 0x1000, 4);
        bus.write8(transport.common + 0x14, 0);
        bus.write8(transport.common + 0x14, 1 | 0x08); // xin FEATURES_OK
        assert_eq!(bus.status(), 1 | 0x08, "thiết bị khoẻ chấp nhận");
        bus.refuse_features_ok();
        bus.write8(transport.common + 0x14, 0);
        bus.write8(transport.common + 0x14, 1 | 0x08);
        assert_eq!(
            bus.status(),
            1,
            "thiết bị từ chối FEATURES_OK ⇒ bit 3 bị gỡ (§2.4.2 bước 5)"
        );
        // Đọc `num_queues` / device config là số **của thiết bị**, không hằng driver.
        assert_eq!(bus.read16(transport.common + 0x12), MAX_QUEUES as u16);
        bus.set_device_config(&[0x52, 0x54, 0x00, 0x12, 0x34, 0x56]);
        assert_eq!(bus.read8(transport.device_cfg), 0x52);
        assert_eq!(bus.read8(transport.device_cfg + 5), 0x56);
    }

    #[test]
    fn fake_notify_kiem_dia_chi_va_dem() {
        let bus = FakeBus::new(EchoHook { seen: 0 });
        let transport = bus.transport(0x1af4, 0x1000, 4);
        let dma = bus.dma(BASE_PA, DMA_PAGE_BYTES);
        // Đúng: notify + queue × multiplier.
        let mut bus = bus;
        bus.notify(transport.notify, 0);
        bus.notify(transport.notify + transport.notify_mul as u64, 1);
        assert_eq!(bus.doorbells(), 2);
        assert_eq!(bus.last_notify(), Some(1));
        assert_eq!(bus.faults(), 0);
        // Cùng **một** model: bộ đếm fault của DMA thấy đúng state của bus.
        assert_eq!(dma.faults(), 0);
        // Sai offset ⇒ **không** đếm doorbell, tăng fault (dùng chung với `dma.faults()`).
        bus.notify(transport.notify + 1, 0);
        assert_eq!(bus.doorbells(), 2);
        assert_eq!(bus.faults(), 1);
        assert_eq!(
            dma.faults(),
            1,
            "fault là **một** bộ đếm của model dùng chung"
        );
    }

    /// Đồng hồ bước tất định: mỗi lần đọc tiến 1 µs ⇒ vòng poll của driver hết hạn ngay.
    struct StepClock {
        now: u64,
    }

    impl vifast_virtio::netdev::Clock for StepClock {
        fn now(&mut self) -> u64 {
            let value = self.now;
            self.now = self.now.wrapping_add(1_000);
            value
        }
    }

    /// Cùng đồng hồ bước cho `blkdev`/`gpudev` (trait **khác** `netdev::Clock`: có thêm
    /// `deadline`/`spin_limit`). `deadline = None` ⇒ driver dùng `spin_limit` hữu hạn.
    impl vifast_virtio::blkdev::Clock for StepClock {
        fn now(&mut self) -> u64 {
            let value = self.now;
            self.now = self.now.wrapping_add(1_000);
            value
        }

        fn deadline(&mut self) -> Option<u64> {
            None
        }

        fn spin_limit(&self) -> u64 {
            4_096
        }
    }

    /// **Chứng minh rig dùng được cho W9**: chạy **driver thật** `netdev::Net` trên
    /// [`FakeBus`] + [`FakeDma`] — `init` (2 queue), `send_frame` (TX) và `recv_frame` (RX bơm
    /// frame) — 0 cap, 0 QEMU, 0 MMIO thật.
    #[test]
    fn fake_driver_net_that_di_tron_mot_vong() {
        use vifast_virtio::netdev::{Clock as _, Net};

        const MAC: [u8; 6] = [0x52, 0x54, 0x00, 0x12, 0x34, 0x56];
        let mut bus = FakeBus::new(NetHook::new());
        // `VIRTIO_F_VERSION_1` (bit 32) + `VIRTIO_NET_F_MAC` (bit 5) — đúng feature netdev cần.
        bus.set_features((1u64 << 32) | (1u64 << 5));
        bus.set_num_queues(2);
        bus.set_queue_size_max(16);
        bus.set_device_config(&MAC);
        let transport = bus.transport(0x1af4, 0x1000, 4);
        let mut dma = bus.dma(BASE_PA, DMA_PAGE_BYTES);
        let mut clock = StepClock { now: 0 };
        let net = Net::new();
        let report = net
            .init(&mut bus, &transport, &mut dma)
            .expect("Net::init trên thiết bị giả");
        assert_eq!(report.config.mac, MAC, "MAC đọc **từ** device config");
        assert_eq!(report.num_queues, 2);
        assert!(net.ready());
        assert_eq!(report.dma_pa, BASE_PA);
        // RX được arm ngay trong init ⇒ **một** doorbell.
        assert_eq!(bus.doorbells(), 1);
        // ---- TX: driver ghi frame; hook phải nhận đúng frame (đã bỏ virtio_net_hdr).
        let frame = [0xAAu8; 60];
        match net.send_frame(&mut bus, &mut dma, &mut clock, &frame, 10_000) {
            Ok(()) => {}
            Err(error) => panic!("send_frame: {error:?}"),
        }
        assert_eq!(bus.with_hook(|hook| hook.sent().len()), 1);
        assert_eq!(bus.with_hook(|hook| hook.sent()[0].clone()), frame);
        assert_eq!(bus.doorbells(), 2, "TX notify thêm một lần");
        // ---- RX: hook bơm frame trước, driver poll `used->idx` ⇒ nhận được.
        let inbound = [0x5Au8; 42];
        bus.with_hook(|hook| hook.push_frame(&inbound));
        let mut out = [0u8; 128];
        let now = clock.now();
        let _ = now;
        let received = net.recv_frame_wait(&mut bus, &mut dma, &mut clock, &mut out, 10_000);
        assert_eq!(received, Some(inbound.len()));
        assert_eq!(&out[..inbound.len()], &inbound);
        // Bộ đếm evidence: 0 descriptor rác, driver thấy đúng số frame.
        assert_eq!(dma.faults(), 0, "không descriptor nào trỏ ngoài vùng DMA");
        assert_eq!(net.stats().tx_frames, 1);
        assert_eq!(net.stats().rx_frames, 1);
        assert_eq!(net.stats().id_mismatch, 0);
        assert_eq!(net.stats().timeouts, 0);
    }

    /// Báo cáo PCI giả cho `gpudev::Gpu::init` (nhận `&PciReport`, không nhận `Transport`): bốn
    /// capability **đúng** vị trí [`FakeLayout`] để `Transport` do driver tự tính trùng với bus.
    fn gpu_report(layout: super::FakeLayout) -> vifast_virtio::pcibus::PciReport {
        use vifast_virtio::pci::{BarKind, CapType, VirtioCap, VirtioCaps};
        const fn cap(cap_type: CapType, offset: u32, length: u32) -> VirtioCap {
            VirtioCap {
                cap_type,
                bar: 4,
                offset,
                length,
            }
        }
        vifast_virtio::pcibus::PciReport {
            access: 1,
            ecam_base: 0,
            functions_seen: 1,
            bus: 0,
            dev: 6,
            func: 0,
            vendor: 0x1af4,
            device: 0x1050,
            class: 0x03_00_00,
            revision: 0,
            subclass: 0,
            prog_if: 0,
            header_type: 0,
            bar_index: 4,
            bar_kind: BarKind::Memory64,
            bar_size: super::FAKE_BAR_SIZE,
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

    /// **Chứng minh rig dùng được cho `blksrv`**: `Blk::init` + `read_sector` (sector 0 có chữ ký)
    /// + `write_sector` + đọc lại + `OutOfRange` **trước** khi chạm thiết bị.
    #[test]
    fn fake_driver_blk_that_di_tron_mot_vong() {
        use vifast_virtio::blk::BlkError;
        use vifast_virtio::blkdev::Blk;

        let mut disk = alloc::vec![0u8; 8 * 512];
        disk[..8].copy_from_slice(b"VIFASTOS");
        let mut bus = FakeBus::new(BlkHook::new(&disk));
        bus.set_features(1u64 << 32); // chỉ VERSION_1 (không FLUSH)
        bus.set_num_queues(1);
        bus.set_queue_size_max(8);
        // `virtio_blk_config`: capacity = 8 sector 512 B (u64 little-endian ở offset 0).
        bus.set_device_config(&8u64.to_le_bytes());
        let transport = bus.transport(0x1af4, 0x1001, 4);
        let mut dma = bus.dma(BASE_PA, DMA_PAGE_BYTES);
        let mut clock = StepClock { now: 0 };
        let blk = Blk::new();
        let report = blk
            .init(&mut bus, &transport, &mut dma)
            .expect("Blk::init trên thiết bị giả");
        assert_eq!(report.capacity, 8, "capacity đọc **từ** device config");
        assert_eq!(report.queue_size, 8);
        let mut sector = [0u8; 512];
        blk.read_sector(&mut bus, &mut dma, &mut clock, 0, &mut sector)
            .expect("đọc sector 0");
        assert_eq!(&sector[..8], b"VIFASTOS");
        let data = [0x5Au8; 512];
        blk.write_sector(&mut bus, &mut dma, &mut clock, 1, &data)
            .expect("ghi sector 1");
        let mut back = [0u8; 512];
        blk.read_sector(&mut bus, &mut dma, &mut clock, 1, &mut back)
            .expect("đọc lại sector 1");
        assert_eq!(back, data);
        // Ngoài capacity ⇒ `OutOfRange` **trước** khi lập request (0 descriptor thêm).
        assert_eq!(
            blk.read_sector(&mut bus, &mut dma, &mut clock, 8, &mut back)
                .err(),
            Some(BlkError::OutOfRange)
        );
        assert_eq!(dma.faults(), 0, "0 descriptor trỏ ra ngoài vùng DMA");
    }

    /// **Chứng minh rig dùng được cho `gpusrv`**: `Gpu::init` (nhận `&PciReport`) +
    /// `get_display_info` (408 B) + một lệnh 2D `RESP_OK_NODATA`.
    #[test]
    fn fake_driver_gpu_that_doc_display_info() {
        use vifast_virtio::gpudev::{Gpu, FB_HEIGHT, FB_WIDTH};

        let layout = super::FakeLayout::default();
        let mut bus = FakeBus::with_layout(GpuHook::new(), layout);
        bus.set_features(1u64 << 32);
        bus.set_num_queues(2);
        bus.set_queue_size_max(16);
        // `virtio_gpu_config`: events_read/events_clear = 0, num_scanouts = 1, num_capsets = 0.
        let mut config = [0u8; 16];
        config[8..12].copy_from_slice(&1u32.to_le_bytes());
        bus.set_device_config(&config);
        let report = gpu_report(layout);
        let mut dma = bus.dma(BASE_PA, DMA_PAGE_BYTES);
        let mut clock = StepClock { now: 0 };
        let gpu = Gpu::new();
        let gpu_report = gpu
            .init(&mut bus, &mut dma, &mut clock, &report, 0x9000_0000)
            .expect("Gpu::init trên thiết bị giả");
        assert_eq!(gpu_report.config.num_scanouts, 1);
        assert_eq!(gpu_report.fb_bytes, vifast_virtio::gpudev::FB_BYTES);
        let info = gpu
            .get_display_info(&mut bus, &mut dma, &mut clock)
            .expect("get_display_info");
        assert_eq!(info.pmodes[0].r.width, FB_WIDTH);
        assert_eq!(info.pmodes[0].r.height, FB_HEIGHT);
        assert_eq!(info.enabled_count(), 1);
        gpu.create_resource(&mut bus, &mut dma, &mut clock, FB_WIDTH, FB_HEIGHT)
            .expect("RESOURCE_CREATE_2D trả RESP_OK_NODATA");
        assert_eq!(
            bus.with_hook(|hook| hook.commands().to_vec()),
            alloc::vec![
                vifast_virtio::gpu::VIRTIO_GPU_CMD_GET_DISPLAY_INFO,
                vifast_virtio::gpu::VIRTIO_GPU_CMD_RESOURCE_CREATE_2D
            ]
        );
        assert_eq!(dma.faults(), 0, "0 descriptor trỏ ra ngoài vùng DMA");
    }

    #[test]
    fn fake_hook_net_blk_gpu_tra_loi_dung_chain() {
        // Net: TX hai mảnh (header 12 B + frame) ⇒ hook ghi nhận frame (bỏ header).
        let mut net = NetHook::new();
        let mut mem = [0u8; 128];
        mem[0..12].fill(0);
        mem[12..18].copy_from_slice(&[1, 2, 3, 4, 5, 6]);
        let parts = [
            Part {
                off: 0,
                len: 12,
                device_writes: false,
            },
            Part {
                off: 12,
                len: 6,
                device_writes: false,
            },
        ];
        assert_eq!(net.serve(1, &mut mem, &parts), Some(18));
        assert_eq!(net.sent(), &[[1u8, 2, 3, 4, 5, 6]]);
        // Blk: `IN` sector 0 đọc 8 byte đầu đĩa.
        let mut disk = [0u8; 512];
        disk[..8].copy_from_slice(b"VIFASTOS");
        let mut blk = BlkHook::new(&disk);
        let mut mem = [0u8; 64];
        write_u32(&mut mem, 0, T_IN);
        write_u64(&mut mem, 8, 0);
        let parts = [
            Part {
                off: 0,
                len: 16,
                device_writes: false,
            },
            Part {
                off: 16,
                len: 8,
                device_writes: true,
            },
            Part {
                off: 24,
                len: 1,
                device_writes: true,
            },
        ];
        assert_eq!(blk.serve(0, &mut mem, &parts), Some(1));
        assert_eq!(&mem[16..24], b"VIFASTOS");
        assert_eq!(mem[24], vifast_virtio::blk::S_OK);
        // Gpu: `GET_DISPLAY_INFO` trả 408 B đúng `RESP_OK_DISPLAY_INFO` + mode.
        let mut gpu = GpuHook::new().with_mode(800, 600);
        let mut mem = [0u8; 512];
        write_u32(
            &mut mem,
            0,
            vifast_virtio::gpu::VIRTIO_GPU_CMD_GET_DISPLAY_INFO,
        );
        let parts = [
            Part {
                off: 0,
                len: 24,
                device_writes: false,
            },
            Part {
                off: 32,
                len: 408,
                device_writes: true,
            },
        ];
        assert_eq!(
            gpu.serve(0, &mut mem, &parts),
            Some(vifast_virtio::gpu::RESP_DISPLAY_INFO_BYTES as u32)
        );
        let resp = &mem[32..32 + vifast_virtio::gpu::RESP_DISPLAY_INFO_BYTES];
        assert_eq!(
            u32::from_le_bytes(resp[0..4].try_into().unwrap_or([0; 4])),
            vifast_virtio::gpu::VIRTIO_GPU_RESP_OK_DISPLAY_INFO
        );
        assert_eq!(
            u32::from_le_bytes(resp[24 + 8..24 + 12].try_into().unwrap_or([0; 4])),
            800
        );
        assert_eq!(
            u32::from_le_bytes(resp[24 + 12..24 + 16].try_into().unwrap_or([0; 4])),
            600
        );
        assert_eq!(
            u32::from_le_bytes(resp[24 + 16..24 + 20].try_into().unwrap_or([0; 4])),
            1
        );
    }
}
