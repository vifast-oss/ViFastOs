#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
"""KT-867 — host test cho TLS edge dev preview `tools/uigw-edge.py` (0 QEMU, 0 guest).

Kiểm (TAP):
  1. edge tool tồn tại + `--gen-cert` tạo self-signed cert/key trong thư mục tạm (openssl).
  2. edge từ chối bind non-loopback khi KHÔNG bật TLS (`--no-tls`) — trước khi bind.
  3. edge chấp nhận bind non-loopback khi CÓ TLS (`--cert/--key`), phục vụ HTTPS tới static
     upstream loopback: `/` `/app.js` `/proto.js` `/config.js` 200; request được chuyển nguyên
     văn (không chèn header, giữ `Host`/header lạ); đường khác 404 từ upstream.
  4. edge loopback không TLS (dev) phục vụ HTTP thường.
  5. WSS `/ws` với `Sec-WebSocket-Protocol: vifast-ui, vifast-token.<token>`: 101 + echo
     `vifast-ui` + Accept đúng; header tới upstream nguyên văn (không thêm Authorization/header);
     frame WS qua edge echo nguyên vẹn (masked client → upstream → client).
  6. WSS `/ws` với `Authorization: Bearer <token>` đi nguyên văn tới upstream.
  7. WSS `/ws` không token: 403 từ upstream qua edge (không 101/Accept) — edge không cấp quyền.
  8. Query `/ws?role=agent&id=7` (token hợp lệ) và `/ws?token=...`: query đi nguyên văn tới
     upstream; upstream từ chối 403 — edge không strip/thêm role/token.
  9. Trần: header > `--max-header` không tới upstream; body > `--max-body` ⇒ 413; frame WS >
     `--max-frame` ⇒ đóng, không forward frame quá trần.
 10. Log edge không chứa token/`vf1_`/`Authorization`/`vifast-token`/`Bearer`; edge không tạo
     audit/anchor store trong cwd/thư mục chạy.
"""
from __future__ import annotations

import base64
import hashlib
import os
import shutil
import socket
import ssl
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
TOOL = HERE / "uigw-edge.py"
PY = sys.executable
WS_GUID = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11"
TOKEN = "vf1_" + "0123456789abcdef" * 4  # 68 ký tự, không phải token thật (chỉ test)

CHECKS = 0
FAILS = 0


def tap(ok: bool, name: str, detail: str = "") -> None:
    global CHECKS, FAILS
    CHECKS += 1
    if ok:
        print("ok %d - %s%s" % (CHECKS, name, (" # " + detail) if detail else ""))
    else:
        FAILS += 1
        print("not ok %d - %s%s" % (CHECKS, name, (" # " + detail) if detail else ""))


def free_port(host: str = "127.0.0.1") -> int:
    fam = socket.AF_INET6 if ":" in host else socket.AF_INET
    s = socket.socket(fam, socket.SOCK_STREAM)
    s.bind((host, 0))
    p = s.getsockname()[1]
    s.close()
    return p


def wait_log(path: Path, needle: str, timeout: float = 6.0) -> bool:
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        try:
            if needle in path.read_text(errors="replace"):
                return True
        except OSError:
            pass
        time.sleep(0.03)
    return False


def tls_connect(port: int, host: str = "127.0.0.1", timeout: float = 5.0) -> ssl.SSLSocket:
    ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
    ctx.check_hostname = False
    ctx.verify_mode = ssl.CERT_NONE
    raw = socket.create_connection((host, port), timeout=timeout)
    raw.settimeout(timeout)
    return ctx.wrap_socket(raw, server_hostname="localhost")


def tls_send_request(port: int, request: bytes, timeout: float = 5.0) -> bytes:
    s = tls_connect(port, timeout=timeout)
    try:
        s.sendall(request)
        chunks = []
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            try:
                data = s.recv(4096)
            except (socket.timeout, ssl.SSLError, OSError):
                break
            if not data:
                break
            chunks.append(data)
        return b"".join(chunks)
    finally:
        try:
            s.close()
        except OSError:
            pass


def plain_send_request(port: int, request: bytes, timeout: float = 5.0) -> bytes:
    s = socket.create_connection(("127.0.0.1", port), timeout=timeout)
    s.settimeout(timeout)
    try:
        s.sendall(request)
        chunks = []
        while True:
            try:
                data = s.recv(4096)
            except socket.timeout:
                break
            if not data:
                break
            chunks.append(data)
        return b"".join(chunks)
    finally:
        s.close()


def ws_accept(key: str) -> str:
    return base64.b64encode(hashlib.sha1((key + WS_GUID).encode()).digest()).decode()


# ------------------------------------------------------------------ fake upstreams
class FakeStatic:
    def __init__(self) -> None:
        self.sock = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        self.sock.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        self.sock.bind(("127.0.0.1", 0))
        self.sock.listen(32)
        self.port = self.sock.getsockname()[1]
        self.requests = []
        self.lock = threading.Lock()
        self.thread = threading.Thread(target=self._loop, daemon=True)
        self.thread.start()

    def _loop(self) -> None:
        while True:
            try:
                conn, _ = self.sock.accept()
            except OSError:
                return
            threading.Thread(target=self._handle, args=(conn,), daemon=True).start()

    def _handle(self, conn: socket.socket) -> None:
        try:
            conn.settimeout(3.0)
            data = b""
            while b"\r\n\r\n" not in data and len(data) < 65536:
                chunk = conn.recv(4096)
                if not chunk:
                    break
                data += chunk
            head = data.split(b"\r\n\r\n", 1)[0]
            first = head.split(b"\r\n", 1)[0].decode("latin1")
            parts = first.split(" ")
            target = parts[1] if len(parts) > 1 else "/"
            path = target.split("?", 1)[0]
            status = "200 OK" if path in ("/", "/app.js", "/proto.js", "/config.js") else "404 Not Found"
            body = ("/* fake static %s */\n" % path).encode()
            resp = (
                "HTTP/1.1 %s\r\nContent-Type: application/javascript\r\n"
                "Content-Length: %d\r\nConnection: close\r\n\r\n" % (status, len(body))
            ).encode() + body
            with self.lock:
                self.requests.append(data)
            conn.sendall(resp)
        except OSError:
            pass
        finally:
            try:
                conn.close()
            except OSError:
                pass

    def stop(self) -> None:
        try:
            self.sock.close()
        except OSError:
            pass


class FakeWs:
    """Upstream giả lập guest WS: kiểm token/query cứng, echo frame; ghi raw request."""

    def __init__(self) -> None:
        self.sock = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        self.sock.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        self.sock.bind(("127.0.0.1", 0))
        self.sock.listen(32)
        self.port = self.sock.getsockname()[1]
        self.requests = []
        self.frames = []
        self.headers_seen = []
        self.lock = threading.Lock()
        self.thread = threading.Thread(target=self._loop, daemon=True)
        self.thread.start()

    def _loop(self) -> None:
        while True:
            try:
                conn, _ = self.sock.accept()
            except OSError:
                return
            threading.Thread(target=self._handle, args=(conn,), daemon=True).start()

    def _handle(self, conn: socket.socket) -> None:
        try:
            conn.settimeout(6.0)
            data = b""
            while b"\r\n\r\n" not in data and len(data) < 65536:
                chunk = conn.recv(4096)
                if not chunk:
                    break
                data += chunk
            head, _, rest = data.partition(b"\r\n\r\n")
            lines = head.split(b"\r\n")
            first = lines[0].decode("latin1") if lines else ""
            parts = first.split(" ")
            target = parts[1] if len(parts) > 1 else "/"
            hdrs = {}
            raw_lines = []
            for line in lines[1:]:
                if b":" in line:
                    k, v = line.split(b":", 1)
                    key = k.strip().decode("latin1").lower()
                    val = v.strip().decode("latin1")
                    raw_lines.append((key, val))
                    hdrs.setdefault(key, []).append(val)
            with self.lock:
                self.requests.append(head + b"\r\n\r\n")
                self.headers_seen.append(raw_lines)
            # Giả lập guest strict: đúng `/ws`, không query, đúng 1 đường token.
            proto = hdrs.get("sec-websocket-protocol", [])
            auth = hdrs.get("authorization", [])
            has_sub = any(
                [p.strip() for p in v.split(",")] == ["vifast-ui"] + [x for x in [p.strip() for p in v.split(",")] if x.startswith("vifast-token.")]
                and len([p.strip() for p in v.split(",")]) == 2
                for v in proto
            )
            has_bearer = len(auth) == 1 and auth[0].startswith("Bearer vf1_")
            ok = target == "/ws" and ((len(proto) == 1 and has_sub) ^ (len(auth) == 1 and has_bearer))
            if not ok:
                conn.sendall(
                    b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                )
                return
            key = hdrs.get("sec-websocket-key", [""])[0]
            resp = (
                "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n"
                "Sec-WebSocket-Accept: %s\r\n" % ws_accept(key)
            )
            if len(proto) == 1:
                resp += "Sec-WebSocket-Protocol: vifast-ui\r\n"
            resp += "\r\n"
            conn.sendall(resp.encode())
            buf = rest
            while True:
                frame, buf = self._read_frame(conn, buf)
                if frame is None:
                    break
                opcode, payload = frame
                with self.lock:
                    self.frames.append((opcode, payload))
                if opcode == 0x8:
                    conn.sendall(self._frame(0x8, payload))
                    break
                if payload == b"send-hello":
                    conn.sendall(self._frame(0x1, b"hello-from-upstream"))
                conn.sendall(self._frame(opcode, payload))
        except (OSError, ssl.SSLError):
            pass
        finally:
            try:
                conn.close()
            except OSError:
                pass

    def _read_frame(self, conn, buf):
        def need(n):
            nonlocal buf
            while len(buf) < n:
                chunk = conn.recv(4096)
                if not chunk:
                    return False
                buf += chunk
            return True

        if not need(2):
            return None, buf
        b0, b1 = buf[0], buf[1]
        masked = b1 & 0x80
        ln = b1 & 0x7F
        off = 2
        if ln == 126:
            if not need(4):
                return None, buf
            ln = int.from_bytes(buf[2:4], "big")
            off = 4
        elif ln == 127:
            if not need(10):
                return None, buf
            ln = int.from_bytes(buf[2:10], "big")
            off = 10
        needn = off + (4 if masked else 0) + ln
        if not need(needn):
            return None, buf
        pos = off
        mask = None
        if masked:
            mask = buf[pos : pos + 4]
            pos += 4
        payload = bytearray(buf[pos : pos + ln])
        if mask:
            for i in range(len(payload)):
                payload[i] ^= mask[i % 4]
        buf = buf[needn:]
        return (b0 & 0x0F, bytes(payload)), buf

    @staticmethod
    def _frame(opcode: int, payload: bytes) -> bytes:
        out = bytearray([0x80 | opcode])
        n = len(payload)
        if n < 126:
            out.append(n)
        elif n < 65536:
            out.append(126)
            out += n.to_bytes(2, "big")
        else:
            out.append(127)
            out += n.to_bytes(8, "big")
        out += payload
        return bytes(out)

    def stop(self) -> None:
        try:
            self.sock.close()
        except OSError:
            pass


# ------------------------------------------------------------------ edge process
class EdgeProc:
    def __init__(self, args, log_path: Path, cwd: Path):
        self.log_path = log_path
        self.log_f = open(log_path, "wb")
        self.proc = subprocess.Popen(
            [PY, str(TOOL)] + args,
            stdout=self.log_f,
            stderr=subprocess.STDOUT,
            stdin=subprocess.DEVNULL,
            cwd=str(cwd),
        )

    def stop(self) -> None:
        if self.proc.poll() is None:
            self.proc.terminate()
            try:
                self.proc.wait(timeout=3)
            except subprocess.TimeoutExpired:
                self.proc.kill()
                self.proc.wait(timeout=3)
        try:
            self.log_f.close()
        except OSError:
            pass


def wait_ready(edge: EdgeProc, timeout: float = 6.0) -> bool:
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if edge.proc.poll() is not None:
            return False
        if wait_log(edge.log_path, "edge: listen", 0.1):
            return True
        time.sleep(0.03)
    return False


def read_head(sock: socket.socket, limit: int = 65536):
    data = b""
    while b"\r\n\r\n" not in data:
        chunk = sock.recv(4096)
        if not chunk:
            break
        data += chunk
        if len(data) > limit:
            break
    head, _, rest = data.partition(b"\r\n\r\n")
    return head.decode("latin1"), rest


def ws_open(port: int, target: str, headers: list, timeout: float = 5.0):
    s = tls_connect(port, timeout=timeout)
    key = base64.b64encode(os.urandom(16)).decode()
    lines = [
        "GET %s HTTP/1.1" % target,
        "Host: 127.0.0.1:%d" % port,
        "Upgrade: websocket",
        "Connection: Upgrade",
        "Sec-WebSocket-Key: %s" % key,
        "Sec-WebSocket-Version: 13",
    ] + headers
    req = ("\r\n".join(lines) + "\r\n\r\n").encode()
    s.sendall(req)
    head, rest = read_head(s)
    return s, head, rest, key


def ws_send_masked(sock: socket.socket, opcode: int, payload: bytes) -> None:
    mask = os.urandom(4)
    out = bytearray([0x80 | opcode])
    n = len(payload)
    if n < 126:
        out.append(0x80 | n)
    elif n < 65536:
        out.append(0x80 | 126)
        out += n.to_bytes(2, "big")
    else:
        out.append(0x80 | 127)
        out += n.to_bytes(8, "big")
    out += mask
    out += bytes(b ^ mask[i % 4] for i, b in enumerate(payload))
    sock.sendall(bytes(out))


def ws_read_frame(sock: socket.socket, buf: bytes, timeout: float = 5.0):
    sock.settimeout(timeout)

    def need(n):
        nonlocal buf
        while len(buf) < n:
            chunk = sock.recv(4096)
            if not chunk:
                return False
            buf += chunk
        return True

    if not need(2):
        return None, None, buf
    b0, b1 = buf[0], buf[1]
    ln = b1 & 0x7F
    off = 2
    if ln == 126:
        if not need(4):
            return None, None, buf
        ln = int.from_bytes(buf[2:4], "big")
        off = 4
    elif ln == 127:
        if not need(10):
            return None, None, buf
        ln = int.from_bytes(buf[2:10], "big")
        off = 10
    masked = b1 & 0x80
    if not need(off + (4 if masked else 0) + ln):
        return None, None, buf
    pos = off
    mask = None
    if masked:
        mask = buf[pos : pos + 4]
        pos += 4
    payload = bytearray(buf[pos : pos + ln])
    if mask:
        for i in range(len(payload)):
            payload[i] ^= mask[i % 4]
    return (b0 & 0x0F), bytes(payload), buf[pos + ln :]


def main() -> int:
    if not TOOL.is_file():
        tap(False, "edge-tool-present", "thiếu %s" % TOOL)
        print("1..%d" % CHECKS)
        return 1
    tap(True, "edge-tool-present")

    tmp = Path(tempfile.mkdtemp(prefix="kt867-edge-host-"))
    certdir = tmp / "cert"
    static = FakeStatic()
    wsfake = FakeWs()
    edges = []
    try:
        # 1. gen-cert trong tmp
        r = subprocess.run(
            [PY, str(TOOL), "--gen-cert", str(certdir)],
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            timeout=30,
        )
        cert = certdir / "edge-cert.pem"
        key = certdir / "edge-key.pem"
        ok = (
            r.returncode == 0
            and cert.is_file()
            and key.is_file()
            and b"BEGIN CERTIFICATE" in cert.read_bytes()
            and b"BEGIN" in key.read_bytes()
            and str(HERE) not in str(certdir)
        )
        tap(ok, "gen-cert-self-signed-trong-tmp", r.stderr.decode(errors="replace").strip()[:160])

        # 2. non-loopback không TLS bị từ chối trước khi bind
        for addr in ["0.0.0.0:%d" % free_port(), "192.0.2.1:%d" % free_port()]:
            r = subprocess.run(
                [
                    PY,
                    str(TOOL),
                    "--bind",
                    addr,
                    "--static",
                    "127.0.0.1:%d" % static.port,
                    "--ws",
                    "127.0.0.1:%d" % wsfake.port,
                    "--no-tls",
                ],
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                timeout=10,
            )
            err = r.stderr.decode(errors="replace")
            tap(
                r.returncode == 2 and "non-loopback" in err and "từ chối" in err,
                "tu-choi-non-loopback-khong-tls (%s)" % addr,
                "rc=%d stderr=%s" % (r.returncode, err.strip()[:160]),
            )

        # 3. non-loopback CÓ TLS chấp nhận; HTTPS static qua edge (bind 0.0.0.0)
        port_nl = free_port()
        log_nl = tmp / "edge-nonloop.log"
        cwd_nl = tmp / "cwd-nl"
        cwd_nl.mkdir()
        e_nl = EdgeProc(
            [
                "--bind",
                "0.0.0.0:%d" % port_nl,
                "--static",
                "127.0.0.1:%d" % static.port,
                "--ws",
                "127.0.0.1:%d" % wsfake.port,
                "--cert",
                str(cert),
                "--key",
                str(key),
            ],
            log_nl,
            cwd_nl,
        )
        edges.append(e_nl)
        ready = wait_ready(e_nl)
        tap(ready, "non-loopback-tls-chap-nhan-bind", log_nl.read_text(errors="replace")[:160].strip())

        req = (
            "GET /app.js HTTP/1.1\r\nHost: edge.test\r\nX-Probe: 1\r\nConnection: close\r\n\r\n"
        ).encode()
        before = len(static.requests)
        raw = tls_send_request(port_nl, req) if ready else b""
        ok = raw.startswith(b"HTTP/1.1 200 OK") and b"/* fake static /app.js */" in raw
        tap(ok, "https-app-js-200-qua-edge", raw.split(b"\r\n", 1)[0].decode("latin1", "replace"))
        got = static.requests[before] if len(static.requests) > before else b""
        ok = (
            b"GET /app.js HTTP/1.1\r\n" in got
            and b"Host: edge.test\r\n" in got
            and b"X-Probe: 1\r\n" in got
            and b"X-Forwarded" not in got
            and b"Authorization" not in got
        )
        tap(ok, "static-request-nguyen-van-khong-chen-header")

        if ready:
            for path, body in [
                ("/", b"/* fake static / */"),
                ("/proto.js", b"/* fake static /proto.js */"),
                ("/config.js", b"/* fake static /config.js */"),
            ]:
                raw = tls_send_request(
                    port_nl,
                    ("GET %s HTTP/1.1\r\nHost: edge.test\r\nConnection: close\r\n\r\n" % path).encode(),
                )
                tap(
                    raw.startswith(b"HTTP/1.1 200 OK") and body in raw,
                    "https-get-%s-200" % (path.strip("/") or "index"),
                )
            raw = tls_send_request(
                port_nl,
                b"GET /nope HTTP/1.1\r\nHost: edge.test\r\nConnection: close\r\n\r\n",
            )
            tap(raw.startswith(b"HTTP/1.1 404 Not Found"), "https-duong-la-404-tu-upstream")

        # 4. loopback không TLS (dev) HTTP thường
        port_plain = free_port()
        log_plain = tmp / "edge-plain.log"
        cwd_plain = tmp / "cwd-plain"
        cwd_plain.mkdir()
        e_plain = EdgeProc(
            [
                "--bind",
                "127.0.0.1:%d" % port_plain,
                "--static",
                "127.0.0.1:%d" % static.port,
                "--ws",
                "127.0.0.1:%d" % wsfake.port,
                "--no-tls",
            ],
            log_plain,
            cwd_plain,
        )
        edges.append(e_plain)
        ready_plain = wait_ready(e_plain)
        raw = b""
        if ready_plain:
            raw = plain_send_request(
                port_plain,
                b"GET /config.js HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n",
            )
        tap(
            ready_plain and raw.startswith(b"HTTP/1.1 200 OK") and b"/config.js" in raw,
            "loopback-khong-tls-http-thuong",
        )

        # 5-8. edge TLS loopback (dùng chung cho WS)
        port = free_port()
        log = tmp / "edge.log"
        cwd = tmp / "cwd"
        cwd.mkdir()
        edge = EdgeProc(
            [
                "--bind",
                "127.0.0.1:%d" % port,
                "--static",
                "127.0.0.1:%d" % static.port,
                "--ws",
                "127.0.0.1:%d" % wsfake.port,
                "--cert",
                str(cert),
                "--key",
                str(key),
            ],
            log,
            cwd,
        )
        edges.append(edge)
        ready = wait_ready(edge)

        # 5. subprotocol Web + frame echo
        sub_hdr = "Sec-WebSocket-Protocol: vifast-ui, vifast-token.%s" % TOKEN
        s, head, rest, key = ws_open(port, "/ws", [sub_hdr]) if ready else (None, "", b"", "")
        ok = (
            s is not None
            and head.startswith("HTTP/1.1 101 Switching Protocols")
            and ("Sec-WebSocket-Accept: %s" % ws_accept(key)) in head
            and "Sec-WebSocket-Protocol: vifast-ui" in head
        )
        tap(ok, "wss-subprotocol-101-va-echo-vifast-ui", head.split("\r\n")[0] if head else "")
        if s is not None and ok:
            got = wsfake.requests[-1]
            ok = (
                ("Sec-WebSocket-Protocol: vifast-ui, vifast-token.%s\r\n" % TOKEN).encode() in got
                and b"Authorization" not in got
                and b"X-Forwarded" not in got
            )
            tap(ok, "wss-subprotocol-header-nguyen-van-toi-upstream")
            ws_send_masked(s, 0x1, b"edge-echo")
            op, payload, rest = ws_read_frame(s, rest)
            tap(op == 0x1 and payload == b"edge-echo", "wss-frame-echo-nguyen-ven", repr(payload))
            ws_send_masked(s, 0x1, b"send-hello")
            op, payload, rest = ws_read_frame(s, rest)
            tap(op == 0x1 and payload == b"hello-from-upstream", "wss-frame-upstream-to-client")
            ws_send_masked(s, 0x8, b"")
        else:
            tap(False, "wss-subprotocol-header-nguyen-van-toi-upstream", "không handshake được")
            tap(False, "wss-frame-echo-nguyen-ven", "không handshake được")
            tap(False, "wss-frame-upstream-to-client", "không handshake được")
        if s is not None:
            try:
                s.close()
            except OSError:
                pass

        # 6. Bearer
        s, head, rest, key = (
            ws_open(port, "/ws", ["Authorization: Bearer %s" % TOKEN]) if ready else (None, "", b"", "")
        )
        ok = (
            s is not None
            and head.startswith("HTTP/1.1 101 Switching Protocols")
            and "Sec-WebSocket-Protocol:" not in head
        )
        got = wsfake.requests[-1] if wsfake.requests else b""
        ok = ok and (("Authorization: Bearer %s\r\n" % TOKEN).encode() in got) and b"X-Forwarded" not in got
        tap(ok, "wss-bearer-101-va-header-nguyen-van")
        if s is not None:
            try:
                s.close()
            except OSError:
                pass

        # 7. không token ⇒ 403 từ upstream, không 101/Accept
        before = len(wsfake.requests)
        s, head, rest, key = ws_open(port, "/ws", []) if ready else (None, "", b"", "")
        ok = (
            s is not None
            and head.startswith("HTTP/1.1 403 Forbidden")
            and "Sec-WebSocket-Accept" not in head
            and "101" not in head
        )
        tap(ok, "wss-khong-token-403-tu-upstream-khong-101", head.split("\r\n")[0] if head else "")
        tap(
            len(wsfake.requests) == before + 1,
            "edge-khong-tu-cap-quyen-khong-token (van forward toi upstream)",
        )
        if s is not None:
            try:
                s.close()
            except OSError:
                pass

        # 8. query đi nguyên văn (role/token) ⇒ upstream 403
        for q, hdrs in [
            ("/ws?role=agent&id=7", ["Sec-WebSocket-Protocol: vifast-ui, vifast-token.%s" % TOKEN]),
            ("/ws?token=%s" % TOKEN, ["Sec-WebSocket-Protocol: vifast-ui, vifast-token.%s" % TOKEN]),
        ]:
            before = len(wsfake.requests)
            s, head, rest, key = ws_open(port, q, hdrs) if ready else (None, "", b"", "")
            got = wsfake.requests[before] if len(wsfake.requests) > before else b""
            first = got.split(b"\r\n", 1)[0].decode("latin1") if got else ""
            ok = (
                s is not None
                and head.startswith("HTTP/1.1 403 Forbidden")
                and "Sec-WebSocket-Accept" not in head
                and first == "GET %s HTTP/1.1" % q
            )
            tap(ok, "wss-query-nguyen-van-bi-upstream-tu-choi (%s)" % q.split("?")[1].split("=")[0])
            if s is not None:
                try:
                    s.close()
                except OSError:
                    pass

        # 9. trần header / body / frame
        before = len(static.requests)
        big_head = (
            "GET / HTTP/1.1\r\nHost: x\r\nX-Big: " + ("A" * 20000) + "\r\nConnection: close\r\n\r\n"
        ).encode()
        if ready:
            try:
                tls_send_request(port, big_head, timeout=2.5)
            except (OSError, ssl.SSLError):
                pass
        tap(len(static.requests) == before, "tran-header-khong-toi-upstream")
        big_body = (
            "POST / HTTP/1.1\r\nHost: x\r\nContent-Length: 100000\r\nConnection: close\r\n\r\n"
        ).encode()
        raw = tls_send_request(port, big_body, timeout=3.0) if ready else b""
        tap(
            raw.startswith(b"HTTP/1.1 413") and len(static.requests) == before,
            "tran-body-413-khong-toi-upstream",
            raw.split(b"\r\n", 1)[0].decode("latin1", "replace"),
        )
        # frame quá trần: header len 100000 > max-frame 65536 ⇒ edge đóng, upstream không nhận frame
        if ready:
            frames_before = len(wsfake.frames)
            s, head, rest, key = ws_open(
                port, "/ws", ["Sec-WebSocket-Protocol: vifast-ui, vifast-token.%s" % TOKEN]
            )
            if head.startswith("HTTP/1.1 101"):
                hdr = bytearray([0x81, 0x80 | 127])
                hdr += (100000).to_bytes(8, "big")
                hdr += os.urandom(4)
                s.sendall(bytes(hdr) + b"x" * 64)
                try:
                    s.settimeout(2.0)
                    s.recv(64)
                except (OSError, ssl.SSLError):
                    pass
            if s is not None:
                try:
                    s.close()
                except OSError:
                    pass
            time.sleep(0.2)
            big_frames = [f for f in wsfake.frames[frames_before:] if len(f[1]) > 65536]
            tap(not big_frames, "tran-frame-khong-forward-upstream")

        # 10. log không lộ token/header; không tạo audit/anchor
        logs = b""
        for p in tmp.glob("edge*.log"):
            logs += p.read_bytes()
        ok = (
            TOKEN.encode() not in logs
            and b"vf1_" not in logs
            and b"Authorization" not in logs
            and b"Bearer" not in logs
            and b"vifast-token" not in logs
            and b"Sec-WebSocket-Protocol" not in logs
        )
        tap(ok, "log-edge-khong-lo-token-authorization-subprotocol", "bytes=%d" % len(logs))
        files = []
        for base in [cwd, cwd_nl, cwd_plain]:
            for root, _dirs, names in os.walk(base):
                for name in names:
                    files.append(os.path.join(root, name))
        bad_files = [f for f in files if any(k in os.path.basename(f).lower() for k in ("audit", "anchor", "head"))]
        tap(not bad_files, "edge-khong-ghi-audit-anchor", str(bad_files))
    finally:
        for e in edges:
            e.stop()
        static.stop()
        wsfake.stop()
        shutil.rmtree(tmp, ignore_errors=True)

    print("1..%d" % CHECKS)
    if FAILS:
        print("# test-uigw-edge: %d/%d ĐỎ" % (FAILS, CHECKS))
        return 1
    print("# test-uigw-edge: %d/%d xanh" % (CHECKS, CHECKS))
    return 0


if __name__ == "__main__":
    sys.exit(main())
