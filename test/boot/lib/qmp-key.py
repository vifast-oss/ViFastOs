#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
"""**`KT-842`** — gõ phím qua QMP `input-send-event` (nhấn/nhả tường minh, không hold timer).

Vì sao: HMP `sendkey` giữ phím ~100 ms rồi mới nhả; gửi phím kế tiếp sớm (nhất là sau `alt-e`)
thì `alt` còn down ⇒ guest nhận `alt+ctrl+s` (TermIn sinh `ESC+0x13`) và lệnh lưu bị nuốt. Đã
gặp thật khi `test/boot/editor.sh` chạy 10 chu kỳ mở/sửa/lưu (log `/tmp/kt842-lead2..7`).
Bộ gõ chuột của `qmp-input.py` (KT-840) vẫn dùng HMP cho phím; tệp này chỉ thêm đường phím.

Dùng: `qmp-key.py <qmp.sock> <combo|text:…>…`
  combo: `alt-e`, `ctrl-s`, `esc`, `ret`, `tab`, `up`, `down`, `spc`, `<chữ|số>`
  text:  `text:S1` — gõ từng ký tự ASCII thường
Thứ tự sự kiện: mods down → key down → key up → mods up (đảo ngược).

Exit: 0 = QMP trả `return`; 1 = QMP trả `error`/đóng sớm; 2 = dùng sai.
"""

import json
import socket
import sys
import time

QCODE = {
    " ": "spc",
    "-": "minus",
    ".": "dot",
    ",": "comma",
    "/": "slash",
    "alt": "alt",
    "ctrl": "ctrl",
    "shift": "shift",
}


def qcode(tok):
    return QCODE.get(tok, tok)


def combo_events(combo):
    parts = combo.split("-")
    key = qcode(parts[-1])
    mods = [qcode(p) for p in parts[:-1]]
    out = []
    for m in mods:
        out.append({"type": "key", "data": {"down": True, "key": {"type": "qcode", "data": m}}})
    out.append({"type": "key", "data": {"down": True, "key": {"type": "qcode", "data": key}}})
    out.append({"type": "key", "data": {"down": False, "key": {"type": "qcode", "data": key}}})
    for m in reversed(mods):
        out.append({"type": "key", "data": {"down": False, "key": {"type": "qcode", "data": m}}})
    return out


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


def read_line(sock, buf):
    while b"\n" not in buf[0]:
        chunk = sock.recv(4096)
        if not chunk:
            raise RuntimeError("QMP đóng sớm")
        buf[0] += chunk
    line, _, rest = buf[0].partition(b"\n")
    buf[0] = rest
    return json.loads(line)


def command(sock, buf, execute, arguments=None):
    msg = {"execute": execute}
    if arguments is not None:
        msg["arguments"] = arguments
    sock.sendall(json.dumps(msg).encode() + b"\n")
    while True:
        reply = read_line(sock, buf)
        if "return" in reply or "error" in reply:
            return reply


def main(argv):
    if len(argv) < 3:
        print("dùng: qmp-key.py <qmp.sock> <combo|text:…>…", file=sys.stderr)
        return 2
    sock_path, cmds = argv[1], argv[2:]
    try:
        sock = connect(sock_path)
    except OSError as e:
        print("qmp-key: không nối được QMP: %s" % e, file=sys.stderr)
        return 1
    buf = [b""]
    try:
        greeting = read_line(sock, buf)
        if "QMP" not in greeting:
            print("qmp-key: greeting lạ", file=sys.stderr)
            return 1
        r = command(sock, buf, "qmp_capabilities")
        if "error" in r:
            print("qmp-key: qmp_capabilities lỗi", file=sys.stderr)
            return 1
        evs = []
        for c in cmds:
            if c.startswith("text:"):
                for ch in c[5:]:
                    evs += combo_events(ch)
            else:
                evs += combo_events(c)
        r = command(sock, buf, "input-send-event", {"events": evs})
        if "error" in r:
            print("qmp-key: input-send-event lỗi: %s" % r["error"], file=sys.stderr)
            return 1
    except (OSError, RuntimeError, ValueError) as e:
        print("qmp-key: %s" % e, file=sys.stderr)
        return 1
    finally:
        sock.close()
    return 0


sys.exit(main(sys.argv))
