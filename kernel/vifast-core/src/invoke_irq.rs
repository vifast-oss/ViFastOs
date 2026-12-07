// SPDX-License-Identifier: Apache-2.0 OR MIT
//! **`KT-419`** (`D2-269`) — nhánh invocation của **hai object IRQ** trong
//! [`crate::invoke::dispatch`]: `IrqControl` (12) và `IrqHandler` (13).
//!
//! | Object | method | Tên | Trạng thái |
//! |---|---|---|---|
//! | `IrqControl` (12) | 0 | `GetLine` | **cài** (`KT-419`) — handler theo line cứng |
//! | `IrqControl` (12) | 1 | `GetMsi` | **cài** (`KT-419c`) — handler cho MSI vector; routing ở nền tảng |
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
//! Core **không** chạm MMIO. Bật/mask line đi qua [`SyscallEnv::irq_line_set`]; `GetLine` đọc dải
//! line nền tảng hỗ trợ qua [`SyscallEnv::irq_line_count`] + [`SyscallEnv::irq_line_min`]. Nền
//! tảng **không** có IRQ để mặc định ⇒ `GetLine` trả `NotSupported` 18 (fail-closed, không `Ok`
//! giả — D2-53 Q11). **`KT-419c`**: `GetMsi` theo cùng luật — [`SyscallEnv::irq_msi_supported`]
//! `false` ⇒ `NotSupported` 18; routing `(bdf, vector)` do nền tảng làm qua
//! [`SyscallEnv::irq_msi_route`] (bảng ngoài `Machine`, `D2-269`).
//!
//! # `GetMsi` — mã hoá tham số + nguyên tử
//!
//! | MR | Ý nghĩa |
//! |---|---|
//! | MR0 `msi_request` | **BDF nén `u16`** `(bus<<8)|(dev<<3)|fn` (cùng mã hoá `IOSpace.Attach`, `D2-274`); bit `63..16` khác 0 ⇒ `InvalidArgument` 5 |
//! | MR1 `vector` | vector MSI trong dải [`SyscallEnv::irq_msi_vector`]; ngoài dải/`0` ⇒ `InvalidArgument` 5 (KHÔNG `RangeError` — không có trong `errors` của chữ ký) |
//!
//! **Arity đúng 2** (thiếu/thừa ⇒ `InvalidArgument` 5). Thứ tự **nguyên tử** như `KT-419-fix`:
//! kiểm dải + trùng vector ở core ⇒ gọi hook **routing phần cứng** ⇒ **commit** handler; commit
//! lỗi (bảng/cap đầy) ⇒ gọi [`SyscallEnv::irq_msi_unroute`] rollback. Hook lỗi ⇒ core **không**
//! đổi (không có handler mồ côi).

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
fn cspace_of<S: crate::store::KernelStore, O: crate::observer::CoreObserver>(
    m: &Machine<S, O>,
    tcb: ObjId,
) -> Result<ObjId, u64> {
    m.tcb_info_obj(tcb)
        .map_err(|_| KError::InvalidCapability.id() as u64)?
        .cspace
        .ok_or(KError::InvalidCapability.id() as u64)
}

/// Cap phụ ở **CPTR** (MR0) ⇒ object, kiểm **loại** + `RIGHT_WRITE` (thiếu ⇒ 3).
fn cptr_obj<S: crate::store::KernelStore, O: crate::observer::CoreObserver>(
    m: &Machine<S, O>,
    tcb: ObjId,
    raw: u64,
    want: ObjType,
) -> Result<ObjId, u64> {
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
pub(super) fn dispatch<S: crate::store::KernelStore, O: crate::observer::CoreObserver>(
    m: &mut Machine<S, O>,
    tcb: ObjId,
    c: crate::error::CapInfo,
    method: u32,
    args: [u64; 4],
    len: usize,
    env: &mut impl SyscallEnv<S>,
) -> Option<Result<(u64, u64), u64>> {
    match (c.ty, method) {
        (ObjType::IrqControl, IRQCONTROL_GETLINE) => Some(get_line(m, tcb, c, args, len, env)),
        (ObjType::IrqControl, IRQCONTROL_GETMSI) => Some(get_msi(m, tcb, c, args, len, env)),
        (ObjType::IrqHandler, IRQHANDLER_SETNOTIFICATION) => {
            Some(set_notification(m, tcb, c, args, len, env))
        }
        (ObjType::IrqHandler, IRQHANDLER_ACK) => Some(ack(m, c.obj, len, env)),
        (ObjType::IrqHandler, IRQHANDLER_CLEAR) => Some(clear(m, c.obj, len, env)),
        (ObjType::IrqHandler, IRQHANDLER_SETAFFINITY) => Some(set_affinity(m, c.obj, args, len)),
        _ => None,
    }
}

fn get_line<S: crate::store::KernelStore, O: crate::observer::CoreObserver>(
    m: &mut Machine<S, O>,
    tcb: ObjId,
    c: crate::error::CapInfo,
    args: [u64; 4],
    len: usize,
    env: &mut impl SyscallEnv<S>,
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
    let min_line = env.irq_line_min().min(max_line);
    let line = u16::try_from(args[0]).map_err(|_| KError::RangeError.id() as u64)?;
    let cspace = cspace_of(m, tcb)?;
    let (slot, _handler) = m
        .irq_get_line(cspace, line, min_line, max_line)
        .map_err(|e| e.id() as u64)?;
    bump(&IRQ_GETLINE);
    bump(&super::ALLOWED);
    Ok((0, slot as u64))
}

fn set_notification<S: crate::store::KernelStore, O: crate::observer::CoreObserver>(
    m: &mut Machine<S, O>,
    tcb: ObjId,
    c: crate::error::CapInfo,
    args: [u64; 4],
    len: usize,
    env: &mut impl SyscallEnv<S>,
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

fn ack<S: crate::store::KernelStore, O: crate::observer::CoreObserver>(
    m: &mut Machine<S, O>,
    handler: ObjId,
    len: usize,
    env: &mut impl SyscallEnv<S>,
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

fn clear<S: crate::store::KernelStore, O: crate::observer::CoreObserver>(
    m: &mut Machine<S, O>,
    handler: ObjId,
    len: usize,
    env: &mut impl SyscallEnv<S>,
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

fn set_affinity<S: crate::store::KernelStore, O: crate::observer::CoreObserver>(
    m: &mut Machine<S, O>,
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

/// **`KT-419c` (`D2-269` Q3/Q4)** — chiếu mã lỗi của hook routing về tập `errors` của
/// `IrqControl.GetMsi` (`D2-269`: 6 mã, **không** có `RangeError`/`NotImplemented`). Mã lạ ⇒
/// `NotSupported` 18 (fail-closed) — không để lọt mã ngoài hợp đồng ra U-mode (khuôn
/// `invoke_vm::vm_abi_code`, F1).
fn getmsi_abi_code(code: u64) -> u64 {
    match code {
        c if c == KError::InvalidCapability.id() as u64 => c,
        c if c == KError::WrongObjectType.id() as u64 => c,
        c if c == KError::InsufficientRights.id() as u64 => c,
        c if c == KError::InvalidArgument.id() as u64 => c,
        c if c == KError::Busy.id() as u64 => c,
        _ => KError::NotSupported.id() as u64,
    }
}

/// `IrqControl.GetMsi` — xem đầu tệp (MR0 = BDF nén, MR1 = vector).
fn get_msi<S: crate::store::KernelStore, O: crate::observer::CoreObserver>(
    m: &mut Machine<S, O>,
    tcb: ObjId,
    c: crate::error::CapInfo,
    args: [u64; 4],
    len: usize,
    env: &mut impl SyscallEnv<S>,
) -> Result<(u64, u64), u64> {
    if len != 2 {
        bump(&super::DENIED);
        return Err(KError::InvalidArgument.id() as u64);
    }
    if c.rights & RIGHT_WRITE == 0 {
        bump(&super::DENIED);
        return Err(KError::InsufficientRights.id() as u64);
    }
    // **Fail-closed (`D2-269`)**: nền tảng không có MSI controller ⇒ `NotSupported` 18 **trước**
    // mọi kiểm khác — không tạo handler rồi mới báo lỗi (handler "chết" là `Ok` giả).
    if !env.irq_msi_supported() {
        bump(&super::DENIED);
        return Err(KError::NotSupported.id() as u64);
    }
    // BDF nén `u16` — bit `63..16` phải bằng 0 (cùng luật `IOSpace.Attach`, `D2-274`).
    if args[0] >> 16 != 0 {
        bump(&super::DENIED);
        return Err(KError::InvalidArgument.id() as u64);
    }
    let bdf = args[0] as u16;
    // BDF `0xFFFF` là sentinel "không có thiết bị" của ABI boot (`D2-274` ô `35..39`) ⇒ từ chối.
    if bdf == u16::MAX {
        bump(&super::DENIED);
        return Err(KError::InvalidArgument.id() as u64);
    }
    let (vmin, vmax) = env.irq_msi_vector();
    if vmin == 0 || vmax < vmin {
        bump(&super::DENIED);
        return Err(KError::NotSupported.id() as u64);
    }
    let vector = match u16::try_from(args[1]) {
        Ok(v) if v >= vmin && v <= vmax => v,
        _ => {
            bump(&super::DENIED);
            return Err(KError::InvalidArgument.id() as u64);
        }
    };
    let cspace = cspace_of(m, tcb)?;
    // Kiểm **trước** (dải/vector trùng/slot trống) để hook chỉ chạy khi chắc chắn commit được;
    // bảng/cap đầy vẫn có thể xảy ra sau hook ⇒ rollback bằng `irq_msi_unroute`.
    // **Đột biến `mut-msi-no-busy`** (`KT-419c`): bỏ kiểm trùng vector **trước** hook ⇒ hai
    // handler cùng vector; ca `get_msi_trung_vector_busy` phải ĐỎ.
    #[cfg(not(feature = "mut-msi-no-busy"))]
    if m.irq_line_handler(vector).is_some() {
        bump(&super::DENIED);
        return Err(KError::Busy.id() as u64);
    }
    // **Hook-before-commit**: routing phần cứng (bảng của nền tảng) **trước** khi core tạo object.
    env.irq_msi_route(bdf, vector).map_err(getmsi_abi_code)?;
    match m.irq_get_msi(cspace, vector, vmax) {
        Ok((slot, _handler)) => {
            bump(&super::IRQ_GETMSI);
            bump(&super::ALLOWED);
            Ok((0, slot as u64))
        }
        Err(e) => {
            // Rollback routing vừa lập — nguyên tử, không để thiết bị trỏ vào vector không ai nhận.
            env.irq_msi_unroute(bdf);
            Err(getmsi_abi_code(e.id() as u64))
        }
    }
}
