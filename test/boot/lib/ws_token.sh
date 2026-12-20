# SPDX-License-Identifier: MIT OR Apache-2.0
# **`KT-865b`** — helper mint token WS **thật** qua Local pairing native (QEMU HMP `sendkey`)
# và đọc dòng `# [LOCAL] pair mint … token=vf1_…` trên serial. Chỉ dùng cho harness/dev;
# token ephemeral trong tiến trình test, không phải đường sản phẩm.
#
#   . test/boot/lib/ws_token.sh
#   TOKEN="$(ws_mint_token "$SOCK" "$SERIAL_LOG" agent)" || die "..."
#
# kind: agent (Alt+P, TTL mặc định), remote (Alt+O, Remote-read-only TTL mặc định),
#       short (Alt+T, Remote-read-only TTL ngắn 10 s).
ws_mint_token() { # <monitor-sock> <serial-log> <agent|remote|short> [timeout_ms]
    local sock="$1" serial="$2" kind="$3" timeout_ms="${4:-8000}"
    local key
    case "$kind" in
        agent) key="alt-p" ;;
        remote) key="alt-o" ;;
        short) key="alt-t" ;;
        *) echo "ws_mint_token: kind lạ: $kind" >&2; return 2 ;;
    esac
    python3 - "$sock" "$serial" "$key" "$timeout_ms" <<'PY'
import os, re, socket, sys, time

sock_path, serial_path, key, timeout_ms = sys.argv[1], sys.argv[2], sys.argv[3], int(sys.argv[4])
deadline = time.monotonic() + timeout_ms / 1000.0

# Kết nối HMP monitor (retry ngắn cho tới khi chardev sẵn sàng).
sock = None
while time.monotonic() < deadline:
    try:
        s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        s.settimeout(2.0)
        s.connect(sock_path)
        sock = s
        break
    except OSError:
        time.sleep(0.03)
        try:
            s.close()
        except Exception:
            pass
if sock is None:
    sys.stderr.write("ws_mint_token: không nối được monitor %s\n" % sock_path)
    sys.exit(1)

def read_prompt(s, deadline):
    buf = b""
    while b"(qemu) " not in buf:
        if time.monotonic() >= deadline:
            return False
        try:
            chunk = s.recv(4096)
        except socket.timeout:
            continue
        if not chunk:
            return False
        buf += chunk
    return True

if not read_prompt(sock, deadline):
    sys.stderr.write("ws_mint_token: monitor không có prompt\n")
    sys.exit(1)

start = os.path.getsize(serial_path) if os.path.exists(serial_path) else 0
try:
    sock.sendall(("sendkey %s\n" % key).encode())
except OSError as e:
    sys.stderr.write("ws_mint_token: sendkey lỗi: %s\n" % e)
    sys.exit(1)
read_prompt(sock, deadline)
try:
    sock.close()
except Exception:
    pass

pat = re.compile(
    rb"# \[LOCAL\] pair mint id=[0-9]+ actor=[a-z]+:[0-9]+ profile=[a-z-]+ ttl=[0-9]+ token=(vf1_[0-9a-f]{64})"
)
buf = b""
pos = start
while time.monotonic() < deadline:
    if os.path.exists(serial_path):
        try:
            size = os.path.getsize(serial_path)
            if size < start:
                start = 0
                pos = 0
                buf = b""
            if size > start:
                with open(serial_path, "rb") as f:
                    f.seek(start)
                    chunk = f.read(max(0, min(size - start, 1 << 20)))
                start += len(chunk)
                buf += chunk
        except OSError:
            pass
    m = pat.search(buf)
    if m:
        sys.stdout.write(m.group(1).decode("ascii"))
        sys.exit(0)
    if len(buf) > (1 << 20):
        buf = buf[-65536:]
    time.sleep(0.03)
sys.stderr.write("ws_mint_token: timeout chờ [LOCAL] pair mint (%s)\n" % key)
sys.exit(1)
PY
}
