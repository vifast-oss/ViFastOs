// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-432c** (`D2-309`) — **mốc 2a** parity aarch64: **ramdisk tối thiểu trong ảnh** + lệnh
//! `run <tên>` của pshell để chọn chương trình.
//!
//! # "Ramdisk" ở đây là gì (và **không** là gì)
//!
//! Chưa có FS/block trên aarch64 (`KT-432c` mốc 2b mới là dịch vụ `fs` thật), nên "ramdisk" là
//! **một bảng tĩnh trong ảnh kernel**: [`ITEMS`] = `{tên, bytes, VA liên kết, đỉnh stack}` với
//! **hai** mục do `build.rs` sinh (`vifast-kbuild`, cùng nguồn `v2/user/programs/`):
//!
//! | tên | ELF | VA | vai trò |
//! |---|---|---|---|
//! | `hello` | `elfprobe.elf` | `0x7160_0000` | probe của `KT-432a` (TAP 35) |
//! | `hi` | `hi.elf` | `0x7180_0000` | chương trình **thứ hai** (TAP 36) |
//!
//! Cả hai được **nạp thật** bằng `userload::load_elf` (cùng loader với K5, D2-26) tại
//! `high_entry` — nơi **duy nhất** còn `&mut VSpace` — rồi bảng giữ `entry`/`bytes`/`pages`
//! **đo được** cho lệnh `run`.
//!
//! # Vì sao **nạp** ở `high_entry` nhưng **chạy** theo tên ở pha sau
//!
//! Sau lần `eret` đầu tiên **không còn `&mut VSpace`** (nó sống trên khung `high_entry`), và
//! `VSpace` không nằm trong static nào — đưa nó vào static cần `UnsafeCell`/`unsafe`, thứ bị cấm
//! (0 `unsafe` mới). Vì vậy mốc 2a tách đúng hai nửa:
//!
//! 1. **nạp** (map trang, đo `bytes`/`elf_pages`/`stack_pages`, ngân sách frame) — `high_entry`;
//! 2. **chọn + chạy** theo tên — lệnh `run <tên>` của pshell, chỉ đọc bảng rồi `eret`.
//!
//! Đây là **đo được** ở dòng `# umode: ramdisk table …` / `# umode: ramdisk load …`; giới hạn
//! "nạp theo tên lúc chạy" thuộc mốc 2b (khi có `fs` + `exec` thay ảnh, tức có VSpace mới).
//!
//! # Lệnh `run <tên>`: mốc 2a (pshell) và mốc 2b (shell U-mode sống lại)
//!
//! Pha này chạy **sau** khi shell U-mode (`shell.elf`) đã `exit` — pshell (kernel-mode) mới là
//! bên điều khiển. Chương trình ramdisk `Exit` ⇒ handler giao lại EL1h tại [`ramdisk_done`] rồi
//! **vào lại** vòng lập lịch của [`crate::sched2b`] (mốc 2b): script [`SCRIPT`]
//! (`run hello` → `run nosuch` → `run hi`) chạy **tuần tự** trên **TCB riêng** của tác vụ `run`
//! (đã `Inactive` sau mỗi lần `Exit`), sau đó TAP 36 phát ra và tác vụ `shell` được chọn.
//!
//! **Mốc 2a** (`KT-432c`) chỉ **quay lại pshell**: shell đã `Exit` nên không thể sống lại nếu chỉ
//! dùng lại TCB pha core và không có vòng lập lịch. **Mốc 2b** (`KT-443`, `D2-313`) đóng đúng
//! giới hạn đó bằng hai nửa: **TCB riêng** (`crate::sched2b::setup` — `Untyped.Retype` +
//! `Tcb.Configure(cspace?)`, `run_tcb != core_tcb`) và **vòng lập lịch tối thiểu** chọn tác vụ
//! `run` → `shell`; `pshell::resume_after_run` nạp lại ring rồi `eret` xuống đúng entry
//! `shell.elf` **không nạp lại trang** (mọi trang ELF/stack vẫn còn trong VSpace của ảnh).
//!
//! # Ca âm **có tên**, không PANIC
//!
//! `run <tên-lạ>` (script dùng `nosuch`) phải in `# umode: ramdisk run name=nosuch ok=0
//! err=NoSuchProgram` rồi **đi tiếp** script — không `PANIC`, không halt. TAP 36 chỉ xanh khi ca
//! âm ấy đã xảy ra **và** `hi` chạy sạch **và** TAP 35 (probe) trước đó xanh.
//!
//! # Bất biến
//!
//! - **0 `unsafe`**, **0 `unwrap`**, không nới `MAX_*` (dùng `bootmem` arena sẵn có).
//! - Không nới `MAX_USER_RANGES = 8`: `hello` dùng 2 ô (ELF + stack), `hi` dùng **1** ô (ELF) —
//!   stack của `hi` map **thẳng** bằng `vs.map_obj_with` (không `register_range`) vì chương trình
//!   chỉ in chuỗi `.rodata` trong dải ELF đã đăng ký; tổng dùng đúng **8/8** ô.
//! - TCB: **mốc 2b** chạy tác vụ `run` trên **TCB riêng** (`crate::sched2b::run_tcb`); TCB pha
//!   core **không** được mượn ở pha này (bằng chứng `run_tcb != core_tcb`).

use core::fmt::Write;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use vifast_core::syscall::SyscallReturn;
use vifast_core::{KError, Machine, NonReadyTarget, ObjId, TcbState};
use vifast_plat_aarch64::bootmem;
use vifast_plat_aarch64::bootmem::SharedBootMemory;
use vifast_plat_aarch64::core_bridge;
use vifast_plat_aarch64::format::{MemAttr, Perms};
use vifast_plat_aarch64::umode::spsr_el0;
use vifast_plat_aarch64::userload;
use vifast_plat_aarch64::vspace::{Frame, VSpace};
use vifast_plat_aarch64::{asm, debug_halt};

use crate::{tap, Console};

/// `e_machine` của AArch64 (`vifast-elf::parse` kiểm **trước** khi map) — hằng kiến trúc.
pub const EM_AARCH64: u16 = 183;

/// VA **liên kết** của `hello` — trùng `Program::at(0x7160_0000)` trong `build.rs`.
pub const PROBE_VA: u64 = 0x7160_0000;
/// Đỉnh stack của `hello` — **một** trang `0x7000_D000..0x7000_E000` (`KT-432a`).
pub const PROBE_STACK_TOP: u64 = 0x7000_E000;
/// VA **liên kết** của `hi` — trùng `Program::at(0x7180_0000)` trong `build.rs`.
pub const HI_VA: u64 = 0x7180_0000;
/// Đỉnh stack của `hi` — **một** trang `0x7000_E000..0x7000_F000`, trang trống kế tiếp bố cục
/// VA của ảnh (code `0x7000_0000`, stack pha 1 `0x7000_1000`, IPC `0x7000_2000`, K5
/// `0x7000_A000..C000`, probe `0x7000_D000..E000`).
pub const HI_STACK_TOP: u64 = 0x7000_F000;

/// **`KT-453`** — ba dải user của pha ramdisk mà **sau** pha này **không ai dùng nữa**: ELF probe
/// (`hello`), stack của probe, ELF `hi`. Bảng dải user chỉ có `MAX_USER_RANGES = 8` ô và đã dùng
/// **8/8** sau mốc 2b, nên pha sau (IPC, mốc 2c) **tái dùng** ba ô này thay vì nới hằng
/// (`userload::release_range` + `register_range`). Đây là **đề xuất đã thi hành** thay cho việc
/// nới ngưỡng — đo được ở dòng `# umode: ramdisk summary … ranges_freed=… ranges_used=…`.
///
/// Thứ tự không quan trọng; giá trị là **đáy** dải đã đăng ký lúc nạp (`load_elf` đăng ký
/// `[base, end)`; `map_user_stack` đăng ký `[top - bytes, top)`).
pub const DEAD_RANGES: [u64; 3] = [PROBE_VA, PROBE_STACK_TOP - 0x1000, HI_VA];

/// Chỉ số của `hello` trong [`ITEMS`] (probe của `KT-432a`).
pub const HELLO_IDX: usize = 0;
/// Chỉ số của `hi` trong [`ITEMS`] (chương trình thứ hai).
pub const HI_IDX: usize = 1;
/// Số mục của ramdisk — **hai** chương trình (yêu cầu của mốc 2a).
pub const COUNT: usize = 2;

/// Số TAP của mốc 2a — TAP **cuối** của ảnh kiểm.
pub const TAP_NO: usize = 36;

/// ELF của `hello` — **một** nguồn cho cả bảng lẫn loader probe: probe không `include_bytes!`
/// lần thứ hai (không có bản sao byte nào trong ảnh).
pub const HELLO: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/elfprobe.elf"));
/// ELF của `hi` — chương trình thứ hai (`v2/user/programs/hi.rs`).
pub const HI: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/hi.elf"));

/// Một mục của ramdisk: tên người dùng gõ (`run <tên>`) + ảnh ELF + chỗ đặt trong VSpace.
pub struct Item {
    /// Tên tra bảng (so **nguyên văn**, phân biệt hoa/thường).
    pub name: &'static str,
    /// Toàn bộ tệp ELF nhúng trong ảnh.
    pub bytes: &'static [u8],
    /// VA **liên kết** (`ET_EXEC`) — loader kiểm `entry` trùng đích danh giá trị này.
    pub base: u64,
    /// Đỉnh stack U-mode (mọc xuống) của chương trình.
    pub stack_top: u64,
}

/// Bảng ramdisk — nguồn sự thật **duy nhất** cho `run <tên>` (thứ tự = thứ tự `HELLO`, `HI`).
pub const ITEMS: [Item; COUNT] = [
    Item {
        name: "hello",
        bytes: HELLO,
        base: PROBE_VA,
        stack_top: PROBE_STACK_TOP,
    },
    Item {
        name: "hi",
        bytes: HI,
        base: HI_VA,
        stack_top: HI_STACK_TOP,
    },
];

/// Script của pshell (kernel-mode) cho pha ramdisk — mỗi dòng là **một** lệnh.
///
/// `run hello` chạy probe `KT-432a` (TAP 35) qua module riêng; `run nosuch` là ca âm **có tên**
/// (`NoSuchProgram`, **không** PANIC); `run hi` chạy chương trình thứ hai (TAP 36). Đây là đường
/// chứng minh "chọn theo tên" thật: cùng một lệnh, hai tên, hai ảnh khác nhau.
const SCRIPT: [&str; 3] = ["run hello", "run nosuch", "run hi"];

/// Lỗi **có tên** của lệnh `run` — in ra `err=<name>`, **không** PANIC khi người dùng gõ sai.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CmdError {
    /// Từ đầu tiên không phải `run`.
    UnknownCommand,
    /// `run` thiếu tên chương trình.
    MissingName,
    /// Tên không có trong bảng [`ITEMS`] (ca âm của mốc 2a).
    NoSuchProgram,
    /// Tên có trong bảng nhưng ELF chưa nạp được (entry `0`) — lỗi boot, không phải lỗi người dùng.
    NotLoaded,
}

impl CmdError {
    /// Tên ổn định để in log/so khớp runner.
    pub const fn name(self) -> &'static str {
        match self {
            Self::UnknownCommand => "UnknownCommand",
            Self::MissingName => "MissingName",
            Self::NoSuchProgram => "NoSuchProgram",
            Self::NotLoaded => "NotLoaded",
        }
    }
}

/// Pha của ramdisk (số ổn định để in log).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Idle = 0,
    Active = 1,
    Done = 2,
}

const NO_OBJ: u32 = u32::MAX;
const NO_U64: u64 = u64::MAX;

// ---- Số đo **lúc nạp** (kernel giữ; in ở dòng `# umode: ramdisk table` / `load`).
static ENTRY: [AtomicU64; COUNT] = [const { AtomicU64::new(0) }; COUNT];
static BYTES: [AtomicU64; COUNT] = [const { AtomicU64::new(0) }; COUNT];
static ELF_PAGES: [AtomicU64; COUNT] = [const { AtomicU64::new(0) }; COUNT];
static STACK_PAGES: [AtomicU64; COUNT] = [const { AtomicU64::new(0) }; COUNT];
static FRAMES_USED: AtomicU64 = AtomicU64::new(0);
static FRAMES_TOTAL: AtomicU64 = AtomicU64::new(0);

// ---- Trạng thái **lệnh** (`run <tên>`) và **bằng chứng** của lần chạy `hi`.
static NEXT_CMD: AtomicUsize = AtomicUsize::new(0);
static CHAIN: AtomicBool = AtomicBool::new(true);
static NEG_N: AtomicU64 = AtomicU64::new(0);
static RUN_N: AtomicU64 = AtomicU64::new(0);
static RUN_OK: AtomicBool = AtomicBool::new(true);

static PHASE: AtomicU32 = AtomicU32::new(Phase::Idle as u32);
/// **`KT-453`** — số dải user **đã giải phóng** ở cuối pha (đọc bởi `ipc2c::prepare_ranges` để in
/// chuỗi bằng chứng "không nới `MAX_USER_RANGES`" bằng **một** con số đo được).
static RANGES_FREED: AtomicU64 = AtomicU64::new(0);
static CUR_TCB: AtomicU32 = AtomicU32::new(NO_OBJ);
static PUTS: AtomicU64 = AtomicU64::new(0);
static CLOCK_N: AtomicU32 = AtomicU32::new(0);
static CLOCK1: AtomicU64 = AtomicU64::new(0);
static CLOCK2: AtomicU64 = AtomicU64::new(0);
static EXIT_CODE: AtomicU64 = AtomicU64::new(NO_U64);

/// Số hiệu syscall — đọc từ nguồn **sinh** của ABI (`spec/abi.toml`), không chép tay (D2-11).
const SYS_CLOCK_READ: u64 = vifast_abi::SYS_CLOCK_READ;
/// `DebugPutStr` — nguồn sinh như trên.
const SYS_DEBUG_PUT_STR: u64 = vifast_abi::SYS_DEBUG_PUT_STR;

/// `true` ⇔ pha ramdisk đang điều khiển U-mode.
pub fn active() -> bool {
    PHASE.load(Ordering::Acquire) == Phase::Active as u32
}

/// TCB hiện hành của pha ramdisk (`None` ⇔ ngoài pha).
pub fn current() -> Option<ObjId> {
    if !active() {
        return None;
    }
    let tcb = CUR_TCB.load(Ordering::Acquire);
    (tcb != NO_OBJ).then_some(tcb)
}

// ---------------------------------------------------------------------------------------------
// Tra bảng — nguồn sự thật của tên (đo được: `run nosuch` in mã lỗi có tên)
// ---------------------------------------------------------------------------------------------

/// Tra tên trong bảng [`ITEMS`] — trả **chỉ số** để mọi số đo lấy từ đúng mục ấy.
pub fn lookup(name: &str) -> Result<usize, CmdError> {
    let mut index = 0;
    while index < COUNT {
        if ITEMS[index].name == name {
            return Ok(index);
        }
        index += 1;
    }
    Err(CmdError::NoSuchProgram)
}

/// **`KT-453`** — số dải user của pha ramdisk **đã giải phóng** ở `finish_phase` (0 ⇔ chưa chạy).
pub fn ranges_freed() -> u64 {
    RANGES_FREED.load(Ordering::Acquire)
}

/// Ngân sách frame còn lại của arena (đọc từ `VSpace` **lúc nạp** — không đoán, không hard-code).
pub fn frames_left() -> u64 {
    FRAMES_TOTAL
        .load(Ordering::Acquire)
        .saturating_sub(FRAMES_USED.load(Ordering::Acquire))
}

// ---------------------------------------------------------------------------------------------
// Nạp — `high_entry` gọi khi **còn** `&mut VSpace`
// ---------------------------------------------------------------------------------------------

/// Ghi số đo của `hello` (do `elfprobe::load` nạp — **không** nạp lần hai, không nạp bản sao).
pub fn record_hello(loaded: &userload::Loaded, stack_bytes: u64) {
    ENTRY[HELLO_IDX].store(loaded.entry, Ordering::Release);
    BYTES[HELLO_IDX].store(HELLO.len() as u64, Ordering::Release);
    ELF_PAGES[HELLO_IDX].store(loaded.pages as u64, Ordering::Release);
    STACK_PAGES[HELLO_IDX].store(stack_bytes / 0x1000, Ordering::Release);
}

/// Map `pages` trang stack U-mode tại `top` (mọc xuống) — **không** đăng ký dải user.
///
/// Vì sao không dùng `userload::map_user_stack`: bảng `MAX_USER_RANGES` (8 ô) đã đủ sau `hello`
/// (`3 ELF K5 + stack K5 + ring + ELF hello + stack hello = 7`), nên ELF của `hi` lấy ô **thứ 8**
/// và stack của `hi` **không** có ô nào. `hi` chỉ in chuỗi `.rodata` trong dải ELF đã đăng ký,
/// nên hook đọc bộ nhớ user (`syscall_env::user_range_ok`) không cần dải stack này — đây là lựa
/// chọn **có tên**, không phải bỏ sót.
pub(crate) fn map_stack_unregistered(
    vs: &mut VSpace<SharedBootMemory>,
    top: u64,
    pages: usize,
) -> Result<u64, ()> {
    let bytes = (pages as u64).checked_mul(0x1000).ok_or(())?;
    let base = top.checked_sub(bytes).ok_or(())?;
    let mut index = 0usize;
    while index < pages {
        let va = base + (index as u64) * 0x1000;
        let Some(pa) = bootmem::alloc_boot_frame() else {
            return Err(());
        };
        asm::zero_boot_ram(pa, 0x1000);
        let Some(frame) = Frame::new(pa) else {
            return Err(());
        };
        vs.map_obj_with(va, frame, Perms::USER_RW, MemAttr::Normal)
            .map_err(|_| ())?;
        index += 1;
    }
    Ok(bytes)
}

/// Nạp chương trình **thứ hai** (`hi`) + stack **một trang** từ bảng ramdisk.
///
/// Gọi **một lần** ở `high_entry`, **sau** `elfprobe::load` (probe đã đăng ký dải của `hello`);
/// trả `false` ⇔ loader/map lỗi — caller in `PANIC` có tên rồi dừng (không chạy với ảnh nửa nạp).
pub fn load(vs: &mut VSpace<SharedBootMemory>, console: &mut Console) -> bool {
    let item = &ITEMS[HI_IDX];
    // Số frame **trước** khi nạp mục này — để in được `frames_added` (số trang **thật** mà một
    // lần nạp tiêu: ELF + stack + bảng trang), không phải suy ra từ chênh lệch hai log khác pha.
    let used_before = vs.mmu().low().memory().frames_used() as u64;
    // ---- 1) Cùng loader với K5 và probe: **không** có parser ELF thứ hai (D2-26).
    let loaded = match userload::load_elf(vs, item.bytes, EM_AARCH64) {
        Ok(loaded) => loaded,
        Err(error) => {
            let _ = writeln!(
                console,
                "# umode: ramdisk fail stage=load name={} err={} elf={}",
                item.name,
                error.name(),
                error.elf_code()
            );
            return false;
        }
    };
    if loaded.entry != item.base {
        let _ = writeln!(
            console,
            "PANIC: ramdisk: entry name={} = 0x{:x}, linker dat 0x{:x}",
            item.name, loaded.entry, item.base
        );
        return false;
    }
    // ---- 2) Stack U-mode **một trang** (VA trống kế tiếp bố cục VA của ảnh).
    let stack_bytes = match map_stack_unregistered(vs, item.stack_top, 1) {
        Ok(bytes) => bytes,
        Err(()) => {
            let _ = writeln!(
                console,
                "# umode: ramdisk fail stage=stack name={} top=0x{:x}",
                item.name, item.stack_top
            );
            return false;
        }
    };
    // Ảnh vừa map xong: `activate` để đường `eret` sau này chắc chắn dùng bảng vừa sửa.
    if vs.activate().is_err() {
        let _ = writeln!(console, "# umode: ramdisk fail stage=activate");
        return false;
    }
    ENTRY[HI_IDX].store(loaded.entry, Ordering::Release);
    BYTES[HI_IDX].store(item.bytes.len() as u64, Ordering::Release);
    ELF_PAGES[HI_IDX].store(loaded.pages as u64, Ordering::Release);
    STACK_PAGES[HI_IDX].store(stack_bytes / 0x1000, Ordering::Release);
    // ---- 3) Ngân sách frame **sau khi nạp** — số đo thật của arena, không phải lời khai.
    let used = vs.mmu().low().memory().frames_used() as u64;
    let total = vs.mmu().low().memory().frames_total() as u64;
    FRAMES_USED.store(used, Ordering::Release);
    FRAMES_TOTAL.store(total, Ordering::Release);
    let _ = writeln!(
        console,
        "# umode: ramdisk load name={} entry=0x{:x} bytes={} base=0x{:x} end=0x{:x} segs={} elf_pages={} stack_pages={} stack_top=0x{:x} frames_before={} frames_added={} frames_used={} frames_total={} frames_left={} ok=1",
        item.name,
        loaded.entry,
        item.bytes.len(),
        loaded.base,
        loaded.end,
        loaded.segments,
        loaded.pages,
        stack_bytes / 0x1000,
        item.stack_top,
        used_before,
        used.saturating_sub(used_before),
        used,
        total,
        total.saturating_sub(used),
    );
    true
}

// ---------------------------------------------------------------------------------------------
// pshell (kernel-mode): vòng lệnh `run <tên>` — gọi từ `pshell::done` (EL1, sau TAP 30)
// ---------------------------------------------------------------------------------------------

/// Bắt đầu pha ramdisk: in bảng **đo được** rồi chạy script [`SCRIPT`]. **Không trả về.**
pub fn pshell(console: &mut Console, all_before: bool) -> ! {
    CHAIN.store(all_before, Ordering::Release);
    let table = table_ok();
    let _ = writeln!(
        console,
        "# umode: ramdisk table entries={COUNT} names=hello,hi hello_bytes={} hi_bytes={} hello_pages={} hi_pages={} frames_used={} frames_total={} frames_left={} ranges_max={} ok={}",
        BYTES[HELLO_IDX].load(Ordering::Acquire),
        BYTES[HI_IDX].load(Ordering::Acquire),
        ELF_PAGES[HELLO_IDX].load(Ordering::Acquire) + STACK_PAGES[HELLO_IDX].load(Ordering::Acquire),
        ELF_PAGES[HI_IDX].load(Ordering::Acquire) + STACK_PAGES[HI_IDX].load(Ordering::Acquire),
        FRAMES_USED.load(Ordering::Acquire),
        FRAMES_TOTAL.load(Ordering::Acquire),
        frames_left(),
        userload::MAX_USER_RANGES,
        u8::from(table),
    );
    // **KT-443** (`D2-313`, mốc 2b) — cấp **TCB riêng** cho tác vụ `run` + chạy ca âm **có tên**
    // (`Retype` từ Untyped 256 B ⇒ `NotEnoughMemory`, không PANIC) **trước** khi script chạy lệnh
    // đầu. Không cấp được ⇒ in lỗi **có tên** rồi dừng đỏ (`finish(false)`), **không** chạy tiếp
    // với TCB pha core (đó đúng là giới hạn của mốc 2a mà mốc 2b phải bỏ).
    if !crate::sched2b::setup(console) {
        let _ = writeln!(
            console,
            "# umode: sched fail stage=setup ok=0 — dừng đỏ (không chạy với TCB pha core)"
        );
        crate::pshell::finish(console, false)
    }
    crate::sched2b::schedule(console)
}

/// Điểm **về EL1h** sau `Exit` của probe `KT-432a`: ghi nhận TAP 35 đã xanh (`all`) rồi **vào lại
/// vòng lập lịch** (`sched2b`), nơi tác vụ `run` cấp lệnh kế của script.
pub fn continue_after_probe(console: &mut Console, all: bool) -> ! {
    CHAIN.store(all, Ordering::Release);
    crate::sched2b::schedule(console)
}

/// `true` ⇔ chuỗi bằng chứng **trước** pha ramdisk (TAP 1..35) xanh — điều kiện của TAP 36/37.
pub fn chain_ok() -> bool {
    CHAIN.load(Ordering::Acquire)
}

/// `true` ⇔ script [`SCRIPT`] đã cấp hết lệnh (không còn lệnh nào để chạy).
pub fn script_exhausted() -> bool {
    NEXT_CMD.load(Ordering::Acquire) >= SCRIPT.len()
}

/// Cấp **một** lệnh kế của script (`None` ⇔ hết) — mỗi lệnh chạy đúng một lần.
pub fn next_command() -> Option<&'static str> {
    let index = NEXT_CMD.fetch_add(1, Ordering::AcqRel);
    SCRIPT.get(index).copied()
}

/// In echo `pshell> <lệnh>` rồi thực thi **một** lệnh; lệnh chạy được chương trình thì `eret`
/// (không trả về), lệnh lỗi in mã **có tên** rồi trả về để vòng lặp cấp lệnh kế.
pub fn enter_command(console: &mut Console, line: &'static str) {
    let _ = writeln!(console, "pshell> {line}");
    execute(console, line);
}

/// In **tổng** của pha ramdisk + phát TAP 36 đúng **một** lần; trả `ok` (kernel đọc).
pub fn finish_phase(console: &mut Console) -> bool {
    // **`KT-453`** — ba dải user của pha này **đã chết** (ba chương trình đều đã `Exit`): giải
    // phóng để pha IPC **tái dùng** ô, **không** nới `MAX_USER_RANGES` (D2-72 cấm nới ngưỡng).
    let used_before = userload::ranges_used();
    let mut freed = 0u64;
    let mut index = 0usize;
    while index < DEAD_RANGES.len() {
        if userload::release_range(DEAD_RANGES[index]) {
            freed += 1;
        }
        index += 1;
    }
    let used_after = userload::ranges_used();
    RANGES_FREED.store(freed, Ordering::Release);
    let _ = writeln!(
        console,
        "# umode: ramdisk summary runs={} neg={} table={} chain={} frames_left={} ranges_freed={freed} ranges_before={used_before} ranges_used={used_after} ranges_max={} ok_ranges={}",
        RUN_N.load(Ordering::Acquire),
        NEG_N.load(Ordering::Acquire),
        u8::from(table_ok()),
        u8::from(CHAIN.load(Ordering::Acquire)),
        frames_left(),
        userload::MAX_USER_RANGES,
        u8::from(freed == DEAD_RANGES.len() as u64),
    );
    let passed = tap(console, TAP_NO, "umode: ramdisk run", tap_ok());
    CHAIN.load(Ordering::Acquire) && passed
}

/// Một lệnh của pshell: `run <tên>` (không tham số khác). Lỗi ⇒ in `ok=0 err=<tên>` và **đi
/// tiếp**; chạy được chương trình ⇒ `eret` (không trả về).
fn execute(console: &mut Console, line: &'static str) {
    let mut parts = line.split(' ').filter(|part| !part.is_empty());
    let Some(command) = parts.next() else {
        print_error(console, "", CmdError::MissingName);
        return;
    };
    if command != "run" {
        print_error(console, command, CmdError::UnknownCommand);
        return;
    }
    let Some(name) = parts.next() else {
        print_error(console, "", CmdError::MissingName);
        return;
    };
    if parts.next().is_some() {
        print_error(console, name, CmdError::UnknownCommand);
        return;
    }
    match lookup(name) {
        Ok(index) => start_named(console, index),
        Err(error) => print_error(console, name, error),
    }
}

/// In lỗi **có tên** của lệnh `run` — không PANIC (người dùng gõ sai tên là chuyện thường).
fn print_error(console: &mut Console, name: &str, error: CmdError) {
    if error == CmdError::NoSuchProgram {
        NEG_N.fetch_add(1, Ordering::AcqRel);
    }
    let _ = writeln!(
        console,
        "# umode: ramdisk run name={} ok=0 err={}",
        if name.is_empty() { "-" } else { name },
        error.name()
    );
}

/// Chọn được tên trong bảng ⇒ in dòng `cmd=run` **có số đo** rồi chạy đúng chương trình ấy.
/// Trả về khi mục chưa nạp (lỗi **có tên**); chạy được chương trình thì `eret` (không trả về).
fn start_named(console: &mut Console, index: usize) {
    let item = &ITEMS[index];
    let entry = ENTRY[index].load(Ordering::Acquire);
    let bytes = BYTES[index].load(Ordering::Acquire);
    let pages =
        ELF_PAGES[index].load(Ordering::Acquire) + STACK_PAGES[index].load(Ordering::Acquire);
    if entry == 0 {
        print_error(console, item.name, CmdError::NotLoaded);
        return;
    }
    let _ = writeln!(
        console,
        "# umode: ramdisk cmd=run name={} entry=0x{:x} bytes={} pages={} stack_top=0x{:x} frames_left={} ok=1",
        item.name,
        entry,
        bytes,
        pages,
        item.stack_top,
        frames_left(),
    );
    // `hello` là probe `KT-432a`: nó có module bằng chứng riêng (TAP 35) và điểm về
    // `probe_done` → `continue_after_probe`. **Cùng** TCB riêng của tác vụ `run`, **cùng** loader.
    if index == HELLO_IDX {
        crate::elfprobe::start(console, CHAIN.load(Ordering::Acquire))
    }
    start(console, index)
}

/// `true` ⇔ **mọi** mục của bảng đã nạp với số đo hợp lệ (TAP 36 chỉ xanh khi hàm này `true`).
fn table_ok() -> bool {
    let mut index = 0;
    while index < COUNT {
        let entry = ENTRY[index].load(Ordering::Acquire);
        let bytes = BYTES[index].load(Ordering::Acquire);
        let elf_pages = ELF_PAGES[index].load(Ordering::Acquire);
        let stack_pages = STACK_PAGES[index].load(Ordering::Acquire);
        if entry == 0
            || bytes == 0
            || elf_pages == 0
            || stack_pages == 0
            || bytes != ITEMS[index].bytes.len() as u64
        {
            return false;
        }
        index += 1;
    }
    true
}

/// `true` ⇔ TAP 36 xanh: bảng đủ 2 mục, ca âm **có tên** đã chạy, `hi` chạy sạch, TAP 35 xanh.
fn tap_ok() -> bool {
    table_ok()
        && NEG_N.load(Ordering::Acquire) >= 1
        && RUN_N.load(Ordering::Acquire) >= 1
        && RUN_OK.load(Ordering::Acquire)
        && CHAIN.load(Ordering::Acquire)
}

// ---------------------------------------------------------------------------------------------
// Chạy một chương trình theo tên — `eret` xuống EL0, **không trả về**
// ---------------------------------------------------------------------------------------------

/// `eret` xuống EL0 tại `entry` của mục `index`, SP = `stack_top`. **Không trả về.**
fn start(console: &mut Console, index: usize) {
    let item = &ITEMS[index];
    let entry = ENTRY[index].load(Ordering::Acquire);
    // **KT-443** (`D2-313`, mốc 2b) — tác vụ `run` chạy trên **TCB riêng** do `sched2b` cấp
    // (`Untyped.Retype` + `Tcb.Configure(cspace?)`), **không** dùng lại TCB pha core. Thiếu TCB
    // ⇒ lỗi **có tên** rồi để vòng lặp cấp lệnh kế (không PANIC, không mượn TCB khác).
    let Some(tcb) = crate::sched2b::run_tcb() else {
        let _ = writeln!(
            console,
            "# umode: ramdisk exec name={} ok=0 err=NoRunTcb",
            item.name
        );
        return;
    };
    let started = core_bridge::with_machine(|m: &mut Machine| -> Result<(), KError> {
        if matches!(m.tcb_state(tcb)?, TcbState::Inactive) {
            m.start_tcb(tcb)?;
        }
        m.transition_tcb(tcb, NonReadyTarget::Running { hart: 0 })
    });
    if started.is_err() {
        let _ = writeln!(console, "PANIC: ramdisk: khong chay duoc TCB {}", item.name);
        debug_halt(3)
    }
    PUTS.store(0, Ordering::Release);
    CLOCK_N.store(0, Ordering::Release);
    CLOCK1.store(0, Ordering::Release);
    CLOCK2.store(0, Ordering::Release);
    EXIT_CODE.store(NO_U64, Ordering::Release);
    CUR_TCB.store(tcb, Ordering::Release);
    CURRENT_INDEX.store(index, Ordering::Release);
    PHASE.store(Phase::Active as u32, Ordering::Release);
    let _ = writeln!(
        console,
        "# umode: ramdisk exec name={} entry=0x{:x} sp=0x{:x} mode=EL0t tcb={tcb} tcb_source=run",
        item.name, entry, item.stack_top
    );
    // **KT-418** — một cửa của ngữ cảnh FPU: gắn + khôi phục đúng TCB (khe đã hợp lệ ở pha trước).
    asm::fpu::bind_current(tcb);
    asm::fpu::restore_current();
    asm::eret_to_el0(entry, item.stack_top, spsr_el0())
}

/// Ghi bằng chứng của một syscall trong pha ramdisk — gọi từ handler `svc` sau `dispatch`.
///
/// Ngoài pha này là no-op (không ảnh hưởng pha core/K5/shell/probe).
pub fn observe(nr: u64, result: &SyscallReturn) {
    if !active() {
        return;
    }
    match nr {
        SYS_DEBUG_PUT_STR => {
            if result.error == 0 {
                PUTS.fetch_add(1, Ordering::Relaxed);
            }
        }
        SYS_CLOCK_READ => {
            if result.error == 0 {
                match CLOCK_N.fetch_add(1, Ordering::AcqRel) {
                    0 => CLOCK1.store(result.value, Ordering::Release),
                    1 => CLOCK2.store(result.value, Ordering::Release),
                    _ => {}
                }
            }
        }
        _ => {}
    }
}

/// Hook `Exit` của pha ramdisk: ghi mã thoát, đóng pha, trả điểm về EL1h ([`ramdisk_done`]).
pub fn after_exit(code: u64) -> Option<u64> {
    if !active() {
        return None;
    }
    EXIT_CODE.store(code, Ordering::Release);
    PHASE.store(Phase::Done as u32, Ordering::Release);
    Some(ramdisk_done as *const () as u64)
}

/// `true` ⇔ lần chạy vừa rồi của `hi` đạt **mọi** điều kiện đo được (kernel đọc, không tin EL0).
fn run_ok(puts: u64, clock1: u64, clock2: u64, exit: u64, state: Option<TcbState>) -> bool {
    puts >= 2 && clock1 != 0 && clock2 >= clock1 && exit == 0 && state == Some(TcbState::Inactive)
}

/// Điểm về **EL1h** sau `Exit` của chương trình ramdisk: in bằng chứng **theo khuôn nghiệm thu**
/// (`# umode: ramdisk run name=… bytes=… pages=… ok=1`) rồi quay lại pshell (lệnh kế / TAP).
#[no_mangle]
pub extern "C" fn ramdisk_done() -> ! {
    let mut console = Console;
    RUN_N.fetch_add(1, Ordering::AcqRel);
    let index = CURRENT_INDEX.load(Ordering::Acquire);
    let item = &ITEMS[index];
    let entry = ENTRY[index].load(Ordering::Acquire);
    let bytes = BYTES[index].load(Ordering::Acquire);
    let pages =
        ELF_PAGES[index].load(Ordering::Acquire) + STACK_PAGES[index].load(Ordering::Acquire);
    let puts = PUTS.load(Ordering::Acquire);
    let clock1 = CLOCK1.load(Ordering::Acquire);
    let clock2 = CLOCK2.load(Ordering::Acquire);
    let exit = EXIT_CODE.load(Ordering::Acquire);
    let tcb = CUR_TCB.load(Ordering::Acquire);
    let state = core_bridge::with_machine(|m: &mut Machine| {
        if tcb == NO_OBJ {
            None
        } else {
            m.tcb_state(tcb).ok()
        }
    });
    let ok = run_ok(puts, clock1, clock2, exit, state);
    if !ok {
        RUN_OK.store(false, Ordering::Release);
    }
    let _ = writeln!(
        &mut console,
        "# umode: ramdisk run name={} bytes={} pages={} entry=0x{:x} exit={} puts={} clock1={} clock2={} tcb={} frames_left={} ok={}",
        item.name,
        bytes,
        pages,
        entry,
        exit,
        puts,
        clock1,
        clock2,
        state_name(state),
        frames_left(),
        u8::from(ok),
    );
    crate::sched2b::schedule(&mut console)
}

/// Chỉ số mục đang chạy — để [`ramdisk_done`] đọc đúng mục (không đoán theo tên).
static CURRENT_INDEX: AtomicUsize = AtomicUsize::new(HI_IDX);

/// Tên trạng thái `TCB` cho log — **cùng bộ chữ** mà `pshell::done`/`elfprobe::probe_done` in.
fn state_name(state: Option<TcbState>) -> &'static str {
    match state {
        Some(TcbState::Inactive) => "Inactive",
        Some(TcbState::Running { .. }) => "Running",
        Some(_) => "other",
        None => "none",
    }
}
