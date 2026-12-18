// SPDX-License-Identifier: MIT OR Apache-2.0
//! KT-65 — **shell tối thiểu** chạy U-mode (Rust, ELF riêng nạp như `init`).
//!
//! **KT-73**: đọc **byte thật** từ kênh UART → ring của KT-69. Kernel nhận **ngắt RX của UART**,
//! đẩy byte vào ring (`vifast_ring`, slot 24 B do `vifast_virtio::conchan` mã hoá) và map Frame
//! đó vào VSpace này tại `VA_CON_RING = 0x4300_0000`; shell `Ring::recv` từng slot, ghép dòng theo
//! `\n` rồi chạy lệnh. **Không** còn message `LINE` do kernel cắm sẵn — shell đọc đúng đường
//! IRQ → RBR → ring → U-mode (đóng nợ "shell chưa UART IRQ" từ K3.5).
//!
//! Lệnh thật:
//! - `help`  — in trợ giúp (do **shell** in, không phải kernel).
//! - `echo <text>` — in đúng phần text.
//! - `ps`    — gửi `PS_REQ`, nhận bảng TCB **do kernel đọc từ `Machine`** rồi tự định dạng/in.
//! - `wait <pid>` / `kill <pid>` — gọi **giao thức procsrv** (`NBSend(proc_ep)` + `NBRecv(reply_ep)`),
//!   in mã trả về. Không phải syscall mới.
//! - **KT-77c** (chỉ khi build ELF này với `--cfg shell_fs`, tức ảnh `product-fs`):
//!   `ls`, `cat <path>`, `write <path> <text>` — **dịch vụ FS của kernel**
//!   (`fs` (slot 7), `FS_REQ`/`FS_REPLY`, bố cục MR ở `src/proc_fs.rs`). Cùng hai syscall đã có
//!   (`NBSend`/`NBRecv`), **không** mở ABI. `write` tự `fsync` (journal + `flush` thiết bị) nên
//!   dữ liệu qua reboot; chờ reply có **hạn** (`FS_REPLY_BUDGET` lượt) để ảnh **không** FS/không
//!   đĩa **không treo** — in `fs khong san sang` rồi trả prompt.
//! - **KT-114** (cùng nhánh `#[cfg(shell_fs)]`, ảnh `product-fs`): `time`, `uptime`, `sync`,
//!   `stat <path>` — **không** mở ABI mới: `time`/`uptime` gọi `ClockRead` (11) đã có,
//!   `sync`/`stat` dùng `OP_SYNC`/`OP_STAT` của dịch vụ FS đã có. Ảnh test (không FS) giữ **6**
//!   lệnh ⇒ kỳ vọng `# shell: help cmds=6` của harness không đổi.
//! - **KT-137** (cùng nhánh `#[cfg(shell_fs)]`): `cd [path]` + `pwd` — shell giữ **thư mục hiện
//!   tại** trong buffer cố định ([`Cwd`]) và **tự chuẩn hoá từ vựng** đường dẫn (`.`/`..`/`//`)
//!   trước khi gửi `OP_PATH`; mọi lệnh có tham số đường dẫn (`ls`/`cat`/`write`/`truncate`/`stat`)
//!   nhận **đường tương đối** so với thư mục hiện tại. **Không** đổi ngữ nghĩa FS, không đổi giao
//!   thức FS server, không mở ABI: `vifast-fs` vốn từ chối `.`/`..` và đòi đường tuyệt đối.
//! - `exit`  — `Exit(0)`.
//!
//! Vòng lặp polling + `Yield`: kernel là scheduler tuần tự của pha demo (không có scheduler
//! U-mode trong core; xem `docs/k35-procsrv.md` §2).
// **`KT-841a`** — `not(test)`: ảnh giữ nguyên `no_std`/`no_main`; build test host
// (`cargo test --bin shell --cfg shell_termsrv`) cần `std` của harness. Không `#[cfg(test)]`
// nào lọt vào ảnh (đúng khuôn `vifast-urt`/`vifast-rt`).
#![cfg_attr(not(test), no_std)]
#![cfg_attr(not(test), no_main)]

#[path = "../../kernel/vifast-plat-common/src/ns_layout.rs"]
mod ns_layout;
use ns_layout::ep;
extern crate vifast_ring;
extern crate vifast_user_abi;
extern crate vifast_virtio;
use vifast_ring::{Mem, Ring, ERR_EMPTY};
/// **`KT-740` M3** — nhánh `shell_termsrv` định nghĩa `fn put` riêng (đi qua `term.vidl`);
/// ảnh Mission (`product-all`) **không** bật cfg ⇒ import shim như cũ (0 đổi byte).
#[cfg(not(shell_termsrv))]
use vifast_user_abi::put;
#[cfg(any(shell_fs, shell_termsrv))]
use vifast_user_abi::IPC_BUFFER_VA;
/// **`KT-726`** (`D2-362`) — `Call` (0) trên cap `PowerControl` để `shutdown`/`reboot`. Chỉ nhánh
/// `shell_fs` (ảnh sản phẩm) dùng ⇒ ảnh test `help cmds=6` không đổi.
#[cfg(shell_fs)]
use vifast_user_abi::SYS_CALL;
/// **KT-114**: `ClockRead` (11) — chỉ nhánh `shell_fs` dùng (`time`/`uptime`/`date`); ảnh test
/// không import để không sinh cảnh báo "unused import". **Q-5** thêm `IPC_BUFFER_VA`: trang
/// IPC buffer (VA cố định) mang epoch wall-clock lúc boot ở `USER_BOOT_OFFSET` — loader kernel
/// ghi, shell đọc trực tiếp, **không** syscall mới. **`KT-740` M3**: nhánh `shell_termsrv`
/// (`product-general`) dùng cùng VA làm vùng `text` của `term.vidl` (offset 128) ⇒ import cả
/// hai nhánh.
#[cfg(shell_fs)]
use vifast_user_abi::SYS_CLOCK_READ;
use vifast_user_abi::{
    atomic_load_acquire, atomic_load_relaxed, atomic_store_relaxed, atomic_store_release, exit,
    syscall7, SYS_NB_RECV, SYS_NB_SEND, SYS_YIELD,
};
/// **`KT-740` M3** — client `term.vidl` của shell (chỉ ảnh bật `--cfg shell_termsrv`, do
/// `build.rs` cấp khi feature `term-srv` = `product-general`).
#[cfg(shell_termsrv)]
extern crate vifast_idl;
use vifast_virtio::conchan;

/// **KT-343** — nhóm lệnh FS/lịch sử tách khỏi tệp này (R1); chỉ ảnh sản phẩm có FS.
#[cfg(shell_fs)]
mod shell_cmds;
#[cfg(shell_fs)]
use shell_cmds::*;

/// **KT-401** — tách cơ học tệp nóng `shell.rs` (< 950 dòng): nhánh FS.
#[cfg(shell_fs)]
mod shell_fs;
#[cfg(shell_fs)]
use shell_fs::fs_dispatch;

/// **KT-741** — forwarder `#fs…` tới `fsbridge` (ô gốc 58); chỉ ảnh bật `fs-bridge`.
#[cfg(shell_fsbridge)]
mod shell_fsbridge;
#[cfg(shell_fsbridge)]
use shell_fsbridge::fsbridge_dispatch;

// Cspace dùng chung của ảnh demo (kernel dựng; xem `proc_demo.rs`).
/// **`KT-422c`** — endpoint request của **FS server U-mode** (`fs_qemu`) trong cspace gốc: slot 7
/// (bố cục cspace từ `KT-77b`). **Không** còn là hằng endpoint legacy: `fs` (slot 7) đã rời bảng kernel ↔
/// userland (`check-boot-abi.py`, `SVC_NAMES 11→10`); endpoint do `proc_fs_srv` **copy** sang cnode
/// của server, shell vẫn `NBSend` đúng **object** đó ở slot 7. Đề xuất `KT-424b`: tra cứu
/// `namesrv("fs")` thay cho hằng slot (khi vishell lên).
#[cfg(shell_fs)]
/// **KT-342**: endpoint `run <path>` → kernel-mediated `exec` (khớp `proc_abi::ep::EXEC_U64`).
#[cfg(shell_exec)]
/// **`KT-422c`** — ba label của đường `run`: shell đọc ELF **qua FS U-mode** rồi chuyển từng khối
/// 24 B; kernel chỉ ghép + `Tcb.Exec` (nguyên tử). Cùng bố cục `OP_CAT`, không mở ABI.
#[cfg(shell_exec)]
const EXEC_BEGIN: u64 = 0x622;
#[cfg(shell_exec)]
const EXEC_DATA: u64 = 0x623;
#[cfg(shell_exec)]
const EXEC_END: u64 = 0x624;
/// **`Q-4`** — đối số của ảnh sắp `exec` (nội bộ ảnh; **không** đổi ABI):
/// `MR0 = argc (8 bit thấp) | (n ≤ 24 << 8)`, `MR1..MR3` = `n` byte chuỗi đã chuẩn hoá
/// (`NUL` giữa các token). Gửi ngay sau `EXEC_BEGIN`, trước `EXEC_END`; kernel dựng khối
/// `{argc, ptr[argc], chuỗi}` trong trang IPC buffer của ảnh mới và nạp `a0` = địa chỉ khối.
#[cfg(shell_exec)]
const EXEC_ARGS: u64 = 0x625;
/// **`Q-12`** (`KT-731`) — `SPAWN_BEGIN`: mở lượt **`spawn`** trên **cùng** endpoint `ep::EXEC`
/// (cùng bố cục dây `MR0 = size`, `MR1/MR2` = đường dẫn) — nhãn **nội bộ ảnh**, không phải ABI.
#[cfg(shell_exec)]
const SPAWN_BEGIN: u64 = 0x626;
/// **`Q-12`** — reply của kernel cho `spawn`: `MR0 = err`, `MR1 = pid`. **Luôn** có (khác
/// `EXEC_REPLY`) vì ảnh shell **không** bị thay.
#[cfg(shell_exec)]
const SPAWN_REPLY: u64 = 0x627;
/// Hạn chờ `SPAWN_REPLY` (số lượt `Yield`) — kernel chỉ nạp ELF + dựng TCB/SC trong **một** lượt
/// `poll`/`run`, phần còn lại là độ trễ `rx_window` (2 ms) của vòng chạy ⇒ 2.000 lượt là dư.
#[cfg(all(shell_fs, shell_exec))]
const SPAWN_REPLY_BUDGET: u32 = 2_000;
/// Trần đối số phía shell — **cùng** hằng với `proc_exec::ARGV_MAX_ARGS`/`ARGV_MAX_BYTES`
/// (một nguồn: `docs/guides/k1c-exec-mapping-budget.md`). Vượt trần ⇒ shell **từ chối** in
/// `# shell: <verb> args qua dai` (không cắt im lặng, không exec ảnh thiếu đối số).
#[cfg(shell_exec)]
const ARGV_MAX_ARGS: usize = 8;
#[cfg(shell_exec)]
const ARGV_MAX_BYTES: usize = 0x40;
/// Label reply lỗi `exec` kernel → shell (thành công thì ảnh shell **bị thay**, không có reply).
#[cfg(shell_exec)]
const EXEC_REPLY: u64 = 0x621;
/// Hạn chờ reply lỗi `exec` (số lượt `Yield`).
#[cfg(shell_exec)]
const EXEC_REPLY_BUDGET: u32 = 20_000;
/// Label/giao thức FS — khớp `proc_abi::FS_REQ`/`FS_REPLY` và `OP_*`/`ST_*`.
#[cfg(shell_fs)]
const FS_REQ: u64 = 0x612;
#[cfg(shell_fs)]
const FS_REPLY: u64 = 0x613;
#[cfg(shell_fs)]
const OP_PATH: u64 = 0x10;
#[cfg(shell_fs)]
const OP_LS: u64 = 0x11;
#[cfg(shell_fs)]
const OP_CAT: u64 = 0x12;
#[cfg(shell_fs)]
const OP_WRITE: u64 = 0x13;
#[cfg(shell_fs)]
const OP_TRUNC: u64 = 0x14;
/// **KT-114**: `OP_STAT` — `[ST_OK | kind<<8, size, ino, 0]` (khớp `proc_abi::OP_STAT`).
#[cfg(shell_fs)]
const OP_STAT: u64 = 0x15;
#[cfg(shell_fs)]
const OP_SYNC: u64 = 0x16;
#[cfg(shell_fs)]
const ST_OK: u64 = 0;
#[cfg(shell_fs)]
const ST_END: u64 = 1;
/// **KT-123**: dịch vụ FS không sẵn sàng (khớp `proc_abi::ST_NOFS`).
#[cfg(shell_fs)]
const ST_NOFS: u64 = 3;
/// Số byte tên/dữ liệu mỗi request/reply (3 MR word).
#[cfg(shell_fs)]
const FS_BYTES: usize = 24;
/// Hạn chờ một reply FS (số lượt `Yield`) — ảnh **không** FS/không đĩa ⇒ trả prompt, không treo.
#[cfg(shell_fs)]
const FS_REPLY_BUDGET: u32 = 20_000;
/// **`KT-422c`** — `kind` của tệp thường trên dây FS (`stat`): cùng `INODE_FILE` của FS v4.
#[cfg(all(shell_exec, shell_fs))]
const KIND_FILE: u64 = 1;
/// **`KT-422c`** — trần ảnh `run` phía **người dùng** (tệp lớn hơn bị từ chối **trước** khi gửi,
/// `err=7`, không để kernel cắt im lặng).
///
/// **`KT-441`** (`D2-310`): nâng 40 KiB → **64 KiB** = **ngưỡng công bố**. Kernel dùng buffer
/// `.bss` **63 KiB** (`proc_exec::MAX_ELF_BYTES`, tránh đúng biên 64 KiB) ⇒ tệp trong
/// `(63, 64] KiB` lọt qua kiểm tra này, được gửi `EXEC_BEGIN` rồi **kernel** từ chối
/// `TooLarge`(3) — shell dừng ngay sau reply sớm (`EXEC_EARLY_BUDGET`), đây là ca âm của
/// `exec-budget.sh`. Tệp > 64 KiB vẫn bị shell chặn tại đây.
#[cfg(shell_exec)]
const MAX_RUN_BYTES: u64 = 64 * 1024;
/// **`KT-441`** — hạn dò reply **sớm** ngay sau `EXEC_BEGIN` (số lượt `Yield`): kernel từ chối
/// tệp vượt buffer **trước** khi nhận dữ liệu, nên shell dừng trước khi chuyển cả tệp vô ích.
/// Lượt `run` thành công thì kernel **không** reply ⇒ hết hạn, chuyển ảnh bình thường (8 lượt
/// `Yield` là dư: sau **một** `Yield` kernel đã `poll` endpoint `ep::EXEC`).
#[cfg(shell_exec)]
const EXEC_EARLY_BUDGET: u32 = 8;

/// VA ring UART → shell (kernel map; khớp `vifast_plat_riscv64::uart_console::VA_CON_RING`).
const VA_CON_RING: u64 = 0x4300_0000;
/// **Q-5** — offset trong trang **IPC buffer** của `u64` epoch wall-clock lúc boot (giây, UTC):
/// kernel loader ghi sau khi zero trang (`vifast_plat_riscv64::rtc::USER_BOOT_OFFSET`), shell
/// đọc trực tiếp — **0 syscall mới**. Vùng `[640, 648)` nằm sau `configure` (608 + 32) và không
/// thuộc vùng ABI đã đóng băng (`D2-242`: chỉ `extra_caps` đóng băng). `0` = kernel không có RTC.
#[cfg(shell_fs)]
const USER_BOOT_OFFSET: u64 = 640;
/// **`KT-474c`** (`D2-327`) — ô cap `Notification` do rig shell cấp (`proc_abi::SHELL_NTFN_SLOT`,
/// chỉ ảnh `profile-general`): kernel `notification_signal` khi UART RX đẩy byte vào ring.
#[cfg(shell_uart_ntfn)]
const NTFN_SLOT: u64 = 44;
/// `Recv` trên `Notification` không kèm cap `Reply` (`vifast_user_abi::REPLY_NONE`).
#[cfg(shell_uart_ntfn)]
const REPLY_NONE: u64 = u64::MAX;
/// Cỡ dòng tối đa shell nhận — **KT-77c** nâng 32 → 64 để `write <path> <text>` của FS vừa một
/// dòng (đường dẫn ≤ 24 B + payload; `MAX_PATH` của kernel là 48 B, shell gửi từng khối 24 B).
#[cfg(shell_fs)]
const MAX_LINE: usize = 64;
#[cfg(not(shell_fs))]
const MAX_LINE: usize = 32;
/// Số lệnh shell biết (in trong `help`) — **một** chỗ để `cmds=` không lệch với danh sách.
/// **KT-77c** chỉ thêm ba lệnh FS vào ELF build với `--cfg shell_fs` (ảnh `product-fs`); ảnh test
/// và ảnh ca âm "shell nhưng không FS" giữ **6** ⇒ kỳ vọng `# shell: help cmds=6` của harness
/// (`proc_demo.rs`, `v2/test/boot/ktest.sh`) **không** phải sửa.
/// **KT-114** thêm bốn lệnh nữa (`time`/`uptime`/`sync`/`stat`) **cũng chỉ** trong nhánh
/// `shell_fs` ⇒ ảnh sản phẩm **9 → 13**, ảnh test vẫn **6**.
/// **KT-137** thêm `cd`/`pwd` (cùng nhánh) ⇒ ảnh sản phẩm **15 → 17**, ảnh test vẫn **6**.
/// **KT-342** thêm `run` (`shell_exec`) — **chỉ** trong ELF ảnh sản phẩm bật feature tương ứng;
/// ảnh test/ca âm giữ nguyên 6/17. **`KT-421c`** — `ping`/`shell_net` **đã xoá** cùng driver
/// `virtio-net` của kernel (client `socket.vidl` thật thuộc `KT-424b`).
///
/// **KT-343** thêm 8 lệnh chỉ có trong nhánh `shell_fs` (`mkdir`/`rm`/`mv`/`ln`/`fsck` +
/// `uname`/`history`/`!!`) và 2 bí danh exec (`runfs`/`exec`, cùng `shell_exec` với `run`) ⇒
/// ảnh sản phẩm đầy đủ **29**; ảnh test/không FS giữ nguyên **6** (kỳ vọng harness không đổi).
/// **Q-5** thêm `date` (cùng nhánh `shell_fs`) ⇒ `CMDS` nền **28 → 29**; ảnh có `shell_exec`
/// **31 → 32**. Ảnh test/không FS vẫn **6** nên kỳ vọng `help cmds=6` không đổi.
/// **`Q-3b`** thêm `nc` **chỉ** khi có **cả** `shell_fs` + `shell_exec` (ảnh `product-all`/
/// `product-general` — cùng tổ hợp có `netsrv` sống + endpoint `net`): **32 → 33**. Ảnh
/// `product-fs`/`product-exec` riêng và ảnh test giữ nguyên số cũ.
/// **`KT-726`** (`D2-362`) — thêm `shutdown`/`reboot` **chỉ** nhánh `shell_fs` ⇒ ảnh sản phẩm
/// nền **29 → 31** (rồi cộng như cũ theo `shell_exec`/`nc`); ảnh test/không FS vẫn **6** nên
/// kỳ vọng `# shell: help cmds=6` của `ktest.sh`/`run-x86_64.sh`/`run-aarch64.sh` không đổi.
/// **`KT-844b`** thêm `listen` **chỉ** khi có **cả** `shell_fs` + `shell_exec` (cùng tổ hợp
/// `nc`/`spawn` — ảnh `product-general`): hệ số `all(shell_fs, shell_exec)` **2 → 3**.
#[cfg(shell_fs)]
const CMDS: u64 = 31 + 3 * cfg!(shell_exec) as u64 + 3 * cfg!(all(shell_fs, shell_exec)) as u64;
#[cfg(not(shell_fs))]
const CMDS: u64 = 6 + 3 * cfg!(shell_exec) as u64;

/// Adapter [`Mem`] trên VA user (cùng shim `ring_common` của KT-69).
struct Shm {
    base: u64,
}

impl Mem for Shm {
    fn load(&self, offset: usize) -> u64 {
        atomic_load_relaxed(self.base + offset as u64)
    }
    fn store(&self, offset: usize, value: u64) {
        atomic_store_relaxed(self.base + offset as u64, value);
    }
    fn acquire(&self, offset: usize) -> u64 {
        atomic_load_acquire(self.base + offset as u64)
    }
    fn store_rel(&self, offset: usize, value: u64) {
        atomic_store_release(self.base + offset as u64, value);
    }
}

const PS_REQ: u64 = 0x602;
const PS_REPLY: u64 = 0x603;
const WAIT_REQ: u64 = 0x604;
const KILL_REQ: u64 = 0x605;
const REPLY_WAIT: u64 = 0x606;
const REPLY_KILL: u64 = 0x607;
const EV_HELP: u64 = 0x507;
const EV_ECHO: u64 = 0x506;
const EV_PS: u64 = 0x505;

const INFO_LEN_SHIFT: u64 = 28;

/// In hex (không `unsafe`, không `alloc`) — để evidence in từ **hằng**, không viết tay chuỗi.
fn put_hex(mut value: u64) {
    let digits = b"0123456789abcdef";
    let mut buf = [0u8; 16];
    let mut i = buf.len();
    if value == 0 {
        i -= 1;
        buf[i] = b'0';
    }
    while value > 0 {
        i -= 1;
        buf[i] = digits[(value & 0xf) as usize];
        value >>= 4;
    }
    put(&buf[i..]);
}

fn put_u64(mut value: u64) {
    let mut buf = [0u8; 20];
    let mut i = buf.len();
    if value == 0 {
        i -= 1;
        buf[i] = b'0';
    }
    while value > 0 {
        i -= 1;
        buf[i] = b'0' + (value % 10) as u8;
        value /= 10;
    }
    put(&buf[i..]);
}

/// **Q-5** — in số `value` đúng `width` chữ số (đệm `0` bên trái). `width <= 4` (năm/tháng/ngày/
/// giờ/phút/giây của lịch UTC); giá trị vượt `width` chữ số bị in đủ (không cắt) — epoch thật
/// của QEMU nằm trong `1970..=9999`.
#[cfg(shell_fs)]
fn put_pad(value: u64, width: usize) {
    let width = width.min(4);
    let limit = 10u64.pow(width as u32);
    if value >= limit {
        // Ngoài `width` chữ số (không xảy ra với epoch QEMU): in đủ số, không cắt.
        put_u64(value);
        return;
    }
    let mut buf = [b'0'; 4];
    let mut rest = value;
    let mut i = width;
    while i > 0 {
        i -= 1;
        buf[i] = b'0' + (rest % 10) as u8;
        rest /= 10;
    }
    put(&buf[..width]);
}

/// **Q-5** — đổi `epoch` (giây Unix UTC) thành `(năm, tháng, ngày, giờ, phút, giây)` **thuần**
/// số nguyên: thuật toán `civil_from_days` của Howard Hinnant (nghịch đảo `days_from_civil`),
/// không crate ngoài, không dấu phẩy động. Chỉ dùng cho epoch ≥ 1970 (mọi boot QEMU).
#[cfg(shell_fs)]
fn utc_parts(epoch: u64) -> (u64, u64, u64, u64, u64, u64) {
    let days = epoch / 86_400;
    let rem = epoch % 86_400;
    let hour = rem / 3_600;
    let minute = (rem % 3_600) / 60;
    let second = rem % 60;
    // `z` (ngày kể từ 0000-03-01) luôn dương với epoch ≥ 1970 ⇒ phép chia lấy sàn của Rust
    // (với số dương) đúng như công thức gốc.
    let z = days as i64 + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097; // [0, 146096]
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365; // [0, 399]
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let day = doy - (153 * mp + 2) / 5 + 1; // [1, 31]
    let month = mp + if mp < 10 { 3 } else { -9 }; // [1, 12]
    let year = y + if month <= 2 { 1 } else { 0 };
    (year as u64, month as u64, day as u64, hour, minute, second)
}

/// **Q-5** — in `YYYY-MM-DDTHH:MM:SSZ` (UTC) từ epoch giây.
#[cfg(shell_fs)]
fn put_utc(epoch: u64) {
    let (year, month, day, hour, minute, second) = utc_parts(epoch);
    put_pad(year, 4);
    put(b"-");
    put_pad(month, 2);
    put(b"-");
    put_pad(day, 2);
    put(b"T");
    put_pad(hour, 2);
    put(b":");
    put_pad(minute, 2);
    put(b":");
    put_pad(second, 2);
    put(b"Z");
}

/// **Q-5** — `date`: **epoch wall-clock lúc boot** (kernel ghi vào trang IPC buffer, đọc trực
/// tiếp ở `IPC_BUFFER_VA + USER_BOOT_OFFSET`) **+** `ClockRead` (11) đơn điệu — **0 syscall
/// mới**, không sửa core (`D2-49(h)` vẫn giữ: core không đọc wall clock). In
/// `# shell: date epoch=<s> utc=YYYY-MM-DDTHH:MM:SSZ`; không có RTC (giá trị 0) ⇒
/// `# shell: date err=18 name=NotSupported` (fail-closed, không đoán epoch).
#[cfg(shell_fs)]
fn cmd_date() {
    let epoch_boot = atomic_load_relaxed(IPC_BUFFER_VA + USER_BOOT_OFFSET);
    if epoch_boot == 0 {
        // `spec/abi.toml` `[error]` 18 = NotSupported — cùng mã kernel in ở dòng `# rtc: none`.
        put(b"# shell: date err=18 name=NotSupported\n");
        return;
    }
    // Façade `syscall7` trả `[error, value, info, MR0..MR3]` ⇒ ns ở `[1]` (error 0) — cùng nguồn
    // `time`/`uptime`; giá trị là `rdtime` kể từ lần boot máy (đơn điệu, không wall clock).
    let r = syscall7(SYS_CLOCK_READ, 0, 0, 0, 0, 0, 0);
    let epoch = epoch_boot + r[1] / 1_000_000_000;
    put(b"# shell: date epoch=");
    put_u64(epoch);
    put(b" utc=");
    put_utc(epoch);
    put(b"\n");
}

fn yield_cpu() {
    // Ghi chú: syscall 8 không tham số; trong pha đa nhiệm kernel dùng làm điểm nhường CPU.

    let _ = syscall7(SYS_YIELD, 0, 0, 0, 0, 0, 0);
}

fn send(ep: u64, label: u64, mr: [u64; 4]) {
    let words = if mr[3] != 0 {
        4
    } else if mr[2] != 0 {
        3
    } else if mr[1] != 0 {
        2
    } else if mr[0] != 0 {
        1
    } else {
        0
    };
    let info = label | (words << INFO_LEN_SHIFT);
    // Ghi chú: syscall 2 với cap Endpoint trong cspace của chính tiến trình.

    let _ = syscall7(SYS_NB_SEND, ep, info, mr[0], mr[1], mr[2], mr[3]);
}

fn recv(ep: u64) -> (u64, u64, [u64; 4]) {
    // Ghi chú: syscall 4 với cap Endpoint; kernel trả info a2 + MR a3..a6.
    let r = syscall7(SYS_NB_RECV, ep, 0, 0, 0, 0, 0);
    (r[0], r[2], [r[3], r[4], r[5], r[6]])
}

fn starts_with(line: &[u8], prefix: &[u8]) -> bool {
    line.len() >= prefix.len() && &line[..prefix.len()] == prefix
}

fn parse_u64(bytes: &[u8]) -> Option<u64> {
    if bytes.is_empty() {
        return None;
    }
    let mut value = 0u64;
    for &b in bytes {
        if !b.is_ascii_digit() {
            return None;
        }
        value = value.checked_mul(10)?.checked_add(u64::from(b - b'0'))?;
    }
    Some(value)
}

fn state_name(code: u64) -> &'static [u8] {
    match code {
        0 => b"Inactive",
        1 => b"Ready",
        2 => b"Running",
        3 => b"BlockedOnSend",
        4 => b"BlockedOnRecv",
        5 => b"BlockedOnReply",
        6 => b"BlockedOnNotification",
        7 => b"BlockedOnAddress",
        8 => b"Sleeping",
        9 => b"Stopping",
        10 => b"Dead",
        _ => b"Unknown",
    }
}

/// Chờ **một** reply có đúng `want` label; `Busy`/message khác ⇒ `Yield` rồi thử lại.
fn wait_reply(want: u64) -> (u64, [u64; 4]) {
    loop {
        let (err, info, mr) = recv(ep::REPLY_U64);
        if err == 0 && info & 0xFFFFF == want {
            return (info & 0xFFFFF, mr);
        }
        yield_cpu();
    }
}

/// `jobs` — **KT-125**: đếm tiến trình theo trạng thái từ **cùng** reply `PS_REQ` mà `ps` dùng
/// (không thêm đường kernel). In `ready=`, `running=`, `blocked=`, `other=`.
#[cfg(shell_fs)]
fn cmd_jobs() {
    send(ep::PS_U64, PS_REQ, [0, 0, 0, 0]);
    let (_, mr) = wait_reply(PS_REPLY);
    let mut ready = 0u64;
    let mut running = 0u64;
    let mut blocked = 0u64;
    let mut other = 0u64;
    for word in mr {
        for half in 0..2 {
            let entry = if half == 0 { word & 0xFFFF } else { word >> 16 };
            if entry == 0 {
                continue;
            }
            // Cùng cách giải mã **bốn bit** trạng thái như `cmd_ps` (KT-105).
            match (entry >> 1) & 0x0F {
                1 => ready += 1,
                2 => running += 1,
                3..=7 => blocked += 1,
                _ => other += 1,
            }
        }
    }
    put(b"# shell: jobs ready=");
    put_u64(ready);
    put(b" running=");
    put_u64(running);
    put(b" blocked=");
    put_u64(blocked);
    put(b" other=");
    put_u64(other);
    put(b"\n");
}

// ---------------------------------------------------------------------------------------------
// **`KT-739f`** (`D2-371` G1) — shell phát **khung `Snapshot`** của `ps` trên **cùng** dòng console.
//
// Vì sao ở đây: console U-mode chỉ có **một** ring đọc và shell là người đọc duy nhất, nên shell
// cũng là chỗ tự nhiên phát khung ra; như vậy G1 có dữ liệu **có cấu trúc** từ ảnh thật mà
// **0 dòng kernel**, 0 tiến trình mới, 0 endpoint mới, 0 `spec/` đổi.
//
// Luật kênh: khung = `0x00 ++ COBS(payload) ++ 0x00`; text thường **không** chứa `0x00` nên hai
// loại dữ liệu đi chung kênh mà không phá nhau (bridge ở host tách đúng luật đó).
//
// Khuôn payload chép **đúng** `lib/vifast-ui-proto/src/msg.rs` (uv = LEB128, iv = zigzag,
// `opt_*` = một byte hiện diện rồi giá trị) nhưng viết tay để **không** kéo thêm crate/dep vào
// ảnh. Lệch khuôn là host giải không được — bài kiểm bridge bắt ngay, không âm thầm.
// ---------------------------------------------------------------------------------------------

/// Trần payload một khung `Snapshot` của `ps` (8 tiến trình × ~48 B + header) `[TK]`.
const PS_FRAME_RAW: usize = 448;
/// Trần khung trên dây: COBS phình tối đa `len/254 + 2`, cộng byte mở/đóng `[TK]`.
const PS_FRAME_WIRE: usize = PS_FRAME_RAW + PS_FRAME_RAW / 254 + 4;

/// Ghi LEB128 (không dấu) vào `out`, `false` nếu tràn.
fn uv_put(out: &mut [u8], pos: &mut usize, mut v: u64) -> bool {
    loop {
        let b = (v & 0x7F) as u8;
        v >>= 7;
        if *pos >= out.len() {
            return false;
        }
        if v == 0 {
            out[*pos] = b;
            *pos += 1;
            return true;
        }
        out[*pos] = b | 0x80;
        *pos += 1;
    }
}

fn raw_put(out: &mut [u8], pos: &mut usize, bytes: &[u8]) -> bool {
    if *pos + bytes.len() > out.len() {
        return false;
    }
    out[*pos..*pos + bytes.len()].copy_from_slice(bytes);
    *pos += bytes.len();
    true
}

/// Chuỗi có độ dài (khuôn `Writer::str`).
fn str_put(out: &mut [u8], pos: &mut usize, s: &[u8]) -> bool {
    uv_put(out, pos, s.len() as u64) && raw_put(out, pos, s)
}

/// Số **thập phân** (khác LEB128 — dùng trong nhãn `pid=…`).
fn dec_put(out: &mut [u8], pos: &mut usize, mut v: u64) -> bool {
    let mut buf = [0u8; 20];
    let mut i = buf.len();
    if v == 0 {
        i -= 1;
        buf[i] = b'0';
    }
    while v > 0 {
        i -= 1;
        buf[i] = b'0' + (v % 10) as u8;
        v /= 10;
    }
    raw_put(out, pos, &buf[i..])
}

/// Phát `Event::Snapshot` (gốc `Root` + mỗi tiến trình một `ListItem`) ra console.
fn emit_ps_snapshot(list: &[u64; 8], count: usize) {
    let mut raw = [0u8; PS_FRAME_RAW];
    let mut p = 0usize;
    let mut ok = uv_put(&mut raw, &mut p, 1) // PROTOCOL_VERSION
        && raw_put(&mut raw, &mut p, &[1]) // Event::Snapshot
        && uv_put(&mut raw, &mut p, 0) // seq
        && uv_put(&mut raw, &mut p, 1) // root = 1
        && uv_put(&mut raw, &mut p, (count + 1) as u64) // số node
        && uv_put(&mut raw, &mut p, 1) // node gốc: id
        && raw_put(&mut raw, &mut p, &[0]) // parent None
        && uv_put(&mut raw, &mut p, 0) // Role::Root
        && raw_put(&mut raw, &mut p, &[1]) // label Some
        && str_put(&mut raw, &mut p, b"ViFastOs Guest")
        && raw_put(&mut raw, &mut p, &[0]) // Value::None
        && uv_put(&mut raw, &mut p, 0) // actions
        && uv_put(&mut raw, &mut p, 1) // state = ENABLED (Node::new)
        && uv_put(&mut raw, &mut p, count as u64); // children
    let mut i = 0usize;
    while ok && i < count {
        ok = uv_put(&mut raw, &mut p, (i + 2) as u64);
        i += 1;
    }
    ok = ok && uv_put(&mut raw, &mut p, 1); // version
    for (idx, entry) in list.iter().take(count).enumerate() {
        let pid = entry >> 5;
        let state = (entry >> 1) & 0x0F;
        // Nhãn dựng trong đệm nhỏ rồi ghi **có độ dài** (`Writer::str`), không ghi trần.
        let mut label = [0u8; 64];
        let mut lp = 0usize;
        let mut lok = raw_put(&mut label, &mut lp, b"pid=")
            && dec_put(&mut label, &mut lp, pid)
            && raw_put(&mut label, &mut lp, b" state=")
            && raw_put(&mut label, &mut lp, state_name(state));
        if entry & 1 != 0 {
            lok = lok && raw_put(&mut label, &mut lp, b" suspended");
        }
        ok = ok
            && lok
            && uv_put(&mut raw, &mut p, (idx + 2) as u64)
            && raw_put(&mut raw, &mut p, &[1]) // parent Some
            && uv_put(&mut raw, &mut p, 1)
            && uv_put(&mut raw, &mut p, 4) // Role::ListItem
            && raw_put(&mut raw, &mut p, &[1]) // label Some
            && str_put(&mut raw, &mut p, &label[..lp])
            && raw_put(&mut raw, &mut p, &[2]) // Value::Int
            && uv_put(&mut raw, &mut p, pid << 1) // zigzag số dương
            && uv_put(&mut raw, &mut p, 0) // actions
            && uv_put(&mut raw, &mut p, 1) // state = ENABLED (Node::new)
            && uv_put(&mut raw, &mut p, 0) // children
            && uv_put(&mut raw, &mut p, 1); // version
    }
    if !ok {
        return;
    }

    // COBS + byte mở/đóng: `0x00 … 0x00`.
    let mut wire = [0u8; PS_FRAME_WIRE];
    let mut code_pos = 1usize;
    let mut code: u8 = 1;
    let mut w = 2usize;
    let mut fit = true;
    for &b in &raw[..p] {
        if b == 0 {
            if w >= wire.len() {
                fit = false;
                break;
            }
            wire[code_pos] = code;
            code_pos = w;
            wire[w] = 0;
            w += 1;
            code = 1;
        } else {
            if w >= wire.len() {
                fit = false;
                break;
            }
            wire[w] = b;
            w += 1;
            code += 1;
            if code == 0xFF {
                wire[code_pos] = code;
                if w >= wire.len() {
                    fit = false;
                    break;
                }
                code_pos = w;
                wire[w] = 0;
                w += 1;
                code = 1;
            }
        }
    }
    if !fit || w >= wire.len() {
        return;
    }
    wire[code_pos] = code;
    wire[w] = 0;
    let len = w + 1;
    // **Không** in byte nhị phân: log console là **text** (mọi harness dùng `grep`, `grep -c`, so
    // sánh số dòng). Gặp `0x00` thì `grep` coi tệp là **binary** ⇒ in `Binary file … matches` và
    // `[ : integer expression expected` (đúng lỗi T2 #50: ktest/aarch64/x86_64/hardening đỏ dây
    // chuyền). Vì vậy khung được **hex-hoá** trên cùng một dòng; bridge ở host giải lại.
    put(b"# shell: ps-frame n=");
    put_u64(count as u64);
    put(b" bytes=");
    put_u64(len as u64);
    put(b" hex=");
    let mut i = 0usize;
    while i < len {
        put_hex_byte(wire[i]);
        i += 1;
    }
    put(b"\n");
}

/// In một byte dạng **đúng hai** chữ số hex (khác [`put_hex`] — hàm kia bỏ số 0 đầu).
fn put_hex_byte(b: u8) {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let pair = [DIGITS[(b >> 4) as usize], DIGITS[(b & 0xF) as usize]];
    put(&pair);
}

fn cmd_ps() {
    send(ep::PS_U64, PS_REQ, [0, 0, 0, 0]);
    let (_, mr) = wait_reply(PS_REPLY);
    let mut list = [0u64; 8];
    let mut count = 0usize;
    for word in mr {
        for half in 0..2 {
            let entry = if half == 0 { word & 0xFFFF } else { word >> 16 };
            if entry != 0 && count < list.len() {
                list[count] = entry;
                count += 1;
            }
        }
    }
    put(b"# shell: ps n=");
    put_u64(count as u64);
    put(b"\n");
    for entry in list.iter().take(count) {
        let pid = entry >> 5;
        // KT-105: kernel đóng gói `(id << 5) | (state.index() << 1) | suspended` ⇒ trạng thái
        // chiếm **bốn** bit (1..4), pid bắt đầu ở bit 5. Bản cũ lấy `& 0x1F` (năm bit) nên
        // `(entry >> 1) & 0x1F` = 16 + state ⇒ **mọi** tiến trình in `state=Unknown`.
        let state = (entry >> 1) & 0x0F;
        put(b"  pid=");
        put_u64(pid);
        put(b" state=");
        put(state_name(state));
        if entry & 1 != 0 {
            put(b" suspended");
        }
        put(b"\n");
    }
    // **`KT-739f`** — khung `Snapshot` cho bridge ở host (text ở trên vẫn nguyên cho harness).
    emit_ps_snapshot(&list, count);
    send(ep::EVENTS_U64, EV_PS, [count as u64, 0, 0, 0]);
}

fn cmd_wait(pid: u64) {
    send(ep::PROC_U64, WAIT_REQ, [pid, 0, 0, 0]);
    let (_, mr) = wait_reply(REPLY_WAIT);
    put(b"# shell: wait pid=");
    put_u64(mr[0]);
    put(b" code=");
    put_u64(mr[1]);
    put(b"\n");
}

fn cmd_kill(pid: u64) {
    send(ep::PROC_U64, KILL_REQ, [pid, 0, 0, 0]);
    let (_, mr) = wait_reply(REPLY_KILL);
    put(b"# shell: kill pid=");
    put_u64(mr[0]);
    put(b" code=");
    put_u64(mr[1]);
    put(b"\n");
}

// ---------------------------------------------------------------------------------------------
// **KT-137** — `cd`/`pwd` + thư mục hiện tại + **đường dẫn tương đối**.
//
// Vì sao **chỉ** sửa shell: `vifast-fs` đòi đường **tuyệt đối** và **từ chối** hai tên `.`/`..`
// (`v2/lib/vifast-fs/src/path.rs:123,148`), nên shell phải tự chuẩn hoá **từ vựng** rồi mới gửi
// `OP_PATH`. Nhờ vậy **không** đổi ngữ nghĩa FS, **không** đổi giao thức FS server, **không** mở
// ABI — đúng ràng buộc KT-137.
//
// Thư mục hiện tại sống trong **buffer cố định** trên stack của `_start` (không `static mut`,
// không `unsafe`, không `alloc`), truyền xuống `run_line`/`fs_dispatch` bằng `&mut`.
// ---------------------------------------------------------------------------------------------

/// Cỡ tối đa của thư mục hiện tại = `proc_fs::MAX_PATH` (kernel **từ chối** đường dài hơn 48 B).
#[cfg(shell_fs)]
const CWD_MAX: usize = 48;
/// `kind` của thư mục trong `OP_STAT` (`proc_fs::stat` trả `kind<<8`; 2 = `INODE_DIR`).
#[cfg(shell_fs)]
const KIND_DIR: u64 = 2;

/// Thư mục hiện tại: đường dẫn **tuyệt đối, đã chuẩn hoá** (không `.`/`..`, không `//`, không
/// `/` cuối — trừ gốc `/`).
#[cfg(shell_fs)]
struct Cwd {
    buf: [u8; CWD_MAX],
    len: usize,
}

#[cfg(shell_fs)]
impl Cwd {
    /// Gốc `/` — trạng thái đầu của shell (khớp v1: `pwd` đầu tiên in `/`).
    fn root() -> Self {
        let mut buf = [0u8; CWD_MAX];
        buf[0] = b'/';
        Cwd { buf, len: 1 }
    }

    fn as_slice(&self) -> &[u8] {
        &self.buf[..self.len]
    }

    /// Ghi đè bằng đường **đã chuẩn hoá** (caller bảo đảm `path.len() <= CWD_MAX`).
    fn set(&mut self, path: &[u8]) {
        let take = core::cmp::min(path.len(), CWD_MAX);
        self.buf[..take].copy_from_slice(&path[..take]);
        self.len = take;
    }
}

/// Lỗi phân giải đường dẫn (không phải lỗi FS — chưa gửi request nào).
#[cfg(shell_fs)]
enum PathErr {
    /// Tham số rỗng (`cd ` / `cat ` với toàn dấu cách).
    Empty,
    /// Đường sau khi ghép dài hơn [`CWD_MAX`] ⇒ kernel sẽ từ chối, báo sớm cho đúng.
    TooLong,
}

/// In thông điệp lỗi phân giải đường dẫn (dùng chung cho mọi lệnh có tham số đường dẫn).
#[cfg(shell_fs)]
fn path_err(err: PathErr) {
    match err {
        PathErr::Empty => put(b"# shell: thieu duong dan\n"),
        PathErr::TooLong => put(b"# shell: duong qua dai\n"),
    }
}

/// Ghép `arg` với `cwd` rồi **chuẩn hoá từ vựng** vào `out`; trả độ dài (luôn bắt đầu bằng `/`).
///
/// Quy tắc (giống POSIX ở mức từ vựng, **không** chạm đĩa):
/// - `arg` bắt đầu bằng `/` ⇒ tính từ gốc; ngược lại tính từ `cwd`.
/// - `//` gộp, `.` bỏ, `..` lùi **một** thành phần; ở gốc thì `..` **đứng yên** (không lên trên `/`).
/// - Kết quả không có `/` cuối (trừ gốc) ⇒ `pwd` in đúng một dạng duy nhất cho mỗi thư mục.
#[cfg(shell_fs)]
fn resolve_path(cwd: &Cwd, arg: &[u8], out: &mut [u8; CWD_MAX]) -> Result<usize, PathErr> {
    if arg.is_empty() {
        return Err(PathErr::Empty);
    }
    let mut len;
    if arg[0] == b'/' {
        out[0] = b'/';
        len = 1;
    } else {
        len = cwd.len;
        out[..len].copy_from_slice(cwd.as_slice());
    }
    let mut pos = 0usize;
    while pos < arg.len() {
        while pos < arg.len() && arg[pos] == b'/' {
            pos += 1;
        }
        let start = pos;
        while pos < arg.len() && arg[pos] != b'/' {
            pos += 1;
        }
        let comp = &arg[start..pos];
        if comp.is_empty() || comp == b"." {
            continue;
        }
        if comp == b".." {
            // Lùi một thành phần: bỏ dấu `/` cuối + tên cuối; ở gốc (`len == 1`) thì đứng yên.
            if len > 1 {
                let mut cut = len;
                while cut > 1 && out[cut - 1] != b'/' {
                    cut -= 1;
                }
                len = if cut > 1 { cut - 1 } else { 1 };
            }
            continue;
        }
        // Gốc `/` đã kết thúc bằng `/` ⇒ **không** thêm dấu phân cách (nếu thêm sẽ ra `//x`).
        let sep = if len != 0 && out[len - 1] == b'/' {
            0
        } else {
            1
        };
        if len + sep + comp.len() > CWD_MAX {
            return Err(PathErr::TooLong);
        }
        if sep == 1 {
            out[len] = b'/';
            len += 1;
        }
        out[len..len + comp.len()].copy_from_slice(comp);
        len += comp.len();
    }
    Ok(len)
}

/// Phân giải tham số đường dẫn của một lệnh; `None` = đã in lỗi, caller **không** gọi lệnh.
#[cfg(shell_fs)]
fn resolve_arg(cwd: &Cwd, arg: &[u8]) -> Option<([u8; CWD_MAX], usize)> {
    let mut out = [0u8; CWD_MAX];
    match resolve_path(cwd, arg, &mut out) {
        Ok(len) => Some((out, len)),
        Err(err) => {
            path_err(err);
            None
        }
    }
}

/// **KT-343** — lấy token đầu tiên (bỏ phần tham số còn lại). `runfs`/`exec` nhận `[args...]`
/// như v1 nhưng kernel `Exec` của v2 chỉ nhận đường dẫn; phần thừa **không** được chuyển (ghi
/// khác biệt trong journal) thay vì cắt âm thầm path.
#[cfg(shell_exec)]
fn first_token(line: &[u8]) -> &[u8] {
    let mut index = 0usize;
    while index < line.len() {
        if line[index] == b' ' {
            return &line[..index];
        }
        index += 1;
    }
    line
}

/// Gửi một message **có thử lại** trên NB_SEND (hàng đợi endpoint có hạn ⇒ `Busy` 14 thì
/// `Yield` rồi gửi lại). Trả `false` khi hết hạn — caller in lỗi có tên, không treo.
///
/// **`KT-422c`** — `shell_fs` dùng chung (dịch vụ FS nay ở **U-mode**, `NBSend` một lần có thể
/// `Busy` khi server chưa tới lượt `Recv`) nên hằng này phải biên dịch cả ở `product-fs` **không**
/// `shell_exec` — trước đây `#[cfg(shell_exec)]` làm `product-fs` đỏ lúc build.
/// Hạn gửi lại của [`send_retry`] — tách khỏi `EXEC_REPLY_BUDGET` để `product-fs` (không
/// `shell_exec`) vẫn biên dịch được đường FS U-mode.
#[cfg(any(shell_exec, shell_fs))]
const SEND_RETRY_BUDGET: u32 = 20_000;

#[cfg(any(shell_exec, shell_fs))]
fn send_retry(ep: u64, label: u64, mr: [u64; 4]) -> bool {
    let words = if mr[3] != 0 {
        4
    } else if mr[2] != 0 {
        3
    } else if mr[1] != 0 {
        2
    } else if mr[0] != 0 {
        1
    } else {
        0
    };
    let info = label | (words << INFO_LEN_SHIFT);
    let mut budget = SEND_RETRY_BUDGET;
    while budget > 0 {
        let r = syscall7(SYS_NB_SEND, ep, info, mr[0], mr[1], mr[2], mr[3]);
        if r[0] == 0 {
            return true;
        }
        budget -= 1;
        yield_cpu();
    }
    false
}

/// `run <path> [args…]` / `runfs <path> [args…]` / `exec <path> [args…]` —
/// **KT-342/KT-343/KT-422c** + **`Q-4`** (argv/argc **không** đổi ABI): thay ảnh shell hiện tại
/// bằng ELF trên **FS U-mode**. Đối số đi qua message nội bộ `EXEC_ARGS`; kernel dựng khối
/// `{argc, ptr[argc], chuỗi NUL}` trong trang IPC buffer của ảnh mới và nạp `a0` = địa chỉ khối.
///
/// **`KT-422c`** — kernel không còn `vifast-fs`: shell đọc tệp qua FS server U-mode (`OP_STAT` +
/// `OP_CAT` 24 B) rồi chuyển từng khối cho kernel (`EXEC_BEGIN` → `EXEC_DATA`* → `EXEC_END`);
/// kernel kiểm `len == size` rồi `Tcb.Exec` **nguyên tử** (D2-96, không mở ABI). Thành công ⇒
/// ảnh shell **bị thay** (không quay lại đây); lỗi ⇒ kernel trả `EXEC_REPLY` và shell in rồi trả
/// prompt (không treo tới watchdog).
#[cfg(all(shell_exec, shell_fs))]
fn cmd_run(verb: &[u8], rest: &[u8]) {
    // **`Q-4`** — `rest` = `<đường dẫn> [đối số…]`: token đầu là đường dẫn (giữ nguyên hợp đồng
    // cũ), phần sau được chuẩn hoá thành argv. `run`/`runfs`/`exec` **không** đối số giữ đúng
    // hành vi trước `Q-4` (kernel dựng khối `argc = 0`, ảnh in `n=0`).
    let mut cursor = 0usize;
    while cursor < rest.len() && rest[cursor] == b' ' {
        cursor += 1;
    }
    let path = first_token(&rest[cursor..]);
    cursor += path.len();
    if path.is_empty() || path.len() > 16 {
        put(b"# shell: ");
        put(verb);
        put(b" path khong hop le\n");
        return;
    }
    // Chuẩn hoá đối số: bỏ khoảng trắng thừa giữa các token, mỗi token một `NUL` cuối — đúng
    // bố cục `EXEC_ARGS`/khối argv. Vượt trần ⇒ **từ chối có tên**, không cắt bớt im lặng.
    let mut args = [0u8; ARGV_MAX_BYTES];
    let mut argc = 0usize;
    let mut args_len = 0usize;
    loop {
        while cursor < rest.len() && rest[cursor] == b' ' {
            cursor += 1;
        }
        if cursor == rest.len() {
            break;
        }
        let start = cursor;
        while cursor < rest.len() && rest[cursor] != b' ' {
            cursor += 1;
        }
        let token = &rest[start..cursor];
        if argc + 1 > ARGV_MAX_ARGS || args_len + token.len() + 1 > ARGV_MAX_BYTES {
            put(b"# shell: ");
            put(verb);
            put(b" args qua dai\n");
            return;
        }
        args[args_len..args_len + token.len()].copy_from_slice(token);
        args_len += token.len();
        args[args_len] = 0;
        args_len += 1;
        argc += 1;
    }
    put(b"# shell: ");
    put(verb);
    put(b" path=");
    put(path);
    put(b"\n");
    if argc > 0 {
        // Bằng chứng của phía shell: kernel nhận **bao nhiêu** đối số (không tự suy từ log ảnh).
        put(b"# shell: ");
        put(verb);
        put(b" args n=");
        put_u64(argc as u64);
        put(b"\n");
    }
    // 1) Kích thước tệp (OP_STAT) — cần trước khi khai `EXEC_BEGIN`.
    if shell_fs::fs_set_path(path).is_err() {
        shell_fs::no_fs();
        return;
    }
    let Some(stat) = shell_fs::fs_call([OP_STAT, 0, 0, 0]) else {
        shell_fs::no_fs();
        return;
    };
    // **`KT-422c`** — shell tự `OP_STAT` **trước** khi chuyển ảnh (streaming `EXEC_BEGIN/DATA/END`):
    // tệp thiếu/không đọc được ⇒ in `run err=<mã>` (hợp đồng cũ của `proc_fs`; runner `âm exec`
    // canh `^# shell: (run|runfs|exec) err=[0-9]+$`) thay vì chỉ `fs loi code=…`.
    if !matches!(stat[0] & 0xff, 0 | 1) {
        put(b"# shell: ");
        put(verb);
        put(b" err=");
        put_u64((stat[0] >> 8) & 0xff);
        put(b"\n");
        return;
    }
    let size = stat[1];
    let kind = (stat[0] >> 8) & 0xff;
    if kind != KIND_FILE || size == 0 || size > MAX_RUN_BYTES {
        put(b"# shell: ");
        put(verb);
        put(b" err=7\n");
        return;
    }
    // 2) `EXEC_BEGIN`: MR0 = size; MR1 = len | 7 byte đầu; MR2 = 8 byte tiếp.
    let mut mr1 = path.len() as u64;
    let mut mr2 = 0u64;
    let mut index = 0usize;
    while index < path.len() {
        if index < 7 {
            mr1 |= (path[index] as u64) << (8 + index * 8);
        } else {
            mr2 |= (path[index] as u64) << ((index - 7) * 8);
        }
        index += 1;
    }
    if !send_retry(ep::EXEC_U64, EXEC_BEGIN, [size, mr1, mr2, 0]) {
        put(b"# shell: ");
        put(verb);
        put(b" timeout\n");
        return;
    }
    // **`KT-441`** — kernel có thể từ chối **ngay** ở `EXEC_BEGIN` (tệp > buffer 63 KiB): dò
    // reply lỗi trong ngân sách ngắn (mỗi lượt `Yield`) rồi in mã, **không** chuyển cả tệp vô
    // ích. Lượt thành công thì kernel **không** reply ⇒ hết ngân sách, chuyển ảnh bình thường.
    let mut early = EXEC_EARLY_BUDGET;
    while early > 0 {
        let (err, info, mr) = recv(ep::REPLY_U64);
        if err == 0 && info & 0xFFFFF == EXEC_REPLY {
            put(b"# shell: ");
            put(verb);
            put(b" err=");
            put_u64(mr[0]);
            put(b"\n");
            return;
        }
        early -= 1;
        yield_cpu();
    }
    // **`Q-4`** — đối số đi **trước** các khối ELF: mỗi message ≤ 24 B, `MR0 = argc | n << 8`,
    // `MR1..MR3` = `n` byte. Kernel ghép vào buffer của nó (ngân sách `ARGV_MAX_BYTES`) và chỉ
    // dựng khối argv khi `EXEC_END` commit — không có đối số thì **không** gửi message nào.
    let mut sent = 0usize;
    while sent < args_len {
        let count = core::cmp::min(24, args_len - sent);
        let mut words = [0u64; 4];
        words[0] = argc as u64 | ((count as u64) << 8);
        let mut index = 0usize;
        while index < count {
            words[1 + index / 8] |= (args[sent + index] as u64) << ((index % 8) * 8);
            index += 1;
        }
        if !send_retry(ep::EXEC_U64, EXEC_ARGS, words) {
            put(b"# shell: ");
            put(verb);
            put(b" timeout\n");
            return;
        }
        sent += count;
    }
    // 3) Chuyển ảnh: mỗi khối 24 B đọc bằng `OP_CAT` (cùng bố cục dây với `cat`).
    let mut offset = 0usize;
    while (offset as u64) < size {
        let head = OP_CAT | ((offset as u64) << 8);
        let Some(reply) = shell_fs::fs_call([head, 0, 0, 0]) else {
            shell_fs::no_fs();
            return;
        };
        if shell_fs::fs_status(reply).is_none() {
            return;
        }
        let count = ((reply[0] >> 8) & 0xff) as usize;
        if count == 0 {
            // Ngắn hơn `size` đã khai ⇒ `EXEC_END` sẽ bị kernel từ chối (không exec nửa ảnh).
            break;
        }
        if !send_retry(
            ep::EXEC_U64,
            EXEC_DATA,
            [count as u64, reply[1], reply[2], reply[3]],
        ) {
            put(b"# shell: ");
            put(verb);
            put(b" timeout\n");
            return;
        }
        offset += count;
    }
    if !send_retry(ep::EXEC_U64, EXEC_END, [0, 0, 0, 0]) {
        put(b"# shell: ");
        put(verb);
        put(b" timeout\n");
        return;
    }
    // 4) Chỉ có reply khi **lỗi** (thành công ⇒ ảnh shell đã bị thay).
    let mut budget = EXEC_REPLY_BUDGET;
    loop {
        if budget == 0 {
            put(b"# shell: ");
            put(verb);
            put(b" timeout\n");
            return;
        }
        budget -= 1;
        let (err, info, mr) = recv(ep::REPLY_U64);
        if err == 0 && info & 0xFFFFF == EXEC_REPLY {
            put(b"# shell: ");
            put(verb);
            put(b" err=");
            put_u64(mr[0]);
            put(b"\n");
            return;
        }
        yield_cpu();
    }
}

/// Ảnh **`product-exec` không FS** (`mut-no-netsrv` không đụng nhánh này; chỉ ca build riêng
/// `product-exec`): không có đường đọc ELF ⇒ từ chối **có mã** thay vì treo.
#[cfg(all(shell_exec, not(shell_fs)))]
fn cmd_run(verb: &[u8], rest: &[u8]) {
    let _ = rest;
    put(b"# shell: ");
    put(verb);
    put(b" err=4\n");
}

// ---------------------------------------------------------------------------------------------
// **`Q-12`** / **`KT-731`** — `spawn <path> [args…]`: **tạo tiến trình mới**, giữ ảnh shell.
//
// # Khác `run` đúng ở ba chỗ (không có chỗ nào là ABI)
//
// * stream mở bằng `SPAWN_BEGIN` (0x626) thay `EXEC_BEGIN` — **cùng** bố cục dây, cùng
//   `EXEC_ARGS`/`EXEC_DATA`/`EXEC_END` (`proc_abi.rs`), nên không thêm syscall/MR nào;
// * kernel **luôn** trả `SPAWN_REPLY(err, pid)` (0x627) — kể cả khi thành công (ảnh shell không
//   bị thay nên phải biết `pid` để `wait`);
// * `argv[0] = path` do **kernel** chèn (Lead chốt: **chỉ** đường `spawn`) ⇒ `spawn /hello.elf a b`
//   cho `# hello: argv n=3 a=/hello.elf b=a c=b`, còn `run /hello.elf a b` giữ `n=2` như `Q-4`.
//
// # Vì sao vẫn `OP_STAT` trước
//
// Tệp thiếu/không đọc được phải trả lời **ngay** bằng mã có tên (không treo, không đẩy cả tệp vô
// ích). `err=2` = `NotFound` — **cùng** số với `ExecError::NotFound` của kernel (FS báo
// `FsError::NotFound` = 5 ở byte cao, shell ánh xạ về 2 để runner neo **một** con số).
#[cfg(all(shell_fs, shell_exec))]
fn cmd_spawn(rest: &[u8]) {
    let mut cursor = 0usize;
    while cursor < rest.len() && rest[cursor] == b' ' {
        cursor += 1;
    }
    let path = first_token(&rest[cursor..]);
    cursor += path.len();
    if path.is_empty() || path.len() > 16 {
        put(b"# shell: spawn err=8\n");
        return;
    }
    // Chuẩn hoá đối số **người dùng**; `argv[0] = path` do kernel thêm ⇒ trần là `ARGV_MAX_ARGS-1`
    // (= 7). Vượt trần ⇒ `err=10` (`BadArguments`) **trước** khi gửi khối nào, không cắt im lặng.
    let mut args = [0u8; ARGV_MAX_BYTES];
    let mut argc = 0usize;
    let mut args_len = 0usize;
    loop {
        while cursor < rest.len() && rest[cursor] == b' ' {
            cursor += 1;
        }
        if cursor == rest.len() {
            break;
        }
        let start = cursor;
        while cursor < rest.len() && rest[cursor] != b' ' {
            cursor += 1;
        }
        let token = &rest[start..cursor];
        if argc + 1 >= ARGV_MAX_ARGS || args_len + token.len() + 1 > ARGV_MAX_BYTES {
            put(b"# shell: spawn err=10\n");
            return;
        }
        args[args_len..args_len + token.len()].copy_from_slice(token);
        args_len += token.len();
        args[args_len] = 0;
        args_len += 1;
        argc += 1;
    }
    // Tệp phải có trên FS: `OP_STAT` cho kích thước (khai `SPAWN_BEGIN`) + `kind`.
    if shell_fs::fs_set_path(path).is_err() {
        shell_fs::no_fs();
        return;
    }
    let Some(stat) = shell_fs::fs_call([OP_STAT, 0, 0, 0]) else {
        shell_fs::no_fs();
        return;
    };
    if !matches!(stat[0] & 0xff, ST_OK | ST_END) {
        if stat[0] & 0xff == ST_NOFS {
            shell_fs::no_fs();
            return;
        }
        // `5` = `FsError::NotFound` (`proc_fs::err_code`) ⇒ `err=2` = `NotFound` của kernel.
        let code = (stat[0] >> 8) & 0xff;
        put(b"# shell: spawn err=");
        put_u64(if code == 5 { 2 } else { code });
        put(b"\n");
        return;
    }
    let size = stat[1];
    let kind = (stat[0] >> 8) & 0xff;
    if kind != KIND_FILE || size == 0 || size > MAX_RUN_BYTES {
        put(b"# shell: spawn err=7\n");
        return;
    }
    // `SPAWN_BEGIN`: MR0 = size; MR1 = len | 7 byte đầu của path; MR2 = 8 byte tiếp.
    let mut mr1 = path.len() as u64;
    let mut mr2 = 0u64;
    let mut index = 0usize;
    while index < path.len() {
        if index < 7 {
            mr1 |= (path[index] as u64) << (8 + index * 8);
        } else {
            mr2 |= (path[index] as u64) << ((index - 7) * 8);
        }
        index += 1;
    }
    if !send_retry(ep::EXEC_U64, SPAWN_BEGIN, [size, mr1, mr2, 0]) {
        put(b"# shell: spawn timeout\n");
        return;
    }
    // Kernel từ chối **ngay** ở `SPAWN_BEGIN` (tệp trong `(63, 64] KiB` — trên buffer `.bss` của
    // kernel): dò reply trong ngân sách **ngắn** (cùng khuôn `KT-441` của `run`) để không chuyển
    // cả tệp vô ích. Lượt hợp lệ thì kernel **không** reply ở bước này ⇒ hết hạn, đi tiếp.
    let mut early = EXEC_EARLY_BUDGET;
    while early > 0 {
        let (err, info, mr) = recv(ep::REPLY_U64);
        if err == 0 && info & 0xFFFFF == SPAWN_REPLY {
            put(b"# shell: spawn err=");
            put_u64(mr[0]);
            put(b"\n");
            return;
        }
        early -= 1;
        yield_cpu();
    }
    // Đối số **trước** các khối ELF — cùng bố cục `Q-4` (`MR0 = argc | n << 8`).
    let mut sent = 0usize;
    while sent < args_len {
        let count = core::cmp::min(24, args_len - sent);
        let mut words = [0u64; 4];
        words[0] = argc as u64 | ((count as u64) << 8);
        let mut index = 0usize;
        while index < count {
            words[1 + index / 8] |= (args[sent + index] as u64) << ((index % 8) * 8);
            index += 1;
        }
        if !send_retry(ep::EXEC_U64, EXEC_ARGS, words) {
            put(b"# shell: spawn timeout\n");
            return;
        }
        sent += count;
    }
    // Ảnh ELF: mỗi khối 24 B qua `OP_CAT` (cùng bố cục dây với `cat`/`run`).
    let mut offset = 0usize;
    while (offset as u64) < size {
        let head = OP_CAT | ((offset as u64) << 8);
        let Some(reply) = shell_fs::fs_call([head, 0, 0, 0]) else {
            shell_fs::no_fs();
            return;
        };
        if shell_fs::fs_status(reply).is_none() {
            return;
        }
        let count = ((reply[0] >> 8) & 0xff) as usize;
        if count == 0 {
            break;
        }
        if !send_retry(
            ep::EXEC_U64,
            EXEC_DATA,
            [count as u64, reply[1], reply[2], reply[3]],
        ) {
            put(b"# shell: spawn timeout\n");
            return;
        }
        offset += count;
    }
    if !send_retry(ep::EXEC_U64, EXEC_END, [0, 0, 0, 0]) {
        put(b"# shell: spawn timeout\n");
        return;
    }
    // `SPAWN_REPLY`: **luôn** có (khác `EXEC_REPLY` chỉ có khi lỗi) ⇒ `MR0 = err`, `MR1 = pid`.
    let mut budget = SPAWN_REPLY_BUDGET;
    while budget > 0 {
        budget -= 1;
        let (err, info, mr) = recv(ep::REPLY_U64);
        if err == 0 && info & 0xFFFFF == SPAWN_REPLY {
            if mr[0] != 0 {
                put(b"# shell: spawn err=");
                put_u64(mr[0]);
                put(b"\n");
                return;
            }
            put(b"# shell: spawn path=");
            put(path);
            put(b" pid=");
            put_u64(mr[1]);
            put(b" argv n=");
            put_u64(argc as u64 + 1);
            put(b"\n");
            return;
        }
        yield_cpu();
    }
    put(b"# shell: spawn timeout\n");
}

/// Ảnh **`product-exec` không FS**: `spawn` cần đọc ELF từ FS U-mode ⇒ từ chối **có mã**.
#[cfg(all(shell_exec, not(shell_fs)))]
fn cmd_spawn(rest: &[u8]) {
    let _ = rest;
    put(b"# shell: spawn err=4\n");
}

// ---------------------------------------------------------------------------------------------
// **`Q-3b`** — `nc <ip> <port>`: client `socket.vidl` thật (kernel cấp **endpoint `net`** ô 45,
// endpoint **reply** ô 48 và **Frame buffer** ô 51 — xem `proc_boot.rs`/`proc_rt.rs`). Chỉ có ở
// ảnh vừa FS vừa `exec` (`product-all`/`product-general`), đúng tổ hợp có `netsrv` sống.
//
// Giao thức lấy **thẳng** từ `spec/protocols/socket.vidl` (6 method id 0..5, reply bit 19 —
// `lib/vifast-idl/src/generated_socket.rs`); shell **không** link stub IDL nên ba hằng dưới là
// bản sao **nội bộ ảnh** (cùng khuôn `EXEC_BEGIN` và các hằng endpoint nội bộ đang có), không phải ABI mới. Payload
// đi qua **trang IPC buffer của chính shell** (offset 128 — sau header 0..88): `send`/`recv` gửi
// cap `Frame` ô 51 trong `send window`, `netsrv` map cùng Frame ở VSpace của nó rồi đọc/ghi, nên
// **0** syscall mới, 0 `unsafe` (đọc/ghi 8 B qua `peek_u64`/`poke_u64` của shim).
// ---------------------------------------------------------------------------------------------
#[cfg(all(shell_fs, shell_exec))]
mod netcmd {
    use super::{
        put, put_u64, syscall7, yield_cpu, INFO_LEN_SHIFT, IPC_BUFFER_VA, SYS_CLOCK_READ,
        SYS_NB_SEND,
    };
    use vifast_user_abi::{nb_recv, peek_u64, poke_u64, set_send_caps, INFO_CAPS_SHIFT};

    /// Ô cap `Endpoint` request của `netsrv` (`proc_rt::NET_EP_SLOT`, copy từ cnode netsrv ô 9).
    const REQ: u64 = 45;
    /// Ô cap `Endpoint` reply của `netsrv` (`proc_rt::NET_REPLY_SLOT`, copy từ cnode netsrv ô 15).
    const NET_REPLY: u64 = 48;
    /// Ô cap `Frame` buffer `socket.vidl` (`proc_rt::SHELL_BUF_SLOT`, trang IPC buffer).
    const BUF_CAP: u64 = 51;
    /// Offset payload trong trang IPC buffer: sau `recv_window`(0..32)/`send_caps`(48..80), trước
    /// vùng `extra_caps` (560..) — `128..192` không thuộc header.
    const BUF_OFF: usize = 128;
    /// Số byte payload của phép đo `nc` (một từ `u64` little-endian).
    const PAYLOAD: usize = 5;
    /// Bit reply trong `label` 20 bit (`socket.vidl`/`generated_socket.rs`).
    const NET_REPLY_BIT: u32 = 0x8_0000;
    /// Mặt nạ `label` 20 bit.
    const LABEL_MASK: u64 = 0xF_FFFF;
    /// `Busy` (14) — `NBRecv` trên endpoint rỗng.
    const BUSY: u64 = 14;
    /// Hạn một lời gọi mạng (ns) — DHCP/self-test của `netsrv` có thể còn chạy khi shell vào
    /// lượt đầu; 12 s dài hơn trần `connect` 3 s + tự kiểm của netsrv, ngắn hơn watchdog 600 s.
    const DEADLINE_NS: u64 = 12_000_000_000;
    /// Số lượt gửi lại `NBSend` khi hàng endpoint đầy (cùng khuôn `SEND_RETRY_BUDGET`).
    const SEND_BUDGET: u32 = 20_000;
    /// **`KT-844b`** — trần số kết nối một lệnh `listen` phục vụ (1..=8, mặc định 5).
    const LISTEN_ACCEPTS: u32 = 5;
    /// `backlog` gửi cho `listen` (netsrv kẹp về `MAX_SYN_BACKLOG` = 4).
    const LISTEN_BACKLOG: u64 = 4;
    /// Số byte một lần `recv`/`send` (khớp `NET_PAYLOAD_MAX = 64` của `netsrv_qemu`).
    const RECV_CHUNK: usize = 64;
    /// Hạn toàn lệnh `listen` (ns) — hữu hạn để shell không bao giờ treo (`D2-53` Q11).
    const LISTEN_DEADLINE_NS: u64 = 20_000_000_000;

    fn now() -> u64 {
        syscall7(SYS_CLOCK_READ, 0, 0, 0, 0, 0, 0)[1]
    }

    /// Tên **có tên** của mã ABI (`spec/abi.toml [error]`) — không in số trần.
    fn status_name(code: u32) -> &'static [u8] {
        match code {
            0 => b"Ok",
            1 => b"InvalidCapability",
            5 => b"InvalidArgument",
            14 => b"Busy",
            16 => b"Timeout",
            17 => b"IllegalOperation",
            18 => b"NotSupported",
            _ => b"Transport",
        }
    }

    /// In marker lỗi **có tên** cho lệnh `cmd` (`nc`/`listen`): mã ABI + tên + bước + handle.
    fn fail(cmd: &[u8], stage: &[u8], code: u32, handle: Option<u32>) {
        put(b"# shell: ");
        put(cmd);
        put(b" err=");
        put_u64(u64::from(code));
        put(b" name=");
        put(status_name(code));
        put(b" stage=");
        put(stage);
        if let Some(handle) = handle {
            put(b" handle=");
            put_u64(u64::from(handle));
        }
        put(b"\n");
    }

    fn usage(cmd: &[u8]) {
        put(b"# shell: ");
        put(cmd);
        put(b" err=5 name=InvalidArgument stage=usage\n");
    }

    /// Một lời `socket.vidl`: `NBSend(req, label, MR0..MR3 [+ cap])` rồi chờ reply **đúng
    /// method** trên endpoint reply. `None` ⇔ lỗi tầng IPC/hết hạn (không phải mã ngữ nghĩa).
    fn call(method: u32, len: u8, mr: [u64; 4], cap: Option<u64>, deadline: u64) -> Option<u32> {
        if let Some(slot) = cap {
            set_send_caps(&[slot]);
        } else {
            set_send_caps(&[]);
        }
        let caps = u64::from(cap.is_some());
        let info =
            (u64::from(method)) | (caps << INFO_CAPS_SHIFT) | ((u64::from(len)) << INFO_LEN_SHIFT);
        let mut budget = SEND_BUDGET;
        loop {
            let r = syscall7(SYS_NB_SEND, REQ, info, mr[0], mr[1], mr[2], mr[3]);
            if r[0] == 0 {
                break;
            }
            budget -= 1;
            if budget == 0 {
                return None;
            }
            yield_cpu();
        }
        let want = u64::from(method) | u64::from(NET_REPLY_BIT);
        loop {
            let r = nb_recv(NET_REPLY);
            if r[0] == 0 {
                let label = r[2] & LABEL_MASK;
                let length = (r[2] >> INFO_LEN_SHIFT) & 0x7f;
                if label == want && length == 1 {
                    return Some(r[3] as u32);
                }
            } else if r[0] != BUSY {
                return None;
            }
            if now() >= deadline {
                return None;
            }
            yield_cpu();
        }
    }

    fn parse_ipv4(bytes: &[u8]) -> Option<u32> {
        let mut value = 0u32;
        let mut octets = 0u32;
        let mut part = 0u32;
        let mut digits = 0u32;
        for &b in bytes {
            if b == b'.' {
                if digits == 0 || octets == 3 {
                    return None;
                }
                value = (value << 8) | part;
                octets += 1;
                part = 0;
                digits = 0;
            } else if b.is_ascii_digit() {
                part = part.checked_mul(10)?.checked_add(u32::from(b - b'0'))?;
                if part > 255 {
                    return None;
                }
                digits += 1;
            } else {
                return None;
            }
        }
        if digits == 0 || octets != 3 {
            return None;
        }
        Some((value << 8) | part)
    }

    /// `nc <ip> <port>`: `open` → `connect` → gửi `PAYLOAD` byte → nhận đúng `PAYLOAD` byte echo
    /// → `close`. Dương tính in **một** dòng `# shell: nc ok sent=5 recv=5`; mọi lỗi in **một**
    /// dòng `# shell: nc err=<mã> name=<Tên> stage=<bước>` rồi trả prompt (không PANIC, không treo).
    pub(super) fn cmd_nc(rest: &[u8]) {
        let mut it = rest.split(|b| *b == b' ').filter(|part| !part.is_empty());
        let (Some(ip_text), Some(port_text)) = (it.next(), it.next()) else {
            return usage(b"nc");
        };
        let Some(ip) = parse_ipv4(ip_text) else {
            return usage(b"nc");
        };
        let Some(port) = super::parse_u64(port_text) else {
            return usage(b"nc");
        };
        if port == 0 || port > u64::from(u16::MAX) {
            return usage(b"nc");
        }
        let deadline = now() + DEADLINE_NS;
        let buf_va = IPC_BUFFER_VA + (BUF_OFF as u64);
        // `open(proto=1 TCP, flags=0)`.
        let Some(open) = call(0, 2, [1, 0, 0, 0], None, deadline) else {
            return fail(b"nc", b"open", 16, None);
        };
        let code = open & 0xff;
        let handle = open >> 8;
        if code != 0 {
            return fail(b"nc", b"open", code, None);
        }
        // `connect(handle, ip, port)`.
        let Some(connect) = call(
            1,
            3,
            [u64::from(handle), u64::from(ip), port, 0],
            None,
            deadline,
        ) else {
            return fail(b"nc", b"connect", 16, Some(handle));
        };
        let code = connect & 0xff;
        if code != 0 {
            return fail(b"nc", b"connect", code, Some(handle));
        }
        // Payload "hello" (5 byte) vào Frame buffer đã cấp cho shell.
        poke_u64(buf_va, u64::from_le_bytes(*b"hello\0\0\0"));
        let Some(send) = call(
            2,
            2,
            [u64::from(handle), PAYLOAD as u64, 0, 0],
            Some(BUF_CAP),
            deadline,
        ) else {
            return fail(b"nc", b"send", 16, Some(handle));
        };
        let code = send & 0xff;
        if code != 0 {
            return fail(b"nc", b"send", code, Some(handle));
        }
        // `recv` lặp tới đủ 5 byte (`recv` trả số byte thật trong `value`).
        let mut got = 0usize;
        while got < PAYLOAD {
            let want = (PAYLOAD - got) as u64;
            let Some(recv) = call(
                3,
                2,
                [u64::from(handle), want, 0, 0],
                Some(BUF_CAP),
                deadline,
            ) else {
                return fail(b"nc", b"recv", 16, Some(handle));
            };
            let code = recv & 0xff;
            if code != 0 {
                return fail(b"nc", b"recv", code, Some(handle));
            }
            let count = (recv >> 8) as usize;
            if count == 0 || count > PAYLOAD - got {
                return fail(b"nc", b"recv", 17, Some(handle));
            }
            let bytes = peek_u64(buf_va).to_le_bytes();
            // So từng byte với "hello": payload nhỏ nên không cần buffer thêm.
            let mut index = 0usize;
            while index < count {
                if bytes[index] != b"hello"[got + index] {
                    return fail(b"nc", b"recv", 5, Some(handle));
                }
                index += 1;
            }
            got += count;
        }
        let _ = call(5, 1, [u64::from(handle), 0, 0, 0], None, deadline);
        put(b"# shell: nc ok sent=");
        put_u64(PAYLOAD as u64);
        put(b" recv=");
        put_u64(got as u64);
        put(b"\n");
    }

    /// **`KT-844b`**/**`KT-851`** — `listen <port> [accepts] [port2]`: `open(TCP=1)` →
    /// `listen(6)` → vòng `accept(7)` (non-blocking, `value = 0` khi hàng chờ rỗng) → mỗi kết
    /// nối `recv` đệm (`value = 0` + `poll` CLOSED ⇒ EOF) → echo lại đúng số byte bằng `send`
    /// → `close(5)`; hết `accepts` lượt (hoặc hạn 20 s) thì `close` listener.
    ///
    /// **`KT-851`**: thêm tham số tuỳ chọn `port2` — mở **listener thứ hai** trên cổng khác
    /// **cùng lúc** (netsrv giữ ≥2 `TcpServer`), vòng phục vụ luân phiên `accept` cả hai; marker
    /// `listen start port=<p>` in cho từng listener và `listen ok port=<p> …` in **theo từng
    /// listener**. Lỗi in `# shell: listen err=<mã> name=<Tên> stage=<bước>` (không PANIC,
    /// không treo); mọi handle (listener/kết nối) được `close` cả trên nhánh lỗi/hết hạn.
    pub(super) fn cmd_listen(rest: &[u8]) {
        let mut it = rest.split(|b| *b == b' ').filter(|part| !part.is_empty());
        let Some(port_text) = it.next() else {
            return usage(b"listen");
        };
        let Some(port) = super::parse_u64(port_text) else {
            return usage(b"listen");
        };
        if port == 0 || port > u64::from(u16::MAX) {
            return usage(b"listen");
        }
        let accepts = match it.next() {
            Some(text) => match super::parse_u64(text) {
                Some(n) if (1..=8).contains(&n) => n as u32,
                _ => return usage(b"listen"),
            },
            None => LISTEN_ACCEPTS,
        };
        let port2 = match it.next() {
            Some(text) => match super::parse_u64(text) {
                Some(p) if p != 0 && p <= u64::from(u16::MAX) => Some(p),
                _ => return usage(b"listen"),
            },
            None => None,
        };
        let deadline = now().saturating_add(LISTEN_DEADLINE_NS);
        let Ok(listener1) = open_listener(port, deadline) else {
            return;
        };
        put(b"# shell: listen start port=");
        put_u64(port);
        put(b"\n");
        let listener2 = match port2 {
            Some(p2) => match open_listener(p2, deadline) {
                Ok(listener) => {
                    put(b"# shell: listen start port=");
                    put_u64(p2);
                    put(b"\n");
                    Some(listener)
                }
                Err(()) => {
                    close_handle(listener1);
                    return;
                }
            },
            None => None,
        };
        let listeners = [listener1, listener2.unwrap_or(0)];
        let active = if listener2.is_some() { 2usize } else { 1usize };
        let ports = [port, port2.unwrap_or(0)];
        let mut accepted = 0u32;
        let mut accepted_by = [0u32; 2];
        let mut recv_by = [0u64; 2];
        let mut send_by = [0u64; 2];
        let mut timed_out = false;
        while accepted < accepts {
            if now() >= deadline {
                timed_out = true;
                break;
            }
            let mut served_any = false;
            for index in 0..active {
                let listener = listeners[index];
                let Some(word) = call(7, 1, [u64::from(listener), 0, 0, 0], None, deadline) else {
                    close_all(&listeners[..active]);
                    return fail(b"listen", b"accept", 16, Some(listener));
                };
                let code = word & 0xff;
                let new_handle = word >> 8;
                if code != 0 {
                    if code == 14 {
                        // Bảng phiên đầy (`Busy`): nhường CPU rồi thử listener/lượt kế.
                        yield_cpu();
                        continue;
                    }
                    close_all(&listeners[..active]);
                    return fail(b"listen", b"accept", code, Some(listener));
                }
                if new_handle == 0 {
                    // Hàng chờ rỗng: chưa có kết nối nào (non-blocking).
                    continue;
                }
                accepted += 1;
                accepted_by[index] += 1;
                served_any = true;
                match serve_connection(new_handle, deadline) {
                    Ok((recv_total, send_total, timeout)) => {
                        recv_by[index] += recv_total;
                        send_by[index] += send_total;
                        if timeout {
                            timed_out = true;
                        }
                    }
                    Err(()) => {
                        close_all(&listeners[..active]);
                        return;
                    }
                }
                if timed_out || accepted >= accepts {
                    break;
                }
            }
            if timed_out {
                break;
            }
            if !served_any {
                yield_cpu();
            }
        }
        close_all(&listeners[..active]);
        if timed_out {
            fail(b"listen", b"accept", 16, Some(listener1));
            put(b"# shell: listen progress accepted=");
            put_u64(u64::from(accepted));
            put(b" recv=");
            put_u64(recv_by[0] + recv_by[1]);
            put(b" send=");
            put_u64(send_by[0] + send_by[1]);
            put(b"\n");
            return;
        }
        for index in 0..active {
            print_listen_ok(
                ports[index],
                accepted_by[index],
                recv_by[index],
                send_by[index],
            );
        }
    }

    /// Mở một listener (`open(TCP=1)` + `listen(handle, port, backlog)`); lỗi in marker `fail`
    /// **một lần** và đóng handle vừa mở (không rò ô phiên).
    fn open_listener(port: u64, deadline: u64) -> Result<u32, ()> {
        let Some(open) = call(0, 2, [1, 0, 0, 0], None, deadline) else {
            fail(b"listen", b"open", 16, None);
            return Err(());
        };
        let code = open & 0xff;
        let listener = open >> 8;
        if code != 0 {
            fail(b"listen", b"open", code, None);
            return Err(());
        }
        let Some(listened) = call(
            6,
            3,
            [u64::from(listener), port, LISTEN_BACKLOG, 0],
            None,
            deadline,
        ) else {
            close_handle(listener);
            fail(b"listen", b"listen", 16, Some(listener));
            return Err(());
        };
        let code = listened & 0xff;
        if code != 0 {
            close_handle(listener);
            fail(b"listen", b"listen", code, Some(listener));
            return Err(());
        }
        Ok(listener)
    }

    /// Phục vụ một kết nối đã `accept`: echo từng chunk tới khi peer đóng (`recv` 0 + `poll`
    /// CLOSED) hoặc hết hạn. Trả `(recv, send, timed_out)`; lỗi đã in marker + đóng handle.
    fn serve_connection(handle: u32, deadline: u64) -> Result<(u64, u64, bool), ()> {
        let mut recv_total = 0u64;
        let mut send_total = 0u64;
        loop {
            if now() >= deadline {
                close_handle(handle);
                return Ok((recv_total, send_total, true));
            }
            let Some(recv) = call(
                3,
                2,
                [u64::from(handle), RECV_CHUNK as u64, 0, 0],
                Some(BUF_CAP),
                deadline,
            ) else {
                close_handle(handle);
                fail(b"listen", b"recv", 16, Some(handle));
                return Err(());
            };
            let code = recv & 0xff;
            if code != 0 {
                close_handle(handle);
                fail(b"listen", b"recv", code, Some(handle));
                return Err(());
            }
            let count = (recv >> 8) as usize;
            if count > RECV_CHUNK {
                close_handle(handle);
                fail(b"listen", b"recv", 5, Some(handle));
                return Err(());
            }
            if count == 0 {
                // `recv` 0: chưa có dữ liệu **hoặc** peer đã đóng — `poll` bit 2 = CLOSED.
                let Some(mask_word) = call(4, 1, [u64::from(handle), 0, 0, 0], None, deadline)
                else {
                    close_handle(handle);
                    fail(b"listen", b"poll", 16, Some(handle));
                    return Err(());
                };
                if (mask_word >> 8) & 4 != 0 {
                    close_handle(handle);
                    return Ok((recv_total, send_total, false));
                }
                yield_cpu();
                continue;
            }
            // Echo đúng `count` byte vẫn nằm trong Frame buffer (như lệnh `nc` dùng lại).
            let Some(sent) = call(
                2,
                2,
                [u64::from(handle), count as u64, 0, 0],
                Some(BUF_CAP),
                deadline,
            ) else {
                close_handle(handle);
                fail(b"listen", b"send", 16, Some(handle));
                return Err(());
            };
            let code = sent & 0xff;
            if code != 0 {
                close_handle(handle);
                fail(b"listen", b"send", code, Some(handle));
                return Err(());
            }
            recv_total += count as u64;
            send_total += count as u64;
        }
    }

    /// `close(handle)` của một listener/kết nối — bỏ mã kết quả (dùng khi dọn đường lỗi/cuối).
    fn close_handle(handle: u32) {
        let _ = call(
            5,
            1,
            [u64::from(handle), 0, 0, 0],
            None,
            now().saturating_add(DEADLINE_NS),
        );
    }

    fn close_all(listeners: &[u32]) {
        for &listener in listeners {
            close_handle(listener);
        }
    }

    fn print_listen_ok(port: u64, accepted: u32, recv_total: u64, send_total: u64) {
        put(b"# shell: listen ok port=");
        put_u64(port);
        put(b" accepted=");
        put_u64(u64::from(accepted));
        put(b" recv=");
        put_u64(recv_total);
        put(b" send=");
        put_u64(send_total);
        put(b"\n");
    }
}

/// **`KT-726`** (`D2-362`) — ô cap `PowerControl` trong cspace của shell: khớp **một** nguồn với
/// kernel (`kernel/vifast-kbin-riscv64/src/proc_abi.rs` `POWER_CTRL_SLOT`; `proc_rt::build_rig`
/// đặt cap vào ô này khi dựng rig sản phẩm).
#[cfg(shell_fs)]
const POWER_CTRL_SLOT: u64 = 52;
/// Method **đã cài** của `PowerControl` (`spec/abi.toml` `[object].PowerControl`):
/// `SystemOff` = 3 (tắt máy), `SystemReset` = 4 (khởi động lại). Ba method cũ (0/1/2) vẫn
/// `unsupported` ⇒ kernel trả `NotSupported` 18.
#[cfg(shell_fs)]
const POWER_SYSTEM_OFF: u64 = 3;
#[cfg(shell_fs)]
const POWER_SYSTEM_RESET: u64 = 4;

/// **`KT-726`** — in marker **trước** rồi gọi `Call(POWER_CTRL_SLOT, method)`; QEMU `virt` tắt/
/// khởi động lại **ngay** trong lượt syscall nên hai dòng của shell + kernel là bằng chứng duy
/// nhất về phía khách (`# power: off ok` / `# power: reset ok` do **kernel** in, xem
/// `plat-riscv64/src/syscall_env.rs`). Syscall trả về (không tắt được máy) ⇒ in mã lỗi **có
/// tên**, không PANIC (ca âm "thiếu cap/hook" ⇒ `err=18`, hoặc `err=1` khi ô cap trống).
#[cfg(shell_fs)]
fn cmd_power(verb: &[u8], method: u64) {
    put(b"# shell: power ");
    put(verb);
    put(b" ok\n");
    // `MessageInfo` = `label | (length << 28)`; hai method không có tham số ⇒ length = 0.
    let r = syscall7(SYS_CALL, POWER_CTRL_SLOT, method, 0, 0, 0, 0);
    if r[0] != 0 {
        put(b"# power: ");
        put(verb);
        put(b" err=");
        put_u64(r[0]);
        put(b"\n");
    }
}

/// Chạy **một** dòng lệnh. `cwd`/`last` chỉ tồn tại ở ảnh có FS (`shell_fs`) — ảnh test không có
/// thư mục hiện tại/lịch sử nên tham số được `#[cfg]` bỏ hẳn (không sinh cảnh báo "unused").
fn run_line(
    line: &[u8],
    #[cfg(shell_fs)] cwd: &mut Cwd,
    #[cfg(shell_fs)] last: &mut [u8; MAX_LINE],
    #[cfg(shell_fs)] last_len: &mut usize,
) {
    // **KT-741** — dòng `#fs…` của hub đi thẳng tới `fsbridge` (Files có cấu trúc), trước
    // mọi đường lệnh cũ. Vắng fsbridge ⇒ `# fsreply err=NoService` (không treo).
    #[cfg(shell_fsbridge)]
    if fsbridge_dispatch(line) {
        return;
    }
    // **KT-77c**: lệnh FS của shell sản phẩm đi qua `fs_dispatch` — tách khỏi chuỗi `if/else` để
    // ảnh **không** `shell_fs` giữ nguyên chuỗi lệnh cũ (kỳ vọng harness không đổi).
    #[cfg(shell_fs)]
    if fs_dispatch(line, cwd, last, last_len) {
        return;
    }
    // **`KT-726`** (`D2-362`) — `shutdown` / `reboot`: `Call` trên cap `PowerControl` (ô 52).
    // Chỉ nhánh `shell_fs` (ảnh sản phẩm) ⇒ ảnh test/không FS giữ **6** lệnh và bảng `help` cũ.
    #[cfg(shell_fs)]
    if line == b"shutdown" {
        cmd_power(b"off", POWER_SYSTEM_OFF);
        return;
    }
    #[cfg(shell_fs)]
    if line == b"reboot" {
        cmd_power(b"reboot", POWER_SYSTEM_RESET);
        return;
    }
    // **Q-5** — `date`: epoch wall-clock lúc boot (trang IPC buffer) + `ClockRead`; đặt **ngoài**
    // `fs_dispatch` để tệp `shell_fs.rs` không phải sửa, nhưng vẫn chỉ có ở ảnh `shell_fs`
    // (ảnh test/ca âm không FS giữ **6** lệnh ⇒ kỳ vọng `help cmds=6` của harness không đổi).
    #[cfg(shell_fs)]
    if line == b"date" {
        cmd_date();
        return;
    }
    // **`Q-3b`** — `nc <ip> <port>`: client `socket.vidl` tới `netsrv` (endpoint net ô 45/48).
    #[cfg(all(shell_fs, shell_exec))]
    if starts_with(line, b"nc ") {
        netcmd::cmd_nc(&line[3..]);
        return;
    }
    // **`KT-844b`/`KT-851`** — `listen <port> [n] [port2]`: server `socket.vidl` passive-open
    // (nền `netsrv`; `port2` mở listener thứ hai trên cổng khác cùng lúc).
    #[cfg(all(shell_fs, shell_exec))]
    if line == b"listen" {
        netcmd::cmd_listen(b"");
        return;
    }
    #[cfg(all(shell_fs, shell_exec))]
    if starts_with(line, b"listen ") {
        netcmd::cmd_listen(&line[7..]);
        return;
    }
    // **KT-342**: hai lệnh chỉ có trong ELF ảnh sản phẩm bật `product-net`/`product-exec`.
    #[cfg(shell_exec)]
    if starts_with(line, b"run ") {
        cmd_run(b"run", &line[4..]);
        return;
    }
    // **KT-343** — `runfs`/`exec` là bí danh của `run` ở v1 (cùng đường nạp); v2 giữ **cùng**
    // đường kernel `Exec` nhưng in đúng tên lệnh để parity phân biệt được ba tên.
    #[cfg(shell_exec)]
    if starts_with(line, b"runfs ") {
        cmd_run(b"runfs", &line[6..]);
        return;
    }
    #[cfg(shell_exec)]
    if starts_with(line, b"exec ") {
        cmd_run(b"exec", &line[5..]);
        return;
    }
    // **`Q-12`** (`KT-731`) — `spawn <path> [args]`: tạo **tiến trình mới**, ảnh shell nguyên vẹn
    // (`run`/`runfs`/`exec` ở trên vẫn **thay** ảnh shell như cũ).
    #[cfg(shell_exec)]
    if starts_with(line, b"spawn ") {
        cmd_spawn(&line[6..]);
        return;
    }
    if starts_with(line, b"echo ") {
        put(b"# shell: echo ");
        put(&line[5..]);
        put(b"\n");
        send(ep::EVENTS_U64, EV_ECHO, [line.len() as u64, 0, 0, 0]);
    } else if line == b"help" {
        put(b"# shell: help cmds=");
        put_u64(CMDS);
        put(b"\n");
        put(b"  help | echo <text> | ps | wait <pid> | kill <pid>");
        #[cfg(shell_fs)]
        put(b" | ls [path] | cd [path] | pwd | cat <path> | write <path> <text> | time | uptime | date | sync | stat <path> | truncate <path> <size> | jobs | mkdir <path> | rm <path> | mv <src> <dst> | ln <src> <dst> | fsck | uname | history | !! | free | df | loop <n> | shutdown | reboot");
        #[cfg(all(shell_fs, shell_exec))]
        put(b" | nc <ip> <port> | listen <port> [n] [port2]");
        #[cfg(shell_exec)]
        put(b" | run <path> [args] | runfs <path> [args] | exec <path> [args]");
        #[cfg(all(shell_fs, shell_exec))]
        put(b" | spawn <path> [args]");
        put(b" | exit\n");
        send(ep::EVENTS_U64, EV_HELP, [CMDS, 0, 0, 0]);
    } else if line == b"ps" {
        cmd_ps();
    } else if starts_with(line, b"wait ") {
        if let Some(pid) = parse_u64(&line[5..]) {
            cmd_wait(pid);
        }
    } else if starts_with(line, b"kill ") {
        if let Some(pid) = parse_u64(&line[5..]) {
            cmd_kill(pid);
        }
    } else if line == b"exit" {
        put(b"# shell: exit code=0\n");
        // Kernel ghi `FaultKind::Exit{0}` vào fault_ep của shell (procsrv nhận).
        exit(0);
    } else {
        put(b"# shell: ?\n");
    }
}

// ---------------------------------------------------------------------------------------------
// **`KT-740` M3** (`D2-373`, Chặng U2) — shell là **client `term.vidl`** (`--cfg shell_termsrv`,
// `build.rs` chỉ bật khi feature `term-srv` = ảnh `product-general`; Mission `product-all`
// **không** bật ⇒ mọi mã dưới đây không compile vào `shell.elf` của Mission).
//
// * **Output**: `put(bytes)` của shell ⇒ `term.put` (chia lô ≤ `TEXT_MAX`, `Call` chờ reply
//   `unit`) qua `Endpoint` term trong cnode gốc ô **53** (khuôn A1 — kernel copy từ `termsrv`
//   ô 9), buffer = **trang IPC buffer của shell** (cap ô **51**) offset 128; `termsrv` map
//   buffer, gọi `TermSrv::handle`, `drain_output` → `DebugPutStr`.
// * **Input**: shell **không** đọc ring UART nữa — `termsrv` là consumer **duy nhất** của
//   ring (`uart_console::attach`); shell `term.get` từng lô byte. `END` ⇒ chờ `Notification`
//   ô 44 (kernel phát khi byte vào ring — `KT-474c`; Notification giữ `word` khi chưa có
//   waiter ⇒ không mất tín hiệu giữa hai lượt `get`).
// * **Fallback** (termsrv vắng — ô 53 rỗng ⇒ `Call` trả `InvalidCapability` **ngay**): `put`
//   in thẳng `DebugPutStr` (`# shell: term absent fallback=debug`) và vòng input quay lại ring
//   như ảnh cũ (`# shell: term absent fallback=ring`) — không treo, không PANIC.
// ---------------------------------------------------------------------------------------------
#[cfg(shell_termsrv)]
mod termcmd {
    use core::sync::atomic::{AtomicBool, Ordering};

    use vifast_idl::term;
    use vifast_user_abi::{peek_u64, poke_u64, set_send_caps, IPC_BUFFER_VA, SYS_CALL};

    use super::syscall7;

    /// Ô cap `Endpoint` term trong **cnode gốc** — kernel copy từ `termsrv` ô 9
    /// (`proc_termsrv::TERM_EP_SHELL_SLOT` = 53, khuôn A1; hằng nội bộ ảnh, không phải ABI boot).
    const TERM_EP: u64 = 53;
    /// Ô cap `Frame` buffer: **trang IPC buffer của shell** (`proc_boot::SHELL_BUF_SLOT` = 51).
    const BUF_CAP: u64 = 51;
    /// Offset vùng `text` trong trang IPC buffer (sau header `0..80` + vùng MR `80..560` — mọi
    /// message của shell có `length ≤ 4` nên kernel không đọc `MR4..MR63`). Cùng offset `128`
    /// với `netcmd` và `TEXT_OFF` phía `termsrv`.
    const BUF_OFF: usize = 128;
    /// Trần một request `put`/`get`: `128..512` — **không** chạm `extra caps` (`560..608`),
    /// `configure` (`608..640`) hay epoch wall-clock (`640..648`) trong cùng trang 4 KiB.
    const TEXT_MAX: usize = 384;

    /// `true` ⇔ `termsrv` phục vụ ô 53 (lần `put` đầu tiên thành công); `false` ⇒ fallback.
    static PRESENT: AtomicBool = AtomicBool::new(true);
    /// Evidence fallback chỉ in **một** lần (không ngập log mỗi `put`).
    static ABSENT_LOGGED: AtomicBool = AtomicBool::new(false);

    pub(super) fn present() -> bool {
        PRESENT.load(Ordering::Relaxed)
    }

    fn mark_absent() {
        PRESENT.store(false, Ordering::Relaxed);
        if !ABSENT_LOGGED.swap(true, Ordering::Relaxed) {
            vifast_user_abi::put(b"# shell: term absent fallback=debug\n");
        }
    }

    /// Ghi `text` vào `IPC_BUFFER_VA + BUF_OFF` (word 8 B LE; byte dư zero — trong vùng trống).
    fn write_text(bytes: &[u8]) {
        let base = IPC_BUFFER_VA + BUF_OFF as u64;
        let mut index = 0usize;
        while index < bytes.len() {
            let mut word = [0u8; 8];
            let take = (bytes.len() - index).min(8);
            word[..take].copy_from_slice(&bytes[index..index + take]);
            poke_u64(base + index as u64, u64::from_le_bytes(word));
            index += 8;
        }
    }

    /// Đọc `out.len()` byte `text` từ `IPC_BUFFER_VA + BUF_OFF` (word 8 B LE).
    fn read_text(out: &mut [u8]) {
        let base = IPC_BUFFER_VA + BUF_OFF as u64;
        let mut index = 0usize;
        while index < out.len() {
            let word = peek_u64(base + index as u64).to_le_bytes();
            let take = (out.len() - index).min(8);
            out[index..index + take].copy_from_slice(&word[..take]);
            index += 8;
        }
    }

    /// `MessageInfo` của reply (kernel trả ở `r[2]`) có phải reply `put` (`unit`) hợp lệ không.
    fn put_reply_ok(raw_info: u64) -> bool {
        let label = (raw_info & u64::from(term::LABEL_MASK)) as u32;
        let length = ((raw_info >> term::INFO_LENGTH_SHIFT) & 0x7f) as u8;
        term::decode_put_reply(label, length).is_some()
    }

    /// `term.put`: chia lô ≤ [`TEXT_MAX`], `Call` **chờ reply `unit`** để giữ thứ tự output.
    /// Termsrv vắng ⇒ in thẳng `DebugPutStr` (không mất chữ) + evidence một lần.
    pub(super) fn put_txt(bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        if !present() {
            vifast_user_abi::put(bytes);
            return;
        }
        let mut sent = 0usize;
        while sent < bytes.len() {
            let end = (sent + TEXT_MAX).min(bytes.len());
            let chunk = &bytes[sent..end];
            write_text(chunk);
            set_send_caps(&[BUF_CAP]);
            let (raw, mr) = term::encode_put(chunk.len() as u32);
            let r = syscall7(SYS_CALL, TERM_EP, raw, mr[0], mr[1], mr[2], mr[3]);
            if r[0] != 0 {
                mark_absent();
                vifast_user_abi::put(&bytes[sent..]);
                return;
            }
            if !put_reply_ok(r[2]) {
                // Reply không khớp stub `put` — fail-soft: in nốt phần còn lại thẳng.
                vifast_user_abi::put(&bytes[sent..]);
                return;
            }
            sent = end;
        }
    }

    /// `term.get`: gửi `len = out.len()` (≤ [`TEXT_MAX`]), đọc reply `status | value << 8`.
    /// * `Ok((0, n))` — `n` byte input đã chép vào `out[..n]`;
    /// * `Ok((1, 0))` — `END` (chưa có byte nào);
    /// * `Ok((2, 0))` — `ERR` (đã in evidence);
    /// * `Err(())` — tầng IPC lỗi (termsrv vắng) ⇒ caller rơi về ring.
    pub(super) fn get_txt(out: &mut [u8]) -> Result<(u32, usize), ()> {
        if out.is_empty() {
            return Ok((1, 0));
        }
        let len = out.len().min(TEXT_MAX);
        set_send_caps(&[BUF_CAP]);
        let (raw, mr) = term::encode_get(len as u32);
        let r = syscall7(SYS_CALL, TERM_EP, raw, mr[0], mr[1], mr[2], mr[3]);
        if r[0] != 0 {
            mark_absent();
            return Err(());
        }
        let label = (r[2] & u64::from(term::LABEL_MASK)) as u32;
        let length = ((r[2] >> term::INFO_LENGTH_SHIFT) & 0x7f) as u8;
        let rmr = [r[3], r[4], r[5], r[6]];
        let Some(word) = term::decode_get_reply(label, length, &rmr) else {
            vifast_user_abi::put(b"# shell: term get badreply\n");
            return Ok((2, 0));
        };
        let status = word & 0xff;
        let value = (word >> 8) & 0x00FF_FFFF;
        if status == 0 {
            let n = (value as usize).min(len);
            read_text(&mut out[..n]);
            Ok((0, n))
        } else if status == 1 {
            Ok((1, 0))
        } else {
            vifast_user_abi::put(b"# shell: term get err=2\n");
            Ok((2, 0))
        }
    }
}

/// **`KT-740` M3** — `put` của shell đi qua `term.vidl`: mọi output (banner, `# shell: …`,
/// prompt `shell>`) là `term.put` → `termsrv` → `DebugPutStr`; termsrv vắng ⇒ `DebugPutStr`
/// thẳng (fallback, evidence một lần). Ảnh Mission không bật cfg ⇒ `put` là shim như cũ.
#[cfg(shell_termsrv)]
fn put(bytes: &[u8]) {
    termcmd::put_txt(bytes);
}

/// **`KT-841a`** — kết quả nạp một byte vào dòng lệnh (thuần, host-test được — không syscall).
#[cfg(shell_termsrv)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LineEvent {
    /// Byte đã vào dòng (hoặc bị bỏ vì dòng quá dài đã báo).
    Stored,
    /// Gặp `\n`: `line[..*len]` là một lệnh hoàn chỉnh.
    Execute,
    /// Vượt `MAX_LINE` lần đầu trong dòng: in cảnh báo một lần.
    Overflow,
    /// Gặp `Ctrl-C` (`0x03`): dòng bị xoá, caller in xác nhận + prompt, **không** chạy.
    Cancel,
}

/// **`KT-841a`** — máy trạng thái **một byte** của dòng lệnh (tách khỏi vòng `feed_input` để
/// test host gọi đúng mã sản phẩm, không chép lại logic).
#[cfg(shell_termsrv)]
fn line_edit(
    byte: u8,
    line: &mut [u8; MAX_LINE],
    len: &mut usize,
    overflowed: &mut bool,
) -> LineEvent {
    if byte == 0x03 {
        // **`KT-841a`** — `Ctrl-C` (`0x03`): xoá dòng đang nhập, kể cả cờ quá dài; byte sau
        // `0x03` (vd `foo\x03echo ok\n`) bắt đầu dòng mới như bình thường.
        *len = 0;
        *overflowed = false;
        LineEvent::Cancel
    } else if byte == b'\n' {
        LineEvent::Execute
    } else if *len < MAX_LINE {
        line[*len] = byte;
        *len += 1;
        LineEvent::Stored
    } else if !*overflowed {
        *overflowed = true;
        LineEvent::Overflow
    } else {
        LineEvent::Stored
    }
}

/// **`KT-841a`** — vòng xử lý `bytes` của dòng lệnh, **thuần**: mọi tác dụng đi qua `run`
/// (chạy lệnh) và `out` (in). Mã sản phẩm (`feed_input`) truyền `run_line`/`put`; host test
/// truyền closure ghi lại lệnh đã chạy + output — cùng một vòng, không cần syscall.
#[cfg(shell_termsrv)]
fn feed_bytes<R, O>(
    bytes: &[u8],
    line: &mut [u8; MAX_LINE],
    len: &mut usize,
    overflowed: &mut bool,
    mut run: R,
    mut out: O,
) where
    R: FnMut(&[u8]),
    O: FnMut(&[u8]),
{
    for byte in bytes {
        match line_edit(*byte, line, len, overflowed) {
            LineEvent::Stored => {}
            LineEvent::Execute => {
                run(&line[..*len]);
                *len = 0;
                *overflowed = false;
                out(b"shell>\n");
            }
            LineEvent::Overflow => out(b"# shell: dong qua dai\n"),
            LineEvent::Cancel => {
                // **`KT-841a`** — xác nhận huỷ + prompt lại (khuôn `# shell: …`/`shell>` của
                // ảnh); KHÔNG gọi `run` ⇒ dòng bị huỷ không bao giờ chạy.
                out(b"# shell: huy dong\n");
                out(b"shell>\n");
            }
        }
    }
}

/// **`KT-740` M3** — nạp `bytes` (từ `term.get` hoặc ring fallback) vào dòng lệnh: ghép tới
/// `\n` → `run_line`, ghi `history` **sau** lệnh, in prompt `shell>` qua `put` (khuôn vòng cũ).
/// **`KT-841a`** — thân chuyển vào [`feed_bytes`] (host-test được), wrapper này chỉ nối
/// `run_line` + lịch sử + `put`.
#[cfg(all(shell_termsrv, shell_fs))]
fn feed_input(
    bytes: &[u8],
    line: &mut [u8; MAX_LINE],
    len: &mut usize,
    overflowed: &mut bool,
    cwd: &mut Cwd,
    last: &mut [u8; MAX_LINE],
    last_len: &mut usize,
) {
    feed_bytes(
        bytes,
        line,
        len,
        overflowed,
        |cmd| {
            run_line(cmd, cwd, last, last_len);
            if !cmd.is_empty() {
                let is_bang = cmd.len() == 2 && cmd[0] == b'!' && cmd[1] == b'!';
                let is_history = cmd.len() == 7 && cmd == b"history";
                if !is_bang && !is_history {
                    last[..cmd.len()].copy_from_slice(cmd);
                    *last_len = cmd.len();
                }
            }
        },
        put,
    );
}

/// **`KT-841a`** — biến thể không `shell_fs` (ảnh test/không FS): cùng [`feed_bytes`], không
/// có `cwd`/`last`.
#[cfg(all(shell_termsrv, not(shell_fs)))]
fn feed_input(bytes: &[u8], line: &mut [u8; MAX_LINE], len: &mut usize, overflowed: &mut bool) {
    feed_bytes(bytes, line, len, overflowed, |cmd| run_line(cmd), put);
}

#[no_mangle]
pub extern "C" fn _start() -> ! {
    // **`KT-740` M3** — nhánh `shell_termsrv`: lời `Call` đầu tiên là `put` banner ⇒ header IPC
    // buffer phải có **receive window hợp lệ** trước đó (kernel kiểm 4 CPTR khi gửi). Ảnh
    // Mission không bật cfg ⇒ dòng này không compile (0 đổi).
    #[cfg(shell_termsrv)]
    vifast_user_abi::set_recv_window([1, 2, 3, 5]);
    put(b"# shell: up cmds=help/echo/ps/wait/kill");
    #[cfg(shell_fs)]
    put(b"/ls/cd/pwd/cat/write/time/uptime/date/sync/stat/truncate/jobs");
    #[cfg(shell_fs)]
    put(b"/mkdir/rm/mv/ln/fsck/uname/free/df/loop");
    // **`KT-726`** (`D2-362`) — hai lệnh điện nguồn (cap `PowerControl` ô 52).
    #[cfg(shell_fs)]
    put(b"/shutdown/reboot");
    #[cfg(shell_exec)]
    put(b"/run/runfs/exec");
    #[cfg(all(shell_fs, shell_exec))]
    put(b"/spawn");
    #[cfg(all(shell_fs, shell_exec))]
    put(b"/nc/listen");
    put(b"/exit\n");
    put(b"# shell: input=ring va=0x");
    put_hex(VA_CON_RING);
    put(b"\n");
    // KT-77b: prompt của shell. In **một dòng riêng** (`shell>\n`, không phải tiền tố `shell> `
    // cùng dòng) để mọi dòng kết quả `# shell: …` vẫn bắt đầu ở cột 0 — kịch bản parity
    // (`spec/v1-parity.toml`, `expect` dạng `^# shell: …$`) so khớp theo dòng.
    put(b"shell>\n");
    // **`Q-3b`** — header IPC buffer của shell phải có **receive window hợp lệ** trước lời
    // `NBSend` đầu tiên: kernel đọc window/send-caps từ trang này mỗi lần gửi (kể cả cap
    // `Frame` của `socket.vidl`). Bốn ô 1/2/3/5 là endpoint thật của bố cục `proc_abi`.
    #[cfg(all(shell_fs, shell_exec))]
    vifast_user_abi::set_recv_window([1, 2, 3, 5]);
    // **`KT-740` M3** — nhánh Mission/ảnh không `shell_termsrv`: vòng ring cũ **nguyên văn**
    // (cùng khuôn bytecode — `product-all` 0 đổi đường đi).
    #[cfg(not(shell_termsrv))]
    {
        let ring = Ring::new(Shm { base: VA_CON_RING });
        // Ring do **kernel** khởi tạo (header KT-69); shell chỉ mở/kiểm.
        if ring.open().is_err() {
            put(b"# shell: ring open FAIL\n");
            exit(90)
        }
        let mut words = [0u64; 4];
        let mut line = [0u8; MAX_LINE];
        let mut len = 0usize;
        // **KT-137**: thư mục hiện tại của shell — sống **trong** `_start` (không `static mut`), bắt
        // đầu ở gốc `/` như v1.
        #[cfg(shell_fs)]
        let mut cwd = Cwd::root();
        // **KT-343** — lịch sử **một** dòng cho `history`/`!!`. Không lưu chính `history`/`!!`
        // (lệnh ảo) để `!!` luôn chạy lại một lệnh thật.
        #[cfg(shell_fs)]
        let mut last = [0u8; MAX_LINE];
        #[cfg(shell_fs)]
        let mut last_len = 0usize;
        // KT-103: cờ "dòng này đã báo quá dài" — trước đây mỗi byte vượt `MAX_LINE` in **một** dòng
        // cảnh báo ⇒ một dòng dài một nghìn byte in gần một nghìn dòng, làm ngập log và làm chậm
        // UART. Nay báo **một lần** cho mỗi dòng.
        let mut overflowed = false;
        loop {
            match ring.recv(&mut words) {
                Ok(()) => {
                    let mut slot = [0u8; 24];
                    let count = conchan::unpack(&words, &mut slot);
                    if count == 0 {
                        put(b"# shell: slot hong\n");
                        exit(91)
                    }
                    for byte in &slot[..count] {
                        if *byte == b'\n' {
                            run_line(
                                &line[..len],
                                #[cfg(shell_fs)]
                                &mut cwd,
                                #[cfg(shell_fs)]
                                &mut last,
                                #[cfg(shell_fs)]
                                &mut last_len,
                            );
                            // **KT-343**: ghi lịch sử **sau** khi lệnh chạy (lệnh hiện tại chưa nằm
                            // trong `last` lúc `history` in). `history`/`!!` là lệnh ảo ⇒ không ghi.
                            #[cfg(shell_fs)]
                            if len > 0 {
                                let is_bang = len == 2 && line[0] == b'!' && line[1] == b'!';
                                let is_history = len == 7 && &line[..7] == b"history";
                                if !is_bang && !is_history {
                                    last[..len].copy_from_slice(&line[..len]);
                                    last_len = len;
                                }
                            }
                            len = 0;
                            overflowed = false;
                            // Prompt sau **mỗi** dòng lệnh (kể cả dòng sai) — trừ khi `run_line`
                            // đã `exit` (không trả về).
                            put(b"shell>\n");
                        } else if len < MAX_LINE {
                            line[len] = *byte;
                            len += 1;
                        } else if !overflowed {
                            // Dòng quá dài: bỏ phần dư, không tràn buffer — báo **một lần** mỗi dòng.
                            overflowed = true;
                            put(b"# shell: dong qua dai\n");
                        }
                    }
                }
                // **`KT-474c`** — ảnh General: chờ **ngắt UART thật** qua `Notification` (kernel phát
                // tín hiệu **ngoài** handler khi đẩy byte); ảnh khác giữ `Yield` (0 đổi byte).
                Err(ERR_EMPTY) => {
                    #[cfg(shell_uart_ntfn)]
                    {
                        let _ = vifast_user_abi::recv(NTFN_SLOT, REPLY_NONE);
                    }
                    #[cfg(not(shell_uart_ntfn))]
                    yield_cpu();
                }
                Err(_) => {
                    put(b"# shell: ring loi\n");
                    exit(92)
                }
            }
        }
    }

    // **`KT-740` M3** — nhánh `shell_termsrv`: input đi qua `term.vidl` (`get`); **không**
    // `ring.open()`/`ring.recv` trên đường bình thường — `termsrv` là consumer duy nhất của
    // ring UART. Termsrv vắng (`Err` từ `get`) ⇒ rơi về vòng ring cũ (fallback có tên).
    #[cfg(shell_termsrv)]
    {
        let mut line = [0u8; MAX_LINE];
        let mut len = 0usize;
        #[cfg(shell_fs)]
        let mut cwd = Cwd::root();
        #[cfg(shell_fs)]
        let mut last = [0u8; MAX_LINE];
        #[cfg(shell_fs)]
        let mut last_len = 0usize;
        let mut overflowed = false;
        if termcmd::present() {
            let mut inbuf = [0u8; MAX_LINE];
            loop {
                match termcmd::get_txt(&mut inbuf) {
                    Ok((0, n)) => feed_input(
                        &inbuf[..n],
                        &mut line,
                        &mut len,
                        &mut overflowed,
                        #[cfg(shell_fs)]
                        &mut cwd,
                        #[cfg(shell_fs)]
                        &mut last,
                        #[cfg(shell_fs)]
                        &mut last_len,
                    ),
                    Ok((1, _)) => {
                        // `END` — chờ `Notification` UART RX (`KT-474c`; Notification giữ `word`
                        // khi chưa có waiter ⇒ tín hiệu phát giữa hai lượt `get` không mất).
                        // **`KT-829`** (`shell_desktop`): phím vật lý đến qua `virtio-keyboard`
                        // ở `termsrv` (poll mỗi vòng serve), không qua IRQ UART ⇒ **không**
                        // chặn Notification (không ai phát tín hiệu cho phím đồ hoạ); thay bằng
                        // `yield` rồi `get` lại — mỗi `get` lại đánh thức `termsrv`.
                        #[cfg(all(shell_uart_ntfn, not(shell_desktop)))]
                        {
                            let _ = vifast_user_abi::recv(NTFN_SLOT, REPLY_NONE);
                        }
                        #[cfg(any(not(shell_uart_ntfn), shell_desktop))]
                        yield_cpu();
                    }
                    Ok(_) => {
                        // `ERR` — termsrv đã in evidence; nhường lượt rồi `get` lại.
                        yield_cpu();
                    }
                    Err(()) => {
                        put(b"# shell: term absent fallback=ring\n");
                        break;
                    }
                }
            }
        }
        // Fallback: termsrv vắng — vòng ring cũ (khuôn `not(shell_termsrv)`), có tên.
        let ring = Ring::new(Shm { base: VA_CON_RING });
        if ring.open().is_err() {
            put(b"# shell: ring open FAIL\n");
            exit(90)
        }
        let mut words = [0u64; 4];
        loop {
            match ring.recv(&mut words) {
                Ok(()) => {
                    let mut slot = [0u8; 24];
                    let count = conchan::unpack(&words, &mut slot);
                    if count == 0 {
                        put(b"# shell: slot hong\n");
                        exit(91)
                    }
                    feed_input(
                        &slot[..count],
                        &mut line,
                        &mut len,
                        &mut overflowed,
                        #[cfg(shell_fs)]
                        &mut cwd,
                        #[cfg(shell_fs)]
                        &mut last,
                        #[cfg(shell_fs)]
                        &mut last_len,
                    );
                }
                Err(ERR_EMPTY) => {
                    #[cfg(shell_uart_ntfn)]
                    {
                        let _ = vifast_user_abi::recv(NTFN_SLOT, REPLY_NONE);
                    }
                    #[cfg(not(shell_uart_ntfn))]
                    yield_cpu();
                }
                Err(_) => {
                    put(b"# shell: ring loi\n");
                    exit(92)
                }
            }
        }
    }
}

#[cfg(not(test))]
#[panic_handler]
fn panic(_info: &core::panic::PanicInfo<'_>) -> ! {
    // Panic U-mode không phục hồi; thoát 99 để kernel đỏ (không giả xanh).
    exit(99)
}

/// **`KT-841a`** — test host của nhánh `shell_termsrv` (`cargo test --bin shell` với
/// `RUSTFLAGS="--cfg shell_termsrv"`). Gọi **đúng** [`feed_bytes`] của sản phẩm, thay
/// `run_line`/`put` bằng closure ghi lại ⇒ không syscall, không cần ảnh/QEMU.
#[cfg(all(test, shell_termsrv))]
mod tests {
    use super::*;

    /// Một lần chạy `feed_bytes` với `bytes`, trả `(các lệnh đã chạy, output đã in)`.
    fn run_feed(bytes: &[u8]) -> (Vec<Vec<u8>>, Vec<u8>) {
        let mut line = [0u8; MAX_LINE];
        let mut len = 0usize;
        let mut overflowed = false;
        let mut ran = Vec::new();
        let mut out = Vec::new();
        feed_bytes(
            bytes,
            &mut line,
            &mut len,
            &mut overflowed,
            |cmd| ran.push(cmd.to_vec()),
            |text| out.extend_from_slice(text),
        );
        (ran, out)
    }

    #[test]
    fn ctrl_c_huy_dong_va_chi_chay_phan_sau() {
        // Bytes đến **cùng một lô** (`term.get` trả nhiều byte): `foo` bị Ctrl-C xoá, phần
        // `echo ok` sau `0x03` phải thành dòng mới và chạy — `foo` không bao giờ chạy.
        let (ran, out) = run_feed(b"foo\x03echo ok\n");
        assert_eq!(
            ran,
            vec![b"echo ok".to_vec()],
            "chỉ `echo ok` được chạy; `foo` bị huỷ, không gộp thành `foo\\x03echo ok`"
        );
        assert_eq!(
            out, b"# shell: huy dong\nshell>\nshell>\n",
            "Ctrl-C in xác nhận + prompt lại, rồi prompt sau dòng `echo ok`"
        );
    }

    #[test]
    fn ctrl_c_nhieu_lan_xoa_sach_dong() {
        let (ran, out) = run_feed(b"ab\x03cd\x03ef\n");
        assert_eq!(ran, vec![b"ef".to_vec()], "chỉ phần sau Ctrl-C cuối chạy");
        assert_eq!(
            out,
            b"# shell: huy dong\nshell>\n# shell: huy dong\nshell>\nshell>\n"
        );
    }
}
