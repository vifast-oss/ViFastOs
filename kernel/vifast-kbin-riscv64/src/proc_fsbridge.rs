// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-741`** (`DM-16`, G3) — rig **`proc_fsbridge`**: nạp `fsbridge_qemu.elf` vào **ô tác
//! vụ cuối** (`SLOT` = **11**, `user::MAX_PROCS` = 12 trên `profile-general`) và chuyển lượt
//! nó trong vòng chạy chính như `termsrv`.
//!
//! `fsbridge` là tiến trình thường trú **dịch** giữa hai đường: dòng text `#fsreq …` từ
//! `shell` (forwarder `shell_fsbridge`, `Call` ô gốc **58**) → `FilesService`
//! (`vifast-gateway-core`, `fs.vidl` 10 method) qua `FS_EP`; reply text `# fsreply/…`
//! quay về console qua `term.vidl` (`put`) để hub host nạp bằng
//! `ingest_guest_fs_listing/content`. Toàn bộ ngữ nghĩa nằm ở chương trình U-mode
//! (`user/programs/fsbridge_qemu.rs`); tệp này chỉ **chính sách nền tảng** (cspace + cap).
//!
//! # Cspace riêng của `fsbridge` (khớp `fsbridge_qemu.rs`)
//!
//! | ô | cap |
//! |---:|---|
//! | 7 | copy `ep::FS` từ cnode gốc (chỉ khi có cap — vẫn nạp khi vắng, Call tự lỗi có tên) |
//! | 8 | copy ô gốc 53 (`termsrv` — đường `term.put` reply) |
//! | 9 | `Endpoint` dịch vụ (kernel copy sang gốc ô **58** cho `shell`) |
//! | 10 | `Tcb` self |
//! | 20 | `CNode` self |
//! | 29 | `Reply` |
//! | 30 | `SchedContext` |
//! | 35 | `VSpace` self |
//! | 44 | `Frame` 4 KiB data (buffer cap `fs.vidl` + vùng `put`) |
//! | 45 | `Frame` IPC buffer |
//! | 58 (cnode **gốc**) | **copy** cùng `Endpoint` dịch vụ cho `shell` (khuôn A1) |
//!
//! # Fail-closed có tên (khuôn `proc_termsrv`)
//!
//! Bảng 6 ô (Mission/ca `fsbridge-slot-red`) ⇒ loader từ chối ô 11
//! (`LoadError::SlotRange`, dòng `kind=SlotRange slot=11 max=6 failclos=1`). `fssrv` vắng ⇒
//! không nạp (`fs srv absent`). Mọi hỏng khác in có tên rồi boot tiếp — shell forwarder
//! nhận ô 58 rỗng/`InvalidCapability` ⇒ `# fsreply err=NoService`, không treo.

use core::fmt::Write;

use vifast_core::{CapId, ObjId, ObjType, SlotRef};
use vifast_plat_common::PlatformWriter;
use vifast_plat_riscv64::user::{load_init_slot_with_stack_into, LoadedInit, Stop};
use vifast_plat_riscv64::{core_bridge, Riscv64Virt};

use crate::proc_abi::{ep, SLOT_CSPACE, TCB_SLOT_SELF};
use crate::proc_rt::Task;

/// ELF U-mode của `fsbridge` (`build_fsbridge.rs` dựng khi `fs-bridge`/`fsbridge-slot-red`).
pub static FSBRIDGE_ELF: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/fsbridge.elf"));

/// Ô chương trình U-mode của `fsbridge` — **ô 11** (ô tác vụ cuối của bảng 12 trên
/// `profile-general`: procsrv 0, shell 1, netsrv 2, probe 3, `fs_qemu` 4, namesrv 5,
/// termsrv 6, …).
pub const SLOT: usize = 11;
/// Số trang stack U-mode (8 KiB: đệm dòng 512 B + staging reply + khung `FilesService`;
/// 2 (không 4) để ảnh `fs-bridge` bớt 2 mapping — ngân sách mappings của `exec` chặt).
const STACK_PAGES: usize = 2;
/// Cỡ cnode riêng — 64 ô như các rig khác.
pub const FSBRIDGE_CNODE_SLOTS: usize = 64;
/// Ô `Endpoint` FS trong cspace của `fsbridge` (copy `ep::FS` từ gốc).
pub const FS_EP_SLOT: usize = 7;
/// Ô `Endpoint` term trong cspace của `fsbridge` (copy ô gốc 53).
pub const TERM_EP_SLOT: usize = 8;
/// Ô `Endpoint` dịch vụ của `fsbridge` (shell nhận bản copy ở cnode gốc ô 58).
pub const FSBRIDGE_EP_SLOT: usize = 9;
/// Ô cap **tĩnh** của `Endpoint` dịch vụ trong **cnode gốc** (shell forwarder `Call` tới đây).
pub const FSBRIDGE_EP_SHELL_SLOT: usize = 58;
/// Ô cap term trong cnode gốc (nơi `proc_termsrv` đặt — nguồn của ô 8 phía trên).
pub const TERM_EP_SHELL_SLOT: usize = 53;
/// Ô `Reply` của `fsbridge`.
pub const FSBRIDGE_REPLY_SLOT: usize = 29;
/// Ô `SchedContext` của `fsbridge`.
pub const FSBRIDGE_SC_SLOT: usize = 30;
/// Ô `VSpace` của chính `fsbridge`.
pub const SELF_VSPACE: usize = 35;
/// Ô `Frame` data 4 KiB (buffer cap `fs.vidl`).
pub const DATA_FRAME_SLOT: usize = 44;
/// Ô `Frame` IPC buffer (1 trang) — bind vào TCB để `Recv` đọc receive window.
const SLOT_IPC_FRAME: usize = 45;

/// Trạng thái runtime của `fsbridge` (đặt vào static ở [`boot`], đọc bởi [`serve`]/[`halt`]).
struct BridgeRt {
    task: Task,
    tcb: ObjId,
    /// Mã `Exit`/`Fault`/`Halt` (`None` = còn sống tới halt — bình thường: tiến trình thường trú).
    exit: Option<u64>,
    /// **`KT-892`** (`DM-21b`) — `true` ⇔ [`boot`] đã nạp xong (thay `Option<BridgeRt>`; `Task`
    /// nằm **tại chỗ** trong static).
    present: bool,
}

impl BridgeRt {
    /// **`KT-892`** — rỗng **const** cho `McsLock::new` (mọi trường 0 ⇒ `.bss`).
    const fn empty() -> Self {
        Self {
            task: Task::empty(0),
            tcb: 0,
            exit: None,
            present: false,
        }
    }
}

/// Runtime của `fsbridge` — **một** tác vụ (khuôn `termsrv`).
///
/// **`KT-892`** (`DM-21b`) — `Task` nằm **tại chỗ** trong static, không `Option`/`Task::new`
/// trên stack lúc nạp.
static BRIDGE: vifast_sync::McsLock<BridgeRt> = vifast_sync::McsLock::new(BridgeRt::empty());

/// Kết quả dựng rig (chỉ chẩn đoán/đối chiếu ô).
pub struct FsbridgeRig {
    /// Object TCB của `fsbridge` (để `turn`).
    pub tcb_obj: ObjId,
}

/// Dựng cspace riêng + TCB/SC cho `fsbridge` (khuôn `proc_termsrv::build`).
///
/// `None` ⇔ có bước cấp cap hỏng — **fail-closed**, caller in `# product fsbridge: rig=0`
/// rồi chạy tiếp không `fsbridge` (shell forwarder tự in `NoService`).
pub fn build(
    m: &mut vifast_plat_riscv64::KernelMachine,
    root: ObjId,
    us: SlotRef,
    vspace: CapId,
    ipc_frame: CapId,
    data_frame: CapId,
) -> Result<FsbridgeRig, u8> {
    // Mã stage trên `Err` = bước hỏng (1..15) — dòng evidence `# product fsbridge: rig=0
    // stage=N` chỉ đúng nguyên nhân, không đoán.
    macro_rules! st {
        ($n:expr, $e:expr) => {
            match $e {
                Ok(v) => v,
                Err(_) => return Err($n),
            }
        };
    }
    // (1) CNode riêng 64 ô + cspace self.
    let cnode = m.add_cnode(FSBRIDGE_CNODE_SLOTS);
    let self_cap = m.root_cap(cnode);
    st!(1, m.put_cap(cnode, SLOT_CSPACE, self_cap));
    st!(1, m.put_cap(cnode, SELF_VSPACE, vspace));
    // (2) `FS_EP` ← copy `ep::FS` gốc + term ← copy ô gốc 53. Vắng cap nguồn ⇒ ô đích
    //    **rỗng**: chương trình in `map_ok`/lỗi Call có tên rồi vẫn ack từng dòng
    //    (không fail cả rig vì một đường phụ).
    if m.cap_at(root, ep::FS).is_ok() {
        st!(
            2,
            m.copy(SlotRef::new(root, ep::FS), SlotRef::new(cnode, FS_EP_SLOT))
        );
    }
    if m.cap_at(root, TERM_EP_SHELL_SLOT).is_ok() {
        st!(
            3,
            m.copy(
                SlotRef::new(root, TERM_EP_SHELL_SLOT),
                SlotRef::new(cnode, TERM_EP_SLOT),
            )
        );
    }
    // (3) `Frame` data 4 KiB (retype Frame,12 từ arena) — buffer cap của `fs.vidl`.
    st!(4, m.put_cap(cnode, DATA_FRAME_SLOT, data_frame));
    // (4) `Endpoint` dịch vụ + `Reply` + TCB/SC + IPC buffer (khuôn termsrv mục 3-5).
    let service = st!(5, m.retype(us, ObjType::Endpoint, 0, 0));
    st!(5, m.put_cap(cnode, FSBRIDGE_EP_SLOT, service));
    let reply = st!(6, m.retype(us, ObjType::Reply, 0, 0));
    st!(6, m.put_cap(cnode, FSBRIDGE_REPLY_SLOT, reply));
    let tcb_cap = st!(7, m.retype(us, ObjType::Tcb, 0, 0));
    st!(7, m.put_cap(cnode, TCB_SLOT_SELF, tcb_cap));
    let sc_cap = st!(8, m.retype(us, ObjType::SchedContext, 0, 0));
    st!(8, m.put_cap(cnode, FSBRIDGE_SC_SLOT, sc_cap));
    let tcb = SlotRef::new(cnode, TCB_SLOT_SELF);
    let tcb_obj = st!(8, m.cap_obj(tcb_cap));
    st!(9, m.put_cap(cnode, SLOT_IPC_FRAME, ipc_frame));
    st!(
        10,
        m.tcb_configure_with_ipc_buffer(
            tcb,
            Some(SlotRef::new(cnode, SLOT_CSPACE)),
            Some((
                SlotRef::new(cnode, SLOT_IPC_FRAME),
                vifast_plat_riscv64::ipc_buffer::USER_IPC_BUFFER_VA,
            )),
        )
    );
    st!(
        11,
        m.sched_control_configure(
            SlotRef::new(root, ep::CTL),
            SlotRef::new(cnode, FSBRIDGE_SC_SLOT),
            1_000,
            10_000,
        )
    );
    st!(
        12,
        m.set_sched_params(tcb, Some(SlotRef::new(cnode, FSBRIDGE_SC_SLOT)))
    );
    // Ưu tiên thấp như termsrv: phục vụ nền, `turn()` của vòng chính vẫn xoay đều.
    st!(13, m.tcb_set_priority(tcb, 6, 10));
    // (5) Khuôn A1 — copy cap dịch vụ sang **cnode gốc** ô 58 cho shell (sau cùng trong
    //     các bước có thể hỏng; `boot` xoá ô 58 nếu `start_tcb` hỏng sau bước này).
    st!(
        14,
        m.copy(
            SlotRef::new(cnode, FSBRIDGE_EP_SLOT),
            SlotRef::new(root, FSBRIDGE_EP_SHELL_SLOT),
        )
    );
    st!(15, m.start_tcb(tcb_obj));
    Ok(FsbridgeRig { tcb_obj })
}

/// Nạp `fsbridge` vào ô [`SLOT`] (**ô 11**) — gọi **một lần** trong `proc_boot::boot`,
/// chỉ khi `fssrv` đã lên (`fs_present`). Thứ tự kiểm như `proc_termsrv::boot`:
/// (0) `fssrv` vắng ⇒ bỏ qua có tên; (1) arena; (2) loader (SlotRange trước khi cấp);
/// (3) W^X/cờ; (4) trang IPC buffer; (5) rig. Mọi nhánh hỏng in có tên rồi chạy tiếp.
pub fn boot(
    platform: &Riscv64Virt,
    root: ObjId,
    us: SlotRef,
    arena: Option<CapId>,
    fs_present: bool,
    scratch: &mut LoadedInit,
) {
    if !fs_present {
        let mut w = PlatformWriter(platform);
        let _ = writeln!(
            w,
            "# product fsbridge: fs srv absent — khong chay fsbridge (shell se bao NoService)"
        );
        return;
    }
    let max = vifast_plat_riscv64::user::MAX_PROCS;
    let Some(arena) = arena else {
        let mut w = PlatformWriter(platform);
        let _ = writeln!(
            w,
            "# product fsbridge: load that bai kind=NoArena slot={} max={} failclos=1",
            SLOT, max
        );
        return;
    };
    // **`KT-892`** (`DM-21b`) — nạp **tại chỗ** vào `scratch` (`BOOT_LOAD`), không trả
    // `LoadedInit` theo giá trị; `BRIDGE.task` chỉ nhận ảnh sau mọi kiểm đạt.
    if let Err(error) =
        load_init_slot_with_stack_into(FSBRIDGE_ELF, arena, SLOT, STACK_PAGES, scratch)
    {
        let mut w = PlatformWriter(platform);
        let _ = writeln!(
            w,
            "# product fsbridge: load that bai kind={} slot={} max={} failclos=1",
            error.name(),
            SLOT,
            max
        );
        return;
    }
    let loaded = &mut *scratch;
    if !loaded.check_ok || loaded.wx_pages != 0 || !loaded.high_half_unmapped {
        let mut w = PlatformWriter(platform);
        let _ = writeln!(
            w,
            "# product fsbridge: ke hoach nap sai (W^X/co) — khong chay fsbridge"
        );
        loaded.release();
        return;
    }
    let mut ipc = None;
    for index in 0..loaded.pages.len() {
        if loaded.pages.va(index) == vifast_plat_riscv64::ipc_buffer::USER_IPC_BUFFER_VA {
            ipc = Some(loaded.pages.cap(index));
            break;
        }
    }
    let Some(ipc) = ipc else {
        let mut w = PlatformWriter(platform);
        let _ = writeln!(
            w,
            "# product fsbridge: thieu trang IPC buffer — khong chay fsbridge"
        );
        loaded.release();
        return;
    };
    // Data frame retype qua **obj-layer từ CapId arena** (khuôn loader `user/load.rs`) —
    // retype Frame,12 qua SlotRef gốc thất bại (stage=4 đo được): nguồn byte frame là arena 8 MiB.
    let data_frame = match vifast_plat_riscv64::obj::layer().retype(
        arena,
        vifast_core::vm::ObjKind::Frame,
        12,
    ) {
        Ok(cap) => cap,
        Err(_) => {
            let mut w = PlatformWriter(platform);
            let _ = writeln!(w, "# product fsbridge: rig=0 stage=4 failclos=1");
            loaded.release();
            return;
        }
    };
    let built = core_bridge::with_machine(|m| build(m, root, us, loaded.vspace, ipc, data_frame));
    let built = match built {
        Ok(rig) => Some(rig),
        Err(stage) => {
            let _ =
                core_bridge::with_machine(|m| m.delete(SlotRef::new(root, FSBRIDGE_EP_SHELL_SLOT)));
            let mut w = PlatformWriter(platform);
            let _ = writeln!(w, "# product fsbridge: rig=0 stage={} failclos=1", stage);
            loaded.release();
            return;
        }
    };
    let Some(built) = built else {
        // Rig hỏng: xoá cap `Endpoint` ở cnode gốc ô 58 (nếu `build` đã kịp copy trước
        // `start_tcb`) để shell `Call` nhận lỗi ngay thay vì chặn trên endpoint không ai
        // phục vụ.
        let _ = core_bridge::with_machine(|m| m.delete(SlotRef::new(root, FSBRIDGE_EP_SHELL_SLOT)));
        let mut w = PlatformWriter(platform);
        let _ = writeln!(w, "# product fsbridge: rig=0 failclos=1");
        loaded.release();
        return;
    };
    {
        let mut w = PlatformWriter(platform);
        let _ = writeln!(
            w,
            "# product fsbridge: u-mode rig ep={} tcb={} slot={} max={} mappings={} fsbridge=1 shell_ep={}",
            FSBRIDGE_EP_SLOT,
            built.tcb_obj,
            SLOT,
            max,
            vifast_plat_riscv64::obj::layer().counts().mappings,
            FSBRIDGE_EP_SHELL_SLOT
        );
    }
    // **`KT-892`** — `Task` nhận ảnh **tại chỗ** (`reset` → `adopt_loaded` → `prime`), không
    // `Task::new(SLOT, loaded, tf)` trên stack.
    let mut guard = BRIDGE.lock();
    guard.task.reset(SLOT);
    guard.task.adopt_loaded(loaded);
    guard.task.prime();
    guard.tcb = built.tcb_obj;
    guard.exit = None;
    guard.present = true;
}

/// Một lượt `turn` cho `fsbridge` (sau `serve()` của `termsrv`).
pub fn serve() {
    let mut guard = BRIDGE.lock();
    if !guard.present || guard.exit.is_some() {
        return;
    }
    let BridgeRt {
        task,
        tcb,
        exit,
        present: _,
    } = &mut *guard;
    match crate::proc_rt::turn(task, *tcb) {
        Some(Stop::Exit { code }) => *exit = Some(code),
        Some(Stop::Fault) => *exit = Some(u64::MAX),
        Some(Stop::Halt { .. }) => *exit = Some(u64::MAX - 1),
        _ => {}
    }
}

/// Dòng halt: `fsbridge` có mặt (`ran=1`) và đã thoát hay chưa (`-1` = chưa — bình thường).
pub fn halt(platform: &Riscv64Virt) {
    let guard = BRIDGE.lock();
    let exit = guard.exit.map(|code| code as i64).unwrap_or(-1);
    let ran = guard.present as u8;
    let max = vifast_plat_riscv64::user::MAX_PROCS;
    let mut w = PlatformWriter(platform);
    let _ = writeln!(
        w,
        "# product halt fsbridge: u-mode_exit={} ran={} slot={} max={}",
        exit, ran, SLOT, max
    );
}
