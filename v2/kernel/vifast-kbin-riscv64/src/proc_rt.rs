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
#![allow(clippy::too_many_arguments)]

use core::fmt::Write;

use vifast_core::CapId;
use vifast_core::{
    FaultKind, Machine, Message, MessageInfo, NonReadyTarget, ObjId, ObjType, SlotRef, SuspendMode,
    TcbState,
};
use vifast_plat_common::{Platform, PlatformWriter};
use vifast_plat_riscv64::obj as aobj;
#[cfg(feature = "product-fs")]
use vifast_plat_riscv64::static_slot::StaticSlot;
use vifast_plat_riscv64::trap::{TrapFrame, REG_SP};
use vifast_plat_riscv64::user::{self, LoadedInit, Stop};
use vifast_plat_riscv64::{core_bridge, uart_console, Riscv64Virt};

#[cfg(feature = "product-net")]
use crate::net_svc::{NetSvc, Outcome as NetOutcome};
use crate::proc_abi::*;
#[cfg(feature = "product-exec")]
use crate::proc_exec;
/// **KT-77c**: dịch vụ FS của ảnh sản phẩm (chỉ có khi bật `product-fs`).
#[cfg(feature = "product-fs")]
use crate::proc_fs::{FsSvc, FsVol};
#[cfg(feature = "product-net")]
use crate::proc_net;
#[cfg(feature = "product-exec")]
use crate::proc_pci;

#[cfg(feature = "product-fs")]
use crate::{loop_svc, mem_svc};

/// Tham số FS của [`service`]: cặp **(trạng thái giao thức, `Fs` trong ô static)**. `Fs` **không**
/// nằm trong khung stack nào ở đây — nó ở `.bss` qua
/// [`vifast_plat_riscv64::static_slot::StaticSlot`] (xem `proc_fs.rs` đầu tệp).
///
/// Ca âm tiêu chí 5(c) build **không** `product-fs`: kiểu rỗng, không có mã FS nào trong ảnh,
/// request FS của shell không được phục vụ (shell in `fs khong san sang` ⇒ parity FS đỏ).
#[cfg(feature = "product-fs")]
type FsArg<'a> = Option<(&'a mut FsSvc, &'a mut FsVol)>;
#[cfg(not(feature = "product-fs"))]
type FsArg<'a> = Option<&'a mut ()>;

/// **`KT-420e`** — ô chương trình U-mode của probe PCI (`user::MAX_PROCS = 6`: ô 0 `procsrv`,
/// 1 `shell`, 2 `netsrv`, **3** probe).
#[cfg(feature = "product-exec")]
const SLOT_PCI: usize = 3;

/// Số lượt U-mode tối đa của probe trước khi coi là treo (probe chỉ in 1–2 dòng rồi `Exit`;
/// 8 lượt là **chặn trên** fail-closed, không phải ngưỡng thời gian).
#[cfg(feature = "product-exec")]
const PCI_PROBE_TURNS: usize = 8;

/// Ô `.bss` giữ `Fs` của ảnh sản phẩm (**một** lần dựng cho cả đời ảnh).
#[cfg(feature = "product-fs")]
static FS_SLOT: StaticSlot<FsVol> = StaticSlot::new();

/// ELF U-mode do `build.rs` sinh (cùng nguồn với ảnh test: `init/procsrv_user.rs`,
/// `init/shell_user.rs`); `CARGO_FEATURE_USER` bật ⇒ `build.rs` đã sinh hai tệp này.
static PROCSRV_ELF: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/procsrv.elf"));
static SHELL_ELF: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/shell.elf"));
/// **KT-342** — net server U-mode của ảnh sản phẩm (`product-net`; cnode riêng do
/// [`proc_net::build`] dựng). Không nạp ở ảnh không bật feature.
#[cfg(feature = "product-net")]
static NETSRV_ELF: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/netsrv_prod.elf"));

/// **`KT-420e`** (`D2-274` §2) — probe PCI U-mode của ảnh sản phẩm (`product-exec`): tự map ECAM
/// từ cap boot 2 MiB, quét config space, `Frame.GetAddress` ra PA. **Một** `pv_need` của
/// `v2/test/boot/product-riscv64.sh` canh dòng `# pci:` của nó — **0 ảnh ktest mới**.
#[cfg(feature = "product-exec")]
static PCI_PROBE_ELF: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/pci_probe.elf"));

/// Vùng RAM cho Untyped **U2** của pha shell (VSpace/Frame/ring) — ngoài mọi vùng kernel/object
/// layer; PA thật, **không** đụng trần `.data+.bss` (D2-72 Q5). Cùng dải với ảnh test để hai ảnh
/// không lệch bản đồ bộ nhớ.
const PROD_ARENA_BASE: u64 = 0x8100_0000;
const PROD_ARENA_BYTES: u32 = 512 * 1024;
const PROD_PA_BASE: u64 = 0x8120_0000;

/// Chỉ số tác vụ trong bảng TCB kernel dựng (khác `proc_demo`: ảnh sản phẩm **không** nạp con).
const T_PROCSRV: usize = 0;
const T_SHELL: usize = 1;
const T_VICTIM: usize = 2;
const T_KERN: usize = 3;
/// Số TCB kernel dựng.
const N_TCB: usize = 4;

/// Cửa sổ RX mỗi vòng (tick 10 MHz): 2 ms — đủ để byte của một burst 16 B vào ring mà không làm
/// shell chậm thấy được; số này là **thiết kế**, in kèm `const:` trong log (D2-102a).
const RX_WINDOW_TICKS: u64 = 20_000;
/// **D2-102a** — kiểu đầu vào của shell, in kèm nhãn `const:` trong dòng evidence (giá trị cấu
/// hình, không phải số đo): byte đi từ **ngoài** qua UART, kernel không cắm script.
const INPUT_MODE: &str = "serial";
/// Số lần kernel tự bơm payload vào ring (ảnh sản phẩm: không lần nào).
const INJECT_COUNT: u8 = 0;
/// Đường byte của ảnh sản phẩm: ngắt RX của UART → PLIC → ring → U-mode.
const RX_PATH: &str = "uart-rx-irq->plic->ring->u-mode";

/// Watchdog: shell phải thoát hoặc máy phải còn tiến bộ trong 600 s; hết hạn ⇒ PANIC (runner đỏ),
/// không treo im lặng. Dài hơn mọi ngưỡng boot của harness (20 s) nên không ảnh hưởng ca kiểm.
const WATCHDOG_SECS: u64 = 600;

/// Một tác vụ U-mode do runtime này chạy.
struct Task {
    slot: usize,
    loaded: LoadedInit,
    tf: TrapFrame,
    exited: bool,
}

/// Cap/slot kernel dựng cho procsrv/shell — bố cục slot lấy từ [`crate::proc_abi`].
struct Rig {
    /// **`KT-420e`** — CNode gốc của ảnh (ô 0 = cap `Untyped` core; probe PCI dùng cùng nguồn byte).
    root: ObjId,
    tcb: [SlotRef; N_TCB],
    tcb_obj: [ObjId; N_TCB],
    ep_slot: [SlotRef; 7],
    /// **KT-342** — cap/TCB của `netsrv` U-mode + endpoint dịch vụ kernel.
    #[cfg(feature = "product-net")]
    net: proc_net::NetRig,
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
    /// Số reply FS đã gửi (KT-77c) — 0 ở ảnh **không** `product-fs`.
    fs_replies: u64,
    /// **KT-342b** — số reply **trực tiếp** `netsrv`→`shell` đã thấy trong hàng `EP_NET_REPLY`
    /// (0 ở ảnh không `product-net`).
    #[cfg(feature = "product-net")]
    net_replies: u64,
    /// **KT-342b** — `Endpoint.send.pushed` **luỹ kế** của `EP_NET_REPLY` ở lần in gần nhất
    /// (đếm đơn điệu ⇒ không phụ thuộc thời điểm `shell` đã `NBRecv` hay chưa).
    #[cfg(feature = "product-net")]
    net_pushed_seen: u64,
    /// **KT-342b** — số request `NetSvc` đã phục vụ ở lần in gần nhất.
    #[cfg(feature = "product-net")]
    net_served_seen: u64,
    /// **KT-345b** — `pushed` luỹ kế của hàng `EP_NET_CLIENT_REPLY` (caller thứ hai) ở lần in
    /// gần nhất ⇒ `direct_pushed_proc=1` chứng minh `netsrv` trả lời trực tiếp cho **cả hai**.
    #[cfg(feature = "product-net")]
    net_client_pushed_seen: u64,
    /// **KT-342** — số lần `exec` thành công trên ảnh sản phẩm (0 ở ảnh không `product-exec`).
    #[cfg(feature = "product-exec")]
    execs: u64,
}

fn msg(label: u64, words: &[u64]) -> Message {
    let info = MessageInfo::new(label as u32, 0, false, 0, words.len() as u8)
        .expect("KT-77b: MessageInfo");
    Message::new(info, words).expect("KT-77b: Message")
}

fn fail(platform: &Riscv64Virt, what: &str) -> ! {
    let mut w = PlatformWriter(platform);
    let _ = writeln!(w, "PANIC: product shell: {what}");
    platform.halt(1)
}

/// Dựng cspace giống **nguyên** bố cục [`crate::proc_abi`]: 6 endpoint + cspace + 4 TCB + 4 SC.
///
/// Ngữ nghĩa lấy từ `proc_demo::build_rig` (KT-65) — chỉ khác số TCB (ảnh sản phẩm không nạp con
/// nên không có TCB `child`); slot của procsrv/shell/victim/kern **không đổi**.
fn build_rig(untyped: ObjId) -> Rig {
    core_bridge::with_machine(|m| {
        let root = m.add_cnode(64);
        let us = SlotRef::new(root, 0);
        let uc = m.root_cap(untyped);
        m.put_cap(root, 0, uc).expect("KT-77b: cap untyped");
        // **KT-77c**: thêm `EP_FS` (slot 7) — bố cục procsrv/shell/victim/kern không đổi, nên
        // ảnh test (`proc_demo`) và ảnh sản phẩm vẫn dùng chung `proc_abi`.
        let ep_slots = [
            EP_FAULT, EP_PROC, EP_UART, EP_REPLY, EP_PS, EP_EVENTS, EP_FS,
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
        m.put_cap(root, EP_CTL, ctl_cap).expect("KT-77b: cap ctl");
        let ctl = SlotRef::new(root, EP_CTL);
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
            m.sched_control_configure(ctl, sc[i], 1_000, 10_000)
                .expect("KT-77b: SC");
            m.set_sched_params(tcb[i], Some(sc[i]))
                .expect("KT-77b: sched params");
            m.tcb_set_priority(tcb[i], 5, 10).expect("KT-77b: priority");
            m.start_tcb(tcb_obj[i]).expect("KT-77b: Ready");
        }
        // **KT-342**: hai đường của ảnh sản phẩm — mạng (`netsrv` + cnode riêng) và `run`.
        #[cfg(feature = "product-net")]
        let net = proc_net::build(m, root, us);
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
            #[cfg(feature = "product-net")]
            net,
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
fn service(m: &mut Machine, rig: &mut Rig, svc: &mut Svc, fs: &mut FsArg<'_>) {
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
    // 4) **KT-77c** — `ls`/`cat`/ghi/`sync`: shell gửi `FS_REQ` (4 MR) trên endpoint slot 7,
    //    kernel FS (`proc_fs::FsSvc`) trả **một** reply `FS_REPLY` trên endpoint reply. Một request
    //    một reply nên shell không cần hàng đợi, và ngữ nghĩa `Yield`/`NBRecv` không đổi.
    #[cfg(feature = "product-fs")]
    {
        if let Some((state, volume)) = fs.as_mut() {
            while let Ok(Some(request)) = m.nb_recv(rig.tcb_obj[T_KERN], rig.ep_slot[6]) {
                if u64::from(request.info.label()) != FS_REQ {
                    continue;
                }
                let words = request.words();
                let head = [
                    words.first().copied().unwrap_or(0),
                    words.get(1).copied().unwrap_or(0),
                    words.get(2).copied().unwrap_or(0),
                    words.get(3).copied().unwrap_or(0),
                ];
                let reply = state.request(volume, head);
                let _ = m.nb_send(rig.tcb_obj[T_KERN], rig.ep_slot[3], msg(FS_REPLY, &reply));
                svc.fs_replies += 1;
            }
        } else {
            // Ảnh **không** FS: rút request khỏi hàng đợi để endpoint không đầy, **và trả lời ngay**
            // một `FS_REPLY` lỗi. **KT-123** (review chéo): trước đây chỉ rút mà **không** trả lời,
            // nên shell quay `FS_REPLY_BUDGET` (hai mươi nghìn) vòng `Yield` rồi mới bỏ cuộc — đo
            // được **~54 giây mỗi lệnh** (`ls` cũ ~50 giây). Nay shell nhận lỗi ở vòng đầu ⇒ in
            // `fs khong san sang` rồi trả prompt ngay. Parity FS vẫn **đỏ** (ca âm 5(c)) vì không
            // có dữ liệu thật — chỉ nhanh hơn, không nới phép kiểm nào.
            while let Ok(Some(request)) = m.nb_recv(rig.tcb_obj[T_KERN], rig.ep_slot[6]) {
                if u64::from(request.info.label()) != FS_REQ {
                    continue;
                }
                let _ = m.nb_send(
                    rig.tcb_obj[T_KERN],
                    rig.ep_slot[3],
                    msg(FS_REPLY, &[ST_NOFS, 0, 0, 0]),
                );
                svc.fs_replies += 1;
            }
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
#[cfg(feature = "product-exec")]
fn stop_name(stop: Option<Stop>) -> &'static str {
    match stop {
        Some(Stop::Exit { .. }) => "exit",
        Some(Stop::Yield) => "yield",
        Some(Stop::Blocked(_)) => "blocked",
        Some(Stop::Halt { .. }) => "halt",
        Some(Stop::Fault) => "fault",
        None => "none",
    }
}

/// Mã thoát/kết thúc của probe nếu có (`exit`/`halt`), ngược lại `0`.
#[cfg(feature = "product-exec")]
fn stop_code(stop: Option<Stop>) -> u64 {
    match stop {
        Some(Stop::Exit { code }) | Some(Stop::Halt { code }) => code,
        _ => 0,
    }
}

fn turn(task: &mut Task, tcb_obj: ObjId) -> Option<Stop> {
    user::set_active_slot(task.slot);
    user::bind_core_tcb(tcb_obj);
    let entered = core_bridge::with_machine(|m| {
        m.transition_tcb(tcb_obj, NonReadyTarget::Running { hart: 0 })
            .is_ok()
    });
    if !entered {
        return None;
    }
    let stop = user::run_task(&task.loaded, &mut task.tf);
    task.tf = user::saved_tf();
    match stop {
        Stop::Yield => {
            core_bridge::with_machine(|m| {
                let _ = m.tcb_yield(tcb_obj);
            });
        }
        Stop::Blocked(_) => {}
        _ => task.exited = true,
    }
    Some(stop)
}

/// **KT-342** — một lượt của `netsrv` **chỉ khi** TCB của nó `Ready` (đang chờ request đã có
/// message) hoặc `Running`; mọi trạng thái chặn khác ⇒ bỏ lượt, **không** lỗi.
#[cfg(all(feature = "product-net", not(feature = "mut-no-netsrv")))]
fn net_turn(rig: &Rig, task: &mut Task) -> Option<Stop> {
    let ready = core_bridge::with_machine(|m| {
        matches!(
            m.tcb_state(rig.net.tcb_obj),
            Ok(TcbState::Ready) | Ok(TcbState::Running { .. })
        )
    });
    if !ready {
        return None;
    }
    // **KT-342**: `netsrv` là tác vụ **duy nhất** dùng syscall **chặn** (`Recv`/`Call`), nên mỗi
    // lượt resume phải lấy `a0..a6` từ **vùng nhận IPC** của core — cùng hợp đồng
    // `user_run::apply_ipc_return` mà `ktest_netsrv` gọi trước mỗi lượt server. Không có message
    // (lượt đầu, chưa ai gọi) ⇒ hàm trả `false` và **không** chạm trapframe.
    let _ = user::apply_ipc_return(&mut task.tf, rig.net.tcb_obj);
    turn(task, rig.net.tcb_obj)
}

/// **KT-342** — phục vụ một request `ping` đang chờ trên `EP_NET_KERN` (nếu có): `NetSvc` kiểm
/// quyền rồi chạm driver **một** lần; trả `true` ⇔ vừa phục vụ xong một request.
#[cfg(feature = "product-net")]
fn net_service(
    platform: &Riscv64Virt,
    rig: &Rig,
    svc: &mut Svc,
    netsvc: &mut NetSvc,
    out: &mut NetOutcome,
) -> bool {
    let pending = core_bridge::with_machine(|m| proc_net::pending(m, rig.net.ep_kern_obj));
    let mut did = false;
    if pending {
        let outcome = core_bridge::with_machine(|m| netsvc.service(m));
        *out = outcome;
        did = true;
    }
    // **KT-342b** — `netsrv` trả lời `shell` **trực tiếp** U-mode→U-mode trên `EP_NET_REPLY`
    // (`NBSend`, xem `init/netsrv_prod_user.rs`): kernel **không** chuyển tiếp kết quả qua
    // `EP_REPLY` nữa (`fwd=0`). Bằng chứng **phía kernel** là bộ đếm **luỹ kế** `pushed` của
    // hàng `EP_NET_REPLY` (hàng của `shell`): `direct_pushed=1` ⇔ `netsrv` đã đẩy **đúng một**
    // reply vào hàng đó. Đếm luỹ kế nên không phụ thuộc việc `shell` đã `NBRecv` hay chưa —
    // khác `len` (về 0 ngay sau khi shell lấy). Dòng chỉ in khi **có** thay đổi (serve hoặc
    // push) để log không phình theo vòng lặp.
    let pushed = core_bridge::with_machine(|m| {
        m.endpoint_info(rig.net.ep_reply_obj)
            .map(|info| info.pushed)
            .unwrap_or(0)
    });
    // **KT-345b** — cùng phép đo trên hàng reply của caller thứ hai (`procsrv`).
    let pushed_proc = core_bridge::with_machine(|m| {
        m.endpoint_info(rig.net.ep_client_reply_obj)
            .map(|info| info.pushed)
            .unwrap_or(0)
    });
    let changed = pushed != svc.net_pushed_seen
        || pushed_proc != svc.net_client_pushed_seen
        || netsvc.served != svc.net_served_seen;
    if changed {
        svc.net_pushed_seen = pushed;
        svc.net_client_pushed_seen = pushed_proc;
        svc.net_served_seen = netsvc.served;
        if pushed >= 1 && svc.net_replies == 0 {
            svc.net_replies = 1;
        }
        let mut w = PlatformWriter(platform);
        let _ = writeln!(
            w,
            "# product net: served={} denied={} failed={} err={} rtt_ms={} sent={} received={} label=0x{:x} caller={} direct_pushed_proc={} direct_pushed={} fwd=0",
            netsvc.served,
            netsvc.denied,
            netsvc.failed,
            netsvc.last_err,
            netsvc.last_rtt_ms,
            netsvc.sent,
            netsvc.received,
            netsvc.last_label,
            netsvc.last_caller,
            pushed_proc,
            pushed
        );
    }
    did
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

/// Chạy shell sản phẩm tới khi shell `Exit` (rồi `halt(0)`) hoặc một bước hỏng (PANIC + halt(1)).
pub fn run(platform: &Riscv64Virt, load_untyped: CapId, core_untyped: ObjId) -> ! {
    if !user::init_syscall_stacks() {
        fail(platform, "khong cap duoc stack syscall per-hart");
    }
    let u2 = match aobj::layer().add_untyped(PROD_ARENA_BASE, PROD_ARENA_BYTES, PROD_PA_BASE) {
        Ok(cap) => cap,
        Err(_) => fail(platform, "add_untyped U2"),
    };
    let ring = match uart_console::init_ring(u2) {
        Ok(report) => report,
        Err(stage) => fail(platform, stage),
    };
    let procsrv = match user::load_init_slot(PROCSRV_ELF, load_untyped, SLOT_PROCSRV) {
        Ok(loaded) => loaded,
        Err(e) => {
            let mut w = PlatformWriter(platform);
            let _ = writeln!(
                w,
                "# product load: procsrv that bai kind={} ({:?})",
                e.name(),
                e
            );
            fail(platform, "load procsrv");
        }
    };
    let shell = match user::load_init_slot(SHELL_ELF, load_untyped, SLOT_SHELL) {
        Ok(loaded) => loaded,
        Err(e) => {
            let mut w = PlatformWriter(platform);
            let _ = writeln!(
                w,
                "# product load: shell that bai kind={} ({:?})",
                e.name(),
                e
            );
            fail(platform, "load shell");
        }
    };
    let load_ok = procsrv.check_ok
        && procsrv.wx_pages == 0
        && procsrv.flags_ok
        && procsrv.high_half_unmapped
        && shell.check_ok
        && shell.wx_pages == 0
        && shell.flags_ok
        && shell.high_half_unmapped;
    let ring_mapped = uart_console::attach(shell.vspace);
    {
        let mut w = PlatformWriter(platform);
        let _ = writeln!(
            w,
            "# product load: procsrv=[0x{:x},0x{:x}) asid={} segs={} stack={} ok={} shell=[0x{:x},0x{:x}) asid={} segs={} stack={} ok={} wx={} high_unmapped={}",
            procsrv.entry,
            procsrv.image_end,
            procsrv.asid,
            procsrv.segments,
            procsrv.stack_pages,
            procsrv.check_ok as u8,
            shell.entry,
            shell.image_end,
            shell.asid,
            shell.segments,
            shell.stack_pages,
            shell.check_ok as u8,
            shell.wx_pages,
            shell.high_half_unmapped as u8,
        );
        let _ = writeln!(
            w,
            "# product ring: pa=0x{:x} va=0x{:x} slots={} slot_bytes={} check={} mapped_shell={}",
            ring.pa, ring.va, ring.slots, ring.slot_bytes, ring.check as u8, ring_mapped as u8
        );
    }
    if !load_ok || !ring.check || !ring_mapped {
        fail(platform, "ke hoach nap shell sai (W^X/cờ/ring)");
    }
    // **KT-342**: mở mạng **trước** khi hạ U-mode (PCI ECAM/BAR/DMA + DHCP + ARP đều chạm MMIO ở
    // S-mode) — cùng lý do `proc_fs::open`; lỗi ⇒ PANIC có tên (fail-closed, không chạy mạng dở).
    // **KT-342a (D2-249)** — **không có NIC** ⇒ chạy tiếp **không mạng** (in `# product net: no
    // device`), vì một OS phải boot được trên máy không có card mạng; ca 8/10 của
    // `guard_selftest.sh` (clean-boot, không `-netdev`) đã bắt được hồi quy này. Có thiết bị mà
    // driver/DHCP/ARP hỏng thì vẫn **fail-closed** (PANIC có tên) như trước.
    #[cfg(feature = "product-net")]
    let net_setup = match proc_net::open() {
        Ok(setup) => Some(setup),
        Err(proc_net::NetOpenError::NoDevice) => {
            let mut w = PlatformWriter(platform);
            let _ = writeln!(w, "# product net: no device (chạy tiếp không mạng)");
            None
        }
        Err(why) => fail(platform, why.reason()),
    };
    #[cfg(feature = "product-net")]
    if let Some(setup) = &net_setup {
        proc_net::report(platform, setup);
    }

    let mut rig = build_rig(core_untyped);
    // **KT-342**: dịch vụ `NetPing` của kernel (KT-306, `net_svc::NetSvc`) — caller duy nhất là
    // `netsrv` U-mode vừa dựng; chính sách IP lấy từ DHCP/ARP thật (không hằng của bài test).
    // **KT-342a (D2-249)** — `NetSvc` chỉ tồn tại khi **có** thiết bị mạng; không có NIC ⇒ `None`
    // và mọi đường `NetPing` bị bỏ qua (shell vẫn chạy FS/exec). `netsrv` U-mode không được nạp.
    #[cfg(feature = "product-net")]
    let mut netsvc = net_setup.as_ref().map(|setup| {
        NetSvc::new(
            rig.tcb_obj[T_KERN],
            rig.net.ep_kern,
            rig.net.reply_kern,
            rig.net.reply_kern_obj,
            rig.net.tcb_obj,
            setup.config.ip,
            setup.mac,
            setup.config.gw,
            setup.gw_mac,
        )
    });
    {
        let mut w = PlatformWriter(platform);
        let _ = writeln!(
            w,
            "# product shell: harts={} procsrv=0x{:x} shell=0x{:x} victim=0x{:x} kern=0x{:x} const:ep_proc={} const:ep_ps={} const:ep_events={} const:slot_cspace={} const:input_mode={} const:inject={}",
            vifast_plat_riscv64::smp::hart_count(),
            rig.tcb_obj[T_PROCSRV],
            rig.tcb_obj[T_SHELL],
            rig.tcb_obj[T_VICTIM],
            rig.tcb_obj[T_KERN],
            EP_PROC,
            EP_PS,
            EP_EVENTS,
            SLOT_CSPACE,
            INPUT_MODE,
            INJECT_COUNT
        );
        let _ = writeln!(
            w,
            "# product rx: const:window_ticks={} const:watchdog_s={} const:rx_path={}",
            RX_WINDOW_TICKS, WATCHDOG_SECS, RX_PATH
        );
    }
    // **KT-77c**: mở FS **trước** khi hạ U-mode (driver PCI/virtio-blk chạm MMIO ở S-mode).
    // `medium=virtio-blk` khi có `-drive` (bền qua reboot); `medium=ram` (bay hơi) khi không có
    // đĩa — cả hai đường đều in một dòng log, không im lặng và không treo.
    // `open` dựng `Fs` **trong ô `.bss`** (`FS_SLOT`) và trả **tham chiếu** — không bản `Fs` nào
    // nằm trong khung này (tránh tràn guard page 64 KiB; xem `proc_fs.rs` đầu tệp).
    #[cfg(feature = "product-fs")]
    let mut fs_open = crate::proc_fs::open(platform, &FS_SLOT);
    #[cfg(feature = "product-fs")]
    let mut fs_vol = fs_open.fs.take();
    #[cfg(feature = "product-fs")]
    let mut fs_state = fs_open.svc;
    #[cfg(not(feature = "product-fs"))]
    let mut fs_none: FsArg = None;

    // **KT-342**: nạp `netsrv` U-mode vào ô [`SLOT_NETSRV`] (cùng loader `vifast-elf` + W^X của
    // shell/procsrv; cnode riêng đã dựng trong `build_rig`).
    #[cfg(feature = "product-net")]
    let netsrv = match user::load_init_slot(NETSRV_ELF, load_untyped, SLOT_NETSRV) {
        Ok(loaded) => loaded,
        Err(error) => {
            let mut w = PlatformWriter(platform);
            let _ = writeln!(
                w,
                "# product load: netsrv that bai kind={} ({:?})",
                error.name(),
                error
            );
            fail(platform, "load netsrv")
        }
    };

    // **`KT-420e`** (`D2-274` §2 Q3) — probe PCI: nạp `pci_probe.elf` vào ô [`SLOT_PCI`] rồi dựng
    // **cspace riêng** (`proc_pci::build`: 5 cap ô `35..39` + TCB/SC). Chạy **trước** shell (một
    // lượt bounded) để dòng `# pci:` nằm sớm trong log; fault/hỏng **không** chặn boot (probe là
    // **chẩn đoán**, cùng chính sách `product-net: no device` của `KT-342a`) — nhưng mọi bước
    // **cấp cap** hỏng thì `fail()` (fail-closed ở phần kernel, không im lặng).
    #[cfg(feature = "product-exec")]
    let pci_probe = match user::load_init_slot(PCI_PROBE_ELF, load_untyped, SLOT_PCI) {
        Ok(loaded) => {
            if !loaded.check_ok || loaded.wx_pages != 0 || !loaded.high_half_unmapped {
                fail(platform, "pci probe: ke hoach nap sai (W^X/cờ)");
            }
            let pci = core_bridge::with_machine(|m| {
                proc_pci::build(m, rig.root, SlotRef::new(rig.root, 0), loaded.vspace)
            });
            {
                let mut w = PlatformWriter(platform);
                let _ = writeln!(
                    w,
                    "# product pci: ecam=0x{:x} mmio=0x{:x} ram_untyped=1 pci_mmio=1 irq_ctrl=1 self_vspace=1 shell_slots_empty={} shell_fail_closed={}",
                    vifast_plat_riscv64::pci::ECAM_BASE,
                    vifast_plat_riscv64::pci::PCI_MMIO_WINDOW_BASE,
                    pci.shell_slots_empty,
                    pci.shell_fail_closed() as u8
                );
            }
            let mut probe = Task {
                slot: SLOT_PCI,
                loaded,
                tf: TrapFrame::zeroed(),
                exited: false,
            };
            probe.tf.x[REG_SP] = user::USER_STACK_TOP;
            probe.tf.sepc = probe.loaded.entry;
            let mut stop = None;
            let mut turns = 0usize;
            for _ in 0..PCI_PROBE_TURNS {
                turns += 1;
                let Some(current) = turn(&mut probe, pci.tcb_obj) else {
                    break;
                };
                stop = Some(current);
                if matches!(current, Stop::Exit { .. } | Stop::Halt { .. } | Stop::Fault) {
                    break;
                }
            }
            // **Trả tài nguyên của probe** (VSpace + PageTable + Frame) **trước** khi shell chạy:
            // `load_init_slot` cấp VSpace gốc từ Untyped `U1` (arena **4 KiB** = đúng **một**
            // `PageTable`); không trả thì `Tcb.Exec` của shell (`run /hello.elf`) **không** cấp
            // được PageTable gốc cho VSpace mới ⇒ `ExecError::Load` (đo được: `# product exec:
            // err=3` ở lần boot đầu). `release` là API **đã có** của loader (`KT-69`), không mở
            // đường mới.
            probe.loaded.release();
            let mut w = PlatformWriter(platform);
            let _ = writeln!(
                w,
                "# product pci: probe_turns={} probe_stop={} exit_code={}",
                turns,
                stop_name(stop),
                stop_code(stop)
            );
            Some(pci)
        }
        Err(error) => {
            let mut w = PlatformWriter(platform);
            let _ = writeln!(
                w,
                "# product pci: load that bai kind={} ({:?}) — chay tiep khong probe",
                error.name(),
                error
            );
            None
        }
    };
    #[cfg(feature = "product-exec")]
    let _ = &pci_probe;

    let mut tasks = [
        Task {
            slot: SLOT_PROCSRV,
            loaded: procsrv,
            tf: TrapFrame::zeroed(),
            exited: false,
        },
        Task {
            slot: SLOT_SHELL,
            loaded: shell,
            tf: TrapFrame::zeroed(),
            exited: false,
        },
    ];
    for task in tasks.iter_mut() {
        task.tf.x[REG_SP] = user::USER_STACK_TOP;
        task.tf.sepc = task.loaded.entry;
    }
    #[cfg(feature = "product-net")]
    let mut net_task = Task {
        slot: SLOT_NETSRV,
        loaded: netsrv,
        tf: TrapFrame::zeroed(),
        exited: false,
    };
    #[cfg(feature = "product-net")]
    {
        net_task.tf.x[REG_SP] = user::USER_STACK_TOP;
        net_task.tf.sepc = net_task.loaded.entry;
    }
    #[cfg(feature = "product-net")]
    let mut net_exit = false;
    // **KT-342a (D2-249)** — **không có NIC** ⇒ đánh dấu `netsrv` đã "xong" để vòng lặp không quay
    // nó (nếu quay, nó chờ `NetPing` không bao giờ tới ⇒ boot **treo**, đo được: `clean-boot
    // exit=124` trong `guard_selftest`). Đây là bất biến **đúng**: không thiết bị ⇒ không dịch vụ.
    #[cfg(feature = "product-net")]
    if net_setup.is_none() {
        net_task.exited = true;
        net_exit = true;
    }
    user::enable_multitask(true);
    let mut svc = Svc::default();
    let start = platform.now_ticks();
    let mut windows = 0u64;
    let mut irqs = 0u64;
    let mut late_bytes = 0u32;
    let mut shell_code: Option<u64> = None;
    loop {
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
                Some(Stop::Fault) => fail(platform, "u-mode fault trong pha shell"),
                Some(Stop::Halt { .. }) | Some(Stop::Blocked(_)) => {
                    fail(platform, "tac vu dung ngoai y muon")
                }
                None => fail(platform, "khong chuyen duoc tcb sang Running"),
            }
            core_bridge::with_machine(|m| {
                #[cfg(feature = "product-fs")]
                {
                    let mut arg: FsArg = fs_vol.as_deref_mut().map(|v| (&mut fs_state, v));
                    service(m, &mut rig, &mut svc, &mut arg);
                }
                #[cfg(not(feature = "product-fs"))]
                {
                    let _ = &mut fs_none;
                    service(m, &mut rig, &mut svc, &mut fs_none);
                }
            });
            // **KT-342**: `run <path>` của shell ⇒ kernel-mediated `exec` (D2-96). Thành công thì
            // trapframe của ô shell đã trỏ ảnh mới; lỗi thì kernel trả `EXEC_REPLY` cho shell.
            #[cfg(feature = "product-exec")]
            if idx == T_SHELL {
                let task = &mut tasks[T_SHELL];
                // **KT-347**: exec đọc ELF **từ FS** — chuyển FS đã mount (nếu có) vào service.
                #[cfg(feature = "product-fs")]
                let exec_fs = fs_vol.as_deref_mut();
                #[cfg(not(feature = "product-fs"))]
                let exec_fs = None;
                // **`KT-417k` (`P0-1`, review đối kháng)** — hai bước **tách rời**: `poll` chỉ
                // nhận/kiểm dạng/giải mã trong **một** vùng găng; `run` (đọc FS + `exec`) chạy
                // **ngoài** khoá vì `exec` tự lấy khoá object layer/core (lồng khoá = deadlock).
                let poll = core_bridge::with_machine(|m| {
                    proc_exec::poll(m, &rig.exec, rig.tcb_obj[T_KERN], rig.ep_slot[3])
                });
                let outcome = match poll {
                    proc_exec::Poll::Empty => proc_exec::Outcome::Empty,
                    proc_exec::Poll::Replied(code) => proc_exec::Outcome::Failed(code),
                    proc_exec::Poll::Error => proc_exec::Outcome::Error,
                    proc_exec::Poll::Run { path, path_len } => proc_exec::run(
                        &path,
                        path_len,
                        exec_fs,
                        &mut task.loaded,
                        SLOT_SHELL,
                        load_untyped,
                        rig.tcb[T_SHELL],
                        &mut task.tf,
                        rig.tcb_obj[T_KERN],
                        rig.ep_slot[3],
                    ),
                };
                match outcome {
                    proc_exec::Outcome::Empty => {}
                    proc_exec::Outcome::Executed(done) => {
                        svc.execs += 1;
                        let report = done.report;
                        let shown = core::str::from_utf8(&done.path[..done.path_len as usize])
                            .unwrap_or("?");
                        let mut w = PlatformWriter(platform);
                        let _ = writeln!(
                            w,
                            "# product exec: path={} src=fs bytes={} pid={} tcb={} old_entry=0x{:x} new_entry=0x{:x} old_vspace={} new_vspace={} freed_frames={} new_pages={} frames={}->{} objects={}->{} caps={}->{} check={}",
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
                            report.check_ok as u8
                        );
                    }
                    proc_exec::Outcome::Failed(code) => {
                        let mut w = PlatformWriter(platform);
                        let _ = writeln!(w, "# product exec: err={code}");
                    }
                    proc_exec::Outcome::Error => fail(platform, "exec: loi IPC noi bo"),
                }
            }
        }
        // **KT-342**: một lượt `netsrv` (chỉ khi TCB `Ready`) + phục vụ request đang chờ trên
        // `EP_NET_KERN` — `NetSvc` kiểm quyền rồi chạm driver **một** lần.
        #[cfg(all(feature = "product-net", not(feature = "mut-no-netsrv")))]
        if shell_code.is_none() && !net_task.exited {
            match net_turn(&rig, &mut net_task) {
                Some(Stop::Exit { code }) if code == 0 => net_exit = true,
                Some(Stop::Exit { .. }) => fail(platform, "netsrv thoat loi"),
                Some(Stop::Fault) | Some(Stop::Halt { .. }) => {
                    fail(platform, "netsrv dung ngoai y muon")
                }
                Some(Stop::Yield) | Some(Stop::Blocked(_)) | None => {}
            }
            let mut outcome = NetOutcome::Empty;
            // **KT-342a (D2-249)** — chỉ phục vụ khi **có** `NetSvc` (có NIC).
            if let Some(svc_net) = netsvc.as_mut() {
                let _ = net_service(platform, &rig, &mut svc, svc_net, &mut outcome);
            }
        }
        if let Some(code) = shell_code {
            // Cho procsrv nhận `FAULT_EXIT` của shell và in `# proc: recv exit` trước khi tắt:
            // core chỉ ghi `Tcb.last_fault` **sau** lượt `NBRecv` của procsrv (D2-25), nên cần
            // một lượt để nhận fault + một lượt để nhận message chuyển tiếp.
            // Cho procsrv hoàn tất giao thức: nhận fault `Exit` của shell rồi nhận message
            // chuyển tiếp (`FAULT_EXIT`) — đúng thứ tự đo được: lượt 1 xếp hàng, lượt 2 mới
            // thấy `last_fault` (log `kt77b-smoke3.log`), nên chạy tới khi `faults >= 1`.
            for _ in 0..6 {
                if !tasks[T_PROCSRV].exited {
                    let task = &mut tasks[T_PROCSRV];
                    let _ = turn(task, rig.tcb_obj[T_PROCSRV]);
                }
                core_bridge::with_machine(|m| {
                    #[cfg(feature = "product-fs")]
                    {
                        let mut arg: FsArg = fs_vol.as_deref_mut().map(|v| (&mut fs_state, v));
                        service(m, &mut rig, &mut svc, &mut arg);
                    }
                    #[cfg(not(feature = "product-fs"))]
                    {
                        let _ = &mut fs_none;
                        service(m, &mut rig, &mut svc, &mut fs_none);
                    }
                });
                if svc.faults >= 1 && svc.shell_exit_core.is_some() {
                    break;
                }
            }
            // **KT-77c**: tổng kết dịch vụ FS (số đo, không phải hằng) — in **trước** dòng halt để
            // `grep '# product fs:'` thấy cả lúc mở volume lẫn lúc kết thúc.
            #[cfg(feature = "product-fs")]
            fs_state.report(platform, svc.fs_replies);
            let (head, tail, used, _) = uart_console::ring_stats();
            let stats = uart_console::stats();
            let mut w = PlatformWriter(platform);
            let _ = writeln!(
                w,
                "# product halt: shell_exit={} fault_seen={} events={} ps_replies={} ps_n={} kill_suspend={} proc_up={} fs_replies={} rx_windows={} rx_irqs={} rx_bytes={} rx_late={} ring_used={} ring_head={} ring_tail={} ring_ok={}",
                code,
                svc.faults,
                svc.events,
                svc.ps_replies,
                svc.ps_n,
                svc.kill_ok as u8,
                svc.procsrv_up as u8,
                svc.fs_replies,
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
                    "# product halt net: replies={} net_exit={}",
                    svc.net_replies, net_exit as u8
                );
            }
            #[cfg(feature = "product-exec")]
            {
                let mut w = PlatformWriter(platform);
                let _ = writeln!(w, "# product halt exec: execs={}", svc.execs);
            }
            platform.halt(0)
        }
        if platform.now_ticks().wrapping_sub(start) > WATCHDOG_SECS * platform.timebase_hz() {
            fail(platform, "watchdog: shell khong thoat");
        }
    }
}
