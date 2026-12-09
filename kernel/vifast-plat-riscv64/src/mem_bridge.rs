// SPDX-License-Identifier: Apache-2.0 OR MIT
//! **`KT-67a`/`KT-417k` (`D2-268` mục 2)** — cầu nối **bộ nhớ user ↔ cây cap/MDB duy nhất** của
//! `vifast_core::Machine<S,O>`.
//!
//! # Bất biến sau `KT-417k`
//!
//! Trước `KT-417k` tệp này là cây cầu **hai động cơ**: `Frame`/`VSpace` do *object layer* cũ
//! (động cơ thứ hai trong `vifast_core::vm`) sở hữu byte/PA, còn core giữ **object đại diện** +
//! `key` `(object_id << 16) | cap_index`. Đợt `KT-417k` **cắt** cầu đó; `KT-417l` **xoá nốt**
//! động cơ thứ hai (`D2-269` mục 3):
//!
//! - **Một** chủ sở hữu byte/PA: `Machine` của core ([`crate::core_bridge`]), không còn bảng
//!   danh tính thứ hai (khoá object layer **0** chỗ dùng mới).
//! - `key` của [`FrameGrant`] nay là **`ObjId`** (danh tính object, không tái dùng) — B6 của
//!   `D2-267` đổi `key=0x…` thành `key=<ObjId>` trong TAP.
//! - [`grant`] gọi thẳng `ObjectLayer::retype` (`retype_vm_cap` của core) nên Frame cấp ra là
//!   object **thật**; [`release`] thu hồi bằng `revoke_cap_with_vm`.
//!
//! # Vì sao `invoke`/`release_key` còn tồn tại nhưng **fail-closed**
//!
//! Sáu phép VM (`Untyped.Retype`, `Frame.{Map,Unmap}`, `PageTable.{Map,Unmap}`, `CNode.Revoke`)
//! nay chạy **thẳng** trong core qua `invoke_vm` khi `SyscallEnv::arch_vm()` trả `Some`
//! ([`crate::user::mem::UserMemAccess::arch_vm`]) — hook object layer **không còn** được gọi trên
//! ảnh riscv64. Hai hàm dưới đây là **hợp đồng** của `SyscallEnv`, giữ chữ ký nhưng trả
//! `NotSupported` và **không lấy khoá**: chúng chạy **bên trong** vùng găng `with_machine`
//! (`IrqMcsLock` không re-entrant), nên mọi `aobj::layer()` ở đây là tự deadlock (D2-238).

use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use vifast_core::invoke::{InvokeOp, InvokeOutcome, TCB_EXEC};
use vifast_core::vm::{FrameBudget, ObjError, ObjKind};
use vifast_core::CapId;
use vifast_core::{CapId as CoreCap, KError, ObjId, ObjType, RIGHT_WRITE};

use crate::core_bridge;
use crate::obj as aobj;

/// Mask phần thấp của `key` — **`CapId` đầy đủ** (32 bit: chỉ số ô 11 bit + thế hệ ô 16 bit,
/// xem `vifast_core::error::CAP_GEN_SHIFT`; `KT-469b`).
const KEY_CAP_MASK: u64 = 0xFFFF_FFFF;

/// Lỗi của cầu nối: lỗi object layer hoặc lỗi core (giữ nguyên nguồn, không bọc mã mới).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemError {
    /// Lỗi từ object layer (`Retype`/`Revoke`/truy vấn Frame).
    Obj(ObjError),
    /// Lỗi từ core (cap người gửi, bảng object/cap, MDB).
    Core(KError),
}

impl MemError {
    /// Mã lỗi ABI (`spec/abi.toml`) — `None` với lỗi nội bộ không có mã.
    pub const fn abi_code(self) -> Option<u16> {
        match self {
            MemError::Obj(error) => error.abi_code(),
            MemError::Core(error) => Some(error.id()),
        }
    }

    /// **F1 (review W8a)** — mã ABI **toàn phần** để trả U-mode qua cầu (`user/mem.rs`): lỗi nội
    /// bộ **không** còn rơi vào `unwrap_or(5)`. Ủy quyền cho hàm thuần host-test được ở
    /// [`vifast_core::vm::ObjError::to_abi_code_for_invoke`] (`NoSlots ⇒ 9`, `Corrupt ⇒ 18`);
    /// lỗi core đã có mã đầy đủ (`KError::id()`).
    pub const fn to_abi_code_for_invoke(self) -> u16 {
        match self {
            MemError::Obj(error) => error.to_abi_code_for_invoke(),
            MemError::Core(error) => error.id(),
        }
    }

    /// Tên ổn định cho log/TAP (trùng `spec/abi.toml` khi có).
    pub const fn name(self) -> &'static str {
        match self {
            MemError::Obj(error) => error.code_name(),
            MemError::Core(error) => error.name(),
        }
    }
}

/// Một Frame đã cấp cho client: cap object layer + object/cap đại diện trong core.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameGrant {
    /// Object đại diện trong core (`ObjType::Frame`, không thuộc Untyped nào).
    pub core_obj: ObjId,
    /// Cap gốc của object đại diện trong core (chưa nằm trong slot — caller `put_cap`).
    pub core_cap: CoreCap,
    /// Cap Frame của object layer (nguồn sự thật PA/byte).
    pub obj_cap: CapId,
    /// Danh tính bên object layer: `(object_id << 16) | cap_index`.
    pub key: u64,
    /// PA nhãn của Frame (D2-66).
    pub pa: u64,
    /// `size_bits` (`12`/`21`/`30`).
    pub size_bits: u8,
}

/// Ghép `key` từ danh tính object layer: `object_id` (không tái dùng) ở **cao 32 bit**,
/// `CapId` **đầy đủ** (chỉ số ô **+** thế hệ ô — `KT-469b`) ở **thấp 32 bit**.
///
/// **Vì sao đổi từ 16 sang 32 bit** (`KT-469b`): `CapId` không còn là chỉ số 16 bit nữa — nó mang
/// thế hệ ô ở bit 16..31, nên bố cục `(obj << 16) | cap` cũ sẽ **trộn** thế hệ ô vào trường
/// `object_id` và làm mọi khoá hỏng sau lần tái chế ô cap đầu tiên. `u64` đủ chỗ cho cả hai.
pub const fn make_key(cap: CapId, object_id: u32) -> u64 {
    (object_id as u64) << 32 | cap as u64
}

/// Tách `key` thành `(cap, object_id)` — dùng để phát hiện cap đã chết/tái dùng chỉ số.
pub const fn decode_key(key: u64) -> (CapId, u32) {
    ((key & KEY_CAP_MASK) as CapId, (key >> 32) as u32)
}

/// **Quyết định + thi hành** một yêu cầu cấp Frame (bước **kernel-mediated** — D2-96; `memsrv`
/// U-mode chỉ là **policy façade**, chưa cài): kiểm **cap client gửi** (phải là `Untyped` còn
/// sống, có `RIGHT_WRITE`) rồi cấp Frame thật từ Untyped nguồn của object layer và dựng đại diện
/// trong core.
///
/// **Giới hạn có chủ đích (reviewer-kt67 #6)**: kiểm cap client là **quyền thao tác**, **không**
/// phải uỷ quyền/ngân sách — KT-67 **không** thi hành quota theo cap client (`CLIENT_TOKEN_BYTES`
/// trong TAP chỉ là cỡ nhãn của Untyped dựng cho test, không phải hạn mức được trừ). Ngân sách
/// thật của Frame là **cửa sổ PA của Untyped nguồn** (một allocator — `vifast-alloc`).
///
/// Lỗi **nguyên tử**: cap client sai ⇒ không cấp byte nào; core không dựng được đại diện ⇒
/// object layer được **rollback** (`revoke`) ngay, không để Frame mồ côi.
pub fn grant(client: CoreCap, source: CapId, size_bits: u8) -> Result<FrameGrant, MemError> {
    // 1) Quyền của **cap client gửi**: sai loại/thiếu `RIGHT_WRITE` ⇒ từ chối trước khi cấp.
    core_bridge::with_machine(|m| {
        let info = m.cap_info(client).map_err(MemError::Core)?;
        if info.ty != ObjType::Untyped {
            return Err(MemError::Core(KError::WrongObjectType));
        }
        if info.rights & RIGHT_WRITE == 0 {
            return Err(MemError::Core(KError::InsufficientRights));
        }
        Ok(())
    })?;
    // 2) **`KT-417k`** — Frame là object **của core** (`retype_vm_cap`): **một** chủ sở hữu
    //    byte/PA, **0** object đại diện, **0** khoá object layer mới. Cap Frame cấp ra phục vụ cả
    //    CSpace (chuyển cap qua IPC) lẫn truy vấn.
    let obj = aobj::layer();
    let cap = obj
        .retype(source, ObjKind::Frame, size_bits)
        .map_err(MemError::Obj)?;
    let pa = obj.frame_pa(cap).map_err(MemError::Obj)?;
    let bits = obj.frame_size_bits(cap).map_err(MemError::Obj)?;
    // Danh tính object của **chính** cap Frame (cùng nguồn với bảng cap core).
    let core_obj = core_bridge::with_machine(|m| m.cap_obj(cap)).map_err(MemError::Core)?;
    Ok(FrameGrant {
        core_obj,
        core_cap: cap,
        obj_cap: cap,
        // **B6 (`D2-267`)** — `key` nay là **`ObjId`** (danh tính object, không tái dùng), không
        // còn `(object_id << 16) | cap_index` của hai bảng danh tính.
        key: u64::from(core_obj),
        pa,
        size_bits: bits,
    })
}

/// Tra ngược **một chiều** `core obj → (cap object layer, pa, size_bits)` (D2-83).
///
/// `None` khi object không phải đại diện Frame, cap bên object layer đã chết, hoặc `object_id`
/// không khớp (chỉ số cap bị tái dùng) — fail-closed, không đoán.
pub fn resolve(core_obj: ObjId) -> Option<(CapId, u64, u8)> {
    // **`KT-417k`** — **một** cây: `Meta.ty = Frame` + `VmObjMeta.pa_off/size_bits` là nguồn
    // duy nhất (0 khoá object layer). Cap trả về là cap **gốc** của chính object đó (cùng object ⇒
    // cùng PA/size/mapping counts), nên chỗ dùng cũ không phải biết cây đã đổi chủ.
    let (pa, bits) = core_bridge::with_machine(|m| m.frame_by_obj(core_obj).ok())?;
    // **`KT-417k`** — trả **cap chính (A3) đang sống** của Frame, **không** sinh cap gốc mới:
    // cap mới sẽ làm `release` thấy "còn cap" và từ chối thu hồi (TAP 63 `released=1`).
    let cap = core_bridge::with_machine(|m| m.frame_primary_cap(core_obj).ok())?;
    Some((cap, pa, bits))
}

/// Trả Frame về allocator (revoke) — thứ tự **an toàn**: kiểm hết điều kiện có thể hỏng **trước**
/// mọi thay đổi, rồi `revoke` (object layer = nguồn sự thật Frame), cuối cùng đánh dấu đại diện
/// core chết. Lỗi giữa đường vì vậy **không** để lại "core đã chết object, Frame còn sống"
/// (reviewer-kt67 #6).
///
/// Caller phải `delete` mọi cap (core) trỏ tới object đại diện trước — giữ bất biến
/// `check_caps` "cap sống không trỏ object chết".
pub fn release(grant: FrameGrant) -> Result<(), MemError> {
    // **`KT-417k`** — hỏi **theo danh tính object**, không theo cap: sau khi cap được chuyển cho
    // client/TAP (rồi `delete`), `grant.obj_cap` có thể không còn sống, nhưng Frame vẫn phải thu
    // hồi được (đúng luồng "xoá cap trước, trả Frame sau" của TAP 61).
    let (maps, writes, execs) =
        core_bridge::with_machine(|m| m.frame_counts_by_obj(grant.core_obj))
            .map_err(MemError::Core)?;
    if maps != 0 || writes != 0 || execs != 0 {
        return Err(MemError::Obj(ObjError::HasChildren));
    }
    // Không còn cap nào trỏ Frame ⇒ trả byte/PA về Untyped (nguyên tử).
    core_bridge::with_machine(|m| m.drop_frame_obj(grant.core_obj)).map_err(MemError::Core)?;
    Ok(())
}

/// Ảnh chụp cửa sổ PA mà `memsrv`/TAP dùng để **đối chiếu** với object layer — view của
/// allocator Frame duy nhất, không phải allocator thứ hai.
pub fn budget(source: CapId) -> Option<FrameBudget> {
    aobj::layer().frame_budget(source).ok()
}

/// **`KT-417k`** — `(cap gốc **mới**, `ObjId`)` của object được mã hoá trong `key` — thay cặp
/// object **đại diện** + `root_cap` của đường **hai cây** bằng **object thật** trên **một** cây.
///
/// Vì sao cần: sau `KT-417k`, `Frame`/`VSpace` là object **của core** (`Meta.ty` + `VmObjMeta`),
/// nên không dựng "object đại diện" nữa. `key` vẫn là `(ObjId << 16) | cap` (khoá của
/// [`make_key`]) — `decode_key` cho lại cap gốc; nếu cap còn sống **và** đúng danh tính thì cấp
/// một cap **gốc mới** cho cùng object (đúng ngữ nghĩa `root_cap` cũ), nhờ vậy call site chỉ đổi
/// **một** dòng mà không đổi bất biến nào của TAP.
///
/// `None` ⇔ key hỏng/cap chết/danh tính lệch — fail-closed, không đoán.
/// **`KT-417k`** — `ObjId` của object **thật** sau `key` (danh tính, **chưa** cần cap) — thay
/// hẳn cặp "object đại diện + khoá" của đường hai cây: object đã tồn tại trên **một** cây, chỉ
/// cần tra danh tính rồi `root_cap(obj)` như cũ. `None` ⇔ key hỏng/cap chết/danh tính lệch.
pub fn real_obj(m: &crate::core_bridge::KernelMachine, key: u64) -> Option<ObjId> {
    let (cap, want) = decode_key(key);
    if m.cap_key(cap).ok()? != want {
        return None;
    }
    m.cap_obj(cap).ok()
}

pub fn real_cap(m: &mut crate::core_bridge::KernelMachine, key: u64) -> Option<(CapId, ObjId)> {
    let (cap, want) = decode_key(key);
    if m.cap_key(cap).ok()? != want {
        return None;
    }
    let obj = m.cap_obj(cap).ok()?;
    Some((m.root_cap(obj), obj))
}

/// Cấp key mới cho một Frame **đã có** (chỉ dùng cho test/chẩn đoán cap cũ): `None` nếu hỏng.
pub fn key_of(core_obj: ObjId) -> Option<u64> {
    // **`KT-417k`** — khoá bắc cầu **chính là** `ObjId` (một bảng danh tính).
    core_bridge::with_machine(|m| m.frame_by_obj(core_obj).ok()).map(|_| u64::from(core_obj))
}

// ---------------------------------------------------------------------------------------------
// KT-67a — invocation hẹp (D2-97): object layer thi hành, core giữ cap/quyền (D2-83)
// ---------------------------------------------------------------------------------------------

/// Số Untyped tối đa được đăng ký với bridge (memsrv giữ cap trực tiếp) — bảng tĩnh, không cấp
/// phát; mỗi entry là `(core ObjId, object-layer CapId)`.
pub const MAX_REGISTERED_UNTYPEDS: usize = 4;

static REG_OBJ: [AtomicU32; MAX_REGISTERED_UNTYPEDS] =
    [const { AtomicU32::new(0) }; MAX_REGISTERED_UNTYPEDS];
static REG_CAP: [AtomicU32; MAX_REGISTERED_UNTYPEDS] =
    [const { AtomicU32::new(0) }; MAX_REGISTERED_UNTYPEDS];
static REG_N: AtomicU32 = AtomicU32::new(0);

/// Đăng ký **một chiều** `core ObjId → cap Untyped của object layer` (D2-83): memsrv giữ cap
/// `Untyped` trong CSpace của nó; invocation `Untyped.Retype` chỉ chở `ObjId` của cap ấy qua
/// hook, nên bridge cần bảng này để biết **cap nào** bên object layer sở hữu byte.
///
/// Trả `false` khi bảng đầy hoặc `obj == 0` — không ghi đè entry cũ (fail-closed).
pub fn register_untyped(obj: ObjId, cap: CapId) -> bool {
    if obj == 0 {
        return false;
    }
    let n = REG_N.load(Ordering::Relaxed) as usize;
    if n >= MAX_REGISTERED_UNTYPEDS {
        return false;
    }
    REG_OBJ[n].store(obj, Ordering::Relaxed);
    REG_CAP[n].store(cap, Ordering::Relaxed);
    REG_N.store((n + 1) as u32, Ordering::Relaxed);
    true
}

/// **Thi hành** một invocation (KT-67a) trên object layer — arch cài [`vifast_core::syscall::
/// SyscallEnv::invoke`]. Core đã kiểm cap/quyền/loại; ở đây chỉ còn **danh sách trắng hẹp** và
/// biên object layer:
///
/// - `Untyped.Retype` (đợt 1): retype `Frame`/`PageTable`/`VSpace` từ cap Untyped **đã đăng ký**
///   của memsrv; trả `key` để core dựng object đại diện + cap (D2-83).
/// - `Frame.Map`/`Unmap` (đợt 2): map/gỡ **chính Frame** trong VSpace của cap phụ, qua
///   `ObjectLayer::map/unmap` + `sfence.vma` — không đọc/ghi PTE ở tầng khác.
///
/// Lỗi giữ **nguồn gốc** ([`MemError::Obj`]/[`MemError::Core`]) để TAP đọc đúng mã ABI.
/// **`KT-420c` (`D2-269` Q2)** — số mục của bảng `(TCB, entry_arg)` chờ áp ở lần vào U-mode kế
/// tiếp (bằng `MAX_PROCS` của `user.rs`, bảng tĩnh — không cấp phát).
const MAX_PENDING_ENTRY: usize = 8;

/// TCB của mục chờ (0 = trống).
static PENDING_ENTRY_TCB: [AtomicU32; MAX_PENDING_ENTRY] =
    [const { AtomicU32::new(0) }; MAX_PENDING_ENTRY];
/// `entry_arg` chờ của mục (giá trị `a0` của ảnh mới).
static PENDING_ENTRY_ARG: [AtomicU64; MAX_PENDING_ENTRY] =
    [const { AtomicU64::new(0) }; MAX_PENDING_ENTRY];
/// Số mục đã dùng.
static PENDING_ENTRY_N: AtomicU32 = AtomicU32::new(0);

/// Ghi nhận `entry_arg` của `Tcb.Exec` cho `tcb` (`D2-269` Q2: arch giữ, nạp `a0` ở lần vào
/// U-mode kế tiếp). Trùng `tcb` ⇒ **thay** giá trị cũ (lượt `exec` sau thắng); bảng đầy ⇒
/// ghi đè mục cuối (fail-open có chủ đích: `entry_arg` là tiện ích, ảnh đã nạp xong).
pub fn set_pending_entry_arg(tcb: ObjId, arg: u64) {
    let n = PENDING_ENTRY_N.load(Ordering::Relaxed) as usize;
    let mut index = 0usize;
    while index < n.min(MAX_PENDING_ENTRY) {
        if PENDING_ENTRY_TCB[index].load(Ordering::Relaxed) == tcb {
            PENDING_ENTRY_ARG[index].store(arg, Ordering::Release);
            return;
        }
        index += 1;
    }
    let slot = if n < MAX_PENDING_ENTRY {
        PENDING_ENTRY_N.store((n + 1) as u32, Ordering::Relaxed);
        n
    } else {
        MAX_PENDING_ENTRY - 1
    };
    PENDING_ENTRY_TCB[slot].store(tcb, Ordering::Relaxed);
    PENDING_ENTRY_ARG[slot].store(arg, Ordering::Release);
}

/// `entry_arg` **đang chờ** của `tcb` (không tiêu thụ) — dùng cho TAP đối chiếu.
pub fn pending_entry_arg(tcb: ObjId) -> Option<u64> {
    let n = PENDING_ENTRY_N.load(Ordering::Relaxed) as usize;
    let mut index = 0usize;
    while index < n.min(MAX_PENDING_ENTRY) {
        if PENDING_ENTRY_TCB[index].load(Ordering::Relaxed) == tcb {
            return Some(PENDING_ENTRY_ARG[index].load(Ordering::Acquire));
        }
        index += 1;
    }
    None
}

/// **Tiêu thụ** `entry_arg` của `tcb` — lấy một lần rồi xoá mục (chỉ áp cho **một** lần vào
/// U-mode; lượt sau không thấy tham số cũ).
pub fn take_pending_entry_arg(tcb: ObjId) -> Option<u64> {
    let n = PENDING_ENTRY_N.load(Ordering::Relaxed) as usize;
    let mut index = 0usize;
    while index < n.min(MAX_PENDING_ENTRY) {
        if PENDING_ENTRY_TCB[index].load(Ordering::Relaxed) == tcb {
            PENDING_ENTRY_TCB[index].store(0, Ordering::Relaxed);
            return Some(PENDING_ENTRY_ARG[index].load(Ordering::Acquire));
        }
        index += 1;
    }
    None
}

pub fn invoke(op: InvokeOp) -> Result<InvokeOutcome, MemError> {
    // **`KT-417k` (`D2-268` mục 2)** — **unreachable** trên ảnh riscv64: `UserMemAccess::arch_vm()`
    // trả `Some(...)` nên **cả sáu** phép VM đi thẳng `invoke_vm` trên **cùng** cây Cap/MDB
    // (`retype_vm_cap`/`vm_map`/`vm_unmap`/`vm_pt_map`/`vm_pt_unmap`/`revoke_with_vm`) — không
    // qua hook object layer, không dựng object đại diện.
    //
    // Giữ hàm **fail-closed** thay vì xoá: nó là hợp đồng của `SyscallEnv::invoke`, và ở đây
    // **không được** gọi `with_machine` (hàm chạy **bên trong** vùng găng của
    // `with_machine` ⇒ tự deadlock `IrqMcsLock`, D2-238). Nền tảng nào chưa nối `arch_vm` thì
    // vẫn đi đường cũ của core, không tới đây.
    // **`KT-420c` (`D2-269` Q2/Q3)** — `Tcb.Exec` (method 16): core đã **nạp xong** ảnh (cấp
    // Frame + map trên cây core) và gọi hook này đúng **một** lần khi có `entry_arg`
    // (`length = 3`). Arch chỉ còn **giữ** `entry_arg` cho lần vào U-mode kế tiếp của TCB
    // (`exec_frame` áp vào `a0`) rồi **xác nhận** `entry` (`args[0]`, chính `TcbData.entry`) —
    // không chạm `Machine`/không lấy khoá (đang trong vùng găng `with_machine`, D2-238).
    if op.ty == vifast_core::ObjType::Tcb && op.method == TCB_EXEC {
        set_pending_entry_arg(op.obj, op.args[1]);
        return Ok(InvokeOutcome::Value(op.args[0]));
    }
    let _ = op;
    Err(MemError::Core(KError::NotSupported))
}

/// Trả object vừa retype về object layer khi core không dựng nổi đại diện (bảng cap đầy) —
/// best-effort, giữ nguyên tử của `Untyped.Retype`.
pub fn release_key(key: u64) {
    // Như [`invoke`]: rollback của `Untyped.Retype` trên ảnh riscv64 do **core** làm
    // (`retype_vm_cap` nguyên tử — lỗi thì chưa cấp gì), nên không còn object layer thứ hai để
    // trả. Giữ chữ ký cho hợp đồng `SyscallEnv::release_object`; **không** mở khoá lồng.
    let _ = key;
}
