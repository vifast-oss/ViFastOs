#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **KT-902** — hồi quy quyền log của launcher `tools/uigw-desktop.sh`:
# - thư mục log MỚI tạo phải 0700;
# - `serial.desktop.log` / `qemu.desktop.log` / `static.desktop.log` phải 0600, kể cả khi
#   tệp cũ để lại quyền 0644 (token Local plaintext chỉ chủ sở hữu đọc được).
# Không cần QEMU/OpenSBI/ảnh thật: thay QEMU + host tĩnh bằng stub, ảnh/fsutil/đĩa là tệp giả.
set -euo pipefail

ROOT="${1:-$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)}"
LAUNCHER="$ROOT/tools/uigw-desktop.sh"
T="$(mktemp -d "${TMPDIR:-/tmp}/kt902-launcher-perms.XXXXXX")"
trap 'rm -rf "$T"' EXIT

fail() { echo "kt902-perms: FAIL: $*" >&2; exit 1; }
mode() {
  if stat -f '%Lp' "$1" >/dev/null 2>&1; then
    stat -f '%Lp' "$1"
  else
    stat -c '%a' "$1"
  fi
}
pick_port() {
  python3 - <<'PY'
import socket
s = socket.socket(); s.bind(('127.0.0.1', 0)); print(s.getsockname()[1]); s.close()
PY
}

mkdir -p "$T/bin" "$T/target/riscv64gc-unknown-none-elf/release" "$T/target/release" "$T/target/debug"
cat > "$T/bin/qemu-system-riscv64" <<'EOF'
#!/bin/sh
sleep 0.2
exit 0
EOF
cat > "$T/target/debug/vifast-uigw" <<'EOF'
#!/bin/sh
echo "static: http://$3/ (fake)" >&2
sleep 5
EOF
chmod +x "$T/bin/qemu-system-riscv64" "$T/target/debug/vifast-uigw"
printf 'fake-image' > "$T/target/riscv64gc-unknown-none-elf/release/vifast-kbin-riscv64"
printf '#!/bin/sh\nexit 0\n' > "$T/target/release/vifast-fsutil"
chmod +x "$T/target/release/vifast-fsutil"
printf 'fake-sbi' > "$T/sbi.bin"
printf 'fake-disk' > "$T/disk.img"

run_launcher() {
  local logdir="$1" port="$2"
  PATH="$T/bin:$PATH" OPENSBI="$T/sbi.bin" CARGO_TARGET_DIR="$T/target" \
    VIFAST_OS_LOG_DIR="$logdir" bash "$LAUNCHER" --display none --no-seed \
    --disk "$T/disk.img" --web-port "$port" >"$T/out.log" 2>"$T/err.log" ||
    { cat "$T/err.log" >&2; fail "launcher thoát lỗi (logdir=$logdir)"; }
  [ -s "$logdir/serial.desktop.log" ] || true
}

# 1) Thư mục log mới: 0700 và ba tệp log 0600.
LOG1="$T/log-new"
run_launcher "$LOG1" "$(pick_port)"
[ "$(mode "$LOG1")" = 700 ] || fail "LOGDIR mới phải 0700, thấy $(mode "$LOG1")"
for f in serial.desktop.log qemu.desktop.log static.desktop.log; do
  [ -f "$LOG1/$f" ] || fail "thiếu tệp log $f"
  [ "$(mode "$LOG1/$f")" = 600 ] || fail "$f phải 0600, thấy $(mode "$LOG1/$f")"
done

# 2) Tệp log cũ 0644: launcher vẫn phải chmod lại 0600 trước khi ghi token.
LOG2="$T/log-old"
mkdir -m 755 "$LOG2"
( umask 022; : >"$LOG2/serial.desktop.log"; : >"$LOG2/qemu.desktop.log"; : >"$LOG2/static.desktop.log" )
chmod 644 "$LOG2/serial.desktop.log" "$LOG2/qemu.desktop.log" "$LOG2/static.desktop.log"
run_launcher "$LOG2" "$(pick_port)"
for f in serial.desktop.log qemu.desktop.log static.desktop.log; do
  [ "$(mode "$LOG2/$f")" = 600 ] || fail "$f cũ phải được chmod 0600, thấy $(mode "$LOG2/$f")"
done

echo "kt902-perms: PASS (logdir 0700, serial/qemu/static 0600; tệp cũ 0644 → 0600)"
