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
use vifast_nvmesrv::dev::{write_not_found, Probe};
use vifast_nvmesrv::proto;
use vifast_pcidrv::cap::BootCaps;
use vifast_pcidrv::invoke::{
    Invoke, SysInvoke, GET_ADDRESS, MAP, MAP_DEVICE, MAP_READ, MAP_USER, MAP_WRITE, SIZE_BITS_2M,
};
use vifast_pcidrv::scan::Match;
use vifast_pcidrv::{claim, Ecam};
use vifast_rt::{entry, BumpAlloc};
use vifast_user_abi::mmio::MmioRegion;
use vifast_user_abi::{exit, put};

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

/// Mã thoát khi hỏng (mỗi bước một mã — runner thấy ngay chặng chết).
const EXIT_GETADDRESS: u64 = 90;
const EXIT_MAP: u64 = 91;
const EXIT_MMIO: u64 = 92;
const EXIT_CLAIM: u64 = 93;

/// Đệm **một dòng** bằng chứng (200 B, không cấp phát).
///
/// Mỗi `DebugPutStr` (12) của U-mode làm kernel in **sau** nó một dòng `# sys: nr=12 …`; vì vậy
/// mỗi dòng evidence phải đi qua **đúng một** `put` (bài học `KT-420e`/`KT-419e`), nếu không
/// `pv_need` neo `$` sẽ đỏ dù nội dung đúng.
struct Line {
    buf: [u8; 200],
    len: usize,
}

impl Line {
    fn new() -> Self {
        Self {
            buf: [0; 200],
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

/// Thân chương trình: ECAM map → quét class `01:08:02` → BAR0 → `CAP`/`VS` → evidence.
fn rt_main() {
    let caps = BootCaps::new(SELF_VSPACE, RAM_UNTYPED, IRQ_CTRL, PCI_ECAM, PCI_MMIO);
    let mut invoke = SysInvoke;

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
    // (3) Cửa sổ MMIO an toàn (`KT-420d`): biên/căn lề kiểm **trước** mỗi lần chạm.
    let region = match MmioRegion::new(ECAM_VA as usize, ECAM_BYTES) {
        Ok(region) => region,
        Err(_) => fail(EXIT_MMIO, "ecam_mmio", ecam_pa),
    };
    let ecam = match Ecam::new(region) {
        Ok(ecam) => ecam,
        Err(_) => fail(EXIT_MMIO, "ecam_window", ecam_pa),
    };
    // (4) Quét dải **thật** trong ECAM tìm NVM Express controller (`class 01:08:02`).
    let Some(bdf) = ecam.find_in(Match::NVME, vifast_pcidrv::SCAN) else {
        let mut line = Line::new();
        let _ = write_not_found(&mut line, ecam_pa);
        let _ = writeln!(line);
        line.flush();
        exit(0);
    };
    let (vendor, device, class_rev) = ecam.ids(bdf);
    let class = class_rev >> 8;
    let Some((bar0, _bar)) = ecam.bar(bdf, 0) else {
        fail(EXIT_CLAIM, "bar0", bdf.encode())
    };
    // (5) `claim`: Retype khung 2 MiB từ `pci_mmio` (39) → `Frame.GetAddress` → `Frame.Map`.
    let claimed = match claim(
        &mut invoke,
        &caps,
        bdf,
        BAR_VA,
        SLOT_BAR_FRAME,
        SIZE_BITS_2M,
    ) {
        Ok(claimed) => claimed,
        Err(error) => fail(EXIT_CLAIM, "claim", error.code()),
    };
    // (6) Đọc thanh ghi **thật** của controller qua cửa sổ vừa map.
    let registers = match MmioRegion::new(claimed.va as usize, BAR_WINDOW_BYTES) {
        Ok(registers) => registers,
        Err(_) => fail(EXIT_MMIO, "bar_mmio", claimed.va),
    };
    let cap = match registers.read64(proto::reg::CAP) {
        Ok(value) => value,
        Err(_) => fail(EXIT_MMIO, "cap", claimed.va),
    };
    let version = match registers.read32(proto::reg::VS) {
        Ok(value) => value,
        Err(_) => fail(EXIT_MMIO, "vs", claimed.va),
    };
    let probe = Probe {
        bdf: bdf.encode(),
        vendor,
        device,
        class,
        bar0,
        cap,
        version,
    };
    let mut line = Line::new();
    let _ = probe.write_evidence(&mut line, ecam_pa);
    let _ = writeln!(line);
    line.flush();
    exit(0);
}
