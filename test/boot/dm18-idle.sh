#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **KT-858** (`DM-18c`) — `dm18-idle.sh`: đo **idle** trên ảnh `product-desktop` (riscv64,
# QEMU `virt`, 1 hart, 128 MiB — cùng bộ cờ `kt855-baseline.sh`), **ngoài T2** (không thêm
# bước cổng, không nới ngưỡng cũ).
#
# Đo sau khi boot tới desktop + `/ws` + prompt và để yên `SETTLE_SECONDS`:
#   1. **CPU QEMU**: `WINDOWS` cửa sổ `IDLE_SECONDS` giây, `ps -o time=` của **đúng PID QEMU
#      của task này** (không `pkill`); Δcpu/Δwall ⇒ `cpu_pct`; kèm `loadavg1`, số QEMU lạ.
#   2. **`poll_gateway`/s trực tiếp**: đọc marker sản phẩm `# term: idle tick=<t> ticks=<dt>
#      polls=<dp> get_reqs=<dg> recv_timeouts=<dtm> turns=<dn>` (in mỗi 100 tick = 10 s bởi
#      `termsrv_qemu.rs`, 0 cấp phát). `polls` = số lần gọi `poll_gateway` trong cửa sổ;
#      `get_reqs` = số request `term.get` được phục vụ; `recv_timeouts` = số lần
#      `RecvTimeout` hết hạn. Rate = `count * 10 / ticks` (tick 100 ms từ `ClockRead`).
#      Đây là **counter sản phẩm trực tiếp** (thay cho ước lượng ring trace của KT-855).
#   3. **Bằng chứng chờ**: phải có `# term: get status=1 n=0` (END đầu — shell đã vào vòng đọc
#      `term.get`), `shell>`, `# [UIGW] ready heap=`, `# [UIGW] ws listen port=8080 ok=1`.
#
# Ngưỡng (biến môi trường; mặc định chốt theo số đo KT-858 — xem JOURNAL):
#   DM18_MAX_CPU_PCT (30)        — CPU QEMU trung vị 1 core (%). Baseline KT-858: ~95 %.
#   DM18_MAX_POLL_PER_S (12)     — `poll_gateway`/s. Sàn phần cứng-mềm là tick 10 Hz
#                                  (lease TTL/WS accept/`files` 5 tick/render thưa); baseline
#                                  KT-858: ~340/s từ trace (KT-845 lịch sử ~344–356/s).
#   DM18_MAX_GET_PER_S (1)       — request `term.get`/s khi idle (baseline ~170/s).
#   DM18_MAX_RECV_TIMEOUT_PER_S (15) — `RecvTimeout` hết hạn/s khi idle (10 Hz tick + dư).
# Không chạy `gate --fast` (T2 do Lead chạy); không thêm bước vào `bin/lib/steps_gate.sh`.
#
# Dùng:
#   bash test/boot/dm18-idle.sh
#   DM18_SKIP_BUILD=1 DM18_IMAGE=<ELF> DM18_FSUTIL=<fsutil> bash test/boot/dm18-idle.sh
#   bash test/boot/dm18-idle.sh --no-build --image <ELF> --logdir <dir>
# Biến: DM18_TARGET_DIR, DM18_IMAGE, DM18_FSUTIL, DM18_LOGDIR, DM18_SKIP_BUILD,
#       DM18_IDLE_SECONDS (10), DM18_WINDOWS (3), DM18_SETTLE_SECONDS (3),
#       DM18_BOOT_TIMEOUT (120), DM18_MAX_CPU_PCT (30), DM18_MAX_POLL_PER_S (12),
#       DM18_MAX_GET_PER_S (1), DM18_MAX_RECV_TIMEOUT_PER_S (15),
#       DM18_WAIT_FOREIGN_SECONDS (600).
# Exit: 0 = đo xong + đạt ngưỡng; 1 = đo xong nhưng có mục FAIL; 2 = dùng sai/thiếu công cụ;
#       3 = TỪ CHỐI ĐO (khoá máy đo do tiến trình khác giữ, hoặc QEMU lạ giữ máy quá lâu).
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=../../bin/lib/os-root.sh
. "$HERE/../../bin/lib/os-root.sh"
os_root_init "$HERE"
V2_ROOT="$OS_SRC"
REPO_ROOT="$OS_ROOT"
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin:$PATH"

TARGET="riscv64gc-unknown-none-elf"
TD="${DM18_TARGET_DIR:-${CARGO_TARGET_DIR:-$V2_ROOT/kernel/target}}"
case "$TD" in /*) ;; *) TD="$V2_ROOT/$TD" ;; esac
IMG_DIR="$TD/$TARGET/release"
IMAGE="${DM18_IMAGE:-$IMG_DIR/vifast-kbin-riscv64}"
FSUTIL="${DM18_FSUTIL:-$TD/release/vifast-fsutil}"
LOGDIR="${DM18_LOGDIR:-${V2_RUN_TMP:-${TMPDIR:-/tmp}}/dm18-idle}"
BUILD=1
[ "${DM18_SKIP_BUILD:-0}" = 1 ] && BUILD=0
IDLE_SECONDS="${DM18_IDLE_SECONDS:-10}"
WINDOWS="${DM18_WINDOWS:-3}"
SETTLE_SECONDS="${DM18_SETTLE_SECONDS:-3}"
BOOT_TIMEOUT="${DM18_BOOT_TIMEOUT:-120}"
MAX_CPU_PCT="${DM18_MAX_CPU_PCT:-30}"
MAX_POLL_PER_S="${DM18_MAX_POLL_PER_S:-12}"
MAX_GET_PER_S="${DM18_MAX_GET_PER_S:-1}"
MAX_TIMEOUT_PER_S="${DM18_MAX_RECV_TIMEOUT_PER_S:-15}"
WAIT_FOREIGN_SECONDS="${DM18_WAIT_FOREIGN_SECONDS:-600}"
GUEST_PORT=8080
QEMU=""
SBI=""
PY=""
QEMU_PID=""
HOSTPORT=""
SOCK=""
QG_INIT=0
TMP=""
FAILS=0
CHECKS=0
T_START=""

die() {
    echo "dm18-idle.sh: $*" >&2
    exit 2
}
bad() {
    FAILS=$((FAILS + 1))
    echo "# dm18: FAIL $*"
}
good() {
    CHECKS=$((CHECKS + 1))
    echo "# dm18: PASS $*"
}

usage() {
    sed -n '22,40p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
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

cpu_time_seconds() { # <pid> — tổng thời gian CPU đã dùng, parse `ps -o time=`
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

# Từ chối đo nếu máy đo đang có T2/soak của tiến trình khác giữ khoá.
# shellcheck source=/dev/null
. "$V2_ROOT/tools/measure-lock.sh"
if measure_lock_is_held && ! measure_lock_delegation_ok; then
    echo "# dm18-idle.sh: TỪ CHỐI ĐO — máy đo đang giữ khoá (T2/soak của Lead)" >&2
    exit 3
fi

TMP="$(mktemp -d "${TMPDIR:-/tmp}/dm18.XXXXXX")" || die "không tạo được thư mục tạm"
SOCK="$TMP/mon.sock"
SERIAL_LOG="$LOGDIR/serial.log"
DISK="$LOGDIR/disk.img"
rm -f "$SERIAL_LOG" "$DISK"
: >"$SERIAL_LOG"

echo "# dm18: start_local=$(date '+%Y-%m-%d %H:%M:%S %Z') start_utc=$(date -u '+%Y-%m-%dT%H:%M:%SZ')"
echo "# dm18: host_kernel=$(uname -srm) host_cpu=$(sysctl -n machdep.cpu.brand_string 2>/dev/null || echo unknown) host_ncpu=$(sysctl -n hw.ncpu 2>/dev/null || echo unknown) host_mem_bytes=$(sysctl -n hw.memsize 2>/dev/null || echo unknown)"
echo "# dm18: qemu=$("$QEMU" --version | head -1) python=$("$PY" --version 2>&1) rustc=$(rustc --version 2>/dev/null || echo n/a)"
echo "# dm18: git_head=$(git -C "$V2_ROOT" rev-parse HEAD 2>/dev/null || echo unknown) git_branch=$(git -C "$V2_ROOT" branch --show-current 2>/dev/null || echo unknown) git_status_lines=$(git -C "$V2_ROOT" status --porcelain 2>/dev/null | wc -l | tr -d ' ')"
git -C "$V2_ROOT" status --porcelain 2>/dev/null | sed 's/^/# dm18:   /'
echo "# dm18: loadavg1_start=$(loadavg1) foreign_qemu_start=$(foreign_qemu)"
echo "# dm18: thresholds max_cpu_pct=$MAX_CPU_PCT max_poll_per_s=$MAX_POLL_PER_S max_get_per_s=$MAX_GET_PER_S max_recv_timeout_per_s=$MAX_TIMEOUT_PER_S"

if [ "$BUILD" = 1 ]; then
    echo "# dm18: build ảnh product-desktop (TD=$TD) ..."
    (
        cd "$V2_ROOT" && cargo build --manifest-path kernel/Cargo.toml -p vifast-kbin-riscv64 \
            --bin vifast-kbin-riscv64 --target "$TARGET" --release --features product-desktop
    ) >"$LOGDIR/image-build.log" 2>&1 || die "build ảnh FAIL (xem $LOGDIR/image-build.log)"
fi
[ -x "$IMAGE" ] || die "không thấy ảnh $IMAGE"
if [ ! -x "$FSUTIL" ]; then
    echo "# dm18: build vifast-fsutil (TD=$TD) ..."
    (cd "$V2_ROOT" && CARGO_TARGET_DIR="$TD" cargo build --release -p vifast-fsutil) \
        >"$LOGDIR/fsutil-build.log" 2>&1 || die "build vifast-fsutil FAIL (xem $LOGDIR/fsutil-build.log)"
fi
[ -x "$FSUTIL" ] || die "không thấy vifast-fsutil: $FSUTIL"

IMG_SHA="$(sha256_of "$IMAGE")"
IMG_BUILD_LINE="$(LC_ALL=C grep -a -o -m1 -E '# build: algo=[0-9A-Za-z._-]+ inputs=[0-9a-f]+ dirty=[01]' "$IMAGE" 2>/dev/null || true)"
echo "# dm18: image=$IMAGE"
echo "# dm18: image_bytes=$(wc -c <"$IMAGE" | tr -d ' ') image_sha256=$IMG_SHA"
echo "# dm18: image_build_line=${IMG_BUILD_LINE:-<none>}"
# shellcheck source=/dev/null
. "$HERE/build-identity.sh"
if vbrev_image_identity "$IMAGE"; then
    echo "# dm18: image_identity ok algo=$VBREV_IMG_ALGO inputs=$VBREV_IMG_INPUTS dirty=$VBREV_IMG_DIRTY"
else
    echo "# dm18: image_identity FAIL reason=$VBREV_IMG_REASON"
fi

# Đĩa seed thật (đọc lại trước khi boot — không tin bước ghi).
printf 'ViFast desktop\n' >"$TMP/hello.txt"
printf 'real-notes-content' >"$TMP/notes.txt"
dd if=/dev/zero of="$DISK" bs=1024 count=4096 >/dev/null 2>&1 || die "không tạo được đĩa"
"$FSUTIL" mkfs "$DISK" >/dev/null || die "mkfs FAIL"
"$FSUTIL" put-file "$DISK" /hello.txt "$TMP/hello.txt" >/dev/null || die "put-file hello FAIL"
"$FSUTIL" put-file "$DISK" /notes.txt "$TMP/notes.txt" >/dev/null || die "put-file notes FAIL"
[ "$("$FSUTIL" get "$DISK" /hello.txt 2>/dev/null)" = "ViFast desktop" ] || die "seed đĩa đọc lại FAIL"

# Chờ QEMU lạ (nếu có) kết thúc — tuyệt đối không kill tiến trình người khác.
WAITED=0
while [ "$(foreign_qemu)" != 0 ] && [ "$WAITED" -lt "$WAIT_FOREIGN_SECONDS" ]; do
    [ "$WAITED" = 0 ] && echo "# dm18: cho QEMU khac ket thuc (foreign=$(foreign_qemu), toi da ${WAIT_FOREIGN_SECONDS}s)"
    sleep 5
    WAITED=$((WAITED + 5))
done
if [ "$(foreign_qemu)" != 0 ]; then
    echo "# dm18-idle.sh: TỪ CHỐI ĐO — QEMU lạ vẫn chạy sau ${WAIT_FOREIGN_SECONDS}s (foreign=$(foreign_qemu))" >&2
    exit 3
fi

HOSTPORT="$("$PY" -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1]); s.close()')" ||
    die "không lấy được cổng host trống"
echo "# dm18: hostfwd=127.0.0.1:$HOSTPORT->guest:$GUEST_PORT; serial=$SERIAL_LOG; monitor=$SOCK"

# shellcheck source=/dev/null
. "$HERE/qemu_guard.sh"
QG_DIR="$TMP"
QG_LOG="$LOGDIR/qemu_guard.log"
export QG_DIR QG_LOG
qg_init || die "qemu_guard: không khởi tạo được"
QG_INIT=1
qg_tmp "$SOCK"
trap cleanup EXIT INT TERM

echo "# dm18: qemu_cmd: $QEMU -machine virt,aia=none,aclint=on -bios $SBI -kernel $IMAGE -nographic -cpu rv64 -m 128M -smp 1 -no-reboot -drive file=$DISK,if=none,id=d0,format=raw -device virtio-blk-pci,drive=d0 -netdev user,id=n0,hostfwd=tcp:127.0.0.1:$HOSTPORT-:$GUEST_PORT -device virtio-net-pci,netdev=n0 -device virtio-gpu-pci -device virtio-rng-pci -device virtio-keyboard-pci -display none -monitor unix:$SOCK,server=on,wait=off"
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
echo "# dm18: qemu_pid=$QEMU_PID t_start_epoch=$T_START"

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
    ("term_get_end", r"(?m)^# term: get status=1 n=0$"),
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
        line = data[line_start:line_end].strip().replace("\r", "")
        found[name] = line
        print("# dm18: boot_marker name=%s elapsed_ms=%d line=%s"
              % (name, int((time.time() - t0) * 1000), line), flush=True)
    if len(found) == len(markers):
        break
    try:
        os.kill(pid, 0)
    except OSError:
        print("# dm18: boot_marker_fail qemu_exited=1", flush=True)
        sys.exit(1)
    time.sleep(0.02)
missing = [n for n, _ in markers if n not in found]
if missing:
    print("# dm18: boot_marker_fail missing=%s timeout_s=%.0f" % (",".join(missing), timeout_s), flush=True)
    sys.exit(1)
print("# dm18: boot_ready elapsed_ms=%d" % int((time.time() - t0) * 1000), flush=True)
PY
BOOT_RC=$?
cat "$LOGDIR/boot-markers.out"
if [ "$BOOT_RC" != 0 ]; then
    echo "# dm18-idle.sh: boot markers FAIL rc=$BOOT_RC (xem $LOGDIR/boot-markers.err, serial=$SERIAL_LOG)"
    tail -20 "$SERIAL_LOG" | sed 's/^/# dm18 serial: /'
    exit 1
fi
good "boot desktop+ws+shell+term.get(END) (marks=$LOGDIR/boot-markers.out)"

# Số marker `# term: idle` đã có trước cửa sổ đo (bỏ các cửa sổ boot/settle).
idle_marker_count() {
    LC_ALL=C grep -a -c -E '^# term: idle tick=[0-9]+ ' "$SERIAL_LOG" 2>/dev/null || true
}
MARK_BEFORE="$(idle_marker_count)"
echo "# dm18: settle_s=$SETTLE_SECONDS (idle, không WS/relay/input)"
sleep "$SETTLE_SECONDS"
# Marker in giữa lúc settle thuộc cửa sổ boot — tính là trước đo.
MARK_BEFORE="$(idle_marker_count)"

# ---- 2) idle CPU + marker counter: WINDOWS cửa sổ IDLE_SECONDS -----------------------------
WIN_CPU_PCT=""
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
    LINE="$("$PY" - "$w" "$T_W0" "$T_W1" "$C0" "$C1" "$(foreign_qemu)" "$(loadavg1)" "$(idle_marker_count)" <<'PY'
import sys
w, t0, t1, c0, c1, foreign, load, marks = sys.argv[1], float(sys.argv[2]), float(sys.argv[3]), sys.argv[4], sys.argv[5], sys.argv[6], sys.argv[7], sys.argv[8]
wall = t1 - t0
try:
    cpu = float(c1) - float(c0)
    pct = 100.0 * cpu / wall if wall > 0 else float("nan")
    print("# dm18: idle window=%s wall_s=%.3f cpu_s=%.2f cpu_pct=%.2f foreign_qemu=%s loadavg1=%s idle_markers_total=%s"
          % (w, wall, cpu, pct, foreign, load, marks))
    print(pct)
except ValueError:
    print("# dm18: idle window=%s wall_s=%.3f cpu_s=NA cpu_pct=NA foreign_qemu=%s loadavg1=%s idle_markers_total=%s"
          % (w, wall, foreign, load, marks))
    print("NA")
PY
)"
    echo "$LINE" | head -1
    PCT="$(echo "$LINE" | tail -1)"
    WIN_CPU_PCT="$WIN_CPU_PCT $PCT"
done

# ---- 3) parse marker `# term: idle` trong khoảng đo ----------------------------------------
MARK_OUT="$LOGDIR/idle-markers.out"
if ! "$PY" - "$SERIAL_LOG" "$MARK_BEFORE" "$MAX_POLL_PER_S" "$MAX_GET_PER_S" "$MAX_TIMEOUT_PER_S" >"$MARK_OUT" 2>"$LOGDIR/idle-markers.err" <<'PY'
import re
import sys

path, before, max_poll, max_get, max_to = sys.argv[1], int(sys.argv[2]), float(sys.argv[3]), float(sys.argv[4]), float(sys.argv[5])
pat = re.compile(
    rb"^# term: idle tick=(\d+) ticks=(\d+) polls=(\d+) get_reqs=(\d+) recv_timeouts=(\d+) turns=(\d+)\s*$",
    re.MULTILINE,
)
text = open(path, "rb").read()
rows = []
for m in pat.finditer(text):
    rows.append(tuple(int(x) for x in m.groups()))
after = rows[before:]
print("# dm18: idle_markers_total=%d before=%d in_measurement=%d" % (len(rows), before, len(after)))
if not after:
    print("# dm18: marker_fail không có marker '# term: idle' trong khoảng đo")
    sys.exit(3)
tot_t = sum(r[1] for r in after)
tot_p = sum(r[2] for r in after)
tot_g = sum(r[3] for r in after)
tot_to = sum(r[4] for r in after)
tot_turns = sum(r[5] for r in after)
if tot_t <= 0:
    print("# dm18: marker_fail tổng ticks <= 0")
    sys.exit(3)
polls_s = tot_p * 10.0 / tot_t
gets_s = tot_g * 10.0 / tot_t
to_s = tot_to * 10.0 / tot_t
turns_s = tot_turns * 10.0 / tot_t
for r in after:
    if r[1] > 0:
        print("# dm18: idle_marker tick=%d ticks=%d polls=%d get_reqs=%d recv_timeouts=%d turns=%d polls_per_s=%.2f"
              % (r[0], r[1], r[2], r[3], r[4], r[5], r[2] * 10.0 / r[1]))
print("# dm18: idle_window_total ticks=%d polls=%d get_reqs=%d recv_timeouts=%d turns=%d" % (tot_t, tot_p, tot_g, tot_to, tot_turns))
print("# dm18: idle_rates polls_per_s=%.2f get_reqs_per_s=%.2f recv_timeouts_per_s=%.2f turns_per_s=%.2f"
      % (polls_s, gets_s, to_s, turns_s))
rc = 0
if polls_s > max_poll:
    print("# dm18: FAIL polls_per_s=%.2f > %.2f" % (polls_s, max_poll))
    rc = 1
if gets_s > max_get:
    print("# dm18: FAIL get_reqs_per_s=%.2f > %.2f" % (gets_s, max_get))
    rc = 1
if to_s > max_to:
    print("# dm18: FAIL recv_timeouts_per_s=%.2f > %.2f" % (to_s, max_to))
    rc = 1
if rc == 0:
    print("# dm18: PASS idle_rates polls_per_s=%.2f get_reqs_per_s=%.2f recv_timeouts_per_s=%.2f" % (polls_s, gets_s, to_s))
sys.exit(rc)
PY
then
    cat "$MARK_OUT"
    bad "marker '# term: idle' thiếu/không đạt ngưỡng (xem $LOGDIR/idle-markers.err)"
    MARK_OK=0
else
    cat "$MARK_OUT"
    good "marker '# term: idle' trong khoảng đo"
    MARK_OK=1
fi

# ---- 4) CPU trung vị theo ngưỡng ----------------------------------------------------------
CPU_VERDICT="$("$PY" - "$MAX_CPU_PCT" $WIN_CPU_PCT <<'PY'
import sys
max_cpu = float(sys.argv[1])
vals = []
for s in sys.argv[2:]:
    try:
        vals.append(float(s))
    except ValueError:
        pass
if not vals:
    print("FAIL cpu=NA")
    sys.exit(1)
vals.sort()
med = vals[len(vals) // 2] if len(vals) % 2 == 1 else (vals[len(vals) // 2 - 1] + vals[len(vals) // 2]) / 2.0
print("# dm18: idle_cpu_median=%.2f values=%s max=%.2f" % (med, ",".join("%.2f" % v for v in vals), max_cpu))
if med > max_cpu:
    print("# dm18: FAIL idle_cpu_median=%.2f > %.2f" % (med, max_cpu))
    sys.exit(1)
print("# dm18: PASS idle_cpu_median=%.2f <= %.2f" % (med, max_cpu))
PY
)"
echo "$CPU_VERDICT"
if echo "$CPU_VERDICT" | grep -q '^# dm18: PASS'; then
    good "CPU idle trung vị <= ${MAX_CPU_PCT}%"
else
    bad "CPU idle trung vị > ${MAX_CPU_PCT}% hoặc NA"
fi

# ---- tổng kết -------------------------------------------------------------------------------
ALIVE=0
kill -0 "$QEMU_PID" 2>/dev/null && ALIVE=1
PANIC_N="$(LC_ALL=C grep -a -c -E 'PANIC|panicked' "$SERIAL_LOG" 2>/dev/null || true)"
[ "$ALIVE" = 1 ] && good "QEMU còn sống cuối cửa sổ đo" || bad "QEMU không còn sống cuối cửa sổ đo"
[ "${PANIC_N:-0}" = 0 ] && good "không có PANIC trên serial" || bad "có PANIC trên serial (n=$PANIC_N)"
echo "# dm18: end_local=$(date '+%Y-%m-%d %H:%M:%S %Z') end_utc=$(date -u '+%Y-%m-%dT%H:%M:%SZ') loadavg1_end=$(loadavg1) foreign_qemu_end=$(foreign_qemu)"
echo "# dm18: logdir=$LOGDIR"
if [ "$FAILS" -gt 0 ]; then
    echo "# dm18-idle.sh: $FAILS mục FAIL (đo xong, xem số ở trên)"
    exit 1
fi
echo "# dm18-idle.sh: đo xong + đạt ngưỡng (không phải cổng T2; ngoài T2)"
exit 0
