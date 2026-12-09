// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-458`** (`D2-318`/`D2-319`/`D2-321`/`D2-322`/`D2-323`) — **mốc 3 parity aarch64**:
//! **`namesrv` U-mode thật** chạy ở EL0 trên `aarch64`, phục vụ `ns.register` → `ns.lookup` trả
//! **cap `Endpoint` thật** (`RIGHT_GRANT`) → client gọi **IPC tới server thật** (TAP 39).
//!
//! # Nguồn — **0 dòng sửa**
//!
//! | tệp | vai trò |
//! |---|---|
//! | `user/namesrv/lib.rs` | lõi bảng tên có biên + `handle` (cùng nguồn với riscv64/host test) |
//! | `user/programs/namesrv_qemu.rs` | tiến trình U-mode của dịch vụ (**cùng nguồn**, không `cfg` arch) |
//! | `user/programs/ns_server.rs` | tiến trình **đăng ký** `srv` rồi phục vụ một `Call` |
//! | `user/programs/ns_client.rs` | tiến trình **tra cứu** `srv` rồi gọi **chính cap nhận được** |
//!
//! Cả bốn được `build.rs` biên dịch cho `aarch64-unknown-none` qua shim `vifast_user_abi`
//! (`svc #0`); `namesrv` dùng thêm `vifast_idl::ns` và `vifast_namesrv` — đúng chuỗi rlib của
//! `user/namesrv/scripts/build-probe.sh` trên riscv64.
//!
//! # Vì sao **ba** tiến trình (và vì sao chúng ở **một** VSpace)
//!
//! Phép đo cần ba vai **thật** tách rời:
//!
//! | # | tiến trình | CSpace | vai trò |
//! |---|---|---|---|
//! | 0 | `namesrv` | `cn_ns` (56 ô) | `Recv(NS_EP)` → `handle` → `Send(reply)` (giữ cap dịch vụ) |
//! | 1 | server | `cn_srv` (32 ô) | `Call(NS_EP, register("srv", cap=EP))` → `Recv(EP)` → `Reply` |
//! | 2 | client | `cn_cli` (32 ô) | `Call(NS_EP, lookup("srv"))` → `Call(<cap vừa nhận>, REQ)` |
//!
//! Cả ba dùng **VSpace của ảnh** (`TTBR0` không đổi): mốc 3 kiểm **dịch vụ EL0 thật** trên
//! `aarch64`, không kiểm lại "hai VSpace" (mốc 2c `KT-453` đã kiểm bằng TAP 38, giữ nguyên).
//! Nhờ vậy pha này **0 frame** cho bảng trang; chỉ tiêu frame cho ELF/stack (loader sẵn có) và
//! **một** Untyped 8 KiB cho rig: **1.792 B** dùng thật cho 3 TCB + 2 Endpoint + 2 Reply; ba
//! CNode (56/32/32 ô) do **harness** cấp qua `add_cnode` (cùng đường của `ipc2c`), **không** lấy
//! từ Untyped — phần thừa của Untyped để trống.
//!
//! # IPC buffer dùng chung **một** trang (`0x7000_2000`)
//!
//! Shim aarch64 (`Sys::IPC_BUFFER_VA`) là **hằng biên dịch** `0x7000_2000` cho mọi chương trình
//! (cùng trang `coretest`/`pshell` đã map). Ba tiến trình chạy **tuần tự** (chỉ một TCB
//! `Running`), mỗi tiến trình ghi window/send-cap của **mình** vào header ngay trước syscall của
//! nó; `recv_window` sau đó do **core** giữ theo TCB (`apply_ipc_header` → `TcbData.recv_window`)
//! — đó là **nguồn sự thật**: kernel cài cap vào **window của TCB** đang nhận, không đọc lại
//! header.
//!
//! Nhưng `read_received_caps()` của shim lại đọc **window từ header** (ô màu chung của trang).
//! Vì vậy ba chương trình **phải dùng cùng bốn số ô** `13..16` và cả ba CSpace đều để trống bốn
//! ô ấy: khi đó dù header còn window của tiến trình **vừa chạy trước**, CPTR đọc ra vẫn trỏ
//! đúng ô mà core đã cài cho **tiến trình hiện tại**. Nếu ba window khác số ô, tiến trình đọc
//! nhầm window của tiến trình khác — **đo được** ở lần dựng đầu: `CNode.Move` của `namesrv`
//! nhận CPTR `5` (window của server) thay vì `13`, core trả `SlotEmpty(8)` và `register`
//! fail-closed. Đây là lý do không cần VSpace riêng cho từng tiến trình ở mốc này.
//!
//! # Bằng chứng kernel-side (không tin lời U-mode)
//!
//! 1. `REGISTER_SEEN`/`LOOKUP_SEEN` — `observe` đọc `MessageInfo.label` của từng `Recv` **thành
//!    công** của `namesrv` (core trả `SyscallReturn.info`), tức dịch vụ **đã phục vụ** đúng hai
//!    method của `ns.vidl`;
//! 2. **cap thật**: đọc `Machine` — ô `cn_ns[48]` (chỗ namesrv giữ cap dịch vụ) và **window của
//!    client** phải cùng `ObjId`, `ty=Endpoint`, `alive`, và `rights & RIGHT_GRANT != 0`
//!    (`D2-290`: quyền cap nguồn được giữ qua `CNode.Move` + reply cap);
//! 3. **IPC tới server thật**: `endpoint_last_mr(cap Endpoint của server)` = `REQ` (42) — core ghi
//!    khi `Call` của client tới **chính cap vừa nhận**; client `Exit` bằng `REQ+1` (43) và server
//!    `Exit(0)` — hai nguồn độc lập cho cùng một vòng `Call`/`Recv`/`Reply`.
//!
//! # Bất biến
//!
//! - **0 `unsafe` mới** (mọi asm ở crate `vifast-plat-aarch64` đã đóng D2-17), **0 `unwrap`**;
//! - **0 chạm `vifast-core`**, 0 `spec/`, 0 dependency mới, không nới `MAX_*` (`MAX_USER_RANGES`
//!   được **tái dùng** bằng `release_range` đúng như `KT-453`);
//! - TAP 1..38 **giữ nguyên**; pha này chỉ **thêm** TAP 39 và chạy **sau** `ipc2c` (TAP 38).

use core::fmt::Write;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use vifast_core::{
    KError, Machine, NonReadyTarget, ObjId, ObjType, SlotRef, TcbState, RIGHT_GRANT,
};
use vifast_plat_aarch64::bootmem::SharedBootMemory;
use vifast_plat_aarch64::umode::{
    spsr_el0, spsr_el1h, FRAME_SLOTS, FRAME_X0, FRAME_X1, FRAME_X2, FRAME_X3,
};
use vifast_plat_aarch64::vspace::VSpace;
use vifast_plat_aarch64::{asm, bootmem, core_bridge, syscall_env, userload};

use crate::{tap, Console};

/// Số TAP của mốc 3 — TAP **cuối** của ảnh kiểm (`main.rs::TAP_TESTS`).
pub const TAP_NO: usize = 39;

/// `u32::MAX` = "chưa có".
const NO_OBJ: u32 = u32::MAX;
/// "Chưa tiến trình nào chạy".
const NO_PROC: u32 = 3;

/// Số tiến trình của phép đo.
pub const PROCS: usize = 3;
/// Chỉ số `namesrv` (dịch vụ).
const NS: usize = 0;
/// Chỉ số server (bên đăng ký dịch vụ + nhận IPC).
const SRV: usize = 1;
/// Chỉ số client (bên tra cứu + gọi IPC).
const CLI: usize = 2;
/// Tên ổn định cho log.
const PROC_NAMES: [&str; PROCS] = ["ns", "srv", "cli"];

/// `e_machine` của AArch64 — cùng hằng với `ramdisk` (một giá trị, hai nơi dùng).
pub const EM_AARCH64: u16 = crate::ramdisk::EM_AARCH64;

// ---------------------------------------------------------------------------------------------
// VA và ELF: ba chương trình, ba mốc 2 MiB (không đè 0x71A0_0000 của KT-453)
// ---------------------------------------------------------------------------------------------

/// VA liên kết của `namesrv_qemu.elf` — trùng `Program::at(0x71E0_0000)` của `build.rs`.
pub const NS_VA: u64 = 0x71E0_0000;
/// VA liên kết của `ns_server.elf` — trùng `Program::at(0x71C0_0000)`.
pub const SRV_VA: u64 = 0x71C0_0000;
/// VA liên kết của `ns_client.elf` — trùng `Program::at(0x7220_0000)`.
pub const CLI_VA: u64 = 0x7220_0000;
/// Đỉnh stack U-mode của `namesrv` (một trang, mọc xuống).
pub const NS_STACK_TOP: u64 = NS_VA + 0xD000;
/// Đỉnh stack U-mode của server.
pub const SRV_STACK_TOP: u64 = SRV_VA + 0xD000;
/// Đỉnh stack U-mode của client.
pub const CLI_STACK_TOP: u64 = CLI_VA + 0xD000;
/// Số trang stack mỗi tiến trình.
const STACK_PAGES: usize = 1;

/// Trang IPC buffer của shim aarch64 — **cùng** `coretest::IPC_BUF_VA`/`pshell::IPC_BUF_VA`.
const IPC_BUF_VA: u64 = crate::coretest::IPC_BUF_VA;

/// ELF của dịch vụ (`build.rs` sinh từ `user/programs/namesrv_qemu.rs`).
pub const NAMESRV_ELF: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/namesrv_qemu.elf"));
/// ELF của server (đăng ký `srv` rồi phục vụ `Call`).
pub const SERVER_ELF: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/ns_server.elf"));
/// ELF của client (tra cứu `srv` rồi `Call` trên cap nhận được).
pub const CLIENT_ELF: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/ns_client.elf"));

// ---------------------------------------------------------------------------------------------
// Bố cục CSpace do rig dựng (bản sao hằng của chương trình — cùng số với namesrv_qemu.rs)
// ---------------------------------------------------------------------------------------------

/// Ô 0 = cap `CNode` của chính CSpace (`[cspace].slot0`).
const CS_SELF: usize = 0;
/// `namesrv`: `Tcb` của chính nó (bố cục của `namesrv_qemu.rs`).
const NS_SLOT_TCB: usize = 10;
/// `namesrv`: `CNode` self (nguồn invocation `CNode.Move`/`Delete`).
const NS_SLOT_CSPACE: usize = 20;
/// `namesrv`: `Endpoint` `NS_EP`.
const NS_SLOT_EP: usize = 28;
/// `namesrv`: `Reply` — nơi kernel cài reply cap của người gọi.
const NS_SLOT_REPLY: usize = 29;
/// `namesrv`: `Frame` IPC buffer.
const NS_SLOT_IPC: usize = 45;
/// Số ô CSpace của `namesrv` (đủ tới ô 55 = `CAP_BASE + MAX_ENTRIES - 1`).
const NS_CNODE_SLOTS: usize = 56;

/// server: `Endpoint` `NS_EP`.
const SRV_SLOT_NS_EP: usize = 1;
/// server: `Endpoint` dịch vụ của chính nó (đem đăng ký).
const SRV_SLOT_EP: usize = 2;
/// server: `Reply` cho `Recv`.
const SRV_SLOT_REPLY: usize = 3;
/// server: `Frame` IPC buffer.
const SRV_SLOT_IPC: usize = 4;
/// server: `Tcb` của chính nó (rig dùng để `Configure`/`SetPriority`; chương trình không dùng).
const SRV_SLOT_TCB: usize = 9;

/// client: `Endpoint` `NS_EP`.
const CLI_SLOT_NS_EP: usize = 1;
/// client: `Frame` IPC buffer.
const CLI_SLOT_IPC: usize = 4;
/// client: `Tcb` của chính nó.
const CLI_SLOT_TCB: usize = 12;

/// Số ô CSpace của server/client (0..31; window dùng chung `13..16` với `namesrv`).
const PROC_CNODE_SLOTS: usize = 32;

/// Ô của **root cnode** của rig.
const RIG_SLOTS: usize = 16;
/// Ô cap `Untyped` nguồn của rig.
const RIG_UNTYPED: usize = 0;
/// Ô cap `Endpoint` `NS_EP`.
const RIG_NS_EP: usize = 1;
/// Ô cap `Endpoint` dịch vụ của server.
const RIG_SRV_EP: usize = 2;

/// Kích thước Untyped của rig: **8 KiB** (đo được). Phần **dùng thật** chỉ **1.792 B** =
/// 3×TCB 512 + 2×Endpoint 64 + 2×Reply 64; ba CNode do **harness** cấp (`add_cnode`), **không**
/// lấy từ Untyped, nên phần còn lại để trống (giữ 8 KiB cho khớp `rig_bytes` trong log).
const RIG_BYTES: usize = 0x2000;
/// Ưu tiên của ba TCB — cùng mức để ready-queue FIFO.
const PROC_PRIORITY: u8 = 10;
/// `u8::MAX` = trần ưu tiên của core.
const PROC_MAX_PRIORITY: u8 = u8::MAX;

/// Pha: chưa chạy.
const PHASE_IDLE: u32 = 0;
/// Đang chạy ba tiến trình.
const PHASE_ACTIVE: u32 = 1;
/// Đã phát TAP 39 và quay lại vòng lập lịch.
const PHASE_DONE: u32 = 2;

/// Giá trị client gửi trong `Call` thứ hai — **trùng** `REQ` của `ns_client.rs`.
pub const REQ: u64 = 42;
/// `MessageInfo.label` của `register` (`METHOD_REGISTER = 0` của `ns.vidl`; kernel **không**
/// link crate stub — giá trị đúng được chứng minh bằng đúng hai nhãn mà dịch vụ nhận được trên
/// tryền thật: nếu stub và hằng này lệch, `REGISTER_SEEN`/`LOOKUP_SEEN` không thể cùng bật).
const LABEL_REGISTER: u32 = 0;
/// `MessageInfo.label` của `lookup` (`METHOD_LOOKUP = 1` của `ns.vidl`).
const LABEL_LOOKUP: u32 = 1;
/// Nhãn `Call` của client trên `Endpoint` dịch vụ — **trùng** `ns_client.rs`/`ns_server.rs`.
const LABEL_CLIENT: u32 = 0x2C0;
/// Mặt nạ `label` của `MessageInfo` 35 bit (`spec/abi.toml` `[message_info]`).
const LABEL_MASK: u64 = 0xF_FFFF;

// ---------------------------------------------------------------------------------------------
// Trạng thái (kernel giữ; mọi kết luận đọc từ đây + từ `Machine`, không tin lời U-mode)
// ---------------------------------------------------------------------------------------------

/// Pha hiện tại.
static PHASE: AtomicU32 = AtomicU32::new(PHASE_IDLE);
/// `true` ⇔ [`load`] (nạp ba ELF + stack) đã xong.
static LOAD_OK: AtomicBool = AtomicBool::new(false);
/// `true` ⇔ [`setup`] (rig + dải user) đã xong.
static SETUP_OK: AtomicBool = AtomicBool::new(false);
/// `true` ⇔ TAP 39 xanh.
static OK: AtomicBool = AtomicBool::new(false);
/// TCB của ba tiến trình (`NO_OBJ` = chưa cấp).
static TCB: [AtomicU32; PROCS] = [const { AtomicU32::new(NO_OBJ) }; PROCS];
/// CSpace (cnode) **riêng** của ba tiến trình.
static CSPACE: [AtomicU32; PROCS] = [const { AtomicU32::new(NO_OBJ) }; PROCS];
/// `Endpoint` `NS_EP` (object id).
static NS_ENDPOINT: AtomicU32 = AtomicU32::new(NO_OBJ);
/// `Endpoint` dịch vụ của server (object id).
static SERVICE_ENDPOINT: AtomicU32 = AtomicU32::new(NO_OBJ);
/// `Reply` của namesrv/server (object id, chỉ để in bằng chứng).
static REPLY_NS: AtomicU32 = AtomicU32::new(NO_OBJ);
/// `Reply` của server.
static REPLY_SRV: AtomicU32 = AtomicU32::new(NO_OBJ);

/// `entry` của ba ELF (VA tuyệt đối, đo từ loader).
static ENTRY: [AtomicU64; PROCS] = [const { AtomicU64::new(0) }; PROCS];
/// Đỉnh stack U-mode của ba tiến trình.
static STACK_TOP: [AtomicU64; PROCS] = [const { AtomicU64::new(0) }; PROCS];
/// Số trang ELF đã map (đo từ loader).
static ELF_PAGES: [AtomicU64; PROCS] = [const { AtomicU64::new(0) }; PROCS];
/// Số byte ELF nhúng (đo từ `include_bytes!`).
static ELF_BYTES: [AtomicU64; PROCS] = [const { AtomicU64::new(0) }; PROCS];

/// Khung trap của mỗi tiến trình (31 ô × 8 B) — đúng bố cục `main.rs::vec_common`.
static SAVE_FRAME: [[AtomicU64; FRAME_SLOTS]; PROCS] =
    [const { [const { AtomicU64::new(0) }; FRAME_SLOTS] }; PROCS];
/// `ELR_EL1` của mỗi tiến trình.
static SAVE_ELR: [AtomicU64; PROCS] = [const { AtomicU64::new(0) }; PROCS];
/// `SPSR_EL1` của mỗi tiến trình.
static SAVE_SPSR: [AtomicU64; PROCS] = [const { AtomicU64::new(0) }; PROCS];
/// `SP_EL0` của mỗi tiến trình.
static SAVE_SP: [AtomicU64; PROCS] = [const { AtomicU64::new(0) }; PROCS];
/// `true` ⇔ ngữ cảnh của tiến trình đã được lưu ít nhất một lần.
static SAVED: [AtomicBool; PROCS] = [const { AtomicBool::new(false) }; PROCS];
/// `true` ⇔ tiến trình bị chặn **trong IPC** ⇒ lần resume phải nạp `x0..x6` từ vùng nhận.
static BLOCKED: [AtomicBool; PROCS] = [const { AtomicBool::new(false) }; PROCS];
/// Tiến trình đang được `eret` xuống.
static CURRENT: AtomicU32 = AtomicU32::new(NO_PROC);
/// Tiến trình chạy **gần nhất**.
static LAST_PROC: AtomicU32 = AtomicU32::new(NO_PROC);
/// `true` ⇔ tiến trình đã `Exit`.
static DONE: [AtomicBool; PROCS] = [const { AtomicBool::new(false) }; PROCS];
/// Mã thoát của từng tiến trình (đọc từ `Machine` qua `on_exit`).
static EXIT_CODE: [AtomicU64; PROCS] = [const { AtomicU64::new(0) }; PROCS];
/// Số lần chuyển tiến trình.
static SWITCHES: AtomicU64 = AtomicU64::new(0);
/// Số `Recv` **thành công** của namesrv.
static NS_RECV: AtomicU64 = AtomicU64::new(0);
/// `true` ⇔ namesrv đã nhận **register** (`MessageInfo.label` = method 0).
static REGISTER_SEEN: AtomicBool = AtomicBool::new(false);
/// `true` ⇔ namesrv đã nhận **lookup** (`MessageInfo.label` = method 1).
static LOOKUP_SEEN: AtomicBool = AtomicBool::new(false);
/// MR0 của `Call` cuối cùng trên `Endpoint` dịch vụ của server (core ghi `endpoint_last_mr`).
static SERVICE_MR: AtomicU64 = AtomicU64::new(0);
/// `true` ⇔ đã thấy client gửi `Call` trên **chính** `Endpoint` dịch vụ (không phải `NS_EP`).
static CLIENT_CALL_OK: AtomicBool = AtomicBool::new(false);
/// `true` ⇔ cap namesrv giữ (`cn_ns[48]`) là `Endpoint`, còn sống, có `RIGHT_GRANT`.
static NS_CAP_OK: AtomicBool = AtomicBool::new(false);
/// `true` ⇔ cap client nhận (`cn_cli[window]`) là **cùng object**, `Endpoint`, có `RIGHT_GRANT`.
static CLI_CAP_OK: AtomicBool = AtomicBool::new(false);
/// Số dải user **đã giải phóng** trước pha này (bằng chứng "không nới `MAX_USER_RANGES`").
static RANGES_FREED: AtomicU64 = AtomicU64::new(0);
/// Số ô dải user **đang dùng** sau [`setup`].
static RANGES_USED: AtomicU64 = AtomicU64::new(0);
/// Số frame arena **đang dùng** trước/sau [`setup`].
static FRAMES_BEFORE: AtomicU64 = AtomicU64::new(0);
/// Tổng frame arena.
static FRAMES_TOTAL: AtomicU64 = AtomicU64::new(0);
/// Số frame arena **đang dùng** sau [`setup`].
static FRAMES_AFTER: AtomicU64 = AtomicU64::new(0);
/// `true` ⇔ **ca âm** `KT-678` ([`probe_error_release`]) chứng minh đường giải phóng của nhánh
/// lỗi trả frame về đúng mốc (`frames_before == frames_after`) — TAP 39 phụ thuộc cờ này.
static NEG_LEAK_OK: AtomicBool = AtomicBool::new(false);

// ---------------------------------------------------------------------------------------------
// Cửa đọc trạng thái (dùng từ `umode.rs`/`sched2b.rs`)
// ---------------------------------------------------------------------------------------------

/// `true` ⇔ pha namesrv đang chạy (handler `svc` phải định tuyến về [`current`]).
pub fn active() -> bool {
    PHASE.load(Ordering::Acquire) == PHASE_ACTIVE
}

/// `true` ⇔ pha namesrv **đã xong** (đã phát TAP 39).
pub fn finished() -> bool {
    PHASE.load(Ordering::Acquire) == PHASE_DONE
}

/// `true` ⇔ TAP 39 xanh.
pub fn ok() -> bool {
    OK.load(Ordering::Acquire)
}

/// TCB của tiến trình đang `eret` xuống (`None` ⇔ ngoài pha) — dùng cho định tuyến `svc`.
pub fn current() -> Option<ObjId> {
    if !active() {
        return None;
    }
    let index = CURRENT.load(Ordering::Acquire) as usize;
    if index >= PROCS {
        return None;
    }
    let tcb = TCB[index].load(Ordering::Acquire);
    (tcb != NO_OBJ).then_some(tcb)
}

/// Chỉ số tiến trình của TCB (`None` ⇔ TCB không thuộc phép đo này).
fn proc_of(tcb: ObjId) -> Option<usize> {
    let mut index = 0;
    while index < PROCS {
        if TCB[index].load(Ordering::Acquire) == tcb {
            return Some(index);
        }
        index += 1;
    }
    None
}

/// Tên trạng thái `TcbState` cho log — cùng bộ chữ với `ipc2c`/`ramdisk`.
fn state_name(state: Option<TcbState>) -> &'static str {
    crate::ipc2c_setup::state_name(state)
}

/// Trạng thái TCB của tiến trình `index` (đọc `Machine`).
fn state_of(index: usize) -> Option<TcbState> {
    let tcb = TCB[index].load(Ordering::Acquire);
    if tcb == NO_OBJ {
        return None;
    }
    core_bridge::with_machine(|m: &mut Machine| m.tcb_state(tcb).ok())
}

/// Số frame **đang dùng** / tổng của arena boot.
fn arena_frames() -> (u64, u64) {
    let (low, _high) = bootmem::shared_boot_memory();
    (low.frames_used() as u64, low.frames_total() as u64)
}

/// Ghi nhận một message **đã giao** cho `namesrv` (`MessageInfo` là nguồn của label).
fn note_label(info: u64) {
    let label = (info & LABEL_MASK) as u32;
    if label == LABEL_REGISTER {
        REGISTER_SEEN.store(true, Ordering::Release);
    }
    if label == LABEL_LOOKUP {
        LOOKUP_SEEN.store(true, Ordering::Release);
    }
    NS_RECV.fetch_add(1, Ordering::AcqRel);
}

/// Hook `svc` gọi sau mỗi syscall **trả về** trong pha này (`SyscallOutcome::Return`).
///
/// Chỉ quan tâm `Recv` **thành công** của `namesrv`: message đã có sẵn trong hàng đợi thì core
/// trả `Return` (không đi qua đường `Switched`/`restore`) — vẫn phải cộng bằng chứng như nhau.
pub fn observe(nr: u64, result: &vifast_core::syscall::SyscallReturn) {
    if !active() {
        return;
    }
    let index = CURRENT.load(Ordering::Acquire) as usize;
    if index != NS || nr != vifast_abi::SYS_RECV || result.error != 0 {
        return;
    }
    note_label(result.info);
}

// ---------------------------------------------------------------------------------------------
// Nạp — `high_entry` gọi khi **còn** `&mut VSpace`
// ---------------------------------------------------------------------------------------------

/// Nạp **ba** ELF U-mode (namesrv + server + client) + stack **một trang** mỗi tiến trình vào
/// VSpace của ảnh.
///
/// Gọi **một lần** từ `high_entry` (nơi duy nhất còn `&mut VSpace`) **sau** `ipc2c::load`. Dùng
/// `load_elf_unregistered` vì bảng dải user đang **8/8** ở thời điểm này (`KT-453`); dải của ba
/// chương trình được đăng ký **lúc chạy** trong [`setup`], sau khi dải `ipc2c` đã chết được
/// giải phóng — **không** nới `MAX_USER_RANGES`.
pub fn load(vs: &mut VSpace<SharedBootMemory>, console: &mut Console) -> bool {
    let (entry_ns, pages_ns) = match userload::load_elf_unregistered(vs, NAMESRV_ELF, EM_AARCH64) {
        Ok(loaded) => (loaded.entry, loaded.pages),
        Err(error) => {
            let _ = writeln!(
                console,
                "# ns: load fail stage=namesrv err={} elf={}",
                error.name(),
                error.elf_code()
            );
            return false;
        }
    };
    let (entry_srv, pages_srv) = match userload::load_elf_unregistered(vs, SERVER_ELF, EM_AARCH64) {
        Ok(loaded) => (loaded.entry, loaded.pages),
        Err(error) => {
            let _ = writeln!(
                console,
                "# ns: load fail stage=server err={} elf={}",
                error.name(),
                error.elf_code()
            );
            return false;
        }
    };
    let (entry_cli, pages_cli) = match userload::load_elf_unregistered(vs, CLIENT_ELF, EM_AARCH64) {
        Ok(loaded) => (loaded.entry, loaded.pages),
        Err(error) => {
            let _ = writeln!(
                console,
                "# ns: load fail stage=client err={} elf={}",
                error.name(),
                error.elf_code()
            );
            return false;
        }
    };
    let want = STACK_PAGES as u64 * 0x1000;
    let stack_ns = match crate::ramdisk::map_stack_unregistered(vs, NS_STACK_TOP, STACK_PAGES) {
        Ok(bytes) if bytes == want => bytes,
        Ok(bytes) => {
            let _ = writeln!(console, "# ns: load fail stage=stack-ns bytes={bytes}");
            return false;
        }
        Err(()) => {
            let _ = writeln!(console, "# ns: load fail stage=stack-ns map=0");
            return false;
        }
    };
    let stack_srv = match crate::ramdisk::map_stack_unregistered(vs, SRV_STACK_TOP, STACK_PAGES) {
        Ok(bytes) if bytes == want => bytes,
        Ok(bytes) => {
            let _ = writeln!(console, "# ns: load fail stage=stack-srv bytes={bytes}");
            return false;
        }
        Err(()) => {
            let _ = writeln!(console, "# ns: load fail stage=stack-srv map=0");
            return false;
        }
    };
    let stack_cli = match crate::ramdisk::map_stack_unregistered(vs, CLI_STACK_TOP, STACK_PAGES) {
        Ok(bytes) if bytes == want => bytes,
        Ok(bytes) => {
            let _ = writeln!(console, "# ns: load fail stage=stack-cli bytes={bytes}");
            return false;
        }
        Err(()) => {
            let _ = writeln!(console, "# ns: load fail stage=stack-cli map=0");
            return false;
        }
    };
    let _ = (stack_ns, stack_srv, stack_cli);
    ENTRY[NS].store(entry_ns, Ordering::Release);
    ENTRY[SRV].store(entry_srv, Ordering::Release);
    ENTRY[CLI].store(entry_cli, Ordering::Release);
    STACK_TOP[NS].store(NS_STACK_TOP, Ordering::Release);
    STACK_TOP[SRV].store(SRV_STACK_TOP, Ordering::Release);
    STACK_TOP[CLI].store(CLI_STACK_TOP, Ordering::Release);
    ELF_PAGES[NS].store(pages_ns as u64, Ordering::Release);
    ELF_PAGES[SRV].store(pages_srv as u64, Ordering::Release);
    ELF_PAGES[CLI].store(pages_cli as u64, Ordering::Release);
    ELF_BYTES[NS].store(NAMESRV_ELF.len() as u64, Ordering::Release);
    ELF_BYTES[SRV].store(SERVER_ELF.len() as u64, Ordering::Release);
    ELF_BYTES[CLI].store(CLIENT_ELF.len() as u64, Ordering::Release);
    let ok = entry_ns != 0 && entry_srv != 0 && entry_cli != 0;
    LOAD_OK.store(ok, Ordering::Release);
    let _ = writeln!(
        console,
        "# ns: load procs={PROCS} namesrv=0x{entry_ns:x}+{pages_ns}p server=0x{entry_srv:x}+{pages_srv}p client=0x{entry_cli:x}+{pages_cli}p stack=1p each ok={}",
        u8::from(ok),
    );
    ok
}

// ---------------------------------------------------------------------------------------------
// Rig: `NS_EP` + `Endpoint` dịch vụ + 2 `Reply` + 3 TCB + 3 CSpace (một Untyped 8 KiB)
// ---------------------------------------------------------------------------------------------

/// Kết quả dựng rig — mọi thứ cần cho vòng chạy và bằng chứng.
struct Rig {
    /// Object id `Endpoint` `NS_EP`.
    ep_ns: ObjId,
    /// Object id `Endpoint` dịch vụ của server.
    ep_srv: ObjId,
    /// Object id `Reply` của namesrv.
    reply_ns: ObjId,
    /// Object id `Reply` của server.
    reply_srv: ObjId,
    /// Object id TCB ba tiến trình.
    tcb: [ObjId; PROCS],
    /// Object id CNode ba tiến trình.
    cnode: [ObjId; PROCS],
}

/// Dựng rig trên `Machine` thật (một Untyped 8 KiB + 3 cnode + 3 TCB + 2 Endpoint + 2 Reply).
///
/// `rig_pa` = hai frame 4 KiB **liền nhau** của arena boot (8 KiB, đã zero).
fn build_rig(rig_pa: u64) -> Result<Rig, KError> {
    core_bridge::with_machine(|m: &mut Machine| -> Result<Rig, KError> {
        let ipc_pa = crate::coretest::ipc_buffer_pa();
        let untyped = m.add_untyped(rig_pa, RIG_BYTES);
        let root = m.add_cnode(RIG_SLOTS);
        let untyped_cap = m.root_cap(untyped);
        m.put_cap(root, RIG_UNTYPED, untyped_cap)?;
        let us = SlotRef::new(root, RIG_UNTYPED);
        // ---- 2 Endpoint + 2 Reply.
        let ep_ns_cap = m.retype(us, ObjType::Endpoint, 0, 0)?;
        m.put_cap(root, RIG_NS_EP, ep_ns_cap)?;
        let ep_srv_cap = m.retype(us, ObjType::Endpoint, 0, 0)?;
        m.put_cap(root, RIG_SRV_EP, ep_srv_cap)?;
        let reply_ns_cap = m.retype(us, ObjType::Reply, 0, 0)?;
        let reply_srv_cap = m.retype(us, ObjType::Reply, 0, 0)?;
        // ---- 3 TCB (mỗi TCB vào **đúng** CSpace của nó: ô `*_SLOT_TCB`).
        let cn_ns = m.add_cnode(NS_CNODE_SLOTS);
        let cn_srv = m.add_cnode(PROC_CNODE_SLOTS);
        let cn_cli = m.add_cnode(PROC_CNODE_SLOTS);
        let tcb_ns_cap = m.retype(us, ObjType::Tcb, 0, 0)?;
        m.put_cap(cn_ns, NS_SLOT_TCB, tcb_ns_cap)?;
        let tcb_srv_cap = m.retype(us, ObjType::Tcb, 0, 0)?;
        m.put_cap(cn_srv, SRV_SLOT_TCB, tcb_srv_cap)?;
        let tcb_cli_cap = m.retype(us, ObjType::Tcb, 0, 0)?;
        m.put_cap(cn_cli, CLI_SLOT_TCB, tcb_cli_cap)?;
        // ---- Cap chung: NS_EP cho cả ba + Endpoint dịch vụ cho server.
        // `namesrv_qemu.rs` gọi invocation bằng ô [`NS_SLOT_CSPACE`] (20); ô 0 giữ thêm một
        // **bản sao** cap CNode self (bất biến `[cspace].slot0` của `spec/abi.toml`).
        let self_ns = m.root_cap(cn_ns);
        m.put_cap(cn_ns, NS_SLOT_CSPACE, self_ns)?;
        m.copy(
            SlotRef::new(cn_ns, NS_SLOT_CSPACE),
            SlotRef::new(cn_ns, CS_SELF),
        )?;
        let self_srv = m.root_cap(cn_srv);
        m.put_cap(cn_srv, CS_SELF, self_srv)?;
        let self_cli = m.root_cap(cn_cli);
        m.put_cap(cn_cli, CS_SELF, self_cli)?;
        m.copy(
            SlotRef::new(root, RIG_NS_EP),
            SlotRef::new(cn_ns, NS_SLOT_EP),
        )?;
        m.copy(
            SlotRef::new(root, RIG_NS_EP),
            SlotRef::new(cn_srv, SRV_SLOT_NS_EP),
        )?;
        m.copy(
            SlotRef::new(root, RIG_NS_EP),
            SlotRef::new(cn_cli, CLI_SLOT_NS_EP),
        )?;
        m.copy(
            SlotRef::new(root, RIG_SRV_EP),
            SlotRef::new(cn_srv, SRV_SLOT_EP),
        )?;
        // ---- Reply: namesrv ô 29 (bố cục `namesrv_qemu.rs`), server ô 3.
        m.put_cap(cn_ns, NS_SLOT_REPLY, reply_ns_cap)?;
        m.put_cap(cn_srv, SRV_SLOT_REPLY, reply_srv_cap)?;
        // ---- IPC buffer: cùng **một** trang PA, ba cap `Frame` (mỗi CSpace một cap riêng).
        let frame_ns = m.add_boot_frame(ipc_pa, 12)?;
        m.put_cap(cn_ns, NS_SLOT_IPC, frame_ns)?;
        let frame_srv = m.add_boot_frame(ipc_pa, 12)?;
        m.put_cap(cn_srv, SRV_SLOT_IPC, frame_srv)?;
        let frame_cli = m.add_boot_frame(ipc_pa, 12)?;
        m.put_cap(cn_cli, CLI_SLOT_IPC, frame_cli)?;
        // ---- `Tcb.Configure`: cspace riêng + IPC buffer tại **cùng** VA của shim.
        m.tcb_configure_with_ipc_buffer(
            SlotRef::new(cn_ns, NS_SLOT_TCB),
            Some(SlotRef::new(cn_ns, NS_SLOT_CSPACE)),
            Some((SlotRef::new(cn_ns, NS_SLOT_IPC), IPC_BUF_VA)),
        )?;
        m.tcb_configure_with_ipc_buffer(
            SlotRef::new(cn_srv, SRV_SLOT_TCB),
            Some(SlotRef::new(cn_srv, CS_SELF)),
            Some((SlotRef::new(cn_srv, SRV_SLOT_IPC), IPC_BUF_VA)),
        )?;
        m.tcb_configure_with_ipc_buffer(
            SlotRef::new(cn_cli, CLI_SLOT_TCB),
            Some(SlotRef::new(cn_cli, CS_SELF)),
            Some((SlotRef::new(cn_cli, CLI_SLOT_IPC), IPC_BUF_VA)),
        )?;
        for slot in [
            SlotRef::new(cn_ns, NS_SLOT_TCB),
            SlotRef::new(cn_srv, SRV_SLOT_TCB),
            SlotRef::new(cn_cli, CLI_SLOT_TCB),
        ] {
            m.tcb_set_priority(slot, PROC_PRIORITY, PROC_MAX_PRIORITY)?;
        }
        let ep_ns = m.cap_obj(ep_ns_cap)?;
        let ep_srv = m.cap_obj(ep_srv_cap)?;
        let reply_ns = m.cap_obj(reply_ns_cap)?;
        let reply_srv = m.cap_obj(reply_srv_cap)?;
        let tcb = [
            m.cap_obj(tcb_ns_cap)?,
            m.cap_obj(tcb_srv_cap)?,
            m.cap_obj(tcb_cli_cap)?,
        ];
        // TCB `Inactive → Ready` (kernel chọn lúc `run`/`switch_entry`).
        for tcb_obj in tcb {
            m.start_tcb(tcb_obj)?;
        }
        Ok(Rig {
            ep_ns,
            ep_srv,
            reply_ns,
            reply_srv,
            tcb,
            cnode: [cn_ns, cn_srv, cn_cli],
        })
    })
}

/// `true` ⇔ CSpace của ba tiến trình có **đúng** cap (đọc **từ `Machine`**, không phải lời khai).
fn caps_ok(rig: &Rig) -> bool {
    core_bridge::with_machine(|m: &mut Machine| -> bool {
        let ep = |cnode: ObjId, slot: usize| -> bool {
            match m.cap_at(cnode, slot) {
                Ok(cap) => m
                    .cap_info(cap)
                    .map(|info| info.alive && info.ty == ObjType::Endpoint)
                    .unwrap_or(false),
                Err(_) => false,
            }
        };
        let reply = |cnode: ObjId, slot: usize| -> bool {
            match m.cap_at(cnode, slot) {
                Ok(cap) => m
                    .cap_info(cap)
                    .map(|info| info.alive && info.ty == ObjType::Reply)
                    .unwrap_or(false),
                Err(_) => false,
            }
        };
        ep(rig.cnode[NS], NS_SLOT_EP)
            && ep(rig.cnode[SRV], SRV_SLOT_NS_EP)
            && ep(rig.cnode[SRV], SRV_SLOT_EP)
            && ep(rig.cnode[CLI], CLI_SLOT_NS_EP)
            && reply(rig.cnode[NS], NS_SLOT_REPLY)
            && reply(rig.cnode[SRV], SRV_SLOT_REPLY)
    })
}

// ---------------------------------------------------------------------------------------------
// Chuẩn bị pha: dải user + arena rig
// ---------------------------------------------------------------------------------------------

/// Đăng ký **ba** dải user của pha, sau khi giải phóng dải `ipc2c` đã chết.
///
/// `MAX_USER_RANGES = 8` **không** bị nới: trước pha này 6 ô đang dùng (5 của K5 + 1 của
/// `ipc2c`); dải `ipc2c` (`IPC_VA`) đã chết sau TAP 38 được trả lại ⇒ còn 3 ô trống, đúng ba
/// dải ELF+stack của pha này.
fn prepare_ranges(console: &mut Console) -> bool {
    let before = userload::ranges_used();
    let freed = userload::release_range(crate::ipc2c::IPC_VA);
    RANGES_FREED.store(u64::from(freed), Ordering::Release);
    let ranges = [
        (NS_VA, NS_STACK_TOP - NS_VA),
        (SRV_VA, SRV_STACK_TOP - SRV_VA),
        (CLI_VA, CLI_STACK_TOP - CLI_VA),
    ];
    let mut registered = 0u64;
    let mut index = 0usize;
    while index < ranges.len() {
        if userload::register_range(ranges[index].0, ranges[index].1) {
            registered += 1;
        }
        index += 1;
    }
    let used = userload::ranges_used();
    RANGES_USED.store(used as u64, Ordering::Release);
    let ok = freed && registered == ranges.len() as u64 && used <= userload::MAX_USER_RANGES;
    let _ = writeln!(
        console,
        "# ns: ranges before={before} freed_ipc={} registered={registered} used={used} max={} ok={}",
        u8::from(freed),
        userload::MAX_USER_RANGES,
        u8::from(ok),
    );
    ok
}

/// **`KT-678`** — thu hồi **đúng hai** frame rig (`low`,`high`) về arena boot.
///
/// Đây là **một** đường giải phóng duy nhất cho **cả ba** nhánh lỗi của [`setup`] (vùng không
/// liền, `build_rig` lỗi, cap/distinct sai). Trước KT-678 cả ba nhánh trả `false` mà **không**
/// trả frame — arena rò **2 frame** mỗi lần, dù `free_boot_frame` đã có sẵn (0 lần dùng).
///
/// Lỗi giải phóng (double-free/ngoài arena) được in **có tên** và làm nhánh trả `false` — không
/// nuốt lỗi. `free_boot_frame` **không** giải phóng frame đang bị `Machine` tham chiếu nếu
/// `build_rig` đã chạy: object của core nằm trong `StaticStore`, vùng Untyped chỉ là **sổ** cấp
/// phát; dừng pha (TAP 39 đỏ) nên không ai `Retype` tiếp từ vùng ấy.
fn release_rig_frames(console: &mut Console, low: u64, high: u64) -> bool {
    let low_ok = bootmem::free_boot_frame(low).is_ok();
    let high_ok = bootmem::free_boot_frame(high).is_ok();
    if !low_ok || !high_ok {
        let _ = writeln!(
            console,
            "# ns: setup fail stage=release low=0x{low:x} low_ok={} high=0x{high:x} high_ok={}",
            u8::from(low_ok),
            u8::from(high_ok),
        );
    }
    low_ok && high_ok
}

/// **`KT-678` — ca âm**: cấp **hai** frame như [`setup`] rồi đi **đúng đường giải phóng của nhánh
/// lỗi** ([`release_rig_frames`]) và đòi `frames_before == frames_after`.
///
/// In số frame **thật** đọc từ bitmap arena (không phải hằng): một nhánh lỗi quên trả frame ⇒
/// `frames_after > frames_before`, dòng `ok=0` và TAP 39 **đỏ**. Bản thân phép đo **không** phá
/// rig đang dựng (không được tiêm lỗi thật vào pha), nó chứng minh **hàm giải phóng dùng chung**
/// của ba nhánh — cùng khuôn `probe_reallocation` của `KT-457` (`ipc2c_setup`).
fn probe_error_release(console: &mut Console) -> bool {
    let (before, total) = arena_frames();
    let Some(low) = bootmem::alloc_boot_frame() else {
        let _ = writeln!(console, "# ns: neg leak fail stage=alloc-low ok=0");
        return false;
    };
    let Some(high) = bootmem::alloc_boot_frame() else {
        // Nhánh "cấp `high` lỗi": `low` đã sống ⇒ trả **một** frame, cùng bài học.
        let released = bootmem::free_boot_frame(low).is_ok();
        let (after, _) = arena_frames();
        let ok = released && after == before;
        let _ = writeln!(
            console,
            "# ns: neg leak fail stage=alloc-high released={} frames_before={before} frames_after={after} ok={}",
            u8::from(released),
            u8::from(ok),
        );
        return ok;
    };
    let released = release_rig_frames(console, low, high);
    let (after, total_after) = arena_frames();
    let ok = released && after == before && total_after == total;
    let _ = writeln!(
        console,
        "# ns: neg leak branches=3 frames_before={before} frames_after={after} frames_total={total} released={} ok={}",
        u8::from(released),
        u8::from(ok),
    );
    ok
}

/// Chuẩn bị pha: dải user, một Untyped 8 KiB (hai frame liền nhau), rig trên `Machine` thật.
fn setup(console: &mut Console) -> bool {
    let (used_before, total) = arena_frames();
    FRAMES_BEFORE.store(used_before, Ordering::Release);
    FRAMES_TOTAL.store(total, Ordering::Release);
    if !LOAD_OK.load(Ordering::Acquire) {
        let _ = writeln!(console, "# ns: setup fail stage=load ok=0");
        return false;
    }
    if !prepare_ranges(console) {
        return false;
    }
    // ---- **`KT-678`** — ca âm: chứng minh đường giải phóng của nhánh lỗi trả **đủ 2** frame.
    // Chạy **trước** khi cấp cặp frame của rig; phép đo net-zero nên không đổi `frames_before`.
    let neg_leak = probe_error_release(console);
    NEG_LEAK_OK.store(neg_leak, Ordering::Release);
    if !neg_leak {
        let _ = writeln!(console, "# ns: setup fail stage=neg-leak ok=0");
        return false;
    }
    // ---- Untyped 8 KiB: hai frame **liền nhau** (fail-closed nếu free-list không liền).
    let Some(low) = bootmem::alloc_boot_frame() else {
        let _ = writeln!(console, "# ns: setup fail stage=arena low ok=0");
        return false;
    };
    let Some(high) = bootmem::alloc_boot_frame() else {
        // **`KT-678`** — nhánh lỗi **1 frame**: `low` đã cấp ⇒ phải trả lại trước khi bỏ pha.
        let released = bootmem::free_boot_frame(low).is_ok();
        let (used_after, _) = arena_frames();
        let _ = writeln!(
            console,
            "# ns: setup fail stage=arena high low=0x{low:x} released={} frames_before={used_before} frames_after={used_after} ok=0",
            u8::from(released),
        );
        return false;
    };
    if high != low + 0x1000 {
        // **`KT-678`** — nhánh lỗi **2 frame** (a): vùng không liền ⇒ trả cả hai.
        let released = release_rig_frames(console, low, high);
        let (used_after, _) = arena_frames();
        let _ = writeln!(
            console,
            "# ns: setup fail stage=arena contiguous low=0x{low:x} high=0x{high:x} released={} frames_before={used_before} frames_after={used_after} ok=0",
            u8::from(released),
        );
        return false;
    }
    asm::zero_boot_ram(low, RIG_BYTES);
    let rig = match build_rig(low) {
        Ok(rig) => rig,
        Err(error) => {
            // **`KT-678`** — nhánh lỗi **2 frame** (b): `build_rig` hỏng ⇒ trả cả hai.
            let released = release_rig_frames(console, low, high);
            let (used_after, _) = arena_frames();
            let _ = writeln!(
                console,
                "# ns: setup fail stage=rig err={} code={} released={} frames_before={used_before} frames_after={used_after} ok=0",
                error.name(),
                error.id(),
                u8::from(released),
            );
            return false;
        }
    };
    NS_ENDPOINT.store(rig.ep_ns, Ordering::Release);
    SERVICE_ENDPOINT.store(rig.ep_srv, Ordering::Release);
    REPLY_NS.store(rig.reply_ns, Ordering::Release);
    REPLY_SRV.store(rig.reply_srv, Ordering::Release);
    let mut index = 0;
    while index < PROCS {
        TCB[index].store(rig.tcb[index], Ordering::Release);
        CSPACE[index].store(rig.cnode[index], Ordering::Release);
        index += 1;
    }
    // IPC header: bật lại hook đọc trang `0x7000_2000` (ipc2c đã tắt vì message ≤ 4 MR).
    syscall_env::set_ipc_buffer_va(Some(IPC_BUF_VA));
    let caps = caps_ok(&rig);
    let distinct = rig.tcb[0] != rig.tcb[1]
        && rig.tcb[1] != rig.tcb[2]
        && rig.cnode[0] != rig.cnode[1]
        && rig.cnode[1] != rig.cnode[2]
        && rig.ep_ns != rig.ep_srv;
    let ok = caps && distinct;
    // **`KT-678`** — nhánh lỗi **2 frame** (c): rig dựng xong nhưng bằng chứng cap/distinct sai ⇒
    // trả cả hai frame trước khi bỏ pha (TAP 39 sẽ đỏ vì `ok=0`, không được rò thêm 2 frame).
    let mut released = false;
    if !ok {
        released = release_rig_frames(console, low, high);
    }
    let (used_after, _total) = arena_frames();
    FRAMES_AFTER.store(used_after, Ordering::Release);
    let _ = writeln!(
        console,
        "# ns: rig procs={PROCS} ep_ns={} ep_srv={} reply_ns={} reply_srv={} tcb_ns={} tcb_srv={} tcb_cli={} cs_ns={} cs_srv={} cs_cli={} cs_slots={NS_CNODE_SLOTS}/{PROC_CNODE_SLOTS} ns_ep_slot={NS_SLOT_EP} srv_ep_slot={SRV_SLOT_EP} ipc_va=0x{IPC_BUF_VA:x} caps_ok={} distinct={} rig_bytes={RIG_BYTES} frames={used_before}->{used_after}/{total} released={} neg_leak={} ok={}",
        rig.ep_ns,
        rig.ep_srv,
        rig.reply_ns,
        rig.reply_srv,
        rig.tcb[NS],
        rig.tcb[SRV],
        rig.tcb[CLI],
        rig.cnode[NS],
        rig.cnode[SRV],
        rig.cnode[CLI],
        u8::from(caps),
        u8::from(distinct),
        u8::from(released),
        u8::from(NEG_LEAK_OK.load(Ordering::Acquire)),
        u8::from(ok),
    );
    SETUP_OK.store(ok, Ordering::Release);
    ok
}

// ---------------------------------------------------------------------------------------------
// Vòng chạy: `run` → `on_switched`/`on_exit` → `switch_entry`
// ---------------------------------------------------------------------------------------------

/// Vào **tiến trình đầu** (`namesrv`) — gọi từ `sched2b::schedule` **sau** TAP 38.
///
/// Trước khi chạy, đưa `TTBR0`/`ASID` về **VSpace ảnh** (pha `ipc2c` kết thúc với TTBR0 = bảng B).
/// Mọi đường kết thúc đi qua [`finish`] rồi quay lại vòng lập lịch (`!`).
pub fn run(console: &mut Console) -> ! {
    PHASE.store(PHASE_ACTIVE, Ordering::Release);
    if !crate::ipc2c::activate_image(console) {
        let _ = writeln!(console, "# ns: phase fail stage=ttbr0-image ok=0");
        finish(console)
    }
    if !setup(console) {
        finish(console)
    }
    if !start_proc(NS, console) {
        let _ = writeln!(console, "# ns: run fail stage=start-ns ok=0");
        finish(console)
    }
    CURRENT.store(NS as u32, Ordering::Release);
    LAST_PROC.store(NS as u32, Ordering::Release);
    let entry = ENTRY[NS].load(Ordering::Acquire);
    let sp = STACK_TOP[NS].load(Ordering::Acquire);
    asm::eret_to_el0(entry, sp, spsr_el0())
}

/// Đưa tiến trình `index` sang `Running{hart:0}` (cùng khuôn `ipc2c::start_proc`).
fn start_proc(index: usize, console: &mut Console) -> bool {
    let tcb = TCB[index].load(Ordering::Acquire);
    if tcb == NO_OBJ {
        let _ = writeln!(console, "# ns: start fail proc={index} err=NoTcb");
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
                    "# ns: start fail proc={} tcb={tcb} state={} err=NotRunnable",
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
                "# ns: start fail proc={} tcb={tcb} err={} code={}",
                PROC_NAMES[index],
                error.name(),
                error.id()
            );
            false
        }
    }
}

/// Lưu ngữ cảnh của tiến trình `index` từ khung trap của lần `svc` vừa rồi (**31** ô) + ba giá
/// trị `ELR_EL1`/`SPSR_EL1`/`SP_EL0`.
fn save_context(index: usize, frame: u64, elr: u64, spsr: u64) {
    let mut slot = 0usize;
    while slot < FRAME_SLOTS {
        SAVE_FRAME[index][slot].store(asm::frame_get(frame, slot), Ordering::Release);
        slot += 1;
    }
    // **`KT-458`** — `vec_common` giữ `x9` **gốc** ở ô stack phụ ngay **sau** khung:
    // `str x9,[sp,#-16]!` rồi `sub sp,sp,#256` ⇒ ô ấy ở `frame + 256` (chỉ số `FRAME_SLOTS + 1`).
    // Ô 9 **trong** khung là **chỉ số vector** (8 = sync lower EL), không phải `x9`; nếu
    // `eret_restore` nạp nhầm, tiến trình mất con trỏ sống trong `x9` khi bị **chặn** rồi
    // resume (đo được: `ns_server` fault `far=0x8` tại wrapper `Recv`). Ghi đè bằng giá trị thật
    // — đúng quy ước `KT-262` của stub vector, không đổi stub.
    SAVE_FRAME[index][9].store(asm::frame_get(frame, FRAME_SLOTS + 1), Ordering::Release);
    SAVE_ELR[index].store(elr, Ordering::Release);
    SAVE_SPSR[index].store(spsr, Ordering::Release);
    SAVE_SP[index].store(asm::read_sp_el0(), Ordering::Release);
    SAVED[index].store(true, Ordering::Release);
}

/// Handler `svc` gọi khi `dispatch` trả `Switched` trong pha này: lưu ngữ cảnh rồi để khung
/// `eret` về **EL1h** tại [`switch_entry`].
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
            "PANIC: ns: Switched cho TCB {tcb} không thuộc phép đo"
        );
        vifast_plat_aarch64::debug_halt(4)
    };
    // **`KT-458`** — `Send` đã giao xong nhưng core **nhường CPU** cho người nhận (`state =
    // Ready`) ⇒ khi tiến trình chạy lại, `svc` phải trả **0** theo ABI, không phải `cap` còn
    // trong khung trap. Không sửa thì `namesrv` đếm `errors=2` oan (đo được: `reply()` thấy
    // `sent[0] == 29` dù thư đã tới client/server). Đây là **cùng** phép "ghi `x0` trả về" mà
    // nhánh `Return` làm; chỉ khác là làm trước khi lưu ngữ cảnh.
    if state == TcbState::Ready {
        asm::frame_set(frame, FRAME_X0, 0);
    }
    save_context(index, frame, elr, spsr);
    let blocked = matches!(
        state,
        TcbState::BlockedOnSend { .. }
            | TcbState::BlockedOnRecv { .. }
            | TcbState::BlockedOnReply { .. }
    );
    BLOCKED[index].store(blocked, Ordering::Release);
    // Bằng chứng **kernel-side**: client gọi `Call` trên `Endpoint` dịch vụ của server (không
    // phải `NS_EP` của namesrv) ⇒ core đã ghi MR0 vào object Endpoint ấy.
    if index == CLI && matches!(state, TcbState::BlockedOnReply { .. }) {
        let ep = SERVICE_ENDPOINT.load(Ordering::Acquire);
        if ep != NO_OBJ {
            let mr =
                core_bridge::with_machine(|m: &mut Machine| m.endpoint_last_mr(ep).ok().flatten());
            if let Some(mr) = mr {
                if mr == REQ {
                    SERVICE_MR.store(mr, Ordering::Release);
                    CLIENT_CALL_OK.store(true, Ordering::Release);
                    let _ = writeln!(
                        console,
                        "# ns: client call ep={ep} label=0x{LABEL_CLIENT:x} mr0={mr} blocked={} named=1 ok=1",
                        state_name(Some(state)),
                    );
                }
            }
        }
    }
    asm::write_elr_el1(ns3_switch_entry as *const () as u64);
    asm::write_spsr_el1(spsr_el1h());
    1
}

/// Handler `svc` gọi khi `Exit` trong pha này: ghi mã thoát + đánh dấu xong.
pub fn on_exit(console: &mut Console, tcb: ObjId, code: u64) -> u64 {
    let Some(index) = proc_of(tcb) else {
        let _ = writeln!(console, "PANIC: ns: Exit của TCB {tcb} không thuộc phép đo");
        vifast_plat_aarch64::debug_halt(4)
    };
    EXIT_CODE[index].store(code, Ordering::Release);
    DONE[index].store(true, Ordering::Release);
    BLOCKED[index].store(false, Ordering::Release);
    let state = state_of(index);
    let _ = writeln!(
        console,
        "# ns: exit proc={} tcb={tcb} code={code} state={} done=1 ok=1",
        PROC_NAMES[index],
        state_name(state),
    );
    asm::write_elr_el1(ns3_switch_entry as *const () as u64);
    asm::write_spsr_el1(spsr_el1h());
    1
}

/// **Điểm an toàn** của pha: chọn tiến trình kế, phục hồi ngữ cảnh, `eret` xuống EL0.
#[no_mangle]
pub extern "C" fn ns3_switch_entry() -> ! {
    let mut console = Console;
    let Some(next) = pick_next(&mut console) else {
        finish(&mut console)
    };
    let previous = LAST_PROC.load(Ordering::Acquire);
    if previous != next as u32 {
        SWITCHES.fetch_add(1, Ordering::AcqRel);
    }
    if !start_proc(next, &mut console) {
        finish(&mut console)
    }
    CURRENT.store(next as u32, Ordering::Release);
    LAST_PROC.store(next as u32, Ordering::Release);
    let entry = ENTRY[next].load(Ordering::Acquire);
    let sp = STACK_TOP[next].load(Ordering::Acquire);
    if !SAVED[next].load(Ordering::Acquire) {
        asm::eret_to_el0(entry, sp, spsr_el0())
    }
    restore(next, &mut console)
}

/// Chọn tiến trình kế: `Running` (core đã chọn), rồi `Ready`, bỏ qua tiến trình vừa chạy.
///
/// Pha kết thúc khi **server và client** đều `Exit` — `namesrv` là dịch vụ, sống tới khi ảnh
/// halt (không chờ nó `Exit`).
fn pick_next(console: &mut Console) -> Option<usize> {
    if DONE[SRV].load(Ordering::Acquire) && DONE[CLI].load(Ordering::Acquire) {
        return None;
    }
    let states = [state_of(NS), state_of(SRV), state_of(CLI)];
    let done = [
        DONE[NS].load(Ordering::Acquire),
        DONE[SRV].load(Ordering::Acquire),
        DONE[CLI].load(Ordering::Acquire),
    ];
    let mut index = 0;
    while index < PROCS {
        if !done[index] && matches!(states[index], Some(TcbState::Running { .. })) {
            return Some(index);
        }
        index += 1;
    }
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
    // Không ai chạy được: in **ba** trạng thái **có tên** rồi đỏ (không treo im lặng).
    let _ = writeln!(
        console,
        "# ns: pick fail ns={} srv={} cli={} done_srv={} done_cli={} err=NoRunnableProc ok=0",
        state_name(states[NS]),
        state_name(states[SRV]),
        state_name(states[CLI]),
        u8::from(done[SRV]),
        u8::from(done[CLI]),
    );
    None
}

/// Phục hồi ngữ cảnh của tiến trình `index` rồi `eret` xuống EL0 (**không** trả về).
fn restore(index: usize, console: &mut Console) -> ! {
    if !SAVED[index].load(Ordering::Acquire) {
        let _ = writeln!(
            console,
            "PANIC: ns: phục hồi tiến trình {} nhưng chưa có ngữ cảnh",
            PROC_NAMES[index]
        );
        vifast_plat_aarch64::debug_halt(4)
    }
    let mut frame = [0u64; FRAME_SLOTS];
    let mut slot = 0usize;
    while slot < FRAME_SLOTS {
        frame[slot] = SAVE_FRAME[index][slot].load(Ordering::Acquire);
        slot += 1;
    }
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
                // Bằng chứng kernel-side của **namesrv**: label của message vừa nhận.
                if index == NS {
                    note_label(info.pack());
                    let _ = writeln!(
                        console,
                        "# ns: recv label=0x{:x} len={} caps={} mr0=0x{:x}",
                        info.label(),
                        info.length(),
                        info.caps(),
                        area.mr(0).unwrap_or(0),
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
// Bằng chứng + TAP 39
// ---------------------------------------------------------------------------------------------

/// Đọc `Machine` để chứng minh **cap Endpoint thật** đã đi trọn chuỗi `register` → `lookup`.
///
/// Trả `(ns_cap_ok, cli_cap_ok, ns_rights, cli_rights)` — `rights` có `RIGHT_GRANT` không.
fn check_caps() -> (bool, bool, u8, u8) {
    let cn_ns = CSPACE[NS].load(Ordering::Acquire);
    let cn_cli = CSPACE[CLI].load(Ordering::Acquire);
    let ep_srv = SERVICE_ENDPOINT.load(Ordering::Acquire);
    if cn_ns == NO_OBJ || cn_cli == NO_OBJ || ep_srv == NO_OBJ {
        return (false, false, 0, 0);
    }
    core_bridge::with_machine(|m: &mut Machine| -> (bool, bool, u8, u8) {
        let mut ns_rights = 0u8;
        let mut ns_ok = false;
        // Ô 48 = `CAP_BASE` của `namesrv_qemu.rs` — nơi `CNode.Move` cất cap dịch vụ.
        if let Ok(cap) = m.cap_at(cn_ns, 48) {
            if let Ok(info) = m.cap_info(cap) {
                ns_rights = info.rights;
                ns_ok = info.alive && info.ty == ObjType::Endpoint && info.obj == ep_srv;
            }
        }
        // Window của client (13..16) — kernel cài cap trả về của `lookup` vào đây.
        let mut cli_rights = 0u8;
        let mut cli_ok = false;
        let mut slot = 13usize;
        while slot < 17 {
            if let Ok(cap) = m.cap_at(cn_cli, slot) {
                if let Ok(info) = m.cap_info(cap) {
                    if info.alive && info.ty == ObjType::Endpoint && info.obj == ep_srv {
                        cli_rights = info.rights;
                        cli_ok = true;
                        break;
                    }
                }
            }
            slot += 1;
        }
        (ns_ok, cli_ok, ns_rights, cli_rights)
    })
}

/// Tổng kết pha: in bằng chứng + TAP 39, đánh dấu xong rồi quay lại vòng lập lịch.
fn finish(console: &mut Console) -> ! {
    let (ns_cap_ok, cli_cap_ok, ns_rights, cli_rights) = check_caps();
    let grant_ok = ns_rights & RIGHT_GRANT != 0 && cli_rights & RIGHT_GRANT != 0;
    NS_CAP_OK.store(ns_cap_ok, Ordering::Release);
    CLI_CAP_OK.store(cli_cap_ok, Ordering::Release);
    let srv_mr = core_bridge::with_machine(|m: &mut Machine| {
        let ep = SERVICE_ENDPOINT.load(Ordering::Acquire);
        if ep == NO_OBJ {
            return None;
        }
        m.endpoint_last_mr(ep).ok().flatten()
    })
    .unwrap_or(0);
    SERVICE_MR.store(srv_mr, Ordering::Release);
    let register = REGISTER_SEEN.load(Ordering::Acquire);
    let lookup = LOOKUP_SEEN.load(Ordering::Acquire);
    let call = CLIENT_CALL_OK.load(Ordering::Acquire);
    let client_exit = EXIT_CODE[CLI].load(Ordering::Acquire);
    let server_exit = EXIT_CODE[SRV].load(Ordering::Acquire);
    let ns_recv = NS_RECV.load(Ordering::Acquire);
    let exit_ok = client_exit == REQ + 1 && server_exit == 0;
    let neg_leak = NEG_LEAK_OK.load(Ordering::Acquire);
    let ok = register
        && lookup
        && call
        && srv_mr == REQ
        && ns_cap_ok
        && cli_cap_ok
        && grant_ok
        && exit_ok
        && neg_leak;
    let (used, total) = arena_frames();
    let _ = writeln!(
        console,
        "# ns: umode procs={PROCS} ep_ns={} ep_srv={} cs_ns={} cs_srv={} cs_cli={} ns_recv={ns_recv} register={} lookup={} cap_ns={} cap_cli={} grant_ns={} grant_cli={} same_obj={} ipc_call={} ipc_mr={srv_mr} client_exit={client_exit} server_exit={server_exit} switch={} ranges_freed={} ranges_used={} ranges_max={} neg_leak={} frames={used}/{total} ok={}",
        NS_ENDPOINT.load(Ordering::Acquire),
        SERVICE_ENDPOINT.load(Ordering::Acquire),
        CSPACE[NS].load(Ordering::Acquire),
        CSPACE[SRV].load(Ordering::Acquire),
        CSPACE[CLI].load(Ordering::Acquire),
        u8::from(register),
        u8::from(lookup),
        u8::from(ns_cap_ok),
        u8::from(cli_cap_ok),
        u8::from(ns_rights & RIGHT_GRANT != 0),
        u8::from(cli_rights & RIGHT_GRANT != 0),
        u8::from(ns_cap_ok && cli_cap_ok),
        u8::from(call && srv_mr == REQ),
        SWITCHES.load(Ordering::Acquire),
        RANGES_FREED.load(Ordering::Acquire),
        RANGES_USED.load(Ordering::Acquire),
        userload::MAX_USER_RANGES,
        u8::from(neg_leak),
        u8::from(ok),
    );
    let passed = tap(console, TAP_NO, "ns: register lookup cap + ipc", ok);
    OK.store(ok && passed, Ordering::Release);
    PHASE.store(PHASE_DONE, Ordering::Release);
    crate::sched2b::schedule(console)
}
