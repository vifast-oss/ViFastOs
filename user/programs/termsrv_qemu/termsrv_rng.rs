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
//! * **Vắng thiết bị** (`RngsrvError::NotFound`) ⇒ in `# rng: nodev`, trả `None` — **không**
//!   fallback yếu; auth (KT-865) phải từ chối mint token khi `None` (fail-closed).
//! * **Có thiết bị**: lấy 32 × 64 B, in `# rng: bytes=… dist=… ok=…`; `ok=1` chỉ khi
//!   `entropy_ok` + `distinct ≥ 16` + đủ 2048 B + DRIVER_OK (`queue_enable == 1`, `status ==
//!   0x0f`, 0 lỗi MMIO/DMA). Chỉ trả `Some` khi `ok=1`.
//! * **Làm mỏng sau merge KT-858 + KT-866**: `termsrv_desktop.elf` chỉ còn **1 trang** dự phòng
//!   dưới trần `MAX_INIT_PAGES = 96`; RNG chỉ được thêm **1 trang** (rodata 15 → 16) nên bỏ
//!   χ²/histogram, dòng `device=…` và dùng `match` biến thể `RngsrvError` thay `name()` (không
//!   kéo bảng tên lỗi). ELF 88 trang: 54 text + 15 rodata + 19 data, +7 stack +1 IPC = 96/96.
//!   χ² vẫn được đo bởi `test/boot/rng.sh` của `product-rng`; KT-865 kiểm token thật.
//!
//! Lỗi bất kỳ khác (cap thiếu, BAR lạ, timeout, entropy yếu) ⇒ `None` im lặng (fail-closed).

use alloc::boxed::Box;
use core::fmt::Write;

use vifast_pcidrv::cap::BootCaps;
use vifast_pcidrv::ecam::ECAM_BYTES;
use vifast_pcidrv::invoke::SysInvoke;
use vifast_rngsrv::{Placement, Rngsrv, RngsrvError, ENTROPY_BYTES, FILL_TIMEOUT_NS};
use vifast_user_abi::mmio::MmioRegion;
use vifast_user_abi::put;

use crate::{Line, D_ECAM_VA, D_IRQ_CTRL, D_PCI_ECAM, D_RAM_UNTYPED, SELF_VSPACE};

/// **`KT-882`** (`DM-19`, v0.1-28) — ô cspace của `termsrv_desktop` cho RNG (rig
/// `proc_termsrv::build`): `Untyped` Device `48` (`BootCaps.pci_mmio`), ô nháp `Retype(Frame)`
/// BAR `54`, DMA `55`, `IOSpace` `56`.
/// **`KT-870`** — dời khỏi `49/50/51`: `app-rig` (`proc_app::attach_bridge`) copy cap bridge
/// app vào đúng ba ô `49/50/51` của cnode `termsrv`, nên RNG dùng `49/50/51` sẽ đụng bridge
/// (Rngsrv::new hỏng ⇒ `# [UIGW] audit-head-absent err=no-rng`). `54..56` trống trong bố cục
/// (dùng 9,10,13..16,20,28..41,43..51) và dưới trần cnode 64. VA của BAR/DMA nằm sau
/// `D_TABLET_DMA_VA` (0x50A0_0000).
const D_RNG_DEV: u16 = 48;
const D_RNG_BAR_SLOT: u64 = 54;
const D_RNG_DMA_SLOT: u64 = 55;
const D_RNG_IOS_SLOT: u64 = 56;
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
/// * **Vắng thiết bị** (`RngsrvError::NotFound`) ⇒ in `# rng: no device`, trả `None` — **không**
///   fallback yếu; auth (KT-865) phải từ chối mint token khi `None`.
/// * **Có thiết bị**: lấy 32 × 64 B, in `# rng: bytes=… distinct=… ok=…`; `ok=1` chỉ khi
///   `entropy_ok` + `distinct>=16` + đủ 2048 B + DRIVER_OK (status 0x0f) + queue bật + 0 lỗi
///   MMIO/DMA. Chỉ trả `Some` khi `ok=1`.
/// * Lỗi bất kỳ (cap thiếu, BAR lạ, timeout, entropy yếu) ⇒ `None` **im lặng** (fail-closed).
///
/// Sau merge KT-858 (`termsrv_desktop.elf` 86 trang, trần `MAX_INIT_PAGES = 96` ⇒ chỉ còn 2
/// trang cho RNG) module được **làm mỏng**: bỏ χ²/histogram và các trường evidence phụ để ELF
/// trở lại ≤ 88 trang (88 + 7 stack + 1 IPC = 96/96). χ² vẫn được đo bởi `test/boot/rng.sh`
/// của `product-rng`; KT-865 kiểm token thật (độ dài/không trùng) trên desktop.
pub(crate) fn init(inv: &mut SysInvoke) -> Option<Box<Rngsrv>> {
    let caps = BootCaps::new(
        SELF_VSPACE as u16,
        D_RAM_UNTYPED,
        D_IRQ_CTRL,
        D_PCI_ECAM,
        D_RNG_DEV,
    );
    let ecam = MmioRegion::new(D_ECAM_VA as usize, ECAM_BYTES).ok()?;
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
            if error == RngsrvError::NotFound {
                put(b"# rng: nodev\n");
            }
            return None;
        }
    };
    let mut bytes = 0u64;
    let mut failures = 0u64;
    let mut seed = [0u8; ENTROPY_BYTES];
    for _ in 0..RNG_SAMPLES {
        match rng.fill(&mut seed, FILL_TIMEOUT_NS) {
            Ok(n) => bytes += n as u64,
            Err(_) => {
                failures += 1;
                break;
            }
        }
    }
    let report = rng.stats();
    let evidence = rng.evidence();
    let ok = u8::from(
        report.entropy_ok
            && failures == 0
            && bytes == (RNG_SAMPLES * ENTROPY_BYTES) as u64
            && report.distinct >= 16
            && evidence.queue_enable == 1
            && evidence.mmio_faults == 0
            && evidence.dma_faults == 0
            && evidence.status == 0x0f,
    );
    rng_line!("bytes={} dist={} ok={}", bytes, report.distinct, ok);
    if ok != 1 {
        // Fail-closed: nguồn entropy chưa đạt cổng chất lượng/health ⇒ không giao cho auth.
        return None;
    }
    Some(Box::new(rng))
}
