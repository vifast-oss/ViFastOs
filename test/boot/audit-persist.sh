#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **`KT-742` B2** — `audit-persist.sh`: bằng chứng **audit bền qua reboot** trên ảnh
# `product-desktop` (thiết kế `agent/JOURNAL/kt742-thiet-ke-20261218.md` §2–§3).
#
# # Phạm vi
#
# * **2 boot trên CÙNG MỘT ĐĨA** (`$LOGDIR/disk.img`): seed **một lần** trước boot 1
#   (`vifast-fsutil mkfs` + `/hello.txt` + `/notes.txt` thật — KT-835), boot 2 **không** seed lại. Đĩa là đĩa 4 MiB
#   gắn `virtio-blk-pci`; `fs_qemu` trong ảnh phục vụ đĩa đó qua `fs.vidl`.
# * **Boot 1**: chờ `# product term: desktop gpu=open input=open`, `# term: desktop=1`,
#   `# [UIGW] ready`, `shell>`; gửi `tab` (focus Files ⇒ `ensure_local_lease` ⇒ audit
#   `LeaseGranted` = record_seq 1), rồi `down` (chọn `notes` ⇒ `Invoke open` ⇒ audit
#   `Allowed` = record_seq 2) qua HMP monitor `sendkey`. Marker B3 phải in:
#   `# [UIGW] audit-durable seq=1 ok=1` và `... seq=2 ok=1`.
# * Trên host (không tin marker guest): `vifast-fsutil get "$DISK" /audit.log`; file chưa
#   có ⇒ check đỏ, **không abort**. Inline Python chỉ đọc **header 16 B** + `zlib.crc32`
#   (không parse payload), in `records=… seqs=… torn=…`.
# * **Boot 2** trên cùng đĩa: ready; **trước khi gõ phím** không được có marker
#   `audit-durable`; gửi `tab` ⇒ marker đầu tiên phải là `seq=3 ok=1` (không reset về 1/2);
#   đọc lại `/audit.log` trên host ⇒ `records=3 seqs=1,2,3 torn=0` (file lớn hơn boot 1).
#
# # 10 TAP checks (thiết kế §3.2)
#
#   1. boot1-ready                     kernel desktop open + `# [UIGW] ready` + `shell>`
#   2. boot1-tab-audit-durable-seq1    marker `# [UIGW] audit-durable seq=1 ok=1`
#   3. boot1-down-audit-durable-seq2   marker `seq=2 ok=1` xuất hiện **sau** seq 1
#   4. boot1-disk-2-records            host `fsutil get` + CRC: seq 1,2; `torn=0`
#   5. boot2-ready-same-disk           cùng đĩa, desktop ready
#   6. boot2-first-durable-is-seq3     trước phím không có `audit-durable`; marker đầu
#                                      tiên là `seq=3 ok=1` (không reset)
#   7. boot2-tab-audit-durable-seq3    marker `seq=3 ok=1` sau `tab`
#   8. boot2-disk-3-records            host CRC: seq 1,2,3; `torn=0`; file lớn hơn boot 1
#   9. durable-continuity              2 boot + 2 lần đọc đĩa: đúng 3 record, không trùng/hở
#  10. no-panic-both-boots             `desktop=1` và 0 `PANIC:` ở cả hai serial log
#
# # Vế đỏ-trước (ảnh `product-desktop` từ mã KT-831, chưa có B3)
#
#   Marker `audit-durable` và tệp `/audit.log` chưa tồn tại ⇒ checks 2,3,4,6,7,8,9 **đỏ**;
#   checks 1,5,10 xanh; exit != 0. Harness không nới check, không đổi kỳ vọng để xanh.
#   Mỗi lần chờ marker audit ≤ `KT742_AUDIT_TIMEOUT` (mặc định 20 s, trần 30 s); mỗi lần
#   chờ marker boot ≤ 30 s (tổng boot ≤ `KT742_BOOT_TIMEOUT`, mặc định 60 s).
#
# # Ràng buộc vận hành
#
#   * Chỉ **một QEMU** tại một thời điểm; chỉ kill đúng process group do `qemu_guard.sh`
#     của script này tạo (KHÔNG `pkill -f qemu-system`); không để QEMU mồ côi.
#   * Không sửa `bin/lib/`; không nối gate/check (B4). Không đụng log/binary của main.
#   * `-serial file:<log>` + `-monitor unix:<sock>,server=on,wait=off` (khuôn
#     `pmemsave-ring.sh`); mọi log dưới `KT742_LOGDIR`.
#
# Dùng:
#   bash test/boot/audit-persist.sh
#   KT742_SKIP_BUILD=1 KT742_IMAGE=<ảnh> KT742_FSUTIL=<fsutil> \
#       KT742_LOGDIR=/tmp/kt742-b2-red bash test/boot/audit-persist.sh
# Biến môi trường: KT742_SKIP_BUILD, KT742_IMAGE, KT742_FSUTIL, KT742_LOGDIR,
#   KT742_BOOT_TIMEOUT (giây, mặc định 60), KT742_AUDIT_TIMEOUT (giây, mặc định 20, trần 30).
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=../../bin/lib/os-root.sh
. "$HERE/../../bin/lib/os-root.sh"
os_root_init "$HERE"
V2_ROOT="$OS_SRC"
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin:$PATH"
TARGET="riscv64gc-unknown-none-elf"
TD="${CARGO_TARGET_DIR:-$V2_ROOT/kernel/target}"
IMAGE="${KT742_IMAGE:-$TD/$TARGET/release/vifast-kbin-riscv64}"
FSUTIL="${KT742_FSUTIL:-$TD/release/vifast-fsutil}"
LOGDIR="${KT742_LOGDIR:-${V2_RUN_TMP:-${TMPDIR:-/tmp}}/kt742-audit-persist}"
DISK="$LOGDIR/disk.img"
BOOT1_SERIAL="$LOGDIR/serial-boot1.log"
BOOT2_SERIAL="$LOGDIR/serial-boot2.log"
BOOT1_QEMU="$LOGDIR/qemu-boot1.log"
BOOT2_QEMU="$LOGDIR/qemu-boot2.log"
BOOT1_KEYS="$LOGDIR/keys-boot1.log"
BOOT2_KEYS="$LOGDIR/keys-boot2.log"
BOOT2_PREKEYS="$LOGDIR/serial-boot2-before-keys.log"
AUDIT1="$LOGDIR/audit-boot1.log"
AUDIT2="$LOGDIR/audit-boot2.log"
SOCK1="$LOGDIR/mon.$$.s1"
SOCK2="$LOGDIR/mon.$$.s2"
GUARD_LOG="$LOGDIR/qemu-guard.log"
BOOT_TIMEOUT="${KT742_BOOT_TIMEOUT:-60}"
AUDIT_TIMEOUT="${KT742_AUDIT_TIMEOUT:-20}"
CHECKS=0
FAILS=0
QEMU=""
SBI=""
PYTHON=""
QEMU_PID=""
QEMU_PGID=""
QG_INIT=0
T0=0

usage() {
    cat <<'USAGE'
Usage: bash test/boot/audit-persist.sh [--help]

KT-742 B2 — 2 QEMU boots on the SAME disk; 10 TAP checks for durable audit records.
  boot 1: wait desktop ready; sendkey tab (record_seq 1), down (record_seq 2); read
          /audit.log from the disk with vifast-fsutil (header 16 B + CRC32).
  boot 2: same disk (no re-seed); no audit-durable marker before keys; sendkey tab
          must produce first marker seq=3 ok=1; read /audit.log again.

Env:
  KT742_SKIP_BUILD=1     use existing image/fsutil (fail if missing)
  KT742_IMAGE            product-desktop kernel image (default: kernel/target/...)
  KT742_FSUTIL           vifast-fsutil binary (default: kernel/target/release/...)
  KT742_LOGDIR           log/disk directory (default: ${TMPDIR:-/tmp}/kt742-audit-persist)
  KT742_BOOT_TIMEOUT     seconds to wait for boot ready (default 60; per marker <= 30)
  KT742_AUDIT_TIMEOUT    seconds to wait for an audit-durable marker (default 20; max 30)

Exit: 0 = all 10 TAP checks ok; 1 = any check not ok / infrastructure failure.
USAGE
}

die() {
    echo "# audit-persist.sh: $*" >&2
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

report() { # <số> <0|1 xanh> <mô tả>
    if [ "$2" = 1 ]; then tap 0 "$3"; else tap 1 "$3"; fi
}

has() {
    LC_ALL=C grep -aq -- "$2" "$1" 2>/dev/null
}

has_re() {
    LC_ALL=C grep -aqE -- "$2" "$1" 2>/dev/null
}

find_tools() {
    QEMU="$(command -v qemu-system-riscv64 || true)"
    [ -n "$QEMU" ] || die "không có qemu-system-riscv64"
    PYTHON="$(command -v python3 || true)"
    [ -n "$PYTHON" ] || die "không có python3"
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
    if [ "${KT742_SKIP_BUILD:-0}" = 1 ]; then
        [ -f "$IMAGE" ] || die "KT742_SKIP_BUILD=1 nhưng không thấy ảnh: $IMAGE"
        return 0
    fi
    (cd "$V2_ROOT/kernel" &&
        cargo build -p vifast-kbin-riscv64 --target "$TARGET" --release \
            --features product-desktop) >"$LOGDIR/image-build.log" 2>&1 ||
        die "build ảnh product-desktop FAIL (xem $LOGDIR/image-build.log)"
    [ -f "$IMAGE" ] || die "không thấy ảnh sau build: $IMAGE"
}

build_fsutil() {
    [ -x "$FSUTIL" ] && return 0
    if [ "${KT742_SKIP_BUILD:-0}" = 1 ]; then
        die "KT742_SKIP_BUILD=1 nhưng không có vifast-fsutil: $FSUTIL"
    fi
    (cd "$V2_ROOT" && CARGO_TARGET_DIR="$TD" cargo build --release -p vifast-fsutil) \
        >"$LOGDIR/fsutil-build.log" 2>&1 ||
        die "build vifast-fsutil FAIL (xem $LOGDIR/fsutil-build.log)"
    [ -x "$FSUTIL" ] || die "không thấy vifast-fsutil sau build: $FSUTIL"
}

# Seed **một lần duy nhất** (gọi đúng một lần trước boot 1; boot 2 dùng lại chính đĩa này).
seed_disk() { # <disk>
    local disk="$1"
    printf 'ViFast desktop\n' >"$LOGDIR/hello.txt"
    printf 'notes' >"$LOGDIR/notes.txt"
    rm -f "$disk"
    dd if=/dev/zero of="$disk" bs=1024 count=4096 >/dev/null 2>&1 || return 1
    "$FSUTIL" mkfs "$disk" >/dev/null || return 1
    "$FSUTIL" put-file "$disk" /hello.txt "$LOGDIR/hello.txt" >/dev/null || return 1
    # KT-835: Files đọc `/` thật; boot 1 `down` chọn mục thứ 2 (`notes.txt`) ⇒ phải seed thật.
    "$FSUTIL" put-file "$disk" /notes.txt "$LOGDIR/notes.txt" >/dev/null || return 1
    # Đọc lại trên host trước khi boot (không tin bước ghi).
    [ "$("$FSUTIL" get "$disk" /hello.txt 2>/dev/null)" = "ViFast desktop" ] || return 1
    [ "$("$FSUTIL" get "$disk" /notes.txt 2>/dev/null)" = "notes" ] || return 1
}

# Gửi **một** phím đơn qua HMP monitor (`sendkey`) — phím ảo QEMU, không qua UART.
send_key() { # <sock> <tên phím> <log>
    "$PYTHON" - "$1" "$2" >>"$3" 2>&1 <<'PYEOF'
import socket
import sys
import time

sock_path, key = sys.argv[1], sys.argv[2]
end = time.monotonic() + 10.0
sock = None
while time.monotonic() < end:
    try:
        s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        s.settimeout(5.0)
        s.connect(sock_path)
        sock = s
        break
    except OSError:
        time.sleep(0.02)
if sock is None:
    sys.stderr.write("send_key: không nối được monitor %s\n" % sock_path)
    sys.exit(1)
try:
    buf = b""
    while b"(qemu)" not in buf:
        chunk = sock.recv(4096)
        if not chunk:
            sys.stderr.write("send_key: monitor đóng sớm (banner)\n")
            sys.exit(1)
        buf += chunk
    sock.sendall(("sendkey %s\n" % key).encode())
    resp = b""
    sock.settimeout(2.0)
    try:
        while b"(qemu)" not in resp:
            chunk = sock.recv(4096)
            if not chunk:
                break
            resp += chunk
    except socket.timeout:
        pass
    sock.close()
except OSError as exc:
    sys.stderr.write("send_key: lỗi monitor: %s\n" % exc)
    sys.exit(1)
if b"Error" in resp or b"unknown command" in resp:
    sys.stderr.write("send_key: HMP từ chối sendkey %s: %r\n" % (key, resp))
    sys.exit(1)
print("sendkey %s ok" % key)
PYEOF
}

wait_for_re() { # <log> <ERE> <giây> [pid] — hạn theo đồng hồ thực (SECONDS), không đếm vòng sleep
    local log="$1" pat="$2" secs="$3" pid="${4:-}" t_end=0
    case "$secs" in '' | *[!0-9]*) secs=1 ;; esac
    t_end=$((SECONDS + secs))
    while [ "$SECONDS" -lt "$t_end" ]; do
        if [ -f "$log" ] && has_re "$log" "$pat"; then
            return 0
        fi
        if [ -n "$pid" ] && ! kill -0 "$pid" 2>/dev/null; then
            return 1
        fi
        sleep 0.1
    done
    [ -f "$log" ] && has_re "$log" "$pat"
}

# Chờ đủ 4 marker boot (mỗi marker ≤30 s, tổng ≤ <total> s).
wait_boot_ready() { # <serial> <pid> <tổng giây>
    local log="$1" pid="$2" total="${3:-60}" t_end=$((SECONDS + 60)) pat rem
    case "$total" in '' | *[!0-9]*) total=60 ;; esac
    t_end=$((SECONDS + total))
    for pat in '^# product term: desktop gpu=open input=open$' \
        '^# term: desktop=1' \
        '^# \[UIGW\] ready' \
        '^shell>$'; do
        rem=$((t_end - SECONDS))
        [ "$rem" -gt 30 ] && rem=30
        [ "$rem" -lt 1 ] && rem=1
        wait_for_re "$log" "$pat" "$rem" "$pid" || return 1
    done
    return 0
}

start_boot() { # <tag> <serial> <qemu_log> <sock>
    local tag="$1" serial="$2" qlog="$3" sock="$4"
    rm -f "$sock" "$serial" "$qlog"
    if ! qg_start "$qlog" 1200 "$QEMU" -machine virt,aia=none,aclint=on -bios "$SBI" \
        -kernel "$IMAGE" -cpu rv64 -m 128M -smp 1 -no-reboot \
        -drive "file=$DISK,if=none,id=d0,format=raw" \
        -device virtio-blk-pci,drive=d0 \
        -netdev user,id=n0 -device virtio-net-pci,netdev=n0 \
        -device virtio-gpu-pci -device virtio-rng-pci -device virtio-keyboard-pci -display none \
        -serial "file:$serial" \
        -monitor "unix:$sock,server=on,wait=off"; then
        echo "# boot${tag}: qg_start FAIL (xem $qlog; err=${QG_START_ERR:-?})" >&2
        return 1
    fi
    QEMU_PID="$QG_LAST_PID"
    QEMU_PGID="$QG_LAST_PGID"
    echo "# boot${tag}: qemu pid=$QEMU_PID pgid=${QEMU_PGID:-?} serial=$serial monitor=$sock t=$((SECONDS - T0))s"
    return 0
}

# Chỉ dừng QEMU do chính script này khởi động (theo PGID của qemu_guard), không pkill -f.
stop_current_qemu() {
    if [ -n "${QEMU_PID:-}" ]; then
        if [ -n "${QEMU_PGID:-}" ]; then
            qg_kill_group "$QEMU_PGID"
        fi
        wait "$QEMU_PID" 2>/dev/null || true
        QEMU_PID=""
        QEMU_PGID=""
    fi
}

cleanup() {
    local rc=$?
    trap - EXIT INT TERM
    stop_current_qemu
    if [ "$QG_INIT" = 1 ]; then
        qg_cleanup 2>/dev/null || true
    fi
    exit "$rc"
}

read_audit_disk() { # <tag> <outfile>; trả 0 nếu `fsutil get /audit.log` thành công
    local tag="$1"
    local out="$2"
    local err="$LOGDIR/fsutil-get-$tag.err"
    rm -f "$out" "$err"
    if "$FSUTIL" get "$DISK" /audit.log >"$out" 2>"$err"; then
        return 0
    fi
    rm -f "$out"
    return 1
}

# Đọc tệp /audit.log: header 16 B + payload + CRC32; kiểm hash chuỗi KT-847 khi flags bit 1
# (không parse các trường payload khác).
# In: records=<n> seqs=<a,b> torn=<0|1> size=<bytes> (missing=1 nếu không có tệp).
parse_audit() { # <tệp audit>
    "$PYTHON" - "$1" <<'PYEOF'
import struct
import sys
import zlib
import hashlib

path = sys.argv[1]
try:
    with open(path, "rb") as fh:
        data = fh.read()
except OSError:
    print("records=0 seqs= torn=1 size=0 missing=1")
    sys.exit(0)

records = []
torn = 0
pos = 0
n = len(data)
prev_hash = b"\x00" * 32
while pos + 16 <= n:
    if data[pos:pos + 4] != b"VFAU" or data[pos + 4] != 1:
        torn = 1
        break
    plen = struct.unpack_from("<H", data, pos + 6)[0]
    seq = struct.unpack_from("<Q", data, pos + 8)[0]
    end = pos + 16 + plen
    if end + 4 > n:
        torn = 1
        break
    crc = zlib.crc32(data[pos:end]) & 0xFFFFFFFF
    stored = struct.unpack_from("<I", data, end)[0]
    if crc != stored:
        torn = 1
        break
    flags = data[pos + 5]
    payload = data[pos + 16:end]
    if flags & 0x02:
        if len(payload) < 32:
            torn = 1
            break
        fields = payload[:-32]
        stored_hash = payload[-32:]
        expected = hashlib.sha256(
            b"vifast-audit-chain-v1" + prev_hash + data[pos:pos + 16] + fields
        ).digest()
        if expected != stored_hash:
            torn = 1
            break
        prev_hash = stored_hash
    records.append(seq)
    pos = end + 4
if pos != n and not torn:
    torn = 1
print("records=%d seqs=%s torn=%d size=%d" % (
    len(records), ",".join(str(s) for s in records), torn, n))
PYEOF
}

field_of() { # <dòng parse> <tên trường>
    printf '%s\n' "$1" | sed -n "s/.*$2=\\([^ ]*\\).*/\\1/p"
}

first_line_no() { # <log> <ERE> -> số dòng đầu tiên khớp (rỗng nếu không có)
    LC_ALL=C grep -anE -- "$2" "$1" 2>/dev/null | head -1 | cut -d: -f1
}

durable_marker_seqs() { # <serial> -> các record_seq của marker ok=1, phân tách bằng dấu phẩy
    LC_ALL=C grep -aE '# \[UIGW\] audit-durable seq=[0-9]+ ok=1([[:space:]]|$)' "$1" 2>/dev/null |
        sed -n 's/.*# \[UIGW\] audit-durable seq=\([0-9][0-9]*\) ok=1.*/\1/p' |
        tr '\n' ',' | sed 's/,$//'
}

first_durable_line() { # <serial> -> dòng marker audit-durable đầu tiên (rỗng nếu không có)
    LC_ALL=C grep -aE 'audit-durable' "$1" 2>/dev/null | head -1
}

main() {
    case "${1:-}" in
        --help | -h)
            usage
            exit 0
            ;;
        "")
            ;;
        *)
            echo "audit-persist.sh: đối số lạ: $1" >&2
            usage >&2
            exit 2
            ;;
    esac
    case "$BOOT_TIMEOUT" in '' | *[!0-9]*) BOOT_TIMEOUT=60 ;; esac
    case "$AUDIT_TIMEOUT" in '' | *[!0-9]*) AUDIT_TIMEOUT=20 ;; esac
    [ "$AUDIT_TIMEOUT" -ge 1 ] || AUDIT_TIMEOUT=1
    [ "$AUDIT_TIMEOUT" -le 30 ] || AUDIT_TIMEOUT=30
    [ "$BOOT_TIMEOUT" -ge 1 ] || BOOT_TIMEOUT=60

    mkdir -p "$LOGDIR" || die "không tạo được $LOGDIR"
    find_tools
    build_image
    build_fsutil
    # Chỉ dọn các tệp của riêng logdir này (không đụng binary/log của main hay log khác).
    rm -f -- "$DISK" "$BOOT1_SERIAL" "$BOOT2_SERIAL" "$BOOT1_QEMU" "$BOOT2_QEMU" \
        "$BOOT1_KEYS" "$BOOT2_KEYS" "$BOOT2_PREKEYS" "$AUDIT1" "$AUDIT2" \
        "$LOGDIR/fsutil-get-boot1.err" "$LOGDIR/fsutil-get-boot2.err" "$GUARD_LOG" \
        "$SOCK1" "$SOCK2" 2>/dev/null
    # Seed MỘT lần; boot 2 dùng lại cùng đĩa (không gọi seed_disk lần nữa).
    seed_disk "$DISK" || die "seed đĩa bằng vifast-fsutil FAIL"
    echo "TAP version 13"
    T0=$SECONDS
    echo "# audit-persist.sh: image=$IMAGE"
    echo "# audit-persist.sh: fsutil=$FSUTIL logdir=$LOGDIR disk=$DISK (seed MỘT lần: hello.txt+notes.txt)"
    echo "# audit-persist.sh: boot_timeout=${BOOT_TIMEOUT}s (mỗi marker ≤30s) audit_timeout=${AUDIT_TIMEOUT}s"

    # shellcheck source=/dev/null
    . "$HERE/qemu_guard.sh"
    QG_LOG="$GUARD_LOG"
    qg_init || die "qemu_guard: không khởi tạo được"
    QG_INIT=1
    trap cleanup EXIT INT TERM
    qg_tmp "$SOCK1" "$SOCK2"

    local boot1_ready=0 boot2_ready=0 seq1_seen=0 seq2_seen=0 seq3_seen=0
    local prekeys_snap=0 prekeys_has_durable=1
    local d1_read_ok=0 d2_read_ok=0 d1_parse="" d2_parse=""
    local d1_records="" d1_seqs="" d1_torn="" d1_size=""
    local d2_records="" d2_seqs="" d2_torn="" d2_size=""

    # ============================================================ Boot 1
    if start_boot 1 "$BOOT1_SERIAL" "$BOOT1_QEMU" "$SOCK1"; then
        if wait_boot_ready "$BOOT1_SERIAL" "$QEMU_PID" "$BOOT_TIMEOUT"; then
            boot1_ready=1
        fi
        echo "# boot1: ready=$boot1_ready t=$((SECONDS - T0))s (serial=$BOOT1_SERIAL)"
        if [ "$boot1_ready" = 1 ]; then
            # tab → focus Files → select_file_node(hello) → ensure_local_lease → audit #1
            if send_key "$SOCK1" tab "$BOOT1_KEYS"; then
                echo "# boot1: sendkey tab ok"
            else
                echo "# boot1: sendkey tab FAIL (xem $BOOT1_KEYS)"
            fi
            wait_for_re "$BOOT1_SERIAL" 'desktop: focus panel=Files index=0$' 10 "$QEMU_PID" || true
            if wait_for_re "$BOOT1_SERIAL" \
                '# \[UIGW\] audit-durable seq=1 ok=1([[:space:]]|$)' "$AUDIT_TIMEOUT" "$QEMU_PID"; then
                seq1_seen=1
            fi
            echo "# boot1: audit-durable seq=1 ok=1 seen=$seq1_seen t=$((SECONDS - T0))s (chờ ≤${AUDIT_TIMEOUT}s)"
            # down → selection index 1 (notes) → Invoke open → audit #2
            if send_key "$SOCK1" down "$BOOT1_KEYS"; then
                echo "# boot1: sendkey down ok"
            else
                echo "# boot1: sendkey down FAIL (xem $BOOT1_KEYS)"
            fi
            wait_for_re "$BOOT1_SERIAL" 'desktop: select panel=Files index=1$' 10 "$QEMU_PID" || true
            if wait_for_re "$BOOT1_SERIAL" \
                '# \[UIGW\] audit-durable seq=2 ok=1([[:space:]]|$)' "$AUDIT_TIMEOUT" "$QEMU_PID"; then
                seq2_seen=1
            fi
            echo "# boot1: audit-durable seq=2 ok=1 seen=$seq2_seen t=$((SECONDS - T0))s (chờ ≤${AUDIT_TIMEOUT}s)"
        fi
        stop_current_qemu
        echo "# boot1: stopped t=$((SECONDS - T0))s"
    else
        echo "# boot1: QEMU không khởi động được (xem $BOOT1_QEMU)"
    fi
    # Đọc /audit.log trên host SAU khi QEMU boot 1 đã dừng (không tin marker guest).
    if read_audit_disk boot1 "$AUDIT1"; then d1_read_ok=1; fi
    d1_parse="$(parse_audit "$AUDIT1")"
    echo "# boot1 disk: get_ok=$d1_read_ok $d1_parse t=$((SECONDS - T0))s (tệp $AUDIT1)"
    echo "# boot1 disk: /hello.txt vẫn đọc được trên host: $("$FSUTIL" get "$DISK" /hello.txt 2>/dev/null | tr -d '\n')"

    # ============================================================ Boot 2 (cùng đĩa, KHÔNG seed lại)
    if start_boot 2 "$BOOT2_SERIAL" "$BOOT2_QEMU" "$SOCK2"; then
        if wait_boot_ready "$BOOT2_SERIAL" "$QEMU_PID" "$BOOT_TIMEOUT"; then
            boot2_ready=1
        fi
        echo "# boot2: ready=$boot2_ready t=$((SECONDS - T0))s (cùng đĩa $DISK, không seed lại; serial=$BOOT2_SERIAL)"
        if [ "$boot2_ready" = 1 ]; then
            # Chụp serial NGAY TRƯỚC khi gửi phím đầu tiên để kiểm check 6.
            sleep 0.5
            cp "$BOOT2_SERIAL" "$BOOT2_PREKEYS" 2>/dev/null || : >"$BOOT2_PREKEYS"
            prekeys_snap=1
            if has "$BOOT2_PREKEYS" 'audit-durable'; then
                prekeys_has_durable=1
            else
                prekeys_has_durable=0
            fi
            echo "# boot2: trước khi gõ phím audit-durable=$prekeys_has_durable (snapshot=$BOOT2_PREKEYS)"
            # tab → lại ensure_local_lease → audit bền #3 (không reset seq).
            if send_key "$SOCK2" tab "$BOOT2_KEYS"; then
                echo "# boot2: sendkey tab ok"
            else
                echo "# boot2: sendkey tab FAIL (xem $BOOT2_KEYS)"
            fi
            wait_for_re "$BOOT2_SERIAL" 'desktop: focus panel=Files index=0$' 10 "$QEMU_PID" || true
            if wait_for_re "$BOOT2_SERIAL" \
                '# \[UIGW\] audit-durable seq=3 ok=1([[:space:]]|$)' "$AUDIT_TIMEOUT" "$QEMU_PID"; then
                seq3_seen=1
            fi
            echo "# boot2: audit-durable seq=3 ok=1 seen=$seq3_seen t=$((SECONDS - T0))s (chờ ≤${AUDIT_TIMEOUT}s)"
        else
            # Không ready ⇒ không gửi phím; vẫn giữ serial để chẩn đoán.
            cp "$BOOT2_SERIAL" "$BOOT2_PREKEYS" 2>/dev/null || : >"$BOOT2_PREKEYS"
            echo "# boot2: không ready — không gửi phím (checks 5/6/7 đỏ)"
        fi
        stop_current_qemu
        echo "# boot2: stopped t=$((SECONDS - T0))s"
    else
        echo "# boot2: QEMU không khởi động được (xem $BOOT2_QEMU)"
        : >"$BOOT2_PREKEYS" 2>/dev/null || true
    fi
    if read_audit_disk boot2 "$AUDIT2"; then d2_read_ok=1; fi
    d2_parse="$(parse_audit "$AUDIT2")"
    echo "# boot2 disk: get_ok=$d2_read_ok $d2_parse t=$((SECONDS - T0))s (tệp $AUDIT2)"

    # ============================================================ Chấm 10 TAP checks
    d1_records="$(field_of "$d1_parse" records)"
    d1_seqs="$(field_of "$d1_parse" seqs)"
    d1_torn="$(field_of "$d1_parse" torn)"
    d1_size="$(field_of "$d1_parse" size)"
    d2_records="$(field_of "$d2_parse" records)"
    d2_seqs="$(field_of "$d2_parse" seqs)"
    d2_torn="$(field_of "$d2_parse" torn)"
    d2_size="$(field_of "$d2_parse" size)"
    [ -n "$d1_size" ] || d1_size=0
    [ -n "$d2_size" ] || d2_size=0
    case "$d1_size" in *[!0-9]*) d1_size=0 ;; esac
    case "$d2_size" in *[!0-9]*) d2_size=0 ;; esac

    local check1=0 check2=0 check3=0 check4=0 check5=0
    local check6=0 check7=0 check8=0 check9=0 check10=0
    local seq1_line="" seq2_line="" first_durable="" first_ok=0
    local m1_seqs="" m2_seqs=""
    local b1_desktop=0 b2_desktop=0 b1_panic=0 b2_panic=0

    # 1. boot1-ready
    if has_re "$BOOT1_SERIAL" '^# product term: desktop gpu=open input=open$' &&
        has_re "$BOOT1_SERIAL" '^# term: desktop=1' &&
        has_re "$BOOT1_SERIAL" '^# \[UIGW\] ready' &&
        has_re "$BOOT1_SERIAL" '^shell>$'; then
        check1=1
    fi
    echo "# check 1: boot1-ready=$check1 (serial=$BOOT1_SERIAL)"

    # 2. boot1-tab-audit-durable-seq1
    if has_re "$BOOT1_SERIAL" '# \[UIGW\] audit-durable seq=1 ok=1([[:space:]]|$)'; then
        check2=1
    fi
    echo "# check 2: seq1_marker=$check2 (wait_seen=$seq1_seen)"

    # 3. boot1-down-audit-durable-seq2 (sau seq 1)
    seq1_line="$(first_line_no "$BOOT1_SERIAL" '# \[UIGW\] audit-durable seq=1 ok=1([[:space:]]|$)')"
    seq2_line="$(first_line_no "$BOOT1_SERIAL" '# \[UIGW\] audit-durable seq=2 ok=1([[:space:]]|$)')"
    if [ -n "$seq1_line" ] && [ -n "$seq2_line" ] && [ "$seq1_line" -lt "$seq2_line" ]; then
        check3=1
    fi
    echo "# check 3: seq1_line=${seq1_line:-none} seq2_line=${seq2_line:-none} (wait_seen=$seq2_seen)"

    # 4. boot1-disk-2-records
    if [ "$d1_read_ok" = 1 ] && [ "$d1_records" = 2 ] && [ "$d1_seqs" = "1,2" ] && [ "$d1_torn" = 0 ]; then
        check4=1
    fi
    echo "# check 4: $d1_parse get_ok=$d1_read_ok"

    # 5. boot2-ready-same-disk
    if has_re "$BOOT2_SERIAL" '^# product term: desktop gpu=open input=open$' &&
        has_re "$BOOT2_SERIAL" '^# term: desktop=1' &&
        has_re "$BOOT2_SERIAL" '^# \[UIGW\] ready' &&
        has_re "$BOOT2_SERIAL" '^shell>$'; then
        check5=1
    fi
    echo "# check 5: boot2-ready=$check5 (serial=$BOOT2_SERIAL)"

    # 6. boot2-first-durable-is-seq3:
    #    (a) trước khi gõ phím: 0 marker audit-durable; (b) marker audit-durable ĐẦU TIÊN
    #    của boot 2 phải là seq=3 ok=1 (không reset về 1/2).
    first_durable="$(first_durable_line "$BOOT2_SERIAL")"
    if [ -n "$first_durable" ] && printf '%s\n' "$first_durable" |
        LC_ALL=C grep -aqE '# \[UIGW\] audit-durable seq=3 ok=1([[:space:]]|$)'; then
        first_ok=1
    fi
    if [ "$prekeys_snap" = 1 ] && [ "$prekeys_has_durable" = 0 ] && [ "$first_ok" = 1 ]; then
        check6=1
    fi
    echo "# check 6: prekeys_snap=$prekeys_snap prekeys_audit_durable=$prekeys_has_durable first_durable_is_seq3_ok1=$first_ok first='${first_durable:-none}'"

    # 7. boot2-tab-audit-durable-seq3
    if has_re "$BOOT2_SERIAL" '# \[UIGW\] audit-durable seq=3 ok=1([[:space:]]|$)'; then
        check7=1
    fi
    echo "# check 7: seq3_marker=$check7 (wait_seen=$seq3_seen)"

    # 8. boot2-disk-3-records (+ file lớn hơn boot 1)
    if [ "$d1_read_ok" = 1 ] && [ "$d2_read_ok" = 1 ] &&
        [ "$d2_records" = 3 ] && [ "$d2_seqs" = "1,2,3" ] && [ "$d2_torn" = 0 ] &&
        [ "$d2_size" -gt "$d1_size" ]; then
        check8=1
    fi
    echo "# check 8: $d2_parse get_ok=$d2_read_ok size_boot1=$d1_size size_boot2=$d2_size"

    # 9. durable-continuity: đối chiếu 2 boot + 2 lần đọc đĩa: đúng 1,2,3, không trùng/hở.
    m1_seqs="$(durable_marker_seqs "$BOOT1_SERIAL")"
    m2_seqs="$(durable_marker_seqs "$BOOT2_SERIAL")"
    if [ "$d1_read_ok" = 1 ] && [ "$d2_read_ok" = 1 ] &&
        [ "$d1_records" = 2 ] && [ "$d1_seqs" = "1,2" ] && [ "$d1_torn" = 0 ] &&
        [ "$d2_records" = 3 ] && [ "$d2_seqs" = "1,2,3" ] && [ "$d2_torn" = 0 ] &&
        [ "$m1_seqs" = "1,2" ] && [ "$m2_seqs" = "3" ]; then
        check9=1
    fi
    echo "# check 9: markers_boot1=[$m1_seqs] markers_boot2=[$m2_seqs] disk_boot1=[$d1_seqs] disk_boot2=[$d2_seqs]"

    # 10. no-panic-both-boots
    if has_re "$BOOT1_SERIAL" '^# term: desktop=1'; then b1_desktop=1; fi
    if has_re "$BOOT2_SERIAL" '^# term: desktop=1'; then b2_desktop=1; fi
    if has "$BOOT1_SERIAL" 'PANIC:'; then b1_panic=1; fi
    if has "$BOOT2_SERIAL" 'PANIC:'; then b2_panic=1; fi
    if [ "$b1_desktop" = 1 ] && [ "$b2_desktop" = 1 ] && [ "$b1_panic" = 0 ] && [ "$b2_panic" = 0 ]; then
        check10=1
    fi
    echo "# check 10: desktop_boot1=$b1_desktop desktop_boot2=$b2_desktop panic_boot1=$b1_panic panic_boot2=$b2_panic"

    report 1 "$check1" "boot1-ready"
    report 2 "$check2" "boot1-tab-audit-durable-seq1"
    report 3 "$check3" "boot1-down-audit-durable-seq2"
    report 4 "$check4" "boot1-disk-2-records"
    report 5 "$check5" "boot2-ready-same-disk"
    report 6 "$check6" "boot2-first-durable-is-seq3"
    report 7 "$check7" "boot2-tab-audit-durable-seq3"
    report 8 "$check8" "boot2-disk-3-records"
    report 9 "$check9" "durable-continuity"
    report 10 "$check10" "no-panic-both-boots"
    echo "1..$CHECKS"
    echo "# audit-persist.sh: elapsed t=$((SECONDS - T0))s"
    if [ "$FAILS" -gt 0 ]; then
        echo "# audit-persist.sh: $FAILS/$CHECKS ca đỏ — log: $LOGDIR (serial=$BOOT1_SERIAL,$BOOT2_SERIAL qemu=$BOOT1_QEMU,$BOOT2_QEMU)" >&2
        return 1
    fi
    echo "# audit-persist.sh: $CHECKS/$CHECKS ca xanh — log: $LOGDIR"
    return 0
}

main "$@"
exit $?
