#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
"""**`KT-863`** — driver đo leak-slope + heap headroom của app desktop dài hạn.

Gõ `echo <tag>` vào Terminal qua QMP (một phím/lệnh, có khoảng nghỉ để virtqueue không tràn),
chờ đúng marker `# shell: echo <tag>` rồi lấy dòng `# [UIGW] stats ... heap=<used>/<cap>` **sau**
marker đó. Không sửa guest/ELF; chỉ đọc serial + gửi phím như harness khác.

Dùng:
  kt863_heap_leak.py --serial <serial.log> --qmp <qmp.sock> --cycles N [--warmup W]

In mỗi mẫu một dòng `# sample <tag> heap=<used>/<cap> seq=<s> audit=<n>`, cuối cùng một dòng
`SUMMARY ...` cho harness bash kiểm. Exit 0 nếu đủ mẫu; 2 nếu timeout/lỗi giao thức.
"""

import argparse
import json
import re
import socket
import sys
import time

# QMP qcode cho ký tự ASCII thường gặp (chữ/số giữ nguyên tên qcode).
QCODE = {
    " ": "spc",
    "-": "minus",
    ".": "dot",
    ",": "comma",
    "/": "slash",
    "\n": "ret",
}


def key_events(ch):
    """Một cặp down/up cho `ch`; gửi từng phím để không tràn virtqueue input."""
    q = QCODE.get(ch, ch)
    return [
        {"type": "key", "data": {"down": True, "key": {"type": "qcode", "data": q}}},
        {"type": "key", "data": {"down": False, "key": {"type": "qcode", "data": q}}},
    ]


class Qmp:
    def __init__(self, path, deadline=10.0):
        end = time.monotonic() + deadline
        last = None
        while True:
            try:
                self.sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
                self.sock.settimeout(5.0)
                self.sock.connect(path)
                break
            except OSError as error:
                last = error
                if time.monotonic() > end:
                    raise RuntimeError("không nối được QMP: %s" % last)
                time.sleep(0.05)
        self.buf = b""
        greeting = self._read_line()
        if "QMP" not in greeting:
            raise RuntimeError("greeting QMP lạ")
        reply = self.command("qmp_capabilities")
        if "error" in reply:
            raise RuntimeError("qmp_capabilities lỗi: %r" % reply["error"])

    def _read_line(self):
        while b"\n" not in self.buf:
            chunk = self.sock.recv(4096)
            if not chunk:
                raise RuntimeError("QMP đóng sớm")
            self.buf += chunk
        line, _, rest = self.buf.partition(b"\n")
        self.buf = rest
        return json.loads(line.decode("utf-8", "replace"))

    def command(self, execute, arguments=None):
        msg = {"execute": execute}
        if arguments is not None:
            msg["arguments"] = arguments
        self.sock.sendall(json.dumps(msg).encode() + b"\n")
        while True:
            reply = self._read_line()
            if "return" in reply or "error" in reply:
                return reply

    def send_key(self, ch, gap):
        reply = self.command("input-send-event", {"events": key_events(ch)})
        if "error" in reply:
            raise RuntimeError("input-send-event lỗi: %r" % reply["error"])
        time.sleep(gap)

    def type_line(self, text, gap):
        for ch in text:
            self.send_key(ch, gap)
        self.send_key("\n", gap)


class Serial:
    """Đọc nối tiếp tệp serial (QEMU ghi trong lúc chạy) và tìm marker theo mốc byte."""

    def __init__(self, path):
        self.path = path
        self.pos = 0
        self.text = ""

    def poll(self):
        try:
            with open(self.path, "rb") as handle:
                handle.seek(self.pos)
                data = handle.read()
                self.pos = handle.tell()
        except FileNotFoundError:
            return
        if data:
            self.text += data.decode("latin1")

    def wait(self, pattern, start, timeout):
        """Chờ regex `pattern` xuất hiện trong `self.text[start:]`; trả match."""
        end = time.monotonic() + timeout
        rx = re.compile(pattern, re.M)
        while True:
            self.poll()
            match = rx.search(self.text, start)
            if match:
                return match
            if time.monotonic() > end:
                raise RuntimeError("timeout chờ /%s/ (từ byte %d)" % (pattern, start))
            time.sleep(0.03)


def run_cycle(serial, qmp, tag, gap, timeout):
    start = len(serial.text)
    qmp.type_line("echo " + tag, gap)
    # Marker shell có thể bị khung COBS chen giữa trên UART (`# s&hell: echo h33`); chỉ cần
    # chuỗi lệnh còn nguyên — marker stats sau đó vẫn sạch vì termsrv in sau khi drain khung.
    shell = serial.wait(r"echo %s" % re.escape(tag), start, timeout)
    stats = serial.wait(
        r"# \[UIGW\] stats audit=(\d+) seq=(\d+) heap=(\d+)/(\d+)",
        shell.end(),
        timeout,
    )
    audit, seq, used, cap = (int(stats.group(i)) for i in range(1, 5))
    return {"tag": tag, "used": used, "cap": cap, "seq": seq, "audit": audit}


def main(argv):
    parser = argparse.ArgumentParser(description="KT-863 heap leak-slope driver")
    parser.add_argument("--serial", required=True)
    parser.add_argument("--qmp", required=True)
    parser.add_argument("--cycles", type=int, default=40)
    parser.add_argument("--warmup", type=int, default=3)
    parser.add_argument("--timeout", type=float, default=20.0)
    parser.add_argument("--gap", type=float, default=0.035)
    args = parser.parse_args(argv[1:])
    if args.cycles < 2:
        print("kt863_heap_leak: cycles phải ≥ 2", file=sys.stderr)
        return 2

    serial = Serial(args.serial)
    try:
        qmp = Qmp(args.qmp)
        ready = serial.wait(
            r"^# \[UIGW\] ready heap=(\d+)/(\d+)\r?$", 0, args.timeout * 3
        )
        ready_used, ready_cap = int(ready.group(1)), int(ready.group(2))
        serial.wait(r"^shell>\r?$", 0, args.timeout * 3)
        print("# kt863-driver: ready=%d/%d" % (ready_used, ready_cap), flush=True)

        warm = []
        for i in range(1, args.warmup + 1):
            warm.append(run_cycle(serial, qmp, "w%02d" % i, args.gap, args.timeout))
        samples = []
        last_seq = warm[-1]["seq"] if warm else 0
        for i in range(1, args.cycles + 1):
            rec = run_cycle(serial, qmp, "h%02d" % i, args.gap, args.timeout)
            if rec["cap"] != ready_cap:
                raise RuntimeError("cap đổi: %d → %d" % (ready_cap, rec["cap"]))
            prev_seq = samples[-1]["seq"] if samples else last_seq
            if prev_seq and rec["seq"] <= prev_seq:
                raise RuntimeError(
                    "seq không tăng: %d → %d (tag h%02d)"
                    % (prev_seq, rec["seq"], i)
                )
            samples.append(rec)
            print(
                "# sample %s heap=%d/%d seq=%d audit=%d"
                % (rec["tag"], rec["used"], rec["cap"], rec["seq"], rec["audit"]),
                flush=True,
            )
            last_seq = rec["seq"]
    except (OSError, RuntimeError, ValueError) as error:
        print("kt863_heap_leak: %s" % error, file=sys.stderr)
        return 2

    all_used = [ready_used] + [r["used"] for r in warm] + [r["used"] for r in samples]
    first = samples[0]["used"]
    last = samples[-1]["used"]
    delta = last - first
    slope = delta / float(len(samples) - 1)
    peak = max(all_used)
    cap = samples[0]["cap"]
    headroom = cap - peak
    pct = 100.0 * headroom / cap if cap else 0.0
    print(
        "SUMMARY ready_used=%d cap=%d warmup=%d cycles=%d first=%d last=%d "
        "min=%d max=%d delta=%d slope_b_per_cycle=%.2f peak_all=%d "
        "headroom=%d headroom_pct=%.2f seq_first=%d seq_last=%d audit_first=%d "
        "audit_last=%d"
        % (
            ready_used,
            cap,
            len(warm),
            len(samples),
            first,
            last,
            min(r["used"] for r in samples),
            max(r["used"] for r in samples),
            delta,
            slope,
            peak,
            headroom,
            pct,
            samples[0]["seq"],
            last_seq,
            samples[0]["audit"],
            samples[-1]["audit"],
        ),
        flush=True,
    )
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
