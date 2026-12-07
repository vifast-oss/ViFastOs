#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
"""**`KT-433`** — dựng ảnh `exec` **lớn dần** từ một ELF64 riscv64 có thật (đo ngân sách mapping).

Thêm **một** `PT_LOAD` (`R+W`, `NX`) ngay sau ảnh gốc, tại `VA0 = 0x4000_2000` (trang kế tiếp
`.rodata` của `hello.elf`; **dưới** trang IPC buffer `0x4002_0000` nên không đè ảnh/stack/IPC):

* `payload` byte **file-backed** (tăng **kích thước tệp** — chạm trần `MAX_ELF_BYTES` của `run`);
* `zero_pages` trang **zero-fill** (`p_filesz < p_memsz`, đúng khuôn `.bss` của ELF thật) — mỗi
  trang là **một ô** `MAX_MAPPINGS`, nên đây là núm đo **thuần ngân sách mapping**, không phụ
  thuộc kích thước tệp.

Vì sao patch ELF thay vì biên dịch chương trình mới: (a) **không** thêm bin vào ảnh sản phẩm
(ngân sách ảnh/`build.rs` giữ nguyên), (b) cùng một ảnh gốc ⇒ mọi mức chỉ khác **số trang**, nên
bảng đo là hàm một biến, (c) ảnh vẫn là ELF64 hợp lệ được `vifast_elf::parse` kiểm đầy đủ (magic,
`PT_LOAD`, `p_vaddr ≡ p_offset (mod 4 KiB)`, không `W+X`, entry trong segment `X`).

Dùng: `exec-elf-grow.py <nguồn.elf> <đích.elf> <payload_byte> <zero_pages> [va_gốc]`
"""

import struct
import sys

PT_LOAD = 1
PF_RW = 6
PHENT = 56
DEFAULT_VA = 0x4000_2000


def main(argv):
    if len(argv) < 5:
        print(__doc__, file=sys.stderr)
        return 2
    src, dst = argv[1], argv[2]
    payload = int(argv[3], 0)
    zero_pages = int(argv[4], 0)
    seg_va = int(argv[5], 0) if len(argv) > 5 else DEFAULT_VA
    data = bytearray(open(src, "rb").read())
    phoff = struct.unpack_from("<Q", data, 0x20)[0]
    phentsize = struct.unpack_from("<H", data, 0x36)[0]
    phnum = struct.unpack_from("<H", data, 0x38)[0]
    if phentsize != PHENT:
        print(f"exec-elf-grow: phentsize={phentsize} (cần {PHENT})", file=sys.stderr)
        return 2
    # Payload nằm cuối tệp, căn trang; `p_vaddr ≡ p_offset (mod 4096)` là điều kiện của parser.
    file_off = (len(data) + 0xFFF) & ~0xFFF
    data.extend(b"\0" * (file_off + payload - len(data)))
    if payload:
        # Nội dung khác 0 để "file-backed" là thật (zero-fill không thể giả byte này).
        for index in range(payload):
            data[file_off + index] = (0x5A ^ (index & 0xFF)) & 0xFF
    memsz = payload + zero_pages * 4096
    ph = bytearray(PHENT)
    struct.pack_into("<II", ph, 0, PT_LOAD, PF_RW)
    struct.pack_into("<QQQQQQ", ph, 8, file_off, seg_va, 0, payload, memsz, 0x1000)
    off = phoff + phnum * phentsize
    if off + PHENT > 0x1000:
        print("exec-elf-grow: bảng program header tràn trang đầu", file=sys.stderr)
        return 2
    data[off:off + PHENT] = ph
    struct.pack_into("<H", data, 0x38, phnum + 1)
    open(dst, "wb").write(bytes(data))
    seg_pages = (payload + 0xFFF) // 0x1000 + zero_pages
    print(f"exec-elf-grow: {dst} bytes={len(data)} payload={payload} zero_pages={zero_pages} "
          f"seg_pages={seg_pages} va=0x{seg_va:x}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
