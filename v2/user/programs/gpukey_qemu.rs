// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-435b`** (`D2-298`) — `gpukey_qemu.elf`: **một** tiến trình U-mode mở **cả**
//! `virtio-gpu` **và** `virtio-keyboard`, nên chứng minh trọn chuỗi **"phím → pixel"**:
//! init GPU → vẽ terminal 80×24 → arm bàn phím → đọc phím thật (`sendkey a` của runner) →
//! **echo ký tự vừa gõ vào chính terminal** → render + `TRANSFER_TO_HOST_2D`/`RESOURCE_FLUSH`
//! → ảnh PPM trên host có **đúng glyph** ở đúng ô.
//!
//! # Vì sao chương trình này tồn tại (nối hai nửa của `KT-435`)
//!
//! `KT-435` đã có hai nửa **rời**:
//!
//! * `input.sh` — `input_qemu` (`product-input`): phím → `term.vidl` (`# term: key a … echo=a`),
//!   rig **không** có cap `virtio-gpu` ⇒ không vẽ được pixel;
//! * `gpu.sh` ca 2 — `gpu_qemu` (`product-gpu`): màn hình → pixel (terminal + PPM), rig **không**
//!   có cap `virtio-input` ⇒ chỉ **đọc** config space của bàn phím để chọn kịch bản.
//!
//! Ảnh gộp `product-gpu-input` cấp **một** cspace cho **một** chương trình (chương trình này):
//! `Frame` DMA 2 MiB của GPU (ô 43), `Frame` 2 MiB cho **từng** leaf BAR (ô 39 GPU, ô 40 bàn
//! phím — kernel gán BAR leaf 0/leaf 1, không đè), `Untyped` RAM (ô 36) cho ảnh/PageTable và
//! `Frame` 4 KiB DMA của bàn phím (`Retype` từ ô 36, cùng đường `input_qemu`), ECAM (ô 38).
//! Không có cap boot mới: `spec/abi.toml` **không đổi**.
//!
//! # Hợp đồng với kernel ([`crate::proc_gpu::build_gpu_input`])
//!
//! | ô | cap |
//! |---:|---|
//! | 35 | `VSpace` của chính tiến trình |
//! | 36 | `Untyped` RAM 2 MiB (nạp ảnh/PageTable + `Retype(Frame, 12)` cho DMA bàn phím) |
//! | 37 | `IrqControl` (không dùng: driver poll — `D2-275` Q5 #2) |
//! | 38 | `Frame` 2 MiB ECAM |
//! | 39 | `Frame` 2 MiB leaf 0 — BAR `virtio-gpu` (kernel gán `0x4000_0000`) |
//! | 40 | `Frame` 2 MiB leaf 1 — BAR `virtio-keyboard` (kernel gán `0x4020_0000`) |
//! | 43 | `Frame` 2 MiB RAM DMA của GPU (framebuffer + virtqueue) |
//!
//! # Bằng chứng (hai dòng, do chính U-mode đo)
//!
//! * `# term: screen … ink=<sau> model=<sau> sha=<sau> kbd=0x1052 ok=1` — màn hình **sau** echo
//!   (khớp bộ chấm PPM hiện có của `term_ppm.py`);
//! * `# term: key a code=30 ascii=0x61 ink_before=… ink_after=… sha_before=… sha_after=… chars_before=…
//!   chars_after=… rounds=… events=… errors=0 ok=1` — **phím thật** đã thành **pixel**:
//!   `ink_after − ink_before` đúng bằng số pixel bật của glyph `a` (font 8×8 lấy từ
//!   `vifast_virtio::gpu` — một nguồn với trình render), và ảnh PPM có đúng ô đó.
//!
//! Poll **có trần** như `input_qemu`: U-mode không có cap timer (`D2-275` Q5 #2) nên ngân sách là
//! **vòng lặp** đo được, không phải deadline; hết ngân sách thì in `# input: none` rồi `Exit`.
#![no_std]
#![no_main]
// Không `forbid(unsafe_code)` Ở TỆP CHƯƠNG TRÌNH: `#[no_mangle]` cho `_start` là thuộc tính
// `unsafe` trong edition 2021 (cùng lý do `gpu_qemu.rs`/`input_qemu.rs`). Toàn bộ logic nằm trong
// hai crate `vifast-gpusrv`/`vifast-inputsrv` (`#![forbid(unsafe_code)]`).

extern crate alloc;
extern crate vifast_gpusrv;
extern crate vifast_inputsrv;
extern crate vifast_pcidrv;
extern crate vifast_rt;
extern crate vifast_user_abi;
extern crate vifast_virtio;

use core::fmt::{self, Write};

use vifast_gpusrv::dev as gdev;
use vifast_gpusrv::term::{self, Term, COLS as TERM_COLS, ROWS as TERM_ROWS};
use vifast_gpusrv::{
    GpuSrv, SpinClock as GpuClock, DMA_FRAME_BYTES, FB_BYTES, FB_HEIGHT, FB_OFFSET, FB_STRIDE,
    FB_WIDTH,
};
use vifast_inputsrv::dev as idev;
use vifast_inputsrv::term::TermIn;
use vifast_inputsrv::{InputSrv, Poll, SpinClock as InputClock};
use vifast_pcidrv::cap::BootCaps;
use vifast_pcidrv::claim::{Claimed, BAR_FLAGS};
use vifast_pcidrv::invoke::{Invoke, SysInvoke, GET_ADDRESS, MAP, RETYPE, SIZE_BITS_4K};
use vifast_rt::{entry, BumpAlloc};
use vifast_user_abi::dma::{DmaBuf, DmaRegion};
use vifast_user_abi::syscall7;
use vifast_virtio::dma::DmaPool;
use vifast_virtio::gpu::Rect;
use vifast_virtio::input::{key_to_ascii, InputEvent, EV_KEY};

/// `#[global_allocator]` — `vifast-rt` (`--cfg rt_alloc`); `unsafe` của `GlobalAlloc` nằm ở shim
/// (`v2/user/runtime/lib.rs`, allowlist `D2-17`), **không** ở tệp này.
#[global_allocator]
static ALLOC: BumpAlloc = BumpAlloc;

/// Ô cap `VSpace` của chính tiến trình (`BootCapLayout.self_vspace`).
const SELF_VSPACE: u16 = 35;
/// Ô cap `Untyped` RAM (`BootCapLayout.ram_untyped`).
const RAM_UNTYPED: u16 = 36;
/// Ô cap `IrqControl` (`BootCapLayout.irq_ctrl`).
const IRQ_CTRL: u16 = 37;
/// Ô cap `Frame` 2 MiB ECAM (`BootCapLayout.pci_ecam`).
const PCI_ECAM: u16 = 38;
/// Ô cap `Frame` 2 MiB leaf 0 — BAR GPU (`proc_gpu::PCI_MMIO_SLOT`).
const GPU_BAR: u16 = 39;
/// Ô cap `Frame` 2 MiB leaf 1 — BAR bàn phím (`proc_gpu::INPUT_BAR_FRAME_SLOT`).
const INPUT_BAR: u16 = 40;
/// Ô cap `Frame` 2 MiB RAM DMA của GPU (`proc_gpu::DMA_FRAME_SLOT`).
const GPU_DMA: u16 = 43;

/// Ô nháp `Retype(Frame, 12)` cho DMA 4 KiB của bàn phím.
const SLOT_INPUT_DMA: u64 = 41;
/// Ô nháp `Retype(IOSpace)` (tuỳ chọn — ảnh `rv` không IOMMU).
const SLOT_IOS: u64 = 42;

/// VA (root index 1 của Sv39) **ngoài** mọi segment/stack/IPC buffer của loader.
const ECAM_VA: u64 = 0x5000_0000;
/// VA căn 2 MiB của BAR GPU (một `Frame` Device 2 MiB).
const GPU_BAR_VA: u64 = 0x5020_0000;
/// VA căn 2 MiB của khung DMA GPU (framebuffer 1.200 KiB phải liên tục vật lý).
const GPU_DMA_VA: u64 = 0x5040_0000;
/// VA căn 2 MiB của BAR bàn phím (leaf 1 — `Frame` Device 2 MiB **khác** frame GPU).
const INPUT_BAR_VA: u64 = 0x5060_0000;
/// VA 4 KiB của khung DMA bàn phím (hai virtqueue + đệm sự kiện).
const INPUT_DMA_VA: u64 = 0x5080_0000;

/// Cỡ khung DMA bàn phím: **một** trang 4 KiB (đủ hai virtqueue + 16 đệm sự kiện).
const INPUT_DMA_BYTES: usize = 4096;
/// Ngân sách poll **mỗi** lượt (vòng đọc `used->idx`) — đo được và tất định, không phải deadline.
const POLL_SPINS: u64 = 4_000_000;
/// Số lượt poll rồi `Yield` để kernel kịp chạy vòng của nó (mỗi `Yield` là một `turn`).
const POLL_ROUNDS: usize = 8;
/// Mã syscall `Yield` của shim U-mode (`D2-274` §2: `SYS_YIELD`).
const SYS_YIELD: u64 = 12;
/// Ngân sách poll của **GPU** (mỗi lệnh 2D) — cùng mức đã đo ở `gpu_qemu`.
const GPU_SPINS: u64 = 8_000_000;

/// Đệm một dòng ≤ **384 B** và in bằng **một** syscall `DebugPutStr` (khuôn `gpu_qemu`).
///
/// Vì sao 384 (không 176 như `gpu_qemu`): dòng nghiệm thu `# term: key …` mang cả `ink_before`/
/// `ink_after`/hai `sha`/`chars`/bộ đếm phím; 176 B làm `writeln!` cắt giữa dòng và **mất newline**
/// (đo được ở lượt chạy đầu `KT-435b`: `key_do# gpu: stats …` dính một dòng) ⇒ bộ chấm không đọc
/// được. 384 B vẫn là một syscall, không cấp phát.
struct Line {
    buf: [u8; 384],
    len: usize,
}

impl Line {
    fn new() -> Self {
        Self {
            buf: [0; 384],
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

/// In **một** dòng `# gpu: …` (cùng khuôn `gpu_qemu`).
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

/// In **một** dòng `# term: …`.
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

/// In **một** dòng `# input: …` (`# input: ready` là mốc để `lib/monitor-sendkey.py` gửi phím).
macro_rules! input_line {
    ($($arg:expr),* $(,)?) => {{
        let mut line = Line::new();
        let _ = write!(line, "# input: ");
        let _ = write!(line, $($arg),*);
        let _ = writeln!(line);
        line.flush();
    }};
}
use input_line;

#[no_mangle]
pub extern "C" fn _start() -> ! {
    entry(rt_main)
}

/// FNV-1a 64 trên một lát byte — băm **nội dung framebuffer** đã vẽ (không phải hằng).
fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// Màn hình mẫu **giống** `# term: screen` của `gpu_qemu` (`KT-435`): 30 dòng, 6 dòng đầu bị cuộn
/// khỏi lưới 24 dòng; dòng cuối là prompt **không** có `\n` ⇒ con trỏ đứng ngay sau `vifast>` ở
/// ô `(row 23, col 7)`. Vì vậy ký tự echo `a` rơi **đúng** ô đó, và `term_ppm.py` kiểm được từng
/// pixel của ô (glyph `a` lấy từ **cùng** bảng font mà driver vẽ).
const SAMPLE_SCREEN: [&str; 30] = [
    "# boot: vifast-os riscv64 -- 128 MiB RAM, smp 1",
    "# boot: gpusrv U-mode: virtio-gpu 2D (controlq 16)",
    "# boot: inputsrv U-mode: virtio-keyboard (eventq 8)",
    "# boot: k3 shell: handoff",
    "# term: scrollback 160 dong x 80 cot",
    "# term: font ASCII 32..126, mot nguon vifast-virtio",
    "# shell: ViFastOS terminal do hoa -- 80x24, glyph 8x8",
    "# gpu: virtio-gpu 2D o U-mode, framebuffer 640x480",
    "# term: tieng Viet khong dau, ASCII 32..126",
    "",
    "vifast> help",
    "  ls      liet ke thu muc",
    "  cat     in noi dung tep",
    "  run     chay chuong trinh",
    "  exit    thoat shell",
    "",
    "vifast> cat /etc/motd",
    "  ViFastOS -- he dieu hanh hoc thuat.",
    "  Moi ket luan phai co so do di kem.",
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

/// Ghi [`SAMPLE_SCREEN`] vào `term` (dòng cuối **không** có `\n` ⇒ con trỏ ngay sau prompt).
fn write_sample_screen(term: &mut Term) {
    let last = SAMPLE_SCREEN.len() - 1;
    for (index, line) in SAMPLE_SCREEN.iter().enumerate() {
        let _ = term.puts(line);
        if index < last {
            term.putc(b'\n');
        }
    }
}

/// Render terminal vào framebuffer trong pool DMA rồi trả `(ink, model, sha)`:
/// `ink` do `Term::render` đo (số pixel FG đã tô), `model` do `Term::ink_pixels` đếm **độc lập**
/// từ mô hình, `sha` băm **nội dung thật** của framebuffer.
fn render_frame<D: DmaPool>(term: &mut Term, dma: &mut D) -> Option<(usize, usize, u64)> {
    let capacity = dma.capacity();
    if FB_OFFSET.checked_add(FB_BYTES)? > capacity {
        return None;
    }
    let screen = &mut dma.bytes()[FB_OFFSET..FB_OFFSET + FB_BYTES];
    let ink = term
        .render(screen, FB_WIDTH as usize, FB_HEIGHT as usize, FB_STRIDE)
        .ok()?;
    let model = term.ink_pixels();
    dma.sync_for_device(FB_OFFSET, FB_BYTES);
    let sha = fnv1a(&dma.bytes()[FB_OFFSET..FB_OFFSET + FB_BYTES]);
    Some((ink, model, sha))
}

/// `Frame.Map` một cap `Frame` 2 MiB (BAR đã được kernel gán vào đúng leaf) rồi trả [`Claimed`].
///
/// Hai invocation — `Frame.GetAddress` (PA thật, không hằng) + `Frame.Map` cờ
/// `R|W|U|DEVICE` — đúng chuỗi `pcidrv::claim` bước (2)-(3); bước (1) không cần vì kernel đã cấp
/// `Frame` của **đúng** leaf (ô 39/40) thay vì `Untyped` Device.
fn map_bar_frame(inv: &mut SysInvoke, slot: u16, va: u64) -> Result<Claimed, u64> {
    let (_, pa) = inv.invoke(u64::from(slot), GET_ADDRESS, [0; 4])?;
    inv.invoke(
        u64::from(slot),
        MAP,
        [u64::from(SELF_VSPACE), va, BAR_FLAGS, 0],
    )?;
    Ok(Claimed {
        pa,
        va,
        frame_slot: u64::from(slot),
        size_bits: 21,
    })
}

/// In byte ASCII dưới dạng `0x61` (không cần `format!` ở `no_std`) — khuôn `input_qemu`.
struct EchoByte(u8);

impl fmt::Display for EchoByte {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "0x{:02x}", self.0)
    }
}

fn rt_main() {
    let caps = BootCaps::new(SELF_VSPACE, RAM_UNTYPED, IRQ_CTRL, PCI_ECAM, GPU_BAR);
    let mut inv = SysInvoke;

    // ---------------------------------------------------------------- (1) GPU
    // ECAM + tìm `virtio-gpu` (`0x1af4:0x1050|0x1010`, class hiển thị) + đo toàn bộ PCI.
    let layout = gdev::Layout::new(ECAM_VA, GPU_BAR_VA, GPU_DMA_VA, 0, 0);
    let (ecam, found_gpu, report_gpu) = match gdev::probe(&mut inv, &caps, &layout) {
        Ok(triple) => triple,
        Err(error) => {
            gpu_line!("no device stage=probe reason={}", error.name());
            vifast_user_abi::exit(0);
        }
    };
    // BAR GPU: kernel đã gán ở leaf 0; chương trình map **Frame** ô 39 (không Retype).
    let gpu_bar = match map_bar_frame(&mut inv, GPU_BAR, GPU_BAR_VA) {
        Ok(bar) => bar,
        Err(code) => {
            gpu_line!("fail stage=bar_map abi={}", code);
            vifast_user_abi::exit(0);
        }
    };
    // DMA 2 MiB của GPU: `Frame` rig đã dựng (ô 43) → kernel map + trả PA.
    let gpu_dma_va = usize::try_from(GPU_DMA_VA).unwrap_or(0);
    let (gpu_region, gpu_dma_pa) = match DmaRegion::map_from_cap(
        u64::from(SELF_VSPACE),
        u64::from(GPU_DMA),
        gpu_dma_va,
        DMA_FRAME_BYTES,
    ) {
        Ok(pair) => pair,
        Err(error) => {
            gpu_line!("fail stage=dma detail={:?}", error);
            vifast_user_abi::exit(0);
        }
    };
    let gpu_token = match DmaBuf::new(gpu_region, 0, DMA_FRAME_BYTES, gpu_dma_pa) {
        Ok(token) => token,
        Err(error) => {
            gpu_line!("fail stage=dma_buf detail={:?}", error);
            vifast_user_abi::exit(0);
        }
    };
    let reserved = gdev::Reserved {
        bar: gpu_bar,
        token: gpu_token,
        dma_pa: gpu_dma_pa,
    };
    let gpu_bar_pa = reserved.bar.pa;
    let pci_gpu = match gdev::bind_bar(&report_gpu, &reserved.bar) {
        Ok(pci) => pci,
        Err(error) => {
            gpu_line!("fail stage=bind reason={}", error.name());
            vifast_user_abi::exit(0);
        }
    };
    let gpu_window = match gdev::bar_region(&reserved.bar) {
        Ok(region) => region,
        Err(error) => {
            gpu_line!("fail stage=region reason={}", error.name());
            vifast_user_abi::exit(0);
        }
    };
    let (mut gpu_bus, mut gpu_dma) =
        match gdev::attach_device(&gpu_window, &pci_gpu, reserved.token) {
            Ok(pair) => pair,
            Err(error) => {
                gpu_line!("fail stage=attach reason={}", error.name());
                vifast_user_abi::exit(0);
            }
        };
    let ioas_gpu = gdev::attach_optional(&mut inv, &caps, found_gpu.bdf, SLOT_IOS).unwrap_or(None);
    let mut gpu_clock = GpuClock::new(GPU_SPINS);
    let mut gpu = match GpuSrv::init(&mut gpu_bus, &mut gpu_dma, &mut gpu_clock, &pci_gpu) {
        Ok(gpu) => gpu,
        Err(error) => {
            gpu_line!(
                "fail stage=init reason={} detail={} bar_pa=0x{:x} dma_pa=0x{:x} ioas={}",
                error.name(),
                error.detail(),
                gpu_bar_pa,
                gpu_dma_pa,
                match ioas_gpu {
                    Some(domain) => domain as i64,
                    None => -1,
                }
            );
            vifast_user_abi::exit(0);
        }
    };
    let mode = match gpu.display_info(&mut gpu_bus, &mut gpu_dma, &mut gpu_clock) {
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
    if let Err(error) = gpu.create_2d(&mut gpu_bus, &mut gpu_dma, &mut gpu_clock) {
        gpu_line!(
            "fail stage=create_2d reason={} detail={}",
            error.name(),
            error.detail()
        );
        vifast_user_abi::exit(0);
    }
    let entries = match gpu.attach_backing(&mut gpu_bus, &mut gpu_dma, &mut gpu_clock) {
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
    if let Err(error) = gpu.set_scanout(&mut gpu_bus, &mut gpu_dma, &mut gpu_clock) {
        gpu_line!(
            "fail stage=set_scanout reason={} detail={}",
            error.name(),
            error.detail()
        );
        vifast_user_abi::exit(0);
    }

    // Màn hình **trước** khi gõ phím: dựng một lần từ `term::EMPTY` (12,8 KiB trên stack — không
    // qua giá trị tạm, bài học tràn stack `KT-435`), vẽ mẫu, render + flush tới surface host.
    let mut term = term::EMPTY;
    write_sample_screen(&mut term);
    let (ink_before, _model_before, sha_before) = match render_frame(&mut term, &mut gpu_dma) {
        Some(triple) => triple,
        None => {
            term_line!("fail stage=render phase=before ok=0");
            vifast_user_abi::exit(0);
        }
    };
    if let Err(error) = gpu.flush(
        Rect::full(FB_WIDTH, FB_HEIGHT),
        &mut gpu_bus,
        &mut gpu_dma,
        &mut gpu_clock,
    ) {
        term_line!(
            "fail stage=flush phase=before reason={} detail={} ok=0",
            error.name(),
            error.detail()
        );
        vifast_user_abi::exit(0);
    }

    // ---------------------------------------------------------------- (2) bàn phím
    let kbd = match idev::find(&ecam, vifast_pcidrv::SCAN) {
        Ok(found) => found,
        Err(error) => {
            term_line!("skip reason=no-kbd stage=find detail={}", error.detail());
            vifast_user_abi::exit(0);
        }
    };
    let report_kbd = match idev::report(&ecam, kbd.bdf) {
        Ok(report) => report,
        Err(error) => {
            term_line!(
                "skip reason=no-kbd stage=report name={} detail={}",
                error.name(),
                error.detail()
            );
            vifast_user_abi::exit(0);
        }
    };
    let kbd_bar = match map_bar_frame(&mut inv, INPUT_BAR, INPUT_BAR_VA) {
        Ok(bar) => bar,
        Err(code) => {
            term_line!("fail stage=bar_map kind=input abi={} ok=0", code);
            vifast_user_abi::exit(0);
        }
    };
    let pci_kbd = match idev::bind_bar(&report_kbd, &kbd_bar) {
        Ok(pci) => pci,
        Err(error) => {
            term_line!("fail stage=bind kind=input reason={} ok=0", error.name());
            vifast_user_abi::exit(0);
        }
    };
    let kbd_window = match idev::bar_region(&kbd_bar) {
        Ok(region) => region,
        Err(error) => {
            term_line!("fail stage=region kind=input reason={} ok=0", error.name());
            vifast_user_abi::exit(0);
        }
    };
    // DMA 4 KiB của bàn phím: `Retype(Frame, 12)` từ `Untyped` RAM (ô 36) — cùng đường đã đo ở
    // `input_qemu` (watermark sau loader **không** còn căn 2 MiB ⇒ `Frame 21` sẽ `Alignment`).
    let (_, kbd_dma_slot) = match inv.invoke(
        u64::from(RAM_UNTYPED),
        RETYPE,
        [SLOT_INPUT_DMA, idev::FRAME_OBJECT, SIZE_BITS_4K, 0],
    ) {
        Ok(pair) => pair,
        Err(code) => {
            term_line!("fail stage=dma_retype kind=input abi={} ok=0", code);
            vifast_user_abi::exit(0);
        }
    };
    let kbd_dma_va = usize::try_from(INPUT_DMA_VA).unwrap_or(0);
    let (kbd_region, kbd_dma_pa) = match DmaRegion::map_from_cap(
        u64::from(SELF_VSPACE),
        kbd_dma_slot,
        kbd_dma_va,
        INPUT_DMA_BYTES,
    ) {
        Ok(pair) => pair,
        Err(error) => {
            term_line!("fail stage=dma_map kind=input detail={:?} ok=0", error);
            vifast_user_abi::exit(0);
        }
    };
    let kbd_token = match DmaBuf::new(kbd_region, 0, INPUT_DMA_BYTES, kbd_dma_pa) {
        Ok(token) => token,
        Err(error) => {
            term_line!("fail stage=dma_buf kind=input detail={:?} ok=0", error);
            vifast_user_abi::exit(0);
        }
    };
    let (mut kbd_bus, mut kbd_dma) = match idev::attach_device(&kbd_window, &pci_kbd, kbd_token) {
        Ok(pair) => pair,
        Err(error) => {
            term_line!("fail stage=attach kind=input reason={} ok=0", error.name());
            vifast_user_abi::exit(0);
        }
    };
    let ioas_kbd = idev::attach_optional(&mut inv, &caps, kbd.bdf, SLOT_IOS).unwrap_or(None);
    let mut srv = InputSrv::new();
    let srv_report = match srv.init(&mut kbd_bus, &mut kbd_dma, &pci_kbd) {
        Ok(report) => report,
        Err(error) => {
            input_line!(
                "no device stage=init reason={} detail={} ok=0",
                error.name(),
                error.detail()
            );
            vifast_user_abi::exit(0);
        }
    };
    // Mốc **chính xác** để `lib/monitor-sendkey.py` gửi `sendkey a` (đệm đã arm đủ 8 đệm).
    input_line!("ready");
    input_line!(
        "dev device=0x{:04x} vendor=0x{:04x} bar_pa=0x{:x} bar_size={} dma_pa=0x{:x} queues=2 event_q={} status_q={} ioas={}",
        srv_report.device,
        srv_report.vendor,
        kbd_bar.pa,
        srv_report.bar_size,
        kbd_dma_pa,
        srv.event_queue_size(),
        srv.status_queue_size(),
        match ioas_kbd {
            Some(domain) => domain as i64,
            None => -1,
        }
    );

    // ---------------------------------------------------------------- (3) phím → pixel
    let mut input_clock = InputClock::new(POLL_SPINS);
    let mut key: Option<InputEvent> = None;
    let mut rounds = 0usize;
    while rounds < POLL_ROUNDS && key.is_none() {
        rounds += 1;
        loop {
            match srv.poll_bounded(&mut kbd_bus, &mut kbd_dma, &mut input_clock) {
                Poll::Event(event) => {
                    // Chỉ **nhấn** `EV_KEY` (value = 1); nhả phím (value = 0) không sinh byte.
                    if event.event_type == EV_KEY && event.value == 1 {
                        key = Some(event);
                        break;
                    }
                }
                Poll::NoInput => break,
            }
        }
        if key.is_none() {
            let _ = syscall7(SYS_YIELD, 0, 0, 0, 0, 0, 0);
        }
    }
    let input_stats = srv.stats();
    let Some(event) = key else {
        input_line!(
            "none rounds={} events={} timeouts={} errors={} key_downs={}",
            rounds,
            input_stats.events,
            input_stats.timeouts,
            input_stats.errors,
            input_stats.key_downs
        );
        term_line!("key none ink_before={} ok=0", ink_before);
        let _ = syscall7(SYS_YIELD, 0, 0, 0, 0, 0, 0);
        vifast_user_abi::exit(0);
    };
    let ascii = key_to_ascii(event.code, false);
    let Some(byte) = ascii else {
        term_line!(
            "key ? code={} ascii=none ink_before={} ok=0",
            event.code,
            ink_before
        );
        let _ = syscall7(SYS_YIELD, 0, 0, 0, 0, 0, 0);
        vifast_user_abi::exit(0);
    };
    // `term.vidl` **thật** (cùng hợp đồng `input.sh`): `TermIn` dịch sự kiện → byte, `get` trả
    // `status | (len << 8)`. Byte echo vào terminal đồ hoạ là byte của **cùng** đường đó.
    let mut terminal = TermIn::new();
    let fed = terminal.feed(event);
    let mut echo = [0u8; 8];
    let status = terminal.get(echo.len(), &mut echo);
    let echoed = usize::try_from((status >> 8) & 0x00FF_FFFF)
        .unwrap_or(0)
        .min(echo.len());
    let byte = if echoed == 1 { echo[0] } else { byte };
    let chars_before = term.stats().chars;
    term.putc(byte);
    let chars_after = term.stats().chars;
    let (ink_after, model_after, sha_after) = match render_frame(&mut term, &mut gpu_dma) {
        Some(triple) => triple,
        None => {
            term_line!("fail stage=render phase=after ok=0");
            vifast_user_abi::exit(0);
        }
    };
    if let Err(error) = gpu.flush(
        Rect::full(FB_WIDTH, FB_HEIGHT),
        &mut gpu_bus,
        &mut gpu_dma,
        &mut gpu_clock,
    ) {
        term_line!(
            "fail stage=flush phase=after reason={} detail={} ok=0",
            error.name(),
            error.detail()
        );
        vifast_user_abi::exit(0);
    }
    // Bằng chứng **pixel** của riêng GPU (resource 2D đã tạo + scanout bật + framebuffer đã flush)
    // — `sha_after` băm nội dung **sau** echo, cùng giá trị với dòng `# term: screen` dưới.
    gpu_line!(
        "ready device=0x{:04x} vendor=0x{:04x} bar_pa=0x{:x} dma_pa=0x{:x} mode={}x{} fb={}x{} enabled={} warn={} entries={}",
        report_gpu.device,
        report_gpu.vendor,
        gpu_bar_pa,
        gpu_dma_pa,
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
        (FB_WIDTH as u64) * (FB_HEIGHT as u64),
        sha_after
    );
    term_line!(
        "screen cols={} rows={} lines={} scrollback={} capacity={} scrolls={} chars={} wraps={} ink={} model={} sha={:016x} kbd=0x{:04x} ok=1",
        TERM_COLS,
        TERM_ROWS,
        term.total_lines(),
        term.scrollback_kept(),
        term.scrollback_capacity(),
        term.stats().scrolls,
        term.stats().chars,
        term.stats().wraps,
        ink_after,
        model_after,
        sha_after,
        kbd.device
    );
    // Dòng **nghiệm thu** `KT-435b`: phím thật (`code`/`ascii` từ `sendkey a`) đã thành pixel.
    term_line!(
        "key {} code={} ascii={} ink_before={} ink_after={} sha_before={:016x} sha_after={:016x} chars_before={} chars_after={} rounds={} events={} key_downs={} errors={} fed={} get=0x{:x} bytes={} ok=1",
        core::str::from_utf8(&[byte]).unwrap_or("?"),
        event.code,
        EchoByte(byte),
        ink_before,
        ink_after,
        sha_before,
        sha_after,
        chars_before,
        chars_after,
        rounds,
        input_stats.events,
        input_stats.key_downs,
        input_stats.errors,
        fed,
        status,
        echoed
    );
    let gpu_stats = gpu.stats();
    gpu_line!(
        "stats commands={} errors={} timeouts={} ticks={}",
        gpu_stats.commands,
        gpu_stats.errors,
        gpu_stats.timeouts,
        gpu_clock.ticks()
    );
    input_line!(
        "stats events={} syncs={} key_downs={} key_ups={} errors={} len_mismatch={} id_mismatch={} notifies={}",
        input_stats.events,
        input_stats.syncs,
        input_stats.key_downs,
        input_stats.key_ups,
        input_stats.errors,
        input_stats.len_mismatch,
        input_stats.id_mismatch,
        input_stats.notifies
    );
    let _ = syscall7(SYS_YIELD, 0, 0, 0, 0, 0, 0);
    vifast_user_abi::exit(0);
}
