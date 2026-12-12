// SPDX-License-Identifier: Apache-2.0 OR MIT
//! **`KT-726`** (`D2-362`) — nhánh invocation của **`PowerControl`** (object id 16) cho **đúng
//! hai** method đã cài trong `spec/abi.toml`:
//!
//! | Object (id `[object]`) | method | Tên | Trạng thái |
//! |---|---|---|---|
//! | `PowerControl` (16) | 3 | `SystemOff` | **cài** — tắt máy (nền tảng ghi `sifive,test` `0x5555`) |
//! | `PowerControl` (16) | 4 | `SystemReset` | **cài** — khởi động lại (nền tảng ghi `sifive,test` `0x7777`) |
//! | `PowerControl` (16) | 0/1/2 | `HartOffline`/`HartOnline`/`Suspend` | `unsupported` (P1) ⇒ `NotSupported` 18 |
//!
//! # Vì sao tách tệp riêng (và vì sao đường vào nằm ở `syscall.rs`)
//!
//! `invoke.rs` là bảng danh sách trắng của invocation **theo cặp `(ObjType, method)`** (đã có
//! ~15 nhánh, trần R1). `D2-362` giới hạn tập tệp được sửa (không có `invoke.rs`) ⇒ nhánh
//! `PowerControl` được **route từ [`crate::syscall::dispatch`]**: syscall 0 `Call` trên cap
//! **không phải** Endpoint mà `c.ty == ObjType::PowerControl` đi thẳng vào [`dispatch`] dưới đây
//! (`spec/abi.toml` `[syscall].0`: "Endpoint: IPC; object khác: invocation (method = label)").
//!
//! # Kiểm cap — fail-closed `NotSupported` 18 (**không** `Ok` giả, D2-53 Q11)
//!
//! Cap được gọi phải:
//!
//! 1. **còn sống** (`Cap.alive`), **đúng loại** `ObjType::PowerControl` (cap `PowerControl` **chỉ**
//!    kernel dựng qua `Machine::add_kernel_object` — KHÔNG `Untyped.Retype`, cùng khuôn
//!    `IrqControl` `D2-269` Q2, chống leo thang đặc quyền), và
//! 2. mang `RIGHT_WRITE` (thao tác **thay đổi trạng thái máy** — cùng luật `Frame.Map`/
//!    `Tcb.Suspend`/`IrqHandler.SetNotification`).
//!
//! Thiếu bất kỳ điều kiện nào ⇒ `NotSupported` **18** (fail-closed, **có đếm** — không im lặng).
//! Method **chưa cài** (0/1/2) cũng ⇒ 18; method ngoài bảng ⇒ 18. Mã lỗi **đã có** trong
//! `errors` của `spec/abi.toml` — không thêm mã mới (D2-362).
//!
//! # Biên giới D2-83
//!
//! Core **không** chạm MMIO/CSR (không đọc `sifive,test`, không `ecall` SBI). Nó chỉ quyết định
//! **được phép** rồi giao việc cho hook nền tảng [`SyscallEnv::power`]; nền tảng
//! (`kernel/vifast-plat-riscv64/src/syscall_env.rs`) mới là nơi ghi thiết bị / gọi SBI SRST.
//! Nền tảng **không** có hook (mặc định của trait) ⇒ `NotSupported` 18 — đúng ca âm
//! "image không shell/cap": không PANIC, không treo.

use core::sync::atomic::{AtomicU32, Ordering};

use vifast_abi::{POWERCONTROL_SYSTEMOFF, POWERCONTROL_SYSTEMRESET};

use crate::error::{KError, ObjId, ObjType, SlotRef};
use crate::ipc::MessageInfo;
use crate::machine::Machine;
use crate::spec::RIGHT_WRITE;
use crate::syscall::{PowerAction, SyscallEnv};

/// Số lần `PowerControl` bị từ chối **có tên** (cap sai/thiếu quyền/method chưa cài) — bằng
/// chứng cho ca âm, cùng khuôn `DENIED` của `invoke.rs`.
static POWER_DENIED: AtomicU32 = AtomicU32::new(0);

/// Số lần từ chối `PowerControl` kể từ lúc boot (0 ở ảnh không có ca âm).
pub fn denied_count() -> u32 {
    POWER_DENIED.load(Ordering::Relaxed)
}

/// `NotSupported` **18** — cap không hợp lệ/thiếu quyền/method chưa cài (fail-closed).
fn deny() -> u64 {
    POWER_DENIED.fetch_add(1, Ordering::Relaxed);
    KError::NotSupported.id() as u64
}

/// Method đã cài → [`PowerAction`]; `None` ⇔ method **chưa cài** (0/1/2 hoặc ngoài bảng).
fn action_of(method: u32) -> Option<PowerAction> {
    match method {
        POWERCONTROL_SYSTEMOFF => Some(PowerAction::Off),
        POWERCONTROL_SYSTEMRESET => Some(PowerAction::Reset),
        _ => None,
    }
}

/// `Call(cap PowerControl, MessageInfo{label = method, length = 0})` — trả `(error, value)`.
///
/// `Ok((0, 0))` chỉ xảy ra khi hook nền tảng **trả về** (thiết bị không tắt máy) — trên QEMU
/// `virt` hook không bao giờ trả về (ghi `sifive,test` là máy thoát/khởi động lại).
pub fn dispatch<S: crate::store::KernelStore, O: crate::observer::CoreObserver>(
    m: &mut Machine<S, O>,
    tcb: ObjId,
    slot: SlotRef,
    raw_info: u64,
    mrs: &[u64; 4],
    env: &mut impl SyscallEnv<S>,
) -> Result<(u64, u64), u64> {
    let info = MessageInfo::unpack(raw_info).map_err(|e| e.id() as u64)?;
    let method = info.label();
    // `D2-09` — trace **luôn bật**: một bản ghi cho mỗi invocation, kể cả lượt bị từ chối.
    m.trace_push(
        crate::trace::TraceKind::Syscall,
        tcb,
        method as u64,
        raw_info,
    );
    // Chuyển cap trong message qua invocation **chưa** cài (`spec/abi.toml` `[syscall].0`) ⇒ 18.
    if info.caps() != 0 {
        return Err(deny());
    }
    let len = usize::from(info.length());
    // Hai method đã cài **không** có tham số (`spec/abi.toml` `[object].PowerControl`): thừa
    // tham số ⇒ `InvalidArgument` 5 (mã có trong `errors`; không đoán ngữ nghĩa).
    if len > mrs.len() || len != 0 {
        return Err(KError::InvalidArgument.id() as u64);
    }
    let cap = m.cap_at(slot.cnode, slot.slot).map_err(|e| e.id() as u64)?;
    let c = m.cap_info(cap).map_err(|e| e.id() as u64)?;
    // Cap-check **fail-closed** (xem đầu tệp): sống + đúng loại + `RIGHT_WRITE`.
    if !c.alive || c.ty != ObjType::PowerControl || c.rights & RIGHT_WRITE == 0 {
        return Err(deny());
    }
    let Some(action) = action_of(method) else {
        // `HartOffline`(0)/`HartOnline`(1)/`Suspend`(2) vẫn `unsupported` (P1) + method lạ.
        return Err(deny());
    };
    match env.power(action) {
        Ok(()) => Ok((0, 0)),
        Err(code) => Err(code),
    }
}

#[cfg(test)]
#[path = "invoke_power_tests.rs"]
mod tests;
