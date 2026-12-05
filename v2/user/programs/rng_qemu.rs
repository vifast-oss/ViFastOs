// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-423j`** (`D2-271` cutover #3, `D2-274` R2, `D2-275` Q5) — `rng_qemu.elf`: driver
//! **`virtio-rng` chạy hoàn toàn ở U-mode** trên ảnh sản phẩm riscv64 thật.
//!
//! # Vì sao chương trình này tồn tại
//!
//! `KT-423f` đã xoá mọi driver khỏi kernel nên bằng chứng "entropy hoạt động" **chỉ** có thể do
//! U-mode in ra. Chương trình này là phía **gọi** của crate `vifast-rngsrv` (`KT-423d`): nó map
//! ECAM, bring-up [`Rngsrv`] rồi lấy entropy **thật** từ thiết bị và in **một** dòng evidence
//! `# rng: bytes=… distinct=… chi2=… ok=1` mà runner `v2/test/boot/rng.sh` chấm.
//!
//! `D2-08`: ảnh sản phẩm **không** chứa TAP/harness — chương trình chỉ in evidence; TAP do runner
//! sinh từ dòng đó.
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
//! 2. **Cspace riêng không có `NS_EP`**: rig `proc_rng` chỉ cấp `35..39` (+ DMA frame), **không** copy
//!    ô `28`; `Call(28)` trả `InvalidCapability` **ngay** (`KT-436b`, phần kernel — ngoài phạm vi
//!    user-space của task này).
//! 3. **namesrv không tồn tại trong ảnh này**: ảnh bật feature `product-rng`, **không** bật
//!    `product-fs`/`product-exec` nên `namesrv` (nạp **trễ sau `exec` đầu tiên**, `KT-425`)
//!    không bao giờ lên.
//!
//! Vì vậy chương trình **cố ý không** gọi `ns.register`: thêm một lời gọi luôn hỏng chỉ tạo dòng
//! evidence giả. Đường đúng là `KT-436b` (kernel: cấp `NS_EP` + `Endpoint` dịch vụ) và định
//! nghĩa `spec/protocols/<tên>.vidl` trước — khi đó client `ns` sẽ được thêm vào crate và
//! chương trình này đăng ký **một** lần ngay sau bring-up.
//!
//! # Hợp đồng với kernel ([`crate::proc_rng`], `BootCapLayout` **v3**)
//!
//! | ô | cap |
//! |---:|---|
//! | 35 | `VSpace` của chính rng (`MR0` của `Frame.Map`) |
//! | 36 | `Untyped` **RAM** 2 MiB (nguồn `Retype(Frame, 12)` cho arena DMA) |
//! | 37 | `IrqControl` (không dùng: poll — `D2-275` Q5 #2) |
//! | 38 | `Frame` 2 MiB của ECAM |
//! | 39 | `Untyped` **Device** phủ leaf BAR đầu cửa sổ MMIO PCI (nguồn `Retype(Frame, 21)`) |
//!
//! # `chi2` là phép đo **thật**, không phải hằng
//!
//! Mỗi byte của **tất cả** mẫu đã lấy được đếm vào 256 ô; `chi2` là thống kê χ² của phân bố byte
//! so với đều (`exp = n/256`), in dưới dạng **số nguyên phần trăm** (`chi2=<int>/100`) — không
//! dấu phẩy động trong `no_std`, và ngưỡng của runner đọc đúng một số nguyên.
#![no_std]
#![no_main]
// Không `forbid(unsafe_code)` Ở TỆP CHƯƠNG TRÌNH: `#[no_mangle]` cho `_start` là thuộc tính
// `unsafe` trong edition 2021 (cùng lý do `pci_probe.rs`/`netsrv_qemu.rs`). Logic nằm trong
// `vifast-rngsrv` (`#![forbid(unsafe_code)]`).

extern crate alloc;
extern crate vifast_abi;
extern crate vifast_pcidrv;
extern crate vifast_rngsrv;
extern crate vifast_rt;
extern crate vifast_user_abi;

use core::fmt::{self, Write};

use vifast_pcidrv::cap::BootCaps;
use vifast_pcidrv::invoke::{Invoke, SysInvoke, GET_ADDRESS, MAP, MAP_DEVICE, MAP_READ, MAP_USER, MAP_WRITE};
use vifast_rngsrv::{Placement, Rngsrv, ENTROPY_BYTES, FILL_TIMEOUT_NS};
use vifast_rt::{entry, BumpAlloc};
use vifast_user_abi::mmio::MmioRegion;

/// `#[global_allocator]` — `vifast-rt` (`--cfg rt_alloc`); `unsafe` của `GlobalAlloc` nằm ở shim
/// (`v2/user/runtime/lib.rs`, allowlist `D2-17`), **không** ở tệp này.
#[global_allocator]
static ALLOC: BumpAlloc = BumpAlloc;

/// Ô cap `VSpace` của chính rng (`BootCapLayout.self_vspace`).
const SELF_VSPACE: u16 = 35;
/// Ô cap `Untyped` RAM 2 MiB (`BootCapLayout.ram_untyped`).
const RAM_UNTYPED: u16 = 36;
/// Ô cap `IrqControl` (`BootCapLayout.irq_ctrl`).
const IRQ_CTRL: u16 = 37;
/// Ô cap `Frame` 2 MiB ECAM (`BootCapLayout.pci_ecam`).
const PCI_ECAM: u16 = 38;
/// Ô cap `Untyped` Device leaf BAR (`BootCapLayout.pci_mmio`).
const PCI_MMIO: u16 = 39;

/// Ô nháp `Retype(Frame, 21)` cho BAR, `Retype(Frame, 12)` cho DMA, `Retype(IOSpace)`.
const SLOT_BAR_FRAME: u64 = 40;
const SLOT_DMA_FRAME: u64 = 41;
const SLOT_IOS: u64 = 42;

/// VA (root index 1 của Sv39) **ngoài** mọi segment/stack/IPC buffer của loader.
const ECAM_VA: u64 = 0x5000_0000;
/// VA căn 2 MiB của BAR (một Frame Device 2 MiB).
const BAR_VA: u64 = 0x5020_0000;
/// VA căn 4 KiB của arena DMA (một Frame RAM 4 KiB).
const DMA_VA: u64 = 0x5040_0000;
/// Cờ `Frame.Map` cho ECAM: `R | W | U | DEVICE` (**không** `X`).
const ECAM_FLAGS: u64 = MAP_READ | MAP_WRITE | MAP_USER | MAP_DEVICE;
/// Cỡ ECAM: **2 MiB** = `add_boot_frame(ECAM_BASE, 21)` (`proc_rng.rs`).
const ECAM_BYTES: usize = 2 << 20;

/// Số mẫu entropy lấy trong một lượt chạy — **đủ** để χ² có nghĩa (mỗi ô 256 giá trị byte nhận
/// trung bình `SAMPLES * ENTROPY_BYTES / 256 = 8` mẫu) mà vẫn nhanh (mỗi mẫu một request).
const SAMPLES: usize = 32;
/// Số ô thống kê của χ² (mọi giá trị của một byte).
const BINS: usize = 256;

/// Mã thoát riêng — runner phân biệt được "hỏng ở đâu" mà không phải đoán từ log.
const EXIT_GETADDRESS: u64 = 3;
const EXIT_MAP: u64 = 4;
const EXIT_MMIO: u64 = 5;

/// Đệm một dòng ≤ 160 B và in bằng **một** syscall `DebugPutStr` (khuôn `pci_probe.rs`): khi
/// `MULTITASK == 0` kernel in `# sys:` **sau từng** `put`, nên nhiều mảnh sẽ bị chen giữa.
struct Line {
    buf: [u8; 160],
    len: usize,
}

impl Line {
    fn new() -> Self {
        Self {
            buf: [0; 160],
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

/// In **một** dòng `# rng: …` bằng đúng một `DebugPutStr`.
macro_rules! rng_line {
    ($($arg:expr),* $(,)?) => {{
        let mut line = Line::new();
        let _ = write!(line, "# rng: ");
        let _ = write!(line, $($arg),*);
        let _ = writeln!(line);
        line.flush();
    }};
}
use rng_line;

/// `#[no_mangle]` phải phát từ **macro của crate khác** để tệp này giữ được vòng đời `_start`
/// duy nhất (cùng khuôn `netsrv_qemu.rs`); thân macro là `entry(rt_main)`.
#[no_mangle]
pub extern "C" fn _start() -> ! {
    entry(rt_main)
}

fn rt_main() {
    let caps = BootCaps::new(SELF_VSPACE, RAM_UNTYPED, IRQ_CTRL, PCI_ECAM, PCI_MMIO);
    let mut inv = SysInvoke;

    // (1) `Frame.GetAddress(38)` ⇒ PA **thật** của ECAM (0 hằng PA trong driver).
    let ecam_pa = match inv.invoke(u64::from(PCI_ECAM), GET_ADDRESS, [0; 4]) {
        Ok((_, pa)) => pa,
        Err(code) => {
            rng_line!("bytes=0 distinct=0 chi2=0 ok=0 stage=getaddress code={}", code);
            vifast_user_abi::exit(EXIT_GETADDRESS);
        }
    };
    // (2) Map 2 MiB ECAM vào VSpace của chính rng (`MR0` = ô 35).
    if let Err(code) = inv.invoke(
        u64::from(PCI_ECAM),
        MAP,
        [u64::from(SELF_VSPACE), ECAM_VA, ECAM_FLAGS, 0],
    ) {
        rng_line!(
            "bytes=0 distinct=0 chi2=0 ok=0 stage=map ecam=0x{:x} code={}",
            ecam_pa,
            code
        );
        vifast_user_abi::exit(EXIT_MAP);
    }
    let Ok(region) = MmioRegion::new(ECAM_VA as usize, ECAM_BYTES) else {
        rng_line!("bytes=0 distinct=0 chi2=0 ok=0 stage=mmio ecam=0x{:x}", ecam_pa);
        vifast_user_abi::exit(EXIT_MMIO);
    };

    // (3) Driver đầy đủ: PCI ⇒ BAR ⇒ DMA ⇒ virtqueue ⇒ `Rng::init` (poll, không ngắt).
    let placement = Placement::new(SLOT_BAR_FRAME, SLOT_DMA_FRAME, SLOT_IOS, BAR_VA, DMA_VA);
    let mut rng = match Rngsrv::new(&mut inv, caps, &region, placement) {
        Ok(rng) => rng,
        Err(error) => {
            // Thiếu thiết bị là **đường bình thường** (boot tiếp — cùng hợp đồng `KT-342a`):
            // dòng `# rng: no device` để runner ca âm khẳng định **không** có byte nào.
            rng_line!(
                "no device ecam=0x{:x} reason={} detail={}",
                ecam_pa,
                error.name(),
                error.detail()
            );
            vifast_user_abi::exit(0);
        }
    };

    // (4) Lấy entropy **thật**: `SAMPLES` request 64 B, đếm histogram + χ² trên mọi byte nhận.
    let mut hist = [0u32; BINS];
    let mut bytes = 0u64;
    let mut requests = 0u64;
    let mut failures = 0u64;
    let mut seed = [0u8; ENTROPY_BYTES];
    let mut distinct = 0u16;
    let mut longest_run = 0usize;
    let mut entropy_ok = true;
    while requests < SAMPLES as u64 {
        match rng.fill(&mut seed, FILL_TIMEOUT_NS) {
            Ok(n) => {
                requests += 1;
                bytes += n as u64;
                for byte in &seed[..n] {
                    hist[*byte as usize] += 1;
                }
            }
            Err(_) => failures += 1,
        }
        if failures > 0 {
            break;
        }
    }
    // Số giá trị byte **khác nhau** + run dài nhất của mẫu **cuối** — đọc từ thiết bị, không hằng.
    let report = rng.stats();
    distinct = report.distinct;
    longest_run = report.longest_run;
    entropy_ok = report.entropy_ok;
    let evidence = rng.evidence();
    // χ² (đơn vị 1/100): `sum((obs-exp)^2/exp)` với `exp = bytes/256`.
    let chi2_100 = chi_square(&hist, bytes);
    let ok = u8::from(
        entropy_ok
            && failures == 0
            && bytes == (SAMPLES * ENTROPY_BYTES) as u64
            && distinct >= 16
            && evidence.mmio_faults == 0
            && evidence.dma_faults == 0
            && evidence.status == 0x0f,
    );
    rng_line!(
        "bytes={} distinct={} chi2={} ok={}",
        bytes,
        distinct,
        Fixed2(chi2_100),
        ok
    );
    rng_line!(
        "device=0x{:04x} queue={} status=0x{:02x} qenable={} requests={} run={} ioas={} bar_pa=0x{:x} arena_pa=0x{:x} mmio_faults={} dma_faults={} clock_fb={}",
        evidence.device_id,
        evidence.queue_size,
        evidence.status,
        evidence.queue_enable,
        evidence.requests,
        longest_run,
        match evidence.ioas {
            Some(domain) => domain as i64,
            None => -1,
        },
        evidence.bar_pa,
        evidence.arena_pa,
        evidence.mmio_faults,
        evidence.dma_faults,
        evidence.clock_fallbacks
    );
    vifast_user_abi::exit(0);
}

/// χ² của histogram so với phân bố đều, **nhân 100** (số nguyên, không dấu phẩy động).
fn chi_square(hist: &[u32; BINS], total: u64) -> u64 {
    if total < BINS as u64 {
        // Quá ít mẫu để `exp >= 1`: trả 0 và để `ok=0` (do `bytes` không đủ) quyết định.
        return 0;
    }
    let expected = total / BINS as u64;
    let mut sum = 0u64;
    for count in hist {
        let obs = u64::from(*count);
        let delta = obs.abs_diff(expected);
        sum = sum.saturating_add(delta.saturating_mul(delta) * 100 / expected);
    }
    sum
}

/// In `chi2` dưới dạng `int/100` không dùng dấu phẩy động (`no_std`, không `core::fmt::float`).
struct Fixed2(u64);

impl fmt::Display for Fixed2 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{:02}", self.0 / 100, self.0 % 100)
    }
}
