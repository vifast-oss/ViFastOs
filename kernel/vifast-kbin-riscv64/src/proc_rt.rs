// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-77b** — runtime **shell của ảnh sản phẩm**: `procsrv` + `shell` là chương trình U-mode
//! thật; kernel chỉ đóng vai scheduler tuần tự + thi hành policy (D2-25/QD §1 Q-A), và byte của
//! người dùng đi **từ ngoài** (QEMU stdin → UART RX → ngắt PLIC → ring KT-69 → shell U-mode).
//!
//! # Khác `proc_demo` (ảnh test KT-65) — đúng những gì OD-K6-2 đòi
//!
//! - **Không** script nội bộ: không có `build_script`, không `inject_loopback`, không chạy sẵn
//!   `help/ps/...`. Kịch bản đến từ serial (người dùng/kịch bản của `v2/test/parity/run.sh`).
//! - **Không** TAP, không `captured_*`: ảnh sản phẩm **không** được chứa mã harness (D2-08 +
//!   OD-K6-2 tiêu chí 6, kiểm bằng `v2/agent/JOURNAL/kt77b-harness-scan.sh`).
//! - **Vẫn** phục vụ `PS_REQ`/`wait`/`kill`/fault-forwarding: phần policy này nằm **ở đây**, không
//!   phải trong `proc_demo` — nếu chỉ ảnh test phục vụ `ps` thì đó là "user mode phụ thuộc test
//!   harness" (OD-K6-1). Bố cục cspace/nhãn message dùng chung ở [`crate::proc_abi`].
//!
//! # Vì sao byte vào ring qua **cửa sổ S-mode** chứ không bật ngắt RX thường trực
//!
//! Trap từ U-mode **không** đổi `satp` về root kernel ([`vifast_plat_riscv64::trap_dispatch`]):
//! handler PLIC/UART đọc ring qua **physmap**, mà physmap (root index ≥ 256) **không** map trong
//! VSpace user (`obj::copy_kernel_low_root`). Ngắt RX đến đúng lúc đang chạy U-mode ⇒ handler
//! page-fault (fatal). Vì vậy runtime mở **cửa sổ RX ngắn khi đang ở S-mode** (cùng cơ chế
//! `uart_console::rx_begin`/`rx_end` mà ảnh test dùng), rồi đóng lại trước khi hạ U-mode: byte đến
//! trong lúc cửa sổ đóng nằm ở FIFO 16550 (16 B) và được vét cạn trong `rx_end`/cửa sổ kế. Đây là
//! **nợ K7** đã ghi ở `docs/k6-product-shell.md` §7 (đóng hẳn bằng cách cho trap từ U-mode khôi
//! phục root kernel trước khi dispatch ngắt); nó **không** phải phụ thuộc harness.
//!
//! **`KT-446`** (`D2-314`, R1) — phần **khởi tạo / dựng rig thiết bị / arena** đã tách sang
//! [`crate::proc_boot`]; tệp này chỉ còn **vòng chạy U-mode + policy** (`turn`/`service`/
//! `rx_window`/`run`). Cả hai tệp < 900 dòng; thứ tự khởi tạo/evidence giữ nguyên (chuyển mã).
#![allow(clippy::too_many_arguments)]

use core::fmt::Write;

use vifast_core::{CapId, TcbState};
use vifast_core::{
    FaultKind, Message, MessageInfo, NonReadyTarget, ObjId, ObjType, SlotRef, SuspendMode,
};
use vifast_plat_common::{Platform, PlatformWriter};
// **`KT-424`** — `TrapFrame`/`REG_SP` **luôn** dùng (`Task.tf`, `tf.x[REG_SP]` khi nạp ảnh):
// import vô điều kiện; trước đó cổng feature thiếu làm ba tổ hợp ảnh (`product-shell`/`net`/
// `exec`) không biên dịch được (W10c).
use vifast_plat_riscv64::trap::{TrapFrame, REG_SP};
use vifast_plat_riscv64::user::{self, LoadedInit, Stop};
use vifast_plat_riscv64::{core_bridge, uart_console, Riscv64Virt};

use crate::proc_abi::ep;
use crate::proc_abi::*;
#[cfg(feature = "product-exec")]
use crate::proc_exec;
#[cfg(feature = "product-fs")]
use crate::{loop_svc, mem_svc};

// ---------------------------------------------------------------------------------------------
// Hằng **dùng chung** với [`crate::proc_boot`] — `pub(crate)` để khối khởi tạo đọc/in evidence.
// Hằng **chỉ dùng lúc khởi tạo** đã chuyển sang `proc_boot.rs` (cùng thứ tự khai báo gốc).
// ---------------------------------------------------------------------------------------------

/// Chỉ số tác vụ trong bảng TCB kernel dựng (khác `proc_demo`: ảnh sản phẩm **không** nạp con).
pub(crate) const T_PROCSRV: usize = 0;
pub(crate) const T_SHELL: usize = 1;
pub(crate) const T_VICTIM: usize = 2;
pub(crate) const T_KERN: usize = 3;
/// Số TCB kernel dựng.
const N_TCB: usize = 4;

/// **`KT-434`** — `sp` khởi đầu của **luồng con** do ảnh `exec` `Tcb.Resume` (ô TCB dự phòng của
/// bundle): **1 KiB đáy** của trang stack **1 trang** mà `proc_exec::run` cấp
/// (`exec_bytes_with_stack(…, 1)`), luồng chính giữ phần trên (khoảng cách đo được ở dòng
/// evidence `parent_sp=`). Không nới hằng object/cap nào: TCB/SC là của bundle, stack đã map sẵn
/// trong VSpace ảnh.
#[cfg(feature = "product-exec")]
const CHILD_STACK_TOP: u64 = user::USER_STACK_TOP - 0xC00;

/// Cửa sổ RX mỗi vòng (tick 10 MHz): 2 ms — đủ để byte của một burst 16 B vào ring mà không làm
/// shell chậm thấy được; số này là **thiết kế**, in kèm `const:` trong log (D2-102a).
pub(crate) const RX_WINDOW_TICKS: u64 = 20_000;

/// Watchdog: shell phải thoát hoặc máy phải còn tiến bộ trong 600 s; hết hạn ⇒ PANIC (runner đỏ),
/// không treo im lặng. Dài hơn mọi ngưỡng boot của harness (20 s) nên không ảnh hưởng ca kiểm.
pub(crate) const WATCHDOG_SECS: u64 = 600;

/// Một tác vụ U-mode do runtime này chạy.
pub(crate) struct Task {
    slot: usize,
    pub(crate) loaded: LoadedInit,
    tf: TrapFrame,
    exited: bool,
    /// **`KT-425`** — lượt trước chặn ở IPC ⇒ nạp lại `a0..a6` (`apply_ipc_return`).
    blocked: bool,
}

impl Task {
    /// Tác vụ mới (ảnh đã nạp, chưa chạy lượt nào) — **một** chỗ giữ bất biến
    /// `exited = blocked = false`; `proc_namesrv` dùng chung để không chép lại bố cục.
    pub(crate) fn new(slot: usize, loaded: LoadedInit, tf: TrapFrame) -> Self {
        Self {
            slot,
            loaded,
            tf,
            exited: false,
            blocked: false,
        }
    }

    /// **`KT-436b`** — đặt `sp` user + entry từ ảnh đã nạp (`proc_netsrv::boot` dùng; ba chỗ
    /// dựng `Task` trong tệp này đều cần đúng hai dòng).
    pub(crate) fn prime(&mut self) {
        self.tf.x[REG_SP] = user::USER_STACK_TOP;
        self.tf.sepc = self.loaded.entry;
    }

    /// **`KT-436b`** — trả VSpace/Frame của ảnh (`KT-69`: sau khi tác vụ đã `Exit`/`Fault`).
    pub(crate) fn release(&mut self) {
        self.loaded.release();
    }
}

/// Cap/slot kernel dựng cho procsrv/shell — bố cục slot lấy từ [`crate::proc_abi`].
pub(crate) struct Rig {
    /// **`KT-420e`** — CNode gốc của ảnh (ô 0 = cap `Untyped` core; probe PCI dùng cùng nguồn byte).
    pub(crate) root: ObjId,
    tcb: [SlotRef; N_TCB],
    pub(crate) tcb_obj: [ObjId; N_TCB],
    ep_slot: [SlotRef; 7],
    /// **KT-342** — endpoint `run` của shell → kernel.
    #[cfg(feature = "product-exec")]
    exec: proc_exec::ExecRig,
    /// **KT-345b** — dịch vụ bộ nhớ của kernel cho `free` (`meminfo.vidl`).
    #[cfg(feature = "product-fs")]
    mem: mem_svc::MemRig,
    /// **KT-345b** — dịch vụ `loop` của kernel (spawn/destroy TCB n vòng).
    #[cfg(feature = "product-fs")]
    loopd: loop_svc::LoopRig,
}

/// Trạng thái policy thu thập được (evidence + điều kiện dừng), không có phần TAP.
#[derive(Default)]
struct Svc {
    procsrv_up: bool,
    events: usize,
    faults: usize,
    ps_replies: usize,
    ps_n: usize,
    kill_ok: bool,
    shell_exit_core: Option<u64>,
    /// **KT-342** — số lần `exec` thành công (0 ở ảnh không `product-exec`); **không** gate
    /// feature: policy chặn IPC của ô shell đọc nó ở mọi ảnh (`KT-425`).
    execs: u64,
}

fn msg(label: u64, words: &[u64]) -> Message {
    let info = MessageInfo::new(label as u32, 0, false, 0, words.len() as u8)
        .expect("KT-77b: MessageInfo");
    Message::new(info, words).expect("KT-77b: Message")
}

pub(crate) fn fail(platform: &Riscv64Virt, what: &str) -> ! {
    let mut w = PlatformWriter(platform);
    let _ = writeln!(w, "PANIC: product shell: {what}");
    platform.halt(1)
}

/// Dựng cspace giống **nguyên** bố cục [`crate::proc_abi`]: 6 endpoint + cspace + 4 TCB + 4 SC
/// (`proc_demo::build_rig` KT-65, chỉ khác ảnh sản phẩm không nạp con nên không có TCB `child`).
pub(crate) fn build_rig(untyped: ObjId) -> Rig {
    core_bridge::with_machine(|m| {
        let root = m.add_cnode(64);
        let us = SlotRef::new(root, 0);
        let uc = m.root_cap(untyped);
        m.put_cap(root, 0, uc).expect("KT-77b: cap untyped");
        // **`KT-422c`** — endpoint **request FS** ở slot **7** (bố cục `KT-77b`): shell `NBSend`
        // vào đây; `fs_qemu` nhận **copy** cap qua `proc_fs_srv::build`. `fs` (slot 7) đã rời bảng
        // `proc_abi` (`SVC_NAMES 11→10`) nhưng **ô 7 vẫn là endpoint FS** của ảnh.
        let ep_slots = [
            ep::FAULT,
            ep::PROC,
            ep::UART,
            ep::REPLY,
            ep::PS,
            ep::EVENTS,
            7,
        ];
        let mut ep_slot = [SlotRef::new(root, 0); 7];
        for (i, slot) in ep_slots.iter().enumerate() {
            let cap = m
                .retype(us, ObjType::Endpoint, 0, 0)
                .expect("KT-77b: retype endpoint");
            m.put_cap(root, *slot, cap).expect("KT-77b: put endpoint");
            ep_slot[i] = SlotRef::new(root, *slot);
        }
        let cs = m.root_cap(root);
        m.put_cap(root, SLOT_CSPACE, cs)
            .expect("KT-77b: cspace cap");
        let ctl_cap = m
            .retype(us, ObjType::SchedControl, 0, 0)
            .expect("KT-77b: retype SchedControl");
        m.put_cap(root, ep::CTL, ctl_cap).expect("KT-77b: cap ctl");
        let ctl = SlotRef::new(root, ep::CTL);
        let cspace = SlotRef::new(root, SLOT_CSPACE);
        let mut tcb = [SlotRef::new(root, 0); N_TCB];
        let mut tcb_obj = [0u32; N_TCB];
        let mut sc = [SlotRef::new(root, 0); N_TCB];
        for i in 0..N_TCB {
            let tcap = m
                .retype(us, ObjType::Tcb, 0, 0)
                .expect("KT-77b: retype TCB");
            m.put_cap(root, TCB_SLOTS[i], tcap)
                .expect("KT-77b: put TCB");
            let scap = m
                .retype(us, ObjType::SchedContext, 0, 0)
                .expect("KT-77b: retype SC");
            m.put_cap(root, SC_SLOTS[i], scap).expect("KT-77b: put SC");
            tcb[i] = SlotRef::new(root, TCB_SLOTS[i]);
            tcb_obj[i] = m.cap_obj(tcap).expect("KT-77b: tcb obj");
            sc[i] = SlotRef::new(root, SC_SLOTS[i]);
        }
        for i in 0..N_TCB {
            m.tcb_configure(tcb[i], Some(cspace))
                .expect("KT-77b: tcb cspace");
            // TCB `kern` là đích *nhận* sự kiện/PS_REQ, không có fault endpoint.
            if i < T_KERN {
                m.tcb_set_fault_ep(tcb[i], ep_slot[0])
                    .expect("KT-77b: fault_ep");
            }
            // **`KT-471`** (`D2-321`, Tường #2a) — budget **đếm theo tick ngắt timer** (10 ms/tick):
            // `8` tick = 80 ms CPU mỗi chu kỳ 1 s. Tác vụ `loop {}` cạn lượt ⇒ ngắt timer
            // `preempt_current` + `dispatch`; tác vụ bình thường (shell/procsrv chặn IPC) không
            // bao giờ chạm biên. `budget ≤ period` giữ nguyên bất biến `check_budget`.
            m.sched_control_configure(ctl, sc[i], 8, 1_000_000_000)
                .expect("KT-77b: SC");
            m.set_sched_params(tcb[i], Some(sc[i]))
                .expect("KT-77b: sched params");
            m.tcb_set_priority(tcb[i], 5, 10).expect("KT-77b: priority");
            m.start_tcb(tcb_obj[i]).expect("KT-77b: Ready");
        }
        #[cfg(feature = "product-exec")]
        let exec = proc_exec::build(m, root, us);
        // **KT-345b** — hai dịch vụ của kernel cho `free`/`loop`, cùng cspace gốc.
        #[cfg(feature = "product-fs")]
        let mem = mem_svc::build(m, root, us, tcb_obj[T_KERN]);
        #[cfg(feature = "product-fs")]
        let loopd = loop_svc::build(m, root, us, tcb_obj[T_KERN]);
        Rig {
            root,
            tcb,
            tcb_obj,
            ep_slot,
            #[cfg(feature = "product-exec")]
            exec,
            #[cfg(feature = "product-fs")]
            mem,
            #[cfg(feature = "product-fs")]
            loopd,
        }
    })
}

/// Dịch vụ kernel giữa hai lượt U-mode — **cùng giao thức** với `proc_demo::service` (KT-65/KT-73),
/// bỏ đúng phần harness: bơm script và đếm `captured_*`.
fn service(m: &mut vifast_plat_riscv64::KernelMachine, rig: &mut Rig, svc: &mut Svc) {
    // 1) Sự kiện procsrv → kernel.
    while let Ok(Some(message)) = m.nb_recv(rig.tcb_obj[T_KERN], rig.ep_slot[5]) {
        svc.events += 1;
        match u64::from(message.info.label()) {
            EV_UP => svc.procsrv_up = true,
            EV_FAULT => svc.faults += 1,
            EV_KILL => {
                // `kill(pid)`: procsrv quyết định theo giao thức, kernel thi hành `Tcb.Suspend`.
                let suspend = m.tcb_suspend(rig.tcb[T_VICTIM], SuspendMode::Abort);
                svc.kill_ok = suspend.is_ok();
            }
            _ => {}
        }
    }
    // 2) Fault `Exit` procsrv vừa `NBRecv` — core đã ghi `last_fault` + `Inactive` (D2-25);
    //    kernel đọc rồi chuyển tiếp một message vào fault_ep (cầu nối arch, nợ ABI).
    if let Ok(Some((pid, kind))) = m.take_last_fault(rig.tcb_obj[T_PROCSRV]) {
        if let FaultKind::Exit { code } = kind {
            let words = [u64::from(pid), code, 0, 0];
            let _ = m.nb_send(rig.tcb_obj[T_KERN], rig.ep_slot[0], msg(FAULT_EXIT, &words));
            if pid == rig.tcb_obj[T_SHELL] {
                svc.shell_exit_core = Some(code);
            }
        }
    }
    // 3) `ps`: shell gửi `PS_REQ`, kernel đọc trạng thái TCB **từ `Machine`** rồi trả message —
    //    shell tự định dạng/in (không bảng tĩnh, không harness).
    while let Ok(Some(request)) = m.nb_recv(rig.tcb_obj[T_KERN], rig.ep_slot[4]) {
        if u64::from(request.info.label()) == PS_REQ {
            let ids = [
                rig.tcb_obj[T_PROCSRV],
                rig.tcb_obj[T_SHELL],
                rig.tcb_obj[T_VICTIM],
            ];
            let mut entries = [0u64; 3];
            let mut n = 0usize;
            for id in ids {
                let Ok(state) = m.tcb_state(id) else { continue };
                let suspended = m
                    .tcb_info_obj(id)
                    .map(|info| info.suspended)
                    .unwrap_or(false);
                entries[n] =
                    (u64::from(id) << 5) | ((state.index() as u64) << 1) | u64::from(suspended);
                n += 1;
            }
            let words = [entries[0] | (entries[1] << 16), entries[2]];
            let _ = m.nb_send(rig.tcb_obj[T_KERN], rig.ep_slot[3], msg(PS_REPLY, &words));
            svc.ps_replies += 1;
            svc.ps_n = n;
        }
    }
    // 5) **KT-345b** — `free` (`MemSvc`) và `loop` (`LoopSvc`): hai dịch vụ kernel trên endpoint
    //    riêng, cùng khuôn "một request một reply" ở trên. Không nhánh nào nuốt request.
    #[cfg(feature = "product-fs")]
    {
        let _ = rig.mem.svc.service(m);
        let _ = rig.loopd.svc.service(m);
    }
}

/// Hạ **một** tác vụ xuống U-mode đúng một lượt; trả `None` nếu không chuyển được TCB sang
/// `Running`. `tcb_obj` là object TCB của tác vụ — nhận tường minh để `netsrv` (TCB thứ năm của
/// ảnh sản phẩm) dùng **cùng** đường chạy với procsrv/shell (KT-342).
///
/// `Stop::Blocked` **không** đánh dấu `exited`: đó là trạng thái bình thường của server U-mode
/// đang `Recv` chờ request (KT-342), không phải kết thúc tác vụ.
/// Tên [`Stop`] cho dòng evidence của probe PCI (`KT-420e`) — không in `{:?}` để log ổn định.
// Hai hàm tên trạng thái dùng chung bởi `run_device_srv` + probe/exec của nhiều ảnh feature.
// `KT-435b`: thay `#[cfg(any(...))]` (5 feature) bằng `allow(dead_code)` để ảnh **không** dùng
// không cảnh báo mà tệp vẫn dưới trần R1 1.500 dòng; linker GC bỏ khi vắng người gọi.
#[allow(dead_code)]
pub(crate) fn stop_name(stop: Option<Stop>) -> &'static str {
    match stop {
        Some(Stop::Exit { .. }) => "exit",
        Some(Stop::Yield) => "yield",
        Some(Stop::Blocked(_)) => "blocked",
        Some(Stop::Halt { .. }) => "halt",
        Some(Stop::Fault) => "fault",
        // **`KT-471`** — bị cắt lượt vì cạn budget (không phải lỗi/kết thúc).
        Some(Stop::Preempt) => "preempt",
        None => "none",
    }
}

/// Mã thoát/kết thúc của probe nếu có (`exit`/`halt`), ngược lại `0`.
#[allow(dead_code)]
pub(crate) fn stop_code(stop: Option<Stop>) -> u64 {
    match stop {
        Some(Stop::Exit { code }) | Some(Stop::Halt { code }) => code,
        _ => 0,
    }
}

pub(crate) fn turn(task: &mut Task, tcb_obj: ObjId) -> Option<Stop> {
    // **`KT-425`** — đường **đánh thức IPC chặn**: TCB `BlockedOn*` (Call/Recv chờ message,
    // hoặc chờ Reply) chỉ chạy lại **sau khi** core chuyển nó `Ready` (message/reply tới).
    // Bảng `ALLOWED` **cấm** `BlockedOn* → Running`, nên phải kiểm trạng thái **trước**: trước
    // bản vá, `transition_tcb` hỏng bị đọc thành "tác vụ đứng ngoài ý muốn" và ảnh PANIC đúng
    // lúc namesrv (receiver nạp **trễ** sau `exec`) vừa nhận message `Call` của `nvmesrv`.
    // `None` = **chưa tới lượt** (không phải lỗi) — policy của caller quyết định.
    let ready = core_bridge::with_machine(|m| m.tcb_state(tcb_obj).ok() == Some(TcbState::Ready));
    if !ready {
        return None;
    }
    user::set_active_slot(task.slot);
    user::bind_core_tcb(tcb_obj);
    let entered = core_bridge::with_machine(|m| {
        m.transition_tcb(tcb_obj, NonReadyTarget::Running { hart: 0 })
            .is_ok()
    });
    if !entered {
        return None;
    }
    if task.blocked {
        // Nửa thứ hai của hợp đồng resume (`sepc += 4` là nửa đầu, ở trap).
        task.blocked = false;
        let _ = user::apply_ipc_return(&mut task.tf, tcb_obj);
    }
    let stop = user::run_task(&task.loaded, &mut task.tf);
    task.tf = user::saved_tf();
    match stop {
        Stop::Yield => {
            core_bridge::with_machine(|m| {
                let _ = m.tcb_yield(tcb_obj);
            });
        }
        Stop::Blocked(_) => task.blocked = true,
        // **`KT-471`** — bị cắt lượt: trapframe đã ở `saved_tf` (gán ngay trên), TCB `Ready`
        // trong core ⇒ **không** `exited`, lượt sau chạy tiếp từ đúng `sepc`.
        Stop::Preempt => {}
        _ => task.exited = true,
    }
    Some(stop)
}
/// Cửa sổ RX **ở S-mode**: mở nguồn (IER.RX + PLIC line 10 + cổng external), chờ ngắt thật đẩy
/// byte vào ring tới khi ring có dữ liệu hoặc hết [`RX_WINDOW_TICKS`], rồi đóng và vét cạn `RBR`.
///
/// Trả `(ngắt_mới, byte_vét_thêm)` — số đo, không phải hằng.
fn rx_window(platform: &Riscv64Virt) -> (u64, u32) {
    let before = uart_console::stats().irqs;
    let (_, _) = uart_console::rx_begin();
    let start = platform.now_ticks();
    while uart_console::ring_stats().2 == 0
        && platform.now_ticks().wrapping_sub(start) < RX_WINDOW_TICKS
    {
        core::hint::spin_loop();
    }
    let (late, _) = uart_console::rx_end();
    (uart_console::stats().irqs.saturating_sub(before), late)
}

/// **`KT-423j`** — xử lý kết quả **gán BAR** của một server thiết bị U-mode, trả `true` ⇔ **có**
/// thiết bị.
///
/// Ba đường, **không** đường nào im lặng: có thiết bị ⇒ in `# product <kind>: device=1` và chạy
/// tiếp; **vắng** thiết bị (`NoDevice`) ⇒ in `# product <kind>: no device (chay tiep khong <kind>)`
/// rồi boot tiếp (`KT-342a`, cùng hợp đồng `product-net: no device`); có thiết bị mà gán BAR hỏng
/// ⇒ `fail` có tên (fail-closed, không chạy nửa đường).
#[cfg(any(
    feature = "product-rng",
    feature = "product-input",
    feature = "product-gpu",
    feature = "product-gpu-input"
))]
pub(crate) fn device_srv_open(
    platform: &Riscv64Virt,
    opened: Result<(), Option<&'static str>>,
    kind: &str,
) -> bool {
    match opened {
        Ok(()) => {
            let mut w = PlatformWriter(platform);
            let _ = writeln!(w, "# product {kind}: device=1");
            true
        }
        Err(None) => {
            let mut w = PlatformWriter(platform);
            let _ = writeln!(w, "# product {kind}: no device (chay tiep khong {kind})");
            false
        }
        Err(Some(why)) => fail(platform, why),
    }
}

/// **`KT-423j`** — nạp **một** server thiết bị U-mode vào ô `slot`, chạy **bounded** tới
/// `Exit`/`Halt`/`Fault` rồi `release()` toàn bộ VSpace/Frame.
///
/// `release()` là **bắt buộc** (không phải tối ưu): VM chỉ có `MAX_MAPPINGS = 64` slot và một ảnh
/// U-mode giữ vài chục slot — để sống tiếp thì `Tcb.Exec`/tác vụ sau hết slot (`err=3` đã đo).
/// `arena`/`build` nhận tường minh để hàm này **không** biết loại thiết bị.
#[cfg(any(
    feature = "product-rng",
    feature = "product-input",
    feature = "product-gpu",
    feature = "product-gpu-input"
))]
#[allow(clippy::too_many_arguments)]
pub(crate) fn run_device_srv<A, B>(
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
    // **`KT-471`** (`D2-321`, Tường #2a) — bật ngắt timer preemption **cho U-mode**: trapframe
    // `sret` giữ `sstatus.SIE = 1` (nguồn external vẫn đóng ngoài cửa sổ RX) ⇒ một tác vụ
    // `loop {}` **không** giữ được CPU quá budget `SchedContext` của nó.
    user::preempt::arm(true);
    // **`KT-471`** — ảnh sản phẩm **tắt** timer sau bằng chứng boot (`main.rs`: deadline
    // `u64::MAX` + `disable_timer`). Scheduler U-mode cần nguồn timer **thật** trở lại:
    // `timer::init` arm deadline đầu `now + TICK_TICKS` + `sie.STIE`; sau đó đóng cổng **S-mode**
    // (`sstatus.SIE`, `sie.SEIE`) để ngắt timer chỉ chen được vào **U-mode** (khung U-mode giữ
    // `SPIE = 1`) — S-mode kernel không bị cắt giữa op, đúng `D2-49(h)`.
    let _timer_arm = vifast_plat_riscv64::timer::init();
    vifast_plat_riscv64::plic::disable_external();
    let mut turns = 0usize;
    let mut stop = None;
    while turns < max_turns {
        turns += 1;
        let Some(current) = turn(&mut task, tcb_obj) else {
            break;
        };
        let done = matches!(current, Stop::Exit { .. } | Stop::Halt { .. } | Stop::Fault);
        stop = Some(current);
        if done {
            break;
        }
    }
    task.loaded.release();
    let mut w = PlatformWriter(platform);
    let _ = writeln!(
        w,
        "# product {kind}: srv_turns={} srv_stop={} exit_code={}",
        turns,
        stop_name(stop),
        stop_code(stop)
    );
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
fn wait_device_irq(platform: &Riscv64Virt, tcbs: &[ObjId], stats: &mut DeviceIrqStats) -> bool {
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

/// **`KT-474b`** — mã thoát của phiên khi **pager kết liễu** ứng dụng `exec` lỗi U-mode
/// (`128 + 11` = `SIGSEGV` theo quy ước `sh`); runner ca `--negative pager` neo hằng này trong
/// dòng `# pager: … halt_exit=` và `# product halt: shell_exit=`.
#[cfg(feature = "profile-general")]
pub(crate) const PAGER_FAULT_EXIT: u64 = 139;

/// Chạy shell sản phẩm tới khi shell `Exit` (rồi `halt(0)`) hoặc một bước hỏng (PANIC + halt(1)).
pub fn run(platform: &Riscv64Virt, load_untyped: CapId, core_untyped: ObjId) -> ! {
    // **`KT-446`** (`D2-314`) — khối khởi tạo/rig/arena ở [`crate::proc_boot::boot`]; tên cục bộ
    // dưới đây **giữ nguyên** bản gốc để vòng chạy 0 đổi hành vi (thứ tự in/khởi tạo không đổi).
    #[allow(unused_variables)]
    let crate::proc_boot::Boot {
        mut rig,
        mut tasks,
        #[cfg(feature = "product-net")]
        mut net_task,
        #[cfg(feature = "product-net")]
        net_rig,
        #[cfg(feature = "product-net")]
        mut net_exit,
        #[cfg(feature = "product-net")]
        net_device,
        #[cfg(feature = "product-fs")]
        mut fs_task,
        #[cfg(feature = "product-fs")]
        fs_tcb,
        #[cfg(feature = "product-fs")]
        mut fs_exit,
        #[cfg(feature = "product-fs")]
        fs_ram_cap,
        #[cfg(feature = "product-fs")]
        fs_cnode,
        #[cfg(feature = "product-fs")]
        mut ns,
        #[cfg(feature = "product-fs")]
        fs_device,
        exec_untyped,
    } = crate::proc_boot::boot(platform, load_untyped, core_untyped);
    let mut svc = Svc::default();
    // **`KT-449`** (`D2-314`) — **đỉnh mapping** của ảnh `product-general`: lấy mẫu **sau** khối
    // nạp (đã có `netsrv` sống + `fs_qemu` + `namesrv` + shell/procsrv) rồi mỗi vòng chính. Trên
    // Mission con số này **không thể** > 64 (bảng VM 64 ô ⇒ `NotEnoughMemory`); đây là phép **đo**
    // trên ảnh thật, không phải lời khai.
    #[cfg(feature = "profile-general")]
    let mut mappings_peak = vifast_plat_riscv64::obj::layer().counts().mappings;
    let start = platform.now_ticks();
    // **`KT-471`** (`D2-321`, Tường #2a) — bật **ngắt Timer Preemption thật cho U-mode** ở vòng
    // chạy chính (không phải helper thiết bị): (1) `enable_multitask` để `Yield` là điểm nhường;
    // (2) `timer::init` arm lại nguồn timer mà `main.rs` đã tắt sau bằng chứng boot; (3)
    // `disable_external` đóng cổng S-mode (`sstatus.SIE`/`sie.SEIE`) — chỉ timer chen được vào
    // **U-mode** (khung U-mode giữ `SPIE = 1`), S-mode kernel không bị cắt giữa op (`D2-49(h)`).
    user::enable_multitask(true);
    user::preempt::arm(true);
    // **`KT-473`** (`D2-321`, Tường #7) — nối **TLB shootdown IPI ack** vào `ArchVmOps::flush`:
    // từ đây mỗi yêu cầu xả TLB của động cơ VM (map/unmap/protect + teardown `exec`) flush cục bộ
    // **rồi** post `TlbFlush` cho mọi hart online khác và chờ ack (`# tlb:` in ở cuối). Chỉ bật
    // khi có ≥ 2 hart online — `-smp 1` giữ nguyên đường cũ (0 IPI, 0 chờ, 0 đổi byte hành vi).
    vifast_plat_riscv64::tlb::arm_remote(vifast_plat_riscv64::smp::online_count() > 1);
    let _timer_arm = vifast_plat_riscv64::timer::init();
    vifast_plat_riscv64::plic::disable_external();
    // **`KT-474b`** (`D2-323` Đợt 3b) — **pager của kernel cho ảnh `product-general`**: bật chính
    // sách fault của `KT-472` (`set_pager_faults`) để fault U-mode **không** PANIC cả máy mà giữ
    // trapframe + trả `Stop::Fault` cho vòng chạy chính; nhánh `Stop::Fault` bên dưới kết liễu
    // **đúng** TCB lỗi (`# pager: fault_killed=1 kernel_alive=1`). Chỉ ảnh General: ảnh khác giữ
    // nguyên chính sách fatal cũ (ảnh test `ktest-proc`/`product-all` không đổi byte).
    #[cfg(feature = "profile-general")]
    user::set_pager_faults(true);
    let mut windows = 0u64;
    let mut irqs = 0u64;
    let mut late_bytes = 0u32;
    // **`KT-474b`** — bộ đếm cửa sổ ngắt thiết bị (`irq_wakes` của `fs_qemu`/`netsrv`).
    #[cfg(any(feature = "product-fs", feature = "product-net"))]
    let mut dev_irq = DeviceIrqStats::default();
    let mut shell_code: Option<u64> = None;
    // **`KT-434`** — trạng thái lượt chạy của TCB con (`true` ⇔ đã cấp lượt cho **đúng** lần
    // `Tcb.Resume` hiện tại, chưa `Exit`). `child_tf` giữ trapframe của con giữa các lượt.
    #[cfg(feature = "product-exec")]
    let mut child_live = false;
    #[cfg(feature = "product-exec")]
    let mut child_tf = TrapFrame::zeroed();
    loop {
        // **`KT-474b`** (Đợt 3b) — **cửa sổ ngắt thiết bị**: `fs_qemu`/`netsrv` bind line PCI INTx
        // qua `IrqHandler.SetNotification` rồi `Notification.Wait`; kernel **chỉ** mở cửa sổ
        // external khi một trong hai TCB đang chặn trên Notification (driver đang chờ DMA thật).
        // Không có TCB nào chặn ⇒ 0 cửa sổ, 0 đổi hành vi đường cũ (`D2-238`: hook MMIO trong
        // cửa sổ, không lấy khoá host).
        #[cfg(any(feature = "product-fs", feature = "product-net"))]
        {
            let mut wait_tcbs = [u32::MAX as ObjId; 2];
            let mut wait_n = 0usize;
            #[cfg(feature = "product-fs")]
            if let Some(tcb) = fs_tcb {
                if wait_n < wait_tcbs.len() {
                    wait_tcbs[wait_n] = tcb;
                    wait_n += 1;
                }
            }
            #[cfg(all(feature = "product-net", not(feature = "mut-no-netsrv")))]
            if let Some(net_rig) = net_rig.as_ref() {
                if net_task.as_ref().is_some_and(|task| !task.exited) && wait_n < wait_tcbs.len() {
                    wait_tcbs[wait_n] = net_rig.tcb_obj;
                    wait_n += 1;
                }
            }
            let _ = wait_device_irq(platform, &wait_tcbs[..wait_n], &mut dev_irq);
        }
        // 1) Cửa sổ RX ở S-mode (ngắt thật), rồi đóng trước khi hạ U-mode — xem đầu tệp.
        let (irq, late) = rx_window(platform);
        windows += 1;
        irqs += irq;
        late_bytes += late;
        // 2) Mỗi vòng đúng một lượt procsrv + một lượt shell (round-robin, không scheduler core).
        for idx in [T_PROCSRV, T_SHELL] {
            if idx == T_SHELL && shell_code.is_some() {
                continue;
            }
            let task = &mut tasks[idx];
            if task.exited {
                continue;
            }
            match turn(task, rig.tcb_obj[idx]) {
                Some(Stop::Yield) => {}
                Some(Stop::Exit { code }) => {
                    if idx == T_SHELL {
                        shell_code = Some(code);
                    } else {
                        fail(
                            platform,
                            "procsrv thoat bat thuong (shell khong con nguoi phuc vu)",
                        );
                    }
                }
                // **`KT-425`** — sau `exec` ô shell chạy chương trình người dùng: `Call`/`Recv`
                // chặn là **bình thường** (`turn` nạp `a0..a6` ở lượt sau); shell **thật** chưa
                // `exec` hay procsrv chặn thì vẫn là lỗi có tên.
                // **`KT-474b`** (`D2-323` Đợt 3b) — **cách ly lỗi ứng dụng** (khuôn ca `KT-472`
                // `Action::Killed`): ảnh `exec` chạy trong **TCB shell**, nên fault U-mode của ứng
                // dụng từng `fail()` = PANIC **cả kernel**. Nay `execs > 0` ⇒ kết liễu **đúng** TCB
                // lỗi (`transition_tcb → Inactive`), in `# pager: fault_killed=1 kernel_alive=1`,
                // rồi kết thúc phiên **sạch** (kernel + netsrv/fs sống tới halt, 0 PANIC). Fault
                // của **chính shell** trước mọi `exec` giữ nguyên đường PANIC cũ (đổi hành vi đó
                // là việc của một task khác — không nới ở đây).
                Some(Stop::Fault) => {
                    #[cfg(feature = "profile-general")]
                    if svc.execs > 0 {
                        let tcb = rig.tcb_obj[idx];
                        let killed = core_bridge::with_machine(|m| {
                            m.transition_tcb(tcb, NonReadyTarget::Inactive).is_ok()
                        });
                        {
                            let counts = vifast_plat_riscv64::obj::layer().counts();
                            let mut w = PlatformWriter(platform);
                            let _ = writeln!(
                                w,
                                "# pager: fault_killed={} kernel_alive=1 slot={} tcb={} execs={} objects={} caps={} mappings={} halt_exit={}",
                                killed as u8,
                                idx,
                                tcb,
                                svc.execs,
                                counts.objects,
                                counts.caps,
                                counts.mappings,
                                PAGER_FAULT_EXIT
                            );
                        }
                        if !killed {
                            fail(
                                platform,
                                "pager: khong ket lieu duoc TCB loi (fault_ep/trang thai)",
                            );
                        }
                        shell_code = Some(PAGER_FAULT_EXIT);
                        continue;
                    }
                    fail(platform, "u-mode fault trong pha shell")
                }
                // **`KT-471`** — shell bị **cắt lượt** (cạn budget): bình thường, vòng sau chạy
                // tiếp; đây là nhánh chứng minh tiến trình `loop {}` không treo được OS.
                Some(Stop::Preempt) => {}
                Some(Stop::Blocked(_)) | None if idx == T_SHELL && svc.execs > 0 => {}
                Some(Stop::Halt { .. }) | Some(Stop::Blocked(_)) => {
                    fail(platform, "tac vu dung ngoai y muon")
                }
                None => fail(platform, "khong chuyen duoc tcb sang Running"),
            }
            core_bridge::with_machine(|m| service(m, &mut rig, &mut svc));
            // **KT-342**: `run <path>` ⇒ kernel-mediated `exec` (D2-96); lỗi ⇒ `EXEC_REPLY`.
            #[cfg(feature = "product-exec")]
            if idx == T_SHELL {
                let task = &mut tasks[T_SHELL];
                // **`KT-422c`** — ELF đến từ **U-mode FS** qua `EXEC_DATA` (shell đọc `OP_CAT` rồi
                // chuyển từng khối 24 B); kernel **không** còn đọc tệp (`vifast-fs` đã rời kernel).
                // **`KT-417k` (`P0-1`)** — hai bước **tách rời**: `poll` chỉ nhận/kiểm dạng/giải mã
                // trong **một** vùng găng; `run` (đọc FS + `exec`) chạy **ngoài** khoá (lồng = deadlock).
                let poll = core_bridge::with_machine(|m| {
                    proc_exec::poll(m, &rig.exec, rig.tcb_obj[T_KERN], rig.ep_slot[3])
                });
                let outcome = match poll {
                    proc_exec::Poll::Empty => proc_exec::Outcome::Empty,
                    proc_exec::Poll::Replied(code) => proc_exec::Outcome::Failed(code),
                    proc_exec::Poll::Error => proc_exec::Outcome::Error,
                    proc_exec::Poll::Run { bytes } => proc_exec::run(
                        bytes,
                        &mut task.loaded,
                        SLOT_SHELL,
                        exec_untyped,
                        rig.tcb[T_SHELL],
                        &mut task.tf,
                        rig.tcb_obj[T_KERN],
                        rig.ep_slot[3],
                        rig.root,
                    ),
                };
                match outcome {
                    proc_exec::Outcome::Empty => {}
                    proc_exec::Outcome::Executed(done) => {
                        svc.execs += 1;
                        // **`KT-425`** — nạp namesrv **một lần** ngay sau `exec` đầu tiên (trước
                        // lượt đầu của ảnh mới).
                        #[cfg(feature = "product-fs")]
                        ns.after_exec(rig.root, fs_ram_cap, fs_cnode);
                        let report = done.report;
                        let shown = core::str::from_utf8(&done.path[..done.path_len as usize])
                            .unwrap_or("?");
                        let mut w = PlatformWriter(platform);
                        let _ = writeln!(
                            w,
                            "# product exec: path={} src=fs bytes={} pid={} tcb={} old_entry=0x{:x} new_entry=0x{:x} old_vspace={} new_vspace={} freed_frames={} new_pages={} frames={}->{} objects={}->{} caps={}->{} mappings={}->{} check={}",
                            shown,
                            done.bytes,
                            report.pid,
                            report.tcb,
                            report.old_entry,
                            report.new_entry,
                            report.old_vspace,
                            report.new_vspace,
                            report.freed_frames,
                            report.new_pages,
                            report.before.frames,
                            report.after.frames,
                            report.before.objects,
                            report.after.objects,
                            report.before.caps,
                            report.after.caps,
                            report.before.mappings,
                            report.after.mappings,
                            report.check_ok as u8
                        );
                        // **`KT-428`/`KT-429`** — bundle cap của **mọi** ảnh `exec` (ô root +
                        // TCB/SC dự phòng) + ngân sách `mappings` **sau** bundle (`MAX_MAPPINGS`
                        // là trần cứng nên mỗi lần `exec` phải thấy số thật).
                        let counts = vifast_plat_riscv64::obj::layer().counts();
                        let mut w = PlatformWriter(platform);
                        let _ = writeln!(
                            w,
                            "# product exec bundle: path={} vspace={} ipc={} buf={} tcb={} sc={} buf_va=0x{:x} ok={} err={} step={} mappings={} objects={} frames={} caps={}",
                            shown,
                            proc_exec::EXEC_VSPACE_SLOT,
                            proc_exec::EXEC_IPC_SLOT,
                            proc_exec::EXEC_BUF_SLOT,
                            proc_exec::EXEC_TCB_SLOT,
                            proc_exec::EXEC_SC_SLOT,
                            proc_exec::DATA_FRAME_VA,
                            (done.bundle == 1) as u8,
                            done.bundle_err,
                            done.bundle_step,
                            counts.mappings,
                            counts.objects,
                            counts.frames,
                            counts.caps
                        );
                    }
                    proc_exec::Outcome::Failed(code) => {
                        // Bằng chứng: ngân sách object/mapping còn lại lúc `exec` hỏng (nút thắt
                        // ảnh `product-all`); **`KT-433`**: `name=` cho mã lỗi có tên.
                        let counts = vifast_plat_riscv64::obj::layer().counts();
                        let mut w = PlatformWriter(platform);
                        let _ = writeln!(
                            w,
                            "# product exec: err={code} name={} mappings={} frames={} objects={} caps={} vspaces={}",
                            proc_exec::err_name(code),
                            counts.mappings,
                            counts.frames,
                            counts.objects,
                            counts.caps,
                            counts.vspaces
                        );
                    }
                    proc_exec::Outcome::Error => fail(platform, "exec: loi IPC noi bo"),
                }
            }
        }
        // **`KT-434`** — **lượt chạy cho TCB con**: `proc_exec` cấp cặp `Tcb`+`SC` dự phòng (ô
        // 42/44) cho ảnh `exec`; sau `Tcb.Resume` nó `Running` nhưng vòng chính chỉ `turn`
        // procsrv/shell/fs/netsrv ⇒ luồng con của `u1b-demo` không có lượt nào và
        // `thread::join` chờ mãi (`Deadlock`). **Một** lượt ngắn ở đây là đủ; 0 cap/0 mapping mới
        // (TCB/SC của bundle, `sp` trong trang stack đã map — [`CHILD_STACK_TOP`]).
        #[cfg(feature = "product-exec")]
        if shell_code.is_none() && svc.execs > 0 {
            let spare = core_bridge::with_machine(|m| {
                m.cap_at(rig.root, proc_exec::EXEC_TCB_SLOT)
                    .ok()
                    .and_then(|cap| m.cap_obj(cap).ok())
                    .and_then(|obj| m.tcb_state(obj).ok().map(|state| (obj, state)))
            });
            let run = match spare {
                // Vừa `Tcb.Resume` (core đặt `Running{hart}`) — chạy **luôn**, không transition.
                Some((tcb_obj, TcbState::Running { .. })) => Some(tcb_obj),
                // Con đã `Yield` ở lượt trước (`Ready`): chuyển `Running` như `turn` của ảnh chính.
                Some((tcb_obj, TcbState::Ready)) if child_live => core_bridge::with_machine(|m| {
                    m.transition_tcb(tcb_obj, NonReadyTarget::Running { hart: 0 })
                        .ok()
                        .map(|()| tcb_obj)
                }),
                _ => None,
            };
            if let Some(tcb_obj) = run {
                if !child_live {
                    child_tf = TrapFrame::zeroed();
                    child_tf.x[REG_SP] = CHILD_STACK_TOP;
                    child_live = true;
                }
                user::set_active_slot(SLOT_SHELL);
                user::bind_core_tcb(tcb_obj);
                let stop = user::run_task(&tasks[T_SHELL].loaded, &mut child_tf);
                child_tf = user::saved_tf();
                // **`KT-471`** — ngắt timer có thể **đổi ngữ cảnh ngay trong trap**: lượt
                // `run_task` này có thể kết thúc vì **tác vụ khác** (vd `shell` được `dispatch`
                // chọn sau khi TCB con bị cắt lượt). Ghi sổ **đúng TCB đã dừng** thay vì đoán
                // theo lượt gọi — nếu không, `Exit` của shell bị hiểu thành của TCB con.
                let stopped = user::stop_tcb();
                if stopped != Some(tcb_obj) {
                    child_live = false;
                    match stop {
                        Stop::Exit { code } => {
                            let mut w = PlatformWriter(platform);
                            let _ = writeln!(
                                w,
                                "# product preempt: tcb={} stopped={} stop={} code={}",
                                tcb_obj,
                                stopped.map(|tcb| tcb as i64).unwrap_or(-1),
                                stop_name(Some(stop)),
                                code
                            );
                            shell_code = Some(code);
                        }
                        Stop::Fault => fail(platform, "u-mode fault trong pha shell (preempt)"),
                        _ => {}
                    }
                } else if stop == Stop::Yield {
                    core_bridge::with_machine(|m| {
                        let _ = m.tcb_yield(tcb_obj);
                    });
                } else {
                    // `Exit` (hoặc lỗi đã PANIC trong trap): lượt spawn này xong; `join` của ảnh
                    // đọc cờ exit rồi thu hồi slot — **không** đụng cap TCB/SC của bundle.
                    child_live = false;
                    let mut w = PlatformWriter(platform);
                    let _ = writeln!(
                        w,
                        "# product thread: tcb={} sp=0x{:x} parent_sp=0x{:x} stop={} code={}",
                        tcb_obj,
                        CHILD_STACK_TOP,
                        tasks[T_SHELL].tf.x[REG_SP],
                        stop_name(Some(stop)),
                        stop_code(Some(stop))
                    );
                }
            } else {
                child_live = false;
            }
        }

        #[cfg(feature = "product-fs")]
        if let (Some(task), Some(tcb_obj)) = (fs_task.as_mut(), fs_tcb) {
            if !task.exited {
                match turn(task, tcb_obj) {
                    Some(Stop::Exit { code }) => fs_exit = Some(code),
                    Some(Stop::Fault) => fs_exit = Some(u64::MAX),
                    Some(Stop::Halt { .. }) => fs_exit = Some(u64::MAX - 1),
                    Some(Stop::Yield) | Some(Stop::Blocked(_)) | Some(Stop::Preempt) | None => {}
                }
            }
        }
        #[cfg(feature = "product-fs")]
        ns.serve();
        // **`KT-421c`** — một lượt `netsrv` U-mode (DHCP → ping → `socket.vidl` → `Exit` trong
        // **một** lượt `turn`); fault/halt chỉ ghi nhận (net là năng lực phụ như probe PCI).
        #[cfg(all(feature = "product-net", not(feature = "mut-no-netsrv")))]
        if let (Some(task), Some(net_rig)) = (net_task.as_mut(), net_rig.as_ref()) {
            if shell_code.is_none() && !task.exited {
                match turn(task, net_rig.tcb_obj) {
                    Some(Stop::Exit { code }) => net_exit = Some(code),
                    Some(Stop::Fault) => net_exit = Some(u64::MAX),
                    Some(Stop::Halt { .. }) => net_exit = Some(u64::MAX - 1),
                    Some(Stop::Yield) | Some(Stop::Blocked(_)) | Some(Stop::Preempt) | None => {}
                }
            }
        }
        // **`KT-449`** — lấy mẫu đỉnh mapping **sau** mọi lượt dịch vụ của vòng này.
        #[cfg(feature = "profile-general")]
        {
            let live = vifast_plat_riscv64::obj::layer().counts().mappings;
            if live > mappings_peak {
                mappings_peak = live;
            }
        }
        if let Some(code) = shell_code {
            // **`KT-471`** (`D2-321`, Tường #2a) — bằng chứng **đo được** của ngắt timer preemption
            // thật (in cả khi 0 để runner phân biệt "không có ca" với "ca chạy mà không cắt").
            {
                let mut w = PlatformWriter(platform);
                let _ = writeln!(
                    w,
                    "# preempt: u_timer={} preempt_u_count={} switch={} ret={} refuse={}",
                    user::preempt::u_timer_count(),
                    user::preempt::preempt_u_count(),
                    user::preempt::preempt_u_switch(),
                    user::preempt::preempt_u_return(),
                    user::preempt::preempt_u_refuse()
                );
            }
            // **`KT-473b`** (`D2-324` Đợt 3c) — probe SMP của U-mode: `u_harts` = số hart **thật sự**
            // đã `sret` xuống U-mode (bitmask `USER_TASK` của hart), `next` = TCB `dispatch` chọn ở
            // lần cắt lượt gần nhất (`-1` ⇔ chưa cắt lượt lần nào). Đo đỏ-trước trên `-smp 2`:
            // `u_harts=1 switch=0 refuse=1` — chỉ tiêu `u_harts>=2 switch>=1 refuse=0` là của
            // **`KT-473c`** (per-hart hoá + priority; `KT-473b` không chạm `switch`).
            {
                let next = user::preempt::last_next().map_or(-1i64, |tcb| i64::from(tcb));
                let mut w = PlatformWriter(platform);
                let _ = writeln!(
                    w,
                    "# smp: u_harts={} switch={} u_timer={} preempt={} ret={} refuse={} next={}",
                    user::u_hart_count(),
                    user::preempt::preempt_u_switch(),
                    user::preempt::u_timer_count(),
                    user::preempt::preempt_u_count(),
                    user::preempt::preempt_u_return(),
                    user::preempt::preempt_u_refuse(),
                    next
                );
            }
            // **`KT-473b`** — `# perhart: base=… stride=… bytes=…` của vùng NOLOAD `.perhart`
            // (địa chỉ linker thật). `bytes>0` ⇔ per-hart static đã nằm trong `.perhart` (`.bss`
            // **không** phình); `stride` = bước `USER_KERNEL_CTX` mà asm dùng (`slli t1, tp, 7`).
            {
                let (base, bytes) = user::perhart_range();
                let mut w = PlatformWriter(platform);
                let _ = writeln!(
                    w,
                    "# perhart: base=0x{base:x} stride={} bytes={bytes}",
                    user::PERHART_CTX_STRIDE
                );
            }
            // **`KT-473`** (`D2-321`, Tường #7) — bằng chứng **đo được** của TLB shootdown liên hart
            // thật: `shootdowns` > 0 ⇔ đường `ArchVmOps::flush` đã phát IPI; `tlb_shootdown_acks`
            // > 0 ⇔ hart khác đã `sfence` + ack. In cả khi 0 để runner phân biệt "không có ca" với
            // "ca chạy mà không ack".
            {
                let ev = vifast_plat_riscv64::tlb::flush_evidence();
                let mut w = PlatformWriter(platform);
                let _ = writeln!(
                    w,
                    "# tlb: remote={} shootdowns={} targets={} tlb_shootdown_acks={} timeouts={} busy={}",
                    ev.armed as u8,
                    ev.shootdowns,
                    ev.targets,
                    ev.acks,
                    ev.timeouts,
                    ev.busy
                );
            }
            // Cho procsrv nhận `FAULT_EXIT` của shell và in `# proc: recv exit` trước khi tắt:
            // core chỉ ghi `Tcb.last_fault` **sau** lượt `NBRecv` (D2-25) — lượt 1 xếp hàng, lượt
            // 2 mới thấy `last_fault` (log `kt77b-smoke3.log`), nên chạy tới `faults >= 1`.
            for _ in 0..6 {
                if !tasks[T_PROCSRV].exited {
                    let task = &mut tasks[T_PROCSRV];
                    let _ = turn(task, rig.tcb_obj[T_PROCSRV]);
                }
                core_bridge::with_machine(|m| service(m, &mut rig, &mut svc));
                if svc.faults >= 1 && svc.shell_exit_core.is_some() {
                    break;
                }
            }
            let (head, tail, used, _) = uart_console::ring_stats();
            let stats = uart_console::stats();
            let mut w = PlatformWriter(platform);
            let _ = writeln!(
                w,
                "# product halt: shell_exit={} fault_seen={} events={} ps_replies={} ps_n={} kill_suspend={} proc_up={} rx_windows={} rx_irqs={} rx_bytes={} rx_late={} ring_used={} ring_head={} ring_tail={} ring_ok={}",
                code,
                svc.faults,
                svc.events,
                svc.ps_replies,
                svc.ps_n,
                svc.kill_ok as u8,
                svc.procsrv_up as u8,
                windows,
                irqs,
                stats.bytes,
                late_bytes,
                used,
                head,
                tail,
                uart_console::ring_check() as u8
            );
            #[cfg(feature = "product-net")]
            {
                let mut w = PlatformWriter(platform);
                let _ = writeln!(
                    w,
                    "# product halt net: u-mode_exit={} device={} ran={}",
                    net_exit.map(|code| code as i64).unwrap_or(-1),
                    net_device as u8,
                    net_task.is_some() as u8
                );
            }
            #[cfg(any(feature = "product-fs", feature = "product-net"))]
            {
                let mut w = PlatformWriter(platform);
                // **`KT-474b`** — bằng chứng **đo** của đường ngắt thật ở vòng chạy chính:
                // `irq_wakes` > 0 ⇔ có driver U-mode được đánh thức **bởi ngắt thật** (không
                // phải bằng vòng poll); `driver_irq` = số `IrqHandler` còn sống (bind thành công).
                let (handlers, row) = crate::proc_irq::first_handler();
                let _ = writeln!(
                    w,
                    "# irq drivers: windows={} irq_wakes={} deadlines={} handlers={} line={} delivered={} acked={} enabled={}",
                    dev_irq.windows,
                    dev_irq.wakes,
                    dev_irq.deadlines,
                    handlers,
                    row.line,
                    row.delivered,
                    row.acked,
                    u8::from(row.enabled)
                );
            }
            #[cfg(feature = "product-fs")]
            {
                let mut w = PlatformWriter(platform);
                let _ = writeln!(
                    w,
                    "# product halt fs: u-mode_exit={} device={} ran={}",
                    fs_exit.map(|code| code as i64).unwrap_or(-1),
                    fs_device as u8,
                    fs_task.is_some() as u8
                );
            }
            #[cfg(feature = "product-fs")]
            ns.halt();
            #[cfg(feature = "product-exec")]
            {
                let mut w = PlatformWriter(platform);
                let _ = writeln!(w, "# product halt exec: execs={}", svc.execs);
            }
            // **`KT-449`** (`D2-314`) — dòng bằng chứng **bắt buộc** của ảnh `product-general`:
            // `bytes` = `size_of::<Machine<UntypedStore, NoopObserver>>()` thật trong
            // `.corespace`; `mappings_peak` = **đo** (mẫu sau khối nạp + mỗi vòng chính);
            // `untypeds` = số slot đang dùng. `ok=1` chỉ khi đỉnh **vượt trần Mission 64**,
            // không vượt trần General, và `netsrv` **không** thoát (`net_exit = None`).
            #[cfg(all(feature = "profile-general", feature = "product-net"))]
            {
                let counts = vifast_plat_riscv64::obj::layer().counts();
                let bytes = vifast_plat_riscv64::core_bridge::CORE_STATIC_BYTES;
                let mission_cap = vifast_core::vm::MAX_MAPPINGS;
                let general_cap = vifast_core::store::GENERAL_MAX_MAPPINGS;
                let ok = mappings_peak > mission_cap
                    && mappings_peak <= general_cap
                    && counts.untypeds <= vifast_core::store::GENERAL_MAX_UNTYPEDS
                    && bytes == core::mem::size_of::<vifast_plat_riscv64::KernelMachine>()
                    && net_exit.is_none();
                let mut w = PlatformWriter(platform);
                let _ = writeln!(
                    w,
                    "# general: model=machine_untyped bytes={} mappings_peak={} untypeds={} ok={}",
                    bytes, mappings_peak, counts.untypeds, ok as u8
                );
            }
            platform.halt(0)
        }
        if platform.now_ticks().wrapping_sub(start) > WATCHDOG_SECS * platform.timebase_hz() {
            fail(platform, "watchdog: shell khong thoat");
        }
    }
}
