#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **`KT-844b`** (`DM-07` phần 2) — runner QEMU cho `socket.vidl` `listen`/`accept` của `netsrv`
# U-mode trên ảnh `product-general` (riscv64): SLIRP `hostfwd` đưa kết nối TCP thật của host vào
# cổng guest do lệnh shell `listen <port> [n]` mở; `netsrv` demux 4-tuple → `TcpServer`/`ServerConn`
# → echo; đóng/mở lại nhiều lượt chứng minh thu hồi ô phiên (`MAX_SESSIONS = 4`).
#
# # Phép kiểm
#
#   1. **Dương tính tuần tự** `listen <port>` (mặc định 5 lượt): host client mỗi lượt gửi
#      `kt844b-<i>` (8 B), `shutdown(SHUT_WR)`, đọc echo đúng rồi thấy **EOF**; shell in
#      `# shell: listen ok port=<p> accepted=5 recv=40 send=40`.
#   2. **Listen lại cùng cổng + backlog 2 kết nối đồng thời**: sau khi listener đầu đóng, shell
#      `listen <port> 2`; host mở **hai** kết nối trước khi gửi dữ liệu (SYN/ACK thứ hai nằm
#      trong hàng chờ `accept` khi kết nối đầu đang được phục vụ), mỗi kết nối gửi `c-<i>` (3 B),
#      nhận echo + EOF; shell in `...# accepted=2 recv=6 send=6`.
#   3. **`KT-851` — hai listener cùng lúc**: shell `listen <port> 2 <port2>` mở **hai** listener
#      trên hai cổng khác nhau; host nối **cả hai** hostfwd (mỗi cổng một kết nối, payload
#      `d1-0`/`d2-0` 4 B) rồi buộc đóng ghi; mỗi kết nối phải nhận đúng echo của chính nó + EOF.
#      Shell in hai marker `listen start port=<p>`/`port=<p2>` và hai marker
#      `listen ok port=<p> accepted=1 recv=4 send=4`/`port=<p2> accepted=1 recv=4 send=4`.
#   4. **0 PANIC**, shell còn prompt sau mỗi lệnh, `exit` halt sạch.
#
# Đỏ-trước (K7): chạy trên ảnh build từ commit **trước** khi có lệnh `listen`/`accept` thì shell
# in `# shell: ?` cho `listen` ⇒ thiếu marker `listen start`/`listen ok` ⇒ TAP đỏ (`exit 1`).
#
# Dùng:
#   bash test/boot/net-listen.sh [--image <ảnh>] [--no-build] [--logdir <thư-mục>]
#                                [--print-logdir] [--help]
#   KT844B_TARGET=<thư-mục-target>  (mặc định target-task/kt844b; đường dẫn tương đối tính từ gốc)
#   KT844B_SKIP_BUILD=1             (không dựng ảnh; thiếu ảnh ⇒ exit 2 có tên)
#
# Exit: 0 = mọi phép kiểm xanh; 1 = có phép kiểm đỏ; 2 = lỗi cấu hình/môi trường;
#       3 = TỪ CHỐI ĐO (máy đo đang có khoá của tiến trình khác — G1); 4 = T-INFRA (qemu_guard).
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=../../bin/lib/os-root.sh
. "$HERE/../../bin/lib/os-root.sh"
os_root_init "$HERE"
V2_ROOT="$OS_SRC"
REPO_ROOT="$OS_ROOT"
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin:$PATH"

TARGET="riscv64gc-unknown-none-elf"
KT844B_TARGET="${KT844B_TARGET:-target-task/kt844b}"
case "$KT844B_TARGET" in
    /*) TD="$KT844B_TARGET" ;;
    *) TD="$V2_ROOT/$KT844B_TARGET" ;;
esac
IMG_DIR="$TD/$TARGET/release"
IMAGE=""
FEATURES="product-general"
LOGDIR="${KT844B_LOGDIR:-$TD/logs}"
BUILD=1
[ "${KT844B_SKIP_BUILD:-0}" = 1 ] && BUILD=0
TIMEOUT_DS=1800 # 180 s cho cả phiên (boot + 5 lượt tuần tự + 2 kết nối đồng thời + exit)
READY_DS=600    # 60 s tới `shell>` đầu tiên
LISTEN_DS=400   # 40 s tới marker `listen start`
ROUND_DS=800    # 80 s tối đa cho một đợt host client + marker `listen ok`
GUEST_PORT=45700
GUEST_PORT2=45701
CHECKS=0
FAILS=0
FIFO=""

usage() {
    cat <<'EOF'
Dùng: bash test/boot/net-listen.sh [--image <ảnh>] [--no-build] [--logdir <thư-mục>]
                                  [--print-logdir] [--help]

  --image <ảnh>   dùng ảnh đã build (mặc định: $TD/<target>/release/vifast-kbin-riscv64)
  --no-build      không dựng ảnh; thiếu ảnh ⇒ từ chối có tên (exit 2)
  --logdir <dir>  nơi lưu log (mặc định $TD/logs)
  --print-logdir  in LOGDIR rồi thoát

Môi trường: KT844B_TARGET (mặc định target-task/kt844b), KT844B_SKIP_BUILD=1.
EOF
}

die() {
    echo "net-listen.sh: $*" >&2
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
[ -n "$PY" ] || die "không có python3 — cần TCP client trên host"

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
    echo "# net-listen.sh: TỪ CHỐI ĐO — máy đo đang giữ khoá (T2/soak của Lead)" >&2
    exit 3
fi

mkdir -p "$LOGDIR" || die "không tạo được LOGDIR=$LOGDIR"
TMP="$(mktemp -d "${TMPDIR:-/tmp}/kt844b-listen.XXXXXX")" || die "không tạo được thư mục tạm"

cleanup() {
    # `qg_cleanup` (trap EXIT của qemu_guard) lo QEMU; ở đây chỉ dọn tệp tạm của harness.
    exec 9>&- 2>/dev/null || true
    rm -rf "$TMP"
}
trap cleanup EXIT

BUILD_SHA="$(git -C "$V2_ROOT" rev-parse HEAD 2>/dev/null || echo unknown)"
BUILD_DIRTY="$(git -C "$V2_ROOT" status --porcelain 2>/dev/null | wc -l | tr -d ' ')"
IDENT="$TD/kt844b-build-identity.txt"

if [ -z "$IMAGE" ]; then
    if [ "$BUILD" = 1 ]; then
        echo "# net-listen.sh: build $TARGET release features=$FEATURES (TD=$TD commit=$BUILD_SHA dirty=$BUILD_DIRTY)"
        (
            cd "$V2_ROOT" && CARGO_TARGET_DIR="$TD" cargo build --manifest-path kernel/Cargo.toml \
                -p vifast-kbin-riscv64 --bin vifast-kbin-riscv64 --target "$TARGET" --release \
                --features "$FEATURES"
        ) >"$LOGDIR/build.log" 2>&1 || die "build ảnh FAIL (xem $LOGDIR/build.log)"
        printf 'commit=%s\ndirty=%s\ndate_utc=%s\n' "$BUILD_SHA" "$BUILD_DIRTY" "$(date -u '+%Y-%m-%dT%H:%M:%SZ')" >"$IDENT"
    else
        [ -x "$IMG_DIR/vifast-kbin-riscv64" ] ||
            die "không thấy ảnh $IMG_DIR/vifast-kbin-riscv64 (--no-build: không tự build)"
    fi
    IMAGE="$IMG_DIR/vifast-kbin-riscv64"
fi
[ -x "$IMAGE" ] || die "không thấy ảnh $IMAGE"
if [ -f "$IDENT" ]; then
    echo "# net-listen.sh: ảnh=$IMAGE $(tr '\n' ' ' <"$IDENT")"
else
    echo "# net-listen.sh: ảnh=$IMAGE identity=unknown (không có $IDENT)"
fi

has() { LC_ALL=C grep -a -q -E "$2" "$1" 2>/dev/null; }
count_re() { LC_ALL=C grep -a -c -E "$2" "$1" 2>/dev/null || true; }

# --- host TCP client: seq (mỗi lượt đóng hẳn) / conc (mở 2 kết nối trước khi gửi) ----------
cat >"$TMP/client.py" <<'PY'
import socket
import sys
import time

host = sys.argv[1]
port = int(sys.argv[2])
mode = sys.argv[3]
count = int(sys.argv[4])


def payload(i):
    return (f"kt844b-{i}" if mode == "seq" else f"c-{i}").encode()


def read_all(sock):
    buf = b""
    while True:
        chunk = sock.recv(4096)
        if not chunk:
            break
        buf += chunk
    return buf


if mode == "seq":
    for i in range(count):
        s = socket.create_connection((host, port), timeout=15)
        data = payload(i)
        s.sendall(data)
        s.shutdown(socket.SHUT_WR)
        got = read_all(s)
        s.close()
        if got != data:
            print(f"FAIL seq {i}: got={got!r} want={data!r}", flush=True)
            sys.exit(1)
        print(f"ok seq {i} bytes={len(data)}", flush=True)
elif mode == "dual":
    # KT-851: hai cổng cùng lúc, mỗi cổng một kết nối, payload khác nhau (4 B).
    port2 = int(sys.argv[5])
    socks = []
    for label, p in (("p1", port), ("p2", port2)):
        print(f"connect {label} ...", flush=True)
        try:
            s = socket.create_connection((host, p), timeout=15)
        except OSError as exc:
            print(f"FAIL dual connect {label}: {exc}", flush=True)
            sys.exit(1)
        socks.append((label, s, f"d{label[1]}-0".encode()))
    time.sleep(0.5)
    for label, s, data in socks:
        s.sendall(data)
        s.shutdown(socket.SHUT_WR)
    for label, s, data in socks:
        got = read_all(s)
        s.close()
        if got != data:
            print(f"FAIL dual {label}: got={got!r} want={data!r}", flush=True)
            sys.exit(1)
        print(f"ok dual {label} bytes={len(data)}", flush=True)
elif mode == "conc":
    socks = []
    for i in range(count):
        print(f"connect {i} ...", flush=True)
        try:
            s = socket.create_connection((host, port), timeout=15)
        except OSError as exc:
            print(f"FAIL conc connect {i}: {exc}", flush=True)
            sys.exit(1)
        socks.append(s)
        # Nhường một nhịp nhỏ để guest kịp `accept` kết nối trước (kết nối thứ hai vẫn được mở
        # trong lúc kết nối đầu còn sống ⇒ vào hàng chờ/backlog, không gửi dữ liệu trước).
        if i + 1 < count:
            time.sleep(0.1)
    # Cả hai đã bắt tay xong trước khi byte dữ liệu đầu tiên được gửi ⇒ kết nối thứ hai nằm
    # trong hàng chờ `accept` (backlog) khi kết nối đầu được shell phục vụ.
    time.sleep(0.5)
    for i, s in enumerate(socks):
        s.sendall(payload(i))
        s.shutdown(socket.SHUT_WR)
    for i, s in enumerate(socks):
        data = payload(i)
        got = read_all(s)
        s.close()
        if got != data:
            print(f"FAIL conc {i}: got={got!r} want={data!r}", flush=True)
            sys.exit(1)
        print(f"ok conc {i} bytes={len(data)}", flush=True)
else:
    print(f"FAIL mode={mode}", flush=True)
    sys.exit(2)
PY

# --- hai cổng hostfwd trống trên host ----------------------------------------------------------
HOSTPORT="$("$PY" -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1]); s.close()')" ||
    die "không lấy được cổng host trống"
HOSTPORT2="$("$PY" -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1]); s.close()')" ||
    die "không lấy được cổng host trống thứ hai"
case "$HOSTPORT" in '' | *[!0-9]*) die "cổng host không hợp lệ: $HOSTPORT" ;; esac
case "$HOSTPORT2" in '' | *[!0-9]*) die "cổng host thứ hai không hợp lệ: $HOSTPORT2" ;; esac
[ "$HOSTPORT" != "$HOSTPORT2" ] || die "hai cổng host trùng nhau: $HOSTPORT"
echo "# net-listen.sh: hostfwd 127.0.0.1:$HOSTPORT → guest:$GUEST_PORT, 127.0.0.1:$HOSTPORT2 → guest:$GUEST_PORT2"

# --- QEMU qua qemu_guard (process group riêng + watchdog) ------------------------------------
# shellcheck source=/dev/null
. "$HERE/qemu_guard.sh"
QG_DIR="$TMP"
QG_LOG="$LOGDIR/qemu_guard.log"
export QG_DIR QG_LOG
qg_init || die "qemu_guard: không khởi tạo được"
BOOT_LOG="$LOGDIR/listen.log"
: >"$BOOT_LOG"
FIFO="$TMP/fifo"
mkfifo "$FIFO" || die "không tạo được FIFO"
exec 9<>"$FIFO"
# Vì sao có wrapper: `qg_start` chạy QEMU bằng async list; với job control tắt, stdin của async
# list bị gán /dev/null **trước** mọi redirection thừa hưởng (bài học `persist-umode.sh`), nên
# `<"$FIFO"` ở lời gọi hàm không tới được QEMU. Wrapper mở lại stdin từ FIFO sau `exec` (vẫn
# trong process group riêng do `qg_start` tạo).
WRAP="$TMP/qemu-listen.sh"
{
    printf '#!/usr/bin/env bash\n'
    printf 'exec %q' "$QEMU"
    printf ' %q' -machine virt,aia=none,aclint=on -bios "$SBI" -kernel "$IMAGE" -nographic \
        -cpu rv64 -m 128M -smp 1 -no-reboot \
        -netdev "user,id=n0,hostfwd=tcp:127.0.0.1:$HOSTPORT-:$GUEST_PORT,hostfwd=tcp:127.0.0.1:$HOSTPORT2-:$GUEST_PORT2" \
        -device virtio-net-pci,netdev=n0
    printf ' <%q\n' "$FIFO"
} >"$WRAP" || die "không tạo được wrapper QEMU"
chmod +x "$WRAP" 2>/dev/null || true
echo "TAP version 13"
if ! qg_start "$BOOT_LOG" "$TIMEOUT_DS" "$WRAP"; then
    die "QEMU không khởi động được (xem $BOOT_LOG; err=${QG_START_ERR:-?})"
fi
BOOT_PID="$QG_LAST_PID"
echo "# net-listen.sh: QEMU pid=$BOOT_PID pgid=${QG_LAST_PGID:-?}"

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

wait_count_re() { # $1 = regex, $2 = số dòng tối thiểu, $3 = hạn
    local re="$1" want="$2" limit="$3" i=0 got=""
    while [ "$i" -lt "$limit" ]; do
        got="$(count_re "$BOOT_LOG" "$re")"
        case "$got" in '' | *[!0-9]*) got=0 ;; esac
        [ "$got" -ge "$want" ] && return 0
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

# (1) Lượt tuần tự: listen <port> (5 lượt), host gửi → echo + EOF.
printf 'listen %s\n' "$GUEST_PORT" >&9
if wait_re "^# shell: listen start port=$GUEST_PORT\$" "$LISTEN_DS"; then
    good "listen: shell mở listener (marker 'listen start')"
    if "$PY" "$TMP/client.py" 127.0.0.1 "$HOSTPORT" seq 5 >"$TMP/seq.log" 2>&1; then
        good "host: 5 lượt gửi → echo đúng → EOF"
    else
        bad "host: lượt tuần tự FAIL (xem $TMP/seq.log)"
        cat "$TMP/seq.log" >&2 || true
    fi
    if wait_re "^# shell: listen ok port=$GUEST_PORT accepted=5 recv=40 send=40\$" "$ROUND_DS"; then
        good "shell: '# shell: listen ok port=$GUEST_PORT accepted=5 recv=40 send=40'"
    else
        bad "shell: thiếu marker listen ok accepted=5 recv=40 send=40"
    fi
elif has "$BOOT_LOG" '^# shell: \?$'; then
    bad "listen: shell mã cũ không biết lệnh 'listen' ('# shell: ?')"
else
    bad "listen: thiếu marker '# shell: listen start port=$GUEST_PORT' (hoặc listen err)"
fi

# (2) Listen lại cùng cổng + 2 kết nối đồng thời (backlog).
if [ "$FAILS" = 0 ]; then
    before_start="$(count_re "$BOOT_LOG" "^# shell: listen start port=$GUEST_PORT\$")"
    printf 'listen %s 2\n' "$GUEST_PORT" >&9
    if wait_count_re "^# shell: listen start port=$GUEST_PORT\$" $((before_start + 1)) "$LISTEN_DS"; then
        good "listen lại: cùng cổng mở lại sau khi listener trước đóng"
        if "$PY" "$TMP/client.py" 127.0.0.1 "$HOSTPORT" conc 2 >"$TMP/conc.log" 2>&1; then
            good "host: 2 kết nối đồng thời gửi → echo đúng → EOF"
        else
            bad "host: 2 kết nối đồng thời FAIL (xem $TMP/conc.log)"
            cat "$TMP/conc.log" >&2 || true
        fi
        if wait_re "^# shell: listen ok port=$GUEST_PORT accepted=2 recv=6 send=6\$" "$ROUND_DS"; then
            good "shell: '# shell: listen ok port=$GUEST_PORT accepted=2 recv=6 send=6'"
        else
            bad "shell: thiếu marker listen ok accepted=2 recv=6 send=6"
        fi
    else
        bad "listen lại: thiếu marker 'listen start' lần 2 (cổng không được giải phóng?)"
    fi
fi

# (3) **`KT-851`** — hai listener cùng lúc trên hai cổng khác nhau.
if [ "$FAILS" = 0 ]; then
    before_start="$(count_re "$BOOT_LOG" "^# shell: listen start port=$GUEST_PORT\$")"
    before_start2="$(count_re "$BOOT_LOG" "^# shell: listen start port=$GUEST_PORT2\$")"
    printf 'listen %s 2 %s\n' "$GUEST_PORT" "$GUEST_PORT2" >&9
    if wait_count_re "^# shell: listen start port=$GUEST_PORT\$" $((before_start + 1)) "$LISTEN_DS"; then
        good "listen đa: shell mở listener thứ nhất (port=$GUEST_PORT)"
    else
        bad "listen đa: thiếu marker 'listen start port=$GUEST_PORT' (cổng 2 bị Busy?)"
    fi
    if wait_count_re "^# shell: listen start port=$GUEST_PORT2\$" $((before_start2 + 1)) "$LISTEN_DS"; then
        good "listen đa: shell mở listener thứ hai cùng lúc (port=$GUEST_PORT2)"
    else
        bad "listen đa: thiếu marker 'listen start port=$GUEST_PORT2' (netsrv chỉ 1 listener?)"
    fi
    if [ "$FAILS" = 0 ]; then
        if "$PY" "$TMP/client.py" 127.0.0.1 "$HOSTPORT" dual 1 "$HOSTPORT2" >"$TMP/dual.log" 2>&1; then
            good "host: 2 cổng cùng lúc, mỗi cổng echo đúng + EOF"
        else
            bad "host: 2 cổng cùng lúc FAIL (xem $TMP/dual.log)"
            cat "$TMP/dual.log" >&2 || true
        fi
        if wait_re "^# shell: listen ok port=$GUEST_PORT accepted=1 recv=4 send=4\$" "$ROUND_DS"; then
            good "shell: '# shell: listen ok port=$GUEST_PORT accepted=1 recv=4 send=4'"
        else
            bad "shell: thiếu marker listen ok cho cổng thứ nhất (accepted=1 recv=4 send=4)"
        fi
        if wait_re "^# shell: listen ok port=$GUEST_PORT2 accepted=1 recv=4 send=4\$" "$ROUND_DS"; then
            good "shell: '# shell: listen ok port=$GUEST_PORT2 accepted=1 recv=4 send=4'"
        else
            bad "shell: thiếu marker listen ok cho cổng thứ hai (accepted=1 recv=4 send=4)"
        fi
    fi
fi

if has "$BOOT_LOG" 'PANIC:'; then
    bad "0 PANIC (có PANIC trong log)"
else
    good "0 PANIC"
fi
# shell còn sống sau ba đợt: boot + sau lệnh 1 + sau lệnh 2 + sau lệnh 3 ⇒ ≥ 4 prompt.
prompts="$(count_re "$BOOT_LOG" '^shell>$')"
case "$prompts" in '' | *[!0-9]*) prompts=0 ;; esac
if [ "$prompts" -ge 4 ]; then
    good "shell còn sống sau mỗi đợt (prompt=$prompts)"
else
    bad "shell không còn prompt sau đợt (prompt=$prompts)"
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
    qg_cleanup
else
    qg_cleanup
    good "exit: QEMU halt sạch"
fi
exec 9>&-

echo "# net-listen.sh: log=$BOOT_LOG"
echo "1..$CHECKS"
if [ "$FAILS" -ne 0 ]; then
    echo "# net-listen.sh: $FAILS/$CHECKS phép kiểm ĐỎ"
    exit 1
fi
echo "# net-listen.sh: $CHECKS/$CHECKS phép kiểm xanh"
exit 0
