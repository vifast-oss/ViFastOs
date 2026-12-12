#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **KT-703 (C5)** — double-indirect trên **ảnh sản phẩm thật**: seed một đĩa 4 MiB chứa tệp
# **300 KiB** (`/big.bin`, vượt ngưỡng `(10 + 512) * 512 B` ⇒ buộc bảng single *và* double), boot
# ảnh `product-all` (`fs_qemu` U-mode + shell), rồi đo **ba** thứ bằng chính khách:
#
#   stat /big.bin  ⇒ `# shell: stat path=/big.bin kind=1 size=307200 ino=…`
#   cat  /big.bin  ⇒ 300 KiB qua UART + `# shell: cat ok bytes=307200 first=KT703C5:`
#   fsck           ⇒ `# shell: fsck ok`
#
# và **kiểm độc lập phía host** sau boot (không tin khách): `vifast-fsutil stat` + `get` so **từng
# byte** với payload + `fsck` trên **chính ảnh đĩa** vừa boot (`tools/kt703-double-indirect.sh
# --verify`).
#
# # Vì sao cần runner riêng (không đụng `test/boot/persist-umode.sh`)
#
# Shell sản phẩm không tự tạo được tệp 300 KiB (`MAX_LINE = 64`, `write` luôn ghi từ offset 0 —
# recon K6 §3.1). Đường tối thiểu: **host** `mkfs` + `put-file` 300 KiB, rồi boot **cùng ảnh
# đĩa**. Runner `persist-umode.sh` đo bền bảy pha (C8) và **không** được sửa cho C5; runner này
# giữ đường C5 tách riêng, không thêm bước vào T2 khi chưa được duyệt.
#
# # Phần **không** chứng minh được ở đây (ghi trung thực)
#
# `cat`/`stat` chứng minh FS U-mode **mount + đọc** tệp double-indirect, nhưng **không** đọc được
# inode thô (shell không có lệnh đó, và thêm lệnh là sửa `user/`). `V4_DOUBLE_INDIRECT_INDEX != 0`
# + bảng L2 ≠ 0 + giải phóng khi truncate do **host test Rust** chứng minh:
# `lib/vifast-fs/tests/kt703_double_indirect.rs`.
#
# Dùng:
#   bash test/boot/c5-double.sh                  # build ảnh (nếu chưa có) + 1 boot QEMU
#   KT703_IMAGE=/tmp/product-all.bin bash test/boot/c5-double.sh   # dùng ảnh đã ghim
#   KT703_LOGDIR=/tmp/kt703-c5 bash test/boot/c5-double.sh
#   KT703_NO_BUILD=1 bash test/boot/c5-double.sh # không tự build (thiếu ảnh ⇒ lỗi có tên)
# Exit: 0 = mọi phép kiểm xanh; 1 = có phép kiểm đỏ; 2 = lỗi môi trường/công cụ.
set -u
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin:$PATH"

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=../../bin/lib/os-root.sh
. "$HERE/../../bin/lib/os-root.sh"
os_root_init "$HERE"
V2_ROOT="$OS_SRC"
REPO_ROOT="$OS_ROOT"
# shellcheck source=/dev/null
. "$HERE/lib/env.sh"

TARGET="riscv64gc-unknown-none-elf"
# **Q-2b** — thư mục target **riêng** (tránh ảnh stale của feature khác trong CARGO_TARGET_DIR dùng chung của T2).
TD="${KT703_TARGET:-$V2_ROOT/target-task/kt703}"
IMG_DIR="$TD/$TARGET/release"
MANIFEST="$V2_ROOT/kernel/Cargo.toml"
FSUTIL="${KT703_FSUTIL:-$TD/release/vifast-fsutil}"
IMAGE_ARG="${KT703_IMAGE:-}"
FEATURES="product-all"
LOGDIR="${KT703_LOGDIR:-$REPO_ROOT/agent/JOURNAL/kt703-c5}"
TOOL="$REPO_ROOT/tools/kt703-double-indirect.sh"
# Payload/đĩa nằm **ngoài** repo (nhị phân, không commit); chỉ log văn bản vào `$LOGDIR`.
WORK="$(mktemp -d "${TMPDIR:-/tmp}/kt703-run.XXXXXX")" || {
    echo "c5-double.sh: không tạo được thư mục tạm" >&2
    exit 2
}
PAYLOAD="$WORK/big.bin"
DISK="$WORK/big.img"
BUILD_LOG="$LOGDIR/build.log"
TAP_LOG="$LOGDIR/c5-double.tap"
QEMU_LOG="$LOGDIR/c5-double.log"
VERIFY_LOG="$LOGDIR/post-boot-verify.log"
NO_BUILD="${KT703_NO_BUILD:-0}"

# 20 s tới `shell>`; `cat` 300 KiB qua 24 B/lần (~12.800 lượt IPC) + UART nên hạn riêng **300 s**.
READY_DS=200
WAIT_CMD_DS=1200
WAIT_CAT_DS=6000
TIMEOUT_DS=1200
SMP=1
CHECKS=0
FAILS=0
QEMU_PID=""
FIFO=""

die() {
    echo "c5-double.sh: $*" >&2
    [ -z "$FIFO" ] || rm -f "$FIFO"
    exit 2
}
good() {
    CHECKS=$((CHECKS + 1))
    echo "ok $CHECKS - $1"
    printf 'ok %d - %s\n' "$CHECKS" "$1" >>"$TAP_LOG"
}
bad() {
    CHECKS=$((CHECKS + 1))
    FAILS=$((FAILS + 1))
    echo "not ok $CHECKS - $1"
    printf 'not ok %d - %s\n' "$CHECKS" "$1" >>"$TAP_LOG"
}
has() { LC_ALL=C grep -a -q -E "$2" "$1" 2>/dev/null; }
file_size() {
    if stat -f %z "$1" >/dev/null 2>&1; then stat -f %z "$1"; else stat -c %s "$1"; fi
}
sha_of() {
    if command -v shasum >/dev/null 2>&1; then
        shasum -a 256 "$1" | cut -d' ' -f1
    elif command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1" | cut -d' ' -f1
    else
        python3 -c 'import hashlib,sys;print(hashlib.sha256(open(sys.argv[1],"rb").read()).hexdigest())' "$1"
    fi
}

usage() {
    awk 'NR == 1 { next } /^#/ { sub(/^# ?/, ""); print; next } { exit }' "${BASH_SOURCE[0]}"
}
case "${1:-}" in
    --help | -h)
        usage
        exit 0
        ;;
    "") ;;
    *) die "tham số lạ: $1 (xem --help)" ;;
esac

mkdir -p "$LOGDIR" || die "không tạo được $LOGDIR"
: >"$TAP_LOG"
rm -f "$QEMU_LOG" "$VERIFY_LOG"

# --- 1) ảnh sản phẩm: pin sha + dòng `# build:` (P20/D2-122) -----------------------------------
IMAGE="$IMAGE_ARG"
if [ -z "$IMAGE" ]; then
    IMAGE="$IMG_DIR/vifast-kbin-riscv64"
    if [ ! -x "$IMAGE" ]; then
        [ "$NO_BUILD" = 1 ] && die "không thấy ảnh $IMAGE (KT703_NO_BUILD=1 ⇒ không tự build)"
        echo "# build ảnh sản phẩm ($TARGET, release, features=$FEATURES)" >&2
        ( cd "$V2_ROOT" && CARGO_TARGET_DIR="$TD" cargo build --manifest-path "$MANIFEST" \
            -p vifast-kbin-riscv64 --bin vifast-kbin-riscv64 --target "$TARGET" --release \
            --features "$FEATURES" ) >"$BUILD_LOG" 2>&1 ||
            die "build ảnh sản phẩm FAIL (xem $BUILD_LOG)"
    fi
fi
[ -x "$IMAGE" ] || die "không thấy ảnh $IMAGE"
if [ ! -x "$FSUTIL" ]; then
    [ "$NO_BUILD" = 1 ] && die "không thấy vifast-fsutil tại $FSUTIL (KT703_NO_BUILD=1)"
    ( cd "$V2_ROOT" && CARGO_TARGET_DIR="$TD" cargo build --release -p vifast-fsutil ) \
        >"$LOGDIR/fsutil-build.log" 2>&1 || die "build vifast-fsutil FAIL"
fi
[ -x "$FSUTIL" ] || die "không thấy vifast-fsutil tại $FSUTIL"

IMAGE_SHA="$(sha_of "$IMAGE")"
BUILD_LINE="$(LC_ALL=C grep -a -m1 '^# build:' "$IMAGE" 2>/dev/null || echo '# build: (không tìm thấy dòng # build:)')"
{
    echo "# kt703-c5 image=$IMAGE"
    echo "# kt703-c5 image_sha256=$IMAGE_SHA"
    echo "$BUILD_LINE"
} >>"$QEMU_LOG"
good "ảnh: $IMAGE_SHA (features=$FEATURES)"
has "$IMAGE" '^# build:' || echo "# cảnh báo: ảnh không có dòng '# build:' — ghi P20, không chặn phép đo" >&2

# --- 2) đĩa 4 MiB + /big.bin 300 KiB, seed bằng chính vifast-fsutil ---------------------------
bash "$TOOL" --make "$DISK" --fsutil "$FSUTIL" --payload "$PAYLOAD" >>"$QEMU_LOG" 2>&1 ||
    die "seed đĩa FAIL (xem $QEMU_LOG)"
SEED_SIZE="$(file_size "$DISK")"
BIG_SIZE="$("$FSUTIL" stat "$DISK" /big.bin 2>/dev/null | sed -n 's/.* size=\([0-9][0-9]*\) .*/\1/p')"
[ -f "$PAYLOAD" ] || die "payload biến mất sau bước seed (xem $QEMU_LOG)"
BIG_SHA="$(sha_of "$PAYLOAD")"
[ -n "$BIG_SHA" ] || die "không tính được sha256 payload sau seed (xem $QEMU_LOG)"
if [ "$SEED_SIZE" = "4194304" ] && [ "$BIG_SIZE" = "307200" ]; then
    good "đĩa seed: 4 MiB, /big.bin size=$BIG_SIZE sha256=$BIG_SHA"
else
    bad "đĩa seed SAI: disk=$SEED_SIZE /big.bin=${BIG_SIZE:-none} (muốn 4194304 / 307200)"
fi

# --- 3) boot QEMU trên **cùng** ảnh đĩa --------------------------------------------------------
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

cleanup() {
    [ -z "$FIFO" ] || exec 9>&-
    if [ -n "$QEMU_PID" ]; then
        kill "$QEMU_PID" 2>/dev/null || true
        wait "$QEMU_PID" 2>/dev/null || true
    fi
    [ -z "$FIFO" ] || rm -f "$FIFO"
    rm -rf "$WORK"
}
trap cleanup EXIT

FIFO="$WORK/fifo"
mkfifo "$FIFO" || die "không tạo được FIFO"
ARGS=(-machine virt,aia=none,aclint=on -bios "$SBI" -kernel "$IMAGE" -nographic
    -cpu rv64 -m 128M -smp "$SMP" -no-reboot
    -drive "file=$DISK,if=none,id=d0,format=raw" -device "virtio-blk-pci,drive=d0"
    -netdev user,id=n0 -device virtio-net-pci,netdev=n0)
(exec "$QEMU" "${ARGS[@]}" <"$FIFO" >>"$QEMU_LOG" 2>&1) &
QEMU_PID=$!
exec 9<>"$FIFO"

waited=0
while [ "$waited" -lt "$READY_DS" ] && ! has "$QEMU_LOG" '^shell>$'; do
    kill -0 "$QEMU_PID" 2>/dev/null || break
    sleep 0.1
    waited=$((waited + 1))
done
if has "$QEMU_LOG" '^shell>$'; then
    good "boot: shell U-mode lên trên đĩa seed (QEMU pid=$QEMU_PID)"
else
    bad "boot: KHÔNG thấy 'shell>' trong $((READY_DS / 10)) s"
    die "boot thất bại (xem $QEMU_LOG)"
fi

# gửi lệnh, chờ **evidence của khách** (không sleep mù)
send_wait() { # <lệnh> <regex> <số-lượt>
    local cmd="$1" re="$2" limit="$3" n=0
    printf '%s\n' "$cmd" >&9
    while [ "$n" -lt "$limit" ]; do
        has "$QEMU_LOG" "$re" && return 0
        kill -0 "$QEMU_PID" 2>/dev/null || return 1
        sleep 0.05
        n=$((n + 1))
    done
    return 1
}

STAT_RE='^# shell: stat path=/big\.bin kind=1 size=307200 ino=[0-9]+$'
CAT_RE='^# shell: cat ok bytes=307200 first=KT703C5:$'
FSCK_RE='^# shell: fsck ok$'

if send_wait 'stat /big.bin' "$STAT_RE" "$WAIT_CMD_DS"; then
    good "khách: stat /big.bin ⇒ kind=1 size=307200 (FS U-mode mount tệp double-indirect)"
else
    bad "khách: stat /big.bin KHÔNG khớp '$STAT_RE'"
fi
if send_wait 'cat /big.bin' "$CAT_RE" "$WAIT_CAT_DS"; then
    good "khách: cat /big.bin ⇒ 300 KiB qua UART, first=KT703C5: (bytes=307200)"
else
    bad "khách: cat /big.bin KHÔNG khớp '$CAT_RE'"
fi
if send_wait 'fsck' "$FSCK_RE" "$WAIT_CMD_DS"; then
    good "khách: fsck sạch trên đĩa có tệp double-indirect"
else
    bad "khách: fsck KHÔNG in 'ok'"
fi
# Không PANIC, không lỗi FS, shell vẫn sống sau khi đọc 300 KiB.
if has "$QEMU_LOG" 'PANIC|panic|# shell: fs loi|# shell: fs khong san sang'; then
    bad "khách: có PANIC/lỗi FS trong log"
else
    good "khách: không PANIC, không lỗi FS sau khi đọc 300 KiB"
fi
printf 'exit\n' >&9
waited=0
while [ "$waited" -lt "$TIMEOUT_DS" ]; do
    kill -0 "$QEMU_PID" 2>/dev/null || break
    sleep 0.1
    waited=$((waited + 1))
done
kill "$QEMU_PID" 2>/dev/null || true
wait "$QEMU_PID" 2>/dev/null
QEMU_RC=$?
exec 9>&-
QEMU_PID=""

# --- 4) kiểm **độc lập phía host** sau boot (cùng ảnh đĩa) -------------------------------------
if bash "$TOOL" --verify "$DISK" --fsutil "$FSUTIL" --payload "$PAYLOAD" >>"$VERIFY_LOG" 2>&1; then
    good "host sau boot: vifast-fsutil stat/get/cmp/fsck trên ảnh đĩa QEMU vừa dùng — xanh"
else
    bad "host sau boot: kiểm độc lập FAIL (xem $VERIFY_LOG)"
fi
DISK_SHA="$(sha_of "$DISK")"
{
    echo "# kt703-c5 disk=$DISK"
    echo "# kt703-c5 disk_sha256=$DISK_SHA"
    echo "# kt703-c5 qemu_rc=$QEMU_RC"
} >>"$QEMU_LOG"
printf '1..8\n' >>"$TAP_LOG"
echo "# kt703-c5: checks=$CHECKS fails=$FAILS logdir=$LOGDIR"
if [ "$FAILS" -eq 0 ]; then
    echo "# kt703-c5: KET_LUAN=ok (C5 phần ảnh sản phẩm: stat/cat/fsck + host verify)"
    exit 0
fi
echo "# kt703-c5: KET_LUAN=do (xem $LOGDIR)" >&2
exit 1
