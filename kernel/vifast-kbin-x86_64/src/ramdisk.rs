// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-452** (`D2-314`) — **mốc 2a** parity x86_64: **ramdisk hai chương trình** trong ảnh +
//! lệnh `run <tên>` của đường shell (`shellpath`) chọn chương trình, chạy ở **CPL3** rồi **quay
//! lại** chuỗi kiểm sau `Exit` (không halt cả máy).
//!
//! # "Ramdisk" ở đây là gì (và **không** là gì)
//!
//! Chưa có FS/block trên đường kiểm x86_64 (`KT-432c` mốc 2b mới là dịch vụ `fs` thật), nên
//! "ramdisk" là **một bảng tĩnh trong ảnh kernel**: [`ITEMS`] = `{tên, bytes, VA liên kết, đỉnh
//! stack}` với **hai** mục do `build.rs` sinh (`vifast-kbuild`, cùng nguồn `v2/user/programs/`):
//!
//! | tên | ELF | VA | vai trò |
//! |---|---|---|---|
//! | `hello` | `elfprobe.elf` | `0x7040_0000` | probe của `KT-432b` (TAP 44) |
//! | `hi` | `hi.elf` | `0x7080_0000` | chương trình **thứ hai** (TAP 45) |
//!
//! Cả hai được **nạp thật** bằng `userload::load_elf` (cùng loader với K5, D2-26):
//! `hello` do [`crate::elfprobe::load`] nạp (đoạn `# umode: elf load`), `hi` do [`load`] nạp
//! (`# umode: ramdisk load`). Cả hai vào **cùng một `VSpace`** — nơi **duy nhất** còn
//! `&mut VSpace` là `elfprobe::load`, trước lần `iretq` đầu tiên.
//!
//! # Vì sao nạp **trước** nhưng chạy **theo tên** ở pha sau
//!
//! Sau lần `iretq` đầu tiên **không còn `&mut VSpace`** (nó sống trên khung `elfprobe::run`), và
//! `VSpace` không nằm trong static nào — đưa nó vào static cần `UnsafeCell`/`unsafe`, thứ bị cấm
//! (0 `unsafe` mới). Vì vậy mốc 2a tách đúng hai nửa, y hệt bản mẫu aarch64 (`KT-432c`):
//!
//! 1. **nạp** (map trang, đo `bytes`/`elf_pages`/`stack_pages`, ngân sách frame) — `elfprobe::load`;
//! 2. **chọn + chạy** theo tên — vòng lệnh `run <tên>` của [`start`], chỉ đọc bảng rồi `iretq`.
//!
//! Chạy theo tên **không** cần `&mut VSpace`: bảng trang vẫn còn nguyên (`CR3` của probe được giữ
//! ở `elfprobe::probe_root()`), nên chỉ cần nạp lại `CR3` rồi `iretq` xuống `entry` với
//! `RSP = stack_top`. Đây là giới hạn **có tên** của mốc 2a: nạp-động-theo-tên thuộc mốc 2b (khi
//! có `fs` + `exec` thay ảnh, tức có `VSpace` mới).
//!
//! # Lệnh `run <tên>` trên đường shell: quay lại **sau** `Exit`
//!
//! Chuỗi kiểm x86_64 không có pshell riêng: pha shell (`shellpath::finish`) gọi
//! `elfprobe::run` (TAP 44), rồi `elfprobe::done` gọi [`start`] — **đó** là "đường shell" mà mốc
//! 2a nói tới. Vòng lệnh [`SCRIPT`] (`run hello` → `run nosuch` → `run hi`) chạy **tuần tự**:
//! mỗi `Exit` của chương trình CPL3 vào [`dispatch`] ⇒ in bằng chứng `# umode: ramdisk run …` rồi
//! [`step`] cấp lệnh kế. Hết script ⇒ TAP 45 rồi **trả chuỗi boot** về
//! [`crate::bootchain::run`] (PCI/SMP/TLB + core-SMP + marker + halt) — máy **không** halt ở đây,
//! đúng yêu cầu "quay lại shellpath sau `Exit`".
//!
//! # Ca âm **có tên**, không PANIC
//!
//! `run <tên-lạ>` (script dùng `nosuch`) phải in `# umode: ramdisk run name=nosuch ok=0
//! err=NoSuchProgram` rồi **đi tiếp** script — không `PANIC`, không halt. TAP 45 chỉ xanh khi ca
//! âm ấy đã xảy ra **và** `hi` chạy sạch **và** TAP 44 (probe) trước đó xanh.
//!
//! # Bất biến
//!
//! - **0 `unsafe`**, **0 `unwrap`**, không nới `MAX_*`: `hi` dùng **1** trang stack + ELF 2 trang;
//!   `MAX_USER_RANGES = 8` chỉ bị tiêu `4` ô (ELF + stack của mỗi chương trình).
//! - **0 byte ELF trùng** trong ảnh: `hello` lấy **cùng** `include_bytes!` với probe
//!   ([`HELLO`] là nguồn duy nhất — `elfprobe::ELF` trỏ vào đây, không nhúng lần hai).
//! - **`KT-459`** (`D2-318`, mốc 2b) — TCB: tác vụ `run` chạy trên **TCB + CSpace riêng** do
//!   `sched2b::setup` cấp (`Untyped.Retype` + `Tcb.Configure(cspace?)`), **không** mượn TCB pha
//!   probe/shell (bằng chứng `run_tcb != core_tcb`); **không** nới `MAX_TCBS`. TAP 45 giữ nguyên,
//!   mốc 2b chỉ thêm TAP 46 (`sched2b`) sau khi shell resume CPL3.

use core::fmt::Write;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use vifast_core::syscall::{SyscallOutcome, SyscallReturn};
use vifast_core::{KError, Machine, NonReadyTarget, ObjId, TcbState};
use vifast_plat_x86_64::asm;
use vifast_plat_x86_64::bootmem::BootArena;
use vifast_plat_x86_64::core_bridge;
use vifast_plat_x86_64::syscall_env::{self, X86_64Env};
use vifast_plat_x86_64::tss;
use vifast_plat_x86_64::umode::{SyscallRet, USER_CS, USER_RFLAGS, USER_SS};
use vifast_plat_x86_64::userload;
use vifast_plat_x86_64::vspace::VSpace;

use crate::Console;

/// `e_machine` của x86-64 (`vifast_elf::parse` kiểm **trước** khi map) — hằng kiến trúc.
pub const EM_X86_64: u16 = 62;

/// VA **liên kết** của `hello` — trùng `Program::at(0x7040_0000)` trong `build.rs`.
pub const PROBE_VA: u64 = 0x7040_0000;
/// Đỉnh stack của `hello` — **một** trang `0x705F_F000..0x7060_0000` (`KT-432b`).
pub const PROBE_STACK_TOP: u64 = 0x7060_0000;
/// VA **liên kết** của `hi` — trùng `Program::at(0x7080_0000)` trong `build.rs`.
pub const HI_VA: u64 = 0x7080_0000;
/// Đỉnh stack của `hi` — **một** trang `0x7080_F000..0x7081_0000`, trong cùng vùng 2 MiB với ELF
/// của `hi` (một bảng trang lá, không thêm frame bảng trang).
pub const HI_STACK_TOP: u64 = 0x7081_0000;

/// Số trang stack của **mỗi** chương trình — một trang (yêu cầu mốc 2a: chương trình tối thiểu).
pub const STACK_PAGES: usize = 1;

/// Chỉ số của `hello` trong [`ITEMS`] (probe của `KT-432b`, TAP 44).
pub const HELLO_IDX: usize = 0;
/// Chỉ số của `hi` trong [`ITEMS`] (chương trình thứ hai, TAP 45).
pub const HI_IDX: usize = 1;
/// Số mục của ramdisk — **hai** chương trình (yêu cầu của mốc 2a).
pub const COUNT: usize = 2;

/// Số TAP của mốc 2a — TAP **cuối** của ảnh kiểm.
pub const TAP_NO: usize = 45;

/// ELF của `hello` — **một** nguồn cho cả bảng lẫn loader probe: probe không `include_bytes!`
/// lần thứ hai (không có bản sao byte nào trong ảnh).
pub const HELLO: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/elfprobe.elf"));
/// ELF của `hi` — chương trình thứ hai (`v2/user/programs/hi.rs`, cùng nguồn với aarch64).
pub const HI: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/hi.elf"));

/// Một mục của ramdisk: tên người dùng gõ (`run <tên>`) + ảnh ELF + chỗ đặt trong `VSpace`.
pub struct Item {
    /// Tên tra bảng (so **nguyên văn**, phân biệt hoa/thường).
    pub name: &'static str,
    /// Toàn bộ tệp ELF nhúng trong ảnh.
    pub bytes: &'static [u8],
    /// VA **liên kết** (`ET_EXEC`) — loader kiểm `entry` trùng đích danh giá trị này.
    pub base: u64,
    /// Đỉnh stack CPL3 (mọc xuống) của chương trình.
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

/// Script của đường shell cho pha ramdisk — mỗi dòng là **một** lệnh.
///
/// `run hello` chạy lại probe `KT-432b` **theo tên** (không nạp lại: trang của nó vẫn trong
/// `VSpace` của probe); `run nosuch` là ca âm **có tên** (`NoSuchProgram`, **không** PANIC);
/// `run hi` chạy chương trình thứ hai (TAP 45). Đây là đường chứng minh "chọn theo tên" thật:
/// cùng một lệnh, ba tên, hai ảnh khác nhau.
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
}

const NO_OBJ: u32 = u32::MAX;
const NO_U64: u64 = u64::MAX;

// ---- Số đo **lúc nạp** (kernel giữ; in ở dòng `# umode: ramdisk table` / `load`).
static ENTRY: [AtomicU64; COUNT] = [const { AtomicU64::new(0) }; COUNT];
static BYTES: [AtomicU64; COUNT] = [const { AtomicU64::new(0) }; COUNT];
static BASE: [AtomicU64; COUNT] = [const { AtomicU64::new(0) }; COUNT];
static END: [AtomicU64; COUNT] = [const { AtomicU64::new(0) }; COUNT];
static ELF_PAGES: [AtomicU64; COUNT] = [const { AtomicU64::new(0) }; COUNT];
static STACK_PAGES_MEASURED: [AtomicU64; COUNT] = [const { AtomicU64::new(0) }; COUNT];
static FRAMES_USED: AtomicU64 = AtomicU64::new(0);
static FRAMES_TOTAL: AtomicU64 = AtomicU64::new(0);

// ---- Trạng thái **lệnh** (`run <tên>`) và **bằng chứng** của các lần chạy.
static NEXT_CMD: AtomicUsize = AtomicUsize::new(0);
static CHAIN: AtomicBool = AtomicBool::new(false);
static NEG_N: AtomicU64 = AtomicU64::new(0);
static RUN_N: AtomicU64 = AtomicU64::new(0);
static RUN_OK: AtomicBool = AtomicBool::new(true);
static CURRENT_INDEX: AtomicUsize = AtomicUsize::new(HI_IDX);

static PHASE: AtomicU32 = AtomicU32::new(Phase::Idle as u32);
static BOOT_ROOT: AtomicU64 = AtomicU64::new(0);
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

/// `true` ⇔ pha ramdisk đang điều khiển CPL3 (handler `int 0x80` dùng để định tuyến).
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

extern "C" {
    /// Đỉnh stack kernel riêng cho đường vào từ CPL3 (`TSS.RSP0`) — **cùng** stack mà pha shell và
    /// probe dùng (một đường vào `int 0x80`, không mở cửa thứ hai).
    static __syscall_stack_top: u8;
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

/// Ngân sách frame còn lại của arena (đọc từ `BootArena` **lúc nạp** — không đoán, không hard-code).
pub fn frames_left() -> u64 {
    FRAMES_TOTAL
        .load(Ordering::Acquire)
        .saturating_sub(FRAMES_USED.load(Ordering::Acquire))
}

// ---------------------------------------------------------------------------------------------
// Nạp — `elfprobe::load` gọi khi **còn** `&mut VSpace`
// ---------------------------------------------------------------------------------------------

/// Ghi số đo của `hello` (do `elfprobe::load` nạp — **không** nạp lần hai, không nạp bản sao).
pub fn record_hello(loaded: &userload::Loaded, stack_bytes: u64) {
    ENTRY[HELLO_IDX].store(loaded.entry, Ordering::Release);
    BYTES[HELLO_IDX].store(HELLO.len() as u64, Ordering::Release);
    BASE[HELLO_IDX].store(loaded.base, Ordering::Release);
    END[HELLO_IDX].store(loaded.end, Ordering::Release);
    ELF_PAGES[HELLO_IDX].store(loaded.pages as u64, Ordering::Release);
    STACK_PAGES_MEASURED[HELLO_IDX].store(stack_bytes / 0x1000, Ordering::Release);
}

/// Nạp chương trình **thứ hai** (`hi`) + stack **một trang** từ bảng ramdisk vào `VSpace` của
/// probe.
///
/// Gọi **một lần** ở `elfprobe::load`, **sau** `elfprobe` đã nạp `hello` (và đăng ký dải user của
/// nó); trả `false` ⇔ loader/map lỗi — caller in `PANIC` có tên rồi dừng (không chạy với ảnh nửa
/// nạp).
pub fn load(vs: &mut VSpace<BootArena>, arena: &mut BootArena, console: &mut Console) -> bool {
    let item = &ITEMS[HI_IDX];
    // Số frame **trước** khi nạp mục này — để in được `frames_added` (số trang **thật** mà một lần
    // nạp tiêu: ELF + stack + bảng trang), không phải suy ra từ chênh lệch hai log khác pha.
    let used_before = arena.used() as u64;
    // ---- 1) Cùng loader với K5 và probe: **không** có parser ELF thứ hai (D2-26).
    let loaded = match userload::load_elf(vs, arena, item.bytes, EM_X86_64) {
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
    // ---- 2) Stack CPL3 **một trang** (VA trống kế tiếp bố cục VA của ảnh).
    let (stack_base, stack_bytes) =
        match userload::map_user_stack(vs, arena, item.stack_top, STACK_PAGES) {
            Ok(range) => range,
            Err(error) => {
                let _ = writeln!(
                    console,
                    "# umode: ramdisk fail stage=stack name={} top=0x{:x} err={}",
                    item.name,
                    item.stack_top,
                    error.name()
                );
                return false;
            }
        };
    ENTRY[HI_IDX].store(loaded.entry, Ordering::Release);
    BYTES[HI_IDX].store(item.bytes.len() as u64, Ordering::Release);
    BASE[HI_IDX].store(loaded.base, Ordering::Release);
    END[HI_IDX].store(loaded.end, Ordering::Release);
    ELF_PAGES[HI_IDX].store(loaded.pages as u64, Ordering::Release);
    STACK_PAGES_MEASURED[HI_IDX].store(stack_bytes / 0x1000, Ordering::Release);
    // ---- 3) Ngân sách frame **sau khi nạp** — số đo thật của arena, không phải lời khai.
    let used = arena.used() as u64;
    let total = arena.frames() as u64;
    FRAMES_USED.store(used, Ordering::Release);
    FRAMES_TOTAL.store(total, Ordering::Release);
    let _ = writeln!(
        console,
        "# umode: ramdisk load name={} entry=0x{:x} bytes={} base=0x{:x} end=0x{:x} segs={} elf_pages={} stack_pages={} stack_top=0x{:x} stack=0x{:x}+{} frames_before={} frames_added={} frames_used={} frames_total={} frames_left={} ok=1",
        item.name,
        loaded.entry,
        item.bytes.len(),
        loaded.base,
        loaded.end,
        loaded.segments,
        loaded.pages,
        stack_bytes / 0x1000,
        item.stack_top,
        stack_base,
        stack_bytes,
        used_before,
        used.saturating_sub(used_before),
        used,
        total,
        total.saturating_sub(used),
    );
    true
}

// ---------------------------------------------------------------------------------------------
// Đường shell: vòng lệnh `run <tên>` — gọi từ `elfprobe::done` (CPL0, sau TAP 44)
// ---------------------------------------------------------------------------------------------

/// Bắt đầu pha ramdisk: in bảng **đo được** rồi chạy script [`SCRIPT`]. **Không trả về.**
///
/// `chain` là kết luận của pha trước (TAP 44) — `false` thì TAP 45 không thể xanh dù mọi lệnh
/// `run` đúng (bằng chứng không được "quên" pha trước).
pub fn start(console: &mut Console, tcb: Option<ObjId>, chain: bool) -> ! {
    let boot_root = asm::read_cr3() & !0xFFF;
    BOOT_ROOT.store(boot_root, Ordering::Release);
    CHAIN.store(chain, Ordering::Release);
    let root = crate::elfprobe::probe_root();
    if root == 0 {
        let _ = writeln!(
            console,
            "PANIC: ramdisk: khong co CR3 cua pha probe (VSpace chua nap)"
        );
        asm::halt(3)
    }
    let table = table_ok();
    let _ = writeln!(
        console,
        "# umode: ramdisk table entries={COUNT} names=hello,hi hello_bytes={} hi_bytes={} hello_pages={} hi_pages={} frames_used={} frames_total={} frames_left={} ranges_max={} ok={}",
        BYTES[HELLO_IDX].load(Ordering::Acquire),
        BYTES[HI_IDX].load(Ordering::Acquire),
        ELF_PAGES[HELLO_IDX].load(Ordering::Acquire)
            + STACK_PAGES_MEASURED[HELLO_IDX].load(Ordering::Acquire),
        ELF_PAGES[HI_IDX].load(Ordering::Acquire)
            + STACK_PAGES_MEASURED[HI_IDX].load(Ordering::Acquire),
        FRAMES_USED.load(Ordering::Acquire),
        FRAMES_TOTAL.load(Ordering::Acquire),
        frames_left(),
        syscall_env::MAX_USER_RANGES,
        u8::from(table),
    );
    let Some(tcb) = tcb else {
        let _ = writeln!(
            console,
            "PANIC: umode: ramdisk khong co TCB pha shell de tai dung"
        );
        asm::halt(3)
    };
    // **KT-459** (`D2-318`, mốc 2b) — cấp **TCB + CSpace riêng** cho tác vụ `run` + chạy ca âm
    // `NotEnoughMemory` **trước** lệnh đầu; `core_tcb` = TCB mà mốc 2a mượn (pha probe), chỉ để
    // chứng minh `run_tcb != core_tcb`. Không cấp được ⇒ in lỗi **có tên** rồi dừng đỏ bằng thiếu
    // TAP 46 (không chạy tiếp với TCB pha core — đúng giới hạn mốc 2a mà mốc 2b phải bỏ).
    // Gọi **trước** `write_cr3(probe)` để `sched2b` chốt `CR3` gốc của ảnh (khôi phục sau mỗi pha).
    if !crate::sched2b::setup(console, Some(tcb)) {
        let _ = writeln!(console, "# umode: ramdisk fail stage=sched2b err=NoRunTcb");
    }
    // Bảng trang của probe vẫn còn nguyên: nạp lại `CR3` là **đủ** để chạy tiếp hai chương trình
    // trong bảng (cùng cửa sổ user mà `elfprobe::load` đã map). Không dựng `VSpace` thứ hai ⇒
    // không tiêu thêm frame bảng trang nào.
    asm::write_cr3(root);
    tss::set_rsp0(0, core::ptr::addr_of!(__syscall_stack_top) as u64);
    syscall_env::set_ipc_buffer_va(None);
    crate::sched2b::schedule(console)
}

/// Cấp **một** lệnh kế của script (`None` ⇔ hết) — mỗi lệnh chạy đúng một lần.
pub fn next_command() -> Option<&'static str> {
    let index = NEXT_CMD.fetch_add(1, Ordering::AcqRel);
    SCRIPT.get(index).copied()
}

/// `true` ⇔ chuỗi bằng chứng **trước** pha ramdisk (TAP 1..44) xanh — điều kiện của TAP 45.
pub fn chain_ok() -> bool {
    CHAIN.load(Ordering::Acquire)
}

/// `true` ⇔ script [`SCRIPT`] đã cấp hết lệnh (không còn lệnh nào để chạy).
pub fn script_exhausted() -> bool {
    NEXT_CMD.load(Ordering::Acquire) >= SCRIPT.len()
}

/// Một **bước** của vòng lập lịch `sched2b` (tác vụ `run`) — `Continue` ⇔ lệnh vừa rồi lỗi **có
/// tên** (đi tiếp); `Finished(ok)` ⇔ script hết, tổng + TAP 45 đã in (`ok` = kết luận TAP 45).
pub enum Step {
    /// Lệnh lỗi **có tên** đã in; cấp lệnh kế.
    Continue,
    /// Hết script; `ok` = [`tap_ok`] (TAP 45 đã phát trong [`finish_phase`]).
    Finished(bool),
}

/// Một bước của tác vụ `run`: cấp lệnh kế và thực thi; hết script ⇒ [`finish_phase`].
///
/// Chạy được chương trình thì `iretq` xuống CPL3 (**không trả về**) và quay lại qua [`done`];
/// lệnh lỗi **có tên** trả `Continue`; hết script trả `Finished`.
pub fn step(console: &mut Console) -> Step {
    match next_command() {
        Some(line) => {
            execute(console, line);
            Step::Continue
        }
        None => Step::Finished(finish_phase(console)),
    }
}

/// Một lệnh của đường shell: `run <tên>` (không tham số khác). Lỗi ⇒ in `ok=0 err=<tên>` và **đi
/// tiếp**; chạy được chương trình ⇒ `iretq` (không trả về).
fn execute(console: &mut Console, line: &'static str) {
    let _ = writeln!(console, "shellpath> {line}");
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
/// Trả về khi mục chưa nạp (lỗi **có tên**); chạy được chương trình thì `iretq` (không trả về).
fn start_named(console: &mut Console, index: usize) {
    let item = &ITEMS[index];
    let entry = ENTRY[index].load(Ordering::Acquire);
    let bytes = BYTES[index].load(Ordering::Acquire);
    let pages = ELF_PAGES[index].load(Ordering::Acquire)
        + STACK_PAGES_MEASURED[index].load(Ordering::Acquire);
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
    enter(console, index)
}

/// `iretq` xuống CPL3 tại `entry` của mục `index`, `RSP = stack_top`. **Không trả về.**
///
/// **`KT-459`** (`D2-318`, mốc 2b) — tác vụ `run` chạy trên **TCB riêng** do `sched2b` cấp
/// (`Untyped.Retype` + `Tcb.Configure(cspace?)`), **không** mượn TCB pha probe/shell. Thiếu TCB
/// ⇒ lỗi **có tên** rồi để vòng lặp cấp lệnh kế (không PANIC, không mượn TCB khác).
fn enter(console: &mut Console, index: usize) {
    let item = &ITEMS[index];
    let entry = ENTRY[index].load(Ordering::Acquire);
    let Some(tcb) = crate::sched2b::run_tcb() else {
        let _ = writeln!(
            console,
            "# umode: ramdisk exec name={} ok=0 err=NoRunTcb",
            item.name
        );
        return;
    };
    let (state_before, started) = core_bridge::with_machine(
        |m: &mut Machine| -> (Option<TcbState>, Result<(), KError>) {
            let before = m.tcb_state(tcb).ok();
            let result = (|| {
                if matches!(before, Some(TcbState::Inactive)) {
                    m.start_tcb(tcb)?;
                }
                m.transition_tcb(tcb, NonReadyTarget::Running { hart: 0 })
            })();
            (before, result)
        },
    );
    if let Err(error) = started {
        let _ = writeln!(
            console,
            "PANIC: ramdisk: khong chay duoc TCB name={} tcb={tcb} state={} err={}",
            item.name,
            state_name(state_before),
            error.id()
        );
        asm::halt(3)
    }
    PUTS.store(0, Ordering::Release);
    CLOCK_N.store(0, Ordering::Release);
    CLOCK1.store(0, Ordering::Release);
    CLOCK2.store(0, Ordering::Release);
    EXIT_CODE.store(NO_U64, Ordering::Release);
    CUR_TCB.store(tcb, Ordering::Release);
    CURRENT_INDEX.store(index, Ordering::Release);
    PHASE.store(Phase::Active as u32, Ordering::Release);
    // **KT-418** — một cửa của ngữ cảnh FPU: gắn + khôi phục đúng TCB (khe đã hợp lệ ở pha trước).
    vifast_plat_x86_64::asm::fpu::bind_current(tcb);
    vifast_plat_x86_64::asm::fpu::restore_current();
    let _ = writeln!(
        console,
        "# umode: ramdisk exec name={} entry=0x{:x} sp=0x{:x} cs=0x{USER_CS:x} ss=0x{USER_SS:x} rflags=0x{USER_RFLAGS:x} cr3=0x{:x} tcb={tcb}",
        item.name,
        entry,
        item.stack_top,
        crate::elfprobe::probe_root(),
    );
    asm::enter_user(entry, item.stack_top, USER_RFLAGS)
}

/// In **tổng** của pha ramdisk + phát TAP 45 đúng **một** lần; **không** tự chạy `bootchain` —
/// `sched2b::schedule` còn tác vụ `shell` (resume CPL3) trước khi trả chuỗi boot.
fn finish_phase(console: &mut Console) -> bool {
    // Trả `CR3` về cây gốc của ảnh **trước** khi chạm PCI/SMP (cùng bài học `KT-340b`).
    let boot_root = BOOT_ROOT.load(Ordering::Acquire);
    if boot_root != 0 {
        asm::write_cr3(boot_root);
    }
    let _ = writeln!(
        console,
        "# umode: ramdisk summary runs={} neg={} table={} chain={} frames_left={}",
        RUN_N.load(Ordering::Acquire),
        NEG_N.load(Ordering::Acquire),
        u8::from(table_ok()),
        u8::from(chain_ok()),
        frames_left(),
    );
    let ok = tap_ok();
    crate::check(console, TAP_NO, "umode: ramdisk run", ok);
    ok
}

/// `true` ⇔ **mọi** mục của bảng đã nạp với số đo hợp lệ (TAP 45 chỉ xanh khi hàm này `true`).
fn table_ok() -> bool {
    let mut index = 0;
    while index < COUNT {
        let entry = ENTRY[index].load(Ordering::Acquire);
        let bytes = BYTES[index].load(Ordering::Acquire);
        let elf_pages = ELF_PAGES[index].load(Ordering::Acquire);
        let stack_pages = STACK_PAGES_MEASURED[index].load(Ordering::Acquire);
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

/// `true` ⇔ TAP 45 xanh: bảng đủ 2 mục, ca âm **có tên** đã chạy, **cả hai** chương trình chạy
/// sạch, TAP 44 xanh.
fn tap_ok() -> bool {
    table_ok()
        && NEG_N.load(Ordering::Acquire) >= 1
        && RUN_N.load(Ordering::Acquire) >= COUNT as u64
        && RUN_OK.load(Ordering::Acquire)
        && chain_ok()
}

/// `true` ⇔ lần chạy vừa rồi đạt **mọi** điều kiện đo được (kernel đọc, không tin CPL3).
fn run_ok(puts: u64, clock1: u64, clock2: u64, exit: u64, state: Option<TcbState>) -> bool {
    puts >= 2 && clock1 != 0 && clock2 >= clock1 && exit == 0 && state == Some(TcbState::Inactive)
}

/// Tên trạng thái `TCB` cho log — **cùng bộ chữ** mà `elfprobe`/`shellpath` in.
fn state_name(state: Option<TcbState>) -> &'static str {
    match state {
        Some(TcbState::Inactive) => "Inactive",
        Some(TcbState::Ready) => "Ready",
        Some(TcbState::Running { .. }) => "Running",
        Some(_) => "Blocked",
        None => "none",
    }
}

// ---------------------------------------------------------------------------------------------
// Điểm về sau `Exit` — in bằng chứng rồi **quay lại** vòng lệnh (script tiếp tục)
// ---------------------------------------------------------------------------------------------

/// Điểm về **CPL0** sau `Exit` của một chương trình trong bảng: in bằng chứng **theo khuôn nghiệm
/// thu** (`# umode: ramdisk run name=… bytes=… pages=… exit=… ok=1`) rồi cấp lệnh kế / chốt TAP.
fn done(console: &mut Console, code: u64) -> ! {
    RUN_N.fetch_add(1, Ordering::AcqRel);
    let index = CURRENT_INDEX.load(Ordering::Acquire);
    let item = &ITEMS[index];
    let entry = ENTRY[index].load(Ordering::Acquire);
    let bytes = BYTES[index].load(Ordering::Acquire);
    let pages = ELF_PAGES[index].load(Ordering::Acquire)
        + STACK_PAGES_MEASURED[index].load(Ordering::Acquire);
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
    // `code` (tham số `Exit` của CPL3) chỉ là **tham chiếu**; `exit` đọc từ static kernel-side —
    // hai giá trị phải trùng nhau, lệch thì ghi đỏ (`exit=<static>` vẫn là nguồn của `ok`).
    let ok = run_ok(puts, clock1, clock2, exit, state) && code == exit;
    if !ok {
        RUN_OK.store(false, Ordering::Release);
    }
    PHASE.store(Phase::Idle as u32, Ordering::Release);
    let _ = writeln!(
        console,
        "# umode: ramdisk run name={} bytes={} pages={} entry=0x{:x} exit={} puts={} clock1={} clock2={} tcb={} state={} frames_left={} ok={}",
        item.name,
        bytes,
        pages,
        entry,
        exit,
        puts,
        clock1,
        clock2,
        tcb,
        state_name(state),
        frames_left(),
        u8::from(ok),
    );
    // **KT-459** — `Exit` của chương trình quay lại **vòng lập lịch** (`sched2b`), nơi tác vụ
    // `run` cấp lệnh kế; hết script thì tác vụ `shell` resume CPL3 rồi mới trả chuỗi boot.
    crate::sched2b::schedule(console)
}

// ---------------------------------------------------------------------------------------------
// Định tuyến `int 0x80` của pha ramdisk — gọi từ `umode::syscall_dispatch` khi [`active`]
// ---------------------------------------------------------------------------------------------

/// Ghi bằng chứng của một syscall **trong pha ramdisk** và trả kết quả cho stub `int 0x80`.
///
/// # Vì sao phải kiểm `cs`/`rip` ở đây
///
/// `cs`/`rip` là giá trị **CPU đẩy vào frame** khi `int 0x80` từ CPL3 — không phải hằng do chương
/// trình tự khai. Sai (gọi từ CPL0, hoặc `rip` ngoài cửa sổ của **chính** chương trình đang chạy)
/// ⇒ in lỗi **có tên** rồi `halt`: một "syscall từ ring 3" không đo được cửa vào thì không phải
/// bằng chứng. Cửa sổ lấy từ **số đo lúc nạp** (`base`/`end` của `userload::load_elf`), không
/// phải hằng ước lượng.
#[allow(clippy::too_many_arguments)]
pub fn dispatch(
    nr: u64,
    a0: u64,
    a1: u64,
    mi: u64,
    mr0: u64,
    mr1: u64,
    mr2: u64,
    mr3: u64,
    cs: u64,
    rip: u64,
) -> SyscallRet {
    let mut console = Console;
    vifast_plat_x86_64::irq::drain();
    let index = CURRENT_INDEX.load(Ordering::Acquire);
    let base = BASE[index].load(Ordering::Acquire);
    let end = END[index].load(Ordering::Acquire);
    if cs != u64::from(USER_CS) || rip < base || rip >= end {
        let _ = writeln!(
            console,
            "# umode: ramdisk BAD entry cs=0x{cs:x} rip=0x{rip:x} nr={nr} (can cs=0x{USER_CS:x} va=[0x{base:x},0x{end:x}))"
        );
        asm::halt(2)
    }
    let Some(tcb) = current() else {
        let _ = writeln!(
            console,
            "PANIC: umode: ramdisk int80 nr={nr} ngoai pha ramdisk (khong co TCB)"
        );
        asm::halt(2)
    };
    // **`[calling.x86_64]`** — ba syscall **gửi** có `args[1]` = `MessageInfo` (`rdx`) và
    // `args[2..6]` = MR0..MR3 (`r10`, `r8`, `r9`, `r12`); các syscall còn lại giữ
    // `args[0..5]` = `rdi, rsi, rdx, r10, r8, r9`. Hai chương trình của ramdisk chỉ gọi ba syscall
    // **không gửi**, nhưng ánh xạ phải **giống** đường shell/probe/core — một hợp đồng, không bản
    // thứ hai.
    let args = match nr {
        vifast_abi::SYS_CALL | vifast_abi::SYS_SEND | vifast_abi::SYS_NB_SEND => {
            [a0, mi, mr0, mr1, mr2, mr3]
        }
        _ => [a0, a1, mi, mr0, mr1, mr2],
    };
    let outcome = core_bridge::with_machine(|m: &mut Machine| {
        vifast_core::syscall::dispatch(m, tcb, 0, nr, args, &mut X86_64Env)
    });
    match outcome {
        SyscallOutcome::Return(result) => {
            observe(nr, &result);
            SyscallRet {
                error: result.error,
                value: result.value,
            }
        }
        SyscallOutcome::Exit { code } => {
            // Tác vụ dừng: lưu `xmm0..xmm15`/`st0..st7` + `mxcsr` vào khe của TCB (eager —
            // x86_64 không có bit bẩn phần cứng tương đương `sstatus.FS`).
            vifast_plat_x86_64::asm::fpu::save_current();
            EXIT_CODE.store(code, Ordering::Release);
            let _ = writeln!(
                console,
                "# umode: ramdisk exit name={} code={code} nr={nr}",
                ITEMS[index].name
            );
            done(&mut console, code)
        }
        SyscallOutcome::Halt { code } => {
            let _ = writeln!(console, "# umode: ramdisk halt code={code} nr={nr}");
            asm::halt(code as u32)
        }
        SyscallOutcome::Switched { state } => {
            // Hai chương trình trên không `Wait`/`Recv` (ba syscall trên không chặn) ⇒ một
            // `Switched` ở đây là lỗi logic, không được `iretq` tiếp.
            let _ = writeln!(
                console,
                "PANIC: umode: ramdisk Switched ngoai mo hinh moc 2a (nr={nr} state=0x{:x})",
                state.index()
            );
            asm::halt(2)
        }
    }
}

/// Ghi bằng chứng của một syscall **trong pha ramdisk** — đếm của kernel, không phải lời khai
/// CPL3. Ngoài pha này không được gọi (dispatch chỉ chạy khi [`active`]).
fn observe(nr: u64, result: &SyscallReturn) {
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

const _: () = assert!(PROBE_VA & 0xFFF == 0);
const _: () = assert!(PROBE_STACK_TOP & 0xFFF == 0);
const _: () = assert!(HI_VA & 0xFFF == 0);
const _: () = assert!(HI_STACK_TOP & 0xFFF == 0);
// Hai ảnh cách nhau 4 MiB trong cùng cửa sổ user — một segment mọc thêm không thể đè ảnh kế.
const _: () = assert!(HI_VA - PROBE_VA == 0x40_0000);
const _: () = assert!(PROBE_STACK_TOP < HI_VA);
const _: () = assert!(HI_STACK_TOP > HI_VA);
