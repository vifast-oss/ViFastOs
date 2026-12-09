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
        core::hint::spin_loop();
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
pub(crate) fn any_window(platform: &Riscv64Virt, budget_ticks: u64) -> (bool, bool) {
    wait_window(platform, budget_ticks)
}

/// `Some(ntfn)` ⇔ TCB đang chặn trên **`Notification`** (driver đang chờ ngắt thiết bị).
///
/// **`KT-474b`** — dùng ở vòng chạy chính: chỉ những TCB *chặn trên Notification* mới chứng minh
/// driver đã bind `IrqHandler.SetNotification` và đang chờ **ngắt thật**; TCB chặn trên `Recv`
/// endpoint là server rảnh (không được mở cửa sổ dài cho nó).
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
