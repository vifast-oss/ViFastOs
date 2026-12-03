#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
"""**`KT-423j-b`** — kiểm ảnh chụp màn hình PPM (`screendump`) của **GPU vẽ từ U-mode**.

# Vì sao viết lại (không "nới" phép kiểm)

Bản `KT-263`/`KT-271` kiểm ảnh của ảnh `ktest-gpu`: hình chữ nhật đỏ + chữ `ViFast` + ba dòng
console do **driver `virtio_gpu` trong kernel** vẽ. `KT-423f` đã xoá driver đó; từ `KT-423j-b`
hình do **`gpu_qemu` U-mode** vẽ (crate `vifast-gpusrv`): 640×480 chia **bốn vùng 2×2** — đỏ |
lục | lam | trắng. Bộ kiểm cũ không còn đo được gì, nhưng **không** được thay bằng một phép
kiểm yếu hơn: ở đây so **toàn bộ 307.200 pixel** với bốn màu đúng (không lấy mẫu).

Hợp đồng với `v2/user/programs/gpu_qemu.rs` (cùng bốn màu, cùng cách chia đôi):

| vùng | màu RGB | điều kiện |
|---|---|---|
| trên-trái | `(255, 0, 0)` | `x < 320 && y < 240` |
| trên-phải | `(0, 255, 0)` | `x >= 320 && y < 240` |
| dưới-trái | `(0, 0, 255)` | `x < 320 && y >= 240` |
| dưới-phải | `(255, 255, 255)` | `x >= 320 && y >= 240` |

Điều kiện (fail-closed; mỗi ca in `ok`/`not ok`):

1. header `P6`, `maxval = 255`, kích thước **640×480** — đúng cỡ resource driver tạo;
2. **mọi** pixel thuộc đúng một trong bốn vùng màu (đếm số pixel lệch, không chỉ mẫu);
3. bốn điểm giữa mỗi vùng đúng màu (báo cáo màu **đọc được** cho log nghiệm thu);
4. bốn điểm sát biên giữa bốn vùng đúng màu (biên **chính xác**, không lem);
5. tổng số pixel mỗi vùng = `320 × 240 = 76.800` (bốn vùng phủ kín ảnh).

Dùng:
    python3 gpu_ppm.py <tệp.ppm>              # kiểm ảnh chụp
    python3 gpu_ppm.py --make-fixture <tệp>   # dựng PPM kỳ vọng (fixture cho tự kiểm)
    python3 gpu_ppm.py --ppm-selftest         # 1 ca dương + 5 ca âm trên fixture (không QEMU)

`--ppm-selftest` được **`gpu.sh --red-selftest`** (bước cổng `step_gpu_red` của
`v2/bin/lib/steps_gate.sh`) gọi — cố ý không đặt tên trùng cờ tự kiểm chuẩn: checker `KT-134` chỉ quét
lời gọi trong `v2/bin/**` (không truy được lời gọi lồng trong script runner), nên tên đó sẽ bị
báo "mồ côi" oan. Bản thân `gpu.sh` đã có cổng gọi đúng cờ của nó.
Exit: 0 = mọi ca đạt; 1 = có ca đỏ; 2 = không đọc được tệp/tham số.
"""

import os
import sys
import tempfile

WIDTH = 640
HEIGHT = 480
HALF_W = WIDTH // 2
HALF_H = HEIGHT // 2
MAXVAL = 255

# Bốn vùng — **đúng thứ tự** `QUADS` của `gpu_qemu.rs`.
RED = (255, 0, 0)
GREEN = (0, 255, 0)
BLUE = (0, 0, 255)
WHITE = (255, 255, 255)

#: `(x0, y0, x1, y1, màu, tên)` — nửa mở `[x0, x1) × [y0, y1)`.
QUADS = (
    (0, 0, HALF_W, HALF_H, RED, "trên-trái/đỏ"),
    (HALF_W, 0, WIDTH, HALF_H, GREEN, "trên-phải/lục"),
    (0, HALF_H, HALF_W, HEIGHT, BLUE, "dưới-trái/lam"),
    (HALF_W, HALF_H, WIDTH, HEIGHT, WHITE, "dưới-phải/trắng"),
)
#: Số pixel mỗi vùng (`320 × 240`).
QUAD_PIXELS = HALF_W * HALF_H

FAILS = 0
CHECKS = 0


def ok(what):
    global CHECKS
    CHECKS += 1
    print(f"ok {CHECKS} - ppm: {what}")


def bad(what):
    global FAILS
    FAILS += 1
    print(f"not ok - ppm: {what}")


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


def quad_of(x, y):
    """Chỉ số vùng của pixel `(x, y)` (0..3) — cùng công thức `fill_quads` của `gpu_qemu.rs`."""
    top = y < HALF_H
    left = x < HALF_W
    if top and left:
        return 0
    if top:
        return 1
    if left:
        return 2
    return 3


def expected(x, y):
    return QUADS[quad_of(x, y)][4]


def validate(data, label="ppm"):
    """Chấm **một** ảnh PPM; trả 0 nếu mọi ca đạt."""
    parsed = parse_ppm(data)
    if parsed is None:
        bad(f"{label}: header P6/độ dài không hợp lệ")
        return 1
    width, height, maxval, pixels = parsed
    # (1) header — dừng ngay nếu sai cỡ: mọi phép dưới đây giả định 640×480×255.
    if (width, height) != (WIDTH, HEIGHT):
        bad(f"{label}: kích thước {width}×{height}, đòi {WIDTH}×{HEIGHT}")
        return 1
    ok(f"{label}: kích thước {width}×{height} đúng cỡ resource CREATE_2D")
    if maxval != MAXVAL:
        bad(f"{label}: maxval={maxval}, đòi {MAXVAL}")
        return 1
    ok(f"{label}: maxval={MAXVAL}")

    def get(x, y):
        offset = (y * width + x) * 3
        return tuple(pixels[offset : offset + 3])

    # (2) **mọi** pixel thuộc đúng vùng màu — không lấy mẫu.
    wrong = 0
    counts = [0, 0, 0, 0]
    for y in range(HEIGHT):
        row = y * width
        for x in range(WIDTH):
            offset = (row + x) * 3
            got = tuple(pixels[offset : offset + 3])
            quad = quad_of(x, y)
            counts[quad] += 1
            if got != QUADS[quad][4]:
                wrong += 1
    if wrong == 0:
        ok(f"{label}: toàn bộ {WIDTH * HEIGHT} pixel thuộc đúng bốn vùng màu")
    else:
        bad(f"{label}: {wrong}/{WIDTH * HEIGHT} pixel lệch màu vùng của nó")
    # (5) mỗi vùng đúng 76.800 pixel.
    for index, (_, _, _, _, color, name) in enumerate(QUADS):
        if counts[index] == QUAD_PIXELS:
            ok(f"{label}: vùng {name} đúng {QUAD_PIXELS} pixel")
        else:
            bad(f"{label}: vùng {name} có {counts[index]} pixel, đòi {QUAD_PIXELS}")

    # (3) bốn điểm giữa vùng — in màu **đọc được** cho log nghiệm thu.
    for index, (x0, y0, x1, y1, color, name) in enumerate(QUADS):
        x = (x0 + x1) // 2
        y = (y0 + y1) // 2
        got = get(x, y)
        if got == color:
            ok(f"{label}: giữa vùng {name} tại ({x},{y}) = RGB{got}")
        else:
            bad(f"{label}: giữa vùng {name} tại ({x},{y}) = RGB{got}, đòi RGB{color}")
    # (4) bốn điểm sát biên giữa bốn vùng (biên chính xác, không lem).
    borders = (
        (HALF_W - 1, HALF_H - 1, RED, "trong biên phải-dưới của đỏ"),
        (HALF_W, HALF_H - 1, GREEN, "ngoài biên trái của đỏ ⇒ lục"),
        (HALF_W - 1, HALF_H, BLUE, "ngoài biên dưới của đỏ ⇒ lam"),
        (HALF_W, HALF_H, WHITE, "điểm đầu vùng trắng"),
    )
    for x, y, color, why in borders:
        got = get(x, y)
        if got == color:
            ok(f"{label}: biên ({x},{y}) {why} = RGB{got}")
        else:
            bad(f"{label}: biên ({x},{y}) {why} = RGB{got}, đòi RGB{color}")
    return 0 if FAILS == 0 else 1


def make_fixture(path):
    """Dựng PPM **kỳ vọng** (bốn vùng 2×2) — fixture cho `--ppm-selftest` (không phải bằng chứng)."""
    pixels = bytearray(WIDTH * HEIGHT * 3)
    for y in range(HEIGHT):
        for x in range(WIDTH):
            offset = (y * WIDTH + x) * 3
            pixels[offset : offset + 3] = bytes(expected(x, y))
    with open(path, "wb") as handle:
        handle.write(b"P6\n%d %d\n%d\n" % (WIDTH, HEIGHT, MAXVAL))
        handle.write(bytes(pixels))
    return 0


def self_check():
    """1 ca dương + 5 ca âm: chứng minh bộ kiểm **không rỗng** (không QEMU)."""
    global FAILS, CHECKS
    tmp = tempfile.mkdtemp(prefix="kt423jb-ppm.")
    good = os.path.join(tmp, "good.ppm")
    if make_fixture(good) != 0:
        print("# gpu_ppm: không dựng được fixture", file=sys.stderr)
        return 2
    cases = 0
    failures = 0

    def expect_accept(what, path):
        nonlocal cases, failures
        global FAILS, CHECKS
        FAILS, CHECKS = 0, 0
        rc = validate(open(path, "rb").read())
        cases += 1
        if rc == 0:
            print(f"ok {cases} - gpu_ppm selftest: {what} được chấp nhận")
        else:
            print(f"not ok {cases} - gpu_ppm selftest: {what} bị TỪ CHỐI (quá chặt)")
            failures += 1

    def expect_reject(what, mutate):
        nonlocal cases, failures
        global FAILS, CHECKS
        data = bytearray(open(good, "rb").read())
        mutate(data)
        path = os.path.join(tmp, "bad.ppm")
        with open(path, "wb") as handle:
            handle.write(bytes(data))
        FAILS, CHECKS = 0, 0
        rc = validate(open(path, "rb").read(), "bad")
        cases += 1
        if rc != 0:
            print(f"ok {cases} - gpu_ppm selftest: {what} ⇒ ĐỎ")
        else:
            print(f"not ok {cases} - gpu_ppm selftest: {what} vẫn XANH (bộ kiểm rỗng)")
            failures += 1

    header = len(b"P6\n%d %d\n%d\n" % (WIDTH, HEIGHT, MAXVAL))

    def flip_pixel(data, x, y, color):
        offset = header + (y * WIDTH + x) * 3
        data[offset : offset + 3] = bytes(color)

    expect_accept("fixture bốn vùng màu", good)
    expect_reject("một pixel đỏ ở vùng lục", lambda d: flip_pixel(d, HALF_W + 30, 30, RED))
    expect_reject(
        "biên giữa đỏ/lục lệch một điểm ảnh",
        lambda d: flip_pixel(d, HALF_W, HALF_H - 1, RED),
    )
    expect_reject("ảnh toàn đen (không vẽ)", lambda d: d.__setitem__(slice(header, None), bytes(WIDTH * HEIGHT * 3)))
    expect_reject(
        "header 1280×800 (screendump sai scanout)",
        lambda d: d.__setitem__(
            slice(0, header),
            b"P6\n1280 800\n255\n",
        ),
    )
    expect_reject("maxval 100", lambda d: d.__setitem__(slice(0, 14), b"P6\n640 480\n100\n"))
    try:
        os.unlink(good)
        os.rmdir(tmp)
    except OSError:
        pass
    print(f"# gpu_ppm --ppm-selftest: {cases - failures}/{cases}")
    return 0 if failures == 0 else 1


def main(argv):
    if len(argv) == 2 and argv[0] == "--make-fixture":
        return make_fixture(argv[1])
    if len(argv) == 1 and argv[0] == "--ppm-selftest":
        return self_check()
    if len(argv) != 1:
        print(
            "dùng: gpu_ppm.py <tệp.ppm> | --make-fixture <tệp.ppm> | --ppm-selftest",
            file=sys.stderr,
        )
        return 2
    path = argv[0]
    try:
        with open(path, "rb") as handle:
            data = handle.read()
    except OSError as exc:
        print(f"# gpu_ppm: không đọc được {path}: {exc}", file=sys.stderr)
        return 2
    rc = validate(data, os.path.basename(path))
    print(f"# gpu_ppm: {CHECKS} kiểm, {FAILS} lỗi ({path})")
    return rc


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
