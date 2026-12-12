#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
"""**Q-11** — gửi **một** lệnh HMP tới monitor QEMU (`-monitor unix:…`), in phản hồi.

Dùng cho runner `test/boot/hotplug.sh`: sau khi khách in mốc `# hotplug: wait` (khách đã sẵn
sàng poll PDS), runner gọi

    python3 test/boot/lib/hmp-send.py <sock> 'device_add virtio-blk-pci,drive=hd0,bus=rp1'

rồi đọc log QEMU để lấy dòng evidence của khách. Không sleep mù: helper chỉ chờ **socket** và
**dấu nhắc `(qemu)`**; mọi hạn chờ do runner quyết.

Exit: 0 = lệnh đã gửi và QEMU trả dấu nhắc; 1 = không nối được socket / QEMU đóng; 2 = sai tham số.
"""

import socket
import sys
import time


def main(argv):
    if len(argv) != 3:
        sys.stderr.write("dùng: hmp-send.py <sock> '<lệnh HMP>'\n")
        return 2
    sock_path, command = argv[1], argv[2]

    s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    s.settimeout(0.2)
    deadline = time.time() + 10.0
    while True:
        try:
            s.connect(sock_path)
            break
        except OSError:
            if time.time() > deadline:
                sys.stderr.write("hmp-send: không nối được %s\n" % sock_path)
                return 1
            time.sleep(0.02)

    # Bỏ qua banner + dấu nhắc đầu tiên (QEMU in chúng khi client nối vào).
    buf = b""
    s.settimeout(0.5)
    try:
        while not buf.endswith(b"(qemu) "):
            chunk = s.recv(65536)
            if not chunk:
                sys.stderr.write("hmp-send: QEMU đóng monitor trước dấu nhắc\n")
                return 1
            buf += chunk
    except socket.timeout:
        sys.stderr.write("hmp-send: hết hạn chờ dấu nhắc\n")
        return 1

    s.sendall(command.encode() + b"\n")
    out = b""
    deadline = time.time() + 5.0
    while not out.endswith(b"(qemu) "):
        if time.time() > deadline:
            sys.stderr.write("hmp-send: hết hạn chờ phản hồi\n")
            return 1
        try:
            chunk = s.recv(65536)
        except socket.timeout:
            continue
        if not chunk:
            sys.stderr.write("hmp-send: QEMU đóng monitor khi đang chạy lệnh\n")
            return 1
        out += chunk
    s.close()

    text = out.decode("utf-8", "replace").replace("\r", "")
    # Bỏ phần dấu nhắc cuối; in phần thân để runner grep được lỗi của QEMU.
    body = text.rsplit("(qemu) ", 1)[0].strip()
    if body:
        print(body)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
