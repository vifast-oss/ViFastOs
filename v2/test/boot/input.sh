#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **`KT-423f`** (`D2-271` cutover #3) — `input.sh`: bằng chứng driver **`virtio-input` đã rời kernel**
# và crate U-mode `vifast-inputsrv` là chủ sở hữu duy nhất của thiết bị.
#
# # Vì sao viết lại
#
# Bản trước (`KT-283`) boot ảnh `ktest-input` — ảnh **có** `virtio_input.rs` **trong kernel** —
# rồi bơm `sendkey a` qua HMP và đòi đúng mã phím `code=30 ascii=0x61` do **driver kernel** đọc. `KT-423f` xoá driver đó khỏi `v2/kernel/` (cùng `virtio_input`/`virtio_console`/
# `virtio_blk`); giữ bộ kiểm cũ nghĩa là **kiểm một thứ không còn tồn tại**. Runner này thay
# bằng bất biến **của cutover**, đo trên **mã thật**:
#
#   1. `# guard kernel_refs=0` — `v2/kernel/**/*.rs` **0** tham chiếu `virtio_input`/`virtio-input`;
#   2. `# guard kernel_toml=0` — `v2/kernel/*/Cargo.toml` **0** dependency `vifast-virtio`
#      (hard DoD của `KT-423f`: driver không còn được link vào kernel);
#   3. `# guard umode_crate=vifast-inputsrv … present=1` + `cargo check --target
#      riscv64gc-unknown-none-elf` — crate U-mode sở hữu thiết bị **còn đó và build được**;
#   4. `# guard host_tests=… tests_ran=<n> ok=1` — host test của crate U-mode **xanh**;
#   5. `# qemu marker=…` — **boot QEMU thật** ảnh `ktest` riscv64 **có** `-device virtio-keyboard-pci`:
#      ảnh vẫn tới marker/TAP (kernel không còn driver vẫn boot) và in **0** dòng `# input:`
#      (bằng chứng **runtime** kernel không tự mở bàn phím nữa).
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
#   bash v2/test/boot/input.sh               # guard + boot QEMU (PASS/FAIL)
#   bash v2/test/boot/input.sh --red-selftest # 1 dương + 10 âm trên log tổng hợp (không cargo/QEMU)
#   bash v2/test/boot/input.sh --check-log <log> [positive|negative]
#   KT283_SKIP_BUILD=1 bash v2/test/boot/input.sh   # dùng ảnh đã build
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
V2_ROOT="$(cd "$HERE/../.." && pwd)"
KIND=input
ARCH=riscv64
TARGET=riscv64gc-unknown-none-elf
CRATE=vifast-inputsrv
# Bộ ca **nhỏ, tất định** (`suite-guard`: 4 TAP guard/doorbell) — cùng lớp với
# `ktest-gpu` 6 TAP của bản cũ. `suite-base` (71 TAP) có 5 ca **timer** đo drift, đỏ oan khi
# máy đo có QEMU của agent khác (đo được: fails=5 TAP 11..14/17 dưới tải) — không liên quan
# bất biến của runner này (driver rời kernel), nên không dùng làm ảnh bằng chứng.
SUITE=suite-guard
EXPECT_TAPS=4
TAP_TESTS="${EXPECT_TESTS:-71}" # ảnh `suite-base` — cùng số với `ktest.sh` (labels `ktest`)
MARKER='# viFastOs riscv64: boot ok'
LOGDIR="${KT283_LOGDIR:-${V2_RUN_TMP:-${TMPDIR:-/tmp}}/kt423f-input}"
IMAGE="${KT283_IMAGE:-${CARGO_TARGET_DIR:-$V2_ROOT/kernel/target}/$TARGET/release/vifast-kbin-ktest}"
SBI="${OPENSBI:-}"
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin:$PATH"

# shellcheck source=/dev/null
. "$HERE/lib/driver-removal.sh"

die() {
    echo "input.sh: $*" >&2
    exit 2
}

find_tools() {
    QEMU="$(command -v qemu-system-riscv64 || true)"
    [ -n "$QEMU" ] || die "không có qemu-system-riscv64"
    QEMU_VERSION="$("$QEMU" --version 2>/dev/null | sed -n '1s/.*version \([0-9][0-9]*\.[0-9][0-9]*\).*/\1/p')"
    [ -n "$QEMU_VERSION" ] || die "không đọc được phiên bản QEMU"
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
    local log="$1" out="$LOGDIR/boot.log"
    command -v cargo >/dev/null 2>&1 || die "không có cargo"
    if [ "${KT283_SKIP_BUILD:-0}" != "1" ]; then
        echo "# build ảnh ktest riscv64 (--features ktest,$SUITE)" >&2
        # **`KT-423f`** — ảnh kiểm là **bin riêng** `vifast-kbin-ktest` (`src/ktest.rs`,
        # `required-features = ["ktest"]`); thiếu `--bin` thì cargo dựng bin sản phẩm tối giản
        # (`1..1`) — đo được ở lượt chạy đầu: log QEMU `plan=1..1` thay vì `1..71`.
        if ! (cd "$V2_ROOT/kernel" && cargo build --manifest-path "$V2_ROOT/kernel/Cargo.toml" -p vifast-kbin-riscv64 \
            --bin vifast-kbin-ktest --target "$TARGET" \
            --release --features "ktest,$SUITE" --offline >"$LOGDIR/build.log" 2>&1); then
            tail -25 "$LOGDIR/build.log" >&2
            die "build ảnh ktest FAIL"
        fi
        cp "${CARGO_TARGET_DIR:-$V2_ROOT/kernel/target}/$TARGET/release/vifast-kbin-ktest" "$IMAGE"
    fi
    [ -f "$IMAGE" ] || die "không thấy ảnh $IMAGE"
    # shellcheck source=/dev/null
    . "$HERE/qemu_guard.sh"
    qg_init || die "qemu_guard: không khởi tạo được"
    # `-smp 1`: cùng cấu hình `SMP_LIST=1` mà bước cổng `ktest.sh 1 1` dùng cho nhãn `ktest`
    # (bộ ca timer/shootdown đo drift theo số hart; `-smp 4` làm 8 ca timer đỏ oan dưới tải).
    qg_boot "$out" 2000 "$QEMU" -machine virt,aia=none,aclint=on -bios "$SBI" \
        -kernel "$IMAGE" -nographic -cpu rv64 -m 128M -smp 1 -no-reboot \
        -device virtio-keyboard-pci || {
        echo "# QEMU không thoát sạch (rc=$QG_LAST_RC) — log $out" >&2
    }
    # Ảnh `ktest` riscv64 **không** in "boot ok": hợp đồng của nó là **plan TAP** + đủ dòng
    # `ok N - ` + 0 `not ok` (cùng bộ kiểm `ktest.sh`). Runner đòi đúng cả ba rồi mới ghi dòng
    # `# qemu boot=ok` mà checker đọc.
    local plan taps
    plan="$(grep -m1 -E '^1\.\.[0-9]+$' "$out" || true)"
    taps="$(grep -cE '^ok [0-9]+ - ' "$out" || true)"
    local notok
    notok="$(grep -cE '^not ok ' "$out" || true)"
    # Hợp đồng **đúng** bộ ca đang chạy (`EXPECT_TAPS`): ảnh `suite-guard` = 4 TAP. Ảnh sản phẩm
    # tối giản (`1..1`) hay ảnh hỏng nửa vời đều KHÔNG được tính là "boot=ok".
    if [ "$plan" = "1..$EXPECT_TAPS" ] && [ "${taps:-0}" -eq "$EXPECT_TAPS" ] &&
        [ "${notok:-0}" -eq 0 ]; then
        echo "# qemu boot=ok arch=$ARCH plan=$plan taps=$taps log=$out" >>"$log"
    fi
    grep -E '^# input:' "$out" >>"$log" 2>/dev/null || true
    return 0
}

main() {
    mkdir -p "$LOGDIR" 2>/dev/null || true
    find_tools
    local log="$LOGDIR/kt423f-input.log"
    : >"$log"
    guard_and_build "$log"
    qemu_boot "$log"
    if dr_check_log "$log" "$ARCH" "$KIND" >"$LOGDIR/check.log" 2>&1; then
        echo "ok 1 - input.sh: driver 'virtio-input' đã rời kernel + $CRATE sở hữu + boot không mở bàn phím"
        echo "# log: $log"
        return 0
    fi
    cat "$LOGDIR/check.log" >&2
    echo "not ok 1 - input.sh: guard/boot ĐỎ (log $log)" >&2
    return 1
}

case "${1:-}" in
--red-selftest)
    dr_selfcheck input.sh "$ARCH" "$KIND"
    exit $?
    ;;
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
