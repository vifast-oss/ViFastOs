// SPDX-License-Identifier: Apache-2.0 OR MIT
//! **`KT-419`** (`D2-269`) — nhánh invocation của **hai object IRQ** trong
//! [`crate::invoke::dispatch`]: `IrqControl` (12) và `IrqHandler` (13).
//!
//! | Object | method | Tên | Trạng thái |
//! |---|---|---|---|
//! | `IrqControl` (12) | 0 | `GetLine` | **cài** — cấp `IrqHandler` vào slot trống đầu của CSpace caller |
//! | `IrqControl` (12) | 1 | `GetMsi` | **chưa** (`install_at = "KT-419c"`) ⇒ `NotSupported` 18 |
//! | `IrqHandler` (13) | 0 | `SetNotification` | **cài** — bind `Notification` + bật line phần cứng |
//! | `IrqHandler` (13) | 1 | `Ack` | **cài** — unmask line (bỏ `Ack` ⇒ ngắt không tái phát) |
//! | `IrqHandler` (13) | 2 | `Clear` | **cài** — xoá trạng thái + mask line |
//! | `IrqHandler` (13) | 3 | `SetAffinity` | **cài** — ghim BSP `hart = 0` |
//!
//! # Quyền + arity (mã lỗi **nằm trong** `errors` của spec)
//!
//! Cap được gọi phải có `RIGHT_WRITE` (thiếu ⇒ `InsufficientRights` 3) — cùng luật
//! `Frame.Map`/`Tcb.Suspend`. **Arity** dùng mã có trong `errors` của từng chữ ký (không bịa
//! `InvalidArgument` khi spec không khai): `GetLine` arity sai ⇒ `RangeError` 19, `SetNotification`/
//! `Ack`/`Clear` ⇒ `IllegalOperation` 17, `SetAffinity` ⇒ `InvalidArgument` 5.
//!
//! # Biên giới D2-83
//!
//! Core **không** chạm MMIO. Bật/mask line đi qua [`SyscallEnv::irq_line_set`]; `GetLine` đọc số
//! line nền tảng hỗ trợ qua [`SyscallEnv::irq_line_count`]. Nền tảng **không** có IRQ (host test
//! cũ, `aarch64`/`x86_64` tới `KT-419c`) để mặc định ⇒ `GetLine` trả `NotSupported` 18
//! (fail-closed, không `Ok` giả — D2-53 Q11).

use vifast_abi::{
    IRQCONTROL_GETLINE, IRQCONTROL_GETMSI, IRQHANDLER_ACK, IRQHANDLER_CLEAR,
    IRQHANDLER_SETAFFINITY, IRQHANDLER_SETNOTIFICATION,
};

use crate::error::{KError, ObjId, ObjType};
use crate::machine::Machine;
use crate::spec::RIGHT_WRITE;
use crate::syscall::SyscallEnv;

use super::{bump, IRQ_ACKED, IRQ_AFFINITY, IRQ_CLEARED, IRQ_GETLINE, IRQ_NOTIFIED};

/// CSpace của `tcb` — cùng luật `install_slot` của `invoke.rs`.
fn cspace_of(m: &Machine, tcb: ObjId) -> Result<ObjId, u64> {
    m.tcb_info_obj(tcb)
        .map_err(|_| KError::InvalidCapability.id() as u64)?
        .cspace
        .ok_or(KError::InvalidCapability.id() as u64)
}

/// Cap phụ ở **CPTR** (MR0) ⇒ object, kiểm **loại** + `RIGHT_WRITE` (thiếu ⇒ 3).
fn cptr_obj(m: &Machine, tcb: ObjId, raw: u64, want: ObjType) -> Result<ObjId, u64> {
    let cspace = cspace_of(m, tcb)?;
    let slot = usize::try_from(raw).map_err(|_| KError::InvalidCapability.id() as u64)?;
    // Cửa sổ CPTR: slot ngoài bảng CSpace = **cap không hợp lệ** (1), không phải `RangeError` 19
    // — cùng luật `install_slot` của `invoke.rs`.
    let n_slots = m.cnode_slot_count(cspace).map_err(|e| e.id() as u64)?;
    if slot >= n_slots {
        return Err(KError::InvalidCapability.id() as u64);
    }
    let cap = m.cap_at(cspace, slot).map_err(|e| e.id() as u64)?;
    let info = m.cap_info(cap).map_err(|e| e.id() as u64)?;
    if !info.alive {
        return Err(KError::InvalidCapability.id() as u64);
    }
    if info.ty != want {
        return Err(KError::WrongObjectType.id() as u64);
    }
    if info.rights & RIGHT_WRITE == 0 {
        return Err(KError::InsufficientRights.id() as u64);
    }
    Ok(info.obj)
}

/// Cửa vào nhánh IRQ — `None` ⇔ `(ty, method)` **không** thuộc hai object IRQ để
/// [`crate::invoke::dispatch`] đi tiếp (giữ danh sách trắng hẹp).
pub(super) fn dispatch(
    m: &mut Machine,
    tcb: ObjId,
    c: crate::error::CapInfo,
    method: u32,
    args: [u64; 4],
    len: usize,
    env: &mut impl SyscallEnv,
) -> Option<Result<(u64, u64), u64>> {
    match (c.ty, method) {
        (ObjType::IrqControl, IRQCONTROL_GETLINE) => Some(get_line(m, tcb, c, args, len, env)),
        (ObjType::IrqControl, IRQCONTROL_GETMSI) => Some(Err(KError::NotSupported.id() as u64)),
        (ObjType::IrqHandler, IRQHANDLER_SETNOTIFICATION) => {
            Some(set_notification(m, tcb, c, args, len, env))
        }
        (ObjType::IrqHandler, IRQHANDLER_ACK) => Some(ack(m, c.obj, len, env)),
        (ObjType::IrqHandler, IRQHANDLER_CLEAR) => Some(clear(m, c.obj, len, env)),
        (ObjType::IrqHandler, IRQHANDLER_SETAFFINITY) => Some(set_affinity(m, c.obj, args, len)),
        _ => None,
    }
}

fn get_line(
    m: &mut Machine,
    tcb: ObjId,
    c: crate::error::CapInfo,
    args: [u64; 4],
    len: usize,
    env: &mut impl SyscallEnv,
) -> Result<(u64, u64), u64> {
    if len != 1 {
        bump(&super::DENIED);
        return Err(KError::RangeError.id() as u64);
    }
    if c.rights & RIGHT_WRITE == 0 {
        bump(&super::DENIED);
        return Err(KError::InsufficientRights.id() as u64);
    }
    let max_line = env.irq_line_count();
    if max_line == 0 {
        bump(&super::DENIED);
        return Err(KError::NotSupported.id() as u64);
    }
    let line = u16::try_from(args[0]).map_err(|_| KError::RangeError.id() as u64)?;
    let cspace = cspace_of(m, tcb)?;
    let (slot, _handler) = m
        .irq_get_line(cspace, line, max_line)
        .map_err(|e| e.id() as u64)?;
    bump(&IRQ_GETLINE);
    bump(&super::ALLOWED);
    Ok((0, slot as u64))
}

fn set_notification(
    m: &mut Machine,
    tcb: ObjId,
    c: crate::error::CapInfo,
    args: [u64; 4],
    len: usize,
    env: &mut impl SyscallEnv,
) -> Result<(u64, u64), u64> {
    if len != 1 {
        bump(&super::DENIED);
        return Err(KError::IllegalOperation.id() as u64);
    }
    if c.rights & RIGHT_WRITE == 0 {
        bump(&super::DENIED);
        return Err(KError::InsufficientRights.id() as u64);
    }
    let ntfn = cptr_obj(m, tcb, args[0], ObjType::Notification)?;
    // **Nguyên tử (`KT-419-fix`)**: kiểm + bật line phần cứng **trước**, chỉ commit core khi hook
    // thành công — hook lỗi thì handler vẫn chưa bind và line vẫn masked (retry được ở lần sau).
    let line = m
        .irq_handler_bindable(c.obj, ntfn)
        .map_err(|e| e.id() as u64)?;
    env.irq_line_set(line, true)
        .map_err(|_| KError::IllegalOperation.id() as u64)?;
    if let Err(e) = m.irq_handler_set_notification(c.obj, ntfn) {
        // Bất biến nội bộ: rollback phần cứng để core/HW không lệch.
        let _ = env.irq_line_set(line, false);
        return Err(e.id() as u64);
    }
    bump(&IRQ_NOTIFIED);
    bump(&super::ALLOWED);
    Ok((0, 0))
}

fn ack(
    m: &mut Machine,
    handler: ObjId,
    len: usize,
    env: &mut impl SyscallEnv,
) -> Result<(u64, u64), u64> {
    if len != 0 {
        bump(&super::DENIED);
        return Err(KError::IllegalOperation.id() as u64);
    }
    // **Nguyên tử (`KT-419-fix`)**: kiểm trước, bật line phần cứng, **rồi** commit `acked`.
    // Hook lỗi ⇒ không đổi core ⇒ `Ack` **retry được** (trước bản vá `acked = delivered` mất).
    let line = m.irq_handler_ack_line(handler).map_err(|e| e.id() as u64)?;
    // Ca âm #1: chỉ `Ack` mới bật lại line — `mut-irq-no-ack` bỏ đúng dòng này.
    #[cfg(not(feature = "mut-irq-no-ack"))]
    {
        env.irq_line_set(line, true)
            .map_err(|_| KError::IllegalOperation.id() as u64)?;
    }
    #[cfg(feature = "mut-irq-no-ack")]
    {
        // Đột biến `mut-irq-no-ack` (D2-269, ca âm #1): `Ack` **không** bật lại line ⇒ ngắt
        // không tái phát ⇒ TAP `irq ack moi tai phat` phải ĐỎ (mutants.toml KILLED).
        let _ = line;
        let _ = &mut *env;
    }
    m.irq_handler_ack(handler).map_err(|e| e.id() as u64)?;
    bump(&IRQ_ACKED);
    bump(&super::ALLOWED);
    Ok((0, 0))
}

fn clear(
    m: &mut Machine,
    handler: ObjId,
    len: usize,
    env: &mut impl SyscallEnv,
) -> Result<(u64, u64), u64> {
    if len != 0 {
        bump(&super::DENIED);
        return Err(KError::IllegalOperation.id() as u64);
    }
    // **Nguyên tử (`KT-419-fix`)**: tắt line phần cứng trước, commit core sau; hook lỗi ⇒
    // trạng thái đã nhận (`delivered`/`acked`) còn nguyên để retry `Clear`.
    let line = m
        .irq_handler_clear_line(handler)
        .map_err(|e| e.id() as u64)?;
    env.irq_line_set(line, false)
        .map_err(|_| KError::IllegalOperation.id() as u64)?;
    m.irq_handler_clear(handler).map_err(|e| e.id() as u64)?;
    bump(&IRQ_CLEARED);
    bump(&super::ALLOWED);
    Ok((0, 0))
}

fn set_affinity(
    m: &mut Machine,
    handler: ObjId,
    args: [u64; 4],
    len: usize,
) -> Result<(u64, u64), u64> {
    if len != 1 {
        bump(&super::DENIED);
        return Err(KError::InvalidArgument.id() as u64);
    }
    let hart = u8::try_from(args[0]).map_err(|_| KError::RangeError.id() as u64)?;
    m.irq_handler_set_affinity(handler, hart)
        .map_err(|e| e.id() as u64)?;
    bump(&IRQ_AFFINITY);
    bump(&super::ALLOWED);
    Ok((0, 0))
}
