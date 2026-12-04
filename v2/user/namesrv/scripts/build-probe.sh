#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **`KT-425`** (`D2-280`) — dựng **`namesrv.elf`** (U-mode, riscv64) **không cần sửa `v2/kernel/**`**:
# gọi `$RUSTC` trực tiếp với **đúng** bộ cờ mà `v2/kernel/vifast-kbuild` dùng cho 3 `build.rs`
# (`-C panic=abort`, `relocation-model=static`, `-Clink-arg=-T<init.ld>`, `--no-relax`, LTO fat,
# `strip`) rồi link chuỗi `vifast-idl` → shim `vifast_user_abi` → `vifast-namesrv`.
#
# # Vì sao **không** `cargo build`
#
# Cùng lý do `KT-423g`/`KT-424b`: ELF U-mode cần linker script `init.ld` ở VA `0x4000_0000`,
# `--no-relax`, và `--cfg` cho dependency — cargo (không sửa `v2/user/Cargo.toml`) không biểu diễn
# được. Đây đúng là cách `v2/kernel/vifast-kbuild` dựng ELF U-mode nhúng.
#
# # Ảnh nào dùng
#
# `namesrv.elf` là **tiến trình boot** (ô `MAX_PROCS` **5**, ảnh `product-all`) — kernel nhúng
# bằng `include_bytes!` trong `proc_rt.rs`; script này dựng bản **kiểm tra độc lập** trên host:
# kích thước ELF/text, `objdump-no-privileged.sh` (0 lệnh đặc quyền). Runner QEMU
# `v2/test/boot/nvme.sh` neo dòng `# ns:` do chính chương trình in.
#
# Dùng:
#   bash v2/user/namesrv/scripts/build-probe.sh [--out <thư-mục>]
# Env:
#   CARGO_TARGET_DIR — gốc artefact (mặc định: <repo>/target)
#   RUSTC            — rustc (mặc định `rustc`, toolchain 1.100.0 của repo)
#   NAMESRV_INIT_LD  — linker script user (mặc định `init.ld` của `kbin-riscv64`)
#
# Exit: 0 = build xong; 2 = thiếu môi trường/tệp; 1 = rustc FAIL.
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
CRATE="$(cd "$HERE/.." && pwd)"
V2="$(cd "$CRATE/../.." && pwd)"
REPO="$(cd "$V2/.." && pwd)"
TARGET="riscv64gc-unknown-none-elf"
RUSTC="${RUSTC:-rustc}"
OUT_DIR="${CARGO_TARGET_DIR:-$REPO/target}/namesrv-probe"
INIT_LD="${NAMESRV_INIT_LD:-$V2/kernel/vifast-kbin-riscv64/init/init.ld}"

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
        sed -n '2,25p' "$0"
        exit 0
        ;;
    *) die "tham số lạ: $1" ;;
    esac
done

export PATH="$HOME/.cargo/bin:$PATH"
command -v "$RUSTC" >/dev/null 2>&1 || die "không thấy rustc ($RUSTC)"
[ -f "$V2/user/runtime/lib.rs" ] || die "thiếu $V2/user/runtime/lib.rs"
[ -f "$V2/lib/vifast-idl/src/lib.rs" ] || die "thiếu $V2/lib/vifast-idl/src/lib.rs"
[ -f "$V2/user/namesrv/lib.rs" ] || die "thiếu $V2/user/namesrv/lib.rs"
[ -f "$V2/user/programs/namesrv_qemu.rs" ] || die "thiếu nguồn namesrv_qemu.rs"
[ -f "$INIT_LD" ] || die "không thấy linker script $INIT_LD (đặt NAMESRV_INIT_LD=…)"

mkdir -p "$OUT_DIR" || die "không tạo được $OUT_DIR"
OUT_DIR="$(cd "$OUT_DIR" && pwd)"

check_cfg=(--check-cfg 'cfg(rt_alloc)' --check-cfg 'cfg(test)')
# `-C embed-bitcode=yes` ở **mọi** rlib để bước link cuối chạy LTO fat (cắt `core::fmt`/code chết
# — ngân sách `MAX_MAPPINGS = 64` của ảnh `product-all`, xem `proc_namesrv.rs`).
base=(-C panic=abort -C opt-level=z -C codegen-units=1 -C debuginfo=0 -C embed-bitcode=yes)
deps=(-L "dependency=$OUT_DIR")

echo "# build-probe: rustc=$RUSTC target=$TARGET out=$OUT_DIR"
# (1) `vifast-idl` — stub typed `ns.vidl` (encode/decode), 0 dependency.
"$RUSTC" --target "$TARGET" --edition 2021 --crate-name vifast_idl --crate-type rlib \
    "${base[@]}" "${deps[@]}" "${check_cfg[@]}" \
    -o "$OUT_DIR/libvifast_idl.rlib" "$V2/lib/vifast-idl/src/lib.rs" || exit 1
# (2) Shim ABI U-mode — **không** `rt_alloc`: namesrv không cấp phát (0 `GlobalAlloc`).
"$RUSTC" --target "$TARGET" --edition 2021 --crate-name vifast_user_abi --crate-type rlib \
    "${base[@]}" "${deps[@]}" "${check_cfg[@]}" \
    -o "$OUT_DIR/libvifast_user_abi.rlib" "$V2/user/runtime/lib.rs" || exit 1
# (3) `vifast-namesrv` — lõi bảng tên + `handle` (một nguồn với host test, `KT-420`).
"$RUSTC" --target "$TARGET" --edition 2021 --crate-name vifast_namesrv --crate-type rlib \
    "${base[@]}" "${deps[@]}" "${check_cfg[@]}" \
    --extern "vifast_idl=$OUT_DIR/libvifast_idl.rlib" \
    -o "$OUT_DIR/libvifast_namesrv.rlib" "$V2/user/namesrv/lib.rs" || exit 1
# (5) ELF U-mode — `_start` (tệp chương trình, khuôn `hello.rs`) + vòng `Recv` namesrv.
"$RUSTC" --target "$TARGET" --edition 2021 -C panic=abort -C opt-level=z -C codegen-units=1 \
    -C lto=fat -C embed-bitcode=yes -C debuginfo=0 -C strip=symbols -C relocation-model=static \
    "-Clink-arg=-T$INIT_LD" -Clink-arg=--gc-sections -Clink-arg=--no-relax \
    "${deps[@]}" \
    --extern "vifast_idl=$OUT_DIR/libvifast_idl.rlib" \
    --extern "vifast_user_abi=$OUT_DIR/libvifast_user_abi.rlib" \
    --extern "vifast_namesrv=$OUT_DIR/libvifast_namesrv.rlib" \
    -o "$OUT_DIR/namesrv.elf" "$V2/user/programs/namesrv_qemu.rs" || exit 1
echo "# build-probe: namesrv.elf $(wc -c <"$OUT_DIR/namesrv.elf" | tr -d ' ') B"
