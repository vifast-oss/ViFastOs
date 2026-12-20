// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-889`** — probe engine ViFastKey **vendored** trong `termsrv_desktop.elf` (rig `vfk-probe`).
//!
//! Chỉ biên dịch khi build_desktop bật feature `vfk-probe` (`--cfg vfk_probe`). Ảnh
//! `product-desktop` mặc định không bật ⇒ module này không vào ELF, 0 đổi byte.
//!
//! Probe giữ đường thật `vfk_core::{transform_str, Composer}` trong ảnh guest (LLVM không gạt
//! vì `--gc-sections`) và in marker serial `# term: vfk: probe …` để harness/đo ELF đọc: 6 vector
//! Telex/VNI (cùng dữ liệu kiểm KT-885), một phiên `Composer` 7 phím, và `heap_stats()` trước/sau
//! (heap arena free-list desktop — kỳ vọng delta persistent 0 B). Không action UI/không gọi từ
//! đường sản phẩm khi feature tắt.

use super::*;
use vfk_core::{transform_str, Composer, InputMethodSpec, ToneStyle, TransformOptions, TELEX, VNI};

pub(super) fn run() {
    let opts = TransformOptions {
        tone_style: ToneStyle::Old,
        ..Default::default()
    };
    let (heap_before, heap_cap) = vifast_user_abi::heap::heap_stats();
    let cases: [(&str, &'static InputMethodSpec, &str); 6] = [
        ("tieengs", &TELEX, "tiếng"),
        ("thuowng", &TELEX, "thương"),
        ("nguowif", &TELEX, "người"),
        ("Vieejt", &TELEX, "Việt"),
        ("Vie65t", &VNI, "Việt"),
        ("tie61ng", &VNI, "tiếng"),
    ];
    let mut vectors_pass = 0u8;
    for (keys, im, expected) in cases {
        let got = transform_str(keys, im, &opts, true);
        if got.text == expected {
            vectors_pass += 1;
        }
        drop(got);
    }
    let mut composer = Composer::new(&TELEX, opts);
    for key in "tieengs".chars() {
        composer.push(key);
        let partial = composer.result(false);
        drop(partial);
    }
    let done = composer.result(true);
    let composer_ok = done.text == "tiếng";
    drop(done);
    drop(composer);
    let (heap_after, _) = vifast_user_abi::heap::heap_stats();
    term_line!(
        "vfk: probe pin=71e1a68 vectors={}/6 composer={} heap={}/{} delta={}",
        vectors_pass,
        composer_ok as u8,
        heap_before,
        heap_cap,
        heap_after.saturating_sub(heap_before)
    );
    if vectors_pass != 6 || !composer_ok {
        // Fail-closed: probe lỗi ⇒ thoát khác 0, kernel ghi tác vụ chết bất thường.
        exit(98);
    }
}
