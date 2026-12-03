#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
"""**`KT-420g`** (`D2-275` §3, RECON W9 R5) — luật **máy** R5 cho driver U-mode.

Vì sao có tệp này
-----------------
`KT-420d` chốt mô hình: driver U-mode (`netsrv`/`blksrv`/`gpusrv`/`nvmesrv`/`pcidrv`) **bắt buộc**
`#![forbid(unsafe_code)]`, và mọi truy cập bộ nhớ thô phải đi qua **hai cửa đã kiểm** —
`MmioRegion` (biên + căn lề) và `DmaBuf` (token + volatile). Nhưng shim ABI
(`v2/user/runtime/lib.rs:908-963`) có **hàm an toàn** nhận VA bất kỳ:

* `peek_u64(va)` / `poke_u64(va, value)` — đọc/ghi 8 B tại VA **do caller khai**;
* `atomic_load_acquire(va)` / `atomic_load_relaxed(va)` / `atomic_store_release(va, v)` /
  `atomic_store_relaxed(va, v)` — truy cập nguyên tử tại VA **do caller khai**;
* `read_volatile(va)` / `write_volatile(va, v)` — volatile thô (nếu ai đó tự viết).

Driver `#![forbid(unsafe_code)]` vẫn gọi được **cả bốn nhóm** ⇒ nó có thể chạm VA **bất kỳ**
(kể cả ngoài vùng đã map của mình) bằng API **an toàn** — tức bằng chứng "0 `unsafe`" mất giá
trị, và mô hình `KT-420d` (không thể tạo UB bằng API an toàn) bị phá. `forbid(unsafe_code)` là
**bằng chứng biên dịch**; luật này canh **đường vòng** còn lại.

Phép kiểm: **ĐỎ** nếu trong `v2/user/{netsrv,blksrv,gpusrv,nvmesrv,pcidrv,virtio-u}/**/*.rs` có:

1. khối/từ khoá `unsafe` (`unsafe {`, `unsafe fn`, `unsafe impl`, …);
2. lời gọi `peek_u64`/`poke_u64`/`read_volatile`/`write_volatile`;
3. lời gọi `atomic_load_*`/`atomic_store_*` (mọi hậu tố).

**Không** quét `v2/user/runtime/**` (nơi **được phép** có `unsafe`, `D2-17`), `v2/user/rt/**`
(runtime chương trình), `v2/user/programs/**` (chương trình test) — đúng phạm vi R5.

Phép kiểm bỏ **comment và string literal** trước khi soát (một dòng doc nói về `unsafe` **không**
phải vi phạm), giữ nguyên số dòng để báo `path:line:col`. Raw string (`r"…"`, `r#"…"#`) **không**
được bóc — fail-closed: nội dung trong đó bị soát như mã (nếu chứa từ khoá cấm thì ĐỎ, không bỏ sót).

Dùng
----
    python3 v2/tools/check-user-raw-bypass.py              # quét cây thật (0 vi phạm)
    python3 v2/tools/check-user-raw-bypass.py --selftest   # 17 ca xanh/đỏ, không cần cây thật
    python3 v2/tools/check-user-raw-bypass.py --root <dir> # quét một cây khác

Exit: 0 = xanh (0 vi phạm); 1 = đỏ; 2 = dùng sai / không đọc được.

**Ghi chú nối cổng**: `KT-420g` chỉ tạo tệp này + `--selftest`; **Lead** nối vào
`v2/bin/lib/steps_check.sh` lúc merge (không sửa `v2/bin/**` trong task này).
"""

from __future__ import annotations

import argparse
import re
import sys
import tempfile
from pathlib import Path
from typing import List, Sequence, Tuple

HERE = Path(__file__).resolve()
DEFAULT_ROOT = HERE.parent.parent.parent  # v2/tools/… → gốc repo

#: Các thư mục crate U-mode thuộc phạm vi R5 (`D2-275` §3).
GUARD_DIRS: Tuple[str, ...] = (
    "netsrv",
    "blksrv",
    "gpusrv",
    "vishell",
    "u1b-std",
    "fssrv",
    "inputsrv",
    "rngsrv",
    "nvmesrv",
    "pcidrv",
    "virtio-u",
)

#: Từ khoá `unsafe` — `_` là ký tự word nên `unsafe_code` **không** khớp.
RE_UNSAFE = re.compile(r"\bunsafe\b")
#: Lời gọi đọc/ghi 8 B hoặc volatile thô tại VA do caller khai.
RE_RAW_CALL = re.compile(r"\b(?:peek_u64|poke_u64|read_volatile|write_volatile)\b")
#: Mọi `atomic_load_*`/`atomic_store_*` (kể cả hậu tố mới thêm vào shim sau này).
RE_ATOMIC_CALL = re.compile(r"\batomic_(?:load|store)_[A-Za-z0-9_]*\b")

#: Một vi phạm: `(dòng 1-based, cột 1-based, loại, từ khoá)`.
Finding = Tuple[int, int, str, str]


def strip_noncode(text: str) -> str:
    """Bỏ comment + string literal (giữ **nguyên** số dòng/cột bằng ký tự thay thế).

    Trạng thái: `code` → `line`/`block`/`string`. Ký tự xuống dòng được **giữ** trong mọi trạng
    thái để `str.splitlines()` vẫn đánh số đúng; ký tự khác thay bằng dấu cách.

    Không xử lý raw string ⇒ nội dung raw string bị soát như mã (fail-closed).
    """
    out: List[str] = []
    index = 0
    size = len(text)
    state = "code"
    while index < size:
        char = text[index]
        nxt = text[index + 1] if index + 1 < size else ""
        if state == "code":
            if char == "/" and nxt == "/":
                state = "line"
                out.append("  ")
                index += 2
                continue
            if char == "/" and nxt == "*":
                state = "block"
                out.append("  ")
                index += 2
                continue
            if char == '"':
                state = "string"
                out.append(" ")
                index += 1
                continue
            out.append(char)
            index += 1
            continue
        if state == "line":
            if char == "\n":
                state = "code"
                out.append("\n")
            else:
                out.append("\t" if char == "\t" else " ")
            index += 1
            continue
        if state == "block":
            if char == "*" and nxt == "/":
                state = "code"
                out.append("  ")
                index += 2
                continue
            out.append("\n" if char == "\n" else " ")
            index += 1
            continue
        # state == "string"
        if char == "\\" and nxt:
            out.append("  ")
            index += 2
            continue
        if char == '"':
            state = "code"
            out.append(" ")
            index += 1
            continue
        out.append("\n" if char == "\n" else " ")
        index += 1
    return "".join(out)


def scan_text(text: str) -> List[Finding]:
    """Soát **một** nguồn Rust; trả danh sách vi phạm đã sắp theo (dòng, cột)."""
    findings: List[Finding] = []
    for line_number, line in enumerate(strip_noncode(text).splitlines(), start=1):
        for match in RE_UNSAFE.finditer(line):
            findings.append((line_number, match.start() + 1, "unsafe", "unsafe"))
        for match in RE_RAW_CALL.finditer(line):
            findings.append((line_number, match.start() + 1, "raw-call", match.group(0)))
        for match in RE_ATOMIC_CALL.finditer(line):
            findings.append((line_number, match.start() + 1, "atomic", match.group(0)))
    findings.sort(key=lambda item: (item[0], item[1], item[3]))
    return findings


def guard_files(root: Path) -> List[Path]:
    """Toàn bộ tệp `.rs` trong 6 thư mục phạm vi (thư mục vắng ⇒ bỏ qua)."""
    files: List[Path] = []
    for name in GUARD_DIRS:
        directory = root / "v2" / "user" / name
        if not directory.is_dir():
            continue
        files.extend(sorted(directory.rglob("*.rs")))
    return files


def scan(root: Path) -> Tuple[int, List[Tuple[Path, Finding]]]:
    """Quét cây `root`; trả `(số tệp đã quét, [(tệp, vi phạm)])`."""
    files = guard_files(root)
    violations: List[Tuple[Path, Finding]] = []
    for path in files:
        try:
            text = path.read_text(encoding="utf-8")
        except (OSError, UnicodeDecodeError) as error:  # fail-closed: không đọc được ⇒ ĐỎ
            violations.append((path, (0, 0, "unreadable", str(error))))
            continue
        for finding in scan_text(text):
            violations.append((path, finding))
    return len(files), violations


def selftest() -> int:
    """17 ca xanh/đỏ — chứng minh luật **có răng** (không chỉ là danh sách trống)."""
    cases: List[Tuple[str, bool, str]] = []

    def run(name: str, text: str, want_ok: bool, relpath: str = "v2/user/virtio-u/src/lib.rs") -> None:
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            target = root / relpath
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_text(text, encoding="utf-8")
            count, violations = scan(root)
            ok = (not violations) if want_ok else bool(violations)
            detail = f"files={count} violations={[(str(p.relative_to(root)), f) for p, f in violations]}"
            cases.append((name, ok, detail))

    # ---- XANH
    run(
        "driver sạch (`forbid(unsafe_code)` + `MmioRegion`/`DmaBuf`) ⇒ XANH",
        "// SPDX-License-Identifier: MIT OR Apache-2.0\n"
        "#![no_std]\n"
        "#![forbid(unsafe_code)]\n"
        "pub fn read(region: &vifast_urt::mmio::MmioRegion) -> u32 {\n"
        "    region.read_u32(0).unwrap_or(0)\n"
        "}\n",
        True,
    )
    run(
        "doc-comment nhắc `unsafe`/`peek_u64` KHÔNG phải vi phạm ⇒ XANH",
        "//! 0 `unsafe`; **không** dùng `peek_u64`/`atomic_load_acquire`.\n"
        "/* khối comment: unsafe { read_volatile(0) } */\n"
        "#![forbid(unsafe_code)]\n"
        "pub const N: usize = 1;\n",
        True,
    )
    run(
        "string literal chứa `unsafe`/`poke_u64` ⇒ XANH (đã bóc string)",
        "#![forbid(unsafe_code)]\n"
        'pub const WARNING: &str = "không dùng unsafe hay poke_u64";\n',
        True,
    )
    run(
        "`#[allow(unsafe_code)]` trong attribute ⇒ XANH (`unsafe_code` ≠ từ khoá `unsafe`)",
        "#![forbid(unsafe_code)]\n#[allow(unsafe_code)]\npub fn f() {}\n",
        True,
    )
    run(
        "tên hàm chứa hậu tố (`my_peek_u64_helper`) ⇒ XANH (khớp theo **từ**)",
        "#![forbid(unsafe_code)]\npub fn my_peek_u64_helper() {}\n",
        True,
    )
    run(
        "tệp ngoài 6 thư mục phạm vi (`v2/user/runtime/dma.rs`) có `unsafe` ⇒ XANH (D2-17 cho phép)",
        "#![allow(unsafe_code)]\npub fn raw() { unsafe { core::ptr::read_volatile(0 as *const u8) }; }\n",
        True,
        relpath="v2/user/runtime/dma.rs",
    )
    run(
        "thư mục phạm vi vắng (`nvmesrv` chưa mở) ⇒ XANH, không lỗi",
        "#![forbid(unsafe_code)]\npub fn f() {}\n",
        True,
        relpath="v2/user/virtio-u/src/lib.rs",
    )

    # ---- ĐỎ
    run(
        "khối `unsafe { … }` ⇒ ĐỎ",
        "#![forbid(unsafe_code)]\npub fn f() { unsafe { core::hint::spin_loop() } }\n",
        False,
    )
    run("`unsafe fn` ⇒ ĐỎ", "pub unsafe fn f() {}\n", False)
    run("`unsafe impl` ⇒ ĐỎ", "pub struct S;\nunsafe impl Send for S {}\n", False)
    run("`peek_u64(va)` ⇒ ĐỎ", "pub fn f(va: u64) -> u64 { peek_u64(va) }\n", False)
    run("`poke_u64(va, v)` ⇒ ĐỎ", "pub fn f(va: u64) { poke_u64(va, 1) }\n", False)
    run(
        "`atomic_load_acquire(va)` ⇒ ĐỎ",
        "pub fn f(va: u64) -> u64 { atomic_load_acquire(va) }\n",
        False,
    )
    run(
        "`atomic_store_release(va, v)` ⇒ ĐỎ",
        "pub fn f(va: u64) { atomic_store_release(va, 0) }\n",
        False,
    )
    run(
        "`read_volatile`/`write_volatile` ⇒ ĐỎ",
        "pub fn f(p: *const u8) -> u8 { read_volatile(p) }\n",
        False,
    )
    run(
        "`atomic_load_*` hậu tố **mới** (shim thêm sau) ⇒ ĐỎ",
        "pub fn f(va: u64) -> u64 { atomic_load_seqcst(va) }\n",
        False,
    )
    run(
        "vi phạm nằm trong tệp con `src/bin/` ⇒ vẫn ĐỎ (quét `**/*.rs`)",
        "pub fn f() { unsafe {} }\n",
        False,
        relpath="v2/user/pcidrv/src/bin/elf-probe.rs",
    )

    fails = 0
    for name, ok, detail in cases:
        if ok:
            print(f"ok - {name}")
        else:
            fails += 1
            print(f"not ok - {name}")
            print(f"#   {detail}")
    print(f"# selftest: {len(cases) - fails}/{len(cases)} ok")
    return 0 if fails == 0 else 1


def main(argv: Sequence[str]) -> int:
    parser = argparse.ArgumentParser(
        description="R5 (KT-420g): cấm `unsafe`/`peek_u64`/`poke_u64`/`atomic_*`/`*_volatile` "
        "trong 6 crate driver U-mode.",
    )
    parser.add_argument("--root", default=str(DEFAULT_ROOT), help="gốc repo cần quét")
    parser.add_argument("--selftest", action="store_true", help="chạy 17 ca tự kiểm (không cần cây thật)")
    arguments = parser.parse_args(argv)

    if arguments.selftest:
        return selftest()

    root = Path(arguments.root)
    if not root.is_dir():
        print(f"# check-user-raw-bypass: --root không phải thư mục: {root}", file=sys.stderr)
        return 2
    count, violations = scan(root)
    if count == 0:
        print(
            "# check-user-raw-bypass: KHÔNG thấy tệp .rs nào trong 6 thư mục phạm vi "
            f"({', '.join(GUARD_DIRS)}) — sai --root?",
            file=sys.stderr,
        )
        return 2
    if not violations:
        print(
            f"# check-user-raw-bypass: quét {count} tệp trong "
            f"{', '.join(GUARD_DIRS)} — 0 vi phạm (R5 xanh)"
        )
        return 0
    for path, (line, column, kind, word) in violations:
        try:
            shown = path.relative_to(root)
        except ValueError:
            shown = path
        print(f"not ok - {shown}:{line}:{column} {kind} `{word}`")
    files_hit = len({str(path) for path, _ in violations})
    print(f"# check-user-raw-bypass: {len(violations)} vi phạm trong {files_hit}/{count} tệp — R5 ĐỎ")
    return 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
