// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-826`** (`DM-13`, Chặng U2) — `/spin.elf`: tiến trình U-mode **sống vô hạn** để
//! `test/boot/spawn.sh` chứng minh `spawn` nhiều con đồng thời + `ps` thấy con sống + `kill <pid>`
//! dừng **đúng** con.
//!
//! # Vì sao cần một chương trình riêng
//!
//! `hello.elf`/`u1a.elf` thoát trong vài lượt `turn` nên không cửa sổ nào để `ps` thấy nó "đang
//! sống" hay để `kill` có đích. `/spin.elf` in **một** dòng `# spin: up` rồi lặp `Yield` (một
//! syscall đã có — `spec/abi.toml`, 0 ABI mới): mỗi lượt `turn` của kernel nó nhường CPU ngay,
//! không giữ budget, không chặn, không thoát — chỉ `kill <pid>` của shell (kernel gọi
//! `Machine::exit(tcb, 137)`) mới kết liễu nó.
//!
//! Không `unsafe`, không cấp phát, không `asm!`; chỉ ba syscall đã có (`DebugPutStr` qua `put`,
//! `Yield` qua `syscall7(SYS_YIELD)`, `Exit` cho panic). 0 hằng địa chỉ/ô cap hardcode.

#![no_std]
#![no_main]

extern crate vifast_user_abi;

use vifast_user_abi::{exit, init_ipc_buffer, put, syscall7, SYS_YIELD};

#[no_mangle]
pub extern "C" fn _start() -> ! {
    init_ipc_buffer();
    put(b"# spin: up\n");
    loop {
        // `Yield` (syscall 8): nhường lượt cho kernel/vòng chính — tiến trình **vẫn sống**
        // (`Ready`), đúng trạng thái `ps` phải thấy và `kill` phải dừng được.
        let _ = syscall7(SYS_YIELD, 0, 0, 0, 0, 0, 0);
    }
}

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo<'_>) -> ! {
    // Panic U-mode là lỗi không phục hồi; thoát mã 99 để runner đỏ có tên.
    exit(99)
}
