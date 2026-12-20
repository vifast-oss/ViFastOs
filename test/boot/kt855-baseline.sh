#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **KT-855** — harness baseline v0.1 (D2-387/M0): đo **không đổi code sản phẩm**, **ngoài T2**
# (không thêm bước cổng, không nới ngưỡng).
#
# Đo trên ảnh `product-desktop` (riscv64, QEMU `virt`, 1 hart, 128 MiB — đúng bộ cờ
# `guest-ws-direct.sh`/`desktop-sync.sh`) sau khi boot tới desktop + `/ws` guest:
#   1. **boot**: mốc serial (desktop gpu+input, term desktop=1, `[UIGW] ready heap`,
#      `[UIGW] ws listen port=8080 ok=1`, `shell>`), thời gian host từ lúc spawn QEMU;
#   2. **idle CPU**: 3 cửa sổ N giây (mặc định 10 s), `ps -o time=` của **đúng PID QEMU của task
#      này** (không `pkill`), Δcpu/Δwall ⇒ %cpu; kèm `loadavg`, số QEMU lạ;
#   3. **poll (proxy không xâm lấn)**: chụp ring trace 32 B trong `.corespace` qua HMP
#      `pmemsave` (`stop`→`pmemsave`→`cont`, `test/boot/kt855_ring.py`) hai lần trong lúc idle;
#      đếm bản ghi theo `kind` và tính `rate_per_s` từ `t_ns` (đồng hồ `rdtime`). Ring ghi
#      `Sched` mỗi `dispatch` (`KT-408`, `core_sched::dispatch`), nên `kind=sched` là **proxy**
#      cho nhịp vòng idle (yield ↔ term.get); **không** phải số `poll_gateway` đo trực tiếp —
#      số đó cần instrument code sản phẩm (xem JOURNAL KT-855, KT-845 lịch sử).
#   4. **heap**: đọc nguyên văn `# [UIGW] ready heap=<used>/<cap>` (heap_stats()) trước idle và
#      `# [UIGW] stats audit=… seq=… heap=<used>/<cap>` (nếu có) sau đợt action latency;
#   5. **latency**: WS **trực tiếp trong guest** (`/ws`, token Agent qua subprotocol, hostfwd):
#      `RequestWrite` → N lần `Invoke open` (ListItem thật trong Snapshot) → p50/p95/min/max của
#      thời gian gửi→nhận `Ack` (ms, host `performance.now()`), `test/boot/lib/kt855_latency.js`.
#
# Không sửa `spec/`/kernel/code sản phẩm; không chạy `gate --fast` (T2 do Lead chạy); không
# thêm bước vào `bin/lib/steps_gate.sh`. Không đo/nới cổng nào. Script chỉ ghi log dưới LOGDIR.
#
# Dùng:
#   bash test/boot/kt855-baseline.sh                  # build incremental + đo
#   KT855_SKIP_BUILD=1 bash test/boot/kt855-baseline.sh
#   bash test/boot/kt855-baseline.sh --no-build --image <ELF> --logdir <dir>
# Biến: KT855_TARGET_DIR, KT855_IMAGE, KT855_FSUTIL, KT855_LOGDIR, KT855_SKIP_BUILD,
#       KT855_IDLE_SECONDS (10), KT855_WINDOWS (3), KT855_SETTLE_SECONDS (3),
#       KT855_LATENCY_N (20), KT855_BOOT_TIMEOUT (120), KT855_STITCH_MS (2000; ring trace
#       stitch — 0 = bỏ).
# Exit: 0 = đo xong; 1 = thiếu số đo/lỗi đo; 2 = dùng sai/thiếu công cụ; 3 = TỪ CHỐI ĐO (khoá
#       máy đo đang do tiến trình khác giữ).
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
TD="${KT855_TARGET_DIR:-${CARGO_TARGET_DIR:-$V2_ROOT/kernel/target}}"
case "$TD" in /*) ;; *) TD="$V2_ROOT/$TD" ;; esac
IMG_DIR="$TD/$TARGET/release"
IMAGE="${KT855_IMAGE:-$IMG_DIR/vifast-kbin-riscv64}"
FSUTIL="${KT855_FSUTIL:-$TD/release/vifast-fsutil}"
LOGDIR="${KT855_LOGDIR:-${V2_RUN_TMP:-${TMPDIR:-/tmp}}/kt855-baseline}"
BUILD=1
[ "${KT855_SKIP_BUILD:-0}" = 1 ] && BUILD=0
IDLE_SECONDS="${KT855_IDLE_SECONDS:-10}"
WINDOWS="${KT855_WINDOWS:-3}"
SETTLE_SECONDS="${KT855_SETTLE_SECONDS:-3}"
LATENCY_N="${KT855_LATENCY_N:-20}"
BOOT_TIMEOUT="${KT855_BOOT_TIMEOUT:-120}"
STITCH_MS="${KT855_STITCH_MS:-2000}"
GUEST_PORT=8080
QEMU=""
SBI=""
PY=""
NODE=""
NM_BIN=""
QEMU_PID=""
QEMU_PGID=""
HOSTPORT=""
SOCK=""
QG_INIT=0
TMP=""
FAILS=0
CHECKS=0
T_START=""

die() {
    echo "kt855-baseline.sh: $*" >&2
    exit 2
}
bad() {
    FAILS=$((FAILS + 1))
    echo "# kt855: FAIL $*"
}

usage() {
    sed -n '25,37p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
}

while [ $# -gt 0 ]; do
    case "$1" in
        --image) IMAGE="${2:-}"; BUILD=0; shift 2 ;;
        --no-build) BUILD=0; shift ;;
        --logdir) LOGDIR="${2:-}"; shift 2 ;;
        --print-logdir) echo "$LOGDIR"; exit 0 ;;
        -h | --help) usage; exit 0 ;;
        *) die "tham số lạ: $1" ;;
    esac
done

find_tools() {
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
}

sha256_of() {
    if command -v shasum >/dev/null 2>&1; then
        shasum -a 256 "$1" 2>/dev/null | cut -d' ' -f1
    else
        "$PY" -c 'import hashlib,sys; print(hashlib.sha256(open(sys.argv[1],"rb").read()).hexdigest())' "$1"
    fi
}

now_ts() {
    "$PY" -c 'import time; print("%.6f" % time.time())'
}

cpu_time_seconds() { # <pid> — tổng thời gian CPU đã dùng (máy đo), parse `ps -o time=`
    local raw
    raw="$(ps -o time= -p "$1" 2>/dev/null | tr -d ' ')"
    [ -n "$raw" ] || {
        echo "NA"
        return 0
    }
    printf '%s' "$raw" | "$PY" -c '
import sys
s = sys.stdin.read().strip()
try:
    p = s.split(":")
    if len(p) == 2:
        v = float(p[0]) * 60 + float(p[1])
    elif len(p) == 3:
        v = float(p[0]) * 3600 + float(p[1]) * 60 + float(p[2])
    else:
        v = float(s)
    print("%.3f" % v)
except Exception:
    print("NA")
'
}

foreign_qemu() {
    # Đếm QEMU **khác** PID QEMU của task này (không trừ mù khi chưa boot).
    ps -axo pid=,comm= 2>/dev/null |
        awk -v me="${QEMU_PID:-0}" '/qemu-system/ && $1 != me { n++ } END { print n + 0 }'
}

loadavg1() {
    uptime | sed -n 's/.*load averages: \([0-9.]*\).*/\1/p'
}

cleanup() {
    local rc=$?
    trap - EXIT INT TERM
    if [ "$QG_INIT" = 1 ]; then
        qg_cleanup 2>/dev/null || true
    fi
    if [ -n "${TMP:-}" ] && [ -d "$TMP" ]; then
        rm -rf "$TMP"
    fi
    exit "$rc"
}

find_tools
mkdir -p "$LOGDIR" || die "không tạo được LOGDIR=$LOGDIR"

# G1 — từ chối đo nếu máy đo đang có T2/soak của tiến trình khác giữ khoá.
# shellcheck source=/dev/null
. "$V2_ROOT/tools/measure-lock.sh"
if measure_lock_is_held && ! measure_lock_delegation_ok; then
    echo "# kt855-baseline.sh: TỪ CHỐI ĐO — máy đo đang giữ khoá (T2/soak của Lead)" >&2
    exit 3
fi

TMP="$(mktemp -d "${TMPDIR:-/tmp}/kt855.XXXXXX")" || die "không tạo được thư mục tạm"
SOCK="$TMP/mon.sock"
SERIAL_LOG="$LOGDIR/serial.log"
DRIVER_OUT="$LOGDIR/latency.out"
DRIVER_ERR="$LOGDIR/latency.err"
DISK="$LOGDIR/disk.img"
RING_BLOB="$LOGDIR/kt855-ring.bin"
rm -f "$SERIAL_LOG" "$DRIVER_OUT" "$DRIVER_ERR" "$DISK" "$RING_BLOB" "$LOGDIR"/ring-*.out "$LOGDIR"/ring-*.err
: >"$SERIAL_LOG"

echo "# kt855: start_local=$(date '+%Y-%m-%d %H:%M:%S %Z') start_utc=$(date -u '+%Y-%m-%dT%H:%M:%SZ')"
echo "# kt855: host_kernel=$(uname -srm) host_cpu=$(sysctl -n machdep.cpu.brand_string 2>/dev/null || echo unknown) host_ncpu=$(sysctl -n hw.ncpu 2>/dev/null || echo unknown) host_mem_bytes=$(sysctl -n hw.memsize 2>/dev/null || echo unknown)"
echo "# kt855: qemu=$("$QEMU" --version | head -1) node=$("$NODE" --version) python=$("$PY" --version 2>&1) rustc=$(rustc --version 2>/dev/null || echo n/a) cargo=$(cargo --version 2>/dev/null || echo n/a)"
echo "# kt855: git_head=$(git -C "$V2_ROOT" rev-parse HEAD 2>/dev/null || echo unknown) git_branch=$(git -C "$V2_ROOT" branch --show-current 2>/dev/null || echo unknown) git_status_lines=$(git -C "$V2_ROOT" status --porcelain 2>/dev/null | wc -l | tr -d ' ')"
echo "# kt855: git_status_entries:"
git -C "$V2_ROOT" status --porcelain 2>/dev/null | sed 's/^/# kt855:   /'
echo "# kt855: loadavg1_start=$(loadavg1) foreign_qemu_start=$(foreign_qemu)"

# ---- build ảnh (tuỳ chọn) + fsutil --------------------------------------------------------
if [ "$BUILD" = 1 ]; then
    echo "# kt855: build ảnh product-desktop (TD=$TD) ..."
    B_START="$(now_ts)"
    (
        cd "$V2_ROOT" && cargo build --manifest-path kernel/Cargo.toml -p vifast-kbin-riscv64 \
            --bin vifast-kbin-riscv64 --target "$TARGET" --release --features product-desktop
    ) >"$LOGDIR/image-build.log" 2>&1 || die "build ảnh FAIL (xem $LOGDIR/image-build.log)"
    B_END="$(now_ts)"
    echo "# kt855: build_done elapsed_s=$("$PY" -c 'import sys; print("%.2f" % (float(sys.argv[2]) - float(sys.argv[1])))' "$B_START" "$B_END")"
fi
[ -x "$IMAGE" ] || die "không thấy ảnh $IMAGE (chạy không --no-build hoặc --image)"
if [ ! -x "$FSUTIL" ]; then
    echo "# kt855: build vifast-fsutil (TD=$TD) ..."
    (cd "$V2_ROOT" && CARGO_TARGET_DIR="$TD" cargo build --release -p vifast-fsutil) \
        >"$LOGDIR/fsutil-build.log" 2>&1 || die "build vifast-fsutil FAIL (xem $LOGDIR/fsutil-build.log)"
fi
[ -x "$FSUTIL" ] || die "không thấy vifast-fsutil: $FSUTIL"

IMG_SHA="$(sha256_of "$IMAGE")"
IMG_BUILD_LINE="$(LC_ALL=C grep -a -o -m1 -E '# build: algo=[0-9A-Za-z._-]+ inputs=[0-9a-f]+ dirty=[01]' "$IMAGE" 2>/dev/null || true)"
echo "# kt855: image=$IMAGE"
echo "# kt855: image_bytes=$(wc -c <"$IMAGE" | tr -d ' ') image_sha256=$IMG_SHA"
echo "# kt855: image_build_line=${IMG_BUILD_LINE:-<none>}"
# shellcheck source=/dev/null
. "$HERE/build-identity.sh"
if vbrev_image_identity "$IMAGE"; then
    echo "# kt855: image_identity ok algo=$VBREV_IMG_ALGO inputs=$VBREV_IMG_INPUTS dirty=$VBREV_IMG_DIRTY"
else
    echo "# kt855: image_identity FAIL reason=$VBREV_IMG_REASON"
fi

# Ký hiệu ring trace trong `.corespace` (NOLOAD, riscv64 identity-map ⇒ PA=VA).
SYSROOT="$(rustc --print sysroot 2>/dev/null || true)"
HOST_TRIPLE="$(rustc -vV 2>/dev/null | sed -n 's/^host: //p' || true)"
NM_BIN="$SYSROOT/lib/rustlib/$HOST_TRIPLE/bin/llvm-nm"
if [ ! -x "$NM_BIN" ]; then
    NM_BIN="$(find "$HOME/.rustup/toolchains" -path '*/lib/rustlib/*/bin/llvm-nm' -type f 2>/dev/null | sort | tail -1)"
fi
[ -x "${NM_BIN:-/nonexistent}" ] || die "không thấy llvm-nm để đọc ký hiệu ring"
RING_HEX="$("$NM_BIN" "$IMAGE" | LC_ALL=C grep -E 'kernel_ring4RING$' | head -1 | awk '{print $1}')"
HEADS_HEX="$("$NM_BIN" "$IMAGE" | LC_ALL=C grep -E 'kernel_ring5HEADS$' | head -1 | awk '{print $1}')"
COUNTS_HEX="$("$NM_BIN" "$IMAGE" | LC_ALL=C grep -E 'kernel_ring6COUNTS$' | head -1 | awk '{print $1}')"
[ -n "$RING_HEX" ] && [ -n "$HEADS_HEX" ] && [ -n "$COUNTS_HEX" ] ||
    die "không đọc được RING/HEADS/COUNTS từ ảnh (nm=$NM_BIN)"
RING_HEX="0x$RING_HEX"
HEADS_HEX="0x$HEADS_HEX"
COUNTS_HEX="0x$COUNTS_HEX"
echo "# kt855: ring_symbols ring=$RING_HEX heads=$HEADS_HEX counts=$COUNTS_HEX (llvm-nm=$NM_BIN)"

# ---- đĩa seed thật + QEMU ------------------------------------------------------------------
printf 'ViFast desktop\n' >"$TMP/hello.txt"
printf 'real-notes-content' >"$TMP/notes.txt"
printf 'real-alpha-content' >"$TMP/z-alpha.txt"
dd if=/dev/zero of="$DISK" bs=1024 count=4096 >/dev/null 2>&1 || die "không tạo được đĩa"
"$FSUTIL" mkfs "$DISK" >/dev/null || die "mkfs FAIL"
"$FSUTIL" put-file "$DISK" /hello.txt "$TMP/hello.txt" >/dev/null || die "put-file hello FAIL"
"$FSUTIL" put-file "$DISK" /notes.txt "$TMP/notes.txt" >/dev/null || die "put-file notes FAIL"
"$FSUTIL" put-file "$DISK" /z-alpha.txt "$TMP/z-alpha.txt" >/dev/null || die "put-file z-alpha FAIL"
[ "$("$FSUTIL" get "$DISK" /notes.txt 2>/dev/null)" = "real-notes-content" ] || die "seed đĩa đọc lại FAIL"

HOSTPORT="$("$PY" -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1]); s.close()')" ||
    die "không lấy được cổng host trống"
echo "# kt855: hostfwd=127.0.0.1:$HOSTPORT->guest:$GUEST_PORT (WS guest, không relay); serial=$SERIAL_LOG; monitor=$SOCK"

# shellcheck source=/dev/null
. "$HERE/qemu_guard.sh"
QG_DIR="$TMP"
QG_LOG="$LOGDIR/qemu_guard.log"
export QG_DIR QG_LOG
qg_init || die "qemu_guard: không khởi tạo được"
QG_INIT=1
qg_tmp "$SOCK"
trap cleanup EXIT INT TERM

echo "# kt855: qemu_cmd: $QEMU -machine virt,aia=none,aclint=on -bios $SBI -kernel $IMAGE -nographic -cpu rv64 -m 128M -smp 1 -no-reboot -drive file=$DISK,if=none,id=d0,format=raw -device virtio-blk-pci,drive=d0 -netdev user,id=n0,hostfwd=tcp:127.0.0.1:$HOSTPORT-:$GUEST_PORT -device virtio-net-pci,netdev=n0 -device virtio-gpu-pci -device virtio-rng-pci -device virtio-keyboard-pci -display none -monitor unix:$SOCK,server=on,wait=off"
T_START="$(now_ts)"
if ! qg_start "$SERIAL_LOG" 1200 "$QEMU" -machine virt,aia=none,aclint=on -bios "$SBI" \
    -kernel "$IMAGE" -nographic -cpu rv64 -m 128M -smp 1 -no-reboot \
    -drive "file=$DISK,if=none,id=d0,format=raw" -device virtio-blk-pci,drive=d0 \
    -netdev "user,id=n0,hostfwd=tcp:127.0.0.1:$HOSTPORT-:$GUEST_PORT" \
    -device virtio-net-pci,netdev=n0 \
    -device virtio-gpu-pci -device virtio-rng-pci -device virtio-keyboard-pci -display none \
    -monitor "unix:$SOCK,server=on,wait=off"; then
    die "QEMU không khởi động được (err=${QG_START_ERR:-?})"
fi
QEMU_PID="$QG_LAST_PID"
QEMU_PGID="$QG_LAST_PGID"
echo "# kt855: qemu_pid=$QEMU_PID qemu_pgid=$QEMU_PGID t_start_epoch=$T_START"

# ---- 1) boot markers (một tiến trình Python canh serial, mốc theo wall-clock host) ----------
"$PY" - "$SERIAL_LOG" "$T_START" "$QEMU_PID" "$BOOT_TIMEOUT" <<'PY' >"$LOGDIR/boot-markers.out" 2>"$LOGDIR/boot-markers.err"
import os
import re
import sys
import time

path, t0, pid, timeout_s = sys.argv[1], float(sys.argv[2]), int(sys.argv[3]), float(sys.argv[4])
markers = [
    ("desktop_gpu_input_open", r"# product term: desktop gpu=open input=open"),
    ("term_desktop_1", r"# term: desktop=1"),
    ("uigw_ready_heap", r"# \[UIGW\] ready heap=\d+/\d+"),
    ("ws_listen_8080", r"# \[UIGW\] ws listen port=8080 ok=1"),
    ("shell_prompt", r"(?m)^shell>"),
]
found = {}
deadline = time.time() + timeout_s
while time.time() < deadline:
    try:
        data = open(path, "rb").read().decode("latin1")
    except OSError:
        data = ""
    for name, pat in markers:
        if name in found:
            continue
        m = re.search(pat, data)
        if not m:
            continue
        line_start = data.rfind("\n", 0, m.start()) + 1
        line_end = data.find("\n", m.end())
        if line_end < 0:
            line_end = len(data)
        line = data[line_start:line_end].strip()
        # bỏ CR/COBS rác quanh dòng (nếu có) — giữ nguyên phần text marker
        line = line.replace("\r", "")
        found[name] = line
        print("# kt855: boot_marker name=%s elapsed_ms=%d line=%s"
              % (name, int((time.time() - t0) * 1000), line), flush=True)
    if len(found) == len(markers):
        break
    try:
        os.kill(pid, 0)
    except OSError:
        print("# kt855: boot_marker_fail qemu_exited=1", flush=True)
        sys.exit(1)
    time.sleep(0.02)
missing = [n for n, _ in markers if n not in found]
if missing:
    print("# kt855: boot_marker_fail missing=%s timeout_s=%.0f" % (",".join(missing), timeout_s), flush=True)
    sys.exit(1)
print("# kt855: boot_ready elapsed_ms=%d" % int((time.time() - t0) * 1000), flush=True)
PY
BOOT_RC=$?
cat "$LOGDIR/boot-markers.out"
if [ "$BOOT_RC" != 0 ]; then
    echo "# kt855-baseline.sh: boot markers FAIL rc=$BOOT_RC (xem $LOGDIR/boot-markers.err, serial=$SERIAL_LOG)"
    tail -20 "$SERIAL_LOG" | sed 's/^/# kt855 serial: /'
    exit 1
fi

READY_LINE="$(LC_ALL=C grep -a -E '^# \[UIGW\] ready heap=[0-9]+/[0-9]+' "$SERIAL_LOG" | head -1 | tr -d '\r')"
echo "# kt855: ready_line=\"$READY_LINE\""
echo "# kt855: boot_heap_used_cap=$(printf '%s' "$READY_LINE" | sed -n 's/.*heap=\([0-9]*\/[0-9]*\).*/\1/p')"
if [ -z "$READY_LINE" ]; then
    bad "không đọc được dòng ready heap từ serial"
fi

# ---- 2) idle CPU: 3 cửa sổ, chỉ PID QEMU của task này -------------------------------------
echo "# kt855: settle_s=$SETTLE_SECONDS (idle, không WS/relay/input)"
sleep "$SETTLE_SECONDS"

ring_snapshot() { # <label>
    local label="$1" out="$LOGDIR/ring-$1.out" err="$LOGDIR/ring-$1.err"
    if ! "$PY" "$HERE/kt855_ring.py" --sock "$SOCK" --out "$RING_BLOB" \
        --ring "$RING_HEX" --heads "$HEADS_HEX" --counts "$COUNTS_HEX" >"$out" 2>"$err"; then
        bad "ring snapshot $label FAIL (xem $err)"
        cat "$err" >&2
        return 1
    fi
    sed "s/^# kt855-ring:/# kt855: [ring $label] kt855-ring:/" "$out" | grep -v ' kt855-ring: rec '
    return 0
}

ring_snapshot pre
for w in $(seq 1 "$WINDOWS"); do
    T_W0="$(now_ts)"
    C0="$(cpu_time_seconds "$QEMU_PID")"
    sleep "$IDLE_SECONDS"
    T_W1="$(now_ts)"
    C1="$(cpu_time_seconds "$QEMU_PID")"
    if ! kill -0 "$QEMU_PID" 2>/dev/null; then
        bad "QEMU chết trong cửa sổ idle $w"
        break
    fi
    "$PY" - "$w" "$T_W0" "$T_W1" "$C0" "$C1" "$(foreign_qemu)" "$(loadavg1)" <<'PY'
import sys
w, t0, t1, c0, c1, foreign, load = sys.argv[1], float(sys.argv[2]), float(sys.argv[3]), sys.argv[4], sys.argv[5], sys.argv[6], sys.argv[7]
wall = t1 - t0
try:
    cpu = float(c1) - float(c0)
    pct = 100.0 * cpu / wall if wall > 0 else float("nan")
    print("# kt855: idle window=%s wall_s=%.3f cpu_s=%.2f cpu_pct=%.2f foreign_qemu=%s loadavg1=%s"
          % (w, wall, cpu, pct, foreign, load))
except ValueError:
    print("# kt855: idle window=%s wall_s=%.3f cpu_s=NA cpu_pct=NA foreign_qemu=%s loadavg1=%s"
          % (w, wall, foreign, load))
PY
    ring_snapshot "window$w"
done
echo "# kt855: ps_etime_cputime=$(ps -o etime=,time= -p "$QEMU_PID" 2>/dev/null | tr -s ' ' || echo NA)"

# ---- 2b) ring trace stitch: đếm bản ghi thật (syscall/ipc/sched) trong lúc idle ------------
# Mỗi mẫu stop→pmemsave→cont, nối bản ghi mới theo HEADS[0] (VM dừng ⇒ head/ring nhất quán).
# `CNode.Delete` (a=0x4, b=0x10000004) ứng với mỗi request `term.get` được termsrv xử lý
# (đầu termsrv_qemu.rs: Frame.Map … Frame.Unmap → CNode.Delete). Vòng chính gọi
# `poll_gateway` **2 lần**/lượt (`:2624` trước `SYS_RECV`, `:2662` sau `SYS_RECV`) ⇒ ước
# lượng poll_gateway/s = 2 × CNode.Delete/s. Đây là **suy từ trace**, không phải counter sản phẩm.
if [ "$STITCH_MS" -gt 0 ] 2>/dev/null; then
    if "$PY" "$HERE/kt855_ring.py" --sock "$SOCK" --out "$RING_BLOB" \
        --ring "$RING_HEX" --heads "$HEADS_HEX" --counts "$COUNTS_HEX" \
        --stitch-ms "$STITCH_MS" --interval-ms 10 \
        >"$LOGDIR/ring-stitch.out" 2>"$LOGDIR/ring-stitch.err"; then
        sed 's/^# kt855-ring:/# kt855: kt855-ring:/' "$LOGDIR/ring-stitch.out"
    else
        bad "ring stitch FAIL (xem $LOGDIR/ring-stitch.err)"
        tail -3 "$LOGDIR/ring-stitch.err" | sed 's/^/# kt855 ring-err: /'
    fi
fi

# ---- 3) latency action round-trip qua WS guest-direct -------------------------------------
LAT_RC=0
if ! kill -0 "$QEMU_PID" 2>/dev/null; then
    bad "QEMU không còn sống trước latency"
    LAT_RC=1
else
    TOKEN="$(ws_mint_token "$SOCK" "$SERIAL_LOG" agent 8000)" ||
        { bad "không mint được token Agent qua Local pairing (Alt+P)"; LAT_RC=1; }
    if [ "${LAT_RC:-1}" = 0 ]; then
    "$NODE" "$HERE/lib/kt855_latency.js" --url "ws://127.0.0.1:$HOSTPORT" \
        --token "$TOKEN" \
        --proto "$V2_ROOT/tools/vifast-uigw/web/proto.js" --iters "$LATENCY_N" \
        >"$DRIVER_OUT" 2>"$DRIVER_ERR"
    LAT_RC=$?
    cat "$DRIVER_OUT"
    if [ "$LAT_RC" != 0 ]; then
        bad "latency driver FAIL rc=$LAT_RC (xem $DRIVER_ERR)"
        tail -10 "$DRIVER_ERR" | sed 's/^/# kt855 latency-err: /'
    fi
    fi
fi

# Heap sau đợt action: marker `[UIGW] stats … heap=<used>/<cap>` (nếu guest in).
sleep 1
STATS_LINE="$(LC_ALL=C grep -a -E '^# \[UIGW\] stats audit=[0-9]+ seq=[0-9]+ heap=[0-9]+/[0-9]+' "$SERIAL_LOG" | tail -1 | tr -d '\r')"
echo "# kt855: stats_line_after_actions=\"${STATS_LINE:-<none>}\""
echo "# kt855: lease_none_markers=$(LC_ALL=C grep -a -c -E '# \[UIGW\] lease holder=none' "$SERIAL_LOG" 2>/dev/null || true)"

# ---- tổng kết -------------------------------------------------------------------------------
ALIVE=0
kill -0 "$QEMU_PID" 2>/dev/null && ALIVE=1
PANIC_N="$(LC_ALL=C grep -a -c -E 'PANIC|panicked' "$SERIAL_LOG" 2>/dev/null || true)"
echo "# kt855: qemu_alive_at_end=$ALIVE panic_markers=${PANIC_N:-0}"
echo "# kt855: end_local=$(date '+%Y-%m-%d %H:%M:%S %Z') end_utc=$(date -u '+%Y-%m-%dT%H:%M:%SZ') loadavg1_end=$(loadavg1) foreign_qemu_end=$(foreign_qemu)"
echo "# kt855: logdir=$LOGDIR"
if [ "$FAILS" -gt 0 ]; then
    echo "# kt855-baseline.sh: $FAILS mục FAIL"
    exit 1
fi
if [ "$LAT_RC" != 0 ] || [ "$ALIVE" != 1 ]; then
    echo "# kt855-baseline.sh: đo CHƯA đủ (lat_rc=$LAT_RC alive=$ALIVE)"
    exit 1
fi
echo "# kt855-baseline.sh: đo xong (không phải cổng; xem JOURNAL KT-855 để diễn giải/giới hạn)"
exit 0
