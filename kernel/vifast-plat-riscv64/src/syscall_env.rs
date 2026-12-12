// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-726`** (`D2-362`, **`Q-6b`**) — **điện nguồn** của riscv64 QEMU `virt`: thi hành
//! `PowerControl.{SystemOff,SystemReset}` (object 16, method 3/4) đã được core cho phép.
//!
//! # Một đường: **SBI SRST**
//!
//! `ecall` SBI SRST — `EID = 0x53525354` ("SRST"), `FID = 0` (`system_reset`),
//! `a0` = `0` (shutdown) / `1` (cold reboot), `a1 = 0` (reset reason = none). OpenSBI của QEMU
//! `virt` (`v1.8.1`, SBI `3.0`) khai **`srst`** trong `Standard SBI Extensions` và nối nó vào
//! `syscon-poweroff`/`syscon-reboot` của máy ảo ⇒ shutdown làm QEMU **thoát mã 0**, cold reboot
//! làm máy **reset thật** (boot lại từ đầu; runner `test/boot/power.sh` không dùng `-no-reboot`).
//!
//! **`Q-6b`** — đường MMIO `sifive,test` tại `0x0010_0000` (ghi `0x5555`/`0x7777`) **đã bỏ hoàn
//! toàn**: leaf 4 KiB của nó trong bảng trang S-mode chiếm `root[0]`/level-1 `0` — đúng ô mà
//! `ktest` dùng cho scratch mapping (`mmu::map_scratch_4k`, TAP 37/65..71 và `ktest-guard` 3/4) ⇒
//! `map_scratch_4k` fail-closed (`false`) và 9 TAP đỏ. Từ nay kernel **không map thêm trang MMIO
//! nào** cho điện nguồn; bố cục bảng trang guard/sum giữ nguyên.
//!
//! # Kiểm "SRST có được hỗ trợ" (fail-closed)
//!
//! Trước khi gọi, [`sbi_probe`] hỏi SBI Base extension (`EID = 0x10`, `FID = 3`
//! `probe_extension`) với `a0 = SRST_EID`: giá trị trả (`a1` của `sbiret`, `0` ⇔ firmware
//! **không** có SRST). Khi đó (hoặc khi `system_reset` trả mã lỗi khác `0`) hàm in **một** dòng **có tên**
//! `# power: <off|reset> err=no-device` rồi trả `NotSupported` **18** — fail-closed, **không**
//! PANIC, không đoán (D2-53 Q11). Trên `virt` đường này **không** xảy ra (đo ở
//! `test/boot/power.sh`; log QEMU có `Runtime SBI Version : 3.0` + `srst`).
//!
//! # Biên giới D2-83/D2-17
//!
//! `ecall` SBI **chỉ** ở crate `vifast-plat-*` (danh sách đóng `unsafe`); core quyết định quyền
//! qua [`vifast_core::syscall::SyscallEnv::power`] và không biết gì về SBI/firmware.
//!
//! # Vì sao marker in **trước** khi gọi
//!
//! `system_reset` làm QEMU thoát/reset **ngay** — mọi byte in **sau** đó có thể không bao giờ ra
//! khỏi bộ đệm serial. Vì vậy dòng `# power: off ok` / `# power: reset ok` in **trước** lệnh
//! `ecall`: đó là bằng chứng "đã tới đích", còn việc máy tắt/khởi động lại được đo bằng **mã
//! thoát QEMU** + số dòng `# k3 image=product` (xem `test/boot/power.sh`).

use core::arch::asm;

/// Lỗi ABI `NotSupported` 18 (`spec/abi.toml` `[errors]`) — nền tảng không có đường điện nguồn.
pub const ERR_NOT_SUPPORTED: u64 = 18;

/// Loại reset của SBI SRST: `0` = shutdown, `1` = cold reboot.
const SRST_SHUTDOWN: usize = 0;
const SRST_COLD_REBOOT: usize = 1;
/// `EID`/`FID` của SBI SRST (v0.3/2.0) — `EID` = "SRST" ASCII, `FID 0` = `system_reset`.
const SRST_EID: usize = 0x5352_5354;
const SRST_FID: usize = 0;

/// `EID` SBI Base extension và `FID 3` = `probe_extension` (SBI v0.2 §4.1).
const SBI_EXT_BASE: usize = 0x10;
const SBI_BASE_PROBE_EXTENSION: usize = 3;

/// `true` ⇔ firmware **có** extension `eid` (`probe_extension` trả giá trị khác `0`).
///
/// **SBI `sbiret`**: `a0` = mã lỗi, `a1` = **giá trị** — nên probe phải đọc `a1` (đọc `a0` sẽ
/// luôn thấy `0` = `SBI_SUCCESS` và hoá ra "không hỗ trợ" một cách sai). `0` cũng là câu trả lời
/// khi extension Base không tồn tại: cả hai trường hợp đều là "không có SRST" và đường điện
/// nguồn phải fail-closed.
fn sbi_probe(eid: usize) -> bool {
    let error: usize;
    let value: usize;
    // SAFETY: `ecall` SBI Base hợp lệ (OpenSBI nạp trước khi vào S-mode); SBI ghi `a0`/`a1` (mã
    // lỗi + giá trị) nên cả hai được khai `lateout`; `a6` = FID, `a7` = EID theo SBI v2.0.
    unsafe {
        asm!(
            "ecall",
            in("a7") SBI_EXT_BASE,
            in("a6") SBI_BASE_PROBE_EXTENSION,
            in("a0") eid,
            lateout("a0") error,
            lateout("a1") value,
            options(nostack),
        );
    }
    error == 0 && value != 0
}

/// `SBI SRST` — trả mã lỗi `a0` của SBI (`0` = thành công; khác `0` = lỗi, máy **không** đổi
/// trạng thái; `-2` = extension không được hỗ trợ).
fn sbi_srst(reset_type: usize) -> usize {
    let error: usize;
    // SAFETY: `ecall` SBI hợp lệ (OpenSBI nạp trước khi vào S-mode); SBI ghi `a0`/`a1` nên cả hai
    // được khai `lateout`; `a6` = FID, `a7` = EID theo SBI v2.0.
    unsafe {
        asm!(
            "ecall",
            in("a7") SRST_EID,
            in("a6") SRST_FID,
            in("a0") reset_type,
            in("a1") 0usize, // reset_reason = none
            lateout("a0") error,
            lateout("a1") _,
            options(nostack),
        );
    }
    error
}

/// In marker + tắt máy. **Không trả về** trên `virt` (QEMU thoát mã 0).
///
/// `Err(18)` ⇔ firmware không có SRST **hoặc** `system_reset` trả lỗi — in dòng **có tên**
/// `# power: off err=no-device` trước khi trả.
pub fn power_off() -> Result<(), u64> {
    if !sbi_probe(SRST_EID) {
        crate::debug_put_str("# power: off err=no-device\n");
        return Err(ERR_NOT_SUPPORTED);
    }
    crate::debug_put_str("# power: off ok\n");
    if sbi_srst(SRST_SHUTDOWN) == 0 {
        // SBI báo thành công nhưng vẫn quay lại (không xảy ra với OpenSBI): không đoán tiếp.
        idle_forever();
    }
    crate::debug_put_str("# power: off err=no-device\n");
    Err(ERR_NOT_SUPPORTED)
}

/// In marker + khởi động lại. **Không trả về** trên `virt` (máy reset, boot lại từ đầu).
///
/// `Err(18)` ⇔ firmware không có SRST **hoặc** `system_reset` trả lỗi — in dòng **có tên**
/// `# power: reset err=no-device` trước khi trả.
pub fn power_reset() -> Result<(), u64> {
    if !sbi_probe(SRST_EID) {
        crate::debug_put_str("# power: reset err=no-device\n");
        return Err(ERR_NOT_SUPPORTED);
    }
    crate::debug_put_str("# power: reset ok\n");
    if sbi_srst(SRST_COLD_REBOOT) == 0 {
        idle_forever();
    }
    crate::debug_put_str("# power: reset err=no-device\n");
    Err(ERR_NOT_SUPPORTED)
}

/// Chờ máy tắt/reset thay vì quay lại U-mode (không có việc gì đúng để làm sau lệnh điện nguồn
/// đã được firmware nhận). Không PANIC, không in thêm: QEMU đang thoát.
fn idle_forever() -> ! {
    loop {
        core::hint::spin_loop();
    }
}
