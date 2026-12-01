// SPDX-License-Identifier: Apache-2.0 OR MIT
//! **`KT-420c` (`D2-269` Q2/Q3)** — `exec_at()`: U-mode yêu cầu **nạp một ảnh ELF** vào một
//! `VSpace` đích qua invocation `Tcb.Exec` (method **16** của object `Tcb`).
//!
//! # Vì sao **không** có `exec(path)` ở đây
//!
//! `D2-269` Q3 chốt: chữ ký `Tcb.Exec` **chỉ** nhận `elf_frame` (cap `Frame` chứa byte ELF) +
//! `vspace` + `entry_arg?`; `path` là việc của **FS U-mode** (`KT-422`/`KT-422b`) — kernel không
//! đọc tệp. `exec(path)` (đọc tệp qua `fssrv` rồi gọi `exec_at`) để `KT-422b`.
//!
//! # Hợp đồng (một nguồn: `spec/abi.toml`)
//!
//! | MR | Giá trị | Nghĩa |
//! |---|---|---|
//! | — | `tcb` (cap của `Call`) | cap `Tcb` của tiến trình được `exec` |
//! | `MR0` | CPTR `Frame` | ảnh ELF (kernel đọc PA của Frame) |
//! | `MR1` | CPTR `VSpace` | VSpace **đích** (kernel cấp Frame + map vào đây) |
//! | `MR2` | `entry_arg?` | giá trị `a0` của ảnh mới (`length = 3`; bỏ ⇒ `length = 2`) |
//!
//! Trả `Ok(entry)` = `a1` của kernel (đúng `TcbData.entry`); `Err(code)` = `a0` (1..19 — mã lỗi
//! `[error]`), ví dụ `WxViolation` **4**, `InvalidArgument` **5**, `NotEnoughMemory` **9**,
//! `AlreadyMapped` **10**, `NotSupported` **18** (arch chưa có bố cục ảnh user: aarch64/x86_64).
//!
//! Tệp **0 `unsafe`** (crate đã `#![forbid(unsafe_code)]`): toàn bộ `ecall`/`svc`/`int 0x80` nằm
//! trong shim [`vifast_user_abi`].

use vifast_user_abi::{call, info};

/// Method **16** của object `Tcb` (`spec/abi.toml` `[object].Tcb`).
///
/// Vì sao là hằng **chép tay**: shim `vifast_user_abi` **không** phụ thuộc crate nào (mọi ảnh
/// U-mode link nó, kể cả `hello.elf` 33 dòng) nên không kéo `vifast-abi` vào ảnh; còn `vifast-rt`
/// là crate **tuỳ chọn** (chỉ ảnh chọn dùng). Cùng khuôn các `EP_*` của `proc_abi.rs` — máy kiểm
/// `check-boot-abi.py` canh bản sao; giá trị dưới đây khớp `vifast_abi::TCB_EXEC`.
pub const EXEC_METHOD: u32 = 16;

/// Nạp ảnh ELF trong `elf_frame` vào `vspace` cho TCB `tcb`, `entry_arg` (nếu có) vào `a0` của ảnh
/// mới. Trả **entry** đã dùng (`a1` của kernel).
///
/// `tcb`/`elf_frame`/`vspace` là **CPTR** trong CSpace **caller** (cap `Tcb` là cap của `Call`,
/// hai cap kia là `MR0`/`MR1`).
///
/// # Lỗi
///
/// `Err(a0)` với `a0` là mã `[error]` (1..19). Hàm **không** đoán nghĩa: mã nào kernel trả, trả
/// nguyên.
pub fn exec_at(tcb: u64, elf_frame: u64, vspace: u64, entry_arg: Option<u64>) -> Result<u64, u64> {
    let (length, arg) = match entry_arg {
        Some(value) => (3u8, value),
        None => (2u8, 0),
    };
    // `caps = 0`, `no_reply = false` — invocation, không chuyển cap (`D2-99(g)`).
    let raw_info = info(EXEC_METHOD, 0, false, length);
    let reply = call(tcb, raw_info, [elf_frame, vspace, arg, 0]);
    if reply[0] == 0 {
        Ok(reply[1])
    } else {
        Err(reply[0])
    }
}

#[cfg(test)]
mod tests {
    //! Test host **thuần** (không gọi syscall): đóng gói `MessageInfo`/MR của `exec_at`.

    use super::{exec_at, EXEC_METHOD};
    use vifast_user_abi::{info, info_label, info_length};

    /// `MessageInfo` của `exec_at` phải đúng `label = 16`, `caps = 0`, `no_reply = false`, và
    /// `length` = 2 (không `entry_arg`) hoặc 3 (có) — layout `spec/abi.toml` `[message_info]`.
    #[test]
    fn dong_goi_message_info() {
        let with = info(EXEC_METHOD, 0, false, 3);
        assert_eq!(info_label(with), 16);
        assert_eq!(info_length(with), 3);
        let without = info(EXEC_METHOD, 0, false, 2);
        assert_eq!(info_label(without), 16);
        assert_eq!(info_length(without), 2);
        // `exec_at` là wrapper mỏng: hằng số method khớp hằng của spec (`vifast_abi` nếu có
        // trong cây test; không thì đối chiếu số 16 ở trên).
        assert_eq!(EXEC_METHOD, 16);
    }

    /// Chữ ký **không** nhận `path` (`D2-269` Q3): kiểm bằng kiểu — gọi với `None`/`Some` vẫn
    /// biên dịch, còn tham số chuỗi thì **không** (kiểm ở mức API, không cần chạy syscall).
    #[test]
    fn khong_co_tham_so_path() {
        let f: fn(u64, u64, u64, Option<u64>) -> Result<u64, u64> = exec_at;
        // Không có `path`: `exec_at` là **con trỏ hàm mảnh** (đúng 1 từ), không phải closure/struct
        // mang chuỗi — nếu ai thêm tham số `path`/capture, kiểu sẽ đổi và test này đỏ ngay.
        assert_eq!(
            core::mem::size_of_val(&f),
            core::mem::size_of::<fn(u64, u64, u64, Option<u64>) -> Result<u64, u64>>()
        );
        assert_eq!(
            core::mem::size_of::<fn(u64, u64, u64, Option<u64>) -> Result<u64, u64>>(),
            core::mem::size_of::<usize>()
        );
    }
}
