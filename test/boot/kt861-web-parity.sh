#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **`KT-861`** — Web parity E2E qua **guest-direct** (host chỉ tĩnh; WS thẳng guest qua
# hostfwd loopback; KHÔNG relay/hub/serial): Files/Processes/Terminal/Confirm thật, 2 client
# cùng cây + reconnect delta, tắt host tĩnh phiên WS vẫn sống.
#
# # Phép kiểm (TAP)
#   1. boot: `# [UIGW] ready heap=…`, `# term: desktop=1`, `# [UIGW] ws listen port=8080 ok=1`,
#      `# product term: proc ps ep=33 reply=34 caps=1` (kernel cấp nguồn Processes thật), `shell>`.
#   2. host-static-guest-direct-no-relay: host tĩnh `/`, `/config.js` (mode guest-direct, wsUrl
#      loopback agent id=2), `/app.js`, `/proto.js`; `/ws`, `/audit`, `/health` ⇒ 404.
#   3. two-clients-same-tree-real: 2 Web client Agent(2) khác ClientId ⇒ cùng Snapshot/cây/seq;
#      Window Terminal/Files/Processes; Files thật `hello.txt/notes.txt/z-alpha.txt`; Processes
#      đúng 3 ListItem `pid=… state=<0..=10>`; Terminal thật (`shell>`).
#   4. files-real-open-sync: A xin lease (broadcast 2 client); A `Invoke open notes.txt` ⇒ Ack
#      chỉ tới A + Upsert `real-notes-content` (đọc `fs.vidl` thật) tới cả 2.
#   5. processes-real-ps-crosscheck: phím ảo `ps` → shell thật in `# shell: ps n=3` + pid; tập
#      pid trùng tập pid Window Processes mà Web thấy.
#   6. processes-refresh-shared: 4 lượt `ps` ⇒ state TCB đổi thật ⇒ cả 2 client nhận Upsert
#      ListItem Processes; pid giữ nguyên; cùng cây/seq; nhãn state hợp lệ 0..=10.
#   7. terminal-real-shared: `echo parity-ok` qua phím ảo → shell thật → cả 2 client nhận
#      Upsert Terminal có `parity-ok` (cùng cây/seq). Web **quan sát** Terminal thật.
#   8. confirm-local-only: A `delete hello.txt` ⇒ NeedsConfirmation + marker pending; không
#      ConfirmRequest tới Web; không Remove; tệp còn.
#   9. confirm-agent-forbidden: A `Confirm` ⇒ Rejected(Forbidden); phiếu còn; tệp còn.
#  10. confirm-native-reject: native Esc ⇒ marker `confirm=rejected`; A nhận Rejected(Denied).
#  11. confirm-native-approve: A `delete hello.txt` lần 2 (ticket mới) → native Enter ⇒ marker
#      `confirm=approved`; A nhận Ack + cả 2 nhận Remove hello.txt; cây hết hello.txt.
#  12. reconnect-delta-no-lease-drift: đóng B; native `echo reconn-ok`; B2 `Attach{last_seq=S}`
#      ⇒ delta (không Snapshot) cơ Terminal `reconn-ok`, cùng cây; lease A giữ nguyên; A ghi ngay.
#  13. static-host-off-ws-alive: tắt host tĩnh ⇒ phiên WS A/B2 vẫn sống; A Invoke open notes.txt
#      vẫn Ack + Upsert tới cả 2 (host không nằm trên luồng dữ liệu).
#  14. heap-under-budget-no-panic: `# [UIGW] stats … heap=<used>/65536`, used<60000; 0 `PANIC`/
#      `alloc fail` trên serial.
#  15. disk-real-after-shutdown: `vifast-fsutil` trên đĩa sau khi tắt VM — `hello.txt` đã bị xoá
#      thật (Local duyệt Confirm), `notes.txt`/`z-alpha.txt` còn nguyên nội dung.
#  16. elf-frozen-pages: `termsrv_desktop.elf` ≤ 88 PT_LOAD + 7 stack + 1 IPC = ≤ 96/96
#      (D2-395 đóng băng `termsrv`; harness chỉ thêm file `test/boot/`, 0 sửa guest/product).
#  17. launcher-product-scan: `tools/uigw-desktop.sh` không chứa hub/`--desktop-relay`/`--serial`.
#
# # Phạm vi trung thực / nợ đã biết
#   * Web client trong harness là Node dùng đúng `web/proto.js` (như KT-859) + HTTP host tĩnh;
#     không có trình duyệt đồ hoạ. Renderer Web generic đã có host-test `web_app_harness.js`
#     (check). Terminal product desktop: `DesktopBackend` chỉ có `open/select/delete/save` cho
#     Files; node Terminal có `actions=["set_value"]`, **không** có `run` ⇒ form lệnh của Web
#     gửi `Invoke run` sẽ bị `UnknownAction`. Muốn Web gõ lệnh vào shell thật cần sửa guest/
#     product code (đóng băng `termsrv` theo D2-395 → để KT-888). Harness chỉ chứng minh phần
#     thật đang có: shell chạy bằng phím native và cây Terminal thật tới cả 2 Web client.
#   * Confirm của Web (Agent) là **chỉ Local duyệt**. Native modal được sync khi có render
#     (`render_if_quiet` sau output shell 3 s) — harness gõ `echo kt861-render-*` trước khi gửi
#     delete để có render thật; không thêm byte guest. Ghi nợ: Web action không tự đánh dấu
#     `render_dirty` nên modal native trễ tới lần render kế tiếp (cần sửa ở guest = KT-888).
#   * Không chạy `spawn`/`kill` (product-desktop chạm `mappings=200/200` có sẵn — KT-884);
#     nguồn Processes thật chứng minh bằng `PS_REPLY` + đối chiếu shell `ps` + refresh state.
#   * Harness **ngoài T2** (0 thêm bước T2; không sửa `spec/`, không dependency, không nới hằng).
#
# Dùng:
#   bash test/boot/kt861-web-parity.sh [--image <ảnh>] [--no-build] [--logdir <dir>] \
#                                      [--print-logdir] [--help]
#   KT861_TARGET=<thư-mục-target> (mặc định target-task/kt861), KT861_SKIP_BUILD=1
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=../../bin/lib/os-root.sh
. "$HERE/../../bin/lib/os-root.sh"
os_root_init "$HERE"
V2_ROOT="$OS_SRC"
REPO_ROOT="$OS_ROOT"
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin:$PATH"

TARGET="riscv64gc-unknown-none-elf"
KT861_TARGET="${KT861_TARGET:-target-task/kt861}"
case "$KT861_TARGET" in
    /*) TD="$KT861_TARGET" ;;
    *) TD="$V2_ROOT/$KT861_TARGET" ;;
esac
IMG_DIR="$TD/$TARGET/release"
IMAGE="${KT861_IMAGE:-}"
FEATURES="product-desktop"
LOGDIR="${KT861_LOGDIR:-$TD/logs}"
BUILD=1
[ "${KT861_SKIP_BUILD:-0}" = 1 ] && BUILD=0
GUEST_PORT=8080
CHECKS=0
FAILS=0
FSUTIL="${KT861_FSUTIL:-$TD/release/vifast-fsutil}"
UIGW_BIN="${KT861_UIGW_BIN:-$TD/debug/vifast-uigw}"
ELF_OVERRIDE="${KT861_ELF:-}"
QEMU=""
SBI=""
PY=""
NODE=""
DRIVER_PID=""
STATIC_PID=""
BOOT_PID=""
QG_INIT=0
TMP=""

usage() {
    cat <<'EOF'
Dùng: bash test/boot/kt861-web-parity.sh [--image <ảnh>] [--no-build] [--logdir <thư-mục>]
                                        [--print-logdir] [--help]

  --image <ảnh>   dùng ảnh đã build (mặc định: $TD/<target>/release/vifast-kbin-riscv64)
  --no-build      không dựng ảnh/uigw/fsutil; thiếu ⇒ từ chối có tên (exit 2)
  --logdir <dir>  nơi lưu log (mặc định $TD/logs)
  --print-logdir  in LOGDIR rồi thoát

Môi trường: KT861_TARGET (mặc định target-task/kt861), KT861_SKIP_BUILD=1,
            KT861_IMAGE, KT861_FSUTIL, KT861_UIGW_BIN, KT861_ELF, KT861_LOGDIR.
EOF
}

die() {
    echo "kt861-web-parity.sh: $*" >&2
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
    echo "# kt861-web-parity.sh: TỪ CHỐI ĐO — máy đo đang giữ khoá (T2/soak của Lead)" >&2
    exit 3
fi

mkdir -p "$LOGDIR" || die "không tạo được LOGDIR=$LOGDIR"
TMP="$(mktemp -d "${TMPDIR:-/tmp}/kt861-web.XXXXXX")" || die "không tạo được thư mục tạm"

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
IDENT="$TD/kt861-build-identity.txt"

if [ -z "$IMAGE" ]; then
    if [ "$BUILD" = 1 ]; then
        echo "# kt861-web-parity.sh: build $TARGET release features=$FEATURES (TD=$TD commit=$BUILD_SHA dirty=$BUILD_DIRTY)"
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
    echo "# kt861-web-parity.sh: ảnh=$IMAGE $(tr '\n' ' ' <"$IDENT")"
else
    echo "# kt861-web-parity.sh: ảnh=$IMAGE identity=unknown (không có $IDENT)"
fi
echo "# kt861-web-parity.sh: image_sha256_16=$(shasum -a 256 "$IMAGE" 2>/dev/null | cut -c1-16) uigw=$UIGW_BIN"

has() { LC_ALL=C grep -a -q -E "$2" "$1" 2>/dev/null; }

pick_port() {
    "$PY" -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1]); s.close()'
}
HOSTPORT="$(pick_port)" || die "không lấy được cổng hostfwd trống"
WEBPORT="$(pick_port)" || die "không lấy được cổng host tĩnh trống"
case "$HOSTPORT" in '' | *[!0-9]*) die "cổng hostfwd không hợp lệ: $HOSTPORT" ;; esac
case "$WEBPORT" in '' | *[!0-9]*) die "cổng host tĩnh không hợp lệ: $WEBPORT" ;; esac
echo "# kt861-web-parity.sh: hostfwd 127.0.0.1:$HOSTPORT → guest:$GUEST_PORT; host tĩnh http://127.0.0.1:$WEBPORT/ (không relay)"

BOOT_LOG="$LOGDIR/serial.log"
STATIC_LOG="$LOGDIR/static.log"
DRIVER_OUT="$LOGDIR/driver.out"
DRIVER_ERR="$LOGDIR/driver.err"
DISK="$LOGDIR/disk.img"
SOCK="${TMPDIR:-/tmp}/kt861-web-$$.sock"
rm -f "$BOOT_LOG" "$STATIC_LOG" "$DRIVER_OUT" "$DRIVER_ERR" "$DISK" "$SOCK"
: >"$BOOT_LOG"
: >"$STATIC_LOG"

# Seed đĩa thật: Files cần tệp thật (open/save/delete) — hello.txt sẽ bị Confirm Local xoá.
printf 'ViFast desktop\n' >"$TMP/hello.txt"
printf 'real-notes-content' >"$TMP/notes.txt"
printf 'real-alpha-content' >"$TMP/z-alpha.txt"
dd if=/dev/zero of="$DISK" bs=1024 count=4096 >/dev/null 2>&1 || die "không tạo được đĩa"
"$FSUTIL" mkfs "$DISK" >/dev/null || die "mkfs đĩa FAIL"
"$FSUTIL" put-file "$DISK" /hello.txt "$TMP/hello.txt" >/dev/null || die "put-file hello.txt FAIL"
"$FSUTIL" put-file "$DISK" /notes.txt "$TMP/notes.txt" >/dev/null || die "put-file notes.txt FAIL"
"$FSUTIL" put-file "$DISK" /z-alpha.txt "$TMP/z-alpha.txt" >/dev/null || die "put-file z-alpha.txt FAIL"

# Host tĩnh trước (chỉ file tĩnh + config; không /ws, không state/relay/serial).
"$UIGW_BIN" static --bind "127.0.0.1:$WEBPORT" \
    --ws-url "ws://127.0.0.1:$HOSTPORT/ws?role=agent&id=2" >>"$STATIC_LOG" 2>&1 &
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
# `qg_init` đặt trap riêng (EXIT ⇒ `qg_cleanup`); cài lại trap của harness **sau** để cả host
# tĩnh (PID do script tạo) cũng được dọn — `cleanup()` tự gọi `qg_cleanup`.
trap cleanup EXIT
trap 'cleanup; exit 130' INT
trap 'cleanup; exit 143' TERM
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
echo "# kt861-web-parity.sh: QEMU pid=$BOOT_PID pgid=${QG_LAST_PGID:-?}"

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
boot_missing=""
if wait_re '^# \[UIGW\] ready heap=[0-9]+/[0-9]+' 1200; then :; else boot_missing="$boot_missing ready"; fi
if wait_re '^# term: desktop=1' 200; then :; else boot_missing="$boot_missing desktop=1"; fi
if wait_re '^# \[UIGW\] ws listen port=8080 ok=1' 200; then :; else boot_missing="$boot_missing ws-listen"; fi
if wait_re '^# product term: proc ps ep=33 reply=34 caps=1' 200; then :; else boot_missing="$boot_missing proc-ps"; fi
if wait_re '^shell>$' 900; then :; else boot_missing="$boot_missing shell>"; fi
if [ -z "$boot_missing" ]; then
    boot_ok=1
    good "boot: ready + desktop=1 + ws:8080 + proc ps ep=33 reply=34 caps=1 + shell>"
    echo "# check 1: $(LC_ALL=C grep -aoE '# \[UIGW\] ready heap=[0-9]+/[0-9]+' "$BOOT_LOG" | head -1); $(LC_ALL=C grep -aoE '# product term: proc ps ep=[0-9]+ reply=[0-9]+ caps=[0-9]+' "$BOOT_LOG" | head -1)"
else
    bad "boot: thiếu marker ($boot_missing) — xem $BOOT_LOG"
fi

DRIVER_TIMEOUT=240
if [ "$boot_ok" = 1 ]; then
    "$NODE" "$HERE/lib/kt861_web_parity.js" \
        --static-url "http://127.0.0.1:$WEBPORT" \
        --static-pid "$STATIC_PID" \
        --serial "$BOOT_LOG" \
        --monitor "$SOCK" \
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
        echo "# kt861-web-parity.sh: driver quá hạn ${DRIVER_TIMEOUT}s — đã dừng PID $DRIVER_PID" >&2
    fi
    wait "$DRIVER_PID" 2>/dev/null || true
    DRIVER_PID=""
    grep -a '^#' "$DRIVER_OUT" 2>/dev/null || true
    grep -a '^#' "$DRIVER_ERR" >&2 2>/dev/null || true
fi

result_of() { # $1 = check id
    LC_ALL=C grep -a -E "^RESULT $1 (ok|fail) " "$DRIVER_OUT" 2>/dev/null | tail -1 || true
}
driver_check() { # $1 id, $2 description
    local line status
    line="$(result_of "$1")"
    status="$(printf '%s' "$line" | awk '{print $3}')"
    if [ "$status" = ok ]; then
        good "$2"
        echo "# check $1: $(printf '%s' "$line" | cut -d' ' -f4- | cut -c1-600)"
    else
        bad "$2"
        if [ -n "$line" ]; then
            echo "# check $1: $line"
        else
            echo "# check $1: driver không in RESULT $1 (boot_ok=$boot_ok; xem $DRIVER_OUT/$DRIVER_ERR)"
        fi
    fi
}
driver_check 1 "host-static-guest-direct-no-relay"
driver_check 2 "two-clients-same-tree-real"
driver_check 3 "files-real-open-sync"
driver_check 4 "processes-real-ps-crosscheck"
driver_check 5 "processes-refresh-shared"
driver_check 6 "terminal-real-shared"
driver_check 7 "confirm-local-only"
driver_check 8 "confirm-agent-forbidden"
driver_check 9 "confirm-native-reject"
driver_check 10 "confirm-native-approve"
driver_check 11 "reconnect-delta-no-lease-drift"
driver_check 12 "static-host-off-ws-alive"

# --- 14: heap + no PANIC/alloc fail -----------------------------------------------------------
heap_line="$(LC_ALL=C grep -aE '^# \[UIGW\] stats .*heap=[0-9]+/[0-9]+' "$BOOT_LOG" | tail -1 || true)"
heap_used="$(printf '%s' "$heap_line" | sed -n 's/.*heap=\([0-9][0-9]*\)\/\([0-9][0-9]*\).*/\1/p')"
heap_cap="$(printf '%s' "$heap_line" | sed -n 's/.*heap=\([0-9][0-9]*\)\/\([0-9][0-9]*\).*/\2/p')"
panic_hit=0
if has "$BOOT_LOG" 'alloc fail' || has "$BOOT_LOG" '^PANIC'; then panic_hit=1; fi
if [ -n "$heap_used" ] && [ "$heap_cap" = 65536 ] && [ "$heap_used" -lt 60000 ] && [ "$panic_hit" = 0 ]; then
    good "heap-under-budget-no-panic: stats heap=$heap_used/$heap_cap (<60000, cap 65536), 0 PANIC/alloc fail"
else
    bad "heap/PANIC: stats='${heap_line:-none}' panic_hit=$panic_hit (xem $BOOT_LOG)"
fi

# --- dừng QEMU của chính script trước khi đọc đĩa (ground-truth fsutil) -----------------------
if [ "$QG_INIT" = 1 ] && [ -n "${QG_LAST_PGID:-}" ]; then
    qg_kill_group "$QG_LAST_PGID" || true
fi
if [ -n "${BOOT_PID:-}" ]; then
    wait "$BOOT_PID" 2>/dev/null || true
fi
BOOT_PID=""
if [ "$QG_INIT" = 1 ]; then
    qg_cleanup 2>/dev/null || true
    QG_INIT=0
fi

# --- 15: đĩa thật sau khi tắt VM --------------------------------------------------------------
sleep 0.3
host_hello_missing=0
host_notes_ok=0
host_alpha_ok=0
if "$FSUTIL" get "$DISK" /hello.txt >/dev/null 2>&1; then
    host_hello_missing=0
else
    host_hello_missing=1
fi
[ "$("$FSUTIL" get "$DISK" /notes.txt 2>/dev/null)" = "real-notes-content" ] && host_notes_ok=1
[ "$("$FSUTIL" get "$DISK" /z-alpha.txt 2>/dev/null)" = "real-alpha-content" ] && host_alpha_ok=1
if [ "$host_hello_missing" = 1 ] && [ "$host_notes_ok" = 1 ] && [ "$host_alpha_ok" = 1 ]; then
    good "disk-real-after-shutdown: hello.txt đã xoá thật (Local duyệt Confirm); notes/z-alpha còn nguyên"
else
    bad "disk-real-after-shutdown: hello_missing=$host_hello_missing notes_ok=$host_notes_ok alpha_ok=$host_alpha_ok (disk=$DISK)"
fi

# --- 16: trần trang termsrv_desktop.elf (đóng băng D2-395) ------------------------------------
ELF="$ELF_OVERRIDE"
if [ -z "$ELF" ]; then
    ELF="$(find "$TD" -name termsrv_desktop.elf -print0 2>/dev/null | xargs -0 ls -t 2>/dev/null | head -1 || true)"
fi
if [ -n "$ELF" ] && [ -f "$ELF" ]; then
    pages="$("$PY" - "$ELF" <<'PYEOF'
import struct, sys
d = open(sys.argv[1], 'rb').read()
phoff = struct.unpack_from('<Q', d, 0x20)[0]
phes = struct.unpack_from('<H', d, 0x36)[0]
phn = struct.unpack_from('<H', d, 0x38)[0]
n = 0
for i in range(phn):
    o = phoff + i * phes
    if struct.unpack_from('<I', d, o)[0] == 1:
        msz = struct.unpack_from('<Q', d, o + 0x28)[0]
        n += (msz + 4095) // 4096
print(n)
PYEOF
)"
    elf_bytes="$(wc -c <"$ELF" | tr -d ' ')"
    elf_sha="$(shasum -a 256 "$ELF" | cut -c1-16)"
    echo "# elf: $ELF bytes=$elf_bytes sha256_16=$elf_sha"
    if [ -n "$pages" ] && [ "$pages" -le 88 ]; then
        good "elf-frozen-pages: termsrv_desktop.elf $pages PT_LOAD + 7 stack + 1 IPC = $((pages + 8))/96 (≤ 96, D2-395; 0 sửa guest/product)"
    else
        bad "elf-frozen-pages: termsrv_desktop.elf PT_LOAD=${pages:-?} (cần ≤ 88 + 8 = ≤ 96)"
    fi
else
    bad "elf-frozen-pages: không thấy termsrv_desktop.elf (ELF=${ELF:-none}, TD=$TD)"
fi

# --- 17: launcher sản phẩm không chứa đường dev/relay -----------------------------------------
FORBID="$(LC_ALL=C grep -a -n -E -- 'hub|--desktop-relay|--serial|LiveGuestWorkspace' "$V2_ROOT/tools/uigw-desktop.sh" 2>/dev/null || true)"
if [ -z "$FORBID" ]; then
    good "launcher-product-scan: tools/uigw-desktop.sh không có hub/--desktop-relay/--serial"
else
    bad "launcher-product-scan: tools/uigw-desktop.sh còn: $FORBID"
fi

echo "# kt861-web-parity.sh: log=$BOOT_LOG static=$STATIC_LOG driver=$DRIVER_OUT disk=$DISK"
echo "1..$CHECKS"
if [ "$FAILS" -ne 0 ]; then
    echo "# kt861-web-parity.sh: $FAILS/$CHECKS phép kiểm ĐỎ"
    exit 1
fi
echo "# kt861-web-parity.sh: $CHECKS/$CHECKS phép kiểm xanh"
exit 0
