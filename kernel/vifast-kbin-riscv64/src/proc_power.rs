// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-726`** (`D2-362`) — cấp cap `PowerControl` (object `16`) cho **shell sản phẩm** để hai
//! lệnh `shutdown`/`reboot` gọi `Call(cap, label = SystemOff|SystemReset)`.
//!
//! # Vì sao tệp riêng (không nằm trong `proc_rt.rs`)
//!
//! `proc_rt.rs` đã ở sát trần **R1** (≤ 1.500 dòng/tệp, luật cấu trúc của `vifast check`); thêm
//! khối cấp cap + chú thích vào đó là vượt trần. Tệp này cũng chỉ tồn tại ở ảnh có
//! `product-shell` (cùng `#[cfg]` với `mod proc_rt` ở `main.rs`) nên **không** ảnh hưởng ảnh
//! `ktest`/không shell (`D2-08`: ảnh sản phẩm không link harness, ảnh kiểm không mang mã sản phẩm).
//!
//! # Vì sao `add_kernel_object` (KHÔNG `Untyped.Retype`)
//!
//! Quyền tắt/khởi động lại máy là **đặc quyền**: nếu userland tự `Retype` được `PowerControl` thì
//! bất kỳ tiến trình nào có một `Untyped` cũng tắt được hệ thống. Cùng lập luận đã chốt cho
//! `IrqControl` (`D2-269` Q2): object **chỉ** kernel dựng, cap gốc do kernel giữ rồi đặt vào
//! CSpace của tiến trình được cấp. Đường mô hình cũng **không** mở: `Machine::retype` từ chối
//! `PowerControl` (`ObjType::fixed_size() == None`) nên không có cửa phụ nào.
//!
//! # Ô cap
//!
//! [`crate::proc_abi::POWER_CTRL_SLOT`] (`52`) — ô trống đầu tiên sau bố cục cspace hiện tại của
//! ảnh sản phẩm (`0..=14`, `18/21/22/28/30..34`, `35..=39`, `44`, `45..=48`, `51`); cnode gốc có
//! `64` ô. Phía U-mode, `user/programs/shell.rs` giữ **cùng** số `52` (không link crate kernel);
//! lệch số ⇒ lời gọi trả `InvalidCapability` **chứ không** PANIC, và `test/boot/power.sh` bắt
//! được ngay ở dòng `# power: off err=`.

use vifast_core::{ObjId, ObjType};
use vifast_plat_riscv64::KernelMachine;

use crate::proc_abi::POWER_CTRL_SLOT;

/// Dựng **một** object `PowerControl` và đặt cap (đủ bốn quyền) vào ô [`POWER_CTRL_SLOT`] của
/// cnode gốc `root` — gọi **một lần** trong `proc_rt::build_rig` trước khi chạy shell.
///
/// # Panics
/// Bảng object/cap đầy, hoặc ô `52` đã bị chiếm — cả hai là **lỗi bố cục** (dựng rig), không
/// phải lỗi lúc chạy của U-mode, nên panic có tên là đúng (cùng khuôn các `expect` khác của
/// `build_rig`).
pub(crate) fn grant_shell_power(m: &mut KernelMachine, root: ObjId) {
    // `add_kernel_object` trả `ObjId`; `put_cap` cần `CapId` ⇒ cap gốc qua `root_cap`
    // (cùng khuôn `add_untyped`/`root_cap` của `main.rs`).
    let obj = m.add_kernel_object(ObjType::PowerControl);
    let cap = m.root_cap(obj);
    m.put_cap(root, POWER_CTRL_SLOT, cap)
        .expect("KT-726: cap PowerControl (o 52)");
}
