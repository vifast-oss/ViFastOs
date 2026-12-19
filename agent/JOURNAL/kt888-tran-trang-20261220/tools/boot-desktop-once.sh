#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# KT-888 — boot MỘT lần ảnh product-desktop (cùng dòng lệnh `test/boot/desktop.sh` ca dương)
# để chụp serial log; chỉ giết đúng PID QEMU do script này tạo.
# Dùng: boot-desktop-once.sh <image> <log> <seconds> [all|nodev]
set -u
IMAGE="$1"; LOG="$2"; SECS="$3"; MODE="${4:-all}"
QEMU="$(command -v qemu-system-riscv64 || true)"
SBI="${OPENSBI:-/opt/homebrew/share/qemu/opensbi-riscv64-generic-fw_dynamic.bin}"
FSUTIL="${KT888_FSUTIL:-/Users/mps/dvchd/wt-kt888/target-task/kt888/release/vifast-fsutil}"
[ -x "$QEMU" ] && [ -f "$SBI" ] && [ -x "$FSUTIL" ] || { echo "missing tool" >&2; exit 2; }
DISK="${LOG}.disk.img"
rm -f "$DISK" "$LOG"
dd if=/dev/zero of="$DISK" bs=1024 count=4096 >/dev/null 2>&1 || exit 2
"$FSUTIL" mkfs "$DISK" >/dev/null || exit 2
printf 'ViFast desktop\n' > "${LOG}.hello.txt"
printf 'notes' > "${LOG}.notes.txt"
"$FSUTIL" put-file "$DISK" /hello.txt "${LOG}.hello.txt" >/dev/null || exit 2
"$FSUTIL" put-file "$DISK" /notes.txt "${LOG}.notes.txt" >/dev/null || exit 2
DEV=()
if [ "$MODE" = all ]; then
  DEV=(-device virtio-gpu-pci -device virtio-rng-pci -device virtio-keyboard-pci)
fi
"$QEMU" -machine virt,aia=none,aclint=on -bios "$SBI" -kernel "$IMAGE" -nographic \
  -cpu rv64 -m 128M -smp 1 -no-reboot \
  -drive "file=$DISK,if=none,id=d0,format=raw" -device virtio-blk-pci,drive=d0 \
  -netdev user,id=n0 -device virtio-net-pci,netdev=n0 "${DEV[@]}" -display none \
  >>"$LOG" 2>&1 &
PID=$!
sleep "$SECS"
kill "$PID" 2>/dev/null
wait "$PID" 2>/dev/null
echo "booted image=$IMAGE mode=$MODE secs=$SECS log=$LOG"
