// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-872`** (`v0.1-17`) — app ngoài mẫu dùng SDK Elm: dựng rlib `vifast-ui-proto` +
//! `vifast-ui-elm`, runtime heap 96 KiB bump, hai ELF `kt872_app.elf`/`kt872_fault.elf` cho
//! ảnh `product-desktop,app-rig-kt872*`. Tách khỏi `build.rs` để giữ R1 ≤ 1.500 dòng
//! (cùng khuôn `build_desktop.rs`/`build_fsbridge.rs`).
use std::path::Path;

use vifast_kbuild::cargo;
use vifast_kbuild::compile;
use vifast_kbuild::user::{self, Program, Rlib};

use super::{spec, TARGET};

pub(crate) fn build_if_kt872(dir: &Path, init_ld: &Path, programs_dir: &Path) {
    if !cargo::feature("APP_RIG_KT872") {
        return;
    }
    let rt_heap = [
        "--cfg",
        "rt_alloc",
        "--check-cfg=cfg(rt_alloc)",
        "--cfg",
        "rt_heap_96k",
        "--check-cfg=cfg(rt_heap_96k)",
        "--check-cfg=cfg(rt_freelist)",
        "--check-cfg=cfg(test)",
        "-C",
        "opt-level=z",
        "-C",
        "embed-bitcode=yes",
    ];
    let z_bitcode = ["-C", "opt-level=z", "-C", "embed-bitcode=yes"];
    let ui = user::rlibs(
        dir,
        TARGET,
        &[
            Rlib::new(
                "vifast_ui_proto",
                "../../lib/vifast-ui-proto/src/lib.rs",
                &[],
            )
            .with(&z_bitcode),
            Rlib::new(
                "vifast_ui_elm",
                "../../lib/vifast-ui-elm/src/lib.rs",
                &[("vifast_ui_proto", 0)],
            )
            .with(&z_bitcode),
            Rlib::new("vifast_user_abi_rt", "../../user/runtime/lib.rs", &[]).with(&rt_heap),
            Rlib::new(
                "vifast_rt",
                "../../user/rt/lib.rs",
                &[("vifast_user_abi", 2)],
            )
            .with(&rt_heap),
        ],
    );
    let kt872_set = [
        ("vifast_user_abi", ui[2].as_path()),
        ("vifast_rt", ui[3].as_path()),
        ("vifast_ui_proto", ui[0].as_path()),
        ("vifast_ui_elm", ui[1].as_path()),
    ];
    let kt872_sets = [&kt872_set[..]];
    let kt872_fault_args = [
        "--cfg",
        "kt872_fault_mode",
        "--check-cfg=cfg(kt872_fault_mode)",
        "-C",
        "opt-level=z",
        "-C",
        "lto=yes",
    ];
    let kt872_app_args = [
        "--check-cfg=cfg(kt872_fault_mode)",
        "-C",
        "opt-level=z",
        "-C",
        "lto=yes",
    ];
    let kt872_execs = [
        Program::new("kt872_app.rs", "kt872_app.elf", 0).with(&kt872_app_args),
        Program::new("kt872_app.rs", "kt872_fault.elf", 0).with(&kt872_fault_args),
    ];
    user::build(&spec(
        dir,
        init_ld,
        programs_dir,
        &kt872_sets,
        &kt872_execs,
        &[],
    ));
    compile::export_user_elf("kt872_app.elf");
    compile::export_user_elf("kt872_fault.elf");
}
