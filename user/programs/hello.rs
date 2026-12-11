// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-342** — chương trình U-mode `/hello.elf` nhỏ nhất của **ảnh sản phẩm** riscv64.
//!
//! Vì sao cần: tiêu chí 3 của `KT-342` đòi **`exec` chạy một tệp rồi thoát sạch** trên **một**
//! boot sản phẩm (`run /hello.elf`). Chương trình này là ảnh **đích** của lần `exec` ấy: nó in
//! dấu chuẩn `RUN OK` (chuỗi mà v1 in, xem `spec/v1-parity.toml` mục `run`) + một dòng evidence
//! riêng `# hello: run ok`, rồi `Exit(0)` — để kernel thấy `shell_exit=0` và halt sạch.
//!
//! **`Q-4`** — argv/argc **không** đổi ABI: `a0` của ảnh mới (`entry_arg`, một `u64` trong
//! `Tcb.Exec`) là **con trỏ** tới khối argv trong trang IPC buffer của chính ảnh:
//!
//! ```text
//! a0 ─► +0x000 : argc (u64)
//!       +0x008 : argv[0] (u64 = VA chuỗi) … argv[argc-1]
//!       +…     : chuỗi NUL của từng token
//! ```
//!
//! Ảnh in một dòng evidence `# hello: argv n=<argc>` + `<chữ cái>=<giá trị>` cho từng đối số
//! (`a=`/`b=`/…), đúng dạng `runfs /hello.elf a b` ⇒ `# hello: argv n=2 a=a b=b`.
//!
//! Không `unsafe`, không `asm!`, không cấp phát: chỉ ba syscall đã có (`init_ipc_buffer`,
//! `DebugPutStr`, `Exit`) + `peek_u64` (hàm **an toàn** của shim cho bộ nhớ đã map của chính
//! tiến trình). `a0 = 0` ⇔ kernel không dựng khối (đường `exec` khác, vd. `Tcb.Exec` gọi thẳng
//! với `entry_arg = 0`) ⇒ in `n=0`, không đọc bộ nhớ lạ.

#![no_std]
#![no_main]

extern crate vifast_user_abi;

use vifast_user_abi::{exit, init_ipc_buffer, peek_u64, put};

/// Trần đối số đọc/In ra — **cùng** hằng với khối argv (`ARGV_MAX_ARGS` của kernel/shell).
const ARGV_MAX_ARGS: usize = 8;

#[no_mangle]
pub extern "C" fn _start(arg: u64) -> ! {
    init_ipc_buffer();
    // Chuỗi `RUN OK` là kỳ vọng của parity v1 (`spec/v1-parity.toml` mục `run`) — in nguyên.
    put(b"RUN OK\n");
    // Dòng evidence của KT-342: **ảnh đích của `exec`** đã chạy **thật** trong VSpace mới.
    put(b"# hello: run ok\n");
    print_argv(arg);
    exit(0)
}

/// In `# hello: argv n=<argc> a=<argv[0]> b=<argv[1]> …` từ khối argv tại `a0`.
///
/// Đọc bằng `peek_u64` (safe API của shim); mọi truy cập nằm trong **một** trang đã map của
/// chính tiến trình (trang IPC buffer) nên không cần `unsafe` và không thể chạm VA lạ nếu khối
/// do kernel dựng đúng hợp đồng. `argc` bị chặn ở [`ARGV_MAX_ARGS`] (fail-closed: khối hỏng
/// không làm ảnh treo).
fn print_argv(base: u64) {
    if base == 0 {
        put(b"# hello: argv n=0\n");
        return;
    }
    let mut argc = peek_u64(base) as usize;
    if argc > ARGV_MAX_ARGS {
        argc = ARGV_MAX_ARGS;
    }
    put(b"# hello: argv n=");
    put_u64_local(argc as u64);
    let mut index = 0usize;
    while index < argc {
        let string_va = peek_u64(base + 8 + (index as u64) * 8);
        put(b" ");
        // `a`..`h` cho đối số 0..7 (dạng evidence cố định: `a=a b=b`).
        put(&[b'a' + index as u8]);
        put(b"=");
        put_cstr(string_va);
        index += 1;
    }
    put(b"\n");
}

/// In chuỗi `NUL`-kết thúc tại `va` — tối đa `MAX_CHARS` để một khối hỏng không in vô hạn.
///
/// Đọc theo **word 8 B căn lề** rồi dịch bit: RISC-V không cho load `u64` lệch địa chỉ, còn chuỗi
/// trong khối argv bắt đầu ở offset bất kỳ (`argc` + bảng con trỏ + tiền tố token trước đó).
fn put_cstr(va: u64) {
    const MAX_CHARS: u64 = 0x20;
    let mut offset = 0u64;
    while offset < MAX_CHARS {
        let address = va + offset;
        let word = peek_u64(address & !7);
        let byte = ((word >> ((address & 7) * 8)) & 0xff) as u8;
        if byte == 0 {
            return;
        }
        put(&[byte]);
        offset += 1;
    }
}

/// In số thập phân **không cấp phát** (shim không có `put_u64` công khai trong tập `--extern`
/// của ảnh này — cùng khuôn các chương trình test khác).
fn put_u64_local(mut value: u64) {
    let mut digits = [0u8; 20];
    let mut count = 0usize;
    if value == 0 {
        put(b"0");
        return;
    }
    while value > 0 {
        digits[count] = b'0' + (value % 10) as u8;
        value /= 10;
        count += 1;
    }
    while count > 0 {
        count -= 1;
        put(&[digits[count]]);
    }
}

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo<'_>) -> ! {
    // `panic` trong chương trình U-mode ⇒ mã thoát khác 0 (kernel coi là shell_exit != 0 ⇒ đỏ).
    exit(99)
}
