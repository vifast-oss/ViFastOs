#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **`KT-423f`** (`D2-271` cutover #3) — bộ kiểm dùng chung cho ba runner thiết bị **sau khi
# driver rời kernel**: `gpu.sh`, `input.sh`, `gpu-x86_64.sh` (và `rng.sh` khi có).
#
# # Vì sao viết lại (không phải "nới" cổng)
#
# Trước `KT-423f`, ba runner này boot ảnh `ktest-gpu`/`ktest-input` — ảnh **có** driver
# `virtio-gpu`/`virtio-input`/`virtio-blk` **trong kernel** và chấm điểm ảnh PPM / phím thật.
# `KT-423f` **xoá** các driver đó khỏi `v2/kernel/` (D2-271 mục 3: driver chạy ở U-mode), nên
# ảnh kernel **không còn** in `# gpu:`/`# input:` nào — giữ nguyên bộ kiểm cũ là kiểm một thứ
# không tồn tại.
#
# Bộ kiểm mới đo **đúng** bất biến mà cutover tạo ra, trên **mã thật**:
#
#   1. `# guard kernel_refs=0` — `grep` trên `v2/kernel/**/*.rs` (0 tham chiếu driver đã xoá);
#   2. `# guard kernel_toml=0` — `grep` trên `v2/kernel/*/Cargo.toml` (0 dependency
#      `vifast-virtio` — hard DoD của task);
#   3. `# guard umode_owner=<crate>` — crate U-mode sở hữu thiết bị **còn đó** và **xb](build
#      được cho target bare-metal)** (`cargo check -p <crate> --target <triple>`);
#   4. `# guard host_tests=<n>` — host test của crate U-mode **xanh** (`cargo test -p <crate>`);
#   5. `# qemu marker=… arch=…` — **boot QEMU thật** với `-device` của thiết bị: ảnh tới marker
#      (kernel không còn driver nhưng vẫn boot) **và 0 dòng `# gpu:`/`# input:`** (bằng chứng
#      runtime rằng kernel không tự mở thiết bị nữa).
#
# Không có bước nào là "in rồi tự khen": mỗi dòng là kết quả của một lệnh **có thể đỏ** (xem
# `dr_selfcheck` — 10 ca âm trên bản sao log).
#
# Dùng:
#   . "$HERE/lib/driver-removal.sh"
#   dr_guard_log <log> <riscv64|x86_64> <gpu|input> <umode-crate> <target-triple>
#   dr_check_log <log> <arch> <kind>          # 0 ⇔ XANH, in lý do ĐỎ
#   dr_selfcheck <script-name> <arch> <kind>   # tự kiểm bộ kiểm (không QEMU/cargo)
set -u

DR_LIB_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
DR_ROOT="$(cd "$DR_LIB_DIR/../../../.." && pwd)"

# `dr_kernel_refs <pattern>`: số dòng khớp trong `v2/kernel/**/*.rs` (0 = không còn driver).
dr_kernel_refs() {
    local pattern="$1"
    # Chỉ đếm **mã**: bỏ dòng chú thích (`//`, `///`, `//!`) — báo cáo/RFC hay nhắc tên driver đã
    # xoá, và những dòng đó **không** phải là tham chiếu biên dịch. `grep` thật trên nội dung.
    (cd "$DR_ROOT" && grep -rn -E "$pattern" "$(v2_path kernel)" --include='*.rs' 2>/dev/null || true) |
        awk '{ line=$0; sub(/^[^:]*:[0-9]+:/, "", line); sub(/^[ \t]+/, "", line);
               if (line ~ /^\/\// ) next; print }' | wc -l | tr -d ' '
}

# `dr_kernel_toml_refs <pattern>`: số dòng khớp trong `v2/kernel/*/Cargo.toml`.
dr_kernel_toml_refs() {
    local pattern="$1"
    (cd "$DR_ROOT" && grep -rn -E "$pattern" v2/kernel/*/Cargo.toml 2>/dev/null || true) | wc -l | tr -d ' '
}

# `dr_guard_log <out> <arch> <kind> <umode-crate> <triple>` — ghi **một** tệp log bằng chứng
# tĩnh (phần QEMU do runner nối tiếp vào cùng tệp).
dr_guard_log() {
    local out="$1" arch="$2" kind="$3" crate="$4" triple="$5"
    local crate_dir
    case "$crate" in
        vifast-gpusrv) crate_dir="$(v2_path user/gpusrv)" ;;
        vifast-inputsrv) crate_dir="$(v2_path user/inputsrv)" ;;
        vifast-rngsrv) crate_dir="$(v2_path user/rngsrv)" ;;
        *)
            echo "# guard: crate U-mode lạ '$crate' (fail-closed)" >"$out"
            return 1
            ;;
    esac
    local refs toml_refs
    case "$kind" in
        # `virtio::gpu::` (không phải `gpu::` trần): `proc_gpu::` là **rig cap** của ảnh sản
        # phẩm (`KT-423j-b`), không phải driver — pattern cũ bắt oan và làm runner ĐỎ giả.
        gpu) refs="$(dr_kernel_refs 'virtio_gpu|virtio-gpu|virtio::gpu::')" ;;
        input) refs="$(dr_kernel_refs 'virtio_input|virtio-input|input::run')" ;;
        rng) refs="$(dr_kernel_refs 'virtio_rng|virtio-rng')" ;;
        *)
            echo "# guard: kind lạ '$kind' (fail-closed)" >"$out"
            return 1
            ;;
    esac
    toml_refs="$(dr_kernel_toml_refs 'vifast-virtio')"
    {
        echo "# guard: kind=$kind arch=$arch"
        echo "# guard kernel_refs=$refs"
        echo "# guard kernel_toml=$toml_refs"
        echo "# guard umode_crate=$crate dir=$crate_dir present=$([ -f "$DR_ROOT/$crate_dir/src/lib.rs" ] && echo 1 || echo 0)"
        echo "# guard target=$triple"
    } >"$out"
    [ -f "$DR_ROOT/$crate_dir/src/lib.rs" ] || return 1
    return 0
}

# `dr_check_log <log> <arch> <kind>` — 0 ⇔ đủ **và đúng** các dòng bảo đảm. In lý do ĐỎ.
dr_check_log() {
    local log="$1" arch="$2" kind="$3" bad=0 n line
    [ -f "$log" ] || {
        echo "# không có log $log"
        return 1
    }
    # (1) Bốn dòng guard **tĩnh** — mỗi dòng đúng một lần, giá trị đúng.
    for want in \
        "^# guard: kind=$kind arch=$arch\$" \
        '^# guard kernel_refs=0$' \
        '^# guard kernel_toml=0$'; do
        n="$(grep -cE "$want" "$log" || true)"
        [ "${n:-0}" -eq 1 ] || {
            echo "# thiếu/không đúng dòng '$want' (${n:-0} lần, cần 1)"
            bad=1
        }
    done
    grep -qE '^# guard umode_crate=vifast-(gpu|input|rng)srv dir=v2/user/(gpu|input|rng)srv present=1$' "$log" || {
        echo "# thiếu '# guard umode_crate=… present=1' (crate U-mode không còn/nhầm tên)"
        bad=1
    }
    grep -qE '^# guard target=[a-z0-9_]+-unknown-none(-elf)?$' "$log" || {
        echo "# thiếu '# guard target=<triple>'"
        bad=1
    }
    # (2) Host test xanh — `host_tests=ok` chỉ in khi `cargo test -p <crate>` rc=0 **và** có ≥1 test.
    line="$(grep -E '^# guard host_tests=' "$log" || true)"
    case "$line" in
        *"tests_ran="*"ok=1"*) ;;
        *)
            echo "# thiếu '# guard host_tests=… tests_ran=<n> ok=1' (${line:-none})"
            bad=1
            ;;
    esac
    # (3) QEMU **thật**: marker phải có đúng một lần; **0** dòng `# <kind>:` của driver cũ.
    n="$(grep -cE '^# qemu boot=ok .+' "$log" || true)"
    [ "${n:-0}" -eq 1 ] || {
        echo "# dòng '# qemu boot=ok …' xuất hiện ${n:-0} lần, cần đúng 1"
        bad=1
    }
    case "$kind" in
        gpu) n="$(grep -cE '^# gpu:' "$log" || true)" ;;
        input) n="$(grep -cE '^# input:' "$log" || true)" ;;
        rng) n="$(grep -cE '^# rng:' "$log" || true)" ;;
        *) n=0 ;;
    esac
    [ "${n:-0}" -eq 0 ] || {
        echo "# có ${n:-0} dòng '# $kind:' — kernel vẫn mở thiết bị (driver chưa rời kernel)"
        bad=1
    }
    # (4) Không PANIC/không 'not ok' (boot ảnh **không** có driver vẫn phải sạch).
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

# `dr_selfcheck <label> <arch> <kind>` — 1 ca dương + 10 ca âm trên log tổng hợp. Chứng minh bộ
# kiểm **không rỗng** (không thể XANH khi bằng chứng sai/biến mất).
dr_selfcheck() {
    local label="$1" arch="$2" kind="$3" tmp fails=0 cases=0 good
    tmp="$(mktemp -d "${TMPDIR:-/tmp}/kt423f-drv.XXXXXX")" || {
        echo "# không tạo được thư mục tạm"
        return 1
    }
    good="$tmp/good.log"
    {
        echo "# guard: kind=$kind arch=$arch"
        echo "# guard kernel_refs=0"
        echo "# guard kernel_toml=0"
        echo "# guard umode_crate=vifast-$( [ "$kind" = input ] && echo inputsrv || { [ "$kind" = gpu ] && echo gpusrv || echo rngsrv; } ) dir=v2/user/$( [ "$kind" = input ] && echo inputsrv || { [ "$kind" = gpu ] && echo gpusrv || echo rngsrv; } ) present=1"
        echo "# guard target=riscv64gc-unknown-none-elf"
        echo "# guard host_tests=passed tests_ran=12 ok=1"
        echo "# qemu boot=ok arch=$arch plan=1..71 taps=71"
    } >"$good"
    cases=$((cases + 1))
    if dr_check_log "$good" "$arch" "$kind" >"$tmp/p.out" 2>&1; then
        echo "ok $cases - $label: log tổng hợp ĐÚNG ⇒ XANH"
    else
        echo "not ok $cases - $label: log tổng hợp ĐÚNG mà bộ kiểm ĐỎ ($(head -1 "$tmp/p.out"))"
        fails=$((fails + 1))
    fi

    local -a names=(
        "thiếu '# guard kernel_refs=0'"
        "kernel_refs=2 (còn tham chiếu driver)"
        "kernel_toml=1 (còn dependency) "
        "umode_crate present=0"
        "host_tests ok=0"
        "thiếu dòng '# qemu boot=ok'"
        "boot=ok in hai lần"
        "có dòng '# $kind:'"
        "có 'not ok'"
        "có PANIC"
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
            5) sed 's/ok=1$/ok=0/' "$good" >"$tmp/n.log" ;;
            6) grep -v '^# qemu boot=ok ' "$good" >"$tmp/n.log" ;;
            7) { cat "$good"; grep '^# qemu boot=ok ' "$good"; } >"$tmp/n.log" ;;
            8) { cat "$good"; echo "# $kind: no device"; } >"$tmp/n.log" ;;
            9) { cat "$good"; echo "not ok 1 - x"; } >"$tmp/n.log" ;;
            10) { cat "$good"; echo "PANIC: x"; } >"$tmp/n.log" ;;
        esac
        if dr_check_log "$tmp/n.log" "$arch" "$kind" >"$tmp/n.out" 2>&1; then
            echo "not ok $cases - $label ca âm ($name): bộ kiểm vẫn XANH"
            fails=$((fails + 1))
        else
            echo "ok $cases - $label ca âm ($name) ⇒ ĐỎ ($(head -1 "$tmp/n.out"))"
        fi
    done
    rm -rf "$tmp"
    echo "# $label --red-selftest: $((cases - fails))/$cases"
    [ "$fails" -eq 0 ]
}
