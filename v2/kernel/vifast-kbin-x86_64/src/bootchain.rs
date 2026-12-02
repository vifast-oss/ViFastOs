// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-421c`** — chuỗi boot **kiểm** của ảnh `ktest` x86_64 (thay `net.rs` cũ).
//!
//! `KT-421c` xoá driver `virtio-net` khỏi kernel (`D2-271`): mạng nay là driver + ngăn xếp +
//! `socket.vidl` **ở U-mode** (`v2/user/netsrv/`), bằng chứng sống ở ảnh sản phẩm `riscv64`
//! (`product-riscv64.sh`). Vì vậy tệp này **không** còn đo mạng; nó giữ nguyên phần còn lại của
//! chuỗi boot (PCI ECAM → SMP → preemption → virtio-blk → priority → lock → W^X → TLB shootdown →
//! core SMP → GPU) và **đánh số lại TAP** liền mạch 1..N sau khi bỏ 5 ca mạng:
//! `pci: ecam` = 15, `smp` = 16..19, `dispatch` = 20..23, `blk` = 24/25, `com` = 26,
//! `priority` = 27/28, `lock` = 29, `wx` = 30/31, `tlbshoot` = 32, coretest = 33..38,
//! shell = 39..42, core-SMP = 43/44, SMEP/SMAP = 45 (gpu = 46 khi bật feature `gpu`).
//!
//! Số TAP của các mô-đun khác đã dời đúng **−5** ở nơi phát; xem `TAP_TESTS` của `main.rs`
//! (`50 → 45`).

use core::fmt::Write as _;

use vifast_plat_x86_64::pci::{self, AccessKind};

use crate::{check, Console, BOOT_MARKER, HALT_LINE};

/// Chạy chuỗi boot kiểm **sau** `Exit` của ring 3: PCI ECAM (TAP 15) rồi các pha cũ **trừ** mạng,
/// in marker **duy nhất** và tắt máy.
pub fn run(console: &mut Console) -> ! {
    // ---- 1. Quét PCI: in đường truy cập + từng function có mặt (bằng chứng enumerate thật).
    let scan = pci::scan();
    let _ = writeln!(
        console,
        "# pci: {} base=0x{:x} buses={}..{} functions={}",
        scan.access.name(),
        scan.ecam_base,
        scan.ecam_buses.0,
        scan.ecam_buses.1,
        scan.functions_seen,
    );
    for device in scan.devices() {
        let _ = writeln!(
            console,
            "# pci: dev {:02x}:{:02x}.{} vendor=0x{:04x} device=0x{:04x} class=0x{:02x}{:02x} {} hdr=0x{:02x}",
            device.bus,
            device.dev,
            device.func,
            device.vendor,
            device.device,
            device.class,
            device.subclass,
            pci::class_name(device.class),
            device.header_type,
        );
    }
    // TAP 15: ECAM **thật sự** là đường đã dùng (không rơi xuống legacy) và đọc được thiết bị.
    // `-M pc` (không có MCFG) ⇒ ĐỎ — đó là hợp đồng của runner (`-M q35`).
    check(
        console,
        15,
        "pci: ecam",
        scan.access == AccessKind::Ecam && scan.functions_seen > 0,
    );

    // ---- 2. SMP 4 hart — TAP 16..19.
    crate::smp::run(console, 16);

    // ---- 3. Preemption hai tác vụ kernel + timer — TAP 20..23.
    crate::dispatch::run(console, 20);

    // ---- 4. virtio-blk — TAP 24/25. Không còn BAR net để đối chiếu (driver đã rời kernel).
    crate::blk::run(console, 24, &scan);

    // ---- 5. Khoá COM1 — TAP 26.
    crate::com_report(console, 26);

    // ---- 6. Priority tĩnh + sleep/wake — TAP 27/28.
    crate::dispatch::report(console, 27);

    // ---- 7. Khoá MCS bọc `SIE` — TAP 29.
    crate::lock_report::report(console, 29);

    // ---- 8. W^X kernel — TAP 30/31.
    crate::wx_probe::run(console, 30);

    // ---- 9. TLB shootdown đa hart — TAP 32.
    crate::tlbshoot::run(console, 32);

    // ---- 10. Bộ ca SMP dùng chung của core — TAP 43/44.
    crate::coresmp::run(console, 43);

    // ---- 11. virtio-gpu 2D (chỉ khi bật `gpu`) — TAP 46.
    #[cfg(feature = "gpu")]
    crate::gpu::run(console, &scan, 0, 46);

    // ---- 12. Xong: marker **duy nhất** + halt sạch.
    let _ = write!(console, "{BOOT_MARKER}");
    let _ = writeln!(console, "{HALT_LINE}");
    vifast_plat_x86_64::asm::halt(0)
}
