// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-423d`** (`D2-274` R1/R2, `D2-275` Q5) — driver **`virtio-rng` chạy ở U-mode** cho
//! ViFastOs W9: crate `no_std` + `#![forbid(unsafe_code)]`, **0 dòng** trong `v2/kernel/`.
//!
//! # Vì sao có crate này (và vì sao nó **không** ở kernel)
//!
//! `KT-423f` sẽ nối `rngsrv` vào ảnh QEMU và **xoá** `virtio-rng` khỏi kernel; điều đó chỉ trung
//! thực nếu driver **đã** chạy được ở U-mode với **cùng** logic giao thức. Crate này vì thế
//! **không** viết lại virtqueue/feature/ring:
//!
//! | Lớp | Crate | Vai |
//! |---|---|---|
//! | logic virtio **thuần** (`rng`, `rngdev`, `queue`, `pci`, `pcibus`, `dma::DmaArena`) | `vifast-virtio` (`v2/lib/`, dep U-mode từ `KT-404`) | **tái dùng 100 %** — một nguồn với kernel (`D2-110A`) |
//! | adapter 2 trait + mô hình thiết bị giả | `vifast-virtio-u` (`KT-420g`) | `BarWindow` (MMIO), `DmaArena` (DMA), `open`, `fake` |
//! | PCI U-mode (ECAM/BAR/claim/`IOSpace`) | `vifast-pcidrv` (`KT-420e`) | tìm BDF, `claim`, `attach` |
//! | **chính sách driver rng** | **crate này** | tìm thiết bị, cấp DMA, giữ trần poll, ánh xạ lỗi, evidence |
//! | **giao thức endpoint nội bộ** | [`wire`] | mã hoá/giải mã `read` 32–64 B + `ns.vidl` đăng ký tên `rng` |
//!
//! # Ranh giới an toàn
//!
//! * `#![forbid(unsafe_code)]` — compiler **từ chối** mọi `unsafe` (kể cả trong macro).
//! * Crate **không** có API nhận `va`/`pa` thô: cửa sổ MMIO chỉ dựng từ `pcidrv::claim`
//!   ([`dev::bar_region`]), token DMA chỉ mint qua [`vifast_user_abi::dma::DmaRegion::map_from_cap`]
//!   ([`dev::own_token`]) — **cả** VA lẫn PA do kernel trả (`D2-275` §3 Q4).
//! * Sai địa chỉ **không** panic và **không** im lặng: `BarWindow::faults`/`DmaArena::faults` được
//!   cộng dồn vào [`dev::Rngsrv::mmio_faults`]/[`dev::Rngsrv::dma_faults`] (evidence `=0`).
//! * `check-user-raw-bypass.py` (R5) quét `v2/user/rngsrv/**/*.rs` — cấm `unsafe`/`peek_u64`/
//!   `poke_u64`/`atomic_load_*`/`atomic_store_*`/`*_volatile` (đường vòng **an toàn** của shim).
//!
//! # Hợp đồng phần cứng (chốt ở `D2-275` Q5)
//!
//! * **`IOVA = PA`** — ảnh sản phẩm `rv` **không** có IOMMU: `IOSpace.Attach` trả
//!   `NotSupported (18)`, driver coi đó là **đường bình thường** ([`dev::accept_attach`]).
//! * **Poll `used->idx`**, **không** `IrqHandler`/`GetMsi` — mọi vòng poll có trần
//!   ([`dev::FILL_TIMEOUT_NS`], đồng hồ [`dev::SysClock`] = syscall `ClockRead` 11, không mở ABI).
//! * **BAR 2 MiB**: `pci_mmio` là `Untyped` **Device** cấp theo watermark 2 MiB
//!   (`pcidrv::claim(..., SIZE_BITS_2M)`); cửa sổ BAR được **cắt ra** từ Frame đó
//!   ([`dev::bar_region`]) — không đọc ngoài vùng đã map.
//! * **BDF không hardcode**: quét ECAM theo `(0x1af4, 0x1005 | 0x1044)` + class `00:ff:00`.
//! * **Entropy 32–64 B một request**: `rngdev` kiểm độ dài `[16, 256]`; driver chốt
//!   [`dev::ENTROPY_BYTES`] = 64 (đủ mẫu cho cổng chất lượng `entropy_ok`) và [`dev::ENTROPY32_BYTES`].
//!
//! # Dùng
//!
//! ```text
//! let caps = BootCaps::new(SELF_VSPACE, RAM_UNTYPED, IRQ_CTRL, PCI_ECAM, PCI_MMIO);
//! let ecam = MmioRegion::new(ECAM_VA, ECAM_BYTES)?;      // caller map 2 MiB ECAM (khuôn pci_probe)
//! let place = Placement::new(SLOT_BAR, SLOT_DMA, SLOT_IOS, BAR_VA, DMA_VA);
//! let mut inv = SysInvoke;
//! let mut rng = Rngsrv::new(&mut inv, caps, &ecam, place)?;
//! let mut seed = [0u8; 64];
//! rng.fill(&mut seed, FILL_TIMEOUT_NS)?;                  // entropy đã qua cổng chất lượng
//! let evidence = rng.evidence();                          // # rng: device=0x1005 entropy_ok=1
//! ```
//!
//! Việc nối ảnh QEMU thật + phục vụ endpoint (`wire::serve_read` qua `Recv`/`Send`) thuộc
//! `KT-423f` (Lead) — **không** thuộc task này.
#![no_std]
#![forbid(unsafe_code)]

#[cfg(test)]
extern crate std;

pub mod dev;
pub mod wire;

pub use dev::{
    accept_attach, bar_region, fill, find_rng, init, own_token, read_window, retype_frame,
    Placement, RngWindow, Rngsrv, RngsrvError, RngsrvEvidence, SysClock, ARENA_BYTES,
    ENTROPY32_BYTES, ENTROPY_BYTES, FILL_TIMEOUT_NS, MAX_BAR_BYTES, RNG_CLASS,
};
pub use wire::{
    decode_reply, decode_request, encode_error, encode_reply, encode_request, ns_register,
    serve_read, Reply, MAX_BYTES, METHOD_READ, MIN_BYTES, STATUS_OK, SVC_NAME, SVC_NAME_LEN,
};

/// `_start` của ELF `elf-probe` — định nghĩa ở **crate khác** (`vifast-rt`) để bin vẫn giữ
/// `#![forbid(unsafe_code)]` (cùng khuôn `KT-421`/`KT-422`; `#[no_mangle]` là thuộc tính unsafe
/// từ Rust 1.82 nhưng span của macro không thuộc bin).
#[macro_export]
macro_rules! elf_entry {
    ($main:path) => {
        #[no_mangle]
        pub extern "C" fn _start() -> ! {
            $main()
        }
    };
}
