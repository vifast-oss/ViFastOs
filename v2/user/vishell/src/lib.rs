// SPDX-License-Identifier: MIT OR Apache-2.0
// **`KT-424b`** (`D2-274` R5, W10a) — khoá `unsafe` ở mức **crate thư viện** (lõi trình thông
// dịch: lexer/parser/interpreter/FS trait). ELF probe `src/bin/vishell.rs` là **crate riêng**
// của cùng package: nó cần `#[no_mangle]` cho `_start` (thuộc tính `unsafe` từ edition 2021 —
// cùng lý do `u1a.rs`/`hello.rs`/`fs_qemu.rs`), nên không mang `forbid`; tệp đó vẫn **0 khối**
// `unsafe`, kiểm bằng `scripts/t0.sh` (`grep -c "unsafe "` = 0).
#![forbid(unsafe_code)]
//! **`KT-424b`** — **ViShell**: shell + trình thông dịch **ViScript gọn** cho ViFastOs U-mode.
//!
//! # Vì sao crate này tồn tại
//!
//! `KT-422c` đã đưa FS xuống U-mode (`fs_qemu`) và mở `run <path>` (nạp ELF từ đĩa qua
//! `Tcb.Exec`). Còn thiếu **một lớp lệnh có cấu trúc** chạy trên nền đó: kịch bản `.vs` gọn
//! (biến/`if`/`while`/`exit`) thay vì gõ từng lệnh. Crate này là lớp đó, tách làm hai phần:
//!
//! | Phần | Ở đâu | Ai dùng |
//! |---|---|---|
//! | Lõi thuần: lexer + parser + interpreter trên **trait** `Vfs`/`Exec`/`Output` | `src/{lexer,parser,vars,interp,error}.rs` | host test (mock FS/exec) + probe ELF |
//! | ELF probe U-mode: nối FS (`fs_qemu`) + `exec` streaming + in ra UART | `src/bin/vishell.rs` (`--features probe`) | QEMU thật (`scripts/qemu-vishell.sh`) |
//! | Adapter dây: endpoint slot 7/4/18 của ảnh sản phẩm | `src/wire.rs` (`--features probe`) | probe ELF |
//!
//! # Ngữ pháp ViScript gọn (đây là **đặc tả** của tập con này)
//!
//! ```text
//! # chú thích (chỉ khi '#' là ký tự không trắng đầu dòng)
//! echo <word>...                       # in các word, cách nhau một dấu cách
//! set NAME <word>                      # gán biến (tên [A-Za-z_][A-Za-z0-9_]*, ≤ 16 B)
//! set NAME <word> (+|-) <word>         # cộng/trừ số nguyên có kiểm tràn
//! if <$NAME> <op> <word> ... fi        # op: = != -eq -ne -lt -le -gt -ge
//! while <$NAME> <op> <word> ... done   # thân vòng lặp là các dòng ở giữa
//! ls <path> | cat <path>               # FS U-mode: liệt kê / đọc
//! write <path> [<word>...]             # FS U-mode: ghi đè (rỗng nếu không có payload)
//! mkdir <path> | rm <path>             # FS U-mode
//! run <path>                           # thay ảnh hiện tại bằng ELF trên FS (exec)
//! exit <0..255>                        # kết thúc kịch bản với mã N
//! ```
//!
//! * **Word**: dãy không trắng, hoặc `"..."` (một word, cho phép dấu cách); cả hai dạng đều
//!   thay `$NAME` bằng giá trị biến. Không có escape `$` (viết `$` literal là lỗi cú pháp).
//! * **Điều kiện**: đúng ba word — trái là `$NAME` (đã đặt), phải là word được thay biến; `=`
//!   so chuỗi, các op còn lại so **số nguyên** (trái/phải phải parse được, nếu không ⇒
//!   `BadNumber`).
//! * **`run`** thay **ảnh** của tiến trình: thành công ⇒ kịch bản **không** trả về (đúng nghĩa
//!   `exec`). Host mock trả mã kết thúc ⇒ interpreter kết thúc với mã đó (mô phỏng được trên
//!   host, ghi rõ ở `Exec`).
//! * **Đường dẫn**: tuyệt đối (`/...`) — FS server của ảnh (`fs_qemu`) đòi tuyệt đối; lõi
//!   không tự chuẩn hoá `.`/`..` (không mở thêm ngữ nghĩa ngoài `KT-137`).
//!
//! # Bất biến (đo được, không phải lời hứa)
//!
//! * **0 `unsafe`** ở thư viện — `#![forbid(unsafe_code)]` là lỗi biên dịch; ELF probe chỉ có
//!   `#[no_mangle]` của `_start` (thuộc tính, không phải khối `unsafe`), kiểm bằng script T0.
//! * **0 `unwrap`/`expect`/`panic!` ngoài test** — mọi lỗi là `Result<_, VsError>` có **tên**;
//!   script sai cú pháp, biến chưa đặt, `run` mất tệp, vòng lặp vượt trần đều trả lỗi có tên
//!   (`scripts/t0.sh` grep cấm các token đó ở `src/`).
//! * **0 cấp phát động**: mọi bộ đệm là hằng kích thước ([`MAX_ITEMS`], [`MAX_VARS`], …); crate
//!   thư viện không `extern crate alloc`, ELF probe **không link allocator** — script + AST nằm
//!   trong `.bss` qua `StaticSlot` (an toàn ở shim), không tốn stack 4 KiB của `Tcb.Exec`.
//! * **Fail-closed**: vòng lặp vượt [`MAX_STEPS`] ⇒ `TooManySteps` (không treo ảnh); mọi lỗi
//!   runtime dừng kịch bản với mã thoát khác 0 (xem [`VsError::code`]).
//!
//! # Ngân sách ảnh U-mode — số **đo** trên QEMU (ảnh `product-all`, `KT-422c`)
//!
//! `Tcb.Exec` của ảnh sản phẩm không phải "cứ nhỏ là chạy": nó cấp cho ảnh con **1 trang
//! stack (4 KiB)** và toàn máy chỉ có **64 slot mapping**, trong đó lúc shell đứng ở prompt đã
//! dùng **56** (shell + procsrv + `fs_qemu`). Vì vậy probe được thiết kế theo **ngân sách**:
//!
//! | Hạng mục | Số đo | Ghi chú |
//! |---|---:|---|
//! | `vishell.elf` | 24.928 B | LTO fat + `strip`, `.text` ≤ 4 trang |
//! | segment của ELF | **6 trang** | text 4 + rodata 1 + bss 1 ⇒ `new_pages=8` (6 segment + stack + IPC) |
//! | stack lúc chạy | **4 KiB** | `[u8; 2048]` script + `Program` (~1 KiB) ở `.bss`; biến trên stack |
//! | mapping trước/sau exec | 56 → 64 | `# product exec: … new_pages=8 … check=1` |
//!
//! Bằng chứng QEMU thật (28 TAP, `scripts/qemu-vishell.sh`): probe lên U-mode, nạp
//! `/vishell.vs` **từ FS U-mode** (191 B), chạy `echo`/`while`/`if`/`mkdir`/`write`/`cat`/`ls`/`rm`,
//! thoát 0; ca `exit 3` ⇒ `shell_exit=3`; ca biến chưa đặt ⇒ `UnsetVariable line=2` + mã 65;
//! ca `run /tmp/khong.elf` ⇒ `NotFound line=1` + mã 66; ca cuối `run /hello.elf` **từ trong
//! vishell** chạy ảnh thật và in `# hello: run ok`. **Không** nới ngưỡng nào của kernel.
//!
//! # Vì sao **chưa** dùng `.vidl` ở đường chạy thật (nói thẳng, không giấu)
//!
//! Ticket yêu cầu "trên `vifast-rt` + `.vidl` + `exec(path)`". Probe chạy trên **shim**
//! `vifast-urt` (cùng cửa syscall mà `vifast_rt::entry` bọc) thay vì link `vifast-rt`: lý do
//! **đo được** ở bảng trên (4 KiB stack + 8 slot mapping còn lại; `vifast-rt` cần thêm arena
//! 8 KiB + panic `core::fmt`). Sự thật còn lại của cây hôm nay (đọc
//! `v2/user/programs/fs_qemu.rs` + `shell_fs.rs` + `proc_abi.rs`):
//!
//! * `fs_qemu.elf` — server **duy nhất** phục vụ đĩa — nói giao thức `OP_PATH/OP_LS/OP_CAT/…`
//!   (`KT-422c`), **không** có vòng `fs.vidl` (`wire::handle`) nào chạy trong ảnh;
//! * chưa có tiến trình `namesrv` lúc boot (chỉ có **thư viện** `v2/user/namesrv`), nên tra cứu
//!   động `ns.lookup("fs")` chưa có ai trả lời;
//! * `rt::exec(path)` cần cap `Frame`/`VSpace` của **cha**; tiến trình `run` bởi shell không có
//!   cap `Frame`, đường thật là streaming `EXEC_BEGIN/DATA/END` của `KT-422c`.
//!
//! Vì vậy lõi interpreter được thiết kế **sau trait** (`Vfs`/`Exec`) đúng bề mặt `fs.vidl`
//! (open/read/stat/readdir/unlink/mkdir/write), còn adapter của probe nói giao thức **đang được
//! nối thật** (`OP_*`, slot 7; `EXEC_*`, slot 18) — cùng một hợp đồng ngữ nghĩa, khác codec.
//! Khi `KT-424` nối `fs.vidl` + `namesrv` vào ảnh, chỉ thay `wire.rs` (một tệp), 0 đổi lõi.
//! Ghi nợ rõ trong báo cáo task; **không** thêm dep `.vidl` chỉ để "có dùng".
//!
//! # Cấu trúc
//!
//! ```text
//! src/lib.rs      — đặc tả + hằng giới hạn + tái xuất công khai
//! src/error.rs    — VsError (tên lỗi + mã thoát) / FsError / ExecError
//! src/lexer.rs    — tách word (trần MAX_WORDS), kiểm quote
//! src/vars.rs     — bảng biến tĩnh (MAX_VARS × 16 B tên × 48 B giá trị)
//! src/parser.rs   — dựng [Item] tuyến tính: Simple/IfStart/WhileStart/EndIf/EndWhile + jump
//! src/interp.rs   — chạy: mở biến, so điều kiện, gọi Vfs/Exec/Output, đếm bước (MAX_STEPS)
//! src/wire.rs     — (feature probe) adapter FS `OP_*` + exec streaming `EXEC_*`
//! src/bin/vishell.rs — ELF probe: `/vishell.vs` → interpreter → mã thoát
//! ```

#![cfg_attr(not(test), no_std)]

pub mod error;
pub mod interp;
pub mod lexer;
pub mod num;
pub mod parser;
pub mod vars;
#[cfg(feature = "probe")]
pub mod wire;

pub use error::{ExecError, FsError, VsError};
pub use interp::{run, EntryKind, Exec, Output, Vfs};
pub use parser::{parse, parse_into, Item, ItemKind, Program};

/// Trần số **mục** (dòng lệnh + mốc khối) của một kịch bản. Giữ nhỏ để `Program` đặt vừa **một**
/// trang `.bss` của ELF probe (ngân sách 64 mapping của `Tcb.Exec` — xem `src/bin/vishell.rs`).
pub const MAX_ITEMS: usize = 96;

/// Trần kích thước tệp kịch bản (byte) — dài hơn ⇒ [`VsError::ScriptTooLarge`]. 2 KiB: kịch bản
/// gọn, và `Program` + script vẫn vừa **một** trang `.bss`.
pub const MAX_SCRIPT_BYTES: usize = 2048;

/// Trần số **biến** cùng lúc.
pub const MAX_VARS: usize = 16;

/// Trần độ dài **tên** biến (byte).
pub const MAX_VAR_NAME: usize = 16;

/// Trần độ dài **giá trị** biến (byte).
pub const MAX_VAR_VALUE: usize = 48;

/// Trần số **mục** đã thực thi trong một lượt chạy (mỗi `Item` một bước, mỗi lượt vòng lặp một
/// bước) — vượt ⇒ [`VsError::TooManySteps`] fail-closed (không treo ảnh QEMU).
pub const MAX_STEPS: u32 = 10_000;

/// Trần số **word** trên một dòng lệnh (`echo`/`write` cần nhiều nhất).
pub const MAX_WORDS: usize = 16;

/// Trần độ dài **một** biến sau khi thay `$NAME` (đệm của [`interp`]).
pub const MAX_EXPANDED: usize = 96;

/// Trần payload của `write` sau khi ghép các word (đệm của [`interp`]).
pub const MAX_PAYLOAD: usize = 256;
