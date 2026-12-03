// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-423b`** (`D2-271`/`D2-274`/`D2-275` R2, W9b-1) — **driver NVMe poll** trên
//! [`Regs`] + [`DmaPool`] (0 `unsafe`, 0 cấp phát).
//!
//! # Ba tầng của crate
//!
//! ```text
//! proto.rs (byte/thanh ghi, thuần)      msix.rs (capability 0x11, hình học bảng)
//!                 \                        /
//!                  \──► dev.rs (tệp này) ──/   ← điều khiển controller: init/read/write/flush
//!                              │
//!                              ▼
//!             Regs (BAR0) + DmaPool (vùng DMA) — adapter thật hoặc rig giả
//! ```
//!
//! Driver **không** biết QEMU/PCI: caller (chương trình U-mode ở `programs/nvmesrv.rs`, `KT-423g`)
//! tìm thiết bị bằng `vifast_pcidrv`, `claim` BAR, cấp DMA rồi trao `(regs, dma)` cho
//! [`Nvme::new`]. Nhờ vậy toàn bộ chuỗi khởi tạo (reset → `AQA`/`ASQ`/`ACQ` → `CC.EN` →
//! `CSTS.RDY` → Identify ×3 → `SetFeatures` → `CreateIOCQ`/`CreateIOSQ`) kiểm được **trên host**
//! với `FakeMmio`/`FakeDma`, không cần `-device nvme` (đó là `KT-423g`).
//!
//! # Hợp đồng phần cứng `D2-275` Q5 #2
//!
//! * **Poll**, không ngắt: mỗi lệnh chờ completion qua **phase tag** của CQ; trần
//!   [`SPIN_LIMIT`] vòng ⇒ [`NvmeError::Timeout`], không treo tiến trình.
//! * **`IOVA = PA`**: ảnh sản phẩm `rv` không có IOMMU ⇒ [`attach`] (`IOSpace.Attach`) trả
//!   **`NotSupported` = 18** là **đường bình thường**; địa chỉ thiết bị là PA thật của `Frame`
//!   ([`pa_only`] kiểm căn trang + khác 0). [`map_io`] (`Frame.MapIo`) **cũng** trả 18: driver
//!   chưa cài bảng IOVA nên không được phép DMA qua IOVA (fail-closed — `D2-53` Q11).
//! * **Fail-closed**: mọi chặng hỏng trả [`NvmeError`] **có tên**; không PANIC, không `unwrap`.
//!
//! # Bộ đệm và biên
//!
//! Driver cấp **một lần** trong `new`: Admin SQ/CQ, Identify (4 KiB), đệm dữ liệu
//! [`DATA_BYTES`] (4 trang) và một trang **danh sách PRP**. `read`/`write` chỉ nhận transfer
//! `≤ DATA_BYTES` **và** `≤ MDTS` của controller ([`ControllerInfo::max_transfer_bytes`]) — vượt
//! là [`NvmeError::TransferTooLarge`] **trước** khi phát lệnh.
#![forbid(unsafe_code)]

use core::fmt;

use vifast_pcidrv::cap::BootCaps;
use vifast_pcidrv::error::DriverError;
use vifast_pcidrv::invoke::Invoke;
use vifast_pcidrv::scan::Bdf;
use vifast_virtio::dma::{DmaBuf, DmaPool};

use crate::bus::{RegError, Regs};
use crate::proto::{
    self, cap_css, cap_dstrd, cap_page_bytes, cap_queue_entries, cap_timeout_ms, check_lba,
    check_transfer_len, csts_fatal, csts_ready, reg, vs_major, vs_minor, Command, Completion,
    ControllerInfo, IoQueue, NamespaceInfo, ProtoError, StatusField, CQ_ENTRY_BYTES,
    IDENTIFY_BYTES, MAX_QUEUE_ENTRIES, MIN_QUEUE_ENTRIES, PAGE_BYTES, SQ_ENTRY_BYTES,
};

/// Trần vòng poll một lệnh (≈ vài ms trên QEMU `rv`) — thiết bị treo trả [`NvmeError::Timeout`].
pub const SPIN_LIMIT: u64 = 1 << 20;

/// Mã ABI **`NotSupported`** — tra **bảng** `vifast_abi::ERRORS` (sinh từ `spec/abi.toml`), không
/// chép số `18` (`D2-11`). Đây là mã mà [`attach`]/[`map_io`] trả (`D2-275` Q5 #2).
pub const NOT_SUPPORTED: u64 = abi_code("NotSupported");

/// Tra số hiệu lỗi theo **tên** trong bảng sinh từ spec.
///
/// Không có tên (spec đã đổi) ⇒ `u64::MAX` — một giá trị **không phải** mã ABI hợp lệ để lỗi lộ ra
/// ngay thay vì im lặng nhận mã sai (cùng khuôn `pcidrv::error`).
pub const fn abi_code(name: &str) -> u64 {
    let mut index = 0;
    while index < vifast_abi::ERRORS.len() {
        if str_eq(vifast_abi::ERRORS[index].0, name) {
            return vifast_abi::ERRORS[index].1 as u64;
        }
        index += 1;
    }
    u64::MAX
}

/// So hai `&str` trong `const fn` (chưa có `==` cho `str` ở ngữ cảnh const).
const fn str_eq(left: &str, right: &str) -> bool {
    let (left, right) = (left.as_bytes(), right.as_bytes());
    if left.len() != right.len() {
        return false;
    }
    let mut index = 0;
    while index < left.len() {
        if left[index] != right[index] {
            return false;
        }
        index += 1;
    }
    true
}

/// Cỡ đệm dữ liệu của driver (`4 × 4 KiB = 16 KiB` = 32 block 512 B) — đủ để đi qua **cả ba**
/// hình dạng PRP (1 trang, 2 trang, danh sách).
pub const DATA_BYTES: usize = 4 * PAGE_BYTES;

/// Số entry **mặc định** của Admin queue (1 trang SQ = 64 entry 64 B).
pub const ADMIN_ENTRIES: u16 = 64;

/// Số entry **mặc định** của I/O queue.
pub const IO_ENTRIES: u16 = 64;

/// Số I/O queue driver tạo (`qid = 1`); queue 0 là admin.
pub const IO_QUEUES: u16 = 1;

/// Buffer "rỗng" — `DmaBuf` của `vifast-virtio` không có `Default` (nó là **kết quả** của
/// `DmaPool::alloc`, không phải giá trị tuỳ ý cấp phát).
const NO_BUF: DmaBuf = DmaBuf {
    off: 0,
    len: 0,
    pa: 0,
};

// ---------------------------------------------------------------------------------------------
// Lỗi driver
// ---------------------------------------------------------------------------------------------

/// Lỗi của driver NVMe — **mỗi biến thể là một bất biến bị vi phạm**, không có "lỗi khác".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NvmeError {
    /// Thanh ghi MMIO bị cửa sổ BAR từ chối (biên/căn lề).
    Bus(RegError),
    /// `DmaPool::alloc` trả `None` — arena không đủ chỗ (fail-closed, không cấp chồng).
    Dma,
    /// Lõi giao thức từ chối tham số **trước** khi phát lệnh.
    Proto(ProtoError),
    /// Thiết bị trả trạng thái lỗi trong completion (mã + `DNR`).
    Status(StatusField),
    /// Hết trần [`SPIN_LIMIT`] vòng poll mà completion chưa tới — thiết bị treo.
    Timeout,
    /// `CSTS.RDY` không lên (hoặc không xuống) trong [`SPIN_LIMIT`] vòng.
    NotReady,
    /// `CSTS.CFS` — controller fatal status; driver dừng, không đoán.
    Fatal,
    /// `VS.MJR < 1` — không phải NVMe 1.x.
    Version,
    /// `CAP` không đủ điều kiện: `MQES < 1`, không hỗ trợ NVM command set, hoặc `MPSMIN` lạ.
    Capability,
    /// Controller báo `NN == 0` hoặc danh sách namespace rỗng — không có namespace để đọc/ghi.
    Namespace,
    /// Completion trả `CID` khác lệnh đang chờ (thiết bị/CQ hỏng) — không nhận bừa.
    CompletionId,
    /// Địa chỉ PA nằm ngoài vùng DMA đã cấp (offset hoặc `PA - base` tràn).
    Window,
    /// Transfer vượt `MDTS` của controller hoặc [`DATA_BYTES`] của driver.
    TransferTooLarge,
    /// `NSID`/`SLBA` ngoài namespace đã Identify.
    OutOfRange,
    /// Cấu hình [`Plan`] vô lý (0 entry, nhiều hơn 1 I/O queue ở `KT-423b`).
    Plan,
}

impl NvmeError {
    /// Tên để in evidence (`D2-102`: in **tên**, không in số trần).
    pub const fn name(self) -> &'static str {
        match self {
            NvmeError::Bus(_) => "Bus",
            NvmeError::Dma => "Dma",
            NvmeError::Proto(_) => "Proto",
            NvmeError::Status(_) => "Status",
            NvmeError::Timeout => "Timeout",
            NvmeError::NotReady => "NotReady",
            NvmeError::Fatal => "Fatal",
            NvmeError::Version => "Version",
            NvmeError::Capability => "Capability",
            NvmeError::Namespace => "Namespace",
            NvmeError::CompletionId => "CompletionId",
            NvmeError::Window => "Window",
            NvmeError::TransferTooLarge => "TransferTooLarge",
            NvmeError::OutOfRange => "OutOfRange",
            NvmeError::Plan => "Plan",
        }
    }

    /// Mã trạng thái NVMe **gốc** khi lỗi đến từ thiết bị (evidence in tên mã); `None` nếu lỗi
    /// phía driver. **Không** đoán mã cho các biến thể khác.
    pub const fn status(self) -> Option<StatusField> {
        match self {
            NvmeError::Status(status) => Some(status),
            NvmeError::Proto(error) => Some(error.status()),
            _ => None,
        }
    }

    /// Mã lỗi ABI (`vifast_abi::ERRORS`) khi lỗi là "không được hỗ trợ" — dùng cho evidence
    /// `err=18` của đường `Attach`/`MapIo` (`D2-275` Q5 #2).
    pub const fn abi_code(self) -> Option<u64> {
        match self {
            NvmeError::Proto(ProtoError::PageSize) => Some(NOT_SUPPORTED),
            _ => None,
        }
    }
}

impl From<RegError> for NvmeError {
    fn from(error: RegError) -> Self {
        NvmeError::Bus(error)
    }
}

impl From<ProtoError> for NvmeError {
    fn from(error: ProtoError) -> Self {
        NvmeError::Proto(error)
    }
}

// ---------------------------------------------------------------------------------------------
// Kế hoạch + báo cáo
// ---------------------------------------------------------------------------------------------

/// Kế hoạch dựng driver — **caller chọn số entry**, driver kiểm lại theo `CAP`/`MQES`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Plan {
    /// Số entry Admin SQ/CQ (2..=4096).
    pub admin_entries: u16,
    /// Số entry I/O SQ/CQ (2..=4096).
    pub io_entries: u16,
    /// Số I/O queue (chỉ `1` ở `KT-423b`; `0` = chế độ admin-only, dùng cho ca test).
    pub io_queues: u16,
    /// Trần vòng poll (test ca `Timeout` dùng trần nhỏ).
    pub spin_limit: u64,
}

impl Default for Plan {
    fn default() -> Self {
        Self {
            admin_entries: ADMIN_ENTRIES,
            io_entries: IO_ENTRIES,
            io_queues: IO_QUEUES,
            spin_limit: SPIN_LIMIT,
        }
    }
}

impl Plan {
    /// Kế hoạch **không** tạo I/O queue (chỉ khởi tạo + Identify) — dùng cho ca test admin-only.
    pub const fn admin_only() -> Self {
        Self {
            admin_entries: ADMIN_ENTRIES,
            io_entries: IO_ENTRIES,
            io_queues: 0,
            spin_limit: SPIN_LIMIT,
        }
    }

    /// Kiểm kế hoạch **trước** khi chạm phần cứng.
    pub fn check(&self) -> Result<(), NvmeError> {
        if self.admin_entries < MIN_QUEUE_ENTRIES
            || self.admin_entries > MAX_QUEUE_ENTRIES
            || self.io_entries < MIN_QUEUE_ENTRIES
            || self.io_entries > MAX_QUEUE_ENTRIES
        {
            return Err(NvmeError::Plan);
        }
        if self.io_queues > IO_QUEUES {
            return Err(NvmeError::Plan);
        }
        if self.spin_limit == 0 {
            return Err(NvmeError::Plan);
        }
        Ok(())
    }
}

/// Số đo khởi tạo + bộ đếm của driver — `Copy`, in evidence (`D2-102`: số lấy từ đây, không chép).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NvmeReport {
    /// `VS` — phiên bản controller trả.
    pub version: u32,
    /// `CAP` thô (64 bit).
    pub cap: u64,
    /// Số entry tối đa mỗi queue (`MQES + 1`).
    pub mqes_entries: u16,
    /// `CAP.DSTRD` — bước doorbell là `4 << DSTRD`.
    pub dstrd: u8,
    /// `CAP.TO × 500 ms` — timeout của controller.
    pub timeout_ms: u32,
    /// Cỡ trang bộ nhớ (`MPSMIN`) driver dùng.
    pub page_bytes: usize,
    /// `NN` — số namespace controller báo.
    pub nn: u32,
    /// `NSID` đang dùng (phần tử đầu của Active Namespace List).
    pub nsid: u32,
    /// `NSZE` — số logical block.
    pub nsze: u64,
    /// Cỡ logical block (byte).
    pub lba_bytes: u32,
    /// `MDTS` (0 = không giới hạn).
    pub mdts: u8,
    /// Số entry hai queue admin.
    pub admin_entries: u16,
    /// Số entry queue I/O (0 nếu không tạo).
    pub io_entries: u16,
    /// Số I/O queue đã tạo.
    pub io_queues: u16,
    /// PA vùng Admin SQ.
    pub admin_sq_pa: u64,
    /// PA vùng Admin CQ.
    pub admin_cq_pa: u64,
    /// PA vùng I/O SQ.
    pub io_sq_pa: u64,
    /// PA vùng I/O CQ.
    pub io_cq_pa: u64,
    /// PA đầu arena DMA (địa chỉ thiết bị — `IOVA = PA`).
    pub dma_base_pa: u64,
    /// Số lệnh đã phát.
    pub requests: u32,
    /// Số lệnh `Read`.
    pub reads: u32,
    /// Số lệnh `Write`.
    pub writes: u32,
    /// Số lệnh `Flush`.
    pub flushes: u32,
    /// Số completion trả lỗi.
    pub errors: u32,
    /// Số lần hết [`SPIN_LIMIT`].
    pub timeouts: u32,
}

impl NvmeReport {
    /// In **một dòng** evidence `# nvme: …` từ số đo — dùng cho `KT-423g` + test host.
    pub fn write_evidence<W: fmt::Write>(&self, out: &mut W) -> fmt::Result {
        writeln!(
            out,
            "# nvme: ver={}.{} cap=0x{:x} mqes={} dstrd={} to_ms={} page={} mdts={}",
            vs_major(self.version),
            vs_minor(self.version),
            self.cap,
            self.mqes_entries,
            self.dstrd,
            self.timeout_ms,
            self.page_bytes,
            self.mdts
        )?;
        writeln!(
            out,
            "# nvme: nn={} nsid={} nsze={} lba={} qa={} qi={} ioq={}",
            self.nn,
            self.nsid,
            self.nsze,
            self.lba_bytes,
            self.admin_entries,
            self.io_entries,
            self.io_queues
        )?;
        writeln!(
            out,
            "# nvme: pa=0x{:x} asq=0x{:x} acq=0x{:x} isq=0x{:x} icq=0x{:x}",
            self.dma_base_pa, self.admin_sq_pa, self.admin_cq_pa, self.io_sq_pa, self.io_cq_pa
        )?;
        writeln!(
            out,
            "# nvme: req={} rd={} wr={} flush={} err={} timeout={}",
            self.requests, self.reads, self.writes, self.flushes, self.errors, self.timeouts
        )
    }
}

// ---------------------------------------------------------------------------------------------
// Trạng thái một queue (SQ/CQ cùng cặp qid)
// ---------------------------------------------------------------------------------------------

/// Hai queue của driver (`Admin` + một `I/O`) — chỉ số mảng.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Queue 0 — admin (`ASQ`/`ACQ`).
    Admin = 0,
    /// Queue 1 — I/O (`CreateIOCQ`/`CreateIOSQ`).
    Io = 1,
}

impl Kind {
    const fn index(self) -> usize {
        self as usize
    }
}

/// Trạng thái **một** cặp SQ/CQ trong pool DMA.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Queue {
    /// Queue ID (`0` admin, `>= 1` I/O).
    pub qid: u16,
    /// Số entry (hai queue cùng cỡ — driver tạo đối xứng).
    pub size: u16,
    /// Offset vùng SQ trong pool DMA.
    pub sq_off: usize,
    /// Offset vùng CQ trong pool DMA.
    pub cq_off: usize,
    /// Tail của SQ (driver ghi vào đây, rồi reo doorbell).
    pub sq_tail: u16,
    /// Head của CQ (driver tiêu thụ entry ở đây).
    pub cq_head: u16,
    /// Phase tag **mong đợi** của CQ (`true` cho entry đầu sau reset).
    pub phase: bool,
}

impl Queue {
    /// Queue rỗng — chỉ dùng làm giá trị khởi tạo trước `bring_up`.
    const fn empty() -> Self {
        Self {
            qid: 0,
            size: 0,
            sq_off: 0,
            cq_off: 0,
            sq_tail: 0,
            cq_head: 0,
            phase: true,
        }
    }

    /// Tail kế tiếp sau khi tăng (quấn vòng theo `size`).
    const fn next_tail(self) -> u16 {
        if self.sq_tail + 1 == self.size {
            0
        } else {
            self.sq_tail + 1
        }
    }

    /// Head kế tiếp sau khi tiêu thụ một completion; `true` nếu **vừa quấn vòng** (đổi phase).
    const fn advance_head(&self) -> (u16, bool) {
        if self.cq_head + 1 == self.size {
            (0, true)
        } else {
            (self.cq_head + 1, false)
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Driver
// ---------------------------------------------------------------------------------------------

/// **Driver NVMe poll**: quản lý controller trên `R: Regs` + `D: DmaPool`.
///
/// Sở hữu `regs`/`dma` (không mượn) ⇒ một controller ↔ một driver; `DmaPool` cấp vùng một lần
/// trong [`Nvme::new`] nên không có `alloc`/`free` xen kẽ (bất biến LIFO của pool giữ nguyên).
pub struct Nvme<R: Regs, D: DmaPool> {
    regs: R,
    dma: D,
    cap: u64,
    version: u32,
    page: usize,
    queues: [Queue; 2],
    controller: ControllerInfo,
    namespace: NamespaceInfo,
    nsid: u32,
    data: DmaBuf,
    list: DmaBuf,
    identify: DmaBuf,
    spin_limit: u64,
    report: NvmeReport,
}

impl<R: Regs, D: DmaPool> Nvme<R, D> {
    /// Khởi tạo **đầy đủ** controller: reset → admin queue → `CC.EN` → Identify ×3 →
    /// `SetFeatures(Number of Queues)` → `CreateIOCQ`/`CreateIOSQ`.
    ///
    /// `Err` ở **bất kỳ** chặng nào ⇒ controller ở trạng thái chưa dùng được; caller **không**
    /// được phát lệnh I/O tiếp (`D2-53` Q11: không "gần đúng").
    pub fn new(regs: R, dma: D, plan: Plan) -> Result<Self, NvmeError> {
        plan.check()?;
        let mut driver = Self {
            regs,
            dma,
            cap: 0,
            version: 0,
            page: PAGE_BYTES,
            queues: [Queue::empty(); 2],
            controller: ControllerInfo::sample(0),
            namespace: NamespaceInfo::sample(1),
            nsid: 0,
            data: NO_BUF,
            list: NO_BUF,
            identify: NO_BUF,
            spin_limit: plan.spin_limit,
            report: NvmeReport::default(),
        };
        driver.bring_up(plan)?;
        Ok(driver)
    }

    // -- truy vấn ----------------------------------------------------------------

    /// Số đo + bộ đếm hiện tại (`Copy`).
    pub fn report(&self) -> NvmeReport {
        let mut report = self.report;
        report.version = self.version;
        report.cap = self.cap;
        report.page_bytes = self.page;
        report
    }

    /// Identify Controller **đã đọc thật** từ thiết bị.
    pub fn controller(&self) -> ControllerInfo {
        self.controller
    }

    /// Identify Namespace **đã đọc thật** từ thiết bị.
    pub fn namespace(&self) -> NamespaceInfo {
        self.namespace
    }

    /// `NSID` đang dùng (phần tử đầu của Active Namespace List).
    pub fn nsid(&self) -> u32 {
        self.nsid
    }

    /// Cỡ logical block (byte).
    pub fn lba_bytes(&self) -> u32 {
        self.namespace.lba_bytes
    }

    /// Số block của namespace (`NSZE`).
    pub fn blocks(&self) -> u64 {
        self.namespace.nsze
    }

    /// Cỡ trang bộ nhớ controller (`MPSMIN`).
    pub fn page_bytes(&self) -> usize {
        self.page
    }

    /// `CAP` thô.
    pub fn cap(&self) -> u64 {
        self.cap
    }

    // -- đọc/ghi -----------------------------------------------------------------

    /// `Read`: đọc `blocks` block từ `slba` vào `out` (dài **ít nhất** `blocks × lba_bytes`).
    pub fn read(&mut self, slba: u64, blocks: u32, out: &mut [u8]) -> Result<(), NvmeError> {
        let wanted = self.check_transfer(slba, blocks, out.len())?;
        // PRP cho đệm dữ liệu nội bộ (một lần cấp ở `new`).
        let prp = self.prp_for_data(wanted)?;
        let cid = self.next_cid();
        let command = proto::read(self.nsid, slba, blocks, prp, cid)?;
        self.dma.sync_for_device(self.data.off, wanted);
        self.submit(Kind::Io, command)?;
        self.report.reads = self.report.reads.saturating_add(1);
        self.dma.sync_for_cpu(self.data.off, wanted);
        let pool = self.dma.bytes();
        let source = pool
            .get(self.data.off..self.data.off + wanted)
            .ok_or(NvmeError::Window)?;
        out.get_mut(..wanted)
            .ok_or(NvmeError::Proto(ProtoError::BufferTooSmall))?
            .copy_from_slice(source);
        Ok(())
    }

    /// `Write`: ghi `data` (bội số của `lba_bytes`) vào các block từ `slba`.
    pub fn write(&mut self, slba: u64, data: &[u8]) -> Result<u32, NvmeError> {
        let lba = self.namespace.lba_bytes;
        if lba == 0 || !data.len().is_multiple_of(lba as usize) {
            return Err(NvmeError::Proto(ProtoError::BlocksOutOfRange));
        }
        let blocks = u32::try_from(data.len() / lba as usize).map_err(|_| NvmeError::OutOfRange)?;
        let wanted = self.check_transfer(slba, blocks, data.len())?;
        let prp = self.prp_for_data(wanted)?;
        // Chép **trước** khi phát lệnh: vùng DMA là nguồn duy nhất thiết bị đọc.
        {
            let pool = self.dma.bytes();
            let target = pool
                .get_mut(self.data.off..self.data.off + wanted)
                .ok_or(NvmeError::Window)?;
            target.copy_from_slice(&data[..wanted]);
        }
        self.dma.sync_for_device(self.data.off, wanted);
        let cid = self.next_cid();
        let command = proto::write(self.nsid, slba, blocks, prp, cid)?;
        self.submit(Kind::Io, command)?;
        self.report.writes = self.report.writes.saturating_add(1);
        Ok(blocks)
    }

    /// `Flush` — bắt buộc thiết bị đẩy cache xuống; controller không có `VWC` thì trả
    /// [`NvmeError::Capability`] **trước** khi phát lệnh (không gửi lệnh vô nghĩa).
    pub fn flush(&mut self) -> Result<(), NvmeError> {
        if self.controller.vwc & 1 == 0 {
            return Err(NvmeError::Capability);
        }
        let cid = self.next_cid();
        let command = proto::flush(self.nsid, cid)?;
        self.submit(Kind::Io, command)?;
        self.report.flushes = self.report.flushes.saturating_add(1);
        Ok(())
    }

    // -- nội bộ ------------------------------------------------------------------

    /// `CID` kế tiếp (16 bit, chỉ tăng; driver một lệnh một lúc nên không cần bảng in-flight).
    fn next_cid(&self) -> u16 {
        (self.report.requests & 0xFFFF) as u16
    }

    /// Kiểm `(slba, blocks, len)` theo namespace + `MDTS` + [`DATA_BYTES`].
    fn check_transfer(&self, slba: u64, blocks: u32, len: usize) -> Result<usize, NvmeError> {
        check_lba(slba, blocks, self.namespace.nsze)?;
        let wanted = check_transfer_len(len, blocks, self.namespace.lba_bytes)?;
        if wanted > DATA_BYTES {
            return Err(NvmeError::TransferTooLarge);
        }
        if let Some(max) = self.controller.max_transfer_bytes(self.page) {
            if wanted > max {
                return Err(NvmeError::TransferTooLarge);
            }
        }
        Ok(wanted)
    }

    /// Chọn hình dạng PRP cho `len` byte ở đệm dữ liệu nội bộ.
    fn prp_for_data(&mut self, len: usize) -> Result<proto::Prp, NvmeError> {
        if len == 0 {
            return Err(NvmeError::Proto(ProtoError::PrpLength));
        }
        if proto::Prp::total_pages(self.data.pa, len, self.page)? <= 2 {
            return Ok(proto::Prp::for_transfer(self.data.pa, len, self.page)?);
        }
        // > 2 trang: PRP2 = trang danh sách (đã cấp ở `new`); ghi địa chỉ các trang 2..n.
        let prp = proto::Prp::listed(self.data.pa, len, self.page, self.list.pa)?;
        let written = {
            let start = self.list.off;
            let end = start + self.page;
            let pool = self.dma.bytes();
            let slot = pool.get_mut(start..end).ok_or(NvmeError::Window)?;
            prp.fill_list(self.data.pa, len, self.page, slot)?
        };
        self.dma.sync_for_device(self.list.off, written);
        Ok(prp)
    }

    /// Cấp các vùng DMA một lần; `Err(NvmeError::Dma)` nếu arena không đủ.
    fn allocate(&mut self, plan: Plan) -> Result<(), NvmeError> {
        let admin_sq = self
            .dma
            .alloc(proto::sq_bytes(plan.admin_entries), PAGE_BYTES)
            .ok_or(NvmeError::Dma)?;
        let admin_cq = self
            .dma
            .alloc(proto::cq_bytes(plan.admin_entries), PAGE_BYTES)
            .ok_or(NvmeError::Dma)?;
        let identify = self
            .dma
            .alloc(IDENTIFY_BYTES, PAGE_BYTES)
            .ok_or(NvmeError::Dma)?;
        let data = self
            .dma
            .alloc(DATA_BYTES, PAGE_BYTES)
            .ok_or(NvmeError::Dma)?;
        let list = self
            .dma
            .alloc(PAGE_BYTES, PAGE_BYTES)
            .ok_or(NvmeError::Dma)?;
        self.dma.zero(admin_sq);
        self.dma.zero(admin_cq);
        self.dma.zero(data);
        self.dma.zero(list);
        self.queues[Kind::Admin.index()] = Queue {
            qid: 0,
            size: plan.admin_entries,
            sq_off: admin_sq.off,
            cq_off: admin_cq.off,
            sq_tail: 0,
            cq_head: 0,
            phase: true,
        };
        self.identify = identify;
        self.data = data;
        self.list = list;
        self.report.admin_sq_pa = admin_sq.pa;
        self.report.admin_cq_pa = admin_cq.pa;
        self.report.dma_base_pa = self.dma.base_pa();
        Ok(())
    }

    /// Chuỗi khởi tạo theo spec §3.5 (controller initialization).
    fn bring_up(&mut self, plan: Plan) -> Result<(), NvmeError> {
        // (1) CAP/VS — kiểm khả năng tối thiểu **trước** khi cấp DMA.
        self.cap = self.regs.read64(reg::CAP)?;
        self.version = self.regs.read32(reg::VS)?;
        self.report.cap = self.cap;
        self.report.version = self.version;
        self.report.mqes_entries = cap_queue_entries(self.cap);
        self.report.dstrd = cap_dstrd(self.cap);
        self.report.timeout_ms = cap_timeout_ms(self.cap);
        if vs_major(self.version) < 1 {
            return Err(NvmeError::Version);
        }
        if cap_queue_entries(self.cap) < MIN_QUEUE_ENTRIES || cap_css(self.cap) & 1 == 0 {
            return Err(NvmeError::Capability);
        }
        self.page = cap_page_bytes(self.cap).ok_or(NvmeError::Capability)?;
        proto::check_page_bytes(self.page)?;
        self.report.page_bytes = self.page;

        // (2) Reset: nếu controller đang bật, tắt (`CC.EN = 0`) và chờ `CSTS.RDY` xuống.
        let csts = self.regs.read32(reg::CSTS)?;
        if csts_fatal(csts) {
            return Err(NvmeError::Fatal);
        }
        if csts_ready(csts) {
            self.regs.write32(reg::CC, 0)?;
            self.spin_until(|| match self.regs.read32(reg::CSTS) {
                Ok(value) => !csts_ready(value),
                Err(_) => false,
            })?;
        }

        // (3) Admin queue + `CC.EN`.
        let admin_entries = plan.admin_entries.min(self.report.mqes_entries);
        if admin_entries < MIN_QUEUE_ENTRIES {
            return Err(NvmeError::Capability);
        }
        let capped = Plan {
            admin_entries,
            ..plan
        };
        self.allocate(capped)?;
        self.regs
            .write32(reg::AQA, proto::aqa_value(admin_entries, admin_entries)?)?;
        let admin = self.queue(Kind::Admin);
        self.regs.write64(reg::ASQ, self.pa_of(admin.sq_off))?;
        self.regs.write64(reg::ACQ, self.pa_of(admin.cq_off))?;
        self.regs.write32(
            reg::CC,
            proto::cc_enable(self.page, reg::CC_IOSQES_64B, reg::CC_IOCQES_16B)?,
        )?;
        self.spin_until(|| match self.regs.read32(reg::CSTS) {
            Ok(value) => csts_ready(value),
            Err(_) => false,
        })?;
        if csts_fatal(self.regs.read32(reg::CSTS)?) {
            return Err(NvmeError::Fatal);
        }
        self.report.admin_entries = admin_entries;

        // (4) Identify Controller.
        self.identify_controller()?;
        // (5) Namespace đầu tiên: Active Namespace List → Identify Namespace.
        if self.controller.nn == 0 {
            return Err(NvmeError::Namespace);
        }
        self.identify_namespace()?;
        // (6) Số I/O queue: SetFeatures(Number of Queues).
        self.negotiate_queues(plan.io_queues)?;
        // (7) Tạo cặp I/O queue (nếu kế hoạch cần).
        if plan.io_queues > 0 {
            self.create_io_queues(plan.io_entries)?;
        }
        self.fill_report();
        Ok(())
    }

    /// Vòng chờ có biên: `Ok` khi `ready()` đúng; hết [`SPIN_LIMIT`] ⇒ [`NvmeError::NotReady`].
    fn spin_until<F: FnMut() -> bool>(&self, mut ready: F) -> Result<(), NvmeError> {
        let mut spins = 0u64;
        while spins < self.spin_limit {
            if ready() {
                return Ok(());
            }
            spins += 1;
        }
        Err(NvmeError::NotReady)
    }

    /// Queue hiện tại (bản `Copy` — tránh mượn `self.queues` khi cần `self.dma`/`self.regs`).
    fn queue(&self, kind: Kind) -> Queue {
        self.queues[kind.index()]
    }

    /// PA của offset trong pool (địa chỉ thiết bị — `IOVA = PA`).
    fn pa_of(&self, off: usize) -> u64 {
        self.dma.base_pa() + off as u64
    }

    /// Phát **một** lệnh admin/I/O rồi chờ completion của đúng `cid`.
    fn submit(&mut self, kind: Kind, command: Command) -> Result<Completion, NvmeError> {
        let cap = self.cap;
        let mut queue = self.queue(kind);
        if queue.size < MIN_QUEUE_ENTRIES {
            return Err(NvmeError::Plan);
        }
        let entry = queue.sq_off + queue.sq_tail as usize * SQ_ENTRY_BYTES;
        let bytes = command.to_bytes();
        {
            let pool = self.dma.bytes();
            let slot = pool
                .get_mut(entry..entry + SQ_ENTRY_BYTES)
                .ok_or(NvmeError::Window)?;
            slot.copy_from_slice(&bytes);
        }
        self.dma.sync_for_device(entry, SQ_ENTRY_BYTES);
        queue.sq_tail = queue.next_tail();
        self.queues[kind.index()] = queue;
        self.regs.fence();
        let doorbell = proto::doorbell_offset(cap, queue.qid, false).ok_or(NvmeError::Window)?;
        self.regs.write32(doorbell, u32::from(queue.sq_tail))?;
        self.report.requests = self.report.requests.saturating_add(1);
        self.wait_completion(kind, command.cid())
    }

    /// Chờ completion của `cid` trong CQ của `kind` (poll phase tag, có biên).
    fn wait_completion(&mut self, kind: Kind, cid: u16) -> Result<Completion, NvmeError> {
        let cap = self.cap;
        let mut queue = self.queue(kind);
        let mut spins = 0u64;
        loop {
            if spins >= self.spin_limit {
                self.report.timeouts = self.report.timeouts.saturating_add(1);
                return Err(NvmeError::Timeout);
            }
            spins += 1;
            let base = queue.cq_off + queue.cq_head as usize * CQ_ENTRY_BYTES;
            let parsed = {
                let pool = self.dma.bytes();
                let raw = pool
                    .get(base..base + CQ_ENTRY_BYTES)
                    .ok_or(NvmeError::Window)?;
                Completion::parse(raw)?
            };
            if parsed.phase() != queue.phase {
                continue;
            }
            // Tiêu thụ: tăng head (quấn vòng ⇒ đổi phase) rồi reo doorbell CQ.
            let (head, wrapped) = queue.advance_head();
            queue.cq_head = head;
            if wrapped {
                queue.phase = !queue.phase;
            }
            self.queues[kind.index()] = queue;
            let doorbell = proto::doorbell_offset(cap, queue.qid, true).ok_or(NvmeError::Window)?;
            self.regs.write32(doorbell, u32::from(queue.cq_head))?;
            if parsed.cid() != cid {
                return Err(NvmeError::CompletionId);
            }
            let status = parsed.status_field();
            if !status.is_success() {
                self.report.errors = self.report.errors.saturating_add(1);
                return Err(NvmeError::Status(status));
            }
            return Ok(parsed);
        }
    }

    /// `Identify Controller` — trang 4 KiB ở `self.identify`.
    fn identify_controller(&mut self) -> Result<(), NvmeError> {
        let cid = self.next_cid();
        let command = proto::identify(
            proto::cns::CONTROLLER,
            0,
            self.pa_of(self.identify.off),
            cid,
        )?;
        self.submit(Kind::Admin, command)?;
        self.dma.sync_for_cpu(self.identify.off, IDENTIFY_BYTES);
        let controller = {
            let pool = self.dma.bytes();
            let page = pool
                .get(self.identify.off..self.identify.off + IDENTIFY_BYTES)
                .ok_or(NvmeError::Window)?;
            ControllerInfo::parse(page)?
        };
        self.controller = controller;
        Ok(())
    }

    /// `Identify Namespace List` → NSID đầu tiên; rồi `Identify Namespace` cho NSID đó.
    ///
    /// **`KT-423g-b` (đo trên QEMU `-device nvme`)**: `CNS = 02h` trả các namespace có `NSID`
    /// **lớn hơn** `NSID` của lệnh (spec §5.15.4). Bản trước gửi `NSID = 1` ⇒ QEMU bỏ qua
    /// namespace `1` và trả danh sách rỗng ⇒ `NvmeError::Namespace`. Quét lần đầu phải gửi
    /// **`NSID = 0`** (cùng giá trị Linux dùng: `nvme_scan_ns_list` bắt đầu từ `0`).
    fn identify_namespace(&mut self) -> Result<(), NvmeError> {
        // (a) Danh sách namespace: mảng `u32` NSID kết thúc bằng 0.
        let cid = self.next_cid();
        let command = proto::identify(
            proto::cns::NAMESPACE_LIST,
            0,
            self.pa_of(self.identify.off),
            cid,
        )?;
        self.submit(Kind::Admin, command)?;
        self.dma.sync_for_cpu(self.identify.off, IDENTIFY_BYTES);
        let nsid = {
            let pool = self.dma.bytes();
            let page = pool
                .get(self.identify.off..self.identify.off + 8)
                .ok_or(NvmeError::Window)?;
            u32::from_le_bytes([page[0], page[1], page[2], page[3]])
        };
        if nsid == 0 {
            return Err(NvmeError::Namespace);
        }
        // (b) Namespace đó.
        let cid = self.next_cid();
        let command = proto::identify(
            proto::cns::NAMESPACE,
            nsid,
            self.pa_of(self.identify.off),
            cid,
        )?;
        self.submit(Kind::Admin, command)?;
        self.dma.sync_for_cpu(self.identify.off, IDENTIFY_BYTES);
        let namespace = {
            let pool = self.dma.bytes();
            let page = pool
                .get(self.identify.off..self.identify.off + IDENTIFY_BYTES)
                .ok_or(NvmeError::Window)?;
            NamespaceInfo::parse(page)?
        };
        self.namespace = namespace;
        self.nsid = nsid;
        Ok(())
    }

    /// `SetFeatures(Number of Queues)` — controller trả số queue **thật** đã cấp.
    fn negotiate_queues(&mut self, wanted: u16) -> Result<(), NvmeError> {
        if wanted == 0 {
            self.report.io_queues = 0;
            return Ok(());
        }
        let value = proto::number_of_queues_value(wanted)?;
        let cid = self.next_cid();
        let command = proto::set_features(proto::fid::NUMBER_OF_QUEUES, value, cid)?;
        let completion = self.submit(Kind::Admin, command)?;
        let (ncqr, nsqr) = proto::decode_number_of_queues(completion.result);
        let granted = ncqr.min(nsqr);
        if granted < 1 {
            return Err(NvmeError::Capability);
        }
        self.report.io_queues = granted.min(wanted);
        Ok(())
    }

    /// `CreateIOCQ(1)` rồi `CreateIOSQ(1)` — vùng queue cấp từ **cùng** pool DMA.
    fn create_io_queues(&mut self, wanted_entries: u16) -> Result<(), NvmeError> {
        let entries = wanted_entries.min(self.report.mqes_entries);
        if entries < MIN_QUEUE_ENTRIES {
            return Err(NvmeError::Capability);
        }
        let sq = self
            .dma
            .alloc(proto::sq_bytes(entries), PAGE_BYTES)
            .ok_or(NvmeError::Dma)?;
        let cq = self
            .dma
            .alloc(proto::cq_bytes(entries), PAGE_BYTES)
            .ok_or(NvmeError::Dma)?;
        self.dma.zero(sq);
        self.dma.zero(cq);
        self.queues[Kind::Io.index()] = Queue {
            qid: 1,
            size: entries,
            sq_off: sq.off,
            cq_off: cq.off,
            sq_tail: 0,
            cq_head: 0,
            phase: true,
        };
        self.report.io_sq_pa = sq.pa;
        self.report.io_cq_pa = cq.pa;
        self.report.io_entries = entries;

        // CQ trước, SQ sau (spec §3.6: không có SQ nào trỏ vào CQ chưa tồn tại).
        let cq_config = IoQueue {
            qid: 1,
            size: entries,
            cqid: 0,
            iv: 0,
            interrupts: false,
            prp1: cq.pa,
        };
        let cid = self.next_cid();
        let command = proto::create_iocq(&cq_config, cid)?;
        self.submit(Kind::Admin, command)?;

        let sq_config = IoQueue {
            qid: 1,
            size: entries,
            cqid: 1,
            iv: 0,
            interrupts: false,
            prp1: sq.pa,
        };
        let cid = self.next_cid();
        let command = proto::create_iosq(&sq_config, cid)?;
        self.submit(Kind::Admin, command)?;
        Ok(())
    }

    /// Chép số đo cuối chuỗi khởi tạo vào [`NvmeReport`] (giữ bộ đếm đã có).
    fn fill_report(&mut self) {
        let controller = self.controller;
        let namespace = self.namespace;
        self.report.nn = controller.nn;
        self.report.mdts = controller.mdts;
        self.report.nsid = self.nsid;
        self.report.nsze = namespace.nsze;
        self.report.lba_bytes = namespace.lba_bytes;
    }

    /// Chép số đo lỗi đang có (dùng cho test in evidence).
    pub fn counters(&self) -> (u32, u32, u32, u32, u32, u32) {
        let report = self.report;
        (
            report.requests,
            report.reads,
            report.writes,
            report.flushes,
            report.errors,
            report.timeouts,
        )
    }
}

// ---------------------------------------------------------------------------------------------
// Định vị U-mode: IOVA = PA (`D2-275` Q5 #2)
// ---------------------------------------------------------------------------------------------

/// `IOSpace.Attach` — **luôn** `Err(NotSupported)` (mã **18**) ở `KT-423b`.
///
/// Ảnh sản phẩm `rv` không có IOMMU, và driver **chưa** cài `Frame.MapIo` cho bảng IOVA. Trả
/// `Ok` giả ở đây sẽ khiến driver DMA qua địa chỉ IOVA mà chưa có bảng ⇒ ghi vào RAM của người
/// khác (`D2-53` Q11). Vì vậy đây là **hàm cố ý hỏng**: caller coi `NotSupported` là **đường
/// bình thường** và dùng [`pa_only`] thay thế.
pub fn attach<I: Invoke>(_invoke: &mut I, _caps: &BootCaps, _bdf: Bdf) -> Result<u64, DriverError> {
    Err(DriverError::NotSupported)
}

/// `Frame.MapIo` — **luôn** `Err(NotSupported)` (mã **18**) ở `KT-423b` (xem [`attach`]).
pub fn map_io<I: Invoke>(_invoke: &mut I) -> Result<(), DriverError> {
    Err(DriverError::NotSupported)
}

/// `IOVA = PA`: địa chỉ thiết bị của vùng DMA **chính là** PA thật (từ `Frame.GetAddress`).
///
/// Từ chối `0` (giá trị "chưa cấp") và PA không căn trang — hai điều kiện mà một `pa` hỏng luôn
/// vi phạm, nên lỗi lộ ra **trước** lần DMA đầu tiên.
pub fn pa_only(pa: u64) -> Result<u64, DriverError> {
    if pa == 0 {
        return Err(DriverError::InvalidArgument);
    }
    if !pa.is_multiple_of(PAGE_BYTES as u64) {
        return Err(DriverError::Alignment);
    }
    Ok(pa)
}

/// Bước định vị của chương trình: **luôn** đặt `IOVA = PA`, không thử `Attach`/`MapIo`.
///
/// `Err` ⇔ PA vô lý ([`pa_only`]) — nghĩa là `Frame.GetAddress` trả giá trị hỏng, không phải
/// "thiếu IOMMU" (thiếu IOMMU được xử lý **bên trong** bằng [`attach`] trả 18).
pub fn placement(frame_pa: u64) -> Result<u64, DriverError> {
    pa_only(frame_pa)
}

// ---------------------------------------------------------------------------------------------
// Evidence của chương trình probe PCI (`programs/nvmesrv.rs`)
// ---------------------------------------------------------------------------------------------

/// Số đo một thiết bị NVMe **tìm thấy** trên bus (chương trình probe điền từ `pcidrv`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Probe {
    /// `BDF` đã mã hoá (`bus << 8 | dev << 3 | func`) — đúng `Bdf::encode` của `pcidrv`.
    pub bdf: u64,
    /// PCI vendor id.
    pub vendor: u16,
    /// PCI device id.
    pub device: u16,
    /// Class code 24 bit (`0x010802` = NVM Express controller).
    pub class: u32,
    /// PA của BAR0 (từ `Ecam::bar`).
    pub bar0: u64,
    /// `CAP` đọc thật từ BAR0 (64 bit).
    pub cap: u64,
    /// `VS` đọc thật từ BAR0.
    pub version: u32,
}

impl Probe {
    /// In **một dòng** evidence `# nvme: …` (một lần ghi ⇒ `# sys:` của kernel không chen giữa —
    /// bài học `KT-420e`).
    pub fn write_evidence<W: fmt::Write>(&self, out: &mut W, ecam_pa: u64) -> fmt::Result {
        write!(
            out,
            "# nvme: found=1 bdf=0x{:x} vendor=0x{:04x} device=0x{:04x} class=0x{:x} \
             bar0=0x{:x} cap=0x{:x} vs=0x{:x} ecam=0x{:x} map=ok",
            self.bdf,
            self.vendor,
            self.device,
            self.class,
            self.bar0,
            self.cap,
            self.version,
            ecam_pa
        )
    }
}

/// In dòng evidence **không tìm thấy** thiết bị NVMe (`found=0`) — kết quả **hợp lệ** trên ảnh
/// sản phẩm không gắn `-device nvme` (bằng chứng là ECAM map + quét chạy thật).
pub fn write_not_found<W: fmt::Write>(out: &mut W, ecam_pa: u64) -> fmt::Result {
    write!(out, "# nvme: found=0 ecam=0x{ecam_pa:x} map=ok")
}
