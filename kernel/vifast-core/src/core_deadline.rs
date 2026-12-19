// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-857`** (`D2-389`, `DM-18b`) — **deadline per TCB** cho `RecvTimeout` (syscall 16) và
//! truy vấn `idle`/`wake` của nền tảng.
//!
//! # Mô hình
//!
//! - `TcbCore.deadline_ns: u64` là **deadline tuyệt đối** theo ns trên cùng đồng hồ đơn điệu với
//!   `ClockRead`/`SyscallEnv::now_ns`; `0` = không có deadline (vô hạn như `Recv`).
//! - `TcbCore.timed_out: bool` là kết quả `Timeout` 16 **chưa tiêu** ở đường resume
//!   ([`Machine::take_tcb_timeout`] — nền tảng đọc một lần rồi ghi `a0 = 16`, `a1..a6 = 0`).
//! - Deadline chỉ mang nghĩa khi TCB ở trạng thái chờ (`BlockedOnRecv`/`BlockedOnNotification`;
//!   `BlockedOnAddress` để dành `WaitTimeout` 17 chưa mở). Mọi đường **vào/rời** trạng thái chờ
//!   đi qua `state_write::write_state` và xoá deadline + `timed_out` cũ; `Exit`/`Suspend(Abort)`/
//!   `Dead` cũng vậy ⇒ không còn deadline mồ côi sau khi TCB chết/tắt.
//! - Message/Notification tới **trước** lượt quét hết hạn đi đường `deliver_*` + `wake_from`
//!   (chuyển khỏi trạng thái chờ ⇒ deadline bị xoá) nên **message thắng deadline**; hết hạn được
//!   xử lý sau đó không đụng TCB đã `Ready` và **không** tiêu message (message vào hàng vẫn còn).
//! - Không cấp phát/heap: quét `objects[0..n_objects]` (≤ 256) theo yêu cầu; O(1) theo bảng
//!   waiter nhờ `unlink_tcb_queues` (KT-470).

use crate::error::{KError, ObjId, ObjType};
use crate::machine::Machine;
use crate::observer::CoreObserver;
use crate::store::KernelStore;
use crate::tcb::TcbState;

impl<S: KernelStore, O: CoreObserver> Machine<S, O> {
    /// **KT-857** — deadline tuyệt đối (ns) của TCB; `0` = không có deadline. Dùng cho test/TAP
    /// và nền tảng chẩn đoán; không phải ABI.
    pub fn tcb_deadline_ns(&self, tcb: ObjId) -> Result<u64, KError> {
        Ok(self.tcb_data(tcb)?.deadline())
    }

    /// **KT-857** — tiêu cờ `timed_out` của TCB: `true` ⇔ TCB vừa hết hạn `RecvTimeout` và nền
    /// tảng phải trả `a0 = Timeout (16)`, `a1..a6 = 0` khi resume (xem `apply_ipc_return`).
    /// Chỉ tiêu **một lần**; message thắng deadline ⇒ cờ không bao giờ được đặt.
    pub fn take_tcb_timeout(&mut self, tcb: ObjId) -> Result<bool, KError> {
        let t = self.tcb_data_mut(tcb)?;
        let was = t.timed_out;
        t.timed_out = false;
        Ok(was)
    }

    /// **KT-857** — còn TCB `Ready`/`Running` không? Nền tảng dùng để quyết định `wfi`/`hlt`
    /// khi **không còn TCB chạy** (D2-389). Quét bảng object, 0 cấp phát.
    pub fn has_runnable_tcb(&self) -> bool {
        for i in 0..self.n_objects {
            let o = &self.objects[i];
            if !o.alive || o.ty != ObjType::Tcb {
                continue;
            }
            let tcb = (i as u32) + 1;
            if let Ok(t) = self.tcb_data(tcb) {
                if matches!(t.state, TcbState::Ready | TcbState::Running { .. }) {
                    return true;
                }
            }
        }
        false
    }

    /// **KT-857** — bitmask các hart đang có `MailboxMsg` chờ trong hộp thư core (`home != me`
    /// sau một `wake_from`). Nền tảng gửi IPI `Wake` đã có tới các hart này để đánh thức hart
    /// đang `wfi` (không mất wake; chuông tầng 1 coalesce theo kind).
    pub fn pending_mail_mask(&self) -> u64 {
        let mut mask = 0u64;
        for h in 0..self.n_harts {
            if !self.harts[h].mail.is_empty() {
                mask |= 1u64 << h;
            }
        }
        mask
    }

    /// **KT-857** — quét **mọi** TCB sống có `deadline_ns != 0` và `deadline_ns <= now_ns`:
    ///
    /// 1. gỡ waiter khỏi Endpoint/Notification/WaitAddr (`unlink_tcb_queues`, O(1));
    /// 2. `wake_from` ⇒ `Ready` (deadline bị `write_state` xoá);
    /// 3. đặt `timed_out = true` + `last_ipc_error = Some(Timeout)` để nền tảng trả `Timeout` 16
    ///    khi resume; **không** tiêu message nào (message gửi sau nằm lại hàng).
    ///
    /// Trả số TCB vừa hết hạn; `0` = không đổi gì. Được gọi mỗi tick timer 100 Hz (10 ms) của
    /// nền tảng với `now_ns` = đồng hồ đơn điệu ns (`D2-389`).
    pub fn expire_deadlines(&mut self, now_ns: u64) -> u32 {
        let mut expired = 0u32;
        for i in 0..self.n_objects {
            let (alive, ty) = {
                let o = &self.objects[i];
                (o.alive, o.ty)
            };
            if !alive || ty != ObjType::Tcb {
                continue;
            }
            let tcb = (i as u32) + 1;
            let (state, deadline) = match self.tcb_data(tcb) {
                Ok(t) => (t.state, t.deadline()),
                Err(_) => continue,
            };
            if deadline == 0 || deadline > now_ns {
                continue;
            }
            if !matches!(
                state,
                TcbState::BlockedOnRecv { .. }
                    | TcbState::BlockedOnNotification { .. }
                    | TcbState::BlockedOnAddress { .. }
            ) {
                // Bất biến: deadline chỉ sống ở trạng thái chờ. Lệch ⇒ dọn phòng thủ, **không**
                // đánh thức TCB đang chạy/ngủ ngoài ý muốn.
                if let Ok(t) = self.tcb_data_mut(tcb) {
                    t.clear_deadline();
                }
                continue;
            }
            // `unlink_tcb_queues` đọc trạng thái TCB nên phải chạy **trước** `wake_from`.
            let _ = self.unlink_tcb_queues(tcb);
            if self.wake_from(tcb).is_ok() {
                if let Ok(t) = self.tcb_data_mut(tcb) {
                    t.timed_out = true;
                    t.last_ipc_error = Some(KError::Timeout);
                }
                expired = expired.saturating_add(1);
            }
        }
        if expired > 0 {
            self.sched_after_op(true);
        }
        expired
    }
}
