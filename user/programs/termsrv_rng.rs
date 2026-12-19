// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-882`** (`DM-19`, v0.1-28) — dịch vụ RNG trong tiến trình tin cậy `termsrv_desktop`.
//!
//! Tách khỏi `termsrv_qemu.rs` để root merge dễ (KT-858 sửa vòng poll/idle trong
//! `termsrv_qemu.rs`): `termsrv_qemu.rs` chỉ còn `mod termsrv_rng;`, field
//! `Desktop.rng: Option<Box<Rngsrv>>` và một lời gọi `termsrv_rng::init(&mut inv)` sau
//! `gdev::probe`. Module này **không** chạm vòng poll/renderer.
//!
//! `virtio-rng` qua `vifast-rngsrv` (U-mode, `forbid(unsafe_code)`), cấp cap bởi rig
//! `proc_termsrv::build` (`Untyped` Device ô 48 = `pci_mmio`, BAR đã gán ở S-mode leaf 5; DMA
//! `Retype(Frame, 12)` từ `Untyped` RAM ô 36 = arena GPU 2 MiB; ECAM đã map bởi `gdev::probe`).
//!
//! * **Vắng thiết bị** (`RngsrvError::NotFound`) ⇒ in `# rng: no device reason=NotFound …`,
//!   trả `None` — **không** fallback yếu; auth (KT-865) phải từ chối mint token khi `None`.
//! * **Có thiết bị**: lấy 32 × 64 B, in evidence `# rng: bytes=… ok=1` + `device=… status=0x0f …`
//!   (cùng định dạng/ngưỡng `rng.sh`); chỉ trả `Some` khi mọi điều kiện entropy/health đạt.
//!
//! Lỗi bất kỳ (cap thiếu, BAR lạ, timeout, entropy yếu) ⇒ `None` + dòng có tên (fail-closed).

use alloc::boxed::Box;
use core::fmt::{self, Write};

use vifast_pcidrv::cap::BootCaps;
use vifast_pcidrv::ecam::ECAM_BYTES;
use vifast_pcidrv::invoke::SysInvoke;
use vifast_rngsrv::{Placement, Rngsrv, ENTROPY_BYTES, FILL_TIMEOUT_NS};
use vifast_user_abi::mmio::MmioRegion;

use crate::{Line, D_ECAM_VA, D_IRQ_CTRL, D_PCI_ECAM, D_RAM_UNTYPED, SELF_VSPACE};

/// **`KT-882`** (`DM-19`, v0.1-28) — ô cspace của `termsrv_desktop` cho RNG (rig
/// `proc_termsrv::build`): `Untyped` Device `48` (`BootCaps.pci_mmio`), ô nháp `Retype(Frame)`
/// BAR `49`, DMA `50`, `IOSpace` `51` — đều **trống** trong bố cục hiện có (dùng 9,10,13..16,
/// 20,28..32,35..41,43..47). VA của BAR/DMA nằm sau `D_TABLET_DMA_VA` (0x50A0_0000).
const D_RNG_DEV: u16 = 48;
const D_RNG_BAR_SLOT: u64 = 49;
const D_RNG_DMA_SLOT: u64 = 50;
const D_RNG_IOS_SLOT: u64 = 51;
const D_RNG_BAR_VA: u64 = 0x50C0_0000;
const D_RNG_DMA_VA: u64 = 0x50E0_0000;
/// Số mẫu entropy một request 64 B lúc khởi động — **cùng** cổng χ² của `rng_qemu`/`rng.sh`
/// (32 × 64 B = 2048 B, exp = 8/ô). Một lần duy nhất lúc bring-up, không tốn đường nóng.
const RNG_SAMPLES: usize = 32;

/// **`KT-882`** (`DM-19`) — evidence RNG do chính U-mode đo (`# rng: …`, 1 dòng ≤ 224 B,
/// 0 alloc): cùng neo `rng.sh` (`bytes=… ok=1` / `device=… status=0x0f …`).
macro_rules! rng_line {
    ($($arg:expr),* $(,)?) => {{
        let mut line = Line::new();
        let _ = write!(line, "# rng: ");
        let _ = write!(line, $($arg),*);
        let _ = writeln!(line);
        line.flush();
    }};
}

/// **`KT-882`** (`DM-19`, v0.1-28) — **dịch vụ RNG trong tiến trình tin cậy** `termsrv_desktop`:
/// `virtio-rng` qua `vifast-rngsrv` (U-mode, `forbid(unsafe_code)`), cấp cap bởi rig
/// `proc_termsrv::build` (`Untyped` Device ô 48 = `pci_mmio`, BAR đã gán ở S-mode leaf 5; DMA
/// `Retype(Frame, 12)` từ `Untyped` RAM ô 36 = arena GPU 2 MiB; ECAM đã map bởi `gdev::probe`).
///
/// * **Vắng thiết bị** (`RngsrvError::NotFound`) ⇒ in `# rng: no device reason=NotFound …`,
///   trả `None` — **không** fallback yếu; auth (KT-865) phải từ chối mint token khi `None`.
/// * **Có thiết bị**: lấy 32 × 64 B, in evidence `# rng: bytes=… ok=1` + `device=… status=0x0f …`
///   (cùng định dạng/ngưỡng `rng.sh`); chỉ trả `Some` khi mọi điều kiện entropy/health đạt.
///
/// Lỗi bất kỳ (cap thiếu, BAR lạ, timeout, entropy yếu) ⇒ `None` + dòng có tên (fail-closed).
pub(crate) fn init(inv: &mut SysInvoke) -> Option<Box<Rngsrv>> {
    let caps = BootCaps::new(
        SELF_VSPACE as u16,
        D_RAM_UNTYPED,
        D_IRQ_CTRL,
        D_PCI_ECAM,
        D_RNG_DEV,
    );
    // ECAM 2 MiB đã được `gdev::probe` map tại `D_ECAM_VA` (Desktop::init gọi hàm này **sau**
    // probe). Không map lại: chỉ dựng cửa sổ biên trên mapping đã có (nếu mapping thiếu, lỗi
    // sẽ hiện ở lời gọi `Rngsrv::new`/ECAM và trả `None` — fail-closed, không đoán).
    let Ok(ecam) = MmioRegion::new(D_ECAM_VA as usize, ECAM_BYTES) else {
        rng_line!("ready=0 stage=ecam_region");
        return None;
    };
    let placement = Placement::new(
        D_RNG_BAR_SLOT,
        D_RNG_DMA_SLOT,
        D_RNG_IOS_SLOT,
        D_RNG_BAR_VA,
        D_RNG_DMA_VA,
    );
    let mut rng = match Rngsrv::new(inv, caps, &ecam, placement) {
        Ok(rng) => rng,
        Err(error) => {
            if error.name() == "NotFound" {
                rng_line!(
                    "no device reason={} detail={}",
                    error.name(),
                    error.detail()
                );
            } else {
                rng_line!(
                    "ready=0 stage=open reason={} detail={}",
                    error.name(),
                    error.detail()
                );
            }
            return None;
        }
    };
    // 32 mẫu × 64 B (2048 B): histogram 256 ô trên **heap** (1 KiB, giải phóng khi hàm kết
    // thúc) để không thêm 1 KiB vào stack 7 trang của tiến trình; seed 64 B ở stack.
    let mut hist = alloc::vec![0u32; 256].into_boxed_slice();
    let mut bytes = 0u64;
    let mut failures = 0u64;
    let mut seed = [0u8; ENTROPY_BYTES];
    for _ in 0..RNG_SAMPLES {
        match rng.fill(&mut seed, FILL_TIMEOUT_NS) {
            Ok(n) => {
                bytes += n as u64;
                for byte in &seed[..n] {
                    hist[*byte as usize] += 1;
                }
            }
            Err(_) => {
                failures += 1;
                break;
            }
        }
    }
    let report = rng.stats();
    let evidence = rng.evidence();
    let chi2_100 = chi_square(&hist, bytes);
    let ok = u8::from(
        report.entropy_ok
            && failures == 0
            && bytes == (RNG_SAMPLES * ENTROPY_BYTES) as u64
            && report.distinct >= 16
            && evidence.mmio_faults == 0
            && evidence.dma_faults == 0
            && evidence.status == 0x0f,
    );
    rng_line!(
        "bytes={} distinct={} chi2={} ok={}",
        bytes,
        report.distinct,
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
        evidence.longest_run,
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
    if ok != 1 {
        // Fail-closed: nguồn entropy chưa đạt cổng chất lượng/health ⇒ không giao cho auth.
        return None;
    }
    Some(Box::new(rng))
}

/// χ² của histogram so với phân đều, **nhân 100** (số nguyên, không dấu phẩy động) — cùng
/// công thức `rng_qemu`/`rng.sh` (2048 B, 256 ô, exp = 8).
fn chi_square(hist: &[u32], total: u64) -> u64 {
    if total < hist.len() as u64 {
        return 0;
    }
    let expected = total / hist.len() as u64;
    let mut sum = 0u64;
    for count in hist {
        let obs = u64::from(*count);
        let delta = obs.abs_diff(expected);
        sum = sum.saturating_add(delta.saturating_mul(delta) * 100 / expected);
    }
    sum
}

/// In `chi2` dưới dạng `int/100` không dùng dấu phẩy động (`no_std`).
struct Fixed2(u64);

impl fmt::Display for Fixed2 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{:02}", self.0 / 100, self.0 % 100)
    }
}
