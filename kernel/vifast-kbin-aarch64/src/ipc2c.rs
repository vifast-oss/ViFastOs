// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-453`** (`D2-314`, mốc **2c** parity aarch64) — **hai tiến trình EL0 độc lập** trao đổi
//! **IPC `Call`/`Recv`/`Reply`** qua `Endpoint` của core, với **VSpace riêng** (bảng trang riêng
//! + `ASID` riêng), **CSpace riêng** (cnode riêng) và **TCB riêng**; kernel **đổi `TTBR0`/`ASID`
//! thật** mỗi lần chuyển tiến trình.
//!
//! # Mốc 2b để lại gì (đo được, không phải suy đoán)
//!
//! `KT-443` (`D2-313`, mốc 2b) đã có **TCB riêng** cho tác vụ `run` + **vòng lập lịch tối thiểu**
//! (`sched2b::schedule`) đưa shell U-mode sống lại — nhưng **một** VSpace: chính nó ghi
//! `map_calls=0` và `ttbr0` **không đổi** (`vifast-plat-aarch64::syscall_env::tcb_vspace` trả
//! `Failed(Busy)` cho `vspace != 0`). Mốc 2c đóng đúng giới hạn ấy bằng **ba** nửa:
//!
//! 1. **VSpace thứ hai** (`ASID = 2`) dựng ở [`load`] — nơi còn `&mut VSpace` (`high_entry`);
//! 2. **chuyển `TTBR0`/`ASID` thật** ([`switch_ttbr0`] → `vspace::activate_low`), `TTBR1` (nửa
//!    cao kernel) **giữ nguyên** — đúng mô hình "user half per-process, kernel half global";
//! 3. **chuyển ngữ cảnh đầy đủ** ([`save_context`]/[`restore`] + `asm::eret_restore`): 31 ô khung
//!    trap (`x0..x18`, `x29`, `x30`, **và `x19..x28`** — nhóm callee-saved mà `KT-453` thêm vào
//!    khung) + `ELR_EL1` + `SPSR_EL1` + `SP_EL0`, nên tiến trình bị chặn **giữa** một `svc` chạy
//!    lại **đúng** điểm cũ với **đúng** trạng thái.
//!
//! # Hai tiến trình (và vì sao chúng ở **cùng một VA**)
//!
//! | | tên | VSpace | `ASID` | CSpace | chương trình | vai trò |
//! |---|---|---|---|---|---|---|
//! | **a** | client | ảnh (`VSPACE_ID = 1`) | 1 | `cnode_c` (8 ô) | `ipc_client.elf` | `Call` + ca âm "cap rỗng" |
//! | **b** | server | **mới** (`ASID_B = 2`) | 2 | `cnode_s` (8 ô) | `ipc_server.elf` | `Recv` + `Reply` |
//!
//! Hai ELF được liên kết ở **cùng** `IPC_VA = 0x71A0_0000` — **cố ý**: nếu kernel chỉ có **một**
//! bảng trang thì tiến trình thứ hai sẽ chạy **chính mã của tiến trình thứ nhất** (cùng VA ⇒ cùng
//! PA) và phép đo "hai tiến trình" là dán nhãn. Vì vậy [`load`] đo PA của **cùng** VA trên **hai**
//! bảng (`pa_a`/`pa_b`, in `pa_diff=1`) và mỗi tiến trình in banner `.rodata` **của riêng nó**
//! (`# ipc: client up` / `# ipc: server up`) — hai dòng ấy trong log là bằng chứng **nội dung**,
//! còn `pa_diff`/`ttbr0_diff` là bằng chứng **cấu trúc**.
//!
//! # Luồng thật (đúng thứ tự xảy ra trên ảnh)
//!
//! ```text
//!   [high_entry]  ipc2c::load  — dựng VSpace B, nạp server vào B, client vào A (1 VA, 2 PA)
//!   [pha IPC]     setup        — 1 Untyped 4 KiB ⇒ 2 TCB + Endpoint + Reply + 2 cnode riêng;
//!                                giải phóng 3 dải user đã chết của pha ramdisk, đăng ký **một**
//!                                dải cho vùng VA chung (KHÔNG nới MAX_USER_RANGES)
//!   run            switch_ttbr0(a) + eret  →  client: put, Call(ô rỗng) ⇒ InvalidCapability 1,
//!                                            Call(ep) ⇒ chưa ai Recv ⇒ core **chặn**
//!                                            (BlockedOnSend{call=1}) ⇒ Switched
//!   switch_entry   save(a) → pick b → switch_ttbr0(b) → restore(b) → eret
//!   server         put, Recv(ep, reply) ⇒ **lấy** message đang chờ (Reply.caller = a),
//!                                            Send(reply) ⇒ giao 43 cho a + đánh thức a
//!   switch_entry   save(b) → pick a (Ready) → switch_ttbr0(a) → **nạp x0..x6 từ vùng nhận**
//!                                            (Call chặn không có `SyscallReturn`) → eret
//!   client         Exit(MR0 = 43)  ⇒  kernel đọc `exit_code` **và** MR0 của vùng nhận
//!   switch_entry   pick b → switch_ttbr0(b) → restore(b) → server Exit(0)
//!   finish         dựng dòng `# umode: ipc procs=2 …` + TAP 38 → quay lại `sched2b::schedule`
//! ```
//!
//! # Ca âm **có tên**, không PANIC (hai ca, hai tầng)
//!
//! 1. **EL0**: client `Call` trên ô CSpace **rỗng** (ô 6) ⇒ core trả `InvalidCapability` (mã 1);
//!    kernel ghi lại mã **có tên** ([`observe`]) rồi chương trình **đi tiếp** — không PANIC.
//! 2. **Endpoint chưa bind**: `Call` thật của client tới `Endpoint` **chưa có ai `Recv`** ⇒ core
//!    **chặn có tên** (`BlockedOnSend{call=1}`, in `# umode: ipc call unbound …`) thay vì panic;
//!    server `Recv` sau đó giao đúng message ấy (`Reply.caller` được gắn) — nên "chưa bind" được
//!    đo là **trạng thái có tên**, không phải treo im lặng.
//!
//! # Bất biến (đo được, không phải lời hứa)
//!
//! - **0 `unsafe` mới** trong crate ảnh (`vifast-kbin-aarch64`) — luật **R5** (D2-17) **cưỡng
//!   chế** điều này và nó chạy trong `v2 check`, nên mọi thứ ở đây chỉ đi qua API công khai của
//!   `Machine`, `VSpace`, `bootmem`; **0 `unwrap`** (chỉ `unwrap_or`). **Hai** khối asm nội tuyến
//!   mới nằm ở `vifast-plat-aarch64::asm` — crate kiến trúc **đã** thuộc danh sách đóng D2-17 và
//!   **đã** chứa toàn bộ asm của kiến trúc (`eret_to_el0`, `read_ttbr0_el1`, `write_elr_el1`, …):
//!   mỗi hàm mới (`read_sp_el0`, `eret_restore`) là **một** khối `asm!(…)` theo **đúng** khuôn cũ,
//!   và `eret_restore` là **bắt buộc** vì `eret` phải nạp lại **31** thanh ghi từ khung (không có
//!   intrinsic an toàn nào làm việc đó).
//! - **Không nới** `MAX_*`: 1 Untyped (4 KiB) cho cả rig; `MAX_USER_RANGES = 8` **giữ nguyên** —
//!   3 dải đã chết được **giải phóng** rồi **tái dùng** (xem `userload::release_range`).
//! - **Không `cfg(target_arch)`** trong `vifast-core`; core **không** bị sửa (chỉ gọi API công
//!   khai: `retype`/`copy`/`put_cap`/`tcb_configure`/`recv`/`send`/`exit`/`tcb_ipc_area`/…).
//! - TAP 1..37 của các mốc trước **giữ nguyên**; mốc 2c chỉ **thêm** TAP 38.

use core::fmt::Write;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use vifast_core::{KError, Machine, NonReadyTarget, ObjId, TcbState};
use vifast_plat_aarch64::sysreg::{TTBR_ASID_MASK, TTBR_ASID_SHIFT, TTBR_BADDR_MASK};
use vifast_plat_aarch64::umode::{
    spsr_el0, spsr_el1h, FRAME_SLOTS, FRAME_X0, FRAME_X1, FRAME_X2, FRAME_X3,
};
use vifast_plat_aarch64::userload;
use vifast_plat_aarch64::vspace::{activate_low, VSpaceId};
use vifast_plat_aarch64::{asm, core_bridge, debug_halt};

use crate::ipc2c_setup::{proc_of, setup, state_name, state_of, PROC_NAMES};
use crate::{tap, Console};

// **`KT-457`** — pha **nạp + dựng rig** nằm ở `ipc2c_setup` (tách để mỗi tệp < 900 dòng, R1);
// đường dẫn công khai `ipc2c::load`/`ipc2c::active`/… giữ nguyên nhờ re-export dưới đây.
pub use crate::ipc2c_setup::{active, current, finished, load, ok};

/// Số TAP của mốc 2c — TAP **cuối** của ảnh kiểm (`main.rs::TAP_TESTS`).
pub const TAP_NO: usize = 38;

/// VA **dùng chung** cho **hai** chương trình IPC (mỗi chương trình một VSpace) — xem §"vì sao
/// cùng một VA" ở đầu tệp. Trùng `Program::at(0x71A0_0000)` trong `build.rs`.
pub const IPC_VA: u64 = 0x71A0_0000;
/// Đỉnh stack U-mode của **mỗi** tiến trình (một trang, mọc xuống) — cùng VA ở **hai** VSpace.
pub(crate) const IPC_STACK_TOP: u64 = 0x71A0_D000;
/// Số trang stack mỗi tiến trình (một trang 4 KiB — đủ cho chương trình tối giản).
pub(crate) const IPC_STACK_PAGES: usize = 1;
/// `e_machine` của AArch64 — cùng hằng với `ramdisk::EM_AARCH64` (một giá trị, hai nơi dùng).
pub(crate) const EM_AARCH64: u16 = crate::ramdisk::EM_AARCH64;

/// `ASID` của VSpace **thứ hai** (server) — `1` là của ảnh (`bootmmu::VSPACE_ID`).
pub(crate) const ASID_B: VSpaceId = 2;

/// Cửa sổ 2 MiB của **GIC** (GICD `0x0800_0000` + GICC `0x0801_0000` + GICR `0x080A_0000`): map
/// **một block mức 2** thay vì 4 bảng mức 3 ⇒ tiết kiệm frame (arena chỉ còn 17 frame).
pub(crate) const GIC_BLOCK_VA: u64 = 0x0800_0000;
/// Cửa sổ 2 MiB của **PL011** (`0x0900_0000`) — kernel in log khi `TTBR0` là bảng của server.
pub(crate) const UART_BLOCK_VA: u64 = 0x0900_0000;
/// `level` của block descriptor 2 MiB (AArch64: mức 2 với granule 4 KiB).
pub(crate) const BLOCK_LEVEL: usize = 2;
/// Đo **được** (không phải hằng kiến trúc): hai cửa sổ trên phải thật sự là 2 MiB và căn 2 MiB.
pub(crate) const BLOCK_BYTES: u64 = 0x20_0000;

/// Kích thước Untyped của rig (một frame 4 KiB): 2 TCB (2×512) + Endpoint 64 + Reply 64 +
/// root cnode 16 ô (64 + 16×48 = 832) + 2 cnode 8 ô (2×(64 + 8×48) = 896) = **2.880 B** < 4.096.
pub(crate) const RIG_BYTES: usize = 0x1000;

/// Ô của **root cnode** của rig (16 ô).
pub(crate) const RIG_UNTYPED: usize = 0;
/// Ô cap `Tcb` của client trong rig.
pub(crate) const RIG_TCB_A: usize = 1;
/// Ô cap `Tcb` của server trong rig.
pub(crate) const RIG_TCB_B: usize = 2;
/// Ô cap `Endpoint` dùng chung trong rig.
pub(crate) const RIG_EP: usize = 3;
/// Ô cap `Reply` trong rig.
pub(crate) const RIG_REPLY: usize = 4;
/// Ô cap `CNode` của client (tham số `cspace?` của `Tcb.Configure`).
pub(crate) const RIG_CSPACE_A: usize = 5;
/// Ô cap `CNode` của server (tham số `cspace?`).
pub(crate) const RIG_CSPACE_B: usize = 6;
/// Số ô của root cnode của rig.
pub(crate) const RIG_SLOTS: usize = 16;

/// Số ô CSpace **riêng** của mỗi tiến trình (8 ô — `cnode_c`/`cnode_s`).
pub(crate) const CS_SLOTS: usize = 8;
/// Ô 0 = cap `CNode` của **chính** CSpace (`[cspace].slot0 = CS_SELF` của `spec/abi.toml`).
pub(crate) const CS_SELF: usize = 0;
/// Ô 1 = cap `Endpoint` dùng chung (client `Call`, server `Recv`).
pub(crate) const CS_EP: usize = 1;
/// Ô 2 = cap `Reply` — **chỉ** server có (bên nhận cấp, QD §3.2).
pub(crate) const CS_REPLY: usize = 2;
/// Ô 6 = **cố ý để rỗng** — ca âm "Call không có cap" của client.
pub(crate) const CS_EMPTY: usize = 6;

/// Ưu tiên của hai TCB — cùng mức để ready-queue FIFO (không phải "ai cũng ưu tiên cao").
pub(crate) const PROC_PRIORITY: u8 = 10;
/// `u8::MAX` = trần ưu tiên của core (tham số `max_priority` của `Tcb.SetPriority`).
pub(crate) const PROC_MAX_PRIORITY: u8 = u8::MAX;

/// `u32::MAX` = "chưa có".
pub(crate) const NO_OBJ: u32 = u32::MAX;
/// Chỉ số tiến trình: **a** = client (VSpace ảnh), **b** = server (VSpace mới).
pub(crate) const CLIENT: usize = 0;
/// Chỉ số tiến trình: server.
pub(crate) const SERVER: usize = 1;
/// Số tiến trình của phép đo.
pub(crate) const PROCS: usize = 2;
/// "Chưa tiến trình nào chạy" (`LAST_PROC`).
const NO_PROC: u32 = 2;

/// Nhãn `MessageInfo` mà client gửi — **cùng giá trị** với `LABEL_CALL` trong `ipc_client.rs`;
/// kernel dùng nó để chứng minh message nhận được **đúng** là message của phép đo.
const LABEL_CALL: u32 = 0x1C0;
/// Nhãn `Reply` mà server gửi (khác `LABEL_CALL` để log phân biệt **chiều**).
const LABEL_REPLY: u32 = 0x1C1;

/// Pha của mốc 2c (`u8` để in log).
pub(crate) const PHASE_IDLE: u32 = 0;
/// Đang chạy hai tiến trình.
pub(crate) const PHASE_ACTIVE: u32 = 1;
/// Đã in TAP 38 và quay lại vòng lập lịch.
pub(crate) const PHASE_DONE: u32 = 2;

/// ELF của **client** (bên gọi) — sinh bởi `build.rs` từ `v2/user/programs/ipc_client.rs`.
pub(crate) const CLIENT_ELF: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/ipc_client.elf"));
/// ELF của **server** (bên nhận) — cùng VA liên kết, **hai** VSpace.
pub(crate) const SERVER_ELF: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/ipc_server.elf"));

// ---------------------------------------------------------------------------------------------
// Trạng thái (kernel giữ; mọi kết luận đọc từ đây + từ `Machine`, không tin lời U-mode)
// ---------------------------------------------------------------------------------------------

/// Pha hiện tại.
pub(crate) static PHASE: AtomicU32 = AtomicU32::new(PHASE_IDLE);
/// `true` ⇔ [`load`] (dựng VSpace B + nạp hai ELF) đã xong.
pub(crate) static LOAD_OK: AtomicBool = AtomicBool::new(false);
/// `true` ⇔ [`setup`] (rig + dải user) đã xong.
pub(crate) static SETUP_OK: AtomicBool = AtomicBool::new(false);
/// `true` ⇔ TAP 38 xanh.
pub(crate) static OK: AtomicBool = AtomicBool::new(false);
/// TCB của hai tiến trình (`NO_OBJ` = chưa cấp).
pub(crate) static TCB: [AtomicU32; PROCS] = [const { AtomicU32::new(NO_OBJ) }; PROCS];
/// CSpace (cnode) **riêng** của hai tiến trình.
pub(crate) static CSPACE: [AtomicU32; PROCS] = [const { AtomicU32::new(NO_OBJ) }; PROCS];
/// `Endpoint` dùng chung + `Reply` của server (id object, để in bằng chứng).
pub(crate) static EP: AtomicU32 = AtomicU32::new(NO_OBJ);
/// `Reply` object (server cấp).
pub(crate) static REPLY: AtomicU32 = AtomicU32::new(NO_OBJ);

// ---- VSpace: gốc bảng + ASID + số đo **đọc từ phần cứng** (`TTBR0_EL1`)
/// Gốc bảng nửa thấp của VSpace **a** (ảnh).
pub(crate) static ROOT_A: AtomicU64 = AtomicU64::new(0);
/// Gốc bảng nửa thấp của VSpace **b** (server) — dựng ở [`load`].
pub(crate) static ROOT_B: AtomicU64 = AtomicU64::new(0);
/// `ASID` của VSpace **a** (đọc từ `VSpace::id` lúc nạp — không chép hằng của ảnh).
pub(crate) static ASID_A: AtomicU64 = AtomicU64::new(0);
/// Giá trị `TTBR0_EL1` **thật** sau lần chuyển gần nhất sang **a**.
pub(crate) static TTBR0_A: AtomicU64 = AtomicU64::new(0);
/// Giá trị `TTBR0_EL1` **thật** sau lần chuyển gần nhất sang **b**.
pub(crate) static TTBR0_B: AtomicU64 = AtomicU64::new(0);
/// `entry` của hai ELF (VA tuyệt đối, đo từ loader).
pub(crate) static ENTRY: [AtomicU64; PROCS] = [const { AtomicU64::new(0) }; PROCS];
/// Đỉnh stack U-mode của hai tiến trình.
pub(crate) static STACK_TOP: [AtomicU64; PROCS] = [const { AtomicU64::new(0) }; PROCS];
/// Số trang ELF đã map (đo từ loader; stack là hằng 1 trang).
pub(crate) static ELF_PAGES: [AtomicU64; PROCS] = [const { AtomicU64::new(0) }; PROCS];
/// Số byte ELF nhúng (đo từ `include_bytes!`).
pub(crate) static ELF_BYTES: [AtomicU64; PROCS] = [const { AtomicU64::new(0) }; PROCS];
/// PA của **cùng** `IPC_VA` trên **hai** bảng (bằng chứng "hai VSpace", không phải hai nhãn).
pub(crate) static PA_AT_VA: [AtomicU64; PROCS] = [const { AtomicU64::new(0) }; PROCS];

// ---- Số đo frame của arena (trước/sau khi dựng VSpace B + nạp hai ELF)
pub(crate) static FRAMES_BEFORE: AtomicU64 = AtomicU64::new(0);
/// Số frame **đang dùng** sau [`load`].
pub(crate) static FRAMES_AFTER_LOAD: AtomicU64 = AtomicU64::new(0);
/// Số frame **đang dùng** ngay **trước** [`setup`] (các pha K5/ramdisk chạy giữa `load` và
/// `setup` nên hiệu `after_load → after_setup` **không** phải chi phí của pha IPC).
pub(crate) static FRAMES_BEFORE_SETUP: AtomicU64 = AtomicU64::new(0);
/// Số frame **đang dùng** sau [`setup`].
pub(crate) static FRAMES_AFTER_SETUP: AtomicU64 = AtomicU64::new(0);
/// Tổng số frame của arena boot.
pub(crate) static FRAMES_TOTAL: AtomicU64 = AtomicU64::new(0);

// ---- Ngữ cảnh đã lưu: khung trap 31 ô + ba thanh ghi mà `eret` dùng (`ELR`/`SPSR`/`SP_EL0`)
/// Khung trap của mỗi tiến trình (31 ô × 8 B) — **đúng** bố cục `main.rs::vec_common`.
static SAVE_FRAME: [[AtomicU64; FRAME_SLOTS]; PROCS] =
    [const { [const { AtomicU64::new(0) }; FRAME_SLOTS] }; PROCS];
/// `ELR_EL1` (điểm về EL0) của mỗi tiến trình.
static SAVE_ELR: [AtomicU64; PROCS] = [const { AtomicU64::new(0) }; PROCS];
/// `SPSR_EL1` của mỗi tiến trình.
static SAVE_SPSR: [AtomicU64; PROCS] = [const { AtomicU64::new(0) }; PROCS];
/// `SP_EL0` của mỗi tiến trình.
static SAVE_SP: [AtomicU64; PROCS] = [const { AtomicU64::new(0) }; PROCS];
/// `true` ⇔ ngữ cảnh của tiến trình đã được lưu ít nhất một lần.
static SAVED: [AtomicBool; PROCS] = [const { AtomicBool::new(false) }; PROCS];
/// `true` ⇔ tiến trình bị chặn **trong IPC** ở lần chạy trước ⇒ lần resume phải nạp `x0..x6` từ
/// vùng nhận (không có `SyscallReturn` cho đường chặn).
static BLOCKED: [AtomicBool; PROCS] = [const { AtomicBool::new(false) }; PROCS];
/// Tiến trình đang được `eret` xuống (`NO_PROC` = chưa vào tiến trình nào).
pub(crate) static CURRENT: AtomicU32 = AtomicU32::new(NO_PROC);
/// Tiến trình đã chạy **gần nhất** (để biết một lần `eret` có phải **chuyển** không).
static LAST_PROC: AtomicU32 = AtomicU32::new(NO_PROC);

// ---- Số đo kết quả (mỗi ô một nguồn, in ra ở dòng chính)
/// Số lần **chuyển** giữa hai tiến trình (đổi `TTBR0`/`ASID` sang tiến trình khác).
static SWITCHES: AtomicU64 = AtomicU64::new(0);
/// Số `DebugPutStr` **thành công** của mỗi tiến trình (kernel đếm; `put_str` fail-closed).
static PUTS: [AtomicU64; PROCS] = [const { AtomicU64::new(0) }; PROCS];
/// Ca âm #1: số lần `Call` bị core **từ chối** (EL0 gọi trên ô rỗng).
static NEG_N: AtomicU64 = AtomicU64::new(0);
/// Mã lỗi **có tên** của ca âm #1.
static NEG_CODE: AtomicU64 = AtomicU64::new(0);
/// Ca âm #2: `Call` tới `Endpoint` **chưa bind** ⇒ `BlockedOnSend{call=1}` (không PANIC).
static UNBOUND_OK: AtomicBool = AtomicBool::new(false);
/// MR0 của `Call` **thật** (đọc từ vùng nhận khi server `Recv` — không tin U-mode).
static REQ: AtomicU64 = AtomicU64::new(0);
/// `true` ⇔ message server `Recv` được mang **đúng** nhãn `LABEL_CALL` (không phải message lạ).
static REQ_LABEL_OK: AtomicBool = AtomicBool::new(false);
/// Số `Recv` **thành công** (server lấy message).
static RECV_N: AtomicU64 = AtomicU64::new(0);
/// MR0 của `Reply` (đọc từ vùng nhận của **client**).
static REPLY_VALUE: AtomicU64 = AtomicU64::new(0);
/// `true` ⇔ đã thấy `Reply` mang **đúng** nhãn `LABEL_REPLY` tới client.
static REPLY_OK: AtomicBool = AtomicBool::new(false);
/// Mã thoát của mỗi tiến trình (đọc từ `Machine` qua `on_exit`).
static EXIT_CODE: [AtomicU64; PROCS] = [const { AtomicU64::new(0) }; PROCS];
/// `true` ⇔ tiến trình đã `Exit` (không chọn lại nó nữa).
static DONE: [AtomicBool; PROCS] = [const { AtomicBool::new(false) }; PROCS];
/// Số dải user **đã giải phóng** của pha ramdisk (bằng chứng "không nới `MAX_USER_RANGES`").
pub(crate) static RANGES_FREED: AtomicU64 = AtomicU64::new(0);

// ---------------------------------------------------------------------------------------------
// Vòng chạy: `run` (vào tiến trình đầu) → `on_switched`/`on_exit` (về kernel) → `switch_entry`
// ---------------------------------------------------------------------------------------------

/// Vào **tiến trình đầu** (`a` = client) — `eret` lần đầu, **không** trả về.
///
/// Gọi từ `sched2b::schedule` **sau** hai tác vụ cũ (run/shell) đã xong; trả `!`: mọi đường kết
/// thúc đi qua [`finish`] rồi quay lại vòng lập lịch.
pub fn run(console: &mut Console) -> ! {
    PHASE.store(PHASE_ACTIVE, Ordering::Release);
    if !setup(console) {
        finish(console)
    }
    if !start_proc(CLIENT, console) {
        let _ = writeln!(console, "# umode: ipc run fail stage=start-a ok=0");
        finish(console)
    }
    if !switch_ttbr0(CLIENT, console) {
        let _ = writeln!(console, "# umode: ipc run fail stage=ttbr0-a ok=0");
        finish(console)
    }
    CURRENT.store(CLIENT as u32, Ordering::Release);
    LAST_PROC.store(CLIENT as u32, Ordering::Release);
    // Lần vào **đầu tiên**: `eret` tại `entry` (chưa có ngữ cảnh nào để phục hồi).
    enter_or_restore(CLIENT, true, console)
}

/// Đưa tiến trình `index` sang `Running{hart:0}` (cửa **duy nhất**: `start_tcb` cho `Inactive`,
/// `transition_tcb` cho `Ready`). Trả `false` ⇔ lỗi **có tên** (không PANIC).
fn start_proc(index: usize, console: &mut Console) -> bool {
    let tcb = TCB[index].load(Ordering::Acquire);
    if tcb == NO_OBJ {
        let _ = writeln!(console, "# umode: ipc start fail proc={index} err=NoTcb");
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
                // `BlockedOn*` **không** được chuyển thẳng sang `Running` (bảng `ALLOWED` của core
                // cấm) — in trạng thái **có tên** rồi báo đỏ, không đoán.
                let _ = writeln!(
                    console,
                    "# umode: ipc start fail proc={} tcb={tcb} state={} err=NotRunnable",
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
                "# umode: ipc start fail proc={} tcb={tcb} err={} code={}",
                PROC_NAMES[index],
                error.name(),
                error.id()
            );
            false
        }
    }
}

/// Chuyển `TTBR0`/`ASID` sang VSpace của tiến trình `index` và **kiểm lại từ phần cứng**.
///
/// Trả `false` ⇔ `activate_low` lỗi hoặc giá trị đọc lại **không khớp** (`BADDR`/`ASID`) — sai
/// thì đó là lỗi **thật** của đường chuyển ngữ cảnh, không được đi tiếp.
fn switch_ttbr0(index: usize, console: &mut Console) -> bool {
    let (root, asid) = if index == CLIENT {
        (
            ROOT_A.load(Ordering::Acquire),
            ASID_A.load(Ordering::Acquire) as VSpaceId,
        )
    } else {
        (ROOT_B.load(Ordering::Acquire), ASID_B)
    };
    if let Err(error) = activate_low(root, asid) {
        let _ = writeln!(
            console,
            "# umode: ipc switch fail proc={} root=0x{root:x} asid={asid} err={error:?}",
            PROC_NAMES[index]
        );
        return false;
    }
    let raw = asm::read_ttbr0_el1();
    let baddr = raw & TTBR_BADDR_MASK;
    let read_asid = ((raw & TTBR_ASID_MASK) >> TTBR_ASID_SHIFT) as VSpaceId;
    if index == CLIENT {
        TTBR0_A.store(raw, Ordering::Release);
    } else {
        TTBR0_B.store(raw, Ordering::Release);
    }
    let ok = baddr == root && read_asid == asid;
    if !ok {
        let _ = writeln!(
            console,
            "# umode: ipc switch fail proc={} root=0x{root:x} baddr=0x{baddr:x} asid_want={asid} asid_read={read_asid}",
            PROC_NAMES[index]
        );
    }
    ok
}

/// Lưu ngữ cảnh của tiến trình `index` từ khung trap của lần `svc` vừa rồi (**31** ô) + ba giá
/// trị `ELR_EL1`/`SPSR_EL1`/`SP_EL0`.
fn save_context(index: usize, frame: u64, elr: u64, spsr: u64) {
    let mut slot = 0usize;
    while slot < FRAME_SLOTS {
        SAVE_FRAME[index][slot].store(asm::frame_get(frame, slot), Ordering::Release);
        slot += 1;
    }
    SAVE_ELR[index].store(elr, Ordering::Release);
    SAVE_SPSR[index].store(spsr, Ordering::Release);
    SAVE_SP[index].store(asm::read_sp_el0(), Ordering::Release);
    SAVED[index].store(true, Ordering::Release);
}

/// Handler `svc` gọi khi `dispatch` trả `Switched` trong pha này: lưu ngữ cảnh của `tcb` rồi để
/// khung `eret` về **EL1h** tại [`switch_entry`] (một điểm an toàn trên stack **sạch**).
///
/// Trả `1` = "cứu khung và `eret`" (đúng hợp đồng `vec_common`).
pub fn on_switched(
    console: &mut Console,
    tcb: ObjId,
    frame: u64,
    elr: u64,
    spsr: u64,
    state: TcbState,
) -> u64 {
    let Some(index) = proc_of(tcb) else {
        let _ = writeln!(
            console,
            "PANIC: ipc: Switched cho TCB {tcb} không thuộc phép đo"
        );
        debug_halt(4)
    };
    save_context(index, frame, elr, spsr);
    // Chặn **trong IPC** ⇒ lần resume phải nạp `x0..x6` từ vùng nhận (không có `SyscallReturn`).
    let blocked = matches!(
        state,
        TcbState::BlockedOnSend { .. }
            | TcbState::BlockedOnRecv { .. }
            | TcbState::BlockedOnReply { .. }
    );
    BLOCKED[index].store(blocked, Ordering::Release);
    // Ca âm #2 **có tên**: `Call` của client tới `Endpoint` **chưa ai Recv** ⇒ core chặn
    // (`BlockedOnSend{call=1}`), **không** PANIC. Ghi bằng chứng ngay tại đây (kernel đọc).
    if index == CLIENT && matches!(state, TcbState::BlockedOnSend { call: true, .. }) {
        let req = core_bridge::with_machine(|m: &mut Machine| {
            let ep = EP.load(Ordering::Acquire);
            if ep == NO_OBJ {
                return None;
            }
            m.endpoint_last_mr(ep).ok().flatten()
        });
        if let Some(req) = req {
            REQ.store(req, Ordering::Release);
            UNBOUND_OK.store(true, Ordering::Release);
            let _ = writeln!(
                console,
                "# umode: ipc call unbound tcb={tcb} ep={} state={} call=1 mr0={req} named=1 panic=0 ok=1",
                EP.load(Ordering::Acquire),
                state_name(Some(state)),
            );
        }
    }
    asm::write_elr_el1(switch_entry as *const () as u64);
    asm::write_spsr_el1(spsr_el1h());
    1
}

/// Handler `svc` gọi khi `Exit` trong pha này: ghi mã thoát + đánh dấu xong rồi để khung `eret` về
/// **EL1h** tại [`switch_entry`]. Trả `1` (hợp đồng `vec_common`).
pub fn on_exit(console: &mut Console, tcb: ObjId, code: u64) -> u64 {
    let Some(index) = proc_of(tcb) else {
        let _ = writeln!(
            console,
            "PANIC: ipc: Exit của TCB {tcb} không thuộc phép đo"
        );
        debug_halt(4)
    };
    EXIT_CODE[index].store(code, Ordering::Release);
    DONE[index].store(true, Ordering::Release);
    BLOCKED[index].store(false, Ordering::Release);
    let state = state_of(index);
    let _ = writeln!(
        console,
        "# umode: ipc exit proc={} tcb={tcb} code={code} state={} done=1 ok=1",
        PROC_NAMES[index],
        state_name(state),
    );
    asm::write_elr_el1(switch_entry as *const () as u64);
    asm::write_spsr_el1(spsr_el1h());
    1
}

/// **Điểm an toàn** của pha: chọn tiến trình kế, chuyển `TTBR0`/`ASID`, phục hồi ngữ cảnh, `eret`
/// xuống EL0. Hết tiến trình ⇒ [`finish`].
#[no_mangle]
pub extern "C" fn switch_entry() -> ! {
    let mut console = Console;
    let Some(next) = pick_next(&mut console) else {
        finish(&mut console)
    };
    let previous = LAST_PROC.load(Ordering::Acquire);
    let switching = previous != next as u32;
    if switching {
        SWITCHES.fetch_add(1, Ordering::AcqRel);
    }
    if !switch_ttbr0(next, &mut console) {
        finish(&mut console)
    }
    if !start_proc(next, &mut console) {
        finish(&mut console)
    }
    let index = SWITCHES.load(Ordering::Acquire);
    let _ = writeln!(
        &mut console,
        "# umode: ipc switch i={index} from={} to={} tcb={} asid={} ttbr0=0x{:x} diff=1 ok=1",
        if previous == NO_PROC {
            "-"
        } else {
            PROC_NAMES[previous as usize]
        },
        PROC_NAMES[next],
        TCB[next].load(Ordering::Acquire),
        if next == CLIENT {
            ASID_A.load(Ordering::Acquire)
        } else {
            u64::from(ASID_B)
        },
        if next == CLIENT {
            TTBR0_A.load(Ordering::Acquire)
        } else {
            TTBR0_B.load(Ordering::Acquire)
        },
    );
    CURRENT.store(next as u32, Ordering::Release);
    LAST_PROC.store(next as u32, Ordering::Release);
    let first = !SAVED[next].load(Ordering::Acquire);
    enter_or_restore(next, first, &mut console)
}

/// Vào tiến trình `index`: **lần đầu** thì `eret` tại `entry` với `SP = stack_top`
/// ([`asm::eret_to_el0`]); **các lần sau** thì phục hồi **đầy đủ** ngữ cảnh đã lưu
/// ([`restore`] → `asm::eret_restore`). **Không** trả về.
fn enter_or_restore(index: usize, first: bool, console: &mut Console) -> ! {
    if first {
        let entry = ENTRY[index].load(Ordering::Acquire);
        let sp = STACK_TOP[index].load(Ordering::Acquire);
        let _ = writeln!(
            console,
            "# umode: ipc enter proc={} tcb={} first=1 asid={} ttbr0=0x{:x} entry=0x{entry:x} sp=0x{sp:x} mode=EL0t ok=1",
            PROC_NAMES[index],
            TCB[index].load(Ordering::Acquire),
            if index == CLIENT {
                ASID_A.load(Ordering::Acquire)
            } else {
                u64::from(ASID_B)
            },
            if index == CLIENT {
                TTBR0_A.load(Ordering::Acquire)
            } else {
                TTBR0_B.load(Ordering::Acquire)
            },
        );
        asm::eret_to_el0(entry, sp, spsr_el0())
    }
    restore(index, console)
}

/// **`KT-458`** — đưa `TTBR0`/`ASID` về VSpace **ảnh** (dùng cho pha `namesrv` chạy **sau**
/// pha IPC): pha 2c kết thúc với `TTBR0` = bảng B của server, nên pha sau phải chuyển lại và
/// **đọc lại từ phần cứng** để chứng minh bảng đang hoạt động đúng là bảng ảnh.
pub(crate) fn activate_image(console: &mut Console) -> bool {
    let root = ROOT_A.load(Ordering::Acquire);
    let asid = ASID_A.load(Ordering::Acquire) as VSpaceId;
    if root == 0 {
        let _ = writeln!(console, "# ns: ttbr0-image fail root=0 (ipc2c chưa nạp)");
        return false;
    }
    if let Err(error) = activate_low(root, asid) {
        let _ = writeln!(
            console,
            "# ns: ttbr0-image fail err={error:?} root=0x{root:x}"
        );
        return false;
    }
    let raw = asm::read_ttbr0_el1();
    let baddr = raw & TTBR_BADDR_MASK;
    let read_asid = ((raw & TTBR_ASID_MASK) >> TTBR_ASID_SHIFT) as VSpaceId;
    TTBR0_A.store(raw, Ordering::Release);
    let ok = baddr == root && read_asid == asid;
    let _ = writeln!(
        console,
        "# ns: ttbr0-image root=0x{root:x} asid={asid} ttbr0=0x{raw:x} asid_read={read_asid} ok={}",
        u8::from(ok),
    );
    ok
}

/// Chọn tiến trình kế: ưu tiên TCB **`Running`** (core đã chọn sẵn), rồi **`Ready`**, rồi
/// **`Inactive` chưa xong** (chưa chạy lần nào). Cả hai đều không chạy được ⇒ in trạng thái **có
/// tên** rồi trả `None` (đỏ, không treo im lặng).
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
    let previous = LAST_PROC.load(Ordering::Acquire);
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
    // Không ai chạy được: in **hai** trạng thái **có tên** rồi đỏ.
    let _ = writeln!(
        console,
        "# umode: ipc pick fail a={} b={} done_a={} done_b={} err=NoRunnableProc ok=0",
        state_name(states[CLIENT]),
        state_name(states[SERVER]),
        u8::from(done[CLIENT]),
        u8::from(done[SERVER]),
    );
    None
}

/// Phục hồi ngữ cảnh của tiến trình `index` rồi `eret` xuống EL0 (**không** trả về).
///
/// Nếu tiến trình vừa được đánh thức từ một syscall IPC **chặn** (`BLOCKED`), `x0..x6` được nạp từ
/// **vùng nhận IPC** của TCB — đúng nguồn `vifast_core::syscall::received` dùng cho đường không
/// chặn (D2-83: core sở hữu message, arch chỉ đọc). Đây là nửa còn lại của hợp đồng resume: đường
/// chặn **không** có `SyscallReturn` nào được ghi vào khung.
fn restore(index: usize, console: &mut Console) -> ! {
    if !SAVED[index].load(Ordering::Acquire) {
        let _ = writeln!(
            console,
            "PANIC: ipc: phục hồi tiến trình {} nhưng chưa có ngữ cảnh",
            PROC_NAMES[index]
        );
        debug_halt(4)
    }
    let mut frame = [0u64; FRAME_SLOTS];
    let mut slot = 0usize;
    while slot < FRAME_SLOTS {
        frame[slot] = SAVE_FRAME[index][slot].load(Ordering::Acquire);
        slot += 1;
    }
    // ---- Nạp `x0..x6` từ vùng nhận nếu tiến trình vừa được đánh thức từ một syscall chặn.
    if BLOCKED[index].load(Ordering::Acquire) {
        BLOCKED[index].store(false, Ordering::Release);
        let tcb = TCB[index].load(Ordering::Acquire);
        let area = core_bridge::with_machine(|m: &mut Machine| m.tcb_ipc_area(tcb).ok());
        if let Some(area) = area {
            if let Some(info) = area.info {
                frame[FRAME_X0] = 0;
                frame[FRAME_X1] = u64::from(info.length());
                frame[FRAME_X2] = info.pack();
                let mut word = 0usize;
                while word < 4 {
                    frame[FRAME_X3 + word] = area.mr(word).unwrap_or(0);
                    word += 1;
                }
                // Bằng chứng **kernel-side** của message vừa giao: nhãn + MR0 đọc từ vùng nhận.
                let label = info.label();
                let mr0 = area.mr(0).unwrap_or(0);
                if label == LABEL_REPLY && index == CLIENT {
                    REPLY_VALUE.store(mr0, Ordering::Release);
                    REPLY_OK.store(true, Ordering::Release);
                    let _ = writeln!(
                        console,
                        "# umode: ipc msg dir=reply from={} to={} label={label} len={} mr0={mr0} ok=1",
                        PROC_NAMES[SERVER],
                        PROC_NAMES[CLIENT],
                        info.length(),
                    );
                } else {
                    // Nhãn **không** phải `Reply`: vẫn nạp thanh ghi (đường resume phải đúng cơ
                    // học) nhưng ghi bằng chứng **sai nhãn** — `REPLY_OK` giữ `false` ⇒ TAP 38 đỏ.
                    let _ = writeln!(
                        console,
                        "# umode: ipc msg dir=?? from={} to={} label={label} len={} mr0={mr0} ok=0",
                        PROC_NAMES[SERVER],
                        PROC_NAMES[index],
                        info.length(),
                    );
                }
            }
        }
    }
    let elr = SAVE_ELR[index].load(Ordering::Acquire);
    let spsr = SAVE_SPSR[index].load(Ordering::Acquire);
    let sp = SAVE_SP[index].load(Ordering::Acquire);
    asm::eret_restore(frame.as_ptr() as u64, elr, sp, spsr)
}

// ---------------------------------------------------------------------------------------------
// Quan sát syscall (bằng chứng kernel-side; ngoài pha này là no-op)
// ---------------------------------------------------------------------------------------------

/// Ghi bằng chứng của một syscall trong pha IPC — gọi từ handler `svc` **sau** `dispatch`.
///
/// `arg0` là tham số thứ nhất của syscall (`x0`: số hiệu cap với `Call`, con trỏ với
/// `DebugPutStr`) — chỉ dùng để in ca âm **có tên**.
pub fn observe(nr: u64, arg0: u64, result: &vifast_core::syscall::SyscallReturn) {
    if !active() {
        return;
    }
    let Some(index) = CURRENT
        .load(Ordering::Acquire)
        .try_into()
        .ok()
        .filter(|i: &usize| *i < PROCS)
    else {
        return;
    };
    match nr {
        vifast_abi::SYS_DEBUG_PUT_STR => {
            // `put_str` là fail-closed (dải user phải đã đăng ký) ⇒ chỉ đếm khi **thành công**:
            // mỗi tiến trình in được banner từ `.rodata` của **chính** ELF nó.
            if result.error == 0 {
                PUTS[index].fetch_add(1, Ordering::AcqRel);
            }
        }
        vifast_abi::SYS_RECV => {
            if result.error == 0 {
                RECV_N.fetch_add(1, Ordering::AcqRel);
                // Bằng chứng **kernel-side** của message `Call` vừa được giao: nhãn + MR0 đọc từ
                // **vùng nhận** của TCB server (cùng nguồn `received()` của core dùng — D2-83).
                let tcb = TCB[index].load(Ordering::Acquire);
                let area = core_bridge::with_machine(|m: &mut Machine| m.tcb_ipc_area(tcb).ok());
                if let Some(area) = area {
                    if let Some(info) = area.info {
                        let label = info.label();
                        let mr0 = area.mr(0).unwrap_or(0);
                        let label_ok = label == LABEL_CALL;
                        REQ.store(mr0, Ordering::Release);
                        REQ_LABEL_OK.store(label_ok, Ordering::Release);
                        let mut console = Console;
                        let _ = writeln!(
                            console,
                            "# umode: ipc msg dir=call from={} to={} label={label} len={} mr0={mr0} label_ok={} ok=1",
                            PROC_NAMES[CLIENT],
                            PROC_NAMES[index],
                            info.length(),
                            u8::from(label_ok),
                        );
                    }
                }
            }
        }
        // Ca âm #1: `Call` trên ô **rỗng** ⇒ lỗi **có tên** (không PANIC). `error == 0` rơi
        // xuống nhánh `_` — cùng hành vi, chỉ gộp điều kiện vào guard (clippy `collapsible_match`).
        vifast_abi::SYS_CALL if result.error != 0 => {
            NEG_N.fetch_add(1, Ordering::AcqRel);
            NEG_CODE.store(result.error, Ordering::Release);
            let code = result.error;
            let name = if code == u64::from(KError::InvalidCapability.id()) {
                "InvalidCapability"
            } else {
                "Other"
            };
            let mut console = Console;
            let _ = writeln!(
                console,
                "# umode: ipc neg call proc={} slot={arg0} err={name} code={code} named=1 panic=0",
                PROC_NAMES[index],
            );
        }
        _ => {}
    }
}

// ---------------------------------------------------------------------------------------------
// Kết thúc pha: dựng dòng bằng chứng **chính** + TAP 38, rồi quay lại `sched2b::schedule`
// ---------------------------------------------------------------------------------------------

/// `true` ⇔ mọi điều kiện **đo được** của TAP 38 (kernel đọc, không tin lời U-mode).
fn evaluate() -> bool {
    let asid_a = ASID_A.load(Ordering::Acquire);
    let asid_b = u64::from(ASID_B);
    let ttbr0_a = TTBR0_A.load(Ordering::Acquire);
    let ttbr0_b = TTBR0_B.load(Ordering::Acquire);
    let pa_a = PA_AT_VA[CLIENT].load(Ordering::Acquire);
    let pa_b = PA_AT_VA[SERVER].load(Ordering::Acquire);
    let cnode_a = CSPACE[CLIENT].load(Ordering::Acquire);
    let cnode_b = CSPACE[SERVER].load(Ordering::Acquire);
    let req = REQ.load(Ordering::Acquire);
    let reply = REPLY_VALUE.load(Ordering::Acquire);
    let exit_a = EXIT_CODE[CLIENT].load(Ordering::Acquire);
    let exit_b = EXIT_CODE[SERVER].load(Ordering::Acquire);
    LOAD_OK.load(Ordering::Acquire)
        && SETUP_OK.load(Ordering::Acquire)
        && asid_a != asid_b
        && ttbr0_a != ttbr0_b
        && pa_a != pa_b
        && cnode_a != cnode_b
        && NEG_N.load(Ordering::Acquire) >= 1
        && NEG_CODE.load(Ordering::Acquire) == u64::from(KError::InvalidCapability.id())
        && UNBOUND_OK.load(Ordering::Acquire)
        && RECV_N.load(Ordering::Acquire) >= 1
        && REPLY_OK.load(Ordering::Acquire)
        && REQ_LABEL_OK.load(Ordering::Acquire)
        && req != 0
        && reply == req + 1
        && exit_a == reply
        && exit_b == 0
        && PUTS[CLIENT].load(Ordering::Acquire) >= 1
        && PUTS[SERVER].load(Ordering::Acquire) >= 1
        && SWITCHES.load(Ordering::Acquire) >= 3
        && DONE[CLIENT].load(Ordering::Acquire)
        && DONE[SERVER].load(Ordering::Acquire)
        && crate::ramdisk::chain_ok()
}

/// In dòng bằng chứng **chính** (`# umode: ipc procs=2 … ok=…`) + TAP 38 rồi quay lại vòng lập
/// lịch của `sched2b`. **Không** trả về.
fn finish(console: &mut Console) -> ! {
    // **`KT-457`** — đo tái cấp phát **sau** pha `run` (3 vòng alloc → free trên arena thật): đây
    // là bằng chứng QEMU rằng `free_frame` đã là free-list thật, không còn no-op của KT-453.
    let recycle_ok = crate::ipc2c_setup::probe_reallocation(console);
    let ok = evaluate() && recycle_ok;
    let asid_a = ASID_A.load(Ordering::Acquire);
    let asid_b = u64::from(ASID_B);
    let ttbr0_a = TTBR0_A.load(Ordering::Acquire);
    let ttbr0_b = TTBR0_B.load(Ordering::Acquire);
    let pa_a = PA_AT_VA[CLIENT].load(Ordering::Acquire);
    let pa_b = PA_AT_VA[SERVER].load(Ordering::Acquire);
    let cnode_a = CSPACE[CLIENT].load(Ordering::Acquire);
    let cnode_b = CSPACE[SERVER].load(Ordering::Acquire);
    let req = REQ.load(Ordering::Acquire);
    let reply = REPLY_VALUE.load(Ordering::Acquire);
    let call_ok = RECV_N.load(Ordering::Acquire) >= 1 && REPLY_OK.load(Ordering::Acquire);
    let _ = writeln!(
        console,
        "# umode: ipc procs={PROCS} asid_a={asid_a} asid_b={asid_b} ttbr0_a=0x{ttbr0_a:x} ttbr0_b=0x{ttbr0_b:x} ttbr0_diff={} same_va=0x{IPC_VA:x} pa_a=0x{pa_a:x} pa_b=0x{pa_b:x} pa_diff={} cs_a={cnode_a} cs_b={cnode_b} cs_distinct={} tcb_a={} tcb_b={} neg={} unbound={} recv={} puts_a={} puts_b={} ranges_freed={} ranges_used={} ranges_max={} req={req} call={} reply={reply} exit_a={} exit_b={} switch={} ok={}",
        u8::from(ttbr0_a != ttbr0_b),
        u8::from(pa_a != pa_b),
        u8::from(cnode_a != cnode_b),
        TCB[CLIENT].load(Ordering::Acquire),
        TCB[SERVER].load(Ordering::Acquire),
        NEG_N.load(Ordering::Acquire),
        u8::from(UNBOUND_OK.load(Ordering::Acquire)),
        RECV_N.load(Ordering::Acquire),
        PUTS[CLIENT].load(Ordering::Acquire),
        PUTS[SERVER].load(Ordering::Acquire),
        RANGES_FREED.load(Ordering::Acquire),
        userload::ranges_used(),
        userload::MAX_USER_RANGES,
        if call_ok { "ok" } else { "fail" },
        EXIT_CODE[CLIENT].load(Ordering::Acquire),
        EXIT_CODE[SERVER].load(Ordering::Acquire),
        SWITCHES.load(Ordering::Acquire),
        u8::from(ok),
    );
    let passed = tap(console, TAP_NO, "umode: ipc two procs", ok);
    OK.store(ok && passed, Ordering::Release);
    PHASE.store(PHASE_DONE, Ordering::Release);
    crate::sched2b::schedule(console)
}
