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
    "../../user/programs/termsrv_qemu/desktop_ws.rs",
    "../../user/programs/termsrv_qemu/desktop_ui.rs",
    "../../user/uigw/src/lib.rs",
    "../../user/uigw/src/audit_fs.rs",
    "../../user/uigw/src/files_fs.rs",
    "../../user/uigw/src/ws_guest.rs",
    // **KT-863** — tách `lib.rs` thành module; thiếu watch ⇒ sửa module không dựng lại
    // `termsrv_desktop.elf` (T2 đo ảnh cũ mà vẫn xanh).
    "../../user/uigw/src/backend.rs",
    "../../user/uigw/src/editor.rs",
    "../../user/uigw/src/file_panel.rs",
    "../../user/uigw/src/guest.rs",
    "../../user/uigw/src/text.rs",
    // **`KT-884`** — module nguồn process thật (`PS_REPLY` + refresh panel Processes); thiếu
    // watch ⇒ sửa `proc_panel.rs` không dựng lại `termsrv_desktop.elf`.
    "../../user/uigw/src/proc_panel.rs",
    "../../lib/vifast-net/src/ws.rs",
    "../../lib/vifast-ui-proto/src/msg.rs",
    "../../lib/vifast-gateway-core/src/lib.rs",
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

    let libs = user::rlibs(
        dir,
        crate::TARGET,
        &[
            Rlib::new("vifast_user_abi", "../../user/runtime/lib.rs", &[])
                .with(&rt_alloc_heap64_small),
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
            // **`KT-882`** (`DM-19`) — driver `virtio-rng` U-mode (`forbid(unsafe_code)`) trong
            // tiến trình tin cậy `termsrv_desktop`: cùng chuỗi `rlib` của `rng_qemu` (KT-423j),
            // nhưng KHÔNG thêm chương trình/`Untyped` RAM riêng — `termsrv` đã có `Untyped` RAM
            // (ô 36) + ECAM/IrqControl; kernel chỉ cấp thêm `Untyped` Device RNG (ô 48).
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
                "vifast_inputsrv",
                "../../user/inputsrv/src/lib.rs",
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
                "vifast_ui_proto",
                "../../lib/vifast-ui-proto/src/lib.rs",
                &[],
            )
            .with(&empty_small),
            Rlib::new(
                "vifast_gpusrv",
                "../../user/gpusrv/src/lib.rs",
                &[
                    ("vifast_user_abi", 0),
                    ("vifast_abi", 1),
                    ("vifast_virtio", 3),
                    ("vifast_virtio_u", 4),
                    ("vifast_pcidrv", 5),
                    ("vifast_ui_proto", 8),
                ],
            )
            .with(&rt_alloc_small),
            Rlib::new(
                "vifast_rt",
                "../../user/rt/lib.rs",
                &[("vifast_user_abi", 0)],
            )
            .with(&rt_alloc_small),
            Rlib::new(
                "vifast_termsrv",
                "../../user/termsrv/src/lib.rs",
                &[("vifast_idl", 2)],
            )
            .with(&empty_small),
            Rlib::new("vifast_ring", "../../lib/vifast-ring/src/lib.rs", &[]).with(&empty_small),
            Rlib::new(
                "vifast_gateway_core",
                "../../lib/vifast-gateway-core/src/lib.rs",
                &[("vifast_ui_proto", 8)],
            )
            .with(&empty_small),
            // **`KT-846b`** — codec WS RFC 6455 `no_std` cho WS server trong guest
            // (`user/uigw/src/ws_guest.rs`); build trước `vifast_uigw_guest`.
            Rlib::new("vifast_net", "../../lib/vifast-net/src/lib.rs", &[]).with(&empty_small),
            Rlib::new(
                "vifast_uigw_guest",
                "../../user/uigw/src/lib.rs",
                &[
                    ("vifast_ui_proto", 8),
                    ("vifast_termsrv", 11),
                    ("vifast_gateway_core", 13),
                    ("vifast_net", 14),
                ],
            )
            .with(&rt_alloc_heap64_small),
        ],
    );
    let set = [
        ("vifast_user_abi", libs[0].as_path()),
        ("vifast_idl", libs[2].as_path()),
        ("vifast_virtio", libs[3].as_path()),
        ("vifast_virtio_u", libs[4].as_path()),
        ("vifast_pcidrv", libs[5].as_path()),
        ("vifast_rngsrv", libs[6].as_path()),
        ("vifast_inputsrv", libs[7].as_path()),
        ("vifast_ui_proto", libs[8].as_path()),
        ("vifast_gpusrv", libs[9].as_path()),
        ("vifast_rt", libs[10].as_path()),
        ("vifast_termsrv", libs[11].as_path()),
        ("vifast_ring", libs[12].as_path()),
        ("vifast_gateway_core", libs[13].as_path()),
        ("vifast_net", libs[14].as_path()),
        ("vifast_uigw_guest", libs[15].as_path()),
    ];
    let sets: [&[(&str, &Path)]; 1] = [&set];
    let mut args: Vec<&str> = rt_alloc_small.to_vec();
    args.push("--cfg");
    args.push("desktop_gpu");
    args.push("--check-cfg=cfg(desktop_gpu)");
    // **`KT-884`** — ICF (lld) gộp code/rodata trùng hệt sau LTO: `termsrv_desktop.elf` đang
    // chạm trần 96/96 trang (0 dự phòng); 0 đổi hành vi/ABI, chỉ giảm byte trùng.
    args.push("-C");
    args.push("link-arg=--icf=all");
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
    let remap_flags = [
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
            "--remap-path-prefix={}={}",
            term_modules.join("termsrv_audit.rs").display(),
            term_audit_old.display()
        ),
    ];
    let args: Vec<&str> = args
        .iter()
        .copied()
        .chain(remap_flags.iter().map(String::as_str))
        .collect();
    let prog = [Program::new("termsrv_qemu/main.rs", "termsrv_desktop.elf", 0).with(&args)];
    user::build(&crate::spec(dir, init_ld, programs_dir, &sets, &prog, &[]));
}
