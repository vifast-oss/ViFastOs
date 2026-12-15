#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# KT-80 — **ca phá cho TỪNG luật** (OD-K6-5 luật 1, 2, 3, 7, 8), chạy trên **BẢN COPY**
# (D2-113F: self-break không bao giờ sửa cây thật; D2-107/D2-113).
#
# Với mỗi luật, script làm đúng ba bước trên một bản copy trong `mktemp -d`:
#   1. **đối chứng dương**: bản copy chưa phá ⇒ luật phải XANH;
#   2. **phá**: sửa bản copy đúng đường mà luật phải bắt;
#   3. **đối chứng âm**: luật phải ĐỎ và đúng **mã lỗi** kỳ vọng.
# Cuối cùng: `shasum` cây thật trước/sau phải **giống nhau** (0 tệp bị sửa).
#
# Chạy: bash test/rules/selfbreak.sh          # exit 0 = 5/5 luật ĐỎ được + cây thật không đổi
set -u

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$HERE/../.." && pwd)"   # gốc repo
RULES="$ROOT/test/rules"

PY=""
for p in python3.12 python3.11 python3; do
    if command -v "$p" >/dev/null 2>&1 && "$p" -c 'import tomllib' >/dev/null 2>&1; then
        PY="$(command -v "$p")"
        break
    fi
done
[ -n "$PY" ] || {
    echo "selfbreak: cần python ≥ 3.11 có tomllib" >&2
    exit 2
}

# `sha256_of <tệp>` / `sha256_stdin` — sha256 hex (shasum trên macOS → sha256sum hoặc python3
# hashlib trên Linux). `$PY` đã được kiểm ở trên nên nhánh python3 **luôn** có.
sha256_of() {
    local out=""
    if command -v shasum >/dev/null 2>&1; then
        out="$(shasum -a 256 "$1" 2>/dev/null | awk '{print $1}')"
    elif command -v sha256sum >/dev/null 2>&1; then
        out="$(sha256sum "$1" 2>/dev/null | awk '{print $1}')"
    else
        out="$("$PY" -c 'import hashlib,sys; print(hashlib.sha256(open(sys.argv[1],"rb").read()).hexdigest())' "$1" 2>/dev/null)"
    fi
    [ -n "$out" ] || return 1
    printf '%s\n' "$out"
}

sha256_stdin() {
    if command -v shasum >/dev/null 2>&1; then
        shasum -a 256 | awk '{print $1}'
    elif command -v sha256sum >/dev/null 2>&1; then
        sha256sum | awk '{print $1}'
    else
        "$PY" -c 'import hashlib,sys; print(hashlib.sha256(sys.stdin.buffer.read()).hexdigest())'
    fi
}

# Dòng `<hex>  <tệp>` y hệt `shasum -a 256` / `sha256sum` (để hash tổng không đổi so với bản cũ).
sha256_file_line() {
    if command -v shasum >/dev/null 2>&1; then
        shasum -a 256 "$1" 2>/dev/null || return 1
    elif command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1" 2>/dev/null || return 1
    else
        local out
        out="$(sha256_of "$1")" || return 1
        printf '%s  %s\n' "$out" "$1"
    fi
}

SCRATCH="$(mktemp -d "${TMPDIR:-/tmp}/kt80-selfbreak.XXXXXX")" || exit 2
PROBE="$ROOT/agent/reports/kt476-index-probe.md"
trap 'rm -rf "$SCRATCH"; rm -f "$PROBE"' EXIT

# shasum **các tệp thuộc KT-80** (bộ kiểm + registry + tài liệu luật): đây là "cây thật" mà
# self-break có thể làm hỏng. KHÔNG băm cả `docs`/`agent/reports`: các task song song đang
# sửa tệp của họ (D2-105) ⇒ băm toàn thư mục sẽ báo động giả giữa lúc chạy. KHÔNG băm
# `JOURNAL/kt80-*`: đó là **đầu ra** của chính lần chạy (log do `tee` ghi). Tệp của task khác là
# **đầu vào** (copy từ HEAD cho tệp ghim sha), không phải đầu ra của script này.
hash_real_tree() {
    (
        set -o pipefail
        cd "$ROOT" || exit 1
        {
            printf '%s\0' bin/vifast tools/verify-numbers.py docs/guides/k6-machine-rules.md
            # **KT-333d (D2-245)** — `bin/vifast` đã tách thành dispatcher + `bin/lib/*.sh`;
            # băm **cả** các mảnh đó, nếu không phép thử "self-break không sửa cây thật" sẽ bỏ
            # sót đúng nơi thân lệnh đang nằm.
            find bin/lib -type f -print0 2>/dev/null
            find test/rules -type f -print0
        } | sort -z | while IFS= read -r -d '' f; do
            sha256_file_line "$f" || exit 1
        done | sha256_stdin
    )
}

if ! BEFORE="$(hash_real_tree)"; then
    echo "selfbreak: không băm được cây thật (thiếu shasum/sha256sum/python3) — từ chối" >&2
    exit 2
fi
[ -n "$BEFORE" ] || {
    echo "selfbreak: hash cây thật rỗng — từ chối kiểm 'cây không đổi' (fail-closed)" >&2
    exit 2
}
total=0
fail=0
declare -a NAMES=()
declare -a RESULTS=()

# copy_repo <đích>: bản copy tối thiểu nhưng **đủ** cho cả 5 luật (docs, reports, JOURNAL, tools,
# test/rules + hai nguồn đọc-only của luật 7).
#
# **KT-476 (D2-322)** — bản copy lấy **nội dung trong INDEX** (`git ls-files -s` + `git cat-file
# --batch`), không lấy bản nháp trong working tree. Vì sao: `./bin/vifast nightly` **ghi lại**
# `agent/reports/STATUS.md` (tracked, dirty) và ghi `agent/JOURNAL/nightly/<run-id>/summary.log`
# (**untracked**). Trước bản vá, `copy_repo` chép STATUS.md từ working tree nhưng **bỏ** summary
# chưa commit (nó không có trong `git ls-files`) ⇒ luật 1 đỏ `E1_SCOPE_MISSING` ⇒ `selfbreak`
# ĐỎ giữa bước `mutation` của `nightly` (`T-INFRA` 3 lần ở `KT-468`). Lấy nguyên index thì bản copy
# là **một ảnh nhất quán** của trạng thái đã `git add`/commit: hoặc STATUS.md + log cùng có, hoặc
# cùng không có. **Fail-closed**: nếu chính index không nhất quán (STATUS.md trỏ log không có
# trong index) thì luật 1 vẫn ĐỎ — đúng luật, không nới.
copy_repo() {
    local dst="$1"
    mkdir -p "$dst"
    "$PY" - "$ROOT" "$dst" <<'PYEOF'
import os
import subprocess
import sys

root, dst = sys.argv[1], sys.argv[2]


def git(*argv, **kw):
    return subprocess.run(["git", "-C", root, *argv], capture_output=True, check=True, **kw)


# (1) Danh sách tệp + **mode** trong INDEX (stage 0). `git ls-files -s` là nguồn duy nhất: tệp
#     chưa `git add` **không** vào bản copy (đúng tập tài liệu đích mà verifier kiểm, D2-105a).
raw = git("ls-files", "-s", "-z", "agent", "docs", "test", "tools").stdout
entries = {}
for rec in raw.split(b"\0"):
    if not rec:
        continue
    meta, rel = rec.split(b"\t", 1)
    mode, _oid, stage = meta.split(b" ")
    if stage != b"0":  # mục xung đột của merge chưa xong — không phải trạng thái hợp lệ để kiểm
        continue
    entries[rel.decode()] = int(mode, 8)

# (2) `[[legacy]]` ghim sha ⇒ lấy **bản HEAD** (đã duyệt); `[[excluded]]` không phải tài liệu đích.
import tomllib

policy = tomllib.load(open(os.path.join(root, "test/rules/numbers-policy.toml"), "rb"))
pinned = {e["path"] for e in policy.get("legacy", [])}
excluded = {e["path"] for e in policy.get("excluded", [])}
wanted = {rel: mode for rel, mode in entries.items() if rel not in excluded}

# (3) Đọc nội dung **index** trong MỘT tiến trình. `:path` là ref của `git cat-file --batch`
#     (blob trong index, kể cả khi working tree đã bị sửa mà chưa stage).
bodies = {}
batch = [rel for rel in sorted(wanted) if rel not in pinned]
if batch:
    out = git("cat-file", "--batch", input="".join(":%s\n" % r for r in batch).encode()).stdout
    pos = 0
    for rel in batch:
        nl = out.find(b"\n", pos)
        if nl < 0:
            raise SystemExit("selfbreak: git cat-file trả thiếu header cho %s" % rel)
        header = out[pos:nl].split(b" ")
        pos = nl + 1
        if len(header) < 3:  # ":path missing"/"ambiguous" — index hỏng ⇒ dừng, không đoán
            raise SystemExit("selfbreak: index không có blob cho %s (%r)" % (rel, header))
        size = int(header[2])
        bodies[rel] = out[pos:pos + size]
        pos += size + 1  # bỏ newline phân cách của --batch
for rel in sorted(wanted):
    if rel in pinned:  # bản HEAD đã duyệt, không phụ thuộc bản nháp đang sửa (D2-105b)
        bodies[rel] = git("show", "HEAD:%s" % rel).stdout

# (4) Ghi ra đích, giữ exec bit của mode index.
for rel, mode in sorted(wanted.items()):
    body = bodies.get(rel)
    if body is None:
        raise SystemExit("selfbreak: thiếu nội dung index cho %s" % rel)
    target = os.path.join(dst, rel)
    os.makedirs(os.path.dirname(target), exist_ok=True)
    with open(target, "wb") as fh:
        fh.write(body)
    if mode & 0o111:
        os.chmod(target, 0o755)
PYEOF
}

git_init() {
    git -C "$1" init -q
    git -C "$1" config user.email "kt80@example.invalid"
    git -C "$1" config user.name "kt80"
}

# run_law <root> <luật> [mã kỳ vọng] -> in "EXIT mã" và trả 0 nếu khớp kỳ vọng
#   mã rỗng = kỳ vọng XANH (exit 0); mã khác rỗng = kỳ vọng ĐỎ + chứa mã.
run_law() {
    local copy="$1" law="$2" want="${3:-}"
    local out rc
    out="$("$PY" "$copy/tools/verify-numbers.py" --root "$copy" --law "$law" 2>&1)"
    rc=$?
    LAST_OUT="$out"
    if [ -z "$want" ]; then
        [ "$rc" -eq 0 ] && return 0
        echo "    (kỳ vọng XANH nhưng exit=$rc)" >&2
        printf '%s\n' "$out" | sed 's/^/    /' >&2
        return 1
    fi
    if [ "$rc" -eq 0 ]; then
        echo "    (kỳ vọng ĐỎ [$want] nhưng luật XANH)" >&2
        return 1
    fi
    if ! printf '%s\n' "$out" | grep -q -- "$want"; then
        echo "    (ĐỎ nhưng KHÔNG có mã [$want])" >&2
        printf '%s\n' "$out" | sed 's/^/    /' >&2
        return 1
    fi
    return 0
}

check_case() { # <tên> <hàm chạy>
    local name="$1" fn="$2" dir
    total=$((total + 1))
    dir="$SCRATCH/case-$total"
    NAMES+=("$name")
    if "$fn" "$dir"; then
        RESULTS+=("ok")
        echo "ok $total - $name"
    else
        RESULTS+=("not ok")
        fail=$((fail + 1))
        echo "not ok $total - $name"
    fi
}

# ------------------------------------------------------------------ luật 1
case_law1() {
    local d="$1"
    copy_repo "$d"
    run_law "$d" 1 || return 1
    echo "    đối chứng dương: luật 1 XANH trên bản copy"
    # phá: số đo dạng `key=value` **ngoài** khối scope trên tài liệu đang bị kiểm
    # (đúng đường phá của reviewer KT-80: `drops=5` ở prose từng lọt — D2-109C + phản biện)
    printf '\nSố test của cổng: drops=5.\n' >>"$d/docs/guides/k6-machine-rules.md"
    run_law "$d" 1 E1_NUMBER_ASSIGNED
}

# ------------------------------------------------------------------ luật 2
case_law2() {
    local d="$1"
    # (a) đối chứng dương: log commit TRƯỚC báo cáo.
    copy_repo "$d"
    git_init "$d"
    git -C "$d" add agent/JOURNAL >/dev/null 2>&1
    git -C "$d" commit -qm "log trước" >/dev/null 2>&1
    git -C "$d" add -A >/dev/null 2>&1
    git -C "$d" commit -qm "báo cáo sau" >/dev/null 2>&1
    run_law "$d" 2 || return 1
    echo "    đối chứng dương: luật 2 XANH khi log commit trước"
    # (b) ca phá: báo cáo commit TRƯỚC, log commit SAU (cùng nội dung tệp trên đĩa).
    local w="$d-wrong"
    copy_repo "$w"
    git_init "$w"
    # **KT-418 (chẩn đoán)**: in mã thoát của từng lệnh git ra stderr khi khác 0 — lần chạy T2
    # 2026-11-26 thấy `git add -A`/`commit` hỏng im lặng (log không vào commit ⇒ E2_LOG_NOT_COMMITTED
    # thay vì E2_ORDER). Không đổi kịch bản, chỉ thêm chẩn đoán.
    local rc=0
    git -C "$w" add agent/reports docs >/dev/null 2>&1 || rc=$?
    [ "$rc" -eq 0 ] || echo "    # selfbreak: git add reports/docs rc=$rc" >&2
    git -C "$w" commit -qm "báo cáo trước" >/dev/null 2>&1 || rc=$?
    [ "$rc" -eq 0 ] || echo "    # selfbreak: git commit 'báo cáo trước' rc=$rc" >&2
    git -C "$w" add -A >/dev/null 2>&1 || rc=$?
    [ "$rc" -eq 0 ] || echo "    # selfbreak: git add -A rc=$rc" >&2
    git -C "$w" commit -qm "log sau" >/dev/null 2>&1 || rc=$?
    [ "$rc" -eq 0 ] || echo "    # selfbreak: git commit 'log sau' rc=$rc" >&2
    run_law "$w" 2 E2_ORDER
}

# ------------------------------------------------------------------ luật 3
case_law3() {
    local d="$1"
    copy_repo "$d"
    run_law "$d" 3 || return 1
    echo "    đối chứng dương: luật 3 XANH trên bản copy"
    # phá: bộ đếm đang được trích trong khối ok bị hạ xuống proven=false (D2-108B)
    "$PY" - "$d" <<'PYEOF'
import sys
p = sys.argv[1] + "/test/rules/counters.toml"
out = []
done = False
for line in open(p, encoding="utf-8").read().splitlines():
    if not done and line.strip().startswith("proven = true"):
        line = line.replace("proven = true", "proven = false")
        done = True
    out.append(line)
assert done, "không thấy mục proven = true"
open(p, "w", encoding="utf-8").write("\n".join(out) + "\n")
PYEOF
    run_law "$d" 3 E3_UNPROVEN_IN_OK
}

# ------------------------------------------------------------------ luật 7
case_law7() {
    local d="$1"
    copy_repo "$d"
    run_law "$d" 7 || return 1
    echo "    đối chứng dương: luật 7 XANH trên bản copy"
    # phá: bỏ một cột của dòng N3 trong **khối DOD** (D2-118B; `D2-372`: bản trích nguồn v1/v2 đã
    # bỏ, luật 7 giờ kiểm khối `scope=kt76-criteria.txt` của `K6-DOD.md`)
    "$PY" - "$d" <<'PYEOF'
import sys
p = sys.argv[1] + "/agent/reports/K6-DOD.md"
lines = open(p, encoding="utf-8").read().splitlines()
out = []
for line in lines:
    if line.startswith("N3 |"):
        cells = line.split("|")
        line = "|".join(cells[:-2] + cells[-1:])
    out.append(line)
open(p, "w", encoding="utf-8").write("\n".join(out) + "\n")
PYEOF
    run_law "$d" 7 E7_COLUMN_MISMATCH
}

# ------------------------------------------------------------------ luật 8
case_law8() {
    local d="$1"
    mkdir -p "$d/test/rules" "$d/tools" "$d/agent/JOURNAL" "$d/agent/reports"
    cp "$ROOT/tools/verify-numbers.py" "$d/tools/"
    cp "$RULES/verify-script-regressions.txt" "$RULES/numbers-policy.toml" \
       "$RULES/counters.toml" "$RULES/criteria.toml" "$d/test/rules/"
    # đối chứng dương: verifier nguyên bản ⇒ self-test XANH (13/13 ca ĐỎ đúng mã).
    "$PY" "$d/tools/verify-numbers.py" --root "$d" --self-test >/dev/null 2>&1 || {
        echo "    (self-test nguyên bản KHÔNG xanh)" >&2
        return 1
    }
    echo "    đối chứng dương: self-test XANH trên verifier nguyên bản"
    # phá: **làm yếu verifier** (miễn số thập phân `x.y` — đúng lỗi D2-117) ⇒ ca cũ xanh ⇒ ĐỎ.
    "$PY" - "$d" <<'PYEOF'
import sys
p = sys.argv[1] + "/tools/verify-numbers.py"
s = open(p, encoding="utf-8").read()
needle = "ALLOW = [\n"
assert needle in s, "không thấy ALLOW"
s = s.replace(needle, needle + '    (re.compile(r"^\\d+\\.\\d+$"), "ca pha selfbreak: miem x.y"),\n', 1)
open(p, "w", encoding="utf-8").write(s)
PYEOF
    local out rc
    out="$("$PY" "$d/tools/verify-numbers.py" --root "$d" --self-test 2>&1)"
    rc=$?
    if [ "$rc" -eq 0 ]; then
        echo "    (verifier bị làm yếu nhưng self-test vẫn XANH)" >&2
        return 1
    fi
    printf '%s\n' "$out" | grep -q "E8_CASE_GREEN" || {
        echo "    (self-test ĐỎ nhưng không phải vì ca cũ xanh → E8_CASE_GREEN)" >&2
        return 1
    }
    return 0
}

echo "TAP version 13"
echo "1..5"
# **KT-476** — canh **chính cơ chế copy**: bản copy phải lấy **index**, không lấy working tree.
# Có răng (hai vế): (i) tệp **chưa `git add`** không được xuất hiện trong bản copy; (ii) nội dung
# một tệp tracked trong bản copy phải bằng `git show :<đường-dẫn>`, không phải bản đang sửa dở.
# Không tính vào TAP `1..5` (5 ca luật giữ nguyên); đỏ ở đây ⇒ exit 1.
copy_check() {
    local dst="$SCRATCH/copy-check" bad=""
    printf 'chi-thuoc-working-tree\n' >"$PROBE"
    copy_repo "$dst"
    rm -f "$PROBE"
    if [ -e "$dst/agent/reports/kt476-index-probe.md" ]; then
        bad="tệp chưa 'git add' bị chép vào bản copy"
    fi
    "$PY" - "$ROOT" "$dst" <<'PYEOF' || bad="${bad:+$bad; }agent/STATE.md trong bản copy KHÁC index"
import subprocess
import sys

root, dst = sys.argv[1], sys.argv[2]
want = subprocess.run(["git", "-C", root, "show", ":agent/STATE.md"],
                      capture_output=True, check=True).stdout
with open(dst + "/agent/STATE.md", "rb") as fh:
    got = fh.read()
sys.exit(0 if want == got else 1)
PYEOF
    if [ -n "$bad" ]; then
        echo "not ok - bản copy lấy INDEX: $bad" >&2
        return 1
    fi
    echo "# selfbreak: bản copy lấy INDEX (0 tệp working-tree-only, 0 bản nháp chưa add)"
    return 0
}
if ! copy_check; then
    fail=$((fail + 1))
fi
check_case "luat 1: số dạng key=value ở prose ⇒ ĐỎ (E1_NUMBER_ASSIGNED)" case_law1
check_case "luat 2: báo cáo commit trước log ⇒ ĐỎ (E2_ORDER)" case_law2
check_case "luat 3: bộ đếm proven=false nằm trong khối ok ⇒ ĐỎ (E3_UNPROVEN_IN_OK)" case_law3
check_case "luat 7: bản trích bỏ một cột ⇒ ĐỎ (E7_COLUMN_MISMATCH)" case_law7
check_case "luat 8: verifier bị làm yếu ⇒ self-test ĐỎ (E8_CASE_GREEN)" case_law8

AFTER="$(hash_real_tree)"
if [ "$BEFORE" = "$AFTER" ]; then
    echo "ok - md5 cây thật KHÔNG đổi trước/sau ($BEFORE)"
else
    echo "not ok - md5 cây thật ĐÃ ĐỔI: trước=$BEFORE sau=$AFTER"
    fail=$((fail + 1))
fi
if [ "$fail" -ne 0 ]; then
    echo "# selfbreak: $fail lỗi / $total ca"
    exit 1
fi
echo "# selfbreak: $total/$total ca phá ĐỎ đúng mã; cây thật không đổi"
exit 0
