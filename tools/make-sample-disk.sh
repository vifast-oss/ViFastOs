#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **`KT-875`** (v0.1-20) — tạo **đĩa mẫu raw 4 MiB tất định** cho desktop v0.1:
# `vifast-fsutil mkfs` + `put-file /hello.txt` (`ViFast desktop\n`) + `/notes.txt` (`notes`).
#
# Vì sao có tệp này: launcher `tools/uigw-desktop.sh` và gói phát hành
# `tools/release-v0.1.0.sh` cần **cùng một** đĩa mẫu (seed giống harness `desktop.sh`/
# `editor.sh`: `/hello.txt` = `ViFast desktop\n`, `/notes.txt` = `notes`), không chép nội
# dung seed rải rác. Đĩa do `vifast-fsutil` tạo (không timestamp/random; 8192 khối × 512 B =
# 4.194.304 B) ⇒ cùng fsutil + cùng seed cho cùng byte/sha256.
#
# Đây là công cụ **host** (không nằm trong ảnh/đường sản phẩm); đĩa mẫu là tệp nhị phân,
# **không** commit (launcher dùng `os-desktop.img` ở gốc — đã gitignore; release ghi vào
# `artifacts/release-v0.1.0/` — cũng gitignore).
#
# Dùng:
#   bash tools/make-sample-disk.sh [--out <path>] [--fsutil <path>] [--force]
#
# Mặc định:
#   --out     $OS_SRC/os-desktop.img (cùng mặc định launcher `ui desktop`)
#   --fsutil  ${CARGO_TARGET_DIR:-$OS_SRC/kernel/target}/release/vifast-fsutil
#             (cùng CARGO_TARGET_DIR với launcher; nếu đặt tương đối thì tính từ $PWD)
#
# Từ chối ghi đè tệp đã có nếu thiếu `--force`. Exit 0 = đã tạo + đọc lại đúng cả hai tệp;
# 1 = lỗi công cụ/đọc lại; 2 = dùng sai/thiếu fsutil.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=../bin/lib/os-root.sh
. "$HERE/../bin/lib/os-root.sh"
os_root_init "$HERE"

usage() {
  cat >&2 <<'EOF'
make-sample-disk.sh — đĩa mẫu raw 4 MiB tất định cho ViFastOs v0.1 (KT-875).

  bash tools/make-sample-disk.sh [--out <path>] [--fsutil <path>] [--force]

  --out <path>       đĩa đích (mặc định $OS_SRC/os-desktop.img)
  --fsutil <path>    vifast-fsutil (mặc định $TD/release/vifast-fsutil,
                     TD=${CARGO_TARGET_DIR:-$OS_SRC/kernel/target})
  --force            ghi đè đĩa đã có
  -h | --help        trợ giúp

Nội dung seed: /hello.txt = "ViFast desktop\n" (15 B); /notes.txt = "notes" (5 B).
EOF
}

die() {
  local msg="${1:-lỗi}"
  local rc="${2:-2}"
  echo "make-sample-disk: $msg" >&2
  exit "$rc"
}

TD="${CARGO_TARGET_DIR:-$OS_SRC/kernel/target}"
case "$TD" in
  /*) ;;
  *) TD="$(pwd)/$TD" ;;
esac
OUT="$OS_SRC/os-desktop.img"
FSUTIL="$TD/release/vifast-fsutil"
FORCE=0

while [ $# -gt 0 ]; do
  case "$1" in
    --out)
      [ $# -ge 2 ] || die "--out cần <path>"
      OUT="$2"
      shift 2
      ;;
    --fsutil)
      [ $# -ge 2 ] || die "--fsutil cần <path>"
      FSUTIL="$2"
      shift 2
      ;;
    --force) FORCE=1; shift ;;
    -h | --help) usage; exit 0 ;;
    *) die "tham số lạ: $1" ;;
  esac
done

[ -n "$OUT" ] || die "--out rỗng"
[ -x "$FSUTIL" ] || die "không thấy vifast-fsutil: $FSUTIL (build: CARGO_TARGET_DIR=\"$TD\" cargo build --release -p vifast-fsutil; hoặc --fsutil <path>)"
if [ -e "$OUT" ] && [ "$FORCE" != 1 ]; then
  die "đã tồn tại: $OUT (dùng --force để ghi đè hoặc --out khác)"
fi

sha256_of() {
  local out=""
  if command -v shasum >/dev/null 2>&1; then
    out="$(shasum -a 256 "$1" 2>/dev/null | awk '{print $1}')"
  elif command -v sha256sum >/dev/null 2>&1; then
    out="$(sha256sum "$1" 2>/dev/null | awk '{print $1}')"
  elif command -v python3 >/dev/null 2>&1; then
    out="$(python3 -c 'import hashlib,sys; print(hashlib.sha256(open(sys.argv[1],"rb").read()).hexdigest())' "$1" 2>/dev/null)"
  fi
  [ -n "$out" ] || return 1
  printf '%s\n' "$out"
}

TMP="$(mktemp -d "${TMPDIR:-/tmp}/vf-sample-disk.XXXXXX")" || die "không tạo được thư mục tạm"
trap 'rm -rf "$TMP"' EXIT INT TERM
printf 'ViFast desktop\n' >"$TMP/hello.txt"
printf 'notes' >"$TMP/notes.txt"

mkdir -p "$(dirname "$OUT")" || die "không tạo được thư mục $OUT"
# `mkfs` tự xoá tệp cũ (nếu có) rồi đặt kích thước TOTAL_BLOCKS × BLOCK_SIZE = 4 MiB.
"$FSUTIL" mkfs "$OUT" >/dev/null || die "vifast-fsutil mkfs FAIL: $OUT" 1
"$FSUTIL" put-file "$OUT" /hello.txt "$TMP/hello.txt" >/dev/null ||
  die "vifast-fsutil put-file /hello.txt FAIL" 1
"$FSUTIL" put-file "$OUT" /notes.txt "$TMP/notes.txt" >/dev/null ||
  die "vifast-fsutil put-file /notes.txt FAIL" 1

# Đọc lại trên host trước khi dùng (không tin bước ghi).
[ "$("$FSUTIL" get "$OUT" /hello.txt 2>/dev/null || true)" = "ViFast desktop" ] ||
  die "đọc lại /hello.txt sai" 1
[ "$("$FSUTIL" get "$OUT" /notes.txt 2>/dev/null || true)" = "notes" ] ||
  die "đọc lại /notes.txt sai" 1

SIZE="$(wc -c <"$OUT" | tr -d ' ')"
[ "$SIZE" = "4194304" ] || die "kích thước đĩa $SIZE B != 4194304 B (4 MiB)" 1
SHA="$(sha256_of "$OUT")" || die "không tính được sha256 (thiếu shasum/sha256sum/python3)" 1
echo "sample-disk: path=$OUT size=$SIZE sha256=$SHA entries=/hello.txt,/notes.txt"
