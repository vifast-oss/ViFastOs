#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
"""**`KT-423j-b`** — chụp ảnh màn hình (`screendump`) của GPU qua HMP monitor **có tên lỗi**.

# Vì sao có tệp này

Bằng chứng "GPU đã vẽ" chỉ có thể đo bằng **ảnh chụp** surface mà QEMU đang hiển thị: dòng
`# gpu: … ok=1` do U-mode in chỉ chứng minh lệnh đã gửi/nhận, không chứng minh điểm ảnh đã tới
host. `gpu.sh` vì thế bắt buộc: (1) QEMU có `-device virtio-gpu-pci`, (2) ảnh in `# gpu:`, (3)
HMP `screendump <tệp.ppm>` sinh **P6 640×480** đúng cỡ resource driver tạo, rồi (4)
`gpu_ppm.py` so **toàn bộ** pixel với bốn vùng màu.

Không dùng `sleep` mù để đoán thời điểm: hàm này chỉ **gửi lệnh** và kiểm tệp/header; `gpu.sh`
quyết định thời điểm bằng dòng `# gpu:` của khách. Mọi lỗi **có tên** (`connect-*`,
`banner-*`, `hmp-error`, `no-file`, `bad-header`), không nuốt im lặng.

Hợp đồng:

    screendump.py <sock> <out.ppm> <debug-json>
      → in `screendump ok file=<out> bytes=<n> width=<w> height=<h>` (exit 0)
      → in `screendump fail reason=<slug>` (exit 1)
    <debug-json> nhận `{"ok":true,…}` / `{"ok":false,"reason":…}` để runner giữ làm log.
"""

import json
import os
import re
import socket
import sys
import time


def connect_monitor(path, deadline_s=2.0):
    """Nối monitor socket; trả `(socket, None)` hoặc `(None, lý_do)`."""
    end = time.monotonic() + deadline_s
    last = "unknown"
    while True:
        try:
            sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
            sock.settimeout(5.0)
            sock.connect(path)
            return sock, None
        except OSError as exc:
            last = "connect-%s" % (exc.errno if exc.errno is not None else "?")
        if time.monotonic() >= end:
            return None, last
        time.sleep(0.01)


def read_prompt(sock, timeout_s):
    """Đọc tới `(qemu)`; trả `(buffer, None)` hoặc `(None, 'banner-eof'|'banner-timeout')`."""
    sock.settimeout(timeout_s)
    buf = b""
    try:
        while b"(qemu)" not in buf:
            chunk = sock.recv(4096)
            if not chunk:
                return None, "banner-eof"
            buf += chunk
    except socket.timeout:
        return None, "banner-timeout"
    except OSError:
        return None, "banner-error"
    return buf, None


def parse_ppm_header(data):
    """Trả `(width, height, maxval)` nếu header P6 hợp lệ, ngược lại `None`."""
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
    return values[0], values[1], values[2]


def finish(code, line, debug_path, payload):
    try:
        with open(debug_path, "w", encoding="utf-8") as handle:
            json.dump(payload, handle)
    except OSError:
        pass
    sys.stdout.write(line + "\n")
    sys.stdout.flush()
    return code


def main(argv):
    if len(argv) != 3:
        sys.stderr.write(__doc__)
        return 2
    sock_path, out_path, debug_path = argv
    sock, why = connect_monitor(sock_path)
    if sock is None:
        return finish(1, "screendump fail reason=%s" % why, debug_path, {"ok": False, "reason": why})
    banner, why = read_prompt(sock, 5.0)
    if banner is None:
        return finish(1, "screendump fail reason=%s" % why, debug_path, {"ok": False, "reason": why})
    try:
        os.unlink(out_path)
    except OSError:
        pass
    started = time.monotonic()
    try:
        sock.sendall(("screendump %s\n" % out_path).encode())
        resp, why = read_prompt(sock, 10.0)
    except OSError:
        return finish(1, "screendump fail reason=hmp-write", debug_path, {"ok": False, "reason": "hmp-write"})
    if resp is None:
        return finish(1, "screendump fail reason=%s" % why, debug_path, {"ok": False, "reason": why})
    text = re.sub(rb"\x1b\[[0-9;]*[A-Za-z]", b"", resp).decode("utf-8", "replace")
    if "Error" in text or "error" in text:
        return finish(
            1,
            "screendump fail reason=hmp-error",
            debug_path,
            {"ok": False, "reason": "hmp-error", "response": text[-200:]},
        )
    try:
        sock.close()
    except OSError:
        pass
    # HMP trả prompt **trước** khi tệp ghi xong trên một số bản QEMU ⇒ poll ngắn tới khi tệp có
    # header P6 (không `sleep` dài; trần 5 s).
    deadline = time.monotonic() + 5.0
    header = None
    size = 0
    while time.monotonic() < deadline:
        try:
            with open(out_path, "rb") as handle:
                data = handle.read(64)
                size = os.path.getsize(out_path)
            header = parse_ppm_header(data)
            if header is not None:
                break
        except OSError:
            pass
        time.sleep(0.02)
    if header is None:
        return finish(
            1,
            "screendump fail reason=no-file" if size == 0 else "screendump fail reason=bad-header",
            debug_path,
            {"ok": False, "reason": "no-file" if size == 0 else "bad-header"},
        )
    width, height, maxval = header
    elapsed_ms = int(round((time.monotonic() - started) * 1000))
    payload = {
        "ok": True,
        "file": out_path,
        "bytes": size,
        "width": width,
        "height": height,
        "maxval": maxval,
        "elapsed_ms": elapsed_ms,
    }
    return finish(
        0,
        "screendump ok file=%s bytes=%d width=%d height=%d maxval=%d elapsed_ms=%d"
        % (out_path, size, width, height, maxval, elapsed_ms),
        debug_path,
        payload,
    )


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
