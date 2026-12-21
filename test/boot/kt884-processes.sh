#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **`KT-884`** — Processes thật: nguồn `PS_REPLY` (kernel đọc `Machine::tcb_state`) → panel
# Processes của **Native** và **Web** cùng cây Gateway, refresh khi state TCB đổi thật.
#
# # Bằng chứng (TAP — 1 boot `product-desktop`, 0 relay)
#   1. kernel cấp cap cho termsrv: `# product term: proc ps ep=33 reply=34 caps=1`;
#   2. trần trang: `termsrv_desktop.elf` ≤ 152 PT_LOAD + 7 stack + 1 IPC = 160/160 (KT-888/DM-21; giữ 7+1);
#   3. Web WS guest-direct Attach ⇒ Snapshot Window `Processes` có đúng 3 `ListItem`
#      `pid=<pid> state=<tên>` (tên TCB đọc được, cùng bảng `proc_state_name`/shell `ps`);
#   4. đối chiếu nguồn thật: gõ `ps` qua bàn phím ảo (monitor `sendkey`) → tập pid trong
#      `# shell: ps n=3` + `  pid=… state=…` **trùng** tập pid mà panel Processes hiển thị;
#   5. refresh thật: giữ WS (`--watch-ms`), gõ `ps` vài lượt ⇒ state TCB của shell/procsrv đổi
#      (Ready/BlockedOnReply/BlockedOnRecv) ⇒ guest đẩy `Upsert` ListItem Processes qua WS
#      (`PROCCHANGE seq=… pid=… state=…`), pid giữ nguyên 3 mục;
#   6. Native vẽ thật: `screendump` + `desktop_ppm.py --processes` đòi mực chữ hàng mục
#      (`COLOR_FG_ITEM`) trong panel Processes (không rỗng);
#   7. biên bộ nhớ: `# [UIGW] stats … heap=<used>/65536` với `used<60000`, 0 `alloc fail`/`PANIC`;
#   8. **0 parse `ps`/console**: nguồn `termsrv_qemu/` (main+module)/`proc_panel.rs` và ELF
#      `termsrv_desktop.elf` không chứa `ps n=`/`# shell: ps` (dữ liệu đi qua `PS_REQ_TERM`/
#      `PS_REPLY` trên endpoint kernel, không đọc chữ shell in);
#   9. thoát sạch: `# product halt: shell_exit=0`, 0 dòng `PANIC`.
#
# Vì sao không `spawn`/`kill` để chứng minh refresh: trên ảnh desktop, `spawn` chạm trần
# `mappings=200/200` (`# product spawn: err=9 NotEnoughMemory`, có sẵn từ trước KT-884) — không
# phải lỗi KT-884, không nới hằng. Refresh vẫn được chứng minh bằng thay đổi state TCB thật.
#
# Đỏ-trước (K7): trên mã base `6853301b`, `termsrv` không có `PS_REQ_TERM`/refresh Processes ⇒
# thiếu `# product term: proc ps …`, Snapshot Window Processes rỗng / không có `PROCITEM`
# ⇒ checks 1–7 đỏ.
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
# shellcheck source=lib/ws_token.sh
. "$HERE/lib/ws_token.sh"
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
WS_TOKEN=""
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

# Chạy WS client guest-direct, in Snapshot Window Processes ra `$1` (`PROCITEM …`).
ws_snapshot() { # <outfile>
    local out="$1" close_before close_after i
    close_before="$(LC_ALL=C grep -a -c 'ws close .* clients=0' "$LOG" 2>/dev/null || true)"
    "$NODE" "$HERE/lib/kt884_proc_snapshot.js" --url-base "ws://127.0.0.1:${HOSTPORT}" \
        --token "$WS_TOKEN" \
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

# Chụp WS lặp cho tới khi đủ `<want>` mục Processes (PS_REPLY đầu tiên có thể tới sau vài tick).
ws_wait_snapshot() { # <outfile> <want_items>
    local out="$1" want="$2" try=0
    while [ "$try" -lt 12 ]; do
        if ws_snapshot "$out" &&
            [ "$(LC_ALL=C grep -a -c '^PROCITEM ' "$out" 2>/dev/null || true)" = "$want" ]; then
            return 0
        fi
        sleep 0.3
        try=$((try + 1))
    done
    return 1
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
        -device virtio-gpu-pci -device virtio-rng-pci -device virtio-keyboard-pci -display none \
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
    # ---- 2) trần trang: termsrv_desktop.elf ≤ 152 PT_LOAD + 7 stack + 1 IPC = 160/160 (KT-888) --
    local elf="" pages=""
    elf="$(find "$TD" -name termsrv_desktop.elf -print0 2>/dev/null | xargs -0 ls -t 2>/dev/null | head -1 || true)"
    if [ -n "$elf" ]; then
        pages="$("$PYTHON" - "$elf" <<'PYEOF'
import struct, sys
d = open(sys.argv[1], 'rb').read()
phoff = struct.unpack_from('<Q', d, 0x20)[0]
phes = struct.unpack_from('<H', d, 0x36)[0]
phn = struct.unpack_from('<H', d, 0x38)[0]
n = 0
for i in range(phn):
    o = phoff + i * phes
    if struct.unpack_from('<I', d, o)[0] == 1:
        msz = struct.unpack_from('<Q', d, o + 0x28)[0]
        n += (msz + 4095) // 4096
print(n)
PYEOF
)"
    fi
    if [ -n "$pages" ] && [ "$pages" -le 152 ]; then
        good "trần trang: termsrv_desktop.elf $pages PT_LOAD + 7 stack + 1 IPC = $((pages + 8))/160 (≤ 160, KT-888/DM-21 profile-general; không nới thêm)"
    else
        bad "termsrv_desktop.elf vượt trần trang (PT_LOAD=${pages:-?}, cần ≤ 152 + 7 stack + 1 IPC ≤ 160)"
    fi
    if wait_log '^shell>$' 60 && wait_log '^# \[UIGW\] ws listen port=8080 ok=1' 30; then
        good "shell u-mode lên + WS guest-direct listener 8080 sẵn sàng"
    else
        bad "thiếu 'shell>' hoặc '# [UIGW] ws listen port=8080 ok=1'"
    fi

    # ---- 3) Web WS Snapshot: Window Processes + đúng 3 ListItem pid/state thật -----------
    # **KT-865b** — token Agent thật từ Local pairing (Alt+P) gửi qua subprotocol WS.
    WS_TOKEN="$(ws_mint_token "$SOCK" "$LOG" agent 8000)" || die "không mint được token Agent qua Local (Alt+P; xem $LOG)"
    local snap1="$LOGDIR/snap1.txt" ws1=0 snap_pids=""
    if ws_wait_snapshot "$snap1" 3 &&
        LC_ALL=C grep -aqE '^PROCITEM i=2 pid=[0-9]+ state=(Inactive|Ready|Running|BlockedOnSend|BlockedOnRecv|BlockedOnReply|BlockedOnNotification|BlockedOnAddress|Sleeping|Stopping|Dead)$' "$snap1"; then
        ws1=1
        good "Web (WS guest-direct): Snapshot Window Processes có đúng 3 ListItem pid/state"
    else
        bad "Snapshot WS thiếu Window Processes/3 PROCITEM dạng pid=N state=<tên> (xem $snap1)"
    fi
    snap_pids="$(LC_ALL=C grep -aE '^PROCITEM i=[0-9]+ pid=' "$snap1" |
        sed -n 's/^PROCITEM i=[0-9]* pid=\([0-9][0-9]*\) state=.*/\1/p' | sort -n | tr '\n' ' ')"
    if [ "$ws1" = 1 ] &&
        ! LC_ALL=C grep -aE '^PROCITEM ' "$snap1" | LC_ALL=C grep -avE 'pid=[0-9]+ state=(Inactive|Ready|Running|BlockedOnSend|BlockedOnRecv|BlockedOnReply|BlockedOnNotification|BlockedOnAddress|Sleeping|Stopping|Dead)$'; then
        good "mọi state trong panel là tên TCB kernel đọc được (bảng proc_state_name/ps_frame)"
    else
        bad "có PROCITEM với state không phải tên TCB hợp lệ hoặc thiếu (xem $snap1)"
    fi

    # ---- 4) đối chiếu nguồn thật: shell `ps` (phím ảo monitor) ---------------------------
    local l0="" shell_ps_pids=""
    l0="$(log_lines)"
    type_via_monitor "ps" || true
    if wait_after "$l0" '^# shell: ps n=3$' 30; then
        good "shell ps (phím ảo monitor): n=3 (3 dịch vụ nền)"
    else
        bad "shell không trả '# shell: ps n=3' sau khi gõ 'ps' qua monitor"
    fi
    # Dòng `  pid=…` của shell được in ngay sau marker `# shell: ps n=3`; chờ đủ 3 dòng
    # (COBS/khung khác có thể chen giữa trên serial).
    local ps_wait=0
    while [ "$ps_wait" -lt 60 ]; do
        [ "$(ps_pids_from "$l0" | wc -w | tr -d ' ')" -ge 3 ] && break
        sleep 0.1
        ps_wait=$((ps_wait + 1))
    done
    shell_ps_pids="$(ps_pids_from "$l0")"
    if [ -n "$shell_ps_pids" ] && [ "$shell_ps_pids" = "$snap_pids" ]; then
        good "pid panel Processes (Web) = pid shell ps thật ($shell_ps_pids)"
    else
        bad "pid panel Processes ('$snap_pids') ≠ pid shell ps ('$shell_ps_pids')"
    fi

    # ---- 5) refresh thật: state TCB đổi ⇒ WS nhận `Upsert` cho ListItem Processes ----------
    local watch="$LOGDIR/watch.txt" wtry=0 wchanges=0 wdistinct=0 wpidstable=""
    while [ "$wtry" -lt 3 ] && [ "$wchanges" = 0 ]; do
        "$NODE" "$HERE/lib/kt884_proc_snapshot.js" --url-base "ws://127.0.0.1:${HOSTPORT}" \
            --token "$WS_TOKEN" \
            --proto "$V2_ROOT/tools/vifast-uigw/web/proto.js" --timeout-ms 8000 \
            --watch-ms 12000 >"$watch" 2>"$watch.err" &
        local wpid=$!
        local i=0
        while [ "$i" -lt 50 ]; do
            LC_ALL=C grep -aq '^# kt884-ws: snapshot ' "$watch" 2>/dev/null && break
            sleep 0.1
            i=$((i + 1))
        done
        # Gõ `ps` vài lượt: shell/procsrv có state TCB đổi thật (Ready/BlockedOnReply/…); mỗi
        # lượt `ps` cũng đi qua nguồn `PS_REQ` của shell (nguồn độc lập với panel).
        for _ in 1 2 3 4; do
            type_via_monitor "ps" || true
            sleep 1.2
        done
        wait "$wpid" 2>/dev/null || true
        wchanges="$(LC_ALL=C grep -a -c '^PROCCHANGE ' "$watch" 2>/dev/null || true)"
        wdistinct="$(LC_ALL=C grep -aE '^PROCCHANGE ' "$watch" 2>/dev/null |
            sed -n 's/.*\(pid=[0-9][0-9]* state=[A-Za-z][A-Za-z]*\)$/\1/p' | sort -u | wc -l | tr -d ' ')"
        wpidstable="$(LC_ALL=C grep -aE '^PROCITEM ' "$watch" 2>/dev/null |
            sed -n 's/^PROCITEM i=[0-9]* pid=\([0-9][0-9]*\) state=.*/\1/p' | sort -n | tr '\n' ' ')"
        wtry=$((wtry + 1))
        [ "$wchanges" -gt 0 ] && break
    done
    if [ "$wchanges" -ge 1 ] && [ "$wpidstable" = "$snap_pids" ]; then
        good "refresh thật: WS nhận $wchanges PROCCHANGE (Upsert ListItem Processes) khi state TCB đổi; pid giữ $wpidstable"
    else
        bad "không thấy refresh Processes qua WS (changes=${wchanges:-0}, pids='$wpidstable' vs '$snap_pids'; xem $watch)"
    fi
    if [ "$wchanges" -ge 1 ] && [ "$wdistinct" -ge 2 ]; then
        good "refresh đổi state thật: $wdistinct nhãn pid=… state=… khác nhau được ghi nhận (không phải fixture)"
    else
        bad "refresh không ghi nhận nhãn state khác nhau (distinct=${wdistinct:-0}; xem $watch)"
    fi
    local snap2="$LOGDIR/snap2.txt" snap2_pids=""
    if ws_wait_snapshot "$snap2" 3; then
        snap2_pids="$(LC_ALL=C grep -aE '^PROCITEM i=[0-9]+ pid=' "$snap2" |
            sed -n 's/^PROCITEM i=[0-9]* pid=\([0-9][0-9]*\) state=.*/\1/p' | sort -n | tr '\n' ' ')"
    fi
    if [ "$(LC_ALL=C grep -a -c '^PROCITEM ' "$snap2" 2>/dev/null || true)" = 3 ] &&
        [ "$snap2_pids" = "$snap_pids" ] &&
        LC_ALL=C grep -aqE '^PROCITEM i=[0-9]+ pid=[0-9]+ state=(Inactive|Ready|Running|BlockedOnSend|BlockedOnRecv|BlockedOnReply|BlockedOnNotification|BlockedOnAddress|Sleeping|Stopping|Dead)$' "$snap2"; then
        good "Web sau refresh: Snapshot vẫn đúng 3 mục, pid khớp ($snap_pids), state tên hợp lệ"
    else
        bad "Snapshot WS sau refresh sai (xem $snap2)"
    fi

    # ---- 6) Native vẽ thật: screendump + desktop_ppm.py --processes ----------------------
    # `render_if_quiet` chỉ vẽ sau 30 tick (3 s) im kể từ hoạt động cuối (`mark_render_dirty`
    # đặt `render_activity`); chờ để khung Native kịp vẽ danh sách Processes rồi mới chụp.
    sleep 3.5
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
    # **`KT-890`** — `termsrv_qemu.rs` tách thành `termsrv_qemu/`; quét cả root lẫn module để
    # phép kiểm "0 parse ps" phủ đủ nguồn termsrv (không thu hẹp phạm vi check).
    local tsrv_srcs=("$V2_ROOT"/user/programs/termsrv_qemu/*.rs)
    if LC_ALL=C grep -aqE 'ps n=|ps-frame|# shell: ps' \
        "${tsrv_srcs[@]}" "$V2_ROOT/user/uigw/src/proc_panel.rs" \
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
