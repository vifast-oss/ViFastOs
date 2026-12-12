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
use core::sync::atomic::Ordering;

use vifast_core::{CapId, TcbState};
use vifast_core::{
    FaultKind, Message, MessageInfo, NonReadyTarget, ObjId, ObjType, SlotRef, SuspendMode,
};
use vifast_plat_common::{Platform, PlatformWriter};
// **`KT-473c`** — khoá chuyển `Task` của `procsrv` sang hart phụ (`vifast-sync`, không `unsafe`
// trong crate ảnh — D2-17).
use vifast_sync::McsLock;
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

/// **`KT-473c`** (`D2-324`) — hart **khác hart boot** đầu tiên đang online: nơi `procsrv` chạy
/// trên `-smp 2/4` để hai hart cùng `sret` xuống U-mode (`u_harts >= 2`). `None` ⇔ chỉ một hart
/// online (đường `-smp 1`, hoặc bring-up thiếu hart — khi đó giữ hành vi một-hart cũ).
pub(crate) fn ap_hart() -> Option<usize> {
    let mask =
        vifast_plat_riscv64::smp::online_mask() & !(1u64 << vifast_plat_riscv64::smp::boot_hart());
    if mask == 0 {
        None
    } else {
        Some(mask.trailing_zeros() as usize)
    }
}

/// **`KT-473c`** — hart cho `procsrv` của ảnh **`product-smp`** (hart AP khi `-smp 2/4`).
/// Ảnh khác **luôn** `None` ⇒ mọi home = hart boot, 0 đổi hành vi/byte của đường cũ.
pub(crate) fn procsrv_ap_hart() -> Option<usize> {
    if cfg!(feature = "product-smp") && !cfg!(feature = "smp-single-hart") {
        ap_hart()
    } else {
        None
    }
}

/// **`KT-473c`** — `Task` + object TCB của `procsrv` khi nó chạy trên hart phụ.
///
/// Vì sao `static` + khoá: `proc_boot::boot` dựng `Task` trên stack của BSP (`proc_rt::run`);
/// hart phụ phải chạy **đúng** `Task` đó (cùng `loaded`/`tf`). Chỉ **một** hart dùng khoá này
/// (`run_hart` của hart `procsrv`), BSP không chạm nữa (vòng BSP bỏ `procsrv` khi nó ở AP) ⇒
/// khoá không tương tranh, mục đích là chuyển quyền sở hữu an toàn (`Send`).
static PROCSRV_RT: McsLock<Option<(Task, ObjId)>> = McsLock::new(None);

/// **`KT-473c`** — runtime đã dựng xong (`Boot` đã vào static, timer/TLB đã arm): hart phụ chờ
/// cờ này rồi mới `dispatch` (trước đó chỉ `park`/drain IPI).
static RT_READY: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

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
///
/// `Copy` (`KT-473c`): `Task` của `procsrv` được **chuyển** sang static cho hart phụ
/// ([`PROCSRV_RT`]) — mọi trường đều là dữ liệu thuần (`LoadedInit`/`TrapFrame` đã `Copy`); bản
/// sao còn lại trong `tasks` chỉ được đánh dấu `exited`, **không** `release()` hai lần.
#[derive(Clone, Copy)]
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
    /// **`KT-436b`** — đặt `sp` + entry (`proc_netsrv::boot`).
    pub(crate) fn prime(&mut self) {
        self.tf.x[REG_SP] = user::USER_STACK_TOP;
        self.tf.sepc = self.loaded.entry;
    }

    #[cfg(all(feature = "product-net", not(feature = "profile-general")))]
    pub(crate) fn release(&mut self) {
        self.loaded.release();
    }
}

/// Cap/slot kernel dựng cho procsrv/shell — bố cục slot lấy từ [`crate::proc_abi`] (**KT-420e**).
pub(crate) struct Rig {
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
        crate::proc_power::grant_shell_power(m, root); // KT-726/D2-362: cap PowerControl ô 52
                                                       // **`KT-473c`** (`D2-324`) — home/affinity **trước** `start_tcb`: `TcbCore::EMPTY` có
                                                       // `home = 0`/`affinity = 1`, nên gọi `start_tcb` trước thì TCB đã `Ready` và nằm trong
                                                       // hàng hart 0; `tcb_set_home` sau đó chỉ hoạt động khi `Ready` (gỡ + xếp lại) nhưng
                                                       // `Running{hart}` cấm đổi home (`KT-29`) ⇒ sai thứ tự là `IllegalOperation` **im lặng**
                                                       // ở chỗ `expect` không bắt. Đặt **affinity (mask online) rồi home (hart boot/AP)** trước
                                                       // khi `start_tcb`.
                                                       //
                                                       // Ưu tiên khi `-smp 2/4` (chỉ ảnh `product-smp`): `procsrv` chạy trên hart **khác hart
                                                       // boot** (`procsrv_ap_hart`), shell/`fs`/`namesrv`/`netsrv` giữ hart boot — hai hart cùng
                                                       // `sret` xuống U-mode là chỉ tiêu `u_harts >= 2`. `-smp 1`/ảnh khác: mọi home = hart boot
                                                       // (hành vi cũ, 0 đổi byte).
        let boot_hart = vifast_plat_riscv64::smp::boot_hart();
        let online = vifast_plat_riscv64::smp::online_mask();
        // Mask **tạm** cho lần `tcb_set_affinity` đầu: `TcbCore::EMPTY` có `home = 0`, mà
        // `tcb_set_affinity` đòi mask chứa **home hiện tại** ⇒ mask đầu phải chứa cả hart boot
        // (0) lẫn hart đích. Sau `tcb_set_home` mới thu hẹp còn đúng một hart.
        let all_online = if online != 0 {
            online
        } else {
            1u64 << boot_hart
        };
        let procsrv_hart = procsrv_ap_hart().unwrap_or(boot_hart);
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
            // **`KT-473c`** — thứ tự **bắt buộc**: `affinity` trước, `home` sau, `start_tcb` cuối.
            //
            // `affinity` = **đúng một hart** (hart home): `dispatch` của hart phụ chạy
            // `push_step` (cân tải của model) và sẽ **di trú** TCB `Ready` cuối hàng sang hart
            // đang `idle` khác nếu `affinity` cho phép. Trên ảnh này chỉ hart boot và hart AP có
            // vòng lập lịch (hart 2/3 của `-smp 4` chỉ drain IPI), nên di trú sẽ đổi `home`
            // trong khi vòng BSP vẫn `turn` bằng `Running{hart boot}` ⇒ `IllegalOperation` im
            // lặng. Vì vậy mask **một bit** — vẫn thoả `affinity & home != 0`.
            let home = if i == T_PROCSRV {
                procsrv_hart
            } else {
                boot_hart
            };
            m.tcb_set_affinity(tcb[i], all_online)
                .expect("KT-473c: affinity (tam, chua home cu)");
            m.tcb_set_home(tcb[i], home as u16).expect("KT-473c: home");
            // Thu hẹp sau khi `home` đã đúng (mask chứa `home` mới) — chặn `push_step` di trú.
            m.tcb_set_affinity(tcb[i], 1u64 << home)
                .expect("KT-473c: affinity (thu hep)");
            // **`KT-471`** (`D2-321`, Tường #2a) — budget **đếm theo tick ngắt timer** (10 ms/tick):
            // `8` tick = 80 ms CPU mỗi chu kỳ 1 s. Tác vụ `loop {}` cạn lượt ⇒ ngắt timer
            // `preempt_current` + `dispatch`; tác vụ bình thường (shell/procsrv chặn IPC) không
            // bao giờ chạm biên. `budget ≤ period` giữ nguyên bất biến `check_budget`.
            m.sched_control_configure(ctl, sc[i], 8, 1_000_000_000)
                .expect("KT-77b: SC");
            m.set_sched_params(tcb[i], Some(sc[i]))
                .expect("KT-77b: sched params");
            m.tcb_set_priority(tcb[i], 5, 10).expect("KT-77b: priority");
            // **`KT-473c`** — ảnh `product-smp`: **không** `start_tcb` cho `T_VICTIM`/`T_KERN`.
            // Lý do: chúng là TCB "giữ chỗ" **không có ảnh U-mode**; `Ready` vĩnh viễn + budget
            // đầy ⇒ `dispatch` chọn chúng khi shell bị cắt lượt, `preempt::switch_to` không có
            // khe đăng ký ⇒ `refuse++` (đúng lỗi `refuse=1` của recon `KT-471`). Ảnh khác giữ
            // nguyên hành vi cũ (start cả 4 — `ps`/`kill` của ảnh sản phẩm cũ vẫn thấy chúng).
            #[cfg(feature = "product-smp")]
            let should_start = i == T_PROCSRV || i == T_SHELL;
            #[cfg(not(feature = "product-smp"))]
            let should_start = true;
            if should_start {
                m.start_tcb(tcb_obj[i]).expect("KT-77b: Ready");
            }
        }
        // **`KT-474c`** (`D2-327`) — shell chờ **UART RX thật** bằng `Notification` (chỉ ảnh
        // `profile-general`; Mission không cấp ⇒ shell Mission 0 đổi byte).
        #[cfg(feature = "profile-general")]
        crate::proc_irq::grant_shell_notification(m, root, us, tcb_obj[T_SHELL]);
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
    if let Ok(Some((pid, FaultKind::Exit { code }))) = m.take_last_fault(rig.tcb_obj[T_PROCSRV]) {
        let words = [u64::from(pid), code, 0, 0];
        let _ = m.nb_send(rig.tcb_obj[T_KERN], rig.ep_slot[0], msg(FAULT_EXIT, &words));
        if pid == rig.tcb_obj[T_SHELL] {
            svc.shell_exit_core = Some(code);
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
/// **`Q-12`** (`KT-731`) — tên/mã [`Stop`] và bốn dòng evidence lúc halt nay ở
/// [`crate::proc_ev`] (dời **nguyên văn** để `proc_rt.rs` còn dư dòng cho call-site `spawn`;
/// trần R1 1.500 dòng/tệp). Đường dẫn `crate::proc_rt::{stop_name, stop_code}` **giữ nguyên**.
// Ảnh không `product-exec` không dùng hai hàm này **trong tệp này** (chỉ `proc_boot`/`proc_irq`
// dùng qua đường dẫn cũ) ⇒ `allow(unused_imports)`, cùng khuôn `KT-435b` cho `stop_*`.
#[allow(unused_imports)]
pub(crate) use crate::proc_ev::{stop_code, stop_name};

/// **`KT-473c`** — ghim `home`/`affinity` của TCB về **một** hart khi TCB còn `Ready`.
///
/// Vì sao cần: các module phụ (`fs_qemu`, `netsrv`, `namesrv`, probe, device srv) dựng TCB với
/// `home = 0` mặc định và `start_tcb` **trước** khi ai gọi `turn()`; nếu hart boot ≠ 0 (`-smp 4`,
/// OpenSBI có thể chọn 1/2/3), vòng BSP `turn()` trên hart thật sẽ `IllegalOperation`
/// (`home != hart`), còn `dispatch` của hart AP có thể nhặt TCB đó trước và để nó `Running` trên
/// hart sai. Hàm này tìm **self-cap** `TCB_SLOT_SELF` trong cspace của TCB (mọi server phụ đều
/// đặt cap này), rồi `affinity` tạm (mask online, chứa home cũ 0) → `home = target` → thu hẹp
/// `affinity` còn một hart. Trả `false` ⇔ không tìm được self-cap/TCB không `Ready` (ảnh ktest
/// dựng TCB bằng cspace gốc) — caller giữ hành vi cũ.
pub(crate) fn pin_tcb_home(
    m: &mut vifast_plat_riscv64::KernelMachine,
    tcb_obj: ObjId,
    target: usize,
) -> bool {
    let Ok(info) = m.tcb_info_obj(tcb_obj) else {
        return false;
    };
    if info.home as usize == target {
        return true;
    }
    if info.state != TcbState::Ready {
        return false;
    }
    let Some(cspace) = info.cspace else {
        return false;
    };
    let self_slot = SlotRef::new(cspace, crate::proc_abi::TCB_SLOT_SELF);
    let Ok(self_cap) = m.cap_at(cspace, crate::proc_abi::TCB_SLOT_SELF) else {
        return false;
    };
    if m.cap_obj(self_cap).ok() != Some(tcb_obj) {
        return false;
    }
    let online = vifast_plat_riscv64::smp::online_mask();
    let mask = if online != 0 { online } else { 1u64 << target };
    if m.tcb_set_affinity(self_slot, mask).is_err()
        || m.tcb_set_home(self_slot, target as u16).is_err()
    {
        return false;
    }
    let _ = m.tcb_set_affinity(self_slot, 1u64 << target);
    true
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
    // **`KT-473c`** — `Running{hart}` phải là **hart đang chạy** (bất biến `home == hart` của
    // `KT-29`) **và** `home` của TCB phải nằm trên hart đó. Trước `KT-473c` mã cứng `hart: 0`:
    // đúng khi hart boot = 0, nhưng OpenSBI có thể chọn hart boot 1/2/3 trên `-smp 4` (đo ở
    // `KT-473b`) — khi đó `turn()` chạy vật lý trên hart 2 mà model ghi `Running{0}`. Các module
    // phụ (`fs_qemu`/`netsrv`/`namesrv`/probe/device srv) dựng TCB với `home` mặc định **0**,
    // nên chỉ đổi `hart` thành `hart_index()` sẽ làm `transition_tcb` trả `IllegalOperation`
    // (đo được: `-smp 4` boot=2 ⇒ `probe_stop=none`, `fs khong san sang`).
    //
    // Vì vậy: nếu `home` lệch hart đang chạy **và** tìm được self-cap của TCB (ô
    // `TCB_SLOT_SELF` của cspace riêng), **ghim** `home` về hart này trước khi chuyển trạng
    // thái: affinity tạm (mask online — chứa cả home cũ 0 lẫn hart mới) → `home = hart` → thu
    // hẹp affinity còn một hart (chặn `push_step` di trú). Không tìm được self-cap (ảnh ktest
    // dựng TCB bằng cspace gốc) ⇒ giữ nguyên `home` cũ, tức **đúng hành vi trước `KT-473c`**
    // (`Running{0}`) — 0 đổi ngữ nghĩa đường ktest.
    let hart = vifast_plat_riscv64::smp::hart_index();
    let target = core_bridge::with_machine(|m| {
        if pin_tcb_home(m, tcb_obj, hart) {
            hart as u16
        } else {
            // Fallback = hành vi **trước `KT-473c`**: model ghi `Running{home}` (home mặc định 0)
            // cho TCB không tìm được self-cap — đường ktest muốn y hệt cũ.
            m.tcb_info_obj(tcb_obj).map(|i| i.home).unwrap_or(0)
        }
    });
    let entered = core_bridge::with_machine(|m| {
        m.transition_tcb(tcb_obj, NonReadyTarget::Running { hart: target })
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
// **`KT-685`** — bỏ nhãn `product-input`: ảnh đó chạy `proc_irq::run_device_srv_irq` nên hàm này
// không có nơi gọi (clippy `-D warnings` lượt `--features product-input` ĐO được `dead_code`).
// `product-gpu-input` **giữ**: `proc_gpu::run_product` gọi nó.
#[cfg(any(
    feature = "product-rng",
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

/// **`KT-473c`** (`D2-324`) — hart **thứ cấp** chờ bao lâu mỗi lượt khi không có TCB để chạy
/// (timebase tick): 1 ms — đủ ngắn để không trễ hạn watchdog, đủ dài để không quay BKL liên tục.
const IDLE_WAIT_TICKS: u64 = vifast_plat_riscv64::timer::TIMEBASE_HZ / 1_000;

/// **`KT-473c`** (`D2-324`) — vòng chạy U-mode của hart **thứ cấp** (gọi từ
/// `rust_secondary_main` thay `park_forever`).
///
/// # Việc của nó
///
/// 1. Chờ BSP phát `smp::release()` (runtime `Boot`/rig/timer/TLB đã dựng xong) và [`RT_READY`].
/// 2. Arm nguồn ngắt **của hart này**: `timer::init` (SBI TIME) + `sie.STIE`, đóng external,
///    `sie.SSIE` (TLB shootdown vào được U-mode — brief §6).
/// 3. Nếu là hart **giữ `procsrv`** (`procsrv_ap_hart()`, tức `-smp 2/4` của ảnh `product-smp`):
///    lập lịch bằng **`Machine::dispatch(hart)`** — core tự `preempt_current` + chọn TCB có
///    budget + `Running{hart}`; chạy **`user::run_task`** với `Task` của `procsrv`; áp
///    `apply_ipc_return` khi nó vừa được đánh thức; ghi lại `tf`/`blocked` sau lượt.
/// 4. Hart **không** giữ tác vụ (vd `-smp 4`: hart 2/3): chỉ `ipi::drain_current()` — vẫn online,
///    vẫn ack `TlbFlush` của hart khác, nhưng không tranh BKL (không làm chậm đường đo).
///
/// # Vì sao không dùng `turn()` ở đây
///
/// `turn()` chuyển `Running{hart:0}` cứng và chạy **đúng** `Task` truyền vào — không phải
/// "hart tự chọn TCB". Trên hart phụ, đường đúng là `dispatch(hart)` của **core** (một nguồn
/// quyết định lập lịch), rồi mới `run_task`. `turn()` giữ cho BSP/ktest/pager (đường một-hart).
pub fn run_hart(platform: &Riscv64Virt, hart: usize) -> ! {
    // **`KT-473c`** — chờ `release` **có drain IPI**: BSP có thể phát `TlbFlush` trong lúc boot
    // (kernel vspace `active_on` đã gồm hart này sau `secondary_setup`); chờ spin thuần với
    // `SIE = 0` thì không ack ⇒ `timeouts > 0` oan (đo được 1/6 lần boot `-smp 4`). `enable_ipi`
    // chỉ bật `sie.SSIE`; trap chỉ đến khi `SIE = 1`, nên vòng dưới **chủ động** `drain_current`.
    vifast_plat_riscv64::ipi::enable_ipi();
    let wait_start = vifast_plat_riscv64::timer::now_ticks();
    while !vifast_plat_riscv64::smp::released() {
        let _ = vifast_plat_riscv64::ipi::drain_current();
        if vifast_plat_riscv64::timer::now_ticks().wrapping_sub(wait_start)
            > vifast_plat_riscv64::smp::ONLINE_TIMEOUT_TICKS
        {
            break;
        }
        core::hint::spin_loop();
    }
    if !vifast_plat_riscv64::smp::wait_release(0) {
        // BSP chưa phát pha (ảnh không dùng runtime này / bring-up hỏng) — park như cũ.
        vifast_plat_riscv64::park_forever()
    }
    while RT_READY.load(Ordering::Acquire) == 0 {
        let _ = vifast_plat_riscv64::ipi::drain_current();
        core::hint::spin_loop();
    }
    // Ngữ nghĩa đa nhiệm + timer preemption + nguồn ngắt **per hart** (xem đầu hàm).
    user::enable_multitask(true);
    user::preempt::arm(true);
    let _timer_arm = vifast_plat_riscv64::timer::init();
    vifast_plat_riscv64::plic::disable_external();
    let _ = vifast_plat_riscv64::ipi::enable_ipi();
    if procsrv_ap_hart() != Some(hart) {
        // Không có tác vụ U-mode nào home ở hart này: online + ack TLB, 0 BKL.
        loop {
            let _ = vifast_plat_riscv64::ipi::drain_current();
            core::hint::spin_loop();
        }
    }
    loop {
        let mut slot = PROCSRV_RT.lock();
        let Some((task, tcb_obj)) = slot.as_mut() else {
            drop(slot);
            let _ = vifast_plat_riscv64::ipi::wait_drain(IDLE_WAIT_TICKS, || false);
            continue;
        };
        // **Core quyết định** (D2-83): áp `Wake` cross-hart rồi `dispatch(hart)`. `Busy` (TLB
        // chưa flush) cũng đi đường chờ-drain như "chưa có việc" — không phải lỗi.
        let picked = core_bridge::with_machine(|m| {
            let _ = m.process_mail(hart as u16);
            m.dispatch(hart as u16)
        });
        if let Ok(Some(other)) = picked {
            if other != *tcb_obj {
                // **`KT-473c`** — `dispatch` của hart này nhặt một TCB **không** thuộc hart (vd
                // `fs_qemu`/`namesrv` còn `Ready` với `home = 0` lúc `smp::release`): trả nó về
                // `Ready` (nếu để `Running` thì vòng BSP `turn()` thấy "không Ready" và tác vụ
                // đứng im — đo được ở `-smp 4` boot=2: `probe_stop=none`, `fs khong san sang`),
                // rồi ghim `home` về **hart boot** để vòng BSP nhận lại. Không chạy hộ: `Task`
                // của nó không thuộc hart này.
                core_bridge::with_machine(|m| {
                    let _ = m.tcb_yield(other);
                    let _ = pin_tcb_home(m, other, vifast_plat_riscv64::smp::boot_hart());
                });
                drop(slot);
                continue;
            }
        }
        if !matches!(picked, Ok(Some(tcb)) if tcb == *tcb_obj) {
            drop(slot);
            let _ = vifast_plat_riscv64::ipi::wait_drain(IDLE_WAIT_TICKS, || false);
            continue;
        }
        // Từ đây TCB đã `Running{hart}` (dispatch chuyển). Cùng thân `turn()`: ô bảng dải, TCB
        // danh tính cho syscall/FPU, nửa sau hợp đồng resume IPC, rồi hạ U-mode.
        user::set_active_slot(task.slot);
        user::bind_core_tcb(*tcb_obj);
        if task.blocked {
            task.blocked = false;
            let _ = user::apply_ipc_return(&mut task.tf, *tcb_obj);
        }
        let stop = user::run_task(&task.loaded, &mut task.tf);
        // **`KT-471`** — ngắt timer có thể đổi ngữ cảnh **ngay trong trap**: lượt này có thể kết
        // thúc vì tác vụ khác; chỉ ghi sổ khi TCB đã dừng **đúng** là `procsrv`.
        let stopped = user::stop_tcb();
        task.tf = user::saved_tf();
        if stopped != Some(*tcb_obj) {
            continue;
        }
        match stop {
            Stop::Yield => {
                core_bridge::with_machine(|m| {
                    let _ = m.tcb_yield(*tcb_obj);
                });
            }
            // Server U-mode đang `Recv` chờ request — trạng thái bình thường, không phải lỗi.
            Stop::Blocked(_) => task.blocked = true,
            // Cạn budget (timer preemption đã đưa TCB về `Ready`): lượt sau chạy tiếp.
            Stop::Preempt => {}
            Stop::Exit { .. } | Stop::Halt { .. } | Stop::Fault => {
                drop(slot);
                fail(platform, "procsrv (hart phu) dung bat thuong");
            }
        }
    }
}

/// **`KT-474b`** — mã thoát của phiên khi **pager kết liễu** ứng dụng `exec` lỗi U-mode
/// (`128 + 11` = `SIGSEGV` theo quy ước `sh`); runner ca `--negative pager` neo hằng này trong
/// dòng `# pager: … halt_exit=` và `# product halt: shell_exit=`.
#[cfg(feature = "profile-general")]
pub(crate) const PAGER_FAULT_EXIT: u64 = 139;

/// Chạy shell sản phẩm tới khi shell `Exit` (rồi `halt(0)`) hoặc một bước hỏng (PANIC + halt(1)).
pub fn run(platform: &Riscv64Virt, load_untyped: CapId, core_untyped: ObjId) -> ! {
    // **`KT-474c`** — `release` trước khối nạp (cửa sổ ngắt boot > `ONLINE_TIMEOUT_TICKS`); hart phụ chờ `RT_READY`.
    vifast_plat_riscv64::smp::release();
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
        #[cfg(feature = "product-exec")]
        exec_untyped,
    } = crate::proc_boot::boot(platform, load_untyped, core_untyped);
    let _ = rig.root;
    // **`Q-11`** — **nấc A** hotplug PCIe (không driver): chạy **một lần** sau khối nạp (mọi
    // `pci::init_for` đã xong) và **trước** vòng shell. Không cầu gốc ⇒ dòng fail-closed rồi đi
    // tiếp; có cầu + `device_add` sau marker `# hotplug: wait` ⇒ bằng chứng cầu/BAR/MMU. Chỉ ảnh
    // có module `pci` của crate arch (fs/net/iommu) mới có đường này.
    #[cfg(any(feature = "product-fs", feature = "product-net", feature = "iommu"))]
    vifast_plat_riscv64::pci_hotplug::probe(platform);
    let mut svc = Svc::default();
    // **`KT-473c`** — `procsrv` có chạy trên hart **khác hart boot** không (`-smp 2/4`, ảnh
    // `product-smp`). Quyết định **một lần** ở đây: `build_rig` đã đặt đúng `home`, vòng BSP bỏ
    // lượt `turn(procsrv)` khi nó ở AP, và `run_hart` của AP sở hữu `Task` qua [`PROCSRV_RT`].
    let procsrv_on_ap = procsrv_ap_hart().is_some();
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
    // **`KT-473c`** — `sie.SSIE = 1`: TLB shootdown từ hart khác phải vào được **cả khi đang ở
    // U-mode** (`sstatus.SIE` của khung U-mode bật bằng `SPIE` — `KT-471`) **và** khi đang chờ
    // BKL ở S-mode. Thiếu `SSIE`, IPI nằm chờ tới lúc hart về S-mode ⇒ `# tlb: timeouts>0`
    // (brief §6). Gọi trên **mỗi** hart (BSP ở đây, AP trong [`run_hart`]).
    let _ = vifast_plat_riscv64::ipi::enable_ipi();
    // **`KT-473c`** — chuyển `Task` của `procsrv` sang static cho hart phụ rồi phát `release()`;
    // `run_hart` chờ [`RT_READY`] nên `Boot`/rig/timer đã sẵn sàng trước `dispatch` đầu tiên.
    if procsrv_on_ap {
        let task = tasks[T_PROCSRV];
        *PROCSRV_RT.lock() = Some((task, rig.tcb_obj[T_PROCSRV]));
        tasks[T_PROCSRV].exited = true;
    }
    RT_READY.store(1, Ordering::Release);
    vifast_plat_riscv64::smp::release();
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
    let mut dev_irq = crate::proc_irq::DeviceIrqStats::default();
    // **`KT-474c`** — bộ đếm UART RX → `Notification` của shell (ảnh General).
    #[cfg(feature = "profile-general")]
    let mut uart_notify = crate::proc_irq::UartNotifyStats::default();
    let mut shell_code: Option<u64> = None;
    // **`KT-434`** — trạng thái lượt chạy của TCB con (`true` ⇔ đã cấp lượt cho **đúng** lần
    // `Tcb.Resume` hiện tại, chưa `Exit`). `child_tf` giữ trapframe của con giữa các lượt.
    #[cfg(feature = "product-exec")]
    let mut child_live = false;
    #[cfg(feature = "product-exec")]
    let mut child_tf = TrapFrame::zeroed();
    // **`Q-12`** (`KT-731`) — **tiến trình con của `spawn`**: `(Task, ObjId)` sống trong vòng
    // chạy này cho tới khi con `Exit`/`Halt`. Vòng chính `turn` nó mỗi vòng (cùng khuôn
    // `fs_qemu`/`netsrv`) — không có lượt thì `wait <pid>` của shell không bao giờ có mã thoát.
    #[cfg(feature = "product-exec")]
    let mut spawn_child: Option<(Task, ObjId)> = None;
    // **`Q-12`** — số lượt `spawn` **thành công** (bằng chứng `# product halt spawn:`).
    #[cfg(feature = "product-exec")]
    let mut spawns = 0u64;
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
            let _ = crate::proc_irq::wait_device_irq(platform, &wait_tcbs[..wait_n], &mut dev_irq);
        }
        // 1) Cửa sổ RX ở S-mode (ngắt thật), rồi đóng trước khi hạ U-mode — xem đầu tệp.
        let (irq, late) = rx_window(platform);
        windows += 1;
        irqs += irq;
        late_bytes += late;
        // **`KT-474c`** — byte vừa vào ring ⇒ phát `Notification` cho shell **ngoài** handler ngắt.
        #[cfg(feature = "profile-general")]
        crate::proc_irq::signal_shell_uart(tasks[T_SHELL].exited, &mut uart_notify);
        // **`KT-473c`** — áp `Wake` mà hart khác đã post vào hộp thư của hart boot (cross-hart
        // wake là **post-only** theo luật 3 của core): không áp thì TCB bị đánh thức trên một
        // hart khác sẽ nằm `BlockedOn*` mãi. Đường một hart trước đây không cần bước này.
        core_bridge::with_machine(|m| {
            let _ = m.process_mail(vifast_plat_riscv64::smp::boot_hart() as u16);
        });
        // 2) Mỗi vòng đúng một lượt procsrv + một lượt shell (round-robin, không scheduler core).
        // **`KT-473c`** — `procsrv` ở hart phụ thì BSP không `turn` nó (nó `Running{hart}` của AP;
        // `turn` dùng `transition_tcb(Running{boot})` sẽ `IllegalOperation`).
        for idx in [T_PROCSRV, T_SHELL] {
            if idx == T_SHELL && shell_code.is_some() {
                continue;
            }
            if idx == T_PROCSRV && procsrv_on_ap {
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
                // **`Q-3b`** — shell chờ reply IPC trước `exec` đầu là hợp lệ (client `nc`); watchdog vẫn canh.
                Some(Stop::Blocked(_)) if idx == T_SHELL => {}
                // **`KT-677` (P1-2)** — với shell, `Blocked` (mọi khoá chờ) và `None` (chưa chạy
                // được lượt này) đều là nghỉ hợp lệ; ngoài shell cả hai rơi vào `fail` có tên.
                Some(Stop::Blocked(_)) | None
                    if idx == T_SHELL && (svc.execs > 0 || cfg!(feature = "profile-general")) => {}
                Some(Stop::Halt { .. }) | Some(Stop::Blocked(_)) | None => {
                    fail(platform, "tac vu dung ngoai y muon")
                }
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
                // **`Q-12`** (`KT-731`) — **cùng** stream, **hai** đích: `SPAWN_END` ⇒ tiến trình
                // **mới** (ảnh shell nguyên vẹn + `SPAWN_REPLY(pid)`); còn lại là `exec` cũ.
                if let proc_exec::Poll::Spawn { bytes } = poll {
                    let made = crate::proc_spawn::run(
                        bytes,
                        spawn_child.is_some(),
                        exec_untyped,
                        SlotRef::new(rig.root, 0),
                        rig.root,
                        SlotRef::new(rig.root, SLOT_CSPACE),
                        rig.ep_slot[0],
                        SlotRef::new(rig.root, ep::CTL),
                        rig.tcb_obj[T_KERN],
                        rig.ep_slot[3],
                    );
                    match made {
                        Ok(made) => {
                            spawns += 1;
                            crate::proc_spawn::evidence(platform, &made);
                            spawn_child = Some((made.task, made.tcb_obj));
                        }
                        // Fail-closed: `proc_spawn::run` đã trả `SPAWN_REPLY(err)` cho shell;
                        // kernel **in mã có tên** rồi chạy tiếp (shell còn sống, 0 PANIC).
                        Err(code) => {
                            let counts = vifast_plat_riscv64::obj::layer().counts();
                            let mut w = PlatformWriter(platform);
                            let _ = writeln!(
                                w,
                                "# product spawn: err={code} name={} objects={} caps={} mappings={} vspaces={}",
                                proc_exec::err_name(code),
                                counts.objects,
                                counts.caps,
                                counts.mappings,
                                counts.vspaces
                            );
                        }
                    }
                    continue;
                }
                let outcome = match poll {
                    proc_exec::Poll::Empty => proc_exec::Outcome::Empty,
                    proc_exec::Poll::Replied(code) => proc_exec::Outcome::Failed(code),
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
                    // `Spawn` đã xử lý ở trên (không tới đây).
                    proc_exec::Poll::Spawn { .. } => proc_exec::Outcome::Empty,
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
                    // **`KT-473c`** — cùng nguồn hart với `turn()` (hart đang chạy, không hằng 0).
                    m.transition_tcb(
                        tcb_obj,
                        NonReadyTarget::Running {
                            hart: vifast_plat_riscv64::smp::hart_index() as u16,
                        },
                    )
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
                    crate::proc_ev::thread_line(
                        platform,
                        tcb_obj,
                        CHILD_STACK_TOP,
                        tasks[T_SHELL].tf.x[REG_SP],
                        Some(stop),
                    );
                }
            } else {
                child_live = false;
            }
        }

        // **`Q-12`** (`KT-731`) — **một lượt cho tiến trình con của `spawn`**: nó có VSpace +
        // `Tcb` **riêng** nên vòng `for` trên không chạm tới; thiếu lượt ở đây thì con không
        // chạy, `Exit` không tới `procsrv` và `wait <pid>` treo tới watchdog. `service` ngay sau
        // đó đẩy `FaultKind::Exit` của con sang `procsrv` (nợ fault-không-PANIC: đầu `proc_spawn`).
        #[cfg(feature = "product-exec")]
        if let Some((task, tcb_obj)) = spawn_child.as_mut() {
            if !task.exited {
                let stop = turn(task, *tcb_obj);
                core_bridge::with_machine(|m| service(m, &mut rig, &mut svc));
                match stop {
                    Some(Stop::Exit { .. }) | Some(Stop::Halt { .. }) | Some(Stop::Fault) => {
                        crate::proc_spawn::exit_line(platform, *tcb_obj, stop);
                    }
                    // Bị cắt lượt/chặn: lượt sau chạy tiếp (không phải kết thúc).
                    Some(Stop::Yield) => {
                        core_bridge::with_machine(|m| {
                            let _ = m.tcb_yield(*tcb_obj);
                        });
                    }
                    _ => {}
                }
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
            // **`Q-12`** — bốn dòng evidence `# preempt:`/`# smp:`/`# perhart:`/`# tlb:` nay ở
            // [`crate::proc_ev`] (dời **nguyên văn**, cùng thứ tự in — xem đầu tệp đó).
            crate::proc_ev::preempt_line(platform);
            crate::proc_ev::smp_line(platform);
            crate::proc_ev::perhart_line(platform);
            crate::proc_ev::tlb_line(platform);
            // Cho procsrv nhận `FAULT_EXIT` của shell và in `# proc: recv exit` trước khi tắt:
            // core chỉ ghi `Tcb.last_fault` **sau** lượt `NBRecv` (D2-25) — lượt 1 xếp hàng, lượt
            // 2 mới thấy `last_fault` (log `kt77b-smoke3.log`), nên chạy tới `faults >= 1`.
            for _ in 0..6 {
                if procsrv_on_ap {
                    break;
                }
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
            // **`KT-474c`** — bằng chứng `# uart:` (notify_wakes > 0 ⇔ shell được đánh thức
            // bằng `Notification` của ngắt RX, không phải `Yield`).
            #[cfg(feature = "profile-general")]
            crate::proc_irq::print_uart_notify(platform, &uart_notify);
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
            // **`Q-12`** — bằng chứng đường `spawn` (in cả khi 0). Dòng `# product halt exec:`
            // ở trên **không đổi** (kỳ vọng `execs=1` của `product-riscv64.sh`).
            #[cfg(feature = "product-exec")]
            {
                let mut w = PlatformWriter(platform);
                let _ = writeln!(w, "# product halt spawn: spawns={}", spawns);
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
                let (endpoints_cap, general_cap) = vifast_plat_riscv64::core_bridge::table_caps();
                // **`KT-475`** (`D2-321` Tường #6) — vùng bảng `Machine<UntypedStore>` nay được
                // **cấp phát động từ RAM thật** (`core_bridge::place_general_machine`, cắt sau
                // arena core và kiểm trọn dải trong RAM DTB); `.corespace` chỉ còn là dự phòng
                // fail-closed. `endpoints_cap`/`mappings_cap` là **biên bảng đang dùng thật** của
                // mô hình (in ra để đối chiếu, không suy diễn); `source=ram` chỉ khi vùng bảng
                // thật sự nằm trong RAM — đó là điều kiện của `ok`.
                // **`KT-475b`** (`D2-329`) — M3': `endpoints_cap`/`mappings_cap` là **biên bảng
                // đang dùng thật** (`Machine::set_table_caps` ghi cửa sổ `CappedTable`/
                // `CappedVm` từ `general_caps_for_ram(ram_bytes)`), không phải hằng trần; `ok`
                // đòi chúng **vượt** biên M3 cũ (`MAX_ENDPOINTS`/`MAX_MAPPINGS`) nên `-m 128M`
                // cũng không thể xanh bằng biên tĩnh cũ.
                let ok = endpoints_cap > vifast_core::MAX_ENDPOINTS
                    && mappings_peak > mission_cap
                    && mappings_peak <= general_cap
                    && counts.untypeds <= vifast_core::store::GENERAL_MAX_UNTYPEDS
                    && bytes == core::mem::size_of::<vifast_plat_riscv64::KernelMachine>()
                    && net_exit.is_none();
                let mut w = PlatformWriter(platform);
                let _ = writeln!(
                    w,
                    "# general: model=machine_untyped bytes={} mappings_peak={} untypeds={} \
                     endpoints_cap={} mappings_cap={} source={} ok={}",
                    bytes,
                    mappings_peak,
                    counts.untypeds,
                    endpoints_cap,
                    general_cap,
                    vifast_plat_riscv64::core_bridge::machine_where(),
                    ok as u8
                );
            }
            platform.halt(0)
        }
        if platform.now_ticks().wrapping_sub(start) > WATCHDOG_SECS * platform.timebase_hz() {
            fail(platform, "watchdog: shell khong thoat");
        }
    }
}
