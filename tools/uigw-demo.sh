#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **KT-739c** — demo G1/G2-hosted **không cần QEMU**: console giả (python) → `vifast-uigw hub` →
# client agent đọc cây ngữ nghĩa (danh sách tiến trình `pid=…`) + gõ lệnh xuống console.
#
# Dùng:  bash tools/uigw-demo.sh [đường-dẫn-vifast-uigw] [--poll]
#        `--poll` bật `--ps-every-ms 400` để thấy danh sách tiến trình **tự cập nhật**.
#        bash tools/uigw-demo.sh <bin> --from-log <tệp-log-QEMU>
#        phát lại **log console thật** của QEMU (không cần QEMU lúc chạy) — đúng khung do shell phát.
# Mặc định dùng `target/debug/vifast-uigw` (build bằng `cargo build -p vifast-uigw`).
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
POLL=""
FROM_LOG=""
# `$1` có thể là **cờ** (khi gọi qua `./bin/vifast ui`) hoặc đường dẫn binary.
case "${1:-}" in
    -*) set -- "" "$@" ;;
esac
BIN="${1:-}"
[ -n "$BIN" ] || BIN="$ROOT/target/debug/vifast-uigw"
case "${2:-}" in
    --poll) POLL="--ps-every-ms 400 --ls-every-ms 1200" ;;
    --from-log)
        FROM_LOG="${3:?--from-log cần đường dẫn tệp}"
        [ -f "$FROM_LOG" ] || {
            echo "uigw-demo: không thấy tệp log $FROM_LOG" >&2
            exit 2
        }
        ;;
esac
[ -x "$BIN" ] || {
    echo "uigw-demo: chưa có $BIN — chạy: cargo build -p vifast-uigw" >&2
    exit 2
}
PY="$(command -v python3.12 || command -v python3 || true)"
[ -n "$PY" ] || {
    echo "uigw-demo: cần python3 để giả lập console" >&2
    exit 2
}

TMP="$(mktemp -d "${TMPDIR:-/tmp}/uigw-demo.XXXXXX")"
CONSOLE_PID=""
HUB_PID=""
cleanup() {
    [ -n "$HUB_PID" ] && kill "$HUB_PID" 2>/dev/null || true
    [ -n "$CONSOLE_PID" ] && kill "$CONSOLE_PID" 2>/dev/null || true
    rm -rf "$TMP"
}
trap cleanup EXIT

# 1) Nguồn console: log QEMU có sẵn (`--from-log`) hoặc console giả (python).
if [ -n "$FROM_LOG" ]; then
    SERIAL="file:$FROM_LOG"
    PSCMD="" # log phát lại chỉ đọc: không bơm lệnh vào tệp
else
"$PY" - "$TMP" 2>/dev/null <<'PY' &
import socket, sys, time, pathlib
tmp = pathlib.Path(sys.argv[1])
srv = socket.socket()
srv.bind(("127.0.0.1", 0))
srv.listen(1)
tmp.joinpath("console.port").write_text(str(srv.getsockname()[1]))
conn, _ = srv.accept()
conn.sendall(b"# viFastOs riscv64: boot ok\nshell>\n")
conn.settimeout(5)
for _ in range(6):
    try:
        cmd = conn.recv(64)
    except socket.timeout:
        break
    if not cmd:
        break
    if b"ps" in cmd:
        conn.sendall(b"# shell: ps n=3\n  pid=1 state=Running\n  pid=2 state=Ready\n  pid=6 state=Blocked suspended\n")
    if b"ls" in cmd:
        conn.sendall(b"  f hello.elf\n  d sub\n# shell: ls n=2 path=/\n")
    conn.sendall(b"# shell: echo demo-ok\n")
time.sleep(2)
conn.close()
srv.close()
PY
CONSOLE_PID=$!

    for _ in $(seq 1 50); do
        [ -f "$TMP/console.port" ] && break
        sleep 0.1
    done
    [ -f "$TMP/console.port" ] || {
        echo "uigw-demo: console giả không khởi động" >&2
        exit 1
    }
    PORT="$(cat "$TMP/console.port")"
    SERIAL="tcp:127.0.0.1:$PORT"
    PSCMD="ps\n"
fi

# 2) Hub: HTTP/WS + bridge console trong một tiến trình.
if [ -n "$PSCMD" ]; then
    "$BIN" hub --bind 127.0.0.1:0 --serial "$SERIAL" --ps-cmd "$PSCMD" $POLL \
        --audit-log "$TMP/audit.ndjson" >"$TMP/hub.out" 2>"$TMP/hub.err" &
else
    "$BIN" hub --bind 127.0.0.1:0 --serial "$SERIAL" $POLL \
        --audit-log "$TMP/audit.ndjson" >"$TMP/hub.out" 2>"$TMP/hub.err" &
fi
HUB_PID=$!

for _ in $(seq 1 100); do
    grep -q 'listening on http://' "$TMP/hub.out" 2>/dev/null && break
    sleep 0.1
done
ADDR="$(sed -n 's/^vifast-uigw hub listening on http:\/\///p' "$TMP/hub.out" | head -1)"
[ -n "$ADDR" ] || {
    echo "uigw-demo: hub không in địa chỉ" >&2
    sed -n '1,20p' "$TMP/hub.err" >&2 || true
    exit 1
}
sleep 1.5 # để lượt `--ps-cmd` chạy xong

# 3) Client agent đọc cây (đúng đường browser dùng).
echo "# demo: hub=$ADDR console=$SERIAL"
"$BIN" agent --addr "$ADDR" --role local --tree || {
    echo "uigw-demo: client agent lỗi" >&2
    exit 1
}
if [ -n "$POLL" ]; then
    echo "# demo: chờ nhịp poll rồi đọc lại (danh sách phải tự cập nhật)"
    sleep 1.2
    "$BIN" agent --addr "$ADDR" --role local --tree | head -6
fi

# 3b) Một lệnh **qua agent** (đúng đường browser gõ) ⇒ sinh bản ghi kiểm toán rồi mới in ra.
"$BIN" agent --addr "$ADDR" --role agent --id 1 --cmd 'echo demo-audit' >/dev/null 2>&1 || true
sleep 0.6

# 4) Bằng chứng máy đọc được.
grep -q 'pid=1' "$TMP/hub.out" "$TMP/hub.err" 2>/dev/null || true
echo "--- audit (kiểm toán ghi bền, tối đa 3 dòng) ---"
head -3 "$TMP/audit.ndjson" 2>/dev/null || echo "(chưa có bản ghi)"
echo "--- hub stdout ---"
sed -n '1,12p' "$TMP/hub.out"
echo "--- hub stderr ---"
sed -n '1,6p' "$TMP/hub.err" || true
