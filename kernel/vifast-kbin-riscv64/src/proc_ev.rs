// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`Q-12`** (`KT-731`) — **chuỗi bằng chứng của vòng chạy U-mode** (dời khỏi
//! [`crate::proc_rt`]): tên trạng thái [`Stop`], dòng `# product thread:` của luồng con và bốn
//! dòng `# preempt:`/`# smp:`/`# perhart:`/`# tlb:` in lúc halt.
//!
//! # Vì sao phải tách (không phải viết lại cho đẹp)
//!
//! `proc_rt.rs` **đúng** trần R1 (`bin/lib/util.sh`: ≤ 1.500 dòng/tệp) — thêm một call-site
//! `spawn` là ĐỎ cổng luật. Luật dời hàm nói rõ: **dời trước, thêm sau**, giữ hành vi. Vì vậy
//! khối **thuần trình bày** ở đây (0 trạng thái, 0 quyết định, 0 khoá) chuyển nguyên văn: cùng
//! thứ tự in, cùng định dạng, cùng nguồn số. Đường dẫn công khai **không đổi** —
//! `crate::proc_rt::{stop_name, stop_code}` là `pub(crate) use` của hai hàm dưới đây.
//!
//! `proc_rt` giữ **vòng chạy** (`turn`/`service`/`run`); tệp này chỉ in.

use core::fmt::Write;

use vifast_core::{FaultKind, Message, MessageInfo, ObjId};
// Mission (`product-all`) giữ `Tcb.Suspend(Abort)` treo `T_VICTIM`; `profile-general` thay bằng
// kết liễu đúng con `spawn` (`KT-826`) ⇒ import chỉ còn dùng ở nhánh không General.
#[cfg(not(all(feature = "profile-general", feature = "product-exec")))]
use vifast_core::SuspendMode;
use vifast_plat_common::PlatformWriter;
use vifast_plat_riscv64::user::{self, Stop};
use vifast_plat_riscv64::Riscv64Virt;

use crate::proc_abi::*;
use crate::proc_rt::{Rig, T_KERN, T_PROCSRV, T_SHELL, T_VICTIM};

/// Tên [`Stop`] cho dòng evidence — không in `{:?}` để log ổn định.
// Hai hàm tên trạng thái dùng chung bởi `run_device_srv` + probe/exec của nhiều ảnh feature.
// `KT-435b`: `allow(dead_code)` thay `#[cfg(any(...))]` (5 feature); linker GC bỏ khi vắng người gọi.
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

/// **`KT-434`** — dòng `# product thread:` của **luồng con** do ảnh `exec` `Tcb.Resume` (cặp
/// TCB/SC dự phòng của bundle), gồm `parent_sp` của ảnh cha để chứng minh hai `sp` **khác** nhau
/// trong **một** trang stack.
#[allow(dead_code)]
pub(crate) fn thread_line(
    platform: &Riscv64Virt,
    tcb_obj: ObjId,
    child_sp: u64,
    parent_sp: u64,
    stop: Option<Stop>,
) {
    let mut w = PlatformWriter(platform);
    let _ = writeln!(
        w,
        "# product thread: tcb={} sp=0x{:x} parent_sp=0x{:x} stop={} code={}",
        tcb_obj,
        child_sp,
        parent_sp,
        stop_name(stop),
        stop_code(stop)
    );
}

/// **`KT-471`** (`D2-321`, Tường #2a) — bằng chứng **đo được** của ngắt timer preemption thật
/// (in cả khi 0 để runner phân biệt "không có ca" với "ca chạy mà không cắt").
pub(crate) fn preempt_line(platform: &Riscv64Virt) {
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

/// **`KT-473b`** (`D2-324` Đợt 3c) — probe SMP của U-mode: `u_harts` = số hart **thật sự** đã
/// `sret` xuống U-mode (bitmask `USER_TASK` của hart), `next` = TCB `dispatch` chọn ở lần cắt lượt
/// gần nhất (`-1` ⇔ chưa cắt lượt lần nào).
pub(crate) fn smp_line(platform: &Riscv64Virt) {
    let next = user::preempt::last_next().map_or(-1i64, i64::from);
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

/// **`KT-473b`** — `# perhart: base=… stride=… bytes=…` của vùng NOLOAD `.perhart` (địa chỉ
/// linker thật). `bytes>0` ⇔ per-hart static đã nằm trong `.perhart` (`.bss` **không** phình);
/// `stride` = bước `USER_KERNEL_CTX` mà asm dùng (`slli t1, tp, 7`).
pub(crate) fn perhart_line(platform: &Riscv64Virt) {
    let (base, bytes) = user::perhart_range();
    let mut w = PlatformWriter(platform);
    let _ = writeln!(
        w,
        "# perhart: base=0x{base:x} stride={} bytes={bytes}",
        user::PERHART_CTX_STRIDE
    );
}

/// **`KT-473`** (`D2-321`, Tường #7) — bằng chứng **đo được** của TLB shootdown liên hart thật:
/// `shootdowns` > 0 ⇔ đường `ArchVmOps::flush` đã phát IPI; `tlb_shootdown_acks` > 0 ⇔ hart khác
/// đã `sfence` + ack. In cả khi 0 để runner phân biệt "không có ca" với "ca chạy mà không ack".
pub(crate) fn tlb_line(platform: &Riscv64Virt) {
    let ev = vifast_plat_riscv64::tlb::flush_evidence();
    let mut w = PlatformWriter(platform);
    let _ = writeln!(
        w,
        "# tlb: remote={} shootdowns={} targets={} tlb_shootdown_acks={} timeouts={} busy={}",
        ev.armed as u8, ev.shootdowns, ev.targets, ev.acks, ev.timeouts, ev.busy
    );
}

// ---------------------------------------------------------------------------------------------
// **`KT-826`** (`DM-13`, R1) — `Svc` + `msg` + `service` dời **nguyên văn** khỏi `proc_rt.rs` để
// tệp vòng chạy còn dưới trần 1.500 dòng sau khi thêm nhánh pool `profile-general` (pool spawn
// `KT-826` + watchdog `KT-827` cùng sống trong `proc_rt.rs`); hành vi/định dạng không đổi.
// ---------------------------------------------------------------------------------------------
/// Trạng thái policy thu thập được (evidence + điều kiện dừng), không có phần TAP.
#[derive(Default)]
pub(crate) struct Svc {
    pub(crate) procsrv_up: bool,
    pub(crate) events: usize,
    pub(crate) faults: usize,
    pub(crate) ps_replies: usize,
    pub(crate) ps_n: usize,
    pub(crate) kill_ok: bool,
    pub(crate) shell_exit_core: Option<u64>,
    /// **KT-342** — số lần `exec` thành công (0 ở ảnh không `product-exec`); **không** gate
    /// feature: policy chặn IPC của ô shell đọc nó ở mọi ảnh (`KT-425`).
    pub(crate) execs: u64,
    /// **`KT-826`** (`DM-13`) — pid (TCB `ObjId`) các con `spawn` còn trong pool
    /// (`profile-general`): `PS_REQ` liệt kê chúng, `EV_KILL` chỉ kết liễu **con của mình**.
    #[cfg(all(feature = "profile-general", feature = "product-exec"))]
    pub(crate) spawn_pids: [u32; crate::proc_spawn_pool::POOL],
}

pub(crate) fn msg(label: u64, words: &[u64]) -> Message {
    let info = MessageInfo::new(label as u32, 0, false, 0, words.len() as u8)
        .expect("KT-77b: MessageInfo");
    Message::new(info, words).expect("KT-77b: Message")
}

pub(crate) fn service(m: &mut vifast_plat_riscv64::KernelMachine, rig: &mut Rig, svc: &mut Svc) {
    // 1) Sự kiện procsrv → kernel.
    while let Ok(Some(message)) = m.nb_recv(rig.tcb_obj[T_KERN], rig.ep_slot[5]) {
        svc.events += 1;
        match u64::from(message.info.label()) {
            EV_UP => svc.procsrv_up = true,
            EV_FAULT => svc.faults += 1,
            EV_KILL => {
                // **`KT-826`** (`DM-13`, `profile-general`) — `kill <pid>` dừng **đúng con** của
                // pool (`Machine::exit(tcb, 137)` ⇒ fault `Exit` về `procsrv` ⇒ `wait` = 137),
                // hay từ chối **có tên** (`2` không có pid, `3` dịch vụ lõi/không phải con).
                #[cfg(all(feature = "profile-general", feature = "product-exec"))]
                {
                    let pid = message.words().first().copied().unwrap_or(0) as ObjId;
                    if crate::proc_spawn_pool::kill(
                        m,
                        &svc.spawn_pids,
                        pid,
                        rig.tcb_obj[T_KERN],
                        rig.ep_slot[0],
                    ) {
                        svc.kill_ok = true;
                    }
                }
                // Mission (`product-all`): giữ nguyên đường cũ — treo `T_VICTIM`.
                #[cfg(not(all(feature = "profile-general", feature = "product-exec")))]
                {
                    let suspend = m.tcb_suspend(rig.tcb[T_VICTIM], SuspendMode::Abort);
                    svc.kill_ok = suspend.is_ok();
                }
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
        // **`KT-884`** — `termsrv_desktop` hỏi **cùng** endpoint `ep::PS` bằng nhãn
        // `PS_REQ_TERM`; kernel trả `PS_REPLY` vào endpoint **riêng** của termsrv (bản sao
        // trong cnode gốc ô `PS_REPLY_ROOT_SLOT`) thay vì `ep::REPLY` (ô 4) — hai bảng TCB
        // đồng thời không ăn nhầm reply của shell/procsrv. Cùng `Machine::tcb_state` thật,
        // cùng `proc_spawn_pool::ps_words` (8 ô) — không thêm nguồn/nhãn ABI.
        #[cfg(feature = "product-desktop")]
        if u64::from(request.info.label()) == crate::proc_termsrv::PS_REQ_TERM {
            let base = [
                rig.tcb_obj[T_PROCSRV],
                rig.tcb_obj[T_SHELL],
                rig.tcb_obj[T_VICTIM],
            ];
            let (mut words, mut n) = crate::proc_spawn_pool::ps_words(m, base, &svc.spawn_pids);
            // **`KT-872`** (`v0.1-17`) — app process (rig CNode riêng, ô 11) cũng là tiến trình
            // thật: thêm TCB app vào ô trống kế của `PS_REPLY` (tối đa 8) để panel Processes
            // (KT-884) hiển thị đúng pid/state app. Chỉ ảnh `app-rig-kt872*` (feature mới).
            #[cfg(feature = "app-rig-kt872")]
            if n < 8 {
                if let Some(app) = crate::proc_app::pid() {
                    if let Ok(state) = m.tcb_state(app) {
                        let suspended = m
                            .tcb_info_obj(app)
                            .map(|info| info.suspended)
                            .unwrap_or(false);
                        let entry = (u64::from(app) << 5)
                            | ((state.index() as u64) << 1)
                            | u64::from(suspended);
                        words[n / 2] |= (entry & 0xFFFF) << ((n % 2) * 16);
                        n += 1;
                    }
                }
            }
            let _ = m.nb_send(
                rig.tcb_obj[T_KERN],
                vifast_core::SlotRef::new(rig.root, crate::proc_termsrv::PS_REPLY_ROOT_SLOT),
                msg(PS_REPLY, &words),
            );
            svc.ps_replies += 1;
            svc.ps_n = n;
            continue;
        }
        // **`KT-826`** (`DM-13`, `profile-general`) — `PS_REPLY` 4 word = 8 ô: 3 nền + tối đa 4
        // con `spawn` sống (pid + state); Mission giữ 2 word = 4 ô y hệt bên dưới.
        #[cfg(all(feature = "profile-general", feature = "product-exec"))]
        if u64::from(request.info.label()) == PS_REQ {
            let base = [
                rig.tcb_obj[T_PROCSRV],
                rig.tcb_obj[T_SHELL],
                rig.tcb_obj[T_VICTIM],
            ];
            let (words, n) = crate::proc_spawn_pool::ps_words(m, base, &svc.spawn_pids);
            let _ = m.nb_send(rig.tcb_obj[T_KERN], rig.ep_slot[3], msg(PS_REPLY, &words));
            svc.ps_replies += 1;
            svc.ps_n = n;
            continue;
        }
        #[cfg(not(all(feature = "profile-general", feature = "product-exec")))]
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
