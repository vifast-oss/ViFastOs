#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **`KT-841a`** — `shell-ctrlc.sh`: ca QEMU **0-spec/0-kernel** cho `Ctrl-C` (`0x03`) trong
# shell nhánh `shell_termsrv` (ảnh `product-desktop`).
#
# # Bằng chứng
#
# * Boot `product-desktop` (GPU + bàn phím ảo), chờ `# term: desktop=1` và prompt `shell>`.
# * Gõ `echo truoc` + `ret` ⇒ `# shell: echo truoc` (đường phím đồ hoạ `sendkey` →
#   `inputsrv` → `term_in` → `termsrv` → `term.get` → shell sống).
# * Gõ `foo` (KHÔNG Enter), gửi `sendkey ctrl-c` ⇒ shell nhận byte `0x03`: in
#   `# shell: huy dong` + prompt lại, **không** chạy `foo`.
# * Gõ `echo ok` + `ret` ⇒ `# shell: echo ok` (byte sau `0x03` là dòng mới và chạy).
# * Log **không** có `# shell: ?` (mã cũ: `foo\x03echo ok` gộp thành một dòng lạ) và prompt
#   `shell>` xuất hiện ≥ 3 lần (ban đầu, sau Ctrl-C, sau `echo ok`).
#
# Vế nâng cao (kill con foreground trong `wait <pid>`) **không** làm: `wait` hiện trả lời
# ngay (procsrv `exit_code_of` trả `0xFFFF` khi con còn sống; kỳ vọng `code=[0-9]+` của
# `shell-edge.sh` ca 8 neo hành vi không chặn) — đổi thành vòng chờ/kill sẽ phải sửa giao
# thức procsrv/lệnh shell, ngoài phạm vi 0-kernel/0-ABI của task này.
#
# Dùng:
#   bash test/boot/shell-ctrlc.sh
#   KT841A_SKIP_BUILD=1 bash test/boot/shell-ctrlc.sh
#   bash test/boot/shell-ctrlc.sh --selftest     # log giả: đúng xanh, log cũ đỏ (không QEMU)
# Biến: `KT841A_IMAGE`, `KT841A_FSUTIL`, `KT841A_LOGDIR`, `KT841A_TARGET`, `KT841A_SKIP_BUILD`,
# `OPENSBI`.
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=../../bin/lib/os-root.sh
. "$HERE/../../bin/lib/os-root.sh"
os_root_init "$HERE"
V2_ROOT="$OS_SRC"
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin:$PATH"
TARGET="riscv64gc-unknown-none-elf"
TD="${KT841A_TARGET:-$V2_ROOT/target-task/kt841a}"
IMAGE="${KT841A_IMAGE:-$TD/$TARGET/release/vifast-kbin-riscv64}"
FSUTIL="${KT841A_FSUTIL:-$TD/release/vifast-fsutil}"
LOGDIR="${KT841A_LOGDIR:-${V2_RUN_TMP:-${TMPDIR:-/tmp}}/kt841a-shell-ctrlc}"
SOCK="${TMPDIR:-/tmp}/kt841a-shell-ctrlc-$$.sock"
LOG="$LOGDIR/shell-ctrlc.log"
KEYS="$LOGDIR/keys.log"
DISK="$LOGDIR/disk.img"
TIMEOUT_DS=600
CHECKS=0
FAILS=0
QEMU=""
SBI=""
PYTHON=""
SELFTEST=0

die() {
    echo "# shell-ctrlc.sh: $*" >&2
    exit 2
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

has() { LC_ALL=C grep -aEq -- "$2" "$1" 2>/dev/null; }
absent() { ! has "$1" "$2"; }
count() { LC_ALL=C grep -acE -- "$2" "$1" 2>/dev/null || true; }

# Các phép kiểm trên **một** log (dùng cả boot thật lẫn `--selftest`): in `ok`/`not ok` TAP.
check_log() { # <log> <tên>
    local log="$1" tag="$2" prompts
    prompts="$(count "$log" '^shell>$')"
    has "$log" '^# shell: echo truoc$'; tap $? "$tag: phím đồ hoạ tới shell trước Ctrl-C (echo truoc)"
    has "$log" '^# shell: huy dong$'; tap $? "$tag: Ctrl-C in '# shell: huy dong'"
    has "$log" '^# shell: echo ok$'; tap $? "$tag: byte sau 0x03 là dòng mới (echo ok chạy)"
    absent "$log" '^# shell: \?$'; tap $? "$tag: dòng bị huỷ KHÔNG chạy (không có '# shell: ?')"
    [ "${prompts:-0}" -ge 3 ]; tap $? "$tag: prompt shell> xuất hiện ≥ 3 lần (ban đầu, sau Ctrl-C, sau echo ok)"
}

selftest() {
    local dir bad good
    dir="$(mktemp -d "${TMPDIR:-/tmp}/kt841a-selftest.XXXXXX")" || die "không tạo được thư mục selftest"
    good="$dir/good.log"
    bad="$dir/bad.log"
    cat >"$good" <<'EOF'
# term: desktop=1
shell>
# shell: echo truoc
shell>
# shell: huy dong
shell>
# shell: echo ok
shell>
EOF
    # Log hành vi **cũ**: `0x03` nằm trong dòng ⇒ `foo\x03echo ok` thành lệnh lạ `# shell: ?`.
    cat >"$bad" <<'EOF'
# term: desktop=1
shell>
# shell: echo truoc
shell>
# shell: ?
shell>
EOF
    (check_log "$good" "selftest-đúng") >"$dir/good.tap"
    local good_fail bad_fail
    good_fail="$(grep -c '^not ok' "$dir/good.tap" || true)"
    (check_log "$bad" "selftest-cũ") >"$dir/bad.tap"
    bad_fail="$(grep -c '^not ok' "$dir/bad.tap" || true)"
    [ "$good_fail" = 0 ] && [ "$bad_fail" -ge 1 ]
    rm -rf "$dir"
    return $?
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
    if [ "${KT841A_SKIP_BUILD:-0}" = 1 ] && [ -f "$IMAGE" ]; then return 0; fi
    (cd "$V2_ROOT/kernel" &&
        CARGO_TARGET_DIR="$TD" cargo build -p vifast-kbin-riscv64 --target "$TARGET" --release \
            --features product-desktop) >"$LOGDIR/image-build.log" 2>&1 ||
        die "build ảnh product-desktop FAIL (xem $LOGDIR/image-build.log)"
}

build_fsutil() {
    [ -x "$FSUTIL" ] && return 0
    (cd "$V2_ROOT" && CARGO_TARGET_DIR="$TD" cargo build --release -p vifast-fsutil) \
        >"$LOGDIR/fsutil-build.log" 2>&1 || die "build vifast-fsutil FAIL"
}

seed_disk() {
    printf 'ViFast desktop\n' >"$LOGDIR/hello.txt"
    printf 'notes' >"$LOGDIR/notes.txt"
    rm -f "$DISK"
    dd if=/dev/zero of="$DISK" bs=1024 count=4096 >/dev/null 2>&1 || return 1
    "$FSUTIL" mkfs "$DISK" >/dev/null || return 1
    "$FSUTIL" put-file "$DISK" /hello.txt "$LOGDIR/hello.txt" >/dev/null || return 1
    "$FSUTIL" put-file "$DISK" /notes.txt "$LOGDIR/notes.txt" >/dev/null || return 1
    [ "$("$FSUTIL" get "$DISK" /hello.txt 2>/dev/null)" = "ViFast desktop" ] || return 1
}

# Gõ chuỗi ký tự qua monitor HMP (`sendkey`) — không tự bấm Enter.
type_text() { # <chuỗi>
    "$PYTHON" - "$SOCK" "$1" <<'PYEOF'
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
    "$PYTHON" - "$SOCK" "$1" <<'PYEOF'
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

wait_for() { # <log> <mẫu grep -E> <pid> <số nhịp 0,1s>
    local n=0
    while [ "$n" -lt "$4" ]; do
        has "$1" "$2" && return 0
        kill -0 "$3" 2>/dev/null || return 1
        sleep 0.1
        n=$((n + 1))
    done
    return 1
}

# **`KT-841a`** — đợi **prompt kế tiếp** sau khi đếm trước `before`: `grep $` khớp cả dòng cuối
# chưa có `\n`, nên match `# shell: echo ok` rồi kill ngay có thể cắt dòng (đã gặp thật ở lượt
# chạy main: log dính `# shell: echo okqemu-system-riscv64: terminating…` ⇒ check 3 đỏ oan).
wait_prompt_after() { # <log> <pid> <số prompt trước>
    local n=0 now
    while [ "$n" -lt 300 ]; do
        now="$(count "$1" '^shell>$')"
        [ "${now:-0}" -gt "${3:-0}" ] && return 0
        kill -0 "$2" 2>/dev/null || return 1
        sleep 0.1
        n=$((n + 1))
    done
    return 1
}

main() {
    mkdir -p "$LOGDIR" || die "không tạo được $LOGDIR"
    if [ "$SELFTEST" = 1 ]; then
        echo "TAP version 13"
        selftest
        tap $? "selftest: log đúng xanh + log hành vi cũ (foo\\x03echo ok ⇒ '# shell: ?') đỏ"
        echo "1..$CHECKS"
        [ "$FAILS" = 0 ]
        return $?
    fi
    find_tools
    build_fsutil
    seed_disk || die "seed đĩa bằng vifast-fsutil FAIL"
    build_image
    # shellcheck source=/dev/null
    . "$HERE/qemu_guard.sh"
    qg_init || die "qemu_guard: không khởi tạo được"
    rm -f "$SOCK" "$LOG" "$KEYS" 2>/dev/null
    qg_tmp "$SOCK"
    qg_start "$LOG" "$TIMEOUT_DS" "$QEMU" -machine virt,aia=none,aclint=on -bios "$SBI" \
        -kernel "$IMAGE" -nographic -cpu rv64 -m 128M -smp 1 -no-reboot \
        -drive "file=$DISK,if=none,id=d0,format=raw" \
        -device virtio-blk-pci,drive=d0 \
        -netdev user,id=n0 -device virtio-net-pci,netdev=n0 \
        -device virtio-gpu-pci -device virtio-rng-pci -device virtio-keyboard-pci -display none \
        -monitor "unix:$SOCK,server=on,wait=off" || die "QEMU không khởi động được (xem $LOG)"
    local pid="$QG_LAST_PID" pg="$QG_LAST_PGID" rc=0 before
    echo "TAP version 13"
    wait_for "$LOG" '^# term: desktop=1' "$pid" 600 || rc=1
    if [ "$rc" = 0 ]; then wait_for "$LOG" '^shell>$' "$pid" 600 || rc=1; fi
    if [ "$rc" = 0 ]; then
        before="$(count "$LOG" '^shell>$')"
        type_text "echo truoc" >>"$KEYS" 2>&1 || rc=1
        sendkey_once "ret" >>"$KEYS" 2>&1 || rc=1
        wait_for "$LOG" '^# shell: echo truoc$' "$pid" 300 || rc=1
        wait_prompt_after "$LOG" "$pid" "${before:-0}" || rc=1
    fi
    if [ "$rc" = 0 ]; then
        before="$(count "$LOG" '^shell>$')"
        type_text "foo" >>"$KEYS" 2>&1 || rc=1
        sendkey_once "ctrl-c" >>"$KEYS" 2>&1 || rc=1
        wait_for "$LOG" '^# shell: huy dong$' "$pid" 300 || rc=1
        wait_prompt_after "$LOG" "$pid" "${before:-0}" || rc=1
    fi
    if [ "$rc" = 0 ]; then
        before="$(count "$LOG" '^shell>$')"
        type_text "echo ok" >>"$KEYS" 2>&1 || rc=1
        sendkey_once "ret" >>"$KEYS" 2>&1 || rc=1
        wait_for "$LOG" '^# shell: echo ok$' "$pid" 300 || rc=1
        wait_prompt_after "$LOG" "$pid" "${before:-0}" || rc=1
    fi
    qg_kill_group "$pg"
    wait "$pid" 2>/dev/null
    if [ "$rc" != 0 ]; then
        echo "# shell-ctrlc.sh: boot/tương tác không hoàn tất (xem $LOG)" >&2
    fi
    check_log "$LOG" "qemu"
    # Dấu hiệu boot sống: `# term: desktop=1` phải có; nếu không, các ca trên vô nghĩa.
    has "$LOG" '^# term: desktop=1'; tap $? "qemu: ảnh product-desktop lên termsrv desktop (term: desktop=1)"
    echo "1..$CHECKS"
    [ "$FAILS" = 0 ] && [ "$rc" = 0 ]
}

while [ $# -gt 0 ]; do
    case "$1" in
        --selftest) SELFTEST=1; shift ;;
        -h | --help)
            sed -n '2,36p' "$0" | sed 's/^# \{0,1\}//'
            exit 0
            ;;
        *) die "tham số lạ: $1" ;;
    esac
done

main
