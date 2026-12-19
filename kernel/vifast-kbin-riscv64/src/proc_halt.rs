// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-825`** (`DM-02`, R1) — phần **in bằng chứng halt** của runtime shell sản phẩm, dời khỏi
//! [`crate::proc_rt`] để tệp đó giữ trần R1 (≤ 1.500 dòng/tệp) khi thêm lời gọi `termsrv`.
//!
//! **Chuyển mã nguyên văn**: mọi dòng evidence (`# product halt …`, `# irq drivers:`, `# uart:`,
//! `# product halt net/fs/exec/spawn`, `# general:`) giữ **nguyên văn** và **nguyên thứ tự** —
//! chỉ khác **chỗ đặt** (cùng khuôn `KT-446` khi tách `proc_boot` khỏi `proc_rt`). Không đổi
//! logic, không đổi ngưỡng, không đổi nguồn số nào.

use core::fmt::Write;

use vifast_plat_common::{Platform, PlatformWriter};
use vifast_plat_riscv64::{uart_console, Riscv64Virt};

/// Mọi số đo mà khối halt đọc — gom từ biến cục bộ của [`crate::proc_rt::run`] (không đổi nguồn).
pub struct HaltInputs<'a> {
    /// Mã `Exit` của shell (`# product halt: shell_exit=`).
    pub code: u64,
    /// `svc.faults` — số fault nhận từ `fault_ep`.
    pub faults: usize,
    /// `svc.events` — số event đã phát.
    pub events: usize,
    /// `svc.ps_replies`.
    pub ps_replies: usize,
    /// `svc.ps_n`.
    pub ps_n: usize,
    /// `svc.kill_ok`.
    pub kill_ok: bool,
    /// `svc.procsrv_up`.
    pub procsrv_up: bool,
    /// `svc.execs` — số lần `exec` thành công (`product-exec`).
    #[cfg(feature = "product-exec")]
    pub execs: u64,
    /// Số cửa sổ RX.
    pub windows: u64,
    /// Số ngắt UART đã nhận.
    pub irqs: u64,
    /// Byte đến muộn.
    pub late_bytes: u32,
    /// Mã thoát của `netsrv` (`None` = còn sống).
    #[cfg(feature = "product-net")]
    pub net_exit: Option<u64>,
    /// Có thiết bị mạng.
    #[cfg(feature = "product-net")]
    pub net_device: bool,
    /// `net_task.is_some()`.
    #[cfg(feature = "product-net")]
    pub net_ran: bool,
    /// Bộ đếm cửa sổ ngắt thiết bị.
    #[cfg(any(feature = "product-fs", feature = "product-net"))]
    pub dev_irq: &'a crate::proc_irq::DeviceIrqStats,
    /// Bộ đếm UART RX → `Notification` (ảnh General).
    #[cfg(feature = "profile-general")]
    pub uart_notify: &'a crate::proc_irq::UartNotifyStats,
    /// Mã thoát `fs_qemu` (`None` = còn sống).
    #[cfg(feature = "product-fs")]
    pub fs_exit: Option<u64>,
    /// Có thiết bị khối.
    #[cfg(feature = "product-fs")]
    pub fs_device: bool,
    /// `fs_task.is_some()`.
    #[cfg(feature = "product-fs")]
    pub fs_ran: bool,
    /// Runtime `namesrv` (để in `# product halt ns:`).
    #[cfg(feature = "product-fs")]
    pub ns: &'a mut crate::proc_namesrv::Namesrv,
    /// Số lần `spawn` thành công (`product-exec`).
    #[cfg(feature = "product-exec")]
    pub spawns: u64,
    /// Đỉnh mapping đo được (ảnh General).
    #[cfg(feature = "profile-general")]
    pub mappings_peak: usize,
    /// Giữ tham số vòng đời khi tổ hợp feature **không** có trường tham chiếu nào (ảnh
    /// `product-shell` tối giản / `product-exec`/`product-rng`/…): không logic, chỉ để
    /// `HaltInputs<'a>` hợp lệ trong mọi tổ hợp feature.
    #[cfg(not(any(
        feature = "product-fs",
        feature = "product-net",
        feature = "profile-general"
    )))]
    pub _marker: core::marker::PhantomData<&'a ()>,
}

/// In **toàn bộ** bằng chứng halt **nguyên thứ tự** cũ rồi `platform.halt(0)`.
pub fn evidence(platform: &Riscv64Virt, input: &mut HaltInputs<'_>) -> ! {
    let (head, tail, used, _) = uart_console::ring_stats();
    let stats = uart_console::stats();
    {
        let mut w = PlatformWriter(platform);
        let _ = writeln!(
            w,
            "# product halt: shell_exit={} fault_seen={} events={} ps_replies={} ps_n={} kill_suspend={} proc_up={} rx_windows={} rx_irqs={} rx_bytes={} rx_late={} ring_used={} ring_head={} ring_tail={} ring_ok={}",
            input.code,
            input.faults,
            input.events,
            input.ps_replies,
            input.ps_n,
            input.kill_ok as u8,
            input.procsrv_up as u8,
            input.windows,
            input.irqs,
            stats.bytes,
            input.late_bytes,
            used,
            head,
            tail,
            uart_console::ring_check() as u8
        );
    }
    #[cfg(feature = "product-net")]
    {
        let mut w = PlatformWriter(platform);
        let _ = writeln!(
            w,
            "# product halt net: u-mode_exit={} device={} ran={}",
            input.net_exit.map(|code| code as i64).unwrap_or(-1),
            input.net_device as u8,
            input.net_ran as u8
        );
    }
    #[cfg(any(feature = "product-fs", feature = "product-net"))]
    {
        let mut w = PlatformWriter(platform);
        // **`KT-474b`** — bằng chứng **đo** của đường ngắt thật ở vòng chạy chính:
        // `irq_wakes` > 0 ⇔ có driver U-mode được đánh thức **bởi ngắt thật** (không phải bằng
        // vòng poll); `driver_irq` = số `IrqHandler` còn sống (bind thành công).
        let (handlers, row) = crate::proc_irq::first_handler();
        let _ = writeln!(
            w,
            "# irq drivers: windows={} irq_wakes={} deadlines={} handlers={} line={} delivered={} acked={} enabled={}",
            input.dev_irq.windows,
            input.dev_irq.wakes,
            input.dev_irq.deadlines,
            handlers,
            row.line,
            row.delivered,
            row.acked,
            u8::from(row.enabled)
        );
    }
    // **`KT-474c`** — bằng chứng `# uart:` (notify_wakes > 0 ⇔ shell được đánh thức bằng
    // `Notification` của ngắt RX, không phải `Yield`).
    #[cfg(feature = "profile-general")]
    crate::proc_irq::print_uart_notify(platform, input.uart_notify);
    #[cfg(feature = "product-fs")]
    {
        let mut w = PlatformWriter(platform);
        let _ = writeln!(
            w,
            "# product halt fs: u-mode_exit={} device={} ran={}",
            input.fs_exit.map(|code| code as i64).unwrap_or(-1),
            input.fs_device as u8,
            input.fs_ran as u8
        );
    }
    #[cfg(feature = "product-fs")]
    input.ns.halt();
    // **`KT-825`** — bằng chứng halt của tác vụ thứ 7 (`u-mode_exit=-1 ran=1 slot=6 max=12`).
    #[cfg(all(
        feature = "product-fs",
        any(feature = "term-srv", feature = "term-slot-red")
    ))]
    crate::proc_termsrv::halt(platform);
    #[cfg(all(
        feature = "product-fs",
        any(feature = "fs-bridge", feature = "fsbridge-slot-red")
    ))]
    crate::proc_fsbridge::halt(platform);
    #[cfg(feature = "product-exec")]
    {
        let mut w = PlatformWriter(platform);
        let _ = writeln!(w, "# product halt exec: execs={}", input.execs);
    }
    // **`Q-12`** — bằng chứng đường `spawn` (in cả khi 0). Dòng `# product halt exec:` ở trên
    // **không đổi** (kỳ vọng `execs=1` của `product-riscv64.sh`).
    #[cfg(feature = "product-exec")]
    {
        let mut w = PlatformWriter(platform);
        let _ = writeln!(w, "# product halt spawn: spawns={}", input.spawns);
    }
    // **`KT-449`** (`D2-314`) — dòng bằng chứng **bắt buộc** của ảnh `product-general`:
    // `bytes` = `size_of::<Machine<UntypedStore, NoopObserver>>()` thật trong `.corespace`;
    // `mappings_peak` = **đo** (mẫu sau khối nạp + mỗi vòng chính); `untypeds` = số slot đang
    // dùng. `ok=1` chỉ khi đỉnh **vượt trần Mission 64**, không vượt trần General, và `netsrv`
    // **không** thoát (`net_exit = None`).
    #[cfg(all(feature = "profile-general", feature = "product-net"))]
    {
        let counts = vifast_plat_riscv64::obj::layer().counts();
        let bytes = vifast_plat_riscv64::core_bridge::CORE_STATIC_BYTES;
        let mission_cap = vifast_core::vm::MAX_MAPPINGS;
        let (endpoints_cap, general_cap) = vifast_plat_riscv64::core_bridge::table_caps();
        // **`KT-475`** (`D2-321` Tường #6) — vùng bảng `Machine<UntypedStore>` nay được **cấp
        // phát động từ RAM thật** (`core_bridge::place_general_machine`, cắt sau arena core và
        // kiểm trọn dải trong RAM DTB); `.corespace` chỉ còn là dự phòng fail-closed.
        // `endpoints_cap`/`mappings_cap` là **biên bảng đang dùng thật** của mô hình (in ra để
        // đối chiếu, không suy diễn); `source=ram` chỉ khi vùng bảng thật sự nằm trong RAM — đó
        // là điều kiện của `ok`.
        // **`KT-475b`** (`D2-329`) — M3': `endpoints_cap`/`mappings_cap` là **biên bảng đang
        // dùng thật** (`Machine::set_table_caps` ghi cửa sổ `CappedTable`/`CappedVm` từ
        // `general_caps_for_ram(ram_bytes)`), không phải hằng trần; `ok` đòi chúng **vượt** biên
        // M3 cũ (`MAX_ENDPOINTS`/`MAX_MAPPINGS`) nên `-m 128M` cũng không thể xanh bằng biên
        // tĩnh cũ.
        let ok = endpoints_cap > vifast_core::MAX_ENDPOINTS
            && input.mappings_peak > mission_cap
            && input.mappings_peak <= general_cap
            && counts.untypeds <= vifast_core::store::GENERAL_MAX_UNTYPEDS
            && bytes == core::mem::size_of::<vifast_plat_riscv64::KernelMachine>()
            && input.net_exit.is_none();
        let mut w = PlatformWriter(platform);
        let _ = writeln!(
            w,
            "# general: model=machine_untyped bytes={} mappings_peak={} untypeds={} \
             endpoints_cap={} mappings_cap={} source={} ok={}",
            bytes,
            input.mappings_peak,
            counts.untypeds,
            endpoints_cap,
            general_cap,
            vifast_plat_riscv64::core_bridge::machine_where(),
            ok as u8
        );
    }
    // **`KT-892`** (`DM-21b`) — feature chẩn đoán **ngoài T2**: in watermark `# stack:` của mọi
    // hart đã `arm` (BSP + AP) ngay trước khi halt; `stack-guard-probe` gọi đệ quy 4 KiB/frame để
    // tràn guard thật (chứng minh guard còn hiệu lực). Không bật feature ⇒ 0 dòng mã.
    #[cfg(feature = "stack-probe")]
    {
        let mut w = PlatformWriter(platform);
        for hart in 0..vifast_plat_riscv64::mmu::harts() {
            if vifast_plat_riscv64::stack_probe::armed(hart) {
                let _ = vifast_plat_riscv64::stack_probe::write_line(&mut w, hart);
            }
        }
    }
    #[cfg(feature = "stack-guard-probe")]
    {
        let _ = vifast_plat_riscv64::stack_probe::overflow(1);
    }
    platform.halt(0)
}
