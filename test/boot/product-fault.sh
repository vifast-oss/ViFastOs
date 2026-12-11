#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **`KT-472`** (`D2-321` Tường #3) — runner QEMU cho ảnh sản phẩm **`product-pager`**:
# **cách ly lỗi U-mode thật + demand paging thật**, 0 `PANIC` kernel.
#
# # Vì sao có runner riêng
#
# Ảnh `product-pager` (`--features product-pager`) nạp **ba** tác vụ U-mode trong **một** boot:
#
#   1. `pager_demand.elf` — chạm VA **chưa map** (`0x6000_0000`) ⇒ trap `scause=0xd` thật; kernel
#      `on_u_exception` → `Machine::inject_fault` → `fault_ep`; pager `Frame.Map` + `Reply` ⇒
#      instruction lỗi **chạy lại**, đọc đúng mẫu `0x344b473537324444`, rồi `Exit(0)`.
#      Bằng chứng: `# pager: demand_fault_resumed=1 … maps=1 exit=0` + dòng map có `same=1`.
#   2. `pager_kill.elf` — đọc `NULL` ⇒ **chỉ** tác vụ đó bị kết liễu (`state=Inactive`), kernel
#      sống: `# pager: fault_killed=1 … state=Inactive killed=1`.
#   3. `pager_live.elf` — chạy **sau** ca kill, `Yield` 3 lượt rồi `Exit(0)`: chứng minh OS (và
#      scheduler) sống nguyên: `# pager: live exit=0`.
#
# Runner **không** chấp nhận bất kỳ dòng `PANIC` nào: trước `KT-472` đúng lượt chạm VA của tác vụ
# 1 kết thúc bằng `PANIC: u-mode fault scause=0xd …` + halt (red-before đo bằng log
# `agent/JOURNAL/kt472-*`); ảnh này **phải** không còn dòng đó.
#
# # Ca âm (mặc định chạy, không cờ)
#
#   `--negative panic`: chèn **một** dòng `PANIC:` giả vào bản sao log dương ⇒ checker **phải**
#   ĐỎ đúng lý do "có PANIC" (chứng minh phép kiểm 0-PANIC **có răng**, không phải grep suông).
#
# **`KT-713`** (N3/T31) — runner chấm thêm **một** dòng sổ "pager giao đúng một lần":
#   ^# pager: once faults=3 delivered=3 processed=3 duplicates=0 clients=3 ok=1$
# Ca âm `--negative once` (0 QEMU): sửa `duplicates=0`→`1` hoặc `delivered=3`→`4` trên bản sao
# log dương ⇒ checker **phải** ĐỎ đúng phép kiểm `once:`.
#
# Dùng:
#   bash test/boot/product-fault.sh [--image <ELF>] [--no-build]
#                                    [--negative panic|multi|once] [--print-logdir] [--help]
#
# Exit: 0 = mọi phép kiểm xanh; 1 = có phép kiểm đỏ; 2 = lỗi môi trường/cấu hình.
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=../../bin/lib/os-root.sh
. "$HERE/../../bin/lib/os-root.sh"
os_root_init "$HERE"
V2_ROOT="$OS_SRC"
REPO_ROOT="$OS_ROOT"
# shellcheck source=/dev/null
. "$HERE/lib/env.sh"
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin:$PATH"

TARGET="riscv64gc-unknown-none-elf"
IMG_DIR="${CARGO_TARGET_DIR:-$V2_ROOT/kernel/target}/$TARGET/release"
IMAGE="$IMG_DIR/vifast-kbin-riscv64"
BUILD=1
NEG=""
# `KT-713`: chấm lại **một log đã lưu** (0 QEMU) — dùng cho bằng chứng xanh/đỏ đã đo.
CHECK_ONLY=""
LOGDIR="${KT472_LOGDIR:-$(v2_env_logdir kt472-product-fault KT472_LOGDIR)}"
QEMU=""
SBI=""
# 40 s là dư cho boot ~3 s + ba tác vụ; boot treo phải **chết** chứ không treo im lặng.
WAIT_DS=400
CHECKS=0
FAILS=0

die() {
    echo "product-fault.sh: $*" >&2
    exit 2
}
bad() {
    FAILS=$((FAILS + 1))
    echo "not ok $((CHECKS + 1)) - $*"
}
good() {
    CHECKS=$((CHECKS + 1))
    echo "ok $CHECKS - $*"
}

usage() {
    cat <<'EOF'
Dùng: bash test/boot/product-fault.sh [--image <ELF>] [--no-build]
                                       [--negative panic|multi|once] [--print-logdir] [--help]

  --image <ELF>     chấm một ảnh đã build (mặc định target/release/vifast-kbin-riscv64)
  --no-build        không build lại (đòi ảnh có sẵn)
  --negative panic  ca âm 0 QEMU: chèn dòng `PANIC:` vào log dương ⇒ checker phải ĐỎ
  --negative multi  ca âm 0 QEMU: sửa `backend_reads=1`→`2` hoặc `same_pa=1`→`0`
                    trong log dương ⇒ checker phải ĐỎ đúng phép kiểm `multi:`
  --negative once   ca âm 0 QEMU: sửa `duplicates=0`→`1` hoặc `delivered=3`→`4`
                    trong log dương ⇒ checker phải ĐỎ đúng phép kiểm `once:`
  --check-only <log> chấm lại log đã lưu (0 QEMU), in danh sách phép kiểm rồi thoát
  --print-logdir    in thư mục log rồi thoát
EOF
}

while [ $# -gt 0 ]; do
    case "$1" in
        --image)
            IMAGE="${2:-}"
            BUILD=0
            shift 2
            ;;
        --no-build)
            BUILD=0
            shift
            ;;
        --negative)
            NEG="${2:-}"
            shift 2
            ;;
        --check-only)
            CHECK_ONLY="${2:-}"
            [ -n "$CHECK_ONLY" ] || die "--check-only cần đường dẫn log"
            BUILD=0
            shift 2
            ;;
        --print-logdir)
            echo "$LOGDIR"
            exit 0
            ;;
        -h | --help)
            usage
            exit 0
            ;;
        *)
            die "tham số lạ: $1"
            ;;
    esac
done
case "$NEG" in '' | panic | multi | once) ;; *) die "--negative phải là panic, multi hoặc once" ;; esac

mkdir -p "$LOGDIR" || die "không tạo được $LOGDIR"

find_tools() {
    QEMU="$(command -v qemu-system-riscv64 || true)"
    [ -n "$QEMU" ] || die "không có qemu-system-riscv64"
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

# Build ảnh `--features product-pager` (kernel + 3 ELF U-mode nhúng qua `build.rs`).
build_image() {
    if [ "$BUILD" = 0 ]; then
        [ -f "$IMAGE" ] || die "--no-build nhưng không thấy ảnh $IMAGE"
        return 0
    fi
    (
        cd "$V2_ROOT/kernel" &&
            cargo build -p vifast-kbin-riscv64 --target "$TARGET" --release \
                --features product-pager
    ) >"$LOGDIR/image-build.log" 2>&1 || die "build ảnh product-pager FAIL (xem $LOGDIR/image-build.log)"
    [ -f "$IMAGE" ] || die "build xong nhưng không thấy ảnh $IMAGE"
}

has() { LC_ALL=C grep -aqE "$1" "$2" 2>/dev/null; }
count() { LC_ALL=C grep -acE "$1" "$2" 2>/dev/null || true; }

# Một lượt boot: giữ **đúng** PID của QEMU này, chờ dấu kết thúc, rồi giết đúng PID đó.
boot_once() {
    local name="$1" log="$LOGDIR/$1.log"
    : >"$log"
    "$QEMU" -machine virt,aia=none,aclint=on -bios "$SBI" -kernel "$IMAGE" -nographic \
        -cpu rv64 -m 128M -smp 1 -no-reboot < /dev/null >"$log" 2>&1 &
    local pid=$! waited=0
    while [ "$waited" -lt "$WAIT_DS" ]; do
        kill -0 "$pid" 2>/dev/null || break
        has '^# pager halt: ok=1$|^PANIC|^# pager fail:' "$log" && break
        sleep 0.1
        waited=$((waited + 1))
    done
    kill "$pid" 2>/dev/null || true
    wait "$pid" 2>/dev/null || true
    echo "$log"
}

# ---- bộ chấm log: **một** nguồn cho ca dương và ca âm ----
check_positive() {
    local log="$1"
    if has '^# build: algo=[a-z0-9-]+ inputs=[0-9a-f]{16} dirty=[01]$' "$log"; then
        good "boot: dòng danh tính bản dựng (# build:)"
    else
        bad "boot: thiếu '# build: algo=… inputs=… dirty=…'"
    fi
    if has '^ok 1 - k3 boot$' "$log"; then good "boot: 'ok 1 - k3 boot'"; else bad "boot: thiếu 'ok 1 - k3 boot'"; fi
    if has '^# k3 shell: handoff product-pager=1$' "$log"; then
        good "handoff: runtime product-pager"
    else
        bad "handoff: thiếu '# k3 shell: handoff product-pager=1'"
    fi
    if has '^# pager: armed=1 route=core set_pager_faults=1$' "$log"; then
        good "chính sách: fault U-mode đi core (armed)"
    else
        bad "chính sách: thiếu '# pager: armed=1 route=core'"
    fi
    # (a) demand page fault — `Frame.Map` + `Reply` rồi chạy lại **đúng** instruction.
    if has '^# pager: demand map name=demand va=0x60000000 pa=0x[0-9a-f]+ flags=rw_user sepc_fault=0x[0-9a-f]+ sepc_resume=0x[0-9a-f]+ same=1 reply=ok$' "$log"; then
        good "demand: Frame.Map + Reply, sepc giữ nguyên (same=1)"
    else
        bad "demand: thiếu dòng map same=1 reply=ok"
    fi
    if has '^# pager: demand_fault_resumed=1 va=0x60000000 access=Read reason=NotMapped maps=1 exit=0$' "$log"; then
        good "demand_fault_resumed=1 (maps=1, exit=0)"
    else
        bad "demand: thiếu '# pager: demand_fault_resumed=1 … maps=1 exit=0'"
    fi
    # **`KT-711b`** — C6: client B demand-fault **cùng VA/Frame PA**, lượt **hit** không đọc backend.
    if has '^# pager: share map name=share va=0x60000000 pa=0x[0-9a-f]+ flags=rw_user hit=1 backend_reads=1 sepc_fault=0x[0-9a-f]+ sepc_resume=0x[0-9a-f]+ same=1 reply=ok$' "$log"; then
        good "share: client B hit page cache (backend_reads=1)"
    else
        bad "share: thiếu dòng map hit=1 backend_reads=1"
    fi
    if has '^# pager app: share hit ok words=512 shared=1$' "$log"; then
        good "share: client B đọc đúng 512 word + marker của A"
    else
        bad "share: thiếu '# pager app: share hit ok words=512 shared=1'"
    fi
    if has '^# pager: share exit=0 hit=1 pa=0x[0-9a-f]+ fault_after=1$' "$log"; then
        good "share: client B Exit(0) sau lượt hit"
    else
        bad "share: thiếu '# pager: share exit=0 hit=1'"
    fi
    # **Dòng chứng minh C6**: hai client, **một** Frame PA, **một** lần đọc backend, **một** hit.
    if has '^# pager: multi clients=2 same_pa=1 pa=0x[0-9a-f]+ backend_reads=1 hits=1 frames=1 maps=2 read_ok=1 shared_write=1 ok=1$' "$log"; then
        good "multi: clients=2 same_pa=1 backend_reads=1 hits=1 ok=1"
    else
        bad "multi: thiếu dòng 'multi … same_pa=1 backend_reads=1 hits=1 ok=1'"
    fi
    # **`KT-713`** (N3/T31) — sổ "pager giao đúng một lần" ở **đầu nhận**: mỗi
    # `pager.fault(client, va)` (fault `Vm`) delivery=1, processing=1, không trùng.
    if has '^# pager: once faults=3 delivered=3 processed=3 duplicates=0 clients=3 ok=1$' "$log"; then
        good "once: pager giao đúng một lần (delivered=3 processed=3 duplicates=0 clients=3)"
    else
        bad "once: thiếu dòng '# pager: once … duplicates=0 … ok=1'"
    fi
    # (b) crash isolation — đúng một tác vụ bị kết liễu, không PANIC.
    if has '^# pager: kill name=kill pid=[0-9]+ va=0x0 state=Inactive kernel_alive=1$' "$log"; then
        good "kill: tác vụ NULL read bị kết liễu (state=Inactive)"
    else
        bad "kill: thiếu dòng kill … state=Inactive kernel_alive=1"
    fi
    if has '^# pager: fault_killed=1 va=0x0 pid=[0-9]+ state=Inactive killed=1$' "$log"; then
        good "fault_killed=1 (killed=1)"
    else
        bad "kill: thiếu '# pager: fault_killed=1 … killed=1'"
    fi
    # OS sống nguyên: tác vụ khác chạy tiếp **sau** ca kill.
    if has '^# pager: live exit=0 ' "$log"; then good "OS sống: tác vụ live Exit(0) sau ca kill"; else bad "OS sống: thiếu '# pager: live exit=0'"; fi
    if has '^# pager: summary faults=3 demand_mapped=2 backend_reads=1 hits=1 killed=1 live_exit=0 ' "$log"; then
        good "summary: faults=3 demand_mapped=2 backend_reads=1 hits=1 killed=1 live_exit=0"
    else
        bad "summary: thiếu dòng tổng kết đúng số"
    fi
    if has '^# pager: ok=1$' "$log"; then good "kết: '# pager: ok=1'"; else bad "kết: thiếu '# pager: ok=1'"; fi
    if has '^# pager halt: ok=1$' "$log"; then good "halt: ảnh kết thúc sạch"; else bad "halt: thiếu '# pager halt: ok=1'"; fi
    local n_panic n_fail
    n_panic="$(count '^PANIC|PANIC:' "$log")"
    if [ "${n_panic:-0}" -eq 0 ]; then
        good "0 PANIC (không dòng PANIC nào trong log)"
    else
        bad "có ${n_panic} dòng PANIC (kernel phải KHÔNG chết theo app)"
    fi
    n_fail="$(count '^# pager fail:' "$log")"
    if [ "${n_fail:-0}" -eq 0 ]; then good "0 pager fail nội bộ"; else bad "có ${n_fail} dòng '# pager fail:'"; fi
}

# Ca âm **0 QEMU**: chèn một dòng `PANIC:` vào bản sao log dương ⇒ checker phải ĐỎ đúng lý do.
negative_panic_selftest() {
    local src="$LOGDIR/positive.log" tmp="$LOGDIR/panic-injected.log"
    [ -f "$src" ] || die "--negative panic cần chạy ca dương trước (thiếu $src)"
    { cat "$src"; printf '%s\n' 'PANIC: u-mode fault scause=0xd stval=0x60000000 sepc=0x400000d4'; } >"$tmp"
    local out
    out="$(CHECKS=0 FAILS=0; check_positive "$tmp")"
    if printf '%s' "$out" | grep -qE 'có [0-9]+ dòng PANIC'; then
        good "âm PANIC: chèn dòng PANIC ⇒ checker ĐỎ đúng lý do (có răng)"
        return 0
    fi
    printf '%s\n' "$out" >&2
    bad "âm PANIC: chèn PANIC mà checker KHÔNG đỏ đúng lý do"
    return 1
}

# Ca âm **0 QEMU** cho C6: backend đọc hai lần HOẶC hai client khác PA ⇒ checker phải ĐỎ.
negative_multi_selftest() {
    local src="$1"
    [ -f "$src" ] || die "ca âm multi cần log dương (thiếu $src)"
    # Chỉ đột biến khi log gốc **đã xanh** dòng multi: nếu không, "đỏ vì thiếu dòng" là giả.
    if ! has '^# pager: multi clients=2 same_pa=1 pa=0x[0-9a-f]+ backend_reads=1 hits=1 frames=1 maps=2 read_ok=1 shared_write=1 ok=1$' "$src"; then
        die "ca âm multi: log dương chưa có dòng multi … ok=1 (chạy lượt dương trước)"
    fi
    local out
    sed 's/backend_reads=1/backend_reads=2/' "$src" >"$LOGDIR/neg-backend-reads.log"
    out="$(FAILS=0; CHECKS=0; check_positive "$LOGDIR/neg-backend-reads.log")"
    if printf '%s\n' "$out" | grep -qE '^not ok [0-9]+ - multi:'; then
        good "âm backend_reads: 2 lần đọc ⇒ checker ĐỎ đúng phép kiểm multi"
    else
        printf '%s\n' "$out" >&2
        bad "âm backend_reads: sửa 1→2 mà checker KHÔNG đỏ phép kiểm multi"
    fi
    sed 's/same_pa=1/same_pa=0/' "$src" >"$LOGDIR/neg-same-pa.log"
    out="$(FAILS=0; CHECKS=0; check_positive "$LOGDIR/neg-same-pa.log")"
    if printf '%s\n' "$out" | grep -qE '^not ok [0-9]+ - multi:'; then
        good "âm same_pa: hai PA khác ⇒ checker ĐỎ đúng phép kiểm multi"
    else
        printf '%s\n' "$out" >&2
        bad "âm same_pa: sửa 1→0 mà checker KHÔNG đỏ phép kiểm multi"
    fi
}

# Ca âm **0 QEMU** cho `KT-713` (N3/T31): `duplicates=1` HOẶC `delivered=F+1` ⇒ checker phải ĐỎ.
negative_once_selftest() {
    local src="$1"
    [ -f "$src" ] || die "ca âm once cần log dương (thiếu $src)"
    # Chỉ đột biến khi log gốc **đã xanh** dòng once: nếu không, "đỏ vì thiếu dòng" là giả.
    if ! has '^# pager: once faults=3 delivered=3 processed=3 duplicates=0 clients=3 ok=1$' "$src"; then
        die "ca âm once: log dương chưa có dòng once … ok=1 (chạy lượt dương trước)"
    fi
    local out
    sed 's/duplicates=0/duplicates=1/' "$src" >"$LOGDIR/neg-once-duplicates.log"
    out="$(FAILS=0; CHECKS=0; check_positive "$LOGDIR/neg-once-duplicates.log")"
    if printf '%s\n' "$out" | grep -qE '^not ok [0-9]+ - once:'; then
        good "âm once duplicates: duplicates=1 ⇒ checker ĐỎ đúng phép kiểm once"
    else
        printf '%s\n' "$out" >&2
        bad "âm once duplicates: sửa 0→1 mà checker KHÔNG đỏ phép kiểm once"
    fi
    sed 's/delivered=3/delivered=4/' "$src" >"$LOGDIR/neg-once-delivered.log"
    out="$(FAILS=0; CHECKS=0; check_positive "$LOGDIR/neg-once-delivered.log")"
    if printf '%s\n' "$out" | grep -qE '^not ok [0-9]+ - once:'; then
        good "âm once delivered: delivered=F+1 ⇒ checker ĐỎ đúng phép kiểm once"
    else
        printf '%s\n' "$out" >&2
        bad "âm once delivered: sửa F→F+1 mà checker KHÔNG đỏ phép kiểm once"
    fi
}

main() {
    if [ -n "$CHECK_ONLY" ]; then
        [ -f "$CHECK_ONLY" ] || die "không thấy log $CHECK_ONLY"
        local out
        out="$(FAILS=0; CHECKS=0; check_positive "$CHECK_ONLY")"
        printf '%s\n' "$out"
        FAILS="$(printf '%s\n' "$out" | grep -c '^not ok ' || true)"
        CHECKS="$(printf '%s\n' "$out" | grep -cE '^(ok|not ok) ' || true)"
        echo "# product-fault: check-only log=$CHECK_ONLY checks=$CHECKS fails=$FAILS"
        [ "$FAILS" -eq 0 ] || exit 1
        exit 0
    fi
    find_tools
    build_image
    if [ "$NEG" = "panic" ]; then
        FAILS=0
        CHECKS=0
        # Cần log dương: chạy thật nều chưa có.
        if [ ! -f "$LOGDIR/positive.log" ]; then
            local log
            log="$(boot_once positive)"
            check_positive "$log" >"$LOGDIR/positive.check" 2>&1 || true
        fi
        negative_panic_selftest || exit 1
        [ "$FAILS" -eq 0 ] || exit 1
        echo "-- product-fault: ca âm PANIC xong (${CHECKS} phép kiểm)"
        exit 0
    fi
    if [ "$NEG" = "multi" ]; then
        FAILS=0
        CHECKS=0
        if [ ! -f "$LOGDIR/positive.log" ]; then
            local log
            log="$(boot_once positive)"
            check_positive "$log" >"$LOGDIR/positive.check" 2>&1 || true
        fi
        negative_multi_selftest "$LOGDIR/positive.log" || exit 1
        [ "$FAILS" -eq 0 ] || exit 1
        echo "-- product-fault: ca âm multi xong (${CHECKS} phép kiểm)"
        exit 0
    fi
    if [ "$NEG" = "once" ]; then
        FAILS=0
        CHECKS=0
        if [ ! -f "$LOGDIR/positive.log" ]; then
            local log
            log="$(boot_once positive)"
            check_positive "$log" >"$LOGDIR/positive.check" 2>&1 || true
        fi
        negative_once_selftest "$LOGDIR/positive.log" || exit 1
        [ "$FAILS" -eq 0 ] || exit 1
        echo "-- product-fault: ca âm once xong (${CHECKS} phép kiểm)"
        exit 0
    fi
    local log
    log="$(boot_once positive)"
    local out
    out="$(FAILS=0; CHECKS=0; check_positive "$log")"
    printf '%s\n' "$out"
    # `good`/`bad` chạy trong subshell ⇒ đếm lại từ output (một nguồn, không đếm hai lần).
    FAILS="$(printf '%s\n' "$out" | grep -c '^not ok ' || true)"
    CHECKS="$(printf '%s\n' "$out" | grep -cE '^(ok|not ok) ' || true)"
    # C6 + N3 phải **có răng**: các đột biến 0 QEMU trên chính log dương.
    negative_multi_selftest "$log"
    # Khi lượt dương đã ĐỎ (đột biến mã), không đòi "răng" của `once:` trên log đỏ nữa —
    # luật once đã báo `not ok` ở trên; chạy tiếp sẽ `die` sai mã thoát (2 thay vì 1).
    if has '^# pager: once faults=3 delivered=3 processed=3 duplicates=0 clients=3 ok=1$' "$log"; then
        negative_once_selftest "$log"
    else
        echo "# product-fault: bỏ ca âm once vì log dương chưa xanh dòng once" >&2
    fi
    echo "# product-fault: log=$log checks=$CHECKS fails=$FAILS"
    [ "$FAILS" -eq 0 ] || exit 1
    exit 0
}

main "$@"
