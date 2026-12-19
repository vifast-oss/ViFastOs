// SPDX-License-Identifier: MIT OR Apache-2.0
//! `vifast-gateway-hosted` (`KT-881`, `ADR-877-04`) — **workspace host-only** cho dev/test:
//! `DemoWorkspace` (app mẫu + fixture) và `LiveGuestWorkspace` (workspace host đọc console guest).
//!
//! Vì sao tách khỏi `vifast-gateway-core`: `termsrv_desktop.elf` (`product-desktop`) link
//! `vifast-gateway-core`; trước KT-881 `demo`/`live` nằm thẳng trong `lib.rs` của lõi nên mọi ảnh
//! guest đều mang theo giàn giáo host. Crate này **không** nằm trong bao đóng guest — `D2-393`
//! duyệt cổng `tools/check-product-path.py` chặn `vifast-gateway-hosted` quay lại nguồn sản phẩm.
//!
//! Chỉ dùng bởi `tools/vifast-uigw` (dev/legacy), test host và bằng chứng QEMU; **không** dùng cho
//! đường sản phẩm guest-direct (`user/uigw`).

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

pub mod demo;
pub mod live;

pub use demo::{CommandSink, DemoWorkspace, SHELL_MAX_LINE_BYTES};
pub use live::LiveGuestWorkspace;
