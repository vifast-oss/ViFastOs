#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **Q-11** — runner **PCIe hotplug nấc A** trên QEMU `virt` riscv64 (phát hiện + lập trình cửa sổ
# cầu; **KHÔNG** gắn driver, không DMA, không MSI).
#
# # Vì sao runner riêng
#
# `pcie-root-port` là thiết bị **cắm nóng được** duy nhất trên `pcie.0` của QEMU `virt`; cần
# `-device pcie-root-port` **lạnh** + `device_add` bằng HMP **sau** mốc `# hotplug: wait` của
# khách. Runner sản phẩm (`product-riscv64.sh`) không có tham số cho cả hai ⇒ runner riêng, không
# đổi byte của runner T2 hiện có (nợ nối bước cổng ghi ở `agent/JOURNAL/q11-hotplug.md`).
#
# # Các ca
#
#  1. `hot`  — boot **chỉ** có root port; khách in `# hotplug: wait slot=1 pds=0`; runner gửi
#     HMP `device_add virtio-blk-pci,drive=hd0,bus=rp1`; khách **thấy PDS + DLLLA** (bằng chứng
#     hotplug thật) rồi lập trình secondary/subordinate + cửa sổ memory, gọi `discover` bus 1.
#     QEMU 11.1.3 **không** lộ config space của thiết bị vừa `device_add` qua ECAM (đo được:
#     `info pci` của QEMU thấy thiết bị ở Bus 1 device 0, nhưng khách đọc bus 1 ra `0xffff`; cùng
#     thiết bị **cắm lạnh** thì đọc được) ⇒ khách **fail-closed có tên** `reason=discover`; ca này
#     khẳng định **phát hiện + lập trình cầu** và **không PANIC/không treo**.
#  2. `cold` — thiết bị **cắm lạnh** sau root port: cùng một mã khách đi hết chuỗi ⇒
#     `ok=1 sec=1 sub=1 mem=0x4… magic=absent cap=0x800 numq=1 bar_pa=readback=…` (chứng minh
#     cầu + cửa sổ + BAR + leaf MMU bằng **hằng số đã biết** đọc qua BAR: số sector của đĩa rig
#     `0x800` = 1 MiB/512 và `num_queues` = 1).
#  3. `nodev` — không `device_add`: `pds=0 dllla=0` + `ok=0 reason=no-device` (ĐỎ ca "không cắm").
#  4. `wrongbus` — `device_add …,bus=pcie.0` (sai bus): QEMU từ chối/không vào slot ⇒ `pds=0` +
#     `ok=0 reason=no-device` (ĐỎ ca "sai bus").
#  5. `mutant` — ảnh dựng từ **bản sao** cây nguồn đã vá `write_bridge(…)` thành "đọc lại, không
#     ghi cửa sổ" (`MUTANT(Q11)`): thiết bị vẫn cắm lạnh, BAR vẫn được `discover` cấp, nhưng cửa
#     sổ cầu **không** được lập trình ⇒ `ok=0 reason=window` (ĐỎ ca "bỏ lập trình cửa sổ cầu").
#  6. `--red-selftest` — chạy **chính** các phép kiểm trên fixture log tốt/hỏng (0 QEMU, 0 build):
#     fixture tốt phải xanh, fixture hỏng phải ĐỎ **đúng lý do** (không xanh giả).
#
# Dùng:
#   bash test/boot/hotplug.sh [--image <ảnh>] [--features <ds>] [--no-build] [--no-mutant]
#                             [--logdir <thư-mục>] [--print-logdir] [--red-selftest] [--help]
#
# Exit: 0 = mọi phép kiểm xanh; 1 = có phép kiểm đỏ; 2 = lỗi cấu hình/môi trường;
#       3 = TỪ CHỐI ĐO (máy đo đang có khoá — G1).
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=../../bin/lib/os-root.sh
. "$HERE/../../bin/lib/os-root.sh"
os_root_init "$HERE"
V2_ROOT="$OS_SRC"
REPO_ROOT="$OS_ROOT"

TARGET="riscv64gc-unknown-none-elf"
TD="${Q11_TARGET:-$V2_ROOT/target-task/q11}"
IMG_DIR="$TD/$TARGET/release"
IMAGE=""
FEATURES="${Q11_FEATURES:-product-all}"
LOGDIR="${Q11_LOGDIR:-$REPO_ROOT/agent/JOURNAL/q11}"
BUILD=1
MUTANT=1
RED=0
# Đĩa rig 1 MiB ⇒ virtio-blk `capacity` = 2048 sector 512 B = `0x800` (hằng số **đã biết** của
# phép đo, không phải magic của transport nào).
DISK_BYTES=1048576
SECTORS=$((DISK_BYTES / 512))
DEADLINE_DS=600 # 60 s/mốc — boot sản phẩm + poll PDS (khách có trần 10 s)
CHECKS=0
FAILS=0

usage() {
    cat <<'EOF'
Dùng: bash test/boot/hotplug.sh [--image <ảnh>] [--features <ds>] [--no-build] [--no-mutant]
                                [--logdir <thư-mục>] [--print-logdir] [--red-selftest] [--help]

  --image <ảnh>   dùng ảnh đã build (mặc định: $TD/<target>/release/vifast-kbin-riscv64)
  --features <ds> danh sách feature khi build (mặc định product-all — cần `pci` của plat)
  --no-build      không dựng ảnh; thiếu ảnh ⇒ từ chối có tên (exit 2)
  --no-mutant     bỏ ca ĐỎ "bỏ lập trình cửa sổ cầu" (không dựng bản sao + vá)
  --logdir <dir>  nơi lưu log (mặc định agent/JOURNAL/q11)
  --red-selftest  chỉ chạy phép kiểm trên fixture log (0 QEMU): chứng minh ca ĐỎ bắt được
  --print-logdir  in LOGDIR rồi thoát
EOF
}

die() {
    echo "hotplug.sh: $*" >&2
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
        --features) FEATURES="${2:-}"; shift 2 ;;
        --no-build) BUILD=0; shift ;;
        --no-mutant) MUTANT=0; shift ;;
        --logdir) LOGDIR="${2:-}"; shift 2 ;;
        --print-logdir) echo "$LOGDIR"; exit 0 ;;
        --red-selftest) RED=1; shift ;;
        -h | --help) usage; exit 0 ;;
        *) die "tham số lạ: $1" ;;
    esac
done

# Toolchain: runner được gọi từ shell chưa `export PATH` (hoặc từ cổng) ⇒ tự bù `~/.cargo/bin`.
if ! command -v cargo >/dev/null 2>&1 && [ -d "$HOME/.cargo/bin" ]; then
    PATH="$HOME/.cargo/bin:$PATH"
    export PATH
fi

QEMU="$(command -v qemu-system-riscv64 || true)"
[ -n "$QEMU" ] || die "không có qemu-system-riscv64"
PY="$(command -v python3.12 || command -v python3.11 || command -v python3 || true)"
[ -n "$PY" ] || die "không có python3 — cần cho helper HMP + fixture"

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
if [ "$RED" = 0 ]; then
    [ -f "${SBI:-/nonexistent}" ] || die "không thấy OpenSBI fw_dynamic (đặt OPENSBI=...)"
fi

# shellcheck source=../lib/log-check.sh
. "$HERE/lib/log-check.sh"
PV_ON_OK=good
PV_ON_BAD=bad

# `check_rig <log> <tag>` — bộ phép kiểm **thuần** trên log một phiên; dùng chung cho đường chạy
# thật và `--red-selftest` (fixture). Mọi phép kiểm đều khẳng định **dòng evidence**, không dựa
# vào exit code của QEMU.
check_rig() { # $1 = log, $2 = tag, $3 = hot|cold|nodev|mutant
    local log="$1" tag="$2" mode="$3"
    case "$mode" in
        cold | mutant) pv_need "$log" "$tag: khách chạm thiết bị sau cầu ở bus 1" '^# hotplug: wait slot=1 '
                     pv_need "$log" "$tag: có dòng evidence" '^# hotplug: pds='
                     pv_need "$log" "$tag: PDS + DLLLA đọc từ slot cap" '^# hotplug: pds=1 dllla=1 '
                     pv_need "$log" "$tag: secondary/subordinate = 1" ' sec=1 sub=1 '
                     pv_need "$log" "$tag: cửa sổ memory phủ BAR" ' mem=0x[0-9a-f]+\.\.0x[0-9a-f]+ mem_kind=(mem32|pref64) '
                     pv_need "$log" "$tag: BAR sau cầu được cấp + đọc lại khớp" ' bar_pa=0x[0-9a-f]+ readback=0x[0-9a-f]+ bar_size=0x[0-9a-f]+ '
                     pv_need "$log" "$tag: thiết bị đúng ở bus 1 dev 0 slot 1" ' bus=1 dev=0 slot=1 ' ;;
        hot) pv_need "$log" "$tag: mốc wait TRƯỚC device_add (pds=0)" '^# hotplug: wait slot=1 pds=0 dllla=0 wait_ms=10000$'
             pv_need "$log" "$tag: sau device_add đọc được PDS + DLLLA" '^# hotplug: slot pds=1 dllla=1 slot=1$'
             pv_need "$log" "$tag: cầu đã lập trình sec/sub = 1" '^# hotplug: bridge sec=1 sub=1 '
             pv_need "$log" "$tag: fail-closed có tên (QEMU chưa lộ config hot)" '^# hotplug: fail-closed reason=discover err=NoDevice stage=nodevice$' ;;
        nodev) pv_need "$log" "$tag: không có thiết bị ⇒ pds=0" '^# hotplug: wait slot=1 pds=0 dllla=0 '
               pv_need "$log" "$tag: fail-closed có tên" '^# hotplug: pds=0 dllla=0 .* ok=0 reason=no-device$' ;;
    esac
    pv_absent "$log" "$tag: không PANIC" '^PANIC'
    pv_absent "$log" "$tag: không lỗi cấu hình QEMU" 'qemu-system-riscv64: -device'
}

# `check_cold_success <log> <tag>` — chuỗi đầy đủ của ca cắm lạnh: evidence `ok=1` + hai hằng số.
check_cold_success() {
    local log="$1" tag="$2" want_cap
    want_cap="$(printf '0x%x' "$SECTORS")"
    pv_need "$log" "$tag: chuỗi đầy đủ ok=1" '^# hotplug: .* ok=1$'
    pv_need_fixed "$log" "$tag: capacity đĩa rig ($want_cap sector 512B)" " cap=$want_cap "
    pv_need "$log" "$tag: num_queues của virtio-blk = 1" ' numq=1 '
    pv_need "$log" "$tag: magic KHÔNG có ở virtio-PCI (ghi rõ, không bịa)" ' magic=absent '
}

# `check_fail_closed <log> <tag> <lý do>` — nhánh ĐỎ có **tên**: `ok=0 reason=<lý do>`.
check_fail_closed() {
    local log="$1" tag="$2" why="$3"
    pv_need "$log" "$tag: fail-closed reason=$why" "^# hotplug: .* ok=0 reason=$why\$"
}

# ---------------------------------------------------------------- fixture (--red-selftest)
GOOD_COLD='# hotplug: pds=1 dllla=1 sec=1 sub=1 mem=0x400000000..0x4001fffff mem_kind=pref64 magic=absent cap=0x800 numq=1 bar_pa=0x400000000 readback=0x400000000 bar_size=0x4000 bar_index=4 kind=mem64 bus=1 dev=0 slot=1 ok=1'
GOOD_HOT='# hotplug: slot pds=1 dllla=1 slot=1
# hotplug: bridge sec=1 sub=1 mem32=0x40000000..0x401fffff pref64=0x400000000..0x4001fffff
# hotplug: fail-closed reason=discover err=NoDevice stage=nodevice'
GOOD_NODEV='# hotplug: pds=0 dllla=0 sec=1 sub=1 mem=0x0..0x0 mem_kind=none magic=absent cap=0x0 numq=65535 bar_pa=0x0 readback=0x0 bar_size=0x0 bar_index=0 kind=none bus=0 dev=0 slot=1 ok=0 reason=no-device'
WAIT_LINE='# hotplug: wait slot=1 pds=0 dllla=0 wait_ms=10000'

selftest() {
    local dir="$TMP/fixtures" log
    mkdir -p "$dir" || die "không tạo được fixture dir"
    # Fixture: im lặng ở từng phép kiểm, chỉ tích `PV_FAILS`/`PV_REASON` để ca âm khẳng định
    # **đúng lý do** ĐỎ (không chỉ "rc != 0").
    PV_ON_OK=""
    PV_ON_BAD=""
    # Fixture TỐT: mỗi ca phải xanh.
    printf '%s\n%s\n' "$WAIT_LINE" "$GOOD_COLD" >"$dir/cold.log"
    printf '%s\n%s\n' "$WAIT_LINE" "$GOOD_HOT" >"$dir/hot.log"
    printf '%s\n%s\n' "$WAIT_LINE" "$GOOD_NODEV" >"$dir/nodev.log"
    pv_reset
    check_rig "$dir/cold.log" cold cold
    check_cold_success "$dir/cold.log" cold
    [ "$PV_FAILS" -eq 0 ] && good "fixture tốt (cold) xanh" ||
        bad "fixture tốt (cold) phải xanh: ${PV_REASON}"
    pv_reset
    check_rig "$dir/hot.log" hot hot
    [ "$PV_FAILS" -eq 0 ] && good "fixture tốt (hot) xanh" ||
        bad "fixture tốt (hot) phải xanh: ${PV_REASON}"
    pv_reset
    check_rig "$dir/nodev.log" nodev nodev
    [ "$PV_FAILS" -eq 0 ] && good "fixture tốt (nodev) xanh" ||
        bad "fixture tốt (nodev) phải xanh: ${PV_REASON}"
    # Fixture HỎNG: mỗi biến thể phải ĐỎ **đúng lý do** (chống xanh giả).
    printf '%s\n%s\n' "$WAIT_LINE" "$(printf '%s' "$GOOD_COLD" | sed 's/ pds=1 / pds=0 /')" >"$dir/bad-pds.log"
    printf '%s\n%s\n' "$WAIT_LINE" "$(printf '%s' "$GOOD_COLD" | sed 's/ ok=1$/ ok=0 reason=window/')" >"$dir/bad-ok.log"
    printf '%s\n%s\nPANIC: trap LoadPageFault\n' "$WAIT_LINE" "$GOOD_COLD" >"$dir/bad-panic.log"
    printf '%s\n%s\n' "$WAIT_LINE" "$(printf '%s' "$GOOD_COLD" | sed 's/ cap=0x800 / cap=0x400 /')" >"$dir/bad-cap.log"
    printf '%s\n%s\n' "$WAIT_LINE" "$(printf '%s' "$GOOD_HOT" | sed 's/ dllla=1 / dllla=0 /')" >"$dir/bad-dllla.log"
    pv_reset
    check_rig "$dir/bad-pds.log" cold cold
    [ "$PV_FAILS" -gt 0 ] && good "fixture hỏng (pds=0) ĐỎ: ${PV_REASON}" ||
        bad "fixture hỏng (pds=0) phải ĐỎ"
    pv_reset
    check_cold_success "$dir/bad-ok.log" cold
    check_fail_closed "$dir/bad-ok.log" cold window
    [ "$PV_FAILS" -gt 0 ] && good "fixture hỏng (ok=0) ĐỎ: ${PV_REASON}" ||
        bad "fixture hỏng (ok=0) phải ĐỎ"
    pv_reset
    check_rig "$dir/bad-panic.log" cold cold
    [ "$PV_FAILS" -gt 0 ] && good "fixture hỏng (PANIC) ĐỎ: ${PV_REASON}" ||
        bad "fixture hỏng (PANIC) phải ĐỎ"
    pv_reset
    check_cold_success "$dir/bad-cap.log" cold
    [ "$PV_FAILS" -gt 0 ] && good "fixture hỏng (capacity lệch) ĐỎ: ${PV_REASON}" ||
        bad "fixture hỏng (capacity lệch) phải ĐỎ"
    pv_reset
    check_rig "$dir/bad-dllla.log" hot hot
    [ "$PV_FAILS" -gt 0 ] && good "fixture hỏng (dllla=0) ĐỎ: ${PV_REASON}" ||
        bad "fixture hỏng (dllla=0) phải ĐỎ"
    echo "# hotplug.sh: red-selftest $CHECKS phép kiểm, $FAILS đỏ"
    return 0
}

# ---------------------------------------------------------------- QEMU rig
rig() { # $1 = tag, $2 = hot|cold|cold-mut|nodev  ⇒ BOOT_LOG
    local tag="$1" mode="$2"
    local img="$IMAGE" socks disk log
    socks="$TMP/$tag.sock"
    disk="$TMP/$tag.img"
    log="$LOGDIR/$tag.log"
    : >"$log"
    # Đĩa **1 MiB** thật (không rỗng): capacity virtio-blk = 2048 sector 512 B = hằng số `0x800`.
    dd if=/dev/zero of="$disk" bs=1048576 count=1 2>/dev/null || die "không tạo được đĩa $disk"
    if [ "$mode" = cold-mut ]; then img="${MUT_IMAGE:-}"; fi
    local -a args=(-machine virt,aia=none,aclint=on -bios "$SBI" -kernel "$img" -nographic
        -cpu rv64 -m 128M -smp 1 -no-reboot
        -device pcie-root-port,id=rp1,chassis=1,slot=1
        -drive "if=none,id=hd0,file=$disk,format=raw"
        -monitor "unix:$socks,server=on,wait=off")
    case "$mode" in
        cold | cold-mut) args+=(-device virtio-blk-pci,bus=rp1,drive=hd0) ;;
    esac
    "$QEMU" "${args[@]}" >"$log" 2>&1 &
    BOOT_PID=$!
    BOOT_LOG="$log"
    local n=0
    while [ "$n" -lt "$DEADLINE_DS" ]; do
        LC_ALL=C grep -aqE '^# hotplug: wait ' "$log" 2>/dev/null && break
        kill -0 "$BOOT_PID" 2>/dev/null || break
        sleep 0.1
        n=$((n + 1))
    done
    if ! LC_ALL=C grep -aqE '^# hotplug: wait ' "$log" 2>/dev/null; then
        kill "$BOOT_PID" 2>/dev/null || true
        wait "$BOOT_PID" 2>/dev/null || true
        return 1
    fi
    case "$mode" in
        hot)
            # Mốc `wait` đã in ⇒ khách đang poll PDS có trần (10 s); gửi device_add ngay.
            "$PY" "$HERE/lib/hmp-send.py" "$socks" 'device_add virtio-blk-pci,drive=hd0,bus=rp1' \
                >>"$log" 2>&1
            ;;
        wrongbus)
            # Ca ĐỎ: cắm **sai bus** (pcie.0 không phải slot sau cầu) — QEMU từ chối hotplug ở
            # root bus, khách không thấy PDS ⇒ phải fail-closed `no-device`.
            "$PY" "$HERE/lib/hmp-send.py" "$socks" 'device_add virtio-blk-pci,drive=hd0,bus=pcie.0' \
                >>"$log" 2>&1
            ;;
    esac
    n=0
    while [ "$n" -lt "$DEADLINE_DS" ]; do
        LC_ALL=C grep -aqE '^# hotplug: pds=' "$log" 2>/dev/null && break
        kill -0 "$BOOT_PID" 2>/dev/null || break
        sleep 0.1
        n=$((n + 1))
    done
    # Chờ ảnh đi nốt tới `# product halt` ⇒ bằng chứng **không treo** (hạn riêng, không chặn ca ĐỎ).
    n=0
    while [ "$n" -lt "$DEADLINE_DS" ]; do
        LC_ALL=C grep -aqE '^# product halt' "$log" 2>/dev/null && break
        kill -0 "$BOOT_PID" 2>/dev/null || break
        sleep 0.1
        n=$((n + 1))
    done
    kill "$BOOT_PID" 2>/dev/null || true
    wait "$BOOT_PID" 2>/dev/null || true
    BOOT_PID=""
    return 0
}

# ---------------------------------------------------------------- mutant image
build_mutant() { # ⇒ MUT_IMAGE (rỗng nếu không dựng được — ca ĐỎ bị bỏ qua có tên)
    MUT_IMAGE=""
    local work="$TMP/mut" src="kernel/vifast-plat-riscv64/src/pci_hotplug.rs"
    local pat='let state = write_bridge(&mut cfg, &plan);'
    if ! LC_ALL=C grep -aqF -- "$pat" "$V2_ROOT/$src"; then
        echo "# hotplug.sh: BỎ QUA mutant — không thấy điểm vá trong $src" >&2
        return 1
    fi
    mkdir -p "$work" || return 1
    # **D2-113F** — vá trên **bản sao** cây nguồn (clone COW trên APFS), không bao giờ vá cây thật.
    cp -cR "$V2_ROOT/." "$work/" 2>/dev/null || cp -R "$V2_ROOT/." "$work/" || return 1
    "$PY" - "$work/$src" "$pat" <<'PY' || return 1
import sys
path, pat = sys.argv[1], sys.argv[2]
src = open(path, encoding="utf-8").read()
if pat not in src:
    sys.exit(1)
# Cùng chữ ký, cùng kiểu trả về, nhưng **không ghi** cửa sổ cầu: chỉ đọc lại trạng thái.
mut = "let state = { let _ = &plan; Ok::<_, wire::BridgeError>(wire::read_bridge_state(&cfg)) }; // MUTANT(Q11)"
open(path, "w", encoding="utf-8").write(src.replace(pat, mut, 1))
PY
    (cd "$work" && CARGO_TARGET_DIR="$work/target-mut" cargo build --manifest-path kernel/Cargo.toml \
        -p vifast-kbin-riscv64 --bin vifast-kbin-riscv64 --target "$TARGET" --release \
        --features "$FEATURES") >"$LOGDIR/mutant-build.log" 2>&1 || return 1
    MUT_IMAGE="$work/target-mut/$TARGET/release/vifast-kbin-riscv64"
    [ -x "$MUT_IMAGE" ]
}

# ---------------------------------------------------------------- main
if [ "$RED" = 0 ]; then
    # **G1** — khoá máy đo: runner con của cổng đang giữ khoá phải được uỷ quyền đúng PID.
    # shellcheck source=/dev/null
    . "$V2_ROOT/tools/measure-lock.sh"
    if measure_lock_is_held && ! measure_lock_delegation_ok; then
        echo "# hotplug.sh: TỪ CHỐI ĐO — máy đo đang giữ khoá (T2/soak của Lead)" >&2
        exit 3
    fi
fi

mkdir -p "$LOGDIR" || die "không tạo được LOGDIR=$LOGDIR"
TMP="$(mktemp -d "${TMPDIR:-/tmp}/q11-hotplug.XXXXXX")" || die "không tạo được thư mục tạm"
BOOT_PID=""
cleanup() {
    [ -n "${BOOT_PID:-}" ] && kill "$BOOT_PID" 2>/dev/null || true
    rm -rf "$TMP"
}
trap cleanup EXIT

if [ "$RED" = 1 ]; then
    selftest
    [ "$FAILS" -eq 0 ] && exit 0 || exit 1
fi

if [ -z "$IMAGE" ]; then
    if [ "$BUILD" = 1 ]; then
        echo "# hotplug.sh: build $TARGET release features=$FEATURES (TD=$TD)"
        (cd "$V2_ROOT" && CARGO_TARGET_DIR="$TD" cargo build --manifest-path kernel/Cargo.toml \
            -p vifast-kbin-riscv64 --bin vifast-kbin-riscv64 --target "$TARGET" --release \
            --features "$FEATURES") >"$LOGDIR/build.log" 2>&1 ||
            die "build ảnh FAIL (xem $LOGDIR/build.log)"
    else
        [ -x "$IMG_DIR/vifast-kbin-riscv64" ] ||
            die "không thấy ảnh $IMG_DIR/vifast-kbin-riscv64 (--no-build: không tự build)"
    fi
    IMAGE="$IMG_DIR/vifast-kbin-riscv64"
fi
[ -x "$IMAGE" ] || die "không thấy ảnh $IMAGE"

# (1) Ca **cắm lạnh** — chuỗi đầy đủ của nấc A (cầu + cửa sổ + BAR + leaf MMU).
if rig cold cold; then
    check_rig "$LOGDIR/cold.log" cold cold
    check_cold_success "$LOGDIR/cold.log" cold
else
    bad "cold: khách không in mốc '# hotplug: wait' (xem $LOGDIR/cold.log)"
fi

# (2) Ca **cắm nóng** — phát hiện PDS/DLLLA sau HMP `device_add` + lập trình cầu.
if rig hot hot; then
    check_rig "$LOGDIR/hot.log" hot hot
    check_fail_closed "$LOGDIR/hot.log" hot discover
else
    bad "hot: khách không in mốc '# hotplug: wait' (xem $LOGDIR/hot.log)"
fi

# (3) Ca ĐỎ **không cắm** thiết bị.
if rig nodev nodev; then
    check_rig "$LOGDIR/nodev.log" nodev nodev
else
    bad "nodev: khách không in mốc '# hotplug: wait' (xem $LOGDIR/nodev.log)"
fi

# (4) Ca ĐỎ **sai bus**: `device_add …,bus=pcie.0` — thiết bị không vào slot của root port.
if rig wrongbus wrongbus; then
    check_rig "$LOGDIR/wrongbus.log" wrongbus nodev
    check_fail_closed "$LOGDIR/wrongbus.log" wrongbus no-device
else
    bad "wrongbus: khách không in mốc '# hotplug: wait' (xem $LOGDIR/wrongbus.log)"
fi

# (5) Ca ĐỎ **bỏ lập trình cửa sổ cầu** (mutant trên bản sao cây nguồn).
if [ "$MUTANT" = 1 ]; then
    if build_mutant; then
        if rig mutant cold-mut; then
            check_rig "$LOGDIR/mutant.log" mutant mutant
            check_fail_closed "$LOGDIR/mutant.log" mutant window
        else
            bad "mutant: khách không in mốc '# hotplug: wait' (xem $LOGDIR/mutant.log)"
        fi
    else
        echo "# hotplug.sh: BỎ QUA ca mutant (không dựng được ảnh — xem $LOGDIR/mutant-build.log)" >&2
    fi
else
    echo "# hotplug.sh: BỎ QUA ca mutant (--no-mutant)"
fi

echo "# hotplug.sh: $CHECKS phép kiểm, $FAILS đỏ"
[ "$FAILS" -eq 0 ] && exit 0 || exit 1
