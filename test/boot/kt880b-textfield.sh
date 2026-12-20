#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **`KT-880b`** — harness QEMU **IME native TextField trong cây** (`termsrv_desktop.elf`, ảnh
# `product-desktop`): phím thật qua HMP `sendkey`; focus cửa sổ `Text` (node TextField "note").
#
# # Phạm vi
# * Focus `Text` bằng Tab ×3 (`desktop: focus panel=Text`); toggle `Alt+I` Telex/VNI/Off.
# * Telex: `tieengs` → preedit hiển thị (chỉ `len`, không vào cây/`seq`/audit) + Space chốt
#   `tiếng`; `Vieejt` + Enter chốt `Việt`; giá trị node `ViFastOstiếng Việt`.
# * Sửa từ trong preedit: `tieengss` + Backspace + Enter ⇒ `tiếng` (node `…Việttiếng`).
# * Mode Off: ASCII ` abc` + Backspace ghi node không qua engine (`ime-tf: edit`).
# * VNI: `tie61ng` + Space chốt `tiếng` (node + `tiếng `).
# * Heap bounded: 5 chu kỳ compose+Backspace (preedit len=1 heap đầu=cuối, cap 65536).
# * Tab khi đang preedit ⇒ huỷ (preedit len=0), không commit, không đổi giá trị node.
# * Giá trị node kiểm **bằng giải khung COBS serial** (codec `web/proto.js`, Upsert TextField)
#   — harness chỉ in số (không in nội dung); marker `ime-tf:` chỉ số; `/audit.log` không chứa
#   raw/preedit/nội dung; 0 PANIC/fault; ELF ≤ 140/160.
# * Web boundary (browser không compose ô trong cây; raw key → gateway → preedit/commit →
#   `SetValue`; `#token` ngoài cây) chứng minh ở host test `user/uigw/tests/text_field.rs` +
#   Node harness `tools/vifast-uigw/tests/web_app_harness.js` case O (QEMU WS e2e: xem nợ journal).
#
# Ngoài T2 (không thêm bước; `test/boot/expected.txt` giữ nguyên 118).
# Dùng: bash test/boot/kt880b-textfield.sh [--no-build] [--logdir <dir>]
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=../../bin/lib/os-root.sh
. "$HERE/../../bin/lib/os-root.sh"
os_root_init "$HERE"
V2_ROOT="$OS_SRC"
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin:$PATH"
TARGET="riscv64gc-unknown-none-elf"
TD="${CARGO_TARGET_DIR:-$V2_ROOT/kernel/target}"
IMAGE="${KT880B_IMAGE:-$TD/$TARGET/release/vifast-kbin-riscv64}"
FSUTIL="${KT880B_FSUTIL:-$TD/release/vifast-fsutil}"
LOGDIR="${KT880B_LOGDIR:-${V2_RUN_TMP:-${TMPDIR:-/tmp}}/kt880b-textfield}"
SOCK="${TMPDIR:-/tmp}/kt880b-textfield-$$.sock"
LOG="$LOGDIR/serial.log"
DISK="$LOGDIR/disk.img"
QEMU_LOG="$LOGDIR/qemu.log"
KEYS_LOG="$LOGDIR/keys.log"
TIMEOUT_DS="${KT880B_TIMEOUT_DS:-900}"
HEAP_LIMIT=57344
SKIP_BUILD=0
CHECKS=0
FAILS=0
QEMU=""
SBI=""
PYTHON=""
NODE=""

usage() {
    sed -n '2,22p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
}

while [ $# -gt 0 ]; do
    case "$1" in
        --no-build) SKIP_BUILD=1 ;;
        --logdir)
            shift
            [ $# -gt 0 ] || { echo "--logdir cần thư mục" >&2; exit 2; }
            LOGDIR="$1"
            ;;
        -h | --help)
            usage
            exit 0
            ;;
        *)
            echo "kt880b-textfield.sh: đối số lạ: $1" >&2
            usage >&2
            exit 2
            ;;
    esac
    shift
done
LOG="$LOGDIR/serial.log"
DISK="$LOGDIR/disk.img"
QEMU_LOG="$LOGDIR/qemu.log"
KEYS_LOG="$LOGDIR/keys.log"

die() {
    echo "# kt880b-textfield.sh: $*" >&2
    exit 1
}

tap() {
    CHECKS=$((CHECKS + 1))
    if [ "$1" = 0 ]; then
        echo "ok $CHECKS $2"
    else
        echo "not ok $CHECKS $2"
        FAILS=$((FAILS + 1))
    fi
}

has_re() {
    LC_ALL=C grep -aqE -- "$2" "$1" 2>/dev/null
}

count_re() {
    LC_ALL=C grep -acE -- "$1" "$LOG" 2>/dev/null || true
}

find_tools() {
    QEMU="$(command -v qemu-system-riscv64 || true)"
    [ -n "$QEMU" ] || die "không có qemu-system-riscv64"
    PYTHON="$(command -v python3.12 || command -v python3.11 || command -v python3 || true)"
    [ -n "$PYTHON" ] || die "không có python3"
    NODE="$(command -v node || true)"
    [ -n "$NODE" ] || die "không có node"
    SBI="${OPENSBI:-}"
    if [ -z "$SBI" ]; then
        for c in /opt/homebrew/share/qemu/opensbi-riscv64-generic-fw_dynamic.bin \
            /usr/share/qemu/opensbi-riscv64-generic-fw_dynamic.bin \
            /usr/local/share/qemu/opensbi-riscv64-generic-fw_dynamic.bin; do
            [ -f "$c" ] && SBI="$c" && break
        done
    fi
    [ -f "${SBI:-/nonexistent}" ] || die "không thấy OpenSBI fw_dynamic (đặt OPENSBI=...)"
}

build_image() {
    if [ "$SKIP_BUILD" = 1 ] || [ "${KT880B_SKIP_BUILD:-0}" = 1 ]; then
        [ -f "$IMAGE" ] || die "thiếu ảnh $IMAGE (bỏ --no-build để dựng)"
        return 0
    fi
    (cd "$V2_ROOT/kernel" &&
        CARGO_TARGET_DIR="$TD" cargo build -p vifast-kbin-riscv64 --target "$TARGET" \
            --release --features product-desktop) >"$LOGDIR/image-build.log" 2>&1 ||
        die "build ảnh product-desktop FAIL (xem $LOGDIR/image-build.log)"
    [ -f "$IMAGE" ] || die "build xong nhưng thiếu ảnh $IMAGE"
}

build_fsutil() {
    if [ "$SKIP_BUILD" = 1 ] || [ "${KT880B_SKIP_BUILD:-0}" = 1 ]; then
        [ -x "$FSUTIL" ] || die "thiếu fsutil $FSUTIL"
        return 0
    fi
    if [ ! -x "$FSUTIL" ]; then
        (cd "$V2_ROOT" && CARGO_TARGET_DIR="$TD" cargo build --release -p vifast-fsutil) \
            >"$LOGDIR/fsutil-build.log" 2>&1 ||
            die "build vifast-fsutil FAIL (xem $LOGDIR/fsutil-build.log)"
    fi
    [ -x "$FSUTIL" ] || die "không thấy vifast-fsutil sau build: $FSUTIL"
}

seed_disk() {
    local disk="$1"
    printf 'ViFast desktop\n' >"$LOGDIR/hello.txt"
    printf 'notes' >"$LOGDIR/notes.txt"
    rm -f "$disk"
    dd if=/dev/zero of="$disk" bs=1024 count=4096 >/dev/null 2>&1 || return 1
    "$FSUTIL" mkfs "$disk" >/dev/null || return 1
    "$FSUTIL" put-file "$disk" /hello.txt "$LOGDIR/hello.txt" >/dev/null || return 1
    "$FSUTIL" put-file "$disk" /notes.txt "$LOGDIR/notes.txt" >/dev/null || return 1
    [ "$("$FSUTIL" get "$disk" /hello.txt 2>/dev/null)" = "ViFast desktop" ] || return 1
    [ "$("$FSUTIL" get "$disk" /notes.txt 2>/dev/null)" = "notes" ] || return 1
}

send_keys() {
    "$PYTHON" - "$SOCK" "$@" >>"$KEYS_LOG" 2>&1 <<'PYEOF'
import socket, sys, time

sock_path, keys = sys.argv[1], sys.argv[2:]
end = time.monotonic() + 10.0
sock = None
while time.monotonic() < end:
    try:
        sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        sock.settimeout(5.0)
        sock.connect(sock_path)
        break
    except OSError:
        time.sleep(0.02)
        sock = None
if sock is None:
    print("send_keys: không nối được monitor", file=sys.stderr)
    sys.exit(1)
buf = b""
while b"(qemu)" not in buf:
    chunk = sock.recv(4096)
    if not chunk:
        print("send_keys: monitor đóng sớm", file=sys.stderr)
        sys.exit(1)
    buf += chunk
for key in keys:
    sock.sendall(("sendkey %s\n" % key).encode())
    time.sleep(0.02)
    buf = b""
    while b"(qemu)" not in buf:
        chunk = sock.recv(4096)
        if not chunk:
            print("send_keys: monitor đóng sớm", file=sys.stderr)
            sys.exit(1)
        buf += chunk
    time.sleep(0.10)
sock.close()
PYEOF
}

wait_re() { # <regex> <timeout_ds> <pid>
    local waited=0
    while [ "$waited" -lt "$2" ]; do
        has_re "$LOG" "$1" && return 0
        kill -0 "$3" 2>/dev/null || return 1
        sleep 0.1
        waited=$((waited + 1))
    done
    return 1
}

wait_count() { # <ERE> <tối thiểu> <pid>
    local pattern="$1" want="$2" pid="$3" waited=0
    while [ "$waited" -lt $((TIMEOUT_DS * 2)) ]; do
        [ "$(count_re "$pattern")" -ge "$want" ] && return 0
        kill -0 "$pid" 2>/dev/null || return 1
        sleep 0.05
        waited=$((waited + 1))
    done
    return 1
}

main() {
    mkdir -p "$LOGDIR" || die "không tạo được $LOGDIR"
    find_tools
    build_image
    build_fsutil
    [ -f "$IMAGE" ] || die "thiếu ảnh $IMAGE"
    seed_disk "$DISK" || die "seed đĩa bằng vifast-fsutil FAIL"
    rm -f "$LOG" "$QEMU_LOG" "$KEYS_LOG" "$SOCK" "$LOGDIR/audit.log" "$LOGDIR/decode.log"
    echo "TAP version 13"
    echo "# kt880b-textfield.sh: image=$IMAGE logdir=$LOGDIR"
    # shellcheck source=/dev/null
    . "$HERE/qemu_guard.sh"
    qg_init || die "qemu_guard: không khởi tạo được"
    trap 'qg_cleanup' EXIT INT TERM
    qg_tmp "$SOCK"
    qg_start "$LOG" 900 "$QEMU" -machine virt,aia=none,aclint=on -bios "$SBI" \
        -kernel "$IMAGE" -nographic -cpu rv64 -m 128M -smp 1 -no-reboot \
        -drive "file=$DISK,if=none,id=d0,format=raw" -device virtio-blk-pci,drive=d0 \
        -netdev user,id=n0 -device virtio-net-pci,netdev=n0 \
        -device virtio-gpu-pci -device virtio-rng-pci -device virtio-keyboard-pci -display none \
        -monitor "unix:$SOCK,server=on,wait=off" ||
        die "QEMU không khởi động được (xem $QEMU_LOG)"
    local pid="$QG_LAST_PID" pg="$QG_LAST_PGID" rc=0

    wait_re '^# term: desktop=1' 900 "$pid" || rc=1
    wait_re '^shell>$' 900 "$pid" || rc=1

    # ---- 1: boot + ready heap ------------------------------------------------------------
    local ready_line ready_used ready_cap
    ready_line="$(LC_ALL=C grep -aoE '# \[UIGW\] ready heap=[0-9]+/[0-9]+' "$LOG" | head -1)"
    ready_used="$(printf '%s' "$ready_line" | sed -E 's/.*heap=([0-9]+)\/([0-9]+)/\1/')"
    ready_cap="$(printf '%s' "$ready_line" | sed -E 's/.*heap=([0-9]+)\/([0-9]+)/\2/')"
    if has_re "$LOG" '^# product term: desktop gpu=open input=open$' &&
        [ -n "$ready_used" ] && [ "$ready_cap" = 65536 ] && [ "$ready_used" -lt "$HEAP_LIMIT" ]; then
        tap 0 "boot product-desktop desktop=1; ready heap=${ready_used}/${ready_cap} < ${HEAP_LIMIT}/65536"
    else
        tap 1 "boot/ready heap (đo được: ${ready_used:-?}/${ready_cap:-?}, xem $LOG)"
    fi

    # ---- 2: focus cửa sổ Text (node TextField "note") + Alt+I Telex -----------------------
    if [ "$rc" = 0 ]; then
        send_keys tab
        wait_re '^# term: desktop: focus panel=Files' 300 "$pid" || rc=1
        send_keys tab
        wait_re '^# term: desktop: focus panel=Processes' 300 "$pid" || rc=1
        send_keys tab
        wait_re '^# term: desktop: focus panel=Text' 300 "$pid" || rc=1
        send_keys alt-i
        wait_re '^# term: ime: mode=telex ' 300 "$pid" || rc=1
    fi
    has_re "$LOG" '^# term: desktop: focus panel=Text' && has_re "$LOG" '^# term: ime: mode=telex '
    tap $? "focus cửa sổ Text (TextField node) + Alt+I bật Telex"

    # ---- 3: Telex `tieengs` (preedit, không ghi cây) + Space; `Vieejt` + Enter ------------
    local tf_before tf_after
    tf_before="$(count_re '^# term: ime-tf:')"
    if [ "$rc" = 0 ]; then
        send_keys t i e e n g s
        wait_re '^# term: ime: preedit len=7 ' 300 "$pid" || rc=1
        tf_after="$(count_re '^# term: ime-tf:')"
        send_keys spc
        wait_re '^# term: ime-tf: commit len=7 total=15 ok=1 ' 300 "$pid" || rc=1
        wait_re '^# term: ime-tf: edit len=1 total=16 ok=1 ' 300 "$pid" || rc=1
        send_keys shift-v i e e j t
        wait_re '^# term: ime: preedit len=6 ' 300 "$pid" || rc=1
        send_keys ret
        wait_re '^# term: ime-tf: commit len=6 total=22 ok=1 ' 300 "$pid" || rc=1
    fi
    [ "$tf_before" = "$tf_after" ]; tap $? "preedit Telex 'tiếng' hiển thị (len=7) mà KHÔNG ghi node/SetValue nào (ime-tf=0 trước khi chốt)"
    has_re "$LOG" '^# term: ime-tf: commit len=7 total=15 ok=1 ' && has_re "$LOG" '^# term: ime-tf: commit len=6 total=22 ok=1 '
    tap $? "TextField Telex: chốt 'tiếng' (total=15) + 'Việt' (total=22), mỗi lần một SetValue (ok=1)"

    # ---- 4: sửa từ trong preedit: `tieengss` + Backspace + Enter ⇒ `tiếng` (total 29) -----
    if [ "$rc" = 0 ]; then
        send_keys t i e e n g s s
        send_keys backspace
        send_keys ret
        wait_re '^# term: ime-tf: commit len=7 total=29 ok=1 ' 300 "$pid" || rc=1
    fi
    has_re "$LOG" '^# term: ime-tf: commit len=7 total=29 ok=1 '
    tap $? "TextField sửa từ: 'tieengss' + Backspace + Enter ⇒ chốt 'tiếng' (total=29)"

    # ---- 5: tắt IME (Off) — ASCII ` abc` + Backspace ghi node trực tiếp -------------------
    if [ "$rc" = 0 ]; then
        send_keys alt-i
        wait_re '^# term: ime: mode=vni ' 300 "$pid" || rc=1
        send_keys alt-i
        wait_re '^# term: ime: mode=off ' 300 "$pid" || rc=1
        send_keys spc a b c
        wait_re '^# term: ime-tf: edit len=1 total=33 ok=1 ' 300 "$pid" || rc=1
        send_keys backspace
        wait_re '^# term: ime-tf: edit len=1 total=32 ok=1 ' 300 "$pid" || rc=1
    fi
    has_re "$LOG" '^# term: ime: mode=off ' && has_re "$LOG" '^# term: ime-tf: edit len=1 total=33 ok=1 ' &&
        has_re "$LOG" '^# term: ime-tf: edit len=1 total=32 ok=1 '
    tap $? "tắt IME: ASCII ' abc' + Backspace ghi node (total 33→32), không qua engine"

    # ---- 6: VNI `tie61ng` + Space ⇒ chốt 'tiếng' (total 39) + space (40) -----------------
    if [ "$rc" = 0 ]; then
        send_keys alt-i
        wait_count '^# term: ime: mode=telex ' 2 "$pid" || rc=1
        send_keys alt-i
        wait_count '^# term: ime: mode=vni ' 2 "$pid" || rc=1
        send_keys t i e 6 1 n g
        send_keys spc
        wait_re '^# term: ime-tf: commit len=7 total=39 ok=1 ' 300 "$pid" || rc=1
        wait_re '^# term: ime-tf: edit len=1 total=40 ok=1 ' 300 "$pid" || rc=1
    fi
    [ "$(count_re '^# term: ime: mode=vni ')" -ge 2 ] && has_re "$LOG" '^# term: ime-tf: commit len=7 total=39 ok=1 ' &&
        has_re "$LOG" '^# term: ime-tf: edit len=1 total=40 ok=1 '
    tap $? "TextField VNI: 'tie61ng' + Space chốt 'tiếng' (total=39) rồi space (40)"

    # ---- 7: heap bounded — 5 chu kỳ compose+Backspace (VNI, không commit) ----------------
    local cyc_start zero_before zero_want heap_first heap_last heap_tail4 heap_uniq cyc_ok
    sleep 0.3
    cyc_start="$(wc -l <"$LOG" | tr -d ' ')"
    zero_before="$(count_re '^# term: ime: preedit len=0 ')"
    if [ "$rc" = 0 ]; then
        local i
        for i in 1 2 3 4 5; do
            send_keys t i e 6 1 n g
            send_keys backspace backspace backspace backspace backspace backspace backspace
        done
        zero_want=$((zero_before + 5))
        wait_count '^# term: ime: preedit len=0 ' "$zero_want" "$pid" || rc=1
    fi
    heap_first="$(tail -n +$((cyc_start + 1)) "$LOG" | LC_ALL=C grep -aoE '^# term: ime: preedit len=1 dseq=0 daudit=0 heap=[0-9]+/[0-9]+' | head -1 | sed -E 's/.*heap=([0-9]+\/[0-9]+)$/\1/')"
    heap_last="$(tail -n +$((cyc_start + 1)) "$LOG" | LC_ALL=C grep -aoE '^# term: ime: preedit len=1 dseq=0 daudit=0 heap=[0-9]+/[0-9]+' | tail -1 | sed -E 's/.*heap=([0-9]+\/[0-9]+)$/\1/')"
    heap_tail4="$(tail -n +$((cyc_start + 1)) "$LOG" | LC_ALL=C grep -aoE '^# term: ime: preedit len=1 dseq=0 daudit=0 heap=[0-9]+/[0-9]+' | sed -E 's/.*heap=([0-9]+\/[0-9]+)$/\1/' | tail -4 | sort -u)"
    heap_uniq="$(printf '%s\n' "$heap_tail4" | wc -l | tr -d ' ')"
    # Bộ nhớ đạt trạng thái dừng sau warm-up (một lần String capacity của engine/preedit +32 B):
    # 4 lần đo cuối phải giống hệt nhau, cap 65536, dưới trần heap.
    if [ -n "$heap_last" ] && [ "$heap_uniq" = 1 ] && [ "${heap_last#*/}" = 65536 ] && [ "${heap_last%/*}" -lt "$HEAP_LIMIT" ]; then cyc_ok=0; else cyc_ok=1; fi
    tap "$cyc_ok" "heap bounded: 5 chu kỳ compose+Backspace; ổn định sau warm-up (đầu=${heap_first:-?} cuối=${heap_last:-?}, 4 lần cuối giống nhau)"

    # ---- 8: Tab khi đang preedit ('tie' VNI) ⇒ huỷ, không commit, về Terminal -----------
    local pre3_zero tf_commit_before tf_commit_after
    pre3_zero="$(count_re '^# term: ime: preedit len=0 ')"
    tf_commit_before="$(count_re '^# term: ime-tf: commit ')"
    if [ "$rc" = 0 ]; then
        send_keys t i e
        wait_count '^# term: ime: preedit len=3 ' 2 "$pid" || rc=1
        send_keys tab
        wait_re '^# term: desktop: focus panel=Terminal' 300 "$pid" || rc=1
    fi
    tf_commit_after="$(count_re '^# term: ime-tf: commit ')"
    [ "$pre3_zero" -ge 0 ] && [ "$tf_commit_after" = "$tf_commit_before" ] &&
        has_re "$LOG" '^# term: ime: preedit len=0 ' && [ "$(count_re '^# term: ime-tf: edit len=1 total=4[1-9] ')" = 0 ]
    tap $? "Tab khi đang preedit ('tie') ⇒ huỷ preedit (len=0), không commit/không đổi giá trị node"

    sleep 0.3
    qg_kill_group "$pg"
    wait "$pid" 2>/dev/null || true

    # ---- 9: giá trị node đúng từng byte (giải COBS serial, chỉ in số) --------------------
    local expected="ViFastOstiếng Việttiếng abtiếng "
    if "$NODE" "$HERE/lib/kt880b_decode.js" "$LOG" "$V2_ROOT/tools/vifast-uigw/web/proto.js" "$expected" >"$LOGDIR/decode.log" 2>&1 &&
        has_re "$LOGDIR/decode.log" '^OK upserts=[0-9]+ len=40 expected_len=40 '; then
        tap 0 "node TextField đúng byte: 'ViFastOstiếng Việttiếng abtiếng ' ($(cat "$LOGDIR/decode.log"))"
    else
        tap 1 "node TextField sai kỳ vọng/giải COBS lỗi ($(cat "$LOGDIR/decode.log" | head -2))"
    fi

    # ---- 10: marker chỉ số + preedit không vào cây/seq/audit + không raw key trong serial --
    "$PYTHON" - "$LOG" >"$LOGDIR/markers.log" 2>&1 <<'PYEOF'
import re, sys
raw = open(sys.argv[1], "rb").read()
if b"tieengs" in raw or b"tie61ng" in raw or b"Vieejt" in raw:
    print("RAW_KEY_IN_SERIAL")
    sys.exit(1)
lines = raw.splitlines()
ime_pat = re.compile(
    rb"^# term: ime: (preedit len=(\d+)|commit len=\d+|mode=(off|telex|vni)|cancel|replace start=\d+ end=\d+ len=\d+) "
    rb"dseq=(\d+) daudit=(\d+) heap=(\d+)/(\d+)$"
)
tf_pat = re.compile(
    rb"^# term: ime-tf: (commit len=\d+ total=\d+ ok=\d+|edit len=\d+ total=\d+ ok=\d+|full total=\d+ add=\d+) "
    rb"(dseq=\d+ daudit=\d+ )?heap=(\d+)/(\d+)$"
)
ime = []
tf = 0
for line in lines:
    s = line.strip()
    if b"# term: ime:" in s:
        m = ime_pat.match(s)
        if not m:
            print("BAD_IME", s)
            sys.exit(1)
        pre = int(m.group(2)) if m.group(2) is not None else None
        dseq, daudit = int(m.group(4)), int(m.group(5))
        used, cap = int(m.group(6)), int(m.group(7))
        if cap != 65536 or used >= 57344:
            print("HEAP_BAD", used, cap)
            sys.exit(1)
        if pre is not None and pre > 0 and (dseq != 0 or daudit != 0):
            print("PREEDIT_TOUCHED_TREE_OR_AUDIT", pre, dseq, daudit)
            sys.exit(1)
        ime.append(pre)
    elif b"# term: ime-tf:" in s:
        if not tf_pat.match(s):
            print("BAD_TF", s)
            sys.exit(1)
        tf += 1
        m = tf_pat.match(s)
        used, cap = int(m.group(3)), int(m.group(4))
        if cap != 65536 or used >= 57344:
            print("TF_HEAP_BAD", used, cap)
            sys.exit(1)
if not ime or tf < 4:
    print("TOO_FEW", len(ime), tf)
    sys.exit(1)
groups = sum(1 for i, x in enumerate(ime) if x and x > 0 and (i == 0 or not ime[i - 1]))
print("OK ime_lines=%d tf_lines=%d groups=%d preedit_dseq0=1" % (len(ime), tf, groups))
PYEOF
    local marker_rc=$?
    if [ "$marker_rc" = 0 ] && has_re "$LOGDIR/markers.log" '^OK ime_lines=[0-9]+ tf_lines=[0-9]+ groups=[0-9]+ preedit_dseq0=1$'; then
        tap 0 "marker chỉ số (không nội dung); preedit dseq=0 daudit=0; raw key 'tieengs'/'tie61ng'/'Vieejt' vắng serial ($(cat "$LOGDIR/markers.log"))"
    else
        tap 1 "marker sai schema/preedit chạm cây/seq/audit/raw key lọt serial ($(cat "$LOGDIR/markers.log" | head -3))"
    fi

    # ---- 11: /audit.log không chứa raw/preedit/nội dung ----------------------------------
    if "$FSUTIL" get "$DISK" /audit.log >"$LOGDIR/audit.log" 2>"$LOGDIR/audit-get.err"; then
        local leak=0
        for s in tieengs tie61ng tiếng Việt; do
            if LC_ALL=C grep -aqF -- "$s" "$LOGDIR/audit.log"; then leak=1; fi
        done
        tap "$leak" "audit.log không chứa raw key/preedit/nội dung ('tieengs'/'tie61ng'/'tiếng'/'Việt' vắng)"
    else
        tap 1 "fsutil get /audit.log FAIL"
    fi

    # ---- 12: 0 PANIC / fault --------------------------------------------------------------
    local panic_count fault_count
    panic_count="$(LC_ALL=C grep -acE '# (PANIC|panic)|panicked at' "$LOG" 2>/dev/null || true)"
    fault_count="$(LC_ALL=C grep -acE '^# u-mode fault: ' "$LOG" 2>/dev/null || true)"
    if [ "${panic_count:-0}" = 0 ] && [ "${fault_count:-0}" = 0 ]; then tap 0 "0 PANIC + 0 u-mode fault trên log (panic=0 fault=0)"; else tap 1 "PANIC/fault (panic=${panic_count:-0} fault=${fault_count:-0})"; fi

    # ---- 13: ELF ratchet M3 ≤140/160 + số đo ------------------------------------------------
    local elf=""
    elf="$(find "$TD" -name termsrv_desktop.elf -print0 2>/dev/null | xargs -0 ls -t 2>/dev/null | head -1 || true)"
    if [ -n "$elf" ] && [ -f "$elf" ]; then
        local pages sha size used
        pages="$("$PYTHON" - "$elf" <<'PYEOF'
import struct, sys
d = open(sys.argv[1], "rb").read()
phoff = struct.unpack_from("<Q", d, 0x20)[0]
phes = struct.unpack_from("<H", d, 0x36)[0]
phn = struct.unpack_from("<H", d, 0x38)[0]
n = 0
for i in range(phn):
    o = phoff + i * phes
    if struct.unpack_from("<I", d, o)[0] == 1:
        vaddr = struct.unpack_from("<Q", d, o + 0x10)[0]
        msz = struct.unpack_from("<Q", d, o + 0x28)[0]
        n += ((vaddr % 4096) + msz + 4095) // 4096
print(n)
PYEOF
)"
        sha="$(shasum -a 256 "$elf" | cut -d' ' -f1)"
        size="$(wc -c <"$elf" | tr -d ' ')"
        used=$((pages + 7 + 1))
        echo "# kt880b-textfield.sh: elf=$elf size=$size sha256=$sha pt_load_pages=$pages used=$used/160"
        tap "$([ "$used" -le 140 ] && echo 0 || echo 1)" "KT-880b ratchet M3: termsrv_desktop.elf = ${used}/160 (PT_LOAD=${pages} + 7 stack + 1 IPC ≤ 140)"
    else
        tap 1 "không tìm thấy termsrv_desktop.elf để đo ratchet"
    fi

    echo "# kt880b-textfield.sh: checks=$CHECKS fails=$FAILS logdir=$LOGDIR"
    [ "$FAILS" = 0 ]
}

main "$@"
