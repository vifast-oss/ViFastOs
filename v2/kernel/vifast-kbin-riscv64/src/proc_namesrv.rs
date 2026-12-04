// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-425`** (`D2-280`, nối tiếp `KT-423h`) — **rig cấp cap** cho **`namesrv`**: biến
//! `vifast-namesrv` (`KT-420` — bảng tên có biên + `handle`) thành **tiến trình U-mode độc lập**
//! phục vụ `spec/protocols/ns.vidl` trên ảnh `product-all`, thay bảng `NameTable` **tạm** mà
//! `KT-423h` phải nhúng trong `fssrv`.
//!
//! # Vì sao là rig kernel, không phải "logic dịch vụ trong kernel"
//!
//! `namesrv` là tiến trình **thứ 6** (`user::MAX_PROCS = 6`, ô `5` — `0..4` đã dùng: procsrv,
//! shell, netsrv, probe PCI, `fs_qemu`). Nó cần cspace riêng + TCB/SC + **một** `Endpoint` mà
//! mọi client `Call` vào + **một** `Reply` cho **reply cap** của `ns.vidl`. Đó là chính sách
//! nền tảng (`D2-278`, cùng khuôn `proc_fs_srv`/`proc_nvme`), **không** phải logic dịch vụ:
//! toàn bộ ngữ nghĩa `register`/`lookup`/`unregister` nằm ở `v2/user/namesrv/` + chương trình
//! `v2/user/programs/namesrv_qemu.rs`. Tệp này **không** chứa bảng tên, không `match` method.
//!
//! # Ô `Untyped`: **không** đốt khe mới (đo được, không suy đoán)
//!
//! Ảnh `product-all` đã dùng **6/6** khe `Untyped` (`vm::MAX_UNTYPEDS` là hằng bố cục — không
//! nới). `namesrv.elf` vì thế nạp từ **cùng** `Untyped` 8 MiB mà `fs_qemu`/`exec` đang dùng
//! (`proc_rt` truyền `fs_ram`): arena còn ~8 MiB, chương trình chỉ ~4 trang ảnh + 2 trang stack
//! + 1 trang IPC buffer = **7 mapping** (ngân sách `MAX_MAPPINGS = 64`; trước `KT-425` đã dùng
//! **51** — đo `# product fs: … mappings=51`).
//!
//! # Fail-closed
//!
//! Mọi bước cấp cap hỏng ⇒ `build` trả `None` (caller in `# product ns: rig=0`); không panic,
//! không nửa vời. Không có `NS_EP` (namesrv vắng) thì `nvmesrv`/`fs_qemu` **tự** in mã
//! `InvalidCapability` có tên — không mount nửa đường (xem `v2/user/fssrv/src/ns.rs`).
//!
//! # `NS_REPLY_SLOT` và receive window
//!
//! `ns.vidl` trả lời bằng **reply cap** (spec: "`lookup` trả cap đó trong reply — tầng IPC cài
//! vào receive window của người gọi"): client `Call(NS_EP)` ⇒ kernel cài cap `Reply` vào ô
//! [`NS_REPLY_SLOT`] của namesrv **trước** khi giao message; namesrv `Send(NS_REPLY_SLOT, …)`
//! trả đúng người gọi (không cần endpoint reply riêng cho từng client). `Reply` là object
//! **core** (`ObjType::Reply`) nên `retype` hợp lệ.
#![allow(dead_code)]

use core::fmt::Write;
use vifast_core::{CapId, Machine, ObjId, ObjType, SlotRef};

use vifast_plat_common::Platform;
use vifast_plat_riscv64::trap::{TrapFrame, REG_SP};
use vifast_plat_riscv64::user::{load_init_slot_with_stack, LoadedInit, USER_STACK_TOP};

use crate::proc_abi::{SLOT_CSPACE, TCB_SLOT_SELF};
use crate::PlatformWriter;
use vifast_plat_riscv64::core_bridge;

/// Ảnh U-mode của namesrv (`build.rs` sinh cùng ảnh sản phẩm) — nhúng vào kernel.
pub static NAMESRV_ELF: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/namesrv_qemu.elf"));

/// Ô chương trình U-mode của `namesrv` (ô **5** — cuối dải `MAX_PROCS = 6`, `0..4` đã dùng).
pub const SLOT: usize = 5;

/// Đường dẫn ảnh **namesrv** — **chính sách đường dẫn** (`proc_nvme::NVME_PATH` cùng khuôn):
/// ảnh boot nhúng `include_bytes!`; đường `run /namesrv.elf` **bị từ chối** (`proc_exec` trả
/// `ERR_BAD_PATH` 8) vì namesrv thứ hai trên cùng `NS_EP` sẽ **tranh** message của server thật.
pub const NAMESRV_PATH: &[u8] = b"/namesrv.elf";

/// Ô cap **riêng** của namesrv (không thuộc `BootCapLayout`: app thường không thấy cap nào ở đây).
pub const NSRV_SC_SLOT: usize = 30;
/// Cỡ cnode của namesrv — **64 ô** như cnode gốc (đủ ô cap boot + dải cap dịch vụ 48..56).
pub const NSRV_CNODE_SLOTS: usize = 64;
/// Ô `VSpace` của chính namesrv (`BootCapLayout.self_vspace`) — giữ cap, không map.
pub const SELF_VSPACE: usize = 35;
/// Ô `Frame` IPC buffer (1 trang) — kernel bind vào TCB để `Recv` đọc header receive window.
const SLOT_IPC_FRAME: usize = 45;
/// Ô `Reply` — nơi kernel cài reply cap của **người gọi** (`Recv(NS_EP, NS_REPLY_SLOT)`).
pub const NS_REPLY_SLOT: usize = 29;
/// Số tên tối đa namesrv giữ cap — **trùng** `vifast_namesrv::MAX_ENTRIES` (8). Bản sao hằng
/// được canh bằng test host `namesrv_slots` (không nới ở đây).
pub const NSRV_MAX_NAMES: usize = 8;

/// Kết quả dựng rig: TCB để `proc_rt` chuyển lượt + CNode (chẩn đoán/đối chiếu ô).
pub struct NamesrvRig {
    /// Object TCB của namesrv (để `turn`).
    pub tcb_obj: ObjId,
    /// CNode riêng của namesrv.
    pub cnode: ObjId,
}

/// **`KT-425`** — vòng đời `namesrv` trong vòng chính của ảnh: nạp **một lần** ngay sau `exec`
/// thành công đầu tiên (ngân sách `MAX_OBJECTS = 96`/`MAX_MAPPINGS = 64` là của **cả ảnh**; lúc
/// `exec`, VSpace cũ của shell chưa thu hồi), rồi mỗi vòng đúng **một** lượt phục vụ.
///
/// Trạng thái nằm ở đây thay vì `proc_rt` để phần "nạp trễ + một lượt" của namesrv là **một**
/// khối (khuôn `MemSvc`/`LoopSvc` của `KT-345b`) — `proc_rt` chỉ còn ba lời gọi.
pub struct Namesrv {
    task: Option<crate::proc_rt::Task>,
    tcb: Option<ObjId>,
    /// Mã `Exit`/`Fault`/`Halt` của namesrv (`None` = chưa thoát — bình thường: server sống tới
    /// khi ảnh halt).
    exit: Option<u64>,
}

impl Namesrv {
    /// Chưa nạp — ảnh chưa `exec` lần nào.
    pub const fn new() -> Self {
        Self {
            task: None,
            tcb: None,
            exit: None,
        }
    }

    /// Nạp `namesrv` **một lần** (gọi sau `exec` thành công; các lần sau là no-op). Lỗi nạp đã
    /// in dòng **có tên** trong [`load`]; ở đây chỉ giữ trạng thái "không có namesrv".
    pub fn after_exec(
        &mut self,
        root: ObjId,
        arena: Option<vifast_core::CapId>,
        fs_cnode: Option<ObjId>,
    ) {
        if self.task.is_none() {
            if let Some((loaded, tf, tcb_obj)) = load(root, arena, fs_cnode) {
                self.task = Some(crate::proc_rt::Task::new(SLOT, loaded, tf));
                self.tcb = Some(tcb_obj);
            }
        }
    }

    /// Một lượt `turn` (khuôn `fs`/`net`: `Blocked`/`None` = server đang chờ IPC, không phải lỗi).
    pub fn serve(&mut self) {
        let (Some(task), Some(tcb_obj)) = (self.task.as_mut(), self.tcb) else {
            return;
        };
        match crate::proc_rt::turn(task, tcb_obj) {
            Some(vifast_plat_riscv64::user::Stop::Exit { code }) => self.exit = Some(code),
            Some(vifast_plat_riscv64::user::Stop::Fault) => self.exit = Some(u64::MAX),
            Some(vifast_plat_riscv64::user::Stop::Halt { .. }) => self.exit = Some(u64::MAX - 1),
            _ => {}
        }
    }

    /// Dòng halt: namesrv có mặt và đã thoát hay chưa (`-1` = chưa thoát).
    pub fn halt(&self) {
        let mut w = PlatformWriter(&vifast_plat_riscv64::Riscv64Virt);
        let _ = writeln!(
            w,
            "# product halt ns: u-mode_exit={} ran={}",
            self.exit.map(|code| code as i64).unwrap_or(-1),
            self.task.is_some() as u8
        );
    }
}

/// Policy **đường dẫn** của `namesrv` — so **từng byte** (không `starts_with`).
///
/// Dùng ở `proc_exec`: `run /namesrv.elf` bị **từ chối có tên** (`ERR_BAD_PATH` 8) — namesrv là
/// **dịch vụ boot** (một `NS_EP` duy nhất); chạy nó lần hai sẽ **chia** message `register`/
/// `lookup` giữa hai server, tức đánh tráo dịch vụ ngoài mọi kiểm của `ns.vidl`.
pub fn is_namesrv_path(path: &[u8]) -> bool {
    path.len() == NAMESRV_PATH.len() && path == NAMESRV_PATH
}

/// Dựng cspace riêng + TCB/SC + `NS_EP`/`Reply` cho namesrv.
///
/// * `root` — CNode gốc của ảnh (nơi `build_rig` đặt cap `ns_ep` ô 28);
/// * `us` — cap `Untyped` core (cùng nguồn byte với procsrv/shell — `build_rig`);
/// * `vspace` — cap `VSpace` do loader trả cho `namesrv.elf`;
/// * `ipc_frame` — cap `Frame` của trang IPC buffer loader đã map.
///
/// `None` ⇔ thiếu `NS_EP` ở cnode gốc hoặc có bước cấp cap hỏng — **fail-closed**, caller in
/// `# product ns: rig=0` rồi chạy tiếp không namesrv (dịch vụ khác sẽ in lỗi có tên).
pub fn build(
    m: &mut Machine,
    root: ObjId,
    us: SlotRef,
    vspace: CapId,
    ipc_frame: CapId,
) -> Option<NamesrvRig> {
    // (1) CNode riêng 64 ô + cspace self.
    let cnode = m.add_cnode(NSRV_CNODE_SLOTS);
    let self_cap = m.root_cap(cnode);
    m.put_cap(cnode, SLOT_CSPACE, self_cap).ok()?;
    m.put_cap(cnode, SELF_VSPACE, vspace).ok()?;
    // (2) `NS_EP`: **tạo đúng một lần** ở đây (không phải lúc boot) rồi đặt vào cnode gốc
    //     (ảnh `exec` thừa hưởng — `nvmesrv` thấy ô 28) và **copy** sang cnode namesrv. Tạo
    //     muộn là **có chủ đích**: `Call` vào endpoint **không có người nhận** sẽ chặn người gọi
    //     vô hạn, nên endpoint chỉ được tồn tại khi server đã sẵn sàng `Recv` (client đọc
    //     `InvalidCapability` có tên trước đó — `fssrv::ns::NsError::NoService`).
    let ns_ep = m.retype(us, ObjType::Endpoint, 0, 0).ok()?;
    m.put_cap(root, crate::proc_abi::NS_EP, ns_ep).ok()?;
    m.copy(
        SlotRef::new(root, crate::proc_abi::NS_EP),
        SlotRef::new(cnode, crate::proc_abi::NS_EP),
    )
    .ok()?;
    // (3) `Reply` cho reply cap của `ns.vidl` (`Send(NS_REPLY_SLOT, …)`).
    let reply = m.retype(us, ObjType::Reply, 0, 0).ok()?;
    m.put_cap(cnode, NS_REPLY_SLOT, reply).ok()?;
    // (4) TCB + SchedContext (cùng nguồn byte `us` với procsrv/shell/fs_qemu).
    let tcb_cap = m.retype(us, ObjType::Tcb, 0, 0).ok()?;
    m.put_cap(cnode, TCB_SLOT_SELF, tcb_cap).ok()?;
    let sc_cap = m.retype(us, ObjType::SchedContext, 0, 0).ok()?;
    m.put_cap(cnode, NSRV_SC_SLOT, sc_cap).ok()?;
    let tcb = SlotRef::new(cnode, TCB_SLOT_SELF);
    let tcb_obj = m.cap_obj(tcb_cap).ok()?;
    // (5) IPC buffer + cspace cho TCB — thiếu bind ⇒ mọi `Recv` trả `Alignment` (5).
    m.put_cap(cnode, SLOT_IPC_FRAME, ipc_frame).ok()?;
    m.tcb_configure_with_ipc_buffer(
        tcb,
        Some(SlotRef::new(cnode, SLOT_CSPACE)),
        Some((
            SlotRef::new(cnode, SLOT_IPC_FRAME),
            vifast_plat_riscv64::ipc_buffer::USER_IPC_BUFFER_VA,
        )),
    )
    .ok()?;
    m.sched_control_configure(
        SlotRef::new(root, crate::proc_abi::ep::CTL),
        SlotRef::new(cnode, NSRV_SC_SLOT),
        1_000,
        10_000,
    )
    .ok()?;
    m.set_sched_params(tcb, Some(SlotRef::new(cnode, NSRV_SC_SLOT)))
        .ok()?;
    // Ưu tiên **cao hơn shell** (5): client `Call` chặn tới khi namesrv trả lời — cùng lý do
    // `PRIO_SERVER` của netsrv/fs. Không phải ngưỡng thời gian.
    m.tcb_set_priority(tcb, 7, 10).ok()?;
    m.start_tcb(tcb_obj).ok()?;
    Some(NamesrvRig { tcb_obj, cnode })
}

/// **`KT-425`** (`D2-280`) — nạp **`namesrv`** (tiến trình U-mode **thứ 6**, ô [`SLOT`])
/// từ `Untyped` `arena` (`fs_ram` 8 MiB — `product-all` đã dùng **6/6** khe `Untyped`).
///
/// Gọi **sau** `exec` thành công đầu tiên, không phải lúc boot: `MAX_OBJECTS = 96` object VM và
/// `MAX_MAPPINGS = 64` là ngân sách của **cả ảnh**, mà lúc `exec` nạp ảnh con thì VSpace cũ của
/// shell **chưa** được thu hồi (đo `Load(Obj(NotEnoughMemory))` khi namesrv chiếm 10 object
/// trước `exec`). Nạp muộn ⇒ đỉnh nạp ảnh con giữ nguyên như trước `KT-425`.
///
/// `None` ⇔ thiếu arena/lỗi nạp/lỗi cấp cap: in dòng **có tên** rồi chạy tiếp **không** namesrv
/// (client in `InvalidCapability` có tên, không mount nửa đường).
#[cfg(feature = "product-fs")]
pub fn load(
    root: vifast_core::ObjId,
    arena: Option<vifast_core::CapId>,
    fs_cnode: Option<vifast_core::ObjId>,
) -> Option<(LoadedInit, TrapFrame, vifast_core::ObjId)> {
    let Some(arena) = arena else {
        let mut w = PlatformWriter(&vifast_plat_riscv64::Riscv64Virt);
        let _ = writeln!(
            w,
            "# product ns: rig=0 arena=none (chay tiep khong namesrv)"
        );
        return None;
    };
    let loaded = match load_init_slot_with_stack(NAMESRV_ELF, arena, SLOT, 1) {
        Ok(loaded) => loaded,
        Err(error) => {
            let mut w = PlatformWriter(&vifast_plat_riscv64::Riscv64Virt);
            let _ = writeln!(
                w,
                "# product ns: load that bai kind={} ({:?}) — chay tiep khong namesrv",
                error.name(),
                error
            );
            return None;
        }
    };
    if !loaded.check_ok || loaded.wx_pages != 0 || !loaded.high_half_unmapped {
        let mut w = PlatformWriter(&vifast_plat_riscv64::Riscv64Virt);
        let _ = writeln!(
            w,
            "# product ns: ke hoach nap sai (W^X/co) — khong chay namesrv"
        );
        loaded.release();
        return None;
    }
    let mut ipc = None;
    for index in 0..crate::proc_namesrv::NSRV_CNODE_SLOTS {
        if loaded.pages.va(index) == vifast_plat_riscv64::ipc_buffer::USER_IPC_BUFFER_VA {
            ipc = Some(loaded.pages.cap(index));
            break;
        }
    }
    let Some(ipc) = ipc else {
        let mut w = PlatformWriter(&vifast_plat_riscv64::Riscv64Virt);
        let _ = writeln!(
            w,
            "# product ns: thieu trang IPC buffer — khong chay namesrv"
        );
        loaded.release();
        return None;
    };
    let built = core_bridge::with_machine(|m| {
        crate::proc_namesrv::build(m, root, SlotRef::new(root, 0), loaded.vspace, ipc)
    });
    let Some(built) = built else {
        let mut w = PlatformWriter(&vifast_plat_riscv64::Riscv64Virt);
        let _ = writeln!(
            w,
            "# product ns: rig=0 failclos=1 (ns.vidl se tra loi co ten)"
        );
        loaded.release();
        return None;
    };
    // **Copy** `NS_EP` sang cnode FS **bây giờ** (server đã `Recv` được) — trước đó `fs_qemu`
    // không có cap ⇒ `Call` trả `InvalidCapability` ngay, không chặn (không deadlock với shell).
    if let Some(cnode) = fs_cnode {
        let shared = core_bridge::with_machine(|m| {
            m.copy(
                SlotRef::new(root, crate::proc_abi::NS_EP),
                SlotRef::new(cnode, crate::proc_abi::NS_EP),
            )
            .is_ok()
        });
        if !shared {
            let mut w = PlatformWriter(&vifast_plat_riscv64::Riscv64Virt);
            let _ = writeln!(w, "# product ns: copy ns_ep cho fs that bai (fail-closed)");
            return None;
        }
    }
    let mut w = PlatformWriter(&vifast_plat_riscv64::Riscv64Virt);
    let _ = writeln!(
        w,
        "# product ns: u-mode rig ep={} tcb={} mappings={} namesrv=1 lazy=1",
        crate::proc_abi::NS_EP,
        built.tcb_obj,
        vifast_plat_riscv64::obj::layer().counts().mappings
    );
    let mut tf = TrapFrame::zeroed();
    tf.x[REG_SP] = USER_STACK_TOP;
    tf.sepc = loaded.entry;
    Some((loaded, tf, built.tcb_obj))
}
