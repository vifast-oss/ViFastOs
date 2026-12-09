// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`PerHartState`** — trạng thái **theo hart** tách khỏi sổ cái object (KT-405, D2-259 mục 6).
//!
//! Trước KT-405 bốn bảng `sched`/`published`/`mail`/`tlb_pending` nằm rời trong [`crate::Machine`]
//! — tức là **mọi** hart dùng chung một `IrqMcsLock<Machine>` (Big Kernel Lock) và không có
//! ranh giới dữ liệu nào để tách khoá theo hart. KT-405 gom chúng thành **một** khối
//! `[PerHartState; MAX_HARTS]`:
//!
//! | Trường | Vai trò | Ai ghi |
//! |---|---|---|
//! | `sched` | ready queue 256 mức + `current` của hart | hart đó (`dispatch`/`enqueue`/`remove`) |
//! | `published` | bản **công bố** cho hart khác **đọc** (thiết kế §4.16 luật 3) | hart đó |
//! | `mail` | hộp thư FIFO 8 message + nhật ký | mọi hart **post**, hart đích **rút** |
//! | `tlb_pending` | shootdown TLB đang chờ + tập hart phải ack | hart gọi + hart đích |
//!
//! Đây là **tiền đề dữ liệu** cho `KT-412`/`KT-413` (SMP 4 hart) và `KT-415` (đo tranh khoá):
//! khi mỗi hart sở hữu một `PerHartState`, khoá có thể hạ từ "toàn `Machine`" xuống "một hart"
//! mà **không** đổi ngữ nghĩa. KT-405 **chưa** đổi khoá (vẫn một `IrqMcsLock<Machine>` ở
//! `plat-*`) — chỉ tách **ranh giới dữ liệu** + accessor, đúng phạm vi "0 sửa API 3 arch".
//!
//! # Bất biến
//!
//! - `sched[h].current()` chỉ là TCB có `home == h` (KT-29).
//! - `published[h]` là **ảnh chụp** của `sched[h]` (`idle`/`cur_prio`), cập nhật ở
//!   [`crate::Machine::publish_hart`].
//! - `mail[h]` chỉ hart `h` rút (luật chống deadlock §4.10.3).
//! - `tlb_pending[h].active` ⇒ hart `h` còn phải `tlb_service` trước khi `dispatch`.
//!
//! # `KT-448` — `NEXT_LEN` theo `KernelStore` (`D2-314`)
//!
//! `HartSched` và `PerHartState` **tham số hoá** theo số ô của bảng `next` (`ObjId` lớn nhất + 1).
//! Kích thước **không** chọn bằng cờ toàn cục hay mô hình thứ hai — nó **đi qua** bảng hart của
//! `S`, tức [`crate::store::KernelStore::Harts`]:
//!
//! | Mô hình | `S::Harts` | `NEXT_LEN` | `size_of::<Machine>()` |
//! |---|---|---|---|
//! | `ViFastOs-Mission` ([`crate::store::StaticStore`]) | `Table<PerHartState<257>, 8>` | `MAX_OBJECTS + 1 = 257` | `181.424 B` (0 B tăng) |
//! | `ViFastOs-General` ([`crate::store::UntypedStore`]) | `Table<PerHartState<1025>, 8>` | `GENERAL_MAX_OBJECTS + 1 = 1.025` | ≤ `GENERAL_MODEL_BUDGET` (M3') |
//!
//! Vì `Machine<S>` giữ **kiểu liên kết** `S::Harts`, thân mã của `Machine` không nhìn thấy
//! `NEXT_LEN` (nó bị **opaque** sau `S::HartState`). Hai thứ cần thiết được đưa ra qua trait
//! [`HartStateOps`]: (a) `SCHED_NEXT` — biên `ObjId` để `sched_sync`/`check_sched` **fail-closed**
//! (không cắt bit, không panic); (b) các thao tác `sched_*` chuyển tiếp xuống
//! `HartSched<NEXT_LEN>` (cùng ngữ nghĩa, 0 đổi hành vi). Các trường **không** phụ thuộc
//! `NEXT_LEN` (`published`/`mail`/`tlb_pending`/`trace`) nằm trong [`PerHartShared`] và
//! `PerHartState` `Deref`/`DerefMut` về đó ⇒ mọi điểm truy cập cũ (`harts[h].mail`,
//! `harts[h].published`, …) **giữ nguyên văn**, không phải sửa một dòng.

use core::fmt::Debug;
use core::ops::{Deref, DerefMut};

use crate::error::{CheckFailure, ObjId};
use crate::machine::MAX_OBJECTS;
use crate::mailbox::HartMailbox;
use crate::sched::{HartSched, Published};
use crate::tlb::TlbPending;
use crate::trace::TraceRing;

/// Phần trường của một hart **không** phụ thuộc cỡ bảng `next` — `published`/`mail`/
/// `tlb_pending`/`trace` (**`KT-448`**).
///
/// Tách khỏi [`PerHartState`] để `Machine<S>` truy cập được các trường này qua
/// `Deref`/`DerefMut` dù `S::HartState` là kiểu **opaque**: chỉ `sched` mới phụ thuộc
/// `NEXT_LEN` (xem tài liệu module).
#[derive(Debug, Clone, Copy)]
pub struct PerHartShared {
    /// Trường **công bố** cho hart khác đọc (thiết kế §4.16 luật 3).
    pub(crate) published: Published,
    /// Hộp thư FIFO theo hart (KT-22).
    pub(crate) mail: HartMailbox,
    /// Shootdown TLB đang chờ của hart (KT-64).
    pub(crate) tlb_pending: TlbPending,
    /// **KT-408** — kênh ring trace 32 B của hart (`D2-09`, luôn bật). **ZST** ⇒ 0 B.
    pub(crate) trace: TraceRing,
}

impl PerHartShared {
    /// Trạng thái rỗng của phần dùng chung (hằng — `PerHartState::new`).
    pub const EMPTY: Self = Self {
        published: Published {
            idle: true,
            cur_prio: 0,
        },
        mail: HartMailbox::new(),
        tlb_pending: TlbPending::EMPTY,
        trace: TraceRing::new(),
    };
}

/// Trạng thái **một hart** — xem tài liệu module.
///
/// **`KT-448`** — `NEXT_LEN` = số ô `HartSched::next` của mô hình (`ObjId` lớn nhất + 1); mặc
/// định là biên Mission `MAX_OBJECTS + 1` (0 B tăng cho ảnh sản phẩm).
#[derive(Debug, Clone, Copy)]
pub struct PerHartState<const NEXT_LEN: usize = { MAX_OBJECTS + 1 }> {
    /// Ready queue 256 mức + TCB đang chạy của hart.
    pub(crate) sched: HartSched<NEXT_LEN>,
    /// Các trường **không** phụ thuộc `NEXT_LEN` (`Deref`/`DerefMut` về đây).
    pub(crate) shared: PerHartShared,
}

impl<const NEXT_LEN: usize> Deref for PerHartState<NEXT_LEN> {
    type Target = PerHartShared;

    fn deref(&self) -> &PerHartShared {
        &self.shared
    }
}

impl<const NEXT_LEN: usize> DerefMut for PerHartState<NEXT_LEN> {
    fn deref_mut(&mut self) -> &mut PerHartShared {
        &mut self.shared
    }
}

impl<const NEXT_LEN: usize> PerHartState<NEXT_LEN> {
    /// Trạng thái rỗng của một hart (hằng — dùng cho `Machine::with_harts`).
    pub const fn new() -> Self {
        Self {
            sched: HartSched::new(),
            shared: PerHartShared::EMPTY,
        }
    }

    /// Khởi tạo **tại chỗ** trên `.bss` đã zero (KT-61): chỉ đặt trường **khác 0**
    /// (`idle = true`, `mail` có `Option<MailboxMsg>` với `None != 0`).
    pub(crate) fn reset(&mut self) {
        // Giữ **nguyên văn** bốn bước của bản trước KT-448 (0 đổi hành vi): `sched` rỗng,
        // `published` về `idle`, `mail` dựng lại (`Option<MailboxMsg>` không có `None == 0`),
        // `tlb_pending` rỗng. `trace` là ZST — không có trạng thái để zero.
        self.sched.reset();
        self.shared.published = Published {
            idle: true,
            cur_prio: 0,
        };
        self.shared.mail.reset();
        self.shared.tlb_pending = TlbPending::EMPTY;
    }
}

impl<const NEXT_LEN: usize> Default for PerHartState<NEXT_LEN> {
    fn default() -> Self {
        Self::new()
    }
}

/// Thao tác trên trạng thái một hart — **cửa hẹp** để `Machine<S>` dùng `PerHartState<NEXT_LEN>`
/// mà không cần biết `NEXT_LEN` (**`KT-448`**).
///
/// # Vì sao cần trait
///
/// `Machine<S, O>` giữ `harts: S::Harts`; `S::HartState` là kiểu **liên kết** nên thân mã của
/// `Machine` **không** thấy `NEXT_LEN` (Rust không có "generic const expression" ổn định để viết
/// `PerHartState<{ S::SCHED_NEXT }>`). Trait này chuyển tiếp **đúng** các thao tác `HartSched`
/// cần dùng, cùng tên ngữ nghĩa, **0 đổi hành vi**; `SCHED_NEXT` cho biết biên `ObjId` để
/// `sched_sync`/`check_sched` fail-closed thay vì cắt bit.
///
/// Trường `published`/`mail`/`tlb_pending`/`trace` **không** cần trait: `PerHartState`
/// `Deref`/`DerefMut` về [`PerHartShared`] nên truy cập cũ chạy nguyên văn.
pub trait HartStateOps: Copy + Debug {
    /// Số ô bảng `next` của mô hình = `ObjId` lớn nhất + 1.
    const SCHED_NEXT: usize;

    /// Số TCB trong ready queue (không tính `current`).
    fn sched_len(&self) -> usize;
    /// Số TCB ở mức `prio`.
    fn sched_len_at(&self, prio: u8) -> usize;
    /// TCB có nằm trong ready queue của hart này không (**fail-closed** với `ObjId` ngoài miền).
    fn sched_contains(&self, tcb: ObjId) -> bool;
    /// TCB đang chạy của hart.
    fn sched_current(&self) -> Option<ObjId>;
    /// Hart rảnh (`current == None`).
    fn sched_idle(&self) -> bool;
    /// Mức ưu tiên của TCB đang chạy; `0` khi rảnh.
    fn sched_cur_prio(&self) -> u8;
    /// Mức cao nhất đang có TCB.
    fn sched_highest_priority(&self) -> Option<u8>;
    /// TCB **cuối hàng** mức `prio`.
    fn sched_last_at(&self, prio: u8) -> Option<ObjId>;
    /// `pick` có điều kiện (mức cao nhất trước, cùng mức FIFO).
    fn sched_pick_where<F: FnMut(ObjId) -> bool>(&self, ok: F) -> Option<ObjId>;
    /// Duyệt mọi TCB trong hàng (mức tăng dần rồi FIFO).
    fn sched_for_each_queued<F>(&self, f: F) -> Result<(), CheckFailure>
    where
        F: FnMut(u8, ObjId) -> Result<(), CheckFailure>;
    /// Kiểm phần nội tại của hart.
    fn sched_check_local(&self) -> Result<(), CheckFailure>;
    /// Đưa `tcb` vào **cuối** hàng mức `prio`.
    fn sched_enqueue(&mut self, tcb: ObjId, prio: u8);
    /// Gỡ `tcb` khỏi bucket `prio`.
    fn sched_remove_at(&mut self, tcb: ObjId, prio: u8) -> bool;
    /// Gỡ `tcb` khỏi **mọi** bucket.
    fn sched_remove_all(&mut self, tcb: ObjId) -> usize;
    /// Đặt TCB đang chạy.
    fn sched_set_current(&mut self, tcb: ObjId, prio: u8);
    /// Nhả TCB đang chạy (trả TCB cũ).
    fn sched_clear_current(&mut self) -> Option<ObjId>;
    /// Khởi tạo **tại chỗ** (`.bss` đã zero) — cùng ngữ nghĩa [`PerHartState::reset`].
    fn reset(&mut self);
}

impl<const NEXT_LEN: usize> HartStateOps for PerHartState<NEXT_LEN> {
    const SCHED_NEXT: usize = NEXT_LEN;

    fn sched_len(&self) -> usize {
        self.sched.len()
    }

    fn sched_len_at(&self, prio: u8) -> usize {
        self.sched.len_at(prio)
    }

    fn sched_contains(&self, tcb: ObjId) -> bool {
        self.sched.contains(tcb)
    }

    fn sched_current(&self) -> Option<ObjId> {
        self.sched.current()
    }

    fn sched_idle(&self) -> bool {
        self.sched.idle()
    }

    fn sched_cur_prio(&self) -> u8 {
        self.sched.cur_prio()
    }

    fn sched_highest_priority(&self) -> Option<u8> {
        self.sched.highest_priority()
    }

    fn sched_last_at(&self, prio: u8) -> Option<ObjId> {
        self.sched.last_at(prio)
    }

    fn sched_pick_where<F: FnMut(ObjId) -> bool>(&self, ok: F) -> Option<ObjId> {
        self.sched.pick_where(ok)
    }

    fn sched_for_each_queued<F>(&self, f: F) -> Result<(), CheckFailure>
    where
        F: FnMut(u8, ObjId) -> Result<(), CheckFailure>,
    {
        self.sched.for_each_queued(f)
    }

    fn sched_check_local(&self) -> Result<(), CheckFailure> {
        self.sched.check_local()
    }

    fn sched_enqueue(&mut self, tcb: ObjId, prio: u8) {
        self.sched.enqueue(tcb, prio)
    }

    fn sched_remove_at(&mut self, tcb: ObjId, prio: u8) -> bool {
        self.sched.remove_at(tcb, prio)
    }

    fn sched_remove_all(&mut self, tcb: ObjId) -> usize {
        self.sched.remove_all(tcb)
    }

    fn sched_set_current(&mut self, tcb: ObjId, prio: u8) {
        self.sched.set_current(tcb, prio)
    }

    fn sched_clear_current(&mut self) -> Option<ObjId> {
        self.sched.clear_current()
    }

    fn reset(&mut self) {
        PerHartState::reset(self)
    }
}
