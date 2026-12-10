#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
"""K6R-01 — máy kiểm **bằng chứng nightly đã nằm trong repo** (fail-closed).

Vì sao có tệp này
-----------------
Nợ evidence P1-1: `v2 nightly` ghi log từng bước vào `target-task/nightly/<run-id>/` — thư mục
**bị gitignore** (`.gitignore` dòng `target-task/`) — rồi chỉ chép `summary.log` + `manifest.tsv`
vào `agent/JOURNAL/nightly/<run-id>/` (xem `bin/lib/nightly.sh`, chỗ `cp "$manifest" …`). Hệ quả:
một lượt nightly “PASS mười/mười” đã commit **không** kiểm lại được — người thứ hai chỉ thấy lời
khai `# result=PASS`, không thấy log của bước nào, không đối chiếu được rc, và khi thư mục
`target-task/` bị dọn thì bằng chứng gốc **mất vĩnh viễn**. Không có máy kiểm thì nợ này tái diễn
ngay ở lượt nightly kế tiếp (cùng lớp lỗi KT-134: script tự kiểm không cổng nào gọi).

Tệp này làm hai việc
--------------------
1. **Kiểm từng lượt** dưới `agent/JOURNAL/nightly/<run-id>/`:
   - `summary.log` phải có, không rỗng, đúng khuôn `# nightly run=… head=… dirty=…`,
     đúng một dòng `# started=… ended=…`, đúng một dòng `# result=…`, ít nhất một dòng `# step=…`;
   - **run-id trong summary phải bằng tên thư mục** (chống chép nhầm lượt);
   - mỗi bước khai `log=<tên>` phải có **tệp thật trong thư mục lượt**, kích thước khác không,
     không chỉ toàn khoảng trắng; tên log phải là **tên tệp trần** (không `/`, không `..`);
     không hai bước cùng trỏ một tệp;
   - lượt `# result=PASS` ⇒ **mọi** bước `rc=0`; lượt `# result=FAIL` ⇒ **đúng một** bước đỏ và
     bước đó phải **cuối cùng** (đúng ngữ nghĩa `break` của runner, `bin/lib/nightly.sh`);
   - có `manifest.tsv` thì nó phải **khớp** summary: cùng run-id, cùng result, cùng head, cùng
     số bước, từng bước cùng `rc`/`wall_ms`/tên log, chỉ số bước liên tiếp từ một.
2. **Chạy thật** trên cả cây: in `# nightly-evidence: runs=<n> pass=<n> fail=<n>`; exit một nếu
   có lượt hỏng. Chỉ đọc — không sửa, không chép, không gọi mạng, không gọi QEMU/cargo.

Ngoại lệ **duy nhất** (fail-closed, có tên + có mốc)
---------------------------------------------------
Các lượt **bắt đầu trước** `LEGACY_STEPLOG_CUTOFF` là bằng chứng **kiểu cũ**: runner thời đó
chưa chép log bước vào repo (chỉ `summary.log` + `manifest.tsv`; hai lượt đầu còn chưa có
manifest). Vì vậy với các lượt đó:
  - **được** thiếu toàn bộ log bước và thiếu `manifest.tsv` — in rõ nhãn `legacy`;
  - nhưng vẫn phải qua **mọi** kiểm của summary (run-id, result, thứ tự bước, rc) và, **nếu có
    manifest**, phải khớp summary;
  - **thiếu một phần** log (có ít nhất một nhưng không đủ) ⇒ **ĐỎ** `E_PARTIAL_LOGS`: bằng chứng
    nửa vời tệ hơn không có, vì nó làm người đọc tưởng đã đủ;
  - **có đủ** log ⇒ kiểm **nghiêm** như lượt mới, và manifest trở thành **bắt buộc**.
Từ `LEGACY_STEPLOG_CUTOFF` trở đi **không** có ngoại lệ: thiếu `manifest.tsv` hoặc thiếu bất kỳ
tệp log nào đã khai ⇒ ĐỎ. Mốc là **hằng số trong tệp** (không phải danh sách miễn trừ mở), nên
lượt mới không thể “xin” vào diện cũ; muốn nới phải sửa hằng + qua review.

Giới hạn (ghi rõ để không ai đọc quá lời)
----------------------------------------
Máy kiểm này chứng minh **bằng chứng được giữ và khớp với lời khai** (đủ tệp, đúng tên, cùng
run-id, rc/result khớp manifest). Nó **không** xác thực lại phép đo: không chạy lại L1/Miri/đột
biến/soak, không kiểm nội dung log có đúng phép đo ấy không, không thay **T2** và không cấp lại
chứng nhận nghiệm thu. Log vẫn có thể bị làm giả bởi người sửa tệp — thứ chặn việc đó là lịch sử
git + review, không phải tệp này.

Dùng
----
    python3.12 tools/check-nightly-evidence.py --root <REPO_ROOT>
    python3.12 tools/check-nightly-evidence.py --selftest    # số ca chốt bởi
                                                             # `SELFTEST_CASES_EXPECTED`
                                                             # (thuần thư mục tạm, không đọc cây thật)

Exit: 0 = xanh; 1 = có lượt hỏng (fail-closed); 2 = dùng sai.
"""

from __future__ import annotations

import argparse
import os
import re
import sys
import tempfile
from pathlib import Path

# --------------------------------------------------------------------------- hằng số

JOURNAL_REL = os.path.join("agent", "JOURNAL", "nightly")

# **Mốc ngoại lệ kiểu cũ** — lượt `# started=` **trước** mốc này được phép thiếu log bước /
# manifest (xem docstring). Đây là hằng số **cố định**, không phải danh sách miễn trừ: lượt mới
# luôn có `started` sau mốc nên luôn bị kiểm nghiêm. Sửa hằng = nới luật, phải qua review.
LEGACY_STEPLOG_CUTOFF = "2026-12-10T00:00:00Z"

# Số ca tự kiểm — chốt fail-closed: thêm/bớt ca mà không sửa hằng ⇒ ĐỎ.
SELFTEST_CASES_EXPECTED = 20

# Thư mục rác **có tên** được bỏ qua (in tên ra, không im lặng). Chỉ những tên hạ tầng này;
# mọi thư mục khác dưới `agent/JOURNAL/nightly/` đều phải là một lượt hợp lệ.
JUNK_DIR_NAMES = {"__pycache__", ".git", ".DS_Store", "lost+found", "Thumbs.db"}

RUN_DIR_RE = re.compile(r"^nightly-(\d{8})-(\d{6})-([0-9a-f]{7,40})$")

RE_HEADER = re.compile(r"^# nightly run=(\S+) head=(\S+) dirty=([01])$")
RE_TIME = re.compile(r"^# started=(\S+) ended=(\S+)$")
RE_STEP = re.compile(r"^# step=(\S+) rc=(-?[0-9]+) wall_ms=([0-9]+) label=(.*) log=(\S+)$")
RE_RESULT = re.compile(r"^# result=(PASS|FAIL)$")
RE_FLAGS = re.compile(r"^# flags=(.*)$")
# **KT-689 / K6R-04** — dòng **danh tính build** do `tools/nightly-report.py` phát (nợ P20). Dòng
# này **tuỳ chọn**: mọi summary cũ (trước K6R-04) vẫn PASS y như trước. Ở đây chỉ cần nhận ra nó
# là dòng hợp khuôn, **không** dòng lạ; việc phán xét danh tính (đúng/sai/`unknown`) thuộc
# `tools/check-build-identity.py` (bước 99) — một luật, một chủ.
RE_BUILD = re.compile(
    r"^# build: algo=[0-9A-Za-z._-]+ inputs=(?:[0-9a-f]{16}|unknown) dirty=[01]"
    r"(?: [A-Za-z_][A-Za-z0-9_]*=\S+)*$"
)
RE_STAMP = re.compile(r"^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}Z$")

MANIFEST_STEP_COLS = 7


# --------------------------------------------------------------------------- kết quả kiểm


class Report:
    """Kết quả một lượt quét: danh sách lỗi + số đếm để in dòng tổng kết."""

    def __init__(self) -> None:
        self.fails: list[tuple[str, str, str]] = []  # (run, mã lỗi, thông điệp)
        self.runs = 0
        self.passed = 0
        self.failed = 0
        self.red = 0  # lượt có `# result=FAIL` nhưng bằng chứng vẹn toàn (đã ghi nhận đỏ)
        self.legacy = 0  # lượt kiểu cũ (thiếu manifest/log theo mốc)
        self.skipped = 0  # thư mục rác có tên
        self.strict = 0  # lượt bị kiểm nghiêm (đủ log + manifest)
        self.lines: list[str] = []  # dòng in cho từng lượt
        self.skips: list[str] = []

    def fail(self, run: str, code: str, msg: str) -> None:
        self.fails.append((run, code, msg))

    def codes(self, run: str | None = None) -> list[str]:
        return [c for r, c, _m in self.fails if run is None or r == run]

    def msgs(self, run: str | None = None) -> str:
        return " | ".join(m for r, _c, m in self.fails if run is None or r == run)

    @property
    def ok(self) -> bool:
        return not self.fails


# --------------------------------------------------------------------------- đọc một lượt


def _read_text(path: Path) -> str:
    return path.read_text(encoding="utf-8", errors="replace")


def parse_summary(text: str) -> dict:
    """Tách summary.log thành cấu trúc; **không** phán xét ở đây (việc của `check_run`)."""
    info = {
        "header": None,
        "bad_lines": [],
        "started": None,
        "ended": None,
        "flags": None,
        "steps": [],
        "results": [],
        "build": [],
    }
    for lineno, line in enumerate(text.splitlines(), 1):
        if not line:
            continue
        if not line.startswith("#"):
            info["bad_lines"].append((lineno, line))
            continue
        m = RE_HEADER.match(line)
        if m:
            if info["header"] is not None:
                info["bad_lines"].append((lineno, line))
            else:
                info["header"] = {"run_id": m.group(1), "head": m.group(2), "dirty": m.group(3)}
            continue
        m = RE_TIME.match(line)
        if m:
            if info["started"] is not None:
                info["bad_lines"].append((lineno, line))
            else:
                info["started"], info["ended"] = m.group(1), m.group(2)
            continue
        m = RE_FLAGS.match(line)
        if m:
            info["flags"] = m.group(1)
            continue
        m = RE_STEP.match(line)
        if m:
            info["steps"].append(
                {
                    "phase": m.group(1),
                    "rc": int(m.group(2)),
                    "wall_ms": int(m.group(3)),
                    "label": m.group(4),
                    "log": m.group(5),
                }
            )
            continue
        m = RE_RESULT.match(line)
        if m:
            info["results"].append(m.group(1))
            continue
        m = RE_BUILD.match(line)
        if m:
            # Đúng **một** dòng danh tính; hai dòng (hoặc dòng sai khuôn) vẫn là `dòng lạ` ⇒
            # `E_SUMMARY_SHAPE`, không im lặng bỏ qua.
            if info["build"]:
                info["bad_lines"].append((lineno, line))
            else:
                info["build"].append(line)
            continue
        info["bad_lines"].append((lineno, line))
    return info


def parse_manifest(text: str) -> dict:
    """Tách manifest.tsv (`#key`/`#step`) — 7 cột cho `#step`."""
    info = {"keys": {}, "steps": [], "bad": []}
    for lineno, line in enumerate(text.splitlines(), 1):
        if not line:
            continue
        cols = line.split("\t")
        if cols[0] == "#key":
            if len(cols) != 3:
                info["bad"].append((lineno, f"#key cần 3 cột, nhận {len(cols)}"))
                continue
            info["keys"].setdefault(cols[1], cols[2])
        elif cols[0] == "#step":
            if len(cols) != MANIFEST_STEP_COLS:
                info["bad"].append((lineno, f"#step cần {MANIFEST_STEP_COLS} cột, nhận {len(cols)}"))
                continue
            info["steps"].append(
                {
                    "index": cols[1],
                    "phase": cols[2],
                    "label": cols[3],
                    "rc": cols[4],
                    "wall_ms": cols[5],
                    "log": cols[6],
                    "lineno": lineno,
                }
            )
        else:
            info["bad"].append((lineno, f"dòng lạ: {line[:80]}"))
    return info


def _parse_stamp(value: str) -> str | None:
    return value if RE_STAMP.match(value) else None


def check_run(run_dir: Path, rep: Report) -> None:
    """Kiểm **một** thư mục lượt; ghi lỗi vào `rep` (không raise)."""
    name = run_dir.name

    if not RUN_DIR_RE.match(name):
        # Thư mục **không** mang tên lượt: fail-closed (không im lặng bỏ qua), vì một thư mục
        # bằng chứng không đọc được bằng tên là bằng chứng không kiểm được.
        rep.fail(name, "E_NAME", "tên thư mục không theo khuôn `nightly-YYYYMMDD-HHMMSS-<head>`")
        return

    summary = run_dir / "summary.log"
    manifest_path = run_dir / "manifest.tsv"
    if not summary.is_file():
        rep.fail(name, "E_NO_SUMMARY", "thiếu `summary.log` (không có lời khai nào để đối chiếu)")
        return
    text = _read_text(summary)
    if not text.strip():
        rep.fail(name, "E_SUMMARY_EMPTY", "`summary.log` rỗng")
        return

    info = parse_summary(text)
    if info["bad_lines"]:
        lineno, line = info["bad_lines"][0]
        rep.fail(name, "E_SUMMARY_SHAPE", f"dòng {lineno} không đúng khuôn summary: `{line[:80]}`")
        return
    if info["header"] is None:
        rep.fail(name, "E_NO_HEADER", "thiếu dòng `# nightly run=<run-id> head=<sha> dirty=<0|1>`")
        return

    # (1) danh tính lượt: run-id trong summary **phải** bằng tên thư mục.
    if info["header"]["run_id"] != name:
        rep.fail(
            name,
            "E_RUNID",
            f"run-id trong summary `{info['header']['run_id']}` ≠ tên thư mục `{name}`",
        )
        return

    # (2) mốc thời gian + mốc ngoại lệ kiểu cũ.
    started = _parse_stamp(info["started"] or "")
    ended = _parse_stamp(info["ended"] or "")
    strict = True
    timestamp_ok = True
    if not started or not ended:
        rep.fail(name, "E_TIME", "thiếu/sai dòng `# started=<ISO>Z ended=<ISO>Z` (fail-closed: coi như lượt mới)")
        timestamp_ok = False
    elif ended < started:
        rep.fail(name, "E_TIME", f"`ended` ({ended}) trước `started` ({started})")
        timestamp_ok = False
    else:
        strict = started >= LEGACY_STEPLOG_CUTOFF
    legacy = not strict
    if legacy:
        rep.legacy += 1

    # (3) kết luận: **đúng một** dòng result, và đó là PASS hoặc FAIL.
    if not info["results"]:
        rep.fail(name, "E_NO_RESULT", "thiếu dòng `# result=PASS|FAIL` (không có kết luận ⇒ không kiểm được)")
        return
    if len(info["results"]) > 1:
        rep.fail(name, "E_RESULT_DUP", f"{len(info['results'])} dòng `# result=` (phải đúng một)")
        return
    result = info["results"][0]

    if not info["steps"]:
        rep.fail(name, "E_NO_STEPS", "không có dòng `# step=` nào")
        return

    # (4) bước: tên log phải là tên tệp trần, không trùng nhau.
    seen_logs: dict[str, int] = {}
    for idx, step in enumerate(info["steps"], 1):
        log = step["log"]
        if "/" in log or "\\" in log or log in (".", "..") or log != os.path.basename(log):
            rep.fail(name, "E_LOG_PATH", f"bước {idx}: tên log `{log}` không phải tên tệp trần")
            return
        if log in seen_logs:
            rep.fail(
                name,
                "E_LOG_DUP",
                f"bước {idx} và bước {seen_logs[log]} cùng trỏ `{log}` (một tệp không thể là log của hai bước)",
            )
            return
        seen_logs[log] = idx

    # (5) hình dạng theo kết luận: PASS ⇒ mọi rc=0; FAIL ⇒ đúng một bước đỏ, ở cuối.
    rcs = [s["rc"] for s in info["steps"]]
    if result == "PASS":
        bad = [(i, rc) for i, rc in enumerate(rcs, 1) if rc != 0]
        if bad:
            idx, rc = bad[0]
            step = info["steps"][idx - 1]
            rep.fail(
                name,
                "E_RC_NONZERO",
                f"`# result=PASS` nhưng bước {idx} (`{step['phase']}`) có rc={rc}"
                + (f" (và {len(bad) - 1} bước khác)" if len(bad) > 1 else ""),
            )
    else:
        reds = [i for i, rc in enumerate(rcs, 1) if rc != 0]
        if not reds:
            rep.fail(name, "E_FAIL_SHAPE", "`# result=FAIL` nhưng mọi bước đều rc=0 (lời khai tự mâu thuẫn)")
        elif len(reds) > 1:
            rep.fail(name, "E_FAIL_SHAPE", f"`# result=FAIL` nhưng {len(reds)} bước đỏ (runner dừng ở bước đỏ đầu)")
        elif reds[0] != len(rcs):
            rep.fail(
                name,
                "E_FAIL_SHAPE",
                f"`# result=FAIL` nhưng bước đỏ là bước {reds[0]}/{len(rcs)} — runner dừng ngay, "
                "không có bước nào sau bước đỏ",
            )

    # (6) manifest: bắt buộc cho lượt mới; nếu có thì phải khớp summary.
    manifest = None
    if manifest_path.is_file():
        manifest = parse_manifest(_read_text(manifest_path))
        if manifest["bad"]:
            lineno, why = manifest["bad"][0]
            rep.fail(name, "E_MANIFEST_SHAPE", f"manifest dòng {lineno}: {why}")
            return
        _check_manifest(name, info, manifest, rep)
        if rep.codes(name):
            return

    # (7) log bước: bắt buộc cho lượt mới; lượt kiểu cũ được thiếu **toàn bộ**, không được thiếu một phần.
    present: list[int] = []
    missing: list[int] = []
    for idx, step in enumerate(info["steps"], 1):
        path = run_dir / step["log"]
        if path.is_file():
            present.append(idx)
        else:
            missing.append(idx)

    if legacy and not present:
        # Kiểu cũ: không có log nào. Nếu có manifest thì đã khớp ở (6).
        if not timestamp_ok:
            return
        rep.lines.append(
            f"# nightly-evidence: {name} PASS(legacy) steps={len(info['steps'])} ket-luan={result}"
        )
        rep.passed += 1
        if result == "FAIL":
            rep.red += 1
        return

    if legacy and missing and present:
        rep.fail(
            name,
            "E_PARTIAL_LOGS",
            f"có {len(present)}/{len(info['steps'])} log bước nhưng thiếu "
            + ", ".join(f"bước {i} (`{info['steps'][i - 1]['log']}`)" for i in missing[:4])
            + (" …" if len(missing) > 4 else "")
            + " — bằng chứng nửa vời: hoặc đủ, hoặc không có",
        )
        return

    if missing:
        idx = missing[0]
        step = info["steps"][idx - 1]
        rep.fail(
            name,
            "E_LOG_MISSING",
            f"thiếu log của bước {idx} (`{step['phase']}`): `{step['log']}`"
            + (f" (+{len(missing) - 1} tệp khác)" if len(missing) > 1 else ""),
        )
        return

    if manifest is None:
        rep.fail(
            name,
            "E_NO_MANIFEST",
            "có đủ log bước nhưng thiếu `manifest.tsv` (manifest là nguồn đối chiếu rc/wall_ms)",
        )
        return

    for idx, step in enumerate(info["steps"], 1):
        path = run_dir / step["log"]
        size = path.stat().st_size
        if size == 0:
            rep.fail(name, "E_LOG_EMPTY", f"bước {idx}: `{step['log']}` rỗng (không byte nào)")
            return
        if not _read_text(path).strip():
            rep.fail(name, "E_LOG_BLANK", f"bước {idx}: `{step['log']}` chỉ có khoảng trắng")
            return

    rep.strict += 1
    rep.passed += 1
    if result == "FAIL":
        rep.red += 1
        red_index = next(i for i, rc in enumerate(rcs, 1) if rc != 0)
        rep.lines.append(
            f"# nightly-evidence: {name} RED(đã ghi) steps={len(info['steps'])} "
            f"bước-đỏ={red_index} rc={rcs[red_index - 1]} log=đủ"
        )
    else:
        rep.lines.append(
            f"# nightly-evidence: {name} PASS steps={len(info['steps'])} "
            f"logs={len(present)}/{len(info['steps'])} manifest=khớp"
        )


def _check_manifest(name: str, info: dict, manifest: dict, rep: Report) -> None:
    """Đối chiếu manifest với summary — từng khoá, từng bước."""
    keys = manifest["keys"]
    if keys.get("run_id") != name:
        rep.fail(
            name,
            "E_MANIFEST_RUNID",
            f"manifest `#key run_id` = `{keys.get('run_id')}` ≠ tên thư mục `{name}`",
        )
        return
    header = info["header"]
    if keys.get("head") != header["head"]:
        rep.fail(
            name,
            "E_MANIFEST_HEAD",
            f"head lệch: summary `{header['head']}` ≠ manifest `{keys.get('head')}`",
        )
        return
    result = info["results"][0]
    if keys.get("result") != result:
        rep.fail(
            name,
            "E_MANIFEST_RESULT",
            f"result lệch: summary `{result}` ≠ manifest `{keys.get('result')}`",
        )
        return
    steps = manifest["steps"]
    if len(steps) != len(info["steps"]):
        rep.fail(
            name,
            "E_MANIFEST_STEPS",
            f"manifest khai {len(steps)} bước, summary khai {len(info['steps'])}",
        )
        return
    for idx, (mstep, sstep) in enumerate(zip(steps, info["steps"]), 1):
        if mstep["index"] != str(idx):
            rep.fail(
                name,
                "E_MANIFEST_INDEX",
                f"manifest bước thứ {idx} mang chỉ số `{mstep['index']}` (phải liên tiếp từ một)",
            )
            return
        if mstep["phase"] != sstep["phase"]:
            rep.fail(
                name,
                "E_MANIFEST_ROW",
                f"bước {idx}: phase lệch — manifest `{mstep['phase']}` ≠ summary `{sstep['phase']}`",
            )
            return
        if mstep["rc"] != str(sstep["rc"]):
            rep.fail(
                name,
                "E_MANIFEST_ROW",
                f"bước {idx} (`{sstep['phase']}`): rc lệch — manifest `{mstep['rc']}` ≠ summary `{sstep['rc']}`",
            )
            return
        if mstep["wall_ms"] != str(sstep["wall_ms"]):
            rep.fail(
                name,
                "E_MANIFEST_ROW",
                f"bước {idx} (`{sstep['phase']}`): wall_ms lệch — manifest `{mstep['wall_ms']}` "
                f"≠ summary `{sstep['wall_ms']}`",
            )
            return
        if mstep["log"] != sstep["log"]:
            rep.fail(
                name,
                "E_MANIFEST_ROW",
                f"bước {idx}: tên log lệch — manifest `{mstep['log']}` ≠ summary `{sstep['log']}`",
            )
            return


# --------------------------------------------------------------------------- quét cả cây


def scan(journal: Path) -> Report:
    """Quét **mọi** thư mục lượt dưới `journal` (không đệ quy)."""
    rep = Report()
    if not journal.is_dir():
        rep.fail(str(journal), "E_NO_JOURNAL", f"không thấy thư mục `{journal}`")
        return rep
    try:
        entries = sorted(os.listdir(journal))
    except OSError as exc:
        rep.fail(str(journal), "E_NO_JOURNAL", f"không đọc được `{journal}`: {exc}")
        return rep
    for entry in entries:
        path = journal / entry
        if not path.is_dir():
            rep.fail(entry, "E_NOT_DIR", "mục trong thư mục nightly không phải thư mục lượt")
            continue
        if entry in JUNK_DIR_NAMES or entry.startswith("."):
            rep.skipped += 1
            rep.skips.append(entry)
            continue
        rep.runs += 1
        check_run(path, rep)
    rep.failed = len({run for run, _c, _m in rep.fails})
    return rep


def resolve_journal(root: Path) -> Path:
    """`--root` có thể là gốc repo hoặc chính thư mục nightly (tiện cho ca tự kiểm)."""
    cand = root / JOURNAL_REL
    if cand.is_dir():
        return cand
    if root.is_dir() and root.name == "nightly":
        return root
    if root.is_dir() and any(RUN_DIR_RE.match(p.name) for p in root.iterdir() if p.is_dir()):
        return root
    return cand


def print_report(rep: Report, journal: Path, verbose: bool) -> None:
    print(f"# nightly-evidence: quét {journal}")
    for run, code, msg in rep.fails:
        print(f"# nightly-evidence: FAIL {run} {code} {msg}")
    for sk in rep.skips:
        print(f"# nightly-evidence: bỏ qua thư mục rác có tên `{sk}`")
    if verbose:
        for line in rep.lines:
            print(line)
    print(f"# nightly-evidence: runs={rep.runs} pass={rep.passed} fail={rep.failed}")
    print(
        f"# nightly-evidence: red={rep.red} legacy={rep.legacy} strict={rep.strict} skipped={rep.skipped}"
    )


# --------------------------------------------------------------------------- tự kiểm

_LOG_TEXT = "# bước đã chạy: hai dòng để chắc chắn không rỗng\n# hết\n"


def _write_run(
    journal: Path,
    name: str,
    *,
    phases: list[str],
    rcs: list[int],
    result: str,
    started: str,
    ended: str = "2026-12-10T02:38:29Z",
    head: str = "295bdc8b",
    manifest: bool = True,
    manifest_rcs: list[int] | None = None,
    write_logs: str = "all",  # all | none
    log_zero: tuple[int, ...] = (),
    log_blank: tuple[int, ...] = (),
    run_id: str | None = None,
    omit_result: bool = False,
    build_line: str | None = None,
) -> Path:
    """Dựng một thư mục lượt trong fixture (tự kiểm) — **chỉ** dùng thư mục tạm."""
    d = journal / name
    d.mkdir(parents=True, exist_ok=True)
    logs = [f"step-{i}-{p}.log" for i, p in enumerate(phases, 1)]
    lines = [
        f"# nightly run={run_id or name} head={head} dirty=0",
        "# flags=--all (fixture tự kiểm)",
        f"# started={started} ended={ended}",
    ]
    for i, (phase, rc, log) in enumerate(zip(phases, rcs, logs), 1):
        lines.append(
            f"# step={phase} rc={rc} wall_ms={1000 * i} label=mục thứ {i} của fixture log={log}"
        )
    if build_line is not None:
        lines.append(build_line)
    if not omit_result:
        lines.append(f"# result={result}")
    (d / "summary.log").write_text("\n".join(lines) + "\n", encoding="utf-8")

    if write_logs == "all":
        for i, log in enumerate(logs, 1):
            body = _LOG_TEXT
            if i in log_zero:
                body = ""
            elif i in log_blank:
                body = "  \n\t\n"
            (d / log).write_text(body, encoding="utf-8")

    if manifest:
        mrows = [f"#key\trun_id\t{name}", f"#key\thead\t{head}", "#key\tdirty\t0"]
        mrcs = manifest_rcs if manifest_rcs is not None else rcs
        for i, (phase, rc, wall, log) in enumerate(
            zip(phases, mrcs, [1000 * k for k in range(1, len(phases) + 1)], logs), 1
        ):
            mrows.append(f"#step\t{i}\t{phase}\tmục thứ {i} của fixture\t{rc}\t{wall}\t{log}")
        mrows.append(f"#key\tstarted\t{started}")
        mrows.append(f"#key\tended\t{ended}")
        mrows.append(f"#key\tresult\t{result}")
        (d / "manifest.tsv").write_text("\n".join(mrows) + "\n", encoding="utf-8")
    return d


def selftest() -> int:
    """Thư mục tạm cho từng ca; **không** đọc cây thật, không gọi mạng/QEMU/cargo."""
    cases = 0
    oks = 0

    def record(title: str, ok: bool, detail: str = "") -> None:
        nonlocal cases, oks
        cases += 1
        if ok:
            oks += 1
            print(f"# ok {cases} - {title}")
        else:
            print(f"# NOT OK {cases} - {title}" + (f" :: {detail}" if detail else ""))

    post = "2026-12-10T00:12:54Z"  # sau mốc ⇒ kiểm nghiêm
    pre = "2026-12-09T18:40:34Z"  # trước mốc ⇒ kiểu cũ
    ten = ["l1", "miri", "mutation", "soak", "soak", "soak", "soak", "product", "product", "product"]

    with tempfile.TemporaryDirectory(prefix="k6r01-selftest-") as tmp:
        base = Path(tmp)

        # (a) đủ mười bước, manifest khớp, log đủ ⇒ PASS.
        j = base / "a" / "nightly"
        j.mkdir(parents=True)
        _write_run(j, "nightly-20261210-001254-295bdc8b", phases=ten, rcs=[0] * 10, result="PASS", started=post)
        rep = scan(j)
        record("(a) đủ log + manifest khớp ⇒ PASS", rep.ok and rep.passed == 1, rep.msgs())

        # (b) thiếu log của một bước ⇒ ĐỎ, nêu đúng tên tệp.
        j = base / "b" / "nightly"
        j.mkdir(parents=True)
        d = _write_run(j, "nightly-20261210-001254-295bdc8b", phases=ten, rcs=[0] * 10, result="PASS", started=post)
        (d / "step-7-soak.log").unlink()
        rep = scan(j)
        record(
            "(b) thiếu một log bước ⇒ E_LOG_MISSING có tên",
            rep.codes() == ["E_LOG_MISSING"] and "step-7-soak.log" in rep.msgs(),
            f"{rep.codes()} {rep.msgs()}",
        )

        # (c) log rỗng không byte ⇒ ĐỎ.
        j = base / "c" / "nightly"
        j.mkdir(parents=True)
        _write_run(
            j, "nightly-20261210-001254-295bdc8b", phases=ten, rcs=[0] * 10, result="PASS",
            started=post, log_zero=(3,),
        )
        rep = scan(j)
        record("(c) log bước rỗng không byte ⇒ E_LOG_EMPTY", rep.codes() == ["E_LOG_EMPTY"], str(rep.codes()))

        # (d) thiếu dòng `# result=` ⇒ ĐỎ.
        j = base / "d" / "nightly"
        j.mkdir(parents=True)
        _write_run(
            j, "nightly-20261210-001254-295bdc8b", phases=ten, rcs=[0] * 10, result="PASS",
            started=post, omit_result=True,
        )
        rep = scan(j)
        record("(d) thiếu `# result=PASS` ⇒ E_NO_RESULT", rep.codes() == ["E_NO_RESULT"], str(rep.codes()))

        # (e) một bước rc=1 (cả summary lẫn manifest) ⇒ ĐỎ, nêu bước.
        j = base / "e" / "nightly"
        j.mkdir(parents=True)
        rcs = [0, 0, 0, 0, 0, 0, 1, 0, 0, 0]
        _write_run(j, "nightly-20261210-001254-295bdc8b", phases=ten, rcs=rcs, result="PASS", started=post)
        rep = scan(j)
        record(
            "(e) bước có rc khác không ⇒ E_RC_NONZERO nêu bước",
            rep.codes() == ["E_RC_NONZERO"] and "bước 7" in rep.msgs(),
            f"{rep.codes()} {rep.msgs()}",
        )

        # (f) run-id trong summary ≠ tên thư mục ⇒ ĐỎ.
        j = base / "f" / "nightly"
        j.mkdir(parents=True)
        _write_run(
            j, "nightly-20261210-001254-295bdc8b", phases=ten, rcs=[0] * 10, result="PASS",
            started=post, run_id="nightly-20261209-184034-0550b032",
        )
        rep = scan(j)
        record("(f) run-id lệch tên thư mục ⇒ E_RUNID", rep.codes() == ["E_RUNID"], str(rep.codes()))

        # (g) thiếu summary.log ⇒ ĐỎ.
        j = base / "g" / "nightly"
        j.mkdir(parents=True)
        d = _write_run(j, "nightly-20261210-001254-295bdc8b", phases=ten, rcs=[0] * 10, result="PASS", started=post)
        (d / "summary.log").unlink()
        rep = scan(j)
        record("(g) thiếu summary.log ⇒ E_NO_SUMMARY", rep.codes() == ["E_NO_SUMMARY"], str(rep.codes()))

        # (h) thư mục lạ (không có summary, không manifest) ⇒ ĐỎ — chọn fail-closed, không bỏ qua.
        j = base / "h" / "nightly"
        (j / "rac-khong-phai-luot").mkdir(parents=True)
        rep = scan(j)
        record("(h) thư mục lạ không manifest ⇒ E_NAME (fail-closed)", rep.codes() == ["E_NAME"], str(rep.codes()))

        # (i) ca dương mười bước kiểu `--soak` (thứ tự/tên phase khác) ⇒ PASS.
        j = base / "i" / "nightly"
        j.mkdir(parents=True)
        soak_phases = ["soak"] * 10
        _write_run(
            j, "nightly-20261210-010000-295bdc8b", phases=soak_phases, rcs=[0] * 10,
            result="PASS", started="2026-12-10T01:00:00Z",
        )
        rep = scan(j)
        record("(i) ca dương mười bước kiểu soak ⇒ PASS", rep.ok and rep.passed == 1, rep.msgs())

        # (j) lượt kiểu cũ (trước mốc) chỉ có summary + manifest, không log ⇒ PASS(legacy).
        j = base / "j" / "nightly"
        j.mkdir(parents=True)
        _write_run(
            j, "nightly-20261209-184034-0550b032", phases=ten[:-3], rcs=[0] * 7, result="PASS",
            started=pre, write_logs="none", manifest=False,
        )
        rep = scan(j)
        record("(j) lượt kiểu cũ chỉ có summary ⇒ PASS(legacy)", rep.ok and rep.legacy == 1 and rep.passed == 1, rep.msgs())

        # (k) lượt kiểu cũ mà chỉ có **một phần** log ⇒ ĐỎ (nửa vời tệ hơn không có).
        j = base / "k" / "nightly"
        j.mkdir(parents=True)
        d = _write_run(
            j, "nightly-20261209-184034-0550b032", phases=ten[:-3], rcs=[0] * 7, result="PASS",
            started=pre, write_logs="none",
        )
        for log in ("step-1-l1.log", "step-2-miri.log"):
            (d / log).write_text(_LOG_TEXT, encoding="utf-8")
        rep = scan(j)
        record("(k) kiểu cũ mà thiếu một phần log ⇒ E_PARTIAL_LOGS", rep.codes() == ["E_PARTIAL_LOGS"], str(rep.codes()))

        # (l) manifest lệch rc so với summary ⇒ ĐỎ.
        j = base / "l" / "nightly"
        j.mkdir(parents=True)
        _write_run(
            j, "nightly-20261210-001254-295bdc8b", phases=ten, rcs=[0] * 10, result="PASS",
            started=post, manifest_rcs=[0, 0, 0, 0, 0, 0, 0, 0, 0, 3],
        )
        rep = scan(j)
        record("(l) manifest lệch summary ⇒ E_MANIFEST_ROW", rep.codes() == ["E_MANIFEST_ROW"], str(rep.codes()))

        # (m) lượt đỏ **đã ghi**: result=FAIL, đúng một bước đỏ ở cuối, đủ log ⇒ PASS + red=1 (exit 0).
        j = base / "m" / "nightly"
        j.mkdir(parents=True)
        _write_run(
            j, "nightly-20261209-184034-0550b032", phases=ten[:-6], rcs=[0, 0, 0, 4], result="FAIL",
            started=pre,
        )
        rep = scan(j)
        record("(m) lượt đỏ đã ghi, đúng một bước đỏ cuối ⇒ PASS + red", rep.ok and rep.red == 1, rep.msgs())

        # (n) result=FAIL mà mọi rc=0 ⇒ ĐỎ (lời khai tự mâu thuẫn).
        j = base / "n" / "nightly"
        j.mkdir(parents=True)
        _write_run(
            j, "nightly-20261209-184034-0550b032", phases=ten[:-6], rcs=[0, 0, 0, 0], result="FAIL",
            started=pre,
        )
        rep = scan(j)
        record("(n) result=FAIL mà mọi rc=0 ⇒ E_FAIL_SHAPE", rep.codes() == ["E_FAIL_SHAPE"], str(rep.codes()))

        # (o) thư mục rác **có tên** (`__pycache__`) ⇒ bỏ qua, in tên, không tính là lượt.
        j = base / "o" / "nightly"
        j.mkdir(parents=True)
        (j / "__pycache__").mkdir()
        (j / "__pycache__" / "x.pyc").write_bytes(b"x")
        rep = scan(j)
        record(
            "(o) thư mục rác có tên ⇒ bỏ qua, in tên",
            rep.ok and rep.runs == 0 and rep.skipped == 1 and "__pycache__" in rep.skips,
            f"{rep.codes()} runs={rep.runs} skipped={rep.skipped}",
        )

        # (p) lượt sau mốc, đủ log nhưng **thiếu manifest** ⇒ ĐỎ.
        j = base / "p" / "nightly"
        j.mkdir(parents=True)
        _write_run(
            j, "nightly-20261210-001254-295bdc8b", phases=ten, rcs=[0] * 10, result="PASS",
            started=post, manifest=False,
        )
        rep = scan(j)
        record("(p) thiếu manifest sau mốc ⇒ E_NO_MANIFEST", rep.codes() == ["E_NO_MANIFEST"], str(rep.codes()))

        # (q) hai bước cùng trỏ một tệp log ⇒ ĐỎ.
        j = base / "q" / "nightly"
        j.mkdir(parents=True)
        d = _write_run(
            j, "nightly-20261210-001254-295bdc8b", phases=ten, rcs=[0] * 10, result="PASS", started=post
        )
        text = (d / "summary.log").read_text(encoding="utf-8")
        text = text.replace("step-2-miri.log", "step-1-l1.log")
        (d / "summary.log").write_text(text, encoding="utf-8")
        rep = scan(j)
        record("(q) hai bước cùng một tệp log ⇒ E_LOG_DUP", rep.codes() == ["E_LOG_DUP"], str(rep.codes()))

        # (r) log chỉ toàn khoảng trắng ⇒ ĐỎ.
        j = base / "r" / "nightly"
        j.mkdir(parents=True)
        _write_run(
            j, "nightly-20261210-001254-295bdc8b", phases=ten, rcs=[0] * 10, result="PASS",
            started=post, log_blank=(5,),
        )
        rep = scan(j)
        record("(r) log chỉ toàn khoảng trắng ⇒ E_LOG_BLANK", rep.codes() == ["E_LOG_BLANK"], str(rep.codes()))

        # (s) **K6R-04/KT-689** — summary MỚI có dòng `# build:` hợp khuôn ⇒ vẫn PASS (dòng này là
        # phần bổ sung, không phá khuôn cũ) và lượt vẫn được tính là đủ bằng chứng.
        j = base / "s" / "nightly"
        j.mkdir(parents=True)
        _write_run(
            j, "nightly-20261210-001254-295bdc8b", phases=ten, rcs=[0] * 10, result="PASS",
            started=post, build_line="# build: algo=kt134-v6 inputs=8e8542e83795ec09 dirty=0",
        )
        rep = scan(j)
        record(
            "(s) summary mới có `# build:` hợp khuôn ⇒ PASS",
            rep.ok and rep.passed == 1,
            f"{rep.codes()} {rep.msgs()}",
        )

        # (t) dòng `# build:` **sai khuôn** (inputs không phải 16 hex/không phải `unknown`) ⇒ ĐỎ
        # `E_SUMMARY_SHAPE`: bước này không phán xét giá trị, nhưng không nhận dòng rác.
        j = base / "t" / "nightly"
        j.mkdir(parents=True)
        _write_run(
            j, "nightly-20261210-001254-295bdc8b", phases=ten, rcs=[0] * 10, result="PASS",
            started=post, build_line="# build: algo=kt134-v6 inputs=nope dirty=0",
        )
        rep = scan(j)
        record("(t) `# build:` sai khuôn ⇒ E_SUMMARY_SHAPE", rep.codes() == ["E_SUMMARY_SHAPE"], str(rep.codes()))

    if cases != SELFTEST_CASES_EXPECTED:
        print(
            "check-nightly-evidence: selftest FAIL — %d ca, kỳ vọng %d "
            "(fail-closed; sửa SELFTEST_CASES_EXPECTED nếu thêm/bớt ca có chủ ý)"
            % (cases, SELFTEST_CASES_EXPECTED)
        )
        return 1
    if oks != cases:
        print("check-nightly-evidence: selftest FAIL — %d/%d ca đúng" % (oks, cases))
        return 1
    print("check-nightly-evidence: selftest %d/%d ok" % (oks, cases))
    return 0


# --------------------------------------------------------------------------- main


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(
        prog="check-nightly-evidence.py",
        description="Kiểm bằng chứng nightly đã commit trong agent/JOURNAL/nightly/ (fail-closed).",
    )
    ap.add_argument("--root", default=".", help="gốc repo (hoặc chính thư mục nightly)")
    ap.add_argument(
        "--selftest",
        action="store_true",
        help="chạy %d ca tự kiểm trên thư mục tạm, không đọc cây thật" % SELFTEST_CASES_EXPECTED,
    )
    ap.add_argument("--verbose", action="store_true", help="in cả dòng PASS của từng lượt")
    args = ap.parse_args(argv)

    if args.selftest:
        return selftest()

    journal = resolve_journal(Path(args.root).resolve())
    rep = scan(journal)
    print_report(rep, journal, args.verbose)
    return 0 if rep.ok else 1


if __name__ == "__main__":
    sys.exit(main())
