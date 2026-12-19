// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-474`** (`D2-321`, Tường #4) — runner "**chờ ngắt thật**" cho driver U-mode của ảnh
//! `product-input`: kernel **không** poll thiết bị thay driver; nó chỉ giữ một **cửa sổ ngắt**
//! hẹp ở S-mode trong lúc driver đã chặn trên `Notification` (do `IrqHandler.SetNotification`
//! gắn vào PLIC line của PCI INTx), rồi nhường lượt lại cho **chính** driver.
//!
//! # Vì sao phải là tệp mới (không sửa `proc_rt.rs`)
//!
//! `KT-473` đang thay vòng điều phối `proc_rt::turn()` bằng bộ lập lịch SMP thật; `KT-474` giữ
//! **0 %** chồng tệp với nó. Hàm [`run_device_srv_irq`] là bản sao có kiểm soát của
//! `proc_rt::run_device_srv` cho **một** ảnh (`product-input`), thêm đúng một nhánh: khi TCB
//! không `Ready` **và** đang `BlockedOnNotification`, mở cửa sổ ngắt rồi lặp lại.
//!
//! # Vì sao cửa sổ phải ở **S-mode**, không phải trong U-mode
//!
//! Trap từ U-mode **không** đổi `satp` về root kernel; handler PLIC/`irq::drain` chạm
//! core/object layer qua **root kernel**. Vì thế cổng external (`sie.SEIE`) vẫn đóng suốt lượt
//! U-mode (cùng hợp đồng `proc_rt::rx_window`); kernel chỉ mở nó **sau khi** driver đã chặn —
//! đúng lúc không host nào giữ `IrqMcsLock`, nên `irq::drain` → `with_machine` an toàn
//! (`D2-238`, tiền lệ KT-316).
//!
//! # Bất biến "0 mất ngắt"
//!
//! - PLIC line bị **mask** trong handler (`irq::note_claimed`) và chỉ bật lại bằng
//!   `IrqHandler.Ack` **sau khi** driver đọc ISR (xoá nguồn INTx) — thứ tự ngược lại sẽ tự bắn
//!   lại ngay (level-triggered), driver ghi rõ ở `input_qemu.rs`.
//! - Ngắt tới **trước** khi driver bind `Notification` vẫn còn **pending ở thiết bị/PLIC** (line
//!   chưa enable) và được giao ở cửa sổ đầu tiên sau bind — không bị "nuốt".
//! - Chờ có **trần** ([`IRQ_WINDOW_TICKS`] × [`MAX_WINDOWS`]) rồi thoát **có tên**
//!   (`stop=blocked windows=…`), không treo ảnh.
#![allow(clippy::too_many_arguments)]

use core::fmt::Write;

#[cfg(feature = "profile-general")]
use vifast_core::ObjType;
use vifast_core::{CapId, ObjId, SlotRef, TcbState};
use vifast_plat_common::{Platform, PlatformWriter};
use vifast_plat_riscv64::trap::TrapFrame;
use vifast_plat_riscv64::user::{self, Stop};
use vifast_plat_riscv64::{core_bridge, irq, plic, timer, Riscv64Virt};

use crate::proc_rt::{fail, stop_code, stop_name, turn, Task};

/// Cửa sổ chờ **một** ngắt (tick 10 MHz ⇒ 2 s): đủ cho một sự kiện bàn phím/IRQ DMA thật; hết
/// hạn ⇒ thoát có tên, **không** nới ngưỡng nào của driver.
pub(crate) const IRQ_WINDOW_TICKS: u64 = 20_000_000;
/// Số cửa sổ tối đa một lượt chạy driver (trần cứng cùng `max_turns` bên dưới).
#[allow(dead_code)] // chỉ dùng cho ảnh `product-input` (KT-474); product-fs không cần
pub(crate) const MAX_WINDOWS: usize = 6;
/// Số ô `IrqTable` của core: `MAX_IRQ_HANDLERS = 16` (`KT-419`, ghim bởi `irq_table_dung_288_byte`).
const IRQ_SLOTS: usize = 16;

/// Một dòng handler đọc từ core **sau** lượt chạy (bằng chứng `delivered/acked/enabled`).
#[derive(Clone, Copy, Default)]
pub(crate) struct HandlerRow {
    /// Line nền tảng.
    pub line: u16,
    /// Số ngắt kernel đã giao.
    pub delivered: u32,
    /// Số lần driver đã `Ack` (unmask).
    pub acked: u32,
    /// Line còn bật ở PLIC (sau `Ack` cuối).
    pub enabled: bool,
}

/// Đếm handler sống + dòng **đầu tiên** (ảnh `product-input` chỉ có một handler của driver).
pub(crate) fn first_handler() -> (usize, HandlerRow) {
    core_bridge::with_machine(|m| {
        let mut n = 0usize;
        let mut row = HandlerRow::default();
        for idx in 0..IRQ_SLOTS {
            let Some(obj) = m.irq_handler_object(idx) else {
                continue;
            };
            let Ok(state) = m.irq_handler_state(obj) else {
                continue;
            };
            n += 1;
            if n == 1 {
                row = HandlerRow {
                    line: state.line,
                    delivered: state.delivered,
                    acked: state.acked,
                    enabled: state.enabled,
                };
            }
        }
        (n, row)
    })
}

/// Mở **cửa sổ ngắt external** ở S-mode, quay tới khi `irq::drain` giao **ít nhất một** ngắt
/// (đếm `delivered` của cầu nối — atomic, **không** lấy khoá `Machine`) hoặc hết [`IRQ_WINDOW_TICKS`].
///
/// Trả `(gate, got)`: `gate` = cổng external thật đã bật (đọc lại), `got` = có ngắt được giao.
/// Không chạm `with_machine` trong vòng chờ ⇒ ngắt chen vào giữa vòng không thể self-deadlock
/// `IrqMcsLock` khi `irq::drain` lấy khoá.
fn wait_window(platform: &Riscv64Virt, budget_ticks: u64) -> (bool, bool) {
    let before = irq::report().delivered;
    let start = platform.now_ticks();
    let gate = plic::enable_external();
    let mut got = false;
    while platform.now_ticks().wrapping_sub(start) < budget_ticks {
        if irq::report().delivered > before {
            got = true;
            break;
        }
        // **KT-857** — chờ ngắt thiết bị bằng `wfi` thay quay nóng: cổng external vừa mở
        // (`enable_external` bật SIE), timer 100 Hz còn thức nên `wfi` luôn trở lại để kiểm
        // hạn; IRQ thật đánh thức ngay.
        vifast_plat_riscv64::wfi();
    }
    plic::disable_external();
    (gate, got)
}

/// **`KT-474b`** — như [`wait_window`] nhưng **mở cửa sổ cho mọi line đã đăng ký** (không chỉ
/// line của một driver): dùng ở vòng chạy chính của ảnh có nhiều driver U-mode (`fs_qemu` +
/// `netsrv`), nơi kernel **không** biết trước ngắt nào sẽ tới.
///
/// Cùng hợp đồng an toàn với [`wait_window`] (`D2-238`): **không** chạm `with_machine` trong vòng
/// ⇒ `irq::drain` chen vào không self-deadlock `IrqMcsLock`.
// **`KT-685`** — ba helper dưới đây chỉ được `wait_device_irq` (cùng tệp) + `proc_netsrv` gọi,
// tức ảnh `product-fs`/`product-net`; gate **đúng cùng điều kiện** để
// lượt lint `--features product-input` (mod `proc_irq` cũng bật cho ảnh đó) hết `dead_code`.
#[cfg(any(feature = "product-fs", feature = "product-net"))]
pub(crate) fn any_window(platform: &Riscv64Virt, budget_ticks: u64) -> (bool, bool) {
    wait_window(platform, budget_ticks)
}

/// `Some(ntfn)` ⇔ TCB đang chặn trên **`Notification`** (driver đang chờ ngắt thiết bị).
///
/// **`KT-474b`** — dùng ở vòng chạy chính: chỉ những TCB *chặn trên Notification* mới chứng minh
/// driver đã bind `IrqHandler.SetNotification` và đang chờ **ngắt thật**; TCB chặn trên `Recv`
/// endpoint là server rảnh (không được mở cửa sổ dài cho nó).
#[cfg(any(feature = "product-fs", feature = "product-net"))]
pub(crate) fn notification_of(tcb_obj: ObjId) -> Option<ObjId> {
    core_bridge::with_machine(|m| match m.tcb_state(tcb_obj) {
        Ok(TcbState::BlockedOnNotification { ntfn }) => Some(ntfn),
        _ => None,
    })
}

/// **`KT-474b`** — **deadline timer notification**: cạn cửa sổ mà **không** có ngắt nào được giao
/// ⇒ đánh thức waiter bằng `Signal(badge = 0)`.
///
/// Vì sao bắt buộc: `Notification.Wait` (syscall `Recv`) **không** có thời gian chờ trong ABI, nên
/// một ngắt bị mất (thiết bị không bao giờ báo, line bị mask) sẽ treo **vĩnh viễn** driver — đúng
/// kiểu hỏng mà `D2-53` Q11 cấm. `badge = 0` là mốc **không thể** trùng ngắt thật: `irq_deliver`
/// luôn giao `badge = 1 << line` (line ≥ 1 ⇒ badge ≠ 0).
///
/// `true` ⇔ vẫn còn TCB chặn trên đúng `ntfn` đó (đã đánh thức).
#[cfg(any(feature = "product-fs", feature = "product-net"))]
pub(crate) fn deadline_signal(ntfn: ObjId) -> bool {
    core_bridge::with_machine(|m| m.notification_signal(ntfn, 0).is_ok())
}

/// `true` ⇔ TCB đang chặn trên **`Notification`** (đúng trạng thái `Recv(ntfn)` của driver).
fn blocked_on_notification(tcb_obj: ObjId) -> bool {
    core_bridge::with_machine(|m| {
        matches!(
            m.tcb_state(tcb_obj),
            Ok(TcbState::BlockedOnNotification { .. })
        )
    })
}

/// Như `proc_rt::run_device_srv` nhưng **giữ cửa sổ ngắt** khi driver U-mode chặn trên
/// `Notification` — đường nhận ngắt thật của `KT-474` (PLIC INTx → `irq::drain` →
/// `Machine::irq_deliver` → `notification_signal` → driver chạy lại).
#[allow(dead_code)] // ảnh `product-fs`/`product-net` dùng `any_window` thay runner riêng
pub(crate) fn run_device_srv_irq<A, B>(
    platform: &Riscv64Virt,
    root: ObjId,
    kind: &str,
    slot: usize,
    max_turns: usize,
    dev_pa: u64,
    ram_bytes: u32,
    elf: &'static [u8],
    arena: A,
    build: B,
) where
    A: Fn(&mut vifast_plat_riscv64::KernelMachine) -> Result<CapId, &'static str>,
    B: Fn(&mut vifast_plat_riscv64::KernelMachine, ObjId, SlotRef, CapId, CapId) -> ObjId,
{
    let ram = match core_bridge::with_machine(|m| arena(m)) {
        Ok(cap) => cap,
        Err(why) => fail(platform, why),
    };
    let loaded = match user::load_init_slot(elf, ram, slot) {
        Ok(loaded) => loaded,
        Err(error) => {
            let mut w = PlatformWriter(platform);
            let _ = writeln!(
                w,
                "# product load: {kind}_qemu that bai kind={} ({:?})",
                error.name(),
                error
            );
            return;
        }
    };
    if !loaded.check_ok || loaded.wx_pages != 0 || !loaded.high_half_unmapped {
        fail(platform, "device_srv: ke hoach nap sai (W^X/cờ)");
    }
    let tcb_obj =
        core_bridge::with_machine(|m| build(m, root, SlotRef::new(root, 0), loaded.vspace, ram));
    {
        let mut w = PlatformWriter(platform);
        let _ = writeln!(
            w,
            "# product {kind}: u-mode rig ram_untyped={}MiB dev_pa=0x{:x} ecam=0x{:x} tcb={}",
            ram_bytes >> 20,
            dev_pa,
            vifast_plat_riscv64::pci::ECAM_BASE,
            tcb_obj
        );
    }
    let mut task = Task::new(slot, loaded, TrapFrame::zeroed());
    task.prime();
    user::enable_multitask(true);
    // Cùng hợp đồng `proc_rt::run_device_srv` (KT-471): timer preemption cho U-mode, nguồn timer
    // thật, cổng external đóng ngoài cửa sổ RX/IRQ.
    user::preempt::arm(true);
    let _timer_arm = timer::init();
    plic::disable_external();
    let mut turns = 0usize;
    let mut windows = 0usize;
    let mut woke = 0usize;
    let mut gate_ok = true;
    let mut stop = None;
    while turns < max_turns {
        turns += 1;
        match turn(&mut task, tcb_obj) {
            Some(current) => {
                let done = matches!(current, Stop::Exit { .. } | Stop::Halt { .. } | Stop::Fault);
                stop = Some(current);
                if done {
                    break;
                }
            }
            None => {
                // TCB chưa `Ready`: `BlockedOnNotification` ⇒ driver đang `Recv` chờ **ngắt thật**.
                if blocked_on_notification(tcb_obj) && windows < MAX_WINDOWS {
                    windows += 1;
                    let (gate, got) = wait_window(platform, IRQ_WINDOW_TICKS);
                    gate_ok &= gate;
                    if got {
                        woke += 1;
                    }
                    // **Cửa sổ có trần, có thử lại**: ngắt có thể tới muộn hơn một cửa sổ (thiết
                    // bị/DMA chậm) — driver vẫn `BlockedOnNotification` nên mở cửa sổ kế thay vì
                    // bỏ cuộc (mất ngắt). Hết [`MAX_WINDOWS`] ⇒ thoát **có tên** `stop=blocked`.
                    continue;
                }
                break;
            }
        }
    }
    task.loaded.release();
    // Dòng evidence **cũ** giữ nguyên (`input.sh`/runner chờ nó để biết driver đã thoát) — thêm
    // dòng `irq` **bên dưới**, không đổi định dạng dòng cũ.
    {
        let mut w = PlatformWriter(platform);
        let _ = writeln!(
            w,
            "# product {kind}: srv_turns={} srv_stop={} exit_code={}",
            turns,
            stop_name(stop),
            stop_code(stop)
        );
    }
    let rep = irq::report();
    let pl = plic::stats().snapshot();
    let (handlers, row) = first_handler();
    let lost = rep.claimed.saturating_sub(rep.delivered);
    {
        let mut w = PlatformWriter(platform);
        let _ = writeln!(
            w,
            "# product {kind}: irq windows={} woke={} turns={} stop={} exit_code={} gate={} handlers={} line={} delivered={} acked={} enabled={} claimed={} bridge_delivered={} drains={} spurious={} lost={} plic_traps={} plic_claims={} plic_nonuart_claims={} plic_last_irq={} line_on={} line_reg={}",
            windows,
            woke,
            turns,
            stop_name(stop),
            stop_code(stop),
            u8::from(gate_ok),
            handlers,
            row.line,
            row.delivered,
            row.acked,
            u8::from(row.enabled),
            rep.claimed,
            rep.delivered,
            rep.drains,
            rep.spurious,
            lost,
            pl.traps,
            pl.claims,
            pl.unexpected,
            pl.last_irq,
            u8::from(irq::line_enabled(row.line)),
            u8::from(irq::is_registered(u32::from(row.line)))
        );
    }
}

/// **`KT-474b`** (Đợt 3b, `D2-323`) — bộ đếm **cửa sổ ngắt thiết bị** của vòng chạy chính.
///
/// Đây là phép **đo** A/B của đường ngắt thật: `windows` = số lần kernel mở cửa sổ vì một driver
/// U-mode đang chặn trên `Notification`; `wakes` = số cửa sổ **thật sự** giao được ≥ 1 ngắt
/// (`irq_wakes`); `deadlines` = số lần cửa sổ cạn hạn mà **không** có ngắt ⇒ đánh thức waiter
/// bằng `Signal(badge = 0)` (deadline timer notification, xem
/// [`crate::proc_irq::deadline_signal`]).
#[cfg(any(feature = "product-fs", feature = "product-net"))]
#[derive(Clone, Copy, Default)]
pub(crate) struct DeviceIrqStats {
    /// Số cửa sổ đã mở.
    pub windows: u64,
    /// Số cửa sổ giao được ít nhất một ngắt.
    pub wakes: u64,
    /// Số lần cạn hạn (đã `Signal(badge=0)` cho waiter).
    pub deadlines: u64,
}

/// **`KT-474c`** — bằng chứng **UART RX qua `Notification`** (ảnh `profile-general`).
///
/// `signals` = số lần kernel phát `notification_signal` cho shell sau khi `uart_console` đẩy
/// ≥ 1 byte vào ring; `wakes` = số lần **đúng** một shell đang `BlockedOnNotification` được
/// đánh thức (bằng chứng ngắt thật, không phải "signal rơi vào khoảng trống"); `pending` = số lần
/// byte tới khi shell **chưa** chặn (word để sẵn, `Recv` kế tiếp trả ngay).
#[cfg(feature = "profile-general")]
#[derive(Clone, Copy, Default)]
pub(crate) struct UartNotifyStats {
    /// Số lần `notification_signal` thành công.
    pub signals: u64,
    /// Số lần đánh thức **đúng** TCB shell đang chờ.
    pub wakes: u64,
    /// Số lần ghi word sẵn (shell chưa chặn tại lúc byte tới).
    pub pending: u64,
    /// Số lần `notification_signal` trả lỗi (phải 0).
    pub errors: u64,
}

/// **`KT-474c`** — rig `proc_rt::build_rig` cấp cap `Notification` ô 44 cho shell + ghi nhớ cặp
/// `(Notification, Tcb)` để vòng chạy chính phát tín hiệu **ngoài** handler ngắt.
#[cfg(feature = "profile-general")]
pub(crate) fn grant_shell_notification(
    m: &mut vifast_plat_riscv64::KernelMachine,
    root: ObjId,
    us: SlotRef,
    tcb_shell: ObjId,
) {
    let ntfn = m
        .retype(us, ObjType::Notification, 0, 0)
        .expect("KT-474c: retype ntfn shell");
    m.put_cap(root, crate::proc_abi::SHELL_NTFN_SLOT, ntfn)
        .expect("KT-474c: cap ntfn shell");
    set_shell_notification(m.cap_obj(ntfn).expect("KT-474c: obj ntfn shell"), tcb_shell);
}

/// **`KT-474c`** — `ObjId` Notification của shell (`u32::MAX` = ảnh không cấp).
#[cfg(feature = "profile-general")]
static SHELL_NTFN: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(u32::MAX);
/// **`KT-474c`** — `ObjId` TCB shell (để phân biệt "đang chờ" với "word để sẵn").
#[cfg(feature = "profile-general")]
static SHELL_TCB: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(u32::MAX);
/// **`KT-474c`** — mốc `uart_console::rx_epoch()` đã xử lý (không phát lặp một mốc).
#[cfg(feature = "profile-general")]
static UART_EPOCH_SEEN: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// **`KT-474c`** — ghi nhớ cặp `(Notification, Tcb)` của shell do `proc_rt::build_rig` cấp.
///
/// Vì sao kernel **không** phát tín hiệu trong handler UART: handler `plic` chạy trong trap
/// (`irq::drain` mới được `with_machine` sau đó — `D2-238`), nên `on_rx_irq` chỉ **đẩy byte +
/// tăng mốc**; vòng chạy chính gọi [`signal_shell_uart`] **ngoài** handler, đúng lúc không giữ
/// `IrqMcsLock`.
#[cfg(feature = "profile-general")]
pub(crate) fn set_shell_notification(ntfn: ObjId, tcb: ObjId) {
    SHELL_NTFN.store(ntfn, core::sync::atomic::Ordering::SeqCst);
    SHELL_TCB.store(tcb, core::sync::atomic::Ordering::SeqCst);
}

/// **`KT-474c`** — phát `notification_signal` cho shell nếu `uart_console` vừa đẩy byte **mới**
/// (`rx_epoch` đổi). Gọi từ vòng chạy chính, **ngoài** handler ngắt (xem
/// [`set_shell_notification`]).
///
/// `badge = 1` (khác 0 — `0` dành cho deadline timer notification của `KT-474b`).
#[cfg(feature = "profile-general")]
pub(crate) fn signal_shell_uart(exited: bool, stats: &mut UartNotifyStats) {
    let raw = SHELL_NTFN.load(core::sync::atomic::Ordering::SeqCst);
    if raw == u32::MAX || exited {
        return;
    }
    let ntfn = raw as ObjId;
    let epoch = vifast_plat_riscv64::uart_console::rx_epoch();
    if epoch == UART_EPOCH_SEEN.load(core::sync::atomic::Ordering::SeqCst) {
        return;
    }
    UART_EPOCH_SEEN.store(epoch, core::sync::atomic::Ordering::SeqCst);
    let tcb = SHELL_TCB.load(core::sync::atomic::Ordering::SeqCst) as ObjId;
    let outcome = core_bridge::with_machine(|m| {
        let waiting = matches!(
            m.tcb_state(tcb),
            Ok(TcbState::BlockedOnNotification { ntfn: waiter }) if waiter == ntfn
        );
        match m.notification_signal(ntfn, 1) {
            Ok(()) => Some(waiting),
            Err(_) => None,
        }
    });
    match outcome {
        Some(true) => {
            stats.signals += 1;
            stats.wakes += 1;
        }
        Some(false) => {
            stats.signals += 1;
            stats.pending += 1;
        }
        None => stats.errors += 1,
    }
}

/// **`KT-474c`** — in dòng bằng chứng `# uart:` (chỉ ảnh `profile-general`). Tách khỏi
/// `proc_rt.rs` (R1 ≤ 1.500 dòng) và in **cả khi 0** để runner phân biệt "không có ca" với
/// "ca chạy mà không đánh thức".
#[cfg(feature = "profile-general")]
pub(crate) fn print_uart_notify(platform: &Riscv64Virt, stats: &UartNotifyStats) {
    let epoch = vifast_plat_riscv64::uart_console::rx_epoch();
    let mut w = PlatformWriter(platform);
    let _ = writeln!(
        w,
        "# uart: rx_epoch={} notifications={} notify_wakes={} notify_pending={} notify_err={}",
        epoch, stats.signals, stats.wakes, stats.pending, stats.errors
    );
    // **`KT-474c`** — bằng chứng từng `IrqHandler` (line/delivered/acked/enable ở **core** và
    // **PLIC** đọc lại): phân biệt "PLIC chưa bật" với "PLIC bật nhưng thiết bị không kéo INTx".
    let mut rows = [(0u16, 0u32, 0u32, false); IRQ_SLOTS];
    let n = core_bridge::with_machine(|m| {
        let mut n = 0usize;
        for idx in 0..IRQ_SLOTS {
            let Some(obj) = m.irq_handler_object(idx) else {
                continue;
            };
            let Ok(state) = m.irq_handler_state(obj) else {
                continue;
            };
            if n < rows.len() {
                rows[n] = (state.line, state.delivered, state.acked, state.enabled);
                n += 1;
            }
        }
        n
    });
    let pl = plic::stats().snapshot();
    let mut w = PlatformWriter(platform);
    let _ = write!(
        w,
        "# irq rows: n={} plic_traps={} plic_claims={} plic_unexpected={} plic_last={}",
        n, pl.traps, pl.claims, pl.unexpected, pl.last_irq
    );
    for (line, delivered, acked, enabled) in rows[..n.min(rows.len())].iter() {
        let _ = write!(
            w,
            " | line={} delivered={} acked={} core_en={} plic_en={}",
            line,
            delivered,
            acked,
            u8::from(*enabled),
            u8::from(irq::line_enabled(*line))
        );
    }
    let _ = writeln!(w);
}

/// **`KT-474b`** — mở **một** cửa sổ ngắt external ở S-mode khi có driver U-mode đang chặn trên
/// `Notification` (tức `IrqHandler.SetNotification` đã bind và request đã đẩy lên thiết bị).
///
/// Trả `true` ⇔ đã mở cửa sổ (có ít nhất một TCB chặn trên Notification). Chỉ những TCB **chặn
/// trên Notification** mới tính: server đang `Recv` endpoint (rảnh) **không** được mở cửa sổ —
/// làm vậy mỗi vòng chạy sẽ đốt trọn `IRQ_WINDOW_TICKS` và boot chậm vô ích.
#[cfg(any(feature = "product-fs", feature = "product-net"))]
pub(crate) fn wait_device_irq(
    platform: &Riscv64Virt,
    tcbs: &[ObjId],
    stats: &mut DeviceIrqStats,
) -> bool {
    let mut blocked = [None::<ObjId>; 4];
    let mut n = 0usize;
    for &tcb in tcbs {
        if n == blocked.len() {
            break;
        }
        if let Some(ntfn) = crate::proc_irq::notification_of(tcb) {
            blocked[n] = Some(ntfn);
            n += 1;
        }
    }
    if n == 0 {
        return false;
    }
    stats.windows += 1;
    let (_gate, got) = crate::proc_irq::any_window(platform, crate::proc_irq::IRQ_WINDOW_TICKS);
    if got {
        stats.wakes += 1;
    } else {
        // **Deadline timer notification**: `Notification.Wait` không có timeout trong ABI, nên
        // không đánh thức thì driver treo vĩnh viễn khi mất ngắt. `badge = 0` (không thể trùng
        // ngắt thật — `irq_deliver` giao `1 << line`, line ≥ 1).
        for ntfn in blocked.iter().flatten() {
            if crate::proc_irq::deadline_signal(*ntfn) {
                stats.deadlines += 1;
            }
        }
    }
    true
}
