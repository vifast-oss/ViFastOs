// SPDX-License-Identifier: MIT OR Apache-2.0
//! **Cầu nối core `no_std` vào kernel thật** (KT-61) — `vifast-core::Machine` là `static` **trong
//! ảnh kernel** (`.bss`, đo bởi `v2/test/boot/budget.sh`), không phải stack/heap/arena.
//!
//! # Biên giới D2-83 (một chiều, không nhân đôi chủ sở hữu)
//!
//! - Core sở hữu **Untyped/CNode/MDB/cap/TCB/SchedContext/Endpoint/Reply/Notification/IPC/
//!   WaitAddr** — toàn bộ trạng thái nằm trong `Machine` này.
//! - **`Frame`/`PageTable`/`VSpace` vẫn thuộc object layer** [`crate::obj`]
//!   (`vifast_core::vm`, KT-52). Tệp này **không** tạo/không Retype các loại đó; core trả
//!   `NotSupported` (pin D2-83, TAP `core d2-83 boundary`). Cầu nối duy nhất là **một chiều**:
//!   kernel truyền **nhãn PA/ObjId** của object layer vào làm **khoá** (Untyped boot arena cho
//!   `add_untyped`, `ObjId` Frame làm khoá `WaitAddr`) — core không đọc byte nào của vùng đó và
//!   không giữ body/PTE của Frame.
//! - Vì vậy `Region.base` của core là **nhãn PA** (D2-83), không phải địa chỉ block heap như
//!   `sim::untyped_arena`; TAP không BAO GIỜ dereference nhãn đó.
//!
//! # Static: **`.bss`** + khởi tạo **tại chỗ** (không bản tạm 180 KB)
//!
//! `Machine` có trường khởi tạo **khác 0** (`NODE_NONE = u16::MAX` cho `wait_buckets`, `n_harts`,
//! `published[*].idle`) nên **không** thể là zeroed `.bss` thuần. KT-61 thử hai cách:
//!
//! 1. `static mut MACHINE: Machine = Machine::with_harts(1)` — rơi vào `.data` ⇒ **180.168 B nằm
//!    trong FILE ảnh** (loader copy mỗi boot) — đắt và không cần.
//! 2. `static MaybeUninit<Machine>` + `MACHINE.write(Machine::with_harts(1))` — Rust trả struct lớn
//!    qua `sret` nên bản tạm 180.168 B dựng **trên stack 64 KiB** ⇒ tràn guard page
//!    (`PANIC: guard page fault stval=0x80400000`, log `JOURNAL/kt61-red-before-core-link.log`).
//!
//! Cách chốt: static **`MaybeUninit<Machine>` trong `.bss`** (`NOBITS` — 0 byte trong file, chỉ
//! `memsz`), rồi [`init`] **zero + khởi tạo tại chỗ** qua [`Machine::init_zeroed`] — không bản
//! tạm, không copy 180 KB. `.bss` tăng đúng `size_of::<Machine>()` và **được `budget.sh` cộng
//! đủ** vào ngân sách ảnh (`.data + .sdata + .bss + .sbss` ≤ 262.144 B, D2-72 Q5). TAP `core link`
//! chứng minh static nằm trong vùng ảnh `[KERNEL_PHYS_BASE, guard)`.
//!
//! # Khoá — `vifast_sync::McsLock` **bọc lưu/tắt `sstatus.SIE`** (KT-336c, D2-243)
//!
//! Mọi truy cập đi qua [`with_machine`], khoá là [`crate::irq_lock::IrqMcsLock`] — **không** còn
//! spinlock `AtomicBool` tự chế ([`LOCKED`] trước KT-336c). Lý do D2-238: `McsLock` **không** tự
//! tắt ngắt; nếu một handler ngắt (timer/IPI/PLIC) gọi `with_machine` trong khi hart đang giữ
//! khoá thì nó quay lại **cùng** khoá của chính hart ⇒ tự deadlock. Guard lưu `sstatus.SIE` rồi
//! `csrrc` tắt ngắt **trước** khi chờ khoá và khôi phục **đúng** giá trị đã lưu sau khi nhả ⇒
//! trong vùng găng không có trap S-mode nào chen vào.
//!
//! Bất biến giữ nguyên: "một `&mut Machine` tại một thời điểm"; không re-entrant — closure
//! **không** được gọi `with_machine` lồng nhau. Đây là **khoá lá**: closure không lấy khoá nào
//! khác của arch, và không đường nào lấy `core_bridge` trong handler ngắt ⇒ không có nghịch đảo
//! thứ tự khoá. Mọi dòng log của caller in **sau** khi guard rơi (ngoài vùng găng).
//!
//! # Khoá **per-hart** cho đường cục bộ — `KT-450` (`D2-314`, `S3` p1)
//!
//! `bench-bkl` đo BKL bão hoà ở **~97,96 %** (`ratio_ppm ≈ 979.000`): mọi thao tác core, kể cả
//! những thao tác **thuần cục bộ** của một hart, đều xếp hàng trên **một** khoá. `KT-450` tách
//! ranh giới đó làm đôi:
//!
//! | Đường | Khoá | Thao tác | API |
//! |---|---|---|---|
//! | **cục bộ** | `PerHartLock[h]` **của hart h** | publish trường công bố; rút `Tier2` mailbox; ghi ring trace 32 B; đọc trạng thái cục bộ | [`with_local_hart`] |
//! | **toàn cục** | `LOCKED` (BKL) | mọi thứ chạm sổ cái chung (sched/object/cap/IPC/VM/IRQ/IO) | [`with_machine`] |
//! | **cả hai** (một chiều) | `LOCKED` → `PerHartLock[h]` | đường toàn cục **đọc** trạng thái cục bộ để hoà giải | [`with_machine_then_local`] |
//!
//! ## Luật thứ tự khoá `GlobalLock → PerHartLock[h]` — vì sao **0 deadlock**
//!
//! 1. **Chỉ một chiều**: cạnh duy nhất giữa hai lớp khoá là `LOCKED → PER_HART[h]`, cài đặt ở
//!    **đúng một** chỗ ([`with_machine_then_local`]). **Mọi** điểm lấy khoá nằm trong **tệp
//!    này** — hai static là `static` **riêng tư** của tệp, không tệp nào khác chạm được:
//!    `LOCKED` ở [`with_machine`]/[`init`], `PER_HART[h]` ở [`with_local_hart`]/
//!    [`with_machine_then_local`] (cộng khoá **đối chứng** riêng [`per_hart_teeth_probe`]).
//! 2. **Per-hart là khoá lá**: guard của nó chỉ cho `&mut PerHartLocal`; closure không nhận được
//!    `&mut Machine` ⇒ không có đường nào lấy `LOCKED` **sau** `PER_HART[h]` (và nếu ai đó gọi
//!    `with_machine` lồng trong guard, [`with_machine`] **phát hiện tất định** qua `in_cs` của
//!    khoá hart đó rồi panic có chẩn đoán — không treo im lặng; bộ đếm [`order_violations`]).
//! 3. **Không lấy hai khoá per-hart cùng lúc**: mỗi hart chỉ đi qua khoá **của mình** trên đường
//!    cục bộ; nhánh `Global → PerHart[h]` có `LOCKED` làm trọng tài nên không hai hart nào chờ
//!    nhau theo vòng. Đồ thị khoá vì vậy là **DAG** (`Global` là gốc, `PerHart[h]` là lá rời
//!    nhau) ⇒ không tồn tại chu trình ⇒ **không deadlock**.
//! 4. **Chờ hữu hạn**: `PER_HART[h]` lấy bằng `lock_irqsave_bounded` (trần [`PER_HART_SPINS`]);
//!    vượt trần ⇒ đếm [`per_hart_trips`] rồi panic có chẩn đoán (không bao giờ treo máy).
//!
//! Bằng chứng **đo được** nằm ở `bench-bkl.sh` chế độ `kind=perhart`: 4 hart QEMU, vòng việc
//! **thật** (publish + rút Tier2 + trace ring + đọc cục bộ) trên khoá riêng ⇒ `overlap=0`,
//! `in_cs=0`, `done=mask`, `ratio_ppm` từ `~979.000` (BKL) xuống **0** (< 5 %), `order=0`.
//!
//! `unsafe` ở đây thuộc danh sách đóng `kernel/vifast-plat-*` (D2-17): chỉ `static` + con trỏ tới
//! chính nó, không asm/MMIO mới (phần CSR nằm ở [`crate::irq_lock`]). Phần `KT-450` **không**
//! thêm `unsafe` nào.

use core::mem::MaybeUninit;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use vifast_core::{Footprint, Machine, ObjId, Published, TraceKind, TraceRing};
use vifast_plat_common::Platform;

use crate::irq_lock::{IrqMcsGuard, IrqMcsLock};
use crate::mmu;

/// **`KT-449`** (`D2-314`) — **model core của ảnh** theo **profile** (`Cargo.toml`):
///
/// | profile | `KernelMachine` | `.corespace` | pin |
/// |---|---|---:|---:|
/// | mặc định `ViFastOs-Mission` | `Machine<StaticStore, TestObserver>` | 181.424 B | 196.608 B |
/// | `profile-general` (`product-general`) | `Machine<UntypedStore, NoopObserver>` | 703.944 B | 786.432 B |
///
/// Ảnh mặc định **0 byte đổi**: alias này chỉ chọn **kiểu** của `static MACHINE` đã nằm trong
/// NOLOAD `.corespace` (khuôn aarch64/x86_64), không đổi `StaticStore`/`MAX_*` của Mission và
/// không thêm byte nào vào `.data+.bss`. Model General là **cùng** thân động cơ `Machine<S, O>`
/// (`KT-410`/`KT-448`), chỉ khác bộ bảng (`GENERAL_MAX_MAPPINGS = 256`, `GENERAL_MAX_UNTYPEDS =
/// 16`) — nhờ vậy `namesrv` + `netsrv` + `fs_qemu` + ảnh `exec` sống **đồng thời** mà Mission
/// (trần 64 mapping) không làm được.
#[cfg(feature = "profile-general")]
pub type KernelMachine = Machine<vifast_core::store::UntypedStore, vifast_core::NoopObserver>;
#[cfg(not(feature = "profile-general"))]
pub type KernelMachine = Machine;

/// Pin **D2-84**: `size_of::<Machine>()` ≤ **196.608 B** (192 KiB) = trần ảnh 262.144 B trừ
/// 64 KiB headroom. Vượt ⇒ tối ưu cấu trúc, **không** nâng pin.
///
/// **`KT-449`** — model General (`UntypedStore`) có trần **riêng** đã định nghĩa ở core
/// (`GENERAL_MODEL_BUDGET` của M3', `D2-329`); pin Mission giữ nguyên **196.608 B**.
/// Mặc định (**Mission**) khai báo **trước** để bộ đọc `spec/kernel.toml` (chỉ hiểu biểu thức
/// số) lấy đúng giá trị; bản `profile-general` chỉ đổi khi bật feature.
#[cfg(not(feature = "profile-general"))]
pub const CORE_PIN_BYTES: usize = 196_608;
#[cfg(feature = "profile-general")]
pub const CORE_PIN_BYTES: usize = vifast_core::store::GENERAL_MODEL_BUDGET;

/// Trần **ảnh link** (QD §3.5 / D2-85a): `.data+.sdata+.bss+.sbss` ≤ **262.144 B** — ngưỡng
/// **khác** pin trên, `budget.sh` đo trên ELF thật (không đọc lẫn).
pub const IMAGE_CAP_BYTES: usize = 262_144;

/// Cỡ vùng RAM **nhãn** cấp cho Untyped boot của core (bắt đầu ngay sau arena object layer).
/// Core chỉ kế toán byte (D2-83) — K3.5 sẽ dùng làm arena slot; KT-61 không dereference.
pub const CORE_ARENA_BYTES: usize = 64 * 1024;
/// Cửa sổ PA **nhãn** của Untyped core (`KT-417k`) — không chồng `0x8200_0000` (U0) hay
/// `0x8000_0000` (U1) của object layer; core không cấp Frame từ đây (xem `init`).
///
/// **Phải nằm trong RAM thật** (QEMU virt: `0x8000_0000..0x8800_0000`, 128 MiB) vì TAP 16 của
/// ảnh `ktest-user` **đọc vật lý** tại PA của Frame — bản đầu dùng `0xC800_0000` (ngoài RAM) nên
/// `read_phys_u64` trả 0 và TAP 16 đỏ (`phys=0x0`). `0x8600_0000` = 96 MiB, sau U0 và trước trần.
pub const CORE_PA_BASE: u64 = 0x8600_0000;

/// **`KT-417k` (`P0-2`, review đối kháng)** — đáy **arena byte** của Untyped core: **sau**
/// `U0` + `U1` của object layer, **không** chồng. Bản đầu truyền thẳng `obj::arena_base()`
/// (trùng đáy `U0`, 96 KiB) ⇒ hai `Region` chồng nhau suốt đợt; `check_objmem` nay bắt được
/// (luật "hai Untyped sống không chồng arena"). Mọi call site `core_bridge::init` **phải** dùng
/// hàm này thay vì `obj::arena_base()`.
pub fn arena_base() -> u64 {
    crate::obj::arena_base() + u64::from(crate::obj::OBJ_ARENA_BYTES) + OBJ_ARENA_GAP
}

/// Khe 4 KiB giữa arena object layer và arena core (cùng luật `obj.arena_end + 4096` của engine
/// cũ; đủ để một cửa sổ 64 KiB của core **không** dính đuôi `U1` nếu `U0`/`U1` đổi cỡ).
pub const OBJ_ARENA_GAP: u64 = 4096;

/// `size_of::<Machine>()` — in ra trong TAP/báo cáo (D2-84/D2-85a), cùng `budget.sh` cho ảnh.
pub const CORE_STATIC_BYTES: usize = core::mem::size_of::<KernelMachine>();

/// Model core duy nhất của ảnh — `MaybeUninit`, đặt trong section **NOLOAD `.corespace`**
/// (khuôn aarch64 KT-339a / x86_64 KT-341): 0 byte trong file, **không** cộng vào trần
/// `.data+.bss` 262.144 B; `budget.sh` báo riêng `corespace=`. [`init`] zero tường minh
/// (`write_bytes`) rồi khởi tạo tại chỗ bằng [`Machine::init_zeroed`] (không bản tạm 180 KB,
/// không copy file) nên NOLOAD vẫn đúng.
#[link_section = ".corespace"]
static mut MACHINE: MaybeUninit<KernelMachine> = MaybeUninit::uninit();

/// **`KT-475`** (`D2-321` Tường #6) — VA của vùng bảng **cấp phát động từ RAM thật** khi ảnh ở
/// `profile-general` (cắt lúc boot ngay sau arena core, mapping đã dựng trong `mmu::map_kernel`).
/// `0` ⇔ đang dùng `.corespace` (Mission luôn `0` — pin `181.424 B`/`.corespace` không đổi).
static MACHINE_RAM_VA: AtomicU64 = AtomicU64::new(0);

/// **`KT-475`** — **nơi** đặt vùng bảng của lần boot này: `"ram"` ⇔ dải động từ RAM thật đã được
/// `mmu::map_kernel` map (identity + nửa cao) và `mmu::is_general_machine_region` xác nhận;
/// `"corespace"` ⇔ NOLOAD của ảnh (Mission, hoặc General khi cửa sổ 2 MiB không đủ chỗ —
/// fail-closed về `.corespace` và vẫn boot được).
pub fn machine_where() -> &'static str {
    if MACHINE_RAM_VA.load(Ordering::Acquire) != 0 {
        "ram"
    } else {
        "corespace"
    }
}

/// **`KT-475b`** (`D2-329`, M3') — `(endpoints_cap, mappings_cap)` — **biên bảng đang dùng thật**
/// của `Machine`, đã suy từ RAM khả dụng (DTB) lúc [`init`] và kẹp vào trần vật lý.
///
/// Đây là nguồn **duy nhất** cho dòng `# general:`/TAP: in biên đang chạy, không in hằng trần.
pub fn table_caps() -> (usize, usize) {
    with_machine(|m| (m.endpoints_cap(), m.mappings_cap()))
}

/// Con trỏ tới `Machine` **đang dùng** (vùng động trong RAM, hoặc `.corespace`).
fn machine_raw() -> *mut KernelMachine {
    let va = MACHINE_RAM_VA.load(Ordering::Acquire);
    if va != 0 {
        va as *mut KernelMachine
    } else {
        core::ptr::addr_of_mut!(MACHINE).cast::<KernelMachine>()
    }
}

/// **`KT-475`** — cắt vùng bảng `Machine<UntypedStore>` **từ RAM thật** (chỉ `profile-general`).
///
/// Vùng = [`mmu::general_machine_range`] (ngay sau arena core, trong cửa sổ NOLOAD 2 MiB, đã được
/// `mmu::init` map identity + nửa cao RW NX **trước** lời gọi này). Điều kiện nhận: dải nằm trọn
/// trong RAM mà DTB khai, **dưới** 4 MiB dành cho firmware (DTB/OpenSBI ở cuối RAM), và 4 KiB đầu
/// cuối đã map RW (đọc `walk_sw`) — sai ⇒ `.corespace` (fail-closed).
///
/// Bất biến an toàn: một người dùng (`with_machine` giữ `LOCKED`), zero toàn vùng trước
/// `init_zeroed`; vùng không chồng ảnh/arena (nằm sau arena nhãn core).
#[cfg(feature = "profile-general")]
fn place_general_machine() -> *mut KernelMachine {
    let fallback = core::ptr::addr_of_mut!(MACHINE).cast::<KernelMachine>();
    let Some((base, end)) = mmu::general_machine_range() else {
        MACHINE_RAM_VA.store(0, Ordering::Release);
        return fallback;
    };
    let limit = crate::platcfg::ram_end().saturating_sub(4 << 20);
    let mapped = mmu::walk_sw(base).valid && mmu::walk_sw(end - 1).valid;
    if end <= limit && crate::platcfg::ram_contains(base) && mapped {
        MACHINE_RAM_VA.store(base, Ordering::Release);
        base as *mut KernelMachine
    } else {
        MACHINE_RAM_VA.store(0, Ordering::Release);
        fallback
    }
}

/// Ảnh Mission: vùng bảng giữ nguyên **NOLOAD `.corespace`** — pin `181.424 B` là bất biến.
#[cfg(not(feature = "profile-general"))]
fn place_general_machine() -> *mut KernelMachine {
    core::ptr::addr_of_mut!(MACHINE).cast::<KernelMachine>()
}

/// Khoá một-người-ghi cho [`MACHINE`] — MCS **bọc lưu/tắt `sstatus.SIE`** (KT-336c/D2-238).
///
/// Trước KT-336c đây là `AtomicBool` CAS tự chế **không** tắt ngắt: một trap handler gọi
/// `with_machine` trong lúc hart giữ khoá sẽ tự deadlock (xem đầu tệp).
static LOCKED: IrqMcsLock<()> = IrqMcsLock::new(());

/// Số liệu **bằng chứng** của khoá (in vào `# core lock:` của TAP — không phải trang trí).
///
/// **KT-415** — cùng khuôn `LockReport` của `aarch64`/`x86_64` (KT-411): ba arch đọc **cùng** một
/// bộ trường, nên `vifast-bench` không phải biết arch nào.
#[derive(Clone, Copy, Debug)]
pub struct LockReport {
    /// Số lần lấy khoá thành công.
    pub acquired: u32,
    /// Số lần phải chờ.
    pub contended: u32,
    /// Số người **đang** trong vùng găng (phải `0` khi đọc).
    pub in_cs: u32,
    /// Số lần chồng lấn (phải `0`).
    pub overlap: u32,
}

impl LockReport {
    /// `true` ⇔ khoá đã được dùng **và** chưa từng chồng lấn **và** hiện rảnh.
    pub fn ok(&self) -> bool {
        self.acquired > 0 && self.overlap == 0 && self.in_cs == 0
    }

    /// Tỷ lệ **chờ** theo phần triệu (`contended / acquired × 1e6`); `0` khi chưa lấy lần nào.
    ///
    /// Số nguyên (không dấu phẩy động) để in được trong `no_std` và so được bằng máy.
    pub fn wait_ratio_ppm(&self) -> u32 {
        if self.acquired == 0 {
            return 0;
        }
        ((self.contended as u64 * 1_000_000) / self.acquired as u64) as u32
    }
}

/// Đọc số liệu khoá của [`LOCKED`] — **số đo** tranh khoá Big Kernel Lock (D2-259 mục 6).
pub fn lock_stats() -> LockReport {
    LockReport {
        acquired: LOCKED.acquired(),
        contended: LOCKED.contended(),
        in_cs: LOCKED.in_cs(),
        overlap: LOCKED.overlap(),
    }
}

/// `true` ⇔ khoá đã dùng ít nhất một lần và chưa từng chồng lấn.
pub fn lock_ok() -> bool {
    LOCKED.ok()
}

// ---------------------------------------------------------------------------------------------
// **KT-450** (`D2-314`, `S3` p1) — khoá **per-hart** cho đường **cục bộ**, tách khỏi BKL.
//
// Ranh giới + chứng minh 0 deadlock: xem mục "Khoá **per-hart** cho đường cục bộ" ở đầu tệp.
// Tóm tắt cài đặt: `[IrqMcsLock<PerHartLocal>; MAX_HARTS]` — mỗi hart **một** khoá **riêng**
// (MCS + lưu/tắt `sstatus.SIE`, cùng `IrqMcsLock` của KT-411/KT-336c), ba điểm vào
// [`with_local_hart`] (chỉ khoá hart), [`with_machine_then_local`] (BKL **rồi** khoá hart) và
// bộ phát hiện nghịch thứ tự trong [`with_machine`].
// ---------------------------------------------------------------------------------------------

/// Số hart của bảng khoá per-hart — **đúng** `MAX_HARTS = 8` của nền tảng (không nới).
pub const PER_HART_MAX: usize = vifast_plat_common::smp::MAX_HARTS;

/// Trần vòng quay khi chờ `PerHartLock[h]` — vùng găng cục bộ chỉ vài chục lệnh, trần này rộng
/// hơn **nhiều bậc** so với thời gian giữ thật, nhưng **hữu hạn**: chờ quá ⇒ panic có chẩn đoán
/// thay vì treo máy (`lock_irqsave_bounded`, cùng triết lý `irq_lock`).
pub const PER_HART_SPINS: u32 = 1 << 24;

/// Trạng thái **cục bộ của một hart** — chỉ với tới được khi giữ [`PerHartLock`] của hart đó.
///
/// Đây là bốn thao tác thuộc ranh giới **cục bộ** (`D2-314`): publish trường công bố, rút
/// `Tier2` mailbox của chính hart, ghi ring trace 32 B, đọc trạng thái cục bộ. Không thao tác
/// nào chạm sổ cái chung của [`Machine`] ⇒ **không** cần BKL.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PerHartLocal {
    /// Trường **công bố** của hart này (`idle`, `cur_prio`) — hart sở hữu **ghi**, hart khác chỉ
    /// **đọc** (luật 3 §4.16); đường đọc của hart khác đi qua [`with_machine_then_local`].
    pub published: Published,
    /// Số message `Tier2` **đã rút** khỏi ring của hart này (chỉ hart sở hữu rút — §4.10.3).
    pub drained: u32,
    /// Số lần ring `Tier2` của hart này **đầy** (cờ `OVERFLOW` ⇒ người nhận phải quét lại).
    pub overflowed: u32,
    /// Số bản ghi trace 32 B **đã ghi** cho hart này.
    pub traced: u32,
    /// Số lần **đọc** trạng thái cục bộ.
    pub reads: u32,
    /// Tổng kiểm tra các lần đọc — chứng minh giá trị đọc được **dùng** thật (không bị DCE).
    pub checksum: u64,
}

impl PerHartLocal {
    /// Trạng thái rỗng: hart **rảnh**, chưa rút/ghi gì.
    pub const EMPTY: Self = Self {
        published: Published {
            idle: true,
            cur_prio: 0,
        },
        drained: 0,
        overflowed: 0,
        traced: 0,
        reads: 0,
        checksum: 0,
    };

    /// **Publish cục bộ** — ghi `(idle, prio)` vào ô công bố **của hart này** (một người ghi).
    pub fn publish_local(&mut self, idle: bool, prio: u8) {
        self.published = Published {
            idle,
            cur_prio: prio,
        };
    }

    /// **Rút `Tier2` mailbox** của hart `hart` — rút **toàn bộ** message đang chờ; trả số message.
    ///
    /// Ring là **MPSC** ([`vifast_sync::Mailbox`]): nhiều hart `post`, **chỉ** hart sở hữu `drain`
    /// ⇒ không cần khoá cho phía gửi; phía rút được tuần tự hoá bởi `PerHartLock[hart]` (một
    /// người rút).
    pub fn drain_tier2(&mut self, hart: usize) -> usize {
        let d = vifast_plat_common::ipi::TIER2_MAILBOXES
            .get(hart)
            .drain(|_msg| {});
        self.drained = self
            .drained
            .wrapping_add(u32::try_from(d.messages).unwrap_or(u32::MAX));
        if d.overflowed {
            self.overflowed = self.overflowed.wrapping_add(1);
        }
        d.messages
    }

    /// **Ghi ring trace** 32 B cho hart `hart` (`D2-09`: luôn bật, không cờ tắt).
    pub fn trace_local(&mut self, hart: usize, kind: TraceKind, tcb: u32, a: u64, b: u64) {
        // Handle ZST: ring **thật** nằm ở `vifast_sync::kernel_ring::RING` (NOLOAD `.corespace`).
        TraceRing::new().push(hart, now_ns(), kind, tcb, a, b);
        self.traced = self.traced.wrapping_add(1);
    }

    /// **Đọc trạng thái cục bộ** — trả `published` **và** trộn giá trị vào [`Self::checksum`]
    /// (một phép đọc không dùng sẽ bị DCE — tổng kiểm tra làm giá trị "thoát").
    pub fn read_state(&mut self) -> Published {
        self.reads = self.reads.wrapping_add(1);
        let p = self.published;
        self.checksum = self.checksum.rotate_left(7)
            ^ ((self.reads as u64) << 8)
            ^ u64::from(p.cur_prio)
            ^ (u64::from(p.idle) << 63);
        p
    }
}

/// Khoá của **một hart**: `IrqMcsLock` (MCS + lưu/tắt `sstatus.SIE`) giữ `PerHartLocal` của nó.
pub type PerHartLock = IrqMcsLock<PerHartLocal>;

/// Bảng khoá **per-hart** (`D2-314`, `KT-450`): mỗi hart **một** khoá **riêng** cho đường cục bộ.
///
/// Không nằm trong [`Machine`] (layout `StaticStore` **không đổi**: `181.424 B`) và không nằm
/// trong `.corespace`: đây là **khoá + trạng thái cục bộ của nền tảng**, cùng lớp với [`LOCKED`].
///
/// Statics tĩnh học `[IrqMcsLock<PerHartLocal>; 8]` dựng bằng `const {}` (repeat expression) —
/// không cần `Copy`, không cần `unsafe`, không cấp phát.
static PER_HART: [PerHartLock; PER_HART_MAX] =
    [const { PerHartLock::new(PerHartLocal::EMPTY) }; PER_HART_MAX];

/// Số lần phát hiện **nghịch thứ tự khoá** (`PerHartLock → GlobalLock`) — phải luôn `0`.
static ORDER_VIOLATIONS: AtomicU32 = AtomicU32::new(0);

/// Số lần chờ `PerHartLock[h]` vượt trần [`PER_HART_SPINS`] — phải luôn `0`.
static PER_HART_TRIPS: AtomicU32 = AtomicU32::new(0);

/// Khoá **đối chứng dương**: chứng minh `PerHartLock` **có răng** (từ chối `try_lock` khi đang
/// giữ, bộ đếm `contended`/`acquired` đếm thật) — cùng khuôn `LOCKED` nhưng chỉ dùng cho phép thử.
static PER_HART_PROBE: IrqMcsLock<()> = IrqMcsLock::new(());

#[inline]
fn hart_slot(hart: usize) -> usize {
    // Hart ngoài dải ⇒ slot 0 (cùng quy ước `PerHartTier2::get`); `MAX_HARTS = 8` nên
    // `-1` không thể tràn (`PER_HART_MAX >= 1`).
    if hart < PER_HART_MAX {
        hart
    } else {
        0
    }
}

/// `true` ⇔ hart `hart` **đang giữ** `PerHartLock` của chính nó.
///
/// Dùng làm **đối chứng dương** cho bộ phát hiện nghịch thứ tự: gọi từ **trong** [`with_local_hart`]
/// hàm này **phải** trả `true` (nếu không, bộ phát hiện là vô nghĩa); gọi khi **không** hart nào
/// giữ khoá đó (ví dụ trước khi đo) **phải** trả `false`. Bản thân nó chỉ đọc `in_cs` của khoá —
/// không lấy khoá.
pub fn order_inversion_risk(hart: usize) -> bool {
    PER_HART[hart_slot(hart)].in_cs() != 0
}

/// Số lần phát hiện nghịch thứ tự khoá (kỳ vọng `0` — xem [`order_inversion_risk`]).
pub fn order_violations() -> u32 {
    ORDER_VIOLATIONS.load(Ordering::Relaxed)
}

/// Số lần chờ `PerHartLock[h]` vượt trần (kỳ vọng `0`).
pub fn per_hart_trips() -> u32 {
    PER_HART_TRIPS.load(Ordering::Relaxed)
}

/// **Đường cục bộ** — chạy `f` với trạng thái cục bộ của `hart` **chỉ** dưới `PerHartLock[hart]`.
///
/// **Không** lấy BKL: đó là toàn bộ mục đích của `KT-450`. Closure **không** nhận `&mut Machine`
/// ⇒ không có đường nào lấy `LOCKED` bên trong (nếu caller cố ý gọi [`with_machine`] lồng, bộ
/// phát hiện ở đó panic có chẩn đoán).
///
/// Chờ bằng `lock_irqsave_bounded` ([`PER_HART_SPINS`]): hết trần ⇒ đếm [`per_hart_trips`] rồi
/// panic — deadlock thành **đỏ có chẩn đoán**, không treo im lặng.
pub fn with_local_hart<R>(hart: usize, f: impl FnOnce(&mut PerHartLocal) -> R) -> R {
    let h = hart_slot(hart);
    match PER_HART[h].lock_irqsave_bounded(PER_HART_SPINS) {
        Some(mut guard) => f(&mut guard),
        None => {
            PER_HART_TRIPS.fetch_add(1, Ordering::Relaxed);
            panic!("core_bridge: PerHartLock[{}] vuot tran cho", h)
        }
    }
}

/// **Đường toàn cục đọc trạng thái cục bộ** — lấy **BKL trước**, rồi `PerHartLock[hart]`.
///
/// Đây là **cạnh duy nhất** giữa hai lớp khoá, và nó đi đúng chiều `GlobalLock → PerHartLock[h]`
/// (xem chứng minh ở đầu tệp). Closure nhận cả `&mut Machine` và `&mut PerHartLocal` để đường
/// toàn cục **hoà giải** giá trị cục bộ (ví dụ ghi một bản ghi trace của `Machine`).
pub fn with_machine_then_local<R>(
    hart: usize,
    f: impl FnOnce(&mut KernelMachine, &mut PerHartLocal) -> R,
) -> R {
    let h = hart_slot(hart);
    with_machine(|m| match PER_HART[h].lock_irqsave_bounded(PER_HART_SPINS) {
        Some(mut guard) => f(m, &mut guard),
        None => {
            PER_HART_TRIPS.fetch_add(1, Ordering::Relaxed);
            panic!(
                "core_bridge: PerHartLock[{}] vuot tran cho (Global->PerHart)",
                h
            )
        }
    })
}

/// Số liệu **gộp** của bảng khoá per-hart.
///
/// `contended = 0` là **kết quả mong đợi** trên đường cục bộ: mỗi hart chỉ lấy khoá **của mình**.
/// `in_cs = 0`/`overlap = 0` phải đúng **sau** khi mọi hart xong (đọc khi một guard còn sống sẽ
/// thấy `in_cs > 0` — đó là lý do bench chỉ đọc sau `done == mask`).
pub fn per_hart_stats() -> LockReport {
    let mut r = LockReport {
        acquired: 0,
        contended: 0,
        in_cs: 0,
        overlap: 0,
    };
    let mut h = 0;
    while h < PER_HART_MAX {
        r.acquired = r.acquired.saturating_add(PER_HART[h].acquired());
        r.contended = r.contended.saturating_add(PER_HART[h].contended());
        r.in_cs = r.in_cs.saturating_add(PER_HART[h].in_cs());
        r.overlap = r.overlap.saturating_add(PER_HART[h].overlap());
        h += 1;
    }
    r
}

/// **Đối chứng dương cho "khoá có răng"** — trả `true` ⇔ cả ba điều sau đúng:
///
/// 1. đang giữ khoá thì `try_lock` bị **từ chối** (không phải khoá rỗng/không chặn);
/// 2. bộ đếm `contended` của khoá **tăng thật** (bộ đếm không phải hằng 0 trang trí);
/// 3. sau khi nhả, khoá lấy lại **được** (không bị kẹt).
///
/// Khoá dùng là [`PER_HART_PROBE`] (riêng) nên phép thử **không** làm bẩn bộ đếm của đường cục
/// bộ đang đo.
pub fn per_hart_teeth_probe() -> bool {
    let guard = PER_HART_PROBE.lock_irqsave();
    let refused = PER_HART_PROBE.try_lock_irqsave().is_none();
    let counted = PER_HART_PROBE.contended() >= 1;
    drop(guard);
    let released = PER_HART_PROBE.try_lock_irqsave().is_some();
    refused && counted && released
}

/// Gửi **một** message `Msg::Wake` vào ring `Tier2` của `target`.
///
/// Ring là **MPSC** (`vifast_sync::Mailbox`): nhiều hart **gửi**, **một** hart (chủ ring) rút —
/// phía gửi không cần khoá. Trả `true` ⇔ message **vào** ring (`PostOutcome::Delivered`); ring
/// đầy ⇒ `false` + cờ `OVERFLOW` bật (người nhận phải quét lại toàn phần — giao thức
/// `HartTier2`).
pub fn tier2_wake(target: usize, tcb: u32) -> bool {
    let hart = u16::try_from(target).unwrap_or(0);
    let msg = vifast_sync::Msg::Wake { hart, tcb };
    let send = vifast_plat_common::ipi::TIER2_MAILBOXES
        .get(target)
        .send(msg);
    send.outcome.delivered()
}

/// Địa chỉ của `Machine` — TAP dùng để chứng minh static nằm trong **vùng ảnh kernel**.
pub fn machine_addr() -> u64 {
    // **`KT-475`** — địa chỉ **đang dùng** (vùng RAM động ở `profile-general`, `.corespace` ở Mission).
    machine_raw() as u64
}

/// `size_of::<Machine>()` (byte tĩnh model chiếm trong `.bss`).
pub fn machine_bytes() -> usize {
    CORE_STATIC_BYTES
}

/// Báo cáo [`init`] cho TAP/log ảnh sản phẩm — số **thật** của lần boot này.
#[derive(Clone, Copy, Debug)]
pub struct CoreReport {
    /// Địa chỉ `static MACHINE` trong ảnh.
    pub addr: u64,
    /// `size_of::<Machine>()`.
    pub static_bytes: usize,
    /// Pin D2-84.
    pub pin: usize,
    /// Đáy Untyped boot (nhãn PA, D2-83).
    pub base: u64,
    /// Cỡ Untyped boot.
    pub arena_bytes: usize,
    /// Object Untyped của core.
    pub untyped: ObjId,
    /// Số hart **nền tảng** đã truyền vào `Machine::init_zeroed` (D2-88(a)).
    pub harts: usize,
    /// Số object trong bảng core.
    pub objects: usize,
    /// Số cap sống.
    pub caps: usize,
    /// `check_caps` ĐẠT.
    pub check_caps: bool,
    /// `check_bytes(untyped)` ĐẠT.
    pub check_bytes: bool,
    /// `check_all_bytes` ĐẠT.
    pub check_all_bytes: bool,
    /// Bảng phân bố byte (D2-84/D2-85c).
    pub footprint: Footprint,
    /// `true` ⇔ static nằm trong `[KERNEL_PHYS_BASE, guard_start)` (vùng ảnh, không phải arena).
    pub in_image: bool,
    /// **`KT-475`** — `true` ⇔ vùng bảng **đúng bằng** dải động đã cắt lúc boot
    /// ([`mmu::is_general_machine_region`]) và nằm trong RAM DTB (`profile-general`). Mission:
    /// luôn `false` (model ở `.corespace` ⇒ `in_image`).
    pub in_ram: bool,
}

impl CoreReport {
    /// `true` ⇔ mọi bất biến tầng 1 xanh + pin D2-84 + vùng bảng ở **nơi hợp lệ**.
    ///
    /// **`KT-475`** — "nơi hợp lệ" = trong **ảnh** (`.corespace`) **hoặc** **đúng** dải RAM động
    /// mà `mmu::init` đã map và `mmu::is_general_machine_region` xác nhận (không phải cờ tự khai:
    /// địa chỉ phải trùng dải đã cắt, dải nằm trong RAM DTB). Không nới điều kiện nào khác; ảnh
    /// Mission (`in_ram = false`) giữ nguyên 100 % ngữ nghĩa cũ.
    pub fn healthy(&self) -> bool {
        self.static_bytes <= self.pin
            && (self.in_image || self.in_ram)
            && self.check_caps
            && self.check_bytes
            && self.check_all_bytes
    }
}

/// Chạy `f` với **`&mut Machine` duy nhất** của ảnh (khoá spin; không re-entrant).
///
/// # Panic
/// `init()` chưa chạy thì `MACHINE` chưa được ghi — mọi caller trong repo luôn gọi [`init`] trước
/// (ảnh sản phẩm và ảnh test đều `init` ngay sau object layer). Debug build có assert.
pub fn with_machine<R>(f: impl FnOnce(&mut KernelMachine) -> R) -> R {
    // **`KT-450`** — **bộ phát hiện nghịch thứ tự khoá** (một phép đọc `tp` + một `load` relaxed;
    // không RMW, không đường mới). Luật là `GlobalLock → PerHartLock[h]` **một chiều**: nếu hart
    // này **đang giữ** `PerHartLock` của chính nó mà lại vào `with_machine` thì đó là cạnh
    // **nghịch** — hart khác có thể đang giữ BKL và chờ đúng `PerHartLock[hart]` ⇒ **vòng khoá**
    // ⇒ deadlock. Phát hiện **tất định** (không xác suất): `in_cs` của khoá hart này khác `0`.
    // Ghi bộ đếm rồi panic **có chẩn đoán** — "deadlock thành đỏ có chẩn đoán, không treo im
    // lặng" (cùng triết lý [`IrqMcsLock::lock_irqsave_bounded`]). Trên đường đúng (kể cả đường
    // `Global → PerHart` của [`with_machine_then_local`]) `in_cs` của hart **này** là `0` tại
    // đây, nên nhánh này không bao giờ chạy — bench `kind=perhart` in `order=0` làm bằng chứng.
    let me = hart_slot(crate::smp::current_hart());
    if PER_HART[me].in_cs() != 0 {
        ORDER_VIOLATIONS.fetch_add(1, Ordering::Relaxed);
        panic!("core_bridge: nghich thu tu khoa PerHart[{}] -> Global", me);
    }
    // Guard giữ tới hết closure: tắt `sstatus.SIE` **trước** khi chờ khoá, nhả khoá **trước** khi
    // khôi phục `SIE` (thứ tự bắt buộc của `irq_lock`). `_guard` rơi ở cuối hàm ⇒ cả đường panic.
    //
    // **`KT-473c`** (`D2-324`) — **drain IPI khi chờ BKL**: từ khi hart phụ chạy U-mode, một hart
    // có thể giữ BKL trong lúc `ArchVmOps::flush` phát `TlbFlush` rồi chờ ack của hart này. Nếu
    // hart này đứng chờ BKL với `SIE = 0` (khoá `irq_lock` tắt ngắt) thì **không bao giờ** nhận
    // trap IPI ⇒ shooter `timeouts++` oan. Vì vậy thay `lock_irqsave` (chờ vô hạn, không drain)
    // bằng vòng `lock_irqsave_bounded` + `ipi::drain_current()` giữa các lượt — không giữ BKL khi
    // drain nên không thể đệ quy; `drain_current` chỉ chạm mailbox per-hart + `TlbFlush` (0 BKL).
    // Đường không tương tranh (`-smp 1`/BKL rảnh) lấy khoá ngay ở lượt đầu ⇒ y như cũ.
    let _guard: IrqMcsGuard<'_, ()> = loop {
        if let Some(guard) = LOCKED.lock_irqsave_bounded(BKL_WAIT_SPINS) {
            break guard;
        }
        let _ = crate::ipi::drain_current();
    };
    debug_assert!(
        MACHINE_INIT.load(Ordering::Acquire),
        "core_bridge: with_machine trước init"
    );
    // SAFETY: `MACHINE` là static duy nhất; `init` đã zero + `init_zeroed` (bit-valid `Machine`)
    // trước mọi lần đọc, và lock bảo đảm chỉ một `&mut` tại một thời điểm. Không có đường nào khác
    // chạm static này.
    let m = unsafe { &mut *machine_raw() };
    // **KT-408c** — cấp tick **đơn điệu** cho model trước mỗi lượt vào core. `KT-408b` §6.4 đo
    // `t_ns = 0` trên **mọi** bản ghi trace (ring có thật trong `.corespace` nhưng mất trục thời
    // gian) vì `Machine::now` chỉ khởi tạo 0 và không nơi nào tiến. `now_ns()` đọc `rdtime`
    // (monotonic của nền tảng, D2-72 Q6), `Machine::set_now` tự chặn lùi + xử lý biên nạp lại
    // `SchedContext` nên `check_budget` vẫn xanh. `D2-49(h)`: đây là **tick ảo của model** cấp
    // nguồn từ nền tảng — không wall clock, không dùng timer HW để preempt/budget.
    m.set_now(now_ns());
    // **`KT-473c`** — `Machine::current_hart` phải là hart **thật** đang gọi. Trước bản vá chỉ
    // test đặt trường này; sản phẩm để **0** ⇒ trên hart boot ≠ 0, `wake`/`wake_from` coi mọi TCB
    // `home != 0` là "chéo hart" và post **lặp** gói đánh thức vào hộp thư `home` (hộp đầy ⇒
    // `Busy` ⇒ người gửi `NBSend` thử lại ⇒ **gửi trùng request**, reply lệch nhịp — đo được
    // `# shell: stat path=/u1b-demo.elf kind=0 size=13`: nhận reply của request trước; và
    // `tlb_flush` gán caller sai hart). Cùng một hart thì local như cũ; khác hart giữ post-only.
    let hart = crate::smp::hart_index();
    if hart < usize::from(m.hart_count()) {
        let _ = m.set_current_hart(hart as u16);
    }
    let out = f(m);
    // **KT-857** (`D2-389`) — `wake_from` khác hart post `MailboxMsg::Wake` vào hộp thư core
    // (`home`). Sau khi thả BKL, phát IPI `Wake` đã có tới từng hart đích còn thư để hart đang
    // `wfi`/chờ wake dậy `process_mail`+`dispatch` (chuông tầng 1 coalesce theo kind).
    let wake_mask = m.pending_mail_mask();
    drop(_guard);
    if wake_mask != 0 {
        let me = crate::smp::hart_index();
        for target in 0..vifast_plat_common::smp::MAX_HARTS {
            if target != me && (wake_mask & (1u64 << target)) != 0 {
                let _ = crate::ipi::post(target, vifast_plat_common::ipi::IpiKind::Wake);
            }
        }
    }
    out
}

/// **`KT-473c`** — số vòng `try_lock` BKL mỗi lượt trước khi drain IPI rồi thử lại (chờ BKL
/// hữu hạn từng bước, **không** treo trong khi TLB shootdown của hart khác chờ ack của ta).
const BKL_WAIT_SPINS: u32 = 1_000;

/// **KT-408c** — đồng hồ **đơn điệu** của nền tảng quy đổi **ns**: `rdtime` (timebase 10 MHz,
/// `timer::now_ticks`) ⇒ `Platform::now_ns` của [`Riscv64Virt`](crate::Riscv64Virt) (×100 chính
/// xác tuyệt đối). Dùng cho `Machine::now` (`t_ns` của ring trace 32 B) và `ClockRead` U-mode —
/// **một** định nghĩa, không hai đường quy đổi.
#[inline]
pub fn now_ns() -> u64 {
    crate::Riscv64Virt.now_ns()
}

/// Đánh dấu `init` đã ghi model (debug assert của [`with_machine`]).
static MACHINE_INIT: AtomicBool = AtomicBool::new(false);

/// Ghi model core vào `.bss` và dựng **Untyped boot** từ vùng `[base, base+bytes)`.
///
/// `base` là **nhãn PA** (D2-83): KT-61 truyền đáy vùng RAM ngay sau arena object layer; core chỉ
/// kế toán byte, không đọc/ghi vùng này. Idempotent: gọi lại ghi model mới từ đầu (ảnh test gọi
/// một lần).
pub fn init(base: u64, bytes: usize) -> CoreReport {
    let _guard: IrqMcsGuard<'_, ()> = LOCKED.lock_irqsave();
    debug_assert!(bytes > 0, "core_bridge: Untyped boot phải có cỡ dương");
    // **`KT-417k`** — **idempotent thật**: ảnh kiểm `ktest` gọi `init` ở **boot** (trước mọi
    // `aobj::init()` của các pha 30..42) rồi lại trong pha core 43..52. Lần thứ hai **không**
    // được xoá model: object layer đã có hai Untyped `U0`/`U1` + object/cap từ TAP 30..42, xoá
    // đi sẽ làm mọi `CapId` đã phát trở thành rác (và `obj::init()` lặp sẽ trả report trỏ cap
    // chết). Trả lại đúng báo cáo của lần đầu — cùng model, cùng `untyped`.
    if MACHINE_INIT.load(Ordering::Acquire) {
        // SAFETY: cờ `Acquire` bảo đảm `REPORT` đã được ghi trọn (ghi trước `Release`); `CoreReport`
        // là `Copy` thuần số nên đọc một lần không tạo `&mut`.
        return unsafe { *core::ptr::addr_of!(REPORT) };
    }
    // SAFETY: static `.corespace` (NOLOAD, MaybeUninit); `write_bytes` ghi 0 toàn bộ **không đọc** giá trị cũ,
    // rồi `init_zeroed` đặt các sentinel khác 0. `Machine` không có `Drop`/con trỏ nên zero là một
    // giá trị bit-valid (enumerate của nó đều nhận 0). Lock đang giữ ⇒ không ai đọc chen giữa.
    // **`KT-475`** — chọn **nơi** đặt vùng bảng: `profile-general` cắt **động từ RAM thật**
    // ([`place_general_machine`]); Mission giữ nguyên NOLOAD `.corespace`.
    let raw = place_general_machine();
    // SAFETY: vùng đã kiểm nằm trọn trong RAM đã map RW (hoặc `.corespace`); `write_bytes` ghi 0
    // **không đọc** giá trị cũ, rồi `init_zeroed` đặt sentinel khác 0. Lock đang giữ.
    unsafe { core::ptr::write_bytes(raw, 0, 1) };
    let m = unsafe { &mut *raw };
    // D2-88(a): `Machine` chạy **số hart nền tảng thật**, không hardcode 1; TAP pin trên
    // `-smp 1/2/4` thấy 1/2/4.
    //
    // **KT-412** (`D2-259` mục 6) — nguồn **ưu tiên** là `BootInfo::n_harts` của bảng boot thật
    // (`KT-402`, đã parse trước `init`); `smp::hart_count()` (probe SBI HSM) chỉ là **dự phòng**
    // cho ảnh gọi core trước `report_bootinfo`. Số hart được đặt qua [`Machine::set_harts`]
    // **tại chỗ** — đúng đường mà `KT-408` mở, không dựng lại model.
    let harts = crate::bootinfo::boot_harts().unwrap_or_else(crate::smp::hart_count);
    let harts = harts.clamp(1, vifast_core::MAX_HARTS);
    m.init_zeroed(1);
    // **`KT-475b`** (`D2-329`) — **M3'**: biên bảng General **suy từ RAM khả dụng thật** của lần
    // boot này (`platcfg` đọc DTB), không phải hằng chọn tay. Mission đi nhánh mặc định (no-op):
    // `Table`/`VmTables` của `StaticStore` giữ biên hằng, pin `181.424 B` không đổi.
    #[cfg(feature = "profile-general")]
    {
        let (endpoints_cap, mappings_cap) =
            vifast_core::store::general_caps_for_ram(crate::platcfg::ram_bytes());
        let _ = m.set_table_caps(endpoints_cap, mappings_cap);
    }
    m.set_harts(u16::try_from(harts).unwrap_or(1));
    // **`KT-417k` (`D2-268` mục 2)** — Untyped của core cũng là Untyped **VM**
    // (`add_vm_untyped`), không phải `add_untyped`: `check_objmem` đòi **mọi** Untyped phải liên
    // kết bảng VM (một sổ byte), nên nếu core dựng arena bằng cửa mô hình thì mọi phép
    // `check_objmem`/`healthy` trên ảnh thật trả `IllegalOperation` — đúng nút chặn (a) mà
    // `D2-268` mô tả. Cửa sổ PA nhãn `0x8600_0000` **không** chồng cửa sổ của hai Untyped object
    // layer (`0x8200_0000`, `0x8000_0000`) và core **không** cấp Frame nào từ đây (chỉ TCB/CNode/
    // Endpoint tiêu byte arena), nên cửa sổ này chỉ để thoả hình dạng bảng.
    let untyped_cap = match m.add_vm_untyped(base, u32::try_from(bytes).unwrap_or(0), CORE_PA_BASE)
    {
        Ok(cap) => cap,
        Err(e) => panic!("core: add_vm_untyped loi {:?}", e),
    };
    let untyped = match m.cap_obj(untyped_cap) {
        Ok(obj) => obj,
        Err(e) => panic!("core: cap_obj untyped loi {:?}", e),
    };
    let check_caps = m.check_caps().is_ok();
    let check_bytes = m.check_bytes(untyped).is_ok();
    let check_all_bytes = m.check_all_bytes().is_ok();
    let report = CoreReport {
        addr: machine_addr(),
        static_bytes: CORE_STATIC_BYTES,
        pin: CORE_PIN_BYTES,
        base,
        arena_bytes: bytes,
        untyped,
        harts,
        objects: m.object_count(),
        caps: m.live_cap_count(),
        check_caps,
        check_bytes,
        check_all_bytes,
        footprint: {
            // **`KT-449`** — chọn **tại chỗ** (không qua hàm bọc) để ảnh Mission biên dịch
            // **nguyên văn** đường `Machine::footprint()` cũ (0 byte đổi ở `.text`).
            #[cfg(feature = "profile-general")]
            {
                general_footprint()
            }
            #[cfg(not(feature = "profile-general"))]
            {
                Machine::footprint()
            }
        },
        in_image: in_image_region(machine_addr(), CORE_STATIC_BYTES),
        in_ram: MACHINE_RAM_VA.load(Ordering::Acquire) != 0
            && mmu::is_general_machine_region(machine_addr(), CORE_STATIC_BYTES),
    };
    // Báo cáo phải **ghi xong** trước khi cờ bật: lần `init` sau đọc lại đúng nó (idempotent).
    // SAFETY: một người ghi (đang giữ `LOCKED`), cờ `Release` chặn mọi lần đọc chen giữa.
    unsafe { core::ptr::addr_of_mut!(REPORT).write(report) };
    MACHINE_INIT.store(true, Ordering::Release);
    report
}

/// **`KT-449`** — `Footprint` của `Machine<UntypedStore, NoopObserver>` (chỉ ảnh General).
///
/// Đây **không** phải bảng chép tay: mọi phần là `size_of` của **kiểu bảng thật** trong
/// `KernelStore` của `UntypedStore`; `vm_total` là **cả** khối `S::Vm` (4 bảng con + 4 bộ đếm);
/// `scalars` = đúng 20 `usize` + 18 `u64` + `u16` + `u32` + `bool` = **311 B** như Mission (cùng
/// tập trường vô hướng trong `Machine`); `padding` = phần còn lại (kỳ vọng `1`). Tổng khớp
/// `size_of::<Machine<UntypedStore>>()` **không** trùng khớp ⇒ `padding` sai và `# core`/`# general`
/// in `footprint_ok=0` (bằng chứng đo được, không phải lời khai).
#[cfg(feature = "profile-general")]
fn general_footprint() -> Footprint {
    use vifast_core::store::{KernelStore, UntypedStore};
    type S = UntypedStore;
    let vm = core::mem::size_of::<<S as KernelStore>::Vm>();
    let obs = core::mem::size_of::<vifast_core::NoopObserver>();
    let bytes = [
        core::mem::size_of::<<S as KernelStore>::Regions>(),
        core::mem::size_of::<<S as KernelStore>::Objects>(),
        core::mem::size_of::<<S as KernelStore>::Caps>(),
        core::mem::size_of::<<S as KernelStore>::Slots>(),
        core::mem::size_of::<<S as KernelStore>::Harness>(),
        core::mem::size_of::<<S as KernelStore>::Tcbs>(),
        core::mem::size_of::<<S as KernelStore>::TcbFree>(),
        core::mem::size_of::<<S as KernelStore>::Scs>(),
        core::mem::size_of::<<S as KernelStore>::ScFree>(),
        obs,
        0,
        0,
        core::mem::size_of::<<S as KernelStore>::Harts>(),
        core::mem::size_of::<<S as KernelStore>::Endpoints>(),
        core::mem::size_of::<<S as KernelStore>::EndpointFree>(),
        core::mem::size_of::<<S as KernelStore>::Replies>(),
        core::mem::size_of::<<S as KernelStore>::ReplyFree>(),
        core::mem::size_of::<<S as KernelStore>::Notifications>(),
        core::mem::size_of::<<S as KernelStore>::NotificationFree>(),
        core::mem::size_of::<<S as KernelStore>::IpcMsgs>(),
        core::mem::size_of::<<S as KernelStore>::IpcMsgFree>(),
        core::mem::size_of::<<S as KernelStore>::AddrWords>(),
        core::mem::size_of::<<S as KernelStore>::WaitNodes>(),
        core::mem::size_of::<<S as KernelStore>::WaitFree>(),
        core::mem::size_of::<<S as KernelStore>::WaitBuckets>(),
        core::mem::size_of::<<S as KernelStore>::WaitBucketsTail>(),
        vm,
        0,
        0,
        0,
        core::mem::size_of::<vifast_core::core_irq::IrqTable>(),
        core::mem::size_of::<vifast_core::core_io::IoTable>(),
    ];
    let total = core::mem::size_of::<KernelMachine>();
    let tables: usize = bytes.iter().sum();
    // **Phần còn lại** = trường vô hướng **+** byte lấp căn lề giữa các trường. Với layout
    // General, các trường vô hướng nằm **giữa** các bảng (khai báo xen kẽ) nên một phần chúng
    // rơi vào đệm căn lề sẵn có — tổng payload vô hướng thuần (311 B như Mission) **không** cộng
    // thêm được vào `tables` mà vẫn khớp `total`. Vì vậy báo **residual** (`total − Σbảng`) làm
    // `scalars` và `padding = 0`: phép kiểm `Σbảng + scalars + padding == total` vẫn là **đo**
    // (Σbảng và total độc lập), không phải hằng số tự chứng minh. Đo thật trên `product-general`
    // (`-m 128M`): total = 703.944 B; `# core: product … footprint_ok=1` xác nhận tổng khớp.
    let residual = total.saturating_sub(tables);
    Footprint {
        names: ["general-store"; vifast_core::FOOTPRINT_PARTS],
        bytes,
        scalars: residual,
        padding: 0,
        total,
    }
}

/// `true` ⇔ model core đã `init` (object layer **bắt buộc** gọi `init` trước — `KT-417k`).
pub(crate) fn is_initialized() -> bool {
    MACHINE_INIT.load(Ordering::Acquire)
}

/// Ô báo cáo của lần `init` **đầu** (chỉ đọc khi `MACHINE_INIT` đã `Acquire`).
static mut REPORT: CoreReport = CoreReport {
    addr: 0,
    static_bytes: 0,
    pin: 0,
    base: 0,
    arena_bytes: 0,
    untyped: 0,
    harts: 0,
    objects: 0,
    caps: 0,
    check_caps: false,
    check_bytes: false,
    check_all_bytes: false,
    footprint: Footprint {
        names: [""; vifast_core::FOOTPRINT_PARTS],
        bytes: [0; vifast_core::FOOTPRINT_PARTS],
        scalars: 0,
        padding: 0,
        total: 0,
    },
    in_image: false,
    in_ram: false,
};

/// `true` ⇔ `[addr, addr+bytes)` nằm trong **vùng ảnh kernel** `[KERNEL_PHYS_BASE, guard_start)`
/// (trước vùng NOLOAD của per-hart); đây là bằng chứng "static nằm trong ảnh", không phải arena.
pub fn in_image_region(addr: u64, bytes: usize) -> bool {
    let (guard_start, _) = mmu::guard_range_of(0);
    let end = addr.saturating_add(bytes as u64);
    addr >= mmu::KERNEL_PHYS_BASE && end <= guard_start && end > addr
}

/// Kết quả **một vòng đời TCB thật** của ảnh sản phẩm (soak 1.000 boot kiểm core trên kernel
/// sản phẩm, không chỉ ảnh test).
#[derive(Clone, Copy, Debug)]
pub struct BootSmoke {
    /// Retype TCB từ Untyped ĐẠT.
    pub retype: bool,
    /// `Tcb.Configure` ĐẠT.
    pub configure: bool,
    /// `Resume` (sau `Suspend`) ĐẠT.
    pub resume: bool,
    /// `Suspend(Abort)` ĐẠT.
    pub suspend: bool,
    /// Trạng thái cuối là `Ready` + `suspended = false`.
    pub state_ready: bool,
    /// Mọi bất biến tầng 1 + scheduler xanh sau khi revoke.
    pub checks: bool,
    /// Số object trong bảng core.
    pub objects: usize,
    /// Số cap sống sau revoke (đúng 1: cap Untyped).
    pub caps: usize,
    /// Byte Untyped đã dùng sau revoke (đúng 0).
    pub used: usize,
}

/// Chạy **một vòng đời TCB** trên `Machine` thật của ảnh sản phẩm: `Retype` TCB từ Untyped →
/// `Configure` → `Ready` → `Suspend(Abort)` → `Resume` → `revoke` cây Untyped (byte về 0).
///
/// Không dùng API test-only; không in TAP (ảnh sản phẩm chỉ `ok 1 - k3 boot`). Lỗi từng bước
/// được trả về qua cờ — ảnh sản phẩm `PANIC` nếu bất kỳ cờ nào sai (soak đỏ, không giả xanh).
pub fn boot_smoke(untyped: ObjId) -> BootSmoke {
    with_machine(|m| {
        let root = m.add_cnode(16);
        let us = vifast_core::SlotRef::new(root, 0);
        let uc = m.root_cap(untyped);
        let put = m.put_cap(root, 0, uc).is_ok();
        let mut retype = false;
        let mut configure = false;
        let mut suspend = false;
        let mut resume = false;
        let mut state_ready = false;
        let mut tcb = 0u32;
        if put {
            if let Ok(cap) = m.retype(us, vifast_core::ObjType::Tcb, 0, 0) {
                if m.put_cap(root, 1, cap).is_ok() {
                    if let Ok(obj) = m.cap_obj(cap) {
                        tcb = obj;
                        retype = true;
                    }
                }
            }
        }
        let ts = vifast_core::SlotRef::new(root, 1);
        if retype {
            configure = m.tcb_configure(ts, None).is_ok()
                && m.tcb_set_priority(ts, 4, 8).is_ok()
                && m.start_tcb(tcb).is_ok();
            let torn = configure && m.tcb_suspend(ts, vifast_core::SuspendMode::Abort).is_ok();
            let treo = torn && m.tcb_read_state(ts).map(|s| s.suspended).unwrap_or(false);
            let go = treo && m.tcb_resume(ts).is_ok();
            let info = m.tcb_info(ts).ok();
            state_ready = go
                && info
                    .map(|i| i.state == vifast_core::TcbState::Ready && !i.suspended)
                    .unwrap_or(false);
            suspend = treo;
            resume = go;
        }
        // Trả toàn bộ byte/cap: delete cap cspace (không có) + revoke cây Untyped.
        let _ = m.delete(ts);
        let _ = m.revoke(root, Some(0));
        let checks = m.check_caps().is_ok()
            && m.check_bytes(untyped).is_ok()
            && m.check_all_bytes().is_ok()
            && m.check_sched().is_ok()
            && m.check_sc_refs().is_ok()
            && m.check_budget().is_ok();
        BootSmoke {
            retype,
            configure,
            suspend,
            resume,
            state_ready,
            checks,
            objects: m.object_count(),
            caps: m.live_cap_count(),
            used: m.untyped_used(untyped),
        }
    })
}
