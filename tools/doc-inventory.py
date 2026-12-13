#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
"""DOC-0: kiểm kê tài liệu & bằng chứng trước khi dọn (chỉ đọc, 0 sửa cây).

Tác dụng:
1. Tìm **bao đóng bắt buộc giữ** (PINNED) mà các checker cổng đang đọc trực tiếp:
   - Khoá luật `AGENTS.md` §4 (`docs/QUYET-DINH-sau-review.md`, `docs/v2/ViFastOs-v2-thiet-ke.md`,
     `docs/v1/**`, `spec/**`)
   - `test/rules/numbers-policy.toml` (`[[legacy]]`, `[[negative_log]]`, `[[allow_log]]`)
   - `test/rules/criteria.toml` (`file`, `source`)
   - `agent/JOURNAL/K6-EVIDENCE-CURRENT.md` (mọi path trích dẫn `path:line`)
   - `agent/JOURNAL/k6r02/baseline.toml` + log `agent/JOURNAL/k6r02/*.log`
   - `tools/check-scope-table.py` (`DOCS`, `SKIP_COUNT_FILE`)
   - `tools/check-build-identity.py` (`STATUS.md`, `nightly/*/summary.log`, `manifest.tsv`)
   - `test/report/check_report.py` (`R*-v2.{json,md}`, `QUEUE.md`, `BLOCKED.md`)
   - `tools/vifast-gen/gen.py` (`docs/abi.md`), `test/rules/selfbreak.sh` (`k6-machine-rules.md`)
   - Mọi `scope=<path>` / `scope-red=<path>` trong các tệp `agent/reports/*.md` & `docs/guides/k6-*.md`
     được giữ lại (nếu xoá log mà vẫn giữ report trỏ tới nó ⇒ `verify-numbers.py` ĐỎ!)
2. Đếm link nội bộ gãy trong mọi `.md` được theo dõi Git.
3. Xuất thống kê theo nhóm (`KEEP_LOCKED`, `KEEP_PINNED`, `KEEP_ACTIVE`, `PRUNE_CANDIDATE`)
   để dọn sạch mà **không làm đỏ bất kỳ bước nào của `vifast check`**.

Chạy: `python3.12 tools/doc-inventory.py [--root .] [--csv out.csv]`
"""

from __future__ import annotations

import argparse
import csv
import os
import re
import subprocess
import sys
import tomllib
from pathlib import Path
from typing import Dict, Set, Tuple


LOCKED_EXACT = {
    "docs/QUYET-DINH-sau-review.md",
    "docs/v2/ViFastOs-v2-thiet-ke.md",
    "docs/abi.md",
    "AGENTS.md",
    "README.md",
    "VISCRIPT.md",
    "THIRD-PARTY.md",
    "TRADEMARKS.md",
    "agent/STATE.md",
    "agent/QUEUE.md",
    "agent/BLOCKED.md",
    "agent/DECISIONS.md",
    "agent/BYPASS-REGISTRY.md",
    "agent/reports/STATUS.md",
    "agent/reports/K6-DOD.md",
    "agent/reports/R1-v2.md",
    "agent/reports/R1-v2.json",
    "agent/JOURNAL/K6-EVIDENCE-CURRENT.md",
    "agent/JOURNAL/scope-table-skip-count.txt",
    "agent/JOURNAL/kien-truc-headless-ui-gateway.md",
    "docs/guides/k6-exec.md",
    "docs/guides/k6-persist.md",
    "docs/guides/k6-machine-rules.md",
    "docs/guides/k6-git-guard.md",
    "docs/guides/k6-repro.md",
    "docs/guides/k6-check-scope.md",
    "docs/guides/scope-matrix.md",
    "docs/guides/scn-format.md",
    "docs/guides/u1-uefi-readiness.md",
    "docs/guides/k1b-tcb-transition.md",
    "docs/guides/abi-reserved-objects.toml",
    "docs/guides/abi-call-signatures.toml",
}

SCOPE_RE = re.compile(r"```[a-zA-Z0-9_-]*\s+scope(?:-(?:red|pending))?=([^\s`]+)")
PATH_LINE_RE = re.compile(r"`((?:agent|docs|kernel|lib|sim|test|tools|user|bin|spec)/[^`:\s]+?)(?::\d+)?`")
MD_LINK_RE = re.compile(r"\]\(([^)#\s]+)")


def git_ls(root: Path) -> list[str]:
    out = subprocess.check_output(["git", "-C", str(root), "ls-files"], text=True)
    return [line.strip() for line in out.splitlines() if line.strip()]


def collect_pinned(root: Path, tracked: Set[str]) -> Dict[str, str]:
    pinned: Dict[str, str] = {}

    def pin(rel: str, why: str) -> None:
        rel = os.path.normpath(rel).replace("\\", "/")
        if rel in tracked and rel not in pinned:
            pinned[rel] = why

    for f in tracked:
        if f.startswith("docs/v1/") or f.startswith("spec/"):
            pin(f, "locked-law")
        if f.startswith("agent/JOURNAL/k6r02/"):
            pin(f, "pinned-k6r02")
    for f in LOCKED_EXACT:
        pin(f, "locked-core")

    # numbers-policy.toml
    np_path = root / "test/rules/numbers-policy.toml"
    if np_path.is_file():
        data = tomllib.loads(np_path.read_text(encoding="utf-8"))
        for section in ("legacy", "excluded"):
            for entry in data.get(section, []):
                if "path" in entry:
                    pin(entry["path"], f"pinned-numbers-policy-{section}")
        neg_names = {e["name"] for e in data.get("negative_log", []) if "name" in e}
        allow_names = {e["name"] for e in data.get("allow_log", []) if "name" in e}
        for f in tracked:
            bn = os.path.basename(f)
            if bn in neg_names or bn in allow_names:
                pin(f, "pinned-numbers-policy-log")

    # counters.toml
    ct_path = root / "test/rules/counters.toml"
    if ct_path.is_file():
        data = tomllib.loads(ct_path.read_text(encoding="utf-8"))
        for entry in data.get("counter", []):
            for k in ("positive_log", "negative_log"):
                if k in entry:
                    pin(entry[k], "pinned-counters")

    # criteria.toml
    cr_path = root / "test/rules/criteria.toml"
    if cr_path.is_file():
        data = tomllib.loads(cr_path.read_text(encoding="utf-8"))
        for entry in data.get("extraction", []):
            for k in ("file", "source"):
                if k in entry:
                    pin(entry[k], "pinned-criteria")

    # K6-EVIDENCE-CURRENT.md referenced files
    k6_path = root / "agent/JOURNAL/K6-EVIDENCE-CURRENT.md"
    if k6_path.is_file():
        for m in PATH_LINE_RE.finditer(k6_path.read_text(encoding="utf-8", errors="ignore")):
            ref = m.group(1)
            pin(ref, "pinned-k6-evidence")
            parts = ref.split("/")
            if len(parts) >= 4 and parts[:3] == ["agent", "JOURNAL", "nightly"]:
                prefix = "/".join(parts[:4]) + "/"
                for f in tracked:
                    if f.startswith(prefix):
                        pin(f, "pinned-k6-nightly-run")

    # Latest nightly run dir (always keep latest PASS run covering HEAD)
    nightly_dirs = sorted(
        {
            "/".join(f.split("/")[:4])
            for f in tracked
            if f.startswith("agent/JOURNAL/nightly/nightly-") and len(f.split("/")) >= 5
        }
    )
    if nightly_dirs:
        latest = nightly_dirs[-1] + "/"
        for f in tracked:
            if f.startswith(latest):
                pin(f, "pinned-latest-nightly")

    # Transitive closure: any scope= / scope-red= / scope-pending= log referenced by a pinned md file
    changed = True
    while changed:
        changed = False
        for rel in list(pinned.keys()):
            if not rel.endswith(".md"):
                continue
            p = root / rel
            if not p.is_file():
                continue
            txt = p.read_text(encoding="utf-8", errors="ignore")
            for m in SCOPE_RE.finditer(txt):
                raw = m.group(1)
                for cand in (raw, f"agent/JOURNAL/{raw}"):
                    norm = os.path.normpath(cand).replace("\\", "/")
                    if norm in tracked and norm not in pinned:
                        pinned[norm] = f"pinned-scope-of:{rel}"
                        changed = True
                        break

    return pinned


def count_broken_links(root: Path, md_files: list[str]) -> Tuple[int, Dict[str, int]]:
    total = 0
    by_file: Dict[str, int] = {}
    for rel in md_files:
        p = root / rel
        if not p.is_file():
            continue
        txt = p.read_text(encoding="utf-8", errors="ignore")
        bad = 0
        for m in MD_LINK_RE.finditer(txt):
            link = m.group(1)
            if link.startswith(("http://", "https://", "mailto:", "file:", "conversation:")):
                continue
            target = (p.parent / link).resolve()
            if not target.exists():
                bad += 1
        if bad:
            by_file[rel] = bad
            total += bad
    return total, by_file


def main() -> int:
    ap = argparse.ArgumentParser(description="Kiểm kê tài liệu & bằng chứng ViFastOs (chỉ đọc).")
    ap.add_argument("--root", default=".", help="Gốc repo")
    ap.add_argument("--csv", default="", help="Xuất bảng kiểm kê ra CSV")
    args = ap.parse_args()

    root = Path(args.root).resolve()
    tracked = set(git_ls(root))
    pinned = collect_pinned(root, tracked)

    doc_like = sorted(
        f for f in tracked if f.startswith(("docs/", "agent/", "review/")) or f.endswith(".md")
    )
    md_files = sorted(f for f in tracked if f.endswith(".md"))
    broken_total, broken_by_file = count_broken_links(root, md_files)

    rows = []
    counts: Dict[str, int] = {}
    sizes: Dict[str, int] = {}
    for f in doc_like:
        p = root / f
        sz = p.stat().st_size if p.is_file() else 0
        if f in pinned:
            cat = pinned[f]
            bucket = "PINNED"
        elif f.startswith(("kernel/", "lib/", "user/", "boot/", "skills/", ".agents/", "resources/")):
            cat = "code-readme"
            bucket = "KEEP_CODE"
        else:
            cat = "unpinned-doc-or-log"
            bucket = "PRUNE_CANDIDATE"
        counts[bucket] = counts.get(bucket, 0) + 1
        sizes[bucket] = sizes.get(bucket, 0) + sz
        rows.append((bucket, cat, f, sz, broken_by_file.get(f, 0)))

    print(f"# doc-inventory root={root}")
    print(f"# md_files={len(md_files)} broken_links={broken_total}")
    for b in ("PINNED", "KEEP_CODE", "PRUNE_CANDIDATE"):
        print(f"# {b:16s} files={counts.get(b, 0):5d}  bytes={sizes.get(b, 0):10d}")

    # Breakdown of PRUNE_CANDIDATE by top-2 dir
    sub: Dict[str, list[int]] = {}
    for b, _, f, sz, _ in rows:
        if b != "PRUNE_CANDIDATE":
            continue
        parts = f.split("/")
        key = "/".join(parts[:2]) if len(parts) >= 2 else parts[0]
        cur = sub.setdefault(key, [0, 0])
        cur[0] += 1
        cur[1] += sz
    print("# prune breakdown (dir: files, KiB):")
    for k, (c, s) in sorted(sub.items(), key=lambda kv: -kv[1][1]):
        print(f"  {k:30s} {c:5d} files  {s/1024:8.1f} KiB")

    if args.csv:
        with open(args.csv, "w", newline="", encoding="utf-8") as fh:
            w = csv.writer(fh)
            w.writerow(["bucket", "reason", "path", "bytes", "broken_links"])
            w.writerows(rows)
        print(f"# wrote {args.csv}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
