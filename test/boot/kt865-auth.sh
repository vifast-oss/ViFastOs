#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **`KT-865`** — bằng chứng QEMU cho auth core: RNG guest (KT-882) + Local pairing qua phím
# native + token WS `Authorization: Bearer` (actor từ token) + thu hồi/hết hạn + audit bền
# mint/revoke/expire + vế âm RNG vắng fail-closed. Ảnh `product-desktop`.
#
# # Ca dương (có `virtio-rng-pci`)
#   * Kernel/U-mode in `# rng: bytes=2048 … ok=1`, `# term: desktop=1`, `# [UIGW] ready`.
#   * QEMU monitor `sendkey alt-p` (phím Local native) ⇒ `# [LOCAL] pair mint … token=vf1_<64hex>`
#     + `# [UIGW] audit-durable seq=… ok=1` (audit mint bền trước khi token hiện).
#   * WS thô gửi `Authorization: Bearer <token>` trên `/ws` (không query) ⇒ 101 + Hello
#     `Agent(2)` (actor từ token, không query) + Attach/Ack + RequestWrite ⇒ Lease.
#   * Token giả, token + `?role=agent&id=7`, token + `?role=local`, token giả + query ⇒ 403.
#   * `sendkey alt-r` (Local thu hồi) ⇒ WS bị đóng, token cũ 403, audit `pair revoke` +
#     `token_revoke`.
#   * `sendkey alt-t` (Remote-ro TTL 100 tick = 10 s) ⇒ Hello `Remote(3)`, RequestWrite ⇒
#     Forbidden (scope từ token); hết hạn ⇒ WS bị đóng, token cũ 403, audit `token_expire`.
#   * Host đọc `/audit.log` bằng `vifast-fsutil` + `lib/kt865_audit_check.py`: CRC + hash-chain
#     sạch, có summary mint/revoke/token_revoke/token_expire, **không** có `vf1_`/token/hash.
#
# # Ca âm (bỏ `-device virtio-rng-pci`)
#   * `# rng: nodev`, desktop vẫn lên; `sendkey alt-p` ⇒ `# [LOCAL] pair fail profile=agent
#     reason=no-entropy` (không mint token), audit bền `pair mint agent ttl=36000 reason=no_rng`
#     (Rejected `pair_denied`), đĩa không có `vf1_`; 0 PANIC.
#
# # Đỏ-trước (K7)
#   Ảnh build từ base `accaa893`: phím `alt-p` rơi xuống shell (không có dòng pairing), WS token
#   không tồn tại (chỉ `?role=`) ⇒ các check driver/audit đỏ; khớp kế hoạch test `kt865_ws_auth.rs`.
#
# Dùng:
#   bash test/boot/kt865-auth.sh [--image <ảnh>] [--no-build] [--logdir <dir>]
#   KT865_TARGET=<thư-mục-target> (mặc định target-task/kt865), KT865_SKIP_BUILD=1,
#   KT865_IMAGE=<ảnh>, KT865_FSUTIL=<fsutil>, KT865_LOGDIR=<dir>.
# QEMU tuần tự (1 tại một thời điểm), chỉ kill process group do `qemu_guard.sh` của script tạo.
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=../../bin/lib/os-root.sh
. "$HERE/../../bin/lib/os-root.sh"
os_root_init "$HERE"
V2_ROOT="$OS_SRC"
REPO_ROOT="$OS_ROOT"
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin:$PATH"

TARGET="riscv64gc-unknown-none-elf"
KT865_TARGET="${KT865_TARGET:-target-task/kt865}"
case "$KT865_TARGET" in
    /*) TD="$KT865_TARGET" ;;
    *) TD="$V2_ROOT/$KT865_TARGET" ;;
esac
IMG_DIR="$TD/$TARGET/release"
IMAGE="${KT865_IMAGE:-}"
FEATURES="product-desktop"
LOGDIR="${KT865_LOGDIR:-$TD/logs}"
BUILD=1
[ "${KT865_SKIP_BUILD:-0}" = 1 ] && BUILD=0
FSUTIL="${KT865_FSUTIL:-$TD/release/vifast-fsutil}"
NODE=""
PY=""
QEMU=""
SBI=""
GUEST_PORT=8080
CHECKS=0
FAILS=0
TMP=""
QG_INIT=0
BOOT_PID=""
BOOT_PGID=""
BOOT_LOG=""

usage() {
    cat <<'EOF'
Dùng: bash test/boot/kt865-auth.sh [--image <ảnh>] [--no-build] [--logdir <dir>] [--help]
Môi trường: KT865_TARGET (mặc định target-task/kt865), KT865_SKIP_BUILD=1, KT865_IMAGE,
            KT865_FSUTIL, KT865_LOGDIR.
EOF
}

while [ $# -gt 0 ]; do
    case "$1" in
        --image)
            [ $# -ge 2 ] || { usage >&2; exit 2; }
            IMAGE="$2"
            BUILD=0
            shift 2
            ;;
        --no-build)
            BUILD=0
            shift
            ;;
        --logdir)
            [ $# -ge 2 ] || { usage >&2; exit 2; }
            LOGDIR="$2"
            shift 2
            ;;
        --help | -h)
            usage
            exit 0
            ;;
        *)
            usage >&2
            exit 2
            ;;
    esac
done

die() {
    echo "kt865-auth.sh: $*" >&2
    exit 2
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

has() { LC_ALL=C grep -aEq -- "$2" "$1" 2>/dev/null; }

find_tools() {
    QEMU="$(command -v qemu-system-riscv64 || true)"
    [ -n "$QEMU" ] || die "không có qemu-system-riscv64"
    PY="$(command -v python3.12 || command -v python3.11 || command -v python3 || true)"
    [ -n "$PY" ] || die "không có python3"
    NODE="$(command -v node || true)"
    [ -n "$NODE" ] || die "không có node"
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
    if [ -z "$IMAGE" ]; then
        if [ "$BUILD" = 1 ]; then
            mkdir -p "$LOGDIR" || die "không tạo được $LOGDIR"
            echo "# kt865-auth.sh: build $TARGET release features=$FEATURES (TD=$TD)"
            (
                cd "$V2_ROOT" && CARGO_TARGET_DIR="$TD" cargo build --manifest-path kernel/Cargo.toml \
                    -p vifast-kbin-riscv64 --bin vifast-kbin-riscv64 --target "$TARGET" --release \
                    --features "$FEATURES"
            ) >"$LOGDIR/build.log" 2>&1 || die "build ảnh FAIL (xem $LOGDIR/build.log)"
            grep -a 'KT-888 ratchet termsrv_desktop.elf' "$LOGDIR/build.log" | tail -1 || true
        fi
        IMAGE="$IMG_DIR/vifast-kbin-riscv64"
    fi
    [ -x "$IMAGE" ] || die "không thấy ảnh $IMAGE"
    if [ ! -x "$FSUTIL" ]; then
        mkdir -p "$LOGDIR" || die "không tạo được $LOGDIR"
        (
            cd "$V2_ROOT" && CARGO_TARGET_DIR="$TD" cargo build --release -p vifast-fsutil
        ) >"$LOGDIR/fsutil-build.log" 2>&1 || die "build vifast-fsutil FAIL"
    fi
    [ -x "$FSUTIL" ] || die "không thấy vifast-fsutil: $FSUTIL"
    echo "# kt865-auth.sh: image=$IMAGE sha256_16=$(shasum -a 256 "$IMAGE" 2>/dev/null | cut -c1-16)"
}

seed_disk() { # <disk>
    local disk="$1"
    printf 'ViFast desktop\n' >"$TMP/hello.txt"
    printf 'notes' >"$TMP/notes.txt"
    rm -f "$disk"
    dd if=/dev/zero of="$disk" bs=1024 count=4096 >/dev/null 2>&1 || return 1
    "$FSUTIL" mkfs "$disk" >/dev/null || return 1
    "$FSUTIL" put-file "$disk" /hello.txt "$TMP/hello.txt" >/dev/null || return 1
    "$FSUTIL" put-file "$disk" /notes.txt "$TMP/notes.txt" >/dev/null || return 1
    [ "$("$FSUTIL" get "$disk" /hello.txt 2>/dev/null)" = "ViFast desktop" ] || return 1
}

free_port() {
    "$PY" -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1]); s.close()'
}

wait_re() { # <log> <regex> <limit_ds>
    local log="$1" re="$2" limit="$3" i=0
    while [ "$i" -lt "$limit" ]; do
        has "$log" "$re" && return 0
        kill -0 "$BOOT_PID" 2>/dev/null || return 1
        sleep 0.1
        i=$((i + 1))
    done
    return 1
}

stop_boot() {
    [ -n "$BOOT_PGID" ] && qg_kill_group "$BOOT_PGID" 2>/dev/null
    [ -n "$BOOT_PID" ] && wait "$BOOT_PID" 2>/dev/null
    BOOT_PID=""
    BOOT_PGID=""
}

audit_check() { # <audit.log> <tokens-file|-> [require...]
    local log="$1" tokens="$2"
    shift 2
    local args=()
    [ "$tokens" != "-" ] && args+=(--tokens-file "$tokens")
    local r
    for r in "$@"; do
        args+=(--require "$r")
    done
    "$PY" "$HERE/lib/kt865_audit_check.py" "$log" "${args[@]}"
}

run_positive() {
    local disk="$TMP/disk-pos.img" hostport sock log drv tokens audit
    disk="$TMP/disk-pos.img"
    hostport="$(free_port)" || die "không lấy được cổng host"
    sock="$TMP/mon-pos.sock"
    log="$LOGDIR/positive.log"
    drv="$LOGDIR/driver.log"
    tokens="$TMP/tokens.txt"
    audit="$LOGDIR/audit-positive.log"
    seed_disk "$disk" || die "seed đĩa dương FAIL"
    rm -f "$sock"
    BOOT_LOG="$log"
    if ! qg_start "$log" 900 "$QEMU" -machine virt,aia=none,aclint=on -bios "$SBI" \
        -kernel "$IMAGE" -nographic -cpu rv64 -m 128M -smp 1 -no-reboot \
        -drive "file=$disk,if=none,id=d0,format=raw" -device virtio-blk-pci,drive=d0 \
        -netdev "user,id=n0,hostfwd=tcp:127.0.0.1:$hostport-:$GUEST_PORT" \
        -device virtio-net-pci,netdev=n0 \
        -device virtio-gpu-pci -device virtio-rng-pci -device virtio-keyboard-pci -display none \
        -monitor "unix:$sock,server=on,wait=off"; then
        die "QEMU dương không khởi động được (err=${QG_START_ERR:-?})"
    fi
    BOOT_PID="$QG_LAST_PID"
    BOOT_PGID="$QG_LAST_PGID"
    echo "# kt865-auth.sh: positive QEMU pid=$BOOT_PID pgid=${BOOT_PGID:-?} hostfwd=$hostport"
    local ready=0
    if wait_re "$log" '^# term: desktop=1' 400 && wait_re "$log" '# rng: bytes=2048' 200 &&
        wait_re "$log" '# rng: .*ok=1' 100 && wait_re "$log" '^# \[UIGW\] ready' 200 &&
        wait_re "$log" 'shell>' 200; then
        ready=1
    fi
    tap $([ "$ready" = 1 ] && echo 0 || echo 1) "boot-positive-ready-rng (desktop=1 + rng bytes=2048 ok=1 + UIGW ready + shell>)"

    local dpid="" i=0 rc=0
    "$NODE" "$HERE/lib/kt865_token_ws.js" --host 127.0.0.1 --port "$hostport" \
        --monitor "$sock" --serial "$log" --proto "$REPO_ROOT/tools/vifast-uigw/web/proto.js" \
        >"$drv" 2>&1 &
    dpid=$!
    while kill -0 "$dpid" 2>/dev/null && [ "$i" -lt 450 ]; do
        sleep 0.1
        i=$((i + 1))
    done
    if kill -0 "$dpid" 2>/dev/null; then
        kill "$dpid" 2>/dev/null
    fi
    wait "$dpid" 2>/dev/null
    rc=$?
    sed 's/^/# driver: /' "$drv"
    echo "# kt865-auth.sh: driver rc=$rc"
    local id
    for id in 1 2 3 4 5 6; do
        if grep -aq "^RESULT $id ok " "$drv"; then
            tap 0 "driver-$id $(grep -a "^RESULT $id ok " "$drv" | head -1 | sed "s/^RESULT $id ok //")"
        else
            local bad
            bad="$(grep -a "^RESULT $id fail " "$drv" | head -1 || true)"
            tap 1 "driver-$id [${bad:-không có RESULT (rc=$rc)}]"
        fi
    done

    stop_boot
    if ! "$FSUTIL" get "$disk" /audit.log >"$audit" 2>/dev/null; then
        tap 1 "audit-log-host-get (không đọc được /audit.log)"
        tap 1 "audit-mint-revoke-expire-present"
        tap 1 "audit-no-token-secret"
    else
        grep -aoE 'token=vf1_[0-9a-f]{64}' "$log" | cut -d= -f2 >"$tokens" || true
        local tok_n
        tok_n="$(wc -l <"$tokens" | tr -d ' ')"
        echo "# kt865-auth.sh: tokens_local_lines=$tok_n"
        local out
        if out="$(audit_check "$audit" "$tokens")"; then
            tap 0 "audit-log-crc-chain-clean ($(printf '%s' "$out" | head -1))"
        else
            tap 1 "audit-log-crc-chain-clean [$out]"
        fi
        local out2
        out2="$(audit_check "$audit" "$tokens" \
            'pair mint agent:2 profile=agent' \
            'pair revoke 1 target=agent:2' \
            'token_revoke target=agent:2' \
            'pair mint remote:3 profile=remote-ro' \
            'token_expire target=remote:3')"
        tap $([ $? = 0 ] && echo 0 || echo 1) "audit-mint-revoke-expire-present [$out2]"
        if [ "$tok_n" = 2 ] && audit_check "$audit" "$tokens" >/dev/null 2>&1; then
            tap 0 "audit-no-token-secret (tokens_local_lines=2; 0 vf1_/plaintext/hash)"
        else
            tap 1 "audit-no-token-secret (tokens_local_lines=$tok_n)"
        fi
    fi
    if ! has "$log" 'PANIC:'; then
        tap 0 "positive-no-panic"
    else
        tap 1 "positive-no-panic (thấy PANIC:)"
    fi
}

sendkey_neg() { # <sock> <key>
    "$PY" - "$1" "$2" <<'PY'
import socket, sys, time
s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
s.settimeout(5.0)
s.connect(sys.argv[1])
buf = b""
deadline = time.time() + 5
while b"(qemu)" not in buf and time.time() < deadline:
    buf += s.recv(4096)
s.sendall(("sendkey %s\n" % sys.argv[2]).encode())
buf = b""
deadline = time.time() + 5
while b"(qemu)" not in buf and time.time() < deadline:
    buf += s.recv(4096)
s.close()
PY
}

run_negative() {
    local disk="$TMP/disk-neg.img" hostport sock log audit
    disk="$TMP/disk-neg.img"
    hostport="$(free_port)" || die "không lấy được cổng host"
    sock="$TMP/mon-neg.sock"
    log="$LOGDIR/negative.log"
    audit="$LOGDIR/audit-negative.log"
    seed_disk "$disk" || die "seed đĩa âm FAIL"
    rm -f "$sock"
    BOOT_LOG="$log"
    if ! qg_start "$log" 600 "$QEMU" -machine virt,aia=none,aclint=on -bios "$SBI" \
        -kernel "$IMAGE" -nographic -cpu rv64 -m 128M -smp 1 -no-reboot \
        -drive "file=$disk,if=none,id=d0,format=raw" -device virtio-blk-pci,drive=d0 \
        -netdev "user,id=n0,hostfwd=tcp:127.0.0.1:$hostport-:$GUEST_PORT" \
        -device virtio-net-pci,netdev=n0 \
        -device virtio-gpu-pci -device virtio-keyboard-pci -display none \
        -monitor "unix:$sock,server=on,wait=off"; then
        die "QEMU âm không khởi động được (err=${QG_START_ERR:-?})"
    fi
    BOOT_PID="$QG_LAST_PID"
    BOOT_PGID="$QG_LAST_PGID"
    echo "# kt865-auth.sh: negative QEMU pid=$BOOT_PID pgid=${BOOT_PGID:-?} hostfwd=$hostport"
    local ready=0
    if wait_re "$log" '^# term: desktop=1' 400 && wait_re "$log" '^# rng: nodev' 100 &&
        wait_re "$log" 'shell>' 200; then
        ready=1
    fi
    tap $([ "$ready" = 1 ] && echo 0 || echo 1) "negative-no-rng-boot-ready (rng: nodev, desktop=1, shell>)"
    sendkey_neg "$sock" alt-p || true
    local fail=0
    if wait_re "$log" '^# \[LOCAL\] pair fail profile=agent reason=no-entropy' 100; then
        fail=1
    fi
    wait_re "$log" '^# \[UIGW\] audit-durable seq=[0-9]+ ok=1' 80 || true
    if [ "$fail" = 1 ] && ! has "$log" '^# \[LOCAL\] pair mint' && ! has "$log" 'vf1_'; then
        tap 0 "negative-pair-fail-closed-no-token (reason=no-entropy, 0 mint, 0 vf1_)"
    else
        tap 1 "negative-pair-fail-closed-no-token"
    fi
    stop_boot
    if "$FSUTIL" get "$disk" /audit.log >"$audit" 2>/dev/null; then
        local out
        out="$(audit_check "$audit" - 'pair mint agent ttl=36000 reason=no_rng')"
        tap $([ $? = 0 ] && echo 0 || echo 1) "negative-audit-pair-denied [$out]"
    else
        tap 1 "negative-audit-pair-denied (không đọc được /audit.log)"
    fi
    if ! has "$log" 'PANIC:'; then
        tap 0 "negative-no-panic"
    else
        tap 1 "negative-no-panic (thấy PANIC:)"
    fi
}

main() {
    mkdir -p "$LOGDIR" || die "không tạo được $LOGDIR"
    find_tools
    build_image
    TMP="$(mktemp -d "${TMPDIR:-/tmp}/kt865-auth.XXXXXX")" || die "không tạo được tmp"
    # shellcheck source=/dev/null
    . "$HERE/qemu_guard.sh"
    QG_DIR="$TMP"
    QG_LOG="$LOGDIR/qemu_guard.log"
    export QG_DIR QG_LOG
    qg_init || die "qemu_guard: không khởi tạo được"
    QG_INIT=1
    cleanup_all() {
        stop_boot
        [ "$QG_INIT" = 1 ] && qg_cleanup 2>/dev/null
        [ -n "$TMP" ] && rm -rf "$TMP"
    }
    trap cleanup_all EXIT INT TERM
    echo "TAP version 13"
    run_positive
    run_negative
    cleanup_all
    trap - EXIT INT TERM
    echo "# kt865-auth.sh: logdir=$LOGDIR"
    echo "1..$CHECKS"
    if [ "$FAILS" -ne 0 ]; then
        echo "# kt865-auth.sh: $FAILS/$CHECKS phép kiểm ĐỎ"
        exit 1
    fi
    echo "# kt865-auth.sh: $CHECKS/$CHECKS phép kiểm xanh"
    exit 0
}

main
