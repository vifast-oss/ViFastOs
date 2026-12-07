#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **KT-464 (D2-320, AGENTS §6.3)** — **tái dùng bằng chứng cho selftest harness THUẦN**
# (`--selftest`/`--red-selftest` của `tools/` + `test/`, **không QEMU**, **không build**, không
# sửa cây). Vì sao: hơn 20 selftest như vậy chạy lại **vô điều kiện** mỗi lượt cổng dù `bin/`,
# `test/`, `tools/` không đổi một byte — đo được `selfbreak` 60 s, `wake dep-info --product-fs`
# 73 s, `soak --selftest` 90+29 s… (§6.3: chỉ sửa tài liệu/runner khác thì **giữ bằng chứng cũ**).
#
# **Khoá đầu vào** (§6.3, đủ 5 thành phần đo được):
#   `commit` + `dirty` của **đường kiểm** (`v2/bin`, `v2/test`, `v2/tools`) + `hash nội dung` các
#   tệp đó + `toolchain` (rustc) + `phiên bản python` + `tầng` (t1/t2) + **lệnh** chạy.
#   Không dùng `commit` trần: cây bẩn (agent đang sửa) mà `commit` không đổi vẫn phải **chạy lại**
#   (đổi 1 byte ⇒ hash cây đổi ⇒ miss). Không dùng `mtime`/`size` — không phải danh tính nội dung.
#
# **Ngữ nghĩa tái dùng (fail-closed)**:
#   * Chỉ tái dùng kết quả **xanh** (`rc=0`). Kết quả đỏ **không bao giờ** vào cache.
#   * Cache **mặc định TẮT ở T2** (`V2_CACHE_ENABLE=0`): T2 là bằng chứng nghiệm thu, phải chạy
#     **mọi** bước trên ứng viên. T1 (`gate --dev`) bật (`=1`) vì T1 là vòng lặp phát triển.
#     `--no-cache` tắt ở **mọi** tầng (bắt buộc cho ứng viên bàn giao).
#   * Mỗi lần tái dùng in **một** dòng `# REUSED (hash=…)` + tệp gốc ⇒ người đọc log thấy ngay đây
#     là bằng chứng cũ, không phải phép đo mới.
#   * Thư mục cache nằm dưới `target-task/` (gitignored) ⇒ không tạo tệp `??` trong đường build
#     (T2 pre-flight từ chối `??` ở `v2/{bin,test,tools,...}`).
V2_CACHE_ENABLE="${V2_CACHE_ENABLE:-0}"
V2_CACHE_DIR="${V2_CACHE_DIR:-$REPO_ROOT/target-task/selftest-cache}"
V2_CACHE_TREE_HASH=""
V2_CACHE_TOOLCHAIN=""

# `v2_cache_sha <tệp|->`: sha256 của nội dung (dùng shasum/sha256sum như các script khác).
v2_cache_sha() {
    if command -v shasum >/dev/null 2>&1; then
        shasum -a 256 "$@" | awk '{ print $1 }'
    else
        sha256sum "$@" | awk '{ print $1 }'
    fi
}

# `v2_cache_tree_hash` — hash **nội dung** mọi tệp thuộc đường kiểm (`v2/bin`, `v2/test`,
# `v2/tools`), gồm cả tệp **chưa** `git add` (chúng vẫn tham gia phép kiểm — KT-87). Tính **một
# lần** cho cả lượt cổng (`V2_CACHE_TREE_HASH`) để 20 bước không băm lại 20 lần.
# Không băm đường dẫn tuyệt đối ⇒ cùng cây ở hai worktree khác nhau ra **cùng** hash.
v2_cache_tree_hash() {
    local h
    if [ -n "$V2_CACHE_TREE_HASH" ]; then
        printf '%s' "$V2_CACHE_TREE_HASH"
        return 0
    fi
    # **KT-466** — pathspec suy từ `v2_path` (một chỗ đổi tiền tố) thay vì literal `v2/...`.
    h="$( { git -C "$REPO_ROOT" ls-files -z -- "$(v2_path bin)" "$(v2_path test)" "$(v2_path tools)" 2>/dev/null
             git -C "$REPO_ROOT" ls-files -z -o --exclude-standard -- "$(v2_path bin)" "$(v2_path test)" "$(v2_path tools)" 2>/dev/null
           } | xargs -0 shasum -a 256 2>/dev/null | LC_ALL=C sort | v2_cache_sha - )"
    if [ -z "$h" ]; then
        return 1
    fi
    V2_CACHE_TREE_HASH="$h"
    printf '%s' "$h"
}

v2_cache_toolchain() {
    local t
    if [ -n "$V2_CACHE_TOOLCHAIN" ]; then
        printf '%s' "$V2_CACHE_TOOLCHAIN"
        return 0
    fi
    t="$("$CARGO" --version 2>/dev/null | head -1) $(python3 --version 2>&1 | head -1) $(uname -sm)"
    t="$("$V2_PY" --version 2>/dev/null || true) $t"
    V2_CACHE_TOOLCHAIN="$(printf '%s' "$t" | v2_cache_sha -)"
    printf '%s' "$V2_CACHE_TOOLCHAIN"
}

# `v2_cache_key <tên-bước> <lệnh...>` — khoá đầy đủ của một bước.
v2_cache_key() {
    local name="$1" tree tool
    shift
    tree="$(v2_cache_tree_hash)" || return 1
    tool="$(v2_cache_toolchain)" || return 1
    printf '%s\n%d\n%s\n%s\n%s\n' "$name" "${V2_TIER:-t2}" "$tree" "$tool" "$*" |
        v2_cache_sha -
}

# `v2_cache_begin` — dọn/mở thư mục cache (chỉ khi bật). Gọi từ `do_gate_*` **một** lần.
v2_cache_begin() {
    [ "${V2_CACHE_ENABLE:-0}" = "1" ] || return 0
    mkdir -p "$V2_CACHE_DIR" 2>/dev/null || {
        echo "# cache: KHÔNG tạo được $V2_CACHE_DIR — tắt tái dùng cho lượt này (vẫn chạy đủ bước)" >&2
        V2_CACHE_ENABLE=0
        return 0
    }
    echo "# cache: BẬT (§6.3) — thư mục $V2_CACHE_DIR; tầng ${V2_TIER:-t2}; --no-cache để tắt"
    return 0
}

# `v2_cache_run <tên> <lệnh...>` — chạy lệnh, tái dùng kết quả xanh khi khoá đầu vào trùng.
# In **nguyên văn** output của lần chạy gốc khi tái dùng (log so sánh được), kèm dòng `REUSED`.
v2_cache_run() {
    local name="$1" key f out rc
    shift
    if [ "${V2_CACHE_ENABLE:-0}" != "1" ]; then
        "$@"
        return $?
    fi
    key="$(v2_cache_key "$name" "$@")" || {
        echo "# cache: KHÔNG băm được đường kiểm — chạy thẳng (không tái dùng)" >&2
        "$@"
        return $?
    }
    f="$V2_CACHE_DIR/$key"
    if [ -f "$f.rc" ] && [ "$(cat "$f.rc" 2>/dev/null || echo 1)" = "0" ] && [ -f "$f.log" ]; then
        cat "$f.log"
        printf '# REUSED (hash=%s…, bước "%s", §6.3: bin/test/tools + toolchain + lệnh không đổi; --no-cache để chạy lại)\n' \
            "$(printf '%s' "$key" | cut -c1-12)" "$name"
        return 0
    fi
    out="$("$@" 2>&1)"
    rc=$?
    printf '%s\n' "$out"
    if [ "$rc" -eq 0 ] && mkdir -p "$V2_CACHE_DIR" 2>/dev/null; then
        # Ghi **nguyên tử** (tệp tạm cùng thư mục rồi `mv`) ⇒ hai tiến trình không đọc tệp ghi dở.
        printf '%s\n' "$out" >"$f.log.$$.tmp" 2>/dev/null &&
            mv "$f.log.$$.tmp" "$f.log" 2>/dev/null &&
            printf '0\n' >"$f.rc.$$.tmp" 2>/dev/null &&
            mv "$f.rc.$$.tmp" "$f.rc" 2>/dev/null &&
            printf '%s\n' "$name" >"$f.via" 2>/dev/null
        printf '# cache: LƯU (hash=%s…, bước "%s") — lần sau tái dùng khi đầu vào không đổi\n' \
            "$(printf '%s' "$key" | cut -c1-12)" "$name"
    fi
    return "$rc"
}
