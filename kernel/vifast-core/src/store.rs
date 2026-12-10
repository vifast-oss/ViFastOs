// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KernelStore`** — trait **đóng** mô tả **100 % bảng** của [`crate::Machine`] (KT-408, D2-259).
//!
//! # Vì sao có tệp này
//!
//! Trước KT-408 `Machine` khai báo **trực tiếp** 23 bảng tĩnh (`[Meta; 256]`, `[Cap; 512]`, …) nên
//! chỉ có **một** mô hình kernel: `ViFastOs-Mission` với bảng `.bss` cố định. Kiến trúc đích
//! (`D2-259` mục 5, `B2`) cần **Lõi Kép**:
//!
//! | Mô hình | `S` | Bảng | Dùng |
//! |---|---|---|---|
//! | `ViFastOs-Mission` | [`StaticStore`] | mảng tĩnh `.bss`, biên `MAX_*` | ảnh sản phẩm hiện tại |
//! | `ViFastOs-General` | `UntypedStore` (`KT-410`) | đặt trong `Untyped` + `BootInfo` Arena | mở rộng động |
//!
//! KT-408 chỉ cài **nửa Mission**: trait + `StaticStore` + tham số hóa `Machine<S, O>`. `KT-410`
//! thêm `UntypedStore` **mà không sửa** `Machine`/`vifast-core` lần nữa.
//!
//! # Thiết kế: `S` là **nhà cung cấp bảng ở mức kiểu**, không phải giá trị
//!
//! `Machine<S, O>` **không** giữ một trường `store: S` — nó giữ **đúng** các trường bảng cũ, chỉ
//! đổi **kiểu** sang kiểu liên kết của `S`:
//!
//! ```text
//! pub struct Machine<S: KernelStore = StaticStore, O: CoreObserver = TestObserver> {
//!     pub(crate) objects: S::Objects,   // = Table<Meta, MAX_OBJECTS> với StaticStore
//!     …
//! }
//! ```
//!
//! Nhờ vậy:
//!
//! - **0 sửa** ~250 điểm truy cập `self.objects[i]`/`self.caps.get_mut(..)`/`self.harts.iter_mut()`
//!   — [`Table`] `Deref` về `[T]` nên **mọi** thao tác slice cũ chạy nguyên;
//! - `Table<T, N>` là `#[repr(transparent)]` trên `[T; N]` nên việc đổi **kiểu** bảng không đổi
//!   cỡ: `KT-408`/`KT-410` giữ nguyên `size_of::<Machine>()` (`D2-84`/`D2-252`/`D2-262`).
//!   `KT-417f` **thêm** đúng một trường `vm: S::Vm` (bảng VM, `D2-264` mục 3) ⇒ pin được **tái
//!   neo** theo số đo thật: `172424` → **`179824`** (`+ VmTables<64,16,4,256> = 7400`), trần
//!   `184.832`/`196.608` **không** nới;
//! - `Machine` vẫn `Copy` (mọi kiểu liên kết `Copy`);
//! - `StaticStore` là **ZST** ⇒ 0 B, không có trạng thái thứ hai để lệch.
//!
//! # Hợp đồng
//!
//! - **Đóng** (`sealed`): chỉ `StaticStore` (KT-408) và `UntypedStore` (`KT-410`) cài được — không
//!   ai ngoài crate thêm mô hình thứ ba làm lệch ngữ nghĩa.
//! - **An toàn**: `#![forbid(unsafe_code)]` của crate áp nguyên; **0** phụ thuộc ngoài.
//! - Mỗi bảng có **đúng** biên `MAX_*` của [`crate::machine`] (`check_kernel.py` đọc các hằng đó
//!   theo **tên**, nên chúng **không** được dời khỏi `machine.rs`).
//! - `const *_EMPTY` là đường dựng **`const fn`** cho `.bss` của kernel
//!   ([`crate::Machine::with_observer`]) — `Default::default()` không dùng được trong `const fn`.

use core::fmt::Debug;
use core::ops::{Deref, DerefMut};

use crate::arena::Region;
use crate::machine::{
    Cap, Meta, MAX_CAPS, MAX_ENDPOINTS, MAX_HARTS, MAX_NOTIFICATIONS, MAX_OBJECTS,
    MAX_QUEUED_MESSAGES, MAX_REPLIES, MAX_SCHED_CONTEXTS, MAX_TCBS, MAX_UNTYPEDS,
};
use crate::objstate::{
    AddrWord, EndpointData, NotificationData, QueuedMsg, ReplyData, WaitNode, MAX_ADDR_WORDS,
    MAX_WAIT_NODES, NODE_NONE, WAITADDR_BUCKETS,
};
use crate::perhart::{HartStateOps, PerHartShared, PerHartState};
use crate::slotmem::{SlotMem, HARNESS_SLOT_WORDS};
use crate::spec::SLOT_BYTES;
use crate::tcbdata::{ScData, TcbData};
// **`KT-417f`** — bảng VM (`VmTables` + A3 `VmObjMeta`) là kiểu liên kết hạng nhất của
// `KernelStore`; biên Mission lấy **đúng** hằng của động cơ (`vm/mod.rs`) — một nguồn, không
// khai lại 64/16/4.
use crate::vm::{
    VmObjMeta, VmTableOps, VmTables, MAX_FLUSHES as VM_MAX_FLUSHES,
    MAX_MAPPINGS as VM_MAX_MAPPINGS, MAX_UNTYPEDS as VM_MAX_UNTYPEDS,
};
// **`KT-475b`** (`D2-329`) — M3': hai kiểu bảng có **cửa sổ runtime** cho mô hình General
// (`CappedTable`/`CappedVm`, xem `store_caps.rs`); Mission giữ `Table`/`VmTables` hằng.
//
// Khai module con bằng `#[path]` **tại đây** (không phải `lib.rs`) để `KT-475b` không chạm
// `lib.rs` — checker API-boundary (KT-241) fail-closed khi `lib.rs` bẩn, và Agent 2 **không**
// được commit (A1-177/A1-180: Lead giữ quyền commit).
#[path = "store_caps.rs"]
pub mod store_caps;
use self::store_caps::{CappedTable, CappedVm};

/// **Bảng tĩnh** `[T; N]` có ngữ nghĩa **slice** — kiểu bảng của [`StaticStore`].
///
/// `#[repr(transparent)]` trên `[T; N]` ⇒ `size_of`/`align` **y hệt** mảng trần (pin
/// `size_of::<Machine>()` không đổi). `Deref`/`DerefMut` về `[T]` cho **mọi** thao tác cũ
/// (`len`, `get`, `get_mut`, `iter`, `iter_mut`, chỉ số `[]`, ép `&[T]`) chạy **nguyên văn** —
/// đó là lý do KT-408 không phải sửa ~250 điểm truy cập.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Table<T, const N: usize>([T; N]);

impl<T, const N: usize> Table<T, N> {
    /// Bọc một mảng tĩnh (dùng trong `const` của [`StaticStore`]).
    pub const fn new(inner: [T; N]) -> Self {
        Self(inner)
    }
}

impl<T, const N: usize> Deref for Table<T, N> {
    type Target = [T];

    fn deref(&self) -> &[T] {
        &self.0
    }
}

impl<T, const N: usize> DerefMut for Table<T, N> {
    fn deref_mut(&mut self) -> &mut [T] {
        &mut self.0
    }
}

impl<T, const N: usize> Default for Table<T, N>
where
    T: Copy + Default,
{
    fn default() -> Self {
        Self([T::default(); N])
    }
}

/// **Cửa sổ byte slot** — 3 thao tác `Machine` dùng trên bảng slot (KT-408).
///
/// Tách thành trait để [`KernelStore::Slots`] **không** bị đóng cứng vào [`SlotMem`]: `KT-410`
/// (`UntypedStore`) có thể cấp cửa sổ slot từ `BootInfo` Arena mà `Machine` không đổi một dòng.
pub trait SlotWindow: Copy + Debug {
    /// Đọc word thứ `i` của cửa sổ bắt đầu `base` (ngoài dải ⇒ 0, fail-closed).
    fn get(&self, base: usize, i: usize) -> u32;
    /// Ghi word thứ `i` của cửa sổ bắt đầu `base` (ngoài dải ⇒ bỏ, fail-closed).
    fn set(&mut self, base: usize, i: usize, value: u32);
    /// Zero `n` word từ `base` (finalise CNode trả slot về 0).
    fn fill_zero(&mut self, base: usize, n: usize);
}

impl SlotWindow for SlotMem {
    fn get(&self, base: usize, i: usize) -> u32 {
        SlotMem::get(self, base, i)
    }

    fn set(&mut self, base: usize, i: usize, value: u32) {
        SlotMem::set(self, base, i, value);
    }

    fn fill_zero(&mut self, base: usize, n: usize) {
        SlotMem::fill_zero(self, base, n);
    }
}

/// **Arena harness** — 2 thao tác `Machine` dùng trên arena CNode kernel cấp (KT-408).
pub trait HarnessArena: Copy + Debug {
    /// Hỏi offset cấp được cho `len` byte căn `align` (không cấp).
    fn probe(&self, len: usize, align: usize) -> Option<usize>;
    /// Cấp `len` byte căn `align`.
    fn alloc(&mut self, len: usize, align: usize) -> Option<usize>;
}

impl HarnessArena for Region {
    fn probe(&self, len: usize, align: usize) -> Option<usize> {
        Region::probe(self, len, align)
    }

    fn alloc(&mut self, len: usize, align: usize) -> Option<usize> {
        Region::alloc(self, len, align)
    }
}

/// **Trait đóng** — nhà cung cấp **toàn bộ** bảng của [`crate::Machine`] (KT-408).
///
/// **24 bảng** (23 bảng `Machine` khai báo trước KT-408 + **bảng VM** `KT-417f`):
///
/// | Nhóm | Kiểu liên kết |
/// |---|---|
/// | Untyped / object / cap | [`Self::Regions`], [`Self::Objects`], [`Self::Caps`] |
/// | **Bảng VM** (`KT-417f`) | [`Self::Vm`] — `VmTables<MAP, FLUSH, UNT, NT>` + 4 bộ đếm |
/// | Cửa sổ byte slot | [`Self::Slots`] |
/// | Arena harness | [`Self::Harness`] |
/// | 5 thân ABI | [`Self::Tcbs`], [`Self::Scs`], [`Self::Endpoints`], [`Self::Replies`], [`Self::Notifications`] |
/// | Free-list chỉ số | [`Self::TcbFree`], [`Self::ScFree`], [`Self::EndpointFree`], [`Self::ReplyFree`], [`Self::NotificationFree`] |
/// | Hàng gửi IPC | [`Self::IpcMsgs`], [`Self::IpcMsgFree`] |
/// | WaitOnAddress | [`Self::AddrWords`], [`Self::WaitNodes`], [`Self::WaitFree`], [`Self::WaitBuckets`], [`Self::WaitBucketsTail`] |
/// | Theo hart | [`Self::Harts`] |
///
/// Mỗi kiểu liên kết phải `Deref<Target = [T]> + DerefMut` để `Machine` giữ **nguyên văn** mã
/// truy cập cũ; `const *_EMPTY` là đường dựng `const fn` cho `.bss`.
pub trait KernelStore: sealed::Sealed + Copy + Debug + Sized + 'static {
    /// `regions[16]` — arena Untyped.
    type Regions: Copy + Debug + Deref<Target = [Region]> + DerefMut;
    /// `objects[256]` — `Meta` (48 B) của mọi object.
    type Objects: Copy + Debug + Deref<Target = [Meta]> + DerefMut;
    /// `caps[512]` — bảng capability.
    type Caps: Copy + Debug + Deref<Target = [Cap]> + DerefMut;
    /// **`KT-417f`** — bảng VM của động cơ (`VmTables<MAP, FLUSH, UNT, NT>` + 4 bộ đếm), kiểu
    /// liên kết hạng nhất thay cho global `static` (`D2-262`/`D2-264`): `StaticStore` =
    /// `VmTables<64, 16, 4, 256>` (Mission), `UntypedStore` = `VmTables<256, 32, 16, 1_024>`
    /// (General). Cỡ bị chặn bằng `const` assert **M3** ở cuối tệp.
    ///
    /// **`KT-417h`** — kèm [`VmTableOps`]: động cơ VM ở `vm::single` chạm bảng qua cửa hẹp này
    /// nên `Machine<StaticStore>` và `Machine<UntypedStore>` dùng **chung** một thân động cơ
    /// (0 byte tăng ở `Meta`/`Cap`/`Machine`).
    type Vm: Copy + Debug + Sized + 'static + VmTableOps;
    /// Cửa sổ byte slot CNode (`SlotMem`, 16.384 B) — xem [`SlotWindow`].
    type Slots: SlotWindow;
    /// Arena logic của CNode **harness** (kernel cấp, không có byte Untyped) — xem
    /// [`HarnessArena`].
    type Harness: HarnessArena;
    /// `tcbs[64]` — thân TCB.
    type Tcbs: Copy + Debug + Deref<Target = [TcbData]> + DerefMut;
    /// `tcb_free[64]` — free-list chỉ số TCB.
    type TcbFree: Copy + Debug + Deref<Target = [u16]> + DerefMut;
    /// `scs[32]` — thân SchedContext.
    type Scs: Copy + Debug + Deref<Target = [ScData]> + DerefMut;
    /// `sc_free[32]`.
    type ScFree: Copy + Debug + Deref<Target = [u16]> + DerefMut;
    /// `endpoints[16]` — thân Endpoint.
    type Endpoints: Copy + Debug + Deref<Target = [EndpointData]> + DerefMut;
    /// `endpoint_free[16]`.
    type EndpointFree: Copy + Debug + Deref<Target = [u16]> + DerefMut;
    /// `replies[32]` — thân Reply.
    type Replies: Copy + Debug + Deref<Target = [ReplyData]> + DerefMut;
    /// `reply_free[32]`.
    type ReplyFree: Copy + Debug + Deref<Target = [u16]> + DerefMut;
    /// `notifications[16]` — thân Notification.
    type Notifications: Copy + Debug + Deref<Target = [NotificationData]> + DerefMut;
    /// `notification_free[16]`.
    type NotificationFree: Copy + Debug + Deref<Target = [u16]> + DerefMut;
    /// `ipc_msgs[24]` — pool message đang chờ trong hàng gửi Endpoint.
    type IpcMsgs: Copy + Debug + Deref<Target = [QueuedMsg]> + DerefMut;
    /// `ipc_msg_free[24]`.
    type IpcMsgFree: Copy + Debug + Deref<Target = [u16]> + DerefMut;
    /// `addr_words[64]` — bảng `(frame, offset) -> u64` của WaitOnAddress.
    type AddrWords: Copy + Debug + Deref<Target = [AddrWord]> + DerefMut;
    /// `wait_nodes[64]` — waiter của WaitOnAddress.
    type WaitNodes: Copy + Debug + Deref<Target = [WaitNode]> + DerefMut;
    /// `wait_free[64]`.
    type WaitFree: Copy + Debug + Deref<Target = [u16]> + DerefMut;
    /// `wait_buckets[64]` — đầu bucket băm.
    type WaitBuckets: Copy + Debug + Deref<Target = [u16]> + DerefMut;
    /// `wait_buckets_tail[64]` — đuôi bucket băm.
    type WaitBucketsTail: Copy + Debug + Deref<Target = [u16]> + DerefMut;
    /// **`KT-448`** — số ô bảng `next` của [`crate::sched::HartSched`] ở mô hình này = `ObjId`
    /// lớn nhất + 1 (`MAX_OBJECTS + 1 = 257` với Mission, `GENERAL_MAX_OBJECTS + 1 = 1.025` với
    /// General). Đây là **nguồn sự thật duy nhất** cho cỡ [`Self::HartState`]; `Machine` dùng
    /// hằng này để `sched_sync`/`check_sched` **fail-closed** (`NotEnoughMemory`) thay vì cắt
    /// bit hoặc panic khi `ObjId` vượt miền.
    const SCHED_NEXT: usize;
    /// **`KT-448`** — phần tử của bảng hart = [`PerHartState`]`<SCHED_NEXT>` (Mission
    /// `PerHartState<257>`, General `PerHartState<1025>`). `Machine<S>` chỉ chạm phần tử này
    /// qua [`HartStateOps`] (sched) + `Deref` về [`crate::perhart::PerHartShared`]
    /// (`published`/`mail`/`tlb_pending`/`trace`).
    type HartState: Copy + Debug + HartStateOps + Deref<Target = PerHartShared> + DerefMut;
    /// `harts[8]` — [`Self::HartState`] (sched/published/mail/tlb_pending/trace). Cỡ của
    /// `sched.next` **đi qua đây** (`PerHartState<NEXT_LEN>`), không dùng hằng toàn cục.
    type Harts: Copy + Debug + Deref<Target = [Self::HartState]> + DerefMut;

    /// Giá trị rỗng **const** của từng bảng (đường dựng `.bss` của kernel).
    const REGIONS_EMPTY: Self::Regions;
    /// Xem [`Self::REGIONS_EMPTY`].
    const OBJECTS_EMPTY: Self::Objects;
    /// Xem [`Self::REGIONS_EMPTY`].
    const CAPS_EMPTY: Self::Caps;
    /// **`KT-417f`** — bảng VM rỗng (`VmTables::EMPTY`: 4 bộ đếm, trong đó `next_id`/`next_asid`
    /// **khác 0** nên `.bss` zero không đủ — xem [`crate::Machine::init_zeroed`]). Xem
    /// [`Self::REGIONS_EMPTY`].
    const VM_EMPTY: Self::Vm;
    /// Xem [`Self::REGIONS_EMPTY`].
    const SLOTS_EMPTY: Self::Slots;
    /// Xem [`Self::REGIONS_EMPTY`].
    const HARNESS_EMPTY: Self::Harness;
    /// Xem [`Self::REGIONS_EMPTY`].
    const TCBS_EMPTY: Self::Tcbs;
    /// Xem [`Self::REGIONS_EMPTY`].
    const TCB_FREE_EMPTY: Self::TcbFree;
    /// Xem [`Self::REGIONS_EMPTY`].
    const SCS_EMPTY: Self::Scs;
    /// Xem [`Self::REGIONS_EMPTY`].
    const SC_FREE_EMPTY: Self::ScFree;
    /// Xem [`Self::REGIONS_EMPTY`].
    const ENDPOINTS_EMPTY: Self::Endpoints;
    /// Xem [`Self::REGIONS_EMPTY`].
    const ENDPOINT_FREE_EMPTY: Self::EndpointFree;
    /// Xem [`Self::REGIONS_EMPTY`].
    const REPLIES_EMPTY: Self::Replies;
    /// Xem [`Self::REGIONS_EMPTY`].
    const REPLY_FREE_EMPTY: Self::ReplyFree;
    /// Xem [`Self::REGIONS_EMPTY`].
    const NOTIFICATIONS_EMPTY: Self::Notifications;
    /// Xem [`Self::REGIONS_EMPTY`].
    const NOTIFICATION_FREE_EMPTY: Self::NotificationFree;
    /// Xem [`Self::REGIONS_EMPTY`].
    const IPC_MSGS_EMPTY: Self::IpcMsgs;
    /// Xem [`Self::REGIONS_EMPTY`].
    const IPC_MSG_FREE_EMPTY: Self::IpcMsgFree;
    /// Xem [`Self::REGIONS_EMPTY`].
    const ADDR_WORDS_EMPTY: Self::AddrWords;
    /// Xem [`Self::REGIONS_EMPTY`].
    const WAIT_NODES_EMPTY: Self::WaitNodes;
    /// Xem [`Self::REGIONS_EMPTY`].
    const WAIT_FREE_EMPTY: Self::WaitFree;
    /// Xem [`Self::REGIONS_EMPTY`].
    const WAIT_BUCKETS_EMPTY: Self::WaitBuckets;
    /// Xem [`Self::REGIONS_EMPTY`].
    const WAIT_BUCKETS_TAIL_EMPTY: Self::WaitBucketsTail;
    /// Xem [`Self::REGIONS_EMPTY`].
    const HARTS_EMPTY: Self::Harts;

    /// **`KT-475b`** (`D2-329`, M3') — đặt **biên bảng Endpoint đang dùng thật** (suy từ RAM
    /// khả dụng lúc boot) vào **cửa sổ runtime** của bảng Endpoint + free-list.
    ///
    /// Mặc định là **no-op**: Mission giữ biên hằng `MAX_ENDPOINTS`; chỉ `UntypedStore` (General)
    /// thu cửa sổ về `endpoints_cap` mà `plat` tính bằng [`general_caps_for_ram`]. Không panic,
    /// không cấp phát — `CappedTable::set_len` kẹp ở trần vật lý.
    fn set_endpoint_cap(
        _endpoints: &mut Self::Endpoints,
        _free: &mut Self::EndpointFree,
        _slots: usize,
    ) {
    }
}

/// **`ViFastOs-Mission`** — bảng tĩnh `.bss` với biên `MAX_*` của [`crate::machine`] (KT-408).
///
/// ZST: **0 B**, không trạng thái, không `unsafe`. Đây là mô hình của **ảnh sản phẩm** hiện tại
/// (`D2-259` mục 5) — `KT-410` thêm `UntypedStore` cho `ViFastOs-General` **song song**, không
/// thay thế.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StaticStore;

impl StaticStore {
    /// Giá trị duy nhất của nhà cung cấp bảng Mission (ZST).
    pub const EMPTY: Self = Self;
}

impl sealed::Sealed for StaticStore {}

impl KernelStore for StaticStore {
    type Regions = Table<Region, MAX_UNTYPEDS>;
    type Objects = Table<Meta, MAX_OBJECTS>;
    type Caps = Table<Cap, MAX_CAPS>;
    type Vm = VmTables<VM_MAX_MAPPINGS, VM_MAX_FLUSHES, VM_MAX_UNTYPEDS, MAX_OBJECTS>;
    type Slots = SlotMem;
    type Harness = Region;
    type Tcbs = Table<TcbData, MAX_TCBS>;
    type TcbFree = Table<u16, MAX_TCBS>;
    type Scs = Table<ScData, MAX_SCHED_CONTEXTS>;
    type ScFree = Table<u16, MAX_SCHED_CONTEXTS>;
    type Endpoints = Table<EndpointData, MAX_ENDPOINTS>;
    type EndpointFree = Table<u16, MAX_ENDPOINTS>;
    type Replies = Table<ReplyData, MAX_REPLIES>;
    type ReplyFree = Table<u16, MAX_REPLIES>;
    type Notifications = Table<NotificationData, MAX_NOTIFICATIONS>;
    type NotificationFree = Table<u16, MAX_NOTIFICATIONS>;
    type IpcMsgs = Table<QueuedMsg, MAX_QUEUED_MESSAGES>;
    type IpcMsgFree = Table<u16, MAX_QUEUED_MESSAGES>;
    type AddrWords = Table<AddrWord, MAX_ADDR_WORDS>;
    type WaitNodes = Table<WaitNode, MAX_WAIT_NODES>;
    type WaitFree = Table<u16, MAX_WAIT_NODES>;
    type WaitBuckets = Table<u16, WAITADDR_BUCKETS>;
    type WaitBucketsTail = Table<u16, WAITADDR_BUCKETS>;
    // **`KT-448`** — `SCHED_NEXT`/`HartState` cùng một biểu thức (`MAX_OBJECTS + 1`): Mission giữ
    // **0 B tăng** (`HartSched<257>` y hệt bản cũ), `size_of::<Machine<StaticStore>>()` = `181.424`.
    const SCHED_NEXT: usize = MAX_OBJECTS + 1;
    type HartState = PerHartState<{ MAX_OBJECTS + 1 }>;
    type Harts = Table<PerHartState<{ MAX_OBJECTS + 1 }>, MAX_HARTS>;

    const REGIONS_EMPTY: Self::Regions = Table::new([Region::EMPTY; MAX_UNTYPEDS]);
    const OBJECTS_EMPTY: Self::Objects = Table::new([Meta::EMPTY; MAX_OBJECTS]);
    const CAPS_EMPTY: Self::Caps = Table::new([Cap::EMPTY; MAX_CAPS]);
    const VM_EMPTY: Self::Vm = VmTables::EMPTY;
    const SLOTS_EMPTY: Self::Slots = SlotMem::EMPTY;
    const HARNESS_EMPTY: Self::Harness = Region::new(0, HARNESS_SLOT_WORDS * SLOT_BYTES);
    const TCBS_EMPTY: Self::Tcbs = Table::new([TcbData::EMPTY; MAX_TCBS]);
    const TCB_FREE_EMPTY: Self::TcbFree = Table::new([0; MAX_TCBS]);
    const SCS_EMPTY: Self::Scs = Table::new([ScData::EMPTY; MAX_SCHED_CONTEXTS]);
    const SC_FREE_EMPTY: Self::ScFree = Table::new([0; MAX_SCHED_CONTEXTS]);
    const ENDPOINTS_EMPTY: Self::Endpoints = Table::new([EndpointData::EMPTY; MAX_ENDPOINTS]);
    const ENDPOINT_FREE_EMPTY: Self::EndpointFree = Table::new([0; MAX_ENDPOINTS]);
    const REPLIES_EMPTY: Self::Replies = Table::new([ReplyData::EMPTY; MAX_REPLIES]);
    const REPLY_FREE_EMPTY: Self::ReplyFree = Table::new([0; MAX_REPLIES]);
    const NOTIFICATIONS_EMPTY: Self::Notifications = Table::new(
        [NotificationData {
            word: 0,
            badge: 0,
            waiter: None,
            bound_sc: None,
        }; MAX_NOTIFICATIONS],
    );
    const NOTIFICATION_FREE_EMPTY: Self::NotificationFree = Table::new([0; MAX_NOTIFICATIONS]);
    const IPC_MSGS_EMPTY: Self::IpcMsgs = Table::new([QueuedMsg::EMPTY; MAX_QUEUED_MESSAGES]);
    const IPC_MSG_FREE_EMPTY: Self::IpcMsgFree = Table::new([0; MAX_QUEUED_MESSAGES]);
    const ADDR_WORDS_EMPTY: Self::AddrWords = Table::new([AddrWord::EMPTY; MAX_ADDR_WORDS]);
    const WAIT_NODES_EMPTY: Self::WaitNodes = Table::new([WaitNode::EMPTY; MAX_WAIT_NODES]);
    const WAIT_FREE_EMPTY: Self::WaitFree = Table::new([0; MAX_WAIT_NODES]);
    const WAIT_BUCKETS_EMPTY: Self::WaitBuckets = Table::new([NODE_NONE; WAITADDR_BUCKETS]);
    const WAIT_BUCKETS_TAIL_EMPTY: Self::WaitBucketsTail =
        Table::new([NODE_NONE; WAITADDR_BUCKETS]);
    const HARTS_EMPTY: Self::Harts =
        Table::new([PerHartState::<{ MAX_OBJECTS + 1 }>::new(); MAX_HARTS]);
}

/// **Trait đóng** — không ai ngoài `vifast-core` cài [`KernelStore`] (mô hình thứ ba sẽ làm lệch
/// ngữ nghĩa `D2-259` mục 5). `KT-410` cài `UntypedStore` **trong** crate này.
mod sealed {
    /// Chỉ `vifast-core` cài được (xem [`super::KernelStore`]).
    pub trait Sealed {}
}

// **KT-408** — bằng chứng **0 B** của nhà cung cấp bảng Mission (const assert: chạy cả khi build
// bare-metal, không chỉ `cargo test`).
const _: () = assert!(
    core::mem::size_of::<StaticStore>() == 0,
    "StaticStore phải 0 B (ZST) — mô hình Mission không trả byte cho nhà cung cấp bảng"
);
// **KT-408** — `Table` phải **trong suốt**: cỡ/align y hệt mảng trần, nếu không pin
// `size_of::<Machine>()` (172424 sau KT-417b) sẽ lệch.
const _: () = assert!(
    core::mem::size_of::<Table<Meta, MAX_OBJECTS>>() == core::mem::size_of::<[Meta; MAX_OBJECTS]>(),
    "Table<T, N> phải cùng cỡ [T; N] (repr(transparent))"
);

// =============================================================================================
// **KT-410** — `ViFastOs-General`: `UntypedStore` (`D2-259` mục 5, `B2`)
// =============================================================================================

/// Bộ biên bảng của mô hình **General** (`ViFastOs-General`) — `D2-259` mục 5.
///
/// # Vì sao là **trần hằng** + **cửa sổ runtime** (M3', `KT-475b`/`D2-329`)
///
/// `Machine<S, O>` **không** giữ trường `store: S` (xem đầu tệp): `S` chỉ chọn **kiểu** bảng, và
/// mọi bảng là trường của `Machine`. Vì vậy bảng của `S` phải dựng được bằng **`const`**
/// (`S::*_EMPTY`) — tức là `Table<T, N>` với `N` biết lúc biên dịch. `UntypedStore` vì thế dùng
/// **bộ trần General** rộng hơn `MAX_*` của Mission; `Machine<UntypedStore>` **lớn hơn** nhiều
/// (≈ 0,72 MiB) và được đặt **trong RAM Untyped** qua `physmap` bởi
/// `vifast-plat-common::untyped_store` + `vifast-objmem` (không nằm trong `.bss` của ảnh).
///
/// **`KT-475b`** — trần `N`/`MAP` là **vật lý** (phải vừa cửa sổ NOLOAD 2 MiB); **biên đang
/// dùng thật** (`endpoints_cap`/`mappings_cap`) do [`general_caps_for_ram`] **suy từ RAM khả dụng**
/// lúc boot và được ghi vào cửa sổ runtime của [`CappedTable`]/[`CappedVm`] (M3' thay M3).
///
/// # Nợ "General chỉ lập lịch được 256 object" — **ĐÃ ĐÓNG ở `KT-448`** (`D2-314`)
///
/// `KT-410` ghi rõ: `HartSched::next` từng là `[u16; MAX_OBJECTS + 1]` cố định **nằm trong
/// `Machine`** ⇒ mô hình General (1.024 object) lập lịch được đúng `ObjId ≤ 256`. `KT-448`
/// **tham số hoá** `HartSched<NEXT_LEN>`/`PerHartState<NEXT_LEN>` và lấy cỡ **qua**
/// [`KernelStore::Harts`]: Mission `next = MAX_OBJECTS + 1 = 257` (**0 B tăng**, pin
/// `size_of::<Machine<StaticStore>>()` = `181.424 B` giữ nguyên), General
/// `next = GENERAL_MAX_OBJECTS + 1 = 1.025` (`Machine<UntypedStore>` ≤ `GENERAL_MODEL_BUDGET`, M3'). Mọi `ObjId`
/// tới `S::SCHED_NEXT − 1` vào được ready queue; ngoài miền ⇒
/// [`crate::error::KError::NotEnoughMemory`] (fail-closed, không cắt bit, không panic).
pub const GENERAL_MAX_OBJECTS: usize = 1024;
/// Số cap tối đa của mô hình General (Mission: `MAX_CAPS = 512`).
pub const GENERAL_MAX_CAPS: usize = 1024;
/// **M3'** — trần **vật lý** số mapping VSpace→Frame của bảng VM mô hình General (Mission:
/// [`crate::vm::MAX_MAPPINGS`] = 64). Trần suy từ cấu hình RAM lớn nhất trong DoD `KT-475b`
/// (`-m 512M`, xem [`GENERAL_MODEL_MAX_RAM_BYTES`]/[`GENERAL_MAPPING_RAM_BYTES`]); **biên đang
/// dùng thật** nhỏ hơn hoặc bằng, do [`general_caps_for_ram`] suy từ RAM DTB lúc boot.
pub const GENERAL_MAX_MAPPINGS: usize = 4096;
/// **M3'** (`KT-475b`/`D2-329`) — RAM lớn nhất trong ba cấu hình DoD (`-m 128M/256M/512M`);
/// trần bảng General được suy **từ chính cấu hình này**, không phải hằng chọn tay.
pub const GENERAL_MODEL_MAX_RAM_BYTES: u64 = 512 << 20;
/// **M3'** — một body Endpoint cho mỗi **4 MiB** RAM khả dụng (128M→32, 256M→64, 512M→128).
pub const GENERAL_ENDPOINT_RAM_BYTES: u64 = 4 << 20;
/// **M3'** — một ô mapping cho mỗi **128 KiB** RAM khả dụng (128M→1.024, 256M→2.048,
/// 512M→4.096). M3 cũ (256) chỉ còn là **sàn** fail-open cho RAM nhỏ.
pub const GENERAL_MAPPING_RAM_BYTES: u64 = 128 << 10;
/// Sàn **biên đang dùng** khi RAM khả dụng nhỏ bất thường (giữ nguyên biên M3 cũ, không co về 0).
pub const GENERAL_MIN_ENDPOINTS: usize = MAX_ENDPOINTS;
/// Sàn mapping — đúng biên M3 cũ (`KT-417f`), fail-open với RAM nhỏ.
pub const GENERAL_MIN_MAPPINGS: usize = 256;

/// **M3'** (`KT-475b`/`D2-329`) — biên bảng General **suy từ RAM khả dụng thật**:
/// `(endpoints_cap, mappings_cap)` = `(RAM / 4 MiB, RAM / 128 KiB)` kẹp vào
/// `[sàn M3 cũ, trần vật lý]`. Hàm **thuần, `const`** — `vifast-plat-*` gọi nó với `ram_bytes()`
/// từ DTB của lần boot (`platcfg`) rồi ghi vào cửa sổ runtime (`Machine::set_table_caps`).
///
/// Không đọc thời gian, không đọc MMIO: **một** công thức cho cả ảnh General lẫn test host.
pub const fn general_caps_for_ram(usable_bytes: u64) -> (usize, usize) {
    let e = (usable_bytes / GENERAL_ENDPOINT_RAM_BYTES) as usize;
    let m = (usable_bytes / GENERAL_MAPPING_RAM_BYTES) as usize;
    let e = if e < GENERAL_MIN_ENDPOINTS {
        GENERAL_MIN_ENDPOINTS
    } else if e > GENERAL_MAX_ENDPOINTS {
        GENERAL_MAX_ENDPOINTS
    } else {
        e
    };
    let m = if m < GENERAL_MIN_MAPPINGS {
        GENERAL_MIN_MAPPINGS
    } else if m > GENERAL_MAX_MAPPINGS {
        GENERAL_MAX_MAPPINGS
    } else {
        m
    };
    (e, m)
}

/// Số yêu cầu flush đang chờ của bảng VM mô hình General (Mission:
/// [`crate::vm::MAX_FLUSHES`] = 16) — `KT-417f`.
pub const GENERAL_MAX_FLUSHES: usize = 32;
/// Số Untyped tối đa của mô hình General (giữ `16` như Mission: `REGION_SLOT_WORDS` chia theo
/// `MAX_UNTYPEDS`).
pub const GENERAL_MAX_UNTYPEDS: usize = MAX_UNTYPEDS;
/// Số body TCB tối đa của mô hình General (Mission: `MAX_TCBS = 64`) — tiêu chí `KT-410` đòi
/// **≥ 512**.
pub const GENERAL_MAX_TCBS: usize = 512;
/// Số body SchedContext tối đa của mô hình General (Mission: `MAX_SCHED_CONTEXTS = 32`).
pub const GENERAL_MAX_SCHED_CONTEXTS: usize = 64;
/// **M3'** — trần **vật lý** số body Endpoint của mô hình General (Mission:
/// `MAX_ENDPOINTS = 16`). Như [`GENERAL_MAX_MAPPINGS`]: **biên đang dùng thật** do
/// [`general_caps_for_ram`] suy từ RAM khả dụng lúc boot.
pub const GENERAL_MAX_ENDPOINTS: usize = 128;
/// Số body Reply tối đa của mô hình General (Mission: `MAX_REPLIES = 32`).
pub const GENERAL_MAX_REPLIES: usize = 32;
/// Số body Notification tối đa của mô hình General (Mission: `MAX_NOTIFICATIONS = 16`).
pub const GENERAL_MAX_NOTIFICATIONS: usize = 16;
/// Pool message đang chờ của mô hình General (Mission: `MAX_QUEUED_MESSAGES = 24`).
pub const GENERAL_MAX_QUEUED_MESSAGES: usize = 24;
/// Bảng `(frame, offset) -> u64` của WaitOnAddress, mô hình General (Mission: `64`).
pub const GENERAL_MAX_ADDR_WORDS: usize = 64;
/// Số nút waiter WaitOnAddress của mô hình General — **bằng `GENERAL_MAX_TCBS`** (mỗi TCB tối đa
/// một nút, cùng quy tắc `MAX_WAIT_NODES = MAX_TCBS` của Mission).
pub const GENERAL_MAX_WAIT_NODES: usize = GENERAL_MAX_TCBS;
/// Số hart tối đa của mô hình General (giữ `8` như Mission — `MAX_HARTS` là biên mô hình).
pub const GENERAL_MAX_HARTS: usize = MAX_HARTS;

/// **`ViFastOs-General`** — nhà cung cấp bảng **rộng** cho chế độ `General` (`D2-259` mục 5).
///
/// ZST như [`StaticStore`]: **0 B** trạng thái, không `unsafe`, không cấp phát. Khác biệt **duy
/// nhất** so với Mission là **cỡ bảng** (`GENERAL_*` thay `MAX_*`), nên **cùng một mã lõi**
/// (`Machine<S, O>`) chạy cả hai mô hình — đó là toàn bộ mục đích của `B2`.
///
/// # Vì sao cài **trong** crate này
///
/// [`KernelStore`] là trait **đóng** (`mod sealed`): mô hình thứ ba ngoài crate sẽ làm lệch ngữ
/// nghĩa `D2-259` mục 5. `KT-408` đã ghi sẵn *"`KT-410` cài `UntypedStore` **trong** crate này"*.
/// Phần **chạm bộ nhớ vật lý** (đặt `Machine<UntypedStore>` vào RAM Untyped qua `physmap`, cắt
/// arena từ `BootInfo`) nằm ở `vifast-plat-common::untyped_store` + `vifast-objmem` — hai nơi
/// **được phép** `unsafe` (D2-17) và `vifast-core` giữ nguyên `#![forbid(unsafe_code)]`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct UntypedStore;

impl UntypedStore {
    /// Giá trị duy nhất của nhà cung cấp bảng General (ZST).
    pub const EMPTY: Self = Self;
}

impl sealed::Sealed for UntypedStore {}

impl KernelStore for UntypedStore {
    type Regions = Table<Region, GENERAL_MAX_UNTYPEDS>;
    type Objects = Table<Meta, GENERAL_MAX_OBJECTS>;
    type Caps = Table<Cap, GENERAL_MAX_CAPS>;
    // **`KT-475b`** (M3') — bảng VM General có **biên mapping runtime** (`CappedVm`): trần vật lý
    // `4.096`, biên đang dùng suy từ RAM thật (`general_caps_for_ram`) rồi ghi bằng
    // `Machine::set_table_caps`.
    type Vm = CappedVm<
        GENERAL_MAX_MAPPINGS,
        GENERAL_MAX_FLUSHES,
        GENERAL_MAX_UNTYPEDS,
        GENERAL_MAX_OBJECTS,
    >;
    type Slots = SlotMem;
    type Harness = Region;
    type Tcbs = Table<TcbData, GENERAL_MAX_TCBS>;
    type TcbFree = Table<u16, GENERAL_MAX_TCBS>;
    type Scs = Table<ScData, GENERAL_MAX_SCHED_CONTEXTS>;
    type ScFree = Table<u16, GENERAL_MAX_SCHED_CONTEXTS>;
    // **`KT-475b`** (M3') — bảng Endpoint General có **cửa sổ runtime** (`CappedTable`): trần vật
    // lý `128`, biên đang dùng suy từ RAM thật; free-list dùng **cùng** biên.
    type Endpoints = CappedTable<EndpointData, GENERAL_MAX_ENDPOINTS>;
    type EndpointFree = CappedTable<u16, GENERAL_MAX_ENDPOINTS>;
    type Replies = Table<ReplyData, GENERAL_MAX_REPLIES>;
    type ReplyFree = Table<u16, GENERAL_MAX_REPLIES>;
    type Notifications = Table<NotificationData, GENERAL_MAX_NOTIFICATIONS>;
    type NotificationFree = Table<u16, GENERAL_MAX_NOTIFICATIONS>;
    type IpcMsgs = Table<QueuedMsg, GENERAL_MAX_QUEUED_MESSAGES>;
    type IpcMsgFree = Table<u16, GENERAL_MAX_QUEUED_MESSAGES>;
    type AddrWords = Table<AddrWord, GENERAL_MAX_ADDR_WORDS>;
    type WaitNodes = Table<WaitNode, GENERAL_MAX_WAIT_NODES>;
    type WaitFree = Table<u16, GENERAL_MAX_WAIT_NODES>;
    type WaitBuckets = Table<u16, WAITADDR_BUCKETS>;
    type WaitBucketsTail = Table<u16, WAITADDR_BUCKETS>;
    // **`KT-448`** — mô hình General lập lịch được TCB `ObjId ≤ 1.024` (`next` = 1.025 ô), đúng
    // biên bảng object General; `Machine<UntypedStore>` vẫn trong `GENERAL_MODEL_BUDGET` (M3').
    const SCHED_NEXT: usize = GENERAL_MAX_OBJECTS + 1;
    type HartState = PerHartState<{ GENERAL_MAX_OBJECTS + 1 }>;
    type Harts = Table<PerHartState<{ GENERAL_MAX_OBJECTS + 1 }>, GENERAL_MAX_HARTS>;

    const REGIONS_EMPTY: Self::Regions = Table::new([Region::EMPTY; GENERAL_MAX_UNTYPEDS]);
    const OBJECTS_EMPTY: Self::Objects = Table::new([Meta::EMPTY; GENERAL_MAX_OBJECTS]);
    const CAPS_EMPTY: Self::Caps = Table::new([Cap::EMPTY; GENERAL_MAX_CAPS]);
    const VM_EMPTY: Self::Vm = CappedVm::EMPTY;
    const SLOTS_EMPTY: Self::Slots = SlotMem::EMPTY;
    const HARNESS_EMPTY: Self::Harness = Region::new(0, HARNESS_SLOT_WORDS * SLOT_BYTES);
    const TCBS_EMPTY: Self::Tcbs = Table::new([TcbData::EMPTY; GENERAL_MAX_TCBS]);
    const TCB_FREE_EMPTY: Self::TcbFree = Table::new([0; GENERAL_MAX_TCBS]);
    const SCS_EMPTY: Self::Scs = Table::new([ScData::EMPTY; GENERAL_MAX_SCHED_CONTEXTS]);
    const SC_FREE_EMPTY: Self::ScFree = Table::new([0; GENERAL_MAX_SCHED_CONTEXTS]);
    const ENDPOINTS_EMPTY: Self::Endpoints =
        CappedTable::full([EndpointData::EMPTY; GENERAL_MAX_ENDPOINTS]);
    const ENDPOINT_FREE_EMPTY: Self::EndpointFree = CappedTable::full([0; GENERAL_MAX_ENDPOINTS]);
    const REPLIES_EMPTY: Self::Replies = Table::new([ReplyData::EMPTY; GENERAL_MAX_REPLIES]);
    const REPLY_FREE_EMPTY: Self::ReplyFree = Table::new([0; GENERAL_MAX_REPLIES]);
    const NOTIFICATIONS_EMPTY: Self::Notifications = Table::new(
        [NotificationData {
            word: 0,
            badge: 0,
            waiter: None,
            bound_sc: None,
        }; GENERAL_MAX_NOTIFICATIONS],
    );
    const NOTIFICATION_FREE_EMPTY: Self::NotificationFree =
        Table::new([0; GENERAL_MAX_NOTIFICATIONS]);
    const IPC_MSGS_EMPTY: Self::IpcMsgs =
        Table::new([QueuedMsg::EMPTY; GENERAL_MAX_QUEUED_MESSAGES]);
    const IPC_MSG_FREE_EMPTY: Self::IpcMsgFree = Table::new([0; GENERAL_MAX_QUEUED_MESSAGES]);
    const ADDR_WORDS_EMPTY: Self::AddrWords = Table::new([AddrWord::EMPTY; GENERAL_MAX_ADDR_WORDS]);
    const WAIT_NODES_EMPTY: Self::WaitNodes = Table::new([WaitNode::EMPTY; GENERAL_MAX_WAIT_NODES]);
    const WAIT_FREE_EMPTY: Self::WaitFree = Table::new([0; GENERAL_MAX_WAIT_NODES]);
    const WAIT_BUCKETS_EMPTY: Self::WaitBuckets = Table::new([NODE_NONE; WAITADDR_BUCKETS]);
    const WAIT_BUCKETS_TAIL_EMPTY: Self::WaitBucketsTail =
        Table::new([NODE_NONE; WAITADDR_BUCKETS]);
    const HARTS_EMPTY: Self::Harts =
        Table::new([PerHartState::<{ GENERAL_MAX_OBJECTS + 1 }>::new(); GENERAL_MAX_HARTS]);

    /// **M3'** (`KT-475b`/`D2-329`) — thu cửa sổ Endpoint + free-list về **biên suy từ RAM**;
    /// `CappedTable::set_len` kẹp ở trần `GENERAL_MAX_ENDPOINTS` (không phình bảng).
    fn set_endpoint_cap(
        endpoints: &mut Self::Endpoints,
        free: &mut Self::EndpointFree,
        slots: usize,
    ) {
        endpoints.set_len(slots);
        free.set_len(slots);
    }
}

// **KT-410** — bằng chứng **0 B** của nhà cung cấp bảng General (const assert: chạy cả khi build
// bare-metal, không chỉ `cargo test`).
const _: () = assert!(
    core::mem::size_of::<UntypedStore>() == 0,
    "UntypedStore phải 0 B (ZST) — mô hình General không trả byte cho nhà cung cấp bảng"
);
// **KT-410** — bộ biên General phải **thật sự rộng hơn** Mission ở đúng hai bảng mà tiêu chí
// nghiệm thu đo (`≥ 512 TCB`, `≥ 1.024 Cap`); nếu ai hạ chúng xuống, cổng đỏ ngay tại biên dịch.
const _: () = assert!(
    GENERAL_MAX_TCBS >= 512,
    "KT-410: GENERAL_MAX_TCBS phải >= 512 (tiêu chí nghiệm thu)"
);
const _: () = assert!(
    GENERAL_MAX_CAPS >= 1024,
    "KT-410: GENERAL_MAX_CAPS phải >= 1024 (tiêu chí nghiệm thu)"
);
const _: () = assert!(
    GENERAL_MAX_OBJECTS > MAX_OBJECTS,
    "KT-410: bảng object General phải rộng hơn Mission"
);

// =============================================================================================
// **KT-410** — test host cho chế độ `ViFastOs-General` (`UntypedStore`) + bằng chứng hai mô
// hình của `B2` (`D2-259` mục 5). Khai **trong** `store.rs` (không phải `lib.rs`) để
// `check-api-boundary.py` (KT-241) vẫn chạy được trên worktree bẩn — nó chỉ chèn probe vào
// `lib.rs` và fail-closed nếu tệp đó đã bẩn.
// =============================================================================================
#[cfg(test)]
mod kt410_tests {
    extern crate std;

    use core::mem::size_of;

    use crate::error::{KError, ObjType, SlotRef};
    use crate::machine::{Machine, MAX_TCBS};
    use crate::observer::{NoopObserver, TestObserver};
    use crate::store::{StaticStore, UntypedStore};

    /// Mô hình **sản phẩm** (`Mission`): bảng tĩnh `.bss`, biên `MAX_*`.
    type Mission = Machine<StaticStore, TestObserver>;
    /// Mô hình **General**: bảng rộng hơn (`GENERAL_*`), cùng mã lõi.
    type General = Machine<UntypedStore, NoopObserver>;

    /// Dựng cảnh tối thiểu cho một mô hình: 1 Untyped 16 MiB + 1 CNode **1.022** slot (harness —
    /// `HARNESS_SLOT_WORDS = 1024` word, `cnode_bytes(1022) = 64 + 1022×48 = 49.120 ≤ 49.152`), cap
    /// Untyped đặt ở slot 0. Trả `(machine, cnode, untyped)`.
    ///
    /// 16 MiB đủ cho **512** TCB (512 × `size_of::<TcbData>()` = 512 × 824 = 421.888 B) + căn lề.
    fn rig<S: crate::store::KernelStore, O: crate::observer::CoreObserver>(
    ) -> (Machine<S, O>, u32, u32) {
        let mut m = Machine::<S, O>::with_observer(1);
        let u = m.add_untyped(0x8000_0000, 16 << 20);
        let c = m.add_cnode(1022);
        let u_cap = m.root_cap(u);
        m.put_cap(c, 0, u_cap).expect("cap Untyped vào slot 0");
        (m, c, u)
    }

    /// Đếm **object TCB còn sống** bằng API công khai (không thêm accessor vào sản phẩm).
    fn dem_tcb<S: crate::store::KernelStore, O: crate::observer::CoreObserver>(
        m: &Machine<S, O>,
    ) -> usize {
        (1..=m.object_count() as u32)
            .filter(|&id| m.object_alive(id) && m.object_type(id) == Some(ObjType::Tcb))
            .count()
    }

    /// **Ca 1** — `UntypedStore` là ZST + cài `KernelStore`; `Machine<UntypedStore, _>` dựng được
    /// bằng **đúng** đường `with_observer` mà `StaticStore` dùng (không constructor mới).
    #[test]
    fn kt410_untyped_store_la_mot_kernel_store() {
        assert_eq!(
        size_of::<UntypedStore>(),
        0,
        "UntypedStore phải là ZST như StaticStore (S là bộ chọn bảng ở mức kiểu, Machine không giữ S)"
    );
        let m = General::with_observer(1);
        assert_eq!(m.n_harts(), 1, "dựng được 1 hart");
        assert_eq!(m.total_used(), 0, "mô hình rỗng: watermark 0");
        // Cùng mã lõi: `Machine<StaticStore>` vẫn dựng được y nguyên.
        let s = Mission::with_observer(1);
        assert_eq!(s.n_harts(), 1);
        assert_eq!(s.total_used(), 0);
    }

    /// **Ca 2** — `StaticStore` **chặn** TCB thứ **65**: `MAX_TCBS = 64`, TCB 65 trả
    /// `NotEnoughMemory` và **không** đốt byte/cap/object (nguyên tử).
    #[test]
    fn kt410_static_store_chan_tcb_thu_65() {
        let (mut m, c, u) = rig::<StaticStore, TestObserver>();
        for i in 0..MAX_TCBS {
            m.retype(SlotRef::new(c, 0), ObjType::Tcb, 0, 0)
                .unwrap_or_else(|e| panic!("TCB thứ {i} phải cấp được: {e:?}"));
        }
        assert_eq!(dem_tcb(&m), MAX_TCBS, "đã cấp đúng MAX_TCBS = {MAX_TCBS}");
        // Mốc so sánh **ngay trước** lần Retype thứ 65 (sau 64 TCB đã tiêu 64 × 512 = 32.768 B).
        let before_used = m.total_used();
        let before_caps = m.cap_count();
        let before_objects = m.object_count();
        let err = m
            .retype(SlotRef::new(c, 0), ObjType::Tcb, 0, 0)
            .expect_err("TCB thứ 65 phải bị CHẶN");
        assert_eq!(
            err,
            KError::NotEnoughMemory,
            "mã lỗi phải là NotEnoughMemory (hết bảng TCB tĩnh)"
        );
        assert_eq!(dem_tcb(&m), MAX_TCBS, "không tăng bảng TCB sau lỗi");
        assert_eq!(m.total_used(), before_used, "lỗi nguyên tử: không đốt byte");
        assert_eq!(m.cap_count(), before_caps, "lỗi nguyên tử: không đốt cap");
        assert_eq!(
            m.object_count(),
            before_objects,
            "lỗi nguyên tử: không đốt object"
        );
        m.check_bytes(u).expect("bất biến byte của Untyped");
    }

    /// **Ca 3** — **cùng mã lõi**, `UntypedStore` tạo **512 TCB** + **1.024 Cap** rồi `Revoke`
    /// Untyped ⇒ finalise sạch, watermark về **0**.
    ///
    /// Bố cục cap (1.024 cap sống):
    /// - 1 cap gốc CNode + 1 cap gốc Untyped = 2;
    /// - 512 cap TCB do `retype` sinh (đặt vào slot 1..=512);
    /// - 510 cap `copy` từ 510 cap TCB đầu (slot 513..=1.022).
    ///
    /// Chạy trong luồng **stack 32 MiB** vì `Machine<UntypedStore>` ≈ 0,6 MiB (bảng General rộng).
    #[test]
    fn kt410_untyped_store_tao_512_tcb_1024_cap_va_revoke_sach() {
        std::thread::Builder::new()
            .stack_size(32 << 20)
            .spawn(|| {
                const N_TCB: usize = 512;
                // 1.022 slot harness: slot 0 = cap Untyped, slot 1..=512 = 512 cap TCB,
                // slot 513..=1.021 = 509 cap `copy` ⇒ 1 + 512 + 509 = **1.022** cap; thêm **2** cap
                // gốc từ 2 Notification harness ⇒ **1.024** cap sống (đúng tiêu chí).
                const N_COPY: usize = 509;
                let (mut m, c, u) = rig::<UntypedStore, NoopObserver>();
                // 512 TCB từ cap Untyped ở slot 0 — cap mới **chưa** vào slot.
                for i in 0..N_TCB {
                    let cap = m
                        .retype(SlotRef::new(c, 0), ObjType::Tcb, 0, 0)
                        .unwrap_or_else(|e| panic!("TCB thứ {i} phải cấp được: {e:?}"));
                    m.put_cap(c, 1 + i, cap)
                        .unwrap_or_else(|e| panic!("đặt cap TCB {i} vào slot: {e:?}"));
                }
                assert!(
                    dem_tcb(&m) >= 512,
                    "UntypedStore phải tạo ≥ 512 TCB, đo được {}",
                    dem_tcb(&m)
                );
                // 510 cap `copy` ⇒ tổng cap sống = 2 + 512 + 510 = 1.024.
                for i in 0..N_COPY {
                    m.copy(SlotRef::new(c, 1 + i), SlotRef::new(c, 513 + i))
                        .unwrap_or_else(|e| panic!("copy cap {i}: {e:?}"));
                }
                // 2 cap gốc còn lại (harness Notification) ⇒ tổng **1.024** cap sống.
                for _ in 0..2 {
                    let n = m.add_kernel_object(ObjType::Notification);
                    let _ = m.root_cap(n);
                }
                assert!(
                    m.live_cap_count() >= 1024,
                    "UntypedStore phải giữ ≥ 1.024 Cap, đo được {}",
                    m.live_cap_count()
                );
                assert!(m.total_used() > 0, "đã cấp byte từ Untyped");
                m.check_bytes(u).expect("bất biến byte trước Revoke");
                m.check_caps().expect("bất biến cap trước Revoke");
                // Revoke cap Untyped ở slot 0 ⇒ finalise toàn bộ cây con (512 TCB + 510 cap copy).
                let n = m.revoke(c, Some(0)).expect("Revoke Untyped");
                assert!(n > 0, "Revoke phải gỡ cap con, đo được {n}");
                assert_eq!(dem_tcb(&m), 0, "mọi body TCB phải được finalise");
                assert_eq!(
                    m.total_used(),
                    0,
                    "watermark Untyped phải về 0 sau Revoke (không rò rỉ byte)"
                );
                m.check_bytes(u).expect("bất biến byte sau Revoke");
            })
            .expect("spawn luồng stack 32 MiB")
            .join()
            .expect("ca 3 không được panic");
    }

    /// **Ca 4** — pin hai mô hình: `Meta == 48 B`, `Machine<StaticStore>` ≤ 184.832 B (**không**
    /// nới), `Machine<UntypedStore>` **lớn hơn** (bảng General rộng hơn) ⇒ hai mô hình khác nhau
    /// thật.
    #[test]
    fn kt410_pin_hai_mo_hinh() {
        assert_eq!(size_of::<crate::machine::Meta>(), 48, "Meta phải 48 B");
        let mission = size_of::<Machine<StaticStore, NoopObserver>>();
        let general = size_of::<Machine<UntypedStore, NoopObserver>>();
        assert!(
            mission <= 184_832,
            "pin D2-84/KT-312: Machine<StaticStore> = {mission} > 184832"
        );
        assert!(
            general > mission,
            "bảng General phải rộng hơn Mission: general = {general}, mission = {mission}"
        );
        // **`KT-417f`** — in **cả** cỡ bảng VM của hai mô hình (bằng chứng cho pin M3; không
        // phải hằng chép tay: đo trực tiếp từ kiểu liên kết `S::Vm`).
        std::println!(
            "# kt410 pin: Meta=48 MachineMission={mission} MachineGeneral={general} \
         vm_mission={} vm_general={} tcbs={} caps={} objects={}",
            size_of::<<StaticStore as crate::store::KernelStore>::Vm>(),
            size_of::<<UntypedStore as crate::store::KernelStore>::Vm>(),
            crate::store::GENERAL_MAX_TCBS,
            crate::store::GENERAL_MAX_CAPS,
            crate::store::GENERAL_MAX_OBJECTS,
        );
        // **M3/M3'** — trần bảng VM (const assert ở cuối `store.rs` là chốt cứng; đây là ca đo
        // **thành số** cho journal: Mission ≤ 12.288 B, General ≤ 128 KiB).
        assert!(
            size_of::<<StaticStore as crate::store::KernelStore>::Vm>()
                <= crate::store::STATIC_VM_BUDGET,
            "M3: StaticStore::Vm vượt 12.288 B"
        );
        assert!(
            size_of::<<UntypedStore as crate::store::KernelStore>::Vm>()
                <= crate::store::GENERAL_VM_BUDGET,
            "M3': UntypedStore::Vm vượt 128 KiB (D2-329)"
        );
    }
}

// =============================================================================================
// **KT-410** — `SimHeapStore`: bảng **cấp phát động** cho mô hình sim (`B2`)
// =============================================================================================

/// **Nhà cung cấp bảng heap** — nửa **kiểu** của [`SimHeapStore`] (`KT-410`).
///
/// # Vì sao tách khỏi [`KernelStore`]
///
/// [`KernelStore`] là trait **đóng** và `vifast-core` giữ `#![forbid(unsafe_code)]`: bảng heap
/// phải là con trỏ thô (`Copy` + `Deref<Target = [T]>` trên vùng `alloc`), tức **`unsafe`** ⇒
/// không viết được trong crate này. Vì vậy:
///
/// - `vifast-core` khai **hợp đồng** [`HeapBacking`] (23 kiểu bảng + 23 hằng rỗng) và cài
///   `KernelStore` cho [`SimHeapStore<B>`] — **giữ seal**;
/// - crate **được phép `unsafe`** (`vifast-objmem`, D2-17) cài [`HeapBacking`] bằng bảng thật
///   trên `alloc` ([`vifast_objmem::HeapTable`]);
/// - `vifast-sim` (dev-dependency `vifast-core`) dùng `Machine<SimHeapStore<…>, TestObserver>`
///   để chạy **vi sai** trên **cùng mã lõi** với `Machine<StaticStore>`.
///
/// Nhờ vậy `B2` còn **đúng 2** mô hình: `vifast-sim` (oracle) + `vifast-core` (sản phẩm) — mô
/// hình thứ ba `vifast-model` đã gỡ, còn `SimHeapStore` chỉ là **một cách cấp bảng khác** của
/// cùng `vifast-core`.
pub trait HeapBacking: Copy + Debug + Sized + 'static {
    /// `regions` — arena Untyped.
    type Regions: Copy + Debug + Deref<Target = [Region]> + DerefMut;
    /// `objects` — `Meta` (48 B).
    type Objects: Copy + Debug + Deref<Target = [Meta]> + DerefMut;
    /// `caps`.
    type Caps: Copy + Debug + Deref<Target = [Cap]> + DerefMut;
    /// **`KT-417f`** — bảng VM (`VmTables<…>` + 4 bộ đếm); xem [`KernelStore::Vm`].
    /// **`KT-417h`** — kèm [`VmTableOps`] (`SimHeapStore` chuyển tiếp ràng buộc sang `B::Vm`).
    type Vm: Copy + Debug + Sized + 'static + VmTableOps;
    /// Cửa sổ byte slot CNode.
    type Slots: SlotWindow;
    /// Arena logic của CNode harness.
    type Harness: HarnessArena;
    /// `tcbs`.
    type Tcbs: Copy + Debug + Deref<Target = [TcbData]> + DerefMut;
    /// `tcb_free`.
    type TcbFree: Copy + Debug + Deref<Target = [u16]> + DerefMut;
    /// `scs`.
    type Scs: Copy + Debug + Deref<Target = [ScData]> + DerefMut;
    /// `sc_free`.
    type ScFree: Copy + Debug + Deref<Target = [u16]> + DerefMut;
    /// `endpoints`.
    type Endpoints: Copy + Debug + Deref<Target = [EndpointData]> + DerefMut;
    /// `endpoint_free`.
    type EndpointFree: Copy + Debug + Deref<Target = [u16]> + DerefMut;
    /// `replies`.
    type Replies: Copy + Debug + Deref<Target = [ReplyData]> + DerefMut;
    /// `reply_free`.
    type ReplyFree: Copy + Debug + Deref<Target = [u16]> + DerefMut;
    /// `notifications`.
    type Notifications: Copy + Debug + Deref<Target = [NotificationData]> + DerefMut;
    /// `notification_free`.
    type NotificationFree: Copy + Debug + Deref<Target = [u16]> + DerefMut;
    /// `ipc_msgs`.
    type IpcMsgs: Copy + Debug + Deref<Target = [QueuedMsg]> + DerefMut;
    /// `ipc_msg_free`.
    type IpcMsgFree: Copy + Debug + Deref<Target = [u16]> + DerefMut;
    /// `addr_words`.
    type AddrWords: Copy + Debug + Deref<Target = [AddrWord]> + DerefMut;
    /// `wait_nodes`.
    type WaitNodes: Copy + Debug + Deref<Target = [WaitNode]> + DerefMut;
    /// `wait_free`.
    type WaitFree: Copy + Debug + Deref<Target = [u16]> + DerefMut;
    /// `wait_buckets`.
    type WaitBuckets: Copy + Debug + Deref<Target = [u16]> + DerefMut;
    /// `wait_buckets_tail`.
    type WaitBucketsTail: Copy + Debug + Deref<Target = [u16]> + DerefMut;
    /// **`KT-448`** — số ô `HartSched::next` của backing (cùng nghĩa [`KernelStore::SCHED_NEXT`]).
    const SCHED_NEXT: usize;
    /// **`KT-448`** — phần tử bảng hart (cùng nghĩa [`KernelStore::HartState`]).
    type HartState: Copy + Debug + HartStateOps + Deref<Target = PerHartShared> + DerefMut;
    /// `harts`.
    type Harts: Copy + Debug + Deref<Target = [Self::HartState]> + DerefMut;

    /// Giá trị rỗng **const** của từng bảng (đường dựng `Machine::with_observer`).
    const REGIONS_EMPTY: Self::Regions;
    /// Xem [`Self::REGIONS_EMPTY`].
    const OBJECTS_EMPTY: Self::Objects;
    /// Xem [`Self::REGIONS_EMPTY`].
    const CAPS_EMPTY: Self::Caps;
    /// **`KT-417f`** — bảng VM rỗng; xem [`KernelStore::VM_EMPTY`].
    const VM_EMPTY: Self::Vm;
    /// Xem [`Self::REGIONS_EMPTY`].
    const SLOTS_EMPTY: Self::Slots;
    /// Xem [`Self::REGIONS_EMPTY`].
    const HARNESS_EMPTY: Self::Harness;
    /// Xem [`Self::REGIONS_EMPTY`].
    const TCBS_EMPTY: Self::Tcbs;
    /// Xem [`Self::REGIONS_EMPTY`].
    const TCB_FREE_EMPTY: Self::TcbFree;
    /// Xem [`Self::REGIONS_EMPTY`].
    const SCS_EMPTY: Self::Scs;
    /// Xem [`Self::REGIONS_EMPTY`].
    const SC_FREE_EMPTY: Self::ScFree;
    /// Xem [`Self::REGIONS_EMPTY`].
    const ENDPOINTS_EMPTY: Self::Endpoints;
    /// Xem [`Self::REGIONS_EMPTY`].
    const ENDPOINT_FREE_EMPTY: Self::EndpointFree;
    /// Xem [`Self::REGIONS_EMPTY`].
    const REPLIES_EMPTY: Self::Replies;
    /// Xem [`Self::REGIONS_EMPTY`].
    const REPLY_FREE_EMPTY: Self::ReplyFree;
    /// Xem [`Self::REGIONS_EMPTY`].
    const NOTIFICATIONS_EMPTY: Self::Notifications;
    /// Xem [`Self::REGIONS_EMPTY`].
    const NOTIFICATION_FREE_EMPTY: Self::NotificationFree;
    /// Xem [`Self::REGIONS_EMPTY`].
    const IPC_MSGS_EMPTY: Self::IpcMsgs;
    /// Xem [`Self::REGIONS_EMPTY`].
    const IPC_MSG_FREE_EMPTY: Self::IpcMsgFree;
    /// Xem [`Self::REGIONS_EMPTY`].
    const ADDR_WORDS_EMPTY: Self::AddrWords;
    /// Xem [`Self::REGIONS_EMPTY`].
    const WAIT_NODES_EMPTY: Self::WaitNodes;
    /// Xem [`Self::REGIONS_EMPTY`].
    const WAIT_FREE_EMPTY: Self::WaitFree;
    /// Xem [`Self::REGIONS_EMPTY`].
    const WAIT_BUCKETS_EMPTY: Self::WaitBuckets;
    /// Xem [`Self::REGIONS_EMPTY`].
    const WAIT_BUCKETS_TAIL_EMPTY: Self::WaitBucketsTail;
    /// Xem [`Self::REGIONS_EMPTY`].
    const HARTS_EMPTY: Self::Harts;
}

/// **`SimHeapStore`** — nhà cung cấp bảng **cấp phát động** cho mô hình sim (`KT-410`, `B2`).
///
/// ZST: `B` chỉ là **bộ chọn kiểu bảng** (cùng khuôn [`StaticStore`]/[`UntypedStore`]) — `Machine`
/// không giữ `S`. Bảng thật do `B` cài (xem [`HeapBacking`]); `vifast-objmem::HeapTable` là bản
/// cài tham chiếu (con trỏ thô trên `alloc`, `Copy`, `Deref` về `[T]`).
///
/// # Vì sao cần
///
/// `vifast-sim` là **oracle độc lập** nhưng phải chạy **cùng mã lõi** với sản phẩm để so vi sai
/// (`B2`). Bảng tĩnh `.bss` của [`StaticStore`] khoá cứng biên `MAX_*`; bảng heap cho phép sim
/// dựng **cùng** `Machine` với cỡ bảng tuỳ ý mà **không** thêm mô hình kernel thứ ba.
#[derive(Debug, Clone, Copy)]
pub struct SimHeapStore<B: HeapBacking>(core::marker::PhantomData<B>);

impl<B: HeapBacking> Default for SimHeapStore<B> {
    fn default() -> Self {
        Self::EMPTY
    }
}

impl<B: HeapBacking> SimHeapStore<B> {
    /// Giá trị duy nhất của nhà cung cấp bảng heap (ZST).
    pub const EMPTY: Self = Self(core::marker::PhantomData);
}

impl<B: HeapBacking> sealed::Sealed for SimHeapStore<B> {}

impl<B: HeapBacking> KernelStore for SimHeapStore<B> {
    type Regions = B::Regions;
    type Objects = B::Objects;
    type Caps = B::Caps;
    type Vm = B::Vm;
    type Slots = B::Slots;
    type Harness = B::Harness;
    type Tcbs = B::Tcbs;
    type TcbFree = B::TcbFree;
    type Scs = B::Scs;
    type ScFree = B::ScFree;
    type Endpoints = B::Endpoints;
    type EndpointFree = B::EndpointFree;
    type Replies = B::Replies;
    type ReplyFree = B::ReplyFree;
    type Notifications = B::Notifications;
    type NotificationFree = B::NotificationFree;
    type IpcMsgs = B::IpcMsgs;
    type IpcMsgFree = B::IpcMsgFree;
    type AddrWords = B::AddrWords;
    type WaitNodes = B::WaitNodes;
    type WaitFree = B::WaitFree;
    type WaitBuckets = B::WaitBuckets;
    type WaitBucketsTail = B::WaitBucketsTail;
    const SCHED_NEXT: usize = B::SCHED_NEXT;
    type HartState = B::HartState;
    type Harts = B::Harts;

    const REGIONS_EMPTY: Self::Regions = B::REGIONS_EMPTY;
    const OBJECTS_EMPTY: Self::Objects = B::OBJECTS_EMPTY;
    const CAPS_EMPTY: Self::Caps = B::CAPS_EMPTY;
    const VM_EMPTY: Self::Vm = B::VM_EMPTY;
    const SLOTS_EMPTY: Self::Slots = B::SLOTS_EMPTY;
    const HARNESS_EMPTY: Self::Harness = B::HARNESS_EMPTY;
    const TCBS_EMPTY: Self::Tcbs = B::TCBS_EMPTY;
    const TCB_FREE_EMPTY: Self::TcbFree = B::TCB_FREE_EMPTY;
    const SCS_EMPTY: Self::Scs = B::SCS_EMPTY;
    const SC_FREE_EMPTY: Self::ScFree = B::SC_FREE_EMPTY;
    const ENDPOINTS_EMPTY: Self::Endpoints = B::ENDPOINTS_EMPTY;
    const ENDPOINT_FREE_EMPTY: Self::EndpointFree = B::ENDPOINT_FREE_EMPTY;
    const REPLIES_EMPTY: Self::Replies = B::REPLIES_EMPTY;
    const REPLY_FREE_EMPTY: Self::ReplyFree = B::REPLY_FREE_EMPTY;
    const NOTIFICATIONS_EMPTY: Self::Notifications = B::NOTIFICATIONS_EMPTY;
    const NOTIFICATION_FREE_EMPTY: Self::NotificationFree = B::NOTIFICATION_FREE_EMPTY;
    const IPC_MSGS_EMPTY: Self::IpcMsgs = B::IPC_MSGS_EMPTY;
    const IPC_MSG_FREE_EMPTY: Self::IpcMsgFree = B::IPC_MSG_FREE_EMPTY;
    const ADDR_WORDS_EMPTY: Self::AddrWords = B::ADDR_WORDS_EMPTY;
    const WAIT_NODES_EMPTY: Self::WaitNodes = B::WAIT_NODES_EMPTY;
    const WAIT_FREE_EMPTY: Self::WaitFree = B::WAIT_FREE_EMPTY;
    const WAIT_BUCKETS_EMPTY: Self::WaitBuckets = B::WAIT_BUCKETS_EMPTY;
    const WAIT_BUCKETS_TAIL_EMPTY: Self::WaitBucketsTail = B::WAIT_BUCKETS_TAIL_EMPTY;
    const HARTS_EMPTY: Self::Harts = B::HARTS_EMPTY;
}

// =============================================================================================
// **KT-410** — vi sai `SimHeapStore` trên **cùng mã lõi** (`B2`)
// =============================================================================================

/// **KT-410** — backing **test** cho [`SimHeapStore`]: bảng `Table<T, N>` với bộ biên **General**.
///
/// Đây là bản cài **kiểm chứng hợp đồng** [`HeapBacking`]: nó chứng minh `Machine<SimHeapStore<B>>`
/// là một `KernelStore` **thật**, chạy **cùng** `Machine` code với `StaticStore`/`UntypedStore`.
/// Bản cài **heap thật** (`vifast_objmem::HeapTable`, con trỏ thô trên `alloc`) nằm ở
/// `vifast-objmem` — nó cần một đường dựng `Machine` nhận **bảng runtime** (xem ghi chú
/// "còn lại" trong `JOURNAL/kt410-general-store.md`), vì `Machine::with_observer` chỉ dựng được
/// từ `const *_EMPTY`.
#[cfg(test)]
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct TestHeapBacking;

#[cfg(test)]
impl HeapBacking for TestHeapBacking {
    type Regions = Table<Region, GENERAL_MAX_UNTYPEDS>;
    type Objects = Table<Meta, GENERAL_MAX_OBJECTS>;
    type Caps = Table<Cap, GENERAL_MAX_CAPS>;
    // **`KT-475b`** (M3') — bảng VM General có **biên mapping runtime** (`CappedVm`): trần vật lý
    // `4.096`, biên đang dùng suy từ RAM thật (`general_caps_for_ram`) rồi ghi bằng
    // `Machine::set_table_caps`.
    type Vm = CappedVm<
        GENERAL_MAX_MAPPINGS,
        GENERAL_MAX_FLUSHES,
        GENERAL_MAX_UNTYPEDS,
        GENERAL_MAX_OBJECTS,
    >;
    type Slots = SlotMem;
    type Harness = Region;
    type Tcbs = Table<TcbData, GENERAL_MAX_TCBS>;
    type TcbFree = Table<u16, GENERAL_MAX_TCBS>;
    type Scs = Table<ScData, GENERAL_MAX_SCHED_CONTEXTS>;
    type ScFree = Table<u16, GENERAL_MAX_SCHED_CONTEXTS>;
    // **`KT-475b`** (M3') — bảng Endpoint General có **cửa sổ runtime** (`CappedTable`): trần vật
    // lý `128`, biên đang dùng suy từ RAM thật; free-list dùng **cùng** biên.
    type Endpoints = CappedTable<EndpointData, GENERAL_MAX_ENDPOINTS>;
    type EndpointFree = CappedTable<u16, GENERAL_MAX_ENDPOINTS>;
    type Replies = Table<ReplyData, GENERAL_MAX_REPLIES>;
    type ReplyFree = Table<u16, GENERAL_MAX_REPLIES>;
    type Notifications = Table<NotificationData, GENERAL_MAX_NOTIFICATIONS>;
    type NotificationFree = Table<u16, GENERAL_MAX_NOTIFICATIONS>;
    type IpcMsgs = Table<QueuedMsg, GENERAL_MAX_QUEUED_MESSAGES>;
    type IpcMsgFree = Table<u16, GENERAL_MAX_QUEUED_MESSAGES>;
    type AddrWords = Table<AddrWord, GENERAL_MAX_ADDR_WORDS>;
    type WaitNodes = Table<WaitNode, GENERAL_MAX_WAIT_NODES>;
    type WaitFree = Table<u16, GENERAL_MAX_WAIT_NODES>;
    type WaitBuckets = Table<u16, WAITADDR_BUCKETS>;
    type WaitBucketsTail = Table<u16, WAITADDR_BUCKETS>;
    const SCHED_NEXT: usize = GENERAL_MAX_OBJECTS + 1;
    type HartState = PerHartState<{ GENERAL_MAX_OBJECTS + 1 }>;
    type Harts = Table<PerHartState<{ GENERAL_MAX_OBJECTS + 1 }>, GENERAL_MAX_HARTS>;

    const REGIONS_EMPTY: Self::Regions = Table::new([Region::EMPTY; GENERAL_MAX_UNTYPEDS]);
    const OBJECTS_EMPTY: Self::Objects = Table::new([Meta::EMPTY; GENERAL_MAX_OBJECTS]);
    const CAPS_EMPTY: Self::Caps = Table::new([Cap::EMPTY; GENERAL_MAX_CAPS]);
    const VM_EMPTY: Self::Vm = CappedVm::EMPTY;
    const SLOTS_EMPTY: Self::Slots = SlotMem::EMPTY;
    const HARNESS_EMPTY: Self::Harness = Region::new(0, HARNESS_SLOT_WORDS * SLOT_BYTES);
    const TCBS_EMPTY: Self::Tcbs = Table::new([TcbData::EMPTY; GENERAL_MAX_TCBS]);
    const TCB_FREE_EMPTY: Self::TcbFree = Table::new([0; GENERAL_MAX_TCBS]);
    const SCS_EMPTY: Self::Scs = Table::new([ScData::EMPTY; GENERAL_MAX_SCHED_CONTEXTS]);
    const SC_FREE_EMPTY: Self::ScFree = Table::new([0; GENERAL_MAX_SCHED_CONTEXTS]);
    const ENDPOINTS_EMPTY: Self::Endpoints =
        CappedTable::full([EndpointData::EMPTY; GENERAL_MAX_ENDPOINTS]);
    const ENDPOINT_FREE_EMPTY: Self::EndpointFree = CappedTable::full([0; GENERAL_MAX_ENDPOINTS]);
    const REPLIES_EMPTY: Self::Replies = Table::new([ReplyData::EMPTY; GENERAL_MAX_REPLIES]);
    const REPLY_FREE_EMPTY: Self::ReplyFree = Table::new([0; GENERAL_MAX_REPLIES]);
    const NOTIFICATIONS_EMPTY: Self::Notifications = Table::new(
        [NotificationData {
            word: 0,
            badge: 0,
            waiter: None,
            bound_sc: None,
        }; GENERAL_MAX_NOTIFICATIONS],
    );
    const NOTIFICATION_FREE_EMPTY: Self::NotificationFree =
        Table::new([0; GENERAL_MAX_NOTIFICATIONS]);
    const IPC_MSGS_EMPTY: Self::IpcMsgs =
        Table::new([QueuedMsg::EMPTY; GENERAL_MAX_QUEUED_MESSAGES]);
    const IPC_MSG_FREE_EMPTY: Self::IpcMsgFree = Table::new([0; GENERAL_MAX_QUEUED_MESSAGES]);
    const ADDR_WORDS_EMPTY: Self::AddrWords = Table::new([AddrWord::EMPTY; GENERAL_MAX_ADDR_WORDS]);
    const WAIT_NODES_EMPTY: Self::WaitNodes = Table::new([WaitNode::EMPTY; GENERAL_MAX_WAIT_NODES]);
    const WAIT_FREE_EMPTY: Self::WaitFree = Table::new([0; GENERAL_MAX_WAIT_NODES]);
    const WAIT_BUCKETS_EMPTY: Self::WaitBuckets = Table::new([NODE_NONE; WAITADDR_BUCKETS]);
    const WAIT_BUCKETS_TAIL_EMPTY: Self::WaitBucketsTail =
        Table::new([NODE_NONE; WAITADDR_BUCKETS]);
    const HARTS_EMPTY: Self::Harts =
        Table::new([PerHartState::<{ GENERAL_MAX_OBJECTS + 1 }>::new(); GENERAL_MAX_HARTS]);
}

// **`KT-448`** (`D2-314`) — test host: `HartSched<NEXT_LEN>` theo `KernelStore` (lập lịch TCB
// `ObjId > 256` trên `Machine<UntypedStore>`), fail-closed `u8` (`Meta.untyped` ≥ 256 ⇒
// `NotEnoughMemory`) và số đo hai mô hình (`181.424 B` / ≤ `GENERAL_MODEL_BUDGET`). Khai **trong** `store.rs`
// (không phải `lib.rs`) để `check-api-boundary.py` (KT-241) vẫn chạy được trên worktree bẩn — nó
// chèn probe vào `lib.rs` và fail-closed nếu tệp đó đã bẩn (cùng lý do `kt410_tests` ở trên).
#[cfg(test)]
#[path = "kt448_tests.rs"]
mod kt448_tests;

#[cfg(test)]
mod kt410_heap_tests {
    extern crate std;

    use super::*;
    use crate::error::{KError, ObjType, SlotRef};
    use crate::machine::Machine;
    use crate::observer::TestObserver;

    /// Mô hình **heap** (backing test) — cùng mã lõi, bảng do `TestHeapBacking` cấp.
    type HeapMachine = Machine<SimHeapStore<TestHeapBacking>, TestObserver>;

    /// Kết quả **quan sát được** của một kịch bản — dùng để so vi sai hai mô hình.
    #[derive(Debug, PartialEq, Eq)]
    struct Observed {
        ids: std::vec::Vec<u32>,
        errors: std::vec::Vec<&'static str>,
        total_used: usize,
        objects: usize,
        caps: usize,
        live_caps: usize,
    }

    /// Kịch bản **giống hệt** chạy trên cả hai mô hình: Untyped + CNode + 8 TCB + 8 SC +
    /// `SchedControl.Configure` + `Tcb.Configure` + `Start` + `Delete` + `Revoke`.
    fn scenario<S: KernelStore>(m: &mut Machine<S, TestObserver>) -> Observed {
        let mut ids = std::vec::Vec::new();
        let mut errors = std::vec::Vec::new();
        let u = m.add_untyped(0x8200_0000, 64 * 1024);
        ids.push(u);
        let c = m.add_cnode(32);
        ids.push(c);
        let self_cap = m.root_cap(c);
        m.put_cap(c, 0, self_cap).expect("self cap");
        let u_cap = m.root_cap(u);
        m.put_cap(c, 1, u_cap).expect("cap untyped");
        let ctl = m
            .retype(SlotRef::new(c, 1), ObjType::SchedControl, 0, 0)
            .expect("SchedControl");
        m.put_cap(c, 7, ctl).expect("put ctl");
        for i in 0..8u32 {
            let tcb_cap = m
                .retype(SlotRef::new(c, 1), ObjType::Tcb, 0, 0)
                .expect("retype Tcb");
            ids.push(tcb_cap);
            let sc_cap = m
                .retype(SlotRef::new(c, 1), ObjType::SchedContext, 0, 0)
                .expect("retype SC");
            ids.push(sc_cap);
            let slot_tcb = 8 + (i as usize) * 2;
            m.put_cap(c, slot_tcb, tcb_cap).expect("put Tcb");
            m.put_cap(c, slot_tcb + 1, sc_cap).expect("put SC");
            let tcb = SlotRef::new(c, slot_tcb);
            let sc = SlotRef::new(c, slot_tcb + 1);
            m.sched_control_configure(SlotRef::new(c, 7), sc, 1_000, 10_000)
                .expect("SC budget");
            m.set_sched_params(tcb, Some(sc)).expect("sched params");
            m.tcb_configure(tcb, Some(SlotRef::new(c, 0)))
                .expect("cspace");
            let tcb_obj = m.cap_obj(tcb_cap).expect("tcb obj");
            m.start_tcb(tcb_obj).expect("Ready");
            // Lỗi **có kiểm soát**: cấp TCB từ cap TCB (sai loại) ⇒ cùng mã lỗi ở hai mô hình.
            match m.retype(tcb, ObjType::Tcb, 0, 0) {
                Ok(_) => errors.push("ok"),
                Err(KError::WrongObjectType) => errors.push("WrongObjectType"),
                Err(_) => errors.push("khac"),
            }
        }
        // Destroy: xoá cap TCB/SC rồi Revoke Untyped ⇒ watermark 0.
        for i in 0..8usize {
            let slot_tcb = 8 + i * 2;
            m.delete(SlotRef::new(c, slot_tcb)).expect("delete Tcb");
            m.delete(SlotRef::new(c, slot_tcb + 1)).expect("delete SC");
        }
        m.revoke(c, Some(1)).expect("revoke untyped");
        Observed {
            ids,
            errors,
            total_used: m.total_used(),
            objects: m.object_count(),
            caps: m.cap_count(),
            live_caps: m.live_cap_count(),
        }
    }

    /// **Ca chính** — `Machine<SimHeapStore<TestHeapBacking>>` và `Machine<StaticStore>` cho
    /// **cùng** kết quả trên **cùng** kịch bản: cùng id, cùng mã lỗi, cùng watermark, cùng số
    /// object/cap. Đây là bằng chứng `SimHeapStore` là mô hình **thay thế được** của cùng mã lõi
    /// (`B2`: chỉ còn `vifast-core` + `vifast-sim`, không có mô hình kernel thứ ba).
    #[test]
    fn kt410_sim_heap_store_vi_sai_cung_ma_loi() {
        let mut mission = Machine::<StaticStore, TestObserver>::new();
        let mut heap = HeapMachine::with_observer(1);
        let a = scenario(&mut mission);
        let b = scenario(&mut heap);
        assert_eq!(a, b, "hai mô hình phải cho cùng kết quả trên cùng kịch bản");
        assert_eq!(a.total_used, 0, "Revoke phải trả watermark về 0");
        assert_eq!(a.live_caps, 2, "chỉ còn cap CNode + cap Untyped gốc");
        assert!(
            a.errors.iter().all(|e| *e == "WrongObjectType"),
            "mọi lần retype sai loại phải cùng mã lỗi: {:?}",
            a.errors
        );
        std::println!(
            "# kt410 heap vi sai: ids={} errors={} total_used={} objects={} caps={} live={}",
            a.ids.len(),
            a.errors.len(),
            a.total_used,
            a.objects,
            a.caps,
            a.live_caps,
        );
    }

    /// **Ca phụ** — `SimHeapStore` là ZST và **khác kiểu** với `StaticStore`/`UntypedStore`
    /// (ba nhà cung cấp bảng, **một** mã lõi).
    #[test]
    fn kt410_sim_heap_store_la_zst_va_khac_kieu() {
        assert_eq!(core::mem::size_of::<SimHeapStore<TestHeapBacking>>(), 0);
        assert_eq!(core::mem::size_of::<StaticStore>(), 0);
        assert_eq!(core::mem::size_of::<UntypedStore>(), 0);
        let m = HeapMachine::with_observer(1);
        assert_eq!(m.n_harts(), 1);
        assert_eq!(m.total_used(), 0);
    }
}

// =============================================================================================
// **KT-417f** — M3 (review W8a): bằng chứng **máy** cho bảng VM nằm trong `KernelStore`
// =============================================================================================
//
// Review W8a (`JOURNAL/kt417e-*`, `D2-264` mục 3) đòi `KT-417f` **đóng M3** bằng `const` assert
// — chạy **cả** khi build ảnh bare-metal, không chỉ `cargo test`, nên bảng VM không thể "trôi"
// cỡ mà không đỏ cổng biên dịch. Ba điều kiện:
//
// 1. `VmObjMeta == 20 B` (A3 — bảng metadata VM riêng hẹp, `KT-417e`), `[VmObjMeta; 256]` =
//    5.120 B ⇒ cấm quay lại A1 (96 phần tử) hay nhân bản 6 trường của `Meta` (48 B);
// 2. `StaticStore::Vm` ≤ **12.288 B** — đúng phần thu hồi từ `KT-417b` (`Cap` 56→32 B:
//    24 B × 512 cap), nên bảng VM **vừa trọn** trong 12 KiB đã trả lại (`D2-262` Q2(c));
// 3. `UntypedStore::Vm` ≤ **128 KiB** (M3') — mô hình General **không** nằm trong ảnh (`.data+.bss`
//    ≤ `KERNEL_STATIC_BUDGET` 262.144 B), nó được cắt từ RAM usable (`untyped_store.rs`) nên
//    trần tương ứng là phong bì của **chính mô hình** đó. Trước `KT-417f` **không** có hằng trần
//    nào cho General (đã rà `store.rs`/`untyped_store.rs`), vì vậy trần được **chốt tường minh**
//    ở đây từ phép đo thật (xem số in trong test `kt410_pin_hai_mo_hinh`).
/// Trần byte bảng VM của mô hình **Mission** (`M3`, `KT-417f`): 12.288 B = 24 B × 512 cap — đúng
/// phần `KT-417b` thu hồi từ `Cap` 56→32 B.
pub const STATIC_VM_BUDGET: usize = 12_288;
/// **M3'** — trần byte bảng VM của mô hình **General** (`KT-475b`/`D2-329`): **128 KiB**. Suy từ
/// trần vật lý `MAP` 4.096 (`GENERAL_MAX_MAPPINGS`): `NT` 1.024 × 20 B + `MAP` 4.096 × 24 B +
/// `FLUSH` 32 × 16 B + `UNT` 16 × `Untyped` + 4 bộ đếm 8 B ≈ 118,2 KiB ⇒ làm tròn lên 128 KiB
/// (headroom ≈ 9,8 KiB). **M3 cũ** (32 KiB, `KT-417f`) chỉ còn đúng cho biên 256 mapping; thay
/// bằng M3' là **quyết định `D2-329`**, kèm đo lại ở `cargo test` + `-m 128/256/512M`.
pub const GENERAL_VM_BUDGET: usize = 128 * 1024;
/// **Phong bì RAM** của mô hình General (`KT-687`): **913.408 B** (`0xDF000`) — cửa sổ NOLOAD
/// 2 MiB sau ảnh trừ **đúng** các vùng cố định mà `general_machine_range()` (mmu.rs) cộng vào
/// trước `Machine`. Công thức (mỗi hạng tử là hằng **có tên** ở tệp ghi kèm, không phải số chọn tay):
///
/// ```text
/// 2 MiB           cửa sổ NOLOAD kế image = [__stack_guard_start, +`LARGE_2M`)
///                 (`LARGE_2M = 1 << 21`, mmu.rs; `guard_start` = image + 2 MiB, kiểm ở `mmu::init`)
/// − 0xE8000       `HART_AREA_BYTES` (vifast-plat-common/src/smp.rs) — 8 × `HART_STRIDE`
///                 0x1D000: guard 4 KiB + stack 64 KiB + trap stack 16 KiB + syscall stack 32 KiB
/// − 64 KiB        `ARENA_BYTES` (mmu.rs) — arena bảng trang sau `__kernel_end`
/// − 96 KiB        `OBJ_ARENA_BYTES` (obj.rs) — arena object layer (`U0`), `obj::arena_base()`
/// − 4 KiB         `OBJ_ARENA_GAP` (core_bridge.rs) — khe giữa object layer và core arena
///                 (`U1` 4 KiB nằm trong khe: `obj.rs` `add_vm_untyped(base + OBJ_ARENA_BYTES, 4096, …)`)
/// − 64 KiB        `CORE_ARENA_BYTES` (core_bridge.rs) — arena nhãn Untyped boot của core
/// = 0xDF000 = 913.408 B   còn lại cho `Machine<UntypedStore>`; đáy đã căn trang nên
///                 `align_of::<Machine<…>>()` không thêm đệm
/// ```
///
/// Đây là **trần vật lý** chứ không phải ngân sách: `general_machine_range()` (chỉ ảnh
/// `profile-general`) trả `(base, base + CORE_STATIC_BYTES)` và trả `None` nếu vượt
/// `guard_start + LARGE_2M`; hằng khai **trong** `vifast-core` (crate không phụ thuộc nền tảng)
/// nên đây là bản **pin** của công thức bố cục linker, còn giá trị runtime vẫn do linker quyết.
/// `GENERAL_MODEL_BUDGET` (768 KiB) nằm dưới trần này 126.976 B = **124 KiB** headroom; test
/// `kt448` khoá số học + headroom ở `cargo test`, `const _` bên dưới khoá cả khi build ảnh.
pub const GENERAL_ENVELOPE_BYTES: usize = 913_408;
/// **M3'** — trần **tổng** mô hình General (`KT-475b`/`D2-329`): **768 KiB**. `Machine<UntypedStore>`
/// là mô hình **RAM** (`untyped_store.rs` cắt arena từ RAM usable; ảnh không mang nó) nên
/// `KERNEL_STATIC_BUDGET` (262.144 B, `.data+.bss` của ảnh) **không** áp dụng trực tiếp. Trần vật
/// lý là [`GENERAL_ENVELOPE_BYTES`] — cửa sổ NOLOAD 2 MiB trừ vùng per-hart, arena bảng trang,
/// arena object layer, khe 4 KiB và core-arena nhãn (công thức + nguồn từng hạng tử ở tài liệu
/// hằng đó). 768 KiB = 786.432 B ≤ trần; headroom `GENERAL_ENVELOPE_BYTES − GENERAL_MODEL_BUDGET`
/// = 126.976 B = **124 KiB**, không nới trần để cho xanh. Số **đo
/// thật** của mô hình in ở `# kt448`/`# general` và được pin trong `test/boot/product-general.sh`.
pub const GENERAL_MODEL_BUDGET: usize = 768 * 1024;

// (1) **A3** — bảng metadata VM riêng hẹp **20 B**; 256 object ⇒ 5.120 B.
const _: () = assert!(
    core::mem::size_of::<VmObjMeta>() == 20,
    "M3: VmObjMeta phải 20 B (A3, D2-264 mục 3) — cấm nhân bản 6 trường của Meta 48 B"
);
const _: () = assert!(
    core::mem::size_of::<VmObjMeta>() * 256 == 5_120,
    "M3: [VmObjMeta; 256] phải 5.120 B (A3, NT = MAX_OBJECTS = 256)"
);
// (2) **Mission** — bảng VM vừa trọn 12.288 B thu hồi từ `Cap` 32 B. Hai vế phải cùng đúng:
// kích thước **thật** của kiểu liên kết và biên `MAX_*` đã dùng để dựng nó.
const _: () = assert!(
    core::mem::size_of::<<StaticStore as KernelStore>::Vm>() <= STATIC_VM_BUDGET,
    "M3: StaticStore::Vm > 12.288 B — bảng VM không vừa phần thu hồi từ Cap (KT-417b)"
);
// (3) **General** — bảng VM + tổng mô hình trong phong bì đã chốt.
const _: () = assert!(
    core::mem::size_of::<<UntypedStore as KernelStore>::Vm>() <= GENERAL_VM_BUDGET,
    "M3': UntypedStore::Vm > 128 KiB — bảng VM General vượt trần đã chốt (D2-329)"
);
const _: () = assert!(
    core::mem::size_of::<crate::machine::Machine<UntypedStore, crate::observer::NoopObserver>>()
        <= GENERAL_MODEL_BUDGET,
    "M3': Machine<UntypedStore> > 768 KiB — mô hình General vượt phong bì RAM (D2-329)"
);
// (4) **Biên hằng** — `NT` là số **object** của từng mô hình (cấm 96 của `[limits.plat]` đã xoá),
// và bảng VM Mission lấy đúng hằng của động cơ (một nguồn). Nếu ai đổi `MAX_*`/`GENERAL_MAX_*`,
// bảng VM đổi cỡ ngay tại biên dịch.
const _: () = assert!(
    VM_MAX_MAPPINGS == 64 && VM_MAX_FLUSHES == 16 && VM_MAX_UNTYPEDS == 6,
    "M3: biên bảng VM Mission phải là 64/16/6 (KT-417f + KT-419b/D2-274: 4→6 cho W9)"
);
// (5) **`KT-687`** — phong bì + headroom của mô hình General khoá **tại biên dịch** (không chỉ
// `cargo test`, nên áp cả ảnh `profile-general`): headroom phải đúng 126.976 B = 124 KiB giữa
// ngân sách và trần vật lý. Đổi `GENERAL_MODEL_BUDGET`/`GENERAL_ENVELOPE_BYTES` mà không chứng
// minh lại bố cục linker ⇒ đỏ biên dịch, không âm thầm co lại.
const _: () = assert!(
    GENERAL_MODEL_BUDGET + 126_976 == GENERAL_ENVELOPE_BYTES,
    "M3': headroom General phải đúng 126.976 B = 124 KiB (GENERAL_ENVELOPE_BYTES, KT-687)"
);
// =============================================================================================
// **M3'** (`KT-475b`/`D2-329`) — biên bảng General **suy từ RAM khả dụng thật**
// =============================================================================================
//
// M3 cũ (`KT-417f`) khoá cứng `GENERAL_MAX_MAPPINGS == 256` / `GENERAL_MAX_ENDPOINTS == 16` và
// coi đó là biên **đang dùng**; vì vậy `-m 128/256/512M` không thể vượt `16/256` dù RAM còn
// trống. M3' **thay** bằng ba vế kiểm được **tại biên dịch**:
//
// 1. **Trần là vật lý, suy từ RAM lớn nhất của DoD** (`-m 512M`): `GENERAL_MAX_*` **phải bằng**
//    `general_caps_for_ram(512 MiB)` — đổi trần mà không đổi công thức RAM ⇒ đỏ biên dịch;
// 2. **Ba cấu hình DoD** (`128/256/512 MiB`) đều `>` biên M3 cũ (`MAX_ENDPOINTS`/`MIN_MAPPINGS`)
//    và **tăng nghiêm ngặt** theo RAM; cấu hình 512M chạm đúng trần ở (1);
// 3. **Phong bì** — `UntypedStore::Vm` ≤ `GENERAL_VM_BUDGET` và `Machine<UntypedStore>` ≤
//    `GENERAL_MODEL_BUDGET` **đã đo** (vế (3) ở trên); sàn `GENERAL_MIN_*` fail-open cho RAM nhỏ.
//
// Không vế nào là "nới ngưỡng để cho xanh": mọi số suy từ `GENERAL_*_RAM_BYTES` (công thức) hoặc
// từ linker layout (cửa sổ 2 MiB), và được **đo lại** bằng QEMU thật ở `-m 128/256/512M`.
const _: () = assert!(
    GENERAL_MAX_ENDPOINTS == (GENERAL_MODEL_MAX_RAM_BYTES / GENERAL_ENDPOINT_RAM_BYTES) as usize,
    "M3': trần endpoints phải bằng RAM lớn nhất DoD / 4 MiB (D2-329)"
);
const _: () = assert!(
    GENERAL_MAX_MAPPINGS == (GENERAL_MODEL_MAX_RAM_BYTES / GENERAL_MAPPING_RAM_BYTES) as usize,
    "M3': trần mappings phải bằng RAM lớn nhất DoD / 128 KiB (D2-329)"
);
const _: () = assert!(
    GENERAL_MIN_ENDPOINTS == MAX_ENDPOINTS && GENERAL_MIN_MAPPINGS == 256,
    "M3': sàn General phải đúng biên M3 cũ 16/256 (fail-open cho RAM nhỏ)"
);
const _: () = {
    let (e128, m128) = general_caps_for_ram(128 << 20);
    let (e256, m256) = general_caps_for_ram(256 << 20);
    let (e512, m512) = general_caps_for_ram(512 << 20);
    assert!(e128 > MAX_ENDPOINTS && m128 > GENERAL_MIN_MAPPINGS);
    assert!(e256 > e128 && m256 > m128);
    assert!(e512 > e256 && m512 > m256);
    assert!(e512 == GENERAL_MAX_ENDPOINTS && m512 == GENERAL_MAX_MAPPINGS);
    let (e0, m0) = general_caps_for_ram(1 << 20);
    assert!(e0 == GENERAL_MIN_ENDPOINTS && m0 == GENERAL_MIN_MAPPINGS);
};

/// **`KT-417f`** — `Debug` cho bảng VM: [`KernelStore::Vm`] bắt buộc `Copy + Debug` vì
/// [`crate::Machine`] `derive(Debug, Clone, Copy)` (một `Machine` giữ **một** `S::Vm`).
///
/// Impl đặt ở **đây** (không thêm `derive` vào `vm/objects.rs`) để giữ đúng ranh giới tệp
/// `KT-417f` (**0 chạm `vm/**`**, `QUEUE.md` dòng `KT-417f`). Chỉ in **hình dạng** bảng
/// (`CAP`/`FLUSH`/`UNT`/`NT`) — không lộ nội dung object, không phải API ABI.
impl<const MAP: usize, const FLUSH: usize, const UNT: usize, const NT: usize> Debug
    for VmTables<MAP, FLUSH, UNT, NT>
{
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("VmTables")
            .field("map", &MAP)
            .field("flush", &FLUSH)
            .field("unt", &UNT)
            .field("nt", &NT)
            .field("n_untypeds", &self.n_untypeds)
            .field("n_flushes", &self.n_flushes)
            .field("next_id", &self.next_id)
            .field("next_asid", &self.next_asid)
            .finish_non_exhaustive()
    }
}
