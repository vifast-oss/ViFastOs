#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **KT-408b** — bằng chứng `pmemsave` **đầu-cuối**: QEMU ghi RAM ra tệp, rồi kiểm vùng
# `.corespace` của ring trace 32 B (`RING`/`HEADS`/`COUNTS`) **trong chính tệp đó** (`D2-09`).
#
# Vì sao có tệp này
# ----------------
# `KT-408` (ring trace 32 B trong `.corespace` NOLOAD) chỉ có bằng chứng **byte-level ở test host**
# (`kt408_ring_trace_32_b`); nợ chuyển tiếp của nó là "chứng minh ring **có thật trong RAM ảnh**,
# đọc được bằng `pmemsave`". Khi chạy đầu-cuối lần đầu (`KT-408b`) hoá ra `RING` **không có trong
# ảnh**: LTO + DSE xoá `static` nội bộ vì bare-metal không ai đọc (`llvm-nm` chỉ thấy
# `HEADS`/`COUNTS`, `.corespace` = `Machine` + 128 B). Vá `#[used]` trong
# `lib/vifast-sync/src/kernel_ring.rs` rồi runner này chứng minh lại từ đầu.
#
# Cách đo (không nới ngưỡng nào)
# -----------------------------
# 1. build `vifast-kbin-ktest` (`--features suite-base`, release, `lto = true` — **đúng** cấu hình
#    ảnh sản phẩm) rồi đọc `RING`/`HEADS`/`COUNTS` bằng `llvm-nm` của rustc hiện hành;
# 2. QEMU (`-machine virt,aia=none,aclint=on -bios OpenSBI -kernel ảnh`, `qemu_guard.sh` theo
#    `D2-116`) mở **monitor HMP** + **gdbstub** trên unix socket, serial ra tệp, `-S` (khách chờ
#    gdb `c`); kernel riscv64 **identity-map** `0x8020_0000` (`plat-riscv64/src/mmu.rs`) ⇒
#    `PA == VA` của ký hiệu;
# 3. `pmemsave_ring.py` nối **gdbstub** từ sớm, đặt hai breakpoint tại đúng hai điểm kiểm (ngay
#    sau `ok 42` — trước mọi bản ghi của pha core — và ngay sau `ok 59` — trước `mem_phase`/
#    `smp_suite`), mỗi điểm dừng gửi `pmemsave <pa> <n> <tệp>` cho `RING`/`HEADS`/`COUNTS` ⇒
#    QEMU **tự ghi** RAM ra tệp (VM đang bị gdbstub dừng ⇒ ảnh chụp nguyên tử). **KT-834**: chờ
#    marker serial rồi mới `stop` là race — dưới `-icount` khách chạy 20 TAP pha core trong ~80 ms
#    host, host thấy `ok 42` khi khách đã ở `ok 45`; khi trễ hơn, ảnh chụp `b` rơi vào TAP 67
#    `smp 4 hart preemptive` (`Machine::set_harts(4)` trên `-smp 1` ⇒ 8 bản ghi/hart cho hart
#    1..3) hoặc cả hai marker cùng xả vào tệp trước ảnh chụp đầu (`HEADS[0]` không tăng).
#    Breakpoint gdbstub bỏ hẳn race; cửa sổ serial (`ok 42` có / `ok 43` chưa; `ok 59` có /
#    `ok 60` chưa) được kiểm ngay tại điểm dừng;
# 4. kiểm tệp: vùng `[__corespace_start, __corespace_end)` chứa cả ba ký hiệu; `count =
#    min(head, PER_HART)`; `head` **tăng** giữa hai ảnh chụp (ring sống); bản ghi 32 B giải mã
#    được bằng `tools/vifast-trace.py` (đúng `spec/abi.toml [trace]`);
# 5. lưu **log + tệp mẫu** vào `test/trace/` (bằng chứng thường trực, không phải `/tmp`).
#
# Dùng:
#   bash test/boot/pmemsave-ring.sh [OUT_DIR]     # mặc định OUT_DIR = test/trace
#   bash test/boot/pmemsave-ring.sh --red-selftest  # 0 QEMU/0 build: validator trên fixture
# Exit: 0 = PASS (đủ 5 mục trên); 1 = ĐỎ; 2 = dùng sai; 3 = TỪ CHỐI ĐO/thiếu hạ tầng.
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=../../bin/lib/os-root.sh
. "$HERE/../../bin/lib/os-root.sh"
os_root_init "$HERE"
V2_ROOT="$OS_SRC"
REPO="$(cd "$V2_ROOT" && pwd)"
OUT=""
RED_SELFTEST=""
while [ $# -gt 0 ]; do
    case "$1" in
        --red-selftest) RED_SELFTEST=1; shift ;;
        -h | --help)
            cat <<'EOF'
Dùng: bash test/boot/pmemsave-ring.sh [OUT_DIR]
      bash test/boot/pmemsave-ring.sh --red-selftest   # 0 QEMU/0 build: validator trên fixture
Exit: 0 = PASS; 1 = ĐỎ; 2 = dùng sai; 3 = TỪ CHỐI ĐO/thiếu hạ tầng.
EOF
            exit 0
            ;;
        *)
            [ -z "$OUT" ] || {
                echo "pmemsave-ring.sh: tham số lạ '$1'" >&2
                exit 2
            }
            OUT="$1"
            shift
            ;;
    esac
done
[ -n "$OUT" ] || OUT="$V2_ROOT/test/trace"
# `--red-selftest` không ghi vào log bằng chứng thường trực (`test/trace`).
if [ "$RED_SELFTEST" = "1" ]; then
    OUT="$(mktemp -d "${TMPDIR:-/tmp}/pmemsave-selftest.XXXXXX")" || exit 1
fi
TARGET="riscv64gc-unknown-none-elf"
MANIFEST="$V2_ROOT/kernel/Cargo.toml"
IMG_DIR="${CARGO_TARGET_DIR:-$V2_ROOT/kernel/target}/$TARGET/release"
IMAGE="$IMG_DIR/vifast-kbin-ktest"
TIMEOUT_DS=200 # 20 s/boot — cùng ngân sách `ktest.sh` (D2-72 Q10), KHÔNG nới
RING_BYTES=8192 # 8 hart × 32 bản ghi × 32 B (`kernel_ring::CAP * record_bytes`)
PER_HART=32
BLOB_BYTES=$((RING_BYTES + 128)) # RING | HEADS (8×u64) | COUNTS (8×u64) — một `pmemsave` nguyên tử

export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin:$PATH"

die() { echo "pmemsave-ring.sh: $*" >&2; exit 1; }
# `sha256_of <tệp>` — sha256 hex (shasum trên macOS → sha256sum hoặc python3 hashlib trên Linux).
sha256_of() {
    local out=""
    if command -v shasum >/dev/null 2>&1; then
        out="$(shasum -a 256 "$1" 2>/dev/null | cut -d' ' -f1)"
    elif command -v sha256sum >/dev/null 2>&1; then
        out="$(sha256sum "$1" 2>/dev/null | cut -d' ' -f1)"
    else
        out="$(python3 -c 'import hashlib,sys; print(hashlib.sha256(open(sys.argv[1],"rb").read()).hexdigest())' "$1" 2>/dev/null)"
    fi
    [ -n "$out" ] || return 1
    printf '%s\n' "$out"
}
refuse() { echo "pmemsave-ring.sh: TỪ CHỐI ĐO — $*" >&2; exit 3; }

# ---------------------------------------------------------------- **KT-408f (G1)** `--red-selftest`
# Fixture **0 QEMU/0 build**: sinh `meta-{a,b}.json` + `ring-{a,b}.bin` rồi chạy validator
# `lib/pmemsave-check.py`. Ca dương: fixture đủ điều kiện ⇒ PASS. Mỗi ca âm sửa **một** chỗ ⇒
# validator phải ĐỎ **đúng lý do** (không chỉ `rc != 0`).
pmemsave_fixture() { # <dir> <mode>
    python3 - "$1" "$2" <<'PY'
import json
import struct
import sys

d, mode = sys.argv[1], sys.argv[2]
RING = 8192


def write(tag, head, n_override=None, kind=1, ring_len=RING, extra=0, tns_back=False):
    n = min(head, 32) if n_override is None else n_override
    heads = [head] + [0] * 7
    counts = [n, extra] + [0] * 6
    json.dump({"heads": {"values": heads}, "counts": {"values": counts}},
              open("%s/meta-%s.json" % (d, tag), "w"))
    buf = bytearray(ring_len)
    for i in range(n):
        t_ns = 1000 + i * 10
        if tns_back and i == n - 1 and n > 1:
            t_ns = 1000
        struct.pack_into("<QHHIQQ", buf, i * 32, t_ns, 0, kind, 1, 0, 0)
    open("%s/ring-%s.bin" % (d, tag), "wb").write(bytes(buf))


ha, hb = 5, 7
write("a", ha)
if mode == "head-khong-tang":
    write("b", ha)
elif mode == "count-lech":
    write("b", hb, n_override=hb - 1)
elif mode == "ring-sai-co":
    write("b", hb, ring_len=RING - 192)
elif mode == "kind-ngoai":
    write("b", hb, kind=9)
elif mode == "tns-lui":
    write("b", hb, tns_back=True)
elif mode == "hart-khac":
    write("b", hb, extra=1)
else:
    write("b", hb)
PY
}

pmemsave_red_selftest() {
    local tmp ca=0 fails=0 dir out
    tmp="$(mktemp -d "${TMPDIR:-/tmp}/pmemsave-rs.XXXXXX")" || return 2
    _ok() { ca=$((ca + 1)); echo "ok $ca - $1"; }
    _bad() { ca=$((ca + 1)); fails=$((fails + 1)); echo "not ok $ca - $1"; }
    command -v python3 >/dev/null 2>&1 || {
        echo "pmemsave-ring.sh: không có python3 cho --red-selftest" >&2
        rm -rf "$tmp"
        return 2
    }

    # (0) ca dương — fixture đủ điều kiện phải PASS (bắt validator "đỏ với mọi log").
    dir="$tmp/good"
    mkdir -p "$dir"
    pmemsave_fixture "$dir" good
    if out="$(python3 "$HERE/lib/pmemsave-check.py" "$dir" 8192 32 2>&1)"; then
        if [ -f "$dir/records-b.bin" ]; then
            _ok "dương: fixture tốt ⇒ PASS + ghi records-b.bin ($(wc -c <"$dir/records-b.bin" | tr -d ' ') B)"
        else
            _bad "dương: fixture tốt PASS nhưng KHÔNG ghi records-b.bin"
        fi
    else
        _bad "dương: fixture tốt bị ĐỎ oan — $(printf '%s' "$out" | tail -1)"
    fi

    # (1..6) ca âm: mỗi ca sửa MỘT chỗ; phải ĐỎ (rc != 0) và lý do chứa đúng chuỗi kỳ vọng.
    mkbad() { # <tên> <mode> <chuỗi lý do>
        local dir="$tmp/$1"
        mkdir -p "$dir"
        pmemsave_fixture "$dir" "$2"
        if out="$(python3 "$HERE/lib/pmemsave-check.py" "$dir" 8192 32 2>&1)"; then
            _bad "âm ($1): fixture hỏng mà validator vẫn PASS"
        elif printf '%s' "$out" | grep -qF -- "$3"; then
            _ok "âm ($1): ĐỎ đúng lý do — $(printf '%s' "$out" | tail -1)"
        else
            _bad "âm ($1): ĐỎ nhưng lý do SAI: $(printf '%s' "$out" | tail -1)"
        fi
    }
    mkbad 'head-khong-tang' 'head-khong-tang' 'không tăng'
    mkbad 'count-lech' 'count-lech' 'COUNTS[0]'
    mkbad 'ring-sai-co' 'ring-sai-co' 'ring-'
    mkbad 'kind-ngoai' 'kind-ngoai' 'kind=9'
    mkbad 'tns-lui' 'tns-lui' 't_ns lùi'
    mkbad 'hart-khac' 'hart-khac' 'hart khác'

    # (8) thiếu tệp đầu vào ⇒ rc=2 (fail-closed, không đoán).
    dir="$tmp/thieu-tiep"
    mkdir -p "$dir"
    pmemsave_fixture "$dir" good
    rm -f "$dir/meta-b.json"
    if out="$(python3 "$HERE/lib/pmemsave-check.py" "$dir" 8192 32 2>&1)"; then
        _bad "âm (thieu-meta-b): thiếu meta-b.json mà vẫn PASS"
    elif printf '%s' "$out" | grep -qF 'thiếu tệp'; then
        _ok "âm (thieu-meta-b): ĐỎ đúng lý do — $(printf '%s' "$out" | tail -1)"
    else
        _bad "âm (thieu-meta-b): ĐỎ nhưng lý do SAI: $(printf '%s' "$out" | tail -1)"
    fi

    # (10) KT-833/KT-834: `pmemsave_ring.py` nối gdbstub + monitor sớm (socket muộn 0,6 s),
    # đặt breakpoint trước khi chạy, dừng đúng hai điểm, pmemsave qua HMP khi VM dừng, gỡ +
    # single-step + chạy tiếp; ca âm cửa sổ serial (đã có `ok 43` tại điểm dừng) phải ĐỎ.
    if out="$(python3 "$HERE/pmemsave_ring.py" --selftest 2>&1)"; then
        _ok "build (kt833-monitor-muon + kt834-gdbstub-dung-diem): $(printf '%s' "$out" | tail -1)"
    else
        _bad "build (kt833-monitor-muon + kt834-gdbstub-dung-diem): tự-test py ĐỎ — $(printf '%s' "$out" | tail -1)"
    fi

    echo
    echo "# pmemsave-ring.sh --red-selftest: $((ca - fails))/$ca ca đúng như phải"
    rm -rf "$tmp" 2>/dev/null || true
    [ "$fails" -eq 0 ]
}

mkdir -p "$OUT" || die "không tạo được $OUT"
LOG="$OUT/pmemsave-riscv64.log"
SCRATCH="$(mktemp -d "${TMPDIR:-/tmp}/kt408b.XXXXXX")" || die "không tạo được thư mục tạm"
SERIAL="$SCRATCH/serial.log"
SOCK="$SCRATCH/mon.sock" # tên ngắn: unix socket macOS giới hạn 104 byte
GDB="$SCRATCH/gdb.sock"  # gdbstub: điểm dừng xác định (KT-834)
QLOG="$SCRATCH/qemu.log"
PY_PID=""
trap 'if [ -n "$PY_PID" ]; then kill "$PY_PID" 2>/dev/null || true; fi' EXIT INT TERM HUP

# Ghi cả ra log thường trực (bằng chứng) lẫn stdout.
: >"$LOG"
exec > >(tee -a "$LOG") 2>&1
echo "# SPDX-License-Identifier: MIT OR Apache-2.0"
echo "# KT-408b — pmemsave đầu-cuối: ring trace 32 B trong .corespace (D2-09/D2-252)"
echo "# ngày $(date -u '+%Y-%m-%dT%H:%M:%SZ') UTC · máy $(uname -sm) · host $(hostname -s 2>/dev/null || echo '?')"
echo "# worktree $(pwd) · commit $(git -C "$REPO" rev-parse HEAD 2>/dev/null || echo '?')"
echo "# logdir $OUT · scratch $SCRATCH"

if [ "$RED_SELFTEST" = "1" ]; then
    pmemsave_red_selftest
    exit $?
fi
command -v cargo >/dev/null 2>&1 || refuse "không có cargo"
command -v python3 >/dev/null 2>&1 || refuse "không có python3"
QEMU="$(command -v qemu-system-riscv64 || true)"
[ -n "$QEMU" ] || refuse "không có qemu-system-riscv64"
SYSROOT="$(rustc --print sysroot 2>/dev/null)" || refuse "không đọc được rustc sysroot"
NM="$(ls "$SYSROOT"/lib/rustlib/*/bin/llvm-nm 2>/dev/null | head -1)"
[ -x "${NM:-/nonexistent}" ] || refuse "không có llvm-nm trong sysroot rustc"
SBI="${OPENSBI:-}"
if [ -z "$SBI" ]; then
    for c in /opt/homebrew/share/qemu/opensbi-riscv64-generic-fw_dynamic.bin \
        /usr/share/qemu/opensbi-riscv64-generic-fw_dynamic.bin \
        /usr/local/share/qemu/opensbi-riscv64-generic-fw_dynamic.bin; do
        [ -f "$c" ] && { SBI="$c"; break; }
    done
fi
[ -f "${SBI:-/nonexistent}" ] || refuse "không tìm thấy OpenSBI fw_dynamic (đặt OPENSBI=...)"
echo "# qemu $("$QEMU" --version 2>/dev/null | sed -n '1s/.*version \([0-9][^ ]*\).*/\1/p') · opensbi $SBI"
echo "# toolchain $(rustc -V)"
echo "# target $TARGET · features suite-base · profile release (lto = true)"

# **KT-408f (G1)** — runner này cũng mở QEMU nên phải theo **một chủ** khoá máy đo: chỉ đọc khoá;
# cổng đang giữ khoá thì được **uỷ quyền** khi `V2_MEASURE_LOCK_DELEGATED_BY` **khớp** PID chủ
# khoá thật, còn env rỗng/sai PID ⇒ vẫn TỪ CHỐI ĐO (exit 3).
# shellcheck source=/dev/null
. "$V2_ROOT/tools/measure-lock.sh"
if measure_lock_is_held && ! measure_lock_delegation_ok; then
    refuse "máy đo đang giữ khoá (T2/soak của Lead) — runner chỉ đọc khoá"
fi
if measure_lock_is_held; then
    echo "# pmemsave-ring.sh: dùng khoá của chủ pid=${V2_MEASURE_LOCK_DELEGATED_BY} (uỷ quyền qua V2_MEASURE_LOCK_DELEGATED_BY)"
fi

# ---------------------------------------------------------------- 1. build ảnh
echo "# build ảnh test base ($TARGET, release, --features suite-base)"
BUILD_LOG="$SCRATCH/build.log"
if ! cargo build --manifest-path "$MANIFEST" -p vifast-kbin-riscv64 --bin vifast-kbin-ktest \
    --features suite-base --target "$TARGET" --release >"$BUILD_LOG" 2>&1; then
    tail -20 "$BUILD_LOG" >&2
    die "build ảnh FAIL ($BUILD_LOG)"
fi
[ -f "$IMAGE" ] || die "không thấy ảnh $IMAGE"
BUILD_ID="$(grep -m1 -o 'KT-89 build identity .*' "$BUILD_LOG" || true)"
[ -n "$BUILD_ID" ] || die "không đọc được dòng danh tính bản dựng (# build:) trong $BUILD_LOG"
echo "# build: $BUILD_ID"
echo "# image $(sha256_of "$IMAGE") ($(wc -c <"$IMAGE" | tr -d ' ') B)"

# ---------------------------------------------------------------- 2. ký hiệu
SYMS="$SCRATCH/syms.txt"
"$NM" --defined-only "$IMAGE" >"$SYMS" 2>/dev/null || die "llvm-nm FAIL"
sym() { awk -v n="$1" '$3 ~ n {print $1}' "$SYMS" | head -1; }
RING_PA="$(sym 'kernel_ring4RING$')"
HEADS_PA="$(sym 'kernel_ring5HEADS$')"
COUNTS_PA="$(sym 'kernel_ring6COUNTS$')"
CS_START="$(sym '__corespace_start$')"
CS_END="$(sym '__corespace_end$')"
BP_A="$(sym 'ktest_bridge11link_report$')" # ngay sau ok 42, trước bản ghi ring đầu của pha core
BP_B="$(sym 'ktest_mem9mem_phase$')"       # ngay sau ok 59, trước mem_phase/smp_suite
for v in RING_PA HEADS_PA COUNTS_PA CS_START CS_END BP_A BP_B; do
    [ -n "${!v}" ] || die "thiếu ký hiệu $v trong ảnh — ring KHÔNG có trong RAM (xem $SYMS)"
done
hex2dec() { printf '%d' "0x$1"; }
RING_D="$(hex2dec "$RING_PA")"
HEADS_D="$(hex2dec "$HEADS_PA")"
COUNTS_D="$(hex2dec "$COUNTS_PA")"
CS_START_D="$(hex2dec "$CS_START")"
CS_END_D="$(hex2dec "$CS_END")"
echo "# sym: RING=0x$RING_PA HEADS=0x$HEADS_PA COUNTS=0x$COUNTS_PA"
echo "# sym checkpoint (gdbstub): A(link_report)=0x$BP_A B(mem_phase)=0x$BP_B"
echo "# sym: .corespace=[0x$CS_START, 0x$CS_END) = $((CS_END_D - CS_START_D)) B"
in_cs() {
    local a="$1" n="$2" name="$3"
    if [ "$a" -lt "$CS_START_D" ] || [ $((a + n)) -gt "$CS_END_D" ]; then
        die "$name (0x$(printf '%x' "$a") + $n B) KHÔNG nằm trong .corespace — sai section (D2-252)"
    fi
}
in_cs "$RING_D" "$RING_BYTES" RING
in_cs "$HEADS_D" 64 HEADS
in_cs "$COUNTS_D" 64 COUNTS
[ $((HEADS_D + 64)) -eq "$COUNTS_D" ] || die "HEADS/COUNTS không liền nhau (0x$HEADS_PA/0x$COUNTS_PA) — sửa runner"
echo "# sym: RING ⊂ HEADS ⊂ COUNTS đều trong .corespace ⇒ ring ở đúng arena NOLOAD"

# ---------------------------------------------------------------- 3. boot + pmemsave
. "$HERE/qemu_guard.sh"
QG_LOG="$SCRATCH/qemu-guard.log"
qg_init || die "qemu_guard: không khởi tạo được (thiếu perl?) — OD-K6-6"

echo "# boot QEMU (-S + monitor HMP + gdbstub) — pmemsave vùng liền nhau RING|HEADS|COUNTS ($BLOB_BYTES B)"
echo "# hai điểm dừng gdbstub: link_report (sau 'ok 42', trước pha core) và mem_phase (sau 'ok 59', trước smp_suite)"
echo "# cmd: $QEMU -machine virt,aia=none,aclint=on -bios $SBI -kernel $IMAGE -display none"
echo "#      -serial file:$SERIAL -monitor unix:$SOCK,server=on,wait=off -gdb unix:$GDB,server=on,wait=off -S -no-reboot"
echo "#      -cpu rv64 -m 128M -smp 1 -icount shift=6"
python3 -u "$HERE/pmemsave_ring.py" \
    --sock "$SOCK" --gdb "$GDB" --serial "$SERIAL" --out "$SCRATCH" \
    --blob "$RING_D:$BLOB_BYTES" --ring-size "$RING_BYTES" \
    --heads-size 64 --counts-size 64 \
    --checkpoint "a:0x$BP_A" --checkpoint "b:0x$BP_B" \
    --expect-present 'a=^ok 42 ' --expect-absent 'a=^ok 43 ' \
    --expect-present 'b=^ok 59 ' --expect-absent 'b=^ok 60 ' --timeout 20 &
PY_PID=$!

qg_boot "$QLOG" "$TIMEOUT_DS" "$QEMU" \
    -machine virt,aia=none,aclint=on -bios "$SBI" -kernel "$IMAGE" \
    -display none -serial "file:$SERIAL" -monitor "unix:$SOCK,server=on,wait=off" \
    -gdb "unix:$GDB,server=on,wait=off" -S \
    -no-reboot -cpu rv64 -m 128M -smp 1 -icount shift=6
BOOT_RC=$?
echo "# boot rc=$BOOT_RC (124 = hết ngân sách $((TIMEOUT_DS / 10)) s — ảnh test kết thúc bằng PANIC có chủ đích)"
case "$BOOT_RC" in
0 | 124) ;;
*) die "boot rc=$BOOT_RC không hợp lệ (125/126 = hạ tầng) — xem $QLOG" ;;
esac

if ! wait "$PY_PID"; then
    PY_PID=""
    die "pmemsave_ring.py FAIL — xem log phía trên (serial: $SERIAL)"
fi
PY_PID=""
echo "# serial: $(wc -l <"$SERIAL" | tr -d ' ') dòng · $(grep -c '^ok ' "$SERIAL") dòng ok · $(grep -c '^not ok' "$SERIAL") dòng not ok"

# ---------------------------------------------------------------- 4. kiểm tệp dump
echo "# kiểm tệp pmemsave: count = min(head, $PER_HART), head tăng giữa hai ảnh chụp, bản ghi 32 B"
if ! python3 "$HERE/lib/pmemsave-check.py" "$SCRATCH" "$RING_BYTES" "$PER_HART"; then
    die "kiểm cấu trúc ring trong tệp pmemsave FAIL (xem lý do ở trên)"
fi

echo "# giải mã bằng công cụ chính thức: python3 tools/vifast-trace.py <records-b.bin>"
if ! python3 "$V2_ROOT/tools/vifast-trace.py" "$SCRATCH/records-b.bin" >"$SCRATCH/decoded.txt" 2>&1; then
    cat "$SCRATCH/decoded.txt"
    die "vifast-trace.py KHÔNG giải mã được tệp pmemsave (định dạng 32 B lệch?)"
fi
head -6 "$SCRATCH/decoded.txt"
echo "# … ($(wc -l <"$SCRATCH/decoded.txt" | tr -d ' ') dòng giải mã)"

# ---------------------------------------------------------------- 5. lưu bằng chứng
SAMPLE_RING="$OUT/pmemsave-riscv64-ring.bin"
SAMPLE_HC="$OUT/pmemsave-riscv64-heads-counts.bin"
cp "$SCRATCH/ring-b.bin" "$SAMPLE_RING" || die "không lưu được $SAMPLE_RING"
cat "$SCRATCH/heads-b.bin" "$SCRATCH/counts-b.bin" >"$SAMPLE_HC" || die "không lưu được $SAMPLE_HC"
printf '# SPDX-License-Identifier: MIT OR Apache-2.0\n' >"$SAMPLE_RING.license"
printf '# SPDX-License-Identifier: MIT OR Apache-2.0\n' >"$SAMPLE_HC.license"
echo "# lưu mẫu: $SAMPLE_RING ($(wc -c <"$SAMPLE_RING" | tr -d ' ') B) sha256=$(sha256_of "$SAMPLE_RING")"
echo "# lưu mẫu: $SAMPLE_HC ($(wc -c <"$SAMPLE_HC" | tr -d ' ') B: 8×u64 HEADS rồi 8×u64 COUNTS)"
echo "# — bố cục bản ghi: t_ns:u64 | hart:u16 kind:u16 tcb:u32 | a:u64 | b:u64 (32 B, LE, spec/abi.toml [trace])"
HEAD_B="$(python3 - "$SCRATCH/meta-b.json" <<'PY'
import json
import sys

print(json.load(open(sys.argv[1]))["heads"]["values"][0])
PY
)"
N_B="$(python3 - "$SCRATCH/meta-b.json" "$PER_HART" <<'PY'
import json
import sys

print(min(json.load(open(sys.argv[1]))["heads"]["values"][0], int(sys.argv[2])))
PY
)"
echo "# == pmemsave-ring: PASS (RING/HEADS/COUNTS trong .corespace; 2 ảnh chụp head 0→$HEAD_B bản ghi;"
echo "#    $N_B bản ghi 32 B giải mã bằng vifast-trace.py) =="
exit 0
