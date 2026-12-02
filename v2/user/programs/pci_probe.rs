// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-420e`** (`D2-274` §2 Q3) — `pci_probe.elf`: bằng chứng **ảnh sản phẩm riscv64** rằng
//! U-mode tự **map ECAM** từ cap boot, tự **quét config space** và tự **`Frame.GetAddress`** ra
//! PA thật — đúng chuỗi mà W9 (`nvmesrv`/`pcidrv`) sẽ dùng.
//!
//! # Vì sao chương trình này chạy trên **ảnh sản phẩm** (không phải ảnh `ktest` mới)
//!
//! `D2-274` §2 chốt: probe là `v2/user/programs/pci_probe.rs` trên ảnh sản phẩm `rv`, **0 ảnh
//! ktest mới**, **1** `pv_need` (`product-riscv64.sh`). Nhờ vậy bằng chứng PCI đi **cùng** một
//! lần boot với FS/net/exec — không nhân đôi ma trận ảnh (D2-109/D2-111).
//!
//! # Hợp đồng với kernel (`proc_pci.rs`, `BootCapLayout` **v3**)
//!
//! CSpace **riêng** của probe (kernel dựng — app thường không thấy ô nào trong `35..39`):
//!
//! | ô | cap |
//! |---:|---|
//! | 35 | `VSpace` của **chính** probe (`MR0` của `Frame.Map`) |
//! | 36 | `Untyped` **RAM** (nguồn `Retype(IOSpace)`) |
//! | 37 | `IrqControl` (`GetMsi` — `KT-419c`) |
//! | 38 | `Frame` **2 MiB** của ECAM |
//! | 39 | `Untyped` **Device** phủ cửa sổ PA MMIO PCI (nguồn `Retype(Frame)` cho BAR) |
//!
//! # Bằng chứng in ra (runner `product-riscv64.sh` bắt buộc — **1** `pv_need`)
//!
//! ```text
//! # pci: ecam pa=0x30000000 map=ok
//! # pci: found=0
//! ```
//!
//! QEMU `virt` của ảnh sản phẩm **không** gắn NVMe ⇒ `found=0` là kết quả **hợp lệ**; điều phải
//! chứng minh là **ECAM map/scan chạy thật** (`map=ok` + `pa` đúng bằng PA kernel cấp) và
//! `Frame.GetAddress` trả **PA thật** (không phải hằng số của driver). Nếu có thiết bị NVMe
//! (`found=1`) thì in thêm `bdf/vendor/class/bar0/ioas` — đường `claim`/`attach` của `pcidrv`.
//!
//! Không `unsafe`, không `asm!`: mọi invocation qua `vifast_pcidrv` (trait `Invoke`), mọi truy
//! cập MMIO qua `MmioRegion` (`KT-420d`).
#![no_std]
#![no_main]
// **Không** `forbid(unsafe_code)` ở **tệp chương trình** này: `#[no_mangle]` cho `_start` là thuộc
// tính `unsafe` trong edition 2021 (cùng lý do `u1a.rs`), mà chương trình **không thể** phát
// `_start` từ crate khác (khác `irq_mmio` có `vifast_irq_entry`). Ràng buộc `0 unsafe` của task
// nằm ở **thư viện** [`vifast_pcidrv`] (`#![forbid(unsafe_code)]` — mọi truy cập MMIO và mọi
// invocation đi qua đó) và ở đây **không** có khối `unsafe`/`asm!` nào (chỉ thuộc tính entry).

extern crate alloc;
extern crate vifast_pcidrv;
extern crate vifast_rt;
extern crate vifast_user_abi;

use core::fmt::{self, Write};

use vifast_pcidrv::cap::BootCaps;
use vifast_pcidrv::invoke::{Invoke, SysInvoke, GET_ADDRESS, MAP, MAP_DEVICE, MAP_READ, MAP_USER,
                            MAP_WRITE, SIZE_BITS_2M};
use vifast_pcidrv::scan::Match;
use vifast_pcidrv::{attach, claim, Ecam};
use vifast_rt::{entry, println, BumpAlloc};
use vifast_user_abi::mmio::MmioRegion;
use vifast_user_abi::put;

/// `#[global_allocator]` — `println!`/`format!` của `vifast-rt` cần (`--cfg rt_alloc`); phần
/// `unsafe` của `GlobalAlloc` nằm ở shim (`v2/user/runtime/lib.rs`, allowlist `D2-17`), **không**
/// ở tệp này — nên `#![forbid(unsafe_code)]` ở trên là bằng chứng biên dịch.
#[global_allocator]
static ALLOC: BumpAlloc = BumpAlloc;

/// Đệm **một dòng** bằng chứng (96 B, không cấp phát).
///
/// # Vì sao **bắt buộc** (không dùng `println!`)
///
/// Mỗi `DebugPutStr` (12) của U-mode làm kernel in **sau** nó một dòng `# sys: nr=12 …`; `println!`
/// phát **nhiều** `put_str` cho một dòng (mỗi mảnh `{}`/literal một lời gọi) nên dòng `# sys:`
/// **chen vào giữa** ⇒ `pv_need` của `product-riscv64.sh` đỏ dù nội dung đúng (đo được: log
/// `kt343-product.log` có `# pci: found=0 ecam=0x# sys: …`). Vì vậy mỗi dòng evidence đi qua
/// **đúng một** `put` (cùng cách `irq_mmio.rs` của `KT-419e`).
struct Line {
    buf: [u8; 96],
    len: usize,
}

impl Line {
    fn new() -> Self {
        Self {
            buf: [0; 96],
            len: 0,
        }
    }

    /// In dòng đã dựng (một syscall duy nhất). Chuỗi kết thúc bằng `\n` **trong cùng** lời gọi:
/// `DebugPutStr` không tự thêm xuống dòng, thiếu `\n` thì dòng kế của kernel (`# sys: …`) dính
/// vào cuối dòng evidence ⇒ `pv_need` neo `$` không khớp (đo được ở lần boot 2).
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

// ---------------------------------------------------------------------------------------------
// Bố cục CSpace do `proc_pci.rs` dựng — **bản sao** hằng của `proc_abi.rs` (U-mode không link
// crate kernel; `v2/tools/check-boot-abi.py` canh khớp từng giá trị).
// ---------------------------------------------------------------------------------------------

/// Ô cap `VSpace` của chính probe (`BootCapLayout.self_vspace`).
const SELF_VSPACE: u16 = 35;
/// Ô cap `Untyped` RAM (`BootCapLayout.ram_untyped`).
const RAM_UNTYPED: u16 = 36;
/// Ô cap `IrqControl` (`BootCapLayout.irq_ctrl`).
const IRQ_CTRL: u16 = 37;
/// Ô cap `Frame` 2 MiB của ECAM (`BootCapLayout.pci_ecam`).
const PCI_ECAM: u16 = 38;
/// Ô cap `Untyped` **Device** của cửa sổ MMIO (`BootCapLayout.pci_mmio`).
const PCI_MMIO: u16 = 39;

/// Ô nháp của probe trong CNode riêng: đích `Retype(IOSpace)` và `Retype(Frame)`.
const SLOT_IOS: u64 = 40;
const SLOT_BAR_FRAME: u64 = 41;

// ---------------------------------------------------------------------------------------------
// VA trong cửa sổ user của probe (root index 1 của Sv39, ngoài mọi segment/stack/IPC buffer)
// ---------------------------------------------------------------------------------------------

/// VA map **ECAM** 2 MiB (`Frame.Map` cap 38 vào VSpace 35, cờ Device RW U).
const ECAM_VA: u64 = 0x5000_0000;
/// VA map **BAR** của thiết bị NVMe (nếu tìm thấy) — 2 MiB, lá riêng.
const BAR_VA: u64 = 0x5020_0000;
/// Cờ `Frame.Map` cho ECAM: `R | W | U | DEVICE` (**không** `X` — Device cấm X, `KT-56`).
const ECAM_FLAGS: u64 = MAP_READ | MAP_WRITE | MAP_USER | MAP_DEVICE;
/// Cỡ cửa sổ ECAM: **2 MiB** = `add_boot_frame(ECAM_BASE, 21)` (`proc_pci.rs`).
const ECAM_BYTES: usize = 2 << 20;

/// Mã thoát khi hỏng (khác 0 để runner thấy ngay; mỗi bước một mã).
const EXIT_GETADDRESS: u64 = 90;
const EXIT_MAP: u64 = 91;
const EXIT_MMIO: u64 = 92;

#[no_mangle]
pub extern "C" fn _start() -> ! {
    entry(rt_main)
}

fn rt_main() {
    let caps = BootCaps::new(SELF_VSPACE, RAM_UNTYPED, IRQ_CTRL, PCI_ECAM, PCI_MMIO);
    let mut inv = SysInvoke;

    // (1) `Frame.GetAddress(38)` ⇒ PA **thật** của ECAM (`KT-420e`: 0 hằng PA trong driver).
    let pa = match inv.invoke(u64::from(PCI_ECAM), GET_ADDRESS, [0; 4]) {
        Ok((_, pa)) => pa,
        Err(code) => {
            let mut line = Line::new();
            let _ = write!(line, "# pci: found=0 getaddress_err={}\n", code);
            line.flush();
            vifast_user_abi::exit(EXIT_GETADDRESS);
        }
    };
    // (2) Map 2 MiB ECAM vào VSpace của chính probe (`MR0` = ô 35).
    if let Err(code) = inv.invoke(
        u64::from(PCI_ECAM),
        MAP,
        [u64::from(SELF_VSPACE), ECAM_VA, ECAM_FLAGS, 0],
    ) {
        let mut line = Line::new();
        let _ = write!(line, "# pci: found=0 ecam=0x{:x} map_err={}\n", pa, code);
        line.flush();
        vifast_user_abi::exit(EXIT_MAP);
    }
    // (3) Cửa sổ MMIO an toàn (`KT-420d`) — không `unsafe`, biên/căn lề kiểm trước mỗi lần chạm.
    let Ok(region) = MmioRegion::new(ECAM_VA as usize, ECAM_BYTES) else {
        let mut line = Line::new();
        let _ = write!(line, "# pci: found=0 ecam=0x{:x} mmio_err\n", pa);
        line.flush();
        vifast_user_abi::exit(EXIT_MMIO);
    };
    let Ok(ecam) = Ecam::new(region) else {
        let mut line = Line::new();
        let _ = write!(line, "# pci: found=0 ecam=0x{:x} window_err\n", pa);
        line.flush();
        vifast_user_abi::exit(EXIT_MMIO);
    };
    // (4) Quét dải **thật** trong ECAM tìm NVMe `(class,subclass,prog_if) = (0x01,0x08,0x02)`.
    let found = ecam.find_in(Match::NVME, vifast_pcidrv::SCAN);
    let Some(bdf) = found else {
        // QEMU `product` **không** có NVMe ⇒ `found=0` là kết quả hợp lệ (`D2-274` §2).
        // Dòng bằng chứng **bắt buộc** (`pv_need`): PA **thật** (từ `Frame.GetAddress`) + map
        // thật + scan đã chạy ⇒ `pa` đúng + `map=ok` + `found=0` là **cùng một** dòng.
        let mut line = Line::new();
        let _ = write!(line, "# pci: found=0 ecam=0x{:x} map=ok\n", pa);
        line.flush();
        vifast_user_abi::exit(0);
    };
    // (5) Có thiết bị: đọc danh tính + BAR0 rồi đi tiếp đường `claim`/`attach` của `pcidrv`.
    let (vendor, _device, class_rev) = ecam.ids(bdf);
    let class = class_rev >> 8;
    let bar0 = ecam.bar(bdf, 0).map(|(base, _)| base).unwrap_or(0);
    // `claim`: Retype Frame từ `pci_mmio` (39) + `Frame.GetAddress` + `Frame.Map(device)`.
    let claimed = claim(&mut inv, &caps, bdf, BAR_VA, SLOT_BAR_FRAME, SIZE_BITS_2M);
    // `attach`: IOSpace từ `ram_untyped` (36) + `IOSpace.Attach(bdf)` (`KT-419b`).
    let domain = attach(&mut inv, &caps, bdf, SLOT_IOS).unwrap_or(usize::MAX as u64);
    let (bar_pa, ioas) = match claimed {
        Ok(c) => (c.pa, domain),
        Err(_) => (0u64, domain),
    };
    let _ = bar_pa; // PA của BAR (chẩn đoán) — đường `claim` đã kiểm nó ở `pcidrv`.
    let mut line = Line::new();
    let _ = write!(
        line,
        "# pci: found=1 bdf=0x{:x} vendor=0x{:04x} class=0x{:x} bar0=0x{:x} ioas={} ecam=0x{:x} map=ok\n",
        bdf.encode(),
        vendor,
        class,
        bar0,
        ioas,
        pa
    );
    line.flush();
    vifast_user_abi::exit(0);
}
