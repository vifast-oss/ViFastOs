#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
"""KT-867 — TLS edge **host-only, dev preview** cho đường guest-direct ViFastOs.

Vì sao có tệp này
-----------------
v0.1 **không** đưa TLS vào ảnh guest (`termsrv_desktop.elf` giữ nguyên; 0 dependency Rust mới).
Web/Agent nối tới guest WS `/ws` qua hostfwd loopback; nếu cần HTTPS/WSS cho trình duyệt ở
máy khác (hoặc để thử nghiệm TLS), edge này đứng ngoài cùng: terminate TLS 1.2+ trên host rồi
chuyển tiếp **nguyên văn** byte tới:
  * static host loopback (`vifast-uigw static`: `/`, `/app.js`, `/proto.js`, `/config.js`),
  * guest WS loopback (`/ws`, 101 + frame).

Ranh giới tin cậy (xem `docs/hien-trang/05-ui-gateway.md`)
----------------------------------------------------------
* Edge là **dev preview, bán tin cậy, không phải nguồn thẩm quyền**: không thêm/sửa header
  `Authorization`/`Sec-WebSocket-Protocol`/`role`/`id`/`token`; không quyết actor/scope/Confirm/
  audit; không mint/revoke token; không ghi anchor store hay `audit.log`; không log header/query/
  token. Guest vẫn xác thực token, policy, lease và audit như cũ (token sai/thiếu/query ⇒ guest
  trả 403 trước 101, edge chỉ chuyển tiếp).
* Host root/TLS termination thấy traffic/token (v0.1 chấp nhận: token ephemeral, TTL/revoke).
* HTTP/WS **trần** chỉ được bind loopback; non-loopback cần TLS (`--cert/--key`). Edge từ chối
  bind non-loopback khi không có TLS **trước khi bind**.
* Chỉ bind loopback hoặc non-loopback khi TLS bật. Chứng chỉ self-signed chỉ để dev
  (`--gen-cert <thư-mục>` dùng `openssl`; không commit khoá riêng tư).

Dùng
----
    python3 tools/uigw-edge.py --gen-cert /tmp/vf-edge-cert
    python3 tools/uigw-edge.py --bind 127.0.0.1:9443 \\
        --static 127.0.0.1:8787 --ws 127.0.0.1:18080 \\
        --cert /tmp/vf-edge-cert/edge-cert.pem --key /tmp/vf-edge-cert/edge-key.pem
    # dev loopback không TLS (chỉ loopback):
    python3 tools/uigw-edge.py --bind 127.0.0.1:9443 --static 127.0.0.1:8787 \\
        --ws 127.0.0.1:18080 --no-tls

Client (dev): `curl -k https://127.0.0.1:9443/`; Web dùng `wss://127.0.0.1:9443/ws` (token
trong `Sec-WebSocket-Protocol`/`Authorization` như KT-865b; không query).

Giới hạn an toàn (trần cấu hình được): header ≤ `--max-header` (mặc định 16384 B), request body
≤ `--max-body` (65536 B; vượt ⇒ 413, không tới upstream), response ≤ `--max-response` (1 MiB),
payload mỗi WS frame ≤ `--max-frame` (65536 B; vượt ⇒ đóng hai đầu, không forward frame),
timeout đọc mỗi hướng `--io-timeout` (300 s; im lặng một hướng quá hạn ⇒ đóng) / bắt tay
`--handshake-timeout` (6 s), tối đa `--max-conns`
kết nối đồng thời. 0 dependency ngoài stdlib Python 3.9+.
"""
from __future__ import annotations

import argparse
import asyncio
import ipaddress
import os
import shutil
import socket
import ssl
import subprocess
import sys

DEFAULT_BIND = "127.0.0.1:9443"
DEFAULT_MAX_HEADER = 16384
DEFAULT_MAX_BODY = 65536
DEFAULT_MAX_RESPONSE = 1 << 20
DEFAULT_MAX_FRAME = 65536
DEFAULT_IO_TIMEOUT = 300.0
DEFAULT_HANDSHAKE_TIMEOUT = 6.0
DEFAULT_MAX_CONNS = 64
CHUNK = 16384


class EdgeError(Exception):
    pass


class BadRequest(EdgeError):
    pass


class FrameTooLarge(EdgeError):
    pass


def log(msg: str) -> None:
    sys.stderr.write("edge: %s\n" % msg)
    sys.stderr.flush()


# ------------------------------------------------------------------ địa chỉ
def split_host_port(raw: str, what: str):
    if not raw or any(c.isspace() for c in raw):
        raise EdgeError("%s rỗng/chứa khoảng trắng" % what)
    bracketed = raw.startswith("[")
    if bracketed:
        host, sep, rest = raw[1:].partition("]")
        if not sep or not host:
            raise EdgeError("%s: IPv6 thiếu `]`" % what)
        if not rest.startswith(":"):
            raise EdgeError("%s: thiếu `:cổng`" % what)
        port_str = rest[1:]
    else:
        if ":" not in raw:
            raise EdgeError("%s: thiếu `:cổng`" % what)
        host, port_str = raw.rsplit(":", 1)
        if not host:
            raise EdgeError("%s: host rỗng" % what)
        if ":" in host:
            raise EdgeError("%s: IPv6 phải bọc `[::1]:port`" % what)
    if not port_str.isdigit():
        raise EdgeError("%s: cổng không hợp lệ `%s`" % (what, port_str))
    port = int(port_str)
    if port < 0 or port > 65535:
        raise EdgeError("%s: cổng ngoài 0..65535" % what)
    return host, port, bracketed


def parse_bind(raw: str):
    host, port, bracketed = split_host_port(raw, "bind")
    if host.lower() == "localhost" and not bracketed:
        return "127.0.0.1", port, True
    try:
        ip = ipaddress.ip_address(host)
    except ValueError:
        raise EdgeError(
            "bind `%s`: host không phải IP hoặc localhost (chỉ nhận loopback/địa chỉ IP)" % raw
        )
    if bracketed and ip.version != 6:
        raise EdgeError("bind `%s`: `[]` chỉ dùng cho IPv6" % raw)
    return str(ip), port, ip.is_loopback


def parse_upstream(raw: str, what: str):
    host, port, _ = split_host_port(raw, what)
    if port == 0:
        raise EdgeError("%s: cổng không được 0" % what)
    return host, port


def display_addr(host: str, port: int) -> str:
    if ":" in host:
        return "[%s]:%d" % (host, port)
    return "%s:%d" % (host, port)


# ------------------------------------------------------------------ chứng chỉ self-signed
def gen_self_signed(outdir: str) -> int:
    openssl = shutil.which("openssl")
    if not openssl:
        log("gen-cert: không có `openssl` trong PATH (cần openssl để tạo chứng chỉ self-signed)")
        return 2
    outdir = os.path.abspath(outdir)
    cert = os.path.join(outdir, "edge-cert.pem")
    key = os.path.join(outdir, "edge-key.pem")
    if os.path.exists(cert) or os.path.exists(key):
        log("gen-cert: đã tồn tại %s hoặc %s — không ghi đè (xoá/dùng thư mục khác)" % (cert, key))
        return 2
    try:
        os.makedirs(outdir, mode=0o700, exist_ok=True)
    except OSError as e:
        log("gen-cert: không tạo được thư mục %s: %s" % (outdir, e.strerror or type(e).__name__))
        return 2
    base = [
        openssl,
        "req",
        "-x509",
        "-newkey",
        "rsa:2048",
        "-nodes",
        "-keyout",
        key,
        "-out",
        cert,
        "-days",
        "2",
        "-subj",
        "/CN=localhost",
    ]
    san = ["-addext", "subjectAltName=DNS:localhost,IP:127.0.0.1,IP:::1"]
    proc = subprocess.run(base + san, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    if proc.returncode != 0:
        # OpenSSL cũ không có `-addext`: thử lại không SAN (vẫn self-signed dev preview).
        err = proc.stderr.decode("utf-8", "replace")
        if "addext" in err.lower() or "unknown option" in err.lower():
            proc = subprocess.run(base, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    if proc.returncode != 0 or not os.path.isfile(cert) or not os.path.isfile(key):
        detail = proc.stderr.decode("utf-8", "replace").strip().splitlines()
        log("gen-cert: openssl thất bại (rc=%d): %s" % (proc.returncode, detail[-1] if detail else "?"))
        return 2
    try:
        os.chmod(key, 0o600)
    except OSError:
        pass
    print(cert)
    print(key)
    return 0


def make_tls_context(cert: str, key: str) -> ssl.SSLContext:
    for path, what in ((cert, "cert"), (key, "key")):
        if not os.path.isfile(path):
            raise EdgeError("không thấy %s: %s" % (what, path))
    ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    ctx.minimum_version = ssl.TLSVersion.TLSv1_2
    try:
        ctx.options |= ssl.OP_NO_COMPRESSION
    except AttributeError:
        pass
    try:
        ctx.load_cert_chain(certfile=cert, keyfile=key)
    except (ssl.SSLError, OSError) as e:
        raise EdgeError("nạp cert/key thất bại: %s" % (str(e)[:120],))
    return ctx


# ------------------------------------------------------------------ edge
class Edge:
    def __init__(self, args, tls_ctx):
        self.args = args
        self.tls_ctx = tls_ctx
        self.static_addr = parse_upstream(args.static, "--static")
        self.ws_addr = parse_upstream(args.ws, "--ws")
        self.active = 0
        self.rejected_busy = 0

    async def _read_head(self, reader) -> bytes:
        try:
            raw = await asyncio.wait_for(
                reader.readuntil(b"\r\n\r\n"), timeout=self.args.handshake_timeout
            )
        except asyncio.LimitOverrunError:
            raise BadRequest("header-bound")
        except asyncio.IncompleteReadError:
            raise BadRequest("eof")
        if len(raw) > self.args.max_header:
            raise BadRequest("header-bound")
        return raw

    @staticmethod
    def _parse_head(raw: bytes):
        if not raw.endswith(b"\r\n\r\n"):
            raise BadRequest("bad-head")
        lines = raw[:-4].split(b"\r\n")
        if not lines:
            raise BadRequest("bad-head")
        parts = lines[0].decode("latin1").split(" ")
        if len(parts) != 3:
            raise BadRequest("bad-request-line")
        method, target, version = parts
        if not target.startswith("/"):
            raise BadRequest("bad-target")
        headers = {}
        for line in lines[1:]:
            if not line:
                continue
            if b":" not in line:
                raise BadRequest("bad-header")
            name_b, val_b = line.split(b":", 1)
            name = name_b.strip().decode("latin1").lower()
            if not name or any(c in name for c in " \t\r\n"):
                raise BadRequest("bad-header")
            headers.setdefault(name, []).append(val_b.strip().decode("latin1"))
        return method, target, version, headers

    @staticmethod
    def _content_length(headers) -> int:
        vals = headers.get("content-length")
        if not vals:
            return 0
        uniq = set(v.strip() for v in vals)
        if len(uniq) != 1:
            raise BadRequest("dup-content-length")
        v = next(iter(uniq))
        if not v.isdigit():
            raise BadRequest("bad-content-length")
        return int(v)

    @staticmethod
    async def _send_error(writer, status: str, body: bytes = b"") -> None:
        head = (
            "HTTP/1.1 %s\r\nContent-Type: text/plain; charset=utf-8\r\n"
            "Content-Length: %d\r\nConnection: close\r\nCache-Control: no-store\r\n\r\n"
            % (status, len(body))
        ).encode("latin1")
        writer.write(head + body)
        try:
            await writer.drain()
        except (ConnectionError, OSError):
            pass

    async def _open_upstream(self, addr):
        reader, writer = await asyncio.wait_for(
            asyncio.open_connection(addr[0], addr[1], limit=self.args.max_header + 1),
            timeout=self.args.handshake_timeout,
        )
        return reader, writer

    async def _copy_raw(self, reader, writer, max_bytes: int) -> int:
        total = 0
        while True:
            try:
                data = await asyncio.wait_for(reader.read(CHUNK), timeout=self.args.io_timeout)
            except (asyncio.TimeoutError, ConnectionError, OSError, ssl.SSLError):
                break
            if not data:
                break
            total += len(data)
            if total > max_bytes:
                break
            writer.write(data)
            try:
                await writer.drain()
            except (ConnectionError, OSError):
                break
        return total

    async def _pump_ws(self, src, dst, direction: str) -> None:
        """Chuyển tiếp frame WS nguyên văn; chỉ đọc header để chặn payload > `max_frame`."""
        max_frame = self.args.max_frame
        while True:
            try:
                b = await asyncio.wait_for(src.readexactly(2), timeout=self.args.io_timeout)
            except asyncio.IncompleteReadError:
                return
            b0, b1 = b[0], b[1]
            masked = (b1 & 0x80) != 0
            ln = b1 & 0x7F
            hdr = bytearray(b)
            if ln == 126:
                ext = await asyncio.wait_for(src.readexactly(2), timeout=self.args.io_timeout)
                hdr += ext
                ln = int.from_bytes(ext, "big")
            elif ln == 127:
                ext = await asyncio.wait_for(src.readexactly(8), timeout=self.args.io_timeout)
                hdr += ext
                ln = int.from_bytes(ext, "big")
            if ln > max_frame:
                raise FrameTooLarge()
            if masked:
                mask = await asyncio.wait_for(src.readexactly(4), timeout=self.args.io_timeout)
                hdr += mask
            dst.write(bytes(hdr))
            remaining = ln
            while remaining > 0:
                chunk = await asyncio.wait_for(
                    src.read(min(CHUNK, remaining)), timeout=self.args.io_timeout
                )
                if not chunk:
                    raise asyncio.IncompleteReadError(b"", remaining)
                dst.write(chunk)
                remaining -= len(chunk)
            try:
                await dst.drain()
            except (ConnectionError, OSError):
                return
            _ = (b0, direction)

    async def _bridge_ws(self, c_reader, c_writer, u_reader, u_writer) -> None:
        t1 = asyncio.ensure_future(self._pump_ws(c_reader, u_writer, "c2u"))
        t2 = asyncio.ensure_future(self._pump_ws(u_reader, c_writer, "u2c"))
        done, pending = await asyncio.wait({t1, t2}, return_when=asyncio.FIRST_COMPLETED)
        for t in pending:
            t.cancel()
        for t in list(done) + list(pending):
            try:
                await t
            except (asyncio.CancelledError, FrameTooLarge, asyncio.IncompleteReadError,
                    asyncio.TimeoutError, ConnectionError, OSError, ssl.SSLError):
                pass
        for w in (c_writer, u_writer):
            try:
                if w.can_write_eof():
                    w.write_eof()
            except (OSError, RuntimeError):
                pass

    async def _handle(self, reader, writer) -> None:
        route = "none"
        status = "000"
        try:
            raw_head = await self._read_head(reader)
            method, target, _version, headers = self._parse_head(raw_head)
            path = target.split("?", 1)[0]
            route = "ws" if path == "/ws" else "static"
            clen = self._content_length(headers)
            if route == "ws" and clen != 0:
                status = "400"
                await self._send_error(writer, "400 Bad Request", b"upgrade body not allowed")
                return
            if clen > self.args.max_body:
                status = "413"
                await self._send_error(writer, "413 Payload Too Large", b"request body too large")
                return
            body = b""
            if clen:
                try:
                    body = await asyncio.wait_for(
                        reader.readexactly(clen), timeout=self.args.io_timeout
                    )
                except asyncio.IncompleteReadError:
                    status = "400"
                    await self._send_error(writer, "400 Bad Request", b"short body")
                    return
            upstream = self.ws_addr if route == "ws" else self.static_addr
            try:
                u_reader, u_writer = await self._open_upstream(upstream)
            except (asyncio.TimeoutError, ConnectionError, OSError, ssl.SSLError):
                status = "502"
                await self._send_error(writer, "502 Bad Gateway", b"upstream unavailable")
                return
            try:
                u_writer.write(raw_head + body)
                await asyncio.wait_for(u_writer.drain(), timeout=self.args.io_timeout)
                up_head = await self._read_head(u_reader)
                first = up_head.split(b"\r\n", 1)[0].decode("latin1")
                bits = first.split(" ")
                code = bits[1] if len(bits) > 1 and bits[1].isdigit() else "000"
                status = code
                writer.write(up_head)
                await asyncio.wait_for(writer.drain(), timeout=self.args.io_timeout)
                if route == "ws" and code == "101":
                    await self._bridge_ws(reader, writer, u_reader, u_writer)
                else:
                    await self._copy_raw(u_reader, writer, self.args.max_response)
            finally:
                for w in (u_writer, writer):
                    try:
                        w.close()
                    except (OSError, RuntimeError):
                        pass
                try:
                    await u_writer.wait_closed()
                except (OSError, ConnectionError, RuntimeError):
                    pass
        except BadRequest as e:
            route = route if route != "none" else "bad"
            status = "400" if str(e) != "header-bound" else "431"
            await self._send_error(writer, "400 Bad Request" if status == "400" else "431 Request Header Fields Too Large")
        except FrameTooLarge:
            status = "1009"
        except (asyncio.TimeoutError, asyncio.IncompleteReadError, ConnectionError,
                OSError, ssl.SSLError):
            pass
        finally:
            if route != "none":
                log("req route=%s status=%s" % (route, status))
            try:
                writer.close()
            except (OSError, RuntimeError):
                pass
            try:
                await writer.wait_closed()
            except (OSError, ConnectionError, RuntimeError, ssl.SSLError):
                pass

    async def handle(self, reader, writer) -> None:
        if self.active >= self.args.max_conns:
            self.rejected_busy += 1
            try:
                await self._send_error(writer, "503 Service Unavailable", b"edge busy")
            except Exception:
                pass
            try:
                writer.close()
                await writer.wait_closed()
            except Exception:
                pass
            return
        self.active += 1
        try:
            await self._handle(reader, writer)
        finally:
            self.active -= 1


async def run_edge(args, tls_ctx) -> int:
    edge = Edge(args, tls_ctx)
    limit = max(args.max_header, 1024) + 1
    try:
        server = await asyncio.start_server(
            edge.handle,
            host=args.bind_host,
            port=args.bind_port,
            ssl=tls_ctx,
            ssl_handshake_timeout=args.handshake_timeout if tls_ctx is not None else None,
            limit=limit,
            reuse_address=True,
        )
    except OSError as e:
        log("bind %s:%d thất bại: %s" % (args.bind_host, args.bind_port, e.strerror or type(e).__name__))
        return 1
    addrs = []
    for sock in server.sockets or []:
        try:
            name = sock.getsockname()
            addrs.append(display_addr(name[0], name[1]))
        except OSError:
            pass
    scheme = "https" if tls_ctx is not None else "http"
    shown = ",".join(addrs) if addrs else display_addr(args.bind_host, args.bind_port)
    log("listen %s://%s (static=%s ws=%s tls=%s)" % (
        scheme, shown, display_addr(*edge.static_addr), display_addr(*edge.ws_addr),
        "1" if tls_ctx is not None else "0",
    ))
    async with server:
        await server.serve_forever()
    return 0


def build_parser():
    p = argparse.ArgumentParser(
        prog="uigw-edge.py",
        description=(
            "KT-867 TLS edge host-only (dev preview): HTTPS static + WSS /ws chuyển tiếp nguyên văn "
            "tới static host/guest WS loopback. Không phải nguồn thẩm quyền: không mint token, "
            "không quyết actor/scope/Confirm/audit, không ghi anchor store, không log token/header."
        ),
        epilog=(
            "Cảnh báo: chứng chỉ self-signed chỉ để dev; token ephemeral theo TTL/revoke của guest; "
            "host root/TLS termination thấy traffic/token; v0.1 không có TLS trong guest/ELF."
        ),
    )
    p.add_argument("--bind", default=DEFAULT_BIND, help="địa chỉ bind host:port (loopback; non-loopback cần TLS)")
    p.add_argument("--static", help="upstream static host:port (loopback, vd. 127.0.0.1:8787)")
    p.add_argument("--ws", help="upstream guest WS host:port (loopback, vd. 127.0.0.1:18080)")
    p.add_argument("--cert", help="PEM cert (self-signed dev preview)")
    p.add_argument("--key", help="PEM private key (không commit)")
    p.add_argument("--no-tls", action="store_true", help="chạy HTTP/WSS trần — chỉ loopback (dev)")
    p.add_argument("--gen-cert", metavar="DIR", help="tạo cert/key self-signed ephemeral trong DIR (openssl)")
    p.add_argument("--max-header", type=int, default=DEFAULT_MAX_HEADER)
    p.add_argument("--max-body", type=int, default=DEFAULT_MAX_BODY)
    p.add_argument("--max-response", type=int, default=DEFAULT_MAX_RESPONSE)
    p.add_argument("--max-frame", type=int, default=DEFAULT_MAX_FRAME)
    p.add_argument("--io-timeout", type=float, default=DEFAULT_IO_TIMEOUT)
    p.add_argument("--handshake-timeout", type=float, default=DEFAULT_HANDSHAKE_TIMEOUT)
    p.add_argument("--max-conns", type=int, default=DEFAULT_MAX_CONNS)
    return p


def main(argv=None) -> int:
    parser = build_parser()
    args = parser.parse_args(argv)
    if args.gen_cert:
        return gen_self_signed(args.gen_cert)
    for name in ("static", "ws"):
        if not getattr(args, name):
            sys.stderr.write("edge: thiếu --%s host:port\n" % name)
            return 2
    for name in ("max_header", "max_body", "max_response", "max_frame", "max_conns"):
        if getattr(args, name) < 1:
            sys.stderr.write("edge: --%s phải ≥ 1\n" % name.replace("_", "-"))
            return 2
    if args.io_timeout <= 0 or args.handshake_timeout <= 0:
        sys.stderr.write("edge: timeout phải > 0\n")
        return 2
    try:
        host, port, loopback = parse_bind(args.bind)
    except EdgeError as e:
        sys.stderr.write("edge: từ chối bind %s trước khi bind: %s\n" % (args.bind, e))
        return 2
    has_cert = bool(args.cert)
    has_key = bool(args.key)
    if has_cert != has_key:
        sys.stderr.write("edge: --cert và --key phải đi cùng nhau\n")
        return 2
    if args.no_tls and (has_cert or has_key):
        sys.stderr.write("edge: không kết hợp --no-tls với --cert/--key\n")
        return 2
    use_tls = has_cert and has_key
    if not loopback and not use_tls:
        sys.stderr.write(
            "edge: từ chối bind non-loopback %s trước khi bind: cần --cert/--key (TLS) cho "
            "non-loopback; HTTP/WS trần chỉ được bind loopback 127.0.0.1/[::1]\n" % args.bind
        )
        return 2
    tls_ctx = None
    if use_tls:
        try:
            tls_ctx = make_tls_context(args.cert, args.key)
        except EdgeError as e:
            sys.stderr.write("edge: %s\n" % e)
            return 2
        log("TLS 1.2+ bật (dev preview self-signed; host root/TLS termination thấy traffic/token; "
            "guest vẫn xác thực token/policy/audit)")
    else:
        log("TLS tắt (--no-tls) — chỉ loopback cho dev")
    args.bind_host = host
    args.bind_port = port
    try:
        return asyncio.run(run_edge(args, tls_ctx))
    except KeyboardInterrupt:
        return 0


if __name__ == "__main__":
    sys.exit(main())
