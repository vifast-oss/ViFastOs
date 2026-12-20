#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
"""KT-866b — fixture audit.log VFAU v1 cho harness QEMU (host-only, stdlib).

Lệnh:
  mutate-tamper <in> <out>   sửa 1 byte payload bản ghi thứ 2, tính lại CRC (chain phải bắt)
  prefix <in> <out> <count>  ghi `count` bản ghi đầu (cắt đuôi hợp lệ về CRC/chain)
  torn <in> <out> <count>    ghi `count` bản ghi đầu + 10 byte header bản ghi kế (đuôi cụt)
  size-prefix <in> <count>   in kích thước byte của `count` bản ghi đầu (cho fsutil truncate)
  count <in>                 in số bản ghi parse được (header/CRC hợp lệ đơn giản)
"""

import struct
import sys
import zlib


def records(data: bytes):
    pos = 0
    out = []
    while pos + 16 <= len(data):
        if data[pos : pos + 4] != b"VFAU" or data[pos + 4] != 1:
            break
        plen = struct.unpack_from("<H", data, pos + 6)[0]
        total = 16 + plen + 4
        if pos + total > len(data):
            break
        crc = zlib.crc32(data[pos : pos + 16 + plen]) & 0xFFFFFFFF
        stored = struct.unpack_from("<I", data, pos + 16 + plen)[0]
        if crc != stored:
            break
        out.append((pos, total, plen))
        pos += total
    return out


def main() -> int:
    if len(sys.argv) < 3:
        print(__doc__, file=sys.stderr)
        return 2
    cmd = sys.argv[1]
    path = sys.argv[2]
    data = open(path, "rb").read()
    recs = records(data)
    if cmd == "count":
        print(len(recs))
        return 0
    if cmd == "size-prefix":
        if len(sys.argv) < 4:
            print(__doc__, file=sys.stderr)
            return 2
        count = int(sys.argv[3])
        if count < 1 or count > len(recs):
            return 1
        print(recs[count - 1][0] + recs[count - 1][1])
        return 0
    if len(sys.argv) < 4:
        print(__doc__, file=sys.stderr)
        return 2
    out_path = sys.argv[3]
    if cmd in ("prefix", "torn"):
        count = int(sys.argv[4]) if len(sys.argv) > 4 else 0
        if count < 0 or count > len(recs):
            return 1
        end = recs[count - 1][0] + recs[count - 1][1] if count else 0
        blob = data[:end]
        if cmd == "torn":
            blob += b"VFAU\x01\x00\x10\x00\x03"
        open(out_path, "wb").write(blob)
        return 0
    if cmd == "mutate-tamper":
        if len(recs) < 2:
            return 1
        off, total, plen = recs[1]
        blob = bytearray(data)
        # Sửa payload field (sau header 16 B), rồi tính lại CRC trên header+payload.
        blob[off + 16 + 2] ^= 0x01
        crc = zlib.crc32(blob[off : off + 16 + plen]) & 0xFFFFFFFF
        struct.pack_into("<I", blob, off + 16 + plen, crc)
        open(out_path, "wb").write(blob)
        return 0
    print(__doc__, file=sys.stderr)
    return 2


if __name__ == "__main__":
    raise SystemExit(main())
