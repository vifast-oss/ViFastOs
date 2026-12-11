#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **KT-702 (G2)** — đĩa seed **tất định** cho runner parity trên ảnh sản phẩm **có đĩa**.
#
# # Vì sao có tệp này
#
# `spec/v1-parity.toml` ghim `df` = `# shell: df 6/66 block` (mục `df`, KT-345b): dòng ấy là
# **vùng DỮ LIỆU** của một volume 96 block (96 − `DATA_START`(30) = 66) với **6 block đã dùng**.
# KT-700 đo `--mode serial` **không có `-drive`** nên `fs_qemu` in `# fs: no device` và 12 lệnh
# nhóm FS đỏ — nợ **đường đo**, không phải thiếu lệnh. Tệp này tạo đĩa 96 block ấy bằng chính
# `vifast-fsutil` (cùng crate `vifast-fs` mà ảnh U-mode mount) rồi **ghim** `used`/`total`.
#
# # Hình học: vì sao phải vá superblock
#
# `vifast-fsutil mkfs` luôn `set_len(TOTAL_BLOCKS * BLOCK_SIZE)` = 4 MiB (8192 sector) — không có
# cờ `--blocks`, và task KT-702 **không được sửa `lib/`**. Vì vậy đường tối thiểu:
#   1. `mkfs` trên ảnh 4 MiB (một nguồn định dạng: `vifast_fs::format`, total=8192);
#   2. seed đúng các mục cần cho 12 lệnh FS (xem dưới);
#   3. ghi lại **cùng** superblock với `total_blocks = 96` + CRC32 (đúng thuật toán
#      `vifast_fs::crc32`) rồi cắt ảnh về 96 × 512 B = 48 KiB.
# Đĩa ra **là** đĩa 96 block: QEMU đọc 96 sector, `Fs::mount` validate `total(96) ≤ capacity(96)`,
# `usage()` = (6, 66). Không sửa byte nào của `spec/`, `lib/`, `kernel/`, `user/`.
#
# # Seed (tất định; 6 block dữ liệu)
#
# | mục | loại | block dữ liệu | vì sao cần |
# |---|---|---:|---|
# | `/` (gốc) | dir | 1 | có 5 entry ⇒ block đầu của thư mục gốc |
# | `/README` | file 7 B `hello77` | 1 | `stat /README`, `truncate /README 4` |
# | `/f1` | file 1 B | 1 | ghim `used` = 6 (không dùng cho lệnh nào) |
# | `/f2` | file 1 B | 1 | ghim `used` = 6 |
# | `/d1` | dir | 1 | có `/d1/x` ⇒ 1 block thư mục |
# | `/d1/x` | dir rỗng | 0 | ép `/d1` có block (thư mục rỗng không cấp block) |
# | `/d2` | dir | 1 | có `/d2/y` ⇒ 1 block thư mục |
# | `/d2/y` | dir rỗng | 0 | ép `/d2` có block |
#
# Tổng = 6 block dữ liệu (3 thư mục có entry + 3 tệp). `/parity`, `/p.txt`, `/a.txt` **cố ý
# không** seed: `mkdir /parity`, `write /p.txt`, `write /a.txt` của spec tự tạo trong mỗi boot.
#
# Mỗi boot của runner dùng **bản sao** đĩa này (hoặc `-snapshot`), nên lệnh ghi không phá seed.
#
# Dùng:
#   bash tools/kt702-parity-seed.sh --out /tmp/kt702-seed.img   # tạo (tất định) + tự kiểm
#   bash tools/kt702-parity-seed.sh --verify /tmp/kt702-seed.img # chỉ đọc: kiểm + in sha256
#   KT702_FSUTIL=… bash tools/kt702-parity-seed.sh --out …       # dùng fsutil chỉ định
#   bash tools/kt702-parity-seed.sh                              # mặc định $TMPDIR/kt702-seed.img
# Exit: 0 = seed/verify xanh; 1 = có phép kiểm đỏ; 2 = lỗi môi trường/công cụ.
set -u
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin:$PATH"

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=../bin/lib/os-root.sh
. "$HERE/../bin/lib/os-root.sh"
os_root_init "$HERE"
V2_ROOT="$OS_SRC"
TD="${CARGO_TARGET_DIR:-$V2_ROOT/kernel/target}"
FSUTIL="${KT702_FSUTIL:-$TD/release/vifast-fsutil}"

BLOCK_SIZE=512
# 96 block: 30 block metadata (`vifast_fs::DATA_START`) + 66 block dữ liệu = kỳ vọng `df 6/66`.
SEED_BLOCKS=96
EXPECT_TOTAL=$((SEED_BLOCKS - 30))
EXPECT_USED=6
README_BYTES=7

MODE=""
DISK=""
CHECKS=0
FAILS=0

die() {
    echo "kt702-parity-seed: $*" >&2
    exit 2
}

usage() {
    awk 'NR == 1 { next } /^#/ { sub(/^# ?/, ""); print; next } { exit }' "${BASH_SOURCE[0]}"
}

while [ $# -gt 0 ]; do
    case "$1" in
        --out)
            [ $# -ge 2 ] || die "--out cần <ảnh đĩa>"
            MODE="out"
            DISK="$2"
            shift 2
            ;;
        --verify)
            [ $# -ge 2 ] || die "--verify cần <ảnh đĩa>"
            MODE="verify"
            DISK="$2"
            shift 2
            ;;
        --blocks)
            # Chỉ chấp nhận đúng hình học đã ghim: đổi số block là đổi kỳ vọng `df` của spec.
            [ "${2:-}" = "$SEED_BLOCKS" ] || die "--blocks chỉ nhận $SEED_BLOCKS (kỳ vọng df của spec)"
            shift 2
            ;;
        --help | -h) usage; exit 0 ;;
        *) die "tham số lạ: $1 (xem --help)" ;;
    esac
done
[ -n "$MODE" ] || {
    MODE="out"
    DISK="${TMPDIR:-/tmp}/kt702-seed.img"
}

good() {
    CHECKS=$((CHECKS + 1))
    echo "ok $CHECKS - $1"
}
bad() {
    CHECKS=$((CHECKS + 1))
    FAILS=$((FAILS + 1))
    echo "not ok $CHECKS - $1"
}

sha256_of() {
    if command -v shasum >/dev/null 2>&1; then
        shasum -a 256 "$1" | cut -d' ' -f1
    elif command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1" | cut -d' ' -f1
    else
        python3 -c 'import hashlib,sys;print(hashlib.sha256(open(sys.argv[1],"rb").read()).hexdigest())' "$1"
    fi
}

file_size() {
    if stat -f %z "$1" >/dev/null 2>&1; then stat -f %z "$1"; else stat -c %s "$1"; fi
}

build_fsutil() {
    [ -x "$FSUTIL" ] && return 0
    command -v cargo >/dev/null 2>&1 || die "không có cargo (cần build vifast-fsutil)"
    ( cd "$V2_ROOT" && CARGO_TARGET_DIR="$TD" cargo build --release -p vifast-fsutil ) >&2 ||
        die "build vifast-fsutil FAIL"
    [ -x "$FSUTIL" ] || die "không thấy vifast-fsutil tại $FSUTIL sau build"
}

fsutil() { "$FSUTIL" "$@"; }

# Vá superblock: `total_blocks` (offset 512+12) = 96 và CRC32 (offset 512+56) theo **đúng** thuật
# toán `vifast_fs::crc32` (CRC-32/ISO-HDLC: init 0xffffffff, final xor — `zlib.crc32` khớp), rồi
# cắt ảnh về `blocks * 512` B. Fail-closed: mọi bất thường ⇒ rc≠0 (không để ảnh nửa vá).
patch_geometry() { # <disk> <blocks>
    python3 - "$1" "$2" <<'PY'
import struct
import sys
import zlib

path, blocks = sys.argv[1], int(sys.argv[2])
size = blocks * 512
with open(path, "rb") as fh:
    data = bytearray(fh.read())
if len(data) < 2 * 512:
    sys.exit("patch: ảnh quá nhỏ (không có superblock ở block 1)")
if data[512:516] != b"VF04":
    sys.exit("patch: block 1 không phải superblock VF04")
# total_blocks = block count của CẢ volume (metadata + data), xem `encode_super`/`validate_super`.
struct.pack_into("<I", data, 512 + 12, blocks)
crc = zlib.crc32(bytes(data[512:512 + 56])) & 0xFFFFFFFF
struct.pack_into("<I", data, 512 + 56, crc)
if len(data) > size:
    data = data[:size]
with open(path, "wb") as fh:
    fh.write(bytes(data))
if len(data) != size:
    sys.exit(f"patch: ảnh {len(data)} B, muốn {size} B")
PY
}

# Kiểm **bằng máy** hình học + seed của ảnh (chỉ đọc). In dòng seed chuẩn khi xanh.
verify_disk() { # <disk>
    local disk="$1" size sha labels
    [ -f "$disk" ] || die "không thấy ảnh đĩa $disk"
    size="$(file_size "$disk")"
    if [ "$size" = "$((SEED_BLOCKS * BLOCK_SIZE))" ]; then
        good "ảnh đĩa đúng $SEED_BLOCKS block ($size B)"
    else
        bad "ảnh đĩa $size B, muốn $((SEED_BLOCKS * BLOCK_SIZE)) B"
        return 1
    fi
    if fsutil fsck "$disk" >/dev/null 2>&1; then
        good "fsck sạch (superblock/bitmap/inode/liên kết thư mục)"
    else
        bad "fsck BÁO LỖI trên ảnh seed"
    fi
    # Hình học đọc từ **chính** superblock trong ảnh (không tin hằng của script).
    labels="$(python3 - "$disk" "$EXPECT_USED" "$EXPECT_TOTAL" <<'PY'
import sys

path, want_used, want_total = sys.argv[1], int(sys.argv[2]), int(sys.argv[3])
data = open(path, "rb").read()
superblock = data[512:1024]
total = int.from_bytes(superblock[12:16], "little")
bitmap = data[1024:1024 + 1024]
used = sum(bitmap[b // 8] >> (b % 8) & 1 for b in range(30, total))
print(f"blocks={len(data)//512} total={total} data_total={total - 30} used={used}")
if used != want_used or total - 30 != want_total:
    sys.exit(f"hình học sai: used={used} data_total={total - 30}, muốn {want_used}/{want_total}")
PY
)" || {
        bad "superblock/bitmap không cho used/total như ghim"
        return 1
    }
    good "hình học theo superblock: $labels"
    # Các mục seed phải có **đúng** (kể cả để trống chỗ cho các lệnh ghi của spec).
    if [ "$(fsutil ls "$disk" / | awk '{print $2}' | sort | tr '\n' ' ')" = "README d1 d2 f1 f2 " ]; then
        good "ls / đúng 5 mục seed (README d1 d2 f1 f2)"
    else
        bad "ls / không đúng tập seed: $(fsutil ls "$disk" / | awk '{print $2}' | sort | tr '\n' ' ')"
    fi
    if [ "$(fsutil stat "$disk" /README | sed -n 's/.* size=\([0-9][0-9]*\) .*/\1/p')" = "$README_BYTES" ]; then
        good "/README size=$README_BYTES (đích của stat/truncate của spec)"
    else
        bad "/README sai cỡ (muốn $README_BYTES B)"
    fi
    for absent in /parity /p.txt /a.txt; do
        if fsutil stat "$disk" "$absent" >/dev/null 2>&1; then
            bad "$absent phải TRỐNG (spec tự tạo trong boot) nhưng đã có trên seed"
        else
            good "$absent trống (spec tự tạo trong boot)"
        fi
    done
    sha="$(sha256_of "$disk")"
    echo "# kt702 seed: disk=$disk blocks=$SEED_BLOCKS data_blocks=$EXPECT_TOTAL used=$EXPECT_USED sha256=$sha"
    [ "$FAILS" -eq 0 ] || return 1
    return 0
}

make_disk() { # <disk>
    local disk="$1"
    mkdir -p "$(dirname "$disk")" 2>/dev/null || true
    fsutil mkfs "$disk" >/dev/null || die "mkfs FAIL trên $disk"
    # Thứ tự **cố định** (đổi thứ tự ⇒ đổi số block ⇒ đổi sha, baseline phải cập nhật).
    fsutil mkdir "$disk" /d1 || die "mkdir /d1 FAIL"
    fsutil put "$disk" /README hello77 || die "put /README FAIL"
    fsutil put "$disk" /f1 a || die "put /f1 FAIL"
    fsutil put "$disk" /f2 b || die "put /f2 FAIL"
    fsutil mkdir "$disk" /d1/x || die "mkdir /d1/x FAIL"
    fsutil mkdir "$disk" /d2 || die "mkdir /d2 FAIL"
    fsutil mkdir "$disk" /d2/y || die "mkdir /d2/y FAIL"
    patch_geometry "$disk" "$SEED_BLOCKS" || die "vá superblock + cắt 96 block FAIL"
}

build_fsutil

case "$MODE" in
    verify)
        verify_disk "$DISK"
        [ "$FAILS" -eq 0 ] || exit 1
        exit 0
        ;;
    out)
        make_disk "$DISK"
        verify_disk "$DISK"
        echo "# kt702 seed: checks=$CHECKS fails=$FAILS"
        [ "$FAILS" -eq 0 ] || exit 1
        exit 0
        ;;
    *) die "chế độ lạ: $MODE" ;;
esac
