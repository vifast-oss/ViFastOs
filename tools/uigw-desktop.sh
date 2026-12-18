#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **KT-831** (D2-373 / U3-4): launcher desktop đồ hoạ + Headless UI Gateway thật.
# QEMU product-desktop (GPU+bàn phím+blk) + vifast-uigw hub --desktop-relay (WS <-> serial COBS).
# Guest là authority (Gateway/Policy/Audit); hub chỉ là relay.
#
# Dùng:
#   ./bin/vifast ui desktop [--disk <path>] [--display gtk|sdl|vnc|none] [--web-port 8787]
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=../bin/lib/os-root.sh
. "$HERE/../bin/lib/os-root.sh"
os_root_init "$HERE"

usage() {
  cat >&2 <<'EOF'
uigw-desktop — KT-831 (D2-373 U3-4): QEMU product-desktop + vifast-uigw hub --desktop-relay.

  ./bin/vifast ui desktop [--disk <path>] [--display gtk|sdl|vnc|none] [--web-port 8787]

  --disk <path>     đĩa raw bền (mặc định ./os-desktop.img; seed hello.txt nếu mới)
  --display <type>  display QEMU: gtk|sdl|vnc|none (mặc định: gtk nếu có, else none)
  --web-port <p>    cổng Web UI của hub/relay (mặc định 8787)
  --serial-port <p> cổng TCP serial QEMU (mặc định tự chọn)
  --build           ép build lại image/host tool
  --no-seed         không seed đĩa mới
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
SERIAL_PORT=""
FORCE_BUILD=0
NO_SEED=0

while [ $# -gt 0 ]; do
  case "$1" in
    --disk) [ $# -ge 2 ] || die "--disk cần <path>"; DISK="$2"; shift 2 ;;
    --display) [ $# -ge 2 ] || die "--display cần <type>"; DISPLAY="$2"; shift 2 ;;
    --web-port) [ $# -ge 2 ] || die "--web-port cần <p>"; WEB_PORT="$2"; shift 2 ;;
    --serial-port) [ $# -ge 2 ] || die "--serial-port cần <p>"; SERIAL_PORT="$2"; shift 2 ;;
    --build) FORCE_BUILD=1; shift ;;
    --no-seed) NO_SEED=1; shift ;;
    -h|--help) usage; exit 0 ;;
    *) die "tham số lạ: $1" ;;
  esac
done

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

[ -n "$SERIAL_PORT" ] || SERIAL_PORT="$(pick_port)"
BIND="127.0.0.1:${WEB_PORT}"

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
HUB_LOG="$LOGDIR/hub.desktop.log"
SERIAL_LOG="$LOGDIR/serial.desktop.log"

QEMU_PID=""
HUB_PID=""
cleanup() {
  local rc=$?
  if [ -n "${HUB_PID:-}" ] && kill -0 "$HUB_PID" 2>/dev/null; then kill "$HUB_PID" 2>/dev/null || true; fi
  if [ -n "${QEMU_PID:-}" ] && kill -0 "$QEMU_PID" 2>/dev/null; then kill "$QEMU_PID" 2>/dev/null || true; fi
  wait "${HUB_PID:-}" 2>/dev/null || true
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

# Start QEMU (serial tcp server để relay kết nối). `wait=on`: QEMU chờ đúng 1 client
# (relay hub) rồi mới chạy; **không** probe-connect cổng serial để tránh chiếm suất client duy nhất.
"$QEMU" -machine virt,aia=none,aclint=on -bios "$SBI" \
  -kernel "$IMAGE" -cpu rv64 -m 128M -smp 1 -no-reboot \
  -drive "file=$DISK,if=none,id=d0,format=raw" \
  -device virtio-blk-pci,drive=d0 \
  -netdev user,id=n0 -device virtio-net-pci,netdev=n0 \
  -device virtio-gpu-pci -device virtio-keyboard-pci \
  "${DISPLAY_ARGS[@]}" \
  -serial "tcp:127.0.0.1:${SERIAL_PORT},server=on,wait=on" \
  -monitor none \
  >"$QEMU_LOG" 2>&1 &
QEMU_PID=$!

# **`KT-852`** — chờ/retry relay hub tới ~15 s (cùng khuôn `start_hub` của 4 harness desktop,
# `KT-849`): QEMU `server=on,wait=on` chỉ nhận 1 client; hub có thể thoát khi chardev chưa listen
# (Connection refused) dưới tải ⇒ chạy lại **chính hub**, mỗi lần chỉ một hub, và chờ dòng
# readiness `desktop-relay: http://…` trong log thay vì đoán bằng `sleep`/probe.
: >"$HUB_LOG"
start_hub() {
  local tries=0 waited=0 i
  while [ "$waited" -lt 150 ]; do
    tries=$((tries + 1))
    "$UIGW_BIN" hub --desktop-relay --bind "$BIND" --serial "tcp:127.0.0.1:${SERIAL_PORT}" \
      --log "$SERIAL_LOG" >>"$HUB_LOG" 2>&1 &
    HUB_PID=$!
    i=0
    while [ "$waited" -lt 150 ] && [ "$i" -lt 50 ]; do
      if LC_ALL=C grep -aq 'desktop-relay: http://' "$HUB_LOG" 2>/dev/null; then
        echo "uigw-desktop: relay hub sẵn sàng sau $tries lần thử (retry=$((tries - 1)))" >&2
        return 0
      fi
      if ! kill -0 "$HUB_PID" 2>/dev/null; then
        break
      fi
      sleep 0.1
      waited=$((waited + 1))
      i=$((i + 1))
    done
    if kill -0 "$HUB_PID" 2>/dev/null; then
      kill -TERM "$HUB_PID" 2>/dev/null || true
    fi
    wait "$HUB_PID" 2>/dev/null || true
    HUB_PID=""
    if [ "$waited" -lt 150 ]; then
      echo "uigw-desktop: relay hub lần $tries chưa lên (xem $HUB_LOG) — thử lại" >&2
      # Hub chết ngay (chardev chưa listen) ⇒ vòng trong thoát trước khi tăng `waited`;
      # vẫn tính ~0,1 s cho lượt này để hạn ~15 s luôn có hiệu lực (không lặp vô hạn).
      waited=$((waited + 1))
    fi
    sleep 0.1
  done
  return 1
}
start_hub || die "relay hub không lên sau ~15 s (xem $HUB_LOG)"

echo "uigw-desktop: web http://${BIND}/" >&2
echo "uigw-desktop: serial tcp:127.0.0.1:${SERIAL_PORT}" >&2
echo "uigw-desktop: disk $DISK" >&2
echo "uigw-desktop: logs $LOGDIR" >&2
echo "http://${BIND}/"

# Giữ tiến trình cho tới khi QEMU thoát hoặc người dùng Ctrl+C.
wait "$QEMU_PID" 2>/dev/null || true
