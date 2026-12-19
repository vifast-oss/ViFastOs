#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# Case âm cho máy kiểm ABI (review #13: abi/reserved chưa có TAP âm).
set -u
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=../../bin/lib/os-root.sh
. "$HERE/../../bin/lib/os-root.sh"
os_root_init "$HERE"
cd "$OS_ROOT" || exit 1
if [ -z "${PYTHON:-}" ]; then
    for c in python3.12 python3.11 python3; do
        if command -v "$c" >/dev/null 2>&1; then PY="$c"; break; fi
    done
else
    PY="$PYTHON"
fi
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
echo "1..5"
n=0; bad=0
g() { "$PY" "$@"; }
expect_fail() {
    n=$((n + 1))
    name="$1"; want="$2"; shift 2
    if g "$@" >"$tmp/out" 2>&1; then
        echo "not ok $n - $name KHÔNG bị bắt"; bad=$((bad + 1))
    elif grep -q "$want" "$tmp/out"; then
        echo "ok $n - $name bị bắt"
    else
        echo "not ok $n - $name bị bắt nhưng sai lý do"; sed 's/^/    /' "$tmp/out"; bad=$((bad + 1))
    fi
}
# 1) thiếu một syscall (0..16 không đủ)
g - "$tmp/1.toml" <<'PY'
import sys
lines = open("spec/abi.toml").read().splitlines(keepends=True)
out = "".join(l for l in lines if not l.startswith('13 = { name = "DebugHalt"'))
open(sys.argv[1], "w").write(out)
PY
expect_fail "thiếu syscall 13" "syscall phải là 0..16" "$(v2_path test/abi/check_abi.py)" --file "$tmp/1.toml"
# 2) dải reserved syscall sai (lùi về 16 khi 16 đã cấp cho RecvTimeout, D2-389)
g - "$tmp/2.toml" <<'PY'
import sys
src = open("spec/abi.toml").read()
out = src.replace("[syscall_reserved]\nfrom = 17", "[syscall_reserved]\nfrom = 16", 1)
open(sys.argv[1], "w").write(out)
PY
expect_fail "reserved syscall 16..31" "dải reserved phải 17..31" "$(v2_path test/abi/check_abi.py)" --file "$tmp/2.toml"
# 3) object reserved ra ngoài 9..16
g - "$tmp/3.toml" <<'PY'
import sys
src = open("spec/abi.toml").read()
# **D2-242 nhóm 9 + KT-419 + KT-419b**: VSpace/PageTable/Frame là object lõi; IrqControl/IrqHandler
# lên `core` ở KT-419; IOSpace (14) lên `core` ở KT-419b ⇒ ca âm dùng object reserved còn lại
# (`VCpu` 15) để kiểm dải 15..16.
out = src.replace("VCpu = { id = 15,", "VCpu = { id = 18,", 1)
open(sys.argv[1], "w").write(out)
PY
expect_fail "object reserved id 18" "ngoài dải reserved" "$(v2_path test/abi/check_reserved.py)" --file "$tmp/3.toml"
# 4) 16 đổi tên thành WaitTimeout (17 chưa mở — D2-389 chỉ merge khi test đỏ-trước chứng minh cần)
g - "$tmp/4.toml" <<'PY'
import sys
src = open("spec/abi.toml").read()
out = src.replace('16 = { name = "RecvTimeout"', '16 = { name = "WaitTimeout"', 1)
open(sys.argv[1], "w").write(out)
PY
expect_fail "syscall 16 đổi tên" "syscall 16 phải tên RecvTimeout" "$(v2_path test/abi/check_abi.py)" --file "$tmp/4.toml"
# 5) RecvTimeout mất tham số timeout_ns (đổi chữ ký trái D2-389)
g - "$tmp/5.toml" <<'PY'
import sys
src = open("spec/abi.toml").read()
out = src.replace('args = "cap, reply_cptr?, timeout_ns"', 'args = "cap, reply_cptr?"', 1)
open(sys.argv[1], "w").write(out)
PY
expect_fail "RecvTimeout thiếu timeout_ns" "RecvTimeout.args" "$(v2_path test/abi/check_abi.py)" --file "$tmp/5.toml"
if [ "$bad" -ne 0 ]; then echo "# abi fixtures: FAIL ($bad)"; exit 1; fi
echo "# abi fixtures: PASS"
