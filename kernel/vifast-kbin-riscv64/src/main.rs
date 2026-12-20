// SPDX-License-Identifier: MIT OR Apache-2.0
//! Ảnh **sản phẩm** riscv64 cho K3 (KT-44, KT-45, KT-46, KT-47).
//!
//! Không chứa chuỗi/đường dẫn `ktest` (D2-08); ảnh test là bin `vifast-kbin-ktest`
//! (`src/ktest.rs`, feature `ktest`). KT-45 cài `stvec` **direct mode** ngay đầu boot và in lại
//! `stvec` để chứng minh vector thật trên phần cứng; trap thật được kiểm trong ảnh test.
//!
//! KT-47: sau MMU, ảnh sản phẩm **arm timer 100 Hz** bằng SBI TIME (`sbi_set_timer`) + `sie.STIE`,
//! chờ **≥1 tick** thật (timeout 1 s) rồi in `# timer …` bằng chứng. Timer hỏng ⇒ `PANIC` (runner
//! đỏ), không giả xanh.
//!
//! KT-48: ảnh sản phẩm cũng **bật PLIC + UART IRQ thật** (không chỉ ảnh test): `plic::init` đọc
//! `ndev` từ register, context `2*hart+1`, threshold 0, priority IRQ 10 = 1; bật `IER.TX-empty`,
//! mở cổng `sie.SEIE`/`sstatus.SIE`, chờ handler claim/complete đủ [`UART_IRQ_LIMIT`] ngắt rồi
//! tắt nguồn (không ngập), in `# plic:`/`# uart irq:`; sai ⇒ `PANIC`.
//!
//! KT-49: sau timer, ảnh sản phẩm **bring-up SMP thật** — `smp::init` probe `sbi_hart_get_status`,
//! `hart_start` cho hart `STOPPED` (matrix `-smp 1|2|4`), chờ barrier online, in `# smp:`; hart
//! ngoài DTB bị từ chối + log (không panic cả máy). Hart thứ cấp park (chưa có IPI — KT-50).
//! IPI (KT-50), U-mode (KT-53) **không** thuộc ảnh này.
#![no_std]
#![no_main]

use core::fmt::Write;

use vifast_plat_common::{PanicHandler, Platform, PlatformWriter};
use vifast_plat_riscv64::mmu;
use vifast_plat_riscv64::plic;
use vifast_plat_riscv64::plic::{PLIC_STATS, UART_IRQ_LIMIT};
use vifast_plat_riscv64::smp;
use vifast_plat_riscv64::timer;
use vifast_plat_riscv64::timer::{ticks_to_ns, TICK_HZ, TICK_TICKS, TIMEBASE_HZ, TIMER_STATS};
use vifast_plat_riscv64::{read_trap_vector, Riscv64Virt, UART0_IRQ};

// **KT-77b** (OD-K6-2): đường U-mode + shell của **ảnh sản phẩm**. Bật bằng feature
// `product-shell` (không `ktest`) nên ảnh không link module harness nào (D2-08).
#[cfg(feature = "product-shell")]
mod proc_abi;
/// **`KT-726`** (`D2-362`) — cấp cap `PowerControl` (ô 52) cho shell sản phẩm
/// (`shutdown`/`reboot`); tách tệp để giữ `proc_rt.rs` dưới trần R1.
#[cfg(feature = "product-shell")]
mod proc_power;
#[cfg(feature = "product-shell")]
mod proc_rt;
// **`Q-12`** (`KT-731`) — chuỗi evidence của vòng chạy (`stop_name`/`stop_code` + bốn dòng
// `# preempt:`/`# smp:`/`# perhart:`/`# tlb:`): dời khỏi `proc_rt` để tệp đó còn dư trần R1
// (≤ 1.500 dòng) cho call-site `spawn`. Không đổi hành vi/định dạng dòng nào.
#[cfg(feature = "product-shell")]
mod proc_ev;

/// Nền tảng QEMU `virt` — zero-sized, dựng được trong `static`.
static PLATFORM: Riscv64Virt = Riscv64Virt;
/// Một handler panic dùng chung cho cả ảnh sản phẩm và ảnh test (`vifast-plat-common`).
static PANIC: PanicHandler<Riscv64Virt> = PanicHandler::new(Riscv64Virt);

/// **KT-86** (D2-125.3) — dòng **danh tính bản dựng**, sinh **lúc build** bởi `build.rs`
/// (`cargo:rustc-env`, không viết tay trong mã — D2-102: in từ `const`, không literal):
///
/// ```text
/// # build: algo=<tên định nghĩa dấu vân tay> inputs=<16 hex> dirty=<0|1>
/// ```
///
/// `dirty=1` ⇔ có thay đổi chưa commit trong `v2/kernel`/`v2/lib` **tại thời điểm build**
/// (định nghĩa đầy đủ: `v2/test/boot/build-rev.sh` + `v2/docs/k6-build-rev.md` §2). Harness
/// `v2/test/boot/build-rev.sh` đọc dòng này từ log boot và **TỪ CHỐI ĐO** khi `rev` lệch
/// `git rev-parse HEAD`, khi `dirty=1`, hoặc khi log **không có** dòng này (fail-closed).
///
/// **KT-143**: `algo=` là tên **định nghĩa** đã tính ra `inputs` (`VBREV_ALGO` của harness). Đổi
/// định nghĩa (thêm/bớt thư mục khỏi phạm vi) làm `inputs` đổi mà **không** đổi một byte mã nguồn
/// nào; thiếu `algo=` thì hai log khác số mà người đọc không có cách nào biết chúng có so được
/// với nhau hay không. Harness **từ chối** log thiếu `algo=` hoặc `algo=` khác định nghĩa hiện
/// hành — log cũ (trước KT-143) không được sửa và không được phân tích lại, truy nguyên bằng
/// commit.
const BUILD_LINE: &str = concat!(
    "# build: algo=",
    env!("VIFAST_BUILD_ALGO"),
    " inputs=",
    env!("VIFAST_BUILD_INPUTS"),
    " dirty=",
    env!("VIFAST_BUILD_DIRTY"),
    "\n"
);

/// **KT-402** (D2-259) — `BootInfo` v1 từ DTB **thật** OpenSBI truyền ở `a1` (`_start` giữ trong
/// [`vifast_plat_riscv64::smp::SMP_DTB`]). Parse trước `mmu::init` (PA đọc trực tiếp); bảng hỏng
/// ⇒ `PANIC`/halt có tên — fail-closed, không rơi về hằng số QEMU.
fn report_bootinfo(dtb_pa: u64) {
    let info = vifast_plat_riscv64::bootinfo::detect(dtb_pa);
    let mut w = PlatformWriter(&PLATFORM);
    if !vifast_plat_riscv64::bootinfo::write_log(&info, &mut w) {
        PLATFORM.halt(9);
    }
}

/// Được `_start` (trong `vifast-plat-riscv64`) gọi sau khi đặt `sp`/`tp`/`sscratch`.
#[no_mangle]
pub extern "C" fn rust_main() -> ! {
    // **`KT-892`** (`DM-21b`) — feature chẩn đoán `stack-probe` (ngoài T2): tô watermark `0xA5`
    // phần stack chưa dùng của hart boot **trước** mọi khung lớn; không bật feature ⇒ 0 dòng mã.
    #[cfg(feature = "stack-probe")]
    let _ = vifast_plat_riscv64::stack_probe::arm_current();
    PLATFORM.put_str("TAP version 13\n1..1\n");
    PLATFORM.put_str("# k3 image=product (kernel thật trên QEMU virt, không phải model)\n");
    // **KT-86** (D2-125.3): in danh tính bản dựng **ngay đầu boot** (trước mọi PANIC có thể có) để
    // log nào cũng trả lời được "ảnh này build từ mã nào" — harness từ chối đo nếu lệch.
    PLATFORM.put_str(BUILD_LINE);
    // KT-57 / D2-80 — bằng chứng neo **ảnh**: in `# conf image: build=<16 hex> text=<len>`
    // (FNV-1a 64 trên `.text` đã nạp, hàm tái dùng của KT-55) để `soak.sh` băm lại từ ELF và từ
    // chối log không có/lệch hash. Đây là **dòng bằng chứng**, không đổi ngữ nghĩa/threshold.
    vifast_plat_riscv64::report_image_digest();
    // **KT-402** (D2-259) — `BootInfo` v1 từ DTB thật (đọc trước `mmu::init`, lúc paging tắt).
    let dtb_pa = vifast_plat_riscv64::smp::SMP_DTB.load(core::sync::atomic::Ordering::SeqCst);
    report_bootinfo(dtb_pa);
    // **Q-5** — RTC/wall clock từ **node RTC của DTB** (`google,goldfish-rtc` trên QEMU `virt`),
    // đọc **một lần** trước `mmu::init` (paging tắt ⇒ PA đọc trực tiếp). Thiếu node/DTB hỏng ⇒
    // in `# rtc: none err=18 …` rồi **chạy tiếp** (fail-closed, D2-259; không PANIC, không đoán).
    // Core **không** đọc wall clock (`D2-49(h)`): `ClockRead` vẫn là `rdtime` đơn điệu.
    {
        let rtc = vifast_plat_riscv64::rtc::capture(dtb_pa);
        let mut w = PlatformWriter(&PLATFORM);
        vifast_plat_riscv64::rtc::write_log(&rtc, &mut w);
    }
    // KT-45: cài vector trap direct-mode trước mọi việc khác; in lại stvec để runner thấy giá trị
    // thật (không phải hằng số viết tay trong tài liệu — QD §9 Q12). Trap sống trước MMU để lỗi
    // mapping lúc bật `satp` được dump thay vì treo im lặng.
    PLATFORM.set_trap_vector(vifast_plat_riscv64::trap_vector());
    let stvec = read_trap_vector();
    // KT-46: dựng bảng Sv39 từ arena RAM **xong** mới bật `satp` + `sfence.vma`, rồi in địa chỉ
    // thật (root/arena/guard) do lần boot này sinh ra.
    let mmu = mmu::init();
    // KT-51: ASID thật cho kernel VSpace (lease đầu = ASID 0) — cấp **trước** `smp::init` để hart
    // thứ cấp `adopt_satp` nhận đúng `satp.ASID`; ảnh sản phẩm không có shootdown/TAP nhưng dùng
    // đúng đường ASID của kernel.
    let tlb = vifast_plat_riscv64::tlb::init();
    // KT-52: object layer nội bộ trên Untyped boot (arena RAM sau `__kernel_end` + cửa sổ PA).
    // `init` tự kiểm physmap + `check_objmem`; sai ⇒ PANIC (runner đỏ), không chạy với object
    // layer dở. Ảnh sản phẩm **không** dùng Retype (đó là ảnh test TAP 30..36) nhưng vẫn dựng
    // và tự kiểm để KT-53 (U-mode) dùng lại.
    // **`KT-417k`** — core `no_std` phải `init` **trước** object layer: Untyped boot của
    // Frame/PageTable/VSpace nay là Untyped **VM** của chính cây core (`add_vm_untyped`).
    let core = vifast_plat_riscv64::core_bridge::init(
        vifast_plat_riscv64::core_bridge::arena_base(),
        vifast_plat_riscv64::core_bridge::CORE_ARENA_BYTES,
    );
    let obj = vifast_plat_riscv64::obj::init();
    {
        let mut w = PlatformWriter(&PLATFORM);
        let _ = writeln!(
            w,
            "# tlb: asid={} generation={} satp_asid={} active_on=0x{:x}",
            tlb.asid, tlb.generation, tlb.satp_asid, tlb.active_on
        );
        let _ = writeln!(
            w,
            "# obj: arena=0x{:x}-0x{:x} bytes={} untyped={} window=0x{:x} pa0=0x{:x} pa1=0x{:x} physmap={} healthy={}",
            obj.arena_base,
            obj.arena_end,
            obj.arena_bytes,
            obj.untypeds,
            obj.window,
            obj.pa0,
            obj.pa1,
            obj.physmap_ok as u8,
            vifast_plat_riscv64::obj::healthy() as u8
        );
        let _ = writeln!(
            w,
            "# mmu: satp=0x{:x} mode={} root=0x{:x} tables={} used={} arena=0x{:x}-0x{:x} kernel_end=0x{:x}",
            mmu.satp,
            mmu.satp >> 60,
            mmu.root,
            mmu.tables,
            mmu.used,
            mmu.arena_start,
            mmu.arena_end,
            mmu.kernel_end
        );
        let _ = writeln!(
            w,
            "# mmu map: high=0x{:x} physmap=0x{:x} guard=0x{:x}-0x{:x} guard_none=1 alias={}",
            mmu.high_base, mmu.physmap_base, mmu.guard_start, mmu.guard_end, mmu.alias_ok as u8
        );
        let _ = writeln!(
            w,
            "# hart={} timebase_hz={} tick_hz={} time={} stvec=0x{:x} direct={}",
            PLATFORM.hart_id(),
            PLATFORM.timebase_hz(),
            TICK_HZ,
            PLATFORM.now_ticks(),
            stvec,
            stvec & 0b11 == 0
        );
    }

    // KT-61: core `no_std` **chạy trên nhân thật** — `Machine` static trong `.bss` của ảnh
    // (D2-84), khởi tạo từ vùng RAM **nhãn PA** ngay sau arena object layer (D2-83: core không sở
    // hữu Frame/PageTable/VSpace — object layer vẫn giữ). Ảnh sản phẩm chạy **một vòng đời TCB
    // thật** (Retype→Configure→Suspend/Resume→revoke) để soak 1.000 boot kiểm core trên kernel
    // sản phẩm, không chỉ trên ảnh test.
    let smoke = vifast_plat_riscv64::core_bridge::boot_smoke(core.untyped);
    // **`KT-417k-b`** — kỳ vọng **suy ra từ cấu hình obj** (không hằng số): với `U0`/`U1` của
    // object layer + Untyped core + root cap CNode của `boot_smoke` ⇒ `untypeds + 2` (= 4).
    // Xem `ObjReport::expected_boot_caps` cho danh sách từng cap.
    let caps_expected = vifast_plat_riscv64::obj::expected_boot_caps().unwrap_or(usize::MAX);
    let fp = core.footprint;
    let mut fp_sum = 0usize;
    for byte in fp.bytes.iter().take(vifast_core::FOOTPRINT_PARTS) {
        fp_sum += *byte;
    }
    let fp_ok = fp_sum + fp.scalars + fp.padding == fp.total && fp.padding <= 8;
    {
        let mut w = PlatformWriter(&PLATFORM);
        let _ = writeln!(
            w,
            "# core: product addr=0x{:x} bytes={} pin={} image_cap={} untyped={} retype={} configure={} suspend={} resume={} state_ready={} objects={} caps={} caps_expected={} used={} check_caps={} check_bytes={} check_all_bytes={} check_sched={} footprint_ok={}",
            core.addr,
            core.static_bytes,
            core.pin,
            vifast_plat_riscv64::core_bridge::IMAGE_CAP_BYTES,
            core.arena_bytes,
            smoke.retype as u8,
            smoke.configure as u8,
            smoke.suspend as u8,
            smoke.resume as u8,
            smoke.state_ready as u8,
            smoke.objects,
            smoke.caps,
            caps_expected,
            smoke.used,
            core.check_caps as u8,
            core.check_bytes as u8,
            core.check_all_bytes as u8,
            smoke.checks as u8,
            fp_ok as u8,
        );
    }
    let core_ok = core.healthy()
        && fp_ok
        && smoke.retype
        && smoke.configure
        && smoke.suspend
        && smoke.resume
        && smoke.state_ready
        && smoke.checks
        && smoke.used == 0
        && smoke.caps == caps_expected;
    if !core_ok {
        PLATFORM.put_str("PANIC: core init product\n");
        PLATFORM.halt(1)
    }

    // KT-48: **PLIC + UART IRQ thật** — `init` đọc `ndev` từ register (probe priority, không giả
    // định 95), context S-mode `2*hart+1`, threshold 0, priority IRQ 10 = 1, enable IRQ 10. Bật
    // `IER.TX-empty` rồi mở cổng `sie.SEIE`/`sstatus.SIE`; handler claim → đọc IIR → complete
    // (re-arm `IER` để có ngắt kế) và tự tắt `IER` + enable sau `UART_IRQ_LIMIT` ngắt.
    let plic = plic::init();
    {
        let mut w = PlatformWriter(&PLATFORM);
        let _ = writeln!(
            w,
            "# plic: base=0x{:x} ndev={} hart={} ctx={} threshold={} priority_uart={} enable_ctx={} enable_mmode={} claim_idle={}",
            plic.base,
            plic.ndev,
            plic.hart,
            plic.context,
            plic.threshold,
            plic.priority_uart,
            plic.enable_ctx as u8,
            plic.enable_mmode as u8,
            plic.claim_idle
        );
    }
    let uart_ier_on = plic::uart_enable_tx_irq();
    let external_gate_on = plic::enable_external();
    let plic_start = PLATFORM.now_ticks();
    let mut plic_snap = PLIC_STATS.get(PLATFORM.hart_id()).snapshot();
    while plic_snap.uart_irqs < UART_IRQ_LIMIT {
        if PLATFORM.now_ticks().wrapping_sub(plic_start) > PLATFORM.timebase_hz() {
            PLATFORM.put_str("PANIC: uart irq khong den trong 1 s\n");
            PLATFORM.halt(1)
        }
        core::hint::spin_loop();
        plic_snap = PLIC_STATS.get(PLATFORM.hart_id()).snapshot();
    }
    plic::disable_external();
    let uart_ier_off = plic::uart_disable_tx_irq();
    let plic_enable_off = !plic::irq_enabled(UART0_IRQ);
    {
        let mut w = PlatformWriter(&PLATFORM);
        let _ = writeln!(
            w,
            "# uart irq: irqs={} claims={} completes={} balanced={} spurious={} unexpected={} last_irq={} last_iir=0x{:x} ier_off={} plic_enable={}",
            plic_snap.uart_irqs,
            plic_snap.claims,
            plic_snap.completions,
            plic_snap.balanced() as u8,
            plic_snap.spurious,
            plic_snap.unexpected,
            plic_snap.last_irq,
            plic_snap.last_iir,
            uart_ier_off as u8,
            plic::irq_enabled(UART0_IRQ) as u8
        );
    }
    let plic_ok = plic.is_configured()
        && uart_ier_on
        && external_gate_on
        && plic_snap.uart_irqs >= 1
        && plic_snap.claims == plic_snap.completions
        && plic_snap.spurious == 0
        && plic_snap.unexpected == 0
        && plic_snap.last_irq == UART0_IRQ as u64
        && plic_snap.last_iir == 0x2
        && plic_snap.uart_ier_off == 1
        && uart_ier_off
        && plic_enable_off
        && !plic::external_gate_enabled();
    if !plic_ok {
        PLATFORM.put_str("PANIC: plic init product\n");
        PLATFORM.halt(1)
    }

    // KT-47: **timer SBI** — arm deadline đầu (`now + TICK_TICKS`) rồi mới bật `sie.STIE` +
    // `sstatus.SIE` (P2a: trap entry/handler không ghi `sstatus`; `sret` khôi phục SIE từ SPIE).
    let timer_arm = timer::init();
    {
        let mut w = PlatformWriter(&PLATFORM);
        let _ = writeln!(
            w,
            "# timer arm: now={} first_deadline={} tick_ticks={} tick_hz={} timebase_hz={} sie_stie={} sstatus_sie={}",
            timer_arm.now,
            timer_arm.first_deadline,
            TICK_TICKS,
            TICK_HZ,
            TIMEBASE_HZ,
            timer_arm.sie_stie as u8,
            timer_arm.sstatus_sie as u8
        );
    }
    // Chờ **≥1 tick thật**; timeout 1 s (100 tick) để boot hỏng không treo im lặng. Busy-spin để
    // không phụ thuộc `wfi` (QEMU chỉ phục vụ timer ảo khi vCPU chạy — xem `ktest.sh` về icount).
    let start = PLATFORM.now_ticks();
    let mut snap = TIMER_STATS.get(PLATFORM.hart_id()).snapshot();
    while snap.ticks == 0 {
        if PLATFORM.now_ticks().wrapping_sub(start) > PLATFORM.timebase_hz() {
            PLATFORM.put_str("PANIC: timer khong tick trong 1 s\n");
            PLATFORM.halt(1)
        }
        core::hint::spin_loop();
        snap = TIMER_STATS.get(PLATFORM.hart_id()).snapshot();
    }
    let sret_sie = timer::read_sstatus() & timer::SSTATUS_SIE != 0;
    {
        let mut w = PlatformWriter(&PLATFORM);
        let _ = writeln!(
            w,
            "# timer: ticks={} delta_ns={} late={} missed={} non_monotonic={} last={} deadline={} sret_sie={}",
            snap.ticks,
            ticks_to_ns(snap.max_delta),
            snap.late,
            snap.missed,
            snap.non_monotonic,
            snap.last,
            snap.deadline,
            sret_sie as u8
        );
    }
    // Dừng timer: deadline xa dập ngắt đang chờ rồi tắt cổng (sstatus.SIE → sie.STIE).
    PLATFORM.set_timer_deadline(u64::MAX);
    PLATFORM.disable_timer();
    let timer_ok = timer_arm.sie_stie
        && timer_arm.sstatus_sie
        && sret_sie
        && snap.ticks >= 1
        && snap.non_monotonic == 0
        && timer::read_sie() & timer::SIE_STIE == 0
        && timer::read_sstatus() & timer::SSTATUS_SIE == 0;
    // Ảnh sản phẩm chỉ TAP 1 dòng, nhưng MMU + timer phải thật: satp mode 8, đọc lại được, alias
    // ghi/đọc khớp, timer nạp deadline + bật SIE + có ≥1 ngắt thật qua `stvec`. Sai ⇒ PANIC
    // (run.sh coi là đỏ), không giả xanh.
    if mmu.satp >> 60 != 8 || !mmu::mmu_enabled() || !mmu.alias_ok {
        PLATFORM.put_str("PANIC: mmu init product\n");
        PLATFORM.halt(1)
    }
    if !timer_ok {
        PLATFORM.put_str("PANIC: timer init product\n");
        PLATFORM.halt(1)
    }

    // KT-49 SMP: probe hart theo SBI HSM, `hart_start` cho hart STOPPED (matrix `-smp 1|2|4`), chờ
    // barrier online. Hart ngoài DTB/lỗi SBI bị log + bỏ qua trong `smp::init` — **hart lỗi không
    // panic cả máy**; ảnh sản phẩm chỉ in `# smp: WARN` ở dưới, `run.sh` đỏ nếu `harts` khác
    // `-smp N` nên cấu hình hỏng không bị che.
    let smp = smp::init();
    {
        let mut w = PlatformWriter(&PLATFORM);
        let _ = writeln!(
            w,
            "# smp: boot={} harts={} present=0x{:x} online=0x{:x} started=0x{:x} absent=0x{:x} timeout={} dtb=0x{:x} dtb_magic={} base=0x{:x} stride=0x{:x}",
            smp.boot_hart,
            smp.harts,
            smp.present_mask,
            smp.online_mask,
            smp.started_mask,
            smp.absent_mask,
            smp.timed_out as u8,
            smp.dtb,
            smp.dtb_magic_ok as u8,
            smp.hart_area_base,
            smp.hart_stride
        );
    }
    // KT-49: hart lỗi **không panic cả máy** — log WARN rồi tiếp tục; runner `run.sh` vẫn đỏ nếu
    // `harts` khác `-smp N` (cấu hình hỏng không bị che). DTB magic chỉ là chẩn đoán (D2-72 Q7).
    if !smp.dtb_magic_ok {
        PLATFORM.put_str("# smp: WARN dtb magic khong hop le (chi chan doan, tiep tuc)\n");
    }
    if !smp.is_online() {
        let mut w = PlatformWriter(&PLATFORM);
        let _ = writeln!(
            w,
            "# smp: WARN thieu hart online present=0x{:x} online=0x{:x} missing=0x{:x} timeout={} (tiep tuc, khong panic ca may)",
            smp.present_mask,
            smp.online_mask,
            smp.missing_mask(),
            smp.timed_out as u8
        );
    }
    for hart in 0..vifast_plat_common::smp::MAX_HARTS {
        let present = smp.present_mask & (1u64 << hart) != 0;
        let absent = smp.absent_mask & (1u64 << hart) != 0;
        if !present && !absent && smp.status[hart] != -99 && smp.status[hart] < 0 {
            let mut w = PlatformWriter(&PLATFORM);
            let _ = writeln!(
                w,
                "# smp: WARN hart {} status={} loi SBI (bo qua, khong panic ca may)",
                hart, smp.status[hart]
            );
        }
    }
    PLATFORM.put_str("ok 1 - k3 boot\n");
    // **KT-415** — pha đo tranh khoá Big Kernel Lock trên N hart (chỉ ảnh bench, feature riêng):
    // in `# bench: kind=bkl …` để `v2/tools/bench-bkl.sh` đọc bằng bộ phân tích telemetry chuẩn.
    #[cfg(feature = "bench-bkl")]
    {
        let _ = bench_bkl::run(&PLATFORM, smp.harts);
    }
    // **KT-77b**: ảnh `product-shell` giao máy cho runtime U-mode (procsrv + shell) và
    // **không** halt sau boot — shell sống để nhận kịch bản từ serial. Ca âm của tiêu chí 3
    // là build **không** feature này: đường dưới giữ **nguyên** byte (`# k3 halt` + halt(0)).
    //
    // **`KT-472`** (`D2-321` Tường #3) — ảnh `product-pager` giao máy cho runtime kernel-pager
    // (`proc_pager`: demand page fault + cách ly lỗi U-mode). Hai ảnh **loại trừ nhau** (cfg
    // `not(product-pager)` ở nhánh shell) để ảnh không feature/ảnh shell giữ **nguyên byte**.
    #[cfg(feature = "product-pager")]
    {
        PLATFORM.put_str("# k3 shell: handoff product-pager=1\n");
        proc_pager::run(&PLATFORM, obj.untyped0, core.untyped);
    }
    #[cfg(all(feature = "product-shell", not(feature = "product-pager")))]
    {
        PLATFORM.put_str("# k3 shell: handoff product-shell=1\n");
        proc_rt::run(&PLATFORM, obj.untyped0, core.untyped);
    }
    #[cfg(not(any(feature = "product-shell", feature = "product-pager")))]
    {
        PLATFORM.put_str("# k3 halt\n");
        PLATFORM.halt(0)
    }
}

/// Entry hart **thứ cấp** của ảnh sản phẩm (KT-49): adopt `satp`/`stvec` của BSP, báo online.
///
/// **`KT-473c`** (`D2-324`) — ảnh có runtime shell (`product-shell`, trừ `product-pager`): hart
/// thứ cấp vào **vòng lập lịch** [`proc_rt::run_hart`] thay `park_forever` (chờ `smp::release`
/// của BSP rồi tự arm timer/IPI **của hart mình**). Các ảnh còn lại (pager/bench/không shell)
/// giữ nguyên `park_forever` — 0 đổi hành vi/byte.
#[no_mangle]
pub extern "C" fn rust_secondary_main(_hart: usize, opaque: usize) -> ! {
    // **`KT-892`** — như `rust_main`: watermark cho hart thứ cấp trước khi vào vòng chạy/park.
    #[cfg(feature = "stack-probe")]
    let _ = vifast_plat_riscv64::stack_probe::arm_current();
    let _ = smp::secondary_setup(opaque);
    // **KT-415** — ảnh bench: hart thứ cấp vào pha đo tranh khoá thay vì park. Tên `_hart` để
    // ảnh **không** feature (đường sản phẩm) không sinh cảnh báo `unused variable`.
    #[cfg(feature = "bench-bkl")]
    {
        bench_bkl::secondary(_hart)
    }
    #[cfg(all(
        not(feature = "bench-bkl"),
        feature = "product-shell",
        not(feature = "product-pager")
    ))]
    {
        proc_rt::run_hart(&PLATFORM, _hart)
    }
    #[cfg(all(
        not(feature = "bench-bkl"),
        not(all(feature = "product-shell", not(feature = "product-pager")))
    ))]
    {
        vifast_plat_riscv64::park_forever()
    }
}

#[panic_handler]
fn panic(info: &core::panic::PanicInfo<'_>) -> ! {
    PANIC.handle(info)
}
// **KT-77c** (D2-123.2): dịch vụ FS + virtio-blk của ảnh sản phẩm — chỉ biên dịch khi bật
// `product-fs` (kéo theo `product-shell` + nhãn `block` của crate arch, **không** `ktest`).
//
// Vì sao khai báo `mod` ở **cuối tệp** (không phải cạnh `mod proc_rt` ở đầu): ảnh **không**
// feature phải **giữ nguyên từng byte** — baseline `c1072d72` (KT-79, D2-122). Chèn ba dòng ở
// giữa tệp làm **số dòng** của mọi panic location phía sau lệch +3, và `.rodata` đổi 5 byte (đo
// được: `JOURNAL/kt77c-logs/kt77c-baseline-lineshift.log`). Khai báo ở cuối ⇒ không dòng nào
// của mã cũ bị dịch ⇒ baseline giữ đúng sha.
#[cfg(feature = "product-fs")]
mod proc_fs_srv;
// **KT-342** (D2-233/D2-243): mạng + exec của ảnh **sản phẩm** — cùng điều kiện biên dịch theo
// feature sản phẩm, **không** kéo `ktest` (D2-08). Khai báo ở cuối tệp để ảnh không feature giữ
// nguyên từng dòng panic location (cùng lý do `mod proc_fs` của KT-77c).
#[cfg(feature = "product-exec")]
mod proc_exec;
// **`Q-12`** (`KT-731`) — `spawn(path, argv)` (0 đổi ABI): nạp ELF vào **VSpace mới** + cấp
// **TCB/SC mới**, trả `pid`; **không** thay ảnh shell (khác `exec`). Khai báo cạnh `proc_exec`
// (dùng chung stream `EXEC_*` + buffer `ARGV_BUF` của nó).
#[cfg(feature = "product-net")]
mod proc_netsrv;
#[cfg(feature = "product-exec")]
mod proc_spawn;
// **`KT-420e`** (`D2-274` §2 Q3) — cấp 5 cap hạ tầng PCI (ô `35..39`) + cspace riêng cho probe
// trên ảnh sản phẩm. Khai báo ở **cuối tệp** như các mô-đun sản phẩm khác: ảnh không feature giữ
// nguyên từng dòng panic location (cùng lý do `mod proc_fs` của KT-77c).
#[cfg(feature = "product-exec")]
mod proc_pci;
// **`KT-423g`** (`D2-278`) — rig **cấp cap** cho ảnh driver NVMe (`run /nvmesrv.elf`): gọi từ
// `proc_exec` (product-exec) và `proc_rt` (product-fs) ⇒ bật khi **một trong hai** ảnh đó có mặt;
// vắng rig FS thì `lend` trả 0 (fail-closed, không cấp cap giả).
#[cfg(any(feature = "product-fs", feature = "product-exec"))]
mod proc_nvme;
// **KT-345b** — `free`/`df`/`loop`: hai dịch vụ **của kernel** trên ảnh sản phẩm (cùng điều kiện
// `product-fs` với shell nhánh FS). Khai báo ở cuối tệp như các mô-đun sản phẩm khác.
#[cfg(feature = "product-fs")]
mod loop_svc;
#[cfg(feature = "product-fs")]
mod mem_svc;
// **`KT-425`** (`D2-280`) — rig cap cho **`namesrv`** (tiến trình U-mode **độc lập** phục vụ
// `ns.vidl`): cần cnode riêng + TCB/SC + `NS_EP`/`Reply`. Khai báo ở **cuối tệp** như các mô-đun
// sản phẩm khác (ảnh không feature giữ nguyên từng dòng panic location).
#[cfg(feature = "product-fs")]
mod proc_namesrv;
// **`KT-423j`** — rig cap của `rngsrv` U-mode trên ảnh sản phẩm (feature `product-rng`). Khai báo
// ở **cuối tệp** như các mô-đun sản phẩm khác: ảnh không feature giữ nguyên từng dòng panic
// location (cùng lý do `mod proc_fs` của KT-77c).
#[cfg(feature = "product-rng")]
mod proc_rng;
// **`KT-423j`** — rig cap của `inputsrv` U-mode (feature `product-input`), cùng chỗ khai báo.
// **`KT-435b`** — ảnh gộp `product-gpu-input` mở **cả** hai thiết bị trong **một** tiến trình ⇒
// cùng mô-đun rig được dựng; `proc_gpu` là nơi đặt rig gộp (xem `build_gpu_input`).
#[cfg(any(
    feature = "product-input",
    feature = "product-gpu-input",
    feature = "product-desktop"
))]
mod proc_input;
// **`KT-474`** (`D2-321` Tường #4) — runner **chờ ngắt thật** cho driver U-mode của ảnh
// `product-input` (cửa sổ ngắt S-mode khi driver chặn trên `Notification`). Tệp **mới** để
// `0 %` chồng `proc_rt.rs` (`KT-473` đang thay vòng `turn()`).
//
// **`KT-474b`** (Đợt 3b, `D2-323`) — mở rộng cho **ảnh nhiều driver** (`product-fs`/`product-net`):
// cùng cửa sổ ngắt, nhưng mở khi **bất kỳ** TCB nào (`fs_qemu` = `virtio-blk`, `netsrv` =
// `virtio-net`) đang `BlockedOnNotification` — xem `proc_rt::wait_device_irq`.
#[cfg(any(
    feature = "product-input",
    feature = "product-fs",
    feature = "product-net"
))]
mod proc_irq;
// **`KT-423j-b`** — rig cap của `gpusrv` U-mode (feature `product-gpu`): cùng khuôn, khai báo
// ở cuối tệp để ảnh không feature giữ nguyên từng dòng panic location.
// **`KT-435b`** — `product-gpu-input` dùng chính mô-đun này cho rig gộp (hai leaf BAR).
#[cfg(any(
    feature = "product-gpu",
    feature = "product-gpu-input",
    feature = "product-desktop"
))]
mod proc_gpu;
// **KT-415** — pha đo tranh khoá Big Kernel Lock (feature `bench-bkl`). Khai báo ở **cuối tệp**
// như các mô-đun sản phẩm khác: ảnh không feature giữ nguyên từng dòng panic location.
#[cfg(feature = "bench-bkl")]
mod bench_bkl;

// **`KT-446`** (`D2-314`, R1) — khối **khởi tạo / dựng rig thiết bị / arena** của runtime sản
// phẩm, tách khỏi `proc_rt.rs` để cả hai tệp < 900 dòng (trần R1 là 1.500 dòng/tệp). Khai báo ở
// **cuối tệp** như các mô-đun sản phẩm khác: ảnh không feature giữ nguyên từng dòng panic
// location (cùng lý do `mod proc_fs` của KT-77c).
#[cfg(feature = "product-shell")]
mod proc_boot;
// **`KT-472`** (`D2-321` Tường #3) — runtime kernel-pager của ảnh sản phẩm `product-pager`
// (demand page fault + cách ly lỗi U-mode qua `Machine::inject_fault` → `fault_ep`). Khai báo ở
// **cuối tệp** như các mô-đun sản phẩm khác: ảnh không feature giữ nguyên từng dòng panic
// location (cùng lý do `mod proc_fs` của KT-77c).
#[cfg(feature = "product-pager")]
mod proc_pager;

// **`KT-825`** (`DM-02`, Chặng U2) — rig `proc_termsrv`: nạp `termsrv_qemu.elf` vào ô **6** trên
// `profile-general` (`MAX_PROCS = 12`); `term-slot-red` là ảnh ca đỏ-trước (bảng 6 ô ⇒ từ chối).
// Khai báo ở **cuối tệp** như các mô-đun sản phẩm khác: ảnh không feature giữ nguyên từng dòng
// panic location (cùng lý do `mod proc_fs` của KT-77c).
#[cfg(all(
    feature = "product-fs",
    any(feature = "term-srv", feature = "term-slot-red")
))]
mod proc_termsrv;

// **`KT-741`** (`DM-16`) — rig `proc_fsbridge`: nạp `fsbridge.elf` vào ô **11** trên
// `profile-general`; `fsbridge-slot-red` là ảnh ca đỏ-trước (bảng 6 ô ⇒ từ chối).
#[cfg(all(
    feature = "product-fs",
    any(feature = "fs-bridge", feature = "fsbridge-slot-red")
))]
mod proc_fsbridge;

// **`KT-825`** (`DM-02`, R1) — phần in bằng chứng halt tách khỏi `proc_rt` (giữ trần 1.500 dòng
// sau khi thêm lời gọi `termsrv`); khai báo ở cuối tệp như các mô-đun sản phẩm khác.
#[cfg(feature = "product-shell")]
mod proc_halt;

// **`KT-826`** (`DM-13`, Chặng U2) — pool multi-`spawn` trên `profile-general`: 4 ô con
// (VA 7..=10 + cặp TCB/SC + arena riêng), thu hồi `VSpace`/`Tcb`/`SchedContext` khi con thoát.
// Chỉ biên dịch khi có **cả** `profile-general` + `product-exec`; Mission `product-all`
// (`profile-general` tắt) không thấy một dòng mã/dữ liệu nào của pool. Khai báo ở cuối tệp như
// các mô-đun sản phẩm khác: ảnh không feature giữ nguyên từng dòng panic location.
#[cfg(all(feature = "profile-general", feature = "product-exec"))]
mod proc_spawn_pool;

// **`KT-886`** (`DM-20`, v0.1-31) — rig app **CNode riêng** + `fault_ep` (ô 11); ảnh/ca riêng
// ngoài `product-desktop` (feature `app-rig`/`app-rig-fault`). Khai báo ở cuối tệp để ảnh
// không bật feature giữ nguyên từng dòng panic location/bố cục.
#[cfg(feature = "app-rig")]
mod proc_app;
