#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **`KT-824`** (`D2-373` Chặng 1 U1) — E2E **đĩa bền** qua 2 lần boot thật trên **cùng một tệp đĩa**:
# `tools/uigw-os.sh` (QEMU `product-all` + `vifast-uigw hub`) + `vifast-uigw agent` (Local/Agent).
#
# Vì sao có tệp này: T2 kiểm từng mảnh (hub/live/boot/ảnh sản phẩm) nhưng **không** có ca nào chứng
# minh trọn vòng "tạo/sửa/sync tệp qua giao diện → tắt máy → boot lại → dữ liệu còn nguyên" trên
# đĩa thật. Kế hoạch `D2-373` U1 đòi e2e đúng vòng đó (tiêu chí nghiệm thu Chặng 1).
#
# Luật QEMU (`AGENTS.md` §7): chỉ kill/trap **đúng PID** do script này tạo (launcher ⇒ nó tự kill
# QEMU/hub của nó); **không** `pkill -f qemu-system`. Tối đa 1 launcher chạy một lúc.
#
# Chạy:
#   bash test/boot/uigw-os-e2e.sh [--build] [--image product-all] [--keep] [--fs-bridge]
#
#   --fs-bridge  (**`KT-741`**, `DM-16`) thêm **boot 3** trên ảnh `product-general,fs-bridge`
#                + hub `--fs-bridge`: Files có cấu trúc qua `fsbridge` trong guest (list/read
#                thật → cây Files), và **boot 4** ảnh ca đỏ `fsbridge-slot-red` (ô 11 bị từ
#                chối `SlotRange` trên bảng 6 ô, boot vẫn lên shell).
#
#   --build   build ảnh kernel + vifast-uigw + vifast-fsutil trước (qua `tools/uigw-os.sh --build --smoke`)
#   --keep    giữ thư mục tạm (đĩa + log của cả 2 lần boot) để xem lại
#
# Mã thoát: 0 = mọi phép kiểm xanh; 1 = có phép kiểm đỏ; 2 = thiếu tiền đề/tham số.
set -u

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
OS="$ROOT/tools/uigw-os.sh"
BIN="${VIFAST_UIGW_BIN:-$ROOT/target/debug/vifast-uigw}"
IMAGE="product-all"
DO_BUILD=0
KEEP=0
FS_BRIDGE=0

while [ $# -gt 0 ]; do
    case "$1" in
        --build) DO_BUILD=1; shift ;;
        --image)
            [ $# -ge 2 ] || { echo "uigw-os-e2e: --image cần tên" >&2; exit 2; }
            IMAGE="$2"; shift 2 ;;
        --keep) KEEP=1; shift ;;
        --fs-bridge) FS_BRIDGE=1; shift ;;
        -h | --help)
            sed -n '2,24p' "$0"
            exit 0 ;;
        *)
            echo "uigw-os-e2e: tham số lạ: $1" >&2
            exit 2 ;;
    esac
done
case "$IMAGE" in
    product-all | product-general) ;;
    *)
        echo "uigw-os-e2e: --image chỉ nhận product-all|product-general (nhận '$IMAGE')" >&2
        exit 2 ;;
esac

[ -f "$OS" ] || { echo "uigw-os-e2e: thiếu $OS" >&2; exit 2; }
command -v curl >/dev/null 2>&1 || { echo "uigw-os-e2e: thiếu curl (cần GET /health, /audit)" >&2; exit 2; }
[ -x "$BIN" ] || {
    echo "uigw-os-e2e: thiếu $BIN — build bằng './bin/vifast ui os --build' hoặc thêm --build" >&2
    exit 2
}

TMP="$(mktemp -d "${TMPDIR:-/tmp}/u1-e2e.XXXXXX")" || { echo "uigw-os-e2e: mktemp lỗi" >&2; exit 2; }
DISK="$TMP/os.img"
N=0
PASS=0
FAIL=0
LAUNCH_PID=""

ok() { N=$((N + 1)); PASS=$((PASS + 1)); printf 'ok %s - %s\n' "$N" "$*"; }
bad() { N=$((N + 1)); FAIL=$((FAIL + 1)); printf 'not ok %s - %s\n' "$N" "$*"; }
note() { printf '# %s\n' "$*"; }

launcher_alive() {
    [ -n "${LAUNCH_PID:-}" ] && kill -0 "$LAUNCH_PID" 2>/dev/null
}

stop_launcher() {
    if launcher_alive; then
        kill -TERM "$LAUNCH_PID" 2>/dev/null || true
        # Launcher có trap EXIT/TERM tự kill đúng QEMU/hub của nó; chờ nó dọn rồi mới thôi.
        tries=0
        while launcher_alive && [ "$tries" -lt 100 ]; do
            sleep 0.1
            tries=$((tries + 1))
        done
        if launcher_alive; then
            kill -KILL "$LAUNCH_PID" 2>/dev/null || true
        fi
    fi
    LAUNCH_PID=""
}

cleanup() {
    stop_launcher
    if [ "$KEEP" = 1 ]; then
        printf '# uigw-os-e2e: giữ thư mục tạm %s\n' "$TMP"
    else
        rm -rf "$TMP"
    fi
}
trap cleanup EXIT INT TERM

# Chờ tệp log `$1` chứa `$2` (grep -a) trong `$3` giây (mặc định 20).
wait_for() {
    local file="$1" pat="$2" secs="${3:-20}" tries=0
    while [ "$tries" -lt $((secs * 10)) ]; do
        if [ -f "$file" ] && grep -aq -- "$pat" "$file"; then
            return 0
        fi
        if [ -n "${LAUNCH_PID:-}" ] && ! launcher_alive; then
            return 1
        fi
        sleep 0.1
        tries=$((tries + 1))
    done
    return 1
}

# Chờ số lần khớp `$2` trong tệp `$1` đạt ≥ `$3` trong `$4` giây.
wait_count() {
    local file="$1" pat="$2" min="$3" secs="${4:-20}" tries=0 n=0
    while [ "$tries" -lt $((secs * 10)) ]; do
        if [ -f "$file" ]; then
            n="$(grep -ac -- "$pat" "$file" || true)"
            [ "${n:-0}" -ge "$min" ] && return 0
        fi
        sleep 0.1
        tries=$((tries + 1))
    done
    return 1
}

# Gửi 1 lệnh terminal qua agent Local (có lease), ghi stdout vào tệp `$2`.
local_cmd() {
    local cmd="$1" out="$2"
    "$BIN" agent --addr "$ADDR" --role local --cmd "$cmd" >"$out" 2>&1
}

# Khởi động launcher ở nền; đặt ADDR từ `hub.out`. `$1` = thư mục log.
start_boot() {
    local L="$1" tries=0
    shift # phần còn lại ($@) chuyển thẳng cho launcher (vd. --fs-bridge --build của boot 3)
    mkdir -p "$L" || return 1
    VIFAST_OS_LOG_DIR="$L" bash "$OS" --disk "$DISK" --image "$IMAGE" --bind 127.0.0.1:0 "$@" \
        >"$L/launcher.out" 2>&1 &
    LAUNCH_PID=$!
    ADDR=""
    while [ "$tries" -lt 300 ]; do
        if ! launcher_alive; then
            echo "# uigw-os-e2e: launcher thoát sớm — launcher.out:" >&2
            tail -20 "$L/launcher.out" >&2 2>/dev/null || true
            return 1
        fi
        ADDR="$(sed -n 's/^vifast-uigw hub listening on http:\/\///p' "$L/hub.out" 2>/dev/null | head -1)"
        [ -n "$ADDR" ] && break
        sleep 0.1
        tries=$((tries + 1))
    done
    [ -n "$ADDR" ] || return 1
    wait_for "$L/console.log" 'shell>' 45
}

if [ "$DO_BUILD" = 1 ]; then
    note "build ảnh + host tools (tools/uigw-os.sh --build --smoke) …"
    if bash "$OS" --build --smoke >"$TMP/build.log" 2>&1; then
        ok "build: --build --smoke PASS"
    else
        bad "build: --build --smoke FAIL (xem $TMP/build.log)"
        tail -10 "$TMP/build.log" >&2 || true
        exit 1
    fi
fi

# ---------------------------------------------------------------- boot 1 (đĩa mới)
B1="$TMP/boot1"
if start_boot "$B1"; then
    ok "boot 1: shell lên prompt 'shell>' trên đĩa mới"
else
    bad "boot 1: không lên prompt"
    exit 1
fi
note "hub: $ADDR (log: $B1/console.log)"

# 1) Local tự lấy lease (lệnh đầu chạy được là lease ok; Local không bị Forbidden).
if local_cmd 'mkdir /app' "$B1/mkdir.out" && wait_for "$B1/console.log" '# shell: mkdir path=/app ok' 20; then
    ok "boot 1: Local lấy lease + mkdir /app ok"
else
    bad "boot 1: mkdir /app không xác nhận (xem $B1/mkdir.out / console.log)"
    tail -3 "$B1/mkdir.out" >&2 2>/dev/null || true
fi

# 2) Tạo tệp, sửa nội dung, sync.
local_cmd 'write /app/cfg.txt vifast-u1-v1' "$B1/w1.out" >/dev/null 2>&1 || true
if wait_for "$B1/console.log" '# shell: write /app/cfg.txt bytes=12 sync=ok' 20; then
    ok "boot 1: write /app/cfg.txt (v1) + sync trong lệnh ok"
else
    bad "boot 1: không thấy '# shell: write /app/cfg.txt bytes=12 sync=ok'"
fi
local_cmd 'write /app/cfg.txt vifast-u1-v2' "$B1/w2.out" >/dev/null 2>&1 || true
if wait_count "$B1/console.log" '# shell: write /app/cfg.txt bytes=12 sync=ok' 2 20; then
    ok "boot 1: ghi đè /app/cfg.txt (v2) lần hai + sync ok (đếm=$(grep -ac '# shell: write /app/cfg.txt bytes=12 sync=ok' "$B1/console.log" || true))"
else
    bad "boot 1: write lần hai không xuất hiện (đếm=$(grep -ac '# shell: write /app/cfg.txt bytes=12 sync=ok' "$B1/console.log" || true))"
fi
local_cmd 'sync' "$B1/sync.out" >/dev/null 2>&1 || true
if wait_for "$B1/console.log" '# shell: sync ok' 15; then
    ok "boot 1: sync (lệnh riêng) ok"
else
    bad "boot 1: không thấy '# shell: sync ok'"
fi

# 3) Chạy /hello.elf bằng spawn (KHÔNG dùng run/exec: run thay ảnh shell và kết thúc boot).
local_cmd 'spawn /hello.elf' "$B1/spawn.out" >/dev/null 2>&1 || true
if wait_for "$B1/console.log" '# hello: run ok' 25; then
    ok "boot 1: spawn /hello.elf in '# hello: run ok' (tiến trình con chạy thật)"
else
    bad "boot 1: spawn /hello.elf không in '# hello: run ok'"
fi

# 4) Cửa sổ System: uname/free/df do hub poll (quyết định hành vi trong KT-823).
TREE=""
got_sys=0
tries=0
while [ "$tries" -lt 15 ]; do
    TREE="$("$BIN" agent --addr "$ADDR" --role local --tree 2>/dev/null || true)"
    if printf '%s\n' "$TREE" | grep -q 'ViFastOs' &&
        printf '%s\n' "$TREE" | grep -Eq 'label=Some\("(RAM|Disk)"'; then
        got_sys=1
        break
    fi
    sleep 1
    tries=$((tries + 1))
done
if [ "$got_sys" = 1 ]; then
    ok "boot 1: cửa sổ System có uname (ViFastOs) + RAM/Disk"
else
    bad "boot 1: cây không có uname/RAM/Disk sau 15 s"
    printf '%s\n' "$TREE" | grep -E 'label=Some\("(uname|uptime|date|RAM|Disk)"' >&2 || true
fi

# 5) Agent xoá tệp ⇒ NeedsConfirmation ⇒ Local duyệt ⇒ audit confirmed + tệp mất.
local_cmd 'write /rmme.txt bye' "$B1/rmw.out" >/dev/null 2>&1 || true
wait_for "$B1/console.log" '# shell: write /rmme.txt bytes=3 sync=ok' 20 || true
# Tree cập nhật từ ls poll (2,5 s) — chờ node rmme.txt xuất hiện rồi lấy đúng nhãn.
LABEL=""
tries=0
while [ "$tries" -lt 20 ]; do
    TREE="$("$BIN" agent --addr "$ADDR" --role local --tree 2>/dev/null || true)"
    LABEL="$(printf '%s\n' "$TREE" | sed -n 's/.*label=Some("\([^"]*rmme\.txt[^"]*\)").*/\1/p' | head -1)"
    [ -n "$LABEL" ] && break
    sleep 1
    tries=$((tries + 1))
done
if [ -n "$LABEL" ]; then
    ok "boot 1: node tệp 'rmme.txt' hiện trong cây Files (nhãn: $LABEL)"
    "$BIN" agent --addr "$ADDR" --role agent --id 8 --delete "$LABEL" >"$B1/del.out" 2>&1 || true
    TICKET="$(sed -n 's/^# delete: ticket=\([0-9]*\).*/\1/p' "$B1/del.out" | head -1)"
    if [ -n "$TICKET" ]; then
        ok "boot 1: Agent xoá 'rmme.txt' ⇒ NeedsConfirmation, ticket=$TICKET"
        "$BIN" agent --addr "$ADDR" --role local --confirm "$TICKET" >"$B1/confirm.out" 2>&1 || true
        sleep 1
        AUDIT="$(curl -s "http://$ADDR/audit" 2>/dev/null || true)"
        if printf '%s' "$AUDIT" | grep -q '"outcome":"confirmed:'; then
            ok "boot 1: Local duyệt ⇒ audit ghi confirmed"
        else
            bad "boot 1: audit thiếu bản ghi confirmed"
        fi
        if wait_for "$B1/console.log" '# shell: rm path=/rmme.txt ok' 20; then
            ok "boot 1: guest xác nhận '# shell: rm path=/rmme.txt ok'"
        else
            bad "boot 1: guest không xác nhận rm /rmme.txt"
        fi
    else
        bad "boot 1: Agent --delete không xin được ticket (xem $B1/del.out)"
        tail -3 "$B1/del.out" >&2 || true
    fi
else
    bad "boot 1: không thấy node rmme.txt trong cây Files sau 20 s"
fi

# 6) shutdown: QEMU thoát 0, launcher thoát 0, dọn sạch tiến trình con.
local_cmd 'shutdown' "$B1/power.out" >/dev/null 2>&1 || true
wait_for "$B1/console.log" '# shell: power off ok' 15 || true
tries=0
while launcher_alive && [ "$tries" -lt 300 ]; do
    sleep 0.1
    tries=$((tries + 1))
done
if launcher_alive; then
    bad "boot 1: shutdown xong mà launcher vẫn sống"
    stop_launcher
else
    wait "$LAUNCH_PID" 2>/dev/null
    rc=$?
    LAUNCH_PID=""
    if [ "$rc" = 0 ]; then
        ok "boot 1: shutdown ⇒ launcher thoát 0"
    else
        bad "boot 1: launcher thoát mã $rc sau shutdown"
    fi
fi
if pgrep -f "uigw-os.sh --disk $DISK" >/dev/null 2>&1; then
    bad "boot 1: còn launcher mồ côi cho đĩa này"
else
    ok "boot 1: không còn launcher mồ côi"
fi
if grep -aq '# shell: power off ok' "$B1/console.log" && grep -aq '# power: off ok' "$B1/console.log"; then
    ok "boot 1: guest + kernel xác nhận tắt máy (# shell: power off ok / # power: off ok)"
else
    bad "boot 1: thiếu dòng xác nhận tắt máy của shell/kernel"
fi

# ---------------------------------------------------------------- boot 2 (cùng đĩa!)
B2="$TMP/boot2"
if start_boot "$B2"; then
    ok "boot 2: shell lên prompt trên CÙNG tệp đĩa ($(wc -c <"$DISK" | tr -d ' ') byte)"
else
    bad "boot 2: không lên prompt trên đĩa cũ"
    exit 1
fi
note "hub boot 2: $ADDR (log: $B2/console.log)"

local_cmd 'cat /app/cfg.txt' "$B2/cat.out" >/dev/null 2>&1 || true
if wait_for "$B2/console.log" '# shell: cat ok bytes=12' 20; then
    if grep -aq 'vifast-u1-v2' "$B2/console.log"; then
        ok "boot 2: /app/cfg.txt còn nguyên nội dung v2 sau reboot"
    else
        bad "boot 2: cat ok nhưng không thấy nội dung 'vifast-u1-v2'"
    fi
else
    bad "boot 2: không thấy '# shell: cat ok bytes=12' (tệp mất?)"
fi
local_cmd 'cat /rmme.txt' "$B2/cat2.out" >/dev/null 2>&1 || true
sleep 1
if grep -aq '# shell: cat ok bytes=3' "$B2/console.log"; then
    bad "boot 2: /rmme.txt vẫn còn dù Agent đã duyệt xoá ở boot 1"
else
    ok "boot 2: /rmme.txt đã bị xoá bền (không thấy cat ok)"
fi

# Dọn: tắt máy sạch rồi kiểm không còn tiến trình mồ côi của phiên này.
local_cmd 'shutdown' "$B2/power.out" >/dev/null 2>&1 || true
tries=0
while launcher_alive && [ "$tries" -lt 300 ]; do
    sleep 0.1
    tries=$((tries + 1))
done
if launcher_alive; then
    bad "boot 2: shutdown xong mà launcher vẫn sống"
    stop_launcher
else
    wait "$LAUNCH_PID" 2>/dev/null
    rc=$?
    LAUNCH_PID=""
    if [ "$rc" = 0 ]; then
        ok "boot 2: shutdown ⇒ launcher thoát 0"
    else
        bad "boot 2: launcher thoát mã $rc sau shutdown"
    fi
fi

# ---------------------------------------------------------------- boot 3 (`KT-741`: fs-bridge)
if [ "$FS_BRIDGE" = 1 ]; then
    B3="$TMP/boot3"
    SAVED_IMAGE="$IMAGE"
    IMAGE="product-general"
    if start_boot "$B3" --fs-bridge --build; then
        ok "boot 3: shell lên prompt trên ảnh product-general,fs-bridge"
    else
        bad "boot 3: không lên prompt (ảnh fs-bridge)"
    fi
    IMAGE="$SAVED_IMAGE"
    if [ "$PASS" -gt 0 ] || launcher_alive; then
        if wait_for "$B3/console.log" '# fsbridge: up fs=7 term=8 svc=9 data=44 map_ok=1' 30; then
            ok "boot 3: fsbridge U-mode lên (rig ô 11, map data frame ok)"
        else
            bad "boot 3: thiếu '# fsbridge: up ... map_ok=1'"
            grep -a 'fsbridge' "$B3/console.log" | head -5 >&2 || true
        fi
        local_cmd 'mkdir /kt741d' "$B3/mkdir.out" >/dev/null 2>&1 || true
        wait_for "$B3/console.log" '# shell: mkdir path=/kt741d ok' 20 || true
        local_cmd 'write /kt741d/data.txt xin-chao-741' "$B3/w.out" >/dev/null 2>&1 || true
        if wait_for "$B3/console.log" '# shell: write /kt741d/data.txt bytes=12 sync=ok' 20; then
            ok "boot 3: tạo /kt741d/data.txt qua đường shell (nền cho list/read có cấu trúc)"
        else
            bad "boot 3: write /kt741d/data.txt không xác nhận"
        fi
        # Mở thư mục bằng action `open` ⇒ FsRequest::List qua FsSink → fsbridge → fs.vidl.
        # Chờ node vào cây trước (ls poll 2,5 s — gọi sớm thì mirror chưa thấy nhãn).
        tries=0
        while [ "$tries" -lt 25 ]; do
            TREE="$("$BIN" agent --addr "$ADDR" --role local --tree 2>/dev/null || true)"
            printf '%s' "$TREE" | grep -q 'd kt741d' && break
            sleep 1; tries=$((tries + 1))
        done
        "$BIN" agent --addr "$ADDR" --role local --fs-open 'd kt741d' >"$B3/open.out" 2>&1 || true
        if wait_for "$B3/console.log" '# fsreply op=list path=/kt741d ok=1' 25 && \
            grep -aq '# fsentry f 12 .* data.txt' "$B3/console.log"; then
            ok "boot 3: List(/kt741d) qua fsbridge trả đúng entry thật (f/12/data.txt)"
        else
            bad "boot 3: List qua fsbridge thiếu (xem open.out/console.log)"
            grep -a 'fsreply\|fsentry' "$B3/console.log" | head -6 >&2 || true
        fi
        # Mở tệp ⇒ FsRequest::Read; Preview trong cây phải chứa nội dung thật.
        tries=0
        while [ "$tries" -lt 25 ]; do
            TREE="$("$BIN" agent --addr "$ADDR" --role local --tree 2>/dev/null || true)"
            printf '%s' "$TREE" | grep -q 'f data.txt' && break
            sleep 1; tries=$((tries + 1))
        done
        "$BIN" agent --addr "$ADDR" --role local --fs-open 'f data.txt' >"$B3/openf.out" 2>&1 || true
        got_prev=0
        tries=0
        while [ "$tries" -lt 20 ]; do
            TREE="$("$BIN" agent --addr "$ADDR" --role local --tree 2>/dev/null || true)"
            if printf '%s' "$TREE" | grep -q 'xin-chao-741'; then got_prev=1; break; fi
            sleep 1; tries=$((tries + 1))
        done
        if grep -aq '# fsreply op=read path=/kt741d/data.txt ok=1' "$B3/console.log" && [ "$got_prev" = 1 ]; then
            ok "boot 3: Read(/kt741d/data.txt) qua fsbridge ⇒ Preview chứa 'xin-chao-741'"
        else
            bad "boot 3: Read qua fsbridge/Preview thiếu nội dung thật"
            grep -a 'fsreply\|fsdata' "$B3/console.log" | head -6 >&2 || true
        fi
        local_cmd 'shutdown' "$B3/power.out" >/dev/null 2>&1 || true
        tries=0
        while launcher_alive && [ "$tries" -lt 300 ]; do sleep 0.1; tries=$((tries + 1)); done
        if launcher_alive; then
            bad "boot 3: shutdown xong mà launcher vẫn sống"
            stop_launcher
        else
            wait "$LAUNCH_PID" 2>/dev/null; rc=$?
            LAUNCH_PID=""
            if [ "$rc" = 0 ]; then ok "boot 3: shutdown ⇒ launcher thoát 0"; else bad "boot 3: launcher thoát mã $rc"; fi
        fi
    fi

    # ------------------------------------------------------------ boot 4 (ca đỏ ô 11, QEMU trực tiếp)
    note "boot 4: ảnh ca đỏ fsbridge-slot-red (bảng 6 ô ⇒ SlotRange, boot vẫn lên shell) …"
    RED_TD="$TMP/red-target"
    RED_IMG="$RED_TD/riscv64gc-unknown-none-elf/release/vifast-kbin-riscv64"
    if (cd "$ROOT/kernel" && CARGO_TARGET_DIR="$RED_TD" cargo build --release -p vifast-kbin-riscv64 \
            --target riscv64gc-unknown-none-elf --features product-all,fsbridge-slot-red) >"$TMP/red-build.log" 2>&1 && [ -f "$RED_IMG" ]; then
        ok "boot 4: build ảnh fsbridge-slot-red PASS"
        QEMU_BIN="$(command -v qemu-system-riscv64 || true)"
        SBI_BIN=""
        for c in /opt/homebrew/share/qemu/opensbi-riscv64-generic-fw_dynamic.bin \
            /usr/share/qemu/opensbi-riscv64-generic-fw_dynamic.bin \
            /usr/local/share/qemu/opensbi-riscv64-generic-fw_dynamic.bin; do
            [ -f "$c" ] && SBI_BIN="$c" && break
        done
        if [ -n "$QEMU_BIN" ] && [ -n "$SBI_BIN" ]; then
            FIFO4="$TMP/fifo4"; mkfifo "$FIFO4" || true
            : >"$TMP/red.log"
            ("$QEMU_BIN" -machine virt,aia=none,aclint=on -bios "$SBI_BIN" -kernel "$RED_IMG" -nographic \
                -cpu rv64 -m 128M -smp 1 -no-reboot \
                -drive "file=$DISK,if=none,id=d0,format=raw" -device virtio-blk-pci,drive=d0 \
                <"$FIFO4" >"$TMP/red.log" 2>&1) &
            RED_PID=$!
            exec 9<>"$FIFO4"
            if wait_for "$TMP/red.log" 'kind=SlotRange slot=11 max=6 failclos=1' 60 && \
                wait_for "$TMP/red.log" '^shell>$' 30; then
                ok "boot 4: loader từ chối ô 11 (SlotRange) mà boot vẫn lên shell (fail-closed có tên)"
            else
                bad "boot 4: thiếu dòng SlotRange/từ chối ô 11 hoặc không lên shell"
                grep -a 'fsbridge' "$TMP/red.log" | head -5 >&2 || true
            fi
            printf 'exit\n' >&9 2>/dev/null || true
            sleep 1
            kill "$RED_PID" 2>/dev/null || true
            wait "$RED_PID" 2>/dev/null || true
            exec 9>&- || true
        else
            bad "boot 4: thiếu qemu-system-riscv64/OpenSBI"
        fi
    else
        bad "boot 4: build ảnh fsbridge-slot-red FAIL (xem $TMP/red-build.log)"
        tail -5 "$TMP/red-build.log" >&2 || true
    fi
fi

printf '# uigw-os-e2e: %s/%s phép kiểm xanh\n' "$PASS" "$N"
if [ "$FAIL" -ne 0 ]; then
    printf '# uigw-os-e2e: FAIL %s\n' "$FAIL" >&2
    exit 1
fi
if [ "$FS_BRIDGE" = 1 ]; then
    printf '# uigw-os-e2e: PASS (2 boot cùng đĩa + boot 3 fs-bridge + boot 4 ca đỏ, %s phép kiểm)\n' "$N"
else
    printf '# uigw-os-e2e: PASS (2 boot trên cùng đĩa, %s phép kiểm)\n' "$N"
fi
exit 0
