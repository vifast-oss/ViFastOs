#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
"""**`KT-865`** — kiểm `/audit.log` (VFAU v1) trên host cho harness `kt865-auth.sh`:
CRC-32 từng bản ghi, hash-chain `vifast-audit-chain-v1` (nếu bật bit 1), và các chuỗi
summary bắt buộc/cấm (không bao giờ chứa plaintext token/hash).

Dùng: `kt865_audit_check.py <audit.log> [--tokens-file F] [--require S]... [--forbid S]...`
In `records=N chain_ok=0|1 crc_bad=N torn=N`; exit 0 nếu CRC/hash-chain sạch và mọi
`--require` có mặt, mọi `--forbid`/token/hash vắng mặt.
"""
from __future__ import annotations

import argparse
import hashlib
import struct
import sys
import zlib
from pathlib import Path

MAGIC = b"VFAU"
HEADER_LEN = 16
FLAG_HASH_CHAIN = 0x02
CHAIN_DOMAIN = b"vifast-audit-chain-v1"
GENESIS = b"\x00" * 32


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("log")
    ap.add_argument("--tokens-file")
    ap.add_argument("--require", action="append", default=[])
    ap.add_argument("--forbid", action="append", default=[])
    a = ap.parse_args()
    data = Path(a.log).read_bytes()
    off = 0
    records = 0
    crc_bad = 0
    chain_bad = 0
    torn = 0
    prev = GENESIS
    while off < len(data):
        if len(data) - off < HEADER_LEN + 4 or data[off : off + 4] != MAGIC:
            torn += 1
            break
        ver = data[off + 4]
        flags = data[off + 5]
        (plen,) = struct.unpack_from("<H", data, off + 6)
        (seq,) = struct.unpack_from("<Q", data, off + 8)
        need = HEADER_LEN + plen + 4
        if off + need > len(data) or ver != 1:
            torn += 1
            break
        header = data[off : off + HEADER_LEN]
        payload = data[off + HEADER_LEN : off + HEADER_LEN + plen]
        (crc,) = struct.unpack_from("<I", data, off + HEADER_LEN + plen)
        if (zlib.crc32(header + payload) & 0xFFFFFFFF) != crc:
            crc_bad += 1
        if flags & FLAG_HASH_CHAIN:
            if plen < 32:
                chain_bad += 1
            else:
                fields = payload[:-32]
                got = payload[-32:]
                want = hashlib.sha256(CHAIN_DOMAIN + prev + header + fields).digest()
                if got != want:
                    chain_bad += 1
                prev = got
        if seq != records + 1:
            chain_bad += 1
        records += 1
        off += need
    tokens = []
    if a.tokens_file:
        tokens = [l.strip() for l in Path(a.tokens_file).read_text().splitlines() if l.strip()]
    problems = []
    for s in a.require:
        if s.encode() not in data:
            problems.append(f"thiếu summary {s!r}")
    forb = list(a.forbid) + ["vf1_"]
    for s in forb:
        if s is None:
            continue
        if s and s.encode() in data:
            problems.append(f"cấm {s!r} nhưng có trong audit")
    for tok in tokens:
        if tok.encode() in data:
            problems.append("plaintext token trong audit")
        h = hashlib.sha256(b"vifast-token-v1" + tok.encode()).digest()
        if h in data:
            problems.append("hash token (raw) trong audit")
    sys.stdout.write(
        f"records={records} seqs=1..{records} chain_bad={chain_bad} crc_bad={crc_bad} torn={torn}\n"
    )
    for p in problems:
        sys.stdout.write(f"problem: {p}\n")
    if records == 0 or crc_bad or chain_bad or torn or problems:
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
