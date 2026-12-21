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

# ---------------------------------------------------------------- dọn QEMU Mission **trước**
# `KT-826` — mở boot thứ hai (General) ở dưới; tối đa **1** QEMU một lúc (AGENTS §7).
kill "$QPID" 2>/dev/null || true
wait "$QPID" 2>/dev/null || true
exec 9>&-
rm -f "$FIFO" "$DISK"

# =============================================================================================
# **`KT-826`** (`DM-13`, Chặng U2) — **boot thứ hai trên ảnh `product-general`**: pool ≥ 4 con
# (`spawn` nhiều lần, ≥ 2 con sống đồng thời), `ps`/`ps-frame` thấy con (pid + state), `kill <pid>`
# dừng **đúng** con (kể cả từ chối có tên pid dịch vụ lõi / không tồn tại), `wait` trả đúng mã,
# reap trả **sạch** `VSpace`/`Tcb`/`SchedContext`/slot (`check_objmem=1`, số đo sau = đường cơ
# sở), con kế tiếp tái dùng ô vừa trả. Đỏ-trước trên mã cũ: lần `spawn` thứ hai trả `ERR_BUSY=14`
# (một ô con/boot) ⇒ runner ĐỎ ngay ở `spawn /spin.elf` đầu tiên sau `hello`.
# =============================================================================================
GLOG="$LOGDIR/kt826-general.log"
GTD="${KT731_GENERAL_TARGET:-$V2_ROOT/target-task/kt826}"
GIMAGE="$GTD/$TARGET/release/vifast-kbin-riscv64"
GELFS="$GTD/$TARGET/release/user-elfs"
GDISK="$LOGDIR/kt826-general.$$.img"
GFIFO="$LOGDIR/kt826-general.fifo.$$"
GSTEP="$STEP_DS"

build_general() {
    if [ "$BUILD" = 0 ] && [ -f "$GIMAGE" ] && [ -f "$GELFS/spin.elf" ]; then return 0; fi
    command -v cargo >/dev/null 2>&1 || die "không có cargo (cần build ảnh product-general)"
    ( cd "$V2_ROOT/kernel" &&
        CARGO_TARGET_DIR="$GTD" cargo build --release -p vifast-kbin-riscv64 \
            --target "$TARGET" --features product-general ) >"$LOGDIR/image-build-general.log" 2>&1 ||
        die "build ảnh product-general FAIL (xem $LOGDIR/image-build-general.log)"
    [ -f "$GIMAGE" ] || die "không thấy ảnh product-general $GIMAGE"
    [ -f "$GELFS/hello.elf" ] || die "không thấy $GELFS/hello.elf"
    [ -f "$GELFS/spin.elf" ] || die "không thấy $GELFS/spin.elf"
}

# **Vì sao cần `gclean`**: trên `profile-general`, shell/procsrv/kernel/termsrv/fs đều in ra UART
# và bị **cắt lượt giữa dòng** (mỗi `put`/`put_u64` là một syscall) ⇒ một dòng kernel như
# `# product spawn reap:` có thể chen vào **giữa** dòng `# shell: spawn path=…` (bằng chứng đo
# được: `# shell: spawn path=# product spawn reap: …` rồi `/hello.elf pid=…`). `gclean` **bỏ**
# các dòng của mọi nguồn không phải shell (cùng newline của chúng) để ghép lại đúng câu shell đã
# in; kiểm kernel vẫn đọc log **thô** (dòng kernel luôn liền mạch khi kernel in: 1 hart, không
# có U-mode xen vào).
gclean() {
    perl -0777 -pe 's/# (?:product|proc|term|fs|spin|hello|u1a|sys|u-mode|ns|net|blk|iommu|trap|general|preempt|smp|perhart|tlb)[^\n]*\n?//g; s/RUN OK\n//g' "$GLOG" 2>/dev/null
}
has_shell() { gclean | LC_ALL=C grep -a -q -E -- "$1"; }
wait_shell() {
    local n=0
    while [ "$n" -lt "$GSTEP" ]; do
        has_shell "$1" && return 0
        kill -0 "$GQPID" 2>/dev/null || return 1
        sleep 0.1
        n=$((n + 1))
    done
    return 1
}
check_shell() {
    if has_shell "$2"; then good "$1"; else bad "$1 (thiếu /$2/ trong câu shell đã ghép)"; fi
}
gen_count() { LC_ALL=C grep -a -c -E "$1" "$GLOG" 2>/dev/null || true; }
shell_count() { gclean | LC_ALL=C grep -a -c -E "$1" 2>/dev/null || true; }

# Chờ một regex trong log General (thô); `false` nếu QEMU thoát/hết hạn.
wait_g() {
    local n=0
    while [ "$n" -lt "$GSTEP" ]; do
        has "$GLOG" "$1" && return 0
        kill -0 "$GQPID" 2>/dev/null || return 1
        sleep 0.1
        n=$((n + 1))
    done
    return 1
}

# `wait_count_gt <regex> <cũ> [số nhịp]` — chờ số dòng khớp regex **tăng** quá `<cũ>`.
# Dùng cho pid tái dùng ở `spawn #8`: các dòng cũ (`exit`/`recv exit`/`reap` pid 140) đã có
# sẵn trong log nên `wait_g`/`wait_shell` toàn log sẽ khớp oan; đếm delta mới phân biệt được.
wait_count_gt() {
    local n=0 c limit="${3:-$GSTEP}"
    while [ "$n" -lt "$limit" ]; do
        c="$(gen_count "$1")"
        if [ "${c:-0}" -gt "$2" ]; then return 0; fi
        kill -0 "$GQPID" 2>/dev/null || return 1
        sleep 0.1
        n=$((n + 1))
    done
    return 1
}

# `spawn_g <đối-số>` — gửi `spawn`, chờ **dòng kernel** mới (`# product spawn: path=… pid=N` hoặc
# `# product spawn: err=C`), đọc pid/mã từ đó (dòng kernel liền mạch). In `pid` / `err:<mã>` / rỗng.
spawn_g() {
    local before_path before_err now_path now_err n=0 pid err
    before_path="$(gen_count '# product spawn: path=')"
    before_err="$(gen_count '# product spawn: err=')"
    send_line "spawn $1"
    while [ "$n" -lt "$GSTEP" ]; do
        now_path="$(gen_count '# product spawn: path=')"
        now_err="$(gen_count '# product spawn: err=')"
        if [ "$now_path" -gt "$before_path" ]; then
            pid="$(LC_ALL=C grep -a -E '# product spawn: path=' "$GLOG" | tail -1 |
                sed -n 's/.*# product spawn: path=[^ ]* pid=\([0-9][0-9]*\) .*/\1/p')"
            echo "$pid"
            return 0
        fi
        if [ "$now_err" -gt "$before_err" ]; then
            err="$(LC_ALL=C grep -a -E '# product spawn: err=' "$GLOG" | tail -1 |
                sed -n 's/.*# product spawn: err=\([0-9][0-9]*\).*/\1/p')"
            echo "err:$err"
            return 0
        fi
        kill -0 "$GQPID" 2>/dev/null || break
        sleep 0.1
        n=$((n + 1))
    done
    echo ""
    return 1
}

# `stop_g` — dừng QEMU General của **đúng script này** (PID riêng, không `pkill`).
stop_g() {
    kill "$GQPID" 2>/dev/null || true
    wait "$GQPID" 2>/dev/null || true
}

# `kill_g <pid>` — `kill <pid>` ⇒ đúng con: code=0, kernel `child=1`, exit code=137, reap sạch,
# `wait` trả 137.
kill_g() {
    local kpid="$1"
    send_line "kill $kpid"
    if wait_shell "kill pid=$kpid code=0\$"; then
        good "kill $kpid: shell nhận code=0 (kernel xác nhận đúng con)"
    else
        bad "kill $kpid: thiếu '# shell: kill pid=$kpid code=0'"
    fi
    check "kill $kpid: kernel bằng chứng kết liễu đúng con (child=1)" "$GLOG" \
        "# product spawn kill: pid=$kpid code=0 child=1\$"
    if wait_g "# product spawn exit: pid=$kpid stop=exit code=137\$"; then
        good "kill $kpid: con dừng (exit code=137 từ Machine::exit)"
    else
        bad "kill $kpid: thiếu '# product spawn exit: pid=$kpid stop=exit code=137'"
    fi
    if wait_g "# product spawn reap: pid=$kpid .*inactive=1 .* check=1\$"; then
        good "kill $kpid: reap sạch (inactive=1, check_objmem=1)"
    else
        bad "kill $kpid: thiếu dòng reap sạch cho pid=$kpid"
    fi
    send_line "wait $kpid"
    if wait_shell "wait pid=$kpid code=137\$"; then
        good "kill $kpid: wait trả đúng mã 137"
    else
        bad "kill $kpid: 'wait' phải trả code=137"
    fi
}

build_general
seed_disk_general() {
    local disk="$1"
    rm -f "$disk"
    dd if=/dev/zero of="$disk" bs=1024 count=4096 >/dev/null 2>&1 || return 1
    "$FSUTIL" mkfs "$disk" >/dev/null || return 1
    "$FSUTIL" put-file "$disk" /hello.elf "$GELFS/hello.elf" || return 1
    "$FSUTIL" put-file "$disk" /spin.elf "$GELFS/spin.elf" || return 1
    "$FSUTIL" get "$disk" /spin.elf >"$disk.get" || return 1
    cmp -s "$disk.get" "$GELFS/spin.elf" || return 1
    rm -f "$disk.get"
}
seed_disk_general "$GDISK" || die "seed đĩa General FAIL (thiếu $FSUTIL / ELF?)"
rm -f "$GFIFO"
mkfifo "$GFIFO" || die "không tạo được FIFO General"
: >"$GLOG"
(exec "$QEMU" -machine virt,aia=none,aclint=on -bios "$SBI" -kernel "$GIMAGE" -nographic \
    -cpu rv64 -m 128M -smp 1 -no-reboot \
    -drive "file=$GDISK,if=none,id=d0,format=raw" \
    -device "virtio-blk-pci,drive=d0" \
    -netdev user,id=n0 -device "virtio-net-pci,netdev=n0" \
    <"$GFIFO" >"$GLOG" 2>&1) &
GQPID=$!
exec 9<>"$GFIFO"
# Từ đây trap `cleanup` của script dọn **QEMU General** (PID riêng) + FIFO/đĩa của nó.
QPID="$GQPID"
FIFO="$GFIFO"
DISK="$GDISK"

gwaited=0
while [ "$gwaited" -lt "$READY_DS" ] && ! has "$GLOG" '^shell>$'; do
    kill -0 "$GQPID" 2>/dev/null || break
    sleep 0.1
    gwaited=$((gwaited + 1))
done
if ! has "$GLOG" '^shell>$'; then
    stop_g
    echo "# spawn.sh: General KHÔNG lên prompt shell> (xem $GLOG)" >&2
    echo "# spawn.sh: checks=$CHECKS fails=$FAILS log=$GLOG"
    exit 1
fi
good "general: boot product-general lên prompt shell> (một QEMU)"

# ---- 1) `spawn` lần 1: hello — chạy tới Exit, reap về đường cơ sở, `wait` = 0
GP1="$(spawn_g '/hello.elf a b')"
if printf '%s' "$GP1" | grep -qE '^[0-9]+$'; then
    good "spawn #1 hello: pid=$GP1"
    check "spawn #1: kernel nạp ô pool 0 (va_slot=7 tcb_slot=15 sc_slot=26)" "$GLOG" \
        "# product spawn: path=/hello\\.elf pid=$GP1 tcb=$GP1 va_slot=7 tcb_slot=15 sc_slot=26 pool=0 .* check=1 "
    wait_g "# product spawn exit: pid=$GP1 stop=exit code=0\$" || true
    check "spawn #1: con in argv + Exit 0" "$GLOG" '# hello: argv n=3 a=/hello\.elf b=a c=b$'
    check "spawn #1: exit code=0" "$GLOG" "# product spawn exit: pid=$GP1 stop=exit code=0\$"
    # **KT-906** — chờ `procsrv` đã tiêu `FAULT_EXIT` (`# proc: recv exit`) và kernel reap xong
    # trước khi kiểm `reap`/gửi `wait`; nếu không, dưới tải T2 TAP reap/wait có thể đỏ oan dù
    # marker xuất hiện muộn (bằng chứng: T2 KT-904 pass1 TAP 26/27 thiếu, check reap=7 sau đó xanh).
    wait_g "# proc: recv exit pid=$GP1 code=0\$" "$GSTEP" || true
    wait_g "# product spawn reap: pid=$GP1 va_slot=7 tcb_slot=15 sc_slot=26 arena_slot=54 inactive=1 .* check=1\$" "$GSTEP" || true
    check "spawn #1: reap sạch (inactive=1 check=1)" "$GLOG" \
        "# product spawn reap: pid=$GP1 va_slot=7 tcb_slot=15 sc_slot=26 arena_slot=54 inactive=1 .* check=1\$"
    send_line "wait $GP1"
    wait_shell "wait pid=$GP1 code=0\$" || true
    check_shell "spawn #1: wait code=0" "wait pid=$GP1 code=0\$"
else
    bad "spawn #1 hello: shell không trả pid (nhận '$GP1') — ĐỎ-TRƯỚC nếu err=14/thiếu"
    stop_g
    echo "# spawn.sh: dừng phần General vì spawn lần 1 hỏng ('$GP1')"
    echo "# spawn.sh: checks=$CHECKS fails=$FAILS log=$GLOG"
    exit 1
fi

# ---- 2) 4 con `/spin.elf` sống **đồng thời** (pool 4 ô); lần thứ 5 bị từ chối err=14
GP2="$(spawn_g '/spin.elf')"
if printf '%s' "$GP2" | grep -qE '^[0-9]+$'; then
    good "spawn #2 (lần hai/boot): pid=$GP2 — multi-spawn sống"
    check "spawn #2: pool 0 (va_slot=7 tcb_slot=15 sc_slot=26)" "$GLOG" \
        "# product spawn: path=/spin\\.elf pid=$GP2 tcb=$GP2 va_slot=7 tcb_slot=15 sc_slot=26 pool=0 .* check=1 "
    wait_g '# spin: up$' "$GSTEP" || true
    check "spawn #2: /spin.elf in '# spin: up'" "$GLOG" '# spin: up$'
    GP3="$(spawn_g '/spin.elf')"
    GP4="$(spawn_g '/spin.elf')"
    GP5="$(spawn_g '/spin.elf')"
    ok_ids=1
    for p in "$GP3" "$GP4" "$GP5"; do printf '%s' "$p" | grep -qE '^[0-9]+$' || ok_ids=0; done
    if [ "$ok_ids" = 1 ]; then
        good "spawn #3..#5: ba con nữa sống (pid=$GP3,$GP4,$GP5)"
    else
        bad "spawn #3..#5: không đủ 4 con sống (nhận '$GP3' '$GP4' '$GP5')"
    fi
    check "spawn #3: pool 1 (va_slot=8 tcb_slot=16 sc_slot=27)" "$GLOG" \
        "# product spawn: path=/spin\\.elf pid=$GP3 tcb=$GP3 va_slot=8 tcb_slot=16 sc_slot=27 pool=1 "
    check "spawn #4: pool 2 (va_slot=9 tcb_slot=17 sc_slot=29)" "$GLOG" \
        "# product spawn: path=/spin\\.elf pid=$GP4 tcb=$GP4 va_slot=9 tcb_slot=17 sc_slot=29 pool=2 "
    check "spawn #5: pool 3 (va_slot=10 tcb_slot=19 sc_slot=40)" "$GLOG" \
        "# product spawn: path=/spin\\.elf pid=$GP5 tcb=$GP5 va_slot=10 tcb_slot=19 sc_slot=40 pool=3 "
    GPFULL="$(spawn_g '/spin.elf')"
    if [ "$GPFULL" = "err:14" ]; then
        good "spawn #6 (pool đầy): err=14 (Busy) — biên pool 4 ô, không nới hằng"
    else
        bad "spawn #6 (pool đầy): phải err=14, nhận '$GPFULL'"
    fi
    check "spawn #6: kernel in err=14 name=Busy" "$GLOG" '# product spawn: err=14 name=Busy '
    if [ "$(gen_count '# product spawn: path=')" -eq 5 ]; then
        good "spawn #6: KHÔNG nạp thêm (đúng 5 lần nạp thành công)"
    else
        bad "spawn #6: số lần nạp thành công phải là 5 ($(gen_count '# product spawn: path='))"
    fi
else
    bad "spawn #2 /spin.elf: shell không trả pid (nhận '$GP2') — ĐỎ-TRƯỚC nếu err=14/thiếu"
    stop_g
    echo "# spawn.sh: dừng phần General vì spawn lần 2 hỏng ('$GP2')"
    echo "# spawn.sh: checks=$CHECKS fails=$FAILS log=$GLOG"
    exit 1
fi

# ---- 3) `ps`/`ps-frame` liệt kê 4 con đang sống (pid + state=Ready)
send_line 'ps'
wait_shell 'ps-frame n=7 bytes=[0-9]+ hex=[0-9a-f]+$' || true
check_shell "ps: n=7 (3 dịch vụ nền + 4 con spawn sống)" 'ps n=7$'
check_shell "ps-frame: khung Snapshot n=7" 'ps-frame n=7 bytes=[0-9]+ hex=[0-9a-f]+$'
for p in "$GP2" "$GP3" "$GP4" "$GP5"; do
    check_shell "ps: liệt kê con pid=$p state=Ready" "  pid=$p state=Ready\$"
done
SHELLPID="$(gclean | LC_ALL=C grep -a -E '^  pid=' | sed -n '2p' |
    sed -n 's/^  pid=\([0-9][0-9]*\) .*/\1/p')"
if [ -n "$SHELLPID" ]; then
    good "ps: đọc được pid shell từ bảng (pid=$SHELLPID, dòng thứ hai = shell sau procsrv)"
else
    bad "ps: không đọc được pid shell từ bảng"
fi

# ---- 4) `kill` dừng **đúng** con + thu hồi sạch; con khác vẫn sống; `wait` trả 137
kill_g "$GP2"
send_line 'ps'
wait_shell 'ps-frame n=6 ' || true
check_shell "sau kill: ps n=6 (còn 3 con sống)" 'ps n=6$'
if [ "$(shell_count "^  pid=$GP2 state=")" -eq 1 ]; then
    good "sau kill: pid=$GP2 KHÔNG còn trong ps (chỉ dòng cũ của lần ps trước)"
else
    bad "sau kill: pid=$GP2 còn/bị lặp trong ps ($(shell_count "^  pid=$GP2 state=") dòng)"
fi
for p in "$GP3" "$GP4" "$GP5"; do
    check_shell "sau kill: con khác vẫn sống pid=$p" "  pid=$p state=Ready\$"
done

# ---- 5) từ chối **có tên**: pid dịch vụ lõi (shell) ⇒ code=3, shell còn sống; pid lạ ⇒ code=2
if [ -n "$SHELLPID" ]; then
    send_line "kill $SHELLPID"
    wait_shell "kill pid=$SHELLPID code=3\$" || true
    check_shell "kill shell(pid=$SHELLPID): procsrv trả code=3 (Refused)" "kill pid=$SHELLPID code=3\$"
    check "kill shell: kernel từ chối có tên (code=3 child=0)" "$GLOG" \
        "# product spawn kill: pid=$SHELLPID code=3 child=0\$"
    send_line 'echo still-alive'
    wait_shell 'echo still-alive$' || true
    check_shell "kill shell: shell vẫn sống (echo still-alive)" 'echo still-alive$'
fi
send_line 'kill 999999'
wait_shell 'kill pid=999999 code=2$' || true
check_shell "kill pid lạ: shell nhận code=2 (NotFound)" 'kill pid=999999 code=2$'
check "kill pid lạ: kernel trả code=2 child=0" "$GLOG" '# product spawn kill: pid=999999 code=2 child=0$'

# ---- 6) tái dùng ô vừa trả (pool 0/va_slot=7/TCB 15/SC 26) cho con kế tiếp
GP6="$(spawn_g '/spin.elf')"
if printf '%s' "$GP6" | grep -qE '^[0-9]+$'; then
    good "spawn #7 sau kill: pid=$GP6 (ô 0 tái dùng)"
    check "spawn #7: tái dùng pool 0 va_slot=7 tcb_slot=15 sc_slot=26 arena=54" "$GLOG" \
        "# product spawn: path=/spin\\.elf pid=$GP6 tcb=$GP6 va_slot=7 tcb_slot=15 sc_slot=26 pool=0 "
else
    bad "spawn #7 sau kill: shell không trả pid (nhận '$GP6')"
fi
wait_g '# spin: up$' "$GSTEP" || true

# ---- 7) kill nốt 3 con còn lại + con mới; ps về 3 dịch vụ nền; spawn lại hello xanh
kill_g "$GP3"
kill_g "$GP4"
kill_g "$GP5"
if printf '%s' "$GP6" | grep -qE '^[0-9]+$'; then kill_g "$GP6"; fi
send_line 'ps'
wait_shell 'ps-frame n=3 ' || true
check_shell "sau kill hết con: ps n=3 (chỉ 3 dịch vụ nền)" 'ps n=3$'
# `spawn #8` dùng lại pid 140: ghi số dòng `exit`/`recv exit` code=0 hiện có trước khi spawn
# để chờ **sự kiện mới** thay vì khớp dòng cũ của spawn #1.
PRE_EXIT0="$(gen_count '# product spawn exit: pid=[0-9][0-9]* stop=exit code=0')"
PRE_PROC0="$(gen_count '# proc: recv exit pid=[0-9][0-9]* code=0')"
GP7="$(spawn_g '/hello.elf')"
if printf '%s' "$GP7" | grep -qE '^[0-9]+$'; then
    good "spawn #8 sau khi pool rỗng: pid=$GP7 (ô 0 tái dùng)"
    check "spawn #8: pool 0 va_slot=7 tcb_slot=15 sc_slot=26" "$GLOG" \
        "# product spawn: path=/hello\\.elf pid=$GP7 tcb=$GP7 va_slot=7 tcb_slot=15 sc_slot=26 pool=0 "
    # Chờ đúng `Exit` mới của spawn #8, rồi chờ `procsrv` đã tiêu `FAULT_EXIT` (dòng
    # `# proc: recv exit ... code=0` mới): lúc đó `wait` mới chắc trả 0, không trả mã cũ 137.
    wait_count_gt "# product spawn exit: pid=$GP7 stop=exit code=0" "$PRE_EXIT0" "$GSTEP" || true
    wait_count_gt "# proc: recv exit pid=$GP7 code=0" "$PRE_PROC0" "$GSTEP" || true
    send_line "wait $GP7"
    # Đồng bộ đầu ra shell sau `wait` (không dựa vào dòng `wait pid=140 code=0` cũ của spawn #1).
    send_line 'echo wait-sync-kt893'
    wait_shell 'echo wait-sync-kt893' "$GSTEP" || true
    LAST_WAIT="$(gclean | LC_ALL=C grep -a -E '^# shell: wait pid=' | tail -1)"
    if printf '%s\n' "$LAST_WAIT" | LC_ALL=C grep -a -qE "^# shell: wait pid=$GP7 code=0\$"; then
        good "spawn #8: wait code=0 sau chuỗi kill/reap"
    else
        bad "spawn #8: wait code=0 sau chuỗi kill/reap (nhận '$LAST_WAIT')"
    fi
else
    bad "spawn #8: shell không trả pid (nhận '$GP7')"
fi

# ---- 8) không rò: đường cơ sở `# product spawn pool:` == dòng reap cuối; 7 reap check=1
# `spawn_caps` (không phải `caps` toàn cục): khi `shell` chờ input, `termsrv` giữ cap `Frame`
# đệm của client trong receive-window CNode riêng (ô 13) — hợp lệ, xoá khi request xong — nên
# `caps` toàn cục lệch ±1 ngoài phạm vi spawn (bằng chứng `KT-893`). `spawn_caps` chỉ đếm cap
# không nằm trong CNode nào (VSpace/Frame loader) hoặc trong CNode gốc (TCB/SC pool).
# Chờ đủ 7 dòng reap (pid tái dùng ở spawn #8 làm `wait_shell` cũ khớp oan trước khi reap in).
wait_count_gt '# product spawn reap: ' 6 "$GSTEP" || true
check "pool: đường cơ sở in check=1" "$GLOG" '# product spawn pool: slots=4 .* check=1$'
if [ "$(gen_count '# product spawn reap: ')" -eq 7 ] &&
    [ "$(gen_count '# product spawn reap: .* inactive=1 .* check=1$')" -eq 7 ]; then
    good "reap: đúng 7 lần, cả 7 inactive=1 + check_objmem=1"
else
    bad "reap: $(gen_count '# product spawn reap: ') lần / $(gen_count '# product spawn reap: .* inactive=1 .* check=1$') sạch — cần 7/7"
fi
POOL_LINE="$(LC_ALL=C grep -a -E '# product spawn pool: ' "$GLOG" | head -1)"
LAST_REAP="$(LC_ALL=C grep -a -E '# product spawn reap: ' "$GLOG" | tail -1)"
leak_ok=1
for k in objects mappings vspaces frames page_tables core_used spawn_caps; do
    a="$(printf '%s\n' "$POOL_LINE" | sed -n "s/.* $k=\([0-9][0-9]*\).*/\1/p" | head -1)"
    b="$(printf '%s\n' "$LAST_REAP" | sed -n "s/.* $k=\([0-9][0-9]*\).*/\1/p" | head -1)"
    if [ -z "$a" ] || [ "$a" != "$b" ]; then
        leak_ok=0
        echo "# spawn.sh: rò $k: cơ sở='$a' reap cuối='$b'"
    fi
done
if [ "$leak_ok" = 1 ]; then
    good "không rò: objects/caps(spawn)/mappings/vspaces/frames/page_tables/core_used sau reap = đường cơ sở"
else
    bad "rò tài nguyên: số đo reap cuối khác đường cơ sở"
fi

# ---- 9) thoát sạch; spawns=7 thành công (lần 5 err=14 không tính); general line
send_line 'exit'
wait_g '# product halt:' "$TIMEOUT_DS" || true
check "halt General: shell_exit=0" "$GLOG" '# product halt: shell_exit=0 '
check "halt General: 7 spawn thành công (spawns=7)" "$GLOG" '# product halt spawn: spawns=7$'
check "general: dòng '# general:' của ảnh (untypeds=6, 0 VM Untyped mới)" "$GLOG" \
    '# general: model=machine_untyped bytes=703944 .* untypeds=6 .* ok=[01]$'
check_absent "General: 0 dòng PANIC" "$GLOG" '^PANIC'
check_absent "General: 0 'not ok'" "$GLOG" '^not ok'
stop_g

echo "# spawn.sh: checks=$CHECKS fails=$FAILS pid=$PID image=$IMAGE log=$LOG general_log=$GLOG"
[ "$FAILS" -eq 0 ] || exit 1
exit 0
