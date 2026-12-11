#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **KT-408f (G1)** — nối phần **validator 0-QEMU** của 4 runner sản phẩm vào cổng.
# **KT-697** — nối thêm máy kiểm ảnh G6 (`tools/check-product-image.py --selftest`).
#
# Vì sao có tệp này
# -----------------
# `product-{riscv64,aarch64,x86_64}.sh` và `pmemsave-ring.sh` nay có `--red-selftest` (fixture log
# tốt/hỏng, **không** QEMU/không build). `check-selftest-wiring.py` đòi mọi script tự kiểm phải có
# **lời gọi thật** kèm cờ trong `bin/**` hoặc `test/rules/**`; task `KT-408f` **không** được
# chạm `bin/**` (Lead nối các **lượt QEMU** — bước 88 T2 và `nightly`), nên phần fixture được
# nối ở đây và `run.sh` gọi tệp này. Hệ quả: `v2 check`/T1/T2 chạy thật các ca fixture (rẻ: thuần
# bash, không QEMU) thay vì chỉ khai báo.
#
# Dùng: bash test/rules/validator-fixtures.sh   (exit 0 = mọi validator 0-QEMU đạt)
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

# `KT-697` — máy kiểm **ảnh sản phẩm** G6 (`tools/check-product-image.py`, D2-348) tự kiểm trên
# ảnh giả trong thư mục tạm (0 QEMU/0 build). Gọi **trực tiếp**, không qua `check()`: tệp Python
# in `SELFTEST OK cases=…` chứ không theo khuôn `ca đúng như phải` của runner bash. Dòng dưới đây
# là **lời gọi thật kèm cờ** mà `check-selftest-wiring.py` (KT-134) đòi cho tệp đó.
total=$((total + 1))
PY_G6="$(command -v python3.12 || command -v python3 || true)"
if [ -z "$PY_G6" ]; then
    printf '# validator-fixtures: check-product-image ĐỎ (không có python3)\n' >&2
    fail=$((fail + 1))
elif out_g6="$("$PY_G6" "$V2_ROOT/tools/check-product-image.py" --selftest 2>&1)"; then
    printf '# validator-fixtures: check-product-image OK — %s\n' \
        "$(printf '%s\n' "$out_g6" | grep -E '^SELFTEST OK ' | tail -1)"
else
    printf '# validator-fixtures: check-product-image ĐỎ\n' >&2
    printf '%s\n' "$out_g6" | sed 's/^/#   /' >&2
    fail=$((fail + 1))
fi

if [ "$fail" -ne 0 ]; then
    echo "# validator-fixtures: $fail/$total validator ĐỎ" >&2
    exit 1
fi
echo "# validator-fixtures: $total/$total validator 0-QEMU đạt"
exit 0
