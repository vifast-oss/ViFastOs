#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **`Q-3b`** — runner mạng **shell `nc`** trên QEMU `virt` riscv64 (`product-general`):
# endpoint `net` + `Frame` buffer của shell + vòng phục vụ thật của `netsrv`.
#
# # Phép kiểm (tiêu chí Q-3b, `D2-361`)
#
#   1. **Dương tính**: host dựng echo server TCP (python, `127.0.0.1:<port>`); guest chạy
#      `nc 10.0.2.2 <port>` (slirp ánh xạ `10.0.2.2` → loopback host); shell gửi 5 byte `hello`,
#      nhận đúng 5 byte echo và in **một** dòng `# shell: nc ok sent=5 recv=5`.
#   2. **Âm tính**: tắt echo server (cùng cổng) rồi chạy lại `nc`; shell phải in **một** dòng
#      `# shell: nc err=<mã> name=<Tên> stage=<bước>` (mã ABI có tên), **không** PANIC, prompt
#      `shell>` còn sống, rồi `exit` sạch.
#
# Chỉ **một** phiên QEMU cho cả hai ca (dương rồi âm trong cùng boot) — đúng ngân sách Q-3b
# (≤ 3 phiên); không dựng lại ảnh giữa hai ca.
#
# # Vì sao ảnh `product-general`
#
# `product-all` (Mission, trần `MAX_MAPPINGS = 64`) **buộc** `netsrv` `Exit` trước `fs_qemu`
# (`KT-449`); muốn `netsrv` sống tới lúc shell chạy `nc` phải dùng `product-general`
# (`profile-general`: `netsrv` là daemon, `GENERAL_MAX_MAPPINGS`). Runner dựng **thư mục target
# riêng** (`target-task/q3b-nc`) để không tái dùng ảnh stale của feature khác (bài học Q-2b).
#
# Dùng:
#   bash test/boot/net-nc.sh [--image <ảnh>] [--no-build] [--logdir <thư-mục>]
#                              [--print-logdir] [--help]
#
# Exit: 0 = mọi phép kiểm xanh; 1 = có phép kiểm đỏ; 2 = lỗi cấu hình/môi trường;
#       3 = TỪ CHỐI ĐO (máy đo đang có khoá của tiến trình khác — G1).
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=../../bin/lib/os-root.sh
. "$HERE/../../bin/lib/os-root.sh"
os_root_init "$HERE"
V2_ROOT="$OS_SRC"
REPO_ROOT="$OS_ROOT"
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin:$PATH"

TARGET="riscv64gc-unknown-none-elf"
TD="${Q3B_TD:-$V2_ROOT/target-task/q3b-nc}"
IMG_DIR="$TD/$TARGET/release"
IMAGE=""
FEATURES="${Q3B_FEATURES:-product-general}"
LOGDIR="${Q3B_LOGDIR:-$REPO_ROOT/agent/JOURNAL/q3b}"
BUILD=1
TIMEOUT_DS=900 # 90 s cho cả phiên (boot + DHCP + nc + ca âm)
READY_DS=400   # 40 s tới `shell>` đầu tiên
CHECKS=0
FAILS=0
SERVER_PID=""
BOOT_PID=""

usage() {
    cat <<'EOF'
Dùng: bash test/boot/net-nc.sh [--image <ảnh>] [--no-build] [--logdir <thư-mục>]
                              [--print-logdir] [--help]

  --image <ảnh>   dùng ảnh đã build (mặc định: $TD/<target>/release/vifast-kbin-riscv64)
  --no-build      không dựng ảnh; thiếu ảnh ⇒ từ chối có tên (exit 2)
  --logdir <dir>  nơi lưu log (mặc định agent/JOURNAL/q3b)
EOF
}

die() {
    echo "net-nc.sh: $*" >&2
    exit 2
}
good() {
    CHECKS=$((CHECKS + 1))
    echo "ok $CHECKS - $*"
}
bad() {
    CHECKS=$((CHECKS + 1))
    FAILS=$((FAILS + 1))
    echo "not ok $CHECKS - $*"
}

while [ $# -gt 0 ]; do
    case "$1" in
        --image) IMAGE="${2:-}"; shift 2 ;;
        --no-build) BUILD=0; shift ;;
        --logdir) LOGDIR="${2:-}"; shift 2 ;;
        --print-logdir) echo "$LOGDIR"; exit 0 ;;
        -h | --help) usage; exit 0 ;;
        *) die "tham số lạ: $1" ;;
    esac
done

QEMU="$(command -v qemu-system-riscv64 || true)"
[ -n "$QEMU" ] || die "không có qemu-system-riscv64"
PY="$(command -v python3.12 || command -v python3.11 || command -v python3 || true)"
[ -n "$PY" ] || die "không có python3 — cần echo server TCP trên host"

SBI="${OPENSBI:-}"
if [ -z "$SBI" ]; then
    for c in /opt/homebrew/share/qemu/opensbi-riscv64-generic-fw_dynamic.bin \
        /usr/share/qemu/opensbi-riscv64-generic-fw_dynamic.bin \
        /usr/local/share/qemu/opensbi-riscv64-generic-fw_dynamic.bin; do
        [ -f "$c" ] && {
            SBI="$c"
            break
        }
    done
fi
[ -f "${SBI:-/nonexistent}" ] || die "không thấy OpenSBI fw_dynamic (đặt OPENSBI=...)"

# **G1** — khoá máy đo: chỉ đọc; runner con của cổng đang giữ khoá phải được uỷ quyền đúng PID.
# shellcheck source=/dev/null
. "$V2_ROOT/tools/measure-lock.sh"
if measure_lock_is_held && ! measure_lock_delegation_ok; then
    echo "# net-nc.sh: TỪ CHỐI ĐO — máy đo đang giữ khoá (T2/soak của Lead)" >&2
    exit 3
fi

mkdir -p "$LOGDIR" || die "không tạo được LOGDIR=$LOGDIR"
TMP="$(mktemp -d "${TMPDIR:-/tmp}/q3b-nc.XXXXXX")" || die "không tạo được thư mục tạm"
cleanup() {
    [ -n "$BOOT_PID" ] && kill "$BOOT_PID" 2>/dev/null || true
    [ -n "$SERVER_PID" ] && kill "$SERVER_PID" 2>/dev/null || true
    [ -n "$BOOT_PID" ] && wait "$BOOT_PID" 2>/dev/null || true
    [ -n "$SERVER_PID" ] && wait "$SERVER_PID" 2>/dev/null || true
    rm -rf "$TMP"
}
trap cleanup EXIT

if [ -z "$IMAGE" ]; then
    if [ "$BUILD" = 1 ]; then
        echo "# net-nc.sh: build $TARGET release features=$FEATURES (TD=$TD)"
        (
            cd "$V2_ROOT" && CARGO_TARGET_DIR="$TD" cargo build --manifest-path kernel/Cargo.toml \
                -p vifast-kbin-riscv64 --bin vifast-kbin-riscv64 --target "$TARGET" --release \
                --features "$FEATURES"
        ) >"$LOGDIR/build.log" 2>&1 || die "build ảnh FAIL (xem $LOGDIR/build.log)"
    else
        [ -x "$IMG_DIR/vifast-kbin-riscv64" ] ||
            die "không thấy ảnh $IMG_DIR/vifast-kbin-riscv64 (--no-build: không tự build)"
    fi
    IMAGE="$IMG_DIR/vifast-kbin-riscv64"
fi
[ -x "$IMAGE" ] || die "không thấy ảnh $IMAGE"

has() { LC_ALL=C grep -a -q -E "$2" "$1" 2>/dev/null; }

# --- echo server TCP trên host (slirp ánh xạ 10.0.2.2 → 127.0.0.1) ---------------------------
cat >"$TMP/echo.py" <<'PY'
import socket
import sys

port = int(sys.argv[1])
srv = socket.socket()
srv.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
srv.bind(("127.0.0.1", port))
srv.listen(8)
print("ready", flush=True)
while True:
    conn, _ = srv.accept()
    try:
        while True:
            data = conn.recv(256)
            if not data:
                break
            conn.sendall(data)
    except OSError:
        pass
    finally:
        conn.close()
PY

PORT=$(((RANDOM % 900) + 45800))
SERVER_LOG="$TMP/echo.log"
"$PY" -u "$TMP/echo.py" "$PORT" >"$SERVER_LOG" 2>&1 &
SERVER_PID=$!
n=0
while [ "$n" -lt 100 ]; do
    has "$SERVER_LOG" '^ready$' && break
    kill -0 "$SERVER_PID" 2>/dev/null || break
    sleep 0.05
    n=$((n + 1))
done
if ! has "$SERVER_LOG" '^ready$'; then
    SERVER_PID=""
    die "echo server host không lên (port=$PORT)"
fi
echo "# net-nc.sh: echo server host 127.0.0.1:$PORT (pid=$SERVER_PID)"

# --- một phiên QEMU, lái shell qua FIFO ------------------------------------------------------
BOOT_LOG="$LOGDIR/nc.log"
: >"$BOOT_LOG"
FIFO="$TMP/fifo"
mkfifo "$FIFO" || die "không tạo được FIFO"
(exec "$QEMU" -machine virt,aia=none,aclint=on -bios "$SBI" -kernel "$IMAGE" -nographic \
    -cpu rv64 -m 128M -smp 1 -no-reboot \
    -netdev user,id=n0 -device virtio-net-pci,netdev=n0 \
    <"$FIFO" >"$BOOT_LOG" 2>&1) &
BOOT_PID=$!
exec 9<>"$FIFO"

wait_re() { # $1 = regex, $2 = hạn (số lượt 0,1 s)
    local re="$1" limit="$2" i=0
    while [ "$i" -lt "$limit" ]; do
        has "$BOOT_LOG" "$re" && return 0
        kill -0 "$BOOT_PID" 2>/dev/null || return 1
        sleep 0.1
        i=$((i + 1))
    done
    return 1
}

if ! wait_re '^shell>$' "$READY_DS"; then
    bad "boot: shell U-mode lên (không thấy 'shell>')"
else
    good "boot: shell U-mode lên"
fi

# (1) Dương tính — echo server còn sống.
printf 'nc 10.0.2.2 %s\n' "$PORT" >&9
if wait_re '^# shell: nc ok sent=5 recv=5$' "$TIMEOUT_DS"; then
    good "dương: nc 10.0.2.2:$PORT → '# shell: nc ok sent=5 recv=5'"
else
    bad "dương: thiếu '# shell: nc ok sent=5 recv=5'"
fi

# Tắt echo server ⇒ ca âm (cùng cổng, cùng boot).
kill "$SERVER_PID" 2>/dev/null || true
wait "$SERVER_PID" 2>/dev/null || true
SERVER_PID=""
sleep 0.2

# (2) Âm tính — không có người nghe ⇒ lỗi **có tên**, không PANIC.
printf 'nc 10.0.2.2 %s\n' "$PORT" >&9
if wait_re '^# shell: nc err=[0-9]+ name=[A-Za-z]+ stage=(open|connect|send|recv|buffer)( handle=[0-9]+)?$' "$TIMEOUT_DS"; then
    good "âm: server tắt → '# shell: nc err=… name=… stage=…'"
else
    bad "âm: thiếu dòng lỗi có tên sau khi tắt server"
fi
if has "$BOOT_LOG" 'PANIC:'; then
    bad "âm: kernel PANIC (cấm)"
else
    good "âm: 0 PANIC"
fi
# Prompt còn sống sau lỗi (shell chưa chết) — đếm `shell>` ≥ 3 (boot + dương + âm).
prompts="$(LC_ALL=C grep -a -c '^shell>$' "$BOOT_LOG" 2>/dev/null || true)"
case "$prompts" in '' | *[!0-9]*) prompts=0 ;; esac
if [ "$prompts" -ge 3 ]; then
    good "âm: shell còn sống sau lỗi (prompt=$prompts)"
else
    bad "âm: shell không còn prompt sau lỗi (prompt=$prompts)"
fi

# (3) Thoát sạch.
printf 'exit\n' >&9
n=0
while [ "$n" -lt 100 ]; do
    kill -0 "$BOOT_PID" 2>/dev/null || break
    sleep 0.1
    n=$((n + 1))
done
if kill -0 "$BOOT_PID" 2>/dev/null; then
    bad "exit: QEMU chưa halt sau 10 s"
    kill "$BOOT_PID" 2>/dev/null || true
else
    good "exit: QEMU halt sạch"
fi
wait "$BOOT_PID" 2>/dev/null || true
BOOT_PID=""
exec 9>&-

echo "# net-nc.sh: log=$BOOT_LOG"
if [ "$FAILS" -ne 0 ]; then
    echo "# net-nc.sh: $FAILS/$CHECKS phép kiểm ĐỎ"
    exit 1
fi
echo "# net-nc.sh: $CHECKS/$CHECKS phép kiểm xanh"
exit 0
