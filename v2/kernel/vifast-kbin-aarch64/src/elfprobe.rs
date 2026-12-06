// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-432a** (`D2-296`) — **mốc 1** của parity aarch64: nạp **một** ELF người dùng và chạy nó ở
//! **EL0** với **ba** syscall (`DebugPutStr`, `ClockRead`, `Exit`).
//!
//! # Vì sao vẫn cần tệp này khi đã có `userload`/K5
//!
//! `vifast_plat_aarch64::userload` (KT-339) đã có loader ELF và đường K5 dùng nó cho
//! `procsrv`/`shell`/`echo`. Mốc 1 đòi một **đường đo hẹp, độc lập**: **một** chương trình tối
//! thiểu, **một trang** stack, **ba** syscall, và bằng chứng kernel-side cho **từng** syscall —
//! không trộn với IPC/ring/shell. Nhờ vậy khi parity hỏng, log chỉ đúng một chỗ để đọc.
//!
//! # Điều được đo (kernel đọc, không tin lời EL0)
//!
//! - **Nạp**: `userload::load_elf` trả `entry`/`segs`/`pages` **thật** của ELF trong ảnh; 3 ca âm
//!   (magic hỏng, sai `e_machine`, rỗng) phải bị **cùng** loader từ chối với mã **có tên**
//!   (`BadMagic` 2, `WrongMachine` 20, `TooSmall` 1) **trước** khi map trang nào.
//! - **`DebugPutStr`**: `dispatch` trả `value == len` ⇒ `PUTS` tăng; đếm ở đây là đếm của kernel.
//! - **`ClockRead`**: hai giá trị `now_ns()` của nền tảng (`CNTPCT_EL0`/`CNTFRQ_EL0`) do kernel giữ
//!   — TAP chỉ xanh khi `clock1 != 0` và `clock2 >= clock1`.
//! - **`Exit`**: mã thoát + trạng thái `TCB` (phải `Inactive`) đọc từ `Machine`.
//!
//! # TCB: TCB **riêng** của tác vụ `run` (mốc 2b), không mượn TCB pha core
//!
//! Mốc 1 (`KT-432a`) dùng lại TCB pha core (`coretest::current_tcb`, đã `Exit` ⇒ `Inactive`) —
//! giới hạn có tên ghi ở `KT-432c`. **Mốc 2b** (`KT-443`, `D2-313`) chạy probe này trên **TCB
//! riêng** do `crate::sched2b::setup` cấp (`Untyped.Retype` + `Tcb.Configure(cspace?)`);
//! `start_tcb` + `Running` lại trên TCB đó sau mỗi `Exit`, **không** nới `MAX_TCBS`.
//!
//! # Giới hạn đã biết (thẳng, không giấu)
//!
//! - ELF **nhúng** bằng `include_bytes!` — chưa đọc từ đĩa/ramdisk (mốc 2 = `KT-432c`).
//! - **Một** chương trình, **một** trang stack, **không** IPC: chưa phải "dịch vụ U-mode thật".
//! - Không `exec` thay ảnh: VSpace/Machine giữ nguyên từ pha core.

use core::fmt::Write;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use vifast_core::syscall::SyscallReturn;
use vifast_core::{KError, Machine, NonReadyTarget, ObjId, TcbState};
use vifast_plat_aarch64::bootmem::SharedBootMemory;
use vifast_plat_aarch64::core_bridge;
use vifast_plat_aarch64::umode::spsr_el0;
use vifast_plat_aarch64::userload;
use vifast_plat_aarch64::vspace::VSpace;
use vifast_plat_aarch64::{asm, debug_halt};

use crate::{tap, Console};

/// `e_machine` của AArch64 (`vifast_elf` so **trước** khi map) — hằng kiến trúc, không phải số đo.
const EM_AARCH64: u16 = 183;
/// `e_machine` của RISC-V — dùng cho ca âm "sai kiến trúc" (ELF thật khai 183, kỳ vọng 243).
const EM_RISCV: u16 = 243;

/// Số hiệu syscall đọc từ nguồn **sinh** của ABI (`spec/abi.toml`), không chép tay (D2-11).
const SYS_CLOCK_READ: u64 = vifast_abi::SYS_CLOCK_READ;
/// `DebugPutStr` — nguồn sinh như trên.
const SYS_DEBUG_PUT_STR: u64 = vifast_abi::SYS_DEBUG_PUT_STR;

/// Chương trình probe — **một** nguồn byte: bảng "ramdisk" của `KT-432c` (`crate::ramdisk`)
/// giữ `include_bytes!` duy nhất cho cả hai chương trình. Mốc 1 chưa có FS/đĩa nên ảnh nhúng là
/// nguồn duy nhất; mốc 2a (`KT-432c`) biến nó thành **mục `hello` của bảng** để lệnh
/// `run <tên>` chọn được, thay vì hai bản sao byte trong ảnh.
const ELF: &[u8] = crate::ramdisk::HELLO;

/// VA **liên kết** của probe — **một** nguồn với `Program::at(0x7160_0000)` trong `build.rs`
/// (`crate::ramdisk::PROBE_VA`). Kiểm đích danh để một thay đổi linker script không lặng lẽ đổi
/// bằng chứng.
const PROBE_BASE: u64 = crate::ramdisk::PROBE_VA;
/// Đỉnh stack U-mode của probe — **một** trang 4 KiB (`0x7000_D000..0x7000_E000`), khác mọi VA
/// đã dùng (phase 1 `0x7000_1000`, IPC buffer `0x7000_2000`, K5 stack `0x7000_A000..C000`).
const PROBE_STACK_TOP: u64 = crate::ramdisk::PROBE_STACK_TOP;
/// Số trang stack của probe — **một** (yêu cầu mốc 1).
const STACK_PAGES: usize = 1;

/// Số TAP của ca này — TAP **cuối** của ảnh kiểm (`TAP_TESTS` trong `main.rs`).
pub const TAP_NO: usize = 35;

/// Mã `ElfError` **kỳ vọng** của ba ca âm (nguồn: `vifast-elf`, ổn định theo `elf_code`).
const WANT_BAD_MAGIC: u8 = 2;
const WANT_WRONG_MACHINE: u8 = 20;
const WANT_TOO_SMALL: u8 = 1;

/// ELF header rỗng 64 B — magic sai ⇒ `vifast_elf::parse` phải trả `BadMagic` (2) **trước** khi
/// đọc program header (nên không map trang nào: ca âm không tiêu frame).
static BAD_MAGIC: [u8; 64] = [0u8; 64];

/// Pha của probe (số ổn định để in log).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Idle = 0,
    Active = 1,
    Done = 2,
}

const NO_OBJ: u32 = u32::MAX;
const NO_U64: u64 = u64::MAX;

static PHASE: AtomicU32 = AtomicU32::new(Phase::Idle as u32);
static CUR_TCB: AtomicU32 = AtomicU32::new(NO_OBJ);
/// `true` ⇔ mọi TAP **trước** probe đã xanh (`pshell::done` truyền vào).
static ALL_BEFORE: AtomicBool = AtomicBool::new(false);

// ---- Số đo của **lần nạp** (kernel giữ; in ở `# umode: elf load`).
static ENTRY: AtomicU64 = AtomicU64::new(0);
static BYTES: AtomicU64 = AtomicU64::new(0);
static SEGS: AtomicU64 = AtomicU64::new(0);
static PAGES: AtomicU64 = AtomicU64::new(0);
static NEG_MAGIC: AtomicU64 = AtomicU64::new(NO_U64);
static NEG_MACHINE: AtomicU64 = AtomicU64::new(NO_U64);
static NEG_EMPTY: AtomicU64 = AtomicU64::new(NO_U64);

// ---- Số đo của **pha chạy** (kernel đọc từ kết quả `dispatch`, không tin mã thoát).
static PUTS: AtomicU64 = AtomicU64::new(0);
static CLOCK_N: AtomicU32 = AtomicU32::new(0);
static CLOCK1: AtomicU64 = AtomicU64::new(0);
static CLOCK2: AtomicU64 = AtomicU64::new(0);
static EXIT_CODE: AtomicU64 = AtomicU64::new(NO_U64);

/// `true` ⇔ probe đang điều khiển U-mode (handler `svc` dùng để định tuyến).
pub fn active() -> bool {
    PHASE.load(Ordering::Acquire) == Phase::Active as u32
}

/// TCB hiện hành của probe (`None` ⇔ ngoài pha probe).
pub fn current() -> Option<ObjId> {
    if !active() {
        return None;
    }
    let tcb = CUR_TCB.load(Ordering::Acquire);
    (tcb != NO_OBJ).then_some(tcb)
}

// ---------------------------------------------------------------------------------------------
// Nạp — gọi từ `high_entry` khi **còn** `&mut VSpace` (sau `eret` không map được nữa)
// ---------------------------------------------------------------------------------------------

/// Mã lỗi `ElfError` mà loader trả cho một ELF **phải bị từ chối**; `u8::MAX` ⇔ loader **nhận**
/// (nguy hiểm: caller PANIC có tên và dừng, không chạy tiếp).
fn reject_code(vs: &mut VSpace<SharedBootMemory>, bytes: &[u8], machine: u16) -> u8 {
    match userload::load_elf(vs, bytes, machine) {
        Err(error) => error.elf_code(),
        Ok(_) => u8::MAX,
    }
}

/// Nạp probe + stack **một trang** vào `vs`; chạy 3 ca âm **trước** (cùng loader, cùng VSpace).
///
/// Trả `false` ⇔ ELF hỏng-mà-vẫn-được-nhận, hoặc nạp/map lỗi — caller in `PANIC` rồi dừng
/// (fail-loud; không chạy tiếp với chương trình nửa nạp).
pub fn load(vs: &mut VSpace<SharedBootMemory>, console: &mut Console) -> bool {
    // ---- 1) Ba ca âm: magic hỏng / sai `e_machine` / rỗng. Cả ba bị `vifast-elf` từ chối
    // **trước** vòng map segment, nên không frame nào bị tiêu và VSpace không đổi.
    let neg_magic = reject_code(vs, &BAD_MAGIC, EM_AARCH64);
    let neg_machine = reject_code(vs, ELF, EM_RISCV);
    let neg_empty = reject_code(vs, &[], EM_AARCH64);
    NEG_MAGIC.store(u64::from(neg_magic), Ordering::Release);
    NEG_MACHINE.store(u64::from(neg_machine), Ordering::Release);
    NEG_EMPTY.store(u64::from(neg_empty), Ordering::Release);
    if neg_magic != WANT_BAD_MAGIC
        || neg_machine != WANT_WRONG_MACHINE
        || neg_empty != WANT_TOO_SMALL
    {
        let _ = writeln!(
            console,
            "PANIC: umode: ca am ELF khong bi tu choi dung (magic={neg_magic} can {WANT_BAD_MAGIC}, machine={neg_machine} can {WANT_WRONG_MACHINE}, empty={neg_empty} can {WANT_TOO_SMALL})"
        );
        return false;
    }

    // ---- 2) ELF tốt: **cùng** loader với K5 (không có parser thứ hai, D2-26).
    // Số frame **trước** lần nạp này — in `frames_added` (ELF + stack + bảng trang **thật**) để
    // phép đo "mỗi lần nạp tiêu bao nhiêu trang" không phải suy từ hai log khác pha.
    let frames_before = vs.mmu().low().memory().frames_used() as u64;
    let loaded = match userload::load_elf(vs, ELF, EM_AARCH64) {
        Ok(loaded) => loaded,
        Err(error) => {
            let _ = writeln!(
                console,
                "# umode: elf fail stage=load err={} elf={}",
                error.name(),
                error.elf_code()
            );
            return false;
        }
    };
    if loaded.entry != PROBE_BASE {
        let _ = writeln!(
            console,
            "PANIC: umode: entry probe=0x{:x} nhung linker dat 0x{PROBE_BASE:x}",
            loaded.entry
        );
        return false;
    }

    // ---- 3) Stack U-mode: **một** trang 4 KiB, mọc xuống từ `PROBE_STACK_TOP`.
    let (stack_base, stack_bytes) = match userload::map_user_stack(vs, PROBE_STACK_TOP, STACK_PAGES)
    {
        Ok(range) => range,
        Err(error) => {
            let _ = writeln!(
                console,
                "# umode: elf fail stage=stack err={}",
                error.name()
            );
            return false;
        }
    };
    // Ảnh mới map xong: `activate` để đường `eret` sau này chắc chắn dùng bảng vừa sửa.
    if vs.activate().is_err() {
        let _ = writeln!(console, "# umode: elf fail stage=activate");
        return false;
    }

    ENTRY.store(loaded.entry, Ordering::Release);
    BYTES.store(ELF.len() as u64, Ordering::Release);
    SEGS.store(loaded.segments as u64, Ordering::Release);
    PAGES.store(loaded.pages as u64, Ordering::Release);
    // **KT-432c** (`D2-309`, mốc 2a) — ghi số đo vào **bảng ramdisk** (`hello` = mục 0): lệnh
    // `run hello` đọc đúng các số này; không nạp lần hai, không có bản sao byte trong ảnh.
    crate::ramdisk::record_hello(&loaded, stack_bytes);
    let _ = writeln!(
        console,
        "# umode: elf load src=image entry=0x{:x} bytes={} base=0x{:x} end=0x{:x} segs={} pages={} stack=0x{:x}+{} frames_before={} frames_added={} frames_used={} neg_magic={} neg_machine={} neg_empty={} ok=1",
        loaded.entry,
        ELF.len(),
        loaded.base,
        loaded.end,
        loaded.segments,
        loaded.pages,
        stack_base,
        stack_bytes,
        frames_before,
        (vs.mmu().low().memory().frames_used() as u64).saturating_sub(frames_before),
        vs.mmu().low().memory().frames_used(),
        neg_magic,
        neg_machine,
        neg_empty,
    );
    true
}

// ---------------------------------------------------------------------------------------------
// Chạy — gọi từ `pshell::done` (EL1, sau TAP 34); `eret` xuống EL0, **không trả về**
// ---------------------------------------------------------------------------------------------

/// `eret` xuống EL0 tại entry probe, SP = [`PROBE_STACK_TOP`]. **Không trả về.**
///
/// `spsr_el0()` (mask `DAIF` đủ) là **cố ý**: mốc 1 không cần UART IRQ trong pha này, và mọi trap
/// của probe phải là `svc` (`EC=0x15` từ EL0) — một ngắt chen vào sẽ làm log nhiễu mà không thêm
/// bằng chứng nào.
pub fn start(console: &mut Console, all_before: bool) -> ! {
    let entry = ENTRY.load(Ordering::Acquire);
    if entry == 0 {
        let _ = writeln!(console, "PANIC: umode: probe chua nap (entry=0)");
        debug_halt(3)
    }
    // **KT-443** (`D2-313`, mốc 2b) — cả ba lệnh `run <tên>` (kể cả probe `hello`) chạy trên
    // **TCB riêng** do `sched2b` cấp; TCB pha core không còn được mượn ở pha này.
    let Some(tcb) = crate::sched2b::run_tcb() else {
        let _ = writeln!(
            console,
            "PANIC: umode: khong co TCB rieng cua tac vu run (sched2b)"
        );
        debug_halt(3)
    };
    let started = core_bridge::with_machine(|m: &mut Machine| -> Result<(), KError> {
        if matches!(m.tcb_state(tcb)?, TcbState::Inactive) {
            m.start_tcb(tcb)?;
        }
        m.transition_tcb(tcb, NonReadyTarget::Running { hart: 0 })
    });
    if started.is_err() {
        let _ = writeln!(console, "PANIC: umode: khong chay duoc TCB probe");
        debug_halt(3)
    }
    ALL_BEFORE.store(all_before, Ordering::Release);
    PUTS.store(0, Ordering::Release);
    CLOCK_N.store(0, Ordering::Release);
    CLOCK1.store(0, Ordering::Release);
    CLOCK2.store(0, Ordering::Release);
    EXIT_CODE.store(NO_U64, Ordering::Release);
    CUR_TCB.store(tcb, Ordering::Release);
    PHASE.store(Phase::Active as u32, Ordering::Release);
    let _ = writeln!(
        console,
        "# umode: exec eret entry=0x{entry:x} sp=0x{PROBE_STACK_TOP:x} mode=EL0t tcb={tcb}"
    );
    // **KT-418** — một cửa của ngữ cảnh FPU: gắn + khôi phục đúng TCB (khe mới hợp lệ).
    asm::fpu::bind_current(tcb);
    asm::fpu::restore_current();
    asm::eret_to_el0(entry, PROBE_STACK_TOP, spsr_el0())
}

/// Ghi bằng chứng của một syscall **trong pha probe** — gọi từ handler `svc` sau `dispatch`.
///
/// Ngoài pha probe là no-op (nên không ảnh hưởng các pha khác của ảnh kiểm).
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

/// Hook `Exit` của pha probe: ghi mã thoát, đóng pha, trả **điểm về EL1h** (`probe_done`).
pub fn after_exit(code: u64) -> Option<u64> {
    if !active() {
        return None;
    }
    EXIT_CODE.store(code, Ordering::Release);
    PHASE.store(Phase::Done as u32, Ordering::Release);
    Some(probe_done as *const () as u64)
}

/// `true` ⇔ **mọi** điều kiện đo được của mốc 1 đúng (TAP 35 chỉ xanh khi hàm này `true`).
fn probe_ok() -> bool {
    let entry = ENTRY.load(Ordering::Acquire);
    let bytes = BYTES.load(Ordering::Acquire);
    let segs = SEGS.load(Ordering::Acquire);
    let pages = PAGES.load(Ordering::Acquire);
    let puts = PUTS.load(Ordering::Acquire);
    let clock1 = CLOCK1.load(Ordering::Acquire);
    let clock2 = CLOCK2.load(Ordering::Acquire);
    let exit = EXIT_CODE.load(Ordering::Acquire);
    entry == PROBE_BASE
        && bytes > 0
        && segs >= 1
        && pages >= 1
        && puts >= 2
        && clock1 != 0
        && clock2 >= clock1
        && exit == 0
        && NEG_MAGIC.load(Ordering::Acquire) == u64::from(WANT_BAD_MAGIC)
        && NEG_MACHINE.load(Ordering::Acquire) == u64::from(WANT_WRONG_MACHINE)
        && NEG_EMPTY.load(Ordering::Acquire) == u64::from(WANT_TOO_SMALL)
}

/// Điểm về **EL1h** sau `Exit` của probe: in bằng chứng + TAP 35 rồi chuyển sang `pshell::finish`.
#[no_mangle]
pub extern "C" fn probe_done() -> ! {
    let mut console = Console;
    let ok = probe_ok();
    let _ = writeln!(
        &mut console,
        "# umode: exec entry=0x{:x} bytes={} segs={} clock={} ok={}",
        ENTRY.load(Ordering::Acquire),
        BYTES.load(Ordering::Acquire),
        SEGS.load(Ordering::Acquire),
        CLOCK2.load(Ordering::Acquire),
        u8::from(ok),
    );
    let _ = writeln!(
        &mut console,
        "# umode: exec probe pages={} stack_top=0x{:x} puts={} clock1={} clock2={} exit={} neg_magic={} neg_machine={} neg_empty={}",
        PAGES.load(Ordering::Acquire),
        PROBE_STACK_TOP,
        PUTS.load(Ordering::Acquire),
        CLOCK1.load(Ordering::Acquire),
        CLOCK2.load(Ordering::Acquire),
        EXIT_CODE.load(Ordering::Acquire),
        NEG_MAGIC.load(Ordering::Acquire),
        NEG_MACHINE.load(Ordering::Acquire),
        NEG_EMPTY.load(Ordering::Acquire),
    );
    let passed = tap(
        &mut console,
        TAP_NO,
        "umode: elf exec (DebugPutStr+Clock+Exit)",
        ok,
    );
    let all = ALL_BEFORE.load(Ordering::Acquire) && passed;
    // **KT-432c** (`D2-309`, mốc 2a) — TAP 35 xong thì **quay lại pshell** (không halt máy):
    // vòng lệnh `run <tên>` của `ramdisk` chạy tiếp (`run nosuch` → `run hi`) rồi mới
    // `finish`/halt. Nhờ vậy phép đo "chạy chương trình **theo tên**" có chỗ đứng trên cùng
    // một TCB pha core mà không cần scheduler.
    crate::ramdisk::continue_after_probe(&mut console, all)
}
