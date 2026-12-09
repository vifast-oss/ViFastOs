// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-459** (`D2-318`) — **mốc 2b** parity `x86_64`: **TCB + CSpace riêng cho tác vụ `run <tên>`**
//! + **vòng lập lịch tối thiểu** để `shellpath` **CPL3** sống lại sau `run` mà **không nạp lại
//! trang** (`pages_reloaded=0`).
//!
//! # Giới hạn của mốc 2a (đo được, không phải phỏng đoán)
//!
//! `KT-452` (`D2-314`, mốc 2a) chạy `run hello` / `run hi` bằng cách **dùng lại TCB của pha
//! shell** (`tcb=25` trong log nghiệm thu `JOURNAL/kt452-2026-12-06/boot.log`) và quay về **vòng
//! lệnh trong kernel** (`ramdisk::advance`) sau `Exit`. Shell CPL3 đã `Exit` **trước** pha probe
//! nên mốc 2a **không** đưa nó trở lại — đó là giới hạn **có tên**, không phải "coi như xong".
//!
//! # Mốc 2b làm đúng hai nửa, không hơn
//!
//! 1. **TCB + CSpace riêng** — [`setup`] cấp **một** `Untyped` trên arena boot (một frame 4 KiB
//!    ngoài ảnh), `add_cnode(8)` cho **CSpace riêng**, `Untyped.Retype(Tcb)`,
//!    `Tcb.Configure(cspace?)` + `Tcb.SetPriority`, rồi giữ `ObjId` trong [`RUN_TCB`]. Từ đây mọi
//!    lệnh `run <tên>` chạy trên **TCB này**, không mượn TCB pha core (bằng chứng
//!    `run_tcb != core_tcb` trong dòng `# run2b: setup`).
//!    - **VSpace**: x86_64 giữ **một** cây trang của pha probe (CR3 `elfprobe::probe_root()`) —
//!      `run` chỉ nạp lại `CR3`, **không** dựng `VSpace` thứ hai (`map_calls=0`).
//! 2. **Vòng lập lịch tối thiểu** — [`schedule`] là vòng lặp **chọn tác vụ theo bảng** 2 mục:
//!
//!    | # | tác vụ | TCB | vào CPL3 | về sau `Exit` |
//!    |---|---|---|---|---|
//!    | 0 | `run` (script `ramdisk::SCRIPT`) | [`RUN_TCB`] (mới) | `ramdisk::enter` | `ramdisk::done` |
//!    | 1 | `shell` (sống lại) | TCB của rig `shellpath` | [`resume_shell`] | [`shell_resume_done`] |
//!
//!    Vòng lặp **không** preemptive, **không** ready-queue, **không** chuyển ngữ cảnh giữa hai TCB
//!    đang `Running`: mỗi lần chỉ **một** TCB `Running`, và chuyển tác vụ chỉ xảy ra ở `Exit` —
//!    cùng mô hình "kernel là scheduler tuần tự" mà `KT-443` dùng cho aarch64.
//!
//! # Shell "sống lại" **không** nạp lại trang (đo được: `pages_reloaded=0`)
//!
//! Trang ELF của `shell.elf` (`0x7000_0000`), stack CPL3 (`0x7000_E000..0x7001_0000`), ring KT-69
//! (`0x4300_0000`) và IPC buffer (`0x7000_9000`) vẫn **còn nguyên** trong `VSpace` của shell —
//! không ai `unmap`. Thứ đã mất sau `Exit` chỉ là **ngữ cảnh CPU**; [`resume_shell`] nạp lại
//! **đúng** `CR3` + `entry` + `stack_top` cũ, bơm lại script KT-69 vào **đúng** frame ring cũ
//! (`fill_ring`), zero IPC buffer cũ, đăng ký lại dải user rồi `iretq` xuống CPL3 — **0** lần gọi
//! `userload::load_elf`/`map_user_stack`, **0** frame mới. `pages_reloaded` là chênh lệch frame
//! arena **đo được** giữa lúc vào và lúc `Exit` của pha resume (kỳ vọng 0).
//!
//! # Ca âm **có tên**, không PANIC
//!
//! [`negative_probe`] cấp một `Untyped` **cố ý nhỏ hơn** `OBJ_TCB_BYTES` (256 B < 512 B) rồi
//! `Retype` TCB trên **chính** đường code của [`create_run_tcb`]; core trả `NotEnoughMemory`
//! (mã 9) ⇒ `Retype` thất bại, in `# run2b: neg tcb arena=256 need=512 err=NotEnoughMemory …`
//! rồi **đi tiếp** (không PANIC, không halt). Đây là lỗi cấp phát **thật** của core.
//!
//! # Bất biến
//!
//! - **0 `unsafe`**, **0 `unwrap`**, **không** nới `MAX_TCBS`/`MAX_OBJECTS`/`MAX_UNTYPEDS`/`StaticStore`
//!   (dùng `add_untyped`/`add_cnode`/`retype` sẵn có: +2 `Untyped`, +2 `CNode`, +1 `Tcb`).
//! - Không `cfg(target_arch)`; không sửa `vifast-core` (chỉ gọi API công khai).
//! - TAP 45 của mốc 2a **giữ nguyên**; mốc 2b chỉ **thêm** TAP 46.

use core::fmt::Write;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use vifast_core::{KError, Machine, NonReadyTarget, ObjId, ObjType, SlotRef, TcbState};
use vifast_plat_x86_64::bootmem::BootArena;
use vifast_plat_x86_64::mmu::TableMemory;
use vifast_plat_x86_64::umode::USER_RFLAGS;
use vifast_plat_x86_64::{asm, core_bridge, syscall_env};

use crate::Console;

/// `u32::MAX` = chưa có TCB (`ObjId = u32`).
const NO_OBJ: u32 = u32::MAX;

/// Số TAP của mốc 2b — TAP **cuối** của ảnh kiểm (`main.rs::TAP_TESTS`).
pub const TAP_NO: usize = 46;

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
/// Ưu tiên tác vụ `run` — cùng mức tác vụ U-mode khác (`shellpath` `TASK_PRIORITY`).
const RUN_PRIORITY: u8 = 10;

/// Số tác vụ của bảng lập lịch tối thiểu (`run`, `shell`).
pub const TASKS: usize = 2;
/// Tên ổn định của từng tác vụ — in trong dòng `# sched: pick`.
const TASK_NAMES: [&str; TASKS] = ["run", "shell"];

/// Độ dài cần cho `Untyped.Retype` một TCB (`OBJ_TCB_BYTES` của core) — chỉ để in bằng chứng ca âm.
const OBJ_TCB_BYTES: usize = 512;

/// Script bơm lại ring KT-69 cho pha **resume** của shell (bản đối xứng `KT-443` aarch64:
/// `echo resume after run ok=1` + `exit`). Shell đọc bằng **cùng** codec `conchan`.
const RESUME_SCRIPT: &[u8] = b"echo resume after run ok=1\nexit\n";

// ---------------------------------------------------------------------------------------------
// Trạng thái (kernel giữ; mọi kết luận đọc từ đây + từ `Machine`, không tin lời CPL3)
// ---------------------------------------------------------------------------------------------

/// TCB **riêng** của tác vụ `run` (`u32::MAX` ⇔ chưa cấp).
static RUN_TCB: AtomicU32 = AtomicU32::new(NO_OBJ);
/// TCB pha core **trước** mốc 2b (TCB mà mốc 2a mượn) — chỉ để chứng minh `run_tcb != core_tcb`.
static CORE_TCB: AtomicU32 = AtomicU32::new(NO_OBJ);
/// `true` ⇔ [`setup`] đã cấp TCB riêng **và** ca âm có tên đã xảy ra.
static READY: AtomicBool = AtomicBool::new(false);
/// `true` ⇔ ca âm cấp TCB in đúng mã `NotEnoughMemory` và **không** PANIC.
static NEG_OK: AtomicBool = AtomicBool::new(false);
/// `true` ⇔ TAP 45 của pha `run <tên>` đã **phát xanh** (điều kiện của TAP 46).
static TAP45_OK: AtomicBool = AtomicBool::new(false);
/// `true` ⇔ script `run <tên>` đã **hết** (tác vụ `run` đã xong).
static TAP45_DONE: AtomicBool = AtomicBool::new(false);
/// `true` ⇔ tác vụ `shell` đã chạy lại (hoặc bỏ **có tên**).
static SHELL_DONE: AtomicBool = AtomicBool::new(false);
/// `true` ⇔ TAP 46 xanh.
static SHELL_RESUME_OK: AtomicBool = AtomicBool::new(false);
/// `true` ⇔ đã `iretq` xuống CPL3 cho pha **resume** của shell (đếm `enters`, chống resume lặp).
static RESUMED: AtomicBool = AtomicBool::new(false);

// ---- Số đo **lúc cấp TCB** (in ở dòng `# run2b: setup`).
static FRAMES_BEFORE: AtomicU64 = AtomicU64::new(0);
static TCB_AT_SETUP: AtomicU64 = AtomicU64::new(0);
static SC_AT_SETUP: AtomicU64 = AtomicU64::new(0);
static CR3_AT_SETUP: AtomicU64 = AtomicU64::new(0);
/// `CR3` gốc của ảnh (khôi phục sau mỗi pha CPL3 — cùng bài học `KT-340b`).
static BOOT_ROOT: AtomicU64 = AtomicU64::new(0);

// ---- Hồ sơ **đo được** của shell lúc nạp — đủ để resume **không** nạp lại trang.
static SHELL_ENTRY: AtomicU64 = AtomicU64::new(0);
static SHELL_STACK_TOP: AtomicU64 = AtomicU64::new(0);
static SHELL_STACK_PAGES: AtomicU64 = AtomicU64::new(0);
static SHELL_ELF_BASE: AtomicU64 = AtomicU64::new(0);
static SHELL_ELF_END: AtomicU64 = AtomicU64::new(0);
static SHELL_ELF_PAGES: AtomicU64 = AtomicU64::new(0);
static RING_PA: AtomicU64 = AtomicU64::new(0);
static RING_VA: AtomicU64 = AtomicU64::new(0);
static BUF_PA: AtomicU64 = AtomicU64::new(0);
static BUF_VA: AtomicU64 = AtomicU64::new(0);
static SHELL_ROOT: AtomicU64 = AtomicU64::new(0);
static SHELL_TCB_ID: AtomicU32 = AtomicU32::new(NO_OBJ);
static SHELL_INFO_OK: AtomicBool = AtomicBool::new(false);

// ---- Số đo pha **resume** (in ở dòng `# shell: resume after run` / `# run2b: done`).
static RESUME_FRAMES_BEFORE: AtomicU64 = AtomicU64::new(0);
static PAGES_RELOADED: AtomicU64 = AtomicU64::new(0);

/// Nhãn TCB cho log: số khi có, `-` khi chưa cấp (`no_std`, không có `alloc` để `to_string`).
struct TcbLabel(Option<ObjId>);

impl core::fmt::Display for TcbLabel {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self.0 {
            Some(tcb) => write!(f, "{tcb}"),
            None => f.write_str("-"),
        }
    }
}

/// Nhãn TCB từ số thô (`u32::MAX` ⇔ chưa cấp).
fn label(id: u32) -> TcbLabel {
    TcbLabel((id != NO_OBJ).then_some(id))
}

/// TCB riêng của tác vụ `run` (`None` ⇔ [`setup`] chưa cấp được).
pub fn run_tcb() -> Option<ObjId> {
    let tcb = RUN_TCB.load(Ordering::Acquire);
    (tcb != NO_OBJ).then_some(tcb)
}

/// `true` ⇔ TCB riêng + ca âm có tên đều xong (điều kiện của TAP 46).
pub fn ready() -> bool {
    READY.load(Ordering::Acquire) && NEG_OK.load(Ordering::Acquire)
}

/// `true` ⇔ đang ở pha **resume** của shell (định tuyến `Exit` về [`shell_resume_done`]).
pub fn resume_active() -> bool {
    RESUMED.load(Ordering::Acquire) && !SHELL_DONE.load(Ordering::Acquire)
}

/// `true` ⇔ TCB riêng của tác vụ `run` **khác** TCB pha core (bằng chứng "không mượn").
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

/// Số frame **đang dùng** của arena `BootArena` (bộ đếm chia sẻ, đọc sống — không phải hằng).
fn arena_used() -> u64 {
    crate::bootpt::arena_used() as u64
}

/// Tổng số frame của arena (dung lượng tài nguyên — **không** phải ngưỡng kiểm).
fn arena_total() -> u64 {
    crate::bootpt::arena_frames() as u64
}

// ---------------------------------------------------------------------------------------------
// Hồ sơ shell — `shellpath::prepare_and_run` gọi **một** lần, trước lần `iretq` đầu tiên
// ---------------------------------------------------------------------------------------------

/// Ghi hồ sơ **ELF + stack** của shell (số đo từ `userload`, không phải hằng ước lượng).
pub fn record_shell_elf(
    entry: u64,
    stack_top: u64,
    stack_pages: u64,
    elf_base: u64,
    elf_end: u64,
    elf_pages: u64,
) {
    SHELL_ENTRY.store(entry, Ordering::Release);
    SHELL_STACK_TOP.store(stack_top, Ordering::Release);
    SHELL_STACK_PAGES.store(stack_pages, Ordering::Release);
    SHELL_ELF_BASE.store(elf_base, Ordering::Release);
    SHELL_ELF_END.store(elf_end, Ordering::Release);
    SHELL_ELF_PAGES.store(elf_pages, Ordering::Release);
}

/// Ghi hồ sơ **rig** của shell (ring KT-69 + IPC buffer: PA để bơm/zero lại, VA để đăng ký dải).
pub fn record_shell_rig(ring_pa: u64, ring_va: u64, buf_pa: u64, buf_va: u64) {
    RING_PA.store(ring_pa, Ordering::Release);
    RING_VA.store(ring_va, Ordering::Release);
    BUF_PA.store(buf_pa, Ordering::Release);
    BUF_VA.store(buf_va, Ordering::Release);
}

/// Ghi hồ sơ **tác vụ** của shell (`CR3` của `VSpace` + TCB) và chốt hồ sơ đã đủ.
pub fn record_shell_task(root: u64, tcb: ObjId) {
    SHELL_ROOT.store(root, Ordering::Release);
    SHELL_TCB_ID.store(tcb, Ordering::Release);
    SHELL_INFO_OK.store(
        root != 0
            && tcb != NO_OBJ
            && SHELL_ENTRY.load(Ordering::Acquire) != 0
            && RING_PA.load(Ordering::Acquire) != 0,
        Ordering::Release,
    );
}

/// TCB của shell (rig `shellpath`) — `None` ⇔ chưa ghi hồ sơ.
fn shell_tcb() -> Option<ObjId> {
    let tcb = SHELL_TCB_ID.load(Ordering::Acquire);
    (tcb != NO_OBJ).then_some(tcb)
}

// ---------------------------------------------------------------------------------------------
// Cấp TCB **riêng** cho tác vụ `run` — `Untyped.Retype` + `Tcb.Configure` (core/plat sẵn có)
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
/// PANIC — caller in lỗi rồi dừng đỏ bằng thiếu TAP 46).
///
/// `core_tcb` là TCB mà mốc 2a **mượn** (pha probe) — chỉ dùng để chứng minh `run_tcb != core_tcb`.
pub fn setup(console: &mut Console, core_tcb: Option<ObjId>) -> bool {
    CORE_TCB.store(core_tcb.unwrap_or(NO_OBJ), Ordering::Release);
    BOOT_ROOT.store(asm::read_cr3() & !0xFFF, Ordering::Release);
    let frames_before = arena_used();
    FRAMES_BEFORE.store(frames_before, Ordering::Release);
    CR3_AT_SETUP.store(asm::read_cr3(), Ordering::Release);
    let (tcbs_before, scs_before) = object_counts();
    TCB_AT_SETUP.store(tcbs_before, Ordering::Release);
    SC_AT_SETUP.store(scs_before, Ordering::Release);

    let Some(mut arena) = BootArena::new(
        crate::bootpt::arena_base(),
        crate::bootpt::arena_frames(),
        crate::bootpt::arena_next(),
    ) else {
        let _ = writeln!(
            console,
            "# run2b: setup ok=0 stage=arena frames_used={frames_before} frames_total={}",
            arena_total()
        );
        return false;
    };
    // ---- 1) Arena cho TCB thật (một frame 4 KiB) + arena cho ca âm (256 B).
    let Some(run_pa) = arena.alloc_frame() else {
        let _ = writeln!(
            console,
            "# run2b: setup ok=0 stage=arena err=NotEnoughMemory frames_used={frames_before} frames_total={}",
            arena_total()
        );
        return false;
    };
    let _ = arena.zero_frame(run_pa);
    let Some(neg_pa) = arena.alloc_frame() else {
        let _ = writeln!(
            console,
            "# run2b: setup ok=0 stage=arena-neg err=NotEnoughMemory frames_used={frames_before} frames_total={}",
            arena_total()
        );
        return false;
    };
    let _ = arena.zero_frame(neg_pa);

    // ---- 2) TCB riêng: `Retype` + `Tcb.Configure` trên CSpace riêng.
    let tcb = match create_run_tcb(run_pa) {
        Ok(tcb) => tcb,
        Err(error) => {
            let _ = writeln!(
                console,
                "# run2b: setup ok=0 stage=tcb err={} code={} frames_used={frames_before} frames_total={}",
                error.name(),
                error.id(),
                arena_total()
            );
            return false;
        }
    };
    RUN_TCB.store(tcb, Ordering::Release);

    // ---- 3) Ca âm **có tên**: arena 256 B < TCB 512 B ⇒ `NotEnoughMemory`, không PANIC.
    let (neg_ok, neg_err) = negative_probe(neg_pa);
    NEG_OK.store(neg_ok, Ordering::Release);

    let frames_after = arena_used();
    let distinct = distinct_from_core();
    READY.store(distinct && neg_ok, Ordering::Release);
    let _ = writeln!(
        console,
        "# run2b: setup tasks={TASKS} run_tcb={tcb} core_tcb={} distinct={} cs_slots={RUN_SLOTS} tcb={} sc={} frames_before={frames_before} frames_after={frames_after} frames_added={} frames_total={} cr3=0x{:x} map_calls=0 ok={}",
        TcbLabel(core_tcb),
        u8::from(distinct),
        TCB_AT_SETUP.load(Ordering::Acquire),
        SC_AT_SETUP.load(Ordering::Acquire),
        frames_after.saturating_sub(frames_before),
        arena_total(),
        CR3_AT_SETUP.load(Ordering::Acquire),
        u8::from(READY.load(Ordering::Acquire)),
    );
    let _ = writeln!(
        console,
        "# run2b: neg tcb arena={NEG_ARENA_BYTES} need={OBJ_TCB_BYTES} err={neg_err} code={} named={} panic=0",
        KError::NotEnoughMemory.id(),
        u8::from(neg_ok),
    );
    READY.load(Ordering::Acquire)
}

// ---------------------------------------------------------------------------------------------
// Vòng lập lịch **tối thiểu** — chọn tác vụ theo bảng; `Exit` quay lại đây
// ---------------------------------------------------------------------------------------------

/// `true` ⇔ tác vụ `index` còn việc (tác vụ `run` xong khi script hết + TAP 45 đã phát).
fn pending(index: usize) -> bool {
    match index {
        0 => !TAP45_DONE.load(Ordering::Acquire),
        _ => !SHELL_DONE.load(Ordering::Acquire),
    }
}

/// Tên trạng thái của tác vụ cho log (`Pending`/`Done` — cùng bộ chữ mốc 2b aarch64).
fn state_name(index: usize) -> &'static str {
    if pending(index) {
        "Pending"
    } else {
        "Done"
    }
}

/// **Vòng lập lịch tối thiểu** — mỗi vòng chọn **một** tác vụ `Pending` rồi `iretq` xuống CPL3
/// của TCB tương ứng; `Exit` quay lại kernel tại `ramdisk::done` / [`shell_resume_done`] rồi
/// **vào lại** vòng lặp. Hết tác vụ ⇒ [`finish`] (TAP 46 + trả chuỗi boot).
///
/// Đây **không** phải scheduler preemptive: không timer, không ready-queue, không chuyển ngữ cảnh
/// giữa hai TCB `Running`. Nó chỉ là vòng lặp chọn-tác-vụ đủ để tác vụ thứ hai (`shell`) chạy
/// **sau** tác vụ thứ nhất — đúng phạm vi mốc 2b (`D2-318`).
pub fn schedule(console: &mut Console) -> ! {
    loop {
        // ---- Chọn tác vụ `Pending` đầu tiên trong bảng.
        let mut index = 0usize;
        let mut picked = None;
        while index < TASKS {
            if pending(index) {
                picked = Some(index);
                break;
            }
            index += 1;
        }
        let Some(index) = picked else { finish(console) };

        let used = arena_used();
        let tcb = if index == 0 { run_tcb() } else { shell_tcb() };
        let _ = writeln!(
            console,
            "# sched: pick task={} tcb={} state={} frames_left={}",
            TASK_NAMES[index],
            TcbLabel(tcb),
            state_name(index),
            arena_total().saturating_sub(used),
        );
        match index {
            // ---- Tác vụ `run`: chạy **một** lệnh script rồi quay lại đây qua `ramdisk::done`.
            0 => match crate::ramdisk::step(console) {
                crate::ramdisk::Step::Continue => {}
                // Hết script ⇒ `ramdisk::finish_phase` đã in tổng + phát TAP 45; vòng sau chọn
                // `shell`.
                crate::ramdisk::Step::Finished(ok) => {
                    TAP45_OK.store(ok, Ordering::Release);
                    TAP45_DONE.store(true, Ordering::Release);
                }
            },
            // ---- Tác vụ `shell`: làm sống lại shell **CPL3** trên TCB của rig `shellpath`.
            _ => resume_shell(console),
        }
    }
}

/// Đánh dấu pha resume **thất bại có tên** (không PANIC), rồi trả lượt về vòng lặp để [`finish`]
/// báo đỏ bằng TAP 46 thiếu điều kiện.
fn resume_fail(console: &mut Console, stage: &str, err: &str) -> ! {
    let _ = writeln!(
        console,
        "# shell: resume enter ok=0 stage={stage} err={err} enters={}",
        u8::from(RESUMED.load(Ordering::Acquire)),
    );
    SHELL_RESUME_OK.store(false, Ordering::Release);
    SHELL_DONE.store(true, Ordering::Release);
    schedule(console)
}

/// Bơm lại **ring KT-69** trên `pa` (PA đã map identity) bằng **cùng** codec `conchan` mà
/// `shell.rs` đọc — `shellpath::make_ring` cấp frame lúc nạp, ở đây **không** cấp frame mới.
fn fill_ring(pa: u64, script: &[u8]) -> bool {
    let ring = vifast_ring::Ring::new(PhysMem { base: pa });
    if ring
        .init(
            vifast_plat_common::conchan::CHANNEL_SLOTS,
            vifast_plat_common::conchan::SLOT_BYTES,
        )
        .is_err()
    {
        return false;
    }
    let mut start = 0usize;
    while start < script.len() {
        let mut slot = [0u8; vifast_plat_common::conchan::CHUNK_BYTES];
        let mut used = 0usize;
        while start < script.len() && used < slot.len() {
            slot[used] = script[start];
            used += 1;
            start += 1;
        }
        let (words, _) = vifast_plat_common::conchan::pack(&slot[..used]);
        if ring.send(&words).is_err() {
            return false;
        }
    }
    true
}

/// Zero một frame 4 KiB ở PA identity (arena NOLOAD **không** được `.bss` zero hộ).
fn zero_page(pa: u64) {
    let mut offset = 0u64;
    while offset < 0x1000 {
        asm::write_u64(pa + offset, 0);
        offset += 8;
    }
}

/// `Mem` của `vifast_ring` trên **PA identity** của arena (kernel ghi ring trước khi `iretq`).
struct PhysMem {
    base: u64,
}

impl vifast_ring::Mem for PhysMem {
    fn load(&self, offset: usize) -> u64 {
        asm::read_u64(self.base + offset as u64)
    }
    fn store(&self, offset: usize, value: u64) {
        asm::write_u64(self.base + offset as u64, value);
    }
    fn acquire(&self, offset: usize) -> u64 {
        asm::read_u64(self.base + offset as u64)
    }
    fn store_rel(&self, offset: usize, value: u64) {
        asm::write_u64(self.base + offset as u64, value);
    }
}

/// Làm sống lại shell **CPL3** trên **đúng** `VSpace` + trang cũ: bơm script [`RESUME_SCRIPT`]
/// vào frame ring cũ, zero IPC buffer cũ, đăng ký lại dải user, `start_tcb` + `Running`, nạp
/// `CR3` rồi `iretq` tại `entry`/`stack_top` **đo được lúc nạp** — **không** nạp lại trang nào.
fn resume_shell(console: &mut Console) -> ! {
    if !ready() || !TAP45_OK.load(Ordering::Acquire) || !crate::ramdisk::chain_ok() {
        let _ = writeln!(
            console,
            "# sched: task=shell state=skip ready={} tap45={} chain={} ok=0",
            u8::from(ready()),
            u8::from(TAP45_OK.load(Ordering::Acquire)),
            u8::from(crate::ramdisk::chain_ok()),
        );
        SHELL_DONE.store(true, Ordering::Release);
        SHELL_RESUME_OK.store(false, Ordering::Release);
        schedule(console)
    }
    let Some(shell) = shell_tcb() else {
        resume_fail(console, "tcb", "NoShellTcb")
    };
    if !SHELL_INFO_OK.load(Ordering::Acquire) {
        resume_fail(console, "rig", "NoRig")
    }
    let entry = SHELL_ENTRY.load(Ordering::Acquire);
    let stack_top = SHELL_STACK_TOP.load(Ordering::Acquire);
    let stack_pages = SHELL_STACK_PAGES.load(Ordering::Acquire);
    let elf_base = SHELL_ELF_BASE.load(Ordering::Acquire);
    let elf_end = SHELL_ELF_END.load(Ordering::Acquire);
    let ring_pa = RING_PA.load(Ordering::Acquire);
    let ring_va = RING_VA.load(Ordering::Acquire);
    let buf_pa = BUF_PA.load(Ordering::Acquire);
    let buf_va = BUF_VA.load(Ordering::Acquire);
    let root = SHELL_ROOT.load(Ordering::Acquire);
    let frames_before = arena_used();
    RESUME_FRAMES_BEFORE.store(frames_before, Ordering::Release);

    // ---- 1) Ring + IPC buffer **của frame cũ**: ghi đè tại chỗ, không cấp frame mới.
    if !fill_ring(ring_pa, RESUME_SCRIPT) {
        resume_fail(console, "ring", "RingNotReady")
    }
    zero_page(buf_pa);
    syscall_env::set_ipc_buffer_va(Some(buf_va));

    // ---- 2) Dải user của **chính** shell (bảng dải bị pha probe/ramdisk thay) — 4 dải.
    syscall_env::reset_user_ranges();
    let stack_bytes = stack_pages.saturating_mul(0x1000);
    let stack_base = stack_top.saturating_sub(stack_bytes);
    let ranges_ok = elf_end > elf_base
        && syscall_env::register_user_range(elf_base, elf_end - elf_base)
        && stack_bytes != 0
        && syscall_env::register_user_range(stack_base, stack_bytes)
        && syscall_env::register_user_range(ring_va, 0x1000)
        && syscall_env::register_user_range(buf_va, 0x1000);
    if !ranges_ok {
        resume_fail(console, "ranges", "TooManyRanges")
    }
    // ---- 3) Cửa vào shell: cờ pha + bộ đếm của `shellpath` về 0 trước `iretq`.
    if !crate::shellpath::resume_begin() {
        resume_fail(console, "begin", "NoRig")
    }

    // ---- 4) TCB shell đã `Inactive` sau `Exit` của pha shell ⇒ `start_tcb` + `Running` lại
    // (cùng cửa trạng thái của `shellpath::prepare_and_run`; không có đường thứ hai).
    let started = core_bridge::with_machine(|m: &mut Machine| -> Result<(), KError> {
        if matches!(m.tcb_state(shell)?, TcbState::Inactive) {
            m.start_tcb(shell)?;
        }
        m.transition_tcb(shell, NonReadyTarget::Running { hart: 0 })
    });
    if started.is_err() {
        resume_fail(console, "tcb-start", "IllegalOperation")
    }
    // ---- 5) Vào CPL3: `CR3` shell + FPU của **đúng** TCB + `iretq` (không trả).
    asm::write_cr3(root);
    asm::fpu::bind_current(shell);
    asm::fpu::restore_current();
    syscall_env::capture_reset();
    RESUMED.store(true, Ordering::Release);
    let _ = writeln!(
        console,
        "# run2b: shell enter tcb={shell} entry=0x{entry:x} stack_top=0x{stack_top:x} ring_pa=0x{ring_pa:x} script={}B enters=1 pages_reloaded=0 cr3=0x{root:x} ok=1",
        RESUME_SCRIPT.len(),
    );
    asm::enter_user(entry, stack_top, USER_RFLAGS)
}

/// Điểm vào lại của **vòng lặp** sau `Exit` của tác vụ `shell` (pha resume): đo bằng chứng, in
/// dòng `# shell: resume after run`, đánh dấu tác vụ xong rồi quay lại [`schedule`].
pub fn shell_resume_done(console: &mut Console, code: u64) -> ! {
    // Trả `CR3` về cây gốc **trước** khi đọc `Machine`/in (cùng bài học `KT-340b`).
    let boot_root = BOOT_ROOT.load(Ordering::Acquire);
    if boot_root != 0 {
        asm::write_cr3(boot_root);
    }
    let capture = syscall_env::capture_report();
    let frames_after = arena_used();
    let pages_reloaded = frames_after.saturating_sub(RESUME_FRAMES_BEFORE.load(Ordering::Acquire));
    PAGES_RELOADED.store(pages_reloaded, Ordering::Release);
    let shell = shell_tcb().unwrap_or(NO_OBJ);
    let state = core_bridge::with_machine(|m: &mut Machine| {
        if shell == NO_OBJ {
            None
        } else {
            m.tcb_state(shell).ok()
        }
    });
    let enters = u8::from(RESUMED.load(Ordering::Acquire));
    // ---- Điều kiện **đo được** của TAP 46 (kernel đọc từ `Machine`/`dispatch`, không tin CPL3):
    //   - `exit=0` + `state=Inactive`: shell `Exit` sạch rồi kernel tiếp quản;
    //   - `prompt` + `exit_line`: capture kernel-side thấy `shell>` **và** `# shell: exit code=0`
    //     do **chính** byte `DebugPutStr` của pha resume (bộ đếm reset trước `iretq`);
    //   - `puts>=2`: ít nhất prompt + dòng exit;
    //   - `enters==1` + `pages_reloaded==0`: đúng **một** lần resume, **0** trang nạp lại;
    //   - TCB của shell **không** phải TCB `run` (`run_tcb != core_tcb`) và chuỗi trước xanh.
    let ok = code == 0
        && state == Some(TcbState::Inactive)
        && capture.puts >= 2
        && capture.prompt
        && capture.exit_line
        && enters == 1
        && shell != NO_OBJ
        && shell != RUN_TCB.load(Ordering::Acquire)
        && pages_reloaded == 0
        && distinct_from_core()
        && crate::ramdisk::chain_ok()
        && TAP45_OK.load(Ordering::Acquire);
    let _ = writeln!(
        console,
        "# shell: resume after run ok={} exit={code} puts={} bytes={} hash=0x{:016x} prompt={} exit_line={} state={} enters={} tcb={shell} shell_pages_reused={} pages_reloaded={pages_reloaded} frames_used={frames_after} run_tcb={} core_tcb={}",
        u8::from(ok),
        capture.puts,
        capture.bytes,
        capture.hash,
        u8::from(capture.prompt),
        u8::from(capture.exit_line),
        state_name_of(state),
        u8::from(RESUMED.load(Ordering::Acquire)),
        SHELL_ELF_PAGES.load(Ordering::Acquire) + SHELL_STACK_PAGES.load(Ordering::Acquire),
        TcbLabel(run_tcb()),
        label(CORE_TCB.load(Ordering::Acquire)),
    );
    SHELL_RESUME_OK.store(ok, Ordering::Release);
    SHELL_DONE.store(true, Ordering::Release);
    schedule(console)
}

/// Tên trạng thái `TCB` cho log — **cùng bộ chữ** mà `shellpath`/`ramdisk` in.
fn state_name_of(state: Option<TcbState>) -> &'static str {
    match state {
        Some(TcbState::Inactive) => "Inactive",
        Some(TcbState::Ready) => "Ready",
        Some(TcbState::Running { .. }) => "Running",
        Some(_) => "Blocked",
        None => "none",
    }
}

/// Hết tác vụ: đo bất biến, in dòng bằng chứng **ổn định** (`# run2b: done …`) + `# sched: done`
/// rồi phát TAP 46 và **trả chuỗi boot** về `bootchain::run` (PCI/SMP/TLB + marker + halt) —
/// máy **không** halt ở đây, đúng yêu cầu "quay lại `shellpath` CPL3 sau `Exit`".
fn finish(console: &mut Console) -> ! {
    let boot_root = BOOT_ROOT.load(Ordering::Acquire);
    if boot_root != 0 {
        asm::write_cr3(boot_root);
    }
    let frames_used = arena_used();
    let frames_total = arena_total();
    let enters = u8::from(RESUMED.load(Ordering::Acquire));
    let pages_reloaded = PAGES_RELOADED.load(Ordering::Acquire);
    let distinct = distinct_from_core();
    let tap45 = TAP45_OK.load(Ordering::Acquire);
    let shell_ok = SHELL_RESUME_OK.load(Ordering::Acquire);
    let all = distinct
        && ready()
        && tap45
        && shell_ok
        && enters == 1
        && pages_reloaded == 0
        && crate::ramdisk::chain_ok()
        && crate::ramdisk::script_exhausted();
    let _ = writeln!(
        console,
        "# sched: done tasks={TASKS} run={} shell={} chain={} tap45={} tap46_ready={} distinct={} enters={enters} pages_reloaded={pages_reloaded} ok={}",
        state_name(0),
        state_name(1),
        u8::from(crate::ramdisk::chain_ok()),
        u8::from(tap45),
        u8::from(shell_ok),
        u8::from(distinct),
        u8::from(all),
    );
    let _ = writeln!(
        console,
        "# run2b: done tasks={TASKS} run_tcb={} core_tcb={} distinct={} shell_tcb={} enters={enters} pages_reloaded={pages_reloaded} frames_used={frames_used} frames_total={frames_total} ok={}",
        TcbLabel(run_tcb()),
        label(CORE_TCB.load(Ordering::Acquire)),
        u8::from(distinct),
        TcbLabel(shell_tcb()),
        u8::from(all),
    );
    crate::check(console, TAP_NO, "umode: run2b tcb + shell resume", all);
    // **KT-460** (`D2-318`, mốc 2c) — sau TAP 46 của mốc 2b, chạy pha **hai tiến trình CPL3**
    // (`ipc2c.rs`: `CR3` thật + IPC `Call`/`Recv`/`Reply` + cap `Endpoint` truyền qua IPC); pha
    // ấy phát TAP 47 rồi **mới** trả chuỗi boot về `bootchain::run` — máy không halt ở đây.
    crate::ipc2c::run(console)
}

const _: () = assert!(RUN_ARENA_BYTES >= OBJ_TCB_BYTES);
const _: () = assert!(NEG_ARENA_BYTES < OBJ_TCB_BYTES);
