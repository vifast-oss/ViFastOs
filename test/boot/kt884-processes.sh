#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **`KT-884`** — Processes thật: nguồn `PS_REPLY` (kernel đọc `Machine::tcb_state`) → panel
# Processes của **Native** và **Web** cùng cây Gateway, có refresh khi process sinh/diệt.
#
# # Bằng chứng (TAP — 1 boot `product-desktop`, 0 relay)
#   1. kernel cấp cap cho termsrv: `# product term: proc ps ep=33 reply=34 caps=1`;
#   2. U-mode nhận `PS_REPLY` thật: `# [UIGW] proc refresh n=3 seq=N` + 3 dòng
#      `# [UIGW] proc item i=<i> pid=<pid> state=<Tên>` (3 dịch vụ nền của `PS_REPLY`);
#   3. đối chiếu nguồn thật: gõ `ps` qua bàn phím ảo (monitor `sendkey`) → tập pid trong
#      `# shell: ps n=3` + `  pid=… state=…` **trùng** tập pid mà panel Process hiển thị;
#   4. Web: WS guest-direct (`ws://…/ws?role=remote&id=1`) Attach ⇒ Snapshot có Window
#      `Processes` với đúng các `ListItem` `pid=… state=…` (cùng cây, không fixture);
#   5. refresh: `spawn /spin.elf` ⇒ `# [UIGW] proc refresh n=4` + item pid mới
#      `state=Ready|Running`; Snapshot WS có 4 mục; `kill <pid>` ⇒ refresh n=3, mục mới biến mất;
#      Snapshot WS trở lại 3 mục;
#   6. Native vẽ thật: `screendump` + `desktop_ppm.py --processes` đòi mực chữ hàng mục
#      (`COLOR_FG_ITEM`) trong panel Processes (không rỗng);
#   7. biên bộ nhớ: `# [UIGW] stats … heap=<used>/65536` với `used<60000`, 0 `alloc fail`/`PANIC`;
#   8. **0 parse `ps`/console**: nguồn `termsrv_qemu.rs`/`proc_panel.rs` và ELF
#      `termsrv_desktop.elf` không chứa `ps n=`/`# shell: ps` (dữ liệu đi qua `PS_REQ_TERM`/
#      `PS_REPLY` trên endpoint kernel, không đọc chữ shell in);
#   9. thoát sạch: `# product halt: shell_exit=0`, 0 dòng `PANIC`.
#
# Đỏ-trước (K7): trên mã base `6853301b`, `termsrv` không có `PS_REQ_TERM`/refresh Processes ⇒
# thiếu mọi marker `# product term: proc ps …`/`# [UIGW] proc refresh/item …`, snapshot WS có
# Window Processes rỗng ⇒ checks 1–6 đỏ.
#
# Dùng:
#   bash test/boot/kt884-processes.sh                 # build ảnh product-desktop + 1 boot QEMU
#   KT884_SKIP_BUILD=1 KT884_LOGDIR=/tmp/kt884 bash test/boot/kt884-processes.sh
# Biến môi trường: KT884_TARGET (mặc định target-task/kt884), KT884_IMAGE, KT884_FSUTIL,
#   KT884_ELFS, KT884_LOGDIR, KT884_SKIP_BUILD.
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=../../bin/lib/os-root.sh
. "$HERE/../../bin/lib/os-root.sh"
os_root_init "$HERE"
V2_ROOT="$OS_SRC"
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin:$PATH"
TARGET="riscv64gc-unknown-none-elf"
TD="${KT884_TARGET:-$V2_ROOT/target-task/kt884}"
case "$TD" in /*) ;; *) TD="$V2_ROOT/$TD" ;; esac
IMAGE="${KT884_IMAGE:-$TD/$TARGET/release/vifast-kbin-riscv64}"
FSUTIL="${KT884_FSUTIL:-$TD/release/vifast-fsutil}"
ELFS="${KT884_ELFS:-$TD/$TARGET/release/user-elfs}"
LOGDIR="${KT884_LOGDIR:-${V2_RUN_TMP:-${TMPDIR:-/tmp}}/kt884-processes}"
DISK="$LOGDIR/disk.img"
LOG="$LOGDIR/serial.log"
SHOT="$LOGDIR/processes.ppm"
PPM_LOG="$LOGDIR/desktop-ppm.log"
SOCK="${TMPDIR:-/tmp}/kt884-proc-$$.sock"
HOSTPORT=""
TIMEOUT_DS=300
CHECKS=0
FAILS=0
QEMU=""
SBI=""
PYTHON=""
NODE=""
QEMU_PID=""
QEMU_PGID=""
QG_INIT=0

die() {
    echo "# kt884-processes.sh: $*" >&2
    exit 2
}
good() {
    CHECKS=$((CHECKS + 1))
    echo "ok $CHECKS - $1"
}
bad() {
    CHECKS=$((CHECKS + 1))
    FAILS=$((FAILS + 1))
    echo "not ok $CHECKS - $1"
}
has_log() { LC_ALL=C grep -aqE -- "$1" "$LOG" 2>/dev/null; }

find_tools() {
    QEMU="$(command -v qemu-system-riscv64 || true)"
    [ -n "$QEMU" ] || die "không có qemu-system-riscv64"
    PYTHON="$(command -v python3 || true)"
    [ -n "$PYTHON" ] || die "không có python3"
    NODE="$(command -v node || true)"
    [ -n "$NODE" ] || die "không có node (cần WebSocket toàn cục >= 22)"
    "$NODE" -e 'process.exit(typeof WebSocket === "function" ? 0 : 1)' 2>/dev/null ||
        die "node $("$NODE" --version 2>/dev/null) không có WebSocket toàn cục (cần >= 22)"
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
    if [ "${KT884_SKIP_BUILD:-0}" = 1 ] && [ -f "$IMAGE" ]; then
        return 0
    fi
    (cd "$V2_ROOT/kernel" &&
        CARGO_TARGET_DIR="$TD" cargo build -p vifast-kbin-riscv64 --target "$TARGET" \
            --release --features product-desktop) >"$LOGDIR/image-build.log" 2>&1 ||
        die "build ảnh product-desktop FAIL (xem $LOGDIR/image-build.log)"
}

build_fsutil() {
    [ -x "$FSUTIL" ] && return 0
    (cd "$V2_ROOT" && CARGO_TARGET_DIR="$TD" cargo build --release -p vifast-fsutil) \
        >"$LOGDIR/fsutil-build.log" 2>&1 || die "build vifast-fsutil FAIL"
}

pick_port() {
    "$PYTHON" - <<'PY'
import socket
s = socket.socket()
s.bind(('127.0.0.1', 0))
print(s.getsockname()[1])
s.close()
PY
}

# `seed_disk <đĩa>`: mkfs + tệp thật cho FS/panel Files + `/spin.elf` cho `spawn` (con sống).
seed_disk() {
    local disk="$1"
    printf 'ViFast desktop\n' >"$LOGDIR/hello.txt"
    rm -f "$disk"
    dd if=/dev/zero of="$disk" bs=1024 count=4096 >/dev/null 2>&1 || return 1
    "$FSUTIL" mkfs "$disk" >/dev/null || return 1
    "$FSUTIL" put-file "$disk" /hello.txt "$LOGDIR/hello.txt" >/dev/null || return 1
    "$FSUTIL" put-file "$disk" /spin.elf "$ELFS/spin.elf" >/dev/null || return 1
    "$FSUTIL" get "$disk" /spin.elf >"$LOGDIR/seed-spin.out" || return 1
    cmp -s "$LOGDIR/seed-spin.out" "$ELFS/spin.elf" || return 1
}

# Gõ chuỗi qua monitor HMP (`sendkey`) — phím ảo QEMU, không phải UART; cùng khuôn desktop.sh.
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

wait_log() { # <regex> <timeout_s>
    local pat="$1" secs="$2" i=0 n=$(( $2 * 10 ))
    while [ "$i" -lt "$n" ]; do
        has_log "$pat" && return 0
        if [ -n "${QEMU_PID:-}" ] && ! kill -0 "$QEMU_PID" 2>/dev/null; then
            return 1
        fi
        sleep 0.1
        i=$((i + 1))
    done
    return 1
}

# Chờ mẫu chỉ xuất hiện ở các dòng **sau** dòng `from` (không ăn dòng cũ của lệnh trước).
wait_after() { # <from_line> <regex> <timeout_s>
    local from="$1" pat="$2" secs="$3" i=0 n=$(( $3 * 10 ))
    while [ "$i" -lt "$n" ]; do
        if [ -f "$LOG" ] && tail -n "+$((from + 1))" "$LOG" | LC_ALL=C grep -aqE -- "$pat"; then
            return 0
        fi
        if [ -n "${QEMU_PID:-}" ] && ! kill -0 "$QEMU_PID" 2>/dev/null; then
            return 1
        fi
        sleep 0.1
        i=$((i + 1))
    done
    return 1
}

log_lines() { wc -l <"$LOG" 2>/dev/null | tr -d ' '; }

# pid (sắp xếp) từ các dòng `  pid=<n> state=…` của shell `ps` sau dòng `from`.
ps_pids_from() {
    tail -n "+$(( $1 + 1 ))" "$LOG" | LC_ALL=C grep -aE '^  pid=[0-9]+ state=' |
        sed -n 's/^  pid=\([0-9][0-9]*\) state=.*/\1/p' | sort -n | tr '\n' ' '
}

# pid (sắp xếp) từ các dòng `# [UIGW] proc item i=… pid=… state=…` sau dòng `from`.
proc_pids_from() {
    tail -n "+$(( $1 + 1 ))" "$LOG" | LC_ALL=C grep -aE '^# \[UIGW\] proc item i=[0-9]+ pid=[0-9]+ state=' |
        sed -n 's/.*pid=\([0-9][0-9]*\) state=.*/\1/p' | sort -n | tr '\n' ' '
}

# Chạy WS client guest-direct, in Snapshot Window Processes ra `$1` (`PROCITEM …`).
ws_snapshot() { # <outfile>
    local out="$1" close_before close_after i
    close_before="$(LC_ALL=C grep -a -c 'ws close .* clients=0' "$LOG" 2>/dev/null || true)"
    "$NODE" "$HERE/lib/kt884_proc_snapshot.js" --url-base "ws://127.0.0.1:${HOSTPORT}" \
        --proto "$V2_ROOT/tools/vifast-uigw/web/proto.js" --timeout-ms 8000 >"$out" 2>"$out.err"
    local rc=$?
    [ "$rc" = 0 ] || return 1
    # Chờ guest thấy WS đóng hẳn (giải phóng slot) trước khi mở kết nối kế.
    i=0
    while [ "$i" -lt 40 ]; do
        close_after="$(LC_ALL=C grep -a -c 'ws close .* clients=0' "$LOG" 2>/dev/null || true)"
        [ "${close_after:-0}" -gt "${close_before:-0}" ] && break
        sleep 0.1
        i=$((i + 1))
    done
    return 0
}

cleanup() {
    local rc=$?
    trap - EXIT INT TERM
    if [ "$QG_INIT" = 1 ] && [ -n "${QEMU_PGID:-}" ]; then
        qg_kill_group "$QEMU_PGID"
    fi
    if [ -n "${QEMU_PID:-}" ]; then
        wait "$QEMU_PID" 2>/dev/null
    fi
    if [ "$QG_INIT" = 1 ]; then
        qg_cleanup 2>/dev/null || true
    fi
    exit "$rc"
}

main() {
    mkdir -p "$LOGDIR" || die "không tạo được $LOGDIR"
    find_tools
    build_image
    build_fsutil
    [ -f "$IMAGE" ] || die "không thấy ảnh $IMAGE"
    [ -f "$ELFS/spin.elf" ] || die "không thấy $ELFS/spin.elf (build.rs phải xuất artefact U-mode)"
    HOSTPORT="$(pick_port)" || die "không lấy được cổng host trống"
    seed_disk "$DISK" || die "seed đĩa bằng vifast-fsutil FAIL"
    rm -f "$LOG" "$SHOT" "$PPM_LOG"
    echo "TAP version 13"
    echo "# kt884-processes.sh: hostfwd 127.0.0.1:$HOSTPORT → guest:8080; log $LOG"

    # shellcheck source=/dev/null
    . "$HERE/qemu_guard.sh"
    qg_init || die "qemu_guard: không khởi tạo được"
    QG_INIT=1
    trap cleanup EXIT INT TERM
    qg_tmp "$SOCK"
    qg_start "$LOG" 400 "$QEMU" -machine virt,aia=none,aclint=on -bios "$SBI" \
        -kernel "$IMAGE" -nographic -cpu rv64 -m 128M -smp 1 -no-reboot \
        -drive "file=$DISK,if=none,id=d0,format=raw" -device virtio-blk-pci,drive=d0 \
        -netdev "user,id=n0,hostfwd=tcp:127.0.0.1:${HOSTPORT}-:8080" \
        -device virtio-net-pci,netdev=n0 \
        -device virtio-gpu-pci -device virtio-keyboard-pci -display none \
        -monitor "unix:$SOCK,server=on,wait=off" ||
        die "QEMU không khởi động được (xem $LOG)"
    QEMU_PID="$QG_LAST_PID"
    QEMU_PGID="$QG_LAST_PGID"

    # ---- 1) boot + kernel cấp cap PS/reply riêng cho termsrv ---------------------------
    local boot_ok=0
    if wait_log '^# term: desktop=1' 90 && wait_log '^# product term: proc ps ep=33 reply=34 caps=1$' 30; then
        boot_ok=1
    fi
    if [ "$boot_ok" = 1 ]; then
        good "boot: kernel cấp ep::PS (ô 33) + reply riêng (ô 34) cho termsrv (không dùng chung ep::REPLY)"
    else
        bad "boot: thiếu '# term: desktop=1' hoặc '# product term: proc ps ep=33 reply=34 caps=1'"
    fi
    if wait_log '^# \[UIGW\] proc refresh n=3 seq=[0-9]+' 30; then
        good "nguồn thật: U-mode refresh Processes lần đầu từ PS_REPLY (n=3 dịch vụ nền)"
    else
        bad "thiếu marker '# [UIGW] proc refresh n=3 seq=…' (nguồn PS_REPLY chưa chạy)"
    fi
    if wait_log '^# \[UIGW\] proc item i=2 pid=[0-9]+ state=[A-Za-z]+' 10; then
        good "panel Processes có 3 mục pid/state thật (# [UIGW] proc item i=0..2)"
    else
        bad "thiếu đủ 3 dòng '# [UIGW] proc item i=0..2 pid=… state=…'"
    fi
    if wait_log '^shell>$' 60 && wait_log '^# \[UIGW\] ws listen port=8080 ok=1' 30; then
        good "shell u-mode lên + WS guest-direct listener 8080 sẵn sàng"
    else
        bad "thiếu 'shell>' hoặc '# [UIGW] ws listen port=8080 ok=1'"
    fi
    # Tên trạng thái phải thuộc bảng TcbState (cùng bảng shell ps).
    if tail -n +1 "$LOG" | LC_ALL=C grep -aE '^# \[UIGW\] proc item i=[0-9]+ pid=[0-9]+ state=' |
        LC_ALL=C grep -avE 'state=(Inactive|Ready|Running|BlockedOnSend|BlockedOnRecv|BlockedOnReply|BlockedOnNotification|BlockedOnAddress|Sleeping|Stopping|Dead|Unknown)( suspended)?$' | head -1 | grep -q .; then
        bad "proc item có state ngoài bảng TcbState"
    else
        good "mọi proc item có state thuộc bảng TcbState (cùng shell ps)"
    fi

    # ---- 2) đối chiếu với shell `ps` (nguồn độc lập: gõ bàn phím ảo) ---------------------
    local l0 ps_ok=0 shell_ps_pids="" proc_item_pids=""
    l0="$(log_lines)"
    type_via_monitor "ps" || true
    if wait_after "$l0" '^# shell: ps n=3$' 30; then
        ps_ok=1
        good "shell ps (phím ảo monitor): n=3 (3 dịch vụ nền)"
    else
        bad "shell không trả '# shell: ps n=3' sau khi gõ 'ps' qua monitor"
    fi
    shell_ps_pids="$(ps_pids_from "$l0")"
    proc_item_pids="$(proc_pids_from 0)"
    if [ -n "$shell_ps_pids" ] && [ "$shell_ps_pids" = "$proc_item_pids" ]; then
        good "pid panel Processes = pid shell ps thật ($shell_ps_pids)"
    else
        bad "pid panel Processes ('$proc_item_pids') ≠ pid shell ps ('$shell_ps_pids')"
    fi

    # ---- 3) Web: Snapshot WS guest-direct có Window Processes + ListItem thật ------------
    local snap1="$LOGDIR/snap1.txt" ws1=0
    if ws_snapshot "$snap1"; then
        if LC_ALL=C grep -aqE '^PROCITEM i=2 pid=[0-9]+ state=' "$snap1"; then
            ws1=1
            good "Web (WS guest-direct): Snapshot Window Processes có 3 ListItem pid/state"
        else
            bad "Snapshot WS thiếu 3 PROCITEM (xem $snap1)"
        fi
        local ws_pids
        ws_pids="$(LC_ALL=C grep -aE '^PROCITEM i=[0-9]+ pid=' "$snap1" |
            sed -n 's/^PROCITEM i=[0-9]* pid=\([0-9][0-9]*\) state=.*/\1/p' | sort -n | tr '\n' ' ')"
        if [ "$ws1" = 1 ] && [ -n "$ws_pids" ] && [ "$ws_pids" = "$shell_ps_pids" ]; then
            good "Web cùng cây: pid ListItem = pid shell ps thật ($ws_pids)"
        else
            bad "Web pid ListItem ('$ws_pids') ≠ pid shell ps ('$shell_ps_pids')"
        fi
    else
        bad "WS client guest-direct không lấy được Snapshot (xem $snap1.err)"
    fi

    # ---- 4) refresh: spawn /spin.elf ⇒ panel có thêm pid mới (state Ready/Running) -------
    l0="$(log_lines)"
    type_via_monitor "spawn /spin.elf" || true
    local spid=""
    if wait_after "$l0" '^# shell: spawn path=/spin\.elf pid=[0-9]+ argv n=1$' 60; then
        spid="$(tail -n "+$((l0 + 1))" "$LOG" | LC_ALL=C grep -aE '^# shell: spawn path=/spin\.elf pid=[0-9]+' |
            head -1 | sed -n 's/.* pid=\([0-9][0-9]*\).*/\1/p')"
    fi
    if [ -n "$spid" ]; then
        good "spawn /spin.elf qua phím ảo: shell trả pid=$spid"
    else
        bad "spawn /spin.elf không trả pid (thiếu '# shell: spawn path=/spin.elf pid=N argv n=1')"
    fi
    if [ -n "$spid" ] && wait_after "$l0" '^# \[UIGW\] proc refresh n=4 seq=[0-9]+' 30 &&
        tail -n "+$((l0 + 1))" "$LOG" | LC_ALL=C grep -aqE "^# \[UIGW\] proc item i=3 pid=${spid} state=(Ready|Running)\$"; then
        good "refresh khi spawn: proc refresh n=4 + item i=3 pid=$spid state=Ready|Running"
    else
        bad "panel Processes không refresh thêm pid=$spid sau spawn (thiếu proc refresh n=4 / item)"
    fi
    local snap2="$LOGDIR/snap2.txt"
    # (WS thấy cây mới — kết nối mới nhận Snapshot tươi)
    if ws_snapshot "$snap2" && LC_ALL=C grep -aqE "^PROCITEM i=3 pid=${spid} state=(Ready|Running)\$" "$snap2"; then
        good "Web refresh: Snapshot WS có 4 mục, thêm PROCITEM pid=$spid"
    else
        bad "Snapshot WS sau spawn không có 4 mục/pid=$spid (xem $snap2)"
    fi
    # `ps` phải thấy con mới (nguồn kernel thật, không chỉ panel).
    l0="$(log_lines)"
    type_via_monitor "ps" || true
    if wait_after "$l0" '^# shell: ps n=4$' 30; then
        good "shell ps sau spawn: n=4 (con mới sống thật trong Machine)"
    else
        bad "shell ps sau spawn không trả '# shell: ps n=4'"
    fi

    # ---- 5) refresh khi kill: pid mới biến mất khỏi panel + cây Web ----------------------
    local l_del_before
    l_del_before="$(log_lines)"
    type_via_monitor "kill $spid" || true
    if wait_after "$l_del_before" "^# shell: kill pid=${spid} code=0\$" 30; then
        good "kill $spid: procsrv/kernel trả code=0"
    else
        bad "kill $spid không trả code=0"
    fi
    if wait_after "$l_del_before" '^# \[UIGW\] proc refresh n=3 seq=[0-9]+' 30 &&
        ! tail -n "+$((l_del_before + 1))" "$LOG" | LC_ALL=C grep -aqE "^# \[UIGW\] proc item i=[0-9]+ pid=${spid} " &&
        tail -n "+$((l_del_before + 1))" "$LOG" | LC_ALL=C grep -aE '^# \[UIGW\] proc refresh n=3' | tail -1 | grep -q .; then
        good "refresh khi kill: proc refresh n=3, không còn item pid=$spid"
    else
        bad "panel Processes không refresh bỏ pid=$spid sau kill"
    fi
    local snap3="$LOGDIR/snap3.txt"
    if ws_snapshot "$snap3" && [ "$(LC_ALL=C grep -a -c '^PROCITEM ' "$snap3")" = 3 ] &&
        ! LC_ALL=C grep -aqE "^PROCITEM i=[0-9]+ pid=${spid} " "$snap3"; then
        good "Web refresh: Snapshot WS trở lại 3 mục, không còn pid=$spid"
    else
        bad "Snapshot WS sau kill không trở lại 3 mục/không bỏ pid=$spid (xem $snap3)"
    fi

    # ---- 6) Native vẽ thật: screendump + desktop_ppm.py --processes ----------------------
    local shot_ok=0
    if "$PYTHON" "$HERE/lib/screendump.py" "$SOCK" "$SHOT" "$LOGDIR/shot.json" >"$LOGDIR/screendump.log" 2>&1; then
        shot_ok=1
    fi
    if [ "$shot_ok" = 1 ] && "$PYTHON" "$HERE/desktop_ppm.py" "$SHOT" --processes >"$PPM_LOG" 2>&1; then
        good "Native: screendump đạt desktop_ppm.py --processes (panel Processes có mực chữ hàng mục)"
    else
        bad "Native: screendump/desktop_ppm.py --processes đỏ (xem $LOGDIR/screendump.log, $PPM_LOG)"
    fi

    # ---- 7) biên bộ nhớ 64 KiB + không cấp phát fail -------------------------------------
    local heap_line heap_used heap_cap
    heap_line="$(LC_ALL=C grep -aE '^# \[UIGW\] stats .*heap=[0-9]+/[0-9]+' "$LOG" | tail -1 || true)"
    heap_used="$(printf '%s' "$heap_line" | sed -n 's/.*heap=\([0-9][0-9]*\)\/\([0-9][0-9]*\).*/\1/p')"
    heap_cap="$(printf '%s' "$heap_line" | sed -n 's/.*heap=\([0-9][0-9]*\)\/\([0-9][0-9]*\).*/\2/p')"
    if [ -n "$heap_used" ] && [ "$heap_cap" = 65536 ] && [ "$heap_used" -lt 60000 ]; then
        good "heap desktop: $heap_used/$heap_cap (< 60000, cap 65536 không nới)"
    else
        bad "heap desktop ngoài biên/không có marker stats ('${heap_line:-none}')"
    fi
    if has_log 'alloc fail' || has_log '^PANIC'; then
        bad "có 'alloc fail' hoặc 'PANIC' trên serial"
    else
        good "0 'alloc fail', 0 'PANIC' trên serial"
    fi

    # ---- 8) 0 parse `ps`/console: nguồn + ELF termsrv_desktop không chứa chữ shell ps ----
    local elf
    elf="$(find "$TD" -name termsrv_desktop.elf -print0 2>/dev/null | xargs -0 ls -t 2>/dev/null | head -1 || true)"
    local src_bad=0 elf_bad=0
    if LC_ALL=C grep -aqE 'ps n=|ps-frame|# shell: ps' \
        "$V2_ROOT/user/programs/termsrv_qemu.rs" "$V2_ROOT/user/uigw/src/proc_panel.rs" \
        "$V2_ROOT/user/uigw/src/backend.rs" 2>/dev/null; then
        src_bad=1
    fi
    if [ -n "$elf" ]; then
        if LC_ALL=C grep -aq -- 'ps n=' "$elf" || LC_ALL=C grep -aq -- '# shell: ps' "$elf"; then
            elf_bad=1
        fi
    else
        elf_bad=1
    fi
    if [ "$src_bad" = 0 ] && [ "$elf_bad" = 0 ]; then
        good "0 parse ps: nguồn termsrv/uigw + ELF termsrv_desktop không chứa 'ps n='/'# shell: ps'"
    else
        bad "phát hiện dấu vết parse ps (src_bad=$src_bad elf_bad=$elf_bad elf=${elf:-none})"
    fi

    # ---- 9) thoát sạch -------------------------------------------------------------------
    type_via_monitor "exit" || true
    if wait_log '^# product halt: shell_exit=0' 60; then
        good "halt: shell_exit=0 (thoát sạch sau refresh Processes)"
    else
        bad "không thấy '# product halt: shell_exit=0'"
    fi

    echo "1..$CHECKS"
    if [ "$FAILS" -gt 0 ]; then
        echo "# kt884-processes.sh: $FAILS/$CHECKS ca đỏ — log: $LOGDIR" >&2
        return 1
    fi
    echo "# kt884-processes.sh: $CHECKS/$CHECKS ca xanh — log: $LOG"
    return 0
}

main "$@"
