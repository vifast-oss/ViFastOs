#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **`KT-423g`** (W9b-2) — dựng **`nvmesrv.elf`** (U-mode, riscv64) **không cần sửa `v2/kernel/**`**:
# gọi `$RUSTC` trực tiếp với **đúng** bộ cờ mà `v2/kernel/vifast-kbuild` dùng cho 3 `build.rs`
# của `vifast-kbin-*` (`-C panic=abort`, `relocation-model=static`, `link-arg=-T<init.ld>`,
# `--no-relax`, LTO fat, `strip`), rồi link chuỗi phụ thuộc của `vifast-nvmesrv`
# (`vifast-abi` → `vifast-virtio` → shim `vifast-urt` + `vifast-rt` → `vifast-pcidrv` →
# `vifast-nvmesrv`).
#
# # Vì sao **không** `cargo build` (cùng lý do `KT-424b`)
#
# ELF U-mode cần linker script `init.ld` ở VA `0x4000_0000`, `--no-relax`, và `--cfg rt_alloc`
# cho **dependency** (shim/rt/pcidrv). Cargo không biểu diễn được ba ràng buộc đó nếu không sửa
# `Cargo.toml` của workspace — mà tệp đó **không** thuộc task này (`D2-271` Q4).
#
# # Vì sao ELF đi qua **đĩa** (không `include_bytes!`)
#
# `KT-423g`/`423h` chốt: `nvmesrv.elf` được seed lên **ảnh đĩa FS** bằng `vifast-fsutil` rồi nạp
# bằng `run /nvmesrv.elf` ở prompt shell (`exec(path)` = `Tcb.Exec` kernel-mediated, `KT-422c`).
# Ảnh kernel vì thế **0 dòng** đổi, **kể cả** `build.rs`. Script này chỉ tạo ra tệp ELF trên host;
# `v2/test/boot/nvme.sh` mới là cái seed + boot.
#
# Dùng:
#   bash v2/user/nvmesrv/scripts/build-probe.sh [--out <thư-mục>]
# Env:
#   CARGO_TARGET_DIR — gốc artefact (mặc định: <repo>/target)
#   RUSTC            — rustc (mặc định `rustc`, toolchain 1.100.0 của repo)
#   NVMESRV_INIT_LD  — linker script user (mặc định `init.ld` của `kbin-riscv64`)
#
# Exit: 0 = build xong; 2 = thiếu môi trường/tệp; 1 = rustc FAIL.
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
CRATE="$(cd "$HERE/.." && pwd)"
V2="$(cd "$CRATE/../.." && pwd)"
REPO="$(cd "$V2/.." && pwd)"
TARGET="riscv64gc-unknown-none-elf"
RUSTC="${RUSTC:-rustc}"
OUT_DIR="${CARGO_TARGET_DIR:-$REPO/target}/nvmesrv-probe"
INIT_LD="${NVMESRV_INIT_LD:-$V2/kernel/vifast-kbin-riscv64/init/init.ld}"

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
        sed -n '2,28p' "$0"
        exit 0
        ;;
    *) die "tham số lạ: $1" ;;
    esac
done

export PATH="$HOME/.cargo/bin:$PATH"
command -v "$RUSTC" >/dev/null 2>&1 || die "không thấy rustc ($RUSTC)"
[ -f "$V2/user/runtime/lib.rs" ] || die "thiếu $V2/user/runtime/lib.rs"
[ -f "$V2/user/rt/lib.rs" ] || die "thiếu $V2/user/rt/lib.rs"
[ -f "$V2/user/pcidrv/lib.rs" ] || die "thiếu $V2/user/pcidrv/lib.rs"
[ -f "$V2/user/nvmesrv/src/lib.rs" ] || die "thiếu $V2/user/nvmesrv/src/lib.rs"
[ -f "$V2/user/nvmesrv/programs/nvmesrv.rs" ] || die "thiếu nguồn probe"
[ -f "$INIT_LD" ] || die "không thấy linker script $INIT_LD (đặt NVMESRV_INIT_LD=…)"

mkdir -p "$OUT_DIR" || die "không tạo được $OUT_DIR"
OUT_DIR="$(cd "$OUT_DIR" && pwd)"

check_cfg=(--check-cfg 'cfg(rt_alloc)' --check-cfg 'cfg(test)' --check-cfg 'cfg(feature, values("mmio"))')
rt_alloc=(--cfg rt_alloc)
# `-C embed-bitcode=yes` ở **mọi** rlib để bước link cuối chạy LTO fat (cắt `core::fmt`/code chết —
# `Tcb.Exec` con chỉ còn 8 slot mapping trên ảnh `product-all`, xem `src/bin/vishell.rs`).
base=(-C panic=abort -C opt-level=z -C codegen-units=1 -C debuginfo=0 -C embed-bitcode=yes)
# `-L dependency`: rlib ghi **danh tính** crate phụ thuộc; thiếu `-L` thì rustc không giải được
# phụ thuộc của một rlib vừa nạp (E0463 dù đã `--extern` đúng đường dẫn) — đo được khi dựng task này.
deps=(-L "dependency=$OUT_DIR")

echo "# build-probe: rustc=$RUSTC target=$TARGET out=$OUT_DIR"
# (1) `vifast-abi` — bảng mã lỗi/object **sinh từ** `spec/abi.toml` (0 dependency).
"$RUSTC" --target "$TARGET" --edition 2021 --crate-name vifast_abi --crate-type rlib \
    "${base[@]}" "${deps[@]}" -o "$OUT_DIR/libvifast_abi.rlib" "$V2/lib/vifast-abi/src/lib.rs" || exit 1
# (2) `vifast-virtio` — `DmaBuf`/`DmaPool` thuần (một nguồn với kernel, `D2-110A`).
"$RUSTC" --target "$TARGET" --edition 2021 --crate-name vifast_virtio --crate-type rlib \
    "${base[@]}" "${deps[@]}" -o "$OUT_DIR/libvifast_virtio.rlib" "$V2/lib/vifast-virtio/src/lib.rs" || exit 1
# (2b) **`KT-423h`** — `vifast-idl`: stub typed `blk.vidl`/`ns.vidl` (encode/decode) cho tầng dịch vụ
#      của `nvmesrv` (một nguồn với `spec/protocols/*.vidl`, `D2-102c`). 0 dependency.
"$RUSTC" --target "$TARGET" --edition 2021 --crate-name vifast_idl --crate-type rlib \
    "${base[@]}" "${deps[@]}" -o "$OUT_DIR/libvifast_idl.rlib" "$V2/lib/vifast-idl/src/lib.rs" || exit 1
# (3) Shim ABI U-mode (`MmioRegion`, syscall, `DmaRegion`) — `--cfg rt_alloc` như mọi ảnh U-mode.
"$RUSTC" --target "$TARGET" --edition 2021 --crate-name vifast_user_abi --crate-type rlib \
    "${base[@]}" "${deps[@]}" "${rt_alloc[@]}" "${check_cfg[@]}" \
    -o "$OUT_DIR/libvifast_user_abi.rlib" "$V2/user/runtime/lib.rs" || exit 1
# (4) `vifast-rt` — `entry`, `BumpAlloc` (cần `rt_alloc` cho arena + `GlobalAlloc`).
"$RUSTC" --target "$TARGET" --edition 2021 --crate-name vifast_rt --crate-type rlib \
    "${base[@]}" "${deps[@]}" "${rt_alloc[@]}" "${check_cfg[@]}" \
    --extern "vifast_user_abi=$OUT_DIR/libvifast_user_abi.rlib" \
    -o "$OUT_DIR/libvifast_rt.rlib" "$V2/user/rt/lib.rs" || exit 1
# (5) `vifast-pcidrv` với `feature="mmio"` (adapter `Ecam` trên `MmioRegion`) + `rt_alloc`.
"$RUSTC" --target "$TARGET" --edition 2021 --crate-name vifast_pcidrv --crate-type rlib \
    "${base[@]}" "${deps[@]}" "${rt_alloc[@]}" --cfg 'feature="mmio"' "${check_cfg[@]}" \
    --extern "vifast_user_abi=$OUT_DIR/libvifast_user_abi.rlib" \
    --extern "vifast_abi=$OUT_DIR/libvifast_abi.rlib" \
    --extern "vifast_virtio=$OUT_DIR/libvifast_virtio.rlib" \
    -o "$OUT_DIR/libvifast_pcidrv.rlib" "$V2/user/pcidrv/lib.rs" || exit 1
# (6) `vifast-nvmesrv` — lõi giao thức + driver poll; `feature="mmio"` bật impl `Regs` cho
#     `MmioRegion` (mặc định **tắt** để host test chạy được không cần cờ).
"$RUSTC" --target "$TARGET" --edition 2021 --crate-name vifast_nvmesrv --crate-type rlib \
    "${base[@]}" "${deps[@]}" "${rt_alloc[@]}" --cfg 'feature="mmio"' "${check_cfg[@]}" \
    --extern "vifast_abi=$OUT_DIR/libvifast_abi.rlib" \
    --extern "vifast_virtio=$OUT_DIR/libvifast_virtio.rlib" \
    --extern "vifast_idl=$OUT_DIR/libvifast_idl.rlib" \
    --extern "vifast_user_abi=$OUT_DIR/libvifast_user_abi.rlib" \
    --extern "vifast_pcidrv=$OUT_DIR/libvifast_pcidrv.rlib" \
    --extern "vifast_rt=$OUT_DIR/libvifast_rt.rlib" \
    -o "$OUT_DIR/libvifast_nvmesrv.rlib" "$V2/user/nvmesrv/src/lib.rs" || exit 1
# (7) Hai ELF U-mode — **tách file theo chế độ** (`KT-423h`): "tách file" là cách duy nhất giữ
#     ngân sách **text ≤ 16 KiB** CỦA TỪNG ảnh, không nới ngân sách:
#       * `nvmesrv.elf`       — dịch vụ khối NVMe (`blk.vidl` + `namesrv`) cho `fssrv` mount;
#       * `nvme-probe.elf` — bằng chứng I/O thật của `KT-423g` (write/flush/read/verify) trên
#         đĩa **trưa format**; runner `nvme.sh` dùng ở nhánh (a).
#     Link độc lập (mỗi ảnh một `_start`), LTO fat + strip (ngân sách slot mapping).
link_elf() { # <đầu-ra> <nguồn>
    "$RUSTC" --target "$TARGET" --edition 2021 -C panic=abort -C opt-level=z -C codegen-units=1 \
        -C lto=fat -C embed-bitcode=yes -C debuginfo=0 -C strip=symbols -C relocation-model=static \
        "-Clink-arg=-T$INIT_LD" -Clink-arg=--gc-sections -Clink-arg=--no-relax \
        "${deps[@]}" \
        --extern "vifast_abi=$OUT_DIR/libvifast_abi.rlib" \
        --extern "vifast_virtio=$OUT_DIR/libvifast_virtio.rlib" \
        --extern "vifast_idl=$OUT_DIR/libvifast_idl.rlib" \
        --extern "vifast_user_abi=$OUT_DIR/libvifast_user_abi.rlib" \
        --extern "vifast_rt=$OUT_DIR/libvifast_rt.rlib" \
        --extern "vifast_pcidrv=$OUT_DIR/libvifast_pcidrv.rlib" \
        --extern "vifast_nvmesrv=$OUT_DIR/libvifast_nvmesrv.rlib" \
        -o "$1" "$2" || exit 1
}
link_elf "$OUT_DIR/nvmesrv.elf" "$V2/user/nvmesrv/programs/nvmesrv.rs"
link_elf "$OUT_DIR/nvme-probe.elf" "$V2/user/nvmesrv/programs/nvmesrv_probe.rs"

# Đo cả **file** (trần `run` 40 KiB) lẫn **.text** (ngân sách 16 KiB của task) — in từ section
# header, không chép tay số; **vượt là FAIL** (không nới ngân sách, `KT-423h`).
for elf in nvmesrv.elf nvme-probe.elf; do
    [ -s "$OUT_DIR/$elf" ] || die "$elf rỗng"
    read -r size text segments <<EOF
$(python3 - "$OUT_DIR/$elf" <<'PYELF'
import struct, sys
data = open(sys.argv[1], "rb").read()
e_phoff, = struct.unpack_from("<Q", data, 32)
e_shoff, = struct.unpack_from("<Q", data, 40)
e_phentsize, e_phnum = struct.unpack_from("<HH", data, 54)
e_shentsize, e_shnum, e_shstrndx = struct.unpack_from("<HHH", data, 58)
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
        pages += (p_vaddr + p_memsz - first + 0xFFF) // 0x1000
shoff = [struct.unpack_from("<IIQQQQ", data, e_shoff + i * e_shentsize) for i in range(e_shnum)]
shstr = shoff[e_shstrndx][4]
text = 0
for name, typ, flags, addr, offset, size in shoff:
    if data[shstr + name:shstr + name + 5] == b".text":
        text = size
print(len(data), text, pages)
PYELF
)
EOF
    echo "# build-probe: $elf ${size} B text=${text} segments=${segments} trang"
    [ "$size" -le $((40 * 1024)) ] || die "$elf $size B > 40 KiB (trần run / MAX_ELF_BYTES)"
    [ "$text" -le 16384 ] || die "$elf .text=$text B > 16384 (ngân sách text — cắt/tách file, không nới)"
done
echo "$OUT_DIR/nvmesrv.elf"
