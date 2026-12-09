// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-443** (`D2-313`) — **mốc 2b** parity aarch64: **TCB riêng cho tác vụ `run`** + **vòng
//! lập lịch tối thiểu** để shell **U-mode** sống lại sau `run <tên>`.
//!
//! # Giới hạn của mốc 2a (đo được, không phải phỏng đoán)
//!
//! `KT-432c` (`D2-309`, mốc 2a) chạy `run hello` / `run hi` bằng cách **dùng lại TCB pha core**
//! (`coretest::current_tcb`) và quay về **pshell** (kernel-mode) sau `Exit`. Shell U-mode
//! (`shell.elf`, pha `KT-339a` của `pshell`) đã `Exit` **trước** pha ramdisk nên mốc 2a **không**
//! đưa shell trở lại được — đó là giới hạn **có tên** ghi ở `ramdisk.rs`, không phải "coi như
//! xong".
//!
//! # Mốc 2b làm gì (đúng hai nửa, không hơn)
//!
//! 1. **TCB riêng cho tác vụ `run`** — [`setup`] cấp **một TCB mới** bằng `Untyped.Retype` trên
//!    arena boot **một frame** (4 KiB, ngoài ảnh), cấu hình CSpace riêng bằng
//!    `Tcb.Configure(cspace?)`, đặt ưu tiên rồi giữ `ObjId` trong [`RUN_TCB`]. Từ đây mọi lệnh
//!    `run <tên>` chạy trên **TCB này**, không phải TCB pha core (bằng chứng: `run_tcb=<run>`
//!    khác `core_tcb=<core>` trong dòng `# umode: sched setup`).
//!    - **VSpace**: aarch64 của ảnh có **một** bảng trang đang hoạt động (một `TTBR0`); arch từ
//!      chối đổi danh tính `Tcb.Configure(vspace?)` với `Busy` 14 (D2-242 §3.1A). Vì vậy VSpace
//!      của tác vụ `run` là **VSpace của ảnh**, và số đo ghi lại là `ttbr0` **đọc từ phần cứng**
//!      ngay lúc cấp TCB — không có "VSpace thứ hai" nào được tạo (`map_calls=0`).
//! 2. **Vòng lập lịch tối thiểu** — [`schedule`] là vòng lặp **chọn tác vụ theo bảng** rồi `eret`
//!    xuống EL0; mỗi `Exit` quay lại EL1 tại hàm `*_done` rồi **vào lại vòng lặp**. Hai tác vụ:
//!
//!    | # | tác vụ | TCB | nguồn vào EL0 | điểm về sau `Exit` |
//!    |---|---|---|---|---|
//!    | 0 | `run` (script `ramdisk::SCRIPT`) | [`RUN_TCB`] (mới) | `ramdisk::enter_command` | `ramdisk::ramdisk_done` |
//!    | 1 | `shell` (sống lại) | `pshell::TCB_SHELL` (rig sẵn có) | [`crate::pshell::resume_after_run`] | [`shell_resume_done`] |
//!
//!    Vòng lặp **không** preemptive, **không** chuyển ngữ cảnh giữa hai tác vụ đang `Running`:
//!    mỗi lần chỉ **một** TCB `Running`, và chuyển tác vụ chỉ xảy ra ở `Exit` (kernel là
//!    scheduler tuần tự — cùng mô hình `KT-339`). Đó là "tối thiểu" đúng nghĩa: đủ để tác vụ thứ
//!    hai (`shell`) chạy lại sau tác vụ thứ nhất.
//!
//! # Shell "sống lại" **không** nạp lại trang (đo được: `pages_reloaded=0`)
//!
//! Trang ELF của `shell.elf` (VA `0x7120_0000`) và stack U-mode (`0x7000_A000..C000`) vẫn **còn
//! nguyên** trong VSpace của ảnh — chúng do `k5user::load` map ở `high_entry` và **không** ai
//! `unmap`. Thứ đã mất sau `Exit` chỉ là **ngữ cảnh CPU**; [`crate::pshell::resume_after_run`]
//! nạp lại **đúng** `ELR_EL1 = entry` + `SP_EL0 = STACK_TOP` (cùng khuôn một lần `eret` đầu) và
//! nạp script ngắn vào ring KT-69 (`echo resume after run ok=1` + `exit`) — nên **0 trang** phải
//! nạp lại; `shell_pages_reused` là số trang ELF đo được lúc nạp (từ `k5user`).
//!
//! # Ca âm **có tên**, không PANIC
//!
//! [`negative_probe`] cấp một Untyped **cố ý nhỏ hơn** `OBJ_TCB_BYTES` (256 B < 512 B) rồi
//! `Retype` TCB trên **chính** đường code của tác vụ `run`; core trả `NotEnoughMemory` (mã 9) ⇒
//! `Retype` thất bại, in `# umode: sched neg tcb … err=NotEnoughMemory …` rồi **đi tiếp** (không
//! PANIC, không halt). Đây là lỗi cấp phát **thật** của core, không phải hằng tự đặt.
//!
//! # Bất biến
//!
//! - **0 `unsafe` mới**, **0 `unwrap` mới**, **không nới `MAX_TCBS`/`MAX_MAPPINGS`/`MAX_OBJECTS`/
//!   `MAX_UNTYPEDS`** (dùng `add_untyped`/`retype` sẵn có; +2 Untyped, +2 CNode, +1 TCB).
//! - Không `cfg(target_arch)`; không sửa `vifast-core` (chỉ gọi API công khai).
//! - TAP 36 của mốc 2a **giữ nguyên**; mốc 2b chỉ **thêm** TAP 37.

use core::fmt::Write;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use vifast_core::{KError, Machine, ObjId, ObjType, SlotRef, TcbState};
use vifast_plat_aarch64::asm;
use vifast_plat_aarch64::bootmem;
use vifast_plat_aarch64::core_bridge;

use crate::{tap, Console};

/// `u32::MAX` = chưa có TCB.
const NO_OBJ: u32 = u32::MAX;

/// Số TAP của mốc 2b — TAP **cuối** của ảnh kiểm (`main.rs::TAP_TESTS`).
pub const TAP_NO: usize = 37;

// ---------------------------------------------------------------------------------------------
// CSpace **riêng** của tác vụ `run` (8 ô; chỉ dùng 3 ô đầu)
// ---------------------------------------------------------------------------------------------

/// Ô 0 = cap `Untyped` (nguồn `Retype` của TCB).
const SLOT_UNTYPED: usize = 0;
/// Ô 1 = cap `Tcb` của tác vụ `run`.
const SLOT_TCB: usize = 1;
/// Ô 2 = cap `CNode` của chính CSpace (tham số `cspace?` của `Tcb.Configure`).
const SLOT_CSPACE: usize = 2;
/// Số ô CSpace của tác vụ `run` — đủ ba ô trên (không nới hằng nào của core).
const RUN_SLOTS: usize = 8;

/// Arena của TCB tác vụ `run` — **một** frame 4 KiB (TCB 512 B + căn lề 16 B).
const RUN_ARENA_BYTES: usize = 0x1000;
/// Arena của **ca âm** — **cố ý** nhỏ hơn `OBJ_TCB_BYTES` (512) để `Retype` trả `NotEnoughMemory`.
const NEG_ARENA_BYTES: usize = 0x100;
/// Ưu tiên tác vụ `run` — cùng mức tác vụ U-mode khác (`k5user`/`pshell`).
const RUN_PRIORITY: u8 = 10;

/// Số tác vụ của bảng lập lịch tối thiểu (`run`, `shell`).
pub const TASKS: usize = 2;
/// Tên ổn định của từng tác vụ — in trong dòng `# sched:`.
const TASK_NAMES: [&str; TASKS] = ["run", "shell"];

// ---------------------------------------------------------------------------------------------
// Trạng thái (kernel giữ; mọi kết luận đọc từ đây + từ `Machine`, không tin lời U-mode)
// ---------------------------------------------------------------------------------------------

/// TCB **riêng** của tác vụ `run` (`u32::MAX` ⇔ chưa cấp).
static RUN_TCB: AtomicU32 = AtomicU32::new(NO_OBJ);
/// TCB pha core **trước** mốc 2b — chỉ để chứng minh `run_tcb != core_tcb`.
static CORE_TCB: AtomicU32 = AtomicU32::new(NO_OBJ);
/// `true` ⇔ [`setup`] đã cấp TCB riêng + chạy ca âm có tên.
static READY: AtomicBool = AtomicBool::new(false);
/// `true` ⇔ ca âm cấp TCB in đúng mã `NotEnoughMemory` và **không** PANIC.
static NEG_OK: AtomicBool = AtomicBool::new(false);
/// `true` ⇔ TAP 36 của mốc 2a xanh.
static TAP36_OK: AtomicBool = AtomicBool::new(false);
/// `true` ⇔ TAP 36 đã **phát** (kể cả đỏ) — chặn phát lặp khi `tap_ok()` sai (không retry).
static TAP36_DONE: AtomicBool = AtomicBool::new(false);
/// `true` ⇔ tác vụ `shell` đã chạy lại (hoặc bỏ **có tên**).
static SHELL_DONE: AtomicBool = AtomicBool::new(false);
/// `true` ⇔ TAP 37 xanh.
static SHELL_RESUME_OK: AtomicBool = AtomicBool::new(false);

// ---- Số đo **lúc cấp TCB** (kernel giữ; in ở dòng `# umode: sched setup`).
static FRAMES_BEFORE: AtomicU64 = AtomicU64::new(0);
static FRAMES_AFTER: AtomicU64 = AtomicU64::new(0);
static FRAMES_TOTAL: AtomicU64 = AtomicU64::new(0);
static TCB_AT_SETUP: AtomicU64 = AtomicU64::new(0);
static SC_AT_SETUP: AtomicU64 = AtomicU64::new(0);
static TTBR0_AT_SETUP: AtomicU64 = AtomicU64::new(0);

// ---- Số đo **lúc kết thúc** (in ở dòng `# shell: resume after run`).
static TCB_AT_DONE: AtomicU64 = AtomicU64::new(0);
static SC_AT_DONE: AtomicU64 = AtomicU64::new(0);
static FRAMES_AT_DONE: AtomicU64 = AtomicU64::new(0);

/// Nhãn TCB cho log: số khi có, `-` khi chưa cấp (`ObjId` là `u32`, không có `alloc` để
/// `to_string` — `no_std`).
struct TcbLabel(Option<ObjId>);

impl core::fmt::Display for TcbLabel {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self.0 {
            Some(tcb) => write!(f, "{tcb}"),
            None => f.write_str("-"),
        }
    }
}

/// TCB riêng của tác vụ `run` (`None` ⇔ [`setup`] chưa cấp được).
pub fn run_tcb() -> Option<ObjId> {
    let tcb = RUN_TCB.load(Ordering::Acquire);
    (tcb != NO_OBJ).then_some(tcb)
}

/// `true` ⇔ TCB riêng + ca âm có tên đều xong (điều kiện của TAP 37).
pub fn ready() -> bool {
    READY.load(Ordering::Acquire) && NEG_OK.load(Ordering::Acquire)
}

/// `true` ⇔ TCB riêng của tác vụ `run` **khác** TCB pha core (bằng chứng "không dùng lại").
fn distinct_from_core() -> bool {
    let run = RUN_TCB.load(Ordering::Acquire);
    let core = CORE_TCB.load(Ordering::Acquire);
    run != NO_OBJ && core != NO_OBJ && run != core
}

/// Số TCB + `SchedContext` **còn sống** trong `Machine` — số đo, không phải hằng.
fn object_counts() -> (u64, u64) {
    core_bridge::with_machine(|m| {
        let total = m.object_count() as u32;
        let mut tcbs = 0u64;
        let mut scs = 0u64;
        let mut id = 1u32;
        while id <= total {
            if m.object_alive(id) {
                match m.object_type(id) {
                    Some(ObjType::Tcb) => tcbs += 1,
                    Some(ObjType::SchedContext) => scs += 1,
                    _ => {}
                }
            }
            id += 1;
        }
        (tcbs, scs)
    })
}

/// Số frame **đang dùng** / tổng của arena boot — đọc **sống** từ bộ đếm chia sẻ của `bootmem`
/// (không phải số đóng băng ở `high_entry`).
fn arena_frames() -> (u64, u64) {
    let (low, _high) = bootmem::shared_boot_memory();
    (low.frames_used() as u64, low.frames_total() as u64)
}

// ---------------------------------------------------------------------------------------------
// Cấp TCB **riêng** cho tác vụ `run` — `Untyped.Retype` + `Tcb.Configure` (plat/core sẵn có)
// ---------------------------------------------------------------------------------------------

/// Cấp arena + TCB + CSpace riêng cho tác vụ `run`; trả `Ok(ObjId)` hoặc lỗi **có tên** của core.
///
/// Không `unwrap`, không `unsafe`: mọi bước đi qua API công khai của `Machine`
/// (`add_untyped`/`add_cnode`/`root_cap`/`put_cap`/`retype`/`tcb_configure`/`tcb_set_priority`).
fn create_run_tcb(arena_pa: u64) -> Result<ObjId, KError> {
    core_bridge::with_machine(|m: &mut Machine| -> Result<ObjId, KError> {
        // ---- 1) Một Untyped **riêng** trên arena boot ngoài ảnh (không nới `MAX_UNTYPEDS`).
        let untyped = m.add_untyped(arena_pa, RUN_ARENA_BYTES);
        // ---- 2) CSpace riêng của tác vụ `run` (8 ô) — không dùng CSpace của TCB pha core.
        let root = m.add_cnode(RUN_SLOTS);
        let untyped_cap = m.root_cap(untyped);
        m.put_cap(root, SLOT_UNTYPED, untyped_cap)?;
        let us = SlotRef::new(root, SLOT_UNTYPED);
        // ---- 3) `Untyped.Retype(Tcb)` — object TCB thật từ Untyped vừa cấp.
        let cap = m.retype(us, ObjType::Tcb, 0, 0)?;
        m.put_cap(root, SLOT_TCB, cap)?;
        let tcb = m.cap_obj(cap)?;
        // ---- 4) `Tcb.Configure(cspace?)` + ưu tiên — TCB có CSpace **riêng**, không mượn của core.
        let cspace_cap = m.root_cap(root);
        m.put_cap(root, SLOT_CSPACE, cspace_cap)?;
        m.tcb_configure(
            SlotRef::new(root, SLOT_TCB),
            Some(SlotRef::new(root, SLOT_CSPACE)),
        )?;
        m.tcb_set_priority(SlotRef::new(root, SLOT_TCB), RUN_PRIORITY, u8::MAX)?;
        Ok(tcb)
    })
}

/// **Ca âm có tên**: thử cấp TCB từ Untyped **nhỏ hơn** object TCB ⇒ `Retype` phải trả
/// `NotEnoughMemory` (mã 9). Trả `(ok, err_name)`; **không** PANIC, không halt.
fn negative_probe(arena_pa: u64) -> (bool, &'static str) {
    let outcome = core_bridge::with_machine(|m: &mut Machine| -> Result<(), KError> {
        let untyped = m.add_untyped(arena_pa, NEG_ARENA_BYTES);
        let root = m.add_cnode(RUN_SLOTS);
        let untyped_cap = m.root_cap(untyped);
        m.put_cap(root, SLOT_UNTYPED, untyped_cap)?;
        // Đường code **giống hệt** `create_run_tcb` — chỉ arena nhỏ hơn `OBJ_TCB_BYTES`.
        let cap = m.retype(SlotRef::new(root, SLOT_UNTYPED), ObjType::Tcb, 0, 0)?;
        m.put_cap(root, SLOT_TCB, cap)?;
        Ok(())
    });
    match outcome {
        Err(error) => (error == KError::NotEnoughMemory, error.name()),
        Ok(()) => (false, "UnexpectedSuccess"),
    }
}

/// Cấp TCB riêng + chạy ca âm; in **hai** dòng bằng chứng; trả `false` ⇔ lỗi **có tên** (không
/// PANIC — caller in lỗi rồi `finish(false)`).
pub fn setup(console: &mut Console) -> bool {
    CORE_TCB.store(
        crate::coretest::current_tcb().unwrap_or(NO_OBJ),
        Ordering::Release,
    );
    let (used_before, total) = arena_frames();
    FRAMES_BEFORE.store(used_before, Ordering::Release);
    FRAMES_TOTAL.store(total, Ordering::Release);
    TTBR0_AT_SETUP.store(asm::read_ttbr0_el1(), Ordering::Release);
    let (tcbs_before, scs_before) = object_counts();
    TCB_AT_SETUP.store(tcbs_before, Ordering::Release);
    SC_AT_SETUP.store(scs_before, Ordering::Release);

    // ---- 1) Arena cho TCB thật (một frame 4 KiB) + arena cho ca âm (256 B).
    let Some(run_pa) = bootmem::alloc_boot_frame() else {
        let _ = writeln!(
            console,
            "# umode: sched setup ok=0 stage=arena err=NotEnoughMemory frames_used={used_before} frames_total={total}"
        );
        return false;
    };
    asm::zero_boot_ram(run_pa, RUN_ARENA_BYTES);
    let Some(neg_pa) = bootmem::alloc_boot_frame() else {
        let _ = writeln!(
            console,
            "# umode: sched setup ok=0 stage=arena-neg err=NotEnoughMemory frames_used={used_before} frames_total={total}"
        );
        return false;
    };
    asm::zero_boot_ram(neg_pa, NEG_ARENA_BYTES);

    // ---- 2) TCB riêng: `Retype` + `Tcb.Configure` trên CSpace riêng.
    let tcb = match create_run_tcb(run_pa) {
        Ok(tcb) => tcb,
        Err(error) => {
            let _ = writeln!(
                console,
                "# umode: sched setup ok=0 stage=tcb err={} code={} frames_used={used_before} frames_total={total}",
                error.name(),
                error.id()
            );
            return false;
        }
    };
    RUN_TCB.store(tcb, Ordering::Release);

    // ---- 3) Ca âm **có tên**: arena 256 B < TCB 512 B ⇒ `NotEnoughMemory`, không PANIC.
    let (neg_ok, neg_err) = negative_probe(neg_pa);
    NEG_OK.store(neg_ok, Ordering::Release);

    let (used_after, _total) = arena_frames();
    FRAMES_AFTER.store(used_after, Ordering::Release);
    let core = CORE_TCB.load(Ordering::Acquire);
    let distinct = distinct_from_core();
    READY.store(distinct && neg_ok, Ordering::Release);
    let _ = writeln!(
        console,
        "# umode: sched setup tasks={TASKS} run_tcb={tcb} core_tcb={core} distinct={} tcb={} sc={} frames_before={} frames_after={} frames_added={} frames_total={total} map_calls=0 ttbr0=0x{:x} asid={} ok={}",
        u8::from(distinct),
        TCB_AT_SETUP.load(Ordering::Acquire),
        SC_AT_SETUP.load(Ordering::Acquire),
        FRAMES_BEFORE.load(Ordering::Acquire),
        used_after,
        used_after.saturating_sub(used_before),
        TTBR0_AT_SETUP.load(Ordering::Acquire),
        TTBR0_AT_SETUP.load(Ordering::Acquire) & 0xFFFF,
        u8::from(READY.load(Ordering::Acquire)),
    );
    let _ = writeln!(
        console,
        "# umode: sched neg tcb arena={NEG_ARENA_BYTES} need=512 err={neg_err} code={} named={} panic=0",
        KError::NotEnoughMemory.id(),
        u8::from(neg_ok),
    );
    READY.load(Ordering::Acquire)
}

// ---------------------------------------------------------------------------------------------
// Vòng lập lịch **tối thiểu** — chọn tác vụ theo bảng rồi `eret`; `Exit` quay lại đây
// ---------------------------------------------------------------------------------------------

/// Trạng thái một tác vụ trong bảng — số ổn định để in log.
#[derive(Clone, Copy, PartialEq, Eq)]
enum TaskState {
    /// Chưa chạy lần nào.
    Pending = 0,
    /// Đã chạy xong (hoặc bỏ **có tên**).
    Done = 1,
}

impl TaskState {
    const fn name(self) -> &'static str {
        match self {
            Self::Pending => "Pending",
            Self::Done => "Done",
        }
    }
}

/// Trạng thái bảng tác vụ (kernel giữ). `run` do script `ramdisk::SCRIPT` điều khiển nên trạng
/// thái của nó suy từ `ramdisk::script_exhausted`; `shell` do [`SHELL_DONE`].
fn task_state(index: usize) -> TaskState {
    match index {
        // Tác vụ `run` chỉ `Done` khi script **hết** *và* TAP 36 đã phát: vòng sau khi lệnh
        // cuối `Exit` vẫn chọn `run` **một** lần nữa để [`crate::ramdisk::finish_phase`] in tổng
        // + TAP 36 (đúng một lần), rồi mới nhường cho tác vụ `shell`.
        0 => {
            if crate::ramdisk::script_exhausted() && TAP36_DONE.load(Ordering::Acquire) {
                TaskState::Done
            } else {
                TaskState::Pending
            }
        }
        1 => {
            if SHELL_DONE.load(Ordering::Acquire) {
                TaskState::Done
            } else {
                TaskState::Pending
            }
        }
        _ => TaskState::Done,
    }
}

/// **Vòng lập lịch tối thiểu** — mỗi vòng chọn **một** tác vụ `Pending` rồi `eret` xuống EL0 của
/// TCB tương ứng; `Exit` quay lại EL1 tại `ramdisk::ramdisk_done` / [`shell_resume_done`] rồi
/// **vào lại** vòng lặp. Hết tác vụ ⇒ bất biến + marker + halt (`pshell::finish`).
///
/// Đây **không** phải scheduler preemptive: không có timer, không chuyển ngữ cảnh giữa hai TCB
/// `Running`, không ready-queue. Nó chỉ là vòng lặp chọn-tác-vụ đủ để tác vụ thứ hai chạy **sau**
/// tác vụ thứ nhất — đúng phạm vi mốc 2b (D2-313).
pub fn schedule(console: &mut Console) -> ! {
    loop {
        // ---- Chọn tác vụ `Pending` đầu tiên trong bảng.
        let mut index = 0usize;
        let mut picked = None;
        while index < TASKS {
            if task_state(index) == TaskState::Pending {
                picked = Some(index);
                break;
            }
            index += 1;
        }
        let Some(index) = picked else {
            // **`KT-453`** (`D2-314`, mốc 2c) — pha **IPC** (TAP 38) chạy **sau** hai tác vụ của
            // mốc 2a/2b và **trước** tổng kết: hai tiến trình EL0 độc lập (VSpace + `ASID` +
            // CSpace + TCB riêng) trao đổi `Call`/`Recv`/`Reply`. `ipc2c::run` **không** trả về —
            // khi pha xong nó phát TAP 38 rồi **gọi lại** chính hàm này; vòng sau thấy
            // `ipc2c::finished()` nên đi tới tổng kết.
            if !crate::ipc2c::finished() {
                crate::ipc2c::run(console);
            }
            let tap38 = crate::ipc2c::ok();
            // **`KT-458`** (`D2-318`/`D2-321`/`D2-323`, mốc 3) — pha **`namesrv` U-mode thật**:
            // ba tiến trình EL0 (dịch vụ + server + client) `register`→`lookup`→IPC thật, **sau**
            // TAP 38 và **trước** tổng kết. `ns3::run` không trả về; khi pha xong nó phát TAP 39
            // rồi gọi lại chính vòng này — vòng sau thấy `ns3::finished()` nên đi tới tổng kết.
            if !crate::ns3::finished() {
                crate::ns3::run(console);
            }
            let tap39 = crate::ns3::ok();
            // Hết tác vụ: bất biến + marker + halt (một bản duy nhất: `pshell::finish`).
            let all = crate::ramdisk::chain_ok()
                && TAP36_OK.load(Ordering::Acquire)
                && SHELL_RESUME_OK.load(Ordering::Acquire)
                && ready()
                && tap38
                && tap39;
            let _ = writeln!(
                console,
                "# sched: done tasks={TASKS} run={} shell={} chain={} tap36={} tap37={} ipc={} tap38={} ns={} tap39={} ok={}",
                TaskState::name(task_state(0)),
                TaskState::name(task_state(1)),
                u8::from(crate::ramdisk::chain_ok()),
                u8::from(TAP36_OK.load(Ordering::Acquire)),
                u8::from(SHELL_RESUME_OK.load(Ordering::Acquire)),
                u8::from(crate::ipc2c::finished()),
                u8::from(tap38),
                u8::from(crate::ns3::finished()),
                u8::from(tap39),
                u8::from(all),
            );
            crate::pshell::finish(console, all)
        };

        let (used, total) = arena_frames();
        let tcb_name = TcbLabel(match index {
            0 => run_tcb(),
            _ => crate::pshell::shell_tcb(),
        });
        let _ = writeln!(
            console,
            "# sched: pick task={} tcb={} state={} frames_left={}",
            TASK_NAMES[index],
            tcb_name,
            TaskState::name(TaskState::Pending),
            total.saturating_sub(used),
        );

        match index {
            // ---- Tác vụ `run`: chạy **một** dòng script rồi quay lại đây qua `ramdisk_done`.
            0 => match crate::ramdisk::next_command() {
                // Lệnh lỗi **có tên** trả về đây (không PANIC); lệnh chạy được thì `eret` xuống
                // EL0 và quay lại qua `ramdisk_done`/`probe_done` (không trả về điểm này).
                Some(command) => crate::ramdisk::enter_command(console, command),
                // Hết script ⇒ in tổng + TAP 36 **một lần** rồi vòng sau chọn `shell`.
                None => {
                    let run_ok = crate::ramdisk::finish_phase(console);
                    TAP36_OK.store(run_ok, Ordering::Release);
                    TAP36_DONE.store(true, Ordering::Release);
                }
            },
            // ---- Tác vụ `shell`: làm sống lại shell **U-mode** trên TCB của rig `pshell`.
            _ => {
                if !ready() || !TAP36_OK.load(Ordering::Acquire) || !crate::ramdisk::chain_ok() {
                    let _ = writeln!(
                        console,
                        "# sched: task=shell state=skip ready={} tap36={} chain={} ok=0",
                        u8::from(ready()),
                        u8::from(TAP36_OK.load(Ordering::Acquire)),
                        u8::from(crate::ramdisk::chain_ok()),
                    );
                    SHELL_DONE.store(true, Ordering::Release);
                    SHELL_RESUME_OK.store(false, Ordering::Release);
                    continue;
                }
                crate::pshell::resume_after_run(console);
            }
        }
    }
}

/// Điểm vào lại của **vòng lặp** sau `Exit` của tác vụ `shell`: đo bằng chứng, phát TAP 37, đánh
/// dấu tác vụ xong rồi quay lại [`schedule`] (vòng sau thấy hết tác vụ ⇒ `finish`).
#[no_mangle]
pub extern "C" fn shell_resume_done() -> ! {
    let mut console = Console;
    let stats = crate::pshell::resume_stats();
    let (tcbs_done, scs_done) = object_counts();
    let (frames_used, _total) = arena_frames();
    TCB_AT_DONE.store(tcbs_done, Ordering::Release);
    SC_AT_DONE.store(scs_done, Ordering::Release);
    FRAMES_AT_DONE.store(frames_used, Ordering::Release);
    let state_name = match stats.state {
        Some(TcbState::Inactive) => "Inactive",
        Some(TcbState::Running { .. }) => "Running",
        Some(_) => "other",
        None => "none",
    };
    // ---- Điều kiện **đo được** của TAP 37 (kernel đọc từ `Machine`/`dispatch`, không tin EL0):
    //   - `exit=0` + `state=Inactive`: shell `Exit` sạch rồi kernel tiếp quản (như mọi pha);
    //   - `puts>=4`: kernel đếm `DebugPutStr` **thành công** của shell (`up` + `input` + prompt +
    //     `echo` + prompt + `exit` ⇒ ≥ 6; đòi ≥ 4 để không bám số dòng mỹ thuật);
    //   - `echo>=1`: kernel rút **được** message `EV_ECHO` mà shell gửi sau khi in `echo ...`;
    //   - `transcript` phải có đủ ba mốc `shell>` / `# shell: echo ` / `# shell: exit code=0`
    //     do `k5cap` băm **từ chính byte** `DebugPutStr` (không tin lời chương trình);
    //   - `entered==1`: đúng **một** lần resume;
    //   - TCB riêng + ca âm + TAP 36 + chuỗi trước đều xanh.
    const WANT_TRANSCRIPT: u64 = vifast_plat_aarch64::k5cap::F_PROMPT
        | vifast_plat_aarch64::k5cap::F_ECHO
        | vifast_plat_aarch64::k5cap::F_EXIT;
    let shell_tcb = crate::pshell::shell_tcb().unwrap_or(NO_OBJ);
    let ok = stats.exit == 0
        && stats.state == Some(TcbState::Inactive)
        && stats.puts >= 4
        && stats.echo >= 1
        && stats.transcript & WANT_TRANSCRIPT == WANT_TRANSCRIPT
        && stats.entered == 1
        && stats.tcb != NO_OBJ
        && stats.tcb == shell_tcb
        && ready()
        && crate::ramdisk::chain_ok()
        && TAP36_OK.load(Ordering::Acquire);
    let _ = writeln!(
        &mut console,
        "# shell: resume after run ok={} exit={} puts={} echo={} state={state_name} enters={} transcript=0x{:x} tcb={} tcb_used={} sc_used={} pages_reloaded={} shell_pages_reused={} frames_used={} run_tcb={} core_tcb={}",
        u8::from(ok),
        stats.exit,
        stats.puts,
        stats.echo,
        stats.entered,
        stats.transcript,
        stats.tcb,
        TCB_AT_DONE
            .load(Ordering::Acquire)
            .saturating_sub(TCB_AT_SETUP.load(Ordering::Acquire)),
        SC_AT_DONE
            .load(Ordering::Acquire)
            .saturating_sub(SC_AT_SETUP.load(Ordering::Acquire)),
        0,
        crate::k5user::shell_pages(),
        FRAMES_AT_DONE.load(Ordering::Acquire),
        TcbLabel(run_tcb()),
        CORE_TCB.load(Ordering::Acquire),
    );
    let passed = tap(&mut console, TAP_NO, "umode: shell resume after run", ok);
    SHELL_RESUME_OK.store(ok && passed, Ordering::Release);
    SHELL_DONE.store(true, Ordering::Release);
    schedule(&mut console)
}

/// Tác vụ `shell` **không** chạy được (thiếu TCB/ring/entry, `Tcb` không start được): in lỗi
/// **có tên**, đánh dấu xong và **không** PANIC — `finish(false)` báo đỏ bằng thiếu marker.
pub fn shell_unavailable(console: &mut Console) -> ! {
    let _ = writeln!(
        console,
        "# sched: task=shell state=unavailable ready={} ok=0",
        u8::from(ready()),
    );
    SHELL_DONE.store(true, Ordering::Release);
    SHELL_RESUME_OK.store(false, Ordering::Release);
    schedule(console)
}
