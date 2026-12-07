// SPDX-License-Identifier: Apache-2.0 OR MIT
//! **`KT-417j` (`D2-268` mục 2-3)** — đường **động cơ VM trên một cây Cap/MDB** của
//! [`crate::invoke::dispatch`] khi nền tảng cấp `arch` qua
//! [`SyscallEnv::arch_vm`](crate::syscall::SyscallEnv::arch_vm) (Bẫy #4 của `D2-268`).
//!
//! # Vì sao là mô-đun con (không phải một `dispatch` thứ hai)
//!
//! [`crate::invoke::dispatch`] đã kiểm **cap** (`cap_at`/`cap_info`), **quyền**, **arity** và
//! **danh sách trắng** — phần *giao kèo ABI* phải giữ nguyên một nguồn. Tệp này chỉ thêm **một**
//! nhánh: nếu `env.arch_vm()` trả `Some(arch)` thì **sáu** phép VM dưới đây chạy thẳng
//! `Machine::vm_*`/`revoke_with_vm` trên **cùng** cây cap/MDB (không qua hook object layer, không
//! dựng object đại diện, không khoá `with_machine` lồng — D2-238).
//!
//! | Phép | Đường `Some(arch)` |
//! |---|---|
//! | `Untyped.Retype` | [`Machine::retype_vm_cap`] (cap nguồn `CapId` trong tay) |
//! | `Frame.Map` / `Frame.Unmap` | [`Machine::vm_map`] / [`Machine::vm_unmap`] |
//! | `PageTable.Map` / `PageTable.Unmap` | [`Machine::vm_pt_map`] / [`Machine::vm_pt_unmap`] |
//! | `CNode.Revoke` | [`Machine::revoke_with_vm`] (teardown VM **trước**, rồi `revoke_children`) |
//! | `Frame.GetAddress` | [`get_address`] — **chỉ đọc** `VmObjMeta`/`Meta.offset` (0 đổi trạng thái) |
//!
//! `None` ⇒ **không** vào tệp này: `dispatch` đi đường cũ **nguyên vẹn** (mọi test/sim/ảnh chưa
//! nối `arch_vm` giữ đúng hành vi — `KT-417i` mục `B1`).
//!
//! **`KT-420e`** — `Frame.GetAddress` (11.2) là phép **đọc thuần** nên `invoke.rs` gọi thẳng
//! [`get_address`] ở nhánh `match`: nó **không** cần `arch` (0 PTE/TLB) và vì vậy chạy được cả
//! trên nền tảng **không** có động cơ VM. Sáu phép trên vẫn **chỉ** một đường qua `arch_vm`
//! (`D2-269` mục 3).
//!
//! # Bốn luật của ABI được giữ **y nguyên** ở đây
//!
//! 1. **Quyền**: cap được gọi và cap phụ đều phải có `RIGHT_WRITE` (M1/M2 của reviewer-kt67a) —
//!    thiếu ⇒ `InsufficientRights` 3, **trước** mọi thay đổi.
//! 2. **`Frame.Unmap` ràng buộc Frame ↔ mapping** (M1): leaf tại `va` phải trỏ **đúng** PA của
//!    cap `Frame` đã gọi; nếu không ⇒ `InvalidCapability` 1 (không cho người có một cap Frame bất
//!    kỳ + cap VSpace gỡ mapping của Frame khác).
//! 3. **Cửa sổ CPTR**: slot ngoài bảng CSpace ⇒ `InvalidCapability` 1 (không phải `RangeError`),
//!    đúng `aux_cap` của đường cũ.
//! 4. **Xả TLB**: mỗi phép đổi PTE đều kéo **toàn bộ** hàng flush qua `arch` (`sfence.vma`) trước
//!    khi trả — như `drain_flushes` của object layer cũ.
//!
//! Mọi hàm `no_std`, 0 cấp phát, 0 `unsafe` (phần cứng nằm sau [`ArchVmOps`]).

use crate::error::{CapId, KError, ObjId, ObjType};
use crate::machine::Machine;
use crate::vm::{ArchVmOps, MapFlags};

use super::{
    bump, install_slot, map_flags, retype_target, slot_arg, ALLOWED, CNODE_REVOKE, CNODE_REVOKED,
    DENIED, MAP, METHOD_MAP, METHOD_RETYPE, METHOD_UNMAP, RETYPE, UNMAP,
};

/// **F1** (`KT-417l`, `D2-269`) — mã **nội bộ** không rò ra ABI.
///
/// Động cơ trên một cây trả [`KError`] **thẳng** (không còn bảng `ObjError::abi_code()` của động
/// cơ đã xoá), nên cửa ABI phải chiếu y như bảng `ObjError::to_abi_code_for_invoke()` cũ: lỗi
/// *bộ nhớ/trạng thái nội bộ* — `RangeError` (PTE đọc/ghi hỏng, PA ngoài dải arch) và
/// `IllegalOperation` (Frame/VSpace mất PA dù cap hợp lệ) — ⇒ `NotSupported` 18. Chúng **không**
/// có trong `errors` của `Frame.*`/`PageTable.*`/`Untyped.Retype` nên rò ra U-mode là vi phạm
/// `spec/abi.toml` (G5 bắt được). Mọi mã khác đi **1-1**.
fn vm_abi_code(e: KError) -> u64 {
    match e {
        KError::RangeError => KError::NotSupported.id() as u64,
        KError::IllegalOperation => KError::NotSupported.id() as u64,
        other => other.id() as u64,
    }
}

/// Cửa vào của nhánh "có động cơ VM" — trả `None` ⇔ `(ty, method)` **không** thuộc sáu phép VM,
/// để [`crate::invoke::dispatch`] đi tiếp đường cũ (Tcb/CNode khác/…).
///
/// `cap` là cap **đã được gọi** (đã `cap_at` + `cap_info` ở `dispatch`), `c` là ảnh chụp của nó;
/// `args` đã cắt theo `length`.
#[allow(clippy::too_many_arguments)]
pub(super) fn dispatch<S: crate::store::KernelStore, O: crate::observer::CoreObserver>(
    m: &mut Machine<S, O>,
    tcb: ObjId,
    cap: CapId,
    c: crate::error::CapInfo,
    method: u32,
    args: [u64; 4],
    len: usize,
    arch: &mut dyn ArchVmOps,
) -> Option<Result<(u64, u64), u64>> {
    match (c.ty, method) {
        (ObjType::Untyped, METHOD_RETYPE) => Some(retype(m, tcb, cap, c, args, arch)),
        (ObjType::Frame, METHOD_MAP) => Some(map(m, tcb, cap, c, args, arch)),
        (ObjType::Frame, METHOD_UNMAP) => Some(unmap(m, tcb, cap, c, args, arch)),
        (ObjType::PageTable, METHOD_MAP) => Some(pt_map(m, tcb, cap, c, args, arch)),
        (ObjType::PageTable, METHOD_UNMAP) => Some(pt_unmap(m, tcb, cap, c, args, arch)),
        (ObjType::CNode, CNODE_REVOKE) => Some(revoke(m, tcb, c, args, len, arch)),
        _ => None,
    }
}

/// Kéo hết hàng flush qua `arch` (ngữ nghĩa `drain_flushes(aobj::run_flush)` của đường cũ).
fn drain<S: crate::store::KernelStore, O: crate::observer::CoreObserver>(
    m: &mut Machine<S, O>,
    mut arch: &mut dyn ArchVmOps,
) {
    let _ = m.flush_pending(&mut arch);
}

/// `MR0..MR3` thô ⇒ [`MapFlags`] — dùng **chung** phép kiểm bit với đường cũ
/// ([`super::map_flags`]: cờ lạ ×, không quyền ×, `W` thiếu `R` × ⇒ `InvalidArgument` 5).
fn flags_of(raw: u64) -> Result<MapFlags, u64> {
    let bits = map_flags(raw).map_err(|e| e.id() as u64)?;
    Ok(MapFlags {
        read: bits & super::MAP_READ != 0,
        write: bits & super::MAP_WRITE != 0,
        exec: bits & super::MAP_EXEC != 0,
        user: bits & super::MAP_USER != 0,
        device: bits & super::MAP_DEVICE != 0,
    })
}

/// CSpace của `tcb` — cùng luật `install_slot`/`aux_cap` của đường cũ.
fn cspace_of<S: crate::store::KernelStore, O: crate::observer::CoreObserver>(
    m: &Machine<S, O>,
    tcb: ObjId,
) -> Result<ObjId, u64> {
    m.tcb_info_obj(tcb)
        .map_err(|_| KError::InvalidCapability.id() as u64)?
        .cspace
        .ok_or(KError::InvalidCapability.id() as u64)
}

/// Cap phụ ở **CPTR** (`MR0`/`MR2`) ⇒ [`CapId`] — bản sao **cùng luật** của `aux_cap` đường cũ
/// nhưng trả `CapId` (động cơ VM nhận cap, không nhận khoá object layer).
fn cptr_cap<S: crate::store::KernelStore, O: crate::observer::CoreObserver>(
    m: &Machine<S, O>,
    tcb: ObjId,
    raw: u64,
    want: ObjType,
    need_write: bool,
) -> Result<CapId, u64> {
    let cspace = cspace_of(m, tcb)?;
    let slot = usize::try_from(raw).map_err(|_| KError::InvalidCapability.id() as u64)?;
    if slot >= m.cnode_slot_count(cspace).map_err(|e| e.id() as u64)? {
        return Err(KError::InvalidCapability.id() as u64);
    }
    let cap = m.cap_at(cspace, slot).map_err(|e| e.id() as u64)?;
    let c = m.cap_info(cap).map_err(|e| e.id() as u64)?;
    if !c.alive {
        return Err(KError::InvalidCapability.id() as u64);
    }
    if c.ty != want {
        return Err(KError::WrongObjectType.id() as u64);
    }
    if need_write && c.rights & crate::spec::RIGHT_WRITE == 0 {
        return Err(KError::InsufficientRights.id() as u64);
    }
    Ok(cap)
}

// =============================================================================================
// Untyped.Retype (object VM) — cap nguồn `CapId` trong tay ⇒ `retype_vm_cap` (`vm/compat.rs`)
// =============================================================================================

fn retype<S: crate::store::KernelStore, O: crate::observer::CoreObserver>(
    m: &mut Machine<S, O>,
    tcb: ObjId,
    cap: CapId,
    c: crate::error::CapInfo,
    args: [u64; 4],
    mut arch: &mut dyn ArchVmOps,
) -> Result<(u64, u64), u64> {
    if c.rights & crate::spec::RIGHT_WRITE == 0 {
        bump(&DENIED);
        return Err(KError::InsufficientRights.id() as u64);
    }
    let (dst, cspace) = install_slot(m, tcb, args[0]).map_err(|e| e.id() as u64)?;
    let ty = retype_target(args[1]).ok_or(KError::NotSupported.id() as u64)?;
    // `size_bits` do động cơ kiểm theo cỡ Frame/PageTable/VSpace; core chặn giá trị không thể là
    // `u8` hợp lệ (> 30) để lỗi ABI không lẫn với tràn số (cùng đường cũ).
    if args[2] > 30 {
        return Err(KError::InvalidArgument.id() as u64);
    }
    let flags = u32::try_from(args[3]).map_err(|_| KError::InvalidArgument.id() as u64)?;
    if flags & crate::spec::FLAG_GUEST != 0 {
        return Err(if ty == ObjType::VSpace {
            KError::NotSupported.id() as u64
        } else {
            KError::InvalidArgument.id() as u64
        });
    }
    match m.cap_at(cspace, dst) {
        Err(KError::SlotEmpty) => {}
        Ok(_) => return Err(KError::SlotOccupied.id() as u64),
        Err(e) => return Err(e.id() as u64),
    }
    let size_bits = u32::try_from(args[2]).map_err(|_| KError::InvalidArgument.id() as u64)?;
    match m.retype_vm_cap(&mut arch, cap, ty, size_bits) {
        Ok(cap) => match m.put_cap(cspace, dst, cap) {
            Ok(()) => {
                bump(&RETYPE);
                bump(&ALLOWED);
                Ok((0, dst as u64))
            }
            Err(e) => {
                // Slot đích đã kiểm rỗng trước khi cấp ⇒ vi phạm bất biến nội bộ; rollback đủ để
                // không để lại object mồ côi (cùng nguyên tắc L2 của đường cũ).
                let _ = m.revoke_cap_with_vm(&mut arch, cap);
                Err(vm_abi_code(e))
            }
        },
        Err(e) => Err(e.id() as u64),
    }
}

// =============================================================================================
// Frame.{Map,Unmap}
// =============================================================================================

fn map<S: crate::store::KernelStore, O: crate::observer::CoreObserver>(
    m: &mut Machine<S, O>,
    tcb: ObjId,
    cap: CapId,
    c: crate::error::CapInfo,
    args: [u64; 4],
    mut arch: &mut dyn ArchVmOps,
) -> Result<(u64, u64), u64> {
    if c.rights & crate::spec::RIGHT_WRITE == 0 {
        return Err(KError::InsufficientRights.id() as u64);
    }
    let vs = cptr_cap(m, tcb, args[0], ObjType::VSpace, true)?;
    let flags = flags_of(args[2])?;
    m.vm_map(&mut arch, vs, args[1], cap, flags)
        .map_err(vm_abi_code)?;
    drain(m, arch);
    bump(&MAP);
    bump(&ALLOWED);
    Ok((0, 0))
}

fn unmap<S: crate::store::KernelStore, O: crate::observer::CoreObserver>(
    m: &mut Machine<S, O>,
    tcb: ObjId,
    cap: CapId,
    c: crate::error::CapInfo,
    args: [u64; 4],
    mut arch: &mut dyn ArchVmOps,
) -> Result<(u64, u64), u64> {
    if c.rights & crate::spec::RIGHT_WRITE == 0 {
        return Err(KError::InsufficientRights.id() as u64);
    }
    let vs = cptr_cap(m, tcb, args[0], ObjType::VSpace, true)?;
    // **M1** — mapping tại `va` phải thuộc **đúng** cap Frame này (so PA thật, một nguồn:
    // `vm_frame_pa`/`frame_pa`), nếu không ai có một cap Frame bất kỳ + cap VSpace cũng gỡ được
    // mapping của Frame khác.
    let walk = m.vm_walk(&arch, vs, args[1]).map_err(vm_abi_code)?;
    if !walk.valid || !walk.leaf {
        return Err(KError::NotMapped.id() as u64);
    }
    let frame_pa = m.frame_pa(cap).map_err(vm_abi_code)?;
    if walk.phys != frame_pa {
        return Err(KError::InvalidCapability.id() as u64);
    }
    m.vm_unmap(&mut arch, vs, args[1]).map_err(vm_abi_code)?;
    drain(m, arch);
    bump(&UNMAP);
    bump(&ALLOWED);
    Ok((0, 0))
}

// =============================================================================================
// PageTable.{Map,Unmap} — bảng lá do caller sở hữu (D2-262 nhóm 4)
// =============================================================================================

fn pt_map<S: crate::store::KernelStore, O: crate::observer::CoreObserver>(
    m: &mut Machine<S, O>,
    tcb: ObjId,
    cap: CapId,
    c: crate::error::CapInfo,
    args: [u64; 4],
    mut arch: &mut dyn ArchVmOps,
) -> Result<(u64, u64), u64> {
    if c.rights & crate::spec::RIGHT_WRITE == 0 {
        return Err(KError::InsufficientRights.id() as u64);
    }
    let vs = cptr_cap(m, tcb, args[0], ObjType::VSpace, true)?;
    let frame = cptr_cap(m, tcb, args[2], ObjType::Frame, true)?;
    let flags = flags_of(args[3])?;
    m.vm_pt_map(&mut arch, cap, vs, args[1], frame, flags)
        .map_err(vm_abi_code)?;
    drain(m, arch);
    bump(&MAP);
    bump(&ALLOWED);
    Ok((0, 0))
}

fn pt_unmap<S: crate::store::KernelStore, O: crate::observer::CoreObserver>(
    m: &mut Machine<S, O>,
    tcb: ObjId,
    cap: CapId,
    c: crate::error::CapInfo,
    args: [u64; 4],
    mut arch: &mut dyn ArchVmOps,
) -> Result<(u64, u64), u64> {
    if c.rights & crate::spec::RIGHT_WRITE == 0 {
        return Err(KError::InsufficientRights.id() as u64);
    }
    let vs = cptr_cap(m, tcb, args[0], ObjType::VSpace, true)?;
    m.vm_pt_unmap(&mut arch, cap, vs, args[1])
        .map_err(vm_abi_code)?;
    drain(m, arch);
    bump(&UNMAP);
    bump(&ALLOWED);
    Ok((0, 0))
}

// =============================================================================================
// CNode.Revoke — teardown VM **trước**, rồi `revoke_children` trên cùng cây (Bẫy #4)
// =============================================================================================

fn revoke<S: crate::store::KernelStore, O: crate::observer::CoreObserver>(
    m: &mut Machine<S, O>,
    tcb: ObjId,
    c: crate::error::CapInfo,
    args: [u64; 4],
    len: usize,
    mut arch: &mut dyn ArchVmOps,
) -> Result<(u64, u64), u64> {
    if c.rights & crate::spec::RIGHT_WRITE == 0 {
        return Err(KError::InsufficientRights.id() as u64);
    }
    // Đường cũ (`cnode`) đòi TCB gọi có CSpace **trước** mọi nhánh, kể cả `Revoke`; giữ nguyên
    // thứ tự/mã lỗi để hai đường không lệch nhau (fail-closed như nhau).
    let _ = cspace_of(m, tcb)?;
    // `D2-104` — arity **chính xác**: `Revoke` = 0 hoặc 1 (kiểm trước khi đổi CPTR).
    if len > 1 {
        bump(&DENIED);
        return Err(KError::InvalidArgument.id() as u64);
    }
    let slot = if len >= 1 {
        Some(slot_arg(args[0])?)
    } else {
        None
    };
    let deleted = m
        .revoke_with_vm(&mut arch, c.obj, slot)
        .map_err(vm_abi_code)?;
    drain(m, arch);
    bump(&CNODE_REVOKED);
    bump(&ALLOWED);
    Ok((0, deleted as u64))
}

// =============================================================================================
// Frame.GetAddress (`KT-420e`, D2-274 Q4) — đọc PA, 0 đổi trạng thái
// =============================================================================================

/// `Frame.GetAddress` (method 2 của object 11) — trả `a1 = pa` **thật** của Frame.
///
/// # Hợp đồng (`D2-274` Q4)
///
/// - **Quyền**: cap **được gọi** phải có `RIGHT_READ` (thiếu ⇒ `InsufficientRights` 3, **trước**
///   mọi lần đọc). Đúng ngữ nghĩa seL4 và nhất quán luật 1 của tệp này (quyền kiểm trước).
/// - **Loại**: `Machine::frame_pa` trả `WrongObjectType` 2 nếu cap trỏ object không phải `Frame`
///   (đường phòng thủ: `dispatch` đã lọc `c.ty`, nhưng object sau cap có thể đã chết/đổi loại).
/// - **PA**: **một** nguồn với `Frame.Unmap`/`Frame.Map` — `Machine::frame_pa` (Frame của Untyped:
///   `pa_base + a3.pa_off`; Frame **boot**: `Meta.offset`). Cho **mọi** Frame (RAM lẫn
///   Device/Boot): driver W9 cần PA của **cả hai** loại để lập trình DMA (`nvmesrv`) và BAR
///   (`pcidrv`). 0 byte phình `VmObjMeta` — không thêm trường, chỉ đọc `a3` sẵn có.
/// - **Lỗi nội bộ**: `RangeError` (PA ngoài cửa sổ Untyped/bản ghi hỏng) và `IllegalOperation`
///   chiếu `NotSupported` 18 qua [`vm_abi_code`] — **không** thêm `RangeError` vào
///   `[method_signature."Frame.GetAddress"]` (spec đã chốt 4 mã).
// `pub(crate)` (không phải `pub(super)`) chỉ để `kt420e_tests` gọi **thẳng** và kiểm các nhánh
// mà `invoke::dispatch` không chạm tới (`WrongObjectType` 2 khi object sau cap không phải Frame).
pub(crate) fn get_address<S: crate::store::KernelStore, O: crate::observer::CoreObserver>(
    m: &Machine<S, O>,
    cap: CapId,
    c: crate::error::CapInfo,
) -> Result<(u64, u64), u64> {
    if c.rights & crate::spec::RIGHT_READ == 0 {
        return Err(KError::InsufficientRights.id() as u64);
    }
    let pa = m.frame_pa(cap).map_err(vm_abi_code)?;
    bump(&ALLOWED);
    Ok((0, pa))
}

/// **`KT-420e`** — chỉ để test: chứng minh **chiếu** lỗi nội bộ của `Frame.GetAddress` sang ABI
/// đúng `D2-274` Q4 (`RangeError`/`IllegalOperation` ⇒ `NotSupported` 18, 0 rò `RangeError` 19).
#[cfg(test)]
pub(crate) fn vm_abi_code_for_test(e: KError) -> u64 {
    vm_abi_code(e)
}
