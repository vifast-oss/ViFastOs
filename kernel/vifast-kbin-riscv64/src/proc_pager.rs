// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-472`** (`D2-321` Tường #3) — pager **của kernel** cho ảnh sản phẩm `product-pager`:
//! fault U-mode đi **đúng** đường ABI (`on_u_exception` → `Machine::inject_fault` → `fault_ep`)
//! thay vì `PANIC` cả máy (chính sách cũ `trap.rs:190-221` của `549f3ca`).
//!
//! # Hai chính sách của pager (đúng tiêu chí nghiệm thu)
//!
//! 1. **Demand page fault** — VA nằm trong cửa sổ demand ([`DEMAND_VA`], PTE chưa có): pager
//!    `Untyped.Retype(Frame, 12)` + ghi mẫu [`DEMAND_MAGIC`] vào PA của Frame + `Frame.Map`
//!    (`R|W|U|NX`) vào **đúng** VSpace của tác vụ lỗi, **rồi** `Reply` cho nó. Tác vụ rời
//!    `BlockedOnReply` ⇒ `Ready` với trapframe còn `sepc` = instruction lỗi ⇒ **chạy lại đúng**
//!    instruction và đọc được mẫu (`demand_fault_resumed=1`).
//! 2. **Crash isolation** — VA ngoài cửa sổ (vd `NULL`): pager **kết liễu đúng** TCB đó
//!    (`transition_tcb → Inactive`, hủy luôn `Reply.caller` qua hook trạng thái). Kernel + các
//!    tác vụ khác sống tiếp (`fault_killed=1`, 0 `PANIC`, tác vụ "live" sau đó `Exit(0)`).
//!
//! # Vì sao pager ở **kernel** (S-mode) chứ không phải server U-mode
//!
//! `D2-321` chốt phạm vi task: dựng pager trong `kbin-riscv64/src/proc_pager.rs`. Pager chạy
//! cùng lượt scheduler của runtime nên **không** cần thêm `Untyped`/khe `MAX_PROCS` cho một
//! server U-mode (ảnh `product-all` đã dùng 6/6 khe) và **không** đổi ABI: fault vẫn được giao
//! qua `fault_ep` y như một `Call` thường, đúng hợp đồng core `KT-26`.
//!
//! # Kênh fault (một chiều, không đoán)
//!
//! `inject_fault` (core) đẩy fault vào `fault_ep` là **Call**; pager `recv` với cap `Reply` nên
//! tác vụ lỗi rơi vào `BlockedOnReply` và `Reply` chính là thứ đánh thức nó. Danh tính +
//! `FaultKind` pager đọc từ `take_last_fault` của **core** (không tự suy từ trapframe của
//! runtime) — cùng khuôn `proc_demo::service` đang dùng cho fault `Exit`.

use core::fmt::Write;

use vifast_core::vm::{MapFlags, ObjKind};
use vifast_core::{CapId, NonReadyTarget, ObjId, ObjType, SlotRef, TcbState};
use vifast_plat_common::fault::FAULT_STATS;
use vifast_plat_common::{Platform, PlatformWriter};
use vifast_plat_riscv64::trap::{TrapFrame, REG_SP};
use vifast_plat_riscv64::user::{self, LoadedInit, Stop};
use vifast_plat_riscv64::{core_bridge, obj, pager_fault, user_run, Riscv64Virt};

/// BA chương trình U-mode của ảnh — mỗi chương trình một ELF riêng (`build.rs`), một VSpace.
static DEMAND_ELF: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/pager_demand.elf"));
static KILL_ELF: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/pager_kill.elf"));
static LIVE_ELF: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/pager_live.elf"));

/// VA **chưa** map mà `pager_demand.elf` chạm — một nguồn số với
/// `init/pager_demand_user.rs` (ảnh/stack/IPC buffer của `load_init_slot` đều dưới `0x4010_0000`).
pub const DEMAND_VA: u64 = 0x6000_0000;
/// Mẫu pager ghi vào trang demand trước `Frame.Map`; app kiểm lại ⇒ bằng chứng trang **thật**.
pub const DEMAND_MAGIC: u64 = 0x344b_4735_3732_4444;

// ---------------------------------------------------------------- bố cục cspace của ảnh
/// Cap `Untyped` nhận từ boot (`obj.untyped0`) — nguồn của TCB/SC/Endpoint/Reply/Frame.
const SLOT_UNTYPED: usize = 0;
/// `Endpoint` **fault** — đích của `Machine::inject_fault` (một chiều, đúng ABI).
const SLOT_FAULT: usize = 1;
/// Cap `Reply` pager dùng để đánh thức tác vụ demand (không dùng cho ca kill).
const SLOT_REPLY: usize = 2;
/// Cap `SchedControl`.
const SLOT_CTL: usize = 3;
/// Cap `CNode` của chính cspace (mọi TCB `Tcb.Configure(cspace)` trỏ vào đây).
const SLOT_CSPACE: usize = 20;
/// Ô cap TCB — `T_PAGER` + ba tác vụ.
const TCB_SLOTS: [usize; 4] = [10, 11, 12, 13];
/// Ô cap `SchedContext` tương ứng.
const SC_SLOTS: [usize; 4] = [30, 31, 32, 33];
/// Số TCB kernel dựng.
const N_TCB: usize = 4;
/// TCB **nhận** `fault_ep` (pager) — không bao giờ chạy U-mode.
const T_PAGER: usize = 0;
/// Tác vụ ca (a) — demand page fault.
const T_DEMAND: usize = 1;
/// Tác vụ ca (b) — đọc `NULL` rồi bị kết liễu.
const T_KILL: usize = 2;
/// Tác vụ **sống sót** sau ca kill (chứng minh OS sống nguyên).
const T_LIVE: usize = 3;
/// Ô dải VA user (`MAX_PROCS = 6`) — tách ba tác vụ như `proc_rt` làm với procsrv/shell.
const SLOT_DEMAND: usize = 2;
const SLOT_KILL: usize = 3;
const SLOT_LIVE: usize = 4;
/// Trần lượt chạy mỗi tác vụ — boot hỏng phải **dừng** (fail-closed), không treo im lặng.
const MAX_TURNS: usize = 32;

/// Tác vụ U-mode do runtime này chạy (cùng hình `proc_rt::Task`, chỉ giữ phần pager cần).
struct Task {
    /// Ô dải VA user ([`user::set_active_slot`]).
    slot: usize,
    loaded: LoadedInit,
    tf: TrapFrame,
    exited: bool,
}

impl Task {
    /// Tác vụ mới: `sp` user + entry từ ảnh đã nạp (`proc_rt::Task::new` + `prime`).
    fn new(slot: usize, loaded: LoadedInit) -> Self {
        let mut tf = TrapFrame::zeroed();
        tf.x[REG_SP] = user::USER_STACK_TOP;
        tf.sepc = loaded.entry;
        Self {
            slot,
            loaded,
            tf,
            exited: false,
        }
    }

    /// Trả VSpace/Frame của ảnh về `Untyped` (không rò sau khi tác vụ chết).
    fn release(&mut self) {
        self.loaded.release();
    }
}

/// Cap/slot kernel dựng cho bốn TCB (một chỗ duy nhất — pager không đoán số ô).
struct Rig {
    /// Cap `Untyped` nguồn (dùng cho `Frame` demand).
    untyped: CapId,
    fault: SlotRef,
    reply: SlotRef,
    tcb_obj: [ObjId; N_TCB],
}

/// Kết quả **một** lượt phục vụ fault — evidence + điều khiển vòng chạy.
enum Action {
    /// Đã `Frame.Map` + `Reply`: tác vụ chạy lại **đúng** instruction lỗi.
    Resumed {
        /// PA của Frame vừa map (số đo, không phải hằng).
        pa: u64,
        /// VA đã được phục vụ (một nguồn: `DEMAND_VA` của cả kernel và app).
        va: u64,
    },
    /// Đã kết liễu đúng tác vụ lỗi (cách ly) — kernel sống.
    Killed,
    /// Lỗi nội bộ của pager ⇒ fail-closed **có tên** (runner đỏ vì thiếu `ok=1`).
    Failed(&'static str),
}

/// Số đo của một boot — in ra ở dòng tổng kết (không viết tay trong tài liệu).
#[derive(Default)]
struct Stats {
    /// Số fault U-mode đã đi qua `inject_fault` thành công.
    faults: u32,
    /// Số lần demand map + reply.
    mapped: u32,
    /// Số tác vụ bị kết liễu.
    killed: u32,
}

/// Dừng boot **có tên** khi pager không giữ được bất biến của nó (fail-closed, không im lặng).
fn fail(platform: &Riscv64Virt, why: &str) -> ! {
    let mut w = PlatformWriter(platform);
    let _ = writeln!(w, "# pager fail: {why}");
    platform.halt(2)
}

/// Dựng cspace: `Untyped` + `Endpoint` fault + `Reply` + `CNode`/`SchedControl` + 4 TCB/SC.
fn build_rig(platform: &Riscv64Virt, untyped: ObjId) -> Rig {
    core_bridge::with_machine(|m| {
        let root = m.add_cnode(64);
        let us = SlotRef::new(root, SLOT_UNTYPED);
        let uc = m.root_cap(untyped);
        m.put_cap(root, SLOT_UNTYPED, uc)
            .expect("KT-472: cap untyped");
        let ep = m
            .retype(us, ObjType::Endpoint, 0, 0)
            .expect("KT-472: retype fault endpoint");
        m.put_cap(root, SLOT_FAULT, ep)
            .expect("KT-472: put fault endpoint");
        let rep = m
            .retype(us, ObjType::Reply, 0, 0)
            .expect("KT-472: retype reply");
        m.put_cap(root, SLOT_REPLY, rep).expect("KT-472: put reply");
        let cs = m.root_cap(root);
        m.put_cap(root, SLOT_CSPACE, cs)
            .expect("KT-472: cap cspace");
        let ctl = m
            .retype(us, ObjType::SchedControl, 0, 0)
            .expect("KT-472: retype SchedControl");
        m.put_cap(root, SLOT_CTL, ctl).expect("KT-472: cap ctl");
        let ctl = SlotRef::new(root, SLOT_CTL);
        let cspace = SlotRef::new(root, SLOT_CSPACE);
        let mut tcb = [SlotRef::new(root, 0); N_TCB];
        let mut tcb_obj = [0u32; N_TCB];
        let mut sc = [SlotRef::new(root, 0); N_TCB];
        for i in 0..N_TCB {
            let tcap = m
                .retype(us, ObjType::Tcb, 0, 0)
                .expect("KT-472: retype TCB");
            m.put_cap(root, TCB_SLOTS[i], tcap)
                .expect("KT-472: put TCB");
            let scap = m
                .retype(us, ObjType::SchedContext, 0, 0)
                .expect("KT-472: retype SC");
            m.put_cap(root, SC_SLOTS[i], scap).expect("KT-472: put SC");
            tcb[i] = SlotRef::new(root, TCB_SLOTS[i]);
            tcb_obj[i] = m.cap_obj(tcap).expect("KT-472: tcb obj");
            sc[i] = SlotRef::new(root, SC_SLOTS[i]);
        }
        let fault = SlotRef::new(root, SLOT_FAULT);
        for i in 0..N_TCB {
            m.tcb_configure(tcb[i], Some(cspace))
                .expect("KT-472: tcb cspace");
            // TCB pager **nhận** fault nên không cần `fault_ep`; ba tác vụ U-mode thì cần.
            if i != T_PAGER {
                m.tcb_set_fault_ep(tcb[i], fault).expect("KT-472: fault_ep");
            }
            m.sched_control_configure(ctl, sc[i], 1_000, 10_000)
                .expect("KT-472: SC");
            m.set_sched_params(tcb[i], Some(sc[i]))
                .expect("KT-472: sched params");
            m.tcb_set_priority(tcb[i], 5, 10).expect("KT-472: priority");
            m.start_tcb(tcb_obj[i]).expect("KT-472: Ready");
        }
        {
            let mut w = PlatformWriter(platform);
            let _ = writeln!(
                w,
                "# pager: rig root={} tcb={} pager={} fault_ep_slot={} reply_slot={} cspace_slot={}",
                root, N_TCB, tcb_obj[T_PAGER], SLOT_FAULT, SLOT_REPLY, SLOT_CSPACE
            );
        }
        Rig {
            untyped: uc,
            fault,
            reply: SlotRef::new(root, SLOT_REPLY),
            tcb_obj,
        }
    })
}

/// Nạp **một** chương trình U-mode vào ô dải VA `slot`; lỗi ⇒ fail-closed (không chạy nửa đường).
fn load_app(
    platform: &Riscv64Virt,
    untyped: CapId,
    elf: &'static [u8],
    slot: usize,
    name: &str,
) -> Task {
    let loaded = match user::load_init_slot(elf, untyped, slot) {
        Ok(loaded) => loaded,
        Err(error) => {
            let mut w = PlatformWriter(platform);
            let _ = writeln!(
                w,
                "# pager load: name={name} that bai kind={} ({:?})",
                error.name(),
                error
            );
            fail(platform, "nap anh U-mode that bai")
        }
    };
    if !loaded.check_ok || loaded.wx_pages != 0 || !loaded.high_half_unmapped {
        fail(platform, "ke hoach nap sai (W^X/co)");
    }
    {
        let mut w = PlatformWriter(platform);
        let _ = writeln!(
            w,
            "# pager load: name={} slot={} vspace=[0x40000000,0x{:x}) asid={} segs={} text={} ro={} data={} stack={} wx={} ok=1",
            name,
            slot,
            loaded.image_end,
            loaded.asid,
            loaded.segments,
            loaded.text_pages,
            loaded.ro_pages,
            loaded.data_pages,
            loaded.stack_pages,
            loaded.wx_pages,
        );
    }
    Task::new(slot, loaded)
}

/// Hạ **một** tác vụ xuống U-mode đúng một lượt (cùng hợp đồng `proc_rt::turn`, bỏ phần IPC).
///
/// `Stop::Fault` **không** đánh dấu `exited`: pager quyết định (map+reply hoặc kết liễu) rồi
/// vòng chạy mới xét lại trạng thái TCB.
fn turn(task: &mut Task, tcb: ObjId) -> Option<Stop> {
    let ready = core_bridge::with_machine(|m| m.tcb_state(tcb).ok() == Some(TcbState::Ready));
    if !ready {
        return None;
    }
    user::set_active_slot(task.slot);
    user::bind_core_tcb(tcb);
    let entered = core_bridge::with_machine(|m| {
        m.transition_tcb(tcb, NonReadyTarget::Running { hart: 0 })
            .is_ok()
    });
    if !entered {
        return None;
    }
    let stop = user::run_task(&task.loaded, &mut task.tf);
    task.tf = user::saved_tf();
    match stop {
        Stop::Exit { .. } | Stop::Halt { .. } => task.exited = true,
        Stop::Yield => {
            core_bridge::with_machine(|m| {
                let _ = m.tcb_yield(tcb);
            });
        }
        Stop::Blocked(_) | Stop::Fault => {}
        // KT-471 — pager không bật timer U-mode nên nhánh này không xảy ra.
        Stop::Preempt => {}
    }
    Some(stop)
}

/// Lấy fault **của một tác vụ** ra khỏi `fault_ep` sau khi pager đã `Reply`/kết liễu (fault
/// `Exit` của lượt trước — phải rút sạch, nếu không lượt sau sẽ nhận nhầm message cũ).
fn drain_fault(rig: &Rig) -> Option<(ObjId, vifast_core::FaultKind)> {
    let _ = core_bridge::with_machine(|m| m.nb_recv(rig.tcb_obj[T_PAGER], rig.fault).ok());
    core_bridge::with_machine(|m| m.take_last_fault(rig.tcb_obj[T_PAGER]).ok().flatten())
}

/// Phục vụ **một** fault U-mode: `inject_fault` → `fault_ep` → pager `recv` + `Reply`.
fn service_fault(rig: &Rig, tcb: ObjId, vspace: CapId, stats: &mut Stats) -> Action {
    let Some(kind) = FAULT_STATS.last() else {
        return Action::Failed("trap khong phan loai duoc FaultKind");
    };
    // Danh tính VSpace **của core** (fault kind của core mang `ObjId`, không phải nhãn ASID).
    let vspace_obj = core_bridge::with_machine(|m| m.cap_obj(vspace).ok()).unwrap_or(0);
    if vspace_obj == 0 {
        return Action::Failed("khong doi duoc VSpace cap thanh ObjId");
    }
    let core_kind = pager_fault::to_core(kind, vspace_obj);
    // **Đúng** đường ABI của task: `Machine::inject_fault` → `fault_ep` (không PANIC, không tự
    // dựng message — nếu inject lỗi thì đó là bất biến core bị phá, fail-closed).
    if !core_bridge::with_machine(|m| m.inject_fault(tcb, core_kind).is_ok()) {
        return Action::Failed("inject_fault that bai (fault_ep/trang thai TCB)");
    }
    stats.faults += 1;
    // Pager là người nhận `fault_ep`: `Recv` kèm cap `Reply` ⇒ tác vụ lỗi `BlockedOnReply`.
    if !core_bridge::with_machine(|m| {
        m.recv(rig.tcb_obj[T_PAGER], rig.fault, Some(rig.reply))
            .is_ok()
    }) {
        return Action::Failed("pager recv fault that bai");
    }
    let Some((pid, delivered)) =
        core_bridge::with_machine(|m| m.take_last_fault(rig.tcb_obj[T_PAGER]).ok().flatten())
    else {
        return Action::Failed("khong co last_fault sau inject");
    };
    if pid != tcb {
        return Action::Failed("fault cua TCB khac (danh tinh sai)");
    }
    // Chính sách **theo số đo của core**, không theo trapframe của runtime.
    let demand = matches!(
        delivered,
        vifast_core::FaultKind::Vm {
            va,
            access: vifast_core::FaultAccess::Read,
            reason: vifast_core::VmFaultReason::NotMapped,
            ..
        } if va == DEMAND_VA
    );
    if demand {
        // `Frame.Map`: Frame mới từ Untyped, ghi mẫu, map **vào đúng** VSpace của tác vụ lỗi.
        let layer = obj::layer();
        let frame = match layer.retype(rig.untyped, ObjKind::Frame, 12) {
            Ok(frame) => frame,
            Err(_) => return Action::Failed("retype Frame loi"),
        };
        let pa = match layer.frame_pa(frame) {
            Ok(pa) => pa,
            Err(_) => return Action::Failed("frame_pa loi"),
        };
        if !user::write_frame_page(pa, &DEMAND_MAGIC.to_le_bytes()) {
            return Action::Failed("ghi trang demand loi (physmap)");
        }
        if layer
            .map(vspace, DEMAND_VA, frame, MapFlags::RW_NX_USER)
            .is_err()
        {
            return Action::Failed("Frame.Map loi");
        }
        let _ = layer.drain_flushes(obj::run_flush);
        // `Reply` — nửa còn lại của hợp đồng resume: tác vụ `Ready` với `sepc` = instruction lỗi.
        if !core_bridge::with_machine(|m| m.reply(rig.tcb_obj[T_PAGER], rig.reply).is_ok()) {
            return Action::Failed("reply loi");
        }
        stats.mapped += 1;
        Action::Resumed { pa, va: DEMAND_VA }
    } else {
        // Cách ly: kết liễu **đúng** TCB lỗi (`BlockedOnReply → Inactive`), hook trạng thái gỡ
        // luôn `Reply.caller` nên không ai chờ reply một tác vụ đã chết.
        if !core_bridge::with_machine(|m| m.transition_tcb(tcb, NonReadyTarget::Inactive).is_ok()) {
            return Action::Failed("ket lieu TCB loi");
        }
        stats.killed += 1;
        Action::Killed
    }
}

/// Chạy một tác vụ tới `Exit`/`Halt` (hoặc bị pager kết liễu); fault nào cũng qua pager.
fn run_until_end(
    platform: &Riscv64Virt,
    rig: &Rig,
    task: &mut Task,
    tcb: ObjId,
    stats: &mut Stats,
    name: &str,
) -> Result<Option<Stop>, &'static str> {
    let mut turns = 0usize;
    while turns < MAX_TURNS && !task.exited {
        turns += 1;
        let Some(stop) = turn(task, tcb) else {
            return Ok(None);
        };
        match stop {
            Stop::Fault => {
                let fault_sepc = task.tf.sepc;
                match service_fault(rig, tcb, task.loaded.vspace, stats) {
                    Action::Resumed { pa, va } => {
                        let resume_sepc = task.tf.sepc;
                        let mut w = PlatformWriter(platform);
                        let _ = writeln!(
                            w,
                            "# pager: demand map name={name} va=0x{:x} pa=0x{:x} flags=rw_user sepc_fault=0x{:x} sepc_resume=0x{:x} same={} reply=ok",
                            va,
                            pa,
                            fault_sepc,
                            resume_sepc,
                            u8::from(fault_sepc == resume_sepc)
                        );
                    }
                    Action::Killed => {
                        let state = core_bridge::with_machine(|m| {
                            m.tcb_state(tcb)
                                .ok()
                                .map(user_run::tcb_state_name)
                                .unwrap_or("none")
                        });
                        let mut w = PlatformWriter(platform);
                        let _ = writeln!(
                            w,
                            "# pager: kill name={name} pid={} va=0x0 state={} kernel_alive=1",
                            tcb, state
                        );
                        task.exited = true;
                        return Ok(Some(Stop::Fault));
                    }
                    Action::Failed(why) => return Err(why),
                }
            }
            Stop::Exit { .. } | Stop::Halt { .. } => return Ok(Some(stop)),
            Stop::Yield | Stop::Blocked(_) | Stop::Preempt => {}
        }
    }
    Err("vuot tran luot chay (MAX_TURNS)")
}

/// Runtime của ảnh `product-pager`: boot sạch → ba tác vụ U-mode → evidence → halt(0).
pub fn run(platform: &Riscv64Virt, load_untyped: CapId, core_untyped: ObjId) -> ! {
    if !user::init_syscall_stacks() {
        fail(platform, "khong cap duoc stack syscall per-hart");
    }
    let rig = build_rig(platform, core_untyped);
    let mut demand = load_app(platform, load_untyped, DEMAND_ELF, SLOT_DEMAND, "demand");
    let mut kill = load_app(platform, load_untyped, KILL_ELF, SLOT_KILL, "kill");
    let mut live = load_app(platform, load_untyped, LIVE_ELF, SLOT_LIVE, "live");
    {
        let mut w = PlatformWriter(platform);
        let _ = writeln!(
            w,
            "# pager: image=product pager=1 demand_va=0x{:x} magic=0x{:x} apps=3 max_turns={}",
            DEMAND_VA, DEMAND_MAGIC, MAX_TURNS
        );
    }
    user::enable_multitask(true);
    // **Bật chính sách**: từ đây fault U-mode đi `inject_fault` → `fault_ep` thay vì PANIC
    // (`on_u_exception` đọc cờ này). Ảnh test không bật ⇒ giữ nguyên chính sách fatal của nó.
    user::set_pager_faults(true);
    {
        let mut w = PlatformWriter(platform);
        let _ = writeln!(w, "# pager: armed=1 route=core set_pager_faults=1");
    }
    let mut stats = Stats::default();

    // ------------------------------- ca (a): demand page fault → Frame.Map + Reply → chạy lại
    let demand_exit = match run_until_end(
        platform,
        &rig,
        &mut demand,
        rig.tcb_obj[T_DEMAND],
        &mut stats,
        "demand",
    ) {
        Ok(Some(Stop::Exit { code })) => code,
        Ok(other) => {
            let _ = other;
            fail(platform, "demo demand khong Exit(0)")
        }
        Err(why) => fail(platform, why),
    };
    let demand_fault = drain_fault(&rig);
    {
        let mut w = PlatformWriter(platform);
        let _ = writeln!(
            w,
            "# pager: demand exit={} mapped={} fault_after={}",
            demand_exit,
            stats.mapped,
            u8::from(demand_fault.is_some())
        );
    }
    if demand_exit != 0 || stats.mapped != 1 {
        fail(
            platform,
            "ca demand khong dat (exit!=0 hoac khong map dung 1 lan)",
        );
    }
    {
        let mut w = PlatformWriter(platform);
        let _ = writeln!(
            w,
            "# pager: demand_fault_resumed=1 va=0x{:x} access=Read reason=NotMapped maps={} exit={}",
            DEMAND_VA, stats.mapped, demand_exit
        );
    }

    // ------------------------------- ca (b): đọc NULL → chỉ tác vụ đó bị kết liễu, OS sống
    let kill_stop = match run_until_end(
        platform,
        &rig,
        &mut kill,
        rig.tcb_obj[T_KILL],
        &mut stats,
        "kill",
    ) {
        Ok(stop) => stop,
        Err(why) => fail(platform, why),
    };
    let kill_state = core_bridge::with_machine(|m| {
        m.tcb_state(rig.tcb_obj[T_KILL])
            .ok()
            .map(user_run::tcb_state_name)
            .unwrap_or("none")
    });
    {
        let mut w = PlatformWriter(platform);
        let _ = writeln!(
            w,
            "# pager: kill stop={} state={} killed={}",
            u8::from(matches!(kill_stop, Some(Stop::Fault))),
            kill_state,
            stats.killed
        );
    }
    if !matches!(kill_stop, Some(Stop::Fault)) || stats.killed != 1 || kill_state != "Inactive" {
        fail(
            platform,
            "ca kill khong dat (khong ket lieu dung 1 tac vu Inactive)",
        );
    }
    {
        let mut w = PlatformWriter(platform);
        let _ = writeln!(
            w,
            "# pager: fault_killed=1 va=0x0 pid={} state={} killed={}",
            rig.tcb_obj[T_KILL], kill_state, stats.killed
        );
    }

    // ------------------------------- OS sống nguyên: tác vụ **khác** chạy tiếp và Exit(0)
    let live_exit = match run_until_end(
        platform,
        &rig,
        &mut live,
        rig.tcb_obj[T_LIVE],
        &mut stats,
        "live",
    ) {
        Ok(Some(Stop::Exit { code })) => code,
        Ok(_) => fail(platform, "tac vu live khong Exit(0) sau ca kill"),
        Err(why) => fail(platform, why),
    };
    let live_fault = drain_fault(&rig);
    {
        let mut w = PlatformWriter(platform);
        let _ = writeln!(
            w,
            "# pager: live exit={} fault_after={}",
            live_exit,
            u8::from(live_fault.is_some())
        );
    }
    if live_exit != 0 {
        fail(platform, "tac vu live exit != 0 (OS khong song nguyen)");
    }

    // ------------------------------- tổng kết: đủ ba bằng chứng, rồi thu hồi + halt(0)
    demand.release();
    kill.release();
    live.release();
    let left = obj::layer().counts();
    {
        let mut w = PlatformWriter(platform);
        let _ = writeln!(
            w,
            "# pager: summary faults={} demand_mapped={} killed={} live_exit={} objects={} caps={}",
            stats.faults, stats.mapped, stats.killed, live_exit, left.objects, left.caps
        );
        let _ = writeln!(w, "# pager: ok=1");
        let _ = writeln!(w, "# pager halt: ok=1");
    }
    platform.halt(0)
}
