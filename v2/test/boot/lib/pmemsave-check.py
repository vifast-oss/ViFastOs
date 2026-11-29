#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
"""**KT-408b/KT-408f** — kiểm cấu trúc ring trace 32 B trong tệp `pmemsave` của QEMU.

Tách khỏi `v2/test/boot/pmemsave-ring.sh` (heredoc cũ) để **dùng lại được** cho `--red-selftest`
(G1): validator phải chạy được trên fixture **0 QEMU**, nếu không thì sửa mẫu evidence mà không
có ca âm nào bắt.

Đầu vào (cùng bố cục `pmemsave_ring.py` sinh ra):
  <dir>/meta-a.json, <dir>/meta-b.json   {"heads":{"values":[8×u64]}, "counts":{"values":[8×u64]}}
  <dir>/ring-a.bin, <dir>/ring-b.bin     đúng `ring_size` byte, bản ghi 32 B LE

Đầu ra: dòng `# …` mô tả số đo + `<dir>/records-b.bin` (n×32 B) cho `vifast-trace.py`.
Exit: 0 = PASS; 1 = FAIL (assert có tên, in ra stderr); 2 = thiếu tệp/đọc hỏng.
"""

from __future__ import annotations

import json
import struct
import sys

RECORD_BYTES = 32
HARTS = 8


def main(argv: list[str]) -> int:
    if len(argv) != 4:
        print("dùng: pmemsave-check.py <dir> <ring_size> <per_hart>", file=sys.stderr)
        return 2
    scratch, ring_bytes, per_hart = argv[1], int(argv[2]), int(argv[3])

    meta = {}
    for tag in ("a", "b"):
        try:
            with open(f"{scratch}/meta-{tag}.json", encoding="utf-8") as fh:
                meta[tag] = json.load(fh)
            ring = open(f"{scratch}/ring-{tag}.bin", "rb").read()
        except OSError as exc:
            print(f"pmemsave-check: thiếu tệp của ảnh chụp {tag}: {exc}", file=sys.stderr)
            return 2
        assert len(ring) == ring_bytes, (
            f"ring-{tag}.bin {len(ring)} B != {ring_bytes}"
        )
        heads, counts = meta[tag]["heads"]["values"], meta[tag]["counts"]["values"]
        assert len(heads) == HARTS and len(counts) == HARTS, (
            f"HEADS/COUNTS phải {HARTS} hart"
        )
        n, head = counts[0], heads[0]
        assert n == min(head, per_hart), (
            f"COUNTS[0]={n} != min(HEADS[0]={head}, {per_hart})"
        )
        assert all(c == 0 for c in counts[1:]), (
            f"smp=1 mà hart khác có bản ghi: {counts!r}"
        )
        meta[tag]["n"] = n
        meta[tag]["head"] = head
        last = "-" if n == 0 else f"{(n - 1) * 32} B"
        print(
            f"# dump-{tag}: head={head} count={n} kept={n * 32} B · bản ghi cuối @{last}"
        )

    assert meta["b"]["head"] > meta["a"]["head"], (
        f"HEADS[0] không tăng (a={meta['a']['head']}, b={meta['b']['head']}) — "
        "ring không sống giữa hai ảnh chụp"
    )
    print(
        "# liveness: head %d → %d (+%d bản ghi giữa hai mốc)"
        % (
            meta["a"]["head"],
            meta["b"]["head"],
            meta["b"]["head"] - meta["a"]["head"],
        )
    )

    # Bản ghi 32 B: t_ns:u64 hart:u16 kind:u16 tcb:u32 a:u64 b:u64 (little-endian)
    ring = open(f"{scratch}/ring-b.bin", "rb").read()
    n = meta["b"]["n"]
    assert n > 0, "COUNTS[0]=0 ở ảnh chụp cuối — hook trace không ghi bản ghi nào (D2-09)"
    prev = -1
    first = -1
    kinds = set()
    for i in range(n):
        t_ns, hart, kind, _tcb, _a, _b = struct.unpack_from("<QHHIQQ", ring, i * RECORD_BYTES)
        assert hart == 0, f"bản ghi {i}: hart={hart} (smp=1)"
        assert 1 <= kind <= 7, f"bản ghi {i}: kind={kind} ngoài 1..7"
        assert t_ns >= prev, f"bản ghi {i}: t_ns lùi ({t_ns} < {prev})"
        if i == 0:
            first = t_ns
        prev = t_ns
        kinds.add(kind)
    print(f"# records: n={n} hart=0 kinds={sorted(kinds)} t_ns=[{first}..{prev}]")
    assert n < 2 or prev > first, (
        f"t_ns KHÔNG tăng (mọi bản ghi cùng mốc {first}) — `Machine::now` không được cấp tick "
        "(KT-408c)"
    )

    with open(f"{scratch}/records-b.bin", "wb") as fh:
        fh.write(ring[: n * RECORD_BYTES])
    print(f"# ghi {scratch}/records-b.bin ({n * RECORD_BYTES} B)")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
