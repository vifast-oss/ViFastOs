#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **`KT-424b`** — build **ELF probe** `vishell.elf` (U-mode, riscv64) **không** cần sửa
# `v2/kernel/**`: gọi `$RUSTC` trực tiếp với đúng bộ cờ mà `vifast-kbuild::compile_user_elf`
# dùng cho 3 `build.rs` của `vifast-kbin-*` (`-C panic=abort`, `relocation-model=static`,
# `link-arg=-T<init.ld>`, `--no-relax`, `strip`, LTO fat), rồi link `vifast-vishell` +
# shim ABI `vifast_user_abi` (đã biên dịch với `--cfg rt_alloc`). **Không** link `vifast-rt`:
# `Tcb.Exec` con chỉ cấp 4 KiB stack + 8 slot mapping — số đo ở đầu `src/bin/vishell.rs`.
#
# Vì sao không `cargo build`: ELF U-mode cần linker script `init.ld` ở VA 0x4000_0000 + cờ
# `--no-relax` + `--cfg rt_alloc` cho **dependency**; cargo (không đổi `v2/**/Cargo.toml`) không
# biểu diễn được các ràng buộc đó. Đây đúng là cách `v2/kernel/vifast-kbuild` dựng ELF.
#
# Dùng:
#   bash v2/user/vishell/scripts/build-probe.sh [--out <thư-mục>]
# Env:
#   CARGO_TARGET_DIR  — gốc artefact (mặc định: <repo>/target)
#   RUSTC             — rustc (mặc định `rustc`, phải là toolchain 1.100.0)
#   VISHELL_INIT_LD   — linker script user (mặc định init.ld của kbin-riscv64)
#
# Exit: 0 = build xong; 2 = thiếu môi trường/tệp; 1 = rustc FAIL.
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
CRATE="$(cd "$HERE/.." && pwd)"
V2="$(cd "$CRATE/../.." && pwd)"
REPO="$(cd "$V2/.." && pwd)"
TARGET="riscv64gc-unknown-none-elf"
RUSTC="${RUSTC:-rustc}"
OUT_DIR="${CARGO_TARGET_DIR:-$REPO/target}/vishell-probe"
INIT_LD="${VISHELL_INIT_LD:-$V2/kernel/vifast-kbin-riscv64/init/init.ld}"

die() {
    echo "build-probe: $*" >&2
    exit 2
}
while [ "$#" -gt 0 ]; do
    case "$1" in
    --out)
        [ "$#" -ge 2 ] || die "--out cần tham số"
        OUT_DIR="$2"
        shift 2
        ;;
    --help | -h)
        sed -n '2,20p' "$0"
        exit 0
        ;;
    *) die "tham số lạ: $1" ;;
    esac
done

export PATH="$HOME/.cargo/bin:$PATH"
command -v "$RUSTC" >/dev/null 2>&1 || die "không thấy rustc ($RUSTC)"
[ -f "$V2/user/runtime/lib.rs" ] || die "thiếu $V2/user/runtime/lib.rs"
[ -f "$V2/user/rt/lib.rs" ] || die "thiếu $V2/user/rt/lib.rs"
[ -f "$V2/user/vishell/src/bin/vishell.rs" ] || die "thiếu nguồn probe"
[ -f "$INIT_LD" ] || die "không thấy linker script $INIT_LD (đặt VISHELL_INIT_LD=…)"

mkdir -p "$OUT_DIR" || die "không tạo được $OUT_DIR"
OUT_DIR="$(cd "$OUT_DIR" && pwd)"

check_cfg=(--check-cfg 'cfg(rt_alloc)' --check-cfg 'cfg(test)' --check-cfg 'cfg(feature, values("probe"))')
rt_alloc=(--cfg rt_alloc)

echo "# build-probe: rustc=$RUSTC target=$TARGET out=$OUT_DIR"
# 1) Shim ABI U-mode (`--crate-name` cố định: `extern crate vifast_user_abi` trong mọi ảnh).
#    `-C embed-bitcode=yes` để bước link cuối chạy **LTO fat** — cắt `core::fmt`/code chết còn
#    ~1 trang `.text`, vì `Tcb.Exec` con chỉ còn 8 slot mapping (xem đầu `src/bin/vishell.rs`).
"$RUSTC" --target "$TARGET" --edition 2021 --crate-name vifast_user_abi --crate-type rlib \
    -C panic=abort -C opt-level=z -C codegen-units=1 -C debuginfo=0 -C embed-bitcode=yes \
    "${rt_alloc[@]}" "${check_cfg[@]}" \
    -o "$OUT_DIR/libvifast_user_abi.rlib" "$V2/user/runtime/lib.rs" || exit 1
# 2) Thư viện `vifast-vishell` với `--cfg feature="probe"` (adapter dây) — cùng nguồn với host
#    test, không có `#[cfg(test)]` nào lọt vào ảnh.
"$RUSTC" --target "$TARGET" --edition 2021 --crate-name vifast_vishell --crate-type rlib \
    -C panic=abort -C opt-level=z -C codegen-units=1 -C debuginfo=0 -C embed-bitcode=yes \
    --cfg 'feature="probe"' "${rt_alloc[@]}" "${check_cfg[@]}" \
    --extern "vifast_user_abi=$OUT_DIR/libvifast_user_abi.rlib" \
    -o "$OUT_DIR/libvifast_vishell.rlib" "$V2/user/vishell/src/lib.rs" || exit 1
# 3) ELF probe — LTO fat + `strip` để `.text` ≤ 4 trang (kèm rodata/bss ≤ 6 trang segment).
"$RUSTC" --target "$TARGET" --edition 2021 -C panic=abort -C opt-level=z -C codegen-units=1 \
    -C lto=fat -C embed-bitcode=yes -C debuginfo=0 -C strip=symbols -C relocation-model=static \
    "-Clink-arg=-T$INIT_LD" -Clink-arg=--gc-sections -Clink-arg=--no-relax \
    "-Ldependency=$OUT_DIR" \
    "--extern=vifast_vishell=$OUT_DIR/libvifast_vishell.rlib" \
    "--extern=vifast_user_abi=$OUT_DIR/libvifast_user_abi.rlib" \
    -o "$OUT_DIR/vishell.elf" "$V2/user/vishell/src/bin/vishell.rs" || exit 1

size="$(wc -c <"$OUT_DIR/vishell.elf" | tr -d ' ')"
[ "$size" -gt 0 ] || die "ELF rỗng"
if [ "$size" -gt $((40 * 1024)) ]; then
    die "ELF $size B > 40 KiB (trần run / MAX_ELF_BYTES)"
fi
# In số **trang segment** để người đo thấy ngân sách mapping (`≤ 6` là an toàn trên ảnh hiện tại).
SEGMENTS="$(python3 - "$OUT_DIR/vishell.elf" <<'PYELF'
import struct, sys
data = open(sys.argv[1], "rb").read()
e_phoff, = struct.unpack_from("<Q", data, 32)
e_phentsize, e_phnum = struct.unpack_from("<HH", data, 54)
pages = 0
for i in range(e_phnum):
    off = e_phoff + i * e_phentsize
    p_type, = struct.unpack_from("<I", data, off)
    if p_type != 1:  # PT_LOAD
        continue
    p_vaddr, = struct.unpack_from("<Q", data, off + 16)
    p_memsz, = struct.unpack_from("<Q", data, off + 40)
    if p_memsz:
        first = p_vaddr & ~0xFFF
        end = p_vaddr + p_memsz
        pages += (end - first + 0xFFF) // 0x1000
print(pages)
PYELF
)"
echo "# build-probe: vishell.elf ${size} B segments=${SEGMENTS} trang"
if [ "${SEGMENTS:-99}" -gt 6 ]; then
    echo "build-probe: CẢNH BÁO ${SEGMENTS} trang segment > 6 — ảnh product-all chỉ còn 8 slot mapping cho con" >&2
fi
echo "$OUT_DIR/vishell.elf"
