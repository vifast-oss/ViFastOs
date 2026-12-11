#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# KT-710 — chạy `repro-smp2.sh` dưới tải CPU host (mô phỏng máy đo bận như lượt T2),
# để kiểm giả thuyết: dòng `# tlb:` mất neo khi BSP bị chen giữa các `write_str`.
# Chỉ PID do script này tạo; dọn `yes` bằng trap.
#
# Dùng: bash agent/JOURNAL/kt710-smp-tlb/repro-load.sh [N] [HOGS]
set -u
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
N="${1:-20}"
HOGS="${2:-8}"
OUT="${OUT:-$HERE/runs-load}"
pids=""

cleanup() {
    for p in $pids; do kill "$p" 2>/dev/null || true; done
}
trap cleanup EXIT INT TERM

i=0
while [ "$i" -lt "$HOGS" ]; do
    yes >/dev/null 2>&1 &
    pids="$pids $!"
    i=$((i + 1))
done
sleep 1

echo "# kt710-load: hogs=$HOGS n=$N out=$OUT" >&2
OUT="$OUT" bash "$HERE/repro-smp2.sh" "$N"
