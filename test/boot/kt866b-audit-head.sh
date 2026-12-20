#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **`KT-866b`** — harness QEMU standalone cho head ngoài/anchor/verifier (AUD-10..19, 23, 27, 28):
# ảnh `product-desktop` thật, RNG guest (`virtio-rng-pci`), audit bền, marker
# `# [UIGW] audit-head v=1 tag=<64 hex> seq=<u64> hash=<64 hex> len=<u64>`; CLI host
# `vifast-uigw audit-verify` (extractor pin tag + anchor store bền + verifier).
#
# # Các pha
#  1. Boot 1 (đĩa seed, RNG): boot head `seq=0` phát **trước** `# [UIGW] ready`; `tab` ⇒ audit
#     `seq=1`; `down` ⇒ audit `seq=2`; mỗi record có `audit-durable seq=N ok=1` rồi
#     `audit-head … seq=N` (head chỉ sau sync). Dừng QEMU, `fsutil get /audit.log`, CLI verify
#     `--init-anchor` ⇒ `OK` + tạo anchor; chạy lại ⇒ `OK` (`anchor_seq=2`).
#  2. Tag boot **không** có trong `/audit.log` (hex lẫn 32 B thô) và không xuất hiện trên dòng
#     serial khác marker head; JSON/stderr CLI không in tag.
#  3. Gỉa/cắt đuôi trên bản trích: sửa payload bản ghi 2 + CRC đúng ⇒ `TAMPER` (exit 2); cắt còn
#     bản ghi 1 ⇒ `TRUNCATED` (exit 2); thêm đuôi cụt ⇒ `TORN` (exit 3); anchor không đổi sau
#     các lần fail.
#  4. Boot 2 trên cùng đĩa sau khi host `fsutil truncate /audit.log` về bản ghi 1: guest
#     `audit-recover records=1`, head boot mới `seq=1`, tag mới; verify với anchor cũ ⇒
#     `ROLLBACK` (exit 2), anchor không bị ghi đè (AUD-15/QEMU 2 boot).
#  5. Boot âm **không** `virtio-rng-pci`: desktop vẫn lên, `tab` ⇒ `audit-durable seq=1 ok=1`,
#     `# [UIGW] audit-head-absent err=no-rng`, **0** marker `audit-head v=1` (fail-closed), audit
#     log vẫn hợp lệ; verify không head/anchor ⇒ `NO_ANCHOR` (exit 3).
#
# Không thêm bước T2 (T2 vẫn 118); harness standalone. QEMU tuần tự, chỉ kill process group do
# `qemu_guard.sh` của script này tạo; không `pkill -f qemu-system`.
#
# Dùng:
#   bash test/boot/kt866b-audit-head.sh [--image <ảnh>] [--no-build] [--logdir <dir>]
# Môi trường: KT866B_TARGET (mặc định target-task/kt866b), KT866B_SKIP_BUILD=1, KT866B_IMAGE,
#   KT866B_FSUTIL, KT866B_UIGW, KT866B_LOGDIR.
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=../../bin/lib/os-root.sh
. "$HERE/../../bin/lib/os-root.sh"
os_root_init "$HERE"
V2_ROOT="$OS_SRC"
REPO_ROOT="$OS_ROOT"
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin:$PATH"

TARGET="riscv64gc-unknown-none-elf"
KT866B_TARGET="${KT866B_TARGET:-target-task/kt866b}"
case "$KT866B_TARGET" in
    /*) TD="$KT866B_TARGET" ;;
    *) TD="$V2_ROOT/$KT866B_TARGET" ;;
esac
IMG_DIR="$TD/$TARGET/release"
IMAGE="${KT866B_IMAGE:-}"
FEATURES="product-desktop"
LOGDIR="${KT866B_LOGDIR:-$TD/logs}"
BUILD=1
[ "${KT866B_SKIP_BUILD:-0}" = 1 ] && BUILD=0
FSUTIL="${KT866B_FSUTIL:-$TD/release/vifast-fsutil}"
UIGW="${KT866B_UIGW:-$TD/release/vifast-uigw}"
PY=""
QEMU=""
SBI=""
CHECKS=0
FAILS=0
TMP=""
QG_INIT=0
BOOT_PID=""
BOOT_PGID=""
BOOT_LOG=""
VJSON=""
VRC=0

usage() {
    cat <<'EOF'
Dùng: bash test/boot/kt866b-audit-head.sh [--image <ảnh>] [--no-build] [--logdir <dir>] [--help]
Môi trường: KT866B_TARGET (mặc định target-task/kt866b), KT866B_SKIP_BUILD=1, KT866B_IMAGE,
            KT866B_FSUTIL, KT866B_UIGW, KT866B_LOGDIR.
EOF
}

while [ $# -gt 0 ]; do
    case "$1" in
        --image)
            [ $# -ge 2 ] || { usage >&2; exit 2; }
            IMAGE="$2"
            BUILD=0
            shift 2
            ;;
        --no-build)
            BUILD=0
            shift
            ;;
        --logdir)
            [ $# -ge 2 ] || { usage >&2; exit 2; }
            LOGDIR="$2"
            shift 2
            ;;
        --help | -h)
            usage
            exit 0
            ;;
        *)
            usage >&2
            exit 2
            ;;
    esac
done

die() {
    echo "kt866b-audit-head.sh: $*" >&2
    exit 2
}

tap() { # <0|1> <mô tả>
    CHECKS=$((CHECKS + 1))
    if [ "$1" = 0 ]; then
        echo "ok $CHECKS $2"
    else
        echo "not ok $CHECKS $2"
        FAILS=$((FAILS + 1))
    fi
}

has() { LC_ALL=C grep -aEq -- "$2" "$1" 2>/dev/null; }
has_fixed() { LC_ALL=C grep -aFq -- "$2" "$1" 2>/dev/null; }

find_tools() {
    QEMU="$(command -v qemu-system-riscv64 || true)"
    [ -n "$QEMU" ] || die "không có qemu-system-riscv64"
    PY="$(command -v python3.12 || command -v python3.11 || command -v python3 || true)"
    [ -n "$PY" ] || die "không có python3"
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
    if [ -z "$IMAGE" ]; then
        if [ "$BUILD" = 1 ]; then
            mkdir -p "$LOGDIR" || die "không tạo được $LOGDIR"
            echo "# kt866b-audit-head.sh: build $TARGET release features=$FEATURES (TD=$TD)"
            (
                cd "$V2_ROOT" && CARGO_TARGET_DIR="$TD" cargo build --manifest-path kernel/Cargo.toml \
                    -p vifast-kbin-riscv64 --bin vifast-kbin-riscv64 --target "$TARGET" --release \
                    --features "$FEATURES"
            ) >"$LOGDIR/build.log" 2>&1 || die "build ảnh FAIL (xem $LOGDIR/build.log)"
            grep -a 'KT-888 ratchet termsrv_desktop.elf' "$LOGDIR/build.log" | tail -1 || true
        fi
        IMAGE="$IMG_DIR/vifast-kbin-riscv64"
    fi
    [ -x "$IMAGE" ] || die "không thấy ảnh $IMAGE"
    if [ ! -x "$FSUTIL" ]; then
        mkdir -p "$LOGDIR" || die "không tạo được $LOGDIR"
        (
            cd "$V2_ROOT" && CARGO_TARGET_DIR="$TD" cargo build --release -p vifast-fsutil
        ) >"$LOGDIR/fsutil-build.log" 2>&1 || die "build vifast-fsutil FAIL"
    fi
    [ -x "$FSUTIL" ] || die "không thấy vifast-fsutil: $FSUTIL"
    if [ ! -x "$UIGW" ]; then
        mkdir -p "$LOGDIR" || die "không tạo được $LOGDIR"
        (
            cd "$V2_ROOT" && CARGO_TARGET_DIR="$TD" cargo build --release -p vifast-uigw
        ) >"$LOGDIR/uigw-build.log" 2>&1 || die "build vifast-uigw FAIL"
    fi
    [ -x "$UIGW" ] || die "không thấy vifast-uigw: $UIGW"
    echo "# kt866b-audit-head.sh: image=$IMAGE sha256_16=$(shasum -a 256 "$IMAGE" 2>/dev/null | cut -c1-16) uigw=$UIGW"
}

seed_disk() { # <disk>
    local disk="$1"
    printf 'ViFast desktop\n' >"$TMP/hello.txt"
    printf 'notes' >"$TMP/notes.txt"
    rm -f "$disk"
    dd if=/dev/zero of="$disk" bs=1024 count=4096 >/dev/null 2>&1 || return 1
    "$FSUTIL" mkfs "$disk" >/dev/null || return 1
    "$FSUTIL" put-file "$disk" /hello.txt "$TMP/hello.txt" >/dev/null || return 1
    "$FSUTIL" put-file "$disk" /notes.txt "$TMP/notes.txt" >/dev/null || return 1
    [ "$("$FSUTIL" get "$disk" /hello.txt 2>/dev/null)" = "ViFast desktop" ] || return 1
}

wait_re() { # <log> <regex> <limit_ds>
    local log="$1" re="$2" limit="$3" i=0
    while [ "$i" -lt "$limit" ]; do
        has "$log" "$re" && return 0
        kill -0 "$BOOT_PID" 2>/dev/null || return 1
        sleep 0.1
        i=$((i + 1))
    done
    return 1
}

stop_boot() {
    [ -n "$BOOT_PGID" ] && qg_kill_group "$BOOT_PGID" 2>/dev/null
    [ -n "$BOOT_PID" ] && wait "$BOOT_PID" 2>/dev/null
    BOOT_PID=""
    BOOT_PGID=""
}

sendkey() { # <sock> <key>
    "$PY" - "$1" "$2" <<'PY'
import socket, sys, time
s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
s.settimeout(5.0)
s.connect(sys.argv[1])
buf = b""
deadline = time.time() + 5
while b"(qemu)" not in buf and time.time() < deadline:
    buf += s.recv(4096)
s.sendall(("sendkey %s\n" % sys.argv[2]).encode())
buf = b""
deadline = time.time() + 5
while b"(qemu)" not in buf and time.time() < deadline:
    buf += s.recv(4096)
s.close()
PY
}

boot_start() { # <tag> <disk> <serial> <sock> <with_rng 0|1>
    local tag="$1" disk="$2" log="$3" sock="$4" with_rng="$5"
    rm -f "$sock" "$log"
    local args=(-machine virt,aia=none,aclint=on -bios "$SBI" -kernel "$IMAGE" -nographic
        -cpu rv64 -m 128M -smp 1 -no-reboot
        -drive "file=$disk,if=none,id=d0,format=raw" -device virtio-blk-pci,drive=d0
        -netdev user,id=n0 -device virtio-net-pci,netdev=n0
        -device virtio-gpu-pci)
    if [ "$with_rng" = 1 ]; then
        args+=(-device virtio-rng-pci)
    fi
    args+=(-device virtio-keyboard-pci -display none -monitor "unix:$sock,server=on,wait=off")
    BOOT_LOG="$log"
    if ! qg_start "$log" 900 "$QEMU" "${args[@]}"; then
        echo "# boot${tag}: qg_start FAIL (err=${QG_START_ERR:-?})" >&2
        return 1
    fi
    BOOT_PID="$QG_LAST_PID"
    BOOT_PGID="$QG_LAST_PGID"
    echo "# boot${tag}: qemu pid=$BOOT_PID pgid=${BOOT_PGID:-?} serial=$log"
    return 0
}

wait_boot_ready() { # <log> [with_rng]
    local log="$1" with_rng="${2:-1}"
    if [ "$with_rng" = 1 ]; then
        wait_re "$log" '# rng: .*ok=1' 200 || return 1
    else
        wait_re "$log" '# rng: nodev' 100 || return 1
    fi
    wait_re "$log" '^# term: desktop=1' 400 || return 1
    wait_re "$log" '^# \[UIGW\] ready' 200 || return 1
    wait_re "$log" 'shell>' 200 || return 1
    return 0
}

verify_case() { # <label> <want_rc> <want_status> <outprefix> <args...>
    local label="$1" want_rc="$2" want_status="$3" out="$4"
    shift 4
    "$UIGW" audit-verify "$@" >"$out.json" 2>"$out.err"
    VRC=$?
    VJSON="$(cat "$out.json" 2>/dev/null || true)"
    echo "# verify $label: rc=$VRC json=$VJSON"
    if [ "$VRC" = "$want_rc" ] && printf '%s' "$VJSON" | grep -aq "\"status\":\"$want_status\""; then
        tap 0 "$label (rc=$want_rc status=$want_status)"
        return 0
    fi
    tap 1 "$label (rc=$VRC want=$want_rc status=$want_status json=$VJSON)"
    return 1
}

json_has() { printf '%s' "$VJSON" | grep -aq -- "$1"; }

line_no() { # <log> <regex> — dòng đầu khớp
    grep -anE -- "$2" "$1" 2>/dev/null | head -1 | cut -d: -f1
}

run_positive() {
    local disk="$TMP/disk-pos.img" sock1="$TMP/mon1.sock" sock2="$TMP/mon2.sock"
    local log1="$LOGDIR/boot1.log" log2="$LOGDIR/boot2.log"
    local audit1="$LOGDIR/audit-boot1.log" audit2="$LOGDIR/audit-boot2.log"
    local anchor="$LOGDIR/anchor.txt"
    local prefix="$LOGDIR/audit-boot1-prefix.log"
    local tampered="$LOGDIR/audit-boot1-tamper.log" torn="$LOGDIR/audit-boot1-torn.log"
    local anchor_sha=""
    # Anchor là theo đĩa/seat: mỗi lần chạy seed đĩa mới ⇒ xoá anchor cũ của lần chạy trước.
    rm -f "$anchor"
    seed_disk "$disk" || die "seed đĩa dương FAIL"

    # ---------------------------------------------------------------- Boot 1
    boot_start 1 "$disk" "$log1" "$sock1" 1 || die "boot 1 không khởi động được"
    local ready=0
    if wait_boot_ready "$log1" 1; then ready=1; fi
    tap $([ "$ready" = 1 ] && echo 0 || echo 1) "boot1-ready (rng ok=1 + desktop=1 + UIGW ready + shell>)"

    local boot_head_line ready_line
    boot_head_line="$(line_no "$log1" '^# \[UIGW\] audit-head v=1 ')"
    ready_line="$(line_no "$log1" '^# \[UIGW\] ready')"
    if [ -n "$boot_head_line" ] && [ -n "$ready_line" ] && [ "$boot_head_line" -lt "$ready_line" ] &&
        has "$log1" '^# \[UIGW\] audit-head v=1 tag=[0-9a-f]{64} seq=0 hash=0000000000000000000000000000000000000000000000000000000000000000 len=0$'; then
        tap 0 "boot1-head-truoc-ready (seq=0 hash=GENESIS len=0; head_line=$boot_head_line < ready_line=$ready_line)"
    else
        tap 1 "boot1-head-truoc-ready (head_line=${boot_head_line:-none} ready_line=${ready_line:-none})"
    fi

    sendkey "$sock1" tab || true
    local d1=0 h1=0
    if wait_re "$log1" '# \[UIGW\] audit-durable seq=1 ok=1([[:space:]]|$)' 200 &&
        wait_re "$log1" '^# \[UIGW\] audit-head v=1 tag=[0-9a-f]{64} seq=1 hash=[0-9a-f]{64} len=[0-9]+$' 100; then
        d1="$(line_no "$log1" '# \[UIGW\] audit-durable seq=1 ok=1([[:space:]]|$)')"
        h1="$(line_no "$log1" '^# \[UIGW\] audit-head v=1 tag=[0-9a-f]{64} seq=1 hash=')"
    fi
    if [ -n "$d1" ] && [ -n "$h1" ] && [ "$d1" -lt "$h1" ]; then
        tap 0 "boot1-tab-durable-seq1-roi-head-seq1 (durable_line=$d1 < head_line=$h1)"
    else
        tap 1 "boot1-tab-durable-seq1-roi-head-seq1 (d1=${d1:-none} h1=${h1:-none})"
    fi

    sendkey "$sock1" down || true
    local d2=0 h2=0
    if wait_re "$log1" '# \[UIGW\] audit-durable seq=2 ok=1([[:space:]]|$)' 200 &&
        wait_re "$log1" '^# \[UIGW\] audit-head v=1 tag=[0-9a-f]{64} seq=2 hash=[0-9a-f]{64} len=[0-9]+$' 100; then
        d2="$(line_no "$log1" '# \[UIGW\] audit-durable seq=2 ok=1([[:space:]]|$)')"
        h2="$(line_no "$log1" '^# \[UIGW\] audit-head v=1 tag=[0-9a-f]{64} seq=2 hash=')"
    fi
    if [ -n "$d2" ] && [ -n "$h2" ] && [ "$d2" -lt "$h2" ]; then
        tap 0 "boot1-down-durable-seq2-roi-head-seq2 (durable_line=$d2 < head_line=$h2)"
    else
        tap 1 "boot1-down-durable-seq2-roi-head-seq2 (d2=${d2:-none} h2=${h2:-none})"
    fi

    local head_count valid_count tags seqs
    head_count="$(grep -acE '^# \[UIGW\] audit-head ' "$log1" 2>/dev/null | tr -d ' ')"
    valid_count="$(grep -acE '^# \[UIGW\] audit-head v=1 tag=[0-9a-f]{64} seq=[0-9]+ hash=[0-9a-f]{64} len=[0-9]+$' "$log1" 2>/dev/null | tr -d ' ')"
    tags="$(grep -aoE '^# \[UIGW\] audit-head v=1 tag=[0-9a-f]{64}' "$log1" 2>/dev/null | sed 's/.*tag=//' | sort -u | wc -l | tr -d ' ')"
    seqs="$(grep -aoE '^# \[UIGW\] audit-head v=1 tag=[0-9a-f]{64} seq=[0-9]+' "$log1" 2>/dev/null | sed 's/.*seq=//' | tr '\n' ',' | sed 's/,$//')"
    if [ "$head_count" = 3 ] && [ "$valid_count" = 3 ] && [ "$tags" = 1 ] && [ "$seqs" = "0,1,2" ]; then
        tap 0 "boot1-head-format-va-thu-tu (count=$head_count seqs=$seqs tags=$tags)"
    else
        tap 1 "boot1-head-format-va-thu-tu (count=$head_count valid=$valid_count seqs=$seqs tags=$tags)"
    fi
    if has "$log1" '^# \[UIGW\] audit-recover records=0 torn=0 corrupt=0$' &&
        has "$log1" '# \[UIGW\] audit-durable seq=1 ok=1([[:space:]]|$)' &&
        has "$log1" '# \[UIGW\] audit-durable seq=2 ok=1([[:space:]]|$)' &&
        ! has "$log1" 'audit-head-absent'; then
        tap 0 "boot1-marker-cu-giu-nguyen (audit-recover + audit-durable seq=1/2 + 0 audit-head-absent)"
    else
        tap 1 "boot1-marker-cu-giu-nguyen"
    fi

    stop_boot
    local get_ok=0
    if "$FSUTIL" get "$disk" /audit.log >"$audit1" 2>"$LOGDIR/fsutil-get1.err"; then
        get_ok=1
    fi
    tap $([ "$get_ok" = 1 ] && echo 0 || echo 1) "boot1-audit-log-host-get (size=$(wc -c <"$audit1" 2>/dev/null | tr -d ' '))"

    # Audit log thật: 2 bản ghi; verify --init-anchor tạo baseline; chạy lại OK.
    verify_case "boot1-verify-init-anchor" 0 OK "$LOGDIR/verify-boot1-init" \
        --log "$audit1" --serial "$log1" --anchor "$anchor" --init-anchor
    if json_has '"records":2' && json_has '"last_seq":2' && json_has '"anchor_seq":0' &&
        json_has '"torn_tail":false' && json_has '"corrupt":0' && json_has '"legacy":false' &&
        json_has '"tag_seen":true' && json_has '"anchor_updated":true'; then
        tap 0 "boot1-verify-json-du-truong (records=2 last_seq=2 anchor_seq=0 tag_seen=true anchor_updated=true)"
    else
        tap 1 "boot1-verify-json-du-truong ($VJSON)"
    fi
    verify_case "boot1-verify-lan-hai-ok" 0 OK "$LOGDIR/verify-boot1-again" \
        --log "$audit1" --serial "$log1" --anchor "$anchor"
    if json_has '"anchor_seq":2' && json_has '"unanchored_tail":false'; then
        tap 0 "boot1-verify-anchor-seq2 (anchor bền đọc lại)"
    else
        tap 1 "boot1-verify-anchor-seq2 ($VJSON)"
    fi
    local tag1
    tag1="$(grep -aoE '^# \[UIGW\] audit-head v=1 tag=[0-9a-f]{64}' "$log1" 2>/dev/null | head -1 | sed 's/.*tag=//')"
    local tag_ok=0
    if [ "${#tag1}" = 64 ] &&
        ! grep -aq "$tag1" "$audit1" &&
        "$PY" - "$tag1" "$audit1" <<'PY'
import sys
tag = bytes.fromhex(sys.argv[1])
data = open(sys.argv[2], "rb").read()
raise SystemExit(0 if tag not in data and sys.argv[1].encode() not in data else 1)
PY
    then
        tag_ok=1
    fi
    tap $([ "$tag_ok" = 1 ] && echo 0 || echo 1) "boot1-tag-khong-co-trong-audit-log (len=${#tag1} hex+32B thô)"
    local raw_tag_ok=1
    if [ "${#tag1}" = 64 ] && "$PY" - "$tag1" "$log1" <<'PY'
import sys
tag = bytes.fromhex(sys.argv[1])
data = open(sys.argv[2], "rb").read()
raise SystemExit(0 if tag not in data else 1)
PY
    then
        raw_tag_ok=0
    fi
    tap $([ "$raw_tag_ok" = 0 ] && echo 0 || echo 1) "boot1-tag-32B-tho-khong-o-serial-khac (0 trong COBS/Event/native/log)"
    local bad_tag_lines
    bad_tag_lines="$(grep -a "$tag1" "$log1" 2>/dev/null | grep -avc '^# \[UIGW\] audit-head v=1 ' | tr -d ' ')"
    if [ -n "$tag1" ] && [ "$bad_tag_lines" = 0 ]; then
        tap 0 "boot1-tag-chi-o-dong-audit-head-tren-serial"
    else
        tap 1 "boot1-tag-chi-o-dong-audit-head-tren-serial (bad_lines=${bad_tag_lines:-?})"
    fi
    if ! grep -aq "$tag1" "$LOGDIR/verify-boot1-init.json" "$LOGDIR/verify-boot1-init.err" "$LOGDIR/verify-boot1-again.json" "$LOGDIR/verify-boot1-again.err"; then
        tap 0 "boot1-tag-khong-o-json-stderr-cli"
    else
        tap 1 "boot1-tag-khong-o-json-stderr-cli"
    fi
    anchor_sha="$(shasum -a 256 "$anchor" | cut -d' ' -f1)"

    # ---------------------------------------------------------------- Gỉa/cắt trên bản trích
    "$PY" "$HERE/lib/kt866b_audit_fixture.py" mutate-tamper "$audit1" "$tampered" ||
        die "không tạo được fixture tamper"
    verify_case "boot1-tamper-payload-crc-dung" 2 TAMPER "$LOGDIR/verify-tamper" \
        --log "$tampered" --serial "$log1" --anchor "$anchor"
    if json_has '"corrupt":1'; then
        tap 0 "boot1-tamper-bao-corrupt=1"
    else
        tap 1 "boot1-tamper-bao-corrupt=1 ($VJSON)"
    fi
    "$PY" "$HERE/lib/kt866b_audit_fixture.py" prefix "$audit1" "$prefix" 1 ||
        die "không tạo được fixture prefix"
    verify_case "boot1-cat-duoi-truncated" 2 TRUNCATED "$LOGDIR/verify-truncated" \
        --log "$prefix" --serial "$log1" --anchor "$anchor"
    "$PY" "$HERE/lib/kt866b_audit_fixture.py" torn "$audit1" "$torn" 2 ||
        die "không tạo được fixture torn"
    verify_case "boot1-duoi-cut-torn" 3 TORN "$LOGDIR/verify-torn" \
        --log "$torn" --serial "$log1" --anchor "$anchor"
    if json_has '"torn_tail":true' && json_has '"corrupt":0'; then
        tap 0 "boot1-torn-tach-khoi-tamper (corrupt=0)"
    else
        tap 1 "boot1-torn-tach-khoi-tamper ($VJSON)"
    fi
    if [ "$(shasum -a 256 "$anchor" | cut -d' ' -f1)" = "$anchor_sha" ]; then
        tap 0 "anchor-khong-doi-sau-verify-fail"
    else
        tap 1 "anchor-khong-doi-sau-verify-fail"
    fi

    # ---------------------------------------------------------------- Boot 2: rollback sau reboot
    local prefix_size
    prefix_size="$("$PY" "$HERE/lib/kt866b_audit_fixture.py" size-prefix "$audit1" 1)" ||
        die "không tính được size prefix"
    "$FSUTIL" truncate "$disk" /audit.log "$prefix_size" >/dev/null ||
        die "fsutil truncate /audit.log FAIL"
    echo "# boot2: host truncate /audit.log -> $prefix_size byte (1 bản ghi)"
    boot_start 2 "$disk" "$log2" "$sock2" 1 || die "boot 2 không khởi động được"
    local ready2=0
    if wait_boot_ready "$log2" 1; then ready2=1; fi
    tap $([ "$ready2" = 1 ] && echo 0 || echo 1) "boot2-ready-sau-truncate (desktop + UIGW ready)"
    if has "$log2" '^# \[UIGW\] audit-recover records=1 torn=0 corrupt=0$' &&
        has "$log2" '^# \[UIGW\] audit-head v=1 tag=[0-9a-f]{64} seq=1 hash=[0-9a-f]{64} len=[0-9]+$'; then
        tap 0 "boot2-recover-1-va-head-seq1 (tag boot mới)"
    else
        tap 1 "boot2-recover-1-va-head-seq1"
    fi
    stop_boot
    local get2=0
    if "$FSUTIL" get "$disk" /audit.log >"$audit2" 2>/dev/null; then get2=1; fi
    tap $([ "$get2" = 1 ] && echo 0 || echo 1) "boot2-audit-log-host-get (size=$(wc -c <"$audit2" 2>/dev/null | tr -d ' '))"
    verify_case "boot2-verify-rollback-anchor-cu" 2 ROLLBACK "$LOGDIR/verify-boot2" \
        --log "$audit2" --serial "$log2" --anchor "$anchor"
    if json_has '"anchor_seq":2' && json_has '"records":1' && json_has '"last_seq":1' && json_has '"tag_seen":true'; then
        tap 0 "boot2-rollback-json (anchor_seq=2 records=1 last_seq=1 tag_seen=true)"
    else
        tap 1 "boot2-rollback-json ($VJSON)"
    fi
    if [ "$(shasum -a 256 "$anchor" | cut -d' ' -f1)" = "$anchor_sha" ]; then
        tap 0 "boot2-anchor-khong-bi-ghi-de-giam-seq"
    else
        tap 1 "boot2-anchor-khong-bi-ghi-de-giam-seq"
    fi
    if ! has "$log1" 'PANIC:' && ! has "$log2" 'PANIC:'; then
        tap 0 "positive-both-boots-no-panic"
    else
        tap 1 "positive-both-boots-no-panic"
    fi
}

run_negative() {
    local disk="$TMP/disk-neg.img" sock="$TMP/mon-neg.sock" log="$LOGDIR/negative.log"
    local audit="$LOGDIR/audit-negative.log"
    rm -f "$LOGDIR/anchor-negative.txt"
    seed_disk "$disk" || die "seed đĩa âm FAIL"
    boot_start neg "$disk" "$log" "$sock" 0 || die "boot âm không khởi động được"
    local ready=0
    if wait_boot_ready "$log" 0; then ready=1; fi
    tap $([ "$ready" = 1 ] && echo 0 || echo 1) "negative-ready-no-rng (rng nodev + desktop + shell>)"
    sendkey "$sock" tab || true
    wait_re "$log" '# \[UIGW\] audit-durable seq=1 ok=1([[:space:]]|$)' 200 || true
    if has "$log" '^# \[UIGW\] audit-head-absent err=no-rng$' &&
        has "$log" '# \[UIGW\] audit-durable seq=1 ok=1([[:space:]]|$)' &&
        ! has "$log" '^# \[UIGW\] audit-head v=1 '; then
        tap 0 "negative-fail-closed-khong-head (audit-head-absent err=no-rng; 0 audit-head v=1; audit-durable ok=1)"
    else
        tap 1 "negative-fail-closed-khong-head"
    fi
    stop_boot
    local get_ok=0
    if "$FSUTIL" get "$disk" /audit.log >"$audit" 2>/dev/null; then get_ok=1; fi
    tap $([ "$get_ok" = 1 ] && echo 0 || echo 1) "negative-audit-log-host-get (size=$(wc -c <"$audit" 2>/dev/null | tr -d ' '))"
    verify_case "negative-verify-no-head-no-anchor" 3 NO_ANCHOR "$LOGDIR/verify-negative" \
        --log "$audit" --serial "$log" --anchor "$LOGDIR/anchor-negative.txt"
    if json_has '"tag_seen":false' && json_has '"records":1'; then
        tap 0 "negative-json-tag_seen=false records=1"
    else
        tap 1 "negative-json-tag_seen=false records=1 ($VJSON)"
    fi
    if ! has "$log" 'PANIC:'; then
        tap 0 "negative-no-panic"
    else
        tap 1 "negative-no-panic"
    fi
}

main() {
    mkdir -p "$LOGDIR" || die "không tạo được $LOGDIR"
    find_tools
    build_image
    TMP="$(mktemp -d "${TMPDIR:-/tmp}/kt866b-audit-head.XXXXXX")" || die "không tạo được tmp"
    # shellcheck source=/dev/null
    . "$HERE/qemu_guard.sh"
    QG_DIR="$TMP"
    QG_LOG="$LOGDIR/qemu_guard.log"
    export QG_DIR QG_LOG
    qg_init || die "qemu_guard: không khởi tạo được"
    QG_INIT=1
    cleanup_all() {
        stop_boot
        [ "$QG_INIT" = 1 ] && qg_cleanup 2>/dev/null
        [ -n "$TMP" ] && rm -rf "$TMP"
    }
    trap cleanup_all EXIT INT TERM
    echo "TAP version 13"
    run_positive
    run_negative
    cleanup_all
    trap - EXIT INT TERM
    echo "# kt866b-audit-head.sh: logdir=$LOGDIR"
    echo "1..$CHECKS"
    if [ "$FAILS" -ne 0 ]; then
        echo "# kt866b-audit-head.sh: $FAILS/$CHECKS phép kiểm ĐỎ" >&2
        exit 1
    fi
    echo "# kt866b-audit-head.sh: $CHECKS/$CHECKS phép kiểm xanh"
    exit 0
}

main "$@"
