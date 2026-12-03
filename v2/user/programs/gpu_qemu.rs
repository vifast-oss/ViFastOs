// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-423j-b`** (`D2-271` cutover #3, `D2-274` R2, `D2-275` Q3/Q5) — `gpu_qemu.elf`: driver
//! **`virtio-gpu` 2D chạy hoàn toàn ở U-mode** trên ảnh sản phẩm riscv64 thật.
//!
//! # Vì sao chương trình này tồn tại
//!
//! `KT-423f` đã xoá `virtio_gpu.rs` khỏi kernel, nên bằng chứng "GPU vẽ được" **chỉ** có thể do
//! U-mode sinh ra. `KT-423j-b` nối crate `vifast-gpusrv` (`KT-423`) vào ảnh thật bằng chương
//! trình này: probe PCI → claim BAR → DMA 2 MiB → `GpuSrv::init` → `display_info` →
//! `RESOURCE_CREATE_2D` 640×480 → `RESOURCE_ATTACH_BACKING` → `SET_SCANOUT` → **tô 4 vùng màu**
//! vào framebuffer → `flush` (`TRANSFER_TO_HOST_2D` + `RESOURCE_FLUSH`) → in **một** dòng
//! `# gpu: create_2d ok scanout ok fill=… sha=… ok=1`. Runner `v2/test/boot/gpu.sh` chụp PPM
//! (`screendump`) rồi `gpu_ppm.py` so **đúng 4 vùng màu** trên ảnh chụp — bằng chứng pixel thật.
//!
//! # Hợp đồng với kernel ([`crate::proc_gpu`], `BootCapLayout` v3)
//!
//! | ô | cap |
//! |---:|---|
//! | 35 | `VSpace` của chính gpu (`MR0` của `Frame.Map`) |
//! | 36 | `Untyped` **RAM** (nguồn nạp ảnh — **không** dùng cho DMA) |
//! | 37 | `IrqControl` (không dùng: poll — `D2-275` Q5 #2) |
//! | 38 | `Frame` 2 MiB của ECAM |
//! | 39 | `Untyped` **Device** phủ leaf BAR đầu cửa sổ MMIO PCI (nguồn `Retype(Frame, 21)`) |
//! | 43 | `Frame` **2 MiB RAM** cho DMA (framebuffer + virtqueue) — rig dựng bằng `add_boot_frame` |
//!
//! # Vì sao DMA là `Frame` **2 MiB** từ ô 43 (không `Retype` từ `Untyped`)
//!
//! Framebuffer 640×480×4 = **1.200 KiB** phải **liên tục vật lý** (19 mảnh `attach_backing`), và
//! `virtio-gpu` bắt buộc một khung 2 MiB (`DMA_FRAME_BYTES`). Watermark PA của `Untyped` nạp ảnh
//! **không** còn căn 2 MiB sau khi loader cấp các trang ELF/PageTable (đo ở `KT-423j`:
//! `Retype(Frame, 21)` ⇒ `Alignment`), nên rig cấp **sẵn** một `Frame` 2 MiB căn 2 MiB bằng
//! `add_boot_frame` (cùng khuôn `proc_nvme`, không đốt khe `Untyped` nào — `MAX_UNTYPED_SLOTS`
//! là bất biến, không nới).
//!
//! # `sha` là phép đo **thật**
//!
//! Sau khi tô, chương trình băm FNV-1a 64 toàn bộ framebuffer (1.228.800 B) và in hex. Nếu nội
//! dung ảnh không được tô đúng, `gpu_ppm.py` đỏ ở pixel; nếu ai đó in hằng `sha`, giá trị phải
//! trùng **cùng** một bố cục 4 vùng — cả hai phía đều đo từ dữ liệu đã ghi vào DMA.
#![no_std]
#![no_main]
// Không `forbid(unsafe_code)` Ở TỆP CHƯƠNG TRÌNH: `#[no_mangle]` cho `_start` là thuộc tính
// `unsafe` trong edition 2021 (cùng lý do `pci_probe.rs`/`rng_qemu.rs`). Logic nằm trong
// `vifast-gpusrv` (`#![forbid(unsafe_code)]`).

extern crate alloc;
extern crate vifast_gpusrv;
extern crate vifast_pcidrv;
extern crate vifast_rt;
extern crate vifast_user_abi;
extern crate vifast_virtio;

use core::fmt::{self, Write};

use vifast_gpusrv::dev::{self, Layout, Reserved};
use vifast_gpusrv::{
    GpuSrv, SpinClock, DMA_FRAME_BYTES, FB_BYTES, FB_HEIGHT, FB_OFFSET, FB_WIDTH,
};
use vifast_pcidrv::cap::BootCaps;
use vifast_pcidrv::invoke::{Invoke, SysInvoke};
use vifast_rt::{entry, BumpAlloc};
use vifast_virtio::dma::DmaPool;
use vifast_virtio::gpu::Rect;

/// `#[global_allocator]` — `vifast-rt` (`--cfg rt_alloc`); `unsafe` của `GlobalAlloc` nằm ở shim
/// (`v2/user/runtime/lib.rs`, allowlist `D2-17`), **không** ở tệp này.
#[global_allocator]
static ALLOC: BumpAlloc = BumpAlloc;

/// Ô cap `VSpace` của chính gpu (`BootCapLayout.self_vspace`).
const SELF_VSPACE: u16 = 35;
/// Ô cap `Untyped` RAM (`BootCapLayout.ram_untyped`) — chỉ để thoả `BootCaps`.
const RAM_UNTYPED: u16 = 36;
/// Ô cap `IrqControl` (`BootCapLayout.irq_ctrl`).
const IRQ_CTRL: u16 = 37;
/// Ô cap `Frame` 2 MiB ECAM (`BootCapLayout.pci_ecam`).
const PCI_ECAM: u16 = 38;
/// Ô cap `Untyped` Device leaf BAR (`BootCapLayout.pci_mmio`).
const PCI_MMIO: u16 = 39;
/// Ô cap `Frame` **2 MiB RAM** cho DMA (`proc_gpu::DMA_FRAME_SLOT`, `add_boot_frame`).
const DMA_FRAME: u16 = 43;

/// Ô nháp `Retype(Frame, 21)` cho BAR, `Retype(IOSpace)`.
const SLOT_BAR_FRAME: u64 = 40;
const SLOT_IOS: u64 = 42;

/// VA (root index 1 của Sv39) **ngoài** mọi segment/stack/IPC buffer của loader.
const ECAM_VA: u64 = 0x5000_0000;
/// VA căn 2 MiB của BAR (một Frame Device 2 MiB).
const BAR_VA: u64 = 0x5020_0000;
/// VA căn 2 MiB của khung DMA (framebuffer 1.200 KiB phải liên tục vật lý).
const DMA_VA: u64 = 0x5040_0000;

/// Ngân sách poll **mỗi** lệnh (`SpinClock`): đo được, tất định — không deadline (U-mode không
/// có cap timer).
const SPINS: u64 = 8_000_000;

/// Bốn vùng màu 2×2 của framebuffer: `(r, g, b)` — nửa trên đỏ|lục, nửa dưới lam|trắng.
///
/// Đây là **hợp đồng** với `v2/test/boot/gpu_ppm.py` (cùng bốn màu, cùng bố cục); ảnh chụp PPM
/// so **từng vùng** nên nếu driver không tô/flush thì mọi vùng đều đỏ.
pub const QUADS: [(u8, u8, u8); 4] = [
    (255, 0, 0),   // trên-trái: đỏ
    (0, 255, 0),   // trên-phải: lục
    (0, 0, 255),   // dưới-trái: lam
    (255, 255, 255), // dưới-phải: trắng
];

/// Đệm một dòng ≤ 176 B và in bằng **một** syscall `DebugPutStr` (khuôn `pci_probe.rs`).
struct Line {
    buf: [u8; 176],
    len: usize,
}

impl Line {
    fn new() -> Self {
        Self {
            buf: [0; 176],
            len: 0,
        }
    }

    fn flush(&self) {
        vifast_user_abi::put(&self.buf[..self.len]);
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

/// In **một** dòng `# gpu: …`.
macro_rules! gpu_line {
    ($($arg:expr),* $(,)?) => {{
        let mut line = Line::new();
        let _ = write!(line, "# gpu: ");
        let _ = write!(line, $($arg),*);
        let _ = writeln!(line);
        line.flush();
    }};
}
use gpu_line;

#[no_mangle]
pub extern "C" fn _start() -> ! {
    entry(rt_main)
}

/// FNV-1a 64 trên một lát byte — băm **nội dung framebuffer** đã tô (không phải hằng).
fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// Tô **bốn vùng màu** vào framebuffer (BGRA, `B8G8R8A8_UNORM`: byte thứ tự B,G,R,A).
fn fill_quads(fb: &mut [u8]) {
    for y in 0..FB_HEIGHT as usize {
        let top = y < (FB_HEIGHT as usize) / 2;
        for x in 0..FB_WIDTH as usize {
            let left = x < (FB_WIDTH as usize) / 2;
            let (r, g, b) = QUADS[match (top, left) {
                (true, true) => 0,
                (true, false) => 1,
                (false, true) => 2,
                (false, false) => 3,
            }];
            let at = (y * FB_WIDTH as usize + x) * 4;
            fb[at] = b;
            fb[at + 1] = g;
            fb[at + 2] = r;
            fb[at + 3] = 0xff;
        }
    }
}

fn rt_main() {
    let caps = BootCaps::new(SELF_VSPACE, RAM_UNTYPED, IRQ_CTRL, PCI_ECAM, PCI_MMIO);
    let mut inv = SysInvoke;
    // Ô `dma_slot` của `Layout` để `0`: chương trình **không** gọi `dev::reserve` (DMA là `Frame`
    // rig đã dựng ở ô 43, không `Retype` từ `Untyped` nạp ảnh — xem đầu tệp).
    let layout = Layout::new(ECAM_VA, BAR_VA, DMA_VA, SLOT_BAR_FRAME, 0);

    // (1) ECAM + tìm `0x1af4:0x1050|0x1010` (class hiển thị `0x03`) + đọc toàn bộ số đo PCI.
    let (_ecam, found, report) = match dev::probe(&mut inv, &caps, &layout) {
        Ok(triple) => triple,
        Err(error) => {
            gpu_line!("no device stage=probe reason={}", error.name());
            vifast_user_abi::exit(0);
        }
    };
    // (2) BAR `Frame` 2 MiB.
    let bar_claimed = match dev::claim_bar(&mut inv, &caps, found.bdf, BAR_VA, SLOT_BAR_FRAME) {
        Ok(claimed) => claimed,
        Err(error) => {
            gpu_line!("no device stage=claim_bar reason={}", error.name());
            vifast_user_abi::exit(0);
        }
    };
    // (3) DMA 2 MiB: **Frame** rig đã dựng (ô 43) → kernel map + trả PA (`map_from_cap`).
    let dma_va = usize::try_from(DMA_VA).unwrap_or(0);
    let (dma_region, dma_pa) = match vifast_user_abi::dma::DmaRegion::map_from_cap(
        u64::from(SELF_VSPACE),
        u64::from(DMA_FRAME),
        dma_va,
        DMA_FRAME_BYTES,
    ) {
        Ok(pair) => pair,
        Err(error) => {
            gpu_line!("fail stage=dma detail={:?}", error);
            vifast_user_abi::exit(0);
        }
    };
    let dma_token =
        match vifast_user_abi::dma::DmaBuf::new(dma_region, 0, DMA_FRAME_BYTES, dma_pa) {
            Ok(token) => token,
            Err(error) => {
                gpu_line!("fail stage=dma_buf detail={:?}", error);
                vifast_user_abi::exit(0);
            }
        };
    let reserved = Reserved {
        bar: bar_claimed,
        token: dma_token,
        dma_pa,
    };
    let bar_pa = reserved.bar.pa;
    // (4) Dịch offset capability về gốc khung đã claim (watermark `Retype` không cho chọn offset).
    let pci = match dev::bind_bar(&report, &reserved.bar) {
        Ok(pci) => pci,
        Err(error) => {
            gpu_line!("fail stage=bind reason={}", error.name());
            vifast_user_abi::exit(0);
        }
    };
    let region = match dev::bar_region(&reserved.bar) {
        Ok(region) => region,
        Err(error) => {
            gpu_line!("fail stage=region reason={}", error.name());
            vifast_user_abi::exit(0);
        }
    };
    let (mut bus, mut dma) = match dev::attach_device(&region, &pci, reserved.token) {
        Ok(pair) => pair,
        Err(error) => {
            gpu_line!("fail stage=attach reason={}", error.name());
            vifast_user_abi::exit(0);
        }
    };
    // (5) `IOSpace.Attach` **tuỳ chọn**: `NotSupported 18` = vắng IOMMU ⇒ đường `IOVA = PA`.
    let ioas = dev::attach_optional(&mut inv, &caps, found.bdf, SLOT_IOS).unwrap_or(None);

    // (6) Bring-up + 2D: init → display_info → create_2d → attach_backing → set_scanout.
    let mut clock = SpinClock::new(0);
    let mut gpu = match GpuSrv::init(&mut bus, &mut dma, &mut clock, &pci) {
        Ok(gpu) => gpu,
        Err(error) => {
            gpu_line!(
                "fail stage=init reason={} detail={} bar_pa=0x{:x} dma_pa=0x{:x} ioas={}",
                error.name(),
                error.detail(),
                bar_pa,
                dma_pa,
                match ioas {
                    Some(domain) => domain as i64,
                    None => -1,
                }
            );
            vifast_user_abi::exit(0);
        }
    };
    let mode = match gpu.display_info(&mut bus, &mut dma, &mut clock) {
        Ok(mode) => mode,
        Err(error) => {
            gpu_line!("fail stage=display_info reason={} detail={}", error.name(), error.detail());
            vifast_user_abi::exit(0);
        }
    };
    if let Err(error) = gpu.create_2d(&mut bus, &mut dma, &mut clock) {
        gpu_line!("fail stage=create_2d reason={} detail={}", error.name(), error.detail());
        vifast_user_abi::exit(0);
    }
    let entries = match gpu.attach_backing(&mut bus, &mut dma, &mut clock) {
        Ok(entries) => entries,
        Err(error) => {
            gpu_line!("fail stage=attach_backing reason={} detail={}", error.name(), error.detail());
            vifast_user_abi::exit(0);
        }
    };
    if let Err(error) = gpu.set_scanout(&mut bus, &mut dma, &mut clock) {
        gpu_line!("fail stage=set_scanout reason={} detail={}", error.name(), error.detail());
        vifast_user_abi::exit(0);
    }

    // (7) Tô **bốn vùng màu** vào framebuffer (trong khung DMA đã attach) rồi băm nội dung.
    let need = FB_OFFSET + FB_BYTES;
    if need > dma.capacity() {
        gpu_line!("fail stage=fb_overflow need={} capacity={}", need, dma.capacity());
        vifast_user_abi::exit(0);
    }
    {
        let bytes = dma.bytes();
        fill_quads(&mut bytes[FB_OFFSET..FB_OFFSET + FB_BYTES]);
        dma.sync_for_device(FB_OFFSET, FB_BYTES);
    }
    let sha = fnv1a(&dma.bytes()[FB_OFFSET..FB_OFFSET + FB_BYTES]);
    // (8) `TRANSFER_TO_HOST_2D` + `RESOURCE_FLUSH` toàn framebuffer — điểm ảnh lên surface host.
    if let Err(error) = gpu.flush(Rect::full(FB_WIDTH, FB_HEIGHT), &mut bus, &mut dma, &mut clock) {
        gpu_line!("fail stage=flush reason={} detail={}", error.name(), error.detail());
        vifast_user_abi::exit(0);
    }
    let stats = gpu.stats();
    let pixels = (FB_WIDTH as u64) * (FB_HEIGHT as u64);
    gpu_line!("ready device=0x{:04x} vendor=0x{:04x} bar_pa=0x{:x} dma_pa=0x{:x} mode={}x{} fb={}x{} enabled={} warn={} entries={}",
        report.device,
        report.vendor,
        bar_pa,
        dma_pa,
        mode.width,
        mode.height,
        FB_WIDTH,
        FB_HEIGHT,
        u8::from(mode.enabled),
        u8::from(gpu.mode_warn()),
        entries
    );
    gpu_line!("create_2d ok scanout ok fill={} sha={:016x} ok=1", pixels, sha);
    gpu_line!(
        "stats commands={} errors={} timeouts={} ticks={}",
        stats.commands,
        stats.errors,
        stats.timeouts,
        clock.ticks()
    );
    // `Yield` một lượt để kernel kịp chạy vòng của nó trước khi tiến trình thoát (cùng khuôn
    // `input_qemu`; `SYS_YIELD` = 12 — số của shim, không phải hằng của kernel).
    let _ = vifast_user_abi::syscall7(12, 0, 0, 0, 0, 0, 0);
    vifast_user_abi::exit(0);
}
