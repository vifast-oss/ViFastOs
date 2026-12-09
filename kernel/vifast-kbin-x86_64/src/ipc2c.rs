// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-460`** (`D2-318`/`D2-321`/`D2-322`) — **mốc 2c parity `x86_64`** (ngang `KT-453`
//! aarch64): **hai tiến trình CPL3 độc lập**, **`CR3` khác nhau**, **cùng VA nhưng PA khác**,
//! nói IPC `Call`/`Recv`/`Reply` thật qua `Endpoint` của core.
//!
//! # Giới hạn mốc 2b (đo được, không phải phỏng đoán)
//!
//! `KT-459` (`sched2b.rs`) đã có **TCB + CSpace riêng** cho lệnh `run <tên>` và vòng lập lịch
//! tối thiểu để `shell` **CPL3** sống lại (`pages_reloaded=0`) — nhưng chỉ **một** `VSpace`:
//! chính nó ghi `map_calls=0` và mọi tác vụ dùng chung `CR3` của pha probe. Mốc 2c đóng đúng
//! giới hạn ấy bằng ba nửa:
//!
//! 1. **Hai `VSpace`** dựng ở [`load`] — mỗi tiến trình một `PML4`/`PDPT`/`PD`/`PT` riêng
//!    (cấp từ arena boot ngoài `.bss`, cùng cơ chế `KT-340b`);
//! 2. **đổi `CR3` thật** ([`switch_to`] → `asm::write_cr3`) + **đọc lại thanh ghi** sau mỗi lần
//!    đổi (`cr3_read == root`, đếm `switches >= 3`);
//! 3. **chuyển ngữ cảnh đầy đủ** bằng khung `int 0x80` 22 qword ([`save_ctx`]/[`load_ctx`]) —
//!    cùng khuôn `shellpath` (`KT-341`) — nên tiến trình bị chặn **giữa** một `Call` chạy lại
//!    **đúng** điểm cũ, và đường resume **chặn** nạp `rax/r13/r10/r8/r9/r12` từ **vùng nhận IPC**
//!    của TCB (không có `SyscallReturn` nào cho một `Call` đã `Switched`).
//!
//! # Hai tiến trình (và vì sao chúng ở **cùng một VA**)
//!
//! | | tên | `VSpace` (`CR3`) | CSpace | chương trình | vai trò |
//! |---|---|---|---|---|---|
//! | **a** | client | ảnh A (`root_a`) | `cnode_a` | `ipc2c_client.elf` | `Call` (kèm cap) + ca âm "ô rỗng" |
//! | **b** | server | ảnh B (`root_b`) | `cnode_b` | `ipc2c_server.elf` | `Recv` + `Reply` + ca âm đọc chéo |
//!
//! Hai ELF được liên kết ở **cùng** `IPC_VA = 0x7010_0000` — **cố ý**: nếu kernel chỉ có **một**
//! bảng trang thì tiến trình thứ hai sẽ chạy **chính mã của tiến trình thứ nhất** và phép đo "hai
//! tiến trình" là dán nhãn. Vì vậy [`load`] đo PA của **cùng** VA trên **hai** bảng
//! (`pa_a`/`pa_b`, in `pa_diff=1`) và mỗi tiến trình in banner `.rodata` **của riêng nó**
//! (`# ipc: client up` / `# ipc: server up`) — hai dòng ấy là bằng chứng **nội dung**, còn
//! `pa_diff`/`cr3_diff` là bằng chứng **cấu trúc**.
//!
//! # Luồng thật (đúng thứ tự xảy ra trên ảnh)
//!
//! ```text
//!   setup    dựng 2 VSpace + nạp 2 ELF (cùng VA) + stack/buffer riêng + cap Endpoint/Reply
//!            + 2 TCB/2 CSpace riêng + 1 Untyped 4 KiB; đo PA/cap từ `Machine`; start_tcb ×2
//!   run      switch CR3 → A; enter_user (lần đầu)
//!   client   put banner; dựng IPC buffer (magic + window + send cap);
//!            Call(ô 6 rỗng) ⇒ InvalidCapability 1 (ca âm có tên, không PANIC);
//!            Call(ô 7 rỗng) ⇒ InvalidCapability 1 (ô **thật** thứ hai — KT-678);
//!            Call(ep, caps=1) ⇒ chưa ai Recv ⇒ core chặn (BlockedOnSend) ⇒ Switched
//!   switch   save(a) → pick b (Ready) → CR3 B → restore(b) → iretq
//!   server   put banner; Recv(ep, reply) ⇒ nhận message + cap Endpoint vào ô window 4;
//!            Send(reply, 43) ⇒ core đánh thức a, nhường CPU ⇒ Switched
//!   switch   save(b) → pick a (Running) → CR3 A → nạp vùng nhận vào khung → iretq
//!   client   đọc canary trang riêng (map ở A) → Exit(43)  ⇒ kernel đọc exit_code + MR0
//!   switch   save(a) → pick b (Ready) → CR3 B → restore(b)
//!   server   đọc 0x701F_D000 — B không map ⇒ #PF thật ⇒ kernel resume cross_resume ⇒ Exit(0)
//!   finish   CR3 về gốc ảnh; đo bất biến; in `# ipc2c: done …` + TAP 47; trả chuỗi boot
//! ```
//!
//! # Ca âm **có tên**, không PANIC (hai ca, hai tầng)
//!
//! 1. **CPL3**: client `Call` trên **hai** ô CSpace **rỗng** (ô 6 và ô 7) ⇒ core trả
//!    `InvalidCapability` (mã 1); kernel ghi lại mã **có tên** ([`dispatch`]) cùng **ô thật** lấy
//!    từ `arg0` (KT-678: không in hằng `CS_EMPTY`) rồi chương trình **đi tiếp** — không PANIC.
//! 2. **`#PF` thật**: server đọc `CROSS_VA` — VA **chỉ** map trong `VSpace` của client ⇒ fault
//!    thật (`P=0`, `U=1`). [`on_user_fault`] chỉ chấp nhận khi **đúng** `CR2`, **đúng** `cs`
//!    (`USER_CS`), **đúng** tiến trình đang chạy, và điểm resume đọc từ **PA** của trang IPC
//!    buffer (dữ liệu kernel tự lấy, không tin chữ trong log). Lệch bất kỳ điều kiện nào ⇒ trả
//!    `None` ⇒ handler chung in `# exc:` rồi `halt` (fail-closed; runner thấy `# exc:` thứ 7).
//!
//! # Bất biến (đo được, không phải lời hứa)
//!
//! - **0 `unsafe` mới** trong crate ảnh (`vifast-kbin-x86_64`) — luật **R5** (D2-17) cưỡng chế;
//!   mọi thứ đi qua API công khai của `Machine`/`VSpace`/`BootArena`, **0 `unwrap`** (chỉ
//!   `unwrap_or`). Mọi asm đã có trong `vifast-plat-x86_64` (crate đóng D2-17).
//! - **Không nới** `MAX_TCBS`/`MAX_OBJECTS`/`MAX_UNTYPEDS`/`MAX_USER_RANGES`/`StaticStore`.
//! - **Không** `cfg(target_arch)` trong `vifast-core`; core **không** bị sửa (chỉ gọi API công
//!   khai). TAP 1..46 của các mốc trước **giữ nguyên**; mốc 2c chỉ **thêm** TAP 47.

use core::fmt::Write;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use vifast_core::{
    KError, Machine, NonReadyTarget, ObjId, ObjType, SlotRef, TcbState, RIGHT_GRANT,
};
use vifast_plat_x86_64::asm;
use vifast_plat_x86_64::bootmem::BootArena;
use vifast_plat_x86_64::syscall_env::{self, X86_64Env};
use vifast_plat_x86_64::umode::{
    SyscallRet, SYSCALL_FRAME_CS, SYSCALL_FRAME_RAX, SYSCALL_FRAME_RDX, SYSCALL_FRAME_RFLAGS,
    SYSCALL_FRAME_RIP, SYSCALL_FRAME_RSP, SYSCALL_FRAME_SS, SYSCALL_FRAME_VECTOR, USER_CS,
    USER_RFLAGS, USER_SS,
};
use vifast_plat_x86_64::userload::Loaded;
use vifast_plat_x86_64::vspace::VSpace;

use crate::ipc2c_load::{collect_old, elf_shape, place_all, zero_page};
use vifast_plat_x86_64::{core_bridge, tss};

use crate::Console;

extern "C" {
    /// Đỉnh stack kernel riêng cho đường vào từ CPL3 (`TSS.RSP0`) — cùng stack mà các pha shell/
    /// ramdisk dùng (một đường vào `int 0x80`, không mở cửa thứ hai).
    static __syscall_stack_top: u8;
}

/// Số TAP của mốc 2c — TAP **cuối** của ảnh kiểm (`main.rs::TAP_TESTS`).
pub const TAP_NO: usize = 47;

/// `u32::MAX` = chưa có object/chưa chọn tiến trình.
const NO_OBJ: u32 = u32::MAX;
/// `u64::MAX` = chưa đo.
const NO_U64: u64 = u64::MAX;

/// VA **chung** mà hai ELF được liên kết (`ipc2c_client.elf`/`ipc2c_server.elf`) — mỗi bảng
/// trang ánh xạ nó tới một frame **khác** (bằng chứng `same_va=1`, `pa_diff=1`).
pub(crate) const IPC_VA: u64 = 0x7010_0000;
/// VA trang **IPC buffer** của shim `vifast_user_abi` backend x86_64 (`Sys::IPC_BUFFER_VA`) —
/// cùng VA trên hai bảng, PA riêng (shim đọc/ghi cứng tại VA này).
const BUF_VA: u64 = 0x7000_9000;
/// VA trang **riêng** của client — **chỉ** `VSpace` A map (`USER_RW`, canary); server đọc ⇒ `#PF`.
pub(crate) const CROSS_VA: u64 = 0x701F_D000;
/// Canary ghi vào [`CROSS_VA`] phía A (server không đọc được ⇒ kernel kiểm còn nguyên).
pub(crate) const CANARY: u64 = 0x5A5A_0F0F_1234_5678;
/// Offset trong trang IPC buffer nơi server ghi địa chỉ `cross_resume` (ngoài header/MR/dst).
pub const MARK_OFFSET: u64 = 0x300;

/// `e_machine` x86-64 (`vifast-elf::parse` từ chối mọi giá trị khác).
pub(crate) const EM_X86_64: u16 = 62;

/// Số tiến trình của phép đo.
pub(crate) const PROCS: usize = 2;
/// Chỉ số client (`a`) / server (`b`).
pub(crate) const CLIENT: usize = 0;
pub(crate) const SERVER: usize = 1;
/// Tên ổn định cho log.
pub(crate) const PROC_NAMES: [&str; PROCS] = ["a", "b"];

/// Số qword của khung `int 0x80` (15 GPR + vector + err + rip/cs/rflags/rsp/ss) — khớp tuyệt đối
/// `vifast_plat_x86_64::umode::SYSCALL_FRAME_*` (test host của crate arch chốt từng offset).
const FRAME_WORDS: usize = 22;
/// Ô `rax` (error trả về) trong khung.
const W_RAX: usize = SYSCALL_FRAME_RAX / 8;
/// Ô `rdx` (value trả về) trong khung.
const W_RDX: usize = SYSCALL_FRAME_RDX / 8;
/// Ô `rip` (CPU đẩy — lệnh kế tiếp `int 0x80`).
const W_RIP: usize = SYSCALL_FRAME_RIP / 8;
/// Ô `cs` (CPU đẩy — `USER_CS` = `0x23` nếu vào từ ring 3).
const W_CS: usize = SYSCALL_FRAME_CS / 8;
/// Ô `rflags` (CPU đẩy).
const W_RFLAGS: usize = SYSCALL_FRAME_RFLAGS / 8;
/// Ô `rsp` user (CPU đẩy khi đổi CPL).
const W_RSP: usize = SYSCALL_FRAME_RSP / 8;
/// Ô `ss` user (CPU đẩy).
const W_SS: usize = SYSCALL_FRAME_SS / 8;
/// Ô `vector` (stub `int 0x80` đẩy `0x80`).
const W_VECTOR: usize = SYSCALL_FRAME_VECTOR / 8;
/// Ô `r13` — kênh `MessageInfo` trả về (`7C-r13`, D2-242).
const W_R13: usize = 16 / 8;
/// Ô `r12` — `MR3` trả về.
const W_R12: usize = 24 / 8;
/// Ô `r10` — `MR0` trả về.
const W_R10: usize = 40 / 8;
/// Ô `r9` — `MR2` trả về.
const W_R9: usize = 48 / 8;
/// Ô `r8` — `MR1` trả về.
const W_R8: usize = 56 / 8;

// ---------------------------------------------------------------------------------------------
// CSpace **riêng** của hai tiến trình (8 ô; chỉ dùng 0/1/2 + receive window 4..7)
// ---------------------------------------------------------------------------------------------

/// Ô 0 = cap `CNode` của chính CSpace (`[cspace].slot0`).
const CS_SELF: usize = 0;
/// Ô 1 = cap `Endpoint` dùng chung (client `Call`, server `Recv`; client truyền cap này).
const CS_EP: usize = 1;
/// Ô 2 = cap `Reply` (chỉ server: `Recv` nhận rồi `Send` = Reply).
const CS_REPLY: usize = 2;
/// Bốn ô receive window (`spec [message].max_caps = 4`) — đích cài cap client truyền.
const CS_WINDOW: [usize; 4] = [4, 5, 6, 7];
/// Ô CSpace **cố ý để rỗng** — ca âm `InvalidCapability` của client.
const CS_EMPTY: usize = 6;
/// Ô CSpace **cố ý để rỗng** thứ **hai** — ca âm thứ hai (`KT-678`) chứng minh kernel in **ô
/// thật** lấy từ `arg0` của `Call`: nếu in hằng thì hai dòng log sẽ cùng số, và bộ kiểm đòi hai
/// số **khác nhau** + khớp hằng của chương trình (`ipc2c_client.rs`).
const CS_EMPTY_B: usize = 7;
/// Số ô CSpace (không nới hằng nào của core).
const CS_SLOTS: usize = 8;

/// CSpace / slot của **rig** trên `Machine` (một Untyped 4 KiB cho cả rig).
const RIG_BYTES: usize = 0x1000;
const RIG_SLOTS: usize = 16;
const RIG_UNTYPED: usize = 0;
const RIG_TCB_A: usize = 1;
const RIG_TCB_B: usize = 2;
const RIG_EP: usize = 3;
const RIG_REPLY: usize = 4;
const RIG_CSPACE_A: usize = 5;
const RIG_CSPACE_B: usize = 6;
/// Ưu tiên hai tiến trình — cùng mức (không dùng `SchedContext`; mô hình một-hart tuần tự).
const PROC_PRIORITY: u8 = 10;
const PROC_MAX_PRIORITY: u8 = u8::MAX;

/// `label` của `Call`/`Reply` (cùng số với hai chương trình U-mode).
const LABEL_CALL: u32 = 0x1C0;
const LABEL_REPLY: u32 = 0x1C1;
/// MR0 mà client gửi; server trả `REQ + 1`.
const REQ: u64 = 42;

// ---------------------------------------------------------------------------------------------
// Trạng thái (kernel giữ; mọi kết luận đọc từ đây + từ `Machine`, không tin lời CPL3)
// ---------------------------------------------------------------------------------------------

/// Pha: 0 = chưa chạy, 1 = đang chạy, 2 = xong.
static PHASE: AtomicU32 = AtomicU32::new(0);
const PHASE_ACTIVE: u32 = 1;
const PHASE_DONE: u32 = 2;

/// Tiến trình **đang chạy** (`NO_OBJ` ⇔ ngoài pha).
static CUR: AtomicU32 = AtomicU32::new(NO_OBJ);
/// Tiến trình **vừa chạy trước** (để `pick_next` nhường khi hai bên cùng `Ready`).
static LAST: AtomicU32 = AtomicU32::new(NO_OBJ);
/// Số lần đổi `CR3` **giữa hai tiến trình** (không tính lần vào đầu tiên).
static SWITCHES: AtomicU64 = AtomicU64::new(0);
/// `true` ⇔ mọi lần đổi `CR3` đều đọc lại đúng gốc bảng trang vừa ghi.
static CR3_READ_OK: AtomicBool = AtomicBool::new(true);
/// `CR3` gốc của ảnh (khôi phục ở [`finish`]).
static BOOT_ROOT: AtomicU64 = AtomicU64::new(0);

/// `ObjId` TCB của từng tiến trình.
static TCB: [AtomicU32; PROCS] = [const { AtomicU32::new(NO_OBJ) }; PROCS];
/// `ObjId` CNode (CSpace) của từng tiến trình.
static CSPACE: [AtomicU32; PROCS] = [const { AtomicU32::new(NO_OBJ) }; PROCS];
/// Gốc bảng trang (`CR3`) của từng tiến trình.
pub(crate) static ROOT: [AtomicU64; PROCS] = [const { AtomicU64::new(0) }; PROCS];
/// PA frame của mỗi trang IPC buffer (kernel đọc marker resume qua **PA**).
pub(crate) static BUF_PA: [AtomicU64; PROCS] = [const { AtomicU64::new(0) }; PROCS];
/// Đỉnh stack user của từng tiến trình (dùng lại stack của pha shell — **cùng** VA? không:
/// shell `0x7001_0000`, procsrv `0x7021_0000`, cả hai đã map `USER_RW` từ trước).
pub(crate) static STACK_TOP: [AtomicU64; PROCS] = [const { AtomicU64::new(0) }; PROCS];
/// Hồ sơ ELF đã nạp (điểm vào + dải VA) để `on_user_fault` kiểm điểm resume.
static ENTRY: [AtomicU64; PROCS] = [const { AtomicU64::new(0) }; PROCS];
pub(crate) static ELF_BASE: [AtomicU64; PROCS] = [const { AtomicU64::new(0) }; PROCS];
pub(crate) static ELF_END: [AtomicU64; PROCS] = [const { AtomicU64::new(0) }; PROCS];
/// Số trang dữ liệu của mỗi ELF (bằng chứng ngân sách frame).
pub(crate) static ELF_PAGES: [AtomicU64; PROCS] = [const { AtomicU64::new(0) }; PROCS];

/// PA của **cùng** `IPC_VA` trên hai bảng — bằng chứng `pa_diff`.
pub(crate) static LOAD_PA_A: AtomicU64 = AtomicU64::new(0);
pub(crate) static LOAD_PA_B: AtomicU64 = AtomicU64::new(0);
/// PA trang riêng `CROSS_VA` (A) — hook `#PF` kiểm canary qua **PA**.
pub(crate) static CANARY_PA: AtomicU64 = AtomicU64::new(0);

/// Untyped 4 KiB của rig — **`.bss`** của ảnh kiểm, không phải frame arena (mốc 2c thêm **0**
/// frame arena; `KERNEL_STATIC_BUDGET` 262.144 B còn dư ~165 KiB sau khi thêm 4 KiB này).
#[repr(C, align(4096))]
struct RigFrame([u8; 0x1000]);
// `.data` (RW, NX) — **không** phải `.rodata`: `static` bất biến rơi vào vùng R nên ghi sẽ `#PF`
// (đo được: `cr2=0x14b000 err=0x3`). 4 KiB vào `.data` vẫn dư trần I7 (đo ở `budget-x86_64.sh`).
#[link_section = ".data"]
static RIG_FRAME: RigFrame = RigFrame([0u8; 0x1000]);

/// Object `Endpoint`/`Reply` của rig.
static EP: AtomicU32 = AtomicU32::new(NO_OBJ);
static REPLY: AtomicU32 = AtomicU32::new(NO_OBJ);

/// `true` ⇔ [`load`] đã nạp hai ELF + đo được `pa_diff`/`cr3_diff`.
static LOAD_OK: AtomicBool = AtomicBool::new(false);
/// `true` ⇔ rig (2 TCB + 2 CSpace + Endpoint + Reply) hợp lệ.
static RIG_OK: AtomicBool = AtomicBool::new(false);
/// `true` ⇔ CSpace của mỗi bên có đúng cap `Endpoint` (đọc từ `Machine`).
static CAPS_OK: AtomicBool = AtomicBool::new(false);
/// `true` ⇔ message `Call` mang đúng `LABEL_CALL` + `MR0 = REQ` (kernel đọc `Machine`).
static CALL_MSG_OK: AtomicBool = AtomicBool::new(false);
/// `true` ⇔ message `Reply` mang đúng `LABEL_REPLY` + `MR0 = REQ + 1`.
static REPLY_MSG_OK: AtomicBool = AtomicBool::new(false);
/// MR0 của `Reply` (đọc từ vùng nhận của client) — nguồn **thứ nhất**.
static REPLY_VALUE: AtomicU64 = AtomicU64::new(NO_U64);
/// Mã thoát của mỗi tiến trình — nguồn **thứ hai**.
static EXIT_CODE: [AtomicU64; PROCS] = [const { AtomicU64::new(NO_U64) }; PROCS];
/// `true` ⇔ tiến trình đã `Exit`.
static DONE: [AtomicBool; PROCS] = [const { AtomicBool::new(false) }; PROCS];
/// `true` ⇔ tiến trình vừa bị chặn trong IPC (resume phải nạp từ **vùng nhận**).
static BLOCKED: [AtomicBool; PROCS] = [const { AtomicBool::new(false) }; PROCS];
/// `true` ⇔ tiến trình đã có ngữ cảnh lưu (đã vào CPL3 ít nhất một lần).
static SAVED: [AtomicBool; PROCS] = [const { AtomicBool::new(false) }; PROCS];

/// Ca âm `Call` trên ô rỗng: đúng mã `InvalidCapability`, không PANIC.
static NEG_CAP_OK: AtomicBool = AtomicBool::new(false);
static NEG_CAP_CODE: AtomicU64 = AtomicU64::new(NO_U64);
/// **`KT-678`** — số ô CSpace **thật** mà client gọi và core trả `InvalidCapability` (ô lấy từ
/// `arg0` của `SYS_CALL`, **không** phải hằng `CS_EMPTY` của kernel).
static NEG_CAP_COUNT: AtomicU64 = AtomicU64::new(0);
/// Hai ô **thật** bị từ chối, theo thứ tự client gọi (ô 6 rồi ô 7 trong `ipc2c_client.rs`).
static NEG_CAP_SLOT: [AtomicU64; 2] = [const { AtomicU64::new(NO_U64) }; 2];
/// `true` ⇔ **mọi** ô trên đọc lại từ `Machine` là **thật sự rỗng** trong CSpace của client.
static NEG_CAP_EMPTY_OK: AtomicBool = AtomicBool::new(true);
/// `true` ⇔ **mọi** lần đổi `CR3` đều so **hai** giá trị đọc từ phần cứng (trước/sau `mov cr3`)
/// và giá trị sau **khớp** gốc định ghi — TAP 47 phụ thuộc cờ này. Trước KT-678 dòng `switch`
/// in `cr3_diff = root != 0` (luôn `1`, không so gì) — bằng chứng yếu.
static CR3_SWITCH_OK: AtomicBool = AtomicBool::new(true);

/// Ca âm đọc chéo: `#PF` tại đúng `CROSS_VA`, đúng tiến trình, resume sạch.
static CROSS_HITS: AtomicU64 = AtomicU64::new(0);
static CROSS_CR2: AtomicU64 = AtomicU64::new(0);
static CROSS_ERR: AtomicU64 = AtomicU64::new(0);
static CROSS_RIP: AtomicU64 = AtomicU64::new(0);
static CROSS_CS: AtomicU64 = AtomicU64::new(0);
static CROSS_RESUME: AtomicU64 = AtomicU64::new(0);
static CROSS_CANARY_OK: AtomicBool = AtomicBool::new(false);
/// `true` ⇔ đã thấy `#PF` cô lập đúng hợp đồng (không phải fault lạ bị resume mù).
static CROSS_OK: AtomicBool = AtomicBool::new(false);

/// `CR4` đo trước/sau pha (SMEP+SMAP phải **giữ nguyên** — pha này không đụng `CR4`).
static CR4_BEFORE: AtomicU64 = AtomicU64::new(0);
static CR4_AFTER: AtomicU64 = AtomicU64::new(0);

/// Số frame arena lúc bắt đầu/ kết thúc pha (bằng chứng ngân sách).
static FRAMES_BEFORE: AtomicU64 = AtomicU64::new(0);
static FRAMES_AFTER: AtomicU64 = AtomicU64::new(0);
static FRAMES_TOTAL: AtomicU64 = AtomicU64::new(0);
/// Số TCB còn sống trong `Machine` — số đo, không phải hằng.
static TCB_COUNT: AtomicU64 = AtomicU64::new(0);

/// Khung `int 0x80` đã lưu của từng tiến trình — `PROCS × FRAME_WORDS` ô (không `unsafe`: mỗi ô
/// một `AtomicU64`, cùng khuôn "trạng thái nằm ở static có ghi chú" của `syscall_env`).
static CTX: [AtomicU64; PROCS * FRAME_WORDS] = [const { AtomicU64::new(0) }; PROCS * FRAME_WORDS];

// ---------------------------------------------------------------------------------------------
// ELF của hai tiến trình (ảnh kiểm nhúng bằng `include_bytes!`)
// ---------------------------------------------------------------------------------------------

/// Client `Call` + ca âm ô rỗng + canary trang riêng.
pub(crate) static CLIENT_ELF: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/ipc2c_client.elf"));
/// Server `Recv` + `Reply` + ca âm đọc chéo.
pub(crate) static SERVER_ELF: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/ipc2c_server.elf"));

/// **Giai đoạn nạp** — chạy trong `shellpath::prepare_and_run` khi **còn** hai `VSpace` của pha
/// shell (`KT-341`) và **trước** khi shell/procsrv vào CPL3 lần cuối.
///
/// # Vì sao **không** cấp frame (ngân sách arena là lý do, đo được)
///
/// Baseline sau mốc 2b dùng **61/80** frame; các pha sau (`tlbshoot` 10, `coresmp` 4, `dispatch`
/// 4) dùng **đúng** 19 frame còn lại ⇒ ảnh **không còn** frame nào cho mốc 2c. Vì vậy pha này
/// **không** cấp frame từ arena: nó **tái dùng** frame của hai ELF shell/procsrv **đã chết**
/// (chương trình đã `Exit` trước khi mốc 2c chạy), và chỉ **parse** ELF của mình ở đây để đo
/// `entry/base/end/pages` + ghi lại VA/PA các trang cũ. Việc copy + đổi lá bảng trang xảy ra ở
/// [`run`] — lúc ấy shell/procsrv không còn chạy nên frame của chúng là bộ nhớ chết.
///
/// Nhờ vậy mốc 2c thêm **0 frame arena** (đo ở [`finish`]) mà vẫn có **hai** `CR3` khác nhau:
/// `CR3` A/B là của hai `VSpace` pha shell, `IPC_VA` `0x7010_0000` nằm trong **cùng** PT 2 MiB
/// với buffer `0x7000_9000` của mỗi bên (không tạo bảng trang mới).
///
/// Trả `false` ⇔ lỗi **có tên** (đã in); **không** PANIC.
#[allow(clippy::too_many_arguments)]
pub fn prepare(
    console: &mut Console,
    vs_a: &mut VSpace<BootArena>,
    vs_b: &mut VSpace<BootArena>,
    old_a: Loaded,
    old_b: Loaded,
    stack_top_a: u64,
    stack_top_b: u64,
    buf_pa_a: u64,
    buf_pa_b: u64,
) -> bool {
    let Some(shape_a) = elf_shape(CLIENT_ELF) else {
        let _ = writeln!(console, "# ipc2c: setup ok=0 stage=shape-a err=BadElf");
        return false;
    };
    let Some(shape_b) = elf_shape(SERVER_ELF) else {
        let _ = writeln!(console, "# ipc2c: setup ok=0 stage=shape-b err=BadElf");
        return false;
    };
    let root_a = vs_a.root();
    let root_b = vs_b.root();
    // ---- Ghi lại frame **cũ** của pha shell: VA + PA từng trang (đo bằng `translate` thật).
    let old_n_a = collect_old(vs_a, CLIENT, old_a.base, old_a.end);
    let old_n_b = collect_old(vs_b, SERVER, old_b.base, old_b.end);
    ENTRY[CLIENT].store(shape_a.entry, Ordering::Release);
    ENTRY[SERVER].store(shape_b.entry, Ordering::Release);
    ELF_BASE[CLIENT].store(shape_a.base, Ordering::Release);
    ELF_BASE[SERVER].store(shape_b.base, Ordering::Release);
    ELF_END[CLIENT].store(shape_a.end, Ordering::Release);
    ELF_END[SERVER].store(shape_b.end, Ordering::Release);
    ELF_PAGES[CLIENT].store(shape_a.pages as u64, Ordering::Release);
    ELF_PAGES[SERVER].store(shape_b.pages as u64, Ordering::Release);
    ROOT[CLIENT].store(root_a, Ordering::Release);
    ROOT[SERVER].store(root_b, Ordering::Release);
    STACK_TOP[CLIENT].store(stack_top_a, Ordering::Release);
    STACK_TOP[SERVER].store(stack_top_b, Ordering::Release);
    BUF_PA[CLIENT].store(buf_pa_a, Ordering::Release);
    BUF_PA[SERVER].store(buf_pa_b, Ordering::Release);
    let same_va = shape_a.base == shape_b.base;
    let cr3_diff = root_a != root_b && root_a != 0 && root_b != 0;
    // Cần `pages` frame cho ELF + 1 frame trang riêng `CROSS_VA` (chỉ bên A).
    let frames_ok = old_n_a >= shape_a.pages + 1 && old_n_b >= shape_b.pages;
    let ok = same_va && cr3_diff && frames_ok;
    LOAD_OK.store(ok, Ordering::Release);
    let _ = writeln!(
        console,
        "# ipc2c: prepare proc=a entry=0x{:x} base=0x{:x} end=0x{:x} pages={} segs={} cr3=0x{root_a:x} stack_top=0x{stack_top_a:x} buf_pa=0x{buf_pa_a:x} reuse=0x{:x}..0x{:x} reuse_pages={old_n_a}",
        shape_a.entry,
        shape_a.base,
        shape_a.end,
        shape_a.pages,
        shape_a.segments,
        old_a.base,
        old_a.end,
    );
    let _ = writeln!(
        console,
        "# ipc2c: prepare proc=b entry=0x{:x} base=0x{:x} end=0x{:x} pages={} segs={} cr3=0x{root_b:x} stack_top=0x{stack_top_b:x} buf_pa=0x{buf_pa_b:x} reuse=0x{:x}..0x{:x} reuse_pages={old_n_b}",
        shape_b.entry,
        shape_b.base,
        shape_b.end,
        shape_b.pages,
        shape_b.segments,
        old_b.base,
        old_b.end,
    );
    let _ = writeln!(
        console,
        "# ipc2c: prepare maps same_va=0x{IPC_VA:x} va_a=0x{:x} va_b=0x{:x} same_va_ok={} cr3_a=0x{root_a:x} cr3_b=0x{root_b:x} cr3_diff={} stack_va_diff={} buf_pa_diff={} frames_from_arena=0 frames_ok={} ok={}",
        shape_a.base,
        shape_b.base,
        u8::from(same_va),
        u8::from(cr3_diff),
        u8::from(stack_top_a != stack_top_b),
        u8::from(buf_pa_a != buf_pa_b),
        u8::from(frames_ok),
        u8::from(ok),
    );
    ok
}

// ---------------------------------------------------------------------------------------------
// Cửa đọc trạng thái (dùng từ `trap.rs`)
// ---------------------------------------------------------------------------------------------

/// `true` ⇔ pha IPC mốc 2c đang chạy (`trap` phải hỏi trước khi `halt` một `#PF` của user).
pub fn active() -> bool {
    PHASE.load(Ordering::Acquire) == PHASE_ACTIVE
}

/// Tên trạng thái `TcbState` cho log — **cùng bộ chữ** với `ramdisk`/`sched2b`.
fn state_name(state: Option<TcbState>) -> &'static str {
    match state {
        Some(TcbState::Inactive) => "Inactive",
        Some(TcbState::Ready) => "Ready",
        Some(TcbState::Running { .. }) => "Running",
        Some(TcbState::BlockedOnSend { .. }) => "BlockedOnSend",
        Some(TcbState::BlockedOnRecv { .. }) => "BlockedOnRecv",
        Some(TcbState::BlockedOnReply { .. }) => "BlockedOnReply",
        Some(TcbState::BlockedOnNotification { .. }) => "BlockedOnNotification",
        Some(TcbState::BlockedOnAddress { .. }) => "BlockedOnAddress",
        Some(TcbState::Sleeping { .. }) => "Sleeping",
        Some(TcbState::Stopping) => "Stopping",
        Some(TcbState::Dead) => "Dead",
        None => "none",
    }
}

/// Trạng thái hiện tại của tiến trình (`None` ⇔ chưa có TCB).
fn state_of(index: usize) -> Option<TcbState> {
    let tcb = TCB[index].load(Ordering::Acquire);
    if tcb == NO_OBJ {
        return None;
    }
    core_bridge::with_machine(|m: &mut Machine| m.tcb_state(tcb).ok())
}

// ---------------------------------------------------------------------------------------------
// Khung `int 0x80` — lưu/nạp **nguyên** 22 qword (đổi tiến trình đúng nghĩa)
// ---------------------------------------------------------------------------------------------

/// Đọc ô `word` của khung đã lưu của `proc`.
fn ctx_get(proc: usize, word: usize) -> u64 {
    CTX[proc * FRAME_WORDS + word].load(Ordering::Acquire)
}

/// Ghi ô `word` của khung đã lưu của `proc`.
fn ctx_set(proc: usize, word: usize, value: u64) {
    CTX[proc * FRAME_WORDS + word].store(value, Ordering::Release);
}

/// Đọc/ghi một qword của khung đang nằm trên stack kernel (con trỏ frame của stub asm).
fn frame_get(frame: u64, word: usize) -> u64 {
    asm::read_u64(frame + (word as u64) * 8)
}

fn frame_set(frame: u64, word: usize, value: u64) {
    asm::write_u64(frame + (word as u64) * 8, value);
}

/// Lưu **nguyên** khung `int 0x80` của `proc`.
fn save_ctx(proc: usize, frame: u64) {
    let mut word = 0usize;
    while word < FRAME_WORDS {
        ctx_set(proc, word, frame_get(frame, word));
        word += 1;
    }
    SAVED[proc].store(true, Ordering::Release);
}

/// Nạp khung đã lưu của `proc` vào frame mà stub asm sắp `iretq` — mọi GPR + `rip`/`cs`/
/// `rflags`/`rsp`/`ss` đổi cùng lúc, nên `iretq` trả về **đúng** tiến trình kia.
fn load_ctx(proc: usize, frame: u64) {
    let mut word = 0usize;
    while word < FRAME_WORDS {
        frame_set(frame, word, ctx_get(proc, word));
        word += 1;
    }
}

/// Khung **đầu tiên** của một tiến trình chưa từng chạy: `iretq` xuống `entry` với
/// `RSP = stack_top`, `CS/SS` ring 3 thật, `RFLAGS.IF = 1` (giống `asm::enter_user`).
fn init_ctx(proc: usize, entry: u64, stack_top: u64) {
    let mut word = 0usize;
    while word < FRAME_WORDS {
        ctx_set(proc, word, 0);
        word += 1;
    }
    ctx_set(
        proc,
        W_VECTOR,
        u64::from(vifast_plat_x86_64::exc::VEC_SYSCALL),
    );
    ctx_set(proc, W_RIP, entry);
    ctx_set(proc, W_CS, u64::from(USER_CS));
    ctx_set(proc, W_SS, u64::from(USER_SS));
    ctx_set(proc, W_RFLAGS, USER_RFLAGS);
    ctx_set(proc, W_RSP, stack_top);
}

/// Ghi `rax:rdx` của kết quả syscall thường vào frame; `MessageInfo`/MR ghi theo `7C-r13`
/// (D2-242): `r13` = info, `r12` = MR3, `r10/r8/r9` = MR0..2.
fn write_return_frame(frame: u64, result: &vifast_core::syscall::SyscallReturn) {
    frame_set(frame, W_RDX, result.value);
    frame_set(frame, W_R13, result.info);
    frame_set(frame, W_R12, result.mr[3]);
    frame_set(frame, W_R10, result.mr[0]);
    frame_set(frame, W_R8, result.mr[1]);
    frame_set(frame, W_R9, result.mr[2]);
}

/// Nạp `rax/rdx/r13/r10/r8/r9/r12` từ **vùng nhận IPC** của `proc` — nửa còn lại của hợp đồng
/// resume: một `Call`/`Recv` đã `Switched` **không** có `SyscallReturn`, nên arch phải đọc
/// message từ core (D2-83: core sở hữu message, arch chỉ đọc). Trả `true` ⇔ có message.
fn inject_recv_area(proc: usize, frame: u64) -> bool {
    let tcb = TCB[proc].load(Ordering::Acquire);
    if tcb == NO_OBJ {
        return false;
    }
    let area = core_bridge::with_machine(|m: &mut Machine| m.tcb_ipc_area(tcb).ok());
    let Some(area) = area else { return false };
    let Some(info) = area.info else { return false };
    frame_set(frame, W_RAX, 0);
    frame_set(frame, W_RDX, u64::from(info.length()));
    frame_set(frame, W_R13, info.pack());
    frame_set(frame, W_R10, area.mr(0).unwrap_or(0));
    frame_set(frame, W_R8, area.mr(1).unwrap_or(0));
    frame_set(frame, W_R9, area.mr(2).unwrap_or(0));
    frame_set(frame, W_R12, area.mr(3).unwrap_or(0));
    true
}

// ---------------------------------------------------------------------------------------------
// Rig: `Endpoint` + `Reply` + **hai** CSpace riêng + **hai** TCB riêng (một Untyped 4 KiB)
// ---------------------------------------------------------------------------------------------

/// Dựng rig trên `Machine` thật — trả `[ep, reply, tcb_a, tcb_b, cnode_a, cnode_b]`.
///
/// Một Untyped 4 KiB cho **2 TCB** (2×512 B) + `Endpoint` + `Reply`; `add_cnode` lấy từ store
/// tĩnh của `Machine` (không nới hằng nào). Cap `Endpoint`/`Reply` được **copy** vào hai CSpace
/// riêng — cap con **kế thừa** quyền `RIGHTS_ALL` (gồm `RIGHT_GRANT`) của cap gốc.
fn build_rig(rig_pa: u64) -> Result<[ObjId; 6], KError> {
    core_bridge::with_machine(|m: &mut Machine| -> Result<[ObjId; 6], KError> {
        let untyped = m.add_untyped(rig_pa, RIG_BYTES);
        let root = m.add_cnode(RIG_SLOTS);
        let untyped_cap = m.root_cap(untyped);
        m.put_cap(root, RIG_UNTYPED, untyped_cap)?;
        let us = SlotRef::new(root, RIG_UNTYPED);
        // ---- 2 TCB + Endpoint + Reply, mỗi object một `Retype` trên **cùng** Untyped.
        let tcb_a_cap = m.retype(us, ObjType::Tcb, 0, 0)?;
        m.put_cap(root, RIG_TCB_A, tcb_a_cap)?;
        let tcb_b_cap = m.retype(us, ObjType::Tcb, 0, 0)?;
        m.put_cap(root, RIG_TCB_B, tcb_b_cap)?;
        let ep_cap = m.retype(us, ObjType::Endpoint, 0, 0)?;
        m.put_cap(root, RIG_EP, ep_cap)?;
        let reply_cap = m.retype(us, ObjType::Reply, 0, 0)?;
        m.put_cap(root, RIG_REPLY, reply_cap)?;
        // ---- **Hai** CSpace riêng, mỗi cái 8 ô: EP dùng chung ở ô 1, Reply ở ô 2 (chỉ server),
        //      ô 0 = cap `CNode` của **chính** nó (`[cspace].slot0 = CS_SELF`).
        let cnode_a = m.add_cnode(CS_SLOTS);
        let cnode_b = m.add_cnode(CS_SLOTS);
        let self_a = m.root_cap(cnode_a);
        m.put_cap(cnode_a, CS_SELF, self_a)?;
        let self_b = m.root_cap(cnode_b);
        m.put_cap(cnode_b, CS_SELF, self_b)?;
        m.copy(SlotRef::new(root, RIG_EP), SlotRef::new(cnode_a, CS_EP))?;
        m.copy(SlotRef::new(root, RIG_EP), SlotRef::new(cnode_b, CS_EP))?;
        m.copy(
            SlotRef::new(root, RIG_REPLY),
            SlotRef::new(cnode_b, CS_REPLY),
        )?;
        // ---- `Tcb.Configure(cspace?)`: mỗi TCB trỏ tới **cnode của chính nó**.
        let cspace_cap_a = m.root_cap(cnode_a);
        m.put_cap(root, RIG_CSPACE_A, cspace_cap_a)?;
        let cspace_cap_b = m.root_cap(cnode_b);
        m.put_cap(root, RIG_CSPACE_B, cspace_cap_b)?;
        m.tcb_configure(
            SlotRef::new(root, RIG_TCB_A),
            Some(SlotRef::new(root, RIG_CSPACE_A)),
        )?;
        m.tcb_configure(
            SlotRef::new(root, RIG_TCB_B),
            Some(SlotRef::new(root, RIG_CSPACE_B)),
        )?;
        m.tcb_set_priority(
            SlotRef::new(root, RIG_TCB_A),
            PROC_PRIORITY,
            PROC_MAX_PRIORITY,
        )?;
        m.tcb_set_priority(
            SlotRef::new(root, RIG_TCB_B),
            PROC_PRIORITY,
            PROC_MAX_PRIORITY,
        )?;
        let tcb_a = m.cap_obj(tcb_a_cap)?;
        let tcb_b = m.cap_obj(tcb_b_cap)?;
        let ep = m.cap_obj(ep_cap)?;
        let reply = m.cap_obj(reply_cap)?;
        Ok([ep, reply, tcb_a, tcb_b, cnode_a, cnode_b])
    })
}

/// `true` ⇔ CSpace của client/server **khác nhau**, mỗi bên có cap `Endpoint` **cùng** object,
/// server có cap `Reply`, ô 6 của client **rỗng**; TCB của mỗi bên trỏ đúng CSpace của nó
/// (`TcbInfo.cspace`, đọc từ `Machine`) — chứng minh "CSpace riêng", không mượn.
fn caps_ok(ep: ObjId, reply: ObjId) -> bool {
    let cnode_a = CSPACE[CLIENT].load(Ordering::Acquire);
    let cnode_b = CSPACE[SERVER].load(Ordering::Acquire);
    if cnode_a == NO_OBJ || cnode_b == NO_OBJ || cnode_a == cnode_b || ep == u32::MAX {
        return false;
    }
    core_bridge::with_machine(|m: &mut Machine| -> bool {
        let ep_cap_a = m.cap_at(cnode_a, CS_EP).ok();
        let ep_cap_b = m.cap_at(cnode_b, CS_EP).ok();
        let reply_cap_b = m.cap_at(cnode_b, CS_REPLY).ok();
        let empty_slot =
            m.cap_at(cnode_a, CS_EMPTY).is_err() && m.cap_at(cnode_a, CS_EMPTY_B).is_err();
        let ep_ok = |cap: Option<u32>| match cap {
            Some(cap) => m
                .cap_info(cap)
                .map(|info| info.alive && info.ty == ObjType::Endpoint && info.obj == ep)
                .unwrap_or(false),
            None => false,
        };
        let reply_ok = match reply_cap_b {
            Some(cap) => m
                .cap_info(cap)
                .map(|info| info.alive && info.ty == ObjType::Reply && info.obj == reply)
                .unwrap_or(false),
            None => false,
        };
        let tcb_cs = |index: usize, want: ObjId| {
            let tcb = TCB[index].load(Ordering::Acquire);
            tcb != NO_OBJ
                && m.tcb_info_obj(tcb)
                    .map(|info| info.cspace == Some(want))
                    .unwrap_or(false)
        };
        ep_ok(ep_cap_a)
            && ep_ok(ep_cap_b)
            && reply_ok
            && empty_slot
            && tcb_cs(CLIENT, cnode_a)
            && tcb_cs(SERVER, cnode_b)
    })
}

/// `true` ⇔ cap `Endpoint` client truyền đã cài vào **receive window** của server (ô 4): cùng
/// `ObjId` với `EP`, còn sống, `RIGHT_GRANT` (D2-290) — bằng chứng "cap thật truyền qua IPC".
fn cap_transfer_ok(ep: ObjId) -> bool {
    let cnode_b = CSPACE[SERVER].load(Ordering::Acquire);
    if cnode_b == NO_OBJ || ep == u32::MAX {
        return false;
    }
    core_bridge::with_machine(|m: &mut Machine| -> bool {
        match m.cap_at(cnode_b, CS_WINDOW[0]) {
            Ok(cap) => m
                .cap_info(cap)
                .map(|info| {
                    info.alive
                        && info.ty == ObjType::Endpoint
                        && info.obj == ep
                        && info.rights & RIGHT_GRANT != 0
                })
                .unwrap_or(false),
            Err(_) => false,
        }
    })
}

/// Đếm TCB còn sống trong `Machine` (bằng chứng "hai TCB thật", không phải hằng).
fn live_tcbs() -> u64 {
    core_bridge::with_machine(|m: &mut Machine| {
        let total = m.object_count() as u32;
        let mut tcbs = 0u64;
        let mut id = 1u32;
        while id <= total {
            if m.object_alive(id) && m.object_type(id) == Some(ObjType::Tcb) {
                tcbs += 1;
            }
            id += 1;
        }
        tcbs
    })
}

// ---------------------------------------------------------------------------------------------
// Vòng chạy: `run` (vào client) → `dispatch` (Switched/Exit) → `switch_to` → `finish`
// ---------------------------------------------------------------------------------------------

/// Vào **tiến trình đầu** (`a` = client) — khởi động pha, dựng rig, `iretq` lần đầu. **Không trả
/// về**: mọi đường kết thúc đi qua [`finish`] rồi trả chuỗi boot về `bootchain::run`.
pub fn run(console: &mut Console) -> ! {
    PHASE.store(PHASE_ACTIVE, Ordering::Release);
    BOOT_ROOT.store(asm::read_cr3() & !0xFFF, Ordering::Release);
    FRAMES_BEFORE.store(crate::bootpt::arena_used() as u64, Ordering::Release);
    FRAMES_TOTAL.store(crate::bootpt::arena_frames() as u64, Ordering::Release);
    CR4_BEFORE.store(asm::read_cr4(), Ordering::Release);
    // Pha này dùng trang IPC buffer cho header/cap (message ≤ 4 MR nhưng có cap ⇒ cần header).
    syscall_env::reset_user_ranges();
    syscall_env::set_ipc_buffer_va(Some(BUF_VA));
    // FPU/SIMD: bật một lần (idempotent), rồi gắn đúng TCB trước mỗi `iretq`.
    let _ = asm::fpu::enable_fpu();

    // **Giai đoạn nạp** đã chạy trong `shellpath::prepare_and_run` (khi còn hai `VSpace` của pha
    // shell) — ở đây chỉ **kiểm** nó đã thành công, không dựng `VSpace` mới (ngân sách arena).
    if !LOAD_OK.load(Ordering::Acquire) {
        let _ = writeln!(console, "# ipc2c: setup ok=0 stage=prepare err=NotPrepared");
        finish(console)
    }
    // Copy ELF vào frame **tái dùng** của shell/procsrv (đã chết) + đổi lá bảng trang; **0**
    // frame arena. Làm **trước** khi đăng ký dải để bảng trang sẵn sàng cho `iretq`.
    if !place_all(console) {
        finish(console)
    }
    // Dải user của **đúng** pha này: `reset` rồi đăng ký 2 dải ELF + 2 stack (của pha shell, đã
    // map từ trước) + 1 IPC buffer (cùng VA hai bên) + 1 trang riêng `CROSS_VA` ⇒ **6** dải
    // (≤ `MAX_USER_RANGES = 8`, không nới).
    let register = |base: u64, len: u64| -> bool {
        base != 0 && len != 0 && syscall_env::register_user_range(base, len)
    };
    let mut ranges_ok = true;
    let mut proc = 0usize;
    while proc < PROCS {
        let base = ELF_BASE[proc].load(Ordering::Acquire);
        let end = ELF_END[proc].load(Ordering::Acquire);
        if end <= base || !register(base, end - base) {
            ranges_ok = false;
        }
        let top = STACK_TOP[proc].load(Ordering::Acquire);
        if top < 2 * 0x1000 || !register(top - 2 * 0x1000, 2 * 0x1000) {
            ranges_ok = false;
        }
        proc += 1;
    }
    ranges_ok = ranges_ok && register(BUF_VA, 0x1000) && register(CROSS_VA, 0x1000);
    if !ranges_ok {
        let _ = writeln!(
            console,
            "# ipc2c: setup ok=0 stage=ranges err=TooManyRanges"
        );
        finish(console)
    }
    // Untyped 4 KiB của rig nằm trong `.bss` của **ảnh kiểm** (không cấp frame arena — ngân sách
    // đã chứng minh bằng 0 ở trên). Kernel identity-map nên địa chỉ static **là** PA.
    let rig_pa = core::ptr::addr_of!(RIG_FRAME) as u64;
    zero_page(rig_pa);
    let rig = match build_rig(rig_pa) {
        Ok(rig) => rig,
        Err(error) => {
            let _ = writeln!(
                console,
                "# ipc2c: setup ok=0 stage=rig err={} code={}",
                error.name(),
                error.id()
            );
            finish(console)
        }
    };
    let [ep, reply, tcb_a, tcb_b, cnode_a, cnode_b] = rig;
    EP.store(ep, Ordering::Release);
    REPLY.store(reply, Ordering::Release);
    TCB[CLIENT].store(tcb_a, Ordering::Release);
    TCB[SERVER].store(tcb_b, Ordering::Release);
    CSPACE[CLIENT].store(cnode_a, Ordering::Release);
    CSPACE[SERVER].store(cnode_b, Ordering::Release);
    TCB_COUNT.store(live_tcbs(), Ordering::Release);
    let caps = caps_ok(ep, reply);
    CAPS_OK.store(caps, Ordering::Release);
    // Hai TCB `Inactive → Ready`; kernel chọn `Running` khi vào từng tiến trình.
    let started = core_bridge::with_machine(|m: &mut Machine| -> Result<(), KError> {
        m.start_tcb(tcb_a)?;
        m.start_tcb(tcb_b)
    });
    if let Err(error) = started {
        let _ = writeln!(
            console,
            "# ipc2c: setup ok=0 stage=start err={} code={}",
            error.name(),
            error.id()
        );
        finish(console)
    }
    let roots_distinct =
        ROOT[CLIENT].load(Ordering::Acquire) != ROOT[SERVER].load(Ordering::Acquire);
    let cs_distinct = cnode_a != cnode_b;
    let rig_ok = caps && roots_distinct && cs_distinct && LOAD_OK.load(Ordering::Acquire);
    RIG_OK.store(rig_ok, Ordering::Release);
    let _ = writeln!(
        console,
        "# ipc2c: rig ep={ep} reply={reply} tcb_a={tcb_a} tcb_b={tcb_b} cspace_a={cnode_a} cspace_b={cnode_b} cs_slots={CS_SLOTS} window={CS_WINDOW:?} neg_slots={CS_EMPTY},{CS_EMPTY_B} cs_distinct={} roots_distinct={} tcbs_live={} rig_bytes={RIG_BYTES} ok={}",
        u8::from(cs_distinct),
        u8::from(roots_distinct),
        TCB_COUNT.load(Ordering::Acquire),
        u8::from(rig_ok),
    );
    // ---- Bằng chứng **cấu trúc** (đo lúc nạp, đọc lại từ static; không phải lời khai CPL3).
    let root_a = ROOT[CLIENT].load(Ordering::Acquire);
    let root_b = ROOT[SERVER].load(Ordering::Acquire);
    let stack_top_a = STACK_TOP[CLIENT].load(Ordering::Acquire);
    let stack_top_b = STACK_TOP[SERVER].load(Ordering::Acquire);
    let _ = writeln!(
        console,
        "# ipc2c: load proc=a entry=0x{:x} base=0x{:x} end=0x{:x} pages={} cr3=0x{root_a:x} stack_top=0x{stack_top_a:x} buf_pa=0x{:x}",
        ENTRY[CLIENT].load(Ordering::Acquire),
        ELF_BASE[CLIENT].load(Ordering::Acquire),
        ELF_END[CLIENT].load(Ordering::Acquire),
        ELF_PAGES[CLIENT].load(Ordering::Acquire),
        BUF_PA[CLIENT].load(Ordering::Acquire),
    );
    let _ = writeln!(
        console,
        "# ipc2c: load proc=b entry=0x{:x} base=0x{:x} end=0x{:x} pages={} cr3=0x{root_b:x} stack_top=0x{stack_top_b:x} buf_pa=0x{:x}",
        ENTRY[SERVER].load(Ordering::Acquire),
        ELF_BASE[SERVER].load(Ordering::Acquire),
        ELF_END[SERVER].load(Ordering::Acquire),
        ELF_PAGES[SERVER].load(Ordering::Acquire),
        BUF_PA[SERVER].load(Ordering::Acquire),
    );
    let _ = writeln!(
        console,
        "# ipc2c: frames stage=run frames_before={} frames_added={} frames_after={} frames_total={} frames_left={} elf_pages_a={} elf_pages_b={} stack_top_a=0x{stack_top_a:x} stack_top_b=0x{stack_top_b:x} buf_pa_a=0x{:x} buf_pa_b=0x{:x} frame_src=reuse",
        FRAMES_BEFORE.load(Ordering::Acquire),
        (crate::bootpt::arena_used() as u64)
            .saturating_sub(FRAMES_BEFORE.load(Ordering::Acquire)),
        crate::bootpt::arena_used(),
        FRAMES_TOTAL.load(Ordering::Acquire),
        FRAMES_TOTAL
            .load(Ordering::Acquire)
            .saturating_sub(crate::bootpt::arena_used() as u64),
        ELF_PAGES[CLIENT].load(Ordering::Acquire),
        ELF_PAGES[SERVER].load(Ordering::Acquire),
        BUF_PA[CLIENT].load(Ordering::Acquire),
        BUF_PA[SERVER].load(Ordering::Acquire),
    );
    if !rig_ok {
        finish(console)
    }

    // ---- Vào **client**: `CR3` A + TSS.RSP0 + FPU của TCB + `iretq` (không trả).
    let root_a = ROOT[CLIENT].load(Ordering::Acquire);
    write_cr3_checked(root_a);
    tss::set_rsp0(0, core::ptr::addr_of!(__syscall_stack_top) as u64);
    asm::fpu::bind_current(tcb_a);
    asm::fpu::restore_current();
    CUR.store(CLIENT as u32, Ordering::Release);
    LAST.store(CLIENT as u32, Ordering::Release);
    // Khung **đầu tiên** của cả hai: client vào bằng `enter_user`, server vào lần đầu bằng
    // `load_ctx` tại lần `switch_to` kế (cùng bố cục 22 qword của stub `int 0x80`).
    init_ctx(CLIENT, ENTRY[CLIENT].load(Ordering::Acquire), stack_top_a);
    init_ctx(SERVER, ENTRY[SERVER].load(Ordering::Acquire), stack_top_b);
    let _ = writeln!(
        console,
        "# ipc2c: enter proc=a tcb={tcb_a} cr3=0x{root_a:x} entry=0x{:x} rsp=0x{stack_top_a:x} mode=cpl3 switches=0",
        ENTRY[CLIENT].load(Ordering::Acquire),
    );
    asm::enter_user(
        ENTRY[CLIENT].load(Ordering::Acquire),
        stack_top_a,
        USER_RFLAGS,
    )
}

/// Ghi `CR3` + **đọc lại từ phần cứng**: lệch ⇒ đánh dấu `CR3_READ_OK=false` (TAP 47 đỏ) và in.
fn write_cr3_checked(root: u64) {
    asm::write_cr3(root);
    let read = asm::read_cr3() & !0xFFF;
    if read != root {
        CR3_READ_OK.store(false, Ordering::Release);
        let mut console = Console;
        let _ = writeln!(
            &mut console,
            "# ipc2c: cr3 fail want=0x{root:x} read=0x{read:x} ok=0"
        );
    }
}

/// Chọn tiến trình kế: ưu tiên TCB **`Running`** (core đã chọn sẵn), rồi **`Ready`**, rồi
/// **`Inactive` chưa chạy lần nào**. Không ai chạy được ⇒ in trạng thái **có tên** rồi `None`.
fn pick_next(console: &mut Console) -> Option<usize> {
    if DONE[CLIENT].load(Ordering::Acquire) && DONE[SERVER].load(Ordering::Acquire) {
        return None;
    }
    let states = [state_of(CLIENT), state_of(SERVER)];
    let done = [
        DONE[CLIENT].load(Ordering::Acquire),
        DONE[SERVER].load(Ordering::Acquire),
    ];
    // 1) `Running` — core đã chọn đúng TCB (ví dụ `Reply` đánh thức caller).
    let mut index = 0;
    while index < PROCS {
        if !done[index] && matches!(states[index], Some(TcbState::Running { .. })) {
            return Some(index);
        }
        index += 1;
    }
    // 2) `Ready` — bỏ qua tiến trình vừa chạy nếu cả hai cùng `Ready` (nhường cho bên kia).
    let previous = LAST.load(Ordering::Acquire);
    let mut pass = 0;
    while pass < 2 {
        index = 0;
        while index < PROCS {
            let skip_recent = previous == index as u32 && pass == 0;
            if !done[index] && !skip_recent && states[index] == Some(TcbState::Ready) {
                return Some(index);
            }
            index += 1;
        }
        pass += 1;
    }
    // 3) `Inactive` **chưa** chạy (TCB đã `start_tcb` nhưng chưa `Running` lần nào).
    index = 0;
    while index < PROCS {
        if !done[index]
            && states[index] == Some(TcbState::Inactive)
            && !SAVED[index].load(Ordering::Acquire)
        {
            return Some(index);
        }
        index += 1;
    }
    let _ = writeln!(
        console,
        "# ipc2c: pick fail a={} b={} done_a={} done_b={} err=NoRunnableProc ok=0",
        state_name(states[CLIENT]),
        state_name(states[SERVER]),
        u8::from(done[CLIENT]),
        u8::from(done[SERVER]),
    );
    None
}

/// Đưa tiến trình `index` sang `Running{hart:0}` (cửa **duy nhất**: `start_tcb` cho `Inactive`
/// chưa chạy, `transition_tcb` cho `Ready`). Trả `false` ⇔ lỗi **có tên** (không PANIC).
fn start_proc(index: usize, console: &mut Console) -> bool {
    let tcb = TCB[index].load(Ordering::Acquire);
    if tcb == NO_OBJ {
        let _ = writeln!(console, "# ipc2c: start fail proc={index} err=NoTcb");
        return false;
    }
    let outcome = core_bridge::with_machine(|m: &mut Machine| -> Result<(), KError> {
        let state = m.tcb_state(tcb)?;
        match state {
            TcbState::Running { .. } => Ok(()),
            TcbState::Inactive => {
                m.start_tcb(tcb)?;
                m.transition_tcb(tcb, NonReadyTarget::Running { hart: 0 })
            }
            TcbState::Ready => m.transition_tcb(tcb, NonReadyTarget::Running { hart: 0 }),
            other => {
                let _ = writeln!(
                    console,
                    "# ipc2c: start fail proc={} tcb={tcb} state={} err=NotRunnable",
                    PROC_NAMES[index],
                    state_name(Some(other)),
                );
                Err(KError::IllegalOperation)
            }
        }
    });
    match outcome {
        Ok(()) => true,
        Err(error) => {
            let _ = writeln!(
                console,
                "# ipc2c: start fail proc={} tcb={tcb} err={} code={}",
                PROC_NAMES[index],
                error.name(),
                error.id()
            );
            false
        }
    }
}

/// Đổi sang tiến trình `next`: lưu ngữ cảnh `cur` (nếu có frame), chọn `Running`, đổi `CR3` +
/// đọc lại, đổi FPU, nạp khung (và vùng nhận nếu vừa bị chặn), đổi `CUR`/`LAST`, tăng `SWITCHES`
/// khi `CR3` **thật sự** đổi. Trả `SyscallRet` cho stub asm — nó `iretq` về tiến trình `next`.
fn switch_to(
    console: &mut Console,
    cur: usize,
    next: usize,
    frame: u64,
    result: Option<&vifast_core::syscall::SyscallReturn>,
) -> SyscallRet {
    if let Some(result) = result {
        write_return_frame(frame, result);
    }
    if SAVED[cur].load(Ordering::Acquire) {
        save_ctx(cur, frame);
    }
    if let Some(result) = result {
        ctx_set(cur, W_RAX, result.error);
        ctx_set(cur, W_RDX, result.value);
    }
    if !start_proc(next, console) {
        finish(console)
    }
    let previous = LAST.load(Ordering::Acquire);
    let root = ROOT[next].load(Ordering::Acquire);
    if previous != next as u32 {
        SWITCHES.fetch_add(1, Ordering::AcqRel);
    }
    // **`KT-678`** — đổi `CR3` **thật** rồi so **hai giá trị đọc từ phần cứng**: `cr3_a` = bảng
    // của tiến trình vừa chạy (phải đúng `ROOT[cur]`), `cr3_b` = bảng **sau** `mov cr3` (phải
    // đúng gốc `root`). `cr3_diff` chỉ `1` khi **cả hai** điều kiện đúng — trước KT-678 dòng log
    // in `cr3_diff = root != 0` nên luôn `1`, không so gì.
    let cr3_a = asm::read_cr3() & !0xFFF;
    write_cr3_checked(root);
    let cr3_b = asm::read_cr3() & !0xFFF;
    let cr3_prev = ROOT[cur].load(Ordering::Acquire);
    let cr3_diff = cr3_a != cr3_b && cr3_b == root && cr3_a == cr3_prev;
    if !cr3_diff {
        CR3_SWITCH_OK.store(false, Ordering::Release);
        let _ = writeln!(
            console,
            "# ipc2c: cr3 fail cur={} from=0x{cr3_a:x} to=0x{cr3_b:x} want=0x{root:x} prev=0x{cr3_prev:x} ok=0",
            PROC_NAMES[cur],
        );
    }
    // FPU: lưu của `cur`, khôi phục của `next` (eager — x86_64 không có bit bẩn).
    asm::fpu::save_current();
    asm::fpu::bind_current(TCB[next].load(Ordering::Acquire));
    asm::fpu::restore_current();
    load_ctx(next, frame);
    // Resume một tiến trình vừa bị **chặn** trong IPC ⇒ `rax/r13/r10/r8/r9/r12` từ vùng nhận.
    if BLOCKED[next].load(Ordering::Acquire) {
        BLOCKED[next].store(false, Ordering::Release);
        let _ = inject_recv_area(next, frame);
    }
    CUR.store(next as u32, Ordering::Release);
    LAST.store(next as u32, Ordering::Release);
    let index = SWITCHES.load(Ordering::Acquire);
    let _ = writeln!(
        console,
        "# ipc2c: switch i={index} from={} to={} tcb={} cr3_a=0x{cr3_a:x} cr3=0x{root:x} cr3_b=0x{cr3_b:x} cr3_read=0x{cr3_b:x} cr3_diff={} ok=1",
        if previous == NO_OBJ {
            "-"
        } else {
            PROC_NAMES[previous as usize]
        },
        PROC_NAMES[next],
        TCB[next].load(Ordering::Acquire),
        u8::from(cr3_diff),
    );
    SyscallRet {
        error: ctx_get(next, W_RAX),
        value: ctx_get(next, W_RDX),
    }
}

/// `int 0x80` của hai tiến trình — **một** đường qua `vifast_core::syscall::dispatch` (D2-79).
///
/// `Switched` ⇒ lưu ngữ cảnh + chọn tiến trình kế + `CR3`/FPU/khung ([`switch_to`]); `Exit` ⇒ ghi
/// mã thoát + chuyển tiến trình còn lại; hết cả hai ⇒ [`finish`].
#[allow(clippy::too_many_arguments)]
pub extern "C" fn dispatch(
    nr: u64,
    a0: u64,
    a1: u64,
    mi: u64,
    mr0: u64,
    mr1: u64,
    mr2: u64,
    mr3: u64,
    cs: u64,
    _rip: u64,
    frame: u64,
) -> SyscallRet {
    let mut console = Console;
    let cur = CUR.load(Ordering::Acquire) as usize;
    if cur >= PROCS {
        let _ = writeln!(console, "PANIC: ipc2c: int80 nr={nr} ngoài pha (cur={cur})");
        asm::halt(1)
    }
    let tcb = TCB[cur].load(Ordering::Acquire);
    if tcb == NO_OBJ {
        let _ = writeln!(
            console,
            "PANIC: ipc2c: int80 nr={nr} proc={cur} không có TCB"
        );
        asm::halt(1)
    }
    if cs != u64::from(USER_CS) {
        let _ = writeln!(
            console,
            "# ipc2c: BAD int80 nr={nr} cs=0x{cs:x} (cần 0x{:x})",
            USER_CS
        );
        asm::halt(1)
    }
    // `[calling.x86_64]` — ba syscall gửi có `args[1]` = `MessageInfo` (`rdx`), `args[2..6]` =
    // MR0..3 (`r10/r8/r9/r12`); còn lại `args[0..5] = rdi, rsi, rdx, r10, r8, r9`.
    let args = match nr {
        vifast_abi::SYS_CALL | vifast_abi::SYS_SEND | vifast_abi::SYS_NB_SEND => {
            [a0, mi, mr0, mr1, mr2, mr3]
        }
        _ => [a0, a1, mi, mr0, mr1, mr2],
    };
    let outcome = core_bridge::with_machine(|m| {
        vifast_core::syscall::dispatch(m, tcb, 0, nr, args, &mut X86_64Env)
    });
    match outcome {
        vifast_core::syscall::SyscallOutcome::Return(result) => {
            // Ca âm **có tên** #1: `Call` trên ô rỗng ⇒ `InvalidCapability` (1).
            if nr == vifast_abi::SYS_CALL && cur == CLIENT && result.error != 0 {
                // **`KT-678`** — ô **thật** bị từ chối lấy từ `arg0` của syscall (`a0` = cap slot),
                // không phải hằng `CS_EMPTY`. `slot_empty` đọc lại từ `Machine` (CSpace client)
                // nên dòng log không thể tự khai một ô có cap.
                let slot = args[0];
                NEG_CAP_CODE.store(result.error, Ordering::Release);
                if result.error == u64::from(KError::InvalidCapability.id()) {
                    NEG_CAP_OK.store(true, Ordering::Release);
                    let cnode_a = CSPACE[CLIENT].load(Ordering::Acquire);
                    let empty = core_bridge::with_machine(|m: &mut Machine| -> bool {
                        (slot as usize) < CS_SLOTS && m.cap_at(cnode_a, slot as usize).is_err()
                    });
                    if !empty {
                        NEG_CAP_EMPTY_OK.store(false, Ordering::Release);
                    }
                    let seen = NEG_CAP_COUNT.fetch_add(1, Ordering::AcqRel);
                    if seen < NEG_CAP_SLOT.len() as u64 {
                        NEG_CAP_SLOT[seen as usize].store(slot, Ordering::Release);
                    }
                    let _ = writeln!(
                        console,
                        "# ipc2c: neg cap slot={slot} cspace={cnode_a} slot_empty={} err={} code={} named=1 panic=0 ok=1",
                        u8::from(empty),
                        KError::InvalidCapability.name(),
                        result.error,
                    );
                }
            }
            write_return_frame(frame, &result);
            SyscallRet {
                error: result.error,
                value: result.value,
            }
        }
        vifast_core::syscall::SyscallOutcome::Exit { code } => {
            EXIT_CODE[cur].store(code, Ordering::Release);
            DONE[cur].store(true, Ordering::Release);
            BLOCKED[cur].store(false, Ordering::Release);
            asm::fpu::save_current();
            let state = state_of(cur);
            let _ = writeln!(
                console,
                "# ipc2c: exit proc={} tcb={tcb} code={code} state={} done=1 ok=1",
                PROC_NAMES[cur],
                state_name(state),
            );
            let Some(next) = pick_next(&mut console) else {
                finish(&mut console)
            };
            switch_to(&mut console, cur, next, frame, None)
        }
        vifast_core::syscall::SyscallOutcome::Switched { state } => {
            // Chặn **trong IPC** ⇒ lần resume phải nạp `rax/r13/...` từ vùng nhận (không có
            // `SyscallReturn`). Ghi bằng chứng **kernel-side** ngay tại đây.
            let blocked = matches!(
                state,
                TcbState::BlockedOnSend { .. }
                    | TcbState::BlockedOnRecv { .. }
                    | TcbState::BlockedOnReply { .. }
            );
            BLOCKED[cur].store(blocked, Ordering::Release);
            if cur == CLIENT && matches!(state, TcbState::BlockedOnSend { call: true, .. }) {
                let mr0 = core_bridge::with_machine(|m: &mut Machine| {
                    let ep = EP.load(Ordering::Acquire);
                    if ep == NO_OBJ {
                        return None;
                    }
                    m.endpoint_last_mr(ep).ok().flatten()
                });
                if let Some(mr0) = mr0 {
                    let ok = mr0 == REQ;
                    CALL_MSG_OK.store(ok, Ordering::Release);
                    let _ = writeln!(
                        console,
                        "# ipc2c: msg dir=call from=a to=b label={LABEL_CALL} len=1 mr0={mr0} blocked=1 named=1 ok={}",
                        u8::from(ok),
                    );
                }
            }
            save_ctx(cur, frame);
            let Some(next) = pick_next(&mut console) else {
                finish(&mut console)
            };
            switch_to(&mut console, cur, next, frame, None)
        }
        vifast_core::syscall::SyscallOutcome::Halt { code } => {
            let _ = writeln!(console, "# ipc2c: halt code={code} nr={nr}");
            asm::halt(code as u32)
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Ca âm **đọc chéo** — hook `#PF` của user trong pha này (gọi từ `trap.rs`)
// ---------------------------------------------------------------------------------------------

/// Hook cho `#PF` **của CPL3** trong pha mốc 2c. Trả `Some(resume_va)` ⇔ fault **đúng** hợp đồng
/// ca âm đọc chéo; `None` ⇒ handler chung in `# exc:` rồi `halt` (fail-closed).
///
/// Điều kiện **đo được** (lệch một điều kiện là `None`, không resume mù):
/// 1. pha đang `ACTIVE` và tiến trình đang chạy là **server**;
/// 2. `cs = USER_CS` (fault từ CPL3, không phải kernel), `cr2 = CROSS_VA`, `err` là **đọc trang
///    chưa map từ CPL3** (`P=0`, `U=1`);
/// 3. điểm resume đọc từ **PA** của trang IPC buffer của server (server ghi lúc `_start`):
///    `ELF_BASE[B] <= resume < ELF_END[B]` — và trang chứa nó **đã map** trong bảng đang chạy;
/// 4. canary ở trang riêng của client **còn nguyên** (không bị đọc/ghi chéo).
pub fn on_user_fault(cr2: u64, err: u64, rip: u64, cs: u64) -> Option<u64> {
    if !active() || CUR.load(Ordering::Acquire) as usize != SERVER {
        return None;
    }
    if cs != u64::from(USER_CS) || cr2 != CROSS_VA {
        return None;
    }
    // `#PF` do **đọc** trang chưa map từ CPL3: `P = 0`, `W = 0`, `U = 1`.
    if err & 0x1 != 0 || err & 0x2 != 0 || err & 0x4 == 0 {
        return None;
    }
    let buf_pa = BUF_PA[SERVER].load(Ordering::Acquire);
    if buf_pa == 0 {
        return None;
    }
    let resume = asm::read_u64(buf_pa + MARK_OFFSET);
    let base = ELF_BASE[SERVER].load(Ordering::Acquire);
    let end = ELF_END[SERVER].load(Ordering::Acquire);
    if resume == 0 || base == 0 || resume < base || resume >= end {
        return None;
    }
    // Trang chứa điểm resume phải **có mặt** trong bảng trang đang chạy (đọc `CR3` thật).
    if !va_mapped_user(asm::read_cr3() & !0xFFF, resume) {
        return None;
    }
    // Canary của trang riêng phía client: đọc **PA** (identity map) — không qua VA của B.
    let canary_pa = CANARY_PA.load(Ordering::Acquire);
    if canary_pa == 0 {
        return None;
    }
    let canary_ok = asm::read_u64(canary_pa) == CANARY;
    CROSS_CANARY_OK.store(canary_ok, Ordering::Release);
    CROSS_HITS.fetch_add(1, Ordering::AcqRel);
    CROSS_CR2.store(cr2, Ordering::Release);
    CROSS_ERR.store(err, Ordering::Release);
    CROSS_RIP.store(rip, Ordering::Release);
    CROSS_CS.store(cs, Ordering::Release);
    CROSS_RESUME.store(resume, Ordering::Release);
    CROSS_OK.store(true, Ordering::Release);
    let mut console = Console;
    let _ = writeln!(
        &mut console,
        "# ipc2c: neg cross va=0x{cr2:x} err=0x{err:x} cs=0x{cs:x} rip=0x{rip:x} resume=0x{resume:x} proc=b fault=1 canary_intact={} ok=1",
        u8::from(canary_ok),
    );
    Some(resume)
}

/// `true` ⇔ `va` có leaf **present + US = 1** trong bảng trang `cr3` (walk 4 cấp thật, đọc bằng
/// `asm::read_u64` trên identity map — không `unsafe`, không cấp phát).
fn va_mapped_user(cr3: u64, va: u64) -> bool {
    let mut table = cr3 & !0xFFF;
    let mut level = 3u32;
    while level > 0 {
        let index = ((va >> (12 + level * 9)) & 0x1FF) as u64;
        let entry = asm::read_u64(table + index * 8);
        if entry & 1 == 0 {
            return false;
        }
        // `PS` ở cấp PDPT/PD ⇒ trang lớn (2 MiB/1 GiB). Ảnh không dùng, nhưng xử lý cho đúng.
        if level > 1 && entry & (1 << 7) != 0 {
            return entry & (1 << 2) != 0;
        }
        table = entry & 0x000F_FFFF_FFFF_F000;
        level -= 1;
    }
    let leaf = asm::read_u64(table + ((va >> 12) & 0x1FF) * 8);
    leaf & 1 != 0 && leaf & (1 << 2) != 0
}

// ---------------------------------------------------------------------------------------------
// Kết thúc: đo bất biến, in dòng tổng + TAP 47, trả chuỗi boot
// ---------------------------------------------------------------------------------------------

/// Hết cả hai tiến trình: trả `CR3` về gốc ảnh, đo toàn bộ bất biến (đọc từ `Machine` + `static`),
/// in `# ipc2c: done …`, phát TAP 47 rồi trả chuỗi boot về `bootchain::run`.
fn finish(console: &mut Console) -> ! {
    // Trả `CR3` về cây gốc **trước** khi chạy tiếp PCI/SMP (cùng bài học `KT-340b`).
    let boot_root = BOOT_ROOT.load(Ordering::Acquire);
    if boot_root != 0 {
        asm::write_cr3(boot_root);
    }
    syscall_env::set_ipc_buffer_va(None);
    PHASE.store(PHASE_DONE, Ordering::Release);
    FRAMES_AFTER.store(crate::bootpt::arena_used() as u64, Ordering::Release);
    CR4_AFTER.store(asm::read_cr4(), Ordering::Release);

    let ep = EP.load(Ordering::Acquire);
    let reply = REPLY.load(Ordering::Acquire);
    let load_ok = LOAD_OK.load(Ordering::Acquire);
    let rig_ok = RIG_OK.load(Ordering::Acquire);
    let caps_ok = CAPS_OK.load(Ordering::Acquire);
    let cap_xfer = if ep != NO_OBJ {
        cap_transfer_ok(ep)
    } else {
        false
    };
    let call_ok = CALL_MSG_OK.load(Ordering::Acquire);
    // `Reply`: đọc **vùng nhận** của client (nguồn 1) — label + MR0.
    let client_tcb = TCB[CLIENT].load(Ordering::Acquire);
    let reply_area = if client_tcb != NO_OBJ {
        core_bridge::with_machine(|m: &mut Machine| m.tcb_ipc_area(client_tcb).ok())
    } else {
        None
    };
    let (reply_label_ok, reply_mr0) = match reply_area {
        Some(area) => match area.info {
            Some(info) => (
                info.label() == LABEL_REPLY && info.length() == 1,
                area.mr(0).unwrap_or(NO_U64),
            ),
            None => (false, NO_U64),
        },
        None => (false, NO_U64),
    };
    REPLY_VALUE.store(reply_mr0, Ordering::Release);
    REPLY_MSG_OK.store(reply_label_ok && reply_mr0 == REQ + 1, Ordering::Release);
    if reply_label_ok {
        let _ = writeln!(
            console,
            "# ipc2c: msg dir=reply from=b to=a label={LABEL_REPLY} len=1 mr0={reply_mr0} blocked=1 resolved=1 ok={}",
            u8::from(reply_mr0 == REQ + 1),
        );
    }

    let root_a = ROOT[CLIENT].load(Ordering::Acquire);
    let root_b = ROOT[SERVER].load(Ordering::Acquire);
    // **`KT-678`** — bằng chứng `cr3_diff` nay đọc từ **các lần đổi CR3 thật** (`CR3_SWITCH_OK`:
    // mỗi lần `mov cr3`, so `cr3_a`/`cr3_b` đọc từ phần cứng + khớp gốc), không phải `root != 0`.
    let cr3_switch_ok = CR3_SWITCH_OK.load(Ordering::Acquire);
    let cr3_diff = cr3_switch_ok && root_a != root_b;
    let switches = SWITCHES.load(Ordering::Acquire);
    let cr3_read_ok = CR3_READ_OK.load(Ordering::Acquire);
    let pa_a = LOAD_PA_A.load(Ordering::Acquire);
    let pa_b = LOAD_PA_B.load(Ordering::Acquire);
    let pa_diff = pa_a != pa_b && pa_a != 0 && pa_b != 0;
    let exit_a = EXIT_CODE[CLIENT].load(Ordering::Acquire);
    let exit_b = EXIT_CODE[SERVER].load(Ordering::Acquire);
    let done_a = DONE[CLIENT].load(Ordering::Acquire);
    let done_b = DONE[SERVER].load(Ordering::Acquire);
    // **`KT-678`** — hai ô **thật** bị từ chối (đọc từ `arg0` của `Call`), khác nhau, trong
    // `[0, CS_SLOTS)`, và **cả hai** đọc lại từ `Machine` là rỗng (`NEG_CAP_EMPTY_OK`).
    let neg_slot_a = NEG_CAP_SLOT[0].load(Ordering::Acquire);
    let neg_slot_b = NEG_CAP_SLOT[1].load(Ordering::Acquire);
    let neg_cap_slots_ok = NEG_CAP_COUNT.load(Ordering::Acquire) == 2
        && neg_slot_a != neg_slot_b
        && (neg_slot_a as usize) < CS_SLOTS
        && (neg_slot_b as usize) < CS_SLOTS
        && NEG_CAP_EMPTY_OK.load(Ordering::Acquire);
    let neg_cap = NEG_CAP_OK.load(Ordering::Acquire) && neg_cap_slots_ok;
    let neg_cross = CROSS_OK.load(Ordering::Acquire)
        && CROSS_HITS.load(Ordering::Acquire) == 1
        && CROSS_CR2.load(Ordering::Acquire) == CROSS_VA
        && CROSS_CS.load(Ordering::Acquire) == u64::from(USER_CS)
        && CROSS_CANARY_OK.load(Ordering::Acquire);
    let reply_ok = REPLY_MSG_OK.load(Ordering::Acquire);
    let cr4_before = CR4_BEFORE.load(Ordering::Acquire);
    let cr4_after = CR4_AFTER.load(Ordering::Acquire);
    let smep_smap_kept = cr4_before == cr4_after;
    let tcb_count = live_tcbs();
    let all = load_ok
        && rig_ok
        && caps_ok
        && cap_xfer
        && call_ok
        && reply_ok
        && pa_diff
        && cr3_diff
        && switches >= 3
        && cr3_read_ok
        && done_a
        && done_b
        && exit_a == REQ + 1
        && exit_b == 0
        && neg_cap
        && neg_cross
        && smep_smap_kept
        && tcb_count >= 2;
    let _ = writeln!(
        console,
        "# ipc2c: done procs={PROCS} tcb_a={} tcb_b={} cspace_a={} cspace_b={} cs_distinct={} ep={ep} reply={reply} same_va=0x{IPC_VA:x} pa_a=0x{pa_a:x} pa_b=0x{pa_b:x} pa_diff={} cr3_a=0x{root_a:x} cr3_b=0x{root_b:x} cr3_diff={} switches={switches} switch_min=3 cr3_read_ok={} cap_ep=1 cap_xfer={} ipc_call={} ipc_reply={} reply_mr0={reply_mr0} exit_a={exit_a} exit_b={exit_b} neg_cap={} neg_cap_code={} neg_cap_slots={neg_slot_a},{neg_slot_b} cr3_switch_ok={} neg_cross={} cross_cr2=0x{:x} cross_cs=0x{:x} cross_hits={} canary_intact={} tcbs_live={tcb_count} cr4_before=0x{cr4_before:x} cr4_after=0x{cr4_after:x} smep_smap_kept={} frames_before={} frames_after={} frames_total={} ok={}",
        TCB[CLIENT].load(Ordering::Acquire),
        TCB[SERVER].load(Ordering::Acquire),
        CSPACE[CLIENT].load(Ordering::Acquire),
        CSPACE[SERVER].load(Ordering::Acquire),
        u8::from(CSPACE[CLIENT].load(Ordering::Acquire) != CSPACE[SERVER].load(Ordering::Acquire)),
        u8::from(pa_diff),
        u8::from(cr3_diff),
        u8::from(cr3_read_ok),
        u8::from(cap_xfer),
        u8::from(call_ok),
        u8::from(reply_ok),
        u8::from(neg_cap),
        NEG_CAP_CODE.load(Ordering::Acquire),
        u8::from(cr3_switch_ok),
        u8::from(neg_cross),
        CROSS_CR2.load(Ordering::Acquire),
        CROSS_CS.load(Ordering::Acquire),
        CROSS_HITS.load(Ordering::Acquire),
        u8::from(CROSS_CANARY_OK.load(Ordering::Acquire)),
        u8::from(smep_smap_kept),
        FRAMES_BEFORE.load(Ordering::Acquire),
        FRAMES_AFTER.load(Ordering::Acquire),
        FRAMES_TOTAL.load(Ordering::Acquire),
        u8::from(all),
    );
    let _ = writeln!(
        console,
        "# ipc2c: cr3 switches={switches} boot=0x{boot_root:x} a=0x{root_a:x} b=0x{root_b:x} readback_ok={} resume=0x{:x} cross_rip=0x{:x}",
        u8::from(cr3_read_ok),
        CROSS_RESUME.load(Ordering::Acquire),
        CROSS_RIP.load(Ordering::Acquire),
    );
    crate::check(
        console,
        TAP_NO,
        "umode: ipc2c 2 procs cr3 + call/recv/reply",
        all,
    );
    crate::bootchain::run(console)
}
