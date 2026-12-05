#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
"""**`KT-435`** — chấm ảnh chụp `screendump` của **terminal đồ hoạ** trên `virtio-gpu` (U-mode).

# Vì sao có bộ kiểm riêng (không thay `gpu_ppm.py`)

`gpu_ppm.py` (`KT-423j-b`) so **toàn bộ 307.200 pixel** với **bốn vùng màu** — đó là ca không hồi
quy của `gpu.sh`, phải giữ nguyên. Nhưng bốn vùng màu **không** chứng minh được chữ: một màn hình
toàn khối màu vẫn "đúng" cả bốn vùng. Bộ kiểm này đo **chữ thật** trên cùng framebuffer:

1. **bảng màu**: mọi pixel là nền `(0,0,0)` hoặc chữ `(255,255,255)` — 0 pixel lạ (nửa vẽ dở, lem);
2. **số pixel chữ khớp mô hình**: số pixel trắng trên ảnh == `ink` mà probe in ra, và `ink == model`
   (mô hình `Term::ink_pixels` đếm **độc lập** với framebuffer) — ba nguồn phải khớp;
3. **cấu trúc chữ**: ≥ 3.000 pixel chữ, trải trên ≥ 8 **hàng** ký tự và ≥ 100 **ô** ⇒ là chữ, không
   phải một khối trắng;
4. **vùng chữ**: mọi pixel chữ nằm trong `cols × 8` × `rows × 8` đầu khung; phần còn lại của màn
   hình **sạch** (nền) — terminal không vẽ lem ra ngoài lưới;
5. **evidence hợp lệ**: `# term: screen cols=80 rows=24 … ok=1`, `sha` khác 0.

Mọi kỳ vọng **suy từ số đo trong log evidence**, không có bitmap chép tay: số pixel chữ do chính
mô hình terminal tính, bộ kiểm chỉ **đếm lại** trên ảnh chụp thật.

Dùng:
    python3 term_ppm.py <shot.ppm> --evidence <log>    # chấm ảnh chụp + log của lần boot
    python3 term_ppm.py <shot.ppm>                     # chấm ảnh, bỏ qua đối chiếu số
    python3 term_ppm.py --selftest                     # 1 ca dương + 9 ca âm (không QEMU)

Exit: 0 = mọi ca đạt; 1 = có ca đỏ; 2 = không đọc được tệp/tham số.
"""

import os
import re
import sys
import tempfile

WIDTH = 640
HEIGHT = 480
MAXVAL = 255
BG = (0, 0, 0)
FG = (255, 255, 255)
CELL = 8
TEXT_COLS = 80
TEXT_ROWS = 24
#: Sàn "có chữ thật": 24 dòng × 80 cột đầy chữ ≈ 7.800 pixel; ngưỡng 3.000 vẫn chặn mọi ảnh
#: gần rỗng mà không phụ thuộc đúng nội dung mẫu.
MIN_INK = 3000
#: Số **hàng ký tự** tối thiểu có chữ (mẫu có 18 hàng không rỗng trên 24).
MIN_TEXT_ROWS = 8
#: Số **ô ký tự** tối thiểu có chữ (mẫu có 386 ô).
MIN_TEXT_CELLS = 100

EVIDENCE_RX = re.compile(
    r"^# term: screen cols=(\d+) rows=(\d+) lines=(\d+) scrollback=(\d+) capacity=(\d+)"
    r" scrolls=(\d+) chars=(\d+) wraps=(\d+) ink=(\d+) model=(\d+) sha=([0-9a-f]{16})"
    r" kbd=0x([0-9a-f]+) ok=(\d+)$"
)

FAILS = 0
CHECKS = 0


def ok(what):
    global CHECKS
    CHECKS += 1
    print(f"ok {CHECKS} - term_ppm: {what}")


def bad(what):
    global FAILS
    FAILS += 1
    print(f"not ok - term_ppm: {what}")


def parse_ppm(data):
    """Trả `(width, height, maxval, pixels)` hoặc `None` nếu header/độ dài sai."""
    if not data.startswith(b"P6"):
        return None
    index = 2
    values = []
    while len(values) < 3:
        while index < len(data) and data[index : index + 1].isspace():
            index += 1
        if index < len(data) and data[index : index + 1] == b"#":
            while index < len(data) and data[index : index + 1] != b"\n":
                index += 1
            continue
        start = index
        while index < len(data) and not data[index : index + 1].isspace():
            index += 1
        if start == index:
            return None
        try:
            values.append(int(data[start:index]))
        except ValueError:
            return None
    index += 1  # đúng **một** byte trắng sau maxval
    width, height, maxval = values
    need = width * height * 3
    if len(data) - index < need:
        return None
    return width, height, maxval, data[index : index + need]


def read_evidence(path):
    """Đọc dòng `# term: screen …` **đầu tiên** trong log; trả dict hoặc `(None, lý do)`."""
    try:
        with open(path, "r", encoding="utf-8", errors="replace") as handle:
            for line in handle:
                match = EVIDENCE_RX.match(line.rstrip("\n"))
                if match:
                    keys = [
                        "cols",
                        "rows",
                        "lines",
                        "scrollback",
                        "capacity",
                        "scrolls",
                        "chars",
                        "wraps",
                        "ink",
                        "model",
                        "sha",
                        "kbd",
                        "ok",
                    ]
                    return dict(zip(keys, match.groups())), None
    except OSError as exc:
        return None, f"không đọc được {path}: {exc}"
    return None, f"không thấy dòng '# term: screen …' trong {path}"


def analyse(pixels, width, height):
    """Đếm pixel chữ/nền/lạ + hàng/ô có chữ; trả dict số đo (không quyết định PASS/FAIL)."""
    total = width * height
    fg = 0
    other = 0
    rows = set()
    cells = set()
    outside = 0
    text_w = TEXT_COLS * CELL
    text_h = TEXT_ROWS * CELL
    for index in range(0, total * 3, 3):
        pixel = (pixels[index], pixels[index + 1], pixels[index + 2])
        if pixel == BG:
            continue
        if pixel != FG:
            other += 1
            continue
        fg += 1
        offset = index // 3
        y, x = divmod(offset, width)
        if y >= text_h or x >= text_w:
            outside += 1
        rows.add(y // CELL)
        cells.add((y // CELL, x // CELL))
    return {
        "total": total,
        "fg": fg,
        "other": other,
        "rows": len(rows),
        "cells": len(cells),
        "outside": outside,
    }


def validate(data, label="shot", evidence=None):
    """Chấm **một** ảnh PPM (+ evidence tuỳ chọn); trả 0 nếu mọi ca đạt."""
    parsed = parse_ppm(data)
    if parsed is None:
        bad(f"{label}: header P6/độ dài không hợp lệ")
        return 1
    width, height, maxval, pixels = parsed
    if (width, height) != (WIDTH, HEIGHT):
        bad(f"{label}: kích thước {width}×{height}, đòi {WIDTH}×{HEIGHT}")
        return 1
    ok(f"{label}: kích thước {width}×{height} đúng cỡ resource terminal")
    if maxval != MAXVAL:
        bad(f"{label}: maxval={maxval}, đòi {MAXVAL}")
        return 1
    ok(f"{label}: maxval={MAXVAL}")

    stats = analyse(pixels, width, height)
    # (1) bảng màu: chỉ nền và chữ — 0 pixel lạ.
    if stats["other"] == 0:
        ok(f"{label}: toàn bộ {stats['total']} pixel là nền/chữ (0 pixel lạ)")
    else:
        bad(f"{label}: {stats['other']}/{stats['total']} pixel lạ (không phải nền hay chữ)")
    ok(f"{label}: pixel chữ={stats['fg']} nền={stats['total'] - stats['fg'] - stats['other']}")

    # (2) số pixel chữ phải khớp **số đo của mô hình** (evidence).
    if evidence is not None:
        want = int(evidence["ink"])
        model = int(evidence["model"])
        if want == model:
            ok(f"{label}: evidence ink={want} == model={model} (mô hình tự khớp)")
        else:
            bad(f"{label}: evidence ink={want} != model={model} (mô hình tự mâu thuẫn)")
        if stats["fg"] == want:
            ok(f"{label}: ảnh chụp có đúng {want} pixel chữ như evidence")
        else:
            bad(f"{label}: ảnh chụp có {stats['fg']} pixel chữ, evidence nói {want}")
        if evidence["cols"] != str(TEXT_COLS) or evidence["rows"] != str(TEXT_ROWS):
            bad(
                f"{label}: evidence cols×rows = {evidence['cols']}×{evidence['rows']}, "
                f"đòi {TEXT_COLS}×{TEXT_ROWS}"
            )
        else:
            ok(f"{label}: evidence cols×rows = {TEXT_COLS}×{TEXT_ROWS}")
        if evidence["sha"] == "0" * 16:
            bad(f"{label}: evidence sha=0 (framebuffer không được băm từ nội dung)")
        else:
            ok(f"{label}: evidence sha={evidence['sha']}")
        if evidence["ok"] != "1":
            bad(f"{label}: evidence ok={evidence['ok']}, đòi 1")
        else:
            ok(f"{label}: evidence ok=1")

    # (3) cấu trúc chữ: đủ pixel, đủ hàng, đủ ô.
    if stats["fg"] >= MIN_INK:
        ok(f"{label}: {stats['fg']} pixel chữ ≥ sàn {MIN_INK}")
    else:
        bad(f"{label}: chỉ {stats['fg']} pixel chữ < sàn {MIN_INK} (màn hình gần rỗng)")
    if stats["rows"] >= MIN_TEXT_ROWS:
        ok(f"{label}: chữ trải trên {stats['rows']} hàng ký tự ≥ {MIN_TEXT_ROWS}")
    else:
        bad(f"{label}: chữ chỉ trên {stats['rows']} hàng < {MIN_TEXT_ROWS} (không phải khối chữ)")
    if stats["cells"] >= MIN_TEXT_CELLS:
        ok(f"{label}: chữ trong {stats['cells']} ô ký tự ≥ {MIN_TEXT_CELLS}")
    else:
        bad(f"{label}: chữ chỉ trong {stats['cells']} ô < {MIN_TEXT_CELLS} (không phải lưới chữ)")

    # (4) vùng chữ: không lem ra ngoài lưới `cols × rows`.
    if stats["outside"] == 0:
        ok(f"{label}: 0 pixel chữ ngoài vùng lưới {TEXT_COLS}×{TEXT_ROWS} ô")
    else:
        bad(f"{label}: {stats['outside']} pixel chữ ngoài vùng lưới (terminal vẽ lem)")
    return 0 if FAILS == 0 else 1


def make_fixture(path, text_rows=24):
    """Dựng fixture "giống terminal": nền đen + các khối chữ trắng trên `text_rows` hàng.

    Mỗi khối là một hình chữ nhật 6×6 trong ô 8×8 (đủ để kiểm cấu trúc). Trả **số pixel đã vẽ**
    để evidence của ca dương ghi đúng con số ấy (bộ kiểm so ảnh với evidence, không so hằng).
    """
    pixels = bytearray(WIDTH * HEIGHT * 3)
    drawn = 0
    rows = min(text_rows, TEXT_ROWS)
    for row in range(rows):
        y0 = row * CELL + 1
        for col in range(0, TEXT_COLS, 2):
            x0 = col * CELL + 1
            for dy in range(6):
                for dx in range(6):
                    offset = ((y0 + dy) * WIDTH + (x0 + dx)) * 3
                    pixels[offset : offset + 3] = bytes(FG)
                    drawn += 1
    with open(path, "wb") as handle:
        handle.write(b"P6\n%d %d\n%d\n" % (WIDTH, HEIGHT, MAXVAL))
        handle.write(bytes(pixels))
    return drawn


def write_evidence(path, ink, model=None, **overrides):
    fields = {
        "cols": TEXT_COLS,
        "rows": TEXT_ROWS,
        "lines": 30,
        "scrollback": 30,
        "capacity": 160,
        "scrolls": 6,
        "chars": 752,
        "wraps": 0,
        "ink": ink,
        "model": ink if model is None else model,
        "sha": "2afdafe3593859bd",
        "kbd": "1052",
        "ok": 1,
    }
    fields.update(overrides)
    line = (
        "# term: screen cols={cols} rows={rows} lines={lines} scrollback={scrollback}"
        " capacity={capacity} scrolls={scrolls} chars={chars} wraps={wraps}"
        " ink={ink} model={model} sha={sha} kbd=0x{kbd} ok={ok}\n"
    ).format(**fields)
    with open(path, "w", encoding="utf-8") as handle:
        handle.write(line)


def self_check():
    """1 ca dương + 9 ca âm trên fixture tự dựng — chứng minh bộ kiểm **không rỗng** (không QEMU)."""
    global FAILS, CHECKS
    tmp = tempfile.mkdtemp(prefix="kt435-term-ppm.")
    shot = os.path.join(tmp, "good.ppm")
    log = os.path.join(tmp, "good.log")
    ink = make_fixture(shot)
    write_evidence(log, ink)
    evidence, why = read_evidence(log)
    if evidence is None:
        print(f"# term_ppm: không đọc được evidence tự dựng: {why}", file=sys.stderr)
        return 2
    cases = 0
    failures = 0

    def expect_accept(what, data, ev):
        nonlocal cases, failures
        global FAILS, CHECKS
        FAILS, CHECKS = 0, 0
        if validate(data, "good", ev) == 0:
            print(f"ok {cases + 1} - term_ppm selftest: {what} được chấp nhận")
            cases += 1
        else:
            print(f"not ok {cases + 1} - term_ppm selftest: {what} bị TỪ CHỐI (quá chặt)")
            cases += 1
            failures += 1

    def expect_reject(what, mutate_pixels, ev=None, mutate_evidence=None):
        nonlocal cases, failures
        global FAILS, CHECKS
        data = bytearray(open(shot, "rb").read())
        mutate_pixels(data)
        case_evidence = dict(ev if ev is not None else evidence)
        if mutate_evidence is not None:
            mutate_evidence(case_evidence)
        FAILS, CHECKS = 0, 0
        if validate(bytes(data), "bad", case_evidence) != 0:
            print(f"ok {cases + 1} - term_ppm selftest: {what} ⇒ ĐỎ")
        else:
            print(f"not ok {cases + 1} - term_ppm selftest: {what} vẫn XANH (bộ kiểm rỗng)")
            failures += 1
        cases += 1

    header = len(b"P6\n%d %d\n%d\n" % (WIDTH, HEIGHT, MAXVAL))

    def set_pixel(data, x, y, color):
        offset = header + (y * WIDTH + x) * 3
        data[offset : offset + 3] = bytes(color)

    def fill(data, color):
        data[header:] = bytes(color) * (WIDTH * HEIGHT)

    expect_accept("fixture lưới chữ khớp evidence", open(shot, "rb").read(), evidence)
    expect_reject("ảnh toàn đen (không vẽ chữ)", lambda d: fill(d, BG))
    expect_reject("ảnh toàn trắng (khối trắng, không phải chữ)", lambda d: fill(d, FG))
    expect_reject("một pixel trắng ngoài vùng lưới", lambda d: set_pixel(d, 400, 300, FG))
    expect_reject("một pixel lạ (nửa vẽ dở)", lambda d: set_pixel(d, 100, 100, (17, 17, 17)))
    expect_reject(
        "evidence ink lệch 1 so với ảnh",
        lambda d: None,
        mutate_evidence=lambda ev: ev.__setitem__("ink", str(int(ev["ink"]) + 1)),
    )
    expect_reject(
        "evidence ink != model (mô hình tự mâu thuẫn)",
        lambda d: None,
        mutate_evidence=lambda ev: ev.__setitem__("model", str(int(ev["model"]) + 2)),
    )
    expect_reject(
        "evidence sha=0",
        lambda d: None,
        mutate_evidence=lambda ev: ev.__setitem__("sha", "0" * 16),
    )
    expect_reject(
        "evidence cols/rows sai",
        lambda d: None,
        mutate_evidence=lambda ev: ev.__setitem__("rows", "25"),
    )
    # Chỉ ba hàng chữ: vẫn có thể khớp ink nếu evidence nói đúng, nên phải hạ ink cho khớp **và**
    # bộ kiểm phải đỏ vì **cấu trúc** (số hàng), không vì số pixel.
    few = os.path.join(tmp, "few.ppm")
    few_ink = make_fixture(few, text_rows=3)
    few_ev = dict(evidence)
    few_ev["ink"] = str(few_ink)
    few_ev["model"] = str(few_ink)
    expect_reject(
        "chỉ 3 hàng chữ (khớp ink nhưng thiếu cấu trúc)",
        lambda d: d.__setitem__(slice(None), open(few, "rb").read()),
        ev=few_ev,
    )

    for path in (shot, log, few):
        try:
            os.unlink(path)
        except OSError:
            pass
    try:
        os.rmdir(tmp)
    except OSError:
        pass
    print(f"# term_ppm --selftest: {cases - failures}/{cases}")
    return 0 if failures == 0 else 1


def main(argv):
    if len(argv) == 1 and argv[0] == "--selftest":
        return self_check()
    shot = None
    log = None
    index = 0
    while index < len(argv):
        if argv[index] == "--evidence":
            if index + 1 >= len(argv):
                print("term_ppm.py: --evidence cần đường dẫn", file=sys.stderr)
                return 2
            log = argv[index + 1]
            index += 2
            continue
        if shot is None:
            shot = argv[index]
        else:
            print("term_ppm.py: tham số lạ", file=sys.stderr)
            return 2
        index += 1
    if shot is None:
        print("dùng: term_ppm.py <shot.ppm> --evidence <log> | --selftest", file=sys.stderr)
        return 2
    try:
        data = open(shot, "rb").read()
    except OSError as exc:
        print(f"# term_ppm: không đọc được {shot}: {exc}", file=sys.stderr)
        return 2
    evidence = None
    if log is not None:
        evidence, why = read_evidence(log)
        if evidence is None:
            print(f"# term_ppm: {why}", file=sys.stderr)
            return 2
    rc = validate(data, os.path.basename(shot), evidence)
    print(f"# term_ppm: {CHECKS} kiểm, {FAILS} đỏ")
    return rc


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
