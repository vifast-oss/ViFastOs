// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-451`** (`D2-314` Đợt 3, đóng nợ **`F4` PA (a)** của `D2-275` §2) — **năm pha** cho
//! **toàn bộ** hook [`IommuOps`] trên đường syscall U-mode:
//! `prepare → unlock → hook → lock → commit`.
//!
//! # Vì sao phải tách (nợ `F4`, `review-w8i`)
//!
//! `vifast_core::invoke_io` gọi năm hook của nền tảng (`map`/`unmap`/`attach`/`detach`/`flush`)
//! **ngay trong** lượt invocation. Trên đường sản phẩm, `abi::dispatch` chạy **trong**
//! `core_bridge::with_machine` (`src/user.rs`), nên hook rơi vào **vùng găng** `Machine` — ngắt
//! S-mode tắt, BKL bị giữ. Glue `virtio-iommu` poll `used` tới **200 ms** trong khoá; trên QEMU
//! nhiều hart đó là stall/self-deadlock tiềm ẩn (rig `ktest-iommu` gọi hook **ngoài** khoá nên
//! lỗi bị che). `KT-419g` chốt PA (b) = `compile_error!` cho tổ hợp `user + iommu`; `KT-451` là
//! vòng mở lại theo **PA (a)**: tách pha ở **nền tảng** rồi gỡ `compile_error!`.
//!
//! # Bốn syscall `IOSpace.*` / `Frame.*Io` — tách pha thật
//!
//! | Pha | Khoá | Việc |
//! |---|---|---|
//! | **prepare** | `with_machine` **ngắn** | đọc cap/quyền rồi gọi **chính** `Machine::io_{map,unmap}_prepare` / `io_attach_domain` / `io_flush_prepare` dựng **kế hoạch** — 0 thay đổi trạng thái (`KT-419b` đã tách `prepare`/`commit` sẵn cho đúng mục đích này) |
//! | **unlock** | — | guard rơi: BKL + ngắt về trạng thái trước |
//! | **hook** | **không** BKL (chỉ `HOOK_LOCK` lá) | gọi driver qua [`crate::iommu::backend`] — MMIO/poll 200 ms **ngoài** vùng găng |
//! | **lock** | `with_machine` **ngắn** | **kiểm lại**: `prepare` lần hai phải ra **đúng** kế hoạch cũ rồi mới `io_*_commit` / `io_attach` |
//! | **commit lỗi / đối tượng đổi** | **không** BKL | **rollback hook** (`unmap`↔`map`, `detach`) — không PTE mồ côi, không bảng core trỏ PTE đã gỡ |
//!
//! Không chép trạng thái: `IoTable`/domain/`n_maps` vẫn **chỉ** core sở hữu (`D2-83`); nền tảng
//! chỉ giữ **kế hoạch `Copy`** (`IoMapPlan`/`IoUnmapPlan`) giữa hai lượt khoá. Bốn phép kiểm biên
//! mà `invoke_io` làm **ngoài** `prepare` (arity, `RIGHT_WRITE` của cap được gọi, CPTR `IOSpace`
//! phụ, `bdf` nén/`0xffff`) được lặp lại **nguyên văn** ở [`prepare_call`] vì `invoke_io` là
//! `pub(crate)` và tệp này **không** sửa crate core. Tập `errors` của từng chữ ký cũng là bản
//! sao của `invoke_io` ([`MAPIO_ERRORS`]…): mã ngoài tập ⇒ `NotSupported` 18 (fail-closed, không
//! để U-mode nhận mã ngoài hợp đồng `spec/abi.toml`).
//!
//! # Sáu móc revoke — hook chạy ngoài khoá bằng **sink hoãn**
//!
//! Teardown (`revoke_vm_tree` / `revoke_children` / `vm_reset_untyped` / `vm_free_frame` /
//! `delete`) **không** đi qua `SyscallEnv`: core lấy hook qua `ArchVmOps::iommu()`. Trong lúc một
//! syscall U-mode đang chạy, [`teardown_sink`] trả **sink ghi nhận** thay vì backend thật: hook
//! `unmap`/`detach` chỉ **xếp** `(kind, domain, a, b)` vào [`DeferredQueue`] rồi trả `Ok`, nên
//! core chạy trọn phần bookkeeping **mà không chạm MMIO trong khoá**. Ngay sau khi guard rơi,
//! [`dispatch_with_teardown`] gọi [`drain_deferred`] — **mọi** hook phần cứng chạy **ngoài** BKL,
//! đúng thứ tự kế hoạch core thu (`unmap` từng PTE theo **đúng `size_bits`** → `detach` từng
//! domain).
//!
//! Cửa sổ ấy là [`with_teardown_window`] (một hàm, dùng cho **mọi** syscall trên đường U-mode
//! trong `src/user.rs`): bật sink → chạy `abi::dispatch` trong `with_machine` → tắt sink → drain
//! **sau** khi guard rơi. Bằng chứng runtime của nhánh này là TAP 4 của ảnh `ktest-iommu-user`
//! (`iommu u revoke hooks`: `teardown_unmaps≥1 detach=1`, driver rời `attached`).
//!
//! **Fail-closed của teardown**: drain lỗi (driver `NotSupported`/timeout, hàng đợi tràn) ⇒
//! `PANIC` có chẩn đoán + `debug_halt(1)` — **không** chạy tiếp ở trạng thái "bảng core đã xoá mà
//! PTE phần cứng còn" (PA có thể được cấp lại cho chủ khác khi DMA còn hiệu lực). Đây là lựa
//! chọn có ghi sổ: core đã xoá bảng trước khi sink trả về nên **không thể** "giữ bảng" như nhánh
//! hook-đồng-bộ của `Machine`; dừng máy là hành vi fail-closed duy nhất còn đúng.
//!
//! # Giới hạn đã biết (ghi trong báo cáo `KT-451`)
//!
//! * **Cửa sổ** giữa lúc guard rơi và lúc drain xong: một hart khác có thể vào `with_machine`
//!   trong vài chục lệnh đó. Ảnh kiểm chạy `-smp 1`; đóng hẳn cần API `Machine::revoke` nhận
//!   `arch` **đồng bộ** (việc của vòng sửa core — tệp này **không** chạm core).
//! * `USER_TASK::record_return` là `pub(crate)` nên bốn lời gọi IO **không** ghi `a0/a1` vào
//!   façade; `record_sys` của trap handler **có** ghi (dòng `# sys: nr=0 …` là bằng chứng) và
//!   ring trace `TraceKind::Syscall` **có** một bản ghi/lời gọi (`D2-09`).
//! * `tcb_defer_safe_point` (hoãn `Tcb.Suspend(Defer)`) là `pub(crate)` ⇒ bốn lời gọi IO không
//!   tiêu điểm an toàn; không đường nào của ảnh này gọi `Suspend`.
//!
//! # Khoá và thứ tự (không nghịch đảo)
//!
//! `HOOK_LOCK`/`DEFERRED_LOCK` là **khoá lá** của nền tảng (cùng lớp `LOCKED` của
//! `core_bridge`): không đường nào lấy BKL **trong** guard của chúng — `prepare`/`commit` chỉ giữ
//! BKL, hook/drain chỉ giữ khoá lá. `iommu::backend()` là **một** `Scratch` (bất biến "một hart
//! tuần tự"); trước `KT-451` tính tuần tự ấy đến từ BKL (hook nằm trong khoá), nay `HOOK_LOCK`
//! bảo đảm **một** `&mut dyn IommuOps` sống tại một thời điểm. Không `unsafe` mới: `IrqMcsLock`
//! và `Scratch` là API an toàn có sẵn của crate `vifast-plat-*` (`D2-17`).

use core::fmt::Write;
use core::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use vifast_core::core_io::{IoFlushPlan, IoMapPlan, IoUnmapPlan, IommuOps, IO_BDF_NONE};
use vifast_core::invoke::{FRAME_MAPIO, FRAME_UNMAPIO, IOSPACE_ATTACH, IOSPACE_FLUSH};
use vifast_core::ipc::MessageInfo;
use vifast_core::observer::CoreObserver;
use vifast_core::spec::{RIGHT_WRITE, SYS_CALL};
use vifast_core::store::KernelStore;
use vifast_core::trace::TraceKind;
use vifast_core::{CapInfo, KError, Machine, ObjId, ObjType};
use vifast_plat_common::PlatformWriter;
use vifast_plat_riscv64_logic::user::{SyscallAction, UserTask};

use crate::core_bridge::with_machine;
use crate::iommu;
use crate::irq_lock::IrqMcsLock;
use crate::static_slot::Scratch;
use crate::Riscv64Virt;

// ---------------------------------------------------------------------------------------------
// Tập `errors` **chính xác** của bốn chữ ký (`D2-274` Q1) — **bản sao** của `invoke_io` (core
// `pub(crate)`, tệp này không sửa core). Mã ngoài tập ⇒ `NotSupported` 18; cùng luật `io_abi_code`
// của core, không để U-mode nhận mã ngoài `spec/abi.toml`.
// ---------------------------------------------------------------------------------------------

/// `errors` của `Frame.MapIo`.
const MAPIO_ERRORS: [KError; 9] = [
    KError::InvalidCapability,
    KError::WrongObjectType,
    KError::InsufficientRights,
    KError::Alignment,
    KError::InvalidArgument,
    KError::NotEnoughMemory,
    KError::AlreadyMapped,
    KError::Busy,
    KError::NotSupported,
];
/// `errors` của `Frame.UnmapIo` (`Invariant`: **không** có `InvalidArgument`/`NotEnoughMemory`).
const UNMAPIO_ERRORS: [KError; 6] = [
    KError::InvalidCapability,
    KError::WrongObjectType,
    KError::InsufficientRights,
    KError::Alignment,
    KError::NotMapped,
    KError::NotSupported,
];
/// `errors` của `IOSpace.Attach`.
const ATTACH_ERRORS: [KError; 7] = [
    KError::InvalidCapability,
    KError::WrongObjectType,
    KError::InsufficientRights,
    KError::InvalidArgument,
    KError::Busy,
    KError::NotEnoughMemory,
    KError::NotSupported,
];
/// `errors` của `IOSpace.Flush`.
const FLUSH_ERRORS: [KError; 6] = [
    KError::InvalidCapability,
    KError::WrongObjectType,
    KError::InsufficientRights,
    KError::Alignment,
    KError::InvalidArgument,
    KError::NotSupported,
];

/// **Chiếu** mã lỗi về tập `errors` của chữ ký (cùng luật `io_abi_code` của core).
fn project(code: u64, allowed: &[KError]) -> u64 {
    let mut i = 0usize;
    while i < allowed.len() {
        if u64::from(allowed[i].id()) == code {
            return code;
        }
        i += 1;
    }
    u64::from(KError::NotSupported.id())
}

/// Chiếu [`KError`] nội bộ qua [`project`].
fn project_kerror(e: KError, allowed: &[KError]) -> u64 {
    project(u64::from(e.id()), allowed)
}

// ---------------------------------------------------------------------------------------------
// Khoá lá của nền tảng
// ---------------------------------------------------------------------------------------------

/// Khoá **lá** bọc **một** lượt gọi driver: `iommu::backend()` là `Scratch` "một hart tuần tự";
/// trước `KT-451` tính tuần tự đến từ BKL (hook nằm trong khoá), nay hook nằm **ngoài** BKL nên
/// cần khoá riêng. Không bao giờ lấy BKL trong guard.
static HOOK_LOCK: IrqMcsLock<()> = IrqMcsLock::new(());

/// Chạy `f` với backend **thật**, **không** giữ BKL — đúng một lượt hook của pha 3.
///
/// # `satp` phải là **kernel root**
///
/// Trong lượt syscall U-mode, `satp` đang trỏ **root user** (`KT-53`/`D2-83`): root ấy chỉ chép
/// nửa thấp của root kernel và **cắt** cửa sổ PCI MMIO (`0x4000_0000` — trùng dải VA user) nên
/// driver `virtio-iommu` không chạm được BAR của nó ở đó. `prepare`/`commit` không cần MMIO (core
/// không chạm thiết bị, `D2-83`), còn **hook** thì cần: [`KernelRootArchVm::run_on_kernel_root`]
/// chuyển `satp` về kernel root, chạy hook, rồi khôi phục **đúng** `satp` đã chụp (root user).
/// Đây cũng là lý do pha hook phải **ngoài** `with_machine`: MMU/`satp` là trạng thái của arch,
/// không phải của `Machine`.
fn with_hook<R>(f: impl FnOnce(&mut dyn IommuOps) -> R) -> R {
    let _guard = HOOK_LOCK.lock_irqsave();
    if !crate::mmu::mmu_enabled() {
        // Chưa bật MMU (khởi động sớm/host): không có root nào để đổi — địa chỉ là danh tính.
        return f(iommu::backend());
    }
    let arch = crate::arch_vm::KernelRootArchVm::new();
    match arch.run_on_kernel_root(|| f(iommu::backend())) {
        Some(out) => out,
        None => fail_stop(
            "khong chuyen duoc root kernel cho hook",
            u64::from(KError::NotSupported.id()),
        ),
    }
}

// ---------------------------------------------------------------------------------------------
// **Sáu móc revoke** — sink hoãn (xem đầu tệp)
// ---------------------------------------------------------------------------------------------

/// Số hook teardown tối đa của **một** lượt: `MAX_IO_MAPPINGS` (32) lượt `unmap` +
/// `MAX_IO_SPACES` (4) lượt `detach` + 4 dự phòng (không nới hằng nào của core).
const DEFERRED_CAP: usize = 40;

/// Loại hook teardown được hoãn: `unmap(domain, iova, size_bits)`.
const OP_UNMAP: u64 = 1;
/// Loại hook teardown được hoãn: `detach(domain, bdf)`.
const OP_DETACH: u64 = 2;

/// Một hook teardown đã ghi nhận — `Copy`, 4 word số (không cấp phát).
#[derive(Clone, Copy, PartialEq, Eq)]
struct DeferredOp {
    /// [`OP_UNMAP`] hoặc [`OP_DETACH`].
    kind: u64,
    /// Domain của `IOSpace`.
    domain: u32,
    /// `iova` (`unmap`) hoặc `bdf` (`detach`).
    a: u64,
    /// `size_bits` (`unmap`); `0` cho `detach`.
    b: u64,
}

impl DeferredOp {
    /// Ô rỗng — dùng cho `[DeferredOp::EMPTY; DEFERRED_CAP]`.
    const EMPTY: Self = Self {
        kind: 0,
        domain: 0,
        a: 0,
        b: 0,
    };

    /// `true` ⇔ ô có hook thật.
    const fn alive(self) -> bool {
        self.kind != 0
    }
}

/// Hàng đợi hook teardown — **static** (`.bss`), thao tác dưới [`DEFERRED_LOCK`] nên chỉ cần
/// `AtomicU64`/`AtomicUsize` (**0 `unsafe` mới**, không `static mut`).
pub(crate) struct DeferredQueue {
    /// Số ô đang dùng.
    len: AtomicUsize,
    /// Số lượt ghi bị **từ chối** vì đầy — khác 0 ⇒ drain fail-closed.
    overflow: AtomicUsize,
    /// Ô `[kind, domain, a, b]` của từng hook.
    words: [[AtomicU64; 4]; DEFERRED_CAP],
}

impl DeferredQueue {
    /// Bảng rỗng dựng bằng `const {}` (không cần `Copy` cho `AtomicU64`).
    const fn new() -> Self {
        Self {
            len: AtomicUsize::new(0),
            overflow: AtomicUsize::new(0),
            words: [const {
                [
                    AtomicU64::new(0),
                    AtomicU64::new(0),
                    AtomicU64::new(0),
                    AtomicU64::new(0),
                ]
            }; DEFERRED_CAP],
        }
    }

    /// Ghi **một** hook vào hàng đợi; `false` ⇔ hàng đợi đầy (đếm `overflow`).
    fn push(&self, op: DeferredOp) -> bool {
        let n = self.len.load(Ordering::Relaxed);
        if n >= DEFERRED_CAP {
            self.overflow.fetch_add(1, Ordering::Relaxed);
            return false;
        }
        let cell = &self.words[n];
        cell[0].store(op.kind, Ordering::Relaxed);
        cell[1].store(u64::from(op.domain), Ordering::Relaxed);
        cell[2].store(op.a, Ordering::Relaxed);
        cell[3].store(op.b, Ordering::Relaxed);
        // Ghi `len` **sau** nội dung ô. Mọi thao tác đều dưới [`DEFERRED_LOCK`] nên đây là
        // thứ tự phòng thủ (người đọc duy nhất cũng phải giữ khoá).
        self.len.store(n + 1, Ordering::Release);
        true
    }

    /// Lấy + **xoá** toàn bộ hàng đợi vào `out`; trả số hook đã lấy.
    fn take(&self, out: &mut [DeferredOp; DEFERRED_CAP]) -> usize {
        let n = self.len.swap(0, Ordering::AcqRel).min(DEFERRED_CAP);
        let mut i = 0usize;
        while i < n {
            let cell = &self.words[i];
            out[i] = DeferredOp {
                kind: cell[0].load(Ordering::Relaxed),
                domain: cell[1].load(Ordering::Relaxed) as u32,
                a: cell[2].load(Ordering::Relaxed),
                b: cell[3].load(Ordering::Relaxed),
            };
            i += 1;
        }
        n
    }

    /// Số hook đã bị **bỏ** vì tràn (kỳ vọng `0`).
    fn overflowed(&self) -> usize {
        self.overflow.load(Ordering::Relaxed)
    }
}

/// Hàng đợi teardown của ảnh — [`Scratch`] (API an toàn của `crate::static_slot`; `unsafe` nằm
/// trong `vifast-plat-*` đã đóng theo `D2-17`) theo bất biến "một hart tuần tự".
static DEFERRED: Scratch<DeferredQueue> = Scratch::new(DeferredQueue::new());

/// Khoá **lá** bảo vệ hàng đợi: ghi (trong vùng găng core) ↔ rút (ngoài vùng găng).
static DEFERRED_LOCK: IrqMcsLock<()> = IrqMcsLock::new(());

/// `true` ⇔ đang trong lượt syscall U-mode ⇒ `ArchVmOps::iommu()` trả **sink hoãn**.
static ARMED: AtomicBool = AtomicBool::new(false);

impl IommuOps for DeferredQueue {
    /// **Không** được xảy ra: `Frame.MapIo` đi qua [`try_dispatch`] (hook ở pha 3, không qua
    /// sink). Trả `NotSupported` 18 fail-closed thay vì `Ok` giả.
    fn map(
        &mut self,
        _domain: u32,
        _iova: u64,
        _pa: u64,
        _size_bits: u8,
        _flags: u8,
    ) -> Result<(), u64> {
        Err(u64::from(KError::NotSupported.id()))
    }

    /// Móc teardown #1..#6 — ghi nhận `unmap(domain, iova, size_bits)`, core thấy `Ok`.
    fn unmap(&mut self, domain: u32, iova: u64, size_bits: u8) -> Result<(), u64> {
        let op = DeferredOp {
            kind: OP_UNMAP,
            domain,
            a: iova,
            b: u64::from(size_bits),
        };
        if self.push(op) {
            Ok(())
        } else {
            Err(u64::from(KError::NotSupported.id()))
        }
    }

    /// **Không** được xảy ra (xem [`Self::map`]).
    fn attach(&mut self, _domain: u32, _bdf: u16) -> Result<(), u64> {
        Err(u64::from(KError::NotSupported.id()))
    }

    /// Móc teardown #1..#6 — ghi nhận `detach(domain, bdf)`, core thấy `Ok`.
    fn detach(&mut self, domain: u32, bdf: u16) -> Result<(), u64> {
        let op = DeferredOp {
            kind: OP_DETACH,
            domain,
            a: u64::from(bdf),
            b: 0,
        };
        if self.push(op) {
            Ok(())
        } else {
            Err(u64::from(KError::NotSupported.id()))
        }
    }

    /// **Không** được xảy ra (teardown không xả IOTLB; `IOSpace.Flush` đi qua [`try_dispatch`]).
    fn flush(&mut self, _domain: u32, _iova: u64, _len: u64) -> Result<(), u64> {
        Err(u64::from(KError::NotSupported.id()))
    }
}

/// Cửa `ArchVmOps::iommu()` của ảnh `user + iommu`.
///
/// * **armed** (đang dispatch syscall U-mode) ⇒ [`DeferredQueue`] — hook teardown chỉ ghi nhận,
///   phần cứng chạy ở [`drain_deferred`] **sau** khi BKL rơi;
/// * **không armed** (rig/boot dựng đối tượng) ⇒ backend thật — hành vi **y như** trước `KT-451`,
///   đường dựng ảnh không phải drain.
pub(crate) fn armed() -> bool {
    ARMED.load(Ordering::Acquire)
}

/// `&mut` của **sink hoãn** khi đang `armed` — kiểu **cụ thể** (không phải `dyn`) để cửa
/// `ArchVmOps::iommu()` unsize được thành `&mut dyn IommuOps` với lifetime của `&mut self`.
pub(crate) fn deferred() -> &'static mut DeferredQueue {
    DEFERRED.borrow_mut()
}

/// Bật/tắt chế độ hoãn hook teardown (một lượt syscall U-mode).
pub(crate) fn arm(on: bool) {
    ARMED.store(on, Ordering::Release);
}

/// **Cửa sổ một lượt syscall U-mode**: bật sink hoãn → chạy `f` (tự gọi `with_machine`) → tắt sink
/// → **drain** ngay khi BKL đã rơi. Nhờ vậy **sáu móc teardown** (`revoke`/`delete`/`vm_free_frame`)
/// cũng có hook phần cứng chạy **ngoài** vùng găng, đúng hợp đồng `D2-238`/`D2-275`.
///
/// `f` **phải** trả về sau khi guard `Machine` rơi (mọi caller trong repo truyền một
/// `core_bridge::with_machine(…)`) — nếu không, `drain` sẽ chạm driver trong khoá.
pub fn with_teardown_window<R>(f: impl FnOnce() -> R) -> R {
    arm(true);
    let out = f();
    arm(false);
    drain_deferred();
    out
}

/// Dừng máy **có chẩn đoán** khi teardown không thi hành được ngoài khoá (fail-closed).
fn fail_stop(what: &str, code: u64) -> ! {
    let mut w = PlatformWriter(&Riscv64Virt);
    let _ = writeln!(
        w,
        "# iommu teardown: {what} code={code} — fail-closed (halt, khong chay tiep khi PTE con song)"
    );
    crate::debug_halt(1)
}

/// Thi hành **mọi** hook teardown đã hoãn — **ngoài** BKL, ngay sau khi guard rơi.
///
/// Giữ nguyên thứ tự core thu kế hoạch (`IoTeardownPlan`: `unmap` mọi PTE **trước** `detach`
/// của domain) nên bảng core và phần cứng không bao giờ lệch theo chiều nguy hiểm. Lỗi ⇒
/// [`fail_stop`] (xem đầu tệp).
pub(crate) fn drain_deferred() {
    let mut ops = [DeferredOp::EMPTY; DEFERRED_CAP];
    let (n, overflow) = {
        let _guard = DEFERRED_LOCK.lock_irqsave();
        let queue = DEFERRED.borrow_mut();
        (queue.take(&mut ops), queue.overflowed())
    };
    if overflow != 0 {
        // Tràn hàng đợi ⇒ có PTE chưa được gỡ trong khi core đã xoá bảng ⇒ không chạy tiếp.
        fail_stop(
            "hang doi teardown tran",
            u64::from(KError::NotSupported.id()),
        );
    }
    let mut i = 0usize;
    while i < n {
        let op = ops[i];
        if op.alive() {
            let result = if op.kind == OP_UNMAP {
                with_hook(|b| b.unmap(op.domain, op.a, op.b as u8))
            } else {
                with_hook(|b| b.detach(op.domain, op.a as u16))
            };
            if let Err(code) = result {
                fail_stop("hook teardown loi", code);
            }
        }
        i += 1;
    }
}

/// Các lời gọi `Call` **không phải** bốn lời gọi IO chạy `abi::dispatch` **nguyên văn** trong
/// `user.rs`; `user.rs` bật [`arm`] trước và [`drain_deferred`] **ngay sau** khi guard của BKL
/// rơi — nhờ vậy sáu móc teardown cũng có hook phần cứng **ngoài** vùng găng.

// ---------------------------------------------------------------------------------------------
// Bốn syscall — prepare / hook / commit
// ---------------------------------------------------------------------------------------------

/// Kế hoạch của một lời gọi IO **đã prepare** (mọi trường `Copy`; không giữ `&Machine`).
#[derive(Clone, Copy)]
enum IoCall {
    /// `Frame.MapIo` — `plan` + danh tính để **kiểm lại** ở pha commit.
    Map {
        /// Kế hoạch core cấp ở pha prepare.
        plan: IoMapPlan,
        /// Object `Frame` (cap được gọi).
        frame: ObjId,
        /// Object `IOSpace` (MR0).
        space: ObjId,
        /// `flags` thô của `MR2` (kiểm lại bằng cùng tham số).
        flags_raw: u64,
    },
    /// `Frame.UnmapIo`.
    Unmap {
        /// Kế hoạch core cấp ở pha prepare.
        plan: IoUnmapPlan,
        /// Object `Frame` (cap được gọi).
        frame: ObjId,
        /// Object `IOSpace` (MR0).
        space: ObjId,
    },
    /// `IOSpace.Attach` — `domain` đã cấp (core cấp tất định = chỉ số slot).
    Attach {
        /// Object `IOSpace` (cap được gọi).
        space: ObjId,
        /// `domain` sẽ cấp (`io_attach_domain`).
        domain: u32,
        /// BDF nén `u16` của endpoint.
        bdf: u16,
    },
    /// `IOSpace.Flush` — `None` ⇔ space chưa `Attach` (no-op, không hook).
    Flush {
        /// Kế hoạch xả IOTLB (toàn domain hoặc một dải).
        plan: Option<IoFlushPlan>,
    },
}

/// Kết quả pha **prepare**.
enum Prepared {
    /// Không phải bốn lời gọi IO của tệp này ⇒ để `abi::dispatch` chạy nguyên vẹn.
    NotMine,
    /// Lỗi **trước** hook (0 thay đổi trạng thái) — mã **ABI** đã chiếu.
    Err(u64),
    /// Kế hoạch sẵn sàng cho pha hook.
    Ready(IoCall),
}

/// CSpace của `tcb` (`None` ⇔ TCB chưa cấu hình cspace).
fn cspace_of<S: KernelStore, O: CoreObserver>(m: &Machine<S, O>, tcb: ObjId) -> Option<ObjId> {
    m.tcb_info_obj(tcb).ok().and_then(|info| info.cspace)
}

/// Cap được gọi ở `cptr` — `None` ⇔ đường của core phải trả lỗi: fall-through giữ **nguyên văn**
/// chẩn đoán/`errors` của core (không đoán mã).
fn called_cap<S: KernelStore, O: CoreObserver>(
    m: &Machine<S, O>,
    tcb: ObjId,
    cptr: u64,
) -> Option<CapInfo> {
    let cspace = cspace_of(m, tcb)?;
    let slot = usize::try_from(cptr).ok()?;
    if slot >= m.cnode_slot_count(cspace).ok()? {
        return None;
    }
    let cap = m.cap_at(cspace, slot).ok()?;
    let info = m.cap_info(cap).ok()?;
    if !info.alive {
        return None;
    }
    Some(info)
}

/// Cap phụ có `RIGHT_WRITE` ở `raw` (cùng luật `invoke_io::cptr_obj`) — lỗi trả **mã ABI thô**,
/// caller chiếu theo `errors` của chữ ký đang chạy.
fn aux_obj<S: KernelStore, O: CoreObserver>(
    m: &Machine<S, O>,
    tcb: ObjId,
    raw: u64,
    want: ObjType,
) -> Result<ObjId, u64> {
    let cspace = cspace_of(m, tcb).ok_or(u64::from(KError::InvalidCapability.id()))?;
    let slot = usize::try_from(raw).map_err(|_| u64::from(KError::InvalidCapability.id()))?;
    if slot >= m.cnode_slot_count(cspace).map_err(|e| u64::from(e.id()))? {
        return Err(u64::from(KError::InvalidCapability.id()));
    }
    let cap = m.cap_at(cspace, slot).map_err(|e| u64::from(e.id()))?;
    let info = m.cap_info(cap).map_err(|e| u64::from(e.id()))?;
    if !info.alive {
        return Err(u64::from(KError::InvalidCapability.id()));
    }
    if info.ty != want {
        return Err(u64::from(KError::WrongObjectType.id()));
    }
    if info.rights & RIGHT_WRITE == 0 {
        return Err(u64::from(KError::InsufficientRights.id()));
    }
    Ok(info.obj)
}

/// **Pha 1 — prepare**: kiểm arity/quyền/CPTR rồi dựng kế hoạch bằng **API `prepare` của core**;
/// 0 thay đổi trạng thái, 0 hook. Chạy **trong** `with_machine` (khoá ngắn).
///
/// `len`/`method` là `MessageInfo` đã giải mã; `mrs` = `MR0..MR3`, `c.obj` = cap được gọi.
fn prepare_call<S: KernelStore, O: CoreObserver>(
    m: &mut Machine<S, O>,
    tcb: ObjId,
    c: &CapInfo,
    mrs: &[u64; 4],
    len: usize,
    method: u32,
) -> Prepared {
    match (c.ty, method) {
        // ---------------------------------------------------------------- Frame.MapIo (arity 3)
        (ObjType::Frame, meth) if meth == FRAME_MAPIO => {
            if len != 3 {
                return Prepared::Err(u64::from(KError::InvalidArgument.id()));
            }
            if c.rights & RIGHT_WRITE == 0 {
                return Prepared::Err(u64::from(KError::InsufficientRights.id()));
            }
            let space = match aux_obj(m, tcb, mrs[0], ObjType::IOSpace) {
                Ok(space) => space,
                Err(code) => return Prepared::Err(project(code, &MAPIO_ERRORS)),
            };
            match m.io_map_prepare(c.obj, space, mrs[1], mrs[2]) {
                Ok(plan) => Prepared::Ready(IoCall::Map {
                    plan,
                    frame: c.obj,
                    space,
                    flags_raw: mrs[2],
                }),
                Err(e) => Prepared::Err(project_kerror(e, &MAPIO_ERRORS)),
            }
        }
        // -------------------------------------------------------------- Frame.UnmapIo (arity 2)
        (ObjType::Frame, meth) if meth == FRAME_UNMAPIO => {
            // `UnmapIo.errors` **không** có `InvalidArgument` ⇒ arity sai là `NotSupported` 18.
            if len != 2 {
                return Prepared::Err(project_kerror(KError::NotSupported, &UNMAPIO_ERRORS));
            }
            if c.rights & RIGHT_WRITE == 0 {
                return Prepared::Err(u64::from(KError::InsufficientRights.id()));
            }
            let space = match aux_obj(m, tcb, mrs[0], ObjType::IOSpace) {
                Ok(space) => space,
                Err(code) => return Prepared::Err(project(code, &UNMAPIO_ERRORS)),
            };
            match m.io_unmap_prepare(c.obj, space, mrs[1]) {
                Ok(plan) => Prepared::Ready(IoCall::Unmap {
                    plan,
                    frame: c.obj,
                    space,
                }),
                Err(e) => Prepared::Err(project_kerror(e, &UNMAPIO_ERRORS)),
            }
        }
        // ------------------------------------------------------------- IOSpace.Attach (arity 1)
        (ObjType::IOSpace, meth) if meth == IOSPACE_ATTACH => {
            if len != 1 {
                return Prepared::Err(u64::from(KError::InvalidArgument.id()));
            }
            if c.rights & RIGHT_WRITE == 0 {
                return Prepared::Err(u64::from(KError::InsufficientRights.id()));
            }
            // BDF nén `u16` — bit `63..16` phải bằng 0 (`0xffff` = sentinel chưa gán).
            if mrs[0] >> 16 != 0 {
                return Prepared::Err(u64::from(KError::InvalidArgument.id()));
            }
            let bdf = mrs[0] as u16;
            if bdf == IO_BDF_NONE {
                return Prepared::Err(u64::from(KError::InvalidArgument.id()));
            }
            match m.io_attach_domain(c.obj, bdf) {
                Ok(domain) => Prepared::Ready(IoCall::Attach {
                    space: c.obj,
                    domain,
                    bdf,
                }),
                Err(e) => Prepared::Err(project_kerror(e, &ATTACH_ERRORS)),
            }
        }
        // -------------------------------------------------- IOSpace.Flush (arity 0 hoặc 2)
        (ObjType::IOSpace, meth) if meth == IOSPACE_FLUSH => {
            if len != 0 && len != 2 {
                return Prepared::Err(u64::from(KError::InvalidArgument.id()));
            }
            if c.rights & RIGHT_WRITE == 0 {
                return Prepared::Err(u64::from(KError::InsufficientRights.id()));
            }
            // `None` = arity 0 (toàn domain); `Some` = arity 2 (dải) — **không** suy từ `len == 0`.
            let range = if len == 0 {
                None
            } else {
                Some((mrs[0], mrs[1]))
            };
            match m.io_flush_prepare(c.obj, range) {
                Ok(plan) => Prepared::Ready(IoCall::Flush { plan }),
                Err(e) => Prepared::Err(project_kerror(e, &FLUSH_ERRORS)),
            }
        }
        _ => Prepared::NotMine,
    }
}

/// **Pha 3 — hook**: gọi driver **không** giữ BKL; lỗi được chiếu về `errors` của chữ ký.
fn run_hook(call: IoCall) -> Result<(), u64> {
    match call {
        IoCall::Map { plan, .. } => {
            with_hook(|b| b.map(plan.domain, plan.iova, plan.pa, plan.size_bits, plan.flags))
                .map_err(|code| project(code, &MAPIO_ERRORS))
        }
        IoCall::Unmap { plan, .. } => {
            with_hook(|b| b.unmap(plan.domain, plan.iova, plan.size_bits))
                .map_err(|code| project(code, &UNMAPIO_ERRORS))
        }
        IoCall::Attach { domain, bdf, .. } => {
            with_hook(|b| b.attach(domain, bdf)).map_err(|code| project(code, &ATTACH_ERRORS))
        }
        IoCall::Flush { plan } => match plan {
            None => Ok(()),
            Some(plan) => with_hook(|b| b.flush(plan.domain, plan.iova, plan.len))
                .map_err(|code| project(code, &FLUSH_ERRORS)),
        },
    }
}

/// **Pha 3 — lock + commit**: kiểm lại kế hoạch (đối tượng đổi ⇒ fail-closed), áp dụng, và khi
/// commit lỗi thì **rollback hook** ở **ngoài** khoá.
fn commit_call(call: IoCall) -> SyscallAction {
    match call {
        IoCall::Map {
            plan,
            frame,
            space,
            flags_raw,
        } => {
            let commit =
                with_machine(
                    |m| match m.io_map_prepare(frame, space, plan.iova, flags_raw) {
                        // Đúng kế hoạch cũ ⇒ đối tượng chưa đổi ⇒ commit.
                        Ok(again) if again == plan => m.io_map_commit(plan),
                        // Đối tượng đã đổi (khung/space/slot) ⇒ fail-closed, **không** commit.
                        Ok(_) => Err(KError::Busy),
                        Err(e) => Err(e),
                    },
                );
            match commit {
                Ok(()) => ret(0, 0),
                Err(e) => {
                    // PTE vừa lập không có dòng bảng core ⇒ gỡ lại ở **ngoài** khoá.
                    let _ = with_hook(|b| b.unmap(plan.domain, plan.iova, plan.size_bits));
                    ret(project_kerror(e, &MAPIO_ERRORS), 0)
                }
            }
        }
        IoCall::Unmap { plan, frame, space } => {
            let commit = with_machine(|m| match m.io_unmap_prepare(frame, space, plan.iova) {
                Ok(again) if again == plan => m.io_unmap_commit(plan),
                Ok(_) => Err(KError::NotMapped),
                Err(e) => Err(e),
            });
            match commit {
                Ok(()) => ret(0, 0),
                Err(e) => {
                    // Rollback: map lại **nguyên** `pa`/`size_bits`/`flags` đã đọc.
                    let _ = with_hook(|b| {
                        b.map(plan.domain, plan.iova, plan.pa, plan.size_bits, plan.flags)
                    });
                    ret(project_kerror(e, &UNMAPIO_ERRORS), 0)
                }
            }
        }
        IoCall::Attach { space, domain, bdf } => {
            let commit = with_machine(|m| match m.io_attach_domain(space, bdf) {
                Ok(again) if again == domain => m.io_attach(space, bdf).map(|_| ()),
                Ok(_) => Err(KError::Busy),
                Err(e) => Err(e),
            });
            match commit {
                // `a1 = domain` (chỉ chẩn đoán/log — quyền luôn là cap `IOSpace`).
                Ok(()) => ret(0, u64::from(domain)),
                Err(e) => {
                    let _ = with_hook(|b| b.detach(domain, bdf));
                    ret(project_kerror(e, &ATTACH_ERRORS), 0)
                }
            }
        }
        // `Flush` **không** đổi bảng IOVA (chỉ xả đệm phần cứng) ⇒ 0 commit core, 0 rollback.
        IoCall::Flush { .. } => ret(0, 0),
    }
}

/// Kết quả `SyscallAction::Return` — `a0 = error`, `a1 = value`, phần MR còn lại `0` (đúng khuôn
/// `SyscallReturn::new` của core cho invocation).
fn ret(error: u64, value: u64) -> SyscallAction {
    SyscallAction::Return {
        error,
        value,
        info: 0,
        mr: [0; 4],
    }
}

/// **Cửa vào** của tệp: trả `Some(action)` ⇔ đã xử lý **trọn** một trong bốn lời gọi IO bằng năm
/// pha; `None` ⇔ không phải việc của tệp này (`abi::dispatch` phải chạy nguyên vẹn).
pub(crate) fn try_dispatch(
    tcb: ObjId,
    nr: u64,
    args: [u64; 6],
    _task: &UserTask,
) -> Option<SyscallAction> {
    if nr != SYS_CALL {
        return None;
    }
    // `MessageInfo` hỏng / có cap / `length > 4` ⇒ để core trả đúng lỗi của nó.
    let info = MessageInfo::unpack(args[1]).ok()?;
    if info.caps() != 0 {
        return None;
    }
    let len = usize::from(info.length());
    if len > 4 {
        return None;
    }
    let method = info.label();
    let mrs = [args[2], args[3], args[4], args[5]];
    // ------------------------------------------------ pha 1: prepare (khoá ngắn, 0 hook)
    let prepared = with_machine(|m| {
        let Some(c) = called_cap(m, tcb, args[0]) else {
            return Prepared::NotMine;
        };
        // Cap giải được + còn sống + `(ty, method)` thuộc bốn lời gọi IO ⇒ ghi ring trace
        // `TraceKind::Syscall` (một bản ghi/lời gọi, `D2-09`) rồi prepare.
        let prepared = prepare_call(m, tcb, &c, &mrs, len, method);
        if !matches!(prepared, Prepared::NotMine) {
            m.trace_push(TraceKind::Syscall, tcb, u64::from(method), args[1]);
        }
        prepared
    });
    let call = match prepared {
        Prepared::NotMine => return None,
        Prepared::Err(code) => return Some(ret(code, 0)),
        Prepared::Ready(call) => call,
    };
    // ------------------------------------------------ pha 2: hook (KHÔNG giữ BKL)
    if let Err(code) = run_hook(call) {
        return Some(ret(code, 0));
    }
    // ------------------------------------ pha 3: lock + kiểm lại + commit (+ rollback ngoài khoá)
    Some(commit_call(call))
}
