#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
"""KT-697 (D2-348) — máy kiểm **ảnh sản phẩm** theo định nghĩa G6 **hai lớp**.

Vì sao có tệp này
-----------------
`K6R-05` (`KT-695`) quét đủ **23 tiền tố** D2-08 trên ảnh sản phẩm riscv64 và đo được **9/23**
hit. Nhưng hit chia làm hai loại rất khác nhau:

* **báo cáo boot sản phẩm** `TAP version 13` + `ok 1 - k3 boot` (`kernel/vifast-kbin-riscv64/src/
  main.rs`) — ABI quan sát đã công bố từ K0.5, **không** phải test;
* **trace vận hành** `# smp:`/`# pci:`/`# mmu:`/`# trap:`/`# net:`/`# blk:`/`# ipi:` — D2-09
  quy định trace **luôn bật** trong kernel, nên các chuỗi này **bắt buộc** có mặt.

Vì vậy `D2-348` chia định nghĩa G6 thành **hai lớp máy kiểm được** (và **không** sửa bộ 23 tiền
tố — bộ đó vẫn là danh sách của D2-08 ở `test/boot/lib/harness-scan.sh`):

1. **LỚP CẤM = 0** (harness ktest) — trong `strings -a` của **ảnh** không được có:
   `# harness`, `not ok`, `# TAP `, `# ktest`, và kế hoạch TAP của suite
   (`1..71`, `1..29`, `1..11`, `1..10`, `1..2`).
2. **BẮT BUỘC** — trong **log boot** có **đúng một** `TAP version 13`, **đúng một**
   `ok 1 - k3 boot`, **đúng một** `# k3 image=product` (thiếu hay thừa đều ĐỎ).

Trace vận hành `# <subsystem>:` **không** bị cấm (D2-348 mục 2); chính vì thế máy kiểm này không
đếm 23 tiền tố nữa mà chia lớp — **chặt hơn** phép quét 4-marker cũ (thêm `# TAP `, `# ktest`,
kế hoạch suite) và **thêm** phép kiểm báo cáo boot đúng một (phép cũ không có).

Mã lỗi **có tên** (mỗi nhóm một mã, để log runner nói đúng lý do)
-----------------------------------------------------------------
Lớp CẤM: `E_FORBIDDEN_HARNESS`, `E_FORBIDDEN_NOT_OK`, `E_FORBIDDEN_TAP`, `E_FORBIDDEN_KTEST`,
`E_FORBIDDEN_SUITE_PLAN`.
Đọc tệp: `E_IMAGE_MISSING`, `E_IMAGE_UNREADABLE`, `E_EMPTY_IMAGE`, `E_STRINGS_FAILED`,
`E_BOOTLOG_MISSING`, `E_BOOTLOG_UNREADABLE`.
Báo cáo boot: `E_BOOT_TAP_MISSING`/`E_BOOT_TAP_DUPLICATE`, `E_BOOT_K3_MISSING`/
`E_BOOT_K3_DUPLICATE`, `E_BOOT_IMAGE_MISSING`/`E_BOOT_IMAGE_DUPLICATE`.

Fail-closed: ảnh rỗng, ảnh/log không đọc được, hoặc `strings` không chạy được ⇒ **ĐỎ có tên**,
**không bao giờ** kết luận "0 marker" cho một ảnh không đọc được (cùng bài học TOCTOU của
`lib/harness-scan.sh`).

Dùng
----
    python3.12 tools/check-product-image.py <ảnh> <log-boot>
    python3.12 tools/check-product-image.py --selftest   # SELFTEST_CASES_EXPECTED ca, 0 QEMU

Exit: 0 = XANH (cả hai lớp); 1 = có mã lỗi (fail-closed); 2 = dùng sai.
"""

from __future__ import annotations

import argparse
import os
import subprocess
import sys
import tempfile
from dataclasses import dataclass, field
from pathlib import Path

# --------------------------------------------------------------------------- hằng số D2-348

# Lớp CẤM — 4 marker harness, mỗi marker **một mã lỗi có tên** (D2-348 mục 2).
FORBIDDEN_MARKERS = (
    ("E_FORBIDDEN_HARNESS", "# harness"),
    ("E_FORBIDDEN_NOT_OK", "not ok"),
    ("E_FORBIDDEN_TAP", "# TAP "),
    ("E_FORBIDDEN_KTEST", "# ktest"),
    # **P1 audit 2026-12-11** — hai needle trần bị bỏ sót so với phép quét 4-marker cũ.
    ("E_FORBIDDEN_KTEST", "ktest"),
    ("E_FORBIDDEN_TAP_TESTS", "TAP_TESTS"),
)
# Kế hoạch TAP của **suite** (không phải `1..1` của báo cáo boot sản phẩm).
# Đủ mọi plan có trong `kernel/vifast-kbin-riscv64/src/ktest*.rs` (audit P1: thiếu `1..4`).
SUITE_PLANS = ("1..71", "1..42", "1..29", "1..23", "1..14", "1..11", "1..10", "1..5", "1..4", "1..2")
CODE_SUITE_PLAN = "E_FORBIDDEN_SUITE_PLAN"

# Lớp BẮT BUỘC — báo cáo boot sản phẩm, **đúng một** dòng mỗi loại (D2-348 mục 2).
BOOT_TAP = "TAP version 13"
BOOT_K3 = "ok 1 - k3 boot"
BOOT_IMAGE_PREFIX = "# k3 image=product"

# Số ca tự kiểm — chốt để thêm/bớt ca phải sửa số này (tránh "quên" một ca là mất một lỗ).
SELFTEST_CASES_EXPECTED = 23


@dataclass
class Issue:
    code: str
    message: str


@dataclass
class Result:
    issues: list = field(default_factory=list)
    strings_lines: int = 0
    forbidden_hits: int = 0
    plan_hits: int = 0
    boot_tap: int = 0
    boot_k3: int = 0
    boot_image: int = 0
    image_read: bool = False

    @property
    def codes(self) -> set:
        return {issue.code for issue in self.issues}

    @property
    def ok(self) -> bool:
        return not self.issues

    def fail(self, code: str, message: str) -> None:
        self.issues.append(Issue(code, message))


# --------------------------------------------------------------------------- đọc ảnh

def _read_strings(path: str, strings_cmd: str, result: Result) -> list:
    """Chạy `strings -a` và trả danh sách **dòng**; lỗi đọc ⇒ mã lỗi có tên (fail-closed)."""
    try:
        st = os.stat(path)
    except FileNotFoundError:
        result.fail("E_IMAGE_MISSING", f"không thấy ảnh '{path}'")
        return []
    except OSError as exc:
        result.fail("E_IMAGE_UNREADABLE", f"không đọc được ảnh '{path}': {exc}")
        return []
    if not os.path.isfile(path):
        result.fail("E_IMAGE_UNREADABLE", f"'{path}' không phải tệp thường")
        return []
    if st.st_size == 0:
        result.fail("E_EMPTY_IMAGE", f"ảnh '{path}' rỗng (0 byte) — không thể kết luận lớp CẤM = 0")
        return []
    try:
        proc = subprocess.run(
            [strings_cmd, "-a", path],
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            check=False,
        )
    except FileNotFoundError:
        result.fail(
            "E_STRINGS_FAILED",
            f"không có lệnh '{strings_cmd}' — TỪ CHỐI kết luận '0 marker' cho '{path}'",
        )
        return []
    except OSError as exc:
        result.fail("E_STRINGS_FAILED", f"không chạy được '{strings_cmd}' trên '{path}': {exc}")
        return []
    if proc.returncode != 0:
        err = proc.stderr.decode("utf-8", "replace").strip().splitlines()
        detail = err[0] if err else "không rõ"
        result.fail(
            "E_STRINGS_FAILED",
            f"'{strings_cmd}' rc={proc.returncode} trên '{path}' ({detail}) — TỪ CHỐI kết luận '0 marker'",
        )
        return []
    if not proc.stdout.strip():
        # **P2 audit** — `--strings-cmd /usr/bin/true` (rc 0, không in gì) từng làm mọi ảnh PASS.
        result.fail("E_STRINGS_EMPTY", f"'{strings_cmd}' không in chuỗi nào cho '{path}' — TỪ CHỐI kết luận")
        return []
    result.image_read = True
    # `strings` in mỗi chuỗi trên một dòng; tách theo `\n` để **giữ** dấu cách cuối (mã `# TAP `).
    text = proc.stdout.decode("utf-8", "replace")
    return text.split("\n")


# --------------------------------------------------------------------------- lớp CẤM

def _plan_hits(lines: list) -> tuple:
    """Đếm kế hoạch TAP của suite; kế hoạch **dài** khớp trước để `1..29` không bị báo thành `1..2`."""
    counts = {plan: 0 for plan in SUITE_PLANS}
    ordered = sorted(SUITE_PLANS, key=len, reverse=True)
    for line in lines:
        rest = line
        for plan in ordered:
            n = rest.count(plan)
            if n:
                counts[plan] += n
                # Che phần đã khớp để kế hoạch ngắn hơn không khớp lại bên trong.
                rest = rest.replace(plan, "\0" * len(plan))
    return counts


def _scan_forbidden(lines: list, result: Result) -> None:
    # **P1 audit** — so khớp không phân biệt hoa/thường để `NOT OK`/`#  Harness` không lọt.
    lowered = [line.lower() for line in lines]
    for code, needle in FORBIDDEN_MARKERS:
        hits = sum(1 for line in lowered if needle.lower() in line)
        if hits:
            result.forbidden_hits += hits
            result.fail(
                code,
                f"'{needle}' xuất hiện {hits} dòng strings trong ảnh (lớp CẤM D2-348 — cần 0)",
            )
    counts = _plan_hits(lines)
    plan_total = sum(counts.values())
    if plan_total:
        result.plan_hits += plan_total
        detail = " ".join(f"{plan}={counts[plan]}" for plan in SUITE_PLANS if counts[plan])
        result.fail(
            CODE_SUITE_PLAN,
            f"kế hoạch TAP của suite trong ảnh: {detail} (lớp CẤM D2-348 — cần 0)",
        )


# --------------------------------------------------------------------------- lớp BẮT BUỘC

def _read_boot_log(path: str, result: Result):
    """Đọc log boot; lỗi ⇒ mã lỗi có tên + `None` (không đếm báo cáo trên log không đọc được)."""
    try:
        data = Path(path).read_bytes()
    except FileNotFoundError:
        result.fail("E_BOOTLOG_MISSING", f"không thấy log boot '{path}'")
        return None
    except OSError as exc:
        result.fail("E_BOOTLOG_UNREADABLE", f"không đọc được log boot '{path}': {exc}")
        return None
    if not os.path.isfile(path):
        result.fail("E_BOOTLOG_UNREADABLE", f"'{path}' không phải tệp thường")
        return None
    # Serial QEMU có thể mang `\r`; cắt `\r` + khoảng trắng cuối dòng **chỉ để so mẫu**.
    return [line.rstrip("\r").rstrip() for line in data.decode("utf-8", "replace").split("\n")]


def _count_boot(lines: list, result: Result) -> None:
    result.boot_tap = sum(1 for line in lines if line == BOOT_TAP)
    result.boot_k3 = sum(1 for line in lines if line == BOOT_K3)
    result.boot_image = sum(1 for line in lines if line.startswith(BOOT_IMAGE_PREFIX))

    for name, code_missing, code_dup, count, want in (
        (BOOT_TAP, "E_BOOT_TAP_MISSING", "E_BOOT_TAP_DUPLICATE", result.boot_tap, f"'{BOOT_TAP}'"),
        (BOOT_K3, "E_BOOT_K3_MISSING", "E_BOOT_K3_DUPLICATE", result.boot_k3, f"'{BOOT_K3}'"),
        (
            BOOT_IMAGE_PREFIX,
            "E_BOOT_IMAGE_MISSING",
            "E_BOOT_IMAGE_DUPLICATE",
            result.boot_image,
            f"'{BOOT_IMAGE_PREFIX}'",
        ),
    ):
        if count == 0:
            result.fail(code_missing, f"log boot thiếu {want} (D2-348 BẮT BUỘC — đúng một)")
        elif count > 1:
            result.fail(code_dup, f"log boot có {count} lần {want} (D2-348 BẮT BUỘC — đúng một)")


# --------------------------------------------------------------------------- kiểm một cặp ảnh/log

def check_pair(image: str, boot_log: str, strings_cmd: str = "strings") -> Result:
    result = Result()
    lines = _read_strings(image, strings_cmd, result)
    if result.image_read:
        result.strings_lines = len(lines)
        _scan_forbidden(lines, result)
    boot_lines = _read_boot_log(boot_log, result)
    if boot_lines is not None:
        _count_boot(boot_lines, result)
    return result


# --------------------------------------------------------------------------- in kết luận

def _summary(image: str, boot_log: str, result: Result) -> str:
    verdict = "PASS" if result.ok else "FAIL"
    return (
        f"# check-product-image: image={image} log={boot_log} "
        f"strings_lines={result.strings_lines} forbidden={result.forbidden_hits} "
        f"plans={result.plan_hits} boot_tap={result.boot_tap} boot_k3={result.boot_k3} "
        f"boot_image={result.boot_image} result={verdict}"
    )


def run(image: str, boot_log: str, strings_cmd: str) -> int:
    result = check_pair(image, boot_log, strings_cmd)
    for issue in result.issues:
        print(f"{issue.code}: {issue.message}", file=sys.stderr)
    print(_summary(image, boot_log, result))
    return 0 if result.ok else 1


# --------------------------------------------------------------------------- tự kiểm (0 QEMU)

def _write_image(path: Path, text: str) -> None:
    """Ghi ảnh giả: ELF magic + NUL + chuỗi cần thử (NUL để `strings` tách đúng chuỗi)."""
    path.write_bytes(b"\x7fELF\x02\x01\x01\x00" + b"\x00" + text.encode("utf-8") + b"\x00\x00")


def _good_log() -> str:
    return "\n".join(
        [
            "TAP version 13",
            "1..1",
            "ok 1 - k3 boot",
            "# k3 image=product kernel=1",
            "# build: algo=kt134-v6 inputs=0000000000000000 dirty=0",
            "# smp: harts=1 boot_hart=0",
            "# pci: found=0 ecam=0x30000000 map=ok",
            "# mmu: satp=0x8000000000080000 mode=sv39",
            "# trap: cause=0 sepc=0x0",
            "",
        ]
    )


def _boot(image: str, log: str, strings_cmd: str = "strings") -> tuple:
    result = check_pair(image, log, strings_cmd)
    return result.codes, 0 if result.ok else 1


def _case(
    tmp: Path,
    name: str,
    image_text,
    boot_text,
    expected: set,
    *,
    make_image: bool = True,
    make_log: bool = True,
    strings_cmd: str = "strings",
) -> tuple:
    img = tmp / (name + ".img")
    log = tmp / (name + ".log")
    if make_image:
        _write_image(img, image_text or "")
    if make_log:
        log.write_text(boot_text or "", encoding="utf-8")
    return _boot(str(img), str(log), strings_cmd)


def _cli_case(tmp: Path) -> set:
    """Ca CLI: mã thoát 0/1 của chính lệnh (runner dựa vào rc, không chỉ đọc chữ)."""
    clean = tmp / "cli-clean.img"
    dirty = tmp / "cli-dirty.img"
    log = tmp / "cli.log"
    _write_image(clean, "# viFastOs riscv64: boot ok")
    _write_image(dirty, "# harness")
    log.write_text(_good_log(), encoding="utf-8")
    me = [sys.executable, os.path.abspath(__file__)]
    bad = set()
    rc_clean = subprocess.run(me + [str(clean), str(log)], stdout=subprocess.DEVNULL,
                              stderr=subprocess.DEVNULL, check=False).returncode
    rc_dirty = subprocess.run(me + [str(dirty), str(log)], stdout=subprocess.DEVNULL,
                              stderr=subprocess.DEVNULL, check=False).returncode
    if rc_clean != 0:
        bad.add(f"rc_clean={rc_clean}")
    if rc_dirty != 1:
        bad.add(f"rc_dirty={rc_dirty}")
    return bad


def selftest() -> int:
    failures = 0
    total = 0
    good = _good_log()
    # Ảnh "sạch" vẫn chứa **báo cáo boot** + **trace vận hành** — đúng thứ D2-348 cho phép.
    clean = "\n".join(
        [
            "TAP version 13",
            "1..1",
            "ok 1 - k3 boot",
            "# k3 image=product kernel=1",
            "# smp: harts=1",
            "# trap: cause=0",
            "# mmu: satp=0x1",
            "# pci: found=0",
            "# net: done mac_ok=1",
        ]
    )

    def run_case(name: str, got_codes, got_rc: int, expected: set) -> None:
        nonlocal failures, total
        total += 1
        ok = got_codes == expected and got_rc == (0 if not expected else 1)
        if ok:
            print(f"ok {total} - {name}")
        else:
            failures += 1
            print(
                f"not ok {total} - {name}: cần {sorted(expected)} rc={0 if not expected else 1}, "
                f"thấy {sorted(got_codes)} rc={got_rc}"
            )

    with tempfile.TemporaryDirectory(prefix="check-product-image-selftest.") as tmp_s:
        tmp = Path(tmp_s)

        # 1. Dương: ảnh sạch (có báo cáo boot + trace) + log đủ ⇒ XANH.
        codes, rc = _case(tmp, "clean", clean, good, set())
        run_case("dương — ảnh sạch (báo cáo boot + trace vận hành) + log đủ ⇒ XANH", codes, rc, set())

        # 2..5. Từng marker harness của lớp CẤM ⇒ ĐỎ **đúng mã nhóm**.
        for tag, marker, exp in (
            ("harness", "# harness", "E_FORBIDDEN_HARNESS"),
            ("not-ok", "not ok", "E_FORBIDDEN_NOT_OK"),
            ("tap-marker", "# TAP ", "E_FORBIDDEN_TAP"),
            ("ktest", "# ktest", "E_FORBIDDEN_KTEST"),
        ):
            codes, rc = _case(tmp, tag, "# viFastOs\n" + marker + "\n", good, {exp})
            run_case(f"âm — ảnh có {marker!r} ⇒ ĐỎ {exp}", codes, rc, {exp})

        # 6. Kế hoạch suite dài nhất.
        codes, rc = _case(tmp, "plan71", "# viFastOs\n1..71\n", good, {"E_FORBIDDEN_SUITE_PLAN"})
        run_case("âm — ảnh có kế hoạch '1..71' ⇒ ĐỎ E_FORBIDDEN_SUITE_PLAN", codes, rc,
                 {"E_FORBIDDEN_SUITE_PLAN"})

        # 6b..6f. **P1/P2 audit 2026-12-11**: needle trần + plan `1..4` + hoa/thường + strings rỗng.
        for tag, marker, exp in (
            ("ktest-word", "ktest", "E_FORBIDDEN_KTEST"),
            ("tap-tests", "TAP_TESTS", "E_FORBIDDEN_TAP_TESTS"),
            ("plan4", "1..4", "E_FORBIDDEN_SUITE_PLAN"),
            ("not-ok-upper", "NOT OK", "E_FORBIDDEN_NOT_OK"),
        ):
            codes, rc = _case(tmp, tag, "# viFastOs\n" + marker + "\n", good, {exp})
            run_case(f"âm — ảnh có {marker!r} ⇒ ĐỎ {exp}", codes, rc, {exp})
        codes, rc = _case(tmp, "strings-empty", clean, good, {"E_STRINGS_EMPTY"},
                          strings_cmd="/usr/bin/true")
        run_case("âm — strings không in gì (rc 0) ⇒ ĐỎ E_STRINGS_EMPTY", codes, rc,
                 {"E_STRINGS_EMPTY"})

        # 7. Kế hoạch ngắn nhất (`1..2`) + một kế hoạch khác: vẫn bắt được (không chỉ bắt plan dài).
        codes, rc = _case(tmp, "plan2", "# viFastOs\n1..2\n1..10\n", good, {"E_FORBIDDEN_SUITE_PLAN"})
        run_case("âm — ảnh có '1..2' và '1..10' ⇒ ĐỎ E_FORBIDDEN_SUITE_PLAN", codes, rc,
                 {"E_FORBIDDEN_SUITE_PLAN"})

        # 8. Ảnh có đủ 23 tiền tố trace (thứ K6R-05 từng báo đỏ) + báo cáo boot/`1..1` ⇒ XANH.
        #    Đây là **ca chống nới ngược**: nếu ai biến trace thành lớp CẤM, ca này đỏ.
        trace = "# viFastOs\n# tlbi: hit=1\n# wx: w=1 x=0\n# dma: ok\n# ipi: sent=1\n" \
                "# umode: up\n# gpu: none\n# input: none\n# high: pa=0x1\n# brk: at=0x2\n" \
                "# vector: 3\n# fault: cause=13\n# physmap: n=3\n# vspace: asid=1\n"
        codes, rc = _case(tmp, "trace", trace + clean, good, set())
        run_case("dương — ảnh có trace '# <subsystem>:' + báo cáo boot ⇒ XANH (D2-348)", codes, rc, set())

        # 9. Log rỗng ⇒ thiếu cả ba báo cáo (ba mã riêng).
        codes, rc = _case(tmp, "empty-log", "# viFastOs\n", "", {
            "E_BOOT_TAP_MISSING", "E_BOOT_K3_MISSING", "E_BOOT_IMAGE_MISSING"})
        run_case("âm — log boot rỗng ⇒ thiếu cả ba báo cáo", codes, rc,
                 {"E_BOOT_TAP_MISSING", "E_BOOT_K3_MISSING", "E_BOOT_IMAGE_MISSING"})

        # 10. Thiếu `ok 1 - k3 boot`.
        no_k3 = good.replace("ok 1 - k3 boot\n", "")
        codes, rc = _case(tmp, "no-k3", "# viFastOs\n", no_k3, {"E_BOOT_K3_MISSING"})
        run_case("âm — log thiếu 'ok 1 - k3 boot' ⇒ E_BOOT_K3_MISSING", codes, rc, {"E_BOOT_K3_MISSING"})

        # 11..13. Thừa từng báo cáo ⇒ mã DUPLICATE riêng.
        for tag, exp, text in (
            ("dup-tap", "E_BOOT_TAP_DUPLICATE", good.replace("TAP version 13\n", "TAP version 13\nTAP version 13\n")),
            ("dup-k3", "E_BOOT_K3_DUPLICATE", good.replace("ok 1 - k3 boot\n", "ok 1 - k3 boot\nok 1 - k3 boot\n")),
            ("dup-image", "E_BOOT_IMAGE_DUPLICATE", good.replace("# k3 image=product kernel=1\n",
                                                                  "# k3 image=product kernel=1\n# k3 image=product kernel=1\n")),
        ):
            codes, rc = _case(tmp, tag, "# viFastOs\n", text, {exp})
            run_case(f"âm — log thừa báo cáo ({tag}) ⇒ ĐỎ {exp}", codes, rc, {exp})

        # 14. Ảnh không tồn tại ⇒ E_IMAGE_MISSING (không được kết luận "0 marker").
        codes, rc = _case(tmp, "no-image", None, good, {"E_IMAGE_MISSING"}, make_image=False)
        run_case("âm — ảnh không tồn tại ⇒ E_IMAGE_MISSING (fail-closed)", codes, rc, {"E_IMAGE_MISSING"})

        # 15. Log boot không tồn tại ⇒ E_BOOTLOG_MISSING.
        codes, rc = _case(tmp, "no-log", "# viFastOs\n", None, {"E_BOOTLOG_MISSING"}, make_log=False)
        run_case("âm — log boot không tồn tại ⇒ E_BOOTLOG_MISSING", codes, rc, {"E_BOOTLOG_MISSING"})

        # 16. `strings` không chạy được ⇒ E_STRINGS_FAILED (không im lặng coi là 0 marker).
        codes, rc = _case(tmp, "no-strings", "# viFastOs\n", good, {"E_STRINGS_FAILED"},
                          strings_cmd="/nonexistent/strings-khong-co")
        run_case("âm — thiếu lệnh strings ⇒ E_STRINGS_FAILED (fail-closed)", codes, rc,
                 {"E_STRINGS_FAILED"})

        # 17. Ảnh rỗng 0 byte ⇒ E_EMPTY_IMAGE (không phải "ảnh sạch").
        empty = tmp / "empty.img"
        empty.write_bytes(b"")
        (tmp / "empty.log").write_text(good, encoding="utf-8")
        codes, rc = _boot(str(empty), str(tmp / "empty.log"))
        run_case("âm — ảnh rỗng 0 byte ⇒ E_EMPTY_IMAGE", codes, rc, {"E_EMPTY_IMAGE"})

        # 18. CLI: rc=0 cho cặp sạch, rc=1 cho ảnh có `# harness` (runner dựa vào rc).
        bad = _cli_case(tmp)
        run_case("CLI — rc=0 cho cặp sạch; rc=1 cho ảnh có '# harness'", bad,
                 0 if not bad else 1, set())

    if total != SELFTEST_CASES_EXPECTED:
        failures += 1
        print(f"not ok - số ca {total} != SELFTEST_CASES_EXPECTED {SELFTEST_CASES_EXPECTED}")
    print(f"SELFTEST {'OK' if failures == 0 else 'FAIL'} cases={total - failures}/{SELFTEST_CASES_EXPECTED}")
    return 0 if failures == 0 else 1


# --------------------------------------------------------------------------- main

def main(argv: list = None) -> int:
    ap = argparse.ArgumentParser(
        description="Kiểm ảnh sản phẩm theo định nghĩa G6 hai lớp (D2-348), fail-closed."
    )
    ap.add_argument("image", nargs="?", help="ảnh sản phẩm (ELF kernel)")
    ap.add_argument("boot_log", nargs="?", help="log serial của một boot sản phẩm")
    ap.add_argument(
        "--strings-cmd",
        default="strings",
        help="lệnh trích chuỗi (mặc định: strings) — chỉ dùng để chẩn đoán/tự kiểm",
    )
    ap.add_argument(
        "--selftest",
        action="store_true",
        help=f"chạy {SELFTEST_CASES_EXPECTED} ca trên ảnh giả trong thư mục tạm (0 QEMU)",
    )
    args = ap.parse_args(argv)

    if args.selftest:
        return selftest()
    if not args.image or not args.boot_log:
        ap.print_usage(sys.stderr)
        print("check-product-image.py: cần <ảnh> <log-boot> (hoặc --selftest)", file=sys.stderr)
        return 2
    return run(args.image, args.boot_log, args.strings_cmd)


if __name__ == "__main__":
    sys.exit(main())
