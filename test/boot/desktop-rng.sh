#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **`KT-882`** (`DM-19`, v0.1-28) — `desktop-rng.sh`: bằng chứng **RNG trên ảnh sản phẩm
# `product-desktop`** — `virtio-rng-pci` + `vifast-rngsrv` trong **tiến trình tin cậy**
# (`termsrv_desktop`, nơi chứa gateway/auth) + **fail-closed** khi vắng thiết bị.
#
# # Ca dương (có `-device virtio-rng-pci`)
#
# Kernel gán BAR cho `virtio-rng` ở S-mode (leaf 5 cửa sổ MMIO64) + cấp `Untyped` Device cho
# `termsrv`; `termsrv` mở driver `vifast-rngsrv` (U-mode, `forbid(unsafe_code)`), lấy **entropy
# thật** và in evidence do chính U-mode đo:
#
#   * `# product term: desktop rng=open` — kernel đã gán BAR (chính sách nền tảng);
#   * `# rng: bytes=<n> distinct=<m> chi2=<x.yy> ok=1` — n ≥ 1024, m ≥ 16, 0 < χ² < 400
#     (cùng cổng chất lượng `rng.sh`; χ² tính từ byte thật nhận qua DMA);
#   * `# rng: device=0x1005 queue=… status=0x0f qenable=1 … mmio_faults=0 dma_faults=0 clock_fb=0`
#     — thiết bị thật ở DRIVER_OK, 0 truy cập MMIO/DMA bị từ chối;
#   * `# term: desktop=1` + `shell>` — desktop/shell vẫn chạy bình thường; heap ready < 65536.
#
# # Ca âm (vắng `-device virtio-rng-pci`, **bắt buộc**)
#
# Cùng ảnh, bỏ `-device`: kernel in `# product term: desktop rng=nodev`, U-mode in
# `# rng: no device reason=NotFound …`, **0** dòng evidence dương (`bytes=`/`device=`), và
# desktop vẫn lên (`# term: desktop=1`, `shell>`) — RNG vắng thì auth phải từ chối mint (fail-closed),
# không được fallback; chương trình không PANIC và không in số giả.
#
# Dùng:
#   bash test/boot/desktop-rng.sh                    # build ảnh + 2 lần boot QEMU
#   KT882_SKIP_BUILD=1 bash test/boot/desktop-rng.sh # dùng ảnh đã build
#   KT882_LOGDIR=… KT882_FSUTIL=… (tuỳ chọn)
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=../../bin/lib/os-root.sh
. "$HERE/../../bin/lib/os-root.sh"
os_root_init "$HERE"
V2_ROOT="$OS_SRC"
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin:$PATH"
TARGET="riscv64gc-unknown-none-elf"
TD="${CARGO_TARGET_DIR:-$V2_ROOT/kernel/target}"
IMAGE="${KT882_IMAGE:-$TD/$TARGET/release/vifast-kbin-riscv64}"
FSUTIL="${KT882_FSUTIL:-$TD/release/vifast-fsutil}"
LOGDIR="${KT882_LOGDIR:-${V2_RUN_TMP:-${TMPDIR:-/tmp}}/kt882-desktop-rng}"
POS_LOG="$LOGDIR/positive.log"
NEG_LOG="$LOGDIR/negative.log"
TIMEOUT_DS=400 # 40 s mỗi lần chờ (boot General + RNG + desktop)
CHECKS=0
FAILS=0
QEMU=""
SBI=""

die() {
    echo "# desktop-rng.sh: $*" >&2
    exit 1
}

tap() { # <0|1> <mô tả>
    CHECKS=$((CHECKS + 1))
    if [ "$1" = 0 ]; then
        echo "ok $CHECKS $2"
    else
        echo "not ok $CHECKS $2"
        FAILS=$((FAILS + 1))
    fi
}

has() {
    LC_ALL=C grep -aq -- "$2" "$1" 2>/dev/null
}

find_tools() {
    QEMU="$(command -v qemu-system-riscv64 || true)"
    [ -n "$QEMU" ] || die "không có qemu-system-riscv64"
    SBI="${OPENSBI:-}"
    if [ -z "$SBI" ]; then
        for c in /opt/homebrew/share/qemu/opensbi-riscv64-generic-fw_dynamic.bin \
            /usr/share/qemu/opensbi-riscv64-generic-fw_dynamic.bin \
            /usr/local/share/qemu/opensbi-riscv64-generic-fw_dynamic.bin; do
            [ -f "$c" ] && SBI="$c" && break
        done
    fi
    [ -f "${SBI:-/nonexistent}" ] || die "không thấy OpenSBI fw_dynamic (đặt OPENSBI=...)"
}

build_image() {
    if [ "${KT882_SKIP_BUILD:-0}" = 1 ] && [ -f "$IMAGE" ]; then
        return 0
    fi
    (cd "$V2_ROOT/kernel" &&
        cargo build -p vifast-kbin-riscv64 --target "$TARGET" --release \
            --features product-desktop) >"$LOGDIR/image-build.log" 2>&1 ||
        die "build ảnh product-desktop FAIL (xem $LOGDIR/image-build.log)"
}

build_fsutil() {
    [ -x "$FSUTIL" ] && return 0
    (cd "$V2_ROOT" && CARGO_TARGET_DIR="$TD" cargo build --release -p vifast-fsutil) \
        >"$LOGDIR/fsutil-build.log" 2>&1 ||
        die "build vifast-fsutil FAIL (xem $LOGDIR/fsutil-build.log)"
}

seed_disk() { # <disk>
    local disk="$1"
    printf 'ViFast desktop\n' >"$LOGDIR/hello.txt"
    rm -f "$disk"
    dd if=/dev/zero of="$disk" bs=1024 count=4096 >/dev/null 2>&1 || return 1
    "$FSUTIL" mkfs "$disk" >/dev/null || return 1
    "$FSUTIL" put-file "$disk" /hello.txt "$LOGDIR/hello.txt" >/dev/null || return 1
    [ "$("$FSUTIL" get "$disk" /hello.txt 2>/dev/null)" = "ViFast desktop" ] || return 1
}

wait_for() { # <log> <mẫu grep -a> <pid>
    local waited=0
    while [ "$waited" -lt "$TIMEOUT_DS" ]; do
        has "$1" "$2" && return 0
        kill -0 "$3" 2>/dev/null || return 1
        sleep 0.1
        waited=$((waited + 1))
    done
    return 1
}

# boot_case <out-log> <có-rng: 0|1> <disk> — boot tới marker `shell>` (hoặc hết giờ) rồi dọn group.
boot_case() {
    local out="$1" with_rng="$2" disk="$3"
    local -a extra=()
    if [ "$with_rng" = 1 ]; then
        extra+=(-device virtio-rng-pci)
    fi
    : >"$out"
    # shellcheck source=/dev/null
    . "$HERE/qemu_guard.sh"
    qg_init || die "qemu_guard: không khởi tạo được"
    qg_start "$out" "$TIMEOUT_DS" "$QEMU" -machine virt,aia=none,aclint=on -bios "$SBI" \
        -kernel "$IMAGE" -nographic -cpu rv64 -m 128M -smp 1 -no-reboot \
        -drive "file=$disk,if=none,id=d0,format=raw" \
        -device virtio-blk-pci,drive=d0 \
        -netdev user,id=n0 -device virtio-net-pci,netdev=n0 \
        -device virtio-gpu-pci -device virtio-keyboard-pci -display none \
        ${extra[@]+"${extra[@]}"} || {
        echo "# QEMU không khởi động được — $out" >&2
        return 1
    }
    local pid="$QG_LAST_PID" pg="$QG_LAST_PGID" rc=0
    wait_for "$out" '^shell>' "$pid" || rc=1
    qg_kill_group "$pg"
    wait "$pid" 2>/dev/null
    return "$rc"
}

# `rng_floors <log>` — ngưỡng số trên dòng evidence dương (cùng `rng.sh`): entropy thật phải
# nhiều byte, đa dạng, χ² khác 0 và dưới 400 (2048 byte / 256 ô ⇒ exp = 8/ô).
rng_floors() {
    local log="$1" line bytes distinct chi2 bad=0
    line="$(LC_ALL=C grep -aE '^# rng: bytes=[0-9]+ distinct=[0-9]+ chi2=[0-9]+\.[0-9][0-9] ok=1$' "$log" | tail -1)"
    [ -n "$line" ] || {
        echo "# không có dòng evidence dương '# rng: bytes=… ok=1'"
        return 1
    }
    bytes="$(printf '%s' "$line" | sed -n 's/.* bytes=\([0-9][0-9]*\) .*/\1/p')"
    distinct="$(printf '%s' "$line" | sed -n 's/.* distinct=\([0-9][0-9]*\) .*/\1/p')"
    chi2="$(printf '%s' "$line" | sed -n 's/.* chi2=\([0-9][0-9]*\)\.[0-9][0-9] .*/\1/p')"
    [ "${bytes:-0}" -ge 1024 ] || {
        echo "# rng bytes=${bytes:-0} < 1024"
        bad=1
    }
    [ "${distinct:-0}" -ge 16 ] || {
        echo "# rng distinct=${distinct:-0} < 16"
        bad=1
    }
    [ "${chi2:-0}" -gt 0 ] || {
        echo "# rng chi2=0 — phân bố đều tuyệt đối bất khả thi"
        bad=1
    }
    [ "${chi2:-9999}" -lt 400 ] || {
        echo "# rng chi2=${chi2:-9999} ≥ 400 — phân bố lệch"
        bad=1
    }
    return "$bad"
}

main() {
    mkdir -p "$LOGDIR" || die "không tạo được $LOGDIR"
    find_tools
    build_image
    build_fsutil
    echo "TAP version 13"

    # ---- ca dương: CÓ virtio-rng-pci -----------------------------------------
    local disk="$LOGDIR/disk.img"
    seed_disk "$disk" || die "seed đĩa bằng vifast-fsutil FAIL"
    local pos_rc=0
    boot_case "$POS_LOG" 1 "$disk" || pos_rc=1
    has "$POS_LOG" '^# product term: desktop rng=open$'; tap $? "kernel gán BAR virtio-rng (desktop rng=open)"
    has "$POS_LOG" '^# rng: no device'; if [ $? = 0 ]; then tap 1 "ca dương KHÔNG được báo no device"; else tap 0 "ca dương KHÔNG báo no device"; fi
    rng_floors "$POS_LOG" >"$LOGDIR/rng-floors.log" 2>&1; tap $? "evidence RNG U-mode đạt ngưỡng (bytes≥1024, distinct≥16, 0<χ²<400, ok=1)"
    has "$POS_LOG" '^# rng: device=0x[0-9a-f]\{4\} queue=[0-9]* status=0x0f qenable=1 .* mmio_faults=0 dma_faults=0 clock_fb=0$'; tap $? "thiết bị virtio-rng ở DRIVER_OK, 0 lỗi MMIO/DMA (device=… status=0x0f)"
    has "$POS_LOG" '^# term: desktop=1'; tap $? "termsrv desktop vẫn lên (desktop=1) khi có RNG"
    has "$POS_LOG" '^# \[UIGW\] ready heap='; tap $? "gateway khởi động và in heap ready (vẫn trong 64 KiB)"
    has "$POS_LOG" '^shell>'; tap $? "boot tới shell (máy chủ term.vidl + desktop sống)"
    if has "$POS_LOG" 'PANIC'; then tap 1 "ca dương không có PANIC"; else tap 0 "ca dương không có PANIC"; fi
    [ "$pos_rc" = 0 ]; tap $? "boot dương hoàn tất trong trần thời gian"

    # ---- ca âm: VẮNG virtio-rng-pci (fail-closed) -----------------------------
    local neg_rc=0
    boot_case "$NEG_LOG" 0 "$disk" || neg_rc=1
    has "$NEG_LOG" '^# product term: desktop gpu=open input=open$'; tap $? "kernel vẫn gán BAR gpu+bàn phím trên ca âm RNG"
    has "$NEG_LOG" '^# product term: desktop rng=nodev$'; tap $? "kernel báo rng=nodev khi vắng thiết bị"
    has "$NEG_LOG" '^# rng: no device reason=NotFound'; tap $? "U-mode báo no device có tên (fail-closed, không fallback)"
    if has "$NEG_LOG" '^# rng: bytes='; then tap 1 "VẮNG thiết bị: không được có evidence bytes="; else tap 0 "VẮNG thiết bị: 0 dòng evidence bytes="; fi
    if has "$NEG_LOG" '^# rng: device='; then tap 1 "VẮNG thiết bị: không được có evidence device="; else tap 0 "VẮNG thiết bị: 0 dòng evidence device="; fi
    has "$NEG_LOG" '^# term: desktop=1'; tap $? "desktop vẫn lên khi vắng RNG (auth sẽ từ chối mint — fail-closed)"
    has "$NEG_LOG" '^shell>'; tap $? "shell vẫn chạy khi vắng RNG"
    if has "$NEG_LOG" 'PANIC'; then tap 1 "ca âm không có PANIC"; else tap 0 "ca âm không có PANIC"; fi
    [ "$neg_rc" = 0 ]; tap $? "boot âm hoàn tất trong trần thời gian (không treo)"

    echo "1..$CHECKS"
    if [ "$FAILS" -gt 0 ]; then
        echo "# desktop-rng.sh: $FAILS/$CHECKS ca đỏ — log: $LOGDIR" >&2
        return 1
    fi
    echo "# desktop-rng.sh: $CHECKS/$CHECKS ca xanh — log: $LOGDIR"
    return 0
}

main "$@"
