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
//! (`proc_rt` truyền `fs_ram`): arena còn ~8 MiB, chương trình chỉ **3 trang ảnh** + 1 trang
//! stack + 1 trang IPC buffer = **5 mapping** (ngân sách `MAX_MAPPINGS = 64`; đo
//! `# product ns: … mappings=21` — 16 ô của procsrv/shell/ring + 5 của namesrv).
//!
//! # **`KT-440`** — đòi lại 4 ô `MAX_MAPPINGS` mà `KT-436b` chiếm (nền 54 -> **50**)
//!
//! `KT-436b` nạp sớm (NIC) làm nền trước `exec` tăng 50 -> 54 ⇒ trần ảnh `exec` 24 -> 20. Hai
//! thay đổi **chỉ-kích-thước**, không nới hằng nào, đưa nền về **50** (trần **24**): (a) LTO fat
//! cho `fs_qemu` — 26 -> 23 trang (`build.rs`); (b) script linker **riêng**
//! [`init_namesrv.ld`](../init/init_namesrv.ld) gộp `.text`+`.rodata` của ảnh này (ảnh
//! không có `.data`/`.bss`) — 4 -> 3 trang. W^X không đổi: segment vẫn **không ghi**, chỉ trang
//! `.rodata` trở thành thực thi được. Đo lại: `# product ns: … mappings=21`,
//! `# product fs: … mappings=48`, `# product exec: … mappings=50->…`.
//!
//! # Fail-closed
//!
//! Mọi bước cấp cap hỏng ⇒ `build` trả `None` (caller in `# product ns: rig=0`); không panic,
//! không nửa vời. Không có `NS_EP` (namesrv vắng) thì `nvmesrv`/`fs_qemu` **tự** in mã
//! `InvalidCapability` có tên — không mount nửa đường (xem `v2/user/fssrv/src/ns.rs`).
//!
//! # **`KT-436b`** — `rig()` **tách khỏi** `load()`: `NS_EP` + `Reply` có **trước** `netsrv`
//!
//! `netsrv` là tiến trình **thứ ba** cần `NS_EP` — nhưng nó chạy **trước** `exec` (bring-up
//! DHCP/ping trên ảnh sản phẩm), trong khi `load()` của namesrv chỉ chạy **sau** `exec` (ngân
//! sách mapping). Vì vậy hai **object** của rig (`Endpoint` `NS_EP` ô 28 + `Reply`) được dựng
//! **lúc dựng rig ảnh** — trước `proc_netsrv::build` — để rig `netsrv` copy được `NS_EP` (ô 28)
//! như `KT-425` đã copy cho `fs`/`nvme`; ELF vẫn nạp bằng [`load`] **tách rời**.
//!
//! Điều kiện an toàn: `NS_EP` chỉ được **trao** cho client khi namesrv **đã** `Recv` được
//! (`load` trả `Some`) — nếu ngược lại `Call` chặn vô hạn. Đường ảnh `product-all` nạp namesrv
//! **trước** `netsrv` (cùng khối hình ảnh) nên bất biến đó giữ nguyên; mọi đường hỏng đều
//! **xoá** `NS_EP` khỏi cnode gốc ([`drop_ns_ep`]) ⇒ giữ đúng fail-closed cũ.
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
use vifast_core::{CapId, ObjId, ObjType, SlotRef};

use vifast_plat_riscv64::user::{load_init_slot_with_stack_into, LoadedInit};

use crate::proc_abi::{SLOT_CSPACE, TCB_SLOT_SELF};
use crate::proc_rt::Task;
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

/// **`KT-436b`** — hai **object** của rig, dựng **lúc dựng rig ảnh** (trước `proc_netsrv::build`).
///
/// `ns_ep` **đã** nằm ở cnode gốc ô [`NS_EP`](crate::proc_abi::NS_EP) (client copy từ đó);
/// `reply` còn **cầm** trong struct này chờ [`build`] đặt vào cnode namesrv ô [`NS_REPLY_SLOT`].
/// Tách khỏi [`build`] để rig `netsrv` copy được `NS_EP` **trước** khi ELF namesrv được nạp.
pub struct NsCaps {
    /// Cap `Endpoint` `NS_EP` (đã `put_cap` vào cnode gốc ô 28).
    pub ns_ep: CapId,
    /// Cap `Reply` — nguồn reply cap của `ns.vidl` (`Send(NS_REPLY_SLOT, …)`).
    pub reply: CapId,
}

/// **`KT-436b`** — dựng **hai object** của rig namesrv: `Endpoint` `NS_EP` (đặt ngay vào cnode
/// gốc ô [`NS_EP`](crate::proc_abi::NS_EP)) + `Reply`.
///
/// Gọi **một lần** ngay sau `build_rig` (trước `proc_netsrv::build`); cnode/VSpace/TCB vẫn do
/// [`build`] dựng **sau** khi nạp ELF — phần "ống" (endpoint) rẻ (0 mapping) nên tách được khỏi
/// phần "nhớ" (**5** mapping của ảnh namesrv: ảnh 3 + stack 1 + IPC 1 — `KT-440`).
///
/// `None` ⇔ `retype`/`put_cap` hỏng: caller in `# product ns: rig=0` và chạy tiếp **không**
/// namesrv; rig `netsrv` khi đó **không** được cấp `NS_EP` (in `InvalidCapability` có tên).
pub fn rig(m: &mut vifast_plat_riscv64::KernelMachine, root: ObjId, us: SlotRef) -> Option<NsCaps> {
    let ns_ep = m.retype(us, ObjType::Endpoint, 0, 0).ok()?;
    m.put_cap(root, crate::proc_abi::NS_EP, ns_ep).ok()?;
    let reply = m.retype(us, ObjType::Reply, 0, 0).ok()?;
    Some(NsCaps { ns_ep, reply })
}

/// **`KT-436b`** — xoá `NS_EP` khỏi cnode gốc sau một bước dựng rig hỏng.
///
/// Giữ **đúng** hợp đồng cũ: endpoint **không có người nhận** thì *không* được tồn tại trong
/// cspace của khách (`Call` sẽ chặn vô hạn — lý do `KT-425` tạo endpoint muộn). Xoá cap là đủ:
/// object `Endpoint` chết theo cap cuối (chưa ai copy).
fn drop_ns_ep(root: ObjId) {
    let _ = core_bridge::with_machine(|m| m.delete(SlotRef::new(root, crate::proc_abi::NS_EP)));
}

/// **`KT-436b`** — copy `NS_EP` (cnode gốc ô 28) sang cnode của một client (`fs`/`nvmesrv`).
///
/// Chỉ gọi **sau** khi namesrv đã `Recv` được; trả `false` ⇔ copy hỏng (caller in dòng
/// fail-closed). Dùng lại đúng khuôn `KT-425` (`m.copy` — cùng object, khác cspace).
pub fn share_ns_ep(m: &mut vifast_plat_riscv64::KernelMachine, root: ObjId, cnode: ObjId) -> bool {
    m.copy(
        SlotRef::new(root, crate::proc_abi::NS_EP),
        SlotRef::new(cnode, crate::proc_abi::NS_EP),
    )
    .is_ok()
}

/// **`KT-425`** — vòng đời `namesrv` trong vòng chính của ảnh: nạp **một lần** ngay sau `exec`
/// thành công đầu tiên (ngân sách `MAX_OBJECTS = 96`/`MAX_MAPPINGS = 64` là của **cả ảnh**; lúc
/// `exec`, VSpace cũ của shell chưa thu hồi), rồi mỗi vòng đúng **một** lượt phục vụ.
///
/// Trạng thái nằm ở đây thay vì `proc_rt` để phần "nạp trễ + một lượt" của namesrv là **một**
/// khối (khuôn `MemSvc`/`LoopSvc` của `KT-345b`) — `proc_rt` chỉ còn ba lời gọi.
pub struct Namesrv {
    /// **`KT-892`** (`DM-21b`) — `Task` nằm **tại chỗ** (không `Option`/`Task::new` tạm trên
    /// stack); `present` ⇔ namesrv đã nạp xong. `Task` còn trong static `BOOT` nên mọi trường
    /// của nó không bị chép khi `run` mượn `Boot` bằng tham chiếu.
    task: Task,
    present: bool,
    tcb: Option<ObjId>,
    /// Mã `Exit`/`Fault`/`Halt` của namesrv (`None` = chưa thoát — bình thường: server sống tới
    /// khi ảnh halt).
    exit: Option<u64>,
}

impl Namesrv {
    /// Chưa nạp — ảnh chưa `exec` lần nào.
    pub const fn new() -> Self {
        Self {
            task: Task::empty(0),
            present: false,
            tcb: None,
            exit: None,
        }
    }

    /// Nạp `namesrv` **một lần** (gọi sau `exec` thành công; các lần sau là no-op). Lỗi nạp đã
    /// in dòng **có tên** trong [`load`]; ở đây chỉ giữ trạng thái "không có namesrv".
    ///
    /// **`KT-436b`** — đường **trễ** (ảnh không có NIC): rig `NS_EP`+`Reply` dựng tại đây rồi
    /// nạp ngay, đúng hành vi trước `KT-436b`. Đường ảnh có NIC đã nạp sớm bằng
    /// [`Namesrv::load_early`] ⇒ hàm này là no-op.
    pub fn after_exec(
        &mut self,
        root: ObjId,
        arena: Option<vifast_core::CapId>,
        fs_cnode: Option<ObjId>,
        scratch: &mut LoadedInit,
    ) {
        if !self.present {
            let caps = core_bridge::with_machine(|m| rig(m, root, SlotRef::new(root, 0)));
            let Some(caps) = caps else {
                let mut w = PlatformWriter(&vifast_plat_riscv64::Riscv64Virt);
                let _ = writeln!(
                    w,
                    "# product ns: rig=0 failclos=1 (ns.vidl se tra loi co ten)"
                );
                return;
            };
            load(self, root, arena, fs_cnode, &caps, false, scratch);
        }
    }

    /// **`KT-436b`** — nạp `namesrv` **sớm** (trước `proc_netsrv::build`), dùng rig đã dựng.
    ///
    /// `true` ⇔ server sống và `Recv` được trên `NS_EP` ⇒ caller **được** cấp `NS_EP` cho
    /// `netsrv` (`proc_netsrv::build`). `false` ⇔ mọi bước hỏng đã in dòng **có tên** và
    /// `NS_EP` đã bị xoá khỏi cnode gốc ([`drop_ns_ep`]) — `netsrv` in `InvalidCapability`.
    pub fn load_early(
        &mut self,
        root: ObjId,
        arena: Option<vifast_core::CapId>,
        caps: &NsCaps,
        scratch: &mut LoadedInit,
    ) -> bool {
        if self.present {
            return true;
        }
        // Đường sớm **không** copy cho `fs` ở đây: cnode của `fs` chưa tồn tại (rig FS dựng sau
        // rig netsrv); `proc_rt` copy bằng [`share_ns_ep`] ngay sau khối FS.
        load(self, root, arena, None, caps, true, scratch)
    }

    /// Một lượt `turn` (khuôn `fs`/`net`: `Blocked`/`None` = server đang chờ IPC, không phải lỗi).
    pub fn serve(&mut self) {
        if !self.present {
            return;
        }
        let Some(tcb_obj) = self.tcb else {
            return;
        };
        match crate::proc_rt::turn(&mut self.task, tcb_obj) {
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
            self.present as u8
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

/// Dựng cspace riêng + TCB/SC cho namesrv từ rig đã có ([`NsCaps`]: `NS_EP` + `Reply`).
///
/// * `root` — CNode gốc của ảnh (`NS_EP` đã ở ô 28 do [`rig`]);
/// * `us` — cap `Untyped` core (cùng nguồn byte với procsrv/shell — `build_rig`);
/// * `vspace` — cap `VSpace` do loader trả cho `namesrv.elf`;
/// * `ipc_frame` — cap `Frame` của trang IPC buffer loader đã map.
///
/// `None` ⇔ có bước cấp cap hỏng — **fail-closed**, caller in `# product ns: rig=0` rồi chạy
/// tiếp không namesrv (dịch vụ khác sẽ in lỗi có tên).
pub fn build(
    m: &mut vifast_plat_riscv64::KernelMachine,
    root: ObjId,
    us: SlotRef,
    vspace: CapId,
    ipc_frame: CapId,
    caps: &NsCaps,
) -> Option<NamesrvRig> {
    // (1) CNode riêng 64 ô + cspace self.
    let cnode = m.add_cnode(NSRV_CNODE_SLOTS);
    let self_cap = m.root_cap(cnode);
    m.put_cap(cnode, SLOT_CSPACE, self_cap).ok()?;
    m.put_cap(cnode, SELF_VSPACE, vspace).ok()?;
    // (2) `NS_EP`: object đã dựng **lúc dựng rig ảnh** ([`rig`]) và đặt ở cnode gốc ô 28 (ảnh
    //     `exec` thừa hưởng — `netsrv`/`nvmesrv` thấy ô 28); ở đây chỉ **copy** sang cnode
    //     namesrv. Endpoint chỉ được trao cho client **sau** khi server `Recv` được — rig
    //     netsrv copy đúng lúc đó (`proc_rt` gọi `rig` + `load_early` **trước** `proc_netsrv::build`).
    m.copy(
        SlotRef::new(root, crate::proc_abi::NS_EP),
        SlotRef::new(cnode, crate::proc_abi::NS_EP),
    )
    .ok()?;
    // (3) `Reply` cho reply cap của `ns.vidl` (`Send(NS_REPLY_SLOT, …)`).
    m.put_cap(cnode, NS_REPLY_SLOT, caps.reply).ok()?;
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
/// **`KT-436b`** — `load` **tách khỏi** [`rig`]: object `NS_EP`/`Reply` đã có (dựng lúc dựng rig
/// ảnh); ở đây chỉ nạp ELF + dựng cnode/TCB. `early` chỉ đổi **dòng evidence** (`early=1` ⇔ nạp
/// trước `netsrv`, `early=0` ⇔ nạp trễ sau `exec`).
///
/// Đường **trễ** vẫn cần thiết cho ảnh **không NIC** (`product-net` tắt): lúc `exec` nạp ảnh con
/// thì VSpace cũ của shell **chưa** thu hồi nên nạp namesrv trước `exec` sẽ chạm trần
/// `MAX_MAPPINGS = 64` (đo được ở `KT-425`: `Load(Obj(NotEnoughMemory))`).
///
/// `None` ⇔ thiếu arena/lỗi nạp/lỗi cấp cap: in dòng **có tên** rồi chạy tiếp **không** namesrv
/// (client in `InvalidCapability` có tên, không mount nửa đường).
#[cfg(feature = "product-fs")]
fn load(
    state: &mut Namesrv,
    root: vifast_core::ObjId,
    arena: Option<vifast_core::CapId>,
    fs_cnode: Option<vifast_core::ObjId>,
    caps: &NsCaps,
    early: bool,
    scratch: &mut LoadedInit,
) -> bool {
    let Some(arena) = arena else {
        let mut w = PlatformWriter(&vifast_plat_riscv64::Riscv64Virt);
        let _ = writeln!(
            w,
            "# product ns: rig=0 arena=none (chay tiep khong namesrv)"
        );
        drop_ns_ep(root);
        return false;
    };
    // **`KT-892`** (`DM-21b`) — nạp **tại chỗ** vào `scratch` (`BOOT_LOAD`), không trả
    // `LoadedInit` theo giá trị; `self.task` chỉ nhận ảnh sau khi mọi kiểm đạt.
    let loaded = &mut *scratch;
    if let Err(error) = load_init_slot_with_stack_into(NAMESRV_ELF, arena, SLOT, 1, loaded) {
        let mut w = PlatformWriter(&vifast_plat_riscv64::Riscv64Virt);
        let _ = writeln!(
            w,
            "# product ns: load that bai kind={} ({:?}) — chay tiep khong namesrv",
            error.name(),
            error
        );
        drop_ns_ep(root);
        return false;
    }
    if !loaded.check_ok || loaded.wx_pages != 0 || !loaded.high_half_unmapped {
        let mut w = PlatformWriter(&vifast_plat_riscv64::Riscv64Virt);
        let _ = writeln!(
            w,
            "# product ns: ke hoach nap sai (W^X/co) — khong chay namesrv"
        );
        loaded.release();
        drop_ns_ep(root);
        return false;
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
        drop_ns_ep(root);
        return false;
    };
    let built = core_bridge::with_machine(|m| {
        crate::proc_namesrv::build(m, root, SlotRef::new(root, 0), loaded.vspace, ipc, caps)
    });
    let Some(built) = built else {
        let mut w = PlatformWriter(&vifast_plat_riscv64::Riscv64Virt);
        let _ = writeln!(
            w,
            "# product ns: rig=0 failclos=1 (ns.vidl se tra loi co ten)"
        );
        loaded.release();
        drop_ns_ep(root);
        return false;
    };
    // **Copy** `NS_EP` sang cnode FS **bây giờ** (server đã `Recv` được) — trước đó `fs_qemu`
    // không có cap ⇒ `Call` trả `InvalidCapability` ngay, không chặn (không deadlock với shell).
    // Đường **sớm** truyền `fs_cnode = None` (rig FS chưa dựng): `proc_rt` copy bằng
    // [`share_ns_ep`] ngay sau khối FS.
    if let Some(cnode) = fs_cnode {
        let shared =
            core_bridge::with_machine(|m| crate::proc_namesrv::share_ns_ep(m, root, cnode));
        if !shared {
            let mut w = PlatformWriter(&vifast_plat_riscv64::Riscv64Virt);
            let _ = writeln!(w, "# product ns: copy ns_ep cho fs that bai (fail-closed)");
            loaded.release();
            drop_ns_ep(root);
            return false;
        }
    }
    let mut w = PlatformWriter(&vifast_plat_riscv64::Riscv64Virt);
    let _ = writeln!(
        w,
        "# product ns: u-mode rig ep={} tcb={} mappings={} namesrv=1 early={}",
        crate::proc_abi::NS_EP,
        built.tcb_obj,
        vifast_plat_riscv64::obj::layer().counts().mappings,
        early as u8
    );
    // **`KT-892`** — `Task` nhận ảnh **tại chỗ**: `reset` → `adopt_loaded` → `prime` (SP +
    // `sepc = entry`), không `Task::new(SLOT, loaded, tf)` trên stack.
    state.task.reset(SLOT);
    state.task.adopt_loaded(loaded);
    state.task.prime();
    state.tcb = Some(built.tcb_obj);
    state.present = true;
    true
}

/// **`KT-436b`** — dựng rig + nạp `namesrv` **sớm** (trước `proc_netsrv::build`), dùng `arena`
/// của netsrv (`product-all`: `Untyped` 8 MiB khe 6 — cùng nguồn với netsrv/fs/exec).
///
/// Trả `(state, true)` ⇔ server **sống** (`Recv` được trên `NS_EP`): `proc_rt` khi đó **được**
/// cấp `NS_EP` cho netsrv. `arena = None` (ảnh **không NIC**) ⇒ `(rỗng, false)` và đường nạp
/// **trễ** [`Namesrv::after_exec`] giữ nguyên hành vi trước `KT-436b`.
#[cfg(feature = "product-fs")]
pub fn early(
    platform: &vifast_plat_riscv64::Riscv64Virt,
    root: ObjId,
    us: SlotRef,
    arena: Option<vifast_core::CapId>,
    state: &mut Namesrv,
    scratch: &mut LoadedInit,
) -> bool {
    let Some(arena) = arena else {
        return false;
    };
    let caps = core_bridge::with_machine(|m| rig(m, root, us));
    let Some(caps) = caps else {
        let mut w = PlatformWriter(platform);
        let _ = writeln!(
            w,
            "# product ns: rig=0 failclos=1 (ns.vidl se tra loi co ten)"
        );
        return false;
    };
    state.load_early(root, Some(arena), &caps, scratch)
}
