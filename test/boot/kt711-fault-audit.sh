#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **`KT-711`** — kiểm toán **bằng chứng cách ly page fault U-mode** trên ảnh sản phẩm
# `product-pager` (cùng ảnh, cùng đường mà `test/boot/product-fault.sh` chấm).
#
# # Runner này KHÔNG đóng `C6`
#
# Tiêu chí `C6` của `K6-DOD` là **"pager nhiều client"**: **hai** khách U-mode cùng một Frame PA,
# và lượt **hit** không đọc backend. Ảnh `product-pager` chỉ có **một** khách demand-fault (ba
# chương trình: demand / kill / live), nên runner này **không** phải bằng chứng cho `C6`. Nó là
# lớp kiểm **bổ sung** cho vế *cách ly lỗi* (Tường #3, `D2-321`): các bất biến mà
# `product-fault.sh` chỉ chấm ở mức "dòng tồn tại" thì ở đây chấm **quan hệ** (thứ tự pha, `sepc`
# khớp, pid khớp, bộ đếm đọc **sau** fault, đúng **một** `ok=1`), kèm **năm ca âm 0 QEMU** để
# chứng minh checker có răng.
#
# Mỗi phép kiểm in `ok N - <tag>: …` / `not ok N - <tag>: …`; tag là thứ ca âm bám vào.
#
# Dùng:
#   bash test/boot/kt711-fault-audit.sh [--image <ELF>] [--no-build]
#                                       [--print-logdir] [--help]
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
CHECKLOG=""
NEG=0
LOGDIR="${KT711_LOGDIR:-$(v2_env_logdir kt711-fault-audit KT711_LOGDIR)}"
QEMU=""
SBI=""
# 40 s là dư cho boot ~3 s + ba tác vụ; boot treo phải **chết** chứ không treo im lặng.
WAIT_DS=400
CHECKS=0
FAILS=0

die() {
    echo "kt711-fault-audit.sh: $*" >&2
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
Dùng: bash test/boot/kt711-fault-audit.sh [--image <ELF>] [--no-build]
                                          [--print-logdir] [--help]

  --image <ELF>     chấm một ảnh đã build (mặc định target/release/vifast-kbin-riscv64)
  --no-build        không build lại (đòi ảnh có sẵn)
  --check-log <f>   chỉ chấm một log có sẵn (0 QEMU, 0 build) — dùng để tái kiểm
  --negative        chỉ chạy năm ca âm trên <logdir>/audit.log (0 QEMU) — tái kiểm "có răng"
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
        --check-log)
            CHECKLOG="${2:-}"
            shift 2
            ;;
        --negative)
            NEG=1
            shift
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
has_fixed() { LC_ALL=C grep -aqF "$1" "$2" 2>/dev/null; }
count() { LC_ALL=C grep -acE "$1" "$2" 2>/dev/null || true; }
line_no() { LC_ALL=C grep -anE -m1 "$1" "$2" 2>/dev/null | cut -d: -f1 || true; }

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

# ---- bộ chấm: **một** nguồn cho lượt dương và năm ca âm ----
# Mỗi phép kiểm mang tag ở đầu thông điệp; ca âm bám tag để đòi **đúng** phép kiểm đỏ.
check_log() {
    local log="$1" n_ok n_panic n_fail s
    local l_resume l_kill l_killed l_live l_summary
    local f dm br hi k le obj caps
    local sepc_fault sepc_resume
    local pid_kill pid_killed

    if has '^# build: algo=[a-z0-9-]+ inputs=[0-9a-f]{16} dirty=[01]$' "$log" &&
        has '^# k3 image=product ' "$log"; then
        good "identity: dòng '# build:' + '# k3 image=product'"
    else
        bad "identity: thiếu '# build: algo=… inputs=… dirty=…' hoặc '# k3 image=product'"
    fi
    if has '^ok 1 - k3 boot$' "$log"; then good "boot_tap: 'ok 1 - k3 boot'"; else bad "boot_tap: thiếu 'ok 1 - k3 boot'"; fi
    if has '^# k3 shell: handoff product-pager=1$' "$log"; then
        good "handoff: runtime product-pager"
    else
        bad "handoff: thiếu '# k3 shell: handoff product-pager=1'"
    fi
    if has '^# pager: armed=1 route=core set_pager_faults=1$' "$log"; then
        good "armed: fault U-mode đi core (chính sách đã cài)"
    else
        bad "armed: thiếu '# pager: armed=1 route=core set_pager_faults=1'"
    fi

    # Hai fault **khác** điểm vào nhưng cùng nhóm exception ⇒ dấu `# trap: class=4` in **một**
    # lần theo `(nhóm, hart)` (KT-473b `TRAP_HART_SEEN`), còn dấu vết từng fault vẫn phải đủ hai.
    n_ok="$(count '^# trap: hart=0 class=4 scause=0xd ' "$log")"
    if [ "${n_ok:-0}" -eq 1 ]; then
        good "trap_once: '# trap: class=4 scause=0xd' in đúng một lần (một lần/nhóm/hart)"
    else
        bad "trap_once: '# trap: class=4 scause=0xd' phải in đúng một lần, thấy ${n_ok:-0}"
    fi
    n_ok="$(count '^# trap: hart=0 class=0 scause=0x8 ' "$log")"
    if [ "${n_ok:-0}" -eq 1 ]; then
        good "trap_ecall: '# trap: class=0 scause=0x8' in đúng một lần"
    else
        bad "trap_ecall: '# trap: class=0 scause=0x8' phải in đúng một lần, thấy ${n_ok:-0}"
    fi
    # **`KT-711b`** — ảnh có thêm client B demand-fault **cùng VA** (lượt hit) ⇒ ba fault U-mode
    # `scause=0xd` (A miss + B hit + kill NULL), không phải hai như bản một khách của KT-711.
    n_ok="$(count '^# u-mode fault: scause=0xd ' "$log")"
    if [ "${n_ok:-0}" -eq 3 ]; then
        good "fault_count: đúng ba fault U-mode scause=0xd"
    else
        bad "fault_count: phải có ba '# u-mode fault: scause=0xd', thấy ${n_ok:-0}"
    fi
    n_ok="$(count '^# u-mode fault route: to=core policy=pager faultkind=some sepc=0x[0-9a-f]+$' "$log")"
    if [ "${n_ok:-0}" -eq 3 ]; then
        good "route_count: cả ba fault đều route=core policy=pager"
    else
        bad "route_count: phải có ba '# u-mode fault route: to=core policy=pager', thấy ${n_ok:-0}"
    fi
    n_ok="$(count '^# pager: fault kind=Vm ' "$log")"
    if [ "${n_ok:-0}" -eq 3 ]; then
        good "pager_fault_count: pager nhận đúng ba fault qua fault_ep"
    else
        bad "pager_fault_count: '# pager: fault kind=Vm' phải có ba, thấy ${n_ok:-0}"
    fi

    # (a) demand: đúng địa chỉ/cờ nhân quả, map **giữ nguyên** sepc rồi chạy lại.
    if has '^# u-mode fault: scause=0xd stval=0x60000000 sepc=0x[0-9a-f]+ ' "$log" &&
        has_fixed 'faultkind=Vm{vspace=0, va=0x60000000, access=Read, reason=NotMapped}' "$log"; then
        good "demand_faultkind: vm va=0x60000000 access=Read reason=NotMapped"
    else
        bad "demand_faultkind: thiếu faultkind Vm{va=0x60000000, access=Read, reason=NotMapped}"
    fi
    if has '^# pager: demand map name=demand va=0x60000000 pa=0x[0-9a-f]+ flags=rw_user sepc_fault=0x[0-9a-f]+ sepc_resume=0x[0-9a-f]+ same=1 reply=ok$' "$log"; then
        good "demand_map: Frame.Map + Reply, same=1"
    else
        bad "demand_map: thiếu dòng map same=1 reply=ok"
    fi
    sepc_fault="$(sed -nE 's/^# pager: demand map .*sepc_fault=(0x[0-9a-f]+) sepc_resume=(0x[0-9a-f]+) same=1 reply=ok$/\1/p' "$log" | head -1)"
    sepc_resume="$(sed -nE 's/^# pager: demand map .*sepc_fault=(0x[0-9a-f]+) sepc_resume=(0x[0-9a-f]+) same=1 reply=ok$/\2/p' "$log" | head -1)"
    if [ -n "${sepc_fault:-}" ] && [ "${sepc_fault:-}" = "${sepc_resume:-}" ]; then
        good "sepc_equal: sepc_fault == sepc_resume (${sepc_fault})"
    else
        bad "sepc_equal: sepc_fault [${sepc_fault:-thiếu}] khác sepc_resume [${sepc_resume:-thiếu}]"
    fi
    if has '^# pager app: demand resumed exact instr ok$' "$log"; then
        good "demand_resume: app chạy lại **đúng** instruction"
    else
        bad "demand_resume: thiếu '# pager app: demand resumed exact instr ok'"
    fi
    if has '^# pager: demand exit=0 mapped=1 fault_after=1$' "$log"; then
        good "demand_exit: exit=0 mapped=1 fault_after=1"
    else
        bad "demand_exit: thiếu '# pager: demand exit=0 mapped=1 fault_after=1'"
    fi
    if has '^# pager: demand_fault_resumed=1 va=0x60000000 access=Read reason=NotMapped maps=1 exit=0$' "$log"; then
        good "demand_resumed: demand_fault_resumed=1 maps=1 exit=0"
    else
        bad "demand_resumed: thiếu '# pager: demand_fault_resumed=1 … maps=1 exit=0'"
    fi

    # (b) kill: fault ở NULL ⇒ **chỉ** TCB đó Inactive, kernel sống.
    if has '^# u-mode fault: scause=0xd stval=0x0 sepc=0x[0-9a-f]+ ' "$log"; then
        good "kill_fault_va: fault tại NULL (stval=0x0)"
    else
        bad "kill_fault_va: thiếu fault scause=0xd stval=0x0"
    fi
    if has '^# pager: kill name=kill pid=[0-9]+ va=0x0 state=Inactive kernel_alive=1$' "$log"; then
        good "kill_state: đúng TCB lỗi Inactive, kernel_alive=1"
    else
        bad "kill_state: thiếu '# pager: kill … state=Inactive kernel_alive=1'"
    fi
    if has '^# pager: kill stop=1 state=Inactive killed=1$' "$log"; then
        good "kill_stop: stop=1 state=Inactive killed=1"
    else
        bad "kill_stop: thiếu '# pager: kill stop=1 state=Inactive killed=1'"
    fi
    pid_kill="$(sed -nE 's/^# pager: kill name=kill pid=([0-9]+) .*/\1/p' "$log" | head -1)"
    pid_killed="$(sed -nE 's/^# pager: fault_killed=1 va=0x0 pid=([0-9]+) .*/\1/p' "$log" | head -1)"
    if has '^# pager: fault_killed=1 va=0x0 pid=[0-9]+ state=Inactive killed=1$' "$log" &&
        [ -n "${pid_kill:-}" ] && [ "${pid_kill:-}" = "${pid_killed:-}" ]; then
        good "killed_flag: fault_killed=1 pid=${pid_kill} trùng dòng kill"
    else
        bad "killed_flag: thiếu '# pager: fault_killed=1 … killed=1' hoặc pid [${pid_kill:-thiếu}] != [${pid_killed:-thiếu}]"
    fi

    # (c) OS sống: tác vụ live chạy **sau** ca kill và Exit(0).
    if has '^# pager app: live survives after kill$' "$log" && has '^# pager: live exit=0 fault_after=1$' "$log"; then
        good "live_exit: tác vụ live Exit(0) sau ca kill"
    else
        bad "live_exit: thiếu '# pager app: live survives after kill' hoặc '# pager: live exit=0 fault_after=1'"
    fi

    # Thứ tự pha (một boot tuyến tính, scheduler hợp tác): demand → kill → killed → live → summary.
    l_resume="$(line_no '^# pager: demand_fault_resumed=1 ' "$log")"
    l_kill="$(line_no '^# pager: kill name=kill ' "$log")"
    l_killed="$(line_no '^# pager: fault_killed=1 ' "$log")"
    l_live="$(line_no '^# pager: live exit=0 ' "$log")"
    l_summary="$(line_no '^# pager: summary ' "$log")"
    if [ -n "${l_resume:-}" ] && [ -n "${l_kill:-}" ] && [ -n "${l_killed:-}" ] &&
        [ -n "${l_live:-}" ] && [ -n "${l_summary:-}" ] &&
        [ "$l_resume" -lt "$l_kill" ] && [ "$l_kill" -lt "$l_killed" ] &&
        [ "$l_killed" -lt "$l_live" ] && [ "$l_live" -lt "$l_summary" ]; then
        good "ordering: demand(${l_resume}) < kill(${l_kill}) < killed(${l_killed}) < live(${l_live}) < summary(${l_summary})"
    else
        bad "ordering: thứ tự pha sai hoặc thiếu dòng (resume=${l_resume:-?} kill=${l_kill:-?} killed=${l_killed:-?} live=${l_live:-?} summary=${l_summary:-?})"
    fi

    # (d) bộ đếm đọc **sau** fault: summary nhất quán + tài nguyên dương.
    f="" dm="" br="" hi="" k="" le="" obj="" caps=""
    read -r f dm br hi k le obj caps <<EOF
$(sed -nE 's/^# pager: summary faults=([0-9]+) demand_mapped=([0-9]+) backend_reads=([0-9]+) hits=([0-9]+) killed=([0-9]+) live_exit=([0-9]+) objects=([0-9]+) caps=([0-9]+)$/\1 \2 \3 \4 \5 \6 \7 \8/p' "$log" | head -1)
EOF
    if [ -n "${f:-}" ] && [ -n "${dm:-}" ] && [ -n "${br:-}" ] && [ -n "${hi:-}" ] &&
        [ -n "${k:-}" ] && [ -n "${le:-}" ] && [ -n "${obj:-}" ] && [ -n "${caps:-}" ] &&
        [ "$f" -eq $((dm + k)) ] && [ "$dm" -eq 2 ] && [ "$br" -eq 1 ] && [ "$hi" -eq 1 ] &&
        [ "$k" -eq 1 ] && [ "$le" -eq 0 ] && [ "$obj" -gt 0 ] && [ "$caps" -gt 0 ]; then
        good "summary_counts: faults=${f}=demand_mapped(${dm})+killed(${k}) backend_reads=${br} hits=${hi} live_exit=${le} objects=${obj} caps=${caps}"
    else
        bad "summary_counts: summary thiếu/sai nhất quán (faults=${f:-?} demand_mapped=${dm:-?} backend_reads=${br:-?} hits=${hi:-?} killed=${k:-?} live_exit=${le:-?} objects=${obj:-?} caps=${caps:-?})"
    fi
    # `# pager: ok=1` đúng **một** lần: một dấu kết luận, không phải nhiều pha tự nhận ok.
    n_ok="$(count '^# pager: ok=1$' "$log")"
    if [ "${n_ok:-0}" -eq 1 ] && has '^# pager halt: ok=1$' "$log"; then
        good "ok_once: đúng một '# pager: ok=1' + '# pager halt: ok=1'"
    else
        bad "ok_once: '# pager: ok=1' phải đúng một lần, thấy ${n_ok:-0}"
    fi
    n_panic="$(count '^PANIC|PANIC:' "$log")"
    if [ "${n_panic:-0}" -eq 0 ]; then
        good "panic_free: 0 dòng PANIC"
    else
        bad "panic_free: có ${n_panic} dòng PANIC (app lỗi không được giết kernel)"
    fi
    n_fail="$(count '^# pager fail:' "$log")"
    if [ "${n_fail:-0}" -eq 0 ]; then
        good "fail_free: 0 dòng '# pager fail:'"
    else
        bad "fail_free: có ${n_fail} dòng '# pager fail:'"
    fi

    # Biên phủ **có ý** (không phải phép kiểm đỏ): ảnh chỉ có fault **đọc**; không có store/exec.
    printf '# kt711-audit: coverage fault_types=read:%s write:%s exec:%s\n' \
        "$(count '^# u-mode fault: .*access=Read' "$log")" \
        "$(count '^# u-mode fault: .*access=Write' "$log")" \
        "$(count '^# u-mode fault: .*scause=0xc' "$log")"
}

# Ca âm **0 QEMU**: sửa bản sao log dương, checker **phải** đỏ đúng tag. Chứng minh "có răng".
neg_case() { # <tên> <tag> <tệp-đột-biến>
    local name="$1" tag="$2" file="$3" out
    out="$(FAILS=0 CHECKS=0; check_log "$file")"
    if printf '%s\n' "$out" | LC_ALL=C grep -qaE "^not ok [0-9]+ - ${tag}:"; then
        good "âm_${name}: checker ĐỎ đúng tag '${tag}'"
    else
        printf '%s\n' "$out" >&2
        bad "âm_${name}: checker KHÔNG đỏ đúng tag '${tag}'"
    fi
}

negative_all() {
    local src="$LOGDIR/audit.log"
    [ -f "$src" ] || die "ca âm cần $src (chạy lượt dương trước)"
    local d="$LOGDIR"
    { cat "$src"; printf '%s\n' 'PANIC: u-mode fault scause=0xd stval=0x60000000 sepc=0x400000d4'; } >"$d/neg-panic.log"
    sed 's/^# pager: kill name=kill pid=\([0-9]*\) va=0x0 state=Inactive kernel_alive=1$/# pager: kill name=kill pid=\1 va=0x0 state=Ready kernel_alive=1/' \
        "$src" >"$d/neg-kill-state.log"
    sed 's/^# pager: fault_killed=1 /# pager: fault_killed=0 /' "$src" >"$d/neg-killed-flag.log"
    # Địa chỉ `sepc` phụ thuộc kích thước ELF (đã đổi ở KT-711b) ⇒ đột biến **theo mẫu**,
    # không chép tay một địa chỉ của bản dựng cũ.
    sed -E 's/^(# pager: demand map .*)sepc_resume=0x[0-9a-f]+/\1sepc_resume=0x1/' "$src" >"$d/neg-sepc-mismatch.log"
    sed 's/^# pager: summary faults=3 /# pager: summary faults=4 /' "$src" >"$d/neg-summary-count.log"
    neg_case panic panic_free "$d/neg-panic.log"
    neg_case kill_state kill_state "$d/neg-kill-state.log"
    neg_case killed_flag killed_flag "$d/neg-killed-flag.log"
    neg_case sepc sepc_equal "$d/neg-sepc-mismatch.log"
    neg_case summary summary_counts "$d/neg-summary-count.log"
}

main() {
    if [ "$NEG" = 1 ]; then
        FAILS=0
        CHECKS=0
        negative_all
        echo "# kt711-fault-audit: negative checks=$CHECKS fails=$FAILS"
        [ "$FAILS" -eq 0 ] || exit 1
        exit 0
    fi
    if [ -n "$CHECKLOG" ]; then
        [ -f "$CHECKLOG" ] || die "--check-log: không thấy $CHECKLOG"
        local out fails checks
        out="$(FAILS=0; CHECKS=0; check_log "$CHECKLOG")"
        printf '%s\n' "$out"
        fails="$(printf '%s\n' "$out" | grep -c '^not ok ' || true)"
        checks="$(printf '%s\n' "$out" | grep -cE '^(ok|not ok) ' || true)"
        echo "# kt711-fault-audit: check-log=$CHECKLOG checks=$checks fails=$fails"
        [ "$fails" -eq 0 ] || exit 1
        exit 0
    fi
    find_tools
    build_image
    local log out
    log="$(boot_once audit)"
    out="$(FAILS=0; CHECKS=0; check_log "$log")"
    printf '%s\n' "$out"
    FAILS="$(printf '%s\n' "$out" | grep -c '^not ok ' || true)"
    CHECKS="$(printf '%s\n' "$out" | grep -cE '^(ok|not ok) ' || true)"
    negative_all
    echo "# kt711-fault-audit: log=$log checks=$CHECKS fails=$FAILS"
    [ "$FAILS" -eq 0 ] || exit 1
    exit 0
}

main "$@"
