#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
"""KT-688 (K6R-02) — máy kiểm **baseline parity** (fail-closed).

**KT-717** (2026-12-12) — thêm **danh tính ảnh đo**: `build_inputs` + `build_dirty` của baseline
phải khớp dòng `# build: algo=… inputs=… dirty=…` trong log. Baseline cũ chỉ so **đường đo**
(`mode`/`image`/`negative`/`disk`), nên một log đo ảnh **cũ** (cùng đường, cùng đĩa) vẫn "khớp"
baseline — đúng lỗi cần chặn khi kernel cuối `inputs=c0750201…` thay ảnh `b749dd93…` của KT-702.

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
   `total`, `ok`, `not_ok`, `deferred`, `run_log`, `date`, `status`, `note` + **danh tính phép
   đo**: `mode` (`transcript|serial`), `image` (`product|ktest-proc|custom`),
   `negative` (`none|wrong-expect|no-send|no-shell`), **(KT-717)** `build_inputs` (16 hex của
   dòng `# build:`), `build_dirty` (`0|1`), và **(KT-702)** `disk` (sha256 của ảnh đĩa
   seed hoặc `none`), `disk_blocks` (số block của đĩa seed; `0` khi không có đĩa), `seed` (tên/đường
   dẫn công thức seed tất định — `none` khi không có đĩa).
   **KT-706** — bảng con `[negative_case.no-shell]`: ca âm "tắt shell" (ảnh **không**
   `product-shell`/`product-pager`, không có `# shell: up`) là một phép đo **phải đỏ**; máy kiểm
   bắt buộc mục này, đòi `ok=0`, `not_ok=total`, `KET_LUAN`/`exit` khớp `expect_ket_luan`/
   `expect_exit`, mọi dòng `not ok` đúng phân loại `khong thay shell trong log`, và log **không**
   được chứa `# shell: up` (nếu có thì ca âm sai tiền đề).
2. Đọc **log đã commit** (`run_log`), parse các dòng `# parity: …=…` để lấy `total`, `ok`,
   `not_ok`, `deferred`, `KET_LUAN`; đối chiếu **dòng đầu `# run.sh:`** để bắt buộc log được đo
   đúng `mode`/`image`/`negative` mà baseline khai — KT-700: log `ktest-proc` từng bị đọc như
   "năng lực shell sản phẩm" chỉ vì không ai so ảnh/mode của log với lời khai; đồng thời đếm
   **thân TAP** (`ok N - …` / `not ok N - …`) để con số trong log không thể "đá" khỏi nội dung.
3. ĐỎ (mã có tên) khi: thiếu baseline/log, log (hoặc baseline) **không tracked**
   (`git ls-files --error-unmatch`), số trong baseline ≠ log, `ok + not_ok != total`, `status`
   lạ, `status` khai "xanh" nhưng `not_ok > 0`, log kết luận `KET_LUAN=not_ok` mà baseline
   không phải `known-gap`, `mode`/`negative` lạ (`E_MODE_UNKNOWN`/`E_NEGATIVE_UNKNOWN`), log
   thiếu dòng `# run.sh:` (`E_LOG_HEADER`), log khai một `mode`/`image`/`negative` khác
   baseline (`E_LOG_MODE_MISMATCH`/`E_LOG_IMAGE_MISMATCH`/`E_LOG_NEGATIVE_MISMATCH`), hoặc dòng
   `# build:` của log không khớp `build_inputs`/`build_dirty` của baseline (`E_LOG_BUILD_*`).
   Fail-closed: mọi trường không đọc được/lạ ⇒ ĐỎ, không PASS mặc định.

Vì sao **không** sửa `spec/`
----------------------------
Khoảng trống của vòng `transcript` cũ là **năng lực của ảnh demo** (script nội bộ kernel), không
phải lỗi của `spec/v1-parity.toml`. Task này chỉ thêm máy kiểm **sự thật của lời khai**; muốn nâng
`ok` thì phải **đo đúng ảnh + đúng đường** (KT-700: `--mode serial --image product`) rồi cập nhật
baseline theo log thật — không nới ngưỡng, không sửa baseline cho khớp ý muốn.

Giới hạn (ghi rõ để không ai đọc quá lời)
----------------------------------------
Máy kiểm chứng minh **baseline khớp log đã commit và log ấy có trong git**, không chạy lại
QEMU/parity và không xác thực lại phép đo. Log vẫn có thể bị sửa bởi người có quyền ghi; thứ
chặn việc đó là lịch sử git + review, không phải tệp này.

Dùng
----
    python3.12 tools/check-parity-baseline.py --root <REPO_ROOT>
    python3.12 tools/check-parity-baseline.py --selftest     # 39 ca, thuần thư mục tạm + git init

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

# Trường **bắt buộc** của baseline: bốn số đếm + đường dẫn log + ngày + trạng thái + lý do
# + **danh tính phép đo** (`mode`/`image`/`negative`) — KT-700: không có ba trường này thì một
# log đo sai ảnh/đường vẫn "khớp" baseline mà không ai thấy. **KT-702** thêm `disk`/`disk_blocks`/
# `seed`: 12 lệnh FS của spec chỉ đo được **có đĩa**, nên log không đĩa mà khai có đĩa (hoặc ngược
# lại) phải bị bắt.
# **KT-717** — danh tính **ảnh đo** (dòng `# build:`): `build_inputs` = inputs của bản dựng
# (băm theo nguồn, xem `vifast_kbuild::identity`), `build_dirty` = 0/1. Thiếu hai trường này thì
# một log đo ảnh **cũ** vẫn "khớp" baseline chỉ vì cùng mode/ảnh/đĩa — đúng lỗi cần chặn ở
# KT-717 (kernel cuối inputs=c0750201… thay ảnh b749dd93… của KT-702).
INT_KEYS = ("total", "ok", "not_ok", "deferred", "disk_blocks", "build_dirty")
STR_KEYS = ("run_log", "date", "status", "note", "mode", "image", "negative", "disk", "seed", "build_inputs")
REQUIRED_KEYS = INT_KEYS + STR_KEYS

# `status` hợp lệ. `known-gap` = có not_ok **đã biết** và đã ghi lý do; `green` = không còn
# not_ok. Bất kỳ giá trị khác ⇒ ĐỎ `E_STATUS_UNKNOWN` (không có trạng thái "tạm tha").
ALLOWED_STATUS = ("known-gap", "green")

# Danh tính phép đo — giá trị lạ ⇒ ĐỎ (`E_MODE_UNKNOWN`/`E_NEGATIVE_UNKNOWN`);
# khớp với cột `mode=` / `negative=` mà `test/parity/run.sh` in ở dòng đầu log.
ALLOWED_MODE = ("transcript", "serial")
ALLOWED_NEGATIVE = ("none", "wrong-expect", "no-send", "no-shell")

# **KT-706** — bảng con ca âm `no-shell` (ảnh không `product-shell`/`product-pager`). Đây là phép
# đo **phải đỏ**: `status = "expected-red"` (KHÔNG dùng `known-gap` — không phải nợ, mà là tiền
# đề của phép kiểm), `ok` phải 0 và `not_ok` phải bằng `total`. `expect_ket_luan`/`expect_exit`
# ghim kết luận runner phải in (ca âm không được "xanh" theo đường khác).
NEG_CASE_KEY = "negative_case"
NEG_CASE_NAME = "no-shell"
NEG_REQUIRED_INT_KEYS = ("total", "ok", "not_ok", "deferred", "disk_blocks", "expect_exit", "build_dirty")
NEG_REQUIRED_STR_KEYS = (
    "run_log",
    "date",
    "status",
    "note",
    "mode",
    "image",
    "negative",
    "disk",
    "seed",
    "build_inputs",
    "expect_ket_luan",
)
NEG_REQUIRED_KEYS = NEG_REQUIRED_INT_KEYS + NEG_REQUIRED_STR_KEYS
NEG_ALLOWED_STATUS = ("expected-red",)
KNOWN_TOP_KEYS = REQUIRED_KEYS + (NEG_CASE_KEY,)

# `${sha256}` của đĩa seed hoặc `none`. Không chấp nhận đường dẫn trong baseline: danh tính phép
# đo là **byte của seed**, không phải chỗ đặt tệp (P20 — cùng lý do với ảnh).
RE_DISK = re.compile(r"^(none|[0-9a-f]{64})$")

# **KT-717** — dòng danh tính ảnh do kernel/build-script in ở **mỗi** boot:
# `# build: algo=kt134-v6 inputs=<hex> dirty=0|1`. Baseline phải khai đúng cặp này; log aggregate
# của runner chứa dòng ấy 28 lần (mỗi boot một lần) nên máy kiểm đòi mọi dòng **cùng** một cặp.
RE_BUILD = re.compile(r"^# build: algo=(\S+) inputs=([0-9a-f]{8,64}) dirty=([01])$", re.MULTILINE)
RE_BUILD_INPUTS = re.compile(r"^[0-9a-f]{8,64}$")

# Số ca tự kiểm — chốt fail-closed: thêm/bớt ca mà không sửa hằng ⇒ ĐỎ.
SELFTEST_CASES_EXPECTED = 39

RE_PARITY_LINE = re.compile(r"^#\s*parity:\s*(.*)$")
RE_RUNSH_LINE = re.compile(r"^#\s*run\.sh:\s*(.*)$")
RE_PAIR = re.compile(r"([A-Za-z_][A-Za-z0-9_]*)=(\S+)")
RE_TAP_OK = re.compile(r"^ok (\d+) - ")
RE_TAP_NOTOK = re.compile(r"^not ok (\d+) - ")
RE_DATE = re.compile(r"^\d{4}-\d{2}-\d{2}$")
# **KT-706** — `# parity: KET_LUAN=<nhãn> (exit <N>)`: chốt exit code của ca âm.
RE_KET_EXIT = re.compile(r"KET_LUAN=(\S+)\s+\(exit (\d+)\)")
# Dấu hiệu ảnh **có** shell — ca âm `no-shell` đòi log **không** có dòng này.
RE_SHELL_UP = re.compile(r"^# shell: up ", re.MULTILINE)

# Dòng TAP do **kernel** in trong **mỗi** log boot của ảnh sản phẩm (D2-348: đúng một
# `ok 1 - k3 boot` mỗi boot). Log aggregate của runner chứa ảnh chụp **mỗi lệnh một boot**
# (KT-700: 28 boot), nên nếu đếm cả các dòng ấy thì chúng trùng số thứ tự với TAP của runner
# ⇒ `E_TAP_SEQ` đỏ oan. Chỉ bỏ **đúng** marker boot này; mọi dòng TAP khác vẫn bị đếm
# (fail-closed với ảnh/ suite lạ in TAP riêng).
KERNEL_BOOT_TAP = re.compile(r"^ok \d+ - k3 boot$")

LOG_COUNT_KEYS = ("total", "ok", "not_ok", "deferred")
# **KT-706** — khoá chỉ ca âm `no-shell` dùng: `khong_co_shell` + `timeout` (phân loại của runner).
LOG_EXTRA_KEYS = ("khong_co_shell", "timeout")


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


def parse_log(text: str) -> tuple[dict[str, str], list[str], list[int], list[int], int]:
    """Trả (khoá `# parity:` → giá trị, lỗi cấu trúc, số thứ tự TAP ok, số thứ tự TAP not ok,
    số dòng TAP boot của kernel đã bỏ qua)."""
    values: dict[str, str] = {}
    errors: list[str] = []
    seen_conflict: set[str] = set()
    ok_nums: list[int] = []
    notok_nums: list[int] = []
    kernel_ignored = 0
    for lineno, line in enumerate(text.splitlines(), 1):
        m = RE_PARITY_LINE.match(line)
        if m:
            for key, value in RE_PAIR.findall(m.group(1)):
                if key not in LOG_COUNT_KEYS and key not in LOG_EXTRA_KEYS and key != "KET_LUAN":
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
            if KERNEL_BOOT_TAP.match(line):
                kernel_ignored += 1
                continue
            ok_nums.append(int(m.group(1)))
            continue
        m = RE_TAP_NOTOK.match(line)
        if m:
            notok_nums.append(int(m.group(1)))
    return values, errors, ok_nums, notok_nums, kernel_ignored

def parse_exit(text: str) -> int | None:
    """Đọc exit code từ dòng `# parity: KET_LUAN=<nhãn> (exit <N>)`; `None` khi thiếu/không parse."""
    m = RE_KET_EXIT.search(text)
    if m is None:
        return None
    return int(m.group(2))


def parse_header(text: str) -> dict[str, str] | None:
    """Đọc **dòng `# run.sh:` đầu tiên** — danh tính phép đo do runner in trước mọi boot.

    Trả `None` khi log không có dòng đó (log lạ/không do `test/parity/run.sh` sinh) ⇒ nơi gọi
    ĐỎ `E_LOG_HEADER` (fail-closed: không xác thực được log được đo bằng ảnh/mode nào).
    """
    for line in text.splitlines():
        m = RE_RUNSH_LINE.match(line)
        if m:
            return dict(RE_PAIR.findall(m.group(1)))
    return None


def parse_build(text: str) -> tuple[dict[str, str] | None, list[str]]:
    """**KT-717** — đọc các dòng `# build: algo=… inputs=… dirty=…` của kernel.

    Trả `(bản ghi đầu tiên | None, danh sách `inputs` khác nhau)`. Log aggregate của runner chứa
    dòng này ở **mỗi** boot: cùng một ảnh ⇒ cùng cặp; khác cặp ⇒ log trộn nhiều ảnh (ĐỎ). `None`
    = log không có dòng danh tính nào (nơi gọi ĐỎ `E_LOG_BUILD_MISSING`/`E_NEG_LOG_BUILD_MISSING`).
    """
    pairs: list[tuple[str, str, str]] = []
    for line in text.splitlines():
        m = RE_BUILD.match(line)
        if m:
            pairs.append((m.group(1), m.group(2), m.group(3)))
    if not pairs:
        return None, []
    distinct_inputs = sorted({p[1] for p in pairs})
    first = pairs[0]
    return {"algo": first[0], "inputs": first[1], "dirty": first[2]}, distinct_inputs


# --------------------------------------------------------------------------- ca âm no-shell


def check_negative_case(root: Path, cases: object, res: Result) -> None:
    """**KT-706** — kiểm bảng con `[negative_case.no-shell]`: ca âm **"tắt shell"** phải đỏ.

    Vì sao tách khỏi baseline dương: baseline dương chứng minh "ảnh có shell ⇒ 28 mục đạt"; nó
    **không** chứng minh phép đo có răng khi ảnh **không** có shell. Runner cũ mô tả ca âm ấy bằng
    `--image product` ("ảnh chưa có shell") — mô tả đó sai từ KT-77b (ảnh sản phẩm đã có shell).
    Hàm này fail-closed: đòi `status=expected-red`, `ok=0`, `not_ok=total`, `KET_LUAN=khong_co_shell`,
    `exit=5`, mọi `not ok` đúng phân loại "khong thay shell trong log", và log **không** có
    `# shell: up` (nếu có thì ca âm sai tiền đề, không được đọc là đỏ của parity).
    """
    if not isinstance(cases, dict):
        res.fail(
            "E_NEG_CASE_MISSING",
            f"thiếu bảng `[{NEG_CASE_KEY}.{NEG_CASE_NAME}]` — ca âm 'tắt shell' là bằng chứng bắt buộc",
        )
        return
    for name in sorted(set(cases) - {NEG_CASE_NAME}):
        res.note(f"W_NEG_CASE_UNKNOWN: mục `{NEG_CASE_KEY}.{name}` không thuộc ca âm — bỏ qua")
    case = cases.get(NEG_CASE_NAME)
    if not isinstance(case, dict):
        res.fail("E_NEG_CASE_MISSING", f"thiếu mục `[{NEG_CASE_KEY}.{NEG_CASE_NAME}]`")
        return

    missing = [k for k in NEG_REQUIRED_KEYS if k not in case]
    if missing:
        res.fail("E_NEG_KEY", f"ca âm `{NEG_CASE_NAME}` thiếu trường bắt buộc: {', '.join(missing)}")
        return
    bad = False
    for key in NEG_REQUIRED_INT_KEYS:
        if isinstance(case[key], bool) or not isinstance(case[key], int):
            res.fail("E_NEG_TYPE", f"`{key}` phải là số nguyên, nhận {type(case[key]).__name__}")
            bad = True
        elif case[key] < 0:
            res.fail("E_NEG_TYPE", f"`{key}` không được âm ({case[key]})")
            bad = True
    for key in NEG_REQUIRED_STR_KEYS:
        if not isinstance(case[key], str):
            res.fail("E_NEG_TYPE", f"`{key}` phải là chuỗi, nhận {type(case[key]).__name__}")
            bad = True
    if bad:
        return

    if not case["note"].strip():
        res.fail("E_NEG_NOTE", "`note` rỗng — ca âm phải ghi rõ ảnh/đường đo và vì sao đỏ")
    if not RE_DATE.match(case["date"]):
        res.fail("E_NEG_DATE_FORMAT", f"`date` phải dạng YYYY-MM-DD, nhận {case['date']!r}")
    if case["status"] not in NEG_ALLOWED_STATUS:
        res.fail(
            "E_NEG_STATUS_UNKNOWN",
            f"`status`={case['status']!r} không thuộc {list(NEG_ALLOWED_STATUS)} "
            "(ca âm 'tắt shell' là phép đo phải đỏ, không phải known-gap)",
        )
    if case["mode"] not in ALLOWED_MODE:
        res.fail("E_NEG_MODE_UNKNOWN", f"`mode`={case['mode']!r} không thuộc {list(ALLOWED_MODE)}")
    if case["negative"] != NEG_CASE_NAME:
        res.fail("E_NEG_NEGATIVE", f"`negative`={case['negative']!r} (phải {NEG_CASE_NAME!r})")
    if not case["image"].strip():
        res.fail("E_NEG_IMAGE_EMPTY", "`image` rỗng — phải nêu ảnh không shell đã đo")

    # Nhất quán đĩa seed (cùng luật với baseline dương, mã riêng của ca âm).
    disk = case["disk"]
    seed = case["seed"].strip()
    if not RE_DISK.match(disk):
        res.fail("E_NEG_DISK_FORMAT", f"`disk` phải là sha256 64 hex hoặc \"none\", nhận {disk!r}")
    if not seed:
        res.fail("E_NEG_SEED_EMPTY", "`seed` rỗng — phải nêu công thức seed (hoặc \"none\")")
    if disk == "none":
        if case["disk_blocks"] != 0:
            res.fail("E_NEG_DISK_BLOCKS_WITHOUT_DISK", f"`disk=none` nhưng `disk_blocks`={case['disk_blocks']}")
        if seed and seed != "none":
            res.fail("E_NEG_SEED_WITHOUT_DISK", f"`disk=none` nhưng `seed`={seed!r}")
    else:
        if seed == "none":
            res.fail("E_NEG_SEED_MISSING", "có `disk` nhưng `seed=none`")
        if case["disk_blocks"] <= 0:
            res.fail("E_NEG_DISK_BLOCKS_FORMAT", f"có `disk` nhưng `disk_blocks`={case['disk_blocks']}")

    # Kỳ vọng cốt lõi: **0 xanh**, mọi mục đỏ; kết luận/exit đúng hợp đồng của runner (`exit 5`).
    total, ok, not_ok = case["total"], case["ok"], case["not_ok"]
    if total <= 0:
        res.fail("E_NEG_TOTAL", f"`total`={total} (phải > 0)")
    if ok != 0:
        res.fail("E_NEG_OK", f"ca âm 'tắt shell' phải `ok=0`, nhận {ok}")
    if not_ok != total:
        res.fail("E_NEG_NOT_OK", f"`not_ok`={not_ok} ≠ `total`={total} (mọi mục phải đỏ)")
    if ok + not_ok != total:
        res.fail("E_NEG_SUM", f"ok+not_ok={ok + not_ok} ≠ total={total}")
    if case["expect_ket_luan"] != "khong_co_shell":
        res.fail(
            "E_NEG_EXPECT_KET_LUAN",
            f"`expect_ket_luan`={case['expect_ket_luan']!r} (ca no-shell phải là `khong_co_shell`)",
        )
    if case["expect_exit"] != 5:
        res.fail("E_NEG_EXPECT_EXIT", f"`expect_exit`={case['expect_exit']} (runner trả 5 khi không có shell)")

    run_log = case["run_log"]
    if os.path.isabs(run_log) or ".." in Path(run_log).parts:
        res.fail("E_NEG_LOG_PATH", f"`run_log` phải là đường dẫn tương đối trong repo: {run_log!r}")
        return
    log_path = root / run_log
    if not log_path.is_file():
        res.fail("E_NEG_LOG_MISSING", f"`run_log` của ca âm không có thật: {run_log}")
        return
    tracked = is_tracked(root, run_log)
    if tracked is None:
        res.fail("E_NEG_GIT_MISSING", "không chạy được `git ls-files` cho log ca âm")
    elif not tracked:
        res.fail("E_NEG_LOG_UNTRACKED", f"{run_log} chưa được `git add`/commit — bằng chứng phải ở trong repo")
    try:
        log_text = log_path.read_text(encoding="utf-8", errors="replace")
    except OSError as exc:
        res.fail("E_NEG_LOG_PARSE", f"không đọc được {run_log}: {exc}")
        return

    values, log_errors, ok_nums, notok_nums, kernel_tap = parse_log(log_text)
    if kernel_tap:
        res.note(
            f"W_TAP_BOOT: bỏ {kernel_tap} dòng TAP boot của kernel trong log ca âm "
            "(`ok N - k3 boot`) — không phải TAP của runner"
        )
    for err in log_errors:
        res.fail("E_NEG_LOG_CONFLICT", f"{run_log}: {err}")
    if not values:
        res.fail("E_NEG_LOG_PARSE", f"{run_log} không có dòng `# parity: …=…` nào")
        return

    header = parse_header(log_text)
    if header is None:
        res.fail("E_NEG_LOG_HEADER", f"{run_log} thiếu dòng `# run.sh:` — không xác thực được ảnh/đường")
    else:
        for key, code in (
            ("mode", "E_NEG_LOG_MODE"),
            ("image", "E_NEG_LOG_IMAGE"),
            ("negative", "E_NEG_LOG_NEGATIVE"),
            ("disk", "E_NEG_LOG_DISK"),
        ):
            got = header.get(key)
            if got is None:
                res.fail(f"{code}_MISSING", f"{run_log}: dòng `# run.sh:` thiếu `{key}=`")
            elif got != case[key]:
                res.fail(f"{code}_MISMATCH", f"baseline {key}={case[key]!r} ≠ log {key}={got!r} ({run_log})")
        got_blocks = header.get("disk_blocks")
        if got_blocks is None:
            res.fail("E_NEG_LOG_DISK_BLOCKS_MISSING", f"{run_log}: dòng `# run.sh:` thiếu `disk_blocks=`")
        elif not re.fullmatch(r"\d+", got_blocks):
            res.fail("E_NEG_LOG_DISK_BLOCKS_PARSE", f"{run_log}: `disk_blocks={got_blocks}` không phải số")
        elif int(got_blocks) != case["disk_blocks"]:
            res.fail(
                "E_NEG_LOG_DISK_BLOCKS_MISMATCH",
                f"baseline disk_blocks={case['disk_blocks']} ≠ log disk_blocks={got_blocks} ({run_log})",
            )

    # **KT-717** — ca âm cũng phải đo đúng **ảnh không shell** đã khai (dòng `# build:`), không
    # được lấy log của một ảnh khác cùng đường đo.
    build, build_inputs_seen = parse_build(log_text)
    if build is None:
        res.fail("E_NEG_LOG_BUILD_MISSING", f"{run_log} thiếu dòng `# build: …` — không xác thực được ảnh")
    else:
        if len(build_inputs_seen) > 1:
            res.fail(
                "E_NEG_LOG_BUILD_CONFLICT",
                f"{run_log}: log trộn nhiều build-inputs {build_inputs_seen} — không phải một ảnh",
            )
        if build["inputs"] != case["build_inputs"]:
            res.fail(
                "E_NEG_LOG_BUILD_INPUTS_MISMATCH",
                f"baseline build_inputs={case['build_inputs']!r} ≠ log inputs={build['inputs']!r} ({run_log})",
            )
        if int(build["dirty"]) != case["build_dirty"]:
            res.fail(
                "E_NEG_LOG_BUILD_DIRTY_MISMATCH",
                f"baseline build_dirty={case['build_dirty']} ≠ log dirty={build['dirty']} ({run_log})",
            )

    for key in LOG_COUNT_KEYS:
        if key not in values:
            res.fail("E_NEG_LOG_PARSE", f"{run_log} thiếu khoá `{key}=` trong dòng `# parity:`")
            continue
        if not re.fullmatch(r"\d+", values[key]):
            res.fail("E_NEG_LOG_PARSE", f"{run_log}: `{key}={values[key]}` không phải số")
            continue
        if int(values[key]) != case[key]:
            res.fail(f"E_NEG_MISMATCH_{key.upper()}", f"baseline {key}={case[key]} ≠ log {key}={values[key]}")

    # Phân loại: đúng `khong_co_shell` cho **mọi** boot, không mục nào rơi vào `timeout`.
    got_noshell = values.get("khong_co_shell")
    if got_noshell is None:
        res.fail("E_NEG_KHONG_CO_SHELL", f"{run_log} thiếu `khong_co_shell=` — không chứng minh ca âm")
    elif not re.fullmatch(r"\d+", got_noshell) or int(got_noshell) != not_ok:
        res.fail("E_NEG_KHONG_CO_SHELL", f"`khong_co_shell`={got_noshell} ≠ not_ok={not_ok} ({run_log})")
    got_timeout = values.get("timeout")
    if got_timeout is None:
        res.fail("E_NEG_TIMEOUT", f"{run_log} thiếu `timeout=` — không chứng minh phân loại")
    elif not re.fullmatch(r"\d+", got_timeout) or int(got_timeout) != 0:
        res.fail("E_NEG_TIMEOUT", f"`timeout`={got_timeout} (ca no-shell phải 0) ({run_log})")

    got_kl = values.get("KET_LUAN")
    if got_kl is None:
        res.fail("E_NEG_KET_LUAN_MISSING", f"{run_log} thiếu `KET_LUAN=`")
    elif got_kl != case["expect_ket_luan"]:
        res.fail(
            "E_NEG_KET_LUAN_MISMATCH",
            f"baseline expect_ket_luan={case['expect_ket_luan']!r} ≠ log KET_LUAN={got_kl!r}",
        )
    got_exit = parse_exit(log_text)
    if got_exit is None:
        res.fail("E_NEG_EXIT_MISSING", f"{run_log} thiếu `KET_LUAN=… (exit N)`")
    elif got_exit != case["expect_exit"]:
        res.fail("E_NEG_EXIT_MISMATCH", f"baseline expect_exit={case['expect_exit']} ≠ log exit={got_exit}")

    # Tiền đề của ca âm: ảnh **không** được in `# shell: up` ở bất kỳ boot nào.
    if RE_SHELL_UP.search(log_text):
        res.fail("E_NEG_SHELL_PRESENT", f"{run_log} có `# shell: up` — ảnh không phải 'không shell'")

    # Mọi `not ok` phải đúng phân loại "không thấy shell", không phải timeout/lý do khác.
    bad_reason = [
        line
        for line in log_text.splitlines()
        if line.startswith("not ok ") and "khong thay shell trong log" not in line
    ]
    if bad_reason:
        res.fail(
            "E_NEG_CLASSIFICATION",
            f"{run_log}: {len(bad_reason)} dòng `not ok` không đúng phân loại "
            f"'khong thay shell trong log' (ví dụ: {bad_reason[0][:120]})",
        )

    # Thân TAP: 0 xanh, đúng `total` đỏ, số thứ tự liên tục 1..total.
    if len(ok_nums) != 0:
        res.fail("E_NEG_TAP_OK", f"{run_log}: TAP có {len(ok_nums)} dòng `ok` (ca âm phải 0)")
    if len(notok_nums) != total:
        res.fail(
            "E_NEG_TAP_COUNT",
            f"{run_log}: TAP có not_ok={len(notok_nums)}, dòng tổng kết khai not_ok={not_ok}",
        )
    nums = sorted(ok_nums + notok_nums)
    if nums != list(range(1, total + 1)):
        res.fail("E_NEG_TAP_SEQ", f"{run_log}: số thứ tự TAP không liên tục 1..{total} ({nums[:8]}…)")

    res.note(
        "# parity-baseline: ca_am=%s status=%s total=%d ok=%d not_ok=%d khong_co_shell=%s "
        "KET_LUAN=%s exit=%s shell_up=0 log=%s (tracked)"
        % (
            NEG_CASE_NAME,
            case["status"],
            total,
            ok,
            not_ok,
            got_noshell,
            got_kl,
            got_exit,
            run_log,
        )
    )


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
    # **KT-706** — `negative_case` là bảng con **có chủ đích**, không phải khoá lạ.
    for key in sorted(set(data) - set(KNOWN_TOP_KEYS)):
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

    # Danh tính phép đo phải là giá trị đã biết — không có "mode/negative lạ rồi bỏ qua".
    mode = data["mode"]
    if mode not in ALLOWED_MODE:
        res.fail("E_MODE_UNKNOWN", f"`mode`={mode!r} không thuộc {list(ALLOWED_MODE)}")
    negative = data["negative"]
    if negative not in ALLOWED_NEGATIVE:
        res.fail("E_NEGATIVE_UNKNOWN", f"`negative`={negative!r} không thuộc {list(ALLOWED_NEGATIVE)}")
    if not data["image"].strip():
        res.fail("E_IMAGE_EMPTY", "`image` rỗng — phải nêu ảnh đã đo (product|ktest-proc|custom)")

    # **KT-702** — đĩa seed: `disk` = sha256 của ảnh seed (hoặc `none`), `disk_blocks` = hình học,
    # `seed` = công thức tất định đã dùng. Nhất quán ba chiều: có đĩa ⇔ có seed ⇔ disk_blocks > 0.
    disk = data["disk"]
    seed = data["seed"].strip()
    if not RE_DISK.match(disk):
        res.fail("E_DISK_FORMAT", f"`disk` phải là sha256 64 hex hoặc \"none\", nhận {disk!r}")
    if not seed:
        res.fail("E_SEED_EMPTY", "`seed` rỗng — phải nêu công thức seed (hoặc \"none\")")
    if disk == "none":
        if data["disk_blocks"] != 0:
            res.fail(
                "E_DISK_BLOCKS_WITHOUT_DISK",
                f"`disk=none` nhưng `disk_blocks`={data['disk_blocks']} (phải 0)",
            )
        if seed and seed != "none":
            res.fail("E_SEED_WITHOUT_DISK", f"`disk=none` nhưng `seed`={seed!r} (phải \"none\")")
    else:
        if seed == "none":
            res.fail("E_SEED_MISSING", "có `disk` nhưng `seed=none` — không rõ seed tạo bằng công thức nào")
        if data["disk_blocks"] <= 0:
            res.fail(
                "E_DISK_BLOCKS_FORMAT",
                f"có `disk` nhưng `disk_blocks`={data['disk_blocks']} (phải > 0)",
            )

    # **KT-717** — danh tính ảnh đo: `build_inputs` (16 hex) + `build_dirty` (0/1). Không có hai
    # trường này thì baseline không phân biệt được ảnh kernel cuối với ảnh cũ cùng đường đo.
    if not RE_BUILD_INPUTS.match(data["build_inputs"]):
        res.fail(
            "E_BUILD_INPUTS_FORMAT",
            f"`build_inputs` phải là hex của dòng `# build:` (8..64 ký tự), nhận {data['build_inputs']!r}",
        )
    if data["build_dirty"] not in (0, 1):
        res.fail("E_BUILD_DIRTY_UNKNOWN", f"`build_dirty`={data['build_dirty']} (phải 0 hoặc 1)")

    # Số học nội tại: total = ok + not_ok (deferred nằm **ngoài** total, khớp `run.sh`).
    total, ok, not_ok = data["total"], data["ok"], data["not_ok"]
    if ok + not_ok != total:
        res.fail("E_SUM", f"ok+not_ok={ok + not_ok} ≠ total={total}")
    if not_ok > 0 and status != "known-gap":
        res.fail("E_STATUS_CONFLICT", f"not_ok={not_ok} nhưng status={status!r} (phải `known-gap`)")

    # **KT-706** — ca âm "tắt shell": bảng con bắt buộc, kỳ vọng **đỏ** kiểm độc lập với baseline
    # dương ở trên (một baseline dương xanh vẫn phải chứng minh parity có răng khi ảnh không shell).
    check_negative_case(root, data.get(NEG_CASE_KEY), res)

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

    values, log_errors, ok_nums, notok_nums, kernel_tap = parse_log(log_text)
    if kernel_tap:
        res.note(
            f"W_TAP_BOOT: bỏ {kernel_tap} dòng TAP boot của kernel (`ok N - k3 boot`) — "
            "mỗi boot in một bộ TAP riêng, không phải TAP của runner"
        )
    for err in log_errors:
        res.fail("E_LOG_CONFLICT", f"{run_log}: {err}")
    if not values:
        res.fail("E_LOG_PARSE", f"{run_log} không có dòng `# parity: …=…` nào")
        return res

    # Danh tính phép đo: log **phải** do runner sinh (có dòng `# run.sh:`) và phải đo **đúng**
    # `mode`/`image`/`negative` mà baseline khai. Đây là vế KT-700: một log đo ảnh `ktest-proc`
    # từng được đọc như thể là shell sản phẩm; thiếu phép so này thì lỗi ấy lặp lại được.
    header = parse_header(log_text)
    if header is None:
        res.fail("E_LOG_HEADER", f"{run_log} thiếu dòng `# run.sh:` — không xác thực được mode/ảnh")
    else:
        for key, code in (
            ("mode", "E_LOG_MODE"),
            ("image", "E_LOG_IMAGE"),
            ("negative", "E_LOG_NEGATIVE"),
            # **KT-702** — log phải khai **đúng** đĩa seed (sha256) mà baseline nói; một lượt đo
            # không `-drive` không thể được đọc như lượt đo có đĩa (và ngược lại).
            ("disk", "E_LOG_DISK"),
        ):
            got = header.get(key)
            if got is None:
                res.fail(f"{code}_MISSING", f"{run_log}: dòng `# run.sh:` thiếu `{key}=`")
            elif got != data[key]:
                res.fail(
                    f"{code}_MISMATCH",
                    f"baseline {key}={data[key]!r} ≠ log {key}={got!r} ({run_log})",
                )
        # Hình học đĩa cũng phải khớp: `df` của spec ghim số block dữ liệu của seed, nên "96 block"
        # trong baseline mà log đo ảnh 8192 block là hai phép đo khác nhau.
        got_blocks = header.get("disk_blocks")
        if got_blocks is None:
            res.fail("E_LOG_DISK_BLOCKS_MISSING", f"{run_log}: dòng `# run.sh:` thiếu `disk_blocks=`")
        elif not re.fullmatch(r"\d+", got_blocks):
            res.fail("E_LOG_DISK_BLOCKS_PARSE", f"{run_log}: `disk_blocks={got_blocks}` không phải số")
        elif int(got_blocks) != data["disk_blocks"]:
            res.fail(
                "E_LOG_DISK_BLOCKS_MISMATCH",
                f"baseline disk_blocks={data['disk_blocks']} ≠ log disk_blocks={got_blocks} ({run_log})",
            )

    # **KT-717** — log phải chứng minh nó đo **đúng** ảnh (dòng `# build:` khớp `build_inputs`/
    # `build_dirty` của baseline). Một log cùng mode/ảnh/đĩa nhưng của **kernel cũ** vẫn là phép
    # đo khác — thiếu phép so này thì baseline "kernel cuối" có thể trỏ log của ảnh trước đó.
    build, build_inputs_seen = parse_build(log_text)
    if build is None:
        res.fail("E_LOG_BUILD_MISSING", f"{run_log} thiếu dòng `# build: …` — không xác thực được ảnh")
    else:
        if len(build_inputs_seen) > 1:
            res.fail(
                "E_LOG_BUILD_CONFLICT",
                f"{run_log}: log trộn nhiều build-inputs {build_inputs_seen} — không phải một ảnh",
            )
        if build["inputs"] != data["build_inputs"]:
            res.fail(
                "E_LOG_BUILD_INPUTS_MISMATCH",
                f"baseline build_inputs={data['build_inputs']!r} ≠ log inputs={build['inputs']!r} ({run_log})",
            )
        if int(build["dirty"]) != data["build_dirty"]:
            res.fail(
                "E_LOG_BUILD_DIRTY_MISMATCH",
                f"baseline build_dirty={data['build_dirty']} ≠ log dirty={build['dirty']} ({run_log})",
            )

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
        "# parity-baseline: status=%s total=%d ok=%d not_ok=%d deferred=%d disk_blocks=%d run_log=%s (tracked)"
        % (status, total, ok, not_ok, data["deferred"], data["disk_blocks"], run_log)
    )
    return res


# --------------------------------------------------------------------------- selftest

# Danh tính đĩa seed của ca tự kiểm (chuỗi 64 hex — **không** phải số đo).
GOOD_DISK = "a" * 64
GOOD_SEED = "kt702-96b-v1"

GOOD_BASELINE = f"""status = "known-gap"
total = 4
ok = 2
not_ok = 2
deferred = 0
run_log = "agent/JOURNAL/k6r02/run.log"
date = "2026-12-10"
mode = "serial"
image = "product"
negative = "none"
build_inputs = "0123456789abcdef"
build_dirty = 0
disk = "{GOOD_DISK}"
disk_blocks = 96
seed = "{GOOD_SEED}"
note = "ca tự kiểm"

# **KT-706** — bảng con ca âm `no-shell` của ca tự kiểm (số khác baseline dương để các ca
# `.replace(...)` của bộ tự kiểm không sửa nhầm hai bảng cùng lúc).
[negative_case.no-shell]
status = "expected-red"
total = 3
ok = 0
not_ok = 3
deferred = 0
run_log = "agent/JOURNAL/k6r02/run-neg.log"
date = "2026-12-10"
mode = "serial"
image = "custom"
negative = "no-shell"
build_inputs = "0123456789abcdef"
build_dirty = 0
disk = "{GOOD_DISK}"
disk_blocks = 96
seed = "{GOOD_SEED}"
expect_ket_luan = "khong_co_shell"
expect_exit = 5
note = "ca tự kiểm — ca âm no-shell"
"""

GOOD_LOG = f"""# run.sh: task=KT-77a mode=serial image=product smp=1 negative=none disk={GOOD_DISK} disk_blocks=96
# run.sh: thân TAP giả cho ca tự kiểm (không QEMU)
# build: algo=kt134-v6 inputs=0123456789abcdef dirty=0
# parity: total=4 ok=2 deferred=0 active=4
ok 1 - help
ok 2 - echo
not ok 3 - cd: expect không khớp
not ok 4 - pwd: expect không khớp
# parity: not_ok=2 timeout=0
# parity: KET_LUAN=not_ok (exit 3)
"""

GOOD_NEG_LOG = f"""# run.sh: task=KT-77a mode=serial image=custom smp=1 negative=no-shell disk={GOOD_DISK} disk_blocks=96
# run.sh: thân TAP giả cho ca âm no-shell (không QEMU)
# build: algo=kt134-v6 inputs=0123456789abcdef dirty=0
# parity: total=3 ok=0 deferred=0 active=3
not ok 1 - help: khong thay shell trong log (qemu_rc=0)
not ok 2 - echo: khong thay shell trong log (qemu_rc=0)
not ok 3 - cd: khong thay shell trong log (qemu_rc=0)
# parity: not_ok=3 timeout=0 khong_co_shell=3 qemu_rc=0
# parity: KET_LUAN=khong_co_shell (exit 5)
"""

LOG_REL = "agent/JOURNAL/k6r02/run.log"
NEG_LOG_REL = "agent/JOURNAL/k6r02/run-neg.log"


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
    neg_log: str | None = GOOD_NEG_LOG,
    track: tuple[str, ...] = (BASELINE_REL, LOG_REL, NEG_LOG_REL),
) -> Path:
    root = scratch / name
    _git_init(root)
    if baseline is not None:
        _write(root, BASELINE_REL, baseline)
    if log is not None:
        _write(root, LOG_REL, log)
    if neg_log is not None:
        _write(root, NEG_LOG_REL, neg_log)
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

            # 18) log đo `transcript` nhưng baseline khai `serial` ⇒ lời khai sai đường đo
            _expect(
                scratch,
                counter,
                fails,
                "log-mode-mismatch",
                _fixture(scratch, "log-mode-mismatch", baseline=GOOD_BASELINE.replace('mode = "serial"', 'mode = "transcript"')),
                "E_LOG_MODE_MISMATCH",
            )

            # 19) log đo `ktest-proc` nhưng baseline khai `product` ⇒ đúng lỗi KT-700 (đo sai ảnh)
            _expect(
                scratch,
                counter,
                fails,
                "log-image-mismatch",
                _fixture(scratch, "log-image-mismatch", baseline=GOOD_BASELINE.replace('image = "product"', 'image = "ktest-proc"')),
                "E_LOG_IMAGE_MISMATCH",
            )

            # 20) log là ca âm `wrong-expect` nhưng baseline khai lượt dương ⇒ không được lẫn
            _expect(
                scratch,
                counter,
                fails,
                "log-negative-mismatch",
                _fixture(scratch, "log-negative-mismatch", baseline=GOOD_BASELINE.replace('negative = "none"', 'negative = "wrong-expect"')),
                "E_LOG_NEGATIVE_MISMATCH",
            )

            # 21) log không có dòng `# run.sh:` ⇒ không xác thực được mode/ảnh (fail-closed)
            no_header_log = "\n".join(line for line in GOOD_LOG.splitlines() if not line.startswith("# run.sh:")) + "\n"
            _expect(
                scratch,
                counter,
                fails,
                "log-header-missing",
                _fixture(scratch, "log-header-missing", log=no_header_log),
                "E_LOG_HEADER",
            )

            # 22) `mode` lạ trong baseline ⇒ không có "mode lạ rồi bỏ qua"
            _expect(
                scratch,
                counter,
                fails,
                "mode-unknown",
                _fixture(scratch, "mode-unknown", baseline=GOOD_BASELINE.replace('mode = "serial"', 'mode = "parallel"')),
                "E_MODE_UNKNOWN",
            )

            # 23) `negative` lạ trong baseline ⇒ không có "ca âm lạ rồi bỏ qua"
            _expect(
                scratch,
                counter,
                fails,
                "negative-unknown",
                _fixture(scratch, "negative-unknown", baseline=GOOD_BASELINE.replace('negative = "none"', 'negative = "maybe"')),
                "E_NEGATIVE_UNKNOWN",
            )

            # 24) TAP boot của kernel (`ok N - k3 boot`) nằm trong log aggregate KHÔNG được
            #     trùng số thứ tự với TAP của runner (KT-700: mỗi lệnh một boot) — ca DƯƠNG:
            #     bỏ đúng marker boot rồi thì thân TAP của runner vẫn liên tục 1..total.
            boot_tap_log = GOOD_LOG.replace(
                "ok 1 - help",
                "TAP version 13\n1..1\nok 1 - k3 boot\nok 1 - help",
            ).replace(
                "ok 2 - echo",
                "TAP version 13\n1..1\nok 1 - k3 boot\nok 2 - echo",
            )
            _expect(
                scratch,
                counter,
                fails,
                "kernel-boot-tap-ignored",
                _fixture(scratch, "kernel-boot-tap-ignored", log=boot_tap_log),
                None,
            )

            # 25) log thiếu `disk=` ⇒ không xác thực được "lượt đo này có đĩa" (KT-702: 12 lệnh FS
            #     chỉ đạt được khi QEMU có `-drive`; log không đĩa không được đọc như có đĩa).
            no_disk_log = GOOD_LOG.replace(f" disk={GOOD_DISK}", "").replace(" disk_blocks=96", "")
            _expect(
                scratch,
                counter,
                fails,
                "log-disk-missing",
                _fixture(scratch, "log-disk-missing", log=no_disk_log),
                "E_LOG_DISK_MISSING",
            )

            # 26) baseline khai sha đĩa khác log ⇒ lời khai "đo trên seed X" sai
            other_disk = "b" * 64
            _expect(
                scratch,
                counter,
                fails,
                "log-disk-mismatch",
                _fixture(
                    scratch,
                    "log-disk-mismatch",
                    baseline=GOOD_BASELINE.replace(f'disk = "{GOOD_DISK}"', f'disk = "{other_disk}"'),
                ),
                "E_LOG_DISK_MISMATCH",
            )

            # 27) baseline khai 96 block nhưng log đo đĩa hình học khác (df của spec ghim 6/66)
            _expect(
                scratch,
                counter,
                fails,
                "log-disk-blocks-mismatch",
                _fixture(
                    scratch,
                    "log-disk-blocks-mismatch",
                    baseline=GOOD_BASELINE.replace("disk_blocks = 96", "disk_blocks = 97"),
                ),
                "E_LOG_DISK_BLOCKS_MISMATCH",
            )

            # 28) có đĩa mà `seed=none` ⇒ không rõ seed tất định nào đã tạo ra sha ấy
            _expect(
                scratch,
                counter,
                fails,
                "seed-missing",
                _fixture(
                    scratch,
                    "seed-missing",
                    baseline=GOOD_BASELINE.replace(f'seed = "{GOOD_SEED}"', 'seed = "none"'),
                ),
                "E_SEED_MISSING",
            )

            # 29) **KT-706** — thiếu bảng con ca âm `no-shell` ⇒ fail-closed (không có bằng chứng
            #     "parity đỏ khi ảnh không shell" thì baseline dương không đủ).
            neg_case_missing = GOOD_BASELINE.split("\n[negative_case.no-shell]\n")[0] + "\n"
            _expect(
                scratch,
                counter,
                fails,
                "neg-case-missing",
                _fixture(scratch, "neg-case-missing", baseline=neg_case_missing),
                "E_NEG_CASE_MISSING",
            )

            # 30) log của ca âm không có thật
            _expect(
                scratch,
                counter,
                fails,
                "neg-log-missing",
                _fixture(scratch, "neg-log-missing", neg_log=None),
                "E_NEG_LOG_MISSING",
            )

            # 31) log ca âm có trên đĩa nhưng **không tracked**
            _expect(
                scratch,
                counter,
                fails,
                "neg-log-untracked",
                _fixture(scratch, "neg-log-untracked", track=(BASELINE_REL, LOG_REL)),
                "E_NEG_LOG_UNTRACKED",
            )

            # 32) log ca âm lại có `# shell: up` ⇒ ảnh **có** shell, tiền đề ca âm sai
            neg_shell_log = GOOD_NEG_LOG.replace(
                "# parity: total=3 ok=0 deferred=0 active=3",
                "# shell: up cmds=help\n# parity: total=3 ok=0 deferred=0 active=3",
            )
            _expect(
                scratch,
                counter,
                fails,
                "neg-shell-present",
                _fixture(scratch, "neg-shell-present", neg_log=neg_shell_log),
                "E_NEG_SHELL_PRESENT",
            )

            # 33) ca âm kết luận `ok` (exit 0) thay vì `khong_co_shell` (exit 5)
            neg_green_log = GOOD_NEG_LOG.replace(
                "# parity: KET_LUAN=khong_co_shell (exit 5)",
                "# parity: KET_LUAN=ok (exit 0)",
            )
            _expect(
                scratch,
                counter,
                fails,
                "neg-ket-luan",
                _fixture(scratch, "neg-ket-luan", neg_log=neg_green_log),
                "E_NEG_KET_LUAN_MISMATCH",
            )

            # 34) baseline ca âm khai `ok` khác 0 ⇒ ca âm không còn là "mọi mục đỏ"
            neg_ok_baseline = GOOD_BASELINE.replace("ok = 0", "ok = 1").replace("not_ok = 3", "not_ok = 2")
            _expect(
                scratch,
                counter,
                fails,
                "neg-ok-nonzero",
                _fixture(scratch, "neg-ok-nonzero", baseline=neg_ok_baseline),
                "E_NEG_OK",
            )

            # 35) một dòng `not ok` bị phân loại `timeout` thay vì "khong thay shell trong log"
            neg_class_log = GOOD_NEG_LOG.replace(
                "not ok 3 - cd: khong thay shell trong log (qemu_rc=0)",
                "not ok 3 - cd: timeout sau 2000 ms — expect khong xuat hien du 1 lan",
            )
            _expect(
                scratch,
                counter,
                fails,
                "neg-classification",
                _fixture(scratch, "neg-classification", neg_log=neg_class_log),
                "E_NEG_CLASSIFICATION",
            )

            # 36) **KT-717** — log thiếu dòng `# build:` ⇒ không xác thực được **ảnh** nào đã đo
            #     (cùng mode/ảnh/đĩa vẫn có thể là kernel cũ) ⇒ fail-closed.
            no_build_log = "\n".join(
                line for line in GOOD_LOG.splitlines() if not line.startswith("# build:")
            ) + "\n"
            _expect(
                scratch,
                counter,
                fails,
                "log-build-missing",
                _fixture(scratch, "log-build-missing", log=no_build_log),
                "E_LOG_BUILD_MISSING",
            )

            # 37) baseline khai `build_inputs` khác dòng `# build:` của log ⇒ lời khai
            #     "đo kernel cuối" sai (ảnh cũ cùng đường đo).
            _expect(
                scratch,
                counter,
                fails,
                "log-build-inputs-mismatch",
                _fixture(
                    scratch,
                    "log-build-inputs-mismatch",
                    baseline=GOOD_BASELINE.replace(
                        'build_inputs = "0123456789abcdef"', 'build_inputs = "fedcba9876543210"'
                    ),
                ),
                "E_LOG_BUILD_INPUTS_MISMATCH",
            )

            # 38) log dựng từ cây **bẩn** (`dirty=1`) nhưng baseline khai `build_dirty=0`
            _expect(
                scratch,
                counter,
                fails,
                "log-build-dirty",
                _fixture(scratch, "log-build-dirty", log=GOOD_LOG.replace("dirty=0", "dirty=1")),
                "E_LOG_BUILD_DIRTY_MISMATCH",
            )

            # 39) log ca âm không shell thiếu dòng `# build:` ⇒ không xác thực được ảnh ca âm
            neg_no_build = "\n".join(
                line for line in GOOD_NEG_LOG.splitlines() if not line.startswith("# build:")
            ) + "\n"
            _expect(
                scratch,
                counter,
                fails,
                "neg-log-build-missing",
                _fixture(scratch, "neg-log-build-missing", neg_log=neg_no_build),
                "E_NEG_LOG_BUILD_MISSING",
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
