#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
"""`KT-466` (`D2-320` Đợt B bước 1) — máy kiểm **không còn đường dẫn cứng bắt đầu bằng `v2/`**.

Vì sao có tệp này
-----------------
`KT-467` sẽ `git mv v2/{kernel,user,lib,sim,boot,bin,test,tools,agent} .` — sau đó **không** tệp
nào được còn trỏ `v2/...` (đường dẫn đó sẽ không tồn tại). `KT-466` gom chỗ **suy gốc** về
`bin/lib/os-root.sh` (`OS_ROOT`/`OS_SRC` + `v2_path()`), nhưng gốc đúng vẫn chưa đủ: một dòng
`bash v2/test/boot/x.sh` hay `"source = \\"v2/...\\""` vẫn gãy sau khi di chuyển. Tệp này là máy
kiểm đo **đúng phần đó**, và là **danh sách việc** cho `KT-467`/`KT-468`.

Đo cái gì (và **chỉ** cái đó)
-----------------------------
Hai lớp, in cùng một dòng tổng kết:

    check-no-v2-prefix: files=<N> hits=<H> paths=<P> ok=<0|1>

* **`hits`** — **vi phạm cổng** (`--` mã `E_NO_V2_PREFIX`): đường dẫn cứng bắt đầu bằng `v2/` ở
  **vị trí thực thi**:
  1. **Shell** (`v2/bin/**`, `v2/tools/**`, `v2/test/**`, kể cả tệp không đuôi có shebang bash):
     một **từ** là đường dẫn `v2/...` trong **lệnh** (không phải lệnh in ra màn hình), hoặc một
     chuỗi có dạng lệnh chạy tệp (`bash v2/…`, `python3 v2/…`, `--manifest-path v2/…`,
     `--root v2/…`).
  2. **Python** (cùng ba thư mục): **chuỗi lệnh** trong literal (cùng mẫu `bash v2/…` v.v.).
  3. **Rust/TOML** trong `v2/{kernel,user,lib,sim,boot}`: literal chuỗi bắt đầu `"v2/…` (đường
     dẫn **biên dịch vào** ảnh/cấu hình), bỏ comment `//` `/* */` và `#`.
* **`paths`** — **kiểm kê**, chặn cổng khi bật `--strict-paths`: hằng số đường dẫn Python thuần
  (`"v2/Cargo.toml"`, `"v2/kernel"`…) — lớp **cấu hình công cụ** (đọc `--root` rồi ghép), không
  phải chỗ suy gốc. `KT-467` đã dọn **698 → 0**; bước 93 của `vifast check` chạy `--strict-paths`,
  nên **một** hằng `"v2/…"` mới là ĐỎ (`E_NO_V2_PREFIX_PATH`) — chống silent-pass sau khi cây về gốc.

Bỏ qua (đúng luật `KT-466`)
--------------------------
* **Comment**: `#` (shell/python/TOML, ngoài dấu nháy), `//`, `/* … */` (Rust).
* **Docstring** Python (module/hàm/lớp) — tài liệu, không phải mã chạy.
* **`.md`** và mọi tệp không thuộc phạm vi ở trên.
* **Heredoc** shell (`cat <<EOF … EOF`) — chuỗi hiển thị/hướng dẫn.
* **Lệnh in ra màn hình** (`echo`, `printf`, `cat`, `log`, `warn`, `die`, …): chuỗi trong đó là
  **hướng dẫn cho người đọc**, `KT-468` cập nhật tài liệu — không phải đường dẫn được thực thi.
* **Khai báo legacy/fixture**: `no-v2-prefix-allow.txt` cạnh tệp này, mỗi dòng
  `<tệp>\t<trần>\t<lý do>`. `hits` **không** tính các mục đã khai báo; khai báo là **trần**
  (actual ≤ trần) nên **không thể** thêm đường dẫn mới vào tệp đã khai báo mà vẫn xanh; và
  actual < trần cũng ĐỎ (buộc cập nhật khi `KT-467` dọn bớt) — không có trần chết.

Dùng
----
    python3.12 tools/check-no-v2-prefix.py                  # quét cây thật (cổng)
    python3.12 tools/check-no-v2-prefix.py --strict-paths   # bước 93 của `vifast check`: `paths` phải = 0
    python3.12 tools/check-no-v2-prefix.py --list-paths     # kiểm kê `paths` (danh sách việc)
    python3.12 tools/check-no-v2-prefix.py --root D         # quét một cây khác
    python3.12 tools/check-no-v2-prefix.py --selftest       # 9 ca (âm + dương), không cần cây thật

Exit: 0 = xanh; 1 = có vi phạm; 2 = dùng sai.

`--strict-paths` (bắt buộc trong bước 93 của `vifast check`)
------------------------------------------------------------
Không có nó, sau `KT-467` một hằng Python `"v2/…"` mới sẽ chỉ hiện ở dòng `paths=` (không chặn)
⇒ cổng xanh trong khi công cụ đọc sai đường dẫn — đúng lỗi "silent pass" mà `KT-466` sinh ra để
chặn. Cờ này biến **mọi** mục `paths` thành `E_NO_V2_PREFIX_PATH` (exit 1).
"""

from __future__ import annotations

import argparse
import ast
import re
import sys
import tempfile
from pathlib import Path
from typing import Dict, Iterable, List, Optional, Sequence, Tuple

# `v2/tools/check-no-v2-prefix.py` → cây mã (`<OS_SRC>`); sau `KT-467` cũng đúng (tệp ở `tools/`).
_HERE = Path(__file__).resolve()
CODE_ROOT = _HERE.parent.parent

# Gương của `bin/lib/os-root.sh` (Python không `source` được shell): `OS_ROOT` = thư mục có
# `Cargo.toml` + `spec/`; chưa có (bố cục hiện tại) ⇒ `OS_ROOT` = cha của cây mã.
OS_ROOT = CODE_ROOT if (CODE_ROOT / "Cargo.toml").is_file() and (CODE_ROOT / "spec").is_dir() else CODE_ROOT.parent

SHELL_DIRS = ("bin", "tools", "test")  # thư mục quét shell/python
RUST_DIRS = ("kernel", "user", "lib", "sim", "boot")  # thư mục quét Rust/TOML
SCAN_EXTS = (".sh", ".py", ".rs", ".toml")

# Lệnh **in ra màn hình**: chuỗi trong segment này là hướng dẫn, không phải đường dẫn chạy.
DISPLAY_CMDS = frozenset(
    {
        "echo",
        "printf",
        "cat",
        "log",
        "warn",
        "err",
        "die",
        "println",
        "say",
        "note",
        "usage",
        "fail",
        "skip",
        "touch",
        # Hàm in TAP/nhãn test: chuỗi trong đó là **nhãn**, không phải đường dẫn chạy.
        "ok",
        "bad",
        "_ok",
        "_bad",
        "_mk_ok",
        "_mk_bad",
        "_t0_ok",
        "_t0_bad",
    }
)

# Một **từ** là đường dẫn tương đối bắt đầu `v2/` (không phải regex/glob/prose).
PATH_WORD = re.compile(r"^\.?/?v2/[A-Za-z0-9_.+-]+(?:/[A-Za-z0-9_.+-]+)*/?$")
# Chuỗi **lệnh** chạy một tệp `v2/...`.
EXEC_IN_STRING = re.compile(
    r"(?:^|[\s;|&(`}])(?:bash|sh|dash|python3?(?:\.12)?|cargo|source|exec|\.)\s+(?:\./)?v2/"
)
# Tuỳ chọn nhận đường dẫn `v2/...`.
OPT_IN_STRING = re.compile(r"--(?:manifest-path|root|file|logdir|out|csv|dir)\s+(?:\./)?v2/")
# Rust/TOML: literal bắt đầu bằng `v2/`.
RUST_LITERAL = re.compile(r'"v2/[^"]*"')
# Hằng số đường dẫn Python thuần (kiểm kê `paths`, KHÔNG chặn).
PY_PURE_PATH = re.compile(r"^\.?/?v2/[^\s]*$")

ALLOW_NAME = "no-v2-prefix-allow.txt"


class Hit:
    """Một vi phạm: vị trí + token + lớp (`hit` hay `path`)."""

    __slots__ = ("rel", "line", "token", "kind")

    def __init__(self, rel: str, line: int, token: str, kind: str = "hit") -> None:
        self.rel = rel
        self.line = line
        self.token = token
        self.kind = kind

    def __repr__(self) -> str:  # pragma: no cover - chỉ để gỡ lỗi
        return f"Hit({self.rel}:{self.line}, {self.token!r}, {self.kind})"


# ---------------------------------------------------------------- quét shell
def _split_comment(line: str) -> str:
    """Bỏ comment `#` **ngoài** dấu nháy (shell). Không xử lý `\\#` (không cần cho cây này)."""
    out: List[str] = []
    quote: Optional[str] = None
    for ch in line:
        if quote:
            out.append(ch)
            if ch == quote:
                quote = None
            continue
        if ch in "\"'":
            quote = ch
            out.append(ch)
            continue
        if ch == "#":
            break
        out.append(ch)
    return "".join(out)


def _segments(code: str) -> List[str]:
    """Tách **lệnh** theo `; && || | ( )` ngoài dấu nháy."""
    out: List[str] = []
    cur: List[str] = []
    quote: Optional[str] = None
    i = 0
    while i < len(code):
        ch = code[i]
        if quote:
            cur.append(ch)
            if ch == quote:
                quote = None
            i += 1
            continue
        if ch in "\"'":
            quote = ch
            cur.append(ch)
            i += 1
            continue
        if code.startswith("&&", i) or code.startswith("||", i):
            out.append("".join(cur))
            cur = []
            i += 2
            continue
        # `;` `|` `&&` `||` tách lệnh; **không** tách ở `(` `)` — `ok("…")`/`$(…)` không phải
        # ranh giới lệnh, tách ở đó làm chuỗi nhãn bị coi là lệnh (ca âm giả, KT-466).
        if ch in ";|":
            out.append("".join(cur))
            cur = []
            i += 1
            continue
        cur.append(ch)
        i += 1
    out.append("".join(cur))
    return out


def _words(seg: str) -> List[str]:
    """Tách **từ** ngoài dấu nháy; chuỗi trong nháy giữ nguyên thành **một** từ."""
    out: List[str] = []
    cur: List[str] = []
    quote: Optional[str] = None
    for ch in seg:
        if quote:
            cur.append(ch)
            if ch == quote:
                quote = None
            continue
        if ch in "\"'":
            quote = ch
            cur.append(ch)
            continue
        if ch.isspace():
            if cur:
                out.append("".join(cur))
                cur = []
            continue
        cur.append(ch)
    if cur:
        out.append("".join(cur))
    return out


def _unquote(word: str) -> str:
    w = word
    for q in ('"', "'"):
        if len(w) >= 2 and w.startswith(q):
            w = w.strip(q)
            w = w.rstrip(";,)")
            if w.startswith("$(") and w.endswith(")"):
                w = w[2:-1]
    return w.strip()


def _scan_shell(text: str, rel: str) -> Tuple[List[Hit], List[Hit]]:
    hits: List[Hit] = []
    paths: List[Hit] = []
    heredoc: Optional[str] = None
    for lineno, line in enumerate(text.splitlines(), 1):
        if heredoc is not None:
            if line.strip() == heredoc or line.strip().lstrip("\t") == heredoc:
                heredoc = None
            continue
        m = re.search(r"<<-?\s*['\"]?([A-Za-z_][A-Za-z0-9_]*)['\"]?", line)
        code = _split_comment(line)
        if m:
            heredoc = m.group(1)
        for seg in _segments(code):
            ws = _words(seg)
            if not ws:
                continue
            head = re.split(r"[=(\s\"'`]", ws[0])[0]
            if head in DISPLAY_CMDS:
                continue
            for idx, word in enumerate(ws):
                # Từ **đầu** là lệnh: bỏ tiền tố gán `TÊN=` rồi xét phần giá trị (`cmd="bash …"`).
                cand = word.split("=", 1)[1] if idx == 0 and "=" in word and not word.startswith(("./", "/", "\"")) else word
                bare = _unquote(cand)
                if PATH_WORD.match(bare):
                    hits.append(Hit(rel, lineno, bare))
                    break
                if EXEC_IN_STRING.search(bare) or OPT_IN_STRING.search(bare):
                    hits.append(Hit(rel, lineno, bare[:80]))
                    break
    return hits, paths


# ---------------------------------------------------------------- quét python
def _docstrings(tree: ast.AST) -> set:
    ids = set()
    for node in ast.walk(tree):
        if isinstance(node, (ast.Module, ast.FunctionDef, ast.AsyncFunctionDef, ast.ClassDef)):
            body = getattr(node, "body", [])
            if body and isinstance(body[0], ast.Expr) and isinstance(body[0].value, ast.Constant) and isinstance(body[0].value.value, str):
                ids.add(id(body[0].value))
    return ids


def _scan_python(text: str, rel: str) -> Tuple[List[Hit], List[Hit]]:
    hits: List[Hit] = []
    paths: List[Hit] = []
    try:
        tree = ast.parse(text)
    except SyntaxError:
        return hits, paths
    docs = _docstrings(tree)
    for node in ast.walk(tree):
        if not (isinstance(node, ast.Constant) and isinstance(node.value, str)):
            continue
        if id(node) in docs:
            continue
        value = node.value
        if EXEC_IN_STRING.search(value) or OPT_IN_STRING.search(value):
            hits.append(Hit(rel, getattr(node, "lineno", 0), value[:80]))
        elif PY_PURE_PATH.match(value):
            paths.append(Hit(rel, getattr(node, "lineno", 0), value, kind="path"))
    return hits, paths


# ---------------------------------------------------------------- quét rust/toml
def _strip_rust_comments(text: str) -> str:
    """Bỏ `//` và `/* … */` ngoài chuỗi (Rust); đủ dùng cho literal đường dẫn."""
    out: List[str] = []
    i = 0
    n = len(text)
    in_str = False
    while i < n:
        ch = text[i]
        if in_str:
            out.append(ch)
            if ch == "\\" and i + 1 < n:
                out.append(text[i + 1])
                i += 2
                continue
            if ch == '"':
                in_str = False
            i += 1
            continue
        if ch == '"':
            in_str = True
            out.append(ch)
            i += 1
            continue
        if text.startswith("//", i):
            j = text.find("\n", i)
            i = n if j < 0 else j
            continue
        if text.startswith("/*", i):
            j = text.find("*/", i)
            i = n if j < 0 else j + 2
            continue
        out.append(ch)
        i += 1
    return "".join(out)


def _scan_rust_toml(text: str, rel: str) -> Tuple[List[Hit], List[Hit]]:
    hits: List[Hit] = []
    cleaned = _strip_rust_comments(text)
    for lineno, line in enumerate(cleaned.splitlines(), 1):
        for m in RUST_LITERAL.finditer(line):
            hits.append(Hit(rel, lineno, m.group(0)))
    return hits, []


# ---------------------------------------------------------------- khai báo legacy
def load_allow(allow_file: Path) -> Dict[str, Tuple[int, str]]:
    """Đọc `no-v2-prefix-allow.txt`: `<tệp>\\t<trần>\\t<lý do>`; dòng `#` và dòng trống bỏ qua."""
    out: Dict[str, Tuple[int, str]] = {}
    if not allow_file.is_file():
        return out
    for raw in allow_file.read_text(encoding="utf-8").splitlines():
        line = raw.strip()
        if not line or line.startswith("#"):
            continue
        parts = raw.split("\t")
        if len(parts) < 3:
            raise ValueError(f"{allow_file.name}: dòng khai báo thiếu cột (cần 3 cột TAB): {raw!r}")
        rel, cap, reason = parts[0].strip(), parts[1].strip(), parts[2].strip()
        if not cap.isdigit():
            raise ValueError(f"{allow_file.name}: trần không phải số nguyên: {cap!r}")
        if not reason:
            raise ValueError(f"{allow_file.name}: thiếu lý do cho {rel}")
        out[rel] = (int(cap), reason)
    return out


# ---------------------------------------------------------------- quét cả cây
def iter_scan_files(code_root: Path) -> Iterable[Path]:
    for sub in SHELL_DIRS:
        base = code_root / sub
        if not base.is_dir():
            continue
        for path in sorted(base.rglob("*")):
            if not path.is_file():
                continue
            if any(part in ("target", "node_modules", ".git") for part in path.parts):
                continue
            if path.suffix in SCAN_EXTS:
                yield path
            elif not path.suffix and _is_shell(path):
                yield path
    for sub in RUST_DIRS:
        base = code_root / sub
        if not base.is_dir():
            continue
        for path in sorted(base.rglob("*")):
            if path.is_file() and path.suffix in (".rs", ".toml") and "target" not in path.parts:
                yield path


def _is_shell(path: Path) -> bool:
    """Tệp không đuôi (vd `v2/bin/v2`) có shebang bash/sh ⇒ quét như shell."""
    try:
        with path.open("rb") as fh:
            first = fh.readline(120)
    except OSError:
        return False
    return first.startswith(b"#!") and (b"bash" in first or b"/sh" in first)


def scan_tree(code_root: Path, allow: Dict[str, Tuple[int, str]]) -> Tuple[int, List[Hit], List[Hit], List[str]]:
    """Trả `(số tệp đã quét, hits chưa khai báo, paths, lỗi khai báo)`."""
    files = 0
    hits: List[Hit] = []
    paths: List[Hit] = []
    declared: Dict[str, int] = {}
    for path in iter_scan_files(code_root):
        try:
            rel = path.relative_to(code_root).as_posix()
        except ValueError:  # pragma: no cover - phòng khi code_root lạ
            rel = str(path)
        # `rel` là đường dẫn **so với cây mã** — ledger ghi đúng dạng này (không phụ thuộc v2/).
        try:
            text = path.read_text(encoding="utf-8", errors="replace")
        except OSError:
            continue
        files += 1
        if path.suffix in (".sh",) or (not path.suffix and _is_shell(path)):
            h, p = _scan_shell(text, rel)
        elif path.suffix == ".py":
            h, p = _scan_python(text, rel)
        else:
            h, p = _scan_rust_toml(text, rel)
        hits.extend(h)
        paths.extend(p)

    problems: List[str] = []
    undeclared: List[Hit] = []
    by_file: Dict[str, int] = {}
    for hit in hits:
        by_file[hit.rel] = by_file.get(hit.rel, 0) + 1
    for hit in hits:
        if hit.rel in allow:
            continue
        undeclared.append(hit)
    for rel, (cap, _reason) in allow.items():
        actual = by_file.get(rel, 0)
        if actual != cap:
            problems.append(
                f"allowlist lệch trần: {rel} khai {cap}, thực tế {actual} — "
                "cập nhật `no-v2-prefix-allow.txt` (giảm khi dọn, tăng khi có lý do ghi trong cột 3)"
            )
    return files, undeclared, paths, problems


def summary(files: int, hits: int, ok: bool) -> str:
    """Dòng tổng kết **đúng khuôn** của `KT-466`: `files=N hits=H ok=0|1`."""
    return f"check-no-v2-prefix: files={files} hits={hits} ok={int(ok)}"


def strict_path_errors(paths: Sequence[Hit]) -> List[str]:
    """Lỗi của `--strict-paths`: mỗi hằng đường dẫn `v2/…` còn lại là một vi phạm cổng.

    Tách thành hàm để `--selftest` kiểm được **chính** luật chặn (không chỉ kiểm bộ quét).
    """
    return [f"E_NO_V2_PREFIX_PATH {h.rel}:{h.line}: {h.token}" for h in paths]

def inventory_note(paths: int) -> str:
    """Ghi chú `paths` ra **stderr** (kiểm kê cho KT-467) — không làm bẩn dòng tổng kết."""
    return f"# check-no-v2-prefix: kiểm kê paths={paths} (KT-467; --list-paths để xem từng mục)"


# ---------------------------------------------------------------- --selftest
def _selftest() -> int:
    """8 ca: 3 ca âm (hit thật ⇒ ĐỎ), 5 ca bỏ qua/khai báo. Không cần cây thật."""
    # Tiền tố dựng chuỗi fixture. Viết **tách** để tệp này không tự chứa đường dẫn `v2/` (nếu
    # không nó tự báo chính mình — đúng luật: máy kiểm cũng phải qua máy kiểm).
    V = "v" + "2" + "/"

    ca = 0
    fails = 0

    def ok(name: str) -> None:
        nonlocal ca
        ca += 1
        print(f"ok {ca} - {name}")

    def bad(name: str) -> None:
        nonlocal ca, fails
        ca += 1
        fails += 1
        print(f"not ok {ca} - {name}")

    tmp = Path(tempfile.mkdtemp(prefix="kt466-"))
    try:
        # (1) HIT THẬT: một script gọi tệp bằng tiền tố `v2/` ⇒ ĐỎ, đúng tệp:dòng.
        d1 = tmp / "case1" / "tools"
        d1.mkdir(parents=True)
        (d1 / "red.sh").write_text("#!/usr/bin/env bash\nbash " + V + "test/boot/x.sh\n", encoding="utf-8")
        files, hits, paths, _ = scan_tree(tmp / "case1", {})
        if files == 1 and len(hits) == 1 and hits[0].line == 2 and "test/boot/x.sh" in hits[0].token:
            ok(f"ca 1: lời gọi `bash {V}test/boot/x.sh` ⇒ ĐỎ đúng tệp:dòng")
        else:
            bad(f"ca 1: hit thật phải ĐỎ đúng dòng (files={files}, hits={[repr(h) for h in hits]})")

        # (2) BỎ QUA: comment, `.md`, docstring Python ⇒ KHÔNG hit.
        d2 = tmp / "case2" / "tools"
        d2.mkdir(parents=True)
        (d2 / "green.sh").write_text(
            "#!/usr/bin/env bash\n# xem " + V + "test/boot/x.sh để biết\nbash ok.sh  # " + V + "test/boot/y.sh\n",
            encoding="utf-8",
        )
        (d2 / "doc.md").write_text("chạy `bash " + V + "test/boot/x.sh`\n", encoding="utf-8")
        (d2 / "green.py").write_text(
            '"""Tài liệu: bash ' + V + "test/boot/x.sh\n\n" + 'bash ' + V + "test/boot/y.sh\n" + '"""\n'
            "X = 1\n",
            encoding="utf-8",
        )
        files, hits, _paths, _ = scan_tree(tmp / "case2", {})
        if files == 2 and hits == []:
            ok("ca 2: comment + `.md` + docstring ⇒ bỏ qua (0 hit)")
        else:
            bad(f"ca 2: comment/md/docstring phải bỏ qua (files={files}, hits={[repr(h) for h in hits]})")

        # (3) KHAI BÁO LEGACY: cùng ca 1 nhưng có ledger trần=1 ⇒ XANH.
        ledger = tmp / "case3" / "allow.txt"
        (tmp / "case3" / "tools").mkdir(parents=True)
        (tmp / "case3" / "tools" / "red.sh").write_text("#!/usr/bin/env bash\nbash " + V + "test/boot/x.sh\n", encoding="utf-8")
        ledger.write_text("tools/red.sh\t1\tca kiểm legacy (KT-467 sẽ dọn)\n", encoding="utf-8")
        allow = load_allow(ledger)
        files, hits, _paths, problems = scan_tree(tmp / "case3", allow)
        if files == 1 and hits == [] and problems == []:
            ok("ca 3: legacy khai báo ⇒ bỏ qua (0 hit, 0 lệch trần)")
        else:
            bad(f"ca 3: khai báo legacy phải bỏ qua (hits={[repr(h) for h in hits]}, problems={problems})")

        # (4) TRẦN RATCHET: khai 1 nhưng thực tế 2 ⇒ ĐỎ (không thêm được đường dẫn mới).
        (tmp / "case4" / "tools").mkdir(parents=True)
        (tmp / "case4" / "tools" / "red.sh").write_text(
            "#!/usr/bin/env bash\nbash " + V + "test/boot/x.sh\nbash " + V + "test/boot/y.sh\n", encoding="utf-8"
        )
        ledger4 = tmp / "case4" / "allow.txt"
        ledger4.write_text("tools/red.sh\t1\tlegacy\n", encoding="utf-8")
        _f, hits4, _p, problems4 = scan_tree(tmp / "case4", load_allow(ledger4))
        if problems4 and any("lệch trần" in p for p in problems4):
            ok("ca 4: vượt trần khai báo ⇒ ĐỎ (ratchet giữ đường dẫn mới)")
        else:
            bad(f"ca 4: vượt trần phải ĐỎ (problems={problems4})")

        # (5) PYTHON: chuỗi **lệnh** ⇒ hit; hằng số đường dẫn ⇒ `paths` (không chặn).
        (tmp / "case5" / "tools").mkdir(parents=True)
        (tmp / "case5" / "tools" / "py.py").write_text(
            "CMD = 'bash " + V + "test/oracle/x.sh'\n"
            'MANIFEST = "' + V + 'Cargo.toml"\n',
            encoding="utf-8",
        )
        _f, hits5, paths5, _ = scan_tree(tmp / "case5", {})
        if len(hits5) == 1 and len(paths5) == 1 and paths5[0].token.endswith("Cargo.toml"):
            ok("ca 5: Python — chuỗi lệnh ⇒ hit, hằng số đường dẫn ⇒ paths")
        else:
            bad(f"ca 5: Python phân lớp sai (hits={[repr(h) for h in hits5]}, paths={[repr(p) for p in paths5]})")

        # (6) RUST: literal `"v2/…"` ⇒ hit; comment `//` ⇒ bỏ qua.
        (tmp / "case6" / "kernel" / "c").mkdir(parents=True)
        (tmp / "case6" / "kernel" / "c" / "id.rs").write_text(
            "// xem " + V + "kernel\nconst P: &str = \"" + V + "kernel/x.rs\";\n", encoding="utf-8"
        )
        _f, hits6, _p, _ = scan_tree(tmp / "case6", {})
        if len(hits6) == 1 and hits6[0].line == 2:
            ok("ca 6: Rust literal ⇒ hit, comment `//` ⇒ bỏ qua")
        else:
            bad(f"ca 6: Rust literal/comment sai (hits={[repr(h) for h in hits6]})")

        # (7) LỆNH IN RA MÀN HÌNH: `printf '… bash v2/…'` ⇒ bỏ qua (hướng dẫn KT-468).
        (tmp / "case7" / "tools").mkdir(parents=True)
        (tmp / "case7" / "tools" / "help.sh").write_text(
            "#!/usr/bin/env bash\nprintf 'chạy: bash " + V + "tools/x.sh\\n'\necho \"xem " + V + "docs/a.md\"\n",
            encoding="utf-8",
        )
        _f, hits7, _p, _ = scan_tree(tmp / "case7", {})
        if hits7 == []:
            ok("ca 7: chuỗi trong `printf`/`echo` ⇒ bỏ qua (hướng dẫn, không thực thi)")
        else:
            bad(f"ca 7: lệnh in ra màn hình phải bỏ qua (hits={[repr(h) for h in hits7]})")

        # (8) CA ÂM NGƯỢC: đường dẫn KHÔNG có tiền tố `v2/` (đã đúng sau KT-467) ⇒ XANH.
        (tmp / "case8" / "tools").mkdir(parents=True)
        (tmp / "case8" / "tools" / "green.sh").write_text(
            "#!/usr/bin/env bash\nbash test/boot/x.sh\ncargo test --manifest-path Cargo.toml\n", encoding="utf-8"
        )
        _f, hits8, _p, _ = scan_tree(tmp / "case8", {})
        if hits8 == []:
            ok("ca 8: bố cục sau KT-467 (`test/…`, `Cargo.toml`) ⇒ 0 hit")
        else:
            bad(f"ca 8: đường dẫn đã đúng phải 0 hit (hits={[repr(h) for h in hits8]})")
        # (9) STRICT PATHS: một hằng Python `"v2/…"` còn sót ⇒ `paths` khác rỗng và
        #     `strict_path_errors` phải sinh ĐÚNG mã lỗi; cây đã sạch ⇒ 0 mục, 0 lỗi.
        (tmp / "case9" / "tools").mkdir(parents=True)
        (tmp / "case9" / "tools" / "p.py").write_text(
            'MANIFEST = "' + V + 'Cargo.toml"\n', encoding="utf-8"
        )
        _f9, _h9, paths9, _ = scan_tree(tmp / "case9", {})
        errs9 = strict_path_errors(paths9)
        (tmp / "case9b" / "tools").mkdir(parents=True)
        (tmp / "case9b" / "tools" / "p.py").write_text(
            'MANIFEST = "Cargo.toml"\n', encoding="utf-8"
        )
        _f9b, _h9b, paths9b, _ = scan_tree(tmp / "case9b", {})
        if (
            len(paths9) == 1
            and len(errs9) == 1
            and errs9[0].startswith("E_NO_V2_PREFIX_PATH ")
            and "Cargo.toml" in errs9[0]
            and paths9b == []
            and strict_path_errors(paths9b) == []
        ):
            ok("ca 9: `--strict-paths` bắt hằng `" + V + "…` còn sót, cây đã dọn ⇒ 0 mục")
        else:
            bad(f"ca 9: strict-paths sai (paths9={[repr(p) for p in paths9]}, errs9={errs9})")

    finally:
        import shutil

        shutil.rmtree(tmp, ignore_errors=True)

    if fails:
        print(f"# check-no-v2-prefix --selftest: {fails}/{ca} ca ĐỎ", file=sys.stderr)
        return 1
    print(f"# check-no-v2-prefix --selftest: {ca}/{ca} ca xanh — PASS")
    return 0


# ---------------------------------------------------------------- main
def main(argv: Optional[Sequence[str]] = None) -> int:
    ap = argparse.ArgumentParser(description="KT-466 — không còn đường dẫn cứng bắt đầu bằng v2/")
    ap.add_argument("--root", default=str(CODE_ROOT), help="cây mã cần quét (mặc định: cây chứa tệp này)")
    ap.add_argument("--selftest", action="store_true", help="8 ca tự kiểm (không cần cây thật)")
    ap.add_argument("--list-paths", action="store_true", help="in kiểm kê `paths` (danh sách việc KT-467)")
    ap.add_argument(
        "--strict-paths",
        action="store_true",
        help="ĐỎ nếu còn hằng đường dẫn Python `v2/…` (bước 93 của vifast check — chống silent-pass)",
    )
    ap.add_argument("--verbose", action="store_true")
    args = ap.parse_args(argv)
    if args.selftest:
        return _selftest()

    code_root = Path(args.root).resolve()
    if not code_root.is_dir():
        print(f"check-no-v2-prefix: --root không phải thư mục: {code_root}", file=sys.stderr)
        return 2
    allow_file = _HERE.with_name(ALLOW_NAME)
    try:
        allow = load_allow(allow_file)
    except ValueError as exc:
        print(f"check-no-v2-prefix: {exc}", file=sys.stderr)
        return 2

    files, hits, paths, problems = scan_tree(code_root, allow)
    path_errors = strict_path_errors(paths) if args.strict_paths else []
    ok = not hits and not problems and not path_errors
    if args.list_paths:
        for p in paths:
            print(f"{p.rel}:{p.line}: {p.token}")
        print(summary(files, len(hits), ok))
        return 0 if ok else 1
    for hit in hits:
        print(f"E_NO_V2_PREFIX {hit.rel}:{hit.line}: {hit.token}")
    for problem in problems:
        print(f"E_NO_V2_PREFIX_ALLOW {problem}")
    for err in path_errors:
        print(err)
    if hits or problems or path_errors:
        print(
            "gợi ý: dùng `v2_path <rel>` (bin/lib/os-root.sh) thay tiền tố `v2/`; "
            "legacy có lý do thì khai trong no-v2-prefix-allow.txt",
            file=sys.stderr,
        )
    if args.strict_paths and path_errors:
        print(
            "gợi ý: bỏ tiền tố `v2/` trong hằng đường dẫn (mã OS nay ở gốc repo) — "
            "xem `--list-paths` để lấy danh sách",
            file=sys.stderr,
        )
    print(inventory_note(len(paths)), file=sys.stderr)
    print(summary(files, len(hits), ok))
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
