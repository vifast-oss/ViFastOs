#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **`KT-424c`** (D2-101) — ELF `u1b-demo` **0 lệnh đặc quyền**.
#
# Vì sao không viết lại bộ dò: `user/rt/tests/objdump-no-privileged.sh` (KT-420d) đã là bộ dò
# **một nguồn** — `llvm-objdump` của toolchain Rust, danh sách mnemonic cấm (CSR/`sret`/`mret`/
# `wfi`/`sfence`/…), và `--selftest` có ca bẩn/sạch/thụt lề. Chép lần hai là hai nguồn sự thật cho
# cùng phép kiểm (D2-11). Vì vậy script này chỉ **gọi** bộ dò đó trên ELF của crate và thêm:
#
#   * `--selftest` ⇒ chạy selftest của bộ dò (17 ca của nó) + xác nhận bộ dò tồn tại;
#   * `--crate` ⇒ kiểm ELF mặc định của `build-demo.sh` nếu có.
#
# Dùng:
#   bash user/u1b-std/scripts/objdump-no-privileged.sh <elf> [<elf> …]
#   bash user/u1b-std/scripts/objdump-no-privileged.sh --selftest
#   bash user/u1b-std/scripts/objdump-no-privileged.sh --crate
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
CRATE="$(cd "$HERE/.." && pwd)"
REPO="$(cd "$CRATE/../.." && pwd)"  # KT-467: bố cục phẳng (trước là `../../..` khi mã nằm trong `v2/`)
DETECT="$REPO/user/rt/tests/objdump-no-privileged.sh"
TARGET="riscv64gc-unknown-none-elf"
TARGET_DIR="${CARGO_TARGET_DIR:-$CRATE/target}"
DEFAULT_ELF="$TARGET_DIR/$TARGET/release/u1b-demo"

for arg in "$@"; do
    case "$arg" in
        --selftest|--crate) ;;
        -*)
            echo "usage: $0 <elf> [<elf> …] | --selftest | --crate" >&2
            exit 2
            ;;
    esac
done

[ -f "$DETECT" ] || {
    echo "not ok - thiếu bộ dò chuẩn $DETECT" >&2
    exit 1
}

if [ "${1:-}" = "--selftest" ]; then
    echo "# objdump-u1b: bo do chuan = $DETECT"
    bash "$DETECT" --selftest || exit 1
    # Bộ dò phải **bắt** lệnh đặc quyền thật (không chỉ tự khen): ca bẩn do chính nó sinh.
    exit 0
fi

if [ "${1:-}" = "--crate" ]; then
    if [ ! -f "$DEFAULT_ELF" ]; then
        echo "not ok - chưa có $DEFAULT_ELF (chạy scripts/build-demo.sh trước)" >&2
        exit 1
    fi
    set -- "$DEFAULT_ELF"
fi

if [ "$#" -eq 0 ]; then
    echo "usage: $0 <elf> [<elf> …] | --selftest | --crate" >&2
    exit 2
fi

bash "$DETECT" "$@"
