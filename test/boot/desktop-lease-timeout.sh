#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **KT-845** (`DM-05`) — `desktop-lease-timeout.sh`: heartbeat & tự nhả writer lease khi mất
# mạng/ngắt đột ngột trên ảnh `product-desktop` (5 TAP).
#
# Kịch bản (relay `vifast-uigw hub --desktop-relay` + 2 WebSocket client thật):
#   A (`Remote`/`Agent` qua WS) xin `RequestWrite` giữ lease; A **ngừng gửi mọi envelope**
#   nhưng **không đóng WS**; B vẫn gửi `Heartbeat` mỗi giây. TTL guest là 15 s
#   (`Gateway::new(..., lease_ttl=150)`, tick 10 Hz):
#     * 1 boot-desktop-ready      `# product term: desktop gpu=open input=open` + `# term: desktop=1`
#                                 + `# [UIGW] ready heap=<used>/<cap>`
#     * 2 b-heartbeat-acked       B gửi ≥ 10 Heartbeat trong 14 s và nhận Ack; A vẫn giữ lease
#                                 tới 14 s (Heartbeat của B **không** kéo dài lease A, nhưng A
#                                 cũng không bị cắt sớm trước TTL)
#     * 3 a-silent-ttl-15-18s     `Event::Lease { holder: None }` tới B trong 14,5–18 s kể từ
#                                 RequestWrite của A; B `RequestWrite` thành công
#     * 4 kill-ws-owner-immediate Helper giữ lease bị `SIGKILL` đột ngột (socket chết, không
#                                 `Close`/`ReleaseWrite`) ⇒ `Lease None` trong ≤ 5 s; B xin lại được
#     * 5 heap-64k-no-panic       marker `# [UIGW] stats ... heap=used/65536` cuối: cap=65536,
#                                 used<60000; không PANIC/alloc fail; có marker `lease holder=agent`
#                                 và `lease holder=none`; QEMU còn sống
#
# # Vế đỏ-trước
# Trên mã nền `d1ff0b0b` (trước KT-845), relay dùng **chung một `ClientId`** của guest cho mọi
# WS client: `Heartbeat` của B (và mọi envelope của B) cập nhật `last_heartbeat` của đúng client
# duy nhất đó ⇒ lease A **không bao giờ** hết hạn trong 18 s (check 3 đỏ); đóng/kill WS A không
# được relay báo cho guest ⇒ không có `Lease None` ngay (check 4 đỏ vì TTL 15 s > 5 s).
#
# # Ghi chú vận hành
#   * 1 QEMU `product-desktop` qua `qemu_guard.sh` + 1 relay hub; cổng TCP cấp động; `trap`
#     chỉ kill PID/PGID do script này tạo (cấm `pkill -f qemu-system`).
#   * Build trong `KT845_TARGET` (mặc định `target-task/kt845`, tương đối từ gốc repo) —
#     KHÔNG đụng `kernel/target`/`target` dùng chung.
#   * `KT845_SKIP_BUILD=1` dùng ảnh/binary sẵn có (`KT845_IMAGE`, `KT845_UIGW_BIN`,
#     `KT845_FSUTIL`). Log trong `$LOGDIR` (mặc định `${TMPDIR:-/tmp}/kt845-lease-timeout`).
#
# Dùng:
#   bash test/boot/desktop-lease-timeout.sh
#   KT845_SKIP_BUILD=1 bash test/boot/desktop-lease-timeout.sh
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
TARGET_TD="${KT845_TARGET:-target-task/kt845}"
case "$TARGET_TD" in
    /*) ;;
    *) TARGET_TD="$V2_ROOT/$TARGET_TD" ;;
esac
IMAGE="${KT845_IMAGE:-$TARGET_TD/$TARGET/release/vifast-kbin-riscv64}"
FSUTIL="${KT845_FSUTIL:-$TARGET_TD/release/vifast-fsutil}"
UIGW_BIN="${KT845_UIGW_BIN:-$TARGET_TD/debug/vifast-uigw}"
LOGDIR="${KT845_LOGDIR:-${V2_RUN_TMP:-${TMPDIR:-/tmp}}/kt845-lease-timeout}"
DISK="$LOGDIR/disk.img"
SOCK="${TMPDIR:-/tmp}/kt845-lease-$$.sock"
SERIAL_LOG="$LOGDIR/serial.log"
QEMU_LOG="$LOGDIR/qemu.log"
HUB_OUT="$LOGDIR/hub.out"
HUB_ERR="$LOGDIR/hub.err"
DRIVER_OUT="$LOGDIR/driver.out"
DRIVER_ERR="$LOGDIR/driver.err"
DRIVER_TIMEOUT="${KT845_DRIVER_TIMEOUT:-120}"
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
NODE_PID=""
DRIVER_WATCH=""
QEMU_PID=""
QEMU_PGID=""
QG_INIT=0

die() {
    echo "# desktop-lease-timeout.sh: $*" >&2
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

check_desc() {
    case "$1" in
        1) echo "boot-desktop-ready" ;;
        2) echo "b-heartbeat-acked-khong-cat-som" ;;
        3) echo "a-silent-ttl-15-18s-b-nhan-lease" ;;
        4) echo "kill-ws-owner-nha-lease-ngay" ;;
        5) echo "heap-64k-no-panic-marker" ;;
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
    if [ "${KT845_SKIP_BUILD:-0}" = 1 ] && [ -f "$IMAGE" ]; then
        return 0
    fi
    (cd "$V2_ROOT/kernel" &&
        CARGO_TARGET_DIR="$TARGET_TD" cargo build -p vifast-kbin-riscv64 --target "$TARGET" --release \
            --features product-desktop) >"$LOGDIR/image-build.log" 2>&1 ||
        die "build ảnh product-desktop FAIL (xem $LOGDIR/image-build.log)"
    [ -f "$IMAGE" ] || die "không thấy ảnh sau build: $IMAGE"
}

build_fsutil() {
    if [ "${KT845_SKIP_BUILD:-0}" = 1 ] && [ -x "$FSUTIL" ]; then
        return 0
    fi
    (cd "$V2_ROOT" && CARGO_TARGET_DIR="$TARGET_TD" cargo build --release -p vifast-fsutil) \
        >"$LOGDIR/fsutil-build.log" 2>&1 ||
        die "build vifast-fsutil FAIL (xem $LOGDIR/fsutil-build.log)"
    [ -x "$FSUTIL" ] || die "không thấy vifast-fsutil sau build: $FSUTIL"
}

build_uigw() {
    if [ "${KT845_SKIP_BUILD:-0}" = 1 ] && [ -x "$UIGW_BIN" ]; then
        return 0
    fi
    (cd "$V2_ROOT" && CARGO_TARGET_DIR="$TARGET_TD" cargo build -p vifast-uigw) \
        >"$LOGDIR/uigw-build.log" 2>&1 ||
        die "build vifast-uigw FAIL (xem $LOGDIR/uigw-build.log)"
    [ -x "$UIGW_BIN" ] || die "không thấy vifast-uigw sau build: $UIGW_BIN"
}

seed_disk() { # <disk>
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
    if [ -n "${DRIVER_WATCH:-}" ]; then
        kill "$DRIVER_WATCH" 2>/dev/null
    fi
    if [ -n "${NODE_PID:-}" ] && kill -0 "$NODE_PID" 2>/dev/null; then
        kill -KILL "$NODE_PID" 2>/dev/null
    fi
    if [ -n "${NODE_PID:-}" ]; then
        wait "$NODE_PID" 2>/dev/null
    fi
    if [ -n "${DRIVER_WATCH:-}" ]; then
        wait "$DRIVER_WATCH" 2>/dev/null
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
        if LC_ALL=C grep -aq 'desktop-relay: http://' "$HUB_OUT" 2>/dev/null; then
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
                echo "# desktop-lease-timeout.sh: relay hub sẵn sàng sau $tries lần thử (retry=$((tries - 1)))"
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
            echo "# desktop-lease-timeout.sh: relay hub lần $tries chưa lên (xem $HUB_ERR) — thử lại"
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
    echo "# desktop-lease-timeout.sh: serial tcp:127.0.0.1:$SERIAL_PORT; relay http://127.0.0.1:$HTTP_PORT/ (log serial); guest-ws ws://127.0.0.1:$HOSTPORT/ws (token); log $LOGDIR"
    echo "# desktop-lease-timeout.sh: relay flag $log_flag; ảnh $IMAGE; uigw $UIGW_BIN"
}

main() {
    find_tools
    mkdir -p "$LOGDIR" || die "không tạo được $LOGDIR"
    build_image
    build_fsutil
    build_uigw
    echo "TAP version 13"
    local src_head="?" img_sha="?"
    src_head="$(git -C "$V2_ROOT" rev-parse --short HEAD 2>/dev/null || echo '?')"
    img_sha="$("$PYTHON" - "$IMAGE" <<'PY'
import hashlib, sys
try:
    print(hashlib.sha256(open(sys.argv[1], 'rb').read()).hexdigest()[:16])
except Exception:
    print('?')
PY
)"
    echo "# desktop-lease-timeout.sh: source_head=$src_head image_sha256_16=$img_sha target=$TARGET_TD"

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
    fi

    if [ "$boot_desktop" = 0 ]; then
        local k
        for k in 2 3 4 5; do
            echo "# check $k: bỏ qua — desktop chưa boot xong (xem $SERIAL_LOG / $QEMU_LOG)"
            tap 1 "$(check_desc "$k")"
        done
        echo "1..$CHECKS"
        echo "# desktop-lease-timeout.sh: $FAILS/$CHECKS ca đỏ — log: $LOGDIR" >&2
        return 1
    fi

    # ---- checks 2..5: driver Node (2 WS client + token subprotocol + helper SIGKILL) ---
    local TOKEN
    TOKEN="$(ws_mint_token "$SOCK" "$SERIAL_LOG" agent 8000)" || die "không mint được token Agent qua Local pairing (Alt+P; xem $SERIAL_LOG)"
    echo "# desktop-lease-timeout.sh: token Agent mint qua Local (độ dài ${#TOKEN} B; không in token)"
    "$NODE" "$HERE/lib/desktop_lease.js" \
        --url "ws://127.0.0.1:${HOSTPORT}/ws" \
        --token "$TOKEN" \
        --serial "$SERIAL_LOG" \
        --proto "$V2_ROOT/tools/vifast-uigw/web/proto.js" \
        >"$DRIVER_OUT" 2>"$DRIVER_ERR" &
    NODE_PID=$!
    ( sleep "$DRIVER_TIMEOUT"; kill -KILL "$NODE_PID" 2>/dev/null ) >/dev/null 2>&1 &
    DRIVER_WATCH=$!
    wait "$NODE_PID" 2>/dev/null
    local driver_rc=$?
    kill "$DRIVER_WATCH" 2>/dev/null
    wait "$DRIVER_WATCH" 2>/dev/null
    NODE_PID=""
    DRIVER_WATCH=""
    if [ "$driver_rc" -ge 128 ] && [ "$driver_rc" -le 192 ]; then
        echo "# driver bị kill (quá ${DRIVER_TIMEOUT}s hoặc tín hiệu) rc=$driver_rc — xem $DRIVER_ERR" >&2
    fi
    if [ -f "$DRIVER_OUT" ]; then
        LC_ALL=C grep -a '^#' "$DRIVER_OUT" 2>/dev/null
    fi
    if [ -s "$DRIVER_ERR" ]; then
        echo "# driver stderr: $(LC_ALL=C tr '\n' ' ' <"$DRIVER_ERR" | cut -c1-400)"
    fi

    local n desc line status detail qemu_alive
    for n in 2 3 4 5; do
        desc="$(check_desc "$n")"
        line="$(LC_ALL=C grep -aE "^RESULT ${n} (ok|fail)" "$DRIVER_OUT" 2>/dev/null | head -1)"
        if [ -z "$line" ]; then
            echo "# check $n: driver không in RESULT (driver_rc=$driver_rc; xem $DRIVER_ERR)"
            tap 1 "$desc"
            continue
        fi
        status="$(printf '%s\n' "$line" | awk '{print $3}')"
        detail="$(printf '%s\n' "$line" | awk '{sub(/^RESULT [0-9]+ (ok|fail) ?/, ""); print}')"
        if [ -n "$detail" ]; then
            echo "# check $n: $detail"
        fi
        if [ "$n" = 5 ] && [ "$status" = ok ]; then
            qemu_alive=0
            if [ -n "${QEMU_PID:-}" ] && kill -0 "$QEMU_PID" 2>/dev/null; then
                qemu_alive=1
            fi
            echo "# check 5: qemu_alive=$qemu_alive"
            if [ "$qemu_alive" != 1 ]; then
                status=fail
                echo "# check 5: QEMU không còn sống sau kịch bản (xem $QEMU_LOG)"
            fi
        fi
        if [ "$status" = ok ]; then
            tap 0 "$desc"
        else
            tap 1 "$desc"
        fi
    done

    echo "1..$CHECKS"
    if [ "$FAILS" -gt 0 ]; then
        echo "# desktop-lease-timeout.sh: $FAILS/$CHECKS ca đỏ — log: $LOGDIR (serial=$SERIAL_LOG driver=$DRIVER_OUT qemu=$QEMU_LOG hub=$HUB_ERR)" >&2
        return 1
    fi
    echo "# desktop-lease-timeout.sh: $CHECKS/$CHECKS ca xanh — log: $LOGDIR"
    return 0
}

main "$@"
exit $?
