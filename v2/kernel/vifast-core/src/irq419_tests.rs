// SPDX-License-Identifier: Apache-2.0 OR MIT
//! **`KT-419`** (`D2-269`) — test host **đầy đủ** cho hai object IRQ mở ở cửa sổ `spec/` W8h-1:
//! `IrqControl.GetLine` (12.0) + `IrqHandler.{SetNotification,Ack,Clear,SetAffinity}` (13.0..3).
//!
//! Vì sao test host: ngữ nghĩa **core** (cấp handler theo line, 1:1 `Notification`, mask/Ack,
//! `CNode.Revoke` gỡ liên kết) không phụ thuộc hook arch (PLIC/GIC/IOAPIC) ⇒ kiểm được trước khi
//! boot QEMU. Bằng chứng **ảnh thật** nằm ở `ktest_irq.rs` (TAP `irq ...`, `expected.txt`).
//!
//! # Ca âm bắt buộc #1 (`mut-irq-no-ack`)
//!
//! [`ack_moi_bat_lai_line`] dùng `FakeEnv` ghi lại **mọi** lượt [`SyscallEnv::irq_line_set`]:
//! `Ack` **phải** gọi `set(line, true)` — đột biến `mut-irq-no-ack` bỏ đúng lượt đó nên test này
//! ĐỎ ở tầng host (mutants.toml `expect=red`), bổ sung cho TAP ảnh thật (ngắt không tái phát).
//!
//! # Q5 (`D2-269`)
//! [`q5_revoke_unbind_va_tai_bind`]: `CNode.Revoke` trên cap `Untyped` giết `Notification` ⇒
//! `IrqHandler.notification == None` + line bị mask; `Notification` **mới** (object id khác) bind
//! lại được, và `check_notifications`/`check_irqs` xanh — không còn "bind hai chỗ".
#![cfg(test)]

extern crate std;

use crate::error::{KError, ObjId, ObjType, SlotRef};
use crate::invoke;
use crate::machine::Machine;
use crate::spec::{RIGHTS_ALL, RIGHT_READ};
use crate::syscall::SyscallEnv;

/// Một lượt `irq_line_set` mà core yêu cầu nền tảng làm.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct LineOp {
    line: u16,
    enabled: bool,
}

/// Hook arch giả — ghi lại `irq_line_set`, khai `irq_line_count = 32` (giả lập PLIC nhỏ).
struct FakeEnv {
    ops: [Option<LineOp>; 8],
    n_ops: usize,
    lines: u16,
    /// `true` ⇔ hook `irq_line_set` trả lỗi (ca âm "hook nền tảng lỗi", `KT-419-fix`).
    fail: bool,
}

impl FakeEnv {
    fn new(lines: u16) -> Self {
        Self {
            ops: [None; 8],
            n_ops: 0,
            lines,
            fail: false,
        }
    }

    fn last(&self) -> Option<LineOp> {
        if self.n_ops == 0 {
            None
        } else {
            self.ops[self.n_ops - 1]
        }
    }

    fn count(&self) -> usize {
        self.n_ops
    }
}

impl SyscallEnv for FakeEnv {
    fn put_str(&mut self, _ptr: u64, len: u64) -> Result<u64, u64> {
        Ok(len)
    }
    fn resolve_addr(&mut self, _va: u64) -> Result<(u32, u32), u64> {
        Err(11)
    }
    fn now_ns(&mut self) -> u64 {
        0
    }
    fn features(&mut self) -> u64 {
        0
    }
    fn num_harts(&mut self) -> u64 {
        1
    }
    fn irq_line_count(&mut self) -> u16 {
        self.lines
    }
    fn irq_line_set(&mut self, line: u16, enabled: bool) -> Result<(), u64> {
        if self.n_ops < self.ops.len() {
            self.ops[self.n_ops] = Some(LineOp { line, enabled });
            self.n_ops += 1;
        }
        if self.fail {
            // Vẫn ghi nhận lượt gọi để test kiểm "đã thử", rồi trả lỗi ABI.
            return Err(KError::IllegalOperation.id() as u64);
        }
        Ok(())
    }
}

/// `MessageInfo`: `length` (bit 28..) = số MR dùng, `label` (bit 0..) = method, `caps = 0`.
fn info(label: u32, len: u8) -> u64 {
    u64::from(len) << 28 | u64::from(label)
}

fn call(
    m: &mut Machine,
    tcb: ObjId,
    slot: SlotRef,
    label: u32,
    len: u8,
    mrs: [u64; 4],
    env: &mut FakeEnv,
) -> Result<(u64, u64), u64> {
    invoke::dispatch(m, tcb, slot, info(label, len), &mrs, env)
}

/// Cảnh: CNode 32 slot.
///
/// | Slot | Cap |
/// |---|---|
/// | 0 | CNode tự |
/// | 1 | TCB (cspace = 0) |
/// | 2 | `Notification` n1 (retype từ u_ntfn) |
/// | 3 | `IrqControl` (kernel object — `D2-269` Q1) |
/// | 4 | `Untyped` RAM |
/// | 5 | `Untyped` riêng cho Notification (Q5 revoke) |
/// | 6.. | handler do `GetLine` cấp (slot trống đầu tiên) |
struct Rig {
    m: Machine,
    c: ObjId,
    tcb: ObjId,
    tcb_slot: SlotRef,
    ctl_slot: SlotRef,
    n1: ObjId,
    n1_slot: SlotRef,
}

fn rig() -> Rig {
    let mut m = Machine::<crate::store::StaticStore, crate::observer::TestObserver>::new();
    let u = m.add_untyped(0x8300_0000, 1 << 16);
    let u_ntfn = m.add_untyped(0x8400_0000, 1 << 12);
    let c = m.add_cnode(32);
    let self_cap = m.root_cap(c);
    m.put_cap(c, 0, self_cap).expect("self cap");
    let u_cap = m.root_cap(u);
    m.put_cap(c, 4, u_cap).expect("cap untyped");
    let un_cap = m.root_cap(u_ntfn);
    m.put_cap(c, 5, un_cap).expect("cap untyped ntfn");
    let tcb_cap = m
        .retype(SlotRef::new(c, 4), ObjType::Tcb, 0, 0)
        .expect("retype tcb");
    m.put_cap(c, 1, tcb_cap).expect("cap tcb");
    m.tcb_configure(SlotRef::new(c, 1), Some(SlotRef::new(c, 0)))
        .expect("cspace = c");
    let n1_cap = m
        .retype(SlotRef::new(c, 5), ObjType::Notification, 0, 0)
        .expect("retype ntfn");
    m.put_cap(c, 2, n1_cap).expect("cap ntfn");
    // **D2-269 Q1** — `IrqControl` **chỉ** dựng qua `add_kernel_object` (kernel giữ cap gốc).
    let ctl = m.add_kernel_object(ObjType::IrqControl);
    let ctl_cap = m.root_cap(ctl);
    assert_eq!(m.object_type(ctl), Some(ObjType::IrqControl));
    m.put_cap(c, 3, ctl_cap).expect("cap irq control");
    let tcb = m.cap_obj(tcb_cap).expect("obj tcb");
    let n1 = m.cap_obj(n1_cap).expect("obj ntfn");
    Rig {
        m,
        c,
        tcb,
        tcb_slot: SlotRef::new(c, 1),
        ctl_slot: SlotRef::new(c, 3),
        n1,
        n1_slot: SlotRef::new(c, 2),
    }
}

impl Rig {
    /// `GetLine(line)` → `(slot, handler)`; kiểm cap mới nằm đúng slot trả về.
    fn get_line(&mut self, line: u64, env: &mut FakeEnv) -> (usize, ObjId) {
        let (err, slot) = call(
            &mut self.m,
            self.tcb,
            self.ctl_slot,
            0,
            1,
            [line, 0, 0, 0],
            env,
        )
        .expect("GetLine phải Ok");
        assert_eq!(err, 0, "GetLine trả error = 0");
        let slot = slot as usize;
        let cap = self.m.cap_at(self.c, slot).expect("cap handler");
        let obj = self.m.cap_obj(cap).expect("obj handler");
        (slot, obj)
    }
}

/// **`D2-269` Q1/Q2** — `IrqControl` **không** là đích `Untyped.Retype`; `IrqHandler` cũng không.
/// Nếu mở `Retype` cho `IrqControl` thì tiến trình U-mode thường chiếm được line UART/timer.
#[test]
fn irq_control_khong_retype_duoc() {
    let mut r = rig();
    for ty in [ObjType::IrqControl, ObjType::IrqHandler] {
        let e =
            r.m.retype(SlotRef::new(r.c, 4), ty, 0, 0)
                .expect_err("Retype hai object IRQ phải NotSupported");
        assert_eq!(
            e,
            KError::NotSupported,
            "{ty:?} phải NotSupported (D2-269 Q1/Q2)"
        );
    }
    // `is_core()` (nhãn ABI) đúng: hai object đã lên `core` ở spec.
    assert!(ObjType::IrqControl.is_core() && ObjType::IrqHandler.is_core());
    // `Untyped` vẫn retype được loại khác (đường không bị chặn nhầm).
    r.m.retype(SlotRef::new(r.c, 4), ObjType::Notification, 0, 0)
        .expect("Notification vẫn retype được");
}

/// **`D2-269` Q1** — `IrqControl` dựng qua `add_kernel_object` cấp handler theo line; cùng line
/// lần hai ⇒ `Busy` 14 (`spec/abi.toml` `[error].14` "tài nguyên đang bận (vd IRQ line)").
#[test]
fn get_line_cap_handler_va_trung_line_busy() {
    let mut r = rig();
    let mut env = FakeEnv::new(32);
    let (slot, h) = r.get_line(10, &mut env);
    assert_eq!(r.m.object_type(h), Some(ObjType::IrqHandler));
    assert_eq!(r.m.irq_handler_line(h).expect("line"), 10);
    assert_eq!(r.m.irq_live_handlers(), 1);
    let idx = r.m.irq_handler_index(h).expect("idx");
    assert_eq!(
        r.m.irq_handler_object(idx),
        Some(h),
        "body idx ↔ object handler"
    );
    assert_eq!(slot, 6, "slot trống đầu tiên sau 0..5");
    // Trùng line ⇒ Busy 14, **không** cấp thêm handler.
    let e = call(&mut r.m, r.tcb, r.ctl_slot, 0, 1, [10, 0, 0, 0], &mut env)
        .expect_err("trùng line phải lỗi");
    assert_eq!(e, KError::Busy.id() as u64);
    assert_eq!(r.m.irq_live_handlers(), 1);
    // Line khác ⇒ Ok, handler thứ hai.
    let (_s2, h2) = r.get_line(11, &mut env);
    assert_ne!(h, h2);
    // Line ngoài dải nền tảng ⇒ RangeError 19.
    let e = call(&mut r.m, r.tcb, r.ctl_slot, 0, 1, [33, 0, 0, 0], &mut env)
        .expect_err("line ngoài dải phải lỗi");
    assert_eq!(e, KError::RangeError.id() as u64);
    // Nền tảng không có IRQ ⇒ NotSupported 18 (fail-closed), arity sai ⇒ RangeError.
    let mut no_irq = FakeEnv::new(0);
    let e = call(&mut r.m, r.tcb, r.ctl_slot, 0, 1, [1, 0, 0, 0], &mut no_irq)
        .expect_err("không có IRQ phải NotSupported");
    assert_eq!(e, KError::NotSupported.id() as u64);
    let e =
        call(&mut r.m, r.tcb, r.ctl_slot, 0, 0, [0; 4], &mut env).expect_err("arity 0 phải lỗi");
    assert_eq!(e, KError::RangeError.id() as u64);
    // `GetMsi` chưa cài (`install_at = "KT-419c"`) ⇒ NotSupported 18, **không** Ok giả.
    let e = call(&mut r.m, r.tcb, r.ctl_slot, 1, 2, [0, 1, 0, 0], &mut env)
        .expect_err("GetMsi chưa cài");
    assert_eq!(e, KError::NotSupported.id() as u64);
    r.m.check_caps().expect("check_caps");
    r.m.check_irqs().expect("check_irqs");
}

/// **`D2-269`** — `SetNotification` 1:1: bind Ok + bật line; bind lại **chính nó** idempotent;
/// Notification đã gắn TCB khác ⇒ `Busy`; handler đã gắn Notification khác ⇒ `IllegalOperation`;
/// CPTR sai loại ⇒ `WrongObjectType`; CPTR ngoài bảng ⇒ `InvalidCapability`.
#[test]
fn set_notification_mot_mot_va_bat_line() {
    let mut r = rig();
    let mut env = FakeEnv::new(32);
    let (_slot, h) = r.get_line(10, &mut env);
    let h_slot = SlotRef::new(r.c, 6);
    // Bind Ok ⇒ hook bật line 10.
    let before = env.count();
    call(&mut r.m, r.tcb, h_slot, 0, 1, [2, 0, 0, 0], &mut env).expect("bind");
    assert_eq!(r.m.irq_handler_notification(h).expect("bound"), Some(r.n1));
    assert_eq!(env.count(), before + 1);
    assert_eq!(
        env.last(),
        Some(LineOp {
            line: 10,
            enabled: true
        })
    );
    assert!(r.m.irq_line_enabled(10), "bind Notification ⇒ line bật");
    // Idempotent: bind lại chính nó **không** lỗi (và không nhân đôi trạng thái).
    call(&mut r.m, r.tcb, h_slot, 0, 1, [2, 0, 0, 0], &mut env).expect("bind lại");
    assert_eq!(r.m.irq_handler_notification(h).expect("bound"), Some(r.n1));
    // Notification thứ hai đã gắn TCB ⇒ Busy (một Notification ↔ một chủ).
    let n2_cap =
        r.m.retype(SlotRef::new(r.c, 5), ObjType::Notification, 0, 0)
            .expect("retype ntfn2");
    r.m.put_cap(r.c, 7, n2_cap).expect("slot 7");
    let n2 = r.m.cap_obj(n2_cap).expect("obj n2");
    r.m.tcb_configure(r.tcb_slot, Some(SlotRef::new(r.c, 0)))
        .expect("cspace");
    r.m.tcb_bind_notification(r.tcb_slot, SlotRef::new(r.c, 7))
        .expect("TCB bind n2");
    let (_s2, h2) = r.get_line(11, &mut env);
    let h2_slot = SlotRef::new(r.c, 8);
    let e = call(&mut r.m, r.tcb, h2_slot, 0, 1, [7, 0, 0, 0], &mut env)
        .expect_err("Notification đã gắn TCB ⇒ Busy");
    assert_eq!(e, KError::Busy.id() as u64);
    assert_eq!(r.m.irq_handler_notification(h2).expect("chưa gắn"), None);
    // Handler đã gắn Notification khác ⇒ IllegalOperation 17.
    let e = call(&mut r.m, r.tcb, h_slot, 0, 1, [7, 0, 0, 0], &mut env)
        .expect_err("Handler đã gắn ntfn khác");
    assert_eq!(e, KError::IllegalOperation.id() as u64);
    // CPTR sai loại (TCB) ⇒ WrongObjectType; CPTR ngoài bảng ⇒ InvalidCapability.
    let e = call(&mut r.m, r.tcb, h2_slot, 0, 1, [1, 0, 0, 0], &mut env)
        .expect_err("TCB không phải Notification");
    assert_eq!(e, KError::WrongObjectType.id() as u64);
    let e =
        call(&mut r.m, r.tcb, h2_slot, 0, 1, [99, 0, 0, 0], &mut env).expect_err("CPTR ngoài bảng");
    assert_eq!(e, KError::InvalidCapability.id() as u64);
    // Quyền: cap handler chỉ đọc ⇒ InsufficientRights 3.
    let ro =
        r.m.mint(h_slot, SlotRef::new(r.c, 9), RIGHT_READ, None)
            .expect("mint ro");
    let ro_slot = SlotRef::new(r.c, 9);
    assert_eq!(r.m.cap_info(ro).expect("info").rights, RIGHT_READ);
    let e = call(&mut r.m, r.tcb, ro_slot, 0, 1, [2, 0, 0, 0], &mut env)
        .expect_err("thiếu RIGHT_WRITE");
    assert_eq!(e, KError::InsufficientRights.id() as u64);
    r.m.check_notifications().expect("check_notifications");
    r.m.check_irqs().expect("check_irqs");
    let _ = n2;
}

/// **Ca âm bắt buộc #1** (`D2-269`) — kernel **mask** khi giao ngắt; **chỉ** `Ack` mới bật lại
/// line. Test này ĐỎ dưới đột biến `mut-irq-no-ack` (Ack không gọi `irq_line_set`).
#[test]
fn ack_moi_bat_lai_line() {
    let mut r = rig();
    let mut env = FakeEnv::new(32);
    let (_slot, h) = r.get_line(10, &mut env);
    let h_slot = SlotRef::new(r.c, 6);
    call(&mut r.m, r.tcb, h_slot, 0, 1, [2, 0, 0, 0], &mut env).expect("bind");
    assert!(r.m.irq_line_enabled(10));
    // Giao một ngắt (kernel-side): line bị mask, `delivered = 1`, `acked = 0`.
    assert_eq!(r.m.irq_deliver(10), Some(h));
    let st = r.m.irq_handler_state(h).expect("state");
    assert_eq!((st.delivered, st.acked, st.enabled), (1, 0, false));
    assert_eq!(st.pending_ack(), 1);
    // `Ack` **phải** phát sinh đúng **một** lượt hook bật line (ca âm #1: đột biến
    // `mut-irq-no-ack` bỏ lượt này ⇒ `count` không tăng ⇒ ĐỎ).
    let before_ack = env.count();
    call(&mut r.m, r.tcb, h_slot, 1, 0, [0; 4], &mut env).expect("Ack lần 1");
    assert_eq!(
        env.count(),
        before_ack + 1,
        "Ack phải gọi irq_line_set đúng một lần (ca âm #1)"
    );
    let st = r.m.irq_handler_state(h).expect("state");
    assert_eq!((st.delivered, st.acked, st.enabled), (1, 1, true));
    let e = call(&mut r.m, r.tcb, h_slot, 1, 0, [0; 4], &mut env)
        .expect_err("Ack lần hai khi không còn ngắt chờ");
    assert_eq!(e, KError::IllegalOperation.id() as u64);
    // Bằng chứng chống đột biến: `Ack` **phải** yêu cầu nền tảng bật lại line.
    assert_eq!(
        env.last(),
        Some(LineOp {
            line: 10,
            enabled: true
        })
    );
    // `Clear` xoá trạng thái + mask line (hook tắt) — idempotent.
    let before = env.count();
    call(&mut r.m, r.tcb, h_slot, 2, 0, [0; 4], &mut env).expect("Clear");
    let st = r.m.irq_handler_state(h).expect("state");
    assert_eq!((st.delivered, st.acked, st.enabled), (0, 0, false));
    assert_eq!(env.count(), before + 1);
    assert_eq!(
        env.last(),
        Some(LineOp {
            line: 10,
            enabled: false
        })
    );
    call(&mut r.m, r.tcb, h_slot, 2, 0, [0; 4], &mut env).expect("Clear idempotent");
    r.m.check_irqs().expect("check_irqs");
}

/// **`D2-269` Q5** — `CNode.Revoke` trên cap `Untyped` giết `Notification`:
/// (a) `IrqHandler.notification` về `None` + line bị mask;
/// (b) `ObjId` **không** tái dùng ở core (id đơn điệu), nên "tái dùng" được kiểm bằng **tái bind**
///     một Notification mới + `check_notifications`/`check_irqs` xanh (không còn "bind hai chỗ").
#[test]
fn q5_revoke_unbind_va_tai_bind() {
    let mut r = rig();
    let mut env = FakeEnv::new(32);
    let (_slot, h) = r.get_line(10, &mut env);
    let h_slot = SlotRef::new(r.c, 6);
    call(&mut r.m, r.tcb, h_slot, 0, 1, [2, 0, 0, 0], &mut env).expect("bind");
    assert_eq!(r.m.irq_handler_notification(h).expect("bound"), Some(r.n1));
    assert!(r.m.irq_line_enabled(10));
    // `Revoke` cap Untyped ở slot 5 ⇒ Notification chết theo cây.
    let killed = r.m.revoke(r.c, Some(5)).expect("revoke untyped");
    assert!(killed >= 1, "phải thu hồi ≥ 1 cap");
    assert!(!r.m.object_alive(r.n1), "Notification phải chết");
    assert_eq!(
        r.m.irq_handler_notification(h).expect("gỡ binding"),
        None,
        "Q5: Revoke phải gỡ IrqHandler.notification"
    );
    assert!(
        !r.m.irq_line_enabled(10),
        "Q5: line phải bị mask khi Notification chết"
    );
    r.m.check_notifications()
        .expect("check_notifications sau revoke");
    r.m.check_irqs().expect("check_irqs sau revoke");
    // Tái bind một Notification **mới** — phải Ok (không Busy oan), qua invocation thật.
    let n2_cap =
        r.m.retype(SlotRef::new(r.c, 4), ObjType::Notification, 0, 0)
            .expect("retype ntfn mới");
    r.m.put_cap(r.c, 7, n2_cap).expect("slot 7");
    let n2 = r.m.cap_obj(n2_cap).expect("obj n2");
    assert_ne!(n2, r.n1, "core không tái dùng ObjId (id đơn điệu)");
    call(&mut r.m, r.tcb, h_slot, 0, 1, [7, 0, 0, 0], &mut env).expect("tái bind");
    assert_eq!(r.m.irq_handler_notification(h).expect("bound"), Some(n2));
    assert!(r.m.irq_line_enabled(10));
    // Một Notification ↔ một chủ: gắn n2 cho TCB khác phải Busy (vẫn giữ luật cũ).
    r.m.tcb_bind_notification(r.tcb_slot, SlotRef::new(r.c, 7))
        .expect_err("n2 đã thuộc handler ⇒ Busy");
    r.m.check_notifications().expect("check_notifications cuối");
    r.m.check_irqs().expect("check_irqs cuối");
    // Giao ngắt sau tái bind vẫn tới đúng Notification mới.
    assert_eq!(r.m.irq_deliver(10), Some(h));
    assert!(!r.m.irq_line_enabled(10));
    r.m.check_irqs().expect("check_irqs sau deliver");
    let _ = RIGHTS_ALL;
}

/// **`D2-269`** — `SetAffinity`: `KT-419` ghim BSP `hart = 0`; hart khác ⇒ `RangeError` 19
/// (đa hart để `KT-419c`); arity sai ⇒ `InvalidArgument` 5.
#[test]
fn set_affinity_ghim_bsp() {
    let mut r = rig();
    let mut env = FakeEnv::new(32);
    let (_slot, h) = r.get_line(10, &mut env);
    let h_slot = SlotRef::new(r.c, 6);
    call(&mut r.m, r.tcb, h_slot, 3, 1, [0, 0, 0, 0], &mut env).expect("hart 0");
    assert_eq!(r.m.irq_handler_state(h).expect("state").hart, 0);
    let e = call(&mut r.m, r.tcb, h_slot, 3, 1, [1, 0, 0, 0], &mut env)
        .expect_err("hart 1 chưa hỗ trợ");
    assert_eq!(e, KError::RangeError.id() as u64);
    let e =
        call(&mut r.m, r.tcb, h_slot, 3, 1, [999, 0, 0, 0], &mut env).expect_err("hart ngoài u8");
    assert_eq!(e, KError::RangeError.id() as u64);
    let e = call(&mut r.m, r.tcb, h_slot, 3, 0, [0; 4], &mut env).expect_err("arity 0");
    assert_eq!(e, KError::InvalidArgument.id() as u64);
    let _ = h;
}

/// **`D2-269`** — `check_notifications` bắt **hai chủ**: nếu ai đó gán trực tiếp
/// `IrqHandler.notification` trùng TCB đã bind, bất biến phải đỏ (không chỉ tin API).
#[test]
fn check_notifications_bat_hai_chu() {
    let mut r = rig();
    let mut env = FakeEnv::new(32);
    let (_slot, h) = r.get_line(10, &mut env);
    let _ = h;
    // Gắn Notification cho TCB (hợp lệ), rồi **ép** bảng IRQ trỏ cùng Notification.
    r.m.tcb_configure(r.tcb_slot, Some(SlotRef::new(r.c, 0)))
        .expect("cspace");
    r.m.tcb_bind_notification(r.tcb_slot, r.n1_slot)
        .expect("TCB bind n1");
    let idx = r.m.irq_handler_index(h).expect("idx");
    r.m.irqs.entries[idx].notification = r.n1;
    let e = r.m.check_notifications().expect_err("hai chủ phải bị bắt");
    std::println!("# irq hai chu: {e:?}");
    assert!(
        std::format!("{e:?}").contains("hai noi"),
        "lỗi phải nêu bind hai nơi, nhận {e:?}"
    );
}

/// **`KT-419-fix`** (review W8h-1, lỗi #1) — biên line của `IrqControl.GetLine`: PLIC chỉ có
/// `1..=1023`; `GetLine(0)` và `GetLine(1024)` phải `RangeError` 19 (trước bản vá trả `Ok` rồi
/// `SetNotification` `IllegalOperation` ⇒ line/handler kẹt). Biên dương `1` và `1023` phải `Ok`.
#[test]
fn get_line_bien_0_1_1023_1024() {
    let mut r = rig();
    let mut env = FakeEnv::new(1023);
    let call_line = |r: &mut Rig, env: &mut FakeEnv, line: u64| {
        call(&mut r.m, r.tcb, r.ctl_slot, 0, 1, [line, 0, 0, 0], env)
    };
    // Biên âm: 0 là "không có nguồn" — KHÔNG được cấp handler.
    assert_eq!(
        call_line(&mut r, &mut env, 0).expect_err("GetLine(0) phải lỗi"),
        KError::RangeError.id() as u64
    );
    assert_eq!(
        r.m.irq_live_handlers(),
        0,
        "GetLine(0) không được tạo handler"
    );
    // Biên dương thấp nhất.
    let (e1, s1) = call_line(&mut r, &mut env, 1).expect("GetLine(1) phải Ok");
    assert_eq!(e1, 0);
    assert_eq!(r.m.irq_live_handlers(), 1);
    assert_eq!(s1 as usize, 6, "slot trống đầu tiên");
    // Biên dương cao nhất (1023).
    let (e2, _s2) = call_line(&mut r, &mut env, 1023).expect("GetLine(1023) phải Ok");
    assert_eq!(e2, 0);
    assert_eq!(r.m.irq_live_handlers(), 2);
    // Biên âm cao: 1024 > 1023 ⇒ RangeError, không cấp handler thứ ba.
    assert_eq!(
        call_line(&mut r, &mut env, 1024).expect_err("GetLine(1024) phải lỗi"),
        KError::RangeError.id() as u64
    );
    assert_eq!(r.m.irq_live_handlers(), 2);
    r.m.check_irqs().expect("check_irqs");
}

/// **`KT-419-fix`** (review W8h-1, lỗi #2) — hook nền tảng lỗi ⇒ **core không đổi** (nguyên tử):
/// `SetNotification`/`Ack`/`Clear` trả `IllegalOperation` và giữ trạng thái cũ, retry được khi
/// hook lành (trước bản vá: core sửa trước rồi hook lỗi ⇒ core/HW lệch, `Ack` mất trạng thái).
#[test]
fn hook_loi_thi_core_khong_doi_va_retry_duoc() {
    let mut r = rig();
    let mut env = FakeEnv::new(32);
    let (_slot, h) = r.get_line(10, &mut env);
    let h_slot = SlotRef::new(r.c, 6);
    // SetNotification: hook lỗi ⇒ chưa bind, line vẫn masked.
    env.fail = true;
    let e = call(&mut r.m, r.tcb, h_slot, 0, 1, [2, 0, 0, 0], &mut env)
        .expect_err("hook lỗi ⇒ SetNotification lỗi");
    assert_eq!(e, KError::IllegalOperation.id() as u64);
    assert_eq!(
        r.m.irq_handler_notification(h).expect("chưa bind"),
        None,
        "hook lỗi KHÔNG được commit binding"
    );
    assert!(!r.m.irq_handler_state(h).expect("state").enabled);
    assert!(!r.m.irq_line_enabled(10));
    // Retry khi hook lành ⇒ Ok.
    env.fail = false;
    call(&mut r.m, r.tcb, h_slot, 0, 1, [2, 0, 0, 0], &mut env).expect("retry bind");
    assert_eq!(r.m.irq_handler_notification(h).expect("bound"), Some(r.n1));
    // Giao một ngắt rồi cho hook lỗi: `Ack` phải lỗi và **giữ** `acked` để retry được.
    assert_eq!(r.m.irq_deliver(10), Some(h));
    env.fail = true;
    let e = call(&mut r.m, r.tcb, h_slot, 1, 0, [0; 4], &mut env).expect_err("hook lỗi ⇒ Ack lỗi");
    assert_eq!(e, KError::IllegalOperation.id() as u64);
    let st = r.m.irq_handler_state(h).expect("state");
    assert_eq!(
        (st.delivered, st.acked, st.enabled),
        (1, 0, false),
        "hook lỗi ⇒ Ack KHÔNG được commit (retry được)"
    );
    env.fail = false;
    call(&mut r.m, r.tcb, h_slot, 1, 0, [0; 4], &mut env).expect("retry Ack");
    let st = r.m.irq_handler_state(h).expect("state");
    assert_eq!((st.delivered, st.acked, st.enabled), (1, 1, true));
    // Clear: hook lỗi ⇒ giữ `delivered/acked`, retry khi lành.
    assert_eq!(r.m.irq_deliver(10), Some(h));
    env.fail = true;
    let e =
        call(&mut r.m, r.tcb, h_slot, 2, 0, [0; 4], &mut env).expect_err("hook lỗi ⇒ Clear lỗi");
    assert_eq!(e, KError::IllegalOperation.id() as u64);
    let st = r.m.irq_handler_state(h).expect("state");
    assert_eq!(
        (st.delivered, st.acked),
        (2, 1),
        "Clear lỗi không xoá trạng thái"
    );
    env.fail = false;
    call(&mut r.m, r.tcb, h_slot, 2, 0, [0; 4], &mut env).expect("retry Clear");
    let st = r.m.irq_handler_state(h).expect("state");
    assert_eq!((st.delivered, st.acked, st.enabled), (0, 0, false));
    r.m.check_irqs().expect("check_irqs");
}

/// **`KT-419-fix`** (review W8h-1, lỗi #3) — Q5 đúng **giá trị thật**: `ObjId` của core là
/// **đơn điệu** (không tái dùng), nên "tái dùng" đo bằng **giá trị** `n1`/`n2` (không literal):
/// Notification mới khác id và bind lại được; nếu ai đó ép bảng trỏ id Notification **đã chết**
/// (mô phỏng tái dùng sai) thì `check_irqs` phải ĐỎ.
#[test]
fn q5_id_that_va_id_chet_khong_tro_nham() {
    let mut r = rig();
    let mut env = FakeEnv::new(32);
    let (_slot, h) = r.get_line(10, &mut env);
    let h_slot = SlotRef::new(r.c, 6);
    call(&mut r.m, r.tcb, h_slot, 0, 1, [2, 0, 0, 0], &mut env).expect("bind n1");
    let n1 = r.n1;
    let killed = r.m.revoke(r.c, Some(5)).expect("revoke untyped");
    assert!(killed >= 1);
    assert!(!r.m.object_alive(n1));
    assert_eq!(r.m.irq_handler_notification(h).expect("gỡ"), None);
    // Notification mới — cùng đường `Retype`; id **phải khác** và lớn hơn (monotonic).
    let n2_cap =
        r.m.retype(SlotRef::new(r.c, 4), ObjType::Notification, 0, 0)
            .expect("retype n2");
    r.m.put_cap(r.c, 7, n2_cap).expect("slot 7");
    let n2 = r.m.cap_obj(n2_cap).expect("obj n2");
    let reused = n2 == n1;
    let monotonic = n2 > n1;
    std::println!(
        "# q5 id: n1={n1} n2={n2} reused={} monotonic={}",
        u8::from(reused),
        u8::from(monotonic)
    );
    assert!(!reused, "core không tái dùng ObjId (id đơn điệu)");
    assert!(monotonic, "ObjId mới phải lớn hơn id đã chết");
    call(&mut r.m, r.tcb, h_slot, 0, 1, [7, 0, 0, 0], &mut env).expect("tái bind");
    assert_eq!(r.m.irq_handler_notification(h).expect("bound"), Some(n2));
    // Mô phỏng **tái dùng sai**: ép bảng trỏ id đã chết ⇒ bất biến phải bắt.
    let idx = r.m.irq_handler_index(h).expect("idx");
    r.m.irqs.entries[idx].notification = n1;
    let e = r.m.check_irqs().expect_err("id chết phải bị bắt");
    std::println!("# q5 stale: {e:?}");
    r.m.irqs.entries[idx].notification = n2;
    r.m.check_irqs().expect("khôi phục xanh");
}

/// **`KT-419-fix`** (review W8h-1, lỗi #4) — `CNode.Delete` cap `IrqHandler` cuối ⇒ finalise:
/// gỡ binding + trả slot line (trước bản vá object kernel sống tới hết boot và line bị chiếm).
#[test]
fn delete_handler_cap_cuoi_giai_phong_line() {
    let mut r = rig();
    let mut env = FakeEnv::new(32);
    let (_slot, h) = r.get_line(10, &mut env);
    let h_slot = SlotRef::new(r.c, 6);
    call(&mut r.m, r.tcb, h_slot, 0, 1, [2, 0, 0, 0], &mut env).expect("bind");
    assert_eq!(r.m.irq_live_handlers(), 1);
    // `Delete` qua invocation (label 4 trên cap CNode self ở slot 0, MR0 = slot handler).
    call(
        &mut r.m,
        r.tcb,
        SlotRef::new(r.c, 0),
        4,
        1,
        [6, 0, 0, 0],
        &mut env,
    )
    .expect("CNode.Delete handler");
    assert!(!r.m.object_alive(h), "handler phải chết khi mất cap cuối");
    assert_eq!(r.m.irq_live_handlers(), 0, "slot bảng IRQ phải được trả");
    assert!(r.m.irq_handler_index(h).is_err());
    assert_eq!(r.m.irq_line_handler(10), None, "line phải được giải phóng");
    assert_eq!(
        r.m.irq_handler_notification(h).err(),
        Some(KError::InvalidCapability)
    );
    // Notification còn sống nhưng **không còn chủ**.
    assert!(r.m.object_alive(r.n1));
    assert_eq!(r.m.irq_notification_owner(r.n1), None);
    r.m.check_notifications().expect("check_notifications");
    r.m.check_irqs().expect("check_irqs");
    r.m.check_caps().expect("check_caps sau finalise handler");
    // Cấp lại đúng line 10 ⇒ chứng minh line được giải phóng thật.
    let (e2, s2) = call(&mut r.m, r.tcb, r.ctl_slot, 0, 1, [10, 0, 0, 0], &mut env)
        .expect("GetLine lại line 10");
    assert_eq!(e2, 0);
    let _ = s2;
    assert_eq!(r.m.irq_live_handlers(), 1);
}

/// **`KT-419`** — `IrqTable` đúng **288 B**; **`KT-419b`** — `Machine` đúng pin tái neo
/// **181424 B** (`D2-274`: `180112 + IoTable 816 + 496`; trần `184832`/`196608` **không** nới).
#[test]
fn irq_table_dung_288_byte() {
    assert_eq!(
        core::mem::size_of::<crate::core_irq::IrqTable>(),
        288,
        "IrqTable = [IrqHandlerData;16] (256 B) + free-list [u16;16] (32 B)"
    );
    assert_eq!(
        core::mem::size_of::<crate::core_irq::IrqHandlerData>(),
        16,
        "một dòng bảng IRQ phải 16 B"
    );
    assert_eq!(
        core::mem::size_of::<Machine>(),
        181_424,
        "Machine = 180112 + 816 + 496 (KT-419b/D2-274)"
    );
    let f = Machine::footprint();
    assert_eq!(f.total, 181_424);
    assert_eq!(
        f.bytes[crate::footprint::FOOTPRINT_PARTS - 2],
        288,
        "dòng IrqTable đứng ngay trước dòng IoTable"
    );
    assert_eq!(
        f.bytes[crate::footprint::FOOTPRINT_PARTS - 1],
        816,
        "dòng IoTable 816 B (KT-419b)"
    );
    assert_eq!(f.scalars, 311, "bảng IRQ/IO không đổi scalars (pin 311)");
}
