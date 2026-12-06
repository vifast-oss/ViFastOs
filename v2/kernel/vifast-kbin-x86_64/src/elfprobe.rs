// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-432b** (`D2-296`) — **mốc 1** của parity x86_64 (đối xứng `KT-432a` của aarch64): nạp
//! **một** ELF người dùng và chạy nó ở **ring 3** (CPL3) với **ba** syscall (`DebugPutStr`,
//! `ClockRead`, `Exit`).
//!
//! # Vì sao cần tệp này khi đã có `shellpath`/K5
//!
//! `vifast_plat_x86_64::userload` (KT-341) đã có loader ELF và đường shell dùng nó cho
//! `shell`/`procsrv`. Mốc 1 đòi một **đường đo hẹp, độc lập**: **một** chương trình tối thiểu,
//! **một trang** stack, **ba** syscall, và bằng chứng kernel-side cho **từng** syscall — không
//! trộn với IPC/ring/ps/kill của shell. Nhờ vậy khi parity hỏng, log chỉ đúng một chỗ để đọc.
//!
//! # Điều được đo (kernel đọc, không tin lời CPL3)
//!
//! - **Nạp**: `userload::load_elf` trả `entry`/`segs`/`pages` **thật** của ELF trong ảnh; **ba**
//!   ca âm ELF (magic hỏng, sai `e_machine`, rỗng) phải bị **cùng** loader từ chối với mã **có
//!   tên** (`BadMagic` 2, `WrongMachine` 20, `TooSmall` 1) **trước** khi map trang nào.
//! - **`DebugPutStr`**: `dispatch` trả `value == len` ⇒ `PUTS` tăng; đếm ở đây là đếm của kernel.
//! - **`ClockRead`**: hai giá trị `now_ns()` của `SyscallEnv` nền tảng (PIT **kênh 2** —
//!   `timebase::PitClock`, không phải TSC) do kernel giữ — TAP chỉ xanh khi `clock1 != 0` và
//!   `clock2 >= clock1`.
//! - **`Exit`**: mã thoát + trạng thái `TCB` (phải `Inactive`) đọc từ `Machine`.
//! - **Vào từ CPL3**: `cs` của frame `int 0x80` do **CPU** đẩy phải là [`USER_CS`] (`0x23`) và
//!   `rip` phải nằm trong cửa sổ mã probe — hai đại lượng **đo**, không phải hằng tự khai.
//!
//! # TCB: **dùng lại** TCB của pha shell (mốc 1 **không** tạo tiến trình)
//!
//! Mốc 1 không có `exec` thay ảnh và không có process-create: nó chạy **một** tác vụ CPL3 tại
//! một thời điểm trên "kernel là scheduler tuần tự" (cùng mô hình `KT-432a`/`KT-339`). Vì vậy
//! TCB của pha shell (`ktest`, đã `Exit` ⇒ `Inactive`) được `start_tcb` + `Running` lại —
//! **không** cấp TCB mới, **không** nới `MAX_TCBS`. Đây là giới hạn có tên của mốc 1, ghi ở
//! `KT-432c`.
//!
//! # **KT-452** — mốc 2a nối tiếp pha này (`run <tên>`, bảng **hai** chương trình)
//!
//! Mốc 1 chạy **một** ELF và kết thúc bằng `bootchain::run`. Mốc 2a (`KT-452`) nối **giữa**
//! `Exit`: [`load`] nạp thêm chương trình **thứ hai** của bảng ramdisk (`hi`, cùng `VSpace`) rồi
//! [`done`] trao quyền cho [`crate::ramdisk::start`] — pha đó chạy script `run hello` → `run
//! nosuch` → `run hi` (mỗi chương trình một lần `iretq`), in `# umode: ramdisk run …` và TAP 45,
//! rồi mới trả chuỗi boot về `bootchain::run`. Bảng số đo + lệnh `run` ở `src/ramdisk.rs`.
//!
//! # Giới hạn đã biết (thẳng, không giấu)
//!
//! - ELF **nhúng** bằng `include_bytes!` — chưa đọc từ đĩa/ramdisk (mốc 2 = `KT-432c`).
//! - **Một** chương trình, **một** trang stack, **không** IPC: chưa phải "dịch vụ U-mode thật".
//! - Không `exec` thay ảnh: VSpace/Machine giữ nguyên từ các pha trước.
//! - VSpace của probe **không** map trang IPC buffer của shell (ba syscall trên không đọc/ghi
//!   trang ấy) — `set_ipc_buffer_va(None)` để hook không đọc VA không tồn tại.

use core::fmt::Write;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use vifast_core::syscall::{SyscallOutcome, SyscallReturn};
use vifast_core::{KError, Machine, NonReadyTarget, ObjId, TcbState};
use vifast_plat_x86_64::asm;
use vifast_plat_x86_64::bootmem::BootArena;
use vifast_plat_x86_64::core_bridge;
use vifast_plat_x86_64::syscall_env::{self, X86_64Env};
use vifast_plat_x86_64::umode::{SyscallRet, USER_CS, USER_RFLAGS, USER_SS};
use vifast_plat_x86_64::userload;
use vifast_plat_x86_64::vspace::VSpace;

use crate::Console;

/// `e_machine` của x86-64 (`vifast_elf` so **trước** khi map) — hằng kiến trúc, không phải số đo.
const EM_X86_64: u16 = 62;
/// `e_machine` của RISC-V — dùng cho ca âm "sai kiến trúc" (ELF thật khai 62, kỳ vọng 243).
const EM_RISCV: u16 = 243;

/// Số hiệu syscall đọc từ nguồn **sinh** của ABI (`spec/abi.toml`), không chép tay (D2-11).
const SYS_CLOCK_READ: u64 = vifast_abi::SYS_CLOCK_READ;
/// `DebugPutStr` — nguồn sinh như trên.
const SYS_DEBUG_PUT_STR: u64 = vifast_abi::SYS_DEBUG_PUT_STR;

/// Chương trình probe do `build.rs` biên dịch (`Program::new("elfprobe.rs", "elfprobe.elf", …)`)
/// rồi nhúng **tạm** vào ảnh kiểm. Mốc 1 chưa có FS/đĩa nên `include_bytes!` là nguồn duy nhất.
///
/// **KT-452** — byte của probe nằm ở **một** chỗ: bảng ramdisk ([`crate::ramdisk::HELLO`]). Nhờ
/// vậy `hello` vừa là mục `0` của `run <tên>`, vừa là ELF của pha probe, mà ảnh **không** có bản
/// sao byte nào (cùng khuôn `KT-432c` của aarch64).
const ELF: &[u8] = crate::ramdisk::HELLO;

/// VA **liên kết** của probe — trùng `Program::at(0x7040_0000)` trong `build.rs`. Kiểm đích danh
/// để một thay đổi linker script không lặng lẽ đổi bằng chứng.
const PROBE_BASE: u64 = crate::ramdisk::PROBE_VA;
/// Đỉnh stack CPL3 của probe — **một** trang 4 KiB (`0x705F_F000..0x7060_0000`), nằm trong
/// `userload::USER_WINDOW_BASE..USER_WINDOW_END` và **trên** mọi segment của probe.
const PROBE_STACK_TOP: u64 = crate::ramdisk::PROBE_STACK_TOP;
/// Số trang stack của probe — **một** (yêu cầu mốc 1).
const STACK_PAGES: usize = 1;
/// Nhãn VSpace của probe (`VSpace::create` ghi nó vào log chẩn đoán, không phải danh tính).
const VSPACE_ID: u16 = 4;

/// Số TAP của ca này — TAP **cuối** của ảnh kiểm (`TAP_TESTS` trong `main.rs`).
pub const TAP_NO: usize = 44;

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
}

const NO_OBJ: u32 = u32::MAX;
const NO_U64: u64 = u64::MAX;

static PHASE: AtomicU32 = AtomicU32::new(Phase::Idle as u32);
static CUR_TCB: AtomicU32 = AtomicU32::new(NO_OBJ);

// ---- Số đo của **lần nạp** (kernel giữ; in ở `# umode: elf load`).
static ENTRY: AtomicU64 = AtomicU64::new(0);
static BYTES: AtomicU64 = AtomicU64::new(0);
static SEGS: AtomicU64 = AtomicU64::new(0);
static PAGES: AtomicU64 = AtomicU64::new(0);
static ROOT: AtomicU64 = AtomicU64::new(0);
static BOOT_ROOT: AtomicU64 = AtomicU64::new(0);
static STACK_BASE: AtomicU64 = AtomicU64::new(0);
static STACK_BYTES: AtomicU64 = AtomicU64::new(0);
static NEG_MAGIC: AtomicU64 = AtomicU64::new(NO_U64);
static NEG_MACHINE: AtomicU64 = AtomicU64::new(NO_U64);
static NEG_EMPTY: AtomicU64 = AtomicU64::new(NO_U64);

// ---- Số đo của **pha chạy** (kernel đọc từ kết quả `dispatch`, không tin mã thoát).
static SYSCALLS: AtomicU64 = AtomicU64::new(0);
static BAD_ENTRY: AtomicU64 = AtomicU64::new(0);
static PUTS: AtomicU64 = AtomicU64::new(0);
static CLOCK_N: AtomicU32 = AtomicU32::new(0);
static CLOCK1: AtomicU64 = AtomicU64::new(0);
static CLOCK2: AtomicU64 = AtomicU64::new(0);
static EXIT_CODE: AtomicU64 = AtomicU64::new(NO_U64);
static EXIT_SEEN: AtomicBool = AtomicBool::new(false);

/// `true` ⇔ probe đang điều khiển CPL3 (handler `int 0x80` dùng để định tuyến).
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

extern "C" {
    /// Đỉnh stack kernel riêng cho đường vào từ CPL3 (`TSS.RSP0`) — **cùng** stack mà pha shell
    /// dùng (một đường vào `int 0x80`, không mở cửa thứ hai).
    static __syscall_stack_top: u8;
}

// ---------------------------------------------------------------------------------------------
// Chạy — gọi từ `shellpath::finish` (CPL0, sau TAP 40): nạp ELF rồi `iretq` xuống CPL3
// ---------------------------------------------------------------------------------------------

/// Chạy **toàn bộ** mốc 1: nạp ELF probe + stack một trang (**và** chương trình thứ hai của
/// ramdisk — `KT-452`), in bằng chứng nạp, rồi `iretq` xuống CPL3. **Không trả về** — `Exit` của
/// probe quay lại [`done`] (điểm về CPL0), rồi pha **ramdisk** (`KT-452`) chạy `run <tên>` và
/// cuối cùng `bootchain::run` chạy nốt chuỗi boot rồi in marker + halt.
///
/// Gọi từ `shellpath::finish` — ngay sau TAP 40 và **trước** mọi pha dựng lại `Machine`
/// (`dispatch`/`coresmp` gọi `core_bridge::init`): TCB mà pha shell để lại (`Inactive`) chỉ còn
/// sống tới đó. VSpace của probe tiêu **7** frame arena (`hello` 2 ELF + 1 stack + 4 bảng trang);
/// `hi` của `KT-452` tiêu thêm **4** (2 ELF + 1 stack + 1 bảng trang lá) nên `BOOT_ARENA_FRAMES`
/// đã nâng 64 → 80 (đo được: chuỗi boot cũ dùng **64/64** frame; xem `bootpt.rs`).
///
/// Mọi lỗi bố cục/nạp/TCB là `PANIC` **có tên** (fail-loud; không chạy tiếp với chương trình
/// nửa nạp và không `halt` mù).
pub fn run(console: &mut Console, tcb: Option<ObjId>) -> ! {
    if !load(console) {
        asm::halt(3)
    }
    let Some(tcb) = tcb else {
        let _ = writeln!(
            console,
            "PANIC: umode: exec khong co TCB pha shell de tai dung"
        );
        asm::halt(3)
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
            "PANIC: umode: exec khong chay duoc TCB probe={tcb} state={} err={}",
            state_name(state_before),
            error.id()
        );
        asm::halt(3)
    }
    let entry = ENTRY.load(Ordering::Acquire);
    if entry != PROBE_BASE {
        let _ = writeln!(
            console,
            "PANIC: umode: exec entry probe=0x{entry:x} nhung can 0x{PROBE_BASE:x}"
        );
        asm::halt(3)
    }
    // Stack kernel cho `int 0x80` từ CPL3: **cùng** `__syscall_stack_top` mà `umode::run`/
    // `shellpath` đã đặt — một cửa vào, không cửa thứ hai.
    vifast_plat_x86_64::tss::set_rsp0(0, core::ptr::addr_of!(__syscall_stack_top) as u64);
    syscall_env::set_ipc_buffer_va(None);
    PUTS.store(0, Ordering::Release);
    SYSCALLS.store(0, Ordering::Release);
    BAD_ENTRY.store(0, Ordering::Release);
    CLOCK_N.store(0, Ordering::Release);
    CLOCK1.store(0, Ordering::Release);
    CLOCK2.store(0, Ordering::Release);
    EXIT_CODE.store(NO_U64, Ordering::Release);
    EXIT_SEEN.store(false, Ordering::Release);
    CUR_TCB.store(tcb, Ordering::Release);
    // **KT-418** — một cửa của ngữ cảnh FPU: gắn + khôi phục đúng TCB (khe mới hợp lệ).
    let _ = vifast_plat_x86_64::asm::fpu::enable_fpu();
    vifast_plat_x86_64::asm::fpu::bind_current(tcb);
    vifast_plat_x86_64::asm::fpu::restore_current();
    PHASE.store(Phase::Active as u32, Ordering::Release);
    let _ = writeln!(
        console,
        "# umode: exec iretq entry=0x{entry:x} sp=0x{PROBE_STACK_TOP:x} cs=0x{USER_CS:x} ss=0x{USER_SS:x} rflags=0x{USER_RFLAGS:x} cr3=0x{:x} tcb={tcb}",
        ROOT.load(Ordering::Acquire),
    );
    asm::enter_user(entry, PROBE_STACK_TOP, USER_RFLAGS)
}

/// Nạp probe + stack **một trang** vào VSpace **riêng** của probe; chạy **ba** ca âm ELF **trước**
/// (cùng loader, cùng arena).
///
/// Trả `false` ⇔ ELF hỏng-mà-vẫn-được-nhận, hoặc nạp/map lỗi — caller in `PANIC` rồi dừng.
fn load(console: &mut Console) -> bool {
    let Some(mut arena) = BootArena::new(
        crate::bootpt::arena_base(),
        crate::bootpt::arena_frames(),
        crate::bootpt::arena_next(),
    ) else {
        let _ = writeln!(console, "PANIC: umode: exec arena bang trang khong hop le");
        return false;
    };
    let mut vs = match VSpace::create(VSPACE_ID, arena) {
        Ok(vs) => vs,
        Err(error) => {
            let _ = writeln!(console, "PANIC: umode: exec tao VSpace loi {error:?}");
            return false;
        }
    };
    // **Bỏ dải user của pha trước**: chúng trỏ VA trong VSpace đã chết (hoặc không map ở đây).
    // Loader đăng ký lại đúng dải của probe — hook `put_str` vẫn fail-closed (không mở cả không
    // gian địa chỉ).
    syscall_env::reset_user_ranges();

    // ---- 1) Ba ca âm: magic hỏng / sai `e_machine` / rỗng. Cả ba bị `vifast-elf` từ chối
    // **trước** vòng map segment, nên không frame nào bị tiêu và VSpace không đổi.
    let neg_magic = reject_code(&mut vs, &mut arena, &BAD_MAGIC, EM_X86_64);
    let neg_machine = reject_code(&mut vs, &mut arena, ELF, EM_RISCV);
    let neg_empty = reject_code(&mut vs, &mut arena, &[], EM_X86_64);
    NEG_MAGIC.store(u64::from(neg_magic), Ordering::Release);
    NEG_MACHINE.store(u64::from(neg_machine), Ordering::Release);
    NEG_EMPTY.store(u64::from(neg_empty), Ordering::Release);
    if neg_magic != WANT_BAD_MAGIC
        || neg_machine != WANT_WRONG_MACHINE
        || neg_empty != WANT_TOO_SMALL
    {
        let _ = writeln!(
            console,
            "PANIC: umode: exec ca am ELF khong bi tu choi dung (magic={neg_magic} can {WANT_BAD_MAGIC}, machine={neg_machine} can {WANT_WRONG_MACHINE}, empty={neg_empty} can {WANT_TOO_SMALL})"
        );
        return false;
    }

    // ---- 2) ELF tốt: **cùng** loader với shell (không có parser thứ hai, D2-26).
    let loaded = match userload::load_elf(&mut vs, &mut arena, ELF, EM_X86_64) {
        Ok(loaded) => loaded,
        Err(error) => {
            let _ = writeln!(
                console,
                "# umode: exec fail stage=load err={} elf={}",
                error.name(),
                error.elf_code()
            );
            return false;
        }
    };
    if loaded.entry != PROBE_BASE {
        let _ = writeln!(
            console,
            "PANIC: umode: exec entry probe=0x{:x} nhung linker dat 0x{PROBE_BASE:x}",
            loaded.entry
        );
        return false;
    }

    // ---- 3) Stack CPL3: **một** trang 4 KiB, mọc xuống từ `PROBE_STACK_TOP`.
    let (stack_base, stack_bytes) =
        match userload::map_user_stack(&mut vs, &mut arena, PROBE_STACK_TOP, STACK_PAGES) {
            Ok(range) => range,
            Err(error) => {
                let _ = writeln!(
                    console,
                    "# umode: exec fail stage=stack err={}",
                    error.name()
                );
                return false;
            }
        };
    // ---- 4) **KT-452** (`D2-314`, mốc 2a) — chương trình **thứ hai** của ramdisk (`hi`) vào
    // **cùng** `VSpace`: đây là nơi **duy nhất** còn `&mut VSpace`, nên bảng hai chương trình
    // phải nạp xong **trước** lần `iretq` đầu tiên (pha `run <tên>` chỉ còn `CR3` + bảng số đo).
    // `record_hello` ghi số đo của `hello` **từ chính lần nạp này** — không nạp lần hai.
    crate::ramdisk::record_hello(&loaded, stack_bytes);
    if !crate::ramdisk::load(&mut vs, &mut arena, console) {
        return false;
    }
    // Ảnh mới map xong: `activate` để đường `iretq` sau này chắc chắn dùng bảng vừa sửa.
    let boot_root = vs.boot_root();
    vs.activate();

    ENTRY.store(loaded.entry, Ordering::Release);
    BYTES.store(ELF.len() as u64, Ordering::Release);
    SEGS.store(loaded.segments as u64, Ordering::Release);
    PAGES.store(loaded.pages as u64, Ordering::Release);
    ROOT.store(vs.root(), Ordering::Release);
    BOOT_ROOT.store(boot_root, Ordering::Release);
    STACK_BASE.store(stack_base, Ordering::Release);
    STACK_BYTES.store(stack_bytes, Ordering::Release);
    let _ = writeln!(
        console,
        "# umode: elf load src=image entry=0x{:x} bytes={} base=0x{:x} end=0x{:x} segs={} pages={} stack=0x{:x}+{} cr3=0x{:x} frames={}/{} neg_magic={} neg_machine={} neg_empty={} ok=1",
        loaded.entry,
        ELF.len(),
        loaded.base,
        loaded.end,
        loaded.segments,
        loaded.pages,
        stack_base,
        stack_bytes,
        vs.root(),
        arena.used(),
        arena.frames(),
        neg_magic,
        neg_machine,
        neg_empty,
    );
    true
}

/// Mã lỗi `ElfError` mà loader trả cho một ELF **phải bị từ chối**; `u8::MAX` ⇔ loader **nhận**
/// (nguy hiểm: caller PANIC có tên và dừng, không chạy tiếp).
fn reject_code(
    vs: &mut VSpace<BootArena>,
    arena: &mut BootArena,
    bytes: &[u8],
    machine: u16,
) -> u8 {
    match userload::load_elf(vs, arena, bytes, machine) {
        Err(error) => error.elf_code(),
        Ok(_) => u8::MAX,
    }
}

/// Điểm về **CPL0** sau `Exit` của probe: in bằng chứng + TAP **44** rồi trả chuỗi boot về
/// `bootchain::run` (PCI/SMP/TLB + core-SMP + marker + halt) — khuôn `KT-432a`:
/// `probe_done` → `pshell::finish`.
fn done(console: &mut Console, code: u64) -> ! {
    EXIT_CODE.store(code, Ordering::Release);
    EXIT_SEEN.store(true, Ordering::Release);
    PHASE.store(Phase::Idle as u32, Ordering::Release);
    // VSpace của probe đã xong: trả `CR3` về cây gốc của ảnh **trước** khi chạm PCI/net (identity
    // map + MMIO), đúng khuôn `umode`/`shellpath`.
    let boot_root = BOOT_ROOT.load(Ordering::Acquire);
    if boot_root != 0 {
        asm::write_cr3(boot_root);
    }
    let tcb = CUR_TCB.load(Ordering::Acquire);
    let state = core_bridge::with_machine(|m: &mut Machine| {
        if tcb == NO_OBJ {
            None
        } else {
            m.tcb_state(tcb).ok()
        }
    });
    let ok = probe_ok(state);
    let _ = writeln!(
        console,
        "# umode: exec entry=0x{:x} bytes={} segs={} clock={} ok={}",
        ENTRY.load(Ordering::Acquire),
        BYTES.load(Ordering::Acquire),
        SEGS.load(Ordering::Acquire),
        CLOCK2.load(Ordering::Acquire),
        u8::from(ok),
    );
    let _ = writeln!(
        console,
        "# umode: exec probe cr3=0x{:x} pages={} stack_top=0x{PROBE_STACK_TOP:x} stack=0x{:x}+{} syscalls={} puts={} clock1={} clock2={} exit={} exit_seen={} bad_entry={} user_cs={} tcb={} state={} neg_magic={} neg_machine={} neg_empty={}",
        ROOT.load(Ordering::Acquire),
        PAGES.load(Ordering::Acquire),
        STACK_BASE.load(Ordering::Acquire),
        STACK_BYTES.load(Ordering::Acquire),
        SYSCALLS.load(Ordering::Acquire),
        PUTS.load(Ordering::Acquire),
        CLOCK1.load(Ordering::Acquire),
        CLOCK2.load(Ordering::Acquire),
        EXIT_CODE.load(Ordering::Acquire),
        u8::from(EXIT_SEEN.load(Ordering::Acquire)),
        BAD_ENTRY.load(Ordering::Acquire),
        u8::from(BAD_ENTRY.load(Ordering::Acquire) == 0 && SYSCALLS.load(Ordering::Acquire) >= 4),
        tcb,
        state_name(state),
        NEG_MAGIC.load(Ordering::Acquire),
        NEG_MACHINE.load(Ordering::Acquire),
        NEG_EMPTY.load(Ordering::Acquire),
    );
    crate::check(
        console,
        TAP_NO,
        "umode: elf exec (DebugPutStr+Clock+Exit)",
        ok,
    );
    // **KT-452** (`D2-314`, mốc 2a) — TAP 44 xanh ⇒ vào pha **ramdisk** (`run <tên>` trên đường
    // shell). Hết script mới trả chuỗi boot về `bootchain::run`: `Exit` của chương trình ramdisk
    // **không** halt cả máy (đúng yêu cầu "quay lại shellpath sau `Exit`").
    let reuse = (tcb != NO_OBJ).then_some(tcb);
    crate::ramdisk::start(console, reuse, ok)
}

/// `CR3` (PA bảng gốc) của `VSpace` probe.
///
/// **KT-452** — pha **ramdisk** nạp lại giá trị này để chạy hai chương trình trong bảng trên
/// **cùng** bảng trang đã map (`run <tên>` không dựng `VSpace` thứ hai ⇒ không tiêu thêm frame).
pub fn probe_root() -> u64 {
    ROOT.load(Ordering::Acquire)
}

/// `true` ⇔ **mọi** điều kiện đo được của mốc 1 đúng (TAP 44 chỉ xanh khi hàm này `true`).
fn probe_ok(state: Option<TcbState>) -> bool {
    let entry = ENTRY.load(Ordering::Acquire);
    let bytes = BYTES.load(Ordering::Acquire);
    let segs = SEGS.load(Ordering::Acquire);
    let pages = PAGES.load(Ordering::Acquire);
    let puts = PUTS.load(Ordering::Acquire);
    let clock1 = CLOCK1.load(Ordering::Acquire);
    let clock2 = CLOCK2.load(Ordering::Acquire);
    let exit = EXIT_CODE.load(Ordering::Acquire);
    let syscalls = SYSCALLS.load(Ordering::Acquire);
    entry == PROBE_BASE
        && bytes > 0
        && segs >= 1
        && pages >= 1
        && puts >= 2
        && clock1 != 0
        && clock2 >= clock1
        && exit == 0
        && syscalls >= 4
        && BAD_ENTRY.load(Ordering::Acquire) == 0
        && state == Some(TcbState::Inactive)
        && NEG_MAGIC.load(Ordering::Acquire) == u64::from(WANT_BAD_MAGIC)
        && NEG_MACHINE.load(Ordering::Acquire) == u64::from(WANT_WRONG_MACHINE)
        && NEG_EMPTY.load(Ordering::Acquire) == u64::from(WANT_TOO_SMALL)
}

/// Tên ổn định của trạng thái TCB (`none` ⇔ không đọc được).
fn state_name(state: Option<TcbState>) -> &'static str {
    match state {
        None => "none",
        Some(TcbState::Inactive) => "Inactive",
        Some(TcbState::Ready) => "Ready",
        Some(TcbState::Running { .. }) => "Running",
        Some(_) => "Blocked",
    }
}

// ---------------------------------------------------------------------------------------------
// Định tuyến `int 0x80` của pha probe — gọi từ `umode::syscall_dispatch` khi [`active`]
// ---------------------------------------------------------------------------------------------

/// Ghi bằng chứng của một syscall **trong pha probe** và trả kết quả cho stub `int 0x80`.
///
/// # Vì sao phải kiểm `cs`/`rip` ở đây
///
/// `cs`/`rip` là giá trị **CPU đẩy vào frame** khi `int 0x80` từ CPL3 — không phải hằng do
/// chương trình tự khai. Sai (gọi từ CPL0, hoặc `rip` ngoài cửa sổ probe) ⇒ in lỗi **có tên** rồi
/// `halt`: một "syscall từ ring 3" không đo được cửa vào thì không phải bằng chứng.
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
    SYSCALLS.fetch_add(1, Ordering::AcqRel);
    if cs != u64::from(USER_CS) || rip < PROBE_BASE || rip >= PROBE_STACK_TOP {
        BAD_ENTRY.fetch_add(1, Ordering::AcqRel);
        let _ = writeln!(
            console,
            "# umode: exec BAD entry cs=0x{cs:x} rip=0x{rip:x} nr={nr} (can cs=0x{USER_CS:x} va=[0x{PROBE_BASE:x},0x{PROBE_STACK_TOP:x}))"
        );
        asm::halt(2)
    }
    let Some(tcb) = current() else {
        let _ = writeln!(
            console,
            "PANIC: umode: exec int80 nr={nr} ngoai pha probe (khong co TCB)"
        );
        asm::halt(2)
    };
    // **`[calling.x86_64]`** — ba syscall **gửi** có `args[1]` = `MessageInfo` (`rdx`) và
    // `args[2..6]` = MR0..MR3 (`r10`, `r8`, `r9`, `r12`); các syscall còn lại giữ
    // `args[0..5]` = `rdi, rsi, rdx, r10, r8, r9`. Probe chỉ gọi ba syscall **không gửi**, nhưng
    // ánh xạ phải **giống** đường shell/core — một hợp đồng, không bản thứ hai.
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
            let _ = writeln!(console, "# umode: exec exit code={code} nr={nr}");
            done(&mut console, code)
        }
        SyscallOutcome::Halt { code } => {
            let _ = writeln!(console, "# umode: exec halt code={code} nr={nr}");
            asm::halt(code as u32)
        }
        SyscallOutcome::Switched { state } => {
            // Probe không `Wait`/`Recv` (ba syscall trên không chặn) ⇒ một `Switched` ở đây là
            // lỗi logic, không được `iretq` tiếp.
            let _ = writeln!(
                console,
                "PANIC: umode: exec Switched ngoai mo hinh moc 1 (nr={nr} state=0x{:x})",
                state.index()
            );
            asm::halt(2)
        }
    }
}

/// Ghi bằng chứng của một syscall **trong pha probe** — đếm của kernel, không phải lời khai CPL3.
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
