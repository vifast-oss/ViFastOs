// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-415** + **KT-450** — pha đo **tranh khoá** trên N hart (feature `bench-bkl`), **hai** chế
//! độ A/B: `kind=bkl` (Big Kernel Lock, KT-415) và `kind=perhart` (khoá riêng mỗi hart, KT-450).
//!
//! # Vì sao có tệp này
//!
//! `D2-259` mục 6 ghi BKL toàn cục (`IrqMcsLock<Machine>`) là **nút cổ chai** của SMP: mọi hart
//! phải xếp hàng một khoá cho mọi thao tác core. Quyết định mở khoá theo hart / đa cụm `S3` cần
//! **số đo**, không phải cảm nhận — nên pha này chạy **cùng một vòng việc** trên N hart thật
//! (QEMU `-smp N`) rồi in bộ đếm `acquired`/`contended` của chính khoá.
//!
//! # Hai chế độ, hai khoá, **cùng** khối lượng việc
//!
//! | Chế độ | Khoá | Vòng việc mỗi vòng |
//! |---|---|---|
//! | `kind=bkl` (**KT-415**) | `LOCKED` = `IrqMcsLock<Machine>` | một phép đọc core trong `with_machine` |
//! | `kind=perhart` (**KT-450**) | `PerHartLock[h]` = khoá **riêng** của hart `h` | publish + rút `Tier2` mailbox + ghi ring trace 32 B + đọc trạng thái cục bộ |
//!
//! `kind=bkl` **giữ nguyên** từng trường và ngưỡng của KT-415 (không hạ ngưỡng, không đổi kỳ
//! vọng). `kind=perhart` là chế độ **thêm**: cùng boot, chạy **sau** pha BKL (số đo BKL vì vậy
//! không bị pha sau làm nhiễu) và in dòng `# bench: kind=perhart …` riêng.
//!
//! # Vì sao `kind=perhart` **không** phải tối ưu giả
//!
//! Vòng việc cục bộ chạm **bốn** cấu trúc thật, không phải một `AtomicUsize`:
//!
//! 1. **publish** — ghi `Published { idle, cur_prio }` của hart, rồi **đọc lại** và so với giá
//!    trị vừa ghi (`mismatch` phải `0`: chứng minh phép đọc thấy đúng dữ liệu trong vùng găng);
//! 2. **rút `Tier2` mailbox** — ring **MPSC** thật (`vifast_sync::Mailbox`): các hart **gửi** cho
//!    nhau (mỗi 4 vòng một `Msg::Wake` sang hart kế, vòng đầu tự gửi) ⇒ `drain > 0` là **traffic
//!    liên hart thật**, không phải hằng;
//! 3. **ring trace 32 B** — `TraceRing::push` ghi bản ghi vào kho `RING` (NOLOAD `.corespace`);
//! 4. **đọc trạng thái cục bộ** — `read_state` trộn giá trị vào `checksum` (chống DCE).
//!
//! Đối chứng **dương** cho "khoá có răng": `ctl=1` ⇔ `per_hart_teeth_probe()` thấy `try_lock` bị
//! **từ chối** khi đang giữ **và** bộ đếm `contended` tăng thật; `octl=1` ⇔ bộ phát hiện nghịch
//! thứ tự khoá **phân biệt được**: `false` khi rảnh (ca âm), `true` khi gọi từ trong vùng găng
//! (ca dương) — nếu không, `order=0` là vô nghĩa.
//!
//! # Số đo, không phải hằng
//!
//! `IrqMcsLock` (KT-411) đã đếm `acquired` (lấy được khoá) và `contended` (try nhanh thất bại ⇒
//! phải xếp hàng MCS). Tỷ lệ chờ = `contended / acquired` — in dạng **phần triệu** (số nguyên,
//! `no_std`, so được bằng máy). Một hart đơn lẻ cho `contended = 0`; càng nhiều hart cùng vào
//! vùng găng thì tỷ lệ càng cao — đó là **đại lượng** dùng làm tiêu chuẩn kích hoạt khoá Per-Hart.
//!
//! # Vì sao feature riêng
//!
//! Ảnh sản phẩm **không** feature phải giữ nguyên từng byte (D2-08/D2-109): pha bench chỉ tồn tại
//! khi bật `bench-bkl`, và `v2/tools/bench-bkl.sh` là nơi duy nhất bật nó.
//!
//! # Không treo máy
//!
//! Chờ hart khác xong có **trần** vòng quay; hết trần thì vẫn in số đo (kèm `done=` để biết hart
//! nào chưa xong) — bench **không** được biến thành deadlock. Khoá per-hart cũng có trần
//! (`PER_HART_SPINS`) và đếm `trips` thay vì treo.
//!
//! # **`KT-454`** — pha thứ ba `kind=ipi`: `Tier2` drain trong **đường IPI thật** (đỏ-trước)
//!
//! Hai pha trên đo khoá nhưng **không** chứng minh đường ngắt nóng thật rút `Tier2`. Pha thứ ba
//! (chạy **sau** pha per-hart, giữ nguyên thứ tự/số đo hai pha cũ) làm đúng việc đó trên QEMU:
//!
//! 1. mỗi hart bật `sie.SSIE` + `sstatus.SIE` rồi quay chờ (`IPI_RELEASE`), **không** giữ khoá;
//! 2. BSP gieo [`IPI_TIER2_POSTS`] message vào ring `Tier2` **từng** hart rồi bắn IPI **thật**
//!    (SBI IPI cho hart khác; `send_ipi_raw` cho chính BSP — self-target của [`ipi::post`] là
//!    đường local, không trap);
//! 3. trap `on_ipi_interrupt` phải rút ring dưới `PerHartLock[h]` — BSP chờ ring **rỗng** trên
//!    mọi hart, rồi cho hart rời vòng chờ và đọc `PerHartLocal.drained` (delta), `pending`,
//!    `lock_stats().acquired` (**BKL**, phải **không** đổi) và `per_hart_stats()`;
//! 4. in dòng riêng `# bench: kind=ipi … ok=1` (telemetry `tools/telemetry.py` đọc theo tên
//!    trường). Trước khi nối `with_local_hart(h, |l| l.drain_tier2(h))` vào đường nóng, ring còn
//!    message ⇒ `pending>0, drained=0, ok=0` ⇒ `tools/bench-bkl.sh` **đỏ** — không phải xanh giả.

use core::fmt::Write;
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use vifast_core::trace::TCB_NONE;
use vifast_core::TraceKind;
use vifast_plat_common::ipi::{IpiKind, TIER2_MAILBOXES};
use vifast_plat_common::smp::MAX_HARTS;
use vifast_plat_common::{Platform, PlatformWriter};
use vifast_plat_riscv64::ipi::{self, PostOutcome};
use vifast_plat_riscv64::{core_bridge, smp};

/// Số vòng mỗi hart — đủ để 4 hart chồng nhau thật mà vẫn xong trong vài giây.
///
/// **Vì sao 2.000 chứ không 20.000**: dưới `-icount` QEMU chạy các vCPU **luân phiên** và đồng hồ
/// ảo tiến theo **số lệnh**, nên mỗi vòng quay chờ khoá bị **tính** vào ngân sách lệnh — 20.000
/// vòng × 4 hart làm boot vượt trần 30 s (đo được: treo ở `ok 1 - k3 boot`). 2.000 vòng vẫn đủ
/// để mọi hart chồng nhau (tỷ lệ chờ bão hoà từ vài trăm vòng) và xong trong trần.
pub const OPS: u32 = 2_000;

/// Trần vòng quay chờ hart khác xong (không treo máy).
pub const WAIT_LIMIT: u64 = 400_000_000;

/// Bitmask hart đã **sẵn sàng** vào pha đo BKL (BSP đặt sau khi mọi hart online).
static START: AtomicU32 = AtomicU32::new(0);
/// Bitmask hart đã **xong** vòng việc BKL.
static DONE: AtomicU32 = AtomicU32::new(0);
/// Tổng số vòng đã chạy (mọi hart) — bằng chứng "hart thật sự làm việc", không phải hằng.
static OPS_DONE: AtomicU64 = AtomicU64::new(0);

/// **`KT-450`** — số vòng mỗi hart của pha **per-hart**: **cùng** cỡ pha BKL để A/B cùng khối
/// lượng việc (một hằng, không chỉnh riêng cho đẹp số).
pub const OPS_PERHART: u32 = OPS;

/// Bitmask hart đã sẵn sàng vào pha **per-hart**.
static LOCAL_START: AtomicU32 = AtomicU32::new(0);
/// Bitmask hart đã xong pha **per-hart**.
static LOCAL_DONE: AtomicU32 = AtomicU32::new(0);
/// Tập hart của pha per-hart (**đủ** bit, kể cả BSP) — hart thứ cấp đọc để biết gửi cho ai.
static LOCAL_MASK: AtomicU32 = AtomicU32::new(0);
/// Số vòng việc cục bộ đã chạy (mọi hart).
static LOCAL_OPS: AtomicU64 = AtomicU64::new(0);
/// Số lần **publish** cục bộ (mọi hart).
static LOCAL_PUBLISH: AtomicU64 = AtomicU64::new(0);
/// Số message `Tier2` **đã rút** (mọi hart) — traffic liên hart thật.
static LOCAL_DRAIN: AtomicU64 = AtomicU64::new(0);
/// Số bản ghi trace 32 B **đã ghi** (mọi hart).
static LOCAL_TRACE: AtomicU64 = AtomicU64::new(0);
/// Số lần **đọc lại** trạng thái cục bộ khớp giá trị vừa ghi (`mismatch` phải `0`).
static LOCAL_READ: AtomicU64 = AtomicU64::new(0);
/// Số lần đọc lại **không** khớp giá trị vừa ghi (phải luôn `0`).
static LOCAL_MISMATCH: AtomicU64 = AtomicU64::new(0);
/// Số lần đường **toàn cục** hoà giải trạng thái cục bộ (`Global → PerHart`, mọi hart).
static LOCAL_FLUSH: AtomicU64 = AtomicU64::new(0);

// ---------------------------------------------------------------------------------------------
// **`KT-454`** — pha `kind=ipi`: `Tier2` drain trong đường IPI **thật** (mỗi hart một ring).
// ---------------------------------------------------------------------------------------------

/// Số message `Tier2` BSP gieo cho **mỗi** hart trước khi bắn IPI (ring `Tier2` 8 slot ⇒ 2 luôn
/// `Delivered` ở mọi cấu hình `-smp 1..8`).
pub const IPI_TIER2_POSTS: u64 = 2;

/// Trần vòng quay của pha IPI (không treo): hết trần vẫn in số đo và `ok=0`.
const IPI_WAIT_LIMIT: u64 = 50_000_000;

/// Bitmask hart đã bật cổng IPI và sẵn sàng nhận trap.
static IPI_READY: AtomicU32 = AtomicU32::new(0);
/// Bitmask BSP cho phép hart rời vòng chờ (sau khi đã đo xong ring rỗng).
static IPI_RELEASE: AtomicU32 = AtomicU32::new(0);
/// Bitmask hart đã rời vòng chờ (đã tắt `sstatus.SIE`).
static IPI_ACK: AtomicU32 = AtomicU32::new(0);
/// Số message `Tier2` đã gieo (mọi hart).
static IPI_POSTED: AtomicU64 = AtomicU64::new(0);
/// Số message `Tier2` được **đường IPI** rút (tổng delta `PerHartLocal.drained`).
static IPI_DRAINED: AtomicU64 = AtomicU64::new(0);
/// Số message còn trong ring sau khi chờ (phải `0`).
static IPI_PENDING: AtomicU64 = AtomicU64::new(0);
/// Delta `acquired` của **BKL** trong pha IPI (phải `0`: đường nóng không cướp BKL).
static IPI_BKL: AtomicU64 = AtomicU64::new(0);
/// Delta `acquired` của bảng khoá per-hart (phải `> 0`: handler đi qua `PerHartLock[h]`).
static IPI_PH: AtomicU64 = AtomicU64::new(0);
/// Nghịch thứ tự khoá phát hiện trong pha (phải `0`).
static IPI_ORDER: AtomicU64 = AtomicU64::new(0);
/// Chạm trần chờ `PerHartLock` trong pha (phải `0`).
static IPI_TRIPS: AtomicU64 = AtomicU64::new(0);
/// Chồng lấn vùng găng per-hart trong pha (phải `0`).
static IPI_OVERLAP: AtomicU64 = AtomicU64::new(0);
/// Số người còn trong vùng găng per-hart khi đọc (phải `0`).
static IPI_IN_CS: AtomicU64 = AtomicU64::new(0);
/// Số hart đã ACK rời vòng chờ (phải bằng `mask`).
static IPI_HARTS_OK: AtomicU64 = AtomicU64::new(0);

/// Vòng việc của **một** hart: `OPS` lần vào vùng găng của Big Kernel Lock.
///
/// Vùng găng **ngắn có chủ đích** (một phép đọc `hart_count`) để phép đo nói về **khoá**, không
/// về lượng việc bên trong khoá.
fn work() {
    let mut n = 0u64;
    for _ in 0..OPS {
        let _ = core_bridge::with_machine(|m| m.hart_count());
        n += 1;
    }
    OPS_DONE.fetch_add(n, Ordering::Relaxed);
}

/// Hart **kế tiếp** trong `mask` (khác `me`) — đích của message `Tier2`; chỉ còn mình thì tự gửi.
fn next_hart(mask: u32, me: usize) -> usize {
    let mut h = 0usize;
    while h < 32 {
        if mask & (1u32 << (h & 31)) != 0 && h != me {
            return h;
        }
        h += 1;
    }
    me
}

/// **`KT-450`** — vòng việc **cục bộ** của **một** hart: `OPS_PERHART` lần vào `PerHartLock[hart]`
/// (khoá **riêng** của hart này, **không** BKL) và làm **bốn** thao tác thật của ranh giới cục bộ.
fn work_local(hart: usize, mask: u32) {
    let target = next_hart(mask, hart);
    let mut ops = 0u64;
    let mut pubs = 0u64;
    let mut drained = 0u64;
    let mut traced = 0u64;
    let mut reads = 0u64;
    let mut mismatch = 0u64;
    for i in 0..OPS_PERHART {
        // **Traffic thật giữa các hart** (ngoài vùng găng): mỗi 4 vòng gửi một `Msg::Wake` sang
        // ring `Tier2` của hart kế; vòng đầu **tự** gửi cho chính mình để phép đo **chắc chắn**
        // có ≥ 1 message để rút (không phụ thuộc thứ tự khởi động của hart khác).
        if i == 0 {
            let _ = core_bridge::tier2_wake(hart, i);
        }
        if i % 4 == 0 {
            let _ = core_bridge::tier2_wake(target, i);
        }
        let idle = i & 1 == 0;
        let prio = (i & 7) as u8;
        // **Bốn** thao tác cục bộ trong **một** vùng găng per-hart — không lấy BKL lần nào.
        core_bridge::with_local_hart(hart, |local| {
            local.publish_local(idle, prio);
            pubs += 1;
            drained += local.drain_tier2(hart) as u64;
            local.trace_local(hart, TraceKind::Sched, i, u64::from(i), u64::from(mask));
            traced += 1;
            let p = local.read_state();
            if p.idle == idle && p.cur_prio == prio {
                reads += 1;
            } else {
                mismatch += 1;
            }
        });
        ops += 1;
    }
    // Lượt rút **cuối** (ngoài vòng đo): không để message cuối nằm lại trong ring — số `drain`
    // vì vậy tất định, không phụ thuộc hart khác xong sớm/muộn.
    core_bridge::with_local_hart(hart, |local| {
        drained += local.drain_tier2(hart) as u64;
    });
    LOCAL_OPS.fetch_add(ops, Ordering::Relaxed);
    LOCAL_PUBLISH.fetch_add(pubs, Ordering::Relaxed);
    LOCAL_DRAIN.fetch_add(drained, Ordering::Relaxed);
    LOCAL_TRACE.fetch_add(traced, Ordering::Relaxed);
    LOCAL_READ.fetch_add(reads, Ordering::Relaxed);
    LOCAL_MISMATCH.fetch_add(mismatch, Ordering::Relaxed);
}

/// Entry hart **thứ cấp** trong pha bench: chờ `START`, chạy vòng việc BKL, báo `DONE`; rồi chờ
/// `LOCAL_START`, chạy vòng việc **cục bộ** (`KT-450`), báo `LOCAL_DONE`; rồi tham gia pha
/// **IPI** (`KT-454`): bật cổng IPI, quay tới `IPI_RELEASE`, ACK, park.
///
/// Trả `!` — hart thứ cấp không bao giờ quay lại đường boot sản phẩm.
pub fn secondary(hart: usize) -> ! {
    let bit = 1u32 << (hart & 31);
    while START.load(Ordering::Acquire) & bit == 0 {
        core::hint::spin_loop();
    }
    work();
    DONE.fetch_or(bit, Ordering::Release);
    // **`KT-450`** — pha per-hart (chạy **sau** pha BKL để số đo BKL không bị nhiễu).
    while LOCAL_START.load(Ordering::Acquire) & bit == 0 {
        core::hint::spin_loop();
    }
    work_local(hart, LOCAL_MASK.load(Ordering::Acquire));
    LOCAL_DONE.fetch_or(bit, Ordering::Release);
    // **`KT-454`** — pha IPI: bật cổng `sie.SSIE` + `sstatus.SIE` rồi quay **không giữ khoá** để
    // trap `on_ipi_interrupt` rút `Tier2` khi BSP bắn IPI **thật**. BSP chỉ cho rời vòng chờ sau
    // khi đã thấy ring rỗng trên mọi hart (`IPI_RELEASE`), rồi mới đọc số liệu.
    if ipi::enable_ipi() {
        IPI_READY.fetch_or(bit, Ordering::Release);
    }
    while IPI_RELEASE.load(Ordering::Acquire) & bit == 0 {
        core::hint::spin_loop();
    }
    ipi::set_global_irq(false);
    IPI_ACK.fetch_or(bit, Ordering::Release);
    loop {
        core::hint::spin_loop();
    }
}

/// Tập hart sẽ đo: `harts` bị kẹp theo `smp::online_mask()` và trần `MAX_HARTS`.
fn measure_mask(harts: usize) -> u32 {
    let online = smp::online_mask() as u32;
    let want = harts.clamp(1, vifast_plat_common::smp::MAX_HARTS);
    let head = if want >= 32 {
        u32::MAX
    } else {
        (1u32 << want) - 1
    };
    head & online
}

/// Chạy pha **BKL** (**KT-415**, giữ nguyên hình dạng/số trường/ngưỡng); in
/// `# bench: kind=bkl …` rồi trả `true` ⇔ mọi hart đã xong trong trần.
fn run_bkl_phase<P: Platform>(plat: &P, harts: usize) -> bool {
    let mask = measure_mask(harts);
    let boot = smp::boot_hart();
    let boot_bit = 1u32 << (boot & 31);

    // Phát START cho **mọi** hart trừ BSP (BSP chạy vòng việc ngay dưới).
    START.store(mask & !boot_bit, Ordering::Release);
    work();
    DONE.fetch_or(boot_bit, Ordering::Release);

    let mut spins = 0u64;
    while DONE.load(Ordering::Acquire) & mask != mask {
        spins += 1;
        if spins >= WAIT_LIMIT {
            break;
        }
        core::hint::spin_loop();
    }
    let done = DONE.load(Ordering::Acquire) & mask;
    let stats = core_bridge::lock_stats();
    let ops = OPS_DONE.load(Ordering::Relaxed);
    let mut w = PlatformWriter(plat);
    let _ = writeln!(
        w,
        "# bench: kind=bkl harts={} ops={} acquired={} contended={} in_cs={} overlap={} ratio_ppm={} done=0x{:x} mask=0x{:x}",
        mask.count_ones(),
        ops,
        stats.acquired,
        stats.contended,
        stats.in_cs,
        stats.overlap,
        stats.wait_ratio_ppm(),
        done,
        mask
    );
    done == mask
}

/// **`KT-450`** — chạy pha **per-hart**; in `# bench: kind=perhart …` rồi trả `true` ⇔
/// `done == mask`, `overlap = 0`, `in_cs = 0`, `ratio_ppm < 50.000` (< 5 %), `mismatch = 0` và
/// hai đối chứng (`ctl` khoá có răng, `octl` bộ phát hiện nghịch thứ tự **phân biệt được**) đều `1`.
fn run_perhart_phase<P: Platform>(plat: &P, harts: usize) -> bool {
    let mask = measure_mask(harts);
    let boot = smp::boot_hart();
    let boot_bit = 1u32 << (boot & 31);

    // **Đối chứng dương (khoá có răng)** — làm **trước** pha đo để không làm bẩn bộ đếm của
    // `PerHartLock` (dùng khoá riêng `PER_HART_PROBE`).
    let ctl = core_bridge::per_hart_teeth_probe();
    // **Ca âm** của bộ phát hiện nghịch thứ tự: lúc này **không** hart nào giữ khoá per-hart ⇒
    // nó PHẢI trả `false` (một bộ phát hiện luôn-true sẽ vô nghĩa dù `octl` bên dưới đúng).
    let order_clear = !core_bridge::order_inversion_risk(boot);

    LOCAL_MASK.store(mask, Ordering::Release);
    LOCAL_START.store(mask & !boot_bit, Ordering::Release);
    work_local(boot, mask);
    LOCAL_DONE.fetch_or(boot_bit, Ordering::Release);

    let mut spins = 0u64;
    while LOCAL_DONE.load(Ordering::Acquire) & mask != mask {
        spins += 1;
        if spins >= WAIT_LIMIT {
            break;
        }
        core::hint::spin_loop();
    }
    let done = LOCAL_DONE.load(Ordering::Acquire) & mask;

    // **Hoà giải qua đường toàn cục** — lấy **BKL trước** rồi khoá **của hart** (đúng luật thứ tự
    // `GlobalLock → PerHartLock[h]`), đọc trạng thái cục bộ và ghi một bản ghi trace của `Machine`
    // ⇒ giá trị cục bộ **thoát** ra sổ cái chung, không phải biến chết.
    let mut flushed = 0u64;
    for h in 0..vifast_plat_common::smp::MAX_HARTS {
        if mask & (1u32 << (h & 31)) == 0 {
            continue;
        }
        let ok = core_bridge::with_machine_then_local(h, |m, local| {
            let p = local.published;
            let packed = u64::from(local.drained) | (u64::from(local.traced) << 32);
            m.trace_push_on(
                h as u16,
                TraceKind::Sched,
                TCB_NONE,
                packed,
                u64::from(p.cur_prio),
            );
            true
        });
        if ok {
            flushed += 1;
            LOCAL_FLUSH.fetch_add(1, Ordering::Relaxed);
        }
    }
    let flush = LOCAL_FLUSH.load(Ordering::Relaxed);

    // Số liệu đọc **sau** khi mọi guard đã rơi (`done == mask`) nên `in_cs`/`overlap` phải `0`.
    let stats = core_bridge::per_hart_stats();
    let order = core_bridge::order_violations();
    let trips = core_bridge::per_hart_trips();
    // **Đối chứng dương của bộ phát hiện nghịch thứ tự**: trong vùng găng per-hart nó PHẢI thấy
    // rủi ro (`true`); nếu `false` thì bộ phát hiện là vô nghĩa và `order=0` không nói gì. Cùng
    // với `order_clear` ở đầu pha (ngoài vùng găng PHẢI `false`), `octl=1` ⇔ bộ phát hiện **phân
    // biệt được** trong/ngoài — không phải hằng.
    let order_held =
        core_bridge::with_local_hart(boot, |_| core_bridge::order_inversion_risk(boot));
    let octl = order_clear && order_held;

    let ops = LOCAL_OPS.load(Ordering::Relaxed);
    let published = LOCAL_PUBLISH.load(Ordering::Relaxed);
    let drained = LOCAL_DRAIN.load(Ordering::Relaxed);
    let traced = LOCAL_TRACE.load(Ordering::Relaxed);
    let reads = LOCAL_READ.load(Ordering::Relaxed);
    let mismatch = LOCAL_MISMATCH.load(Ordering::Relaxed);
    let ratio = stats.wait_ratio_ppm();
    let mut w = PlatformWriter(plat);
    let _ = writeln!(
        w,
        "# bench: kind=perhart harts={} ops={} acquired={} contended={} in_cs={} overlap={} ratio_ppm={} done=0x{:x} mask=0x{:x} pub={} drain={} trace={} read={} mismatch={} flush={} ctl={} order={} trips={} octl={}",
        mask.count_ones(),
        ops,
        stats.acquired,
        stats.contended,
        stats.in_cs,
        stats.overlap,
        ratio,
        done,
        mask,
        published,
        drained,
        traced,
        reads,
        mismatch,
        flush,
        u8::from(ctl),
        order,
        trips,
        u8::from(octl)
    );
    done == mask
        && stats.overlap == 0
        && stats.in_cs == 0
        && ratio < 50_000
        && mismatch == 0
        && published == ops
        && traced == ops
        && reads == ops
        && drained > 0
        && flushed == u64::from(mask.count_ones())
        && ctl
        && octl
        && order == 0
        && trips == 0
}

/// **`KT-454`** — pha `kind=ipi`: BSP gieo `Tier2` cho **từng** hart rồi bắn IPI **thật**; trap
/// `on_ipi_interrupt` phải rút ring dưới `PerHartLock[h]` **không** cướp BKL.
///
/// In `# bench: kind=ipi …` và trả `true` ⇔ ring rỗng trên mọi hart (`pending=0`), `drained` đúng
/// số message đã gieo, **BKL không tăng** (`bkl=0`), PerHartLock có đi qua (`ph>0`),
/// `overlap=0`, `in_cs=0`, `order=0`, `trips=0`, mọi hart ACK.
///
/// Trần vòng quay ở **mọi** vòng chờ (không treo): hết trần vẫn in số đo thật + `ok=0`.
fn run_ipi_path_phase<P: Platform>(plat: &P, mask: u32, boot: usize) -> bool {
    let boot_bit = 1u32 << (boot & 31);
    let want = mask & !boot_bit;
    let harts = u64::from(mask.count_ones());
    // BSP bật cổng IPI **của mình** trước (để nhận `send_ipi_raw` self-IPI thật).
    let bsp_ipi = ipi::enable_ipi();
    let mut spins = 0u64;
    while IPI_READY.load(Ordering::Acquire) & want != want {
        spins += 1;
        if spins >= IPI_WAIT_LIMIT {
            break;
        }
        core::hint::spin_loop();
    }
    let ready_ok = IPI_READY.load(Ordering::Acquire) & want == want;

    // Mốc **trước** mọi lần lấy khoá của phép đo (đọc `drained` cũng lấy `PerHartLock[h]`).
    let bkl_before = core_bridge::lock_stats().acquired;
    let ph_before = core_bridge::per_hart_stats().acquired;
    // Xả ring `Tier2` còn sót của pha per-hart (hart 0 nhận message của hart 2/3 sau lượt xả cuối
    // của chính nó) ⇒ phép đo IPI bắt đầu từ ring **rỗng**, `posted` tất định `IPI_TIER2_POSTS ×
    // harts` và `drained` so được đúng bằng. Lượt xả này là **của phép đo**, không phải đường nóng.
    let mut h = 0usize;
    while h < MAX_HARTS {
        if mask & (1u32 << (h & 31)) != 0 {
            let _ = core_bridge::with_local_hart(h, |local| local.drain_tier2(h));
        }
        h += 1;
    }
    let mut drained_before = [0u32; MAX_HARTS];
    h = 0;
    while h < MAX_HARTS {
        if mask & (1u32 << (h & 31)) != 0 {
            drained_before[h] = core_bridge::with_local_hart(h, |local| local.drained);
        }
        h += 1;
    }

    // Gieo message `Tier2` **trước** khi bắn IPI (chuông tầng 2 của mỗi hart là của `HartTier2`;
    // message nằm trong ring tới khi handler rút).
    let mut posted = 0u64;
    h = 0;
    while h < MAX_HARTS {
        if mask & (1u32 << (h & 31)) != 0 {
            for i in 0..IPI_TIER2_POSTS {
                if core_bridge::tier2_wake(h, u32::try_from(i).unwrap_or(0)) {
                    posted += 1;
                }
            }
        }
        h += 1;
    }

    // Bắn IPI **thật**: hart khác qua hộp thư + SBI; BSP tự gửi qua `send_ipi_raw` (self-target của
    // `post` là đường local, **không** trap nên không chứng minh được đường nóng).
    let mut sent = true;
    h = 0;
    while h < MAX_HARTS {
        if mask & (1u32 << (h & 31)) != 0 {
            if h == boot {
                sent &= ipi::send_ipi_raw(1u64 << boot) == 0;
            } else {
                sent &= ipi::post(h, IpiKind::Wake) == PostOutcome::Remote;
            }
        }
        h += 1;
    }

    // Chờ **đường nóng** rút hết ring trên mọi hart (có trần). Không tự drain ở đây — nếu tự drain
    // thì phép đo chỉ chứng minh BSP biết rút, không chứng minh `on_ipi_interrupt` đã rút.
    let mut drained_wait = false;
    spins = 0;
    loop {
        let mut pending = 0usize;
        h = 0;
        while h < MAX_HARTS {
            if mask & (1u32 << (h & 31)) != 0 {
                pending += TIER2_MAILBOXES.get(h).ring().pending();
            }
            h += 1;
        }
        if pending == 0 {
            drained_wait = true;
            break;
        }
        spins += 1;
        if spins >= IPI_WAIT_LIMIT {
            break;
        }
        core::hint::spin_loop();
    }

    // Đã đo xong: cho hart rời vòng chờ, chờ ACK (đã tắt `SIE`, không còn ai trong vùng găng).
    // BSP tắt `SIE` + tự ACK **trước** khi chờ (nếu không, `-smp 1` sẽ chờ chính mình tới trần).
    IPI_RELEASE.fetch_or(mask, Ordering::Release);
    ipi::set_global_irq(false);
    IPI_ACK.fetch_or(boot_bit, Ordering::Release);
    spins = 0;
    while IPI_ACK.load(Ordering::Acquire) & mask != mask {
        spins += 1;
        if spins >= IPI_WAIT_LIMIT {
            break;
        }
        core::hint::spin_loop();
    }
    let acked = IPI_ACK.load(Ordering::Acquire) & mask;

    // Số **thật** đọc sau khi mọi hart ngoài vùng găng. `drained` là delta trên đường nóng.
    let mut drained = 0u64;
    let mut pending = 0usize;
    h = 0;
    while h < MAX_HARTS {
        if mask & (1u32 << (h & 31)) != 0 {
            let after = core_bridge::with_local_hart(h, |local| local.drained);
            drained += u64::from(after.saturating_sub(drained_before[h]));
            pending += TIER2_MAILBOXES.get(h).ring().pending();
        }
        h += 1;
    }
    let stats = core_bridge::per_hart_stats();
    let bkl = u64::from(
        core_bridge::lock_stats()
            .acquired
            .saturating_sub(bkl_before),
    );
    let ph = u64::from(stats.acquired.saturating_sub(ph_before));
    let order = u64::from(core_bridge::order_violations());
    let trips = u64::from(core_bridge::per_hart_trips());
    let harts_ok = u64::from(acked.count_ones());
    let ok = bsp_ipi
        && ready_ok
        && sent
        && drained_wait
        && posted == IPI_TIER2_POSTS * harts
        && drained >= posted
        && pending == 0
        && bkl == 0
        && ph >= harts
        && order == 0
        && trips == 0
        && stats.overlap == 0
        && stats.in_cs == 0
        && acked == mask;

    IPI_POSTED.store(posted, Ordering::SeqCst);
    IPI_DRAINED.store(drained, Ordering::SeqCst);
    IPI_PENDING.store(pending as u64, Ordering::SeqCst);
    IPI_BKL.store(bkl, Ordering::SeqCst);
    IPI_PH.store(ph, Ordering::SeqCst);
    IPI_ORDER.store(order, Ordering::SeqCst);
    IPI_TRIPS.store(trips, Ordering::SeqCst);
    IPI_OVERLAP.store(u64::from(stats.overlap), Ordering::SeqCst);
    IPI_IN_CS.store(u64::from(stats.in_cs), Ordering::SeqCst);
    IPI_HARTS_OK.store(harts_ok, Ordering::SeqCst);

    let mut w = PlatformWriter(plat);
    let _ = writeln!(
        w,
        "# bench: kind=ipi harts={} posted={} drained={} pending={} bkl={} ph={} order={} trips={} overlap={} in_cs={} harts_ok={} ok={}",
        mask.count_ones(),
        posted,
        drained,
        pending,
        bkl,
        ph,
        order,
        trips,
        stats.overlap,
        stats.in_cs,
        harts_ok,
        u8::from(ok)
    );
    ok
}

/// Chạy **ba** pha đo trên `harts` hart **online** (BKL → per-hart → IPI, cùng một boot); trả
/// `true` ⇔ **cả ba** pha xanh.
///
/// `harts` bị kẹp theo `smp::online_mask()` — không bịa hart chưa online (số đo sẽ sai).
pub fn run<P: Platform>(plat: &P, harts: usize) -> bool {
    let bkl_ok = run_bkl_phase(plat, harts);
    let perhart_ok = run_perhart_phase(plat, harts);
    // **`KT-454`** — pha IPI **sau** pha per-hart: thứ tự/số đo hai pha cũ không đổi.
    let mask = measure_mask(harts);
    let ipi_ok = run_ipi_path_phase(plat, mask, smp::boot_hart());
    bkl_ok && perhart_ok && ipi_ok
}
