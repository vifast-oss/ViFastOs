#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **`KT-423j-b`** (`D2-271` cutover #3) — `input.sh`: bằng chứng **runtime** rằng driver
# **`virtio-keyboard` chạy ở U-mode** và **đọc được phím thật** trên ảnh sản phẩm riscv64.
#
# # Vì sao runner này thay bộ kiểm của `KT-423f`
#
# `KT-423f` chỉ kiểm **phía giảm**: driver đã rời kernel (`kernel_refs=0`, `kernel_toml=0`) và ảnh
# boot **không** in `# input:`. Bộ kiểm đó **xanh cả khi không ai** mở bàn phím — nó không phân
# biệt "cutover xong" với "bàn phím đã mất". `KT-423j-b` nối `inputsrv` U-mode vào ảnh thật
# (feature `product-input`), nên phép kiểm nay đòi **cả hai** phía:
#
#   * **giảm** — 0 tham chiếu `virtio_input`/`virtio-input` trong `v2/kernel/**/*.rs`, 0 dependency
#     `vifast-virtio` trong `v2/kernel/*/Cargo.toml` (hard DoD `KT-423f`, không đổi);
#   * **tăng** — dòng evidence do **chính U-mode** in sau khi HMP `sendkey a` bơm phím vào thiết bị:
#     `# input: key a code=30 ascii=0x61 value=1 rounds=… events=1 … errors=0 …`, cộng
#     `# input: ready` (đệm đã arm) và `# product input: u-mode rig … tcb=<n>` (kernel đã cấp cap).
#
# # `KT-435` — phím đi tiếp thành **byte terminal** (`# term: key …`)
#
# Cùng lần boot, `input_qemu` đẩy sự kiện `EV_KEY` vừa đọc qua `TermIn` (`vifast_inputsrv::term`)
# rồi lấy lại **đúng** byte bằng `term.get` — hợp đồng `spec/protocols/term.vidl` (`put`/`get`,
# `status | (len << 8)`), không đổi ABI. Bằng chứng là dòng `# term: key a code=30 ascii=0x61
# echo=a fed=1 get=0x100 bytes=1 pending=0 drops=0 ok=1`: nó chỉ xuất hiện khi **phím thật** đã
# thành byte của terminal. (Nửa **hiển thị** — byte → glyph trên framebuffer — chấm bằng ảnh PPM ở
# `gpu.sh` ca `KT-435`; rig `product-input` không có cap `virtio-gpu` nên không tự vẽ được.)
#
# # Ca âm (bắt buộc): ảnh **vắng** `-device virtio-keyboard-pci`
#
# Cùng ảnh, bỏ `-device`: boot vẫn tới shell, kernel in `# product input: no device (chay tiep
# khong input)`, và log **0** dòng `# input:` — chứng minh dòng evidence dương **không thể** sinh
# khi không có thiết bị (nếu U-mode chỉ in hằng số thì ca này ĐỎ).
#
# # Cách bơm phím (không `sleep` mù)
#
# `-monitor unix:<sock>,server=on,wait=off` + `lib/monitor-sendkey.py`: nối monitor **trước**,
# chờ đúng dòng `# input: ready` do khách in (sau khi arm đủ 8 đệm), rồi gửi `sendkey a` trên
# kết nối đã mở — hết cửa sổ flake `KT-348b`.
#
# Dùng:
#   bash v2/test/boot/input.sh                  # guard + host test + 2 lần boot QEMU (PASS/FAIL)
#   bash v2/test/boot/input.sh --red-selftest   # 1 dương + 15 âm trên log tổng hợp (không QEMU)
#   bash v2/test/boot/input.sh --check-log <log> [positive|negative]
#   KT423JB_SKIP_BUILD=1 bash v2/test/boot/input.sh     # dùng ảnh đã build
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=../../bin/lib/os-root.sh
. "$HERE/../../bin/lib/os-root.sh"
os_root_init "$HERE"
V2_ROOT="$OS_SRC"
KIND=input
ARCH=riscv64
TARGET=riscv64gc-unknown-none-elf
CRATE=vifast-inputsrv
FEATURES=product-input
MARKER='# k3 shell: handoff'
# Neo evidence của U-mode — **một** dòng, mọi trường do driver đo từ thiết bị (`code`/`ascii`
# đến từ phím `sendkey a`, không phải hằng của chương trình).
EVIDENCE_RX='^# input: key a code=30 ascii=0x61 value=1 rounds=[0-9]+ events=[0-9]+ syncs=[0-9]+ key_downs=1 errors=0 len_mismatch=0 id_mismatch=0 notifies=[0-9]+$'
# Neo **ca âm**: dòng của kernel (`# product input: no device …`) **và** dòng U-mode
# (`# input: no device …` khi chương trình chạy mà thiếu thiết bị) — cả hai là fallback **có tên**.
EVIDENCE_RX_NEG='^# (product )?input: no device'
#: Neo **`KT-435`**: phím `sendkey a` đã thành **byte terminal** qua `term.vidl` (`term.get`).
TERM_EVIDENCE_RX='^# term: key a code=30 ascii=0x61 echo=a fed=1 get=0x[0-9a-f]+ bytes=1 pending=0 drops=0 ok=1$'
LOGDIR="${KT423JB_LOGDIR:-${V2_RUN_TMP:-${TMPDIR:-/tmp}}/kt423jb-${KIND}}"
IMAGE="${KT423JB_IMAGE:-${CARGO_TARGET_DIR:-$V2_ROOT/kernel/target}/$TARGET/release/vifast-kbin-riscv64}"
SBI="${OPENSBI:-}"
SOCK="${TMPDIR:-/tmp}/kt423jb-input-$$.sock"
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin:$PATH"

# shellcheck source=lib/driver-removal.sh
. "$HERE/lib/driver-removal.sh"
# shellcheck source=lib/dev-srv.sh
. "$HERE/lib/dev-srv.sh"

die() {
    echo "input.sh: $*" >&2
    exit 2
}

find_tools() {
    QEMU="$(command -v qemu-system-riscv64 || true)"
    [ -n "$QEMU" ] || die "không có qemu-system-riscv64"
    QEMU_VERSION="$("$QEMU" --version 2>/dev/null | sed -n '1s/.*version \([0-9][0-9]*\.[0-9][0-9]*\).*/\1/p')"
    [ -n "$QEMU_VERSION" ] || die "không đọc được phiên bản QEMU"
    PYTHON="$(command -v python3 || true)"
    [ -n "$PYTHON" ] || die "không có python3 (cần để gửi lệnh monitor)"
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

# `build_image` — ảnh sản phẩm `--features product-input` (KHÔNG `--bin`): bin sản phẩm
# `vifast-kbin-riscv64`, không phải ảnh ktest.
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

# `boot_with_key <out> <kbd_log>` — boot **có** bàn phím + bơm `sendkey a` qua monitor, rồi dừng
# QEMU một khi ảnh in xong song song dòng evidence/exit. Trả 0 luôn; phép kiểm nằm trên log.
boot_with_key() {
    local out="$1" kbd_log="$2"
    # shellcheck source=/dev/null
    . "$HERE/qemu_guard.sh"
    qg_init || die "qemu_guard: không khởi tạo được"
    rm -f "$SOCK" 2>/dev/null
    qg_tmp "$SOCK"
    qg_start "$out" 200 "$QEMU" -machine virt,aia=none,aclint=on -bios "$SBI" \
        -kernel "$IMAGE" -nographic -cpu rv64 -m 128M -smp 1 -no-reboot \
        -device virtio-keyboard-pci \
        -monitor "unix:$SOCK,server=on,wait=off" || {
        echo "# QEMU không khởi động được (rc=$?) — $out" >&2
        return 1
    }
    local pid="$QG_LAST_PID" pg="$QG_LAST_PGID"
    # `monitor-sendkey.py` chờ đúng `# input: ready` rồi gửi `sendkey a` trên kết nối đã mở.
    if ! "$PYTHON" "$HERE/lib/monitor-sendkey.py" "$SOCK" "$out" 15000 "$kbd_log" 1; then
        echo "# sendkey FAIL (kbd=$kbd_log) — $out" >&2
        qg_kill_group "$pg"
        wait "$pid" 2>/dev/null
        return 1
    fi
    # Chờ phím được xử lý **và** tiến trình thoát (dòng `srv_stop=exit` do kernel in sau đó) —
    # không `sleep` mù; dừng QEMU sau mốc này mới không cắt mất dòng evidence cuối.
    local i=0
    while [ "$i" -lt 150 ] && kill -0 "$pid" 2>/dev/null; do
        grep -aq '^# product input: srv_turns=.* srv_stop=exit' "$out" 2>/dev/null && break
        sleep 0.1
        i=$((i + 1))
    done
    qg_kill_group "$pg"
    wait "$pid" 2>/dev/null
    return 0
}

# `boot_no_device <out>` — cùng ảnh, **vắng** `-device virtio-keyboard-pci` (ca âm).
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

# `append_boot <log> <out>` — nối marker + `boot=ok` + mọi dòng `# input:`/`# product input:`.
append_boot() {
    local log="$1" out="$2" plan
    plan="$(grep -cE -- "$MARKER" "$out" || true)"
    if [ "${plan:-0}" -ge 1 ] && ! grep -qE '^not ok ' "$out" && ! grep -q 'PANIC' "$out"; then
        echo "# qemu boot=ok arch=$ARCH marker=1 log=$out" >>"$log"
    fi
    grep -E '^# (input|product input|term):' "$out" >>"$log" 2>/dev/null || true
}

# `evidence_floors <log>` — điều kiện **số** của phím thật: đúng một `ready`, đúng một phím,
# bộ đếm sạch, và `sendkey` thật sự đã gửi (kbd log của runner).
evidence_floors() {
    local log="$1" bad=0 n
    n="$(grep -cE '^# input: ready$' "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# '# input: ready' xuất hiện ${n:-0} lần (đòi 1): driver không arm đệm đúng lúc"
        bad=1
    }
    n="$(grep -cE '^# input: key ' "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# '# input: key …' xuất hiện ${n:-0} lần (đòi 1): không có phím thật"
        bad=1
    }
    if grep -qE '^# input: none' "$log"; then
        echo "# có '# input: none' — hết ngân sách poll mà không thấy phím (sendkey không tới)"
        bad=1
    fi
    n="$(grep -cE -- "$EVIDENCE_RX_NEG" "$log" || true)"
    [ "${n:-0}" -eq 0 ] || {
        echo "# ca dương mà có '# input: no device' (${n:-0} dòng)"
        bad=1
    }
    grep -qE '^# guard sendkey=ok ready_ms=[0-9]+ send_ms=[0-9]+$' "$log" || {
        echo "# thiếu '# guard sendkey=ok …' (monitor không gửi được phím)"
        bad=1
    }
    grep -qE '^# product input: srv_turns=[0-9]+ srv_stop=exit exit_code=0$' "$log" || {
        echo "# thiếu '# product input: … srv_stop=exit exit_code=0' (tiến trình không thoát sạch)"
        bad=1
    }
    # **`KT-435`** — phím phải đi tiếp thành **byte terminal** (`term.vidl`), không dừng ở `EV_KEY`.
    n="$(grep -cE -- "$TERM_EVIDENCE_RX" "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# '# term: key a … echo=a … ok=1' xuất hiện ${n:-0} lần (đòi 1): phím chưa thành byte terminal"
        bad=1
    }
    return "$bad"
}

main() {
    mkdir -p "$LOGDIR" 2>/dev/null || true
    find_tools
    local log="$LOGDIR/kt423jb-input.log"
    : >"$log"
    guard_static "$log"
    build_image
    [ -f "$IMAGE" ] || die "không thấy ảnh $IMAGE"

    echo "# boot 1/2: CÓ -device virtio-keyboard-pci + sendkey a" >&2
    boot_with_key "$LOGDIR/boot-dev.log" "$LOGDIR/kbd-dev.log"
    # Bằng chứng `sendkey` của runner được nối vào log chấm điểm — **có tên** (không im lặng).
    local kbd_line
    kbd_line="$(grep -E '^i=[0-9]+ ok ready_ms=[0-9]+ send_ms=[0-9]+$' "$LOGDIR/kbd-dev.log" 2>/dev/null | tail -1)"
    if [ -n "$kbd_line" ]; then
        echo "# guard sendkey=ok $(printf '%s' "$kbd_line" | sed 's/^i=[0-9]* ok //')" >>"$log"
    else
        echo "# guard sendkey=fail reason=$(tail -1 "$LOGDIR/kbd-dev.log" 2>/dev/null | sed 's/^i=[0-9]* fail reason=//')" >>"$log"
    fi
    append_boot "$log" "$LOGDIR/boot-dev.log"

    echo "# boot 2/2: VẮNG -device virtio-keyboard-pci (ca âm)" >&2
    boot_no_device "$LOGDIR/boot-nodev.log"
    append_boot "$log" "$LOGDIR/boot-nodev.log"

    local bad=0
    # Ca âm: chấm trên **log riêng** của lần boot vắng thiết bị.
    local neg_log="$LOGDIR/kt423jb-input-nodev.log"
    : >"$neg_log"
    grep -E '^# guard' "$log" >>"$neg_log" 2>/dev/null || true
    grep -E '^# qemu boot=ok ' "$log" | tail -1 >>"$neg_log" 2>/dev/null || true
    grep -E '^# (input|product input|term):' "$LOGDIR/boot-nodev.log" >>"$neg_log" 2>/dev/null || true
    if ! ds_negative_check "$neg_log" "$KIND" "$EVIDENCE_RX_NEG"; then
        bad=1
    fi
    # Ca dương: 1 dòng `boot=ok` của lần boot **có** thiết bị (không đếm dòng của ca âm).
    local pos_log="$LOGDIR/kt423jb-input-dev.log"
    : >"$pos_log"
    grep -E '^# guard' "$log" >>"$pos_log" 2>/dev/null || true
    grep -E '^# qemu boot=ok ' "$log" | head -1 >>"$pos_log" 2>/dev/null || true
    grep -E '^# (input|product input|term):' "$LOGDIR/boot-dev.log" >>"$pos_log" 2>/dev/null || true
    if ! ds_positive_check "$pos_log" "$KIND" "$EVIDENCE_RX"; then
        bad=1
    fi
    if ! evidence_floors "$pos_log"; then
        bad=1
    fi
    if [ "$bad" -eq 0 ]; then
        echo "ok 1 - input.sh: virtio-keyboard chạy ở U-mode, phím 'a' thật từ sendkey + ca âm vắng thiết bị"
        echo "# log: $pos_log $neg_log"
        return 0
    fi
    echo "not ok 1 - input.sh: bằng chứng U-mode/bàn phím ĐỎ (log $pos_log)" >&2
    return 1
}

case "${1:-}" in
--red-selftest)
    ds_selfcheck input.sh "$KIND" "$EVIDENCE_RX" "$EVIDENCE_RX_NEG"
    exit $?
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
