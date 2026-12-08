#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
"""mutants.py — **`v2 mutants`**: chạy đột biến theo manifest `test/mutants.toml` (KT-403).

Vì sao có tệp này
-----------------
Trước KT-403, bộ kiểm có **43 khai báo feature `mut-*`** rải trong 7 `Cargo.toml` + `selfbreak`,
không có manifest, không có lệnh chạy: mỗi lần dùng là sửa tay `--features`, không ai đếm được
đột biến nào còn sống. Luật D2-113F đòi mỗi phép kiểm phải chứng minh **có răng**; thiết kế §9.9
đòi "đột biến sống = lỗ hổng bộ kiểm, mở task bổ sung kịch bản".

Cơ chế (không bao giờ sửa cây thật — D2-113F)
--------------------------------------------
- `kind = "feature"`: chép **bản sao** của cây (``, `spec/`, `Cargo.toml`) vào `mktemp -d`,
  rồi lật cfg của **đúng một** đột biến:
      `not(feature = "X")` → `any()`        (nhánh gốc tắt)
      `feature = "X"`     → `all()`          (nhánh đột biến bật)
  Phải có ≥ 1 điểm cfg, nếu không ⇒ `E_STALE` (đột biến đã chết vì mã đổi — sửa manifest).
- `kind = "build"`: như `feature` nhưng đột biến do **`build.rs` cấp `--cfg`** (hoặc do **đồ thị
  feature** của Cargo) nên không lật được bằng chuỗi `feature = "X"` trong `.rs`. Trên bản sao,
  công cụ áp danh sách `patches` của manifest (thay chuỗi trong `build.rs`/`Cargo.toml` của bản
  sao) để bật đúng `--cfg`/nhãn cũ; `patches` nào không khớp ⇒ `E_STALE`.
- `kind = "script"`: chạy thẳng lệnh (self-test tự bảo vệ cây thật, vd `selfbreak.sh`).

**KT-403 r2 (D2-259)**: 43 khai báo feature `mut-*` ad-hoc trong 7 `Cargo.toml` đã được **gỡ**;
manifest là nguồn duy nhất. Vì vậy:
  - `declarations = 43` là **số khai báo đã thay thế** (đóng băng tại `67b4ee2a`), không phải số
    khai báo còn trong cây;
  - `--lint` đỏ nếu còn **bất kỳ** khai báo `mut-*` nào trong `kernel/*/Cargo.toml`
    (`E_LEFTOVER`) hoặc nếu `covered != declarations`;
  - mọi mục đều `wired = true`: `--all` không còn `E_UNWIRED`.

Phân loại kết quả
-----------------
| Kết quả | Nghĩa |
|---|---|
| `KILLED` | lệnh ĐỎ **và** marker khớp ⇒ bộ kiểm bắt được đột biến |
| `SURVIVED` | lệnh XANH ⇒ đột biến sống = lỗ hổng bộ kiểm (exit 1) |
| `E_WRONG-REASON` | lệnh ĐỎ nhưng marker không khớp ⇒ đỏ vì lý do khác (không tính là bắt) |
| `E_STALE` | 0 điểm cfg còn tồn tại (hoặc `patches` của `kind = "build"` không khớp) |
| `E_UNWIRED` | `wired = false` — không còn mục nào (giữ nhánh phân loại cho manifest sai) |

`--selftest` dựng một cây mini trong `/tmp` và chứng minh **cả 5** kết luận trên (đỏ-trước cho
chính công cụ): mỗi ca có kỳ vọng riêng, sai kỳ vọng ⇒ exit 1.

Tăng tốc KT-463 (D2-320 §2 — **0 đổi lệnh test, 0 nới ngưỡng**)
--------------------------------------------------------------
1. **Bản sao gọn**: bỏ `agent/JOURNAL` (49 MB / 1.366 tệp), `agent/archive`,
   `agent/reports`, `docs` và `docs/` gốc khỏi `_copy_tree` (trước đây chép + `git add`
   55 MB × 41 lượt ≈ 2,1 GB). Các thư mục đó **không phải đầu vào build/test** (chính
   `build-rev.sh` TRỪ `agent/**`, `docs/guides/**` khỏi dấu vân tay; `selfbreak` là `kind=script`
   nên chạy trên **cây thật**, không phải bản sao). `agent/*.md` còn lại vẫn được chép.
2. **`--jobs N`** (mặc định `ncpu - 1`): chạy **2 xô** song song — `host-test` và `cần-QEMU`
   (QEMU ≤ **3** slot, `AGENTS.md` §9). Mỗi slot giữ `CARGO_TARGET_DIR` **riêng, ấm** ở
   `<repo>/target-task/mut-slot-<n>` (dùng lại giữa các đột biến ⇒ phụ thuộc ngoài + build script
   không phải biên dịch lại; crate của bản sao vẫn rebuild vì đường dẫn đổi), đồng thời
   đặt `CARGO_BUILD_JOBS` để tổng số luồng biên dịch không đè phép đo QEMU (`qg_infra` đòi
   `loadavg_1m ≤ ncpu`). **Không** đổi lệnh test của suite nào.
3. **Thứ tự in ổn định**: kết quả được gom theo **thứ tự manifest** rồi in (không phụ thuộc
   thread nào xong trước).
4. **PATH**: mọi lệnh con nhận `$HOME/.cargo/bin` ở đầu `PATH` nếu có (sự cố `rc=127` khi
   `cargo` không có trong PATH của phiên chạy).

Chạy
----
    python3 tools/mutants.py --root <REPO> --list
    python3 tools/mutants.py --root <REPO> --lint
    python3 tools/mutants.py --root <REPO> --all [--jobs N]
    python3 tools/mutants.py --root <REPO> --jobs 4 selfbreak mut-drop-nb-no-waiter
    python3 tools/mutants.py --root <REPO> mut-no-irq [--jobs 1]
    python3 tools/mutants.py --selftest

Exit: 0 = KILLED (hoặc lint/selftest xanh); 1 = SURVIVED / sai lý do / lint đỏ;
      2 = dùng sai, manifest hỏng, `E_STALE`, hoặc mutant chưa nối; 3 = `--all` CHƯA NỐI ĐỦ.
"""

from __future__ import annotations

import argparse
import contextlib
import io
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import threading
import time

MANIFEST_REL = "test/mutants.toml"
CFG_FEATURE = 'feature = "%s"'
CFG_NOT = 'not(feature = "%s")'
KINDS = ("feature", "script", "build")
EXPECTS = ("red", "pass")
# **KT-463/KT-467** — bản sao chỉ cần **đầu vào build/test**: các cây mã + `spec/` + tệp gốc.
# Sau `KT-467` mã OS nằm ở **gốc repo** (không còn ``), nên `COPY_ENTRIES` liệt kê từng cây;
# `docs/` (gồm `docs/guides/`) không tham gia build nên không chép.
COPY_ENTRIES = ("bin", "boot", "kernel", "lib", "sim", "test", "tools", "user", "agent", "spec")
COPY_FILES = ("Cargo.toml", "Cargo.lock", "rust-toolchain.toml", "AGENTS.md")
# **KT-463** — đường dẫn (so với gốc repo) của các cây con **nặng mà suite không đọc**:
#   * `agent/JOURNAL` (~49 MB, 1.366 tệp) — nhật ký; `build-rev.sh` còn TRỪ hẳn khỏi dấu vân tay.
#   * `agent/archive`, `agent/reports` — lưu trữ/báo cáo, không phải đầu vào biên dịch.
#   * `docs` — tài liệu; `build-rev.sh` TRỪ `docs/guides/**` khỏi build-inputs.
# `agent/*.md` còn lại (STATE/BLOCKED/DECISIONS/QUEUE) vẫn chép: rẻ và giữ bản sao giống cũ.
COPY_SKIP_REL = frozenset(
    (
        "agent/JOURNAL",
        "agent/archive",
        "agent/reports",
    )
)
# **KT-463** — suite **mở QEMU**: chỉ những suite này chiếm slot xô QEMU (trần 3, `AGENTS.md` §9).
# `product-graph` KHÔNG có trong danh sách: nó chạy `product-riscv64.sh --negative feature-graph`,
# đường đó chỉ kiểm đồ thị feature rồi `exit` **trước** khi mở QEMU (runner ghi rõ trong mã), nên
# xếp vào xô host. Thêm suite mới mở QEMU ⇒ phải thêm id vào đây (đột biến `product-graph` là ca
# hồi quy cho việc phân xô đúng).
QEMU_SUITES = frozenset(
    (
        "ktest-aarch64",
        "ktest-x86_64",
        "ktest-riscv64",
        "ktest-iommu",
        "product-riscv64",
    )
)
QEMU_MAX_PARALLEL = 3  # AGENTS.md §9 — tối đa 3 QEMU song song
# **KT-463** — **nhóm dùng chung tài nguyên host**: `run-aarch64.sh` và `product-riscv64.sh` cùng
# dựng TCP server trên `127.0.0.1:45678` (cổng là hằng số **hai phía**, không đổi được — xem
# `test/boot/lib/env.sh`). `run-x86_64.sh`/`ktest.sh` KHÔNG dùng cổng này. ⇒ mọi đột biến của
# nhóm phải nằm **cùng một slot** (tuần tự, `product` sau mọi `aarch64`) để hai runner không tranh
# cổng: `run-aarch64.sh` có chờ cổng, nhưng `product-riscv64.sh` **bind là fail** — va chạm sinh
# thêm `not ok` trong một lượt vốn đã ĐỎ, tức có thể che một đột biến sống (KILLED giả). Các
# suite còn lại được **chia đều theo tải** sang mọi slot (một suite-một-làn làm lệch tải thật).
QEMU_PORT_SHARED = ("ktest-aarch64", "product-riscv64")
# **KT-463** — trọng số **thời gian tương đối** của từng suite QEMU để chia slot cân bằng
# (đo trong T0 cùng task, `[ƯL]`; đơn vị giây, chỉ dùng để **xếp lịch** — không ảnh hưởng verdict,
# không phải số đo nghiệm thu). Suite lạ mặc định `DEFAULT` = chậm như x86 để an toàn đường găng.
QEMU_COST_S = {
    "ktest-x86_64": 260,
    "ktest-iommu": 180,
    "ktest-riscv64": 90,
    "ktest-aarch64": 50,
    "product-riscv64": 26,
}
QEMU_COST_DEFAULT = 260


def _qemu_cost(mutant):
    return QEMU_COST_S.get(mutant.get("suite"), QEMU_COST_DEFAULT)


# **KT-463** — `cargo` nằm ngoài PATH mặc định của phiên chạy (đo được: `cargo --version` =
# `command not found`). Mọi lệnh con nhận thư mục này ở đầu PATH nếu nó tồn tại.
CARGO_BIN_DIR = os.path.join(os.path.expanduser("~"), ".cargo", "bin")



class ManifestError(Exception):
    """Manifest hỏng/dùng sai ⇒ exit 2."""


def _tomllib():
    try:
        import tomllib  # type: ignore[import-not-found]
    except Exception:  # pragma: no cover
        raise ManifestError("cần python ≥ 3.11 có `tomllib`")
    return tomllib


# --------------------------------------------------------------------------- manifest


def load_manifest(root):
    path = os.path.join(root, MANIFEST_REL)
    if not os.path.isfile(path):
        raise ManifestError("thiếu %s" % MANIFEST_REL)
    tomllib = _tomllib()
    try:
        with open(path, "rb") as fh:
            data = tomllib.load(fh)
    except Exception as exc:  # noqa: BLE001
        raise ManifestError("không parse được %s: %s" % (MANIFEST_REL, exc))
    if data.get("version") != 1:
        raise ManifestError("version=%r (cần 1)" % (data.get("version"),))
    if not isinstance(data.get("suite"), list) or not data["suite"]:
        raise ManifestError("thiếu mảng `[[suite]]`")
    if not isinstance(data.get("mutant"), list) or not data["mutant"]:
        raise ManifestError("thiếu mảng `[[mutant]]`")
    return data


def suites_by_id(data):
    suites = {}
    for s in data["suite"]:
        sid = s.get("id")
        if not sid or sid in suites:
            raise ManifestError("suite id thiếu/trùng: %r" % (sid,))
        for key in ("command", "marker"):
            if not isinstance(s.get(key), str) or not s[key]:
                raise ManifestError("suite %s thiếu `%s`" % (sid, key))
        suites[sid] = s
    return suites


def declarations(root):
    """Khai báo `mut-*` **còn sót** trong `[features]` của `kernel/*/Cargo.toml`.

    Từ KT-403 r2 (D2-259) manifest là nguồn duy nhất: phép kiểm này phải trả **rỗng**; còn phần
    tử nào ⇒ `E_LEFTOVER` (ai đó đang dựng lại cơ chế feature ad-hoc).
    """
    out = []
    kernel = os.path.join(root, "kernel")
    for name in sorted(os.listdir(kernel)):
        manifest = os.path.join(kernel, name, "Cargo.toml")
        if not os.path.isfile(manifest):
            continue
        with open(manifest, "r", encoding="utf-8") as fh:
            text = fh.read()
        crate = re.search(r'^name\s*=\s*"([^"]+)"', text, re.MULTILINE)
        if not crate:
            continue
        section = ""
        for line in text.splitlines():
            stripped = line.strip()
            head = re.match(r"^\[([^\]]+)\]$", stripped)
            if head:
                section = head.group(1).strip()
                continue
            if section != "features":
                continue
            m = re.match(r"^(mut-[A-Za-z0-9_-]+)\s*=", stripped)
            if m:
                out.append((crate.group(1), m.group(1)))
    return out


def cfg_sites(root, feature):
    """Số điểm cfg `feature = "<id>"` trong `kernel/**/*.rs` (không tính chú thích? — tính hết,
    vì `cfg!()` / `#[cfg]` đều là điểm thật; một dòng chú thích có chuỗi này vẫn là tín hiệu
    manifest còn sống, và phép thử "0 điểm" chỉ để bắt đột biến đã bị xoá hẳn)."""
    needle = CFG_FEATURE % feature
    count = 0
    kernel = os.path.join(root, "kernel")
    for dirpath, _dirnames, filenames in os.walk(kernel):
        for name in filenames:
            if not name.endswith(".rs"):
                continue
            with open(os.path.join(dirpath, name), "r", encoding="utf-8", errors="replace") as fh:
                count += fh.read().count(needle)
    return count


def lint(root, data):
    problems = []
    suites = suites_by_id(data)
    seen = set()
    covered = set()
    n_feature = 0
    for m in data["mutant"]:
        mid = m.get("id")
        if not mid:
            problems.append("E_MANIFEST mutant thiếu `id`")
            continue
        if mid in seen:
            problems.append("E_MANIFEST id trùng: %s" % mid)
        seen.add(mid)
        kind = m.get("kind")
        if kind not in KINDS:
            problems.append("E_MANIFEST %s: kind=%r" % (mid, kind))
            continue
        if m.get("expect") not in EXPECTS:
            problems.append("E_MANIFEST %s: expect=%r" % (mid, m.get("expect")))
        suite = m.get("suite")
        if suite not in suites:
            problems.append("E_MANIFEST %s: suite lạ %r" % (mid, suite))
        if not isinstance(m.get("wired"), bool):
            problems.append("E_MANIFEST %s: thiếu `wired` (bool)" % mid)
        if "marker" in m and (not isinstance(m["marker"], str) or not m["marker"]):
            problems.append("E_MANIFEST %s: marker phải là chuỗi khác rỗng" % mid)
        if kind == "build":
            n_feature += 1
            feature = m.get("feature")
            if not isinstance(feature, str) or not feature.startswith("mut-"):
                problems.append("E_MANIFEST %s: feature=%r" % (mid, feature))
                continue
            crates = m.get("crates") or []
            covered.add((crates[0] if crates else "?", feature))
            # **KT-403 r2** — đột biến `build` không còn feature Cargo để bật: bằng chứng là
            # `patches` áp lên **bản sao**. Mỗi `find` phải còn khớp trong tệp thật, nếu không
            # ⇒ đột biến đã chết (mã đổi mà manifest không đổi) ⇒ `E_STALE`.
            patches = m.get("patches")
            if not isinstance(patches, list) or not patches:
                problems.append("E_MANIFEST %s: kind=build cần mảng `patches`" % mid)
                continue
            for p in patches:
                if not isinstance(p, dict) or not all(
                    isinstance(p.get(k), str) and p.get(k) for k in ("file", "find", "replace")
                ):
                    problems.append("E_MANIFEST %s: patch cần `file`/`find`/`replace` (chuỗi)" % mid)
                    continue
                path = os.path.join(root, p["file"])
                if not os.path.isfile(path):
                    problems.append("E_STALE %s: không thấy tệp patch %s" % (mid, p["file"]))
                    continue
                with open(path, "r", encoding="utf-8", errors="replace") as fh:
                    if p["find"] not in fh.read():
                        problems.append(
                            "E_STALE %s: `find` không khớp trong %s" % (mid, p["file"])
                        )
            continue
        if kind == "feature":
            n_feature += 1
            feature = m.get("feature")
            if not isinstance(feature, str) or not feature.startswith("mut-"):
                problems.append("E_MANIFEST %s: feature=%r" % (mid, feature))
                continue
            crates = m.get("crates")
            if not isinstance(crates, list) or not all(isinstance(c, str) for c in crates):
                problems.append("E_MANIFEST %s: crates phải là mảng chuỗi" % mid)
                continue
            for c in crates:
                covered.add((c, feature))
            sites = cfg_sites(root, feature)
            if sites == 0:
                problems.append("E_STALE %s: 0 điểm cfg `%s` trong kernel" % (mid, feature))
    decls = declarations(root)
    want = data.get("declarations")
    for crate, feature in sorted(decls):
        problems.append(
            "E_LEFTOVER khai báo (%s, %s): manifest là nguồn duy nhất — gỡ khỏi `Cargo.toml`"
            " (KT-403 r2, D2-259)"
            % (crate, feature)
        )
    if isinstance(want, int) and want != len(covered):
        problems.append(
            "E_MANIFEST covered=%d, manifest ghi declarations=%d" % (len(covered), want)
        )
    print(
        "# mutants lint: mutants=%d feature=%d declarations=%s covered=%d leftover=%d"
        " suites=%d problems=%d"
        % (
            len(data["mutant"]),
            n_feature,
            want if isinstance(want, int) else "?",
            len(covered),
            len(decls),
            len(suites),
            len(problems),
        )
    )
    for p in problems:
        print(p)
    return problems


# --------------------------------------------------------------------------- chạy một đột biến


KT407_TARGET_LINKS = (
    os.path.join("kernel", "target"),
    os.path.join("target"),
)



def _slot_signature(root):
    """Dấu hiệu **bố cục + commit** của cây nguồn — để slot `CARGO_TARGET_DIR` ấm không tái dùng
    hiện vật của bố cục cũ.

    Vì sao cần (`KT-468`, 2026-12-08): sau `KT-467` (`v2/*` → gốc), thư mục ấm
    `target-task/mut-slot-*` do lượt trước (bố cục `v2/…`) để lại khiến `cargo` coi một số gói là
    "còn mới" ⇒ 22/41 đột biến bị chấm `SURVIVED` oan (chạy đơn cùng đột biến: `KILLED`; xoá
    `target-task/mut-slot-*`: `KILLED`). Dấu hiệu đổi ⇒ **xoá** thư mục ấm trước khi dùng.
    """
    head = "unknown"
    try:
        head = subprocess.check_output(
            ["git", "-C", root, "rev-parse", "HEAD"], text=True, stderr=subprocess.DEVNULL
        ).strip()
    except Exception:  # noqa: BLE001 — không có git thì dấu hiệu vẫn tất định theo bố cục
        pass
    return "|".join((os.path.realpath(root), ",".join(COPY_ENTRIES), head))


def _ensure_slot_target(target_dir, root):
    """Bảo đảm `target_dir` thuộc **đúng** bố cục/commit hiện tại; lệch ⇒ dọn sạch (fail-closed)."""
    want = _slot_signature(root)
    stamp = os.path.join(target_dir, ".vifast-slot-layout")
    if os.path.isdir(target_dir):
        got = ""
        try:
            with open(stamp, "r", encoding="utf-8") as fh:
                got = fh.read().strip()
        except OSError:
            got = ""
        if got != want:
            shutil.rmtree(target_dir, ignore_errors=True)
    os.makedirs(target_dir, exist_ok=True)
    with open(stamp, "w", encoding="utf-8") as fh:
        fh.write(want + "\n")

def _copy_tree(root, dest, target_dir=None):
    """Bản sao **đủ để harness chạy**: ``, `spec/`, tệp gốc. Bỏ `target/`, `.git`.

    **KT-463** — bỏ thêm các cây con nặng **không phải đầu vào build/test** (`COPY_SKIP_REL`:
    `agent/JOURNAL`, `agent/archive`, `agent/reports`, `docs`; `docs/` gốc không còn
    trong `COPY_ENTRIES`). Nhờ vậy mỗi bản sao còn ~20 MB thay vì ~75 MB, và `git add -A` của
    `_git_snapshot` không còn quét 1.800 tệp nhật ký × 41 lượt.

    `target_dir` (KT-463) = `CARGO_TARGET_DIR` **của slot** đang chạy; `None` ⇒ như cũ (đọc biến
    môi trường) để `--selftest` và lời gọi cũ giữ nguyên hành vi.
    """
    os.makedirs(dest, exist_ok=True)
    root_abs = os.path.abspath(root)

    def _ignore(dirpath, names):
        rel = os.path.relpath(dirpath, root_abs).replace(os.sep, "/")
        drop = set()
        for name in names:
            if name in ("target", ".git"):
                drop.add(name)
                continue
            child = name if rel == "." else rel + "/" + name
            if child in COPY_SKIP_REL:
                drop.add(name)
        return drop

    for name in COPY_ENTRIES:
        src = os.path.join(root, name)
        if os.path.isdir(src):
            shutil.copytree(src, os.path.join(dest, name), ignore=_ignore, symlinks=False)
    for name in COPY_FILES:
        src = os.path.join(root, name)
        if os.path.isfile(src):
            shutil.copy2(src, os.path.join(dest, name))
    # **Nợ KT-407** — runner boot tìm ảnh ở `<repo>/kernel/target/...` và ảnh sản phẩm tìm
    # `vifast-fsutil` ở `<repo>/target/release/` (đường dẫn **cứng**). Khi các slot dùng
    # `CARGO_TARGET_DIR` dùng chung, bản sao không có hai đường dẫn đó ⇒ ĐỎ **giả** vì hạ tầng.
    # Cách tránh đã ghi trong KT-403: trỏ **bản sao** về target dir thật (không sửa cây thật).
    tgt = target_dir or os.environ.get("CARGO_TARGET_DIR")
    if tgt and os.path.isdir(tgt):
        for rel in KT407_TARGET_LINKS:
            path = os.path.join(dest, rel)
            os.makedirs(os.path.dirname(path), exist_ok=True)
            if not os.path.lexists(path):
                os.symlink(tgt, path)
    return dest


def apply_feature(copy_root, feature):
    """Lật cfg của **một** đột biến trên bản sao; trả số lần thay thế."""
    needle_not = CFG_NOT % feature
    needle = CFG_FEATURE % feature
    n = 0
    kernel = os.path.join(copy_root, "kernel")
    for dirpath, _dirnames, filenames in os.walk(kernel):
        for name in filenames:
            if not name.endswith(".rs"):
                continue
            path = os.path.join(dirpath, name)
            with open(path, "r", encoding="utf-8", errors="replace") as fh:
                text = fh.read()
            if needle not in text:
                continue
            new = text.replace(needle_not, "any()").replace(needle, "all()")
            if new != text:
                # `not()` đã bị thay trước nên `feature = "X"` chỉ còn ở nhánh đột biến.
                n += text.count(needle)
                with open(path, "w", encoding="utf-8") as fh:
                    fh.write(new)
    return n


def apply_patches(copy_root, patches):
    """Áp `patches` của `kind = "build"` lên **bản sao**; trả `(đã-áp, thiếu)`.

    Vì sao cần: đột biến `build` nằm sau `--cfg` do `build.rs` cấp (hoặc sau **đồ thị feature**
    của Cargo) — không có chuỗi `feature = "X"` nào trong `.rs` để lật. Bản sao nhận đúng bản vá
    mà cây thật **không** được phép có (D2-113F).
    """
    applied = 0
    missing = []
    for p in patches:
        path = os.path.join(copy_root, p["file"])
        if not os.path.isfile(path):
            missing.append("%s (thiếu tệp)" % p["file"])
            continue
        with open(path, "r", encoding="utf-8", errors="replace") as fh:
            text = fh.read()
        if p["find"] not in text:
            missing.append("%s (find không khớp)" % p["file"])
            continue
        with open(path, "w", encoding="utf-8") as fh:
            fh.write(text.replace(p["find"], p["replace"], 1))
        applied += 1
    return applied, missing


# **KT-408c** — danh tính git **cố định** cho cây tạm của bản sao: commit của mỗi lượt chạy không
# phụ thuộc `~/.gitconfig` của máy đo (và không phụ thuộc giờ chạy ⇒ cùng đầu vào, cùng commit).
GIT_NAME = "vifast-mutants"
GIT_EMAIL = "mutants@vifast.invalid"
GIT_DATE = "2026-01-01T00:00:00+0000"

# Hai **liên kết** target của KT-407 (`_copy_tree`) nằm trong gốc build-inputs (`kernel`,
# `target`). `.gitignore` gốc chỉ có `target/` (mẫu **thư mục**), mà git coi symlink là tệp ⇒
# phải ghim **đường dẫn** thì `git status` của bản sao mới sạch. Đây là tệp của **bản sao**, không
# phải cây thật, và `.gitignore` **không** nằm trong build-inputs (`VBREV_INPUT_FILES`) nên không
# đổi dấu vân tay.
GIT_IGNORE_EXTRA = (
    "# KT-408c: liên kết target của bản sao đột biến (KT-407) — không phải đầu vào build",
    "kernel/target",
    "target",
    "",
)


def _git_snapshot(root, copy_root, label):
    """Tạo **git tree tạm trong bản sao** để cổng `rev-gate` (KT-86/KT-89) thấy `dirty=0` thật.

    Vì sao cần (KT-403 §Phát hiện 1): `_copy_tree` cố ý bỏ `.git`; suite `ktest-riscv64` gọi
    `test/boot/ktest.sh`, mà bước `rev-gate` đòi ảnh chứng minh được nguồn gốc
    (`vbrev_toplevel` + `git status` trên tập build-inputs). Bản sao không có git ⇒
    `REV-GATE: REFUSE reason=no-git` ⇒ runner `exit 3` **trước** khi chạy QEMU ⇒ mọi đột biến
    riscv64 bị chấm `E_WRONG-REASON` dù bộ kiểm có răng.

    Cách làm **không nới cổng**: commit **đúng nội dung đã đột biến** vào một kho git mới trong
    bản sao. `build.rs` tính `# build: algo=… inputs=… dirty=0` **trong bản sao** (fingprint =
    `git ls-tree -r HEAD` của `kernel`/`lib`/`user` + tệp ghim, tức **nội dung đã đột
    biến**), rồi `rev-gate` tính lại **cùng** công thức trên **cùng** cây ⇒ khớp thật. Không
    miễn trừ, không sửa `build-rev.sh`, không đụng cây thật (D2-113F).

    Trả `(ok, detail)`; lỗi git ⇒ `(False, lý-do)` và lượt chạy vẫn tiếp (verdict sẽ tự khai
    `E_WRONG-REASON` — không bịa KILLED).
    """
    git = shutil.which("git")
    if not git:
        return False, "no-git-binary"
    # Chốt an toàn: bản sao **không được** có sẵn `.git` (kể cả tệp `gitdir:` của worktree liên
    # kết). `_copy_tree` đã bỏ `.git`, nhưng nếu ai đó đổi `COPY_ENTRIES`/copy tay mà để lọt thì
    # `git init`+`commit` dưới đây sẽ ghi vào **kho của cây thật** — đúng tai nạn phải chặn bằng
    # cấu trúc, không bằng lời nhắc. Thà mất verdict (E_WRONG-REASON) còn hơn bẩn kho thật.
    if os.path.lexists(os.path.join(copy_root, ".git")):
        return False, "copy-has-git"
    # Copy `.gitignore` gốc rồi ghim thêm hai liên kết target của bản sao.
    ignore = os.path.join(copy_root, ".gitignore")
    try:
        src_ignore = os.path.join(root, ".gitignore")
        lines = []
        if os.path.isfile(src_ignore):
            with open(src_ignore, "r", encoding="utf-8", errors="replace") as fh:
                lines.append(fh.read().rstrip("\n"))
        lines.extend(GIT_IGNORE_EXTRA)
        with open(ignore, "w", encoding="utf-8") as fh:
            fh.write("\n".join(line for line in lines if line is not None) + "\n")
    except OSError as exc:  # noqa: BLE001
        return False, "gitignore: %s" % exc

    env = dict(os.environ)
    # Không bao giờ đóng giả lead (hook `vifast-guard`); cây tạm không có hook, nhưng vẫn chặn.
    env.pop("VIFAST_ROLE", None)
    env["GIT_AUTHOR_DATE"] = GIT_DATE
    env["GIT_COMMITTER_DATE"] = GIT_DATE
    env["GIT_AUTHOR_NAME"] = GIT_NAME
    env["GIT_AUTHOR_EMAIL"] = GIT_EMAIL
    env["GIT_COMMITTER_NAME"] = GIT_NAME
    env["GIT_COMMITTER_EMAIL"] = GIT_EMAIL
    env["GIT_CONFIG_NOSYSTEM"] = "1"
    env["GIT_OPTIONAL_LOCKS"] = "0"
    cfg = (
        "-c", "user.name=" + GIT_NAME,
        "-c", "user.email=" + GIT_EMAIL,
        "-c", "commit.gpgsign=false",
        "-c", "tag.gpgsign=false",
        "-c", "core.hooksPath=/dev/null",
        "-c", "init.defaultBranch=main",
    )
    steps = (
        ("init", (git,) + cfg + ("init", "-q")),
        ("add", (git,) + cfg + ("add", "-A",)),
        ("commit", (git,) + cfg + ("commit", "-q", "--no-gpg-sign",
                                   "-m", "mutant " + label)),
    )
    for name, cmd in steps:
        try:
            proc = subprocess.run(
                list(cmd), cwd=copy_root, env=env, capture_output=True, text=True, timeout=600
            )
        except (OSError, subprocess.TimeoutExpired) as exc:  # noqa: BLE001
            return False, "git-%s: %s" % (name, exc)
        if proc.returncode != 0:
            tail = (_as_text(proc.stdout) + _as_text(proc.stderr)).strip().splitlines()[-1:]
            return False, "git-%s rc=%d %s" % (name, proc.returncode, tail[0] if tail else "")
    return True, "HEAD"


def _as_text(chunk):
    """Chuẩn hoá **một nguồn** đầu ra `subprocess` ⇒ `str`.

    `text=True` làm `proc.stdout/stderr` là `str`, **nhưng** `TimeoutExpired.stdout/stderr` là
    **bytes** (CPython `Popen._check_timeout` nối `stdout_seq` thô, *trước* khi giải mã) và là
    `None` khi chưa có đầu ra. Vì thế biểu thức `(exc.stdout or "") + (exc.stderr or "")` ném
    `TypeError: can't concat str to bytes` khi **một** bên rỗng (bên rỗng thành `str ""`), làm
    chết cả lượt `v2 mutants --all` giữa chừng (sự cố Giờ Cao điểm 2026-11-27, `ktest.sh` timeout
    1800 s: stdout rỗng, stderr bytes). Mọi chỗ cộng `stdout`/`stderr` phải đi qua hàm này.
    """
    if chunk is None:
        return ""
    if isinstance(chunk, bytes):
        return chunk.decode("utf-8", "replace")
    return chunk


def _child_env(extra_env=None):
    """Môi trường cho **mọi** lệnh suite (giữ nguyên bất biến cũ, thêm PATH của `cargo`).

    **KT-463** — `cargo` không có trong PATH mặc định của phiên chạy (`/opt/homebrew/bin:…`);
    trước đây suite `cargo test …` chết `rc=127` và bị chấm `E_WRONG-REASON`/`SURVIVED` oan. Luôn
    chèn `$HOME/.cargo/bin` (nếu tồn tại) vào **đầu** PATH — giống `ktest.sh` đã làm. Không đổi
    bất kỳ lệnh test nào, chỉ đổi môi trường tìm binary.
    """
    env = dict(os.environ)
    if extra_env:
        env.update({k: str(v) for k, v in extra_env.items() if v is not None})
    path = env.get("PATH") or os.defpath
    if os.path.isdir(CARGO_BIN_DIR) and CARGO_BIN_DIR not in path.split(os.pathsep):
        path = CARGO_BIN_DIR + os.pathsep + path
    env["PATH"] = path
    env["GIT_OPTIONAL_LOCKS"] = "0"  # git chỉ đọc (build-rev.sh) — không ghi .git
    env.pop("VIFAST_ROLE", None)  # không bao giờ đóng giả lead
    # **KT-403 r2** — chạy trong `v2 nightly`: cha **đã giữ** khoá máy đo và uỷ quyền
    # (`V2_MEASURE_LOCK_DELEGATED_BY`). Runner chỉ-đọc (`product-riscv64.sh`) không thấy uỷ quyền
    # nên chỉ hiểu cờ `off`; nightly chạy tuần tự từng bước nên không có phép đo nào chồng nhau.
    if env.get("V2_MEASURE_LOCK_DELEGATED_BY"):
        env["V2_MEASURE_LOCK"] = "off"
    return env


def _cargo_path():
    """Đường dẫn `cargo` theo **đúng** PATH mà lệnh con sẽ nhận (rỗng nếu không có)."""
    return shutil.which("cargo", path=_child_env()["PATH"])


def _run_command(cmd, cwd, timeout, extra_env=None):
    env = _child_env(extra_env)
    t0 = time.time()
    try:
        proc = subprocess.run(
            ["bash", "-c", cmd],
            cwd=cwd,
            env=env,
            capture_output=True,
            text=True,
            timeout=timeout,
        )
        return proc.returncode, _as_text(proc.stdout) + _as_text(proc.stderr), time.time() - t0
    except subprocess.TimeoutExpired as exc:
        # **KT-403 r3** — chuẩn hoá **từng** vế trước khi cộng; `isinstance(out, bytes)` sau phép
        # cộng là vô dụng vì `TypeError` ném ngay tại dấu `+` khi một vế rỗng (`""`).
        out = _as_text(exc.stdout) + _as_text(exc.stderr)
        return 124, out, time.time() - t0


def run_mutant(root, mutant, suites, args, target_dir=None, extra_env=None):
    """Trả `(verdict, rc, marker_ok, detail, elapsed)`.

    **KT-463** — `target_dir`/`extra_env` là **của slot** đang chạy: bản sao được trỏ về
    `CARGO_TARGET_DIR` ấm của slot (`target-task/mut-slot-N`) và suite nhận thêm
    `CARGO_TARGET_DIR`/`CARGO_BUILD_JOBS`/`V2_INFRA_FOREIGN_ALLOW` của slot. `None`/rỗng ⇒ hành
    vi cũ (dùng cho `--selftest` và lời gọi một đột biến không qua lịch slot).
    """
    mid = mutant["id"]
    if not mutant.get("wired"):
        return "E_UNWIRED", None, False, mutant.get("why", ""), 0.0
    suite = suites[mutant["suite"]]
    cmd = suite["command"]
    # **KT-403 r2** — `marker` riêng của mục (nếu có) thay marker chung của suite: một runner
    # nhiều ca (vd `ktest-aarch64`) thì "ĐỎ đúng lý do" phải chỉ đúng dấu hiệu của đột biến, không
    # phải bất kỳ `not ok` nào (nếu không, đỏ do hạ tầng cũng bị tính là KILLED).
    marker = mutant.get("marker") or suite["marker"]
    kind = mutant["kind"]
    if kind in ("feature", "build"):
        copy_root = os.path.join(args.scratch, "mut-" + re.sub(r"[^A-Za-z0-9_-]", "_", mid))
        if target_dir:
            _ensure_slot_target(target_dir, root)
        _copy_tree(root, copy_root, target_dir)
        if kind == "feature":
            sites = apply_feature(copy_root, mutant["feature"])
            if sites == 0:
                return "E_STALE", None, False, "0 điểm cfg `%s`" % mutant["feature"], 0.0
            detail = "copy=%s sites=%d" % (copy_root, sites)
        else:
            applied, missing = apply_patches(copy_root, mutant.get("patches") or [])
            if missing or applied == 0:
                return (
                    "E_STALE",
                    None,
                    False,
                    "patch không khớp: %s" % ("; ".join(missing) or "rỗng"),
                    0.0,
                )
            detail = "copy=%s patches=%d" % (copy_root, applied)
        # **KT-408c** — commit **bản sao ĐÃ đột biến** vào git tree tạm (sau `apply_*`, trước khi
        # chạy suite) để `rev-gate` (KT-86/KT-89) thấy `rev=HEAD` + `dirty=0` **thật** — không
        # miễn trừ, không nới cổng. `script` không cần: nó tự bảo vệ cây thật.
        snap_ok, snap_detail = _git_snapshot(root, copy_root, mid)
        detail += " git=%s" % ("HEAD" if snap_ok else snap_detail)
        cwd = copy_root
    else:
        cwd = root
        detail = "cwd=repo (script tự bảo vệ cây thật)"
    rc, out, elapsed = _run_command(cmd, cwd, args.timeout, extra_env)
    marker_ok = re.search(marker, out, re.MULTILINE) is not None
    if mutant["expect"] == "pass":
        verdict = "KILLED" if (rc == 0 and marker_ok) else ("E_WRONG-REASON" if rc == 0 else "SURVIVED")
    elif rc != 0 and marker_ok:
        verdict = "KILLED"
    elif rc == 0:
        verdict = "SURVIVED"
    else:
        verdict = "E_WRONG-REASON"
    log = os.path.join(args.scratch, mid + ".log")
    with open(log, "w", encoding="utf-8") as fh:
        fh.write(out)
    detail += " rc=%d marker=%s log=%s" % (rc, "ok" if marker_ok else "KHONG", log)
    return verdict, rc, marker_ok, detail, elapsed


# --------------------------------------------------------------------------- lịch chạy song song (KT-463)


def _is_qemu(mutant):
    """Đột biến có cần **mở QEMU** không (phân xô theo `suite`, xem `QEMU_SUITES`)."""
    return mutant.get("suite") in QEMU_SUITES


def _plan_slots(selected, jobs, ncpu=None):
    """Chia việc thành slot song song — **2 xô**: `host-test` / `cần-QEMU` (KT-463).

    Trả `(slots, meta)`, trong đó `slots = [(slot_index, [mutant, ...]), ...]` và `meta` gồm số
    slot từng xô + `CARGO_BUILD_JOBS` từng xô.

    Bất biến:
      * `--jobs 1` (hoặc 1 đột biến) ⇒ **đúng 1 slot, đúng thứ tự manifest** (hành vi cũ).
      * QEMU ≤ `min(QEMU_MAX_PARALLEL, ncpu // 4)` — `AGENTS.md` §9 (≤ 3 QEMU song song). QEMU
        cần ≥ 2 nhân/slot mới đáng chạy song song (mỗi QEMU 1 nhân + build 1 nhân).
      * **Nhóm `QEMU_PORT_SHARED` không bị chia giữa hai slot** (hai runner cùng dựng TCP server
        `127.0.0.1:45678`; va chạm sinh `not ok` trong lượt vốn đã ĐỎ ⇒ nguy cơ KILLED giả).
        Trong slot đó `product-riscv64` chạy **sau** mọi `ktest-aarch64`.
      * Host **không** tranh CPU với phép đo QEMU: khi có xô QEMU, số slot host ≤ `ncpu // 6` và
        `CARGO_BUILD_JOBS` của host = nửa của QEMU. `qg_infra` của `ktest.sh`/`product-riscv64.sh`
        đòi `loadavg_1m ≤ ncpu` (D2-116) — vượt ngưỡng là phép đo **KHÔNG HỢP LỆ**, đột biến bị
        chấm `E_WRONG-REASON` oan.
      * Khi **không** chọn đột biến QEMU nào (vd chạy 3 mục host), host được dùng `--jobs` slot.
    """
    ncpu = ncpu or (os.cpu_count() or 2)
    if jobs <= 1 or len(selected) <= 1:
        # Một slot: **không** siết luồng biên dịch (đúng như trước KT-463, cargo tự chọn -j);
        # siết ở đây chỉ làm chậm mà không bảo vệ phép đo nào (chỉ 1 QEMU).
        loose = max(1, ncpu - 1)
        return [(1, list(selected))], {
            "qemu_slots": 0,
            "host_slots": 1,
            "qemu_jobs": loose,
            "host_jobs": loose,
        }
    qemu_mutants = [m for m in selected if _is_qemu(m)]
    host_mutants = [m for m in selected if not _is_qemu(m)]
    q_slots = 0
    q_bins = []
    if qemu_mutants:
        # **KT-463 sửa hồi quy (2026-12-07 23:15)** — mọi suite QEMU của manifest đều bind
        # `127.0.0.1:45678` (xem `run-*.sh`): chạy >1 slot QEMU song song làm kẻ thua **thoát 0
        # sớm** ⇒ 21/41 đột biến bị chấm `SURVIVED` oan (đã tái hiện: chạy đơn thì `KILLED`).
        # Vì vậy mặc định **1 slot QEMU**; muốn thử song song phải bật `V2_MUT_QEMU_SLOTS`
        # và chỉ sau khi runner bind cổng riêng theo slot (chưa làm — ngoài phạm vi `KT-463`).
        _ov = os.environ.get("V2_MUT_QEMU_SLOTS", "").strip()
        if _ov:
            try:
                _ovn = int(_ov)
            except ValueError:
                _ovn = 1
            planned = max(1, min(QEMU_MAX_PARALLEL, _ovn, len(qemu_mutants)))
        else:
            planned = 1
        # Nhóm dùng chung cổng 45678 là **đơn vị không chia** (đặt ở slot 1, `product` cuối);
        # các đột biến QEMU còn lại xếp vào slot có **tổng trọng số thời gian** nhỏ nhất
        # (`QEMU_COST_S`): `ktest-x86_64` nặng gấp ~5 lần `ktest-aarch64`, chia đều theo **số mục**
        # sẽ để một slot ôm toàn x86 và thành đường găng. Tie-break theo chỉ số slot (ổn định).
        bins = [[] for _ in range(planned)]
        loads = [0] * planned
        port = [m for m in qemu_mutants if m.get("suite") in QEMU_PORT_SHARED]
        rest = [m for m in qemu_mutants if m.get("suite") not in QEMU_PORT_SHARED]
        if port:
            port = [m for m in port if m.get("suite") != "product-riscv64"] + [
                m for m in port if m.get("suite") == "product-riscv64"
            ]
            bins[0].extend(port)
            loads[0] = sum(_qemu_cost(m) for m in port)
        # **LPT** (largest-processing-time first): xếp mục **nặng nhất trước** vào slot nhẹ nhất
        # — với ràng buộc nhóm cổng ở slot 1, đây là cách cân bằng sát tối ưu mà vẫn tất định.
        for _pos, mutant in sorted(enumerate(rest), key=lambda p: (-_qemu_cost(p[1]), p[0])):
            index = min(range(planned), key=lambda i: (loads[i], i))
            bins[index].append(mutant)
            loads[index] += _qemu_cost(mutant)
        q_bins = [slot for slot in bins if slot]
        q_slots = len(q_bins)  # nhóm ít hơn `planned` ⇒ bớt slot rỗng
    h_slots = 0
    q_jobs = h_jobs = 1
    # Ngân sách luồng biên dịch: chừa 2 nhân cho QEMU + tiến trình harness, chia đều.
    # Mỗi slot QEMU ≤ ncpu/4 luồng build (3 slot ⇒ ≤ 6 luồng): tổng load khi cả 3 slot cùng
    # build vẫn dưới `ncpu` — điều kiện để `qg_infra` không chấm phép đo KHÔNG HỢP LỆ.
    if host_mutants:
        if q_slots == 0:
            h_slots = min(max(1, jobs), len(host_mutants))
            h_jobs = max(1, ncpu // max(1, h_slots))
        else:
            h_slots = min(max(1, jobs - q_slots), max(1, ncpu // 6), len(host_mutants))
            base_jobs = max(1, (ncpu - 2) // max(1, q_slots + h_slots))
            q_jobs = max(1, min(base_jobs, max(1, (ncpu - 2) // 4)))
            h_jobs = max(1, base_jobs // 2)
    elif q_slots:
        base_jobs = max(1, (ncpu - 2) // q_slots)
        q_jobs = max(1, min(base_jobs, max(1, (ncpu - 2) // 4)))
    slots = []
    for index, mutants in enumerate(q_bins, 1):
        slots.append((index, mutants))
    if h_slots:
        start = len(slots)
        for i in range(h_slots):
            slots.append((start + i + 1, []))
        for pos, mutant in enumerate(host_mutants):
            slots[start + pos % h_slots][1].append(mutant)
    slots = [slot for slot in slots if slot[1]]
    return slots, {
        "qemu_slots": q_slots,
        "host_slots": h_slots,
        "qemu_jobs": q_jobs,
        "host_jobs": h_jobs,
    }



def _slot_target(root, index, target_base=None):
    """`CARGO_TARGET_DIR` **ấm** của slot: `<repo>/target-task/mut-slot-<n>` (KT-463)."""
    base = target_base or os.path.join(root, "target-task")
    return os.path.join(base, "mut-slot-%d" % index)


def _slot_env(index, meta):
    """Môi trường riêng của slot: `CARGO_BUILD_JOBS` + ngân sách QEMU lạ cho `qg_infra`."""
    if index <= meta["qemu_slots"]:
        env = {"CARGO_BUILD_JOBS": str(meta["qemu_jobs"])}
        if meta["qemu_slots"] > 1:
            try:
                current = int(os.environ.get("V2_INFRA_FOREIGN_ALLOW") or 0)
            except ValueError:
                current = 0
            # Cổng T1/T2 đặt 2 cho 3 làn QEMU (`gate.sh`); ở đây là các slot QEMU anh em.
            env["V2_INFRA_FOREIGN_ALLOW"] = str(max(current, meta["qemu_slots"] - 1))
        return env
    return {"CARGO_BUILD_JOBS": str(meta["host_jobs"])}


def _run_parallel(root, selected, suites, args, jobs=1, target_base=None):
    """Chạy `selected` trên các slot song song, **in kết quả đúng thứ tự manifest**.

    Mỗi slot giữ `CARGO_TARGET_DIR` riêng (ấm giữa các đột biến của slot). Kết quả được gom theo
    id rồi in khi **tiền tố đã xong** — log ổn định/so sánh được giữa hai lượt chạy, không phụ
    thuộc thread nào xong trước (KT-463).

    Trả `(results, meta, slot_count)`; `results[id] = (verdict, rc, marker_ok, detail, elapsed)`.
    """
    slots, meta = _plan_slots(selected, jobs)
    results = {}
    errors = []
    lock = threading.Lock()
    next_index = [0]

    def _emit_locked():
        while next_index[0] < len(selected):
            mutant = selected[next_index[0]]
            item = results.get(mutant["id"])
            if item is None:
                return
            verdict, _rc, _mk, detail, elapsed = item
            print(
                "%s - %s: %s (%.1f s) %s"
                % (
                    "ok" if verdict == "KILLED" else "not ok",
                    mutant["id"],
                    verdict,
                    elapsed,
                    detail,
                ),
                flush=True,
            )
            next_index[0] += 1

    def _worker(index, mutants, slot_env):
        target = _slot_target(root, index, target_base)
        for mutant in mutants:
            try:
                item = run_mutant(root, mutant, suites, args, target, slot_env)
            except BaseException as exc:  # noqa: BLE001 — dội lỗi ra main sau khi join
                with lock:
                    errors.append(exc)
                return
            with lock:
                results[mutant["id"]] = item
                _emit_locked()

    threads = []
    for index, mutants in slots:
        thread = threading.Thread(
            target=_worker,
            args=(index, mutants, _slot_env(index, meta)),
            name="mut-slot-%d" % index,
        )
        thread.start()
        threads.append(thread)
    for thread in threads:
        thread.join()
    if errors:
        raise errors[0]
    return results, meta, len(slots)


# --------------------------------------------------------------------------- selftest

MINI_LIB = """\
// SPDX-License-Identifier: MIT OR Apache-2.0
#[cfg(not(feature = "mut-demo"))]
pub fn f() -> u32 {
    0
}
#[cfg(feature = "mut-demo")]
pub fn f() -> u32 {
    1
}
"""

ORACLE_RED = """\
#!/usr/bin/env bash
if grep -q 'cfg(all())' kernel/vifast-plat-demo/src/lib.rs; then
    echo "not ok 1 - demo: đột biến bị bắt"
    exit 1
fi
echo "ok 1 - demo"
exit 0
"""

ORACLE_GREEN = "#!/usr/bin/env bash\necho 'ok 1 - demo'\nexit 0\n"

ORACLE_WRONG = "#!/usr/bin/env bash\necho 'lỗi hạ tầng khác'\nexit 1\n"

# **KT-463** — oracle cho ca "thứ tự in song song": tham số là số giây ngủ, dùng để **ép** thứ tự
# hoàn thành lệch thứ tự manifest (ca `_selftest_parallel_order`).
MINI_SLEEP = "#!/usr/bin/env bash\nsleep \"${1:-0}\"\necho 'ok 1 - ngu demo'\nexit 0\n"

# `kind = "build"`: đột biến nằm sau `--cfg` do `build.rs` cấp ⇒ oracle đọc **bản sao** của
# `build.rs` và chỉ ĐỎ khi bản vá đã bật nhánh đột biến (`if true {`).
MINI_BUILD_RS = """\
// SPDX-License-Identifier: MIT OR Apache-2.0
fn feature(name: &str) -> bool {
    std::env::var_os(format!("CARGO_FEATURE_{name}")).is_some()
}
fn main() {
    if feature("MUT_DEMO_BUILD") {
        println!("cargo:rustc-cfg=mut_demo_build");
    }
}
"""

ORACLE_BUILD = """\
#!/usr/bin/env bash
if grep -q 'if true {' kernel/vifast-plat-demo/build.rs; then
    echo "not ok 1 - build: đột biến `--cfg` bị bắt"
    exit 1
fi
echo "ok 1 - build"
exit 0
"""


def _mini_manifest():
    return {
        "version": 1,
        "suite": [
            {"id": "red", "command": "bash test/oracle/oracle-red.sh", "marker": "^not ok "},
            {"id": "green", "command": "bash test/oracle/oracle-green.sh", "marker": "^not ok "},
            {"id": "wrong", "command": "bash test/oracle/oracle-wrong.sh", "marker": "^not ok "},
            {"id": "pass", "command": "bash test/oracle/oracle-green.sh", "marker": "^ok 1"},
            {"id": "build-red", "command": "bash test/oracle/oracle-build.sh", "marker": "^not ok "},
        ],
        "mutant": [
            {
                "id": "mut-demo",
                "kind": "feature",
                "feature": "mut-demo",
                "archs": ["host"],
                "crates": ["vifast-plat-demo"],
                "suite": "red",
                "expect": "red",
                "wired": True,
            },
            {
                "id": "mut-ghost",
                "kind": "feature",
                "feature": "mut-ghost",
                "archs": ["host"],
                "crates": ["vifast-plat-demo"],
                "suite": "red",
                "expect": "red",
                "wired": True,
            },
            {
                "id": "mut-survive",
                "kind": "feature",
                "feature": "mut-demo",
                "archs": ["host"],
                "crates": ["vifast-plat-demo"],
                "suite": "green",
                "expect": "red",
                "wired": True,
            },
            {
                "id": "mut-wrong",
                "kind": "feature",
                "feature": "mut-demo",
                "archs": ["host"],
                "crates": ["vifast-plat-demo"],
                "suite": "wrong",
                "expect": "red",
                "wired": True,
            },
            {
                "id": "green-pass",
                "kind": "script",
                "suite": "pass",
                "expect": "pass",
                "wired": True,
            },
            {
                "id": "mut-demo-build",
                "kind": "build",
                "feature": "mut-demo-build",
                "archs": ["host"],
                "crates": ["vifast-plat-demo"],
                "patches": [
                    {
                        "file": "kernel/vifast-plat-demo/build.rs",
                        "find": 'if feature("MUT_DEMO_BUILD") {',
                        "replace": "if true {",
                    }
                ],
                "suite": "build-red",
                "expect": "red",
                "wired": True,
            },
            {
                "id": "mut-build-ghost",
                "kind": "build",
                "feature": "mut-build-ghost",
                "archs": ["host"],
                "crates": ["vifast-plat-demo"],
                "patches": [
                    {
                        "file": "kernel/vifast-plat-demo/build.rs",
                        "find": "if KHONG_CO_DONG_NAY {",
                        "replace": "if true {",
                    }
                ],
                "suite": "build-red",
                "expect": "red",
                "wired": True,
            },
            {
                "id": "unwired",
                "kind": "script",
                "suite": "pass",
                "expect": "pass",
                "wired": False,
                "why": "ca minh hoạ `E_UNWIRED`",
            },
        ],
    }


def _mini_tree(base):
    lib = os.path.join(base, "kernel", "vifast-plat-demo", "src", "lib.rs")
    os.makedirs(os.path.dirname(lib), exist_ok=True)
    with open(lib, "w", encoding="utf-8") as fh:
        fh.write(MINI_LIB)
    with open(os.path.join(base, "kernel", "vifast-plat-demo", "build.rs"), "w") as fh:
        fh.write(MINI_BUILD_RS)
    with open(os.path.join(base, "kernel", "vifast-plat-demo", "Cargo.toml"), "w") as fh:
        fh.write('[package]\nname = "vifast-plat-demo"\nversion = "0.1.0"\n')
    for name, body in (("oracle-red.sh", ORACLE_RED), ("oracle-green.sh", ORACLE_GREEN),
                       ("oracle-wrong.sh", ORACLE_WRONG),
                       ("oracle-build.sh", ORACLE_BUILD),
                       ("sleep.sh", MINI_SLEEP)):
        path = os.path.join(base, "test", "oracle", name)
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "w", encoding="utf-8") as fh:
            fh.write(body)
        os.chmod(path, 0o755)
    # **KT-463** — cây con **nặng** phải bị `_copy_tree` loại, còn `agent/*.md` + tệp build/test
    # phải được giữ. `docs/` gốc không còn trong `COPY_ENTRIES` (ca `_selftest_copy_guard` kiểm).
    for rel, body in (
        ("agent/JOURNAL/kt99.log", "nhat-ky\n"),
        ("agent/archive/cu.md", "luu-tru\n"),
        ("agent/reports/r.md", "bao-cao\n"),
        ("agent/STATE.md", "trang-thai\n"),
        ("docs/k6-machine-rules.md", "luat\n"),
        ("docs/v2/ViFastOS-v2-thiet-ke.md", "thiet-ke\n"),
    ):
        path = os.path.join(base, rel)
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "w", encoding="utf-8") as fh:
            fh.write(body)


def _hash_tree(root):
    import hashlib

    h = hashlib.sha256()
    for dirpath, _dirnames, filenames in os.walk(root):
        for name in sorted(filenames):
            path = os.path.join(dirpath, name)
            h.update(os.path.relpath(path, root).encode())
            with open(path, "rb") as fh:
                h.update(fh.read())
    return h.hexdigest()


class _Args:
    def __init__(self, scratch, timeout):
        self.scratch = scratch
        self.timeout = timeout


def _selftest_copy_guard(mini, base):
    """**KT-463** — bản sao **không** chứa cây nặng, **có** tệp build/test + `agent/*.md`.

    Đây là đỏ-trước cho rủi ro lớn nhất của việc cắt bản sao: cắt quá tay ⇒ suite thiếu đầu vào.
    """
    out = os.path.join(base, "copy-check")
    _copy_tree(mini, out)
    bad = []
    for rel in ("agent/JOURNAL", "agent/archive", "agent/reports", "docs", "docs"):
        if os.path.lexists(os.path.join(out, rel)):
            bad.append("còn %s" % rel)
    for rel in (
        "agent/STATE.md",
        "kernel/vifast-plat-demo/src/lib.rs",
        "kernel/vifast-plat-demo/build.rs",
        "test/oracle/oracle-red.sh",
        "test/oracle/sleep.sh",
    ):
        if not os.path.isfile(os.path.join(out, rel)):
            bad.append("thiếu %s" % rel)
    return (not bad, "; ".join(bad) or "bỏ 5 cây nặng, giữ tệp build/test")


def _selftest_parallel_order(mini, base):
    """**KT-463** — kết quả in **đúng thứ tự manifest** dù thread hoàn thành lệch thứ tự."""
    suites = {
        "cham": {"id": "cham", "command": "bash test/oracle/sleep.sh 0.5",
                 "marker": "^ok 1"},
        "nhanh": {"id": "nhanh", "command": "bash test/oracle/sleep.sh 0",
                  "marker": "^ok 1"},
    }
    chosen = [
        {"id": "ngu-cham", "kind": "script", "suite": "cham", "expect": "pass", "wired": True},
        {"id": "ngu-nhanh-1", "kind": "script", "suite": "nhanh", "expect": "pass", "wired": True},
        {"id": "ngu-nhanh-2", "kind": "script", "suite": "nhanh", "expect": "pass", "wired": True},
        {"id": "ngu-nhanh-3", "kind": "script", "suite": "nhanh", "expect": "pass", "wired": True},
    ]
    scratch = os.path.join(base, "order-scratch")
    os.makedirs(scratch)
    case_args = _Args(scratch, 30)
    buf = io.StringIO()
    with contextlib.redirect_stdout(buf):
        results, meta, slot_count = _run_parallel(
            mini, chosen, suites, case_args, jobs=3, target_base=os.path.join(base, "slots")
        )
    printed = []
    for line in buf.getvalue().splitlines():
        if line.startswith(("ok ", "not ok ")):
            printed.append(line.split(" - ", 1)[1].split(":", 1)[0])
    want = [m["id"] for m in chosen]
    verdicts = [results.get(m["id"], ("?",))[0] for m in chosen]
    ok = printed == want and all(v == "KILLED" for v in verdicts)
    return ok, "in=%r muốn=%r slots=%d qemu=%d host=%d" % (
        printed, want, slot_count, meta["qemu_slots"], meta["host_slots"])


def _selftest_buckets():
    """**KT-463** — phân xô QEMU đúng, trần ≤ 3 slot, nhóm cổng 45678 **không** bị chia."""
    cases = (
        ("ktest-riscv64", True),
        ("ktest-iommu", True),
        ("product-riscv64", True),
        ("product-graph", False),
        ("core-host", False),
        ("selfbreak", False),
    )
    bad = [sid for sid, want in cases if _is_qemu({"suite": sid}) != want]
    fake = [{"id": "q%d" % i, "suite": "ktest-riscv64", "wired": True} for i in range(10)]
    slots, meta = _plan_slots(fake, 64, ncpu=64)
    if meta["qemu_slots"] > QEMU_MAX_PARALLEL:
        bad.append("qemu_slots=%d>%d" % (meta["qemu_slots"], QEMU_MAX_PARALLEL))
    if any(len(slot[1]) == 0 for slot in slots):
        bad.append("slot rỗng")
    # Kịch bản giống `--all`: 7 aarch64 + 1 product (cùng cổng 45678) + 8 x86 + 7 riscv/iommu.
    # Nhóm cổng phải nằm trọn một slot, nếu không hai runner cùng bind 127.0.0.1:45678 ⇒
    # `mut-no-netsrv` đỏ oan (E_WRONG-REASON) — đúng lỗi mà ca này chặn hồi quy.
    fake2 = []
    for suite, count in (
        ("ktest-aarch64", 7),
        ("product-riscv64", 1),
        ("ktest-x86_64", 8),
        ("ktest-riscv64", 6),
        ("ktest-iommu", 1),
    ):
        for i in range(count):
            fake2.append({"id": "%s-%d" % (suite, i), "suite": suite, "wired": True})
    slots2, meta2 = _plan_slots(fake2, 64, ncpu=64)
    port_slots = set()
    for index, mutants in slots2:
        for mutant in mutants:
            if mutant["suite"] in QEMU_PORT_SHARED:
                port_slots.add(index)
    if len(port_slots) != 1:
        bad.append("nhóm cổng 45678 chia %d slot: %r" % (len(port_slots), sorted(port_slots)))
    if meta2["qemu_slots"] > QEMU_MAX_PARALLEL:
        bad.append("qemu_slots2=%d>%d" % (meta2["qemu_slots"], QEMU_MAX_PARALLEL))
    # Cân bằng theo **trọng số thời gian**: lệch > 1,5× trung bình ⇒ một slot ôm toàn suite nặng
    # (đúng lỗi chia-đều-theo-số-mục mà `QEMU_COST_S` sửa).
    loads = {index: sum(_qemu_cost(m) for m in mutants) for index, mutants in slots2}
    if loads:
        mean = sum(loads.values()) / float(len(loads))
        if max(loads.values()) > mean * 1.5:
            bad.append("lệch tải %r (trung bình %.0f)" % (sorted(loads.values()), mean))
    return (not bad, "sai=%r qemu_slots=%d/%d tải=%r"
            % (bad, meta["qemu_slots"], meta2["qemu_slots"], sorted(loads.values())))


def run_selftest(root, args):
    base = tempfile.mkdtemp(prefix="kt403-mutants-", dir="/tmp")
    data = _mini_manifest()
    suites = suites_by_id(data)
    case_args = _Args(os.path.join(base, "scratch"), 120)
    os.makedirs(case_args.scratch)
    _mini_tree(os.path.join(base, "mini"))
    mini = os.path.join(base, "mini")
    before = _hash_tree(mini)
    cases = [
        ("mut-demo", "KILLED", "đột biến bị bắt (đỏ + marker)"),
        ("mut-ghost", "E_STALE", "0 điểm cfg ⇒ E_STALE"),
        ("mut-survive", "SURVIVED", "lệnh XANH ⇒ SURVIVED (lỗ hổng bộ kiểm)"),
        ("mut-wrong", "E_WRONG-REASON", "đỏ vì lý do khác ⇒ E_WRONG-REASON"),
        ("mut-demo-build", "KILLED", "kind=build: patch `--cfg` trên bản sao bị bắt"),
        ("mut-build-ghost", "E_STALE", "kind=build: `find` không khớp ⇒ E_STALE"),
        ("green-pass", "KILLED", "script expect=pass, marker khớp ⇒ KILLED"),
        ("unwired", "E_UNWIRED", "wired=false ⇒ E_UNWIRED"),
    ]
    by_id = {m["id"]: m for m in data["mutant"]}
    # **KT-403 r3** — đỏ-trước cho lỗi `str`/`bytes` của `_run_command`. `TimeoutExpired.stdout`
    # và `.stderr` là **bytes** (CPython nối `stdout_seq` thô trước khi giải mã) và là `None`/rỗng
    # khi một vế không có đầu ra ⇒ `(exc.stdout or "") + (exc.stderr or "")` cộng `str ""` với
    # `bytes` và ném `TypeError: can't concat str to bytes`, giết cả lượt `--all`. Hai ca đầu
    # dựng **đúng** hai hướng của lỗi (một vế rỗng); ca cuối chặn hồi quy làm hỏng đường thường.
    run_cases = [
        (
            "timeout: stdout rỗng, stderr bytes",
            "printf 'LOI-TIMEOUT\\n' >&2; exec sleep 5",
            0.4,
            124,
            "LOI-TIMEOUT",
        ),
        (
            "timeout: stdout bytes, stderr rỗng",
            "printf 'LOI-STDOUT\\n'; exec sleep 5",
            0.4,
            124,
            "LOI-STDOUT",
        ),
        ("lệnh xanh: cả hai vế đều str", "printf 'XANH\\n'", 10.0, 0, "XANH"),
    ]
    # **KT-463** — ba ca đỏ-trước cho tăng tốc: cắt bản sao đúng phạm vi, thứ tự in song song ổn
    # định, phân xô QEMU ≤ 3. Ca "cây thật không bị sửa" ở cuối chạy **sau** các ca này.
    extra_cases = [
        (
            "bản sao: loại JOURNAL/archive/reports/v2-docs/docs, giữ tệp build/test",
            _selftest_copy_guard,
            (mini, base),
        ),
        (
            "lịch song song: in đúng thứ tự manifest dù thread xong lệch",
            _selftest_parallel_order,
            (mini, base),
        ),
        (
            "phân xô: QEMU ≤ %d slot, product-graph là host" % QEMU_MAX_PARALLEL,
            _selftest_buckets,
            (),
        ),
    ]
    total = len(cases) + len(run_cases) + len(extra_cases) + 1
    fail = 0
    print("== mutants — SELFTEST (cây mini %s) ==" % mini)
    for i, (mid, want, label) in enumerate(cases, 1):
        verdict, _rc, _mk, detail, _el = run_mutant(mini, by_id[mid], suites, case_args)
        ok = verdict == want
        print(
            "%s %d - %s: verdict=%s (muốn %s) => %s"
            % ("ok" if ok else "not ok", i, label, verdict, want, "ĐÚNG" if ok else "SAI")
        )
        if not ok:
            print("#    chi tiết: %s" % detail)
            fail += 1
    for i, (label, cmd, tmo, want_rc, want_text) in enumerate(run_cases, len(cases) + 1):
        rc, out, _el = _run_command(cmd, base, tmo)
        ok = isinstance(out, str) and rc == want_rc and want_text in out
        print(
            "%s %d - %s: rc=%s (muốn %s) có %r => %s"
            % ("ok" if ok else "not ok", i, label, rc, want_rc, want_text,
               "ĐÚNG" if ok else "SAI")
        )
        if not ok:
            print("#    chi tiết: out=%r" % (out,))
            fail += 1
    first_extra = len(cases) + len(run_cases) + 1
    for i, (label, fn, fn_args) in enumerate(extra_cases, first_extra):
        ok, detail = fn(*fn_args)
        print("%s %d - %s => %s" % ("ok" if ok else "not ok", i, label, "ĐÚNG" if ok else "SAI"))
        if not ok:
            print("#    chi tiết: %s" % detail)
            fail += 1
    after = _hash_tree(mini)
    ok = before == after
    print(
        "%s %d - cây thật (mini) không bị sửa bởi phép chạy => %s"
        % ("ok" if ok else "not ok", total, "ĐÚNG" if ok else "SAI")
    )
    if not ok:
        fail += 1
    shutil.rmtree(base, ignore_errors=True)
    if fail:
        print("== SELFTEST mutants: SAI — %d/%d ca sai kỳ vọng ==" % (fail, total))
        return 1
    print("== SELFTEST mutants: OK — %d/%d ca (đỏ-trước cho chính công cụ) ==" % (total, total))
    return 0


# --------------------------------------------------------------------------- CLI


def main(argv):
    ap = argparse.ArgumentParser(description="v2 mutants — chạy đột biến theo test/mutants.toml")
    ap.add_argument("--root", default=None, help="gốc repo (mặc định: suy từ vị trí script)")
    ap.add_argument("--list", action="store_true", help="liệt kê đột biến + trạng thái `wired`")
    ap.add_argument("--lint", action="store_true", help="kiểm manifest (không chạy đột biến)")
    ap.add_argument("--all", action="store_true", help="chạy mọi đột biến ĐÃ NỐI")
    ap.add_argument("--dry-run", action="store_true", help="in việc sẽ làm, không thực thi")
    ap.add_argument("--selftest", action="store_true", help="đỏ-trước cho chính công cụ")
    ap.add_argument("--timeout", type=float, default=1800.0, help="timeout mỗi đột biến (giây)")
    ap.add_argument(
        "--jobs",
        type=int,
        # **KT-463 sửa hồi quy lần 2 (2026-12-08 02:15)** — chạy song song (kể cả 1 slot QEMU +
        # 2 slot host) làm 23/41 đột biến bị chấm `SURVIVED` oan: mọi suite QEMU bind cứng
        # `127.0.0.1:45678` và các suite host dùng chung `V2_RUN_TMP`/khoá máy đo ⇒ suite chạy
        # chồng có thể thoát 0 sớm. Chạy **đơn** (jobs=1) thì 5/5 mục từng sống đều `KILLED`.
        # Vì vậy mặc định **1** (an toàn); `--jobs N` chỉ dùng sau khi suite bind cổng riêng
        # theo slot (việc riêng, không nới ngưỡng).
        default=1,
        help="số slot chạy song song (mặc định: ncpu-1; QEMU tối đa 3 slot theo AGENTS §9)",
    )
    ap.add_argument("--keep", action="store_true", help="giữ bản sao/log sau khi chạy")
    ap.add_argument("--verbose", action="store_true", help="in cả log đường dẫn")
    ap.add_argument(
        "name",
        nargs="*",
        default=[],
        help="id đột biến cần chạy (có thể nhiều id; mặc định: không chọn)",
    )
    args = ap.parse_args(argv)

    if args.root is None:
        args.root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    args.root = os.path.abspath(args.root)

    if args.selftest:
        return run_selftest(args.root, args)

    try:
        data = load_manifest(args.root)
        suites = suites_by_id(data)
    except ManifestError as exc:
        print("mutants: %s" % exc, file=sys.stderr)
        return 2

    if args.list:
        print("# mutants: id\tkind\tarchs\tsuite\texpect\twired")
        for m in data["mutant"]:
            print(
                "%s\t%s\t%s\t%s\t%s\t%s"
                % (
                    m["id"],
                    m.get("kind"),
                    ",".join(m.get("archs", ["-"])) if m.get("kind") == "feature" else "-",
                    m.get("suite"),
                    m.get("expect"),
                    "yes" if m.get("wired") else "NO",
                )
            )
        wired = sum(1 for m in data["mutant"] if m.get("wired"))
        print("# wired=%d/%d declarations=%s" % (wired, len(data["mutant"]), data.get("declarations")))
        return 0

    if args.lint or not (args.all or args.name):
        problems = lint(args.root, data)
        if args.lint:
            return 1 if problems else 0
        print("mutants: cần `--list`, `--lint`, `--all`, `--selftest` hoặc <id>", file=sys.stderr)
        return 2

    # **KT-463** — chọn được **nhiều id** trong một lượt (vẫn in theo thứ tự manifest): cần cho
    # T0 chạy một tập đại diện 3–4 đột biến qua lịch song song mà không phải chạy `--all`.
    if args.all:
        selected = data["mutant"]
    else:
        wanted = set(args.name)
        selected = [m for m in data["mutant"] if m["id"] in wanted]
        missing = sorted(wanted - {m["id"] for m in selected})
        if missing:
            print("mutants: id lạ %r" % (missing,), file=sys.stderr)
            return 2
    if not selected:
        print("mutants: không chọn đột biến nào", file=sys.stderr)
        return 2
    unwired = [m["id"] for m in selected if not m.get("wired")]
    if args.jobs < 1:
        print("mutants: --jobs phải ≥ 1 (nhận %r)" % (args.jobs,), file=sys.stderr)
        return 2
    if args.dry_run:
        slots, meta = _plan_slots(selected, args.jobs)
        for m in selected:
            print(
                "# dry-run %s: kind=%s suite=%s expect=%s wired=%s xo=%s"
                % (
                    m["id"],
                    m.get("kind"),
                    m.get("suite"),
                    m.get("expect"),
                    m.get("wired"),
                    "qemu" if _is_qemu(m) else "host",
                )
            )
        print(
            "# dry-run: %d đột biến, %d chưa nối — jobs=%d slots=%d qemu=%d host=%d"
            % (
                len(selected),
                len(unwired),
                args.jobs,
                len(slots),
                meta["qemu_slots"],
                meta["host_slots"],
            )
        )
        return 3 if unwired else 0

    # **KT-463** — chỉ chặn khi lệnh cần `cargo` mà PATH không có nó (lỗi `rc=127` trước đây bị
    # chấm như đỏ của bộ kiểm). `selfbreak` (thuần bash/python) vẫn chạy được trên máy không Rust.
    if any("cargo" in suites[m["suite"]]["command"] or "test/boot/" in suites[m["suite"]]["command"]
           for m in selected) and _cargo_path() is None:
        print(
            "mutants: KHÔNG thấy `cargo` trong PATH (đã thử %s) — không chạy để tránh rc=127 "
            "bị chấm oan" % CARGO_BIN_DIR,
            file=sys.stderr,
        )
        return 2

    scratch = tempfile.mkdtemp(prefix="kt403-mutants-", dir="/tmp")
    args.scratch = scratch
    t_start = time.time()
    try:
        results, meta, slot_count = _run_parallel(
            args.root, selected, suites, args, args.jobs
        )
        rc_total = 0
        killed = survived = wrong = stale = 0
        for m in selected:
            verdict = results[m["id"]][0]
            if verdict == "KILLED":
                killed += 1
            elif verdict == "SURVIVED":
                survived += 1
                rc_total = 1
            elif verdict == "E_WRONG-REASON":
                wrong += 1
                rc_total = 1
            elif verdict == "E_STALE":
                stale += 1
                rc_total = 2
            elif verdict == "E_UNWIRED":
                rc_total = 3
        wall = time.time() - t_start
        print(
            "# mutants: jobs=%d qemu-slots=%d host-slots=%d chạy=%d killed=%d survived=%d"
            " wrong-reason=%d stale=%d chưa-nối=%d wall=%.1f s"
            % (
                args.jobs,
                meta["qemu_slots"],
                meta["host_slots"],
                len(selected),
                killed,
                survived,
                wrong,
                stale,
                len(unwired),
                wall,
            ),
            flush=True,
        )
        print(
            "# target: slots=%s (CARGO_TARGET_DIR ấm; xoá: rm -rf target-task/mut-slot-*)"
            % os.path.join(args.root, "target-task", "mut-slot-*"),
            flush=True,
        )
    finally:
        if args.keep:
            print("# giữ bản sao: %s" % scratch)
        else:
            shutil.rmtree(scratch, ignore_errors=True)
    if unwired and not args.all:
        return 2
    return rc_total


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
