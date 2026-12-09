// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-461** — entry **64-bit Long Mode** của kernel khi `boot/uefi-x86_64` nhảy `e_entry`.
//!
//! # Hợp đồng với boot stub
//!
//! Sau `ExitBootServices`, CPU đang ở **Long Mode** (`CR0.PG = 1`, `EFER.LME = 1`) với bảng
//! trang identity của firmware. Stub đã cấp trang cho mọi `PT_LOAD` **đúng `p_paddr`** (ảnh liên
//! kết ở `0x0040_0000`) và đặt bản ghi `UefiHandoffV1` trên trang `EfiReservedMemoryType`. Nó
//! nhảy `sysv64` vào [`_uefi_entry`] với **`rdi = handoff_pa`**.
//!
//! # Đường chạy
//!
//! ```text
//!   _uefi_entry (asm): cli → cld → rsp = UEFI_KSTACK top → call uefi_kmain(rdi)
//!     → uefi_kmain: COM1 115200 8N1 → đọc + kiểm UefiHandoffV1 qua offset hằng số
//!     → BootInfo nguồn Uefi + validate() (D2-260)
//!     → in "# uefi kernel: source=uefi n_ram=… rsdp=0x… ok=1" + bằng chứng Long Mode
//!     → thoát QEMU qua isa-debug-exit (0x11 = XANH; 0x22 = fail-closed)
//! ```
//!
//! **Không** đụng `_start` 32-bit của đường `-kernel`: sau EBS mọi giả định protected mode +
//! paging tắt của ảnh Multiboot/PVH đều sai. Đây là lý do bin/entry/linker script **riêng**.
//!
//! # Vì sao **không** `unsafe` trong bin này
//!
//! Luật R5 (D2-17) chỉ cho `unsafe` trong `kernel/vifast-plat-*` và `boot/`. Bin này chỉ dùng
//! `global_asm!` (macro **không** cần `unsafe`), còn đọc bộ nhớ vật lý đi qua
//! [`vifast_plat_x86_64::uefi_handoff`] (dùng `asm::read_u8` an toàn của crate plat). `global_asm!`
//! và `#[no_mangle]` là "unsafe attribute" theo lint mới của rustc nên **không** đặt
//! `#![forbid(unsafe_code)]` ở đây (cùng lựa chọn với `src/main.rs`); không có một khối `unsafe`
//! nào trong tệp.

use core::arch::global_asm;
use core::fmt::{self, Write};

use vifast_plat_x86_64::asm;
use vifast_plat_x86_64::control::{EFER_LME, MSR_IA32_EFER};
use vifast_plat_x86_64::serial;
use vifast_plat_x86_64::uefi_handoff;

/// Mã thoát QEMU **xanh**: kernel đã kiểm bản ghi + đang ở Long Mode (⇒ rc 35).
pub const EXIT_KERNEL_OK: u32 = 0x11;
/// Mã thoát QEMU **fail-closed**: bản ghi hỏng (đặc biệt `bad-checksum`) hoặc không Long Mode
/// (⇒ rc 69).
pub const EXIT_KERNEL_FAIL: u32 = 0x22;

/// Cổng `isa-debug-exit` của QEMU (`run.sh` dùng mặc định `iobase=0x501`).
const QEMU_EXIT_PORT: u16 = 0x501;
/// Bit `CR0.PG` (paging bật — điều kiện bắt buộc của Long Mode).
const CR0_PG: u64 = 1 << 31;

/// Kích thước stack kernel của ảnh UEFI (đủ cho `core::fmt` + parse bản ghi; không đệ quy).
const STACK_BYTES: usize = 64 * 1024;

/// Stack 16-byte-aligned trong `.bss` — nằm trong `PT_LOAD` nên boot stub cấp trang + zero.
/// Trường `0` chỉ được **asm** đọc (địa chỉ `UEFI_KSTACK` + `STACK_BYTES`), rustc không thấy.
#[repr(align(16))]
#[allow(dead_code)]
struct Stack([u8; STACK_BYTES]);

/// Symbol `UEFI_KSTACK` do `_uefi_entry` nạp vào `rsp` (đỉnh = `UEFI_KSTACK + STACK_BYTES`).
#[no_mangle]
static mut UEFI_KSTACK: Stack = Stack([0; STACK_BYTES]);

// Entry 64-bit **duy nhất** của ảnh. `rdi` do boot stub đặt = `handoff_pa`; `call` giữ nguyên
// tham số SysV (rdi) nên Rust fn nhận đúng. Stack riêng của kernel được nạp **trước** mọi lời
// gọi Rust — không dùng stack của firmware (vùng có thể bị nhả sau EBS).
global_asm!(
    ".section .text.entry, \"ax\"",
    ".globl _uefi_entry",
    ".type _uefi_entry, @function",
    "_uefi_entry:",
    "cli",
    "cld",
    // Đỉnh stack = UEFI_KSTACK + STACK_BYTES (16-byte aligned nhờ `repr(align(16))`).
    "lea rsp, [rip + UEFI_KSTACK + {stack_bytes}]",
    "xor ebp, ebp",
    // uefi_kmain(rdi = handoff_pa) — SysV AMD64: tham số 1 ở rdi.
    "call uefi_kmain",
    // Không bao giờ trả về; nếu có thì dừng an toàn (runner có watchdog).
    "1:",
    "cli",
    "hlt",
    "jmp 1b",
    ".size _uefi_entry, . - _uefi_entry",
    stack_bytes = const STACK_BYTES,
);

/// Ghi một byte ra COM1 (sau khi [`serial_init`] đã cấu hình).
struct SerialOut;

impl Write for SerialOut {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for &b in s.as_bytes() {
            asm::com1_write_byte(b);
        }
        Ok(())
    }
}

/// Khởi tạo COM1 115200 8N1 bằng **cùng** chuỗi `serial::init_sequence` của ảnh `-kernel`.
fn serial_init() {
    let divisor = serial::divisor(serial::BAUD_115200).unwrap_or(serial::DIVISOR_FALLBACK);
    for step in serial::init_sequence(divisor) {
        asm::outb(serial::COM1_BASE + step.offset, step.value);
    }
}

/// Thoát QEMU qua `isa-debug-exit`; nếu QEMU không thoát thì `hlt` (runner có watchdog).
fn exit_qemu(code: u32) -> ! {
    asm::outl(QEMU_EXIT_PORT, code);
    asm::halt(1)
}

/// Đường **fail-closed** duy nhất: in mã lỗi **có tên** rồi thoát mã [`EXIT_KERNEL_FAIL`].
fn fail(out: &mut SerialOut, name: &str) -> ! {
    let _ = writeln!(out, "# uefi kernel: fail-closed err={name} ok=0");
    exit_qemu(EXIT_KERNEL_FAIL)
}

/// Entry Rust của kernel UEFI: `rdi = handoff_pa` (SysV ABI), không trả về.
///
/// 1. Khởi tạo COM1 (không dùng được `ConOut` của firmware sau `ExitBootServices`);
/// 2. đọc + kiểm bản ghi `UefiHandoffV1` **fail-closed có tên** (`bad-checksum` là ca âm được
///    `run.sh` kiểm);
/// 3. dựng `BootInfo` nguồn `Uefi` + `validate()` (D2-260);
/// 4. in dòng DoD `# uefi kernel: source=uefi n_ram=… rsdp=0x… ok=1` + bằng chứng Long Mode;
/// 5. thoát QEMU mã xanh.
#[no_mangle]
pub extern "C" fn uefi_kmain(handoff_pa: u64) -> ! {
    serial_init();
    let mut out = SerialOut;
    // Bằng chứng **Long Mode** đọc từ thanh ghi, không tin lời gọi: `CR0.PG` + `EFER.LME`.
    let cr0 = asm::read_cr0();
    let efer = asm::read_msr(MSR_IA32_EFER);
    let pg = cr0 & CR0_PG != 0;
    let lme = efer & EFER_LME != 0;
    let long = pg && lme;
    let _ = writeln!(
        out,
        "# uefi kernel: entry=sysv64 handoff_pa=0x{handoff_pa:x} cr0=0x{cr0:016x} efer=0x{efer:016x} pg={} lme={} long={}",
        pg as u8,
        lme as u8,
        long as u8
    );
    // **Kiểm bản ghi** — mọi lỗi (kể cả `bad-checksum`) dừng ngay, không chạy tiếp.
    let handoff = match uefi_handoff::read(handoff_pa) {
        Ok(h) => h,
        Err(e) => fail(&mut out, e.name()),
    };
    // Lớp thứ hai: `BootInfo` nguồn `Uefi` phải `validate()` được (fail-closed theo nguồn).
    let info = match handoff.bootinfo() {
        Ok(bi) => bi,
        Err(e) => fail(&mut out, e.name()),
    };
    if !long {
        // Không thể xảy ra khi stub làm đúng; nếu xảy ra thì **không** được coi là nhảy thành
        // công (ca âm có răng cho chính phép kiểm Long Mode).
        fail(&mut out, "not-long-mode");
    }
    let _ = writeln!(
        out,
        "# uefi kernel: source=uefi n_ram={} rsdp=0x{:x} ok=1",
        handoff.n_ram, handoff.rsdp_pa
    );
    let _ = writeln!(
        out,
        "# uefi kernel: bootinfo arch=x86_64 source=uefi n_harts={} boot_hart={} ram_bytes=0x{:x} dtb_pa=0x{:x}",
        info.n_harts,
        info.boot_hart,
        info.usable_ram_bytes(),
        handoff.dtb_pa
    );
    exit_qemu(EXIT_KERNEL_OK)
}

/// `#[panic_handler]` — in `PANIC` (nếu COM1 đã cấu hình) rồi treo có chủ đích (runner ĐỎ).
#[panic_handler]
fn panic(_info: &core::panic::PanicInfo<'_>) -> ! {
    for &b in b"PANIC: uefi kernel\n" {
        asm::com1_write_byte(b);
    }
    asm::halt(1)
}
