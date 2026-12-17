#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
"""pmemsave_ring.py — chụp kho ring trace `.corespace` **trong lúc QEMU đang chạy** (KT-408b/KT-834).

Vì sao có tệp này
-----------------
`KT-408` đặt ring trace 32 B vào section **NOLOAD `.corespace`** (`D2-09`/`D2-252`) nhưng bằng
chứng "ring có thật trong RAM ảnh" mới chỉ ở **test host**; `KT-408b` phải chứng minh **đầu-cuối**:
QEMU ghi RAM ra tệp (`pmemsave`), rồi kiểm `RING`/`HEADS`/`COUNTS` trong chính tệp đó.

Tệp này **không** tự mở QEMU: runner `pmemsave-ring.sh` mở QEMU qua `qemu_guard.sh` (`D2-116`),
còn tệp này chạy **song song** để:

1. nối **gdbstub** (unix socket) từ sớm ⇒ đặt hai breakpoint tại đúng hai điểm kiểm, rồi mới cho
   khách chạy (`-S`, gdb `c`);
2. mỗi lần chạm breakpoint (VM đã bị gdbstub dừng ⇒ ảnh chụp **nguyên tử**): xác nhận `pc` đúng
   địa chỉ, kiểm **cửa sổ serial** (mốc trước đã có, mốc kế chưa có), gửi **một** `pmemsave <pa>
   <size> <tệp>` cho vùng **liền nhau** `RING|HEADS|COUNTS` (8.320 B) qua monitor HMP;
3. gỡ breakpoint (`z0`), **single-step** qua điểm dừng (`s`), rồi `c` cho khách chạy tiếp;
4. tách blob thành `ring-<tag>.bin`/`heads-<tag>.bin`/`counts-<tag>.bin` và ghi `meta-<tag>.json`.

**KT-834 — vì sao không chờ marker serial rồi mới `stop`**
----------------------------------------------------------
Cách cũ (`KT-408b`, còn retry nối monitor ở `KT-833`) chờ dòng `ok 42`/`ok 59` trong **tệp serial**
rồi mới gửi `stop`. Dưới `-icount shift=6` khách chạy 20 TAP của pha core trong ~80 ms host: lúc
tệp serial có `ok 42`, khách đã ở `ok 45`; lúc có `ok 59`, khách đã sang `ok 60/61`. Host càng
trễ thì ảnh chụp càng trôi:
  * `ok 42` và `ok 59` **cùng xả vào tệp** trước lần chụp đầu ⇒ hai ảnh chụp cùng `HEADS[0]`
    (`HEADS[0] không tăng`);
  * ảnh chụp `b` rơi vào TAP 67 `smp 4 hart preemptive` — bài **test-only** gọi
    `Machine::set_harts(4)` trên máy `-smp 1` rồi `dispatch(0..3)` 8 tick ⇒ `trace_push_on(hart
    1..3)` ghi 8 bản ghi/hart vào ring toàn cục ⇒ `counts[1..] != 0` dù QEMU chỉ có một hart.
Marker serial **không** phải điểm đồng bộ: dừng tại breakpoint gdbstub mới là.

Hai ảnh chụp (`--checkpoint` hai lần) để chứng minh ring **sống**: `head` (tổng số bản ghi đã ghi)
tăng giữa hai điểm, còn `count = min(head, PER_HART)`.

Dùng (chỉ runner gọi):

    python3 test/boot/pmemsave_ring.py --sock S --gdb G --serial F --out DIR \
        --blob PA:SIZE --ring-size 8192 --heads-size 64 --counts-size 64 \
        --checkpoint a:0x... --checkpoint b:0x... \
        --expect-present 'a=^ok 42 ' --expect-absent 'a=^ok 43 ' \
        --expect-present 'b=^ok 59 ' --expect-absent 'b=^ok 60 ' --timeout 20
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import socket
import struct
import sys
import time

PROMPT = b"(qemu)"


def die(msg: str) -> None:
    print("# pmemsave_ring.py: %s" % msg, file=sys.stderr, flush=True)
    sys.exit(1)


def connect_unix(path: str, connect_timeout: float) -> socket.socket:
    """Nối unix socket, retry tới `connect_timeout` (runner mở tệp này trước QEMU)."""
    t0 = time.time()
    last: OSError | None = None
    while time.time() - t0 < connect_timeout:
        s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        try:
            s.connect(path)
        except OSError as exc:
            last = exc
            s.close()
            time.sleep(0.002)
            continue
        return s
    die("không nối được %s trong %.1f s: %s" % (path, connect_timeout, last))
    raise AssertionError("unreachable")


class GdbStub:
    """Kết nối gdb remote serial protocol tối giản: breakpoint + dừng/chạy/single-step."""

    def __init__(self, path: str, timeout: float = 5.0, connect_timeout: float = 20.0):
        self.path = path
        self.timeout = timeout
        self.connect_timeout = connect_timeout
        self.sock: socket.socket | None = None
        self.buf = b""

    def __enter__(self) -> "GdbStub":
        self.sock = connect_unix(self.path, self.connect_timeout)
        self.sock.settimeout(self.timeout)
        # Bắt tay tối thiểu. Runner mở QEMU với `-S` ⇒ khách **đang dừng**, `?` trả lý do dừng.
        self.cmd("qSupported:multiprocess+;swbreak+;hwbreak+")
        self.cmd("?")
        return self

    def __exit__(self, *_exc) -> None:
        if self.sock is not None:
            try:
                self.sock.close()
            except OSError:
                pass

    def _read_byte(self) -> bytes:
        assert self.sock is not None
        while not self.buf:
            chunk = self.sock.recv(4096)
            if not chunk:
                raise EOFError("gdbstub đóng kết nối")
            self.buf += chunk
        b, self.buf = self.buf[:1], self.buf[1:]
        return b

    def _read_pkt(self, timeout: float) -> bytes:
        assert self.sock is not None
        self.sock.settimeout(timeout)
        # Bỏ ack `+`/nack `-` (và byte rác) tới `$`.
        while self._read_byte() != b"$":
            pass
        payload = b""
        while True:
            b = self._read_byte()
            if b == b"#":
                break
            payload += b
        cksum = self._read_byte() + self._read_byte()
        want = "%02x" % (sum(payload) & 0xFF)
        if cksum.decode("ascii", "replace").lower() != want:
            die("gdbstub checksum sai: %r != %s (payload=%r)" % (cksum, want, payload))
        try:
            self.sock.sendall(b"+")
        except OSError:
            pass
        return payload

    def _send_pkt(self, payload: str) -> None:
        assert self.sock is not None
        b = payload.encode()
        try:
            self.sock.sendall(b"$" + b + b"#" + ("%02x" % (sum(b) & 0xFF)).encode())
        except OSError as exc:
            die("gdbstub mất kết nối khi gửi %r: %s" % (payload, exc))

    def cmd(self, payload: str, timeout: float | None = None) -> bytes:
        self._send_pkt(payload)
        try:
            return self._read_pkt(self.timeout if timeout is None else timeout)
        except (socket.timeout, EOFError, OSError) as exc:
            die("gdbstub không trả lời %r: %s" % (payload, exc))
            raise AssertionError("unreachable")

    def expect_ok(self, payload: str) -> None:
        got = self.cmd(payload)
        if got != b"OK":
            die("gdbstub từ chối %r: %r" % (payload, got))

    def resume(self) -> None:
        self._send_pkt("c")

    def wait_stop(self, timeout: float) -> bytes:
        t0 = time.time()
        while True:
            left = timeout - (time.time() - t0)
            if left <= 0:
                die("gdbstub không dừng ở breakpoint trong %.1f s" % timeout)
            try:
                p = self._read_pkt(left)
            except (socket.timeout, EOFError, OSError) as exc:
                die("gdbstub mất tín hiệu dừng (QEMU thoát trước breakpoint?): %s" % exc)
                raise AssertionError("unreachable")
            if p[:1] in (b"T", b"S", b"W", b"X"):
                return p
            if p[:1] == b"O":  # console output của gdbstub — bỏ qua
                continue
            die("gói gdbstub không mong đợi khi chờ dừng: %r" % p)

    def pc(self) -> int:
        raw = self.cmd("p20")  # RISC-V: reg 32 = pc (little-endian hex)
        try:
            text = raw.decode("ascii")
            if len(text) != 16 or any(c not in "0123456789abcdefABCDEF" for c in text):
                raise ValueError("không phải 16 chữ số hex")
            return int.from_bytes(bytes.fromhex(text), "little")
        except (UnicodeDecodeError, ValueError) as exc:
            die("gdbstub trả pc lạ: %r (%s)" % (raw, exc))
            raise AssertionError("unreachable")

    def step(self, timeout: float) -> None:
        self._send_pkt("s")
        self.wait_stop(timeout)


class Monitor:
    """Một kết nối HMP: gửi lệnh, đọc tới prompt."""

    def __init__(self, path: str, timeout: float = 5.0, connect_timeout: float = 20.0):
        self.path = path
        self.timeout = timeout
        self.connect_timeout = connect_timeout
        self.sock: socket.socket | None = None

    def __enter__(self) -> "Monitor":
        self.sock = connect_unix(self.path, self.connect_timeout)
        self.sock.settimeout(self.timeout)
        self._read_prompt()
        return self

    def __exit__(self, *_exc) -> None:
        if self.sock is not None:
            try:
                self.sock.close()
            except OSError:
                pass

    def _read_prompt(self) -> bytes:
        assert self.sock is not None
        buf = b""
        try:
            while PROMPT not in buf:
                chunk = self.sock.recv(4096)
                if not chunk:
                    break
                buf += chunk
        except OSError:  # gồm timeout + kết nối bị đóng (QEMU thoát giữa chừng)
            pass
        return buf

    def cmd(self, line: str) -> bytes:
        assert self.sock is not None
        try:
            self.sock.sendall((line + "\n").encode())
        except OSError as exc:
            die("monitor mất kết nối khi gửi %r (QEMU đã thoát trước điểm dừng?): %s" % (line, exc))
        return self._read_prompt()


def dump(m: Monitor, pa: int, size: int, path: str) -> None:
    """Một `pmemsave` **nguyên tử** — VM đang bị gdbstub dừng tại breakpoint."""
    out = m.cmd('pmemsave 0x%x %d "%s"' % (pa, size, path))
    if b"Error" in out or b"error" in out or b"Could not" in out:
        die("monitor báo lỗi khi pmemsave 0x%x: %r" % (pa, out))
    if not os.path.isfile(path):
        die("pmemsave không tạo tệp %s" % path)
    got = os.path.getsize(path)
    if got != size:
        die("pmemsave ghi %d B, cần %d B (%s)" % (got, size, path))


def read_u64s(path: str) -> list[int]:
    with open(path, "rb") as fh:
        raw = fh.read()
    if len(raw) % 8:
        die("%s: %d B không chia hết 8" % (path, len(raw)))
    return list(struct.unpack("<%dQ" % (len(raw) // 8), raw))


def sha256(path: str) -> str:
    h = hashlib.sha256()
    with open(path, "rb") as fh:
        for chunk in iter(lambda: fh.read(1 << 16), b""):
            h.update(chunk)
    return h.hexdigest()


def parse_checkpoints(items: list[str]) -> list[tuple[str, int]]:
    cps: list[tuple[str, int]] = []
    for it in items:
        tag, sep, addr = it.partition(":")
        if not sep or not tag:
            die("--checkpoint phải dạng TAG:ADDR, nhận %r" % it)
        try:
            cps.append((tag, int(addr, 0)))
        except ValueError:
            die("--checkpoint %r: địa chỉ không phải số" % it)
    if [t for t, _ in cps] != ["a", "b"]:
        die("cần đúng hai checkpoint theo thứ tự tag a rồi b, nhận %r" % [t for t, _ in cps])
    return cps


def parse_expects(items: list[str]) -> dict[str, list[str]]:
    out: dict[str, list[str]] = {}
    for it in items:
        tag, sep, rx = it.partition("=")
        if not sep or not tag:
            die("--expect-* phải dạng TAG=REGEX, nhận %r" % it)
        out.setdefault(tag, []).append(rx)
    return out


def check_window(
    serial: str, present: list[str], absent: list[str], timeout: float
) -> str:
    """Kiểm cửa sổ serial tại điểm dừng: mốc `present` đã có, mốc `absent` **chưa** có.

    Khách đã bị gdbstub dừng nên tệp serial đã nhận hết byte trước `pc`; nếu `absent` khớp thì
    ảnh chụp rơi ra ngoài cửa sổ (sai điểm dừng) — fail-closed, không đoán.
    """
    rx_p = [re.compile(p, re.MULTILINE) for p in present]
    rx_a = [re.compile(a, re.MULTILINE) for a in absent]
    t0 = time.time()
    while True:
        try:
            with open(serial, "r", encoding="utf-8", errors="replace") as fh:
                text = fh.read()
        except FileNotFoundError:
            text = ""
        for a in rx_a:
            if a.search(text):
                die(
                    "ảnh chụp rơi RA NGOÀI cửa sổ: serial đã khớp %r (phải chưa có) — "
                    "breakpoint không nằm đúng chỗ" % a.pattern
                )
        if all(p.search(text) for p in rx_p):
            return text
        if time.time() - t0 > timeout:
            die("serial chưa khớp %r trong %.1f s (cửa sổ ảnh chụp sai?)"
                % ([p.pattern for p in rx_p], timeout))
        time.sleep(0.001)


def _fake_selftest_run(mode: str) -> bool:
    """Một lượt `--selftest` với gdbstub + monitor giả lập trong thread.

    `mode == "good"`: cửa sổ serial đúng ⇒ con phải PASS. `mode == "window-ngoai"`: serial đã có
    `ok 43` ngay tại điểm dừng thứ nhất ⇒ con phải ĐỎ đúng lý do "NGOÀI cửa sổ".
    """
    import shutil
    import subprocess
    import tempfile
    import threading

    d = tempfile.mkdtemp(prefix="pmemsave-ring-selftest-")
    gdb_path = os.path.join(d, "gdb.sock")
    sock_path = os.path.join(d, "mon.sock")
    serial = os.path.join(d, "serial.log")
    out = os.path.join(d, "out")
    bp_a, bp_b = 0x8023C2BC, 0x80221620
    with open(serial, "w", encoding="utf-8") as fh:
        fh.write("TAP version 13\nok 42 - device exec\n")
        if mode == "window-ngoai":
            fh.write("ok 43 - core link\n")
    cmds: list[str] = []
    gdb_accepts: list[int] = []
    mon_accepts: list[int] = []
    errors: list[str] = []
    stop_pcs = [bp_a, bp_b]
    state = {"stop": 0, "phase": 0}

    def append_serial(line: str) -> None:
        with open(serial, "a", encoding="utf-8") as fh:
            fh.write(line + "\n")

    def recv_pkt(conn: socket.socket) -> bytes | None:
        buf = b""
        while b"$" not in buf:
            c = conn.recv(1)
            if not c:
                return None
            if c == b"$":
                break
        buf = b""
        while b"#" not in buf:
            c = conn.recv(1)
            if not c:
                return None
            buf += c
        payload = buf[:-1]
        ck = conn.recv(2)
        try:
            conn.sendall(b"+")
        except OSError:
            pass
        if ck.decode("ascii", "replace") != "%02x" % (sum(payload) & 0xFF):
            errors.append("checksum con gửi sai")
        return payload

    def send_pkt(conn: socket.socket, payload: bytes) -> None:
        conn.sendall(b"$" + payload + b"#" + ("%02x" % (sum(payload) & 0xFF)).encode())

    def gdb_server() -> None:
        try:
            time.sleep(0.6)  # socket xuất hiện muộn — bắt connect retry (KT-833)
            srv = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
            srv.bind(gdb_path)
            srv.listen(1)
            srv.settimeout(15)
            conn, _ = srv.accept()
            gdb_accepts.append(1)
            conn.settimeout(15)
            while True:
                payload = recv_pkt(conn)
                if payload is None:
                    break
                text = payload.decode("ascii", "replace")
                cmds.append(text)
                if text.startswith("qSupported"):
                    send_pkt(conn, b"PacketSize=20020;qXfer:features:read+;vContSupported+;multiprocess+")
                elif text == "?":
                    send_pkt(conn, b"T05core:01;")
                elif text.startswith("Z0,") or text.startswith("z0,"):
                    send_pkt(conn, b"OK")
                elif text == "p20":
                    pc = stop_pcs[min(state["stop"], len(stop_pcs) - 1)]
                    send_pkt(conn, pc.to_bytes(8, "little").hex().encode())
                elif text == "c":
                    state["phase"] += 1
                    if state["phase"] == 1:
                        state["stop"] = 0
                        send_pkt(conn, b"T05thread:p01.01;")
                    elif state["phase"] == 2:
                        append_serial("ok 59 - core tlb flush")
                        state["stop"] = 1
                        send_pkt(conn, b"T05thread:p01.01;")
                    elif state["phase"] == 3:
                        break  # lượt chạy cuối: khách chạy tới hết, không có stop nữa
                    else:
                        errors.append("con gửi 'c' ở phase lạ %d" % state["phase"])
                elif text == "s":
                    send_pkt(conn, b"T05thread:p01.01;")
                else:
                    errors.append("lệnh gdb lạ: %r" % text)
                    send_pkt(conn, b"")
            conn.close()
            srv.close()
        except OSError as exc:
            errors.append("gdb server: %s" % exc)

    def mon_server() -> None:
        try:
            time.sleep(0.4)
            srv = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
            srv.bind(sock_path)
            srv.listen(1)
            srv.settimeout(15)
            conn, _ = srv.accept()
            mon_accepts.append(1)
            conn.settimeout(15)
            conn.sendall(b"QEMU 11.1.3 monitor - type 'help' for more information\r\n(qemu) ")
            buf = b""
            while True:
                chunk = conn.recv(4096)
                if not chunk:
                    break
                buf += chunk
                while b"\n" in buf:
                    raw, buf = buf.split(b"\n", 1)
                    line = raw.decode("utf-8", "replace").strip()
                    if not line:
                        continue
                    cmds.append("HMP:" + line)
                    if line.startswith("pmemsave"):
                        parts = line.split()
                        path = line.split('"')[1]
                        with open(path, "wb") as fh:
                            fh.write(b"\x00" * int(parts[2]))
                        conn.sendall(b"\r\n(qemu) ")
                    else:
                        errors.append("lệnh HMP lạ: %r" % line)
                        conn.sendall(b"\r\n(qemu) ")
            conn.close()
            srv.close()
        except OSError as exc:
            errors.append("mon server: %s" % exc)

    t1 = threading.Thread(target=gdb_server, daemon=True)
    t2 = threading.Thread(target=mon_server, daemon=True)
    t1.start()
    t2.start()
    try:
        r = subprocess.run(
            [sys.executable, os.path.abspath(__file__),
             "--sock", sock_path, "--gdb", gdb_path, "--serial", serial, "--out", out,
             "--blob", "0x802844b0:8320",
             "--checkpoint", "a:0x%x" % bp_a, "--checkpoint", "b:0x%x" % bp_b,
             "--expect-present", "a=^ok 42 ", "--expect-absent", "a=^ok 43 ",
             "--expect-present", "b=^ok 59 ", "--expect-absent", "b=^ok 60 ",
             "--timeout", "20"],
            capture_output=True, text=True, timeout=30,
        )
        t1.join(timeout=5)
        t2.join(timeout=5)
        if mode == "good":
            blobs = [os.path.join(out, "blob-%s.bin" % t) for t in ("a", "b")]
            ok = (
                r.returncode == 0
                and len(gdb_accepts) == 1 and len(mon_accepts) == 1
                and all(os.path.isfile(p) and os.path.getsize(p) == 8320 for p in blobs)
                and cmds.count("Z0,%x,4" % bp_a) == 1
                and cmds.count("Z0,%x,4" % bp_b) == 1
                and cmds.count("z0,%x,4" % bp_a) == 1
                and cmds.count("z0,%x,4" % bp_b) == 1
                and cmds.count("c") == 3 and cmds.count("s") == 2
                and cmds.count("p20") == 2
                and sum(1 for c in cmds if c.startswith("HMP:pmemsave")) == 2
                and not errors
            )
            if not ok:
                print("# pmemsave_ring.py --selftest FAIL(good) rc=%s gdb=%d mon=%d cmds=%r errors=%r stderr=%s"
                      % (r.returncode, len(gdb_accepts), len(mon_accepts), cmds, errors,
                         r.stderr.strip()), file=sys.stderr)
            return ok
        # mode == "window-ngoai": con phải ĐỎ đúng lý do, không tạo blob.
        ok = (
            r.returncode != 0
            and "NGOÀI cửa sổ" in r.stderr
            and not os.path.exists(os.path.join(out, "blob-a.bin"))
            and len(gdb_accepts) == 1 and len(mon_accepts) == 1
        )
        if not ok:
            print("# pmemsave_ring.py --selftest FAIL(window-ngoai) rc=%s stderr=%r"
                  % (r.returncode, r.stderr.strip()), file=sys.stderr)
        return ok
    finally:
        shutil.rmtree(d, ignore_errors=True)


def selftest() -> int:
    """0 QEMU/0 build: gdbstub + monitor giả lập (socket xuất hiện muộn), kiểm cả cửa sổ serial.

    Bắt các lỗi KT-833/KT-834: nối sớm + retry cả hai socket; đặt breakpoint trước khi chạy;
    dừng đúng hai điểm; `pmemsave` qua HMP khi VM đang bị gdbstub dừng; gỡ breakpoint +
    single-step + chạy tiếp; cửa sổ serial ra ngoài ⇒ ĐỎ (ca âm).
    """
    good = _fake_selftest_run("good")
    neg = _fake_selftest_run("window-ngoai")
    if good and neg:
        print("# pmemsave_ring.py --selftest: PASS (socket muộn 0,6 s ⇒ nối-sớm+retry; 1 gdb + 1 monitor;"
              " 2 breakpoint, 2 pmemsave khi VM dừng, gỡ+step+chạy; ca âm cửa sổ serial ĐỎ đúng lý do)")
        return 0
    print("# pmemsave_ring.py --selftest: FAIL (good=%s window-ngoai=%s)" % (good, neg), file=sys.stderr)
    return 1


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--sock", required=True, help="unix socket monitor HMP")
    ap.add_argument("--gdb", required=True, help="unix socket gdbstub của QEMU (-gdb ...)")
    ap.add_argument("--serial", required=True)
    ap.add_argument("--out", required=True)
    ap.add_argument("--blob", required=True, help="PA:SIZE của RING|HEADS|COUNTS liền nhau")
    ap.add_argument("--ring-size", type=int, default=8192)
    ap.add_argument("--heads-size", type=int, default=64)
    ap.add_argument("--counts-size", type=int, default=64)
    ap.add_argument("--checkpoint", action="append", required=True, help="TAG:ADDR (đúng a rồi b)")
    ap.add_argument("--expect-present", action="append", default=[], help="TAG=REGEX (phải có)")
    ap.add_argument("--expect-absent", action="append", default=[], help="TAG=REGEX (phải chưa có)")
    ap.add_argument("--timeout", type=float, default=20.0)
    args = ap.parse_args()

    blob_pa, _, blob_size_s = args.blob.partition(":")
    blob_pa = int(blob_pa, 0)
    blob_size = int(blob_size_s, 0)
    ring_pa = blob_pa
    ring_size = args.ring_size
    heads_pa = blob_pa + args.ring_size
    counts_pa = heads_pa + args.heads_size
    if args.ring_size + args.heads_size + args.counts_size != blob_size:
        die("blob %d B != ring %d + heads %d + counts %d"
            % (blob_size, args.ring_size, args.heads_size, args.counts_size))
    checkpoints = parse_checkpoints(args.checkpoint)
    present = parse_expects(args.expect_present)
    absent = parse_expects(args.expect_absent)
    os.makedirs(args.out, exist_ok=True)

    # **KT-834** — QEMU mở với `-S`: guest chưa chạy; nối gdbstub, đặt **hai** breakpoint tại
    # đúng hai điểm kiểm, nối monitor, rồi mới `c`. Không còn đua với marker serial.
    with GdbStub(args.gdb, timeout=args.timeout, connect_timeout=args.timeout) as gdb:
        for tag, addr in checkpoints:
            gdb.expect_ok("Z0,%x,4" % addr)
        with Monitor(args.sock, timeout=args.timeout, connect_timeout=args.timeout) as m:
            gdb.resume()
            for tag, addr in checkpoints:
                stop = gdb.wait_stop(args.timeout)
                pc = gdb.pc()
                if pc != addr:
                    die("dừng ở pc=0x%x, không phải checkpoint %s=0x%x (stop=%r)"
                        % (pc, tag, addr, stop))
                serial_text = check_window(
                    args.serial, present.get(tag, []), absent.get(tag, []), min(2.0, args.timeout)
                )
                lines = serial_text.splitlines()
                last_ok = next((l for l in reversed(lines) if l.startswith("ok ")), "")
                t0 = time.time()
                blob_bin = os.path.join(args.out, "blob-%s.bin" % tag)
                ring_bin = os.path.join(args.out, "ring-%s.bin" % tag)
                heads_bin = os.path.join(args.out, "heads-%s.bin" % tag)
                counts_bin = os.path.join(args.out, "counts-%s.bin" % tag)
                dump(m, blob_pa, blob_size, blob_bin)
                dt_ms = (time.time() - t0) * 1000.0
                with open(blob_bin, "rb") as fh:
                    blob = fh.read()
                ring_raw = blob[: args.ring_size]
                heads_raw = blob[args.ring_size : args.ring_size + args.heads_size]
                counts_raw = blob[args.ring_size + args.heads_size :]
                for path, raw in ((ring_bin, ring_raw), (heads_bin, heads_raw), (counts_bin, counts_raw)):
                    with open(path, "wb") as fh:
                        fh.write(raw)
                heads = read_u64s(heads_bin)
                counts = read_u64s(counts_bin)
                per_hart = ring_size // 32 // max(1, len(heads))
                meta = {
                    "tag": tag,
                    "checkpoint": {"addr": "0x%x" % addr, "pc": "0x%x" % pc},
                    "dump_ms": round(dt_ms, 1),
                    "serial": {"lines": len(lines), "last_ok": last_ok},
                    "blob": {"pa": "0x%x" % blob_pa, "size": blob_size, "sha256": sha256(blob_bin)},
                    "ring": {"pa": "0x%x" % ring_pa, "size": ring_size, "sha256": sha256(ring_bin)},
                    "heads": {"pa": "0x%x" % heads_pa, "size": args.heads_size, "values": heads},
                    "counts": {"pa": "0x%x" % counts_pa, "size": args.counts_size, "values": counts},
                    "per_hart": per_hart,
                }
                meta_path = os.path.join(args.out, "meta-%s.json" % tag)
                with open(meta_path, "w", encoding="utf-8") as fh:
                    json.dump(meta, fh, indent=2, sort_keys=True)
                    fh.write("\n")
                # flush=True: stdout qua pipe (`tee` của runner) bị đệm khối nên log phải đúng
                # thứ tự thời gian để phân loại race/sản phẩm.
                print(
                    "# pmemsave: tag=%s checkpoint=0x%x pc=0x%x dump_ms=%.1f blob_pa=0x%x blob_bytes=%d sha256=%s"
                    % (tag, addr, pc, dt_ms, blob_pa, blob_size, meta["blob"]["sha256"]),
                    flush=True,
                )
                print(
                    "# pmemsave: tag=%s serial_lines=%d last_ok=%r (VM dừng tại breakpoint gdbstub)"
                    % (tag, len(lines), last_ok),
                    flush=True,
                )
                print(
                    "# pmemsave: tag=%s vùng liền nhau RING[0x%x+%d] HEADS[0x%x+%d] COUNTS[0x%x+%d]"
                    " · VM dừng bởi gdbstub ⇒ nguyên tử"
                    % (tag, ring_pa, ring_size, heads_pa, args.heads_size, counts_pa, args.counts_size),
                    flush=True,
                )
                print(
                    "# pmemsave: tag=%s heads=[%s] counts=[%s]"
                    % (tag, " ".join(str(v) for v in heads), " ".join(str(v) for v in counts)),
                    flush=True,
                )
                # Gỡ breakpoint rồi single-step qua đúng điểm dừng (nếu không, `c` sẽ dính lại
                # cùng breakpoint ngay tại pc này — đo được ở thí nghiệm gdbstub).
                gdb.expect_ok("z0,%x,4" % addr)
                gdb.step(args.timeout)
                gdb.resume()
    return 0


if __name__ == "__main__":
    if len(sys.argv) == 2 and sys.argv[1] == "--selftest":
        sys.exit(selftest())
    sys.exit(main())
