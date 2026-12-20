// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-886`** (`DM-20`, v0.1-31) — rig app **CNode riêng** trên `product-desktop,app-rig`.
//!
//! Vì sao có tệp này: `spawn` cấp cho con **cnode gốc** của ảnh (`spawn_pool` dùng
//! `SlotRef::new(root, SLOT_CSPACE)`) ⇒ app thừa hưởng cap FS/net/GPU/input/console/Local/
//! procsrv — trái yêu cầu cô lập app v0.1. Rig này nạp app vào **ô 11** (`[TK]`) với **cnode
//! 64 ô riêng** chỉ gồm cap tối thiểu:
//!
//! | ô app | cap | vì sao |
//! |---:|---|---|
//! | 10 | `Tcb` self | `self` của app |
//! | 20 | `CNode` self | `self` cspace (không trỏ cnode gốc) |
//! | 30 | `SchedContext` | cấp budget cho app |
//! | 35 | `VSpace` self | "bộ nhớ" của app (map ảnh + stack + IPC frame) |
//! | 49 | `Frame` IPC buffer | trang IPC của loader (không cap Reply) |
//! | 61 | `Endpoint` bridge request | kênh app → gateway (`appbr`, KT-869) |
//! | 62 | `Endpoint` bridge event | kênh gateway → app |
//! | 63 | `Frame` 4 KiB dùng chung | vùng dữ liệu bridge 4 KiB |
//!
//! **Không** có Untyped, FS, net, GPU/input, console, Local, procsrv, `fault_ep` cap trong cnode
//! app. Ba cap bridge (61/62/63) được **copy** sang cnode của `termsrv` (ô 49/50/51 — ô trống
//! trong bố cục `termsrv`, ghi rõ cho `KT-870`) để gateway dùng cùng object. TCB của app có
//! `fault_ep = root:1` (cap **không** copy vào cnode app) ⇒ `wait`/`kill`/fault đi qua procsrv,
//! còn app không gửi giả message tới procsrv.
//!
//! Nạp/khung đúng khuôn [`crate::proc_termsrv`]: loader cấp VSpace + trang + IPC frame; rig
//! retype TCB/SC/Endpoint từ `Untyped` core và `Frame` 4 KiB từ **arena fs** (không cấp thêm
//! `Untyped` ⇒ `untypeds` giữ nguyên). `serve` mỗi vòng chính chuyển một lượt cho app; `Exit`
//! in `# product app exit: ... stop=exit`; `Fault` ghi `Machine::exit(139)` để procsrv nhận
//! `FAULT_EXIT` (`# proc: recv exit ... code=139`) — kernel/shell sống tiếp.
//!
//! Ảnh **không** bật `app-rig` (gồm `product-desktop` thường) không biên dịch một dòng nào của
//! tệp này ⇒ 0 byte đổi, 0 bước T2 mới (ca gắn vào `desktop.sh` bước 55).

use core::fmt::Write;

use vifast_core::{CapId, ObjId, ObjType, SlotRef};
use vifast_plat_common::PlatformWriter;
use vifast_plat_riscv64::user::{load_init_slot_with_stack_into, LoadedInit, Stop};
use vifast_plat_riscv64::{core_bridge, Riscv64Virt};

use crate::proc_abi::{ep, SLOT_CSPACE, TCB_SLOT_SELF};
use crate::proc_rt::Task;

/// ELF app của rig: biến thể fault (`app-rig-fault`) hoặc app thường (`app-rig`).
#[cfg(feature = "app-rig-kt872-fault")]
static APP_ELF: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/kt872_fault.elf"));
#[cfg(all(feature = "app-rig-kt872", not(feature = "app-rig-kt872-fault")))]
static APP_ELF: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/kt872_app.elf"));
#[cfg(all(feature = "app-rig-fault", not(feature = "app-rig-kt872")))]
static APP_ELF: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/app_fault.elf"));
#[cfg(all(not(feature = "app-rig-fault"), not(feature = "app-rig-kt872")))]
static APP_ELF: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/app_probe.elf"));

/// Ô chương trình U-mode của app — **ô 11** (`[TK]`, bảng General 12 ô: 0..6 dịch vụ, 7..10
/// pool `spawn`, 11 app).
pub const SLOT: usize = 11;
/// Cỡ cnode riêng của app (cùng khuôn `termsrv`/`fsbridge`).
const CNODE_SLOTS: usize = 64;
/// Stack U-mode của app: **6 trang 24 KiB** (`KT-872` — app mẫu dùng SDK Elm: `BTreeMap`/
/// `Renderer`/codec `appbr` cần >1 trang; đo thực `app_probe` 1 trang tràn stack tại
/// `0x400f_eef8`, đổi sang 24 KiB vẫn trong ngân sách trang loader, không cap mới).
const STACK_PAGES: usize = 6;
/// Ô `Frame` IPC buffer (loader map) trong cnode app.
const IPC_FRAME_SLOT: usize = 49;
/// Ô `Frame` 4 KiB dùng chung bridge.
const BRIDGE_FRAME_SLOT: usize = 63;
/// Ô `Endpoint` bridge request/event trong cnode app.
pub const BRIDGE_REQ_SLOT: usize = 61;
pub const BRIDGE_EVT_SLOT: usize = 62;
/// Ô `Endpoint` bridge trong **cnode `termsrv`** (`KT-870` dùng): 49/50/51 trống trong bố cục
/// `termsrv` (đang dùng 9,10,13..16,20,28..48,53).
pub const GW_REQ_SLOT: usize = 49;
pub const GW_EVT_SLOT: usize = 50;
pub const GW_FRAME_SLOT: usize = 51;
/// Ô `SchedContext` của app trong cnode riêng.
const APP_SC_SLOT: usize = 30;
/// Mã thoát ghi cho `Stop::Fault` (cùng quy ước `128+11` của `spawn_pool`).
const APP_FAULT_EXIT_CODE: u64 = 139;
/// Ngân sách/ưu tiên app (nội bộ ảnh, không phải hằng ABI): 1 ms trên chu kỳ 10 ms, ưu tiên 5.
const APP_BUDGET_TICKS: u64 = 1_000;
const APP_PERIOD_NS: u64 = 10_000;
const APP_PRIORITY: u8 = 5;
const APP_MAX_PRIORITY: u8 = 10;

/// Kết quả dựng rig (đọc trong [`boot`] để in evidence).
pub struct AppRig {
    /// Object TCB của app (= `pid` trong procsrv).
    pub tcb_obj: ObjId,
    /// Object CNode riêng của app.
    pub cnode: ObjId,
    /// PA của `Frame` 4 KiB dùng chung bridge.
    pub frame_pa: u64,
    /// Cnode app chỉ có đúng 8 ô cap tối thiểu (xem bảng đầu tệp).
    pub caps_ok: bool,
    /// Số ô cnode gốc bị chiếm **trước** / **sau** khi dựng rig (phải bằng nhau).
    pub root_used_before: usize,
    pub root_used_after: usize,
}

/// Trạng thái runtime của app (static, cùng khuôn `TermRt` của `kt892`).
struct AppRt {
    task: Task,
    tcb: ObjId,
    /// Object CNode riêng của app (đích nguồn copy bridge cap sau khi `termsrv` nạp).
    cnode: ObjId,
    /// Mã `Exit`/`Fault`/`Halt` (`None` = còn sống).
    exit: Option<u64>,
    /// `true` ⇔ [`boot`] đã nạp xong và đặt `task`.
    present: bool,
}

impl AppRt {
    const fn empty() -> Self {
        Self {
            task: Task::empty(0),
            tcb: 0,
            cnode: 0,
            exit: None,
            present: false,
        }
    }
}

static APP: vifast_sync::McsLock<AppRt> = vifast_sync::McsLock::new(AppRt::empty());

/// Dựng rig app trong khoá `Machine` (0 gọi loader, 0 in).
///
/// Trả `None` (fail-closed) khi: hết ô cnode, ô/loại cap không khớp bảng, hay `start_tcb`
/// hỏng. Việc copy cap bridge sang `termsrv` làm ở [`attach_bridge`] sau khi `termsrv` nạp.
fn build(
    m: &mut vifast_plat_riscv64::KernelMachine,
    root: ObjId,
    us: SlotRef,
    vspace: CapId,
    ipc_frame: CapId,
    shared_frame: CapId,
) -> Option<AppRig> {
    let root_used_before = used_slots(m, root);
    // (1) CNode riêng 64 ô + self cap (cnode app trỏ chính nó, không trỏ cnode gốc).
    let cnode = m.add_cnode(CNODE_SLOTS);
    let self_cap = m.root_cap(cnode);
    m.put_cap(cnode, SLOT_CSPACE, self_cap).ok()?;
    m.put_cap(cnode, crate::proc_abi::SELF_VSPACE, vspace)
        .ok()?;
    // (2) IPC frame + Frame 4 KiB dùng chung + hai Endpoint bridge.
    m.put_cap(cnode, IPC_FRAME_SLOT, ipc_frame).ok()?;
    m.put_cap(cnode, BRIDGE_FRAME_SLOT, shared_frame).ok()?;
    let req = m.retype(us, ObjType::Endpoint, 0, 0).ok()?;
    m.put_cap(cnode, BRIDGE_REQ_SLOT, req).ok()?;
    let evt = m.retype(us, ObjType::Endpoint, 0, 0).ok()?;
    m.put_cap(cnode, BRIDGE_EVT_SLOT, evt).ok()?;
    // (3) TCB self + SchedContext.
    let tcb_cap = m.retype(us, ObjType::Tcb, 0, 0).ok()?;
    m.put_cap(cnode, TCB_SLOT_SELF, tcb_cap).ok()?;
    let tcb_obj = m.cap_obj(tcb_cap).ok()?;
    let sc_cap = m.retype(us, ObjType::SchedContext, 0, 0).ok()?;
    m.put_cap(cnode, APP_SC_SLOT, sc_cap).ok()?;
    let tcb = SlotRef::new(cnode, TCB_SLOT_SELF);
    // (4) Cấu hình TCB: cspace app, IPC buffer, `fault_ep` = root:1 (không copy cap cho app).
    m.tcb_configure_with_ipc_buffer(
        tcb,
        Some(SlotRef::new(cnode, SLOT_CSPACE)),
        Some((
            SlotRef::new(cnode, IPC_FRAME_SLOT),
            vifast_plat_riscv64::ipc_buffer::USER_IPC_BUFFER_VA,
        )),
    )
    .ok()?;
    m.tcb_set_fault_ep(tcb, SlotRef::new(root, ep::FAULT))
        .ok()?;
    let hart = vifast_plat_riscv64::smp::hart_index();
    let online = vifast_plat_riscv64::smp::online_mask();
    let all = if online != 0 { online } else { 1u64 << hart };
    m.tcb_set_affinity(tcb, all).ok()?;
    m.tcb_set_home(tcb, hart as u16).ok()?;
    m.tcb_set_affinity(tcb, 1u64 << hart).ok()?;
    m.sched_control_configure(
        SlotRef::new(root, ep::CTL),
        SlotRef::new(cnode, APP_SC_SLOT),
        APP_BUDGET_TICKS,
        APP_PERIOD_NS,
    )
    .ok()?;
    m.set_sched_params(tcb, Some(SlotRef::new(cnode, APP_SC_SLOT)))
        .ok()?;
    m.tcb_set_priority(tcb, APP_PRIORITY, APP_MAX_PRIORITY)
        .ok()?;
    // (5) Cnode app chỉ có đúng 8 ô cap tối thiểu — kiểm trước khi expose app.
    let caps_ok = app_caps_exact(m, cnode);
    if !caps_ok {
        return None;
    }
    // (6) Chạy TCB. TCB `Ready` nhưng chưa có lượt nào tới khi vòng chính mở (sau boot) ⇒
    // `attach_bridge` kịp copy cap bridge sang `termsrv` trước khi app chạy.
    if m.start_tcb(tcb_obj).is_err() {
        return None;
    }
    let frame_pa = m.frame_pa(shared_frame).ok()?;
    let root_used_after = used_slots(m, root);
    Some(AppRig {
        tcb_obj,
        cnode,
        frame_pa,
        caps_ok,
        root_used_before,
        root_used_after,
    })
}

/// Số ô cnode đang bị chiếm (cap còn sống). Dùng để chứng minh rig **không** thêm cap vào
/// cnode gốc (root_used trước == sau).
fn used_slots(m: &vifast_plat_riscv64::KernelMachine, cnode: ObjId) -> usize {
    let n = m.cnode_slot_count(cnode).unwrap_or(0);
    let mut used = 0usize;
    let mut slot = 0usize;
    while slot < n {
        if m.cap_at(cnode, slot).is_ok() {
            used += 1;
        }
        slot += 1;
    }
    used
}

/// `true` ⇔ cnode app có **đúng** 8 ô cap tối thiểu (10/20/30/35/49/61/62/63) và 0 ô khác.
fn app_caps_exact(m: &vifast_plat_riscv64::KernelMachine, cnode: ObjId) -> bool {
    let mut slot = 0usize;
    while slot < CNODE_SLOTS {
        let occupied = m.cap_at(cnode, slot).is_ok();
        let expected = slot == TCB_SLOT_SELF
            || slot == SLOT_CSPACE
            || slot == crate::proc_abi::SELF_VSPACE
            || slot == APP_SC_SLOT
            || slot == IPC_FRAME_SLOT
            || slot == BRIDGE_REQ_SLOT
            || slot == BRIDGE_EVT_SLOT
            || slot == BRIDGE_FRAME_SLOT;
        if occupied != expected {
            return false;
        }
        slot += 1;
    }
    true
}

/// Nạp app vào ô [`SLOT`] (**ô 11**) — gọi **một lần** trong `proc_boot::boot` **trước**
/// `termsrv` (VSpace phải có object slot < 255; xem `proc_app` đầu tệp).
///
/// Mọi nhánh hỏng đều **in có tên** rồi chạy tiếp (không PANIC, không treo, không nửa đường).
/// `arena` phải là arena fs (8 MiB) để loader + `Frame` 4 KiB; TCB `Ready` nhưng chưa có lượt
/// chạy nào cho tới vòng chính, nên `attach_bridge` (sau `termsrv`) kịp copy cap bridge.
pub fn boot(
    platform: &Riscv64Virt,
    root: ObjId,
    us: SlotRef,
    arena: Option<CapId>,
    scratch: &mut LoadedInit,
) {
    let max = vifast_plat_riscv64::user::MAX_PROCS;
    let Some(arena) = arena else {
        let mut w = PlatformWriter(platform);
        let _ = writeln!(
            w,
            "# product app: rig=0 failclos=1 reason=no-arena slot={} max={}",
            SLOT, max
        );
        return;
    };
    if let Err(error) = load_init_slot_with_stack_into(APP_ELF, arena, SLOT, STACK_PAGES, scratch) {
        let c = vifast_plat_riscv64::obj::layer().counts();
        let u = vifast_plat_riscv64::obj::layer().untyped_stats(arena).ok();
        let f = vifast_plat_riscv64::obj::layer().frame_budget(arena).ok();
        let mut w = PlatformWriter(platform);
        let _ = writeln!(
            w,
            "# product app: rig=0 failclos=1 kind={} slot={} max={} detail={:?} \
             objects={} caps={} frames={} page_tables={} vspaces={} mappings={} \
             used={:?} free={:?} budget={:?}",
            error.name(),
            SLOT,
            max,
            error,
            c.objects,
            c.caps,
            c.frames,
            c.page_tables,
            c.vspaces,
            c.mappings,
            u.as_ref().map(|s| s.used),
            u.as_ref().map(|s| s.free),
            f
        );
        return;
    }
    let loaded = &mut *scratch;
    if !loaded.check_ok || loaded.wx_pages != 0 || !loaded.high_half_unmapped {
        let mut w = PlatformWriter(platform);
        let _ = writeln!(
            w,
            "# product app: rig=0 failclos=1 reason=plan slot={}",
            SLOT
        );
        loaded.release();
        return;
    }
    let mut ipc = None;
    for index in 0..loaded.pages.len() {
        if loaded.pages.va(index) == vifast_plat_riscv64::ipc_buffer::USER_IPC_BUFFER_VA {
            ipc = Some(loaded.pages.cap(index));
            break;
        }
    }
    let Some(ipc_frame) = ipc else {
        let mut w = PlatformWriter(platform);
        let _ = writeln!(
            w,
            "# product app: rig=0 failclos=1 reason=ipc-frame slot={}",
            SLOT
        );
        loaded.release();
        return;
    };
    // Frame 4 KiB dùng chung: retype từ arena (ngoài khoá Machine, khuôn `proc_termsrv`).
    let shared_frame = match vifast_plat_riscv64::obj::layer().retype(
        arena,
        vifast_core::vm::ObjKind::Frame,
        12,
    ) {
        Ok(cap) => cap,
        Err(_) => {
            let mut w = PlatformWriter(platform);
            let _ = writeln!(
                w,
                "# product app: rig=0 failclos=1 reason=frame slot={}",
                SLOT
            );
            loaded.release();
            return;
        }
    };
    let built =
        core_bridge::with_machine(|m| build(m, root, us, loaded.vspace, ipc_frame, shared_frame));
    let Some(built) = built else {
        let mut w = PlatformWriter(platform);
        let _ = writeln!(
            w,
            "# product app: rig=0 failclos=1 reason=build slot={}",
            SLOT,
        );
        loaded.release();
        return;
    };
    let counts = vifast_plat_riscv64::obj::layer().counts();
    {
        let mut w = PlatformWriter(platform);
        let _ = writeln!(
            w,
            "# product app: rig=1 slot={} max={} cnode={} tcb={} cnode_slots={} caps_ok={} \
             root_used={}->{} req={} evt={} frame={} frame_pa=0x{:x} tcb_slot={} cnode_self={} \
             sc_slot={} vspace={} ipc={} fault_ep={} objects={} caps={} mappings={} vspaces={} \
             frames={} page_tables={} untypeds={} check=1",
            SLOT,
            max,
            built.cnode,
            built.tcb_obj,
            CNODE_SLOTS,
            built.caps_ok as u8,
            built.root_used_before,
            built.root_used_after,
            BRIDGE_REQ_SLOT,
            BRIDGE_EVT_SLOT,
            BRIDGE_FRAME_SLOT,
            built.frame_pa,
            TCB_SLOT_SELF,
            SLOT_CSPACE,
            APP_SC_SLOT,
            crate::proc_abi::SELF_VSPACE,
            IPC_FRAME_SLOT,
            ep::FAULT,
            counts.objects,
            counts.caps,
            counts.mappings,
            counts.vspaces,
            counts.frames,
            counts.page_tables,
            counts.untypeds
        );
    }
    let mut guard = APP.lock();
    guard.task.reset(SLOT);
    guard.task.adopt_loaded(loaded);
    guard.task.prime();
    guard.tcb = built.tcb_obj;
    guard.cnode = built.cnode;
    guard.exit = None;
    guard.present = true;
}

/// **`KT-886`** — copy ba cap bridge (61/62/63) từ cnode app sang cnode `termsrv` (ô 49/50/51).
///
/// Gọi **sau** `proc_termsrv::boot` (cnode `termsrv` chỉ có sau khi nạp xong) và **trước**
/// `enable_multitask(true)`/vòng chính, nên app chưa có lượt chạy nào. Hỏng ⇒ fail-closed: gỡ
/// cap đã copy + `Machine::exit(app, 137)` (app không chạy), in dòng `ok=0` có tên.
pub fn attach_bridge(platform: &Riscv64Virt, termsrv_cnode: Option<ObjId>) {
    let (cnode, tcb_obj) = {
        let guard = APP.lock();
        if !guard.present {
            let mut w = PlatformWriter(platform);
            let _ = writeln!(
                w,
                "# product app: bridge copy ok=0 failclos=1 reason=no-app"
            );
            return;
        }
        (guard.cnode, guard.tcb)
    };
    let Some(gw) = termsrv_cnode else {
        let mut w = PlatformWriter(platform);
        let _ = writeln!(
            w,
            "# product app: bridge copy ok=0 failclos=1 reason=no-termsrv"
        );
        return;
    };
    let copied = core_bridge::with_machine(|m| {
        m.copy(
            SlotRef::new(cnode, BRIDGE_REQ_SLOT),
            SlotRef::new(gw, GW_REQ_SLOT),
        )
        .ok()?;
        if m.copy(
            SlotRef::new(cnode, BRIDGE_EVT_SLOT),
            SlotRef::new(gw, GW_EVT_SLOT),
        )
        .is_err()
        {
            let _ = m.delete(SlotRef::new(gw, GW_REQ_SLOT));
            return None;
        }
        if m.copy(
            SlotRef::new(cnode, BRIDGE_FRAME_SLOT),
            SlotRef::new(gw, GW_FRAME_SLOT),
        )
        .is_err()
        {
            let _ = m.delete(SlotRef::new(gw, GW_REQ_SLOT));
            let _ = m.delete(SlotRef::new(gw, GW_EVT_SLOT));
            return None;
        }
        Some(())
    });
    if copied.is_none() {
        core_bridge::with_machine(|m| {
            let _ = m.delete(SlotRef::new(gw, GW_REQ_SLOT));
            let _ = m.delete(SlotRef::new(gw, GW_EVT_SLOT));
            let _ = m.delete(SlotRef::new(gw, GW_FRAME_SLOT));
            if m.tcb_info_obj(tcb_obj)
                .map(|i| i.exit_code.is_none())
                .unwrap_or(false)
            {
                let _ = m.exit(tcb_obj, 137);
            }
        });
        {
            let mut guard = APP.lock();
            guard.exit = Some(137);
        }
        let mut w = PlatformWriter(platform);
        let _ = writeln!(
            w,
            "# product app: bridge copy ok=0 failclos=1 termsrv={}",
            gw
        );
        return;
    }
    let mut w = PlatformWriter(platform);
    let _ = writeln!(
        w,
        "# product app: bridge copy ok=1 termsrv={} req={} evt={} frame={}",
        gw, GW_REQ_SLOT, GW_EVT_SLOT, GW_FRAME_SLOT
    );
}

/// Một lượt `turn` cho app (gọi mỗi vòng chính sau `termsrv`/`fsbridge`).
///
/// `Exit`/`Halt` đã có `exit_code` từ syscall; `Fault` (U-mode trap) được chuyển thành
/// `Machine::exit(tcb, 139)` để `fault_ep` giao `FaultKind::Exit{code=139}` cho procsrv — kernel
/// và shell **không** PANIC. `Yield`/`Blocked`/`Preempt`/`None` = bình thường.
pub fn serve(platform: &Riscv64Virt) {
    let mut guard = APP.lock();
    if !guard.present || guard.exit.is_some() {
        return;
    }
    let AppRt {
        task,
        tcb,
        cnode: _,
        exit,
        present: _,
    } = &mut *guard;
    let tcb_obj = *tcb;
    let stop = crate::proc_rt::turn(task, tcb_obj);
    match stop {
        Some(Stop::Exit { code }) => {
            *exit = Some(code);
            exit_line(platform, tcb_obj, "exit", code);
        }
        Some(Stop::Fault) => {
            let code = APP_FAULT_EXIT_CODE;
            *exit = Some(code);
            core_bridge::with_machine(|m| {
                if m.tcb_info_obj(tcb_obj)
                    .map(|i| i.exit_code.is_none())
                    .unwrap_or(false)
                {
                    let _ = m.exit(tcb_obj, code);
                }
            });
            exit_line(platform, tcb_obj, "fault", code);
        }
        Some(Stop::Halt { code }) => {
            *exit = Some(code);
            core_bridge::with_machine(|m| {
                if m.tcb_info_obj(tcb_obj)
                    .map(|i| i.exit_code.is_none())
                    .unwrap_or(false)
                {
                    let _ = m.exit(tcb_obj, code);
                }
            });
            exit_line(platform, tcb_obj, "halt", code);
        }
        _ => {}
    }
}

/// Dòng evidence kết thúc của app (cùng khuôn `# product spawn exit:`).
fn exit_line(platform: &Riscv64Virt, tcb_obj: ObjId, stop: &str, code: u64) {
    let mut w = PlatformWriter(platform);
    let _ = writeln!(
        w,
        "# product app exit: pid={} stop={} code={}",
        tcb_obj, stop, code
    );
}

/// Có app đang sống/chạy trong ảnh? (dùng cho evidence/kiểm sau này).
#[allow(dead_code)]
pub fn present() -> bool {
    let guard = APP.lock();
    guard.present
}

/// `pid` (= TCB object) của app nếu đã nạp.
#[allow(dead_code)]
pub fn pid() -> Option<ObjId> {
    let guard = APP.lock();
    if guard.present {
        Some(guard.tcb)
    } else {
        None
    }
}
