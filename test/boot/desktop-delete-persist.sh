#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **`KT-835b`** — `desktop-delete-persist.sh`: harness **2 boot trên CÙNG MỘT ĐĨA** cho
# **xoá bền** trên panel Files thật của ảnh `product-desktop` (0 chạm `kernel/`/`spec/`,
# 0 code guest; chỉ harness).
#
# # Phạm vi trung thực
#
# * **Seed MỘT lần** trước boot 1 bằng `vifast-fsutil` (đĩa 4 MiB gắn `virtio-blk-pci`, FS
#   thật phục vụ qua `fs.vidl`): `/hello.txt` = `ViFast desktop\n`, `/notes.txt` = `notes`;
#   đọc lại host xác nhận trước khi boot.
# * **Boot 1**: QEMU `product-desktop` (`virtio-gpu-pci` + `virtio-keyboard-pci`,
#   `-display none`, monitor unix socket, `-serial file:`). Chờ `# term: desktop=1`,
#   `# [UIGW] ready heap=`, `shell>`. Gửi phím vật lý qua HMP monitor (`sendkey`):
#     `tab`  → focus panel Files (`desktop: focus panel=Files index=0`)
#     `down` → chọn mục 1 = `notes.txt` (`desktop: select panel=Files index=1`)
#     `ret`  → mở Confirm (`desktop: confirm=open panel=Files index=1`)
#     `ret`  → chấp nhận Confirm (`desktop: confirm=ok panel=Files index=1`) → gateway
#              Invoke delete (Policy local Allow) → `ServiceDesktopFs::delete_root`
#              (`unlink` + `sync`) → `audit-durable seq=3 ok=1` sau dòng confirm=ok.
#   Dừng QEMU sạch qua `qemu_guard.sh` (`qg_kill_group`) rồi **mới** đọc đĩa bằng host.
# * **Đối chiếu host sau khi tắt QEMU** (ground truth, không tin marker guest):
#   `vifast-fsutil get <disk> /notes.txt` phải **không còn**; `/hello.txt` còn đúng nội
#   dung (`ViFast desktop`); `/audit.log` đọc bằng `fsutil get` + parser header/CRC/hash
#   (khuôn `audit-persist.sh`): `records=3 seqs=1,2,3 torn=0`.
# * **Boot 2** trên cùng đĩa (KHÔNG seed lại): ready + `# [UIGW] audit-recover
#   records=3 torn=0 corrupt=0`; `tab` focus Files, `down` **không** đổi sang index 1
#   (panel chỉ còn `hello.txt` — chứng minh `/notes.txt` không trở lại); `tab` sinh
#   `audit-durable seq=4 ok=1` (audit liền mạch); dừng QEMU rồi đọc đĩa lần cuối:
#   `/notes.txt` vẫn mất, `/hello.txt` còn nguyên, `/audit.log` `records=4
#   seqs=1,2,3,4 torn=0`.
# * 0 `PANIC:` ở cả hai serial; desktop=1 + QEMU sống tới khi harness tự dừng.
#
# # 18 TAP checks
#
#   1. seed-disk-readback-hello-notes      host `fsutil get` hello+notes đúng trước boot
#   2. boot1-desktop-ready                 `# product term: desktop gpu=open input=open`,
#                                          `# term: desktop=1`, `ready heap=`, `shell>`
#   3. boot1-tab-focus-files               sendkey tab → `focus panel=Files index=0`
#   4. boot1-down-select-notes             sendkey down → `select panel=Files index=1`
#   5. boot1-ret-confirm-open              sendkey ret → `confirm=open panel=Files index=1`
#   6. boot1-ret-confirm-ok-audit-durable  sendkey ret → `confirm=ok panel=Files index=1`
#                                          rồi `# [UIGW] audit-durable seq=3 ok=1` (sau nó)
#   7. boot1-host-notes-deleted            sau khi tắt QEMU: `fsutil get /notes.txt` FAIL
#   8. boot1-host-hello-intact             `fsutil get /hello.txt` = `ViFast desktop`
#   9. boot1-audit-log-valid               `fsutil get /audit.log` + CRC/hash chain:
#                                          records=3 seqs=1,2,3 torn=0
#  10. boot2-ready-same-disk               cùng đĩa: desktop=1 + ready heap + shell>
#  11. boot2-audit-recover-clean           `# [UIGW] audit-recover records=3 torn=0 corrupt=0`
#  12. boot2-tab-focus-files               sendkey tab → `focus panel=Files index=0`
#  13. boot2-panel-first-item-hello        sendkey ret → `confirm=open panel=Files index=0`
#                                          rồi esc → `confirm=cancel panel=Files index=0`
#                                          (panel có đúng mục đầu = hello.txt; không rỗng)
#  14. boot2-down-no-second-item           sendkey down + khoảng lặng: KHÔNG có
#                                          `desktop: select panel=Files index=1` (chỉ 1 mục)
#  15. boot2-audit-seq4-durable            `audit-durable seq=4 ok=1` + host audit
#                                          records=4 seqs=1,2,3,4 torn=0
#  16. boot2-host-notes-still-gone         sau khi tắt QEMU: `/notes.txt` vẫn FAIL
#  17. boot2-host-hello-intact             `/hello.txt` vẫn = `ViFast desktop`
#  18. no-panic-both-boots                 desktop=1 + 0 `PANIC:` + QEMU sống (harness tự
#                                          dừng) ở cả 2 boot
#
# # Vế đỏ trên ảnh TRƯỚC KT-835 (`75639612`, chưa có Files thật)
#
#   Panel Files còn fixture RAM (`hello.txt`/`notes.txt`), xoá chỉ bỏ node fixture; đĩa
#   không đổi ⇒ check 7 (notes còn trên đĩa), check 14 (boot 2 `down` vẫn chọn được index
#   1), check 15 (audit boot 2 có thêm record seq 5 do `open` fixture notes), check 16
#   (notes vẫn còn sau boot 2) **đỏ**; các check còn lại xanh. Harness không nới check,
#   không đổi kỳ vọng để xanh.
#
# # Ràng buộc vận hành
#
#   * Chỉ **một QEMU** tại một thời điểm; chỉ kill đúng process group do `qemu_guard.sh`
#     của script này tạo (KHÔNG `pkill -f qemu-system`); không để QEMU mồ côi.
#   * Không sửa `bin/lib/`, `spec/`, `kernel/`, `user/`; không nối gate/check (Lead gắn T2).
#   * Mọi log/đĩa nằm dưới `KT835B_LOGDIR`; không đọc raw disk khi VM đang chạy.
#
# Dùng:
#   bash test/boot/desktop-delete-persist.sh
#   KT835B_SKIP_BUILD=1 KT835B_IMAGE=<ảnh> KT835B_FSUTIL=<fsutil> \
#       KT835B_LOGDIR=/tmp/kt835b-red bash test/boot/desktop-delete-persist.sh
# Biến môi trường: KT835B_SKIP_BUILD, KT835B_IMAGE, KT835B_FSUTIL, KT835B_LOGDIR,
#   KT835B_BOOT_TIMEOUT (giây, mặc định 60), KT835B_AUDIT_TIMEOUT (giây, mặc định 20,
#   trần 30), KT835B_QUIET_DS (0,1 s khoảng lặng kiểm "không mục 2", mặc định 20 = 2 s).
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=../../bin/lib/os-root.sh
. "$HERE/../../bin/lib/os-root.sh"
os_root_init "$HERE"
V2_ROOT="$OS_SRC"
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin:$PATH"
TARGET="riscv64gc-unknown-none-elf"
TD="${CARGO_TARGET_DIR:-$V2_ROOT/kernel/target}"
IMAGE="${KT835B_IMAGE:-$TD/$TARGET/release/vifast-kbin-riscv64}"
FSUTIL="${KT835B_FSUTIL:-$TD/release/vifast-fsutil}"
LOGDIR="${KT835B_LOGDIR:-${V2_RUN_TMP:-${TMPDIR:-/tmp}}/kt835b-delete-persist}"
DISK="$LOGDIR/disk.img"
BOOT1_SERIAL="$LOGDIR/serial-boot1.log"
BOOT2_SERIAL="$LOGDIR/serial-boot2.log"
BOOT1_QEMU="$LOGDIR/qemu-boot1.log"
BOOT2_QEMU="$LOGDIR/qemu-boot2.log"
BOOT1_KEYS="$LOGDIR/keys-boot1.log"
BOOT2_KEYS="$LOGDIR/keys-boot2.log"
BOOT2_QUIET_SNAP="$LOGDIR/serial-boot2-after-down.log"
AUDIT1="$LOGDIR/audit-boot1.log"
AUDIT2="$LOGDIR/audit-boot2.log"
SOCK1="$LOGDIR/mon.$$.s1"
SOCK2="$LOGDIR/mon.$$.s2"
GUARD_LOG="$LOGDIR/qemu-guard.log"
BOOT_TIMEOUT="${KT835B_BOOT_TIMEOUT:-60}"
AUDIT_TIMEOUT="${KT835B_AUDIT_TIMEOUT:-20}"
QUIET_DS="${KT835B_QUIET_DS:-20}"
TOTAL_CHECKS=18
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
Usage: bash test/boot/desktop-delete-persist.sh [--help]

KT-835b — 2 QEMU boots on the SAME disk; 18 TAP checks for durable delete on real Files.
  seed:   /hello.txt ("ViFast desktop\n") + /notes.txt ("notes") by vifast-fsutil; read back.
  boot 1: desktop ready; sendkey tab, down, ret, ret → confirm=ok Files index=1 (delete via
          gateway → unlink+sync) + audit-durable seq=3; stop QEMU; host check notes gone,
          hello intact, /audit.log records=3 seqs=1,2,3 torn=0.
  boot 2: same disk (no re-seed); audit-recover records=3 torn=0 corrupt=0; tab focus Files;
          ret/esc opens+cancels Confirm at index 0 (hello.txt); down selects nothing (only
          one item); audit-durable seq=4; stop QEMU; host check notes still gone, hello
          intact, /audit.log records=4 seqs=1,2,3,4 torn=0.

Env:
  KT835B_SKIP_BUILD=1     use existing image/fsutil (fail if missing)
  KT835B_IMAGE            product-desktop kernel image (default: kernel/target/...)
  KT835B_FSUTIL           vifast-fsutil binary (default: kernel/target/release/...)
  KT835B_LOGDIR           log/disk directory (default: ${TMPDIR:-/tmp}/kt835b-delete-persist)
  KT835B_BOOT_TIMEOUT     seconds to wait for boot ready (default 60; per marker <= 30)
  KT835B_AUDIT_TIMEOUT    seconds to wait for an audit-durable marker (default 20; max 30)
  KT835B_QUIET_DS         deciseconds of quiet after boot-2 down (default 20 = 2 s)

Exit: 0 = all 18 TAP checks ok; 1 = any check not ok / infrastructure failure.
USAGE
}

die() {
    echo "# desktop-delete-persist.sh: $*" >&2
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
        1) echo "seed-disk-readback-hello-notes" ;;
        2) echo "boot1-desktop-ready" ;;
        3) echo "boot1-tab-focus-files" ;;
        4) echo "boot1-down-select-notes" ;;
        5) echo "boot1-ret-confirm-open" ;;
        6) echo "boot1-ret-confirm-ok-audit-durable" ;;
        7) echo "boot1-host-notes-deleted" ;;
        8) echo "boot1-host-hello-intact" ;;
        9) echo "boot1-audit-log-valid" ;;
        10) echo "boot2-ready-same-disk" ;;
        11) echo "boot2-audit-recover-clean" ;;
        12) echo "boot2-tab-focus-files" ;;
        13) echo "boot2-panel-first-item-hello" ;;
        14) echo "boot2-down-no-second-item" ;;
        15) echo "boot2-audit-seq4-durable" ;;
        16) echo "boot2-host-notes-still-gone" ;;
        17) echo "boot2-host-hello-intact" ;;
        18) echo "no-panic-both-boots" ;;
        *) echo "check-$1" ;;
    esac
}

report() { # <số check> <0|1 xanh>
    if [ "$2" = 1 ]; then
        tap 0 "$(check_desc "$1")"
    else
        tap 1 "$(check_desc "$1")"
    fi
}

has() {
    LC_ALL=C grep -aq -- "$2" "$1" 2>/dev/null
}

has_re() {
    LC_ALL=C grep -aqE -- "$2" "$1" 2>/dev/null
}

first_line_no() { # <log> <ERE> -> số dòng khớp đầu tiên (rỗng nếu không có)
    LC_ALL=C grep -anE -- "$2" "$1" 2>/dev/null | head -1 | cut -d: -f1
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
    if [ "${KT835B_SKIP_BUILD:-0}" = 1 ]; then
        [ -f "$IMAGE" ] || die "KT835B_SKIP_BUILD=1 nhưng không thấy ảnh: $IMAGE"
        return 0
    fi
    (cd "$V2_ROOT/kernel" &&
        cargo build -p vifast-kbin-riscv64 --target "$TARGET" --release \
            --features product-desktop) >"$LOGDIR/image-build.log" 2>&1 ||
        die "build ảnh product-desktop FAIL (xem $LOGDIR/image-build.log)"
    [ -f "$IMAGE" ] || die "không thấy ảnh sau build: $IMAGE"
}

build_fsutil() {
    if [ "${KT835B_SKIP_BUILD:-0}" = 1 ]; then
        [ -x "$FSUTIL" ] || die "KT835B_SKIP_BUILD=1 nhưng không có vifast-fsutil: $FSUTIL"
        return 0
    fi
    [ -x "$FSUTIL" ] && return 0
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
    "$FSUTIL" put-file "$disk" /notes.txt "$LOGDIR/notes.txt" >/dev/null || return 1
    # Đọc lại trên host trước khi boot (không tin bước ghi).
    [ "$("$FSUTIL" get "$disk" /hello.txt 2>/dev/null)" = "ViFast desktop" ] || return 1
    [ "$("$FSUTIL" get "$disk" /notes.txt 2>/dev/null)" = "notes" ] || return 1
    return 0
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

wait_for_re() { # <log> <ERE> <giây> [pid] — hạn theo đồng hồ thực (SECONDS)
    local log="$1" pat="$2" secs="$3" pid="${4:-}" t_end=0
    case "$secs" in '' | *[!0-9]*) secs=1 ;; esac
    t_end=$((SECONDS + secs))
    while [ "$SECONDS" -lt "$t_end" ]; do
        if [ -f "$log" ] && has_re "$log" "$pat"; then
            return 0
        fi
        if [ -n "$pid" ] && ! kill -0 "$pid" 2>/dev/null; then
            [ -f "$log" ] && has_re "$log" "$pat"
            return $?
        fi
        sleep 0.1
    done
    [ -f "$log" ] && has_re "$log" "$pat"
}

# Chờ đủ 4 marker boot (mỗi marker ≤30 s, tổng ≤ <total> s).
wait_boot_ready() { # <serial> <pid> <tổng giây>
    local log="$1" pid="$2" total="${3:-60}" t_end=0 pat rem
    case "$total" in '' | *[!0-9]*) total=60 ;; esac
    t_end=$((SECONDS + total))
    for pat in '^# product term: desktop gpu=open input=open$' \
        '^# term: desktop=1' \
        '^# \[UIGW\] ready heap=[0-9]+/[0-9]+' \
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

# Đọc tệp /audit.log: header 16 B + payload + CRC32; kiểm hash chuỗi khi flags bit 1
# (khuôn `audit-persist.sh`, không parse các trường payload khác).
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

main() {
    case "${1:-}" in
        --help | -h)
            usage
            exit 0
            ;;
        "")
            ;;
        *)
            echo "desktop-delete-persist.sh: đối số lạ: $1" >&2
            usage >&2
            exit 2
            ;;
    esac
    case "$BOOT_TIMEOUT" in '' | *[!0-9]*) BOOT_TIMEOUT=60 ;; esac
    case "$AUDIT_TIMEOUT" in '' | *[!0-9]*) AUDIT_TIMEOUT=20 ;; esac
    [ "$AUDIT_TIMEOUT" -ge 1 ] || AUDIT_TIMEOUT=1
    [ "$AUDIT_TIMEOUT" -le 30 ] || AUDIT_TIMEOUT=30
    [ "$BOOT_TIMEOUT" -ge 1 ] || BOOT_TIMEOUT=60
    case "$QUIET_DS" in '' | *[!0-9]*) QUIET_DS=20 ;; esac

    mkdir -p "$LOGDIR" || die "không tạo được $LOGDIR"
    find_tools
    build_image
    build_fsutil
    # Chỉ dọn các tệp của riêng logdir này (không đụng binary/log của cây khác).
    rm -f -- "$DISK" "$BOOT1_SERIAL" "$BOOT2_SERIAL" "$BOOT1_QEMU" "$BOOT2_QEMU" \
        "$BOOT1_KEYS" "$BOOT2_KEYS" "$BOOT2_QUIET_SNAP" "$AUDIT1" "$AUDIT2" \
        "$LOGDIR/fsutil-get-boot1.err" "$LOGDIR/fsutil-get-boot2.err" "$GUARD_LOG" \
        "$SOCK1" "$SOCK2" 2>/dev/null
    echo "TAP version 13"
    T0=$SECONDS
    echo "# desktop-delete-persist.sh: image=$IMAGE"
    echo "# desktop-delete-persist.sh: fsutil=$FSUTIL logdir=$LOGDIR disk=$DISK"
    echo "# desktop-delete-persist.sh: boot_timeout=${BOOT_TIMEOUT}s audit_timeout=${AUDIT_TIMEOUT}s quiet=$((QUIET_DS / 10)).$((QUIET_DS % 10))s"
    echo "# desktop-delete-persist.sh: seed MỘT lần: /hello.txt + /notes.txt; 2 boot cùng đĩa"

    # ============================================================ Seed (check 1)
    local seed_ok=0
    if seed_disk "$DISK"; then seed_ok=1; fi
    echo "# check 1: seed_ok=$seed_ok disk=$DISK"
    report 1 "$seed_ok"
    if [ "$seed_ok" != 1 ]; then
        local n
        n=2
        while [ "$n" -le "$TOTAL_CHECKS" ]; do
            echo "# check $n: bỏ qua — seed đĩa FAIL"
            report "$n" 0
            n=$((n + 1))
        done
        echo "1..$CHECKS"
        echo "# desktop-delete-persist.sh: seed FAIL — log: $LOGDIR" >&2
        return 1
    fi

    # shellcheck source=/dev/null
    . "$HERE/qemu_guard.sh"
    QG_LOG="$GUARD_LOG"
    qg_init || die "qemu_guard: không khởi tạo được"
    QG_INIT=1
    trap cleanup EXIT INT TERM
    qg_tmp "$SOCK1" "$SOCK2"

    local boot1_ready=0 boot2_ready=0
    local focus1=0 sel1=0 open1=0 ok1=0 dur3_after=0 dur3_seen=0
    local dur4_seen=0 dur4_after=0
    local focus2=0 open0=0 cancel0=0 no_second=0
    local b1_alive=0 b2_alive=0
    local host1_notes_gone=0 host1_hello_ok=0 host2_notes_gone=0 host2_hello_ok=0
    local d1_read_ok=0 d2_read_ok=0 d1_parse="" d2_parse=""
    local d1_records="" d1_seqs="" d1_torn="" d2_records="" d2_seqs="" d2_torn=""
    local ok_line="" dur3_line="" dur4_line="" focus2_line=""

    # ============================================================ Boot 1
    if start_boot 1 "$BOOT1_SERIAL" "$BOOT1_QEMU" "$SOCK1"; then
        if wait_boot_ready "$BOOT1_SERIAL" "$QEMU_PID" "$BOOT_TIMEOUT"; then
            boot1_ready=1
        fi
        echo "# boot1: ready=$boot1_ready t=$((SECONDS - T0))s (serial=$BOOT1_SERIAL)"
        if [ "$boot1_ready" = 1 ]; then
            # tab → focus Files index 0
            if send_key "$SOCK1" tab "$BOOT1_KEYS"; then
                echo "# boot1: sendkey tab ok"
            else
                echo "# boot1: sendkey tab FAIL (xem $BOOT1_KEYS)"
            fi
            if wait_for_re "$BOOT1_SERIAL" 'desktop: focus panel=Files index=0$' 10 "$QEMU_PID"; then
                focus1=1
            fi
            echo "# boot1: focus_files=$focus1 t=$((SECONDS - T0))s"
            # down → chọn mục 1 = notes.txt (sorted: hello.txt, notes.txt)
            if send_key "$SOCK1" down "$BOOT1_KEYS"; then
                echo "# boot1: sendkey down ok"
            else
                echo "# boot1: sendkey down FAIL (xem $BOOT1_KEYS)"
            fi
            if wait_for_re "$BOOT1_SERIAL" 'desktop: select panel=Files index=1$' 10 "$QEMU_PID"; then
                sel1=1
            fi
            echo "# boot1: select_index1=$sel1 t=$((SECONDS - T0))s"
            # ret → mở Confirm
            if send_key "$SOCK1" ret "$BOOT1_KEYS"; then
                echo "# boot1: sendkey ret (open) ok"
            else
                echo "# boot1: sendkey ret (open) FAIL (xem $BOOT1_KEYS)"
            fi
            if wait_for_re "$BOOT1_SERIAL" 'desktop: confirm=open panel=Files index=1$' 10 "$QEMU_PID"; then
                open1=1
            fi
            echo "# boot1: confirm_open=$open1 t=$((SECONDS - T0))s"
            # ret → chấp nhận Confirm → xoá qua gateway (unlink+sync) → audit-durable seq=3
            if send_key "$SOCK1" ret "$BOOT1_KEYS"; then
                echo "# boot1: sendkey ret (confirm) ok"
            else
                echo "# boot1: sendkey ret (confirm) FAIL (xem $BOOT1_KEYS)"
            fi
            if wait_for_re "$BOOT1_SERIAL" 'desktop: confirm=ok panel=Files index=1$' 10 "$QEMU_PID"; then
                ok1=1
            fi
            if wait_for_re "$BOOT1_SERIAL" \
                '# \[UIGW\] audit-durable seq=3 ok=1([[:space:]]|$)' "$AUDIT_TIMEOUT" "$QEMU_PID"; then
                dur3_seen=1
            fi
            echo "# boot1: confirm_ok=$ok1 audit_durable_seq3_seen=$dur3_seen t=$((SECONDS - T0))s (chờ ≤${AUDIT_TIMEOUT}s)"
            ok_line="$(first_line_no "$BOOT1_SERIAL" 'desktop: confirm=ok panel=Files index=1$')"
            dur3_line="$(first_line_no "$BOOT1_SERIAL" '# \[UIGW\] audit-durable seq=3 ok=1([[:space:]]|$)')"
            if [ -n "$ok_line" ] && [ -n "$dur3_line" ] && [ "$ok_line" -lt "$dur3_line" ]; then
                dur3_after=1
            fi
            echo "# boot1: confirm_ok_line=${ok_line:-none} audit_durable_seq3_line=${dur3_line:-none}"
        fi
        if [ -n "${QEMU_PID:-}" ] && kill -0 "$QEMU_PID" 2>/dev/null; then b1_alive=1; fi
        stop_current_qemu
        echo "# boot1: alive_before_stop=$b1_alive stopped t=$((SECONDS - T0))s"
    else
        echo "# boot1: QEMU không khởi động được (xem $BOOT1_QEMU)"
    fi
    # Đối chiếu đĩa trên host SAU khi QEMU boot 1 đã dừng (không tin marker guest).
    if "$FSUTIL" get "$DISK" /notes.txt >/dev/null 2>&1; then
        host1_notes_gone=0
    else
        host1_notes_gone=1
    fi
    [ "$("$FSUTIL" get "$DISK" /hello.txt 2>/dev/null)" = "ViFast desktop" ] && host1_hello_ok=1
    if read_audit_disk boot1 "$AUDIT1"; then d1_read_ok=1; fi
    d1_parse="$(parse_audit "$AUDIT1")"
    d1_records="$(field_of "$d1_parse" records)"
    d1_seqs="$(field_of "$d1_parse" seqs)"
    d1_torn="$(field_of "$d1_parse" torn)"
    echo "# boot1 disk: host_notes_gone=$host1_notes_gone host_hello_ok=$host1_hello_ok audit_get_ok=$d1_read_ok $d1_parse t=$((SECONDS - T0))s"

    # ============================================================ Boot 2 (cùng đĩa, KHÔNG seed lại)
    if start_boot 2 "$BOOT2_SERIAL" "$BOOT2_QEMU" "$SOCK2"; then
        if wait_boot_ready "$BOOT2_SERIAL" "$QEMU_PID" "$BOOT_TIMEOUT"; then
            boot2_ready=1
        fi
        echo "# boot2: ready=$boot2_ready t=$((SECONDS - T0))s (cùng đĩa $DISK, không seed lại; serial=$BOOT2_SERIAL)"
        if [ "$boot2_ready" = 1 ]; then
            # tab → focus Files index 0 (mục đầu = hello.txt); phải sinh audit-durable seq=4
            if send_key "$SOCK2" tab "$BOOT2_KEYS"; then
                echo "# boot2: sendkey tab ok"
            else
                echo "# boot2: sendkey tab FAIL (xem $BOOT2_KEYS)"
            fi
            if wait_for_re "$BOOT2_SERIAL" 'desktop: focus panel=Files index=0$' 10 "$QEMU_PID"; then
                focus2=1
            fi
            if wait_for_re "$BOOT2_SERIAL" \
                '# \[UIGW\] audit-durable seq=4 ok=1([[:space:]]|$)' "$AUDIT_TIMEOUT" "$QEMU_PID"; then
                dur4_seen=1
            fi
            focus2_line="$(first_line_no "$BOOT2_SERIAL" 'desktop: focus panel=Files index=0$')"
            dur4_line="$(first_line_no "$BOOT2_SERIAL" '# \[UIGW\] audit-durable seq=4 ok=1([[:space:]]|$)')"
            if [ -n "$focus2_line" ] && [ -n "$dur4_line" ] && [ "$focus2_line" -lt "$dur4_line" ]; then
                dur4_after=1
            fi
            echo "# boot2: focus_files=$focus2 audit_durable_seq4_seen=$dur4_seen seq4_after_focus=$dur4_after t=$((SECONDS - T0))s"
            # ret → Confirm mở ở index 0 (chứng minh panel có mục hello.txt, không rỗng);
            # esc → huỷ (không xoá, không audit) để đóng modal trước phép thử `down`.
            if send_key "$SOCK2" ret "$BOOT2_KEYS"; then
                echo "# boot2: sendkey ret (open) ok"
            else
                echo "# boot2: sendkey ret (open) FAIL (xem $BOOT2_KEYS)"
            fi
            if wait_for_re "$BOOT2_SERIAL" 'desktop: confirm=open panel=Files index=0$' 10 "$QEMU_PID"; then
                open0=1
            fi
            if send_key "$SOCK2" esc "$BOOT2_KEYS"; then
                echo "# boot2: sendkey esc (cancel) ok"
            else
                echo "# boot2: sendkey esc (cancel) FAIL (xem $BOOT2_KEYS)"
            fi
            if wait_for_re "$BOOT2_SERIAL" 'desktop: confirm=cancel panel=Files index=0$' 10 "$QEMU_PID"; then
                cancel0=1
            fi
            echo "# boot2: confirm_open_index0=$open0 confirm_cancel_index0=$cancel0 t=$((SECONDS - T0))s"
            # down: nếu panel chỉ còn 1 mục thì DesktopState::on_key trả None ⇒ KHÔNG có marker select
            if send_key "$SOCK2" down "$BOOT2_KEYS"; then
                echo "# boot2: sendkey down ok"
            else
                echo "# boot2: sendkey down FAIL (xem $BOOT2_KEYS)"
            fi
            local qi=0
            while [ "$qi" -lt "$QUIET_DS" ]; do
                sleep 0.1
                qi=$((qi + 1))
            done
            cp "$BOOT2_SERIAL" "$BOOT2_QUIET_SNAP" 2>/dev/null || : >"$BOOT2_QUIET_SNAP"
            if has_re "$BOOT2_SERIAL" 'desktop: select panel=Files index=1$'; then
                no_second=0
            else
                no_second=1
            fi
            echo "# boot2: quiet=$((QUIET_DS / 10)).$((QUIET_DS % 10))s no_select_index1=$no_second (snapshot=$BOOT2_QUIET_SNAP)"
        fi
        if [ -n "${QEMU_PID:-}" ] && kill -0 "$QEMU_PID" 2>/dev/null; then b2_alive=1; fi
        stop_current_qemu
        echo "# boot2: alive_before_stop=$b2_alive stopped t=$((SECONDS - T0))s"
    else
        echo "# boot2: QEMU không khởi động được (xem $BOOT2_QEMU)"
    fi
    if "$FSUTIL" get "$DISK" /notes.txt >/dev/null 2>&1; then
        host2_notes_gone=0
    else
        host2_notes_gone=1
    fi
    [ "$("$FSUTIL" get "$DISK" /hello.txt 2>/dev/null)" = "ViFast desktop" ] && host2_hello_ok=1
    if read_audit_disk boot2 "$AUDIT2"; then d2_read_ok=1; fi
    d2_parse="$(parse_audit "$AUDIT2")"
    d2_records="$(field_of "$d2_parse" records)"
    d2_seqs="$(field_of "$d2_parse" seqs)"
    d2_torn="$(field_of "$d2_parse" torn)"
    echo "# boot2 disk: host_notes_gone=$host2_notes_gone host_hello_ok=$host2_hello_ok audit_get_ok=$d2_read_ok $d2_parse t=$((SECONDS - T0))s"

    # ============================================================ Chấm 18 TAP checks
    local c2=0 c3=0 c4=0 c5=0 c6=0 c7=0 c8=0 c9=0 c10=0 c11=0 c12=0 c13=0 c14=0 c15=0 c16=0 c17=0 c18=0
    local b1_desktop=0 b2_desktop=0 b1_panic=0 b2_panic=0

    # 2. boot1-desktop-ready
    if [ "$boot1_ready" = 1 ]; then c2=1; fi
    echo "# check 2: boot1_ready=$c2"
    # 3. boot1-tab-focus-files
    c3=$focus1
    echo "# check 3: focus_files=$c3"
    # 4. boot1-down-select-notes
    c4=$sel1
    echo "# check 4: select_index1=$c4"
    # 5. boot1-ret-confirm-open
    c5=$open1
    echo "# check 5: confirm_open=$c5"
    # 6. boot1-ret-confirm-ok-audit-durable
    if [ "$ok1" = 1 ] && [ "$dur3_after" = 1 ]; then c6=1; fi
    echo "# check 6: confirm_ok=$ok1 audit_durable_seq3_after=$dur3_after"
    # 7. boot1-host-notes-deleted
    c7=$host1_notes_gone
    echo "# check 7: host_notes_gone=$c7 (fsutil get /notes.txt)"
    # 8. boot1-host-hello-intact
    c8=$host1_hello_ok
    echo "# check 8: host_hello_ok=$c8"
    # 9. boot1-audit-log-valid
    if [ "$d1_read_ok" = 1 ] && [ "$d1_records" = 3 ] && [ "$d1_seqs" = "1,2,3" ] && [ "$d1_torn" = 0 ]; then c9=1; fi
    echo "# check 9: get_ok=$d1_read_ok records=${d1_records:-?} seqs=${d1_seqs:-?} torn=${d1_torn:-?}"
    # 10. boot2-ready-same-disk
    if [ "$boot2_ready" = 1 ]; then c10=1; fi
    echo "# check 10: boot2_ready=$c10"
    # 11. boot2-audit-recover-clean
    if has_re "$BOOT2_SERIAL" '^# \[UIGW\] audit-recover records=3 torn=0 corrupt=0$'; then c11=1; fi
    echo "# check 11: audit_recover_records3_clean=$c11"
    # 12. boot2-tab-focus-files
    c12=$focus2
    echo "# check 12: focus_files=$c12"
    # 13. boot2-panel-first-item-hello
    if [ "$open0" = 1 ] && [ "$cancel0" = 1 ]; then c13=1; fi
    echo "# check 13: confirm_open_index0=$open0 confirm_cancel_index0=$cancel0"
    # 14. boot2-down-no-second-item
    c14=$no_second
    echo "# check 14: no_select_index1_after_down=$c14 (panel chỉ còn hello.txt)"
    # 15. boot2-audit-seq4-durable
    if [ "$dur4_after" = 1 ] && [ "$d2_read_ok" = 1 ] && [ "$d2_records" = 4 ] &&
        [ "$d2_seqs" = "1,2,3,4" ] && [ "$d2_torn" = 0 ]; then c15=1; fi
    echo "# check 15: seq4_after_focus=$dur4_after get_ok=$d2_read_ok records=${d2_records:-?} seqs=${d2_seqs:-?} torn=${d2_torn:-?}"
    # 16. boot2-host-notes-still-gone
    c16=$host2_notes_gone
    echo "# check 16: host_notes_gone=$c16 (sau boot 2)"
    # 17. boot2-host-hello-intact
    c17=$host2_hello_ok
    echo "# check 17: host_hello_ok=$c17 (sau boot 2)"
    # 18. no-panic-both-boots
    if has_re "$BOOT1_SERIAL" '^# term: desktop=1'; then b1_desktop=1; fi
    if has_re "$BOOT2_SERIAL" '^# term: desktop=1'; then b2_desktop=1; fi
    if has "$BOOT1_SERIAL" 'PANIC:'; then b1_panic=1; fi
    if has "$BOOT2_SERIAL" 'PANIC:'; then b2_panic=1; fi
    if [ "$b1_desktop" = 1 ] && [ "$b2_desktop" = 1 ] && [ "$b1_panic" = 0 ] && [ "$b2_panic" = 0 ] &&
        [ "$b1_alive" = 1 ] && [ "$b2_alive" = 1 ]; then c18=1; fi
    echo "# check 18: desktop_boot1=$b1_desktop desktop_boot2=$b2_desktop panic_boot1=$b1_panic panic_boot2=$b2_panic alive1=$b1_alive alive2=$b2_alive"

    report 2 "$c2"
    report 3 "$c3"
    report 4 "$c4"
    report 5 "$c5"
    report 6 "$c6"
    report 7 "$c7"
    report 8 "$c8"
    report 9 "$c9"
    report 10 "$c10"
    report 11 "$c11"
    report 12 "$c12"
    report 13 "$c13"
    report 14 "$c14"
    report 15 "$c15"
    report 16 "$c16"
    report 17 "$c17"
    report 18 "$c18"
    echo "1..$CHECKS"
    echo "# desktop-delete-persist.sh: elapsed t=$((SECONDS - T0))s"
    if [ "$FAILS" -gt 0 ]; then
        echo "# desktop-delete-persist.sh: $FAILS/$CHECKS ca đỏ — log: $LOGDIR (serial=$BOOT1_SERIAL,$BOOT2_SERIAL qemu=$BOOT1_QEMU,$BOOT2_QEMU)" >&2
        return 1
    fi
    echo "# desktop-delete-persist.sh: $CHECKS/$CHECKS ca xanh — log: $LOGDIR"
    return 0
}

main "$@"
exit $?
