#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **`KT-473c`** (`D2-324` Đợt 3c Slot 2b) — runner QEMU cho ảnh **`product-smp`**: bộ lập lịch
# **SMP thật** của runtime shell (per-hart `.perhart` của `KT-473b` + hart phụ vào `run_hart`).
# **`Q-7`** — phủ hết trần `MAX_HARTS = 8` (`plat-common/smp.rs`) bằng ca `-smp 8` cùng kịch bản;
# kỳ vọng lấy từ **số đo thật** ở mục "Giới hạn U-mode" dưới đây (không nới ngưỡng).
#
# # Chỉ tiêu (DoD, KHÔNG nới)
#
# Với **cùng một** ảnh `--features product-smp` và cùng kịch bản (`run /u1b-demo.elf` — chương
# trình này `thread::spawn` một luồng `loop {}` thật, đúng ca "một tác vụ giữ CPU" của `KT-471`):
#
# | `-smp` | `u_harts` | `switch` | `refuse` | `# tlb:` | halt |
# |---|---|---|---|---|---|
# | 1 | **= 1** | — | — | `remote=0 … acks=0 timeouts=0` | `shell_exit=0`, 0 PANIC |
# | 2 | **>= 2** | **>= 1** | **= 0** | `shootdowns>0 acks>0 timeouts=0` | `shell_exit=0`, 0 PANIC |
# | 4 | **>= 2** | **>= 1** | **= 0** | `shootdowns>0 acks>0 timeouts=0` | `shell_exit=0`, 0 PANIC |
# | 8 | **>= 2** (đo 2, xem "Giới hạn U-mode") | **>= 1** | **= 0** | `shootdowns>0 targets==acks acks==7*shootdowns timeouts=0` | `shell_exit=0`, 0 PANIC |
#
# Riêng `-smp 8` còn đòi **trần S-mode thật** (không chỉ 8 hart trong DTB): `# smp: … harts=8
# present=0xff online=0xff absent=0x0 … timeout=0`, `started` = 7 hart đã `hart_start` (boot hart
# đã `STARTED` sẵn nên **không** nằm trong `started_mask`), và `# product shell: harts=8` (rig
# nhận đủ 8 hart).
#
# `u_harts` = số hart **thật sự** đã `sret` xuống U-mode (`user::u_hart_count`) — khác `harts`
# (hart online của S-mode). `switch` = số lần ngắt timer cắt lượt **và** đổi trapframe/`satp` sang
# TCB kế đã chạy U-mode; `refuse` = số lần fail-closed vì TCB kế **chưa** đăng ký khe preempt —
# trên ảnh này phải **0**.
#
# # Ca âm `--negative single-hart`
#
# Dựng lại **cùng** ảnh với feature `smp-single-hart`: `build_rig` ép `procsrv` về hart boot ⇒
# chỉ **một** hart xuống U-mode. Runner chạy `-smp 2` và **đòi** `u_harts = 1` (tức phép kiểm
# `u_harts >= 2` của ca dương **phải ĐỎ**) + boot vẫn sạch (`shell_exit=0`, 0 PANIC). Đây là
# chứng minh bộ kiểm có răng, không phải "xanh vì rỗng".
#
# # Giới hạn U-mode trên `-smp 8` (`Q-7` — đo trước, không suy diễn)
#
# Đo trên cây `fef6c80e` (QEMU 11.1.3 + OpenSBI `fw_dynamic`, log `agent/JOURNAL/q7/`):
#   # smp: boot=3 harts=8 present=0xff online=0xff started=0xf7 absent=0x0 timeout=0 …
#   # smp: u_harts=2 switch=1 u_timer=3090 preempt=36 ret=35 refuse=0
#   # tlb: shootdowns=45 targets=315 tlb_shootdown_acks=315 timeouts=0 busy=0
# Kernel đạt **8/8 hart ở S-mode** (`present`/`online` = `0xff`) nhưng chỉ **2** hart xuống U-mode:
# `KT-473c` chỉ đưa **một** hart phụ vào `run_hart` (boot hart vốn đã ở U-mode ⇒ 1 + 1 = 2), nên
# trần U-mode hiện tại là 2, **không phải 8**. Vì vậy kỳ vọng của ca `-smp 8` là `u_harts >= 2`
# như `-smp 2/4`; đặt `>= 8` là **bịa** và làm đỏ oan. Runner giữ thêm **ca chặn giả định**
# `u_harts < 8` (xanh ⇔ giới hạn còn đúng): nếu kernel đạt 8 hart U-mode thì cổng ĐỎ và người sửa
# buộc phải đo lại + nâng ngưỡng **có bằng chứng**, không âm thầm đổi kỳ vọng.
# `acks == 7 * shootdowns` ở `-smp 8` chứng minh mỗi lần shootdown fan-out tới **đủ 7 hart còn
# lại** (315 = 45 × 7), tức 8 hart thật sự tham gia IPI/TLB — không phải "8 hart online nhưng câm".
#
# Dùng:
#   bash test/boot/product-smp.sh [--image <ELF>] [--features <ds>] [--no-build]
#                                 [--negative single-hart|none] [--print-logdir] [--help]
#                                 [--check-log <smp> <log>]
#
# Exit: 0 = mọi phép kiểm xanh (kể cả ca âm phải-đỏ); 1 = có phép kiểm đỏ; 2 = lỗi môi trường.
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=../../bin/lib/os-root.sh
. "$HERE/../../bin/lib/os-root.sh"
os_root_init "$HERE"
V2_ROOT="$OS_SRC"
REPO_ROOT="$OS_ROOT"
# shellcheck source=/dev/null
. "$HERE/lib/env.sh"
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin:$PATH"

TARGET="riscv64gc-unknown-none-elf"
TD="${CARGO_TARGET_DIR:-$V2_ROOT/kernel/target}"
IMG_DIR="$TD/$TARGET/release"
ELFS="$IMG_DIR/user-elfs"
IMAGE="${KT473C_IMAGE:-$IMG_DIR/vifast-kbin-riscv64}"
FEATURES="${KT473C_FEATURES:-product-smp}"
LOG_DIR="${KT473C_LOGDIR:-$(v2_env_logdir kt473c-product-smp KT473C_LOGDIR)}"
BUILD=1
NEG="single-hart"
CHECK_SMP=""
CHECK_LOG=""
TIMEOUT_DS=1200 # 120 s/boot: FS mount + exec u1b-demo + thread/spin + halt
READY_DS=300    # 30 s tới prompt `shell>`
CHECKS=0
FAILS=0

die() {
    echo "product-smp.sh: $*" >&2
    exit 2
}
bad() {
    FAILS=$((FAILS + 1))
    echo "not ok $((CHECKS + 1)) - $*"
}
good() {
    CHECKS=$((CHECKS + 1))
    echo "ok $CHECKS - $*"
}

usage() {
    cat <<'EOF'
Dùng: bash test/boot/product-smp.sh [--image <ELF>] [--features <ds>] [--no-build]
                                    [--negative single-hart|none] [--print-logdir] [--help]
                                    [--check-log <smp> <log>]

  -smp 1/2/4/8 lần lượt (tuần tự, 1 QEMU/lúc); mỗi boot chờ `shell>` rồi gõ `run /u1b-demo.elf`.
  Mặc định chạy cả ca âm `single-hart` (build lại ảnh với feature `smp-single-hart`).
  `--check-log <smp> <log>`: chỉ chấm lại một log boot đã có (không QEMU, không build) — dùng
  cho ca hồi quy/ca âm của phép kiểm, không phải đường cổng.
EOF
}

while [ $# -gt 0 ]; do
    case "$1" in
        --image) IMAGE="${2:-}"; BUILD=0; shift 2 ;;
        --features) FEATURES="${2:-}"; shift 2 ;;
        --no-build) BUILD=0; shift ;;
        --negative) NEG="${2:-}"; shift 2 ;;
        --check-log)
            [ $# -ge 3 ] || die "cần --check-log <smp> <log>"
            CHECK_SMP="$2"; CHECK_LOG="$3"; shift 3 ;;
        --print-logdir) echo "$LOG_DIR"; exit 0 ;;
        -h | --help) usage; exit 0 ;;
        *) die "tham số lạ: $1" ;;
    esac
done

mkdir -p "$LOG_DIR" || die "không tạo được $LOG_DIR"

find_qemu() {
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
}

FSUTIL=""
find_fsutil() {
    for c in "$TD/release/vifast-fsutil" "$REPO_ROOT/target/release/vifast-fsutil" \
        "$REPO_ROOT/target/debug/vifast-fsutil"; do
        if [ -x "$c" ]; then
            FSUTIL="$c"
            return 0
        fi
    done
    command -v cargo >/dev/null 2>&1 || die "không có cargo để dựng vifast-fsutil"
    ( cd "$REPO_ROOT" && CARGO_TARGET_DIR="$REPO_ROOT/target" \
        cargo build --release -p vifast-fsutil ) >"$LOG_DIR/fsutil-build.log" 2>&1 ||
        die "build vifast-fsutil FAIL (xem $LOG_DIR/fsutil-build.log)"
    FSUTIL="$REPO_ROOT/target/release/vifast-fsutil"
    [ -x "$FSUTIL" ] || die "không thấy $FSUTIL"
}

build_image() { # <tên-log> <features>
    command -v cargo >/dev/null 2>&1 || die "không có cargo (cần build ảnh $2)"
    ( cd "$V2_ROOT/kernel" &&
        CARGO_TARGET_DIR="$TD" cargo build --release -p vifast-kbin-riscv64 \
            --target "$TARGET" --features "$2" ) >"$LOG_DIR/build-$1.log" 2>&1 ||
        die "build ảnh feature=$2 FAIL (xem $LOG_DIR/build-$1.log)"
    [ -f "$IMAGE" ] || die "không thấy ảnh $IMAGE sau build"
}

# `seed_disk <đĩa> <tệp-elf> <đường-dẫn-trong-đĩa>` — ghi rồi đọc lại **từng byte** trên host.
seed_disk() {
    local disk="$1" elf="$2" path="$3"
    rm -f "$disk"
    dd if=/dev/zero of="$disk" bs=1024 count=4096 >/dev/null 2>&1 || return 1
    "$FSUTIL" mkfs "$disk" >/dev/null || return 1
    "$FSUTIL" put-file "$disk" "$path" "$elf" || return 1
    "$FSUTIL" get "$disk" "$path" >"$disk.get" || return 1
    cmp -s "$disk.get" "$elf" || return 1
    rm -f "$disk.get"
}

# `boot_case <tên> <smp> <image> <dòng-lệnh>` — một boot sạch, in đường dẫn log.
boot_case() {
    local name="$1" smp="$2" image="$3" cmd="$4"
    local disk="$LOG_DIR/disk.$name.img"
    local log="$LOG_DIR/$name.log"
    local fifo="$LOG_DIR/fifo.$name.$$"
    local pid waited
    seed_disk "$disk" "$ELFS/u1b-demo.elf" "/u1b-demo.elf" ||
        die "seed đĩa ($name) bằng $FSUTIL FAIL"
    mkfifo "$fifo" || die "không tạo được FIFO"
    : >"$log"
    (exec "$QEMU" -machine virt,aia=none,aclint=on -bios "$SBI" -kernel "$image" -nographic \
        -cpu rv64 -m 128M -smp "$smp" -no-reboot \
        -drive "file=$disk,if=none,id=d0,format=raw" -device "virtio-blk-pci,drive=d0" \
        -netdev user,id=n0 -device "virtio-net-pci,netdev=n0" \
        <"$fifo" >"$log" 2>&1) &
    pid=$!
    exec 9<>"$fifo"
    waited=0
    while [ "$waited" -lt "$READY_DS" ] && ! grep -aq '^shell>$' "$log"; do
        kill -0 "$pid" 2>/dev/null || break
        sleep 0.1
        waited=$((waited + 1))
    done
    if grep -aq '^shell>$' "$log"; then
        printf '%s\n' "$cmd" >&9
    else
        echo "# product-smp: $name KHÔNG lên prompt shell> (xem $log)" >&2
    fi
    waited=0
    while [ "$waited" -lt "$TIMEOUT_DS" ]; do
        grep -aq '^# product halt:' "$log" && break
        grep -aq '^PANIC' "$log" && break
        kill -0 "$pid" 2>/dev/null || break
        sleep 0.1
        waited=$((waited + 1))
    done
    sleep 0.2
    kill "$pid" 2>/dev/null || true
    wait "$pid" 2>/dev/null || true
    exec 9>&-
    rm -f "$fifo" "$disk"
    echo "$log"
}

line() { LC_ALL=C grep -a -E "$2" "$1" 2>/dev/null | tail -1 || true; }
has() { LC_ALL=C grep -aq -E "$2" "$1" 2>/dev/null; }

# `field <dòng> <khoá>` — giá trị `khoá=…` (số, không dấu âm cho các trường đang dùng).
field() { printf '%s\n' "$1" | LC_ALL=C sed -n "s/.*[[:space:]]$2=\([0-9][0-9]*\).*/\1/p" | head -1; }
# `hfield <dòng> <khoá>` — giá trị `khoá=0x…` (mask hex, vd `present`/`online`/`started`).
hfield() { printf '%s\n' "$1" | LC_ALL=C sed -n "s/.*[[:space:]]$2=\(0x[0-9a-fA-F][0-9a-fA-F]*\).*/\1/p" | head -1; }

# `check_capacity8 <tên> <log>` — **`Q-7`**: chứng minh 8 hart **thật** ở S-mode (không chỉ 8 hart
# khai trong DTB): `harts=8`, `present=0xff`, `online=0xff`, `absent=0x0`, `timeout=0`, `started`
# = 7 hart đã `hart_start` (boot hart đã `STARTED` sẵn nên **không** nằm trong `started_mask`).
# Số đo kỳ vọng lấy từ log thật (`agent/JOURNAL/q7/`), không suy diễn.
check_capacity8() {
    local name="$1" log="$2"
    local boot_line harts boot present online started absent timeout expect_started
    boot_line="$(line "$log" '# smp: boot=')"
    if [ -z "$boot_line" ]; then
        bad "$name (-smp 8): thiếu dòng '# smp: boot='"
        return 1
    fi
    harts="$(field "$boot_line" harts)"
    boot="$(field "$boot_line" boot)"
    present="$(hfield "$boot_line" present)"
    online="$(hfield "$boot_line" online)"
    started="$(hfield "$boot_line" started)"
    absent="$(hfield "$boot_line" absent)"
    timeout="$(field "$boot_line" timeout)"
    echo "# product-smp: smp=8 capacity harts=${harts:-?} boot=${boot:-?} present=${present:-?} online=${online:-?} started=${started:-?} absent=${absent:-?} timeout=${timeout:-?}"
    if [ "${harts:-0}" = "8" ]; then
        good "$name (-smp 8): '# smp: harts=8' (đủ 8 hart online ở S-mode)"
    else
        bad "$name (-smp 8): '# smp: harts=${harts:-?}' ≠ 8"
    fi
    if [ "${present:-0}" = "0xff" ] && [ "${online:-0}" = "0xff" ]; then
        good "$name (-smp 8): present=0xff online=0xff (8/8 hart thật trong DTB + online)"
    else
        bad "$name (-smp 8): present=${present:-?} online=${online:-?} (mong 0xff/0xff)"
    fi
    if [ "${absent:-1}" = "0x0" ] && [ "${timeout:-1}" = "0" ]; then
        good "$name (-smp 8): absent=0x0 timeout=0 (không hart nào bị từ chối/chờ quá hạn)"
    else
        bad "$name (-smp 8): absent=${absent:-?} timeout=${timeout:-?} (mong 0x0/0)"
    fi
    # `started_mask` chỉ chứa hart gọi `hart_start` thành công ⇒ đúng 7 hart còn lại (bỏ boot hart).
    if [ -n "${boot:-}" ] && [ -n "${present:-}" ] && [ "${boot:-99}" -lt 8 ]; then
        expect_started="$(printf '0x%x' $((present & ~(1 << boot) & 0xff)))"
        if [ "${started:-}" = "$expect_started" ]; then
            good "$name (-smp 8): started=${started:-?} = 7 hart HSM (boot hart $boot đã STARTED, ngoài mask)"
        else
            bad "$name (-smp 8): started=${started:-?} ≠ $expect_started (mong đủ 7 hart hart_start)"
        fi
    else
        bad "$name (-smp 8): boot=${boot:-?} ngoài [0,8) — không suy được started_mask"
    fi
    if has "$log" '^# product shell: harts=8 '; then
        good "$name (-smp 8): '# product shell: harts=8' (rig nhận đủ 8 hart)"
    else
        bad "$name (-smp 8): thiếu '# product shell: harts=8'"
    fi
    return 0
}

# `check_boot <tên> <smp> <log>` — các phép kiểm chung + chỉ tiêu SMP theo cấu hình.
check_boot() {
    local name="$1" smp="$2" log="$3"
    local smp_line tlb_line u_harts sw ref
    if ! grep -aq '^# product halt:' "$log"; then
        bad "$name: boot không tới '# product halt:' (treo/PANIC?)"
        return 1
    fi
    good "$name: boot tới halt sạch"
    if has "$log" '^PANIC'; then
        bad "$name: có dòng PANIC"
    else
        good "$name: 0 PANIC"
    fi
    if grep -aq '^# product halt: shell_exit=0 ' "$log"; then
        good "$name: halt shell_exit=0"
    else
        bad "$name: thiếu '# product halt: shell_exit=0'"
    fi
    for want in '^# product exec: path=/u1b-demo\.elf src=fs bytes=[1-9][0-9]* ' \
        '^# u1b: spin spawn ok loop=1 syscalls=0$' '^# u1b: spin alive ok$' \
        '^# u1b: done$'; do
        if has "$log" "$want"; then
            good "$name: $want"
        else
            bad "$name: thiếu dấu '$want'"
        fi
    done
    # **`Q-7`** — dòng `# smp: u_harts=` cũng là dòng bằng chứng cuối pha U-mode: hart khác có
    # thể chèn **tiền tố** vào đầu dòng (đo được ở `-smp 4`: `# proc: recv exit pid=# smp:
    # u_harts=2 …`), làm mất neo `^` — cùng lớp với `KT-710` ở dòng tlb. Đọc **không neo**, giữ
    # nguyên chỉ tiêu `u_harts`/`switch`/`refuse` (dòng vắng hẳn vẫn đỏ).
    smp_line="$(line "$log" '# smp: u_harts=')"
    if [ -z "$smp_line" ]; then
        bad "$name: thiếu dòng '# smp: u_harts='"
        return 1
    fi
    u_harts="$(field "$smp_line" u_harts)"
    sw="$(field "$smp_line" switch)"
    ref="$(field "$smp_line" refuse)"
    echo "# product-smp: smp=$smp u_harts=${u_harts:-?} switch=${sw:-?} refuse=${ref:-?}"
    if [ "$smp" = "1" ]; then
        if [ "${u_harts:-0}" = "1" ]; then
            good "$name (-smp 1): u_harts=1 (giữ đường một hart)"
        else
            bad "$name (-smp 1): u_harts=${u_harts:-?} ≠ 1"
        fi
    else
        if [ "${u_harts:-0}" -ge 2 ]; then
            good "$name (-smp $smp): u_harts=$u_harts >= 2"
        else
            bad "$name (-smp $smp): u_harts=${u_harts:-0} < 2 (chưa có hart phụ nào xuống U-mode)"
        fi
        if [ "${sw:-0}" -ge 1 ]; then
            good "$name (-smp $smp): switch=$sw >= 1 (đổi trapframe thật khi cắt lượt)"
        else
            bad "$name (-smp $smp): switch=${sw:-0} < 1"
        fi
        if [ "${ref:-0}" = "0" ]; then
            good "$name (-smp $smp): refuse=0"
        else
            bad "$name (-smp $smp): refuse=${ref:-?} ≠ 0 (TCB kế chưa đăng ký khe preempt)"
        fi
        # **`Q-7`** — ca chặn giả định: kỳ vọng `u_harts >= 8` **KHÔNG** đạt (đo 2). Giữ kỳ vọng
        # `>= 2` ở trên và ghi nhận giới hạn U-mode; nếu kernel đạt 8 thì ca này ĐỎ để buộc đo lại
        # + nâng ngưỡng có bằng chứng (không âm thầm nới).
        if [ "$smp" = "8" ]; then
            if [ "${u_harts:-0}" -lt 8 ]; then
                good "$name (-smp 8): u_harts=$u_harts < 8 — giới hạn U-mode đã biết (chỉ 1 hart phụ vào run_hart); đạt 8 thì ca này ĐỎ"
            else
                bad "$name (-smp 8): u_harts=$u_harts >= 8 — giới hạn đã hết: đo lại + nâng kỳ vọng lên '>= 8' rồi gỡ ca này"
            fi
        fi
    fi
    if [ "$smp" = "8" ]; then
        check_capacity8 "$name" "$log" || true
    fi
    # **`KT-710`** — console nhiều hart: hart khác có thể chèn ký tự vào **giữa** các `write_str`
    # của một dòng (log thật run14: ` code=# tlb: remote=1 …`), làm dòng mất neo `^`. Đọc dòng
    # bằng chứng **không neo**; ngưỡng giữ nguyên (vẫn đòi `shootdowns>0`, `acks>0`, `timeouts=0`).
    # **`Q-7`** — ca `-smp 8` đọc thêm `targets` để đòi `targets == acks` (không mất ack).
    tlb_line="$(line "$log" '# tlb: remote=')"
    if [ -z "$tlb_line" ]; then
        bad "$name: thiếu dòng '# tlb: remote='"
        return 1
    fi
    local remote shoot acks timeouts targets expect_acks
    remote="$(field "$tlb_line" remote)"
    shoot="$(field "$tlb_line" shootdowns)"
    acks="$(field "$tlb_line" tlb_shootdown_acks)"
    timeouts="$(field "$tlb_line" timeouts)"
    targets="$(field "$tlb_line" targets)"
    echo "# product-smp: tlb remote=${remote:-?} shootdowns=${shoot:-?} acks=${acks:-?} timeouts=${timeouts:-?}"
    if [ "${timeouts:-1}" = "0" ]; then
        good "$name: # tlb timeouts=0"
    else
        bad "$name: # tlb timeouts=${timeouts:-?} ≠ 0"
    fi
    if [ "$smp" = "1" ]; then
        if [ "${remote:-1}" = "0" ] && [ "${acks:-1}" = "0" ]; then
            good "$name (-smp 1): remote=0 acks=0 (không IPI, đường cũ)"
        else
            bad "$name (-smp 1): remote=${remote:-?} acks=${acks:-?} (mong 0/0)"
        fi
    else
        if [ "${shoot:-0}" -gt 0 ] && [ "${acks:-0}" -gt 0 ]; then
            good "$name (-smp $smp): shootdowns=$shoot acks=$acks > 0 (IPI TLB thật)"
        else
            bad "$name (-smp $smp): shootdowns=${shoot:-0} acks=${acks:-0} (mong > 0)"
        fi
        # **`Q-7`** — `-smp 8`: mỗi shootdown phải fan-out tới **đủ 7 hart còn lại** (đo 45 × 7 =
        # 315) và `targets == acks` (không mất ack). Đây là bằng chứng 8 hart **tham gia thật**,
        # không chỉ "online nhưng câm".
        if [ "$smp" = "8" ]; then
            expect_acks=$((7 * ${shoot:-0}))
            if [ "${shoot:-0}" -gt 0 ] && [ "${acks:-0}" -eq "$expect_acks" ]; then
                good "$name (-smp 8): acks=$acks = 7 * shootdowns=$shoot (fan-out đủ 7 hart còn lại)"
            else
                bad "$name (-smp 8): acks=${acks:-?} ≠ 7 * shootdowns=${shoot:-?} (=$expect_acks): có hart không ack"
            fi
            if [ -n "${targets:-}" ] && [ "${targets:-x}" = "${acks:-y}" ]; then
                good "$name (-smp 8): targets=$targets = acks (không mất ack TLB)"
            else
                bad "$name (-smp 8): targets=${targets:-?} ≠ acks=${acks:-?}"
            fi
        fi
    fi
    return 0
}

positive() {
    local smp log
    for smp in 1 2 4 8; do
        log="$(boot_case "smp$smp" "$smp" "$IMAGE" 'run /u1b-demo.elf')"
        check_boot "smp$smp" "$smp" "$log" || true
    done
}

negative_single_hart() {
    local image_pos="$LOG_DIR/image-positive"
    cp -f "$IMAGE" "$image_pos" || die "không copy được ảnh dương"
    if ! build_image "negative" "$FEATURES,smp-single-hart"; then
        bad "negative single-hart: build ảnh ca âm FAIL"
        cp -f "$image_pos" "$IMAGE" 2>/dev/null || true
        return 1
    fi
    local log
    log="$(boot_case "neg-single-hart" 2 "$IMAGE" 'run /u1b-demo.elf')"
    local smp_line u_harts
    if grep -aq '^# product halt:' "$log" && ! has "$log" '^PANIC'; then
        good "negative single-hart: boot -smp 2 vẫn sạch (0 PANIC, tới halt)"
    else
        bad "negative single-hart: boot -smp 2 hỏng (không tới halt hoặc PANIC)"
    fi
    # Cùng lớp interleave như `check_boot`: đọc **không neo**, chỉ tiêu `u_harts < 2` không đổi.
    smp_line="$(line "$log" '# smp: u_harts=')"
    u_harts="$(field "$smp_line" u_harts)"
    echo "# product-smp: negative single-hart u_harts=${u_harts:-?}"
    # Đây là **ca âm**: phép kiểm dương `u_harts >= 2` PHẢI đỏ. Ta đòi đúng điều đó, không đòi xanh.
    if [ "${u_harts:-0}" -lt 2 ]; then
        good "negative single-hart: u_harts=${u_harts:-?} < 2 ⇒ phép kiểm dương 'u_harts>=2' ĐỎ (đúng ca âm)"
    else
        bad "negative single-hart: u_harts=${u_harts:-?} >= 2 — ép home=0 KHÔNG có tác dụng"
    fi
    cp -f "$image_pos" "$IMAGE" 2>/dev/null || true
    return 0
}

main() {
    if [ -n "$CHECK_LOG" ] || [ -n "$CHECK_SMP" ]; then
        [ -n "$CHECK_SMP" ] && [ -n "$CHECK_LOG" ] || die "cần --check-log <smp> <log>"
        case "$CHECK_SMP" in 1 | 2 | 4 | 8) ;; *) die "--check-log: smp phải 1|2|4|8 (nhận $CHECK_SMP)" ;; esac
        [ -f "$CHECK_LOG" ] || die "không thấy log $CHECK_LOG"
        check_boot "check-log" "$CHECK_SMP" "$CHECK_LOG" || true
        if [ "$FAILS" -eq 0 ]; then
            echo "# product-smp: checks=$CHECKS fails=0"
            exit 0
        fi
        echo "# product-smp: checks=$CHECKS fails=$FAILS"
        exit 1
    fi
    find_qemu
    [ -f "$ELFS/u1b-demo.elf" ] || die "không thấy $ELFS/u1b-demo.elf (bật feature product-apps)"
    find_fsutil
    if [ "$BUILD" = 1 ]; then
        build_image "positive" "$FEATURES"
    else
        [ -f "$IMAGE" ] || die "không thấy ảnh $IMAGE (--image/--no-build)"
    fi
    echo "# product-smp: image=$IMAGE features=$FEATURES elf=$(wc -c <"$ELFS/u1b-demo.elf" | tr -d ' ') B"
    positive
    case "$NEG" in
        single-hart) negative_single_hart || true ;;
        none) echo "# product-smp: bỏ ca âm (--negative none)" ;;
        *) die "--negative không hỗ trợ: $NEG (single-hart|none)" ;;
    esac
    if [ "$FAILS" -eq 0 ]; then
        echo "# product-smp: checks=$CHECKS fails=0"
        exit 0
    fi
    echo "# product-smp: checks=$CHECKS fails=$FAILS"
    exit 1
}

main "$@"
