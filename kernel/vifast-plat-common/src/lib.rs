// SPDX-License-Identifier: MIT OR Apache-2.0
//! `vifast-plat-common` — phần platform **an toàn**, dùng chung cho mọi arch (K3, KT-44).
//!
//! Crate này cố ý **không có `unsafe`** ([`#![forbid(unsafe_code)]`]): mọi thứ chạm asm/MMIO
//! nằm ở crate arch (`kernel/vifast-plat-riscv64`, thuộc danh sách đóng `kernel/vifast-plat-*`
//! của D2-17). Nhờ vậy phần logic ở đây chạy được trên host (unit test / Miri, D2-72 Q12) tách
//! khỏi phần không chạy được trên host.
//!
//! Phạm vi K3 (KT-44) đúng bằng cái vòng trap cần:
//! - [`Platform`]: `put_str`/`halt`/`now_ticks`/`now_ns`/`timebase_hz`/`hart_id` — chữ ký ổn
//!   định, arch tự cài;
//! - [`PanicHandler`]: handler panic **dùng chung** cho ảnh sản phẩm và ảnh ktest (D2-08:
//!   hai ảnh khác nhau nhưng cùng một handler, không chép đôi);
//! - [`PlatformWriter`]: `core::fmt::Write` trên [`Platform::put_str`], để in số không cần `alloc`.
//!
//! KT-45 mở rộng cùng crate: module [`trap`] (trapframe 32 thanh ghi + `sepc/sstatus/scause/stval`,
//! decode **mọi** `scause` 0/2/3/4/5/6/7/8/9/12/13/15/khác ⇒ [`trap::Event::Exception`], chính
//! sách resume/fatal, bộ đếm trap) và ba method mới của [`Platform`]: `set_trap_vector` +
//! `enable_irq`/`disable_irq` (stub ở KT-45; **PLIC thật từ KT-48**).
//!
//! KT-46 mở module [`mmu`]: page table **Sv39 thật** dựng từ arena RAM (không `static`), map
//! 4 KiB / 2 MiB / 1 GiB, walk phần mềm đối chiếu phần cứng, cờ PTE `V/R/W/X/A/D` và `satp` Sv39.
//! Phần asm/CSR/MMIO/`satp` nằm ở arch (`kernel/vifast-plat-riscv64`) theo D2-17.
//!
//! KT-47 mở module [`timer`] (SBI TIME, tick 100 Hz, timebase 10 MHz — D2-72 Q6): hằng số `[TK]`,
//! phân loại tick/deadline **tuyệt đối**, phát hiện mất tick ("trễ > 1 tick"), bộ đếm
//! `ticks/late/max_delta` + bằng chứng `sstatus.SIE`; [`Platform`] thêm `now_ticks`/`now_ns`,
//! `set_timer_deadline`, `enable_timer`/`disable_timer`.
//!
//! KT-48 mở module [`plic`] (PLIC cổ điển — D2-72 Q7/Q8): hình học đăng ký priority/pending/
//! enable/context `0x20_0000 + 0x1000*ctx`, context S-mode `2*hart+1`, phân loại claim
//! (UART / spurious / line lạ), bộ đếm claim/complete + ngắt UART cho TAP "0 IRQ giả"; `trap` thêm
//! mã ngắt external **9** ⇒ `Event::Interrupt { code: 9 }` do `trap_dispatch` đưa vào
//! claim/complete.
//!
//! KT-49 mở module [`smp`]: `MAX_HARTS = 8` `[TK]` (D2-72 Q4), **bố cục NOLOAD theo hart**
//! (`guard | stack | trap stack | syscall stack`, [`smp::HART_STRIDE`], KT-66), [`smp::HartMask`]
//! cho `hart_online` +
//! barrier, và **SBI HSM** (`hart_start`/`hart_get_status` + phân loại trạng thái ⇒ hart ngoài
//! DTB bị từ chối, không panic cả máy). [`timer`]/[`plic`] chuyển bộ đếm từ **một hart toàn cục**
//! (KT-47/KT-48) sang **PerHart** (`TIMER_STATS.get(hart)`/`PLIC_STATS.get(hart)`).
//!
//! KT-50 mở module [`ipi`]: **SBI IPI** (EID `0x735049`), **hộp thư theo hart coalesce theo
//! kind** (`TlbFlush`/`VmKick`/`Wake`) + bộ đếm `sent/coalesced/local/traps/delivered/spurious`,
//! hằng **ACLINT MSWI** (dữ kiện nền tảng + host test; arch **không** map/không đọc — D2-76, dùng
//! `sip.SSIP`) và [`ipi::wait_with_drain`] — vòng chờ **drain
//! trước** mỗi bước, **timeout luôn kết thúc** (bài học D2-68: chờ ack mà không drain ⇒ deadlock).
//! [`trap`] thêm ngắt **mã 1** (`scause = (1<<63)|1`, S-software) ⇒ [`trap::Event::Ipi`] — nhánh
//! **riêng**, không fatal, không nhầm timer (5) hay external (9).
//!
//! KT-51 mở module [`tlb`]: **ASID 8 bit + thế hệ** ([`tlb::AsidAllocator`] — cấp phát free-list,
//! **không tái dùng trong cùng thế hệ**, cạn ⇒ `generation += 1` + báo `rollover` để phát **một**
//! flush toàn bộ), **`FlushScope`** ba dạng `(asid, va)`/`(asid, *)`/`(*, *)` và
//! **`TlbFlushRequest`** cùng slot yêu cầu/hart (hộp thư IPI KT-50 chỉ mang kind). Ack dùng
//! `fetch_max` theo `seq` với bất biến `Ok ⇒ ack_mask == active_on`, **không self-target** (hart
//! gọi ack ngầm — D2-68), hart **ngoài `active_on` không bị chờ**, bộ đếm
//! `sent/received/flushes/acks/timeouts/errors` PerHart.
//!
//! KT-52 mở module `obj` (object layer nội bộ) — **KT-417d đã dời hẳn về `vifast_core::vm`**
//! (cửa sổ hợp nhất 1 cây Cap/MDB, `D2-262`); crate này **không** còn shim `obj`. KT-53 mở module
//! `user` — **ngữ nghĩa**
//! U-mode/syscall: 3 syscall ABI (DebugPutStr 12, DebugHalt 13, Exit 14), 19 mã lỗi, state
//! "TCB-like" tối thiểu, kiểm dải user; phần trapframe/asm/`SUM` ở arch. Không CNode/TCB/IPC
//! (K3b), không procsrv/shell (K3.5) — xem `v2/docs/k3-riscv64.md` §12..§16.
//!
//! **`KT-423i`** (`D2-274` R1 PA (a)) mở [`conchan`] + [`pci_wire`]: codec kênh byte console
//! (24 B/slot trên ring KT-69) và wire PCI ECAM/BAR (config space, mask BAR, capability list,
//! quét bus/device/function) — **không phải** VirtIO, nên dời khỏi crate driver `vifast-virtio`
//! để `KT-423f` xoá được crate đó khỏi `Cargo.toml` của 6 crate kernel. Phần chạm phần cứng
//! (MMIO ECAM/CF8, UART, ring) vẫn nằm ở `vifast-plat-{riscv64,aarch64,x86_64}` / ảnh.
#![no_std]
#![forbid(unsafe_code)]

pub mod bootinfo;
/// **`KT-476c`** — parser thuần `ranges` của node PCI (re-export qua `bootinfo`);
/// **`KT-682`** — thêm [`pci_ranges::validate_mmio64_window`] (chọn/map cửa sổ
/// MMIO64 runtime: tràn/chồng-lấn fail-closed có tên), dùng từ `bootinfo`.
/// **`KT-691`** — thêm [`pci_ranges::validate_mmio64_window_sized`] (cỡ ≥ `min_leaves ×
/// leaf_bytes`, cỡ bội `leaf_bytes`; hằng leaf do arch truyền).
pub mod pci_ranges;
// **`KT-423i`** (`D2-274` R1 PA (a)) — codec kênh byte console 24 B/slot trên ring KT-69. Đây
// **không phải** VirtIO, nên dời từ `vifast-virtio` về crate an toàn dùng chung; phần chạm phần
// cứng (UART RX/TX, ring) vẫn ở `vifast-plat-{riscv64,aarch64,x86_64}` / ảnh.
pub mod conchan;
pub mod fault;
// **KT-418** — ngữ cảnh FPU/SIMD **eager theo TCB**: kiểu vùng lưu 272 B + sổ khe theo TCB
// (thuần an toàn, chạy host). Vùng lưu thật nằm ở crate arch (`.bss`), **ngoài** `TcbCore`.
pub mod fpu;
// **`KT-419d`** (`D2-269` Q4 / `D2-271` mục 4) — codec **thuần** virtio-iommu (head/tail,
// `ATTACH`/`DETACH`/`MAP`/`UNMAP`, fault event `REPORT_FAULT`) + hình virtqueue split. Tên
// `iommu_wire` **không** khớp `virtio_*` của ratchet B1.1; crate này `#![forbid(unsafe_code)]`
// nên codec chạy test host, còn MMIO nằm ở `vifast-plat-{riscv64,aarch64,x86_64}/src/iommu.rs`.
pub mod iommu_wire;
pub mod ipi;
// **KT-411** — khoá MCS bọc lưu/tắt ngắt: **một** bản dùng chung 3 arch (nợ `KT-409b`,
// trước đây 3 bản 408/395/367 LOC). Phần arch chỉ còn `IrqState` + `impl IrqSave`.
pub mod irq_lock;
// **`KT-423i`** (`D2-274` R1 PA (a)) — wire PCI ECAM/BAR tối giản (config space, mask BAR,
// capability list, quét bus/device/function, `discover`/`probe_assigned`) — chép nguyên logic
// kernel đang dùng từ `vifast-virtio::{pci,pcibus}` để `KT-423f` xoá được crate driver khỏi
// kernel. Phần MMIO ECAM/CF8 vẫn ở `vifast-plat-*/src/pci.rs`.
pub mod pci_wire;
pub mod resources;
// **`KT-424`** (`D2-274` R4) — **bảng tên → ô cspace** dùng chung kernel ↔ U-mode: **một** nguồn
// thay cho 12 hằng endpoint legacy chép tay (`proc_abi.rs` + bản sao mỗi chương trình). Kernel
// đọc qua `vifast_plat_common::ns_layout` (cả 3 arch); chương trình U-mode `#[path]`-include
// đúng tệp này (chúng là ELF `no_std` biên dịch bằng `$RUSTC`, không phải crate cargo).
pub mod ns_layout;
pub mod smp;
pub mod untyped_store;

use core::fmt::{self, Write};
use core::panic::PanicInfo;

/// Nền tảng tối thiểu mà kernel cần từ arch (K3).
///
/// `halt` trả `!` vì OpenSBI SRST không quay lại. KT-47: `now_ticks` là `rdtime` (timebase
/// [`Self::timebase_hz`]); `set_timer_deadline`/`enable_timer`/`disable_timer` là SBI TIME +
/// `sie.STIE`/`sstatus.SIE` (D2-72 Q6). Ngữ nghĩa tick/deadline ở module [`timer`] — phần arch chỉ
/// là asm/CSR/SBI.
pub trait Platform {
    /// In một chuỗi ra console debug (`DebugPutStr` dùng lại ở K3).
    fn put_str(&self, s: &str);

    /// Dừng máy. `code` chỉ để phân loại trong log: SBI SRST không mang mã thoát; runner phân
    /// biệt đường sạch/đường panic bằng marker TAP và dòng `PANIC`.
    fn halt(&self, code: usize) -> !;

    /// Đọc đồng hồ monotonic thô (`rdtime`), đơn vị là tick timebase của [`Self::timebase_hz`].
    fn now_ticks(&self) -> u64;

    /// Đọc đồng hồ monotonic theo **ns** — quy đổi từ [`Self::now_ticks`] bằng
    /// [`timer::ticks_to_ns`] (10 MHz ⇒ chính xác tuyệt đối).
    fn now_ns(&self) -> u64 {
        // **KT-409b**: quy đổi tại chỗ từ [`Self::timebase_hz`] — trước đây gọi
        // `timer::ticks_to_ns` (module timer đã dời sang `vifast-plat-riscv64`), nên
        // `plat-common` không còn phụ thuộc module timer mà vẫn giữ nguyên ngữ nghĩa.
        let hz = self.timebase_hz();
        if hz == 0 {
            return 0;
        }
        ((self.now_ticks() as u128 * 1_000_000_000u128) / hz as u128) as u64
    }

    /// Tần số **timebase** (tick/giây): QEMU `virt` = 10 MHz (D2-72 Q6). Tick kernel là
    /// [`timer::TICK_HZ`] = 100 Hz, **khác** tần số này.
    fn timebase_hz(&self) -> u64;

    /// Hart đang chạy (Boot HART id OpenSBI truyền ở `a0`).
    fn hart_id(&self) -> usize;

    /// Cài vector trap **direct mode** (`stvec.MODE = 0`), địa chỉ phải 4-byte aligned.
    ///
    /// KT-45 dùng **một** vector duy nhất: asm lưu trapframe rồi gọi handler chung; không vectored,
    /// không bảng vector theo mã `scause` (K3-PLAN §4.1 KT-45).
    fn set_trap_vector(&self, vector: usize);

    /// Bật một dòng IRQ trên **PLIC** (KT-48): set bit enable của context S-mode `2*hart+1` cho
    /// `irq`, đọc lại bit để trả kết quả **thật**.
    ///
    /// Đây chỉ là cổng **nguồn** của PLIC; cổng CPU (`sie.SEIE` + `sstatus.SIE`) do arch bật/tắt
    /// riêng (`vifast-plat-riscv64::plic::enable_external`, đối xứng `timer::enable_timer`).
    /// Priority/threshold do `plic::init` đặt trước (PLIC chỉ forward nguồn priority > threshold).
    fn enable_irq(&self, irq: u32) -> bool;

    /// Tắt một dòng IRQ trên **PLIC** (KT-48): clear bit enable + đọc lại; `true` ⇔ bit đã về 0.
    fn disable_irq(&self, irq: u32) -> bool;

    /// Đặt **deadline tuyệt đối** cho ngắt timer kế (đơn vị timebase) — SBI TIME EID
    /// `0x54494D45`, FID 0 (`sbi_set_timer`), D2-72 Q6.
    ///
    /// Deadline ở **tương lai** đồng thời xoá ngắt timer đang chờ; `u64::MAX` = tắt hữu hiệu
    /// (dùng trước khi `disable_timer` hoặc khi kết thúc test).
    fn set_timer_deadline(&self, deadline: u64);

    /// Bật ngắt timer: `sie.STIE = 1` **rồi** `sstatus.SIE = 1` (nguồn trước, cổng sau).
    ///
    /// Trả `true` ⇔ đọc lại thấy **cả hai** bit đã bật. KT-47 (P2a): đây là chỗ **duy nhất** bật
    /// `sstatus.SIE`; `trap_entry`/handler **không** ghi `sstatus` — vào trap hardware xoá SIE,
    /// `sret` khôi phục SIE từ SPIE (không có trap lồng trong handler).
    fn enable_timer(&self) -> bool;

    /// Tắt ngắt timer: `sstatus.SIE = 0` **rồi** `sie.STIE = 0` (đảo thứ tự của [`Self::enable_timer`]).
    fn disable_timer(&self);
}

/// Triển khai [`Platform`] cho tham chiếu — để `PanicHandler::new(&plat)` dùng được mà không
/// phải `Copy` nền tảng; không thêm `unsafe`, không thêm trạng thái.
impl<P: Platform + ?Sized> Platform for &P {
    fn put_str(&self, s: &str) {
        (**self).put_str(s);
    }

    fn halt(&self, code: usize) -> ! {
        (**self).halt(code)
    }

    fn now_ticks(&self) -> u64 {
        (**self).now_ticks()
    }

    fn now_ns(&self) -> u64 {
        (**self).now_ns()
    }

    fn timebase_hz(&self) -> u64 {
        (**self).timebase_hz()
    }

    fn hart_id(&self) -> usize {
        (**self).hart_id()
    }

    fn set_trap_vector(&self, vector: usize) {
        (**self).set_trap_vector(vector);
    }

    fn enable_irq(&self, irq: u32) -> bool {
        (**self).enable_irq(irq)
    }

    fn disable_irq(&self, irq: u32) -> bool {
        (**self).disable_irq(irq)
    }

    fn set_timer_deadline(&self, deadline: u64) {
        (**self).set_timer_deadline(deadline);
    }

    fn enable_timer(&self) -> bool {
        (**self).enable_timer()
    }

    fn disable_timer(&self) {
        (**self).disable_timer();
    }
}

/// `core::fmt::Write` ghi thẳng qua [`Platform::put_str`] — không cấp phát, không `unsafe`.
///
/// Dùng để in số (hart id, tick, mã lỗi) mà không cần `alloc`:
/// `let mut w = PlatformWriter(&plat); let _ = write!(w, "hart={}", plat.hart_id());`
pub struct PlatformWriter<'a, P: Platform + ?Sized>(pub &'a P);

impl<P: Platform + ?Sized> fmt::Write for PlatformWriter<'_, P> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        self.0.put_str(s);
        Ok(())
    }
}

/// Vị trí panic đã tách khỏi [`PanicInfo`] — cho phép test host gọi đúng một đường in.
pub type PanicLocation = (&'static str, u32, u32);

/// Handler panic **dùng chung** cho mọi ảnh (sản phẩm + ktest), xem D2-08.
///
/// Mỗi ảnh giữ **một** `static` của kiểu này rồi cài `#[panic_handler]` một dòng:
///
/// ```ignore
/// static PANIC: PanicHandler<Riscv64Virt> = PanicHandler::new(Riscv64Virt);
///
/// #[panic_handler]
/// fn panic(info: &core::panic::PanicInfo<'_>) -> ! {
///     PANIC.handle(info)
/// }
/// ```
///
/// Không có `static mut`/`unsafe`: nền tảng được truyền vào lúc khởi tạo trong `const`, không
/// cần trạng thái toàn cục ghi được.
pub struct PanicHandler<P: Platform> {
    platform: P,
}

impl<P: Platform> PanicHandler<P> {
    /// Tạo handler từ một nền tảng đã biết; `const fn` nên đặt được trong `static`.
    pub const fn new(platform: P) -> Self {
        Self { platform }
    }

    /// In `PANIC` + vị trí + thông điệp rồi [`Platform::halt`]`(1)`.
    ///
    /// Dòng `PANIC` không bao giờ là `ok` trong TAP, nên runner coi lần boot đó là đỏ.
    pub fn handle(&self, info: &PanicInfo<'_>) -> ! {
        let location = info.location().map(|l| (l.file(), l.line(), l.column()));
        let message = info.message();
        self.handle_with(location, format_args!("{message}"))
    }

    /// Nhân của [`Self::handle`] không cần [`PanicInfo`] — host test không dựng được `PanicInfo`
    /// trên stable, nên đây là đường test được (cùng một chuỗi in, cùng `halt(1)`).
    pub fn handle_with(&self, location: Option<PanicLocation>, message: fmt::Arguments<'_>) -> ! {
        self.platform.put_str("PANIC");
        if let Some((file, line, column)) = location {
            let mut w = PlatformWriter(&self.platform);
            let _ = write!(w, " at {file}:{line}:{column}");
        }
        let mut w = PlatformWriter(&self.platform);
        let _ = write!(w, "\nPANIC: {message}\n");
        self.platform.halt(1)
    }
}
