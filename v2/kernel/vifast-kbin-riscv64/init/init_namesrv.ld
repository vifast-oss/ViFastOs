/* SPDX-License-Identifier: MIT OR Apache-2.0 */
/* **`KT-440`** — linker script **riêng** cho `namesrv_qemu.elf`: ảnh này **không** có section ghi
   được (`.data`/`.bss` rỗng — mọi trạng thái nằm trên stack), nên gộp `.text` + `.rodata` vào
   **một** segment `R-X`. Ảnh 18.368 B từng chiếm **4** trang (`text` 3 + `rodata` 1); gộp lại
   còn **3** trang, mỗi trang là **một** ô `MAX_MAPPINGS` của **toàn ảnh** (bất biến `Machine`).
   Không nới hằng nào; W^X **không đổi** — segment vẫn **không ghi được** (`R-X`), chỉ trang
   `.rodata` trở thành thực thi được (đọc, không ghi).

   Giữ nguyên các quy ước của `init/init.ld` (VA cố định, không PIE/reloc, `.data`/`.bss` căn
   trang): chỉ khác duy nhất việc `.rodata` nằm trong `.text`. */
OUTPUT_ARCH(riscv)
ENTRY(_start)

SECTIONS
{
    . = 0x40000000;

    .text : ALIGN(0x1000) {
        KEEP(*(.text.entry))
        *(.text .text.*)
        *(.rodata .rodata.*)
        *(.srodata .srodata.*)
    }

    .data : ALIGN(0x1000) {
        *(.data .data.*)
        *(.sdata .sdata.*)
    }

    .bss : ALIGN(0x1000) {
        *(.bss .bss.*)
        *(COMMON)
    }

    /DISCARD/ : {
        *(.eh_frame)
        *(.comment)
        *(.riscv.attributes)
    }
}
