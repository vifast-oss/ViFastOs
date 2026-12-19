// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-423j`** (`D2-271` cutover #3) — lượt dựng **`rng_qemu.elf`** (driver `virtio-rng`
//! U-mode + cổng chất lượng entropy; ảnh `product-rng`). Tách khỏi `build.rs` (`KT-882`,
//! `DM-19`) vì `build.rs` đã vượt trần R1 1.500 dòng sau merge KT-882; chức năng và thứ tự
//! dựng giữ nguyên (`build_if_rng` được gọi đúng chỗ cũ, sau `build_fsbridge`).
//!
//! Chỉ chạy khi feature `PRODUCT_RNG` bật ⇒ ảnh khác giữ nguyên từng artifact cũ.
//! `WATCH` nguồn `rng_qemu.rs`/`rngdev.rs`/`rngsrv` vẫn ở `build.rs` (không đổi).

use std::path::Path;

use vifast_kbuild::cargo;
use vifast_kbuild::user::{self, Program, Rlib};

/// Dựng `rng_qemu.elf` vào `OUT_DIR` (điều kiện feature kiểm tại đây).
pub fn build_if_rng(dir: &Path, init_ld: &Path, programs_dir: &Path) {
    if !cargo::feature("PRODUCT_RNG") {
        return;
    }
    let rt_alloc = [
        "--cfg",
        "rt_alloc",
        "--check-cfg=cfg(rt_alloc)",
        "--check-cfg=cfg(test)",
    ];
    let virtio_u_cfgs = [
        "--cfg",
        "rt_alloc",
        "--check-cfg=cfg(rt_alloc)",
        "--check-cfg=cfg(feature, values(\"fake\"))",
        "--check-cfg=cfg(test)",
    ];
    let mmio_cfgs = [
        "--cfg",
        "rt_alloc",
        "--cfg",
        "feature=\"mmio\"",
        "--check-cfg=cfg(rt_alloc)",
        "--check-cfg=cfg(feature, values(\"mmio\"))",
        "--check-cfg=cfg(test)",
    ];
    // Ảnh chia **64 slot mapping** của VM (`MAX_MAPPINGS`) với shell ⇒ cùng lý do
    // `KT-421c`/`KT-422c`: `-C opt-level=z` + `panic=abort` + `strip` chỉ đổi **kích thước**.
    let small = [
        "-C",
        "opt-level=z",
        "-C",
        "codegen-units=1",
        "-C",
        "panic=abort",
    ];
    let rt_alloc_small: Vec<&str> = rt_alloc.iter().chain(small.iter()).copied().collect();
    let virtio_u_small: Vec<&str> = virtio_u_cfgs.iter().chain(small.iter()).copied().collect();
    let mmio_small: Vec<&str> = mmio_cfgs.iter().chain(small.iter()).copied().collect();
    let empty_small: Vec<&str> = small.to_vec();
    let rng_libs = user::rlibs(
        dir,
        crate::TARGET,
        &[
            Rlib::new("vifast_user_abi", "../../user/runtime/lib.rs", &[]).with(&rt_alloc_small),
            Rlib::new("vifast_abi", "../../lib/vifast-abi/src/lib.rs", &[]).with(&empty_small),
            Rlib::new("vifast_idl", "../../lib/vifast-idl/src/lib.rs", &[]).with(&empty_small),
            Rlib::new("vifast_virtio", "../../lib/vifast-virtio/src/lib.rs", &[])
                .with(&empty_small),
            Rlib::new(
                "vifast_virtio_u",
                "../../user/virtio-u/src/lib.rs",
                &[("vifast_user_abi", 0), ("vifast_virtio", 3)],
            )
            .with(&virtio_u_small),
            Rlib::new(
                "vifast_pcidrv",
                "../../user/pcidrv/lib.rs",
                &[
                    ("vifast_user_abi", 0),
                    ("vifast_abi", 1),
                    ("vifast_virtio", 3),
                ],
            )
            .with(&mmio_small),
            Rlib::new(
                "vifast_rngsrv",
                "../../user/rngsrv/src/lib.rs",
                &[
                    ("vifast_user_abi", 0),
                    ("vifast_abi", 1),
                    ("vifast_idl", 2),
                    ("vifast_virtio", 3),
                    ("vifast_virtio_u", 4),
                    ("vifast_pcidrv", 5),
                ],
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
    let rng_set = [
        ("vifast_user_abi", rng_libs[0].as_path()),
        ("vifast_abi", rng_libs[1].as_path()),
        ("vifast_idl", rng_libs[2].as_path()),
        ("vifast_pcidrv", rng_libs[5].as_path()),
        ("vifast_rngsrv", rng_libs[6].as_path()),
        ("vifast_rt", rng_libs[7].as_path()),
    ];
    let rng_sets: [&[(&str, &Path)]; 1] = [&rng_set];
    let rng_small: Vec<&str> = rt_alloc.iter().chain(small.iter()).copied().collect();
    let rng = [Program::new("rng_qemu.rs", "rng_qemu.elf", 0).with(&rng_small)];
    user::build(&crate::spec(
        dir,
        init_ld,
        programs_dir,
        &rng_sets,
        &rng,
        &[],
    ));
}
