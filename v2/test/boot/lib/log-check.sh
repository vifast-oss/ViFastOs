#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **KT-408f (G1)** — bộ kiểm log **thuần** dùng chung cho validator của 4 runner sản phẩm
# (`product-{riscv64,aarch64,x86_64}.sh`, `pmemsave-ring.sh`).
#
# # Vì sao có tệp này
#
# Audit test 2026-11-28 (G1) chỉ ra: validator của bốn runner sản phẩm chỉ kiểm log **thật**, nên
# khi ai sửa một mẫu evidence thì **không** có ca âm nào bắt — script vẫn in `ok` dù không còn kiểm
# gì. `hardening-max.sh` đã giải quyết đúng cách: **tách** phép kiểm thành hàm thuần, rồi cho
# `--selftest` chạy nó trên **fixture log tốt/hỏng** (0 QEMU, 0 build).
#
# Tệp này là phần dùng chung của cách đó: mỗi phép kiểm ghi kết quả vào **một** bộ đếm, và runner
# chọn **nơi nhận** kết quả:
#
# * đường chạy thật: `PV_ON_OK=good PV_ON_BAD=bad` ⇒ giữ nguyên dòng `ok N - …` như trước;
# * fixture (`--red-selftest`): để trống ⇒ im lặng, chỉ tích `PV_FAILS`/`PV_REASON` để ca âm in
#   **đúng lý do** ĐỎ.
#
# Không phụ thuộc GNU coreutils; chạy được trên bash 3.2 của macOS.

# Nơi nhận kết quả: tên hàm của runner (rỗng = im lặng, chế độ fixture).
PV_ON_OK=""
PV_ON_BAD=""

PV_CHECKS=0
PV_FAILS=0
# Lý do ĐỎ **đầu tiên** — ca âm của `--red-selftest` khẳng định đúng chuỗi này, không chỉ `rc != 0`.
PV_REASON=""

pv_reset() {
    PV_CHECKS=0
    PV_FAILS=0
    PV_REASON=""
}

pv_pass() { # <mô tả>
    PV_CHECKS=$((PV_CHECKS + 1))
    [ -z "$PV_ON_OK" ] || "$PV_ON_OK" "$1"
}

pv_fail() { # <mô tả kèm lý do>
    PV_CHECKS=$((PV_CHECKS + 1))
    PV_FAILS=$((PV_FAILS + 1))
    if [ -z "$PV_REASON" ]; then PV_REASON="$1"; fi
    [ -z "$PV_ON_BAD" ] || "$PV_ON_BAD" "$1"
}

# `<log> <mô tả> <regex ERE>` — phải **có** ít nhất một dòng khớp.
pv_need() {
    if LC_ALL=C grep -aEq -- "$3" "$1" 2>/dev/null; then
        pv_pass "$2"
    else
        pv_fail "$2 (thiếu /$3/)"
    fi
}

# `<log> <mô tả> <chuỗi cố định>` — như `pv_need` nhưng khớp nguyên văn (dấu `.` không phải regex).
pv_need_fixed() {
    if LC_ALL=C grep -aqF -- "$3" "$1" 2>/dev/null; then
        pv_pass "$2"
    else
        pv_fail "$2 (thiếu '$3')"
    fi
}

# `<log> <mô tả> <regex ERE>` — phải **không** có dòng nào khớp (bất biến âm).
pv_absent() {
    if LC_ALL=C grep -aEq -- "$3" "$1" 2>/dev/null; then
        pv_fail "$2 (có /$3/ — phải KHÔNG có)"
    else
        pv_pass "$2"
    fi
}

# `<log> <mô tả> <regex ERE> <n>` — số dòng khớp **đúng bằng** `n`.
pv_count_eq() {
    local n
    n="$(LC_ALL=C grep -acE -- "$3" "$1" 2>/dev/null || true)"
    n="${n:-0}"
    if [ "$n" -eq "$4" ]; then
        pv_pass "$2"
    else
        pv_fail "$2 (đếm $n, cần $4)"
    fi
}

# `<mô tả> <0 = đạt>` — phép kiểm đã tính sẵn điều kiện.
pv_item() {
    if [ "$2" -eq 0 ]; then
        pv_pass "$1"
    else
        pv_fail "$1"
    fi
}

# Trả 0 ⇔ chưa có phép kiểm nào đỏ.
pv_result() {
    [ "$PV_FAILS" -eq 0 ]
}

# Bọc `product_scenario_check`/`product_uart_irq_check` (lib khác của runner) — hai hàm đó in lý
# do ra stdout và trả 0/1, nên phần dùng chung chỉ cần chuyển sang bộ đếm của tệp này.
pv_external() { # <mô tả> <hàm> <log>
    local out
    out="$("$2" "$3")" || {
        pv_fail "$1: $(printf '%s' "$out" | tr '\n' ' ')"
        return 0
    }
    pv_pass "$1"
}
