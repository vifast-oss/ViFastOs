// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-74** — `Stop` + `run_task`: vòng chạy một tác vụ U-mode (KT-65), tách khỏi
//! [`crate::user`] để giữ luật cấu trúc **R1** (≤ 1.500 dòng/tệp).
//!
//! **KT-280** — thêm [`apply_ipc_return`]: nửa thứ hai của hợp đồng **resume** sau một syscall
//! chặn (`Call`/`Recv`), cùng lý do R1 (tệp này giữ phần "chạy/resume tác vụ" của `user`).
//!
//! Ngữ nghĩa **không** đổi: `crate::user::enter_loaded` vẫn là nơi hạ `sret` và ghi loại/mã dừng
//! vào static của `user`; tệp này chỉ **dịch** chúng thành [`Stop`] cho scheduler của ảnh test.
//! `user` tái xuất [`Stop`]/[`run_task`] nên mọi ảnh test giữ nguyên đường dẫn cũ.

use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use vifast_core::{ObjId, TcbState};
use vifast_plat_riscv64_logic::trap::TrapFrame;

use crate::init_pages::LoadedInit;
use crate::user;

/// **KT-280** — nạp `a0..a6` của trapframe từ **vùng nhận IPC** của TCB `tcb` (message vừa được
/// core giao) — nửa thứ hai của hợp đồng resume sau một syscall **chặn**.
///
/// # Vì sao cần
///
/// `Call`/`Recv` chặn trong core (`BlockedOnReply`/`BlockedOnRecv`) rồi được đánh thức khi message
/// tới: lúc đó `dispatch` đã trả `Switched`, nên **không** có `SyscallReturn` nào được ghi vào
/// trapframe. Khi scheduler resume tác vụ, kết quả syscall phải lấy từ **cùng** nguồn mà
/// `vifast_core::syscall::received` dùng cho đường không chặn: `Machine::tcb_ipc_area` (D2-83 —
/// core sở hữu message, arch chỉ đọc).
///
/// Bố cục trả về đúng `spec/abi.toml`: `a0 = error` (0 = OK), `a1 = value` (số MR), `a2 =
/// MessageInfo` đã đóng gói, `a3..a6 = MR0..MR3`. Trả `false` ⇔ TCB chưa nhận message nào (không
/// ghi gì vào trapframe).
pub fn apply_ipc_return(tf: &mut TrapFrame, tcb: ObjId) -> bool {
    // **`KT-850`** — cờ nợ trong khe preempt được tiêu ngay tại đây (một lần áp cho một lần
    // resume, dù đường resume là lượt riêng hay `switch_to`).
    crate::user::preempt::clear_ipc_pending(tcb);
    // **KT-857** (`D2-389`) — TCB vừa hết hạn `RecvTimeout`: trả `a0 = Timeout (16)`,
    // `a1..a6 = 0` **một lần**; message/Notification thắng deadline thì cờ này không được đặt
    // nên nhánh dưới vẫn giao message như cũ. Kiểm **trước** `notif`/`ipc_area` để không lộ
    // payload cũ của message trước.
    let timed_out = crate::core_bridge::with_machine(|m| m.take_tcb_timeout(tcb).unwrap_or(false));
    if timed_out {
        for index in 0..7 {
            tf.set_arg(index, 0);
        }
        tf.set_arg(0, vifast_core::KError::Timeout.id() as u64);
        return true;
    }
    // **`KT-474c`** (`D2-327`) — **Notification trước, IPC area sau**: payload `(word, badge)` chỉ
    // có ở `tcb.notif` khi TCB vừa được đánh thức **bởi ngắt**. Vùng nhận IPC có thể còn
    // `info`/MR **cũ** của message Endpoint trước đó (đo thật: `netsrv` gọi `ns.register` rồi chờ
    // ngắt ⇒ `area.info` còn stale ⇒ nhánh Endpoint nuốt mất badge, driver thấy `(0,0)` và rơi về
    // poll). Đọc `notif` trước không đổi đường Endpoint: `tcb.notif` chỉ `Some` sau
    // `notification_signal` giao cho **chính** TCB này (`deliver_notification`).
    let notif = crate::core_bridge::with_machine(|m| m.take_tcb_notification(tcb).ok().flatten());
    if let Some(value) = notif {
        tf.set_arg(0, 0);
        tf.set_arg(1, value.word);
        tf.set_arg(2, 0);
        tf.set_arg(3, value.word);
        tf.set_arg(4, value.badge);
        return true;
    }
    let area = crate::core_bridge::with_machine(|m| m.tcb_ipc_area(tcb).ok());
    if let Some(area) = area {
        if let Some(info) = area.info {
            tf.set_arg(0, 0);
            tf.set_arg(1, u64::from(info.length()));
            tf.set_arg(2, info.pack());
            for index in 0..4 {
                tf.set_arg(3 + index, area.mr(index).unwrap_or(0));
            }
            // **KT-282** — MR4..MR63 của message vừa nhận phải ghi vào **IPC buffer** của tác vụ
            // (VA đã bind bằng `Tcb.Configure` tham số `ipc_buffer?`). Ở đây `satp` = **root
            // kernel** (hàm này chạy sau `enter_loaded`), nên **không** ghi trực tiếp được: đặt cờ
            // để `enter_loaded` ghi ngay sau khi chuyển sang root user (một lần, đúng lúc). Message
            // ≤ 4 MR ⇒ không chạm gì.
            crate::ipc_buffer::request_write(tcb);
            return true;
        }
    }
    false
}

/// Vì sao một lượt [`run_task`] trả về S-mode.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stop {
    /// Tác vụ gọi `Exit` (syscall 14). `code` = mã thoát.
    Exit { code: u64 },
    /// Tác vụ gọi `Yield` (syscall 8) — điểm nhường CPU của scheduler.
    Yield,
    /// Tác vụ chặn trong core (không dùng ở KT-65; giữ để không panic).
    Blocked(TcbState),
    /// Tác vụ gọi `DebugHalt` (13).
    Halt { code: u64 },
    /// Tác vụ U-mode **fault VM** trong pha pager (KT-70): trapframe giữ `sepc` để **chạy lại**
    /// instruction sau khi pager map trang; chi tiết qua `crate::user::pager_fault`.
    Fault,
    /// **`KT-471`** (`D2-321`) — tác vụ bị **cắt lượt thật** vì cạn budget `SchedContext` ngắt
    /// timer (`preempt_u_count`): trapframe đã lưu ở [`crate::user::saved_tf`], TCB đã `Ready`
    /// trong core. Scheduler S-mode cấp lượt lại ở vòng sau — **không** phải `Exit`/`Fault`.
    Preempt,
}

/// Tên trạng thái TCB ổn định cho log/TAP (không in `{:?}` có số hart).
///
/// **KT-314** — chuyển từ `user.rs` sang đây để `user.rs` giữ trần R1 1.500 dòng (cùng lý do tệp
/// này được tách khỏi `user` ở KT-74/KT-280); hành vi **không** đổi.
/// **`KT-472`** — `pub` (không chỉ `pub(crate)`): pager của ảnh sản phẩm
/// (`kbin-riscv64/src/proc_pager.rs`) in trạng thái TCB từ **cùng** một nguồn tên.
pub fn tcb_state_name(state: TcbState) -> &'static str {
    match state {
        TcbState::Inactive => "Inactive",
        TcbState::Ready => "Ready",
        TcbState::Running { .. } => "Running",
        TcbState::BlockedOnSend { .. } => "BlockedOnSend",
        TcbState::BlockedOnRecv { .. } => "BlockedOnRecv",
        TcbState::BlockedOnReply { .. } => "BlockedOnReply",
        TcbState::BlockedOnNotification { .. } => "BlockedOnNotification",
        TcbState::BlockedOnAddress { .. } => "BlockedOnAddress",
        TcbState::Sleeping { .. } => "Sleeping",
        TcbState::Stopping => "Stopping",
        TcbState::Dead => "Dead",
    }
}

/// Dịch `(loại, mã)` do `on_u_exception` ghi thành [`Stop`] — cùng bảng số như trước KT-74.
fn decode(kind: u32, code: u64) -> Stop {
    match kind {
        1 => Stop::Exit { code },
        2 => Stop::Yield,
        3 => Stop::Blocked(TcbState::Inactive),
        4 => Stop::Halt { code },
        5 => Stop::Fault,
        // **`KT-471`** — bị cắt lượt vì cạn budget (không phải lỗi, không phải kết thúc).
        6 => Stop::Preempt,
        _ => Stop::Blocked(TcbState::Inactive),
    }
}

// ---------------------------------------------------------------------------------------------
// KT-314 — `Tcb.Resume`: core **giao** `TcbData.entry`, arch **ghi `sepc`** (D2-83)
// ---------------------------------------------------------------------------------------------

/// TCB đang chờ nạp `sepc` — `u32::MAX` = không có (cùng khuôn `user::CORE_TCB`).
static RESUME_TCB: AtomicU32 = AtomicU32::new(u32::MAX);
/// Điểm vào (`TcbData.entry`) mà `Tcb.Resume` đã giao cho arch.
static RESUME_PC: AtomicU64 = AtomicU64::new(0);

/// **KT-314** — `Tcb.Resume` vừa chuyển `tcb` sang `Running`: giữ `entry` để lần vào U-mode **kế
/// tiếp** của **đúng** TCB đó nạp vào `sepc`.
///
/// Vì sao phải chờ: `Resume` là invocation của **tác vụ giám sát** (caller), không phải của tác
/// vụ đích — `sepc` của đích chỉ ghi được lúc scheduler `sret` vào nó. Core **không** ghi CSR
/// (D2-83) nên nó gọi hook `SyscallEnv::tcb_resume`, hook này chỉ **giữ** giá trị; [`run_task`]
/// tiêu thụ ở lượt chạy kế tiếp (một lần — `take` xoá).
pub(crate) fn arm_resume_pc(tcb: ObjId, entry: u64) {
    RESUME_PC.store(entry, Ordering::Release);
    RESUME_TCB.store(tcb, Ordering::Release);
}

/// Lấy + **xoá** điểm vào đã chờ cho `tcb` (`None` = không có, hoặc đang chờ TCB khác).
fn take_resume_pc(tcb: ObjId) -> Option<u64> {
    if RESUME_TCB.load(Ordering::Acquire) != tcb {
        return None;
    }
    RESUME_TCB.store(u32::MAX, Ordering::Release);
    Some(RESUME_PC.swap(0, Ordering::AcqRel))
}

/// **KT-314** — nạp `sepc` từ `TcbData.entry` nếu `Tcb.Resume` đã chờ đúng TCB đang chạy.
///
/// Đây là chỗ **duy nhất** biến `TcbData.entry` thành `sepc` — không có đường thứ hai (rig
/// **không** đặt `tf.sepc` cho tác vụ được resume: nó để `0`, nên nếu hook không nạp thì tác vụ
/// fault ở `0` và TAP đỏ).
fn apply_resume_pc(tf: &mut TrapFrame) {
    let Some(tcb) = user::core_tcb() else {
        return;
    };
    if let Some(pc) = take_resume_pc(tcb) {
        tf.sepc = pc;
    }
}

// ---------------------------------------------------------------------------------------------
// KT-320 — `Tcb.Configure` `vspace?`: core **giao** danh tính VSpace, arch **chọn root `satp`**
//
// **KT-325** — hai bảng **theo TCB** (trước KT-325 là hai static toàn cục: hai TCB cấu hình
// khác nhau **đè** lẫn nhau; giá trị đọc được là "lần áp gần nhất", không phải "của TCB này" —
// nợ §9.1/§9.4 của `JOURNAL/kt320-vspace.md`).
// ---------------------------------------------------------------------------------------------

/// Số khe của **hai** bảng dưới — **trần rõ ràng**: `user::MAX_PROCS` (6) ô tác vụ U-mode + 2 khe
/// dự phòng, đủ cho mọi tác vụ của một ảnh có khe riêng. Bảng **tràn** ⇒ **fail-closed**: không
/// ghi đè lên TCB khác (`arm_vspace` trả `false`; `vspace_applied` trả `None` — TAP đỏ, không
/// xanh oan). Không cấp phát động, không đụng `Machine` (pin D2-84 không đổi).
const VSPACE_SLOTS: usize = user::MAX_PROCS + 2;

/// Một khe **đang chờ** áp `VSpace` cho `tcb` (`tcb == 0` = khe rỗng).
///
/// Vì sao phải chờ: `Configure` là invocation của **tác vụ giám sát** (caller), không phải của
/// tác vụ đích — `satp` của đích chỉ ghi được lúc scheduler `sret` vào nó. Core **không** ghi CSR
/// (D2-83) nên hook `SyscallEnv::tcb_vspace` chỉ **giữ** `(tcb, obj)`; [`run_task`] **tiêu thụ**
/// ở lượt chạy kế tiếp của **đúng** TCB (một lần — `take` xoá). Khe khoá theo **TCB**, nên hai
/// TCB cùng chờ **không** đè nhau.
struct VspaceArm {
    tcb: AtomicU32,
    obj: AtomicU32,
}

impl VspaceArm {
    /// **`KT-685`** — `const fn` thay `const EMPTY` (hằng `Self` chứa `Atomic*` bị clippy
    /// `declare_interior_mutable_const` ở lượt lint `--features user`); giá trị khởi tạo y nguyên.
    const fn empty() -> Self {
        Self {
            tcb: AtomicU32::new(0),
            obj: AtomicU32::new(0),
        }
    }
}

/// Một khe **đã áp** — bằng chứng cho TAP/rig, **không** phải API sản phẩm: `tcb` khoá khe,
/// `obj != 0` = lần áp gần nhất **của đúng TCB đó** (`root`/`asid`/`khop` là kết quả giải danh
/// tính lúc áp). Trước KT-325 đây là **một** static toàn cục ⇒ hai TCB đọc ra **cùng** giá trị.
struct VspaceApplied {
    tcb: AtomicU32,
    obj: AtomicU32,
    root: AtomicU64,
    asid: AtomicU32,
    khop: AtomicU32,
}

impl VspaceApplied {
    /// **`KT-685`** — `const fn` thay `const EMPTY` cùng lý do [`VspaceArm::empty`].
    const fn empty() -> Self {
        Self {
            tcb: AtomicU32::new(0),
            obj: AtomicU32::new(0),
            root: AtomicU64::new(0),
            asid: AtomicU32::new(0),
            khop: AtomicU32::new(0),
        }
    }
}

/// Khe **chờ** áp `VSpace` (khoá theo TCB).
static VSPACE_ARM: [VspaceArm; VSPACE_SLOTS] = [const { VspaceArm::empty() }; VSPACE_SLOTS];
/// Khe **bản ghi** "VSpace đã áp" (khoá theo TCB) — bằng chứng TAP/rig.
static VSPACE_APPLIED: [VspaceApplied; VSPACE_SLOTS] =
    [const { VspaceApplied::empty() }; VSPACE_SLOTS];

/// **KT-320** — `Tcb.Configure` vừa ghi `TcbData.vspace` cho `tcb`: giữ **danh tính** object để
/// lần vào U-mode **kế tiếp** của **đúng** TCB đó chọn root `satp` từ nó.
///
/// **KT-325** — `vspace == 0` ⇔ **xoá** (`Tcb.Configure` với CPTR rỗng): huỷ khe **chờ** của
/// `tcb` **và** quên bản ghi "đã áp" của nó — nếu không, lượt vào U-mode kế tiếp vẫn dùng `satp`
/// của VSpace cũ trong khi core đã về "dùng VSpace của ảnh đã nạp".
///
/// Trả `true` ⇔ đã giữ được (hook của `SyscallEnv`); bảng **tràn** ⇒ `false` (fail-closed).
pub(crate) fn arm_vspace(tcb: ObjId, vspace: ObjId) -> bool {
    if tcb == 0 {
        return false;
    }
    if vspace == 0 {
        for slot in VSPACE_ARM.iter() {
            if slot.tcb.load(Ordering::Acquire) == tcb {
                slot.obj.store(0, Ordering::Release);
                slot.tcb.store(0, Ordering::Release);
            }
        }
        forget_applied(tcb);
        return true;
    }
    // Cùng TCB đã có khe chờ ⇒ **ghi đè giá trị của chính nó** (Configure hai lần liên tiếp).
    for slot in VSPACE_ARM.iter() {
        if slot.tcb.load(Ordering::Acquire) == tcb {
            slot.obj.store(vspace, Ordering::Release);
            return true;
        }
    }
    for slot in VSPACE_ARM.iter() {
        if slot
            .tcb
            .compare_exchange(0, tcb, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            slot.obj.store(vspace, Ordering::Release);
            return true;
        }
    }
    false
}

/// Lấy + **xoá** `VSpace` đã chờ cho **đúng** `tcb` (`None` = không có khe chờ của TCB này).
fn take_vspace(tcb: ObjId) -> Option<ObjId> {
    for slot in VSPACE_ARM.iter() {
        if slot.tcb.load(Ordering::Acquire) == tcb {
            let obj = slot.obj.swap(0, Ordering::AcqRel);
            slot.tcb.store(0, Ordering::Release);
            return if obj == 0 { None } else { Some(obj) };
        }
    }
    None
}

/// Ghi bản ghi "VSpace đã áp" cho `tcb` (ghi đè bản ghi **của chính nó**, không đụng TCB khác).
fn record_applied(tcb: ObjId, obj: ObjId, root: u64, asid: u16, khop: bool) {
    for slot in VSPACE_APPLIED.iter() {
        if slot.tcb.load(Ordering::Acquire) == tcb {
            write_applied(slot, obj, root, asid, khop);
            return;
        }
    }
    for slot in VSPACE_APPLIED.iter() {
        if slot
            .tcb
            .compare_exchange(0, tcb, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            write_applied(slot, obj, root, asid, khop);
            return;
        }
    }
    // Bảng đầy ⇒ **fail-closed**: KHÔNG ghi đè khe của TCB khác (bản ghi cũ của TCB này, nếu có,
    // vẫn là sự thật của lần áp trước; không có thì `vspace_applied` trả `None` → TAP đỏ).
}

/// Ghi một khe `VspaceApplied` — `obj` ghi **cuối** (cờ "có bản ghi" của khe).
fn write_applied(slot: &VspaceApplied, obj: ObjId, root: u64, asid: u16, khop: bool) {
    slot.root.store(root, Ordering::Release);
    slot.asid.store(u32::from(asid), Ordering::Release);
    slot.khop.store(u32::from(khop), Ordering::Release);
    slot.obj.store(obj, Ordering::Release);
}

/// Quên bản ghi "đã áp" của `tcb` (đường **xoá** `vspace?`).
fn forget_applied(tcb: ObjId) {
    for slot in VSPACE_APPLIED.iter() {
        if slot.tcb.load(Ordering::Acquire) == tcb {
            slot.obj.store(0, Ordering::Release);
            slot.root.store(0, Ordering::Release);
            slot.asid.store(0, Ordering::Release);
            slot.khop.store(0, Ordering::Release);
            slot.tcb.store(0, Ordering::Release);
        }
    }
}

/// **KT-320** (API **KT-325**: tra **theo TCB**) — `(obj, root_pa, asid, match)` của lần **tiêu
/// thụ** `vspace?` **của đúng `tcb`**; `None` = TCB này chưa được áp lần nào (hoặc đã bị **xoá**).
///
/// Đây là bằng chứng TAP/rig, **không** phải API sản phẩm. Trước KT-325 hàm không nhận `tcb` và
/// trả "lần áp gần nhất" của **toàn cục** ⇒ hai TCB khác nhau đọc ra **cùng** một giá trị.
pub fn vspace_applied(tcb: ObjId) -> Option<(ObjId, u64, u16, bool)> {
    for slot in VSPACE_APPLIED.iter() {
        if slot.tcb.load(Ordering::Acquire) != tcb {
            continue;
        }
        let obj = slot.obj.load(Ordering::Acquire);
        if obj == 0 {
            return None;
        }
        return Some((
            obj,
            slot.root.load(Ordering::Acquire),
            slot.asid.load(Ordering::Acquire) as u16,
            slot.khop.load(Ordering::Acquire) != 0,
        ));
    }
    None
}

/// **KT-320** — giải `ObjId` của `VSpace` thành `(root_pa, asid)` — **một** cây Cap/MDB.
///
/// **`KT-417k`** (`D2-268` mục 2) — bỏ hẳn khoá object layer: `VSpace` nay là object **của core**
/// (`Meta.ty = VSpace` + `VmObjMeta.root/asid`), nên `vspace_root_and_asid_by_obj(obj)` trả root
/// PA/ASID từ **cùng** bảng VM mà động cơ map/unmap dùng. Không còn bảng danh tính thứ hai, không
/// còn "0 split-brain". `None` = object đã chết/không phải `VSpace` ⇒ fail-closed.
fn resolve_vspace(obj: ObjId) -> Option<(u64, u16)> {
    crate::core_bridge::with_machine(|m| m.vspace_root_and_asid_by_obj(obj).ok())
}

/// **KT-320** — chọn root `satp` cho lượt vào U-mode **kế tiếp** từ `TcbData.vspace` (đã giao
/// qua hook `SyscallEnv::tcb_vspace`).
///
/// Trả `Some((root_pa, asid))` ⇔ TCB đang chạy có `vspace?` đã cấu hình **và** root của nó khớp
/// root của ảnh đã nạp (`loaded.root`) — khi đó `satp` lấy **từ VSpace của TCB**, không phải từ
/// `loaded`. Lệch root ⇒ `None` + cờ `match=0`: **từ chối** vào U-mode (fail-closed) vì ảnh
/// chưa được map vào VSpace khác (`Frame.Map` vào VSpace mới **ngoài phạm vi** KT-320) — chạy
/// tiếp sẽ fault ngay ở byte đầu tiên.
///
/// **KT-325**: khe **chờ** khoá theo **TCB** ⇒ hai TCB cùng chờ hai VSpace khác nhau thì mỗi lượt
/// chạy tiêu thụ **đúng** giá trị của nó. Bản ghi "đã áp" cũng ghi **theo TCB**
/// ([`record_applied`]).
fn apply_vspace(loaded: &LoadedInit) -> VspaceChoice {
    let Some(tcb) = user::core_tcb() else {
        return VspaceChoice::None;
    };
    let Some(obj) = take_vspace(tcb) else {
        return VspaceChoice::None;
    };
    let Some((root, asid)) = resolve_vspace(obj) else {
        // Danh tính object không giải được (đã chết/không phải VSpace) ⇒ fail-closed.
        record_applied(tcb, obj, 0, 0, false);
        return VspaceChoice::Refuse;
    };
    let khop = root == loaded.root;
    record_applied(tcb, obj, root, asid, khop);
    if khop {
        VspaceChoice::Use(root, asid)
    } else {
        VspaceChoice::Refuse
    }
}

/// **KT-320** — kết quả [`apply_vspace`]: không có `vspace?` / dùng root của VSpace đã cấu hình /
/// **từ chối** vào U-mode (root lệch ảnh đã nạp hoặc danh tính không giải được).
enum VspaceChoice {
    None,
    Use(u64, u16),
    Refuse,
}

/// Chạy một tác vụ U-mode từ `loaded` với trapframe `tf` (đã có `sepc`/`sp`/regs). Trả về khi
/// tác vụ `Yield`/`Exit` (đa nhiệm) hoặc `DebugHalt`; `tf` **không** bị sửa tại chỗ — bản mới
/// nằm ở [`user::saved_tf`].
///
/// **KT-314**: trước khi `sret`, nạp `sepc` từ `TcbData.entry` nếu `Tcb.Resume` đã chờ TCB này
/// ([`apply_resume_pc`]) — mọi ảnh đi qua đây nên không có đường "resume nửa vời".
///
/// **KT-320**: nếu TCB này có `vspace?` đã cấu hình ([`apply_vspace`]), root `satp` lấy **từ
/// VSpace của TCB**; root lệch root ảnh đã nạp ⇒ **không** vào U-mode (fail-closed, trả
/// `Stop::Blocked` — cùng mã dừng của nhánh `Switched`).
pub fn run_task(loaded: &LoadedInit, tf: &mut TrapFrame) -> Stop {
    apply_resume_pc(tf);
    let root = match apply_vspace(loaded) {
        VspaceChoice::None => None,
        VspaceChoice::Use(root, asid) => Some((root, asid)),
        // `vspace?` đã cấu hình nhưng root lệch ảnh đã nạp (hoặc danh tính không giải được) ⇒
        // **không** vào U-mode: chạy tiếp sẽ fault ở byte đầu tiên vì ảnh chưa được map vào
        // VSpace đó (`Frame.Map` vào VSpace mới ngoài phạm vi KT-320).
        VspaceChoice::Refuse => return Stop::Blocked(TcbState::Inactive),
    };
    // **`KT-850`** — TCB **chủ lượt** (ghim lại: `switch_to` có thể đổi `core_tcb()` giữa trap).
    let turn_tcb = user::core_tcb();
    // **`KT-471`** — đăng ký khe U-mode (slot/tcb/root/asid) **trước** `sret`: handler timer cần
    // root `satp` của TCB kế để đổi ngữ cảnh ngay trong trap. `root/asid` là **cùng** giá trị
    // `enter_loaded_with_root` sẽ dùng (VSpace của TCB nếu có, ngược lại root ảnh đã nạp).
    if let Some(tcb) = turn_tcb {
        let (root_pa, asid) = match root {
            Some(pair) => pair,
            None => (loaded.root, loaded.asid),
        };
        crate::user::preempt::register(user::active_slot(), tcb, root_pa, asid);
    }
    user::enter_loaded_with_root(loaded, tf, root);
    // **`KT-850`** (`DM-17`) — `enter_loaded_with_root` có thể trở về vì **tác vụ khác** đã dừng
    // trong trap (timer cắt lượt chủ rồi `switch_to` sang tác vụ kế, tác vụ đó `Yield`/chặn/…).
    // Frame/stop đó không thuộc lượt này: park nó cho lượt riêng của tác vụ kia và khôi phục
    // frame/danh tính của **chủ lượt**; lượt này kết thúc bằng `Stop::Preempt` (đúng ngữ nghĩa
    // "chủ bị timer cắt lượt"). Không gán frame tác vụ khác vào `Task.tf` (fault `Execute` dưới
    // VSpace lệch) và không để stop của tác vụ kia bị xử lý như của chủ.
    if let Some(me) = turn_tcb {
        if user::stop_tcb() != Some(me) {
            crate::user::preempt::hand_back(me);
            return Stop::Preempt;
        }
    }
    decode(user::stop_kind(), user::stop_code())
}

/// **`KT-850`** (`DM-17`) — nhận stop đã park của `tcb` (tác vụ bị `switch_to` chuyển vào giữa
/// lượt `run_task` của tác vụ khác) kèm frame mới nhất của nó, để scheduler xử lý ở **lượt
/// riêng** của chính `tcb` (trước khi xét `Ready`). `None` ⇔ không có stop đang chờ.
pub fn take_parked_stop(tcb: ObjId) -> Option<(Stop, TrapFrame)> {
    let (kind, code, frame) = crate::user::preempt::take_parked(tcb)?;
    Some((decode(kind, code), frame))
}

// ---------------------------------------------------------------------------------------------
// **KT-322** — hai helper nhỏ **dời** từ `user.rs` sang đây để giữ **R1** (≤ 1.500 dòng,
// AGENTS §4). Hành vi **không** đổi một byte: `is_kernel_addr` là phép so dải thuần, `kernel_ctx_sp`
// đọc `USER_KERNEL_CTX[1]` do asm khai trong `user.rs` (cùng một symbol `.bss` — khai `extern`
// lần hai trong crate là hợp lệ và trỏ đúng chỗ).

/// Địa chỉ trong vùng ảnh kernel (identity 2 MiB đầu) — dùng cho bằng chứng `kernel_addr` của
/// fault cách ly. Không phải kiểm an ninh (an ninh do PTE `U=0` quyết định).
pub(crate) fn is_kernel_addr(addr: u64) -> bool {
    (crate::mmu::KERNEL_PHYS_BASE..crate::mmu::KERNEL_PHYS_BASE + 0x0020_0000).contains(&addr)
}

/// `sp` kernel đã lưu lúc vào U-mode (dùng làm `sp` tạm trước khi `user_exit_resume` nạp lại).
pub(crate) fn kernel_ctx_sp() -> u64 {
    // **`KT-473b`** — `USER_KERNEL_CTX` là **theo hart** (`.perhart`): chọn khe của hart đang chạy
    // (`tp` đã là hart id kernel ở mọi cửa vào — xem `smp::hart_index`), rồi đọc phần tử `sp`.
    // SAFETY: asm `user_enter` định nghĩa symbol; chỉ đọc phần tử `sp` của khe hart này sau khi
    // `user_enter` đã ghi (cùng hart, cùng luồng trap).
    unsafe { USER_KERNEL_CTX[crate::smp::hart_index()][1] }
}

extern "C" {
    /// **`KT-473b`** — ngữ cảnh kernel **theo hart** (`.perhart`, `MAX_HARTS` khe × 128 B).
    static USER_KERNEL_CTX: [[u64; 16]; vifast_plat_common::smp::MAX_HARTS];
}
