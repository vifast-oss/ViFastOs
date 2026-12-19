// SPDX-License-Identifier: MIT OR Apache-2.0
//! `vifast-core` — core kernel `no_std` của K3b: **tầng 1** (KT-58) Untyped + CNode + MDB +
//! capability, **tầng 2** (KT-59) TCB + transition + scheduler 256 mức + ngân sách MCS + hộp
//! thư FIFO, port **nguyên ngữ nghĩa** từ `v2/sim/vifast-sim/src/kobj.rs` (sim vẫn là oracle;
//! core không thiết kế lại).
//!
//! # Phạm vi KT-58 (D2-82 §12 nợ K3b)
//!
//! - **Có**: `Untyped` (watermark, cỡ/căn lề, Retype trọn bộ object lõi, Revoke trả byte),
//!   `CNode` (slot 48 B theo spec, Copy/Mint/Delete/Revoke, quyền 4 bit, badge),
//!   cây dẫn xuất MDB kiểu seL4 (cha–con, reparent khi xoá, revoke cây con, finalise CNode
//!   lồng nhau), và các bất biến `check_caps`/`check_bytes`.
//! - **Không**: Endpoint/Notification/Reply/IPC/WaitAddr/fault (KT-60), Frame/PageTable/
//!   VSpace (K2 object layer, nay ở `vifast_core::vm`, KT-52/KT-417b) — `Retype` các loại reserved
//!   trả `NotSupported` như sim (trừ Frame/PageTable mà sim đã mở ở K2, xem
//!   `docs/k3b-core.md` §khác biệt), kết nối syscall/`init` (KT-61).
//! - **KT-59**: `TcbState` 11 trạng thái + bảng `ALLOWED` 11×11, `Tcb.Configure/SetFaultEp/
//!   SetSpace/SetSchedParams/SetPriority/SetAffinity/SetHome/Suspend/Resume/ReadState`, một
//!   cửa `transition_tcb`; scheduler 256 mức + bitmap, ready queue tĩnh FIFO (round-robin khi
//!   preempt/yield), `dispatch`/`block_current`/`wake`/`yield_current`, preempt ép; ngân sách
//!   MCS `SchedControl.Configure`/`tick`/refill + `pick` chỉ TCB có budget; hộp thư theo hart
//!   FIFO cố định 8 message + backpressure `Busy` + `post_mail`/`process_mail`/`send_mail`.
//!   Donation KT-21 là phần của `Call`/`Reply` (KT-60): giữ trường + công thức
//!   `donated_priority`, chưa có đường tạo donation.
//!
//! # Vì sao `no_std` + tĩnh
//!
//! Core chạy được **cả host test lẫn bare-metal riscv64**: `#![no_std]`,
//! `#![forbid(unsafe_code)]` (D2-17), **không** `alloc`/`Vec`/`String`. `Vec<Meta>`/`Vec<Cap>`
//! của sim thành bảng tĩnh `.bss` (`MAX_OBJECTS`, `MAX_CAPS`, `MAX_SLOT_WORDS`); byte
//! Untyped do [`arena::Region`] kế toán **và** là nguồn duy nhất của byte slot CNode (KT-64: slot
//! lấy từ arena tại `offset + cnode_base`, không còn pool riêng — [`slotmem`]). Mọi truy vấn trả
//! iterator/`Copy` thay `Vec`: `cap_table`, `cap_children`.
//!
//! # Hợp đồng ABI (D2-11)
//!
//! `spec::*` tái xuất hằng sinh từ `spec/abi.toml` (`vifast-abi`): 48 B slot, `cnode_base`
//! 64 B, TCB 512 B, page 4096 B, 16 syscall, 19 mã lỗi. Bốn bit quyền là hằng thiết kế
//! §4.3/QD §3.12 (spec không có bảng quyền).
//!
//! # Không `unsafe`
//!
//! Không con trỏ thô, không `transmute`, không trait `PhysMem`: mọi thứ là chỉ số + mảng tĩnh.
//! Kernel QEMU dùng cùng mã qua `vifast-core` (KT-61). KT-64 nối `TlbFlush` thật qua hook
//! [`TlbEnv`] (arch cài `sfence.vma` — `unsafe` chỉ ở `kernel/vifast-plat-*`, D2-17).

#![no_std]
#![forbid(unsafe_code)]

// **KT-417b (`D2-262` `Q2(c)`)** — object layer/VM (Frame/PageTable/VSpace/Untyped arena) dời
// từ `vifast-plat-common/src/obj/` sang đây: **một** nguồn sự thật, `forbid(unsafe_code)` giữ
// nguyên, 0 global `static` mới. `KT-417d` (W8a) **đã xoá shim** `plat-common::obj` (mọi caller
// dùng thẳng `vifast_core::vm`); phần còn lại của `KT-417d` là đưa bảng VM thành kiểu liên kết
// của `KernelStore`.
pub mod arena;
mod captable;
mod check;
mod check_ipc;
mod core_capxfer;
mod core_deadline;
mod core_finalise;
pub mod core_io;
mod core_ipc;
pub mod core_irq;
mod core_sched;
mod core_sync;
mod core_tcb;
/// **KT-418b** — API entropy của core: `EntropyPool` (trạng thái 256 bit + bộ đếm) **chỉ** cấp
/// byte sau khi được `seed` từ nguồn phần cứng (`virtio-rng`); fail-closed khi chưa seed.
pub mod entropy;
mod error;
mod footprint;
pub mod invoke;
/// **`KT-726`** (`D2-362`) — nhánh invocation của `PowerControl` (16): `SystemOff`/`SystemReset`.
pub mod invoke_power;
pub mod ipc;
mod machine;
mod machine_slot;
pub mod mailbox;
pub mod mcs;
mod mdb;
mod objmeta;
mod objstate;
pub mod observer;
mod perhart;
pub mod sched;
mod slotmem;
pub mod spec;
mod state_write;
pub mod store;
pub mod syscall;
pub mod tcb;
mod tcbdata;
mod tlb;
pub mod trace;
pub mod vm;

// KT-68 — test host cho `CNode.*` invocation + thuật toán capalloc (chỉ khi `cargo test`).
#[cfg(test)]
mod capalloc_tests;
// KT-74 — test host cho `Tcb.SetTls` (method 15 của `[object].Tcb`), chỉ khi `cargo test`.
#[cfg(test)]
mod tls_tests;
// KT-290 — test host cho `Tcb.Configure` (method 0 của `[object].Tcb`) qua invocation, chỉ khi
// `cargo test`.
#[cfg(test)]
mod configure_tests;
// KT-314 — test host cho `Tcb.Resume` (method 12 của `[object].Tcb`) qua invocation, chỉ khi
// `cargo test`.
#[cfg(test)]
mod resume_tests;
// KT-319 — test host cho `Tcb.Suspend` (method 3 của `[object].Tcb`) qua invocation, chỉ khi
// `cargo test`.
#[cfg(test)]
mod suspend_tests;
// **KT-342b** — test host cho **bảo toàn message `NBSend`** (message vào hàng khi không có
// waiter, và không bị rút lại khi TCB gửi `Exit`), chỉ khi `cargo test`.
#[cfg(test)]
mod nb_queue_tests;
// **KT-345b** — test host cho **vòng đời TCB spawn→destroy** của `loop` (Revoke trả byte về 0),
// chỉ khi `cargo test`.
#[cfg(test)]
mod kt345b_tests;
// **KT-408** — test host cho Lõi Kép `KernelStore` + `Machine<S=StaticStore, O>` + ring trace 32 B,
// chỉ khi `cargo test`.
#[cfg(test)]
mod kt408_tests;
// **KT-408c** — test host cho **đồng hồ tick ảo** `Machine::set_now` (đơn điệu + biên nạp lại +
// `t_ns` tăng thật trong ring trace), chỉ khi `cargo test`.
#[cfg(test)]
mod kt408c_tests;
// **KT-408** — khoá dùng chung cho các ca đọc bộ đếm toàn cục `invoke::stats()`.
#[cfg(test)]
mod test_lock;
// **KT-418b** — test host cho API entropy (`EntropyPool`: fail-closed, không lặp, tất định theo
// seed), chỉ khi `cargo test`.
#[cfg(test)]
mod entropy_tests;
// **KT-417** — test host cho `Tcb.{Bind,Unbind}Notification` (13/14) + `CNode.{Mutate,Rotate}`
// (3/6) + hợp đồng `[boot_caps]` sinh từ `spec/abi.toml`, chỉ khi `cargo test`.
#[cfg(test)]
mod invoke417_tests;

// **KT-417h** — test host cho **động cơ VM trên một cây Cap/MDB** của `Machine<S, O>`:
// `add_vm_untyped`/`retype_vm`/`vm_*`/`revoke_with_vm` (thu hồi 4 loại + đóng `F4`), chỉ khi
// `cargo test`.
#[cfg(test)]
mod kt417h_tests;

// **`KT-417i`** (`D2-267` mục 2) — test host cho **API tương thích engine cũ** trên động cơ VM
// mới (`vm/compat.rs`): `retype_vm_cap`/`revoke_cap_with_vm`/`protect`, thống kê + 10 truy vấn,
// `read/write_phys_u64`, ba cửa hàng flush; mỗi phép 1 ca dương + ≥ 3 ca âm, chỉ khi `cargo test`.
// Gộp nguyên văn từ nhánh `spike/kt417i-a` (`@35f296d9`).
#[cfg(test)]
mod kt417i_apply_tests;
// **`KT-417i`** (`D2-267` mục 2) — test host cho bản **chính thức** gộp hai spike: `B1`
// (`SyscallEnv::arch_vm` default ⇒ `None`), `B4` (`add_boot_frame`/`add_boot_vspace`, 0 khe
// Untyped thêm) và helper `vspace_root_and_asid_by_obj` (`KT-417j`), chỉ khi `cargo test`.
#[cfg(test)]
mod kt417i_merge_tests;

// **`KT-417j`** (`D2-268` mục 2-3) — test host cho **đường động cơ VM** của `invoke::dispatch`
// (`invoke_vm.rs`): sáu phép VM (`Untyped.Retype`, `Frame.{Map,Unmap}`, `PageTable.{Map,Unmap}`,
// `CNode.Revoke`) chạy thẳng trên `&mut Machine` + `arch` khi `SyscallEnv::arch_vm()` trả `Some`,
// Frame/VSpace **boot** map/unmap được, và `arch_vm() == None` giữ nguyên đường cũ.
#[cfg(test)]
mod kt417j_tests;
/// **`KT-417k`** — test "một sổ byte" (`Region.cursor` == `vm_untyped_bump`).
mod kt417k_tests;

// **`KT-419`** (`D2-269`) — test host cho hai object IRQ: `IrqControl.GetLine` + bốn method
// `IrqHandler` (1:1 `Notification`, mask/Ack, `CNode.Revoke` gỡ liên kết = Q5), pin `IrqTable`
// 288 B / `Machine` 180112 B, và **ca âm #1** (`Ack` phải bật lại line). Chỉ khi `cargo test`.
#[cfg(test)]
mod irq419_tests;

// **`KT-419c`** (`D2-269` Q3/Q4) — test host cho `IrqControl.GetMsi`: fail-closed `NotSupported`
// khi nền tảng không có MSI controller, `Busy` 14 khi trùng vector/BDF, `InvalidArgument` 5 cho
// BDF/vector sai (KHÔNG `RangeError`), quyền `RIGHT_WRITE`, nguyên tử hook-before-commit +
// rollback `irq_msi_unroute`, và biên dưới `GetLine` theo arch. Chỉ khi `cargo test`.
#[cfg(test)]
mod irq419c_tests;

/// **`KT-419b`** (`D2-274`) — test host bảng IOVA (`IOSpace` + `Frame.{MapIo,UnmapIo}` +
/// `IOSpace.{Attach,Flush}`): 1:1 BDF/`domain`, `AlreadyMapped`/`NotMapped`, fail-closed 18,
/// hook-before-commit + rollback, 6 móc teardown, pin `Machine = 181424`. Chỉ khi `cargo test`.
#[cfg(test)]
#[path = "io419b_tests.rs"]
mod io419b_tests;

/// **`KT-456`** (`D2-321`) — test host cho **`Untyped.Retype(IOSpace)` từ U-mode**: đường syscall
/// `invoke::dispatch` → `invoke_vm::retype` → `retype_target` phải cấp `IOSpace` thật (không
/// `NotSupported` 18), `size_bits != 0` ⇒ `InvalidArgument` 5 nguyên tử, và loại ngoài danh sách
/// trắng VM (`Tcb`) vẫn bị từ chối. Chỉ khi `cargo test`.
#[cfg(test)]
mod invoke456_tests;
/// **KT-417d** — hợp đồng dispatch `PageTable.{Map,Unmap}` (chuyển khoá + quyền + cờ).
#[cfg(test)]
mod ptmap_tests;

/// **`KT-420e`** (`D2-274` Q4) — test host cho `Frame.GetAddress`: 1 ca dương (PA thật của Frame
/// Untyped **và** Frame boot) + 3 ca âm (`InsufficientRights` 3 khi thiếu `RIGHT_READ`,
/// `InvalidCapability` 1 khi cap chết, `WrongObjectType` 2 khi gọi thẳng trên cap `VSpace`) + ca
/// chiếu lỗi nội bộ `RangeError`/`IllegalOperation` ⇒ `NotSupported` 18.
#[cfg(test)]
mod kt420e_tests;
// **KT-417g** — hợp đồng hook `SyscallEnv::{invoke,release_object}` nhận `&mut S::Vm` của
// `KernelStore` (không lấy lại `with_machine` ⇒ không deadlock), chỉ khi `cargo test`.
#[cfg(test)]
mod kt417g_tests;

// **`KT-455`** (`F1`, `D2-318`/`D2-319`) — test host cho **fastpath IPC** (`core_ipc/fastpath.rs`):
// tương đương trạng thái với slowpath (so **toàn bộ** ảnh `Debug` của `Machine`), từng điều kiện
// biên rơi về slowpath, và pin `size_of::<Machine>()` = `181424 B` (bộ đếm là `static`, 0 B).
#[cfg(test)]
mod kt455_tests;

// **`KT-469`** (`D2-321` Đợt 1 Core, Tường #1) — test host cho **tái chế slot thật**
// (`objects[]`/`caps[]` + `endpoints`/`replies`/`notifications`/`sched_contexts`): stress
// **10.000 vòng** tạo/`Revoke`/`Delete`/tái tạo trên `StaticStore` đạt **0 `NotEnoughMemory`,
// 0 rò slot, 0 rò body**, `generation` **+1 mỗi lần cấp lại** và **chặn ABA**; pin
// `size_of::<Machine>()` = `181424 B` (free-list ngầm trong ô chết, **0 B** thêm).
#[cfg(test)]
mod kt469_tests;

/// **`KT-471`** (`D2-321` Đợt 2 Core, Tường #2a) — test host cho **tick ngắt timer thật**
/// ([`Machine::tick_hart`]): trừ budget `SchedContext` của TCB đang `Running`, cạn ⇒
/// `preempt_current` + `dispatch` chọn TCB kế; **đỏ-trước**: bản chưa có preemption làm TCB
/// `loop {}` giữ `Running` và TCB khác `Ready` bị **đói CPU vĩnh viễn**.
#[cfg(test)]
mod kt471_tests;

// KT-857
#[cfg(test)]
mod kt857_tests;

pub use arena::Region;
pub use captable::{CapChildren, CapTable};
pub use check_ipc::TcbIds;
pub use core_ipc::NotificationValue;
pub use core_ipc::{
    ipc_fastpath_stats, EndpointInfo, MsgIds, QueuedIter, QueuedView, SendItems, TcbIpcArea,
};
pub use core_sched::{MailItems, TickOutcome, TickReport};
pub use core_sync::Waiters;
pub use error::{CapId, CapInfo, CheckFailure, KError, ObjId, ObjType, SlotRef};
pub use footprint::{Footprint, FOOTPRINT_PARTS};
pub use ipc::{
    mr_buffer_offset, transfer, IpcArea, IpcBufferBinding, Message, MessageInfo, IPC_BUFFER_ALIGN,
    IPC_BUFFER_BYTES, IPC_BUFFER_MR_END, IPC_BUFFER_MR_OFFSET, IPC_BUFFER_MR_WORDS,
    MAX_CAPS as IPC_MAX_CAPS, MAX_WORDS as IPC_MAX_WORDS, WORDS_IN_IPC_BUFFER, WORDS_IN_REGISTERS,
};
pub use machine::{
    FinaliseEntry, Machine, MAX_CAPS, MAX_ENDPOINTS, MAX_FINALISE, MAX_HARTS, MAX_NOTIFICATIONS,
    MAX_OBJECTS, MAX_QUEUED_MESSAGES, MAX_REPLIES, MAX_SCHED_CONTEXTS, MAX_SLOT_WORDS, MAX_TCBS,
    MAX_UNTYPEDS,
};
pub use mailbox::{FlushMsg, HartMailbox, Mailbox, MailboxMsg, MAILBOX_CAP, MAX_MAIL_LOG};
pub use mcs::{donated_priority, ScBudget, ScInfo};
pub use objstate::{
    waitaddr_bucket, ENDPOINT_QUEUE_CAP, MAX_ADDR_WORDS, MAX_WAIT_NODES, WAITADDR_BUCKETS,
};
pub use observer::{CoreObserver, NoopObserver, TestObserver, PAIR_SLOTS};
pub use perhart::PerHartState;
pub use sched::{HartSched, Published, BITMAP_WORDS, MAX_PRIORITY};
pub use slotmem::{ARENA_SLOT_WORDS, HARNESS_SLOT_WORDS};
pub use store::{HarnessArena, KernelStore, SlotWindow, StaticStore, Table};
pub use trace::{TraceKind, TraceRecord, TraceRing, RING_CAP, RING_PER_HART, TRACE_RECORD_BYTES};
// **KT-408** — kiểu **bảng** mà [`KernelStore`] phủ (trước đây `pub(crate)`): trait công khai cần
// gọi được tên các kiểu này (KT-410 cài `UntypedStore` với cùng bộ kiểu phần tử).
pub use objstate::{AddrWord, EndpointData, NotificationData, QueuedMsg, ReplyData, WaitNode};
pub use slotmem::SlotMem;
pub use spec::{
    ARENA_ALIGN, CNODE_BASE_BYTES, DEFAULT_ALIGN_BYTES, FLAG_GUEST, PAGE_BYTES, RIGHTS_ALL,
    RIGHT_GRANT, RIGHT_GRANT_REPLY, RIGHT_READ, RIGHT_WRITE, SLOT_BYTES, UNTYPED_MIN_BYTES,
};
pub use state_write::NonReadyTarget;
pub use tcb::{
    allowed, allowed_count, coverage, coverage_design, forbidden_count, reserved_count,
    BlockedOnKind, FaultAccess, FaultKind, SleepReason, SuspendMode, TcbInfo, TcbSnapshot,
    TcbState, VmFaultReason, ALLOWED, TCB_STATE_COUNT,
};
pub use tcbdata::{ScData, TcbData};
pub use tlb::{TlbEnv, TlbFlushReport, TlbScope, TlbShootdownReport};
