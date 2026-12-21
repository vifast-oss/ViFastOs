#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **KT-859** (`ADR-877-04`, `D2-387`) — launcher sản phẩm `ui desktop` theo đường **guest-direct**:
# QEMU `product-desktop` (GPU + bàn phím + blk + net + RNG) + host **tĩnh** `vifast-uigw static`.
# Trình duyệt nối thẳng WS của guest qua hostfwd loopback (`ws://127.0.0.1:<ws-port>/ws`, không
# query) — guest `ws_guest` là authority duy nhất (Gateway/Policy/Audit/Lease/Confirm).
# **KT-865b**: token do Local pairing trong guest cấp (native `Alt+P` Agent, `Alt+O` Remote-ro,
# `Alt+T` Remote-ro ngắn hạn, `Alt+R` thu hồi) và người dùng nhập vào Web; Web gửi token qua
# `Sec-WebSocket-Protocol: vifast-ui, vifast-token.<token>` (không URL/query/storage).
#
# **KT-875** (v0.1-20): serial của guest được ghi ra **tệp log** `$LOGDIR/serial.desktop.log`
# (QEMU `-serial file:...`, vẫn `-monitor none`) để người dùng đọc token Local do `Alt+P/O/T`
# in ra rồi tự dán vào Web. Launcher **không** parse/relay token/serial vào Web/host tĩnh/relay
# (chỉ tệp log cục bộ + người đọc). Build kernel image + fsutil + `vifast-uigw` dùng **cùng**
# `CARGO_TARGET_DIR` (`$TD`) để `$IMAGE`/`$FSUTIL`/`$UIGW_BIN` khớp nhau. Đĩa mới seed bằng
# `tools/make-sample-disk.sh` (`/hello.txt` = `ViFast desktop\n`, `/notes.txt` = `notes`).
#
# Host tĩnh chỉ phục vụ `/`, `/app.js`, `/proto.js`, `/config.js` (endpoint do launcher cấp):
# **không** `/ws`, **không** giữ cây/lease/snapshot, **không** nối serial/console, **không** chạy
# workspace/relay. Đường parse console/relay chỉ còn là công cụ dev ngoài đường sản phẩm
# (`test/boot/desktop-sync.sh` — cấm trong ảnh/đóng gói, KT-881).
#
# Dùng:
#   ./bin/vifast ui desktop [--disk <path>] [--display gtk|sdl|vnc|cocoa|none]
#                           [--web-port 8787] [--ws-port <p>] [--build] [--no-seed]
set -euo pipefail
#
# **KT-902** — log của launcher chứa token Local plaintext một lần; mọi tệp do launcher tạo
# (LOGDIR mới, serial/qemu/static log) phải chỉ chủ sở hữu đọc. `umask 077` tạo mới 0600/0700;
# các tệp cũ được `chmod 600` ngay trước khi mở lại (xem dưới).
umask 077

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=../bin/lib/os-root.sh
. "$HERE/../bin/lib/os-root.sh"
os_root_init "$HERE"

usage() {
  cat >&2 <<'EOF'
uigw-desktop — KT-859/875: QEMU product-desktop + host tĩnh; Web nối WS guest-direct (loopback).

  ./bin/vifast ui desktop [--disk <path>] [--display gtk|sdl|vnc|cocoa|none]
                          [--web-port 8787] [--ws-port <p>] [--build] [--no-seed]

  --disk <path>        đĩa raw bền (mặc định ./os-desktop.img; đĩa mới seed /hello.txt +
                       /notes.txt bằng tools/make-sample-disk.sh)
  --display <type>     display QEMU: gtk|sdl|vnc|cocoa|none (mặc định: cocoa trên macOS,
                       gtk trên Linux; none = headless — không có ghế Local để bấm Alt+P/O/T)
  --web-port <p>       cổng host tĩnh Web UI (mặc định 8787; chỉ loopback)
  --ws-port <p>        cổng hostfwd 127.0.0.1 → guest:8080 (mặc định tự chọn cổng trống)
  --build              ép build lại kernel image + vifast-fsutil + vifast-uigw (cùng $TD)
  --no-seed            không tạo/seed đĩa mới (thiếu đĩa ⇒ lỗi)
  -h|--help

  Token Local: trên ghế native bấm Alt+P (Agent) | Alt+O (Remote) | Alt+T (Remote ngắn) |
  Alt+R (thu hồi); đọc dòng "# [LOCAL] pair mint ... token=vf1_..." trong tệp serial log
  $VIFAST_OS_LOG_DIR/serial.desktop.log (mặc định $TMPDIR/vifast-uigw-desktop; quyền 0600,
  thư mục mới 0700 — KT-902) rồi dán token vào ô Token của Web. Launcher chỉ ghi serial ra
  tệp log; không parse/relay token.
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
FORCE_BUILD=0
NO_SEED=0

while [ $# -gt 0 ]; do
  case "$1" in
    --disk) [ $# -ge 2 ] || die "--disk cần <path>"; DISK="$2"; shift 2 ;;
    --display) [ $# -ge 2 ] || die "--display cần <type>"; DISPLAY="$2"; shift 2 ;;
    --web-port) [ $# -ge 2 ] || die "--web-port cần <p>"; WEB_PORT="$2"; shift 2 ;;
    --ws-port) [ $# -ge 2 ] || die "--ws-port cần <p>"; WS_PORT="$2"; shift 2 ;;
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
QEMU="$(find_qemu)"
[ -n "$QEMU" ] || die "không có qemu-system-riscv64"
SBI="$(find_opensbi || true)"
[ -n "${SBI:-}" ] || die "không thấy OpenSBI fw_dynamic (đặt OPENSBI=...)"

TARGET="riscv64gc-unknown-none-elf"
TD="${CARGO_TARGET_DIR:-$OS_SRC/kernel/target}"
case "$TD" in
  /*) ;;
  *) TD="$(pwd)/$TD" ;;
esac
IMAGE="$TD/$TARGET/release/vifast-kbin-riscv64"
FSUTIL="$TD/release/vifast-fsutil"
# `vifast-uigw` là member workspace gốc ⇒ binary nằm trong `$TD/debug` (cùng khuôn harness
# `desktop-*.sh`), không phải `tools/vifast-uigw/target` (đường cũ trước khi vào workspace).
UIGW_BIN="$TD/debug/vifast-uigw"
BIND="127.0.0.1:${WEB_PORT}"
WS_URL="ws://127.0.0.1:${WS_PORT}/ws"

# Thư mục log (tạo trước khi build để đường dẫn serial log/qemu/static hiện diện suốt phiên).
LOGDIR="${VIFAST_OS_LOG_DIR:-${TMPDIR:-/tmp}/vifast-uigw-desktop}"
mkdir -p "$LOGDIR" || die "không tạo được LOGDIR=$LOGDIR"
SERIAL_LOG="$LOGDIR/serial.desktop.log"
QEMU_LOG="$LOGDIR/qemu.desktop.log"
STATIC_LOG="$LOGDIR/static.desktop.log"

# Build image + fsutil + uigw host tool — **cùng** CARGO_TARGET_DIR=$TD (absolute) để
# $IMAGE/$FSUTIL/$UIGW_BIN khớp nhau (trước KT-875 kernel build không truyền TD ⇒ lệch đường).
if [ "$FORCE_BUILD" = 1 ] || [ ! -f "$IMAGE" ]; then
  (cd "$OS_SRC" && CARGO_TARGET_DIR="$TD" cargo build --manifest-path kernel/Cargo.toml \
    -p vifast-kbin-riscv64 --bin vifast-kbin-riscv64 --target "$TARGET" --release \
    --features product-desktop) || die "build kernel image FAIL (TD=$TD)"
fi
if [ "$FORCE_BUILD" = 1 ] || [ ! -x "$FSUTIL" ]; then
  (cd "$OS_SRC" && CARGO_TARGET_DIR="$TD" cargo build --release -p vifast-fsutil) ||
    die "build vifast-fsutil FAIL (TD=$TD)"
fi
if [ "$FORCE_BUILD" = 1 ] || [ ! -x "$UIGW_BIN" ]; then
  (cd "$OS_SRC" && CARGO_TARGET_DIR="$TD" cargo build -p vifast-uigw) ||
    die "build host tool FAIL (TD=$TD)"
fi
[ -f "$IMAGE" ] || die "không thấy ảnh $IMAGE sau build (kiểm CARGO_TARGET_DIR=$TD)"
[ -x "$FSUTIL" ] || die "không thấy vifast-fsutil: $FSUTIL (TD=$TD)"
[ -x "$UIGW_BIN" ] || die "không thấy vifast-uigw: $UIGW_BIN (TD=$TD)"

# Seed đĩa mẫu nếu chưa có (cùng helper/seed với gói phát hành).
if [ ! -f "$DISK" ] && [ "$NO_SEED" = 0 ]; then
  mkdir -p "$(dirname "$DISK")"
  bash "$HERE/make-sample-disk.sh" --out "$DISK" --fsutil "$FSUTIL" >&2 ||
    die "seed đĩa mẫu FAIL: $DISK"
fi
[ -f "$DISK" ] || die "không có disk: $DISK"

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

# QEMU: hostfwd loopback 127.0.0.1:$WS_PORT → guest:8080 (WS guest trong ảnh). Serial guest chỉ
# ghi ra tệp log cục bộ (người dùng đọc token Local thủ công; KHÔNG nối vào Web/host tĩnh/relay);
# vẫn -monitor none. Tệp mới mỗi lần chạy (xoá/tạo trước khi QEMU mở); quyền 0600 (KT-902).
: >"$SERIAL_LOG"
chmod 600 "$SERIAL_LOG"
echo "uigw-desktop: serial log $SERIAL_LOG (ghi khi QEMU chạy; mỗi lần chạy tạo tệp mới)" >&2
: >"$QEMU_LOG"
chmod 600 "$QEMU_LOG"
"$QEMU" -machine virt,aia=none,aclint=on -bios "$SBI" \
  -kernel "$IMAGE" -cpu rv64 -m 128M -smp 1 -no-reboot \
  -drive "file=$DISK,if=none,id=d0,format=raw" \
  -device virtio-blk-pci,drive=d0 \
  -netdev "user,id=n0,hostfwd=tcp:127.0.0.1:${WS_PORT}-:8080" \
  -device virtio-net-pci,netdev=n0 \
  -device virtio-gpu-pci -device virtio-rng-pci -device virtio-keyboard-pci \
  "${DISPLAY_ARGS[@]}" \
  -serial "file:$SERIAL_LOG" \
  -monitor none \
  >"$QEMU_LOG" 2>&1 &
QEMU_PID=$!

# Host tĩnh: chỉ `/`, `/app.js`, `/proto.js`, `/config.js`; KHÔNG `/ws`, không state/relay.
: >"$STATIC_LOG"
chmod 600 "$STATIC_LOG"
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
echo "uigw-desktop: guest ws ${WS_URL} (hostfwd 127.0.0.1:${WS_PORT} → guest:8080; token qua subprotocol)" >&2
echo "uigw-desktop: host tĩnh (không state/relay; endpoint qua /config.js)" >&2
echo "uigw-desktop: disk $DISK" >&2
echo "uigw-desktop: logs $LOGDIR" >&2
echo "uigw-desktop: serial log $SERIAL_LOG (đọc token Local tại đây)" >&2
echo "uigw-desktop: token: trên ghế native bấm Alt+P (Agent) | Alt+O (Remote) | Alt+T (Remote ngắn) | Alt+R (thu hồi)" >&2
echo "uigw-desktop: rồi mở $SERIAL_LOG, chép dòng '# [LOCAL] pair mint ... token=vf1_...' vào ô Token của Web;" >&2
echo "uigw-desktop: launcher chỉ ghi serial ra tệp log (không parse/relay token; -monitor none; --display none không có ghế Local)." >&2
echo "http://${BIND}/"

# Giữ tiến trình cho tới khi QEMU thoát hoặc người dùng Ctrl+C.
wait "$QEMU_PID" 2>/dev/null || true
