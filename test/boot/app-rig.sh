#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **`KT-886`** (`DM-20`, v0.1-31) — harness **ngoài T2** cho rig app **CNode riêng** + `fault_ep`
# (`proc_app.rs`, ô 11): app chạy được (heartbeat/exit/fault), **không** có cap FS/net/GPU/input/
# console/Local/procsrv, không rò cap/copy cnode cha, objects/caps/mappings/Untyped không vượt
# hằng. Kèm chế độ **`--legacy-spawn`** làm *nhân chứng* lỗi cũ: `spawn` (cùng root CNode) cho
# con thừa hưởng cap ngoài — chạy trên ảnh `product-general` **trước khi có rig** để ghi log đỏ.
#
# Dùng:
#   bash test/boot/app-rig.sh                  # ảnh product-desktop,app-rig: exit + cô lập
#   bash test/boot/app-rig.sh --fault          # ảnh product-desktop,app-rig-fault: fault
#   bash test/boot/app-rig.sh --legacy-spawn   # ảnh product-general: nhân chứng spawn lộ cap
#   bash test/boot/app-rig.sh --no-build       # dùng ảnh đã build
#   KT886_LOGDIR=/tmp/kt886 bash test/boot/app-rig.sh
#
# Exit: 0 = mọi phép kiểm xanh (hoặc nhân chứng legacy xác nhận rò); 1 = có phép kiểm đỏ;
#       2 = lỗi cấu hình/môi trường.
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=../../bin/lib/os-root.sh
. "$HERE/../../bin/lib/os-root.sh"
os_root_init "$HERE"
V2_ROOT="$OS_SRC"
REPO="$(cd "$V2_ROOT" && pwd)"
# shellcheck source=lib/env.sh
. "$HERE/lib/env.sh"
TARGET="riscv64gc-unknown-none-elf"
TD="${KT886_TARGET:-$V2_ROOT/target-task/kt886}"
LTD="${KT886_LEGACY_TARGET:-$V2_ROOT/target-task/kt886-legacy}"
IMAGE="$TD/$TARGET/release/vifast-kbin-riscv64"
LIMAGE="$LTD/$TARGET/release/vifast-kbin-riscv64"
FSUTIL="$TD/release/vifast-fsutil"
LFSUTIL="$LTD/release/vifast-fsutil"
LOGDIR="${KT886_LOGDIR:-$(v2_env_logdir kt886-app-rig)}"
BUILD=1
FAULT=0
LEGACY=0
TIMEOUT_DS=600
CHECKS=0
FAILS=0
QEMU=""
SBI=""

die() {
    echo "app-rig.sh: $*" >&2
    exit 2
}
good() {
    CHECKS=$((CHECKS + 1))
    echo "ok $CHECKS - $1"
}
bad() {
    CHECKS=$((CHECKS + 1))
    FAILS=$((FAILS + 1))
    echo "not ok $CHECKS - $1"
}
has() { LC_ALL=C grep -a -q -E "$2" "$1" 2>/dev/null; }
check() { # <nhãn> <log> <regex>
    if has "$2" "$3"; then good "$1"; else bad "$1 (thiếu /$3/ trong $(basename "$2"))"; fi
}
check_absent() { # <nhãn> <log> <regex>
    if has "$2" "$3"; then bad "$1 (có /$3/)"; else good "$1"; fi
}

while [ "$#" -gt 0 ]; do
    case "$1" in
        --no-build) BUILD=0; shift ;;
        --fault) FAULT=1; shift ;;
        --legacy-spawn) LEGACY=1; shift ;;
        --print-logdir)
            echo "$LOGDIR"
            exit 0
            ;;
        --help | -h)
            sed -n '2,25p' "$0"
            exit 0
            ;;
        *) die "tham số lạ: $1" ;;
    esac
done

export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin:$PATH"
command -v qemu-system-riscv64 >/dev/null 2>&1 || die "không có qemu-system-riscv64"
QEMU="$(command -v qemu-system-riscv64)"
SBI="${OPENSBI:-}"
if [ -z "$SBI" ]; then
    for c in /opt/homebrew/share/qemu/opensbi-riscv64-generic-fw_dynamic.bin \
        /usr/share/qemu/opensbi-riscv64-generic-fw_dynamic.bin \
        /usr/local/share/qemu/opensbi-riscv64-generic-fw_dynamic.bin; do
        [ -f "$c" ] && SBI="$c" && break
    done
fi
[ -f "${SBI:-/nonexistent}" ] || die "không thấy OpenSBI fw_dynamic (đặt OPENSBI=...)"
mkdir -p "$LOGDIR" || die "không tạo được $LOGDIR"
echo "# app-rig.sh logdir=$LOGDIR fault=$FAULT legacy=$LEGACY"

build_rig() { # <target-dir> <features>
    local td="$1" feats="$2"
    if [ "$BUILD" = 0 ] && [ -f "$td/$TARGET/release/vifast-kbin-riscv64" ]; then return 0; fi
    (cd "$V2_ROOT/kernel" &&
        CARGO_TARGET_DIR="$td" cargo build -p vifast-kbin-riscv64 --target "$TARGET" \
            --release --features "$feats") >"$LOGDIR/image-build.log" 2>&1 ||
        die "build ảnh ($feats) FAIL (xem $LOGDIR/image-build.log)"
}

build_fsutil() { # <target-dir>
    local td="$1"
    [ -x "$td/release/vifast-fsutil" ] && return 0
    (cd "$V2_ROOT" && CARGO_TARGET_DIR="$td" cargo build --release -p vifast-fsutil) \
        >"$LOGDIR/fsutil-build.log" 2>&1 || die "build vifast-fsutil FAIL"
}

seed_disk() { # <disk> <fsutil> [<elf> ...]
    local disk="$1" fsutil="$2"
    shift 2
    printf 'ViFast app rig\n' >"$LOGDIR/hello.txt"
    rm -f "$disk"
    dd if=/dev/zero of="$disk" bs=1024 count=4096 >/dev/null 2>&1 || return 1
    "$fsutil" mkfs "$disk" >/dev/null || return 1
    "$fsutil" put-file "$disk" /hello.txt "$LOGDIR/hello.txt" || return 1
    local elf
    for elf in "$@"; do
        [ -f "$elf" ] || return 1
        "$fsutil" put-file "$disk" "/$(basename "$elf")" "$elf" || return 1
    done
}

cleanup() {
    if [ -n "${QPID:-}" ]; then
        kill "$QPID" 2>/dev/null || true
        wait "$QPID" 2>/dev/null || true
    fi
}
trap cleanup EXIT

wait_re() { # <log> <regex> [<ds>]
    local log="$1" re="$2" n=0 limit="${3:-$TIMEOUT_DS}"
    while [ "$n" -lt "$limit" ]; do
        has "$log" "$re" && return 0
        if [ -n "${QPID:-}" ]; then kill -0 "$QPID" 2>/dev/null || return 1; fi
        sleep 0.1
        n=$((n + 1))
    done
    return 1
}

send_line() {
    printf '%s\n' "$1" >&9
}

# ---------------------------------------------------------------- rig (exit/fault)
run_rig() {
    local feats="product-desktop,app-rig" log="$LOGDIR/rig.log"
    local mode="exit" code=0
    if [ "$FAULT" = 1 ]; then feats="product-desktop,app-rig-fault"; mode="fault"; code=139; fi
    build_rig "$TD" "$feats"
    build_fsutil "$TD"
    local disk="$LOGDIR/rig.img" fifo="$LOGDIR/rig.fifo.$$"
    seed_disk "$disk" "$FSUTIL" || die "seed đĩa rig FAIL"
    rm -f "$fifo"
    mkfifo "$fifo" || die "không tạo được FIFO"
    : >"$log"
    (exec "$QEMU" -machine virt,aia=none,aclint=on -bios "$SBI" -kernel "$IMAGE" \
        -nographic -cpu rv64 -m 128M -smp 1 -no-reboot \
        -drive "file=$disk,if=none,id=d0,format=raw" \
        -device virtio-blk-pci,drive=d0 \
        -netdev user,id=n0 -device virtio-net-pci,netdev=n0 \
        <"$fifo" >"$log" 2>&1) &
    QPID=$!
    exec 9<>"$fifo"
    if ! wait_re "$log" '^shell>$' 900; then
        bad "boot lên prompt shell> (xem $log)"
        return 1
    fi
    good "boot ảnh product-desktop,app-rig lên shell> ($mode)"
    # Dòng rig kernel
    check "kernel in dòng rig app CNode riêng (slot 11, caps_ok=1, check=1)" "$log" \
        '^# product app: rig=1 slot=11 max=12 .*caps_ok=1 root_used=[0-9]+->[0-9]+ .*check=1$'
    check "copy 3 cap bridge sang cnode termsrv ô 49/50/51 (cho gateway KT-870)" "$log" \
        '^# product app: bridge copy ok=1 termsrv=[0-9]+ req=49 evt=50 frame=51$'
    check "app in '# app: up'" "$log" '^# app: up$'
    check "app dò 19 ô cấm: present=0 (không FS/net/GPU/input/console/Local/procsrv)" "$log" \
        '^# app: probe slots=19 present=0$'
    check_absent "app không in dòng leak nào" "$log" '^# app: leak '
    check "app dùng được cap bridge/Frame/VSpace được phép" "$log" \
        '^# app: caps req=0 evt=14 frame=0 vspace=18 pa=0x[0-9a-f]+$'
    check "app heartbeat qua 3 lượt Yield" "$log" '^# app: heartbeat n=3$'
    if [ "$mode" = exit ]; then
        check "app thoát sạch: exit code=0 (kernel báo stop=exit)" "$log" \
            '^# product app exit: pid=[0-9]+ stop=exit code=0$'
    else
        check "app cố ý fault: kernel báo stop=fault code=139" "$log" \
            '^# product app exit: pid=[0-9]+ stop=fault code=139$'
        check "app fault in '# app: fault now'" "$log" '^# app: fault now$'
    fi
    local pid="" appcode=0
    pid="$(LC_ALL=C grep -a -E '^# product app exit: ' "$log" | head -1 |
        sed -n 's/^# product app exit: pid=\([0-9][0-9]*\) .*/\1/p')"
    if [ -n "$pid" ]; then
        good "đọc pid app=$pid từ dòng exit của kernel"
        # Dòng của `procsrv` có thể bị chen vào giữa dòng `shell` đang in (nhiều syscall
        # `DebugPutStr` trên cùng hart) ⇒ khớp **chuỗi con**, không neo ^/$.
        wait_re "$log" "# proc: recv exit pid=$pid code=$code" 400 || true
        check "procsrv nhận fault_ep: '# proc: recv exit pid=$pid code=$code'" "$log" \
            "# proc: recv exit pid=$pid code=$code"
        send_line "wait $pid"
        if wait_re "$log" "^# shell: wait pid=$pid code=$code\$" 400; then
            good "shell wait $pid trả code=$code (fault_ep tới procsrv)"
        else
            bad "shell wait $pid thiếu '# shell: wait pid=$pid code=$code'"
        fi
    else
        bad "không đọc được pid app từ '# product app exit:'"
    fi
    # Không rò cap/copy vào cnode gốc: root_used trước == sau.
    local ru=""
    ru="$(LC_ALL=C grep -a -E '^# product app: rig=1 ' "$log" | head -1 |
        sed -n 's/.*root_used=\([0-9][0-9]*\)->\([0-9][0-9]*\).*/\1 \2/p')"
    if [ -n "$ru" ]; then
        local a="${ru%% *}" b="${ru##* }"
        if [ "$a" = "$b" ]; then
            good "cnode gốc không nhận thêm cap nào (root_used $a -> $b)"
        else
            bad "cnode gốc bị thêm cap: root_used $a -> $b"
        fi
    else
        bad "không đọc được root_used trước/sau từ dòng rig"
    fi
    # Số đo objects/caps/mappings/untypeds: không vượt hằng (General: 1024 caps, 1024 mappings,
    # 16 untypeds; endpoints_cap in ở '# general:' lúc halt; kiểm sau khi exit).
    send_line 'echo after'
    wait_re "$log" '^# shell: echo after$' 400 || true
    check "shell còn sống sau app ($mode): echo after" "$log" '^# shell: echo after$'
    send_line 'exit'
    wait_re "$log" '^# product halt:' 900 || true
    check "halt sạch: shell_exit=0" "$log" '^# product halt: shell_exit=0 '
    local g="# general: "
    if has "$log" '^# general: '; then
        local untypeds maps_peak endpoints_cap mappings_cap
        untypeds="$(sed -n 's/^# general: .* untypeds=\([0-9][0-9]*\) .*/\1/p' <(LC_ALL=C grep -a -E '^# general: ' "$log" | head -1))"
        maps_peak="$(sed -n 's/^# general: .* mappings_peak=\([0-9][0-9]*\) .*/\1/p' <(LC_ALL=C grep -a -E '^# general: ' "$log" | head -1))"
        endpoints_cap="$(sed -n 's/^# general: .* endpoints_cap=\([0-9][0-9]*\) .*/\1/p' <(LC_ALL=C grep -a -E '^# general: ' "$log" | head -1))"
        mappings_cap="$(sed -n 's/^# general: .* mappings_cap=\([0-9][0-9]*\) .*/\1/p' <(LC_ALL=C grep -a -E '^# general: ' "$log" | head -1))"
        if [ -n "$untypeds" ] && [ "$untypeds" -le 16 ] && [ -n "$maps_peak" ] && \
            [ -n "$mappings_cap" ] && [ "$maps_peak" -le "$mappings_cap" ] && \
            [ -n "$endpoints_cap" ]; then
            good "không vượt hằng: untypeds=$untypeds/16 mappings_peak=$maps_peak/$mappings_cap endpoints_cap=$endpoints_cap"
        else
            bad "vượt/thiếu số đo: untypeds=$untypeds maps_peak=$maps_peak mappings_cap=$mappings_cap"
        fi
    else
        bad "thiếu dòng '# general:' (không đo được trần Untyped/mappings)"
    fi
    check_absent "log: 0 dòng PANIC" "$log" '^PANIC'
    check_absent "log: 0 'not ok'" "$log" '^not ok'
    echo "# app-rig.sh: mode=$mode pid=${pid:-none} log=$log"
}

# ---------------------------------------------------------------- legacy spawn witness
run_legacy() {
    local log="$LOGDIR/legacy-spawn.log"
    build_rig "$LTD" "product-general"
    build_fsutil "$LTD"
    local elf="$LTD/$TARGET/release/user-elfs/app_probe.elf"
    [ -f "$elf" ] || die "không thấy $elf (build product-general)"
    local disk="$LOGDIR/legacy.img" fifo="$LOGDIR/legacy.fifo.$$"
    seed_disk "$disk" "$LFSUTIL" "$elf" || die "seed đĩa legacy FAIL"
    rm -f "$fifo"
    mkfifo "$fifo" || die "không tạo được FIFO"
    : >"$log"
    (exec "$QEMU" -machine virt,aia=none,aclint=on -bios "$SBI" -kernel "$LIMAGE" \
        -nographic -cpu rv64 -m 128M -smp 1 -no-reboot \
        -drive "file=$disk,if=none,id=d0,format=raw" \
        -device virtio-blk-pci,drive=d0 \
        -netdev user,id=n0 -device virtio-net-pci,netdev=n0 \
        <"$fifo" >"$log" 2>&1) &
    QPID=$!
    exec 9<>"$fifo"
    if ! wait_re "$log" '^shell>$' 900; then
        bad "boot product-general lên shell> (xem $log)"
        return 1
    fi
    good "boot product-general (base, chưa có rig) lên shell>"
    send_line 'spawn /app_probe.elf'
    wait_re "$log" '^# app: probe slots=19 present=[0-9]+$' 900 || true
    local line="" present=""
    line="$(LC_ALL=C grep -a -E '^# app: probe slots=19 present=[0-9]+$' "$log" | head -1)"
    present="$(printf '%s\n' "$line" | sed -n 's/.* present=\([0-9][0-9]*\)$/\1/p')"
    if [ -n "$present" ] && [ "$present" -gt 0 ]; then
        good "NHÂN CHỨNG: spawn (cùng root CNode) ⇒ app thấy cap ngoài (present=$present)"
        check "NHÂN CHỨNG: thấy cap FS ở ô 7 (leak slot=7)" "$log" '^# app: leak slot=7 err=[0-9]+$'
        check "NHÂN CHỨNG: thấy cap net ở ô 45 (leak slot=45)" "$log" '^# app: leak slot=45 err=[0-9]+$'
        check "NHÂN CHỨNG: thấy Untyped ô 0 (leak slot=0 err=2)" "$log" '^# app: leak slot=0 err=2$'
        check "NHÂN CHỨNG: thấy PS/procsrv ô 5 (leak slot=5)" "$log" '^# app: leak slot=5 err=[0-9]+$'
    else
        bad "NHÂN CHỨNG: spawn không lộ cap ngoài (present='${present:-?}') — lỗi cũ không tái hiện"
    fi
    wait_re "$log" '^# product spawn exit: pid=[0-9]+ stop=exit code=0$' 400 || true
    check_absent "legacy: 0 PANIC" "$log" '^PANIC'
    send_line 'exit'
    wait_re "$log" '^# product halt:' 900 || true
    echo "# app-rig.sh: legacy witness log=$log"
}

if [ "$LEGACY" = 1 ]; then
    run_legacy
else
    run_rig
fi

echo "# app-rig.sh: checks=$CHECKS fails=$FAILS logdir=$LOGDIR"
[ "$FAILS" -eq 0 ] || exit 1
exit 0
