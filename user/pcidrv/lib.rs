// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-420e`** (`D2-274` §2 Q3, `D2-273` mục 2) — `vifast-pcidrv`: PCI trong **U-mode**.
//!
//! # Vì sao có crate này
//!
//! W9 cần driver PCI **userland** (0 dòng kernel): `nvmesrv`/`netsrv`/`blksrv` quét ECAM, đo BAR,
//! `claim` Frame rồi `Frame.Map(device, RW, U)` vào **VSpace của chính nó** — không đụng bảng PA
//! của nền tảng. `KT-419e` đã chứng minh chuỗi `Device Untyped → Retype → Map → LSR` chạy thật
//! trên QEMU; crate này gom phần **PCI** của chuỗi đó thành **một** API dùng lại được.
//!
//! # Hợp đồng cap boot (`BootCapLayout` **v3**, `boot_abi = 3`)
//!
//! Driver **không** hardcode PA/ô cap của nền tảng: nó nhận [`BootCaps`] = 5 ô `35..39` của
//! `spec/abi.toml [boot_caps.self]` (`self_vspace`/`ram_untyped`/`irq_ctrl`/`pci_ecam`/`pci_mmio`).
//! Ô nào = `0xFFFF` (`BOOT_CAP_NONE`) ⇒ **không có** cap đó ⇒ API trả
//! [`DriverError::NotSupported`] **trước** mọi lần chạm phần cứng (fail-closed — không đoán, không
//! `Ok` giả; `D2-53` Q11).
//!
//! # Tái dùng, không chép lại
//!
//! * Quy tắc **mask → cỡ BAR**, `header`/`command`/`cap list`: [`vifast_virtio::pci`]
//!   (`probe_bar`/`bar_probe`/`PciCfg`) — **một** nguồn với kernel (`D2-110A`).
//! * Vòng quét + kiểu `ScanRange`: [`vifast_virtio::pcibus`]. **Không** dùng
//!   `pcibus::discover`/`probe_assigned`: chúng đòi `VirtioKind` + 4 capability virtio (driver
//!   NVMe không có) — ở đây quét theo `(vendor,device)` **hoặc** `(class,subclass,prog_if)`.
//! * Mã lỗi ABI: [`vifast_abi::ERRORS`] (**sinh từ** `spec/abi.toml`, không chép số tay — `D2-11`).
//!
//! # 0 `unsafe`
//!
//! Tệp này và mọi mô-đun con `#![forbid(unsafe_code)]`; mọi đọc/ghi MMIO đi qua
//! [`vifast_user_abi::MmioRegion`] (`KT-420d`: biên + căn lề kiểm **trước** mỗi lần chạm, backend
//! volatile là `pub(crate)` của shim). Mọi invocation đi qua trait [`Invoke`] (impl thật
//! [`SysInvoke`] gọi `vifast_user_abi::call` §`D2-97`: `label` = method).
//!
//! # Bằng chứng trên host (6 ca, `cargo test -p vifast-pcidrv`)
//!
//! Phần **logic** (quét ids/class, BAR 64-bit, `claim` 3 bước, chiếu lỗi) kiểm được **không** cần
//! QEMU nhờ hai trait [`vifast_virtio::pcibus::PciBus`]/[`Invoke`]: ca dương dùng bus giả + RAM
//! giả, ca âm dùng `Invoke` giả trả mã lỗi. Bằng chứng **phần cứng** là ảnh sản phẩm riscv64 của
//! `KT-420e` (`pci_probe.elf`: `# pci: found=… bdf=… vendor=… class=… bar0=… ioas=`).
#![no_std]
#![forbid(unsafe_code)]
#![allow(clippy::too_many_arguments)]

#[cfg(test)]
extern crate std;

pub mod bar;
pub mod cap;
pub mod claim;
/// Adapter `Ecam` trên [`vifast_user_abi::MmioRegion`] — chỉ biên dịch khi bật feature `mmio`
/// (đi kèm `--cfg rt_alloc`, xem `Cargo.toml`). Mọi phần **thuần** (scan/BAR/claim/cap/invoke)
/// không phụ thuộc feature nên test host chạy được không cần phần cứng.
#[cfg(feature = "mmio")]
pub mod ecam;
pub mod error;
pub mod invoke;
pub mod scan;

pub use bar::{bar_of, bar_of_any};
pub use cap::BootCaps;
pub use claim::{attach, claim, line, Claimed};
#[cfg(feature = "mmio")]
pub use ecam::{Ecam, EcamCfg};
pub use error::DriverError;
pub use invoke::{Invoke, SysInvoke};
pub use scan::{find, Bdf, Match, SCAN};

/// `BOOT_CAP_NONE` — sentinel "vắng" của một ô cap boot (`spec/abi.toml [boot_caps].none_cspace`).
/// **Không** phải `0` (`0` = `CS_SELF`, một ô cap thật).
pub const BOOT_CAP_NONE: u16 = 0xFFFF;
