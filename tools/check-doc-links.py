#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
"""KT-735 — checker tài liệu sống: 0 link nội bộ gãy + ngân sách dòng Tầng 1 (D2-371).

Vì sao có tệp này
-----------------
Trước đợt dọn `D2-371`, repo tích tụ 424 link nội bộ gãy và ~950 KiB tệp điều khiển ở Tầng 1,
làm AI agent tốn ngữ cảnh và đọc phải tài liệu v1 đã bị xoá. Checker này chống tái diễn:

1. **Liên kết nội bộ của tài liệu sống (`E_DOC_BROKEN_LINK`)**:
   Quét các tệp sống: `README.md`, `AGENTS.md`, `VISCRIPT.md`, `docs/README.md`,
   `docs/ROADMAP.md`, `docs/hien-trang/**/*.md`, `agent/{STATE,NOW,DEMAND,QUEUE,BLOCKED,DECISIONS}.md`.
   Bỏ qua khối mã rào (` ```...``` `) và URL ngoài (`http://`, `https://`, `mailto:`, `file:`,
   `conversation:`). Mọi liên kết tương đối phải trỏ tới tệp/thư mục tồn tại trong `--root`.
2. **Ngân sách ngữ cảnh Tầng 1 (`E_T1_MISSING`, `E_T1_BUDGET`)**:
   Ba tệp luôn nạp (`AGENTS.md`, `agent/STATE.md`, `agent/NOW.md`) phải tồn tại và có tổng số
   dòng ≤ `T1_LINE_BUDGET` (400 dòng `[TK]`).

Chạy:
    python3.12 tools/check-doc-links.py --root .
    python3.12 tools/check-doc-links.py --selftest

Exit: 0 = xanh, 1 = có vi phạm, 2 = dùng sai.
"""

from __future__ import annotations

import argparse
import os
import re
import sys
import tempfile
from pathlib import Path
from typing import List, Tuple

T1_FILES = ("AGENTS.md", "agent/STATE.md", "agent/NOW.md")
T1_LINE_BUDGET = 400

ACTIVE_EXACT = (
    "README.md",
    "AGENTS.md",
    "VISCRIPT.md",
    "docs/README.md",
    "docs/ROADMAP.md",
    "agent/STATE.md",
    "agent/NOW.md",
    "agent/DEMAND.md",
    "agent/QUEUE.md",
    "agent/BLOCKED.md",
    "agent/DECISIONS.md",
)

MD_LINK_RE = re.compile(r"\]\(([^)\s]+)\)")
EXTERNAL_PREFIXES = ("http://", "https://", "mailto:", "file:", "conversation:")


def collect_active_docs(root: Path) -> List[Path]:
    out: List[Path] = []
    for rel in ACTIVE_EXACT:
        p = root / rel
        if p.is_file():
            out.append(p)
    ht = root / "docs/hien-trang"
    if ht.is_dir():
        for p in sorted(ht.rglob("*.md")):
            if p.is_file():
                out.append(p)
    return out


def strip_fenced_code(text: str) -> List[Tuple[int, str]]:
    """Trả các dòng (1-based) nằm ngoài khối mã rào ```...```."""
    lines: List[Tuple[int, str]] = []
    in_fence = False
    for idx, line in enumerate(text.splitlines(), 1):
        stripped = line.lstrip()
        if stripped.startswith("```"):
            in_fence = not in_fence
            continue
        if not in_fence:
            lines.append((idx, line))
    return lines


def check_repo(root: Path) -> Tuple[List[str], int, int]:
    root = root.resolve()
    errors: List[str] = []

    # 1. Ngân sách ngữ cảnh Tầng 1
    t1_lines = 0
    for rel in T1_FILES:
        p = root / rel
        if not p.is_file():
            errors.append(f"E_T1_MISSING {rel}: thiếu tệp ngữ cảnh Tầng 1")
            continue
        t1_lines += len(p.read_text(encoding="utf-8", errors="replace").splitlines())
    if t1_lines > T1_LINE_BUDGET:
        errors.append(
            f"E_T1_BUDGET Tầng 1 = {t1_lines} dòng > ngưỡng {T1_LINE_BUDGET} dòng "
            f"({', '.join(T1_FILES)})"
        )

    # 2. Liên kết nội bộ trong tài liệu sống
    docs = collect_active_docs(root)
    links_checked = 0
    for doc in docs:
        rel_doc = doc.relative_to(root).as_posix()
        txt = doc.read_text(encoding="utf-8", errors="replace")
        for lineno, line in strip_fenced_code(txt):
            for m in MD_LINK_RE.finditer(line):
                raw = m.group(1)
                if raw.startswith("#") or raw.startswith(EXTERNAL_PREFIXES):
                    continue
                target_str = raw.split("#", 1)[0]
                if not target_str:
                    continue
                links_checked += 1
                target = Path(os.path.normpath(str(doc.parent / target_str)))
                if not target.exists():
                    errors.append(
                        f"E_DOC_BROKEN_LINK {rel_doc}:{lineno}: liên kết gãy `{raw}`"
                    )

    return errors, len(docs), t1_lines


def _write(base: Path, rel: str, content: str) -> None:
    p = base / rel
    p.parent.mkdir(parents=True, exist_ok=True)
    p.write_text(content, encoding="utf-8")


def run_selftest() -> int:
    cases = 0
    fails = 0

    def expect(name: str, ok: bool, detail: str = "") -> None:
        nonlocal cases, fails
        cases += 1
        if ok:
            print(f"ok {cases} - {name}")
        else:
            fails += 1
            print(f"not ok {cases} - {name}: {detail}")

    with tempfile.TemporaryDirectory(prefix="doclinks-selftest-") as td:
        base = Path(td)

        # Ca 1: dương tính sạch
        c1 = base / "c1"
        _write(c1, "AGENTS.md", "# AGENTS\nXem [NOW](agent/NOW.md).\n")
        _write(c1, "agent/STATE.md", "# STATE\n")
        _write(c1, "agent/NOW.md", "# NOW\nXem [map](../docs/README.md).\n")
        _write(c1, "docs/README.md", "# Map\n[web](https://example.com) [#sec](#sec)\n")
        errs, _, _ = check_repo(c1)
        expect("ca 1 (dương): liên kết hợp lệ + T1 dưới ngưỡng", not errs, str(errs))

        # Ca 2: âm tính — link gãy trong docs/hien-trang/
        c2 = base / "c2"
        _write(c2, "AGENTS.md", "# AGENTS\n")
        _write(c2, "agent/STATE.md", "# STATE\n")
        _write(c2, "agent/NOW.md", "# NOW\n")
        _write(c2, "docs/hien-trang/a.md", "Xem [chết](../khong-ton-tai.md).\n")
        errs, _, _ = check_repo(c2)
        expect(
            "ca 2 (âm): link gãy bị bắt đúng E_DOC_BROKEN_LINK",
            any("E_DOC_BROKEN_LINK" in e for e in errs),
            str(errs),
        )

        # Ca 3: dương tính — link trong khối mã rào bỏ qua
        c3 = base / "c3"
        _write(c3, "AGENTS.md", "# AGENTS\n```md\n[mẫu](khong-ton-tai.md)\n```\n")
        _write(c3, "agent/STATE.md", "# STATE\n")
        _write(c3, "agent/NOW.md", "# NOW\n")
        errs, _, _ = check_repo(c3)
        expect("ca 3 (dương): link trong khối mã rào không báo oan", not errs, str(errs))

        # Ca 4: âm tính — vượt ngân sách Tầng 1 (> 400 dòng)
        c4 = base / "c4"
        _write(c4, "AGENTS.md", "\n".join(["x"] * 250) + "\n")
        _write(c4, "agent/STATE.md", "\n".join(["x"] * 100) + "\n")
        _write(c4, "agent/NOW.md", "\n".join(["x"] * 60) + "\n")
        errs, _, _ = check_repo(c4)
        expect(
            "ca 4 (âm): Tầng 1 vượt 400 dòng bị bắt đúng E_T1_BUDGET",
            any("E_T1_BUDGET" in e for e in errs),
            str(errs),
        )

        # Ca 5: âm tính — thiếu tệp Tầng 1
        c5 = base / "c5"
        _write(c5, "AGENTS.md", "# AGENTS\n")
        _write(c5, "agent/STATE.md", "# STATE\n")
        errs, _, _ = check_repo(c5)
        expect(
            "ca 5 (âm): thiếu agent/NOW.md bị bắt đúng E_T1_MISSING",
            any("E_T1_MISSING" in e for e in errs),
            str(errs),
        )

        # Ca 6: âm tính — link gãy có anchor `#muc`
        c6 = base / "c6"
        _write(c6, "AGENTS.md", "# AGENTS\n")
        _write(c6, "agent/STATE.md", "# STATE\n")
        _write(c6, "agent/NOW.md", "Xem [sai](mat-tich.md#muc).\n")
        errs, _, _ = check_repo(c6)
        expect(
            "ca 6 (âm): link gãy kèm anchor bị bắt đúng E_DOC_BROKEN_LINK",
            any("E_DOC_BROKEN_LINK" in e for e in errs),
            str(errs),
        )

    print(f"# doc-links selftest: cases={cases} fails={fails}")
    return 0 if fails == 0 else 1


def main() -> int:
    ap = argparse.ArgumentParser(description="Kiểm link tài liệu sống & ngân sách Tầng 1.")
    ap.add_argument("--root", default=".", help="Gốc repo")
    ap.add_argument("--selftest", action="store_true", help="Chạy 6 ca tự kiểm âm/dương")
    args = ap.parse_args()

    if args.selftest:
        return run_selftest()

    root = Path(args.root).resolve()
    errors, n_docs, t1_lines = check_repo(root)
    if errors:
        for e in errors:
            print(e, file=sys.stderr)
        print(
            f"# doc-links: FAIL docs={n_docs} t1_lines={t1_lines}/{T1_LINE_BUDGET} errors={len(errors)}",
            file=sys.stderr,
        )
        return 1
    print(f"# doc-links: PASS docs={n_docs} t1_lines={t1_lines}/{T1_LINE_BUDGET} errors=0")
    return 0


if __name__ == "__main__":
    sys.exit(main())
