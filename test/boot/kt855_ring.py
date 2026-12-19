#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
"""kt855_ring.py — chụp ring trace 32 B của ảnh đang chạy qua HMP `pmemsave` (KT-855).

Chỉ đọc, không sửa code sản phẩm/kernel: dùng đúng ring `vifast_sync::kernel_ring`
(`RING`/`HEADS`/`COUNTS` trong `.corespace`, `D2-09`/`KT-408`), monitor HMP của QEMU
(`stop` → `pmemsave` → `cont`) và định dạng 32 B `spec/abi.toml [trace]`:

    t_ns:u64  hart:u16  kind:u16  tcb:u32  a:u64  b:u64

Ba ký hiệu lấy từ `llvm-nm <ảnh>` (tên mangled `vifast_sync::kernel_ring::{RING,HEADS,COUNTS}`):

    RING   = 8 hart × 32 bản ghi × 32 B = 8192 B
    HEADS  = 8 × u64 = 64 B (tổng số bản ghi đã ghi, tăng đơn điệu)
    COUNTS = 8 × u64 = 64 B (số bản ghi hợp lệ, ≤ 32/hart)

Script **chỉ** in số đo thô + thống kê theo `kind` (1 syscall, 2 ipc, 3 sched, 4 fault,
5 store, 6 run, 7 idle) và chép nguyên blob để đối chiếu. Không diễn giải thành số
`poll_gateway` (số đó cần instrument code sản phẩm — xem JOURNAL KT-855).

Dùng (chỉ `kt855-baseline.sh` gọi):
    python3 test/boot/kt855_ring.py --sock <hmp-unix> --out <blob.bin> \\
        --ring 0x... --heads 0x... --counts 0x...
Exit: 0 = đọc/giải mã được; 1 = lỗi có tên; 2 = dùng sai.
"""

import argparse
import os
import re
import socket
import struct
import sys
import time

REC = struct.Struct("<QHHIQQ")
RECORD_BYTES = 32
PER_HART = 32
MAX_HARTS = 8
RING_BYTES = PER_HART * MAX_HARTS * RECORD_BYTES
HEADS_BYTES = MAX_HARTS * 8
COUNTS_BYTES = MAX_HARTS * 8
PROMPT = b"(qemu) "
KIND = {
    1: "syscall",
    2: "ipc",
    3: "sched",
    4: "fault",
    5: "store",
    6: "run",
    7: "idle",
}


def die(msg):
    print("# kt855-ring: FAIL %s" % msg, file=sys.stderr, flush=True)
    sys.exit(1)


class Hmp:
    def __init__(self, path, timeout_s=10.0):
        self.sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        self.sock.settimeout(1.0)
        deadline = time.time() + timeout_s
        last = None
        while time.time() < deadline:
            try:
                self.sock.connect(path)
                break
            except OSError as exc:
                last = exc
                time.sleep(0.05)
        else:
            die("không nối được monitor %s: %s" % (path, last))
        self.buf = b""
        self.read_prompt(timeout_s)

    def read_prompt(self, timeout_s=5.0):
        deadline = time.time() + timeout_s
        self.sock.settimeout(0.2)
        while time.time() < deadline:
            idx = self.buf.find(PROMPT)
            if idx >= 0:
                out = self.buf[:idx]
                self.buf = self.buf[idx + len(PROMPT):]
                return out
            try:
                chunk = self.sock.recv(65536)
            except socket.timeout:
                continue
            if not chunk:
                break
            self.buf += chunk
        die("monitor không trả prompt (buf=%r)" % self.buf[:200])

    def cmd(self, line, timeout_s=8.0):
        self.sock.sendall((line + "\n").encode("ascii"))
        return self.read_prompt(timeout_s)

    def close(self):
        try:
            self.sock.close()
        except OSError:
            pass


def read_ring(hmp, cmd, out_path):
    """stop → pmemsave → cont; trả (heads, counts, recs) của hart 0 (đúng nhất quán vì VM dừng)."""
    for c in ("stop", cmd, "cont"):
        out = hmp.cmd(c)
        if c.startswith("pmemsave"):
            text = out.decode("latin1", "replace")
            text = re.sub(r"\x1b\[[0-9;?]*[A-Za-z]|[\x00-\x08\x0b-\x1f]", "", text)
            text = " ".join(text.split())
            if "invalid" in text.lower() or "error" in text.lower() or "could not" in text.lower():
                hmp.close()
                die("HMP pmemsave lỗi: %s" % text[-300:])
    if not os.path.isfile(out_path):
        die("pmemsave không tạo tệp %s" % out_path)
    blob = open(out_path, "rb").read()
    if len(blob) != RING_BYTES + HEADS_BYTES + COUNTS_BYTES:
        die("blob %d B, mong %d B" % (len(blob), RING_BYTES + HEADS_BYTES + COUNTS_BYTES))
    heads_v = struct.unpack_from("<8Q", blob, RING_BYTES)
    counts_v = struct.unpack_from("<8Q", blob, RING_BYTES + HEADS_BYTES)
    head = heads_v[0]
    count = counts_v[0]
    if count == 0 or count > PER_HART:
        die("count hart0 bất thường: %d" % count)
    recs = []
    for i in range(count):
        slot = (head - count + i) % PER_HART
        recs.append(REC.unpack_from(blob, slot * RECORD_BYTES))
    return heads_v, counts_v, recs


def rate_line(prefix, n, first_ns, last_ns):
    if n >= 2 and last_ns > first_ns:
        return "%s n=%d first_ns=%d last_ns=%d rate_per_s=%.3f" % (
            prefix, n, first_ns, last_ns, (n - 1) * 1e9 / (last_ns - first_ns))
    if n:
        return "%s n=%d first_ns=%d last_ns=%d rate_per_s=NA" % (prefix, n, first_ns, last_ns)
    return None


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--sock", required=True)
    ap.add_argument("--out", required=True)
    ap.add_argument("--ring", required=True)
    ap.add_argument("--heads", required=True)
    ap.add_argument("--counts", required=True)
    # Stitch nhiều mẫu (mặc định 0 = một mẫu như cũ). Mẫu cách nhau `--interval-ms`; mỗi mẫu
    # stop→pmemsave→cont (VM dừng nên head/ring nhất quán) rồi nối các bản ghi MỚI theo head.
    ap.add_argument("--stitch-ms", type=int, default=0)
    ap.add_argument("--interval-ms", type=int, default=10)
    a = ap.parse_args()

    ring = int(a.ring, 0)
    heads = int(a.heads, 0)
    counts = int(a.counts, 0)
    if heads != ring + RING_BYTES or counts != heads + HEADS_BYTES:
        die(
            "bố cục ký hiệu lạ: RING=0x%x HEADS=0x%x COUNTS=0x%x (mong %+d/%+d)"
            % (ring, heads, counts, RING_BYTES, HEADS_BYTES)
        )

    hmp = Hmp(a.sock)
    # Đường dẫn tuyệt đối phải **đặt trong nháy kép**: HMP 11.1.3 parse `/` của filename như
    # phép chia biểu thức nếu để trần (đo: `invalid char 't' in expression`).
    cmd = "pmemsave 0x%x %d \"%s\"" % (ring, RING_BYTES + HEADS_BYTES + COUNTS_BYTES, a.out)

    if a.stitch_ms > 0:
        t_start = time.monotonic()
        last_head = None
        first_head = None
        first_newest_ns = None
        last_newest_ns = None
        kept = []
        missed = 0
        samples = 0
        while (time.monotonic() - t_start) * 1000.0 < a.stitch_ms:
            heads_v, counts_v, recs = read_ring(hmp, cmd, a.out)
            head = heads_v[0]
            newest_ns = recs[-1][0]
            if first_head is None:
                first_head = head
                first_newest_ns = newest_ns
            last_newest_ns = newest_ns
            if last_head is not None:
                delta = head - last_head
                if delta > 0:
                    if delta <= len(recs):
                        kept.extend(recs[-delta:])
                    else:
                        missed += delta - len(recs)
                        kept.extend(recs[-len(recs):])
            last_head = head
            samples += 1
            time.sleep(a.interval_ms / 1000.0)
        hmp.close()
        print("# kt855-ring: stitch samples=%d stitch_ms=%d interval_ms=%d kept=%d missed=%d"
              % (samples, a.stitch_ms, a.interval_ms, len(kept), missed))
        if len(kept) < 2:
            die("stitch không thu được bản ghi (kept=%d missed=%d)" % (len(kept), missed))
        t0 = kept[0][0]
        t1 = kept[-1][0]
        kinds = {}
        for r in kept:
            kinds[r[2]] = kinds.get(r[2], 0) + 1
        ks = ",".join("%s:%d" % (KIND.get(k, str(k)), v) for k, v in sorted(kinds.items()))
        print("# kt855-ring: stitch oldest_ns=%d newest_ns=%d span_ns=%d kinds=%s"
              % (t0, t1, t1 - t0, ks))
        # Tổng số bản ghi giữa mẫu đầu/cuối lấy từ HEADS[0] (chính xác kể cả khi ring bị ghi đè);
        # khoảng thời gian khách lấy từ t_ns của bản ghi mới nhất ở hai mẫu (đồng hồ khách, nên
        # các lần HMP stop/cont không được tính). Chu kỳ idle = 6 bản ghi (3 syscall
        # Frame.Map/Frame.Unmap/CNode.Delete + 2 ipc + 1 sched; xem rec ở mẫu đơn).
        head_delta = last_head - first_head
        guest_span = last_newest_ns - first_newest_ns
        if head_delta > 0 and guest_span > 0:
            rec_s = head_delta * 1e9 / guest_span
            cyc_s = rec_s / 6.0
            print("# kt855-ring: stitch rate head_delta=%d guest_span_ns=%d "
                  "record_rate_per_s=%.3f cycle_est_per_s(head/6)=%.3f "
                  "poll_gateway_est_per_s(2x_cycle)=%.3f"
                  % (head_delta, guest_span, rec_s, cyc_s, 2.0 * cyc_s))
        # Các dòng dưới đây là **mẫu giữ lại** (kept), không phải toàn bộ bản ghi khi
        # `missed>0` ⇒ rate theo kept bị thiên lệch thấp; chỉ dùng để kiểm tra dạng/mẫu.
        for kind, name in KIND.items():
            ts = [r[0] for r in kept if r[2] == kind]
            if ts:
                print("# kt855-ring: " + rate_line("stitch kept kind=%s" % name, len(ts), ts[0], ts[-1]))
        # Phân rã syscall theo (method a, raw_info b): mỗi `term.get` được termsrv xử lý sinh
        # Frame.Map/Frame.Unmap/CNode.Delete (xem đầu termsrv_qemu.rs). CNode.Delete = a=4,
        # b=0x10000004 (label=4, length=1). Rate của nó = số request `term.get`/giây.
        groups = {}
        for r in kept:
            if r[2] == 1:
                key = (r[4], r[5])
                groups.setdefault(key, []).append(r[0])
        for (method, raw), ts in sorted(groups.items()):
            print("# kt855-ring: " + rate_line(
                "stitch kept syscall a=0x%x b=0x%x" % (method, raw), len(ts), ts[0], ts[-1]))
        ts_del = groups.get((4, 0x10000004), [])
        if len(ts_del) >= 2 and ts_del[-1] > ts_del[0]:
            req_s = (len(ts_del) - 1) * 1e9 / (ts_del[-1] - ts_del[0])
            print("# kt855-ring: kept_cnode_delete_per_s=%.3f kept_fraction=%.3f "
                  "(kept bị thiên lệch khi missed>0; KHÔNG dùng cho poll_gateway; "
                  "dùng dòng stitch rate head_delta/6 ở trên)" % (req_s, len(kept) / float(len(kept) + missed)))
        return 0

    heads_v, counts_v, recs = read_ring(hmp, cmd, a.out)
    hmp.close()
    head = heads_v[0]
    print("# kt855-ring: blob=%s ring=0x%x heads=0x%x counts=0x%x" % (a.out, ring, heads, counts))
    print("# kt855-ring: heads=%s counts=%s" % (list(heads_v), list(counts_v)))
    print("# kt855-ring: hart0 head=%d count=%d (PER_HART=%d)" % (head, len(recs), PER_HART))
    t0 = recs[0][0]
    t1 = recs[-1][0]
    hist = {}
    for r in recs:
        hist[r[2]] = hist.get(r[2], 0) + 1
    hist_s = ",".join("%s:%d" % (KIND.get(k, str(k)), v) for k, v in sorted(hist.items()))
    print("# kt855-ring: oldest_ns=%d newest_ns=%d span_ns=%d kinds=%s" % (t0, t1, t1 - t0, hist_s))
    print("# kt855-ring: records (oldest→newest):")
    for r in recs:
        print(
            "# kt855-ring: rec t_ns=%d kind=%s tcb=%d a=0x%x b=0x%x"
            % (r[0], KIND.get(r[2], str(r[2])), r[3], r[4], r[5])
        )
    for kind, name in KIND.items():
        ts = [r[0] for r in recs if r[2] == kind]
        if ts:
            print("# kt855-ring: " + rate_line("kind=%s" % name, len(ts), ts[0], ts[-1]))
    return 0


if __name__ == "__main__":
    sys.exit(main())
