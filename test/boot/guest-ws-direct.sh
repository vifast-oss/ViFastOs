#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **`KT-846b` (U5-3b) + `KT-865b`** — WS server `/ws` **trực tiếp trong guest** qua `socket.vidl`
# `listen`/`accept` (không qua relay): host nối thẳng `ws://127.0.0.1:<HOSTPORT>/ws` vào cổng
# guest 8080 (SLIRP `hostfwd`). **KT-865b**: không query/role; actor/scope từ token Local
# (`Alt+P` Agent(2), `Alt+O` Remote(3)) gửi qua `Authorization: Bearer` hoặc subprotocol Web
# `Sec-WebSocket-Protocol: vifast-ui, vifast-token.<token>`; query/legacy/thiếu token ⇒ 403.
# Ảnh `product-desktop`; 1 listener + ≤3 WS client = `MAX_SESSIONS=4`.
#
# # Phép kiểm (TAP)
#   1. boot-desktop-ready: `# term: desktop=1` + `# [UIGW] ready heap=…/…` + `shell>`.
#   2. kernel-ws-net-cap: `# product term: ws net ep=46 reply=47 caps=1` (cap net cho termsrv).
#   3. ws-listener-up: `# [UIGW] ws listen port=8080 ok=1`.
#   4. http-auth-gate-403-and-101-accept: query (legacy `?role=`/`?id=`/`?token=`), thiếu
#      token, token giả/scheme sai, header trùng/xung đột, subprotocol lạ/path lạ ⇒ 403 không
#      Accept; Bearer hợp lệ & subprotocol Web (`echo vifast-ui`) ⇒ 101 + `Sec-WebSocket-Accept`
#      RFC 6455; `GET /` ⇒ 403 (không có web tĩnh).
#   5. two-ws-clients-actor-split: 2 WS client đồng thời ⇒ Hello `Remote(3)` (token) vs
#      `Agent(2)` (token), ClientId khác; Hello/Ack riêng không lẫn; Attach ⇒ Snapshot.
#   6. remote-write-forbidden-no-write-lease: Remote(3) RequestWrite ⇒ Forbidden; write ⇒
#      NoWriteLease; B không nhận Rejected riêng của A.
#   7. agent-lease-and-write-upsert: Agent(2) RequestWrite ⇒ Ack+Lease Agent(2) tới cả A/B;
#      Invoke open ⇒ Upsert tới cả hai, Ack chỉ tới B.
#   8. owner-close-releases-lease: đóng WS owner (B) ⇒ A nhận Lease holder=None ngay; serial
#      `# [UIGW] lease holder=none`; agent mới giữ lease lại được (guest authority).
#   9. local-native-preempts-lease: phím native qua QMP `sendkey` (Tab/Down) ⇒ Lease Local tới
#      cả WS client + serial `lease holder=local`; Agent RequestWrite ⇒ NoWriteLease.
#  10. third-client-fourth-503: 3 WS client sống ⇒ kết nối thứ 4 **không được accept** và bị từ
#      chối rõ ràng `HTTP/1.1 503 Service Unavailable` + `Connection: close` rồi đóng (không
#      101/Accept/Hello; `KT-852`/`D2-383`); đóng 1 client ⇒ kết nối mới nhận Hello (tái dùng slot).
#  11. heap-under-budget-no-panic: `cap=65536`, `used<60000`, 0 `PANIC`/`alloc fail`.
#  12. image-no-static-web-embedded: ảnh không chứa HTML/JS web tĩnh (`VifastProto`,
#      `Headless UI Gateway`, `<!DOCTYPE html>`).
#
# Đỏ-trước (K7): ảnh build từ commit **trước** `KT-846b` (ví dụ `364ed7a0`) không có listener
# cổng 8080 trong guest ⇒ check 2/3 thiếu marker, driver connect bị đóng ⇒ TAP đỏ. Harness
# chạy được `--image <ảnh cũ> --no-build` để chứng minh vế đỏ.
#
# Dùng:
#   bash test/boot/guest-ws-direct.sh [--image <ảnh>] [--no-build] [--logdir <dir>] [--print-logdir]
#   KT846B_TARGET=<thư-mục-target> (mặc định target-task/kt846b)
#   KT846B_SKIP_BUILD=1
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=../../bin/lib/os-root.sh
. "$HERE/../../bin/lib/os-root.sh"
os_root_init "$HERE"
V2_ROOT="$OS_SRC"
REPO_ROOT="$OS_ROOT"
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin:$PATH"

TARGET="riscv64gc-unknown-none-elf"
KT846B_TARGET="${KT846B_TARGET:-target-task/kt846b}"
case "$KT846B_TARGET" in
    /*) TD="$KT846B_TARGET" ;;
    *) TD="$V2_ROOT/$KT846B_TARGET" ;;
esac
IMG_DIR="$TD/$TARGET/release"
IMAGE=""
FEATURES="product-desktop"
LOGDIR="${KT846B_LOGDIR:-$TD/logs}"
BUILD=1
[ "${KT846B_SKIP_BUILD:-0}" = 1 ] && BUILD=0
GUEST_PORT=8080
CHECKS=0
FAILS=0
FSUTIL="${KT846B_FSUTIL:-$TD/release/vifast-fsutil}"
QEMU=""
SBI=""
PY=""
NODE=""
BOOT_PID=""
DRIVER_PID=""
QG_INIT=0
TMP=""

usage() {
    cat <<'EOF'
Dùng: bash test/boot/guest-ws-direct.sh [--image <ảnh>] [--no-build] [--logdir <thư-mục>]
                                      [--print-logdir] [--help]

  --image <ảnh>   dùng ảnh đã build (mặc định: $TD/<target>/release/vifast-kbin-riscv64)
  --no-build      không dựng ảnh; thiếu ảnh ⇒ từ chối có tên (exit 2)
  --logdir <dir>  nơi lưu log (mặc định $TD/logs)
  --print-logdir  in LOGDIR rồi thoát

Môi trường: KT846B_TARGET (mặc định target-task/kt846b), KT846B_SKIP_BUILD=1.
EOF
}

die() {
    echo "guest-ws-direct.sh: $*" >&2
    exit 2
}
good() {
    CHECKS=$((CHECKS + 1))
    echo "ok $CHECKS - $*"
}
bad() {
    CHECKS=$((CHECKS + 1))
    FAILS=$((FAILS + 1))
    echo "not ok $CHECKS - $*"
}

while [ $# -gt 0 ]; do
    case "$1" in
        --image) IMAGE="${2:-}"; shift 2 ;;
        --no-build) BUILD=0; shift ;;
        --logdir) LOGDIR="${2:-}"; shift 2 ;;
        --print-logdir) echo "$LOGDIR"; exit 0 ;;
        -h | --help) usage; exit 0 ;;
        *) die "tham số lạ: $1" ;;
    esac
done

QEMU="$(command -v qemu-system-riscv64 || true)"
[ -n "$QEMU" ] || die "không có qemu-system-riscv64"
PY="$(command -v python3.12 || command -v python3.11 || command -v python3 || true)"
[ -n "$PY" ] || die "không có python3"
NODE="$(command -v node || true)"
[ -n "$NODE" ] || die "không có node (cần WebSocket toàn cục — node >= 22)"
"$NODE" -e 'process.exit(typeof WebSocket === "function" ? 0 : 1)' 2>/dev/null ||
    die "node $("$NODE" --version 2>/dev/null) không có WebSocket toàn cục (cần >= 22)"

SBI="${OPENSBI:-}"
if [ -z "$SBI" ]; then
    for c in /opt/homebrew/share/qemu/opensbi-riscv64-generic-fw_dynamic.bin \
        /usr/share/qemu/opensbi-riscv64-generic-fw_dynamic.bin \
        /usr/local/share/qemu/opensbi-riscv64-generic-fw_dynamic.bin; do
        [ -f "$c" ] && {
            SBI="$c"
            break
        }
    done
fi
[ -f "${SBI:-/nonexistent}" ] || die "không thấy OpenSBI fw_dynamic (đặt OPENSBI=...)"

# G1 — khoá máy đo (chỉ đọc; runner con của cổng đang giữ khoá phải được uỷ quyền đúng PID).
# shellcheck source=/dev/null
. "$V2_ROOT/tools/measure-lock.sh"
if measure_lock_is_held && ! measure_lock_delegation_ok; then
    echo "# guest-ws-direct.sh: TỪ CHỐI ĐO — máy đo đang giữ khoá (T2/soak của Lead)" >&2
    exit 3
fi

mkdir -p "$LOGDIR" || die "không tạo được LOGDIR=$LOGDIR"
TMP="$(mktemp -d "${TMPDIR:-/tmp}/kt846b-ws.XXXXXX")" || die "không tạo được thư mục tạm"

cleanup() {
    if [ -n "${DRIVER_PID:-}" ] && kill -0 "$DRIVER_PID" 2>/dev/null; then
        kill -KILL "$DRIVER_PID" 2>/dev/null || true
        wait "$DRIVER_PID" 2>/dev/null || true
    fi
    if [ "$QG_INIT" = 1 ]; then
        qg_cleanup 2>/dev/null || true
    fi
    rm -rf "$TMP"
}
trap cleanup EXIT INT TERM

BUILD_SHA="$(git -C "$V2_ROOT" rev-parse HEAD 2>/dev/null || echo unknown)"
BUILD_DIRTY="$(git -C "$V2_ROOT" status --porcelain 2>/dev/null | wc -l | tr -d ' ')"
IDENT="$TD/kt846b-build-identity.txt"

if [ -z "$IMAGE" ]; then
    if [ "$BUILD" = 1 ]; then
        echo "# guest-ws-direct.sh: build $TARGET release features=$FEATURES (TD=$TD commit=$BUILD_SHA dirty=$BUILD_DIRTY)"
        (
            cd "$V2_ROOT" && CARGO_TARGET_DIR="$TD" cargo build --manifest-path kernel/Cargo.toml \
                -p vifast-kbin-riscv64 --bin vifast-kbin-riscv64 --target "$TARGET" --release \
                --features "$FEATURES"
        ) >"$LOGDIR/build.log" 2>&1 || die "build ảnh FAIL (xem $LOGDIR/build.log)"
        printf 'commit=%s\ndirty=%s\ndate_utc=%s\n' "$BUILD_SHA" "$BUILD_DIRTY" "$(date -u '+%Y-%m-%dT%H:%M:%SZ')" >"$IDENT"
    else
        [ -x "$IMG_DIR/vifast-kbin-riscv64" ] ||
            die "không thấy ảnh $IMG_DIR/vifast-kbin-riscv64 (--no-build: không tự build)"
    fi
    IMAGE="$IMG_DIR/vifast-kbin-riscv64"
fi
[ -x "$IMAGE" ] || die "không thấy ảnh $IMAGE"
if [ -f "$IDENT" ]; then
    echo "# guest-ws-direct.sh: ảnh=$IMAGE $(tr '\n' ' ' <"$IDENT")"
else
    echo "# guest-ws-direct.sh: ảnh=$IMAGE identity=unknown (không có $IDENT)"
fi
echo "# guest-ws-direct.sh: image_sha256_16=$(shasum -a 256 "$IMAGE" 2>/dev/null | cut -c1-16)"

if [ ! -x "$FSUTIL" ]; then
    (
        cd "$V2_ROOT" && CARGO_TARGET_DIR="$TD" cargo build --release -p vifast-fsutil
    ) >"$LOGDIR/fsutil-build.log" 2>&1 || die "build vifast-fsutil FAIL (xem $LOGDIR/fsutil-build.log)"
fi
[ -x "$FSUTIL" ] || die "không thấy vifast-fsutil: $FSUTIL"

has() { LC_ALL=C grep -a -q -E "$2" "$1" 2>/dev/null; }
count_re() { LC_ALL=C grep -a -c -E "$2" "$1" 2>/dev/null || true; }

HOSTPORT="$("$PY" -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1]); s.close()')" ||
    die "không lấy được cổng host trống"
case "$HOSTPORT" in '' | *[!0-9]*) die "cổng host không hợp lệ: $HOSTPORT" ;; esac
echo "# guest-ws-direct.sh: hostfwd 127.0.0.1:$HOSTPORT → guest:$GUEST_PORT (không relay)"

BOOT_LOG="$LOGDIR/ws-direct.log"
DRIVER_OUT="$LOGDIR/driver.out"
DRIVER_ERR="$LOGDIR/driver.err"
DISK="$LOGDIR/disk.img"
SOCK="${TMPDIR:-/tmp}/kt846b-ws-$$.sock"
rm -f "$BOOT_LOG" "$DRIVER_OUT" "$DRIVER_ERR" "$DISK" "$SOCK"
: >"$BOOT_LOG"

# Seed đĩa thật: panel Files cần ít nhất 1 ListItem để Remote/Agent Invoke open có đích.
printf 'ViFast desktop\n' >"$TMP/hello.txt"
printf 'real-notes-content' >"$TMP/notes.txt"
dd if=/dev/zero of="$DISK" bs=1024 count=4096 >/dev/null 2>&1 || die "không tạo được đĩa"
"$FSUTIL" mkfs "$DISK" >/dev/null || die "mkfs đĩa FAIL"
"$FSUTIL" put-file "$DISK" /hello.txt "$TMP/hello.txt" >/dev/null || die "put-file hello.txt FAIL"
"$FSUTIL" put-file "$DISK" /notes.txt "$TMP/notes.txt" >/dev/null || die "put-file notes.txt FAIL"

# shellcheck source=/dev/null
. "$HERE/qemu_guard.sh"
QG_DIR="$TMP"
QG_LOG="$LOGDIR/qemu_guard.log"
export QG_DIR QG_LOG
qg_init || die "qemu_guard: không khởi tạo được"
QG_INIT=1
qg_tmp "$SOCK"

echo "TAP version 13"
if ! qg_start "$BOOT_LOG" 400 "$QEMU" -machine virt,aia=none,aclint=on -bios "$SBI" \
    -kernel "$IMAGE" -nographic -cpu rv64 -m 128M -smp 1 -no-reboot \
    -drive "file=$DISK,if=none,id=d0,format=raw" -device virtio-blk-pci,drive=d0 \
    -netdev "user,id=n0,hostfwd=tcp:127.0.0.1:$HOSTPORT-:$GUEST_PORT" \
    -device virtio-net-pci,netdev=n0 \
    -device virtio-gpu-pci -device virtio-rng-pci -device virtio-keyboard-pci -display none \
    -monitor "unix:$SOCK,server=on,wait=off"; then
    die "QEMU không khởi động được (xem $BOOT_LOG; err=${QG_START_ERR:-?})"
fi
BOOT_PID="$QG_LAST_PID"
echo "# guest-ws-direct.sh: QEMU pid=$BOOT_PID pgid=${QG_LAST_PGID:-?}"

wait_re() { # $1 regex, $2 hạn (0,1 s)
    local re="$1" limit="$2" i=0
    while [ "$i" -lt "$limit" ]; do
        has "$BOOT_LOG" "$re" && return 0
        kill -0 "$BOOT_PID" 2>/dev/null || return 1
        sleep 0.1
        i=$((i + 1))
    done
    return 1
}
wait_count_re() { # $1 regex, $2 số dòng, $3 hạn
    local re="$1" want="$2" limit="$3" i=0 got=""
    while [ "$i" -lt "$limit" ]; do
        got="$(count_re "$BOOT_LOG" "$re")"
        case "$got" in '' | *[!0-9]*) got=0 ;; esac
        [ "$got" -ge "$want" ] && return 0
        kill -0 "$BOOT_PID" 2>/dev/null || return 1
        sleep 0.1
        i=$((i + 1))
    done
    return 1
}

if wait_re '^# \[UIGW\] ready heap=[0-9]+/[0-9]+' 1200 && wait_re '^# term: desktop=1' 100; then
    if wait_re '^shell>$' 1200; then
        good "boot-desktop-ready"
    else
        bad "boot-desktop-ready (không thấy 'shell>' sau desktop=1)"
    fi
else
    bad "boot-desktop-ready (thiếu desktop=1/# [UIGW] ready; xem $BOOT_LOG)"
fi

if wait_re '^# product term: ws net ep=[0-9]+ reply=[0-9]+ caps=1$' 100; then
    good "kernel-ws-net-cap"
else
    bad "kernel-ws-net-cap (thiếu '# product term: ws net ep=… reply=… caps=1')"
fi

if wait_re '^# \[UIGW\] ws listen port=8080 ok=1$' 100; then
    good "ws-listener-up"
else
    bad "ws-listener-up (thiếu '# [UIGW] ws listen port=8080 ok=1')"
fi

# --- driver Node (WS client thật, không relay) ----------------------------------------------
DRIVER_TIMEOUT=200
"$NODE" "$HERE/lib/desktop_guest_ws.js" \
    --url-base "ws://127.0.0.1:$HOSTPORT" \
    --monitor "$SOCK" --serial "$BOOT_LOG" \
    --proto "$V2_ROOT/tools/vifast-uigw/web/proto.js" \
    >"$DRIVER_OUT" 2>"$DRIVER_ERR" &
DRIVER_PID=$!
i=0
while [ "$i" -lt $((DRIVER_TIMEOUT * 10)) ]; do
    kill -0 "$DRIVER_PID" 2>/dev/null || break
    kill -0 "$BOOT_PID" 2>/dev/null || break
    sleep 0.1
    i=$((i + 1))
done
if kill -0 "$DRIVER_PID" 2>/dev/null; then
    kill -KILL "$DRIVER_PID" 2>/dev/null || true
    wait "$DRIVER_PID" 2>/dev/null || true
    echo "# guest-ws-direct.sh: driver quá hạn ${DRIVER_TIMEOUT}s — đã dừng PID $DRIVER_PID" >&2
fi
wait "$DRIVER_PID" 2>/dev/null || true
DRIVER_PID=""
grep -a '^#' "$DRIVER_ERR" >&2 2>/dev/null || true

result_of() { # $1 = check id
    LC_ALL=C grep -a -E "^RESULT $1 (ok|fail|skip) " "$DRIVER_OUT" 2>/dev/null | tail -1 || true
}
driver_check() { # $1 id, $2 description
    local line status
    line="$(result_of "$1")"
    status="$(printf '%s' "$line" | awk '{print $3}')"
    if [ "$status" = ok ]; then
        good "$2"
        echo "# check $1: $(printf '%s' "$line" | cut -d' ' -f4- | cut -c1-300)"
    else
        bad "$2"
        if [ -n "$line" ]; then
            echo "# check $1: $line"
        else
            echo "# check $1: driver không in RESULT $1 (xem $DRIVER_OUT/$DRIVER_ERR)"
        fi
    fi
}
driver_check 4 "http-role-gate-403-and-101-accept"
driver_check 5 "two-ws-clients-actor-split"
driver_check 6 "remote-write-forbidden-no-write-lease"
driver_check 7 "agent-lease-and-write-upsert"
driver_check 8 "owner-close-releases-lease"
driver_check 9 "local-native-preempts-lease"
driver_check 10 "third-client-fourth-503"

# --- 11: heap + no PANIC/alloc fail ---------------------------------------------------------
LAST_STATS="$(LC_ALL=C grep -a -oE '# \[UIGW\] stats audit=[0-9]+ seq=[0-9]+ heap=[0-9]+/[0-9]+' "$BOOT_LOG" 2>/dev/null | tail -1 || true)"
HEAP_USED="$(printf '%s' "$LAST_STATS" | sed -nE 's/.*heap=([0-9]+)\/([0-9]+).*/\1/p')"
HEAP_CAP="$(printf '%s' "$LAST_STATS" | sed -nE 's/.*heap=([0-9]+)\/([0-9]+).*/\2/p')"
PANIC="$(count_re "$BOOT_LOG" 'PANIC:|alloc fail|out of memory')"
case "$PANIC" in '' | *[!0-9]*) PANIC=0 ;; esac
if [ -n "$HEAP_USED" ] && [ -n "$HEAP_CAP" ] && [ "$HEAP_CAP" = 65536 ] && [ "$HEAP_USED" -lt 60000 ] && [ "$PANIC" = 0 ]; then
    good "heap-under-budget-no-panic"
    echo "# check 11: $LAST_STATS"
else
    bad "heap-under-budget-no-panic (last='$LAST_STATS' panic=$PANIC)"
fi

# --- 12: ảnh không nhúng web tĩnh -----------------------------------------------------------
WEB_HIT="$(LC_ALL=C grep -a -c -E 'VifastProto|Headless UI Gateway|<!DOCTYPE html>' "$IMAGE" 2>/dev/null || true)"
case "$WEB_HIT" in '' | *[!0-9]*) WEB_HIT=0 ;; esac
if [ "$WEB_HIT" = 0 ]; then
    good "image-no-static-web-embedded"
else
    bad "image-no-static-web-embedded (thấy $WEB_HIT dòng khớp marker web trong ảnh)"
fi

# Dọn QEMU của chính script (qg_cleanup trap EXIT cũng gọi; gọi sớm để log kịp đóng).
if [ "$QG_INIT" = 1 ]; then
    qg_cleanup 2>/dev/null || true
    QG_INIT=0
fi

echo "# guest-ws-direct.sh: log=$BOOT_LOG driver=$DRIVER_OUT"
echo "1..$CHECKS"
if [ "$FAILS" -ne 0 ]; then
    echo "# guest-ws-direct.sh: $FAILS/$CHECKS phép kiểm ĐỎ"
    exit 1
fi
echo "# guest-ws-direct.sh: $CHECKS/$CHECKS phép kiểm xanh"
exit 0
