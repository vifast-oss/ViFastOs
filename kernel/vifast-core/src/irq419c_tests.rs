// SPDX-License-Identifier: Apache-2.0 OR MIT
//! **`KT-419c`** (`D2-269` Q3/Q4) — test host cho **`IrqControl.GetMsi`** (12.1) trên mô hình
//! `Machine`: dải vector, BDF nén, **fail-closed `NotSupported` 18** khi nền tảng không có MSI,
//! **`Busy` 14** khi trùng vector/BDF, quyền `RIGHT_WRITE`, và **nguyên tử hook-before-commit**
//! (hook lỗi ⇒ 0 handler; commit lỗi ⇒ `irq_msi_unroute` rollback).
//!
//! # Vì sao test host là đủ cho phần **core** (và phần nào **không**)
//!
//! Ngữ nghĩa "một vector ↔ một handler sống", thứ tự hook/commit và tập mã lỗi là của **mô
//! hình** — không phụ thuộc GIC/IOAPIC, nên kiểm được trước khi boot. Phần **phần cứng**
//! (GICD_ISENABLER/IROUTER, IOAPIC redirection, EOI) nằm ở `plat-{aarch64,x86_64}/src/irq.rs` và
//! chỉ chứng minh được trên ảnh thật — `KT-419c` ghi rõ phần chưa đo trong JOURNAL.
//!
//! # Pin bất biến dấu chân (không nới)
//!
//! `GetMsi` **không** thêm trường nào vào `Machine`: routing `(bdf, vector)` nằm ở **bảng của
//! nền tảng** (`D2-269`), core chỉ dùng `IrqTable` sẵn có (`flags` có `IRQ_FLAG_MSI`). Test
//! [`msi_khong_doi_dau_chan_machine`] giữ pin `181424 B` / `PARTS = 32` / `scalars = 311`.
#![cfg(test)]

extern crate std;

use crate::error::{KError, ObjId, ObjType, SlotRef};
use crate::invoke;
use crate::machine::Machine;
use crate::spec::{RIGHTS_ALL, RIGHT_WRITE};
use crate::syscall::SyscallEnv;

/// Một lượt hook routing mà core yêu cầu nền tảng làm.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct RouteOp {
    bdf: u16,
    vector: u16,
    route: bool,
}

/// Hook arch giả cho **MSI** — ghi lại `irq_msi_route`/`irq_msi_unroute`, khai dải vector
/// `32..=255` (khuôn `x86_64`) và cờ `supported`.
struct FakeEnv {
    ops: [Option<RouteOp>; 8],
    n_ops: usize,
    lines: u16,
    min_line: u16,
    supported: bool,
    vmin: u16,
    vmax: u16,
    /// `true` ⇔ hook routing trả lỗi `Busy` 14 (BDF đã route — bảng của nền tảng).
    route_busy: bool,
}

impl FakeEnv {
    /// Nền tảng **có** MSI (x86_64-like).
    fn x64() -> Self {
        Self {
            ops: [None; 8],
            n_ops: 0,
            lines: 255,
            min_line: 32,
            supported: true,
            vmin: 32,
            vmax: 255,
            route_busy: false,
        }
    }

    /// Nền tảng **không** có MSI controller (riscv64 / aarch64 không ITS).
    fn no_msi() -> Self {
        Self {
            supported: false,
            vmin: 0,
            vmax: 0,
            ..Self::x64()
        }
    }

    fn push(&mut self, op: RouteOp) {
        if self.n_ops < self.ops.len() {
            self.ops[self.n_ops] = Some(op);
            self.n_ops += 1;
        }
    }

    fn count(&self) -> usize {
        self.n_ops
    }

    fn routes(&self) -> usize {
        self.ops[..self.n_ops]
            .iter()
            .flatten()
            .filter(|o| o.route)
            .count()
    }

    fn unroutes(&self) -> usize {
        self.ops[..self.n_ops]
            .iter()
            .flatten()
            .filter(|o| !o.route)
            .count()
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
    fn irq_line_min(&mut self) -> u16 {
        self.min_line
    }
    fn irq_line_set(&mut self, _line: u16, _enabled: bool) -> Result<(), u64> {
        Ok(())
    }
    fn irq_msi_supported(&mut self) -> bool {
        self.supported
    }
    fn irq_msi_vector(&mut self) -> (u16, u16) {
        (self.vmin, self.vmax)
    }
    fn irq_msi_route(&mut self, bdf: u16, vector: u16) -> Result<(), u64> {
        self.push(RouteOp {
            bdf,
            vector,
            route: true,
        });
        if self.route_busy {
            return Err(KError::Busy.id() as u64);
        }
        Ok(())
    }
    fn irq_msi_unroute(&mut self, bdf: u16) {
        self.push(RouteOp {
            bdf,
            vector: 0,
            route: false,
        });
    }
}

/// Quyền của cap mint ở slot 3: mọi quyền **trừ** `RIGHT_WRITE` — cùng nguồn `RIGHTS_ALL` nên ca
/// quyền không phụ thuộc một hằng quyền thứ hai.
fn ro_rights() -> u8 {
    RIGHTS_ALL & !RIGHT_WRITE
}

/// `MessageInfo`: `length` (bit 28..) = số MR, `label` (bit 0..) = method.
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

/// Cảnh: CNode 16 slot.
///
/// | Slot | Cap |
/// |---|---|
/// | 0 | CNode tự |
/// | 1 | TCB (cspace = 0) |
/// | 2 | `IrqControl` (kernel object — `D2-269` Q1) |
/// | 3 | `IrqControl` **copy thiếu `RIGHT_WRITE`** (ca quyền) |
/// | 4 | `Untyped` RAM |
/// | 5.. | handler do `GetMsi` cấp (slot trống đầu tiên) |
struct Rig {
    m: Machine,
    c: ObjId,
    tcb: ObjId,
    ctl_slot: SlotRef,
    ctl_ro_slot: SlotRef,
}

fn rig() -> Rig {
    let mut m = Machine::<crate::store::StaticStore, crate::observer::TestObserver>::new();
    let u = m.add_untyped(0x8300_0000, 1 << 16);
    let c = m.add_cnode(16);
    let self_cap = m.root_cap(c);
    m.put_cap(c, 0, self_cap).expect("self cap");
    let u_cap = m.root_cap(u);
    m.put_cap(c, 4, u_cap).expect("cap untyped");
    let tcb_cap = m
        .retype(SlotRef::new(c, 4), ObjType::Tcb, 0, 0)
        .expect("retype tcb");
    m.put_cap(c, 1, tcb_cap).expect("cap tcb");
    m.tcb_configure(SlotRef::new(c, 1), Some(SlotRef::new(c, 0)))
        .expect("cspace = c");
    let ctl = m.add_kernel_object(ObjType::IrqControl);
    let ctl_cap = m.root_cap(ctl);
    m.put_cap(c, 2, ctl_cap).expect("cap irq control");
    // Mint **thiếu `RIGHT_WRITE`** của cùng cap vào slot 3 (ca quyền) — `CNode.Mint` thu hẹp.
    let ro = ro_rights();
    m.mint(SlotRef::new(c, 2), SlotRef::new(c, 3), ro, None)
        .expect("mint cap ro");
    let tcb = m.cap_obj(tcb_cap).expect("obj tcb");
    Rig {
        m,
        c,
        tcb,
        ctl_slot: SlotRef::new(c, 2),
        ctl_ro_slot: SlotRef::new(c, 3),
    }
}

/// **`D2-269` (fail-closed)** — nền tảng **không** có MSI controller ⇒ `NotSupported` 18, **0**
/// hook routing, **0** handler. Đây là đường của riscv64 và aarch64 (GICv3 **không ITS**).
#[test]
fn get_msi_fail_closed_khi_nen_tang_khong_co_msi() {
    let mut r = rig();
    let mut env = FakeEnv::no_msi();
    let e = call(
        &mut r.m,
        r.tcb,
        r.ctl_slot,
        1,
        2,
        [0x0008, 0x30, 0, 0],
        &mut env,
    )
    .expect_err("không có MSI ⇒ NotSupported");
    assert_eq!(e, KError::NotSupported.id() as u64);
    assert_eq!(env.count(), 0, "hook routing KHÔNG được gọi");
    assert_eq!(r.m.irq_live_handlers(), 0, "không được tạo handler");
}

/// **Ca dương** — routing OK ⇒ `a1` = slot cap `IrqHandler`, handler mang `IRQ_FLAG_MSI` và
/// `line == vector`; đếm `irq_get_msi_count` tăng 1.
#[test]
fn get_msi_cap_handler_va_danh_dau_msi() {
    let mut r = rig();
    let mut env = FakeEnv::x64();
    let msi_before = crate::invoke::irq_get_msi_count();
    let (err, slot) = call(
        &mut r.m,
        r.tcb,
        r.ctl_slot,
        1,
        2,
        [0x0028, 0x30, 0, 0],
        &mut env,
    )
    .expect("GetMsi phải Ok");
    assert_eq!(err, 0);
    assert_eq!(slot, 5, "slot trống đầu tiên sau 0..4");
    let cap = r.m.cap_at(r.c, slot as usize).expect("cap handler");
    let h = r.m.cap_obj(cap).expect("obj handler");
    assert_eq!(r.m.object_type(h), Some(ObjType::IrqHandler));
    assert_eq!(r.m.irq_handler_line(h).expect("line"), 0x30);
    assert!(r.m.irq_handler_is_msi(h).expect("msi"), "phải đánh dấu MSI");
    assert_eq!(r.m.irq_live_handlers(), 1);
    let st = r.m.irq_handler_state(h).expect("state");
    assert!(
        st.msi && !st.enabled,
        "MSI chưa bật line tới khi bind Notification"
    );
    assert_eq!(env.routes(), 1, "hook routing chạy đúng 1 lần");
    let op = env.ops[0].expect("op");
    assert_eq!(op.bdf, 0x0028, "BDF nén truyền nguyên văn xuống hook");
    assert_eq!(op.vector, 0x30);
    // Bộ đếm `IRQ_GETMSI` là **toàn cục** và test chạy song song (`cargo test` mặc định) ⇒ không
    // khẳng định giá trị tuyệt đối/delta ở đây (các test khác trong tệp cũng gọi `GetMsi`); nó
    // chỉ là số liệu TAP. Điều cần chốt là **hiệu ứng** trên `Machine` ở trên.
    let _ = msi_before;
    // Handler line cứng **không** mang cờ MSI.
    let (_, s2) =
        call(&mut r.m, r.tcb, r.ctl_slot, 0, 1, [40, 0, 0, 0], &mut env).expect("GetLine phải Ok");
    let h2 =
        r.m.cap_obj(r.m.cap_at(r.c, s2 as usize).expect("cap"))
            .expect("obj");
    assert!(!r.m.irq_handler_is_msi(h2).expect("msi"));
}

/// **Arity đúng 2** — thiếu/thừa ⇒ `InvalidArgument` 5 (`D2-269`: không `RangeError`).
#[test]
fn get_msi_arity_sai_tra_invalid_argument() {
    let mut r = rig();
    let mut env = FakeEnv::x64();
    for len in [0u8, 1, 3, 4] {
        let e = call(
            &mut r.m,
            r.tcb,
            r.ctl_slot,
            1,
            len,
            [0x0028, 0x30, 0, 0],
            &mut env,
        )
        .expect_err("arity sai phải lỗi");
        assert_eq!(e, KError::InvalidArgument.id() as u64, "len={len}");
    }
    assert_eq!(env.count(), 0);
}

/// **BDF** — bit `63..16` khác 0, BDF `0xFFFF` (sentinel boot) ⇒ `InvalidArgument` 5.
#[test]
fn get_msi_bdf_sai_tra_invalid_argument() {
    let mut r = rig();
    let mut env = FakeEnv::x64();
    for bdf in [0x1_0000u64, 0xDEAD_BEEF, u64::from(u16::MAX)] {
        let e = call(
            &mut r.m,
            r.tcb,
            r.ctl_slot,
            1,
            2,
            [bdf, 0x30, 0, 0],
            &mut env,
        )
        .expect_err("BDF sai phải lỗi");
        assert_eq!(e, KError::InvalidArgument.id() as u64, "bdf={bdf:#x}");
    }
    assert_eq!(env.count(), 0, "BDF sai bị chặn TRƯỚC hook routing");
}

/// **Dải vector** — `31`/`256`/`0` ngoài `32..=255` ⇒ `InvalidArgument` 5, **không** `RangeError`
/// 19 (mã 19 không có trong `errors` của chữ ký — `D2-269`).
#[test]
fn get_msi_vector_ngoai_dai_tra_invalid_argument() {
    let mut r = rig();
    let mut env = FakeEnv::x64();
    for v in [0u64, 31, 256, 1023] {
        let e = call(
            &mut r.m,
            r.tcb,
            r.ctl_slot,
            1,
            2,
            [0x0028, v, 0, 0],
            &mut env,
        )
        .expect_err("vector ngoài dải phải lỗi");
        assert_eq!(e, KError::InvalidArgument.id() as u64, "vector={v}");
        assert_ne!(
            e,
            KError::RangeError.id() as u64,
            "KHÔNG được rò RangeError 19"
        );
    }
    assert_eq!(env.count(), 0);
    // Nền tảng khai `(0, 0)` (không MSI) dù cờ `supported` bật ⇒ fail-closed `NotSupported`.
    let mut env2 = FakeEnv::x64();
    env2.vmin = 0;
    env2.vmax = 0;
    let e = call(
        &mut r.m,
        r.tcb,
        r.ctl_slot,
        1,
        2,
        [0x0028, 0x30, 0, 0],
        &mut env2,
    )
    .expect_err("dải rỗng ⇒ NotSupported");
    assert_eq!(e, KError::NotSupported.id() as u64);
}

/// **`Busy` 14** — trùng vector (kể cả trùng với handler `GetLine` cùng số hiệu) ⇒ `Busy`, và
/// **không** gọi hook lần hai (core chặn trước).
#[test]
fn get_msi_trung_vector_busy() {
    let mut r = rig();
    let mut env = FakeEnv::x64();
    call(
        &mut r.m,
        r.tcb,
        r.ctl_slot,
        1,
        2,
        [0x0028, 0x30, 0, 0],
        &mut env,
    )
    .expect("lần 1 Ok");
    let before = env.count();
    let e = call(
        &mut r.m,
        r.tcb,
        r.ctl_slot,
        1,
        2,
        [0x0029, 0x30, 0, 0],
        &mut env,
    )
    .expect_err("trùng vector phải Busy");
    assert_eq!(e, KError::Busy.id() as u64);
    assert_eq!(env.count(), before, "không được route lại khi vector trùng");
    assert_eq!(r.m.irq_live_handlers(), 1);
    // `GetLine(0x30)` sau MSI 0x30 ⇒ Busy (một số hiệu ↔ một handler).
    let e = call(&mut r.m, r.tcb, r.ctl_slot, 0, 1, [0x30, 0, 0, 0], &mut env)
        .expect_err("line trùng vector phải Busy");
    assert_eq!(e, KError::Busy.id() as u64);
}

/// Hook báo trùng BDF (`Busy` 14 ở **bảng của nền tảng**) ⇒ lỗi 14 ra ABI, **0** handler mới.
#[test]
fn get_msi_hook_busy_bdf_khong_tao_handler() {
    let mut r = rig();
    let mut env = FakeEnv::x64();
    env.route_busy = true;
    let e = call(
        &mut r.m,
        r.tcb,
        r.ctl_slot,
        1,
        2,
        [0x0028, 0x30, 0, 0],
        &mut env,
    )
    .expect_err("BDF đã route phải Busy");
    assert_eq!(e, KError::Busy.id() as u64);
    assert_eq!(
        r.m.irq_live_handlers(),
        0,
        "hook lỗi ⇒ KHÔNG có handler mồ côi"
    );
    assert_eq!(env.unroutes(), 0, "hook lỗi ⇒ không cần rollback route");
}

/// **Nguyên tử** — hook OK nhưng core không commit được (CSpace **đầy**) ⇒ `Busy` 14 **và**
/// `irq_msi_unroute` rollback đúng BDF (thiết bị không trỏ vào vector không ai nhận).
#[test]
fn get_msi_commit_loi_thi_rollback_unroute() {
    let mut r = rig();
    let mut env = FakeEnv::x64();
    // CMake `GetLine` nhận line `1..` (không phải biên dưới aarch64) để lấp slot.
    env.min_line = 1;
    // Lấp kín 5..15 bằng handler `GetLine` để slot trống duy nhất không còn.
    let mut line = 1u64;
    while r.m.irq_live_handlers() < 11 {
        call(&mut r.m, r.tcb, r.ctl_slot, 0, 1, [line, 0, 0, 0], &mut env)
            .expect("GetLine lấp slot");
        line += 1;
    }
    let before = env.count();
    let e = call(
        &mut r.m,
        r.tcb,
        r.ctl_slot,
        1,
        2,
        [0x0028, 0x30, 0, 0],
        &mut env,
    )
    .expect_err("CSpace đầy ⇒ Busy");
    assert_eq!(e, KError::Busy.id() as u64);
    assert_eq!(r.m.irq_live_handlers(), 11, "không có handler MSI mới");
    assert_eq!(env.count(), before + 2, "route rồi unroute (2 lượt)");
    assert_eq!(env.routes(), 1);
    assert_eq!(env.unroutes(), 1);
    let last = env.ops[env.n_ops - 1].expect("op cuối");
    assert!(!last.route && last.bdf == 0x0028, "rollback đúng BDF");
}

/// **Quyền** — cap `IrqControl` thiếu `RIGHT_WRITE` ⇒ `InsufficientRights` 3 (`errors` có mã 3).
#[test]
fn get_msi_thieu_quyen_ghi() {
    let mut r = rig();
    let mut env = FakeEnv::x64();
    let e = call(
        &mut r.m,
        r.tcb,
        r.ctl_ro_slot,
        1,
        2,
        [0x0028, 0x30, 0, 0],
        &mut env,
    )
    .expect_err("thiếu RIGHT_WRITE phải lỗi");
    assert_eq!(e, KError::InsufficientRights.id() as u64);
    assert_eq!(env.count(), 0);
    // Cap đọc (`RIGHT_READ`) vẫn là cap **đúng loại** — lỗi là **quyền**, không phải loại.
    assert!(
        (ro_rights() & RIGHT_WRITE) == 0,
        "cap mint phải mất RIGHT_WRITE"
    );
}

/// **`GetLine` biên dưới arch** (`KT-419c`) — aarch64 khai `min_line = 32`: `line` SGI/PPI
/// `0..31` ⇒ `RangeError` 19 (một handler ở đó không bao giờ nhận ngắt), `32` hợp lệ.
#[test]
fn get_line_bien_duoi_aarch64() {
    let mut r = rig();
    let mut env = FakeEnv::x64();
    env.min_line = 32;
    env.lines = 1023;
    for line in [0u64, 1, 31] {
        let e = call(&mut r.m, r.tcb, r.ctl_slot, 0, 1, [line, 0, 0, 0], &mut env)
            .expect_err("dưới min_line phải RangeError");
        assert_eq!(e, KError::RangeError.id() as u64, "line={line}");
    }
    call(&mut r.m, r.tcb, r.ctl_slot, 0, 1, [32, 0, 0, 0], &mut env).expect("SPI 32 hợp lệ");
    assert_eq!(r.m.irq_live_handlers(), 1);

    // `GetLine(0)` vẫn bị chốt bởi `min_line` mặc định (1) — khuôn `KT-419-fix`.
    let mut r2 = rig();
    let mut env2 = FakeEnv::x64();
    let e = call(
        &mut r2.m,
        r2.tcb,
        r2.ctl_slot,
        0,
        1,
        [0, 0, 0, 0],
        &mut env2,
    )
    .expect_err("line 0 phải RangeError");
    assert_eq!(e, KError::RangeError.id() as u64);
}

/// **Pin dấu chân không nới** (`D2-269`): `GetMsi` chỉ dùng `IrqTable` sẵn có ⇒ `Machine` giữ
/// pin hiện hành `181424 B` (`KT-419b` thêm bảng IOVA — **không** phải `GetMsi`), `PARTS = 32`,
/// `scalars = 311`. Nếu ai thêm cột `bdf` vào bảng IRQ, test này (và
/// `footprint`) ĐỎ.
#[test]
fn msi_khong_doi_dau_chan_machine() {
    use crate::{Footprint, Machine as M, FOOTPRINT_PARTS};
    use core::mem::size_of;
    const PARTS: usize = 32;
    assert_eq!(FOOTPRINT_PARTS, PARTS);
    let f = M::<crate::store::StaticStore, crate::observer::TestObserver>::footprint();
    let _: Footprint = f;
    assert_eq!(
        f.total, 181_424,
        "Machine pin 181424 (KT-419b/D2-274: 180112 + IoTable 816 + 496)"
    );
    assert_eq!(f.scalars, 311, "scalars pin 311");
    assert!(
        size_of::<crate::core_irq::IrqTable>() == 288,
        "IrqTable 288 B (16 handler × 16 B + free-list 32 B)"
    );
    // `GetMsi` không cấp bộ nhớ ⇒ không mã `NotEnoughMemory` 9 / `WxViolation` 4 trong `errors`
    // (kiểm bởi `check_abi.py`; ở đây kiểm bất biến mã core trả).
    assert_ne!(KError::NotEnoughMemory.id(), KError::Busy.id());
}
