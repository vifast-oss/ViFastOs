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
};
use vifast_plat_common::{Platform, PlatformWriter};
use vifast_plat_riscv64::obj as aobj;
// **`KT-424`** — `TrapFrame`/`REG_SP` là kiểu/lệnh **luôn** dùng (`Task.tf` của procsrv + shell,
// `tf.x[REG_SP]` lúc nạp ảnh) nên import **không** được gate theo feature. Trước `KT-424` nó bị
// gate `any(product-fs, product-rng, product-input, product-gpu)` ⇒ **ba** tổ hợp ảnh
// (`product-shell`, `product-net`, `product-exec`) **không biên dịch được**; `product-all` che mất
// vì nó bật `product-fs`. Phát hiện khi quét ma trận feature của W10c; sửa bằng **một** import
// vô điều kiện (không đổi ảnh nào đang build được — cùng một import).
use vifast_plat_riscv64::trap::{TrapFrame, REG_SP};
use vifast_plat_riscv64::user::{self, LoadedInit, Stop};
use vifast_plat_riscv64::{core_bridge, uart_console, Riscv64Virt};

use crate::proc_abi::*;
#[cfg(feature = "product-exec")]
use crate::proc_exec;
/// **`KT-422c`** — rig U-mode của driver `virtio-blk` + `vifast-fs` (thay `proc_fs.rs` của
/// `KT-77c`, đã xoá cùng driver S-mode).
#[cfg(feature = "product-fs")]
use crate::proc_fs_srv;
/// **`KT-423j-b`** — rig cap của driver `virtio-gpu` U-mode (`vifast-gpusrv`, `KT-423`).
#[cfg(feature = "product-gpu")]
use crate::proc_gpu;
/// **`KT-423j`** — rig cap của driver `virtio-keyboard` U-mode (`vifast-inputsrv`, `KT-423c`).
#[cfg(feature = "product-input")]
use crate::proc_input;
#[cfg(feature = "product-net")]
use crate::proc_netsrv;
#[cfg(feature = "product-exec")]
use crate::proc_pci;
/// **`KT-423j`** — rig cap của driver `virtio-rng` U-mode (`vifast-rngsrv`, `KT-423d`).
#[cfg(feature = "product-rng")]
use crate::proc_rng;

use crate::proc_abi::ep;
#[cfg(feature = "product-fs")]
use crate::{loop_svc, mem_svc};

/// **`KT-420e`** — ô chương trình U-mode của probe PCI (`user::MAX_PROCS = 6`: ô 0 `procsrv`,
/// 1 `shell`, 2 `netsrv`, **3** probe, **4** `fs_qemu`).
#[cfg(feature = "product-exec")]
const SLOT_PCI: usize = 3;

/// **`KT-422c`** — ô chương trình U-mode của `fs_qemu` (driver `virtio-blk` + `vifast-fs`).
#[cfg(feature = "product-fs")]
const SLOT_FS: usize = 4;

/// **`KT-423j`** — ô chương trình U-mode của `rng_qemu`. **Dùng lại ô 2** (`netsrv`) thay vì mở
/// ô mới: `vifast_plat_riscv64::user::MAX_PROCS` là **6** và `product-all` đã dùng `0..4`; ảnh
/// `product-rng` (chỉ `product-shell`) không có netsrv nên ô 2 trống, và `#[cfg]` dưới đây khoá
/// hai feature lại với nhau để không bao giờ hai tiến trình tranh một ô bảng dải.
#[cfg(feature = "product-rng")]
const SLOT_RNG: usize = 2;

/// Số lượt U-mode tối đa của `rng_qemu` (32 mẫu entropy 64 B + bring-up); chặn trên fail-closed,
/// không phải ngưỡng thời gian.
#[cfg(feature = "product-rng")]
const RNG_BOOT_TURNS: usize = 64;

/// **`KT-423j`** — ô chương trình U-mode của `input_qemu` (dùng lại ô 2 như `rng_qemu`: mỗi ảnh
/// chỉ bật **một** server thiết bị, và `MAX_PROCS` của loader là **6** — không mở ô mới).
#[cfg(feature = "product-input")]
const SLOT_INPUT: usize = 2;

/// Số lượt U-mode tối đa của `input_qemu` (8 lượt poll × `Yield` + bring-up); chặn trên
/// fail-closed, **không** phải ngưỡng thời gian.
#[cfg(feature = "product-input")]
const INPUT_BOOT_TURNS: usize = 24;

/// **`KT-423j-b`** — ô chương trình U-mode của `gpu_qemu` (dùng lại ô 2 như `rng_qemu`/
/// `input_qemu`: mỗi ảnh chỉ bật **một** server thiết bị, `MAX_PROCS` của loader là **6**).
#[cfg(feature = "product-gpu")]
const SLOT_GPU: usize = 2;

/// Số lượt U-mode tối đa của `gpu_qemu` (init + 6 lệnh 2D + tô framebuffer + flush); chặn trên
/// fail-closed, **không** phải ngưỡng thời gian.
#[cfg(feature = "product-gpu")]
const GPU_BOOT_TURNS: usize = 32;

/// **`KT-422c` — CHẶN KỸ THUẬT, `false`**: `fs_qemu` nạp được (12 trang stack, ảnh 68 KiB) nhưng
/// **`Fs::mount` cần ~50 KiB stack** (`Fs` 13,4 KiB × 2-3 bản: `empty` → `mount` → ô trả về, cộng
/// journal/superblock buffer), vượt trần 48 KiB mà loader cho phép (`MAX_INIT_PAGES = 32`; 13
/// trang ⇒ `Obj(NotEnoughMemory)`). Hai đường sửa **không** nới ngưỡng, chưa làm trong task này:
/// (a) `vifast-fs`: `mount_into(&mut ...)` không-copy — cần `MaybeUninit` (crate đang
/// `forbid(unsafe_code)`); (b) shim U-mode: ô `static` an toàn cho `Fs` (thêm `unsafe` ngoài
/// `plat-*` ⇒ trái ràng buộc). Bật lại khi một trong hai có; driver đã **chạy thật** (`# blk:`
/// tới `q=8 flush=1` trước khi mount).
#[cfg(feature = "product-fs")]
const FS_SRV_ENABLED: bool = true;

/// Số lượt U-mode tối đa của probe trước khi coi là treo (probe chỉ in 1–2 dòng rồi `Exit`;
/// 8 lượt là **chặn trên** fail-closed, không phải ngưỡng thời gian).
#[cfg(feature = "product-exec")]
const PCI_PROBE_TURNS: usize = 8;
/// Số lượt tối đa chạy `netsrv` **ngay trong khối nạp** (`KT-421c`): đủ cho DHCP + ping + hai
/// phiên `socket.vidl` + `SERVE_TURNS` vòng phục vụ rồi `Exit` (mỗi lượt là một `turn`).
const NETSRV_BOOT_TURNS: usize = 64;

/// ELF U-mode do `build.rs` sinh (cùng nguồn với ảnh test: `init/procsrv_user.rs`,
/// `init/shell_user.rs`); `CARGO_FEATURE_USER` bật ⇒ `build.rs` đã sinh hai tệp này.
static PROCSRV_ELF: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/procsrv.elf"));
static SHELL_ELF: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/shell.elf"));
/// **`KT-422c`** — FS server U-mode của ảnh sản phẩm (`product-fs`): **driver `virtio-blk`
/// thật** + `vifast-fs` (crate `vifast-blksrv`/`vifast-fssrv`, `forbid(unsafe_code)`). Cnode
/// riêng do [`proc_fs_srv::build`] dựng; không nạp ở ảnh không bật feature.
#[cfg(feature = "product-fs")]
static FS_QEMU_ELF: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/fs_qemu.elf"));
/// **`KT-421c`** — net server U-mode của ảnh sản phẩm (`product-net`): **driver `virtio-net`
/// thật** + ngăn xếp `vifast-net` + `socket.vidl` (crate `vifast-netsrv`, `forbid(unsafe_code)`).
/// Cnode riêng do [`proc_netsrv::build`] dựng; không nạp ở ảnh không bật feature.
#[cfg(feature = "product-net")]
static NETSRV_ELF: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/netsrv_qemu.elf"));
/// **`KT-423j`** — entropy server U-mode của ảnh sản phẩm (`product-rng`): **driver
/// `virtio-rng` thật** + cổng chất lượng `rngdev` (crate `vifast-rngsrv`,
/// `forbid(unsafe_code)`). Cnode riêng do [`proc_rng::build`] dựng.
#[cfg(feature = "product-rng")]
static RNG_QEMU_ELF: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/rng_qemu.elf"));
/// **`KT-423j`** — bàn phím server U-mode của ảnh sản phẩm (`product-input`): **driver
/// `virtio-keyboard` thật** (hai virtqueue) + giải mã `EV_KEY` → ASCII (crate `vifast-inputsrv`,
/// `forbid(unsafe_code)`). Cnode riêng do [`proc_input::build`] dựng.
#[cfg(feature = "product-input")]
static INPUT_QEMU_ELF: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/input_qemu.elf"));
/// **`KT-423j-b`** — GPU server U-mode của ảnh sản phẩm (`product-gpu`): **driver `virtio-gpu`
/// 2D thật** + tô 4 vùng màu + `sha` (crate `vifast-gpusrv`, `forbid(unsafe_code)`). Cnode riêng
/// do [`proc_gpu::build`] dựng.
#[cfg(feature = "product-gpu")]
static GPU_QEMU_ELF: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/gpu_qemu.elf"));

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
    /// **`KT-425`** — lượt trước chặn ở IPC ⇒ nạp lại `a0..a6` (`apply_ipc_return`).
    blocked: bool,
}

/// Cap/slot kernel dựng cho procsrv/shell — bố cục slot lấy từ [`crate::proc_abi`].
struct Rig {
    /// **`KT-420e`** — CNode gốc của ảnh (ô 0 = cap `Untyped` core; probe PCI dùng cùng nguồn byte).
    root: ObjId,
    tcb: [SlotRef; N_TCB],
    tcb_obj: [ObjId; N_TCB],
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
            m.sched_control_configure(ctl, sc[i], 1_000, 10_000)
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
fn service(m: &mut Machine, rig: &mut Rig, svc: &mut Svc) {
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
#[cfg(any(
    feature = "product-exec",
    feature = "product-rng",
    feature = "product-input",
    feature = "product-gpu"
))]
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
#[cfg(any(
    feature = "product-exec",
    feature = "product-rng",
    feature = "product-input",
    feature = "product-gpu"
))]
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
    feature = "product-gpu"
))]
fn device_srv_open(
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

/// **`KT-423j`** — nạp **một** server thiết bị U-mode vào ô `slot`, dựng cspace riêng của rig, chạy
/// **bounded** tới `Exit`/`Halt`/`Fault` rồi `release()` toàn bộ VSpace/Frame.
///
/// `release()` là **bắt buộc**, không phải tối ưu: VM chỉ có `MAX_MAPPINGS = 64` slot và một ảnh
/// U-mode giữ vài chục slot sống — để nó sống tiếp thì `Tcb.Exec`/các tác vụ sau hết slot
/// (`KT-421c`/`KT-422c` đã đo `# product exec: err=3`).
///
/// `arena`/`build` nhận tường minh để hàm này **không** biết gì về loại thiết bị: mỗi rig giữ
/// quyết định cspace/arena của mình (`proc_rng`, `proc_input`, …), đây chỉ là **một** đường chạy.
#[cfg(any(
    feature = "product-rng",
    feature = "product-input",
    feature = "product-gpu"
))]
#[allow(clippy::too_many_arguments)]
fn run_device_srv<A, B>(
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
    A: Fn(&mut Machine) -> Result<CapId, &'static str>,
    B: Fn(&mut Machine, ObjId, SlotRef, CapId, CapId) -> ObjId,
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
    let mut task = Task {
        slot,
        loaded,
        tf: TrapFrame::zeroed(),
        exited: false,
        blocked: false,
    };
    task.tf.x[REG_SP] = user::USER_STACK_TOP;
    task.tf.sepc = task.loaded.entry;
    user::enable_multitask(true);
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
    // **`KT-425`** — `procsrv` **4 trang stack** (thay 8): chỉ in dòng ≤ 64 B ra UART, 16 KiB dư;
    // nhường slot mapping cho namesrv (cùng khuôn shell 5→3 trang của `KT-423g`).
    let procsrv = match user::load_init_slot_with_stack(PROCSRV_ELF, load_untyped, SLOT_PROCSRV, 4)
    {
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
    // **`KT-422c`** — shell **5 trang (20 KiB)** thay 8: nhường **3 slot mapping** cho `exec` con
    // (ngân sách `MAX_MAPPINGS = 64` của VM đã dùng 59 với shell + fs U-mode).
    // **`KT-423g`** — **3 trang (12 KiB)**: ảnh `/nvmesrv.elf` (driver + DMA, 8 trang segment)
    // cần thêm 2 slot **trong lúc nạp** (`MAX_MAPPINGS` tính trước khi ảnh shell cũ được thu hồi);
    // đo được `# product exec: err=3` khi shell còn 5 trang. Không nới `MAX_MAPPINGS`.
    // **`KT-425`** — shell **2 trang**: nhường 1 slot mapping (`MAX_MAPPINGS = 64`) cho namesrv;
    // shell chỉ chạy **trước** `exec` (con nhận stack 1 trang riêng). Không nới hằng nào.
    let shell = match user::load_init_slot_with_stack(SHELL_ELF, load_untyped, SLOT_SHELL, 2) {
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
    // **`KT-421c`** — phần mạng **duy nhất** còn ở kernel: **gán BAR** cho `virtio-net` (QEMU
    // `virt` không có firmware nào gán — chính sách **nền tảng**, không phải driver). Driver +
    // ngăn xếp + `socket.vidl` chạy ở `netsrv` U-mode; kernel chỉ cấp cap boot (`proc_netsrv::build`).
    // **KT-342a (D2-249)** — **không có NIC** ⇒ chạy tiếp **không mạng**; có thiết bị mà gán BAR
    // hỏng ⇒ PANIC có tên (fail-closed).
    #[cfg(feature = "product-net")]
    let net_device = match proc_netsrv::open() {
        Ok(()) => true,
        Err(proc_netsrv::NetOpenError::NoDevice) => {
            let mut w = PlatformWriter(platform);
            let _ = writeln!(w, "# product net: no device (chạy tiếp không mạng)");
            false
        }
        Err(why) => fail(platform, why.reason()),
    };

    let mut rig = build_rig(core_untyped);
    // **`KT-423g`** (`D2-278`) — khung DMA **2 MiB** cho driver NVMe, cấp **trước** khi rig FS dựng
    // (rig FS giữ 24 MiB ảnh và đã cạn cửa sổ `Untyped` RAM 8 MiB của nó). Nguồn: `load_untyped`
    // (Untyped nạp ảnh, 24 MiB, mới dùng ~1 MiB) — `put_cap` vào ô 62 của cnode gốc để có
    // `SlotRef` cho `retype` (API `Machine::retype` nhận `SlotRef`). Ô 62 **không** thuộc
    // `BootCapLayout` nên ảnh U-mode **không** thấy thêm quyền nào (không nới khe `Untyped`).
    // **`KT-423g`** (`D2-278`) — nhớ cap `Untyped` **nạp ảnh** (`load_untyped`, 24 MiB, mới dùng
    // ~1 MiB) để rig cấp cho ảnh driver ở ô 36: ảnh tự `Retype(Frame, 2 MiB)` **qua ABI** (đường
    // duy nhất hỗ trợ `Frame` — `Machine::retype` nội bộ trả `NotSupported` 18, đo `run25`), còn
    // `Untyped` RAM của rig FS đã cạn (`NotEnoughMemory` 9, đo `run15`). Không nới khe Untyped.
    #[cfg(any(feature = "product-fs", feature = "product-exec"))]
    {
        crate::proc_nvme::remember_load_untyped(load_untyped);
        // Khung **2 MiB** trên **RAM thật** (`add_boot_frame` — không đốt khe `Untyped` nào, cùng
        // khuôn `proc_fs_srv` cho arena thiết bị). PA đã reserved trong `proc_nvme::DMA_FRAME_PA`.
        if let Ok(frame) =
            core_bridge::with_machine(|m| m.add_boot_frame(crate::proc_nvme::DMA_FRAME_PA, 21))
        {
            crate::proc_nvme::remember_dma_frame(frame);
        }
    }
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
            ep::PROC,
            ep::PS,
            ep::EVENTS,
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
    // **`KT-423j`** — **cutover #3, phần còn nợ**: nối server thiết bị **U-mode** vào ảnh thật.
    // Kernel chỉ **gán BAR** (`proc_<kind>::open`, firmware-less `rv`) rồi cấp **năm** cap boot
    // (`proc_<kind>::build`); driver + virtqueue + evidence chạy **trong** U-mode. Runner
    // `v2/test/boot/{rng,input}.sh` chấm dòng `# rng:`/`# input:` — trước `KT-423j` chỉ kiểm
    // "driver đã rời kernel", tức **không** có bằng chứng runtime nào.
    // **Không có thiết bị** ⇒ `# product <kind>: no device` + boot tiếp (`KT-342a`); có thiết bị mà
    // gán BAR hỏng ⇒ `fail` có tên (fail-closed, không chạy nửa đường).
    #[cfg(feature = "product-rng")]
    let rng_present = device_srv_open(
        platform,
        proc_rng::open().map_err(|e| match e {
            proc_rng::RngOpenError::NoDevice => None,
            other => Some(other.reason()),
        }),
        "rng",
    );
    #[cfg(feature = "product-rng")]
    if rng_present {
        run_device_srv(
            platform,
            rig.root,
            "rng",
            SLOT_RNG,
            RNG_BOOT_TURNS,
            proc_rng::DEV_PA_BASE,
            proc_rng::RAM_ARENA_BYTES,
            RNG_QEMU_ELF,
            |m| proc_rng::arena(m).map_err(|e| e.reason()),
            |m, root, us, vspace, ram| proc_rng::build(m, root, us, vspace, ram).tcb_obj,
        );
    }
    #[cfg(feature = "product-input")]
    let input_present = device_srv_open(
        platform,
        proc_input::open().map_err(|e| match e {
            proc_input::InputOpenError::NoDevice => None,
            other => Some(other.reason()),
        }),
        "input",
    );
    #[cfg(feature = "product-input")]
    if input_present {
        run_device_srv(
            platform,
            rig.root,
            "input",
            SLOT_INPUT,
            INPUT_BOOT_TURNS,
            proc_input::DEV_PA_BASE,
            proc_input::RAM_ARENA_BYTES,
            INPUT_QEMU_ELF,
            |m| proc_input::arena(m).map_err(|e| e.reason()),
            |m, root, us, vspace, ram| proc_input::build(m, root, us, vspace, ram).tcb_obj,
        );
    }
    #[cfg(feature = "product-gpu")]
    let gpu_present = device_srv_open(
        platform,
        proc_gpu::open().map_err(|e| match e {
            proc_gpu::GpuOpenError::NoDevice => None,
            other => Some(other.reason()),
        }),
        "gpu",
    );
    #[cfg(feature = "product-gpu")]
    if gpu_present {
        run_device_srv(
            platform,
            rig.root,
            "gpu",
            SLOT_GPU,
            GPU_BOOT_TURNS,
            proc_gpu::DEV_PA_BASE,
            proc_gpu::RAM_ARENA_BYTES,
            GPU_QEMU_ELF,
            |m| proc_gpu::arena(m).map_err(|e| e.reason()),
            |m, root, us, vspace, ram| proc_gpu::build(m, root, us, vspace, ram).tcb_obj,
        );
    }
    // **`KT-422c`** — phần **duy nhất** còn ở kernel cho đĩa/FS: **gán BAR** cho `virtio-blk`
    // (firmware-less `rv`: chính sách **nền tảng**, không phải driver). Driver + `vifast-fs` +
    // giao thức FS chạy hoàn toàn ở `fs_qemu` U-mode; kernel chỉ cấp cap (`proc_fs_srv`) và
    // chuyển lượt. **Không có đĩa** ⇒ chạy tiếp không FS (`KT-342a`), không PANIC.
    #[cfg(feature = "product-fs")]
    let fs_device = FS_SRV_ENABLED
        && match proc_fs_srv::open() {
            Ok(()) => true,
            Err(proc_fs_srv::FsOpenError::NoDevice) => {
                let mut w = PlatformWriter(platform);
                let _ = writeln!(w, "# product fs: no device (chay tiep khong FS)");
                false
            }
            Err(why) => fail(platform, why.reason()),
        };

    #[cfg(feature = "product-net")]
    let netsrv = if net_device {
        // **`KT-421c`** — nguồn nhớ riêng của netsrv: `Untyped` RAM 8 MiB căn 2 MiB. Ảnh U-mode
        // thật (~86 KiB text + stack 32 KiB) **không vừa** arena `U0` 96 KiB dùng chung cho
        // procsrv/shell (đo được `Obj(NotEnoughMemory)`), nên nạp từ **chính** arena DMA của
        // driver rồi đặt cap đó vào ô 36 — cùng một Untyped, không đốt thêm khe.
        let net_ram = match core_bridge::with_machine(proc_netsrv::arena) {
            Ok(cap) => cap,
            Err(why) => fail(platform, why.reason()),
        };
        match user::load_init_slot(NETSRV_ELF, net_ram, SLOT_NETSRV) {
            Ok(loaded) => {
                if !loaded.check_ok || loaded.wx_pages != 0 || !loaded.high_half_unmapped {
                    fail(platform, "netsrv: ke hoach nap sai (W^X/cờ)");
                }
                // cspace riêng + 5 cap boot + TCB/SC. Ordinal sau probe: tổng 6 Untyped của máy
                // (core + U0/U1 + U2 + probe ram/dev + net ram/dev) đúng trần `MAX_UNTYPEDS`.
                let net_rig = core_bridge::with_machine(|m| {
                    proc_netsrv::build(
                        m,
                        rig.root,
                        SlotRef::new(rig.root, 0),
                        loaded.vspace,
                        net_ram,
                    )
                });
                {
                    let mut w = PlatformWriter(platform);
                    let _ = writeln!(
                        w,
                        "# product net: u-mode rig ram_untyped=8MiB dev_pa=0x{:x} ecam=0x{:x} tcb={}",
                        proc_netsrv::DEV_PA_BASE,
                        vifast_plat_riscv64::pci::ECAM_BASE,
                        net_rig.tcb_obj
                    );
                }
                // **`KT-421c`** — chạy netsrv **ngay** (bounded) tới `Exit` rồi **thu hồi**
                // VSpace/Frame: VM chỉ có `MAX_MAPPINGS = 64` slot và ảnh 86 KiB giữ **32** slot
                // sống. Để nó sống tới lúc shell `run /hello.elf` thì `Tcb.Exec` hết slot
                // (`# product exec: err=3`) và probe PCI sau đó cũng `Obj(NotEnoughMemory)`.
                // `release()` là API loader đã có (`KT-69`), cùng khuôn `probe.loaded.release()`.
                let mut task = Task {
                    slot: SLOT_NETSRV,
                    loaded,
                    tf: TrapFrame::zeroed(),
                    exited: false,
                    blocked: false,
                };
                task.tf.x[REG_SP] = user::USER_STACK_TOP;
                task.tf.sepc = task.loaded.entry;
                user::enable_multitask(true);
                let mut turns = 0usize;
                let mut exit = None;
                while turns < NETSRV_BOOT_TURNS {
                    turns += 1;
                    match turn(&mut task, net_rig.tcb_obj) {
                        Some(Stop::Exit { code }) => {
                            exit = Some(code);
                            break;
                        }
                        Some(Stop::Fault) => {
                            exit = Some(u64::MAX);
                            break;
                        }
                        Some(Stop::Halt { .. }) => {
                            exit = Some(u64::MAX - 1);
                            break;
                        }
                        Some(Stop::Yield) | Some(Stop::Blocked(_)) | None => {}
                    }
                }
                task.loaded.release();
                Some((task, net_rig, exit))
            }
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
        }
    } else {
        None
    };

    // **`KT-420e`** (`D2-274` §2 Q3) — probe PCI: nạp `pci_probe.elf` vào ô [`SLOT_PCI`] rồi dựng
    // **cspace riêng** (`proc_pci::build`: 5 cap ô `35..39` + TCB/SC). Chạy **trước** shell (một
    // lượt bounded) để dòng `# pci:` nằm sớm trong log; fault/hỏng **không** chặn boot (probe là
    // **chẩn đoán**, cùng chính sách `product-net: no device` của `KT-342a`) — nhưng mọi bước
    // **cấp cap** hỏng thì `fail()` (fail-closed ở phần kernel, không im lặng).
    // **`KT-421c`** — hai cap hạ tầng của netsrv (ô 36/39) để probe **dùng lại** khi có NIC:
    // VM chỉ có 6 khe `Untyped` và boot đã dùng đủ. Không NIC ⇒ `None` (probe tự cấp).
    #[cfg(all(feature = "product-net", not(feature = "mut-no-netsrv")))]
    let net_reuse = netsrv.as_ref().map(|(_, rig, _)| rig.cnode);
    #[cfg(not(all(feature = "product-net", not(feature = "mut-no-netsrv"))))]
    let net_reuse: Option<ObjId> = None;
    // **`KT-422c`** — `Untyped` RAM 8 MiB của netsrv (fs + exec dùng lại; ảnh `product-fs` **không**
    // `product-net` ⇒ `None`, đường `proc_fs_srv::arena`).
    #[cfg(all(feature = "product-net", not(feature = "mut-no-netsrv")))]
    let net_ram = netsrv.as_ref().map(|(_, rig, _)| rig.ram);
    #[cfg(not(all(feature = "product-net", not(feature = "mut-no-netsrv"))))]
    let net_ram: Option<vifast_core::CapId> = None;

    #[cfg(feature = "product-exec")]
    let pci_probe = match user::load_init_slot(PCI_PROBE_ELF, load_untyped, SLOT_PCI) {
        Ok(loaded) => {
            if !loaded.check_ok || loaded.wx_pages != 0 || !loaded.high_half_unmapped {
                fail(platform, "pci probe: ke hoach nap sai (W^X/cờ)");
            }
            let pci = core_bridge::with_machine(|m| {
                proc_pci::build(
                    m,
                    rig.root,
                    SlotRef::new(rig.root, 0),
                    loaded.vspace,
                    net_reuse,
                )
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
                blocked: false,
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

    // **`KT-422c`** — nạp `fs_qemu.elf` (driver `virtio-blk` + `vifast-fs` U-mode) vào ô
    // [`SLOT_FS`]. Chương trình **sống tới khi shell `Exit`** (vòng `NBRecv → handle → NBSend`
    // thay `proc_fs::FsSvc` của kernel), nên nó được `turn` mỗi vòng chính — không `release()`
    // như netsrv/probe.
    // **`KT-422c`** — `Untyped` RAM 8 MiB của fs (netsrv's khi có NIC): dùng cho **cả** `exec` —
    // `U2` chỉ có cửa sổ PA **128 KiB** và đã dùng 116 KiB (đo: `pa_used=118784`),
    // `Tcb.Exec` con 8,5 KiB ⇒ `Load(Obj(NotEnoughMemory))`; cửa sổ PA 8 MiB của Untyped này còn.
    #[cfg(feature = "product-fs")]
    let mut fs_ram_cap: Option<vifast_core::CapId> = None;
    #[cfg(feature = "product-fs")]
    let mut fs_cnode: Option<vifast_core::ObjId> = None;
    #[cfg(feature = "product-fs")]
    let fs_srv = if fs_device {
        // **`KT-422c`** — ảnh `product-all` đã dùng **6/6** khe `Untyped`; `fs_qemu` **dùng lại**
        // đúng `Untyped` RAM 8 MiB của netsrv (cùng object, netsrv đã `release()` VSpace/Frame
        // trước khối này). Ảnh **không** NIC dùng `proc_fs_srv::arena` (khe thứ 5) — nếu vùng đó
        // cũng không cấp được thì **không PANIC**: báo `no device` rồi chạy tiếp (ca âm `no-net`
        // của runner yêu cầu OS vẫn boot).
        let fs_ram_opt: Option<vifast_core::CapId> =
            net_ram.or_else(|| core_bridge::with_machine(proc_fs_srv::arena).ok());
        match fs_ram_opt {
            Some(fs_ram) => {
                fs_ram_cap = Some(fs_ram);
                // Stack **48 KiB** (12 trang, không phải 8): `Fs` (inode + bitmap + journal) **sống trên
                // stack** cả đời server và `vifast_fs::mount` dùng thêm buffer; đo được 32 KiB **tràn**
                // 4,3 KiB (`scause=0xf` tại `0x400f6f08`) ⇒ cấp dư, không nới ngưỡng nào.
                // **`KT-422c`** — stack **4 trang (16 KiB)**: `Fs` nay ở `.bss` (StaticSlot + `initialize()`
                // tại chỗ) nên chỉ cần buffer mount ~1 KiB; giữ **ngân sách mapping 64** cho `exec`
                // (`shell 28 + fs 24 + con 12 = 64` — đo được `Load(Obj(NotEnoughMemory))` ở 8 trang).
                match user::load_init_slot_with_stack(FS_QEMU_ELF, fs_ram, SLOT_FS, 3) {
                    Ok(loaded) => {
                        if !loaded.check_ok || loaded.wx_pages != 0 || !loaded.high_half_unmapped {
                            fail(platform, "fs_qemu: ke hoach nap sai (W^X/cờ)");
                        }
                        // **`KT-422c`** — trang IPC buffer của loader (VA `USER_IPC_BUFFER_VA`) để bind
                        // vào TCB fs (`Recv` đọc header 60 word; thiếu ⇒ `Alignment` 5).
                        let mut ipc_frame = None;
                        for i in 0..crate::proc_fs_srv::FS_CNODE_SLOTS {
                            if loaded.pages.va(i)
                                == vifast_plat_riscv64::ipc_buffer::USER_IPC_BUFFER_VA
                            {
                                ipc_frame = Some(loaded.pages.cap(i));
                                break;
                            }
                        }
                        let Some(ipc_frame) = ipc_frame else {
                            fail(platform, "fs_qemu: khong tim thay trang IPC buffer");
                        };
                        let srv = core_bridge::with_machine(|m| {
                            let srv = proc_fs_srv::build(
                                m,
                                rig.root,
                                SlotRef::new(rig.root, 0),
                                loaded.vspace,
                                fs_ram,
                                net_reuse,
                                ipc_frame,
                            );
                            // **`KT-423h`** — kênh `blk.vidl` giữa `fssrv` và `nvmesrv`
                            // (`run /nvmesrv.elf`): 3 Endpoint + 1 Frame 4 KiB dùng chung, cấp
                            // **một lần** lúc boot; `exec` giữ nguyên cnode gốc nên ảnh driver
                            // thấy đúng ô 43/46/47/48. 0 dòng driver, 0 dòng FS trong kernel.
                            let _ = crate::proc_nvme::publish(m, rig.root, srv.cnode);
                            srv
                        });
                        // **`KT-423g`** (`D2-278`) — nhớ CNode của rig FS: nguồn **copy** 5 cap hạ tầng
                        // cho ảnh `/nvmesrv.elf` khi shell `run` nó (`proc_nvme::lend`). Chính sách
                        // nền tảng, 0 dòng driver.
                        crate::proc_nvme::remember_fs(srv.cnode);
                        fs_cnode = Some(srv.cnode);
                        // **`KT-423g`** — khung **2 MiB** riêng cho arena DMA của driver NVMe,
                        // retype từ `Untyped` **nạp ảnh** (`load_untyped`): `Untyped` RAM của rig
                        // FS đã cạn (đo `NotEnoughMemory` 9 với `Retype(Frame, 2 MiB)`).
                        // Không nới khe `Untyped` nào — đây vẫn là 1 `Untyped` đã có.
                        // Ô `0` của cnode gốc **chính là** cap `Untyped` lõi (`build_rig` đặt ở đó;
                        // `proc_fs_srv::build` cũng nhận `SlotRef::new(root, 0)` làm nguồn byte).
                        if let Ok(frame) = core_bridge::with_machine(|m| {
                            m.retype(
                                SlotRef::new(rig.root, 0),
                                vifast_core::ObjType::Frame,
                                21,
                                0,
                            )
                        }) {
                            crate::proc_nvme::remember_dma_frame(frame);
                        }
                        {
                            let mut w = PlatformWriter(platform);
                            let _ = writeln!(
                        w,
                        "# product fs: u-mode rig ram_untyped=8MiB dev_pa=0x{:x} ecam=0x{:x} tcb={} mappings={}",
                        proc_fs_srv::DEV_PA_BASE,
                        vifast_plat_riscv64::pci::ECAM_BASE,
                        srv.tcb_obj,
                        vifast_plat_riscv64::obj::layer().counts().mappings
                    );
                        }
                        let mut task = Task {
                            slot: SLOT_FS,
                            loaded,
                            tf: TrapFrame::zeroed(),
                            exited: false,
                            blocked: false,
                        };
                        task.tf.x[REG_SP] = user::USER_STACK_TOP;
                        task.tf.sepc = task.loaded.entry;
                        Some((task, srv.tcb_obj))
                    }
                    Err(error) => {
                        let mut w = PlatformWriter(platform);
                        let _ = writeln!(
                            w,
                            "# product load: fs_qemu that bai kind={} ({:?})",
                            error.name(),
                            error
                        );
                        None
                    }
                }
            }
            None => {
                let mut w = PlatformWriter(platform);
                let _ = writeln!(
                    w,
                    "# product fs: no device (khong du Untyped 8 MiB khi anh khong NIC)"
                );
                None
            }
        }
    } else {
        None
    };

    // **`KT-421c`** — nạp `netsrv_qemu.elf` (driver U-mode thật) vào ô [`SLOT_NETSRV`] **chỉ khi**
    // có thiết bị mạng; cùng loader `vifast-elf` + W^X của shell/procsrv. Không NIC ⇒ không nạp
    // (boot tiếp — `KT-342a`).
    // **`KT-422c`** — `exec` nạp con bằng **cùng** `Untyped` 8 MiB với fs (khi FS U-mode bật):
    // cửa sổ PA 8 MiB còn chỗ; `U2` (128 KiB cửa sổ PA) đã cạn. Không nới hằng số nào.
    let mut exec_untyped = load_untyped;
    #[cfg(feature = "product-fs")]
    {
        if let Some(cap) = fs_ram_cap {
            exec_untyped = cap;
        }
    }
    #[allow(unused_variables)]
    let exec_untyped = exec_untyped;

    let mut tasks = [
        Task {
            slot: SLOT_PROCSRV,
            loaded: procsrv,
            tf: TrapFrame::zeroed(),
            exited: false,
            blocked: false,
        },
        Task {
            slot: SLOT_SHELL,
            loaded: shell,
            tf: TrapFrame::zeroed(),
            exited: false,
            blocked: false,
        },
    ];
    for task in tasks.iter_mut() {
        task.tf.x[REG_SP] = user::USER_STACK_TOP;
        task.tf.sepc = task.loaded.entry;
    }
    // netsrv đã **chạy xong và tự trả tài nguyên** trong khối nạp của nó (xem trên): vòng chính
    // chỉ còn kiểm `exited` để in evidence halt.
    #[cfg(feature = "product-net")]
    let (mut net_task, net_rig, mut net_exit) = match netsrv {
        Some((task, rig, exit)) => (Some(task), Some(rig), exit),
        None => (None, None, None),
    };
    // **`KT-422c`** — fs_qemu **sống** trong vòng chính (không `release()`): mỗi vòng một lượt
    // `NBRecv → handle → NBSend`, đủ để phục vụ mọi lệnh FS của shell + các khối `EXEC_DATA`.
    #[cfg(feature = "product-fs")]
    let (mut fs_task, fs_tcb, mut fs_exit) = match fs_srv {
        Some((task, tcb_obj)) => (Some(task), Some(tcb_obj), None),
        None => (None, None, None),
    };
    // **`KT-425`** — namesrv nạp **muộn** (sau `exec` đầu tiên): `MAX_OBJECTS = 96` /
    // `MAX_MAPPINGS = 64` là ngân sách cả ảnh; lúc `exec`, VSpace cũ của shell **chưa** thu hồi.
    // **`KT-425`** — namesrv U-mode (ô 5) nạp **sau** `exec`; `Recv` chặn trên `NS_EP`.
    #[cfg(feature = "product-fs")]
    let mut ns_task: Option<Task> = None;
    #[cfg(feature = "product-fs")]
    let mut ns_tcb: Option<vifast_core::ObjId> = None;
    #[cfg(feature = "product-fs")]
    let mut ns_exit: Option<u64> = None;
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
            core_bridge::with_machine(|m| service(m, &mut rig, &mut svc));
            // **KT-342**: `run <path>` của shell ⇒ kernel-mediated `exec` (D2-96). Thành công thì
            // trapframe của ô shell đã trỏ ảnh mới; lỗi thì kernel trả `EXEC_REPLY` cho shell.
            #[cfg(feature = "product-exec")]
            if idx == T_SHELL {
                let task = &mut tasks[T_SHELL];
                // **`KT-422c`** — ELF đến từ **U-mode FS** qua `EXEC_DATA` (shell đọc `OP_CAT` rồi
                // chuyển từng khối 24 B); kernel **không** còn đọc tệp (`vifast-fs` đã rời kernel).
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
                        // Nạp namesrv ngay sau `exec` (trước lượt đầu ảnh mới) — một lần.
                        #[cfg(feature = "product-fs")]
                        if ns_task.is_none() {
                            if let Some((loaded, tf, tcb_obj)) =
                                crate::proc_namesrv::load(rig.root, fs_ram_cap, fs_cnode)
                            {
                                ns_task = Some(Task {
                                    slot: crate::proc_namesrv::SLOT,
                                    loaded,
                                    tf,
                                    exited: false,
                                    blocked: false,
                                });
                                ns_tcb = Some(tcb_obj);
                            }
                        }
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
                        // **`KT-428`** (`D2-283`) — bằng chứng bundle cap của ảnh `exec` (ô
                        // root + TCB/SC dự phòng). Chỉ in khi ảnh thuộc diện bundle ⇒ ảnh khác
                        // giữ **nguyên** log (0 dòng mới).
                        if done.bundle != 0 {
                            let mut w = PlatformWriter(platform);
                            let _ = writeln!(
                                w,
                                "# product exec bundle: path={} vspace={} ipc={} buf={} tcb={} sc={} buf_va=0x{:x} ok={} err={} step={}",
                                shown,
                                proc_exec::EXEC_VSPACE_SLOT,
                                proc_exec::EXEC_IPC_SLOT,
                                proc_exec::EXEC_BUF_SLOT,
                                proc_exec::EXEC_TCB_SLOT,
                                proc_exec::EXEC_SC_SLOT,
                                proc_exec::DATA_FRAME_VA,
                                (done.bundle == 1) as u8,
                                done.bundle_err,
                                done.bundle_step
                            );
                        }
                    }
                    proc_exec::Outcome::Failed(code) => {
                        // Bằng chứng **có ích** (không phải debug tạm): ngân sách object/mapping
                        // còn lại lúc `exec` hỏng — đây là nút thắt của ảnh `product-all`
                        // (`shell + fs U-mode` giữ VSpace sống cả phiên).
                        let counts = vifast_plat_riscv64::obj::layer().counts();
                        let mut w = PlatformWriter(platform);
                        let _ = writeln!(
                            w,
                            "# product exec: err={code} mappings={} frames={} objects={} caps={} vspaces={}",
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
        // **`KT-422c`** — một lượt `fs_qemu` U-mode: `NBRecv` request của shell → `Fs` → `NBSend`
        // reply (một request một reply, cùng khuôn `MemSvc`/`LoopSvc` nhưng chạy ở U-mode). Server
        // **sống** tới khi shell thoát; `Exit`/`Fault` bất thường chỉ ghi nhận + in ở dòng halt
        // (runner thiếu `# fs:`/`# shell:` sẽ đỏ đúng lý do).
        #[cfg(feature = "product-fs")]
        if let (Some(task), Some(tcb_obj)) = (fs_task.as_mut(), fs_tcb) {
            if !task.exited {
                match turn(task, tcb_obj) {
                    Some(Stop::Exit { code }) => fs_exit = Some(code),
                    Some(Stop::Fault) => fs_exit = Some(u64::MAX),
                    Some(Stop::Halt { .. }) => fs_exit = Some(u64::MAX - 1),
                    Some(Stop::Yield) | Some(Stop::Blocked(_)) | None => {}
                }
            }
        }
        #[cfg(feature = "product-fs")]
        if let (Some(task), Some(tcb_obj)) = (ns_task.as_mut(), ns_tcb) {
            if !task.exited {
                match turn(task, tcb_obj) {
                    Some(Stop::Exit { code }) => ns_exit = Some(code),
                    Some(Stop::Fault) => ns_exit = Some(u64::MAX),
                    Some(Stop::Halt { .. }) => ns_exit = Some(u64::MAX - 1),
                    Some(Stop::Yield) | Some(Stop::Blocked(_)) | None => {}
                }
            }
        }
        // **`KT-421c`** — một lượt `netsrv` U-mode: chương trình tự chạy DHCP → ping → phiên
        // `socket.vidl` → vòng phục vụ hữu hạn rồi `Exit` (trong **một** lượt `turn`). Fault/halt
        // bất thường **không** chặn boot (net là năng lực phụ như probe PCI); runner sẽ thiếu
        // dòng `# net:` và đỏ đúng lý do.
        #[cfg(all(feature = "product-net", not(feature = "mut-no-netsrv")))]
        if let (Some(task), Some(net_rig)) = (net_task.as_mut(), net_rig.as_ref()) {
            if shell_code.is_none() && !task.exited {
                match turn(task, net_rig.tcb_obj) {
                    Some(Stop::Exit { code }) => net_exit = Some(code),
                    Some(Stop::Fault) => net_exit = Some(u64::MAX),
                    Some(Stop::Halt { .. }) => net_exit = Some(u64::MAX - 1),
                    Some(Stop::Yield) | Some(Stop::Blocked(_)) | None => {}
                }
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
            {
                let mut w = PlatformWriter(platform);
                let _ = writeln!(
                    w,
                    "# product halt ns: u-mode_exit={} ran={}",
                    ns_exit.map(|code| code as i64).unwrap_or(-1),
                    ns_task.is_some() as u8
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
