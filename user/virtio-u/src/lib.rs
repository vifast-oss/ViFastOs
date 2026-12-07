// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-420g`** (`D2-275` §3) — hạ tầng virtio **U-mode** dùng chung cho 3 driver W9.
//!
//! # Vì sao có crate này
//!
//! `vifast-virtio` đã là crate **thuần** (`#![no_std]`, `#![forbid(unsafe_code)]`, 0 dependency)
//! chứa **toàn bộ** logic giao thức virtio: `queue` (split virtqueue trên `&mut [u8]`),
//! `netdev`/`blkdev`/`gpudev` (init + request/response), `pcibus` (`PciReport`, `discover`),
//! `blkdev::Transport::from_report`, `dma::DmaArena`. Driver U-mode chỉ còn **adapter 2 trait**
//! ([`vifast_virtio::mmio::MmioBus`] + [`vifast_virtio::dma::DmaPool`]) — đó là toàn bộ nội dung
//! crate này. **Không** copy `queue`/`pci`/`pcibus`/`ring`: ba bản sao là ba chỗ để lệch
//! (`D2-110A`).
//!
//! | Tệp | Nội dung | LOC (kèm ca test) |
//! |---|---|---|
//! | [`bus`] | [`bus::BarWindow`] — `MmioBus` trên [`vifast_user_abi::mmio::MmioRegion`], fail-closed **có đếm** `mmio_faults` | ~360 |
//! | [`pool`] | [`pool::DmaArena`] — `DmaPool` trên [`vifast_user_abi::dma::DmaBuf`] (token), tái dùng `vifast_virtio::dma::DmaArena` | ~300 |
//! | [`open::open`] | [`open::open`] — `PciReport` + cửa sổ BAR + token DMA ⇒ `(Transport, BarWindow, DmaArena)` | ~313 |
//! | [`fake`] | `#[cfg(feature = "fake")]` mô hình thiết bị virtio-pci + hook net/blk/gpu cho host test | ~1.450 |
//!
//! # Ranh giới an toàn (`D2-101`, `D2-269`, `D2-275`)
//!
//! * Cả crate `#![forbid(unsafe_code)]`: mọi truy cập bộ nhớ thô đi qua hai cửa **đã kiểm** của
//!   shim — [`vifast_user_abi::mmio::MmioRegion`] (biên + căn lề) và [`vifast_user_abi::dma::DmaBuf`] (token
//!   + volatile). Crate này **không** nhận `va` thô từ driver ở bất kỳ API nào.
//! * Token DMA chỉ mint được từ [`vifast_user_abi::dma::DmaRegion::map_from_cap`] (`KT-420g`) —
//!   `Frame.Map` + `Frame.GetAddress` do **kernel** trả lời; VA/PA không do driver khai.
//! * Sai địa chỉ MMIO **không** panic và **không** im lặng: [`bus::BarWindow::faults`] đếm, driver
//!   in `mmio_faults=…` vào evidence (cùng khuôn `KT-420d`).
//!
//! # Cờ biên dịch
//!
//! Crate **bắt buộc** `--cfg rt_alloc` (module `mmio`/`dma` của shim chỉ biên dịch khi
//! `any(test, rt_alloc)` — cùng cờ ảnh U-mode truyền qua `RUSTFLAGS`). Thiếu cờ ⇒
//! `compile_error!` (fail-closed ở thời điểm biên dịch), **không** để crate rỗng lặng lẽ:
//!
//! ```text
//! RUSTFLAGS="--cfg rt_alloc" cargo check --manifest-path v2/user/Cargo.toml -p vifast-virtio-u
//! RUSTFLAGS="--cfg rt_alloc" cargo test  --manifest-path v2/user/Cargo.toml -p vifast-virtio-u --features fake
//! ```
//!
//! `--features fake` **chỉ** dùng cho host test (mô hình cần `alloc`); ảnh sản phẩm không bật.
//! **`Cargo.lock`/`v2/user/Cargo.toml` của Lead**: crate này không mở member/dependency mới.
#![no_std]
#![forbid(unsafe_code)]

#[cfg(test)]
extern crate std;

// `fake` chỉ tồn tại ở build test host: mô hình thiết bị cần `Vec` (RAM giả, đĩa giả, frame RX).
#[cfg(feature = "fake")]
extern crate alloc;

#[cfg(not(rt_alloc))]
compile_error!(
    "vifast-virtio-u cần `--cfg rt_alloc` (module `mmio`/`dma` của `vifast-urt` chỉ biên dịch khi \
     `any(test, rt_alloc)`); thiếu cờ ⇒ bus/pool không có `MmioRegion`/`DmaBuf` để bọc"
);

#[cfg(rt_alloc)]
pub mod bus;
#[cfg(feature = "fake")]
pub mod fake;
#[cfg(rt_alloc)]
pub mod open;
#[cfg(rt_alloc)]
pub mod pool;

#[cfg(rt_alloc)]
pub use bus::BarWindow;
#[cfg(rt_alloc)]
pub use open::{open, OpenError};
#[cfg(rt_alloc)]
pub use pool::DmaArena;

/// **`KT-420g`** — cỡ `virtio_net_hdr` bản modern (12 B) mà `netdev` dùng: tái xuất để host test
/// của driver W9 không chép số (`D2-11`).
pub use vifast_virtio::net::HDR_MODERN_BYTES;
