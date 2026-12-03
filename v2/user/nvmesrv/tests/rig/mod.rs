// SPDX-License-Identifier: MIT OR Apache-2.0
//! **Rig giả** cho host test của `vifast-nvmesrv` — `FakeMmio` + `FakeDma` + mô hình controller.
//!
//! # Vì sao rig nằm ở `tests/` (không phải `src/fake.rs`)
//!
//! Driver chỉ nói chuyện với thiết bị qua hai trait `Regs` và `DmaPool`, nên **toàn bộ** giao thức
//! kiểm được trên host — 0 cap, 0 VM, 0 QEMU (`D2-05`: đỏ trước; `KT-423g` mới là QEMU
//! `-device nvme`). Rig sống ở đây để lib **không** chứa mã `std`/`alloc` (ảnh U-mode không kéo).
//!
//! # Hợp đồng "thiết bị chạy khi bị poll" (không chia sẻ bộ nhớ thô, không `unsafe`)
//!
//! Thiết bị thật hoàn tất lệnh **bất đồng bộ**; trên host single-thread, điểm chờ **duy nhất** của
//! driver là vòng poll completion — nó đọc CQ qua `DmaPool::bytes()`. Vì vậy:
//!
//! * [`FakeMmio`] (thanh ghi) chỉ **ghi nhận** doorbell vào [`Model::pending`] (chia sẻ
//!   `Rc<RefCell<Model>>` — không phải bộ nhớ DMA);
//! * [`FakeDma::bytes()`] — lần chạm DMA kế tiếp — mới **xử lý** lệnh đang chờ, dùng chính
//!   `Vec<u8>` của nó làm RAM vật lý.
//!
//! Nhờ vậy `DmaPool::bytes(&mut self) -> &mut [u8]` vẫn trả tham chiếu **an toàn** (không có hai
//! `&mut` cùng lúc), đúng khuôn `vifast_virtio_u::fake` của `KT-420g`.
//!
//! # Nội dung
//!
//! | Thành phần | Vai |
//! |---|---|
//! | [`Model`] | thanh ghi `CAP`/`VS`/`CC`/`CSTS`/`AQA`/`ASQ`/`ACQ` + trạng thái queue + đĩa giả |
//! | [`FakeMmio`] | cài `Regs` trên BAR 16 KiB (thanh ghi + doorbell + chỗ cho bảng MSI-X) |
//! | [`FakeDma`] | cài `DmaPool` trên `Vec<u8>` giả làm RAM vật lý; `bytes()` xử lý lệnh đang chờ |
//! | [`Rig`] | dựng cả hai + mô hình, kèm bộ đếm `faults`/`doorbells`/`syncs` cho evidence test |

#![allow(dead_code)]

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::vec::Vec;

use vifast_nvmesrv::bus::{RegError, Regs};
use vifast_nvmesrv::proto::{
    self, aqa_acqs_entries, aqa_asqs_entries, cc_enabled, Completion, ControllerInfo,
    NamespaceInfo, StatusField, CQ_ENTRY_BYTES, PAGE_BYTES, SQ_ENTRY_BYTES,
};
use vifast_virtio::dma::{DmaBuf, DmaPool};

/// Cỡ BAR0 giả: 16 KiB = thanh ghi (0x0000–0x0FFF) + doorbell (0x1000–0x101F) + bảng MSI-X
/// (đặt ở 0x2000) + PBA (0x3000) — đúng cỡ BAR0 thật của controller NVMe tối thiểu.
pub const BAR_BYTES: usize = 0x4000;
/// Offset bảng MSI-X trong BAR0 giả (dùng cho test `msix`).
pub const MSIX_TABLE_OFFSET: u32 = 0x2000;
/// Offset bảng PBA trong BAR0 giả.
pub const MSIX_PBA_OFFSET: u32 = 0x3000;
/// Cỡ arena DMA mặc định: 64 KiB (đủ admin + I/O queue + đệm dữ liệu 16 KiB + trang PRP list).
pub const DMA_BYTES: usize = 64 * 1024;
/// Địa chỉ vật lý giả của byte đầu arena DMA (căn 4 KiB, khác 0).
pub const DMA_BASE_PA: u64 = 0x0080_0000;
/// Số namespace block mặc định (2048 × 512 B = 1 MiB).
pub const NSZE: u64 = 2048;
/// Cỡ logical block mặc định (byte).
pub const LBA_BYTES: u32 = 512;

/// Hai queue I/O mà mô hình đã nhận qua `CreateIOCQ`/`CreateIOSQ`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IoQueueState {
    /// Queue ID.
    pub qid: u16,
    /// Số entry.
    pub size: u16,
    /// PA vùng SQ.
    pub sq_pa: u64,
    /// PA vùng CQ.
    pub cq_pa: u64,
    /// Head của SQ (mô hình tiêu thụ).
    pub sq_head: u16,
    /// Tail của CQ (mô hình ghi).
    pub cq_tail: u16,
    /// Phase tag hiện tại của CQ.
    pub phase: bool,
}

/// Mô hình controller NVMe (thanh ghi + queue + đĩa) — **một** bản, chia sẻ qua `Rc<RefCell>`.
pub struct Model {
    /// `CAP` (mô hình **không** đổi giá trị này).
    pub cap: u64,
    /// `VS`.
    pub version: u32,
    /// `CC` thô.
    pub cc: u32,
    /// `CSTS` (mô hình tính: `RDY` từ `CC.EN` + `ready_on_cc`).
    pub csts: u32,
    /// `AQA`.
    pub aqa: u32,
    /// `ASQ` — PA vùng Admin SQ.
    pub asq: u64,
    /// `ACQ` — PA vùng Admin CQ.
    pub acq: u64,
    /// `NN` controller báo.
    pub nn: u32,
    /// `NSID` của namespace duy nhất.
    pub nsid: u32,
    /// `NSZE`.
    pub nsze: u64,
    /// Cỡ logical block (byte).
    pub lba_bytes: u32,
    /// `MDTS`.
    pub mdts: u8,
    /// `VWC[0]` — có volatile write cache.
    pub vwc: u8,
    /// Nội dung "ổ đĩa" (PA không liên quan — thiết bị DMA tới arena).
    pub disk: Vec<u8>,
    /// Head Admin SQ.
    pub admin_sq_head: u16,
    /// Tail Admin CQ.
    pub admin_cq_tail: u16,
    /// Phase Admin CQ.
    pub admin_phase: bool,
    /// CQ I/O đã tạo (chờ `CreateIOSQ`): `(qid, size, PA vùng CQ)`.
    pub io_cq: Option<(u16, u16, u64)>,
    /// Queue I/O đã tạo (sau `CreateIOSQ`).
    pub io: Option<IoQueueState>,
    /// Doorbell SQ đang chờ xử lý: `(qid, tail)`.
    pub pending: Vec<(u16, u16)>,
    /// Số lần driver reo doorbell (evidence test).
    pub doorbells: u32,
    /// Lỗi **tiêm** cho lệnh kế tiếp (test đường `NvmeError::Status`).
    pub fail_next: Option<StatusField>,
    /// `false` ⇒ ghi `CC.EN` **không** bật `CSTS.RDY` (test `NotReady`).
    pub ready_on_cc: bool,
    /// `false` ⇒ `Identify Namespace List` trả danh sách rỗng (test thiếu namespace).
    pub has_namespace: bool,
    /// Số I/O queue controller **cấp** khi `SetFeatures` (None = echo giá trị driver xin).
    pub granted_queues: Option<u16>,
    /// `true` ⇒ từ chối `CreateIOSQ` (test đường lỗi command-specific của driver).
    pub reject_iosq: bool,
    /// Số lệnh mô hình đã xử lý.
    pub commands: u32,
    /// Số lần copy dữ liệu PRP thành công.
    pub transfers: u32,
    /// PA đầu arena DMA (để đổi PA → offset).
    pub dma_base_pa: u64,
}

impl Model {
    /// Mô hình **lành** mặc định: CAP 1024 entry, NVMe 1.4, 1 namespace 2048 block 512 B.
    pub fn healthy() -> Self {
        let disk = vec![0u8; (NSZE * u64::from(LBA_BYTES)) as usize];
        Self {
            cap: fake_cap(),
            version: 0x0001_0400,
            cc: 0,
            csts: 0,
            aqa: 0,
            asq: 0,
            acq: 0,
            nn: 1,
            nsid: 1,
            nsze: NSZE,
            lba_bytes: LBA_BYTES,
            mdts: 5,
            vwc: 1,
            disk,
            admin_sq_head: 0,
            admin_cq_tail: 0,
            admin_phase: true,
            io_cq: None,
            io: None,
            pending: Vec::new(),
            doorbells: 0,
            fail_next: None,
            ready_on_cc: true,
            has_namespace: true,
            granted_queues: None,
            reject_iosq: false,
            commands: 0,
            transfers: 0,
            dma_base_pa: DMA_BASE_PA,
        }
    }

    /// Giá trị `CSTS` hiện tại từ `CC.EN` + `ready_on_cc`.
    pub fn csts_value(&self) -> u32 {
        let mut value = self.csts & !(proto::reg::CSTS_RDY | proto::reg::CSTS_CFS);
        if cc_enabled(self.cc) && self.ready_on_cc {
            value |= proto::reg::CSTS_RDY;
        }
        value
    }
}

/// `CAP` giả: `MQES = 1023` (1024 entry), `TO = 15` (7.500 ms), `DSTRD = 0`, `CSS[0] = 1` (NVM),
/// `MPSMIN = 0` (4 KiB), `MPSMAX = 0`.
pub const fn fake_cap() -> u64 {
    let mqes = 1023u64;
    let timeout: u64 = 15;
    let css_nvm: u64 = 1;
    mqes | (timeout << 24) | (css_nvm << 37)
}

// ---------------------------------------------------------------------------------------------
// FakeMmio — thanh ghi BAR0
// ---------------------------------------------------------------------------------------------

/// BAR0 giả: bytes thật (cho bảng MSI-X) + mặt nạ thanh ghi controller.
#[derive(Clone)]
pub struct FakeMmio {
    model: Rc<RefCell<Model>>,
    bar: Rc<RefCell<Vec<u8>>>,
    faults: Rc<Cell<u32>>,
}

impl FakeMmio {
    /// Cửa sổ mới trên `bar` (đã nạp `CAP`/`VS` sẵn) + `model`.
    pub fn new(
        model: Rc<RefCell<Model>>,
        bar: Rc<RefCell<Vec<u8>>>,
        faults: Rc<Cell<u32>>,
    ) -> Self {
        Self { model, bar, faults }
    }

    /// Số truy cập bị từ chối (ngoài BAR) — **phải bằng 0** trong test thường.
    pub fn faults(&self) -> u32 {
        self.faults.get()
    }

    /// Số doorbell driver đã reo (đọc từ mô hình).
    pub fn doorbells(&self) -> u32 {
        self.model.borrow().doorbells
    }

    /// Đọc `len` byte từ BAR; ngoài biên ⇒ tăng `faults` và `Err(OutOfWindow)`.
    fn bar_read(&self, off: usize, len: usize) -> Result<Vec<u8>, RegError> {
        let end = off.checked_add(len).ok_or(RegError::OutOfWindow)?;
        let bar = self.bar.borrow();
        if end > bar.len() {
            self.faults.set(self.faults.get() + 1);
            return Err(RegError::OutOfWindow);
        }
        Ok(bar[off..end].to_vec())
    }

    /// Ghi `len` byte vào BAR; ngoài biên ⇒ tăng `faults` và `Err(OutOfWindow)`.
    fn bar_write(&self, off: usize, bytes: &[u8]) -> Result<(), RegError> {
        let end = off.checked_add(bytes.len()).ok_or(RegError::OutOfWindow)?;
        let mut bar = self.bar.borrow_mut();
        if end > bar.len() {
            self.faults.set(self.faults.get() + 1);
            return Err(RegError::OutOfWindow);
        }
        bar[off..end].copy_from_slice(bytes);
        Ok(())
    }

    /// Phản ứng của thiết bị với một ghi thanh ghi 32 bit (vùng `0x0000–0x0FFF` + doorbell).
    fn decode_write(&self, off: usize, value: u32) {
        let mut model = self.model.borrow_mut();
        if off == proto::reg::CC {
            model.cc = value;
        } else if off == proto::reg::AQA {
            model.aqa = value;
        } else if off == proto::reg::ASQ {
            model.asq = (model.asq & 0xFFFF_FFFF_0000_0000) | u64::from(value);
        } else if off == proto::reg::ASQ + 4 {
            model.asq = (model.asq & 0xFFFF_FFFF) | (u64::from(value) << 32);
        } else if off == proto::reg::ACQ {
            model.acq = (model.acq & 0xFFFF_FFFF_0000_0000) | u64::from(value);
        } else if off == proto::reg::ACQ + 4 {
            model.acq = (model.acq & 0xFFFF_FFFF) | (u64::from(value) << 32);
        } else if (proto::reg::DOORBELL_BASE..proto::reg::DOORBELL_BASE + 0x20).contains(&off) {
            // Doorbell: `0x1000 + index * 4` (DSTRD = 0) — chẵn = SQ tail, lẻ = CQ head.
            let index = (off - proto::reg::DOORBELL_BASE) / 4;
            model.doorbells = model.doorbells.saturating_add(1);
            if index.is_multiple_of(2) {
                let qid = (index / 2) as u16;
                model.pending.push((qid, value as u16));
            }
        }
    }
}

impl Regs for FakeMmio {
    fn read32(&self, off: usize) -> Result<u32, RegError> {
        if off == proto::reg::CSTS {
            let value = self.model.borrow().csts_value();
            self.bar_write(off, &value.to_le_bytes())?;
            return Ok(value);
        }
        let bytes = self.bar_read(off, 4)?;
        Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    fn write32(&self, off: usize, value: u32) -> Result<(), RegError> {
        self.bar_write(off, &value.to_le_bytes())?;
        self.decode_write(off, value);
        Ok(())
    }

    fn read64(&self, off: usize) -> Result<u64, RegError> {
        let low = self.read32(off)?;
        let high = self.read32(off + 4)?;
        Ok(u64::from(low) | (u64::from(high) << 32))
    }

    fn write64(&self, off: usize, value: u64) -> Result<(), RegError> {
        // Hợp đồng của adapter thật: hai nửa 32 bit (BAR PCI chỉ bảo đảm truy cập 32 bit).
        self.write32(off, value as u32)?;
        self.write32(off + 4, (value >> 32) as u32)
    }
}

// ---------------------------------------------------------------------------------------------
// FakeDma — RAM vật lý (Vec<u8>) + máy chạy lệnh khi bị poll
// ---------------------------------------------------------------------------------------------

/// Arena DMA giả + "thiết bị" xử lý lệnh khi driver poll completion.
pub struct FakeDma {
    model: Rc<RefCell<Model>>,
    bytes: Vec<u8>,
    base_pa: u64,
    cursor: usize,
    faults: Rc<Cell<u32>>,
    syncs: Rc<Cell<u32>>,
}

impl FakeDma {
    /// Arena `bytes` byte tại PA `base_pa` trên `model`.
    pub fn new(
        model: Rc<RefCell<Model>>,
        base_pa: u64,
        bytes: usize,
        faults: Rc<Cell<u32>>,
    ) -> Self {
        Self {
            model,
            bytes: vec![0u8; bytes],
            base_pa,
            cursor: 0,
            faults,
            syncs: Rc::new(Cell::new(0)),
        }
    }

    /// Số truy cập DMA bị từ chối (offset ngoài arena).
    pub fn faults(&self) -> u32 {
        self.faults.get()
    }

    /// Số lần driver gọi `sync_for_device`/`sync_for_cpu`.
    pub fn syncs(&self) -> u32 {
        self.syncs.get()
    }

    /// Đổi PA của thiết bị thành offset trong `Vec<u8>` (None nếu ngoài arena).
    fn offset_of(&self, pa: u64) -> Option<usize> {
        let delta = pa.checked_sub(self.base_pa)?;
        let off = usize::try_from(delta).ok()?;
        if off < self.bytes.len() {
            Some(off)
        } else {
            None
        }
    }

    /// Xử lý **mọi** doorbell đang chờ (được gọi ở đầu `bytes()` — điểm poll duy nhất của driver).
    fn service(&mut self) {
        loop {
            let item = {
                let mut model = self.model.borrow_mut();
                model.pending.pop()
            };
            let Some(item) = item else { break };
            self.run_command(item.0, item.1);
        }
    }

    /// Thiết bị xử lý các entry SQ từ `head` tới `tail` của `qid`.
    fn run_command(&mut self, qid: u16, tail: u16) {
        let mut model = self.model.borrow_mut();
        let m: &mut Model = &mut model;
        // Hình học queue đang dùng (admin lấy từ AQA/ASQ/ACQ, I/O lấy từ Create*).
        let (sq_pa, sq_size, cq_pa, cq_size) = if qid == 0 {
            (
                m.asq,
                aqa_asqs_entries(m.aqa),
                m.acq,
                aqa_acqs_entries(m.aqa),
            )
        } else {
            match m.io {
                Some(io) if io.qid == qid => (io.sq_pa, io.size, io.cq_pa, io.size),
                _ => return,
            }
        };
        let (mut head, mut cq_tail, mut phase) = if qid == 0 {
            (m.admin_sq_head, m.admin_cq_tail, m.admin_phase)
        } else {
            match m.io {
                Some(io) => (io.sq_head, io.cq_tail, io.phase),
                None => return,
            }
        };
        let mut guard = 0u16;
        while head != tail {
            guard = guard.wrapping_add(1);
            if guard > sq_size {
                break;
            }
            let Some(cmd_off) = self.offset_of(sq_pa) else {
                return;
            };
            let at = cmd_off + head as usize * SQ_ENTRY_BYTES;
            let Some(raw) = self.bytes.get(at..at + SQ_ENTRY_BYTES) else {
                return;
            };
            let command = match proto::Command::parse(raw) {
                Ok(command) => command,
                Err(_) => return,
            };
            m.commands = m.commands.saturating_add(1);
            let (result, status) = execute(m, &mut self.bytes, command, qid == 0);
            let Some(cq_off) = self.offset_of(cq_pa) else {
                return;
            };
            let slot = cq_off + cq_tail as usize * CQ_ENTRY_BYTES;
            let Some(target) = self.bytes.get_mut(slot..slot + CQ_ENTRY_BYTES) else {
                return;
            };
            let completion = Completion::build(command.cid(), qid, head, result, status, phase);
            target.copy_from_slice(&completion.to_bytes());
            cq_tail = if cq_tail + 1 == cq_size {
                phase = !phase;
                0
            } else {
                cq_tail + 1
            };
            head = if head + 1 == sq_size { 0 } else { head + 1 };
        }
        if qid == 0 {
            m.admin_sq_head = head;
            m.admin_cq_tail = cq_tail;
            m.admin_phase = phase;
        } else if let Some(io) = m.io.as_mut() {
            io.sq_head = head;
            io.cq_tail = cq_tail;
            io.phase = phase;
        }
    }
}

impl DmaPool for FakeDma {
    fn base_pa(&self) -> u64 {
        self.base_pa
    }

    fn capacity(&self) -> usize {
        self.bytes.len()
    }

    fn bytes(&mut self) -> &mut [u8] {
        // Điểm poll duy nhất của driver ⇒ thiết bị hoàn tất lệnh ở đây.
        self.service();
        &mut self.bytes
    }

    fn alloc(&mut self, len: usize, align: usize) -> Option<DmaBuf> {
        if len == 0 || align == 0 || !align.is_power_of_two() {
            return None;
        }
        let off = (self.cursor + align - 1) & !(align - 1);
        let end = off.checked_add(len)?;
        if end > self.bytes.len() {
            return None;
        }
        self.cursor = end;
        Some(DmaBuf {
            off,
            len,
            pa: self.base_pa + off as u64,
        })
    }

    fn free(&mut self, buf: DmaBuf) -> bool {
        if buf.off + buf.len != self.cursor || buf.off > self.cursor {
            return false;
        }
        self.cursor = buf.off;
        true
    }

    fn sync_for_device(&mut self, off: usize, len: usize) {
        if off
            .checked_add(len)
            .is_some_and(|end| end <= self.bytes.len())
        {
            self.syncs.set(self.syncs.get() + 1);
        }
    }

    fn sync_for_cpu(&mut self, off: usize, len: usize) {
        if off
            .checked_add(len)
            .is_some_and(|end| end <= self.bytes.len())
        {
            self.syncs.set(self.syncs.get() + 1);
        }
    }

    fn read_u16(&self, off: usize) -> u16 {
        match self.bytes.get(off..off + 2) {
            Some(raw) => u16::from_le_bytes([raw[0], raw[1]]),
            None => 0,
        }
    }

    fn read_u8(&self, off: usize) -> u8 {
        match self.bytes.get(off) {
            Some(value) => *value,
            None => 0,
        }
    }

    fn zero(&mut self, buf: DmaBuf) {
        let end = buf.off + buf.len;
        if end <= self.bytes.len() {
            self.bytes[buf.off..end].fill(0);
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Rig — dựng cả hai + mô hình
// ---------------------------------------------------------------------------------------------

/// Trọn bộ "máy": mô hình controller + BAR0 + arena DMA (một arena cho một rig).
pub struct Rig {
    /// Mô hình controller (test đọc/đổi trạng thái).
    pub model: Rc<RefCell<Model>>,
    /// Bytes BAR0 (test `msix` đọc thẳng).
    pub bar: Rc<RefCell<Vec<u8>>>,
    /// Bộ đếm truy cập MMIO/DMA bị từ chối.
    pub faults: Rc<Cell<u32>>,
    /// Cỡ arena DMA.
    pub dma_bytes: usize,
}

impl Rig {
    /// Rig **lành**: controller bật `RDY`, 1 namespace 2048 block 512 B, arena 64 KiB.
    pub fn healthy() -> Self {
        Self::with_model(Model::healthy(), DMA_BYTES)
    }

    /// Rig trên mô hình tuỳ biến (test ca âm) — vẫn nạp `CAP`/`VS` vào BAR.
    pub fn with_model(model: Model, dma_bytes: usize) -> Self {
        let model = Rc::new(RefCell::new(model));
        let bar = Rc::new(RefCell::new(vec![0u8; BAR_BYTES]));
        {
            let cap = model.borrow().cap;
            let version = model.borrow().version;
            let mut bytes = bar.borrow_mut();
            bytes[proto::reg::CAP..proto::reg::CAP + 8].copy_from_slice(&cap.to_le_bytes());
            bytes[proto::reg::VS..proto::reg::VS + 4].copy_from_slice(&version.to_le_bytes());
        }
        Self {
            model,
            bar,
            faults: Rc::new(Cell::new(0)),
            dma_bytes,
        }
    }

    /// Cửa sổ thanh ghi (có thể clone nhiều lần — chỉ đọc/ghi `Rc`).
    pub fn mmio(&self) -> FakeMmio {
        FakeMmio::new(
            Rc::clone(&self.model),
            Rc::clone(&self.bar),
            Rc::clone(&self.faults),
        )
    }

    /// Arena DMA (một `FakeDma` cho một rig).
    pub fn dma(&self) -> FakeDma {
        let base = self.model.borrow().dma_base_pa;
        FakeDma::new(
            Rc::clone(&self.model),
            base,
            self.dma_bytes,
            Rc::clone(&self.faults),
        )
    }
}

// ---------------------------------------------------------------------------------------------
// Máy chạy lệnh — "thiết bị" trả lời theo đặc tả (đủ để driver sai thì đỏ)
// ---------------------------------------------------------------------------------------------

/// Chia `[pa, pa+len)` thành các đoạn `(offset trong arena, cỡ)` theo PRP1/PRP2 (1–2 trang hoặc
/// danh sách) — trả `None` nếu PRP hỏng (địa chỉ ngoài arena/danh sách sai).
fn segments(
    dma: &[u8],
    base_pa: u64,
    prp1: u64,
    prp2: u64,
    len: usize,
) -> Option<Vec<(usize, usize)>> {
    let off_of = |pa: u64| -> Option<usize> {
        let delta = pa.checked_sub(base_pa)?;
        let off = usize::try_from(delta).ok()?;
        if off < dma.len() {
            Some(off)
        } else {
            None
        }
    };
    if len == 0 {
        return None;
    }
    let page = PAGE_BYTES;
    let offset = (prp1 as usize) & (page - 1);
    let mut out = Vec::new();
    let first = (page - offset).min(len);
    out.push((off_of(prp1)?, first));
    let mut remaining = len - first;
    if remaining == 0 {
        return Some(out);
    }
    if remaining <= page {
        // Trường hợp 2 trang: PRP2 là địa chỉ trang thứ hai (căn trang).
        if prp2 & (page as u64 - 1) != 0 {
            return None;
        }
        out.push((off_of(prp2)?, remaining));
        return Some(out);
    }
    // Danh sách PRP: mỗi mục 8 B, trỏ các trang 2..n.
    if prp2 & (page as u64 - 1) != 0 {
        return None;
    }
    let mut index = 0usize;
    while remaining > 0 {
        let list_off = off_of(prp2)? + index * 8;
        let raw = dma.get(list_off..list_off + 8)?;
        let entry = u64::from_le_bytes([
            raw[0], raw[1], raw[2], raw[3], raw[4], raw[5], raw[6], raw[7],
        ]);
        if entry & (page as u64 - 1) != 0 {
            return None;
        }
        let take = remaining.min(page);
        out.push((off_of(entry)?, take));
        remaining -= take;
        index += 1;
        if index > proto::MAX_PRP_LIST_ENTRIES {
            return None;
        }
    }
    Some(out)
}

/// Chép giữa "đĩa" và các đoạn PRP; `to_device = true` là `Read` (đĩa → DMA).
fn transfer(
    dma: &mut [u8],
    segs: &[(usize, usize)],
    disk: &mut [u8],
    disk_off: usize,
    to_device: bool,
) -> bool {
    let mut cursor = disk_off;
    for (off, len) in segs {
        let Some(target) = dma.get_mut(*off..*off + *len) else {
            return false;
        };
        let Some(source) = disk.get_mut(cursor..cursor + *len) else {
            return false;
        };
        if to_device {
            target.copy_from_slice(source);
        } else {
            source.copy_from_slice(target);
        }
        cursor += *len;
    }
    true
}

/// Thực thi một command như controller thật; trả `(result, status)`.
///
/// `admin = true` khi lệnh đến từ **queue 0**: opcode admin và I/O **trùng số** (`0x00` = Delete
/// IOSQ *hoặc* Flush; `0x01` = Create IOSQ *hoặc* Write), nên phải chọn bảng opcode theo queue —
/// đúng như controller thật (một lệnh I/O gửi vào Admin SQ là `Invalid Opcode`).
fn execute(
    model: &mut Model,
    dma: &mut [u8],
    command: proto::Command,
    admin: bool,
) -> (u32, StatusField) {
    if let Some(status) = model.fail_next.take() {
        return (0, status);
    }
    if !admin {
        return execute_io(model, dma, command);
    }
    let nsid = command.nsid();
    match command.opcode() {
        proto::admin::IDENTIFY => {
            let kind = (command.dw10() & 0xFF) as u8;
            let page: Vec<u8> = match kind {
                proto::cns::CONTROLLER => {
                    let mut page = [0u8; proto::IDENTIFY_BYTES];
                    let info = ControllerInfo {
                        nn: model.nn,
                        mdts: model.mdts,
                        vwc: model.vwc,
                        ..ControllerInfo::sample(model.nn)
                    };
                    if info.encode(&mut page).is_err() {
                        return (0, StatusField::INTERNAL_ERROR);
                    }
                    page.to_vec()
                }
                proto::cns::NAMESPACE => {
                    if nsid != model.nsid {
                        return (0, StatusField::INVALID_NAMESPACE.with_dnr());
                    }
                    let mut page = [0u8; proto::IDENTIFY_BYTES];
                    let info = NamespaceInfo {
                        nsze: model.nsze,
                        ncap: model.nsze,
                        lba_bytes: model.lba_bytes,
                        ..NamespaceInfo::sample(model.nsze)
                    };
                    if info.encode(&mut page).is_err() {
                        return (0, StatusField::INTERNAL_ERROR);
                    }
                    page.to_vec()
                }
                proto::cns::NAMESPACE_LIST => {
                    // **`KT-423g-b`** — model **đúng** hành vi QEMU (`nvme_identify_nslist`):
                    // danh sách chỉ chứa các namespace có `nsid > min_nsid` (NSID của lệnh).
                    // Nhờ vậy lỗi "gửi NSID = 1 ⇒ bỏ sót namespace 1" **đỏ trên host** chứ không
                    // chỉ lộ trên QEMU (bài học `KT-423f`: model dễ dãi che lỗi thật).
                    let mut page = vec![0u8; proto::IDENTIFY_BYTES];
                    if model.has_namespace && model.nsid > nsid {
                        page[..4].copy_from_slice(&model.nsid.to_le_bytes());
                    }
                    page
                }
                _ => return (0, StatusField::INVALID_FIELD.with_dnr()),
            };
            let Some(segs) = segments(
                dma,
                model.dma_base_pa,
                command.prp1(),
                command.prp2(),
                page.len(),
            ) else {
                return (0, StatusField::PRP_OFFSET_INVALID.with_dnr());
            };
            let mut written = 0usize;
            for (off, len) in &segs {
                let Some(target) = dma.get_mut(*off..*off + *len) else {
                    return (0, StatusField::PRP_OFFSET_INVALID.with_dnr());
                };
                target.copy_from_slice(&page[written..written + *len]);
                written += *len;
            }
            (0, StatusField::SUCCESS)
        }
        proto::admin::SET_FEATURES => {
            let fid = (command.dw10() & 0xFF) as u8;
            if fid != proto::fid::NUMBER_OF_QUEUES && fid != proto::fid::VOLATILE_WC {
                return (0, StatusField::INVALID_FIELD.with_dnr());
            }
            let value = command.dw11();
            if fid == proto::fid::NUMBER_OF_QUEUES {
                if let Some(granted) = model.granted_queues {
                    return (
                        proto::number_of_queues_value(granted).unwrap_or(value),
                        StatusField::SUCCESS,
                    );
                }
            }
            (value, StatusField::SUCCESS)
        }
        proto::admin::GET_FEATURES => {
            let fid = (command.dw10() & 0xFF) as u8;
            if fid != proto::fid::NUMBER_OF_QUEUES {
                return (0, StatusField::INVALID_FIELD.with_dnr());
            }
            let granted = model.granted_queues.unwrap_or(1);
            (
                proto::number_of_queues_value(granted).unwrap_or(0),
                StatusField::SUCCESS,
            )
        }
        proto::admin::CREATE_IOCQ => {
            let dw10 = command.dw10();
            let qid = (dw10 & 0xFFFF) as u16;
            let size = ((dw10 >> 16) as u16).saturating_add(1);
            if qid == 0 || proto::check_queue_size(size).is_err() {
                return (0, StatusField::INVALID_QUEUE_SIZE.with_dnr());
            }
            if command.prp1() & (PAGE_BYTES as u64 - 1) != 0 {
                return (0, StatusField::PRP_OFFSET_INVALID.with_dnr());
            }
            model.io_cq = Some((qid, size, command.prp1()));
            (0, StatusField::SUCCESS)
        }
        proto::admin::CREATE_IOSQ => {
            let dw10 = command.dw10();
            let qid = (dw10 & 0xFFFF) as u16;
            let size = ((dw10 >> 16) as u16).saturating_add(1);
            let cqid = (command.dw11() >> 16) as u16;
            if qid == 0 || proto::check_queue_size(size).is_err() {
                return (0, StatusField::INVALID_QUEUE_SIZE.with_dnr());
            }
            if model.reject_iosq {
                return (0, StatusField::INVALID_QUEUE_ID.with_dnr());
            }
            let Some((cq_qid, cq_size, cq_pa)) = model.io_cq else {
                return (0, StatusField::INVALID_QUEUE_ID.with_dnr());
            };
            if cqid != cq_qid || cq_size != size {
                return (0, StatusField::INVALID_QUEUE_ID.with_dnr());
            }
            model.io = Some(IoQueueState {
                qid,
                size,
                sq_pa: command.prp1(),
                cq_pa,
                sq_head: 0,
                cq_tail: 0,
                phase: true,
            });
            (0, StatusField::SUCCESS)
        }
        proto::admin::DELETE_IOSQ | proto::admin::DELETE_IOCQ => {
            let qid = (command.dw10() & 0xFFFF) as u16;
            if qid == 0 {
                return (0, StatusField::INVALID_QUEUE_ID.with_dnr());
            }
            model.io = None;
            model.io_cq = None;
            (0, StatusField::SUCCESS)
        }
        _ => (0, StatusField::INVALID_OPCODE.with_dnr()),
    }
}

/// Bảng opcode **I/O** (chỉ có nghĩa trên queue I/O) — xem [`execute`].
fn execute_io(model: &mut Model, dma: &mut [u8], command: proto::Command) -> (u32, StatusField) {
    let nsid = command.nsid();
    match command.opcode() {
        proto::io::READ | proto::io::WRITE => {
            if nsid != model.nsid {
                return (0, StatusField::INVALID_NAMESPACE.with_dnr());
            }
            let slba = u64::from(command.dw10()) | (u64::from(command.dw11()) << 32);
            let blocks = (command.dw12() & 0xFFFF) + 1;
            if proto::check_lba(slba, blocks, model.nsze).is_err() {
                return (0, StatusField::LBA_OUT_OF_RANGE.with_dnr());
            }
            let length = blocks as usize * model.lba_bytes as usize;
            let Some(segs) = segments(
                dma,
                model.dma_base_pa,
                command.prp1(),
                command.prp2(),
                length,
            ) else {
                return (0, StatusField::PRP_OFFSET_INVALID.with_dnr());
            };
            let disk_off = slba as usize * model.lba_bytes as usize;
            let to_device = command.opcode() == proto::io::READ;
            if !transfer(dma, &segs, &mut model.disk, disk_off, to_device) {
                return (0, StatusField::DATA_TRANSFER_ERROR.with_dnr());
            }
            model.transfers = model.transfers.saturating_add(1);
            (0, StatusField::SUCCESS)
        }
        proto::io::FLUSH => (0, StatusField::SUCCESS),
        _ => (0, StatusField::INVALID_OPCODE.with_dnr()),
    }
}
