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
//! # `KT-436` — vì sao **không** đăng ký `namesrv` (khác `net`)
//!
//! `KT-436` yêu cầu các dịch vụ còn lại (`net`, `gpu`, `input`, `rng`) đăng ký tên qua
//! `NS_EP`. Với chương trình này, **chưa thể** và **chưa nên**, vì ba lý do đo được:
//!
//! 1. **Không có `Endpoint` nào để đăng ký**: đây là driver **một lượt** (bring-up → in evidence
//!    → `Exit`), không có hợp đồng request/reply trong `spec/protocols/` ⇒ không tồn tại object
//!    `Endpoint` mang tên dịch vụ. `ns.vidl` `register` **bắt buộc** mang cap `Endpoint` — gửi
//!    rỗng là request sai hợp đồng, namesrv trả `InvalidCapability` (1).
//! 2. **Cspace riêng không có `NS_EP`**: rig `proc_gpu` chỉ cấp `35..39` (+ DMA frame), **không** copy
//!    ô `28`; `Call(28)` trả `InvalidCapability` **ngay** (`KT-436b`, phần kernel — ngoài phạm vi
//!    user-space của task này).
//! 3. **namesrv không tồn tại trong ảnh này**: ảnh bật feature `product-gpu`, **không** bật
//!    `product-fs`/`product-exec` nên `namesrv` (nạp **trễ sau `exec` đầu tiên**, `KT-425`)
//!    không bao giờ lên.
//!
//! Vì vậy chương trình **cố ý không** gọi `ns.register`: thêm một lời gọi luôn hỏng chỉ tạo dòng
//! evidence giả. Đường đúng là `KT-436b` (kernel: cấp `NS_EP` + `Endpoint` dịch vụ) và định
//! nghĩa `spec/protocols/<tên>.vidl` trước — khi đó client `ns` sẽ được thêm vào crate và
//! chương trình này đăng ký **một** lần ngay sau bring-up.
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
//! # `KT-435` — màn hình **terminal** (thêm vào, không thay bằng chứng cũ)
//!
//! Cùng chương trình này vẽ **hai** kiểu màn hình, chọn bằng một tín hiệu **tất định** đọc từ
//! ECAM: có `virtio-input` (`0x1af4:0x1052|0x1012`, base class `0x09`) hay không.
//!
//! | Kịch bản QEMU | Màn hình | Runner |
//! |---|---|---|
//! | chỉ `-device virtio-gpu-pci` | **bốn vùng màu** (như `KT-423j-b`) | `gpu.sh` ca cũ — không hồi quy |
//! | thêm `-device virtio-keyboard-pci` | **terminal** 80×24 (30 dòng mẫu, 6 dòng bị cuộn) | `gpu.sh` ca mới — `term_ppm.py` |
//!
//! Terminal dùng [`vifast_gpusrv::term::Term`] (lưới 8×8 + vòng scrollback 160 dòng) và **cùng**
//! bảng font 8×8 của `vifast_virtio::gpu` (`D2-110A`). Bàn phím ở đây chỉ dùng làm **tín hiệu
//! "máy này là terminal"** — driver bàn phím là `inputsrv`, rig `product-gpu` không có cap của
//! leaf `virtio-input` (`D2-274` §2), nên probe **không** đọc phím (xem báo cáo `KT-435`: khâu
//! "phím → pixel" cần một rig mở **cả hai** thiết bị — việc của kernel `build.rs`/`proc_input`).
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
use vifast_gpusrv::term::{Term, COLS as TERM_COLS, ROWS as TERM_ROWS};
use vifast_gpusrv::{
    GpuSrv, SpinClock, DMA_FRAME_BYTES, FB_BYTES, FB_HEIGHT, FB_OFFSET, FB_STRIDE, FB_WIDTH,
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
    (255, 0, 0),     // trên-trái: đỏ
    (0, 255, 0),     // trên-phải: lục
    (0, 0, 255),     // dưới-trái: lam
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

/// In **một** dòng `# term: …` (evidence của terminal đồ hoạ, `KT-435`) — cùng khuôn `gpu_line!`.
macro_rules! term_line {
    ($($arg:expr),* $(,)?) => {{
        let mut line = Line::new();
        let _ = write!(line, "# term: ");
        let _ = write!(line, $($arg),*);
        let _ = writeln!(line);
        line.flush();
    }};
}
use term_line;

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

/// Màn hình terminal **mẫu** (`KT-435`): 30 dòng × 80 cột, chỉ ASCII 32..126 (tiếng Việt
/// **không dấu** — bảng font 8×8 của `vifast_virtio::gpu` phủ đúng ASCII in được).
///
/// Sáu dòng đầu là "boot log" — chúng bị **cuộn khỏi** màn hình 24 dòng, nên phép kiểm PPM thấy
/// **đúng** 24 dòng cuối và evidence in `scrolls=6`; đó là bằng chứng cuộn **thật** (không phải
/// hằng số in ra).
const SAMPLE_SCREEN: [&str; 30] = [
    "# boot: vifast-os riscv64 -- 128 MiB RAM, smp 1",
    "# boot: gpusrv U-mode: virtio-gpu 2D (controlq 16)",
    "# boot: inputsrv U-mode: virtio-keyboard (eventq 8)",
    "# boot: k3 shell: handoff",
    "# term: scrollback 160 dong x 80 cot",
    "# term: font 8x16 (ASCII + 68 chu tieng Viet), mot nguon vifast-virtio",
    "# shell: ViFastOS terminal do hoa -- 80x24, o 8x16",
    "# gpu: virtio-gpu 2D o U-mode, framebuffer 640x480",
    "# term: Tiếng Việt đủ dấu — Đắk Lắk, Đà Nẵng, hồ sơ, ữ ộ ễ ỹ ặ",
    "",
    "vifast> help",
    "  ls      liet ke thu muc",
    "  cat     in noi dung tep",
    "  run     chay chuong trinh",
    "  exit    thoat shell",
    "",
    "vifast> cat /etc/motd",
    "  ViFastOS — hệ điều hành học thuật.",
    "  Mọi kết luận phải có số đo đi kèm.",
    "",
    "vifast> ls /dev",
    "  gpu0  kbd0  uart0  rtc0",
    "",
    "vifast> echo \"xin chao tu terminal\"",
    "  xin chao tu terminal",
    "",
    "vifast> grep -c '#' /proc/evidence",
    "  12",
    "",
    "vifast>",
];

/// Ghi [`SAMPLE_SCREEN`] vào `term` (dòng cuối **không** có `\n` ⇒ con trỏ đứng ngay sau prompt).

fn write_sample_screen(term: &mut Term) {
    let last = SAMPLE_SCREEN.len() - 1;
    for (index, line) in SAMPLE_SCREEN.iter().enumerate() {
        let _ = term.puts(line);
        if index < last {
            term.putc(b'\n');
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
    let (ecam, found, report) = match dev::probe(&mut inv, &caps, &layout) {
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
    let dma_token = match vifast_user_abi::dma::DmaBuf::new(dma_region, 0, DMA_FRAME_BYTES, dma_pa)
    {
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
            gpu_line!(
                "fail stage=display_info reason={} detail={}",
                error.name(),
                error.detail()
            );
            vifast_user_abi::exit(0);
        }
    };
    if let Err(error) = gpu.create_2d(&mut bus, &mut dma, &mut clock) {
        gpu_line!(
            "fail stage=create_2d reason={} detail={}",
            error.name(),
            error.detail()
        );
        vifast_user_abi::exit(0);
    }
    let entries = match gpu.attach_backing(&mut bus, &mut dma, &mut clock) {
        Ok(entries) => entries,
        Err(error) => {
            gpu_line!(
                "fail stage=attach_backing reason={} detail={}",
                error.name(),
                error.detail()
            );
            vifast_user_abi::exit(0);
        }
    };
    if let Err(error) = gpu.set_scanout(&mut bus, &mut dma, &mut clock) {
        gpu_line!(
            "fail stage=set_scanout reason={} detail={}",
            error.name(),
            error.detail()
        );
        vifast_user_abi::exit(0);
    }

    // (7) Tô **bốn vùng màu** vào framebuffer (trong khung DMA đã attach) rồi băm nội dung.
    let need = FB_OFFSET + FB_BYTES;
    if need > dma.capacity() {
        gpu_line!(
            "fail stage=fb_overflow need={} capacity={}",
            need,
            dma.capacity()
        );
        vifast_user_abi::exit(0);
    }
    {
        let bytes = dma.bytes();
        fill_quads(&mut bytes[FB_OFFSET..FB_OFFSET + FB_BYTES]);
        dma.sync_for_device(FB_OFFSET, FB_BYTES);
    }
    let sha = fnv1a(&dma.bytes()[FB_OFFSET..FB_OFFSET + FB_BYTES]);
    // (8) `TRANSFER_TO_HOST_2D` + `RESOURCE_FLUSH` toàn framebuffer — điểm ảnh lên surface host.
    if let Err(error) = gpu.flush(
        Rect::full(FB_WIDTH, FB_HEIGHT),
        &mut bus,
        &mut dma,
        &mut clock,
    ) {
        gpu_line!(
            "fail stage=flush reason={} detail={}",
            error.name(),
            error.detail()
        );
        vifast_user_abi::exit(0);
    }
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
    gpu_line!(
        "create_2d ok scanout ok fill={} sha={:016x} ok=1",
        pixels,
        sha
    );

    // (9) **`KT-435`** — terminal đồ hoạ: khi máy **có bàn phím** (`virtio-input` thấy qua ECAM —
    // chỉ đọc config space, không claim) thì màn hình được vẽ thành **terminal** 80×24 thay vì
    // bốn vùng màu. Đây là **tín hiệu kịch bản tất định**: `gpu.sh` ca cũ (chỉ `virtio-gpu-pci`)
    // giữ nguyên bốn vùng màu — không hồi quy; ca mới thêm `-device virtio-keyboard-pci` để chấm
    // ảnh chụp **chữ** (`term_ppm.py`). Không có bàn phím thì vẫn vẽ bốn vùng màu như cũ.
    match dev::find_input(&ecam, vifast_pcidrv::SCAN) {
        Some(kbd) => {
            // Màn hình mẫu (30 dòng ⇒ 6 dòng bị cuộn khỏi lưới 24 dòng).
            // `term::EMPTY` (const) — dựng **một** bản trên stack; `Term::new()` sinh thêm một
            // giá trị tạm 12,8 KiB ⇒ tràn stack U-mode 32 KiB (đo được: `fault … NotMapped`).
            let mut term = vifast_gpusrv::term::EMPTY;
            write_sample_screen(&mut term);
            let (ink, model, sha_term) = {
                let screen = &mut dma.bytes()[FB_OFFSET..FB_OFFSET + FB_BYTES];
                let ink =
                    match term.render(screen, FB_WIDTH as usize, FB_HEIGHT as usize, FB_STRIDE) {
                        Ok(ink) => ink,
                        Err(error) => {
                            term_line!("fail stage=render reason={:?} ok=0", error);
                            vifast_user_abi::exit(0);
                        }
                    };
                dma.sync_for_device(FB_OFFSET, FB_BYTES);
                (
                    ink,
                    term.ink_pixels(),
                    fnv1a(&dma.bytes()[FB_OFFSET..FB_OFFSET + FB_BYTES]),
                )
            };
            // `TRANSFER_TO_HOST_2D` + `RESOURCE_FLUSH` lần hai — điểm ảnh **chữ** lên surface.
            if let Err(error) = gpu.flush(
                Rect::full(FB_WIDTH, FB_HEIGHT),
                &mut bus,
                &mut dma,
                &mut clock,
            ) {
                term_line!(
                    "fail stage=flush reason={} detail={} ok=0",
                    error.name(),
                    error.detail()
                );
                vifast_user_abi::exit(0);
            }
            let stats = term.stats();
            term_line!(
                "screen cols={} rows={} lines={} scrollback={} capacity={} scrolls={} chars={} wraps={} ink={} model={} sha={:016x} kbd=0x{:04x} ok=1",
                TERM_COLS,
                TERM_ROWS,
                term.total_lines(),
                term.scrollback_kept(),
                term.scrollback_capacity(),
                stats.scrolls,
                stats.chars,
                stats.wraps,
                ink,
                model,
                sha_term,
                kbd.device
            );
            // Dòng lịch sử đã **bị cuộn khỏi** màn hình (đọc lại từ vòng) — bằng chứng scrollback
            // không phải mảng rỗng: `back = ROWS` là dòng trên cùng của màn hình cũ.
            if let Some(line) = term.line(TERM_ROWS) {
                term_line!("scrollback back={} len={} ok=1", TERM_ROWS, line.len());
            }
        }
        // **`KT-760`** — ca **UI**: máy **không** có bàn phím nhưng **có** `virtio-rng`
        // (`-device virtio-rng-pci`) ⇒ vẽ **cây Semantic UI** bằng font 16×16 tiếng Việt/CJK
        // (`KT-757`) thay cho bốn vùng màu. Hai ca cũ **không đổi**: ca bốn vùng màu không có
        // RNG, ca terminal có bàn phím (nhánh trên thắng khi có cả hai). Ảnh chụp của ca này là
        // **PPM riêng** (`ui.ppm`) — đúng bài học `KT-754`: không ghi đè ảnh của ca terminal.
        None => match dev::find_rng(&ecam, vifast_pcidrv::SCAN) {
            Some(rng) => {
                let nodes = vifast_gpusrv::render::demo_tree_vi();
                let stats = {
                    let screen = &mut dma.bytes()[FB_OFFSET..FB_OFFSET + FB_BYTES];
                    match vifast_gpusrv::render::render_tree(
                        screen,
                        FB_WIDTH as usize,
                        FB_HEIGHT as usize,
                        FB_STRIDE,
                        &nodes,
                        "ViFastOs",
                    ) {
                        Ok(stats) => stats,
                        Err(error) => {
                            term_line!("ui fail stage=render reason={:?} ok=0", error);
                            vifast_user_abi::exit(0);
                        }
                    }
                };
                dma.sync_for_device(FB_OFFSET, FB_BYTES);
                // Đếm pixel màu chữ Terminal **trong bộ nhớ guest** — nguồn thứ nhất của phép
                // kiểm ba nguồn (guest đếm / ảnh chụp đếm / mô hình font), đúng khuôn `KT-435`.
                let ink_ui = {
                    let screen = &dma.bytes()[FB_OFFSET..FB_OFFSET + FB_BYTES];
                    let want = vifast_gpusrv::render::COLOR_FG_TERM.to_le_bytes();
                    let mut n = 0usize;
                    let mut at = 0usize;
                    while at + 4 <= screen.len() {
                        if screen[at..at + 4] == want {
                            n += 1;
                        }
                        at += 4;
                    }
                    n
                };
                let sha_ui = fnv1a(&dma.bytes()[FB_OFFSET..FB_OFFSET + FB_BYTES]);
                // `TRANSFER_TO_HOST_2D` + `RESOURCE_FLUSH` lần hai — điểm ảnh **cây UI** lên surface.
                if let Err(error) = gpu.flush(
                    Rect::full(FB_WIDTH, FB_HEIGHT),
                    &mut bus,
                    &mut dma,
                    &mut clock,
                ) {
                    term_line!(
                        "ui fail stage=flush reason={} detail={} ok=0",
                        error.name(),
                        error.detail()
                    );
                    vifast_user_abi::exit(0);
                }
                term_line!(
                    "ui windows={} nodes={} ink={} sha={:016x} rng=0x{:04x} ok=1",
                    stats.windows,
                    stats.nodes_seen,
                    ink_ui,
                    sha_ui,
                    rng.device
                );
            }
            None => term_line!("skip reason=no-kbd"),
        },
    }

    let stats = gpu.stats();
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
