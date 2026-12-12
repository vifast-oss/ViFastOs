#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **`KT-726`** (`D2-362`, `Q-6`) — runner **điện nguồn** riscv64: `PowerControl.{SystemOff,
# SystemReset}` từ **U-mode thật** (shell `shutdown`/`reboot`) trên QEMU `virt`.
#
# # Vì sao runner riêng
#
# `product-riscv64.sh` boot ảnh sản phẩm với **`-no-reboot`**: mọi `reset` làm QEMU **thoát**
# nên không thể chứng minh "khởi động lại thật" (2 lần boot). Runner này cố ý **KHÔNG** dùng
# `-no-reboot` và đo đúng ba việc mà `D2-362` đòi:
#
#   1. `shutdown` ⇒ shell in `# shell: power off ok`, kernel in `# power: off ok`, QEMU **thoát
#      mã 0** (khách tắt máy thật, không phải watchdog/halt của harness);
#   2. `reboot` ⇒ `# power: reset ok` rồi **boot lại thật**: log có **2** dòng
#      `# k3 image=product`; lần boot thứ hai vẫn dùng được (`shutdown` tiếp ⇒ exit 0);
#   3. ca âm `--negative no-shell` (ảnh **không** shell/cap điện nguồn): boot sạch, **0 PANIC**,
#      **0** dòng `# power:`; cộng với ca host của `vifast-core` (`invoke_power_tests`), nơi
#      cap/method thiếu ⇒ `NotSupported` **18** fail-closed.
#
# # Kênh điều khiển
#
# FIFO làm stdin của `-nographic` (cùng khuôn `product-riscv64.sh`): runner **chờ evidence của
# khách** (`shell>` / marker) rồi mới gửi lệnh kế — không `sleep` mù. Mỗi ca có **deadline có
# tên** (`BOOT_TIMEOUT_S`, `POWER_TIMEOUT_S`, `REBOOT_TIMEOUT_S`) và **luôn** dọn QEMU của chính
# nó (`kill <pid>` + `wait`, đóng FIFO, xoá tệp tạm) — cấm `pkill -f qemu-system` (AGENTS §9).
#
# Dùng:
#   bash test/boot/power.sh [--image <ảnh>] [--features <ds>] [--no-build]
#                           [--negative no-shell] [--print-logdir] [--help]
#
# Exit: 0 = mọi phép kiểm đạt; 1 = có phép kiểm đỏ; 2 = lỗi cấu hình/môi trường.
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=../../bin/lib/os-root.sh
. "$HERE/../../bin/lib/os-root.sh"
os_root_init "$HERE"
V2_ROOT="$OS_SRC"
REPO_ROOT="$OS_ROOT"
# shellcheck source=/dev/null
. "$HERE/lib/env.sh"

MANIFEST="$V2_ROOT/kernel/Cargo.toml"
TARGET="riscv64gc-unknown-none-elf"
# **`KT-679`** — cùng một biến thư mục đích với các runner khác (không hardcode `target/release`).
# **Q-2f** — target riêng (tránh ảnh stale feature khác khi chạy trong cổng).
TD="${KT726_TARGET:-$V2_ROOT/target-task/kt726}"
IMG_DIR="$TD/$TARGET/release"
IMG="$IMG_DIR/vifast-kbin-riscv64"
IMG_NOSHELL="$IMG_DIR/vifast-kbin-riscv64-noshell"
IMG_POSITIVE="$IMG_DIR/vifast-kbin-riscv64-positive"

FEATURES="product-all"
BUILD=1
NEGATIVE=""
# Deadline **có tên** (giây, đo bằng nhịp 0,1 s ở dưới). Boot ảnh sản phẩm trên máy đo ~2 s;
# trần rộng để không flake dưới tải, nhưng **có** trần để treo là đỏ có tên (không treo runner).
BOOT_TIMEOUT_S="${BOOT_TIMEOUT_S:-90}"
POWER_TIMEOUT_S="${POWER_TIMEOUT_S:-60}"
REBOOT_TIMEOUT_S="${REBOOT_TIMEOUT_S:-120}"
SMP="${SMP:-1}"

usage() {
    sed -n '2,40p' "$0" | sed -n 's/^# \{0,1\}//p'
}

while [ $# -gt 0 ]; do
    case "$1" in
        --image) IMG="${2:-}"; BUILD=0; shift 2 ;;
        --features) FEATURES="${2:-}"; shift 2 ;;
        --no-build) BUILD=0; shift ;;
        --negative) NEGATIVE="${2:-}"; shift 2 ;;
        --smp) SMP="${2:-}"; shift 2 ;;
        --print-logdir) PRINT_LOGDIR=1; shift ;;
        --help|-h) usage; exit 0 ;;
        *) echo "# power.sh: tham số lạ: $1" >&2; exit 2 ;;
    esac
done
PRINT_LOGDIR="${PRINT_LOGDIR:-0}"

LOGDIR="$(v2_env_logdir q6-power KT726_LOGDIR)" || { echo "# power.sh: không tạo được LOGDIR" >&2; exit 2; }
mkdir -p "$LOGDIR" || exit 2
if [ "$PRINT_LOGDIR" = 1 ]; then echo "$LOGDIR"; exit 0; fi

FAILS=0
good() { printf '# ok    %s\n' "$*"; }
bad() {
    printf '# ĐỎ    %s\n' "$*"
    FAILS=$((FAILS + 1))
}
die() {
    printf '# power.sh: %s\n' "$*" >&2
    exit 2
}

# ---------------------------------------------------------------- công cụ
QEMU="$(command -v qemu-system-riscv64 || true)"
[ -n "$QEMU" ] || die "không có qemu-system-riscv64"
SBI="${OPENSBI:-}"
if [ -z "$SBI" ]; then
    for c in /opt/homebrew/share/qemu/opensbi-riscv64-generic-fw_dynamic.bin \
        /usr/share/qemu/opensbi-riscv64-generic-fw_dynamic.bin \
        /usr/local/share/qemu/opensbi-riscv64-generic-fw_dynamic.bin; do
        [ -f "$c" ] && {
            SBI="$c"
            break
        }
    done
fi
[ -f "${SBI:-/nonexistent}" ] || die "không thấy OpenSBI fw_dynamic (đặt OPENSBI=...)"

has() { LC_ALL=C grep -aqE "$2" "$1" 2>/dev/null; }
count() { LC_ALL=C grep -acE "$2" "$1" 2>/dev/null || true; }
count_or0() { local c; c="$(count "$1" "$2")"; printf '%s' "${c:-0}"; }

# Một ca QEMU = (boot, chờ `shell>` nếu $WITH_SHELL, gửi các lệnh, chờ QEMU thoát) — **luôn** dọn.
#
# Tham số: <nhãn> <tệp log> <1|0 có shell> <hàm kịch bản>.
# Hàm kịch bản nhận `$1` = đường dẫn log, `$2` = PID QEMU, và ghi lệnh vào fd 9.
QEMU_PID=0
FIFO=""
cleanup_qemu() {
    if [ "$QEMU_PID" != 0 ] && kill -0 "$QEMU_PID" 2>/dev/null; then
        kill "$QEMU_PID" 2>/dev/null || true
        wait "$QEMU_PID" 2>/dev/null || true
    fi
    exec 9>&- 2>/dev/null || true
    [ -n "$FIFO" ] && rm -f "$FIFO"
    QEMU_PID=0
    FIFO=""
}
trap 'cleanup_qemu' EXIT INT TERM

boot_case() { # <nhãn> <log> <có-shell 0|1> <hàm-kịch-bản>
    local label="$1" log="$2" with_shell="$3" script="$4"
    FIFO="$LOGDIR/fifo.$label.$$"
    rm -f "$FIFO"
    mkfifo "$FIFO" || die "không tạo được FIFO cho ca $label"
    : >"$log"
    "$QEMU" -machine virt,aia=none,aclint=on -bios "$SBI" -kernel "$QEMU_IMG" -nographic \
        -cpu rv64 -m 128M -smp "$SMP" <"$FIFO" >"$log" 2>&1 &
    QEMU_PID=$!
    exec 9>"$FIFO"
    if [ "$with_shell" = 1 ]; then
        if ! wait_until "$log" '^shell>$' "$BOOT_TIMEOUT_S"; then
            bad "$label: hết hạn BOOT_TIMEOUT_S=${BOOT_TIMEOUT_S}s mà chưa thấy 'shell>' (U-mode chưa lên)"
            cleanup_qemu
            return
        fi
    fi
    "$script" "$log" "$QEMU_PID"
    if wait_exit "$QEMU_PID" "$POWER_TIMEOUT_S"; then
        local rc=0
        wait "$QEMU_PID" 2>/dev/null || rc=$?
        QEMU_PID=0
        if [ "$rc" -eq 0 ]; then
            good "$label: QEMU thoát mã 0"
        else
            bad "$label: QEMU thoát mã $rc (mong đợi 0 — tắt máy thật)"
        fi
    else
        bad "$label: hết hạn POWER_TIMEOUT_S=${POWER_TIMEOUT_S}s mà QEMU chưa thoát (đã kill)"
        cleanup_qemu
        return
    fi
    cleanup_qemu
    LAST_LOG="$log"
}

# Chờ tới khi log khớp regex (nhịp 0,1 s) — `kill -0` phát hiện QEMU chết sớm.
wait_until() { # <log> <regex> <giây>
    local log="$1" re="$2" ticks=$(( $3 * 10 )) n=0
    while [ "$n" -lt "$ticks" ]; do
        has "$log" "$re" && return 0
        [ "$QEMU_PID" != 0 ] && ! kill -0 "$QEMU_PID" 2>/dev/null && return 1
        sleep 0.1
        n=$((n + 1))
    done
    return 1
}

# Chờ tới khi log có ≥ <n> dòng khớp regex (cho `# k3 image=product` của lần boot thứ hai).
wait_count() { # <log> <regex> <n> <giây>
    local log="$1" re="$2" want="$3" ticks=$(( $4 * 10 )) n=0 c
    while [ "$n" -lt "$ticks" ]; do
        c="$(count_or0 "$log" "$re")"
        [ "$c" -ge "$want" ] && return 0
        [ "$QEMU_PID" != 0 ] && ! kill -0 "$QEMU_PID" 2>/dev/null && return 1
        sleep 0.1
        n=$((n + 1))
    done
    return 1
}

# Chờ QEMU tự thoát (không kill) tối đa <giây>; `false` ⇔ còn sống (caller kill + đỏ có tên).
wait_exit() { # <pid> <giây>
    local pid="$1" ticks=$(( $2 * 10 )) n=0
    while [ "$n" -lt "$ticks" ]; do
        kill -0 "$pid" 2>/dev/null || return 0
        sleep 0.1
        n=$((n + 1))
    done
    return 1
}

# ---------------------------------------------------------------- ca 1: shutdown
case_shutdown() { # <log> <pid>
    local log="$1"
    printf 'shutdown\n' >&9
    if wait_until "$log" '^# shell: power off ok$' "$POWER_TIMEOUT_S"; then
        good "shutdown: shell in '# shell: power off ok'"
    else
        bad "shutdown: thiếu '# shell: power off ok' (lệnh không tới shell?)"
    fi
    if wait_until "$log" '^# power: off ok$' "$POWER_TIMEOUT_S"; then
        good "shutdown: kernel in '# power: off ok' (SystemOff đã chạy)"
    else
        bad "shutdown: thiếu '# power: off ok' (invoke_power/nền tảng không chạy SystemOff)"
    fi
}

# ---------------------------------------------------------------- ca 2: reboot (boot lại thật)
case_reboot() { # <log> <pid>
    local log="$1" c
    c="$(count_or0 "$log" '^# k3 image=product')"
    if [ "$c" -eq 1 ]; then
        good "reboot: trước khi reset có đúng 1 dòng '# k3 image=product'"
    else
        bad "reboot: trước khi reset có $c dòng '# k3 image=product' (mong đợi 1)"
    fi
    printf 'reboot\n' >&9
    if wait_until "$log" '^# shell: power reboot ok$' "$POWER_TIMEOUT_S"; then
        good "reboot: shell in '# shell: power reboot ok'"
    else
        bad "reboot: thiếu '# shell: power reboot ok'"
    fi
    if wait_until "$log" '^# power: reset ok$' "$POWER_TIMEOUT_S"; then
        good "reboot: kernel in '# power: reset ok' (SystemReset đã chạy)"
    else
        bad "reboot: thiếu '# power: reset ok'"
    fi
    # **DoD**: khởi động lại **thật** ⇒ log phải có **2** dòng nhận diện ảnh.
    if wait_count "$log" '^# k3 image=product' 2 "$REBOOT_TIMEOUT_S"; then
        good "reboot: boot lại thật — log có 2 dòng '# k3 image=product'"
    else
        bad "reboot: hết hạn REBOOT_TIMEOUT_S=${REBOOT_TIMEOUT_S}s mà chưa có dòng '# k3 image=product' thứ 2 (không phải reset thật; kiểm -no-reboot?)"
    fi
    if [ "$(count_or0 "$log" '^# k3 image=product')" -eq 2 ]; then
        good "reboot: đúng 2 lần boot (không lặp vô hạn)"
    else
        bad "reboot: số dòng '# k3 image=product' = $(count_or0 "$log" '^# k3 image=product') (mong đợi đúng 2)"
    fi
    # Lần boot thứ hai phải dùng được: chờ prompt rồi `shutdown` để máy tắt sạch.
    if wait_count "$log" '^shell>$' 2 "$REBOOT_TIMEOUT_S"; then
        good "reboot: lần boot thứ hai có prompt 'shell>' (hệ thống sống lại)"
    else
        bad "reboot: lần boot thứ hai không lên prompt 'shell>'"
        return
    fi
    printf 'shutdown\n' >&9
    if wait_until "$log" '^# power: off ok$' "$POWER_TIMEOUT_S"; then
        good "reboot: 'shutdown' sau khi boot lại chạy được ('# power: off ok')"
    else
        bad "reboot: 'shutdown' sau khi boot lại không chạy"
    fi
}

# ---------------------------------------------------------------- ca 3 (âm): ảnh không shell/cap
negative_no_shell() {
    local log="$LOGDIR/negative-no-shell.log"
    QEMU_IMG="$IMG_NOSHELL"
    [ -x "$IMG_NOSHELL" ] || die "không thấy ảnh ca âm $IMG_NOSHELL"
    boot_case "ca-âm no-shell" "$log" 0 case_negative_body
    local c
    c="$(count_or0 "$log" 'PANIC')"
    if [ "$c" -eq 0 ]; then
        good "ca âm no-shell: 0 dòng PANIC"
    else
        bad "ca âm no-shell: có $c dòng PANIC"
    fi
    c="$(count_or0 "$log" '^# power:')"
    if [ "$c" -eq 0 ]; then
        good "ca âm no-shell: 0 dòng '# power:' (không có shell/cap điện nguồn ⇒ không ai gọi)"
    else
        bad "ca âm no-shell: có $c dòng '# power:' (ảnh không shell mà vẫn gọi điện nguồn?)"
    fi
    if has "$log" '^# k3 halt$'; then
        good "ca âm no-shell: kết thúc bằng '# k3 halt' (đường sản phẩm không shell giữ nguyên)"
    else
        bad "ca âm no-shell: thiếu '# k3 halt'"
    fi
}

# Thân ca âm: không gửi lệnh nào — ảnh tự `# k3 halt` + thoát 0 (chứng minh boot sạch).
case_negative_body() { :; }

# ---------------------------------------------------------------- dựng ảnh
build_image() {
    [ "$BUILD" = 1 ] || return 0
    echo "# build ảnh sản phẩm ($TARGET, release, features=$FEATURES, CARGO_TARGET_DIR=$TD)"
    if ! (cd "$V2_ROOT" && CARGO_TARGET_DIR="$TD" cargo build --manifest-path "$MANIFEST" \
        -p vifast-kbin-riscv64 --bin vifast-kbin-riscv64 --target "$TARGET" --release \
        --features "$FEATURES") >"$LOGDIR/k726-build.log" 2>&1; then
        tail -20 "$LOGDIR/k726-build.log" >&2
        die "build ảnh sản phẩm FAIL (xem $LOGDIR/k726-build.log)"
    fi
    [ -x "$IMG" ] || die "không thấy ảnh $IMG sau build"
    # Ảnh dương **phải** được sao ra tên riêng **trước** khi dựng ảnh ca âm: cả hai bản dựng
    # cùng ghi một đường dẫn `vifast-kbin-riscv64` (cùng crate, khác feature).
    cp "$IMG" "$IMG_POSITIVE" || die "không sao được ảnh dương sang $IMG_POSITIVE"
    # **Ca âm**: **cùng** crate, **không** feature sản phẩm ⇒ không shell, không cap điện nguồn.
    echo "# build ảnh ca âm no-shell ($TARGET, release, 0 feature sản phẩm, CARGO_TARGET_DIR=$TD)"
    if ! (cd "$V2_ROOT" && CARGO_TARGET_DIR="$TD" cargo build --manifest-path "$MANIFEST" \
        -p vifast-kbin-riscv64 --bin vifast-kbin-riscv64 --target "$TARGET" --release \
        --no-default-features) >"$LOGDIR/k726-build-noshell.log" 2>&1; then
        tail -20 "$LOGDIR/k726-build-noshell.log" >&2
        die "build ảnh ca âm FAIL (xem $LOGDIR/k726-build-noshell.log)"
    fi
    # `--no-default-features` **không** feature nào = ảnh tối thiểu: cùng đường dẫn ảnh, nên
    # **sao** bản không shell ra tên riêng để hai ảnh không đè nhau.
    cp "$IMG" "$IMG_NOSHELL" || die "không sao được ảnh ca âm"
}

QEMU_IMG=""
build_image
# `$IMG` sau bước dựng **ca âm** là bản không shell ⇒ ảnh dương dùng `$IMG_POSITIVE` đã sao.
if [ -x "$IMG_POSITIVE" ]; then IMG="$IMG_POSITIVE"; fi
[ -x "$IMG" ] || die "không thấy ảnh $IMG"
[ -x "$IMG_NOSHELL" ] || die "không thấy ảnh ca âm $IMG_NOSHELL (chạy không --no-build)"
QEMU_IMG="$IMG"

if [ -n "$NEGATIVE" ] && [ "$NEGATIVE" != "no-shell" ]; then
    die "ca âm lạ: $NEGATIVE (chỉ có no-shell)"
fi

echo "# power.sh: logdir=$LOGDIR image=$IMG features=$FEATURES smp=$SMP"

if [ -z "$NEGATIVE" ] || [ "$NEGATIVE" = "no-shell" ]; then
    QEMU_IMG="$IMG"
    boot_case "shutdown" "$LOGDIR/shutdown.log" 1 case_shutdown
    if [ "$(count_or0 "$LOGDIR/shutdown.log" 'PANIC')" -eq 0 ]; then
        good "shutdown: 0 dòng PANIC"
    else
        bad "shutdown: có dòng PANIC trong log"
    fi
    QEMU_IMG="$IMG"
    boot_case "reboot" "$LOGDIR/reboot.log" 1 case_reboot
    if [ "$(count_or0 "$LOGDIR/reboot.log" 'PANIC')" -eq 0 ]; then
        good "reboot: 0 dòng PANIC"
    else
        bad "reboot: có dòng PANIC trong log"
    fi
    negative_no_shell
fi

echo "# power.sh: đỏ=$FAILS (log: $LOGDIR)"
[ "$FAILS" -eq 0 ]
