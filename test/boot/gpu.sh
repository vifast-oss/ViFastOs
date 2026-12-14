#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **`KT-423j-b`** (`D2-271` cutover #3) — `gpu.sh`: bằng chứng **pixel thật** rằng driver
# **`virtio-gpu` chạy ở U-mode** và **vẽ được** trên ảnh sản phẩm riscv64.
#
# # Vì sao runner này thay bộ kiểm của `KT-423f`
#
# `KT-423f` chỉ kiểm **phía giảm** (driver đã rời kernel, boot **không** in `# gpu:`). Bộ kiểm
# đó **xanh cả khi không ai** mở GPU. `KT-423j-b` nối `gpusrv` U-mode vào ảnh thật (feature
# `product-gpu`) nên phép kiểm đòi **cả hai**:
#
#   * **giảm** — 0 tham chiếu `virtio_gpu`/`virtio-gpu`/`virtio::gpu::` trong `kernel/**/*.rs`,
#     0 dependency `vifast-virtio` trong `kernel/*/Cargo.toml` (hard DoD `KT-423f`);
#   * **tăng** — dòng evidence do **chính U-mode** in
#     `# gpu: create_2d ok scanout ok fill=307200 sha=<16 hex> mode=640x480 ok=1`, **và** ảnh
#     chụp `screendump` 640×480 mà `gpu_ppm.py` so **toàn bộ 307.200 pixel** với bốn vùng màu
#     (đỏ | lục | lam | trắng) do `gpu_qemu` tô vào framebuffer rồi `TRANSFER_TO_HOST_2D` +
#     `RESOURCE_FLUSH`.
#
# # Ca âm (bắt buộc): ảnh **vắng** `-device virtio-gpu-pci`
#
# Cùng ảnh, bỏ `-device`: boot vẫn tới shell, kernel in `# product gpu: no device (chay tiep
# khong gpu)`, log **0** dòng `# gpu:` dương — dòng evidence **không thể** sinh khi không có
# thiết bị. `gpu-x86_64.sh` giữ ca âm độc lập của nó (ảnh x86_64 không GPU, chèn `# gpu:` giả ⇒
# ĐỎ).
#
# # `KT-435` — ca **thứ ba**: màn hình **terminal đồ hoạ** (80×24, ô **8×16** từ `KT-780`)
#
# Cùng ảnh `product-gpu`, thêm `-device virtio-keyboard-pci`. Probe `gpu_qemu` thấy bàn phím qua
# ECAM (chỉ **đọc** config space — rig `product-gpu` không có cap của leaf `virtio-input`) và vẽ
# **màn hình terminal** (30 dòng mẫu ⇒ 6 dòng bị cuộn khỏi lưới 24 dòng) thay cho bốn vùng màu.
# Runner chụp PPM **sau** dòng `# term: screen …` rồi `term_ppm.py` chấm:
#
#   * bảng màu đúng (nền `(0,0,0)` / chữ `(255,255,255)`, 0 pixel lạ);
#   * **số pixel chữ** trên ảnh == `ink` của evidence == `model` (mô hình `Term::ink_pixels`) —
#     ba nguồn độc lập phải khớp, nên ảnh chụp **không có chữ** không thể xanh;
#   * cấu trúc chữ (≥ 8 hàng ký tự, ≥ 100 ô) + 0 pixel chữ ngoài vùng lưới.
#
# # `KT-435b` — ca **thứ tư**: "phím → pixel" trong **một** tiến trình
#
# Ba lần boot trên chứng minh hai **nửa** rời nhau (màn hình → pixel; và `input.sh` lo phím →
# `term.vidl`). Ảnh **gộp** `product-gpu-input` cấp **một** cspace cho **một** chương trình
# (`gpukey_qemu`): kernel gán BAR GPU ở leaf 0, BAR bàn phím ở leaf 1, cấp `Frame` 2 MiB DMA của
# GPU + `Frame` 4 KiB DMA bàn phím. Chương trình vẽ terminal, arm phím, **echo** ký tự vừa gõ vào
# cùng framebuffer rồi in `# term: key a … ink_before=… ink_after=… sha_before=… sha_after=… ok=1`.
# Runner `sendkey a` qua monitor **trước** cửa sổ poll (như `input.sh`), chờ dòng key rồi chụp
# PPM; `term_ppm.py --expect-key a --font lib/vifast-virtio/src/glyph8x16_table.rs --cell 23,7` kiểm
# **từng bit** ô ký tự theo **nguồn font thật** + `ink_after − ink_before` == số pixel bật của
# glyph. Ảnh gộp là **ảnh riêng** (`build_image_gi`) vì feature khác `product-gpu`.
#
# Ca cũ (chỉ `-device virtio-gpu-pci`) **giữ nguyên** bốn vùng màu + `gpu_ppm.py` — không hồi quy.
#
# # `KT-760` — ca **thứ năm**: cây Semantic UI trong guest (font 16×16 tiếng Việt + CJK)
#
# Cùng ảnh `product-gpu`, thêm `-device virtio-rng-pci`. Probe `gpu_qemu` thấy `virtio-rng`
# (`0x1af4:0x1004|0x1044`) qua ECAM (**chỉ đọc** config space — không claim, không mở thiết bị) và
# vẽ **cây Semantic UI** (`Root → Window("Tiến trình") → Terminal + List("Tệp trên guest")`) bằng
# `vifast_gpusrv::render::render_tree` — đúng đường **font 16×16** của `KT-757` (tiếng Việt đủ
# dấu + chữ Hán), rồi in `# term: ui windows=… nodes=… ink=… sha=… rng=0x… ok=1`.
#
# Tín hiệu kịch bản là **thiết bị RNG**, nên hai ca cũ **không đổi**: ca bốn vùng màu không có
# RNG, ca terminal có bàn phím (nhánh bàn phím **thắng** khi máy có cả hai). Ảnh chụp là **PPM
# riêng** `ui.ppm` — bài học `KT-754`: lần đầu nối UI vào `gpu_qemu` đã ghi đè PPM của ca
# terminal ở T2 #71; lần này mỗi ca có socket + ảnh + log riêng.
#
# `ui_ppm.py` chấm: bảng màu **đóng** (0 pixel lạ), hình học cửa sổ (`WIN_X/WIN_Y/WIN_W/WIN_H`),
# ba màu chữ phải có mặt, và **mực chữ Terminal trên ảnh == `ink` guest đếm trong bộ nhớ** —
# ảnh chụp không có chữ (hoặc chữ sai màu) không thể xanh.
#
# Dùng:
#   bash test/boot/gpu.sh                  # guard + host test + screendump + 5 lần boot QEMU
#   bash test/boot/gpu.sh --red-selftest   # 16 ca log + 6 ca PPM + 15 ca terminal/phím + 13 ca UI (không QEMU)
#   bash test/boot/gpu.sh --check-log <log> [positive|negative]
#   KT423JB_SKIP_BUILD=1 bash test/boot/gpu.sh     # dùng ảnh đã build
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=../../bin/lib/os-root.sh
. "$HERE/../../bin/lib/os-root.sh"
os_root_init "$HERE"
V2_ROOT="$OS_SRC"
KIND=gpu
ARCH=riscv64
TARGET=riscv64gc-unknown-none-elf
CRATE=vifast-gpusrv
FEATURES=product-gpu
MARKER='# k3 shell: handoff'
# Neo evidence của U-mode — **một** dòng, mọi trường do driver đo (`sha` băm **nội dung**
# framebuffer đã tô, không phải hằng).
EVIDENCE_RX='^# gpu: create_2d ok scanout ok fill=307200 sha=[0-9a-f]{16} ok=1$'
# Neo **ca âm**: dòng của kernel (`# product gpu: no device …`) **và** dòng U-mode (`# gpu: no
# device …` khi chương trình chạy mà thiếu thiết bị) — cả hai là fallback **có tên**.
EVIDENCE_RX_NEG='^# (product )?gpu: no device'
LOGDIR="${KT423JB_LOGDIR:-${V2_RUN_TMP:-${TMPDIR:-/tmp}}/kt423jb-${KIND}}"
IMAGE="${KT423JB_IMAGE:-${CARGO_TARGET_DIR:-$V2_ROOT/kernel/target}/$TARGET/release/vifast-kbin-riscv64}"
SBI="${OPENSBI:-}"
SOCK="${TMPDIR:-/tmp}/kt423jb-gpu-$$.sock"
SHOT="$LOGDIR/shot.ppm"
#: Neo evidence của **terminal** (`KT-435`) — mọi trường do mô hình terminal đo rồi render.
TERM_EVIDENCE_RX='^# term: screen cols=80 rows=24 lines=[0-9]+ scrollback=[0-9]+ capacity=[0-9]+ scrolls=[0-9]+ chars=[0-9]+ wraps=[0-9]+ ink=[0-9]+ model=[0-9]+ sha=[0-9a-f]{16} kbd=0x[0-9a-f]{4} ok=1$'
#: Socket/ảnh riêng của ca **terminal** (`KT-435`) — không dùng chung với ca bốn vùng màu.
SOCK_TERM="${TMPDIR:-/tmp}/kt435-gpu-term-$$.sock"
SHOT_TERM="$LOGDIR/term.ppm"
# --- **`KT-435b`** — ảnh gộp `product-gpu-input` (phím → pixel trong **một** tiến trình)
FEATURES_GI=product-gpu-input
#: Bản sao **bền** của ảnh `product-gpu` (build lần hai với feature khác sẽ ghi đè target dir).
IMAGE_GI="${KT435B_IMAGE_GI:-$LOGDIR/product-gpu-input-image}"
SOCK_KEY="${TMPDIR:-/tmp}/kt435b-gpukey-$$.sock"
SHOT_KEY="$LOGDIR/gpukey.ppm"
KBD_LOG="${KT435B_KBD_LOG:-$LOGDIR/kbd-gpukey.log}"
# --- **`KT-760`** — ca **UI trong guest**: cây Semantic UI vẽ bằng font 16×16 (tiếng Việt + CJK)
#: Tín hiệu kịch bản **riêng**: `-device virtio-rng-pci` (probe `gpu_qemu` thấy `1af4:1044|1004`
#: qua ECAM ⇒ vẽ cây UI). Hai ca cũ **không** có RNG nên không đổi hành vi; ca terminal thắng khi
#: máy có **cả** bàn phím và RNG (thứ tự nhánh trong probe).
UI_EVIDENCE_RX='^# term: ui windows=[0-9]+ nodes=[0-9]+ ink=[0-9]+ sha=[0-9a-f]{16} rng=0x[0-9a-f]{4} ok=1$'
#: Socket/ảnh **riêng** của ca UI — bài học `KT-754`: không dùng chung `term.ppm`.
SOCK_UI="${TMPDIR:-/tmp}/kt760-gpu-ui-$$.sock"
SHOT_UI="$LOGDIR/ui.ppm"
#: Neo dòng nghiệm thu **phím → pixel** (`gpukey_qemu` in, sau khi đã flush framebuffer).
TERM_KEY_EVIDENCE_RX='^# term: key a code=30 ascii=0x61 ink_before=[0-9]+ ink_after=[0-9]+ sha_before=[0-9a-f]{16} sha_after=[0-9a-f]{16} chars_before=[0-9]+ chars_after=[0-9]+ rounds=[0-9]+ events=[0-9]+ key_downs=1 errors=0 fed=1 get=0x[0-9a-f]+ bytes=1 ok=1$'
PYTHON=""
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin:$PATH"

# shellcheck source=lib/driver-removal.sh
. "$HERE/lib/driver-removal.sh"
# shellcheck source=lib/dev-srv.sh
. "$HERE/lib/dev-srv.sh"

die() {
    echo "gpu.sh: $*" >&2
    exit 2
}

find_tools() {
    QEMU="$(command -v qemu-system-riscv64 || true)"
    [ -n "$QEMU" ] || die "không có qemu-system-riscv64"
    QEMU_VERSION="$("$QEMU" --version 2>/dev/null | sed -n '1s/.*version \([0-9][0-9]*\.[0-9][0-9]*\).*/\1/p')"
    [ -n "$QEMU_VERSION" ] || die "không đọc được phiên bản QEMU"
    PYTHON="$(command -v python3 || true)"
    [ -n "$PYTHON" ] || die "không có python3 (cần cho screendump/PPM)"
    if [ -z "$SBI" ]; then
        for c in /opt/homebrew/share/qemu/opensbi-riscv64-generic-fw_dynamic.bin \
            /usr/share/qemu/opensbi-riscv64-generic-fw_dynamic.bin \
            /usr/local/share/qemu/opensbi-riscv64-generic-fw_dynamic.bin; do
            if [ -f "$c" ]; then
                SBI="$c"
                break
            fi
        done
    fi
    [ -f "${SBI:-/nonexistent}" ] || die "không tìm thấy OpenSBI fw_dynamic (đặt OPENSBI=...)"
    echo "# qemu $QEMU_VERSION ($QEMU)"
    echo "# opensbi $SBI"
    echo "# python $PYTHON"
}

# `guard_static <log>` — phần **tĩnh**: 4 dòng guard của `driver-removal.sh` + `cargo check`
# (target bare-metal) + `cargo test` (host) của crate U-mode sở hữu thiết bị.
guard_static() {
    local log="$1"
    ds_guard_log "$log" "$ARCH" "$KIND" "$CRATE" "$TARGET" || {
        cat "$log" >&2
        die "guard: crate U-mode '$CRATE' thiếu (fail-closed)"
    }
    echo "# cargo check -p $CRATE --target $TARGET (RUSTFLAGS=--cfg rt_alloc)" >&2
    if (cd "$V2_ROOT/user" && RUSTFLAGS="--cfg rt_alloc" cargo check -p "$CRATE" --target "$TARGET" --offline >"$LOGDIR/umode-check.log" 2>&1); then
        echo "# guard umode_check=ok" >>"$log"
    else
        tail -20 "$LOGDIR/umode-check.log" >&2
        echo "# guard umode_check=fail" >>"$log"
    fi
    echo "# cargo test -p $CRATE (host, RUSTFLAGS=--cfg rt_alloc)" >&2
    if (cd "$V2_ROOT/user" && RUSTFLAGS="--cfg rt_alloc" cargo test -p "$CRATE" --offline >"$LOGDIR/umode-test.log" 2>&1); then
        local n
        n="$(grep -cE '^test .* \.\.\. ok$' "$LOGDIR/umode-test.log" || true)"
        echo "# guard host_tests=passed tests_ran=${n:-0} ok=1" >>"$log"
    else
        tail -20 "$LOGDIR/umode-test.log" >&2
        echo "# guard host_tests=failed tests_ran=0 ok=0" >>"$log"
    fi
}

# `build_image` — ảnh sản phẩm `--features product-gpu` (KHÔNG `--bin`).
build_image() {
    command -v cargo >/dev/null 2>&1 || die "không có cargo"
    if [ "${KT423JB_SKIP_BUILD:-0}" = "1" ]; then
        return 0
    fi
    echo "# build ảnh sản phẩm riscv64 (--features $FEATURES)" >&2
    if ! (cd "$V2_ROOT/kernel" && cargo build --manifest-path "$V2_ROOT/kernel/Cargo.toml" -p vifast-kbin-riscv64 \
        --target "$TARGET" --release --features "$FEATURES" --offline >"$LOGDIR/build.log" 2>&1); then
        tail -25 "$LOGDIR/build.log" >&2
        die "build ảnh $FEATURES FAIL"
    fi
    cp "${CARGO_TARGET_DIR:-$V2_ROOT/kernel/target}/$TARGET/release/vifast-kbin-riscv64" "$IMAGE"
}

# `boot_with_gpu <out>` — boot **có** GPU (`-display none`, monitor unix socket), chờ dòng
# `# gpu: create_2d …` do U-mode in, **rồi** `screendump` ảnh PPM, rồi chờ tiến trình thoát.
# Không `sleep` mù: mốc là log của khách. Trả 0 luôn; phép kiểm chấm trên log/tệp.
boot_with_gpu() {
    local out="$1"
    # shellcheck source=/dev/null
    . "$HERE/qemu_guard.sh"
    qg_init || die "qemu_guard: không khởi tạo được"
    rm -f "$SOCK" "$SHOT" 2>/dev/null
    qg_tmp "$SOCK" "$SHOT"
    qg_start "$out" 200 "$QEMU" -machine virt,aia=none,aclint=on -bios "$SBI" \
        -kernel "$IMAGE" -nographic -cpu rv64 -m 128M -smp 1 -no-reboot \
        -device virtio-gpu-pci -display none \
        -monitor "unix:$SOCK,server=on,wait=off" || {
        echo "# QEMU không khởi động được — $out" >&2
        return 1
    }
    local pid="$QG_LAST_PID" pg="$QG_LAST_PGID" i=0
    # (1) Chờ **dòng evidence** của U-mode (SCANOUT đã bật + framebuffer đã flush tới host).
    while [ "$i" -lt 200 ] && kill -0 "$pid" 2>/dev/null; do
        grep -aq '^# gpu: create_2d ' "$out" 2>/dev/null && break
        sleep 0.1
        i=$((i + 1))
    done
    local shot_ok=1
    if ! grep -aq '^# gpu: create_2d ' "$out" 2>/dev/null; then
        echo "# không thấy '# gpu: create_2d' sau $((i / 10)) s — bỏ screendump (log $out)" >&2
        shot_ok=0
    else
        # (2) `screendump` **sau** khi scanout+flush xong — chụp đúng surface của resource 2D.
        if "$PYTHON" "$HERE/lib/screendump.py" "$SOCK" "$SHOT" "$LOGDIR/shot.json" \
            >"$LOGDIR/screendump.log" 2>&1; then
            :
        else
            echo "# screendump FAIL (log $LOGDIR/screendump.log) — $out" >&2
            shot_ok=0
        fi
    fi
    # (3) Chờ tiến trình U-mode thoát (kernel in `srv_stop=exit`) rồi mới dừng QEMU.
    i=0
    while [ "$i" -lt 150 ] && kill -0 "$pid" 2>/dev/null; do
        grep -aq '^# product gpu: srv_turns=.* srv_stop=exit' "$out" 2>/dev/null && break
        sleep 0.1
        i=$((i + 1))
    done
    qg_kill_group "$pg"
    wait "$pid" 2>/dev/null
    return "$shot_ok"
}

# `boot_no_device <out>` — cùng ảnh, **vắng** `-device virtio-gpu-pci` (ca âm).
boot_no_device() {
    local out="$1"
    # shellcheck source=/dev/null
    . "$HERE/qemu_guard.sh"
    qg_init || die "qemu_guard: không khởi tạo được"
    qg_boot "$out" 200 "$QEMU" -machine virt,aia=none,aclint=on -bios "$SBI" \
        -kernel "$IMAGE" -nographic -cpu rv64 -m 128M -smp 1 -no-reboot || {
        echo "# QEMU không thoát sạch (rc=$QG_LAST_RC) — log $out" >&2
    }
    return 0
}

# `boot_term <out>` — boot **có cả** `virtio-gpu-pci` **và** `virtio-keyboard-pci`: probe vẽ
# **màn hình terminal** (tín hiệu kịch bản = có bàn phím, đọc qua ECAM). Chờ dòng `# term: screen`
# (ảnh đã flush tới surface host) **rồi** mới `screendump` — không `sleep` mù.
boot_term() {
    local out="$1"
    # shellcheck source=/dev/null
    . "$HERE/qemu_guard.sh"
    qg_init || die "qemu_guard: không khởi tạo được"
    rm -f "$SOCK_TERM" "$SHOT_TERM" 2>/dev/null
    # Chỉ **socket** là tệp tạm của harness; ảnh chụp `term.ppm` là **bằng chứng nghiệm thu**
    # (`KT-435` — "dán log + ảnh"), nên giữ lại trong `$LOGDIR` cho người chấm.
    qg_tmp "$SOCK_TERM"
    qg_start "$out" 200 "$QEMU" -machine virt,aia=none,aclint=on -bios "$SBI" \
        -kernel "$IMAGE" -nographic -cpu rv64 -m 128M -smp 1 -no-reboot \
        -device virtio-gpu-pci -device virtio-keyboard-pci -display none \
        -monitor "unix:$SOCK_TERM,server=on,wait=off" || {
        echo "# QEMU không khởi động được — $out" >&2
        return 1
    }
    local pid="$QG_LAST_PID" pg="$QG_LAST_PGID" i=0
    while [ "$i" -lt 250 ] && kill -0 "$pid" 2>/dev/null; do
        grep -aq '^# term: screen ' "$out" 2>/dev/null && break
        sleep 0.1
        i=$((i + 1))
    done
    local shot_ok=1
    if ! grep -aq '^# term: screen ' "$out" 2>/dev/null; then
        echo "# không thấy '# term: screen' sau $((i / 10)) s — bỏ screendump (log $out)" >&2
        shot_ok=0
    elif "$PYTHON" "$HERE/lib/screendump.py" "$SOCK_TERM" "$SHOT_TERM" "$LOGDIR/term-shot.json" \
        >"$LOGDIR/term-screendump.log" 2>&1; then
        :
    else
        echo "# screendump terminal FAIL (log $LOGDIR/term-screendump.log) — $out" >&2
        shot_ok=0
    fi
    i=0
    while [ "$i" -lt 150 ] && kill -0 "$pid" 2>/dev/null; do
        grep -aq '^# product gpu: srv_turns=.* srv_stop=exit' "$out" 2>/dev/null && break
        sleep 0.1
        i=$((i + 1))
    done
    qg_kill_group "$pg"
    wait "$pid" 2>/dev/null
    return "$shot_ok"
}

# `boot_ui <out>` — boot **có** `virtio-gpu-pci` **và** `virtio-rng-pci`: probe vẽ **cây Semantic
# UI** (tín hiệu kịch bản = có RNG, đọc qua ECAM — không claim). Chờ dòng `# term: ui` (framebuffer
# đã flush tới surface host) **rồi** mới `screendump` ảnh **riêng** `ui.ppm` — không `sleep` mù.
boot_ui() {
    local out="$1"
    # shellcheck source=/dev/null
    . "$HERE/qemu_guard.sh"
    qg_init || die "qemu_guard: không khởi tạo được"
    rm -f "$SOCK_UI" "$SHOT_UI" 2>/dev/null
    qg_tmp "$SOCK_UI"
    qg_start "$out" 200 "$QEMU" -machine virt,aia=none,aclint=on -bios "$SBI" \
        -kernel "$IMAGE" -nographic -cpu rv64 -m 128M -smp 1 -no-reboot \
        -device virtio-gpu-pci -device virtio-rng-pci -display none \
        -monitor "unix:$SOCK_UI,server=on,wait=off" || {
        echo "# QEMU không khởi động được — $out" >&2
        return 1
    }
    local pid="$QG_LAST_PID" pg="$QG_LAST_PGID" i=0
    while [ "$i" -lt 250 ] && kill -0 "$pid" 2>/dev/null; do
        grep -aq '^# term: ui ' "$out" 2>/dev/null && break
        sleep 0.1
        i=$((i + 1))
    done
    local shot_ok=1
    if ! grep -aq '^# term: ui ' "$out" 2>/dev/null; then
        echo "# không thấy '# term: ui' sau $((i / 10)) s — bỏ screendump (log $out)" >&2
        shot_ok=0
    elif "$PYTHON" "$HERE/lib/screendump.py" "$SOCK_UI" "$SHOT_UI" "$LOGDIR/ui-shot.json" \
        >"$LOGDIR/ui-screendump.log" 2>&1; then
        :
    else
        echo "# screendump UI FAIL (log $LOGDIR/ui-screendump.log) — $out" >&2
        shot_ok=0
    fi
    i=0
    while [ "$i" -lt 150 ] && kill -0 "$pid" 2>/dev/null; do
        grep -aq '^# product gpu: srv_turns=.* srv_stop=exit' "$out" 2>/dev/null && break
        sleep 0.1
        i=$((i + 1))
    done
    qg_kill_group "$pg"
    wait "$pid" 2>/dev/null
    return "$shot_ok"
}

# `ui_check <ui-log> <out>` — chấm ca **UI**: đúng **một** dòng evidence khớp neo, có
# `create_2d`/`stats errors=0`, và ảnh chụp PPM do `ui_ppm.py` chấm theo **số đo của evidence**
# (mực chữ Terminal trên ảnh phải khớp `ink` guest in ra). Kết quả nối vào `ui-log` dạng `# ui-ppm: …`.
ui_check() {
    local log="$1" out="$2"
    local n
    n="$(grep -acE "$UI_EVIDENCE_RX" "$out" 2>/dev/null || true)"
    if [ "${n:-0}" -ne 1 ]; then
        echo "# dòng '# term: ui …' khớp neo xuất hiện ${n:-0} lần (đòi 1)"
        return 1
    fi
    if ! grep -qE '^# gpu: create_2d ok scanout ok fill=307200 ' "$out"; then
        echo "# thiếu '# gpu: create_2d ok scanout ok fill=307200 …' ở ca UI"
        return 1
    fi
    if ! grep -qE '^# gpu: stats .* errors=0 timeouts=0' "$out"; then
        echo "# ca UI: thiếu '# gpu: stats … errors=0 timeouts=0'"
        return 1
    fi
    if [ ! -f "$SHOT_UI" ]; then
        echo "# ui-ppm: FAIL reason=no-shot" >>"$log"
        echo "# không có ảnh chụp UI $SHOT_UI để chấm" >&2
        return 1
    fi
    if "$PYTHON" "$HERE/ui_ppm.py" "$SHOT_UI" --evidence "$out" >"$LOGDIR/ui-ppm.log" 2>&1; then
        local checks ink
        checks="$(sed -n 's/^# ui_ppm: \([0-9][0-9]*\) kiểm.*/\1/p' "$LOGDIR/ui-ppm.log" | tail -1)"
        ink="$(sed -n 's/^# term: ui .* ink=\([0-9][0-9]*\) .*/\1/p' "$out" | tail -1)"
        sed 's/^/# ui-ppm: /' "$LOGDIR/ui-ppm.log" >>"$log"
        echo "# ui-ppm: PASS checks=${checks:-0} ink=${ink:-0} shot=$SHOT_UI" >>"$log"
    else
        sed 's/^/# ui-ppm: /' "$LOGDIR/ui-ppm.log" >>"$log"
        echo "# ui-ppm: FAIL" >>"$log"
        echo "# ui_ppm.py ĐỎ (log $LOGDIR/ui-ppm.log)" >&2
        return 1
    fi
    return 0
}

# `term_check <term-log> <out>` — chấm ca **terminal**: đúng một dòng evidence khớp neo, có
# `create_2d`/`stats errors=0`, và ảnh chụp PPM do `term_ppm.py` chấm theo **số đo của evidence**
# (số pixel chữ phải khớp `ink`/`model`). Nối kết quả vào `term-log` dưới dạng `# term-ppm: …`.
term_check() {
    local log="$1" out="$2" rc=0 n
    n="$(grep -cE -- "$TERM_EVIDENCE_RX" "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# dòng '# term: screen …' khớp neo xuất hiện ${n:-0} lần (đòi 1)"
        rc=1
    }
    if grep -qE '^# term: skip ' "$log"; then
        echo "# ca terminal mà có '# term: skip' (probe không thấy bàn phím)"
        rc=1
    fi
    grep -qE '^# gpu: create_2d ok scanout ok fill=307200 sha=[0-9a-f]{16} ok=1$' "$log" || {
        echo "# thiếu '# gpu: create_2d ok scanout ok fill=307200 …' ở ca terminal"
        rc=1
    }
    grep -qE '^# gpu: stats commands=[0-9]+ errors=0 timeouts=0 ' "$log" || {
        echo "# ca terminal: thiếu '# gpu: stats … errors=0 timeouts=0'"
        rc=1
    }
    if [ ! -f "$SHOT_TERM" ]; then
        echo "# term-ppm: FAIL reason=no-shot" >>"$log"
        echo "# không có ảnh chụp terminal $SHOT_TERM để chấm" >&2
        return 1
    fi
    if "$PYTHON" "$HERE/term_ppm.py" "$SHOT_TERM" --evidence "$out" >"$LOGDIR/term-ppm.log" 2>&1; then
        local checks ink
        checks="$(sed -n 's/^# term_ppm: \([0-9][0-9]*\) kiểm.*/\1/p' "$LOGDIR/term-ppm.log" | tail -1)"
        ink="$(sed -n 's/^# term: screen .* ink=\([0-9][0-9]*\) model=.*/\1/p' "$out" | tail -1)"
        sed 's/^/# term-ppm: /' "$LOGDIR/term-ppm.log" >>"$log"
        echo "# term-ppm: PASS checks=${checks:-0} ink=${ink:-0} shot=$SHOT_TERM" >>"$log"
    else
        sed 's/^/# term-ppm: /' "$LOGDIR/term-ppm.log" >>"$log"
        echo "# term-ppm: FAIL" >>"$log"
        echo "# term_ppm.py ĐỎ (log $LOGDIR/term-ppm.log)" >&2
        rc=1
    fi
    return "$rc"
}

# `build_image_gi` — ảnh **gộp** `--features product-gpu-input` (KT-435b), copy ra `$IMAGE_GI`.
# Vì sao build lần hai: cùng crate ảnh nhưng **feature** khác chọn rig khác trong kernel; ảnh
# `product-gpu` đã được copy ra `$IMAGE` (bền) trước lần build này nên ba lần boot đầu không đổi.
build_image_gi() {
    if [ "${KT423JB_SKIP_BUILD:-0}" = "1" ] && [ -f "$IMAGE_GI" ]; then
        return 0
    fi
    echo "# build ảnh gộp riscv64 (--features $FEATURES_GI)" >&2
    if ! (cd "$V2_ROOT/kernel" && cargo build --manifest-path "$V2_ROOT/kernel/Cargo.toml" -p vifast-kbin-riscv64 \
        --target "$TARGET" --release --features "$FEATURES_GI" --offline >"$LOGDIR/build-gi.log" 2>&1); then
        tail -25 "$LOGDIR/build-gi.log" >&2
        die "build ảnh $FEATURES_GI FAIL"
    fi
    cp "${CARGO_TARGET_DIR:-$V2_ROOT/kernel/target}/$TARGET/release/vifast-kbin-riscv64" "$IMAGE_GI"
}

# `boot_term_key <out> <kbd_log>` — boot ảnh **gộp**: GPU + bàn phím trong **một** tiến trình.
# `monitor-sendkey.py` mở monitor **trước** rồi chờ đúng `# input: ready` của khách để gửi
# `sendkey a`; runner chờ dòng `# term: key …` (framebuffer đã flush) **rồi** mới `screendump`.
boot_term_key() {
    local out="$1" kbd_log="$2" kpid
    # shellcheck source=/dev/null
    . "$HERE/qemu_guard.sh"
    qg_init || die "qemu_guard: không khởi tạo được"
    rm -f "$SOCK_KEY" "$SHOT_KEY" "$kbd_log" 2>/dev/null
    qg_tmp "$SOCK_KEY"
    qg_start "$out" 300 "$QEMU" -machine virt,aia=none,aclint=on -bios "$SBI" \
        -kernel "$IMAGE_GI" -nographic -cpu rv64 -m 128M -smp 1 -no-reboot \
        -device virtio-gpu-pci -device virtio-keyboard-pci -display none \
        -monitor "unix:$SOCK_KEY,server=on,wait=off" || {
        echo "# QEMU không khởi động được — $out" >&2
        return 1
    }
    local pid="$QG_LAST_PID" pg="$QG_LAST_PGID" i=0
    # Bơm phím **song song** với lúc khách boot (không `sleep` mù): helper chờ `# input: ready`.
    "$PYTHON" "$HERE/lib/monitor-sendkey.py" "$SOCK_KEY" "$out" 15000 "$kbd_log" 1 &
    kpid=$!
    while [ "$i" -lt 300 ] && kill -0 "$pid" 2>/dev/null; do
        grep -aq '^# term: key ' "$out" 2>/dev/null && break
        sleep 0.1
        i=$((i + 1))
    done
    local shot_ok=1
    if ! grep -aq '^# term: key ' "$out" 2>/dev/null; then
        echo "# không thấy '# term: key' sau $((i / 10)) s — bỏ screendump (log $out)" >&2
        shot_ok=0
    elif "$PYTHON" "$HERE/lib/screendump.py" "$SOCK_KEY" "$SHOT_KEY" "$LOGDIR/gpukey-shot.json" \
        >"$LOGDIR/gpukey-screendump.log" 2>&1; then
        :
    else
        echo "# screendump gpukey FAIL (log $LOGDIR/gpukey-screendump.log) — $out" >&2
        shot_ok=0
    fi
    i=0
    while [ "$i" -lt 150 ] && kill -0 "$pid" 2>/dev/null; do
        grep -aq '^# product gpu-input: srv_turns=.* srv_stop=exit' "$out" 2>/dev/null && break
        sleep 0.1
        i=$((i + 1))
    done
    qg_kill_group "$pg"
    wait "$pid" 2>/dev/null
    wait "$kpid" 2>/dev/null
    return "$shot_ok"
}

# `term_key_check <log> <out> <shot>` — chấm ca **phím → pixel** (`KT-435b`): dòng nghiệm thu do
# U-mode in, `sendkey` thật của runner, hai thiết bị trong **một** tiến trình, và ảnh PPM có
# **đúng glyph** ở ô `(23,7)` do `term_ppm.py --expect-key` kiểm từ nguồn font (`FONT8X16`, `KT-780`).
term_key_check() {
    local log="$1" out="$2" shot="$3" rc=0 n before after
    n="$(grep -cE -- "$TERM_KEY_EVIDENCE_RX" "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# dòng '# term: key a … ok=1' khớp neo xuất hiện ${n:-0} lần (đòi 1)"
        rc=1
    }
    n="$(grep -cE -- "$TERM_EVIDENCE_RX" "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# dòng '# term: screen …' khớp neo xuất hiện ${n:-0} lần (đòi 1)"
        rc=1
    }
    n="$(grep -cE '^# input: ready$' "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# '# input: ready' xuất hiện ${n:-0} lần (đòi 1): bàn phím không arm"
        rc=1
    }
    grep -qE '^# gpu: ready device=0x1050 ' "$log" || {
        echo "# thiếu '# gpu: ready device=0x1050 …' (GPU không lên)"
        rc=1
    }
    grep -qE '^# gpu: stats commands=[0-9]+ errors=0 timeouts=0 ' "$log" || {
        echo "# thiếu '# gpu: stats … errors=0 timeouts=0' (có lệnh 2D lỗi)"
        rc=1
    }
    grep -qE '^# product gpu: device=1$' "$log" || {
        echo "# thiếu '# product gpu: device=1' (kernel không gán BAR GPU)"
        rc=1
    }
    grep -qE '^# product input: device=1$' "$log" || {
        echo "# thiếu '# product input: device=1' (kernel không gán BAR bàn phím)"
        rc=1
    }
    grep -qE '^# product gpu-input: srv_turns=[0-9]+ srv_stop=exit exit_code=0$' "$log" || {
        echo "# thiếu '# product gpu-input: … srv_stop=exit exit_code=0' (tiến trình không thoát sạch)"
        rc=1
    }
    before="$(sed -n 's/^# term: key .* ink_before=\([0-9][0-9]*\) .*/\1/p' "$log" | tail -1)"
    after="$(sed -n 's/^# term: key .* ink_after=\([0-9][0-9]*\) .*/\1/p' "$log" | tail -1)"
    if [ -n "$before" ] && [ -n "$after" ] && [ "$after" -gt "$before" ]; then
        echo "# phím làm đổi framebuffer: ink_before=$before ink_after=$after delta=$((after - before))" >>"$log"
    else
        echo "# ink_after=${after:-?} không lớn hơn ink_before=${before:-?} — không có pixel mới"
        rc=1
    fi
    if [ ! -f "$shot" ]; then
        echo "# gpukey-ppm: FAIL reason=no-shot" >>"$log"
        echo "# không có ảnh chụp $shot để chấm" >&2
        return 1
    fi
    if "$PYTHON" "$HERE/term_ppm.py" "$shot" --evidence "$out" --expect-key a \
        --font "$V2_ROOT/lib/vifast-virtio/src/glyph8x16_table.rs" --cell 23,7 \
        >"$LOGDIR/gpukey-ppm.log" 2>&1; then
        local checks
        checks="$(sed -n 's/^# term_ppm: \([0-9][0-9]*\) kiểm.*/\1/p' "$LOGDIR/gpukey-ppm.log" | tail -1)"
        sed 's/^/# gpukey-ppm: /' "$LOGDIR/gpukey-ppm.log" >>"$log"
        echo "# gpukey-ppm: PASS checks=${checks:-0} ink_before=$before ink_after=$after shot=$shot" >>"$log"
    else
        sed 's/^/# gpukey-ppm: /' "$LOGDIR/gpukey-ppm.log" >>"$log"
        echo "# gpukey-ppm: FAIL" >>"$log"
        echo "# term_ppm.py --expect-key ĐỎ (log $LOGDIR/gpukey-ppm.log)" >&2
        rc=1
    fi
    return "$rc"
}

# `append_boot <log> <out>` — nối marker + `boot=ok` + mọi dòng `# gpu:`/`# product gpu:`/`# term:`.
append_boot() {
    local log="$1" out="$2" plan
    plan="$(grep -cE -- "$MARKER" "$out" || true)"
    if [ "${plan:-0}" -ge 1 ] && ! grep -qE '^not ok ' "$out" && ! grep -q 'PANIC' "$out"; then
        echo "# qemu boot=ok arch=$ARCH marker=1 log=$out" >>"$log"
    fi
    grep -E '^# (gpu|product gpu|term|input|product input|product gpu-input):' "$out" >>"$log" 2>/dev/null || true
}

# `ppm_check <log>` — chấm **ảnh chụp** bằng `gpu_ppm.py` (toàn bộ pixel, không lấy mẫu); nối
# kết quả vào log chấm điểm dưới dạng `# ppm: …` + một dòng tổng kết `# gpu-ppm: PASS|FAIL`.
ppm_check() {
    local log="$1" rc=0
    if [ ! -f "$SHOT" ]; then
        echo "# gpu-ppm: FAIL reason=no-shot" >>"$log"
        echo "# không có ảnh chụp $SHOT để chấm PPM" >&2
        return 1
    fi
    if "$PYTHON" "$HERE/gpu_ppm.py" "$SHOT" >"$LOGDIR/ppm.log" 2>&1; then
        local checks
        checks="$(sed -n 's/^# gpu_ppm: \([0-9][0-9]*\) kiểm.*/\1/p' "$LOGDIR/ppm.log" | tail -1)"
        sed 's/^/# ppm: /' "$LOGDIR/ppm.log" >>"$log"
        echo "# gpu-ppm: PASS checks=${checks:-0} shot=$SHOT" >>"$log"
    else
        sed 's/^/# ppm: /' "$LOGDIR/ppm.log" >>"$log"
        echo "# gpu-ppm: FAIL" >>"$log"
        echo "# gpu_ppm.py ĐỎ (log $LOGDIR/ppm.log)" >&2
        rc=1
    fi
    return "$rc"
}

# `evidence_floors <log>` — điều kiện **nội dung** của ảnh GPU thật: sha khác 0, đủ 6 lệnh 2D,
# 0 lỗi/timeout, và PPM đã được chấm XANH.
evidence_floors() {
    local log="$1" bad=0 n
    n="$(grep -cE '^# gpu: create_2d ' "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# '# gpu: create_2d …' xuất hiện ${n:-0} lần (đòi 1)"
        bad=1
    }
    if grep -qE '^# gpu: create_2d .*sha=0{16} ' "$log"; then
        echo "# sha = 0 — framebuffer không được băm từ nội dung đã tô"
        bad=1
    fi
    n="$(grep -cE '^# gpu: ready ' "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# '# gpu: ready …' xuất hiện ${n:-0} lần (đòi 1): driver không lên đủ"
        bad=1
    }
    grep -qE '^# gpu: stats commands=[0-9]+ errors=0 timeouts=0 ' "$log" || {
        echo "# thiếu '# gpu: stats … errors=0 timeouts=0' (có lệnh 2D lỗi/timeout)"
        bad=1
    }
    grep -qE '^# product gpu: srv_turns=[0-9]+ srv_stop=exit exit_code=0$' "$log" || {
        echo "# thiếu '# product gpu: … srv_stop=exit exit_code=0' (tiến trình không thoát sạch)"
        bad=1
    }
    n="$(grep -cE '^# gpu: no device' "$log" || true)"
    [ "${n:-0}" -eq 0 ] || {
        echo "# ca dương mà có '# gpu: no device' (${n:-0} dòng)"
        bad=1
    }
    grep -qE '^# gpu-ppm: PASS checks=[0-9]+ ' "$log" || {
        echo "# thiếu '# gpu-ppm: PASS checks=<n>' (ảnh chụp không được chấm/không khớp bốn vùng màu)"
        bad=1
    }
    return "$bad"
}

main() {
    mkdir -p "$LOGDIR" 2>/dev/null || true
    find_tools
    local log="$LOGDIR/kt423jb-gpu.log"
    : >"$log"
    guard_static "$log"
    build_image
    [ -f "$IMAGE" ] || die "không thấy ảnh $IMAGE"
    # **`KT-435b`** — giữ **bản sao bền** của ảnh `product-gpu` trước khi build ảnh gộp (cùng
    # `CARGO_TARGET_DIR`, build lần hai sẽ ghi đè tệp target).
    cp "$IMAGE" "$LOGDIR/image-product-gpu.bin" || die "không sao được ảnh product-gpu"
    IMAGE="$LOGDIR/image-product-gpu.bin"

    echo "# boot 1/2: CÓ -device virtio-gpu-pci + screendump" >&2
    boot_with_gpu "$LOGDIR/boot-dev.log"
    # Kết quả `screendump` (có tên): lấy **nguyên văn** dòng của helper, không chép số.
    if [ -f "$LOGDIR/screendump.log" ] && grep -qE '^screendump ok ' "$LOGDIR/screendump.log"; then
        sed -n 's/^screendump ok /# guard screendump=ok /p' "$LOGDIR/screendump.log" >>"$log"
    else
        echo "# guard screendump=fail" >>"$log"
    fi
    append_boot "$log" "$LOGDIR/boot-dev.log"

    echo "# boot 2/2: VẮNG -device virtio-gpu-pci (ca âm)" >&2
    boot_no_device "$LOGDIR/boot-nodev.log"
    append_boot "$log" "$LOGDIR/boot-nodev.log"

    echo "# boot 3/3: CÓ virtio-keyboard-pci ⇒ màn hình TERMINAL (KT-435)" >&2
    boot_term "$LOGDIR/boot-term.log"
    if [ -f "$LOGDIR/term-screendump.log" ] && grep -qE '^screendump ok ' "$LOGDIR/term-screendump.log"; then
        sed -n 's/^screendump ok /# guard screendump_term=ok /p' "$LOGDIR/term-screendump.log" >>"$log"
    else
        echo "# guard screendump_term=fail" >>"$log"
    fi
    local term_log="$LOGDIR/kt435-term.log"
    : >"$term_log"
    append_boot "$term_log" "$LOGDIR/boot-term.log"

    local bad=0
    # Ca dương: 1 `boot=ok` của lần boot **có** GPU + dòng evidence + ảnh PPM đã chấm.
    local pos_log="$LOGDIR/kt423jb-gpu-dev.log"
    : >"$pos_log"
    grep -E '^# guard' "$log" >>"$pos_log" 2>/dev/null || true
    grep -E '^# qemu boot=ok ' "$log" | head -1 >>"$pos_log" 2>/dev/null || true
    grep -E '^# (gpu|product gpu):' "$LOGDIR/boot-dev.log" >>"$pos_log" 2>/dev/null || true
    ppm_check "$pos_log" || bad=1
    if ! ds_positive_check "$pos_log" "$KIND" "$EVIDENCE_RX"; then
        bad=1
    fi
    if ! evidence_floors "$pos_log"; then
        bad=1
    fi
    # Ca âm: chấm trên log riêng của lần boot vắng thiết bị.
    local neg_log="$LOGDIR/kt423jb-gpu-nodev.log"
    : >"$neg_log"
    grep -E '^# guard' "$log" >>"$neg_log" 2>/dev/null || true
    grep -E '^# qemu boot=ok ' "$log" | tail -1 >>"$neg_log" 2>/dev/null || true
    grep -E '^# (gpu|product gpu):' "$LOGDIR/boot-nodev.log" >>"$neg_log" 2>/dev/null || true
    if ! ds_negative_check "$neg_log" "$KIND" "$EVIDENCE_RX_NEG"; then
        bad=1
    fi
    # Ca **terminal** (`KT-435`): log riêng + ảnh chụp riêng, chấm bằng `term_ppm.py`.
    local term_ok=0
    if term_check "$term_log" "$LOGDIR/boot-term.log"; then
        term_ok=1
    else
        bad=1
    fi
    # **`KT-435b`** — ca **thứ tư**: ảnh **gộp** GPU + bàn phím, chứng minh "phím → pixel" trong
    # **một** tiến trình U-mode. `sendkey a` (monitor) → `EV_KEY` → echo vào terminal → flush →
    # PPM có **đúng glyph** ở ô (23,7); dòng `# term: key … ink_before=… ink_after=… ok=1` do
    # chính U-mode in.
    echo "# boot 4/4: ảnh gộp product-gpu-input — phím → pixel trong MỘT tiến trình (KT-435b)" >&2
    build_image_gi
    [ -f "$IMAGE_GI" ] || die "không thấy ảnh gộp $IMAGE_GI"
    boot_term_key "$LOGDIR/boot-gpukey.log" "$KBD_LOG"
    local gpukey_ok=0 key_log="$LOGDIR/kt435b-gpukey.log"
    : >"$key_log"
    grep -E '^# guard' "$log" >>"$key_log" 2>/dev/null || true
    local kbd_line
    kbd_line="$(grep -E '^i=[0-9]+ ok ready_ms=[0-9]+ send_ms=[0-9]+$' "$KBD_LOG" 2>/dev/null | tail -1)"
    if [ -n "$kbd_line" ]; then
        echo "# guard sendkey=ok $(printf '%s' "$kbd_line" | sed 's/^i=[0-9]* ok //')" >>"$key_log"
    else
        echo "# guard sendkey=fail reason=$(tail -1 "$KBD_LOG" 2>/dev/null | sed 's/^i=[0-9]* fail reason=//')" >>"$key_log"
    fi
    grep -E '^# qemu boot=ok ' "$log" | head -1 >>"$key_log" 2>/dev/null || true
    grep -E '^# (gpu|product gpu|term|input|product input|product gpu-input):' "$LOGDIR/boot-gpukey.log" >>"$key_log" 2>/dev/null || true
    if [ -f "$LOGDIR/gpukey-screendump.log" ] && grep -qE '^screendump ok ' "$LOGDIR/gpukey-screendump.log"; then
        sed -n 's/^screendump ok /# guard screendump_gpukey=ok /p' "$LOGDIR/gpukey-screendump.log" >>"$key_log"
    else
        echo "# guard screendump_gpukey=fail" >>"$key_log"
    fi
    if term_key_check "$key_log" "$LOGDIR/boot-gpukey.log" "$SHOT_KEY"; then
        gpukey_ok=1
    else
        bad=1
    fi
    # **`KT-760`** — ca **thứ năm**: cây Semantic UI trong guest, font 16×16 tiếng Việt + CJK.
    # Tín hiệu kịch bản **riêng** (`-device virtio-rng-pci`) nên hai ca cũ không đổi; ảnh chụp là
    # **PPM riêng** `ui.ppm` (bài học `KT-754`: không ghi đè ảnh ca terminal).
    echo "# boot 5/5: ảnh product-gpu + virtio-rng — cây Semantic UI 16×16 tiếng Việt/CJK (KT-760)" >&2
    boot_ui "$LOGDIR/boot-ui.log"
    local ui_ok=0 ui_log="$LOGDIR/kt760-ui.log"
    : >"$ui_log"
    grep -E '^# guard' "$log" >>"$ui_log" 2>/dev/null || true
    grep -E '^# qemu boot=ok ' "$log" | head -1 >>"$ui_log" 2>/dev/null || true
    grep -E '^# (gpu|product gpu|term):' "$LOGDIR/boot-ui.log" >>"$ui_log" 2>/dev/null || true
    if [ -f "$LOGDIR/ui-screendump.log" ] && grep -qE '^screendump ok ' "$LOGDIR/ui-screendump.log"; then
        sed -n 's/^screendump ok /# guard screendump_ui=ok /p' "$LOGDIR/ui-screendump.log" >>"$ui_log"
    else
        echo "# guard screendump_ui=fail" >>"$ui_log"
    fi
    if ui_check "$ui_log" "$LOGDIR/boot-ui.log"; then
        ui_ok=1
    else
        bad=1
    fi
    if [ "$bad" -eq 0 ] && [ "$term_ok" -eq 1 ] && [ "$gpukey_ok" -eq 1 ] && [ "$ui_ok" -eq 1 ]; then
        echo "ok 1 - gpu.sh: virtio-gpu vẽ ở U-mode (4 vùng màu đúng trên PPM) + ca âm vắng thiết bị"
        echo "ok 2 - gpu.sh: terminal đồ hoạ 80×24 vẽ bằng glyph 8×16 (PPM có chữ Việt đủ dấu, pixel khớp mô hình)"
        echo "ok 3 - gpu.sh: ảnh gộp product-gpu-input — phím 'a' thành pixel trong MỘT tiến trình (PPM đúng glyph ở ô 23,7)"
        echo "ok 4 - gpu.sh: cây Semantic UI trong guest bằng font 16×16 (PPM có chữ tiếng Việt/CJK, mực khớp evidence)"
        echo "# log: $pos_log $neg_log $term_log $key_log $ui_log"
        return 0
    fi
    echo "not ok 1 - gpu.sh: bằng chứng U-mode/PPM ĐỎ (log $pos_log)" >&2
    return 1
}

case "${1:-}" in
--red-selftest)
    local_rc=0
    ds_selfcheck gpu.sh "$KIND" "$EVIDENCE_RX" "$EVIDENCE_RX_NEG" || local_rc=1
    if command -v python3 >/dev/null 2>&1; then
        if ! python3 "$HERE/gpu_ppm.py" --ppm-selftest; then
            local_rc=1
        fi
        # `KT-435`/`KT-435b` — ca dương + âm của bộ chấm **terminal** và **phím → pixel**
        # (`term_ppm.py --selftest`, 15 ca; không QEMU).
        if ! python3 "$HERE/term_ppm.py" --selftest >/dev/null 2>&1; then
            echo "# term_ppm.py --selftest ĐỎ (ca terminal)" >&2
            local_rc=1
        fi
        # **`KT-760`** — ca tự kiểm của bộ chấm **cây UI** (13 ca; không QEMU).
        if ! python3 "$HERE/ui_ppm.py" --selftest >/dev/null 2>&1; then
            echo "# ui_ppm.py --selftest ĐỎ (ca UI)" >&2
            local_rc=1
        fi
    else
        # **D2-372** — fail-closed: thiếu python3 là **thiếu ca kiểm**, không phải "bỏ qua rồi xanh".
        # 6 ca `gpu_ppm` + 15 ca `term_ppm` + 13 ca `ui_ppm` tự kiểm không chạy ⇒ vẫn phải **đỏ**.
        echo "# không có python3 — KHÔNG chạy được 6 + 15 + 13 ca tự kiểm PPM ⇒ ĐỎ (fail-closed)" >&2
        local_rc=1
    fi
    exit "$local_rc"
    ;;
--check-log)
    [ -n "${2:-}" ] || die "--check-log cần đường dẫn log"
    if [ "${3:-positive}" = negative ]; then
        if ds_negative_check "$2" "$KIND" "$EVIDENCE_RX_NEG" >/dev/null 2>&1; then
            echo "not ok - --check-log negative: log ĐỎ giả bị nhận XANH" >&2
            exit 1
        fi
        echo "ok - --check-log negative: log bị từ chối đúng"
        exit 0
    fi
    ds_positive_check "$2" "$KIND" "$EVIDENCE_RX" || exit 1
    evidence_floors "$2" || exit 1
    echo "ok - --check-log positive"
    exit 0
    ;;
--help | -h)
    sed -n 's/^# \{0,1\}//p' "$0" | sed -n '1,45p'
    exit 0
    ;;
"")
    main
    ;;
*)
    die "tham số lạ: $1"
    ;;
esac
