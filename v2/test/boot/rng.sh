#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **`KT-423j`** (`D2-271` cutover #3) — `rng.sh`: bằng chứng **runtime** rằng driver
# **`virtio-rng` chạy ở U-mode** và **lấy entropy thật** trên ảnh sản phẩm riscv64.
#
# # Vì sao runner này thay bộ kiểm của `KT-423f`
#
# `KT-423f` chỉ kiểm **phía giảm**: driver đã rời kernel (`kernel_refs=0`, `kernel_toml=0`) và ảnh
# boot **không** in `# rng:`. Bộ kiểm đó **xanh cả khi không ai** mở thiết bị — nó không phân biệt
# "cutover xong" với "entropy đã mất". `KT-423j` nối `rngsrv` U-mode vào ảnh thật, nên phép kiểm
# nay đòi **cả hai** phía:
#
#   * **giảm** — 0 tham chiếu `virtio_rng`/`virtio-rng` trong `v2/kernel/**/*.rs`, 0 dependency
#     `vifast-virtio` trong `v2/kernel/*/Cargo.toml` (hard DoD `KT-423f`, không đổi);
#   * **tăng** — dòng evidence do **chính U-mode** in:
#     `# rng: bytes=<n> distinct=<m> chi2=<x.yy> ok=1` với `n ≥ 1024`, `m ≥ 16`, `chi2 < 400`
#     (χ² của 2048 byte trên 256 ô, `exp = 8`: phân bố byte **thật**, không phải hằng), cộng dòng
#     `# rng: device=0x1005 queue=… status=0x0f … mmio_faults=0 dma_faults=0` và
#     `# product rng: u-mode rig … tcb=<n>` (kernel đã cấp cap cho tiến trình đó).
#
# # Ca âm (bắt buộc): ảnh **vắng** `-device virtio-rng-pci`
#
# Cùng ảnh, bỏ `-device`: boot vẫn tới shell, kernel in `# product rng: no device (chay tiep khong
# entropy)`, và log **0** dòng `# rng:` — chứng minh dòng evidence dương **không thể** sinh khi
# không có thiết bị (nếu U-mode chỉ in hằng số thì ca này ĐỎ).
#
# Dùng:
#   bash v2/test/boot/rng.sh                  # guard + host test + 2 lần boot QEMU (PASS/FAIL)
#   bash v2/test/boot/rng.sh --red-selftest   # 1 dương + 14 âm trên log tổng hợp (không QEMU)
#   bash v2/test/boot/rng.sh --check-log <log> [positive|negative]
#   KT423J_SKIP_BUILD=1 bash v2/test/boot/rng.sh     # dùng ảnh đã build
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=../../bin/lib/os-root.sh
. "$HERE/../../bin/lib/os-root.sh"
os_root_init "$HERE"
V2_ROOT="$OS_SRC"
KIND=rng
ARCH=riscv64
TARGET=riscv64gc-unknown-none-elf
CRATE=vifast-rngsrv
FEATURES=product-rng
MARKER='# k3 shell: handoff'
# Neo evidence của U-mode — **một** dòng, mọi trường do driver đo.
EVIDENCE_RX='^# rng: bytes=[0-9]+ distinct=[0-9]+ chi2=[0-9]+\.[0-9][0-9] ok=1$'
# Neo **ca âm**: dòng của kernel (`# product rng:`) **và** dòng của chính U-mode (`# rng: no
# device`) — cả hai đều là "fallback có tên", và bộ kiểm dùng chính neo này để loại hai dòng đó
# khỏi phép đếm "0 evidence dương khi vắng thiết bị".
EVIDENCE_RX_NEG='^# (product )?rng: no device'
LOGDIR="${KT423J_LOGDIR:-${V2_RUN_TMP:-${TMPDIR:-/tmp}}/kt423j-${KIND}}"
IMAGE="${KT423J_IMAGE:-${CARGO_TARGET_DIR:-$V2_ROOT/kernel/target}/$TARGET/release/vifast-kbin-riscv64}"
SBI="${OPENSBI:-}"
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin:$PATH"

# shellcheck source=lib/driver-removal.sh
. "$HERE/lib/driver-removal.sh"
# shellcheck source=lib/dev-srv.sh
. "$HERE/lib/dev-srv.sh"

die() {
    echo "rng.sh: $*" >&2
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

# `build_image` — ảnh sản phẩm `--features product-rng` (KHÔNG `--bin`): đây là bin sản phẩm
# `vifast-kbin-riscv64`, không phải ảnh ktest.
build_image() {
    command -v cargo >/dev/null 2>&1 || die "không có cargo"
    if [ "${KT423J_SKIP_BUILD:-0}" = "1" ]; then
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

# `qemu_boot <out> <có-thiết-bị: 0|1>` — boot tới marker (shell U-mode lên). Trả 0 luôn; phép kiểm
# nằm ở `ds_positive_check`/`ds_negative_check` trên **log**, không ở rc của QEMU (QEMU bị `kill`
# sau marker nên rc khác 0 là bình thường).
qemu_boot() {
    local out="$1" with_device="$2"
    local -a args=(
        -machine virt,aia=none,aclint=on -bios "$SBI"
        -kernel "$IMAGE" -nographic -cpu rv64 -m 128M -smp 1 -no-reboot
    )
    if [ "$with_device" = "1" ]; then
        args+=(-device virtio-rng-pci)
    fi
    # shellcheck source=/dev/null
    . "$HERE/qemu_guard.sh"
    qg_init || die "qemu_guard: không khởi tạo được"
    # `4000` = **400 s** (đơn vị `tds` là 0,1 s) — quá dài cho ảnh sản phẩm (marker ở ~2 s) và
    # làm runner treo 13 phút ở lượt chạy đầu. `200` = **20 s**: gấp ~10 lần thời gian đo được, và
    # QEMU **không** tự thoát (shell chờ stdin) nên trần này là thứ kết thúc mỗi lượt boot.
    qg_boot "$out" 200 "$QEMU" "${args[@]}" || {
        echo "# QEMU không thoát sạch (rc=$QG_LAST_RC) — log $out" >&2
    }
    return 0
}

# `append_boot <log> <out>` — nối bằng chứng của **một** lần boot vào log chấm điểm: marker +
# `boot=ok` (chỉ khi marker + shell lên) + mọi dòng `# rng:`/`# product rng:` do kernel/U-mode in.
append_boot() {
    local log="$1" out="$2" plan
    plan="$(grep -cE -- "$MARKER" "$out" || true)"
    if [ "${plan:-0}" -ge 1 ] && ! grep -qE '^not ok ' "$out" && ! grep -q 'PANIC' "$out"; then
        echo "# qemu boot=ok arch=$ARCH marker=1 log=$out" >>"$log"
    fi
    grep -E '^# (rng|product rng):' "$out" >>"$log" 2>/dev/null || true
}

# `evidence_floors <log>` — các **ngưỡng số** của dòng evidence: entropy thật phải nhiều byte, đa
# dạng, và χ² không được lệch đều một cách phi lý (χ² lớn = phân bố lệch; χ² = 0 tuyệt đối với
# 2048 byte là dấu hiệu "không phải entropy thật").
evidence_floors() {
    local log="$1" line bytes distinct chi2 bad=0
    line="$(grep -E "$EVIDENCE_RX" "$log" | tail -1)"
    [ -n "$line" ] || {
        echo "# không có dòng evidence dương để chấm ngưỡng"
        return 1
    }
    bytes="$(printf '%s' "$line" | sed -n 's/.* bytes=\([0-9][0-9]*\) .*/\1/p')"
    distinct="$(printf '%s' "$line" | sed -n 's/.* distinct=\([0-9][0-9]*\) .*/\1/p')"
    chi2="$(printf '%s' "$line" | sed -n 's/.* chi2=\([0-9][0-9]*\)\.[0-9][0-9] .*/\1/p')"
    [ "${bytes:-0}" -ge 1024 ] || {
        echo "# rng bytes=${bytes:-0} < 1024 — entropy nhận được quá ít để kết luận"
        bad=1
    }
    [ "${distinct:-0}" -ge 16 ] || {
        echo "# rng distinct=${distinct:-0} < 16 — mẫu gần như một giá trị (không phải entropy)"
        bad=1
    }
    [ "${chi2:-0}" -gt 0 ] || {
        echo "# rng chi2=${chi2:-0}.xx = 0 — phân bố đều tuyệt đối với 2048 byte là bất khả thi"
        bad=1
    }
    [ "${chi2:-9999}" -lt 400 ] || {
        echo "# rng chi2=${chi2:-9999}.xx ≥ 400 — phân bố byte lệch khỏi đều (exp=8/ô)"
        bad=1
    }
    grep -qE '^# rng: device=0x[0-9a-f]{4} queue=[0-9]+ status=0x0f qenable=1 ' "$log" || {
        echo "# thiếu '# rng: device=… status=0x0f qenable=1' (thiết bị không ở trạng thái DRIVER_OK)"
        bad=1
    }
    grep -qE '^# rng: device=.* mmio_faults=0 dma_faults=0 clock_fb=0$' "$log" || {
        echo "# thiếu 'mmio_faults=0 dma_faults=0 clock_fb=0' (có truy cập MMIO/DMA bị từ chối)"
        bad=1
    }
    grep -qE '^# product rng: srv_turns=[0-9]+ srv_stop=exit exit_code=0$' "$log" || {
        echo "# thiếu '# product rng: … srv_stop=exit exit_code=0' (tiến trình không thoát sạch)"
        bad=1
    }
    return "$bad"
}

main() {
    mkdir -p "$LOGDIR" 2>/dev/null || true
    find_tools
    local log="$LOGDIR/kt423j-rng.log"
    : >"$log"
    guard_static "$log"
    build_image
    [ -f "$IMAGE" ] || die "không thấy ảnh $IMAGE"

    echo "# boot 1/2: CÓ -device virtio-rng-pci" >&2
    qemu_boot "$LOGDIR/boot-dev.log" 1
    append_boot "$log" "$LOGDIR/boot-dev.log"

    echo "# boot 2/2: VẮNG -device virtio-rng-pci (ca âm)" >&2
    qemu_boot "$LOGDIR/boot-nodev.log" 0
    append_boot "$log" "$LOGDIR/boot-nodev.log"

    local bad=0
    # Ca âm: chấm trên **log riêng** của lần boot vắng thiết bị.
    local neg_log="$LOGDIR/kt423j-rng-nodev.log"
    : >"$neg_log"
    grep -E '^# guard' "$log" >>"$neg_log" 2>/dev/null || true
    grep -E '^# qemu boot=ok ' "$log" | tail -1 >>"$neg_log" 2>/dev/null || true
    grep -E '^# (rng|product rng):' "$LOGDIR/boot-nodev.log" >>"$neg_log" 2>/dev/null || true
    if ! ds_negative_check "$neg_log" "$KIND" "$EVIDENCE_RX_NEG"; then
        bad=1
    fi
    # Ca dương: 1 dòng `boot=ok` của lần boot **có** thiết bị (không đếm dòng của ca âm).
    local pos_log="$LOGDIR/kt423j-rng-dev.log"
    : >"$pos_log"
    grep -E '^# guard' "$log" >>"$pos_log" 2>/dev/null || true
    grep -E '^# qemu boot=ok ' "$log" | head -1 >>"$pos_log" 2>/dev/null || true
    grep -E '^# (rng|product rng):' "$LOGDIR/boot-dev.log" >>"$pos_log" 2>/dev/null || true
    if ! ds_positive_check "$pos_log" "$KIND" "$EVIDENCE_RX"; then
        bad=1
    fi
    if ! evidence_floors "$pos_log"; then
        bad=1
    fi
    if [ "$bad" -eq 0 ]; then
        echo "ok 1 - rng.sh: virtio-rng chạy ở U-mode, entropy THẬT (bytes/χ²) + ca âm vắng thiết bị"
        echo "# log: $pos_log $neg_log"
        return 0
    fi
    echo "not ok 1 - rng.sh: bằng chứng U-mode/entropy ĐỎ (log $pos_log)" >&2
    return 1
}

case "${1:-}" in
--red-selftest)
    ds_selfcheck rng.sh "$KIND" "$EVIDENCE_RX" "$EVIDENCE_RX_NEG"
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
