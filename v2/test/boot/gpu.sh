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
#   * **giảm** — 0 tham chiếu `virtio_gpu`/`virtio-gpu`/`virtio::gpu::` trong `v2/kernel/**/*.rs`,
#     0 dependency `vifast-virtio` trong `v2/kernel/*/Cargo.toml` (hard DoD `KT-423f`);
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
# # `KT-435` — ca **thứ ba**: màn hình **terminal đồ hoạ** (80×24, glyph 8×8)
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
# Ca cũ (chỉ `-device virtio-gpu-pci`) **giữ nguyên** bốn vùng màu + `gpu_ppm.py` — không hồi quy.
#
# Dùng:
#   bash v2/test/boot/gpu.sh                  # guard + host test + screendump + 3 lần boot QEMU
#   bash v2/test/boot/gpu.sh --red-selftest   # 16 ca log + 6 ca PPM + 10 ca terminal (không QEMU)
#   bash v2/test/boot/gpu.sh --check-log <log> [positive|negative]
#   KT423JB_SKIP_BUILD=1 bash v2/test/boot/gpu.sh     # dùng ảnh đã build
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
V2_ROOT="$(cd "$HERE/../.." && pwd)"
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

# `append_boot <log> <out>` — nối marker + `boot=ok` + mọi dòng `# gpu:`/`# product gpu:`/`# term:`.
append_boot() {
    local log="$1" out="$2" plan
    plan="$(grep -cE -- "$MARKER" "$out" || true)"
    if [ "${plan:-0}" -ge 1 ] && ! grep -qE '^not ok ' "$out" && ! grep -q 'PANIC' "$out"; then
        echo "# qemu boot=ok arch=$ARCH marker=1 log=$out" >>"$log"
    fi
    grep -E '^# (gpu|product gpu|term):' "$out" >>"$log" 2>/dev/null || true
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
    if [ "$bad" -eq 0 ] && [ "$term_ok" -eq 1 ]; then
        echo "ok 1 - gpu.sh: virtio-gpu vẽ ở U-mode (4 vùng màu đúng trên PPM) + ca âm vắng thiết bị"
        echo "ok 2 - gpu.sh: terminal đồ hoạ 80×24 vẽ bằng glyph 8×8 (PPM có chữ, số pixel khớp mô hình)"
        echo "# log: $pos_log $neg_log $term_log"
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
        # `KT-435` — 1 ca dương + 9 ca âm của bộ chấm **terminal** (không QEMU).
        if ! python3 "$HERE/term_ppm.py" --selftest >/dev/null 2>&1; then
            echo "# term_ppm.py --selftest ĐỎ (ca terminal)" >&2
            local_rc=1
        fi
    else
        echo "# không có python3 — bỏ 6 ca tự kiểm bộ so PPM + 10 ca terminal" >&2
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
