#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **KT-741** — `./bin/vifast scope`: phân loại thay đổi → bộ cổng **tối thiểu**, và in **bằng chứng
# tái dùng** bằng chứng `nightly` cũ (AGENTS §6.3) thay vì chạy lại vài giờ khi không chạm kernel.
#
# Vì sao có lệnh này: §6.3 nói "sửa chỉ tài liệu / crate ngoài bao đóng `kernel/` ⇒ giữ bằng chứng
# cũ; thiếu/không chắc ⇒ chạy lại". Câu "thiếu/không chắc" trong thực tế bị hiểu thành "chạy lại
# hết" ⇒ một commit docs cũng kéo `gate --fast` 28 phút + `nightly` 2 giờ. Lệnh này biến câu đó
# thành **phép đo**: liệt kê tệp đổi, phân lớp, và in `closure-diff=0` khi bao đóng kernel **không
# đổi một tệp nào** — đó là căn cứ để tái dùng bằng chứng, không phải nới luật nào.
#
# Nguồn sự thật của quyết định: `D2-342` (ma trận phạm vi, `bin/lib/scope-matrix.sh`),
# `D2-371` (commit chỉ chạm Headless UI Gateway lặp bằng T0/T1, gom T2 khi tích hợp), AGENTS §6.3
# (tái dùng bằng chứng theo danh tính `# build: … inputs=…`).
#
# Dùng:
#   ./bin/vifast scope                  # thay đổi **chưa commit** (diff HEAD + tệp mới)
#   ./bin/vifast scope --since <ref>    # khoảng commit <ref>..HEAD
#   ./bin/vifast scope --selftest       # 15 ca thuần hàm, không chạy cổng nào
#   ./bin/vifast scope --help
#
# Exit: 0 = in xong; 2 = dùng sai; 1 = selftest FAIL.
set -u
LC_ALL=C
export LC_ALL

SCOPE_SELFTEST_CASES_EXPECTED=15

# DM-08 lát song song (KT-752): nạp hàm tính hash con `kernel=` (tệp tiêu thụ; không đụng build-rev.sh).
if [ -n "${V2_ROOT:-}" ] && [ -f "${V2_ROOT:-}/test/boot/build-identity.sh" ]; then
    . "$V2_ROOT/test/boot/build-identity.sh"
fi

scope_usage() {
    cat <<'EOF'
dùng:
  ./bin/vifast scope [--since <ref>] [--quiet]   phân loại thay đổi → cổng tối thiểu
  ./bin/vifast scope --selftest                  15 ca thuần hàm (không git, không cổng)
  ./bin/vifast scope --help

Lớp tệp (do `D2-342` + `D2-371` quyết định, KHÔNG phải phán đoán của người chạy):
  kernel        kernel/ sim/ spec/ boot/ lib/ (trừ 4 crate UI) user/runtime/ user/rt/ Cargo*.toml
  gate-harness  bin/ test/ tools/ (trừ tools/vifast-uigw)
  ui-gateway    lib/vifast-ui-proto lib/vifast-gateway-core lib/vifast-gateway-hosted lib/vifast-ui-elm tools/vifast-uigw user/uigw
  user-image    user/ (phần còn lại — vào ảnh sản phẩm)
  docs          docs/ agent/ *.md
EOF
}

# ---------------------------------------------------------------- phân lớp
# `lib/` **trừ** bốn crate Headless UI Gateway: chúng là tầng trên, không nằm trong bao đóng kernel.
scope_class_of() { # <đường-dẫn-tương-đối> → lớp
    case "$1" in
        lib/vifast-ui-proto/* | lib/vifast-gateway-core/* | lib/vifast-gateway-hosted/* | \
            lib/vifast-ui-elm/* | tools/vifast-uigw/* | user/uigw/*)
            echo ui-gateway ;;
        docs/* | agent/* | *.md) echo docs ;;
        bin/* | test/* | tools/*) echo gate-harness ;;
        kernel/* | sim/* | spec/* | boot/* | lib/* | user/runtime/* | user/rt/* | \
            Cargo.toml | Cargo.lock | rust-toolchain.toml | kernel/rust-toolchain.toml | deny.toml)
            echo kernel ;;
        user/*) echo user-image ;;
        '') : ;;
        *) echo other ;;
    esac
}

# Bao đóng mà `nightly --core` (L1-full + Miri + đột biến) thực sự đo. Giữ khớp
# `bin/lib/steps_nightly.sh`; lệch ⇒ bằng chứng nightly cũ không còn suy ra được.
scope_is_kernel_closure() {
    case "$1" in
        lib/vifast-ui-proto/* | lib/vifast-gateway-core/* | lib/vifast-gateway-hosted/* | \
            lib/vifast-ui-elm/*)
            return 1 ;;
        kernel/* | sim/* | spec/* | boot/* | lib/* | user/runtime/* | user/rt/* | \
            Cargo.toml | Cargo.lock | rust-toolchain.toml | kernel/rust-toolchain.toml | \
            deny.toml | tools/l1-tier.sh)
            return 0 ;;
        *) return 1 ;;
    esac
}

# ---------------------------------------------------------------- quyết định
# Vào: danh sách lớp (mỗi dòng một lớp). Ra: ba dòng `T2=…`, `NIGHTLY=…`, `CMDS=…`.
scope_decide() {
    local has_kernel=0 has_gate=0 has_user=0 has_ui=0 has_docs=0 has_other=0 c
    while IFS= read -r c; do
        case "$c" in
            kernel) has_kernel=1 ;;
            gate-harness) has_gate=1 ;;
            user-image) has_user=1 ;;
            ui-gateway) has_ui=1 ;;
            docs) has_docs=1 ;;
            *) has_other=1 ;;
        esac
    done

    if [ "$has_kernel" -eq 1 ]; then
        echo "T2=required	bao đóng kernel đổi ⇒ AGENTS §6.1 bắt buộc T2"
        echo "NIGHTLY=required	lượt nightly cũ đo kernel khác ⇒ phải chạy lại (AGENTS §6.3)"
        echo "CMDS=./bin/vifast check; ./bin/vifast gate --fast --no-cache; ./bin/vifast nightly --core"
        return 0
    fi
    if [ "$has_gate" -eq 1 ]; then
        echo "T2=required	cổng/harness đổi ⇒ chạy T2 no-cache trước bàn giao (D2-342)"
        echo "NIGHTLY=reuse-ok	bao đóng kernel 0 tệp đổi ⇒ bằng chứng nightly cũ còn hiệu lực"
        echo "CMDS=./bin/vifast check; ./bin/vifast gate --fast --no-cache"
        return 0
    fi
    if [ "$has_user" -eq 1 ]; then
        echo "T2=required	chương trình U-mode đổi ⇒ ảnh sản phẩm đổi, ma trận QEMU phải chạy lại"
        echo "NIGHTLY=reuse-ok	bao đóng kernel 0 tệp đổi"
        echo "CMDS=./bin/vifast t0; ./bin/vifast check; ./bin/vifast gate --fast --no-cache"
        return 0
    fi
    if [ "$has_ui" -eq 1 ]; then
        echo "T2=batched	D2-371: chỉ tầng Headless UI Gateway ⇒ lặp bằng T0/T1, gom T2 theo đợt tích hợp"
        echo "NIGHTLY=reuse-ok	bao đóng kernel 0 tệp đổi"
        echo "CMDS=./bin/vifast t0; cargo test -p vifast-uigw; ./bin/vifast check"
        return 0
    fi
    if [ "$has_docs" -eq 1 ] && [ "$has_other" -eq 0 ]; then
        echo "T2=not-required	chỉ tài liệu ⇒ AGENTS §6.3 giữ bằng chứng cũ"
        echo "NIGHTLY=reuse-ok	bao đóng kernel 0 tệp đổi"
        echo "CMDS=./bin/vifast check; ./bin/vifast-agentctl lint --strict-state"
        return 0
    fi
    echo "T2=required	có tệp ngoài bảng phân lớp ⇒ fail-closed, coi như chạm cổng (D2-342)"
    echo "NIGHTLY=reuse-ok	xác nhận bằng closure-diff bên dưới"
    echo "CMDS=./bin/vifast check; ./bin/vifast gate --fast --no-cache"
}

# ---------------------------------------------------------------- đọc diff
scope_base_files() { # <chế-độ: worktree|since> <ref>
    local mode="$1" ref="$2"
    if [ "$mode" = "since" ]; then
        git -C "$SCOPE_ROOT" diff --name-only "$ref..HEAD" --
    else
        git -C "$SCOPE_ROOT" diff --name-only HEAD --
        git -C "$SCOPE_ROOT" ls-files --others --exclude-standard
    fi
}

do_scope() {
    local since="" quiet=0 mode="worktree" ref="HEAD"
    while [ $# -gt 0 ]; do
        case "$1" in
            --since)
                [ $# -ge 2 ] || { echo "scope: --since cần <ref>" >&2; exit 2; }
                since="$2"
                shift 2
                ;;
            --quiet)
                quiet=1
                shift
                ;;
            --help | -h)
                scope_usage
                return 0
                ;;
            --selftest)
                scope_selftest
                return $?
                ;;
            *)
                echo "scope: cờ không biết: $1 (nhận --since <ref> | --quiet | --selftest | --help)" >&2
                exit 2
                ;;
        esac
    done
    SCOPE_ROOT="$(git rev-parse --show-toplevel 2>/dev/null)" || {
        echo "scope: không ở trong git repo" >&2
        exit 2
    }
    if [ -n "$since" ]; then
        git -C "$SCOPE_ROOT" rev-parse --verify --quiet "$since^{commit}" >/dev/null || {
            echo "scope: ref không tồn tại: $since" >&2
            exit 2
        }
        mode="since"
        ref="$since"
    fi

    local files classes closure_diff n_files n_closure
    files="$(scope_base_files "$mode" "$ref")"
    if [ -z "$files" ]; then
        echo "# scope: base=$ref mode=$mode files=0"
        echo "# scope: T2=not-required	không có thay đổi nào"
        echo "# scope: NIGHTLY=reuse-ok	bao đóng kernel 0 tệp đổi"
        return 0
    fi
    classes="$(printf '%s\n' "$files" | while IFS= read -r f; do scope_class_of "$f"; done)"
    closure_diff="$(printf '%s\n' "$files" | while IFS= read -r f; do
        scope_is_kernel_closure "$f" && echo "$f"
    done)"
    n_files="$(printf '%s\n' "$files" | grep -c . || true)"
    n_closure="$(printf '%s\n' "$closure_diff" | grep -c . || true)"

    echo "# scope: base=$ref mode=$mode files=$n_files"
    if [ "$quiet" -eq 0 ]; then
        printf '%s\n' "$classes" | sort | uniq -c | while read -r n c; do
            echo "# scope: class=$c files=$n"
        done
    fi
    echo "# scope: closure-diff files=$n_closure (bao đóng nightly: kernel/ sim/ spec/ boot/ lib/ trừ 4 crate UI, user/runtime, user/rt, Cargo*, toolchain)"
    # DM-08 lát song song (KT-752): in hash con kernel= của HEAD (và của mốc --since khi có) để việc
    # tái dùng nightly đọc được bằng máy; không đổi luật §6.3 hiện hành, không sửa build-rev.sh.
    if [ -n "${V2_ROOT:-}" ] && [ -f "$V2_ROOT/test/boot/build-identity.sh" ] && vbrev_kernel_inputs_calc "$SCOPE_ROOT" >/dev/null 2>&1; then
        echo "# scope: kernel-inputs(HEAD)=$VBREV_KERNEL_SHORT"
    fi
    if [ "$n_closure" -ne 0 ]; then
        printf '%s\n' "$closure_diff" | head -8 | while IFS= read -r f; do
            echo "# scope: closure-file $f"
        done
    fi

    local plan t2 nightly cmds
    plan="$(printf '%s\n' "$classes" | scope_decide)"
    t2="$(printf '%s\n' "$plan" | sed -n 's/^T2=//p')"
    nightly="$(printf '%s\n' "$plan" | sed -n 's/^NIGHTLY=//p')"
    cmds="$(printf '%s\n' "$plan" | sed -n 's/^CMDS=//p')"
    # Bao đóng kernel đổi ⇒ dù bảng nói "reuse-ok" cũng KHÔNG được tái dùng.
    case "$nightly" in
        reuse-ok*)
            if [ "$n_closure" -ne 0 ]; then
                nightly="required	bao đóng kernel đổi $n_closure tệp ⇒ KHÔNG tái dùng được"
            fi
            ;;
    esac
    echo "# scope: T2=$t2"
    echo "# scope: NIGHTLY=$nightly"
    printf '%s\n' "# scope: min-commands:" 
    printf '%s' "$cmds" | tr ';' '\n' | sed 's/^ *//; s/ *$//' | while IFS= read -r c; do
        [ -n "$c" ] && echo "  $c"
    done
    return 0
}

# ---------------------------------------------------------------- selftest
scope_selftest() {
    local cases=0 fail=0
    scope_case() { # <mô tả> <got> <want>
        cases=$((cases + 1))
        if [ "$2" = "$3" ]; then
            echo "# ok $cases - $1"
        else
            echo "not ok $cases - $1: got '$2' want '$3'"
            fail=$((fail + 1))
        fi
    }
    scope_case "lib/ UI là ui-gateway" "$(scope_class_of lib/vifast-ui-proto/src/msg.rs)" ui-gateway
    scope_case "lib/ UI elm là ui-gateway" "$(scope_class_of lib/vifast-ui-elm/src/diff.rs)" ui-gateway
    scope_case "lib/ UI hosted là ui-gateway" "$(scope_class_of lib/vifast-gateway-hosted/src/demo.rs)" ui-gateway
    scope_case "lib/ khác là kernel" "$(scope_class_of lib/vifast-sync/src/lib.rs)" kernel
    scope_case "tools/vifast-uigw là ui-gateway" "$(scope_class_of tools/vifast-uigw/src/main.rs)" ui-gateway
    scope_case "test/ là gate-harness" "$(scope_class_of test/boot/spawn.sh)" gate-harness
    scope_case "agent/ là docs" "$(scope_class_of agent/STATE.md)" docs
    scope_case "user/programs là user-image" "$(scope_class_of user/programs/shell.rs)" user-image
    scope_case "nightly closure trừ crate UI" \
        "$(scope_is_kernel_closure lib/vifast-gateway-core/src/gateway.rs && echo in || echo out)" out
    scope_case "nightly closure trừ SDK elm" \
        "$(scope_is_kernel_closure lib/vifast-ui-elm/src/diff.rs && echo in || echo out)" out
    scope_case "nightly closure trừ crate hosted" \
        "$(scope_is_kernel_closure lib/vifast-gateway-hosted/src/demo.rs && echo in || echo out)" out
    scope_case "nightly closure gồm kernel/" \
        "$(scope_is_kernel_closure kernel/vifast-core/src/lib.rs && echo in || echo out)" in
    # Quyết định: docs-only + ui-only không đòi T2 ngay, kernel đòi cả hai.
    scope_case "docs-only ⇒ T2 không bắt buộc" \
        "$(printf 'docs\n' | scope_decide | sed -n 's/^T2=//p' | cut -f1)" not-required
    scope_case "kernel ⇒ nightly bắt buộc" \
        "$(printf 'kernel\n' | scope_decide | sed -n 's/^NIGHTLY=//p' | cut -f1)" required
    scope_case "ui-gateway ⇒ T2 gom đợt" \
        "$(printf 'ui-gateway\n' | scope_decide | sed -n 's/^T2=//p' | cut -f1)" batched

    if [ "$cases" -ne "$SCOPE_SELFTEST_CASES_EXPECTED" ]; then
        echo "scope-selftest: LỖI đăng ký $cases ca, kỳ vọng $SCOPE_SELFTEST_CASES_EXPECTED" >&2
        return 1
    fi
    if [ "$fail" -ne 0 ]; then
        echo "scope-selftest: FAIL ($fail/$cases)" >&2
        return 1
    fi
    echo "scope-selftest: PASS ($cases/$cases)"
    return 0
}
