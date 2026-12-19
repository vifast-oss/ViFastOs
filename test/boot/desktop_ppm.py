#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
"""**`KT-840`** — chấm ảnh `screendump` của **desktop 3 panel thật** (`render_desktop_static`,
`termsrv_desktop`: Terminal/Files/Processes + status bar).

# Vì sao có bộ kiểm riêng (không dùng `term_ppm.py`)

`term_ppm.py` (`KT-435`) chấm **terminal-only** 8×16: bảng màu đúng hai màu đen/trắng. Từ
`KT-840` màn hình guest là **desktop đa panel** (`render_desktop_static` + `COLOR_*` của
`user/gpusrv/src/render.rs`) nên nền/viền/chữ dùng 9 màu UI; dùng lại `term_ppm.py` sẽ ĐỎ oan
(chính sức mạnh bảng màu đóng của nó). Bộ kiểm này khoá **cùng lớp bất biến** cho renderer mới:

1. **bảng màu đóng**: mọi pixel thuộc đúng 9 màu `COLOR_*` của `render.rs` (0 pixel lạ/lem);
2. **ba panel** đúng hình học `panel_rects(640, 480)`: nền thân `COLOR_WIN`, **đúng một** panel
   viền focus (`COLOR_FOCUS`, dày 2) còn hai panel còn lại viền `COLOR_EDGE` (1 px);
3. **nhãn + chữ thật**: mỗi panel có pixel chữ tiêu đề `COLOR_FG_TOP` (tên cửa sổ) và có mực
   chữ trong thân (Terminal `COLOR_FG_TERM`; danh sách `COLOR_FG_ITEM`/`COLOR_FG_MID`);
4. **chọn mục**: panel Files có nền `COLOR_EDGE` bên trong thân (hàng đang chọn — không thể
   trùng viền vì viền nằm ngoài vùng kiểm);
5. **status bar** `COLOR_STATUS_BG` đáy + chữ `COLOR_FG_MID`; thanh tiêu đề trên có chữ
   `COLOR_FG_TOP`; khe/lề ngoài panel là nền `COLOR_BG` sạch;
6. `--confirm`: dialog Confirm 360×112 căn giữa có viền focus + chữ tiêu đề trắng.
7. **`KT-884`** `--processes`: panel Processes (panel 2) có mực chữ hàng mục `ListItem`
   (`COLOR_FG_ITEM`) trong thân — bằng chứng Native vẽ process thật, không rỗng. Cờ tuỳ chọn
   để harness cũ (`desktop.sh`) giữ nguyên kỳ vọng.

Dùng:
    python3 test/boot/desktop_ppm.py <shot.ppm> [--confirm] [--processes]

Exit: 0 = mọi ca đạt; 1 = có ca đỏ; 2 = không đọc được tệp/tham số.
"""

import sys

WIDTH = 640
HEIGHT = 480

# **Một nguồn màu**: hằng `COLOR_*` (bgra(r,g,b)) của `user/gpusrv/src/render.rs` — PPM ghi RGB
# nên bộ ba dưới đây đúng là (r,g,b) truyền vào `bgra`.
BG = (17, 21, 28)
WIN = (27, 34, 48)
EDGE = (58, 74, 99)
FG_TOP = (255, 255, 255)
FG_TERM = (155, 228, 155)
FG_MID = (158, 203, 255)
FG_ITEM = (230, 211, 138)
FOCUS = (255, 213, 74)
STATUS_BG = (21, 27, 38)

PALETTE = {BG, WIN, EDGE, FG_TOP, FG_TERM, FG_MID, FG_ITEM, FOCUS, STATUS_BG}

# Hình học `panel_rects`/`status_rect`/`TITLE_H`/`STATUS_H` của `render.rs` tại 640×480.
TITLE_H = 24
STATUS_H = 24
MARGIN = 8
GAP = 8


def panel_rects(width, height):
    content_x = MARGIN
    content_y = TITLE_H + MARGIN
    content_w = width - MARGIN * 2
    content_bottom = height - (STATUS_H + MARGIN)
    content_h = content_bottom - content_y
    top_h = content_h * 3 // 5
    bottom_h = content_h - (top_h + GAP)
    inner_w = content_w - GAP
    left_w = inner_w * 3 // 5
    right_w = inner_w - left_w
    return [
        (content_x, content_y, left_w, top_h),
        (content_x + left_w + GAP, content_y, right_w, top_h),
        (content_x, content_y + top_h + GAP, content_w, bottom_h),
    ]


class Image:
    def __init__(self, width, height, pixels):
        self.width = width
        self.height = height
        self.pixels = pixels

    def at(self, x, y):
        i = (y * self.width + x) * 3
        return tuple(self.pixels[i : i + 3])

    def count_in(self, rect, color):
        x, y, w, h = rect
        n = 0
        for yy in range(max(0, y), min(self.height, y + h)):
            for xx in range(max(0, x), min(self.width, x + w)):
                if self.at(xx, yy) == color:
                    n += 1
        return n


def parse_ppm(path):
    data = open(path, "rb").read()
    if not data.startswith(b"P6"):
        raise ValueError("không phải PPM P6")
    # Header: P6, whitespace, width height, whitespace, maxval, một byte trắng.
    pos = 2
    fields = []
    while len(fields) < 3:
        while pos < len(data) and data[pos : pos + 1] in (b" ", b"\t", b"\r", b"\n"):
            pos += 1
        start = pos
        while pos < len(data) and data[pos : pos + 1] not in (b" ", b"\t", b"\r", b"\n"):
            pos += 1
        fields.append(int(data[start:pos]))
    w, h, mx = fields
    # Đúng một ký tự trắng sau maxval (PPM P6).
    if pos >= len(data) or data[pos : pos + 1] not in (b" ", b"\n", b"\r", b"\t"):
        raise ValueError("thiếu khoảng trắng sau maxval")
    pos += 1
    pixels = data[pos:]
    if mx != 255 or len(pixels) < w * h * 3:
        raise ValueError("maxval/độ dài pixel sai")
    return Image(w, h, pixels[: w * h * 3])


def main(argv):
    args = [a for a in argv if not a.startswith("--")]
    flags = {a for a in argv if a.startswith("--")}
    if len(args) != 1 or flags - {"--confirm", "--processes"}:
        print("dùng: desktop_ppm.py <shot.ppm> [--confirm] [--processes]", file=sys.stderr)
        return 2
    try:
        img = parse_ppm(args[0])
    except (OSError, ValueError) as e:
        print(f"# desktop_ppm: không đọc được {args[0]}: {e}", file=sys.stderr)
        return 2
    checks = 0
    fails = 0

    def tap(ok, what):
        nonlocal checks, fails
        checks += 1
        if ok:
            print(f"ok {checks} - desktop_ppm: {what}")
        else:
            fails += 1
            print(f"not ok {checks} - desktop_ppm: {what}")

    tap(
        (img.width, img.height) == (WIDTH, HEIGHT),
        f"kích thước {img.width}×{img.height} (đúng {WIDTH}×{HEIGHT})",
    )
    if (img.width, img.height) != (WIDTH, HEIGHT):
        print("# desktop_ppm: kích thước sai — dừng")
        return 1

    # (1) bảng màu đóng.
    palette = set()
    for i in range(0, len(img.pixels), 3):
        palette.add(tuple(img.pixels[i : i + 3]))
    stray = palette - PALETTE
    tap(not stray, f"bảng màu đóng: {len(palette)} màu, 0 màu lạ" if not stray else f"màu lạ: {sorted(stray)[:4]}")

    # (2) ba panel: nền thân + đúng một viền focus.
    rects = panel_rects(WIDTH, HEIGHT)
    focused = []
    for idx, (x, y, w, h) in enumerate(rects):
        tap(img.at(x + w - 3, y + h - 3) == WIN, f"panel {idx}: nền thân COLOR_WIN ở góc trong")
        # Mép phải ở hàng tiêu đề (không phải góc dưới): khi dialog Confirm mở giữa khung, góc
        # dưới-trái panel Terminal nằm **trong** dialog nên ô đó là nền dialog chứ không phải viền.
        tap(img.at(x + w - 1, y + 4) in (EDGE, FOCUS), f"panel {idx}: có viền (EDGE/FOCUS)")
        if img.at(x + 1, y + 1) == FOCUS:
            focused.append(idx)
        else:
            tap(img.at(x + 1, y + 1) == WIN, f"panel {idx}: không focus ⇒ viền mỏng, trong là COLOR_WIN")
    tap(len(focused) == 1, f"đúng một panel focus (focus={focused})")

    # (3)+(4) chữ thật trong từng panel + hàng đang chọn của Files.
    for idx, (x, y, w, h) in enumerate(rects):
        white = img.count_in((x + 1, y + 1, w - 2, 22), FG_TOP)
        tap(white > 20, f"panel {idx}: tiêu đề cửa sổ có mực chữ trắng ({white} px)")
    term_ink = img.count_in(rects[0], FG_TERM)
    tap(term_ink > 200, f"panel Terminal: có mực chữ shell ({term_ink} px)")
    # Hàng mục Files vẽ **trắng** (FG_TOP); Processes rỗng (KT-840 bỏ 2 mục demo vì heap).
    # Đo vùng thân Window Files dưới tiêu đề 24 px để không lẫn chữ tiêu đề.
    fx, fy, fw, fh = rects[1]
    rows_ink = img.count_in((fx + 1, fy + 24, fw - 2, fh - 30), FG_TOP)
    tap(rows_ink > 50, f"panel Files: có mực chữ hàng mục ({rows_ink} px)")
    # Nền chọn mục (COLOR_EDGE) bên trong thân Files — trừ viền 2 px.
    fx, fy, fw, fh = rects[1]
    inner_edge = img.count_in((fx + 2, fy + 2, fw - 4, fh - 4), EDGE)
    tap(inner_edge > 100, f"panel Files: có nền mục đang chọn COLOR_EDGE ({inner_edge} px)")
    # **`KT-884`** (tuỳ chọn `--processes`) — panel Processes có mực chữ hàng mục: Native vẽ
    # danh sách process thật (ListItem) thay vì cửa sổ rỗng. Mục không được chọn vẽ FG_ITEM.
    if "--processes" in flags:
        px, py, pw, ph = rects[2]
        proc_ink = img.count_in((px + 1, py + 24, pw - 2, ph - 30), FG_ITEM)
        tap(proc_ink > 50, f"panel Processes: có mực chữ hàng mục ({proc_ink} px)")

    # (5) thanh tiêu đề + status bar + khe/lề nền BG.
    title_ink = img.count_in((0, 0, WIDTH, TITLE_H), FG_TOP)
    tap(title_ink > 50, f"thanh tiêu đề trên có chữ tiêu đề ({title_ink} px)")
    srect = (MARGIN, HEIGHT - STATUS_H, WIDTH - MARGIN * 2, STATUS_H)
    tap(img.at(srect[0] + srect[2] - 2, srect[1] + 1) == STATUS_BG, "status bar có nền COLOR_STATUS_BG")
    status_ink = img.count_in(srect, FG_MID)
    tap(status_ink > 50, f"status bar có chữ trạng thái ({status_ink} px)")
    tap(img.at(2, 200) == BG and img.at(WIDTH - 3, 200) == BG, "lề ngoài panel là nền BG sạch")
    gap_x = MARGIN + panel_rects(WIDTH, HEIGHT)[0][2] + GAP // 2
    tap(img.at(gap_x, 100) == BG, "khe giữa hai panel trên là nền BG sạch")

    # (6) dialog Confirm (tuỳ chọn).
    if "--confirm" in flags:
        dw, dh = 360, 112
        dx, dy = (WIDTH - dw) // 2, (HEIGHT - dh) // 2
        tap(img.at(dx, dy) == FOCUS and img.at(dx + dw - 1, dy + dh - 1) == FOCUS, "dialog Confirm: viền focus ở hai góc")
        tap(img.count_in((dx, dy, dw, dh), FG_TOP) > 20, "dialog Confirm: có tiêu đề trắng")
        tap(img.count_in((dx, dy, dw, dh), FG_MID) > 20, "dialog Confirm: có nhãn mục màu FG_MID")

    print(f"# desktop_ppm: {checks} kiểm, {fails} đỏ — {args[0]}")
    return 0 if fails == 0 else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
