// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-892`** (`DM-21b`, R1) — đường chạy U-mode của **hart phụ** ([`run_hart`]) và server thiết
//! bị một lượt ([`run_device_srv`]) tách khỏi [`crate::proc_rt`] để giữ trần R1 (≤ 1.500
//! dòng/tệp). **Chuyển mã** nguyên văn từ `proc_rt.rs` (`KT-473c`/`KT-423j`/`KT-685`): 0 đổi
//! logic, thứ tự hay hành vi.
#![allow(clippy::too_many_arguments)]

use super::*;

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
            // **KT-857** — hart không giữ tác vụ thì `wfi` (timer 100 Hz + IPI đã bật SIE);
            // trap IPI/timer đánh thức, không đốt CPU.
            vifast_plat_riscv64::wfi();
        }
    }
    loop {
        let mut slot = PROCSRV_RT.lock();
        if !slot.present {
            drop(slot);
            let _ = vifast_plat_riscv64::ipi::wait_drain(IDLE_WAIT_TICKS, || false);
            continue;
        }
        let tcb_obj = slot.tcb;
        // **Core quyết định** (D2-83): áp `Wake` cross-hart rồi `dispatch(hart)`. `Busy` (TLB
        // chưa flush) cũng đi đường chờ-drain như "chưa có việc" — không phải lỗi.
        let picked = core_bridge::with_machine(|m| {
            let _ = m.process_mail(hart as u16);
            m.dispatch(hart as u16)
        });
        if let Ok(Some(other)) = picked {
            if other != tcb_obj {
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
        if !matches!(picked, Ok(Some(tcb)) if tcb == tcb_obj) {
            drop(slot);
            let _ = vifast_plat_riscv64::ipi::wait_drain(IDLE_WAIT_TICKS, || false);
            continue;
        }
        // Từ đây TCB đã `Running{hart}` (dispatch chuyển). Cùng thân `turn()`: ô bảng dải, TCB
        // danh tính cho syscall/FPU, nửa sau hợp đồng resume IPC, rồi hạ U-mode.
        let task = &mut slot.task;
        user::set_active_slot(task.slot);
        user::bind_core_tcb(tcb_obj);
        if task.blocked {
            task.blocked = false;
            // **`KT-850`** — chỉ áp khi còn nợ (resume qua `switch_to` đã áp một lần).
            if user::preempt::ipc_pending(tcb_obj) {
                let _ = user::apply_ipc_return(&mut task.tf, tcb_obj);
            }
        }
        let stop = user::run_task(&task.loaded, &mut task.tf);
        // **`KT-471`** — ngắt timer có thể đổi ngữ cảnh **ngay trong trap**: lượt này có thể kết
        // thúc vì tác vụ khác; chỉ ghi sổ khi TCB đã dừng **đúng** là `procsrv`.
        let stopped = user::stop_tcb();
        task.tf = user::saved_tf();
        if stopped != Some(tcb_obj) {
            continue;
        }
        match stop {
            Stop::Yield => {
                core_bridge::with_machine(|m| {
                    let _ = m.tcb_yield(tcb_obj);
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
