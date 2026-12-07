// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-424b`** — **ELF probe** `vishell.elf`: shell U-mode chạy kịch bản ViScript gọn từ
//! `/vishell.vs` trên FS U-mode (`fs_qemu`, `KT-422c`), qua shim ABI `vifast-urt`.
//!
//! # Cách được nạp (không nhúng vào ảnh kernel)
//!
//! Runner `scripts/qemu-vishell.sh` build ELF này bằng `scripts/build-probe.sh`, seed lên đĩa
//! bằng `vifast-fsutil`, rồi boot ảnh sản phẩm và gõ `run /vishell.elf` ở prompt shell. Kernel
//! `Tcb.Exec` thay ảnh shell bằng probe; **CSpace giữ nguyên** nên probe thừa hưởng endpoint FS
//! slot 7 + reply slot 4 + exec slot 18 (xem `src/wire.rs`). Đây là đường `exec(path)` thật của
//! `KT-422c`, không mở ABI và không sửa `v2/kernel/**`.
//!
//! # Vì sao tệp này **không** dùng `vifast-rt` (nói thẳng, có số đo)
//!
//! Ngân sách của `Tcb.Exec` trên ảnh `product-all` (đo từ QEMU, `KT-424b`):
//!
//! * **mapping**: 64 toàn cục; lúc shell đứng ở prompt đã dùng **56** ⇒ con chỉ còn **8**
//!   (`stack 1 + IPC 1 + segment ≤ 6` trang);
//! * **stack** của ảnh con: **1 trang (4 KiB)** — `proc_exec::run` gọi
//!   `exec_bytes_with_stack(..., 1)`.
//!
//! `vifast-rt` mang theo `#[global_allocator]` (arena 8 KiB = 2 trang `.bss`) + panic handler
//! dùng `core::fmt` (~6 KiB `.text`) ⇒ cần thêm ~3,5 trang ⇒ `Load(NotEnoughMemory)` (đã đo với
//! biến thể 33 KiB: `# product exec: … err=3` rồi `# shell: run err=3`). Vì vậy probe dùng
//! **thẳng shim an toàn** `vifast_user_abi` — cùng cửa syscall mà `vifast_rt::entry` bọc — và
//! một panic handler 1 dòng. Lõi `vifast-vishell` vẫn **runtime-agnostic**; báo cáo task ghi rõ
//! sai lệch này.
//!
//! # Bẫy thứ hai: header IPC buffer (đã đo, đã sửa)
//!
//! `init_ipc_buffer()` của shim ghi magic + receive window **toàn 0**; kernel từ chối window có
//! hai CPTR trùng nhau (`InvalidArgument` 5) **trước khi** chạm hàng đợi, nên mọi `NBSend` trả 5
//! dù endpoint còn sống (triệu chứng: `# vishell: loi FsError`). Probe gọi thêm
//! [`init_window`] để bind window `[7, 4, 11, 12]` (4 ô **khác nhau**, đúng cách `fs_qemu`
//! làm). `shell`/`procsrv` không gặp vì `_start` của chúng không gọi `init_ipc_buffer`.
//!
//! Probe cũng **không** dùng stack cho dữ liệu lớn: script + AST nằm trong `.bss` qua
//! [`StaticSlot`] (4 KiB stack không đủ cho `[u8; 2048] + Program`). ELF đo được: **24.928 B**,
//! **6 trang segment** (text 4 + rodata 1 + bss 1) ⇒ `new_pages=8` khi exec — vừa đúng 64 slot
//! mapping (`# product exec: path=/vishell.elf … new_pages=8 … check=1`).
//!
//! # Vì sao không `#![forbid(unsafe_code)]` ở tệp **chương trình**
//!
//! `#[no_mangle]` cho `_start` là thuộc tính `unsafe` từ edition 2021 (cùng lý do `u1a.rs`,
//! `hello.rs`, `fs_qemu.rs`); `forbid` ở crate lib đã khoá toàn bộ logic. Tệp này **0 khối
//! `unsafe`** (`scripts/t0.sh` kiểm).
//!
//! # Đầu ra (evidence cho runner — ổn định)
//!
//! ```text
//! # vishell: up impl=probe
//! # vishell: script path=/vishell.vs bytes=<n>
//! … dòng do kịch bản in (echo / ls / cat / write / mkdir / rm) …
//! # vishell: exit code=<n>
//! ```
//!
//! Lỗi: `# vishell: loi <TênLỗi> line=<n>` rồi `Exit(mã lỗi)` (bảng mã ở `src/error.rs`).

#![no_std]
#![no_main]

extern crate vifast_user_abi;
extern crate vifast_vishell;

use vifast_user_abi::static_slot::StaticSlot;
use vifast_user_abi::{exit, init_ipc_buffer, put};
use vifast_vishell::error::VsError;
use vifast_vishell::num::write_i64;
use vifast_vishell::parser::Program;
use vifast_vishell::wire::{init_window, load_file, Console, ExecWire, FsWire};
use vifast_vishell::{parse_into, run};

/// Đường dẫn kịch bản cố định — probe không nhận tham số (`run` của shell chỉ mang path, kernel
/// không truyền argv). Runner seed đúng tệp này lên đĩa.
const SCRIPT_PATH: &[u8] = b"/vishell.vs";

/// Trần kịch bản = `MAX_SCRIPT_BYTES` của lõi.
const SCRIPT_MAX: usize = vifast_vishell::MAX_SCRIPT_BYTES;

/// Đệm script trong `.bss` (4 KiB stack của `exec` con **không** đủ).
static SCRIPT: StaticSlot<[u8; SCRIPT_MAX]> = StaticSlot::new([0u8; SCRIPT_MAX]);
/// AST trong `.bss` — `Program` ~1 KiB, cùng lý do trên.
static PROGRAM: StaticSlot<Program> = StaticSlot::new(Program::EMPTY);

#[no_mangle]
pub extern "C" fn _start() -> ! {
    // Thứ tự của `vifast_rt::entry`: IPC buffer trước syscall IPC đầu tiên; thêm window hợp lệ
    // (xem `wire::init_window` — thiếu bước này kernel trả `InvalidArgument` cho mọi `NBSend`).
    init_ipc_buffer();
    init_window();
    rt_main()
}

/// `main` của probe: nạp `/vishell.vs` → parse → chạy → in mã thoát.
fn rt_main() -> ! {
    put(b"# vishell: up impl=probe\n");

    let script = SCRIPT.get_mut();
    let mut fs = FsWire;
    let length = match load_file(&mut fs, SCRIPT_PATH, &mut script[..]) {
        Ok(length) => length,
        Err(error) => fail(&error.as_vs(0)),
    };
    put(b"# vishell: script path=");
    put(SCRIPT_PATH);
    put(b" bytes=");
    put_number(length as u64);
    put(b"\n");

    let program = PROGRAM.get_mut();
    if let Err(error) = parse_into(&script[..length], program) {
        fail(&error);
    }

    let mut exec = ExecWire;
    let mut console = Console;
    match run(program, &script[..length], &mut fs, &mut exec, &mut console) {
        Ok(code) => {
            put(b"# vishell: exit code=");
            put_number(u64::from(code));
            put(b"\n");
            exit(u64::from(code))
        }
        Err(error) => fail(&error),
    }
}

/// In lỗi **có tên** + dòng rồi thoát với mã của bảng `VsError::code` (không PANIC, không treo).
fn fail(error: &VsError) -> ! {
    put(b"# vishell: loi ");
    put(error.name().as_bytes());
    if let Some(line) = error.line() {
        put(b" line=");
        put_number(u64::from(line));
    }
    put(b"\n");
    exit(u64::from(error.code()))
}

/// Panic handler fail-closed: mã thoát 99, **không** `core::fmt`, không treo (4 KiB stack).
#[panic_handler]
fn panic(_info: &core::panic::PanicInfo<'_>) -> ! {
    put(b"# vishell: panic\n");
    exit(99)
}

/// In số thập phân qua `num::write_i64` (không cấp phát).
fn put_number(value: u64) {
    let mut buffer = [0u8; 24];
    let length = write_i64(value as i64, &mut buffer);
    put(&buffer[..length]);
}
