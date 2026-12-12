#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **`Q-12`** / **`KT-731`** — cổng **ĐO** của `spawn(path, argv)` trên ảnh sản phẩm riscv64
# (`product-all`, **một** boot): `spawn /hello.elf a b` phải tạo **tiến trình mới** (VSpace +
# TCB/SC riêng), **giữ nguyên ảnh shell**, đặt `argv[0] = path` và trả `pid` để `wait` nhận mã
# thoát — cùng hai ca âm **có tên** (`err=2` đường dẫn sai, `err=10` quá nhiều đối số).
#
# # Vì sao runner riêng (không nhét vào `product-riscv64.sh`)
#
# `product-riscv64.sh` dùng **cùng** một boot cho FS + net + `exec`, và `exec` **thay ảnh shell**
# (sau `run` không còn shell để gõ lệnh). `spawn` thì ngược lại: ảnh shell **sống tiếp** và
# `wait <pid>` đi qua `procsrv`. Trộn vào kịch bản cũ là đổi ngưỡng/thời gian của cổng T2 đã neo
# (`KT-342`/`KT-343`), nên tách: một boot, một đường, một bảng kiểm.
#
# # Bằng chứng (fail-closed, không PANIC, không `sleep` mù)
#
#   1. `# shell: spawn path=/hello.elf pid=N argv n=3` — shell nhận `pid` (ObjId của TCB con);
#   2. `# product spawn: … pid=N … argv=3 … check=1` — kernel nạp ELF **từ stream FS** vào ô
#      bảng dải 3 + cấp cặp TCB/SC mới;
#   3. `RUN OK` + `# hello: argv n=3 a=/hello.elf b=a c=b` — `argv[0] = path` **chỉ** ở `spawn`
#      (`run /hello.elf a b` vẫn `n=2`, neo ở `product-riscv64.sh`);
#   4. `# shell: echo spawn-sync` — rào **thứ tự**: shell xử lý dòng theo thứ tự, nên khi dòng này
#      hiện thì fault `Exit` của con đã đi qua `service → procsrv` (2 lượt vòng chạy);
#   5. `wait <pid>` ⇒ `# shell: wait pid=N code=0` — `procsrv` đếm `FaultKind::Exit` theo `pid`;
#   6. ca âm: `spawn /khong.elf` ⇒ `err=2`, `spawn /hello.elf a b c d e f g h` ⇒ `err=10`;
#   7. `echo after` + `exit` ⇒ `# product halt: shell_exit=0`, 0 dòng `PANIC`, 0 `not ok`.
#
# Dùng:
#   bash test/boot/spawn.sh                # build ảnh product-all + 1 boot QEMU
#   bash test/boot/spawn.sh --no-build     # dùng ảnh đã build
#   Q12_LOGDIR=/tmp/q12 bash test/boot/spawn.sh
#
# Exit: 0 = mọi phép kiểm xanh; 1 = có phép kiểm đỏ; 2 = lỗi cấu hình/môi trường (thiếu QEMU,
# OpenSBI, `vifast-fsutil`, seed đĩa hỏng).
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=../../bin/lib/os-root.sh
. "$HERE/../../bin/lib/os-root.sh"
os_root_init "$HERE"
V2_ROOT="$OS_SRC"
REPO="$(cd "$V2_ROOT" && pwd)"
# shellcheck source=lib/env.sh
. "$HERE/lib/env.sh"
TARGET="riscv64gc-unknown-none-elf"
# **Q-2g** — target riêng để chạy trong cổng (tránh ảnh stale feature khác).
TD="${KT731_TARGET:-$V2_ROOT/target-task/kt731}"
IMAGE="$TD/$TARGET/release/vifast-kbin-riscv64"
ELFS="$TD/$TARGET/release/user-elfs"
FSUTIL="$TD/release/vifast-fsutil"
LOGDIR="$(v2_env_logdir q12-spawn Q12_LOGDIR)"
BUILD=1
# Hạn chờ prompt `shell>` (0,1 s/nhịp) và hạn chờ từng dòng evidence — cùng bậc với
# `product-riscv64.sh` (READY_DS 200 / TIMEOUT_DS 400) nhưng ngắn hơn vì boot này không DHCP/TCP.
READY_DS=200
STEP_DS=200
TIMEOUT_DS=300
CHECKS=0
FAILS=0

die() {
    echo "spawn.sh: $*" >&2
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
has() { LC_ALL=C grep -a -q -E "$2" "$1" 2>/dev/null; }
check() { # <nhãn> <log> <regex>
    if has "$2" "$3"; then good "$1"; else bad "$1 (thiếu /$3/ trong $(basename "$2"))"; fi
}
check_absent() { # <nhãn> <log> <regex>
    if has "$2" "$3"; then bad "$1 (có /$3/)"; else good "$1"; fi
}

while [ "$#" -gt 0 ]; do
    case "$1" in
    --no-build) BUILD=0; shift ;;
    --print-logdir)
        echo "$LOGDIR"
        exit 0
        ;;
    --help | -h)
        sed -n '2,40p' "$0"
        exit 0
        ;;
    *) die "tham số lạ: $1" ;;
    esac
done

export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin:$PATH"
mkdir -p "$LOGDIR" || die "không tạo được $LOGDIR"
echo "# spawn.sh logdir=$LOGDIR"

build_image() {
    if [ "$BUILD" = 0 ] && [ -f "$IMAGE" ]; then return 0; fi
    command -v cargo >/dev/null 2>&1 || die "không có cargo (cần build ảnh product-all)"
    ( cd "$V2_ROOT/kernel" &&
        CARGO_TARGET_DIR="$TD" cargo build --release -p vifast-kbin-riscv64 \
            --target "$TARGET" --features product-all ) >"$LOGDIR/image-build.log" 2>&1 ||
        die "build ảnh product-all FAIL (xem $LOGDIR/image-build.log)"
    [ -f "$IMAGE" ] || die "không thấy ảnh $IMAGE sau build"
}

build_fsutil() {
    if [ -x "$FSUTIL" ]; then return 0; fi
    command -v cargo >/dev/null 2>&1 || die "không có cargo (cần build vifast-fsutil)"
    ( cd "$V2_ROOT" && CARGO_TARGET_DIR="$TD" cargo build --release -p vifast-fsutil ) \
        >"$LOGDIR/fsutil-build.log" 2>&1 ||
        die "build vifast-fsutil FAIL (xem $LOGDIR/fsutil-build.log)"
    [ -x "$FSUTIL" ] || die "không thấy $FSUTIL"
}

# `seed_disk <đĩa>` — mkfs + `put-file /hello.elf` rồi **đọc lại** và so byte (không tin ghi).
seed_disk() {
    local disk="$1"
    rm -f "$disk"
    dd if=/dev/zero of="$disk" bs=1024 count=4096 >/dev/null 2>&1 || return 1
    "$FSUTIL" mkfs "$disk" >/dev/null || return 1
    "$FSUTIL" put-file "$disk" "/hello.elf" "$ELFS/hello.elf" || return 1
    "$FSUTIL" get "$disk" "/hello.elf" >"$LOGDIR/seed-hello.out" || return 1
    cmp -s "$LOGDIR/seed-hello.out" "$ELFS/hello.elf" || return 1
}

QEMU="$(command -v qemu-system-riscv64 || true)"
[ -n "$QEMU" ] || die "không có qemu-system-riscv64"
SBI="${OPENSBI:-}"
if [ -z "$SBI" ]; then
    for c in /opt/homebrew/share/qemu/opensbi-riscv64-generic-fw_dynamic.bin \
        /usr/share/qemu/opensbi-riscv64-generic-fw_dynamic.bin \
        /usr/local/share/qemu/opensbi-riscv64-generic-fw_dynamic.bin; do
        [ -f "$c" ] && SBI="$c" && break
    done
fi
[ -f "${SBI:-/nonexistent}" ] || die "không thấy OpenSBI fw_dynamic (đặt OPENSBI=...)"
build_image
build_fsutil
[ -f "$ELFS/hello.elf" ] || die "không thấy $ELFS/hello.elf (build.rs phải xuất artefact U-mode)"

LOG="$LOGDIR/q12-spawn.log"
DISK="$LOGDIR/disk.$$.img"
FIFO="$LOGDIR/fifo.$$"
seed_disk "$DISK" || die "seed FS bằng vifast-fsutil FAIL"
rm -f "$FIFO"
mkfifo "$FIFO" || die "không tạo được FIFO"
: >"$LOG"
(exec "$QEMU" -machine virt,aia=none,aclint=on -bios "$SBI" -kernel "$IMAGE" -nographic \
    -cpu rv64 -m 128M -smp 1 -no-reboot \
    -drive "file=$DISK,if=none,id=d0,format=raw" -device "virtio-blk-pci,drive=d0" \
    -netdev user,id=n0 -device virtio-net-pci,netdev=n0 \
    <"$FIFO" >"$LOG" 2>&1) &
QPID=$!
exec 9<>"$FIFO"

# Dọn **đúng** PID của mình (AGENTS §9: không `pkill -f qemu-system`).
cleanup() {
    kill "$QPID" 2>/dev/null || true
    wait "$QPID" 2>/dev/null || true
    exec 9>&- 2>/dev/null || true
    rm -f "$FIFO" "$DISK"
}
trap cleanup EXIT INT TERM

wait_re() { # <regex> <số nhịp 0,1 s>
    local n=0
    while [ "$n" -lt "$2" ]; do
        has "$LOG" "$1" && return 0
        kill -0 "$QPID" 2>/dev/null || return 1
        sleep 0.1
        n=$((n + 1))
    done
    return 1
}
send_line() { printf '%s\n' "$1" >&9; }

# ---------------------------------------------------------------- 1) boot tới prompt shell
if ! wait_re '^shell>$' "$READY_DS"; then
    echo "# spawn.sh: không lên prompt 'shell>' (xem $LOG)" >&2
    bad "boot: shell U-mode lên (prompt 'shell>')"
    echo
    echo "# spawn.sh: checks=$CHECKS fails=$FAILS log=$LOG"
    exit 1
fi
good "boot: shell U-mode lên (prompt 'shell>')"
check_absent "boot: 0 PANIC trước khi chạy kịch bản" "$LOG" '^PANIC'

# ---------------------------------------------------------------- 2) spawn dương tính
send_line 'spawn /hello.elf a b'
if wait_re '^# shell: spawn path=/hello\.elf pid=[0-9]+ argv n=3$' "$STEP_DS"; then
    good "spawn: shell nhận pid + argv n=3 ('# shell: spawn path=/hello.elf pid=N argv n=3')"
else
    bad "spawn: thiếu dòng '# shell: spawn path=/hello.elf pid=N argv n=3'"
fi
PID="$(LC_ALL=C grep -a -o -E '^# shell: spawn path=/hello\.elf pid=[0-9]+' "$LOG" |
    head -1 | grep -o -E '[0-9]+$')"
if [ -n "${PID:-}" ] && [ "$PID" -gt 0 ] 2>/dev/null; then
    good "spawn: pid=$PID là ObjId thật (>0)"
else
    bad "spawn: không phân tích được pid từ dòng '# shell: spawn …'"
    PID=0
fi
check "spawn: kernel nạp ELF vào ô bảng dải 3 và cấp TCB/SC mới" "$LOG" \
    "^# product spawn: path=/hello\\.elf pid=${PID:-\?} tcb=[0-9]+ va_slot=3 tcb_slot=15 sc_slot=19 "
check "spawn: ảnh con chạy thật (RUN OK)" "$LOG" '^RUN OK$'
check "spawn: argv[0] = path (n=3 a=/hello.elf b=a c=b)" "$LOG" \
    '^# hello: argv n=3 a=/hello\.elf b=a c=b$'
check "spawn: con Exit(0) — kernel ghi dòng thoát của **con**" "$LOG" \
    "^# product spawn exit: pid=${PID:-\?} stop=exit code=0$"

# ---------------------------------------------------------------- 3) shell SỐNG + wait(pid)
send_line 'echo spawn-sync'
check "spawn: ảnh shell KHÔNG bị thay (echo sau spawn chạy)" "$LOG" '^# shell: echo spawn-sync$'
send_line "wait $PID"
if wait_re "^# shell: wait pid=${PID} code=0$" "$STEP_DS"; then
    good "wait: '# shell: wait pid=$PID code=0' (procsrv đếm Exit của con theo pid)"
else
    bad "wait: thiếu '# shell: wait pid=$PID code=0'"
fi

# ---------------------------------------------------------------- 4) ca âm có tên
send_line 'spawn /khong.elf'
if wait_re '^# shell: spawn err=2$' "$STEP_DS"; then
    good "ca âm: 'spawn /khong.elf' ⇒ err=2 (NotFound), shell sống"
else
    bad "ca âm: 'spawn /khong.elf' phải in '# shell: spawn err=2'"
fi
send_line 'spawn /hello.elf a b c d e f g h'
if wait_re '^# shell: spawn err=10$' "$STEP_DS"; then
    good "ca âm: 8 đối số người dùng ⇒ err=10 (BadArguments, tổng argc vượt 8)"
else
    bad "ca âm: 8 đối số phải bị từ chối '# shell: spawn err=10'"
fi
check_absent "ca âm: KHÔNG nạp tiến trình nào cho hai lần hỏng (chỉ một '# product spawn:' thành công)" \
    "$LOG" '^# product spawn: err='
if [ "$(LC_ALL=C grep -a -c -E '^# product spawn: path=' "$LOG")" -eq 1 ]; then
    good "ca âm: đúng 1 lần nạp thành công (2 lần hỏng không tạo tiến trình)"
else
    bad "ca âm: số lần nạp thành công phải là 1"
fi

# ---------------------------------------------------------------- 5) thoát sạch
send_line 'echo after'
wait_re '^# shell: echo after$' "$STEP_DS" || true
check "sau spawn: 'echo after' vẫn chạy (shell còn sống)" "$LOG" '^# shell: echo after$'
send_line 'exit'
wait_re '^# product halt:' "$TIMEOUT_DS" || true
check "halt: shell_exit=0 (thoát sạch sau spawn)" "$LOG" '^# product halt: shell_exit=0 '
check "halt: bằng chứng spawn của ảnh (spawns=1)" "$LOG" '^# product halt spawn: spawns=1$'

# ---------------------------------------------------------------- 6) không PANIC, không 'not ok'
check_absent "log: 0 dòng PANIC" "$LOG" '^PANIC'
check_absent "log: 0 'not ok' (không có TAP harness trong ảnh sản phẩm)" "$LOG" '^not ok'
check "log: shell in danh sách lệnh có /spawn" "$LOG" '^# shell: up cmds=.*/spawn'

echo
echo "# spawn.sh: checks=$CHECKS fails=$FAILS pid=$PID image=$IMAGE log=$LOG"
[ "$FAILS" -eq 0 ] || exit 1
exit 0
