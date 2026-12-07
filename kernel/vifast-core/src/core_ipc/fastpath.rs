// SPDX-License-Identifier: Apache-2.0 OR MIT
//! `core_ipc/fastpath.rs` — **`KT-455`** (`F1`, `D2-318`/`D2-319`): **đường nhanh** cho hai
//! giao dịch nóng nhất của IPC, `Call` và `ReplyRecv`, với **0 đổi hành vi**.
//!
//! # Bộ đếm nằm ở `static`, không ở `Machine`
//!
//! `size_of::<Machine<StaticStore>>()` bị **pin** `181.424 B` (`D2-274`; trần `KT-312`
//! `184.832 B`, dư `3.408 B`) và `footprint.rs` chốt `PARTS = 32`/`scalars = 311`. Thêm một
//! trường đếm vào `Machine` sẽ đổi **cả hai** bản in đó (kể cả `padding`) ⇒ bộ đếm là
//! `static AtomicU32` toàn cục: **0 B** vào `Machine`, và đọc được với **mọi** `CoreObserver` —
//! kể cả `NoopObserver` của ảnh sản phẩm, nơi `CoreObserver` không giữ số (cùng khuôn
//! `invoke.rs:57/267`).
//!
//! # Cổng vào hẹp, và vì sao "0 đổi hành vi"
//!
//! Cổng ([`Machine::call_fastpath_gate`], [`Machine::reply_recv_fastpath_gate`]) chỉ **đọc**;
//! trượt ⇒ [`FASTPATH_FALLBACKS`] +1 và đơn vị gọi rơi **nguyên văn** về slowpath (0 dòng nào
//! của slowpath bị sửa). Trúng ⇒ thân nhanh chạy **đúng** dãy nguyên thuỷ của slowpath, chỉ bỏ
//! những việc chứng minh được là **rỗng** dưới điều kiện cổng:
//!
//! * `Call`: không xếp hàng (đã có waiter ⇒ không `Busy`, không cấp `ipc_msg`);
//!   `resolve_caps`/`prepare_caps` là no-op vì `n_caps == n_snaps == info.caps() == 0`; nhánh
//!   `kernel_no_reply` và nhánh `reply_obj == None ⇒ Cancelled` **không** tới được
//!   (`!no_reply` + `reply_cap == Some`).
//! * `ReplyRecv`: nửa `Reply` bỏ `resolve_caps`/`prepare_caps` (0 cap) như trên; nửa `Recv` bỏ
//!   phần *lấy message* vì `send.is_empty()` + `recv == None` ⇒ chỉ còn **đăng ký waiter**.
//!
//! Mọi thứ **có** đột biến đều giữ nguyên và **đúng thứ tự** slowpath: `admit_message`
//! (`ipc_sent`/`msg_id`), `Endpoint.last_mr`, gỡ waiter, `deliver_message`, `wake_from`,
//! `reply_set_caller` + `transition_tcb` + `donate_sc` (KT-21), `trace_push` của `Recv`
//! (KT-408 — ring luôn bật), `reset_ipc_error`, `last_fault = None`, và **hai** lần
//! `sched_after_op(true)` (giữ nguyên hành vi `preempt_every_step`).
//!
//! Tương đương được chứng minh bằng test: `kt455_tests::call_bang_slowpath` và
//! `kt455_tests::reply_recv_bang_slowpath` chạy **cùng** rig hai lượt (cổng bật / `FASTPATH_OFF`
//! chỉ có khi test) rồi so **toàn bộ** ảnh `Debug` của `Machine` (mọi bảng + sổ + observer).

#![forbid(unsafe_code)]

use core::sync::atomic::{AtomicU32, Ordering};

#[cfg(test)]
use core::sync::atomic::AtomicBool;

use crate::error::{KError, ObjId, ObjType, SlotRef};
use crate::ipc::Message;
use crate::machine::Machine;
use crate::observer::CoreObserver;
use crate::state_write::NonReadyTarget;
use crate::store::KernelStore;
use crate::tcb::TcbState;

/// Số MR tối đa của một message **nhanh** (`D2-319`): 4 ô = `x0..x3` của vùng nhận.
pub(crate) const FASTPATH_MAX_MR: u8 = 4;

/// Số `Call` đã đi **đường nhanh** (đếm được với mọi observer — xem đầu tệp).
pub(crate) static FASTPATH_CALL_HITS: AtomicU32 = AtomicU32::new(0);
/// Số `ReplyRecv` đã đi **đường nhanh**.
pub(crate) static FASTPATH_REPLY_RECV_HITS: AtomicU32 = AtomicU32::new(0);
/// Số lần cổng **trượt** (đơn vị gọi rơi nguyên văn về slowpath).
pub(crate) static FASTPATH_FALLBACKS: AtomicU32 = AtomicU32::new(0);

/// `(call, reply_recv, fallback)` — ảnh chụp bộ đếm fastpath (`KT-455`).
///
/// Dùng `Relaxed`: đây là **bộ đếm thống kê**, không phải đồng bộ; lệch một đơn vị giữa hai
/// hart là chấp nhận được (cùng quy ước `invoke::stats()`). **0 B** trong `Machine`.
pub fn ipc_fastpath_stats() -> (u32, u32, u32) {
    (
        FASTPATH_CALL_HITS.load(Ordering::Relaxed),
        FASTPATH_REPLY_RECV_HITS.load(Ordering::Relaxed),
        FASTPATH_FALLBACKS.load(Ordering::Relaxed),
    )
}

/// Công tắc **chỉ cho test** (`cargo test`): ép rơi về slowpath để so tương đương trạng thái.
///
/// Không tồn tại trong ảnh sản phẩm (`#[cfg(test)]`) ⇒ `fastpath_off()` là hằng `false` và
/// trình biên dịch xoá nhánh.
#[cfg(test)]
pub(crate) static FASTPATH_OFF: AtomicBool = AtomicBool::new(false);

/// Khoá nối tiếp các ca của `kt455_tests`: bộ đếm là `static` toàn cục, đọc/ghi từ nhiều ca
/// song song sẽ làm lệch khẳng định của nhau (bài học `KT-408` — `test_lock.rs`).
#[cfg(test)]
pub(crate) static FASTPATH_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
extern crate std;

/// Cổng có bị tắt bởi test không. Sản phẩm: hằng `false` (0 nhánh, 0 byte).
#[cfg(test)]
fn fastpath_off() -> bool {
    FASTPATH_OFF.load(Ordering::Relaxed)
}

#[cfg(not(test))]
fn fastpath_off() -> bool {
    false
}

/// Lý do một đơn vị **không** vào fastpath — chỉ để test/đối chiếu (không vào ảnh sản phẩm).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FastpathMiss {
    /// `FASTPATH_OFF` (chỉ tồn tại khi `cargo test`).
    Disabled,
    /// TCB / `server` không `Ready`/`Running`.
    NotRunnable,
    /// Endpoint/Reply không đọc được (body chết hoặc khác loại).
    ObjectMissing,
    /// Endpoint **không** có `Recv` waiter.
    NoWaiter,
    /// Waiter **không** cấp `Reply` cap hợp lệ (`None`, hoặc cap không phải `Reply`).
    NoReplyCap,
    /// Waiter chính là TCB đang `Call`.
    SelfWaiter,
    /// `MessageInfo.no_reply()` — `Call` = `Send`, không có nửa `Reply`.
    NoReply,
    /// Message mang **ảnh chụp** cap (`n_snaps != 0`).
    Snapshots,
    /// Message mang cap (`n_caps`/`info.caps() != 0`) — fastpath chỉ lo message **0 cap**.
    HasCaps,
    /// Nhiều hơn [`FASTPATH_MAX_MR`] MR.
    TooManyWords,
    /// `Reply.caller` đã bind người khác.
    ReplyBusy,
    /// `Reply.caller == None` (không có ai chờ reply).
    NoReplyCaller,
    /// `Reply.caller` chính là `server`.
    SelfCaller,
    /// Caller của `Reply` **không** ở `BlockedOnReply{reply}`.
    CallerNotBlocked,
    /// Hàng gửi Endpoint **không** rỗng (nửa `Recv` phải pop, không phải chỉ đăng ký).
    QueueNotEmpty,
    /// Endpoint đã có `Recv` waiter khác.
    RecvOccupied,
}

/// Kết quả cổng: vào nhanh, hay rơi về slowpath kèm lý do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FastpathGate {
    /// Đủ điều kiện — thân nhanh tương đương trạng thái slowpath.
    Fast,
    /// Thiếu điều kiện — `FASTPATH_FALLBACKS` +1 rồi chạy slowpath nguyên văn.
    Slow(FastpathMiss),
}

impl<S: KernelStore, O: CoreObserver> Machine<S, O> {
    /// TCB chạy được **ngay**? (điều kiện chung của cả hai cổng — như prelude slowpath).
    fn fastpath_runnable(&self, tcb: ObjId) -> bool {
        matches!(
            self.tcb_state(tcb),
            Ok(TcbState::Ready) | Ok(TcbState::Running { .. })
        )
    }

    /// **Cổng `Call`** — thuần (chỉ đọc), test được độc lập với thân nhanh.
    ///
    /// Điều kiện `D2-319`: `tcb` `Ready`/`Running`, `ep.recv == Some((waiter, Some(reply_cap)))`,
    /// `waiter != tcb`, `!msg.info.no_reply()`, `msg.n_snaps == 0`, `msg.info.length() <= 4`,
    /// `reply_obj.caller == None`; cộng **hai** điều kiện hẹp thêm để thân nhanh bỏ được
    /// `resolve_caps`: `msg.n_caps == 0` và `msg.info.caps() == 0`.
    pub(crate) fn call_fastpath_gate(
        &self,
        tcb: ObjId,
        ep_obj: ObjId,
        msg: &Message,
    ) -> FastpathGate {
        if fastpath_off() {
            return FastpathGate::Slow(FastpathMiss::Disabled);
        }
        if !self.fastpath_runnable(tcb) {
            return FastpathGate::Slow(FastpathMiss::NotRunnable);
        }
        let Ok(e) = self.endpoint_data(ep_obj) else {
            return FastpathGate::Slow(FastpathMiss::ObjectMissing);
        };
        let Some((waiter, reply_cap)) = e.recv else {
            return FastpathGate::Slow(FastpathMiss::NoWaiter);
        };
        let Some(reply_cap) = reply_cap else {
            return FastpathGate::Slow(FastpathMiss::NoReplyCap);
        };
        if waiter == tcb {
            return FastpathGate::Slow(FastpathMiss::SelfWaiter);
        }
        if msg.info.no_reply() {
            return FastpathGate::Slow(FastpathMiss::NoReply);
        }
        if msg.n_snaps != 0 {
            return FastpathGate::Slow(FastpathMiss::Snapshots);
        }
        if msg.n_caps != 0 || msg.info.caps() != 0 {
            return FastpathGate::Slow(FastpathMiss::HasCaps);
        }
        if msg.info.length() > FASTPATH_MAX_MR {
            return FastpathGate::Slow(FastpathMiss::TooManyWords);
        }
        let Ok(rep) = self.require_cap_type(reply_cap, ObjType::Reply) else {
            return FastpathGate::Slow(FastpathMiss::NoReplyCap);
        };
        match self.reply_caller(rep) {
            Ok(None) => FastpathGate::Fast,
            _ => FastpathGate::Slow(FastpathMiss::ReplyBusy),
        }
    }

    /// **Cổng `ReplyRecv`** — thuần (chỉ đọc).
    ///
    /// Điều kiện `D2-319`: `server` `Ready`/`Running`, `reply.caller == Some(caller)`,
    /// `caller != server`, `caller` đang `BlockedOnReply { reply }`, `msg.n_snaps == 0`,
    /// `msg.info.length() <= 4`, `ep.send.is_empty()`, `ep.recv == None`; cộng điều kiện hẹp
    /// `msg.n_caps == 0`/`msg.info.caps() == 0` như cổng `Call`.
    pub(crate) fn reply_recv_fastpath_gate(
        &self,
        server: ObjId,
        reply: ObjId,
        ep_obj: ObjId,
        msg: &Message,
    ) -> FastpathGate {
        if fastpath_off() {
            return FastpathGate::Slow(FastpathMiss::Disabled);
        }
        if !self.fastpath_runnable(server) {
            return FastpathGate::Slow(FastpathMiss::NotRunnable);
        }
        let Ok(rd) = self.reply_data(reply) else {
            return FastpathGate::Slow(FastpathMiss::ObjectMissing);
        };
        let Some(caller) = rd.caller else {
            return FastpathGate::Slow(FastpathMiss::NoReplyCaller);
        };
        if caller == server {
            return FastpathGate::Slow(FastpathMiss::SelfCaller);
        }
        match self.tcb_state(caller) {
            Ok(TcbState::BlockedOnReply { reply: r }) if r == reply => {}
            _ => return FastpathGate::Slow(FastpathMiss::CallerNotBlocked),
        }
        if msg.n_snaps != 0 {
            return FastpathGate::Slow(FastpathMiss::Snapshots);
        }
        if msg.n_caps != 0 || msg.info.caps() != 0 {
            return FastpathGate::Slow(FastpathMiss::HasCaps);
        }
        if msg.info.length() > FASTPATH_MAX_MR {
            return FastpathGate::Slow(FastpathMiss::TooManyWords);
        }
        let Ok(e) = self.endpoint_data(ep_obj) else {
            return FastpathGate::Slow(FastpathMiss::ObjectMissing);
        };
        if !e.send.is_empty() {
            return FastpathGate::Slow(FastpathMiss::QueueNotEmpty);
        }
        if e.recv.is_some() {
            return FastpathGate::Slow(FastpathMiss::RecvOccupied);
        }
        FastpathGate::Fast
    }

    /// Thân **nhanh `Call`** — chỉ gọi khi [`Self::call_fastpath_gate`] trả `Fast`.
    ///
    /// Dãy này **trùng** dãy slowpath (`core_ipc/send.rs::call_msg`) sau khi cổng đã loại các
    /// nhánh không tới được; xem đầu tệp để biết vì sao từng bước bỏ được là no-op.
    pub(crate) fn call_fastpath(
        &mut self,
        tcb: ObjId,
        ep_obj: ObjId,
        msg: Message,
    ) -> Result<(), KError> {
        FASTPATH_CALL_HITS.fetch_add(1, Ordering::Relaxed);
        // (1) Đọc lại đúng những gì cổng đã kiểm — giữa hai lần đọc **không** có đột biến nào.
        let (waiter, reply_cap) = self
            .endpoint_data(ep_obj)
            .expect("cổng Call: Endpoint còn sống")
            .recv
            .expect("cổng Call: có Recv waiter");
        let reply_cap = reply_cap.expect("cổng Call: waiter có Reply cap");
        let rep = self.require_cap_type(reply_cap, ObjType::Reply)?;
        // (2) `admit_message` + `last_mr` **không** được bỏ: chúng đột biến sổ (`ipc_sent`,
        //     `msg_id`) và `Endpoint.model.last_mr` ở **đúng** thời điểm slowpath làm.
        let mut msg = self.admit_message(msg)?;
        self.set_endpoint_last_mr(ep_obj, msg.mr[0])?;
        // (3) Gỡ waiter → giao message → đánh thức (thứ tự slowpath).
        let taken = self.endpoint_take_waiter(ep_obj)?;
        debug_assert_eq!(taken, Some(waiter), "cổng Call: waiter đổi giữa chừng");
        self.deliver_message(waiter, &mut msg, None)?;
        self.wake_from(waiter)?;
        // (4) Nửa `Reply`: bind caller → `BlockedOnReply` → donation (KT-21), như slowpath.
        self.reply_set_caller(rep, Some(tcb))?;
        self.transition_tcb(tcb, NonReadyTarget::BlockedOnReply { reply: rep })?;
        self.donate_sc(tcb, waiter)?;
        self.sched_after_op(true);
        Ok(())
    }

    /// Thân **nhanh `ReplyRecv`** — chỉ gọi khi [`Self::reply_recv_fastpath_gate`] trả `Fast`.
    pub(crate) fn reply_recv_fastpath(
        &mut self,
        server: ObjId,
        reply: ObjId,
        ep_obj: ObjId,
        msg: Message,
        recv_reply: Option<SlotRef>,
    ) -> Result<(), KError> {
        FASTPATH_REPLY_RECV_HITS.fetch_add(1, Ordering::Relaxed);
        let state = self.tcb_state(server)?;
        // (1) Nửa `Reply` = thân `reply_with` rút gọn: 0 cap ⇒ `resolve_caps`/`prepare_caps`
        //     rỗng; giữ nguyên `caller.take`, donation, `admit`, giao, `wake`, `yield`,
        //     `last_fault`, `sched_after_op`.
        let caller = self.reply_data_mut(reply)?.caller.take();
        if let Some(donor) = self.donation_donor_of(server) {
            if caller == Some(donor) {
                self.return_donation(server)?;
            }
        }
        let mut msg = self.admit_message(msg)?;
        match caller {
            Some(c) => self.deliver_message(c, &mut msg, None)?,
            None => self.ipc_dropped += 1,
        }
        if let Some(caller) = caller {
            self.wake_from(caller)?;
        }
        if matches!(state, TcbState::Running { .. }) {
            self.yield_to_ready(server)?;
        }
        self.tcb_data_mut(server)?.last_fault = None;
        self.sched_after_op(true);
        // (2) Nửa `Recv` = thân `recv` rút gọn cho hàng **rỗng** + chưa có waiter: `trace_push`
        //     (KT-408, ring luôn bật) → cửa cap của `recv_reply` → `reset_ipc_error` →
        //     đăng ký waiter + `BlockedOnRecv`.
        self.trace_push(crate::trace::TraceKind::Ipc, server, 0, 0);
        let reply_cap = match recv_reply {
            Some(r) => Some(self.cap_at(r.cnode, r.slot)?),
            None => None,
        };
        let recv_reply_obj = match reply_cap {
            Some(c) => Some(self.require_cap_type(c, ObjType::Reply)?),
            None => None,
        };
        self.reset_ipc_error(server)?;
        // Bất biến của cổng: nửa `Reply` **không** chạm hàng/waiter của Endpoint (0 cap ⇒ 0
        // `deliver_caps`; `wake_from` chỉ đổi trạng thái TCB) — nếu vỡ, cổng phải kiểm lại.
        debug_assert!(
            self.endpoint_data(ep_obj)
                .map(|e| e.send.is_empty() && e.recv.is_none())
                .unwrap_or(false),
            "ReplyRecv fastpath: hàng/waiter của Endpoint đổi trong nửa Reply"
        );
        self.endpoint_data_mut(ep_obj)?.recv = Some((server, reply_cap));
        self.transition_tcb(
            server,
            NonReadyTarget::BlockedOnRecv {
                ep: ep_obj,
                reply: recv_reply_obj,
            },
        )?;
        self.sched_after_op(true);
        Ok(())
    }

    /// Cổng + thân `Call` nhanh, **hoặc** `None` (đã đếm `FASTPATH_FALLBACKS`) để đơn vị gọi
    /// rơi nguyên văn về slowpath.
    pub(crate) fn try_call_fastpath(
        &mut self,
        tcb: ObjId,
        ep_obj: ObjId,
        msg: Message,
    ) -> Option<Result<(), KError>> {
        match self.call_fastpath_gate(tcb, ep_obj, &msg) {
            FastpathGate::Fast => Some(self.call_fastpath(tcb, ep_obj, msg)),
            FastpathGate::Slow(_) => {
                FASTPATH_FALLBACKS.fetch_add(1, Ordering::Relaxed);
                None
            }
        }
    }

    /// Cổng + thân `ReplyRecv` nhanh, **hoặc** `None` (đã đếm `FASTPATH_FALLBACKS`).
    pub(crate) fn try_reply_recv_fastpath(
        &mut self,
        server: ObjId,
        reply: ObjId,
        ep_obj: ObjId,
        msg: Message,
        recv_reply: Option<SlotRef>,
    ) -> Option<Result<(), KError>> {
        match self.reply_recv_fastpath_gate(server, reply, ep_obj, &msg) {
            FastpathGate::Fast => {
                Some(self.reply_recv_fastpath(server, reply, ep_obj, msg, recv_reply))
            }
            FastpathGate::Slow(_) => {
                FASTPATH_FALLBACKS.fetch_add(1, Ordering::Relaxed);
                None
            }
        }
    }
}
