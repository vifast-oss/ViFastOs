#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **`KT-423f`** (`D2-271` cutover #3) — `gpu-x86_64.sh`: bằng chứng driver **`virtio-gpu` đã rời kernel x86_64** và crate U-mode
# `vifast-gpusrv` (dùng chung mọi arch) là chủ sở hữu duy nhất của thiết bị.
#
# # Vì sao viết lại
#
# Bản trước (`KT-337`) boot ảnh x86_64 **có** `--features gpu` (`virtio_gpu.rs` **trong kernel**) rồi
# chụp PPM. `KT-423f` xoá `virtio_gpu.rs` khỏi `v2/kernel/vifast-plat-x86_64` và `kbin-x86_64`;
# driver chỉ còn ở U-mode (`v2/user/gpusrv`). `KT-423f` xoá driver đó khỏi `v2/kernel/` (cùng `virtio_input`/`virtio_console`/
# `virtio_blk`); giữ bộ kiểm cũ nghĩa là **kiểm một thứ không còn tồn tại**. Runner này thay
# bằng bất biến **của cutover**, đo trên **mã thật**:
#
#   1. `# guard kernel_refs=0` — `v2/kernel/**/*.rs` **0** tham chiếu `virtio_gpu`/`virtio-gpu`;
#   2. `# guard kernel_toml=0` — `v2/kernel/*/Cargo.toml` **0** dependency `vifast-virtio`
#      (hard DoD của `KT-423f`: driver không còn được link vào kernel);
#   3. `# guard umode_crate=vifast-gpusrv … present=1` + `cargo check --target
#      riscv64gc-unknown-none-elf` — crate U-mode sở hữu thiết bị **còn đó và build được**;
#   4. `# guard host_tests=… tests_ran=<n> ok=1` — host test của crate U-mode **xanh**;
#   5. `# qemu marker=…` — **boot QEMU thật** ảnh `ktest` x86_64 **có** `-device virtio-gpu-pci`: ảnh
#      vẫn tới marker (kernel không còn driver vẫn boot) và in **0** dòng `# gpu:`.
#
# # Nợ đã ghi (thay đổi phạm vi, không nới ngưỡng)
#
# Bằng chứng **điểm ảnh** (PPM) và **phím thật** của bản trước chỉ có thể sinh bởi driver **đang
# chạy**: nay driver ở U-mode (`v2/user/gpusrv`, `KT-423`) nhưng **chưa** có chương trình/rig
# nối nó vào ảnh (`suite-devsrv` — xem báo cáo `KT-423f`, mục "nợ"). Vì vậy runner **không**
# chấm PPM nữa; thay vào đó nó chấm **nguồn sự thật của cutover** (không còn driver kernel, crate
# U-mode còn và xanh). PPM sẽ trở lại cùng `suite-devsrv` (task nối ảnh U-mode kế tiếp).
#
# Dùng:
#   bash v2/test/boot/gpu-x86_64.sh          # guard + boot QEMU (PASS/FAIL)
#   KT337_NEGATIVE=1 bash v2/test/boot/gpu-x86_64.sh   # thêm 2 ca âm (boot không GPU + log giả)
#   bash v2/test/boot/gpu-x86_64.sh --check-log <log> [positive|negative]
#   KT337_SKIP_BUILD=1 bash v2/test/boot/gpu.sh     # dùng ảnh đã build
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=../../bin/lib/os-root.sh
. "$HERE/../../bin/lib/os-root.sh"
os_root_init "$HERE"
V2_ROOT="$OS_SRC"
KIND=gpu
ARCH=x86_64
TARGET=x86_64-unknown-none
CRATE=vifast-gpusrv
SUITE=shell
TAP_TESTS="${EXPECT_TESTS:-71}" # ảnh `suite-base` — cùng số với `ktest.sh` (labels `ktest`)
MARKER='# viFastOs x86_64: boot ok'
LOGDIR="${KT337_LOGDIR:-${V2_RUN_TMP:-${TMPDIR:-/tmp}}/kt423f-gpu-x86_64}"
IMAGE="${KT337_IMAGE:-${CARGO_TARGET_DIR:-$V2_ROOT/kernel/target}/$TARGET/release/vifast-kbin-x86_64}"
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin:$PATH"

# shellcheck source=/dev/null
. "$HERE/lib/driver-removal.sh"

die() {
    echo "gpu-x86_64.sh: $*" >&2
    exit 2
}

find_tools() {
    QEMU="$(command -v qemu-system-x86_64 || true)"
    [ -n "$QEMU" ] || die "không có qemu-system-x86_64"
    QEMU_VERSION="$("$QEMU" --version 2>/dev/null | sed -n '1s/.*version \([0-9][0-9]*\.[0-9][0-9]*\).*/\1/p')"
    [ -n "$QEMU_VERSION" ] || die "không đọc được phiên bản QEMU"
    echo "# qemu $QEMU_VERSION ($QEMU)"
}

# `guard_and_build <log>` — phần **tĩnh**: greps + `cargo check`/`cargo test` của crate U-mode.
guard_and_build() {
    local log="$1"
    dr_guard_log "$log" "$ARCH" "$KIND" "$CRATE" "$TARGET" || {
        cat "$log" >&2
        die "guard: crate U-mode '$CRATE' thiếu (fail-closed)"
    }
    # `cargo check` cho target bare-metal + `cargo test` host của crate U-mode (một nguồn logic).
    # `vifast-virtio-u` đòi `--cfg rt_alloc` (adapter MMIO/DMA của shim) — cùng bộ cờ mà
    # `step_user_workspace` của `v2 check` dùng, không mở thêm biến thể build.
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

# `qemu_boot <log>` — **boot thật** ảnh kiểm với `-device virtio-gpu-pci`; nối marker + 0 `# gpu:`.
qemu_boot() {
    local log="$1" out="${2:-$LOGDIR/boot.log}" with_gpu="${3:-1}"
    command -v cargo >/dev/null 2>&1 || die "không có cargo"
    if [ "${KT337_SKIP_BUILD:-0}" != "1" ]; then
        echo "# build ảnh ktest x86_64 (--features ktest,$SUITE)" >&2
        if ! (cd "$V2_ROOT/kernel" && cargo build -p vifast-kbin-x86_64 --target "$TARGET" \
            --release --features "ktest,$SUITE" --offline >"$LOGDIR/build.log" 2>&1); then
            tail -25 "$LOGDIR/build.log" >&2
            die "build ảnh ktest FAIL"
        fi
        cp "${CARGO_TARGET_DIR:-$V2_ROOT/kernel/target}/$TARGET/release/vifast-kbin-x86_64" "$IMAGE"
    fi
    [ -f "$IMAGE" ] || die "không thấy ảnh $IMAGE"
    # shellcheck source=/dev/null
    . "$HERE/qemu_guard.sh"
    qg_init || die "qemu_guard: không khởi tạo được"
    # `bash` 3.2 trên macOS không cho `"${arr[@]}"` rỗng dưới `set -u` ⇒ hai nhánh tường minh.
    if [ "$with_gpu" = 1 ]; then
        qg_boot "$out" 2000 "$QEMU" -M q35 -cpu qemu64 \
            -kernel "$IMAGE" -nographic -m 128M -smp 4 -no-reboot -nic none \
            -device virtio-gpu-pci || {
            echo "# QEMU không thoát sạch (rc=$QG_LAST_RC) — log $out" >&2
        }
    else
        qg_boot "$out" 2000 "$QEMU" -M q35 -cpu qemu64 \
            -kernel "$IMAGE" -nographic -m 128M -smp 4 -no-reboot -nic none || {
            echo "# QEMU không thoát sạch (rc=$QG_LAST_RC) — log $out" >&2
        }
    fi
    # Ảnh `ktest` x86_64 in **marker** sau TAP; đòi cả plan + marker + 0 `not ok`.
    local n plan taps notok
    n="$(grep -cE '^# viFastOs x86_64: boot ok$' "$out" || true)"
    plan="$(grep -m1 -E '^1\.\.[0-9]+$' "$out" || true)"
    taps="$(grep -cE '^ok [0-9]+ - ' "$out" || true)"
    notok="$(grep -cE '^not ok ' "$out" || true)"
    if [ "${n:-0}" -eq 1 ] && [ -n "$plan" ] && [ "${taps:-0}" -ge 1 ] && [ "${notok:-0}" -eq 0 ]; then
        echo "# qemu boot=ok arch=$ARCH plan=$plan taps=$taps log=$out" >>"$log"
    fi
    grep -E '^# gpu:' "$out" >>"$log" 2>/dev/null || true
    return 0
}

# **`KT-333c`** — `KT337_NEGATIVE=1` (bước T2 gọi): hai ca âm **trên log thật**, không nới
# ngưỡng nào.
#
#   (a) **Boot không có `-device virtio-gpu-pci`**: kernel **không** phụ thuộc thiết bị (driver đã
#       rời kernel) ⇒ vẫn tới marker/TAP và **0** dòng `# gpu:`. Đây là ca âm đối chứng cho
#       "kernel không mở GPU": thiếu thiết bị không làm đỏ ảnh.
#   (b) **Bộ kiểm có răng trên log thật**: chép log dương rồi **chèn** một dòng `# gpu: …` ⇒
#       `dr_check_log` **phải** ĐỎ (nếu XANH thì dòng `# gpu:` không được kiểm gì — đúng lớp
#       "xanh giả" mà runner cũ sợ).
negative_cases() {
    local good="$1" bad=0
    echo "# ca âm (a): boot KHÔNG có -device virtio-gpu-pci"
    local nolog="$LOGDIR/boot-nogpu.log"
    qemu_boot /dev/null "$nolog" 0
    local n plan taps notok
    n="$(grep -cE '^# viFastOs x86_64: boot ok$' "$nolog" || true)"
    plan="$(grep -m1 -E '^1\.\.[0-9]+$' "$nolog" || true)"
    taps="$(grep -cE '^ok [0-9]+ - ' "$nolog" || true)"
    notok="$(grep -cE '^not ok ' "$nolog" || true)"
    if [ "${n:-0}" -eq 1 ] && [ -n "$plan" ] && [ "${taps:-0}" -ge 1 ] && [ "${notok:-0}" -eq 0 ] &&
        [ "$(grep -cE '^# gpu:' "$nolog" || true)" -eq 0 ]; then
        echo "ok 2 - ca âm (a): không GPU ⇒ kernel vẫn boot sạch (không phụ thuộc thiết bị), 0 dòng '# gpu:'"
    else
        echo "not ok 2 - ca âm (a): boot không GPU không sạch (marker=${n:-0} taps=${taps:-0} notok=${notok:-0})"
        bad=1
    fi
    echo "# ca âm (b): chèn dòng '# gpu:' giả vào log thật ⇒ bộ kiểm phải ĐỎ"
    { cat "$good"; echo "# gpu: pci: bdf=0:1.0 vendor=0x1af4"; } >"$LOGDIR/log-gia.log"
    if dr_check_log "$LOGDIR/log-gia.log" "$ARCH" "$KIND" >"$LOGDIR/neg.log" 2>&1; then
        echo "not ok 3 - ca âm (b): log có '# gpu:' mà bộ kiểm vẫn XANH (dấu cao su)"
        bad=1
    else
        echo "ok 3 - ca âm (b): log có '# gpu:' ⇒ ĐỎ ($(head -1 "$LOGDIR/neg.log"))"
    fi
    return "$bad"
}

main() {
    mkdir -p "$LOGDIR" 2>/dev/null || true
    find_tools
    local log="$LOGDIR/kt423f-gpu-x86_64.log"
    : >"$log"
    guard_and_build "$log"
    qemu_boot "$log"
    if dr_check_log "$log" "$ARCH" "$KIND" >"$LOGDIR/check.log" 2>&1; then
        echo "ok 1 - gpu-x86_64.sh: driver 'virtio-gpu' đã rời kernel x86_64 + $CRATE sở hữu + boot không mở GPU"
        echo "# log: $log"
        if [ "${KT337_NEGATIVE:-0}" = 1 ]; then
            negative_cases "$log" || return 1
        fi
        return 0
    fi
    cat "$LOGDIR/check.log" >&2
    echo "not ok 1 - gpu-x86_64.sh: guard/boot ĐỎ (log $log)" >&2
    return 1
}

case "${1:-}" in
--check-log)
    [ -n "${2:-}" ] || die "--check-log cần đường dẫn log"
    mode="${3:-positive}"
    if [ "$mode" = negative ]; then
        if dr_check_log "$2" "$ARCH" "$KIND" >/dev/null 2>&1; then
            echo "not ok - --check-log negative: log ĐỎ giả bị nhận XANH" >&2
            exit 1
        fi
        echo "ok - --check-log negative: log bị từ chối đúng"
        exit 0
    fi
    dr_check_log "$2" "$ARCH" "$KIND" || exit 1
    echo "ok - --check-log positive"
    exit 0
    ;;
--help | -h)
    sed -n 's/^# \{0,1\}//p' "$0" | sed -n '1,40p'
    exit 0
    ;;
"")
    main
    ;;
*)
    die "tham số lạ: $1"
    ;;
esac
