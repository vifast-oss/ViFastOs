/* SPDX-License-Identifier: MIT OR Apache-2.0 */
/* **KT-461** — linker script cho ảnh kernel **UEFI 64-bit Long Mode** (`x86_64`).
 *
 * # Vì sao `0x0040_0000` (4 MiB) và **không** dùng `linker.ld` cũ
 *
 * `linker.ld` phục vụ đường QEMU `-kernel` (Multiboot2/PVH): `_start` **32-bit** ở
 * `0x0010_0000`, giả định protected mode + paging TẮT. Sau `ExitBootServices` CPU **đã** ở
 * Long Mode (`CR0.PG = 1`, `EFER.LME = 1`) ⇒ nhảy `_start` 32-bit là sai chế độ. Vì vậy ảnh này
 * là ELF64 `ET_EXEC` **riêng**, entry `_uefi_entry` (mã 64-bit), liên kết identity tại
 * `0x0040_0000` — vùng RAM cao hơn 1 MiB, tránh IVT/BDA/EBDA/option ROM, và boot stub
 * `boot/uefi-x86_64` cấp đúng `p_paddr` này bằng `AllocatePages(AllocateAddress)`.
 *
 * # Vì sao **không** Multiboot2/PVH
 *
 * Ảnh không được nạp bằng `-kernel`; firmware UEFI nạp app `.efi` riêng, app đọc tệp này từ ESP.
 * Giữ `.multiboot`/`.note.Xen` chỉ làm phình segment và mời người sau nhảy nhầm `_start` 32-bit.
 * Linker script **discard** các section của đường cũ nếu còn sót.
 *
 * # `.bss` chứa stack kernel (`UEFI_KSTACK`)
 *
 * Stack 64 KiB là `static` Rust trong `.bss` ⇒ nằm trong `PT_LOAD` (`p_memsz > p_filesz`) nên
 * boot stub **cấp trang + zero** cùng lúc với ảnh. Một section NOLOAD riêng sẽ **không** được
 * cấp trang và `mov rsp` sẽ trỏ vào bộ nhớ không thuộc ảnh — cấm.
 *
 * # `--gc-sections`
 *
 * Mọi symbol không tham chiếu bị loại; `KEEP(*(.text.entry))` giữ entry vì `ENTRY(_uefi_entry)`
 * không tính là "tham chiếu" với một số linker.
 */
OUTPUT_ARCH(i386:x86-64)
ENTRY(_uefi_entry)

SECTIONS
{
    . = 0x00400000;

    .text : ALIGN(4K) {
        __text_start = .;
        /* `_uefi_entry` (global_asm của `src/uefi_entry.rs`) — entry 64-bit, SysV. */
        KEEP(*(.text.entry))
        *(.text .text.*)
        __text_end = .;
    }

    .rodata : ALIGN(4K) {
        *(.rodata .rodata.*)
        /* GOT: `rustc` có thể phát tham chiếu GOT-gián-tiếp cho symbol ngoài crate (khuôn
           `linker.ld` của KT-261 — bỏ `.got` làm entry thành địa chỉ 0). */
        *(.got)
        *(.got.plt)
    }

    .data : ALIGN(4K) {
        __data_start = .;
        *(.data .data.*)
        __data_end = .;
    }

    /* Căn **trang** sau `.data`: loader cấp trang nguyên cho từng `PT_LOAD`, nên đuôi segment
       không được chung trang với segment kế (parser của stub từ chối chồng lấn theo trang). */
    . = ALIGN(4K);

    .bss : ALIGN(4K) {
        __bss_start = .;
        *(.bss .bss.*)
        *(COMMON)
        . = ALIGN(16);
        __bss_end = .;
    }

    __kernel_end = .;

    /* Dải ảnh phải nằm dưới trần loader (`elf::MAX_IMAGE_BYTES` = 4 MiB) — lỗi **liên kết**
       nếu vượt, không phải lỗi lúc chạy. */
    ASSERT(__kernel_end - 0x00400000 <= 4M,
           "KT-461: ảnh UEFI vượt trần 4 MiB của boot stub")

    /DISCARD/ : {
        *(.eh_frame)
        *(.comment)
        *(.note.GNU-stack)
        /* Section của đường `-kernel` cũ: không bao giờ được nằm trong ảnh UEFI. */
        *(.multiboot)
        *(.note.Xen)
        *(.user)
        *(.bootpt)
        *(.bootpt.*)
        *(.bootstacks)
        *(.bootstacks.*)
        *(.smp_stacks)
        *(.corespace)
        *(.corespace.*)
    }
}
