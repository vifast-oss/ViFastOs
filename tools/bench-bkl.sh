#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# `bench-bkl` — **đo tranh khoá trên N hart**, hai chế độ A/B: `kind=bkl` (KT-415) và
# `kind=perhart` (KT-450).
#
# Vì sao tệp này ở `tools/` chứ không phải `bin/vifast-bench`: `D2-253` chốt **chỉ lead**
# được sửa `bin/**`; sub-agent phải báo lead. Tệp này là phần **đo** tách rời, dùng đúng bộ
# phân tích telemetry chuẩn (`tools/telemetry.py`) và đúng khung `-icount` của
# `bin/vifast-bench`; lead chỉ cần thêm một nhánh `--bkl` gọi tệp này là nối xong.
#
# # Đo cái gì
#
# Ảnh bench build với feature `bench-bkl`: sau khi bring-up SMP thật (`smp::init`), **mỗi hart
# online** chạy hai pha trên **cùng một boot**:
#
#   1. **`kind=bkl`** — `OPS` vòng vào vùng găng của Big Kernel Lock (`IrqMcsLock<Machine>`,
#      `core_bridge::with_machine`), in `# bench: kind=bkl …` (giữ nguyên hình dạng/số trường của
#      KT-415 — **không** hạ ngưỡng, **không** đổi kỳ vọng).
#   2. **`kind=perhart`** (`KT-450`) — `OPS` vòng vào khoá **riêng của từng hart**
#      (`PerHartLock[h]`, **không** BKL) làm bốn thao tác cục bộ **thật** (publish, rút `Tier2`
#      mailbox, ghi ring trace 32 B, đọc lại trạng thái), in `# bench: kind=perhart …` kèm bộ đếm
#      việc thật (`pub`/`drain`/`trace`/`read`/`mismatch`) và hai đối chứng dương (`ctl` khoá có
#      răng, `octl` bộ phát hiện nghịch thứ tự khoá phân biệt được trong/ngoài vùng găng).
#   3. **`kind=ipi`** (**`KT-454`**) — `Tier2` drain trong **đường IPI thật**: mỗi hart bật
#      `sie.SSIE` + `sstatus.SIE` rồi quay không giữ khoá; BSP gieo `Tier2` cho từng hart rồi bắn
#      IPI **thật** (SBI; self-IPI cho BSP); trap `on_ipi_interrupt` rút ring dưới `PerHartLock[h]`
#      **không** cướp BKL. In `# bench: kind=ipi … posted/drained/pending/bkl/ph/order/trips/
#      overlap/in_cs/harts_ok ok=`. Trước khi nối đường nóng, ring còn message ⇒ `pending>0`,
#      `drained=0`, `ok=0` ⇒ runner **đỏ** (đỏ-trước của `KT-454`).
#
# Tỷ lệ chờ = `contended / acquired`, in dạng **phần triệu** (`ratio_ppm`). Hart đơn lẻ ⇒ 0; càng
# nhiều hart cùng vào vùng găng ⇒ càng cao. Đây là **đại lượng** làm tiêu chuẩn kích hoạt khoá
# Per-Hart / đa cụm `S3`.
#
# **Ngưỡng của `kind=perhart`**: `ratio_ppm < 50000` (< 5 %) + `overlap=0` + `in_cs=0` +
# `done=mask` + `mismatch=0` + `ctl=1` + `octl=1` + `order=0` + `trips=0`. Ngưỡng của `kind=bkl`
# **giữ nguyên** KT-415 (chỉ kiểm số đo hợp lệ, không đặt trần mới). **`KT-454`** thêm ngưỡng
# `kind=ipi`: `drained ≥ posted > 0`, `pending=0`, `bkl=0` (**BKL không tăng** — đường nóng không
# cướp BKL), `ph>0` (có đi qua `PerHartLock`), `overlap=0`, `in_cs=0`, `order=0`, `trips=0`,
# `harts_ok=harts`, `ok=1`.
#
# Dùng:
#   bash tools/bench-bkl.sh [--smp N] [--mode both|bkl|perhart] [--csv <tệp>] [--no-build]
#                              [--icount] [--dry-run]
#
# # Vì sao mặc định **KHÔNG** `-icount` (khác `vifast-bench --smoke`)
#
# `-icount` làm QEMU chạy các vCPU **luân phiên** (một vCPU một lúc) và đồng hồ ảo tiến theo **số
# lệnh**. Đo được (KT-415): với `-icount`, 4 hart cho `contended=0` — mỗi hart chạy trọn lát của nó
# nên gần như **không bao giờ** chạm khoá đang bị giữ; tỷ lệ chờ **biến mất** (số đo SAI bản chất,
# không phải "ít tranh chấp"). Không `-icount` (TCG chạy song song thật) cho `contended/acquired`
# ≈ 97 %. Tỷ lệ chờ là **đại lượng không thứ nguyên** nên không cần đồng hồ ảo; `-icount` chỉ cần
# cho phép đo **thời gian**. Vì vậy mặc định tắt, `--icount` để tái lập phép đo đối chứng.
#
# `wall_ms` của mỗi dòng CSV là **cả lượt boot** (hai pha), không phải riêng từng pha — `ratio_ppm`
# mới là đại lượng so sánh A/B.
#
# Exit: 0 = đo xong (mọi hart báo DONE ở **mọi** chế độ được kiểm, evidence hợp quy chuẩn);
#       1 = boot/evidence/ngưỡng đỏ; 2 = môi trường (cargo/QEMU/OpenSBI/python) thiếu;
#       3 = TỪ CHỐI ĐO (tham số sai).
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=../bin/lib/os-root.sh
. "$HERE/../bin/lib/os-root.sh"
os_root_init "$HERE"
V2_ROOT="$OS_SRC"
BOOT_LIB="$V2_ROOT/test/boot/lib/env.sh"
CSV="${V2_BKL_CSV:-$V2_ROOT/test/perf/bkl.csv}"
CSV_HEADER="measure,build_id,arch,mode,icount,harts,ops,acquired,contended,ratio_ppm,wall_ms,qemu_rc,ok"
# **`KT-450`** — trần `ratio_ppm` của chế độ `perhart` (< 5 %) và các bất biến kèm theo.
PERHART_RATIO_MAX=50000

PY=""
for c in python3.12 python3.11 python3; do
    if command -v "$c" >/dev/null 2>&1 && "$c" -c 'import tomllib' >/dev/null 2>&1; then
        PY="$(command -v "$c")"
        break
    fi
done

ICount="shift=auto,align=off,sleep=off"
ICountCSV="$(printf '%s' "$ICount" | tr ',' '+')"

die() {
    echo "bench-bkl: $*" >&2
    exit 2
}

usage() {
    sed -n '2,51p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
}

SMP=4
DO_BUILD=1
DRY=0
USE_ICOUNT=0
MODE="both"
while [ $# -gt 0 ]; do
    case "$1" in
        --smp) shift; SMP="${1:?--smp cần giá trị}" ;;
        --mode) shift; MODE="${1:?--mode cần giá trị}" ;;
        --csv) shift; CSV="${1:?--csv cần giá trị}" ;;
        --no-build) DO_BUILD=0 ;;
        --icount) USE_ICOUNT=1 ;;
        --dry-run) DRY=1 ;;
        --help | -h) usage; exit 0 ;;
        *) die "tham số lạ: $1 (--smp|--mode|--csv|--no-build|--icount|--dry-run)" ;;
    esac
    shift
done

case "$SMP" in
    '' | *[!0-9]*) die "--smp phải là số nguyên dương (nhận '$SMP')" ;;
esac
[ "$SMP" -ge 1 ] && [ "$SMP" -le 8 ] || die "--smp ngoài 1..8 (MAX_HARTS=8)"
case "$MODE" in
    both | bkl | perhart) ;;
    *) die "--mode phải là both|bkl|perhart (nhận '$MODE')" ;;
esac
# **`KT-450`** — ngưỡng `perhart` dùng **cả** ở dry-run và ở đường thật (một định nghĩa).
ratio_ok() {
    case "${1:-}" in
        '' | *[!0-9]*) return 1 ;;
    esac
    [ "$1" -lt "$PERHART_RATIO_MAX" ]
}
# Chế độ cần kiểm: `both` ⇒ cả hai; ngược lại đúng một.
want() {
    [ "$MODE" = both ] || [ "$MODE" = "$1" ]
}
[ -n "$PY" ] || die "cần python ≥3.11 có tomllib"

# ---------------------------------------------------------------- dry-run (không QEMU)
if [ "$DRY" -eq 1 ]; then
    fail=0
    n=0
    say() {
        n=$((n + 1))
        if [ "$1" = ok ]; then echo "ok $n - $2"; else echo "not ok $n - $2"; fail=$((fail + 1)); fi
    }
    echo "TAP version 13"
    echo "1..6"
    case "$ICount" in
        *shift=*align=*sleep=*) say ok "-icount có shift/align/sleep" ;;
        *) say fail "-icount thiếu thành phần" ;;
    esac
    [ "$CSV_HEADER" = "measure,build_id,arch,mode,icount,harts,ops,acquired,contended,ratio_ppm,wall_ms,qemu_rc,ok" ] &&
        say ok "schema bkl.csv khớp" || say fail "schema bkl.csv lệch"
    tmp="$(mktemp "${TMPDIR:-/tmp}/kt450-bkl.XXXXXX")" || die "mktemp lỗi"
    printf '%s\nbkl,abc123,riscv64,bkl,%s,4,80000,80010,1234,15423,0,0,1\nperhart,abc123,riscv64,perhart,none,4,8000,8004,0,0,0,0,1\n' \
        "$CSV_HEADER" "$ICountCSV" >"$tmp"
    if "$PY" - "$tmp" <<'PYEOF'
import csv, sys
rows = list(csv.DictReader(open(sys.argv[1])))
by = {r["measure"]: r for r in rows}
assert len(rows) == 2 and set(by) == {"bkl", "perhart"}, rows
assert by["bkl"]["measure"] == "bkl" and by["bkl"]["icount"].count("=") == 3, rows
assert int(by["bkl"]["ratio_ppm"]) == 15423 and int(by["bkl"]["harts"]) == 4, rows
assert by["perhart"]["mode"] == "perhart" and int(by["perhart"]["contended"]) == 0, rows
assert int(by["perhart"]["ratio_ppm"]) == 0, rows
PYEOF
    then
        say ok "round-trip bkl.csv (nhãn bkl + perhart cách nhau bằng cột measure)"
    else
        say fail "round-trip bkl.csv"
    fi
    # Ngưỡng `perhart`: 0 và 49.999 đạt, 50.000 (biên) và 250.000 **phải** bị từ chối, rỗng cũng
    # phải bị từ chối — ca âm chứng minh phép so không phải luôn đúng.
    if ratio_ok 0 && ratio_ok 49999 && ! ratio_ok 50000 && ! ratio_ok 250000 && ! ratio_ok ""; then
        say ok "ngưỡng perhart: 0/49999 đạt, 50000/250000/rỗng bị từ chối (< 5 %)"
    else
        say fail "ngưỡng perhart sai (biên 50000 phải bị từ chối)"
    fi
    rm -f "$tmp"
    [ -e "$tmp" ] && say fail "tệp tạm còn sót" || say ok "không rò rỉ tệp tạm"
    if [ "$fail" -ne 0 ]; then
        echo "# bench-bkl dry-run: $fail/$n lỗi"
        exit 1
    fi
    echo "# bench-bkl dry-run: $n/$n PASS (không QEMU)"
    exit 0
fi

TARGET="riscv64gc-unknown-none-elf"
# **Bắt buộc** dùng `CARGO_TARGET_DIR` khi có (worktree không được đẻ `target/` — ngân sách đĩa).
TARGET_DIR="${CARGO_TARGET_DIR:-$V2_ROOT/kernel/target}"
IMAGE="$TARGET_DIR/$TARGET/release/vifast-kbin-riscv64"
MANIFEST="$V2_ROOT/kernel/Cargo.toml"
LOGDIR="${TMPDIR:-/tmp}/vifast-bench-bkl-$$"
mkdir -p "$LOGDIR" || die "không tạo được $LOGDIR"

command -v cargo >/dev/null 2>&1 || die "không có cargo"
QEMU="$(command -v qemu-system-riscv64 || true)"
[ -n "$QEMU" ] || die "không có qemu-system-riscv64"
SBI="${OPENSBI:-}"
if [ -z "$SBI" ]; then
    for c in /opt/homebrew/share/qemu/opensbi-riscv64-generic-fw_dynamic.bin \
        /usr/share/qemu/opensbi-riscv64-generic-fw_dynamic.bin \
        /usr/local/share/qemu/opensbi-riscv64-generic-fw_dynamic.bin; do
        [ -f "$c" ] && { SBI="$c"; break; }
    done
fi
[ -f "${SBI:-/nonexistent}" ] || die "không tìm thấy OpenSBI fw_dynamic (đặt OPENSBI=...)"

# shellcheck source=/dev/null
[ -f "$BOOT_LIB" ] && . "$BOOT_LIB"
# shellcheck source=/dev/null
. "$V2_ROOT/test/boot/qemu_guard.sh"
QG_LOG="$LOGDIR/qemu-guard.log"
qg_init || die "qemu_guard không khởi tạo được (thiếu perl?)"
trap 'qg_cleanup 2>/dev/null || true; rm -rf "$LOGDIR"' EXIT INT TERM HUP

if [ "$DO_BUILD" -eq 1 ]; then
    echo "# build ảnh bench ($TARGET, release, features=bench-bkl — hai chế độ bkl + perhart)"
    if ! cargo build --manifest-path "$MANIFEST" -p vifast-kbin-riscv64 \
        --bin vifast-kbin-riscv64 --target "$TARGET" --release --features bench-bkl \
        >"$LOGDIR/build.log" 2>&1; then
        tail -15 "$LOGDIR/build.log" >&2
        die "build ảnh FAIL"
    fi
fi
[ -f "$IMAGE" ] || die "không thấy ảnh $IMAGE (chạy không --no-build)"

if [ "$USE_ICOUNT" -eq 1 ]; then
    MODE_BKL="bkl-icount"
    MODE_PERHART="perhart-icount"
    ICOUNT_COL="$ICountCSV"
    ICOUNT_ARGS=(-icount "$ICount")
else
    MODE_BKL="bkl"
    MODE_PERHART="perhart"
    ICOUNT_COL="none"
    ICOUNT_ARGS=()
fi
echo "# bench-bkl: arch=riscv64 smp=$SMP mode=$MODE icount=$ICOUNT_COL (số ĐO, không phải smoke)"
LOG="$LOGDIR/boot.log"
T0_MS="$("$PY" -c 'import time;print(int(time.time()*1000))')"
if ! qg_boot "$LOG" 300 "$QEMU" -machine virt,aia=none,aclint=on -bios "$SBI" \
    -kernel "$IMAGE" -nographic -cpu rv64 -m 128M -smp "$SMP" -no-reboot \
    ${ICOUNT_ARGS[@]+"${ICOUNT_ARGS[@]}"}; then
    QRC="$QG_LAST_RC"
else
    QRC=0
fi
T1_MS="$("$PY" -c 'import time;print(int(time.time()*1000))')"
WALL_MS=$((T1_MS - T0_MS))

ok=1
grep -q '^ok 1 - k3 boot$' "$LOG" || { echo "not ok - thiếu 'ok 1 - k3 boot'" >&2; ok=0; }
grep -q '^# k3 halt$' "$LOG" || { echo "not ok - thiếu '# k3 halt'" >&2; ok=0; }
grep -q '^# build: ' "$LOG" || { echo "not ok - thiếu '# build:'" >&2; ok=0; }
[ "$QRC" -eq 0 ] || { echo "not ok - QEMU rc=$QRC (log $LOG)" >&2; ok=0; }

BUILD_ID="$(sed -n 's/^# build: .*inputs=\([0-9a-f]\{8,\}\).*/\1/p' "$LOG" | head -1)"
[ -n "$BUILD_ID" ] || BUILD_ID="unknown"

# **Bộ phân tích chuẩn** (KT-403): đọc evidence `key=value` theo **tên trường**, không theo thứ tự.
if ! "$PY" "$V2_ROOT/tools/telemetry.py" --file "$LOG" --prefix bench \
    --require kind --require harts --require ops --require acquired --require contended \
    --require ratio_ppm --require done >"$LOGDIR/telemetry.out" 2>&1; then
    echo "not ok - telemetry 'bench' sai quy chuẩn" >&2
    cat "$LOGDIR/telemetry.out" >&2
    ok=0
fi
# Hai dòng `# bench:` (một mỗi `kind`) ⇒ chọn theo **nhãn** `kind`, không theo thứ tự xuất hiện.
TELEM="$("$PY" - "$LOGDIR/telemetry.out" <<'PYEOF'
import json, sys
rows = {}
for raw in open(sys.argv[1]):
    raw = raw.strip()
    if not raw.startswith("{"):
        continue
    d = json.loads(raw)["fields"]
    kind = d.get("kind")
    if kind:
        rows[kind] = d
keys = ("kind", "harts", "ops", "acquired", "contended", "in_cs", "overlap", "ratio_ppm", "done",
        "mask", "pub", "drain", "trace", "read", "mismatch", "flush", "ctl", "order", "trips",
        "octl", "posted", "drained", "pending", "bkl", "ph", "harts_ok", "ok")
out = []
for kind in ("bkl", "perhart", "ipi"):
    if kind in rows:
        d = rows[kind]
        out.append(" ".join([kind] + [f"{k}={d[k]}" for k in keys if k in d]))
print("\n".join(out))
PYEOF
)"
printf '%s\n' "$TELEM" | grep -q . && echo "# bench-bkl telemetry: $(printf '%s' "$TELEM" | tr '\n' '|')"

# `get <kind> <trường>` — đọc theo **tên** trong dòng của `kind`; rỗng ⇔ thiếu.
get() {
    printf '%s\n' "$TELEM" | grep "^$1 " | tr ' ' '\n' | sed -n "s/^$2=//p" | head -1
}

# ---------------------------------------------------------------- chế độ `kind=bkl` (KT-415)
if want bkl; then
    KIND="$(get bkl kind)"
    HARTS="$(get bkl harts)"
    OPS="$(get bkl ops)"
    ACQ="$(get bkl acquired)"
    CON="$(get bkl contended)"
    RATIO="$(get bkl ratio_ppm)"
    DONE="$(get bkl done)"
    MASK="$(get bkl mask)"

    [ "$KIND" = "bkl" ] || { echo "not ok - kind='$KIND' (cần 'bkl')" >&2; ok=0; }
    [ -n "$HARTS" ] && [ "$HARTS" -ge 1 ] 2>/dev/null || { echo "not ok - harts='$HARTS'" >&2; ok=0; }
    [ -n "$OPS" ] && [ "$OPS" -gt 0 ] 2>/dev/null || { echo "not ok - ops='$OPS'" >&2; ok=0; }
    [ -n "$ACQ" ] && [ "$ACQ" -gt 0 ] 2>/dev/null || { echo "not ok - acquired='$ACQ'" >&2; ok=0; }
    [ -n "$RATIO" ] || { echo "not ok - thiếu ratio_ppm" >&2; ok=0; }
    [ -n "$CON" ] || { echo "not ok - thiếu contended" >&2; ok=0; }
    # Mọi hart phải báo DONE: `done` == `mask` (cùng bitmask) — nếu không, số đo chỉ của một phần hart.
    if [ -n "$DONE" ] && [ -n "$MASK" ] && [ "$DONE" != "$MASK" ]; then
        echo "not ok - không phải mọi hart báo DONE (done=$DONE mask=$MASK)" >&2
        ok=0
    fi
    BKL_OK="$ok"
    [ "$ok" -eq 1 ] && echo "# bench-bkl: bkl OK — harts=${HARTS:-?} ops=${OPS:-?} acquired=${ACQ:-?} contended=${CON:-?} ratio_ppm=${RATIO:-?}"
fi

# ------------------------------------------------- chế độ `kind=perhart` (KT-450, S3 p1)
if want perhart; then
    PKIND="$(get perhart kind)"
    PHARTS="$(get perhart harts)"
    POPS="$(get perhart ops)"
    PACQ="$(get perhart acquired)"
    PCON="$(get perhart contended)"
    PINCS="$(get perhart in_cs)"
    POVL="$(get perhart overlap)"
    PRATIO="$(get perhart ratio_ppm)"
    PDONE="$(get perhart done)"
    PMASK="$(get perhart mask)"
    PPUB="$(get perhart pub)"
    PDRAIN="$(get perhart drain)"
    PTRACE="$(get perhart trace)"
    PREAD="$(get perhart read)"
    PMISMATCH="$(get perhart mismatch)"
    PFLUSH="$(get perhart flush)"
    PCTL="$(get perhart ctl)"
    PORDER="$(get perhart order)"
    PTRIPS="$(get perhart trips)"
    POCTL="$(get perhart octl)"

    [ "$PKIND" = "perhart" ] || { echo "not ok - kind='$PKIND' (cần 'perhart')" >&2; ok=0; }
    [ -n "$PHARTS" ] && [ "$PHARTS" -ge 1 ] 2>/dev/null || { echo "not ok - perhart harts='$PHARTS'" >&2; ok=0; }
    [ -n "$POPS" ] && [ "$POPS" -gt 0 ] 2>/dev/null || { echo "not ok - perhart ops='$POPS'" >&2; ok=0; }
    [ -n "$PACQ" ] && [ "$PACQ" -gt 0 ] 2>/dev/null || { echo "not ok - perhart acquired='$PACQ'" >&2; ok=0; }
    # Bất biến khoá: không chồng lấn, không ai còn trong vùng găng, mọi hart báo DONE.
    [ "$POVL" = "0" ] || { echo "not ok - perhart overlap='$POVL' (cần 0)" >&2; ok=0; }
    [ "$PINCS" = "0" ] || { echo "not ok - perhart in_cs='$PINCS' (cần 0)" >&2; ok=0; }
    if [ -n "$PDONE" ] && [ -n "$PMASK" ] && [ "$PDONE" != "$PMASK" ]; then
        echo "not ok - perhart không phải mọi hart báo DONE (done=$PDONE mask=$PMASK)" >&2
        ok=0
    fi
    # **Ngưỡng A/B**: `ratio_ppm` < 5 % (< 50.000 ppm) so với ~979.000 ppm của BKL (KT-424).
    ratio_ok "$PRATIO" || { echo "not ok - perhart ratio_ppm='$PRATIO' (cần < $PERHART_RATIO_MAX)" >&2; ok=0; }
    # **Việc thật**: publish/trace/read đúng bằng số vòng, drain > 0 (traffic liên hart), đọc lại
    # luôn khớp giá trị vừa ghi.
    [ "$PPUB" = "$POPS" ] || { echo "not ok - perhart pub='$PPUB' ≠ ops='$POPS'" >&2; ok=0; }
    [ "$PTRACE" = "$POPS" ] || { echo "not ok - perhart trace='$PTRACE' ≠ ops='$POPS'" >&2; ok=0; }
    [ "$PREAD" = "$POPS" ] || { echo "not ok - perhart read='$PREAD' ≠ ops='$POPS'" >&2; ok=0; }
    [ -n "$PDRAIN" ] && [ "$PDRAIN" -gt 0 ] 2>/dev/null || { echo "not ok - perhart drain='$PDRAIN' (cần > 0)" >&2; ok=0; }
    [ "$PMISMATCH" = "0" ] || { echo "not ok - perhart mismatch='$PMISMATCH' (cần 0)" >&2; ok=0; }
    [ -n "$PFLUSH" ] && [ "$PFLUSH" -ge 1 ] 2>/dev/null || { echo "not ok - perhart flush='$PFLUSH' (cần ≥ 1)" >&2; ok=0; }
    # **Đối chứng**: khoá có răng (`ctl`), bộ phát hiện nghịch thứ tự phân biệt trong/ngoài (`octl`).
    [ "$PCTL" = "1" ] || { echo "not ok - perhart ctl='$PCTL' (cần 1: khoá phải từ chối re-entry)" >&2; ok=0; }
    [ "$POCTL" = "1" ] || { echo "not ok - perhart octl='$POCTL' (cần 1: bộ phát hiện phải phân biệt trong/ngoài)" >&2; ok=0; }
    [ "$PORDER" = "0" ] || { echo "not ok - perhart order='$PORDER' (cần 0: 0 nghịch thứ tự khoá)" >&2; ok=0; }
    [ "$PTRIPS" = "0" ] || { echo "not ok - perhart trips='$PTRIPS' (cần 0: không lần nào vượt trần chờ)" >&2; ok=0; }
    [ "$ok" -eq 1 ] && echo "# bench-bkl: perhart OK — harts=${PHARTS:-?} ops=${POPS:-?} acquired=${PACQ:-?} contended=${PCON:-?} ratio_ppm=${PRATIO:-?} drain=${PDRAIN:-?} ctl=${PCTL:-?} octl=${POCTL:-?} order=${PORDER:-?}"
fi

# ------------------------------------------- chế độ `kind=ipi` (KT-454, S3 p2 — đường nóng thật)
# Chạy cùng lượt với `perhart` (cùng boot): đường ngắt `on_ipi_interrupt` phải rút `Tier2` dưới
# `PerHartLock[h]` mà **không** cướp BKL. Trước khi nối: `pending>0 drained=0 bkl=0 ok=0` ⇒ đỏ.
if want perhart; then
    IKIND="$(get ipi kind)"
    IHARTS="$(get ipi harts)"
    IPOSTED="$(get ipi posted)"
    IDRAINED="$(get ipi drained)"
    IPENDING="$(get ipi pending)"
    IBKL="$(get ipi bkl)"
    IPH="$(get ipi ph)"
    IORDER="$(get ipi order)"
    ITRIPS="$(get ipi trips)"
    IOVL="$(get ipi overlap)"
    IINCS="$(get ipi in_cs)"
    IHARTS_OK="$(get ipi harts_ok)"
    IOK="$(get ipi ok)"

    [ "$IKIND" = "ipi" ] || { echo "not ok - kind='$IKIND' (cần dòng # bench: kind=ipi)" >&2; ok=0; }
    [ -n "$IHARTS" ] && [ "$IHARTS" -ge 1 ] 2>/dev/null || { echo "not ok - ipi harts='$IHARTS'" >&2; ok=0; }
    # Đỏ-trước của KT-454: không có đường nóng rút ⇒ không có message nào được drain.
    [ -n "$IPOSTED" ] && [ "$IPOSTED" -gt 0 ] 2>/dev/null || { echo "not ok - ipi posted='$IPOSTED' (cần > 0)" >&2; ok=0; }
    [ -n "$IDRAINED" ] && [ "$IDRAINED" -gt 0 ] 2>/dev/null || { echo "not ok - ipi drained='$IDRAINED' (cần > 0: đường IPI phải rút Tier2)" >&2; ok=0; }
    if [ -n "$IDRAINED" ] && [ -n "$IPOSTED" ] && [ "$IDRAINED" -lt "$IPOSTED" ] 2>/dev/null; then
        echo "not ok - ipi drained=$IDRAINED < posted=$IPOSTED (mất message Tier2)" >&2
        ok=0
    fi
    [ "$IPENDING" = "0" ] || { echo "not ok - ipi pending='$IPENDING' (cần 0: ring phải được rút hết)" >&2; ok=0; }
    # **Không cướp BKL**: `bkl` là delta `lock_stats().acquired` của BKL quanh đúng cửa sổ IPI.
    [ "$IBKL" = "0" ] || { echo "not ok - ipi bkl='$IBKL' (cần 0: đường nóng không cướp BKL)" >&2; ok=0; }
    [ -n "$IPH" ] && [ "$IPH" -gt 0 ] 2>/dev/null || { echo "not ok - ipi ph='$IPH' (cần > 0: phải đi qua PerHartLock)" >&2; ok=0; }
    [ "$IOVL" = "0" ] || { echo "not ok - ipi overlap='$IOVL' (cần 0)" >&2; ok=0; }
    [ "$IINCS" = "0" ] || { echo "not ok - ipi in_cs='$IINCS' (cần 0)" >&2; ok=0; }
    [ "$IORDER" = "0" ] || { echo "not ok - ipi order='$IORDER' (cần 0: 0 nghịch thứ tự khoá)" >&2; ok=0; }
    [ "$ITRIPS" = "0" ] || { echo "not ok - ipi trips='$ITRIPS' (cần 0: không vượt trần chờ)" >&2; ok=0; }
    [ -n "$IHARTS_OK" ] && [ "$IHARTS" = "$IHARTS_OK" ] 2>/dev/null || { echo "not ok - ipi harts_ok='$IHARTS_OK' ≠ harts='$IHARTS'" >&2; ok=0; }
    [ "$IOK" = "1" ] || { echo "not ok - ipi ok='$IOK' (cần 1)" >&2; ok=0; }
    [ "$ok" -eq 1 ] && echo "# bench-bkl: ipi OK — harts=${IHARTS:-?} posted=${IPOSTED:-?} drained=${IDRAINED:-?} bkl=${IBKL:-?} ph=${IPH:-?} order=${IORDER:-?} trips=${ITRIPS:-?}"
fi

mkdir -p "$(dirname "$CSV")" || die "không tạo được $(dirname "$CSV")"
if [ ! -s "$CSV" ]; then
    printf '%s\n' "$CSV_HEADER" >"$CSV"
fi
if want bkl; then
    printf 'bkl,%s,riscv64,%s,%s,%s,%s,%s,%s,%s,%d,%d,%d\n' \
        "$BUILD_ID" "$MODE_BKL" "$ICOUNT_COL" "${HARTS:-0}" "${OPS:-0}" "${ACQ:-0}" "${CON:-0}" "${RATIO:-0}" \
        "$WALL_MS" "$QRC" "${BKL_OK:-0}" >>"$CSV"
fi
if want perhart; then
    printf 'perhart,%s,riscv64,%s,%s,%s,%s,%s,%s,%s,%d,%d,%d\n' \
        "$BUILD_ID" "$MODE_PERHART" "$ICOUNT_COL" "${PHARTS:-0}" "${POPS:-0}" "${PACQ:-0}" "${PCON:-0}" "${PRATIO:-0}" \
        "$WALL_MS" "$QRC" "$ok" >>"$CSV"
fi
echo "# bench-bkl: build_id=$BUILD_ID wall_ms=$WALL_MS qemu_rc=$QRC ok=$ok"
echo "# bench-bkl: history=$CSV (nhãn measure=bkl|perhart)"

[ "$ok" -eq 1 ] || exit 1
echo "# bench-bkl: PASS — nhãn=$MODE"
exit 0
