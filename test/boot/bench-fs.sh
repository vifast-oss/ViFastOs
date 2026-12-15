#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **`KT-445`** (`D2-313`) → **`KT-447`** (`D2-314`) — runner **ĐO** thông lượng client `fs.vidl`
# trên **ảnh sản phẩm**
# `product-all`: ghi **64 KiB** rồi đọc lại **64 KiB** theo lô **512 B** (128 lô mỗi chiều), chạy
# dưới QEMU **`-icount shift=6`** (cùng khung `D2-74` mà `ktest.sh` dùng) — **3 lần**, in bảng
# **min/median/max** và kiểm bất biến.
#
# # Vì sao runner đo thay vì tin dòng in
#
# `bench_fs.elf` (`user/u1b-std/src/bin/bench_fs.rs`, `--features demo`) **tự in** số message
# (`chunks`, lấy từ `IpcStats.calls`), số vòng chờ (`turns`), thời gian `ClockRead` và kết quả so
# **từng byte**. Runner này kiểm **độc lập** từng khẳng định trên log, không tin `ok=1`:
#
#   * `chunks_write == chunks_read == 128` — số message **đo được** (65536 B / 512 B), không suy
#     từ hằng; dòng `verify` phải mang đúng hai số đó;
#   * byte đọc về khớp mẫu — kiểm **hai lần độc lập**: (a) `bench_fs` so trong guest
#     (`match=1`), (b) **host** đọc lại `/bench-fs.dat` **từ ảnh đĩa** sau khi QEMU tắt
#     (`vifast-fsutil get`) và so mẫu tất định bằng `python3` — bằng chứng **không** thể do ứng
#     dụng tự in mà có;
#   * ảnh được nạp **từ đĩa FS** (`# product exec: path=/bench_fs.elf src=fs bytes=… check=1`),
#     ELF có kích thước đã biết, 0 lệnh đặc quyền (`objdump-no-privileged.sh`);
#   * 0 `not ok`, 0 `PANIC`, 0 `# product fault`.
#
# # Số nào là số chính
#
# `chunks`/`turns` là **số chính**: chúng đếm message IPC thật, tất định giữa các lần chạy.
# Thời gian (`ms`, `thr_kb_s`) sinh từ **số lệnh đã thi hành** dưới `-icount shift=6`, nhưng
# vòng lô **ghi** có 2 lần `flush`/lô của FS nên hậu tố host (fsync của ổ đĩa trên máy đo) vẫn
# lọt vào số lệnh ⇒ **phải đọc kèm độ tản**. Runner in `# bench-fs: spread …` và đặt
# `time_unstable=1` khi độ tản vượt 2 % — đúng quy ước `KT-445` (khi thời gian không ổn định,
# chỉ dùng số lượt/message làm số chính).
#
# # Bằng chứng TAP
#
# **`KT-470`** (`D2-321`/`D2-322`) — runner in **telemetry fastpath** của lõi trước khi đo:
# ba dòng `fastpath_call=…` / `fastpath_reply_recv=…` / `fastpath_fallback=…` lấy từ
# `vifast_core::ipc_fastpath_stats()` (bộ đếm `static AtomicU32` của `KT-455`, **0 B** trong
# `Machine`). Vì bộ đếm nằm trong **ảnh kernel** và không có dòng log sản phẩm nào đọc nó (phạm
# vi `KT-470` không chạm `kernel/**`), runner đọc bằng **probe host** chạy đúng crate
# `vifast-core`: `cargo test -p vifast-core --lib kt470_fastpath_probe` — probe dựng một
# `Call` + `ReplyRecv` thật trên `Machine` rồi in dòng `# ipc fastpath: …`. Hai phép kiểm TAP:
# (1) **có** dòng bằng chứng, (2) `fastpath_call > 0` — đường `Call` nhanh **thật sự** được dùng
# (chính test probe đã `assert!` `fastpath_reply_recv > 0`, nên runner chỉ cần cửa `call`).
# `fastpath_fallback` in ra để đối chiếu, **không** đặt trần.
#
# `1..34` (`RUNS × 10 + 2 + 2`) + `ok n - <nhãn>`; exit 0 = xanh, 1 = đỏ, 2 = lỗi môi trường/công cụ.
#
# Dùng:
#   bash test/boot/bench-fs.sh                    # build ảnh + ELF, 3 boot QEMU icount
#   bash test/boot/bench-fs.sh --no-build         # dùng ảnh/ELF đã build
#   KT445_IMAGE=<ảnh> KT445_LOGDIR=/tmp/kt445-bench bash test/boot/bench-fs.sh
#
# QEMU: tối đa **3** toàn máy (AGENTS §9); runner chờ slot nếu ≥ 3 và chỉ `kill` **PID của mình**.
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=../../bin/lib/os-root.sh
. "$HERE/../../bin/lib/os-root.sh"
os_root_init "$HERE"
V2_ROOT="$OS_SRC"
REPO="$(cd "$V2_ROOT" && pwd)"
TARGET="riscv64gc-unknown-none-elf"
TARGET_DIR="${CARGO_TARGET_DIR:-$V2_ROOT/kernel/target}"
IMAGE="${KT445_IMAGE:-$TARGET_DIR/$TARGET/release/vifast-kbin-riscv64}"
U1B_MANIFEST="$V2_ROOT/user/u1b-std/Cargo.toml"
LDS="$V2_ROOT/kernel/vifast-kbin-riscv64/init/init.ld"
LOGDIR="${KT445_LOGDIR:-/tmp/kt445-bench}"
ELF="$LOGDIR/bench_fs.elf"
# **Cố định 3 lần** (yêu cầu nghiệm thu); bảng min/median/max cần đúng 3 trị.
RUNS=3
ICOUNT="shift=6"
READY_DS=1200   # 120 s tới `shell>` (đo thực tế ~0,2 s; dư cho máy bận)
TIMEOUT_DS=1800 # 180 s cho phiên bench (đo thực tế ~2 s)
CHECK_TOTAL=$((RUNS * 10 + 2 + 2))
BUILD=1
CHECKS=0
FAILS=0
CURRENT_PID=""
RUN_LOG=""
ELF_BYTES=0
FSUTIL=""
QEMU=""
SBI=""
FP_LINE=""
FP_CALL=""
FP_REPLY_RECV=""
FP_FALLBACK=""

die() {
    echo "bench-fs: $*" >&2
    exit 2
}
good() {
    CHECKS=$((CHECKS + 1))
    echo "ok $CHECKS - $1"
}
bad() {
    CHECKS=$((CHECKS + 1))
    FAILS=$((FAILS + 1))
    echo "not ok $CHECKS - $1"
}
skip() {
    CHECKS=$((CHECKS + 1))
    echo "ok $CHECKS - $1 # SKIP"
}
has() { LC_ALL=C grep -a -q -E "$2" "$1" 2>/dev/null; }
check() { # <nhãn> <log> <regex>
    if has "$2" "$3"; then good "$1"; else bad "$1 (thiếu /$3/ trong $(basename "$2"))"; fi
}
check_absent() { # <nhãn> <log> <regex>
    if has "$2" "$3"; then bad "$1 (có /$3/)"; else good "$1"; fi
}
count_match() { LC_ALL=C grep -a -c -E "$2" "$1" 2>/dev/null || true; }
sha256_of() {
    if command -v shasum >/dev/null 2>&1; then
        shasum -a 256 "$1" | awk '{print $1}'
    elif command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1" | awk '{print $1}'
    else
        echo "?"
    fi
}

# Chỉ `kill` đúng QEMU do mình tạo (AGENTS §9): đóng FIFO + kill PID đang giữ.
cleanup() {
    if [ -n "$CURRENT_PID" ] && kill -0 "$CURRENT_PID" 2>/dev/null; then
        kill "$CURRENT_PID" 2>/dev/null || true
        wait "$CURRENT_PID" 2>/dev/null || true
    fi
    CURRENT_PID=""
}
trap cleanup EXIT INT TERM

while [ "$#" -gt 0 ]; do
    case "$1" in
    --no-build) BUILD=0; shift ;;
    --image)
        [ "$#" -ge 2 ] || die "--image cần tham số"
        IMAGE="$2"
        shift 2
        ;;
    --print-logdir)
        echo "$LOGDIR"
        exit 0
        ;;
    --help | -h)
        sed -n '2,38p' "$0"
        exit 0
        ;;
    *) die "tham số lạ: $1 (--no-build|--image|--print-logdir|--help)" ;;
    esac
done

export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin:$PATH"
mkdir -p "$LOGDIR" || die "không tạo được $LOGDIR"

# ---------------------------------------------------------------- 0) công cụ

find_qemu() {
    QEMU="$(command -v qemu-system-riscv64 || true)"
    [ -n "$QEMU" ] || die "không có qemu-system-riscv64"
    SBI="${OPENSBI:-}"
    if [ -z "$SBI" ]; then
        for candidate in /opt/homebrew/share/qemu/opensbi-riscv64-generic-fw_dynamic.bin \
            /usr/share/qemu/opensbi-riscv64-generic-fw_dynamic.bin \
            /usr/local/share/qemu/opensbi-riscv64-generic-fw_dynamic.bin; do
            [ -f "$candidate" ] && SBI="$candidate" && break
        done
    fi
    [ -f "${SBI:-/nonexistent}" ] || die "không thấy OpenSBI fw_dynamic (đặt OPENSBI=...)"
}

# Số QEMU **đang chạy** (không đếm dòng `bash -c` có chuỗi lệnh): tối đa 3 toàn máy (AGENTS §9).
qemu_count() { ps -axo comm= | grep -c 'qemu-system' || true; }
wait_qemu_slot() {
    local running
    running="$(qemu_count)"
    while [ "$running" -ge 3 ]; do
        echo "# bench-fs: QEMU đang chạy $running ≥ 3 — chờ 60 s (AGENTS §9)" >&2
        sleep 60
        running="$(qemu_count)"
    done
}

# ---------------------------------------------------------------- 1) dựng đầu vào

build_image() {
    if [ "$BUILD" = 0 ] && [ -f "$IMAGE" ]; then return 0; fi
    command -v cargo >/dev/null 2>&1 || die "không có cargo (cần build ảnh product-all)"
    ( cd "$V2_ROOT/kernel" &&
        CARGO_TARGET_DIR="$TARGET_DIR" \
            cargo build --release -p vifast-kbin-riscv64 --target "$TARGET" --features product-all ) \
        >"$LOGDIR/image-build.log" 2>&1 || die "build ảnh product-all FAIL (xem $LOGDIR/image-build.log)"
    [ -f "$IMAGE" ] || die "không thấy ảnh $IMAGE sau build"
}

# Tìm `llvm-strip` của rustc hiện hành (khuôn `budget_common_llvm_size`): sysroot + host từ
# `rustc`, không hard-code toolchain/target của macOS arm64 (Linux x86_64 và toolchain ghim cũng
# tìm đúng).
find_strip() {
    if command -v llvm-strip >/dev/null 2>&1; then
        command -v llvm-strip
        return 0
    fi
    command -v rustc >/dev/null 2>&1 || return 1
    local sysroot host candidate
    sysroot="$(rustc --print sysroot 2>/dev/null || true)"
    host="$(rustc -vV 2>/dev/null | sed -n 's/^host: //p')"
    [ -n "$sysroot" ] && [ -n "$host" ] || return 1
    candidate="$sysroot/lib/rustlib/$host/bin/llvm-strip"
    [ -x "$candidate" ] || return 1
    echo "$candidate"
}

# ELF `bench_fs` = **đường build duy nhất** của bin đo (không chạm `kernel/**`: kernel `build.rs`
# chỉ dựng 2 ứng dụng của ảnh; bin đo dựng bằng cargo + linker script `init.ld` đọc-only, cùng
# khuôn `scripts/build-demo.sh`).
build_elf() {
    local raw="$TARGET_DIR/$TARGET/release/bench_fs"
    if [ "$BUILD" = 0 ] && [ -f "$ELF" ]; then return 0; fi
    [ -f "$LDS" ] || die "thiếu linker script $LDS"
    command -v cargo >/dev/null 2>&1 || die "không có cargo (cần build bench_fs.elf)"
    ( cd "$V2_ROOT" &&
        RUSTFLAGS="--cfg rt_alloc --check-cfg=cfg(rt_alloc) -C link-arg=-T$LDS" \
            CARGO_TARGET_DIR="$TARGET_DIR" \
            cargo build --manifest-path "$U1B_MANIFEST" --target "$TARGET" --release \
                --features demo --bin bench_fs \
                --config 'profile.release.panic="abort"' \
                --config 'profile.release.opt-level="z"' \
                --config 'profile.release.lto=true' \
                --config 'profile.release.codegen-units=1' \
                --config 'profile.release.debug=0' ) >"$LOGDIR/elf-build.log" 2>&1 ||
        die "build bench_fs FAIL (xem $LOGDIR/elf-build.log)"
    [ -f "$raw" ] || die "không thấy $raw sau build"
    cp -f "$raw" "$ELF" || die "copy bench_fs → $ELF FAIL"
    # `shell run` đọc cả ELF vào một Frame (`MAX_RUN_BYTES` 64 KiB, KT-441) ⇒ strip bản debug.
    local strip
    strip="$(find_strip)" || die "không thấy llvm-strip (cần strip ELF cho trần run)"
    cp -f "$ELF" "$ELF.unstripped" || die "copy bản unstripped FAIL"
    "$strip" --strip-all "$ELF" >/dev/null 2>&1 || die "llvm-strip FAIL"
    bash "$V2_ROOT/user/u1b-std/scripts/objdump-no-privileged.sh" "$ELF" \
        >"$LOGDIR/objdump.log" 2>&1 || die "bench_fs có lệnh đặc quyền (xem $LOGDIR/objdump.log)"
}

build_fsutil() {
    FSUTIL="${KT445_FSUTIL:-$TARGET_DIR/release/vifast-fsutil}"
    [ -x "$FSUTIL" ] && return 0
    ( cd "$V2_ROOT" && CARGO_TARGET_DIR="$TARGET_DIR" cargo build --release -p vifast-fsutil ) \
        >"$LOGDIR/fsutil-build.log" 2>&1 || die "build vifast-fsutil FAIL (xem $LOGDIR/fsutil-build.log)"
    [ -x "$FSUTIL" ] || die "không thấy $FSUTIL"
}

# **`KT-470`** — probe telemetry fastpath: chạy **host test** của đúng crate `vifast-core`
# (`kt470_fastpath_probe`) và bắt dòng `# ipc fastpath: call=… reply_recv=… fallback=…`.
# Không QEMU, tất định; `fastpath_call > 0` là cửa TAP (xem header).
probe_fastpath() {
    command -v cargo >/dev/null 2>&1 || die "không có cargo (cần probe ipc_fastpath_stats)"
    (
        cd "$V2_ROOT/kernel" &&
            CARGO_TARGET_DIR="$TARGET_DIR" \
                cargo test -p vifast-core --lib kt470_fastpath_probe -- --nocapture --test-threads=1
    ) >"$LOGDIR/fastpath-probe.log" 2>&1 || die "probe fastpath FAIL (xem $LOGDIR/fastpath-probe.log)"
    FP_LINE="$(LC_ALL=C grep -a -E '# ipc fastpath: call=[0-9]+ reply_recv=[0-9]+ fallback=[0-9]+' "$LOGDIR/fastpath-probe.log" 2>/dev/null | tail -n 1)"
    [ -n "$FP_LINE" ] || die "probe fastpath không in dòng '# ipc fastpath: …' (xem $LOGDIR/fastpath-probe.log)"
    FP_CALL="$(field "$FP_LINE" call)"
    FP_REPLY_RECV="$(field "$FP_LINE" reply_recv)"
    FP_FALLBACK="$(field "$FP_LINE" fallback)"
    [ -n "$FP_CALL" ] && [ -n "$FP_REPLY_RECV" ] && [ -n "$FP_FALLBACK" ] ||
        die "probe fastpath thiếu trường call/reply_recv/fallback: '$FP_LINE'"
}

# Đĩa FS 4 MiB mới + seed `bench_fs.elf`, rồi **đọc lại từng byte** trên host trước khi boot.
seed_disk() {
    local disk="$1"
    rm -f "$disk"
    dd if=/dev/zero of="$disk" bs=1024 count=4096 >/dev/null 2>&1 || return 1
    "$FSUTIL" mkfs "$disk" >/dev/null || return 1
    "$FSUTIL" put-file "$disk" /bench_fs.elf "$ELF" || return 1
    "$FSUTIL" get "$disk" /bench_fs.elf >"$LOGDIR/seed.get" || return 1
    cmp -s "$LOGDIR/seed.get" "$ELF"
}

# ---------------------------------------------------------------- 2) một lần boot + đo

# `boot_run <i>`: set `RUN_LOG`; luôn kill đúng PID của mình. 1 = seed/khởi động lỗi.
boot_run() {
    local index="$1"
    RUN_LOG="$LOGDIR/run$index.log"
    local disk="$LOGDIR/run$index.disk.img"
    local fifo="$LOGDIR/fifo.run$index"
    seed_disk "$disk" || {
        echo "# bench-fs: seed đĩa run$index FAIL" >&2
        return 1
    }
    rm -f "$fifo"
    mkfifo "$fifo" || die "không tạo được FIFO $fifo"
    : >"$RUN_LOG"
    wait_qemu_slot
    ( exec "$QEMU" -icount "$ICOUNT" -machine virt,aia=none,aclint=on -bios "$SBI" \
        -kernel "$IMAGE" -nographic -cpu rv64 -m 128M -smp 1 -no-reboot \
        -drive "file=$disk,if=none,id=d0,format=raw" -device virtio-blk-pci,drive=d0 \
        -netdev user,id=n0 -device virtio-net-pci,netdev=n0 <"$fifo" >"$RUN_LOG" 2>&1 ) &
    CURRENT_PID=$!
    local pid="$CURRENT_PID"
    exec 9<>"$fifo"
    local waited=0
    while [ "$waited" -lt "$READY_DS" ] && ! has "$RUN_LOG" '^shell>$'; do
        kill -0 "$pid" 2>/dev/null || break
        sleep 0.1
        waited=$((waited + 1))
    done
    if has "$RUN_LOG" '^shell>$'; then
        printf 'run /bench_fs.elf\n' >&9
        waited=0
        while [ "$waited" -lt "$TIMEOUT_DS" ] && ! has "$RUN_LOG" '^# fs bench: done$'; do
            kill -0 "$pid" 2>/dev/null || break
            sleep 0.1
            waited=$((waited + 1))
        done
    fi
    # Ứng dụng `exit(0)` ⇒ kernel halt (`# product halt:`); chờ tối đa 10 s rồi kill PID của mình.
    waited=0
    while [ "$waited" -lt 100 ] && ! has "$RUN_LOG" '^# product halt:'; do
        kill -0 "$pid" 2>/dev/null || break
        sleep 0.1
        waited=$((waited + 1))
    done
    exec 9>&-
    kill "$pid" 2>/dev/null || true
    wait "$pid" 2>/dev/null || true
    CURRENT_PID=""
    rm -f "$fifo"
    return 0
}

# Trích số từ một dòng evidence: `field "<dòng>" <khoá>` → giá trị ngay sau `key=` (rỗng nếu thiếu).
field() {
    printf '%s\n' "$1" | awk -v key="$2" '{
        for (i = 1; i <= NF; i++) {
            n = split($i, pair, "=")
            if (n == 2 && pair[1] == key) { print pair[2]; exit }
        }
    }'
}

# Lấy dòng + số của một lần chạy vào biến toàn cục; 1 = thiếu dòng bắt buộc.
parse_run() {
    local log="$1"
    W_LINE="$(LC_ALL=C grep -a -E '^# fs bench: write bytes=65536 chunks=128 ' "$log" 2>/dev/null | head -n 1)"
    R_LINE="$(LC_ALL=C grep -a -E '^# fs bench: read bytes=65536 chunks=128 ' "$log" 2>/dev/null | head -n 1)"
    V_LINE="$(LC_ALL=C grep -a -E '^# fs bench: verify bytes=65536 ' "$log" 2>/dev/null | head -n 1)"
    A_LINE="$(LC_ALL=C grep -a -E '^# fs bench: bytes=65536 chunks=128 ' "$log" 2>/dev/null | head -n 1)"
    W_CHUNKS=""
    R_CHUNKS=""
    W_TURNS=""
    R_TURNS=""
    W_MS=""
    R_MS=""
    A_MS=""
    W_THR=""
    R_THR=""
    A_THR=""
    if [ -z "$W_LINE" ] || [ -z "$R_LINE" ] || [ -z "$V_LINE" ] || [ -z "$A_LINE" ]; then
        return 1
    fi
    W_CHUNKS="$(field "$W_LINE" chunks)"
    W_TURNS="$(field "$W_LINE" turns)"
    W_MS="$(field "$W_LINE" ms)"
    W_THR="$(field "$W_LINE" thr_kb_s)"
    R_CHUNKS="$(field "$R_LINE" chunks)"
    R_TURNS="$(field "$R_LINE" turns)"
    R_MS="$(field "$R_LINE" ms)"
    R_THR="$(field "$R_LINE" thr_kb_s)"
    A_MS="$(field "$A_LINE" ms)"
    A_THR="$(field "$A_LINE" thr_kb_s)"
    return 0
}

# Kiểm **độc lập trên host**: đọc lại `/bench-fs.dat` từ ảnh đĩa sau khi QEMU tắt và so mẫu.
# 0 = có kết quả (dòng `ok|bad len=… sha=…`), 1 = không đọc được tệp, 2 = thiếu python3.
host_verify() {
    local disk="$1" index="$2" out="$LOGDIR/host-run$2.bin"
    "$FSUTIL" get "$disk" /bench-fs.dat >"$out" 2>/dev/null || return 1
    command -v python3 >/dev/null 2>&1 || return 2
    python3 - "$out" <<'PYHOST'
import hashlib
import sys

path = sys.argv[1]
data = open(path, "rb").read()
want = bytes(((i // 512) * 7 + (i % 512) * 13 + 3) & 0xFF for i in range(65536))
print("%s len=%d sha=%s" % ("ok" if data == want else "bad", len(data),
                            hashlib.sha256(data).hexdigest()[:16]))
PYHOST
}

# ---------------------------------------------------------------- 3) bảng min/median/max

stat_min() { printf '%s\n' "$@" | sort -n | head -n 1; }
stat_max() { printf '%s\n' "$@" | sort -n | tail -n 1; }
# Trung vị **dưới** của n phần tử: 1 → 1, 2 → 1, 3 → 2 (cùng quy ước cho `n=3` của nghiệm thu).
stat_median() {
    local n="$#" k
    [ "$n" -gt 0 ] || return 0
    k=$(((n + 1) / 2))
    printf '%s\n' "$@" | sort -n | sed -n "${k}p"
}
# Độ tản (%×100, 0 khi trung vị 0): (max − min) / median.
spread_x100() {
    local min="$1" median="$2" max="$3"
    if [ "$median" -gt 0 ]; then
        echo $(((max - min) * 10000 / median))
    else
        echo 0
    fi
}
table_row() { # <tên> <giá trị…>
    local name="$1"
    shift
    if [ "$#" -eq 0 ]; then
        echo "# bench-fs: table metric=$name n=0"
        return
    fi
    local min median max
    min="$(stat_min "$@")"
    median="$(stat_median "$@")"
    max="$(stat_max "$@")"
    echo "# bench-fs: table metric=$name n=$# min=$min median=$median max=$max spread_x100=$(spread_x100 "$min" "$median" "$max")"
}

# ---------------------------------------------------------------- 4) chạy

main() {
    find_qemu
    build_image
    build_elf
    build_fsutil
    probe_fastpath
    ELF_BYTES="$(wc -c <"$ELF" | tr -d ' ')"
    [ "$ELF_BYTES" -le $((64 * 1024)) ] ||
        die "ELF $ELF_BYTES B vượt trần run (65536 B, KT-441) — strip hỏng?"

    echo "# bench-fs: image=$IMAGE ($(sha256_of "$IMAGE" | cut -c1-16))"
    echo "# bench-fs: elf=$ELF bytes=$ELF_BYTES sha256=$(sha256_of "$ELF" | cut -c1-16)"
    echo "# bench-fs: qemu=$("$QEMU" --version | head -n 1) icount=$ICOUNT runs=$RUNS"
    echo "# bench-fs: logdir=$LOGDIR"
    # **`KT-470`** — 3 dòng telemetry fastpath (`ipc_fastpath_stats()` của lõi).
    echo "# bench-fs: fastpath_call=${FP_CALL:-?}"
    echo "# bench-fs: fastpath_reply_recv=${FP_REPLY_RECV:-?}"
    echo "# bench-fs: fastpath_fallback=${FP_FALLBACK:-?}"
    [ -z "$FP_LINE" ] || echo "# bench-fs: $FP_LINE"
    echo "1..$CHECK_TOTAL"
    if [ -n "$FP_LINE" ]; then
        good "fastpath: có dòng bằng chứng từ ipc_fastpath_stats() (call=${FP_CALL:-?} reply_recv=${FP_REPLY_RECV:-?} fallback=${FP_FALLBACK:-?})"
    else
        bad "fastpath: thiếu dòng bằng chứng từ ipc_fastpath_stats() (xem $LOGDIR/fastpath-probe.log)"
    fi
    case "${FP_CALL:-0}" in
    '' | *[!0-9]*) bad "fastpath: fastpath_call='${FP_CALL:-}' không phải số" ;;
    *) if [ "$FP_CALL" -gt 0 ]; then
        good "fastpath: fastpath_call=$FP_CALL > 0 (Call đi đường nhanh thật)"
    else
        bad "fastpath: fastpath_call=$FP_CALL (cần > 0 — fastpath không được dùng)"
    fi ;;
    esac

    local -a chunks_w=()
    local -a chunks_r=()
    local -a turns_w=()
    local -a turns_r=()
    local -a ms_w=()
    local -a ms_r=()
    local -a ms_total=()
    local -a thr_w=()
    local -a thr_r=()
    local -a thr_total=()
    local ok_runs=0
    local invariant_runs=0
    local i anchors host_line host_rc host_verdict host_len

    for i in $(seq 1 "$RUNS"); do
        RUN_LOG=""
        if ! boot_run "$i"; then
            echo "# bench-fs: run$i không chạy được (xem $LOGDIR/run$i.log)" >&2
        fi
        # ---- 10 phép kiểm mỗi lần chạy (luôn phát đủ để TAP khớp) ----
        check "run$i: boot lên prompt shell> (U-mode)" "$RUN_LOG" '^shell>$'
        check "run$i: nạp /bench_fs.elf TỪ ĐĨA FS (bytes=$ELF_BYTES, exec nguyên tử)" "$RUN_LOG" \
            "^# product exec: path=/bench_fs\\.elf src=fs bytes=${ELF_BYTES} .*check=1$"
        check "run$i: ghi 64 KiB = 128 message write 512 B (ok=1)" "$RUN_LOG" \
            '^# fs bench: write bytes=65536 chunks=128 turns=[0-9]+ turns_x100=[0-9]+ ns=[0-9]+ ms=[0-9]+ thr_kb_s=[0-9]+ ok=1$'
        check "run$i: đọc lại 64 KiB = 128 message read 512 B (ok=1)" "$RUN_LOG" \
            '^# fs bench: read bytes=65536 chunks=128 turns=[0-9]+ turns_x100=[0-9]+ ns=[0-9]+ ms=[0-9]+ thr_kb_s=[0-9]+ ok=1$'
        check "run$i: byte đọc về khớp + stat=65536 (ok=1)" "$RUN_LOG" \
            '^# fs bench: verify bytes=65536 match=1 stat=65536 chunks_write=128 chunks_read=128 ok=1$'
        # **`KT-447`** (`D2-314`) — bằng chứng `Call` chặn **thật**: `turns=0` ⇔ client **không**
        # phải poll `ep::REPLY` (kernel giữ client, server `Send` trên reply cap ô 33).
        check "run$i: fs.vidl chạy mode=blocking, 0 vòng poll (turns=0)" "$RUN_LOG" \
            '^# fs: ipc stats mode=blocking calls=[0-9]+ turns=0 ok=1$'
        anchors="$(count_match "$RUN_LOG" '^# fs bench: bytes=65536 chunks=128 ms=[0-9]+ thr_kb_s=[0-9]+ ok=1$')"
        if [ "$anchors" = "1" ]; then
            good "run$i: dòng neo 'bytes=65536 chunks=128 … ok=1' xuất hiện đúng 1 lần"
        else
            bad "run$i: dòng neo 'bytes=65536 chunks=128 … ok=1' xuất hiện ${anchors:-0} lần (cần 1)"
        fi
        check_absent "run$i: không có 'not ok' trên log" "$RUN_LOG" '^not ok'
        check_absent "run$i: không PANIC, không fault U-mode" "$RUN_LOG" '^PANIC|^# product fault'
        host_line="$(host_verify "$LOGDIR/run$i.disk.img" "$i")"
        host_rc=$?
        case "$host_rc" in
        0)
            host_verdict="${host_line%% *}"
            host_len="$(printf '%s\n' "$host_line" | sed -n 's/.* len=\([0-9]*\).*/\1/p')"
            if [ "$host_verdict" = "ok" ] && [ "$host_len" = "65536" ]; then
                good "run$i: host đọc lại /bench-fs.dat = 65536 B khớp **từng byte** (sha=${host_line#* sha=})"
            else
                bad "run$i: host đọc lại /bench-fs.dat KHÔNG khớp ($host_line)"
            fi
            ;;
        1) bad "run$i: host không đọc lại được /bench-fs.dat từ ảnh đĩa" ;;
        *) skip "run$i: host kiểm mẫu (thiếu python3)" ;;
        esac

        # ---- gom số (chỉ khi dòng neo + write/read/verify đều có) ----
        if parse_run "$RUN_LOG"; then
            chunks_w+=("$W_CHUNKS")
            chunks_r+=("$R_CHUNKS")
            turns_w+=("$W_TURNS")
            turns_r+=("$R_TURNS")
            ms_w+=("$W_MS")
            ms_r+=("$R_MS")
            ms_total+=("$A_MS")
            thr_w+=("$W_THR")
            thr_r+=("$R_THR")
            thr_total+=("$A_THR")
            [ "$W_CHUNKS" = "128" ] && [ "$R_CHUNKS" = "128" ] && invariant_runs=$((invariant_runs + 1))
            has "$RUN_LOG" '^# fs bench: bytes=65536 chunks=128 ms=[0-9]+ thr_kb_s=[0-9]+ ok=1$' &&
                ok_runs=$((ok_runs + 1))
        fi
    done

    # ---- 2 phép kiểm tổng ----
    if [ "$ok_runs" -eq "$RUNS" ] && [ "$invariant_runs" -eq "$RUNS" ]; then
        good "tổng: $ok_runs/$RUNS lần ok=1 + chunks 128/128 (dòng neo đầy đủ)"
    else
        bad "tổng: ok=$ok_runs/$RUNS chunks_đúng=$invariant_runs/$RUNS (cần $RUNS/$RUNS)"
    fi
    local distinct="?"
    if [ "${#chunks_w[@]}" -eq "$RUNS" ] && [ "${#chunks_r[@]}" -eq "$RUNS" ]; then
        distinct="$(printf '%s/%s\n' "${chunks_w[@]}" "${chunks_r[@]}" | sort -u | tr '\n' ',' | sed 's/,$//')"
    fi
    if [ "$distinct" = "128/128" ]; then
        good "tổng: bất biến chunks=128/128 qua cả $RUNS lần (đo từ IpcStats, không suy từ hằng)"
    else
        bad "tổng: chunks không bất biến qua các lần (${distinct}; cần 128/128)"
    fi

    # ---- bảng min/median/max (số chính = chunks/turns; thời gian kèm độ tản) ----
    echo "# bench-fs: ---- bảng $RUNS lần (min/median/max) ----"
    if [ "${#chunks_w[@]}" -gt 0 ]; then
        table_row "chunks_write" "${chunks_w[@]}"
        table_row "chunks_read" "${chunks_r[@]}"
        table_row "turns_write" "${turns_w[@]}"
        table_row "turns_read" "${turns_r[@]}"
        table_row "write_ms" "${ms_w[@]}"
        table_row "read_ms" "${ms_r[@]}"
        table_row "total_ms" "${ms_total[@]}"
        table_row "write_thr_kb_s" "${thr_w[@]}"
        table_row "read_thr_kb_s" "${thr_r[@]}"
        table_row "total_thr_kb_s" "${thr_total[@]}"
    else
        echo "# bench-fs: table metric=<không có số đo> n=0 (xem log đỏ)"
    fi

    # ---- dòng neo nguyên văn (dán JOURNAL) ----
    echo "# bench-fs: ---- dòng neo 3 lần ----"
    for i in $(seq 1 "$RUNS"); do
        anchors="$(LC_ALL=C grep -a -E '^# fs bench: bytes=65536 chunks=128 ' "$LOGDIR/run$i.log" 2>/dev/null | head -n 1)"
        echo "# bench-fs: run$i ${anchors:-<thiếu>}"
    done

    # ---- độ tản thời gian: chỉ báo, KHÔNG nới ngưỡng ----
    local unstable=0
    if [ "${#ms_total[@]}" -ge 2 ]; then
        local sp_w sp_r sp_t
        sp_w="$(spread_x100 "$(stat_min "${ms_w[@]}")" "$(stat_median "${ms_w[@]}")" "$(stat_max "${ms_w[@]}")")"
        sp_r="$(spread_x100 "$(stat_min "${ms_r[@]}")" "$(stat_median "${ms_r[@]}")" "$(stat_max "${ms_r[@]}")")"
        sp_t="$(spread_x100 "$(stat_min "${ms_total[@]}")" "$(stat_median "${ms_total[@]}")" "$(stat_max "${ms_total[@]}")")"
        echo "# bench-fs: spread_ms write=$sp_w read=$sp_r total=$sp_t (đơn vị %×100; thời gian KHÔNG phải số chính)"
        [ "$sp_t" -gt 200 ] && unstable=1
    fi
    local turns_w_median="?" turns_r_median="?"
    if [ "${#turns_w[@]}" -gt 0 ]; then
        turns_w_median="$(stat_median "${turns_w[@]}")"
        turns_r_median="$(stat_median "${turns_r[@]}")"
    fi
    echo "# bench-fs: primary chunks_write=$distinct chunks_read=$distinct turns_write_median=$turns_w_median turns_read_median=$turns_r_median"
    echo "# bench-fs: time_unstable=$unstable (1 = độ tản total > 2 % ⇒ chỉ dùng chunks/turns làm số chính)"
    # **`KT-447`** — A/B **in số đo thật** (không so ngưỡng): mốc nền `KT-445` là chế độ `bounded`
    # (`turns` ≈ 132/chiều vì client phải `NBRecv` + `Yield`); nay là `blocking` (`Call` chặn) ⇒
    # kỳ vọng `turns = 0`. Runner **không** đỏ nếu `turns` khác 0 — số đo nào in số đó (trung thực),
    # phép kiểm `ok=1` ở trên mới là cửa.
    echo "# bench-fs: ab baseline_kt445_mode=bounded baseline_kt445_turns=132 mode=blocking turns_write_median=$turns_w_median turns_read_median=$turns_r_median"

    if [ "$CHECKS" -ne "$CHECK_TOTAL" ]; then
        echo "# bench-fs: LỖI runner: phát $CHECKS phép kiểm, kế hoạch $CHECK_TOTAL" >&2
        return 2
    fi
    if [ "$FAILS" -ne 0 ]; then
        echo "# bench-fs: ĐỎ — $FAILS/$CHECKS phép kiểm đỏ (log $LOGDIR)" >&2
        return 1
    fi
    echo "# bench-fs: XANH — $CHECKS/$CHECKS, $RUNS lần chạy icount=$ICOUNT, chunks=128/128, byte khớp (guest+host)"
    return 0
}

main
