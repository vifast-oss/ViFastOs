#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **`KT-872`** (`v0.1-17`) — harness **ngoài T2** cho app ngoài mẫu trong **process riêng**
# (`kt872_app.rs`, rig CNode riêng `KT-886`, SDK Elm `KT-871`) nói **app bridge thật** với
# gateway trong `termsrv` (3 cap bridge ô 49/50/51 + `Frame` 4 KiB):
#   * Web/Agent WS guest-direct nhận **cùng cây** (Snapshot/Upsert/Remove) với Native
#     (renderer generic KT-883: `windows=5` + screendump PPM đổi giữa lúc có/không app);
#     Processes (KT-884) thấy pid app **thật** (`PS_REPLY` thêm TCB app dưới feature KT-872);
#   * Invoke `go` ⇒ app `update(Msg::Inc)` → `Patch` Label+TextField (Upsert/SetValue);
#   * Invoke `sleep` ⇒ app ngừng heartbeat ⇒ gateway timeout 50 tick gỡ subtree + audit
#     `app_timeout` ⇒ app **Register lại** kênh mới, hiển thị lại đúng cây (relaunch);
#   * `--fault` (ảnh `product-desktop,app-rig-kt872-fault`): app fault sau Register+Patch ⇒
#     `fault_ep` báo `code=139`, gateway gỡ subtree, **không PANIC**, shell/WS sống, audit sạch.
#
# Ảnh feature: `product-desktop,app-rig-kt872` (thường) / `product-desktop,app-rig-kt872-fault`.
# Không thêm bước T2; harness tự build ảnh (trừ `--no-build`).
#
# Dùng:
#   bash test/boot/kt872-sample-app.sh                 # relaunch (timeout + Register lại)
#   bash test/boot/kt872-sample-app.sh --fault         # crash isolation (fault)
#   bash test/boot/kt872-sample-app.sh --no-build      # dùng ảnh đã build
#   KT872_TARGET=<target-dir> KT872_LOGDIR=<dir> bash test/boot/kt872-sample-app.sh
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=../../bin/lib/os-root.sh
. "$HERE/../../bin/lib/os-root.sh"
os_root_init "$HERE"
V2_ROOT="$OS_SRC"
REPO="$(cd "$V2_ROOT" && pwd)"
# shellcheck source=lib/ws_token.sh
. "$HERE/lib/ws_token.sh"
# shellcheck source=lib/env.sh
. "$HERE/lib/env.sh"
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin:$PATH"
TARGET="riscv64gc-unknown-none-elf"
TD="${KT872_TARGET:-$V2_ROOT/target-task/kt872}"
IMAGE="${KT872_IMAGE:-$TD/$TARGET/release/vifast-kbin-riscv64}"
FSUTIL="${KT872_FSUTIL:-$TD/release/vifast-fsutil}"
LOGDIR="${KT872_LOGDIR:-$(v2_env_logdir kt872-sample-app)}"
BUILD=1
FAULT=0
CHECKS=0
FAILS=0
QEMU=""
SBI=""
PY=""
NODE=""
QPID=""
DRIVER_PID=""
SOCK=""

die() {
    echo "kt872-sample-app.sh: $*" >&2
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
tap() { # <0|1> <mô tả>
    if [ "$1" = 0 ]; then good "$2"; else bad "$2"; fi
}

while [ "$#" -gt 0 ]; do
    case "$1" in
        --no-build) BUILD=0; shift ;;
        --fault) FAULT=1; shift ;;
        --image) IMAGE="${2:-}"; shift 2 ;;
        --print-logdir) echo "$LOGDIR"; exit 0 ;;
        --help | -h) sed -n '2,26p' "$0"; exit 0 ;;
        *) die "tham số lạ: $1" ;;
    esac
done

QEMU="$(command -v qemu-system-riscv64 || true)"
[ -n "$QEMU" ] || die "không có qemu-system-riscv64"
PY="$(command -v python3.12 || command -v python3 || true)"
[ -n "$PY" ] || die "không có python3"
NODE="$(command -v node || true)"
[ -n "$NODE" ] || die "không có node"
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
mkdir -p "$LOGDIR" || die "không tạo được LOGDIR=$LOGDIR"

MODE="relaunch"
FEATURES="product-desktop,app-rig-kt872"
if [ "$FAULT" = 1 ]; then
    MODE="crash"
    FEATURES="product-desktop,app-rig-kt872-fault"
fi
echo "# kt872-sample-app.sh logdir=$LOGDIR mode=$MODE features=$FEATURES"

if [ "$BUILD" = 1 ] && [ -z "${KT872_IMAGE:-}" ]; then
    echo "# kt872-sample-app.sh: build $TARGET release features=$FEATURES (TD=$TD)"
    (
        cd "$V2_ROOT/kernel" && CARGO_TARGET_DIR="$TD" cargo build -p vifast-kbin-riscv64 \
            --target "$TARGET" --release --features "$FEATURES"
    ) >"$LOGDIR/image-build.log" 2>&1 || die "build ảnh ($FEATURES) FAIL (xem $LOGDIR/image-build.log)"
    IMAGE="$TD/$TARGET/release/vifast-kbin-riscv64"
fi
if [ "$BUILD" = 1 ] && [ ! -x "$FSUTIL" ]; then
    (cd "$V2_ROOT" && CARGO_TARGET_DIR="$TD" cargo build --release -p vifast-fsutil) \
        >"$LOGDIR/fsutil-build.log" 2>&1 || die "build vifast-fsutil FAIL"
fi
[ -x "$IMAGE" ] || die "không thấy ảnh $IMAGE"
[ -x "$FSUTIL" ] || die "không thấy vifast-fsutil $FSUTIL"

ELF="$(find "$TD" -name termsrv_desktop.elf -print 2>/dev/null | xargs -I{} ls -t {} 2>/dev/null | head -1)"
if [ -n "$ELF" ]; then
    PAGES="$("$PY" - "$ELF" <<'PYEOF'
import struct, sys
d = open(sys.argv[1], "rb").read()
phoff = struct.unpack_from("<Q", d, 0x20)[0]
phes = struct.unpack_from("<H", d, 0x36)[0]
phn = struct.unpack_from("<H", d, 0x38)[0]
n = 0
for i in range(phn):
    o = phoff + i * phes
    if struct.unpack_from("<I", d, o)[0] == 1:
        n += (struct.unpack_from("<Q", d, o + 0x28)[0] + 4095) // 4096
print(n)
PYEOF
)"
    SHA="$(shasum -a 256 "$ELF" | cut -d' ' -f1)"
    SIZE="$(wc -c <"$ELF" | tr -d ' ')"
    echo "# kt872-sample-app.sh: termsrv_desktop.elf size=$SIZE sha256=$SHA pt_load=$PAGES used=$((PAGES + 7 + 1))/160 features=$FEATURES"
fi
echo "# kt872-sample-app.sh: image=$IMAGE sha256_16=$(shasum -a 256 "$IMAGE" | cut -c1-16)"

pick_port() {
    "$PY" -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1]); s.close()'
}
HOSTPORT="$(pick_port)" || die "không lấy được cổng hostfwd"
BOOT_LOG="$LOGDIR/qemu.log"
DRIVER_OUT="$LOGDIR/driver.out"
DRIVER_ERR="$LOGDIR/driver.err"
DISK="$LOGDIR/disk.img"
SOCK="${TMPDIR:-/tmp}/kt872-app-$$.sock"
FIFO="$LOGDIR/qemu.fifo.$$"
rm -f "$BOOT_LOG" "$DRIVER_OUT" "$DRIVER_ERR" "$DISK" "$SOCK" "$FIFO"
: >"$BOOT_LOG"
printf 'ViFast desktop\n' >"$LOGDIR/hello.txt"
dd if=/dev/zero of="$DISK" bs=1024 count=4096 >/dev/null 2>&1 || die "không tạo được đĩa"
"$FSUTIL" mkfs "$DISK" >/dev/null || die "mkfs đĩa FAIL"
"$FSUTIL" put-file "$DISK" /hello.txt "$LOGDIR/hello.txt" >/dev/null || die "put-file FAIL"

cleanup() {
    if [ -n "${DRIVER_PID:-}" ]; then
        kill -KILL "$DRIVER_PID" 2>/dev/null || true
        wait "$DRIVER_PID" 2>/dev/null || true
    fi
    if [ -n "${QPID:-}" ]; then
        kill "$QPID" 2>/dev/null || true
        wait "$QPID" 2>/dev/null || true
    fi
    rm -f "$FIFO"
}
trap cleanup EXIT

wait_re() { # <log> <regex> [<deciseconds>]
    local log="$1" re="$2" n=0 limit="${3:-600}"
    while [ "$n" -lt "$limit" ]; do
        has "$log" "$re" && return 0
        if [ -n "${QPID:-}" ]; then kill -0 "$QPID" 2>/dev/null || return 1; fi
        sleep 0.1
        n=$((n + 1))
    done
    return 1
}
send_line() { printf '%s\n' "$1" >&9; }

mkfifo "$FIFO" || die "không tạo được FIFO"
(exec "$QEMU" -machine virt,aia=none,aclint=on -bios "$SBI" -kernel "$IMAGE" \
    -nographic -cpu rv64 -m 128M -smp 1 -no-reboot \
    -drive "file=$DISK,if=none,id=d0,format=raw" -device virtio-blk-pci,drive=d0 \
    -netdev "user,id=n0,hostfwd=tcp:127.0.0.1:$HOSTPORT-:8080" \
    -device virtio-net-pci,netdev=n0 \
    -device virtio-gpu-pci -device virtio-rng-pci -device virtio-keyboard-pci -display none \
    -monitor "unix:$SOCK,server=on,wait=off" \
    <"$FIFO" >"$BOOT_LOG" 2>&1) &
QPID=$!
exec 9<>"$FIFO"
echo "# kt872-sample-app.sh: QEMU pid=$QPID hostfwd=127.0.0.1:$HOSTPORT→guest:8080"

echo "TAP version 13"
if ! wait_re "$BOOT_LOG" '^shell>$' 900; then
    bad "boot lên shell> (xem $BOOT_LOG)"
    exit 1
fi
good "boot ảnh $FEATURES lên shell>"
check "kernel in rig app CNode riêng slot 11 (caps_ok=1, check=1)" "$BOOT_LOG" \
    '^# product app: rig=1 slot=11 max=12 .*caps_ok=1 .*fault_ep=1 .*check=1$'
check "copy 3 cap bridge sang cnode termsrv ô 49/50/51" "$BOOT_LOG" \
    '^# product app: bridge copy ok=1 termsrv=[0-9]+ req=49 evt=50 frame=51$'
check "app mẫu in '# app872: up'" "$BOOT_LOG" '^# app872: up$'
check "app cô lập 19 ô cấm: present=0" "$BOOT_LOG" '^# app872: probe slots=19 present=0$'
check_absent "app không in leak" "$BOOT_LOG" '^# app872: leak '
check "app dùng được 4 cap được phép (req/evt/frame/vspace)" "$BOOT_LOG" \
    '^# app872: caps req=0 evt=14 frame=0 vspace=18 pa=0x[0-9a-f]+$'
check "transport map Frame 4 KiB bridge ok=1" "$BOOT_LOG" \
    '^# \[UIGW\] app bridge map ok=1 va=0x60800000 req=49 evt=50 frame=51$'
if ! wait_re "$BOOT_LOG" '^# app872: patched msg=1 ops=4 ' 600; then
    bad "app Register+Patch đầu (thiếu patched msg=1; xem $BOOT_LOG)"
    exit 1
fi
check "gateway Register (manifest strict, kênh 5, instance 3, root 30, windows=5)" "$BOOT_LOG" \
    '^# \[UIGW\] app bridge register ch=5 instance=1 root=10 id_count=16 max_nodes=8 max_bytes=512 rate=10 windows=5 ok=1$'
check "gateway Patch msg=1 ops=4 versions=5 windows=5 (app SDK render→patch)" "$BOOT_LOG" \
    '^# \[UIGW\] app bridge patch ch=5 msg=1 ops=4 seq=[0-9]+ versions=5 windows=5 ok=1$'
APP_PID="$(LC_ALL=C grep -a -E '^# product app: rig=1 ' "$BOOT_LOG" | head -1 | sed -n 's/.* tcb=\([0-9][0-9]*\) .*/\1/p')"
if [ -n "$APP_PID" ]; then
    good "pid app=$APP_PID đọc từ dòng rig kernel"
else
    bad "không đọc được pid app từ dòng rig kernel"
    exit 1
fi
wait_re "$BOOT_LOG" '^# \[UIGW\] app bridge heartbeat ch=5 msg=2 ok=1$' 150 || true
check "heartbeat app→gateway nhận Ok (msg=2)" "$BOOT_LOG" \
    '^# \[UIGW\] app bridge heartbeat ch=5 msg=2 ok=1$'
check "app in latency register/patch (lat_ns)" "$BOOT_LOG" \
    '^# app872: registered root=[0-9]+ id_base=[0-9]+ id_count=16 .*lat_ns=[0-9]+ heap=[0-9]+/98304$'
check "app in latency patch (lat_ns)" "$BOOT_LOG" '^# app872: patched msg=1 ops=4 .*lat_ns=[0-9]+$'

# --- token Agent qua Local pairing (Alt+P) + driver WS guest-direct ---------------------------
TOKEN="$(ws_mint_token "$SOCK" "$BOOT_LOG" agent 8000)" ||
    die "không mint được token Agent qua Local pairing (Alt+P; xem $BOOT_LOG)"
echo "# kt872-sample-app.sh: token Agent(2) mint qua Local (độ dài ${#TOKEN} B; không in token)"

# Native: chụp màn hình lúc app đang sống (5 cửa sổ) — so với lúc sau teardown (4 cửa sổ).
"$PY" "$HERE/lib/screendump.py" "$SOCK" "$LOGDIR/native-app.ppm" "$LOGDIR/native-app.json" \
    >"$LOGDIR/screendump-app.log" 2>&1 || true

"$NODE" "$HERE/lib/kt872_app_ws.js" --url "ws://127.0.0.1:$HOSTPORT/ws" --token "$TOKEN" \
    --proto "$V2_ROOT/tools/vifast-uigw/web/proto.js" --mode "$MODE" --app-pid "$APP_PID" \
    >"$DRIVER_OUT" 2>"$DRIVER_ERR" &
DRIVER_PID=$!

if ! wait_re "$BOOT_LOG" '^# \[UIGW\] app bridge teardown ch=5 live=0 ' 1200; then
    bad "gateway teardown sau app sleep/fault (thiếu marker; xem $BOOT_LOG)"
else
    good "gateway gỡ app (teardown ch=5 live=0), kernel/gateway không PANIC"
fi
"$PY" "$HERE/lib/screendump.py" "$SOCK" "$LOGDIR/native-after.ppm" "$LOGDIR/native-after.json" \
    >"$LOGDIR/screendump-after.log" 2>&1 || true

i=0
while [ "$i" -lt 600 ]; do
    kill -0 "$DRIVER_PID" 2>/dev/null || break
    sleep 0.1
    i=$((i + 1))
done
if kill -0 "$DRIVER_PID" 2>/dev/null; then
    kill -KILL "$DRIVER_PID" 2>/dev/null || true
    wait "$DRIVER_PID" 2>/dev/null || true
    bad "driver WS quá hạn (xem $DRIVER_OUT $DRIVER_ERR)"
else
    wait "$DRIVER_PID" 2>/dev/null || true
fi
DRIVER_RC=$?
for id in 1 2 3 4 5 6; do
    line="$(LC_ALL=C grep -a -E "^RESULT $id " "$DRIVER_OUT" 2>/dev/null | head -1)"
    if printf '%s' "$line" | grep -q ' ok '; then
        good "driver check $id: $(printf '%s' "$line" | cut -d' ' -f4- | cut -c1-200)"
    else
        bad "driver check $id: ${line:-không có RESULT $id} $(tail -2 "$DRIVER_ERR" 2>/dev/null | tr '\n' ' ')"
    fi
done

# --- Native (KT-883 renderer generic) + bằng chứng cùng cây --------------------------------
if [ -s "$LOGDIR/native-app.ppm" ] && [ -s "$LOGDIR/native-after.ppm" ]; then
    hdr="$(head -c 2 "$LOGDIR/native-app.ppm" 2>/dev/null)"
    diffbytes="$(cmp -l "$LOGDIR/native-app.ppm" "$LOGDIR/native-after.ppm" 2>/dev/null | wc -l | tr -d ' ')"
    if [ "$hdr" = "P6" ] && [ "${diffbytes:-0}" -gt 0 ]; then
        good "Native: PPM P6 trước/sau teardown khác $diffbytes byte (cửa sổ app vẽ thật bởi renderer generic)"
    else
        bad "Native: PPM không đổi/không phải P6 (hdr=$hdr diff=${diffbytes:-0})"
    fi
else
    bad "Native: thiếu screendump PPM (xem $LOGDIR/screendump-*.log)"
fi
check "Native cùng cây: register windows=5 / teardown windows=4" "$BOOT_LOG" \
    '^# \[UIGW\] app bridge teardown ch=5 live=0 requests=[0-9]+ patches=[0-9]+ heartbeats=[0-9]+ events=[0-9]+ rejected=[0-9]+ windows=4$'

if [ "$FAULT" = 1 ]; then
    check "app fault sau Register+Patch: '# app872: fault now'" "$BOOT_LOG" '^# app872: fault now$'
    check "kernel báo fault app qua rig (stop=fault code=139)" "$BOOT_LOG" \
        "^# product app exit: pid=$APP_PID stop=fault code=139$"
    check "procsrv nhận fault_ep (recv exit code=139)" "$BOOT_LOG" \
        "# proc: recv exit pid=$APP_PID code=139"
    check_absent "gateway không PANIC sau fault" "$BOOT_LOG" '^PANIC'
else
    check "Invoke go được app xử lý (invoke name=go)" "$BOOT_LOG" '^# app872: invoke id=[0-9]+ node=[0-9]+ name=go$'
    check "app ngủ (sleep start)" "$BOOT_LOG" '^# app872: sleep start$'
    check "app thấy kênh đóng sau timeout (channel-closed)" "$BOOT_LOG" \
        '^# app872: channel-closed code=app_not_registered lat_ns=[0-9]+$'
    check "app Register lại sau timeout: kênh 6 instance 2 windows=5" "$BOOT_LOG" \
        '^# \[UIGW\] app bridge register ch=6 instance=2 root=[0-9]+ .*windows=5 ok=1$'
    n_reg="$(LC_ALL=C grep -a -c -E '^# app872: registered root=' "$BOOT_LOG" 2>/dev/null || true)"
    tap "$([ "${n_reg:-0}" -ge 2 ] && echo 0 || echo 1)" \
        "relaunch: app in 'registered' lần 2 (n=$n_reg) + Patch lại"
    check "relaunch: baseline patch lần 2 (ops=4 versions=5)" "$BOOT_LOG" \
        '^# \[UIGW\] app bridge patch ch=6 msg=[0-9]+ ops=4 seq=[0-9]+ versions=5 windows=5 ok=1$'
    check_absent "không panic/fault U-mode ở app (relaunch)" "$BOOT_LOG" '^# u-mode fault'
    check_absent "gateway không PANIC" "$BOOT_LOG" '^PANIC'
fi

# --- gateway còn sống sau app chết/timeout --------------------------------------------------
send_line 'echo after'
if wait_re "$BOOT_LOG" '^# shell: echo after$' 600; then
    good "shell còn sống sau app ($MODE): echo after"
else
    bad "shell mất sau app ($MODE): thiếu '# shell: echo after'"
fi
check "audit-head đã phát (sink bền fail-closed)" "$BOOT_LOG" '^# \[UIGW\] audit-head '
send_line 'exit'
wait_re "$BOOT_LOG" '^# product halt:' 900 || true
check "halt sạch: shell_exit=0" "$BOOT_LOG" '^# product halt: shell_exit=0 '

# --- dừng QEMU (chỉ PID của task) rồi kiểm /audit.log trên host ------------------------------
kill "$QPID" 2>/dev/null || true
wait "$QPID" 2>/dev/null || true
QPID=""
AUDIT="$LOGDIR/audit.log"
if "$FSUTIL" get "$DISK" /audit.log >"$AUDIT" 2>"$LOGDIR/fsutil-get.err"; then
    if [ "$FAULT" = 1 ]; then
        REQS=(--require 'app_register ch=5' --require 'app_patch' --require 'app_timeout nodes=5')
    else
        REQS=(--require 'app_register ch=5' --require 'app_patch' --require 'app_timeout nodes=5' --require 'app_register ch=6')
    fi
    if "$PY" "$HERE/lib/kt865_audit_check.py" "$AUDIT" "${REQS[@]}" >"$LOGDIR/audit-check.log" 2>&1; then
        good "audit sạch (CRC + hash-chain + summary app; $(head -1 "$LOGDIR/audit-check.log"))"
    else
        bad "audit lỗi/thiếu summary app (xem $LOGDIR/audit-check.log)"
    fi
else
    bad "không lấy được /audit.log từ đĩa (xem $LOGDIR/fsutil-get.err)"
fi

echo "# kt872-sample-app.sh: checks=$CHECKS fails=$FAILS mode=$MODE logdir=$LOGDIR"
[ "$FAILS" = 0 ]
