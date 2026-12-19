#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **`KT-842`** — `editor.sh`: Editor buffer cố định + Clipboard nội bộ trên ảnh `product-desktop`
# (0 chạm `spec/`/`kernel/`; harness QEMU của task).
#
# # Phạm vi trung thực
#
# * Ảnh `product-desktop` (gpu + keyboard), 1 QEMU qua `qemu_guard.sh`; mọi phím qua HMP
#   `sendkey` (`tab`, `alt-e`, `alt-c`, `alt-v`, `ctrl-s`, `esc`, chữ thường).
# * **Mở/sửa/lưu**: `tab` focus Files → `alt-e` mở `hello.txt` (Editor trong panel Files),
#   gõ `edit-ok`, `ctrl-s` lưu (len=22), `alt-c` copy buffer (len=22), `alt-v` dán (len=44),
#   `ctrl-s` lưu (len=44), `esc` đóng.
# * **Copy tên tệp + dán**: `alt-c` khi Editor đóng copy tên tệp đang chọn (`hello.txt`, len=9),
#   `alt-e` mở lại, `alt-v` dán (len=53), `ctrl-s` lưu, `esc` đóng.
# * **Heap 0 tăng sau 10 lần mở/lưu**: chờ lease Local hết hạn (16 s) → warm-up `alt-e`,
#   `ctrl-s`, `esc` (lấy lại lease, cấp phát 1 lần ngoài chu kỳ đo) → chụp `heap=` từ marker
#   `editor op=close` → 10 chu kỳ `alt-e`, `ctrl-s`, `esc` → `heap=` cuối phải **bằng**
#   baseline, `< 57344` B (56 KiB) và `cap=65536`.
# * **Bền vững**: tắt QEMU rồi đọc đĩa bằng host `vifast-fsutil get /hello.txt` = nội dung
#   `S1S1 + "hello.txt"` (`S1 = "ViFast desktop\nedit-ok"`); `/notes.txt` còn nguyên.
# * **Vế đỏ trên mã cũ** (trước KT-842): không có `TermIn` Alt/Ctrl-S cho Editor, không có
#   marker `editor op=…`/Editor → dừng ở chờ marker mở tệp; các check Editor đỏ.
#
# Biến môi trường: `KT842_SKIP_BUILD`, `KT842_IMAGE`, `KT842_FSUTIL`, `KT842_LOGDIR`,
# `KT842_TIMEOUT_DS` (đơn vị 0,1 s cho mỗi chờ, mặc định 600 = 60 s).
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=../../bin/lib/os-root.sh
. "$HERE/../../bin/lib/os-root.sh"
os_root_init "$HERE"
V2_ROOT="$OS_SRC"
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin:$PATH"
TARGET="riscv64gc-unknown-none-elf"
TD="${CARGO_TARGET_DIR:-$V2_ROOT/kernel/target}"
IMAGE="${KT842_IMAGE:-$TD/$TARGET/release/vifast-kbin-riscv64}"
FSUTIL="${KT842_FSUTIL:-$TD/release/vifast-fsutil}"
LOGDIR="${KT842_LOGDIR:-${V2_RUN_TMP:-${TMPDIR:-/tmp}}/kt842-editor}"
DISK="$LOGDIR/disk.img"
SERIAL_LOG="$LOGDIR/serial.log"
QEMU_LOG="$LOGDIR/qemu.log"
KEYS_LOG="$LOGDIR/keys.log"
SOCK="${TMPDIR:-/tmp}/kt842-editor-$$.sock"
# **`KT-842`** — QMP cho phím nhấn/nhả tường minh (không hold 100 ms như HMP `sendkey`).
QMP_SOCK="${TMPDIR:-/tmp}/kt842-qmp-$$.sock"
TIMEOUT_DS="${KT842_TIMEOUT_DS:-600}"
HEAP_LIMIT=57344
CHECKS=0
FAILS=0
QEMU=""
SBI=""
PYTHON=""
QG_INIT=0

die() {
    echo "# editor.sh: $*" >&2
    exit 1
}

tap() { # <0|1> <mô tả>
    CHECKS=$((CHECKS + 1))
    if [ "$1" = 0 ]; then
        echo "ok $CHECKS $2"
    else
        echo "not ok $CHECKS $2"
        FAILS=$((FAILS + 1))
    fi
}

has() {
    LC_ALL=C grep -aq -- "$2" "$1" 2>/dev/null
}

count_re() { # <mẫu ERE> — số dòng khớp trong serial log (0 nếu chưa có)
    LC_ALL=C grep -acE -- "$1" "$SERIAL_LOG" 2>/dev/null || true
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
    if [ "${KT842_SKIP_BUILD:-0}" = 1 ] && [ -f "$IMAGE" ]; then
        return 0
    fi
    (cd "$V2_ROOT/kernel" &&
        cargo build -p vifast-kbin-riscv64 --target "$TARGET" --release \
            --features product-desktop) >"$LOGDIR/image-build.log" 2>&1 ||
        die "build ảnh product-desktop FAIL (xem $LOGDIR/image-build.log)"
    [ -f "$IMAGE" ] || die "không thấy ảnh sau build: $IMAGE"
}

build_fsutil() {
    if [ "${KT842_SKIP_BUILD:-0}" = 1 ] && [ -x "$FSUTIL" ]; then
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

# Gửi một dãy phím HMP (`sendkey`) qua monitor unix; đọc prompt sau mỗi phím và nghỉ 0.12 s
# để keyup (hold mặc định 100 ms của QEMU) và guest kịp xử lý tuần tự.
send_keys() { # <key>…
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
    time.sleep(0.12)
sock.close()
PYEOF
}

qmp_key() { # <combo>… — phím qua QMP `input-send-event` (xem `lib/qmp-key.py`)
    "$PYTHON" "$HERE/lib/qmp-key.py" "$QMP_SOCK" "$@" >>"$KEYS_LOG" 2>&1
}

wait_for() { # <log> <mẫu grep -a> <pid>
    local waited=0
    while [ "$waited" -lt "$TIMEOUT_DS" ]; do
        has "$1" "$2" && return 0
        kill -0 "$3" 2>/dev/null || return 1
        sleep 0.1
        waited=$((waited + 1))
    done
    return 1
}

wait_count() { # <mẫu ERE> <tối thiểu> <pid>
    local pattern="$1" want="$2" pid="$3" waited=0
    # Nhịp 0,05 s (KT-842) nhưng vẫn tối đa 60 s: 1200 nhịp = `TIMEOUT_DS` × 2.
    while [ "$waited" -lt $((TIMEOUT_DS * 2)) ]; do
        [ "$(count_re "$pattern")" -ge "$want" ] && return 0
        kill -0 "$pid" 2>/dev/null || return 1
        sleep 0.05
        waited=$((waited + 1))
    done
    return 1
}

last_heap() { # <mẫu dòng marker> — in "used/cap" của dòng cuối khớp
    LC_ALL=C grep -aoE -- "$1" "$SERIAL_LOG" 2>/dev/null | tail -1 |
        sed -E 's/.*heap=([0-9]+)\/([0-9]+)$/\1\/\2/'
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
    rm -f "$SOCK" "$QMP_SOCK" "$SERIAL_LOG" "$QEMU_LOG" "$KEYS_LOG" 2>/dev/null
    qg_tmp "$SOCK"
    qg_tmp "$QMP_SOCK"
    qg_start "$SERIAL_LOG" 200 "$QEMU" -machine virt,aia=none,aclint=on -bios "$SBI" \
        -kernel "$IMAGE" -nographic -cpu rv64 -m 128M -smp 1 -no-reboot \
        -drive "file=$DISK,if=none,id=d0,format=raw" \
        -device virtio-blk-pci,drive=d0 \
        -netdev user,id=n0 -device virtio-net-pci,netdev=n0 \
        -device virtio-gpu-pci -device virtio-rng-pci -device virtio-keyboard-pci -display none \
        -qmp "unix:$QMP_SOCK,server=on,wait=off" \
        -monitor "unix:$SOCK,server=on,wait=off" || {
        echo "# editor.sh: QEMU không khởi động được — $QEMU_LOG" >&2
        exit 1
    }
    local pid="$QG_LAST_PID" pg="$QG_LAST_PGID" rc=0
    wait_for "$SERIAL_LOG" '^# term: desktop=1' "$pid" || rc=1
    if [ "$rc" = 0 ]; then
        wait_for "$SERIAL_LOG" '^shell>$' "$pid" || rc=1
    fi

    # ---- 1/2: boot + heap ready ------------------------------------------------
    has "$SERIAL_LOG" '^# product term: desktop gpu=open input=open$'; tap $? "kernel gán BAR gpu+bàn phím (desktop gpu=open input=open)"
    local ready_line ready_used ready_cap
    ready_line="$(LC_ALL=C grep -aoE '# \[UIGW\] ready heap=[0-9]+/[0-9]+' "$SERIAL_LOG" | head -1)"
    ready_used="$(printf '%s' "$ready_line" | sed -E 's/.*heap=([0-9]+)\/([0-9]+)/\1/')"
    ready_cap="$(printf '%s' "$ready_line" | sed -E 's/.*heap=([0-9]+)\/([0-9]+)/\2/')"
    if [ -n "$ready_used" ] && [ -n "$ready_cap" ] && [ "$ready_cap" = 65536 ] && [ "$ready_used" -lt "$HEAP_LIMIT" ]; then
        tap 0 "ready heap=${ready_used}/${ready_cap} < 57344/65536"
    else
        tap 1 "ready heap=${ready_used:-?}/${ready_cap:-?} phải < 57344/65536"
    fi

    # ---- 3: Tab focus Files + Alt+E mở hello.txt --------------------------------
    if [ "$rc" = 0 ]; then
        send_keys tab
        wait_count 'desktop: focus panel=Files index=0$' 1 "$pid" || rc=1
    fi
    if [ "$rc" = 0 ]; then
        send_keys alt-e
        wait_count 'editor op=open ok=1 path=hello\.txt status=opened' 1 "$pid" || rc=1
    fi
    has "$SERIAL_LOG" 'editor op=open ok=1 path=hello\.txt status=opened'; tap $? "Alt+E mở hello.txt vào Editor (panel Files, mode Edit)"

    # ---- 4: gõ 'edit-ok' + Ctrl+S lưu (len=22) ----------------------------------
    if [ "$rc" = 0 ]; then
        send_keys e d i t minus o k
        send_keys ctrl-s
        wait_count 'editor op=save ok=1 path=hello\.txt len=22 status=saved' 1 "$pid" || rc=1
    fi
    has "$SERIAL_LOG" 'editor op=save ok=1 path=hello\.txt len=22 status=saved'; tap $? "gõ ký tự + Ctrl+S lưu nội dung mới (len=22, status=saved)"

    # ---- 5/6: Alt+C copy buffer + Alt+V dán + lưu (len=44) -----------------------
    if [ "$rc" = 0 ]; then
        send_keys alt-c
        wait_count 'editor op=copy ok=1 src=edit len=22' 1 "$pid" || rc=1
    fi
    has "$SERIAL_LOG" 'editor op=copy ok=1 src=edit len=22'; tap $? "Alt+C copy buffer Editor vào clipboard nội bộ (len=22)"
    if [ "$rc" = 0 ]; then
        send_keys alt-v
        wait_count 'editor op=paste ok=1 len=44 status=editing' 1 "$pid" || rc=1
    fi
    if [ "$rc" = 0 ]; then
        send_keys ctrl-s
        wait_count 'editor op=save ok=1 path=hello\.txt len=44 status=saved' 1 "$pid" || rc=1
    fi
    has "$SERIAL_LOG" 'editor op=paste ok=1 len=44 status=editing'; tap $? "Alt+V dán clipboard vào Editor (len=44)"
    has "$SERIAL_LOG" 'editor op=save ok=1 path=hello\.txt len=44 status=saved'; tap $? "Ctrl+S lưu sau khi dán (len=44)"

    # ---- 7/8: Esc đóng; Alt+C browse copy tên tệp; mở lại + dán + lưu (len=53) --
    if [ "$rc" = 0 ]; then
        send_keys esc
        wait_count 'editor op=close path=hello\.txt' 1 "$pid" || rc=1
    fi
    has "$SERIAL_LOG" 'editor op=close path=hello\.txt'; tap $? "Esc đóng Editor về Browse"
    if [ "$rc" = 0 ]; then
        send_keys alt-c
        wait_count 'editor op=copy ok=1 src=file len=9' 1 "$pid" || rc=1
    fi
    has "$SERIAL_LOG" 'editor op=copy ok=1 src=file len=9'; tap $? "Alt+C khi Browse copy tên tệp đang chọn (hello.txt, len=9)"
    if [ "$rc" = 0 ]; then
        send_keys alt-e
        wait_count 'editor op=open ok=1 path=hello\.txt status=opened' 2 "$pid" || rc=1
    fi
    if [ "$rc" = 0 ]; then
        send_keys alt-v
        wait_count 'editor op=paste ok=1 len=53 status=editing' 1 "$pid" || rc=1
    fi
    if [ "$rc" = 0 ]; then
        send_keys ctrl-s
        wait_count 'editor op=save ok=1 path=hello\.txt len=53 status=saved' 1 "$pid" || rc=1
    fi
    if [ "$rc" = 0 ]; then
        send_keys esc
        wait_count 'editor op=close path=hello\.txt' 2 "$pid" || rc=1
    fi
    has "$SERIAL_LOG" 'editor op=paste ok=1 len=53 status=editing' && has "$SERIAL_LOG" 'editor op=save ok=1 path=hello\.txt len=53 status=saved'; tap $? "mở lại + dán tên tệp + lưu (len=53)"

    # ---- 9: heap 0 B tăng sau 10 lần mở/sửa/lưu --------------------------------
    # Chờ lease TTL 15 s hết hạn ⇒ warm-up save lấy lại lease (cấp phát action/audit một lần
    # ngoài chu kỳ đo), lấy heap từ marker close của warm-up làm baseline.
    local heap0="" heap1="" ok_heap=1
    if [ "$rc" = 0 ]; then
        sleep 16
        qmp_key alt-e
        wait_count 'editor op=open ok=1 path=hello\.txt status=opened' 3 "$pid" || rc=1
    fi
    if [ "$rc" = 0 ]; then
        qmp_key ctrl-s
        wait_count 'editor op=save ok=1 path=hello\.txt len=53 status=saved' 2 "$pid" || rc=1
    fi
    if [ "$rc" = 0 ]; then
        qmp_key esc
        wait_count 'editor op=close path=hello\.txt' 3 "$pid" || rc=1
    fi
    if [ "$rc" = 0 ]; then
        sleep 0.2
        heap0="$(last_heap 'editor op=close path=hello\.txt len=0 heap=[0-9]+/[0-9]+')"
        # **KT-842** — đo bằng phím QMP (nhấn/nhả tường minh): HMP `sendkey` giữ phím ~100 ms
        # nên gửi dồn/sớm làm `alt` còn down khi `ctrl-s` tới ⇒ TermIn sinh `ESC+0x13`, lệnh lưu
        # bị nuốt (log `/tmp/kt842-lead4..7`); chờ marker từng phím ở nhịp chậm hơn thì 10 chu kỳ
        # vượt TTL lease Local 15 s ⇒ lần lưu cuối đi đường `audit` cấp phát 21144 (log
        # `/tmp/kt842-lead2/3`). QMP vừa không hold vừa nhanh: 10 chu kỳ mở/sửa/lưu < 15 s.
        local i=0
        while [ "$i" -lt 10 ] && [ "$rc" = 0 ]; do
            qmp_key alt-e
            wait_count 'editor op=open ok=1 path=hello\.txt status=opened' $((4 + i)) "$pid" || rc=1
            [ "$rc" = 0 ] || break
            qmp_key ctrl-s
            wait_count 'editor op=save ok=1 path=hello\.txt len=53 status=saved' $((3 + i)) "$pid" || rc=1
            [ "$rc" = 0 ] || break
            qmp_key esc
            wait_count 'editor op=close path=hello\.txt' $((4 + i)) "$pid" || rc=1
            i=$((i + 1))
        done
        sleep 0.2
        heap1="$(last_heap 'editor op=close path=hello\.txt len=0 heap=[0-9]+/[0-9]+')"
        local h0u h0c h1u h1c
        h0u="${heap0%%/*}"
        h0c="${heap0##*/}"
        h1u="${heap1%%/*}"
        h1c="${heap1##*/}"
        if [ -n "$heap0" ] && [ "$heap0" = "$heap1" ] && [ "$h0c" = 65536 ] && [ "$h1u" -lt "$HEAP_LIMIT" ]; then
            ok_heap=0
        fi
    fi
    if [ "$rc" = 0 ] && [ "$ok_heap" = 0 ]; then
        tap 0 "10 lần mở/sửa/lưu: heap ${heap0} -> ${heap1} (0 B tăng; < 57344/65536)"
    else
        tap 1 "10 lần mở/sửa/lưu: heap ${heap0:-?} -> ${heap1:-?} phải bằng nhau, 0 B tăng và < 57344/65536"
    fi

    if [ "$rc" = 0 ]; then
        sleep 0.2
    fi
    local final_line final_used final_cap
    # heap cuối: lấy từ marker bất kỳ có heap sau cùng.
    final_line="$(LC_ALL=C grep -aoE 'heap=[0-9]+/[0-9]+' "$SERIAL_LOG" | tail -1 | sed 's/^heap=//')"
    final_used="${final_line%%/*}"
    final_cap="${final_line##*/}"
    if [ -n "$final_used" ] && [ -n "$final_cap" ] && [ "$final_cap" = 65536 ] && [ "$final_used" -lt "$HEAP_LIMIT" ]; then
        tap 0 "heap cuối ${final_used}/${final_cap} < 57344/65536"
    else
        tap 1 "heap cuối ${final_used:-?}/${final_cap:-?} phải < 57344/65536"
    fi

    qg_kill_group "$pg"
    wait "$pid" 2>/dev/null

    # ---- 11/12: ground truth trên đĩa sau khi tắt QEMU ---------------------------
    local got expected
    expected="$(printf 'ViFast desktop\nedit-okViFast desktop\nedit-okhello.txt')"
    got="$("$FSUTIL" get "$DISK" /hello.txt 2>/dev/null)"
    if [ "$got" = "$expected" ]; then
        tap 0 "đĩa /hello.txt sau tắt QEMU = nội dung mới S1S1+hello.txt"
    else
        tap 1 "đĩa /hello.txt sau tắt QEMU phải = nội dung mới (got=$(printf '%s' "$got" | wc -c | tr -d ' ') B)"
    fi
    [ "$("$FSUTIL" get "$DISK" /notes.txt 2>/dev/null)" = "notes" ]; tap $? "/notes.txt không bị đụng"
    if ! has "$SERIAL_LOG" 'PANIC' && ! has "$SERIAL_LOG" '# term: panic'; then
        tap 0 "không PANIC trong serial"
    else
        tap 1 "không PANIC trong serial"
    fi

    echo "1..$CHECKS"
    if [ "$FAILS" -gt 0 ]; then
        echo "# editor.sh: $FAILS/$CHECKS ca đỏ — log: $LOGDIR" >&2
        return 1
    fi
    echo "# editor.sh: $CHECKS/$CHECKS ca xanh — serial: $SERIAL_LOG"
    return 0
}

main "$@"
