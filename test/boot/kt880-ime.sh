#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **`KT-880`** — harness QEMU **IME native Terminal/Editor** (`termsrv_desktop.elf`, ảnh
# `product-desktop,app-rig`): phím thật qua HMP `sendkey` (bàn phím ảo QEMU, không UART).
#
# # Phạm vi trung thực
#
# * Ảnh `product-desktop,app-rig` (engine ViFastKey vendored link sẵn); 1 QEMU qua `qemu_guard`.
# * Toggle `Alt+I` vòng `Off → Telex → VNI → Off` (không đụng `Alt+P/T/O/R`/pairing).
# * Terminal (Telex): gõ `echo ` (ASCII) + `tieengs` (preedit `tiếng`) + Space + `Vieejt` +
#   Enter ⇒ shell in `# shell: echo tiếng Việt`; không có `tieengs` trong log.
# * Terminal (VNI): `tie61ng` + Space + `Vie65t` + Enter ⇒ cùng kết quả.
# * Tắt toggle: `echo ascii` đi ASCII, không thêm marker preedit/commit.
# * Sửa từ Terminal: `tieengss` + Backspace + Enter ⇒ `# shell: echo tiếng` (bỏ `s` thừa).
# * Hàng đợi heap: 5 chu kỳ `tieengs` + 7 Backspace (không commit) — heap preedit đầu/cuối
#   bằng nhau, cap 65536.
# * Editor (Telex): mở `hello.txt`, `tieengss` + Backspace + Space + `Vieejt` + Enter,
#   Ctrl+S ⇒ `len=30`; (VNI) `tie61ng` + Space + `Vie65t` + Enter, Ctrl+S ⇒ `len=45`;
#   đọc đĩa sau khi dừng QEMU, so **từng byte** `ViFast desktop\ntiếng Việt\ntiếng Việt\n`.
# * Gating: focus Files (field `None`) + mode VNI — gõ `tie61ng` không sinh preedit/commit.
# * Log: marker `ime:` chỉ có `len`/`seq`/`audit`/`heap`, **không** nội dung; mọi `audit=0`,
#   seq không đổi trong một từ; `/audit.log` không chứa raw/preedit/nội dung; 0 PANIC/fault.
# * Password/URL/Number không có ô UI native v0.1 ⇒ chứng minh ở `ImeService` + host test
#   (`user/uigw/tests/ime.rs`), không bịa UI.
#
# Ngoài T2 (không thêm bước; `test/boot/expected.txt` giữ nguyên).
# Dùng: bash test/boot/kt880-ime.sh [--no-build] [--logdir <dir>]
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=../../bin/lib/os-root.sh
. "$HERE/../../bin/lib/os-root.sh"
os_root_init "$HERE"
V2_ROOT="$OS_SRC"
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin:$PATH"
TARGET="riscv64gc-unknown-none-elf"
TD="${CARGO_TARGET_DIR:-$V2_ROOT/kernel/target}"
IMAGE="${KT880_IMAGE:-$TD/$TARGET/release/vifast-kbin-riscv64}"
FSUTIL="${KT880_FSUTIL:-$TD/release/vifast-fsutil}"
LOGDIR="${KT880_LOGDIR:-${V2_RUN_TMP:-${TMPDIR:-/tmp}}/kt880-ime}"
SOCK="${TMPDIR:-/tmp}/kt880-ime-$$.sock"
LOG="$LOGDIR/serial.log"
DISK="$LOGDIR/disk.img"
QEMU_LOG="$LOGDIR/qemu.log"
KEYS_LOG="$LOGDIR/keys.log"
TIMEOUT_DS="${KT880_TIMEOUT_DS:-900}"
HEAP_LIMIT=57344
SKIP_BUILD=0
CHECKS=0
FAILS=0
QEMU=""
SBI=""
PYTHON=""

usage() {
    sed -n '2,32p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
}

while [ $# -gt 0 ]; do
    case "$1" in
        --no-build) SKIP_BUILD=1 ;;
        --logdir)
            shift
            [ $# -gt 0 ] || { echo "--logdir cần thư mục" >&2; exit 2; }
            LOGDIR="$1"
            ;;
        -h | --help)
            usage
            exit 0
            ;;
        *)
            echo "kt880-ime.sh: đối số lạ: $1" >&2
            usage >&2
            exit 2
            ;;
    esac
    shift
done
LOG="$LOGDIR/serial.log"
DISK="$LOGDIR/disk.img"

die() {
    echo "# kt880-ime.sh: $*" >&2
    exit 1
}

tap() {
    CHECKS=$((CHECKS + 1))
    if [ "$1" = 0 ]; then
        echo "ok $CHECKS $2"
    else
        echo "not ok $CHECKS $2"
        FAILS=$((FAILS + 1))
    fi
}

has_re() {
    LC_ALL=C grep -aqE -- "$2" "$1" 2>/dev/null
}

has_fixed() {
    LC_ALL=C grep -aqF -- "$2" "$1" 2>/dev/null
}

count_re() {
    LC_ALL=C grep -acE -- "$1" "$LOG" 2>/dev/null || true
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
    if [ "$SKIP_BUILD" = 1 ] || [ "${KT880_SKIP_BUILD:-0}" = 1 ]; then
        [ -f "$IMAGE" ] || die "thiếu ảnh $IMAGE (bỏ --no-build để dựng)"
        return 0
    fi
    (cd "$V2_ROOT/kernel" &&
        CARGO_TARGET_DIR="$TD" cargo build -p vifast-kbin-riscv64 --target "$TARGET" \
            --release --features product-desktop,app-rig) >"$LOGDIR/image-build.log" 2>&1 ||
        die "build ảnh product-desktop,app-rig FAIL (xem $LOGDIR/image-build.log)"
    [ -f "$IMAGE" ] || die "build xong nhưng thiếu ảnh $IMAGE"
}

build_fsutil() {
    if [ "$SKIP_BUILD" = 1 ] || [ "${KT880_SKIP_BUILD:-0}" = 1 ]; then
        [ -x "$FSUTIL" ] || die "thiếu fsutil $FSUTIL"
        return 0
    fi
    if [ ! -x "$FSUTIL" ]; then
        (cd "$V2_ROOT" && CARGO_TARGET_DIR="$TD" cargo build --release -p vifast-fsutil) \
            >"$LOGDIR/fsutil-build.log" 2>&1 ||
            die "build vifast-fsutil FAIL (xem $LOGDIR/fsutil-build.log)"
    fi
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

# Gửi một dãy phím HMP (`sendkey`) qua monitor unix; phím ảo QEMU (không UART).
send_keys() {
    "$PYTHON" - "$SOCK" "$@" >>"$KEYS_LOG" 2>&1 <<'PYEOF'
import socket, sys, time

sock_path, keys = sys.argv[1], sys.argv[2:]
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
    print("send_keys: không nối được monitor", file=sys.stderr)
    sys.exit(1)
buf = b""
while b"(qemu)" not in buf:
    chunk = sock.recv(4096)
    if not chunk:
        print("send_keys: monitor đóng sớm", file=sys.stderr)
        sys.exit(1)
    buf += chunk
for key in keys:
    sock.sendall(("sendkey %s\n" % key).encode())
    time.sleep(0.02)
    buf = b""
    while b"(qemu)" not in buf:
        chunk = sock.recv(4096)
        if not chunk:
            print("send_keys: monitor đóng sớm", file=sys.stderr)
            sys.exit(1)
        buf += chunk
    time.sleep(0.10)
sock.close()
PYEOF
}

wait_re() { # <regex> <timeout_ds> <pid>
    local waited=0
    while [ "$waited" -lt "$2" ]; do
        has_re "$LOG" "$1" && return 0
        kill -0 "$3" 2>/dev/null || return 1
        sleep 0.1
        waited=$((waited + 1))
    done
    return 1
}

wait_count() { # <ERE> <tối thiểu> <pid>
    local pattern="$1" want="$2" pid="$3" waited=0
    while [ "$waited" -lt $((TIMEOUT_DS * 2)) ]; do
        [ "$(count_re "$pattern")" -ge "$want" ] && return 0
        kill -0 "$pid" 2>/dev/null || return 1
        sleep 0.05
        waited=$((waited + 1))
    done
    return 1
}

main() {
    mkdir -p "$LOGDIR" || die "không tạo được $LOGDIR"
    find_tools
    build_image
    build_fsutil
    [ -f "$IMAGE" ] || die "thiếu ảnh $IMAGE"
    seed_disk "$DISK" || die "seed đĩa bằng vifast-fsutil FAIL"
    rm -f "$LOG" "$QEMU_LOG" "$KEYS_LOG" "$SOCK" "$LOGDIR/final-hello.txt" "$LOGDIR/audit.log"
    echo "TAP version 13"
    echo "# kt880-ime.sh: image=$IMAGE logdir=$LOGDIR"
    # shellcheck source=/dev/null
    . "$HERE/qemu_guard.sh"
    qg_init || die "qemu_guard: không khởi tạo được"
    trap 'qg_cleanup' EXIT INT TERM
    qg_tmp "$SOCK"
    qg_start "$LOG" 900 "$QEMU" -machine virt,aia=none,aclint=on -bios "$SBI" \
        -kernel "$IMAGE" -nographic -cpu rv64 -m 128M -smp 1 -no-reboot \
        -drive "file=$DISK,if=none,id=d0,format=raw" -device virtio-blk-pci,drive=d0 \
        -netdev user,id=n0 -device virtio-net-pci,netdev=n0 \
        -device virtio-gpu-pci -device virtio-rng-pci -device virtio-keyboard-pci -display none \
        -monitor "unix:$SOCK,server=on,wait=off" ||
        die "QEMU không khởi động được (xem $QEMU_LOG)"
    local pid="$QG_LAST_PID" pg="$QG_LAST_PGID" rc=0

    wait_re '^# term: desktop=1' 900 "$pid" || rc=1
    wait_re '^shell>$' 900 "$pid" || rc=1

    # ---- 1: boot + ready heap ------------------------------------------------------------
    local ready_line ready_used ready_cap
    ready_line="$(LC_ALL=C grep -aoE '# \[UIGW\] ready heap=[0-9]+/[0-9]+' "$LOG" | head -1)"
    ready_used="$(printf '%s' "$ready_line" | sed -E 's/.*heap=([0-9]+)\/([0-9]+)/\1/')"
    ready_cap="$(printf '%s' "$ready_line" | sed -E 's/.*heap=([0-9]+)\/([0-9]+)/\2/')"
    if has_re "$LOG" '^# product term: desktop gpu=open input=open$' &&
        [ -n "$ready_used" ] && [ "$ready_cap" = 65536 ] && [ "$ready_used" -lt "$HEAP_LIMIT" ]; then
        tap 0 "boot product-desktop,app-rig desktop=1; ready heap=${ready_used}/${ready_cap} < ${HEAP_LIMIT}/65536"
    else
        tap 1 "boot/ready heap (đo được: ${ready_used:-?}/${ready_cap:-?}, xem $LOG)"
    fi

    # ---- 2: Terminal Telex — `echo ` + `tieengs` + Space + `Vieejt` + Enter ---------------
    if [ "$rc" = 0 ]; then
        send_keys e c h o spc
        send_keys alt-i
        wait_re '^# term: ime: mode=telex ' 300 "$pid" || rc=1
        send_keys t i e e n g s
        wait_re '^# term: ime: preedit len=7 ' 300 "$pid" || rc=1
        send_keys spc
        wait_re '^# term: ime: commit len=7 ' 300 "$pid" || rc=1
        send_keys shift-v i e e j t
        wait_re '^# term: ime: preedit len=6 ' 300 "$pid" || rc=1
        send_keys ret
        wait_re '^# term: ime: commit len=6 ' 300 "$pid" || rc=1
        wait_re '^# shell: echo tiếng Việt$' 300 "$pid" || rc=1
    fi
    has_re "$LOG" '^# term: ime: mode=telex '; tap $? "Alt+I bật Telex (marker ime: mode=telex)"
    has_re "$LOG" '^# term: ime: preedit len=7 ' && has_re "$LOG" '^# term: ime: preedit len=6 '; tap $? "Terminal Telex: preedit hiển thị ('tiếng'=7 B, 'Việt'=6 B, chỉ len)"
    has_re "$LOG" '^# term: ime: commit len=7 ' && has_re "$LOG" '^# term: ime: commit len=6 '; tap $? "Terminal Telex: chốt đúng 'tiếng' + 'Việt' (commit len=7/6)"
    has_re "$LOG" '^# shell: echo tiếng Việt$'; tap $? "Terminal Telex: shell thật nhận 'echo tiếng Việt' và in kết quả"
    if ! has_fixed "$LOG" 'tieengs'; then tap 0 "raw key 'tieengs' KHÔNG xuất hiện trong serial (preedit không lọt ra log/shell)"; else tap 1 "raw key 'tieengs' lọt vào serial"; fi

    # ---- 3: Terminal VNI — `echo ` + `tie61ng` + Space + `Vie65t` + Enter ----------------
    if [ "$rc" = 0 ]; then
        send_keys alt-i
        wait_re '^# term: ime: mode=vni ' 300 "$pid" || rc=1
        send_keys e c h o spc
        wait_re '^# term: ime: commit len=4 ' 300 "$pid" || rc=1
        send_keys t i e 6 1 n g
        wait_count '^# term: ime: preedit len=7 ' 2 "$pid" || rc=1
        send_keys spc
        wait_count '^# term: ime: commit len=7 ' 2 "$pid" || rc=1
        send_keys shift-v i e 6 5 t
        wait_count '^# term: ime: preedit len=6 ' 2 "$pid" || rc=1
        send_keys ret
        wait_count '^# term: ime: commit len=6 ' 2 "$pid" || rc=1
        wait_count '^# shell: echo tiếng Việt$' 2 "$pid" || rc=1
    fi
    has_re "$LOG" '^# term: ime: mode=vni ' && [ "$(count_re '^# term: ime: commit len=7 ')" -ge 2 ] &&
        [ "$(count_re '^# term: ime: commit len=6 ')" -ge 2 ]; tap $? "Terminal VNI: 'tie61ng'/'Vie65t' chốt tiếng/Việt (commit len=7/6 lần 2)"
    has_re "$LOG" '^# term: ime: mode=vni '; tap $? "Alt+I chuyển Telex → VNI (marker ime: mode=vni)"
    if ! has_fixed "$LOG" 'tie61ng' && ! has_fixed "$LOG" 'Vie65t'; then tap 0 "raw key VNI ('tie61ng'/'Vie65t') không có trong serial"; else tap 1 "raw key VNI lọt vào serial"; fi

    # ---- 4: toggle Off — gõ ASCII, không thêm preedit/commit -----------------------------
    local pre_before com_before pre_after com_after
    pre_before="$(count_re '^# term: ime: preedit ')"
    com_before="$(count_re '^# term: ime: commit ')"
    if [ "$rc" = 0 ]; then
        send_keys alt-i
        wait_re '^# term: ime: mode=off ' 300 "$pid" || rc=1
        send_keys e c h o spc a s c i i ret
        wait_re '^# shell: echo ascii$' 300 "$pid" || rc=1
    fi
    pre_after="$(count_re '^# term: ime: preedit ')"
    com_after="$(count_re '^# term: ime: commit ')"
    has_re "$LOG" '^# term: ime: mode=off '; tap $? "Alt+I từ VNI về Off (marker ime: mode=off)"
    has_re "$LOG" '^# shell: echo ascii$' && [ "$pre_after" = "$pre_before" ] && [ "$com_after" = "$com_before" ]; tap $? "tắt toggle: gõ ASCII 'echo ascii' chạy shell, không thêm preedit/commit"

    # ---- 5: Terminal Telex sửa từ — `tieengss` + Backspace + Enter -----------------------
    if [ "$rc" = 0 ]; then
        send_keys e c h o spc
        send_keys alt-i
        wait_count '^# term: ime: mode=telex ' 2 "$pid" || rc=1
        send_keys t i e e n g s s
        send_keys backspace
        send_keys ret
        wait_re '^# shell: echo tiếng$' 300 "$pid" || rc=1
    fi
    has_re "$LOG" '^# shell: echo tiếng$'; tap $? "Terminal sửa từ: 'tieengss' + Backspace ⇒ 'tiếng' (shell echo đúng, không thừa s)"

    # ---- 6: heap bounded — 5 chu kỳ compose rồi Backspace hết preedit (không commit) -----
    local cyc_start zero_before zero_want heap_first heap_last cyc_ok
    sleep 0.3
    cyc_start="$(wc -l <"$LOG" | tr -d ' ')"
    zero_before="$(count_re '^# term: ime: preedit len=0 ')"
    if [ "$rc" = 0 ]; then
        local i
        for i in 1 2 3 4 5; do
            send_keys t i e e n g s
            send_keys backspace backspace backspace backspace backspace backspace backspace
        done
        zero_want=$((zero_before + 5))
        wait_count '^# term: ime: preedit len=0 ' "$zero_want" "$pid" || rc=1
    fi
    heap_first="$(tail -n +$((cyc_start + 1)) "$LOG" | LC_ALL=C grep -aoE '^# term: ime: preedit len=1 dseq=0 daudit=0 heap=[0-9]+/[0-9]+' | head -1 | sed -E 's/.*heap=([0-9]+\/[0-9]+)$/\1/')"
    heap_last="$(tail -n +$((cyc_start + 1)) "$LOG" | LC_ALL=C grep -aoE '^# term: ime: preedit len=1 dseq=0 daudit=0 heap=[0-9]+/[0-9]+' | tail -1 | sed -E 's/.*heap=([0-9]+\/[0-9]+)$/\1/')"
    if [ -n "$heap_first" ] && [ "$heap_first" = "$heap_last" ] && [ "${heap_last#*/}" = 65536 ]; then cyc_ok=0; else cyc_ok=1; fi
    tap "$cyc_ok" "heap bounded: 5 chu kỳ compose+Backspace, heap preedit đầu=cuối (${heap_first:-?} = ${heap_last:-?})"

    # ---- 7: Editor Telex — `tieengss` + Backspace + Space + `Vieejt` + Enter, Ctrl+S -----
    if [ "$rc" = 0 ]; then
        send_keys tab
        wait_re '^# term: desktop: focus panel=Files' 300 "$pid" || rc=1
        send_keys alt-e
        wait_count '^# \[UIGW\] editor op=open ok=1 path=hello\.txt status=opened' 1 "$pid" || rc=1
        send_keys t i e e n g s s
        send_keys backspace
        send_keys spc
        send_keys shift-v i e e j t
        send_keys ret
        send_keys ctrl-s
        wait_count '^# \[UIGW\] editor op=save ok=1 path=hello\.txt len=30 status=saved' 1 "$pid" || rc=1
        send_keys esc
        wait_count '^# \[UIGW\] editor op=close path=hello\.txt ' 1 "$pid" || rc=1
    fi
    has_re "$LOG" '^# \[UIGW\] editor op=save ok=1 path=hello\.txt len=30 status=saved' &&
        has_re "$LOG" '^# \[UIGW\] editor op=close path=hello\.txt '; tap $? "Editor Telex: 'tieengss'+Backspace+Space+'Vieejt'+Enter ⇒ lưu len=30 rồi đóng (15 gốc + 7 + 1 + 6 + newline)"

    # ---- 8: Editor VNI — `tie61ng` + Space + `Vie65t` + Enter, Ctrl+S --------------------
    if [ "$rc" = 0 ]; then
        send_keys alt-i
        wait_count '^# term: ime: mode=vni ' 2 "$pid" || rc=1
        send_keys alt-e
        wait_count '^# \[UIGW\] editor op=open ok=1 path=hello\.txt status=opened' 2 "$pid" || rc=1
        send_keys t i e 6 1 n g
        send_keys spc
        send_keys shift-v i e 6 5 t
        send_keys ret
        send_keys ctrl-s
        wait_count '^# \[UIGW\] editor op=save ok=1 path=hello\.txt len=45 status=saved' 1 "$pid" || rc=1
        send_keys esc
        wait_count '^# \[UIGW\] editor op=close path=hello\.txt ' 1 "$pid" || rc=1
    fi
    has_re "$LOG" '^# \[UIGW\] editor op=save ok=1 path=hello\.txt len=45 status=saved' &&
        has_re "$LOG" '^# \[UIGW\] editor op=close path=hello\.txt '; tap $? "Editor VNI: 'tie61ng'+Space+'Vie65t'+Enter ⇒ lưu len=45 rồi đóng (cộng thêm 7+1+6+newline)"

    # ---- 9: gating field None (focus Files) — mode VNI, gõ `tie61ng` không compose -------
    local gate_pre gate_com gate_pre2 gate_com2
    gate_pre="$(count_re '^# term: ime: preedit ')"
    gate_com="$(count_re '^# term: ime: commit ')"
    if [ "$rc" = 0 ]; then
        send_keys t i e 6 1 n g
        sleep 0.5
    fi
    gate_pre2="$(count_re '^# term: ime: preedit ')"
    gate_com2="$(count_re '^# term: ime: commit ')"
    [ "$gate_pre2" = "$gate_pre" ] && [ "$gate_com2" = "$gate_com" ]; tap $? "gating: field None (focus Files) + mode VNI ⇒ không preedit/commit (Password/URL/Number ở host test)"

    # Dừng riêng group QEMU của script này (không pkill toàn cục).
    sleep 0.3
    qg_kill_group "$pg"
    wait "$pid" 2>/dev/null || true

    # ---- 10: nội dung Editor đọc từ đĩa = đúng UTF-8 đã gõ (Tiếng Việt + VNI) -----------
    if "$FSUTIL" get "$DISK" /hello.txt >"$LOGDIR/final-hello.txt" 2>"$LOGDIR/fsutil-get.err"; then
        printf 'ViFast desktop\ntiếng Việt\ntiếng Việt\n' >"$LOGDIR/expected-hello.txt"
        if cmp -s "$LOGDIR/final-hello.txt" "$LOGDIR/expected-hello.txt"; then tap 0 "Editor lưu đĩa đúng từng byte: 'ViFast desktop\\ntiếng Việt\\ntiếng Việt\\n'"; else tap 1 "Editor lưu đĩa khác kỳ vọng ($(wc -c <"$LOGDIR/final-hello.txt" | tr -d ' ') B)"; fi
    else
        tap 1 "fsutil get /hello.txt FAIL"
    fi

    # ---- 11: marker IME chỉ số, audit=0, seq không đổi trong một từ --------------------
    "$PYTHON" - "$LOG" >"$LOGDIR/ime-markers.log" 2>&1 <<'PYEOF'
import re, sys
path = sys.argv[1]
lines = open(path, "rb").read().splitlines()
pat = re.compile(
    rb"^# term: ime: (preedit len=(\d+)|commit len=\d+|mode=(off|telex|vni)|cancel|replace start=\d+ end=\d+ len=\d+) "
    rb"dseq=(\d+) daudit=(\d+) heap=(\d+)/(\d+)$"
)
ime = []
for raw in lines:
    if b"# term: ime:" not in raw:
        continue
    line = raw.strip()
    m = pat.match(line)
    if not m:
        print("BAD", line)
        sys.exit(1)
    kind = m.group(1).decode()
    prelen = int(m.group(2)) if m.group(2) is not None else None
    dseq = int(m.group(4))
    daudit = int(m.group(5))
    used = int(m.group(6))
    cap = int(m.group(7))
    if cap != 65536:
        print("CAP_MISMATCH", cap)
        sys.exit(1)
    ime.append((kind, prelen, dseq, daudit, used, cap))
if not ime:
    print("NO_IME_LINES")
    sys.exit(1)
# Trong **cùng một lời gọi** xử lý phím: IME không được đổi seq/audit của gateway
# (preedit không vào cây/`seq`/audit; delta quanh vòng poll khác không tính).
if any(dseq != 0 or daudit != 0 for _, _, dseq, daudit, _, _ in ime):
    bad = [x for x in ime if x[2] != 0 or x[3] != 0][:3]
    print("TREE_OR_AUDIT_TOUCHED", bad)
    sys.exit(1)
groups = 0
prev_pre = False
for kind, prelen, dseq, daudit, used, cap in ime:
    cur_pre = kind.startswith("preedit len=") and prelen is not None and prelen > 0
    if cur_pre and not prev_pre:
        groups += 1
    prev_pre = cur_pre
if groups < 6:
    print("TOO_FEW_WORD_GROUPS", groups)
    sys.exit(1)
print("OK lines=%d groups=%d dseq0=1 daudit0=1" % (len(ime), groups))
PYEOF
    local marker_rc=$?
    if [ "$marker_rc" = 0 ] && has_re "$LOGDIR/ime-markers.log" '^OK lines=[0-9]+ groups=[0-9]+ dseq0=1 daudit0=1$'; then tap 0 "marker IME chỉ có len/seq/audit/heap (không nội dung); mọi lời gọi IME có dseq=0 daudit=0 (preedit không vào cây/seq/audit) ($(cat "$LOGDIR/ime-markers.log"))"; else tap 1 "marker IME sai schema/seq/audit/heap ($(cat "$LOGDIR/ime-markers.log" | head -3))"; fi

    # ---- 12: /audit.log không chứa raw/preedit/nội dung đã gõ ---------------------------
    if "$FSUTIL" get "$DISK" /audit.log >"$LOGDIR/audit.log" 2>"$LOGDIR/audit-get.err"; then
        local leak=0
        if LC_ALL=C grep -aqF 'tieengs' "$LOGDIR/audit.log"; then leak=1; fi
        if LC_ALL=C grep -aqF 'tie61ng' "$LOGDIR/audit.log"; then leak=1; fi
        if LC_ALL=C grep -aqF 'tiếng' "$LOGDIR/audit.log"; then leak=1; fi
        if LC_ALL=C grep -aqF 'Việt' "$LOGDIR/audit.log"; then leak=1; fi
        tap "$leak" "audit.log không chứa raw key/preedit/nội dung ('tieengs'/'tie61ng'/'tiếng'/'Việt' vắng)"
    else
        tap 1 "fsutil get /audit.log FAIL"
    fi

    # ---- 13: 0 PANIC / fault --------------------------------------------------------------
    local panic_count fault_count
    panic_count="$(LC_ALL=C grep -acE '# (PANIC|panic)|panicked at' "$LOG" 2>/dev/null || true)"
    fault_count="$(LC_ALL=C grep -acE '^# u-mode fault: ' "$LOG" 2>/dev/null || true)"
    if [ "${panic_count:-0}" = 0 ] && [ "${fault_count:-0}" = 0 ]; then tap 0 "0 PANIC + 0 u-mode fault trên log (panic=0 fault=0)"; else tap 1 "PANIC/fault (panic=${panic_count:-0} fault=${fault_count:-0})"; fi

    # ---- 14: ELF ratchet M3 ≤140/160 + số đo -------------------------------------------------
    local elf=""
    elf="$(find "$TD" -name termsrv_desktop.elf -print0 2>/dev/null | xargs -0 ls -t 2>/dev/null | head -1 || true)"
    if [ -n "$elf" ] && [ -f "$elf" ]; then
        local pages sha size used
        pages="$("$PYTHON" - "$elf" <<'PYEOF'
import struct, sys
d = open(sys.argv[1], "rb").read()
phoff = struct.unpack_from("<Q", d, 0x20)[0]
phes = struct.unpack_from("<H", d, 0x36)[0]
phn = struct.unpack_from("<H", d, 0x38)[0]
n = 0
for i in range(phn):
    o = phoff + i * phes
    if struct.unpack_from("<I", d, o)[0] == 1:
        vaddr = struct.unpack_from("<Q", d, o + 0x10)[0]
        msz = struct.unpack_from("<Q", d, o + 0x28)[0]
        n += ((vaddr % 4096) + msz + 4095) // 4096
print(n)
PYEOF
)"
        sha="$(shasum -a 256 "$elf" | cut -d' ' -f1)"
        size="$(wc -c <"$elf" | tr -d ' ')"
        used=$((pages + 7 + 1))
        echo "# kt880-ime.sh: elf=$elf size=$size sha256=$sha pt_load_pages=$pages used=$used/160"
        tap "$([ "$used" -le 140 ] && echo 0 || echo 1)" "KT-880 ratchet M3: termsrv_desktop.elf = ${used}/160 (PT_LOAD=${pages} + 7 stack + 1 IPC ≤ 140)"
    else
        tap 1 "không tìm thấy termsrv_desktop.elf để đo ratchet"
    fi

    echo "# kt880-ime.sh: checks=$CHECKS fails=$FAILS logdir=$LOGDIR"
    [ "$FAILS" = 0 ]
}

main "$@"
