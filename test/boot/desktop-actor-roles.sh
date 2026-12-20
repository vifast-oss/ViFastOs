#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **`KT-846a` + `KT-865b`** — `desktop-actor-roles.sh`: TAP cho tách vai `Remote(id)`/`Agent(id)`
# trong guest WS-direct qua **token Local** + `Local` console native (ảnh `product-desktop` +
# host WS guest loopback hostfwd; relay hub chỉ giữ serial log, không nhận WS client), 6 checks.
#
# # Phạm vi trung thực
#
# * **Auth transport (check 2)**: guest `/ws` không query. Query legacy (`?role=`, `?token=`),
#   thiếu token, token giả, scheme sai, header trùng/xung đột, subprotocol lạ/path lạ ⇒ 403
#   **trước upgrade** (không `Sec-WebSocket-Accept`); `Authorization: Bearer <Agent token>` và
#   `Sec-WebSocket-Protocol: vifast-ui, vifast-token.<Remote token>` ⇒ 101 + Accept RFC 6455,
#   subprotocol echo `vifast-ui` (key `dGhlIHNhbXBsZSBub25jZQ==` → `s3pPLMBiTxaQ9kYGzzhZRbK+xOo=`).
# * **2 WS client đồng thời (check 3)**: WS A dùng Remote token (subprotocol) ⇒ Hello
#   Remote(3), WS B dùng Agent token (Bearer) ⇒ Hello Agent(2); ClientId khác; Attach ⇒
#   Ack + Snapshot từ guest.
# * **Local console cướp lease (check 4)**: Agent(2) giữ lease; phím vật lý `Tab`/`Down` qua
#   monitor QEMU vào `termsrv` ⇒ `Local` preempt ⇒ `Event::Lease` holder `Local` + marker serial
#   `# [UIGW] lease holder=local`; Agent `RequestWrite` kế tiếp ⇒ `Rejected(NoWriteLease)`.
# * **Serial actor log (check 5)**: marker `# [UIGW] ws hello … actor=agent id=2 …` và
#   `actor=remote id=3 …` (actor từ token, không query) + `ws reject … reason=bad-query/bad-auth`.
# * **Scope từ token (check 6)**: Remote(3) `RequestWrite` ⇒ `Forbidden`; Agent(2)
#   `RequestWrite` khi Local giữ lease ⇒ `NoWriteLease` — actor/scope tách đúng theo token,
#   không còn SKIP.
#
# # Checks
#  1. boot-desktop-ready
#  2. http-auth-gate-403-and-101-accept
#  3. two-ws-clients-remote-agent-concurrent
#  4. local-native-preempts-lease
#  5. serial-ws-hello-actor-and-reject-markers
#  6. actor-scope-from-token-remote-forbidden-agent-nolease
#
# # Dùng
#   bash test/boot/desktop-actor-roles.sh
#   KT846A_SKIP_BUILD=1 KT846A_TARGET=target-task/kt846a bash test/boot/desktop-actor-roles.sh
# Biến môi trường: KT846A_SKIP_BUILD, KT846A_TARGET (mặc định `target-task/kt846a`, tương đối
#   gốc cây hoặc tuyệt đối), KT846A_IMAGE, KT846A_FSUTIL, KT846A_UIGW_BIN, KT846A_LOGDIR,
#   KT846A_DRIVER_TIMEOUT (giây, mặc định 120).
#
# # Ghi chú vận hành
#   * 1 phiên QEMU `product-desktop` + 1 relay hub; cổng TCP cấp động; `trap` chỉ kill **đúng**
#     PID/PGID do script này tạo (QEMU qua `qemu_guard.sh`; cấm `pkill -f qemu-system`); dọn QEMU
#     khi xong; log giữ trong `$LOGDIR` (mặc định `${V2_RUN_TMP:-$TMPDIR}/kt846a-desktop-actor-roles`).
#   * Không sửa harness để xanh, không nới ngưỡng, không `#[ignore]`.
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=../../bin/lib/os-root.sh
. "$HERE/../../bin/lib/os-root.sh"
os_root_init "$HERE"
# shellcheck source=lib/ws_token.sh
. "$HERE/lib/ws_token.sh"
V2_ROOT="$OS_SRC"
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin:$PATH"
TARGET="riscv64gc-unknown-none-elf"
TD="${KT846A_TARGET:-$V2_ROOT/target-task/kt846a}"
case "$TD" in
    /*) ;;
    *) TD="$V2_ROOT/$TD" ;;
esac
export CARGO_TARGET_DIR="$TD"
IMAGE="${KT846A_IMAGE:-$TD/$TARGET/release/vifast-kbin-riscv64}"
FSUTIL="${KT846A_FSUTIL:-$TD/release/vifast-fsutil}"
UIGW_BIN="${KT846A_UIGW_BIN:-$TD/debug/vifast-uigw}"
LOGDIR="${KT846A_LOGDIR:-${V2_RUN_TMP:-${TMPDIR:-/tmp}}/kt846a-desktop-actor-roles}"
DISK="$LOGDIR/disk.img"
SOCK="${TMPDIR:-/tmp}/kt846a-roles-$$.sock"
SERIAL_LOG="$LOGDIR/serial.log"
QEMU_LOG="$LOGDIR/qemu.log"
HUB_OUT="$LOGDIR/hub.out"
HUB_ERR="$LOGDIR/hub.err"
DRIVER_OUT="$LOGDIR/driver.out"
DRIVER_ERR="$LOGDIR/driver.err"
DRIVER_TIMEOUT="${KT846A_DRIVER_TIMEOUT:-120}"
SERIAL_PORT=""
HTTP_PORT=""
HOSTPORT=""
CHECKS=0
FAILS=0
QEMU=""
SBI=""
PYTHON=""
NODE=""
HUB_PID=""
TOKEN_AGENT=""
TOKEN_REMOTE=""
NODE_PID=""
QEMU_PID=""
QEMU_PGID=""
QG_INIT=0
DRIVER_RC=0

die() {
    echo "# desktop-actor-roles.sh: $*" >&2
    exit 1
}

tap() { # <0|1> <mô tả>
    CHECKS=$((CHECKS + 1))
    if [ "$1" = 0 ]; then
        echo "ok $CHECKS - $2"
    else
        echo "not ok $CHECKS - $2"
        FAILS=$((FAILS + 1))
    fi
}

tap_skip() { # <mô tả> <lý do>
    CHECKS=$((CHECKS + 1))
    echo "ok $CHECKS - $1 # SKIP $2"
}

check_desc() {
    case "$1" in
        1) echo "boot-desktop-ready" ;;
        2) echo "http-auth-gate-403-and-101-accept" ;;
        3) echo "two-ws-clients-remote-agent-concurrent" ;;
        4) echo "local-native-preempts-lease" ;;
        5) echo "serial-ws-hello-actor-and-reject-markers" ;;
        6) echo "actor-scope-from-token-remote-forbidden-agent-nolease" ;;
        *) echo "check-$1" ;;
    esac
}

find_tools() {
    QEMU="$(command -v qemu-system-riscv64 || true)"
    [ -n "$QEMU" ] || die "không có qemu-system-riscv64"
    PYTHON="$(command -v python3 || true)"
    [ -n "$PYTHON" ] || die "không có python3"
    NODE="$(command -v node || true)"
    [ -n "$NODE" ] || die "không có node (cần WebSocket toàn cục — node >= 22)"
    "$NODE" -e 'process.exit(typeof WebSocket === "function" ? 0 : 1)' 2>/dev/null ||
        die "node $("$NODE" --version 2>/dev/null) không có WebSocket toàn cục (cần >= 22)"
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
    if [ "${KT846A_SKIP_BUILD:-0}" = 1 ] && [ -f "$IMAGE" ]; then
        return 0
    fi
    (cd "$V2_ROOT/kernel" &&
        CARGO_TARGET_DIR="$TD" cargo build -p vifast-kbin-riscv64 --target "$TARGET" --release \
            --features product-desktop) >"$LOGDIR/image-build.log" 2>&1 ||
        die "build ảnh product-desktop FAIL (xem $LOGDIR/image-build.log)"
    [ -f "$IMAGE" ] || die "không thấy ảnh sau build: $IMAGE"
}

build_fsutil() {
    if [ "${KT846A_SKIP_BUILD:-0}" = 1 ] && [ -x "$FSUTIL" ]; then
        return 0
    fi
    (cd "$V2_ROOT" && CARGO_TARGET_DIR="$TD" cargo build --release -p vifast-fsutil) \
        >"$LOGDIR/fsutil-build.log" 2>&1 ||
        die "build vifast-fsutil FAIL (xem $LOGDIR/fsutil-build.log)"
    [ -x "$FSUTIL" ] || die "không thấy vifast-fsutil sau build: $FSUTIL"
}

build_uigw() {
    if [ "${KT846A_SKIP_BUILD:-0}" = 1 ] && [ -x "$UIGW_BIN" ]; then
        return 0
    fi
    (cd "$V2_ROOT" && CARGO_TARGET_DIR="$TD" cargo build -p vifast-uigw) \
        >"$LOGDIR/uigw-build.log" 2>&1 ||
        die "build vifast-uigw FAIL (xem $LOGDIR/uigw-build.log)"
    [ -x "$UIGW_BIN" ] || die "không thấy vifast-uigw sau build: $UIGW_BIN"
}

seed_disk() { # <disk> — đĩa blk/FS thật để panel Files có mục (Tab ⇒ select_file_node ⇒ Local lease)
    local disk="$1"
    printf 'ViFast desktop\n' >"$LOGDIR/hello.txt"
    printf 'real-notes-content' >"$LOGDIR/notes.txt"
    printf 'real-alpha-content' >"$LOGDIR/z-alpha.txt"
    rm -f "$disk"
    dd if=/dev/zero of="$disk" bs=1024 count=4096 >/dev/null 2>&1 || return 1
    "$FSUTIL" mkfs "$disk" >/dev/null || return 1
    "$FSUTIL" put-file "$disk" /hello.txt "$LOGDIR/hello.txt" >/dev/null || return 1
    "$FSUTIL" put-file "$disk" /notes.txt "$LOGDIR/notes.txt" >/dev/null || return 1
    "$FSUTIL" put-file "$disk" /z-alpha.txt "$LOGDIR/z-alpha.txt" >/dev/null || return 1
    [ "$("$FSUTIL" get "$disk" /hello.txt 2>/dev/null)" = "ViFast desktop" ] || return 1
    [ "$("$FSUTIL" get "$disk" /notes.txt 2>/dev/null)" = "real-notes-content" ] || return 1
    [ "$("$FSUTIL" get "$disk" /z-alpha.txt 2>/dev/null)" = "real-alpha-content" ] || return 1
}

pick_port() {
    "$PYTHON" - <<'PY'
import socket
s = socket.socket()
s.bind(('127.0.0.1', 0))
print(s.getsockname()[1])
s.close()
PY
}

# Cờ log serial của relay: bản mới có `--serial-log` (chỉ dòng `# …` ngoài COBS); bản cũ chỉ `--log`.
hub_log_flag() {
    if LC_ALL=C grep -aq -- '--serial-log' "$UIGW_BIN" 2>/dev/null; then
        printf '%s' --serial-log
    else
        printf '%s' --log
    fi
}

wait_serial_re() { # <regex ERE> <timeout_s>
    local pat="$1" secs="$2" i=0 n=$(( $2 * 10 ))
    while [ "$i" -lt "$n" ]; do
        if [ -f "$SERIAL_LOG" ] && LC_ALL=C grep -aqE -- "$pat" "$SERIAL_LOG" 2>/dev/null; then
            return 0
        fi
        if [ -n "${QEMU_PID:-}" ] && ! kill -0 "$QEMU_PID" 2>/dev/null; then
            return 1
        fi
        sleep 0.1
        i=$((i + 1))
    done
    return 1
}

cleanup() {
    local rc=$?
    trap - EXIT INT TERM
    if [ -n "${NODE_PID:-}" ] && kill -0 "$NODE_PID" 2>/dev/null; then
        kill -KILL "$NODE_PID" 2>/dev/null
    fi
    if [ -n "${NODE_PID:-}" ]; then
        wait "$NODE_PID" 2>/dev/null
    fi
    if [ -n "${HUB_PID:-}" ] && kill -0 "$HUB_PID" 2>/dev/null; then
        kill -TERM "$HUB_PID" 2>/dev/null
    fi
    if [ -n "${HUB_PID:-}" ]; then
        wait "$HUB_PID" 2>/dev/null
    fi
    if [ "$QG_INIT" = 1 ] && [ -n "${QEMU_PGID:-}" ]; then
        qg_kill_group "$QEMU_PGID"
    fi
    if [ -n "${QEMU_PID:-}" ]; then
        wait "$QEMU_PID" 2>/dev/null
    fi
    if [ "$QG_INIT" = 1 ]; then
        qg_cleanup 2>/dev/null || true
    fi
    exit "$rc"
}

wait_hub() {
    local i=0
    while [ "$i" -lt 100 ]; do
        if ! kill -0 "$HUB_PID" 2>/dev/null; then
            return 1
        fi
        if [ -f "$HUB_OUT" ] && LC_ALL=C grep -aq 'desktop-relay: http://' "$HUB_OUT" 2>/dev/null; then
            return 0
        fi
        sleep 0.1
        i=$((i + 1))
    done
    return 1
}

# Khởi động relay + **chờ readiness** (`desktop-relay: http://` trong HUB_OUT); hub thoát vì
# `Connection refused` (QEMU `-serial ...,server=on,wait=on` chưa kịp listen — dưới tải nhiều
# làn QEMU có thể chậm) ⇒ chạy lại **chính tiến trình hub**, tối đa ~15 s. Không probe-connect:
# QEMU `server=on,wait=on` chỉ nhận 1 client. Mỗi lần chỉ một hub (hub cũ thoát/kill+wait xong
# mới spawn lần kế). Bản cũ chỉ `sleep 0.05` rồi coi "còn sống" là xong ⇒ hub kịp chết ngay sau
# đó ⇒ `wait_hub` đỏ giả (T2 KT-849: `serial tcp:127.0.0.1:61338: Connection refused`).
start_hub() { # <log_flag>
    local log_flag="$1" tries=0 waited=0 i
    while [ "$waited" -lt 150 ]; do
        tries=$((tries + 1))
        "$UIGW_BIN" hub --desktop-relay --serial "tcp:127.0.0.1:${SERIAL_PORT}" \
            --bind "127.0.0.1:${HTTP_PORT}" "$log_flag" "$SERIAL_LOG" \
            >>"$HUB_OUT" 2>>"$HUB_ERR" &
        HUB_PID=$!
        i=0
        while [ "$waited" -lt 150 ] && [ "$i" -lt 50 ]; do
            if [ -f "$HUB_OUT" ] && LC_ALL=C grep -aq 'desktop-relay: http://' "$HUB_OUT" 2>/dev/null; then
                echo "# desktop-actor-roles.sh: relay hub sẵn sàng sau $tries lần thử (retry=$((tries - 1)))"
                return 0
            fi
            if ! kill -0 "$HUB_PID" 2>/dev/null; then
                break
            fi
            sleep 0.1
            waited=$((waited + 1))
            i=$((i + 1))
        done
        if kill -0 "$HUB_PID" 2>/dev/null; then
            kill -TERM "$HUB_PID" 2>/dev/null
        fi
        wait "$HUB_PID" 2>/dev/null
        HUB_PID=""
        if [ "$waited" -lt 150 ]; then
            echo "# desktop-actor-roles.sh: relay hub lần $tries chưa lên (xem $HUB_ERR) — thử lại"
        fi
        sleep 0.1
    done
    return 1
}

boot() {
    mkdir -p "$LOGDIR" || die "không tạo được $LOGDIR"
    rm -f "$SOCK" "$SERIAL_LOG" "$QEMU_LOG" "$HUB_OUT" "$HUB_ERR" "$DRIVER_OUT" "$DRIVER_ERR" "$DISK"
    seed_disk "$DISK" || die "seed đĩa bằng vifast-fsutil FAIL"
    SERIAL_PORT="$(pick_port)" || die "không cấp được cổng serial"
    HTTP_PORT="$(pick_port)" || die "không cấp được cổng HTTP"
    HOSTPORT="$(pick_port)" || die "không cấp được cổng hostfwd guest WS"
    # shellcheck source=/dev/null
    . "$HERE/qemu_guard.sh"
    qg_init || die "qemu_guard: không khởi tạo được"
    QG_INIT=1
    trap cleanup EXIT INT TERM
    qg_tmp "$SOCK"
    qg_start "$QEMU_LOG" 200 "$QEMU" -machine virt,aia=none,aclint=on -bios "$SBI" \
        -kernel "$IMAGE" -cpu rv64 -m 128M -smp 1 -no-reboot \
        -drive "file=$DISK,if=none,id=d0,format=raw" \
        -device virtio-blk-pci,drive=d0 \
        -netdev "user,id=n0,hostfwd=tcp:127.0.0.1:${HOSTPORT}-:8080" \
        -device virtio-net-pci,netdev=n0 \
        -device virtio-gpu-pci -device virtio-rng-pci -device virtio-keyboard-pci -display none \
        -serial "tcp:127.0.0.1:${SERIAL_PORT},server=on,wait=on" \
        -monitor "unix:$SOCK,server=on,wait=off" ||
        die "QEMU không khởi động được (xem $QEMU_LOG)"
    QEMU_PID="$QG_LAST_PID"
    QEMU_PGID="$QG_LAST_PGID"
    local log_flag
    log_flag="$(hub_log_flag)"
    start_hub "$log_flag" || die "relay hub không nối được serial tcp:127.0.0.1:$SERIAL_PORT (xem $HUB_ERR)"
    wait_hub || die "relay hub không lên (xem $HUB_ERR / $HUB_OUT)"
    echo "# desktop-actor-roles.sh: serial tcp:127.0.0.1:$SERIAL_PORT; relay-log http://127.0.0.1:$HTTP_PORT/; guest-ws ws://127.0.0.1:$HOSTPORT/ws (token); log $LOGDIR"
    echo "# desktop-actor-roles.sh: relay flag $log_flag; ảnh $IMAGE; uigw $UIGW_BIN"
}

run_driver() {
    "$NODE" "$HERE/lib/desktop_actor_roles.js" \
        --url "ws://127.0.0.1:${HOSTPORT}/ws" \
        --bind "127.0.0.1:${HOSTPORT}" \
        --serial "$SERIAL_LOG" \
        --monitor "$SOCK" \
        --token-agent "$TOKEN_AGENT" \
        --token-remote "$TOKEN_REMOTE" \
        --proto "$V2_ROOT/tools/vifast-uigw/web/proto.js" \
        --qemu-pid "$QEMU_PID" >"$DRIVER_OUT" 2>"$DRIVER_ERR" &
    NODE_PID=$!
    local waited=0 max=$((DRIVER_TIMEOUT * 10))
    while kill -0 "$NODE_PID" 2>/dev/null && [ "$waited" -lt "$max" ]; do
        sleep 0.1
        waited=$((waited + 1))
    done
    if kill -0 "$NODE_PID" 2>/dev/null; then
        kill -KILL "$NODE_PID" 2>/dev/null
        wait "$NODE_PID" 2>/dev/null
        DRIVER_RC=124
    else
        wait "$NODE_PID" 2>/dev/null
        DRIVER_RC=$?
    fi
    NODE_PID=""
    if [ -f "$DRIVER_OUT" ]; then
        sed 's/^/# driver: /' "$DRIVER_OUT"
    fi
    if [ -s "$DRIVER_ERR" ]; then
        sed 's/^/# driver-err: /' "$DRIVER_ERR"
    fi
}

result_field() { # <id> <status|detail>
    awk -v id="$1" -v which="$2" '
        $1 == "RESULT" && $2 == id { found = $0 }
        END {
            if (found == "") { exit 0 }
            if (which == "status") { split(found, parts, " "); print parts[3] } else { sub(/^RESULT [0-9]+ [a-z]+ /, "", found); print found }
        }' "$DRIVER_OUT" 2>/dev/null
}

emit_driver_check() { # <id> <desc>
    local id="$1" desc="$2" status detail
    status="$(result_field "$id" status)"
    detail="$(result_field "$id" detail)"
    if [ -z "$status" ]; then
        tap 1 "$desc (driver không in RESULT $id; rc=$DRIVER_RC)"
        echo "# check $id: thiếu kết quả từ driver (xem $DRIVER_OUT / $DRIVER_ERR)"
        return
    fi
    case "$status" in
        ok)
            tap 0 "$desc"
            echo "# check $id: $detail"
            ;;
        skip)
            tap_skip "$desc" "$detail"
            echo "# check $id: SKIP — $detail"
            ;;
        *)
            tap 1 "$desc"
            echo "# check $id: $detail"
            ;;
    esac
}

main() {
    find_tools
    mkdir -p "$LOGDIR" || die "không tạo được $LOGDIR"
    build_image
    build_fsutil
    build_uigw
    echo "TAP version 13"

    boot

    # ---- check 1: boot desktop sẵn sàng ------------------------------------------------
    local boot_desktop=0 ready_ok=0 ready_line=""
    if wait_serial_re '# product term: desktop gpu=open input=open' 90; then
        if wait_serial_re '# term: desktop=1' 30; then
            boot_desktop=1
        fi
    fi
    if [ "$boot_desktop" = 1 ]; then
        if wait_serial_re '# \[UIGW\] ready heap=[0-9]+/[0-9]+' 20; then
            ready_ok=1
            ready_line="$(LC_ALL=C grep -aoE '# \[UIGW\] ready heap=[0-9]+/[0-9]+' "$SERIAL_LOG" | head -1)"
        fi
    fi
    if [ "$boot_desktop" = 1 ] && [ "$ready_ok" = 1 ]; then
        tap 0 "$(check_desc 1)"
        echo "# check 1: # product term: desktop gpu=open input=open; # term: desktop=1; $ready_line"
    else
        tap 1 "$(check_desc 1)"
        echo "# check 1: boot_desktop=$boot_desktop ready_ok=$ready_ok (serial=$SERIAL_LOG qemu=$QEMU_LOG)"
        local i
        for i in 2 3 4 5 6; do
            tap 1 "$(check_desc "$i") (boot desktop thất bại)"
        done
        exit 1
    fi

    # ---- checks 2..6: auth gate, 2 WS client (token), Local preempt, serial actor, scope ----
    TOKEN_AGENT="$(ws_mint_token "$SOCK" "$SERIAL_LOG" agent 8000)" ||
        die "không mint được token Agent qua Local pairing (Alt+P; xem $SERIAL_LOG)"
    TOKEN_REMOTE="$(ws_mint_token "$SOCK" "$SERIAL_LOG" remote 8000)" ||
        die "không mint được token Remote qua Local pairing (Alt+O; xem $SERIAL_LOG)"
    echo "# desktop-actor-roles.sh: token Agent(2)+Remote(3) mint qua Local (độ dài ${#TOKEN_AGENT}/${#TOKEN_REMOTE} B; không in token)"
    run_driver
    emit_driver_check 2 "$(check_desc 2)"
    emit_driver_check 3 "$(check_desc 3)"
    emit_driver_check 4 "$(check_desc 4)"

    local log_ok=0
    if LC_ALL=C grep -aqE '# \[UIGW\] ws hello slot=[0-9]+ actor=agent id=2 client=[0-9]+' "$SERIAL_LOG" 2>/dev/null &&
        LC_ALL=C grep -aqE '# \[UIGW\] ws hello slot=[0-9]+ actor=remote id=3 client=[0-9]+' "$SERIAL_LOG" 2>/dev/null &&
        LC_ALL=C grep -aqE '# \[UIGW\] ws reject slot=[0-9]+ reason=bad-query' "$SERIAL_LOG" 2>/dev/null &&
        LC_ALL=C grep -aqE '# \[UIGW\] ws reject slot=[0-9]+ reason=bad-auth' "$SERIAL_LOG" 2>/dev/null; then
        log_ok=1
    fi
    if [ "$log_ok" = 1 ]; then
        tap 0 "$(check_desc 5)"
        echo "# check 5: serial có ws hello actor=agent id=2 / actor=remote id=3 và ws reject reason=bad-query/bad-auth (actor từ token)"
    else
        tap 1 "$(check_desc 5)"
        echo "# check 5: serial thiếu ws hello actor=agent id=2 / actor=remote id=3 hoặc reject bad-query/bad-auth (xem $SERIAL_LOG)"
    fi
    emit_driver_check 6 "$(check_desc 6)"

    echo "# desktop-actor-roles.sh: checks=$CHECKS fails=$FAILS driver_rc=$DRIVER_RC log=$LOGDIR"
    if [ "$FAILS" -ne 0 ]; then
        exit 1
    fi
    exit 0
}

main "$@"
