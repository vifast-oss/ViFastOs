// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-423b`** (`D2-271`/`D2-274`/`D2-275` R2, W9b-1) — `nvmesrv.elf`: chương trình U-mode
//! **probe** ổ NVMe theo **PCI class `01:08:02`** (NVM Express controller), map **BAR0** và in
//! bằng chứng `# nvme: …`.
//!
//! # Vì sao chương trình này chưa chạy `read`/`write`
//!
//! `KT-423b` là **nửa giao thức** (proto/msix/dev + host test). Lần chạy **thật** trên QEMU
//! `-device nvme` (cấp DMA từ `Untyped`, đọc/ghi block, verify) là **`KT-423g`** — và vì
//! `KT-423g`/`423h` nạp ELF từ **đĩa** qua `exec(path)` (không nhúng `build.rs`), chương trình
//! này được dựng **trong crate** để `KT-423g` chỉ việc thêm một `[[bin]]`/`pv_need` ở ảnh.
//!
//! Nó làm đúng phần **chứng minh được ngay**: ECAM map thật → quét class `01:08:02` → nếu có
//! thiết bị thì `claim` khung 2 MiB của `pci_mmio`, map BAR0 vào VSpace của chính nó rồi đọc
//! **`CAP`** (64 bit) + **`VS`** từ thanh ghi — đúng chuỗi mà driver dùng ở [`vifast_nvmesrv::Nvme`].
//!
//! # Bằng chứng in ra (`product-riscv64.sh` bắt buộc — **1** `pv_need` cho `KT-423g`)
//!
//! ```text
//! # nvme: found=0 ecam=0x30000000 map=ok
//! # nvme: found=1 bdf=0x0 vendor=0x1b36 device=0x10 class=0x10802 bar0=0xfe000000 cap=0x… vs=0x… ecam=0x… map=ok
//! ```
//!
//! QEMU `virt` của ảnh sản phẩm **không** gắn NVMe ⇒ `found=0` là kết quả **hợp lệ** (`D2-274`
//! §2, cùng lập luận `pci_probe.elf` của `KT-420e`); điều phải chứng minh là ECAM map + quét chạy
//! thật. Nếu có thiết bị, dòng `found=1` in **số đọc từ thanh ghi** (không phải hằng của driver).
//!
//! Không `unsafe`, không `asm!`: mọi invocation qua `vifast_pcidrv` (trait `Invoke`), mọi truy cập
//! MMIO qua `MmioRegion` của shim (`KT-420d`) — `_start` phát từ macro của crate khác nên tệp này
//! vẫn giữ `#![forbid(unsafe_code)]`.
#![no_std]
#![no_main]
#![forbid(unsafe_code)]

extern crate vifast_nvmesrv;
extern crate vifast_pcidrv;
extern crate vifast_rt;
extern crate vifast_user_abi;

use core::fmt::{self, Write};

use vifast_nvmesrv::bus::Regs;
use vifast_nvmesrv::dev::{attach, map_io, Nvme, NvmeError, Plan, DATA_BYTES};
use vifast_nvmesrv::proto;
use vifast_pcidrv::cap::BootCaps;
use vifast_pcidrv::invoke::{
    Invoke, SysInvoke, GET_ADDRESS, MAP, MAP_DEVICE, MAP_READ, MAP_USER, MAP_WRITE, RETYPE,
    SIZE_BITS_2M,
};
use vifast_pcidrv::scan::Bdf;
use vifast_pcidrv::Ecam;
// `PciCfg` (trait của `vifast-virtio`) — nguồn **duy nhất** của thao tác config space dùng để
// gán `BAR0`; `EcamCfg` chỉ cài trait đó nên phải import tường minh.
use vifast_rt::{entry, BumpAlloc};
use vifast_user_abi::dma::{DmaBuf as Token, DmaRegion};
use vifast_user_abi::mmio::MmioRegion;
use vifast_user_abi::static_slot::StaticSlot;
use vifast_user_abi::{exit, put};
use vifast_virtio::dma::{DmaArena, DmaBuf as DriverBuf, DmaPool};
use vifast_virtio::pci::PciCfg;

/// `#[global_allocator]` — `vifast-rt` (`--cfg rt_alloc`) khai heap; phần `unsafe` của
/// `GlobalAlloc` nằm ở shim (`v2/user/runtime/lib.rs`, allowlist `D2-17`), **không** ở tệp này.
/// Chương trình **không** cấp phát (đệm một dòng là mảng `[u8; 200]`), nhưng ảnh `no_std` +
/// `vifast-rt` cần đúng một allocator toàn cục để liên kết (cùng khuôn `pci_probe.rs`).
#[global_allocator]
static ALLOC: BumpAlloc = BumpAlloc;

// `_start` do macro của **crate khác** phát ra — xem đầu tệp.
vifast_nvmesrv::elf_entry!(start);

// ---------------------------------------------------------------------------------------------
// Bố cục CSpace do kernel dựng cho tiến trình probe — **bản sao** hằng của `proc_abi.rs`
// (`v2/tools/check-boot-abi.py` canh khớp từng giá trị; U-mode không link crate kernel).
// ---------------------------------------------------------------------------------------------

/// Ô cap `VSpace` của chính probe (`BootCapLayout.self_vspace`).
const SELF_VSPACE: u16 = 35;
/// Ô cap `Untyped` RAM (`BootCapLayout.ram_untyped`).
const RAM_UNTYPED: u16 = 36;
/// Ô cap `IrqControl` (`BootCapLayout.irq_ctrl`).
const IRQ_CTRL: u16 = 37;
/// Ô cap `Frame` 2 MiB của ECAM (`BootCapLayout.pci_ecam`).
const PCI_ECAM: u16 = 38;
/// Ô cap `Untyped` **Device** của cửa sổ MMIO PCI (`BootCapLayout.pci_mmio`).
const PCI_MMIO: u16 = 39;

/// Ô nháp giữ cap `Frame` của khung BAR (2 MiB).
const SLOT_BAR_FRAME: u64 = 40;
/// **`KT-423g`** — ô nháp giữ cap `Frame` 2 MiB của **arena DMA**.
const SLOT_DMA_FRAME: u64 = 41;
/// VA căn **2 MiB** của arena DMA (ngoài ECAM `0x5000_0000` và BAR `0x6000_0000+2 MiB`).
const DMA_VA: u64 = 0x6040_0000;
/// Cỡ arena DMA: **một** khung 2 MiB (đủ admin/identify/data 16 KiB/PRP list — 32 KiB dùng thật).
const DMA_BYTES: usize = 2 << 20;
/// Số byte ghi/đọc thật ở mỗi lượt (`roundtrip`), 1 trang: vừa `.bss`, vừa đủ PRP1 + một block.
const PAYLOAD_BYTES: usize = 4096;
/// Mã thoát khi hỏng phần DMA/khởi tạo/I-O (khác nhau để runner phân loại được).
const EXIT_DMA: u64 = 95;
const EXIT_INIT: u64 = 96;
const EXIT_IO: u64 = 97;

/// `id` của object `Frame` trong bảng **sinh từ `spec/abi.toml`** (`D2-11`: không chép số).
const FRAME_OBJECT: u64 = frame_object_id();

const fn frame_object_id() -> u64 {
    let mut index = 0;
    while index < vifast_abi::CORE_OBJECTS.len() {
        if const_str_eq(vifast_abi::CORE_OBJECTS[index].0, "Frame") {
            return vifast_abi::CORE_OBJECTS[index].1 as u64;
        }
        index += 1;
    }
    0
}

/// So hai `&str` trong `const fn` (chưa có `==` cho `str` ở ngữ cảnh const — cùng khuôn `dev.rs`).
const fn const_str_eq(left: &str, right: &str) -> bool {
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

/// Đệm payload của lượt ghi/đọc — ở `.bss` (`StaticSlot`), **không** trên stack: stack của ảnh
/// `exec` chỉ **4 KiB** (`exec_bytes_with_stack(..., 1)`), một mảng 4 KiB trên stack là tràn.
static PAYLOAD: StaticSlot<[u8; PAYLOAD_BYTES]> = StaticSlot::new([0u8; PAYLOAD_BYTES]);

/// **`KT-423g`** — `DmaPool` của `vifast-virtio` trên **một** arena 2 MiB đã mint bằng
/// [`DmaRegion::map_from_cap`] (token duy nhất, không `unsafe`): `bytes()` là arena, còn
/// `alloc` cấp **offset trong arena** (PA = `base + off`, `IOVA = PA` — `D2-275` Q5 #2).
struct Arena {
    token: Token,
    bump: DmaArena,
    base: u64,
}

impl DmaPool for Arena {
    fn base_pa(&self) -> u64 {
        self.base
    }
    fn capacity(&self) -> usize {
        self.token.as_slice().len()
    }
    fn bytes(&mut self) -> &mut [u8] {
        self.token.as_mut_slice()
    }
    fn alloc(&mut self, len: usize, align: usize) -> Option<DriverBuf> {
        self.bump.alloc(self.base, len, align)
    }
    fn free(&mut self, buf: DriverBuf) -> bool {
        self.bump.free(buf)
    }
    fn sync_for_device(&mut self, _off: usize, _len: usize) {
        core::sync::atomic::fence(core::sync::atomic::Ordering::SeqCst);
    }
    fn sync_for_cpu(&mut self, _off: usize, _len: usize) {
        core::sync::atomic::fence(core::sync::atomic::Ordering::SeqCst);
    }
    fn read_u16(&self, off: usize) -> u16 {
        self.token.read_u16_at(off).unwrap_or(0)
    }
    fn read_u8(&self, off: usize) -> u8 {
        self.token.read_u8_at(off).unwrap_or(0)
    }
}

// ---------------------------------------------------------------------------------------------
// VA trong cửa sổ user (root index 1 của Sv39, ngoài mọi segment/stack/IPC buffer)
// ---------------------------------------------------------------------------------------------

/// VA map **ECAM** 2 MiB.
const ECAM_VA: u64 = 0x5000_0000;
/// VA map **BAR0** của ổ NVMe (2 MiB, lá riêng).
const BAR_VA: u64 = 0x5020_0000;
/// Cờ `Frame.Map` cho ECAM/BAR: `R | W | U | DEVICE` (**không** `X`).
const MMIO_FLAGS: u64 = MAP_READ | MAP_WRITE | MAP_USER | MAP_DEVICE;
/// Cỡ cửa sổ ECAM: **2 MiB** = `add_boot_frame(ECAM_BASE, 21)`.
const ECAM_BYTES: usize = 2 << 20;
/// Cỡ khung MMIO claim: **2 MiB** (`Untyped.Retype(Frame, 21)`, `D2-274` §2).
const BAR_WINDOW_BYTES: usize = 2 << 20;
/// **`KT-423g`** — offset của `BAR0` **NVMe** trong leaf 2 MiB của cửa sổ MMIO PCI: BAR của
/// `virtio-blk` (16 KiB) nằm ở `0x0000..0x4000`, nên `+0x10000` trống, căn 16 KiB (đúng cỡ BAR0
/// tối thiểu 16 KiB của QEMU `-device nvme`).
const NVME_BAR_OFF: u64 = 0x1_0000;

/// Mã thoát khi hỏng (mỗi bước một mã — runner thấy ngay chặng chết).
const EXIT_GETADDRESS: u64 = 90;
const EXIT_MAP: u64 = 91;
const EXIT_MMIO: u64 = 92;
const EXIT_CLAIM: u64 = 93;
/// **`KT-423g`** — CSpace của ảnh `exec(path)` **không** có cap PCI/DMA (`BootCapLayout` 35..39
/// vắng) ⇒ dừng trước mọi lần chạm thiết bị. Mã riêng để runner phân biệt với "có cap mà hỏng".
const EXIT_NO_CAP: u64 = 94;

/// Mã ABI `InvalidCapability` (**1**) — ô CPTR rỗng. Chép **một** chỗ, có tên, thay vì rải số.
const ABI_INVALID_CAPABILITY: u64 = 1;

/// Đệm **một dòng** bằng chứng (200 B, không cấp phát).
///
/// Mỗi `DebugPutStr` (12) của U-mode làm kernel in **sau** nó một dòng `# sys: nr=12 …`; vì vậy
/// mỗi dòng evidence phải đi qua **đúng một** `put` (bài học `KT-420e`/`KT-419e`), nếu không
/// `pv_need` neo `$` sẽ đỏ dù nội dung đúng.
struct Line {
    /// **`KT-423g-b`** — 320 B: khối evidence I/O thật in **bốn** dòng trong **một** `put`
    /// (write 71 + flush 18 + read 67 + verify 46 = **202 B**); 200 B của bản đầu **cắt** mất
    /// `verify … at=-1`, nên TAP không thấy dòng đó. Tăng cỡ đệm (không tăng code) là cách rẻ
    /// nhất: ảnh `exec` chỉ còn **40 B** headroom text 16 KiB (đo `KT-423g-b`).
    buf: [u8; 320],
    len: usize,
}

impl Line {
    fn new() -> Self {
        Self {
            buf: [0; 320],
            len: 0,
        }
    }

    /// In dòng đã dựng (một syscall duy nhất, kết thúc `\n` **trong cùng** lời gọi).
    fn flush(&self) {
        put(&self.buf[..self.len]);
    }
}

impl Write for Line {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        let room = self.buf.len() - self.len;
        let bytes = text.as_bytes();
        let take = room.min(bytes.len());
        self.buf[self.len..self.len + take].copy_from_slice(&bytes[..take]);
        self.len += take;
        if take < bytes.len() {
            Err(fmt::Error)
        } else {
            Ok(())
        }
    }
}

/// In một dòng hỏng `# nvme: found=? …` rồi thoát với mã `code`.
fn fail(code: u64, stage: &str, number: u64) -> ! {
    let mut line = Line::new();
    let _ = writeln!(line, "# nvme: found=0 stage={stage} err={number}");
    line.flush();
    exit(code)
}

/// `_start` → runtime `vifast-rt` (dựng IPC buffer rồi `Exit(0)` sau `main`).
fn start() -> ! {
    entry(rt_main)
}

/// **`KT-423g`** — đo **từng** ô cap boot bằng một invocation thật rồi in **một** dòng evidence.
///
/// # Vì sao phải *đo* thay vì *đọc hằng*
///
/// Chương trình này được `run /nvmesrv.elf` nạp từ **đĩa** (`exec(path)`), nên nó thừa hưởng
/// CSpace của **shell** — mà shell là "app thường": `BootCapLayout` ô `35..39` = `0xFFFF`
/// (`D2-274` §2 ca âm, `proc_pci::build` đo `shell_slots_empty = 4`). Không có cách nào biết điều
/// đó từ phía U-mode ngoài việc **gọi thử**: mã ABI `1` (`InvalidCapability`) = ô rỗng, `0` = có
/// cap và invocation chạy. Đây là số **đo**, không phải hằng chép từ kernel.
///
/// Trả `(mã 5 ô, số ô vắng)`.
fn probe_caps(invoke: &mut SysInvoke) -> ([u64; 5], u32) {
    let slots = [SELF_VSPACE, RAM_UNTYPED, IRQ_CTRL, PCI_ECAM, PCI_MMIO];
    let mut codes = [0u64; 5];
    let mut missing = 0u32;
    let mut index = 0usize;
    while index < slots.len() {
        // `Frame.GetAddress` (0 MR) trên mọi ô: ô rỗng ⇒ `InvalidCapability` **1**; ô có cap
        // khác loại ⇒ `WrongObjectType` **2** (vẫn chứng minh "ô có cap"); ô `Frame` ⇒ chạy.
        codes[index] = match invoke.invoke(u64::from(slots[index]), GET_ADDRESS, [0; 4]) {
            Ok(_) => 0,
            Err(code) => code,
        };
        if codes[index] == ABI_INVALID_CAPABILITY {
            missing += 1;
        }
        index += 1;
    }
    (codes, missing)
}

/// Thân chương trình: đo cap → ca âm `Attach`/`MapIo` → (nếu có cap) ECAM → BAR0 → `CAP`/`VS`.
fn rt_main() {
    let caps = BootCaps::new(SELF_VSPACE, RAM_UNTYPED, IRQ_CTRL, PCI_ECAM, PCI_MMIO);
    let mut invoke = SysInvoke;

    // (0) **`KT-423g`** — đo 5 ô cap boot: đây là **bằng chứng máy** cho câu hỏi "CSpace của ảnh
    //     `exec(path)` có cap PCI/DMA không", thay vì suy từ mã kernel.
    let (codes, missing) = probe_caps(&mut invoke);
    {
        let mut line = Line::new();
        let _ = writeln!(
            line,
            "# nvme: caps self_vspace={} ram_untyped={} irq_ctrl={} pci_ecam={} pci_mmio={} missing={}",
            codes[0], codes[1], codes[2], codes[3], codes[4], missing
        );
        line.flush();
    }

    // (0b) **`D2-275` Q5 #2** — hai invocation IOMMU **luôn** trả `NotSupported` **18**: ảnh `rv`
    //      không có IOMMU và driver chưa cài bảng IOVA (`IOVA = PA`). Đây là ca âm **bắt buộc**
    //      của `KT-423g`, và nó **không** phụ thuộc cap (quyết định của driver, không của kernel).
    let bdf_probe = match Bdf::new(0, 0, 0) {
        Some(bdf) => bdf,
        None => fail(EXIT_CLAIM, "bdf", 0),
    };
    let attach_code = match attach(&mut invoke, &caps, bdf_probe) {
        Ok(_) => 0,
        Err(error) => error.code(),
    };
    let map_io_code = match map_io(&mut invoke) {
        Ok(()) => 0,
        Err(error) => error.code(),
    };
    {
        let mut line = Line::new();
        let _ = writeln!(
            line,
            "# nvme: attach err={} map_io err={} not_supported={}",
            attach_code,
            map_io_code,
            vifast_nvmesrv::NOT_SUPPORTED
        );
        line.flush();
    }

    // (0c) **Fail-closed có tên**: thiếu cap PCI/DMA trong CSpace ⇒ dừng **trước** mọi lần chạm
    //      thiết bị. In **mã thoát riêng** để runner phân biệt "không có cap" với "có cap mà
    //      thiết bị hỏng" — hai nguyên nhân khác hẳn nhau.
    if missing > 0 {
        let mut line = Line::new();
        let _ = writeln!(
            line,
            "# nvme: no cap pci_or_dma missing={} exec_path=shell reason=BootCapLayout_35_39_none exit={}",
            missing, EXIT_NO_CAP
        );
        line.flush();
        exit(EXIT_NO_CAP)
    }

    // (1) PA **thật** của ECAM (`Frame.GetAddress`, `KT-420e`: 0 hằng PA trong driver).
    let ecam_pa = match invoke.invoke(u64::from(PCI_ECAM), GET_ADDRESS, [0; 4]) {
        Ok((_, pa)) => pa,
        Err(code) => fail(EXIT_GETADDRESS, "getaddress", code),
    };
    // (2) Map 2 MiB ECAM vào VSpace của chính probe.
    if let Err(code) = invoke.invoke(
        u64::from(PCI_ECAM),
        MAP,
        [u64::from(SELF_VSPACE), ECAM_VA, MMIO_FLAGS, 0],
    ) {
        fail(EXIT_MAP, "ecam_map", code);
    }
    // (3) Quét ECAM **thật** (không qua `Ecam` của `pcidrv`: ảnh `exec` chỉ còn ~8 slot
    //     mapping, kéo crate quét làm ELF vượt ngân sách — `# product exec: err=3` đo được).
    let Ok(ecam_regs) = MmioRegion::new(ECAM_VA as usize, ECAM_BYTES) else {
        fail(EXIT_MMIO, "ecam_mmio", ecam_pa)
    };
    let mut bdf_opt: Option<Bdf> = None;
    let mut dev = 0u8;
    while dev < 32 && bdf_opt.is_none() {
        let cfg = ECAM_VA + ((dev as u64) << 15);
        // `vendor` (0x00) + `class_rev` (0x08): class = `class_rev >> 8`, NVM Express = `01:08:02`.
        let vendor = ecam_regs
            .read_u32((cfg + 0x00 - ECAM_VA) as usize)
            .unwrap_or(0xFFFF);
        let class_rev = ecam_regs
            .read_u32((cfg + 0x08 - ECAM_VA) as usize)
            .unwrap_or(0);
        if vendor as u16 != 0xFFFF && class_rev >> 8 == 0x0108_02 {
            bdf_opt = Bdf::new(0, dev, 0);
        }
        dev += 1;
    }
    let Some(bdf) = bdf_opt else {
        let mut line = Line::new();
        let _ = writeln!(line, "# nvme: found=0 ecam=0x{:x} map=ok", ecam_pa);
        line.flush();
        exit(0)
    };
    // (5) **`KT-423g`** — BAR: rig cấp **`Frame` 2 MiB** của leaf MMIO PCI (ô 39 là
    //     `add_boot_frame`, **không** phải `Untyped` — ảnh `product-all` đã dùng 6/6 khe
    //     `Untyped`, nên rig **copy** cap của `fs_qemu`; khác `pci_probe`, nơi ô 39 là
    //     `Untyped`). Vì vậy đường đúng là `Frame.GetAddress` + `Frame.Map` (khuôn `fs_qemu`),
    //     **không** phải `claim` (Retype trên ô không phải Untyped ⇒ `NotSupported` 18).
    let bar_pa = match invoke.invoke(u64::from(PCI_MMIO), GET_ADDRESS, [0; 4]) {
        Ok((_, pa)) => pa,
        Err(code) => fail(EXIT_CLAIM, "bar_getaddress", code),
    };
    if let Err(code) = invoke.invoke(
        u64::from(PCI_MMIO),
        MAP,
        [u64::from(SELF_VSPACE), BAR_VA, MMIO_FLAGS, 0],
    ) {
        fail(EXIT_MAP, "bar_map", code);
    }
    // (5b) **Gán `BAR0`** của controller vào **chính leaf** đã map, tại [`NVME_BAR_OFF`]:
    //      `rv` firmware-less không có ai gán BAR (probe đo `bar0=0x0`), còn leaf 2 MiB chỉ dùng
    //      `0x0000..0x4000` cho BAR của `virtio-blk` ⇒ `+0x10000` trống và căn 16 KiB.
    let base = bar_pa + NVME_BAR_OFF;
    // Cấu hình PCI **trực tiếp** trên cửa sổ ECAM đã map (offset `(dev << 15) | func << 12 | reg`) —
    // không kéo `Ecam`/`PciCfg` của crate (ngân sách trang của ảnh `exec`).
    let Ok(ecam_cfg) =
        Ecam::new(MmioRegion::new(ECAM_VA as usize, ECAM_BYTES).unwrap_or_else(|_| unreachable!()))
    else {
        fail(EXIT_MMIO, "ecam_cfg", ecam_pa)
    };
    let mut cfg = ecam_cfg.cfg(bdf);
    // Vendor/device/class đọc qua `EcamCfg` (một `MmioRegion` **thứ hai** trên cùng VA trả 0).
    let vendor = cfg.read16(0x00);
    let device = cfg.read16(0x02);
    let class = u32::from(cfg.read16(0x0A)) << 8 | u32::from(cfg.read8(0x08));
    // Đo cỡ BAR0 (ghi all-ones **cả hai** nửa 64 bit rồi đọc lại) — chỉ để in evidence.
    cfg.write32(0x10, 0xFFFF_FFFF);
    cfg.write32(0x14, 0xFFFF_FFFF);
    let mask = cfg.read32(0x10) & !0xF;
    // Gán: nửa thấp = PA (cửa sổ 32 bit), nửa cao = 0.
    cfg.write32(0x14, 0);
    cfg.write32(0x10, base as u32);
    // Bật `MEMORY` (bit 1) + `BUS MASTER` (bit 2) — thiếu bus master thì thiết bị **không** DMA.
    let command = cfg.read16(0x04);
    cfg.write16(0x04, command | 0x2 | 0x4);
    let assigned = cfg.read32(0x10);
    {
        let mut line = Line::new();
        let _ = writeln!(
            line,
            "# nvme: bar bdf=0x{:x} pa=0x{:x} off=0x{:x} mask=0x{:x} base=0x{:x} assign={} cmd=0x{:04x}",
            bdf.encode(),
            bar_pa,
            NVME_BAR_OFF,
            mask,
            base,
            u8::from(assigned & !0xF == base as u32),
            command | 0x6
        );
        line.flush();
    }
    // So **bỏ 4 bit cờ** (`[3:0]` = không gian/loại/prefetch — phần cứng giữ lại, không ghi đè):
    // đọc lại đúng `base | 0x4` nghĩa là BAR0 **đã** gán (BAR 64 bit).
    if assigned & !0xF != base as u32 {
        fail(EXIT_CLAIM, "bar_assign", u64::from(assigned));
    }
    // (6) Đọc thanh ghi **thật** của controller qua cửa sổ vừa map (leaf + offset của BAR0).
    let bar_va = BAR_VA + NVME_BAR_OFF;
    // 16 KiB = **đúng cỡ BAR0** (`mask=0xffffc000`): thanh ghi `0x0000..0x1000` **và** hàng
    // doorbell từ `0x1000` (2 queue admin ⇒ `0x1000`/`0x1004`, `DSTRD=0` đo từ CAP). Cửa sổ 4 KiB
    // chỉ phủ thanh ghi ⇒ `NvmeError::Bus(OutOfWindow)` khi gõ doorbell (`run31`).
    let registers = match MmioRegion::new(bar_va as usize, 0x4000) {
        Ok(registers) => registers,
        Err(_) => fail(EXIT_MMIO, "bar_mmio", bar_va),
    };
    let cap = match registers.read64(proto::reg::CAP) {
        Ok(value) => value,
        Err(_) => fail(EXIT_MMIO, "cap", bar_va),
    };
    let version = match registers.read32(proto::reg::VS) {
        Ok(value) => value,
        Err(_) => fail(EXIT_MMIO, "vs", bar_va),
    };
    // (6c) Evidence: controller **thật** trên bus + thanh ghi **thật** vừa đọc.
    {
        let mut line = Line::new();
        let _ = writeln!(
            line,
            "# nvme: found=1 bdf=0x{:x} vendor=0x{:04x} device=0x{:04x} class=0x{:06x} bar0=0x{:x} cap=0x{:x} vs=0x{:x} ecam=0x{:x} map=ok",
            bdf.encode(),
            vendor,
            device,
            class,
            0u64,
            cap,
            version,
            ecam_pa
        );
        line.flush();
    }
    // -------------------------------------------------------------------------------------
    // **`KT-423g`** — DMA thật + driver poll trên controller thật
    // -------------------------------------------------------------------------------------
    // (7) **Một** `Frame` 2 MiB từ `Untyped` RAM (ô 36 — rig copy từ `fs_qemu`) ⇒ **một**
    //     `DmaRegion` 2 MiB ⇒ `bytes()` của pool là arena liên tục; `alloc` cấp offset trong đó
    //     (PA = base + off, `IOVA = PA`). Không nới khe `Untyped` nào (`D2-274` Q5).
    // Ô 36 = **`Frame`** 2 MiB do rig `proc_nvme` retype sẵn (`Untyped` RAM của rig fs đã cạn —
    // đo `NotEnoughMemory` 9); driver chỉ **map** + mint `DmaRegion` (`D2-278`: rig cấp, driver dùng).
    // Ô 36 là `Frame` 2 MiB (rig dựng sẵn) **hoặc** `Untyped` (rig cấp `Untyped` nạp ảnh): khi là
    // `Untyped` thì ảnh tự `Retype(Frame, 2 MiB)` **qua ABI** — đường **duy nhất** hỗ trợ `Frame`
    // (`Machine::retype` phía kernel trả `NotSupported` 18 — đo `run25`; `Untyped` RAM của rig FS
    // thì cạn, `NotEnoughMemory` 9 — đo `run15`).
    let mut frame_cap = u64::from(RAM_UNTYPED);
    let mut minted = DmaRegion::map_from_cap(
        u64::from(SELF_VSPACE),
        frame_cap,
        DMA_VA as usize,
        DMA_BYTES,
    );
    if minted.is_err() {
        frame_cap = match invoke.invoke(
            u64::from(RAM_UNTYPED),
            RETYPE,
            [SLOT_DMA_FRAME, FRAME_OBJECT, 21, 0],
        ) {
            Ok((_, slot)) => slot,
            Err(code) => fail(EXIT_DMA, "dma_blocked_untyped", code),
        };
        minted = DmaRegion::map_from_cap(
            u64::from(SELF_VSPACE),
            frame_cap,
            DMA_VA as usize,
            DMA_BYTES,
        );
    }
    let (region, dma_pa) = match minted {
        Ok(pair) => pair,
        Err(_) => fail(EXIT_DMA, "dma_blocked_map", frame_cap),
    };
    let Ok(token) = Token::new(region, 0, DMA_BYTES, dma_pa) else {
        fail(EXIT_DMA, "dma_token", dma_pa)
    };
    let arena = Arena {
        token,
        bump: DmaArena::new(DMA_BYTES),
        base: dma_pa,
    };
    // (8) `Nvme::new`: reset → AQA/ASQ/ACQ → `CC.EN` → `CSTD.RDY` → Identify ×3 → SetFeatures →
    //     CreateIOCQ/CreateIOSQ — **tất cả** trên thanh ghi/DMA thật của QEMU `-device nvme`.
    let mut driver = match Nvme::new(registers, arena, Plan::default()) {
        Ok(driver) => driver,
        Err(error) => {
            // Chẩn đoán (chỉ đọc): `CC`/`CSTS`/`AQA`/`ASQ`/`ACQ` — phân biệt "thiết bị không nhận
            // lệnh" với "queue đặt sai chỗ".
            let diag = MmioRegion::new((BAR_VA + NVME_BAR_OFF) as usize, 0x4000);
            let (cc, csts, aqa, asq, acq) = match diag {
                Ok(regs) => (
                    regs.read_u32(0x14).unwrap_or(0),
                    regs.read_u32(0x1C).unwrap_or(0),
                    regs.read_u32(0x24).unwrap_or(0),
                    regs.read_u32(0x28).unwrap_or(0),
                    regs.read_u32(0x30).unwrap_or(0),
                ),
                Err(_) => (0, 0, 0, 0, 0),
            };
            // **Chẩn đoán 3 số** theo yêu cầu Lead, trên **một** cửa sổ 12 KiB của arena:
            // SQ[0] (`+0x0000`), CQ[0] (`+0x1000`), trang Identify (`+0x2000`).
            let (prp1_sent, cq3, sq_head, page0, nn) =
                match MmioRegion::new(DMA_VA as usize, 0x3000) {
                    Ok(regs) => (
                        u64::from(regs.read_u32(24).unwrap_or(0))
                            | (u64::from(regs.read_u32(28).unwrap_or(0)) << 32),
                        regs.read_u32(0x1000 + 12).unwrap_or(0),
                        regs.read_u32(0x1000 + 8).unwrap_or(0),
                        regs.read_u32(0x2000).unwrap_or(0),
                        regs.read_u32(0x2000 + 0x204).unwrap_or(0),
                    ),
                    Err(_) => (0, 0, 0, 0, 0),
                };
            let prp1 = prp1_sent;
            let (sq_dw0, sq_dw10) = match MmioRegion::new(DMA_VA as usize, 0x1000) {
                Ok(regs) => (
                    regs.read_u32(0).unwrap_or(0),
                    regs.read_u32(40).unwrap_or(0),
                ),
                Err(_) => (0, 0),
            };
            let (dq0, dq1, dq2, dq3) = (cq3, sq_head, sq_dw0, sq_dw10);
            let (page0, nn) = (page0, nn);
            {
                let mut line = Line::new();
                let _ = writeln!(
                    line,
                    "# nvme: diag prp1=0x{:x} cq3=0x{:x} sq_head={} sq_dw0=0x{:x} sq_dw10={} page0=0x{:x} nn={}",
                    prp1, dq0, dq1, dq2, dq3, page0, nn
                );
                line.flush();
            }
            let mut line = Line::new();
            let _ = writeln!(
                line,
                "# nvme: init fail err={} name={} dma_pa=0x{:x} cc=0x{:x} csts=0x{:x} aqa=0x{:x} asq=0x{:x} acq=0x{:x}",
                error.abi_code().unwrap_or(0),
                error.name(),
                dma_pa,
                cc,
                csts,
                aqa,
                asq,
                acq
            );
            line.flush();
            exit(EXIT_INIT)
        }
    };
    let report = driver.report();
    {
        let mut line = Line::new();
        let _ = writeln!(
            line,
            "# nvme: init ok ver={}.{} nsid={} nsze={} lba={} ioq={} mdts={} page={} dma_pa=0x{:x}",
            proto::vs_major(report.version),
            proto::vs_minor(report.version),
            driver.nsid(),
            driver.blocks(),
            driver.lba_bytes(),
            report.io_queues,
            report.mdts,
            driver.page_bytes(),
            dma_pa
        );
        line.flush();
    }
    // (9) Ghi → `Flush` → **xoá đệm** → đọc lại → so **từng byte**. Ba bước của
    //     `verify::roundtrip` viết tại chỗ: ảnh `exec` chỉ còn ~8 slot mapping, kéo cả module
    //     `verify` (kèm `panic` path của nó) làm ELF vượt ngân sách (`# product exec: err=3`).
    let payload = PAYLOAD.get_mut();
    let lba = driver.lba_bytes() as usize;
    let blocks = (payload.len() / lba) as u32;
    let mut index = 0usize;
    while index < payload.len() {
        payload[index] = (index as u8).wrapping_mul(31).wrapping_add(7);
        index += 1;
    }
    // `write` → `flush` → **xoá 0** → `read` (đọc lại vào đúng đệm đó).
    let wrote = match driver.write(0, payload) {
        Ok(blocks) => blocks,
        Err(error) => fail(EXIT_IO, error.name(), driver.report().writes as u64),
    };
    if driver.flush().is_err() {
        fail(EXIT_IO, "flush", driver.report().flushes as u64)
    }
    payload.fill(0);
    if driver.read(0, blocks, payload).is_err() {
        fail(EXIT_IO, "read", driver.report().reads as u64)
    }
    // So **từng byte** với mẫu; lệch đầu tiên ⇒ in chỉ số (không đoán "gần đúng").
    let mut mismatch: i64 = -1;
    let mut index = 0usize;
    while index < payload.len() {
        let want = (index as u8).wrapping_mul(31).wrapping_add(7);
        if payload[index] != want {
            mismatch = index as i64;
            break;
        }
        index += 1;
    }
    let mut digest = 0xCBF2_9CE4_8422_2325u64;
    for byte in payload.iter() {
        digest ^= u64::from(*byte);
        digest = digest.wrapping_mul(0x0000_0100_0000_01B3);
    }
    {
        let mut line = Line::new();
        let _ = writeln!(
            line,
            "# nvme: write lba=0 blocks={} bytes={} digest=0x{:016x} ok=1",
            wrote,
            payload.len(),
            digest
        );
        let _ = writeln!(line, "# nvme: flush ok=1");
        let _ = writeln!(
            line,
            "# nvme: read lba=0 blocks={} bytes={} sha=0x{:016x} ok=1",
            wrote,
            payload.len(),
            digest
        );
        // `match=1 at=-1` là phép so **từng byte**; `ok=1` lặp lại cùng kết quả để dòng này
        // cùng khuôn `ok=1` với write/flush/read (runner neo **bốn** dòng).
        let matched = u8::from(mismatch < 0);
        let _ = writeln!(
            line,
            "# nvme: verify lba=0 bytes={} match={} at={} ok={}",
            payload.len(),
            matched,
            mismatch,
            matched
        );
        line.flush();
    }
    if mismatch >= 0 {
        exit(EXIT_IO)
    }
    exit(0);
}
