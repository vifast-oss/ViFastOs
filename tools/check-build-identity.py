#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
"""KT-689 — máy kiểm **danh tính build** của bằng chứng đã commit (nợ **P20**).

Vì sao có tệp này
-----------------
Nợ `P20` (`AGENTS.md` §6.3): `sha256` của ảnh **phụ thuộc thư mục build** — cùng `build-inputs`
vẫn ra sha khác nhau giữa hai thư mục, nên sha ảnh **không** dùng làm danh tính xuyên thư mục.
Danh tính bền là dòng `# build: algo=… inputs=… dirty=…`. Nhưng cho tới `KT-689` **không** có
máy kiểm nào bắt tệp bằng chứng phải mang dòng ấy, cũng không có gì chặn việc nhận bằng chứng
`dirty=1` như bằng chứng sạch. Hệ quả: một `summary.log`/`STATUS.md` không có danh tính vẫn
được đọc như bằng chứng nghiệm thu, và người đọc không biết nó đo trên cây nào/sạch hay bẩn.

Phạm vi quét (danh sách **đóng**, không quét cả cây)
---------------------------------------------------
    agent/JOURNAL/nightly/*/summary.log
    agent/JOURNAL/nightly/*/manifest.tsv
    agent/JOURNAL/k6r02/*.log
    agent/reports/STATUS.md

Luật
----
1. **Mọi** dòng `# build:` trong các tệp trên phải khớp `algo=` (không rỗng), `inputs=` (đúng
   16 chữ số hex **thường**), `dirty=` (`0`/`1`). Khoá phụ (ví dụ `rev=`) được phép — dòng danh
   tính trong ảnh có chúng — nhưng dòng không phân tích được thành cặp `k=v` là **ĐỎ**.
2. Tệp **nhận chứng** = `summary.log` có `# result=PASS`, và `STATUS.md` (tệp trạng thái luôn
   được đọc như bằng chứng hiện hành):
   - **thiếu** dòng `# build:` ⇒ ĐỎ `E_BUILD_MISSING`;
   - `dirty=1` ⇒ ĐỎ `E_BUILD_DIRTY` — trừ khi tệp nằm trong `tools/build-identity-allow.txt`
     (mỗi dòng `path<TAB>lý do`, đường dẫn **chính xác**, không glob).
3. Hai dòng `# build:` trong cùng tệp mà khác nhau (`algo`/`inputs`/`dirty`) ⇒ ĐỎ `E_BUILD_MULTI`:
   một tệp không thể là bằng chứng của **hai** danh tính.

Allowlist (`tools/build-identity-allow.txt`)
-------------------------------------------
Chỉ dành cho **bằng chứng lịch sử đã biết** (ví dụ một lượt nightly cũ chạy trên cây bẩn có lý
do). Mỗi mục là **một đường dẫn cụ thể + lý do**; ký tự glob ⇒ ĐỎ `E_ALLOW_PATTERN`; mục không
dùng tới chỉ **cảnh báo** (in ra, không ĐỎ). Không có cơ chế "allow theo thư mục/đuôi".

Fail-closed
-----------
Thiếu nhóm tệp (ví dụ mất cả `agent/JOURNAL/k6r02/*.log`) ⇒ ĐỎ `E_GROUP_EMPTY`: bằng chứng biến
mất thì máy kiểm không được im lặng PASS. Tệp không đọc được ⇒ ĐỎ. Không có git/nhóm không tồn
tại ⇒ ĐỎ.

Giới hạn (ghi rõ để không ai đọc quá lời)
----------------------------------------
Máy kiểm chứng minh **dòng danh tính có mặt và đúng khuôn**, và **không nhận** bằng chứng
`dirty=1`. Nó **không** kiểm `inputs=` có khớp cây hiện tại (việc đó là của `test/boot/build-rev.sh`
+ `algo-strict.sh` ở đường đo), không chạy lại build/QEMU, và không cấp lại chứng nhận nghiệm thu.

Dùng
----
    python3.12 tools/check-build-identity.py --root <REPO_ROOT>
    python3.12 tools/check-build-identity.py --selftest   # 14 ca, thuần thư mục tạm, 0 QEMU

Exit: 0 = xanh; 1 = có mã ĐỎ (fail-closed); 2 = dùng sai.
"""

from __future__ import annotations

import argparse
import re
import sys
import tempfile
from pathlib import Path

# --------------------------------------------------------------------------- hằng số

ALLOW_REL = "tools/build-identity-allow.txt"

# Danh sách **đóng** các tệp bằng chứng phải kiểm. Mở rộng danh sách = mở rộng phạm vi bằng
# chứng ⇒ phải sửa tệp này cùng lúc (và cập nhật hằng `SELFTEST_CASES_EXPECTED` nếu thêm luật).
GROUPS: tuple[tuple[str, str], ...] = (
    ("nightly-summary", "agent/JOURNAL/nightly/*/summary.log"),
    ("nightly-manifest", "agent/JOURNAL/nightly/*/manifest.tsv"),
    ("k6r02-log", "agent/JOURNAL/k6r02/*.log"),
    ("status", "agent/reports/STATUS.md"),
)

RE_BUILD_LINE = re.compile(r"^[ \t]*#[ \t]*build:(?P<rest>.*)$")
RE_PAIR = re.compile(r"([A-Za-z_][A-Za-z0-9_]*)=(\S*)")
RE_INPUTS = re.compile(r"^[0-9a-f]{16}$")
RE_RESULT_PASS = re.compile(r"^#[ \t]*result=PASS[ \t]*$")
GLOB_CHARS = frozenset("*?[")

SELFTEST_CASES_EXPECTED = 16


# --------------------------------------------------------------------------- kết quả


class Result:
    def __init__(self) -> None:
        self.fails: list[str] = []
        self.notes: list[str] = []

    def fail(self, code: str, detail: str) -> None:
        self.fails.append(f"{code}: {detail}")

    def note(self, text: str) -> None:
        self.notes.append(text)

    def codes(self) -> list[str]:
        return [f.split(":", 1)[0] for f in self.fails]


# --------------------------------------------------------------------------- allowlist


def load_allowlist(root: Path) -> tuple[dict[str, str], Result]:
    """Đọc allowlist: `path<TAB>lý do`. Trả (path → lý do, kết quả lỗi/cảnh báo)."""
    res = Result()
    allow: dict[str, str] = {}
    path = root / ALLOW_REL
    if not path.is_file():
        res.note(f"ALLOW_ABSENT: không có {ALLOW_REL} — không có ngoại lệ nào được áp")
        return allow, res
    try:
        text = path.read_text(encoding="utf-8", errors="replace")
    except OSError as exc:
        res.fail("E_ALLOW_READ", f"không đọc được {ALLOW_REL}: {exc}")
        return allow, res
    for lineno, raw in enumerate(text.splitlines(), 1):
        line = raw.rstrip()
        if not line.strip() or line.lstrip().startswith("#"):
            continue
        if "\t" not in line:
            res.fail("E_ALLOW_FORMAT", f"{ALLOW_REL}:{lineno}: cần `path<TAB>lý do`, nhận `{line[:80]}`")
            continue
        rel, reason = line.split("\t", 1)
        rel, reason = rel.strip(), reason.strip()
        if GLOB_CHARS & set(rel):
            res.fail("E_ALLOW_PATTERN", f"{ALLOW_REL}:{lineno}: `{rel}` là pattern — chỉ nhận đường dẫn chính xác")
            continue
        if rel.startswith("/") or ".." in Path(rel).parts:
            res.fail("E_ALLOW_PATH", f"{ALLOW_REL}:{lineno}: `{rel}` phải là đường dẫn tương đối trong repo")
            continue
        if not reason:
            res.fail("E_ALLOW_REASON", f"{ALLOW_REL}:{lineno}: `{rel}` thiếu lý do — mọi miễn trừ phải có lý do")
            continue
        if rel in allow:
            res.fail("E_ALLOW_DUP", f"{ALLOW_REL}:{lineno}: `{rel}` khai hai lần")
            continue
        allow[rel] = reason
    return allow, res


# --------------------------------------------------------------------------- kiểm một tệp


def parse_build_line(rest: str) -> tuple[dict[str, str], list[str]]:
    """Parse phần sau `# build:` thành cặp `k=v`; trả (dict, lỗi cấu trúc)."""
    pairs = RE_PAIR.findall(rest)
    errors: list[str] = []
    if not pairs:
        return {}, ["không có cặp `khoá=giá trị` nào"]
    values: dict[str, str] = {}
    for key, value in pairs:
        prev = values.get(key)
        if prev is not None and prev != value:
            errors.append(f"`{key}` xuất hiện hai lần với hai giá trị ({prev!r} ≠ {value!r})")
            continue
        values[key] = value
    return values, errors


def validate_build(values: dict[str, str], where: str) -> list[str]:
    """Kiểm ba khoá bắt buộc của dòng danh tính; trả danh sách lỗi (`MÃ: chi tiết`)."""
    fails: list[str] = []
    if "algo" not in values:
        fails.append(f"E_BUILD_ALGO_MISSING: {where}: thiếu `algo=`")
    elif not values["algo"]:
        fails.append(f"E_BUILD_ALGO_EMPTY: {where}: `algo=` rỗng")
    elif values["algo"] == "unknown":
        # `algo=unknown` là giá trị **được phép ghi** khi writer không đọc được định nghĩa dấu vân
        # tay (`tools/nightly-report.py` ghi nó thay vì bịa). Nó **không** phải danh tính ⇒ ĐỎ,
        # nhưng bằng **mã riêng** để người đọc biết đây là "máy không biết", không phải "sai cú
        # pháp" (fail-closed, không im lặng nhận bằng chứng thiếu danh tính).
        fails.append(f"E_BUILD_ALGO_UNKNOWN: {where}: `algo=unknown` — writer không đọc được `algo` của định nghĩa dấu vân tay")
    if "inputs" not in values:
        fails.append(f"E_BUILD_INPUTS_MISSING: {where}: thiếu `inputs=`")
    elif values["inputs"] == "unknown":
        fails.append(f"E_BUILD_INPUTS_UNKNOWN: {where}: `inputs=unknown` — không tính được build-inputs, bằng chứng không có danh tính bền")
    elif not RE_INPUTS.match(values["inputs"]):
        fails.append(
            f"E_BUILD_INPUTS: {where}: `inputs={values['inputs']}` không đúng 16 chữ số hex thường"
        )
    if "dirty" not in values:
        fails.append(f"E_BUILD_DIRTY_MISSING: {where}: thiếu `dirty=`")
    elif values["dirty"] not in ("0", "1"):
        fails.append(f"E_BUILD_DIRTY_VALUE: {where}: `dirty={values['dirty']}` không thuộc {{0,1}}")
    return fails


def is_receipt(group: str, lines: list[str]) -> bool:
    """Tệp **nhận chứng**: `summary.log` có `# result=PASS`, hoặc `STATUS.md`."""
    if group == "status":
        return True
    if group == "nightly-summary":
        return any(RE_RESULT_PASS.match(line) for line in lines)
    return False


def check_root(root: Path) -> Result:
    res = Result()
    allow, allow_res = load_allowlist(root)
    res.fails.extend(allow_res.fails)
    res.notes.extend(allow_res.notes)

    scanned: list[tuple[str, str, Path]] = []
    for group, pattern in GROUPS:
        matched = sorted(p for p in root.glob(pattern) if p.is_file())
        if not matched:
            res.fail("E_GROUP_EMPTY", f"nhóm `{group}` không có tệp nào khớp `{pattern}` — bằng chứng biến mất")
            continue
        for path in matched:
            scanned.append((group, path.relative_to(root).as_posix(), path))

    used: set[str] = set()
    n_receipt = 0
    n_build = 0
    for group, rel, path in scanned:
        try:
            text = path.read_text(encoding="utf-8", errors="replace")
        except OSError as exc:
            res.fail("E_EVIDENCE_READ", f"{rel}: không đọc được: {exc}")
            continue
        lines = text.splitlines()
        receipt = is_receipt(group, lines)
        if receipt:
            n_receipt += 1
        found: list[dict[str, str]] = []
        for lineno, line in enumerate(lines, 1):
            m = RE_BUILD_LINE.match(line)
            if not m:
                continue
            n_build += 1
            where = f"{rel}:{lineno}"
            values, errors = parse_build_line(m.group("rest"))
            for err in errors:
                res.fail("E_BUILD_FORMAT", f"{where}: {err}")
            for fail in validate_build(values, where):
                res.fails.append(fail)
            if values:
                found.append(values)

        triples = {(v.get("algo", ""), v.get("inputs", ""), v.get("dirty", "")) for v in found}
        if len(triples) > 1:
            res.fail("E_BUILD_MULTI", f"{rel}: {len(found)} dòng `# build:` khác nhau — một tệp không thể có hai danh tính")

        if not receipt:
            continue
        if not found:
            if rel in allow:
                used.add(rel)
                res.note(f"ALLOW: {rel} — thiếu dòng `# build:` nhưng nằm trong allowlist ({allow[rel]})")
            else:
                res.fail("E_BUILD_MISSING", f"{rel}: tệp nhận chứng không có dòng `# build: algo=… inputs=… dirty=…`")
            continue
        if any(v.get("dirty") == "1" for v in found):
            if rel in allow:
                used.add(rel)
                res.note(f"ALLOW: {rel} — `dirty=1` nhưng nằm trong allowlist ({allow[rel]})")
            else:
                res.fail("E_BUILD_DIRTY", f"{rel}: tệp nhận chứng có `dirty=1` — cây bẩn không nhận được chứng")

    scanned_paths = {rel for _, rel, _ in scanned}
    for rel, reason in allow.items():
        if rel not in used:
            if rel not in scanned_paths:
                res.note(f"W_ALLOW_OUTSIDE: `{rel}` không thuộc danh sách tệp bằng chứng ({reason})")
            else:
                res.note(f"W_ALLOW_UNUSED: `{rel}` đã allow nhưng không cần ({reason})")

    res.note(
        "BUILD_IDENTITY_TOTALS: files=%d receipts=%d build_lines=%d allow=%d exempt=%d"
        % (len(scanned), n_receipt, n_build, len(allow), len(used))
    )
    return res


# --------------------------------------------------------------------------- selftest

GOOD_BUILD = "# build: algo=kt134-v6 inputs=f9d4b248b7e1d3ee dirty=0\n"
GOOD_SUMMARY = "# nightly run=nightly-20990101-000000-abcdef12 head=abcdef12 dirty=0\n" + GOOD_BUILD + "# result=PASS\n"
GOOD_MANIFEST = "#key\trun_id\tnightly-20990101-000000-abcdef12\n#key\tresult\tPASS\n"
GOOD_K6_LOG = "# parity: total=0 ok=0 not_ok=0 deferred=0\n"
GOOD_STATUS = "# Trạng thái nightly — ViFastOs v2\n\n- kết quả: PASS\n\n" + GOOD_BUILD

SUMMARY_REL = "agent/JOURNAL/nightly/nightly-20990101-000000-abcdef12/summary.log"
MANIFEST_REL = "agent/JOURNAL/nightly/nightly-20990101-000000-abcdef12/manifest.tsv"
K6_REL = "agent/JOURNAL/k6r02/run.log"
STATUS_REL = "agent/reports/STATUS.md"


def _write(root: Path, rel: str, text: str) -> None:
    path = root / rel
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8")


def _fixture(
    scratch: Path,
    name: str,
    *,
    summary: str | None = GOOD_SUMMARY,
    manifest: str | None = GOOD_MANIFEST,
    k6: str | None = GOOD_K6_LOG,
    status: str | None = GOOD_STATUS,
    allow: str | None = None,
) -> Path:
    root = scratch / name
    root.mkdir(parents=True, exist_ok=True)
    if summary is not None:
        _write(root, SUMMARY_REL, summary)
    if manifest is not None:
        _write(root, MANIFEST_REL, manifest)
    if k6 is not None:
        _write(root, K6_REL, k6)
    if status is not None:
        _write(root, STATUS_REL, status)
    if allow is not None:
        _write(root, ALLOW_REL, allow)
    return root


def _expect(scratch: Path, counter: list[int], fails: list[str], name: str, root: Path, want: str | None) -> None:
    counter[0] += 1
    res = check_root(root)
    got = res.codes()
    if want is None:
        if res.fails:
            fails.append(f"(ca {counter[0]} `{name}`) muốn PASS nhưng ĐỎ: {'; '.join(res.fails)}")
        return
    if want not in got:
        fails.append(f"(ca {counter[0]} `{name}`) muốn thấy `{want}`, nhận {got or 'PASS'}")
    if not res.fails:
        fails.append(f"(ca {counter[0]} `{name}`) muốn ĐỎ `{want}` nhưng máy kiểm PASS")


def _allow_entry(rel: str, reason: str = "bằng chứng lịch sử trước KT-689") -> str:
    return f"{rel}\t{reason}\n"


def selftest() -> int:
    fails: list[str] = []
    counter = [0]
    with tempfile.TemporaryDirectory(prefix="kt689-build-identity-selftest.") as tmp:
        scratch = Path(tmp)
        try:
            # 1) ĐỐI CHỨNG DƯƠNG — một máy kiểm luôn-ĐỎ cũng "qua" mọi ca âm, nên phải có ca này.
            _expect(scratch, counter, fails, "positive", _fixture(scratch, "positive"), None)

            # 2) tệp nhận chứng thiếu dòng danh tính
            _expect(
                scratch,
                counter,
                fails,
                "missing-line",
                _fixture(scratch, "missing-line", summary="# nightly run=r1 head=abcdef12 dirty=0\n# result=PASS\n"),
                "E_BUILD_MISSING",
            )

            # 3) tệp nhận chứng khai `dirty=1`
            _expect(
                scratch,
                counter,
                fails,
                "dirty",
                _fixture(scratch, "dirty", summary=GOOD_SUMMARY.replace("dirty=0", "dirty=1")),
                "E_BUILD_DIRTY",
            )

            # 4) `dirty=1` **có** allowlist (một đường dẫn cụ thể + lý do) ⇒ được nhận, có in lý do
            _expect(
                scratch,
                counter,
                fails,
                "allowlist",
                _fixture(
                    scratch,
                    "allowlist",
                    summary=GOOD_SUMMARY.replace("dirty=0", "dirty=1"),
                    allow=_allow_entry(SUMMARY_REL),
                ),
                None,
            )

            # 5) `result=FAIL` **không** phải tệp nhận chứng ⇒ thiếu danh tính không ĐỎ
            _expect(
                scratch,
                counter,
                fails,
                "non-receipt",
                _fixture(scratch, "non-receipt", summary="# nightly run=r1 head=abcdef12 dirty=0\n# result=FAIL\n"),
                None,
            )

            # 6) `algo=` rỗng
            _expect(
                scratch,
                counter,
                fails,
                "algo-empty",
                _fixture(scratch, "algo-empty", summary=GOOD_SUMMARY.replace("algo=kt134-v6", "algo=")),
                "E_BUILD_ALGO_EMPTY",
            )

            # 7) `inputs=` không phải 16 hex thường
            _expect(
                scratch,
                counter,
                fails,
                "inputs-bad",
                _fixture(scratch, "inputs-bad", summary=GOOD_SUMMARY.replace("f9d4b248b7e1d3ee", "F9D4B248B7E1D3EE")),
                "E_BUILD_INPUTS",
            )

            # 8) `dirty=` ngoài {0,1}
            _expect(
                scratch,
                counter,
                fails,
                "dirty-value",
                _fixture(scratch, "dirty-value", summary=GOOD_SUMMARY.replace("dirty=0", "dirty=2")),
                "E_BUILD_DIRTY_VALUE",
            )

            # 9) allowlist dùng pattern thay vì đường dẫn cụ thể
            _expect(
                scratch,
                counter,
                fails,
                "allow-pattern",
                _fixture(
                    scratch,
                    "allow-pattern",
                    summary=GOOD_SUMMARY.replace("dirty=0", "dirty=1"),
                    allow="agent/JOURNAL/nightly/*/summary.log\tlý do mơ hồ\n",
                ),
                "E_ALLOW_PATTERN",
            )

            # 10) mất cả nhóm bằng chứng (không còn log k6r02) ⇒ fail-closed
            _expect(
                scratch,
                counter,
                fails,
                "group-empty",
                _fixture(scratch, "group-empty", k6=None),
                "E_GROUP_EMPTY",
            )

            # 11) hai dòng danh tính khác nhau trong **một** tệp
            two = GOOD_STATUS + "# build: algo=kt134-v6 inputs=0011223344556677 dirty=0\n"
            _expect(scratch, counter, fails, "multi", _fixture(scratch, "multi", status=two), "E_BUILD_MULTI")

            # 12) dòng `# build:` không phân tích được (kể cả ở tệp **không** nhận chứng)
            _expect(
                scratch,
                counter,
                fails,
                "format",
                _fixture(scratch, "format", manifest=GOOD_MANIFEST + "# build: rác không có cặp khoá=giá trị\n"),
                "E_BUILD_FORMAT",
            )

            # 13) allowlist thiếu cột lý do
            _expect(
                scratch,
                counter,
                fails,
                "allow-format",
                _fixture(
                    scratch,
                    "allow-format",
                    summary=GOOD_SUMMARY.replace("dirty=0", "dirty=1"),
                    allow="agent/JOURNAL/nightly/x/summary.log\n",
                ),
                "E_ALLOW_FORMAT",
            )

            # 14) mục allowlist không dùng tới chỉ **cảnh báo** (không đỏ): ca dương + mục thừa.
            _expect(
                scratch,
                counter,
                fails,
                "allow-unused",
                _fixture(
                    scratch,
                    "allow-unused",
                    allow=_allow_entry("agent/reports/STATUS.md"),
                ),
                None,
            )

            # 15) writer ghi `inputs=unknown` (không tính được build-inputs) ⇒ ĐỎ **mã riêng**,
            #     không im lặng nhận. Đây là đường mà `tools/nightly-report.py` ghi khi
            #     `vbrev_prepare_build` không tính được dấu vân tay (KT-689/K6R-04).
            _expect(
                scratch,
                counter,
                fails,
                "inputs-unknown",
                _fixture(scratch, "inputs-unknown", summary=GOOD_SUMMARY.replace(
                    "f9d4b248b7e1d3ee", "unknown")),
                "E_BUILD_INPUTS_UNKNOWN",
            )

            # 16) writer không đọc được `algo` của định nghĩa dấu vân tay ⇒ ĐỎ **mã riêng**.
            _expect(
                scratch,
                counter,
                fails,
                "algo-unknown",
                _fixture(scratch, "algo-unknown", summary=GOOD_SUMMARY.replace(
                    "algo=kt134-v6", "algo=unknown")),
                "E_BUILD_ALGO_UNKNOWN",
            )
        except OSError as exc:
            fails.append(f"hạ tầng tự kiểm hỏng: {exc}")

    if counter[0] != SELFTEST_CASES_EXPECTED:
        fails.append(f"chạy {counter[0]} ca, hằng `SELFTEST_CASES_EXPECTED`={SELFTEST_CASES_EXPECTED} — cập nhật hằng cùng lúc")
    for line in fails:
        print(f"E_SELFTEST: {line}")
    if fails:
        print(f"# build-identity-selftest: cases={counter[0]} FAIL ({len(fails)} lỗi)")
        return 1
    print(f"# build-identity-selftest: cases={counter[0]} PASS (1 dương + {counter[0] - 1} âm, 0 QEMU)")
    return 0


# --------------------------------------------------------------------------- main


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="KT-689 — máy kiểm danh tính build của bằng chứng (fail-closed, chỉ đọc, 0 QEMU).",
    )
    parser.add_argument("--root", default=".", help="gốc repo (mặc định: thư mục hiện tại)")
    parser.add_argument("--selftest", action="store_true", help=f"{SELFTEST_CASES_EXPECTED} ca trong thư mục tạm")
    args = parser.parse_args(argv)

    if args.selftest:
        return selftest()

    root = Path(args.root).resolve()
    if not root.is_dir():
        sys.stderr.write(f"check-build-identity: --root không phải thư mục: {root}\n")
        return 2

    res = check_root(root)
    for line in res.notes:
        if line.startswith(("W_", "ALLOW_ABSENT")):
            print(f"# {line}")
    if res.fails:
        for line in res.fails:
            print(f"E {line}")
        print(f"# build-identity: FAIL ({len(res.fails)} mã đỏ) root={root}")
        return 1
    for line in res.notes:
        if not line.startswith(("W_", "ALLOW_ABSENT")):
            print(f"# {line}")
    print("# build-identity: PASS (danh tính đúng khuôn; không nhận bằng chứng dirty=1)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
