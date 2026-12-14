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

# **`KT-435b`** — chấm **"phím → pixel"** (`--expect-key`)

Ảnh gộp `product-gpu-input` echo ký tự vừa gõ vào terminal rồi in thêm dòng
`# term: key a … ink_before=… ink_after=… sha_before=… sha_after=… ok=1`. Chế độ này kiểm **ba**
nguồn khớp nhau, không tin một dòng evidence:

1. **glyph** lấy từ **nguồn font thật** — `lib/vifast-virtio/src/gpu.rs` (`FONT_8X8`) — parse
   theo đúng comment `// 0x61 'a'` của bảng, **không** chép bitmap vào bộ kiểm;
2. **ô ký tự** `--cell <row>,<col>` trên ảnh chụp phải **bằng từng bit** glyph đó (nền đen/ô trắng);
3. `ink_after − ink_before` phải **đúng** số pixel bật của glyph (con trỏ khối di chuyển sang ô kế
   nên triệt tiêu), `ink_after` phải bằng số pixel chữ **đếm lại** trên ảnh, `sha_before != sha_after`.

Dùng:
    python3 term_ppm.py <shot.ppm> --evidence <log>    # chấm ảnh chụp + log của lần boot
    python3 term_ppm.py <shot.ppm> --evidence <log> --expect-key a \
        --font lib/vifast-virtio/src/gpu.rs --cell 23,7    # ca KT-435b
    python3 term_ppm.py <shot.ppm>                     # chấm ảnh, bỏ qua đối chiếu số
    python3 term_ppm.py --selftest                     # ca dương/âm (không QEMU)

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
# **`KT-780`** (`DM-12`): terminal dùng ô **8×16** (rộng 8 để đủ nét chữ Việt, cao 16 để có chỗ
# cho dấu thanh ở trên **và** dấu nặng ở dưới). 80 × 24 × 16 = 640×384 px vẫn trong khung 480.
CELL_W = 8
CELL_H = 16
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

#: **`KT-435b`** — dòng evidence của phím đã thành pixel (`gpukey_qemu`).
KEY_EVIDENCE_RX = re.compile(
    r"^# term: key (\S) code=(\d+) ascii=0x([0-9a-f]{2}) ink_before=(\d+) ink_after=(\d+)"
    r" sha_before=([0-9a-f]{16}) sha_after=([0-9a-f]{16}) chars_before=(\d+) chars_after=(\d+)"
    r" rounds=(\d+) events=(\d+) key_downs=(\d+) errors=(\d+) fed=(\d+) get=0x([0-9a-f]+)"
    r" bytes=(\d+) ok=(\d+)$"
)

#: Đường dẫn **nguồn font** mặc định của bộ kiểm (một nguồn với driver vẽ: `vifast_virtio::gpu`).
# **`KT-780`** — nguồn font là bảng **8×16** (`glyph8x16_table.rs`), một nguồn với driver vẽ
# (`vifast_virtio::glyph8x16`, đường mà `term.rs` dùng). Bảng 8×8 của `gpu.rs` không còn dùng cho
# terminal, nên đọc nó sẽ chấm sai mô hình.
FONT_PATH = os.path.normpath(
    os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "lib",
                 "vifast-virtio", "src", "glyph8x16_table.rs")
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


#: Một dòng của bảng `FONT8X16`: 16 byte rồi comment `// 0x61 a U+0061` (nguồn: `glyph8x16_table.rs`).
FONT_ROW_RX = re.compile(
    r"^\s*\[((?:0x[0-9a-fA-F]{1,2},\s*){15}0x[0-9a-fA-F]{1,2})\],\s*//\s*0x([0-9a-fA-F]{2})\b"
)


def read_key_evidence(path):
    """Đọc dòng `# term: key …` (`KT-435b`) **đầu tiên** trong log; trả dict hoặc `(None, lý do)`."""
    try:
        with open(path, "r", encoding="utf-8", errors="replace") as handle:
            for line in handle:
                match = KEY_EVIDENCE_RX.match(line.rstrip("\n"))
                if match:
                    keys = [
                        "char",
                        "code",
                        "ascii",
                        "ink_before",
                        "ink_after",
                        "sha_before",
                        "sha_after",
                        "chars_before",
                        "chars_after",
                        "rounds",
                        "events",
                        "key_downs",
                        "errors",
                        "fed",
                        "get",
                        "bytes",
                        "ok",
                    ]
                    return dict(zip(keys, match.groups())), None
    except OSError as exc:
        return None, f"không đọc được {path}: {exc}"
    return None, f"không thấy dòng '# term: key …' trong {path}"


def load_font(path):
    """Đọc bảng **font thật** từ nguồn Rust (`FONT8X16`) → `{mã: 16 byte}`; `(None, lý do)` nếu hỏng.

    Đây là **một nguồn** với driver vẽ (`vifast_virtio::gpu` dùng đúng bảng này để render), nên bộ
    kiểm không chép bitmap vào mình: đổi font là phép chấm đổi theo (không có bản sao trôi).
    """
    try:
        with open(path, "r", encoding="utf-8", errors="replace") as handle:
            lines = handle.read().splitlines()
    except OSError as exc:
        return None, f"không đọc được font {path}: {exc}"
    table = {}
    for line in lines:
        match = FONT_ROW_RX.match(line)
        if not match:
            continue
        try:
            bits = tuple(int(part.strip(), 16) for part in match.group(1).split(","))
        except ValueError:
            continue
        if len(bits) != 16:
            continue
        table[int(match.group(2), 16)] = bits
    if len(table) < 95:
        return None, f"font {path}: chỉ đọc được {len(table)}/95 glyph"
    return table, None


def glyph_ink(bits):
    """Số pixel bật của một glyph **8×16** (bit 0 = trái nhất, đúng quy ước `glyph8x16_pixel`)."""
    return sum(bin(byte).count("1") for byte in bits)


def cell_matches(pixels, width, row, col, bits):
    """Đếm pixel lệch của ô `(row, col)` so với glyph `bits`; trả `(lệch, số pixel chữ kỳ vọng)`."""
    wrong = 0
    ink = 0
    for dy in range(CELL_H):
        for dx in range(CELL_W):
            x = col * CELL_W + dx
            y = row * CELL_H + dy
            offset = (y * width + x) * 3
            pixel = (pixels[offset], pixels[offset + 1], pixels[offset + 2])
            want_fg = (bits[dy] >> dx) & 1 != 0
            if want_fg:
                ink += 1
                if pixel != FG:
                    wrong += 1
            elif pixel != BG:
                wrong += 1
    return wrong, ink


def analyse(pixels, width, height):
    """Đếm pixel chữ/nền/lạ + hàng/ô có chữ; trả dict số đo (không quyết định PASS/FAIL)."""
    total = width * height
    fg = 0
    other = 0
    rows = set()
    cells = set()
    outside = 0
    text_w = TEXT_COLS * CELL_W
    text_h = TEXT_ROWS * CELL_H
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
        rows.add(y // CELL_H)
        cells.add((y // CELL_H, x // CELL_W))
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


def validate_key(data, label, screen_ev, key_ev, font, row, col, expect_char):
    """Chấm ảnh **sau echo** cho đúng ký tự vừa gõ (`KT-435b`); trả 0 nếu mọi ca đạt.

    Ba nguồn phải khớp: **glyph** (đọc từ nguồn font thật) — **ô ký tự** trên ảnh chụp —
    **số đo** `ink_before/ink_after` của evidence (do mô hình terminal tính độc lập với ảnh).
    """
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

    # (0) evidence: ký tự đúng kỳ vọng + mã ASCII + phím nhấn thật + không lỗi.
    want_code = ord(expect_char)
    if key_ev["char"] == expect_char and int(key_ev["ascii"], 16) == want_code:
        ok(f"{label}: evidence key='{expect_char}' ascii=0x{want_code:02x}")
    else:
        bad(
            f"{label}: evidence key='{key_ev['char']}' ascii=0x{key_ev['ascii']}, "
            f"đòi '{expect_char}'/0x{want_code:02x}"
        )
    if key_ev["ok"] == "1" and key_ev["errors"] == "0":
        ok(f"{label}: evidence ok=1 errors=0")
    else:
        bad(f"{label}: evidence ok={key_ev['ok']} errors={key_ev['errors']}, đòi 1/0")

    # (1) glyph từ **nguồn font**; số pixel chữ của glyph là mức tăng ink kỳ vọng.
    bits = font.get(want_code)
    if bits is None:
        bad(f"{label}: font không có glyph cho 0x{want_code:02x}")
        return 1
    delta = glyph_ink(bits)
    ink_before = int(key_ev["ink_before"])
    ink_after = int(key_ev["ink_after"])
    if ink_after - ink_before == delta:
        ok(f"{label}: ink_after−ink_before={ink_after - ink_before} == glyph ink {delta}")
    else:
        bad(
            f"{label}: ink_after−ink_before={ink_after - ink_before}, "
            f"glyph '{expect_char}' có {delta} pixel bật"
        )

    # (2) evidence màn hình **sau echo** khớp dòng key + mô hình tự khớp.
    if int(screen_ev["ink"]) == ink_after and int(screen_ev["model"]) == ink_after:
        ok(f"{label}: '# term: screen' ink=model={ink_after} == key ink_after")
    else:
        bad(
            f"{label}: screen ink={screen_ev['ink']} model={screen_ev['model']}, "
            f"key ink_after={ink_after}"
        )
    if screen_ev["sha"] == key_ev["sha_after"]:
        ok(f"{label}: screen sha == key sha_after ({key_ev['sha_after']})")
    else:
        bad(f"{label}: screen sha={screen_ev['sha']} != key sha_after={key_ev['sha_after']}")
    if key_ev["sha_before"] != key_ev["sha_after"]:
        ok(f"{label}: sha_before != sha_after (nội dung đổi sau phím)")
    else:
        bad(f"{label}: sha_before == sha_after — phím không làm đổi framebuffer")
    if screen_ev["ok"] != "1":
        bad(f"{label}: '# term: screen' ok={screen_ev['ok']}, đòi 1")
    else:
        ok(f"{label}: '# term: screen' ok=1")

    # (3) ảnh chụp: số pixel chữ == ink_after; ô `(row, col)` == glyph **từng bit**.
    stats = analyse(pixels, width, height)
    if stats["other"] == 0:
        ok(f"{label}: toàn bộ {stats['total']} pixel là nền/chữ (0 pixel lạ)")
    else:
        bad(f"{label}: {stats['other']}/{stats['total']} pixel lạ (không phải nền hay chữ)")
    if stats["fg"] == ink_after:
        ok(f"{label}: ảnh chụp có đúng {ink_after} pixel chữ như evidence")
    else:
        bad(f"{label}: ảnh chụp có {stats['fg']} pixel chữ, evidence nói {ink_after}")
    wrong, cell_ink = cell_matches(pixels, width, row, col, bits)
    if wrong == 0 and cell_ink == delta:
        ok(f"{label}: ô ({row},{col}) đúng glyph '{expect_char}' ({cell_ink} pixel, 0 lệch)")
    else:
        bad(
            f"{label}: ô ({row},{col}) lệch {wrong} pixel / {cell_ink} pixel chữ "
            f"(glyph '{expect_char}' có {delta})"
        )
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
    if stats["outside"] == 0:
        ok(f"{label}: 0 pixel chữ ngoài vùng lưới {TEXT_COLS}×{TEXT_ROWS} ô")
    else:
        bad(f"{label}: {stats['outside']} pixel chữ ngoài vùng lưới (terminal vẽ lem)")
    return 0 if FAILS == 0 else 1


def make_fixture(path, text_rows=24):
    """Dựng fixture "giống terminal": nền đen + các khối chữ trắng trên `text_rows` hàng.

    Mỗi khối là một hình chữ nhật 6×6 trong ô 8×16 (đủ để kiểm cấu trúc). Trả **số pixel đã vẽ**
    để evidence của ca dương ghi đúng con số ấy (bộ kiểm so ảnh với evidence, không so hằng).
    """
    pixels = bytearray(WIDTH * HEIGHT * 3)
    drawn = 0
    rows = min(text_rows, TEXT_ROWS)
    for row in range(rows):
        y0 = row * CELL_H + 1
        for col in range(0, TEXT_COLS, 2):
            x0 = col * CELL_W + 1
            for dy in range(6):
                for dx in range(6):
                    offset = ((y0 + dy) * WIDTH + (x0 + dx)) * 3
                    pixels[offset : offset + 3] = bytes(FG)
                    drawn += 1
    with open(path, "wb") as handle:
        handle.write(b"P6\n%d %d\n%d\n" % (WIDTH, HEIGHT, MAXVAL))
        handle.write(bytes(pixels))
    return drawn


def key_line(char, code, ascii_code, ink_before, ink_after, **overrides):
    """Một dòng `# term: key …` (`KT-435b`) — **chỉ** dùng cho selftest/evidence tổng hợp."""
    fields = {
        "char": char,
        "code": code,
        "ascii": "%02x" % ascii_code,
        "ink_before": ink_before,
        "ink_after": ink_after,
        "sha_before": "1111111111111111",
        "sha_after": "2222222222222222",
        "chars_before": 752,
        "chars_after": 753,
        "rounds": 1,
        "events": 3,
        "key_downs": 1,
        "errors": 0,
        "fed": 1,
        "get": "0x100",
        "bytes": 1,
        "ok": 1,
    }
    fields.update(overrides)
    return (
        "# term: key {char} code={code} ascii=0x{ascii} ink_before={ink_before}"
        " ink_after={ink_after} sha_before={sha_before} sha_after={sha_after}"
        " chars_before={chars_before} chars_after={chars_after} rounds={rounds}"
        " events={events} key_downs={key_downs} errors={errors} fed={fed}"
        " get={get} bytes={bytes} ok={ok}\n"
    ).format(**fields)


def write_key_evidence(path, char, code, ascii_code, ink_before, ink_after, **overrides):
    """Ghi **thêm** dòng `# term: key …` vào `path` (giữ dòng `# term: screen` đã có)."""
    with open(path, "a", encoding="utf-8") as handle:
        handle.write(
            key_line(char, code, ascii_code, ink_before, ink_after, **overrides)
        )


def make_key_fixture(path, font, char="a", row=23, col=7):
    """Fixture "sau echo": lưới chữ mẫu + **glyph thật** của `char` ở ô `(row, col)`.

    Trả **tổng số pixel chữ** của ảnh để evidence tự dựng ghi đúng con số ấy (bộ kiểm so ảnh với
    evidence, không so hằng).
    """
    make_fixture(path)
    bits = font[ord(char)]
    header = len(b"P6\n%d %d\n%d\n" % (WIDTH, HEIGHT, MAXVAL))
    with open(path, "rb") as handle:
        data = bytearray(handle.read())
    for dy in range(CELL_H):
        for dx in range(CELL_W):
            offset = header + ((row * CELL_H + dy) * WIDTH + (col * CELL_W + dx)) * 3
            value = FG if (bits[dy] >> dx) & 1 != 0 else BG
            data[offset : offset + 3] = bytes(value)
    fg = 0
    for index in range(header, len(data), 3):
        if (data[index], data[index + 1], data[index + 2]) == FG:
            fg += 1
    with open(path, "wb") as handle:
        handle.write(bytes(data))
    return fg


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
    """15 ca (dương + âm, gồm 5 ca **phím → pixel**) trên fixture tự dựng — không QEMU.

    Chứng minh bộ kiểm **không rỗng**: mỗi ca âm phải ĐỎ, ca dương phải XANH; ca `KT-435b`
    kiểm glyph từ **nguồn font**, ô `(23,7)` và `ink_after − ink_before` (không tin một dòng
    evidence).
    """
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

    # -- **`KT-435b`** — ca "phím → pixel": glyph đọc từ **nguồn font** + ô trên ảnh + ink delta.
    font, why = load_font(FONT_PATH)
    if font is None:
        print(f"not ok - term_ppm selftest: {why}", file=sys.stderr)
        failures += 1
    else:
        key_shot = os.path.join(tmp, "key.ppm")
        key_log = os.path.join(tmp, "key.log")
        key_fg = make_key_fixture(key_shot, font, "a")
        delta = glyph_ink(font[ord("a")])
        write_evidence(key_log, key_fg)
        write_key_evidence(
            key_log,
            "a",
            30,
            0x61,
            key_fg - delta,
            key_fg,
            sha_before="13579bdf13579bdf",
            sha_after="2afdafe3593859bd",
        )
        key_screen, _ = read_evidence(key_log)
        key_ev, _ = read_key_evidence(key_log)
        key_data = open(key_shot, "rb").read()

        def expect_accept_key(what):
            nonlocal cases, failures
            global FAILS, CHECKS
            FAILS, CHECKS = 0, 0
            if validate_key(key_data, "good-key", key_screen, key_ev, font, 23, 7, "a") == 0:
                print(f"ok {cases + 1} - term_ppm selftest: {what} được chấp nhận")
            else:
                print(
                    f"not ok {cases + 1} - term_ppm selftest: {what} bị TỪ CHỐI (quá chặt)"
                )
                failures += 1
            cases += 1

        def expect_reject_key(what, data=None, screen=None, ev=None):
            nonlocal cases, failures
            global FAILS, CHECKS
            FAILS, CHECKS = 0, 0
            if validate_key(
                key_data if data is None else data,
                "bad-key",
                key_screen if screen is None else screen,
                key_ev if ev is None else ev,
                font,
                23,
                7,
                "a",
            ) != 0:
                print(f"ok {cases + 1} - term_ppm selftest: {what} ⇒ ĐỎ")
            else:
                print(f"not ok {cases + 1} - term_ppm selftest: {what} vẫn XANH (bộ kiểm rỗng)")
                failures += 1
            cases += 1

        expect_accept_key("ảnh có đúng glyph 'a' ở ô (23,7) + ink delta")

        wrong_shot = os.path.join(tmp, "key-wrong.ppm")
        wrong_fg = make_key_fixture(wrong_shot, font, "b")
        wrong_ev = dict(key_ev)
        wrong_ev["ink_after"] = str(wrong_fg)
        wrong_screen = dict(key_screen)
        wrong_screen["ink"] = str(wrong_fg)
        wrong_screen["model"] = str(wrong_fg)
        expect_reject_key(
            "ảnh có glyph 'b' nhưng evidence nói 'a'",
            data=open(wrong_shot, "rb").read(),
            screen=wrong_screen,
            ev=wrong_ev,
        )
        bad_ink = dict(key_ev)
        bad_ink["ink_after"] = str(key_fg + 1)
        expect_reject_key("ink_after lệch 1 so với glyph", ev=bad_ink)
        same_sha = dict(key_ev)
        same_sha["sha_before"] = same_sha["sha_after"]
        expect_reject_key("sha_before == sha_after", ev=same_sha)
        wrong_char = dict(key_ev)
        wrong_char["char"] = "b"
        expect_reject_key("dòng key nói 'b' (kỳ vọng 'a')", ev=wrong_char)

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
    expect_key = None
    font_path = FONT_PATH
    cell = (23, 7)
    index = 0
    while index < len(argv):
        if argv[index] == "--evidence":
            if index + 1 >= len(argv):
                print("term_ppm.py: --evidence cần đường dẫn", file=sys.stderr)
                return 2
            log = argv[index + 1]
            index += 2
            continue
        if argv[index] == "--expect-key":
            if index + 1 >= len(argv):
                print("term_ppm.py: --expect-key cần một ký tự", file=sys.stderr)
                return 2
            expect_key = argv[index + 1]
            index += 2
            continue
        if argv[index] == "--font":
            if index + 1 >= len(argv):
                print("term_ppm.py: --font cần đường dẫn", file=sys.stderr)
                return 2
            font_path = argv[index + 1]
            index += 2
            continue
        if argv[index] == "--cell":
            if index + 1 >= len(argv):
                print("term_ppm.py: --cell cần ROW,COL", file=sys.stderr)
                return 2
            try:
                row_text, col_text = argv[index + 1].split(",", 1)
                cell = (int(row_text), int(col_text))
            except ValueError:
                print("term_ppm.py: --cell phải có dạng ROW,COL", file=sys.stderr)
                return 2
            index += 2
            continue
        if shot is None:
            shot = argv[index]
        else:
            print("term_ppm.py: tham số lạ", file=sys.stderr)
            return 2
        index += 1
    if shot is None:
        print(
            "dùng: term_ppm.py <shot.ppm> [--evidence <log> [--expect-key <c> "
            "--font <gpu.rs> --cell ROW,COL]] | --selftest",
            file=sys.stderr,
        )
        return 2
    if expect_key is not None and len(expect_key) != 1:
        print("term_ppm.py: --expect-key cần đúng một ký tự ASCII", file=sys.stderr)
        return 2
    try:
        data = open(shot, "rb").read()
    except OSError as exc:
        print(f"# term_ppm: không đọc được {shot}: {exc}", file=sys.stderr)
        return 2
    if expect_key is not None:
        if log is None:
            print("term_ppm.py: --expect-key cần --evidence", file=sys.stderr)
            return 2
        screen, why = read_evidence(log)
        if screen is None:
            print(f"# term_ppm: {why}", file=sys.stderr)
            return 2
        key_ev, why = read_key_evidence(log)
        if key_ev is None:
            print(f"# term_ppm: {why}", file=sys.stderr)
            return 2
        font, why = load_font(font_path)
        if font is None:
            print(f"# term_ppm: {why}", file=sys.stderr)
            return 2
        rc = validate_key(
            data, os.path.basename(shot), screen, key_ev, font, cell[0], cell[1], expect_key
        )
        print(f"# term_ppm: {CHECKS} kiểm, {FAILS} đỏ")
        return rc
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
