#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **`KT-867`** — harness QEMU standalone: **loopback guard host** + **TLS edge dev preview**
# (`tools/uigw-edge.py`) trước static host + guest WS `/ws`. Ảnh `product-desktop` (RNG +
# display none), token Agent mint qua Local native (`Alt+P`), cert self-signed ephemeral trong
# tmp. **TLS ngoài ELF**: guest/ảnh không đổi; edge chỉ forward byte, guest vẫn xác thực token/
# policy/audit.
#
# # Phép kiểm (TAP)
#   1. boot-desktop-rng-ready (term desktop=1 + rng ok + UIGW ready + ws:8080 + shell>)
#   2. host static tu-choi non-loopback (0.0.0.0/[::]/192.0.2.1) TRƯỚC khi bind + không listen
#   3. host edge tu-choi non-loopback khi không TLS (--no-tls) trước khi bind + không listen
#   4. host edge chấp nhận non-loopback khi có TLS (--cert/--key)
#   5. mint token Agent qua Local native (không in token)
#   6-11. driver Node `kt867_edge_ws.js`: HTTPS static qua edge; WSS subprotocol → Hello Agent +
#        Attach Ack/Snapshot; WSS Bearer → Hello; WSS không token ⇒ 403; query legacy ⇒ 403;
#        token giả ⇒ 403 (guest xác thực; edge không cấp quyền)
#  12. edge log không chứa token/`vf1_`/Authorization/subprotocol/Bearer/audit-head
#  13. guest serial: token chỉ ở đúng dòng `# [LOCAL] pair mint` (1 dòng, không ở `[UIGW]`),
#      không header auth nào trong serial
#  14. edge không ghi audit/anchor (cwd trống; `--help` không có --anchor/--audit)
#  15. ảnh không nhúng edge/TLS stack (`uigw-edge`, `OpenSSL`, `rustls`, `mbedtls`)
#  16. no-panic
#
# Không thêm bước T2 (T2 giữ 118); QEMU tuần tự 1, chỉ kill PID/PGID do script này tạo
# (`qemu_guard.sh`), không `pkill -f qemu-system`.
#
# Dùng:
#   bash test/boot/kt867-tls-edge.sh [--image <ảnh>] [--no-build] [--logdir <dir>]
# Môi trường: KT867_TARGET (mặc định target-task/kt867), KT867_SKIP_BUILD=1, KT867_IMAGE,
#   KT867_LOGDIR.
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=../../bin/lib/os-root.sh
. "$HERE/../../bin/lib/os-root.sh"
os_root_init "$HERE"
# shellcheck source=lib/ws_token.sh
. "$HERE/lib/ws_token.sh"
V2_ROOT="$OS_SRC"
REPO_ROOT="$OS_ROOT"
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin:$PATH"

TARGET="riscv64gc-unknown-none-elf"
KT867_TARGET="${KT867_TARGET:-target-task/kt867}"
case "$KT867_TARGET" in
    /*) TD="$KT867_TARGET" ;;
    *) TD="$V2_ROOT/$KT867_TARGET" ;;
esac
IMG_DIR="$TD/$TARGET/release"
IMAGE="${KT867_IMAGE:-}"
FEATURES="product-desktop"
LOGDIR="${KT867_LOGDIR:-$TD/logs}"
BUILD=1
[ "${KT867_SKIP_BUILD:-0}" = 1 ] && BUILD=0
FSUTIL="${KT867_FSUTIL:-$TD/release/vifast-fsutil}"
UIGW_BIN="${KT867_UIGW_BIN:-$TD/debug/vifast-uigw}"
EDGE_PY="$V2_ROOT/tools/uigw-edge.py"
DRIVER_JS="$HERE/lib/kt867_edge_ws.js"
GUEST_PORT=8080
CHECKS=0
FAILS=0
TMP=""
QEMU=""
SBI=""
PY=""
NODE=""
BOOT_PID=""
BOOT_PGID=""
BOOT_LOG=""
STATIC_PID=""
EDGE_PID=""
EDGE_NL_PID=""
DRIVER_PID=""
QG_INIT=0
TOKEN=""

usage() {
    cat <<'EOF'
Dùng: bash test/boot/kt867-tls-edge.sh [--image <ảnh>] [--no-build] [--logdir <dir>] [--help]
Môi trường: KT867_TARGET (mặc định target-task/kt867), KT867_SKIP_BUILD=1, KT867_IMAGE,
            KT867_LOGDIR.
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
        --no-build) BUILD=0; shift ;;
        --logdir)
            [ $# -ge 2 ] || { usage >&2; exit 2; }
            LOGDIR="$2"
            shift 2
            ;;
        -h | --help) usage; exit 0 ;;
        *) usage >&2; exit 2 ;;
    esac
done

die() {
    echo "kt867-tls-edge.sh: $*" >&2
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
    [ -f "$EDGE_PY" ] || die "không thấy $EDGE_PY"
    [ -f "$DRIVER_JS" ] || die "không thấy $DRIVER_JS"
}

build_all() {
    mkdir -p "$LOGDIR" || die "không tạo được $LOGDIR"
    if [ -z "$IMAGE" ]; then
        if [ "$BUILD" = 1 ]; then
            echo "# kt867-tls-edge.sh: build $TARGET release features=$FEATURES (TD=$TD)"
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
        (cd "$V2_ROOT" && CARGO_TARGET_DIR="$TD" cargo build --release -p vifast-fsutil) \
            >"$LOGDIR/fsutil-build.log" 2>&1 || die "build vifast-fsutil FAIL"
    fi
    if [ ! -x "$UIGW_BIN" ]; then
        (cd "$V2_ROOT" && CARGO_TARGET_DIR="$TD" cargo build -p vifast-uigw) \
            >"$LOGDIR/uigw-build.log" 2>&1 || die "build vifast-uigw FAIL"
    fi
    [ -x "$FSUTIL" ] || die "không thấy vifast-fsutil: $FSUTIL"
    [ -x "$UIGW_BIN" ] || die "không thấy vifast-uigw: $UIGW_BIN"
}

pick_port() {
    "$PY" -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1]); s.close()'
}

port_closed() { # <port> -> 0 nếu KHÔNG có listener loopback
    "$PY" - "$1" <<'PY'
import socket, sys
p = int(sys.argv[1])
s = socket.socket()
s.settimeout(0.4)
try:
    s.connect(("127.0.0.1", p))
except OSError:
    sys.exit(0)
sys.exit(1)
PY
}

seed_disk() { # <disk>
    local disk="$1"
    printf 'ViFast desktop\n' >"$TMP/hello.txt"
    printf 'notes' >"$TMP/notes.txt"
    dd if=/dev/zero of="$disk" bs=1024 count=4096 >/dev/null 2>&1 || return 1
    "$FSUTIL" mkfs "$disk" >/dev/null || return 1
    "$FSUTIL" put-file "$disk" /hello.txt "$TMP/hello.txt" >/dev/null || return 1
    "$FSUTIL" put-file "$disk" /notes.txt "$TMP/notes.txt" >/dev/null || return 1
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

stop_pid() { # <pid-var>
    local pid="${!1:-}"
    if [ -n "$pid" ] && kill -0 "$pid" 2>/dev/null; then
        kill "$pid" 2>/dev/null || true
        wait "$pid" 2>/dev/null || true
    fi
    eval "$1=''"
}

cleanup() {
    stop_pid DRIVER_PID
    stop_pid STATIC_PID
    stop_pid EDGE_PID
    stop_pid EDGE_NL_PID
    if [ -n "$BOOT_PGID" ] && [ "$QG_INIT" = 1 ]; then
        qg_kill_group "$BOOT_PGID" 2>/dev/null || true
        wait "$BOOT_PID" 2>/dev/null || true
    fi
    if [ "$QG_INIT" = 1 ]; then
        qg_cleanup 2>/dev/null || true
        QG_INIT=0
    fi
    if [ -n "$TMP" ]; then
        rm -rf "$TMP"
    fi
}

host_guard_checks() {
    local p rc err ok
    # 2. static: non-loopback bị từ chối trước khi bind, port không mở.
    ok=1
    for p in "$(pick_port)" "$(pick_port)"; do
        for addr in "0.0.0.0:$p" "[::]:$p" "192.0.2.1:$p"; do
            err="$TMP/static-err.txt"
            "$UIGW_BIN" static --bind "$addr" --ws-url "ws://127.0.0.1:18080/ws" >/dev/null 2>"$err"
            rc=$?
            if [ "$rc" != 2 ] || ! grep -q 'non-loopback' "$err" || ! grep -q 'trước khi bind' "$err"; then
                ok=0
                echo "# kt867: static --bind $addr rc=$rc err=$(tr '\n' ' ' <"$err")" >&2
            fi
        done
        if ! port_closed "$p"; then
            ok=0
            echo "# kt867: static non-loopback vẫn mở cổng $p" >&2
        fi
    done
    tap $([ "$ok" = 1 ] && echo 0 || echo 1) "host-static-tu-choi-non-loopback-truoc-khi-bind"

    # 3. edge: non-loopback không TLS bị từ chối trước khi bind, port không mở.
    ok=1
    for p in "$(pick_port)"; do
        err="$TMP/edge-err.txt"
        "$PY" "$EDGE_PY" --bind "0.0.0.0:$p" --static "127.0.0.1:$WEBPORT" \
            --ws "127.0.0.1:$HOSTPORT" --no-tls >/dev/null 2>"$err"
        rc=$?
        if [ "$rc" != 2 ] || ! grep -q 'non-loopback' "$err" || ! grep -q 'trước khi bind' "$err"; then
            ok=0
            echo "# kt867: edge no-tls 0.0.0.0 rc=$rc err=$(tr '\n' ' ' <"$err")" >&2
        fi
        if ! port_closed "$p"; then
            ok=0
            echo "# kt867: edge no-tls vẫn mở cổng $p" >&2
        fi
        "$PY" "$EDGE_PY" --bind "192.0.2.1:$p" --static "127.0.0.1:$WEBPORT" \
            --ws "127.0.0.1:$HOSTPORT" --no-tls >/dev/null 2>"$err"
        if [ $? != 2 ] || ! grep -q 'non-loopback' "$err"; then
            ok=0
            echo "# kt867: edge no-tls 192.0.2.1 không bị từ chối đúng" >&2
        fi
    done
    tap $([ "$ok" = 1 ] && echo 0 || echo 1) "host-edge-tu-choi-non-loopback-khong-tls"

    # 4. edge: non-loopback CÓ TLS chấp nhận bind.
    ok=0
    p="$(pick_port)"
    : >"$LOGDIR/edge-nonloop.log"
    "$PY" "$EDGE_PY" --bind "0.0.0.0:$p" --static "127.0.0.1:$WEBPORT" \
        --ws "127.0.0.1:$HOSTPORT" --cert "$TMP/cert/edge-cert.pem" \
        --key "$TMP/cert/edge-key.pem" >"$LOGDIR/edge-nonloop.log" 2>&1 &
    EDGE_NL_PID=$!
    local i=0
    while [ "$i" -lt 60 ]; do
        if has "$LOGDIR/edge-nonloop.log" "edge: listen https://0.0.0.0:$p"; then
            ok=1
            break
        fi
        kill -0 "$EDGE_NL_PID" 2>/dev/null || break
        sleep 0.1
        i=$((i + 1))
    done
    stop_pid EDGE_NL_PID
    tap $([ "$ok" = 1 ] && echo 0 || echo 1) "host-edge-chap-nhan-non-loopback-khi-co-tls"
}

main() {
    mkdir -p "$LOGDIR" || die "không tạo được $LOGDIR"
    find_tools
    build_all
    TMP="$(mktemp -d "${TMPDIR:-/tmp}/kt867-edge.XXXXXX")" || die "không tạo được tmp"
    echo "# kt867-tls-edge.sh: image=$IMAGE sha256=$(shasum -a 256 "$IMAGE" 2>/dev/null | awk '{print $1}') bytes=$(wc -c <"$IMAGE" | tr -d ' ')"
    echo "# kt867-tls-edge.sh: uigw=$UIGW_BIN edge=$EDGE_PY"

    # cert self-signed ephemeral trong tmp (không commit khoá).
    if ! "$PY" "$EDGE_PY" --gen-cert "$TMP/cert" >"$LOGDIR/gen-cert.out" 2>&1 ||
        [ ! -f "$TMP/cert/edge-cert.pem" ] || [ ! -f "$TMP/cert/edge-key.pem" ]; then
        die "gen-cert thất bại (xem $LOGDIR/gen-cert.out)"
    fi
    echo "# kt867-tls-edge.sh: cert self-signed trong TMP (không commit key); openssl=$("$PY" -c 'import shutil; print(shutil.which("openssl"))')"

    HOSTPORT="$(pick_port)" || die "không lấy được cổng hostfwd"
    WEBPORT="$(pick_port)" || die "không lấy được cổng static"
    EDGEPORT="$(pick_port)" || die "không lấy được cổng edge"
    local disk="$TMP/disk.img" sock="$TMP/mon.sock" audit_pre
    seed_disk "$disk" || die "seed đĩa FAIL"
    BOOT_LOG="$LOGDIR/boot.log"
    local static_log="$LOGDIR/static.log" edge_log="$LOGDIR/edge.log"
    local edge_cwd="$TMP/edge-cwd"
    mkdir -p "$edge_cwd"
    rm -f "$BOOT_LOG" "$static_log" "$edge_log"
    : >"$BOOT_LOG"
    : >"$static_log"
    : >"$edge_log"

    echo "TAP version 13"
    host_guard_checks

    # Host tĩnh loopback: config ws-url = wss:// qua edge (Web dùng WSS; validate_ws_url chấp nhận).
    "$UIGW_BIN" static --bind "127.0.0.1:$WEBPORT" --ws-url "wss://127.0.0.1:$EDGEPORT/ws" \
        >>"$static_log" 2>&1 &
    STATIC_PID=$!
    local i=0
    while [ "$i" -lt 100 ]; do
        has "$static_log" 'static: http://' && break
        kill -0 "$STATIC_PID" 2>/dev/null || die "static host thoát (xem $static_log)"
        sleep 0.1
        i=$((i + 1))
    done
    [ "$i" -lt 100 ] || die "static host không lên (xem $static_log)"

    # Edge TLS self-signed loopback: static upstream + guest WS upstream (hostfwd).
    (cd "$edge_cwd" && "$PY" "$EDGE_PY" --bind "127.0.0.1:$EDGEPORT" \
        --static "127.0.0.1:$WEBPORT" --ws "127.0.0.1:$HOSTPORT" \
        --cert "$TMP/cert/edge-cert.pem" --key "$TMP/cert/edge-key.pem") \
        >>"$edge_log" 2>&1 &
    EDGE_PID=$!
    i=0
    while [ "$i" -lt 100 ]; do
        if has "$edge_log" "edge: listen https://127.0.0.1:$EDGEPORT"; then
            break
        fi
        kill -0 "$EDGE_PID" 2>/dev/null || die "edge thoát (xem $edge_log)"
        sleep 0.1
        i=$((i + 1))
    done
    [ "$i" -lt 100 ] || die "edge không lên (xem $edge_log)"

    # shellcheck source=/dev/null
    . "$HERE/qemu_guard.sh"
    QG_DIR="$TMP"
    QG_LOG="$LOGDIR/qemu_guard.log"
    export QG_DIR QG_LOG
    qg_init || die "qemu_guard: không khởi tạo được"
    QG_INIT=1
    qg_tmp "$sock"

    if ! qg_start "$BOOT_LOG" 700 "$QEMU" -machine virt,aia=none,aclint=on -bios "$SBI" \
        -kernel "$IMAGE" -nographic -cpu rv64 -m 128M -smp 1 -no-reboot \
        -drive "file=$disk,if=none,id=d0,format=raw" -device virtio-blk-pci,drive=d0 \
        -netdev "user,id=n0,hostfwd=tcp:127.0.0.1:$HOSTPORT-:$GUEST_PORT" \
        -device virtio-net-pci,netdev=n0 \
        -device virtio-gpu-pci -device virtio-rng-pci -device virtio-keyboard-pci -display none \
        -monitor "unix:$sock,server=on,wait=off"; then
        die "QEMU không khởi động được (xem $BOOT_LOG; err=${QG_START_ERR:-?})"
    fi
    BOOT_PID="$QG_LAST_PID"
    BOOT_PGID="$QG_LAST_PGID"
    echo "# kt867-tls-edge.sh: QEMU pid=$BOOT_PID pgid=${BOOT_PGID:-?} hostfwd=127.0.0.1:$HOSTPORT edge=127.0.0.1:$EDGEPORT"

    local ready=0
    if wait_re "$BOOT_LOG" '^# term: desktop=1' 500 &&
        wait_re "$BOOT_LOG" '# \[UIGW\] ws listen port=8080 ok=1' 200 &&
        wait_re "$BOOT_LOG" '^# \[UIGW\] ready heap=' 200 &&
        wait_re "$BOOT_LOG" 'shell>' 400; then
        ready=1
    fi
    tap $([ "$ready" = 1 ] && echo 0 || echo 1) "boot-desktop-rng-ready"
    echo "# kt867-tls-edge.sh: boot ready=$ready (log=$BOOT_LOG)"

    # Mint token Agent qua Local native (Alt+P) — token chỉ dùng trong biến, không in.
    TOKEN="$(ws_mint_token "$sock" "$BOOT_LOG" agent 8000 2>"$LOGDIR/mint.err")" || TOKEN=""
    local mint_ok=1
    if [ -n "$TOKEN" ] && [ "${#TOKEN}" = 68 ] && [ "${TOKEN#vf1_}" != "$TOKEN" ]; then
        mint_ok=0
    fi
    tap "$mint_ok" "mint-token-agent-local-pairing (len=${#TOKEN} prefix=vf1_)"

    if [ "$mint_ok" = 0 ]; then
        local drv="$LOGDIR/driver.log" dpid="" di=0
        "$NODE" "$DRIVER_JS" --host 127.0.0.1 --port "$EDGEPORT" --token "$TOKEN" \
            --proto "$V2_ROOT/tools/vifast-uigw/web/proto.js" \
            --expect-config "wss://127.0.0.1:$EDGEPORT/ws" >"$drv" 2>"$LOGDIR/driver.err" &
        DRIVER_PID=$!
        while kill -0 "$DRIVER_PID" 2>/dev/null && [ "$di" -lt 900 ]; do
            sleep 0.1
            di=$((di + 1))
        done
        if kill -0 "$DRIVER_PID" 2>/dev/null; then
            kill -KILL "$DRIVER_PID" 2>/dev/null || true
            wait "$DRIVER_PID" 2>/dev/null || true
            echo "# kt867: driver quá hạn 90s" >&2
        fi
        wait "$DRIVER_PID" 2>/dev/null
        DRIVER_PID=""
        local id line st
        for id in 1 2 3 4 5 6; do
            line="$(grep -a "^RESULT $id " "$drv" | tail -1 || true)"
            st="$(printf '%s' "$line" | awk '{print $3}')"
            if [ "$st" = ok ]; then
                tap 0 "driver-$id $(printf '%s' "$line" | cut -d' ' -f4- | cut -c1-240)"
            else
                tap 1 "driver-$id [${line:-không có RESULT}]"
            fi
        done
    else
        for id in 1 2 3 4 5 6; do
            tap 1 "driver-$id [không mint được token — xem $LOGDIR/mint.err]"
        done
    fi

    # 12. edge log sạch token/header; có log request (chứng minh edge đã chạy).
    local leak reqs
    leak="$(LC_ALL=C grep -a -c -E 'vf1_|Authorization|Bearer|Sec-WebSocket-Protocol|vifast-token|audit-head' "$edge_log" 2>/dev/null || true)"
    reqs="$(LC_ALL=C grep -a -c 'req route=' "$edge_log" 2>/dev/null || true)"
    case "$leak" in '' | *[!0-9]*) leak=99 ;; esac
    case "$reqs" in '' | *[!0-9]*) reqs=0 ;; esac
    if [ "$leak" = 0 ] && [ "$reqs" -gt 0 ]; then
        tap 0 "edge-log-khong-lo-token-header (req_lines=$reqs leak=0)"
    else
        tap 1 "edge-log-khong-lo-token-header (req_lines=$reqs leak=$leak)"
    fi

    # 13. guest serial: token chỉ ở dòng Local pair mint (1 lần), không ở [UIGW]/header auth.
    local tok_n tok_bad uigw_tok hdr_n
    tok_n="$(LC_ALL=C grep -a -c -F "$TOKEN" "$BOOT_LOG" 2>/dev/null || true)"
    tok_bad="$(LC_ALL=C grep -a -F "$TOKEN" "$BOOT_LOG" 2>/dev/null | grep -av '^# \[LOCAL\] pair mint' | wc -l | tr -d ' ')"
    uigw_tok="$(LC_ALL=C grep -a '\[UIGW\]' "$BOOT_LOG" 2>/dev/null | grep -a -c -F "$TOKEN" || true)"
    hdr_n="$(LC_ALL=C grep -a -c -E 'Authorization|Sec-WebSocket-Protocol|vifast-token' "$BOOT_LOG" 2>/dev/null || true)"
    if [ "$tok_n" = 1 ] && [ "$tok_bad" = 0 ] && [ "$uigw_tok" = 0 ] && [ "$hdr_n" = 0 ]; then
        tap 0 "guest-serial-token-chi-dong-local-pair (occurrences=1 uigw=0 header=0)"
    else
        tap 1 "guest-serial-token-chi-dong-local-pair (occurrences=$tok_n bad=$tok_bad uigw=$uigw_tok header=$hdr_n)"
    fi

    # 14. edge không ghi audit/anchor: cwd trống; --help không có --anchor/--audit.
    local anc_n help_bad=0
    anc_n="$(find "$edge_cwd" -type f 2>/dev/null | wc -l | tr -d ' ')"
    if "$PY" "$EDGE_PY" --help 2>&1 | grep -aqE -- '--(anchor|audit)'; then
        help_bad=1
    fi
    if [ "$anc_n" = 0 ] && [ "$help_bad" = 0 ]; then
        tap 0 "edge-khong-ghi-audit-anchor (cwd_files=0 help_options=0)"
    else
        tap 1 "edge-khong-ghi-audit-anchor (cwd_files=$anc_n help_bad=$help_bad)"
    fi

    # 15. ảnh không nhúng edge/TLS stack.
    local tls_hit
    tls_hit="$(LC_ALL=C grep -a -c -E 'uigw-edge|OpenSSL|rustls|mbedtls|BoringSSL' "$IMAGE" 2>/dev/null || true)"
    case "$tls_hit" in '' | *[!0-9]*) tls_hit=99 ;; esac
    tap $([ "$tls_hit" = 0 ] && echo 0 || echo 1) "image-khong-nhung-tls-edge (hits=$tls_hit)"

    # 16. no panic.
    if has "$BOOT_LOG" 'PANIC:'; then
        tap 1 "positive-no-panic (thấy PANIC:)"
    else
        tap 0 "positive-no-panic"
    fi

    cleanup
    trap - EXIT INT TERM
    echo "# kt867-tls-edge.sh: logdir=$LOGDIR"
    echo "1..$CHECKS"
    if [ "$FAILS" -ne 0 ]; then
        echo "# kt867-tls-edge.sh: $FAILS/$CHECKS phép kiểm ĐỎ"
        exit 1
    fi
    echo "# kt867-tls-edge.sh: $CHECKS/$CHECKS phép kiểm xanh"
    exit 0
}

trap cleanup EXIT INT TERM
main
