#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **KT-859** (`ADR-877-04`, `D2-387`) — launcher sản phẩm `ui desktop` theo đường **guest-direct**:
# QEMU `product-desktop` (GPU + bàn phím + blk + net + RNG) + host **tĩnh** `vifast-uigw static`.
# Trình duyệt nối thẳng WS của guest qua hostfwd loopback (`ws://127.0.0.1:<ws-port>/ws?role=…`)
# — guest `ws_guest` là authority duy nhất (Gateway/Policy/Audit/Lease/Confirm).
#
# Host tĩnh chỉ phục vụ `/`, `/app.js`, `/proto.js`, `/config.js` (endpoint do launcher cấp):
# **không** `/ws`, **không** giữ cây/lease/snapshot, **không** nối serial/console, **không** chạy
# workspace/relay. Đường parse console/relay chỉ còn là công cụ dev ngoài đường sản phẩm
# (`test/boot/desktop-sync.sh` — cấm trong ảnh/đóng gói, KT-881).
#
# Dùng:
#   ./bin/vifast ui desktop [--disk <path>] [--display gtk|sdl|vnc|none] [--web-port 8787]
#                           [--ws-port <p>] [--web-role remote|agent] [--web-id <n>]
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=../bin/lib/os-root.sh
. "$HERE/../bin/lib/os-root.sh"
os_root_init "$HERE"

usage() {
  cat >&2 <<'EOF'
uigw-desktop — KT-859: QEMU product-desktop + host tĩnh; Web nối WS guest-direct (loopback).

  ./bin/vifast ui desktop [--disk <path>] [--display gtk|sdl|vnc|none] [--web-port 8787]
                          [--ws-port <p>] [--web-role remote|agent] [--web-id <n>]

  --disk <path>        đĩa raw bền (mặc định ./os-desktop.img; seed hello.txt nếu mới)
  --display <type>     display QEMU: gtk|sdl|vnc|none (mặc định: gtk nếu có, else none)
  --web-port <p>       cổng host tĩnh Web UI (mặc định 8787; chỉ loopback)
  --ws-port <p>        cổng hostfwd 127.0.0.1 → guest:8080 (mặc định tự chọn cổng trống)
  --web-role <role>    vai WS guest của Web: remote|agent (mặc định agent; KHÔNG nhận local)
  --web-id <n>         id actor WS guest (mặc định 2; >0)
  --build              ép build lại image/host tool
  --no-seed            không seed đĩa mới
  -h|--help
EOF
}

die() { echo "uigw-desktop: $*" >&2; exit 1; }

pick_port() {
  python3 - <<'PY'
import socket
s=socket.socket(); s.bind(('127.0.0.1',0)); print(s.getsockname()[1]); s.close()
PY
}

find_qemu() {
  command -v qemu-system-riscv64 2>/dev/null || true
}

find_opensbi() {
  if [ -n "${OPENSBI:-}" ] && [ -f "${OPENSBI}" ]; then echo "$OPENSBI"; return 0; fi
  for c in \
    /opt/homebrew/share/qemu/opensbi-riscv64-generic-fw_dynamic.bin \
    /usr/share/qemu/opensbi-riscv64-generic-fw_dynamic.bin \
    /usr/local/share/qemu/opensbi-riscv64-generic-fw_dynamic.bin; do
    [ -f "$c" ] && { echo "$c"; return 0; }
  done
  return 1
}

DISK="$OS_SRC/os-desktop.img"
DISPLAY=""
WEB_PORT=8787
WS_PORT=""
WEB_ROLE="agent"
WEB_ID=2
FORCE_BUILD=0
NO_SEED=0

while [ $# -gt 0 ]; do
  case "$1" in
    --disk) [ $# -ge 2 ] || die "--disk cần <path>"; DISK="$2"; shift 2 ;;
    --display) [ $# -ge 2 ] || die "--display cần <type>"; DISPLAY="$2"; shift 2 ;;
    --web-port) [ $# -ge 2 ] || die "--web-port cần <p>"; WEB_PORT="$2"; shift 2 ;;
    --ws-port) [ $# -ge 2 ] || die "--ws-port cần <p>"; WS_PORT="$2"; shift 2 ;;
    --web-role) [ $# -ge 2 ] || die "--web-role cần remote|agent"; WEB_ROLE="$2"; shift 2 ;;
    --web-id) [ $# -ge 2 ] || die "--web-id cần <n>"; WEB_ID="$2"; shift 2 ;;
    --build) FORCE_BUILD=1; shift ;;
    --no-seed) NO_SEED=1; shift ;;
    -h|--help) usage; exit 0 ;;
    *) die "tham số lạ: $1" ;;
  esac
done

case "$WEB_PORT" in ''|*[!0-9]*) die "--web-port phải là số 1..65535" ;; esac
[ "$WEB_PORT" -ge 1 ] && [ "$WEB_PORT" -le 65535 ] || die "--web-port phải là số 1..65535"
case "$WS_PORT" in
  '') WS_PORT="$(pick_port)" ;;
  *[!0-9]*) die "--ws-port phải là số 1..65535" ;;
esac
[ "$WS_PORT" -ge 1 ] && [ "$WS_PORT" -le 65535 ] || die "--ws-port phải là số 1..65535"
case "$WEB_ROLE" in
  remote|agent) ;;
  local) die "--web-role local bị cấm: Web không bao giờ là Local" ;;
  *) die "--web-role phải là remote|agent (nhận: '$WEB_ROLE')" ;;
esac
case "$WEB_ID" in ''|*[!0-9]*) die "--web-id phải là số dương" ;; esac
[ "$WEB_ID" -ge 1 ] || die "--web-id phải là số dương"

QEMU="$(find_qemu)"
[ -n "$QEMU" ] || die "không có qemu-system-riscv64"
SBI="$(find_opensbi || true)"
[ -n "${SBI:-}" ] || die "không thấy OpenSBI fw_dynamic (đặt OPENSBI=...)"

TARGET="riscv64gc-unknown-none-elf"
TD="${CARGO_TARGET_DIR:-$OS_SRC/kernel/target}"
IMAGE="$TD/$TARGET/release/vifast-kbin-riscv64"
FSUTIL="$TD/release/vifast-fsutil"
# `vifast-uigw` là member workspace gốc ⇒ binary nằm trong `$TD/debug` (cùng khuôn harness
# `desktop-*.sh`), không phải `tools/vifast-uigw/target` (đường cũ trước khi vào workspace).
UIGW_BIN="$TD/debug/vifast-uigw"
BIND="127.0.0.1:${WEB_PORT}"
WS_URL="ws://127.0.0.1:${WS_PORT}/ws?role=${WEB_ROLE}&id=${WEB_ID}"

# Build image + fsutil + uigw host tool.
if [ "$FORCE_BUILD" = 1 ] || [ ! -f "$IMAGE" ]; then
  (cd "$OS_SRC/kernel" && cargo build -p vifast-kbin-riscv64 --target "$TARGET" --release --features product-desktop)
fi
if [ "$FORCE_BUILD" = 1 ] || [ ! -x "$FSUTIL" ]; then
  (cd "$OS_SRC" && CARGO_TARGET_DIR="$TD" cargo build --release -p vifast-fsutil)
fi
if [ "$FORCE_BUILD" = 1 ] || [ ! -x "$UIGW_BIN" ]; then
  (cd "$OS_SRC" && CARGO_TARGET_DIR="$TD" cargo build -p vifast-uigw)
fi

# Seed disk nếu chưa có.
if [ ! -f "$DISK" ] && [ "$NO_SEED" = 0 ]; then
  mkdir -p "$(dirname "$DISK")"
  TMPHELLO="$(mktemp "${TMPDIR:-/tmp}/vf-desk-hello.XXXXXX")"
  printf 'ViFast desktop\n' >"$TMPHELLO"
  dd if=/dev/zero of="$DISK" bs=1024 count=4096 >/dev/null 2>&1
  "$FSUTIL" mkfs "$DISK" >/dev/null
  "$FSUTIL" put-file "$DISK" /hello.txt "$TMPHELLO" >/dev/null
  rm -f "$TMPHELLO"
  echo "uigw-desktop: seeded disk $DISK" >&2
fi
[ -f "$DISK" ] || die "không có disk: $DISK"

LOGDIR="${VIFAST_OS_LOG_DIR:-${TMPDIR:-/tmp}/vifast-uigw-desktop}"
mkdir -p "$LOGDIR"
QEMU_LOG="$LOGDIR/qemu.desktop.log"
STATIC_LOG="$LOGDIR/static.desktop.log"

QEMU_PID=""
STATIC_PID=""
cleanup() {
  local rc=$?
  if [ -n "${STATIC_PID:-}" ] && kill -0 "$STATIC_PID" 2>/dev/null; then kill "$STATIC_PID" 2>/dev/null || true; fi
  if [ -n "${QEMU_PID:-}" ] && kill -0 "$QEMU_PID" 2>/dev/null; then kill "$QEMU_PID" 2>/dev/null || true; fi
  wait "${STATIC_PID:-}" 2>/dev/null || true
  wait "${QEMU_PID:-}" 2>/dev/null || true
  exit "$rc"
}
trap cleanup EXIT INT TERM

# Chọn display.
DISPLAY_ARGS=()
case "${DISPLAY:-}" in
  ""|"gtk")
    if [ "${DISPLAY:-}" = "gtk" ] || [ "$(uname -s)" = "Darwin" ]; then
      # macOS: cocoa hay default; Linux: gtk. Để QEMU tự chọn nếu không chỉ định.
      if [ "$(uname -s)" = "Darwin" ] && [ -z "${DISPLAY:-}" ]; then
        DISPLAY_ARGS=(-display cocoa)
      elif [ -n "${DISPLAY:-}" ]; then
        DISPLAY_ARGS=(-display "$DISPLAY")
      else
        DISPLAY_ARGS=(-display gtk)
      fi
    else
      DISPLAY_ARGS=(-display gtk)
    fi
    ;;
  none) DISPLAY_ARGS=(-display none) ;;
  vnc) DISPLAY_ARGS=(-display vnc=:0) ;;
  sdl|cocoa) DISPLAY_ARGS=(-display "$DISPLAY") ;;
  *) DISPLAY_ARGS=(-display "$DISPLAY") ;;
esac

# QEMU: hostfwd loopback 127.0.0.1:$WS_PORT → guest:8080 (WS guest trong ảnh). Không serial/console.
"$QEMU" -machine virt,aia=none,aclint=on -bios "$SBI" \
  -kernel "$IMAGE" -cpu rv64 -m 128M -smp 1 -no-reboot \
  -drive "file=$DISK,if=none,id=d0,format=raw" \
  -device virtio-blk-pci,drive=d0 \
  -netdev "user,id=n0,hostfwd=tcp:127.0.0.1:${WS_PORT}-:8080" \
  -device virtio-net-pci,netdev=n0 \
  -device virtio-gpu-pci -device virtio-rng-pci -device virtio-keyboard-pci \
  "${DISPLAY_ARGS[@]}" \
  -serial none \
  -monitor none \
  >"$QEMU_LOG" 2>&1 &
QEMU_PID=$!

# Host tĩnh: chỉ `/`, `/app.js`, `/proto.js`, `/config.js`; KHÔNG `/ws`, không state/relay.
: >"$STATIC_LOG"
"$UIGW_BIN" static --bind "$BIND" --ws-url "$WS_URL" >>"$STATIC_LOG" 2>&1 &
STATIC_PID=$!
ready=0
waited=0
while [ "$waited" -lt 150 ]; do
  if ! kill -0 "$STATIC_PID" 2>/dev/null; then
    cat "$STATIC_LOG" >&2 2>/dev/null || true
    die "host tĩnh thoát khi khởi động (bind $BIND? xem $STATIC_LOG)"
  fi
  if LC_ALL=C grep -aq 'static: http://' "$STATIC_LOG" 2>/dev/null; then
    ready=1
    break
  fi
  sleep 0.1
  waited=$((waited + 1))
done
[ "$ready" = 1 ] || die "host tĩnh không lên sau ~15 s (xem $STATIC_LOG)"

echo "uigw-desktop: web http://${BIND}/" >&2
echo "uigw-desktop: guest ws ${WS_URL} (hostfwd 127.0.0.1:${WS_PORT} → guest:8080)" >&2
echo "uigw-desktop: host tĩnh (không state/relay; endpoint qua /config.js)" >&2
echo "uigw-desktop: disk $DISK" >&2
echo "uigw-desktop: logs $LOGDIR" >&2
echo "http://${BIND}/"

# Giữ tiến trình cho tới khi QEMU thoát hoặc người dùng Ctrl+C.
wait "$QEMU_PID" 2>/dev/null || true
