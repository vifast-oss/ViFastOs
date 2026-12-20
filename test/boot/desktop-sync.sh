#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **`KT-831` A4** — `desktop-sync.sh`: e2e **2 mặt** cho ảnh `product-desktop`
# (Native ↔ Web/Agent qua relay `vifast-uigw hub --desktop-relay`), 16 checks TAP.
# **KT-835**: panel Files giờ đọc `/` thật (`fs.vidl`) — thêm `z-alpha.txt` thật để kiểm
# list/open nội dung thật, và check 16 kiểm `fsutil` trên đĩa sau khi tắt QEMU (`hello.txt`
# đã bị xoá thật, `notes.txt`/`z-alpha.txt` còn nguyên).
#
# # Phạm vi trung thực
#
# * **Panel Terminal**: `shell` **thật** trên `termsrv`; phím vật lý (`sendkey` qua monitor
#   QEMU) đi vào shell, output shell phản chiếu vào node Terminal của Gateway rồi phát
#   `Event::Upsert` (incremental) ra WS (checks 13–15).
# * **Panel Files (KT-835)**: đọc `/` thật qua `fs.vidl` (`hello.txt`, `notes.txt` và
#   `z-alpha.txt` được seed thật; `audit.log` bị ẩn). Checks 5–10 kiểm đường
#   **Gateway Policy → Confirm → Audit → Lease** trên node thật, `open` đọc nội dung thật
#   (`real-notes-content`), `delete` gọi `unlink` + `sync` thật; check 16 đọc đĩa bằng
#   `fsutil` sau khi tắt QEMU (`hello.txt` đã bị xoá, notes/z-alpha còn).
# * Helper Node `test/boot/lib/desktop_ws.js` là **WS client thật** (dùng codec
#   `tools/vifast-uigw/web/proto.js`, không tự viết lại LEB128/COBS) + monitor HMP +
#   đọc serial log; nó **không kiểm pixel** renderer native. "Native cập nhật tương ứng"
#   ở check 5 được kiểm bằng marker `# [UIGW] native sel=<i>` do `termsrv` phát khi
#   selection Files của native đồng bộ lại từ cây Gateway (sau frame/frame Agent) —
#   không giả vờ đã kiểm pixel.
#
# # 16 checks (15 của KT-831 + check 16 của KT-835; "Delta" = `Event::Upsert`/`Remove` incremental)
#
#  1. boot-desktop-ready                 `# product term: desktop gpu=open input=open` +
#                                        `# [UIGW] ready heap=<used>/<cap>`
#  2. snapshot-and-on-demand-attach      relay cache Hello+Snapshot → Attach{None} → Snapshot
#                                        tươi có Terminal/Files/hello.txt/notes.txt/z-alpha.txt
#  3. remote-no-lease-rejected           Invoke open chưa có lease → Rejected(NoWriteLease),
#                                        version node không đổi
#  4. agent-request-lease                RequestWrite → Ack+Lease(Agent) + marker lease holder=agent
#  5. agent-write-reflected-native       Invoke open notes.txt (đang giữ lease) → Ack+Upsert
#                                        notes.txt state SELECTED + marker `native sel=<vị trí
#                                        notes>` (native mirror selection từ cây gateway;
#                                        KHÔNG kiểm pixel renderer, KHÔNG đòi chèn text
#                                        "selected:" vào Terminal — backend A3 không còn chèn)
#  6. agent-sensitive-requires-confirm   Invoke delete hello.txt → Rejected(NeedsConfirmation
#                                        ticket=t1) + marker `confirm=pending ticket=t1`; chưa xoá
#  7. agent-cannot-self-approve          Agent gửi Confirm{t1,approve} → Rejected(Forbidden),
#                                        t1 vẫn mở, không có confirm=approved
#  8. native-reject-confirm              sendkey esc → marker `confirm=rejected ticket=t1`,
#                                        WS nhận Rejected(Denied) cho delete gốc, hello.txt còn
#  9. agent-propose-second-confirm       delete lần 2 → ticket t2 != t1 + marker pending t2
# 10. native-approve-confirm             sendkey ret (Agent vẫn giữ lease) → marker
#                                        `confirm=approved ticket=t2`, WS nhận Remove(hello)+Ack
# 11. audit-chain-verified               5 dòng `# [UIGW] audit ...` đúng thứ tự (xem `check 11`)
# 12. local-preempts-agent-lease         phím vật lý (vòng Tab tới Files ⇒ select ⇒
#                                        ensure_local_lease) → Lease(Local) + marker
#                                        `lease holder=local`; WS write ngay sau → NoWriteLease
# 13. native-key-to-web-delta            focus Terminal, gõ `echo sync-ok`+ret → WS nhận
#                                        `Event::Upsert` (KHÔNG phải Snapshot) chứa "sync-ok"
# 14. ws-reconnect-delta-resume          đóng WS (last_seq=S), gõ `echo reconn-ok`+ret, mở WS
#                                        mới + Attach{last_seq:S} → Upsert seq>S chứa "reconn-ok"
# 15. heap-stability-64k                 20 chu kỳ `echo h01..h20` (mỗi chu kỳ có Upsert
#                                        Terminal), đọc `# [UIGW] stats ... heap=<used>/<cap>`
#                                        ⇒ cap=65536, used<60000; không panic; QEMU sống
#
# # Kỳ vọng vế đỏ trên mã cũ (commit `c279b3c0`/`780530d5`, TRƯỚC A2/A3)
#   - check 1: thiếu marker `# [UIGW] ready ...` (A3 chưa có);
#   - checks 6/9: thiếu `confirm=pending`; check 4: thiếu `lease holder=...`; checks 8/10:
#     thiếu `confirm=rejected/approved`; check 11: thiếu toàn bộ audit marker;
#   - check 12: `Local` không gọi `RequestWrite` preempt ⇒ không có Lease(Local);
#   - checks 13/14: `sync_terminal_text` dùng `tree_mut()` ⇒ không tăng seq, không phát
#     `Upsert` ⇒ WS không thấy "sync-ok"/"reconn-ok";
#   - check 15: không có marker `stats` (và không có Upsert terminal).
#   Kỳ vọng xanh sau A2/A3 + `--serial-log` (xem báo cáo cuối tệp).
#
# # Ghi chú vận hành
#   * 1 phiên QEMU `product-desktop` (GPU+bàn phím+blk, serial TCP + monitor unix) + 1 relay
#     hub; cổng TCP cấp động; `trap` chỉ kill **đúng** PID/PGID do script này tạo (QEMU qua
#     `qemu_guard.sh`; cấm `pkill -f qemu-system`).
#   * Log luôn giữ trong `$LOGDIR` (mặc định `${V2_RUN_TMP:-$TMPDIR}/kt831-desktop-sync`).
#   * Không sửa harness để xanh, không nới ngưỡng (heap `used<60000`, `cap=65536`).
#
# Dùng:
#   bash test/boot/desktop-sync.sh                        # build (incremental) + chạy
#   KT831_SKIP_BUILD=1 KT831_IMAGE=... KT831_UIGW_BIN=... bash test/boot/desktop-sync.sh
# Biến môi trường: KT831_SKIP_BUILD, KT831_IMAGE, KT831_FSUTIL, KT831_UIGW_BIN,
#   KT831_HOST_TARGET_DIR, KT831_LOGDIR, KT831_DRIVER_TIMEOUT (giây, mặc định 300).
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
TD="${CARGO_TARGET_DIR:-$V2_ROOT/kernel/target}"
IMAGE="${KT831_IMAGE:-$TD/$TARGET/release/vifast-kbin-riscv64}"
FSUTIL="${KT831_FSUTIL:-$TD/release/vifast-fsutil}"
HOST_TD="${KT831_HOST_TARGET_DIR:-${CARGO_TARGET_DIR:-$V2_ROOT/target}}"
UIGW_BIN="${KT831_UIGW_BIN:-${VIFAST_UIGW_BIN:-$HOST_TD/debug/vifast-uigw}}"
LOGDIR="${KT831_LOGDIR:-${V2_RUN_TMP:-${TMPDIR:-/tmp}}/kt831-desktop-sync}"
DISK="$LOGDIR/disk.img"
SOCK="${TMPDIR:-/tmp}/kt831-sync-$$.sock"
SERIAL_LOG="$LOGDIR/serial.log"
QEMU_LOG="$LOGDIR/qemu.log"
HUB_OUT="$LOGDIR/hub.out"
HUB_ERR="$LOGDIR/hub.err"
DRIVER_OUT="$LOGDIR/driver.out"
DRIVER_ERR="$LOGDIR/driver.err"
DRIVER_TIMEOUT="${KT831_DRIVER_TIMEOUT:-300}"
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
    echo "# desktop-sync.sh: $*" >&2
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
        2) echo "snapshot-and-on-demand-attach" ;;
        3) echo "remote-no-lease-rejected" ;;
        4) echo "agent-request-lease" ;;
        5) echo "agent-write-reflected-native" ;;
        6) echo "agent-sensitive-requires-confirm" ;;
        7) echo "agent-cannot-self-approve" ;;
        8) echo "native-reject-confirm" ;;
        9) echo "agent-propose-second-confirm" ;;
        10) echo "native-approve-confirm" ;;
        11) echo "audit-chain-verified" ;;
        12) echo "local-preempts-agent-lease" ;;
        13) echo "native-key-to-web-delta" ;;
        14) echo "ws-reconnect-delta-resume" ;;
        15) echo "heap-stability-64k" ;;
        16) echo "host-disk-real-delete-persisted" ;;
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
    if [ "${KT831_SKIP_BUILD:-0}" = 1 ] && [ -f "$IMAGE" ]; then
        return 0
    fi
    (cd "$V2_ROOT/kernel" &&
        cargo build -p vifast-kbin-riscv64 --target "$TARGET" --release \
            --features product-desktop) >"$LOGDIR/image-build.log" 2>&1 ||
        die "build ảnh product-desktop FAIL (xem $LOGDIR/image-build.log)"
    [ -f "$IMAGE" ] || die "không thấy ảnh sau build: $IMAGE"
}

build_fsutil() {
    if [ "${KT831_SKIP_BUILD:-0}" = 1 ] && [ -x "$FSUTIL" ]; then
        return 0
    fi
    (cd "$V2_ROOT" && CARGO_TARGET_DIR="$TD" cargo build --release -p vifast-fsutil) \
        >"$LOGDIR/fsutil-build.log" 2>&1 ||
        die "build vifast-fsutil FAIL (xem $LOGDIR/fsutil-build.log)"
    [ -x "$FSUTIL" ] || die "không thấy vifast-fsutil sau build: $FSUTIL"
}

build_uigw() {
    if [ "${KT831_SKIP_BUILD:-0}" = 1 ] && [ -x "$UIGW_BIN" ]; then
        return 0
    fi
    (cd "$V2_ROOT" && CARGO_TARGET_DIR="$HOST_TD" cargo build -p vifast-uigw) \
        >"$LOGDIR/uigw-build.log" 2>&1 ||
        die "build vifast-uigw FAIL (xem $LOGDIR/uigw-build.log)"
    [ -x "$UIGW_BIN" ] || die "không thấy vifast-uigw sau build: $UIGW_BIN"
}

seed_disk() { # <disk> — đĩa cho blk/FS thật (không phải node fixture của panel Files)
    local disk="$1"
    printf 'ViFast desktop\n' >"$LOGDIR/hello.txt"
    printf 'real-notes-content' >"$LOGDIR/notes.txt"
    printf 'real-alpha-content' >"$LOGDIR/z-alpha.txt"
    rm -f "$disk"
    dd if=/dev/zero of="$disk" bs=1024 count=4096 >/dev/null 2>&1 || return 1
    "$FSUTIL" mkfs "$disk" >/dev/null || return 1
    "$FSUTIL" put-file "$disk" /hello.txt "$LOGDIR/hello.txt" >/dev/null || return 1
    # KT-835: panel Files đọc `/` thật ⇒ `notes.txt` phải có thật (thay fixture RAM) cho check 5.
    "$FSUTIL" put-file "$disk" /notes.txt "$LOGDIR/notes.txt" >/dev/null || return 1
    # KT-835: tệp thật ngoài fixture cũ (`z-alpha.txt`) — check 2/5/16 dùng làm bằng chứng list/read/xoá.
    "$FSUTIL" put-file "$disk" /z-alpha.txt "$LOGDIR/z-alpha.txt" >/dev/null || return 1
    # Đọc lại trên host trước khi boot (không tin bước ghi).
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

# Cờ log serial của relay: bản A3 có `--serial-log` (chỉ dòng `# …` ngoài COBS, có flush);
# bản cũ chỉ có `--log` (raw). Dò literal trong binary để không truyền cờ lạ (parser cũ bỏ
# qua cờ lạ im lặng ⇒ mất log!).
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

# KT-835 — dừng QEMU/relay trước khi đọc đĩa bằng `fsutil` (không đọc raw disk khi VM còn chạy).
stop_for_host_check() {
    if [ -n "${HUB_PID:-}" ] && kill -0 "$HUB_PID" 2>/dev/null; then
        kill -TERM "$HUB_PID" 2>/dev/null
    fi
    if [ -n "${HUB_PID:-}" ]; then
        wait "$HUB_PID" 2>/dev/null
        HUB_PID=""
    fi
    if [ "$QG_INIT" = 1 ] && [ -n "${QEMU_PGID:-}" ]; then
        qg_kill_group "$QEMU_PGID"
    fi
    if [ -n "${QEMU_PID:-}" ]; then
        wait "$QEMU_PID" 2>/dev/null
    fi
    QEMU_PID=""
    QEMU_PGID=""
    if [ "$QG_INIT" = 1 ]; then
        qg_cleanup 2>/dev/null || true
        QG_INIT=0
    fi
}

wait_hub() {
    local i=0
    while [ "$i" -lt 100 ]; do
        if ! kill -0 "$HUB_PID" 2>/dev/null; then
            return 1
        fi
        if [ -f "$SERIAL_LOG" ] && LC_ALL=C grep -aq 'desktop-relay: http://' "$HUB_OUT" 2>/dev/null; then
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
                echo "# desktop-sync.sh: relay hub sẵn sàng sau $tries lần thử (retry=$((tries - 1)))"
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
            echo "# desktop-sync.sh: relay hub lần $tries chưa lên (xem $HUB_ERR) — thử lại"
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
    echo "# desktop-sync.sh: serial tcp:127.0.0.1:$SERIAL_PORT; relay http://127.0.0.1:$HTTP_PORT/ (log serial); guest-ws ws://127.0.0.1:$HOSTPORT/ws (token); log $LOGDIR"
    echo "# desktop-sync.sh: relay flag $log_flag; ảnh $IMAGE; uigw $UIGW_BIN"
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
    fi

    if [ "$boot_desktop" = 0 ]; then
        local k
        for k in 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16; do
            echo "# check $k: bỏ qua — desktop chưa boot xong (xem $SERIAL_LOG / $QEMU_LOG)"
            tap 1 "$(check_desc "$k")"
        done
        echo "1..$CHECKS"
        echo "# desktop-sync.sh: $FAILS/$CHECKS ca đỏ — log: $LOGDIR" >&2
        return 1
    fi

    # ---- checks 2..15: driver Node (WS thật + token subprotocol + monitor sendkey + serial) ----
    local TOKEN
    TOKEN="$(ws_mint_token "$SOCK" "$SERIAL_LOG" agent 8000)" || die "không mint được token Agent qua Local pairing (Alt+P; xem $SERIAL_LOG)"
    echo "# desktop-sync.sh: token Agent mint qua Local (độ dài ${#TOKEN} B; không in token)"
    "$NODE" "$HERE/lib/desktop_ws.js" \
        --url "ws://127.0.0.1:${HOSTPORT}/ws" \
        --token "$TOKEN" \
        --serial "$SERIAL_LOG" \
        --monitor "$SOCK" \
        --proto "$V2_ROOT/tools/vifast-uigw/web/proto.js" \
        --qemu-pid "$QEMU_PID" \
        >"$DRIVER_OUT" 2>"$DRIVER_ERR" &
    NODE_PID=$!
    # Watchdog thời gian: `wait` trở về ngay khi driver thoát; subshell kill KILL nếu quá hạn.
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

    local n desc line status detail
    for n in 2 3 4 5 6 7 8 9 10 11 12 13 14 15; do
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

    # ---- check 16: đĩa thật sau khi tắt VM (ground-truth `fsutil`, không tin marker guest) ----
    stop_for_host_check
    local host_hello_missing=0 host_notes_ok=0 host_alpha_ok=0
    if "$FSUTIL" get "$DISK" /hello.txt >/dev/null 2>&1; then
        host_hello_missing=0
    else
        host_hello_missing=1
    fi
    [ "$("$FSUTIL" get "$DISK" /notes.txt 2>/dev/null)" = "real-notes-content" ] && host_notes_ok=1
    [ "$("$FSUTIL" get "$DISK" /z-alpha.txt 2>/dev/null)" = "real-alpha-content" ] && host_alpha_ok=1
    echo "# check 16: host_hello_missing=$host_hello_missing notes=$host_notes_ok alpha=$host_alpha_ok disk=$DISK"
    if [ "$host_hello_missing" = 1 ] && [ "$host_notes_ok" = 1 ] && [ "$host_alpha_ok" = 1 ]; then
        tap 0 "$(check_desc 16)"
    else
        tap 1 "$(check_desc 16)"
    fi
    echo "1..$CHECKS"
    if [ "$FAILS" -gt 0 ]; then
        echo "# desktop-sync.sh: $FAILS/$CHECKS ca đỏ — log: $LOGDIR (serial=$SERIAL_LOG driver=$DRIVER_OUT qemu=$QEMU_LOG hub=$HUB_ERR)" >&2
        return 1
    fi
    echo "# desktop-sync.sh: $CHECKS/$CHECKS ca xanh — log: $LOGDIR"
    return 0
}

main "$@"
exit $?

# =====================================================================================
# BÁO CÁO / GIẢ ĐỊNH (KT-831 A4 — sync-harness)
#
# Marker/format harness đòi (khớp mục 4 kế hoạch + bản A3 đã chốt với Lead):
#   # [UIGW] ready heap=<used>/<cap>
#   # [UIGW] lease holder=<local|agent|remote|none> seq=<n>
#   # [UIGW] confirm=pending|approved|rejected ticket=<t>
#   # [UIGW] audit seq=<n> actor=<local|agent|remote> op=<req_write|action|confirm>
#                   decision=<allow|deny|pending|approved|rejected> reason=<tag|-> ticket=<t|->
#   # [UIGW] stats audit=<count> seq=<s> heap=<used>/<cap>
#   # [UIGW] native sel=<index>        (check 5 — native mirror selection từ cây gateway)
#   # term: desktop: focus panel=<Terminal|Files|Processes> index=<n>   (marker term_line!)
# Chi tiết từng mẫu (regex) nằm trong `lib/desktop_ws.js` (check 5/11/15) và `check 1`.
#
# Cờ relay: dò literal `--serial-log` trong binary `vifast-uigw`; có ⇒ dùng (chỉ ghi dòng
# `# ` ngoài COBS); không ⇒ lùi về `--log` (raw) để vẫn chạy được ảnh/binary trước A3.
# Cả hai dạng log đều đọc được: harness tìm marker bằng regex không neo đầu dòng.
#
# Những gì ĐÃ kiểm chứng khi soạn (log máy ở `/tmp/kt831-sync-*`, do Lead giữ; trích nguyên
# văn từ output, không chép tay vào tài liệu):
#   - `bash -n test/boot/desktop-sync.sh`, `node --check test/boot/lib/desktop_ws.js`;
#   - Vế đỏ trên baseline `780530d5` (ảnh build trong worktree): 13/15 đỏ; check 2,3 xanh;
#     check 1 thiếu `[UIGW] ready`; check 4 thiếu `lease holder=agent`; guest cũ cạn heap
#     ngay sau 2 action WS (check 5: `# u1a: alloc fail ...`, `# u-mode exit: code=95`) ⇒
#     checks 6–15 đỏ dây chuyền (`/tmp/kt831-sync-red2/`);
#   - Vế xanh: ảnh build từ nguồn A3 sau tối ưu heap (23:26) chạy chính tệp này:
#     TAP 15/15, check 15 đọc `# [UIGW] stats ... heap=46718/65536` sau 20 chu kỳ
#     (`/tmp/kt831-sync2/`). Bản 23:12 trước tối ưu heap chỉ 14/15 (check 15 OOM ở `echo h01`,
#     `/tmp/kt831-sync-green2/`, `/tmp/kt831-sync-green3/`). Ngưỡng không đổi.
#   - Check 5 không đòi Upsert Terminal "selected: notes.txt" (backend A3 không chèn);
#     đòi Ack + Upsert notes state SELECTED + marker `native sel=<vị trí notes>`.
#   - Check 12 vòng tối đa 4 Tab (FocusChanged→Files mới gọi `select_file_node` ⇒
#     `ensure_local_lease`), fallback `down`; check 13–15 đưa focus về Terminal bằng số Tab
#     tối thiểu tính từ marker focus cuối (tránh write thừa tốn heap).
#   - Check 14 chờ thêm marker `stats` sau `# shell: echo reconn-ok` (flush terminal sau
#     prompt) trước khi mở lại WS; nếu không có thì chờ ngắn.
#   - Lưu ý quan sát trên log A3: marker `# [UIGW] native sel=0` có lúc dính giữa dòng shell
#     (`# shell: input=ring va=0x43000000# [UIGW] native sel=0`) vì `sync_selection_from_gateway`
#     in trực tiếp, không qua gating `serial_line_open`. Regex harness không neo đầu dòng nên
#     vẫn khớp khi dòng cha bắt đầu bằng `# `; nếu dính vào dòng không bắt đầu `# ` (vd
#     `shell>…`) relay `--serial-log` sẽ bỏ dòng đó — nên hoãn marker này tới khi dòng đóng.
#
# Ràng buộc cần Lead giữ (báo ngay nếu đổi):
#   - `attach` từ WS trả `Snapshot`+`Lease`+`Ack` (check 2/14 dựa vào Ack để đồng bộ);
#   - `RequestWrite` ghi audit `LeaseGranted` (reason `-`/bất kỳ) → marker `op=req_write decision=allow`;
#   - reject Confirm không phải Local ghi audit summary `confirm` → `op=confirm decision=deny`;
#   - Local duyệt/từ chối Confirm phát thêm marker audit tổng hợp
#     `actor=local op=confirm decision=approved|rejected reason=- ticket=<t>` (đã có ở A3);
#   - Confirm pending phát `# [UIGW] confirm=pending ticket=<t>` (Lead đã bổ sung);
#   - `stats` phát ở cuối `flush_gateway_out` (sau khi drain khung) để `seq >= seq Upsert cuối`.
# =====================================================================================
