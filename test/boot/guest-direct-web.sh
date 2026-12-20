#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **KT-859** (`ADR-877-04`) — e2e đường sản phẩm **Web guest-direct**:
# QEMU `product-desktop` + host tĩnh `vifast-uigw static` (chỉ `/`, `/app.js`, `/proto.js`,
# `/config.js`; KHÔNG `/ws`, không state/relay/serial) + trình duyệt/Node nối thẳng WS guest qua
# hostfwd `127.0.0.1:<port>` → guest:8080. Ảnh `product-desktop`; 1 listener + ≤3 WS client.
#
# # Phép kiểm (TAP)
#   1. static-config-guest-direct: host tĩnh trả `/` + `/app.js` + `/config.js`
#      (`window.VIFAST_ENDPOINT`, mode=guest-direct, ws loopback); `/ws`, `/audit`, `/health` ⇒ 404
#      (không nâng cấp WS, không state/relay).
#   2. two-tabs-same-tree-same-seq: 2 tab Web nối guest-direct bằng URL từ `/config.js`; Hello
#      Agent(2) khác ClientId; cùng Snapshot/seq/cây; tab A giữ lease ⇒ Lease broadcast tới 2 tab;
#      Upsert broadcast tới 2 tab, Ack chỉ tới chủ.
#   3. static-host-off-ws-direct-still-alive: tắt host tĩnh sau khi tải trang ⇒ phiên WS A/B vẫn
#      sống, action `Invoke open` vẫn tới guest/ghi cây (host không nằm trên luồng dữ liệu).
#   4. reconnect-delta-no-lease-drift: đóng tab B, tab A sinh Upsert, tab B nối lại
#      `Attach{last_seq}` nhận delta (không Snapshot), cùng cây/seq; lease tab A giữ nguyên.
#   5. confirm-local-only: Agent `delete` ⇒ NeedsConfirmation; Agent `Confirm` ⇒ Forbidden; không
#      Remove, tệp còn, không ConfirmRequest tới Web.
#   6. legacy-query-and-no-token-403: query (`/ws?role=local`, `/ws?role=agent&id=2` kể cả
#      có token, `/ws?token=`), thiếu token, scheme sai ⇒ 403 trước upgrade (không Accept);
#      token Agent do Local cấp (Alt+P) đi qua `Sec-WebSocket-Protocol` (không query).
#   7. launcher-product-scan: `tools/uigw-desktop.sh` không chứa `hub`, `--desktop-relay`,
#      `--serial`, `LiveGuestWorkspace` (chuẩn bị KT-881).
#   8. image-no-static-web-embedded: ảnh không nhúng HTML/JS web tĩnh (giữ như guest-ws-direct).
#
# Không chạy qua `vifast-uigw hub`/relay/serial ở đường chính; driver Node
# `test/boot/lib/desktop_guest_web.js` chỉ dùng HTTP host tĩnh + WebSocket thẳng guest.
#
# Dùng:
#   bash test/boot/guest-direct-web.sh [--image <ảnh>] [--no-build] [--logdir <dir>] [--print-logdir]
#   KT859_TARGET=<thư-mục-target> (mặc định target-task/kt859), KT859_SKIP_BUILD=1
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
KT859_TARGET="${KT859_TARGET:-target-task/kt859}"
case "$KT859_TARGET" in
    /*) TD="$KT859_TARGET" ;;
    *) TD="$V2_ROOT/$KT859_TARGET" ;;
esac
IMG_DIR="$TD/$TARGET/release"
IMAGE="${KT859_IMAGE:-}"
FEATURES="product-desktop"
LOGDIR="${KT859_LOGDIR:-$TD/logs}"
BUILD=1
[ "${KT859_SKIP_BUILD:-0}" = 1 ] && BUILD=0
GUEST_PORT=8080
CHECKS=0
FAILS=0
FSUTIL="${KT859_FSUTIL:-$TD/release/vifast-fsutil}"
UIGW_BIN="${KT859_UIGW_BIN:-$TD/debug/vifast-uigw}"
QEMU=""
SBI=""
PY=""
NODE=""
DRIVER_PID=""
STATIC_PID=""
QG_INIT=0
TMP=""

usage() {
    cat <<'EOF'
Dùng: bash test/boot/guest-direct-web.sh [--image <ảnh>] [--no-build] [--logdir <thư-mục>]
                                        [--print-logdir] [--help]

  --image <ảnh>   dùng ảnh đã build (mặc định: $TD/<target>/release/vifast-kbin-riscv64)
  --no-build      không dựng ảnh/uigw/fsutil; thiếu ⇒ từ chối có tên (exit 2)
  --logdir <dir>  nơi lưu log (mặc định $TD/logs)
  --print-logdir  in LOGDIR rồi thoát

Môi trường: KT859_TARGET (mặc định target-task/kt859), KT859_SKIP_BUILD=1,
            KT859_IMAGE, KT859_UIGW_BIN, KT859_FSUTIL.
EOF
}

die() {
    echo "guest-direct-web.sh: $*" >&2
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
    echo "# guest-direct-web.sh: TỪ CHỐI ĐO — máy đo đang giữ khoá (T2/soak của Lead)" >&2
    exit 3
fi

mkdir -p "$LOGDIR" || die "không tạo được LOGDIR=$LOGDIR"
TMP="$(mktemp -d "${TMPDIR:-/tmp}/kt859-web.XXXXXX")" || die "không tạo được thư mục tạm"

cleanup() {
    if [ -n "${DRIVER_PID:-}" ] && kill -0 "$DRIVER_PID" 2>/dev/null; then
        kill -KILL "$DRIVER_PID" 2>/dev/null || true
        wait "$DRIVER_PID" 2>/dev/null || true
    fi
    if [ -n "${STATIC_PID:-}" ] && kill -0 "$STATIC_PID" 2>/dev/null; then
        kill "$STATIC_PID" 2>/dev/null || true
        wait "$STATIC_PID" 2>/dev/null || true
    fi
    if [ "$QG_INIT" = 1 ]; then
        qg_cleanup 2>/dev/null || true
    fi
    rm -rf "$TMP"
}
trap cleanup EXIT INT TERM

BUILD_SHA="$(git -C "$V2_ROOT" rev-parse HEAD 2>/dev/null || echo unknown)"
BUILD_DIRTY="$(git -C "$V2_ROOT" status --porcelain 2>/dev/null | wc -l | tr -d ' ')"
IDENT="$TD/kt859-build-identity.txt"

if [ -z "$IMAGE" ]; then
    if [ "$BUILD" = 1 ]; then
        echo "# guest-direct-web.sh: build $TARGET release features=$FEATURES (TD=$TD commit=$BUILD_SHA dirty=$BUILD_DIRTY)"
        (
            cd "$V2_ROOT" && CARGO_TARGET_DIR="$TD" cargo build --manifest-path kernel/Cargo.toml \
                -p vifast-kbin-riscv64 --bin vifast-kbin-riscv64 --target "$TARGET" --release \
                --features "$FEATURES"
        ) >"$LOGDIR/build.log" 2>&1 || die "build ảnh FAIL (xem $LOGDIR/build.log)"
        (
            cd "$V2_ROOT" && CARGO_TARGET_DIR="$TD" cargo build --release -p vifast-fsutil
        ) >>"$LOGDIR/build.log" 2>&1 || die "build vifast-fsutil FAIL (xem $LOGDIR/build.log)"
        (
            cd "$V2_ROOT" && CARGO_TARGET_DIR="$TD" cargo build -p vifast-uigw
        ) >>"$LOGDIR/build.log" 2>&1 || die "build vifast-uigw FAIL (xem $LOGDIR/build.log)"
        printf 'commit=%s\ndirty=%s\ndate_utc=%s\n' "$BUILD_SHA" "$BUILD_DIRTY" "$(date -u '+%Y-%m-%dT%H:%M:%SZ')" >"$IDENT"
    else
        [ -x "$IMG_DIR/vifast-kbin-riscv64" ] ||
            die "không thấy ảnh $IMG_DIR/vifast-kbin-riscv64 (--no-build: không tự build)"
        [ -x "$FSUTIL" ] || die "không thấy vifast-fsutil: $FSUTIL"
        [ -x "$UIGW_BIN" ] || die "không thấy vifast-uigw: $UIGW_BIN"
    fi
    IMAGE="$IMG_DIR/vifast-kbin-riscv64"
fi
[ -x "$IMAGE" ] || die "không thấy ảnh $IMAGE"
[ -x "$FSUTIL" ] || die "không thấy vifast-fsutil: $FSUTIL"
[ -x "$UIGW_BIN" ] || die "không thấy vifast-uigw: $UIGW_BIN"
if [ -f "$IDENT" ]; then
    echo "# guest-direct-web.sh: ảnh=$IMAGE $(tr '\n' ' ' <"$IDENT")"
else
    echo "# guest-direct-web.sh: ảnh=$IMAGE identity=unknown (không có $IDENT)"
fi
echo "# guest-direct-web.sh: image_sha256_16=$(shasum -a 256 "$IMAGE" 2>/dev/null | cut -c1-16) uigw=$UIGW_BIN"

has() { LC_ALL=C grep -a -q -E "$2" "$1" 2>/dev/null; }

pick_port() {
    "$PY" -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1]); s.close()'
}
HOSTPORT="$(pick_port)" || die "không lấy được cổng hostfwd trống"
WEBPORT="$(pick_port)" || die "không lấy được cổng host tĩnh trống"
case "$HOSTPORT" in '' | *[!0-9]*) die "cổng hostfwd không hợp lệ: $HOSTPORT" ;; esac
case "$WEBPORT" in '' | *[!0-9]*) die "cổng host tĩnh không hợp lệ: $WEBPORT" ;; esac
echo "# guest-direct-web.sh: hostfwd 127.0.0.1:$HOSTPORT → guest:$GUEST_PORT; host tĩnh http://127.0.0.1:$WEBPORT/ (không relay)"

BOOT_LOG="$LOGDIR/ws-direct-web.log"
STATIC_LOG="$LOGDIR/static.log"
DRIVER_OUT="$LOGDIR/driver.out"
DRIVER_ERR="$LOGDIR/driver.err"
DISK="$LOGDIR/disk.img"
SOCK="${TMPDIR:-/tmp}/kt859-web-$$.sock"
rm -f "$BOOT_LOG" "$STATIC_LOG" "$DRIVER_OUT" "$DRIVER_ERR" "$DISK" "$SOCK"
: >"$BOOT_LOG"
: >"$STATIC_LOG"

# Seed đĩa thật: panel Files cần hello.txt/notes.txt để open/delete trên node thật.
printf 'ViFast desktop\n' >"$TMP/hello.txt"
printf 'real-notes-content' >"$TMP/notes.txt"
dd if=/dev/zero of="$DISK" bs=1024 count=4096 >/dev/null 2>&1 || die "không tạo được đĩa"
"$FSUTIL" mkfs "$DISK" >/dev/null || die "mkfs đĩa FAIL"
"$FSUTIL" put-file "$DISK" /hello.txt "$TMP/hello.txt" >/dev/null || die "put-file hello.txt FAIL"
"$FSUTIL" put-file "$DISK" /notes.txt "$TMP/notes.txt" >/dev/null || die "put-file notes.txt FAIL"

# Host tĩnh trước (chỉ file tĩnh + config; không /ws, không state/relay/serial).
"$UIGW_BIN" static --bind "127.0.0.1:$WEBPORT" \
    --ws-url "ws://127.0.0.1:$HOSTPORT/ws" >>"$STATIC_LOG" 2>&1 &
STATIC_PID=$!
i=0
while [ "$i" -lt 100 ]; do
    if ! kill -0 "$STATIC_PID" 2>/dev/null; then
        die "host tĩnh thoát khi khởi động (xem $STATIC_LOG)"
    fi
    has "$STATIC_LOG" 'static: http://' && break
    sleep 0.1
    i=$((i + 1))
done
[ "$i" -lt 100 ] || die "host tĩnh không lên (xem $STATIC_LOG)"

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
echo "# guest-direct-web.sh: QEMU pid=$BOOT_PID pgid=${QG_LAST_PGID:-?}"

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

boot_ok=0
if wait_re '^# \[UIGW\] ready heap=[0-9]+/[0-9]+' 1200 && wait_re '^# term: desktop=1' 100 &&
    wait_re '^# \[UIGW\] ws listen port=8080 ok=1' 100 && wait_re '^shell>$' 1200; then
    boot_ok=1
fi
if [ "$boot_ok" = 1 ]; then
    echo "# guest-direct-web.sh: boot desktop + ws:8080 + shell> OK"
else
    echo "# guest-direct-web.sh: boot chưa đủ marker (xem $BOOT_LOG)"
fi

# --- driver Node: host tĩnh + 2 tab WS guest-direct (token) + reconnect + Confirm + legacy 403 -
DRIVER_TIMEOUT=150
TOKEN="$(ws_mint_token "$SOCK" "$BOOT_LOG" agent 8000)" ||
    die "không mint được token Agent qua Local pairing (Alt+P; xem $BOOT_LOG)"
echo "# guest-direct-web.sh: token Agent(2) mint qua Local (độ dài ${#TOKEN} B; không in token)"
"$NODE" "$HERE/lib/desktop_guest_web.js" \
    --static-url "http://127.0.0.1:$WEBPORT" \
    --static-pid "$STATIC_PID" \
    --token "$TOKEN" \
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
    echo "# guest-direct-web.sh: driver quá hạn ${DRIVER_TIMEOUT}s — đã dừng PID $DRIVER_PID" >&2
fi
wait "$DRIVER_PID" 2>/dev/null || true
DRIVER_PID=""
grep -a '^#' "$DRIVER_ERR" >&2 2>/dev/null || true

result_of() { # $1 = check id
    LC_ALL=C grep -a -E "^RESULT $1 (ok|fail) " "$DRIVER_OUT" 2>/dev/null | tail -1 || true
}
driver_check() { # $1 id, $2 description
    local line status
    line="$(result_of "$1")"
    status="$(printf '%s' "$line" | awk '{print $3}')"
    if [ "$status" = ok ]; then
        good "$2"
        echo "# check $1: $(printf '%s' "$line" | cut -d' ' -f4- | cut -c1-320)"
    else
        bad "$2"
        if [ -n "$line" ]; then
            echo "# check $1: $line"
        else
            echo "# check $1: driver không in RESULT $1 (xem $DRIVER_OUT/$DRIVER_ERR)"
        fi
    fi
}
driver_check 1 "static-config-guest-direct"
driver_check 2 "two-tabs-same-tree-same-seq"
driver_check 3 "static-host-off-ws-direct-still-alive"
driver_check 4 "reconnect-delta-no-lease-drift"
driver_check 5 "confirm-local-only"
driver_check 6 "legacy-query-and-no-token-403"

# --- 7: launcher sản phẩm không chứa đường dev/relay ------------------------------------------
FORBID="$(LC_ALL=C grep -a -n -E -- 'hub|--desktop-relay|--serial|LiveGuestWorkspace' "$V2_ROOT/tools/uigw-desktop.sh" 2>/dev/null || true)"
if [ -z "$FORBID" ]; then
    good "launcher-product-scan"
else
    bad "launcher-product-scan (tools/uigw-desktop.sh còn: $FORBID)"
fi

# --- 8: ảnh không nhúng web tĩnh ---------------------------------------------------------------
WEB_HIT="$(LC_ALL=C grep -a -c -E 'VifastProto|Headless UI Gateway|<!DOCTYPE html>' "$IMAGE" 2>/dev/null || true)"
case "$WEB_HIT" in '' | *[!0-9]*) WEB_HIT=0 ;; esac
if [ "$WEB_HIT" = 0 ]; then
    good "image-no-static-web-embedded"
else
    bad "image-no-static-web-embedded (thấy $WEB_HIT dòng khớp marker web trong ảnh)"
fi

if [ "$QG_INIT" = 1 ]; then
    qg_cleanup 2>/dev/null || true
    QG_INIT=0
fi

echo "# guest-direct-web.sh: log=$BOOT_LOG static=$STATIC_LOG driver=$DRIVER_OUT"
echo "1..$CHECKS"
if [ "$FAILS" -ne 0 ]; then
    echo "# guest-direct-web.sh: $FAILS/$CHECKS phép kiểm ĐỎ"
    exit 1
fi
echo "# guest-direct-web.sh: $CHECKS/$CHECKS phép kiểm xanh"
exit 0
