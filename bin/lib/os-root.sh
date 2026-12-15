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
#   2. Đi **ngược lên** từ `$dir` tới thư mục đầu tiên có **đồng thời** `Cargo.toml` + `spec/`
#      ⇒ `OS_ROOT` (đúng cho cả bố cục cũ `v2/` lồng trong gốc lẫn bố cục sau `KT-467`; không
#      dừng ở `Cargo.toml` của crate con vì crate con **không** có `spec/`).
#   3. Không thấy (tệp bị chép lẻ ra ngoài cây) ⇒ lặp lại luật 2 từ thư mục gọi `os_root_init`;
#      cuối cùng mới dùng `$(dirname "$start")` (hành vi cũ, không panic).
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

    # (0) **Gốc repo = thư mục có ĐỒNG THỜI `Cargo.toml` + `spec/`**, dò bằng cách đi **ngược lên**
    #     từ chỗ đặt tệp này (`<OS_SRC>/bin/lib/os-root.sh`). Không dùng luật "$dir/.." và không
    #     dừng ở `Cargo.toml` đầu tiên: sau `KT-467` mỗi crate con cũng có `Cargo.toml` (vd
    #     `kernel/vifast-core/Cargo.toml`) nhưng **chỉ gốc repo** có `spec/`. Nhờ vậy tệp bị chép
    #     lẻ vào một thư mục con vẫn tìm đúng gốc, và bố cục cũ (`v2/` lồng trong gốc) vẫn ra
    #     đúng gốc repo chứ không phải `v2/`.
    _os_find_root() {
        local q="${1-}"
        while [ -n "$q" ] && [ "$q" != "/" ]; do
            if [ -f "$q/Cargo.toml" ] && [ -d "$q/spec" ]; then
                printf '%s' "$q"
                return 0
            fi
            q="$(cd "$q/.." && pwd)"
        done
        return 1
    }
    code_root="$dir"
    if [ -z "${OS_ROOT:-}" ]; then
        if OS_ROOT="$(_os_find_root "$dir")" && [ -n "$OS_ROOT" ]; then
            : # tìm thấy từ vị trí tệp này (cả hai bố cục)
        elif OS_ROOT="$(_os_find_root "$start")" && [ -n "$OS_ROOT" ]; then
            : # dự phòng: đi ngược từ thư mục gọi `os_root_init`
        else
            # Dự phòng cuối: giữ hành vi cũ (cha của thư mục gọi) — không panic, fail-closed ở nơi dùng.
            OS_ROOT="$(cd "$(dirname "$start")" && pwd)"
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
    # `TMPDIR` của macOS kết thúc bằng `/` ⇒ cắt dấu `/` cuối để mẫu không thành `T//osroot.…`
    # (BSD/GNU `mktemp` giữ nguyên `//`, còn `pwd` của tiến trình con chuẩn hoá ⇒ selftest lệch).
    local tbase="${TMPDIR:-/tmp}"
    while [ "${tbase%/}" != "$tbase" ]; do tbase="${tbase%/}"; done
    tmp="$(mktemp -d "${tbase}/osroot.XXXXXX")" || {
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

    # (9) `KT-467` — tệp bị chép vào **thư mục crate con** (`kernel/<crate>/`, có `Cargo.toml`
    #     nhưng **không** có `spec/`): phải đi ngược lên tới **gốc repo**, không dừng ở crate con.
    mkdir -p "$tmp/A/v2/kernel/k/bin/lib"
    : >"$tmp/A/v2/kernel/k/Cargo.toml"
    cp "$OS_ROOT_LIB/os-root.sh" "$tmp/A/v2/kernel/k/bin/lib/os-root.sh"
    out="$(env -u OS_ROOT bash -c '. "$1/bin/lib/os-root.sh"; os_root_init "$1"; printf "%s|%s" "$OS_ROOT" "$OS_SRC"' _ "$tmp/A/v2/kernel/k")"
    _eq "thư mục crate con (Cargo.toml, không spec/) vẫn dò đúng gốc repo" \
        "$out" "$tmp/A|$tmp/A/v2"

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
