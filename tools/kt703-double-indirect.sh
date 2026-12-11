#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **KT-703 (C5)** — CLI host cho **double-indirect** trên **đĩa 4 MiB**, dùng chính
# `vifast-fsutil` (cùng crate `vifast-fs` mà ảnh U-mode mount) — không sửa logic FS.
#
# # Vì sao có tệp này
#
# C5 cần một tệp **300 KiB** (vượt ngưỡng `(10 + 512) * 512 B` ≈ 261 KiB ⇒ buộc cả bảng
# single *và* double). Shell sản phẩm không tự tạo được tệp lớn: `MAX_LINE = 64` và `write` luôn
# ghi từ offset 0. Đường tối thiểu (recon K6 §3.1): **host** tạo đĩa 4 MiB + `put-file` 300 KiB,
# rồi seed **cùng ảnh đĩa** cho QEMU đọc. Tệp này là nửa host của đường đó; nửa QEMU là
# `test/boot/c5-double.sh`.
#
# # Hai nửa của bằng chứng C5
#
# * **cấu trúc** (inode thô, `V4_DOUBLE_INDIRECT_INDEX`, bảng L2, giải phóng khi truncate):
#   `lib/vifast-fs/tests/kt703_double_indirect.rs` — chỉ API công khai, chạy `cargo test`;
#   CLI này **không** đọc inode thô (fsutil chưa có lệnh đó, và thêm lệnh là sửa `lib/`).
# * **đường công cụ + đĩa** (tệp 300 KiB thật trên ảnh 4 MiB, `get` so **từng byte**, `stat`,
#   `fsck`, `truncate`): tệp này chạy `mkfs`/`put-file`/`get`/`stat`/`fsck`/`truncate`.
#
# Payload **tất định** (in được, không khoảng trắng) — **cùng công thức** với test Rust và với
# đĩa seed cho QEMU, nên chữ ký `# shell: cat ok bytes=… first=KT703C5:` ở log khách so được với
# tệp do host tạo ra.
#
# Dùng:
#   bash tools/kt703-double-indirect.sh                     # tự kiểm host đầy đủ (TAP)
#   bash tools/kt703-double-indirect.sh --keep              # giữ ảnh đĩa + in đường dẫn
#   bash tools/kt703-double-indirect.sh --make /tmp/d.img   # chỉ tạo đĩa seed (/big.bin)
#   bash tools/kt703-double-indirect.sh --verify /tmp/d.img # kiểm đĩa sau boot QEMU (không sửa)
#   KT703_FSUTIL=… KT703_PAYLOAD=… bash tools/kt703-double-indirect.sh
# Exit: 0 = mọi phép kiểm xanh; 1 = có phép kiểm đỏ; 2 = lỗi môi trường/công cụ.
set -u
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin:$PATH"

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=../bin/lib/os-root.sh
. "$HERE/../bin/lib/os-root.sh"
os_root_init "$HERE"
V2_ROOT="$OS_SRC"
REPO_ROOT="$OS_ROOT"
TD="${CARGO_TARGET_DIR:-$V2_ROOT/kernel/target}"
FSUTIL="${KT703_FSUTIL:-$TD/release/vifast-fsutil}"

# C5: "tệp ≥300 KiB"; ngưỡng hai cấp là (10 + 512) * 512 B. 300 KiB vượt ngưỡng, vẫn < MAX_FILE_SIZE.
PAYLOAD_BYTES=307200
# Đĩa đúng hình học FS: 8192 sector * 512 B = 4 MiB (vifast_fs::TOTAL_BLOCKS * BLOCK_SIZE).
DISK_BYTES=4194304
PATH_ARG="/big.bin"

MODE="host"
DISK=""
PAYLOAD=""
PAYLOAD_GIVEN=0
KEEP=0
CHECKS=0
FAILS=0

die() {
    echo "kt703-double-indirect: $*" >&2
    exit 2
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

usage() {
    awk 'NR == 1 { next } /^#/ { sub(/^# ?/, ""); print; next } { exit }' "${BASH_SOURCE[0]}"
}

while [ $# -gt 0 ]; do
    case "$1" in
        --make)
            [ $# -ge 2 ] || die "--make cần <ảnh đĩa>"
            MODE="make"
            DISK="$2"
            shift 2
            ;;
        --verify)
            [ $# -ge 2 ] || die "--verify cần <ảnh đĩa>"
            MODE="verify"
            DISK="$2"
            shift 2
            ;;
        --payload)
            [ $# -ge 2 ] || die "--payload cần <tệp>"
            PAYLOAD="$2"
            PAYLOAD_GIVEN=1
            shift 2
            ;;
        --fsutil)
            [ $# -ge 2 ] || die "--fsutil cần <tệp>"
            FSUTIL="$2"
            shift 2
            ;;
        --keep) KEEP=1; shift ;;
        --help | -h) usage; exit 0 ;;
        *) die "tham số lạ: $1 (xem --help)" ;;
    esac
done

# --- công cụ ---------------------------------------------------------------------------------
# Payload tất định — **phải khớp** `payload()` trong `lib/vifast-fs/tests/kt703_double_indirect.rs`
# và bản Python trong `test/boot/c5-double.sh` (cùng công thức, ba nơi).
make_payload() { # <tệp>
    local out="$1"
    command -v python3 >/dev/null 2>&1 || die "không có python3 (cần sinh payload tất định)"
    python3 - "$out" "$PAYLOAD_BYTES" <<'PY'
import sys

path, size = sys.argv[1], int(sys.argv[2])
head = b"KT703C5:"
buf = bytearray(size)
buf[: len(head)] = head
for index in range(len(head), size):
    buf[index] = 0x21 + ((index * 7 + 11) % 94)
with open(path, "wb") as handle:
    handle.write(buf)
PY
}

build_fsutil() {
    if [ -x "$FSUTIL" ]; then return 0; fi
    command -v cargo >/dev/null 2>&1 || die "không có cargo (cần build vifast-fsutil)"
    ( cd "$V2_ROOT" && CARGO_TARGET_DIR="$TD" cargo build --release -p vifast-fsutil ) >&2 ||
        die "build vifast-fsutil FAIL"
    [ -x "$FSUTIL" ] || die "không thấy vifast-fsutil tại $FSUTIL sau build"
}

fsutil() { "$FSUTIL" "$@"; }

disk_size() {
    if stat -f %z "$1" >/dev/null 2>&1; then stat -f %z "$1"; else stat -c %s "$1"; fi
}

stat_size() { # <disk> <path> ⇒ in size= hoặc rỗng
    fsutil stat "$1" "$2" 2>/dev/null | sed -n 's/.* size=\([0-9][0-9]*\) .*/\1/p'
}

fsck_ok() { # <disk>
    fsutil fsck "$1" >/dev/null 2>&1
}

get_file() { # <disk> <path> <out>
    fsutil get "$1" "$2" >"$3" 2>/dev/null
}

make_disk() { # <disk> — mkfs (4 MiB) + put-file, in dòng seed
    fsutil mkfs "$1" >/dev/null || die "mkfs FAIL trên $1"
    fsutil put-file "$1" "$PATH_ARG" "$PAYLOAD" || die "put-file $PATH_ARG FAIL trên $1"
    local size sha
    size="$(stat_size "$1" "$PATH_ARG")"
    [ "$size" = "$PAYLOAD_BYTES" ] || die "seed sai cỡ: size=${size:-none} (muốn $PAYLOAD_BYTES)"
    sha="$(sha256_of "$PAYLOAD")"
    echo "# kt703 seed: disk=$1 path=$PATH_ARG size=$size sha256=$sha"
}

# Bộ kiểm dùng chung cho đường host (đầy đủ) và đường hậu-QEMU (chỉ đọc).
check_disk_readonly() { # <disk> <nhãn>
    local disk="$1" label="${2:-host}" size got sha want
    [ -f "$disk" ] || die "không thấy ảnh đĩa $disk"
    size="$(disk_size "$disk")"
    if [ "$size" = "$DISK_BYTES" ]; then
        good "$label: ảnh đĩa đúng 4 MiB ($size B)"
    else
        bad "$label: ảnh đĩa $size B, muốn $DISK_BYTES B"
        return 1
    fi
    size="$(stat_size "$disk" "$PATH_ARG")"
    if [ "$size" = "$PAYLOAD_BYTES" ]; then
        good "$label: stat $PATH_ARG size=$size (300 KiB qua FS, không tin host)"
    else
        bad "$label: stat $PATH_ARG size=${size:-none}, muốn $PAYLOAD_BYTES"
    fi
    got="$(mktemp "${TMPDIR:-/tmp}/kt703-get.XXXXXX")" || die "không tạo được tệp tạm"
    if get_file "$disk" "$PATH_ARG" "$got" && cmp -s "$got" "$PAYLOAD"; then
        good "$label: get $PATH_ARG khớp **từng byte** với payload host"
    else
        bad "$label: get $PATH_ARG KHÁC payload host"
    fi
    sha="$(sha256_of "$got")"
    want="$(sha256_of "$PAYLOAD")"
    if [ "$sha" = "$want" ]; then
        good "$label: sha256 tệp lấy từ đĩa khớp payload"
    else
        bad "$label: sha256 tệp lấy từ đĩa lệch payload"
    fi
    rm -f "$got"
    if fsck_ok "$disk"; then
        good "$label: fsck sạch trên đĩa chứa tệp double-indirect"
    else
        bad "$label: fsck BÁO LỖI trên đĩa chứa tệp double-indirect"
    fi
}

# Kiểm **giải phóng** của truncate bằng công cụ: cỡ tệp nhỏ đi, nội dung còn lại đúng, và ghi lại
# được đủ 300 KiB (block đã trả thì cấp lại được) — phần "inode thô = 0" do test Rust chứng minh.
check_truncate() { # <disk>
    local disk="$1" got tmp
    fsutil truncate "$disk" "$PATH_ARG" 10240 >/dev/null 2>&1 || {
        bad "truncate 20 block FAIL"
        return 1
    }
    if [ "$(stat_size "$disk" "$PATH_ARG")" = "10240" ]; then
        good "truncate: $PATH_ARG còn 20 block (10240 B)"
    else
        bad "truncate: size sau khi cắt 10240 SAI"
    fi
    if fsck_ok "$disk"; then good "truncate: fsck sạch sau khi cắt về vùng single"; else bad "truncate: fsck lỗi sau khi cắt về vùng single"; fi
    got="$(mktemp "${TMPDIR:-/tmp}/kt703-trunc.XXXXXX")" || die "không tạo được tệp tạm"
    head -c 10240 "$PAYLOAD" >"${got}.want"
    if get_file "$disk" "$PATH_ARG" "$got" && cmp -s "$got" "${got}.want"; then
        good "truncate: 20 block còn lại khớp **từng byte** đầu payload"
    else
        bad "truncate: nội dung 20 block còn lại KHÁC payload"
    fi
    rm -f "$got" "${got}.want"
    fsutil truncate "$disk" "$PATH_ARG" 1024 >/dev/null 2>&1 || bad "truncate 2 block FAIL"
    if [ "$(stat_size "$disk" "$PATH_ARG")" = "1024" ]; then
        good "truncate: $PATH_ARG còn 2 block (1024 B)"
    else
        bad "truncate: size sau khi cắt 1024 SAI"
    fi
    if fsck_ok "$disk"; then good "truncate: fsck sạch sau khi cắt về vùng direct"; else bad "truncate: fsck lỗi sau khi cắt về vùng direct"; fi
    # Ghi lại đủ 300 KiB sau khi đã trả block ⇒ không gian được giải phóng thật và cấp lại được.
    if fsutil put-file "$disk" "$PATH_ARG" "$PAYLOAD" >/dev/null 2>&1 && check_disk_readonly "$disk" "rewrite"; then
        good "truncate: ghi lại 300 KiB sau khi cắt đọc đúng từng byte"
    else
        bad "truncate: ghi lại 300 KiB sau khi cắt FAIL"
    fi
}

# --- đường chạy -------------------------------------------------------------------------------
build_fsutil
[ -n "$PAYLOAD" ] || PAYLOAD="$(mktemp "${TMPDIR:-/tmp}/kt703-payload.XXXXXX")" || die "không tạo được tệp payload"
make_payload "$PAYLOAD"

case "$MODE" in
    make)
        [ -n "$DISK" ] || die "--make cần đường dẫn ảnh đĩa"
        make_disk "$DISK"
        # Payload do **người gọi** chỉ định thì không xoá (runner QEMU còn cần để kiểm hậu-boot).
        [ "$PAYLOAD_GIVEN" = 1 ] || rm -f "$PAYLOAD"
        [ "$FAILS" -eq 0 ] || exit 1
        exit 0
        ;;
    verify)
        check_disk_readonly "$DISK" "sau-qemu"
        [ "$FAILS" -eq 0 ] || exit 1
        exit 0
        ;;
    host) ;;
    *) die "chế độ lạ: $MODE" ;;
esac

# Đường host đầy đủ: một ảnh đĩa 4 MiB trong TMPDIR, seed + kiểm + truncate.
if [ -z "$DISK" ]; then
    DISK="$(mktemp "${TMPDIR:-/tmp}/kt703-disk.XXXXXX")" || die "không tạo được ảnh đĩa tạm"
    rm -f "$DISK"
fi
make_disk "$DISK"
check_disk_readonly "$DISK" "host"
check_truncate "$DISK"
echo "# kt703 tool: disk=$DISK payload_bytes=$PAYLOAD_BYTES checks=$CHECKS fails=$FAILS"
echo "# kt703 tool: cấu trúc inode thô (double!=0, L2!=0) = lib/vifast-fs/tests/kt703_double_indirect.rs"
if [ "$KEEP" = 1 ]; then
    echo "# kt703 tool: giữ ảnh đĩa $DISK (payload $PAYLOAD)"
else
    rm -f "$DISK"
    [ "$PAYLOAD_GIVEN" = 1 ] || rm -f "$PAYLOAD"
fi
[ "$FAILS" -eq 0 ] || exit 1
exit 0
