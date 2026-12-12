// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-414** — ảnh UEFI x86_64 (`PE/COFF`, entry `efi_main`): chụp `GetMemoryMap` **ngay trước**
//! `ExitBootServices`, kiểm **fail-closed có tên**, dựng **`BootInfo` v1 nguồn `Uefi`** (D2-260)
//! + bản ghi bàn giao `UefiHandoffV1`, in bằng chứng `# uefi:`/`# bootinfo:` ra `ConOut`.
//!
//! **KT-461** — nhánh **nhảy kernel thật**: nạp `\EFI\VIFAST\KERNEL.ELF` từ ESP
//! (`EFI_SIMPLE_FILE_SYSTEM_PROTOCOL`), kiểm ELF64 `EM_X86_64` (`ET_EXEC`, `PT_LOAD` identity),
//! `AllocatePages` **đúng `p_paddr`** + chép segment, đặt `UefiHandoffV1` trên một trang
//! **`EfiReservedMemoryType`** (sống qua `ExitBootServices`), rồi sau EBS nhảy **`sysv64`** vào
//! `e_entry` với `rdi = handoff_pa` — **cấm** nhảy `_start` 32-bit (sau EBS CPU đã ở Long Mode,
//! ảnh `linker.ld` cũ là 32-bit Multiboot/PVH). Đường cũ (KT-414: chỉ EBS rồi `qemu_exit`) vẫn
//! giữ cho các ca âm bảng nhớ và ca `naive` (không nạp kernel).
//!
//! Thứ tự cố định (không đổi để log so sánh được giữa các lần chạy):
//!
//! 1. `# uefi: app=…` + firmware + chế độ build (naive/fault/corrupt);
//! 2. **KT-461** (chỉ ảnh sản phẩm): nạp `KERNEL.ELF` từ ESP + cấp trang kernel + cấp **một
//!    trang reserved** cho bản ghi bàn giao;
//! 3. `GetMemoryMap` (hỏi cỡ → đọc vào đệm 64 KiB tĩnh);
//! 4. tiêm lỗi nếu `VIFAST_UEFI_FAULT` (chỉ harness) → **kiểm** (`memmap::validate`);
//! 5. `# uefi: memmap=ok …` + `# uefi: cfgtable …` (RSDP/DTB từ `EFI_CONFIGURATION_TABLE`);
//! 6. dựng `BootInfo` v1 `source=uefi` + `validate()` **fail-closed theo nguồn** rồi in
//!    `# bootinfo:` **nguyên văn** bằng `BootInfo::write_log` của kernel;
//! 7. dựng + `verify` bản ghi bàn giao, **chép vào trang reserved** (`pa` in ra), in địa
//!    chỉ/kích thước/checksum + **bất biến trang bàn giao**;
//! 8. `GetMemoryMap` làm mới `MapKey` → `ExitBootServices` (thử lại khi `EFI_INVALID_PARAMETER`);
//! 9. sau khi thoát: `# uefi: after-ebs=ok` qua **cổng debug QEMU** (ConOut đã chết); nếu có
//!    kernel thì in `# uefi: jump entry=… handoff_pa=…` rồi nhảy **`sysv64`** vào `e_entry`
//!    (`rdi = handoff_pa`); nếu không thì thoát QEMU mã `0x10` (rc 33).
//!
//! Đường lỗi: in `# uefi: fail-closed err=<mã> code=<mã thoát>` rồi thoát QEMU mã `0x20/0x21/0x23`
//! (rc 65/67/71) — **không** gọi `ExitBootServices` khi bảng nhớ hỏng **hoặc** `BootInfo` không
//! dựng được (ví dụ bảng nhớ hợp lệ nhưng không còn vùng RAM usable nào) **hoặc** không nạp được
//! kernel.

#![no_std]
#![no_main]

use vifast_boot_uefi::bootinfo::BootInfo;
use vifast_boot_uefi::console::{
    debugcon_line, debugcon_str, line, qemu_exit, ConOutWriter, EXIT_FAIL_LOAD, EXIT_FAIL_MAP,
    EXIT_OK,
};
use vifast_boot_uefi::efi::{
    find_config_table, BootServices, MemoryDescriptor, SimpleTextOutput, SystemTable,
    ACPI_10_TABLE_GUID, ACPI_20_TABLE_GUID, ALLOCATE_ANY_PAGES, DTB_TABLE_GUID,
    EFI_BUFFER_TOO_SMALL, EFI_INVALID_PARAMETER, EFI_RESERVED_MEMORY_TYPE, EFI_SUCCESS,
};
use vifast_boot_uefi::handoff::{UefiHandoffV1, HANDOFF_EMPTY, HANDOFF_RESERVED_INVARIANT};
use vifast_boot_uefi::loader;
use vifast_boot_uefi::memmap::{self, MapInfo, MemMapStats, UefiError};

/// Tên lỗi tiêm lúc build (`""` = ảnh sản phẩm). Xem `build.rs`.
const FAULT: &str = env!("VIFAST_UEFI_FAULT");
/// Tái hiện hành vi **trước khi vá** (bỏ kiểm bảng nhớ) — chỉ dùng để chứng minh ca âm đỏ.
const NAIVE: bool = cfg!(uefi_naive);
/// **KT-461** — ca âm của **kernel**: lật một bit checksum **sau** khi stub đã verify, trước khi
/// nhảy. Chỉ dùng cho harness; kernel phải fail-closed `bad-checksum`.
const CORRUPT: bool = cfg!(uefi_corrupt_handoff);
/// **Q-9** — chế độ **ảnh sản phẩm**: `\EFI\VIFAST\KERNEL.ELF` là `vifast-kbin-x86_64`
/// (`--features product-shell`) liên kết ở `0x0010_0000` với entry `_start` **32-bit protected
/// mode**. Sau `ExitBootServices` phải **hạ** khỏi Long Mode rồi mới nhảy `_start` — nhảy
/// `sysv64` vào `_start` 32-bit là sai chế độ (xem [`jump_to_protected_kernel`]).
const PRODUCT: bool = cfg!(uefi_product);

/// Đệm bảng nhớ (tĩnh, không cấp phát): OVMF ~100 mô tả × 48 B ≈ 5 KiB; 64 KiB là dư.
const MAP_CAP: usize = 64 * 1024;
/// Số lần thử tối đa khi `ExitBootServices` trả `EFI_INVALID_PARAMETER`.
const EBS_TRIES: u8 = 8;

static mut MAP_BUF: [u8; MAP_CAP] = [0; MAP_CAP];
static mut HANDOFF: UefiHandoffV1 = HANDOFF_EMPTY;

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    // SAFETY: cổng debug QEMU; panic handler không được trả về.
    unsafe {
        debugcon_str("# uefi: panic\n");
    }
    // SAFETY: thoát QEMU; không trả về.
    unsafe { qemu_exit(EXIT_FAIL_MAP) }
}

/// In một dòng `ConOut` (chỉ trước `ExitBootServices`).
macro_rules! ulog {
    ($out:expr, $($arg:tt)*) => {
        // SAFETY: `out` là ConOut của firmware; mọi lời gọi đều nằm trước ExitBootServices.
        unsafe { line($out, core::format_args!($($arg)*)) }
    };
}

/// `GetMemoryMap` một lần: đệm tĩnh, lặp khi `EFI_BUFFER_TOO_SMALL`.
fn get_memory_map(bs: *mut BootServices, cap: usize) -> Result<MapInfo, UefiError> {
    let mut size = cap;
    let mut key = 0usize;
    let mut desc_size = 0usize;
    let mut desc_version = 0u32;
    let mut tries = 0u8;
    loop {
        // SAFETY: đệm tĩnh 64 KiB; `bs` là BootServices hợp lệ trước ExitBootServices.
        let buf = core::ptr::addr_of_mut!(MAP_BUF) as *mut u8;
        // SAFETY: `buf` đủ `size` byte (== cap) và `bs` hợp lệ.
        let status = unsafe {
            ((*bs).get_memory_map)(
                &mut size,
                buf.cast::<MemoryDescriptor>(),
                &mut key,
                &mut desc_size,
                &mut desc_version,
            )
        };
        if status == EFI_SUCCESS {
            return Ok(MapInfo {
                map_size: size,
                desc_size,
                desc_version,
                map_key: key,
                capacity: cap,
            });
        }
        if status == EFI_BUFFER_TOO_SMALL {
            if size > cap {
                return Err(UefiError::MapTruncated);
            }
            tries += 1;
            if tries <= EBS_TRIES {
                continue;
            }
        }
        return Err(UefiError::MapQuery);
    }
}

/// In bằng chứng bảng nhớ đã kiểm (dòng ổn định `# uefi:`; phần `# bootinfo:` do
/// [`print_bootinfo`] in **nguyên văn** bằng `BootInfo::write_log` của kernel).
fn print_memmap(out: *mut SimpleTextOutput, info: &MapInfo, st: &MemMapStats) {
    ulog!(
        out,
        "# uefi: memmap=ok count={} desc_size={} desc_version={} map_size=0x{:x} sum=0x{:x}",
        st.count,
        info.desc_size,
        info.desc_version,
        info.map_size,
        st.sum
    );
    ulog!(
        out,
        "# uefi: memmap: n_usable={} usable_bytes=0x{:x} highest_phys=0x{:x} n_runtime={} n_acpi={} n_reserved={} attr_odd={} types=0x{:x}",
        st.n_usable,
        st.usable_bytes,
        st.highest_phys,
        st.n_runtime,
        st.n_acpi,
        st.n_reserved,
        st.n_attr_odd,
        st.type_mask
    );
}

/// In `BootInfo::write_log` **nguyên văn** — cùng định dạng `# bootinfo:` với 2 arch còn lại
/// (không chép chuỗi định dạng ở boot stub).
fn print_bootinfo(out: *mut SimpleTextOutput, info: &BootInfo) {
    let mut w = ConOutWriter::new(out);
    let _ = info.write_log(&mut w);
    // SAFETY: ConOut còn hiệu lực (mọi lời gọi đều trước ExitBootServices).
    unsafe { w.flush() };
}

/// Đọc `EFI_CONFIGURATION_TABLE` → `(rsdp_pa, dtb_pa)`; **0** nếu firmware không khai.
///
/// Trước `ExitBootServices` mọi vùng firmware được identity-map ⇒ VA = PA. RSDP ưu tiên bảng
/// ACPI 2.0, fallback ACPI 1.0 (firmware cũ); DTB chỉ có trên `aarch64` (KT-414b) nên `x86_64`
/// thường 0 — **không** phải lỗi.
fn config_tables(st: *mut SystemTable) -> (u64, u64) {
    // SAFETY: `st` do firmware truyền, hợp lệ trước ExitBootServices.
    let (ptr, n) = unsafe { ((*st).configuration_table, (*st).number_of_table_entries) };
    if ptr.is_null() || n == 0 {
        return (0, 0);
    }
    // SAFETY: firmware khai `n` phần tử `EFI_CONFIGURATION_TABLE` tại `ptr`.
    let tables = unsafe { core::slice::from_raw_parts(ptr, n) };
    let rsdp = {
        let acpi20 = find_config_table(tables, &ACPI_20_TABLE_GUID);
        if acpi20 != 0 {
            acpi20
        } else {
            find_config_table(tables, &ACPI_10_TABLE_GUID)
        }
    };
    (rsdp, find_config_table(tables, &DTB_TABLE_GUID))
}

/// Dựng, `verify` và đặt bản ghi bàn giao vào `static`; in địa chỉ/kích thước/checksum +
/// **bất biến trang bàn giao** (reserved/copy khi nhảy `e_entry`).
fn install_handoff(
    out: *mut SimpleTextOutput,
    info: &MapInfo,
    st: &MemMapStats,
    rsdp_pa: u64,
    dtb_pa: u64,
    pa: u64,
) {
    let mut rec = UefiHandoffV1::build(st, info, rsdp_pa, dtb_pa);
    rec.seal();
    match rec.verify() {
        Ok(()) => {}
        Err(e) => fail(out, UefiError::MapBadRegion, Some(e)),
    }
    // `pa` là trang reserved (khi nạp kernel) hoặc `static` của ảnh (đường cũ); cả hai ghi được
    // `size_bytes` byte. Không ai đọc đồng thời (single-thread boot).
    // SAFETY: `pa` trỏ tới >= `size_bytes` byte ghi được.
    unsafe { (pa as *mut UefiHandoffV1).write(rec) };
    ulog!(
        out,
        "# uefi: handoff magic=0x{:016x} version={} va=0x{:x} size={} n_ram={} rsdp_pa=0x{:x} dtb_pa=0x{:x} checksum=0x{:08x}",
        rec.magic,
        rec.version,
        pa,
        rec.size_bytes,
        rec.n_ram,
        rec.rsdp_pa,
        rec.dtb_pa,
        rec.checksum
    );
    ulog!(out, "# uefi: handoff verify=ok checksum=ok");
    // **Bất biến trang bàn giao** (D2-260): bản ghi nằm trên trang `reserved` (khi nạp kernel)
    // hoặc trong `static` của ảnh `.efi`. Kernel **phải** giữ `[pa, pa + size_bytes)` reserved
    // hoặc chép bản ghi ra trang riêng **trước** khi cấp phát RAM. In ra để runner đối chiếu.
    ulog!(
        out,
        "# uefi: handoff reserved pa=0x{:x} bytes={} pages={} invariant={}",
        pa,
        rec.size_bytes,
        rec.reserved_pages(pa),
        HANDOFF_RESERVED_INVARIANT
    );
    if CORRUPT {
        // **Ca âm KT-461** — lật đúng **một bit** của trường `checksum` **sau** `verify()` của
        // stub, trước khi nhảy. Stub không tự phát hiện (đây là lỗi cố ý của harness); **kernel**
        // phải fail-closed `bad-checksum` thay vì nhận bản ghi hỏng.
        let off = core::mem::offset_of!(UefiHandoffV1, checksum);
        // SAFETY: `pa` trỏ tới >= `size_bytes` byte; offset checksum nằm trong bản ghi.
        unsafe {
            let cell = (pa as *mut u8).add(off).cast::<u32>();
            let bad = core::ptr::read_unaligned(cell) ^ 1;
            core::ptr::write_unaligned(cell, bad);
        }
        ulog!(
            out,
            "# uefi: handoff corrupt=1 (ca am: lat 1 bit checksum sau verify)"
        );
    }
}

/// **KT-461** — cấp **một trang `EfiReservedMemoryType`** cho bản ghi bàn giao.
///
/// Vì sao reserved chứ không phải `static` của ảnh `.efi`: ảnh nằm trong `EfiLoaderCode/Data`,
/// sau `ExitBootServices` vùng đó được nhả cho kernel ⇒ bản ghi có thể bị ghi đè **trước** lần
/// đọc đầu tiên của kernel. Trang reserved sống sót và hiện trong bảng nhớ bàn giao.
fn alloc_handoff_page(out: *mut SimpleTextOutput, bs: *mut BootServices) -> u64 {
    let mut addr: u64 = 0;
    // SAFETY: `bs` hợp lệ trước EBS; `addr` là ô nhớ cục bộ.
    let status = unsafe {
        ((*bs).allocate_pages)(ALLOCATE_ANY_PAGES, EFI_RESERVED_MEMORY_TYPE, 1, &mut addr)
    };
    if status != EFI_SUCCESS || addr == 0 || addr % 4096 != 0 {
        fail_named(out, "handoff-page", EXIT_FAIL_LOAD);
    }
    ulog!(
        out,
        "# uefi: handoff page pa=0x{:x} pages=1 type=reserved",
        addr
    );
    addr
}

/// **KT-461** — nạp kernel từ ESP và in bằng chứng `# uefi: elf …`; lỗi ⇒ fail-closed.
fn load_kernel(
    out: *mut SimpleTextOutput,
    bs: *mut BootServices,
    image: usize,
) -> vifast_boot_uefi::elf::Image {
    // SAFETY: `bs` còn hiệu lực (trước EBS); `image` do firmware truyền.
    let img = match unsafe { loader::load(bs, image, vifast_boot_uefi::elf::EM_X86_64) } {
        Ok(img) => img,
        Err(e) => fail_named(out, e.name(), EXIT_FAIL_LOAD),
    };
    ulog!(
        out,
        "# uefi: elf path={} machine=x86_64 entry=0x{:x} segments={} load_pa=0x{:x} span=0x{:x}",
        loader::KERNEL_PATH_ASCII,
        img.entry,
        img.n_segments,
        img.load_pa,
        img.span_bytes
    );
    let mut i = 0usize;
    while i < img.n_segments {
        let seg = img.segments[i];
        ulog!(
            out,
            "# uefi: elf seg[{}] paddr=0x{:x} filesz={} memsz={} alloc=loader-code",
            i,
            seg.paddr,
            seg.filesz,
            seg.memsz
        );
        i += 1;
    }
    img
}

/// **KT-461** — đường lỗi **nạp kernel** (mã riêng, không đụng `UefiError` của bảng nhớ).
fn fail_named(out: *mut SimpleTextOutput, name: &str, code: u32) -> ! {
    ulog!(
        out,
        "# uefi: fail-closed err={} detail=- code=0x{:x}",
        name,
        code
    );
    ulog!(
        out,
        "# uefi: kernel=FAIL err={} exitbootservices=not-called",
        name
    );
    ulog!(
        out,
        "# uefi: exit=0x{:x} (QEMU isa-debug-exit ⇒ rc {})",
        code,
        code * 2 + 1
    );
    // SAFETY: cổng debug QEMU vẫn sống; sau đó thoát QEMU (không trả về).
    unsafe {
        debugcon_str("# uefi: fail-closed\n");
        qemu_exit(code)
    }
}

// ---------------------------------------------------------------------------------------------
// **Q-9** — hạ Long Mode → protected mode 32-bit rồi nhảy `_start` của ảnh sản phẩm
// ---------------------------------------------------------------------------------------------
//
// Sau `ExitBootServices` CPU ở **Long Mode** với `CR0.PG = 1`. Ảnh sản phẩm `x86_64` liên kết ở
// `0x0010_0000` với entry `_start` **32-bit** (linker.ld, Multiboot/PVH): nó tự dựng bảng trang,
// bật Long Mode, rồi gọi `kmain`. Vì vậy stub phải trả CPU về **đúng trạng thái** mà `-kernel`
// đưa: protected mode 32-bit, paging **tắt**, `eax = 0`, `ebx = handoff_pa`, CS/D=1.
//
// Chuỗi (đo được trên OVMF 2026):
//   1. `lgdt` GDT tạm 3 entry (null | code32 D=1 | data32) — base 0, limit 4 GiB;
//   2. `jmp m16:64` (far pointer tĩnh) vào **code segment 32-bit** ⇒ **compatibility mode**
//      (LMA vẫn 1, paging vẫn bật; địa chỉ ảnh < 4 GiB nên `EIP` cắt 32 bit là đúng);
//   3. trong 32-bit: nạp `ds/es/ss/fs/gs`, `esp` riêng của stub, **xoá `CR0.PG`** rồi xoá
//      `EFER.LME` (`rdmsr/wrmsr`) ⇒ legacy protected mode;
//   4. `jmp edi` tới `e_entry` của ảnh (`0x0010_0000` + header Multiboot) với `eax = 0`,
//      `ebx = handoff_pa`.
//
// Sau bước 3 mọi địa chỉ là **vật lý**; stub chỉ còn tham chiếu thanh ghi/`RIP`-relative cho tới
// bước 4, không đọc `static` nào nữa.
#[no_mangle]
static mut PM_GDT: [u64; 3] = [
    0,
    // code32: P=1 DPL=0 S=1 type=0xA (exec/read) + D=1 + G=1 (limit 4 GiB, granularity 4 KiB).
    0x00CF_9A00_0000_FFFF,
    // data32: P=1 DPL=0 S=1 type=0x2 (read/write) + D=1 + G=1.
    0x00CF_9200_0000_FFFF,
];
#[no_mangle]
static mut PM_GDTR: [u8; 10] = [0; 10];
/// Con trỏ xa `m16:64` cho `jmp qword ptr [...]`: `offset u64 | selector u16 | pad`.
/// Chỉ `global_asm!` đọc/ghi ô này (rustc không thấy lời ghi nào) nên `dead_code` bị allow.
#[no_mangle]
#[allow(dead_code)]
static mut PM_FAR: [u8; 16] = [0; 16];
/// Stack 16 KiB của bước chuyển (dùng **trước** `_start`, sau khi rời stack UEFI).
static mut PM_STACK: [u8; 16 * 1024] = [0; 16 * 1024];

core::arch::global_asm!(
    ".section .text.uefi_transition, \"ax\"",
    ".globl uefi_enter32",
    // SysV: `edi = entry32`, `esi = handoff32`, `edx = stack_top32`.
    ".code64",
    "uefi_enter32:",
    "cli",
    "cld",
    // 1. Far pointer = địa chỉ **runtime** của nhãn 2f (ảnh < 4 GiB nên `EIP` cắt 32 bit đúng).
    "lea rax, [rip + 2f]",
    "lea rcx, [rip + PM_FAR]",
    "mov qword ptr [rcx], rax",
    "mov word ptr [rcx + 8], 8",
    // 2. GDT tạm + nhảy vào code segment 32-bit (compatibility mode).
    "lea rcx, [rip + PM_GDTR]",
    "lgdt [rcx]",
    "lea rcx, [rip + PM_FAR]",
    "jmp qword ptr [rcx]",
    // 3. 32-bit compatibility: nạp data segment, stack riêng, tắt paging rồi tắt LME.
    ".code32",
    "2:",
    "mov ax, 0x10",
    "mov ds, ax",
    "mov es, ax",
    "mov ss, ax",
    "mov fs, ax",
    "mov gs, ax",
    "mov esp, edx",
    "mov eax, cr0",
    "and eax, 0x7FFFFFFF",
    "mov cr0, eax",
    "mov ecx, 0xC0000080",
    "rdmsr",
    "and eax, 0xFFFFFEFF",
    "wrmsr",
    // 4. Vào `_start` 32-bit: `eax = 0` (không PVH/Multiboot), `ebx = handoff_pa`.
    "xor eax, eax",
    "mov ebx, esi",
    "jmp edi",
);

extern "C" {
    /// **Q-9** — `global_asm!` ở trên; không trả về.
    fn uefi_enter32(entry: u32, handoff: u32, stack_top: u32) -> !;
}

/// **Q-9** — đường lỗi riêng của bước hạ protected mode (in ra **debugcon** vì ConOut đã chết).
fn fail_after_ebs(out: *mut SimpleTextOutput, name: &'static str, code: u32) -> ! {
    ulog!(
        out,
        "# uefi: fail-closed err={} detail=after-ebs code=0x{:x}",
        name,
        code
    );
    // SAFETY: cổng debug QEMU vẫn sống sau EBS; `qemu_exit` không trả về.
    unsafe {
        debugcon_str("# uefi: fail-closed\n");
        qemu_exit(code)
    }
}

/// **Q-9** — hạ Long Mode → protected mode 32-bit và nhảy `_start` ảnh sản phẩm.
///
/// # Safety
/// Chỉ gọi **một lần** sau `ExitBootServices` thành công; `entry`/`handoff_pa` từ ELF + trang
/// bàn giao đã kiểm. Không trả về.
#[cfg(target_arch = "x86_64")]
unsafe fn jump_to_protected_kernel(out: *mut SimpleTextOutput, entry: u64, handoff_pa: u64) -> ! {
    // Mọi địa chỉ phải nằm dưới 4 GiB: GDT/far pointer 32-bit, stack 32-bit, `ebx` 32-bit.
    let gdt = core::ptr::addr_of_mut!(PM_GDT) as usize as u64;
    let stack = core::ptr::addr_of_mut!(PM_STACK) as usize as u64;
    let stack_top = stack + core::mem::size_of::<[u8; 16 * 1024]>() as u64;
    if entry > 0xFFFF_FFFF || handoff_pa > 0xFFFF_FFFF || stack_top > 0xFFFF_FFFF {
        fail_after_ebs(out, "pm-not-32bit", EXIT_PM);
    }
    // GDTR: limit = 3 entry × 8 − 1 = 23; base = địa chỉ runtime của GDT tạm.
    // SAFETY: `PM_GDTR`/`PM_GDT` là static của ảnh; ghi đúng 10 byte descriptor.
    unsafe {
        let p = core::ptr::addr_of_mut!(PM_GDTR).cast::<u8>();
        p.write(23);
        p.add(1).write(0);
        let mut i = 0usize;
        while i < 8 {
            p.add(2 + i).write(((gdt >> (8 * i)) & 0xFF) as u8);
            i += 1;
        }
        debugcon_line(core::format_args!(
            "# uefi: jump entry=0x{:x} handoff_pa=0x{:x} abi=multiboot2-32 mode=protected32 cr0_pg=0",
            entry,
            handoff_pa
        ));
        uefi_enter32(entry as u32, handoff_pa as u32, stack_top as u32)
    }
}

/// Mã thoát riêng cho bước hạ protected mode (`0x24` ⇒ rc 73) — không trùng mã nào ở trên.
const EXIT_PM: u32 = 0x24;

/// **KT-461** — nhảy **`sysv64`** vào `e_entry` của kernel với `rdi = handoff_pa`.
///
/// Sau `ExitBootServices` CPU vẫn ở **Long Mode** với bảng trang identity của firmware; kernel
/// đã được cấp trang đúng `p_paddr` nên `e_entry` gọi được ngay. **Cấm** nhảy `_start` 32-bit
/// của ảnh Multiboot/PVH cũ: nó giả định protected mode + paging TẮT.
///
/// # Safety
/// Chỉ gọi **một lần**, sau `ExitBootServices` thành công, với `entry` lấy từ ELF đã kiểm. Không
/// trả về.
#[cfg(target_arch = "x86_64")]
unsafe fn jump_to_kernel(entry: u64, handoff_pa: u64) -> ! {
    // SAFETY: `entry` là `e_entry` đã kiểm; `rdi` là tham số SysV duy nhất của kernel; `cli` cắt
    // ngắt firmware; `jmp` không trả về.
    unsafe {
        core::arch::asm!(
            "cli",
            "cld",
            "mov rdi, {pa}",
            "jmp rax",
            pa = in(reg) handoff_pa,
            in("rax") entry,
            options(noreturn)
        );
    }
}

/// Đường lỗi duy nhất: in lý do **có tên** + thoát QEMU mã lỗi (KHÔNG gọi `ExitBootServices`).
fn fail(out: *mut SimpleTextOutput, e: UefiError, detail: Option<&'static str>) -> ! {
    let detail = detail.unwrap_or("-");
    ulog!(
        out,
        "# uefi: fail-closed err={} detail={} code=0x{:x}",
        e.name(),
        detail,
        e.exit_val()
    );
    ulog!(
        out,
        "# uefi: memmap=FAIL err={} exitbootservices=not-called",
        e.name()
    );
    ulog!(
        out,
        "# uefi: exit=0x{:x} (QEMU isa-debug-exit ⇒ rc {})",
        e.exit_val(),
        e.exit_val() * 2 + 1
    );
    // SAFETY: cổng debug QEMU vẫn sống; sau đó thoát QEMU (không trả về).
    unsafe {
        debugcon_str("# uefi: fail-closed\n");
        qemu_exit(e.exit_val())
    }
}

fn main_impl(image: usize, st: *mut SystemTable) -> ! {
    // SAFETY: `st` do firmware truyền, hợp lệ trước ExitBootServices.
    let (out, bs, revision, n_tables) = unsafe {
        (
            (*st).con_out,
            (*st).boot_services,
            (*st).hdr.revision,
            (*st).number_of_table_entries,
        )
    };
    ulog!(
        out,
        "# uefi: app=vifast-boot-x86_64 v=1 target=x86_64-unknown-uefi"
    );
    ulog!(
        out,
        "# uefi: firmware rev=0x{:08x} tables={} naive={} fault={}",
        revision,
        n_tables,
        u8::from(NAIVE),
        if FAULT.is_empty() { "none" } else { FAULT }
    );

    // (1b) **KT-461** — nạp kernel từ ESP + cấp **một trang reserved** cho bản ghi bàn giao
    //      **trước** `GetMemoryMap` cuối cùng, để mọi vùng đã cấp (kernel + handoff) đều có mặt
    //      trong bảng nhớ bàn giao. Các ca âm bảng nhớ / `naive` **không** nạp kernel (đường cũ
    //      giữ nguyên từng bước).
    let mut kernel: Option<vifast_boot_uefi::elf::Image> = None;
    let mut handoff_page: Option<u64> = None;
    if FAULT.is_empty() && !NAIVE {
        let img = load_kernel(out, bs, image);
        handoff_page = Some(alloc_handoff_page(out, bs));
        kernel = Some(img);
    }

    // (2) Chụp bảng nhớ.
    let mut info = match get_memory_map(bs, MAP_CAP) {
        Ok(i) => i,
        Err(e) => fail(out, e, None),
    };
    ulog!(
        out,
        "# uefi: memmap=query desc_size={} desc_version={} map_size=0x{:x} key=0x{:x}",
        info.desc_size,
        info.desc_version,
        info.map_size,
        info.map_key
    );

    // Bằng chứng thô: 8 mô tả đầu (loại/trang/thuộc tính) — đối chiếu với firmware thật.
    {
        let p = core::ptr::addr_of_mut!(MAP_BUF) as *const u8;
        let n = info.count().min(8);
        for i in 0..n {
            // SAFETY: `i < count` ⇒ `i*desc_size + 40 <= map_size <= 64 KiB`.
            let d = unsafe {
                core::ptr::read_unaligned(p.add(i * info.desc_size).cast::<MemoryDescriptor>())
            };
            ulog!(
                out,
                "# uefi: d[{}] ty={} phys=0x{:x} pages={} attr=0x{:x}",
                i,
                d.ty,
                d.physical_start,
                d.number_of_pages,
                d.attribute
            );
        }
    }

    // (3) Tiêm lỗi (harness) + kiểm fail-closed.
    if !FAULT.is_empty() {
        // SAFETY: đệm tĩnh 64 KiB; `info` khớp lần GetMemoryMap vừa ghi.
        let ptr = core::ptr::addr_of_mut!(MAP_BUF) as *mut u8;
        let injected = unsafe { memmap::apply_fault(ptr, &mut info, FAULT) };
        ulog!(
            out,
            "# uefi: fault={} injected={} (bang nho bi lam hong co chu dich - ca am)",
            FAULT,
            u8::from(injected)
        );
    }

    let stats: Option<MemMapStats> = if NAIVE {
        // Bản "trước khi vá": bỏ toàn bộ phép kiểm, vẫn thoát dịch vụ boot. Chỉ dùng để chứng
        // minh ca âm là **đỏ** trên bản chưa vá (xem run.sh --selftest).
        ulog!(
            out,
            "# uefi: memmap=ok count={} naive=1 (KHONG kiem - hanh vi truoc khi va)",
            info.count()
        );
        None
    } else {
        // SAFETY: đệm tĩnh 64 KiB; `info` khớp lần GetMemoryMap vừa ghi.
        let ptr = core::ptr::addr_of_mut!(MAP_BUF) as *const u8;
        match unsafe { memmap::validate(ptr, &info) } {
            Ok(s) => {
                print_memmap(out, &info, &s);
                Some(s)
            }
            Err(e) => fail(out, e, None),
        }
    };

    // (4b) `EFI_CONFIGURATION_TABLE` → RSDP/DTB PA (0 nếu firmware không khai) — nguồn để kernel
    // parse ACPI/DTB **sau** khi đã có bảng nhớ, không phải đoán địa chỉ.
    let (rsdp_pa, dtb_pa) = config_tables(st);
    ulog!(
        out,
        "# uefi: cfgtable n={} rsdp_pa=0x{:x} dtb_pa=0x{:x}",
        n_tables,
        rsdp_pa,
        dtb_pa
    );

    // (5) `BootInfo` v1 nguồn `Uefi` (D2-260) + bản ghi bàn giao — chỉ khi bảng nhớ đã kiểm sạch.
    if let Some(s) = stats {
        match vifast_boot_uefi::bootinfo_from_memmap(&s) {
            Ok(bi) => print_bootinfo(out, &bi),
            // Fail-closed theo nguồn: bảng nhớ "hợp lệ theo UEFI" nhưng `BootInfo` từ chối
            // (ví dụ không còn vùng RAM usable nào) ⇒ **không** ExitBootServices.
            Err(e) => fail(
                out,
                UefiError::BootInfo(e.name()),
                if e.detail().is_empty() {
                    None
                } else {
                    Some(e.detail())
                },
            ),
        }
        // Bản ghi nằm trên trang `reserved` khi nạp kernel (sống qua EBS) — đường cũ (không nạp
        // kernel) giữ `static` của ảnh như KT-414.
        let pa = match handoff_page {
            Some(pa) => pa,
            None => core::ptr::addr_of_mut!(HANDOFF) as usize as u64,
        };
        install_handoff(out, &info, &s, rsdp_pa, dtb_pa, pa);
    }

    // (6) Làm mới MapKey rồi ExitBootServices; lặp khi key cũ.
    //
    // **Quan trọng (đo được trên OVMF 2026)**: `ConOut->OutputString` có thể **cấp phát pool**
    // bên trong firmware ⇒ `MapKey` vừa lấy bị vô hiệu. Vì vậy sau `GetMemoryMap` cuối cùng
    // **không được in gì** trước `ExitBootServices` (lần đầu làm task này đã hỏng đúng như vậy:
    // key tăng 0x10 mỗi vòng và EBS trả `EFI_INVALID_PARAMETER` 8/8). Mọi dòng log nằm **trước**
    // lần `GetMemoryMap` của vòng.
    let mut tries = 0u8;
    loop {
        ulog!(
            out,
            "# uefi: exitbootservices=attempt try={} previous_key=0x{:x}",
            tries,
            info.map_key
        );
        // Từ đây tới `ExitBootServices`: KHÔNG in, KHÔNG cấp phát.
        let fresh = match get_memory_map(bs, MAP_CAP) {
            Ok(i) => i,
            Err(e) => fail(out, e, None),
        };
        if fresh.map_size != info.map_size
            || fresh.desc_size != info.desc_size
            || fresh.desc_version != info.desc_version
        {
            let ptr = core::ptr::addr_of_mut!(MAP_BUF) as *const u8;
            if !NAIVE {
                if let Err(e) = unsafe { memmap::validate(ptr, &fresh) } {
                    fail(out, e, Some("memmap-changed-before-exit"));
                }
            }
        }
        // SAFETY: `bs` hợp lệ tới khi ExitBootServices thành công; `image` do firmware truyền.
        let status = unsafe { ((*bs).exit_boot_services)(image, fresh.map_key) };
        if status == EFI_SUCCESS {
            break;
        }
        info = fresh;
        if status == EFI_INVALID_PARAMETER {
            tries += 1;
            if tries < EBS_TRIES {
                continue;
            }
        }
        fail(out, UefiError::ExitBootServices, None);
    }

    // (7) Đã thoát dịch vụ boot: ConOut chết, chỉ còn cổng debug QEMU.
    // SAFETY: cổng debug QEMU; nhánh nhảy kernel không trả về; `qemu_exit` không trả về.
    unsafe {
        debugcon_str("# uefi: exitbootservices=ok\n");
        debugcon_str("# uefi: after-ebs=ok\n");
        match (kernel, handoff_page) {
            (Some(img), Some(pa)) if PRODUCT => {
                // **Q-9 DoD**: ảnh sản phẩm `x86_64` có entry `_start` **32-bit**; hạ Long Mode
                // rồi nhảy với `eax = 0`, `ebx = handoff_pa` (đúng trạng thái `-kernel`).
                jump_to_protected_kernel(out, img.entry, pa)
            }
            (Some(img), Some(pa)) => {
                debugcon_line(core::format_args!(
                    "# uefi: jump entry=0x{:x} handoff_pa=0x{:x} abi=sysv64 mode=long64",
                    img.entry,
                    pa
                ));
                // **KT-461 DoD**: nhảy `e_entry` 64-bit (SysV: `rdi = handoff_pa`), KHÔNG nhảy
                // `_start` 32-bit của ảnh Multiboot/PVH.
                jump_to_kernel(img.entry, pa)
            }
            _ => qemu_exit(EXIT_OK),
        }
    }
}

/// Entry của ảnh UEFI (`efi_main`): firmware gọi với `ImageHandle` + `SystemTable`.
#[no_mangle]
pub extern "efiapi" fn efi_main(image: usize, st: *mut SystemTable) -> usize {
    main_impl(image, st)
}
