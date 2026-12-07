// SPDX-License-Identifier: Apache-2.0 OR MIT
//! **`KT-419b`** (`D2-274` mục 1) — nhánh invocation của **IOMMU** trong
//! [`crate::invoke::dispatch`]: `Frame.MapIo` (11.3), `Frame.UnmapIo` (11.4),
//! `IOSpace.Attach` (14.1), `IOSpace.Flush` (14.0).
//!
//! | Object | method | Tên | MR (sau cap được gọi) |
//! |---|---|---|---|
//! | `Frame` (11) | 3 | `MapIo` | MR0 = cptr `IOSpace`, MR1 = `iova`, MR2 = `flags` |
//! | `Frame` (11) | 4 | `UnmapIo` | MR0 = cptr `IOSpace`, MR1 = `iova` |
//! | `IOSpace` (14) | 1 | `Attach` | MR0 = `bdf` nén `u16`; trả `a1 = domain` |
//! | `IOSpace` (14) | 0 | `Flush` | MR0 = `iova?`, MR1 = `len?` (0 arg = toàn domain) |
//!
//! # Quyền + arity (mã lỗi **nằm trong** `errors` của spec)
//!
//! Cap được gọi phải có `RIGHT_WRITE` (thiếu ⇒ `InsufficientRights` 3) — cùng luật
//! `Frame.Map`/`IrqHandler.*`. **Arity** dùng mã **có trong** `errors` của từng chữ ký (không bịa
//! `InvalidArgument` khi spec không khai): `MapIo` 3, `Attach` 1, `Flush` 0 **hoặc** 2 ⇒
//! `InvalidArgument` 5; **`UnmapIo` 2** — tập `errors` của nó **không** có `InvalidArgument` nên
//! arity sai ⇒ `NotSupported` 18 (fail-closed, khuôn `invoke_irq`).
//!
//! # Fail-closed (`D2-274` Q2) + nguyên tử
//!
//! Nền tảng **không** có IOMMU ([`SyscallEnv::iommu`] trả `None`) ⇒ `NotSupported` 18 **trước**
//! mọi kiểm khác và **trước** mọi thay đổi (KHÔNG `Ok` giả — D2-53 Q11). Khi có hook: core kiểm
//! hết (prepare) → **hook nền tảng** (`map`/`unmap`/`attach`/`detach`/`flush`) → **commit** core;
//! commit lỗi ⇒ hook ngược **rollback** (không PTE mồ côi, không bảng core trỏ PTE không tồn
//! tại). Hook lỗi ⇒ core **không** đổi (invocation retry được).
//!
//! # ĐÍNH CHÍNH `F4` (`review-w8i`, `D2-275` §2 — **`KT-419g`**)
//!
//! Trên **đường syscall sản phẩm** hiện tại, `plat-riscv64/src/user.rs` gọi `abi::dispatch`
//! **trong** `core_bridge::with_machine` ⇒ năm hook trên chạy **trong vùng găng** `Machine` (ngắt
//! tắt), **không** phải "ngoài vùng khoá" như tuyên bố cũ. Vì vậy `D2-275` chốt **PA (b)**: khi
//! một ảnh bật **đồng thời** `feature = "user"` và `feature = "iommu"`, `vifast-plat-riscv64` báo
//! `compile_error!` (xem `plat-riscv64/src/lib.rs`) — không có ảnh IOMMU + U-mode nào chạy với
//! hook trong khoá. Tách pha `prepare → unlock → hook → lock → commit` ở `user.rs` là việc của
//! vòng sau (khi nào có ảnh cần cả hai mới gỡ `compile_error!`). Rig `ktest-iommu` gọi hook
//! **ngoài** `with_machine` (đúng thứ tự, không đại diện đường syscall sản phẩm).
//!
//! # `IOSpace.Attach` — `domain` chỉ để chẩn đoán
//!
//! Core cấp `domain = slot_idx (0..=3)` **tất định** và trả `a1`; quyền uỷ thác **luôn** là cap
//! `IOSpace`, KHÔNG BAO GIỜ là số `domain` (chữ ký `D2-274` chốt `returns = ["domain"]`).
//!
//! # Biên giới D2-83
//!
//! Core **không** chạm MMIO/PTE của IOMMU: mọi lập trình đi qua [`crate::core_io::IommuOps`].

use vifast_abi::{FRAME_MAPIO, FRAME_UNMAPIO, IOSPACE_ATTACH, IOSPACE_FLUSH};

use crate::core_io::IommuOps;
use crate::error::{KError, ObjId, ObjType};
use crate::machine::Machine;
use crate::spec::RIGHT_WRITE;
use crate::syscall::SyscallEnv;

use super::{bump, IO_ATTACH, IO_FLUSHED, IO_MAPPED, IO_UNMAPPED};

// **`KT-419b`** — móc **chỉ test** để chứng minh nhánh **rollback** của commit là thật (commit
// core chỉ lỗi khi bất biến nội bộ vỡ, không dựng được từ invocation hợp lệ). IOVA "phép thuật"
// riêng cho map/unmap ⇒ hai ca rollback độc lập, không đụng IOVA của ca khác.
#[cfg(test)]
use core::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};
#[cfg(test)]
static FORCE_MAP_FAIL: AtomicU64 = AtomicU64::new(u64::MAX);
#[cfg(test)]
static FORCE_UNMAP_FAIL: AtomicU64 = AtomicU64::new(u64::MAX);
// **`KT-419g` F2** — móc test cho nhánh **rollback `attach`** (commit core lỗi sau hook `attach`).
#[cfg(test)]
static FORCE_ATTACH_FAIL: AtomicU64 = AtomicU64::new(u64::MAX);

/// **Chỉ test** — đặt IOVA mà `MapIo` phải "commit lỗi" (kích rollback hook `unmap`).
#[cfg(test)]
pub(super) fn force_map_commit_fail(iova: u64) {
    FORCE_MAP_FAIL.store(iova, AtomicOrdering::Relaxed);
}

/// **Chỉ test** — đặt IOVA mà `UnmapIo` phải "commit lỗi" (kích rollback hook `map`).
#[cfg(test)]
pub(super) fn force_unmap_commit_fail(iova: u64) {
    FORCE_UNMAP_FAIL.store(iova, AtomicOrdering::Relaxed);
}

/// **Chỉ test** — đặt BDF mà `Attach` phải "commit lỗi" (kích rollback hook `detach`).
#[cfg(test)]
pub(super) fn force_attach_commit_fail(bdf: u16) {
    FORCE_ATTACH_FAIL.store(u64::from(bdf), AtomicOrdering::Relaxed);
}

/// Tập `errors` **chính xác** của `Frame.MapIo` (`D2-274` Q1) — dùng để **chiếu** mã nội bộ/hook
/// về đúng hợp đồng ABI (F1/G5-style: mã lạ ⇒ `NotSupported` 18, không rò mã ngoài spec).
const MAPIO_ERRORS: [KError; 9] = [
    KError::InvalidCapability,
    KError::WrongObjectType,
    KError::InsufficientRights,
    KError::Alignment,
    KError::InvalidArgument,
    KError::NotEnoughMemory,
    KError::AlreadyMapped,
    KError::Busy,
    KError::NotSupported,
];

/// Tập `errors` của `Frame.UnmapIo` — **không** có `InvalidArgument`/`NotEnoughMemory` (nên arity
/// sai phải `NotSupported`, xem đầu tệp).
const UNMAPIO_ERRORS: [KError; 6] = [
    KError::InvalidCapability,
    KError::WrongObjectType,
    KError::InsufficientRights,
    KError::Alignment,
    KError::NotMapped,
    KError::NotSupported,
];

/// Tập `errors` của `IOSpace.Attach`.
const ATTACH_ERRORS: [KError; 7] = [
    KError::InvalidCapability,
    KError::WrongObjectType,
    KError::InsufficientRights,
    KError::InvalidArgument,
    KError::Busy,
    KError::NotEnoughMemory,
    KError::NotSupported,
];

/// Tập `errors` của `IOSpace.Flush`.
const FLUSH_ERRORS: [KError; 6] = [
    KError::InvalidCapability,
    KError::WrongObjectType,
    KError::InsufficientRights,
    KError::Alignment,
    KError::InvalidArgument,
    KError::NotSupported,
];

/// **Chiếu** mã lỗi về đúng tập `errors` của chữ ký (`io_abi_code` của `D2-274`): mã **có** trong
/// tập ⇒ giữ nguyên; mã ngoài (lỗi nội bộ, hook lạ) ⇒ `NotSupported` 18 — fail-closed, không để
/// U-mode nhận mã ngoài hợp đồng (khuôn `invoke_vm::vm_abi_code`/`invoke_irq::getmsi_abi_code`).
fn io_abi_code(code: u64, allowed: &[KError]) -> u64 {
    let mut i = 0usize;
    while i < allowed.len() {
        if u64::from(allowed[i].id()) == code {
            return code;
        }
        i += 1;
    }
    KError::NotSupported.id() as u64
}

/// **Chiếu mã `KError`** (đường nội bộ) qua [`io_abi_code`].
fn io_kerror_code(e: KError, allowed: &[KError]) -> u64 {
    io_abi_code(u64::from(e.id()), allowed)
}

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

/// Cap phụ ở **CPTR** ⇒ object, kiểm **loại** + `RIGHT_WRITE` (thiếu ⇒ 3) — cùng luật
/// `invoke_irq::cptr_obj`.
fn cptr_obj<S: crate::store::KernelStore, O: crate::observer::CoreObserver>(
    m: &Machine<S, O>,
    tcb: ObjId,
    raw: u64,
    want: ObjType,
) -> Result<ObjId, u64> {
    let cspace = cspace_of(m, tcb)?;
    let slot = usize::try_from(raw).map_err(|_| KError::InvalidCapability.id() as u64)?;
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

/// Cửa vào nhánh IOMMU — `None` ⇔ `(ty, method)` **không** thuộc bốn method này để
/// [`crate::invoke::dispatch`] đi tiếp (danh sách trắng hẹp).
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
        (ObjType::Frame, FRAME_MAPIO) => Some(map_io(m, tcb, c, args, len, env)),
        (ObjType::Frame, FRAME_UNMAPIO) => Some(unmap_io(m, tcb, c, args, len, env)),
        (ObjType::IOSpace, IOSPACE_ATTACH) => Some(attach(m, c, args, len, env)),
        (ObjType::IOSpace, IOSPACE_FLUSH) => Some(flush(m, c, args, len, env)),
        _ => None,
    }
}

/// Lấy hook IOMMU **trước** mọi thay đổi — `None` ⇒ `NotSupported` 18 (fail-closed, `D2-274` Q2).
///
/// Trả `&mut dyn IommuOps` mượn từ `env` (không liên quan `Machine`). **ĐÍNH CHÍNH `F4`**
/// (`KT-419g`, `D2-275` §2): trên đường syscall hiện tại `dispatch` chạy **trong** `with_machine`
/// (`plat-riscv64/src/user.rs:578`) nên hook chạy **trong** vùng găng — tổ hợp `user`+`iommu` bị
/// `compile_error!` chặn ở `plat-riscv64/src/lib.rs`; tách pha `prepare→unlock→hook→lock→commit`
/// là việc của vòng sau. Hook **không** được tự gọi `with_machine` lồng (không có `Machine`).
fn require_iommu<S: crate::store::KernelStore>(
    env: &mut impl SyscallEnv<S>,
) -> Result<&mut dyn IommuOps, u64> {
    match env.iommu() {
        Some(iommu) => Ok(iommu),
        None => Err(KError::NotSupported.id() as u64),
    }
}

fn map_io<S: crate::store::KernelStore, O: crate::observer::CoreObserver>(
    m: &mut Machine<S, O>,
    tcb: ObjId,
    c: crate::error::CapInfo,
    args: [u64; 4],
    len: usize,
    env: &mut impl SyscallEnv<S>,
) -> Result<(u64, u64), u64> {
    // **Fail-closed trước mọi kiểm khác** (khuôn `IrqControl.GetMsi`): nền tảng không có IOMMU
    // thì không có PTE nào để lập trình — `NotSupported` 18, 0 thay đổi.
    let iommu = require_iommu(env)?;
    if len != 3 {
        bump(&super::DENIED);
        return Err(KError::InvalidArgument.id() as u64);
    }
    if c.rights & RIGHT_WRITE == 0 {
        bump(&super::DENIED);
        return Err(KError::InsufficientRights.id() as u64);
    }
    // MR0 = cap `IOSpace` (RIGHT_WRITE), MR1 = iova, MR2 = flags thô (cùng tập `Frame.Map`).
    let space =
        cptr_obj(m, tcb, args[0], ObjType::IOSpace).map_err(|e| io_abi_code(e, &MAPIO_ERRORS))?;
    let plan = m
        .io_map_prepare(c.obj, space, args[1], args[2])
        .map_err(|e| io_kerror_code(e, &MAPIO_ERRORS))?;
    // **Hook trước, commit sau** — hook lỗi ⇒ core chưa đổi (retry được).
    iommu
        .map(plan.domain, plan.iova, plan.pa, plan.size_bits, plan.flags)
        .map_err(|e| io_abi_code(e, &MAPIO_ERRORS))?;
    #[cfg(test)]
    let commit = if FORCE_MAP_FAIL.load(AtomicOrdering::Relaxed) == plan.iova {
        Err(KError::NotEnoughMemory)
    } else {
        m.io_map_commit(plan)
    };
    #[cfg(not(test))]
    let commit = m.io_map_commit(plan);
    if let Err(e) = commit {
        // Commit lỗi (bất biến nội bộ) ⇒ **rollback hook** để PTE phần cứng không mồ côi.
        let _ = iommu.unmap(plan.domain, plan.iova, plan.size_bits);
        return Err(io_kerror_code(e, &MAPIO_ERRORS));
    }
    bump(&IO_MAPPED);
    bump(&super::ALLOWED);
    Ok((0, 0))
}

fn unmap_io<S: crate::store::KernelStore, O: crate::observer::CoreObserver>(
    m: &mut Machine<S, O>,
    tcb: ObjId,
    c: crate::error::CapInfo,
    args: [u64; 4],
    len: usize,
    env: &mut impl SyscallEnv<S>,
) -> Result<(u64, u64), u64> {
    let iommu = require_iommu(env)?;
    // `UnmapIo.errors` **không** có `InvalidArgument` ⇒ arity sai là `NotSupported` 18.
    if len != 2 {
        bump(&super::DENIED);
        return Err(KError::NotSupported.id() as u64);
    }
    if c.rights & RIGHT_WRITE == 0 {
        bump(&super::DENIED);
        return Err(KError::InsufficientRights.id() as u64);
    }
    let space =
        cptr_obj(m, tcb, args[0], ObjType::IOSpace).map_err(|e| io_abi_code(e, &UNMAPIO_ERRORS))?;
    let plan = m
        .io_unmap_prepare(c.obj, space, args[1])
        .map_err(|e| io_kerror_code(e, &UNMAPIO_ERRORS))?;
    iommu
        .unmap(plan.domain, plan.iova, plan.size_bits)
        .map_err(|e| io_abi_code(e, &UNMAPIO_ERRORS))?;
    #[cfg(test)]
    let commit = if FORCE_UNMAP_FAIL.load(AtomicOrdering::Relaxed) == plan.iova {
        Err(KError::NotMapped)
    } else {
        m.io_unmap_commit(plan)
    };
    #[cfg(not(test))]
    let commit = m.io_unmap_commit(plan);
    if let Err(e) = commit {
        // Rollback: PTE vừa bị gỡ ⇒ **map lại nguyên** `pa`/`size_bits`/`flags` của dòng vừa đọc
        // (không đoán `0`) để phần cứng và bảng core vẫn khớp.
        let _ = iommu.map(plan.domain, plan.iova, plan.pa, plan.size_bits, plan.flags);
        return Err(io_kerror_code(e, &UNMAPIO_ERRORS));
    }
    bump(&IO_UNMAPPED);
    bump(&super::ALLOWED);
    Ok((0, 0))
}

fn attach<S: crate::store::KernelStore, O: crate::observer::CoreObserver>(
    m: &mut Machine<S, O>,
    c: crate::error::CapInfo,
    args: [u64; 4],
    len: usize,
    env: &mut impl SyscallEnv<S>,
) -> Result<(u64, u64), u64> {
    // Fail-closed **trước** mọi thay đổi: nền tảng không có IOMMU thì không có gì để gắn
    // (D2-274 Q2 — KHÔNG `Ok` giả). Hook `attach` **có** dùng (F2 của `KT-419g`): gửi `ATTACH`
    // cho endpoint trước khi core commit dòng `IoSpaceData`.
    let iommu = require_iommu(env)?;
    if len != 1 {
        bump(&super::DENIED);
        return Err(KError::InvalidArgument.id() as u64);
    }
    if c.rights & RIGHT_WRITE == 0 {
        bump(&super::DENIED);
        return Err(KError::InsufficientRights.id() as u64);
    }
    // BDF nén `u16` — bit `63..16` phải bằng 0 (cùng luật `IrqControl.GetMsi`).
    if args[0] >> 16 != 0 {
        bump(&super::DENIED);
        return Err(KError::InvalidArgument.id() as u64);
    }
    let bdf = args[0] as u16;
    // `0xFFFF` = sentinel "không có thiết bị" của ABI boot ⇒ từ chối.
    if bdf == crate::core_io::IO_BDF_NONE {
        bump(&super::DENIED);
        return Err(KError::InvalidArgument.id() as u64);
    }
    // **`domain` trước → hook → commit** (khuôn `map_io`): `domain = slot_idx` tất định nên
    // `ATTACH` gửi được **trước** khi core ghi dòng (`D2-275` §2 F2). `io_attach_domain` kiểm
    // 1:1/hết slot **không** đổi trạng thái ⇒ hook lỗi thì core chưa đổi (retry được).
    let domain = m
        .io_attach_domain(c.obj, bdf)
        .map_err(|e| io_kerror_code(e, &ATTACH_ERRORS))?;
    iommu
        .attach(domain, bdf)
        .map_err(|e| io_abi_code(e, &ATTACH_ERRORS))?;
    // Commit (`io_attach` kiểm lại lần hai + ghi dòng). Lỗi ⇒ **rollback hook**.
    #[cfg(test)]
    let commit = if FORCE_ATTACH_FAIL.load(AtomicOrdering::Relaxed) == u64::from(bdf) {
        Err(KError::Busy)
    } else {
        m.io_attach(c.obj, bdf)
    };
    #[cfg(not(test))]
    let commit = m.io_attach(c.obj, bdf);
    match commit {
        Ok(committed) => {
            debug_assert_eq!(committed, domain);
        }
        Err(e) => {
            let _ = iommu.detach(domain, bdf);
            return Err(io_kerror_code(e, &ATTACH_ERRORS));
        }
    }
    bump(&IO_ATTACH);
    bump(&super::ALLOWED);
    // `a1 = domain` — **chỉ chẩn đoán/log** (quyền luôn là cap `IOSpace`).
    Ok((0, u64::from(domain)))
}

fn flush<S: crate::store::KernelStore, O: crate::observer::CoreObserver>(
    m: &mut Machine<S, O>,
    c: crate::error::CapInfo,
    args: [u64; 4],
    len: usize,
    env: &mut impl SyscallEnv<S>,
) -> Result<(u64, u64), u64> {
    let iommu = require_iommu(env)?;
    if len != 0 && len != 2 {
        bump(&super::DENIED);
        return Err(KError::InvalidArgument.id() as u64);
    }
    if c.rights & RIGHT_WRITE == 0 {
        bump(&super::DENIED);
        return Err(KError::InsufficientRights.id() as u64);
    }
    // `None` = arity 0 (toàn domain); `Some` = arity 2 (dải) — **không** suy từ `len == 0`.
    let range = if len == 0 {
        None
    } else {
        Some((args[0], args[1]))
    };
    // Space chưa `Attach` ⇒ chưa có domain để xả ⇒ no-op (không phải lỗi).
    let Some(plan) = m
        .io_flush_prepare(c.obj, range)
        .map_err(|e| io_kerror_code(e, &FLUSH_ERRORS))?
    else {
        bump(&IO_FLUSHED);
        bump(&super::ALLOWED);
        return Ok((0, 0));
    };
    iommu
        .flush(plan.domain, plan.iova, plan.len)
        .map_err(|e| io_abi_code(e, &FLUSH_ERRORS))?;
    // `Flush` **không** đổi bảng IOVA (chỉ xả đệm phần cứng) ⇒ 0 commit core, 0 rollback.
    bump(&IO_FLUSHED);
    bump(&super::ALLOWED);
    Ok((0, 0))
}
