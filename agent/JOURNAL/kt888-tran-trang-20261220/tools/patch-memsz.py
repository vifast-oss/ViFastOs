#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
"""KT-888 — tăng `p_memsz` của PT_LOAD cuối thêm N trang (chỉ sửa 8 byte trong phdr).

Dùng **tạm** (scratch, không commit ELF): tạo ELF `termsrv_desktop.elf` biên trang
`used+1`/`used+65` để thử ratchet loader (`kind=Image`). Không đổi file_size.
"""
import struct
import sys


def main():
    path, pages = sys.argv[1], int(sys.argv[2])
    data = bytearray(open(path, "rb").read())
    assert data[:4] == b"\x7fELF" and data[4] == 2 and data[5] == 1
    phoff = struct.unpack_from("<Q", data, 0x20)[0]
    phentsize = struct.unpack_from("<H", data, 0x36)[0]
    phnum = struct.unpack_from("<H", data, 0x38)[0]
    loads = [i for i in range(phnum)
             if struct.unpack_from("<I", data, phoff + i * phentsize)[0] == 1]
    last = loads[-1]
    o = phoff + last * phentsize
    old = struct.unpack_from("<Q", data, o + 40)[0]
    new = old + pages * 4096
    struct.pack_into("<Q", data, o + 40, new)
    open(path, "wb").write(data)
    print(f"PT_LOAD[{last}]: p_memsz {old:#x} -> {new:#x} (+{pages} trang)")


if __name__ == "__main__":
    main()
