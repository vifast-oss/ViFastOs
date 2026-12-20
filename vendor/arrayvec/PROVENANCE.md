# arrayvec 0.7.8 (vendor, KT-889)

- Nguồn: crates.io `arrayvec 0.7.8`, crate sha256
  `d3fb67a6e08acf24fdeccbac2cb6ac4305825bd1f117462e0e6f2f193345ad56`,
  license MIT OR Apache-2.0 (`LICENSE-MIT`, `LICENSE-APACHE`).
- `src/{array_string,arrayvec,arrayvec_impl,char,errors,utils}.rs`, `README.md`,
  `LICENSE-*`: nguyên văn crates.io (không sửa).
- `src/lib.rs`: thân giữ nguyên upstream; thêm `#[rustfmt::skip]` trước 6 khai báo
  `mod ...;` và để `cargo fmt` định dạng phần còn lại (vì `cargo fmt --all --check`
  của root format cả path-dependency; 6 tệp module không bị sửa).
- Dùng bởi `lib/vifastkey/vfk-core` (bản `no_std`, `default-features = false`) và
  `kernel/vifast-kbin-riscv64/build_desktop.rs` (rig `vfk-probe`, remap `av`).
- Đặt ở `vendor/` ngoài `SCAN_DIRS` vì arrayvec là mã bên thứ ba có `unsafe` (R5);
  `check-wake-depinfo` nhận crate qua path-dependency trong `cargo metadata` của
  `vfk-core`. Không đặt trong `lib/` để tránh R5 và tránh va tên phương thức
  `into_inner` (trả `Result`) với bản đồ kiểu trả về toàn cây của `check-test-teeth`.
- Manifest rút gọn: bỏ `[[test]]`/`[[bench]]`, dev-deps, optional deps; thêm
  `[workspace]` (crate riêng, không thành member root workspace); giữ feature
  `default = ["std"]`/`std = []` (path dep bật `default-features = false` khi vào ảnh).
