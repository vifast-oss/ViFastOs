#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
"""`KT-760` — chấm ảnh chụp PPM của ca **UI trong guest** (`gpu_qemu` nhánh `virtio-rng`).

# Vì sao có bộ chấm riêng (không dùng lại `term_ppm.py`)

`term_ppm.py` chấm **lưới terminal 8×8** (80×24 ô, mỗi ô một glyph 8×8) — đó là màn hình của
`Term`. Ca **UI** vẽ **cây Semantic UI** bằng font **16×16** (`KT-757`) với bảy màu cố định và
hình học cửa sổ (`WIN_X/WIN_Y/WIN_W/WIN_H`), nên phép kiểm đúng là **khác**: bảng màu, hình học
cửa sổ, và **ba nguồn khớp nhau** về lượng mực chữ Terminal.

# Ba nguồn của phép kiểm mực

1. **Guest đếm trong bộ nhớ** — dòng `# term: ui … ink=<n> …` do chính U-mode in sau khi vẽ.
2. **Ảnh chụp đếm** — bộ chấm này đếm pixel `FG_TERM` trên PPM `screendump`.
3. **Mô hình font** — (tuỳ chọn) `--model <n>` khi runner đã tính mô hình từ bảng glyph.

Hai nguồn đầu **phải bằng nhau**; lệch một pixel là ĐỎ. Nhờ vậy ảnh chụp **không có chữ** (hoặc
chữ sai màu) không thể xanh, đúng bài học `KT-435`/`KT-754`.

# Neo evidence

`UI_EVIDENCE_RX` (trong `gpu.sh`) đòi **đúng một** dòng khớp:
`# term: ui windows=<n> nodes=<n> ink=<n> sha=<16 hex> rng=0x<4 hex> ok=1`.
"""

import sys

#: Bảy màu của renderer guest (`user/gpusrv/src/render.rs`) — RGB, không phải BGRA.
COLOR_BG = (17, 21, 28)
COLOR_WIN = (27, 34, 48)
COLOR_EDGE = (58, 74, 99)
COLOR_FG_TOP = (255, 255, 255)
COLOR_FG_TERM = (155, 228, 155)
COLOR_FG_MID = (158, 203, 255)
COLOR_FG_ITEM = (230, 211, 138)

KNOWN = {
    COLOR_BG,
    COLOR_WIN,
    COLOR_EDGE,
    COLOR_FG_TOP,
    COLOR_FG_TERM,
    COLOR_FG_MID,
    COLOR_FG_ITEM,
}

#: Hình học cửa sổ của renderer guest (`render.rs`): một cửa sổ 608×428 tại (16, 28).
WIN_X, WIN_Y, WIN_W, WIN_H = 16, 28, 608, 428


def read_ppm(path):
    """Đọc PPM nhị phân (P6, maxval 255) → `(width, height, pixels)` với `pixels` là list RGB."""
    with open(path, "rb") as handle:
        data = handle.read()
    if not data.startswith(b"P6"):
        raise SystemExit(f"# ui_ppm: FAIL reason=not-p6 path={path}")
    fields = []
    at = 2
    while len(fields) < 3:
        while at < len(data) and data[at : at + 1].isspace():
            at += 1
        if at < len(data) and data[at : at + 1] == b"#":
            while at < len(data) and data[at : at + 1] != b"\n":
                at += 1
            continue
        start = at
        while at < len(data) and not data[at : at + 1].isspace():
            at += 1
        fields.append(int(data[start:at]))
    at += 1  # một byte whitespace sau maxval
    width, height, maxval = fields
    if maxval != 255:
        raise SystemExit(f"# ui_ppm: FAIL reason=maxval-{maxval}")
    need = width * height * 3
    body = data[at : at + need]
    if len(body) != need:
        raise SystemExit(f"# ui_ppm: FAIL reason=short-body got={len(body)} need={need}")
    pixels = [(body[i], body[i + 1], body[i + 2]) for i in range(0, need, 3)]
    return width, height, pixels


def parse_evidence(path):
    """Đọc dòng `# term: ui …` từ log evidence; trả dict trường→giá trị (đã bỏ `# term: ui`)."""
    with open(path, "rb") as handle:
        raw = handle.read().decode("utf-8", "replace")
    for line in raw.splitlines():
        if line.startswith("# term: ui "):
            fields = {}
            for token in line[len("# term: ui ") :].split():
                if "=" in token:
                    key, value = token.split("=", 1)
                    fields[key] = value
            return fields
    return None


def check(ppm_path, evidence_path, model=None):
    width, height, pixels = read_ppm(ppm_path)
    failures = []
    checks = 0

    # (1) Kích thước đúng khung 640×480 của ảnh sản phẩm riscv64.
    checks += 1
    if (width, height) != (640, 480):
        failures.append(f"size={width}x{height} (đòi 640x480)")

    # (2) Bảng màu đóng: 0 pixel ngoài bảy màu của renderer (chứng minh ảnh do renderer vẽ,
    #     không phải nền rác của framebuffer chưa tô).
    checks += 1
    unknown = 0
    first_unknown = None
    for index, pixel in enumerate(pixels):
        if pixel not in KNOWN:
            unknown += 1
            if first_unknown is None:
                first_unknown = (index % width, index // width, pixel)
    if unknown:
        failures.append(f"pixel la={unknown} dau={first_unknown}")

    # (3) Hình học cửa sổ: góc trên-trái ngoài cửa sổ là nền, góc cửa sổ là viền, thân là WIN.
    checks += 3
    if pixels[2 * width + 2] != COLOR_BG:
        failures.append(f"goc-nen={pixels[2 * width + 2]} (đòi {COLOR_BG})")
    if pixels[WIN_Y * width + WIN_X] != COLOR_EDGE:
        failures.append(f"goc-cua-so={pixels[WIN_Y * width + WIN_X]} (đòi viền {COLOR_EDGE})")
    inner = pixels[(WIN_Y + 12) * width + (WIN_X + 4)]
    if inner != COLOR_WIN:
        failures.append(f"than-cua-so={inner} (đòi {COLOR_WIN})")

    # (4) Ba màu chữ phải **có mặt** — tiêu đề/nhãn (FG_TOP), Terminal (FG_TERM), ListItem (FG_ITEM).
    counts = {color: 0 for color in (COLOR_FG_TOP, COLOR_FG_TERM, COLOR_FG_MID, COLOR_FG_ITEM)}
    for pixel in pixels:
        if pixel in counts:
            counts[pixel] += 1
    for name, color in (
        ("fg_top", COLOR_FG_TOP),
        ("fg_term", COLOR_FG_TERM),
        ("fg_item", COLOR_FG_ITEM),
    ):
        checks += 1
        if counts[color] == 0:
            failures.append(f"{name}=0 (màu {color} không có pixel nào)")

    # (5) **Ba nguồn khớp nhau**: mực Terminal trên ảnh == `ink` guest in ra (và `--model` nếu có).
    evidence = parse_evidence(evidence_path)
    checks += 1
    if evidence is None:
        failures.append("thieu-dong-# term: ui")
    else:
        checks += 1
        try:
            want = int(evidence.get("ink", "-1"))
        except ValueError:
            want = -1
        got = counts[COLOR_FG_TERM]
        if want < 0:
            failures.append(f"ink-evidence-khong-doc-duoc={evidence.get('ink')}")
        elif got != want:
            failures.append(f"ink-anh={got} ink-guest={want}")
        if model is not None:
            checks += 1
            if got != model:
                failures.append(f"ink-anh={got} ink-mo-hinh={model}")
        # (6) Cửa sổ/nút: cây mẫu có đúng một Window và **hai** con trực tiếp (`nodes_seen` của
        # `render_tree` đếm con trực tiếp của Window: Terminal + List — không đệ quy).
        checks += 2
        if evidence.get("windows") != "1":
            failures.append(f"windows={evidence.get('windows')} (đòi 1)")
        if evidence.get("nodes") != "2":
            failures.append(f"nodes={evidence.get('nodes')} (đòi 2)")
        checks += 1
        if evidence.get("ok") != "1":
            failures.append(f"ok={evidence.get('ok')} (đòi 1)")

    for failure in failures:
        print(f"# ui_ppm: FAIL {failure}")
    if failures:
        return 1
    print(
        f"# ui_ppm: {checks} kiểm ĐẠT — khung {width}x{height}, cửa sổ {WIN_W}x{WIN_H} tại "
        f"({WIN_X},{WIN_Y}), ink_anh={counts[COLOR_FG_TERM]} ink_guest="
        f"{evidence.get('ink') if evidence else '?'} pixel_la=0"
    )
    return 0


def selftest():
    """Ca tự kiểm **không QEMU**: dựng PPM tổng hợp rồi khẳng định bộ chấm ĐỎ/XANH đúng chỗ."""
    import os
    import tempfile

    def write_ppm(path, width, height, pixels):
        with open(path, "wb") as handle:
            handle.write(b"P6\n%d %d\n255\n" % (width, height))
            for pixel in pixels:
                handle.write(bytes(pixel))

    def blank(width=640, height=480):
        return [COLOR_BG] * (width * height)

    def put(pixels, width, x, y, color):
        pixels[y * width + x] = color

    tmp = tempfile.mkdtemp(prefix="ui-ppm-")
    cases = 0
    bad = 0

    def expect(name, want_ok, ppm_pixels, evidence_text, model=None, width=640, height=480):
        nonlocal cases, bad
        cases += 1
        ppm_path = os.path.join(tmp, f"{name}.ppm")
        ev_path = os.path.join(tmp, f"{name}.log")
        write_ppm(ppm_path, width, height, ppm_pixels)
        with open(ev_path, "w", encoding="utf-8") as handle:
            handle.write(evidence_text)
        rc = check(ppm_path, ev_path, model)
        ok = rc == 0
        if ok != want_ok:
            bad += 1
            print(f"not ok - ui_ppm selftest {name}: rc={rc} (muốn {'XANH' if want_ok else 'ĐỎ'})")

    def good_pixels(ink=3):
        pixels = blank()
        for x in range(WIN_X, WIN_X + WIN_W):
            put(pixels, 640, x, WIN_Y, COLOR_EDGE)
            put(pixels, 640, x, WIN_Y + WIN_H - 1, COLOR_EDGE)
        for y in range(WIN_Y, WIN_Y + WIN_H):
            put(pixels, 640, WIN_X, y, COLOR_EDGE)
            put(pixels, 640, WIN_X + WIN_W - 1, y, COLOR_EDGE)
        for y in range(WIN_Y + 1, WIN_Y + WIN_H - 1):
            for x in range(WIN_X + 1, WIN_X + WIN_W - 1):
                put(pixels, 640, x, y, COLOR_WIN)
        # chữ: 1 tiêu đề, `ink` pixel Terminal, 1 item
        put(pixels, 640, WIN_X + 8, WIN_Y + 4, COLOR_FG_TOP)
        for index in range(ink):
            put(pixels, 640, WIN_X + 8 + index, WIN_Y + 30, COLOR_FG_TERM)
        put(pixels, 640, WIN_X + 8, WIN_Y + 60, COLOR_FG_ITEM)
        return pixels

    good_ev = "# term: ui windows=1 nodes=2 ink=3 sha=0123456789abcdef rng=0x1044 ok=1\n"

    expect("hop-le", True, good_pixels(3), good_ev)
    expect("hop-le-model", True, good_pixels(3), good_ev, model=3)
    expect("thieu-dong-evidence", False, good_pixels(3), "# term: screen cols=80\n")
    expect("ink-lech", False, good_pixels(3), good_ev.replace("ink=3", "ink=4"))
    expect("model-lech", False, good_pixels(3), good_ev, model=4)
    expect("windows-sai", False, good_pixels(3), good_ev.replace("windows=1", "windows=0"))
    expect("nodes-sai", False, good_pixels(3), good_ev.replace("nodes=2", "nodes=5"))
    expect("ok=0", False, good_pixels(3), good_ev.replace("ok=1", "ok=0"))
    expect("khong-chu-term", False, good_pixels(0), good_ev.replace("ink=3", "ink=0"))
    expect("sai-kich-thuoc", False, blank(320, 200), good_ev, width=320, height=200)

    # pixel lạ: một chấm màu không thuộc bảng
    pixels = good_pixels(3)
    put(pixels, 640, 600, 460, (1, 2, 3))
    expect("pixel-la", False, pixels, good_ev)

    # nền sai: góc ngoài không phải BG
    pixels = good_pixels(3)
    put(pixels, 640, 2, 2, (0, 0, 0))
    expect("nen-sai", False, pixels, good_ev)

    # thiếu viền cửa sổ
    pixels = good_pixels(3)
    put(pixels, 640, WIN_X, WIN_Y, COLOR_WIN)
    expect("thieu-vien", False, pixels, good_ev)

    print(f"# ui_ppm selftest: {cases - bad}/{cases} ca đúng kỳ vọng")
    return 0 if bad == 0 else 1


def main(argv):
    if len(argv) >= 2 and argv[1] == "--selftest":
        return selftest()
    if len(argv) < 3:
        print(
            "dùng: ui_ppm.py <shot.ppm> --evidence <log> [--model <n>] | --selftest",
            file=sys.stderr,
        )
        return 2
    ppm_path = argv[1]
    evidence_path = None
    model = None
    index = 2
    while index < len(argv):
        if argv[index] == "--evidence" and index + 1 < len(argv):
            evidence_path = argv[index + 1]
            index += 2
        elif argv[index] == "--model" and index + 1 < len(argv):
            model = int(argv[index + 1])
            index += 2
        else:
            print(f"tham số lạ: {argv[index]}", file=sys.stderr)
            return 2
    if evidence_path is None:
        print("thiếu --evidence", file=sys.stderr)
        return 2
    return check(ppm_path, evidence_path, model)


if __name__ == "__main__":
    sys.exit(main(sys.argv))
