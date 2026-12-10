#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
"""KT-688 (K6R-02) — máy kiểm **baseline parity** (fail-closed).

Vì sao có tệp này
-----------------
Commit message cũ từng tuyên bố "parity 28/28" trong khi **không có log nào** chứng minh. Đo
thật trên HEAD (`bash test/parity/run.sh`, mode transcript) cho `total=28 ok=4 not_ok=24`; con
số ấy chỉ nằm trong một log TAP và trong đầu người đọc — không có gì bắt hai thứ đó phải khớp
nhau, cũng không có gì bắt lời khai "đã xanh" phải có log đi kèm. Đó đúng là lớp lỗi
`KT-688`/`K6R-02`: **lời khai không có bằng chứng máy kiểm**.

Tệp này làm ba việc
-------------------
1. Đọc `agent/JOURNAL/k6r02/baseline.toml` (`tomllib`) và **bắt buộc** đủ trường:
   `total`, `ok`, `not_ok`, `deferred`, `run_log`, `date`, `status`, `note`.
2. Đọc **log đã commit** (`run_log`), parse các dòng `# parity: …=…` để lấy `total`, `ok`,
   `not_ok`, `deferred`, `KET_LUAN`; đồng thời đếm **thân TAP** (`ok N - …` / `not ok N - …`)
   để con số trong log không thể "đá" khỏi nội dung thật.
3. ĐỎ (mã có tên) khi: thiếu baseline/log, log (hoặc baseline) **không tracked**
   (`git ls-files --error-unmatch`), số trong baseline ≠ log, `ok + not_ok != total`, `status`
   lạ, `status` khai "xanh" nhưng `not_ok > 0`, hoặc log kết luận `KET_LUAN=not_ok` mà baseline
   không phải `known-gap`. Fail-closed: mọi trường không đọc được/lạ ⇒ ĐỎ, không PASS mặc định.

Vì sao **không** sửa `spec/`
----------------------------
Khoảng trống 4/28 là **năng lực của ảnh demo** (mode transcript chỉ chạy 7 lệnh), không phải lỗi
của `spec/v1-parity.toml`. Task này chỉ thêm máy kiểm **sự thật của lời khai**; muốn nâng `ok`
thì phải thêm lệnh vào shell U-mode theo task riêng rồi đo lại — không nới ngưỡng, không sửa
baseline cho khớp ý muốn.

Giới hạn (ghi rõ để không ai đọc quá lời)
----------------------------------------
Máy kiểm chứng minh **baseline khớp log đã commit và log ấy có trong git**, không chạy lại
QEMU/parity và không xác thực lại phép đo. Log vẫn có thể bị sửa bởi người có quyền ghi; thứ
chặn việc đó là lịch sử git + review, không phải tệp này.

Dùng
----
    python3.12 tools/check-parity-baseline.py --root <REPO_ROOT>
    python3.12 tools/check-parity-baseline.py --selftest     # 17 ca, thuần thư mục tạm + git init

Exit: 0 = xanh; 1 = có mã ĐỎ (fail-closed); 2 = dùng sai / thiếu Python ≥ 3.11.
"""

from __future__ import annotations

import argparse
import os
import re
import subprocess
import sys
import tempfile
from pathlib import Path

try:  # Python ≥ 3.11 (repo: `step_py` chọn interpreter có `tomllib`)
    import tomllib
except ModuleNotFoundError:  # pragma: no cover - chốt cứng theo AGENTS §6
    sys.stderr.write("check-parity-baseline: cần Python ≥ 3.11 có `tomllib`\n")
    raise SystemExit(2)

# --------------------------------------------------------------------------- hằng số

BASELINE_REL = "agent/JOURNAL/k6r02/baseline.toml"

# Trường **bắt buộc** của baseline: bốn số đếm + đường dẫn log + ngày + trạng thái + lý do.
INT_KEYS = ("total", "ok", "not_ok", "deferred")
STR_KEYS = ("run_log", "date", "status", "note")
REQUIRED_KEYS = INT_KEYS + STR_KEYS

# `status` hợp lệ. `known-gap` = có not_ok **đã biết** và đã ghi lý do; `green` = không còn
# not_ok. Bất kỳ giá trị khác ⇒ ĐỎ `E_STATUS_UNKNOWN` (không có trạng thái "tạm tha").
ALLOWED_STATUS = ("known-gap", "green")

# Số ca tự kiểm — chốt fail-closed: thêm/bớt ca mà không sửa hằng ⇒ ĐỎ.
SELFTEST_CASES_EXPECTED = 17

RE_PARITY_LINE = re.compile(r"^#\s*parity:\s*(.*)$")
RE_PAIR = re.compile(r"([A-Za-z_][A-Za-z0-9_]*)=(\S+)")
RE_TAP_OK = re.compile(r"^ok (\d+) - ")
RE_TAP_NOTOK = re.compile(r"^not ok (\d+) - ")
RE_DATE = re.compile(r"^\d{4}-\d{2}-\d{2}$")

LOG_COUNT_KEYS = ("total", "ok", "not_ok", "deferred")


# --------------------------------------------------------------------------- kết quả


class Result:
    """Kết quả một lượt kiểm: `fails` = các dòng ĐỎ (`MÃ: chi tiết`), `notes` = dòng thông tin."""

    def __init__(self) -> None:
        self.fails: list[str] = []
        self.notes: list[str] = []

    def fail(self, code: str, detail: str) -> None:
        self.fails.append(f"{code}: {detail}")

    def note(self, text: str) -> None:
        self.notes.append(text)

    def codes(self) -> list[str]:
        return [f.split(":", 1)[0] for f in self.fails]


# --------------------------------------------------------------------------- git


def _git(root: Path, *args: str) -> subprocess.CompletedProcess[str] | None:
    """Chạy git trong `root`; `None` nếu không có git (fail-closed ở nơi gọi)."""
    env = dict(os.environ)
    # Không để cấu hình/hook của máy làm lệch kết quả kiểm (và không treo ở prompt nhập).
    env["GIT_CONFIG_NOSYSTEM"] = "1"
    env["GIT_CONFIG_GLOBAL"] = os.devnull
    env["GIT_TERMINAL_PROMPT"] = "0"
    try:
        return subprocess.run(  # noqa: S603 - tham số cố định, không shell
            ["git", "-C", str(root), *args],
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            env=env,
            timeout=120,
        )
    except (FileNotFoundError, subprocess.TimeoutExpired):
        return None


def is_tracked(root: Path, rel: str) -> bool | None:
    """True/False = có/không trong index (`git ls-files --error-unmatch`); None = không có git."""
    proc = _git(root, "ls-files", "--error-unmatch", "--", rel)
    if proc is None:
        return None
    return proc.returncode == 0


# --------------------------------------------------------------------------- parse


def parse_log(text: str) -> tuple[dict[str, str], list[str], list[int], list[int]]:
    """Trả (khoá `# parity:` → giá trị, lỗi cấu trúc, số thứ tự TAP ok, số thứ tự TAP not ok)."""
    values: dict[str, str] = {}
    errors: list[str] = []
    seen_conflict: set[str] = set()
    ok_nums: list[int] = []
    notok_nums: list[int] = []
    for lineno, line in enumerate(text.splitlines(), 1):
        m = RE_PARITY_LINE.match(line)
        if m:
            for key, value in RE_PAIR.findall(m.group(1)):
                if key not in LOG_COUNT_KEYS and key != "KET_LUAN":
                    continue
                prev = values.get(key)
                if prev is not None and prev != value:
                    if key not in seen_conflict:
                        seen_conflict.add(key)
                        errors.append(f"{key} xuất hiện hai giá trị khác nhau ({prev} ≠ {value}) ở dòng {lineno}")
                    continue
                values[key] = value
            continue
        m = RE_TAP_OK.match(line)
        if m:
            ok_nums.append(int(m.group(1)))
            continue
        m = RE_TAP_NOTOK.match(line)
        if m:
            notok_nums.append(int(m.group(1)))
    return values, errors, ok_nums, notok_nums


# --------------------------------------------------------------------------- kiểm một cây


def check_root(root: Path) -> Result:
    res = Result()
    baseline_path = root / BASELINE_REL

    if not baseline_path.is_file():
        res.fail("E_BASELINE_MISSING", f"không có {BASELINE_REL} (baseline parity là bằng chứng bắt buộc)")
        return res

    try:
        raw = baseline_path.read_bytes()
    except OSError as exc:
        res.fail("E_BASELINE_PARSE", f"không đọc được {BASELINE_REL}: {exc}")
        return res
    try:
        data = tomllib.loads(raw.decode("utf-8"))
    except (UnicodeDecodeError, tomllib.TOMLDecodeError) as exc:
        res.fail("E_BASELINE_PARSE", f"{BASELINE_REL} không phải TOML hợp lệ: {exc}")
        return res

    # Gõ nhầm khoá ⇒ không im lặng: cảnh báo (không ĐỎ, để không chặn vì ghi chú thêm).
    for key in sorted(set(data) - set(REQUIRED_KEYS)):
        res.note(f"W_BASELINE_KEY_UNKNOWN: khoá `{key}` không thuộc baseline — bỏ qua")

    missing = [k for k in REQUIRED_KEYS if k not in data]
    if missing:
        res.fail("E_BASELINE_KEY", f"thiếu trường bắt buộc: {', '.join(missing)}")
        return res

    # Kiểu: bốn số đếm là int (bool là int trong Python — loại tường minh); phần còn lại là str.
    for key in INT_KEYS:
        if isinstance(data[key], bool) or not isinstance(data[key], int):
            res.fail("E_BASELINE_TYPE", f"`{key}` phải là số nguyên, nhận {type(data[key]).__name__}")
        elif data[key] < 0:
            res.fail("E_BASELINE_TYPE", f"`{key}` không được âm ({data[key]})")
    for key in STR_KEYS:
        if not isinstance(data[key], str):
            res.fail("E_BASELINE_TYPE", f"`{key}` phải là chuỗi, nhận {type(data[key]).__name__}")
    if res.fails:
        return res
    if not data["note"].strip():
        res.fail("E_BASELINE_NOTE", "`note` rỗng — baseline known-gap phải ghi **vì sao**")
    if not RE_DATE.match(data["date"]):
        res.fail("E_DATE_FORMAT", f"`date` phải dạng YYYY-MM-DD, nhận {data['date']!r}")

    status = data["status"]
    if status not in ALLOWED_STATUS:
        res.fail("E_STATUS_UNKNOWN", f"`status`={status!r} không thuộc {list(ALLOWED_STATUS)}")

    # Số học nội tại: total = ok + not_ok (deferred nằm **ngoài** total, khớp `run.sh`).
    total, ok, not_ok = data["total"], data["ok"], data["not_ok"]
    if ok + not_ok != total:
        res.fail("E_SUM", f"ok+not_ok={ok + not_ok} ≠ total={total}")
    if not_ok > 0 and status != "known-gap":
        res.fail("E_STATUS_CONFLICT", f"not_ok={not_ok} nhưng status={status!r} (phải `known-gap`)")

    # Đường dẫn log: tương đối, không `..`, phải có thật.
    run_log = data["run_log"]
    if os.path.isabs(run_log) or ".." in Path(run_log).parts:
        res.fail("E_LOG_PATH", f"`run_log` phải là đường dẫn tương đối trong repo: {run_log!r}")
        return res
    log_path = root / run_log
    if not log_path.is_file():
        res.fail("E_LOG_MISSING", f"`run_log` không có thật: {run_log}")
        return res

    # Bằng chứng phải **nằm trong git** (index): log lịch sử không tracked = không tái kiểm được.
    for rel, code in ((run_log, "E_LOG_UNTRACKED"), (BASELINE_REL, "E_BASELINE_UNTRACKED")):
        tracked = is_tracked(root, rel)
        if tracked is None:
            res.fail("E_GIT_MISSING", "không chạy được `git ls-files` — không xác thực được trạng thái tracked")
            break
        if not tracked:
            res.fail(code, f"{rel} chưa được `git add`/commit — bằng chứng phải ở trong repo")

    # Log: parse + đối chiếu.
    try:
        log_text = log_path.read_text(encoding="utf-8", errors="replace")
    except OSError as exc:
        res.fail("E_LOG_PARSE", f"không đọc được {run_log}: {exc}")
        return res

    values, log_errors, ok_nums, notok_nums = parse_log(log_text)
    for err in log_errors:
        res.fail("E_LOG_CONFLICT", f"{run_log}: {err}")
    if not values:
        res.fail("E_LOG_PARSE", f"{run_log} không có dòng `# parity: …=…` nào")
        return res

    for key in LOG_COUNT_KEYS:
        if key not in values:
            res.fail("E_LOG_PARSE", f"{run_log} thiếu khoá `{key}=` trong dòng `# parity:`")
            continue
        if not re.fullmatch(r"\d+", values[key]):
            res.fail("E_LOG_PARSE", f"{run_log}: `{key}={values[key]}` không phải số")
            continue
        if int(values[key]) != data[key]:
            res.fail(f"E_MISMATCH_{key.upper()}", f"baseline {key}={data[key]} ≠ log {key}={values[key]}")

    # Kết luận của log phải khớp `status` — kiểm **trước** khi cắt sớm vì lỗi số đếm, để mỗi mã
    # đỏ có tên luôn được báo (một log not_ok mà baseline khai "green" là lời khai sai, không phải
    # chuyện lệch số).
    ket_luan = values.get("KET_LUAN")
    if ket_luan == "not_ok" and status != "known-gap":
        res.fail(
            "E_KET_LUAN_CONFLICT",
            f"{run_log} kết luận `KET_LUAN=not_ok` nhưng baseline khai status={status!r}",
        )
    if ket_luan is None:
        res.note("W_KET_LUAN_ABSENT: log không có dòng `KET_LUAN=` — không đối chiếu được kết luận")

    if res.fails:
        return res

    # Thân TAP phải khớp số đếm — chặn "sửa mỗi dòng tổng kết".
    if len(ok_nums) != ok or len(notok_nums) != not_ok:
        res.fail(
            "E_TAP_COUNT",
            f"{run_log}: TAP có ok={len(ok_nums)} not_ok={len(notok_nums)}, "
            f"dòng tổng kết khai ok={ok} not_ok={not_ok}",
        )
    nums = sorted(ok_nums + notok_nums)
    if nums != list(range(1, total + 1)):
        res.fail("E_TAP_SEQ", f"{run_log}: số thứ tự TAP không liên tục 1..{total} ({nums[:8]}…)")

    res.note(
        "# parity-baseline: status=%s total=%d ok=%d not_ok=%d deferred=%d run_log=%s (tracked)"
        % (status, total, ok, not_ok, data["deferred"], run_log)
    )
    return res


# --------------------------------------------------------------------------- selftest

GOOD_BASELINE = """status = "known-gap"
total = 4
ok = 2
not_ok = 2
deferred = 0
run_log = "agent/JOURNAL/k6r02/run.log"
date = "2026-12-10"
note = "ca tự kiểm"
"""

GOOD_LOG = """# run.sh: thân TAP giả cho ca tự kiểm (không QEMU)
# parity: total=4 ok=2 deferred=0 active=4
ok 1 - help
ok 2 - echo
not ok 3 - cd: expect không khớp
not ok 4 - pwd: expect không khớp
# parity: not_ok=2 timeout=0
# parity: KET_LUAN=not_ok (exit 3)
"""

LOG_REL = "agent/JOURNAL/k6r02/run.log"


def _write(root: Path, rel: str, text: str) -> None:
    path = root / rel
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8")


def _git_init(root: Path) -> None:
    root.mkdir(parents=True, exist_ok=True)
    proc = _git(root, "init", "-q")
    if proc is None or proc.returncode != 0:
        raise RuntimeError("không `git init` được thư mục tạm cho ca tự kiểm")


def _git_add(root: Path, *rels: str) -> None:
    proc = _git(root, "add", "--", *rels)
    if proc is None or proc.returncode != 0:
        raise RuntimeError("không `git add` được tệp của ca tự kiểm")


def _fixture(
    scratch: Path,
    name: str,
    *,
    baseline: str | None = GOOD_BASELINE,
    log: str | None = GOOD_LOG,
    track: tuple[str, ...] = (BASELINE_REL, LOG_REL),
) -> Path:
    root = scratch / name
    _git_init(root)
    if baseline is not None:
        _write(root, BASELINE_REL, baseline)
    if log is not None:
        _write(root, LOG_REL, log)
    # Chỉ `git add` tệp **có thật** — ca cố ý thiếu baseline/log vẫn dựng được cây tạm.
    existing = tuple(rel for rel in track if (root / rel).is_file())
    if existing:
        _git_add(root, *existing)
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
    # Ca ÂM phải thật sự ĐỎ: `res.fails` rỗng nghĩa là phép kiểm không bắt được gì.
    if not res.fails:
        fails.append(f"(ca {counter[0]} `{name}`) muốn ĐỎ `{want}` nhưng máy kiểm PASS")


def selftest() -> int:
    fails: list[str] = []
    counter = [0]
    with tempfile.TemporaryDirectory(prefix="kt688-parity-selftest.") as tmp:
        scratch = Path(tmp)
        try:
            # 1) ĐỐI CHỨNG DƯƠNG — thiếu ca này thì một máy kiểm luôn-ĐỎ cũng "qua" mọi ca âm.
            _expect(scratch, counter, fails, "positive", _fixture(scratch, "positive"), None)

            # 2) thiếu baseline
            _expect(scratch, counter, fails, "missing-baseline", _fixture(scratch, "missing-baseline", baseline=None), "E_BASELINE_MISSING")

            # 3) baseline trỏ log không có thật
            _expect(scratch, counter, fails, "missing-log", _fixture(scratch, "missing-log", log=None), "E_LOG_MISSING")

            # 4) log có trên đĩa nhưng **không tracked** ⇒ bằng chứng không thuộc repo
            _expect(
                scratch,
                counter,
                fails,
                "untracked-log",
                _fixture(scratch, "untracked-log", track=(BASELINE_REL,)),
                "E_LOG_UNTRACKED",
            )

            # 5) baseline lệch log ở `total`
            _expect(
                scratch,
                counter,
                fails,
                "mismatch-total",
                _fixture(scratch, "mismatch-total", baseline=GOOD_BASELINE.replace("total = 4", "total = 5").replace("not_ok = 2", "not_ok = 3")),
                "E_MISMATCH_TOTAL",
            )

            # 6) ok + not_ok ≠ total
            _expect(
                scratch,
                counter,
                fails,
                "sum",
                _fixture(scratch, "sum", baseline=GOOD_BASELINE.replace("not_ok = 2", "not_ok = 3")),
                "E_SUM",
            )

            # 7) status lạ
            _expect(
                scratch,
                counter,
                fails,
                "status-unknown",
                _fixture(scratch, "status-unknown", baseline=GOOD_BASELINE.replace('status = "known-gap"', 'status = "banana"')),
                "E_STATUS_UNKNOWN",
            )

            # 8) log kết luận not_ok mà baseline khai xanh
            _expect(
                scratch,
                counter,
                fails,
                "ket-luan-conflict",
                _fixture(scratch, "ket-luan-conflict", baseline=GOOD_BASELINE.replace('status = "known-gap"', 'status = "green"')),
                "E_KET_LUAN_CONFLICT",
            )

            # 9) not_ok > 0 mà status không phải known-gap
            _expect(
                scratch,
                counter,
                fails,
                "status-conflict",
                _fixture(scratch, "status-conflict", baseline=GOOD_BASELINE.replace('status = "known-gap"', 'status = "green"')),
                "E_STATUS_CONFLICT",
            )

            # 10) thiếu trường bắt buộc
            bad_key = "\n".join(line for line in GOOD_BASELINE.splitlines() if not line.startswith("not_ok")) + "\n"
            _expect(scratch, counter, fails, "missing-key", _fixture(scratch, "missing-key", baseline=bad_key), "E_BASELINE_KEY")

            # 11) sai kiểu (`ok` là chuỗi)
            _expect(
                scratch,
                counter,
                fails,
                "bad-type",
                _fixture(scratch, "bad-type", baseline=GOOD_BASELINE.replace("ok = 2", 'ok = "2"')),
                "E_BASELINE_TYPE",
            )

            # 12) log không có dòng `# parity:` nào
            _expect(
                scratch,
                counter,
                fails,
                "log-parse",
                _fixture(scratch, "log-parse", log="ok 1 - help\nnot ok 2 - cd\n"),
                "E_LOG_PARSE",
            )

            # 13) hai dòng tổng kết mâu thuẫn nhau
            conflict_log = GOOD_LOG.replace("# parity: total=4 ok=2 deferred=0 active=4", "# parity: total=4 ok=2 deferred=0 active=4\n# parity: total=5 ok=2")
            _expect(scratch, counter, fails, "log-conflict", _fixture(scratch, "log-conflict", log=conflict_log), "E_LOG_CONFLICT")

            # 14) thân TAP ít hơn số đếm (log "đá" khỏi nội dung)
            _expect(
                scratch,
                counter,
                fails,
                "tap-count",
                _fixture(scratch, "tap-count", log=GOOD_LOG.replace("not ok 4 - pwd: expect không khớp\n", "")),
                "E_TAP_COUNT",
            )

            # 15) đánh số TAP không liên tục
            _expect(
                scratch,
                counter,
                fails,
                "tap-seq",
                _fixture(scratch, "tap-seq", log=GOOD_LOG.replace("not ok 4 - pwd", "not ok 7 - pwd")),
                "E_TAP_SEQ",
            )

            # 16) ngày sai định dạng
            _expect(
                scratch,
                counter,
                fails,
                "bad-date",
                _fixture(scratch, "bad-date", baseline=GOOD_BASELINE.replace('date = "2026-12-10"', 'date = "10/12/2026"')),
                "E_DATE_FORMAT",
            )

            # 17) `note` rỗng — known-gap mà không giải thích là lời khai suông
            _expect(
                scratch,
                counter,
                fails,
                "empty-note",
                _fixture(scratch, "empty-note", baseline=GOOD_BASELINE.replace('note = "ca tự kiểm"', 'note = "   "')),
                "E_BASELINE_NOTE",
            )
        except (RuntimeError, OSError) as exc:
            fails.append(f"hạ tầng tự kiểm hỏng: {exc}")

    if counter[0] != SELFTEST_CASES_EXPECTED:
        fails.append(f"chạy {counter[0]} ca, hằng `SELFTEST_CASES_EXPECTED`={SELFTEST_CASES_EXPECTED} — cập nhật hằng cùng lúc")
    for line in fails:
        print(f"E_SELFTEST: {line}")
    if fails:
        print(f"# parity-baseline-selftest: cases={counter[0]} FAIL ({len(fails)} lỗi)")
        return 1
    print(f"# parity-baseline-selftest: cases={counter[0]} PASS (1 dương + {counter[0] - 1} âm, 0 QEMU)")
    return 0


# --------------------------------------------------------------------------- main


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="KT-688 — máy kiểm baseline parity (fail-closed, chỉ đọc, 0 QEMU).",
    )
    parser.add_argument("--root", default=".", help="gốc repo (mặc định: thư mục hiện tại)")
    parser.add_argument("--selftest", action="store_true", help=f"{SELFTEST_CASES_EXPECTED} ca trong thư mục tạm")
    args = parser.parse_args(argv)

    if args.selftest:
        return selftest()

    root = Path(args.root).resolve()
    if not root.is_dir():
        sys.stderr.write(f"check-parity-baseline: --root không phải thư mục: {root}\n")
        return 2

    res = check_root(root)
    for line in res.notes:
        if line.startswith("W_"):
            print(f"# {line}")
    if res.fails:
        for line in res.fails:
            print(f"E {line}")
        print(f"# parity-baseline: FAIL ({len(res.fails)} mã đỏ) root={root}")
        return 1
    for line in res.notes:
        if not line.startswith("W_"):
            print(line)
    print("# parity-baseline: PASS (baseline khớp log đã commit)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
