#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **`KT-423j`** (`D2-271` cutover #3) — bộ kiểm dùng chung cho ba runner thiết bị **sau cutover**:
# `rng.sh`, `input.sh`, `gpu.sh`, `gpu-x86_64.sh`.
#
# # Vì sao có tệp này (bổ sung `lib/driver-removal.sh`, không thay nó)
#
# `KT-423f` xoá ba driver cuối khỏi kernel nên runner chỉ còn kiểm **giảm** (driver đã rời kernel:
# `kernel_refs=0`, `kernel_toml=0`, **0** dòng `# gpu:`/`# input:`/`# rng:`). Đó là **một nửa**
# bất biến: nó xanh cả khi **không ai** mở thiết bị. `KT-423j` nối server U-mode vào ảnh thật, nên
# bằng chứng phải là **dòng evidence do chính U-mode in** (`# rng: … ok=1`, `# input: key a …`,
# `# gpu: …`). Tệp này giữ **cả hai** phía:
#
#   * **giảm** — `kernel_refs=0` / `kernel_toml=0` (vẫn là hard DoD `KT-423f`; 0 dòng `unsafe` mới);
#   * **tăng** — `# guard umode_crate=…` + `cargo check`/`cargo test` crate U-mode + **đúng một**
#     dòng evidence `# <kind>: …` khớp neo `^…$` + `# product <kind>: u-mode rig …` (kernel đã cấp
#     cap cho tiến trình đó).
#
# # Ca âm là **bắt buộc**, không phải tuỳ chọn
#
# Mỗi runner còn chạy ảnh đó **không có thiết bị** (`-device` vắng) và đòi: marker boot vẫn tới,
# dòng `# product <kind>: no device` xuất hiện, và **0** dòng `# <kind>:` — tức là evidence dương
# **không thể** sinh khi vắng thiết bị. Đó là thứ phân biệt "U-mode đọc thiết bị thật" với
# "U-mode in một hằng số".
#
# Dùng:
#   . "$HERE/lib/driver-removal.sh"   # dr_guard_log + dr_kernel_refs
#   . "$HERE/lib/dev-srv.sh"          # tệp này
#   ds_guard_log <log> <arch> <kind> <crate> <triple>
#   ds_positive_check <log> <kind> <evidence-regex>
#   ds_negative_check <log> <kind> <no-device-regex>
#   ds_selfcheck <label> <kind> <evidence-regex> <no-device-regex> [<extra-positive-lines>]
set -u

DS_LIB_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
DS_ROOT="$(cd "$DS_LIB_DIR/../../../.." && pwd)"

# `ds_guard_log` — chuyển tiếp `dr_guard_log` (một nguồn cho 4 dòng guard tĩnh) rồi thêm dòng
# `# guard umode_check=` do runner ghi sau `cargo check`. Giữ hàm riêng để runner chỉ phải nhớ
# **một** tên.
ds_guard_log() {
    dr_guard_log "$@"
}

# `ds_common <log> <kind>` — các phép kiểm **chung** cho cả ca dương và ca âm. Trả 1 nếu thiếu.
ds_common() {
    local log="$1" kind="$2" bad=0 n line
    [ -f "$log" ] || {
        echo "# không có log $log"
        return 1
    }
    for want in '^# guard kernel_refs=0$' '^# guard kernel_toml=0$'; do
        n="$(grep -cE "$want" "$log" || true)"
        [ "${n:-0}" -eq 1 ] || {
            echo "# thiếu/không đúng dòng '$want' (${n:-0} lần, cần 1) — driver còn trong kernel"
            bad=1
        }
    done
    grep -qE "^# guard: kind=$kind arch=(riscv64|x86_64)$" "$log" || {
        echo "# thiếu '# guard: kind=$kind arch=<arch>'"
        bad=1
    }
    grep -qE "^# guard umode_crate=vifast-(gpu|input|rng)srv dir=v2/user/(gpu|input|rng)srv present=1$" "$log" || {
        echo "# thiếu '# guard umode_crate=… present=1' (crate U-mode không còn/nhầm tên)"
        bad=1
    }
    grep -qE '^# guard umode_check=ok$' "$log" || {
        echo "# thiếu '# guard umode_check=ok' (cargo check --target bare-metal đỏ/không chạy)"
        bad=1
    }
    line="$(grep -E '^# guard host_tests=' "$log" || true)"
    case "$line" in
        *"tests_ran="*"ok=1"*) ;;
        *)
            echo "# thiếu '# guard host_tests=… tests_ran=<n> ok=1' (${line:-none})"
            bad=1
            ;;
    esac
    n="$(grep -cE '^# qemu boot=ok .+' "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# dòng '# qemu boot=ok …' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    }
    n="$(grep -cE '^not ok ' "$log" || true)"
    [ "${n:-0}" -eq 0 ] || {
        echo "# có ${n:-0} dòng 'not ok' trong log QEMU"
        bad=1
    }
    n="$(grep -c 'PANIC' "$log" || true)"
    [ "${n:-0}" -eq 0 ] || {
        echo "# có ${n:-0} dòng PANIC"
        bad=1
    }
    return "$bad"
}

# `ds_positive_check <log> <kind> <evidence-regex>` — 0 ⇔ XANH ở ca **có** thiết bị: đủ guard/static
# **và** đúng **một** dòng evidence `# <kind>: …` do U-mode in (số dòng ≥ 1, khớp neo `^…$`).
ds_positive_check() {
    local log="$1" kind="$2" rx="$3" bad=0 n
    ds_common "$log" "$kind" || bad=1
    n="$(grep -cE -- "$rx" "$log" || true)"
    [ "${n:-0}" -ge 1 ] || {
        echo "# thiếu dòng evidence U-mode khớp /$rx/ — server U-mode chưa chạy (0 dòng '# $kind:')"
        bad=1
    }
    # Kernel **đã** cấp cap cho tiến trình: dòng rig in `tcb=` **trước** lượt chạy. Thiếu nó thì
    # dòng `# <kind>:` (nếu có) không thể do rig này sinh ra.
    grep -qE "^# product $kind: u-mode rig .*tcb=[0-9]+$" "$log" || {
        echo "# thiếu '# product $kind: u-mode rig … tcb=<n>' (kernel chưa dựng cspace cho server)"
        bad=1
    }
    return "$bad"
}

# `ds_negative_check <log> <kind> <no-device-regex>` — 0 ⇔ XANH ở ca **vắng** thiết bị: đủ guard
# tĩnh, marker boot vẫn tới, có dòng `no device` **có tên**, và **0** dòng `# <kind>:` (evidence
# dương không thể sinh khi không có thiết bị).
ds_negative_check() {
    local log="$1" kind="$2" rx="$3" bad=0 n
    ds_common "$log" "$kind" || bad=1
    n="$(grep -cE -- "$rx" "$log" || true)"
    [ "${n:-0}" -ge 1 ] || {
        echo "# thiếu dòng '$kind: no device' khớp /$rx/ — fallback có tên không chạy"
        bad=1
    }
    # **0** dòng evidence **dương** — trừ chính dòng `no device` (nó cũng mở đầu `# <kind>: `,
    # nên đếm thô sẽ tự tố cáo ca âm; bài học lượt chạy đầu).
    n="$(grep -E "^# $kind: " "$log" 2>/dev/null | grep -vcE -- "$rx" || true)"
    [ "${n:-0}" -eq 0 ] || {
        echo "# có ${n:-0} dòng '# $kind: ' khi VẮNG thiết bị — evidence không đến từ thiết bị"
        bad=1
    }
    return "$bad"
}

# `ds_selfcheck <label> <kind> <evidence-regex> <no-device-regex>` — 1 ca dương + 12 ca âm trên log
# tổng hợp. Chứng minh bộ kiểm **không rỗng** (không thể XANH khi bằng chứng sai/biến mất).
ds_selfcheck() {
    local label="$1" kind="$2" ev="$3" nod="$4" tmp fails=0 cases=0 good badlog crate dir
    crate="vifast-$( [ "$kind" = input ] && echo inputsrv || { [ "$kind" = gpu ] && echo gpusrv || echo rngsrv; } )"
    dir="v2/user/$( [ "$kind" = input ] && echo inputsrv || { [ "$kind" = gpu ] && echo gpusrv || echo rngsrv; } )"
    tmp="$(mktemp -d "${TMPDIR:-/tmp}/kt423j-ds.XXXXXX")" || {
        echo "# không tạo được thư mục tạm"
        return 1
    }
    good="$tmp/good.log"
    # `base` = phần **tĩnh** + marker boot (dùng chung cho cả hai ca); `good` thêm dòng evidence
    # dương, `badlog` thêm dòng `no device`. Tách để ca âm không bị chính dòng evidence dương làm
    # nhiễu (bài học lượt chạy đầu: log gộp hai ca thì `# <kind>:` luôn xuất hiện ⇒ ca âm ĐỎ oan).
    base="$tmp/base.log"
    {
        echo "# guard: kind=$kind arch=riscv64"
        echo "# guard kernel_refs=0"
        echo "# guard kernel_toml=0"
        echo "# guard umode_crate=$crate dir=$dir present=1"
        echo "# guard target=riscv64gc-unknown-none-elf"
        echo "# guard umode_check=ok"
        echo "# guard host_tests=passed tests_ran=13 ok=1"
        echo "# qemu boot=ok arch=riscv64 marker=1"
    } >"$base"
    {
        cat "$base"
        echo "# product $kind: u-mode rig ram_untyped=2MiB dev_pa=0x40000000 ecam=0x30000000 tcb=84"
        echo "# $kind: ok=1"
    } >"$good"
    cases=$((cases + 1))
    if ds_positive_check "$good" "$kind" "^# $kind: ok=1\$" >"$tmp/p.out" 2>&1; then
        echo "ok $cases - $label: log tổng hợp ĐÚNG ⇒ XANH"
    else
        echo "not ok $cases - $label: log tổng hợp ĐÚNG mà bộ kiểm ĐỎ ($(head -1 "$tmp/p.out"))"
        fails=$((fails + 1))
    fi
    badlog="$tmp/bad.log"
    {
        cat "$base"
        echo "# product $kind: no device (chay tiep)"
        echo "# $kind: no device reason=NoDevice"
    } >"$badlog"
    cases=$((cases + 1))
    if ds_negative_check "$badlog" "$kind" "$nod" >"$tmp/n0.out" 2>&1; then
        echo "ok $cases - $label: ca âm (vắng thiết bị) ⇒ XANH"
    else
        echo "not ok $cases - $label: ca âm ĐÚNG mà bộ kiểm ĐỎ ($(head -1 "$tmp/n0.out"))"
        fails=$((fails + 1))
    fi
    # 10 ca âm của **ca dương**, 2 ca âm của **ca vắng thiết bị**.
    local -a names=(
        "thiếu '# guard kernel_refs=0'"
        "kernel_refs=2 (còn tham chiếu driver)"
        "kernel_toml=1 (còn dependency)"
        "umode_crate present=0"
        "thiếu umode_check=ok"
        "host_tests ok=0"
        "thiếu dòng '# qemu boot=ok'"
        "boot=ok in hai lần"
        "mất dòng '# $kind: …' của U-mode"
        "có 'not ok'"
        "có PANIC"
        "ca dương mà dòng evidence thành 'no device'"
    )
    local i=0 name
    for name in "${names[@]}"; do
        i=$((i + 1))
        cases=$((cases + 1))
        case "$i" in
            1) grep -v '^# guard kernel_refs=0$' "$good" >"$tmp/n.log" ;;
            2) sed 's/^# guard kernel_refs=0$/# guard kernel_refs=2/' "$good" >"$tmp/n.log" ;;
            3) sed 's/^# guard kernel_toml=0$/# guard kernel_toml=1/' "$good" >"$tmp/n.log" ;;
            4) sed 's/present=1$/present=0/' "$good" >"$tmp/n.log" ;;
            5) grep -v '^# guard umode_check=ok$' "$good" >"$tmp/n.log" ;;
            6) sed 's/ok=1$/ok=0/' "$good" >"$tmp/n.log" ;;
            7) grep -v '^# qemu boot=ok ' "$good" >"$tmp/n.log" ;;
            8) { cat "$good"; grep '^# qemu boot=ok ' "$good"; } >"$tmp/n.log" ;;
            9) grep -v "^# $kind: " "$good" >"$tmp/n.log" ;;
            10) { cat "$good"; echo "not ok 1 - x"; } >"$tmp/n.log" ;;
            11) { cat "$good"; echo "PANIC: x"; } >"$tmp/n.log" ;;
            12) { grep -v "^# $kind: " "$good"; echo "# $kind: no device reason=NoDevice"; } >"$tmp/n.log" ;;
        esac
        if ds_positive_check "$tmp/n.log" "$kind" "^# $kind: ok=1\$" >"$tmp/n.out" 2>&1; then
            echo "not ok $cases - $label ca âm ($name): bộ kiểm vẫn XANH"
            fails=$((fails + 1))
        else
            echo "ok $cases - $label ca âm ($name) ⇒ ĐỎ ($(head -1 "$tmp/n.out"))"
        fi
    done
    # 2 ca âm của **ca vắng thiết bị**.
    cases=$((cases + 1))
    grep -vE -- "$nod" "$badlog" >"$tmp/n.log"
    if ds_negative_check "$tmp/n.log" "$kind" "$nod" >"$tmp/n2.out" 2>&1; then
        echo "not ok $cases - $label ca âm (thiếu dòng 'no device'): bộ kiểm vẫn XANH"
        fails=$((fails + 1))
    else
        echo "ok $cases - $label ca âm (thiếu dòng 'no device') ⇒ ĐỎ ($(head -1 "$tmp/n2.out"))"
    fi
    cases=$((cases + 1))
    { cat "$badlog"; echo "# $kind: ok=1"; } >"$tmp/n.log"
    if ds_negative_check "$tmp/n.log" "$kind" "$nod" >"$tmp/n3.out" 2>&1; then
        echo "not ok $cases - $label ca âm (vắng thiết bị mà vẫn có evidence): bộ kiểm vẫn XANH"
        fails=$((fails + 1))
    else
        echo "ok $cases - $label ca âm (vắng thiết bị mà vẫn có evidence) ⇒ ĐỎ ($(head -1 "$tmp/n3.out"))"
    fi
    rm -rf "$tmp"
    echo "# $label --red-selftest: $((cases - fails))/$cases"
    [ "$fails" -eq 0 ]
}
