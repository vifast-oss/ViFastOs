#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **`KT-843`** (`DM-06`) — `fs-watch.sh`: ca QEMU **đỏ-trước** cho watcher nhẹ ở `fssrv`
# (`root_gen: u64` + 1 method chỉ đọc append-only cuối `fs.vidl` → poll thưa ở `termsrv`).
#
# # Phạm vi trung thực
#
# * Ảnh `product-desktop` (GPU + bàn phím ảo), 1 QEMU qua `qemu_guard.sh`; mọi phím qua HMP
#   `sendkey`; đĩa seed thật `hello.txt` (15 B = `ViFast desktop\n`) + `notes.txt`.
# * **Đột biến từ shell, không chạm UI**: `write /hello.txt abcdefghijklmno` ghi đè **cùng độ
#   dài 15 B** (`OP_WRITE` + `OP_TRUNC` + `OP_SYNC` legacy của shell), rồi `write /watch.txt abc`
#   tạo tệp mới. Harness **không** đọc lại panel bằng chuột/phím; nó đòi marker
#   `# [UIGW] files refresh gen=<n> n=<count>` do `termsrv` phát khi poll `generation()` thấy
#   gen đổi, cùng `n=3` sau khi tệp mới xuất hiện trong cây Gateway (Native & Web dùng chung
#   một cây).
# * **Không reload khi không đổi**: trước đột biến không có marker refresh nào; sau mỗi đột
#   biến số marker dừng tăng khi chờ thêm 1,5 s. Một thao tác UI (Tab + Down chọn mục) sinh
#   audit (`/audit.log` được sink ghi qua `fs.vidl`) và **không** được đẻ thêm marker refresh
#   (edge: ghi `/audit.log` không kích vòng reload).
# * **Vế đỏ trên mã cũ (trước KT-843)**: không có method `generation`/marker
#   `files refresh gen=…` ⇒ checks 4, 6, 7, 8 đỏ (log im lặng sau `write`). Chạy trên ảnh
#   build từ commit cũ (`1cc49322`) làm bằng chứng đỏ-trước.
# * **Giới hạn**: không kiểm pixel renderer Native; "panel Files cập nhật" được kiểm bằng
#   `n=<count>` của cây Gateway (nguồn chung Native/Web) + marker refresh. Edge "xoá tệp đang
#   mở trong Editor rồi Ctrl+S" thuộc host test của `uigw` (không gõ được shell khi Editor
#   đang nuốt phím), xem báo cáo KT-843.
#
# Dùng:
#   bash test/boot/fs-watch.sh
#   KT843_SKIP_BUILD=1 KT843_IMAGE=... bash test/boot/fs-watch.sh
# Biến: `KT843_SKIP_BUILD`, `KT843_TARGET` (mặc định `target-task/kt843`), `KT843_IMAGE`,
#   `KT843_FSUTIL`, `KT843_LOGDIR`, `KT843_TIMEOUT_DS` (0,1 s mỗi chờ, mặc định 600).
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=../../bin/lib/os-root.sh
. "$HERE/../../bin/lib/os-root.sh"
os_root_init "$HERE"
V2_ROOT="$OS_SRC"
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin:$PATH"
TARGET="riscv64gc-unknown-none-elf"
TD="${KT843_TARGET:-$V2_ROOT/target-task/kt843}"
IMAGE="${KT843_IMAGE:-$TD/$TARGET/release/vifast-kbin-riscv64}"
FSUTIL="${KT843_FSUTIL:-$TD/release/vifast-fsutil}"
LOGDIR="${KT843_LOGDIR:-${V2_RUN_TMP:-${TMPDIR:-/tmp}}/kt843-fs-watch}"
DISK="$LOGDIR/disk.img"
SOCK="${TMPDIR:-/tmp}/kt843-fswatch-$$.sock"
SERIAL_LOG="$LOGDIR/serial.log"
QEMU_LOG="$LOGDIR/qemu.log"
KEYS_LOG="$LOGDIR/keys.log"
TIMEOUT_DS="${KT843_TIMEOUT_DS:-600}"
HEAP_LIMIT=57344
REFRESH_RE='# \[UIGW\] files refresh gen=[0-9]+ n=[0-9]+'
CHECKS=0
FAILS=0
QEMU=""
SBI=""
PYTHON=""
QG_INIT=0

die() {
    echo "# fs-watch.sh: $*" >&2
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

has() {
    LC_ALL=C grep -aEq -- "$2" "$1" 2>/dev/null
}

count_re() { # <mẫu ERE> — số dòng khớp trong serial log (0 nếu chưa có)
    LC_ALL=C grep -acE -- "$1" "$SERIAL_LOG" 2>/dev/null || true
}

refresh_count() {
    count_re "$REFRESH_RE"
}

last_refresh() {
    LC_ALL=C grep -aoE -- "$REFRESH_RE" "$SERIAL_LOG" 2>/dev/null | tail -1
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
    if [ "${KT843_SKIP_BUILD:-0}" = 1 ] && [ -f "$IMAGE" ]; then
        return 0
    fi
    (cd "$V2_ROOT/kernel" &&
        CARGO_TARGET_DIR="$TD" cargo build -p vifast-kbin-riscv64 --target "$TARGET" \
            --release --features product-desktop) >"$LOGDIR/image-build.log" 2>&1 ||
        die "build ảnh product-desktop FAIL (xem $LOGDIR/image-build.log)"
    [ -f "$IMAGE" ] || die "không thấy ảnh sau build: $IMAGE"
}

build_fsutil() {
    if [ "${KT843_SKIP_BUILD:-0}" = 1 ] && [ -x "$FSUTIL" ]; then
        return 0
    fi
    (cd "$V2_ROOT" && CARGO_TARGET_DIR="$TD" cargo build --release -p vifast-fsutil) \
        >"$LOGDIR/fsutil-build.log" 2>&1 ||
        die "build vifast-fsutil FAIL (xem $LOGDIR/fsutil-build.log)"
    [ -x "$FSUTIL" ] || die "không thấy vifast-fsutil sau build: $FSUTIL"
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

# Gõ chuỗi ký tự qua monitor HMP (`sendkey`) — không tự bấm Enter.
type_text() { # <chuỗi>
    "$PYTHON" - "$SOCK" "$1" >>"$KEYS_LOG" 2>&1 <<'PYEOF'
import socket, sys, time

sock_path, text = sys.argv[1], sys.argv[2]
KEYMAP = {" ": "spc", "-": "minus", ".": "dot", "/": "slash"}
end = time.monotonic() + 10.0
sock = None
while time.monotonic() < end:
    try:
        sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        sock.settimeout(5.0)
        sock.connect(sock_path)
        break
    except OSError:
        time.sleep(0.02)
        sock = None
if sock is None:
    print("type_text: không nối được monitor", file=sys.stderr)
    sys.exit(1)
buf = b""
while b"(qemu)" not in buf:
    chunk = sock.recv(4096)
    if not chunk:
        print("type_text: monitor đóng sớm", file=sys.stderr)
        sys.exit(1)
    buf += chunk
for ch in text:
    key = KEYMAP.get(ch, ch)
    sock.sendall(("sendkey %s\n" % key).encode())
    time.sleep(0.06)
    sock.settimeout(2.0)
    try:
        while b"(qemu)" not in sock.recv(4096):
            pass
    except socket.timeout:
        pass
sock.close()
PYEOF
}

sendkey_once() { # <tên phím QEMU>
    "$PYTHON" - "$SOCK" "$1" >>"$KEYS_LOG" 2>&1 <<'PYEOF'
import socket, sys, time

sock_path, key = sys.argv[1], sys.argv[2]
end = time.monotonic() + 10.0
sock = None
while time.monotonic() < end:
    try:
        sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        sock.settimeout(5.0)
        sock.connect(sock_path)
        break
    except OSError:
        time.sleep(0.02)
        sock = None
if sock is None:
    print("sendkey_once: không nối được monitor", file=sys.stderr)
    sys.exit(1)
buf = b""
while b"(qemu)" not in buf:
    chunk = sock.recv(4096)
    if not chunk:
        print("sendkey_once: monitor đóng sớm", file=sys.stderr)
        sys.exit(1)
    buf += chunk
sock.sendall(("sendkey %s\n" % key).encode())
time.sleep(0.15)
sock.close()
PYEOF
}

wait_for() { # <log> <mẫu grep -E> <pid> [số nhịp 0,1s]
    local pattern="$2" pid="$3" limit="${4:-$TIMEOUT_DS}" waited=0
    while [ "$waited" -lt "$limit" ]; do
        has "$1" "$pattern" && return 0
        kill -0 "$pid" 2>/dev/null || return 1
        sleep 0.1
        waited=$((waited + 1))
    done
    return 1
}

wait_count() { # <mẫu ERE> <tối thiểu> <pid> [số nhịp 0,1s]
    local pattern="$1" want="$2" pid="$3" limit="${4:-$TIMEOUT_DS}" waited=0
    while [ "$waited" -lt "$limit" ]; do
        [ "$(count_re "$pattern")" -ge "$want" ] && return 0
        kill -0 "$pid" 2>/dev/null || return 1
        sleep 0.1
        waited=$((waited + 1))
    done
    return 1
}

wait_refresh_after() { # <số marker trước> <pid> [số nhịp 0,1s]
    local before="${1:-0}" pid="$2" limit="${3:-300}" waited=0 now
    while [ "$waited" -lt "$limit" ]; do
        now="$(refresh_count)"
        [ "${now:-0}" -gt "$before" ] && return 0
        kill -0 "$pid" 2>/dev/null || return 1
        sleep 0.1
        waited=$((waited + 1))
    done
    return 1
}

wait_prompt_after() { # <pid> <số prompt trước>
    local pid="$1" before="${2:-0}" waited=0 now
    while [ "$waited" -lt 300 ]; do
        now="$(count_re '^shell>$')"
        [ "${now:-0}" -gt "$before" ] && return 0
        kill -0 "$pid" 2>/dev/null || return 1
        sleep 0.1
        waited=$((waited + 1))
    done
    return 1
}

# Gõ một dòng lệnh shell qua bàn phím ảo, đợi prompt **kế tiếp** (để lệnh kế không dính dòng).
shell_command() { # <lệnh>
    local cmd="$1" before
    before="$(count_re '^shell>$')"
    type_text "$cmd" || return 1
    sendkey_once "ret" || return 1
    wait_prompt_after "$pid" "${before:-0}"
}

main() {
    mkdir -p "$LOGDIR" || die "không tạo được $LOGDIR"
    find_tools
    build_image
    build_fsutil
    seed_disk "$DISK" || die "seed đĩa bằng vifast-fsutil FAIL"
    echo "TAP version 13"
    # shellcheck source=/dev/null
    . "$HERE/qemu_guard.sh"
    qg_init || die "qemu_guard: không khởi tạo được"
    rm -f "$SOCK" "$SERIAL_LOG" "$QEMU_LOG" "$KEYS_LOG" 2>/dev/null
    qg_tmp "$SOCK"
    qg_start "$SERIAL_LOG" 200 "$QEMU" -machine virt,aia=none,aclint=on -bios "$SBI" \
        -kernel "$IMAGE" -nographic -cpu rv64 -m 128M -smp 1 -no-reboot \
        -drive "file=$DISK,if=none,id=d0,format=raw" \
        -device virtio-blk-pci,drive=d0 \
        -netdev user,id=n0 -device virtio-net-pci,netdev=n0 \
        -device virtio-gpu-pci -device virtio-rng-pci -device virtio-keyboard-pci -display none \
        -monitor "unix:$SOCK,server=on,wait=off" || {
        echo "# fs-watch.sh: QEMU không khởi động được — $QEMU_LOG" >&2
        exit 1
    }
    local pid="$QG_LAST_PID" pg="$QG_LAST_PGID" rc=0
    wait_for "$SERIAL_LOG" '^# term: desktop=1' "$pid" || rc=1
    if [ "$rc" = 0 ]; then
        wait_for "$SERIAL_LOG" '^shell>$' "$pid" || rc=1
    fi
    has "$SERIAL_LOG" '^# term: desktop=1' && has "$SERIAL_LOG" '^# product term: desktop gpu=open input=open$'
    tap $? "boot: termsrv desktop=1 + kernel gán gpu/input"

    # ---- baseline: chưa có đột biến ⇒ KHÔNG marker refresh -----------------------
    sleep 1.5
    local base_refresh=0
    base_refresh="$(refresh_count)"
    if [ "${base_refresh:-0}" = 0 ]; then
        tap 0 "baseline: chưa đột biến ⇒ 0 marker files refresh (${base_refresh:-0})"
    else
        tap 1 "baseline: chưa đột biến nhưng đã có ${base_refresh:-?} marker files refresh"
    fi

    # ---- 3/4: ghi đè hello.txt CÙNG ĐỘ DÀI 15 B từ shell, không chạm UI ----------
    local before_refresh=0 write_ok=1
    if [ "$rc" = 0 ]; then
        before_refresh="$(refresh_count)"
        shell_command "write /hello.txt abcdefghijklmno" || rc=1
        wait_for "$SERIAL_LOG" '^# shell: write /hello\.txt bytes=15 sync=ok$' "$pid" 300 || rc=1
        has "$SERIAL_LOG" '^# shell: write /hello\.txt bytes=15 sync=ok$'; tap $? "shell ghi đè /hello.txt cùng độ dài 15 B (write bytes=15 sync=ok)"
        write_ok=0
    else
        tap 1 "shell ghi đè /hello.txt cùng độ dài 15 B (write bytes=15 sync=ok)"
    fi
    if [ "$write_ok" = 0 ] && wait_refresh_after "${before_refresh:-0}" "$pid" 300; then
        local rline
        rline="$(last_refresh)"
        case "$rline" in
            *" n=2") tap 0 "ghi đè cùng kích thước ⇒ files refresh gen tăng, n=2 (${rline})" ;;
            *) tap 1 "files refresh sau ghi đè phải n=2 (được: ${rline:-<không>})" ;;
        esac
    else
        tap 1 "ghi đè cùng kích thước ⇒ KHÔNG có files refresh (im lặng — ca đỏ DM-06)"
    fi

    # ---- 5/6: tạo tệp mới từ shell ⇒ panel Files thấy thêm mục (n=3) -------------
    if [ "$rc" = 0 ]; then
        before_refresh="$(refresh_count)"
        shell_command "write /watch.txt abc" || rc=1
        wait_for "$SERIAL_LOG" '^# shell: write /watch\.txt bytes=3 sync=ok$' "$pid" 300 || rc=1
        has "$SERIAL_LOG" '^# shell: write /watch\.txt bytes=3 sync=ok$'; tap $? "shell tạo tệp mới /watch.txt (write bytes=3 sync=ok)"
    else
        tap 1 "shell tạo tệp mới /watch.txt (write bytes=3 sync=ok)"
    fi
    if [ "$rc" = 0 ] && wait_refresh_after "${before_refresh:-0}" "$pid" 300; then
        local rline2
        rline2="$(last_refresh)"
        case "$rline2" in
            *" n=3") tap 0 "tạo tệp mới ⇒ files refresh n=3 (${rline2})" ;;
            *) tap 1 "files refresh sau tạo tệp phải n=3 (được: ${rline2:-<không>})" ;;
        esac
    else
        tap 1 "tạo tệp mới ⇒ KHÔNG có files refresh n=3 (im lặng — ca đỏ DM-06)"
    fi

    # ---- 7: poll thưa — không đổi thì im lặng, marker dừng tăng ----------------
    local settled busy=0
    settled="$(refresh_count)"
    sleep 1.5
    busy="$(refresh_count)"
    if [ "${settled:-0}" -gt 0 ] && [ "${busy:-0}" = "${settled:-0}" ]; then
        tap 0 "poll thưa: không đột biến thì không phát thêm marker (${settled} → ${busy})"
    else
        tap 1 "poll thưa: marker phải dừng tăng và > 0 (${settled:-?} → ${busy:-?})"
    fi

    # ---- 8: ghi /audit.log (thao tác UI sinh audit) không kích reload ----------
    local audit_before=0 refresh_before=0 audit_ok=1
    if [ "$rc" = 0 ]; then
        audit_before="$(count_re '^# \[UIGW\] audit seq=[0-9]+')"
        refresh_before="$(refresh_count)"
        sendkey_once "tab" || rc=1
        wait_for "$SERIAL_LOG" 'desktop: focus panel=Files index=0$' "$pid" 300 || rc=1
        sendkey_once "down" || rc=1
        wait_for "$SERIAL_LOG" 'desktop: select panel=Files index=1$' "$pid" 300 || rc=1
        wait_count '^# \[UIGW\] audit seq=[0-9]+' "$((audit_before + 1))" "$pid" 300 || rc=1
        sleep 1.5
        local audit_after refresh_after
        audit_after="$(count_re '^# \[UIGW\] audit seq=[0-9]+')"
        refresh_after="$(refresh_count)"
        if [ "${audit_after:-0}" -gt "${audit_before:-0}" ] && [ "${refresh_after:-0}" = "${refresh_before:-0}" ] && [ "${refresh_before:-0}" -gt 0 ]; then
            audit_ok=0
        fi
    fi
    if [ "$audit_ok" = 0 ]; then
        tap 0 "ghi /audit.log (audit seq tăng) KHÔNG kích files refresh"
    else
        tap 1 "ghi /audit.log không được kích files refresh (refresh > 0 và giữ nguyên)"
    fi

    # ---- 9: heap cuối < 57344/65536 --------------------------------------------
    if [ "$rc" = 0 ]; then
        sleep 0.2
    fi
    local final_line final_used final_cap ready_line ready_used ready_cap
    ready_line="$(LC_ALL=C grep -aoE '# \[UIGW\] ready heap=[0-9]+/[0-9]+' "$SERIAL_LOG" | head -1)"
    ready_used="$(printf '%s' "$ready_line" | sed -E 's/.*heap=([0-9]+)\/([0-9]+)/\1/')"
    ready_cap="$(printf '%s' "$ready_line" | sed -E 's/.*heap=([0-9]+)\/([0-9]+)/\2/')"
    final_line="$(LC_ALL=C grep -aoE 'heap=[0-9]+/[0-9]+' "$SERIAL_LOG" | tail -1 | sed 's/^heap=//')"
    final_used="${final_line%%/*}"
    final_cap="${final_line##*/}"
    if [ -n "$final_used" ] && [ -n "$final_cap" ] && [ "$final_cap" = 65536 ] && [ "$final_used" -lt "$HEAP_LIMIT" ]; then
        tap 0 "heap: ready ${ready_used:-?}/${ready_cap:-?} → cuối ${final_used}/${final_cap} (< 57344/65536)"
    else
        tap 1 "heap: ready ${ready_used:-?}/${ready_cap:-?} → cuối ${final_used:-?}/${final_cap:-?} phải < 57344/65536"
    fi

    qg_kill_group "$pg"
    wait "$pid" 2>/dev/null

    # ---- 10: không PANIC --------------------------------------------------------
    if ! has "$SERIAL_LOG" 'PANIC' && ! has "$SERIAL_LOG" '# term: panic'; then
        tap 0 "không PANIC trong serial"
    else
        tap 1 "không PANIC trong serial"
    fi

    echo "1..$CHECKS"
    if [ "$FAILS" -gt 0 ]; then
        echo "# fs-watch.sh: $FAILS/$CHECKS ca đỏ — log: $LOGDIR" >&2
        return 1
    fi
    echo "# fs-watch.sh: $CHECKS/$CHECKS ca xanh — serial: $SERIAL_LOG"
    return 0
}

main "$@"
