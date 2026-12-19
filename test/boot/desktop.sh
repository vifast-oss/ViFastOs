#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **`KT-829`** (DM-02/U3) — `desktop.sh`: bằng chứng **màn hình đồ hoạ sống** của ảnh
# `product-desktop` — `termsrv` (ô 6, biến thể `termsrv_desktop.elf`) mở **cả**
# `virtio-gpu` lẫn `virtio-keyboard` trong **cùng một tiến trình** với đường `term.vidl`,
# **vẽ desktop 3 panel thật** (Terminal/Files/Processes + status bar, `render_desktop_static`
# 0-heap, `KT-840`) phản chiếu output `shell` + cây Gateway, và nhận phím vật lý qua đường
# `inputsrv → TermIn → term.get` (cùng đường byte như phím UART qua ring).
#
# # Ca dương (đủ thiết bị)
#
# Kernel gán BAR gpu/bàn phím + cấp cap cho `termsrv` ⇒ log phải có
# `# product term: desktop gpu=open input=open`, rồi chính U-mode in
# `# term: desktop=1 …`. Runner gõ `echo term-ok` và `ls` qua **monitor `sendkey`**
# (bàn phím ảo QEMU — không qua UART) và đòi:
#
#   * serial xuất hiện `# shell: echo term-ok` (phím đồ hoạ đi trọn đường vào `shell`);
#   * **`KT-830`** — phím điều hướng qua `sendkey` thi hành máy trạng thái desktop trong
#     `termsrv` (`DesktopState`): `tab` ⇒ `# desktop: focus panel=Files index=0`, `down` ⇒
#     `# desktop: select panel=Files index=1`, `ret` ⇒ `# desktop: confirm=open …` rồi
#     `ret` lần hai ⇒ `# desktop: confirm=ok …` (renderer đa panel ở host test
#     `user/gpusrv/tests/render.rs`);
#   * serial liệt kê tệp đã seed trên đĩa FS (`hello.txt`, `notes.txt` + dòng `# shell: ls n=…`);
#   * `screendump` PPM được `desktop_ppm.py` (`KT-840`) chấm **cấu trúc desktop**: bảng màu
#     đóng 9 màu `COLOR_*`, đúng 3 panel (nền + viền, đúng một panel focus), chữ tiêu đề/mục
#     có mực, nền mục đang chọn, status bar + khe/lề nền BG sạch — không so từng bit glyph.
#
# # Ca âm (vắng cả hai thiết bị)
#
# Cùng ảnh, bỏ `-device virtio-gpu-pci`/`virtio-keyboard-pci`: kernel in
# `# product term: desktop gpu=nodev input=nodev`, `termsrv` rút về serial-only với
# `# term: desktop=0 stage=…`, và `shell` vẫn chạy + trả lời lệnh qua UART như ảnh
# `product-general` — desktop hỏng **không** được kéo sập đường serial.
#
# Dùng:
#   bash test/boot/desktop.sh                    # build ảnh + 2 lần boot QEMU
#   KT829_SKIP_BUILD=1 bash test/boot/desktop.sh # dùng ảnh đã build ở target dir
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=../../bin/lib/os-root.sh
. "$HERE/../../bin/lib/os-root.sh"
os_root_init "$HERE"
V2_ROOT="$OS_SRC"
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin:$PATH"
TARGET="riscv64gc-unknown-none-elf"
TD="${CARGO_TARGET_DIR:-$V2_ROOT/kernel/target}"
IMAGE="${KT829_IMAGE:-$TD/$TARGET/release/vifast-kbin-riscv64}"
FSUTIL="${KT829_FSUTIL:-$TD/release/vifast-fsutil}"
LOGDIR="${KT829_LOGDIR:-${V2_RUN_TMP:-${TMPDIR:-/tmp}}/kt829-desktop}"
SOCK="${TMPDIR:-/tmp}/kt829-desktop-$$.sock"
SHOT="$LOGDIR/desktop.ppm"
POS_LOG="$LOGDIR/positive.log"
NEG_LOG="$LOGDIR/negative.log"
KBD_POS_LOG="$LOGDIR/positive-keys.log"
TIMEOUT_DS=600   # 60 s cho mỗi chờ (boot General + init thiết bị + tương tác)
CHECKS=0
FAILS=0
QEMU=""
SBI=""
PYTHON=""

die() {
    echo "# desktop.sh: $*" >&2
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
    if [ "${KT829_SKIP_BUILD:-0}" = 1 ] && [ -f "$IMAGE" ]; then
        return 0
    fi
    (cd "$V2_ROOT/kernel" &&
        cargo build -p vifast-kbin-riscv64 --target "$TARGET" --release \
            --features product-desktop) >"$LOGDIR/image-build.log" 2>&1 ||
        die "build ảnh product-desktop FAIL (xem $LOGDIR/image-build.log)"
}

build_fsutil() {
    [ -x "$FSUTIL" ] && return 0
    (cd "$V2_ROOT" && CARGO_TARGET_DIR="$TD" cargo build --release -p vifast-fsutil) \
        >"$LOGDIR/fsutil-build.log" 2>&1 ||
        die "build vifast-fsutil FAIL (xem $LOGDIR/fsutil-build.log)"
}

seed_disk() { # <disk>
    local disk="$1"
    printf 'ViFast desktop\n' >"$LOGDIR/hello.txt"
    printf 'notes' >"$LOGDIR/notes.txt"
    rm -f "$disk"
    dd if=/dev/zero of="$disk" bs=1024 count=4096 >/dev/null 2>&1 || return 1
    "$FSUTIL" mkfs "$disk" >/dev/null || return 1
    "$FSUTIL" put-file "$disk" /hello.txt "$LOGDIR/hello.txt" >/dev/null || return 1
    # KT-835: Files đọc `/` thật; navigation Down cần mục thứ hai (`notes.txt`) thay fixture.
    "$FSUTIL" put-file "$disk" /notes.txt "$LOGDIR/notes.txt" >/dev/null || return 1
    # Đọc lại trên host trước khi boot (không tin bước ghi).
    [ "$("$FSUTIL" get "$disk" /hello.txt 2>/dev/null)" = "ViFast desktop" ] || return 1
    [ "$("$FSUTIL" get "$disk" /notes.txt 2>/dev/null)" = "notes" ] || return 1
}

# Gõ một chuỗi qua monitor HMP (`sendkey`) — phím **ảo** của QEMU, không qua UART.
# Ký tự ánh xạ sang tên phím QEMU (chữ/số giữ nguyên; `spc`/`minus`/`ret`).
type_via_monitor() { # <chuỗi>
    "$PYTHON" - "$SOCK" "$1" <<'PYEOF'
import socket, sys, time

sock_path, text = sys.argv[1], sys.argv[2]
KEYMAP = {" ": "spc", "-": "minus", ".": "dot", "/": "slash", "\n": "ret"}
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
    print("type_via_monitor: không nối được monitor", file=sys.stderr)
    sys.exit(1)
buf = b""
while b"(qemu)" not in buf:
    chunk = sock.recv(4096)
    if not chunk:
        print("type_via_monitor: monitor đóng sớm", file=sys.stderr)
        sys.exit(1)
    buf += chunk
for ch in text + "\n":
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

# Gõ **một** phím đơn qua monitor (tab/down/ret/esc) — cho ca `KT-830` (phím không phải ký tự).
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

# Boot dương: đủ iommu+blk+gpu+bàn phím; tương tác phím qua monitor; chụp PPM.
boot_positive() {
    local disk="$LOGDIR/disk.positive.img"
    seed_disk "$disk" || die "seed đĩa (positive) bằng vifast-fsutil FAIL"
    # shellcheck source=/dev/null
    . "$HERE/qemu_guard.sh"
    qg_init || die "qemu_guard: không khởi tạo được"
    rm -f "$SOCK" "$SHOT" "$POS_LOG" 2>/dev/null
    qg_tmp "$SOCK"
    qg_start "$POS_LOG" 200 "$QEMU" -machine virt,aia=none,aclint=on -bios "$SBI" \
        -kernel "$IMAGE" -nographic -cpu rv64 -m 128M -smp 1 -no-reboot \
        -drive "file=$disk,if=none,id=d0,format=raw" \
        -device virtio-blk-pci,drive=d0 \
        -netdev user,id=n0 -device virtio-net-pci,netdev=n0 \
        -device virtio-gpu-pci -device virtio-rng-pci -device virtio-keyboard-pci -display none \
        -monitor "unix:$SOCK,server=on,wait=off" || {
        echo "# QEMU không khởi động được (positive) — $POS_LOG" >&2
        return 1
    }
    local pid="$QG_LAST_PID" pg="$QG_LAST_PGID" rc=0
    wait_for "$POS_LOG" '^# term: desktop=1' "$pid" || rc=1
    if [ "$rc" = 0 ]; then
        wait_for "$POS_LOG" '^shell>$' "$pid" || rc=1
    fi
    if [ "$rc" = 0 ]; then
        type_via_monitor "echo term-ok" >>"$KBD_POS_LOG" 2>&1 || rc=1
        wait_for "$POS_LOG" '^# shell: echo term-ok$' "$pid" || rc=1
    fi
    if [ "$rc" = 0 ]; then
        type_via_monitor "ls" >>"$KBD_POS_LOG" 2>&1 || rc=1
        wait_for "$POS_LOG" '# shell: ls n=' "$pid" || rc=1
    fi
    # **`KT-830`** — phím điều hướng: Tab đổi focus sang Files, Down chọn mục 1, Ret mở
    # Confirm, Ret lần hai chấp nhận (mọi dòng bằng chứng in từ UiAction trong termsrv).
    if [ "$rc" = 0 ]; then
        sendkey_once "tab" >>"$KBD_POS_LOG" 2>&1 || rc=1
        wait_for "$POS_LOG" 'desktop: focus panel=Files index=0$' "$pid" || rc=1
    fi
    if [ "$rc" = 0 ]; then
        sendkey_once "down" >>"$KBD_POS_LOG" 2>&1 || rc=1
        wait_for "$POS_LOG" 'desktop: select panel=Files index=1$' "$pid" || rc=1
    fi
    if [ "$rc" = 0 ]; then
        sendkey_once "ret" >>"$KBD_POS_LOG" 2>&1 || rc=1
        wait_for "$POS_LOG" 'desktop: confirm=open panel=Files index=1$' "$pid" || rc=1
    fi
    if [ "$rc" = 0 ]; then
        sendkey_once "ret" >>"$KBD_POS_LOG" 2>&1 || rc=1
        wait_for "$POS_LOG" 'desktop: confirm=ok panel=Files index=1$' "$pid" || rc=1
    fi
    if [ "$rc" = 0 ]; then
        "$PYTHON" "$HERE/lib/screendump.py" "$SOCK" "$SHOT" "$LOGDIR/desktop-shot.json" \
            >"$LOGDIR/desktop-screendump.log" 2>&1 || rc=1
    fi
    qg_kill_group "$pg"
    wait "$pid" 2>/dev/null
    return "$rc"
}

# Boot âm: cùng ảnh, vắng gpu/bàn phím; `shell` qua UART (FIFO như product-general.sh).
boot_negative() {
    local disk="$LOGDIR/disk.negative.img"
    local fifo="$LOGDIR/fifo.negative.$$"
    seed_disk "$disk" || die "seed đĩa (negative) bằng vifast-fsutil FAIL"
    mkfifo "$fifo" || die "không tạo được FIFO"
    : >"$NEG_LOG"
    (exec "$QEMU" -machine virt,aia=none,aclint=on -bios "$SBI" -kernel "$IMAGE" \
        -nographic -cpu rv64 -m 128M -smp 1 -no-reboot \
        -drive "file=$disk,if=none,id=d0,format=raw" \
        -device virtio-blk-pci,drive=d0 \
        -netdev user,id=n0 -device virtio-net-pci,netdev=n0 \
        <"$fifo" >"$NEG_LOG" 2>&1) &
    local pid=$!
    exec 9<>"$fifo"
    local rc=0
    wait_for "$NEG_LOG" '^# term: desktop=0' "$pid" || rc=1
    if [ "$rc" = 0 ]; then
        wait_for "$NEG_LOG" '^shell>$' "$pid" || rc=1
    fi
    if [ "$rc" = 0 ]; then
        printf 'echo term-ok\n' >&9
        wait_for "$NEG_LOG" '^# shell: echo term-ok$' "$pid" || rc=1
    fi
    exec 9>&-
    exec 9<&-
    kill "$pid" 2>/dev/null
    wait "$pid" 2>/dev/null
    rm -f "$fifo"
    return "$rc"
}

main() {
    mkdir -p "$LOGDIR" || die "không tạo được $LOGDIR"
    find_tools
    build_image
    build_fsutil
    echo "TAP version 13"
    # ---- ca dương -------------------------------------------------------------
    local pos_rc=0
    boot_positive || pos_rc=1
    has "$POS_LOG" '^# product term: desktop gpu=open input=open$'; tap $? "kernel gán BAR gpu+bàn phím (desktop gpu=open input=open)"
    has "$POS_LOG" '^# term: desktop=1'; tap $? "termsrv desktop tự báo cáo desktop=1 (U-mode mở được GPU+bàn phím)"
    has "$POS_LOG" '^# shell: echo term-ok$'; tap $? "phím đồ hoạ sendkey echo term-ok tới shell (qua termsrv term.get)"
    has "$POS_LOG" '# shell: ls n='; tap $? "shell ls qua phím đồ hoạ trả lời danh sách FS"
    has "$POS_LOG" 'hello.txt'; tap $? "danh sách FS chứa tệp đã seed (hello.txt)"
    has "$POS_LOG" 'desktop: focus panel=Files index=0$'; tap $? "KT-830: Tab đổi focus sang panel Files (UiAction)"
    has "$POS_LOG" 'desktop: select panel=Files index=1$'; tap $? "KT-830: Down chọn mục 1 trong panel Files"
    has "$POS_LOG" 'desktop: confirm=open panel=Files index=1$'; tap $? "KT-830: Ret mở Confirm cho mục đã chọn"
    has "$POS_LOG" 'desktop: confirm=ok panel=Files index=1$'; tap $? "KT-830: Ret lần hai chấp nhận Confirm"
    if [ "$pos_rc" = 0 ] && [ -f "$SHOT" ]; then
        "$PYTHON" "$HERE/desktop_ppm.py" "$SHOT" >"$LOGDIR/desktop-ppm.log" 2>&1
        tap $? "screendump PPM đạt kiểm cấu trúc desktop_ppm.py (bảng màu UI đóng, 3 panel, focus, mực chữ)"
    else
        tap 1 "screendump PPM đạt kiểm cấu trúc desktop_ppm.py (boot dương hỏng — xem $POS_LOG)"
    fi
    # ---- ca âm ---------------------------------------------------------------
    local neg_rc=0
    boot_negative || neg_rc=1
    has "$NEG_LOG" '^# product term: desktop gpu=nodev input=nodev$'; tap $? "kernel báo gpu=nodev input=nodev khi vắng thiết bị"
    has "$NEG_LOG" '^# term: desktop=0'; tap $? "termsrv rút về serial-only có tên (desktop=0)"
    if has "$NEG_LOG" '^# term: desktop=1'; then tap 1 "không giả báo desktop=1 khi vắng thiết bị"; else tap 0 "không giả báo desktop=1 khi vắng thiết bị"; fi
    has "$NEG_LOG" '^# shell: echo term-ok$'; tap $? "shell vẫn chạy và trả lời lệnh qua UART khi vắng thiết bị đồ hoạ"
    [ "$neg_rc" = 0 ]; tap $? "boot âm hoàn tất trong trần thời gian (không treo)"
    echo "1..$CHECKS"
    if [ "$FAILS" -gt 0 ]; then
        echo "# desktop.sh: $FAILS/$CHECKS ca đỏ — log: $LOGDIR" >&2
        return 1
    fi
    echo "# desktop.sh: $CHECKS/$CHECKS ca xanh — PPM: $SHOT"
    return 0
}

main "$@"
