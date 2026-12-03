#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# **`KT-424b`** — **T0** của crate `v2/user/vishell/` (chạy trên nhánh task, không cần QEMU):
#
#   1. `cargo test --manifest-path …` — host: 12 ca unit + 26 ca integration (mock FS/exec);
#   2. `cargo fmt -- --check`;
#   3. `cargo clippy -D warnings` — host (all targets) + **3 target bare-metal** với feature `probe`
#      (`--cfg rt_alloc` cho dependency đúng như ảnh thật);
#   4. luật cấu trúc `v2 rules --root v2` (R1 ≤ 1.500 dòng/tệp, R2..R5, tên tệp NTFS);
#   5. build ELF probe (`scripts/build-probe.sh`) + `objdump-no-privileged.sh` (0 lệnh đặc quyền);
#   6. luật máy của task: 0 khối `unsafe`/raw-bypass trong `src/**`, 0 `unwrap`/`expect`/`panic!`
#      ngoài test, 0 `println!`/`format!` (không cấp phát), `#![forbid(unsafe_code)]` ở lib.rs,
#      mọi tệp < 1.500 dòng;
#   7. `check-user-raw-bypass.py --selftest` (bộ dò R5 vẫn có răng; Lead nối `vishell` vào
#      `GUARD_DIRS` lúc merge — task này chỉ cần **sạch**).
#
# Dùng:
#   bash v2/user/vishell/scripts/t0.sh [--skip-clippy] [--skip-probe]
# Exit: 0 = T0 xanh; 1 = có phép kiểm đỏ; 2 = lỗi môi trường.
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
CRATE="$(cd "$HERE/.." && pwd)"
V2="$(cd "$CRATE/../.." && pwd)"
REPO="$(cd "$V2/.." && pwd)"
SKIP_CLIPPY=0
SKIP_PROBE=0
while [ "$#" -gt 0 ]; do
    case "$1" in
    --skip-clippy) SKIP_CLIPPY=1; shift ;;
    --skip-probe) SKIP_PROBE=1; shift ;;
    --help | -h)
        sed -n '2,26p' "$0"
        exit 0
        ;;
    *)
        echo "t0: tham số lạ: $1" >&2
        exit 2
        ;;
    esac
done

export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-/tmp/vifast-vishell-target}"
TARGETS="riscv64gc-unknown-none-elf aarch64-unknown-none x86_64-unknown-none"
CHECKS=0
FAILS=0
good() {
    CHECKS=$((CHECKS + 1))
    echo "ok $CHECKS - $*"
}
bad() {
    CHECKS=$((CHECKS + 1))
    FAILS=$((FAILS + 1))
    echo "not ok $CHECKS - $*"
}
note() { echo "# $*"; }

echo "TAP version 13"

# ---------------------------------------------------------------- 1) host test
if (cd "$CRATE" && cargo test --quiet) >"$CARGO_TARGET_DIR/vishell-t0-test.log" 2>&1; then
    passed="$(grep -E '^test result: ok\. [0-9]+ passed' "$CARGO_TARGET_DIR/vishell-t0-test.log" |
        sed -n 's/^test result: ok\. \([0-9]*\) passed.*/\1/p' | paste -sd+ - | bc)"
    good "host test PASS (tổng ${passed:-?} ca: unit + integration mock FS/exec)"
else
    bad "host test FAIL (xem $CARGO_TARGET_DIR/vishell-t0-test.log)"
    sed -n '1,40p' "$CARGO_TARGET_DIR/vishell-t0-test.log" >&2
fi

# ---------------------------------------------------------------- 2) fmt
if (cd "$CRATE" && cargo fmt -- --check) >"$CARGO_TARGET_DIR/vishell-t0-fmt.log" 2>&1; then
    good "fmt sạch (cargo fmt --check)"
else
    bad "fmt bẩn (xem $CARGO_TARGET_DIR/vishell-t0-fmt.log)"
fi

# ---------------------------------------------------------------- 3) clippy
if [ "$SKIP_CLIPPY" = 0 ]; then
    if (cd "$CRATE" && cargo clippy --all-targets --quiet -- -D warnings) \
        >"$CARGO_TARGET_DIR/vishell-t0-clippy-host.log" 2>&1; then
        good "clippy host --all-targets -D warnings"
    else
        bad "clippy host FAIL (xem $CARGO_TARGET_DIR/vishell-t0-clippy-host.log)"
    fi
    for target in $TARGETS; do
        if (cd "$CRATE" && RUSTFLAGS='--cfg rt_alloc --check-cfg=cfg(rt_alloc)' \
            cargo clippy --features probe --target "$target" --quiet -- -D warnings) \
            >"$CARGO_TARGET_DIR/vishell-t0-clippy-$target.log" 2>&1; then
            good "clippy $target (feature probe, --cfg rt_alloc) -D warnings"
        else
            bad "clippy $target FAIL (xem $CARGO_TARGET_DIR/vishell-t0-clippy-$target.log)"
        fi
    done
else
    note "clippy: BỎ QUA theo --skip-clippy"
fi

# ---------------------------------------------------------------- 4) luật cấu trúc repo
if (cd "$REPO" && bash v2/bin/v2 rules --root v2) >"$CARGO_TARGET_DIR/vishell-t0-rules.log" 2>&1; then
    good "v2 rules --root v2 (R1..R5 + tên tệp NTFS)"
else
    bad "v2 rules ĐỎ (xem $CARGO_TARGET_DIR/vishell-t0-rules.log)"
    grep -E '^(R[1-5]|E1_)' "$CARGO_TARGET_DIR/vishell-t0-rules.log" | head -20 >&2 || true
fi

# ---------------------------------------------------------------- 5) ELF + objdump
PROBE_DIR="$CARGO_TARGET_DIR/vishell-probe-t0"
if [ "$SKIP_PROBE" = 0 ]; then
    if bash "$HERE/build-probe.sh" --out "$PROBE_DIR" >"$CARGO_TARGET_DIR/vishell-t0-probe.log" 2>&1; then
        size="$(wc -c <"$PROBE_DIR/vishell.elf" | tr -d ' ')"
        good "build probe ELF ($size B ≤ 40 KiB)"
        if bash "$V2/user/rt/tests/objdump-no-privileged.sh" "$PROBE_DIR/vishell.elf" \
            >"$CARGO_TARGET_DIR/vishell-t0-objdump.log" 2>&1; then
            insns="$(sed -n 's/.*insns=\([0-9]*\) privileged=\([0-9]*\).*/\1/p' "$CARGO_TARGET_DIR/vishell-t0-objdump.log")"
            good "objdump: 0 lệnh đặc quyền (insns=${insns:-?})"
        else
            bad "objdump: có lệnh đặc quyền (xem $CARGO_TARGET_DIR/vishell-t0-objdump.log)"
        fi
    else
        bad "build probe FAIL (xem $CARGO_TARGET_DIR/vishell-t0-probe.log)"
    fi
else
    note "probe ELF: BỎ QUA theo --skip-probe"
fi

# ---------------------------------------------------------------- 6) luật máy của task
# 6a) 0 khối `unsafe` / raw-bypass trong toàn bộ `src/**`.
patterns='unsafe[[:space:]]*\{|unsafe[[:space:]]+fn|unsafe[[:space:]]+impl|unsafe[[:space:]]+trait|asm!|peek_u64|poke_u64|read_volatile|write_volatile|atomic_load_|atomic_store_|allow\(unsafe_code\)'
violations="$(grep -rInE "$patterns" "$CRATE/src" 2>/dev/null | grep -vE '^[^:]+:[0-9]+:[[:space:]]*(//|//!)' || true)"
if [ -z "$violations" ]; then
    good "0 khối unsafe / raw-bypass / allow(unsafe_code) trong src/**"
else
    bad "có unsafe/raw-bypass trong src/**:"
    printf '%s\n' "$violations" | head -10 >&2
fi
if grep -qE '^#!\[forbid\(unsafe_code\)\]' "$CRATE/src/lib.rs"; then
    good "lib.rs có #![forbid(unsafe_code)]"
else
    bad "lib.rs THIẾU #![forbid(unsafe_code)]"
fi
# 6b) 0 `unwrap`/`expect`/`panic!` ngoài `#[cfg(test)]` (production = trước mốc đó).
for file in lib error lexer num parser vars interp wire; do
    path="$CRATE/src/$file.rs"
    [ -f "$path" ] || continue
    awk '/^#\[cfg\(test\)\]/{exit} {print}' "$path" >"$CARGO_TARGET_DIR/vishell-prod-$file.rs"
    if grep -qE '\.unwrap\(|\.expect\(|panic!\(' "$CARGO_TARGET_DIR/vishell-prod-$file.rs"; then
        bad "src/$file.rs có unwrap/expect/panic! ngoài test"
    fi
done
if ! grep -rqE '\.unwrap\(|\.expect\(|panic!\(' "$CARGO_TARGET_DIR"/vishell-prod-*.rs; then
    good "0 unwrap/expect/panic! ngoài #[cfg(test)]"
fi
# 6c) 0 cấp phát động trong **mã** thư viện (bỏ chú thích + khối test): không
#     println!/print!/format!/vec!/String/Vec (interpreter dùng đệm tĩnh; ELF probe chỉ `put`).
alloc_hits=""
for file in lib error lexer num parser vars interp wire; do
    path="$CRATE/src/$file.rs"
    [ -f "$path" ] || continue
    awk '/^#\[cfg\(test\)\]/{exit} { if ($0 !~ /^[[:space:]]*\/\//) print }' "$path" \
        >"$CARGO_TARGET_DIR/vishell-alloc-$file.rs"
    if grep -qE '\bprintln!|\bprint!|\bformat!|\bvec!|Vec<|String' \
        "$CARGO_TARGET_DIR/vishell-alloc-$file.rs"; then
        alloc_hits="$alloc_hits src/$file.rs"
    fi
done
if [ -z "$alloc_hits" ]; then
    good "lõi 0 macro cấp phát trong mã (không println!/format!/vec!/String/Vec)"
else
    bad "có macro cấp phát trong mã:$alloc_hits"
fi
# 6d) tệp **nguồn thư viện** < 1.500 dòng (ngưỡng R1; test không bị R1 ràng buộc).
long=""
for path in $(find "$CRATE/src" -name '*.rs'); do
    n="$(awk 'END{print NR}' "$path")"
    if [ "$n" -ge 1500 ]; then long="$long $path: $n"; fi
done
if [ -z "$long" ]; then
    good "mọi tệp .rs < 1.500 dòng"
else
    bad "tệp ≥ 1.500 dòng: $long"
fi
# 6e) header SPDX ở mọi tệp nguồn + script.
missing=""
for path in $(find "$CRATE/src" "$CRATE/tests" "$CRATE/scripts" -type f \( -name '*.rs' -o -name '*.sh' \)); do
    head -3 "$path" | grep -q 'SPDX-License-Identifier:' || missing="$missing $path"
done
if [ -z "$missing" ]; then
    good "mọi tệp .rs/.sh có header SPDX"
else
    bad "thiếu header SPDX:$missing"
fi

# ---------------------------------------------------------------- 7) checker R5 (có răng)
if python3 "$V2/tools/check-user-raw-bypass.py" --selftest >"$CARGO_TARGET_DIR/vishell-t0-r5.log" 2>&1; then
    good "check-user-raw-bypass.py --selftest PASS (bộ dò còn răng)"
else
    bad "check-user-raw-bypass.py --selftest FAIL (xem $CARGO_TARGET_DIR/vishell-t0-r5.log)"
fi
# Lead nối `v2/user/vishell` vào `GUARD_DIRS` lúc merge; ở nhánh task, mô phỏng **trong RAM**
# (monkeypatch `GUARD_DIRS`, không sửa checker) để chứng minh crate này 0 vi phạm **ngay bây giờ**.
if python3 - "$REPO" >"$CARGO_TARGET_DIR/vishell-t0-r5-scan.log" 2>&1 <<'PYR5'
import importlib.util
import sys

root = sys.argv[1]
spec = importlib.util.spec_from_file_location(
    "r5", root + "/v2/tools/check-user-raw-bypass.py"
)
module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)
module.GUARD_DIRS = tuple(module.GUARD_DIRS) + ("vishell",)
sys.exit(module.main(["--root", root]))
PYR5
then
    good "R5 trên chính crate: 0 vi phạm (đã thêm vishell vào GUARD_DIRS trong RAM)"
else
    bad "R5 trên crate vishell ĐỎ (xem $CARGO_TARGET_DIR/vishell-t0-r5-scan.log)"
    tail -5 "$CARGO_TARGET_DIR/vishell-t0-r5-scan.log" >&2 || true
fi

echo
echo "# t0: checks=$CHECKS fails=$FAILS"
[ "$FAILS" -eq 0 ] || exit 1
exit 0
