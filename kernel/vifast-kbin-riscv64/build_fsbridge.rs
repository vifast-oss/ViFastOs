// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-741`** (`DM-16`) — lượt dựng **`fsbridge.elf`** cho ảnh `fs-bridge`
//! (`product-general`) và ca đỏ-trước `fsbridge-slot-red`: tiến trình U-mode ô 11 dịch
//! `#fsreq` của shell → `fs.vidl` (`FilesService` trong lõi `vifast-gateway-core`, no_std)
//! → reply text qua `termsrv`. Tách module riêng vì `build.rs` đã sát trần R1 1.500 dòng.
//!
//! Chuỗi `rlib` tối thiểu: shim ABI (rt_alloc) → stub sinh → `vifast-ui-proto` →
//! `vifast-gateway-core` → `vifast-rt`; chương trình dùng `entry()` của rt (heap + panic).
//! Chỉ chạy khi một trong hai feature bật ⇒ ảnh khác giữ nguyên từng artifact cũ.

use std::path::Path;

use vifast_kbuild::cargo;
use vifast_kbuild::user::{self, Program, Rlib};

/// Dựng `fsbridge.elf` vào `OUT_DIR` (điều kiện feature kiểm tại đây).
pub fn build_if_fsbridge(dir: &Path, init_ld: &Path, programs_dir: &Path) {
    if !cargo::feature("FS_BRIDGE") && !cargo::feature("FSBRIDGE_SLOT_RED") {
        return;
    }
    let small = [
        "-C",
        "opt-level=z",
        "-C",
        "codegen-units=1",
        "-C",
        "panic=abort",
        "-C",
        "embed-bitcode=yes",
    ];
    let rt_alloc = [
        "--cfg",
        "rt_alloc",
        "--check-cfg=cfg(rt_alloc)",
        "--check-cfg=cfg(test)",
    ];
    let empty_small: Vec<&str> = small.to_vec();
    let rt_alloc_small: Vec<&str> = rt_alloc.iter().chain(small.iter()).copied().collect();

    let libs = user::rlibs(
        dir,
        crate::TARGET,
        &[
            Rlib::new("vifast_user_abi", "../../user/runtime/lib.rs", &[]).with(&rt_alloc_small),
            Rlib::new("vifast_idl", "../../lib/vifast-idl/src/lib.rs", &[]).with(&empty_small),
            Rlib::new(
                "vifast_ui_proto",
                "../../lib/vifast-ui-proto/src/lib.rs",
                &[],
            )
            .with(&empty_small),
            Rlib::new(
                "vifast_gateway_core",
                "../../lib/vifast-gateway-core/src/lib.rs",
                &[("vifast_ui_proto", 2)],
            )
            .with(&rt_alloc_small),
            Rlib::new(
                "vifast_rt",
                "../../user/rt/lib.rs",
                &[("vifast_user_abi", 0)],
            )
            .with(&rt_alloc_small),
        ],
    );
    let set = [
        ("vifast_user_abi", libs[0].as_path()),
        ("vifast_idl", libs[1].as_path()),
        ("vifast_gateway_core", libs[3].as_path()),
        ("vifast_rt", libs[4].as_path()),
    ];
    let sets: [&[(&str, &Path)]; 1] = [&set];
    let prog = [Program::new("fsbridge_qemu.rs", "fsbridge.elf", 0).with(&rt_alloc_small)];
    user::build(&crate::spec(dir, init_ld, programs_dir, &sets, &prog, &[]));
}
