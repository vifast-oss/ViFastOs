#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
"""**`KT-840`** — gửi sự kiện con trỏ (tablet) tới QEMU qua QMP `input-send-event`.

HMP `sendkey` chỉ gõ phím; tablet/chuột cần `input-send-event` (QMP). Bộ gõ phím vẫn là
`monitor-sendkey`/`sendkey` — tệp này chỉ thêm đường con trỏ:

    qmp-input.py <qmp.sock> click <x> <y>   # ABS_X/ABS_Y + BTN_LEFT nhấn/nhả
    qmp-input.py <qmp.sock> move  <x> <y>   # chỉ ABS_X/ABS_Y

Toạ độ `(x, y)` là **pixel** theo khung 640×480 của `render_desktop`; script tự đổi sang thang
tuyệt đối 0..=32767 của `virtio-tablet` (`PointerState::scale_abs` là nghịch đảo chính xác cho
đầu mút pixel: `raw = round(px * 32767 / (span - 1))`).

Exit: 0 = QMP trả `return`; 1 = QMP trả `error`/đóng sớm; 2 = dùng sai.
"""

import json
import math
import socket
import sys
import time

WIDTH = 640
HEIGHT = 480
ABS_MAX = 32_767


def raw_for(pixel, span):
    # `PointerState::scale_abs` là phép chia **nguyên** `raw * (span-1) / ABS_MAX`; muốn pixel
    # đích rơi đúng vào `pixel` thì `raw` phải **làm tròn lên** (round() của 400*32767/639 ra
    # 20512 ⇒ scale ngược thành 399 — đã đo ở lần chạy đầu).
    if span <= 1:
        return 0
    return min(ABS_MAX, math.ceil(pixel * ABS_MAX / (span - 1)))


def connect(path, deadline=10.0):
    end = time.monotonic() + deadline
    while True:
        try:
            s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
            s.settimeout(5.0)
            s.connect(path)
            return s
        except OSError:
            if time.monotonic() > end:
                raise
            time.sleep(0.02)


def read_message(sock, buf):
    while b"\n" not in buf[0]:
        chunk = sock.recv(4096)
        if not chunk:
            raise RuntimeError("QMP đóng sớm")
        buf[0] += chunk
    line, _, rest = buf[0].partition(b"\n")
    buf[0] = rest
    return json.loads(line)


def command(sock, buf, execute, arguments=None):
    message = {"execute": execute}
    if arguments is not None:
        message["arguments"] = arguments
    sock.sendall(json.dumps(message).encode() + b"\n")
    while True:
        reply = read_message(sock, buf)
        if "return" in reply or "error" in reply:
            return reply


def main(argv):
    if len(argv) != 4 or argv[1] not in ("click", "move"):
        print("dùng: qmp-input.py <qmp.sock> click|move <x> <y>", file=sys.stderr)
        return 2
    sock_path, mode, raw_x, raw_y = argv[0], argv[1], argv[2], argv[3]
    try:
        x = max(0, min(WIDTH - 1, int(raw_x)))
        y = max(0, min(HEIGHT - 1, int(raw_y)))
    except ValueError:
        print("toạ độ phải là số nguyên pixel", file=sys.stderr)
        return 2
    events = [
        {"type": "abs", "data": {"axis": "x", "value": raw_for(x, WIDTH)}},
        {"type": "abs", "data": {"axis": "y", "value": raw_for(y, HEIGHT)}},
    ]
    if mode == "click":
        events += [
            {"type": "btn", "data": {"down": True, "button": "left"}},
            {"type": "btn", "data": {"down": False, "button": "left"}},
        ]
    try:
        sock = connect(sock_path)
        buf = [b""]
        greeting = read_message(sock, buf)
        if "QMP" not in greeting:
            print(f"lời chào QMP lạ: {greeting}", file=sys.stderr)
            return 1
        caps = command(sock, buf, "qmp_capabilities")
        if "return" not in caps:
            print(f"qmp_capabilities lỗi: {caps}", file=sys.stderr)
            return 1
        reply = command(sock, buf, "input-send-event", {"events": events})
        sock.close()
    except (OSError, RuntimeError, ValueError) as error:
        print(f"qmp-input: {error}", file=sys.stderr)
        return 1
    print(json.dumps(reply))
    return 0 if "return" in reply else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
