#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
"""K6R-03 — máy kiểm **bằng chứng K6 đã tái neo vào cây hiện tại** (fail-closed).

Vì sao có tệp này
-----------------
Chứng chỉ K6 (`agent/reports/K6-CLOSURE.md`) gắn ảnh `a0287e4b…` / cây `f4d1dd5f` (2026-11-18).
Từ đó tới HEAD đã hơn một nghìn sáu trăm commit (Đại tu kiến trúc + GĐ 4.5/5/6), nên mọi tuyên bố
"K6 đạt" phải kèm cây/ảnh — và không được tái dùng bằng chứng cũ cho HEAD (`AGENTS.md` §6.3).
`agent/JOURNAL/K6-EVIDENCE-CURRENT.md` là bảng tái neo: 6 tiêu chí cổng OD-K6-2, 8 hạng mục C1..C8,
dòng S1 và 7 lỗi v1 N1..N7, mỗi dòng có trạng thái + `đường/dẫn:tệp:dòng` **có thật trên cây**.

Tệp này kiểm đúng ba thứ (không kiểm lại phép đo)
-------------------------------------------------
1. **Đủ mã**: đúng một dòng cho mỗi mã bắt buộc — `G1..G6` (6 tiêu chí cổng), `C1..C8` (8 hạng
   mục), `S1`, `N1..N7` (7 lỗi v1). Thiếu ⇒ `E_MISSING_CODE`; trùng ⇒ `E_DUPLICATE_CODE`.
2. **Trạng thái hợp lệ**: cột trạng thái phải là đúng một trong `ĐẠT`, `MỘT PHẦN`, `KHÔNG`,
   `N/A`. Khác/rỗng ⇒ `E_BAD_STATUS`.
3. **Bằng chứng tồn tại**: cột bằng chứng phải có **ít nhất một** mã đường dẫn trong dấu backtick;
   mọi đường dẫn dạng `path[:dòng]` / `path:dòng-dòng` phải trỏ tới **tệp thật** dưới gốc repo;
   số dòng (nếu có) phải nằm trong tệp. Thiếu mã đường dẫn ⇒ `E_EVIDENCE_MISSING`; tệp không có
   ⇒ `E_EVIDENCE_PATH`; dòng ngoài phạm vi ⇒ `E_EVIDENCE_LINE`.

Giới hạn (ghi rõ để không ai đọc quá lời)
-----------------------------------------
Máy kiểm chứng minh **bảng có đủ dòng, trạng thái đúng tập, và các trích dẫn trỏ tới tệp/dòng có
thật**. Nó **không** xác thực lại phép đo: không chạy QEMU/cargo, không kiểm nội dung dòng có đúng
bằng chứng hay không, không thay T2 và **không** cấp lại chứng nhận K6. Nó cũng không đọc lịch sử
git — người sửa tệp vẫn có thể sửa trích dẫn; thứ chặn việc đó là review, không phải tệp này.

Dùng
----
    python3.12 tools/check-k6-evidence.py --root <REPO_ROOT>
    python3.12 tools/check-k6-evidence.py --selftest    # số ca chốt bởi SELFTEST_CASES_EXPECTED
    python3.12 tools/check-k6-evidence.py --doc <tệp>   # kiểm một tệp cụ thể (mặc định: bảng K6)

Exit: 0 = xanh; 1 = có lỗi (fail-closed); 2 = dùng sai.
"""

from __future__ import annotations

import argparse
import re
import sys
import tempfile
from dataclasses import dataclass, field
from pathlib import Path

# --------------------------------------------------------------------------- hằng số

DOC_REL = "agent/JOURNAL/K6-EVIDENCE-CURRENT.md"

GATE_CODES = [f"G{i}" for i in range(1, 7)]
C_CODES = [f"C{i}" for i in range(1, 9)]
N_CODES = [f"N{i}" for i in range(1, 8)]
REQUIRED_CODES = GATE_CODES + C_CODES + ["S1"] + N_CODES  # 22 mã

ALLOWED_STATUS = ("ĐẠT", "MỘT PHẦN", "KHÔNG", "N/A")
STATUS_KEY = {"ĐẠT": "dat", "MỘT PHẦN": "mot_phan", "KHÔNG": "khong", "N/A": "na"}

SELFTEST_CASES_EXPECTED = 12

RE_CODE = re.compile(r"^(G[1-6]|C[1-8]|S1|N[1-7])$")
RE_TOKEN = re.compile(r"`([^`]+)`")
RE_PATH_LINE = re.compile(r"^(.*?):([0-9]+)(?:-([0-9]+))?$")


# --------------------------------------------------------------------------- dữ liệu

@dataclass
class Issue:
    code: str
    line: int
    message: str


@dataclass
class Row:
    code: str
    status: str
    evidence: str
    lineno: int


@dataclass
class Report:
    rows: dict[str, Row] = field(default_factory=dict)
    issues: list[Issue] = field(default_factory=list)

    def fail(self, code: str, lineno: int, message: str) -> None:
        self.issues.append(Issue(code, lineno, message))


# --------------------------------------------------------------------------- kiểm một tệp

def _split_row(line: str) -> list[str]:
    """Tách hàng bảng Markdown thành các ô (bỏ ống đầu/cuối)."""
    body = line.strip()
    if body.startswith("|"):
        body = body[1:]
    if body.endswith("|"):
        body = body[:-1]
    return [cell.strip() for cell in body.split("|")]


def _path_tokens(evidence: str) -> list[str]:
    """Các token trong backtick có dạng đường dẫn (chứa '/')."""
    out: list[str] = []
    for token in RE_TOKEN.findall(evidence):
        token = token.strip()
        if "/" not in token:
            continue
        if token.startswith(("http://", "https://")):
            continue
        out.append(token)
    return out


def _file_lines(path: Path) -> int:
    data = path.read_bytes()
    # Đếm dòng theo byte: tệp log có thể không phải UTF-8 hợp lệ; '\n' là mốc ổn định.
    if not data:
        return 1
    return data.count(b"\n") + (0 if data.endswith(b"\n") else 1)


def _check_evidence(root: Path, row: Row, report: Report) -> None:
    tokens = _path_tokens(row.evidence)
    if not tokens:
        report.fail("E_EVIDENCE_MISSING", row.lineno, f"{row.code}: cột bằng chứng không có `path[:dòng]` nào")
        return
    for token in tokens:
        matched = RE_PATH_LINE.match(token)
        if matched:
            raw_path, start_s, end_s = matched.group(1), matched.group(2), matched.group(3)
        else:
            raw_path, start_s, end_s = token, None, None
        raw_path = raw_path.strip()
        if raw_path.startswith("./"):
            raw_path = raw_path[2:]
        if not raw_path:
            report.fail("E_EVIDENCE_PATH", row.lineno, f"{row.code}: đường dẫn rỗng trong `{token}`")
            continue
        path = root / raw_path
        if not path.is_file():
            kind = "thư mục" if path.is_dir() else "không tồn tại"
            report.fail("E_EVIDENCE_PATH", row.lineno, f"{row.code}: `{raw_path}` {kind} (token `{token}`)")
            continue
        if start_s is None:
            continue
        lines = _file_lines(path)
        start = int(start_s)
        end = int(end_s) if end_s is not None else start
        if start < 1 or end < start or end > lines:
            report.fail(
                "E_EVIDENCE_LINE",
                row.lineno,
                f"{row.code}: `{raw_path}` có {lines} dòng, trích `{token}` ngoài phạm vi",
            )


def check_text(root: Path, text: str) -> Report:
    report = Report()
    for lineno, line in enumerate(text.splitlines(), start=1):
        stripped = line.strip()
        if not stripped.startswith("|"):
            continue
        cells = _split_row(stripped)
        if not cells:
            continue
        code = cells[0].strip().strip("`").strip()
        if not RE_CODE.match(code):
            continue
        if len(cells) < 5:
            report.fail("E_ROW_FORMAT", lineno, f"{code}: hàng bảng cần ≥5 ô (mã|tiêu chí|trạng thái|bằng chứng|ghi chú), có {len(cells)}")
            continue
        if code in report.rows:
            report.fail("E_DUPLICATE_CODE", lineno, f"{code}: mã xuất hiện lần thứ hai (dòng đầu {report.rows[code].lineno})")
            continue
        status = cells[2]
        row = Row(code=code, status=status, evidence=cells[3], lineno=lineno)
        report.rows[code] = row
        if status not in ALLOWED_STATUS:
            report.fail(
                "E_BAD_STATUS",
                lineno,
                f"{code}: trạng thái `{status}` không thuộc {{{', '.join(ALLOWED_STATUS)}}}",
            )
        _check_evidence(root, row, report)

    for code in REQUIRED_CODES:
        if code not in report.rows:
            report.fail("E_MISSING_CODE", 0, f"thiếu dòng bắt buộc `{code}`")
    return report


# --------------------------------------------------------------------------- in / chạy

def _summary(report: Report) -> str:
    counts = {key: 0 for key in STATUS_KEY.values()}
    for row in report.rows.values():
        key = STATUS_KEY.get(row.status)
        if key:
            counts[key] += 1
    return (
        f"# k6-evidence: rows={len(report.rows)} codes={len(REQUIRED_CODES)} "
        f"dat={counts['dat']} mot_phan={counts['mot_phan']} khong={counts['khong']} na={counts['na']} "
        f"errors={len(report.issues)}"
    )


def _print_issues(report: Report) -> None:
    for issue in report.issues:
        where = f"dòng {issue.line}" if issue.line else "toàn tệp"
        print(f"{issue.code}: {issue.message} ({where})")


def run(root: Path, doc: Path) -> int:
    if not doc.is_file():
        print(f"E_DOC_MISSING: không thấy `{doc}`", file=sys.stderr)
        return 2
    report = check_text(root, doc.read_text(encoding="utf-8", errors="replace"))
    _print_issues(report)
    print(_summary(report))
    return 0 if not report.issues else 1


# --------------------------------------------------------------------------- selftest

def _fake_tree(root: Path) -> None:
    files = {
        "test/a.sh": 10,
        "lib/b.rs": 20,
        "agent/reports/x.md": 5,
    }
    for rel, lines in files.items():
        path = root / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text("\n".join(f"dòng {i}" for i in range(1, lines + 1)) + "\n", encoding="utf-8")


def _row(code: str, status: str = "ĐẠT", ev: str = "`test/a.sh:3`") -> str:
    return f"| `{code}` | tiêu chí {code} | {status} | {ev} | ghi chú |"


def _doc(rows: list[str], extra: str = "") -> str:
    return "# bảng thử\n\n" + extra + "\n".join(rows) + "\n"


def _base_rows() -> list[str]:
    rows = []
    for code in REQUIRED_CODES:
        if code == "N5":
            rows.append(_row(code, "N/A", "`lib/b.rs:2`"))
        else:
            rows.append(_row(code))
    return rows


@dataclass
class Case:
    name: str
    text: str
    expected: set[str]


def _cases(root: Path) -> list[Case]:
    good = _base_rows()

    missing = [r for r in good if r != _row("C7")]
    bad_status = [r.replace("| `C3` | tiêu chí C3 | ĐẠT |", "| `C3` | tiêu chí C3 | ĐẠT RỒI |") for r in good]
    no_evidence = [r.replace("| `C4` | tiêu chí C4 | ĐẠT | `test/a.sh:3` |", "| `C4` | tiêu chí C4 | ĐẠT | không có |") for r in good]
    bad_path = [r.replace("| `C5` | tiêu chí C5 | ĐẠT | `test/a.sh:3` |", "| `C5` | tiêu chí C5 | ĐẠT | `test/khong-ton-tai.sh:1` |") for r in good]
    bad_line = [r.replace("| `C6` | tiêu chí C6 | ĐẠT | `test/a.sh:3` |", "| `C6` | tiêu chí C6 | ĐẠT | `test/a.sh:999` |") for r in good]
    duplicated = good + [_row("G1")]
    empty_row = [r.replace("| `S1` | tiêu chí S1 | ĐẠT | `test/a.sh:3` | ghi chú |", "| `S1` | tiêu chí S1 |  |  | ghi chú |") for r in good]
    one_bad = [r.replace("| `G2` | tiêu chí G2 | ĐẠT | `test/a.sh:3` |", "| `G2` | tiêu chí G2 | ĐẠT | `test/a.sh:3` + `test/nope.sh:1` |") for r in good]
    range_ok = [r.replace("| `G3` | tiêu chí G3 | ĐẠT | `test/a.sh:3` |", "| `G3` | tiêu chí G3 | ĐẠT | `test/a.sh:2-4` |") for r in good]
    path_only = [r.replace("| `G4` | tiêu chí G4 | ĐẠT | `test/a.sh:3` |", "| `G4` | tiêu chí G4 | ĐẠT | `lib/b.rs` |") for r in good]

    return [
        Case("dương — đủ 22 mã, đủ trạng thái, bằng chứng thật", _doc(good), set()),
        Case("thiếu mã C7", _doc(missing), {"E_MISSING_CODE"}),
        Case("trạng thái lạ", _doc(bad_status), {"E_BAD_STATUS"}),
        Case("không có bằng chứng", _doc(no_evidence), {"E_EVIDENCE_MISSING"}),
        Case("đường dẫn không tồn tại", _doc(bad_path), {"E_EVIDENCE_PATH"}),
        Case("dòng ngoài phạm vi", _doc(bad_line), {"E_EVIDENCE_LINE"}),
        Case("mã trùng", _doc(duplicated), {"E_DUPLICATE_CODE"}),
        Case("dòng có ô trạng thái/bằng chứng rỗng", _doc(empty_row), {"E_BAD_STATUS", "E_EVIDENCE_MISSING"}),
        Case("một bằng chứng sai trong nhiều bằng chứng", _doc(one_bad), {"E_EVIDENCE_PATH"}),
        Case("dòng trống xen giữa vẫn đọc đúng", _doc(good, extra="\n\nvăn xuôi\n\n"), set()),
        Case("khoảng dòng hợp lệ", _doc(range_ok), set()),
        Case("chỉ đường dẫn, không số dòng", _doc(path_only), set()),
    ]


def selftest() -> int:
    failures = 0
    with tempfile.TemporaryDirectory(prefix="k6-evidence-selftest.") as tmp:
        root = Path(tmp)
        _fake_tree(root)
        cases = _cases(root)
        for idx, case in enumerate(cases, start=1):
            report = check_text(root, case.text)
            got = {issue.code for issue in report.issues}
            ok = got == case.expected
            if ok:
                print(f"ok {idx} - {case.name}")
            else:
                failures += 1
                print(f"not ok {idx} - {case.name}: cần {sorted(case.expected)}, thấy {sorted(got)}")
                for issue in report.issues:
                    print(f"#   {issue.code}: {issue.message} (dòng {issue.line})")
        total = len(cases)
        if total != SELFTEST_CASES_EXPECTED:
            print(f"not ok - số ca {total} != SELFTEST_CASES_EXPECTED {SELFTEST_CASES_EXPECTED}")
            failures += 1
        print(f"SELFTEST {'OK' if failures == 0 else 'FAIL'} cases={total - failures}/{SELFTEST_CASES_EXPECTED}")
    return 0 if failures == 0 else 1


# --------------------------------------------------------------------------- main

def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description="Kiểm bảng bằng chứng K6 trên cây hiện tại (fail-closed).")
    ap.add_argument("--root", default=None, help="gốc repo (mặc định: hai cấp trên tệp này)")
    ap.add_argument("--doc", default=None, help=f"tệp cần kiểm (mặc định: {DOC_REL})")
    ap.add_argument("--selftest", action="store_true", help=f"chạy {SELFTEST_CASES_EXPECTED} ca, không đọc cây thật")
    args = ap.parse_args(argv)

    if args.selftest:
        return selftest()
    root = Path(args.root).resolve() if args.root else Path(__file__).resolve().parent.parent
    doc = Path(args.doc).resolve() if args.doc else root / DOC_REL
    return run(root, doc)


if __name__ == "__main__":
    sys.exit(main())
