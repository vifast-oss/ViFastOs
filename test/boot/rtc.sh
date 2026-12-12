#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **Q-5** — runner **RTC/wall clock** trên QEMU `virt` riscv64 (P1, **0 syscall mới**).
#
# # Phép kiểm (tiêu chí Q-5, D2-359 mục 5)
#
#   1. **boot dương ×2** (`-dtb` mặc định của QEMU): log có `# rtc: epoch=<s> src=google,goldfish-rtc`
#      do kernel đọc **node RTC của DTB thật** (`rtc@101000`), và shell `date` in
#      `# shell: date epoch=<s> utc=YYYY-MM-DDTHH:MM:SSZ` (epoch boot + `ClockRead` đơn điệu).
#      Mỗi boot: epoch lệch giờ host **≤ 5 s**; chuỗi UTC khớp **độc lập** phép đổi của shell
#      (Python `datetime` UTC); `date` không sớm hơn epoch boot và cách nó ≤ 30 s.
#   2. **boot âm ×1** (`-dtb` đã **xoá** node RTC): kernel in
#      `# rtc: none err=18 name=NotSupported reason=no-node (chay tiep khong wall clock)`,
#      shell in `# shell: date err=18 name=NotSupported`, **không PANIC**, shell còn sống và
#      `exit` sạch. Cùng **một ảnh** với boot dương ⇒ khác biệt duy nhất là DTB.
#
# Tổng **ba** phiên QEMU (hai boot dương + một boot âm) — đúng ngân sách Q-5; `dumpdtb` chỉ là
# sinh DTB cấu hình (không nạp kernel, không tính là "boot").
#
# # Vì sao runner riêng (không sửa `product-riscv64.sh` trong task này)
#
# Ảnh dùng `--features product-fs` (shell + FS U-mode, **không** mạng/exec) ⇒ boot ngắn, không
# cần `-drive`/`-netdev`; ca âm cần **DTB biến đổi** (`-dtb`), thứ `product-riscv64.sh` không có
# tham số. Runner này giữ phép kiểm **độc lập, tái lập được** và không đổi byte của runner T2
# hiện có (nợ nối bước cổng ghi ở `agent/JOURNAL/q5-rtc.md`).
#
# Dùng:
#   bash test/boot/rtc.sh [--image <ảnh>] [--features <ds>] [--no-build]
#                         [--logdir <thư-mục>] [--print-logdir] [--help]
#
# Exit: 0 = mọi phép kiểm xanh; 1 = có phép kiểm đỏ; 2 = lỗi cấu hình/môi trường;
#       3 = TỪ CHỐI ĐO (máy đo đang có khoá của tiến trình khác — G1).
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=../../bin/lib/os-root.sh
. "$HERE/../../bin/lib/os-root.sh"
os_root_init "$HERE"
V2_ROOT="$OS_SRC"
REPO_ROOT="$OS_ROOT"

TARGET="riscv64gc-unknown-none-elf"
# **Q-2d** — target riêng (tránh ảnh stale feature khác khi nằm trong cổng).
TD="${KT723_TARGET:-$V2_ROOT/target-task/kt723}"
IMG_DIR="$TD/$TARGET/release"
IMAGE=""
FEATURES="${Q5_FEATURES:-product-fs}"
SMP="${Q5_SMP:-1}"
LOGDIR="${Q5_LOGDIR:-$REPO_ROOT/agent/JOURNAL/q5}"
BUILD=1
TIMEOUT_DS=600 # 60 s/boot — ảnh product-fs không mạng, boot ngắn; hạn cứng fail-closed
READY_DS=300   # 30 s tới `shell>` đầu tiên
CHECKS=0
FAILS=0

usage() {
    cat <<'EOF'
Dùng: bash test/boot/rtc.sh [--image <ảnh>] [--features <ds>] [--no-build]
                            [--logdir <thư-mục>] [--print-logdir] [--help]

  --image <ảnh>   dùng ảnh đã build (mặc định: $TD/<target>/release/vifast-kbin-riscv64)
  --features <ds> danh sách feature khi build (mặc định product-fs)
  --no-build      không dựng ảnh; thiếu ảnh ⇒ từ chối có tên (exit 2)
  --logdir <dir>  nơi lưu log (mặc định agent/JOURNAL/q5)
EOF
}

die() {
    echo "rtc.sh: $*" >&2
    exit 2
}
good() {
    CHECKS=$((CHECKS + 1))
    echo "ok $CHECKS - $*"
}
bad() {
    CHECKS=$((CHECKS + 1))
    FAILS=$((FAILS + 1))
    echo "not ok $CHECKS - $*"
}

while [ $# -gt 0 ]; do
    case "$1" in
        --image) IMAGE="${2:-}"; shift 2 ;;
        --features) FEATURES="${2:-}"; shift 2 ;;
        --no-build) BUILD=0; shift ;;
        --logdir) LOGDIR="${2:-}"; shift 2 ;;
        --print-logdir) echo "$LOGDIR"; exit 0 ;;
        -h | --help) usage; exit 0 ;;
        *) die "tham số lạ: $1" ;;
    esac
done
case "$SMP" in '' | *[!0-9]*) die "Q5_SMP phải là số" ;; esac

QEMU="$(command -v qemu-system-riscv64 || true)"
[ -n "$QEMU" ] || die "không có qemu-system-riscv64"
DTC="$(command -v dtc || true)"
[ -n "$DTC" ] || die "không có dtc (device-tree-compiler) — cần cho ca âm (xoá node RTC)"
PY="$(command -v python3.12 || command -v python3.11 || command -v python3 || true)"
[ -n "$PY" ] || die "không có python3 — cần đổi epoch ↔ UTC độc lập"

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

# **G1** — khoá máy đo: chỉ đọc; runner con của cổng đang giữ khoá phải được uỷ quyền đúng PID.
# shellcheck source=/dev/null
. "$V2_ROOT/tools/measure-lock.sh"
if measure_lock_is_held && ! measure_lock_delegation_ok; then
    echo "# rtc.sh: TỪ CHỐI ĐO — máy đo đang giữ khoá (T2/soak của Lead)" >&2
    exit 3
fi

mkdir -p "$LOGDIR" || die "không tạo được LOGDIR=$LOGDIR"
TMP="$(mktemp -d "${TMPDIR:-/tmp}/q5-rtc.XXXXXX")" || die "không tạo được thư mục tạm"
cleanup() {
    [ -n "${PID:-}" ] && kill "$PID" 2>/dev/null || true
    rm -rf "$TMP"
}
trap cleanup EXIT

if [ -z "$IMAGE" ]; then
    if [ "$BUILD" = 1 ]; then
        echo "# rtc.sh: build $TARGET release features=$FEATURES (TD=$TD)"
        (cd "$V2_ROOT" && CARGO_TARGET_DIR="$TD" cargo build --manifest-path kernel/Cargo.toml \
            -p vifast-kbin-riscv64 --bin vifast-kbin-riscv64 --target "$TARGET" --release \
            --features "$FEATURES") >"$LOGDIR/build.log" 2>&1 ||
            die "build ảnh FAIL (xem $LOGDIR/build.log)"
    else
        [ -x "$IMG_DIR/vifast-kbin-riscv64" ] ||
            die "không thấy ảnh $IMG_DIR/vifast-kbin-riscv64 (--no-build: không tự build)"
    fi
    IMAGE="$IMG_DIR/vifast-kbin-riscv64"
fi
[ -x "$IMAGE" ] || die "không thấy ảnh $IMAGE"

has() { LC_ALL=C grep -a -q -E "$2" "$1" 2>/dev/null; }

# `boot` — chạy **một** phiên QEMU, lái shell tới `date`, trả log ở `$LOGDIR/<tag>.log`.
# Đặt các biến toàn cục: BOOT_LOG, BOOT_PID, HOST_BEFORE, HOST_READY, HOST_DATE.
boot() { # $1 = tag, $2 = đường DTB (rỗng = DTB mặc định của QEMU)
    local tag="$1" dtb="${2:-}"
    BOOT_LOG="$LOGDIR/$tag.log"
    HOST_BEFORE=$($DATE_CMD +%s)
    HOST_READY=0
    HOST_DATE=0
    local fifo="$TMP/fifo.$tag"
    rm -f "$fifo"
    mkfifo "$fifo" || die "không tạo được FIFO $fifo"
    local -a args=(-machine virt,aia=none,aclint=on -bios "$SBI" -kernel "$IMAGE" -nographic
        -cpu rv64 -m 128M -smp "$SMP" -no-reboot)
    [ -n "$dtb" ] && args+=(-dtb "$dtb")
    : >"$BOOT_LOG"
    (exec "$QEMU" "${args[@]}" <"$fifo" >"$BOOT_LOG" 2>&1) &
    BOOT_PID=$!
    exec 9<>"$fifo"
    # 1) chờ shell U-mode lên (evidence của khách, không sleep mù).
    local n=0
    while [ "$n" -lt "$READY_DS" ]; do
        has "$BOOT_LOG" '^shell>$' && break
        kill -0 "$BOOT_PID" 2>/dev/null || break
        sleep 0.1
        n=$((n + 1))
    done
    HOST_READY=$($DATE_CMD +%s)
    if ! has "$BOOT_LOG" '^shell>$'; then
        kill "$BOOT_PID" 2>/dev/null || true
        wait "$BOOT_PID" 2>/dev/null || true
        exec 9>&-
        return 1
    fi
    return 0
}

# `send_cmd` — gửi một dòng; `wait_re` — chờ evidence khớp regex (hạn 20 s), đỏ nếu QEMU chết.
send_cmd() { printf '%s\n' "$1" >&9; }
wait_re() {
    local re="$1" n=0
    while [ "$n" -lt 200 ]; do
        has "$BOOT_LOG" "$re" && return 0
        kill -0 "$BOOT_PID" 2>/dev/null || return 1
        sleep 0.05
        n=$((n + 1))
    done
    return 1
}

# `finish_boot` — gửi `exit`, chờ ảnh tự halt (hạn 10 s) rồi đóng FIFO; trả 0 nếu halt sạch.
finish_boot() {
    send_cmd 'exit'
    local n=0
    while [ "$n" -lt 100 ]; do
        kill -0 "$BOOT_PID" 2>/dev/null || break
        sleep 0.05
        n=$((n + 1))
    done
    if kill -0 "$BOOT_PID" 2>/dev/null; then
        kill "$BOOT_PID" 2>/dev/null || true
        wait "$BOOT_PID" 2>/dev/null || true
        exec 9>&-
        return 1
    fi
    wait "$BOOT_PID" 2>/dev/null
    exec 9>&-
    return 0
}

# `epoch_of <dòng> <tiền tố>` — lấy số nguyên ngay sau tiền tố trên dòng evidence.
epoch_of() {
    printf '%s' "$1" | sed -n "s/^$2\\([0-9][0-9]*\\).*/\\1/p"
}

# `utc_of <epoch>` — chuỗi UTC độc lập (Python), để canh phép đổi của shell.
utc_of() {
    "$PY" -c 'import datetime,sys; print(datetime.datetime.fromtimestamp(int(sys.argv[1]), datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"))' "$1"
}

# `check_boot_common <tag> <tiền tố kiểu boot>` — kiểm `# rtc:` + `date` khớp host/UTC.
check_boot_common() { # $1 = nhãn, $2 = positive|negative
    local tag="$1" mode="$2" log="$LOGDIR/$1.log"
    local rtc_line date_line rtc_epoch date_epoch utc lo hi conv
    if [ "$mode" = "positive" ]; then
        rtc_line="$(LC_ALL=C grep -aE '^# rtc: epoch=[0-9]+ src=google,goldfish-rtc pa=0x[0-9a-f]+ raw_ns=[0-9]+$' "$log" | tail -1)"
        if [ -z "$rtc_line" ]; then
            bad "$tag: thiếu dòng '# rtc: epoch=<s> src=google,goldfish-rtc pa=0x… raw_ns=<n>'"
            return
        fi
        good "$tag: boot đọc epoch từ node RTC thật của DTB — $rtc_line"
        rtc_epoch="$(epoch_of "$rtc_line" '# rtc: epoch=')"
        date_line="$(LC_ALL=C grep -aE '^# shell: date epoch=[0-9]+ utc=[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}Z$' "$log" | tail -1)"
        if [ -z "$date_line" ]; then
            bad "$tag: thiếu '# shell: date epoch=<s> utc=YYYY-MM-DDTHH:MM:SSZ'"
            return
        fi
        good "$tag: shell date in đúng khuôn — $date_line"
        date_epoch="$(epoch_of "$date_line" '# shell: date epoch=')"
        utc="$(printf '%s' "$date_line" | sed -n 's/^.* utc=\([0-9T:-]*Z\)$/\1/p')"
        # (a) epoch lệch host ≤ 5 s: dòng `# rtc:` xuất hiện giữa HOST_BEFORE và HOST_READY.
        lo=$((HOST_BEFORE - 5))
        hi=$((HOST_READY + 5))
        if [ "$rtc_epoch" -ge "$lo" ] && [ "$rtc_epoch" -le "$hi" ]; then
            good "$tag: epoch RTC lệch host ≤ 5 s (host $lo..$hi, rtc $rtc_epoch)"
        else
            bad "$tag: epoch RTC NGOÀI ±5 s của host (host $lo..$hi, rtc $rtc_epoch)"
        fi
        # (b) `date` = epoch_boot + ClockRead: không sớm hơn epoch boot, cách ≤ 30 s, và vẫn khớp host.
        if [ "$date_epoch" -ge "$rtc_epoch" ] && [ "$date_epoch" -le $((rtc_epoch + 30)) ]; then
            good "$tag: date = epoch_boot + ClockRead (boot $rtc_epoch → date $date_epoch)"
        else
            bad "$tag: date KHÔNG nhất quán với epoch_boot (boot $rtc_epoch, date $date_epoch)"
        fi
        lo=$((HOST_BEFORE - 5))
        hi=$((HOST_DATE + 5))
        if [ "$date_epoch" -ge "$lo" ] && [ "$date_epoch" -le "$hi" ]; then
            good "$tag: epoch của date lệch host ≤ 5 s (host $lo..$hi, date $date_epoch)"
        else
            bad "$tag: epoch của date NGOÀI ±5 s của host (host $lo..$hi, date $date_epoch)"
        fi
        # (c) chuỗi UTC do shell tự đổi khớp phép đổi độc lập (không tin một nguồn).
        conv="$(utc_of "$date_epoch")"
        if [ "$conv" = "$utc" ]; then
            good "$tag: utc=${utc} khớp phép đổi độc lập của epoch ${date_epoch}"
        else
            bad "$tag: utc lệch phép đổi độc lập (shell=${utc}, python=${conv}, epoch=${date_epoch})"
        fi
        printf 'rtc_epoch=%s date_epoch=%s utc=%s host_before=%s host_ready=%s host_date=%s log=%s\n' \
            "$rtc_epoch" "$date_epoch" "$utc" "$HOST_BEFORE" "$HOST_READY" "$HOST_DATE" "$log" \
            >>"$LOGDIR/host-epochs.txt"
    else
        if has "$log" '^# rtc: epoch='; then
            bad "$tag: DTB không có node RTC nhưng vẫn in '# rtc: epoch=' (phải fail-closed)"
        else
            good "$tag: không có '# rtc: epoch=' khi DTB thiếu node RTC"
        fi
        if has "$log" '^# rtc: none err=18 name=NotSupported reason=no-node \(chay tiep khong wall clock\)$'; then
            good "$tag: kernel in '# rtc: none err=18 name=NotSupported reason=no-node'"
        else
            bad "$tag: thiếu dòng '# rtc: none err=18 name=NotSupported reason=no-node …'"
        fi
        if has "$log" '^# shell: date err=18 name=NotSupported$'; then
            good "$tag: shell date trả err=18 có tên (không đoán epoch)"
        else
            bad "$tag: thiếu '# shell: date err=18 name=NotSupported'"
        fi
        if has "$log" '^PANIC'; then
            bad "$tag: vẫn PANIC khi thiếu node RTC (phải chạy tiếp, fail-closed)"
        else
            good "$tag: không PANIC khi thiếu node RTC"
        fi
        if has "$log" '^shell>$'; then
            good "$tag: shell U-mode vẫn sống sau ca âm"
        else
            bad "$tag: shell không lên (ca âm làm chết boot)"
        fi
        if [ "$HALT_OK" = 1 ]; then
            good "$tag: shell 'exit' → ảnh tự halt sạch"
        else
            bad "$tag: ảnh không halt sạch sau 'exit' (hết hạn)"
        fi
    fi
}

DATE_CMD="$(command -v date || true)"

# ---------------------------------------------------------------- boot dương 1
echo "# rtc.sh: boot dương 1/2 (DTB mặc định QEMU virt — có rtc@101000)"
if boot boot-a ""; then
    send_cmd 'date'
    if wait_re '^# shell: date epoch='; then
        HOST_DATE=$($DATE_CMD +%s)
        HALT_OK=0
        finish_boot && HALT_OK=1
        check_boot_common boot-a positive
        RTC_A="$(sed -n 's/^rtc_epoch=\([0-9]*\) .*/\1/p' "$LOGDIR/host-epochs.txt" | tail -1)"
        DATE_A="$(sed -n 's/^rtc_epoch=[0-9]* date_epoch=\([0-9]*\) .*/\1/p' "$LOGDIR/host-epochs.txt" | tail -1)"
    else
        bad "boot-a: không nhận được '# shell: date …' (log $LOGDIR/boot-a.log)"
        kill "$BOOT_PID" 2>/dev/null || true
        wait "$BOOT_PID" 2>/dev/null || true
        exec 9>&-
    fi
else
    bad "boot-a: QEMU không lên tới 'shell>' (log $LOGDIR/boot-a.log)"
fi

# ---------------------------------------------------------------- boot dương 2
echo "# rtc.sh: boot dương 2/2 (cùng ảnh, cùng DTB — epoch phải theo host)"
if boot boot-b ""; then
    send_cmd 'date'
    if wait_re '^# shell: date epoch='; then
        HOST_DATE=$($DATE_CMD +%s)
        HALT_OK=0
        finish_boot && HALT_OK=1
        check_boot_common boot-b positive
        RTC_B="$(sed -n 's/^rtc_epoch=\([0-9]*\) .*/\1/p' "$LOGDIR/host-epochs.txt" | tail -1)"
        DATE_B="$(sed -n 's/^rtc_epoch=[0-9]* date_epoch=\([0-9]*\) .*/\1/p' "$LOGDIR/host-epochs.txt" | tail -1)"
    else
        bad "boot-b: không nhận được '# shell: date …' (log $LOGDIR/boot-b.log)"
        kill "$BOOT_PID" 2>/dev/null || true
        wait "$BOOT_PID" 2>/dev/null || true
        exec 9>&-
    fi
else
    bad "boot-b: QEMU không lên tới 'shell>' (log $LOGDIR/boot-b.log)"
fi

# (d) hai boot liên tiếp: epoch **tăng**, không phải hằng số đóng băng.
if [ -n "${RTC_A:-}" ] && [ -n "${RTC_B:-}" ] && [ -n "${DATE_A:-}" ] && [ -n "${DATE_B:-}" ]; then
    if [ "$RTC_B" -ge "$RTC_A" ] && [ "$DATE_B" -ge "$DATE_A" ]; then
        good "hai boot: epoch tăng theo thời gian thật (rtc $RTC_A→$RTC_B, date $DATE_A→$DATE_B)"
    else
        bad "hai boot: epoch KHÔNG tăng (rtc $RTC_A→$RTC_B, date $DATE_A→$DATE_B — nghi hằng số)"
    fi
else
    bad "hai boot: thiếu epoch để so (không kết luận xanh)"
fi

# ---------------------------------------------------------------- boot âm: DTB bị xoá node RTC
echo "# rtc.sh: boot âm (DTB đã xoá node rtc@101000) — fail-closed err=18, không PANIC"
BASE_DTB="$TMP/base.dtb"
"$QEMU" -machine "virt,aia=none,aclint=on,dumpdtb=$BASE_DTB" -smp "$SMP" -m 128M -nographic \
    >/dev/null 2>&1 || die "qemu dumpdtb FAIL"
"$DTC" -I dtb -O dts -o "$TMP/base.dts" "$BASE_DTB" 2>/dev/null || die "dtc đọc DTB FAIL"
"$PY" - "$TMP/base.dts" "$TMP/nor-rtc.dts" <<'PY' || die "xoá node RTC FAIL"
import re
import sys

src, dst = sys.argv[1], sys.argv[2]
lines = open(src, encoding="utf-8").read().splitlines(True)
out = []
skipping = False
depth = 0
removed = 0
for line in lines:
    if not skipping and re.match(r"^\s*rtc@[0-9a-fA-F]+\s*\{", line):
        skipping = True
        depth = line.count("{") - line.count("}")
        removed += 1
        continue
    if skipping:
        depth += line.count("{") - line.count("}")
        if depth <= 0:
            skipping = False
        continue
    out.append(line)
if removed == 0:
    sys.exit("khong thay node rtc@… trong DTS")
open(dst, "w", encoding="utf-8").writelines(out)
PY
"$DTC" -I dts -O dtb -o "$TMP/nor-rtc.dtb" "$TMP/nor-rtc.dts" 2>/dev/null || die "dtc dựng DTB thiếu RTC FAIL"
if "$DTC" -I dtb -O dts "$TMP/nor-rtc.dtb" 2>/dev/null | LC_ALL=C grep -q 'goldfish-rtc'; then
    die "DTB ca âm vẫn còn 'goldfish-rtc' — ca âm không có răng"
fi
cp "$TMP/nor-rtc.dtb" "$LOGDIR/nor-rtc.dtb"
cp "$TMP/nor-rtc.dts" "$LOGDIR/nor-rtc.dts"

HALT_OK=0
if boot rtc-negative "$LOGDIR/nor-rtc.dtb"; then
    send_cmd 'date'
    if wait_re '^# shell: date err=18 name=NotSupported$'; then
        HOST_DATE=$($DATE_CMD +%s)
        finish_boot && HALT_OK=1
        check_boot_common rtc-negative negative
    else
        bad "rtc-negative: không nhận được '# shell: date err=18 name=NotSupported' (log $LOGDIR/rtc-negative.log)"
        kill "$BOOT_PID" 2>/dev/null || true
        wait "$BOOT_PID" 2>/dev/null || true
        exec 9>&-
    fi
else
    bad "rtc-negative: QEMU không lên tới 'shell>' với DTB thiếu node RTC (log $LOGDIR/rtc-negative.log)"
fi

echo
if [ "$FAILS" -eq 0 ]; then
    echo "# rtc.sh: PASS checks=$CHECKS fails=0 logdir=$LOGDIR"
    exit 0
fi
echo "# rtc.sh: FAIL checks=$CHECKS fails=$FAILS logdir=$LOGDIR"
exit 1
