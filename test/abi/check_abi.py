#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
"""KT-04a — kiểm `spec/abi.toml` (nguồn sự thật ABI, D2-11) bằng máy.

Bộ kiểm này là **hợp đồng** lấy từ QD §4 và thiết kế §4.20/§4.21/§3.9; nó cố ý
viết TRƯỚC abi.toml để "đỏ trước": file chưa có / thiếu mục ⇒ exit 1.

Dùng: `python3 check_abi.py [--file spec/abi.toml]`  (cần Python ≥3.11 có tomllib)
"""

from __future__ import annotations

import re
import sys
from pathlib import Path

SPDX = "SPDX-License-Identifier"

# Gốc repo (tệp nằm ở `test/abi/check_abi.py`) — để cross-check artifact do `vifast-gen` sinh.
ROOT = Path(__file__).resolve().parents[2]

# **G7** — số ca **thật** của `--selftest`, chốt fail-closed: `len(cases)` lệch hằng này ⇒ ĐỎ
# (trước đây số ca chỉ tự khai trong comment/commit, xoá 3 ca F3 vẫn in "23/23 … đúng"). Thêm/bớt
# ca là việc **có chủ ý** ⇒ sửa hằng cùng lúc; **không** nới hằng để cổng qua.
SELFTEST_CASES_EXPECTED = 44

SYSCALLS = {
    0: "Call",
    1: "Send",
    2: "NBSend",
    3: "Recv",
    4: "NBRecv",
    5: "ReplyRecv",
    6: "NBSendRecv",
    7: "NBSendWait",
    8: "Yield",
    9: "WaitAddr",
    10: "WakeAddr",
    11: "ClockRead",
    12: "DebugPutStr",
    13: "DebugHalt",
    14: "Exit",
    15: "DebugGetInfo",
    16: "RecvTimeout",
}

ERRORS = [
    "InvalidCapability",
    "WrongObjectType",
    "InsufficientRights",
    "WxViolation",
    "InvalidArgument",
    "Alignment",
    "SlotOccupied",
    "SlotEmpty",
    "NotEnoughMemory",
    "AlreadyMapped",
    "NotMapped",
    "MissingPageTable",
    "HasChildren",
    "Busy",
    "Cancelled",
    "Timeout",
    "IllegalOperation",
    "NotSupported",
    "RangeError",
]

# **D2-242 nhóm 9 (9B)**: `Frame` → `frozen`, `VSpace`/`PageTable` → `core` ⇒ 11 object lõi;
# **`KT-419` (`D2-269`)**: `IrqControl` (12)/`IrqHandler` (13) → `core` (đã cài) ⇒ 13 object lõi;
# **`KT-419b` (`D2-274`)**: `IOSpace` (14) → `core` (đã cài `core_io.rs`/`invoke_io.rs`) ⇒
# **14** object lõi; **`KT-726` (`D2-362`)**: `PowerControl` (16) → `core` (`SystemOff`/
# `SystemReset` đã cài ở `invoke_power.rs` + hook nền tảng) ⇒ **15** object lõi; reserved còn
# **1** (`15`: `VCpu`).
CORE_OBJECTS = [
    "Untyped",
    "SchedControl",
    "CNode",
    "Tcb",
    "SchedContext",
    "Endpoint",
    "Notification",
    "Reply",
    "VSpace",
    "PageTable",
    "Frame",
    "IrqControl",
    "IrqHandler",
    "IOSpace",
    "PowerControl",
]

CORE_IDS = {
    "Untyped": 1, "CNode": 2, "Tcb": 3, "SchedContext": 4,
    "Endpoint": 5, "Notification": 6, "Reply": 7, "SchedControl": 8,
    "VSpace": 9, "PageTable": 10, "Frame": 11, "IrqControl": 12, "IrqHandler": 13,
    "IOSpace": 14, "PowerControl": 16,
}

TCB_METHODS = [
    "Configure",
    "SetFaultEp",
    "ReadState",
    "Suspend",
    "SetPriority",
    "SetMcp",
    "SetAffinity",
    "SetSchedParams",
    "SetTimeoutEp",
    "ReadRegs",
    "WriteRegs",
    "CopyRegs",
    "Resume",
    "BindNotification",
    "UnbindNotification",
    "SetTls",
    "Exec",
]

CNODE_METHODS = ["Copy", "Mint", "Move", "Mutate", "Delete", "Revoke", "Rotate"]

# ---------------------------------------------------------------------------------------------
# **D2-264 mục 4 / KT-420b → KT-420e** — `[boot_caps]` **v3**: `boot_abi = 3`, đúng **8 trường**
# `u16` (**16 B**, align 2) trong `[boot_caps.self]` (`self_tcb`/`self_cspace`/`ns_ep`/
# `self_vspace`/`ram_untyped`/`irq_ctrl`/`pci_ecam`/`pci_mmio`), **một** profile `BOOT_CAPS`.
# Nguồn **thứ hai** để đối chiếu là `proc_abi.rs` đang chạy (kernel) — spec không được lệch khỏi mã.
#
# 17 `EP_*` **rời** bố cục boot theo PA (a) Ratchet Sunset: `[boot_caps.cspace]`/`[boot_caps.proc*]`
# và `none_proc` đã bị xoá; hằng vẫn ở `proc_abi.rs` (nhãn `// LEGACY (KT-420b)`) và được
# `tools/check-boot-abi.py` canh (`len(EP_NAMES) ≤ 17`). Bảng dưới đây là **hợp đồng giá trị**
# của 8 trường boot (đổi số ⇒ sửa spec + bảng này + `boot_caps_layout.rs` + `check-boot-abi.py`).
# ---------------------------------------------------------------------------------------------
BOOT_CAPS_SELF = {
    "self_tcb": ("TCB_SLOT_SELF", 10),
    "self_cspace": ("SLOT_CSPACE", 20),
    "ns_ep": ("NS_EP", 28),
    "self_vspace": ("SELF_VSPACE", 35),
    "ram_untyped": ("RAM_UNTYPED_SLOT", 36),
    "irq_ctrl": ("IRQ_CTRL_SLOT", 37),
    "pci_ecam": ("PCI_ECAM_SLOT", 38),
    "pci_mmio": ("PCI_MMIO_SLOT", 39),
}
BOOT_CAPS_SELF_ORDER = [
    "self_tcb",
    "self_cspace",
    "ns_ep",
    "self_vspace",
    "ram_untyped",
    "irq_ctrl",
    "pci_ecam",
    "pci_mmio",
]
BOOT_CAPS_SELF_BYTES = 2 * len(BOOT_CAPS_SELF_ORDER)
PROC_ABI = ROOT / "kernel/vifast-kbin-riscv64/src/proc_abi.rs"


def _proc_const(text: str, name: str):
    """Đọc `pub const <name>: usize|u8 = <số>;` hoặc `[usize; N] = [..];` của `proc_abi.rs`."""
    match = re.search(rf"pub const {name}\s*:\s*[^=]+=\s*([^;]+);", text)
    if not match:
        return None
    body = match.group(1).strip()
    if body.startswith("["):
        return [int(v) for v in re.findall(r"\d+", body)]
    digits = re.match(r"\d+", body)
    return int(digits.group(0)) if digits else None


# ---------------------------------------------------------------------------------------------
# **G5 (`KT-420b`) — F3 CÓ NGUỒN**: thay danh sách `errors` **chép tay** của các chữ ký VM bằng
# phép suy tập kỳ vọng **từ đường mã thật** + bảng ánh xạ ABI của chính object layer.
# **`KT-419f`** (`D2-274` mục 1) mở cùng bảo đảm cho **bốn chữ ký IO** (`Frame.{MapIo,UnmapIo}`,
# `IOSpace.{Attach,Flush}`) — nguồn là cầu `invoke_io.rs` + bảng IOVA `core_io.rs`.
#
# Nguồn (đọc bằng máy; không thấy ⇒ ĐỎ, fail-closed):
#   1. `vifast-core/src/vm/mod.rs` — `ObjError::abi_code()` (variant → mã `[error]`, `None` = lỗi
#      nội bộ) và `ObjError::to_abi_code_for_invoke()` (ánh xạ **toàn phần** qua cầu invoke:
#      `NoSlots ⇒ NotEnoughMemory 9`, lỗi `None` khác ⇒ `NotSupported 18` — F1 review W8a).
#   1b. **`KT-417l`** — động cơ thứ hai (`vm::Machine<A>`, `vm/vspace.rs`) **đã xoá**; động cơ còn
#      lại trả `KError` **thẳng** (không qua `ObjError`), nên phép chiếu F1 nằm ở **cửa ABI**:
#      `invoke_vm::vm_abi_code()` (`RangeError`/`IllegalOperation` — mã nội bộ không có trong
#      `errors` của 2 chữ ký VM — ⇒ `NotSupported` 18, đúng ánh xạ cũ `Corrupt ⇒ 18`). Máy kiểm
#      **parse chính hàm ấy** (`KError::X => KError::Y.id()`), không chép tay bảng.
#      **`KT-419f`**: cửa thứ hai `invoke_io::io_abi_code()` (danh sách trắng `allowed`, chưa có
#      cặp `KError::X ⇒ KError::Y`; parse cùng hàm để cửa IO không bị bỏ quên nếu đổi sang match).
#   2. Thân các hàm **thật** của đường dispatch (`G5_CODE_SLICE`): cap/tham số (`invoke_vm.rs`) →
#      động cơ (`vm/single.rs`, `vm/single_revoke.rs`); với IO: `invoke_io.rs` (quyền/arity/BDF/
#      chiếu mã) → `core_io.rs` (`io_attach`, `io_*_prepare/commit`, `io_space_*`). Tập lỗi = mọi
#      `ObjError::*`/`KError::*` trong các thân hàm ấy, chiếu qua bảng (1) + (1b).
# So **ba chiều**: spec `[method_signature."X.Y"].errors` ↔ tập suy từ mã ↔ bảng `[error]`.
# Thêm một nhánh trả mã **chưa khai** trong spec ⇒ ĐỎ (trước G5: xanh); đổi mã trong `abi_code()`
# mà không sửa spec ⇒ ĐỎ. Sửa/dời hàm trong lát cắt mà quên máy kiểm ⇒ ĐỎ (không bỏ im lặng).
# ---------------------------------------------------------------------------------------------
G5_CODE_FILES = (
    "kernel/vifast-core/src/vm/mod.rs",
    # KT-417e tách `vm/mod.rs` → `vm/objects.rs`; tệp vắng vẫn nhận (tìm hàm theo **tên**).
    "kernel/vifast-core/src/vm/objects.rs",
    "kernel/vifast-core/src/invoke.rs",
    # **KT-417l** (`D2-269` mục 3) — `vm/vspace.rs`/`vm/check.rs` (động cơ thứ hai) đã xoá; VM
    # của core nay ở `vm/single.rs` (map/unmap/walk) + `vm/single_revoke.rs` (PageTable.Map/
    # Unmap, teardown), còn phép chiếu mã lỗi F1 ở cửa ABI (`invoke_vm.rs`).
    "kernel/vifast-core/src/vm/single.rs",
    "kernel/vifast-core/src/vm/single_revoke.rs",
    "kernel/vifast-core/src/invoke_vm.rs",
    # **`KT-419f`** (`D2-274` mục 1 — G5 cho bốn chữ ký IO): cửa ABI (`invoke_io.rs`: quyền/arity/
    # cấp `domain`/chiếu mã) + bảng IOVA (`core_io.rs`: `io_attach`, `io_*_prepare/commit`,
    # `io_space_*`). Tên `flush` **không duy nhất** trong lá cắt (`ArchVmOps`/`IommuOps`/hàm
    # dispatch) ⇒ lát cắt ghim **tệp** bằng hậu tố `invoke_io.rs::flush` (xem `find_fn`), không
    # dựa vào thứ tự tệp.
    "kernel/vifast-core/src/invoke_io.rs",
    "kernel/vifast-core/src/core_io.rs",
)
# Lát cắt **khai báo** theo method: các hàm trên đường mã mà lỗi của chúng đi ra U-mode.
G5_CODE_SLICE = {
    "PageTable.Map": (
        # cửa ABI: quyền + tham số + cờ (trước khi vào động cơ)
        "pt_map", "map_flags", "cptr_cap",
        # động cơ: kiểm cap/cỡ/bảng → cài bảng lá → map PTE → hết slot mapping
        "vm_pt_map", "vm_install_leaf_table", "vm_map", "vm_free_mapping",
    ),
    "PageTable.Unmap": (
        "pt_unmap", "cptr_cap",
        "vm_pt_unmap", "vm_unmap",
    ),
    # **`KT-419f`** (`D2-274` mục 1) — `Frame.{MapIo,UnmapIo}` + `IOSpace.{Attach,Flush}`: cùng
    # bảo đảm F3 với hai chữ ký VM ở trên, nhưng nguồn là **cầu `invoke_io` + bảng `core_io`**.
    # Lát cắt **hẹp có chủ ý**: chỉ hàm mà lỗi của nó thoát ra U-mode qua bốn method này
    # (`require_iommu` cho `NotSupported` fail-closed; `cptr_obj` cho cap phụ;
    # `io_space_index`/`io_space_slot` cho object chết/sai loại). Không khai hàm teardown
    # (`io_teardown_*`): lỗi của chúng không đi qua đường invocation.
    "Frame.MapIo": (
        # cửa ABI: hook trước mọi kiểm (fail-closed) + quyền/arity + cap `IOSpace`
        "map_io", "require_iommu", "cptr_obj",
        # bảng IOVA: mọi phép kiểm trước hook/commit + commit sau hook
        "io_map_prepare", "io_map_commit",
    ),
    "Frame.UnmapIo": (
        "unmap_io", "require_iommu", "cptr_obj",
        "io_unmap_prepare", "io_unmap_commit",
    ),
    "IOSpace.Attach": (
        # `attach`: arity/BDF nén/`0xFFFF` ⇒ InvalidArgument → `io_attach`: 1:1 BDF (Busy) +
        # hết slot (NotEnoughMemory)
        "attach", "require_iommu", "io_attach", "io_space_index",
    ),
    "IOSpace.Flush": (
        # `flush` có ba định nghĩa trong lá cắt ⇒ ghim **tệp** (`invoke_io.rs`) để không lấy nhầm
        # `ArchVmOps::flush` của động cơ VM (tên trần, `vm/mod.rs` đứng trước trong danh sách tệp).
        "invoke_io.rs::flush", "require_iommu",
        "io_flush_prepare", "io_space_slot", "io_space_index",
    ),
}
# Ghi chú lát cắt: `vm_missing_tables` **không** khai ở đây — lỗi của nó không thoát nguyên trạng
# ra U-mode: `vm_pt_unmap` ánh xạ `AlreadyMapped ⇒ NotMapped` tại chỗ gọi (nay là `KError`, cùng
# quy tắc "tên ở vế trái `=>` là **đầu vào**, không phải đầu ra"), còn `RangeError` của nó chiếu
# thành `NotSupported` qua `vm_abi_code`. Khai nó vào lát cắt sẽ đếm một lỗi **không bao giờ
# thoát** và làm tập kỳ vọng sai — quyết định mô hình hoá **có ghi lý do**, không phải bỏ sót.
# `--code-root` chỉ dùng cho `--selftest` (mô phỏng cây mã bị đột biến); cổng dùng gốc repo.
CODE_ROOT = ROOT


class G5Error(Exception):
    """Không suy được tập lỗi từ mã (thiếu hàm/bảng) — luôn ĐỎ (fail-closed)."""


def _rust_fn_body(text: str, name: str) -> str:
    """Thân hàm Rust `fn <name>(…) { … }` — khớp ngoặc, bỏ qua chuỗi và comment dòng."""
    for match in re.finditer(rf"\bfn\s+{re.escape(name)}\s*[<(]", text):
        brace = text.find("{", match.end())
        if brace < 0:
            continue
        depth = 0
        pos = brace
        while pos < len(text):
            ch = text[pos]
            if ch == "{":
                depth += 1
            elif ch == "}":
                depth -= 1
                if depth == 0:
                    return text[brace:pos + 1]
            elif ch == '"':
                pos += 1
                while pos < len(text) and text[pos] != '"':
                    pos += 2 if text[pos] == "\\" else 1
            elif ch == "/" and pos + 1 < len(text) and text[pos + 1] == "/":
                while pos < len(text) and text[pos] != "\n":
                    pos += 1
            pos += 1
    raise G5Error(f"không thấy thân hàm `{name}` (đổi tên/dời tệp mà chưa cập nhật máy kiểm?)")


def _g5_parse_abi_table(texts) -> tuple[dict, dict, str]:
    """Đọc `abi_code()` + `to_abi_code_for_invoke()` của object layer từ các tệp core."""
    codes: dict = {}
    overrides: dict = {}
    fallback = ""
    for _rel, text in texts:
        try:
            abi_body = _rust_fn_body(text, "abi_code")
        except G5Error:
            abi_body = ""
        if abi_body:
            for variant, some, none in re.findall(
                r"ObjError::([A-Z][A-Za-z0-9_]*)\s*=>\s*(?:Some\((\d+)\)|(None))", abi_body
            ):
                codes[variant] = int(some) if some else None
        try:
            full_body = _rust_fn_body(text, "to_abi_code_for_invoke")
        except G5Error:
            full_body = ""
        if full_body:
            for variant, kname in re.findall(
                r"ObjError::([A-Z][A-Za-z0-9_]*)\s*=>\s*crate::KError::([A-Z][A-Za-z0-9_]*)\.id\(\)",
                full_body,
            ):
                overrides[variant] = kname
            fb = re.search(r"None\s*=>\s*crate::KError::([A-Z][A-Za-z0-9_]*)\.id\(\)", full_body)
            if fb:
                fallback = fb.group(1)
    if not codes or not fallback:
        raise G5Error("không parse được `ObjError::abi_code()`/`to_abi_code_for_invoke()` trong core")
    return codes, overrides, fallback

def _g5_parse_kerror_projection(
    texts, names=("vm_abi_code", "io_abi_code")
) -> dict:
    """Đọc phép chiếu F1 ở **cửa ABI** — `KError::X` ⇒ `KError::Y` của từng cửa.

    `KT-417l`: động cơ trên một cây trả `KError` **thẳng**, không qua `ObjError`, nên mã nội bộ
    (`RangeError`, `IllegalOperation` — không có trong `errors` của 2 chữ ký VM) phải được chiếu
    tại cửa ABI đúng như bảng `to_abi_code_for_invoke()` cũ chiếu `Corrupt ⇒ NotSupported`.

    **`KT-419f`** (`D2-274` mục 1): mở thành **danh sách** cửa — `vm_abi_code` (VM) + `io_abi_code`
    (IOMMU). Mỗi cửa được parse **riêng** rồi hợp nhất; cùng một `KError` nguồn mà hai cửa chiếu
    về **hai mã khác nhau** ⇒ `G5Error` (không để cửa sau ghi đè im lặng — mã lỗi ABI là không
    gian tên toàn cục). `io_abi_code` hiện chiếu bằng **danh sách trắng** (`allowed: &[KError]`,
    không phải `match`) nên regex dưới không khớp — vẫn parse để nếu ai đổi sang `match` thì mã
    chiếu được tính đúng, không rơi về "đầu ra nguyên trạng".

    Không thấy hàm ⇒ `{}` (không chiếu gì); tên mã vẫn được tính là đầu ra ⇒ ĐỎ nếu spec thiếu
    — fail-closed, không bỏ qua.
    """
    out: dict = {}
    for name in names:
        for _rel, text in texts:
            try:
                body = _rust_fn_body(text, name)
            except G5Error:
                continue
            for src, dst in re.findall(
                r"KError::([A-Z][A-Za-z0-9_]*)\s*=>\s*KError::([A-Z][A-Za-z0-9_]*)\.id\(\)", body
            ):
                if src == dst:
                    continue
                if src in out and out[src] != dst:
                    raise G5Error(
                        f"`{name}` chiếu KError::{src} ⇒ {dst} nhưng cửa khác chiếu ⇒ {out[src]}"
                    )
                out[src] = dst
    return out


def g5_expected_errors(code_root: Path = ROOT) -> dict:
    """Tập `errors` kỳ vọng của **mọi method trong `G5_CODE_SLICE`**, suy từ mã (không chép tay)."""
    texts = []
    for rel in G5_CODE_FILES:
        path = code_root / rel
        if path.is_file():
            texts.append((rel, path.read_text(encoding="utf-8")))
    if not texts:
        raise G5Error(f"không đọc được tệp nào trong {G5_CODE_FILES} (code_root={code_root})")

    def find_fn(spec: str) -> str:
        """Tìm thân hàm theo **tên**, hoặc theo `"<đuôi-tệp>::<tên>"` khi tên không duy nhất.

        `KT-419f`: `flush` có **ba** định nghĩa trong `G5_CODE_FILES` (`ArchVmOps` ở `vm/mod.rs`,
        `IommuOps` ở `core_io.rs`, hàm dispatch ở `invoke_io.rs`) — tên trần sẽ lấy nhầm hàm của
        động cơ VM. Hậu tố tệp chỉ **thu hẹp phạm vi tìm**, không miễn kiểm: không thấy ⇒ vẫn
        `G5Error` (fail-closed).
        """
        head, sep, tail = spec.partition("::")
        rel_hint = head if sep else ""
        name = tail if sep else head
        for rel, text in texts:
            if sep and not rel.endswith(rel_hint):
                continue
            try:
                return _rust_fn_body(text, name)
            except G5Error:
                continue
        raise G5Error(
            "không thấy thân hàm `%s` trong %s"
            % (spec, ", ".join(rel for rel, _ in texts))
        )

    bodies = {name: find_fn(name) for names in G5_CODE_SLICE.values() for name in names}
    codes, overrides, fallback = _g5_parse_abi_table(texts)
    kproj = _g5_parse_kerror_projection(texts)
    by_code = {num: name for num, name in enumerate(ERRORS, 1)}
    # Chiều 1: bảng ánh xạ của object layer phải trùng **mã** của spec `[error]`.
    for variant, code in sorted(codes.items()):
        if code is None:
            continue
        if by_code.get(code) != variant:
            check(False,
                  f"G5: vm/mod.rs abi_code({variant}) = {code} nhưng spec [error] {code} = "
                  f"{by_code.get(code)!r}")
    out: dict = {}
    for method, names in G5_CODE_SLICE.items():
        got = set()
        for fn in names:
            body = bodies[fn]
            # Bỏ **mẫu match** (`Err(X::Y) => …` / `X::Y => …` với `X` ∈ {`ObjError`, `KError`}):
            # tên ấy là đầu vào được *ánh xạ* tại chỗ gọi, **không** thoát ra caller (vd.
            # `Err(KError::AlreadyMapped) => return Err(KError::NotMapped)` ở `vm_pt_unmap`).
            # Giữ mọi constructor (`Err(X::Y)`, `ok_or(X::Y)`, `=> X::Y` ở vế phải).
            body = re.sub(
                r"(?:Err\(\s*)?(?:ObjError|KError)::[A-Za-z0-9_]+\s*\)?\s*=>", "", body
            )
            for kind, variant in re.findall(
                r"\b(ObjError|KError)::([A-Z][A-Za-z0-9_]*)", body
            ):
                if kind == "KError":
                    got.add(kproj.get(variant, variant))
                elif variant in overrides:
                    got.add(overrides[variant])
                elif codes.get(variant) is None:
                    got.add(fallback)
                else:
                    got.add(by_code[codes[variant]])
        if not got:
            raise G5Error(f"lát cắt `{method}` không cho tên lỗi nào — máy kiểm không còn răng")
        out[method] = got
    return out


def check_boot_caps(doc: dict, proc_abi: Path = PROC_ABI) -> None:
    """Kiểm `[boot_caps]` **v2** ↔ `proc_abi.rs` + artifact sinh (`D2-264` mục 4 / `KT-420b`).

    `proc_abi` tách tham số để `--selftest` mô phỏng được tệp vắng (F2b).
    """
    bc = doc.get("boot_caps") or {}
    check(isinstance(bc, dict) and bool(bc), "thiếu [boot_caps] (D2-264 mục 4)")
    if not isinstance(bc, dict):
        return
    # Tripwire **3 → 4**: cần trường thứ 9 lúc boot ⇒ bump `boot_abi`, không nhét trước.
    check(bc.get("boot_abi") == 3,
          f"[boot_caps].boot_abi phải = 3 (KT-420e: 8 trường, 16 B), đang {bc.get('boot_abi')!r}; "
          "thêm/bớt trường ⇒ bump boot_abi 3 → 4")
    check(bc.get("none_cspace") == 0xFFFF,
          f"[boot_caps].none_cspace phải = 0xFFFF, đang {bc.get('none_cspace')!r}")
    # Bảng cũ **phải biến mất** — còn sót = spec nói hai đằng (17 `EP_*` vẫn trong bố cục boot).
    for stale in ("none_proc", "cspace", "proc"):
        check(stale not in bc, f"[boot_caps].{stale} phải đã bị xoá ở KT-420b (boot_abi = 2)")
    self_tbl = bc.get("self") or {}
    check(set(self_tbl) == set(BOOT_CAPS_SELF_ORDER),
          f"[boot_caps.self] phải đúng {len(BOOT_CAPS_SELF_ORDER)} trường "
          f"{BOOT_CAPS_SELF_ORDER}, đang {sorted(self_tbl)}")
    # **KT-417 hardening F2b** (giữ nguyên sau KT-420b): `proc_abi.rs` là **nguồn thứ hai** của
    # hợp đồng; tệp vắng hoặc không đọc được thì KHÔNG được bỏ qua phép đối chiếu.
    try:
        code = proc_abi.read_text(encoding="utf-8")
    except OSError as exc:
        check(False, f"không đọc được {proc_abi} để đối chiếu [boot_caps] với kernel: {exc}")
        return
    if not code.strip():
        check(False, f"{proc_abi} rỗng — không đối chiếu được [boot_caps] với kernel")
        return
    for field in BOOT_CAPS_SELF_ORDER:
        const, want = BOOT_CAPS_SELF[field]
        leaf = self_tbl.get(field) or {}
        check(leaf.get("value") == want,
              f"[boot_caps.self].{field} phải = {want}, đang {leaf.get('value')!r}")
        check(str(leaf.get("source", "")).endswith("#" + const),
              f"[boot_caps.self].{field}.source phải trỏ proc_abi.rs#{const}")
        check(_proc_const(code, const) == want,
              f"proc_abi.rs {const} phải = {want}, đang {_proc_const(code, const)}")
    generated = ROOT / "lib/vifast-abi/src/generated.rs"
    if generated.exists():
        text = generated.read_text(encoding="utf-8")
        for needle in (
            "pub const BOOT_ABI: u32 = 3;",
            "pub const BOOT_CAPS_NONE_CSPACE: u16 = 0xFFFF;",
            "pub struct BootCapLayout {",
            "pub const BOOT_CAPS: BootCapLayout = BootCapLayout {",
            "// thứ tự trường là ABI, 8 × u16 = 16 B, align 2",
        ):
            check(needle in text, f"generated.rs: thiếu {needle!r} (D2-264 mục 4 / KT-420e)")
        # Bố cục **đúng 8 trường u16** theo thứ tự hợp đồng + **đúng 16 B** (tripwire kích thước
        # ở `boot_caps_layout.rs`; ở đây canh **spec sinh ra đúng** bố cục ấy, không chỉ "có struct").
        body = re.search(r"pub struct BootCapLayout \{(.*?)\n\}", text, re.S)
        fields = re.findall(r"pub ([a-z_]+): u16,", body.group(1)) if body else []
        check(fields == BOOT_CAPS_SELF_ORDER,
              f"generated.rs: BootCapLayout phải đúng trường {BOOT_CAPS_SELF_ORDER}, đang {fields}")
        check(len(fields) * 2 == BOOT_CAPS_SELF_BYTES,
              f"generated.rs: BootCapLayout phải {BOOT_CAPS_SELF_BYTES} B, đang {len(fields) * 2} B")
        # **Một** profile duy nhất: 2 profile cũ + sentinel proc phải **biến mất**.
        for gone in ("BOOT_CAPS_TEST", "BOOT_CAPS_PRODUCT", "BOOT_CAPS_NONE_PROC"):
            check(gone not in text, f"generated.rs: {gone} phải đã bị xoá (một profile duy nhất)")

fails = []


def check(cond, msg):
    if not cond:
        fails.append(msg)


def selftest() -> int:
    """Ca dương (spec thật xanh) + ca âm (đột biến ⇒ đỏ **đúng lý do**) — KT-345a/D2-242."""
    import shutil
    import subprocess
    import tempfile

    base = ROOT / "spec/abi.toml"
    try:
        text = base.read_text(encoding="utf-8")
    except FileNotFoundError:
        print(f"not ok 1 - không có {base}")
        return 1
    tmp = Path(tempfile.mkdtemp(prefix="kt-abi-st."))
    cases: list[tuple[str, bool, str]] = []
    me = str(Path(__file__).resolve())

    def run(path: Path, proc_abi: Path | None = None,
            code_root: Path | None = None) -> tuple[int, str]:
        argv = [sys.executable, me, "--file", str(path)]
        if proc_abi is not None:
            argv += ["--proc-abi", str(proc_abi)]
        if code_root is not None:
            argv += ["--code-root", str(code_root)]
        proc = subprocess.run(argv, capture_output=True, text=True)
        return proc.returncode, proc.stdout + proc.stderr

    rc, out = run(base)
    cases.append(("dương: spec/abi.toml thật xanh", rc == 0, out[:300]))

    def mutate(name: str, old: str, new: str, want: str) -> None:
        if old not in text:
            cases.append((name, False, f"không đột biến được (không thấy {old!r})"))
            return
        path = tmp / f"{abs(hash(name))}.toml"
        path.write_text(text.replace(old, new, 1), encoding="utf-8")
        rc, out = run(path)
        cases.append((name, rc == 1 and want in out,
                      f"muốn rc=1 + {want!r}, nhận rc={rc}: {out[:300]}"))

    mutate(
        "âm: Tcb.Configure.errors thiếu 'Busy' ⇒ đỏ",
        '"InvalidArgument", "Busy"]',
        '"InvalidArgument"]',
        "Tcb.Configure.errors",
    )
    mutate(
        "âm: ipc_buffer.extra_caps_offset 560→564 ⇒ đỏ",
        "extra_caps_offset = 560",
        "extra_caps_offset = 564",
        "extra_caps_offset phải",
    )
    mutate(
        "âm: x86_64 return_message_info r13→r11 ⇒ đỏ (7C-r13)",
        'return_message_info = "r13"',
        'return_message_info = "r11"',
        "return_message_info phải = 'r13'",
    )
    mutate(
        "âm: Frame stability frozen→reserved ⇒ đỏ (9B)",
        'Frame = { id = 11, stability = "frozen"',
        'Frame = { id = 11, stability = "reserved"',
        "Frame.stability",
    )
    mutate(
        "âm: DebugGetInfo return_channel đổi vai trò value ⇒ đỏ (8C)",
        'return_channel = { value = "abi_version"',
        'return_channel = { value = "min_compat"',
        "return_channel",
    )
    mutate(
        "âm: object_size aarch64 trỏ alias khác ⇒ đỏ (8C)",
        'aarch64 = { same_as = "model" }',
        'aarch64 = { same_as = "riscv64" }',
        "same_as phải = 'model'",
    )
    mutate(
        "âm: x86_64 clobbered mất r13 ⇒ đỏ (7C-r13)",
        'clobbered = ["rax", "rdx", "r13", "r10", "r8", "r9", "r12"]',
        'clobbered = ["rax", "rdx", "r10", "r8", "r9", "r12"]',
        "clobbered phải",
    )
    mutate(
        "âm: [boot_caps].boot_abi 3→4 ⇒ đỏ (KT-420e tripwire 3 → 4)",
        "boot_abi = 3\nnone_cspace = 0xFFFF",
        "boot_abi = 4\nnone_cspace = 0xFFFF",
        "[boot_caps].boot_abi",
    )
    mutate(
        "âm: [boot_caps.self].self_cspace 20→21 ⇒ đỏ (KT-420b)",
        "self_cspace = { value = 20,",
        "self_cspace = { value = 21,",
        ".self].self_cspace",
    )
    mutate(
        "âm: bỏ trường [boot_caps.self].ns_ep ⇒ đỏ (đúng 8 trường)",
        'ns_ep = { value = 28, source = "kernel/vifast-kbin-riscv64/src/proc_abi.rs#NS_EP" }\n',
        "",
        "[boot_caps.self] phải đúng",
    )
    mutate(
        "âm: [boot_caps.self].pci_mmio 39→40 ⇒ đỏ (KT-420e ô 35..39)",
        "pci_mmio = { value = 39,",
        "pci_mmio = { value = 40,",
        ".self].pci_mmio",
    )
    # **D2-389/KT-856** — mở 16 `RecvTimeout` từ dải reserved và canh **chiều ngược**:
    # thiếu 16, đổi 16 thành 17 `WaitTimeout`, đổi chữ ký 16, hoặc reserved lùi về 16 đều ĐỎ.
    mutate(
        "âm: bỏ syscall 16 RecvTimeout ⇒ đỏ (D2-389/KT-856)",
        '16 = { name = "RecvTimeout"',
        '# 16 = { name = "RecvTimeout"',
        "syscall phải là 0..16",
    )
    mutate(
        "âm: syscall 16 đổi thành WaitTimeout ⇒ đỏ (D2-389: 17 chưa mở)",
        '16 = { name = "RecvTimeout"',
        '16 = { name = "WaitTimeout"',
        "syscall 16 phải tên RecvTimeout",
    )
    mutate(
        "âm: RecvTimeout đổi chữ ký args ⇒ đỏ (D2-389/KT-856)",
        'args = "cap, reply_cptr?, timeout_ns"',
        'args = "cap, reply_cptr?"',
        "RecvTimeout.args",
    )
    mutate(
        "âm: [syscall_reserved] lùi về 16 khi 16 đã cấp ⇒ đỏ (D2-389)",
        "[syscall_reserved]\nfrom = 17",
        "[syscall_reserved]\nfrom = 16",
        "dải reserved phải 17..31",
    )

    # --- **KT-417 hardening**: case âm cho F2a/F2b/F5 -----------------------------
    # F2a — `gen.py` phải **TỪ CHỐI** khoá lạ trong `[boot_caps*]`; trước bản vá nó bỏ im
    # lặng (khoá không vào `generated.rs`, không lỗi) ⇒ gõ sai tên trường vẫn xanh. Cây chép
    # đủ 3 tệp để "thêm một khoá lạ" là **khác biệt duy nhất** so với bản đang commit.
    gen_py = ROOT / "tools/vifast-gen/gen.py"
    gen_root = tmp / "gen"
    (gen_root / "spec").mkdir(parents=True)
    (gen_root / "lib/vifast-abi/src").mkdir(parents=True)
    (gen_root / "docs").mkdir(parents=True)
    shutil.copy2(base, gen_root / "spec/abi.toml")
    shutil.copy2(ROOT / "lib/vifast-abi/src/generated.rs",
                 gen_root / "lib/vifast-abi/src/generated.rs")
    shutil.copy2(ROOT / "docs/abi.md", gen_root / "docs/abi.md")

    def run_gen(spec_text: str) -> tuple[int, str]:
        (gen_root / "spec/abi.toml").write_text(spec_text, encoding="utf-8")
        proc = subprocess.run([sys.executable, str(gen_py), "--check", "--root", str(gen_root)],
                              capture_output=True, text=True)
        return proc.returncode, proc.stdout + proc.stderr

    rc, out = run_gen(text)
    cases.append(("dương: vifast-gen --check trên cây chép = PASS (đối chứng F2a)",
                  rc == 0, out[:300]))

    def mutate_gen(name: str, old: str, new: str, want: str = "khoá lạ") -> None:
        if old not in text:
            cases.append((name, False, f"không đột biến được (không thấy {old!r})"))
            return
        rc, out = run_gen(text.replace(old, new, 1))
        cases.append((name, rc == 1 and want in out,
                      f"muốn rc=1 + {want!r}, nhận rc={rc}: {out[:300]}"))

    mutate_gen(
        "âm F2a: khoá lạ trong [boot_caps] ⇒ gen TỪ CHỐI (không bỏ im lặng)",
        "boot_abi = 3\n",
        "boot_abi = 3\nboot_abii = 3\n",
    )
    mutate_gen(
        "âm F2a: khoá lạ trong [boot_caps.self] ⇒ gen TỪ CHỐI",
        "self_tcb = { value = 10,",
        'self_tcbx = { value = 10, source = "x" }\nself_tcb = { value = 10,',
    )
    mutate_gen(
        "âm F2a: thiếu trường [boot_caps.self].ns_ep ⇒ gen TỪ CHỐI (đúng 8 trường)",
        'ns_ep = { value = 28, source = "kernel/vifast-kbin-riscv64/src/proc_abi.rs#NS_EP" }\n',
        "",
        "phải là { value, source }",
    )
    mutate_gen(
        "âm KT-420e: [boot_caps].boot_abi 3→4 ⇒ gen TỪ CHỐI (chưa bump)",
        "boot_abi = 3\n",
        "boot_abi = 4\n",
        "boot_abi phải = 3",
    )

    # F2b — `proc_abi.rs` là **nguồn thứ hai**; vắng tệp thì phép đối chiếu KHÔNG được bỏ qua.
    rc, out = run(base, tmp / "selftest-khong-co-proc_abi.rs")
    cases.append((
        "âm F2b: proc_abi.rs vắng ⇒ abi-check ĐỎ (không bỏ qua đối chiếu)",
        rc == 1 and "proc_abi" in out,
        f"muốn rc=1 + nhắc proc_abi, nhận rc={rc}: {out[:300]}",
    ))

    # F5 — `Tcb.Exec` **ĐÃ CÀI ở `KT-420c`** (`D2-269` Q2): canh chiều **ngược** — method đã cài
    # thì **cấm** quay lại `unsupported = true` và **cấm** còn `install_at` (một method đã cài mà
    # vẫn khai mốc "sẽ cài" là spec tự mâu thuẫn, khuôn `PageTable` của `KT-417d`). Trước bản vá
    # danh sách chỉ có 3 object VM nên Exec rơi khỏi lưới.
    mutate(
        "âm F5: Tcb.Exec quay lại unsupported = true ⇒ đỏ",
        '16 = { name = "Exec", note = "ĐÃ CÀI ở `KT-420c`',
        '16 = { name = "Exec", unsupported = true, note = "ĐÃ CÀI ở `KT-420c`',
        "Tcb.Exec",
    )
    mutate(
        "âm F5: Tcb.Exec còn install_at ⇒ đỏ",
        '16 = { name = "Exec", note = "ĐÃ CÀI ở `KT-420c`',
        '16 = { name = "Exec", install_at = "KT-420c", note = "ĐÃ CÀI ở `KT-420c`',
        "Tcb.Exec",
    )
    # F5b (`KT-420c`, `D2-269` Q4) — ba mã lỗi mới **phải** nằm trong `errors` của chữ ký: rơi
    # một mã là U-mode nhận mã ngoài hợp đồng (G5-style). Xoá `WxViolation` ⇒ ĐỎ.
    mutate(
        "âm F5b: Tcb.Exec.errors mất WxViolation ⇒ đỏ",
        'errors = ["InvalidCapability", "WrongObjectType", "InsufficientRights", "InvalidArgument", "WxViolation", "NotEnoughMemory", "AlreadyMapped", "NotSupported"]',
        'errors = ["InvalidCapability", "WrongObjectType", "InsufficientRights", "InvalidArgument", "NotEnoughMemory", "AlreadyMapped", "NotSupported"]',
        "Tcb.Exec.errors",
    )

    # F5c (`KT-419c`, `D2-269` Q3/Q4) — `IrqControl.GetMsi` **ĐÃ CÀI**: canh chiều ngược như
    # `Tcb.Exec` (cấm quay lại `unsupported`/`install_at`) + pin **chính xác** 6 mã `errors`
    # (thiếu `Busy` 14 ⇒ mất hợp đồng "trùng vector/BDF ⇒ Busy"; thừa `WxViolation`/
    # `NotEnoughMemory` ⇒ spec hứa điều `GetMsi` không làm — nó KHÔNG cấp bộ nhớ).
    mutate(
        "âm F5c: IrqControl.GetMsi quay lại unsupported = true ⇒ đỏ",
        '1 = { name = "GetMsi" }',
        '1 = { name = "GetMsi", unsupported = true }',
        "IrqControl.GetMsi ĐÃ CÀI",
    )
    mutate(
        "âm F5c: IrqControl.GetMsi còn install_at ⇒ đỏ",
        '1 = { name = "GetMsi" }',
        '1 = { name = "GetMsi", install_at = "KT-419c" }',
        "IrqControl.GetMsi ĐÃ CÀI",
    )
    mutate(
        "âm F5c: IrqControl.GetMsi.errors mất Busy ⇒ đỏ",
        '"InvalidArgument", "Busy", "NotSupported"]\n\n[method_signature."IrqHandler.SetNotification"]',
        '"InvalidArgument", "NotSupported"]\n\n[method_signature."IrqHandler.SetNotification"]',
        "IrqControl.GetMsi.errors",
    )

    # F5d (`KT-420e`, `D2-274` Q4) — `Frame.GetAddress` **ĐÃ CÀI**: cấm quay lại
    # `unsupported`/`install_at` + pin **chính xác** 4 mã (thiếu `NotSupported` ⇒ rơi hợp đồng
    # chiếu lỗi nội bộ; thiếu `InsufficientRights` ⇒ spec hứa đọc PA không cần quyền).
    mutate(
        "âm F5d: Frame.GetAddress quay lại unsupported = true ⇒ đỏ",
        '2 = { name = "GetAddress" }',
        '2 = { name = "GetAddress", unsupported = true }',
        "Frame.GetAddress ĐÃ CÀI",
    )
    mutate(
        "âm F5d: Frame.GetAddress.errors mất NotSupported ⇒ đỏ",
        'errors = ["InvalidCapability", "WrongObjectType", "InsufficientRights", "NotSupported"]',
        'errors = ["InvalidCapability", "WrongObjectType", "InsufficientRights"]',
        "Frame.GetAddress.errors",
    )

    # F6 — 13 chữ ký mới phải khai `errors=[...]` (tập con khác rỗng của 19 mã). Ba ca âm:
    # (i) xoá hẳn `errors` của một chữ ký; (ii) mã lạ trong `errors`; (iii) `errors = []`.
    mutate(
        "âm F6: CNode.Mutate mất errors ⇒ đỏ",
        'errors = ["InvalidCapability", "InsufficientRights", "InvalidArgument", "SlotEmpty"]',
        "# ca am F6: da bo errors",
        "F6: CNode.Mutate.errors",
    )
    mutate(
        "âm F6: PageTable.Map.errors có mã lạ ⇒ đỏ",
        # **`KT-419b`** — dùng **cả dòng** `errors` của `PageTable.Map` (có `WxViolation`) làm
        # chuỗi đột biến: chuỗi ngắn `"AlreadyMapped", "Busy", "NotSupported"]` nay xuất hiện
        # **hai** lần (thêm `Frame.MapIo`) nên `replace(..., 1)` sẽ đột biến nhầm chữ ký.
        '"WxViolation", "Alignment", "InvalidArgument", "NotEnoughMemory", "AlreadyMapped", "Busy", "NotSupported"]',
        '"WxViolation", "Alignment", "InvalidArgument", "NotEnoughMemory", "AlreadyMapped", "Busy", "NotSupported", "KhongCoMaNay"]',
        "F6: PageTable.Map.errors có mã lạ",
    )
    mutate(
        "âm KT-417d: PageTable.Map quay lại unsupported ⇒ đỏ",
        'PageTable = { id = 10, stability = "core", method = { 0 = { name = "Map" }',
        'PageTable = { id = 10, stability = "core", method = { 0 = { name = "Map", unsupported = true }',
        "PageTable.Map ĐÃ CÀI",
    )
    mutate(
        "âm KT-419: IrqControl.GetLine quay lại unsupported ⇒ đỏ",
        'IrqControl = { id = 12, stability = "core", method = { 0 = { name = "GetLine" }',
        'IrqControl = { id = 12, stability = "core", method = { 0 = { name = "GetLine", unsupported = true }',
        "IrqControl.GetLine ĐÃ CÀI",
    )
    mutate(
        "âm F6: IrqHandler.Ack.errors rỗng ⇒ đỏ",
        'errors = ["InvalidCapability", "WrongObjectType", "InsufficientRights", "IllegalOperation"]\n\n[method_signature."IrqHandler.Clear"]',
        'errors = []\n\n[method_signature."IrqHandler.Clear"]',
        "F6: IrqHandler.Ack.errors phải là danh sách khác rỗng",
    )
    # F3 — pin chính xác tập `errors` của 2 chữ ký VM: **thiếu** mã có thật lẫn **thừa** mã đều
    # phải ĐỎ (trước bản vá, cả hai đều xanh vì bất biến chỉ là "tập con khác rỗng").
    mutate(
        "âm F3: PageTable.Unmap.errors thiếu MissingPageTable ⇒ đỏ",
        '"Alignment", "MissingPageTable", "NotMapped"',
        '"Alignment", "NotMapped"',
        "G5: PageTable.Unmap.errors",
    )
    mutate(
        "âm F3: PageTable.Map.errors thiếu NotSupported ⇒ đỏ",
        '"WxViolation", "Alignment", "InvalidArgument", "NotEnoughMemory", "AlreadyMapped", "Busy", "NotSupported"]',
        '"WxViolation", "Alignment", "InvalidArgument", "NotEnoughMemory", "AlreadyMapped", "Busy"]',
        "G5: PageTable.Map.errors",
    )
    mutate(
        "âm F3: PageTable.Unmap.errors thừa Busy ⇒ đỏ",
        '"MissingPageTable", "NotMapped", "NotEnoughMemory", "NotSupported"]',
        '"MissingPageTable", "NotMapped", "NotEnoughMemory", "NotSupported", "Busy"]',
        "G5: PageTable.Unmap.errors",
    )

    # --- **G5 (`KT-420b`)** — ca âm phải đột biến **MÃ** (không phải spec): chép 3 tệp core vào
    # cây tạm, đột biến đúng một chỗ, chạy `--code-root` ⇒ phải ĐỎ. Đây là bằng chứng "F3 giờ có
    # nguồn": máy kiểm đọc đường mã thật, không đọc danh sách chép tay.
    def code_case(name: str, rel: str, old: str, new: str, want: str) -> None:
        case_root = tmp / f"code-{abs(hash(name))}"
        for rel_path in G5_CODE_FILES:
            src = ROOT / rel_path
            if not src.is_file():
                continue
            dst = case_root / rel_path
            dst.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(src, dst)
        path = case_root / rel
        if not path.is_file():
            cases.append((name, False, f"thiếu {rel} trong cây chép"))
            return
        body = path.read_text(encoding="utf-8")
        if old not in body:
            cases.append((name, False, f"không đột biến được (không thấy {old!r})"))
            return
        path.write_text(body.replace(old, new), encoding="utf-8")
        rc, out = run(base, code_root=case_root)
        cases.append((name, rc == 1 and want in out,
                      f"muốn rc=1 + {want!r}, nhận rc={rc}: {out[:300]}"))

    code_case(
        "âm G5: abi_code(Busy) 14→15 trong mã ⇒ abi-check ĐỎ (spec ↔ mã lệch)",
        "kernel/vifast-core/src/vm/mod.rs",
        "ObjError::Busy => Some(14)",
        "ObjError::Busy => Some(15)",
        "G5: vm/mod.rs abi_code(Busy)",
    )
    # **KT-417l** (`D2-269` mục 3) — động cơ thứ hai (`vm/vspace.rs`) đã xoá: 3 ca âm dưới đây
    # đột biến đúng **tệp/hàm còn sống** của động cơ trên một cây (`vm/single_revoke.rs`,
    # `vm/single.rs`, `invoke_vm.rs`). Tên ca giữ nguyên **ý nghĩa** (thiếu mã ⇒ ĐỎ; đổi tên hàm
    # ⇒ ĐỎ fail-closed; tệp vắng ⇒ ĐỎ fail-closed).
    code_case(
        "âm G5: bỏ nhánh MissingPageTable khỏi vm_pt_unmap ⇒ ĐỎ (spec thừa mã)",
        "kernel/vifast-core/src/vm/single_revoke.rs",
        "return Err(KError::MissingPageTable);",
        "return Err(KError::NotMapped);",
        "G5: PageTable.Unmap.errors",
    )
    code_case(
        "âm G5: đổi tên vm_pt_map trong mã ⇒ ĐỎ (fail-closed, không bỏ qua)",
        "kernel/vifast-core/src/vm/single_revoke.rs",
        "pub fn vm_pt_map(",
        "pub fn vm_pt_map_v2(",
        "G5: không suy được tập errors từ mã",
    )

    # **`KT-419f`** (`D2-274` mục 1) — G5 phủ **bốn chữ ký IO**: ca âm đột biến **mã thật** của
    # đường `invoke_io`/`core_io` (không phải spec) ⇒ chứng minh F3 cho `Frame.{MapIo,UnmapIo}`/
    # `IOSpace.{Attach,Flush}` **có nguồn**, không chỉ là danh sách chép tay. Trước bản vá, bốn
    # chữ ký này chỉ có F6 ("tập con khác rỗng") canh — thêm một nhánh trả mã lạ vẫn xanh.
    code_case(
        # `Busy` **giữ nguyên** ở nhánh "gọi lần hai" ⇒ chỉ ca 1:1 BDF bị đột biến: tập suy ra
        # **thừa** `HasChildren`, đúng loại sai mà G5 phải bắt (`errors` phải ĐÚNG tập).
        "âm G5: IOSpace.Attach trả HasChildren thay Busy khi trùng BDF ⇒ ĐỎ",
        "kernel/vifast-core/src/core_io.rs",
        """                if e.alive() && e.bdf == bdf {
                    return Err(KError::Busy);
                }""",
        """                if e.alive() && e.bdf == bdf {
                    return Err(KError::HasChildren);
                }""",
        "G5: IOSpace.Attach.errors",
    )
    code_case(
        # `Flush` đổi `Alignment` 6 → `Busy` 14 (nhánh căn 4 KiB của dải): spec **thiếu** một mã
        # thật + **thừa** một mã core không trả ⇒ hai chiều đều phải ĐỎ.
        "âm G5: IOSpace.Flush đổi Alignment→Busy trong mã ⇒ ĐỎ",
        "kernel/vifast-core/src/core_io.rs",
        """        if iova & (IO_MIN_ALIGN - 1) != 0 || len & (IO_MIN_ALIGN - 1) != 0 {
            return Err(KError::Alignment);
        }
        if len == 0 || iova.checked_add(len).is_none() {""",
        """        if iova & (IO_MIN_ALIGN - 1) != 0 || len & (IO_MIN_ALIGN - 1) != 0 {
            return Err(KError::Busy);
        }
        if len == 0 || iova.checked_add(len).is_none() {""",
        "G5: IOSpace.Flush.errors",
    )

    def code_missing_case(name: str, rel: str, want: str) -> None:
        """Cây mã **thiếu hẳn** một tệp trong `G5_CODE_FILES` ⇒ ĐỎ (fail-closed, không bỏ qua)."""
        case_root = tmp / f"code-miss-{abs(hash(name))}"
        for rel_path in G5_CODE_FILES:
            if rel_path == rel:
                continue
            src = ROOT / rel_path
            if not src.is_file():
                continue
            dst = case_root / rel_path
            dst.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(src, dst)
        rc, out = run(base, code_root=case_root)
        cases.append((name, rc == 1 and want in out,
                      f"muốn rc=1 + {want!r}, nhận rc={rc}: {out[:300]}"))

    code_missing_case(
        "âm G5: thiếu tệp vm/single.rs trong cây mã ⇒ ĐỎ (fail-closed)",
        "kernel/vifast-core/src/vm/single.rs",
        "G5: không suy được tập errors từ mã",
    )

    shutil.rmtree(tmp, ignore_errors=True)

    print("TAP version 13")
    print(f"1..{len(cases)}")
    bad = 0
    for i, (name, ok, detail) in enumerate(cases, 1):
        if ok:
            print(f"ok {i} - {name}")
        elif detail:
            print(f"not ok {i} - {name} ({detail})")
        else:
            print(f"not ok {i} - {name}")
        bad += 0 if ok else 1
    if len(cases) != SELFTEST_CASES_EXPECTED:
        print(
            f"# selftest: FAIL — {len(cases)} ca, kỳ vọng {SELFTEST_CASES_EXPECTED} "
            "(fail-closed; sửa SELFTEST_CASES_EXPECTED nếu thêm/bớt ca có chủ ý)"
        )
        return 1
    if bad:
        print(f"# selftest: {bad}/{len(cases)} ca sai kỳ vọng")
        return 1
    print(f"# selftest: {len(cases)}/{len(cases)} ca đúng như kỳ vọng "
          f"(dương: spec thật + gen đối chứng; còn lại là âm)")
    return 0


def main():
    global CODE_ROOT
    path = "spec/abi.toml"
    proc_abi = PROC_ABI
    args = sys.argv[1:]
    if args == ["--selftest"]:
        return selftest()
    while args:
        flag = args.pop(0)
        if flag == "--file" and args:
            path = args.pop(0)
        elif flag == "--proc-abi" and args:
            # Chỉ dùng cho `--selftest` (mô phỏng `proc_abi.rs` vắng — F2b); cổng không truyền cờ này.
            proc_abi = Path(args.pop(0))
        elif flag == "--code-root" and args:
            # Chỉ dùng cho `--selftest` (G5: mô phỏng cây mã core bị đột biến); cổng dùng gốc repo.
            CODE_ROOT = Path(args.pop(0)).resolve()
        else:
            print(f"abi-check: đối số lạ {flag!r} "
                  "(dùng --file | --proc-abi | --code-root | --selftest)")
            return 2

    try:
        with open(path, "rb") as fh:
            raw = fh.read()
    except FileNotFoundError:
        print(f"abi-check: KHÔNG có {path}")
        return 1

    try:
        import tomllib
    except ModuleNotFoundError:
        print("abi-check: cần Python ≥3.11 (tomllib)")
        return 2

    try:
        doc = tomllib.loads(raw.decode("utf-8"))
    except Exception as exc:  # noqa: BLE001 - muốn in mọi lỗi parse
        print(f"abi-check: TOML không parse được: {exc}")
        return 1

    check(raw.startswith(b"#"), "thiếu header comment (SPDX) ở dòng 1")
    check(SPDX.encode() in raw, "thiếu dòng SPDX-License-Identifier")

    # --- version -------------------------------------------------------
    check(doc.get("status") in ("REVIEW", "APPROVED"),
          "status phải REVIEW (chưa duyệt) hoặc APPROVED (đã duyệt, D2-22)")
    check(isinstance(doc.get("golden"), str) and doc["golden"], "thiếu golden file (D2-15)")
    check(doc.get("abi_version") == 1, "abi_version phải = 1")
    check(doc.get("min_compat") == 1, "min_compat phải = 1")
    frozen = doc.get("frozen", {})
    check(frozen.get("id_reuse") == "never", "thiếu luật ID không tái dùng")
    for key in ("wire_syscalls", "message_layout", "error_table", "object_layout"):
        check(frozen.get(key) is True, f"frozen.{key} phải true (5 thứ đóng băng, D2-15)")

    # --- syscall 0..16 (D2-389 mở 16 RecvTimeout), dải 17..31 reserved ---------------------------
    sc = {int(k): v for k, v in doc.get("syscall", {}).items()}
    check(set(sc.keys()) == set(SYSCALLS.keys()), f"syscall phải là 0..16, đang có {sorted(sc)}")
    for num, name in SYSCALLS.items():
        got = sc.get(num, {})
        got_name = got.get("name") if isinstance(got, dict) else got
        check(str(got_name) == name, f"syscall {num} phải tên {name}, đang {got_name!r}")
    res = doc.get("syscall_reserved", {})
    check(res.get("from") == 17 and res.get("to") == 31,
          "dải reserved phải 17..31 (16 đã cấp cho RecvTimeout, D2-389)")
    # **D2-389/KT-856** — RecvTimeout có chữ ký riêng (3 tham số; timeout ở thanh ghi thứ ba)
    # và **không** được đổi chữ ký Recv (3)/WaitAddr (9) cũ; 17 `WaitTimeout` chưa mở.
    rt = sc.get(16) if isinstance(sc.get(16), dict) else {}
    check(rt.get("args") == "cap, reply_cptr?, timeout_ns",
          "syscall 16 RecvTimeout.args phải 'cap, reply_cptr?, timeout_ns' (D2-389/KT-856), "
          f"đang {rt.get('args')!r}")
    check(rt.get("ret") == "error, value, MessageInfo, MR*, cap*",
          "syscall 16 RecvTimeout.ret phải đúng khuôn Recv (D2-389/KT-856), "
          f"đang {rt.get('ret')!r}")
    for num, want_args, what in (
        (3, "cap, reply_cptr?", "Recv"),
        (9, "mrs: addr, expected", "WaitAddr"),
    ):
        old = sc.get(num) if isinstance(sc.get(num), dict) else {}
        check(old.get("args") == want_args,
              f"syscall {num} {what}.args phải giữ nguyên {want_args!r} "
              f"(D2-389: không đổi Recv/Wait cũ), đang {old.get('args')!r}")

    # --- 19 mã lỗi ----------------------------------------------------
    err = doc.get("error", {})
    names = [v.get("name") if isinstance(v, dict) else v for _, v in sorted(err.items(), key=lambda kv: int(kv[0]))]
    check(names == ERRORS, f"19 mã lỗi phải đúng thứ tự QD §4; đang {names}")
    check(len(err) == 19, f"phải có đúng 19 mã lỗi, đang {len(err)}")
    reserved = doc.get("syscall_reserved", {})
    objs_reserved = doc.get("object_reserved", {})
    check(objs_reserved.get("from") == 17 and objs_reserved.get("to") == 31,
          "object reserved phải 17..31 (D2-32: 9..16 đã cấp tên)")
    dbg = doc.get("debug_info", {})
    tr = doc.get("trace", {})
    check(tr.get("record_bytes") == 32, "trace.record_bytes phải = 32 (D2-40)")
    check(tr.get("endianness") == "little", "trace phải little-endian (D2-40)")
    fields = tr.get("fields", [])
    want = [("t_ns", 0, 8), ("hart", 8, 2), ("kind", 10, 2), ("tcb", 12, 4), ("a", 16, 8), ("b", 24, 8)]
    got = [(f.get("name"), f.get("offset"), f.get("bytes")) for f in fields]
    check(got == want, f"trace.fields sai offset/bytes: {got}")
    kinds = tr.get("kind", {})
    check([kinds.get(str(i)) for i in range(1, 8)] == ["syscall","ipc","sched","fault","store","run","idle"],
          "trace.kind phải 1..7 đúng tên (D2-40)")
    hdr = tr.get("header", {})
    check(hdr.get("magic") == "VFT1" and hdr.get("version") == 1, "trace.header magic/version sai (D2-40)")

    check(dbg.get("number") == 15, "DebugGetInfo phải là syscall 15 (D2-29)")

    # --- **D2-242 nhóm 2 (2C)**: vùng IPC buffer đóng băng (extra caps) ---
    ipc = doc.get("ipc_buffer") or {}
    for key, want in (
        ("bytes", 4096),
        ("align", 16),
        ("mr_offset", 80),
        ("mr_words", 60),
        ("extra_caps_offset", 560),
        ("extra_caps_max", 4),
        ("extra_caps_dst_offset", 600),
        ("configure_offset", 608),
    ):
        check(ipc.get(key) == want,
              f"[ipc_buffer].{key} phải = {want} (D2-242 nhóm 2), đang {ipc.get(key)!r}")
    check(ipc.get("configure_offset_status") == "[TK]",
          "[ipc_buffer].configure_offset phải giữ [TK] — CHƯA đóng băng (D2-242 nhóm 2)")

    # --- **D2-242 nhóm 3 (3.1A + 3.2A)**: kênh lỗi Configure + luật ô 0 CSpace ---
    cs = doc.get("cspace") or {}
    check(cs.get("slot0") == "CS_SELF", "[cspace].slot0 phải = 'CS_SELF' (D2-242 nhóm 3)")
    check(cs.get("cptr_zero") == "absent", "[cspace].cptr_zero phải = 'absent' (D2-242 nhóm 3)")
    check(cs.get("vspace_zero") == "clear",
          "[cspace].vspace_zero phải = 'clear' (KT-325: vspace? = 0 ⇒ xoá)")
    cfg = (doc.get("method_signature") or {}).get("Tcb.Configure") or {}
    check(cfg.get("errors") == [
        "InvalidCapability", "WrongObjectType", "InsufficientRights", "InvalidArgument", "Busy"
    ], f"Tcb.Configure.errors phải đúng 5 mã D2-242 nhóm 3, đang {cfg.get('errors')!r}")

    # --- **D2-242 nhóm 8 (8C)**: object_size = MỘT model + 3 alias bằng nhau ---
    osz = doc.get("object_size") or {}
    model = osz.get("model") or {}
    check(isinstance(model, dict) and bool(model),
          "[object_size].model phải là bộ cỡ object (D2-242 nhóm 8)")
    arches = ("riscv64", "aarch64", "x86_64")
    for arch in arches:
        alias = osz.get(arch) or {}
        check(set(alias) == {"same_as"},
              f"[object_size].{arch} phải là alias `same_as` (D2-242 nhóm 8), đang {sorted(alias)}")
        check(alias.get("same_as") == "model",
              f"[object_size].{arch}.same_as phải = 'model', đang {alias.get('same_as')!r}")
    resolved = {}
    for arch in arches:
        entry = osz.get(arch) or {}
        resolved[arch] = model if entry.get("same_as") == "model" else osz.get(entry.get("same_as"))
    check(resolved.get("riscv64") == model and resolved.get("aarch64") == model
          and resolved.get("x86_64") == model,
          "ba arch phải cùng một bộ cỡ `model` (D2-242 nhóm 8)")

    # --- KT-05 bước 0: chữ ký method trong spec, stable-draft (D2-33/D2-35)
    sig = doc.get("method_signature") or {}
    check(sig.get("stability") == "stable-draft",
          "thiếu [method_signature].stability = 'stable-draft' (KT-05 bước 0)")
    # KT-67b: **không** pin số viết tay (pin 13 cũ đã lỗi thời khi spec mở theo D2-99).
    # Số kỳ vọng **suy ra** từ spec: mọi khoá `[method_signature."X.Y"]` phải là một entry có
    # `params` (đúng quy ước D2-33); so **tập** để bắt cả entry thiếu `params` lẫn entry lạ.
    sig_keys = sorted(k for k in sig if isinstance(k, str) and "." in k)
    methods = {k: v for k, v in sig.items() if isinstance(v, dict) and "params" in v}
    check(sorted(methods) == sig_keys,
          "mọi [method_signature.\"X.Y\"] phải có `params` (spec có "
          f"{len(sig_keys)} khoá, thấy {len(methods)} chữ ký)")
    # Nguồn thứ hai (cùng pipeline): số phần tử của `METHOD_SIGNATURES` do `vifast-gen` sinh.
    # Gen-check so **byte**; đây so **số lượng** để máy kiểm ABI tự đứng một mình vẫn có răng.
    generated = (ROOT / "lib/vifast-abi/src/generated.rs")
    if generated.exists():
        text = generated.read_text(encoding="utf-8")
        marker = "METHOD_SIGNATURES:"
        line = next((ln for ln in text.splitlines() if marker in ln), "")
        count = ""
        for part in line.split(";"):
            digits = "".join(ch for ch in part if ch.isdigit())
            if digits:
                count = digits
        check(count != "" and int(count) == len(sig_keys),
              f"generated.rs phải có đúng {len(sig_keys)} chữ ký (METHOD_SIGNATURES), đang {count or '?'}")
    # --- **Q4 F6 (D2-262)** — 17 chữ ký mới phải khai `errors=[...]` tường minh ---------
    # Trước bản vá, `check_abi.py` chỉ pin tay `Tcb.Configure.errors`; 13 chữ ký của
    # `D2-261 nhóm 2/4/6` (`spec/abi.toml` `[method_signature]`) **thiếu hẳn** bảng lỗi mà cõng
    # vẫn xanh — đúng lỗ hổng F6. Bất biến: mỗi tên trong danh sách **pin 17** phải có `errors`
    # là **tập con khác rỗng** của 19 mã `[error]`, không trùng phần tử. Danh sách pin còn bắt
    # trường hợp ai xoá mất một chữ ký khỏi spec (đếm 17 ⇒ fail-closed).
    # **`KT-419b`** (`D2-274` mục 1): 13 → 17 — thêm `Frame.{MapIo,UnmapIo}` +
    # `IOSpace.{Attach,Flush}` (bốn chữ ký **đã cài** cùng bảng IOVA 816 B).
    f6_signatures = [
        "Tcb.BindNotification",
        "Tcb.UnbindNotification",
        "Tcb.Exec",
        "CNode.Mutate",
        "CNode.Rotate",
        "IrqControl.GetLine",
        "IrqControl.GetMsi",
        "IrqHandler.SetNotification",
        "IrqHandler.Ack",
        "IrqHandler.Clear",
        "IrqHandler.SetAffinity",
        "PageTable.Map",
        "PageTable.Unmap",
        "Frame.MapIo",
        "Frame.UnmapIo",
        "IOSpace.Attach",
        "IOSpace.Flush",
    ]
    check(len(f6_signatures) == 17, "F6: danh sách chữ ký phải đúng 17 tên (D2-262 Q4 + KT-419b)")
    for name in f6_signatures:
        entry = methods.get(name)
        check(isinstance(entry, dict), f"F6: thiếu chữ ký {name} trong [method_signature]")
        if not isinstance(entry, dict):
            continue
        got = entry.get("errors")
        check(isinstance(got, list) and bool(got),
              f"F6: {name}.errors phải là danh sách khác rỗng (D2-262 Q4)")
        if not isinstance(got, list) or not got:
            continue
        check(all(isinstance(e, str) for e in got),
              f"F6: {name}.errors phải là chuỗi, đang {got!r}")
        unknown = [e for e in got if isinstance(e, str) and e not in ERRORS]
        check(not unknown,
              f"F6: {name}.errors có mã lạ {unknown!r} — không thuộc 19 mã [error]")
        check(len(set(got)) == len(got), f"F6: {name}.errors có mã trùng {got!r}")
    # --- **G5 (`KT-420b`) — F3 CÓ NGUỒN**: so tập `errors` của 2 chữ ký VM với tập **suy từ
    # đường mã thật** (`g5_expected_errors`: bảng `ObjError::abi_code()`/`to_abi_code_for_invoke()`
    # + thân các hàm trong `G5_CODE_SLICE`). **Không** còn danh sách chép tay: thêm một nhánh trả
    # mã chưa khai trong spec ⇒ ĐỎ (trước G5: xanh); đổi mã trong `abi_code()` mà không sửa spec
    # ⇒ ĐỎ; đổi tên/dời hàm trong lát cắt mà quên máy kiểm ⇒ ĐỎ (fail-closed).
    try:
        expected_errors = g5_expected_errors(CODE_ROOT)
    except G5Error as exc:
        check(False, f"G5: không suy được tập errors từ mã: {exc}")
        expected_errors = {}
    for name, want in expected_errors.items():
        entry = methods.get(name) or {}
        got = entry.get("errors") or []
        got_set = {e for e in got if isinstance(e, str)}
        missing = sorted(want - got_set)
        extra = sorted(got_set - want)
        check(not missing and not extra,
              f"G5: {name}.errors phải ĐÚNG tập suy từ mã {sorted(want)}; "
              f"thiếu {missing}, thừa {extra}")
    objs = doc.get("object", {})
    for name, entry in methods.items():
        obj, _, meth = name.partition(".")
        check(obj in objs, f"chữ ký {name}: object {obj!r} không có trong [object]")
        if obj in objs:
            names = {m.get("name") for m in (objs[obj].get("method") or {}).values()}
            check(meth in names, f"chữ ký {name}: method {meth!r} không có trong [object.{obj}]")
    if "Tcb.ReadState" in methods:
        check(methods["Tcb.ReadState"].get("returns") ==
              ["state", "suspended", "blocked_on_kind", "exit_code"],
              "Tcb.ReadState phải trả 4 giá trị (D2-33)")
    if "Untyped.Retype" in methods:
        check("type" in methods["Untyped.Retype"].get("params", []),
              "Untyped.Retype phải có tham số 'type' (D2-33)")
    # D2-40: [trace] là nguồn sự thật cho bản ghi 32 B
    tr = doc.get("trace") or {}
    check(tr.get("record_bytes") == 32, "[trace].record_bytes phải 32 (D2-40)")
    check(tr.get("endianness") == "little", "[trace].endianness phải little (D2-40)")
    fields = tr.get("fields") or []
    check(len(fields) == 6, f"[trace] phải có 6 trường, đang {len(fields)}")
    total = 0
    for f in fields:
        check(f.get("offset") == total, f"[trace] {f.get('name')} offset {f.get('offset')} phải {total}")
        total += f.get("bytes", 0)
    check(total == 32, f"[trace] tổng bytes phải 32, đang {total}")
    check(len(tr.get("kind") or {}) == 7, "[trace].kind phải đủ 7 (1..7)")
    check(len((sig.get("state") or {}).get("names", [])) == 11,
          "enum TCB phải đủ 11 trạng thái (D2-33)")
    check(dbg.get("status") == "frozen", "DebugGetInfo đã chốt ⇒ status frozen (D2-29)")
    # **D2-242 nhóm 8 (8C)** — `return_channel` khai theo **VAI TRÒ**; tên thanh ghi suy từ
    # `[calling.<arch>]` (`return_value` + `mr_registers[i]`) cho **cả ba** arch.
    rc = dbg.get("return_channel", {})
    check(rc.get("value") == "abi_version",
          f"DebugGetInfo return_channel.value phải 'abi_version', đang {rc.get('value')!r}")
    check(rc.get("mr") == ["min_compat", "features", "num_harts"],
          f"DebugGetInfo return_channel.mr phải ['min_compat','features','num_harts'], đang {rc.get('mr')!r}")
    check([rc.get("value"), *(rc.get("mr") or [])] == dbg.get("returns", []),
          "return_channel phải phủ đúng `returns` theo thứ tự (value + mr)")
    roles = rc.get("mr") or []
    calling = doc.get("calling") or {}
    for arch in ("riscv64", "aarch64", "x86_64"):
        entry = calling.get(arch) or {}
        value_reg = entry.get("return_value")
        mr_regs = (entry.get("mr_registers") or [])[: len(roles)]
        check(isinstance(value_reg, str) and bool(value_reg),
              f"{arch}: thiếu return_value — không suy được kênh DebugGetInfo")
        check(len(mr_regs) == len(roles),
              f"{arch}: mr_registers phải có ≥ {len(roles)} thanh ghi cho DebugGetInfo")
        check(value_reg not in mr_regs,
              f"{arch}: kênh value {value_reg!r} trùng MR của DebugGetInfo — hai kênh không cùng thanh ghi")

    # --- object lõi ---------------------------------------------------
    objs = doc.get("object", {})
    # --- id object/method: KHÔNG trùng, đúng dải (lỗ review #5 bắt được) ---
    ids = {}
    for oid_name, obj in objs.items():
        oid = obj.get("id")
        check(isinstance(oid, int), f"object {oid_name} thiếu id số nguyên")
        if not isinstance(oid, int):
            continue
        check(1 <= oid <= 31, f"object {oid_name} id={oid} ngoài dải 1..31")
        check(oid not in ids, f"object id {oid} trùng giữa {ids.get(oid)} và {oid_name}")
        ids[oid] = oid_name
    for oname, obj in objs.items():
        mids = {}
        for key, m in obj.get("method", {}).items():
            mid = int(key)
            check(0 <= mid < (1 << 20), f"{oname}.method[{mid}] vượt label 20 bit")
            check(mid not in mids, f"{oname}.method id {mid} trùng")
            mids[mid] = True
            if isinstance(m, dict):
                check(bool(m.get("name")), f"{oname}.method[{mid}] thiếu name")

    for name in CORE_OBJECTS:
        check(name in objs, f"thiếu object lõi {name}")
    for name, want in CORE_IDS.items():
        got = objs.get(name, {}).get("id")
        check(got == want, f"{name}.id phải = {want} (D2-32), đang {got}")
    # **D2-242 nhóm 9 (9B)** — trạng thái ba object VM (11 object lõi, 5 reserved).
    for name, want_stability in (("VSpace", "core"), ("PageTable", "core"), ("Frame", "frozen")):
        entry = objs.get(name) or {}
        check(entry.get("stability") == want_stability,
              f"{name}.stability phải = {want_stability!r} (D2-242 nhóm 9), đang {entry.get('stability')!r}")
        check(entry.get("unsupported") is not True,
              f"{name} KHÔNG còn `unsupported = true` ở cấp object (D2-242 nhóm 9)")
    # **D2-242 nhóm 9 (9B) + KT-417 hardening F5 + KT-417d**: method chưa cài phải giữ
    # `unsupported`, đúng mốc `install_at`. `Tcb.Exec` (id 16, `install_at = "KT-420"`) trước
    # đây **rơi khỏi lưới** vì danh sách chỉ có 3 object VM ⇒ ca "Exec thành cài" vẫn xanh.
    # **KT-417d** — `PageTable.{Map,Unmap}` **đã cài thật** (cửa sổ `spec/abi.toml` của task) nên
    # rời danh sách canh; bất biến mới là chúng **KHÔNG** được quay lại `unsupported = true`
    # (kiểm ngay dưới) — không nới lưới, chỉ chuyển chiều.
    for obj_name, missing, install_at in (
        ("VSpace", ["GetAsid"], "Chu-ky-3"),
        # **`KT-726` (`D2-362`)** — ba method `PowerControl` cũ **chưa cài** (P1): giữ nguyên
        # tên/số + `unsupported`, chỉ `SystemOff` (3)/`SystemReset` (4) được mở.
        ("PowerControl", ["HartOffline", "HartOnline", "Suspend"], "P1"),
        # **`KT-419b`** — `Frame.{MapIo,UnmapIo}` **đã cài** ⇒ rời danh sách này (khối
        # `io_installed` bên dưới canh chiều ngược). **`KT-420e`** — `Frame.GetAddress` **đã cài**
        # (khối `getaddr_installed` bên dưới) nên cũng rời danh sách "chưa cài".
        # **`KT-419c`** — `IrqControl.GetMsi` **đã cài** ⇒ đã rời danh sách này (xem `irq_installed`
        # bên dưới); bất biến chiều ngược "đã cài ⇒ không `unsupported`/`install_at`" canh nó.
    ):
        by_name = {
            m.get("name"): m
            for m in ((objs.get(obj_name) or {}).get("method") or {}).values()
            if isinstance(m, dict)
        }
        for meth in missing:
            m = by_name.get(meth)
            check(m is not None, f"{obj_name}.{meth} phải có trong [object.{obj_name}]")
            if m is None:
                continue
            check(m.get("unsupported") is True,
                  f"{obj_name}.{meth} chưa cài ⇒ phải unsupported = true")
            check(m.get("install_at") == install_at,
                  f"{obj_name}.{meth} phải install_at = {install_at!r} "
                  f"(D2-242 nhóm 9 / D2-261 nhóm 4), đang {m.get('install_at')!r}")
    # **KT-417d** — `PageTable.{Map,Unmap}` ĐÃ CÀI: cấm quay lại `unsupported` và cấm còn
    # `install_at` (một method đã cài mà vẫn khai mốc "sẽ cài" là spec tự mâu thuẫn).
    pt_methods = {
        m.get("name"): m
        for m in ((objs.get("PageTable") or {}).get("method") or {}).values()
        if isinstance(m, dict)
    }
    for meth in ("Map", "Unmap"):
        m = pt_methods.get(meth)
        check(m is not None, f"PageTable.{meth} phải có trong [object.PageTable]")
        if m is None:
            continue
        check(m.get("unsupported") is not True,
              f"PageTable.{meth} ĐÃ CÀI (KT-417d) ⇒ không được unsupported = true")
        check("install_at" not in m,
              f"PageTable.{meth} ĐÃ CÀI ⇒ không còn install_at, đang {m.get('install_at')!r}")
    # **`KT-419` + `KT-419c` (`D2-269`)** — `IrqControl.{GetLine,GetMsi}` + 4 method `IrqHandler`
    # **ĐÃ CÀI**: cùng luật với `PageTable` ở trên — một method đã cài mà còn
    # `unsupported`/`install_at` là spec tự mâu thuẫn (khuôn `PageTable` của KT-417d).
    # **`KT-419c`**: `GetMsi` rời danh sách "chưa cài" và vào đây (core cài routing MSI qua hook
    # nền tảng; nền tảng không có controller ⇒ `NotSupported` 18 fail-closed, KHÔNG `Ok` giả).
    # **`KT-726` (`D2-362`)** — `PowerControl.{SystemOff,SystemReset}` **ĐÃ CÀI** (core +
    # `sifive,test`/SBI SRST của riscv64): cùng luật "đã cài ⇒ không `unsupported`/`install_at`".
    power_installed = (
        ("PowerControl", ["SystemOff", "SystemReset"]),
    )
    for obj_name, methods in power_installed:
        by_name = {
            m.get("name"): m
            for m in ((objs.get(obj_name) or {}).get("method") or {}).values()
            if isinstance(m, dict)
        }
        for meth in methods:
            m = by_name.get(meth)
            check(m is not None, f"{obj_name}.{meth} phải có trong [object.{obj_name}]")
            if m is None:
                continue
            check(m.get("unsupported") is not True,
                  f"{obj_name}.{meth} ĐÃ CÀI (KT-726/D2-362) ⇒ không được unsupported = true")
            check("install_at" not in m,
                  f"{obj_name}.{meth} ĐÃ CÀI (KT-726/D2-362) ⇒ không còn install_at, "
                  f"đang {m.get('install_at')!r}")
    irq_installed = (
        ("IrqControl", ["GetLine", "GetMsi"]),
        ("IrqHandler", ["SetNotification", "Ack", "Clear", "SetAffinity"]),
    )
    for obj_name, methods in irq_installed:
        by_name = {
            m.get("name"): m
            for m in ((objs.get(obj_name) or {}).get("method") or {}).values()
            if isinstance(m, dict)
        }
        for meth in methods:
            m = by_name.get(meth)
            check(m is not None, f"{obj_name}.{meth} phải có trong [object.{obj_name}]")
            if m is None:
                continue
            check(m.get("unsupported") is not True,
                  f"{obj_name}.{meth} ĐÃ CÀI (KT-419/KT-419c) ⇒ không được unsupported = true")
            check("install_at" not in m,
                  f"{obj_name}.{meth} ĐÃ CÀI (KT-419/KT-419c) ⇒ không còn install_at, "
                  f"đang {m.get('install_at')!r}")
    # **`KT-420e` (`D2-274` Q4)** — `Frame.GetAddress` **ĐÃ CÀI**: same "đã cài ⇒ không
    # `unsupported`/`install_at`" luật, **cộng** pin **chính xác** chữ ký 4 mã `errors` +
    # `params`/`returns`. Thiếu `NotSupported` ⇒ mất hợp đồng chiếu `RangeError`/`IllegalOperation`
    # (F1 của `invoke_vm`); thiếu `InsufficientRights` ⇒ spec hứa đọc PA mà không cần `RIGHT_READ`.
    frame_methods = {
        m.get("name"): m
        for m in ((objs.get("Frame") or {}).get("method") or {}).values()
        if isinstance(m, dict)
    }
    getaddr_entry = frame_methods.get("GetAddress")
    check(getaddr_entry is not None, "Frame.GetAddress phải có trong [object.Frame]")
    if getaddr_entry is not None:
        check(getaddr_entry.get("unsupported") is not True,
              "Frame.GetAddress ĐÃ CÀI (KT-420e) ⇒ không được unsupported = true")
        check("install_at" not in getaddr_entry,
              f"Frame.GetAddress ĐÃ CÀI (KT-420e) ⇒ không còn install_at, "
              f"đang {getaddr_entry.get('install_at')!r}")
    getaddr_sig = (doc.get("method_signature") or {}).get("Frame.GetAddress") or {}
    check(getaddr_sig.get("params") == ["frame"],
          f"Frame.GetAddress.params phải = [frame], đang {getaddr_sig.get('params')!r}")
    check(getaddr_sig.get("returns") == ["pa"],
          f"Frame.GetAddress.returns phải = [pa], đang {getaddr_sig.get('returns')!r}")
    check(getaddr_sig.get("errors") == [
        "InvalidCapability", "WrongObjectType", "InsufficientRights", "NotSupported",
    ], f"Frame.GetAddress.errors phải đúng 4 mã D2-274 Q4, đang {getaddr_sig.get('errors')!r}")
    check("install_at" not in getaddr_sig and getaddr_sig.get("unsupported") is not True,
          "Frame.GetAddress ĐÃ CÀI (KT-420e) ⇒ chữ ký không còn unsupported/install_at")

    # **`KT-420c` (`D2-269` Q2/Q4)** — `Tcb.Exec` **ĐÃ CÀI**: cùng luật "đã cài ⇒ không
    # `unsupported`/`install_at`" với `PageTable`/`Irq*`, **cộng** pin chính xác tập `errors`
    # (8 mã, có 3 mã mới `WxViolation` 4 / `NotEnoughMemory` 9 / `AlreadyMapped` 10): thiếu mã
    # loader chắc chắn trả ⇒ U-mode nhận mã ngoài hợp đồng; thừa mã ⇒ spec hứa điều không xảy ra.
    tcb_methods = {
        m.get("name"): m
        for m in ((objs.get("Tcb") or {}).get("method") or {}).values()
        if isinstance(m, dict)
    }
    exec_entry = tcb_methods.get("Exec")
    check(exec_entry is not None, "Tcb.Exec phải có trong [object.Tcb]")
    if exec_entry is not None:
        check(exec_entry.get("unsupported") is not True,
              "Tcb.Exec ĐÃ CÀI (KT-420c) ⇒ không được unsupported = true")
        check("install_at" not in exec_entry,
              f"Tcb.Exec ĐÃ CÀI (KT-420c) ⇒ không còn install_at, "
              f"đang {exec_entry.get('install_at')!r}")
    # **`KT-419c` (`D2-269` Q3/Q4)** — `IrqControl.GetMsi` **ĐÃ CÀI**: pin **chính xác** tập
    # `errors` 6 mã đã chốt. `GetMsi` **không** cấp bộ nhớ ⇒ cấm `WxViolation`/`NotEnoughMemory`
    # (đột biến thêm mã sẽ bị ca này bắt); cấm `RangeError` — `vector` sai dải là `InvalidArgument`
    # 5 theo chữ ký (TAP/ảnh kiểm tra đúng mã). Thiếu `Busy` 14 ⇒ mất hợp đồng "trùng vector/BDF".
    getmsi_sig = (doc.get("method_signature") or {}).get("IrqControl.GetMsi") or {}
    check(getmsi_sig.get("errors") == [
        "InvalidCapability", "WrongObjectType", "InsufficientRights", "InvalidArgument",
        "Busy", "NotSupported",
    ], f"IrqControl.GetMsi.errors phải đúng 6 mã D2-269, đang {getmsi_sig.get('errors')!r}")
    check(getmsi_sig.get("params") == ["irq_control", "msi_request", "vector"],
          f"IrqControl.GetMsi.params phải = [irq_control, msi_request, vector], "
          f"đang {getmsi_sig.get('params')!r}")
    check(getmsi_sig.get("returns") == ["irq_handler"],
          f"IrqControl.GetMsi.returns phải = [irq_handler], đang {getmsi_sig.get('returns')!r}")
    check("install_at" not in getmsi_sig and getmsi_sig.get("unsupported") is not True,
          "IrqControl.GetMsi ĐÃ CÀI (KT-419c) ⇒ chữ ký không còn unsupported/install_at")
    exec_sig = (doc.get("method_signature") or {}).get("Tcb.Exec") or {}
    check(exec_sig.get("errors") == [
        "InvalidCapability", "WrongObjectType", "InsufficientRights", "InvalidArgument",
        "WxViolation", "NotEnoughMemory", "AlreadyMapped", "NotSupported",
    ], f"Tcb.Exec.errors phải đúng 8 mã D2-269 Q4, đang {exec_sig.get('errors')!r}")
    if "Tcb" in objs:
        methods = objs["Tcb"].get("method", {})
        got = [v.get("name") if isinstance(v, dict) else v for _, v in sorted(methods.items(), key=lambda kv: int(kv[0]))]
        check(got == TCB_METHODS, f"Tcb.method phải đúng danh sách thiết kế; đang {got}")
    if "CNode" in objs:
        methods = objs["CNode"].get("method", {})
        got = [v.get("name") if isinstance(v, dict) else v for _, v in sorted(methods.items(), key=lambda kv: int(kv[0]))]
        check(got == CNODE_METHODS, f"CNode.method sai; đang {got}")

    # **`KT-419b` (`D2-274` mục 1)** — `Frame.{MapIo,UnmapIo}` + `IOSpace.{Attach,Flush}`
    # **ĐÃ CÀI** (bảng IOVA 816 B trong `Machine`, cầu invoke `invoke_io.rs`): cùng luật "đã cài
    # ⇒ không `unsupported`/`install_at`" (`PageTable`/`Irq*`/`Tcb.Exec`), **cộng** pin **chính
    # xác** `params`/`returns`/`errors` của bốn chữ ký — `D2-274` đã chốt từng mã, nên spec thừa
    # mã là hứa điều core không làm, thiếu mã là để lọt mã ngoài hợp đồng ra U-mode (F3/G5-style).
    io_installed = (
        ("Frame", ["MapIo", "UnmapIo"]),
        ("IOSpace", ["Attach", "Flush"]),
    )
    for obj_name, meths in io_installed:
        by_name = {
            m.get("name"): m
            for m in ((objs.get(obj_name) or {}).get("method") or {}).values()
            if isinstance(m, dict)
        }
        for meth in meths:
            m = by_name.get(meth)
            check(m is not None, f"{obj_name}.{meth} phải có trong [object.{obj_name}]")
            if m is None:
                continue
            check(m.get("unsupported") is not True,
                  f"{obj_name}.{meth} ĐÃ CÀI (KT-419b) ⇒ không được unsupported = true")
            check("install_at" not in m,
                  f"{obj_name}.{meth} ĐÃ CÀI (KT-419b) ⇒ không còn install_at, "
                  f"đang {m.get('install_at')!r}")
    io_sigs = {
        "Frame.MapIo": (
            ["frame", "iospace", "iova", "flags"],
            [],
            ["InvalidCapability", "WrongObjectType", "InsufficientRights", "Alignment",
             "InvalidArgument", "NotEnoughMemory", "AlreadyMapped", "Busy", "NotSupported"],
        ),
        "Frame.UnmapIo": (
            ["frame", "iospace", "iova"],
            [],
            ["InvalidCapability", "WrongObjectType", "InsufficientRights", "Alignment",
             "NotMapped", "NotSupported"],
        ),
        "IOSpace.Attach": (
            ["iospace", "bdf"],
            ["domain"],
            ["InvalidCapability", "WrongObjectType", "InsufficientRights", "InvalidArgument",
             "Busy", "NotEnoughMemory", "NotSupported"],
        ),
        "IOSpace.Flush": (
            ["iospace", "iova?", "len?"],
            [],
            ["InvalidCapability", "WrongObjectType", "InsufficientRights", "Alignment",
             "InvalidArgument", "NotSupported"],
        ),
    }
    for name, (want_params, want_returns, want_errors) in io_sigs.items():
        entry = (doc.get("method_signature") or {}).get(name) or {}
        check(entry.get("params") == want_params,
              f"{name}.params phải đúng D2-274 {want_params}, đang {entry.get('params')!r}")
        check(entry.get("returns") == want_returns,
              f"{name}.returns phải đúng D2-274 {want_returns}, đang {entry.get('returns')!r}")
        check(entry.get("errors") == want_errors,
              f"{name}.errors phải đúng tập D2-274 {want_errors}, đang {entry.get('errors')!r}")
        check("install_at" not in entry and entry.get("unsupported") is not True,
              f"{name} ĐÃ CÀI (KT-419b) ⇒ chữ ký không còn unsupported/install_at")

    # --- **D2-261 nhóm 8 (8A)**: `[boot_caps]` ↔ `proc_abi.rs` + artifact sinh ---
    check_boot_caps(doc, proc_abi)

    # --- MessageInfo + MR + receive window ---------------------------
    mi = doc.get("message_info", {})
    check(mi.get("bits") == 35, "MessageInfo 35 bit (thiết kế §4.6: u20+u3+u1+u4+u7)")
    check(mi.get("label_bits", 0) > 0, "MessageInfo phải có label_bits")
    check(mi.get("length_bits", 0) > 0, "MessageInfo phải có length_bits")
    msg = doc.get("message", {})
    check(msg.get("max_words") == 64, f"message.max_words phải = 64 (QD §3.13), đang {msg.get('max_words')}")
    check(msg.get("max_caps") == 4, f"message.max_caps phải = 4 (QD §3.13), đang {msg.get('max_caps')}")
    check(msg.get("words_in_registers") == 4, "4 MR trong thanh ghi (quy ước v1)")

    # --- quy ước gọi riscv64 -----------------------------------------
    call = doc.get("calling", {}).get("riscv64", {})
    check(call.get("syscall_number") == "a7", "riscv64: số syscall phải ở a7")
    check(call.get("return_error") == "a0", "riscv64: trả lỗi ở a0")
    check(call.get("return_value") == "a1", "riscv64: trả value ở a1")
    check(call.get("args") == ["a0", "a1"], "riscv64: 2 tham số ở a0/a1 (đúng quy ước v1)")
    check(call.get("message_info") == "a2", "riscv64: MessageInfo ở a2 (đúng quy ước v1)")
    check(call.get("mr_registers") == ["a3", "a4", "a5", "a6"],
          "riscv64: MR0..MR3 ở a3..a6 (4 MR, đúng quy ước v1)")
    check(bool(call.get("ipc_buffer")), "riscv64: phải khai báo ipc_buffer (receive window)")
    # **KT-269 / D2-206**: `[calling.aarch64]` đã MỞ — kiểm **đối xứng** từng trường với
    # riscv64 (cùng vai trò, chỉ đổi tên thanh ghi + cơ chế chuyển `svc #0`). Ba trường
    # `trap`/`stack`/`clobbered` là bổ sung tường minh của aarch64 (riscv64 đóng băng).
    a64 = doc.get("calling", {}).get("aarch64", {})
    check(a64.get("reserved") is not True, "aarch64: đã mở (D2-206) ⇒ KHÔNG còn reserved = true")
    check(a64.get("syscall_number") == "x8", "aarch64: số syscall phải ở x8")
    check(a64.get("return_error") == "x0", "aarch64: trả lỗi ở x0")
    check(a64.get("return_value") == "x1", "aarch64: trả value ở x1")
    check(a64.get("args") == ["x0", "x1"], "aarch64: 2 tham số ở x0/x1 (đối xứng a0/a1)")
    check(a64.get("message_info") == "x2", "aarch64: MessageInfo ở x2 (đối xứng a2)")
    check(a64.get("mr_registers") == ["x3", "x4", "x5", "x6"],
          "aarch64: MR0..MR3 ở x3..x6 (đối xứng a3..a6)")
    check(a64.get("trap") == "svc #0", "aarch64: cơ chế chuyển phải là 'svc #0' (thay ecall)")
    check(bool(a64.get("stack")), "aarch64: phải khai báo quy ước ngăn xếp (SP_EL0/SP_EL1)")
    check(bool(a64.get("clobbered")), "aarch64: phải khai báo thanh ghi bị clobber")
    check(bool(a64.get("ipc_buffer")), "aarch64: phải khai báo ipc_buffer (receive window)")
    check(bool(a64.get("preserved")), "aarch64: phải khai báo preserved")
    check(bool(a64.get("note")), "aarch64: phải có note giải thích")
    # Đối xứng **cấu trúc**: cùng tập khoá với riscv64 + đúng ba trường bổ sung.
    extra = {"trap", "stack", "clobbered"}
    check(set(a64) == set(call) | extra,
          "aarch64: trường phải đối xứng riscv64 + {trap,stack,clobbered}; lệch "
          f"{sorted(set(a64) ^ (set(call) | extra))}")
    # **KT-270 / D2-207**: `[calling.x86_64]` đã MỞ — kiểm **đối xứng** từng trường với riscv64
    # (cùng vai trò, chỉ đổi tên thanh ghi + cơ chế chuyển `int 0x80`). Ba trường
    # `trap`/`stack`/`clobbered` là bổ sung tường minh (như aarch64).
    x64 = doc.get("calling", {}).get("x86_64", {})
    check(x64.get("reserved") is not True, "x86_64: đã mở (D2-207) ⇒ KHÔNG còn reserved = true")
    check(x64.get("syscall_number") == "rax", "x86_64: số syscall phải ở rax")
    check(x64.get("return_error") == "rax", "x86_64: trả lỗi ở rax")
    check(x64.get("return_value") == "rdx", "x86_64: trả value ở rdx")
    check(x64.get("args") == ["rdi", "rsi"], "x86_64: 2 tham số ở rdi/rsi (đối xứng a0/a1)")
    check(x64.get("message_info") == "rdx", "x86_64: MessageInfo ở rdx (đối xứng a2)")
    check(x64.get("mr_registers") == ["r10", "r8", "r9", "r12"],
          "x86_64: MR0..MR3 ở r10/r8/r9/r12 (đối xứng a3..a6)")
    check(x64.get("trap") == "int 0x80", "x86_64: cơ chế chuyển phải là 'int 0x80' (D2-207)")
    check(bool(x64.get("stack")), "x86_64: phải khai báo quy ước ngăn xếp (RSP user/TSS RSP0)")
    check(bool(x64.get("clobbered")), "x86_64: phải khai báo thanh ghi bị clobber")
    check(bool(x64.get("ipc_buffer")), "x86_64: phải khai báo ipc_buffer (receive window)")
    check(bool(x64.get("preserved")), "x86_64: phải khai báo preserved")
    check(bool(x64.get("note")), "x86_64: phải có note giải thích")
    # Đối xứng **cấu trúc**: cùng tập khoá với riscv64 + ba trường bổ sung + **`return_message_info`**
    # (D2-242 nhóm 7 = 7C-r13 — riscv64/aarch64 tái dùng thanh ghi `message_info` làm kênh trả,
    # x86_64 không thể vì `rdx` đã là `return_value`).
    extra_x64 = extra | {"return_message_info"}
    check(set(x64) == set(call) | extra_x64,
          "x86_64: trường phải đối xứng riscv64 + {trap,stack,clobbered,return_message_info}; lệch "
          f"{sorted(set(x64) ^ (set(call) | extra_x64))}")
    # **7C-r13**: MessageInfo trả về ở `r13` (KHÔNG phải r11 — CPU ghi RFLAGS vào r11 khi bật
    # `syscall`/`sysret` ở Chu kỳ 3), khác `message_info`/`return_value`, và phải nằm trong clobbered.
    check(x64.get("return_message_info") == "r13",
          f"x86_64: return_message_info phải = 'r13' (7C-r13), đang {x64.get('return_message_info')!r}")
    check(x64.get("return_message_info") != x64.get("message_info"),
          "x86_64: return_message_info phải KHÁC message_info (7C-r13)")
    check(x64.get("return_message_info") != x64.get("return_value"),
          "x86_64: return_message_info phải KHÁC return_value (7C-r13)")
    want_clobbered = ["rax", "rdx", "r13", "r10", "r8", "r9", "r12"]
    check(x64.get("clobbered") == want_clobbered,
          f"x86_64: clobbered phải {want_clobbered} (7C-r13), đang {x64.get('clobbered')!r}")
    check(x64.get("preserved") == ["rsp", "rbx", "rbp", "r14", "r15"],
          f"x86_64: preserved phải rsp/rbx/rbp/r14/r15 (7C-r13), đang {x64.get('preserved')!r}")
    for reg in [x64.get("return_error"), x64.get("return_value"), x64.get("return_message_info"),
                *(x64.get("mr_registers") or [])]:
        check(reg in (x64.get("clobbered") or []),
              f"x86_64: {reg!r} là kênh ra/MR ⇒ phải nằm trong clobbered (7C-r13)")
    for reg in x64.get("preserved") or []:
        check(reg not in (x64.get("clobbered") or []),
              f"x86_64: {reg!r} vừa preserved vừa clobbered (7C-r13)")
    # Vai trò từng trường: 2 tham số, 4 MR, error/value khác nhau, MR không trùng tham số.
    check(len(x64.get("args") or []) == 2, "x86_64: phải có đúng 2 thanh ghi tham số")
    check(len(x64.get("mr_registers") or []) == 4, "x86_64: phải có đúng 4 MR")
    check(x64.get("return_error") != x64.get("return_value"),
          "x86_64: error và value phải ở hai thanh ghi khác nhau")
    for reg in x64.get("mr_registers") or []:
        check(reg not in (x64.get("args") or []),
              f"x86_64: MR {reg} không được trùng thanh ghi tham số")
    # Nguồn thứ hai (cùng pipeline): `vifast-gen` phải sinh hằng cho **cả ba** arch đã mở.
    if generated.exists():
        text = generated.read_text(encoding="utf-8")
        check("pub const SYSCALL_COUNT: usize = 17;" in text,
              "generated.rs: SYSCALL_COUNT phải = 17 (D2-389 mở 16 RecvTimeout)")
        check("pub const SYS_RECV_TIMEOUT: u64 = 16;" in text,
              "generated.rs: thiếu SYS_RECV_TIMEOUT = 16 (D2-389/KT-856)")
        check('    ("RecvTimeout", 16),' in text,
              'generated.rs: SYSCALLS phải có ("RecvTimeout", 16) (D2-389/KT-856)')
        check("SYS_WAIT_TIMEOUT" not in text,
              "generated.rs: WaitTimeout (17) chưa mở — chỉ merge khi test đỏ-trước chứng minh cần "
              "(D2-389)")
        check('CALLING_ARCHES: [&str; 3] = ["aarch64", "riscv64", "x86_64"]' in text,
              "generated.rs: CALLING_ARCHES phải có đủ aarch64/riscv64/x86_64")
        for const, want in (
            ("X86_64_SYSCALL_NUMBER_REG", "rax"),
            ("X86_64_MESSAGE_INFO_REG", "rdx"),
            ("X86_64_RETURN_ERROR_REG", "rax"),
            ("X86_64_RETURN_VALUE_REG", "rdx"),
            ("X86_64_TRAP", "int 0x80"),
        ):
            check(f'pub const {const}: &str = "{want}";' in text,
                  f"generated.rs: thiếu {const} = {want!r}")
        check('pub const X86_64_MR_REGS: [&str; 4] = ["r10", "r8", "r9", "r12"];' in text,
              "generated.rs: X86_64_MR_REGS phải là r10/r8/r9/r12")
        # D2-242 nhóm 7: hằng `MessageInfo` trả về = r13 + clobbered đủ 7 + preserved 5.
        check('pub const X86_64_RETURN_MESSAGE_INFO_REG: &str = "r13";' in text,
              "generated.rs: X86_64_RETURN_MESSAGE_INFO_REG phải = 'r13' (7C-r13)")
        check('pub const X86_64_CLOBBERED_REGS: [&str; 7] = ["rax", "rdx", "r13", "r10", "r8", "r9", "r12"];' in text,
              "generated.rs: X86_64_CLOBBERED_REGS phải đủ 7 thanh ghi (7C-r13)")
        check('pub const X86_64_PRESERVED_REGS: [&str; 5] = ["rsp", "rbx", "rbp", "r14", "r15"];' in text,
              "generated.rs: X86_64_PRESERVED_REGS phải 5 thanh ghi (7C-r13)")
        # D2-242 nhóm 2: hằng IPC buffer.
        for const, want in (
            ("IPC_BUFFER_BYTES", 4096), ("IPC_BUFFER_ALIGN", 16),
            ("IPC_BUFFER_MR_OFFSET", 80), ("IPC_BUFFER_MR_WORDS", 60),
            ("IPC_BUFFER_EXTRA_CAPS_OFFSET", 560), ("IPC_BUFFER_EXTRA_CAPS_MAX", 4),
            ("IPC_BUFFER_EXTRA_CAPS_DST_OFFSET", 600), ("IPC_BUFFER_CONFIGURE_OFFSET", 608),
        ):
            check(f"pub const {const}: usize = {want};" in text,
                  f"generated.rs: thiếu {const} = {want} (D2-242 nhóm 2)")
        # D2-242 nhóm 8: kênh DebugGetInfo suy từ [calling.*].
        check('pub const DEBUG_INFO_RETURN_VALUE_ROLE: &str = "abi_version";' in text,
              "generated.rs: thiếu DEBUG_INFO_RETURN_VALUE_ROLE")
        check('pub const DEBUG_INFO_RETURN_MR_ROLES: [&str; 3] = ["min_compat", "features", "num_harts"];' in text,
              "generated.rs: thiếu DEBUG_INFO_RETURN_MR_ROLES")
        for const, want in (
            ("RISCV64_DEBUG_INFO_RETURN_VALUE_REG", "a1"),
            ("AARCH64_DEBUG_INFO_RETURN_VALUE_REG", "x1"),
            ("X86_64_DEBUG_INFO_RETURN_VALUE_REG", "rdx"),
        ):
            check(f'pub const {const}: &str = "{want}";' in text,
                  f"generated.rs: {const} phải = {want!r} (suy từ [calling.*])")
        # D2-242 nhóm 9 + KT-419/D2-269 + KT-419b/D2-274: 14 object lõi, 2 reserved.
        check("pub const CORE_OBJECTS: [(&str, u16); 15]" in text,
              "generated.rs: CORE_OBJECTS phải 15 object (D2-242 nhóm 9 + KT-419 + KT-419b + KT-726)")
        check("pub const RESERVED_OBJECTS: [(&str, u16); 1]" in text,
              "generated.rs: RESERVED_OBJECTS phải còn 1 object (D2-242 nhóm 9 + KT-419 + "
              "KT-419b + KT-726/D2-362)")

    # --- kích thước/căn lề -------------------------------------------
    slot = doc.get("object_size", {}).get("slot", {})
    check(slot.get("bytes") == 48, f"slot cap phải 48 B [TK] (QD §3.9), đang {slot.get('bytes')}")
    check(slot.get("align_bytes", 0) > 0, "slot phải có align_bytes")

    if fails:
        for msg in fails:
            print(f"not ok - {msg}")
        print(f"# {len(fails)} mục sai trong {path}")
        return 1
    print(f"abi-check: PASS ({path})")
    return 0


if __name__ == "__main__":
    sys.exit(main())
