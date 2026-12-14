#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **KT-406** — runner ảnh **SẢN PHẨM x86_64** lái **shell thật** qua **COM1 RX IRQ thật**
# (`IRQ 4 → IOAPIC → LAPIC → IDT 0x24 → ring KT-69 → shell`) và chạy **kịch bản chung 3 arch**
# (`lib/product-scenario.sh`): `help` → `echo KT406` → `ps` → `exit`.
#
# # Vì sao có runner riêng
#
# `run-x86_64.sh` (T1) boot ảnh product-shell với **stdin `/dev/null`** và đòi script kernel bơm
# vào ring (`--features product-shell,script-input`) — đường **kiểm hồi quy** của đường cũ. Runner
# này boot ảnh **sản phẩm thật** (không `script-input`): ring khởi tạo **rỗng**, mọi byte tới shell
# phải qua COM1 và **IRQ 4** thật. Byte được gõ từ **stdin QEMU** (FIFO).
#
# # Việc runner làm (fail-closed)
#
#   1. build `--features product-shell` (mặc định; **không** `script-input`);
#   2. `budget-x86_64.sh <ảnh> x86_64-product-shell` (trần 256 KiB, D2-250);
#   3. quét **0** harness marker (`lib/harness-scan.sh`, 23 tiền tố D2-08);
#   4. boot QEMU `-M q35 -smp 1`, stdin = FIFO; chờ `shell>` của **khách** rồi gõ từng lệnh,
#      chờ **evidence của khách** trước khi gõ lệnh kế (không `sleep` mù);
#   5. kiểm: `# uart: … ok=1` + `# uart: irq≥1 rx≥1 drops=0 … ok=1` + kịch bản chung + marker
#      đúng 1 lần + halt + **0** TAP;
#   6. **ca âm** (`--negative minimal`): ảnh **tối giản** boot bình thường nhưng **không** có
#      `shell>`/`# uart:`.
#
# Dùng:
#   bash test/boot/product-x86_64.sh [--image <ảnh>] [--features <ds>]
#                                       [--negative minimal] [--print-logdir] [--help]
#
# Exit: 0 = mọi phép kiểm/đúng ca âm; 1 = có phép kiểm đỏ; 2 = lỗi cấu hình/môi trường;
#       3 = TỪ CHỐI ĐO (máy đo đang bận — D2-245/D2-248).
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=../../bin/lib/os-root.sh
. "$HERE/../../bin/lib/os-root.sh"
os_root_init "$HERE"
V2_ROOT="$OS_SRC"
# shellcheck source=/dev/null
. "$HERE/lib/env.sh"
# shellcheck source=/dev/null
. "$HERE/lib/harness-scan.sh"
# shellcheck source=/dev/null
. "$HERE/lib/product-scenario.sh"
# shellcheck source=/dev/null
. "$HERE/build-rev.sh"
# **KT-408f (G1)** — bộ kiểm log thuần dùng chung (đường chạy thật **và** `--red-selftest`).
# shellcheck source=/dev/null
. "$HERE/lib/log-check.sh"
MANIFEST="$V2_ROOT/kernel/Cargo.toml"
BUDGET="$HERE/budget-x86_64.sh"
TARGET="x86_64-unknown-none"
# Tôn trọng `CARGO_TARGET_DIR` (cùng quy ước cargo): worktree dùng chung target dir của slot thì
# ảnh nằm ở `$CARGO_TARGET_DIR/<target>/release`; không đặt thì như các runner cũ.
IMG_DIR="${CARGO_TARGET_DIR:-$V2_ROOT/kernel/target}/$TARGET/release"
IMAGE=""
FEATURES="product-shell"
NEG=""
RED_SELFTEST=""
X64_CPU="${V2_X64_CPU:-qemu64}"
TIMEOUT_DS=400
READY_DS=200
LOGDIR="$(v2_env_logdir kt406-product-x86_64 KT406_X86_64_LOGDIR)"

CHECKS=0
FAILS=0

die() {
    echo "product-x86_64.sh: $*" >&2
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

usage() {
    cat <<'EOF'
Dùng: bash test/boot/product-x86_64.sh [--image <ảnh>] [--features <ds>]
                                         [--negative minimal] [--red-selftest]
                                         [--print-logdir] [--help]

  --red-selftest  0 QEMU/0 build: validator chạy trên fixture log TỐT (phải xanh) và log HỎNG
                  (phải đỏ **đúng lý do**) — khuôn `hardening-max.sh`.
EOF
}

while [ $# -gt 0 ]; do
    case "$1" in
        --image) IMAGE="${2:-}"; shift 2 ;;
        --features) FEATURES="${2:-}"; shift 2 ;;
        --negative) NEG="${2:-}"; shift 2 ;;
        --red-selftest) RED_SELFTEST=1; shift ;;
        --print-logdir) echo "$LOGDIR"; exit 0 ;;
        -h | --help) usage; exit 0 ;;
        *) die "tham số lạ: $1" ;;
    esac
done
case "$NEG" in '' | minimal) ;; *) die "--negative phải là 'minimal' (hoặc bỏ trống)" ;; esac

[ -f "$MANIFEST" ] || die "không thấy $MANIFEST"
[ -f "$BUDGET" ] || die "không thấy $BUDGET"

export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin:$PATH"

# ---------------------------------------------------------------- **KT-408f (G1)** validator
# **Thuần** (không QEMU/không build): `$2` = digest ELF kỳ vọng cho `# conf image:` (D2-80); rỗng ⇒
# bỏ phép kiểm đó (chế độ `--red-selftest` **luôn** truyền một digest giả để phép kiểm có răng).
check_product_log() { # <log> [digest-kỳ-vọng]
    local log="$1" digest="${2:-}"
    pv_reset
    pv_external "kịch bản chung 3 arch: help/echo/ps/exit đủ evidence" product_scenario_check "$log"
    pv_external "uart: COM1 RX IRQ thật" product_uart_irq_check "$log"
    pv_need "$log" "core: Machine trong ảnh (in_image=1 healthy=1)" '^# core: .* in_image=1 .*healthy=1$'
    pv_count_eq "$log" "marker đúng 1 lần" '^# viFastOs x86_64: boot ok$' 1
    pv_need "$log" "halt sạch (ACPI shutdown)" '^# viFastOs x86_64: halt$'
    pv_absent "$log" "D2-08: 0 dấu vết harness trong log" '^(TAP version 13|not ok|ok [0-9]+ - |1\.[0-9]+)'
    pv_need "$log" "build identity: '# build: algo=kt134-v6 …'" '^# build: algo=kt134-v6 '
    if [ -n "$digest" ]; then
        pv_need "$log" "D2-80: '# conf image:' khớp hash ELF của ảnh vừa boot" "^# conf image: ${digest}\$"
    fi
    pv_result
}

# Digest **giả** của chế độ fixture — cùng khuôn dòng kernel in (`image_digest.py`).
X64_FIXTURE_DIGEST="sha256=1111111111111111111111111111111111111111111111111111111111111111 size=12345"

x86_64_good_log() { # <tệp>
    cat >"$1" <<LOG
shell>
# uart: com1 rx irq=4 ring=64 ok=1
# shell: help cmds=9
# shell: echo KT406
# shell: ps n=2
  pid=1 state=Running
  pid=2 state=Ready
# shell: exit code=0
# uart: irq=4 rx=42 drops=0 ring=64 ok=1
# core: Machine in_image=1 healthy=1
# build: algo=kt134-v6 head=4fc8c3c8 inputs=b15fc2f6 dirty=0
# conf image: $X64_FIXTURE_DIGEST
# viFastOs x86_64: boot ok
# viFastOs x86_64: halt
LOG
}

red_selftest() {
    local tmp ca=0 fails=0
    tmp="$(mktemp -d "${TMPDIR:-/tmp}/product-x64-selftest.XXXXXX")" || return 2
    _ok() { ca=$((ca + 1)); echo "ok $ca - $1"; }
    _bad() { ca=$((ca + 1)); fails=$((fails + 1)); echo "not ok $ca - $1"; }
    PV_ON_OK=""
    PV_ON_BAD=""
    x86_64_good_log "$tmp/good.log"
    if check_product_log "$tmp/good.log" "$X64_FIXTURE_DIGEST"; then
        _ok "dương: log tốt ⇒ XANH (validator không đỏ oan)"
    else
        _bad "dương: log tốt bị ĐỎ oan — $PV_REASON"
    fi
    mk() { # <tên> <biểu thức sed> <lý-do-kỳ-vọng>
        local log="$tmp/$1.log"
        sed "$2" "$tmp/good.log" >"$log" 2>/dev/null
        if check_product_log "$log" "$X64_FIXTURE_DIGEST"; then
            _bad "âm ($1): log hỏng mà validator vẫn XANH"
        elif printf '%s' "$PV_REASON" | grep -qF -- "$3"; then
            _ok "âm ($1): ĐỎ đúng lý do — $PV_REASON"
        else
            _bad "âm ($1): ĐỎ nhưng lý do SAI: $PV_REASON"
        fi
    }
    mk 'marker-2-lan' 's/^# viFastOs x86_64: halt$/# viFastOs x86_64: boot ok\n# viFastOs x86_64: halt/' 'marker đúng 1 lần'
    mk 'thieu-halt' '/^# viFastOs x86_64: halt/d' 'halt sạch'
    mk 'core-healthy-0' 's/in_image=1 healthy=1/in_image=1 healthy=0/' 'core: Machine'
    mk 'co-tap' 's/^# viFastOs x86_64: halt$/ok 3 - gia\n# viFastOs x86_64: halt/' 'D2-08'
    mk 'build-sai' 's/^# build: algo=kt134-v6 /# build: algo=kt134-v4 /' 'build identity'
    mk 'thieu-exit-shell' '/^# shell: exit code=0$/d' 'kịch bản chung'
    mk 'uart-drops' 's/irq=4 rx=42 drops=0/irq=4 rx=42 drops=1/' 'uart: COM1'
    mk 'digest-lech' 's/^# conf image: /# conf image: 2222/' 'D2-80'
    mk 'thieu-digest' '/^# conf image: /d' 'D2-80'
    echo
    echo "# product-x86_64.sh --red-selftest: $((ca - fails))/$ca ca đúng như phải"
    rm -rf "$tmp" 2>/dev/null || true
    [ "$fails" -eq 0 ]
}

if [ "$RED_SELFTEST" = "1" ]; then
    red_selftest
    exit $?
fi
mkdir -p "$LOGDIR" || die "không tạo được logdir $LOGDIR"
QEMU="$(command -v qemu-system-x86_64 || true)"
[ -n "$QEMU" ] || die "không có qemu-system-x86_64"

# shellcheck source=/dev/null
. "$V2_ROOT/tools/measure-lock.sh"
# **KT-408f (G1)** — uỷ quyền khoá: chỉ cho qua khi `V2_MEASURE_LOCK_DELEGATED_BY` **khớp** PID chủ
# khoá thật; env rỗng/sai PID ⇒ vẫn TỪ CHỐI ĐO (exit 3).
if measure_lock_is_held && ! measure_lock_delegation_ok; then
    echo "# product-x86_64.sh: TỪ CHỐI ĐO — máy đo đang giữ khoá (T2/soak của Lead)" >&2
    exit 3
fi
if measure_lock_is_held; then
    echo "# product-x86_64.sh: dùng khoá của chủ pid=${V2_MEASURE_LOCK_DELEGATED_BY} (uỷ quyền qua V2_MEASURE_LOCK_DELEGATED_BY)" >&2
fi

build_image() { # $1 = danh sách feature (rỗng = ảnh tối giản), $2 = log
    local feats="$1"
    local args=(--manifest-path "$MANIFEST" -p vifast-kbin-x86_64 --target "$TARGET" --release)
    [ -n "$feats" ] && args+=(--features "$feats")
    if ! cargo build "${args[@]}" >"$2" 2>&1; then
        tail -20 "$2" >&2
        return 1
    fi
    return 0
}

has() { LC_ALL=C grep -a -q -E "$2" "$1" 2>/dev/null; }
rev_line() { LC_ALL=C grep -am1 '^# build: ' "$1" 2>/dev/null || true; }


# ---------------------------------------------------------------- 1) ảnh sản phẩm-shell
echo "# build ảnh SẢN PHẨM-SHELL x86_64 ($TARGET, release, features=$FEATURES)"
build_image "$FEATURES" "$LOGDIR/build-product-shell.log" ||
    die "build ảnh product-shell x86_64 FAIL (xem $LOGDIR/build-product-shell.log)"
[ -z "$IMAGE" ] && IMAGE="$IMG_DIR/vifast-kbin-x86_64"
[ -x "$IMAGE" ] || die "không thấy ảnh $IMAGE"
cp "$IMAGE" "$LOGDIR/vifast-kbin-x86_64-product-shell" ||
    die "không copy được ảnh product-shell"
PS_IMAGE="$LOGDIR/vifast-kbin-x86_64-product-shell"

if bash "$BUDGET" "$PS_IMAGE" "x86_64-product-shell" >"$LOGDIR/budget.log" 2>&1; then
    good "budget: $(grep -E '^# image=' "$LOGDIR/budget.log" | head -1)"
else
    bad "budget: ảnh product-shell VƯỢT trần (xem $LOGDIR/budget.log)"
    sed -n '1,3p' "$LOGDIR/budget.log" >&2
fi

HITS="$(harness_scan_count_strings "$PS_IMAGE")" || die "không đọc được ảnh (TOCTOU)"
if [ "${HITS:-1}" -eq 0 ]; then
    good "D2-08: 0 harness marker (23 tiền tố) trong ảnh sản phẩm"
else
    bad "D2-08: ${HITS:-?} harness marker trong ảnh sản phẩm"
fi

# ---------------------------------------------------------------- 2) boot + gõ kịch bản qua UART
send_wait() { # <fd> <log> <pid> <cmd> <regex>
    local fd="$1" log="$2" pid="$3" cmd="$4" re="$5" n=0
    printf '%s\n' "$cmd" >&"$fd"
    while [ "$n" -lt 200 ]; do
        has "$log" "$re" && return 0
        kill -0 "$pid" 2>/dev/null || return 1
        sleep 0.05
        n=$((n + 1))
    done
    return 1
}

boot_uart_scenario() { # <log> <image>
    local log="$1" image="$2" fifo pid waited rc=0
    fifo="$LOGDIR/fifo.$$"
    rm -f "$fifo"
    mkfifo "$fifo" || die "không tạo được FIFO"
    : >"$log"
    "$QEMU" -M q35 -cpu "$X64_CPU" -m 128M -nographic -no-reboot -smp 1 -nic none \
        -kernel "$image" <"$fifo" >"$log" 2>&1 &
    pid=$!
    exec 8<>"$fifo"
    waited=0
    while [ "$waited" -lt "$READY_DS" ] && ! has "$log" '^shell>$'; do
        kill -0 "$pid" 2>/dev/null || break
        sleep 0.1
        waited=$((waited + 1))
    done
    if ! has "$log" '^shell>$'; then
        kill "$pid" 2>/dev/null || true
        wait "$pid" 2>/dev/null || true
        exec 8>&-
        rm -f "$fifo"
        return 1
    fi
    local cmd re
    while IFS=$'\t' read -r cmd re; do
        if ! send_wait 8 "$log" "$pid" "$cmd" "$re"; then
            echo "# thiếu evidence cho '$cmd' (/$re/) — log $log" >&2
            rc=1
            break
        fi
    done < <(product_scenario_lines)
    waited=0
    while [ "$waited" -lt "$TIMEOUT_DS" ]; do
        kill -0 "$pid" 2>/dev/null || break
        sleep 0.1
        waited=$((waited + 1))
    done
    if kill -0 "$pid" 2>/dev/null; then
        kill "$pid" 2>/dev/null || true
        rc=124
    fi
    wait "$pid" 2>/dev/null
    local st=$?
    [ "$st" -eq 0 ] || [ "$rc" -ne 0 ] || rc="$st"
    exec 8>&-
    rm -f "$fifo"
    return "$rc"
}

PS_LOG="$LOGDIR/product-shell-boot.log"
if ! boot_uart_scenario "$PS_LOG" "$PS_IMAGE"; then
    bad "boot + kịch bản UART: QEMU không hoàn tất sạch (log $PS_LOG)"
else
    good "boot: ảnh sản phẩm-shell chạy hết kịch bản chung qua UART stdin"
fi

# **KT-408f (G1)** — validator **thuần** (cùng hàm mà `--red-selftest` kiểm bằng fixture).
# D2-80: dòng `# conf image:` do **kernel** in phải khớp hash ELF của **đúng** ảnh vừa boot.
PY="$(command -v python3.12 || command -v python3 || true)"
DIGEST_LINE=""
if [ -n "$PY" ]; then
    DIGEST_LINE="$("$PY" "$V2_ROOT/test/conformance/image_digest.py" "$PS_IMAGE" 2>/dev/null || true)"
fi
PV_ON_OK=good
PV_ON_BAD=bad
check_product_log "$PS_LOG" "$DIGEST_LINE" || true
PV_ON_OK=""
PV_ON_BAD=""
echo "# product-x86_64: build identity: $(rev_line "$PS_LOG")"
if [ -z "$PY" ]; then
    # **D2-372** — fail-closed: thiếu python3 ⇒ **không** chạy được phép kiểm D2-80 ⇒ phải **đỏ**,
    # không được "bỏ rồi vẫn PASS".
    echo "# product-x86_64: không có python3 — KHÔNG kiểm được D2-80 ('# conf image:') ⇒ ĐỎ" >&2
    bad "thiếu python3: không kiểm được D2-80"
fi

# ---------------------------------------------------------------- 3) ca âm: ảnh tối giản KHÔNG có shell
if [ "$NEG" = "minimal" ]; then
    MIN_IMAGE="$LOGDIR/vifast-kbin-x86_64-minimal"
    if ! build_image "" "$LOGDIR/build-minimal.log"; then
        bad "build ảnh tối giản FAIL (xem $LOGDIR/build-minimal.log)"
    else
        cp "$IMG_DIR/vifast-kbin-x86_64" "$MIN_IMAGE" || die "không copy được ảnh tối giản"
        MIN_LOG="$LOGDIR/minimal-boot.log"
        if "$QEMU" -M q35 -cpu "$X64_CPU" -m 128M -nographic -no-reboot -smp 1 -nic none \
            -kernel "$MIN_IMAGE" </dev/null >"$MIN_LOG" 2>&1; then
            if LC_ALL=C grep -aq '^shell>$' "$MIN_LOG" || LC_ALL=C grep -aq '^# uart: ' "$MIN_LOG"; then
                bad "ca âm: ảnh TỐI GIẢN lại có shell/uart ⇒ bộ kiểm không tách được artefact"
            else
                good "ca âm: ảnh tối giản không shell/uart (bộ kiểm tách đúng artefact)"
            fi
        else
            bad "ca âm: ảnh tối giản không boot sạch (log $MIN_LOG)"
        fi
    fi
fi

echo
echo "# product-x86_64: checks=$CHECKS fails=$FAILS logdir=$LOGDIR"
[ "$FAILS" -eq 0 ] || exit 1
exit 0
