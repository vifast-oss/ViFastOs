// SPDX-License-Identifier: MIT OR Apache-2.0
//! Đăng ký linker script + cờ liên kết cho **cả ba** ảnh riscv64 K3 (KT-44, KT-53) và khai báo
//! artefact U-mode của arch này (ảnh sản phẩm `vifast-kbin-riscv64`, ảnh test `vifast-kbin-ktest*`).
//!
//! # KT-404 / KT-404c — build script này chỉ còn **khai báo**
//!
//! Máy móc dùng chung (danh tính bản dựng + gọi `$RUSTC` + `--remap-path-prefix` + sinh linker
//! script + vòng dựng artefact) ở crate [`vifast_kbuild`]; tệp này chỉ còn **dữ liệu của arch
//! này**: tệp phải theo dõi ([`WATCH`]), bảng chương trình U-mode ([`INIT_PROGRAMS`]) và `--cfg`
//! của shell sản phẩm. Ba bản sao trước `KT-404` đã **trôi** định nghĩa `dirty`: bản riscv64 tính
//! trên `v2/kernel v2/lib` **thiếu `v2/user`** trong khi `v2/user` nằm trong `VBREV_INPUT_ROOTS`
//! của `build-rev.sh` (KT-346) ⇒ sửa `v2/user` làm `inputs` đổi mà ảnh vẫn khai `dirty=0`.
//!
//! Khác aarch64/x86_64, riscv64 liên kết chương trình bằng **một** `init/init.ld` (`.stack`
//! NOLOAD + `.stack_guard`, D2-72 Q5): kernel nạp ELF vào VSpace riêng nên không cần VA tuyệt đối
//! tách rời ⇒ [`Link::Fixed`]. Ngoại lệ duy nhất (`KT-440`): `namesrv` dùng
//! `init/init_namesrv.ld` gộp `.text`+`.rodata` một segment `R-X` (ảnh 4 -> 3 trang mapping).

use std::path::Path;

use vifast_kbuild::cargo;
use vifast_kbuild::compile;
use vifast_kbuild::identity;
use vifast_kbuild::user::{self, Build, Link, Program, Rlib, Set};

/// Target của ảnh này (một chỗ duy nhất — trước KT-404 chuỗi này lặp 6 lần trong tệp).
const TARGET: &str = "riscv64gc-unknown-none-elf";

/// Cờ `-C link-arg=…` riêng của arch: riscv64 cấm linker nới rộng `c.jal`/`c.j` (relaxation) vì
/// `vifast-elf` nạp segment theo đúng offset đã liên kết.
const LINK_ARGS: [&str; 1] = ["--no-relax"];

// ---- nhóm `--extern` của chương trình U-mode: chỉ số vào bảng `sets` của từng lượt dựng.
/// Chỉ shim ABI (`vifast-user-abi`): chương trình chỉ dùng syscall, không ring/IDL/FS.
const SET_SHIM: Set = 1;
/// shim + ring + IDL + VFS + FS: client/server ring & pager (KT-69/KT-70/KT-157).
const SET_ALL: Set = 2;
/// shim + ring + codec `conchan` của virtio: shell in/đọc byte thật từ ring UART (KT-73).
const SET_SHELL: Set = 3;
/// shim + ring + virtio: consumer ring UART → U-mode (KT-73).
const SET_CON: Set = 4;
/// shim + `vifast-abi`: lấy method id **từ spec** (D2-11) thay vì chép số (KT-290/KT-309).
const SET_ABI: Set = 5;
/// **`KT-740` M3** (`D2-373`) — shim + ring + `conchan` + **`vifast-idl`**: shell là **client
/// `term.vidl`** (`--cfg shell_termsrv`), chỉ ảnh `term-srv`; Mission giữ `SET_SHELL` (3).
const SET_SHELL_TERM: Set = 6;

/// Mọi tệp nguồn mà artefact U-mode phụ thuộc — cargo **phải** chạy lại build script khi đổi
/// (`linker.ld` do [`cargo::link_kernel`] khai; `init/init.ld` là linker script user ở đây).
const WATCH: &[&str] = &[
    "init/init_user.S",
    "../../user/programs/shell_cmds.rs",
    "../../user/programs/shell_fs.rs",
    // **`KT-740` M3** — `shell.rs` client `term.vidl` + stub sinh `term`/`ns` (nợ WATCH sẵn).
    "../../user/programs/shell.rs",
    "../../lib/vifast-idl/src/generated_term.rs",
    "../../lib/vifast-idl/src/generated_ns.rs",
    "init/inv_user.S",
    "init/pager_common.rs",
    // **KT-472** — ba chương trình U-mode của ảnh sản phẩm `product-pager` (sửa ⇒ dựng lại ELF).
    "init/pager_demand_user.rs",
    // **`KT-711b`** — client B + một nguồn dữ liệu trang backend dùng chung với kernel.
    "init/pager_share_user.rs",
    "init/pager_page_common.rs",
    "init/pager_kill_user.rs",
    "init/pager_live_user.rs",
    "init/pager_client_common.rs",
    "init/pager_client_cd_common.rs",
    "init/fpu_user.S",
    "../../user/rt/lib.rs",
    "../../user/runtime/bump.rs",
    "../../user/runtime/lib.rs",
    "../../lib/vifast-abi/src/lib.rs",
    "../../lib/vifast-abi/src/generated.rs",
    // **`KT-423i`** — codec `conchan` nay ở `vifast-plat-common`, được `con_client_user.rs`
    // nhúng bằng `#[path]`; sửa codec phải dựng lại artefact U-mode.
    "../vifast-plat-common/src/conchan.rs",
    "../../lib/vifast-ring/src/lib.rs",
    "../../lib/vifast-idl/src/lib.rs",
    "../../lib/vifast-idl/src/generated.rs",
    "../../lib/vifast-idl/src/generated_pager.rs",
    "../../lib/vifast-vfs/src/lib.rs",
    "../../lib/vifast-vfs/src/cache.rs",
    "../../lib/vifast-vfs/src/core.rs",
    "../../lib/vifast-vfs/src/disk.rs",
    "../../lib/vifast-vfs/src/layout.rs",
    "../../lib/vifast-vfs/src/stats.rs",
    "../../lib/vifast-vfs/src/status.rs",
    "../../lib/vifast-fs/src/lib.rs",
    // **`KT-419e`** — `irq_mmio.elf` (U-mode Device `Untyped` MMIO `UART0`): nguồn duy nhất của
    // ảnh `ktest-irq`; chỉ ảnh đó nhận `--cfg rt_alloc` + nhánh build dưới đây. Shim `_start`
    // (`#[no_mangle]` phát qua macro của crate khác — xem đầu `irq_mmio_entry.rs`) đi kèm.
    "../../user/programs/irq_mmio.rs",
    "../../user/programs/irq_mmio_entry.rs",
    // **`KT-421c`** — `netsrv_qemu.elf` (driver `virtio-net` + ngăn xếp + `socket.vidl` U-mode).
    "../../user/programs/netsrv_qemu.rs",
    "../../user/netsrv/src/lib.rs",
    "../../user/netsrv/src/dev.rs",
    "../../user/netsrv/src/stack.rs",
    "../../user/netsrv/src/socket.rs",
    "../../user/netsrv/src/ns.rs",
    "../../user/pcidrv/lib.rs",
    "../../user/pcidrv/cap.rs",
    "../../user/pcidrv/claim.rs",
    "../../user/pcidrv/ecam.rs",
    "../../user/pcidrv/invoke.rs",
    "../../user/pcidrv/scan.rs",
    "../../user/pcidrv/bar.rs",
    "../../user/pcidrv/error.rs",
    "../../user/virtio-u/src/lib.rs",
    "../../user/virtio-u/src/bus.rs",
    "../../user/virtio-u/src/open.rs",
    "../../user/virtio-u/src/pool.rs",
    "../../lib/vifast-net/src/lib.rs",
    "../../lib/vifast-virtio/src/lib.rs",
    // **`KT-765`** — mọi tệp của `vifast-virtio` mà chương trình U-mode **dùng trực tiếp** phải
    // theo dõi: thiếu một tệp ⇒ sửa font/hàm vẽ **không** dựng lại ELF, và cổng đo **elf cũ**
    // trong khi báo xanh (đúng lỗi đã xảy ra ở T2 #73: `gpu_qemu.elf` vẫn 61.792 B sau `KT-757`).
    "../../lib/vifast-virtio/src/gpu.rs",
    "../../lib/vifast-virtio/src/glyph16_table.rs",
    "../../lib/vifast-virtio/src/glyph8x16_table.rs",
    "../../lib/vifast-virtio/src/glyph8x16.rs",
    "../../lib/vifast-virtio/src/gpu_console.rs",
    "../../lib/vifast-virtio/src/gpudev.rs",
    "../../lib/vifast-virtio/src/input.rs",
    "../../lib/vifast-virtio/src/inputdev.rs",
    "../../lib/vifast-virtio/src/rng.rs",
    "../../lib/vifast-virtio/src/rngdev.rs",
    "../../lib/vifast-virtio/src/dma.rs",
    "../../lib/vifast-virtio/src/mmio.rs",
    "../../lib/vifast-virtio/src/pcibus.rs",
    "../../lib/vifast-virtio/src/queue.rs",
    "../../lib/vifast-virtio/src/features.rs",
    "../../lib/vifast-virtio/src/pci.rs",
    "../../lib/vifast-virtio/src/blkdev.rs",
    "../../lib/vifast-virtio/src/netdev.rs",
    // **`KT-422c`** — `fs_qemu.elf` (driver `virtio-blk` + `vifast-fs` U-mode). Mọi tệp nguồn mà
    // ELF này link: chương trình + 3 crate dịch vụ + crate giao thức dùng chung.
    "../../user/programs/fs_qemu.rs",
    "../../user/fssrv/src/lib.rs",
    "../../user/fssrv/src/disk.rs",
    "../../user/fssrv/src/server.rs",
    "../../user/fssrv/src/status.rs",
    "../../user/fssrv/src/wire.rs",
    "../../user/fssrv/src/ns.rs",
    "../../user/blksrv/src/lib.rs",
    "../../lib/vifast-fs/src/lib.rs",
    "../../lib/vifast-fs/src/fs.rs",
    "../../lib/vifast-fs/src/dir.rs",
    "../../lib/vifast-fs/src/tx.rs",
    "../../lib/vifast-fs/src/consts.rs",
    "../../lib/vifast-idl/src/lib.rs",
    "../../lib/vifast-idl/src/generated.rs",
    // **`KT-423j`** — `rng_qemu.elf` (driver `virtio-rng` U-mode + cổng chất lượng entropy).
    "../../user/programs/rng_qemu.rs",
    // **`KT-424`** (`D2-274` R4) — `ns_layout.rs`: **bảng tên → ô cspace** dùng chung kernel ↔
    // U-mode (mọi chương trình `#[path]`-include đúng tệp này) ⇒ sửa bảng phải dựng lại ELF.
    "../vifast-plat-common/src/ns_layout.rs",
    // **`KT-424`** (W10c) — hai **ứng dụng U-mode** của ảnh sản phẩm: `vishell.elf` (shell +
    // ViScript gọn, `KT-424b`) và `u1b-demo.elf` (PAL `sys::pal::vifast`, `KT-424c`). Chúng là
    // **ảnh con `exec`** nạp từ đĩa FS — không nhúng vào kernel, không đốt khe `Untyped`.
    "../../user/vishell/src/lib.rs",
    "../../user/vishell/src/error.rs",
    "../../user/vishell/src/interp.rs",
    "../../user/vishell/src/lexer.rs",
    "../../user/vishell/src/num.rs",
    "../../user/vishell/src/parser.rs",
    "../../user/vishell/src/vars.rs",
    "../../user/vishell/src/wire.rs",
    "../../user/vishell/src/bin/vishell.rs",
    "../../user/u1b-std/src/lib.rs",
    "../../user/u1b-std/src/alloc.rs",
    "../../user/u1b-std/src/clock.rs",
    "../../user/u1b-std/src/fs.rs",
    "../../user/u1b-std/src/page.rs",
    "../../user/u1b-std/src/stdout.rs",
    "../../user/u1b-std/src/thread.rs",
    "../../user/u1b-std/src/bin/u1b-demo.rs",
    "../../lib/vifast-alloc/src/lib.rs",
    "../../user/rngsrv/src/lib.rs",
    "../../user/rngsrv/src/dev.rs",
    "../../user/rngsrv/src/wire.rs",
    // **`KT-435b`** — `gpukey_qemu.elf` (GPU + bàn phím trong **một** tiến trình U-mode): chương
    // trình + hai crate dịch vụ mà nó link. Trước bản vá `gpusrv`/`inputsrv` **không** nằm trong
    // danh sách theo dõi ⇒ sửa driver không dựng lại ELF (đã thành lỗi thật khi ảnh gộp link cả
    // hai crate).
    "../../user/programs/gpukey_qemu.rs",
    "../../user/gpusrv/src/lib.rs",
    "../../user/gpusrv/src/dev.rs",
    "../../user/gpusrv/src/term.rs",
    "../../user/gpusrv/src/render.rs",
    "../../lib/vifast-ui-proto/src/lib.rs",
    "../../user/inputsrv/src/lib.rs",
    "../../user/inputsrv/src/dev.rs",
    "../../user/inputsrv/src/drv.rs",
    "../../user/inputsrv/src/term.rs",
    // **`KT-825`** (`DM-02`) — `termsrv_qemu.elf` (tiến trình U-mode thứ 7, ô 6) + lõi
    // `vifast-termsrv` (`KT-814`) mà nó link: sửa nguồn ⇒ dựng lại ELF.
    "../../user/programs/termsrv_qemu.rs",
    "../../user/termsrv/src/lib.rs",
    "init/init.ld",
    // **`KT-451`** — `iommu_user.elf` (ảnh `ktest-iommu-user`): chương trình + shim `_start` có
    // tham số `a0`; sửa hai tệp này phải dựng lại artefact U-mode.
    "init/iommu_user.rs",
    "init/iommu_arg_entry.rs",
    // **`KT-440`** — linker script riêng của `namesrv_qemu.elf` (gộp `.text`+`.rodata`); sửa nó
    // phải dựng lại artefact.
    "init/init_namesrv.ld",
];

/// Chương trình U-mode có nguồn trong `init/` của **ảnh này** (liên kết bằng `init/init.ld`).
const INIT_PROGRAMS: &[Program<'_>] = &[
    Program::new("init_user.rs", "init.elf", 0),
    Program::new("child_user.rs", "child.elf", SET_SHIM),
    Program::new("inv_user.rs", "inv.elf", SET_SHIM),
    // KT-67b: **hai tiến trình riêng** — memsrv (A) chuyển cap Frame, client (B) nhận + map.
    Program::new("memsrv_user.rs", "memsrv.elf", SET_SHIM),
    Program::new("client_user.rs", "client.elf", SET_SHIM),
    // KT-68: **capalloc** — server cấp/thu hồi cap + client dùng cap.
    Program::new("capa_server_user.rs", "capa_server.elf", SET_SHIM),
    Program::new("capa_client_user.rs", "capa_client.elf", SET_SHIM),
    // KT-69: hai tiến trình ring trên **một** Frame chuyển qua cap, dùng stub IDL sinh từ `.vidl`.
    Program::new("ring_server_user.rs", "ring_server.elf", SET_ALL),
    Program::new("ring_client_user.rs", "ring_client.elf", SET_ALL),
    Program::new("con_client_user.rs", "con_client.elf", SET_CON),
    // KT-74: **bốn** ảnh `exec` — A/B/C in marker + `Exit` riêng để `exec(path)` phải nạp ELF
    // **khác** thật; D **không** `SetTls` (ca "TLS reset sau exec").
    Program::new("exec_a_user.rs", "exec_a.elf", SET_ABI),
    Program::new("exec_b_user.rs", "exec_b.elf", SET_SHIM),
    Program::new("exec_c_user.rs", "exec_c.elf", SET_SHIM),
    Program::new("exec_d_user.rs", "exec_d.elf", SET_SHIM),
    // KT-70 + KT-157: pager server (page cache + LRU) và **bốn** client.
    Program::new("pager_server_user.rs", "pager_server.elf", SET_ALL),
    Program::new("pager_client_a_user.rs", "pager_client_a.elf", SET_ALL),
    Program::new("pager_client_b_user.rs", "pager_client_b.elf", SET_ALL),
    Program::new("pager_client_c_user.rs", "pager_client_c.elf", SET_ALL),
    Program::new("pager_client_d_user.rs", "pager_client_d.elf", SET_ALL),
    // KT-280 (D2-210): client `Call` chặn + server `Recv`/`Reply` (KT-309: cap qua IPC buffer).
    Program::new("ipc_client_user.rs", "ipc_client.elf", SET_ABI),
    Program::new("ipc_server_user.rs", "ipc_server.elf", SET_ABI),
    // KT-281 (D2-210, N1 phần 3): net server U-mode — driver mạng ở kernel, server không chạm
    // thiết bị, nên chỉ shim ABI.
    Program::new("netcli_user.rs", "netcli.elf", SET_SHIM),
    Program::new("netsrv_user.rs", "netsrv.elf", SET_SHIM),
    // KT-418: nạp `f0..f31` mẫu riêng, `Yield` 8 lần, kiểm lại **toàn bộ** 32 thanh ghi.
    Program::new("fpu_user.rs", "fpu.elf", SET_SHIM),
    // **KT-472** (`D2-321` Tường #3) — ba chương trình của ảnh sản phẩm `product-pager`:
    // demand page fault thật (a), đọc NULL bị kết liễu (b), và tác vụ sống sót sau ca kill.
    // Chỉ shim ABI (không ring/IDL/FS): chúng chỉ chạm bộ nhớ của chính mình + `Yield`/`Exit`.
    Program::new("pager_demand_user.rs", "pager_demand.elf", SET_SHIM),
    // **`KT-711b`** (`C6`) — client B demand-fault **cùng** VA/Frame PA với client A (lượt hit).
    Program::new("pager_share_user.rs", "pager_share.elf", SET_SHIM),
    Program::new("pager_kill_user.rs", "pager_kill.elf", SET_SHIM),
    Program::new("pager_live_user.rs", "pager_live.elf", SET_SHIM),
];

fn main() {
    let dir = std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR");
    // **KT-86** (D2-125.3): danh tính bản dựng (`git rev` 12 hex + cờ dirty) — một nguồn cho cả
    // ba arch, xem `vifast_kbuild::identity`.
    identity::build_identity(&dir, "vifast-kbin-riscv64");
    cargo::link_kernel(&dir, &[]);
    cargo::rerun_if_changed(WATCH);
    // **`KT-449`** — `profile-general` đổi `--cfg` của `netsrv_qemu.elf` (nhánh daemon) ⇒ build
    // script **phải** chạy lại khi feature lật, nếu không artefact cũ được nhúng (KT-76).
    cargo::rerun_if_features(&["PROFILE_GENERAL", "TERM_SRV", "TERM_SLOT_RED"]);

    // Chỉ ảnh test/sản phẩm mới cần ELF user; ảnh tối giản (feature off) không sinh/không nhúng.
    if !cargo::feature("USER") || !cargo::target_is(TARGET) {
        return;
    }
    let dir = Path::new(&dir);
    build_artefacts(dir, &dir.join("init"));
}

/// Đặc tả một lượt dựng: mọi trường cố định của ảnh này, chỉ `sets`/`programs`/`src_dir`/`extra`
/// đổi theo lượt — linker script và cờ arch giữ nguyên một chỗ.
fn spec<'a>(
    dir: &'a Path,
    script: &'a Path,
    src_dir: &'a Path,
    sets: &'a [&'a [(&'a str, &'a Path)]],
    programs: &'a [Program<'a>],
    extra: &'a [&'a str],
) -> Build<'a> {
    Build {
        target: TARGET,
        cwd: dir,
        src_dir,
        link: Link::Fixed(script),
        extra,
        link_args: &LINK_ARGS,
        sets,
        programs,
    }
}

/// Dựng `rlib` của shim + các lib dùng chung, rồi các lượt [`user::build`] của arch này.
fn build_artefacts(dir: &Path, init_dir: &Path) {
    let programs_dir = dir.join("../../user/programs");
    let init_ld = init_dir.join("init.ld");
    // KT-69/70/73: `rlib` `no_std` cho chương trình U-mode — hằng ABI sinh từ spec + stub IDL sinh
    // từ `.vidl` + ring (Acquire/Release, không unsafe), biên dịch thẳng cho riscv64 ở đây (cùng
    // toolchain, không cargo lồng). Pager dùng lại `vifast_fs::BlockDev`; codec `conchan` của
    // `vifast-virtio` là **cùng** crate kernel dùng.
    let libs = user::rlibs(
        dir,
        TARGET,
        &[
            Rlib::new("vifast_user_abi", "../../user/runtime/lib.rs", &[]),
            Rlib::new("vifast_abi", "../../lib/vifast-abi/src/lib.rs", &[]),
            Rlib::new("vifast_fs", "../../lib/vifast-fs/src/lib.rs", &[]),
            Rlib::new("vifast_ring", "../../lib/vifast-ring/src/lib.rs", &[]),
            Rlib::new("vifast_idl", "../../lib/vifast-idl/src/lib.rs", &[]),
            Rlib::new("vifast_virtio", "../../lib/vifast-virtio/src/lib.rs", &[]),
            Rlib::new(
                "vifast_vfs",
                "../../lib/vifast-vfs/src/lib.rs",
                &[("vifast_fs", 2), ("vifast_abi", 1)],
            ),
        ],
    );
    let p = |i: usize| libs[i].as_path();
    let shim = [("vifast_user_abi", p(0))];
    let shim_abi = [("vifast_user_abi", p(0)), ("vifast_abi", p(1))];
    let shim_all = [
        ("vifast_user_abi", p(0)),
        ("vifast_abi", p(1)),
        ("vifast_ring", p(3)),
        ("vifast_idl", p(4)),
        ("vifast_vfs", p(6)),
        ("vifast_fs", p(2)),
    ];
    // KT-73: shell đọc **byte thật** từ ring UART → `vifast_ring` + codec `conchan`; consumer
    // ring dùng đúng ba `rlib` đó (`shim_con`).
    let shim_con = [
        ("vifast_user_abi", p(0)),
        ("vifast_ring", p(3)),
        ("vifast_virtio", p(5)),
    ];
    // **`KT-740` M3** — shell client `term.vidl`: thêm `vifast_idl` (stub sinh, D2-11).
    let shim_shell_term = [
        ("vifast_user_abi", p(0)),
        ("vifast_ring", p(3)),
        ("vifast_virtio", p(5)),
        ("vifast_idl", p(4)),
    ];
    let sets: [&[(&str, &Path)]; 7] = [
        &[],
        &shim,
        &shim_all,
        &shim_con,
        &shim_con,
        &shim_abi,
        &shim_shell_term,
    ];

    // 1) chương trình U-mode trong `init/` của ảnh này.
    user::build(&spec(dir, &init_ld, init_dir, &sets, INIT_PROGRAMS, &[]));
    // **`KT-474b`** (`D2-323` Đợt 3b) — **ca pager của ảnh `product-general`**: ứng dụng U-mode
    // `pager_kill.elf` (`KT-472`, đọc `NULL` ⇒ fault) được seed lên **đĩa FS** để shell U-mode
    // `run /pager_kill.elf` — đúng đường `exec` thật. Chỉ ảnh General xuất ra `user-elfs/` (đường
    // xác định cho runner host, `KT-347`); các ảnh khác không đổi một byte `user-elfs/`.
    if cargo::feature("PROFILE_GENERAL") {
        compile::export_user_elf("pager_kill.elf");
    }
    // 2) `procsrv` + `shell` — **cùng nguồn** `v2/user/programs/` với aarch64 (D2-233 mục 3).
    // **KT-77c** — `shell_fs`/`shell_exec`: mỗi năng lực một `--cfg` để ảnh test/ca âm giữ
    // nguyên từng byte (`help cmds=6`); `shell_net` đã chết ở `KT-421c` (netsrv U-mode).
    let mut shell_args = cargo::cfgs(&[
        ("shell_fs", Some(cargo::feature("PRODUCT_FS"))),
        ("shell_exec", Some(cargo::feature("PRODUCT_EXEC"))),
        // **`KT-474c`** (`D2-327`) — shell chờ UART RX bằng `Notification` (kernel phát
        // `notification_signal` ngoài handler). Chỉ ảnh `profile-general` cấp cap ô 44 ⇒ ảnh
        // Mission (`product-all`) dựng **không** cfg này: shell.elf của Mission **0 đổi byte**.
        ("shell_uart_ntfn", Some(cargo::feature("PROFILE_GENERAL"))),
    ]);
    // **`KT-740` M3** (`D2-373`) — shell **client `term.vidl`** (ô 53 + buffer IPC ô 51)
    // **chỉ** ảnh `term-srv`; tắt ⇒ cờ rustc của shell Mission **giữ nguyên từng mục**.
    if cargo::feature("TERM_SRV") {
        shell_args.push("--check-cfg=cfg(shell_termsrv)".to_string());
        shell_args.push("--cfg".to_string());
        shell_args.push("shell_termsrv".to_string());
    }
    let shell_args: Vec<&str> = shell_args.iter().map(String::as_str).collect();
    let shell_set = if cargo::feature("TERM_SRV") {
        SET_SHELL_TERM
    } else {
        SET_SHELL
    };
    // **`KT-826`** (`DM-13`) — `procsrv_kill_ack` chỉ ảnh `profile-general` (Mission 0 đổi ELF).
    let procsrv_args_v =
        cargo::cfgs(&[("procsrv_kill_ack", Some(cargo::feature("PROFILE_GENERAL")))]);
    let procsrv_args: Vec<&str> = procsrv_args_v.iter().map(String::as_str).collect();
    let shared = [
        Program::new("procsrv.rs", "procsrv.elf", SET_SHIM).with(&procsrv_args),
        Program::new("shell.rs", "shell.elf", shell_set).with(&shell_args),
    ];
    user::build(&spec(dir, &init_ld, &programs_dir, &sets, &shared, &[]));

    // 3) **KT-342**: ảnh đích của `run /hello.elf` (product-exec) và net server U-mode của ảnh
    // sản phẩm (product-net). Chỉ build khi feature tương ứng **bật** ⇒ các ảnh khác không đổi
    // một byte `OUT_DIR` nào (D2-109/D2-111: không thêm đường cho ảnh cũ).
    if cargo::feature("PRODUCT_EXEC") {
        // **KT-347 (U1a)** — `vifast-rt`: shim + rt biên dịch với `--cfg rt_alloc` (arena +
        // `GlobalAlloc`), rồi `u1a.elf` (PoC `Vec`/`String`/`println!`). Không ảnh nào khác nhận
        // `rt_alloc` ⇒ ELF `shell`/`hello`/`procsrv` không đổi byte.
        let rt_alloc = [
            "--cfg",
            "rt_alloc",
            "--check-cfg=cfg(rt_alloc)",
            "--check-cfg=cfg(test)",
        ];
        let rt = user::rlibs(
            dir,
            TARGET,
            &[
                Rlib::new("vifast_user_abi_rt", "../../user/runtime/lib.rs", &[]).with(&rt_alloc),
                Rlib::new(
                    "vifast_rt",
                    "../../user/rt/lib.rs",
                    &[("vifast_user_abi", 0)],
                )
                .with(&rt_alloc),
            ],
        );
        let rt_set = [
            ("vifast_rt", rt[1].as_path()),
            ("vifast_user_abi", rt[0].as_path()),
        ];
        // **`KT-420e`** (`D2-274` §2 Q3) — `vifast_pcidrv`: thư viện PCI U-mode, biên dịch **trong**
        // lượt này với `--cfg feature="mmio"` (adapter `Ecam` trên `MmioRegion`) + `rt_alloc`
        // (cùng `rlib` shim của `rt`), `--extern` ba crate nó khai trong `Cargo.toml`.
        let pcidrv_cfgs = [
            "--cfg",
            "rt_alloc",
            "--cfg",
            "feature=\"mmio\"",
            "--check-cfg=cfg(rt_alloc)",
            "--check-cfg=cfg(feature, values(\"mmio\"))",
            "--check-cfg=cfg(test)",
        ];
        let pcidrv = compile::compile_rlib(
            TARGET,
            "vifast_pcidrv",
            &dir.join("../../user/pcidrv/lib.rs"),
            &[
                ("vifast_user_abi", rt[0].as_path()),
                ("vifast_abi", p(1)),
                ("vifast_virtio", p(5)),
            ],
            &pcidrv_cfgs,
        );
        let probe_set = [
            ("vifast_user_abi", rt[0].as_path()),
            ("vifast_rt", rt[1].as_path()),
            ("vifast_abi", p(1)),
            ("vifast_pcidrv", pcidrv.as_path()),
        ];
        let exec_sets: [&[(&str, &Path)]; 3] = [&shim, &rt_set, &probe_set];
        let execs = [
            Program::new("hello.rs", "hello.elf", 0),
            Program::new("u1a.rs", "u1a.elf", 1).with(&rt_alloc),
            // **`KT-420e`** — probe PCI (1 `pv_need` của ảnh sản phẩm; `forbid(unsafe_code)`).
            Program::new("pci_probe.rs", "pci_probe.elf", 2).with(&rt_alloc),
            // **`KT-826`** (`DM-13`) — `/spin.elf`: con sống vô hạn cho `spawn.sh` (`ps`/`kill`).
            Program::new("spin.rs", "spin.elf", 0),
        ];
        user::build(&spec(dir, &init_ld, &programs_dir, &exec_sets, &execs, &[]));
        // Runner host seed đĩa FS bằng `vifast-fsutil` — xuất ELF ra đường dẫn **xác định** dưới
        // `target/<triple>/release/user-elfs/` (không phải OUT_DIR có hash).
        compile::export_user_elf("hello.elf");
        compile::export_user_elf("u1a.elf");
        compile::export_user_elf("spin.elf");
    }
    // **`KT-419e`** (`D2-273` PA (a)) — ảnh `ktest-irq`: **một** chương trình U-mode
    // `irq_mmio.elf` nhận Device `Untyped` phủ `UART0` từ rig kernel, tự `Retype(Frame, 12)` +
    // `Map(device=true, RW)` + đọc `LSR` (`MmioRegion`, `KT-420d`) và ca âm `DEVICE+EXEC`.
    //
    // Cùng khuôn `u1a` của `PRODUCT_EXEC`: shim + `vifast-rt` biên dịch với `--cfg rt_alloc`
    // (arena/`GlobalAlloc` + `MmioRegion`), `vifast_abi` dùng **chung** `rlib` của lượt dựng này
    // (không biên dịch crate `vifast-abi` lần hai). Chỉ ảnh `suite-irq` bật ⇒ 10 ảnh cũ **không
    // đổi một byte** `OUT_DIR` nào (D2-109/D2-111).
    if cargo::feature("SUITE_IRQ") {
        let rt_alloc = [
            "--cfg",
            "rt_alloc",
            "--check-cfg=cfg(rt_alloc)",
            "--check-cfg=cfg(test)",
        ];
        let rt = user::rlibs(
            dir,
            TARGET,
            &[
                Rlib::new("vifast_user_abi_rt", "../../user/runtime/lib.rs", &[]).with(&rt_alloc),
                Rlib::new(
                    "vifast_rt",
                    "../../user/rt/lib.rs",
                    &[("vifast_user_abi", 0)],
                )
                .with(&rt_alloc),
                // Shim `_start`: `#[no_mangle]` là thuộc tính unsafe nên phải phát ra từ **crate
                // khác** thì `irq_mmio.rs` mới giữ được `#![forbid(unsafe_code)]` cấp crate.
                Rlib::new(
                    "vifast_irq_entry",
                    "../../user/programs/irq_mmio_entry.rs",
                    &[],
                ),
            ],
        );
        let irq_set = [
            ("vifast_user_abi", rt[0].as_path()),
            ("vifast_rt", rt[1].as_path()),
            ("vifast_abi", p(1)),
            ("vifast_irq_entry", rt[2].as_path()),
        ];
        let irq_sets: [&[(&str, &Path)]; 1] = [&irq_set];
        let irq = [Program::new("irq_mmio.rs", "irq_mmio.elf", 0).with(&rt_alloc)];
        user::build(&spec(dir, &init_ld, &programs_dir, &irq_sets, &irq, &[]));
    }
    // **`KT-451`** (`D2-314` Đợt 3, đóng nợ `F4` PA (a) `D2-275` §2) — ảnh
    // **`ktest-iommu-user`**: **một** chương trình U-mode `iommu_user.elf` gọi bốn syscall IOMMU
    // (`IOSpace.Attach` → `Frame.MapIo` → `IOSpace.Flush` → `Frame.UnmapIo`) trên **cùng** driver
    // `virtio-iommu` mà `ktest-iommu` chạm từ rig kernel. Rig truyền **BDF** của `virtio-rng` qua
    // `a0` (`user::enter(loaded, bdf)`), nên shim `_start` nhận **một** tham số `u64`
    // (`init/iommu_arg_entry.rs`, cùng khuôn `KT-419e`). Chỉ ảnh này bật ⇒ 11 ảnh cũ **không đổi
    // một byte** `OUT_DIR` nào (`D2-109`/`D2-111`).
    if cargo::feature("SUITE_IOMMU_USER") {
        // Shim `_start(a0)` **kiêm** `#[panic_handler]` duy nhất của chương trình (crate
        // `#![no_std]` cần đúng một handler — `D2-05`); nhờ vậy chương trình **không** kéo
        // `vifast-rt`/`alloc`/`GlobalAlloc` (nó không cấp phát) — cùng khuôn `KT-419e` nhưng
        // không cần `--cfg rt_alloc`.
        let extra = user::rlibs(
            dir,
            TARGET,
            &[
                Rlib::new("vifast_user_abi", "../../user/runtime/lib.rs", &[]),
                Rlib::new(
                    "vifast_iommu_entry",
                    "init/iommu_arg_entry.rs",
                    &[("vifast_user_abi", 0)],
                ),
            ],
        );
        let iommu_set = [
            ("vifast_user_abi", extra[0].as_path()),
            ("vifast_abi", p(1)),
            ("vifast_iommu_entry", extra[1].as_path()),
        ];
        let iommu_sets: [&[(&str, &Path)]; 1] = [&iommu_set];
        let iommu = [Program::new("iommu_user.rs", "iommu_user.elf", 0)];
        user::build(&spec(dir, &init_ld, init_dir, &iommu_sets, &iommu, &[]));
    }
    // **`KT-421c`** (`D2-271` mục 3) — **cutover Net**: `netsrv` chạy **driver thật ở U-mode**
    // trên ảnh sản phẩm. Chương trình `netsrv_qemu.elf` link `vifast-netsrv` (driver + ngăn xếp
    // `vifast-net` + server `socket.vidl`) qua `vifast-virtio-u`/`vifast-pcidrv`; kernel chỉ còn
    // **cấp cap boot** (`proc_netsrv.rs`) + **gán BAR** (`plat-riscv64::pci`). Toàn bộ chuỗi `rlib`
    // dựng trong **một** lượt (thứ tự = thứ tự phụ thuộc, như `Rlib` yêu cầu).
    if cargo::feature("PRODUCT_NET") {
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
        // **`KT-421c`** — ảnh `netsrv_qemu.elf` phải **nhỏ** để vừa **64 slot mapping** của VM
        // (`MAX_MAPPINGS`, bất biến `Machine`): ảnh ~86 KiB = 23 trang + stack + IPC đẩy tổng
        // mapping sống tới 60, rồi `Tcb.Exec` của shell (`run /hello.elf`) cần thêm ~13 ⇒
        // `Obj(NotEnoughMemory)` = `# product exec: err=3`. `-C opt-level=z` + `panic=abort` +
        // `strip` chỉ ảnh hưởng **kích thước**, không đổi ngữ nghĩa.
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
        let net_libs = user::rlibs(
            dir,
            TARGET,
            &[
                Rlib::new("vifast_user_abi", "../../user/runtime/lib.rs", &[])
                    .with(&rt_alloc_small),
                Rlib::new("vifast_abi", "../../lib/vifast-abi/src/lib.rs", &[]).with(&empty_small),
                Rlib::new("vifast_net", "../../lib/vifast-net/src/lib.rs", &[]).with(&empty_small),
                Rlib::new("vifast_idl", "../../lib/vifast-idl/src/lib.rs", &[]).with(&empty_small),
                Rlib::new("vifast_virtio", "../../lib/vifast-virtio/src/lib.rs", &[])
                    .with(&empty_small),
                Rlib::new(
                    "vifast_virtio_u",
                    "../../user/virtio-u/src/lib.rs",
                    &[("vifast_user_abi", 0), ("vifast_virtio", 4)],
                )
                .with(&virtio_u_small),
                Rlib::new(
                    "vifast_pcidrv",
                    "../../user/pcidrv/lib.rs",
                    &[
                        ("vifast_user_abi", 0),
                        ("vifast_abi", 1),
                        ("vifast_virtio", 4),
                    ],
                )
                .with(&mmio_small),
                Rlib::new(
                    "vifast_netsrv",
                    "../../user/netsrv/src/lib.rs",
                    &[
                        ("vifast_user_abi", 0),
                        ("vifast_abi", 1),
                        ("vifast_net", 2),
                        ("vifast_idl", 3),
                        ("vifast_virtio", 4),
                        ("vifast_virtio_u", 5),
                        ("vifast_pcidrv", 6),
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
        let net_set = [
            ("vifast_user_abi", net_libs[0].as_path()),
            ("vifast_abi", net_libs[1].as_path()),
            ("vifast_net", net_libs[2].as_path()),
            ("vifast_idl", net_libs[3].as_path()),
            ("vifast_pcidrv", net_libs[6].as_path()),
            ("vifast_netsrv", net_libs[7].as_path()),
            ("vifast_rt", net_libs[8].as_path()),
        ];
        let net_sets: [&[(&str, &Path)]; 1] = [&net_set];
        let mut net_small: Vec<&str> = rt_alloc.iter().chain(small.iter()).copied().collect();
        // **`KT-449`** (`D2-314`) — ảnh `product-general`: `netsrv` **không** `unregister`, **không**
        // `Exit` sau bring-up (phải sống đồng thời với `fs_qemu` để chứng minh mapping > 64).
        // Cùng một nguồn `netsrv_qemu.rs`; khác **một** `--cfg` build-time, không đổi ABI.
        if cargo::feature("PROFILE_GENERAL") {
            net_small.extend_from_slice(&[
                "--cfg",
                "vifast_netsrv_daemon",
                "--check-cfg=cfg(vifast_netsrv_daemon)",
            ]);
        }
        let net = [Program::new("netsrv_qemu.rs", "netsrv_qemu.elf", 0).with(&net_small)];
        user::build(&spec(dir, &init_ld, &programs_dir, &net_sets, &net, &[]));
    }
    // **`KT-422c`** (`D2-271` mục 3) — **cutover Blk/FS**: `fs_qemu` chạy **driver `virtio-blk` +
    // `vifast-fs` hoàn toàn ở U-mode** trên ảnh sản phẩm. Kernel chỉ còn **gán BAR**
    // (`proc_fs_srv::open`) + **cấp cap** (`proc_fs_srv::build`) + **chuyển lượt** (`proc_rt`).
    //
    // Chuỗi `rlib` dựng trong **một** lượt (thứ tự = thứ tự phụ thuộc, như `Rlib` yêu cầu):
    // shim ABI → `vifast-abi`/`vifast-fs`/`vifast-idl`/`vifast-virtio` → adapter U-mode
    // (`virtio-u`, `pcidrv`) → hai crate dịch vụ (`fssrv`, `blksrv`) → `vifast-rt`.
    if cargo::feature("PRODUCT_FS") {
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
        // Kích thước: ảnh chia **64 slot mapping** của VM (`MAX_MAPPINGS`) với shell/procsrv —
        // cùng lý do `KT-421c` (`netsrv_qemu.elf`): `-C opt-level=z` + `panic=abort` + `strip`.
        let small = [
            "-C",
            "opt-level=z",
            "-C",
            "codegen-units=1",
            "-C",
            "panic=abort",
            // **`KT-440`** — `embed-bitcode` ở **rlib** + `lto=fat` ở bước link (dưới) là điều
            // kiện để LTO thật chạy: thiếu bitcode thì rustc bỏ LTO và ảnh phình lại.
            "-C",
            "embed-bitcode=yes",
        ];
        let rt_alloc_small: Vec<&str> = rt_alloc.iter().chain(small.iter()).copied().collect();
        let virtio_u_small: Vec<&str> = virtio_u_cfgs.iter().chain(small.iter()).copied().collect();
        let mmio_small: Vec<&str> = mmio_cfgs.iter().chain(small.iter()).copied().collect();
        let empty_small: Vec<&str> = small.to_vec();
        let fs_libs = user::rlibs(
            dir,
            TARGET,
            &[
                Rlib::new("vifast_user_abi", "../../user/runtime/lib.rs", &[])
                    .with(&rt_alloc_small),
                Rlib::new("vifast_abi", "../../lib/vifast-abi/src/lib.rs", &[]).with(&empty_small),
                Rlib::new("vifast_fs", "../../lib/vifast-fs/src/lib.rs", &[]).with(&empty_small),
                Rlib::new("vifast_idl", "../../lib/vifast-idl/src/lib.rs", &[]).with(&empty_small),
                Rlib::new("vifast_virtio", "../../lib/vifast-virtio/src/lib.rs", &[])
                    .with(&empty_small),
                Rlib::new(
                    "vifast_virtio_u",
                    "../../user/virtio-u/src/lib.rs",
                    &[("vifast_user_abi", 0), ("vifast_virtio", 4)],
                )
                .with(&virtio_u_small),
                Rlib::new(
                    "vifast_pcidrv",
                    "../../user/pcidrv/lib.rs",
                    &[
                        ("vifast_user_abi", 0),
                        ("vifast_abi", 1),
                        ("vifast_virtio", 4),
                    ],
                )
                .with(&mmio_small),
                Rlib::new(
                    "vifast_fssrv",
                    "../../user/fssrv/src/lib.rs",
                    &[("vifast_abi", 1), ("vifast_fs", 2), ("vifast_idl", 3)],
                )
                .with(&empty_small),
                Rlib::new(
                    "vifast_blksrv",
                    "../../user/blksrv/src/lib.rs",
                    &[
                        ("vifast_user_abi", 0),
                        ("vifast_abi", 1),
                        ("vifast_virtio", 4),
                        ("vifast_virtio_u", 5),
                        ("vifast_pcidrv", 6),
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
        let fs_set = [
            ("vifast_user_abi", fs_libs[0].as_path()),
            ("vifast_abi", fs_libs[1].as_path()),
            ("vifast_fs", fs_libs[2].as_path()),
            ("vifast_idl", fs_libs[3].as_path()),
            ("vifast_pcidrv", fs_libs[6].as_path()),
            ("vifast_fssrv", fs_libs[7].as_path()),
            ("vifast_blksrv", fs_libs[8].as_path()),
            ("vifast_rt", fs_libs[9].as_path()),
        ];
        let fs_sets: [&[(&str, &Path)]; 1] = [&fs_set];
        // **`KT-440`** — LTO fat cho `fs_qemu` (đo được 96.600 B → 84.312 B, **26 → 23 trang**
        // ảnh) ⇒ nhả 3 ô `MAX_MAPPINGS` cho ảnh `exec`. Chỉ đổi **kích thước**, không đổi ngữ
        // nghĩa; không nới hằng nào.
        let fs_link = [
            "-C",
            "lto=fat",
            "-C",
            "opt-level=z",
            "-C",
            "codegen-units=1",
            "-C",
            "embed-bitcode=yes",
        ];
        let fs_small: Vec<&str> = rt_alloc.iter().chain(fs_link.iter()).copied().collect();
        // **`KT-474b`** (Đợt 3b `D2-323`) — **đường ngắt khối** chỉ bật ở ảnh `product-general`
        // (`PROFILE_GENERAL`): ảnh Mission `product-all` giữ **nguyên byte** hành vi cũ (poll),
        // đúng luật không đổi ngữ nghĩa ảnh đang xanh vì một tính năng của ảnh khác.
        let blk_irq_args = cargo::cfgs(&[("blk_irq", Some(cargo::feature("PROFILE_GENERAL")))]);
        let mut fs_args: Vec<&str> = fs_small.clone();
        fs_args.extend(blk_irq_args.iter().map(String::as_str));
        let fs = [Program::new("fs_qemu.rs", "fs_qemu.elf", 0).with(&fs_args)];
        user::build(&spec(dir, &init_ld, &programs_dir, &fs_sets, &fs, &[]));
    }
    // **`KT-425`** (`D2-280`) — **`namesrv` U-mode**: tiến trình **độc lập** phục vụ
    // `spec/protocols/ns.vidl` (`register`/`lookup`/`unregister`). Kernel chỉ cấp cap
    // (`proc_namesrv`) + chuyển lượt; bảng tên/`handle` nằm ở `vifast-namesrv` (host test) +
    // `namesrv_qemu.rs`. **Không** `rt_alloc` (chương trình không cấp phát) + **không** có
    // `.data`/`.bss` ⇒ **`KT-440`** liên kết bằng `init/init_namesrv.ld` (gộp `.text`+`.rodata`
    // một segment `R-X`): ELF 19.184 -> 16.304 B, **4 -> 3 trang** ảnh (`MAX_MAPPINGS = 64`).
    if cargo::feature("PRODUCT_FS") {
        let small = [
            "-C",
            "opt-level=z",
            "-C",
            "codegen-units=1",
            "-C",
            "panic=abort",
        ];
        let empty_small: Vec<&str> = small.to_vec();
        let namesrv_libs = user::rlibs(
            dir,
            TARGET,
            &[
                Rlib::new("vifast_user_abi", "../../user/runtime/lib.rs", &[]).with(&empty_small),
                Rlib::new("vifast_idl", "../../lib/vifast-idl/src/lib.rs", &[]).with(&empty_small),
                Rlib::new(
                    "vifast_namesrv",
                    "../../user/namesrv/lib.rs",
                    &[("vifast_idl", 1)],
                )
                .with(&empty_small),
            ],
        );
        let namesrv_set = [
            ("vifast_user_abi", namesrv_libs[0].as_path()),
            ("vifast_idl", namesrv_libs[1].as_path()),
            ("vifast_namesrv", namesrv_libs[2].as_path()),
        ];
        let namesrv_sets: [&[(&str, &Path)]; 1] = [&namesrv_set];
        let namesrv = [Program::new("namesrv_qemu.rs", "namesrv_qemu.elf", 0).with(&empty_small)];
        // **`KT-440`** — script **riêng** [`init_namesrv.ld`]: ảnh không có `.data`/`.bss`, gộp
        // `.text` + `.rodata` vào một segment `R-X` ⇒ **3 trang** thay vì 4 (mỗi trang một ô
        // `MAX_MAPPINGS` của toàn ảnh). Không nới hằng; W^X giữ nguyên (segment **không ghi**).
        let namesrv_ld = init_dir.join("init_namesrv.ld");
        user::build(&spec(
            dir,
            &namesrv_ld,
            &programs_dir,
            &namesrv_sets,
            &namesrv,
            &[],
        ));
    }
    // **`KT-825`** (`DM-02`, Chặng U2) — **`termsrv_qemu.elf`**: tiến trình U-mode **thứ 7** (ô 6)
    // của ảnh bật `term-srv` (`product-general`, `MAX_PROCS = 12`): lõi `vifast-termsrv` (`KT-814`)
    // chạy trong U-mode + `ns.register("term")` qua stub `vifast-idl` (0 `rt_alloc`, cùng cờ
    // `opt-level=z`/`panic=abort`). Ảnh ca đỏ-trước `term-slot-red` nhúng **cùng** ELF để loader
    // từ chối ô 6 trên bảng 6 ô (`MAX_PROCS = 6`). Ảnh `product-all` (Mission) và `product-smp`
    // **không** bật hai feature này ⇒ 0 artefact/0 đổi đường cũ.
    if cargo::feature("TERM_SRV") || cargo::feature("TERM_SLOT_RED") {
        let small = [
            "-C",
            "opt-level=z",
            "-C",
            "codegen-units=1",
            "-C",
            "panic=abort",
        ];
        let empty_small: Vec<&str> = small.to_vec();
        let term_libs = user::rlibs(
            dir,
            TARGET,
            &[
                Rlib::new("vifast_user_abi", "../../user/runtime/lib.rs", &[]).with(&empty_small),
                Rlib::new("vifast_idl", "../../lib/vifast-idl/src/lib.rs", &[]).with(&empty_small),
                Rlib::new(
                    "vifast_termsrv",
                    "../../user/termsrv/src/lib.rs",
                    &[("vifast_idl", 1)],
                )
                .with(&empty_small),
                // **`KT-740` M3** — consumer ring UART (`VA_CON_RING`): `vifast_ring` +
                // `vifast_virtio::conchan` (cùng `rlib`/cờ `opt-level=z` như các lib trên).
                Rlib::new("vifast_ring", "../../lib/vifast-ring/src/lib.rs", &[])
                    .with(&empty_small),
                Rlib::new("vifast_virtio", "../../lib/vifast-virtio/src/lib.rs", &[])
                    .with(&empty_small),
            ],
        );
        let term_set = [
            ("vifast_user_abi", term_libs[0].as_path()),
            ("vifast_idl", term_libs[1].as_path()),
            ("vifast_termsrv", term_libs[2].as_path()),
            ("vifast_ring", term_libs[3].as_path()),
            ("vifast_virtio", term_libs[4].as_path()),
        ];
        let term_sets: [&[(&str, &Path)]; 1] = [&term_set];
        let term = [Program::new("termsrv_qemu.rs", "termsrv_qemu.elf", 0).with(&empty_small)];
        user::build(&spec(dir, &init_ld, &programs_dir, &term_sets, &term, &[]));
    }
    // **`KT-423j`** (`D2-271` cutover #3) — **entropy U-mode**: `rng_qemu` chạy **driver
    // `virtio-rng` hoàn toàn ở U-mode** trên ảnh sản phẩm. Kernel chỉ còn **gán BAR**
    // (`proc_rng::open`) + **cấp cap boot** (`proc_rng::build`) + **chuyển lượt** (`proc_rt`);
    // bằng chứng là dòng `# rng: bytes=… distinct=… chi2=… ok=1` do chính U-mode in.
    //
    // Chuỗi `rlib` dựng trong **một** lượt (thứ tự = thứ tự phụ thuộc, như `Rlib` yêu cầu):
    // shim ABI → `vifast-abi`/`vifast-idl`/`vifast-virtio` → adapter U-mode (`virtio-u`,
    // `pcidrv`) → `rngsrv` → `vifast-rt`.
    if cargo::feature("PRODUCT_RNG") {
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
            TARGET,
            &[
                Rlib::new("vifast_user_abi", "../../user/runtime/lib.rs", &[])
                    .with(&rt_alloc_small),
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
        user::build(&spec(dir, &init_ld, &programs_dir, &rng_sets, &rng, &[]));
    }
    // **`KT-423j`** (`D2-271` cutover #3) — **bàn phím U-mode**: `input_qemu` chạy **driver
    // `virtio-keyboard` hoàn toàn ở U-mode (hai virtqueue `event`/`status`)** trên ảnh sản phẩm. Kernel chỉ còn **gán BAR**
    // (`proc_rng::open`) + **cấp cap boot** (`proc_rng::build`) + **chuyển lượt** (`proc_rt`);
    // bằng chứng là dòng `# input: key a code=30 ascii=0x61` do chính U-mode in.
    //
    // Chuỗi `rlib` dựng trong **một** lượt (thứ tự = thứ tự phụ thuộc, như `Rlib` yêu cầu):
    // shim ABI → `vifast-abi`/`vifast-idl`/`vifast-virtio` → adapter U-mode (`virtio-u`,
    // `pcidrv`) → `inputsrv` → `vifast-rt`.
    if cargo::feature("PRODUCT_INPUT") {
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
        let input_libs = user::rlibs(
            dir,
            TARGET,
            &[
                Rlib::new("vifast_user_abi", "../../user/runtime/lib.rs", &[])
                    .with(&rt_alloc_small),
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
                    "vifast_rt",
                    "../../user/rt/lib.rs",
                    &[("vifast_user_abi", 0)],
                )
                .with(&rt_alloc_small),
            ],
        );
        let input_set = [
            ("vifast_user_abi", input_libs[0].as_path()),
            ("vifast_abi", input_libs[1].as_path()),
            ("vifast_idl", input_libs[2].as_path()),
            // `input_qemu` gọi thẳng `vifast_virtio::input::{key_to_ascii, EV_KEY, EV_SYN}` để
            // in `ascii=0x61` **từ bảng chuyển mã của chuẩn** (một nguồn với driver, `D2-110A`).
            ("vifast_virtio", input_libs[3].as_path()),
            ("vifast_pcidrv", input_libs[5].as_path()),
            ("vifast_inputsrv", input_libs[6].as_path()),
            ("vifast_rt", input_libs[7].as_path()),
        ];
        let input_sets: [&[(&str, &Path)]; 1] = [&input_set];
        let input_small: Vec<&str> = rt_alloc.iter().chain(small.iter()).copied().collect();
        let input = [Program::new("input_qemu.rs", "input_qemu.elf", 0).with(&input_small)];
        user::build(&spec(
            dir,
            &init_ld,
            &programs_dir,
            &input_sets,
            &input,
            &[],
        ));
    }
    // **`KT-423j-b`** (`D2-271` cutover #3) — **GPU U-mode**: `gpu_qemu` chạy **driver
    // `virtio-gpu` 2D hoàn toàn ở U-mode** (controlq: `CREATE_2D` → `ATTACH_BACKING` →
    // `SET_SCANOUT` → `TRANSFER_TO_HOST_2D`/`RESOURCE_FLUSH`) trên ảnh sản phẩm. Kernel chỉ còn
    // **gán BAR** (`proc_gpu::open`) + **cấp cap** (`proc_gpu::build`, kể cả `Frame` DMA 2 MiB
    // dựng bằng `add_boot_frame`) + **chuyển lượt** (`proc_rt`); bằng chứng là dòng
    // `# gpu: create_2d ok scanout ok fill=… sha=… ok=1` do chính U-mode in, và ảnh PPM do
    // `gpu.sh` chụp (`screendump`) so bốn vùng màu.
    //
    // `gpusrv` **không** phụ thuộc `vifast-idl` ⇒ bộ `rlib` ngắn hơn bộ input một mục; mọi thứ
    // khác giữ **cùng** bộ cờ (`rt_alloc`/`mmio`/`fake`) và **cùng** mức tối ưu kích thước.
    if cargo::feature("PRODUCT_GPU") {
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
        // **`KT-771`** — **LTO fat** cho riêng ảnh `gpu_qemu` (`MAX_INIT_PAGES` đã kín):
        // tiền lệ block FS đo `96.600 → 84.312 B` (26 → 23 trang). `embed-bitcode` phải bật ở
        // **mọi** rlib tham gia link; `lto=fat` ở bước link (cờ cuối thắng).
        let lto = ["-C", "lto=fat", "-C", "embed-bitcode=yes"];
        let rt_alloc_lto: Vec<&str> = rt_alloc_small.iter().chain(lto.iter()).copied().collect();
        let virtio_u_lto: Vec<&str> = virtio_u_small.iter().chain(lto.iter()).copied().collect();
        let mmio_lto: Vec<&str> = mmio_small.iter().chain(lto.iter()).copied().collect();
        let empty_lto: Vec<&str> = empty_small.iter().chain(lto.iter()).copied().collect();
        let gpu_libs = user::rlibs(
            dir,
            TARGET,
            &[
                Rlib::new("vifast_user_abi", "../../user/runtime/lib.rs", &[]).with(&rt_alloc_lto),
                Rlib::new("vifast_abi", "../../lib/vifast-abi/src/lib.rs", &[]).with(&empty_lto),
                Rlib::new("vifast_virtio", "../../lib/vifast-virtio/src/lib.rs", &[])
                    .with(&empty_lto),
                Rlib::new(
                    "vifast_virtio_u",
                    "../../user/virtio-u/src/lib.rs",
                    &[("vifast_user_abi", 0), ("vifast_virtio", 2)],
                )
                .with(&virtio_u_lto),
                Rlib::new(
                    "vifast_pcidrv",
                    "../../user/pcidrv/lib.rs",
                    &[
                        ("vifast_user_abi", 0),
                        ("vifast_abi", 1),
                        ("vifast_virtio", 2),
                    ],
                )
                .with(&mmio_lto),
                // `KT-754`: `ui-proto` đứng **trước** `gpusrv` trong bảng (chỉ số extern = vị trí
                // tại thời điểm biên dịch — xem `user::rlibs`); renderer dùng cây Semantic UI.
                Rlib::new(
                    "vifast_ui_proto",
                    "../../lib/vifast-ui-proto/src/lib.rs",
                    &[],
                )
                .with(&empty_lto),
                Rlib::new(
                    "vifast_gpusrv",
                    "../../user/gpusrv/src/lib.rs",
                    &[
                        ("vifast_user_abi", 0),
                        ("vifast_abi", 1),
                        ("vifast_virtio", 2),
                        ("vifast_virtio_u", 3),
                        ("vifast_pcidrv", 4),
                        ("vifast_ui_proto", 5),
                    ],
                )
                .with(&rt_alloc_lto),
                Rlib::new(
                    "vifast_rt",
                    "../../user/rt/lib.rs",
                    &[("vifast_user_abi", 0)],
                )
                .with(&rt_alloc_lto),
            ],
        );
        let gpu_set = [
            ("vifast_user_abi", gpu_libs[0].as_path()),
            ("vifast_abi", gpu_libs[1].as_path()),
            // `gpu_qemu` gọi thẳng `vifast_virtio::dma::DmaPool` (tô framebuffer trong arena) và
            // `vifast_virtio::gpu::Rect` (rect toàn framebuffer) — một nguồn với driver.
            ("vifast_virtio", gpu_libs[2].as_path()),
            ("vifast_pcidrv", gpu_libs[4].as_path()),
            ("vifast_gpusrv", gpu_libs[6].as_path()),
            ("vifast_rt", gpu_libs[7].as_path()),
        ];
        let gpu_sets: [&[(&str, &Path)]; 1] = [&gpu_set];
        let gpu_small: Vec<&str> = rt_alloc_lto.to_vec();
        let gpu = [Program::new("gpu_qemu.rs", "gpu_qemu.elf", 0).with(&gpu_small)];
        user::build(&spec(dir, &init_ld, &programs_dir, &gpu_sets, &gpu, &[]));
    }
    // **`KT-435b`** — **ảnh gộp**: `gpukey_qemu` mở **cả** `virtio-gpu` **và** `virtio-keyboard`
    // trong **một** tiến trình U-mode (§ "Điều kiện" của task): kernel gán BAR GPU ở leaf 0,
    // BAR bàn phím ở leaf 1 và cấp **một** cspace (xem `proc_gpu::build_gpu_input`); chương trình
    // vẽ terminal rồi **echo** ký tự vừa gõ vào cùng framebuffer — chuỗi "phím → pixel" khép kín.
    //
    // # Vì sao lượt dựng này tách riêng (không gộp vào `product-gpu`/`product-input`)
    //
    // Ba ảnh kia là **một** thiết bị mỗi tiến trình (cửa sổ MMIO 1 leaf, `Frame` DMA 2 MiB);
    // ảnh gộp cần **hai** crate dịch vụ (`gpusrv` + `inputsrv`) trong cùng ELF ⇒ bộ `rlib` là
    // **hợp** của hai bộ, và bộ cờ vẫn đúng bộ đã đo (`rt_alloc`/`mmio`/`fake`, tối ưu kích thước).
    if cargo::feature("PRODUCT_GPU_INPUT") {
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
        let gi_libs = user::rlibs(
            dir,
            TARGET,
            &[
                Rlib::new("vifast_user_abi", "../../user/runtime/lib.rs", &[])
                    .with(&rt_alloc_small),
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
                // `KT-754`: `ui-proto` đứng **trước** `gpusrv` (chỉ số extern = vị trí trong bảng
                // tại thời điểm biên dịch — xem `user::rlibs`).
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
                        ("vifast_ui_proto", 7),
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
        let gi_set = [
            ("vifast_user_abi", gi_libs[0].as_path()),
            ("vifast_abi", gi_libs[1].as_path()),
            // `gpukey_qemu` dùng thẳng `vifast_virtio::{gpu::Rect, input::*}` — một nguồn với
            // hai driver (bảng chuyển mã phím + hình học 2D), không chép hằng.
            ("vifast_virtio", gi_libs[3].as_path()),
            ("vifast_pcidrv", gi_libs[5].as_path()),
            ("vifast_inputsrv", gi_libs[6].as_path()),
            ("vifast_gpusrv", gi_libs[8].as_path()),
            ("vifast_rt", gi_libs[9].as_path()),
        ];
        let gi_sets: [&[(&str, &Path)]; 1] = [&gi_set];
        let gi_small: Vec<&str> = rt_alloc.iter().chain(small.iter()).copied().collect();
        let gi = [Program::new("gpukey_qemu.rs", "gpukey_qemu.elf", 0).with(&gi_small)];
        user::build(&spec(dir, &init_ld, &programs_dir, &gi_sets, &gi, &[]));
    }

    // **`KT-424`** (`D2-274` R4, W10c) — **ứng dụng U-mode của ảnh sản phẩm**: `vishell.elf`
    // (`KT-424b`: shell + trình thông dịch ViScript gọn, chạy `Tcb.Exec` từ FS U-mode) và
    // `u1b-demo.elf` (`KT-424c`: PAL `sys::pal::vifast` — stdout/clock/alloc/fs/thread).
    //
    // # Vì sao hook này **không** là một rig `proc_*` như `proc_rng`/`proc_gpu`
    //
    // Hai ứng dụng này là **ảnh con `exec`** (`run /vishell.elf`), không phải tiến trình thứ 6
    // của ảnh: chúng thừa hưởng CSpace của `shell` (endpoint FS slot 7, reply 4, exec 18) nên
    // **không** cần cap boot mới, **không** cần khe `Untyped` mới (ảnh `product-all` đã dùng
    // **6/6** — hằng bất biến), và **không** tốn khe `MAX_PROCS`. Vì thế kernel không cấp cap
    // nào cho chúng ở đây; hook này chỉ **dựng + xuất artefact** để runner `v2/test/boot/
    // vishell.sh` seed lên đĩa FS bằng `vifast-fsutil` rồi `run` thật.
    //
    // # Bộ cờ: đúng bộ đã **đo** ở hai crate (LTO fat + `opt-level=z` + `strip`)
    //
    // Ngân sách `Tcb.Exec` của ảnh `product-all`: **8** slot mapping còn lại + stack **1 trang**.
    // `vishell` đo được 24.928 B / 6 trang segment; `u1b-demo` 16.736 B / 6 trang (`.text` 7.842 B
    // ≤ trần 16 KiB của đường exec). Thiếu LTO fat/`opt-level=z` là vượt ngân sách (`err=3`
    // `NotEnoughMemory` đã đo ở `KT-424b`) ⇒ `rlib` phải `embed-bitcode=yes` để bước link LTO.
    if cargo::feature("PRODUCT_APPS") {
        let rt_alloc = [
            "--cfg",
            "rt_alloc",
            "--check-cfg=cfg(rt_alloc)",
            "--check-cfg=cfg(test)",
        ];
        let probe_cfgs = [
            "--cfg",
            "feature=\"probe\"",
            "--check-cfg=cfg(feature, values(\"probe\"))",
            "--check-cfg=cfg(rt_alloc)",
            "--check-cfg=cfg(test)",
        ];
        // Cờ kích thước dùng cho **cả** `rlib` và ELF (như `KT-423h`/`KT-423j`), cộng
        // `embed-bitcode` để ELF chạy LTO fat thật (không có nó, LTO bỏ qua và ảnh phình).
        let small = [
            "-C",
            "opt-level=z",
            "-C",
            "codegen-units=1",
            "-C",
            "embed-bitcode=yes",
        ];
        let small_rt: Vec<&str> = rt_alloc.iter().chain(small.iter()).copied().collect();
        let small_probe: Vec<&str> = probe_cfgs.iter().chain(small.iter()).copied().collect();
        let small_plain: Vec<&str> = small.to_vec();
        let apps_libs = user::rlibs(
            dir,
            TARGET,
            &[
                Rlib::new("vifast_user_abi", "../../user/runtime/lib.rs", &[]).with(&small_rt),
                Rlib::new("vifast_abi", "../../lib/vifast-abi/src/lib.rs", &[]).with(&small_plain),
                Rlib::new("vifast_idl", "../../lib/vifast-idl/src/lib.rs", &[]).with(&small_plain),
                Rlib::new("vifast_alloc", "../../lib/vifast-alloc/src/lib.rs", &[])
                    .with(&small_plain),
                Rlib::new(
                    "vifast_rt",
                    "../../user/rt/lib.rs",
                    &[("vifast_user_abi", 0)],
                )
                .with(&small_rt),
                Rlib::new(
                    "vifast_vishell",
                    "../../user/vishell/src/lib.rs",
                    &[("vifast_user_abi", 0)],
                )
                .with(&small_probe),
                Rlib::new(
                    "vifast_u1b_std",
                    "../../user/u1b-std/src/lib.rs",
                    &[
                        ("vifast_user_abi", 0),
                        ("vifast_idl", 2),
                        ("vifast_abi", 1),
                        ("vifast_alloc", 3),
                    ],
                )
                .with(&small_rt),
            ],
        );
        // LTO fat ở bước link: `opt-level=z` phải đi **sau** `opt-level=1` mặc định của
        // `compile_user_elf` (rustc lấy cờ cuối), và `embed-bitcode` phải bật ở cả rlib.
        let link_small = [
            "-C",
            "lto=fat",
            "-C",
            "opt-level=z",
            "-C",
            "codegen-units=1",
            "-C",
            "embed-bitcode=yes",
        ];
        let link_rt: Vec<&str> = rt_alloc.iter().chain(link_small.iter()).copied().collect();
        let vishell_set = [
            ("vifast_vishell", apps_libs[5].as_path()),
            ("vifast_user_abi", apps_libs[0].as_path()),
        ];
        let u1b_set = [
            ("vifast_u1b_std", apps_libs[6].as_path()),
            ("vifast_rt", apps_libs[4].as_path()),
            ("vifast_user_abi", apps_libs[0].as_path()),
            ("vifast_abi", apps_libs[1].as_path()),
        ];
        let vishell_sets: [&[(&str, &Path)]; 1] = [&vishell_set];
        let u1b_sets: [&[(&str, &Path)]; 1] = [&u1b_set];
        let vishell_src = dir.join("../../user/vishell/src/bin");
        let u1b_src = dir.join("../../user/u1b-std/src/bin");
        let vishell = [Program::new("vishell.rs", "vishell.elf", 0).with(&link_small)];
        let u1b = [Program::new("u1b-demo.rs", "u1b-demo.elf", 0).with(&link_rt)];
        user::build(&spec(
            dir,
            &init_ld,
            &vishell_src,
            &vishell_sets,
            &vishell,
            &[],
        ));
        user::build(&spec(dir, &init_ld, &u1b_src, &u1b_sets, &u1b, &[]));
        // Runner host (`v2/test/boot/vishell.sh`) cần đường dẫn **xác định** — không phải OUT_DIR
        // có hash (cùng khuôn `KT-347` cho `hello.elf`/`u1a.elf`).
        compile::export_user_elf("vishell.elf");
        compile::export_user_elf("u1b-demo.elf");
    }
}
