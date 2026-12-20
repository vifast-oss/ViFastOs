// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-829`** (DM-02/U3) — lượt dựng **`termsrv_desktop.elf`** cho ảnh `product-desktop`:
//! cùng chương trình `termsrv_qemu.rs` biên dịch với `--cfg desktop_gpu` — `termsrv` (ô 6)
//! mở **thêm** cả `virtio-gpu` lẫn `virtio-keyboard` (bộ cap 36..40/43 của `proc_termsrv`)
//! để vẽ terminal đồ hoạ 80×24 sống từ `shell`. Tách module riêng vì `build.rs` đã sát
//! trần R1 1.500 dòng; chuỗi `rlib` = hợp của chuỗi `gpukey_qemu` (KT-435b) và chuỗi
//! `termsrv_qemu` (KT-825) — thứ tự/index extern chép đúng hai lượt đó.
//!
//! Chỉ chạy khi feature `PRODUCT_DESKTOP` bật ⇒ ảnh khác giữ nguyên từng artifact cũ
//! (kể cả `termsrv_qemu.elf` của nhánh `TERM_SRV`, vẫn dựng song song).

use std::path::Path;

use vifast_kbuild::cargo;
use vifast_kbuild::user::{self, Program, Rlib};

/// **`KT-742`** (B3a) — nguồn mà `termsrv_desktop.elf` link thêm sau B3b: client `fs.vidl`
/// audit (`termsrv_qemu/termsrv_audit.rs`), cổng guest (`user/uigw`), `vifast-gateway-core` (codec B1 +
/// Policy/Gateway) và stub IDL `fs`. Thiếu một mục ⇒ sửa nguồn không dựng lại ELF (T2 đo ảnh
/// cũ mà vẫn xanh). Tách khỏi `build.rs` để giữ R1 ≤1.500 dòng/tệp.
pub const KT742_WATCH: &[&str] = &[
    "../../user/programs/termsrv_qemu/termsrv_audit.rs",
    // **`KT-890`** — tách `termsrv_qemu.rs` thành crate thư mục `termsrv_qemu/`; thiếu watch ⇒
    // sửa module không dựng lại `termsrv_desktop.elf` (T2 đo ảnh cũ mà vẫn xanh).
    "../../user/programs/termsrv_qemu/server.rs",
    "../../user/programs/termsrv_qemu/ws_io.rs",
    "../../user/programs/termsrv_qemu/desktop.rs",
    // **`KT-870`** — `termsrv_rng.rs` cũng là module của `termsrv_desktop.elf`; watch để đổi
    // slot RNG 49/50/51 → 54/55/56 dựng lại ELF (hết đụng cap bridge app).
    "../../user/programs/termsrv_qemu/termsrv_rng.rs",
    "../../user/programs/termsrv_qemu/desktop_ws.rs",
    "../../user/programs/termsrv_qemu/desktop_ui.rs",
    // **`KT-880`** — IME native Terminal/Editor (service + nối desktop); thiếu watch ⇒ sửa
    // `desktop_ime.rs`/`uigw/src/ime.rs` không dựng lại `termsrv_desktop.elf`.
    "../../user/programs/termsrv_qemu/desktop_ime.rs",
    "../../user/uigw/src/ime.rs",
    // **`KT-870`** — app bridge trong guest (`app_selftest.rs`) + codec/authority app (`appbr.rs`,
    // `app.rs`); thiếu watch ⇒ sửa các tệp này không dựng lại `termsrv_desktop.elf`.
    "../../user/programs/termsrv_qemu/app_selftest.rs",
    // **`KT-872`** — transport app bridge thật (app process ↔ gateway, `poll_app_bridge`).
    "../../user/programs/termsrv_qemu/app_bridge.rs",
    "../../user/uigw/src/lib.rs",
    "../../user/uigw/src/audit_fs.rs",
    "../../user/uigw/src/files_fs.rs",
    "../../user/uigw/src/ws_guest.rs",
    // **KT-863** — tách `lib.rs` thành module; thiếu watch ⇒ sửa module không dựng lại
    // `termsrv_desktop.elf` (T2 đo ảnh cũ mà vẫn xanh).
    "../../user/uigw/src/backend.rs",
    "../../user/uigw/src/editor.rs",
    // **`KT-873`** — Files/Processes/Editor/Notes trên SDK Elm (`vifast-ui-elm`).
    "../../user/uigw/src/elm_desktop.rs",
    "../../user/uigw/src/file_prompt.rs",
    "../../user/uigw/src/file_panel.rs",
    "../../user/uigw/src/guest.rs",
    "../../user/uigw/src/text.rs",
    // **`KT-884`** — module nguồn process thật (`PS_REPLY` + refresh panel Processes); thiếu
    // watch ⇒ sửa `proc_panel.rs` không dựng lại `termsrv_desktop.elf`.
    "../../user/uigw/src/proc_panel.rs",
    "../../lib/vifast-net/src/ws.rs",
    "../../lib/vifast-ui-proto/src/msg.rs",
    // **`KT-870`** — codec app bridge + authority app.
    "../../lib/vifast-ui-proto/src/appbr.rs",
    "../../lib/vifast-gateway-core/src/lib.rs",
    "../../lib/vifast-gateway-core/src/app.rs",
    "../../lib/vifast-gateway-core/src/policy.rs",
    "../../lib/vifast-gateway-core/src/gateway.rs",
    "../../lib/vifast-gateway-core/src/audit_store.rs",
    "../../lib/vifast-gateway-core/src/store.rs",
    "../../lib/vifast-idl/src/generated_fs.rs",
    // **`KT-841b`** — uigw-guest dùng `vifast_termsrv::valid_size` + `Action::Resize`/codec mới;
    // thiếu watch ⇒ sửa `msg.rs`/`frame.rs`/`termsrv` không dựng lại `termsrv_desktop.elf`.
    "../../lib/vifast-idl/src/generated_term.rs",
    "../../lib/vifast-ui-proto/src/lib.rs",
    "../../lib/vifast-ui-proto/src/msg.rs",
    "../../lib/vifast-ui-proto/src/codec.rs",
    "../../lib/vifast-ui-proto/src/frame.rs",
    // **`KT-873`** — SDK Elm `vifast-ui-elm` link vào `termsrv_desktop.elf`.
    "../../lib/vifast-ui-elm/src/lib.rs",
    "../../lib/vifast-ui-elm/src/diff.rs",
    "../../lib/vifast-ui-elm/src/elm.rs",
    "../../lib/vifast-ui-elm/src/key.rs",
    "../../user/termsrv/src/lib.rs",
    "../../user/uigw/Cargo.toml",
    // **KT-862** — heap desktop đổi sang free-list; watch nguồn runtime để sửa allocator/page
    // là dựng lại `termsrv_desktop.elf` (đăng ký vô điều kiện ở `build.rs`, không đụng R1 của tệp đó).
    "../../user/runtime/freelist.rs",
    "../../user/runtime/page.rs",
    // **`KT-882`** (`DM-19`) — `termsrv_desktop.elf` link `vifast-rngsrv` (driver `virtio-rng`
    // U-mode); thiếu watch ⇒ sửa driver không dựng lại ELF.
    "../../user/rngsrv/src/lib.rs",
    "../../user/rngsrv/src/dev.rs",
    "../../user/rngsrv/src/wire.rs",
];

/// **`KT-889`** — nguồn engine ViFastKey vendored (`vfk-core`, `vi-syllable`, `arrayvec`) và
/// probe `vfk_probe.rs` của rig `vfk-probe`; sửa một tệp phải dựng lại `termsrv_desktop.elf`.
pub const VFK_PROBE_WATCH: &[&str] = &[
    "../../user/programs/termsrv_qemu/vfk_probe.rs",
    "../../lib/vifastkey/vfk-core/src/lib.rs",
    "../../lib/vifastkey/vfk-core/src/rules.rs",
    "../../lib/vifastkey/vfk-core/src/transform.rs",
    "../../lib/vifastkey/vfk-core/src/charset.rs",
    "../../lib/vifastkey/vfk-core/src/emoji.rs",
    "../../lib/vifastkey/vi-syllable/src/lib.rs",
    "../../vendor/arrayvec/src/lib.rs",
    "../../vendor/arrayvec/src/array_string.rs",
    "../../vendor/arrayvec/src/arrayvec.rs",
    "../../vendor/arrayvec/src/arrayvec_impl.rs",
    "../../vendor/arrayvec/src/char.rs",
    "../../vendor/arrayvec/src/errors.rs",
    "../../vendor/arrayvec/src/utils.rs",
];

/// Dựng `termsrv_desktop.elf` vào `OUT_DIR` (điều kiện feature kiểm ở [`build_if_desktop`]).
pub fn build_if_desktop(dir: &Path, init_ld: &Path, programs_dir: &Path) {
    if !cargo::feature("PRODUCT_DESKTOP") {
        return;
    }
    // Bộ cờ của chuỗi `gpukey_qemu` (`build.rs` khối PRODUCT_GPU_INPUT) cộng
    // `embed-bitcode=yes` (khuôn khối PRODUCT_APPS): desktop gộp thêm lõi `termsrv` +
    // ring nên link LTO fat để giữ ảnh dưới trần `MAX_INIT_PAGES` của loader.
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
    // (KT-831: giữ heap mặc định 8 KiB để vừa MAX_INIT_PAGES/MAX_OBJECTS; guest dùng TreeStore nhỏ.)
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
    let empty_small: Vec<&str> = small.to_vec();
    let rt_alloc_small: Vec<&str> = rt_alloc.iter().chain(small.iter()).copied().collect();
    let rt_alloc_heap64: &[&str] = &[
        "--cfg",
        "rt_alloc",
        "--cfg",
        "rt_heap_64k",
        // **KT-862**: desktop dùng free-list thu hồi được trên cùng arena 64 KiB.
        "--cfg",
        "rt_freelist",
        "--check-cfg=cfg(rt_alloc)",
        "--check-cfg=cfg(rt_heap_64k)",
        "--check-cfg=cfg(rt_freelist)",
        "--check-cfg=cfg(feature, values(\"fake\"))",
        "--check-cfg=cfg(test)",
    ];
    let rt_alloc_heap64_small: Vec<&str> = rt_alloc_heap64
        .iter()
        .chain(small.iter())
        .copied()
        .collect();
    let virtio_u_small: Vec<&str> = virtio_u_cfgs.iter().chain(small.iter()).copied().collect();
    let mmio_small: Vec<&str> = mmio_cfgs.iter().chain(small.iter()).copied().collect();

    // **`KT-880`** — engine ViFastKey vendored (`vfk-core` + `vi-syllable` + `arrayvec`) link
    // **luôn** vào `termsrv_desktop.elf`: IME native Terminal/Editor dùng chung đường này với
    // rig đo `vfk-probe` (feature `vfk-probe` chỉ thêm `vfk_probe.rs`, không nhân đôi engine).
    // Rlib engine đứng đầu bảng để `vifast_uigw_guest` (module `ime`) có `--extern vfk_core`.
    let probe = cargo::feature("VFK_PROBE");
    let vk_remap = format!(
        "--remap-path-prefix={}=vk",
        dir.join("../../lib/vifastkey").display()
    );
    let av_remap = format!(
        "--remap-path-prefix={}=av",
        dir.join("../../vendor/arrayvec").display()
    );
    let mut engine_flags: Vec<&str> = empty_small.clone();
    engine_flags.push(&vk_remap);
    engine_flags.push(&av_remap);
    let libs = user::rlibs(
        dir,
        crate::TARGET,
        &[
            // 0..2: engine ViFastKey vendored (thứ tự phụ thuộc arrayvec → vi-syllable → vfk-core).
            Rlib::new("arrayvec", "../../vendor/arrayvec/src/lib.rs", &[]).with(&engine_flags),
            Rlib::new(
                "vi_syllable",
                "../../lib/vifastkey/vi-syllable/src/lib.rs",
                &[],
            )
            .with(&engine_flags),
            Rlib::new(
                "vfk_core",
                "../../lib/vifastkey/vfk-core/src/lib.rs",
                &[("arrayvec", 0), ("vi_syllable", 1)],
            )
            .with(&engine_flags),
            Rlib::new("vifast_user_abi", "../../user/runtime/lib.rs", &[])
                .with(&rt_alloc_heap64_small),
            Rlib::new("vifast_abi", "../../lib/vifast-abi/src/lib.rs", &[]).with(&empty_small),
            Rlib::new("vifast_idl", "../../lib/vifast-idl/src/lib.rs", &[]).with(&empty_small),
            Rlib::new("vifast_virtio", "../../lib/vifast-virtio/src/lib.rs", &[])
                .with(&empty_small),
            Rlib::new(
                "vifast_virtio_u",
                "../../user/virtio-u/src/lib.rs",
                &[("vifast_user_abi", 3), ("vifast_virtio", 6)],
            )
            .with(&virtio_u_small),
            Rlib::new(
                "vifast_pcidrv",
                "../../user/pcidrv/lib.rs",
                &[
                    ("vifast_user_abi", 3),
                    ("vifast_abi", 4),
                    ("vifast_virtio", 6),
                ],
            )
            .with(&mmio_small),
            // **`KT-882`** (`DM-19`) — driver `virtio-rng` U-mode (`forbid(unsafe_code)`) trong
            // tiến trình tin cậy `termsrv_desktop`: cùng chuỗi `rlib` của `rng_qemu` (KT-423j),
            // nhưng KHÔNG thêm chương trình/`Untyped` RAM riêng — `termsrv` đã có `Untyped` RAM
            // (ô 36) + ECAM/IrqControl; kernel chỉ cấp thêm `Untyped` Device RNG (ô 48).
            Rlib::new(
                "vifast_rngsrv",
                "../../user/rngsrv/src/lib.rs",
                &[
                    ("vifast_user_abi", 3),
                    ("vifast_abi", 4),
                    ("vifast_idl", 5),
                    ("vifast_virtio", 6),
                    ("vifast_virtio_u", 7),
                    ("vifast_pcidrv", 8),
                ],
            )
            .with(&rt_alloc_small),
            Rlib::new(
                "vifast_inputsrv",
                "../../user/inputsrv/src/lib.rs",
                &[
                    ("vifast_user_abi", 3),
                    ("vifast_abi", 4),
                    ("vifast_idl", 5),
                    ("vifast_virtio", 6),
                    ("vifast_virtio_u", 7),
                    ("vifast_pcidrv", 8),
                ],
            )
            .with(&rt_alloc_small),
            Rlib::new(
                "vifast_ui_proto",
                "../../lib/vifast-ui-proto/src/lib.rs",
                &[],
            )
            .with(&empty_small),
            Rlib::new(
                "vifast_gpusrv",
                "../../user/gpusrv/src/lib.rs",
                &[
                    ("vifast_user_abi", 3),
                    ("vifast_abi", 4),
                    ("vifast_virtio", 6),
                    ("vifast_virtio_u", 7),
                    ("vifast_pcidrv", 8),
                    ("vifast_ui_proto", 11),
                ],
            )
            .with(&rt_alloc_small),
            // **`KT-873`** — SDK Elm (`vifast-ui-elm`, `no_std + alloc`, 0 unsafe, 0 dep ngoài
            // `vifast-ui-proto`): Files/Processes/Editor/Notes của desktop dùng SDK.
            Rlib::new(
                "vifast_ui_elm",
                "../../lib/vifast-ui-elm/src/lib.rs",
                &[("vifast_ui_proto", 11)],
            )
            .with(&empty_small),
            Rlib::new(
                "vifast_rt",
                "../../user/rt/lib.rs",
                &[("vifast_user_abi", 3)],
            )
            .with(&rt_alloc_small),
            Rlib::new(
                "vifast_termsrv",
                "../../user/termsrv/src/lib.rs",
                &[("vifast_idl", 5)],
            )
            .with(&empty_small),
            Rlib::new("vifast_ring", "../../lib/vifast-ring/src/lib.rs", &[]).with(&empty_small),
            Rlib::new(
                "vifast_gateway_core",
                "../../lib/vifast-gateway-core/src/lib.rs",
                &[("vifast_ui_proto", 11)],
            )
            .with(&empty_small),
            // **`KT-846b`** — codec WS RFC 6455 `no_std` cho WS server trong guest
            // (`user/uigw/src/ws_guest.rs`); build trước `vifast_uigw_guest`.
            Rlib::new("vifast_net", "../../lib/vifast-net/src/lib.rs", &[]).with(&empty_small),
            Rlib::new(
                "vifast_uigw_guest",
                "../../user/uigw/src/lib.rs",
                &[
                    ("vifast_ui_proto", 11),
                    // **`KT-873`** — SDK Elm cho Files/Processes/Editor/Notes.
                    ("vifast_ui_elm", 13),
                    ("vifast_termsrv", 15),
                    ("vifast_gateway_core", 17),
                    ("vifast_net", 18),
                    // **`KT-880`** — IME service native dùng engine vendored.
                    ("vfk_core", 2),
                ],
            )
            .with(&rt_alloc_heap64_small),
        ],
    );
    let set: Vec<(&str, &Path)> = vec![
        ("arrayvec", libs[0].as_path()),
        ("vi_syllable", libs[1].as_path()),
        ("vfk_core", libs[2].as_path()),
        ("vifast_user_abi", libs[3].as_path()),
        ("vifast_idl", libs[5].as_path()),
        ("vifast_virtio", libs[6].as_path()),
        ("vifast_virtio_u", libs[7].as_path()),
        ("vifast_pcidrv", libs[8].as_path()),
        ("vifast_rngsrv", libs[9].as_path()),
        ("vifast_inputsrv", libs[10].as_path()),
        ("vifast_ui_proto", libs[11].as_path()),
        ("vifast_gpusrv", libs[12].as_path()),
        ("vifast_ui_elm", libs[13].as_path()),
        ("vifast_rt", libs[14].as_path()),
        ("vifast_termsrv", libs[15].as_path()),
        ("vifast_ring", libs[16].as_path()),
        ("vifast_gateway_core", libs[17].as_path()),
        ("vifast_net", libs[18].as_path()),
        ("vifast_uigw_guest", libs[19].as_path()),
    ];
    let sets: [&[(&str, &Path)]; 1] = [&set];
    let mut args: Vec<&str> = rt_alloc_small.to_vec();
    // **`KT-873`** — LTO fat: termsrv_desktop.elf nhúng .rodata kernel; không LTO thì ELF +28,7 KB
    // đẩy `.perhart` quá 2 MiB (`mmu: guard khong o 0x8040_0000`, ảnh app-rig). Đo: 123/160
    // (401.928 B, -20.480 B so base) thay vì 136/160 (451.080 B).
    args.push("-C");
    args.push("lto=fat");
    args.push("--cfg");
    args.push("desktop_gpu");
    args.push("--check-cfg=cfg(desktop_gpu)");
    // **`KT-872`** — ảnh `app-rig-kt872*` bỏ self-test app (KT-870, 12 bản ghi audit + ~10 KiB
    // heap desktop) để heap 64 KiB còn chỗ cho **relaunch** (2 phiên Register) của app mẫu;
    // các ảnh khác giữ nguyên self-test.
    if cargo::feature("APP_RIG_KT872") {
        args.push("--cfg");
        args.push("app_rig_kt872");
        args.push("--check-cfg=cfg(app_rig_kt872)");
    }
    // **`KT-884`** — ICF (lld) gộp code/rodata trùng hệt sau LTO: `termsrv_desktop.elf` đang
    // chạm trần 96/96 trang (0 dự phòng); 0 đổi hành vi/ABI, chỉ giảm byte trùng.
    args.push("-C");
    args.push("link-arg=--icf=all");
    if probe {
        args.push("--cfg");
        args.push("vfk_probe");
        args.push("--check-cfg=cfg(vfk_probe)");
    }
    // **`KT-890`** — tách `termsrv_qemu.rs` thành crate thư mục `termsrv_qemu/`: ELF đang chạm
    // trần 96/96 trang, `.rodata` còn 89 B; mỗi tệp mới có panic `Location` sẽ thêm full path
    // (~90–100 B) ⇒ 97/96. `--remap-path-prefix` chỉ cho **các tệp termsrv**; path bytes giữ
    // đúng như cũ: qemu root 89 B → root ngắn + module `tq/…` (tổng vẫn 89 B);
    // `termsrv_qemu/termsrv_audit.rs` remap về đúng path cũ (90 B, 0 đổi byte). ⇒
    // `.text`/`.rodata`/`.data`/`.bss` cùng kích thước, 0 byte/0 chuỗi chương trình mới; chỉ
    // line number trong Location đổi (SHA khác), 0 đổi code/hành vi/ABI; không đổi build flag
    // của ảnh khác.
    let term_modules = programs_dir.join("termsrv_qemu");
    let term_audit_old = programs_dir.join("termsrv_audit.rs");
    let mut remap_flags = vec![
        format!(
            "--remap-path-prefix={}=termsrv_qemu.rs",
            term_modules.join("main.rs").display()
        ),
        format!(
            "--remap-path-prefix={}=tq/server.rs",
            term_modules.join("server.rs").display()
        ),
        format!(
            "--remap-path-prefix={}=tq/ws_io.rs",
            term_modules.join("ws_io.rs").display()
        ),
        format!(
            "--remap-path-prefix={}=tq/desktop.rs",
            term_modules.join("desktop.rs").display()
        ),
        format!(
            "--remap-path-prefix={}=tq/desktop_ui.rs",
            term_modules.join("desktop_ui.rs").display()
        ),
        format!(
            "--remap-path-prefix={}=tq/desktop_ws.rs",
            term_modules.join("desktop_ws.rs").display()
        ),
        format!(
            "--remap-path-prefix={}=tq/desktop_ime.rs",
            term_modules.join("desktop_ime.rs").display()
        ),
        format!(
            "--remap-path-prefix={}={}",
            term_modules.join("termsrv_audit.rs").display(),
            term_audit_old.display()
        ),
    ];
    if probe {
        remap_flags.push(format!(
            "--remap-path-prefix={}=tq/vfk_probe.rs",
            term_modules.join("vfk_probe.rs").display()
        ));
    }
    let args: Vec<&str> = args
        .iter()
        .copied()
        .chain(remap_flags.iter().map(String::as_str))
        .collect();
    let prog = [Program::new("termsrv_qemu/main.rs", "termsrv_desktop.elf", 0).with(&args)];
    let elfs = user::build(&crate::spec(dir, init_ld, programs_dir, &sets, &prog, &[]));
    // **`KT-888`** (`DM-21`) — ratchet `<used>/<cap>` sau khi link `termsrv_desktop.elf`
    // (host side, chỉ đọc tệp sau dựng ⇒ 0 đổi byte ELF/ảnh khác).
    ratchet_desktop_elf(&elfs[0]);
}

/// **`KT-888`** (`DM-21`, `D2-395`) — số trang stack user (khớp `proc_termsrv::STACK_PAGES`
/// bản desktop = 7) + 1 trang IPC buffer mà loader `load_init_slot_with_stack_into` `push`.
const TERMSRV_DESKTOP_STACK_PAGES: usize = 7;
const TERMSRV_DESKTOP_IPC_PAGES: usize = 1;

/// **`KT-888`** (`DM-21`, `D2-395`) — ratchet trần trang **một chiều** cho `termsrv_desktop.elf`.
///
/// `used` = Σ `page_count()` của mọi `PT_LOAD` (cùng công thức `vifast_elf::LoadSegment`:
/// `ceil((vaddr % 4096 + p_memsz) / 4096)`) + stack user + 1 trang IPC buffer. `cap` = **160**
/// khi `PROFILE_GENERAL` (ảnh desktop bật `product-general`), **96** nếu không. In
/// `<used>/<cap>` ra `cargo:warning` + `$OUT_DIR/termsrv_desktop.ratchet`; vượt cap ⇒ **panic**
/// (build đỏ — không nới cap/ngưỡng khác; muốn xanh phải giảm trang thật).
fn ratchet_desktop_elf(elf: &Path) {
    let cap = if cargo::feature("PROFILE_GENERAL") {
        160
    } else {
        96
    };
    let bytes = std::fs::read(elf)
        .unwrap_or_else(|e| panic!("KT-888 ratchet: không đọc được {}: {e}", elf.display()));
    if bytes.len() < 64 || &bytes[..4] != b"\x7fELF" || bytes[4] != 2 || bytes[5] != 1 {
        panic!(
            "KT-888 ratchet: {} không phải ELF64 little-endian",
            elf.display()
        );
    }
    let le16 = |offset: usize| u16::from_le_bytes([bytes[offset], bytes[offset + 1]]);
    let le32 = |offset: usize| {
        u32::from_le_bytes([
            bytes[offset],
            bytes[offset + 1],
            bytes[offset + 2],
            bytes[offset + 3],
        ])
    };
    let le64 = |offset: usize| {
        let mut raw = [0u8; 8];
        raw.copy_from_slice(&bytes[offset..offset + 8]);
        u64::from_le_bytes(raw)
    };
    let phoff = usize::try_from(le64(0x20)).expect("e_phoff");
    let phentsize = usize::from(le16(0x36));
    let phnum = usize::from(le16(0x38));
    if phentsize < 56 || phoff + phentsize * phnum > bytes.len() {
        panic!(
            "KT-888 ratchet: bảng program header của {} ngoài ELF",
            elf.display()
        );
    }
    let mut load_pages = 0usize;
    for index in 0..phnum {
        let offset = phoff + index * phentsize;
        if le32(offset) != 1 {
            continue; // PT_LOAD
        }
        let vaddr = le64(offset + 16);
        let memsz = le64(offset + 40);
        let head = usize::try_from(vaddr % 4096).expect("vaddr % 4096");
        let memsz = usize::try_from(memsz).expect("p_memsz");
        load_pages += (head + memsz).div_ceil(4096);
    }
    let used = load_pages + TERMSRV_DESKTOP_STACK_PAGES + TERMSRV_DESKTOP_IPC_PAGES;
    println!(
        "cargo:warning=KT-888 ratchet termsrv_desktop.elf: {used}/{cap} (PT_LOAD={load_pages} stack={TERMSRV_DESKTOP_STACK_PAGES} ipc={TERMSRV_DESKTOP_IPC_PAGES})"
    );
    let out_dir = std::env::var("OUT_DIR").expect("OUT_DIR");
    std::fs::write(
        Path::new(&out_dir).join("termsrv_desktop.ratchet"),
        format!("{used}/{cap}\n"),
    )
    .expect("KT-888 ratchet: ghi termsrv_desktop.ratchet");
    if used > cap {
        panic!(
            "KT-888 ratchet: termsrv_desktop.elf {used}/{cap} vuot cap (PT_LOAD={load_pages} stack={TERMSRV_DESKTOP_STACK_PAGES} ipc={TERMSRV_DESKTOP_IPC_PAGES}) — dừng build (DM-21)"
        );
    }
}
