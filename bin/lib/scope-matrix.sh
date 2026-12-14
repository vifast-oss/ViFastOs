#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# KT-690 (`D2-342`) — **ma trận kiểm theo phạm vi**, máy đọc được.
#
# Một nguồn sự thật duy nhất cho bảng "phạm vi thay đổi → bộ lệnh tối thiểu" đã ban hành trong
# `agent/DECISIONS.md` (`D2-342`). Tài liệu `docs/guides/scope-matrix.md` chỉ **in lại** bảng;
# muốn đổi một hàng thì sửa **tệp này**, không sửa tài liệu.
#
# Vì sao có tệp này: ma trận trong quyết định là văn xuôi — không ai kiểm được nó có bị bỏ hàng,
# bỏ lệnh, hay gọi một binary không tồn tại. Script này giữ bảng dưới dạng TSV ổn định, cung cấp
# API cho agent/cổng, và tự kiểm bằng `--selftest` (bước 97 của `./bin/vifast check`).
#
# Dùng:
#   bash bin/lib/scope-matrix.sh --list              # bảng TSV: scope<TAB>tối thiểu<TAB>ghi chú
#   bash bin/lib/scope-matrix.sh --scope <tên>       # các lệnh tối thiểu, mỗi dòng một lệnh
#   bash bin/lib/scope-matrix.sh --selftest          # 11 ca, không chạy lệnh nặng
#   bash bin/lib/scope-matrix.sh --help
#
# Exit: 0 = xanh; 1 = selftest FAIL (hoặc lỗi nội bộ); 2 = dùng sai (tham số/`--scope` lạ).
#
# Bất biến:
#   * Đúng **chín** hàng của `D2-342`, đúng thứ tự, không tự thêm/bớt.
#   * Mọi hàng có đủ ba trường; mọi lệnh không rỗng.
#   * Token đầu của mọi lệnh phải phân giải được (`./bin/...` có thật, `cargo`/`bash`/
#     `python3.12` có trên PATH hoặc ở đường dẫn chuẩn) — `--selftest` fail-closed nếu không.
#   * `--selftest` **không** chạy lệnh nào trong bảng (không cargo, không QEMU, không test);
#     chỉ đọc bảng, gọi `--list`/`--scope` và `command -v`.
set -u
LC_ALL=C
export LC_ALL

SELFTEST_CASES_EXPECTED=11
SCOPE_COUNT=9
SCOPES="docs host-tooling runner-message runner-expect kbin core plat-mmu-pci-sched boot-linker-toolchain spec"

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$HERE/../.." && pwd)"

usage() {
    cat <<'EOF'
scope-matrix — ma trận kiểm theo phạm vi (KT-690, D2-342)

Dùng:
  bash bin/lib/scope-matrix.sh --list            in bảng TSV (scope, tối thiểu, ghi chú)
  bash bin/lib/scope-matrix.sh --scope <tên>     in các lệnh tối thiểu, mỗi dòng một lệnh
  bash bin/lib/scope-matrix.sh --selftest        tự kiểm 11 ca, không chạy lệnh nặng
  bash bin/lib/scope-matrix.sh --help            trợ giúp này

Phạm vi hợp lệ:
  docs host-tooling runner-message runner-expect kbin core plat-mmu-pci-sched
  boot-linker-toolchain spec

Exit: 0 = xanh; 1 = selftest FAIL; 2 = dùng sai (tham số/`--scope` lạ).
Nguồn: agent/DECISIONS.md mục D2-342. Sửa bảng ⇒ sửa tệp này, không sửa tài liệu.
EOF
}

die_usage() {
    echo "scope-matrix: $*" >&2
    echo "scope-matrix: dùng --help để xem cách dùng" >&2
    exit 2
}

# ---------------------------------------------------------------------------
# Bảng — **một** nơi định nghĩa. Cột 2 phân tách lệnh bằng '; '.
# Thứ tự hàng đúng `D2-342` (không tự thêm/bớt).
# ---------------------------------------------------------------------------
table_rows() {
    printf '%s\t%s\t%s\n' \
        'docs' \
        './bin/vifast-agentctl lint --strict-state; python3.12 tools/verify-numbers.py; ./bin/vifast check' \
        'T0 sổ sách + bước tài liệu của check; giữ bằng chứng cũ (AGENTS §6.3) và ghi lý do'
    printf '%s\t%s\t%s\n' \
        'host-tooling' \
        'bash <công-cụ> --selftest; ./bin/vifast check; ./bin/vifast gate --dev; ./bin/vifast gate --fast --no-cache' \
        'T1 chỉ khi chạm wiring cổng; T2 trước bàn giao; ca âm bắt buộc cho checker mới'
    printf '%s\t%s\t%s\n' \
        'runner-message' \
        'bash -n test/boot/<runner>.sh; bash test/boot/<runner>.sh; ./bin/vifast check; ./bin/vifast gate --fast --no-cache' \
        'Chỉ sửa thông điệp/chú thích, không đổi EXPECT_*/TAP; runner hẹp 1 boot; T2 trước bàn giao'
    printf '%s\t%s\t%s\n' \
        'runner-expect' \
        'bash test/boot/<runner>.sh; ./bin/vifast gate --fast --no-cache' \
        'Đổi kỳ vọng/runner mới: runner hẹp + ca âm fail-closed; T2 no-cache (gpu.sh: 5 lần boot ⇒ chạy `bash test/boot/gpu.sh` rồi T2)'
    printf '%s\t%s\t%s\n' \
        'kbin' \
        'cargo build -p vifast-kbin-<biến-thể> --target <arch>; ./bin/vifast check; ./bin/vifast gate --dev; ./bin/vifast gate --fast --no-cache' \
        'Chỉ cfg/clippy/chú thích, không đổi luồng; ma trận clippy phải phủ biến thể vừa chạm; T2 khi hợp nhất'
    printf '%s\t%s\t%s\n' \
        'core' \
        'cargo test -p vifast-core; ./bin/vifast check; ./bin/vifast gate --fast --no-cache' \
        'Không đổi ABI/layout; thêm bash tools/l1-tier.sh --tier smoke nếu chạm lập lịch/vòng đời'
    printf '%s\t%s\t%s\n' \
        'plat-mmu-pci-sched' \
        'cargo test -p <crate-plat> --target <arch>; ./bin/vifast check; ./bin/vifast gate --fast --no-cache' \
        'Test hẹp đúng arch; T2 no-cache buộc ngay (AGENTS §6.1); Mức D-Core nếu là mốc batch'
    printf '%s\t%s\t%s\n' \
        'boot-linker-toolchain' \
        'bash tools/repro-build.sh; bash test/boot/build-rev.sh --selftest; ./bin/vifast gate --fast --no-cache; ./bin/vifast nightly --all' \
        'Đổi inputs= ⇒ mọi sha ảnh đổi; không tuyên bố "0 byte"; T2 no-cache + Mức D đầy đủ'
    printf '%s\t%s\t%s\n' \
        'spec' \
        './bin/vifast check' \
        'Cấm thay đổi ngoài cửa sổ được Agent 0 duyệt (§4.1); D2-342 ghi "—", check là lệnh canh tối thiểu'
}

list_table() {
    printf 'scope\ttối thiểu bắt buộc\tghi chú\n'
    table_rows
}

# In cột 2 của một hàng (rỗng nếu không có hàng).
row_commands() {
    table_rows | awk -F'\t' -v s="$1" '$1 == s { print $2; found = 1 } END { exit(found ? 0 : 1) }'
}

known_scope() {
    table_rows | awk -F'\t' -v s="$1" '$1 == s { found = 1 } END { exit(found ? 0 : 1) }'
}

trim() {
    local s="$1"
    s="${s#"${s%%[![:space:]]*}"}"
    s="${s%"${s##*[![:space:]]}"}"
    printf '%s' "$s"
}

# In từng lệnh của một phạm vi, mỗi dòng một lệnh (đã cắt khoảng trắng).
commands_of() {
    local scope="$1" cmds rest c
    cmds="$(row_commands "$scope")" || return 1
    rest="$cmds"
    while [ -n "$rest" ]; do
        c="${rest%%;*}"
        if [ "$c" = "$rest" ]; then
            rest=""
        else
            rest="${rest#*;}"
        fi
        c="$(trim "$c")"
        [ -n "$c" ] && printf '%s\n' "$c"
    done
    return 0
}

# Token đầu của lệnh có phân giải được không.
resolve_bin() {
    local b="$1"
    case "$b" in
        ./*)
            b="${b#./}"
            [ -x "$ROOT/$b" ]
            ;;
        bin/* | tools/* | test/*)
            [ -x "$ROOT/$b" ]
            ;;
        *)
            if command -v "$b" >/dev/null 2>&1; then
                return 0
            fi
            if [ "$b" = "cargo" ]; then
                [ -x "$HOME/.cargo/bin/cargo" ] ||
                    [ -x "/usr/local/cargo/bin/cargo" ] ||
                    [ -x "/opt/homebrew/bin/cargo" ]
                return $?
            fi
            return 1
            ;;
    esac
}

# ---------------------------------------------------------------------------
# Tự kiểm — 11 ca, không chạy lệnh nặng.
# ---------------------------------------------------------------------------
selftest() {
    local fails=0 ca=0
    kiem() { # <mô tả> <thực> <mong>
        ca=$((ca + 1))
        if [ "$2" = "$3" ]; then
            echo "  ok   $1: $2"
        else
            echo "  FAIL $1: nhận '$2', mong '$3'" >&2
            fails=$((fails + 1))
        fi
    }

    echo "== nhóm 1: hình dạng bảng =="
    kiem "số hàng" "$(table_rows | awk 'END { print NR }')" "$SCOPE_COUNT"
    kiem "mọi hàng đủ 3 trường" \
        "$(table_rows | awk -F'\t' 'NF != 3 { n++ } END { print n + 0 }')" "0"
    kiem "tên + thứ tự scope đúng D2-342" \
        "$(table_rows | awk -F'\t' '{ printf "%s%s", sep, $1; sep = " " }')" "$SCOPES"
    kiem "không trùng scope" \
        "$(table_rows | awk -F'\t' '{ c[$1]++ } END { n = 0; for (k in c) if (c[k] > 1) n++; print n }')" "0"

    echo "== nhóm 2: lệnh =="
    kiem "mọi lệnh không rỗng" "$(table_rows | awk -F'\t' '
        {
            if ($2 ~ /^[[:space:]]*$/) { n++; next }
            k = split($2, a, ";")
            for (i = 1; i <= k; i++) if (a[i] ~ /^[[:space:]]*$/) n++
        }
        END { print n + 0 }')" "0"

    local unresolved=0 scope cmds note rest c bin
    while IFS=$'\t' read -r scope cmds note; do
        [ -n "${scope:-}" ] || continue
        rest="$cmds"
        while [ -n "$rest" ]; do
            c="${rest%%;*}"
            if [ "$c" = "$rest" ]; then
                rest=""
            else
                rest="${rest#*;}"
            fi
            c="$(trim "$c")"
            [ -n "$c" ] || continue
            bin="${c%% *}"
            if ! resolve_bin "$bin"; then
                unresolved=$((unresolved + 1))
                echo "  FAIL binary không phân giải được: $bin (hàng $scope)" >&2
            fi
        done
    done <<EOF
$(table_rows)
EOF
    kiem "mọi binary tham chiếu tồn tại" "$unresolved" "0"

    echo "== nhóm 3: API =="
    kiem "list TSV khớp bảng" \
        "$([ "$("$0" --list)" = "$(list_table)" ] && echo khớp || echo lệch)" "khớp"
    kiem "scope hợp lệ trả đúng lệnh" \
        "$([ "$("$0" --scope core)" = "$(commands_of core)" ] && echo khớp || echo lệch)" "khớp"

    local out rc kq
    out="$("$0" --scope khong-co 2>&1)"
    rc=$?
    kq="bad"
    if [ "$rc" -eq 2 ]; then
        case "$out" in
            *khong-co*) kq="ok" ;;
        esac
    fi
    kiem "scope lạ: exit 2 + tên lỗi" "$kq" "ok"

    set +u
    out="$("$0" --scope 2>&1)"
    rc=$?
    set -u
    kiem "scope thiếu tham số: exit 2" "$rc" "2"

    out="$("$0" 2>&1)"
    rc=$?
    kiem "không tham số: exit 2" "$rc" "2"

    echo
    if [ "$ca" -ne "$SELFTEST_CASES_EXPECTED" ]; then
        echo "scope-matrix --selftest: số ca $ca != SELFTEST_CASES_EXPECTED $SELFTEST_CASES_EXPECTED" >&2
        fails=$((fails + 1))
    fi
    if [ "$fails" -eq 0 ]; then
        echo "scope-matrix --selftest: PASS ($ca/$SELFTEST_CASES_EXPECTED)"
        return 0
    fi
    echo "scope-matrix --selftest: FAIL ($fails lỗi / $ca ca)" >&2
    return 1
}

# ---------------------------------------------------------------------------
# Tham số
# ---------------------------------------------------------------------------
[ $# -gt 0 ] || die_usage "cần tham số (--list | --scope <tên> | --selftest | --help)"

case "$1" in
    --list)
        [ $# -eq 1 ] || die_usage "--list không nhận tham số thêm"
        list_table
        exit 0
        ;;
    --scope)
        [ $# -ge 2 ] || die_usage "--scope cần <tên>"
        [ $# -eq 2 ] || die_usage "--scope chỉ nhận một <tên>"
        if ! known_scope "$2"; then
            echo "scope-matrix: phạm vi lạ: '$2'" >&2
            echo "scope-matrix: hợp lệ: $SCOPES" >&2
            exit 2
        fi
        commands_of "$2"
        exit 0
        ;;
    --selftest)
        [ $# -eq 1 ] || die_usage "--selftest không nhận tham số thêm"
        selftest
        exit $?
        ;;
    --help | -h)
        usage
        exit 0
        ;;
    *)
        die_usage "tham số lạ: $1"
        ;;
esac
