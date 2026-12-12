// SPDX-License-Identifier: MIT OR Apache-2.0
//! KT-414b — cờ **đột biến/tiêm lỗi lúc build** cho ca âm của boot stub UEFI aarch64.
//!
//! Hai biến môi trường (chỉ dùng trong `run.sh --all-cases`, KHÔNG dùng ở ảnh sản phẩm):
//!
//! - `VIFAST_UEFI_FAULT=<tên>`: làm hỏng bảng nhớ ngay sau `GetMemoryMap` (trước khi kiểm) để
//!   chứng minh đường fail-closed **có tên** thật sự chạy. Danh sách đóng, sai tên ⇒ build đỏ
//!   (không âm thầm bỏ qua).
//! - `VIFAST_UEFI_NAIVE=1`: **tái hiện hành vi trước khi vá** — bỏ bước kiểm bảng nhớ rồi vẫn
//!   `ExitBootServices`. `run.sh --all-cases` dùng nó để chứng minh ca âm **đỏ trên bản chưa vá**
//!   (nếu ca âm vẫn xanh trên bản naive thì phép kiểm là giả).
//!
//! Danh sách lỗi **dùng chung** với `v2/boot/uefi-x86_64/build.rs` (cùng `memmap::FAULTS` của
//! mô-đun chung) — hai arch không thể lệch bộ ca âm.
//!
//! Không có mạng, không dependency ngoài (D2-21).

use std::env;

/// Danh sách đóng của tên lỗi tiêm được (khớp `memmap::FAULTS`).
const FAULTS: &[&str] = &[
    "",
    "desc-size",
    "desc-version",
    "map-size",
    "map-empty",
    "bad-type",
    "bad-page",
    "bad-attr",
    "no-usable",
];

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=VIFAST_UEFI_FAULT");
    println!("cargo:rerun-if-env-changed=VIFAST_UEFI_NAIVE");
    println!("cargo:rustc-check-cfg=cfg(uefi_naive)");
    // **Q-9** — chế độ **nạp ảnh sản phẩm** (`product-shell`) rồi nhảy kernel thật; ảnh selftest
    // (mặc định) giữ nguyên đường cũ. Chỉ harness đặt biến này.
    println!("cargo:rerun-if-env-changed=VIFAST_UEFI_PRODUCT");
    println!("cargo:rustc-check-cfg=cfg(uefi_product)");

    let fault = env::var("VIFAST_UEFI_FAULT").unwrap_or_default();
    if !FAULTS.contains(&fault.as_str()) {
        panic!(
            "VIFAST_UEFI_FAULT='{fault}' không nằm trong danh sách đóng {FAULTS:?} — từ chối build"
        );
    }
    println!("cargo:rustc-env=VIFAST_UEFI_FAULT={fault}");

    let product = env::var("VIFAST_UEFI_PRODUCT").unwrap_or_default();
    if product == "1" {
        println!("cargo:rustc-cfg=uefi_product");
    } else if !product.is_empty() && product != "0" {
        panic!("VIFAST_UEFI_PRODUCT='{product}' không hợp lệ (chỉ nhận 0/1)");
    }

    let naive = env::var("VIFAST_UEFI_NAIVE").unwrap_or_default();
    if naive == "1" {
        println!("cargo:rustc-cfg=uefi_naive");
    } else if !naive.is_empty() && naive != "0" {
        panic!("VIFAST_UEFI_NAIVE='{naive}' không hợp lệ (chỉ nhận 0/1)");
    }
}
