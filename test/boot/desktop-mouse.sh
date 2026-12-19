#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **`KT-840`** (DM-15) — `desktop-mouse.sh`: bằng chứng **chuột/tablet** trên `product-desktop`
# (`termsrv_desktop`): kernel gán BAR cho `virtio-tablet-pci` (thiết bị input **thứ hai**, cùng
# device id với bàn phím), U-mode mở nó trên **cùng Frame 2 MiB** của bàn phím (leaf Input + 64
# KiB), `PointerState` scale `ABS_X/ABS_Y` → pixel, `hit_test` → `DesktopState` → gateway.
#
# # Ca dương (GPU + bàn phím + tablet)
#
#   * `# product term: desktop tablet=open` + `# term: desktop=1 … tablet=1` (kernel gán BAR,
#     U-mode mở được tablet);
#   * click QMP (`input-send-event`) vào **mục 1** panel Files ⇒ `desktop: click … hit=Files`,
#     `desktop: focus panel=Files index=0`, `desktop: select panel=Files index=1`;
#   * phím `ret` qua monitor mở Confirm ⇒ `desktop: confirm=open panel=Files index=1`; chụp PPM
#     và `desktop_ppm.py --confirm` kiểm dialog 360×112 (viền focus + tiêu đề + nhãn);
#   * click **nửa trái** dialog ⇒ `desktop: click … hit=confirm-ok` + `desktop: confirm=ok …`;
#   * click **panel Terminal** ⇒ `hit=Terminal` + `desktop: focus panel=Terminal index=0`;
#   * chụp PPM nữa ⇒ `desktop_ppm.py` (bảng màu UI đóng, 3 panel, đúng một focus, chữ, status).
#
# # Ca âm (không `-device virtio-tablet-pci`)
#
# Cùng ảnh, vắng tablet: `# product term: desktop tablet=nodev`, `# term: desktop=1 … tablet=0`
# và `shell` vẫn chạy qua UART — thiếu con trỏ **không** kéo sập desktop.
#
# Dùng:
#   bash test/boot/desktop-mouse.sh                    # build ảnh + 2 lần boot QEMU
#   KT840_SKIP_BUILD=1 bash test/boot/desktop-mouse.sh # dùng ảnh đã build
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=../../bin/lib/os-root.sh
. "$HERE/../../bin/lib/os-root.sh"
os_root_init "$HERE"
V2_ROOT="$OS_SRC"
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin:$PATH"
TARGET="riscv64gc-unknown-none-elf"
TD="${CARGO_TARGET_DIR:-$V2_ROOT/kernel/target}"
IMAGE="${KT840_IMAGE:-$TD/$TARGET/release/vifast-kbin-riscv64}"
FSUTIL="${KT840_FSUTIL:-$TD/release/vifast-fsutil}"
LOGDIR="${KT840_LOGDIR:-${V2_RUN_TMP:-${TMPDIR:-/tmp}}/kt840-desktop-mouse}"
SOCK="${TMPDIR:-/tmp}/kt840-mouse-$$.sock"
QMPSOCK="${TMPDIR:-/tmp}/kt840-mouse-$$.qmp"
POS_LOG="$LOGDIR/positive.log"
NEG_LOG="$LOGDIR/negative.log"
KBD_POS_LOG="$LOGDIR/positive-keys.log"
SHOT="$LOGDIR/mouse.ppm"
SHOT_CONFIRM="$LOGDIR/mouse-confirm.ppm"
TIMEOUT_DS=600
CHECKS=0
FAILS=0
QEMU=""
SBI=""
PYTHON=""

die() {
    echo "# desktop-mouse.sh: $*" >&2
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
    if [ "${KT840_SKIP_BUILD:-0}" = 1 ] && [ -f "$IMAGE" ]; then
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
    "$FSUTIL" put-file "$disk" /notes.txt "$LOGDIR/notes.txt" >/dev/null || return 1
    [ "$("$FSUTIL" get "$disk" /hello.txt 2>/dev/null)" = "ViFast desktop" ] || return 1
    [ "$("$FSUTIL" get "$disk" /notes.txt 2>/dev/null)" = "notes" ] || return 1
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

# **KT-849** — chờ `echo term-ok` **trả lời xong**: dòng `# shell: echo term-ok` phải được
# xuống dòng (prompt `shell>` kế tiếp tới sau lệnh) rồi mới kill QEMU. `grep`/`awk` coi EOF là
# hết dòng ⇒ nếu chỉ chờ dòng echo, kill ngay giữa hai `term.put` (`"term-ok"` / `"\n"`) sẽ nối
# dòng `qemu-system-…: terminating` vào cùng dòng làm `has '^# shell: echo term-ok$'` đỏ giả.
wait_echo_complete() { # <log> <pid>
    local waited=0
    while [ "$waited" -lt "$TIMEOUT_DS" ]; do
        if LC_ALL=C awk '
            /^# shell: echo term-ok$/ { seen = 1; next }
            seen && /^shell>$/ { found = 1 }
            END { exit(found ? 0 : 1) }' "$1" 2>/dev/null; then
            return 0
        fi
        kill -0 "$2" 2>/dev/null || return 1
        sleep 0.1
        waited=$((waited + 1))
    done
    return 1
}

# Boot dương: thêm `virtio-tablet-pci` + QMP; click chuột theo toạ độ pixel của render 640×480.
boot_mouse() {
    local disk="$LOGDIR/disk.mouse.img"
    seed_disk "$disk" || die "seed đĩa (mouse) bằng vifast-fsutil FAIL"
    # shellcheck source=/dev/null
    . "$HERE/qemu_guard.sh"
    qg_init || die "qemu_guard: không khởi tạo được"
    rm -f "$SOCK" "$QMPSOCK" "$SHOT" "$SHOT_CONFIRM" "$POS_LOG" 2>/dev/null
    qg_tmp "$SOCK" "$QMPSOCK"
    qg_start "$POS_LOG" 200 "$QEMU" -machine virt,aia=none,aclint=on -bios "$SBI" \
        -kernel "$IMAGE" -nographic -cpu rv64 -m 128M -smp 1 -no-reboot \
        -drive "file=$disk,if=none,id=d0,format=raw" \
        -device virtio-blk-pci,drive=d0 \
        -netdev user,id=n0 -device virtio-net-pci,netdev=n0 \
        -device virtio-gpu-pci -device virtio-rng-pci -device virtio-keyboard-pci -device virtio-tablet-pci \
        -display none \
        -monitor "unix:$SOCK,server=on,wait=off" \
        -qmp "unix:$QMPSOCK,server=on,wait=off" || {
        echo "# QEMU không khởi động được (mouse) — $POS_LOG" >&2
        return 1
    }
    local pid="$QG_LAST_PID" pg="$QG_LAST_PGID" rc=0
    wait_for "$POS_LOG" '^# product term: desktop tablet=open$' "$pid" || rc=1
    if [ "$rc" = 0 ]; then
        wait_for "$POS_LOG" '^# term: desktop=1 .*tablet=1$' "$pid" || rc=1
    fi
    if [ "$rc" = 0 ]; then
        wait_for "$POS_LOG" '^shell>$' "$pid" || rc=1
    fi
    # (1) click mục 1 panel Files: x=400,y=80 trong rect Files (385,32,247,249), hàng mục 1 tại
    # y = 32+24+16..+32 (child ListItem trực tiếp của Window Files).
    if [ "$rc" = 0 ]; then
        "$PYTHON" "$HERE/lib/qmp-input.py" "$QMPSOCK" click 400 80 \
            >>"$KBD_POS_LOG" 2>&1 || rc=1
    fi
    if [ "$rc" = 0 ]; then
        wait_for "$POS_LOG" 'desktop: click x=400 y=80 hit=Files$' "$pid" || rc=1
    fi
    if [ "$rc" = 0 ]; then
        wait_for "$POS_LOG" 'desktop: select panel=Files index=1$' "$pid" || rc=1
    fi
    if [ "$rc" = 0 ]; then
        wait_for "$POS_LOG" 'desktop: focus panel=Files index=0$' "$pid" || rc=1
    fi
    # (2) Ret mở Confirm cho mục 1 → chụp PPM dialog để `desktop_ppm.py --confirm` chấm.
    if [ "$rc" = 0 ]; then
        sendkey_once "ret" >>"$KBD_POS_LOG" 2>&1 || rc=1
    fi
    if [ "$rc" = 0 ]; then
        wait_for "$POS_LOG" 'desktop: confirm=open panel=Files index=1$' "$pid" || rc=1
    fi
    if [ "$rc" = 0 ]; then
        # Log `confirm=open` in ra TRƯỚC `render_desktop_full` (vẽ+flush ~vài chục ms) ⇒ chờ
        # một nhịp ngắn để scanout đã là khung có dialog trước khi chụp.
        sleep 1
        "$PYTHON" "$HERE/lib/screendump.py" "$SOCK" "$SHOT_CONFIRM" \
            "$LOGDIR/mouse-confirm-shot.json" >"$LOGDIR/mouse-confirm-screendump.log" 2>&1 || rc=1
    fi
    # (3) click nửa trái dialog (dx=140,dy=184,360×112 ⇒ (230,240)) = OK.
    if [ "$rc" = 0 ]; then
        "$PYTHON" "$HERE/lib/qmp-input.py" "$QMPSOCK" click 230 240 \
            >>"$KBD_POS_LOG" 2>&1 || rc=1
    fi
    if [ "$rc" = 0 ]; then
        wait_for "$POS_LOG" 'desktop: click x=230 y=240 hit=confirm-ok$' "$pid" || rc=1
    fi
    if [ "$rc" = 0 ]; then
        wait_for "$POS_LOG" 'desktop: confirm=ok panel=Files index=1$' "$pid" || rc=1
    fi
    # (4) click panel Terminal (x=100,y=100 nằm trong panel 0) ⇒ đổi focus.
    if [ "$rc" = 0 ]; then
        "$PYTHON" "$HERE/lib/qmp-input.py" "$QMPSOCK" click 100 100 \
            >>"$KBD_POS_LOG" 2>&1 || rc=1
    fi
    if [ "$rc" = 0 ]; then
        wait_for "$POS_LOG" 'desktop: click x=100 y=100 hit=Terminal$' "$pid" || rc=1
    fi
    if [ "$rc" = 0 ]; then
        wait_for "$POS_LOG" 'desktop: focus panel=Terminal index=0$' "$pid" || rc=1
    fi
    if [ "$rc" = 0 ]; then
        sleep 1
        "$PYTHON" "$HERE/lib/screendump.py" "$SOCK" "$SHOT" "$LOGDIR/mouse-shot.json" \
            >"$LOGDIR/mouse-screendump.log" 2>&1 || rc=1
    fi
    qg_kill_group "$pg"
    wait "$pid" 2>/dev/null
    return "$rc"
}

# Boot âm: cùng ảnh, **vắng** tablet (vẫn GPU + bàn phím); shell qua UART FIFO.
boot_no_tablet() {
    local disk="$LOGDIR/disk.notablet.img"
    local fifo="$LOGDIR/fifo.notablet.$$"
    seed_disk "$disk" || die "seed đĩa (no-tablet) bằng vifast-fsutil FAIL"
    mkfifo "$fifo" || die "không tạo được FIFO"
    : >"$NEG_LOG"
    (exec "$QEMU" -machine virt,aia=none,aclint=on -bios "$SBI" -kernel "$IMAGE" \
        -nographic -cpu rv64 -m 128M -smp 1 -no-reboot \
        -drive "file=$disk,if=none,id=d0,format=raw" \
        -device virtio-blk-pci,drive=d0 \
        -netdev user,id=n0 -device virtio-net-pci,netdev=n0 \
        -device virtio-gpu-pci -device virtio-rng-pci -device virtio-keyboard-pci \
        <"$fifo" >"$NEG_LOG" 2>&1) &
    local pid=$!
    exec 9<>"$fifo"
    local rc=0
    wait_for "$NEG_LOG" '^# product term: desktop tablet=nodev$' "$pid" || rc=1
    if [ "$rc" = 0 ]; then
        wait_for "$NEG_LOG" '^# term: desktop=1 .*tablet=0$' "$pid" || rc=1
    fi
    # **KT-849** — chỉ gửi lệnh sau khi shell **thực sự vào vòng đọc**: chờ (a) gateway desktop
    # sẵn sàng `# [UIGW] ready heap=`, (b) banner `# shell: input=ring` + prompt `shell>` (các
    # `put` khởi động của shell đã xong), rồi (c) `# term: get status=1 n=0` — evidence của
    # termsrv ở lần `term.get` đầu tiên (END): shell đã vào vòng đọc và termsrv đang phục vụ.
    # Không đếm `shell>`: ảnh desktop in mỗi dòng output của shell **hai lần** trên serial (bản
    # in trực tiếp + bản phản chiếu trong khung UI của gateway), nên `prompts >= 2` khớp ngay
    # lúc boot ⇒ bản cũ kill QEMU trước khi shell kịp trả lời (T2 KT-849: log có `get n=13`
    # nhưng thiếu `# shell: echo term-ok`). Sau khi gửi: chỉ xanh khi thấy đúng dòng echo.
    if [ "$rc" = 0 ]; then
        wait_for "$NEG_LOG" '^# \[UIGW\] ready heap=[0-9][0-9]*/[0-9][0-9]*$' "$pid" || rc=1
    fi
    if [ "$rc" = 0 ]; then
        wait_for "$NEG_LOG" '^# shell: input=ring va=0x' "$pid" || rc=1
    fi
    if [ "$rc" = 0 ]; then
        wait_for "$NEG_LOG" '^shell>$' "$pid" || rc=1
    fi
    if [ "$rc" = 0 ]; then
        wait_for "$NEG_LOG" '^# term: get status=1 n=0$' "$pid" || rc=1
    fi
    if [ "$rc" = 0 ]; then
        printf 'echo term-ok\n' >&9
        wait_echo_complete "$NEG_LOG" "$pid" || rc=1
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
    local pos_rc=0
    boot_mouse || pos_rc=1
    has "$POS_LOG" '^# product term: desktop tablet=open$'; tap $? "kernel gán BAR tablet (input thứ hai, cùng leaf Input + 64 KiB)"
    has "$POS_LOG" '^# term: desktop=1 .*tablet=1$'; tap $? "termsrv desktop=1 mở được tablet (tablet=1)"
    has "$POS_LOG" 'desktop: click x=400 y=80 hit=Files$'; tap $? "KT-840: click QMP vào mục Files ⇒ hit_test=Item panel Files"
    has "$POS_LOG" 'desktop: select panel=Files index=1$'; tap $? "KT-840: click chọn mục 1 panel Files (UiAction SelectionChanged)"
    has "$POS_LOG" 'desktop: focus panel=Files index=0$'; tap $? "KT-840: click đổi focus sang panel Files (UiAction FocusChanged)"
    has "$POS_LOG" 'desktop: confirm=open panel=Files index=1$'; tap $? "KT-840: phím Ret mở Confirm cho mục vừa click"
    if [ "$pos_rc" = 0 ] && [ -f "$SHOT_CONFIRM" ]; then
        "$PYTHON" "$HERE/desktop_ppm.py" "$SHOT_CONFIRM" --confirm >"$LOGDIR/mouse-confirm-ppm.log" 2>&1
        tap $? "screendump PPM lúc Confirm đạt desktop_ppm.py --confirm (dialog 360×112 căn giữa)"
    else
        tap 1 "screendump PPM lúc Confirm đạt desktop_ppm.py --confirm (boot/ảnh chụp hỏng — xem $POS_LOG)"
    fi
    has "$POS_LOG" 'desktop: click x=230 y=240 hit=confirm-ok$'; tap $? "KT-840: click nửa trái dialog Confirm ⇒ hit_test=ConfirmAccept"
    has "$POS_LOG" 'desktop: confirm=ok panel=Files index=1$'; tap $? "KT-840: click OK chấp nhận Confirm (UiAction ConfirmAccepted → gateway)"
    has "$POS_LOG" 'desktop: click x=100 y=100 hit=Terminal$'; tap $? "KT-840: click panel Terminal ⇒ hit_test=Panel Terminal"
    has "$POS_LOG" 'desktop: focus panel=Terminal index=0$'; tap $? "KT-840: click panel Terminal đổi focus (UiAction FocusChanged)"
    if [ "$pos_rc" = 0 ] && [ -f "$SHOT" ]; then
        "$PYTHON" "$HERE/desktop_ppm.py" "$SHOT" >"$LOGDIR/mouse-ppm.log" 2>&1
        tap $? "screendump PPM sau click đạt desktop_ppm.py (bảng màu UI đóng, 3 panel, focus, chữ)"
    else
        tap 1 "screendump PPM sau click đạt desktop_ppm.py (boot/ảnh chụp hỏng — xem $POS_LOG)"
    fi
    local neg_rc=0
    boot_no_tablet || neg_rc=1
    has "$NEG_LOG" '^# product term: desktop tablet=nodev$'; tap $? "vắng tablet ⇒ kernel báo tên tablet=nodev"
    has "$NEG_LOG" '^# term: desktop=1 .*tablet=0$'; tap $? "vắng tablet ⇒ desktop=1 vẫn lên, tablet=0 (fail-soft)"
    has "$NEG_LOG" '^# shell: echo term-ok$'; tap $? "vắng tablet ⇒ shell vẫn chạy + trả lời qua UART"
    echo "1..$CHECKS"
    if [ "$FAILS" -ne 0 ]; then
        echo "# desktop-mouse.sh: $FAILS/$CHECKS ca đỏ — log: $LOGDIR"
        exit 1
    fi
    echo "# desktop-mouse.sh: $CHECKS/$CHECKS ca xanh — PPM: $SHOT $SHOT_CONFIRM"
}

main
