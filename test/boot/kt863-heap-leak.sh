#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **`KT-863`** — `kt863-heap-leak.sh`: stress + leak-slope + heap headroom của app desktop dài hạn
# trên ảnh `product-desktop` (0 sửa guest/ELF; harness ngoài T2, 1 QEMU).
#
# # Phạm vi trung thực
#
# * 1 tiến trình `termsrv_desktop.elf` (heap 64 KiB, free-list `rt_freelist` từ KT-862) chạy
#   dài hạn; driver [`lib/kt863_heap_leak.py`](lib/kt863_heap_leak.py) gõ `echo <tag>` vào
#   Terminal qua QMP (từng phím, có khoảng nghỉ để không tràn virtqueue input), chờ marker
#   `# shell: echo <tag>` rồi đọc `# [UIGW] stats ... heap=<used>/<cap>` **sau** marker đó.
# * Warm-up `w01..` ngoài chu kỳ đo (cấp phát một lần của đường terminal/gateway); đo
#   `h01..h<cycles>` (mặc định 40): mỗi chu kỳ tạo một Upsert Terminal thật + một dòng stats.
# * Kiểm: (1) boot + `ready heap`; (2) đủ chu kỳ, QEMU còn sống, 0 `# u1a: alloc fail`/panic;
#   (3) leak-slope: `heap` đầu == cuối, `delta=0`, `slope=0.00 B/chu kỳ`; (4) headroom:
#   `cap=65536`, `peak < 57344` (cùng ngưỡng 56 KiB của `editor.sh`/`desktop-sync.sh`), báo
#   `headroom` byte; (5) `seq` tăng mỗi chu kỳ (hoạt động gateway thật, không phải no-op).
# * **Không** phải bước T2; không thêm T2; không sửa `user/runtime`/guest. ELF chỉ được **đọc**
#   để ghi bytes/sha/pages làm bằng chứng (0 byte delta thuộc về diff KT-863).
# * Không nới ngưỡng: `used < 57344`/`cap=65536` giữ nguyên; `delta=0` là phép kiểm mới của
#   harness này (đo được trên free-list), không dùng để nới cổng nào khác.
#
# Biến môi trường: `KT863_SKIP_BUILD`, `KT863_IMAGE`, `KT863_FSUTIL`, `KT863_LOGDIR`,
# `KT863_CYCLES` (mặc định 40, tối thiểu 30), `KT863_WARMUP` (mặc định 3), `KT863_TIMEOUT_DS`.
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=../../bin/lib/os-root.sh
. "$HERE/../../bin/lib/os-root.sh"
os_root_init "$HERE"
V2_ROOT="$OS_SRC"
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin:$PATH"
TARGET="riscv64gc-unknown-none-elf"
TD="${CARGO_TARGET_DIR:-$V2_ROOT/kernel/target}"
IMAGE="${KT863_IMAGE:-$TD/$TARGET/release/vifast-kbin-riscv64}"
FSUTIL="${KT863_FSUTIL:-$TD/release/vifast-fsutil}"
LOGDIR="${KT863_LOGDIR:-${V2_RUN_TMP:-${TMPDIR:-/tmp}}/kt863-heap-leak}"
DISK="$LOGDIR/disk.img"
SERIAL_LOG="$LOGDIR/serial.log"
QEMU_LOG="$LOGDIR/qemu.log"
DRIVER_OUT="$LOGDIR/driver.out"
DRIVER_ERR="$LOGDIR/driver.err"
QMP_SOCK="${TMPDIR:-/tmp}/kt863-heap-qmp-$$.sock"
CYCLES="${KT863_CYCLES:-40}"
WARMUP="${KT863_WARMUP:-3}"
TIMEOUT_DS="${KT863_TIMEOUT_DS:-600}"
HEAP_LIMIT=57344
CHECKS=0
FAILS=0
QEMU=""
SBI=""
PYTHON=""
QEMU_PID=""
QEMU_PGID=""

die() {
    echo "# kt863-heap-leak.sh: $*" >&2
    exit 1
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

has() {
    LC_ALL=C grep -aq -- "$2" "$1" 2>/dev/null
}

count_re() { # <mẫu ERE> — số dòng khớp trong serial log (0 nếu chưa có)
    LC_ALL=C grep -acE -- "$1" "$SERIAL_LOG" 2>/dev/null || true
}

find_tools() {
    QEMU="$(command -v qemu-system-riscv64 || true)"
    [ -n "$QEMU" ] || die "không có qemu-system-riscv64"
    PYTHON="$(command -v python3 || true)"
    [ -n "$PYTHON" ] || die "không có python3"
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
    if [ "${KT863_SKIP_BUILD:-0}" = 1 ] && [ -f "$IMAGE" ]; then
        return 0
    fi
    (cd "$V2_ROOT/kernel" &&
        cargo build -p vifast-kbin-riscv64 --target "$TARGET" --release \
            --features product-desktop) >"$LOGDIR/image-build.log" 2>&1 ||
        die "build ảnh product-desktop FAIL (xem $LOGDIR/image-build.log)"
    [ -f "$IMAGE" ] || die "không thấy ảnh sau build: $IMAGE"
}

build_fsutil() {
    if [ "${KT863_SKIP_BUILD:-0}" = 1 ] && [ -x "$FSUTIL" ]; then
        return 0
    fi
    (cd "$V2_ROOT" && CARGO_TARGET_DIR="$TD" cargo build --release -p vifast-fsutil) \
        >"$LOGDIR/fsutil-build.log" 2>&1 ||
        die "build vifast-fsutil FAIL (xem $LOGDIR/fsutil-build.log)"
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

# Ghi kích thước/sha/số trang PT_LOAD của `termsrv_desktop.elf` (chỉ đọc, bằng chứng).
emit_elf_evidence() {
    local elf bytes sha pages
    elf="$(find "$TD" -name termsrv_desktop.elf -print0 2>/dev/null | xargs -0 ls -t 2>/dev/null | head -1 || true)"
    if [ -z "$elf" ] || [ ! -f "$elf" ]; then
        echo "# kt863: elf=khong-thay"
        return 0
    fi
    pages="$("$PYTHON" - "$elf" <<'PYEOF'
import struct, sys
d = open(sys.argv[1], 'rb').read()
phoff = struct.unpack_from('<Q', d, 0x20)[0]
phes = struct.unpack_from('<H', d, 0x36)[0]
phn = struct.unpack_from('<H', d, 0x38)[0]
n = 0
for i in range(phn):
    o = phoff + i * phes
    if struct.unpack_from('<I', d, o)[0] == 1:
        msz = struct.unpack_from('<Q', d, o + 0x28)[0]
        n += (msz + 4095) // 4096
print(n)
PYEOF
)"
    bytes="$(wc -c <"$elf" | tr -d ' ')"
    sha="$(shasum -a 256 "$elf" | cut -c1-16)"
    echo "# kt863: elf bytes=$bytes sha256_16=$sha pt_load_pages=$pages path=$elf"
}

summary_field() { # <dòng SUMMARY> <tên trường> — trích `key=value`.
    printf '%s\n' "$1" | tr ' ' '\n' | sed -n "s/^$2=//p" | head -1
}

main() {
    mkdir -p "$LOGDIR" || die "không tạo được $LOGDIR"
    find_tools
    build_image
    build_fsutil
    seed_disk "$DISK" || die "seed đĩa bằng vifast-fsutil FAIL"
    emit_elf_evidence
    echo "TAP version 13"

    # shellcheck source=/dev/null
    . "$HERE/qemu_guard.sh"
    qg_init || die "qemu_guard: không khởi tạo được"
    rm -f "$QMP_SOCK" "$SERIAL_LOG" "$QEMU_LOG" "$DRIVER_OUT" "$DRIVER_ERR" 2>/dev/null
    qg_tmp "$QMP_SOCK"
    qg_start "$SERIAL_LOG" 200 "$QEMU" -machine virt,aia=none,aclint=on -bios "$SBI" \
        -kernel "$IMAGE" -nographic -cpu rv64 -m 128M -smp 1 -no-reboot \
        -drive "file=$DISK,if=none,id=d0,format=raw" \
        -device virtio-blk-pci,drive=d0 \
        -netdev user,id=n0 -device virtio-net-pci,netdev=n0 \
        -device virtio-gpu-pci -device virtio-rng-pci -device virtio-keyboard-pci -display none \
        -qmp "unix:$QMP_SOCK,server=on,wait=off" || {
        echo "# kt863-heap-leak.sh: QEMU không khởi động được — $QEMU_LOG" >&2
        exit 1
    }
    QEMU_PID="$QG_LAST_PID"
    QEMU_PGID="$QG_LAST_PGID"
    local pid="$QEMU_PID" pg="$QEMU_PGID" rc=0 waited=0
    while [ "$waited" -lt "$TIMEOUT_DS" ]; do
        if has "$SERIAL_LOG" '^shell>$' && has "$SERIAL_LOG" '^# term: desktop=1'; then
            break
        fi
        kill -0 "$pid" 2>/dev/null || {
            rc=1
            break
        }
        sleep 0.1
        waited=$((waited + 1))
    done
    [ "$waited" -lt "$TIMEOUT_DS" ] || rc=1

    local ready_used="" ready_cap="" ready_ok=0
    if [ "$rc" = 0 ]; then
        local ready_line
        ready_line="$(LC_ALL=C grep -aoE '# \[UIGW\] ready heap=[0-9]+/[0-9]+' "$SERIAL_LOG" | head -1)"
        ready_used="$(printf '%s' "$ready_line" | sed -E 's/.*heap=([0-9]+)\/([0-9]+)/\1/')"
        ready_cap="$(printf '%s' "$ready_line" | sed -E 's/.*heap=([0-9]+)\/([0-9]+)/\2/')"
        if [ -n "$ready_used" ] && [ -n "$ready_cap" ] && [ "$ready_cap" = 65536 ] &&
            [ "$ready_used" -lt "$HEAP_LIMIT" ]; then
            ready_ok=1
        fi
    fi
    has "$SERIAL_LOG" '^# product term: desktop gpu=open input=open$' && [ "$ready_ok" = 1 ]; tap $? \
        "boot: desktop gpu+input mở, shell sẵn sàng, ready heap=${ready_used:-?}/${ready_cap:-?} < 57344/65536"

    # ---- driver: warm-up + stress chu kỳ echo, đo heap mỗi chu kỳ -------------------------
    local drv_rc=2
    if [ "$rc" = 0 ]; then
        "$PYTHON" "$HERE/lib/kt863_heap_leak.py" --serial "$SERIAL_LOG" --qmp "$QMP_SOCK" \
            --cycles "$CYCLES" --warmup "$WARMUP" --timeout 20 >"$DRIVER_OUT" 2>"$DRIVER_ERR"
        drv_rc=$?
    fi
    if [ -s "$DRIVER_OUT" ]; then
        LC_ALL=C grep -a '^# ' "$DRIVER_OUT" || true
    fi
    if [ "$drv_rc" != 0 ]; then
        echo "# kt863: driver rc=$drv_rc err=$(head -2 "$DRIVER_ERR" 2>/dev/null | tr '\n' ' ')"
    fi

    local alive=0
    if kill -0 "$pid" 2>/dev/null; then
        alive=1
    fi
    local clean=1
    if [ "$drv_rc" != 0 ] || [ "$alive" != 1 ]; then
        clean=0
    fi
    if has "$SERIAL_LOG" '# u1a: alloc fail' || has "$SERIAL_LOG" '# term: panic' ||
        has "$SERIAL_LOG" 'PANIC'; then
        clean=0
    fi
    tap $((1 - clean)) "stress: $CYCLES chu kỳ echo (warm-up $WARMUP), QEMU sống=$alive, 0 alloc fail/panic"

    local summary="" ok_slope=1 ok_head=1 ok_seq=1
    if [ "$drv_rc" = 0 ]; then
        summary="$(LC_ALL=C grep -a '^SUMMARY ' "$DRIVER_OUT" | tail -1 | sed 's/^SUMMARY //')"
    fi
    if [ -n "$summary" ]; then
        echo "# kt863: summary $summary"
    fi
    if [ -z "$summary" ]; then
        tap 1 "leak-slope: thiếu dòng SUMMARY từ driver"
        tap 1 "headroom: thiếu dòng SUMMARY từ driver"
        tap 1 "activity: thiếu dòng SUMMARY từ driver"
    else
        local cycles first last delta slope peak cap headroom pct seq_first seq_last
        cycles="$(summary_field "$summary" cycles)"
        first="$(summary_field "$summary" first)"
        last="$(summary_field "$summary" last)"
        delta="$(summary_field "$summary" delta)"
        slope="$(summary_field "$summary" slope_b_per_cycle)"
        peak="$(summary_field "$summary" peak_all)"
        cap="$(summary_field "$summary" cap)"
        headroom="$(summary_field "$summary" headroom)"
        pct="$(summary_field "$summary" headroom_pct)"
        seq_first="$(summary_field "$summary" seq_first)"
        seq_last="$(summary_field "$summary" seq_last)"
        if [ -n "$cycles" ] && [ "$cycles" -ge 30 ] 2>/dev/null && [ "$first" = "$last" ] &&
            [ "$delta" = 0 ] && [ "$slope" = "0.00" ]; then
            ok_slope=0
        fi
        if [ -n "$cap" ] && [ "$cap" = 65536 ] && [ -n "$peak" ] && [ "$peak" -lt "$HEAP_LIMIT" ] &&
            [ -n "$headroom" ] && [ "$headroom" -ge 8192 ]; then
            ok_head=0
        fi
        if [ -n "$seq_first" ] && [ -n "$seq_last" ] && [ "$seq_last" -gt "$seq_first" ]; then
            ok_seq=0
        fi
        if [ "$ok_slope" = 0 ]; then
            tap 0 "leak-slope: ${cycles} chu kỳ, heap ${first} -> ${last}, delta=${delta} B, slope=${slope} B/chu kỳ"
        else
            tap 1 "leak-slope: ${cycles:-?} chu kỳ, heap ${first:-?} -> ${last:-?}, delta=${delta:-?}, slope=${slope:-?} (cần 0)"
        fi
        if [ "$ok_head" = 0 ]; then
            tap 0 "headroom: peak ${peak}/${cap} B, headroom=${headroom} B (${pct}%) ≥ 8192 B"
        else
            tap 1 "headroom: peak ${peak:-?}/${cap:-?}, headroom=${headroom:-?} (cần cap=65536, peak<57344, headroom≥8192)"
        fi
        if [ "$ok_seq" = 0 ]; then
            tap 0 "activity: seq tăng ${seq_first} -> ${seq_last} (mỗi chu kỳ có Upsert thật)"
        else
            tap 1 "activity: seq ${seq_first:-?} -> ${seq_last:-?} phải tăng"
        fi
    fi

    if [ "$rc" = 0 ]; then
        sleep 0.2
    fi
    qg_kill_group "$pg"
    wait "$pid" 2>/dev/null

    echo "1..$CHECKS"
    if [ "$FAILS" -gt 0 ]; then
        echo "# kt863-heap-leak.sh: $FAILS/$CHECKS ca đỏ — log: $LOGDIR" >&2
        return 1
    fi
    echo "# kt863-heap-leak.sh: $CHECKS/$CHECKS ca xanh — serial: $SERIAL_LOG"
    return 0
}

main "$@"
exit $?
