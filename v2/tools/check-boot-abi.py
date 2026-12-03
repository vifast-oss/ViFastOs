#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
"""check-boot-abi.py — canh bố cục boot ABI **và** bảng tên cspace kernel ↔ userland.

Vì sao có tệp này
-----------------
`v2/kernel/vifast-kbin-riscv64/src/proc_abi.rs` là **một** nguồn phía kernel cho 8 hằng **bố cục
boot** v3 (`BootCapLayout`: `self_tcb`, `self_cspace`, `ns_ep`, `self_vspace`, `ram_untyped`,
`irq_ctrl`, `pci_ecam`, `pci_mmio` — `boot_abi = 3`, `KT-420e`), 8 hằng `SLOT_*`/`LOOP_*` và 2
mảng slot TCB/SchedContext. Chương trình U-mode **không link** crate kernel nên bố cục cspace
dùng chung trước đây phải **chép tay** ở mỗi chương trình; `KT-404c` canh bản sao đó bằng máy.

**`KT-424`** (`D2-274` R4) chốt **Sunset `EP_*`**: 12 hằng endpoint legacy đã **xoá** khỏi
`proc_abi.rs` và khỏi các chương trình U-mode. Bố cục cspace chung nay nằm ở **một** bảng tên có
biên `v2/kernel/vifast-kbin-riscv64/init/ns_layout.rs` (khuôn `NameTable` của `vifast-namesrv`:
tên `[a-z0-9_-]{1,16}` theo `spec/protocols/ns.vidl` `bytes16`, tra cứu theo **tên**), được kernel
**và** mọi chương trình U-mode `#[path]`-include **cùng** tệp ⇒ không còn bản sao thứ hai để trôi.
Máy kiểm này đổi theo: nó **không** còn đối chiếu bản sao `EP_*`; nó canh **bảng tên** và bắt
`EP_*` mọc lại.

Luật (fail-closed)
------------------
1. Parse `proc_abi.rs`: đủ **8** hằng bố cục boot v3 (đúng thứ tự `BOOT_CAPS_SELF_ORDER` của
   `gen.py`), **8** `SLOT_*`/`LOOP_*`, **2** mảng (`TCB_SLOTS`, `SC_SLOTS`); thiếu/trùng/không
   parse được dòng `pub const` nào ⇒ **ĐỎ**.
2. Parse `ns_layout.rs`: đọc **chính** bảng `ROWS` (dòng `Row { name: b"…", slot: N }`). Mỗi tên
   phải hợp lệ `ns.vidl`, **không trùng**; mỗi ô `< max_caps = 512` và **không trùng**; số dòng
   phải khớp `[Row; N]`; ô của bảng **không** được đè ô bố cục boot (nếu đè, kernel `put_cap` hai
   cap vào một ô ⇒ mất cap im lặng).
3. Hằng `ep::*`: mỗi dòng của bảng phải có **đúng một** hằng `usize` (`pub const X: usize =
   super::must(b"…")`) và **đúng một** hằng `u64` (`…_U64`); tên trong `must(b"…")` phải có trong
   bảng (gõ sai tên = ĐỎ, không chỉ là lỗi biên dịch may mắn); không hằng nào mồ côi.
4. **Sunset `EP_*` (`KT-424`)**: quét **mọi** `.rs` dưới `v2/kernel/` + `v2/user/`: **0** token
   `EP_<…>` (kể cả comment — comment còn `EP_` là tài liệu còn dạy lại cách cũ) và **0** khai báo
   `const EP_<…>`. Đồng thời **0** khai báo kiểu `const FAULT|PROC|…|LOOP(_U64)?` **ngoài**
   `ns_layout.rs` — chặn "hardcode lại số của bảng" dưới tên khác.
5. Bất biến bố cục cũ (`§B.2`): mọi slot `< max_caps`; `SLOT_CSPACE`/`NS_EP`/`LOOP_*` không
   trùng nhau; `TCB_SLOT_SELF == TCB_SLOTS[0]`; `BOOT_SELF_SLOTS` bằng đúng 8 hằng bố cục;
   `TCB_SLOTS`/`SC_SLOTS` cùng độ dài, không đè slot cspace; 5 ô hạ tầng đúng dải `35..=39`.
6. Không đọc/không sửa `spec/`; tệp này canh **hiện trạng khớp kernel ↔ userland**, không suy ra
   `BootCapLayout`.

Chạy
----
    python3 v2/tools/check-boot-abi.py [--root REPO_ROOT] [--verbose]
    python3 v2/tools/check-boot-abi.py --selftest     # số ca chốt bởi `SELFTEST_CASES_EXPECTED`
                                                      # (thuần tệp tạm, không đọc cây thật)

Exit: 0 = xanh; 1 = lệch/thiếu/hỏng (fail-closed); 2 = dùng sai.
"""

from __future__ import annotations

import argparse
import contextlib
import io
import re
import sys
import tempfile
from pathlib import Path
from typing import Dict, List, Optional, Sequence, Tuple

# ------------------------------------------------------------------ hợp đồng

KERNEL_REL = "v2/kernel/vifast-kbin-riscv64/src/proc_abi.rs"
TABLE_REL = "v2/kernel/vifast-plat-common/src/ns_layout.rs"
USER_REL = "v2/user"
KERNEL_DIR_REL = "v2/kernel"

# **G7** — số ca **thật** của `--selftest`, chốt fail-closed: đếm ca trong `run_selftest` lệch
# hằng này ⇒ ĐỎ. Thêm/bớt ca là việc **có chủ ý** ⇒ sửa hằng cùng lúc; **không** nới hằng để
# cổng qua.
SELFTEST_CASES_EXPECTED = 22

# `spec/kernel.toml` `[cspace].max_caps` = 512 ⇒ slot hợp lệ 0..511.
MAX_CAPS = 512

# 8 hằng `SLOT_*`/`LOOP_*` — §B.2.2. `SLOT_CHILD` và `SLOT_NETSRV` **cùng số 2** là đúng chủ ý
# (hai ảnh khác nhau: `ktest-proc` vs ảnh sản phẩm) nên chúng nằm ở **không gian ô chương trình**
# (`user::MAX_PROCS`), không thuộc không gian cspace và không tham gia bất biến trùng slot.
SLOT_LOOP_NAMES: Tuple[str, ...] = (
    "SLOT_PROCSRV",
    "SLOT_SHELL",
    "SLOT_CHILD",
    "SLOT_CSPACE",
    "SLOT_NETSRV",
    "LOOP_ARENA",
    "LOOP_TCB_SLOT",
    "LOOP_SC_SLOT",
)

# 2 mảng bố cục (§B.2.2 #19/#20).
ARRAY_NAMES: Tuple[str, ...] = ("TCB_SLOTS", "SC_SLOTS")

# **8** hằng của bố cục boot **v3** (`KT-420e`, `D2-274` §2) — đúng thứ tự `BOOT_CAPS_SELF_ORDER`
# của `gen.py`/`spec/abi.toml [boot_caps.self]`. `NS_EP` là tên Rust của `ns_ep` — **giữ nguyên**
# (`KT-424` không đổi được: `spec/abi.toml` ghim `source = "…/proc_abi.rs#NS_EP"` và
# `v2/test/abi/check_abi.py` đối chiếu đúng tên; đổi tên = sửa spec).
BOOT_SELF_SLOTS: Tuple[str, ...] = (
    "TCB_SLOT_SELF",
    "SLOT_CSPACE",
    "NS_EP",
    "SELF_VSPACE",
    "RAM_UNTYPED_SLOT",
    "IRQ_CTRL_SLOT",
    "PCI_ECAM_SLOT",
    "PCI_MMIO_SLOT",
)
# 5 ô **mới** phải liên tiếp `35..=39` theo đúng thứ tự trên (`D2-274` §2 chốt); lệch dải/đảo
# thứ tự ⇒ U-mode đọc cap sai ô (bố cục boot là ABI, không phải chi tiết cài đặt).
BOOT_SELF_PCI_ORDER: Tuple[str, ...] = (
    "SELF_VSPACE",
    "RAM_UNTYPED_SLOT",
    "IRQ_CTRL_SLOT",
    "PCI_ECAM_SLOT",
    "PCI_MMIO_SLOT",
)
BOOT_SELF_PCI_BASE = 35
# Không gian cspace: **8** slot bố cục boot v3 (đã gồm `SLOT_CSPACE`) + 3 slot `LOOP_*`.
CSPACE_SLOTS: Tuple[str, ...] = BOOT_SELF_SLOTS + (
    "LOOP_ARENA", "LOOP_TCB_SLOT", "LOOP_SC_SLOT",
)

# Tên **được phép** của hằng `ep` (= tên trong bảng) — không cần khai lại danh sách: luật 3 đối
# chiếu hằng với **bảng**, nên bảng là nguồn duy nhất. `EP_` không còn tên nào được phép.
# **Ngoại lệ duy nhất — `NS_EP`**: đây **không** phải hằng endpoint legacy mà là cap **bố cục
# boot** `[boot_caps.self].ns_ep`; tên Rust của nó bị **`spec/abi.toml` ghim** (`source =
# "…/proc_abi.rs#NS_EP"`) và `v2/test/abi/check_abi.py` đối chiếu đúng tên đó ⇒ không được đổi
# (đổi tên = sửa spec = ngoài phạm vi mọi task trừ KT-04a/KT-05). Mọi `EP_*` khác vẫn **cấm**.
EP_ALLOWED = ("NS_EP", "NS_EP_SLOT")
RE_EP_FORBIDDEN = re.compile(r"(?<![A-Za-z0-9_])EP_[A-Za-z0-9_]*")
RE_EP_DECL = re.compile(r"^\s*(?:pub\s+)?const\s+EP_[A-Za-z0-9_]*\s*:")
# Tên hằng "giống hằng bảng" mà không được phép khai ngoài `ns_layout.rs` (luật 4).
RE_REHARDCODE_NAMES = re.compile(
    r"^\s*(?:pub\s+)?const\s+(FAULT|PROC|UART|REPLY|PS|CTL|EVENTS|ECHO|FS|EXEC|MEM|LOOP"
    r"|BLK_REQ|BLK_REPLY)(?:_U64)?\s*:"
)

RE_KERNEL_SCALAR = re.compile(
    r"^\s*pub const\s+([A-Z][A-Z0-9_]*)\s*:\s*(?:usize|u64|u32|u16|u8)\s*"
    r"=\s*(0[xX][0-9a-fA-F_]+|\d[\d_]*)\s*;\s*$"
)
RE_KERNEL_ARRAY = re.compile(
    r"^\s*pub const\s+([A-Z][A-Z0-9_]*)\s*:\s*\[\s*(?:usize|u64|u32|u16|u8)\s*;\s*(\d+)\s*\]\s*"
    r"=\s*\[([^\]]*)\]\s*;\s*$"
)
RE_TABLE_DECL = re.compile(r"pub const ROWS\s*:\s*\[\s*Row\s*;\s*(\d+)\s*\]\s*=")
RE_TABLE_ROW = re.compile(r'Row\s*\{\s*name:\s*b"([^"]*)"\s*,\s*slot:\s*(\d[\d_]*)\s*\}')
RE_EP_CONST_USIZE = re.compile(
    r'^\s*pub const ([A-Z][A-Z0-9_]*)\s*:\s*usize\s*=\s*super::must\(b"([a-z0-9_-]+)"\)\s*;\s*$'
)
RE_EP_CONST_U64 = re.compile(
    r'^\s*pub const ([A-Z][A-Z0-9_]*)\s*:\s*u64\s*=\s*super::must\(b"([a-z0-9_-]+)"\)\s*'
    r"as u64\s*;\s*$"
)
RE_NAME = re.compile(r"^[a-z0-9_-]{1,16}$")


class AbiError(Exception):
    """Parse/lệch/thiếu — luôn là ĐỎ (fail-closed), không phải 'bỏ qua'."""


def _parse_int(token: str) -> int:
    return int(token.replace("_", ""), 0)


def _iter_lines(path: Path) -> List[Tuple[int, str]]:
    try:
        text = path.read_text(encoding="utf-8")
    except OSError as exc:
        raise AbiError("không đọc được %s: %s" % (path, exc)) from exc
    out = []
    for number, raw in enumerate(text.splitlines(), 1):
        stripped = raw.strip()
        if stripped.startswith("//"):
            continue
        out.append((number, raw))
    return out


class KernelAbi:
    def __init__(self) -> None:
        self.scalars: Dict[str, int] = {}
        self.arrays: Dict[str, List[int]] = {}
        self.dup: List[str] = []
        self.bad_lines: List[str] = []

    def value(self, name: str) -> int:
        return self.scalars[name]


def parse_kernel(path: Path) -> KernelAbi:
    abi = KernelAbi()
    for number, raw in _iter_lines(path):
        line = raw.strip()
        if not line.startswith("pub const "):
            continue
        match = RE_KERNEL_ARRAY.match(raw)
        if match:
            name, declared, body = match.group(1), int(match.group(2)), match.group(3)
            try:
                values = [_parse_int(part) for part in body.split(",") if part.strip()]
            except ValueError:
                abi.bad_lines.append("%d: %s" % (number, line))
                continue
            if name in abi.arrays or name in abi.scalars:
                abi.dup.append(name)
                continue
            if len(values) != declared:
                raise AbiError(
                    "%s:%d: `%s` khai báo [..; %d] nhưng có %d phần tử"
                    % (path, number, name, declared, len(values))
                )
            abi.arrays[name] = values
            continue
        match = RE_KERNEL_SCALAR.match(raw)
        if not match:
            abi.bad_lines.append("%d: %s" % (number, line))
            continue
        name, value = match.group(1), _parse_int(match.group(2))
        if name in abi.scalars or name in abi.arrays:
            abi.dup.append(name)
            continue
        abi.scalars[name] = value
    return abi


class Table:
    """Bảng tên của `ns_layout.rs`: dòng `Row { name, slot }` + khai báo độ dài + hằng `ep`."""

    def __init__(self) -> None:
        self.rows: List[Tuple[str, int]] = []
        self.row_lines: List[int] = []
        self.declared: Optional[int] = None
        self.ep_usize: Dict[str, str] = {}
        self.ep_u64: Dict[str, str] = {}

    def slot_of(self, name: str) -> Optional[int]:
        for row_name, slot in self.rows:
            if row_name == name:
                return slot
        return None


def parse_table(path: Path) -> Table:
    if not path.is_file():
        raise AbiError("không thấy bảng tên cspace %s" % path)
    table = Table()
    for number, raw in _iter_lines(path):
        decl = RE_TABLE_DECL.search(raw)
        if decl:
            if table.declared is not None:
                raise AbiError("%s:%d: khai báo `ROWS` hai lần" % (path, number))
            table.declared = int(decl.group(1))
        for match in RE_TABLE_ROW.finditer(raw):
            name, slot = match.group(1), _parse_int(match.group(2))
            if table.slot_of(name) is not None:
                raise AbiError(
                    "%s:%d: tên `%s` khai hai lần trong bảng (một tên, một ô)" % (path, number, name)
                )
            table.rows.append((name, slot))
            table.row_lines.append(number)
        match = RE_EP_CONST_USIZE.match(raw)
        if match:
            const, name = match.group(1), match.group(2)
            if const in table.ep_usize:
                raise AbiError("%s:%d: hằng `%s` khai hai lần" % (path, number, const))
            table.ep_usize[const] = name
            continue
        match = RE_EP_CONST_U64.match(raw)
        if match:
            const, name = match.group(1), match.group(2)
            if const in table.ep_u64:
                raise AbiError("%s:%d: hằng `%s` khai hai lần" % (path, number, const))
            table.ep_u64[const] = name
    if table.declared is None:
        raise AbiError("%s: không thấy khai báo `pub const ROWS: [Row; N]`" % path)
    if not table.rows:
        raise AbiError("%s: bảng tên rỗng (0 dòng `Row { … }`)" % path)
    return table


def check_table(table: Table, abi: KernelAbi, path: Path) -> None:
    """Luật 2 + 3 + 5: bảng hợp lệ, ô không đụng bố cục boot, hằng `ep` phủ đúng bảng."""
    if len(table.rows) != table.declared:
        raise AbiError(
            "%s: khai báo `[Row; %d]` nhưng có %d dòng — độ dài bảng phải khớp"
            % (path, table.declared, len(table.rows))
        )
    boot_slots = {abi.scalars[name]: name for name in CSPACE_SLOTS}
    tcb = abi.arrays.get("TCB_SLOTS", [])
    sc = abi.arrays.get("SC_SLOTS", [])
    for slot in tcb:
        boot_slots.setdefault(slot, "TCB_SLOTS")
    for slot in sc:
        boot_slots.setdefault(slot, "SC_SLOTS")

    owner: Dict[int, str] = {}
    for (name, slot), line in zip(table.rows, table.row_lines):
        if not RE_NAME.match(name):
            raise AbiError(
                "%s:%d: tên `%s` sai `ns.vidl` (`bytes16`, `[a-z0-9_-]{1,16}`)" % (path, line, name)
            )
        if not 0 <= slot < MAX_CAPS:
            raise AbiError("%s:%d: ô `%s` = %d ngoài 0..%d" % (path, line, name, slot, MAX_CAPS - 1))
        if slot in owner:
            raise AbiError(
                "%s:%d: hai tên `%s` và `%s` cùng ô %d (mất cap im lặng)"
                % (path, line, owner[slot], name, slot)
            )
        owner[slot] = name
        clash = boot_slots.get(slot)
        if clash is not None:
            raise AbiError(
                "%s:%d: ô %d của `%s` đè ô bố cục boot `%s` (hai cap một ô)"
                % (path, line, slot, name, clash)
            )

    # Luật 3: hằng `ep` ↔ bảng, một-một, đúng tên.
    names = {name for name, _ in table.rows}
    for const, name in sorted(table.ep_usize.items()):
        if name not in names:
            raise AbiError(
                "%s: hằng `ep::%s` tra `must(b\"%s\")` — tên không có trong bảng"
                % (path, const, name)
            )
    for const, name in sorted(table.ep_u64.items()):
        if name not in names:
            raise AbiError(
                "%s: hằng `ep::%s` (u64) tra `must(b\"%s\")` — tên không có trong bảng"
                % (path, const, name)
            )
    covered = set(table.ep_usize.values())
    missing = sorted(names - covered)
    if missing:
        raise AbiError(
            "%s: dòng bảng không có hằng `ep` tương ứng: %s (bảng lag khỏi mã = nguồn thứ hai)"
            % (path, ", ".join(missing))
        )
    dup_u64 = sorted(set(table.ep_u64.values()) - names)
    if dup_u64:
        raise AbiError("%s: hằng `u64` trỏ tên lạ: %s" % (path, ", ".join(dup_u64)))
    # Mỗi tên có hằng usize phải có hằng u64 (call site U-mode không tự cast hằng số).
    no_u64 = sorted(set(table.rows[i][0] for i in range(len(table.rows))) - set(table.ep_u64.values()))
    if no_u64:
        raise AbiError("%s: tên thiếu hằng `u64` (`<TÊN>_U64`): %s" % (path, ", ".join(no_u64)))


def scan_sunset(root: Path, table_path: Path) -> int:
    """Luật 4 — **0** token/khai báo `EP_*`, **0** hardcode lại tên hằng bảng. Trả số tệp đã quét."""
    scanned = 0
    for base_rel in (KERNEL_DIR_REL, USER_REL):
        base = root / base_rel
        if not base.is_dir():
            raise AbiError("không thấy thư mục %s" % base)
        for path in sorted(base.rglob("*.rs")):
            if "target" in path.parts:
                continue
            scanned += 1
            is_table = path.resolve() == table_path.resolve()
            try:
                text = path.read_text(encoding="utf-8")
            except OSError as exc:
                raise AbiError("không đọc được %s: %s" % (path, exc)) from exc
            for number, raw in enumerate(text.splitlines(), 1):
                match = RE_EP_FORBIDDEN.search(raw)
                if match and match.group(0) not in EP_ALLOWED:
                    raise AbiError(
                        "%s:%d: còn token `%s` — `KT-424` đã sunset `EP_*`; tra cứu theo tên qua "
                        "`ns_layout::ep` (bảng `%s`)" % (path, number, match.group(0), TABLE_REL)
                    )
                if RE_EP_DECL.match(raw) and "NS_EP" not in raw:
                    raise AbiError(
                        "%s:%d: khai báo `const EP_…` mọc lại (Ratchet Sunset một chiều, `KT-420b`)"
                        % (path, number)
                    )
                if not is_table and RE_REHARDCODE_NAMES.match(raw):
                    raise AbiError(
                        "%s:%d: hằng `%s` khai ngoài `%s` — số của bảng cspace chỉ được sống ở bảng"
                        % (path, number, raw.strip().split(":")[0], TABLE_REL)
                    )
    return scanned


def run_check(root: Path, verbose: bool = False) -> int:
    kernel_path = root / KERNEL_REL
    if not kernel_path.is_file():
        raise AbiError("không thấy %s" % kernel_path)
    abi = parse_kernel(kernel_path)
    if abi.bad_lines:
        raise AbiError(
            "không parse được %d dòng `pub const` trong %s: %s"
            % (len(abi.bad_lines), kernel_path, "; ".join(abi.bad_lines[:3]))
        )
    if abi.dup:
        raise AbiError("hằng khai báo trùng trong %s: %s" % (kernel_path, ", ".join(abi.dup)))

    # 1) đủ hằng bố cục (fail-closed: thiếu một hằng = bố cục đã đổi mà chưa cập nhật máy kiểm).
    missing = [name for name in BOOT_SELF_SLOTS + SLOT_LOOP_NAMES if name not in abi.scalars]
    if missing:
        raise AbiError("thiếu hằng bố cục trong %s: %s" % (kernel_path, ", ".join(missing)))
    missing = [name for name in ARRAY_NAMES if name not in abi.arrays]
    if missing:
        raise AbiError("thiếu mảng bố cục trong %s: %s" % (kernel_path, ", ".join(missing)))

    # **`KT-420e`** — mảng `BOOT_SELF_SLOTS` (8 ô, thứ tự `BOOT_CAPS_SELF_ORDER`) phải **bằng**
    # đúng 8 hằng trên: hai cách đọc của **một** bố cục.
    if "BOOT_SELF_SLOTS" not in abi.arrays:
        raise AbiError("thiếu mảng `BOOT_SELF_SLOTS` (8 ô bố cục boot v3) trong %s" % kernel_path)
    boot_array = abi.arrays["BOOT_SELF_SLOTS"]
    want_array = [abi.scalars[name] for name in BOOT_SELF_SLOTS]
    if boot_array != want_array:
        raise AbiError(
            "`BOOT_SELF_SLOTS` = %s ≠ 8 hằng bố cục boot %s (một bố cục, hai cách đọc)"
            % (boot_array, want_array)
        )

    # 2) bất biến cspace: không trùng slot, trong 0..max_caps-1.
    slot_owner: Dict[int, str] = {}
    for name in CSPACE_SLOTS:
        value = abi.scalars[name]
        if not 0 <= value < MAX_CAPS:
            raise AbiError("slot `%s` = %d ngoài 0..%d (max_caps)" % (name, value, MAX_CAPS - 1))
        if value in slot_owner:
            raise AbiError("slot trùng: `%s` và `%s` cùng = %d" % (slot_owner[value], name, value))
        slot_owner[value] = name
    tcb_slots, sc_slots = abi.arrays["TCB_SLOTS"], abi.arrays["SC_SLOTS"]
    # **`KT-420b`** — `TCB_SLOT_SELF` là cap boot `self_tcb`: phải **đúng** phần tử đầu của
    # `TCB_SLOTS` (một nguồn, hai cách đọc).
    if tcb_slots and abi.scalars["TCB_SLOT_SELF"] != tcb_slots[0]:
        raise AbiError(
            "`TCB_SLOT_SELF` = %d nhưng `TCB_SLOTS[0]` = %d (KT-420b: cùng một ô, hai cách đọc)"
            % (abi.scalars["TCB_SLOT_SELF"], tcb_slots[0])
        )
    # **`KT-420e`** — **5** cap hạ tầng mới đúng dải liên tiếp `35..=39`, đúng thứ tự.
    for offset, name in enumerate(BOOT_SELF_PCI_ORDER):
        want = BOOT_SELF_PCI_BASE + offset
        got = abi.scalars[name]
        if got != want:
            raise AbiError(
                "`%s` = %d nhưng `D2-274` §2 chốt ô %d của `BootCapLayout` v3 "
                "(dải 35..39, thứ tự self_vspace→ram_untyped→irq_ctrl→pci_ecam→pci_mmio)"
                % (name, got, want)
            )
    if len(tcb_slots) != len(sc_slots):
        raise AbiError(
            "`TCB_SLOTS` %d phần tử ≠ `SC_SLOTS` %d phần tử (phải cùng độ dài, §B.2)"
            % (len(tcb_slots), len(sc_slots))
        )
    seen_array: Dict[int, str] = {}
    array_shared = {"TCB_SLOT_SELF"}
    for name, values in (("TCB_SLOTS", tcb_slots), ("SC_SLOTS", sc_slots)):
        for value in values:
            if not 0 <= value < MAX_CAPS:
                raise AbiError("`%s` có slot %d ngoài 0..%d" % (name, value, MAX_CAPS - 1))
            if value in slot_owner and slot_owner[value] not in array_shared:
                raise AbiError(
                    "`%s` slot %d trùng slot của `%s`" % (name, value, slot_owner[value])
                )
            if value in seen_array:
                raise AbiError("`%s` slot %d trùng với `%s`" % (name, value, seen_array[value]))
            seen_array[value] = name

    # 3) bảng tên cspace: một nguồn, hợp lệ, phủ đủ hằng `ep`.
    table_path = root / TABLE_REL
    table = parse_table(table_path)
    check_table(table, abi, table_path)

    # 4) sunset `EP_*` (KT-424) — quét cả cây kernel + userland.
    scanned = scan_sunset(root, table_path)

    if verbose:
        for name in BOOT_SELF_SLOTS + SLOT_LOOP_NAMES:
            print("  %-24s = %-2d  (bố cục boot, kernel-only)" % (name, abi.scalars[name]))
        for name in ARRAY_NAMES:
            print("  %-24s = %s" % (name, abi.arrays[name]))
        for name, slot in table.rows:
            print("  %-24s = %-2d  (ns_layout::ROWS, tên `%s`)" % ("ep::" + name, slot, name))
    print(
        "check-boot-abi: %d hằng bố cục boot v3 + %d SLOT_*/LOOP_* + 3 mảng; bảng tên %d dòng "
        "(%d hằng usize + %d hằng u64); 0 token `EP_*` (ngoài `NS_EP` bị spec ghim) trong %d tệp"
        % (len(BOOT_SELF_SLOTS), len(SLOT_LOOP_NAMES), len(table.rows),
           len(table.ep_usize), len(table.ep_u64), scanned)
    )
    return 0


# ------------------------------------------------------------------ tự kiểm

# Bảng giá trị dựng fixture. Cố ý **chép** giá trị thật để ca "đỏ" chứng minh máy kiểm so **giá
# trị**, không chỉ so tên; ca xanh dùng đúng bảng này.
_K_SLOT = {
    "SLOT_PROCSRV": 0,
    "SLOT_SHELL": 1,
    "SLOT_CHILD": 2,
    "SLOT_CSPACE": 20,
    "SLOT_NETSRV": 2,
    "LOOP_ARENA": 23,
    "LOOP_TCB_SLOT": 24,
    "LOOP_SC_SLOT": 25,
    # **KT-420b** — 3 hằng bố cục boot v2 (`BootCapLayout`): `self_tcb`/`self_cspace`/`ns_ep`.
    "TCB_SLOT_SELF": 10,
    "NS_EP": 28,  # tên bị spec ghim (xem EP_ALLOWED)
    # **`KT-420e`** — 5 ô `35..39` của `BootCapLayout` v3 (`boot_abi = 3`).
    "SELF_VSPACE": 35,
    "RAM_UNTYPED_SLOT": 36,
    "IRQ_CTRL_SLOT": 37,
    "PCI_ECAM_SLOT": 38,
    "PCI_MMIO_SLOT": 39,
}
_K_ARRAY = {
    "TCB_SLOTS": [10, 11, 12, 13, 14],
    "SC_SLOTS": [30, 31, 32, 33, 34],
    # **`KT-420e`** — 8 ô bố cục boot v3, đúng thứ tự `BOOT_CAPS_SELF_ORDER`.
    "BOOT_SELF_SLOTS": [10, 20, 28, 35, 36, 37, 38, 39],
}
# Bảng tên thật (`init/ns_layout.rs`) — ca xanh dùng đúng bộ này.
_K_ROWS: Tuple[Tuple[str, int], ...] = (
    ("fault", 1), ("proc", 2), ("uart", 3), ("reply", 4), ("ps", 5), ("ctl", 6),
    ("fs", 7), ("events", 8), ("echo", 9), ("exec", 18), ("mem", 21), ("loop", 22),
    ("blk_req", 46), ("blk_reply", 47),
)


def _kernel_text(slot: Dict[str, int], arrays: Dict[str, List[int]]) -> str:
    lines = ["// SPDX-License-Identifier: MIT OR Apache-2.0", "// fixture KT-424", ""]
    for name in sorted(slot):
        lines.append("pub const %s: usize = %d;" % (name, slot[name]))
    for name in ("TCB_SLOTS", "SC_SLOTS", "BOOT_SELF_SLOTS"):
        values = arrays[name]
        lines.append(
            "pub const %s: [usize; %d] = [%s];"
            % (name, len(values), ", ".join(str(v) for v in values))
        )
    return "\n".join(lines) + "\n"


def _table_text(rows: Sequence[Tuple[str, int]], declared: Optional[int] = None,
                ep: Optional[Sequence[str]] = None) -> str:
    lines = ["// SPDX-License-Identifier: MIT OR Apache-2.0", "// fixture KT-424", ""]
    lines.append("pub const ROWS: [Row; %d] = [" % (len(rows) if declared is None else declared))
    for name, slot in rows:
        lines.append('    Row { name: b"%s", slot: %d },' % (name, slot))
    lines.append("];")
    names = [name for name, _ in rows] if ep is None else list(ep)
    lines.append("")
    lines.append("pub mod ep {")
    for name in names:
        lines.append('    pub const %s: usize = super::must(b"%s");' % (name.upper(), name))
    for name in names:
        lines.append('    pub const %s_U64: u64 = super::must(b"%s") as u64;' % (name.upper(), name))
    lines.append("}")
    return "\n".join(lines) + "\n"


def _user_file() -> str:
    return (
        "// SPDX-License-Identifier: MIT OR Apache-2.0\n"
        "// fixture KT-424 — chương trình U-mode chỉ tra cứu theo tên\n"
        "#[path = \"../../kernel/vifast-kbin-riscv64/init/ns_layout.rs\"]\n"
        "mod ns_layout;\n"
        "use ns_layout::ep;\n"
        "pub fn slot() -> u64 { ep::PROC_U64 }\n"
    )


def _make_tree(root: Path) -> None:
    kernel = root / KERNEL_REL
    kernel.parent.mkdir(parents=True, exist_ok=True)
    kernel.write_text(_kernel_text(_K_SLOT, _K_ARRAY), encoding="utf-8")
    table = root / TABLE_REL
    table.parent.mkdir(parents=True, exist_ok=True)
    table.write_text(_table_text(_K_ROWS), encoding="utf-8")
    user = root / USER_REL / "programs"
    user.mkdir(parents=True, exist_ok=True)
    (user / "shell.rs").write_text(_user_file(), encoding="utf-8")


def _edit(path: Path, old: str, new: str) -> None:
    text = path.read_text(encoding="utf-8")
    if old not in text:
        raise AssertionError("fixture: không thấy %r trong %s" % (old, path))
    path.write_text(text.replace(old, new, 1), encoding="utf-8")


def _case(tmp: Path, name: str, mutate, expected: int) -> Tuple[bool, str]:
    root = tmp / name
    _make_tree(root)
    mutate(root)
    out, err = io.StringIO(), io.StringIO()
    try:
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            rc = run_check(root)
    except AbiError as exc:
        rc = 1
        err.write(str(exc))
    ok = rc == expected
    detail = "rc=%d (kỳ vọng %d)" % (rc, expected)
    if ok and expected == 1:
        message = err.getvalue().strip().splitlines()
        detail += " | %s" % (message[-1] if message else "")
    elif not ok:
        detail += " | stdout=%r stderr=%r" % (out.getvalue().strip(), err.getvalue().strip())
    return ok, detail


def run_selftest() -> int:
    cases = oks = 0

    def record(name: str, result: Tuple[bool, str]) -> None:
        nonlocal cases, oks
        cases += 1
        ok, detail = result
        if ok:
            oks += 1
            print("ok %d - %s: %s" % (cases, name, detail))
        else:
            print("not ok %d - %s: %s" % (cases, name, detail))

    def keep(_root: Path) -> None:
        return None

    with tempfile.TemporaryDirectory(prefix="kt424-abi-") as td:
        tmp = Path(td)

        record("cây khớp (bố cục boot v3 + bảng 14 tên) ⇒ XANH", _case(tmp, "green", keep, 0))

        # ---- luật 4: Sunset EP_* (KT-424)
        def ep_const_kernel(root: Path) -> None:
            path = root / KERNEL_REL
            path.write_text(path.read_text(encoding="utf-8") + "pub const EP_FAULT: usize = 1;\n",
                            encoding="utf-8")

        record("kernel mọc lại `const EP_FAULT` ⇒ ĐỎ (Ratchet Sunset)",
               _case(tmp, "ep-reborn-kernel", ep_const_kernel, 1))

        def ep_const_user(root: Path) -> None:
            path = root / USER_REL / "programs/shell.rs"
            path.write_text(
                path.read_text(encoding="utf-8") + "const EP_PROC: u64 = 2;\n", encoding="utf-8"
            )

        record("U-mode chép lại `const EP_PROC` ⇒ ĐỎ", _case(tmp, "ep-reborn-user", ep_const_user, 1))

        def ep_comment(root: Path) -> None:
            path = root / USER_REL / "programs/shell.rs"
            path.write_text(
                path.read_text(encoding="utf-8") + "// bản cũ dùng EP_PROC\n", encoding="utf-8"
            )

        record("comment còn token `EP_*` ⇒ ĐỎ (tài liệu không dạy lại cách cũ)",
               _case(tmp, "ep-comment", ep_comment, 1))

        def rehardcode(root: Path) -> None:
            path = root / USER_REL / "programs/shell.rs"
            path.write_text(
                path.read_text(encoding="utf-8") + "const PROC: u64 = 2;\n", encoding="utf-8"
            )

        record("hardcode lại `const PROC = 2` ngoài bảng ⇒ ĐỎ",
               _case(tmp, "rehardcode", rehardcode, 1))

        # ---- luật 2: bảng tên
        def table_dup_slot(root: Path) -> None:
            _edit(root / TABLE_REL, 'Row { name: b"mem", slot: 21 }',
                  'Row { name: b"mem", slot: 22 }')

        record("bảng: hai tên cùng ô (mem=22↔loop) ⇒ ĐỎ",
               _case(tmp, "table-dup-slot", table_dup_slot, 1))

        def table_dup_name(root: Path) -> None:
            _edit(root / TABLE_REL, 'Row { name: b"mem", slot: 21 }',
                  'Row { name: b"loop", slot: 21 }')

        record("bảng: một tên hai dòng ⇒ ĐỎ", _case(tmp, "table-dup-name", table_dup_name, 1))

        def table_bad_name(root: Path) -> None:
            _edit(root / TABLE_REL, 'Row { name: b"mem", slot: 21 }',
                  'Row { name: b"Mem_9", slot: 21 }')

        record("bảng: tên sai `ns.vidl` (chữ hoa) ⇒ ĐỎ", _case(tmp, "table-bad-name", table_bad_name, 1))

        def table_collides_boot(root: Path) -> None:
            _edit(root / TABLE_REL, 'Row { name: b"loop", slot: 22 }',
                  'Row { name: b"loop", slot: 20 }')

        record("bảng: ô đè bố cục boot (`SLOT_CSPACE`=20) ⇒ ĐỎ",
               _case(tmp, "table-boot-collision", table_collides_boot, 1))

        def table_len(root: Path) -> None:
            _edit(root / TABLE_REL, "pub const ROWS: [Row; 14] = [",
                  "pub const ROWS: [Row; 13] = [")

        record("bảng: khai `[Row; 13]` nhưng 14 dòng ⇒ ĐỎ", _case(tmp, "table-len", table_len, 1))

        def table_orphan_row(root: Path) -> None:
            _edit(root / TABLE_REL, "pub const ROWS: [Row; 14] = [",
                  "pub const ROWS: [Row; 15] = [")
            _edit(root / TABLE_REL, "];\n\npub mod ep {",
                  '    Row { name: b"dma", slot: 60 },\n];\n\npub mod ep {')

        record("bảng: dòng mới không có hằng `ep` ⇒ ĐỎ", _case(tmp, "table-orphan-row",
                                                               table_orphan_row, 1))

        def ep_wrong_name(root: Path) -> None:
            _edit(root / TABLE_REL, 'pub const MEM: usize = super::must(b"mem");',
                  'pub const MEM: usize = super::must(b"memory");')

        record("hằng `ep` tra tên lạ (`must(b\"memory\")`) ⇒ ĐỎ",
               _case(tmp, "ep-wrong-name", ep_wrong_name, 1))

        def ep_missing_u64(root: Path) -> None:
            _edit(root / TABLE_REL, '    pub const LOOP_U64: u64 = super::must(b"loop") as u64;\n', "")

        record("thiếu hằng `u64` của một tên ⇒ ĐỎ", _case(tmp, "ep-missing-u64", ep_missing_u64, 1))

        def table_missing(root: Path) -> None:
            (root / TABLE_REL).unlink()

        record("thiếu hẳn `ns_layout.rs` ⇒ ĐỎ", _case(tmp, "table-missing", table_missing, 1))

        # ---- luật 1 + 5: bố cục boot
        def missing_ns_ep(root: Path) -> None:
            _edit(root / KERNEL_REL, "pub const NS_EP: usize = 28;\n", "")

        record("kernel thiếu `NS_EP` (cap boot namesrv) ⇒ ĐỎ",
               _case(tmp, "missing-ns-ep", missing_ns_ep, 1))

        def self_tcb_drift(root: Path) -> None:
            # Đổi **cả** mảng để luật `TCB_SLOT_SELF == TCB_SLOTS[0]` là luật **bắt được**
            # (không để luật đẳng thức mảng che mất luật cần chứng minh).
            _edit(root / KERNEL_REL, "pub const TCB_SLOT_SELF: usize = 10;",
                  "pub const TCB_SLOT_SELF: usize = 11;")
            _edit(root / KERNEL_REL,
                  "pub const BOOT_SELF_SLOTS: [usize; 8] = [10, 20, 28, 35, 36, 37, 38, 39];",
                  "pub const BOOT_SELF_SLOTS: [usize; 8] = [11, 20, 28, 35, 36, 37, 38, 39];")

        record("`TCB_SLOT_SELF` ≠ `TCB_SLOTS[0]` ⇒ ĐỎ", _case(tmp, "self-tcb-drift", self_tcb_drift, 1))

        def ns_ep_collision(root: Path) -> None:
            _edit(root / KERNEL_REL, "pub const NS_EP: usize = 28;",
                  "pub const NS_EP: usize = 24;")
            _edit(root / KERNEL_REL,
                  "pub const BOOT_SELF_SLOTS: [usize; 8] = [10, 20, 28, 35, 36, 37, 38, 39];",
                  "pub const BOOT_SELF_SLOTS: [usize; 8] = [10, 20, 24, 35, 36, 37, 38, 39];")

        record("`NS_EP` trùng `LOOP_TCB_SLOT` = 24 ⇒ ĐỎ (bố cục cspace hỏng)",
               _case(tmp, "ns-ep-collision", ns_ep_collision, 1))

        def pci_slot_off_by_one(root: Path) -> None:
            _edit(root / KERNEL_REL, "pub const PCI_MMIO_SLOT: usize = 39;",
                  "pub const PCI_MMIO_SLOT: usize = 40;")
            _edit(root / KERNEL_REL,
                  "pub const BOOT_SELF_SLOTS: [usize; 8] = [10, 20, 28, 35, 36, 37, 38, 39];",
                  "pub const BOOT_SELF_SLOTS: [usize; 8] = [10, 20, 28, 35, 36, 37, 38, 40];")

        record("`PCI_MMIO_SLOT` 39→40 ⇒ ĐỎ (ngoài dải 35..39)", _case(tmp, "pci-off-by-one",
                                                                     pci_slot_off_by_one, 1))

        def boot_self_slots_drift(root: Path) -> None:
            _edit(root / KERNEL_REL,
                  "pub const BOOT_SELF_SLOTS: [usize; 8] = [10, 20, 28, 35, 36, 37, 38, 39];",
                  "pub const BOOT_SELF_SLOTS: [usize; 8] = [10, 20, 28, 35, 36, 37, 39, 38];")

        record("`BOOT_SELF_SLOTS` đảo 2 ô (38↔39) ⇒ ĐỎ", _case(tmp, "boot-self-drift",
                                                               boot_self_slots_drift, 1))

        def array_len(root: Path) -> None:
            _edit(root / KERNEL_REL,
                  "pub const SC_SLOTS: [usize; 5] = [30, 31, 32, 33, 34];",
                  "pub const SC_SLOTS: [usize; 4] = [30, 31, 32, 33];")

        record("2 mảng khác độ dài ⇒ ĐỎ", _case(tmp, "array-len", array_len, 1))

        def parse_kernel(root: Path) -> None:
            _edit(root / KERNEL_REL, "pub const NS_EP: usize = 28;",
                  "pub const NS_EP: usize = ;")

        record("kernel parse fail ⇒ ĐỎ (fail-closed)", _case(tmp, "parse-kernel", parse_kernel, 1))

        def bad_name_regex() -> Tuple[bool, str]:
            good = ["fault", "proc", "a_b-9"]
            bad = ["Fault", "", "a" * 17, "co len", "vn-ữ"]
            for name in good:
                if not RE_NAME.match(name):
                    return False, "tên hợp lệ %r bị từ chối" % name
            for name in bad:
                if RE_NAME.match(name):
                    return False, "tên sai %r được chấp nhận" % name
            return True, "3 tên hợp lệ nhận, 5 tên sai bị từ chối"

        record("luật tên `ns.vidl` có răng (bytes16, [a-z0-9_-])", bad_name_regex())

    if cases != SELFTEST_CASES_EXPECTED:
        print(
            "check-boot-abi: selftest FAIL — %d ca, kỳ vọng %d "
            "(fail-closed; sửa SELFTEST_CASES_EXPECTED nếu thêm/bớt ca có chủ ý)"
            % (cases, SELFTEST_CASES_EXPECTED)
        )
        return 1
    print("check-boot-abi: selftest %d/%d ok" % (oks, cases))
    return 0 if oks == cases else 1


# ------------------------------------------------------------------ main

def main(argv: List[str]) -> int:
    ap = argparse.ArgumentParser(
        description="KT-424 — bố cục boot ABI (`proc_abi.rs`) + bảng tên cspace (`ns_layout.rs`)"
    )
    ap.add_argument(
        "--root",
        default=str(Path(__file__).resolve().parents[2]),
        help="gốc repo (mặc định: hai cấp trên tệp này)",
    )
    ap.add_argument(
        "--selftest",
        action="store_true",
        help="chạy %d ca tự kiểm, không đọc cây thật" % SELFTEST_CASES_EXPECTED,
    )
    ap.add_argument("--verbose", action="store_true", help="in bảng bố cục boot + bảng tên")
    args = ap.parse_args(argv)

    if args.selftest:
        return run_selftest()

    root = Path(args.root).resolve()
    if not root.is_dir():
        print("check-boot-abi: không thấy %s" % root, file=sys.stderr)
        return 2
    try:
        return run_check(root, args.verbose)
    except AbiError as exc:
        print("check-boot-abi: ĐỎ — %s" % exc, file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
