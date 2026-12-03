#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **`KT-424c`** — chạy `u1b-demo.elf` trên **ảnh sản phẩm riscv64** thật (QEMU) mà **không** sửa
# `v2/test/**`/`v2/kernel/**`:
#
#   1. dùng **ảnh đã build** `vifast-kbin-riscv64` (`--features product-all`) — Lead/agent build
#      bằng `cargo build -p vifast-kbin-riscv64 --release --features product-all`;
#   2. dựng `u1b-demo.elf` bằng `scripts/build-demo.sh` (cargo + linker script `init.ld` của kernel,
#      **đọc-only**);
#   3. `vifast-fsutil mkfs` + `put-file /u1b-demo.elf` vào đĩa tạm (cùng crate `vifast-fs` mà
#      `fssrv` U-mode dùng);
#   4. boot QEMU rv64 (cùng dòng lệnh `product-riscv64.sh`), chờ `shell>`, gõ `run /u1b-demo.elf`,
#      chờ `# u1b: done`; lưu log + in các dòng `# u1b:`.
#
# Đây **không** phải bước cổng (T1/T2 do Lead chạy); là bằng chứng PoC của `KT-424c`.
#
# Dùng:
#   bash v2/user/u1b-std/scripts/run-demo-qemu.sh [--keep]
#   KERNEL_IMAGE=/đường/ảnh bash …/run-demo-qemu.sh
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
CRATE="$(cd "$HERE/.." && pwd)"
V2="$(cd "$CRATE/../.." && pwd)"
REPO="$(cd "$V2/.." && pwd)"
TARGET="riscv64gc-unknown-none-elf"
TARGET_DIR="${CARGO_TARGET_DIR:-/Users/mps/dvchd/ViFastOs/target-task/slot-3}"
IMAGE="${KERNEL_IMAGE:-$TARGET_DIR/$TARGET/release/vifast-kbin-riscv64}"
ELF="$TARGET_DIR/$TARGET/release/u1b-demo"
LOGDIR="${U1B_LOGDIR:-/tmp/u1b-qemu}"
SMP=1
READY_DS=300
TIMEOUT_DS=400
KEEP=0
[ "${1:-}" = "--keep" ] && KEEP=1

export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"
die() { echo "u1b-qemu: $*" >&2; exit 2; }
mkdir -p "$LOGDIR" || die "không tạo được $LOGDIR"

[ -f "$IMAGE" ] || die "không thấy ảnh kernel $IMAGE (build: cargo build -p vifast-kbin-riscv64 --release --features product-all)"
[ -f "$ELF" ] || die "không thấy $ELF (chạy scripts/build-demo.sh trước)"

QEMU="$(command -v qemu-system-riscv64 || true)"
[ -n "$QEMU" ] || die "không có qemu-system-riscv64"
SBI="${OPENSBI:-}"
if [ -z "$SBI" ]; then
    for candidate in /opt/homebrew/share/qemu/opensbi-riscv64-generic-fw_dynamic.bin \
        /usr/share/qemu/opensbi-riscv64-generic-fw_dynamic.bin; do
        [ -f "$candidate" ] && SBI="$candidate" && break
    done
fi
[ -f "${SBI:-/nonexistent}" ] || die "không thấy OpenSBI fw_dynamic (đặt OPENSBI=...)"

# (1) fsutil của chính repo (cùng crate `vifast-fs` với fssrv) — build một lần trong /tmp.
FSUTIL="${VIFAST_FSUTIL:-}"
if [ -z "$FSUTIL" ]; then
    FSUTIL=/tmp/u1b-fsutil/vifast-fsutil
    if [ ! -x "$FSUTIL" ]; then
        mkdir -p /tmp/u1b-fsutil
        ( cd "$V2" && CARGO_TARGET_DIR=/tmp/u1b-fsutil-target \
            cargo build --release -p vifast-fsutil ) >"$LOGDIR/fsutil-build.log" 2>&1 ||
            die "build vifast-fsutil FAIL (xem $LOGDIR/fsutil-build.log)"
        cp /tmp/u1b-fsutil-target/release/vifast-fsutil "$FSUTIL" || die "copy fsutil FAIL"
    fi
fi
[ -x "$FSUTIL" ] || die "không có fsutil ($FSUTIL)"

# (2) đĩa tạm + seed ELF.
DISK="$LOGDIR/disk.img"
rm -f "$DISK"
dd if=/dev/zero of="$DISK" bs=1024 count=4096 >/dev/null 2>&1 || die "không tạo được đĩa"
"$FSUTIL" mkfs "$DISK" >/dev/null || die "mkfs FAIL"
"$FSUTIL" put-file "$DISK" "/u1b-demo.elf" "$ELF" || die "put-file FAIL"
"$FSUTIL" get "$DISK" "/u1b-demo.elf" >"$LOGDIR/seed.out" || die "get FAIL"
cmp -s "$LOGDIR/seed.out" "$ELF" || die "seed không khớp từng byte"
echo "# u1b-qemu: seed ok elf=$ELF bytes=$(wc -c <"$ELF" | tr -d ' ')"

# (3) boot + gõ lệnh qua FIFO (không `sleep` mù: chờ evidence).
LOG="$LOGDIR/boot.log"
FIFO="$LOGDIR/fifo.$$"
rm -f "$FIFO"
mkfifo "$FIFO" || die "mkfifo FAIL"
: >"$LOG"
# Cùng dòng lệnh `product-riscv64.sh`: **có** netdev thì `ram_untyped` 8 MiB mới đủ cho đĩa FS
# U-mode (`# product fs: no device (khong du Untyped 8 MiB khi anh khong NIC)` khi thiếu) — đây là
# hợp đồng của ảnh sản phẩm, không phải lựa chọn của PoC.
ARGS=(-machine virt,aia=none,aclint=on -bios "$SBI" -kernel "$IMAGE" -nographic
    -cpu rv64 -m 128M -smp "$SMP" -no-reboot
    -drive "file=$DISK,if=none,id=d0,format=raw" -device "virtio-blk-pci,drive=d0")
if [ "${U1B_NET:-1}" = "1" ]; then
    ARGS+=(-netdev user,id=n0 -device virtio-net-pci,netdev=n0)
fi
( exec "$QEMU" "${ARGS[@]}" <"$FIFO" >"$LOG" 2>&1 ) &
PID=$!
exec 9<>"$FIFO"

has() { LC_ALL=C grep -a -q -E "$2" "$1" 2>/dev/null; }
waited=0
while [ "$waited" -lt "$READY_DS" ] && ! has "$LOG" '^shell>$'; do
    kill -0 "$PID" 2>/dev/null || break
    sleep 0.1
    waited=$((waited + 1))
done
rc=0
if ! has "$LOG" '^shell>$'; then
    echo "# u1b-qemu: KHÔNG thấy shell> (log $LOG)" >&2
    rc=1
else
    printf 'run /u1b-demo.elf\n' >&9
    waited=0
    while [ "$waited" -lt "$TIMEOUT_DS" ] && ! has "$LOG" '^# u1b: done$'; do
        kill -0 "$PID" 2>/dev/null || break
        sleep 0.1
        waited=$((waited + 1))
    done
    has "$LOG" '^# u1b: done$' || rc=1
fi
exec 9>&-
kill "$PID" 2>/dev/null || true
wait "$PID" 2>/dev/null || true
rm -f "$FIFO"
[ "$KEEP" = 1 ] || rm -f "$DISK"

echo "--- các dòng # u1b: trong $LOG"
LC_ALL=C grep -aE '^# u1b:' "$LOG" || true
echo "---"
if [ "$rc" -eq 0 ]; then
    echo "# u1b-qemu: PASS log=$LOG"
else
    echo "# u1b-qemu: FAIL log=$LOG (đuôi log dưới đây)" >&2
    tail -20 "$LOG" >&2 || true
fi
exit "$rc"
