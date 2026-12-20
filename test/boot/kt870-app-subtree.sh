#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **`KT-870`** — harness QEMU **app bridge user-space** trong ảnh thật
# `product-desktop,app-rig`: `termsrv_desktop.elf` (self-test `app_selftest.rs`) gọi thẳng
# authority app của gateway trong guest, kèm codec `appbr`, subtree/lifecycle/audit bền.
#
# Bố cục:
#   * Ảnh dựng `--features product-desktop,app-rig` (app-rig copy cap bridge ô 49/50/51 sang
#     cnode `termsrv`); harness khác giữ nguyên ảnh (`product-desktop` không bật app-rig ⇒
#     self-test bị bỏ qua vì `NBRecv(50)` = `InvalidCapability`).
#   * Boot đủ blk + net + gpu + rng + bàn phím (như `desktop.sh`); `app_probe` vẫn chạy cô lập.
#   * Chờ marker `# [UIGW] app selftest …` của guest; kiểm từng bước trong serial.
#   * Dừng QEMU (chỉ group của script qua `qemu_guard`), `fsutil get /audit.log` rồi
#     `lib/kt865_audit_check.py --require …` (CRC + hash-chain + summary app_*).
#
# Dùng:
#   bash test/boot/kt870-app-subtree.sh [--no-build] [--logdir <dir>]
#   KT870_SKIP_BUILD=1 bash test/boot/kt870-app-subtree.sh
#   KT870_IMAGE=<ảnh> KT870_FSUTIL=<fsutil> bash test/boot/kt870-app-subtree.sh --no-build
#
# **Không** nằm trong T2 (`test/boot/expected.txt` giữ nguyên; bằng chứng KT-870).
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=../../bin/lib/os-root.sh
. "$HERE/../../bin/lib/os-root.sh"
os_root_init "$HERE"
V2_ROOT="$OS_SRC"
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin:$PATH"
TARGET="riscv64gc-unknown-none-elf"
TD="${CARGO_TARGET_DIR:-$V2_ROOT/kernel/target}"
IMAGE="${KT870_IMAGE:-$TD/$TARGET/release/vifast-kbin-riscv64}"
FSUTIL="${KT870_FSUTIL:-$TD/release/vifast-fsutil}"
LOGDIR="${KT870_LOGDIR:-${V2_RUN_TMP:-${TMPDIR:-/tmp}}/kt870-app-subtree}"
SOCK="${TMPDIR:-/tmp}/kt870-app-subtree-$$.sock"
LOG="$LOGDIR/boot.log"
DISK="$LOGDIR/disk.img"
SKIP_BUILD=0
CHECKS=0
FAILS=0
QEMU=""
SBI=""
PYTHON=""

usage() {
    sed -n '2,20p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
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
            echo "kt870-app-subtree.sh: đối số lạ: $1" >&2
            usage >&2
            exit 2
            ;;
    esac
    shift
done
LOG="$LOGDIR/boot.log"
DISK="$LOGDIR/disk.img"

die() {
    echo "# kt870-app-subtree.sh: $*" >&2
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

has_re() { # <file> <ERE>
    LC_ALL=C grep -aqE -- "$2" "$1" 2>/dev/null
}

has() { # <file> <fixed>
    LC_ALL=C grep -aqF -- "$2" "$1" 2>/dev/null
}

find_tools() {
    command -v qemu-system-riscv64 >/dev/null 2>&1 || die "không có qemu-system-riscv64"
    QEMU="$(command -v qemu-system-riscv64)"
    command -v python3 >/dev/null 2>&1 || die "không có python3"
    PYTHON="$(command -v python3)"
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
    if [ "$SKIP_BUILD" = 1 ] || [ "${KT870_SKIP_BUILD:-0}" = 1 ]; then
        [ -f "$IMAGE" ] || die "thiếu ảnh $IMAGE (bỏ --no-build để dựng)"
        return 0
    fi
    # Ảnh riêng cho app bridge: `product-desktop,app-rig` (không đổi ảnh harness khác).
    (cd "$V2_ROOT/kernel" &&
        CARGO_TARGET_DIR="$TD" cargo build -p vifast-kbin-riscv64 --target "$TARGET" \
            --release --features product-desktop,app-rig) >"$LOGDIR/image-build.log" 2>&1 ||
        die "build ảnh product-desktop,app-rig FAIL (xem $LOGDIR/image-build.log)"
    [ -f "$IMAGE" ] || die "build xong nhưng thiếu ảnh $IMAGE"
}

build_fsutil() {
    [ -x "$FSUTIL" ] && return 0
    (cd "$V2_ROOT" && CARGO_TARGET_DIR="$TD" cargo build --release -p vifast-fsutil) \
        >"$LOGDIR/fsutil-build.log" 2>&1 ||
        die "build vifast-fsutil FAIL (xem $LOGDIR/fsutil-build.log)"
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

main() {
    mkdir -p "$LOGDIR" || die "không tạo được $LOGDIR"
    find_tools
    build_image
    build_fsutil
    [ -f "$IMAGE" ] || die "thiếu ảnh $IMAGE"
    seed_disk "$DISK" || die "seed đĩa bằng vifast-fsutil FAIL"
    rm -f "$LOG" "$SOCK" "$LOGDIR/audit.log" "$LOGDIR/audit-check.log"
    echo "TAP version 13"
    echo "# kt870-app-subtree.sh: image=$IMAGE logdir=$LOGDIR"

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
        die "QEMU không khởi động được (xem $LOG)"
    local pid="$QG_LAST_PID" pg="$QG_LAST_PGID"

    # 1) Boot tới self-test xong (timeout 90 s = 900 decigiest).
    wait_re '^# \[UIGW\] app selftest done ok=1 checks=10$' 900 "$pid" ||
        echo "# kt870: hết giờ/không thấy marker done (log=$LOG)"

    # 2) Đọc marker trước khi dừng QEMU (flush kế tiếp mới in audit-durable/head).
    wait_re '^# \[UIGW\] audit-durable seq=10 ok=1' 100 "$pid" ||
        echo "# kt870: không thấy audit-durable seq=10 (log=$LOG)"
    sleep 0.2
    # Dừng riêng group QEMU của script này (không pkill toàn cục).
    qg_kill_group "$pg"
    wait "$pid" 2>/dev/null || true

    local elf=""
    elf="$(find "$TD" -name termsrv_desktop.elf -print0 2>/dev/null | xargs -0 ls -t 2>/dev/null | head -1 || true)"

    # ---- TAP: boot + rig + self-test app bridge -----------------------------------------
    tap "$([ -f "$LOG" ] && has_re "$LOG" '^# term: desktop=1' && echo 0 || echo 1)" \
        "boot ảnh product-desktop,app-rig lên desktop=1 (termsrv_desktop.elf nạp được)"
    tap "$(has_re "$LOG" '^# product app: bridge copy ok=1 termsrv=[0-9]+ req=49 evt=50 frame=51$' && echo 0 || echo 1)" \
        "KT-886/870: kernel copy đủ 3 cap bridge (ô 49/50/51) sang cnode termsrv"
    tap "$(has_re "$LOG" '^# app: probe slots=19 present=0$' && has_re "$LOG" '^# app: caps req=0 evt=14 frame=0 vspace=18' && echo 0 || echo 1)" \
        "KT-886 giữ nguyên: app_probe cô lập present=0 + cap bridge hợp lệ (req=0 evt=14 frame=0 vspace=18)"
    tap "$(has_re "$LOG" '^# \[UIGW\] audit-recover records=0 torn=0 corrupt=0$' && ! has_re "$LOG" 'audit-head-absent' && has_re "$LOG" '^# \[UIGW\] audit-head v=1 tag=[0-9a-f]{64} seq=0 hash=0{64} len=0$' && echo 0 || echo 1)" \
        "audit bền mở sạch trên đĩa mới + audit-head seq=0 (RNG hoạt động, không đụng cap bridge)"
    tap "$(has_re "$LOG" '^# \[UIGW\] app selftest register ok=1 instance=1 root=[0-9]+ id_count=10 nodes=5$' && echo 0 || echo 1)" \
        "app selftest: Register (appbr roundtrip) cấp block 10 id, quota max_nodes=5, instance 1"
    tap "$(has_re "$LOG" '^# \[UIGW\] app selftest patch ok=1 msg=1 versions=3 seq=[0-9]+$' && has_re "$LOG" '^# \[UIGW\] app selftest events ok=1 total=[0-9]+ upserts=[0-9]+ codec=1$' && echo 0 || echo 1)" \
        "app selftest: Patch 2 node (TextField+Button) + echo TreeUpsert + codec AppEvent"
    tap "$(has_re "$LOG" '^# \[UIGW\] app selftest scope reject=app_out_of_scope seq_same=1$' && echo 0 || echo 1)" \
        "app selftest: node ngoài subtree (parent hệ thống) ⇒ OutOfScope, cây/seq không đổi"
    tap "$(has_re "$LOG" '^# \[UIGW\] app selftest quota reject=app_quota_bytes seq_same=1$' && echo 0 || echo 1)" \
        "app selftest: patch 2 node vượt trần byte ⇒ QuotaBytes nguyên khối, cây/seq không đổi"
    tap "$(has_re "$LOG" '^# \[UIGW\] app selftest timeout removed=1 live=0 tick=100$' && has_re "$LOG" '^# \[UIGW\] app selftest timeout-audit actor=app:1 outcome=allowed summary=app_timeout$' && echo 0 || echo 1)" \
        "app selftest: im lặng 50 tick/now=100 ⇒ auto-teardown subtree (live=0) + audit app_timeout"
    tap "$(has_re "$LOG" '^# \[UIGW\] app selftest late reject=app_not_registered$' && echo 0 || echo 1)" \
        "app selftest: Patch muộn trên kênh đã chết ⇒ NotRegistered (không hồi sinh node)"
    tap "$(has_re "$LOG" '^# \[UIGW\] app selftest restart ok=1 instance=2 root=[0-9]+ live=1$' && has_re "$LOG" '^# \[UIGW\] app selftest close ok=1 live=0 audit=app_close tree=clean$' && echo 0 || echo 1)" \
        "app selftest: kênh 2 register lại block mới + patch + Close sạch (audit app_close, cây invariant)"
    tap "$(has_re "$LOG" '^# \[UIGW\] app selftest done ok=1 checks=10$' && echo 0 || echo 1)" \
        "app selftest: hoàn tất đủ 10 bước"
    tap "$(has_re "$LOG" '^# \[UIGW\] audit seq=[0-9]+ actor=app op=action decision=allow reason=- ticket=-$' && has_re "$LOG" '^# \[UIGW\] audit seq=[0-9]+ actor=app op=action decision=deny reason=app_out_of_scope ticket=-$' && has_re "$LOG" '^# \[UIGW\] audit seq=[0-9]+ actor=app op=action decision=deny reason=app_quota_bytes ticket=-$' && has_re "$LOG" '^# \[UIGW\] audit seq=[0-9]+ actor=app op=action decision=deny reason=app_not_registered ticket=-$' && echo 0 || echo 1)" \
        "audit marker serial: actor=app cho allow/deny (OutOfScope/QuotaBytes/NotRegistered)"
    local dur
    dur="$(LC_ALL=C grep -acE '^# \[UIGW\] audit-durable seq=[0-9]+ ok=1' "$LOG" 2>/dev/null || true)"
    [ "${dur:-0}" -ge 10 ] && dur_ok=0 || dur_ok=1
    tap "$dur_ok" "audit-durable ok=1 cho ≥10 bản ghi app (đo được: ${dur:-0})"
    tap "$(has_re "$LOG" '^# \[UIGW\] audit-head v=1 tag=[0-9a-f]{64} seq=10 hash=[0-9a-f]{64} len=[0-9]+$' && echo 0 || echo 1)" \
        "KT-866b: audit-head seq=10 sau khi 10 bản ghi app được append+sync"
    # 0 PANIC / fault trên console (self-test không được làm chết termsrv).
    local panic_count fault_count
    panic_count="$(LC_ALL=C grep -acE '# (PANIC|panic)|panicked at' "$LOG" 2>/dev/null || true)"
    fault_count="$(LC_ALL=C grep -acE '^# u-mode fault: ' "$LOG" 2>/dev/null || true)"
    if [ "${panic_count:-0}" = 0 ] && [ "${fault_count:-0}" = 0 ]; then pf_ok=0; else pf_ok=1; fi
    tap "$pf_ok" "0 PANIC + 0 u-mode fault trên log (đo được: panic=${panic_count:-0} fault=${fault_count:-0})"

    # ---- Đọc /audit.log từ đĩa bằng fsutil; kiểm CRC/hash-chain/summary app_* -----------
    if "$FSUTIL" get "$DISK" /audit.log >"$LOGDIR/audit.log" 2>"$LOGDIR/fsutil-get.err"; then
        "$PYTHON" "$HERE/lib/kt865_audit_check.py" "$LOGDIR/audit.log" \
            --require 'app_register ch=1' \
            --require 'app_register ch=2' \
            --require 'app_patch ops=2' \
            --require 'app_patch ops=1' \
            --require 'app_patch reject=OutOfScope' \
            --require 'app_patch reject=QuotaBytes' \
            --require 'app_patch reject=NotRegistered' \
            --require 'app_timeout nodes=4' \
            --require 'app_close nodes=2' \
            >"$LOGDIR/audit-check.log" 2>&1
        audit_rc=$?
        tap "$([ "$audit_rc" = 0 ] && echo 0 || echo 1)" \
            "fsutil get /audit.log + kt865_audit_check: CRC/hash-chain sạch + đủ summary app_* ($(tr '\n' ' ' <"$LOGDIR/audit-check.log"))"
    else
        tap 1 "fsutil get /audit.log FAIL (xem $LOGDIR/fsutil-get.err)"
    fi

    # ---- Bằng chứng ratchet (đọc từ tệp ELF, không phải số viết tay) --------------------
    if [ -n "$elf" ] && [ -f "$elf" ]; then
        local pages sha size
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
        msz = struct.unpack_from("<Q", d, o + 0x28)[0]
        n += (msz + 4095) // 4096
print(n)
PYEOF
)"
        sha="$(shasum -a 256 "$elf" | cut -d' ' -f1)"
        size="$(wc -c <"$elf" | tr -d ' ')"
        echo "# kt870-app-subtree.sh: elf=$elf size=$size sha256=$sha pt_load_pages=$pages used=$((pages + 7 + 1))/160"
        [ "$pages" -le 152 ] || tl_ok=1
        tap "$([ "$pages" -le 152 ] && echo 0 || echo 1)" \
            "KT-888 ratchet: termsrv_desktop.elf PT_LOAD=${pages} + 7 stack + 1 IPC = $((pages + 8))/160 (≤ 160)"
    else
        tap 1 "không tìm thấy termsrv_desktop.elf để đo ratchet"
    fi

    echo "# kt870-app-subtree.sh: checks=$CHECKS fails=$FAILS logdir=$LOGDIR"
    [ "$FAILS" = 0 ]
}

main "$@"
