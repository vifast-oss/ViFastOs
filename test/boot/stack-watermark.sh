#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **`KT-892`** (`DM-21b`) — harness **ngoài T2** đo watermark stack S-mode (`0xA5`) và ca tràn
# guard cho các ảnh `product-desktop`/`product-smp`/`product-all` với feature chẩn đoán
# `stack-probe`/`stack-guard-probe` (không default, **không** thêm bước T2 — T2 vẫn 118).
#
# Vì sao ngoài T2: đây là phép **đo** phục vụ `DM-21`/`KT-888` (cap `MAX_INIT_PAGES` 96→160),
# không phải cổng hành vi; ảnh sản phẩm/T2 **không** bật feature. Ngưỡng lấy đúng hợp đồng
# `DM-21b`: `used <= 49.152 B` và `65.536 - used >= 16.384 B` trên stack S-mode 64 KiB.
#
# Dùng:
#   bash test/boot/stack-watermark.sh                # product-desktop,stack-probe, -smp 1
#   bash test/boot/stack-watermark.sh --kind smp     # product-smp,stack-probe, -smp 2
#   bash test/boot/stack-watermark.sh --kind all     # product-all,stack-probe, -smp 1
#   bash test/boot/stack-watermark.sh --guard        # product-desktop,stack-guard-probe
#   bash test/boot/stack-watermark.sh --kind smp --cmd 'run /u1b-demo.elf'   # đường exec
#   bash test/boot/stack-watermark.sh --no-build --image <ELF> [--kind …] [--guard]
# Exit: 0 = mọi phép kiểm xanh; 1 = đỏ; 2 = lỗi môi trường.
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=../../bin/lib/os-root.sh
. "$HERE/../../bin/lib/os-root.sh"
os_root_init "$HERE"
V2_ROOT="$OS_SRC"
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin:$PATH"
TARGET="riscv64gc-unknown-none-elf"
TD="${CARGO_TARGET_DIR:-$V2_ROOT/kernel/target}"
KIND="desktop"
CMD="exit"
GUARD=0
NO_BUILD=0
IMAGE_OVERRIDE=""
LOGDIR="${KT892_STACK_LOGDIR:-${TMPDIR:-/tmp}/kt892-stack-watermark}"
LIMIT_USED=49152
LIMIT_FREE=16384
STACK_BYTES=65536
CHECKS=0
FAILS=0
QEMU=""
SBI=""
PYTHON=""

die() { echo "# stack-watermark.sh: $*" >&2; exit 2; }
tap() { CHECKS=$((CHECKS + 1)); if [ "$1" = 0 ]; then echo "ok $CHECKS $2"; else echo "not ok $CHECKS $2"; FAILS=$((FAILS + 1)); fi; }

usage() {
    cat <<'USAGE'
Dùng: bash test/boot/stack-watermark.sh [--kind desktop|smp|all] [--cmd <lệnh shell>] [--guard]
                                       [--no-build] [--image <ELF>] [--print-logdir] [--help]
  --kind desktop|smp|all  ảnh `product-<kind>,stack-probe` (mặc định desktop)
  --cmd <lệnh>            lệnh gửi vào `shell>` (mặc định `exit`; vd. `run /u1b-demo.elf`)
  --guard                 dùng `product-desktop,stack-guard-probe` (đệ quy 4 KiB/frame chạm guard)
  --no-build              dùng ảnh đã build (đường dẫn `--image` hoặc `$TD/.../vifast-kbin-riscv64`)
  --image <ELF>           ảnh để boot (với `--no-build`)
  --print-logdir          in thư mục log rồi thoát
  --help                  in trợ giúp
USAGE
}
while [ $# -gt 0 ]; do
    case "$1" in
        --kind) KIND="${2:-}"; shift 2 ;;
        --cmd) CMD="${2:-}"; shift 2 ;;
        --guard) GUARD=1; shift ;;
        --no-build) NO_BUILD=1; shift ;;
        --image) IMAGE_OVERRIDE="${2:-}"; shift 2 ;;
        --print-logdir) echo "$LOGDIR"; exit 0 ;;
        -h | --help) usage; exit 0 ;;
        *) usage >&2; exit 2 ;;
    esac
done
case "$KIND" in desktop | smp | all) ;; *) die "kind lạ: $KIND" ;; esac

find_tools() {
    QEMU="$(command -v qemu-system-riscv64 || true)"
    [ -n "$QEMU" ] || die "không có qemu-system-riscv64"
    PYTHON="$(command -v python3 || true)"
    [ -n "$PYTHON" ] || die "không có python3"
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

build_image() { # <features> <image ra>
    local feats="$1" out="$2"
    (cd "$V2_ROOT/kernel" && CARGO_TARGET_DIR="$TD" cargo build -p vifast-kbin-riscv64 \
        --target "$TARGET" --release --features "$feats") >"$LOGDIR/image-build.log" 2>&1 ||
        die "build ảnh $feats FAIL (xem $LOGDIR/image-build.log)"
    [ -f "$out" ] || die "không thấy ảnh $out sau build"
}

build_fsutil() {
    local fsutil="$TD/release/vifast-fsutil"
    [ -x "$fsutil" ] && return 0
    (cd "$V2_ROOT" && CARGO_TARGET_DIR="$TD" cargo build --release -p vifast-fsutil) \
        >"$LOGDIR/fsutil-build.log" 2>&1 || die "build vifast-fsutil FAIL"
}

seed_disk() { # <disk>
    local disk="$1" fsutil="$TD/release/vifast-fsutil"
    printf 'ViFast stack probe\n' >"$LOGDIR/hello.txt"
    rm -f "$disk"
    dd if=/dev/zero of="$disk" bs=1024 count=4096 >/dev/null 2>&1 || die "tạo đĩa FAIL"
    "$fsutil" mkfs "$disk" >/dev/null || die "fsutil mkfs FAIL"
    "$fsutil" put-file "$disk" /hello.txt "$LOGDIR/hello.txt" >/dev/null || die "fsutil put-file FAIL"
    case "$CMD" in
        *u1b-demo*)
            local demo="$TD/$TARGET/release/user-elfs/u1b-demo.elf"
            [ -f "$demo" ] || die "không thấy $demo (build product-smp/all trước)"
            "$fsutil" put-file "$disk" /u1b-demo.elf "$demo" >/dev/null || die "fsutil put-file u1b-demo FAIL"
            ;;
    esac
}

has() { LC_ALL=C grep -aq -- "$2" "$1" 2>/dev/null; }
wait_for() { # <log> <regex> <pid> <deciseconds>
    local log="$1" pat="$2" pid="$3" max="${4:-600}" waited=0
    while [ "$waited" -lt "$max" ]; do
        LC_ALL=C grep -aqE "$pat" "$log" 2>/dev/null && return 0
        kill -0 "$pid" 2>/dev/null || return 1
        sleep 0.1
        waited=$((waited + 1))
    done
    return 1
}

boot_once() { # <image> <smp> <log> <guard 0|1>
    local image="$1" smp="$2" log="$3" guard="$4"
    local disk="$LOGDIR/disk.img" fifo="$LOGDIR/fifo.$$" wrapper="$LOGDIR/run-qemu.sh"
    seed_disk "$disk"
    mkfifo "$fifo" || die "mkfifo FAIL"
    rm -f "$log"
    # shellcheck source=/dev/null
    . "$HERE/qemu_guard.sh"
    qg_init || die "qemu_guard: không khởi tạo được"
    qg_tmp "$fifo"
    cat >"$wrapper" <<EOW
#!/bin/bash
exec "$QEMU" -machine virt,aia=none,aclint=on -bios "$SBI" -kernel "$image" -nographic \\
    -cpu rv64 -m 128M -smp "$smp" -no-reboot \\
    -drive "file=$disk,if=none,id=d0,format=raw" -device virtio-blk-pci,drive=d0 <"$fifo"
EOW
    chmod +x "$wrapper"
    qg_start "$log" 300 "$wrapper" || { echo "# QEMU không khởi động được — $log" >&2; return 1; }
    local pid="$QG_LAST_PID" pg="$QG_LAST_PGID" rc=0
    exec 9<>"$fifo"
    wait_for "$log" '^shell>$' "$pid" 900 || rc=1
    if [ "$rc" = 0 ]; then
        printf '%s\n' "$CMD" >&9
        if [ "$guard" = 1 ]; then
            wait_for "$log" '^PANIC: guard page fault scause=0xf' "$pid" 1200 || rc=1
        else
            wait_for "$log" '^# stack: hart=0 ' "$pid" 1200 || rc=1
        fi
    fi
    exec 9>&-
    sleep 0.2
    qg_kill_group "$pg"
    wait "$pid" 2>/dev/null
    rm -f "$fifo" "$wrapper"
    return "$rc"
}

main() {
    mkdir -p "$LOGDIR" || die "không tạo được $LOGDIR"
    find_tools
    build_fsutil
    local feats="product-$KIND,stack-probe" smp=1 image="$TD/$TARGET/release/vifast-kbin-riscv64"
    if [ "$KIND" = smp ]; then smp=2; fi
    if [ "$GUARD" = 1 ]; then feats="product-desktop,stack-guard-probe"; fi
    if [ "$NO_BUILD" = 1 ]; then
        [ -n "$IMAGE_OVERRIDE" ] && image="$IMAGE_OVERRIDE"
    else
        build_image "$feats" "$image"
    fi
    echo "TAP version 13"
    local log="$LOGDIR/boot-$KIND$([ "$GUARD" = 1 ] && echo -guard).log"
    if ! boot_once "$image" "$smp" "$log" "$GUARD"; then
        die "boot $feats không đạt (thiếu '^shell>$' hoặc dòng kỳ vọng) — xem $log"
    fi
    if [ "$GUARD" = 1 ]; then
        has "$log" '^# stack: hart=0 '; tap $? "guard: watermark được in trước khi tràn"
        has "$log" '^PANIC: guard page fault scause=0xf'; tap $? "guard: tràn stack chạm guard page thật (PANIC scause=0xf)"
    else
        local lines n=0
        lines="$(LC_ALL=C grep -a '^# stack: hart=' "$log" 2>/dev/null || true)"
        [ -n "$lines" ]; tap $? "watermark: có dòng '# stack:' cho ít nhất một hart"
        while IFS= read -r line; do
            [ -n "$line" ] || continue
            n=$((n + 1))
            local hart used free
            hart="$(printf '%s\n' "$line" | sed -n 's/.*hart=\([0-9][0-9]*\).*/\1/p')"
            used="$(printf '%s\n' "$line" | sed -n 's/.*used=\([0-9][0-9]*\).*/\1/p')"
            free="$(printf '%s\n' "$line" | sed -n 's/.*free=\([0-9][0-9]*\).*/\1/p')"
            [ -n "$used" ] && [ "$used" -le "$LIMIT_USED" ]; tap $? "hart=$hart used=$used <= $LIMIT_USED B (stack 64 KiB)"
            [ -n "$free" ] && [ "$free" -ge "$LIMIT_FREE" ]; tap $? "hart=$hart free=$free >= $LIMIT_FREE B (biên)"
            [ -n "$used" ] && [ -n "$free" ] && [ $((used + free)) -eq "$STACK_BYTES" ]; tap $? "hart=$hart used+free=$STACK_BYTES"
        done <<<"$lines"
        [ "$n" -ge 1 ]; tap $? "watermark: đã chấm $n hart"
        if [ "$smp" -gt 1 ]; then
            has "$log" '^# stack: hart=1 '; tap $? "watermark: có dòng cho hart phụ (hart=1, -smp $smp)"
        fi
    fi
    echo "1..$CHECKS"
    echo "# stack-watermark: kind=$KIND cmd=$CMD guard=$GUARD log=$log"
    [ "$FAILS" -eq 0 ] || exit 1
    exit 0
}

main
