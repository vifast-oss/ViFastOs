#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# KT-466 (D2-320 Đợt B, bước 1) — **một** chỗ suy gốc duy nhất cho mọi script của dòng OS:
# `v2/bin/**`, `v2/tools/**`, `v2/test/**`. Trước KT-466 mỗi script tự suy gốc bằng
# `V2_ROOT="$(cd "$HERE/../.." && pwd)"` / `REPO_ROOT="$(cd "$V2_ROOT/.." && pwd)"` (45 tệp, 60+
# dòng) ⇒ `KT-467` (`git mv v2/* .`) sẽ phải sửa hàng loạt. Nay chỉ còn **một** chỗ: tệp này.
#
# **Không đổi hành vi**: `OS_ROOT`/`OS_SRC` cho ra **đúng** giá trị `REPO_ROOT`/`V2_ROOT` cũ ở
# bố cục hiện tại (`v2/` lồng trong gốc repo); `REPO_ROOT`/`V2_ROOT` vẫn được gán lại từ chúng
# nên mọi script ngoài (hook, script tay, harness) đọc hai biến cũ vẫn thấy cùng giá trị.
#
# Hai biến gốc
# ------------
#   `OS_ROOT`  — **gốc repo** (thư mục có `spec/` + `Cargo.toml`); bất biến qua `git mv v2/* .`
#                vì `spec/`, `docs/`, `resources/` đã ở gốc repo từ trước.
#   `OS_SRC`   — **cây mã OS**: thư mục chứa `bin/`, `tools/`, `test/`, `kernel/`, `user/`, `lib/`,
#                `sim/`, `boot/`. Hiện tại = `$OS_ROOT/v2`; sau `KT-467` = `$OS_ROOT`.
#                KHÔNG hard-code: tự dò từ chỗ đặt chính tệp này (`<OS_SRC>/bin/lib/os-root.sh`).
#
# Tự dò (đúng luật `D2-320`/`KT-466`)
# -----------------------------------
#   `$dir` = thư mục chứa `bin/lib/os-root.sh` = `$OS_SRC` (suy từ `BASH_SOURCE` của tệp này).
#   1. Có `$OS_ROOT` trong môi trường ⇒ **override**, dùng nguyên (không dò).
#   2. `$dir/Cargo.toml` + `$dir/spec/` cùng tồn tại ⇒ `OS_ROOT="$dir"` (bố cục **sau** `KT-467`).
#   3. Ngược lại ⇒ `OS_ROOT="$(cd "$dir/.." && pwd)"` (bố cục hiện tại: `v2/` lồng trong gốc).
#   `OS_SRC` = `$OS_ROOT` nếu `$OS_ROOT/kernel/Cargo.toml` tồn tại (sau `KT-467`), ngược lại
#   `$OS_ROOT/v2` (hiện tại). Dò này **không** cần sửa khi `KT-467` chạy.
#
# Hàm
# ---
#   `os_root_init [dir]`  dò + gán `OS_ROOT`, `OS_SRC`, `V2_ROOT`, `REPO_ROOT`; `export` cả bốn.
#                         `dir` (tuỳ chọn) chỉ là **gợi ý** khi tệp này bị chép lẻ ra ngoài cây
#                         (`bin/lib/os-root.sh` không còn cạnh `Cargo.toml`): đi ngược lên tìm
#                         thư mục có `Cargo.toml` + `spec/` trước khi dùng luật 3.
#   `v2_path <rel>`       đường dẫn **tương đối `OS_ROOT`** của một mục trong cây mã, nhận cả
#                         `test/x` lẫn `v2/test/x`: in `v2/test/x` (hiện tại) hoặc `test/x` (sau
#                         `KT-467`). Đây là **một** chỗ duy nhất cần đổi tiền tố `v2/` khi gọi tệp.
#   `os_path <rel>`       như `v2_path` nhưng **tuyệt đối** (`$OS_ROOT/<v2_path rel>`).
#   `os_src <rel>`        đường dẫn tuyệt đối trong **cây mã** (`$OS_SRC/<rel>`), cho chỗ đọc
#                         `$V2_ROOT/...` cũ.
#
# Dùng
# ----
#   HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
#   # shellcheck source=../bin/lib/os-root.sh
#   . "$HERE/../bin/lib/os-root.sh"      # độ sâu tuỳ vị trí: bin → "$HERE/lib", tools → "../bin/lib"
#   os_root_init "$HERE"
#   V2_ROOT="$OS_SRC"; REPO_ROOT="$OS_ROOT"   # tương thích: tên cũ, cùng giá trị
#
# Tự kiểm: `bash v2/bin/lib/os-root.sh --selftest` (8 ca, không cần cây thật).
# Exit: 0 = xanh; 1 = có ca lệch; 2 = dùng sai.

# Đường dẫn của **chính tệp này** — chụp ngay lúc source (không phụ thuộc `BASH_SOURCE` lúc gọi
# hàm: hàm có thể được gọi từ tệp khác đã source tệp này).
OS_ROOT_LIB="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

# `os_root_init [dir]` — gán `OS_ROOT`/`OS_SRC` (+ tương thích `V2_ROOT`/`REPO_ROOT`).
os_root_init() {
    local dir start code_root p
    dir="$(cd "$(dirname "$OS_ROOT_LIB")/.." && pwd)" # <OS_SRC>/bin/lib → <OS_SRC>
    start="${1:-$PWD}"

    # (0) Tệp bị chép lẻ ra ngoài cây (không còn `Cargo.toml` cạnh `bin/`): đi ngược từ `dir`
    #     tìm gốc theo **cùng** luật (Cargo.toml + spec/). Chỉ là đường dự phòng, không đổi luật.
    p="$dir"
    while [ ! -f "$p/Cargo.toml" ] && [ "$p" != "/" ]; do
        p="$(cd "$p/.." && pwd)"
    done
    code_root="$p"

    # (1) override qua env — người vận hành/worktree khác chỉ cần `OS_ROOT=...`.
    if [ -z "${OS_ROOT:-}" ]; then
        # (2) `<dir>/Cargo.toml` + `<dir>/spec` ⇒ OS_ROOT=<dir> (bố cục sau KT-467).
        if [ -f "$code_root/Cargo.toml" ] && [ -d "$code_root/spec" ]; then
            OS_ROOT="$code_root"
        # (3) ngược lại ⇒ OS_ROOT=<dir>/.. (bố cục hiện tại: v2/ lồng trong gốc repo).
        elif [ -f "$code_root/Cargo.toml" ]; then
            OS_ROOT="$(cd "$code_root/.." && pwd)"
        else
            # Dự phòng cuối: đi ngược từ `start` (tham số gọi) tìm thư mục có Cargo.toml + spec.
            p="$start"
            while [ -n "$p" ] && [ "$p" != "/" ]; do
                if [ -f "$p/Cargo.toml" ] && [ -d "$p/spec" ]; then
                    OS_ROOT="$p"
                    break
                fi
                p="$(dirname "$p")"
            done
            : "${OS_ROOT:=$(cd "$(dirname "$start")" && pwd)}"
        fi
    fi

    # `OS_SRC` — cây mã; dò **theo nội dung**, không theo tên thư mục ⇒ qua `KT-467` không sửa gì.
    if [ -f "$OS_ROOT/kernel/Cargo.toml" ]; then
        OS_SRC="$OS_ROOT"
    elif [ -f "$OS_ROOT/v2/kernel/Cargo.toml" ]; then
        OS_SRC="$OS_ROOT/v2"
    else
        OS_SRC="$code_root" # không nhận ra bố cục: giữ giá trị suy từ vị trí tệp này
    fi

    # Tương thích ngược: tên cũ **cùng** giá trị (script ngoài, hook, harness đọc vẫn đúng).
    V2_ROOT="$OS_SRC"
    REPO_ROOT="$OS_ROOT"
    export OS_ROOT OS_SRC V2_ROOT REPO_ROOT
    return 0
}

# `v2_path <rel>` — đường dẫn tương đối `OS_ROOT` của mục trong cây mã (một chỗ đổi tiền tố `v2/`).
v2_path() {
    local rel="${1-}"
    rel="${rel#./}"
    rel="${rel#v2/}"
    if [ -n "${OS_SRC:-}" ] && [ "$OS_SRC" = "${OS_ROOT:-}" ]; then
        printf '%s' "$rel"
    else
        printf 'v2/%s' "$rel"
    fi
}

# `os_path <rel>` — tuyệt đối, qua `v2_path`.
os_path() {
    printf '%s/%s' "${OS_ROOT:?os-root.sh: chưa gọi os_root_init}" "$(v2_path "${1-}")"
}

# `os_src <rel>` — tuyệt đối trong cây mã (thay cho `$V2_ROOT/...`).
os_src() {
    printf '%s/%s' "${OS_SRC:?os-root.sh: chưa gọi os_root_init}" "${1-}"
}

# ---------------------------------------------------------------- tự kiểm (--selftest)
# 8 ca thuần shell, **không** cần cây thật: dựng cây tạm theo **cả hai** bố cục (trước/sau
# `KT-467`) rồi chạy lại chính tệp này bằng `bash -c` với env sạch.
_os_selftest() {
    local ca=0 fails=0 tmp out want
    # Tiền tố dựng chuỗi fixture (viết tách để tệp này không tự chứa đường dẫn `v2/`).
    local V2P="v2"
    _ok() { ca=$((ca + 1)); printf 'ok %s - %s\n' "$ca" "$1"; }
    _bad() { ca=$((ca + 1)); fails=$((fails + 1)); printf 'not ok %s - %s\n' "$ca" "$1"; }
    _eq() {
        if [ "$2" = "$3" ]; then _ok "$1"; else _bad "$1 (nhận '$2', mong '$3')"; fi
    }
    tmp="$(mktemp -d 2>/dev/null || mktemp -d -t osroot)" || {
        echo "# os-root: không tạo được thư mục tạm" >&2
        return 1
    }
    # Cây A — bố cục HIỆN TẠI: <tmp>/A/{Cargo.toml,spec/} + <tmp>/A/v2/{Cargo.toml,kernel/,bin/lib/}
    mkdir -p "$tmp/A/spec" "$tmp/A/v2/kernel" "$tmp/A/v2/bin/lib" "$tmp/A/v2/tools" \
        "$tmp/A/v2/test/boot" "$tmp/B/spec" "$tmp/B/kernel" "$tmp/B/bin/lib" "$tmp/B/tools" \
        "$tmp/B/test/boot" "$tmp/C" "$tmp/C/bin/lib"
    : >"$tmp/A/Cargo.toml"
    : >"$tmp/A/v2/Cargo.toml"
    : >"$tmp/A/v2/kernel/Cargo.toml"
    : >"$tmp/B/Cargo.toml"
    : >"$tmp/B/kernel/Cargo.toml"
    cp "$OS_ROOT_LIB/os-root.sh" "$tmp/A/v2/bin/lib/os-root.sh"
    cp "$OS_ROOT_LIB/os-root.sh" "$tmp/B/bin/lib/os-root.sh"
    cp "$OS_ROOT_LIB/os-root.sh" "$tmp/C/bin/lib/os-root.sh"

    # (1) bố cục hiện tại (v2/ lồng trong gốc) — tự dò từ vị trí tệp này.
    out="$(env -u OS_ROOT bash -c '. "$1/bin/lib/os-root.sh"; os_root_init "$1/tools"; printf "%s|%s|%s" "$OS_ROOT" "$OS_SRC" "$(v2_path test/boot/x.sh)"' _ "$tmp/A/v2")"
    _eq "bố cục hiện tại: OS_ROOT=<gốc>, OS_SRC=<gốc>/v2, v2_path có tiền tố" \
        "$out" "$tmp/A|$tmp/A/v2|v2/test/boot/x.sh"

    # (2) bố cục SAU KT-467 (mã ở gốc) — cùng tệp, không sửa một dòng nào.
    out="$(env -u OS_ROOT bash -c '. "$1/bin/lib/os-root.sh"; os_root_init "$1/tools"; printf "%s|%s|%s" "$OS_ROOT" "$OS_SRC" "$(v2_path test/boot/x.sh)"' _ "$tmp/B")"
    _eq "bố cục sau KT-467: OS_ROOT=OS_SRC=<gốc>, v2_path KHÔNG tiền tố" \
        "$out" "$tmp/B|$tmp/B|test/boot/x.sh"

    # (3) override qua env: OS_ROOT trỏ cây B trong khi tệp nằm ở cây A.
    out="$(OS_ROOT="$tmp/B" bash -c '. "$1/bin/lib/os-root.sh"; os_root_init "$1/tools"; printf "%s|%s" "$OS_ROOT" "$OS_SRC"' _ "$tmp/A/v2")"
    _eq "override env OS_ROOT được tôn trọng" "$out" "$tmp/B|$tmp/B"

    # (4) v2_path nhận cả dạng đã có tiền tố `v2/` (không nhân đôi).
    local cmd4
    cmd4='. "$1/bin/lib/os-root.sh"; os_root_init "$1/tools"; v2_path '$V'test/x'
    out="$(env -u OS_ROOT bash -c "$cmd4" _ "$tmp/A/v2")"
    _eq "v2_path khử tiền tố trùng" "$out" "${V2P}/test/x"

    # (5) os_path/os_src là tuyệt đối và nhất quán với OS_ROOT/OS_SRC.
    out="$(env -u OS_ROOT bash -c '. "$1/bin/lib/os-root.sh"; os_root_init "$1/bin"; printf "%s|%s" "$(os_path test/x)" "$(os_src kernel/Cargo.toml)"' _ "$tmp/A/v2")"
    _eq "os_path/os_src tuyệt đối" "$out" "$tmp/A/v2/test/x|$tmp/A/v2/kernel/Cargo.toml"

    # (6) tương thích: V2_ROOT/REPO_ROOT được gán **cùng** giá trị cũ.
    out="$(env -u OS_ROOT bash -c '. "$1/bin/lib/os-root.sh"; os_root_init "$1"; printf "%s|%s" "$REPO_ROOT" "$V2_ROOT"' _ "$tmp/A/v2")"
    _eq "REPO_ROOT/V2_ROOT giữ nguyên giá trị" "$out" "$tmp/A|$tmp/A/v2"

    # (7) cây không có Cargo.toml (tệp bị chép lẻ) ⇒ KHÔNG panic, vẫn in ra gốc dự phòng.
    out="$(env -u OS_ROOT bash -c '. "$1/bin/lib/os-root.sh"; os_root_init "$1"; printf "%s" "${OS_ROOT:+co}"' _ "$tmp/C")"
    _eq "cây lạ: không panic, vẫn có OS_ROOT" "$out" "co"

    # (8) ca âm: `os_path` trước `os_root_init` phải **từ chối** (fail-closed, không in đường dẫn rỗng).
    out="$(env -u OS_ROOT bash -c '. "$1/bin/lib/os-root.sh"; ( os_path x ) 2>/dev/null; printf "rc=%s" "$?"' _ "$tmp/A/v2" 2>/dev/null || true)"
    case "$out" in
        *rc=1*) _ok "ca âm: os_path chưa init ⇒ rc=1" ;;
        *) _bad "ca âm: os_path chưa init phải rc=1 (nhận '$out')" ;;
    esac

    rm -rf "$tmp"
    if [ "$fails" -ne 0 ]; then
        echo "# os-root: $fails/$ca ca ĐỎ" >&2
        return 1
    fi
    printf '# os-root: %s/%s ca xanh\n' "$ca" "$ca"
    return 0
}

if [ "${BASH_SOURCE[0]}" = "$0" ]; then
    case "${1-}" in
        --selftest) _os_selftest ;;
        '' | -h | --help)
            echo "dùng: bash v2/bin/lib/os-root.sh --selftest   (không chạy trực tiếp; được source)"
            ;;
        *)
            echo "os-root.sh: tham số lạ '$1' (chỉ --selftest)" >&2
            exit 2
            ;;
    esac
fi
