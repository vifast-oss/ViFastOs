#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
"""`KT-881` (`ADR-877-04`, `D2-393`) — cổng kiến trúc: **không** demo/fixture/host relay/console-parse
trên **đường sản phẩm** (ảnh `product-desktop` + launcher), dev bridge chỉ ở test/dev.

Vì sao có tệp này
-----------------
`KT-877` (ADR) §4 đã chốt danh sách đường giàn giáo phải cấm khỏi đường sản phẩm:

* **A1/A2** — `DemoWorkspace`/`CommandSink`/`SHELL_MAX_LINE_BYTES`/`new_live`, `LiveGuestWorkspace`
  (app mẫu + workspace host đọc console) không được nằm trong bao đóng nguồn của `termsrv_desktop.elf`;
* **A3** — fixture `README.txt`/`notes.txt`/`hello.txt`/`(hosted-demo)` không được là fallback sản phẩm;
* **B1/B2** — `ConsoleFilter`/`PS_FRAME_PREFIX` (parse chữ console `# shell:`) và host workspace
  (`WorkspaceMode`/`install_system_window`) chỉ là dev;
* **C1/C2/C3** — `desktop_relay_cli`/`RelayState`/`SYNTHETIC_ACTION_BASE`, `hub`/`serve`/`bridge`/`render`,
  `parse_actor` host (loopback `role=local`) không được là đường sản phẩm;
* **C4** — Web sản phẩm không có option `local`; endpoint guest-direct lấy từ `VIFAST_ENDPOINT`.

Cổng này **không** thay `check-product-image.py` (G6, D2-348) và **không** thêm bước T2 (`D2-393`).
Nó quét **nguồn** hai lớp:

1. **Bao đóng nguồn guest** của `product-desktop` — suy từ chính `build_desktop.rs` +
   `build_fsbridge.rs` (`Rlib::new`, `Program::new`, `KT742_WATCH`) rồi **mở `mod …;` đệ quy**
   (bỏ `#[cfg(test)]`, bỏ khối test; xử lý `#[path = "…"]`), không chép tay danh sách tệp. Thiếu
   tệp / không đọc được ⇒ **ĐỎ fail-closed** (`E_CLOSURE_MISSING`), không bỏ qua im lặng.
   Quét **mã**, không quét comment; khối `#[cfg(test)]`/`#[cfg(all(test, …))]` được miễn (test/dev
   hợp lệ), nên fixture trong test không bị bắt oan.
2. **Launcher/đóng gói sản phẩm** — `tools/uigw-desktop.sh` (chỉ được gọi `vifast-uigw static`, không
   `hub`/`serve`/`--desktop-relay`/`--serial`/`--demo-workspace`/`uigw-os.sh`/`uigw-live.sh`),
   `test/boot/lib/product-scenario.sh`, `bin/vifast` (`ui desktop` ⇒ `uigw-desktop.sh`),
   `bin/lib/help.sh` (`ui os` phải ghi dev/legacy), `tools/vifast-uigw/src/static_host_cli.rs`
   (host tĩnh không kéo demo/relay/console-parse), `main.rs` (`static` ⇒ `static_host_cli::run`),
   `web/index.html`+`web/app.js` (không role local, có `VIFAST_ENDPOINT`).
3. **Ảnh (tuỳ chọn `--image <ELF>`)** — quét marker rõ ràng (`DemoWorkspace`, `LiveGuestWorkspace`,
   `(hosted-demo)`, `hello.txt`/`notes.txt`, `ConsoleFilter`, `PS_FRAME_PREFIX`, `desktop_relay`,
   `RelayState`, `SYNTHETIC_ACTION_BASE`). Không quét từ chung như "demo"; không thay G6.

Allowlist (`tools/product-path-allow.txt`)
------------------------------------------
Mỗi dòng 4 cột TAB: `<tệp>\t<token>\t<trần>\t<lý do>`. **Chỉ** token helper bằng chứng/test
(`demo_tree`, `demo_tree_vi`, `demo_desktop_tree`) được phép khai; **không bao giờ** `DemoWorkspace`,
`LiveGuestWorkspace`, `ConsoleFilter`, `parse_actor`, fixture seed hay bất kỳ đường sản phẩm nào
(`E_ALLOW_BAD`). `trần` là **số lần khớp tối đa** (ratchet): lệch — kể cả giảm — là ĐỎ
(`E_ALLOW_STALE`), buộc cập nhật allowlist cùng mã. Allowlist được **in ra** mỗi lần chạy.

Dùng
----
    python3.12 tools/check-product-path.py --root .
    python3.12 tools/check-product-path.py --root . --image <ảnh-kernel>
    python3.12 tools/check-product-path.py --selftest     # SELFTEST_CASES_EXPECTED ca, 0 QEMU
    python3.12 tools/check-product-path.py --list-closure # chỉ in bao đóng (chẩn đoán)

Exit: 0 = XANH; 1 = có vi phạm (mã lỗi có tên); 2 = dùng sai.
"""

from __future__ import annotations

import argparse
import re
import sys
import tempfile
from pathlib import Path
from typing import Dict, Iterable, List, Optional, Sequence, Set, Tuple

_HERE = Path(__file__).resolve()
DEFAULT_ROOT = _HERE.parent.parent

# Số ca tự kiểm — chốt để thêm/bớt ca phải sửa số này (khuôn check-product-image.py).
SELFTEST_CASES_EXPECTED = 22

# --------------------------------------------------------------------------- bảng định danh cấm

# (mã lỗi, mã bảng ADR, các định danh). So khớp **token** trong mã đã bỏ comment + bỏ string +
# bỏ khối test. Không bắt chuỗi con của định danh khác.
GUEST_IDENT_RULES: Sequence[Tuple[str, str, Sequence[str]]] = (
    (
        "E_DEMO_IN_PRODUCT",
        "A1",
        ("DemoWorkspace", "new_live", "CommandSink", "SHELL_MAX_LINE_BYTES"),
    ),
    ("E_DEMO_IN_PRODUCT", "A2", ("LiveGuestWorkspace",)),
    # helper demo trong crate dùng chung (gpusrv): chỉ được ở test/bằng chứng, không ở đường sản phẩm.
    ("E_DEMO_IN_PRODUCT", "A3-helper", ("demo_tree", "demo_tree_vi", "demo_desktop_tree")),
    ("E_CONSOLE_PARSE_IN_PRODUCT", "B1", ("ConsoleFilter", "PS_FRAME_PREFIX")),
    ("E_CONSOLE_PARSE_IN_PRODUCT", "B2", ("WorkspaceMode", "install_system_window")),
    (
        "E_HOST_RELAY_IN_PRODUCT",
        "C1",
        ("desktop_relay_cli", "RelayState", "SYNTHETIC_ACTION_BASE"),
    ),
    ("E_HOST_RELAY_IN_PRODUCT", "C3", ("parse_actor",)),
)

# Chuỗi bị cấm trong **mã** bao đóng guest (sau khi bỏ comment/test). `hello.txt`/`notes.txt`/
# `README.txt` chỉ bị bắt trong mã sản phẩm; test dùng fixture qua `#[cfg(test)]` không bị bắt oan.
GUEST_STRING_RULES: Sequence[Tuple[str, str, Sequence[str]]] = (
    ("E_FIXTURE_IN_PRODUCT", "A3", ("(hosted-demo)", "README.txt", "notes.txt", "hello.txt")),
    (
        "E_CONSOLE_PARSE_IN_PRODUCT",
        "B1",
        ("# shell: ps n=", "# shell: ls n=", "# shell: cat ok"),
    ),
)

# Token được phép khai trong allowlist. Chỉ helper bằng chứng/test — **không** đường sản phẩm.
ALLOWLISTABLE_TOKENS = frozenset({"demo_tree", "demo_tree_vi", "demo_desktop_tree"})

# Token cấm trong launcher/static-host/web sản phẩm (đã bỏ comment shell/JS/Rust).
LAUNCHER_FORBIDDEN_TOKENS: Sequence[Tuple[str, str]] = (
    ("E_LAUNCHER_DEV_PATH", "--desktop-relay"),
    ("E_LAUNCHER_DEV_PATH", "--serial"),
    ("E_LAUNCHER_DEV_PATH", "--demo-workspace"),
    ("E_LAUNCHER_DEV_PATH", "DemoWorkspace"),
    ("E_LAUNCHER_DEV_PATH", "LiveGuestWorkspace"),
    ("E_LAUNCHER_DEV_PATH", "uigw-os.sh"),
    ("E_LAUNCHER_DEV_PATH", "uigw-live.sh"),
    ("E_LAUNCHER_DEV_PATH", "uigw-demo.sh"),
    ("E_LAUNCHER_DEV_PATH", "ConsoleFilter"),
    ("E_LAUNCHER_DEV_PATH", "PS_FRAME_PREFIX"),
    ("E_LAUNCHER_DEV_PATH", "install_system_window"),
    ("E_LAUNCHER_DEV_PATH", "WorkspaceMode"),
    ("E_LAUNCHER_DEV_PATH", "parse_actor"),
    ("E_LAUNCHER_DEV_PATH", "RelayState"),
    ("E_LAUNCHER_DEV_PATH", "desktop_relay"),
    ("E_LAUNCHER_DEV_PATH", "SYNTHETIC_ACTION_BASE"),
    ("E_LAUNCHER_DEV_PATH", "CommandSink"),
    ("E_LAUNCHER_DEV_PATH", "SHELL_MAX_LINE_BYTES"),
    ("E_LAUNCHER_DEV_PATH", "(hosted-demo)"),
)

# Host tĩnh (`static_host_cli.rs`) không được kéo đường dev/demo/relay/console-parse.
STATIC_HOST_FORBIDDEN: Sequence[str] = (
    "DemoWorkspace",
    "LiveGuestWorkspace",
    "ConsoleFilter",
    "PS_FRAME_PREFIX",
    "WorkspaceMode",
    "install_system_window",
    "RelayState",
    "SYNTHETIC_ACTION_BASE",
    "desktop_relay_cli",
    "hub_cli",
    "CommandSink",
    "SHELL_MAX_LINE_BYTES",
    "(hosted-demo)",
)

# Marker quét **ảnh** (chuỗi ASCII rõ ràng; không quét từ chung "demo").
IMAGE_MARKERS: Sequence[Tuple[str, str, bytes]] = (
    ("E_IMAGE_BANNED", "A1", b"DemoWorkspace"),
    ("E_IMAGE_BANNED", "A1", b"CommandSink"),
    ("E_IMAGE_BANNED", "A2", b"LiveGuestWorkspace"),
    ("E_IMAGE_BANNED", "A3", b"(hosted-demo)"),
    ("E_IMAGE_BANNED", "A3", b"hello.txt"),
    ("E_IMAGE_BANNED", "A3", b"notes.txt"),
    ("E_IMAGE_BANNED", "A3", b"README.txt"),
    ("E_IMAGE_BANNED", "B1", b"ConsoleFilter"),
    ("E_IMAGE_BANNED", "B1", b"PS_FRAME_PREFIX"),
    ("E_IMAGE_BANNED", "C1", b"desktop_relay"),
    ("E_IMAGE_BANNED", "C1", b"RelayState"),
    ("E_IMAGE_BANNED", "C1", b"SYNTHETIC_ACTION_BASE"),
)

ALLOWLIST_FILE = "tools/product-path-allow.txt"
LAUNCHER_FILES = (
    "tools/uigw-desktop.sh",
    "test/boot/lib/product-scenario.sh",
)
PRODUCT_DISPATCH_FILE = "bin/vifast"
HELP_FILE = "bin/lib/help.sh"
STATIC_HOST_FILE = "tools/vifast-uigw/src/static_host_cli.rs"
UIGW_MAIN_FILE = "tools/vifast-uigw/src/main.rs"
WEB_HTML_FILE = "tools/vifast-uigw/web/index.html"
WEB_APP_FILE = "tools/vifast-uigw/web/app.js"
GUEST_MANIFESTS = ("user/uigw/Cargo.toml", "user/fssrv/Cargo.toml")
BUILD_FILES = (
    "kernel/vifast-kbin-riscv64/build_desktop.rs",
    "kernel/vifast-kbin-riscv64/build_fsbridge.rs",
)


# --------------------------------------------------------------------------- tiện ích text

def _blank(arr: List[str], a: int, b: int) -> None:
    for k in range(a, min(b, len(arr))):
        if arr[k] != "\n":
            arr[k] = " "


def rust_views(text: str) -> Tuple[str, str]:
    """Trả `(no_comments, no_strings)` cùng độ dài với `text`.

    * `no_comments` — bỏ `//`, `/* … */` (lồng nhau), giữ string/char (để đọc `#[cfg("...")]`).
    * `no_strings` — bỏ thêm **nội dung** string/char/raw-string (giữ dấu nháy/độ dài) để đếm ngoặc
      và tìm định danh không bị chuỗi đánh lừa.
    """
    n = len(text)
    nc = list(text)
    ns = list(text)
    i = 0
    while i < n:
        c = text[i]
        if c == "/" and i + 1 < n and text[i + 1] == "/":
            j = text.find("\n", i)
            if j < 0:
                j = n
            _blank(nc, i, j)
            _blank(ns, i, j)
            i = j
            continue
        if c == "/" and i + 1 < n and text[i + 1] == "*":
            depth = 1
            j = i + 2
            while j < n and depth:
                if text.startswith("/*", j):
                    depth += 1
                    j += 2
                elif text.startswith("*/", j):
                    depth -= 1
                    j += 2
                else:
                    j += 1
            _blank(nc, i, j)
            _blank(ns, i, j)
            i = j
            continue
        if c in "rb":
            m = re.match(r"(?:b?r)(#*)\"", text[i:])
            if m:
                closing = '"' + m.group(1)
                start = i + m.end()
                j = text.find(closing, start)
                if j < 0:
                    j = n
                else:
                    j += len(closing)
                _blank(ns, i, j)
                i = j
                continue
        if c == "b" and i + 1 < n and text[i + 1] == '"':
            j = i + 2
            while j < n:
                if text[j] == "\\":
                    j += 2
                    continue
                if text[j] == '"':
                    j += 1
                    break
                j += 1
            _blank(ns, i + 1, j - 1)
            i = j
            continue
        if c == '"':
            j = i + 1
            while j < n:
                if text[j] == "\\":
                    j += 2
                    continue
                if text[j] == '"':
                    j += 1
                    break
                j += 1
            _blank(ns, i + 1, j - 1)
            i = j
            continue
        if c == "'":
            m = re.match(r"'(?:\\.|[^'\\])'", text[i:])
            if m:
                _blank(ns, i, i + m.end())
                i += m.end()
                continue
            i += 1
            continue
        i += 1
    return "".join(nc), "".join(ns)


def _split_top_level(expr: str, sep: str = ",") -> List[str]:
    parts: List[str] = []
    depth = 0
    cur: List[str] = []
    for ch in expr:
        if ch in "([":
            depth += 1
        elif ch in ")]":
            depth -= 1
        if ch == sep and depth == 0:
            parts.append("".join(cur))
            cur = []
        else:
            cur.append(ch)
    parts.append("".join(cur))
    return [p.strip() for p in parts if p.strip()]


def _cfg_is_test_only_expr(expr: str) -> bool:
    expr = expr.strip()
    if expr == "test":
        return True
    m = re.match(r"(all|any)\s*\((.*)\)$", expr, re.S)
    if not m:
        return False
    # `all(test, …)` / `any(test, …)` chỉ là test-only khi **mọi** vế đều test-only; còn feature
    # khác thì vẫn biên dịch ở sản phẩm ⇒ không miễn.
    inner = _split_top_level(m.group(2))
    return bool(inner) and all(_cfg_is_test_only_expr(p) for p in inner)


def _cfg_attr_is_test_only(attr: str) -> bool:
    m = re.match(r"#\s*\[\s*cfg\s*\((.*)\)\s*\]$", attr.strip(), re.S)
    if not m:
        return False
    return _cfg_is_test_only_expr(m.group(1))


def cfg_test_intervals(nc: str, ns: str) -> List[Tuple[int, int]]:
    """Khoảng [đầu attribute, hết item] của các item `#[cfg(test)]` (kể cả `mod tests { … }`)."""
    intervals: List[Tuple[int, int]] = []
    i = 0
    n = len(nc)
    while i < n:
        m = re.search(r"#\s*\[", nc[i:])
        if not m:
            break
        start = i + m.start()
        k = start + 1
        # tìm `]` khớp của attribute (đếm ngoặc vuông)
        depth = 0
        j = start
        while j < n:
            if nc[j] == "[":
                depth += 1
            elif nc[j] == "]":
                depth -= 1
                if depth == 0:
                    break
            j += 1
        if j >= n:
            break
        attr = nc[start : j + 1]
        i = j + 1
        if not _cfg_attr_is_test_only(attr):
            continue
        # bỏ qua các attribute xếp chồng tiếp theo
        p = j + 1
        while True:
            while p < n and nc[p].isspace():
                p += 1
            if nc.startswith("#[", p):
                depth = 0
                q = p
                while q < n:
                    if nc[q] == "[":
                        depth += 1
                    elif nc[q] == "]":
                        depth -= 1
                        if depth == 0:
                            q += 1
                            break
                    q += 1
                p = q
                continue
            break
        # tìm hết item bằng `ns` (string/comment đã bỏ ⇒ ngoặc trong chuỗi không tính)
        q = p
        while q < n and ns[q].isspace():
            q += 1
        item_end = q
        while q < n:
            ch = ns[q]
            if ch == "{":
                depth = 1
                q += 1
                while q < n and depth:
                    if ns[q] == "{":
                        depth += 1
                    elif ns[q] == "}":
                        depth -= 1
                    q += 1
                item_end = q
                break
            if ch == ";":
                item_end = q + 1
                break
            if ch == "}":
                item_end = q
                break
            q += 1
        else:
            item_end = n
        intervals.append((start, item_end))
    return intervals


def mask_intervals(text: str, intervals: Sequence[Tuple[int, int]]) -> str:
    arr = list(text)
    for a, b in intervals:
        _blank(arr, a, b)
    return "".join(arr)


def line_of(text: str, pos: int) -> int:
    return text.count("\n", 0, pos) + 1


def strip_shell_comments(text: str) -> str:
    """Bỏ comment shell `#` ngoài dấu nháy (giữ nguyên số dòng)."""
    out: List[str] = []
    for line in text.splitlines(keepends=True):
        quote: Optional[str] = None
        esc = False
        cut = len(line)
        for i, ch in enumerate(line):
            if esc:
                esc = False
                continue
            if ch == "\\" and quote != "'":
                esc = True
                continue
            if quote is not None:
                if ch == quote:
                    quote = None
                continue
            if ch in "'\"":
                quote = ch
            elif ch == "#" and (i == 0 or line[i - 1] in " \t;|&("):
                cut = i
                break
        out.append(line[:cut] + ("\n" if line.endswith("\n") else ""))
    return "".join(out)


def strip_c_comments(text: str) -> str:
    """Bỏ comment `//`/`/* */` kiểu JS/C (giữ độ dài dòng)."""
    nc, _ = rust_views(text)
    return nc


# --------------------------------------------------------------------------- bao đóng guest

def _is_test_path(rel: str) -> bool:
    parts = Path(rel).parts
    return "tests" in parts or "test" in parts


def _read(root: Path, rel: str, errors: List[str]) -> Optional[str]:
    p = root / rel
    if not p.is_file():
        errors.append(f"E_MISSING_FILE {rel}: thiếu tệp bắt buộc của đường sản phẩm")
        return None
    try:
        return p.read_text(encoding="utf-8", errors="replace")
    except OSError as exc:
        errors.append(f"E_IO {rel}: không đọc được ({exc})")
        return None


def _resolve_mod(path: Path, name: str, path_attr: Optional[str], crate_root: bool) -> List[Path]:
    if path_attr:
        return [path.parent / path_attr]
    # Crate root (kể cả tệp `Program::new("termsrv_qemu.rs", …)`) tìm module trong **cùng thư mục**;
    # tệp module thường tìm trong `<stem>/`.
    base = (
        path.parent
        if crate_root or path.name in ("lib.rs", "main.rs", "mod.rs")
        else path.parent / path.stem
    )
    return [base / f"{name}.rs", base / name / "mod.rs"]


def _mod_decls(path: Path, text: str) -> List[Tuple[str, Optional[str], int]]:
    """Trả `(tên mod, #[path] nếu có, vị trí)` của các `mod name;` **không** thuộc `#[cfg(test)]`."""
    nc, ns = rust_views(text)
    intervals = cfg_test_intervals(nc, ns)
    scan = mask_intervals(nc, intervals)
    out: List[Tuple[str, Optional[str], int]] = []
    for m in re.finditer(
        r"(?m)^[ \t]*(?:pub(?:\([^)]*\))?[ \t]+)?mod[ \t]+([A-Za-z_][A-Za-z0-9_]*)[ \t]*;", scan
    ):
        pos = m.start()
        # `#[path = "…"]` trên vài dòng ngay trước (giữa hai `mod …;`).
        before_lines = nc[:pos].splitlines()[-4:]
        path_attr: Optional[str] = None
        for line in reversed(before_lines):
            pm = re.search(r'#\[path\s*=\s*"([^"]+)"\]', line)
            if pm:
                path_attr = pm.group(1)
                break
            if re.search(r"\bmod\s+[A-Za-z_][A-Za-z0-9_]*\s*;", line):
                break
        out.append((m.group(1), path_attr, pos))
    return out


def build_closure(root: Path, errors: List[str]) -> List[Path]:
    """Bao đóng nguồn guest của `product-desktop`: rlib/chương trình trong build_desktop +
    build_fsbridge + `KT742_WATCH`, mở `mod …;` đệ quy (bỏ `#[cfg(test)]`)."""
    files: Set[Path] = set()
    roots: List[Path] = []

    for build_rel in BUILD_FILES:
        build_path = root / build_rel
        text = _read(root, build_rel, errors)
        if text is None:
            continue
        nc, _ = rust_views(text)
        for m in re.finditer(r'Rlib::new\(\s*"([^"]+)"\s*,\s*"([^"]+)"', nc):
            roots.append((build_path.parent / m.group(2)).resolve())
        for m in re.finditer(r'Program::new\(\s*"([^"]+)"\s*,\s*"([^"]+)"', nc):
            roots.append((root / "user/programs" / m.group(1)).resolve())
        if build_rel.endswith("build_desktop.rs"):
            for m in re.finditer(
                r"KT742_WATCH\s*:\s*&\[&str\]\s*=\s*&\[(.*?)\];", text, re.S
            ):
                for s in re.findall(r'"([^"]+)"', m.group(1)):
                    if s.endswith(".rs"):
                        roots.append((build_path.parent / s).resolve())

    crate_roots = {p.resolve() for p in roots if p.is_file()}
    stack: List[Tuple[Path, bool]] = [(p, True) for p in roots]
    seen: Set[Path] = set()
    while stack:
        p, is_root = stack.pop()
        p = p.resolve()
        if p in seen:
            continue
        seen.add(p)
        try:
            rel = p.relative_to(root.resolve()).as_posix()
        except ValueError:
            errors.append(f"E_CLOSURE_ESCAPE {p}: ngoài gốc repo")
            continue
        if _is_test_path(rel):
            # Đường test không thuộc bao đóng sản phẩm (kể cả nếu lọt vào danh sách build).
            continue
        if not p.is_file():
            errors.append(f"E_CLOSURE_MISSING {rel}: nguồn trong bao đóng sản phẩm không tồn tại")
            continue
        files.add(p)
        try:
            text = p.read_text(encoding="utf-8", errors="replace")
        except OSError as exc:
            errors.append(f"E_IO {rel}: không đọc được ({exc})")
            continue
        for name, path_attr, _pos in _mod_decls(p, text):
            candidates = _resolve_mod(p, name, path_attr, is_root and p in crate_roots)
            target = next((c for c in candidates if c.is_file()), None)
            if target is None:
                # thiếu tệp module của mã sản phẩm ⇒ fail-closed
                errors.append(
                    f"E_CLOSURE_MISSING {rel}: `mod {name};` không tìm thấy tệp "
                    f"({', '.join(str(c.relative_to(root)) for c in candidates)})"
                )
                continue
            stack.append((target, False))
    return sorted(files, key=lambda q: q.relative_to(root.resolve()).as_posix())


# --------------------------------------------------------------------------- quét nguồn

def _allowlist_load(root: Path, errors: List[str]) -> Dict[Tuple[str, str], Tuple[int, str]]:
    rel = ALLOWLIST_FILE
    p = root / rel
    if not p.is_file():
        errors.append(f"E_ALLOW_MISSING {rel}: thiếu bảng allowlist (khuôn KT-881)")
        return {}
    out: Dict[Tuple[str, str], Tuple[int, str]] = {}
    try:
        lines = p.read_text(encoding="utf-8", errors="replace").splitlines()
    except OSError as exc:
        errors.append(f"E_IO {rel}: không đọc được ({exc})")
        return {}
    for lineno, raw in enumerate(lines, 1):
        line = raw.strip()
        if not line or line.startswith("#"):
            continue
        cols = raw.rstrip("\n").split("\t")
        if len(cols) != 4:
            errors.append(f"E_ALLOW_BAD {rel}:{lineno}: cần 4 cột TAB '<tệp>\\t<token>\\t<trần>\\t<lý do>'")
            continue
        f, token, ceiling_s, reason = (c.strip() for c in cols)
        if not f or not token or not reason:
            errors.append(f"E_ALLOW_BAD {rel}:{lineno}: thiếu tệp/token/lý do")
            continue
        if token not in ALLOWLISTABLE_TOKENS:
            errors.append(
                f"E_ALLOW_BAD {rel}:{lineno}: token `{token}` KHÔNG được miễn (chỉ "
                f"{sorted(ALLOWLISTABLE_TOKENS)}); allowlist không được che đường sản phẩm"
            )
            continue
        try:
            ceiling = int(ceiling_s)
        except ValueError:
            errors.append(f"E_ALLOW_BAD {rel}:{lineno}: trần `{ceiling_s}` không phải số nguyên")
            continue
        if ceiling <= 0:
            errors.append(f"E_ALLOW_BAD {rel}:{lineno}: trần phải > 0")
            continue
        key = (f, token)
        if key in out:
            errors.append(f"E_ALLOW_BAD {rel}:{lineno}: trùng mục {f} / {token}")
            continue
        out[key] = (ceiling, reason)
    return out


def _scan_guest_file(path: Path, root: Path, errors: List[str]) -> List[Tuple[str, str, str, int, str]]:
    """Trả các hit `(code, table_id, rel, line, message)` trong **mã** (bỏ comment/test/string)."""
    rel = path.relative_to(root.resolve()).as_posix()
    text = path.read_text(encoding="utf-8", errors="replace")
    nc, ns = rust_views(text)
    intervals = cfg_test_intervals(nc, ns)
    code_nc = mask_intervals(nc, intervals)  # giữ string (cho luật chuỗi)
    code_ns = mask_intervals(ns, intervals)  # bỏ string (cho luật định danh)
    hits: List[Tuple[str, str, str, int, str]] = []

    for code, table_id, tokens in GUEST_IDENT_RULES:
        for token in tokens:
            pat = re.compile(r"(?<![A-Za-z0-9_])" + re.escape(token) + r"(?![A-Za-z0-9_])")
            for m in pat.finditer(code_ns):
                hits.append(
                    (
                        code,
                        table_id,
                        rel,
                        line_of(text, m.start()),
                        f"định danh cấm `{token}` (bảng {table_id}) trong mã sản phẩm",
                    )
                )

    for code, table_id, markers in GUEST_STRING_RULES:
        for marker in markers:
            start = 0
            while True:
                pos = code_nc.find(marker, start)
                if pos < 0:
                    break
                hits.append(
                    (
                        code,
                        table_id,
                        rel,
                        line_of(text, pos),
                        f"marker cấm `{marker}` (bảng {table_id}) trong mã sản phẩm",
                    )
                )
                start = pos + len(marker)
    return hits


def _scan_launcher(root: Path, rel: str, errors: List[str], product_script: bool) -> List[Tuple[str, str, str, int, str]]:
    text = _read(root, rel, errors)
    if text is None:
        return []
    code = strip_shell_comments(text)
    hits: List[Tuple[str, str, str, int, str]] = []
    for code_name, token in LAUNCHER_FORBIDDEN_TOKENS:
        # `--serial`/`--desktop-relay`… so khớp nguyên token; tên tệp/định danh cũng vậy.
        if token.startswith("--"):
            pat = re.compile(r"(?<![A-Za-z0-9_-])" + re.escape(token) + r"(?![A-Za-z0-9_-])")
        else:
            pat = re.compile(r"(?<![A-Za-z0-9_])" + re.escape(token) + r"(?![A-Za-z0-9_])")
        for m in pat.finditer(code):
            hits.append((code_name, "launcher", rel, line_of(text, m.start()), f"token cấm `{token}` trong launcher sản phẩm"))
    # Lệnh `vifast-uigw` (hoặc `$UIGW_BIN`) chỉ được là `static`.
    for m in re.finditer(
        r'(?:"?\$\{?UIGW_BIN\}?"?|"?\bvifast-uigw\b"?)[ \t]+([A-Za-z][A-Za-z0-9-]*)', code
    ):
        sub = m.group(1)
        if sub != "static":
            hits.append(
                (
                    "E_LAUNCHER_DEV_PATH",
                    "C2",
                    rel,
                    line_of(text, m.start()),
                    f"launcher sản phẩm gọi subcommand dev `vifast-uigw {sub}` (chỉ được `static`)",
                )
            )
    # Từ `hub` như một lệnh đơn độc (không bắt `hub_cli` trong tên tệp đã bị bắt ở trên).
    for m in re.finditer(r"(?<![A-Za-z0-9_./-])hub(?![A-Za-z0-9_])", code):
        hits.append(
            (
                "E_LAUNCHER_DEV_PATH",
                "C2",
                rel,
                line_of(text, m.start()),
                "launcher sản phẩm nhắc `hub` (host dev/relay)",
            )
        )
    if product_script:
        has_static = re.search(
            r'(?:UIGW_BIN\}?"?|vifast-uigw"?)[ \t]+static\b|\bstatic[ \t]+--bind\b', code
        )
        if not has_static:
            hits.append(
                (
                    "E_LAUNCHER_NO_STATIC",
                    "C1",
                    rel,
                    1,
                    "launcher không gọi host tĩnh `vifast-uigw static` (đường sản phẩm bắt buộc)",
                )
            )
    return hits


def _scan_bin_vifast(root: Path, errors: List[str]) -> List[Tuple[str, str, str, int, str]]:
    rel = PRODUCT_DISPATCH_FILE
    text = _read(root, rel, errors)
    if text is None:
        return []
    code = strip_shell_comments(text)
    hits: List[Tuple[str, str, str, int, str]] = []
    lines = code.splitlines()
    # Tìm nhánh `desktop)` trong `case` của `ui` và kiểm nó exec `uigw-desktop.sh`.
    idx = None
    for i, line in enumerate(lines):
        if re.match(r"^\s*desktop\)\s*$", line):
            idx = i
            break
    if idx is None:
        hits.append(("E_PRODUCT_DISPATCH", "C1", rel, 1, "không có nhánh `desktop)` trong dispatch `ui`"))
    else:
        arm: List[Tuple[int, str]] = []
        for j in range(idx + 1, min(len(lines), idx + 12)):
            arm.append((j + 1, lines[j]))
            if re.match(r"^\s*\*\)", lines[j]) or re.match(r"^\s*[a-z0-9_| -]+\)\s*$", lines[j]):
                break
        arm_text = "\n".join(t for _, t in arm)
        if "tools/uigw-desktop.sh" not in arm_text:
            hits.append(
                (
                    "E_PRODUCT_DISPATCH",
                    "C1",
                    rel,
                    idx + 1,
                    "nhánh `ui desktop` không exec `tools/uigw-desktop.sh`",
                )
            )
        for bad in ("uigw-os.sh", "uigw-live.sh", "uigw-demo.sh", "--desktop-relay", "--serial"):
            if bad in arm_text:
                hits.append(
                    (
                        "E_PRODUCT_DISPATCH",
                        "C1",
                        rel,
                        idx + 1,
                        f"nhánh `ui desktop` gọi đường dev `{bad}`",
                    )
                )
    # `ui os` phải được ghi dev/legacy trong usage/help của chính bin/vifast (cùng dòng hoặc
    # trong ±2 dòng — help xuống dòng ngay dưới tiêu đề lệnh).
    lines_all = text.splitlines()
    for i, line in enumerate(lines_all):
        if "ui os" in line and "dev/legacy" not in "\n".join(
            lines_all[max(0, i - 2) : i + 3]
        ):
            hits.append(
                (
                    "E_HELP_DEV_LABEL",
                    "C4",
                    rel,
                    i + 1,
                    "`ui os` thiếu nhãn dev/legacy trong usage",
                )
            )
    return hits


def _scan_help(root: Path, errors: List[str]) -> List[Tuple[str, str, str, int, str]]:
    rel = HELP_FILE
    text = _read(root, rel, errors)
    if text is None:
        return []
    hits: List[Tuple[str, str, str, int, str]] = []
    lines = text.splitlines()
    for i, line in enumerate(lines):
        if "ui os" in line and "dev/legacy" not in "\n".join(
            lines[max(0, i - 2) : i + 3]
        ):
            hits.append(
                (
                    "E_HELP_DEV_LABEL",
                    "C4",
                    rel,
                    i + 1,
                    "help quảng bá `ui os` mà thiếu nhãn dev/legacy",
                )
            )
    if "ui desktop" not in text:
        hits.append(("E_HELP_DEV_LABEL", "C4", rel, 1, "help thiếu đường sản phẩm `ui desktop`"))
    return hits


def _scan_static_host(root: Path, errors: List[str]) -> List[Tuple[str, str, str, int, str]]:
    rel = STATIC_HOST_FILE
    text = _read(root, rel, errors)
    if text is None:
        return []
    hits: List[Tuple[str, str, str, int, str]] = []
    nc, ns = rust_views(text)
    intervals = cfg_test_intervals(nc, ns)
    code_ns = mask_intervals(ns, intervals)
    for token in STATIC_HOST_FORBIDDEN:
        pat = re.compile(r"(?<![A-Za-z0-9_])" + re.escape(token) + r"(?![A-Za-z0-9_])")
        for m in pat.finditer(code_ns):
            hits.append(
                (
                    "E_STATIC_HOST_BANNED",
                    "C1",
                    rel,
                    line_of(text, m.start()),
                    f"host tĩnh dùng `{token}` (đường dev/relay/demo không được nằm trên đường sản phẩm)",
                )
            )
    return hits


def _scan_uigw_main(root: Path, errors: List[str]) -> List[Tuple[str, str, str, int, str]]:
    rel = UIGW_MAIN_FILE
    text = _read(root, rel, errors)
    if text is None:
        return []
    hits: List[Tuple[str, str, str, int, str]] = []
    code = strip_c_comments(text)
    m = re.search(r'"static"\s*=>', code)
    if not m:
        hits.append(("E_STATIC_DISPATCH", "C1", rel, 1, "`main.rs` không có dispatch `\"static\" =>`"))
    else:
        tail = code[m.start() : m.start() + 4000]
        if "static_host_cli::run" not in tail:
            hits.append(
                (
                    "E_STATIC_DISPATCH",
                    "C1",
                    rel,
                    line_of(text, m.start()),
                    "dispatch `static` không gọi `static_host_cli::run`",
                )
            )
    return hits


def _scan_web(root: Path, errors: List[str]) -> List[Tuple[str, str, str, int, str]]:
    hits: List[Tuple[str, str, str, int, str]] = []
    rel_html = WEB_HTML_FILE
    html = _read(root, rel_html, errors)
    if html is not None:
        for m in re.finditer(r"<option[^>]*value\s*=\s*['\"][^'\"]*local[^'\"]*['\"]", html, re.I):
            hits.append(
                (
                    "E_WEB_LOCAL_ROLE",
                    "C4",
                    rel_html,
                    line_of(html, m.start()),
                    "Web sản phẩm có option vai `local` (Web không bao giờ là Local)",
                )
            )
    rel_js = WEB_APP_FILE
    js = _read(root, rel_js, errors)
    if js is not None:
        code = strip_c_comments(js)
        if "VIFAST_ENDPOINT" not in code:
            hits.append(
                (
                    "E_WEB_NO_ENDPOINT",
                    "C4",
                    rel_js,
                    1,
                    "app.js không đọc `window.VIFAST_ENDPOINT` (guest-direct endpoint)",
                )
            )
        for m in re.finditer(r"[?&]role=local\b", code):
            hits.append(
                (
                    "E_WEB_LOCAL_ROLE",
                    "C4",
                    rel_js,
                    line_of(js, m.start()),
                    "app.js dùng `role=local` trên đường sản phẩm",
                )
            )
    return hits


def _scan_manifests(root: Path, errors: List[str]) -> List[Tuple[str, str, str, int, str]]:
    hits: List[Tuple[str, str, str, int, str]] = []
    for rel in GUEST_MANIFESTS:
        text = _read(root, rel, errors)
        if text is None:
            continue
        section = ""
        for lineno, raw in enumerate(text.splitlines(), 1):
            line = raw.strip()
            if line.startswith("[") and line.endswith("]"):
                section = line[1:-1].strip()
                continue
            if section == "dependencies" and re.match(r"vifast-gateway-hosted\s*=", line):
                hits.append(
                    (
                        "E_CLOSURE_HOST_CRATE",
                        "A1",
                        rel,
                        lineno,
                        "crate sản phẩm phụ thuộc `vifast-gateway-hosted` (dev bridge phải ở test/dev)",
                    )
                )
    for rel in BUILD_FILES:
        text = _read(root, rel, errors)
        if text is None:
            continue
        nc, _ = rust_views(text)
        for token in ("vifast_gateway_hosted", "vifast-gateway-hosted"):
            for m in re.finditer(re.escape(token), nc):
                hits.append(
                    (
                        "E_CLOSURE_HOST_CRATE",
                        "A1",
                        rel,
                        line_of(text, m.start()),
                        f"build ảnh sản phẩm link `{token}` (crate host/dev)",
                    )
                )
    return hits


def check_tree(root: Path) -> Tuple[List[str], int, int, int, List[str]]:
    """Trả `(hits_as_error_lines, closure_n, laucher_n, allow_n, allow_report)`."""
    root = root.resolve()
    errors: List[str] = []
    raw_hits: List[Tuple[str, str, str, int, str]] = []

    closure = build_closure(root, errors)
    for p in closure:
        try:
            raw_hits.extend(_scan_guest_file(p, root, errors))
        except OSError as exc:
            errors.append(f"E_IO {p}: không đọc được ({exc})")

    launchers_ok = 0
    for rel in LAUNCHER_FILES:
        if (root / rel).is_file():
            launchers_ok += 1
        raw_hits.extend(_scan_launcher(root, rel, errors, product_script=rel == "tools/uigw-desktop.sh"))

    raw_hits.extend(_scan_bin_vifast(root, errors))
    raw_hits.extend(_scan_help(root, errors))
    raw_hits.extend(_scan_static_host(root, errors))
    raw_hits.extend(_scan_uigw_main(root, errors))
    raw_hits.extend(_scan_web(root, errors))
    raw_hits.extend(_scan_manifests(root, errors))

    allow = _allowlist_load(root, errors)
    by_key: Dict[Tuple[str, str], List[Tuple[str, str, str, int, str]]] = {}
    unallowed: List[Tuple[str, str, str, int, str]] = []
    for hit in raw_hits:
        _code, _table, rel, _line, msg = hit
        key = None
        for token in ALLOWLISTABLE_TOKENS:
            if f"`{token}`" in msg or f" `{token}`" in msg or msg.endswith(f"`{token}`"):
                key = (rel, token)
                break
        if key is not None and key in allow:
            by_key.setdefault(key, []).append(hit)
        else:
            unallowed.append(hit)

    allow_report: List[str] = []
    for (f, token), (ceiling, reason) in sorted(allow.items()):
        actual = len(by_key.get((f, token), []))
        if actual != ceiling:
            errors.append(
                f"E_ALLOW_STALE {ALLOWLIST_FILE}: {f} token={token} thực tế={actual} != trần={ceiling} "
                f"— cập nhật allowlist cùng mã (lý do cũ: {reason})"
            )
        else:
            allow_report.append(f"{f} token={token} trần={ceiling} — {reason}")

    out: List[str] = []
    for code, table, rel, line, msg in unallowed:
        out.append(f"{code} {rel}:{line}: {msg}")
    out.extend(errors)
    return out, len(closure), launchers_ok, len(allow), allow_report


def check_image(image: Path) -> List[str]:
    errors: List[str] = []
    if not image.is_file():
        return [f"E_IMAGE_MISSING {image}: không có ảnh để quét"]
    try:
        data = image.read_bytes()
    except OSError as exc:
        return [f"E_IMAGE_READABLE {image}: không đọc được ({exc})"]
    if not data:
        return [f"E_IMAGE_EMPTY {image}: ảnh rỗng"]
    for code, table_id, marker in IMAGE_MARKERS:
        count = data.count(marker)
        if count:
            errors.append(
                f"{code} {image}:{table_id}: marker `{marker.decode('ascii', 'replace')}` xuất hiện {count} lần trong ảnh sản phẩm"
            )
    return errors


# --------------------------------------------------------------------------- selftest

def _write(base: Path, rel: str, content: str) -> None:
    p = base / rel
    p.parent.mkdir(parents=True, exist_ok=True)
    p.write_text(content, encoding="utf-8")


def _write_bytes(base: Path, rel: str, content: bytes) -> None:
    p = base / rel
    p.parent.mkdir(parents=True, exist_ok=True)
    p.write_bytes(content)


def _fixture_root(base: Path) -> None:
    """Cây tối thiểu XANH cho selftest (cùng hình dạng đường sản phẩm thật)."""
    _write(
        base,
        "kernel/vifast-kbin-riscv64/build_desktop.rs",
        "// SPDX-License-Identifier: MIT OR Apache-2.0\n"
        'const KT742_WATCH: &[&str] = &["../../lib/vifast-gateway-core/src/lib.rs"];\n'
        'fn r() { let _ = Rlib::new("vifast_gateway_core", "../../lib/vifast-gateway-core/src/lib.rs", &[]); }\n'
        'fn p() { let _ = [Program::new("termsrv_qemu.rs", "termsrv_desktop.elf", 0)]; }\n',
    )
    _write(
        base,
        "kernel/vifast-kbin-riscv64/build_fsbridge.rs",
        "// SPDX-License-Identifier: MIT OR Apache-2.0\n"
        'fn r() { let _ = Rlib::new("vifast_gateway_core", "../../lib/vifast-gateway-core/src/lib.rs", &[]); }\n'
        'fn p() { let _ = [Program::new("fsbridge_qemu.rs", "fsbridge.elf", 0)]; }\n',
    )
    _write(
        base,
        "lib/vifast-gateway-core/src/lib.rs",
        "// SPDX-License-Identifier: MIT OR Apache-2.0\n"
        "pub mod inner;\n"
        "#[cfg(test)]\nmod tests;\n",
    )
    _write(
        base,
        "lib/vifast-gateway-core/src/inner.rs",
        "// SPDX-License-Identifier: MIT OR Apache-2.0\n"
        "pub fn clean() -> u32 { 1 }\n",
    )
    _write(
        base,
        "lib/vifast-gateway-core/src/tests.rs",
        "// SPDX-License-Identifier: MIT OR Apache-2.0\n"
        '#[test] fn t() { let _ = "hello.txt"; }\n',
    )
    _write(
        base,
        "user/programs/termsrv_qemu.rs",
        "// SPDX-License-Identifier: MIT OR Apache-2.0\n"
        "#[cfg(desktop_gpu)]\nmod termsrv_audit;\nfn main() {}\n",
    )
    _write(
        base,
        "user/programs/termsrv_audit.rs",
        "// SPDX-License-Identifier: MIT OR Apache-2.0\npub fn audit() {}\n",
    )
    _write(
        base,
        "user/programs/fsbridge_qemu.rs",
        "// SPDX-License-Identifier: MIT OR Apache-2.0\nfn main() {}\n",
    )
    _write(
        base,
        "user/uigw/Cargo.toml",
        'vifast-gateway-core = { path = "../../lib/vifast-gateway-core" }\n',
    )
    _write(
        base,
        "user/fssrv/Cargo.toml",
        "[dev-dependencies]\n"
        'vifast-gateway-core = { path = "../../lib/vifast-gateway-core" }\n',
    )
    _write(
        base,
        "tools/uigw-desktop.sh",
        "#!/usr/bin/env bash\n"
        "UIGW_BIN=\"$TD/debug/vifast-uigw\"\n"
        '"$UIGW_BIN" static --bind "$BIND" --ws-url "$WS_URL" &\n'
        "qemu-system-riscv64 -serial none\n",
    )
    _write(
        base,
        "test/boot/lib/product-scenario.sh",
        "#!/usr/bin/env bash\n"
        "product_scenario_lines() { printf '%s\\t%s\\n' 'ps' '^# shell: ps n=[0-9]+$'; }\n",
    )
    _write(
        base,
        "bin/vifast",
        "#!/usr/bin/env bash\n"
        "case \"$cmd\" in\n"
        "    ui)\n"
        "        case \"${1:-demo}\" in\n"
        "            os | start)\n"
        "                exec bash \"$V2_ROOT/tools/uigw-os.sh\" \"$@\"\n"
        "                ;;\n"
        "            desktop)\n"
        "                shift || true\n"
        "                exec bash \"$V2_ROOT/tools/uigw-desktop.sh\" \"$@\"\n"
        "                ;;\n"
        "            *)\n"
        "                echo \"ui os ... (dev/legacy) | ui desktop ... (guest-direct)\" >&2\n"
        "                exit 2\n"
        "                ;;\n"
        "        esac\n"
        "        ;;\n"
        "esac\n",
    )
    _write(
        base,
        "bin/lib/help.sh",
        "usage() {\n"
        "  ./bin/vifast ui desktop [--disk F]\n"
        "  ./bin/vifast ui os [--disk F]\n"
        "      (dev/legacy — console/relay; không phải đường sản phẩm)\n"
        "}\n",
    )
    _write(
        base,
        "tools/vifast-uigw/src/static_host_cli.rs",
        "// SPDX-License-Identifier: MIT OR Apache-2.0\n"
        "pub fn run() {}\n"
        "#[cfg(test)]\nmod tests { #[test] fn t() { let _ = \"role=local\"; } }\n",
    )
    _write(
        base,
        "tools/vifast-uigw/src/main.rs",
        "// SPDX-License-Identifier: MIT OR Apache-2.0\n"
        "fn main() {\n"
        "    match cmd {\n"
        '        "static" => { static_host_cli::run(&bind, &ws_url); }\n'
        '        "hub" => hub_cli::run(&[]),\n'
        "        _ => {}\n"
        "    }\n"
        "}\n",
    )
    _write(
        base,
        "tools/vifast-uigw/web/index.html",
        "<select id=\"role\"><option value=\"remote&id=1\">Remote</option></select>\n",
    )
    _write(
        base,
        "tools/vifast-uigw/web/app.js",
        "const ep = window.VIFAST_ENDPOINT;\nconst url = ep ? ep.wsUrl : '';\n",
    )
    _write(
        base,
        ALLOWLIST_FILE,
        "# SPDX-License-Identifier: MIT OR Apache-2.0\n"
        "# <tệp>\\t<token>\\t<trần>\\t<lý do>\n",
    )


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

    with tempfile.TemporaryDirectory(prefix="product-path-selftest-") as td:
        base = Path(td)

        def fresh(tag: str) -> Path:
            r = base / tag
            _fixture_root(r)
            return r

        def errors_of(r: Path) -> List[str]:
            errs, _c, _l, _a, _rep = check_tree(r)
            return errs

        # 1. dương: cây tối thiểu sạch
        r = fresh("c1")
        errs = errors_of(r)
        expect("ca 1 (dương): cây đường sản phẩm tối thiểu sạch", not errs, str(errs))

        # 2. âm: DemoWorkspace trong nguồn guest
        r = fresh("c2")
        _write(
            r,
            "lib/vifast-gateway-core/src/inner.rs",
            "// SPDX-License-Identifier: MIT OR Apache-2.0\n"
            "pub fn bad() { let _ = DemoWorkspace::new(); }\n",
        )
        errs = errors_of(r)
        expect(
            "ca 2 (âm): DemoWorkspace trong bao đóng guest ⇒ E_DEMO_IN_PRODUCT",
            any("E_DEMO_IN_PRODUCT" in e and "DemoWorkspace" in e for e in errs),
            str(errs),
        )

        # 3. âm: LiveGuestWorkspace
        r = fresh("c3")
        _write(
            r,
            "lib/vifast-gateway-core/src/inner.rs",
            "pub fn bad() { let _ = LiveGuestWorkspace::new(); }\n",
        )
        errs = errors_of(r)
        expect(
            "ca 3 (âm): LiveGuestWorkspace ⇒ E_DEMO_IN_PRODUCT (A2)",
            any("E_DEMO_IN_PRODUCT" in e and "A2" in e for e in errs),
            str(errs),
        )

        # 4. âm: fixture hello.txt trong mã sản phẩm
        r = fresh("c4")
        _write(
            r,
            "lib/vifast-gateway-core/src/inner.rs",
            'pub fn bad() { let _ = "hello.txt"; }\n',
        )
        errs = errors_of(r)
        expect(
            "ca 4 (âm): fixture `hello.txt` trong mã sản phẩm ⇒ E_FIXTURE_IN_PRODUCT",
            any("E_FIXTURE_IN_PRODUCT" in e and "hello.txt" in e for e in errs),
            str(errs),
        )

        # 5. dương: fixture trong `#[cfg(test)]` không bị bắt oan
        r = fresh("c5")
        _write(
            r,
            "lib/vifast-gateway-core/src/inner.rs",
            '#[cfg(test)]\nmod tests {\n    #[test]\n    fn t() { let _ = ("hello.txt", "notes.txt", "README.txt"); }\n}\n',
        )
        errs = errors_of(r)
        expect("ca 5 (dương): fixture trong #[cfg(test)] được miễn", not errs, str(errs))

        # 6. âm: ConsoleFilter / parse console
        r = fresh("c6")
        _write(
            r,
            "lib/vifast-gateway-core/src/inner.rs",
            "pub fn bad() { let _ = ConsoleFilter; }\n",
        )
        errs = errors_of(r)
        expect(
            "ca 6 (âm): ConsoleFilter ⇒ E_CONSOLE_PARSE_IN_PRODUCT",
            any("E_CONSOLE_PARSE_IN_PRODUCT" in e and "ConsoleFilter" in e for e in errs),
            str(errs),
        )

        # 7. âm: parse_actor (C3) trong mã guest
        r = fresh("c7")
        _write(r, "lib/vifast-gateway-core/src/inner.rs", "pub fn bad() { parse_actor(); }\n")
        errs = errors_of(r)
        expect(
            "ca 7 (âm): parse_actor trong bao đóng ⇒ E_HOST_RELAY_IN_PRODUCT (C3)",
            any("E_HOST_RELAY_IN_PRODUCT" in e and "parse_actor" in e for e in errs),
            str(errs),
        )

        # 8. dương: định danh cấm trong comment không bị bắt
        r = fresh("c8")
        _write(
            r,
            "lib/vifast-gateway-core/src/inner.rs",
            "// DemoWorkspace / LiveGuestWorkspace / hello.txt chỉ là tài liệu\n"
            "pub fn ok() -> u32 { 2 }\n",
        )
        errs = errors_of(r)
        expect("ca 8 (dương): định danh cấm trong comment không bị bắt", not errs, str(errs))

        # 9. âm: launcher có --desktop-relay
        r = fresh("c9")
        _write(
            r,
            "tools/uigw-desktop.sh",
            "#!/usr/bin/env bash\n"
            '"$UIGW_BIN" static --bind "$BIND" &\n'
            '"$UIGW_BIN" hub --desktop-relay --serial tcp:127.0.0.1:1 &\n',
        )
        errs = errors_of(r)
        expect(
            "ca 9 (âm): launcher `--desktop-relay`/`--serial`/`hub` ⇒ E_LAUNCHER_DEV_PATH",
            any("E_LAUNCHER_DEV_PATH" in e and "--desktop-relay" in e for e in errs)
            and any("E_LAUNCHER_DEV_PATH" in e and "--serial" in e for e in errs)
            and any("E_LAUNCHER_DEV_PATH" in e and "hub" in e for e in errs),
            str(errs),
        )

        # 10. dương: `-serial none` của QEMU là hợp lệ; comment có `hub --desktop-relay` cũng không bị bắt
        r = fresh("c10")
        _write(
            r,
            "tools/uigw-desktop.sh",
            "#!/usr/bin/env bash\n"
            "# trước đây gọi hub --desktop-relay --serial; KT-881 đã gỡ\n"
            '"$UIGW_BIN" static --bind "$BIND" &\n'
            "qemu-system-riscv64 -serial none\n",
        )
        errs = errors_of(r)
        expect("ca 10 (dương): `-serial none` + comment dev không bị bắt oan", not errs, str(errs))

        # 11. âm: launcher không gọi host tĩnh
        r = fresh("c11")
        _write(r, "tools/uigw-desktop.sh", "#!/usr/bin/env bash\nqemu-system-riscv64 -serial none\n")
        errs = errors_of(r)
        expect(
            "ca 11 (âm): launcher thiếu `vifast-uigw static` ⇒ E_LAUNCHER_NO_STATIC",
            any("E_LAUNCHER_NO_STATIC" in e for e in errs),
            str(errs),
        )

        # 12. âm: `ui desktop` trỏ nhầm `uigw-os.sh`
        r = fresh("c12")
        _write(
            r,
            "bin/vifast",
            "#!/usr/bin/env bash\n"
            "case \"$cmd\" in\n"
            "    ui)\n"
            "        case \"${1:-demo}\" in\n"
            "            desktop)\n"
            "                exec bash \"$V2_ROOT/tools/uigw-os.sh\" \"$@\"\n"
            "                ;;\n"
            "            *)\n"
            "                echo \"ui os (dev/legacy) | ui desktop\" >&2\n"
            "                exit 2\n"
            "                ;;\n"
            "        esac\n"
            "        ;;\n"
            "esac\n",
        )
        errs = errors_of(r)
        expect(
            "ca 12 (âm): `ui desktop` trỏ `uigw-os.sh` ⇒ E_PRODUCT_DISPATCH",
            any("E_PRODUCT_DISPATCH" in e for e in errs),
            str(errs),
        )

        # 13. âm: help quảng bá `ui os` không nhãn dev/legacy
        r = fresh("c13")
        _write(
            r,
            "bin/lib/help.sh",
            "usage() {\n  ./bin/vifast ui os [--disk F]\n  ./bin/vifast ui desktop\n}\n",
        )
        errs = errors_of(r)
        expect(
            "ca 13 (âm): help `ui os` thiếu dev/legacy ⇒ E_HELP_DEV_LABEL",
            any("E_HELP_DEV_LABEL" in e for e in errs),
            str(errs),
        )

        # 14. âm: static host kéo DemoWorkspace
        r = fresh("c14")
        _write(
            r,
            "tools/vifast-uigw/src/static_host_cli.rs",
            "pub fn run() { let _ = DemoWorkspace::new(); }\n",
        )
        errs = errors_of(r)
        expect(
            "ca 14 (âm): static host dùng DemoWorkspace ⇒ E_STATIC_HOST_BANNED",
            any("E_STATIC_HOST_BANNED" in e and "DemoWorkspace" in e for e in errs),
            str(errs),
        )

        # 15. âm: thiếu tệp trong bao đóng (mod khai mà không có tệp) ⇒ fail-closed
        r = fresh("c15")
        _write(
            r,
            "lib/vifast-gateway-core/src/lib.rs",
            "pub mod inner;\npub mod missing_mod;\n",
        )
        errs = errors_of(r)
        expect(
            "ca 15 (âm): mod thiếu tệp ⇒ E_CLOSURE_MISSING (fail-closed)",
            any("E_CLOSURE_MISSING" in e and "missing_mod" in e for e in errs),
            str(errs),
        )

        # 16. âm: crate sản phẩm phụ thuộc vifast-gateway-hosted
        r = fresh("c16")
        _write(
            r,
            "user/uigw/Cargo.toml",
            "[dependencies]\n"
            'vifast-gateway-core = { path = "../../lib/vifast-gateway-core" }\n'
            'vifast-gateway-hosted = { path = "../../lib/vifast-gateway-hosted" }\n',
        )
        errs = errors_of(r)
        expect(
            "ca 16 (âm): manifest guest phụ thuộc crate hosted ⇒ E_CLOSURE_HOST_CRATE",
            any("E_CLOSURE_HOST_CRATE" in e and "user/uigw/Cargo.toml" in e for e in errs),
            str(errs),
        )

        # 17. dương: allowlist hợp lệ cho demo_tree_vi (helper bằng chứng) + in ra
        r = fresh("c17")
        _write(
            r,
            "lib/vifast-gateway-core/src/inner.rs",
            "pub fn evidence() { let _ = demo_tree_vi(); }\n",
        )
        _write(
            r,
            ALLOWLIST_FILE,
            "# header\n"
            "lib/vifast-gateway-core/src/inner.rs\tdemo_tree_vi\t1\thelp bằng chứng QEMU (test)\n",
        )
        errs, _c, _l, allow_n, allow_rep = check_tree(r)
        expect(
            "ca 17 (dương): allowlist demo_tree_vi hợp lệ được miễn và in ra",
            not errs and allow_n == 1 and any("demo_tree_vi" in x for x in allow_rep),
            f"errs={errs} rep={allow_rep}",
        )

        # 18. âm: allowlist không được che đường sản phẩm (DemoWorkspace)
        r = fresh("c18")
        _write(
            r,
            "lib/vifast-gateway-core/src/inner.rs",
            "pub fn bad() { let _ = DemoWorkspace::new(); }\n",
        )
        _write(
            r,
            ALLOWLIST_FILE,
            "lib/vifast-gateway-core/src/inner.rs\tDemoWorkspace\t1\tcố miễn đường sản phẩm\n",
        )
        errs = errors_of(r)
        expect(
            "ca 18 (âm): allowlist che DemoWorkspace ⇒ E_ALLOW_BAD + vẫn ĐỎ",
            any("E_ALLOW_BAD" in e for e in errs)
            and any("E_DEMO_IN_PRODUCT" in e for e in errs),
            str(errs),
        )

        # 19. âm: allowlist lệch trần (stale)
        r = fresh("c19")
        _write(
            r,
            "lib/vifast-gateway-core/src/inner.rs",
            "pub fn evidence() { let _ = demo_tree_vi(); }\n",
        )
        _write(
            r,
            ALLOWLIST_FILE,
            "lib/vifast-gateway-core/src/inner.rs\tdemo_tree_vi\t2\tlệch trần\n",
        )
        errs = errors_of(r)
        expect(
            "ca 19 (âm): allowlist lệch trần ⇒ E_ALLOW_STALE",
            any("E_ALLOW_STALE" in e for e in errs),
            str(errs),
        )

        # 20. ảnh: marker cấm bị bắt, ảnh sạch xanh
        r = fresh("c20")
        _write_bytes(r, "img-clean.bin", b"ELF\x00 clean product strings only\n")
        _write_bytes(r, "img-dirty.bin", b"ELF\x00DemoWorkspace\x00hello.txt\x00ConsoleFilter\n")
        clean_errs = check_image(r / "img-clean.bin")
        dirty_errs = check_image(r / "img-dirty.bin")
        expect(
            "ca 20 (âm/dương): ảnh quét marker cấm đúng (DemoWorkspace/hello.txt/ConsoleFilter)",
            not clean_errs
            and any("DemoWorkspace" in e for e in dirty_errs)
            and any("hello.txt" in e for e in dirty_errs)
            and any("ConsoleFilter" in e for e in dirty_errs),
            f"clean={clean_errs} dirty={dirty_errs}",
        )

        # 21. âm: Web có option local + app.js thiếu VIFAST_ENDPOINT
        r = fresh("c21")
        _write(
            r,
            "tools/vifast-uigw/web/index.html",
            "<select id=\"role\"><option value=\"local&id=1\">Local</option></select>\n",
        )
        _write(r, "tools/vifast-uigw/web/app.js", "const url = `${location.host}/ws`;\n")
        errs = errors_of(r)
        expect(
            "ca 21 (âm): Web role local + thiếu VIFAST_ENDPOINT ⇒ E_WEB_LOCAL_ROLE/E_WEB_NO_ENDPOINT",
            any("E_WEB_LOCAL_ROLE" in e for e in errs)
            and any("E_WEB_NO_ENDPOINT" in e for e in errs),
            str(errs),
        )

        # 22. dương: `mod` khai tệp test (`#[cfg(test)] mod tests;`) không bị mở vào bao đóng
        r = fresh("c22")
        _write(
            r,
            "lib/vifast-gateway-core/src/lib.rs",
            "pub mod inner;\n#[cfg(test)]\nmod tests;\n",
        )
        # nếu checker mở nhầm tests.rs, nó không lỗi (fixture sạch) — kiểm closure count thay vì lỗi
        errs, closure_n, _l, _a, _rep = check_tree(r)
        expect(
            "ca 22 (dương): bao đóng không mở `#[cfg(test)] mod tests;` (closure=5)",
            not errs and closure_n == 5,
            f"errs={errs} closure={closure_n}",
        )

    if cases != SELFTEST_CASES_EXPECTED:
        fails += 1
        print(
            f"not ok - số ca {cases} != SELFTEST_CASES_EXPECTED {SELFTEST_CASES_EXPECTED}"
        )
    print(f"SELFTEST {'OK' if fails == 0 else 'FAIL'} cases={cases - fails}/{SELFTEST_CASES_EXPECTED}")
    return 0 if fails == 0 else 1


# --------------------------------------------------------------------------- main

def main(argv: Optional[Sequence[str]] = None) -> int:
    ap = argparse.ArgumentParser(
        description="KT-881: cổng kiến trúc chặn demo/fixture/host relay/console-parse trên đường sản phẩm."
    )
    ap.add_argument("--root", default=str(DEFAULT_ROOT), help="gốc repo (mặc định: gốc chứa tools/)")
    ap.add_argument("--image", default=None, help="quét thêm marker cấm trong ảnh sản phẩm (ELF)")
    ap.add_argument("--list-closure", action="store_true", help="chỉ in bao đóng nguồn guest rồi thoát")
    ap.add_argument(
        "--selftest",
        action="store_true",
        help=f"chạy {SELFTEST_CASES_EXPECTED} ca âm/dương trên fixture tạm (0 QEMU)",
    )
    args = ap.parse_args(argv)

    if args.selftest:
        return run_selftest()

    root = Path(args.root).resolve()
    if not root.is_dir():
        print(f"check-product-path: không có thư mục {root}", file=sys.stderr)
        return 2

    if args.list_closure:
        errors: List[str] = []
        closure = build_closure(root, errors)
        for p in closure:
            print(p.relative_to(root).as_posix())
        for e in errors:
            print(e, file=sys.stderr)
        return 1 if errors else 0

    errs, closure_n, launcher_n, allow_n, allow_rep = check_tree(root)
    img_errs: List[str] = []
    if args.image:
        img_errs = check_image(Path(args.image))
    all_errs = errs + img_errs
    for e in all_errs:
        print(e, file=sys.stderr)
    print(
        f"check-product-path: closure={closure_n} launchers={launcher_n} allowlist={allow_n} "
        f"hits={len(all_errs)} ok={0 if all_errs else 1}"
    )
    if allow_rep:
        print(f"check-product-path: allowlist ({len(allow_rep)} mục):")
        for line in allow_rep:
            print(f"  - {line}")
    if all_errs:
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
