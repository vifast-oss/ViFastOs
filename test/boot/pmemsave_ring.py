#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
"""pmemsave_ring.py — chụp kho ring trace `.corespace` **trong lúc QEMU đang chạy** (KT-408b).

Vì sao có tệp này
-----------------
`KT-408` đặt ring trace 32 B vào section **NOLOAD `.corespace`** (`D2-09`/`D2-252`) nhưng bằng
chứng "ring có thật trong RAM ảnh" mới chỉ ở **test host**; `KT-408b` phải chứng minh **đầu-cuối**:
QEMU ghi RAM ra tệp (`pmemsave`), rồi kiểm `RING`/`HEADS`/`COUNTS` trong chính tệp đó.

Tệp này **không** tự mở QEMU: runner `pmemsave-ring.sh` mở QEMU qua `qemu_guard.sh` (`D2-116`,
process group riêng + timeout), còn tệp này chạy **song song** để:

1. chờ một **mốc serial** (regex) do khách in ra ⇒ khách đã chạy được tới đó;
2. nối **monitor HMP** trên unix socket **một lần từ sớm** (retry tới khi socket xuất hiện —
   runner mở tệp này trước QEMU) và **giữ kết nối** qua mọi mốc, mỗi mốc `stop` VM (ảnh chụp
   **nguyên tử**: nếu để VM chạy giữa ba lần đọc thì `COUNTS`/`HEADS`/`RING` lệch nhau — đo được
   `heads=9, counts=14`), gửi **một** `pmemsave <pa> <size> <tệp>` cho vùng **liền nhau**
   `RING|HEADS|COUNTS` (8.320 B), rồi `cont`. (KT-833: nối-từng-mốc-sau-marker thua race với
   guest icount — mốc sau tới khi QEMU đã thoát/socket biến mất — nên nối sớm một lần.)
   QEMU tự ghi RAM vật lý ra tệp (kernel riscv64 identity-map `0x8020_0000` ⇒ `PA == VA`);
3. tách blob thành `ring-<tag>.bin`/`heads-<tag>.bin`/`counts-<tag>.bin` và ghi `meta-<tag>.json`.

Hai ảnh chụp (`--marker` hai lần) để chứng minh ring **sống**: `head` (tổng số bản ghi đã ghi)
tăng giữa hai mốc, còn `count = min(head, PER_HART)`.

Dùng (chỉ runner gọi):

    python3 test/boot/pmemsave_ring.py --sock S --serial F --out DIR \
        --blob PA:SIZE --ring-size 8192 --heads-size 64 --counts-size 64 \
        --marker '^ok 42 ' --tag a --marker '^ok 59 ' --tag b --timeout 20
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
    print("# pmemsave_ring.py: %s" % msg, file=sys.stderr)
    sys.exit(1)


def wait_marker(serial: str, pattern: str, timeout: float) -> bool:
    """Chờ `pattern` xuất hiện trong tệp serial; `True` nếu thấy, `False` nếu hết hạn."""
    rx = re.compile(pattern, re.MULTILINE)
    t0 = time.time()
    while time.time() - t0 < timeout:
        try:
            with open(serial, "r", encoding="utf-8", errors="replace") as fh:
                if rx.search(fh.read()):
                    return True
        except FileNotFoundError:
            pass
        time.sleep(0.001)
    return False


class Monitor:
    """Một kết nối HMP: gửi lệnh, đọc tới prompt."""

    def __init__(self, path: str, timeout: float = 5.0, connect_timeout: float = 20.0):
        self.path = path
        self.timeout = timeout
        self.connect_timeout = connect_timeout
        self.sock: socket.socket | None = None

    def __enter__(self) -> "Monitor":
        # Runner mở tệp này **trước** QEMU nên socket chưa tồn tại lúc đầu; retry
        # tới `connect_timeout` thay vì chết ở lần nối đầu tiên (KT-833).
        t0 = time.time()
        last: OSError | None = None
        while time.time() - t0 < self.connect_timeout:
            s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
            s.settimeout(self.timeout)
            try:
                s.connect(self.path)
            except OSError as exc:
                last = exc
                s.close()
                time.sleep(0.002)
                continue
            self.sock = s
            self._read_prompt()
            return self
        die("không nối được monitor %s trong %.1f s: %s"
            % (self.path, self.connect_timeout, last))
        raise AssertionError("unreachable")  # die() không bao giờ trả về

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
            die("monitor mất kết nối khi gửi %r (QEMU đã thoát trước mốc?): %s" % (line, exc))
        return self._read_prompt()


def dump(m: Monitor, pa: int, size: int, path: str) -> None:
    """Một `pmemsave` **nguyên tử**: `stop` → `pmemsave` → `cont` (xem `dump_atomic`)."""
    m.cmd("stop")
    out = m.cmd('pmemsave 0x%x %d "%s"' % (pa, size, path))
    if b"Error" in out or b"error" in out or b"Could not" in out:
        die("monitor báo lỗi khi pmemsave 0x%x: %r" % (pa, out))
    if not os.path.isfile(path):
        die("pmemsave không tạo tệp %s" % path)
    got = os.path.getsize(path)
    if got != size:
        die("pmemsave ghi %d B, cần %d B (%s)" % (got, size, path))
    m.cmd("cont")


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


def selftest() -> int:
    """0 QEMU/0 build: monitor giả lập mà socket xuất hiện **muộn** 0,6 s.

    Bắt đúng race KT-833: bản cũ nối monitor ngay sau marker đầu tiên ⇒ chết
    `No such file or directory` khi socket chưa có; bản mới nối-sớm + retry và
    giữ **một** kết nối qua cả hai mốc (stop/pmemsave/cont ×2 trên 1 lần accept).
    Chạy con qua CLI thật (chính tệp này) để phủ cả đường nối-sớm trong `main`.
    """
    import shutil
    import subprocess
    import tempfile
    import threading

    d = tempfile.mkdtemp(prefix="pmemsave-ring-selftest-")
    sock_path = os.path.join(d, "mon.sock")
    serial = os.path.join(d, "serial.log")
    out = os.path.join(d, "out")
    with open(serial, "w", encoding="utf-8") as fh:
        fh.write("ok 42 x\nok 59 y\n")
    cmds: list[str] = []
    accepts: list[int] = []

    def server() -> None:
        time.sleep(0.6)
        srv = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        srv.bind(sock_path)
        srv.listen(1)
        srv.settimeout(15)
        conn, _ = srv.accept()
        accepts.append(1)
        conn.settimeout(15)
        conn.sendall(b"QEMU monitor\r\n(qemu) ")
        buf = b""
        try:
            while True:
                chunk = conn.recv(4096)
                if not chunk:
                    break
                buf += chunk
                while b"\n" in buf:
                    raw, buf = buf.split(b"\n", 1)
                    c = raw.decode().strip()
                    if c:
                        cmds.append(c)
                    if c.startswith("pmemsave"):
                        parts = c.split()
                        path = c.split('"')[1]
                        with open(path, "wb") as fh2:
                            fh2.write(b"\x00" * int(parts[2]))
                    conn.sendall(b"(qemu) ")
        except OSError:
            pass
        conn.close()
        srv.close()

    th = threading.Thread(target=server, daemon=True)
    th.start()
    try:
        r = subprocess.run(
            [sys.executable, os.path.abspath(__file__), "--sock", sock_path,
             "--serial", serial, "--out", out, "--blob", "0x802844b0:8320",
             "--marker", "^ok 42 ", "--tag", "a",
             "--marker", "^ok 59 ", "--tag", "b", "--timeout", "20"],
            capture_output=True, text=True, timeout=30)
        th.join(timeout=5)
        blobs = [os.path.join(out, "blob-%s.bin" % t) for t in ("a", "b")]
        ok = (r.returncode == 0 and len(accepts) == 1
              and all(os.path.isfile(p) and os.path.getsize(p) == 8320 for p in blobs)
              and cmds.count("stop") == 2 and cmds.count("cont") == 2
              and sum(1 for c in cmds if c.startswith("pmemsave")) == 2)
        if ok:
            print("# pmemsave_ring.py --selftest: PASS (socket muộn 0,6 s ⇒ nối-sớm+retry;"
                  " 1 kết nối, stop/pmemsave/cont ×2 trên cả hai mốc)")
            return 0
        print("# pmemsave_ring.py --selftest: FAIL rc=%s accepts=%d cmds=%r stderr=%s"
              % (r.returncode, len(accepts), cmds, r.stderr.strip()), file=sys.stderr)
        return 1
    finally:
        shutil.rmtree(d, ignore_errors=True)


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--sock", required=True)
    ap.add_argument("--serial", required=True)
    ap.add_argument("--out", required=True)
    ap.add_argument("--blob", required=True, help="PA:SIZE của RING|HEADS|COUNTS liền nhau")
    ap.add_argument("--ring-size", type=int, default=8192)
    ap.add_argument("--heads-size", type=int, default=64)
    ap.add_argument("--counts-size", type=int, default=64)
    ap.add_argument("--marker", action="append", required=True)
    ap.add_argument("--tag", action="append", required=True)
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
    if len(args.marker) != len(args.tag):
        die("--marker/--tag phải cùng số lượng")
    os.makedirs(args.out, exist_ok=True)

    # **KT-833** — nối monitor **một lần từ sớm** (retry tới khi socket xuất hiện)
    # và giữ kết nối qua mọi mốc: ở mốc serial chỉ còn việc `stop` ngay, không nối
    # lại. Cách cũ nối-từng-mốc-sau-marker thua race khi guest/QEMU đã thoát trước
    # lúc nối lần hai (soak 2026-12-16 bước 7: dump `a` xong, mốc `b` chết vì
    # socket biến mất; stdout bị đệm còn làm dòng lỗi `b` in trước dòng dump `a`).
    with Monitor(args.sock, connect_timeout=args.timeout) as m:
        for marker, tag in zip(args.marker, args.tag):
            if not wait_marker(args.serial, marker, args.timeout):
                die("hết %.1f s mà chưa thấy mốc serial %r" % (args.timeout, marker))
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
                "marker": marker,
                "dump_ms": round(dt_ms, 1),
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
            # flush=True: stdout qua pipe (`tee` của runner) bị đệm khối nên dòng
            # lỗi ở mốc sau từng in **trước** dòng dump mốc trước (KT-833) — log
            # phải đúng thứ tự thời gian để phân loại race/sản phẩm.
            print(
                '# pmemsave: tag=%s marker=%s dump_ms=%.1f blob_pa=0x%x blob_bytes=%d sha256=%s'
                % (tag, marker.strip(), dt_ms, blob_pa, blob_size, meta["blob"]["sha256"]),
                flush=True,
            )
            print(
                "# pmemsave: tag=%s vùng liền nhau RING[0x%x+%d] HEADS[0x%x+%d] COUNTS[0x%x+%d]"
                " · VM stop/cont ⇒ nguyên tử"
                % (tag, ring_pa, ring_size, heads_pa, args.heads_size, counts_pa, args.counts_size),
                flush=True,
            )
            print(
                "# pmemsave: tag=%s heads=[%s] counts=[%s]"
                % (tag, " ".join(str(v) for v in heads), " ".join(str(v) for v in counts)),
                flush=True,
            )
    return 0


if __name__ == "__main__":
    if len(sys.argv) == 2 and sys.argv[1] == "--selftest":
        sys.exit(selftest())
    sys.exit(main())
