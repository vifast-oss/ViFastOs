#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# KT-44/49 — boot ảnh SẢN PHẨM riscv64 K3 (kế nhiệm run.sh K0.5 của KT-07).
#
# Build ảnh sản phẩm, đo budget (D2-72 Q5: `.data+.sdata+.bss+.sbss` ≤ 262.144 B, `.stack` báo
# riêng), đòi ảnh **không** chứa chuỗi `ktest` (D2-08), rồi boot QEMU N lần với
# `-machine virt,aia=none,aclint=on -cpu rv64 -m 128M -smp N` (D2-72 Q2), OpenSBI `fw_dynamic`
# nạp trực tiếp qua `-bios` (D2-72 Q3), timeout 20 s/boot, chỉ `kill <pid>` do chính script tạo
# (AGENTS §9). Số đo thật do chính script này in ra; tài liệu không chép tay (QD §9 Q12).
#
# Dùng: bash v2/test/boot/run.sh [NBOOT] [SMP]   (mặc định 1 boot, 1 hart)
# Exit 3 = **TỪ CHỐI ĐO** (KT-86/D2-125.3: dòng `# build:` thiếu/lệch HEAD/dirty=1) — cổng đỏ
#          trước khi tính boot nào; 0/1 như cũ (cổng khác, không thay ngưỡng).
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=../../bin/lib/os-root.sh
. "$HERE/../../bin/lib/os-root.sh"
os_root_init "$HERE"
V2_ROOT="$OS_SRC"
MANIFEST="$V2_ROOT/kernel/Cargo.toml"
BUDGET="$HERE/budget.sh"
# KT-86 (D2-125.3): cổng danh tính bản dựng — nguồn sự thật duy nhất cho rev/dirty.
. "$HERE/build-rev.sh"
TARGET="riscv64gc-unknown-none-elf"
# **KT-407** — tôn trọng `CARGO_TARGET_DIR` (cùng quy ước cargo; xem `run-aarch64.sh`).
IMG_DIR="${CARGO_TARGET_DIR:-$V2_ROOT/kernel/target}/$TARGET/release"
IMAGE="$IMG_DIR/vifast-kbin-riscv64"
N_BOOT="${1:-1}"
SMP="${2:-1}"
TIMEOUT_DS=200   # 20 s/boot (D2-72 Q10), đơn vị 0,1 s
LOGDIR="${KT49_LOGDIR:-${V2_RUN_TMP:-${TMPDIR:-/tmp}}/k3-run}" # KT-78: log hạ tầng + guard (run.sh trước đây không có LOGDIR)
# KT-242 (P3): LOGDIR riêng theo lần chạy ⇒ tạo trước lần ghi log đầu tiên (build ảnh sản phẩm).
mkdir -p "$LOGDIR" 2>/dev/null || true
QEMU_MIN_MAJOR=9 # sàn D2-72 Q2: QEMU >= 9.2
QEMU_MIN_MINOR=2

export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin:$PATH"

die() { echo "run.sh: $*" >&2; exit 1; }

# KT-78 (OD-K6-6): boot đi qua `qemu_guard.sh` — process group riêng + timeout kill cả group + trap.
. "$HERE/qemu_guard.sh"
QG_DIR="${TMPDIR:-/tmp}"
QG_LOG="$LOGDIR/qemu-guard.log"
rm -f "$QG_LOG" 2>/dev/null # log guard **mới** mỗi lần chạy (tổng hợp theo run)
qg_init || die "qemu_guard: không khởi tạo được (thiếu perl?) — OD-K6-6"
INFRA_INVALID=0

command -v cargo >/dev/null 2>&1 || die "không có cargo"
QEMU="$(command -v qemu-system-riscv64 || true)"
[ -n "$QEMU" ] || die "không có qemu-system-riscv64"

# OpenSBI `fw_dynamic` nạp trực tiếp, không U-Boot/EDK2 (D2-72 Q3).
SBI="${OPENSBI:-}"
if [ -z "$SBI" ]; then
    for c in /opt/homebrew/share/qemu/opensbi-riscv64-generic-fw_dynamic.bin \
        /usr/share/qemu/opensbi-riscv64-generic-fw_dynamic.bin \
        /usr/local/share/qemu/opensbi-riscv64-generic-fw_dynamic.bin; do
        [ -f "$c" ] && { SBI="$c"; break; }
    done
fi
[ -f "${SBI:-/nonexistent}" ] || die "không tìm thấy OpenSBI fw_dynamic (đặt OPENSBI=...)"

# QEMU version: thiếu hoặc dưới sàn major.minor ⇒ FAIL, không tự hạ (D2-72 Q2).
QEMU_VERSION="$("$QEMU" --version 2>/dev/null | sed -n '1s/.*version \([0-9][^ ]*\).*/\1/p')"
[ -n "$QEMU_VERSION" ] || die "không đọc được phiên bản QEMU"
case "$QEMU_VERSION" in *.*) ;; *) die "phiên bản QEMU '$QEMU_VERSION' không có dạng major.minor" ;; esac
QEMU_MAJOR="${QEMU_VERSION%%.*}"
QEMU_REST="${QEMU_VERSION#*.}"
QEMU_MINOR="${QEMU_REST%%.*}"
case "$QEMU_MAJOR" in '' | *[!0-9]*) die "không đọc được major của QEMU '$QEMU_VERSION'" ;; esac
case "$QEMU_MINOR" in '' | *[!0-9]*) die "không đọc được minor của QEMU '$QEMU_VERSION'" ;; esac
if [ "$QEMU_MAJOR" -lt "$QEMU_MIN_MAJOR" ] ||
    { [ "$QEMU_MAJOR" -eq "$QEMU_MIN_MAJOR" ] && [ "$QEMU_MINOR" -lt "$QEMU_MIN_MINOR" ]; }; then
    die "QEMU $QEMU_VERSION < sàn $QEMU_MIN_MAJOR.$QEMU_MIN_MINOR (D2-72 Q2) — không tự hạ"
fi
echo "# qemu $QEMU_VERSION (sàn $QEMU_MIN_MAJOR.$QEMU_MIN_MINOR, D2-72 Q2)"
echo "# opensbi $SBI"

echo "# build ảnh sản phẩm ($TARGET, release)"
if ! cargo build --manifest-path "$MANIFEST" -p vifast-kbin-riscv64 --bin vifast-kbin-riscv64 \
    --target "$TARGET" --release >"$LOGDIR/k3-product-build.log" 2>&1; then
    tail -20 "$LOGDIR/k3-product-build.log" >&2
    die "build ảnh sản phẩm FAIL (xem $LOGDIR/k3-product-build.log)"
fi
[ -f "$IMAGE" ] || die "không thấy ảnh sản phẩm $IMAGE"

# Budget: `.data+.sdata+.bss+.sbss` ≤ 262.144 B (D2-72 Q5) — fail nếu vượt, không nới.
bash "$BUDGET" "$IMAGE" product || die "budget ảnh sản phẩm VƯỢT trần"

# D2-08: ảnh sản phẩm KHÔNG được chứa chuỗi/đường dẫn ktest.
if command -v strings >/dev/null 2>&1; then
    HITS="$(strings "$IMAGE" 2>/dev/null | grep -c ktest || true)"
else
    HITS="$(LC_ALL=C grep -a -o ktest "$IMAGE" 2>/dev/null | wc -l | tr -d ' ' || true)"
fi
[ "${HITS:-0}" -eq 0 ] || die "ảnh sản phẩm chứa ${HITS} chuỗi 'ktest' (D2-08)"
echo "# image=product ktest-strings=0"

mkdir -p "$LOGDIR" 2>/dev/null || true
INFRA_LOG="$LOGDIR/kt78-infra.log"
qg_infra before "$INFRA_LOG" || INFRA_INVALID=$((INFRA_INVALID + 1))
echo "# boot: n=$N_BOOT smp=$SMP timeout=$((TIMEOUT_DS / 10))s"
fails=0
i=1
while [ "$i" -le "$N_BOOT" ]; do
    out="$LOGDIR/k3-product-boot-$i.log"
    # KT-78: process group riêng + timeout kill cả group (125 = không khởi động được).
    if ! qg_boot "$out" "$TIMEOUT_DS" "$QEMU" -machine virt,aia=none,aclint=on -bios "$SBI" \
        -kernel "$IMAGE" -nographic -cpu rv64 -m 128M -smp "$SMP" -no-reboot; then
        echo "not ok $i - boot $i: quá $((TIMEOUT_DS / 10)) s (treo, pid=$QG_LAST_PID), log $out"
        fails=$((fails + 1))
        i=$((i + 1))
        continue
    fi
    # KT-86 (D2-125.3): cổng danh tính trên boot **đầu tiên** — ảnh phải in `# build: rev=<12 hex>
    # dirty=<0|1>` khớp `git rev-parse HEAD` và cây nguồn sạch. Lệch ⇒ TỪ CHỐI ĐO (exit 3), và
    # **không** boot nào được tính là `ok` (fail-closed: không đo trên artifact lệch nguồn).
    if [ "$i" -eq 1 ]; then
        if ! vbrev_gate "$out" "$V2_ROOT" "$IMAGE"; then
            echo "# run.sh: TỪ CHỐI ĐO (KT-86/D2-125.3) — không boot nào được tính"
            exit 3
        fi
    fi
    if grep -q '^OpenSBI v' "$out"; then
        echo "# opensbi $(sed -n 's/^OpenSBI \(v[0-9][0-9.]*\).*/\1/p' "$out" | head -1)"
    fi
    if grep -q '^TAP version 13$' "$out" && grep -q '^1\.\.1$' "$out" &&
        grep -q '^ok 1 - k3 boot$' "$out" && grep -q '^# k3 halt$' "$out" &&
        grep -Eq "^# smp: boot=[0-9]+ harts=$SMP .* timeout=0 .* dtb_magic=1" "$out" &&
        grep -q "^Platform HART Count *: *$SMP" "$out" &&
        ! grep -q '^PANIC' "$out"; then
        echo "ok $i - boot $i (smp=$SMP)"
    else
        echo "not ok $i - boot $i: thiếu marker TAP/halt hoặc smp=$SMP không khớp, log $out"
        fails=$((fails + 1))
    fi
    i=$((i + 1))
done

echo "# $((N_BOOT - fails))/$N_BOOT boot sạch (smp=$SMP)"
# **F7 (audit hạ tầng 2026-11-28)** — trạng thái hạ tầng `after` phải được **ghi** kể cả khi có
# boot đỏ (trước bản vá: `exit 1` chạy trước ⇒ log đỏ không có dòng `# infra: invalid=`, mất bằng
# chứng để phân loại). Đỏ sản phẩm vẫn thắng (1), chỉ đường PASS mới xét T-INFRA (4).
qg_infra after "$INFRA_LOG" || INFRA_INVALID=$((INFRA_INVALID + 1))
echo "# infra: invalid=$INFRA_INVALID isolation_bad=$QG_ISO_BAD guard_log=$QG_LOG"
[ "$fails" -eq 0 ] || exit 1
qg_guard_summary "$QG_LOG" >"$LOGDIR/guard-summary.log" 2>/dev/null || true
echo "# guard_summary_log=$LOGDIR/guard-summary.log"
# Hạ tầng KHÔNG HỢP LỆ ⇒ **mã 4** (T-INFRA, D2-116/OD-K6-6), **không** in PASS.
qg_infra_verdict "$INFRA_INVALID" run.sh || exit 4
echo "# run.sh: PASS"
