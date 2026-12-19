#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# KT-333d (D2-245) — **hàm bước của `v2 check`** (fmt, clippy, luật, checker, ABI/scn/report…)
# và `check_k6_rules` (5 luật máy). Thân hàm **nguyên văn** bản cũ trong `bin/vifast`; tách tệp
# không đổi id bước, thứ tự, làn hay phép kiểm nào.
# ---------------------------------------------------------------- các bước (hàm, không tham số)
#
# Mỗi bước là **một hàm** để bảng làn chỉ cần giữ tên hàm — không `eval`, không nối chuỗi lệnh
# (đường dẫn có dấu cách vẫn đúng). Thân hàm là **nguyên văn** lệnh cũ.

step_py() { # <script> [tham số...] — chặn sớm khi thiếu python ≥3.11 (giữ nguyên thông điệp cũ)
    if [ -z "${V2_PY:-}" ]; then
        echo "cần python ≥3.11 có tomllib (đã thử python3.12/3.11/3)"
        return 1
    fi
    "$V2_PY" "$@"
}

# --- `check` ---
step_fmt() {
    # `cargo fmt --all` của `$MANIFEST` **chỉ** phủ crate của workspace host `` — nó **không**
    # thấy cây `user/`. **D2-255 mục 3** yêu cầu kiểm luôn cây đó.
    #
    # **KT-404 (B4, D2-259)**: từ KT-404 `user/` là **workspace Cargo thật** nên dùng
    # `cargo fmt --all` của chính nó (phủ `runtime/`, `rt/`, `programs/`) thay cho vòng
    # `rustfmt --check` liệt kê tay ba thư mục (vòng cũ phải sửa mỗi lần thêm thư mục).
    "$CARGO" fmt --all --check --manifest-path "$MANIFEST" || return 1
    "$CARGO" fmt --all --check --manifest-path "$V2_ROOT/user/Cargo.toml" || return 1
}

# **KT-404 (B4, D2-259)** — `user/` là **workspace Cargo độc lập** (`vifast-urt` = shim ABI,
# `vifast-rt` = runtime `no_std + alloc`, `vifast-programs` = 6 `[[bin]]` chương trình U-mode).
#
# Vì sao bước này tồn tại: trước KT-404 cây `user/` **không** nằm trong workspace cargo nào
# (ba `build.rs` gọi `$RUSTC` trực tiếp) ⇒ `clippy -D warnings` của cổng **chưa bao giờ** chạy
# trên nó, kể cả `runtime/lib.rs` có `unsafe` (D2-253) và `rt/lib.rs` có `#[panic_handler]`.
# Đo được khi mở bước này: **4 cảnh báo `-D warnings` có sẵn** (`clippy::write_with_newline` ở
# `rt/lib.rs`, 2 `unused_imports` `SYS_EXIT`, `clippy::unnecessary_cast` ở `shell.rs`) — đã sửa.
#
# Lint **cả 3 target bare-metal** với đúng bộ `--cfg` của **ảnh sản phẩm** (`shell_fs`,
# `shell_net`, `shell_exec`, `product_net`, `rt_alloc`) ⇒ lint đúng biến thể chạy thật, không
# lint bản test. `CARGO_TARGET_DIR` **riêng** (`<target>/user-workspace`) để không đụng target
# của workspace host và không làm bẩn phép đo nào.
step_user_workspace() {
    local user_manifest="$V2_ROOT/user/Cargo.toml" t
    local target_dir="${CARGO_TARGET_DIR:-$V2_ROOT/target}/user-workspace"
    local flags="--cfg rt_alloc --cfg shell_fs --cfg shell_net --cfg shell_exec --cfg product_net"
    for t in riscv64gc-unknown-none-elf aarch64-unknown-none x86_64-unknown-none; do
        RUSTFLAGS="$flags" CARGO_TARGET_DIR="$target_dir" \
            "$CARGO" clippy --manifest-path "$user_manifest" --workspace --target "$t" \
            -- -D warnings || return 1
    done
    # 8 ca host của lõi bump allocator (`user/runtime/bump.rs`) — **cùng** lệnh với
    # `test/boot/kt347-u1a.sh` (một nguồn ca, không chép lại). Vì sao `rustc --test` chứ
    # không `cargo test`: `bump` chỉ được biên dịch trong lib khi `--cfg rt_alloc`, nên một test
    # target của cargo phải `#[path]` trỏ vào `../bump.rs` — và `check-wake-paths.py` (luật
    # `E_STRICT_WAKE_INCLUDE`, KT-171 B6/B7) **fail-closed** với mọi `#[path]` trỏ ra ngoài
    # `kernel`+`sim`. Giữ đúng khuôn `kt347-u1a.sh` là cách duy nhất không nới luật đó.
    local rustc_bin
    rustc_bin="$(dirname "$CARGO")/rustc"
    [ -x "$rustc_bin" ] || rustc_bin="$(command -v rustc)"
    "$rustc_bin" --edition 2021 --test "$V2_ROOT/user/runtime/bump.rs" \
        -o "$target_dir/bump-tests" || return 1
    "$target_dir/bump-tests" || return 1
    # **KT-00 (2026-11-27, đóng F5 review W8a)** — host test User Space của `KT-420` trước đây
    # **không** bước cổng nào chạy: `page.rs` (các ca `PageSource`/`PageArena`) và
    # `vifast-namesrv`. `page.rs` chạy bằng đúng khuôn `rustc --test` như `bump.rs`; `vifast-namesrv`
    # chạy bằng cargo test trên workspace user (target riêng, host). Số ca in ra từ chính test
    # trong log bước — **không** giữ số chép tay trong comment (dễ stale).
    "$rustc_bin" --edition 2021 --test "$V2_ROOT/user/runtime/page.rs" \
        -o "$target_dir/page-tests" || return 1
    "$target_dir/page-tests" || return 1
    # **`KT-420d` (W8h-1)** — host test `MmioRegion`/`DmaBuf` (`rustc --test` cùng khuôn) + ca tự kiểm
    # "0 lệnh đặc quyền" của `D2-101` (`objdump --selftest`, không cần ELF). Script có cổng gọi để
    # `check-selftest-wiring` (KT-134) không báo mồ côi.
    "$rustc_bin" --edition 2021 --test "$V2_ROOT/user/runtime/mmio.rs" \
        -o "$target_dir/mmio-tests" || return 1
    "$target_dir/mmio-tests" || return 1
    "$rustc_bin" --edition 2021 --test "$V2_ROOT/user/runtime/dma.rs" \
        -o "$target_dir/dma-tests" || return 1
    "$target_dir/dma-tests" || return 1
    bash "$V2_ROOT/user/rt/tests/objdump-no-privileged.sh" --selftest || return 1
    CARGO_TARGET_DIR="$target_dir/host" \
        "$CARGO" test --manifest-path "$user_manifest" -p vifast-namesrv || return 1
    # **`KT-420d`** — test host crate `vifast-urt` (`MmioRegion`/`DmaBuf`/`PageSource`/heap `src=frame`):
    # trước đây **không** cổng nào chạy (workspace `user` là workspace riêng) ⇒ khẳng định "40 ca xanh"
    # trong báo cáo task không có răng ở cổng. Chạy đúng crate, cùng target host.
    # **`D2-372`** — `--cfg rt_alloc` để **thật** chạy các ca `#[cfg(rt_alloc)]`: không cờ ⇒
    # `vifast-urt` chạy 50 ca (bỏ 10), `vifast-u1b-std` bỏ 2 ca `page`. Đo lại: 60 và 67, đều xanh.
    RUSTFLAGS="--cfg rt_alloc" CARGO_TARGET_DIR="$target_dir/host" \
        "$CARGO" test --manifest-path "$user_manifest" -p vifast-urt --lib || return 1
    # **`KT-862`** — đường desktop dùng `rt_freelist` (free-list thay bump). Chỉ ảnh
    # `termsrv_desktop` bật cờ này; chạy riêng để 4 ca glue `GlobalAlloc` + thống kê không
    # bị bỏ khỏi cổng (module `freelist` vẫn có 15 ca host ở lượt `rt_alloc` phía trên).
    RUSTFLAGS="--cfg rt_alloc --cfg rt_freelist" CARGO_TARGET_DIR="$target_dir/host" \
        "$CARGO" test --manifest-path "$user_manifest" -p vifast-urt --lib || return 1
    # **`KT-862`** — clippy đúng biến thể desktop (`rt_heap_64k` + `rt_freelist`) mà 3 target
    # no_std phía trên không phủ; test code của glue cũng nằm trong lượt này.
    RUSTFLAGS="--cfg rt_alloc --cfg rt_heap_64k --cfg rt_freelist" CARGO_TARGET_DIR="$target_dir/host" \
        "$CARGO" clippy --manifest-path "$user_manifest" -p vifast-urt --lib --tests -- -D warnings || return 1
    # **`KT-420e`** — `vifast-pcidrv` (ECAM/BAR/claim/attach/line) là crate U-mode **độc lập** cho
    # tới khi Lead đăng ký member (`D2-274` Q3). Hai lượt: mặc định (scan ids/class không cần
    # `MmioRegion`) và `--features mmio` **phải** đi cùng `--cfg rt_alloc` (module `mmio` của shim
    # chỉ biên dịch khi `any(test, rt_alloc)`), đúng như `kt420e` chạy trên nhánh task.
    CARGO_TARGET_DIR="$target_dir/host" \
        "$CARGO" test --manifest-path "$user_manifest" -p vifast-pcidrv || return 1
    RUSTFLAGS="--cfg rt_alloc" CARGO_TARGET_DIR="$target_dir/host" \
        "$CARGO" test --manifest-path "$user_manifest" -p vifast-pcidrv --features mmio || return 1
    # **`KT-420g`** — adapter virtio U-mode (bus/pool/open/fake): 20 ca L2 (12 không fake + 8 fake, gồm driver
    # THẬT `netdev`/`blkdev`/`gpudev`); cần `--cfg rt_alloc` (bus/pool bọc `MmioRegion`/`DmaBuf` của shim).
    RUSTFLAGS="--cfg rt_alloc" CARGO_TARGET_DIR="$target_dir/host" \
        "$CARGO" test --manifest-path "$user_manifest" -p vifast-virtio-u --features fake || return 1
    # **`KT-421`/`KT-422`/`KT-423`** (W9 Đợt A) — host test của 3 driver U-mode (rig `fake` của `KT-420g`):
    # `netsrv` 20 ca, `blksrv` 13 ca, `gpusrv` 16 ca. Trước đây **0 cổng nào** chạy chúng.
    for crate in vifast-netsrv vifast-blksrv vifast-gpusrv vifast-fssrv vifast-inputsrv vifast-rngsrv vifast-nvmesrv; do
        RUSTFLAGS="--cfg rt_alloc" CARGO_TARGET_DIR="$target_dir/host" \
            "$CARGO" test --manifest-path "$user_manifest" -p "$crate" || return 1
    done
    # **`KT-423b`** — 61 ca host của lõi NVMe (`proto`/`msix`/`dev`/`bus`/`verify`); `KT-423f`/`423g`/`423h` nối ảnh sau.
    # **`KT-424b`/`KT-424c`** (W10) — host test của `vifast-vishell` (38 ca: parser/interp ViScript) và
    # `vifast-u1b-std` (42 ca: PAL `thread`/`clock`/`alloc`/`fs`/`stdout`). Trước đây 0 cổng nào chạy
    # chúng (crate mới chỉ được agent chạy T0 trên nhánh).
    for crate in vifast-vishell vifast-u1b-std; do
        # `rt_alloc` cho `u1b-std` (`page.rs` 2 ca `#[cfg(rt_alloc)]` — `D2-372`).
        RUSTFLAGS="--cfg rt_alloc" CARGO_TARGET_DIR="$target_dir/host" \
            "$CARGO" test --manifest-path "$user_manifest" -p "$crate" || return 1
    done
    # **`D2-372`** — `vifast-rt` (16 test host: exec/run/...) **trước đây không cổng nào chạy**;
    # `--lib` vì test nằm trong lib (`user/rt/exec.rs`). Đo: 16 ca xanh.
    RUSTFLAGS="--cfg rt_alloc" CARGO_TARGET_DIR="$target_dir/host" \
        "$CARGO" test --manifest-path "$user_manifest" -p vifast-rt --lib || return 1
    # **`KT-814`** — lõi `user/termsrv` (M1 của `KT-740`/G2): 8 ca host (`put`/`get` theo
    # `spec/protocols/term.vidl`, hàng đợi tách biệt, fail-closed). Crate no_std, 0 alloc.
    CARGO_TARGET_DIR="$target_dir/host" \
        "$CARGO" test --manifest-path "$user_manifest" -p vifast-termsrv || return 1
    # **`KT-831`** — host test `user/uigw`: terminal mirror tăng `seq` + phát `Upsert`
    # (không còn `tree_mut()` im lặng); chạy cùng target host, 0 cần QEMU.
    CARGO_TARGET_DIR="$target_dir/host" \
        "$CARGO" test --manifest-path "$user_manifest" -p vifast-uigw-guest || return 1
    # **`KT-841a`** — host test Ctrl-C của `shell` nhánh `shell_termsrv` (`line_edit`/`feed_bytes`:
    # `foo\x03echo ok` chỉ chạy `echo ok`). Cùng target host, 0 QEMU; `--cfg shell_termsrv` để
    # biên dịch đúng nhánh sản phẩm (không `shell_fs` cũng chạy được — đúng biến thể test).
    RUSTFLAGS="--cfg rt_alloc --cfg shell_termsrv" CARGO_TARGET_DIR="$target_dir/host" \
        "$CARGO" test --manifest-path "$user_manifest" -p vifast-programs --bin shell || return 1
    # **`KT-420g`** — luật R5 (D2-275): driver U-mode `forbid(unsafe_code)` không được đi vòng qua shim
    # (`peek_u64`/`poke_u64`/atomic thô/volatile). Chạy **cả** selftest (17 ca) **và** quét cây thật.
    python3 "$V2_ROOT/tools/check-user-raw-bypass.py" --selftest || return 1
    python3 "$V2_ROOT/tools/check-user-raw-bypass.py" || return 1
}
step_clippy() { "$CARGO" clippy --manifest-path "$MANIFEST" --workspace --all-targets -- -D warnings; }
# **KT-409 (D2-260 mục 3)** — `clippy -D warnings` cho **workspace kernel** (`kernel/`).
#
# Vì sao bước này tồn tại: `step_clippy` ở trên chỉ lint `$MANIFEST` = `Cargo.toml`, mà tệp đó
# có `exclude = ["kernel"]` ⇒ trước KT-409 **không cổng nào** (check/T1/T2) quét `clippy` cho 8
# crate kernel (~62 k LOC). `v2 t0` có quét nhưng T0 **không phải cổng** (AGENTS §6.1) nên lỗ
# hổng là thật: `D2-260` mục 3 đo được **15 lỗi `clippy` có sẵn** trong `vifast-core` (dọn ở
# KT-405) và 5+7+9 lỗi ở các crate `plat-*` (dọn ở chính task này).
#
# Chỉ **crate host-testable** — danh sách loại trừ là **đo được**, không phải suy đoán:
#   * `vifast-plat-riscv64`: asm RISC-V (`asm!("…", in("a7") …)`) ⇒ host báo
#     `invalid register a7: unknown register`;
#   * `vifast-kbin-riscv64`: cùng lý do asm RISC-V;
#   * `vifast-kbin-aarch64`: ảnh bare-metal ⇒ `unwinding panics are not supported without std` +
#     `duplicate lang item panic_impl`;
#   * `vifast-kbin-x86_64`: `global_asm!`/`boot` chỉ dùng được trên target x86_64 ⇒ host báo
#     `unused import` (lint sai bản chất, không phải lỗi mã).
# Dùng `--workspace --exclude` (không liệt kê `-p`) để crate host-testable **thêm sau** tự động
# được quét — hướng fail-closed, không phải danh sách phải nhớ cập nhật.
#
# Làn `main` (không phải làn nền): bước này **ghi** `$CARGO_TARGET_DIR` như `step_clippy`; làn nền
# chỉ chứa bước chỉ đọc (xem `lane.sh`).
#
# **(2) lint trên target thật của 3 crate arch** — phần host ở trên **không** thấy mã chỉ biên dịch
# được cho bare-metal. Đo được ngay trong task này: bỏ `use crate::asm;` khỏi
# `vifast-plat-x86_64/src/wx.rs` thì host **xanh** (import thừa) nhưng ảnh x86_64 **ĐỎ**
# `E0433: undeclared crate or module asm` — T1 bắt được ở bước QEMU, tức muộn và đắt. Lint theo
# target bắt ngay tại `check`. Đo trước khi nối: `plat-riscv64` **4** cảnh báo, `plat-x86_64` **4**,
# `plat-aarch64` **0** — đã dọn hết (xem `JOURNAL/kt409-hal-clippy.md` §8).
# `--lib` (không `--all-targets`): test của crate bare-metal cần `std` nên không dựng được cho
# target `*-unknown-none`; phần test đã do lượt host ở trên phủ.
step_clippy_kernel() {
    # **`D2-372` (tối ưu vòng lặp)** — target dir **riêng** (`<target>/clippy-kernel`) để bước này
    # **không ghi** `$CARGO_TARGET_DIR` dùng chung của làn `main`/các QEMU lane ⇒ xếp được vào làn
    # nền song song. Trước đây nó ở `main` và chiếm ~1/4 thời gian T2 (đo: bước này 260 s, main
    # 447 s, đuôi 680 s). Không nới gì: cùng 45 lượt clippy, cùng `-D warnings`.
    local tdir="${CARGO_TARGET_DIR:-$V2_ROOT/target}/clippy-kernel"
    export CARGO_TARGET_DIR="$tdir"
    "$CARGO" clippy --manifest-path "$V2_ROOT/kernel/Cargo.toml" --workspace \
        --exclude vifast-plat-riscv64 \
        --exclude vifast-kbin-riscv64 \
        --exclude vifast-kbin-aarch64 \
        --exclude vifast-kbin-x86_64 \
        --all-targets -- -D warnings || return 1
    local t spec crate feats
    for t in riscv64gc-unknown-none-elf:riscv64 aarch64-unknown-none:aarch64 x86_64-unknown-none:x86_64; do
        "$CARGO" clippy --manifest-path "$V2_ROOT/kernel/Cargo.toml" \
            --target "${t%%:*}" -p "vifast-plat-${t##*:}" --lib -- -D warnings || return 1
    done
    # **`KT-685`** — lượt `--lib` ở trên chỉ lint **feature mặc định** của 3 crate arch. Ảnh thật
    # bật nhãn feature của plat (`vifast-plat-riscv64/user`, `/fs`, `/net`, `/exec`, `/iommu`,
    # `/profile-general`, `/ktest`; aarch64 `/core`, `/ktest`; x86_64 `/core`) và **mỗi nhãn mở
    # thêm module** ⇒ warning riêng của nhãn chỉ lộ khi lint đúng nhãn. Đo (2026-12-10, base
    # `671d47fe`): `--features iommu` **4** lỗi `-D warnings` (3 `dead_code` + 1
    # `clippy::needless_match`), `--features user` **14**, `--features exec` **11**, aarch64
    # `--features ktest` **4** — tất cả đã vá trong `KT-685` (không thêm `#[allow]` nào).
    #
    # Vì sao `ktest` và `profile-general` **không** đứng chung một dòng: `plat-riscv64/src/lib.rs`
    # có `#[cfg(all(feature = "ktest", feature = "profile-general"))] compile_error!` (`KT-449`:
    # profile General dựng `Machine<UntypedStore>` còn ảnh kiểm giữ `Machine<StaticStore>`) ⇒ tổ hợp
    # đó **không biên dịch được**, không phải biến thể bỏ sót.
    #
    # `--lib` giữ nguyên lý do ở §(2) trên (test của crate bare-metal cần `std`).
    for spec in \
        "vifast-plat-riscv64 riscv64gc-unknown-none-elf ktest" \
        "vifast-plat-riscv64 riscv64gc-unknown-none-elf user" \
        "vifast-plat-riscv64 riscv64gc-unknown-none-elf fs" \
        "vifast-plat-riscv64 riscv64gc-unknown-none-elf net" \
        "vifast-plat-riscv64 riscv64gc-unknown-none-elf exec" \
        "vifast-plat-riscv64 riscv64gc-unknown-none-elf iommu" \
        "vifast-plat-riscv64 riscv64gc-unknown-none-elf profile-general" \
        "vifast-plat-aarch64 aarch64-unknown-none core" \
        "vifast-plat-aarch64 aarch64-unknown-none ktest" \
        "vifast-plat-x86_64 x86_64-unknown-none core"; do
        # shellcheck disable=SC2086 # spec là danh sách từ có chủ đích (crate target feats)
        set -- $spec
        crate=$1
        t=$2
        feats=$3
        "$CARGO" clippy --manifest-path "$V2_ROOT/kernel/Cargo.toml" \
            -p "$crate" --target "$t" --lib --features "$feats" -- -D warnings || return 1
    done
    # **KT-680 (D2-340)** — 3 crate **ảnh** (`vifast-kbin-*`) vào `-D warnings` trên target
    # thật, `--no-deps`. Trước KT-680 cả ba bị `--exclude` khỏi mọi `-D warnings` (host
    # không biên dịch được asm bare-metal) ⇒ mã chết/`unreachable pattern` sống sót cổng
    # (audit KT-677, `proc_rt.rs`).
    #
    # Tổ hợp dưới đây = **mọi** `--features` mà các runner `test/boot/run-*`/`product-*`/
    # `soak-*`/`ktest*` + `tools/bench-bkl.sh` build cho từng crate, không phải "đại diện":
    # thiếu một biến thể là bỏ sót warning riêng của nó (đo: x86_64 mặc định 56 lỗi, ktest 28;
    # riscv64 `product-shell` 11).
    #
    # **`KT-685` — phủ đủ 26 tổ hợp riscv64 (11 cũ + 15 mới)**. Recon 2026-12-10 (base
    # `671d47fe`) bằng `grep` trên `test/boot/*.sh` + `tools/bench-bkl.sh`: nguồn build thật của
    # `vifast-kbin-riscv64` là `ktest.sh` (9 suite: `base/guard/user/pager/proc/exec/ipc/irq/
    # iommu`) + `suite-iommu-user` từ `iommu-user.sh`, `product-{riscv64,general,smp,fault}.sh`,
    # `rng.sh`, `input.sh`, `gpu.sh` (2 biến thể), `vishell.sh`/`nvme.sh`/`persist-umode.sh`/
    # `exec-budget.sh`/`bench-fs.sh` (đều `product-all`), và `bench-bkl.sh` (`bench-bkl`). Từ nay
    # **9 suite `suite-*` còn lại** (`guard/user/pager/proc/exec/ipc/irq/iommu/iommu-user`),
    # **`product-rng`/`product-input`/`product-gpu`/`product-gpu-input`**, **`bench-bkl`** và biến
    # thể **ca âm** `product-smp,smp-single-hart` (`product-smp.sh:303`) đều vào cổng — nợ "9 suite
    # + plat-feature" mà `KT-680` để lại đã đóng, không còn "đại diện".
    #
    # Không `--release`: runner build `--release` (`lto`/`codegen-units=1`) nhưng **tập lint không
    # phụ thuộc profile**; build release cho 35 lượt kbin + 13 lượt plat sẽ nhân đôi thời gian
    # `check` mà 0 warning mới (đo ở `KT-685`: cùng lỗi ở cả hai profile).
    # Nợ ghi rõ: nếu cần chứng minh lint trên đúng artefact phát hành, chạy một lượt `--release`
    # riêng (cost ~ +1 lượt build cả workspace) — không đưa vào cổng T1/T2.
    #
    # **`KT-684` — ĐÍNH CHÍNH cơ chế `-A unused_crate_dependencies` của KT-680**: cờ đó là cờ
    # **rustc** (lint `unused_crate_dependencies`), còn cảnh báo đang xuất hiện trong log là lint
    # **Cargo manifest** `cargo::unused_dependencies` (mặc định `warn`, xem ghi chú rustc/cargo
    # `= note: \`cargo::unused_dependencies\` is set to \`warn\` by default`) ⇒ `-A` **không** tắt
    # được nó. Đo thật (2026-12-10, base `d739709c`): `cargo clippy … --features product-general
    # -- -D warnings -A unused_crate_dependencies` **vẫn** in `unused dependency` cho
    # `vifast-idl` (:244) và `vifast-scenario` (:234) — xem
    # `agent/reports/KT-684-dep-optional.md`. Cách đúng đã áp dụng thay cho cờ: **xoá** dep 0
    # tham chiếu (`vifast-abi`) và **optional hoá** dep chỉ dùng trong suite (`vifast-scenario` ⇒
    # `suite-base`, `vifast-idl` ⇒ `suite-user`). Từ đây lượt kbin giữ `-D warnings` **thuần**,
    # không còn cờ `-A` nào (fail-closed, không nới ngưỡng).
    # **`D2-372` (tối ưu vòng lặp)** — 34 lượt kbin gánh ~80% bước này (đo tay 6,23 s/lượt, nguội chỉ
    # +2 s ⇒ `agent/JOURNAL/ke-hoach-toi-uu-cong.md` §6). Chia **3 nhóm chạy song song**, mỗi nhóm
    # target dir **riêng** (`<tdir>-kbin-<k>`; chung dir ⇒ cargo lock ⇒ tuần tự thật). **Cùng 34 tổ
    # hợp, cùng `-D warnings`** — không nới gì. Chia round-robin theo thứ tự spec (rải combo nặng
    # như `product-all` đều giữa các nhóm); gom rc của **cả ba** nhóm, sai một ⇒ bước đỏ.
    _clippy_kbin_one() { # <crate> <target> <features|-> — **thân giống nguyên** vòng cũ
        local crate="$1" t="$2" feats="$3"
        if [ "$feats" != "-" ]; then
            "$CARGO" clippy --manifest-path "$V2_ROOT/kernel/Cargo.toml" \
                -p "$crate" --target "$t" --no-deps \
                --features "$feats" -- -D warnings
        else
            "$CARGO" clippy --manifest-path "$V2_ROOT/kernel/Cargo.toml" \
                -p "$crate" --target "$t" --no-deps \
                -- -D warnings
        fi
    }
    local kbin_specs=(
        "vifast-kbin-riscv64 riscv64gc-unknown-none-elf -"
        "vifast-kbin-riscv64 riscv64gc-unknown-none-elf product-shell"
        "vifast-kbin-riscv64 riscv64gc-unknown-none-elf product-shell,product-fs"
        "vifast-kbin-riscv64 riscv64gc-unknown-none-elf product-all"
        "vifast-kbin-riscv64 riscv64gc-unknown-none-elf product-general"
        "vifast-kbin-riscv64 riscv64gc-unknown-none-elf product-general,blk-no-irq"
        "vifast-kbin-riscv64 riscv64gc-unknown-none-elf product-general,net-no-irq"
        "vifast-kbin-riscv64 riscv64gc-unknown-none-elf product-smp"
        "vifast-kbin-riscv64 riscv64gc-unknown-none-elf product-smp,smp-single-hart"
        "vifast-kbin-riscv64 riscv64gc-unknown-none-elf product-exec"
        "vifast-kbin-riscv64 riscv64gc-unknown-none-elf product-pager"
        "vifast-kbin-riscv64 riscv64gc-unknown-none-elf product-rng"
        "vifast-kbin-riscv64 riscv64gc-unknown-none-elf product-input"
        "vifast-kbin-riscv64 riscv64gc-unknown-none-elf product-gpu"
        "vifast-kbin-riscv64 riscv64gc-unknown-none-elf product-gpu-input"
        "vifast-kbin-riscv64 riscv64gc-unknown-none-elf bench-bkl"
        "vifast-kbin-riscv64 riscv64gc-unknown-none-elf suite-base"
        "vifast-kbin-riscv64 riscv64gc-unknown-none-elf suite-guard"
        "vifast-kbin-riscv64 riscv64gc-unknown-none-elf suite-user"
        "vifast-kbin-riscv64 riscv64gc-unknown-none-elf suite-pager"
        "vifast-kbin-riscv64 riscv64gc-unknown-none-elf suite-proc"
        "vifast-kbin-riscv64 riscv64gc-unknown-none-elf suite-exec"
        "vifast-kbin-riscv64 riscv64gc-unknown-none-elf suite-ipc"
        "vifast-kbin-riscv64 riscv64gc-unknown-none-elf suite-irq"
        "vifast-kbin-riscv64 riscv64gc-unknown-none-elf suite-iommu"
        "vifast-kbin-riscv64 riscv64gc-unknown-none-elf suite-iommu-user"
        "vifast-kbin-aarch64 aarch64-unknown-none -"
        "vifast-kbin-aarch64 aarch64-unknown-none ktest"
        "vifast-kbin-aarch64 aarch64-unknown-none product-shell"
        "vifast-kbin-aarch64 aarch64-unknown-none product-shell,script-input"
        "vifast-kbin-x86_64 x86_64-unknown-none -"
        "vifast-kbin-x86_64 x86_64-unknown-none ktest"
        "vifast-kbin-x86_64 x86_64-unknown-none product-shell"
        "vifast-kbin-x86_64 x86_64-unknown-none product-shell,script-input"
    )
    local kbin_pids=() kbin_rc=0 kbin_k kbin_i kbin_pid spec
    for kbin_k in 1 2 3; do
        (
            export CARGO_TARGET_DIR="$tdir-kbin-$kbin_k"
            kbin_i=0
            for spec in "${kbin_specs[@]}"; do
                kbin_i=$((kbin_i + 1))
                [ $(( (kbin_i - 1) % 3 )) -eq $((kbin_k - 1)) ] || continue
                # shellcheck disable=SC2086 # spec là danh sách từ có chủ đích (crate target feats)
                _clippy_kbin_one $spec || exit 1
            done
        ) &
        kbin_pids+=("$!")
    done
    for kbin_pid in "${kbin_pids[@]}"; do
        wait "$kbin_pid" || kbin_rc=1
    done
    return "$kbin_rc"
}
# **KT-404d** — canh khớp **boot ABI** kernel ↔ userland: 17 `EP_*` + 8 `SLOT_*`/`LOOP_*` +
# 2 mảng trong `kernel/vifast-kbin-riscv64/src/proc_abi.rs` với **17** `const EP_*` chép tay
# trong `user/programs/*`. Trước bước này ràng buộc chỉ là comment (phát hiện `KT-416b`).
# **Một** bước cổng (id 85): chạy `--selftest` (**18** ca: 1 dương + 17 âm, chốt fail-closed bởi
# `SELFTEST_CASES_EXPECTED` trong checker) rồi kiểm cây thật —
# `check-selftest-wiring.py` (KT-134) đòi dòng cổng có cờ tự kiểm, nên gộp cả hai vào cùng hàm
# thay vì thêm bước thứ hai (`CHECK_STEPS_EXPECTED` 49→50, T2 80→81).
step_boot_abi() {
    step_py "$V2_ROOT/tools/check-boot-abi.py" --selftest || return 1
    step_py "$V2_ROOT/tools/check-boot-abi.py" --root "$REPO_ROOT"
}

step_rules() { bash "$V2_ROOT/bin/vifast" rules --root "$V2_ROOT"; }
step_selftest_rules() { bash "$V2_ROOT/test/rules/run.sh"; }
# **KT-331 / D2-230** — ca âm ĐỎ **đúng mã** của máy kiểm tên tệp Windows/NTFS + ca
# dương XANH + ca âm/dương end-to-end của hook `pre-commit` (repo tạm, không QEMU).
step_selftest_filenames() { step_py "$V2_ROOT/tools/check-filenames.py" --selftest; }
# **KT-333b (D2-21, D2-37(c))** — cổng giấy phép: allowlist `deny.toml` (QD §9.3) + kiểm
# `Cargo.lock` ↔ `cargo metadata` + nguồn registry + `THIRD-PARTY.md` khớp bản sinh (không drift).
step_licenses() { step_py "$V2_ROOT/tools/check-licenses.py" --root "$REPO_ROOT" --check; }
step_selftest_licenses() { step_py "$V2_ROOT/tools/check-licenses.py" --selftest; }
# **KT-407 (B3, KE-HOACH-KIEN-TRUC nút thắt 11) + KT-404c** — ba workspace Cargo (``,
# `kernel/`, `user/`) phải cùng phiên bản + cùng nguồn cho **mọi** cặp crate dùng chung;
# trôi âm thầm ⇒ sim/oracle, kernel và userland chạy ba phiên bản khác nhau mà cổng vẫn xanh.
# Fail-closed khi thiếu/hỏng lockfile.
step_lockfile_sync() { step_py "$V2_ROOT/tools/check-lockfile-sync.py" --root "$REPO_ROOT"; }
step_selftest_lockfile_sync() { step_py "$V2_ROOT/tools/check-lockfile-sync.py" --selftest; }
# **KT-407** — helper dùng chung của runner QEMU (`rc=126` + `log_inventory` + 1 `trap EXIT`):
# tự kiểm 11 ca thuần shell, **không** QEMU. Bắt buộc có bước trong cổng (KT-134: script tự kiểm
# phải có cổng gọi thật).
step_selftest_run_common() { bash "$V2_ROOT/test/boot/lib/run-common.sh" --selftest; }

# **G2 (audit test 2026-11-28)** — `hardening-max.sh` (KT-418c) có `--selftest` **0 QEMU** (25 ca
# thuần bash: ca dương + ca âm cho mọi phép kiểm `-cpu max`) nhưng chưa cổng nào gọi, nên
# `check-selftest-wiring.py` phải miễn trừ tạm thời. Bước này **gọi thật** phần tự kiểm (rẻ, chạy
# ở cả T1/T2); hai leg QEMU `-cpu max` đi ở bước 87 của T2. Xoá miễn trừ trong checker là bắt buộc.
step_hardening_selftest() { bash "$V2_ROOT/test/boot/hardening-max.sh" --selftest; }
# `v2 nightly --selftest` (KT-333b): kế hoạch + đọc/sinh STATUS.md; KHÔNG chạy sim (nên gọi được
# trong `v2 check`, giữ luật KT-134 "script tự kiểm phải có cổng gọi").
step_selftest_nightly() { bash "$V2_ROOT/bin/vifast" nightly --selftest; }
# **KT-333c** — tự kiểm khoá máy đo (9 ca: giữ/giữ lại ⇒ TỪ CHỐI, stale pid, quá hạn, release sai
# pid, release đúng pid, owner hỏng, `off`, release khi `off`). Thuần shell, không QEMU.
step_measure_lock() { bash "$V2_ROOT/tools/measure-lock.sh" --selftest; }
step_k6() { check_k6_rules; }
step_build_inputs() { bash "$V2_ROOT/test/boot/build-rev.sh" --selftest; }
step_build_identity() { bash "$V2_ROOT/test/boot/build-identity.sh" --selftest; }
step_t26() { bash "$V2_ROOT/test/boot/t26.sh" --selftest; }
step_algo_pin() { bash "$V2_ROOT/tools/check-algo-pin.sh" --strict; }
step_selftest_algo_pin() { bash "$V2_ROOT/tools/check-algo-pin.sh" --selftest; }
step_shell_edge() { bash "$V2_ROOT/test/boot/shell-edge.sh" --selftest; }
step_budget() { bash "$V2_ROOT/test/boot/budget.sh" --selftest; }
step_counter_evidence() { bash "$V2_ROOT/test/rules/counter-evidence.sh" --selftest; }
step_task_target() { bash "$V2_ROOT/tools/task-target.sh" --selftest; }
step_selftest_l1_tiers() { bash "$V2_ROOT/tools/l1-tier.sh" --selftest; }
step_scope_table() { step_py "$V2_ROOT/tools/check-scope-table.py" --root "$REPO_ROOT"; }
step_selftest_scope_table() { step_py "$V2_ROOT/tools/check-scope-table.py" --selftest; }
step_wiring() { step_py "$V2_ROOT/tools/check-selftest-wiring.py" --selftest; }
step_wiring_standalone() { step_py "$V2_ROOT/tools/check-selftest-wiring.py" --standalone-red; }
# **KT-333e (D2-247)** — một lượt quét cho **cả** chế độ thường và `--strict` (trước là hai bước
# 20/22, hai lượt đọc cùng cây). `--combined` chạy **đủ** hai bộ luật trong một lượt và in hai bảng
# `strict=0`/`strict=1`; đỏ nếu **một trong hai** đỏ. Bản riêng (`step_wake_paths`/`--strict` vẫn
# gọi được thủ công) giữ nguyên để so sánh/đối chứng.
step_wake_paths_combined() { step_py "$V2_ROOT/tools/check-wake-paths.py" --combined; }
step_selftest_wake_paths() { step_py "$V2_ROOT/tools/check-wake-paths.py" --selftest; }
step_wake_depinfo() { step_py "$V2_ROOT/tools/check-wake-depinfo.py" --root "$REPO_ROOT"; }
step_selftest_wake_depinfo() { step_py "$V2_ROOT/tools/check-wake-depinfo.py" --selftest; }
step_api_boundary() { step_py "$V2_ROOT/tools/check-api-boundary.py" --root "$REPO_ROOT"; }
step_test_teeth() { step_py "$V2_ROOT/tools/check-test-teeth.py"; }
step_selftest_test_teeth() { step_py "$V2_ROOT/tools/check-test-teeth.py" --selftest; }
# **KT-345a**: chạy kèm `--selftest` của máy kiểm (D2-242 nhóm 8/9). Không thêm bước mới —
# `check-selftest-wiring.py` (KT-134) đòi **lời gọi thật** kèm cờ cho mọi script tự kiểm.
step_abi() {
    step_py "$V2_ROOT/test/abi/check_abi.py" --file "$REPO_ROOT/spec/abi.toml" &&
        step_py "$V2_ROOT/test/abi/check_abi.py" --selftest
}
step_golden() { (cd "$REPO_ROOT" && step_py "$(v2_path test/trace/gen_golden.py)" --check); }
step_scn() { (cd "$REPO_ROOT" && step_py "$(v2_path test/scn/check_scn.py)"); }
step_scn_fixtures() { (cd "$REPO_ROOT" && PYTHON="$V2_PY" bash "$(v2_path test/scn/run_fixtures.sh)"); }
step_report() { (cd "$REPO_ROOT" && step_py "$(v2_path test/report/check_report.py)" --all); }
step_report_fixtures() { (cd "$REPO_ROOT" && PYTHON="$V2_PY" bash "$(v2_path test/report/run_fixtures.sh)"); }
step_abi_reserved() {
    step_py "$V2_ROOT/test/abi/check_reserved.py" --file "$REPO_ROOT/spec/abi.toml" &&
        step_py "$V2_ROOT/test/abi/check_reserved.py" --selftest
}
step_abi_fixtures() { (cd "$REPO_ROOT" && PYTHON="$V2_PY" bash "$(v2_path test/abi/run_fixtures.sh)"); }
step_gen() { (cd "$REPO_ROOT" && "./$(v2_path bin/vifast-gen)" --check); }
step_gen_fixtures() { (cd "$REPO_ROOT" && bash "$(v2_path test/gen/run_fixtures.sh)"); }
step_idl() { (cd "$REPO_ROOT" && "./$(v2_path bin/vifast-idl)" --check); }
step_idl_fixtures() { (cd "$REPO_ROOT" && bash "$(v2_path test/gen/run_idl_fixtures.sh)"); }
# **KT-345a (D2-242 nhóm 1)** — `spec/kernel.toml` ↔ mã, đối chiếu **theo tên hằng** (không phụ
# thuộc số dòng). Chạy **cả `--selftest`** ngay tại bước này: `check-selftest-wiring.py` (KT-134)
# đòi mọi script tự kiểm phải có **lời gọi thật** kèm cờ trong `bin/vifast`; chỉ gọi kiểm thường
# sẽ sinh `E_ORPHAN` ở step 19. Dùng `step_py` để chọn Python ≥3.11 (máy đo: `python3` = 3.9,
# **không** có `tomllib`).
step_kernel() {
    step_py "$V2_ROOT/test/kernel/check_kernel.py" &&
        step_py "$V2_ROOT/test/kernel/check_kernel.py" --selftest
}
step_build() { "$CARGO" build --manifest-path "$MANIFEST" --workspace; }

# **KT-466 (D2-320 Đợt B bước 1) + KT-467** — máy kiểm **không còn đường dẫn cứng bắt đầu bằng
# `v2/`** ở vị trí thực thi (`bash v2/…`, `--manifest-path v2/…`, literal Rust/TOML trong ảnh).
# Vì sao phải có bước trong cổng: `KT-467` đã `git mv v2/* .`; một dòng `v2/` mới lọt vào sẽ trỏ
# vào hư không và chỉ hiện ra khi cổng QEMU đỏ khó hiểu. Chạy **cả** `--selftest` (9 ca âm/dương,
# không cần cây thật) lẫn quét cây thật **ngay tại bước** để `check-selftest-wiring.py` (KT-134)
# thấy lời gọi thật (tránh `E_ORPHAN`).
# Làn E (chỉ đọc). **`--strict-paths`** (KT-467): mọi hằng đường dẫn Python `"v2/…"` còn lại là
# ĐỎ (`E_NO_V2_PREFIX_PATH`) — không có nó thì `paths=` chỉ là kiểm kê và một công cụ đọc sai
# đường dẫn vẫn để cổng xanh (silent-pass). Sau `KT-467`: `allowlist` rỗng, `hits=0`, `paths=0`.
step_no_v2_prefix() {
    step_py "$V2_ROOT/tools/check-no-v2-prefix.py" --selftest &&
        step_py "$V2_ROOT/tools/check-no-v2-prefix.py" --root "$V2_ROOT" --strict-paths
}

# KT-80 / OD-K6-5 — 5 luật máy; logic nằm ở `tools/verify-numbers.py` (một công cụ dùng
# chung, không copy-paste 4 verifier cũ). `--law`/`--self-test`/`--root` chuyển tiếp nguyên văn.
check_k6_rules() {
    local py
    if ! py="$(find_python)"; then
        echo "check-rules: cần python ≥ 3.11 có tomllib (đã thử python3.12/3.11/3)" >&2
        return 1
    fi
    "$py" "$V2_ROOT/tools/verify-numbers.py" --root "$REPO_ROOT" "$@"
}

# **`K6R-01`/`KT-692` (`D2-343`)** — bằng chứng nightly **đã commit** trong repo: mỗi lượt dưới
# `agent/JOURNAL/nightly/<run-id>/` phải có `summary.log` (`# result=PASS`), `manifest.tsv` khớp,
# và **đủ 10** `step-*.log` không rỗng; `rc≠0` trong summary ⇒ ĐỎ. Chạy **cả** `--selftest`
# (18 ca, chốt `SELFTEST_CASES_EXPECTED`) ngay tại bước — `check-selftest-wiring.py` (KT-134) đòi
# lời gọi thật kèm cờ, nếu chỉ gọi kiểm thường sẽ `E_ORPHAN`. Lý do tồn tại: lượt `nightly --all`
# 10/10 từng chỉ nằm trong `target-task/` (gitignored) — cùng lớp lỗi bằng chứng P1-1 của
# `KT-677`; luật là "log máy phải ở trong repo, fail-closed khi thiếu". Làn E (chỉ đọc, 0 QEMU).
step_nightly_evidence() {
    step_py "$V2_ROOT/tools/check-nightly-evidence.py" --selftest &&
        step_py "$V2_ROOT/tools/check-nightly-evidence.py" --root "$REPO_ROOT"
}

# **`K6R-03` (`KT-693`)** — bảng bằng chứng K6 **trên cây hiện tại** (`agent/JOURNAL/K6-EVIDENCE-CURRENT.md`): 6 tiêu chí +
# C1..C8 + S1 + N1..N7) phải đủ mã, trạng thái hợp lệ và **mọi** `path:dòng` trỏ tới tệp có thật.
# Chạy cả `--selftest` ngay tại bước (check-selftest-wiring đòi lời gọi thật). 0 QEMU, chỉ đọc;
# fail-closed nếu ai xoá dòng/xoá tệp bằng chứng hoặc ghi trạng thái lạ. Làn E.
step_k6_evidence() { step_py "$V2_ROOT/tools/check-k6-evidence.py" --selftest &&
    step_py "$V2_ROOT/tools/check-k6-evidence.py" --root "$REPO_ROOT"; }

# **`KT-690` (`D2-342`)** — ma trận kiểm theo phạm vi (`bin/lib/scope-matrix.sh`) là **nguồn**
# máy đọc được của `D2-342`: đúng chín hàng, lệnh không rỗng, binary tham chiếu có thật. Bước này
# chạy `--selftest` (11 ca, 0 QEMU/0 cargo — không chạy lệnh nặng) rồi `--list` để phát hiện bảng
# hỏng/thay đổi âm thầm. Không thêm miễn trừ `E_ORPHAN`: `check-selftest-wiring.py` đòi lời gọi
# thật trong cổng. Làn E (chỉ đọc).
step_scope_matrix() {
    bash "$V2_ROOT/bin/lib/scope-matrix.sh" --selftest || return 1
    bash "$V2_ROOT/bin/lib/scope-matrix.sh" --list >/dev/null
}

# **`KT-688` (K6R-02)** — baseline parity **có máy kiểm**: `agent/JOURNAL/k6r02/baseline.toml`
# (total/ok/not_ok/deferred/run_log/date/status/note + **KT-702**: disk/disk_blocks/seed +
# **KT-717**: build_inputs/build_dirty) phải khớp **nguyên văn** log TAP đã commit
# (`agent/JOURNAL/k6r02/parity-product-final-20261212.log`). Đỏ khi
# thiếu baseline/log, log không tracked, số baseline ≠ log, `ok+not_ok ≠ total`, `status` lạ, hay
# log kết luận `not_ok` mà baseline không phải `known-gap`; **KT-700/KT-702** còn so
# `mode`/`image`/`negative`/`disk`/`disk_blocks` ở dòng `# run.sh:` đầu log (một log đo sai
# ảnh/đường/đĩa không được đọc như baseline), **KT-717** so `# build:` của log với
# `build_inputs`/`build_dirty` (một log đo kernel **cũ** cùng đường đo không được đọc như baseline).
# Chống tái diễn "parity 28/28 trong commit message mà
# không có log". Chạy **cả** `--selftest` (39 ca, thuần thư mục tạm + `git init`) ngay tại bước này:
# `check-selftest-wiring.py` (KT-134) đòi một **lời gọi thật** kèm cờ, không miễn trừ.
# Làn E (chỉ đọc; 0 QEMU, 0 cargo).
step_parity_baseline() {
    step_py "$V2_ROOT/tools/check-parity-baseline.py" --selftest &&
        step_py "$V2_ROOT/tools/check-parity-baseline.py" --root "$REPO_ROOT"
}

# **`KT-689` (nợ P20)** — **danh tính build** của bằng chứng đã commit: mọi dòng `# build:` trong
# `agent/JOURNAL/nightly/*/summary.log`, `…/manifest.tsv`, `agent/JOURNAL/k6r02/*.log`,
# `agent/reports/STATUS.md` phải khớp `algo=` (không rỗng) + `inputs=` (16 hex thường) +
# `dirty=` (0/1); tệp **nhận chứng** (summary PASS, STATUS.md) mà `dirty=1` ⇒ ĐỎ (trừ allowlist
# **theo tên** `tools/build-identity-allow.txt`), thiếu dòng ⇒ ĐỎ. Vì sao: sha256 ảnh phụ thuộc
# thư mục build (P20) nên danh tính bền là dòng `# build:`; trước bước này không gì chặn bằng
# chứng **thiếu danh tính**. Chạy **cả** `--selftest` (14 ca, thư mục tạm) ngay tại bước
# (KT-134). Làn E (chỉ đọc).
step_build_identity_evidence() {
    step_py "$V2_ROOT/tools/check-build-identity.py" --selftest &&
        step_py "$V2_ROOT/tools/check-build-identity.py" --root "$REPO_ROOT"
}

# **`KT-735` (`D2-371`)** — kiểm link nội bộ của tài liệu sống + ngân sách dòng Tầng 1
# (`AGENTS.md` + `agent/STATE.md` + `agent/NOW.md` ≤ 400 dòng `[TK]`). Chạy cả `--selftest`
# (6 ca âm/dương) và quét cây thật. Làn E (chỉ đọc).
step_doc_links() {
    step_py "$V2_ROOT/tools/check-doc-links.py" --selftest &&
        step_py "$V2_ROOT/tools/check-doc-links.py" --root "$REPO_ROOT"
}

# **`KT-881` (`D2-393`)** — cổng kiến trúc **đường sản phẩm** (ADR-877-04): bao đóng nguồn guest của
# `product-desktop` (suy từ `build_desktop.rs`/`build_fsbridge.rs` + `mod …;` đệ quy) không được
# chứa `DemoWorkspace`/`LiveGuestWorkspace`/fixture/host relay/console-parse; launcher sản phẩm
# (`uigw-desktop.sh`, `bin/vifast ui desktop`, `help.sh ui os`, static host, Web) chỉ dùng đường
# guest-direct; allowlist dev/test in ra mỗi lượt. Chạy **cả** `--selftest` (22 ca âm/dương, fixture
# tạm) lẫn quét cây thật ngay tại bước để `check-selftest-wiring.py` (KT-134) thấy lời gọi thật.
# Làn E (chỉ đọc; 0 QEMU, 0 cargo). **Không** thêm bước T2 (D2-393); `check` 59 → 60 bước.
step_product_path() {
    step_py "$V2_ROOT/tools/check-product-path.py" --selftest || return 1
    step_py "$V2_ROOT/tools/check-product-path.py" --root "$REPO_ROOT" || return 1
}

# **`KT-811`** — 66 host test UEFI của hai crate độc lập `boot/uefi-aarch64` (27) và `boot/uefi-x86_64`
# (24 + 15 ở `tests/elf.rs`) **trước đây không cổng nào chạy** (ngoài workspace gốc; `scope` chỉ thấy
# 2 bước QEMU firmware ở T2 id 106/107). Hai crate host-testable (`#![cfg_attr(not(test), no_std)]`,
# 0 dependency, bin skip bằng `required-features`) ⇒ chạy `cargo test` trên host, target dir riêng
# `<target>/uefi-host-tests` (làn `main`: bước **ghi** target dir). Không đổi workspace/lockfile ⇒
# không đổi `inputs=`. Chú ý: test là integration test ở `tests/` ⇒ **không** dùng `--lib` (0 ca).
step_uefi_host_tests() {
    local tdir="${CARGO_TARGET_DIR:-$V2_ROOT/target}/uefi-host-tests"
    CARGO_TARGET_DIR="$tdir" "$CARGO" test --manifest-path "$V2_ROOT/boot/uefi-aarch64/Cargo.toml" --locked --offline || return 1
    CARGO_TARGET_DIR="$tdir" "$CARGO" test --manifest-path "$V2_ROOT/boot/uefi-x86_64/Cargo.toml" --locked --offline || return 1
}
