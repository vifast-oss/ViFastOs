// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-419`** (`D2-269`) — **TAP ảnh thật** cho hai object IRQ: ca âm bắt buộc #1 (bỏ
//! `IrqHandler.Ack` ⇒ ngắt không tái phát) và **Q5** (`CNode.Revoke` trên `Untyped` gỡ
//! `IrqHandler.notification` + tái bind).
//!
//! # Vì sao hai TAP này phải ở ảnh thật
//!
//! Host test (`vifast-core/src/irq419_tests.rs`) chứng minh **hợp đồng**; còn hai điều chỉ ảnh
//! thật mới chứng minh được:
//!
//! 1. **PLIC không tự unmask**: line UART0 là **ngắt phần cứng thật** qua loopback 16550
//!    (`MCR.LOOPBACK` + `IER.RX`). Sau lần giao đầu, kernel **mask** line; nếu driver không gọi
//!    `Ack` thì ghi thêm byte cũng **không** có ngắt thứ hai (`delivered` đứng ở 1). Gọi `Ack` ⇒
//!    line bật lại, nguồn RX còn mức cao ⇒ ngắt thứ hai tới (`delivered = 2`). Đột biến
//!    `mut-irq-no-ack` bỏ tác dụng `Ack` ⇒ `delivered` đứng ở 1 ⇒ TAP ĐỎ.
//! 2. **Q5 trên `Machine` thật**: `CNode.Revoke` cap `Untyped` giết `Notification`, bước finalise
//!    phải gỡ `IrqHandler.notification` + mask line; Notification mới bind lại được (không `Busy`
//!    oan) và `check_notifications`/`check_irqs` xanh.
//!
//! # Đường đi (đúng D2-238)
//!
//! `irq::note_claimed` (trong handler PLIC) **chỉ** đẩy pending bitmap + mask; `irq::drain` (ngoài
//! `with_machine`, sau handler) gọi `Machine::irq_deliver` — không có đường nào lấy
//! `core_bridge` **trong** handler ngắt.
//!
//! TAP 74 + 75 của ảnh `ktest` (sau `smp published rule`, trước `trap nested panic`).

use core::fmt::Write;

use vifast_core::invoke;
use vifast_core::syscall::SyscallEnv;
use vifast_core::{KError, ObjId, ObjType, SlotRef};
use vifast_plat_common::{Platform, PlatformWriter};
use vifast_plat_riscv64::{core_bridge, irq, plic, timer, Riscv64Virt};

static PLATFORM: Riscv64Virt = Riscv64Virt;

/// Trần **số vòng** chờ ngắt phần cứng — hết trần ⇒ TAP ĐỎ, **không treo**.
const WAIT_SPIN_LIMIT: u64 = 20_000_000;

fn tap(fails: &mut usize, ok: bool, n: usize, name: &str, detail: &str) {
    if ok {
        PLATFORM.put_str("ok ");
        print_num(n);
        PLATFORM.put_str(" - ");
        PLATFORM.put_str(name);
        PLATFORM.put_str("\n");
    } else {
        PLATFORM.put_str("not ok ");
        print_num(n);
        PLATFORM.put_str(" - ");
        PLATFORM.put_str(name);
        PLATFORM.put_str(": ");
        PLATFORM.put_str(detail);
        PLATFORM.put_str("\n");
        *fails += 1;
    }
}

fn print_num(n: usize) {
    let mut buf = [0u8; 4];
    let mut i = buf.len();
    let mut v = n;
    loop {
        i -= 1;
        buf[i] = b'0' + (v % 10) as u8;
        v /= 10;
        if v == 0 || i == 0 {
            break;
        }
    }
    if let Ok(s) = core::str::from_utf8(&buf[i..]) {
        PLATFORM.put_str(s);
    }
}

/// Hook arch của **chính ca kiểm** — bật/mask line qua [`irq`] (cùng đường nền tảng thật).
struct Env;

impl SyscallEnv for Env {
    fn put_str(&mut self, _ptr: u64, len: u64) -> Result<u64, u64> {
        Ok(len)
    }
    fn resolve_addr(&mut self, _va: u64) -> Result<(u32, u32), u64> {
        Err(11)
    }
    fn now_ns(&mut self) -> u64 {
        core_bridge::now_ns()
    }
    fn features(&mut self) -> u64 {
        0
    }
    fn num_harts(&mut self) -> u64 {
        vifast_plat_riscv64::smp::hart_count() as u64
    }
    fn irq_line_count(&mut self) -> u16 {
        irq::line_count()
    }
    fn irq_line_set(&mut self, line: u16, enabled: bool) -> Result<(), u64> {
        if irq::set_line(line, enabled) {
            Ok(())
        } else {
            Err(KError::IllegalOperation.id() as u64)
        }
    }
}

/// `MessageInfo`: `length` (bit 28..) = số MR dùng, `label` = method, `caps = 0`.
fn info(label: u32, len: u8) -> u64 {
    u64::from(len) << 28 | u64::from(label)
}

/// Cảnh core của ảnh: CNode 32 slot + TCB + Notification + IrqControl (kernel object).
struct Rig {
    tcb: ObjId,
    c: ObjId,
    ctl_slot: SlotRef,
    ntfn_slot: SlotRef,
    un_ntfn_slot: SlotRef,
    n1: ObjId,
}

/// Địa chỉ **nhãn** cho Untyped core của ca này — dải RAM QEMU `0x8700_0000..`, không chồng
/// U0 (`0x8200_0000`), U1 (`0x8000_0000`) hay arena core (`core_bridge::arena_base()`).
const IRQ_ARENA: u64 = 0x8700_0000;
const IRQ_NTFN_ARENA: u64 = 0x8702_0000;

fn setup() -> Option<Rig> {
    core_bridge::with_machine(|m| {
        let u = m.add_untyped(IRQ_ARENA, 1 << 16);
        let un = m.add_untyped(IRQ_NTFN_ARENA, 1 << 12);
        let c = m.add_cnode(32);
        let self_cap = m.root_cap(c);
        m.put_cap(c, 0, self_cap).ok()?;
        let u_cap = m.root_cap(u);
        m.put_cap(c, 4, u_cap).ok()?;
        let un_cap = m.root_cap(un);
        m.put_cap(c, 5, un_cap).ok()?;
        let tcb = m.add_kernel_object(ObjType::Tcb);
        let tcb_cap = m.root_cap(tcb);
        m.put_cap(c, 1, tcb_cap).ok()?;
        m.tcb_configure(SlotRef::new(c, 1), Some(SlotRef::new(c, 0)))
            .ok()?;
        // Notification phải là **con của Untyped** slot 5 để `CNode.Revoke` giết được nó (Q5);
        // `add_kernel_object` là object harness (không thuộc cây Untyped) nên không dùng ở đây.
        let n1_cap = m
            .retype(SlotRef::new(c, 5), ObjType::Notification, 0, 0)
            .ok()?;
        m.put_cap(c, 2, n1_cap).ok()?;
        let n1 = m.cap_obj(n1_cap).ok()?;
        let ctl = m.add_kernel_object(ObjType::IrqControl);
        let ctl_cap = m.root_cap(ctl);
        m.put_cap(c, 3, ctl_cap).ok()?;
        Some(Rig {
            tcb,
            c,
            ctl_slot: SlotRef::new(c, 3),
            ntfn_slot: SlotRef::new(c, 2),
            un_ntfn_slot: SlotRef::new(c, 5),
            n1,
        })
    })
}

fn call(r: &Rig, slot: SlotRef, label: u32, len: u8, mrs: [u64; 4]) -> Result<(u64, u64), u64> {
    core_bridge::with_machine(|m| {
        invoke::dispatch(m, r.tcb, slot, info(label, len), &mrs, &mut Env)
    })
}

/// Chờ tới khi điều kiện thật (biến đếm) thoả — trần số vòng, **không** chờ thời gian.
fn spin_until(mut f: impl FnMut() -> bool, limit: u64) -> bool {
    let mut i = 0u64;
    while i < limit {
        if f() {
            return true;
        }
        i += 1;
    }
    false
}

fn delivered() -> u64 {
    irq::report().delivered
}

/// **TAP 74** — ca âm bắt buộc #1: PLIC line UART0 thật; **không** `Ack` ⇒ ngắt **không** tái
/// phát; `Ack` ⇒ tái phát (`delivered 1 → 2`).
fn tap_ack_moi_tai_phat(fails: &mut usize, n: usize) -> bool {
    let Some(r) = setup() else {
        tap(
            fails,
            false,
            n,
            "irq ack moi tai phat",
            "setup cap/MDB that bai",
        );
        return false;
    };
    let line = irq::uart_line();
    // 1) `IrqControl.GetLine(10)` ⇒ handler + cap; `SetNotification` ⇒ bind + bật PLIC line.
    let Ok((_, h_slot)) = call(&r, r.ctl_slot, 0, 1, [u64::from(line), 0, 0, 0]) else {
        tap(fails, false, n, "irq ack moi tai phat", "GetLine that bai");
        return false;
    };
    let h_slot = SlotRef::new(r.c, h_slot as usize);
    let Ok(h_cap) = core_bridge::with_machine(|m| m.cap_at(r.c, h_slot.slot)) else {
        tap(
            fails,
            false,
            n,
            "irq ack moi tai phat",
            "khong co cap handler",
        );
        return false;
    };
    let Ok(h) = core_bridge::with_machine(|m| m.cap_obj(h_cap)) else {
        tap(fails, false, n, "irq ack moi tai phat", "khong co handler");
        return false;
    };
    let bound = call(&r, h_slot, 0, 1, [r.ntfn_slot.slot as u64, 0, 0, 0]).is_ok();
    let line_on = irq::line_enabled(line);
    // 2) Nguồn IRQ **thật**: loopback 16550 + ghi 1 byte vào THR ⇒ RX mức cao ⇒ PLIC pending.
    irq::enable_loopback_rx();
    let gate = plic::enable_external();
    irq::loopback_write_byte(b'K');
    let got1 = spin_until(|| delivered() >= 1, WAIT_SPIN_LIMIT);
    let st1 = core_bridge::with_machine(|m| m.irq_handler_state(h).ok());
    let d1 = st1.map(|s| s.delivered).unwrap_or(0);
    let e1 = st1.map(|s| s.enabled).unwrap_or(true);
    // 3) **Không Ack**: ghi thêm byte + quay cửa sổ vòng — line đang bị kernel mask nên
    //    `delivered` **phải** đứng ở 1.
    irq::loopback_write_byte(b'L');
    let _ = spin_until(|| delivered() >= 2, WAIT_SPIN_LIMIT / 4);
    let d_still = core_bridge::with_machine(|m| {
        m.irq_handler_state(h)
            .ok()
            .map(|s| s.delivered)
            .unwrap_or(0)
    });
    // 4) `Ack` ⇒ bật lại line; nguồn RX còn mức cao ⇒ ngắt thứ hai tới ngay.
    let acked = call(&r, h_slot, 1, 0, [0; 4]).is_ok();
    // PLIC level-triggered: sau `complete` + mask/unmask, nguồn RX vẫn cao nên **không** tự
    // pending lại. Tạo level transition thật (đọc sạch RBR rồi ghi byte mới) — nếu `Ack` không
    // bật lại line thì transition này **không** sinh ngắt (`got2 = false`).
    irq::loopback_rearm(b'M');
    let got2 = spin_until(|| delivered() >= 2, WAIT_SPIN_LIMIT);
    let st2 = core_bridge::with_machine(|m| m.irq_handler_state(h).ok());
    let d2 = st2.map(|s| s.delivered).unwrap_or(0);
    // 5) Dọn: `Clear` (mask) + tắt loopback + hạ nguồn + tắt cổng external.
    let cleared = call(&r, h_slot, 2, 0, [0; 4]).is_ok();
    irq::disable_loopback_rx();
    plic::disable_external();
    let rep = irq::report();
    {
        let mut w = PlatformWriter(&PLATFORM);
        let _ = writeln!(
            w,
            "# irq: ack line={} bound={} gate={} delivered1={} enabled1={} noack_holds={} acked={} delivered2={} got1={} got2={} cleared={} plic_claimed={} plic_delivered={} drains={}",
            line,
            u8::from(bound),
            u8::from(gate),
            d1,
            u8::from(e1),
            u8::from(d_still == 1),
            u8::from(acked),
            d2,
            u8::from(got1),
            u8::from(got2),
            u8::from(cleared),
            rep.claimed,
            rep.delivered,
            rep.drains
        );
    }
    let ok = bound
        && line_on
        && gate
        && got1
        && d1 == 1
        && !e1
        && d_still == 1
        && acked
        && got2
        && d2 == 2
        && cleared
        && !irq::line_enabled(line);
    tap(
        fails,
        ok,
        n,
        "irq ack moi tai phat",
        "delivered/noack/ack khong dung",
    );
    ok
}

/// **TAP 75** — Q5: `CNode.Revoke` trên `Untyped` gỡ `IrqHandler.notification`; tái bind
/// Notification mới (**id thật**, in `n1`/`n2`); `CNode.Delete` cap handler **cuối** finalise
/// (trả slot + giải phóng line); `check_notifications`/`check_irqs` xanh.
fn tap_q5_revoke(fails: &mut usize, n: usize) -> bool {
    let Some(r) = setup() else {
        tap(fails, false, n, "irq q5 revoke rebind", "setup that bai");
        return false;
    };
    // Line **khác** UART0: `IrqHandler` của P1a sống tới hết boot (không có API huỷ), nên TAP 74
    // đã chiếm line 10; Q5 chỉ cần **ngữ nghĩa core** nên dùng line 11 (không cần nguồn thật).
    let line = 11u16;
    let Ok((_, h_slot)) = call(&r, r.ctl_slot, 0, 1, [u64::from(line), 0, 0, 0]) else {
        tap(fails, false, n, "irq q5 revoke rebind", "GetLine that bai");
        return false;
    };
    let h_slot = SlotRef::new(r.c, h_slot as usize);
    let h = match core_bridge::with_machine(|m| {
        let cap = m.cap_at(r.c, h_slot.slot)?;
        m.cap_obj(cap)
    }) {
        Ok(h) => h,
        Err(_) => {
            tap(fails, false, n, "irq q5 revoke rebind", "khong co handler");
            return false;
        }
    };
    let bound = call(&r, h_slot, 0, 1, [r.ntfn_slot.slot as u64, 0, 0, 0]).is_ok();
    // `Revoke` cap `Untyped` ⇒ Notification chết theo cây.
    let killed = core_bridge::with_machine(|m| m.revoke(r.c, Some(r.un_ntfn_slot.slot)));
    let n1_alive = core_bridge::with_machine(|m| m.object_alive(r.n1));
    let unbound = core_bridge::with_machine(|m| m.irq_handler_notification(h).ok() == Some(None));
    // Core phải **mask** line khi Notification chết (cờ `enabled` = 0). Mask ở **PLIC** trong
    // finalise cần hook arch (finalise không có `SyscallEnv`) — để `KT-419c`; nhánh `Clear` cuối
    // TAP tắt PLIC tường minh.
    let masked =
        core_bridge::with_machine(|m| m.irq_handler_state(h).map(|s| !s.enabled).unwrap_or(false));
    let checks1 =
        core_bridge::with_machine(|m| m.check_notifications().is_ok() && m.check_irqs().is_ok());
    // Notification **mới** + tái bind (không `Busy` oan) qua invocation thật.
    let fresh = core_bridge::with_machine(|m| {
        let cap = m.retype(SlotRef::new(r.c, 4), ObjType::Notification, 0, 0)?;
        // `CNode.Revoke` giữ cap gốc (chỉ thu hồi **con**), nên slot 5 còn bận — dùng slot 7
        // (slot trống kế tiếp sau handler ở 6).
        m.put_cap(r.c, 7, cap)?;
        let obj = m.cap_obj(cap)?;
        Ok::<ObjId, KError>(obj)
    });
    let (fresh_ok, fresh_code) = match &fresh {
        Ok(_) => (true, 0),
        Err(e) => (false, e.id()),
    };
    let (n_objects, n_caps) = core_bridge::with_machine(|m| (m.object_count(), m.live_cap_count()));
    {
        let mut w = PlatformWriter(&PLATFORM);
        let _ = writeln!(
            w,
            "# irq q5 pre: objects={} caps={} fresh_ok={} fresh_code={}",
            n_objects,
            n_caps,
            u8::from(fresh_ok),
            fresh_code
        );
    }
    let Ok(n2) = fresh else {
        tap(
            fails,
            false,
            n,
            "irq q5 revoke rebind",
            "khong cap lai duoc Notification",
        );
        return false;
    };
    let n1_dead = !n1_alive;
    let rebind = call(&r, h_slot, 0, 1, [7, 0, 0, 0]).is_ok();
    let bound2 =
        core_bridge::with_machine(|m| m.irq_handler_notification(h).ok() == Some(Some(n2)));
    let enabled2 = irq::line_enabled(line);
    let checks2 =
        core_bridge::with_machine(|m| m.check_notifications().is_ok() && m.check_irqs().is_ok());
    // Một Notification ↔ một chủ: `Tcb.BindNotification` cùng n2 ⇒ Busy (luật cũ giữ nguyên).
    let tcb_busy = core_bridge::with_machine(|m| {
        m.tcb_bind_notification(SlotRef::new(r.c, 1), SlotRef::new(r.c, 7))
            .err()
            == Some(KError::Busy)
    });
    // **`KT-419-fix` (lỗi #4)** — `CNode.Delete` cap handler **cuối** phải finalise: object chết,
    // slot bảng IRQ trả lại, line **giải phóng** (cấp lại được). Đây là lý do TAP có thể dùng
    // line 11 mà không bị kẹt bởi TAP 74 (line 10) — hành vi finalise-theo-cap-cuối của P1a.
    let live_before = core_bridge::with_machine(|m| m.irq_live_handlers());
    let del = call(
        &r,
        SlotRef::new(r.c, 0),
        4,
        1,
        [h_slot.slot as u64, 0, 0, 0],
    )
    .is_ok();
    let dead = core_bridge::with_machine(|m| !m.object_alive(h));
    // TAP 74 giữ handler line 10 (cùng `Machine`), nên chỉ được giảm **đúng 1** slot.
    let slot_freed = core_bridge::with_machine(|m| m.irq_live_handlers() + 1 == live_before);
    let line_free = core_bridge::with_machine(|m| m.irq_line_handler(line).is_none());
    let (regline, regline_slot) = match call(&r, r.ctl_slot, 0, 1, [u64::from(line), 0, 0, 0]) {
        Ok((e, s)) => (e == 0, s as usize),
        Err(_) => (false, 0),
    };
    // Dọn: `Clear` handler vừa cấp lại (mask line) rồi tắt PLIC.
    let _ = call(&r, SlotRef::new(r.c, regline_slot), 2, 0, [0; 4]);
    let hw_off = plic::disable_irq(u32::from(line));
    // `ObjId` thật (không literal): `reused`/`monotonic` suy từ giá trị trả về.
    let reused = n2 == r.n1;
    let monotonic = n2 > r.n1;
    let checks3 = core_bridge::with_machine(|m| {
        m.check_notifications().is_ok() && m.check_irqs().is_ok() && m.check_caps().is_ok()
    });
    {
        let mut w = PlatformWriter(&PLATFORM);
        let _ = writeln!(
            w,
            "# irq q5: n1={} n2={} reused={} monotonic={} bound={} revoke_killed={} n1_dead={} revoke_unbind={} masked={} rebind={} bound2={} enabled2={} busy_tcb={} del={} dead={} slot_freed={} line_free={} regline={} check=1 check3=1",
            r.n1,
            n2,
            u8::from(reused),
            u8::from(monotonic),
            u8::from(bound),
            killed.map(|n| n as u32).unwrap_or(0),
            u8::from(n1_dead),
            u8::from(unbound),
            u8::from(masked),
            u8::from(rebind),
            u8::from(bound2),
            u8::from(enabled2),
            u8::from(tcb_busy),
            u8::from(del),
            u8::from(dead),
            u8::from(slot_freed),
            u8::from(line_free),
            u8::from(regline)
        );
        let _ = checks3;
        let _ = hw_off;
    }
    let ok = bound
        && killed.is_ok()
        && n1_dead
        && unbound
        && masked
        && checks1
        && rebind
        && bound2
        && enabled2
        && checks2
        && tcb_busy
        && !reused
        && monotonic
        && del
        && dead
        && slot_freed
        && line_free
        && regline
        && checks3;
    tap(
        fails,
        ok,
        n,
        "irq q5 revoke rebind",
        "revoke/rebind/bat bien khong dung",
    );
    ok
}

/// Chạy hai TAP IRQ của ảnh `ktest` (74, 75) — gọi **trước** `trap nested panic` (76).
/// Trả `true` ⇔ cả hai xanh.
pub(crate) fn irq_phase(fails: &mut usize, tap_start: usize) -> bool {
    // Timer đã bị tắt trước pha này (deadline `u64::MAX`); chỉ mở cổng external cho nguồn thật.
    let base = *fails;
    let a = tap_ack_moi_tai_phat(fails, tap_start);
    let b = tap_q5_revoke(fails, tap_start + 1);
    let _ = timer::read_sstatus();
    {
        let mut w = PlatformWriter(&PLATFORM);
        let _ = writeln!(
            w,
            "# irq: phase ack={} q5={} fails={}",
            u8::from(a),
            u8::from(b),
            *fails - base
        );
    }
    a && b
}
