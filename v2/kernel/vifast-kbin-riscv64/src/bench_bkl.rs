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

use core::fmt::Write;
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use vifast_core::trace::TCB_NONE;
use vifast_core::TraceKind;
use vifast_plat_common::{Platform, PlatformWriter};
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
/// `LOCAL_START`, chạy vòng việc **cục bộ** (`KT-450`), báo `LOCAL_DONE`, rồi park.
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
    loop {
        core::hint::spin_loop();
    }
}

/// Tập hart sẽ đo: `harts` bị kẹp theo `smp::online_mask()` và trần `MAX_HARTS`.
fn measure_mask(harts: usize) -> u32 {
    let online = smp::online_mask() as u32;
    let want = harts.clamp(1, vifast_plat_common::smp::MAX_HARTS);
    let mask = if want >= 32 {
        u32::MAX
    } else {
        (1u32 << want) - 1
    } & online;
    mask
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

/// Chạy **cả hai** pha đo trên `harts` hart **online** (BKL trước, per-hart sau — cùng một boot);
/// trả `true` ⇔ **cả hai** pha xanh.
///
/// `harts` bị kẹp theo `smp::online_mask()` — không bịa hart chưa online (số đo sẽ sai).
pub fn run<P: Platform>(plat: &P, harts: usize) -> bool {
    let bkl_ok = run_bkl_phase(plat, harts);
    let perhart_ok = run_perhart_phase(plat, harts);
    bkl_ok && perhart_ok
}
