// SPDX-License-Identifier: MIT OR Apache-2.0
//! `vifast-ui-proto` — protocol Semantic UI v1 cho Headless UI Gateway.
//!
//! Tầng 4–5 (user-space), **không** thuộc `spec/abi.toml`: kernel không biết protocol này.
//! `no_std + alloc`, `forbid(unsafe_code)`, 0 phụ thuộc ngoài. Dùng chung cho:
//! gateway trong ViFastOs (`user/uigw`, G1), gateway hosted trên host (`tools/vifast-uigw`), agent
//! client và harness e2e. Decoder JS của web client giữ khớp bằng vector vàng `golden/v1.txt`.
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

pub mod appbr;
pub mod codec;
pub mod frame;
pub mod input;
pub mod msg;

pub use codec::DecodeError;
pub use input::*;
pub use msg::*;
