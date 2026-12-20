#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **`KT-841b`** (`DM-04`) — `term-resize.sh`: ca QEMU **đỏ-trước** cho `Resize` terminal
# (`term.vidl` append-only `resize`/`get_size`; authority `(cols, rows)` = `termsrv`;
# Gateway/Web UI gửi action `Resize { cols, rows }`; `gpusrv` giữ lưới tĩnh 80×24).
#
# # Phạm vi trung thực
#
# * Ảnh `product-desktop` (GPU + bàn phím ảo), 1 QEMU qua `qemu_guard.sh` + relay
#   `vifast-uigw hub --desktop-relay`; WS thật dùng `tools/vifast-uigw/web/proto.js` (cùng
#   codec với `web/app.js`). Driver `test/boot/lib/term_resize.js` gửi **đúng action** mà nút
#   Maximize terminal của Web UI gửi (`Resize{cols:120, rows:40}`, thu nhỏ `80×24`); host test
#   `tools/vifast-uigw` (case K) kiểm chính nút DOM/`app.js` sinh action đó.
# * **Authority `termsrv`**: marker `# [UIGW] term resize cols=… rows=… status=… size=…` do
#   `termsrv_qemu` phát sau khi gọi lõi `TermSrv::resize` + đọc lại `get_size`; selftest lõi
#   trong ảnh (`# term: core resize=1 …`) chạy `resize`/`get_size`/biên qua stub `term.vidl`.
# * **Cây semantic**: nút `Label "size"` con của `Role::Terminal` (`80x24` mặc định) nhận
#   `Upsert` sau mỗi lần resize thành công — Web snapshot/diff thấy kích thước mới.
# * **Quyền**: client chưa giữ writer lease gửi `Resize` ⇒ `Rejected(NoWriteLease)`, không có
#   marker `term resize`, cây giữ `80x24`. Biên sai (`0`/`257`/`129`) ⇒
#   `Rejected(App("InvalidArgument"))` (authority `termsrv`), state không đổi; `256×128` nhận.
# * **Heap**: 120 lần resize (5 đợt × 24 do rate-limit agent 30 action/10 s) — đọc
#   `# [UIGW] stats … heap=<used>/<cap>` trước/sau, đòi heap **không tăng**, QEMU sống,
#   không `PANIC`.
# * **Vế đỏ-trước** (ảnh build từ commit trước KT-841b): thiếu marker
#   `# [UIGW] term resize …`, thiếu nút `Label "size"` trong Snapshot, Web nhận
#   `Rejected(NoWriteLease)` cho MỌI Resize (spec/codec chưa có thẻ 5) ⇒ checks 2–8 đỏ.
# * **Giới hạn**: không kiểm pixel renderer Native (vẫn lưới tĩnh 80×24; `Term` không đổi);
#   không gọi `term.get_size` qua IPC từ `shell` (shell chưa có lệnh) — `get_size` được kiểm
#   qua selftest lõi trong ảnh + host test `user/termsrv`; IP khung `Reply::GetSize` trong
#   server được host test phủ qua stub.
#
# Dùng:
#   bash test/boot/term-resize.sh
#   KT841B_SKIP_BUILD=1 KT841B_IMAGE=... bash test/boot/term-resize.sh
# Biến: `KT841B_SKIP_BUILD`, `KT841B_TARGET` (mặc định `target-task/kt841b`), `KT841B_IMAGE`,
#   `KT841B_FSUTIL`, `KT841B_UIGW_BIN`, `KT841B_LOGDIR`, `KT841B_DRIVER_TIMEOUT` (giây, mặc định 420).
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
TD="${KT841B_TARGET:-$V2_ROOT/target-task/kt841b}"
IMAGE="${KT841B_IMAGE:-$TD/$TARGET/release/vifast-kbin-riscv64}"
FSUTIL="${KT841B_FSUTIL:-$TD/release/vifast-fsutil}"
UIGW_BIN="${KT841B_UIGW_BIN:-$TD/debug/vifast-uigw}"
LOGDIR="${KT841B_LOGDIR:-${V2_RUN_TMP:-${TMPDIR:-/tmp}}/kt841b-term-resize}"
DISK="$LOGDIR/disk.img"
SOCK="${TMPDIR:-/tmp}/kt841b-resize-$$.sock"
SERIAL_LOG="$LOGDIR/serial.log"
QEMU_LOG="$LOGDIR/qemu.log"
HUB_OUT="$LOGDIR/hub.out"
HUB_ERR="$LOGDIR/hub.err"
DRIVER_OUT="$LOGDIR/driver.out"
DRIVER_ERR="$LOGDIR/driver.err"
DRIVER_TIMEOUT="${KT841B_DRIVER_TIMEOUT:-420}"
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
HEAD_SHA=""
HEAD_DIRTY=""

die() {
    echo "# term-resize.sh: $*" >&2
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
        2) echo "termsrv-core-resize-get_size" ;;
        3) echo "snapshot-initial-size-80x24" ;;
        4) echo "remote-no-lease-resize-rejected" ;;
        5) echo "agent-maximize-120x40" ;;
        6) echo "bounds-invalid-rejected-max-accepted" ;;
        7) echo "resize-burst-120-heap-stable" ;;
        8) echo "final-state-marker-count" ;;
        9) echo "no-panic-qemu-alive" ;;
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
    if [ "${KT841B_SKIP_BUILD:-0}" = 1 ] && [ -f "$IMAGE" ]; then
        return 0
    fi
    (cd "$V2_ROOT/kernel" &&
        CARGO_TARGET_DIR="$TD" cargo build -p vifast-kbin-riscv64 --target "$TARGET" \
            --release --features product-desktop) >"$LOGDIR/image-build.log" 2>&1 ||
        die "build ảnh product-desktop FAIL (xem $LOGDIR/image-build.log)"
    [ -f "$IMAGE" ] || die "không thấy ảnh sau build: $IMAGE"
}

build_fsutil() {
    if [ "${KT841B_SKIP_BUILD:-0}" = 1 ] && [ -x "$FSUTIL" ]; then
        return 0
    fi
    (cd "$V2_ROOT" && CARGO_TARGET_DIR="$TD" cargo build --release -p vifast-fsutil) \
        >"$LOGDIR/fsutil-build.log" 2>&1 ||
        die "build vifast-fsutil FAIL (xem $LOGDIR/fsutil-build.log)"
    [ -x "$FSUTIL" ] || die "không thấy vifast-fsutil sau build: $FSUTIL"
}

build_uigw() {
    if [ "${KT841B_SKIP_BUILD:-0}" = 1 ] && [ -x "$UIGW_BIN" ]; then
        return 0
    fi
    (cd "$V2_ROOT" && CARGO_TARGET_DIR="$TD" cargo build -p vifast-uigw) \
        >"$LOGDIR/uigw-build.log" 2>&1 ||
        die "build vifast-uigw FAIL (xem $LOGDIR/uigw-build.log)"
    [ -x "$UIGW_BIN" ] || die "không thấy vifast-uigw sau build: $UIGW_BIN"
}

seed_disk() {
    local disk="$1"
    printf 'ViFast desktop\n' >"$LOGDIR/hello.txt"
    printf 'notes' >"$LOGDIR/notes.txt"
    rm -f "$disk"
    dd if=/dev/zero of="$disk" bs=1024 count=4096 >/dev/null 2>&1 || return 1
    "$FSUTIL" mkfs "$disk" >/dev/null || return 1
    "$FSUTIL" put-file "$disk" /hello.txt "$LOGDIR/hello.txt" >/dev/null || return 1
    "$FSUTIL" put-file "$disk" /notes.txt "$LOGDIR/notes.txt" >/dev/null || return 1
    [ "$("$FSUTIL" get "$disk" /hello.txt 2>/dev/null)" = "ViFast desktop" ] || return 1
    [ "$("$FSUTIL" get "$disk" /notes.txt 2>/dev/null)" = "notes" ] || return 1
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
                echo "# term-resize.sh: relay hub sẵn sàng sau $tries lần thử (retry=$((tries - 1)))"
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
            echo "# term-resize.sh: relay hub lần $tries chưa lên (xem $HUB_ERR) — thử lại"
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
    echo "# term-resize.sh: serial tcp:127.0.0.1:$SERIAL_PORT; relay http://127.0.0.1:$HTTP_PORT/ (log serial); guest-ws ws://127.0.0.1:$HOSTPORT/ws (token); log $LOGDIR"
    echo "# term-resize.sh: relay flag $log_flag; ảnh $IMAGE (HEAD=$HEAD_SHA dirty=$HEAD_DIRTY)"
}

main() {
    mkdir -p "$LOGDIR" || die "không tạo được $LOGDIR"
    find_tools
    HEAD_SHA="$(git -C "$V2_ROOT" rev-parse --short HEAD 2>/dev/null || echo unknown)"
    HEAD_DIRTY="$(git -C "$V2_ROOT" status --porcelain 2>/dev/null | wc -l | tr -d ' ')"
    build_image
    build_fsutil
    build_uigw
    echo "TAP version 13"

    boot

    # ---- check 1: desktop sẵn sàng ------------------------------------------------------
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

    # ---- check 2: selftest lõi termsrv trong ảnh (resize/get_size/biên) ------------------
    local core_ok=0 core_line=""
    if wait_serial_re '^# term: core resize=1 get_size=1 bounds=1 default=80x24 ok=1$' 15; then
        core_ok=1
        core_line="$(LC_ALL=C grep -aE '^# term: core resize=1' "$SERIAL_LOG" | head -1)"
    fi
    if [ "$core_ok" = 1 ]; then
        tap 0 "$(check_desc 2)"
        echo "# check 2: $core_line"
    else
        tap 1 "$(check_desc 2)"
        echo "# check 2: thiếu marker '# term: core resize=1 get_size=1 bounds=1 default=80x24 ok=1' (serial=$SERIAL_LOG)"
    fi

    if [ "$boot_desktop" = 0 ]; then
        local k
        for k in 3 4 5 6 7 8 9; do
            echo "# check $k: bỏ qua — desktop chưa boot xong (xem $SERIAL_LOG / $QEMU_LOG)"
            tap 1 "$(check_desc "$k")"
        done
        echo "1..$CHECKS"
        echo "# term-resize.sh: $FAILS/$CHECKS ca đỏ — log: $LOGDIR" >&2
        return 1
    fi

    # ---- checks 3..8: driver Node (WS guest-direct + token subprotocol + codec proto.js) ---
    local TOKEN
    TOKEN="$(ws_mint_token "$SOCK" "$SERIAL_LOG" agent 8000)" || die "không mint được token Agent qua Local pairing (Alt+P; xem $SERIAL_LOG)"
    echo "# term-resize.sh: token Agent mint qua Local (độ dài ${#TOKEN} B; không in token)"
    "$NODE" "$HERE/lib/term_resize.js" \
        --url "ws://127.0.0.1:${HOSTPORT}/ws" \
        --token "$TOKEN" \
        --serial "$SERIAL_LOG" \
        --proto "$V2_ROOT/tools/vifast-uigw/web/proto.js" \
        --qemu-pid "$QEMU_PID" \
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
    if [ -f "$DRIVER_ERR" ] && [ -s "$DRIVER_ERR" ]; then
        head -20 "$DRIVER_ERR" >&2 || true
    fi
    if [ -f "$DRIVER_OUT" ]; then
        LC_ALL=C grep -a '^#' "$DRIVER_OUT" 2>/dev/null
    fi

    local n desc line status detail
    for n in 3 4 5 6 7 8; do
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
        if [ "$status" = ok ]; then
            tap 0 "$desc"
        else
            tap 1 "$desc"
        fi
    done

    # ---- check 9: không PANIC, QEMU còn sống, services ổn định --------------------------
    local panic_count alive=0 marker_count=0 serve_ok=0
    panic_count="$(LC_ALL=C grep -acE '# term: panic|PANIC' "$SERIAL_LOG" 2>/dev/null || true)"
    marker_count="$(LC_ALL=C grep -acE '# \[UIGW\] term resize cols=[0-9]+ rows=[0-9]+ status=0 size=[0-9]+x[0-9]+' "$SERIAL_LOG" 2>/dev/null || true)"
    if kill -0 "$QEMU_PID" 2>/dev/null; then
        alive=1
    fi
    if [ "${panic_count:-0}" = 0 ] && [ "$alive" = 1 ] && [ "${marker_count:-0}" -ge 120 ]; then
        serve_ok=1
    fi
    echo "# check 9: panic_count=${panic_count:-?} qemu_alive=$alive marker_term_resize=${marker_count:-?}"
    if [ "$serve_ok" = 1 ]; then
        tap 0 "$(check_desc 9)"
    else
        tap 1 "$(check_desc 9)"
    fi

    echo "1..$CHECKS"
    if [ "$FAILS" -gt 0 ]; then
        echo "# term-resize.sh: $FAILS/$CHECKS ca đỏ — log: $LOGDIR (serial=$SERIAL_LOG driver=$DRIVER_OUT qemu=$QEMU_LOG hub=$HUB_ERR)" >&2
        return 1
    fi
    echo "# term-resize.sh: $CHECKS/$CHECKS ca xanh — log: $LOGDIR (ảnh HEAD=$HEAD_SHA dirty=$HEAD_DIRTY)"
    return 0
}

main "$@"
exit $?
