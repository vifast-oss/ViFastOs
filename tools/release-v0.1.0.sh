#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **`KT-875`** (v0.1-20) — đóng gói bản phát hành **v0.1.0** (docs/script host; không nằm trong
# ảnh, không phải đường sản phẩm). Chạy **sau** khi T2/nightly/soak xanh trên cây sạch.
#
# Thu thập artifact vào `artifacts/release-v0.1.0/` (gitignored; **không** commit binary):
#   vifast-kbin-riscv64    ảnh boot kernel `product-desktop`
#   termsrv_desktop.elf    ELF người dùng nhúng trong ảnh (đo ratchet trang)
#   vifast-fsutil          công cụ FS host (seed đĩa/audit log)
#   vifast-uigw            host tĩnh (`static`) + CLI `audit-verify`
#   web/{index.html,app.js,proto.js}  Web tĩnh (host tĩnh chỉ phục vụ 4 route)
#   sample-disk.img        đĩa mẫu 4 MiB tất định (/hello.txt, /notes.txt; tools/make-sample-disk.sh)
#   SHA256SUMS             checksum phát hành (sha256sum -c / shasum -a 256 -c)
# rồi chép **nguyên văn** `SHA256SUMS` sang `docs/releases/v0.1.0.sha256` (tracked) để lead
# commit. Script **không** commit/tag/push; tag `v0.1.0` do lead đặt sau cổng cuối.
#
# Ratchet `termsrv_desktop.elf`: `used = PT_LOAD + 7 stack + 1 IPC`, cap **160**
# (`product-desktop` bật `product-general`/`profile-general`), ngân sách M4 **≤ 148/160**
# (`docs/ROADMAP.md` §3g). Vượt 148 ⇒ in thông tin rồi **exit 4**, KHÔNG ghi manifest/checksum
# (không nới ngưỡng). Build kernel tự panic nếu vượt cap 160 (KT-888).
#
# **Không** dùng sha256 làm danh tính build xuyên thư mục (nợ P20 / D2-108A); `SHA256SUMS` chỉ
# là checksum phát hành. Danh tính ảnh là dòng `# build: algo=… inputs=… dirty=…` trong ảnh.
#
# Dùng:
#   bash tools/release-v0.1.0.sh [--build | --no-build] [--target-dir <dir>]
#                                [--image <path>] [--elf <path>] [--fsutil <path>]
#                                [--uigw <path>] [--disk <path>] [--out <dir>]
#
#   --build              ép `cargo build` cả 3 thành phần (kernel image product-desktop,
#                        vifast-fsutil, vifast-uigw) vào `$TD` — nên dùng khi đóng gói chính thức
#   --no-build           không build; thiếu artifact ⇒ lỗi (dùng artifact đã có)
#   --target-dir <dir>   CARGO_TARGET_DIR dùng chung (mặc định `$CARGO_TARGET_DIR` nếu đặt,
#                        else `$OS_SRC/kernel/target`; đường tương đối tính từ `$PWD`)
#   --image/--elf/--fsutil/--uigw/--disk <path>  dùng tệp chỉ định thay vì dò trong `$TD`
#   --out <dir>          thư mục gói (mặc định `artifacts/release-v0.1.0`)
#   -h | --help
#
# Mặc định (không `--build`/`--no-build`): build thành phần nào còn thiếu trong `$TD`.
# ELF: nếu không `--elf`, lấy `termsrv_desktop.elf` mới nhất trong
# `$TD/$TARGET/release/build/vifast-kbin-riscv64-*/out/` (fallback: tìm trong `$TD`).
#
# Exit: 0 = đã chép artifact + ghi `SHA256SUMS` + `docs/releases/v0.1.0.sha256`;
#       1 = lỗi build/công cụ/đọc ghi; 2 = dùng sai/thiếu artifact; 4 = ratchet vượt 148/160.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=../bin/lib/os-root.sh
. "$HERE/../bin/lib/os-root.sh"
os_root_init "$HERE"

TARGET="riscv64gc-unknown-none-elf"
ROOT="$OS_ROOT"
SRC="$OS_SRC"
TD="${CARGO_TARGET_DIR:-$SRC/kernel/target}"
OUT="$ROOT/artifacts/release-v0.1.0"
DOC_SUMS="$ROOT/docs/releases/v0.1.0.sha256"
IMAGE_ARG=""
ELF_ARG=""
FSUTIL_ARG=""
UIGW_ARG=""
DISK_ARG=""
BUILD=0
NO_BUILD=0

usage() {
  cat >&2 <<'EOF'
release-v0.1.0.sh — gói phát hành v0.1.0 (KT-875): artifact + SHA256SUMS + docs/releases/v0.1.0.sha256.

  bash tools/release-v0.1.0.sh [--build | --no-build] [--target-dir <dir>]
                               [--image <path>] [--elf <path>] [--fsutil <path>]
                               [--uigw <path>] [--disk <path>] [--out <dir>]

  --build              ép build kernel image product-desktop + vifast-fsutil + vifast-uigw
  --no-build           không build; thiếu artifact ⇒ lỗi
  --target-dir <dir>   CARGO_TARGET_DIR dùng chung (mặc định kernel/target hoặc $CARGO_TARGET_DIR)
  --image <path>       ảnh vifast-kbin-riscv64 (mặc định $TD/<target>/release/vifast-kbin-riscv64)
  --elf <path>         termsrv_desktop.elf (mặc định tìm mới nhất trong $TD)
  --fsutil <path>      vifast-fsutil (mặc định $TD/release/vifast-fsutil)
  --uigw <path>        vifast-uigw (mặc định $TD/debug/vifast-uigw)
  --disk <path>        đĩa mẫu có sẵn (mặc định tạo mới bằng tools/make-sample-disk.sh)
  --out <dir>          thư mục gói (mặc định <repo>/artifacts/release-v0.1.0)
  -h | --help

Chạy sau T2/nightly/soak xanh trên cây sạch; script KHÔNG commit/tag/push.
Manifest được chép sang docs/releases/v0.1.0.sha256 (tracked) để lead commit.
EOF
}

die() {
  local msg="${1:-lỗi}"
  local rc="${2:-2}"
  echo "release-v0.1.0: $msg" >&2
  exit "$rc"
}

while [ $# -gt 0 ]; do
  case "$1" in
    --build) BUILD=1; shift ;;
    --no-build) NO_BUILD=1; shift ;;
    --target-dir)
      [ $# -ge 2 ] || die "--target-dir cần <dir>"
      TD="$2"
      shift 2
      ;;
    --image)
      [ $# -ge 2 ] || die "--image cần <path>"
      IMAGE_ARG="$2"
      shift 2
      ;;
    --elf)
      [ $# -ge 2 ] || die "--elf cần <path>"
      ELF_ARG="$2"
      shift 2
      ;;
    --fsutil)
      [ $# -ge 2 ] || die "--fsutil cần <path>"
      FSUTIL_ARG="$2"
      shift 2
      ;;
    --uigw)
      [ $# -ge 2 ] || die "--uigw cần <path>"
      UIGW_ARG="$2"
      shift 2
      ;;
    --disk)
      [ $# -ge 2 ] || die "--disk cần <path>"
      DISK_ARG="$2"
      shift 2
      ;;
    --out)
      [ $# -ge 2 ] || die "--out cần <dir>"
      OUT="$2"
      shift 2
      ;;
    -h | --help) usage; exit 0 ;;
    *) die "tham số lạ: $1" ;;
  esac
done

[ "$BUILD" = 1 ] && [ "$NO_BUILD" = 1 ] && die "--build và --no-build loại trừ nhau"
[ -n "$TD" ] || die "--target-dir rỗng"
case "$TD" in
  /*) ;;
  *) TD="$(pwd)/$TD" ;;
esac
[ -n "$OUT" ] || die "--out rỗng"

IMAGE="${IMAGE_ARG:-$TD/$TARGET/release/vifast-kbin-riscv64}"
FSUTIL="${FSUTIL_ARG:-$TD/release/vifast-fsutil}"
UIGW="${UIGW_ARG:-$TD/debug/vifast-uigw}"
ELF="$ELF_ARG"

[ -n "$IMAGE_ARG" ] && [ ! -f "$IMAGE_ARG" ] && die "--image không tồn tại: $IMAGE_ARG"
[ -n "$FSUTIL_ARG" ] && [ ! -x "$FSUTIL_ARG" ] && die "--fsutil không tồn tại/không chạy được: $FSUTIL_ARG"
[ -n "$UIGW_ARG" ] && [ ! -x "$UIGW_ARG" ] && die "--uigw không tồn tại/không chạy được: $UIGW_ARG"
[ -n "$ELF_ARG" ] && [ ! -f "$ELF_ARG" ] && die "--elf không tồn tại: $ELF_ARG"
[ -n "$DISK_ARG" ] && [ ! -f "$DISK_ARG" ] && die "--disk không tồn tại: $DISK_ARG"

mkdir -p "$OUT/web" || die "không tạo được thư mục gói: $OUT" 1
BUILD_LOG="$OUT/build.log"
: >"$BUILD_LOG"

run_build() { # <nhãn> <lệnh cargo…>
  local label="$1"
  shift
  echo "release-v0.1.0: build $label (CARGO_TARGET_DIR=$TD; log=$BUILD_LOG)" >&2
  if ! (cd "$SRC" && CARGO_TARGET_DIR="$TD" "$@") >>"$BUILD_LOG" 2>&1; then
    echo "release-v0.1.0: build $label FAIL — 40 dòng cuối của $BUILD_LOG:" >&2
    tail -n 40 "$BUILD_LOG" >&2 || true
    exit 1
  fi
}

need_image=0
if [ -z "$IMAGE_ARG" ]; then
  [ -f "$IMAGE" ] || need_image=1
  [ "$BUILD" = 1 ] && need_image=1
fi
if [ "$need_image" = 1 ]; then
  [ "$NO_BUILD" = 1 ] && die "không thấy ảnh $IMAGE (--no-build)" 2
  run_build "kernel image product-desktop" cargo build --manifest-path kernel/Cargo.toml \
    -p vifast-kbin-riscv64 --bin vifast-kbin-riscv64 --target "$TARGET" --release \
    --features product-desktop
fi

need_fsutil=0
if [ -z "$FSUTIL_ARG" ]; then
  [ -x "$FSUTIL" ] || need_fsutil=1
  [ "$BUILD" = 1 ] && need_fsutil=1
fi
if [ "$need_fsutil" = 1 ]; then
  [ "$NO_BUILD" = 1 ] && die "không thấy vifast-fsutil: $FSUTIL (--no-build)" 2
  run_build "vifast-fsutil" cargo build --release -p vifast-fsutil
fi

need_uigw=0
if [ -z "$UIGW_ARG" ]; then
  [ -x "$UIGW" ] || need_uigw=1
  [ "$BUILD" = 1 ] && need_uigw=1
fi
if [ "$need_uigw" = 1 ]; then
  [ "$NO_BUILD" = 1 ] && die "không thấy vifast-uigw: $UIGW (--no-build)" 2
  run_build "vifast-uigw" cargo build -p vifast-uigw
fi

[ -f "$IMAGE" ] || die "không thấy ảnh $IMAGE" 2
[ -x "$FSUTIL" ] || die "không thấy vifast-fsutil: $FSUTIL" 2
[ -x "$UIGW" ] || die "không thấy vifast-uigw: $UIGW" 2

newest_file() { # đọc đường dẫn từ stdin, in tệp mtime mới nhất (không phụ thuộc xargs rỗng)
  local p best="" best_t=0 t
  while IFS= read -r p; do
    [ -n "$p" ] || continue
    case "$(uname -s)" in
      Darwin | *BSD) t="$(stat -f '%m' "$p" 2>/dev/null || echo 0)" ;;
      *) t="$(stat -c '%Y' "$p" 2>/dev/null || echo 0)" ;;
    esac
    case "$t" in '' | *[!0-9]*) t=0 ;; esac
    if [ -z "$best" ] || [ "$t" -gt "$best_t" ]; then
      best="$p"
      best_t="$t"
    fi
  done
  [ -n "$best" ] && printf '%s\n' "$best"
}

if [ -z "$ELF" ]; then
  ELF="$(find "$TD/$TARGET/release/build" -type f -name termsrv_desktop.elf 2>/dev/null | newest_file || true)"
  if [ -z "$ELF" ]; then
    ELF="$(find "$TD" -type f -name termsrv_desktop.elf 2>/dev/null | newest_file || true)"
  fi
fi
[ -n "$ELF" ] && [ -f "$ELF" ] ||
  die "không thấy termsrv_desktop.elf trong $TD (truyền --elf <path> hoặc build ảnh product-desktop)" 2

# ---- ratchet ELF: đọc `termsrv_desktop.ratchet` cạnh ELF nếu có; tính lại PT_LOAD bằng python3
PAGES=""
RATCHET_FILE="$(dirname "$ELF")/termsrv_desktop.ratchet"
USED=""
CAP=160
if [ -f "$RATCHET_FILE" ]; then
  line="$(head -n 1 "$RATCHET_FILE" 2>/dev/null | tr -d '[:space:]' || true)"
  case "$line" in
    [0-9]*/[0-9]*)
      USED="${line%/*}"
      CAP="${line#*/}"
      case "$USED" in '' | *[!0-9]*) USED="" ;; esac
      case "$CAP" in '' | *[!0-9]*) CAP=160 ;; esac
      ;;
  esac
fi
if command -v python3 >/dev/null 2>&1; then
  PAGES="$(python3 - "$ELF" <<'PY'
import struct
import sys

data = open(sys.argv[1], "rb").read()
if len(data) < 64 or data[:4] != b"\x7fELF" or data[4] != 2 or data[5] != 1:
    raise SystemExit("không phải ELF64 little-endian")
phoff = struct.unpack_from("<Q", data, 0x20)[0]
phentsize = struct.unpack_from("<H", data, 0x36)[0]
phnum = struct.unpack_from("<H", data, 0x38)[0]
if phentsize < 56 or phoff + phentsize * phnum > len(data):
    raise SystemExit("bảng program header ngoài ELF")
pages = 0
for i in range(phnum):
    off = phoff + i * phentsize
    if struct.unpack_from("<I", data, off)[0] != 1:  # PT_LOAD
        continue
    vaddr = struct.unpack_from("<Q", data, off + 0x10)[0]
    memsz = struct.unpack_from("<Q", data, off + 0x28)[0]
    pages += ((vaddr % 4096) + memsz + 4095) // 4096
print(pages)
PY
)" || die "không tính được PT_LOAD pages cho $ELF" 1
  case "$PAGES" in
    '' | *[!0-9]*) die "không tính được PT_LOAD pages cho $ELF" 1 ;;
  esac
  calc_used=$((PAGES + 7 + 1))
  if [ -n "$USED" ] && [ "$USED" != "$calc_used" ]; then
    echo "release-v0.1.0: CẢNH BÁO ratchet file ($USED) khác tính lại ($calc_used) — dùng tính lại" >&2
  fi
  USED="$calc_used"
elif [ -z "$USED" ]; then
  die "cần python3 để tính PT_LOAD pages (hoặc có $RATCHET_FILE)" 1
fi
[ -n "$USED" ] || die "không xác định được số trang termsrv_desktop.elf" 1
[ "$CAP" = "160" ] ||
  die "ratchet cap=${CAP} (mong 160 cho product-desktop/profile-general) — không phải ảnh sản phẩm?" 4
if [ -n "$PAGES" ]; then
  RATCHET_TXT="used=$USED/$CAP (PT_LOAD=$PAGES + 7 stack + 1 IPC)"
else
  RATCHET_TXT="used=$USED/$CAP (từ $RATCHET_FILE; không tính lại PT_LOAD vì thiếu python3)"
fi
echo "release-v0.1.0: nguồn: image=$IMAGE elf=$ELF fsutil=$FSUTIL uigw=$UIGW"

# ---- chép artifact vào gói (artifacts/ đã gitignore)
cp -f "$IMAGE" "$OUT/vifast-kbin-riscv64" || die "chép ảnh kernel FAIL" 1
cp -f "$ELF" "$OUT/termsrv_desktop.elf" || die "chép termsrv_desktop.elf FAIL" 1
cp -f "$FSUTIL" "$OUT/vifast-fsutil" || die "chép vifast-fsutil FAIL" 1
cp -f "$UIGW" "$OUT/vifast-uigw" || die "chép vifast-uigw FAIL" 1
chmod 0755 "$OUT/vifast-kbin-riscv64" "$OUT/termsrv_desktop.elf" "$OUT/vifast-fsutil" "$OUT/vifast-uigw" ||
  die "chmod binary FAIL" 1
for web_file in index.html app.js proto.js; do
  web_src="$SRC/tools/vifast-uigw/web/$web_file"
  [ -f "$web_src" ] || die "thiếu Web asset: $web_src" 2
  cp -f "$web_src" "$OUT/web/$web_file" || die "chép Web asset FAIL: $web_file" 1
done

if [ -n "$DISK_ARG" ]; then
  cp -f "$DISK_ARG" "$OUT/sample-disk.img" || die "chép đĩa mẫu FAIL: $DISK_ARG" 1
  echo "release-v0.1.0: đĩa mẫu chép từ $DISK_ARG" >&2
else
  bash "$SRC/tools/make-sample-disk.sh" --out "$OUT/sample-disk.img" --fsutil "$FSUTIL" --force >&2 ||
    die "tools/make-sample-disk.sh FAIL" 1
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

# Thứ tự dòng = thứ tự đường dẫn LC_ALL=C (manifest tất định).
FILES="sample-disk.img termsrv_desktop.elf vifast-fsutil vifast-kbin-riscv64 vifast-uigw web/app.js web/index.html web/proto.js"
SUMS_TMP="$OUT/SHA256SUMS.tmp"
: >"$SUMS_TMP"
for rel in $FILES; do
  [ -f "$OUT/$rel" ] || die "thiếu artifact: $OUT/$rel" 1
  sha="$(sha256_of "$OUT/$rel")" || die "không tính được sha256: $OUT/$rel" 1
  size="$(wc -c <"$OUT/$rel" | tr -d ' ')"
  printf '%s  %s\n' "$sha" "$rel" >>"$SUMS_TMP"
  printf 'artifact %-24s size=%-10s sha256=%s\n' "$rel" "$size" "$sha"
done

ident="$(LC_ALL=C grep -a -m1 '^# build: ' "$IMAGE" 2>/dev/null || true)"
echo "release-v0.1.0: image identity: ${ident:-<không thấy dòng '# build:'>}"
case "$ident" in
  *dirty=1*) echo "release-v0.1.0: CẢNH BÁO ảnh khai dirty=1 — không nên dùng cho phát hành (xem cổng cuối)" >&2 ;;
esac

if [ "$USED" -gt 148 ]; then
  rm -f "$SUMS_TMP"
  echo "release-v0.1.0: ratchet: termsrv_desktop.elf $RATCHET_TXT — VƯỢT ngân sách M4 ≤148/160" >&2
  echo "release-v0.1.0: KHÔNG ghi SHA256SUMS/docs/releases/v0.1.0.sha256; giảm trang ELF rồi chạy lại (không nới ngưỡng)." >&2
  exit 4
fi

mv -f "$SUMS_TMP" "$OUT/SHA256SUMS" || die "ghi $OUT/SHA256SUMS FAIL" 1
mkdir -p "$(dirname "$DOC_SUMS")" || die "không tạo được thư mục $(dirname "$DOC_SUMS")" 1
git_head="$(git -C "$ROOT" rev-parse HEAD 2>/dev/null || true)"
dirty="$(git -C "$ROOT" status --porcelain 2>/dev/null | wc -l | tr -d ' ' || true)"
cp -f "$OUT/SHA256SUMS" "$DOC_SUMS" || die "chép manifest sang $DOC_SUMS FAIL" 1

echo "release-v0.1.0: ratchet: termsrv_desktop.elf $RATCHET_TXT — M4 ≤148/160: OK"
echo "release-v0.1.0: manifest: $OUT/SHA256SUMS -> $DOC_SUMS"
echo "release-v0.1.0: verify: (cd \"$OUT\" && shasum -a 256 -c SHA256SUMS)  # hoặc: sha256sum -c SHA256SUMS"
echo "release-v0.1.0: git HEAD=${git_head:-unknown} dirty_files=${dirty:-?} — không commit/tag/push; lead điền commit/tag + T2/nightly/soak vào docs/releases/v0.1.0.md"
