#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **KT-408f (G1)** — nối phần **validator 0-QEMU** của 4 runner sản phẩm vào cổng.
#
# Vì sao có tệp này
# -----------------
# `product-{riscv64,aarch64,x86_64}.sh` và `pmemsave-ring.sh` nay có `--red-selftest` (fixture log
# tốt/hỏng, **không** QEMU/không build). `check-selftest-wiring.py` đòi mọi script tự kiểm phải có
# **lời gọi thật** kèm cờ trong `v2/bin/**` hoặc `v2/test/rules/**`; task `KT-408f` **không** được
# chạm `v2/bin/**` (Lead nối các **lượt QEMU** — bước 88 T2 và `nightly`), nên phần fixture được
# nối ở đây và `run.sh` gọi tệp này. Hệ quả: `v2 check`/T1/T2 chạy thật các ca fixture (rẻ: thuần
# bash, không QEMU) thay vì chỉ khai báo.
#
# Dùng: bash v2/test/rules/validator-fixtures.sh   (exit 0 = cả 4 validator đạt)
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=../../bin/lib/os-root.sh
. "$HERE/../../bin/lib/os-root.sh"
os_root_init "$HERE"
V2_ROOT="$OS_SRC"
fail=0
total=0

# Mỗi lời gọi phải nằm trên **một dòng** cùng tên tệp + cờ `--red-selftest`:
# `check-selftest-wiring.py` (KT-134) đọc **văn bản** dòng cổng, nên đặt tên tệp trong biến sẽ
# bị coi là mồ côi (đã gặp đúng lỗi này khi viết tệp).
check() { # <tên> <lệnh…> (lệnh cuối phải là `--red-selftest` của runner)
    local ten="$1" out rc
    shift
    total=$((total + 1))
    if out="$("$@" 2>&1)"; then
        # Dòng tổng kết của runner: `# <script> --red-selftest: N/N ca đúng như phải`.
        printf '# validator-fixtures: %s OK — %s\n' "$ten" \
            "$(printf '%s\n' "$out" | grep -E 'ca đúng như phải$' | tail -1 | sed 's/^# //')"
    else
        rc=$?
        printf '# validator-fixtures: %s ĐỎ (rc=%s)\n' "$ten" "$rc" >&2
        printf '%s\n' "$out" | sed 's/^/#   /' >&2
        fail=$((fail + 1))
    fi
}

check 'product-riscv64' bash "$V2_ROOT/test/boot/product-riscv64.sh" --red-selftest
check 'product-aarch64' bash "$V2_ROOT/test/boot/product-aarch64.sh" --red-selftest
check 'product-x86_64' bash "$V2_ROOT/test/boot/product-x86_64.sh" --red-selftest
check 'pmemsave-ring' bash "$V2_ROOT/test/boot/pmemsave-ring.sh" --red-selftest

if [ "$fail" -ne 0 ]; then
    echo "# validator-fixtures: $fail/$total validator ĐỎ" >&2
    exit 1
fi
echo "# validator-fixtures: $total/$total validator 0-QEMU đạt"
exit 0
