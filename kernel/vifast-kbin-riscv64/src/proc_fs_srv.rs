// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-422c`** (`D2-271` mục 3, `D2-274` R2/R4, `D2-275` Q5) — rig cap của **`fs_qemu`** (driver
//! `virtio-blk` + `vifast-fs` **U-mode**) trên ảnh sản phẩm riscv64: cấp **năm** cap hạ tầng
//! `BootCapLayout` v3 (ô `35..39`) + TCB/SC, **copy** hai endpoint `fs` (slot 7)/`ep::REPLY` của cspace
//! gốc vào cnode riêng của tiến trình, rồi để `proc_rt` chạy nó **mỗi vòng** (vòng phục vụ).
//!
//! # Đây là **toàn bộ** phần đĩa/FS còn lại của kernel
//!
//! `KT-422c` đã xoá `proc_fs.rs` (dịch vụ FS của kernel), `plat-*/src/virtio_blk.rs` (driver
//! S-mode) và gỡ `vifast-fs`/`vifast-vfs` khỏi `v2/kernel/*/Cargo.toml`. Kernel chỉ còn **hai**
//! việc, **không** phải driver, **không** phải FS:
//!
//! 1. [`open`] — gọi [`vifast_plat_riscv64::pci::init_for`] để **gán BAR** cho `virtio-blk`
//!    (firmware-less `rv`: QEMU `virt` không có firmware nào gán BAR; đây là chính sách của
//!    **nền tảng**, không phải driver) rồi trả `NoDevice` **sạch** khi không có đĩa (boot tiếp —
//!    `KT-342a`);
//! 2. [`build`] — dựng cspace riêng của `fs_qemu` với năm cap boot + TCB/SC + **hai cap copy**
//!    endpoint (request/reply) của cspace gốc + **một** `Reply` riêng ở [`FS_REPLY_SLOT`]
//!    (`KT-447`: reply cap cho `Call` chặn; cùng khuôn `NS_REPLY_SLOT` của `proc_namesrv`).
//!
//! Mọi thứ khác (PCI ECAM/BAR, DMA, virtqueue, `vifast-fs`, giao thức `OP_*`/`FS_REQ`) chạy
//! **trong** `fs_qemu` (`v2/user/programs/fs_qemu.rs`, `#![forbid(unsafe_code)]` ở các crate nó
//! link) — bằng chứng QEMU thật nằm ở `v2/test/boot/product-riscv64.sh` (dòng `# blk:`/`# fs:` do
//! chính U-mode in).
//!
//! # Vì sao **copy** endpoint thay vì mở endpoint mới
//!
//! Shell/procsrv nói cùng giao thức với dịch vụ FS **cũ** (`fs` (slot 7) slot 7, reply `ep::REPLY`
//! slot 4 — bố cục cspace cố định từ `KT-77b`). Endpoint là **object**: copy cap sang cnode của
//! `fs_qemu` cho nó `NBRecv` đúng object mà shell `NBSend` vào, và `NBSend` reply đúng object mà
//! shell `NBRecv` — **0 đổi byte** phía shell, **0** dòng logic FS trong kernel.
//!
//! # `ram_untyped` 8 MiB căn 2 MiB (`D2-275` Q5 #1)
//!
//! `RAM_ARENA_BASE = 0x8240_0000` (sau arena `U2` `0x8100_0000+512 KiB`, ring prod
//! `0x8120_0000+512 KiB`, arena probe `0x8110_0000`, arena netsrv `0x8140_0000+8 MiB`) và **PA
//! nhãn = PA thật** (`RAM_PA_BASE = 0x82C0_0000`) ⇒ `Frame.GetAddress` trả đúng địa chỉ RAM QEMU
//! để thiết bị DMA vào (IOVA = PA).
//!
//! `pci_mmio` là `Untyped` **Device** có PA nhãn = [`vifast_plat_riscv64::pci::BAR_ASSIGN_BASE`]
//! (leaf BAR mà [`vifast_plat_riscv64::pci::init_for`] vừa gán cho `VirtioKind::Blk`) ⇒
//! `Retype(Frame, 21)` **đầu tiên** của driver rơi đúng leaf đó (`D2-99(f)`: driver không chọn
//! offset, watermark tuần tự).

use core::fmt::Write;

use vifast_core::{ObjId, ObjType, SlotRef};
use vifast_plat_common::PlatformWriter;
use vifast_plat_riscv64::pci::{self};
use vifast_plat_riscv64::pci::{PciError, VirtioKind};
use vifast_plat_riscv64::user;
use vifast_plat_riscv64::{core_bridge, Riscv64Virt};

use crate::proc_abi::ep;

use crate::proc_abi::{SLOT_CSPACE, TCB_SLOT_SELF};

// ---------------------------------------------------------------------------------------------
// Ô cspace **riêng** của fs_qemu (không thuộc `proc_abi`: app thường không thấy cap nào ở đây)
// ---------------------------------------------------------------------------------------------

/// Ô `SchedContext` của fs_qemu trong cnode riêng.
pub const FS_SC_SLOT: usize = 30;
/// Cỡ cnode của fs_qemu: **64 ô** như cnode gốc (đủ `0..42` cho cap boot + ô nháp Retype).
pub const FS_CNODE_SLOTS: usize = 64;

/// **`KT-447`** (`D2-314`) — ô `Reply` **riêng** của `fs_qemu`: nơi kernel cài reply cap của
/// **người gọi `Call`** ở mỗi lượt `Recv(FS, FS_REPLY_SLOT)` (cùng khuôn [`crate::proc_namesrv`]
/// `NS_REPLY_SLOT` = 29).
///
/// Vì sao cần **object** `Reply` chứ không chỉ endpoint: `Call` chặn của kernel chỉ trả lời được
/// khi bên nhận `Recv` **kèm reply slot** đang giữ một `Reply` (`core_ipc::recv` →
/// `require_cap_type(…, ObjType::Reply)`); U-mode **không** `Retype` được `Reply`
/// (`invoke::retype` chỉ cài `Frame`/`PageTable`/`VSpace` ⇒ `NotSupported` 18), nên kernel phải
/// cấp — đúng lý do `proc_namesrv::rig` dựng `NS_REPLY_SLOT`.
///
/// Ô **33** trống trong bố cục cnode fs (đo từ **mã**, không đoán): `4` (`ep::REPLY`), `7`
/// (`ep::FS`), `10` (TCB), `11/12` (ô dự phòng cap nhận), `13..16` (receive window), `20` (cspace
/// self), `30` (SC), `35..39` (năm cap boot), `40` (Frame BAR), `41` (Frame DMA), `43` (Frame
/// chia sẻ `blk.vidl`), `44` (`SLOT_BLK_CAP`), `45` (Frame IPC buffer), `46/47`
/// (`ep::BLK_REQ`/`ep::BLK_REPLY`).
///
/// **Ô 41 là bẫy** (đo được, lượt chẩn đoán có in thêm `Debug`):
/// `# fs: no device ecam_pa=0x30000000 err=Driver` / `dbg=Driver(NotSupported)` — `41` là
/// `SLOT_DMA_FRAME` của driver, `Retype(Frame)` vào đó gặp cap `Reply` sẵn ⇒ hỏng. Chọn **ô trống
/// thật** (33), không đụng ô đang dùng.
pub const FS_REPLY_SLOT: usize = 33;

/// Ô cap **Frame IPC buffer** (1 trang) trong cnode fs — kernel bind vào TCB để `Recv` đọc được
/// header 60 word (`[calling.riscv64].ipc_buffer`); thiếu ⇒ `Recv` trả `Alignment` (5).
const SLOT_IPC_FRAME: usize = 45;

/// **`KT-474b`** — ô cap `Notification` của đường ngắt `virtio-blk` (do **rig** cấp; U-mode
/// **không** `Retype` được `Notification` qua invocation). Chọn **48** vì cnode fs đã kín `43..47`
/// (`43` Frame chia sẻ `blk.vidl`, `44` `SLOT_BLK_CAP`, `45` Frame IPC buffer, `46/47`
/// `ep::BLK_REQ`/`ep::BLK_REPLY` — xem [`FS_REPLY_SLOT`]) và ba ô nháp `Retype` `40..=42` của
/// chương trình phải giữ **trống** để `IrqControl.GetLine` (cấp handler vào ô trống **đầu tiên**)
/// không đè lên chúng — cùng ràng buộc `KT-474` đã ghim cho `product-input`.
#[allow(dead_code)] // ảnh không `profile-general` không dùng ô này (giữ hằng để một nguồn)
pub const FS_NTFN_SLOT: usize = 48;

/// Ô cap `VSpace` của chính fs_qemu (`BootCapLayout.self_vspace`).
pub const SELF_VSPACE: usize = 35;
/// Ô cap `Untyped` RAM 8 MiB (`BootCapLayout.ram_untyped`).
pub const RAM_UNTYPED_SLOT: usize = 36;
/// Ô cap `IrqControl` (`BootCapLayout.irq_ctrl`).
pub const IRQ_CTRL_SLOT: usize = 37;
/// Ô cap `Frame` 2 MiB ECAM (`BootCapLayout.pci_ecam`).
pub const PCI_ECAM_SLOT: usize = 38;
/// Ô cap `Untyped` Device leaf BAR (`BootCapLayout.pci_mmio`).
pub const PCI_MMIO_SLOT: usize = 39;

// ---------------------------------------------------------------------------------------------
// Vùng RAM/PA của hai Untyped — **ngoài** mọi vùng đã dùng (xem đầu tệp)
// ---------------------------------------------------------------------------------------------

/// Arena **thật** của `ram_untyped` — 8 MiB trong RAM QEMU `virt` (`0x8000_0000..0x8800_0000`),
/// **sau** arena netsrv `0x8140_0000+8 MiB` (kết thúc `0x81C0_0000`) và cửa sổ PA của nó.
pub const RAM_ARENA_BASE: u64 = 0x8240_0000;
/// Cỡ arena `ram_untyped`: **8 MiB** = 4 khối 2 MiB (`D2-275` Q5 #1).
pub const RAM_ARENA_BYTES: u32 = 8 * 1024 * 1024;
/// Cửa sổ **PA** của `ram_untyped` — **sau** arena (arena cấp PageTable, cửa sổ PA cấp Frame):
/// hai vùng **phải rời nhau** (bài học `KT-421c`: đặt trùng thì bảng trang của `Frame.Map` zero
/// đè root PageTable ⇒ `Obj(AlreadyMapped)`). Vùng này là RAM thật nên DMA dùng PA thật.
pub const RAM_PA_BASE: u64 = 0x82C0_0000;

/// Arena (byte thật) của `pci_mmio` — 4 KiB trong khoảng trống `0x8230_0000..0x8240_0000`
/// (không bao giờ bị ghi: `Untyped` **Device** chỉ dùng để `Retype(Frame, 21)` nhãn).
///
/// **KT-680** — chỉ đường probe/`ktest` dùng cửa sổ này; ảnh sản phẩm fs không cấp Untyped
/// Device riêng (dùng `DEV_PA_BASE` của `proc_pci`). `#[cfg]` tường minh thay vì xoá hằng
/// (vẫn là nguồn sự thật bố cục cho probe).
#[cfg(feature = "ktest")]
pub const DEV_ARENA_BASE: u64 = 0x8230_0000;
/// Cỡ arena `pci_mmio` (4 KiB — `Untyped` cần **một** trang byte; `Frame` chỉ tiêu cửa sổ PA nhãn).
#[cfg(feature = "ktest")]
pub const DEV_ARENA_BYTES: u32 = 4096;
/// **KT-682** — cửa sổ **PA nhãn** của `pci_mmio` (đọc runtime): đúng leaf BAR mà
/// `pci::init_for(VirtioKind::Blk)` gán — cửa sổ **MMIO64 từ DTB** khi dùng được,
/// không còn hằng `BAR_ASSIGN_BASE` biên dịch.
pub fn dev_pa_base() -> u64 {
    pci::runtime_bar_base(VirtioKind::Blk)
}

/// Lỗi mở đĩa của ảnh sản phẩm — tách "không có thiết bị" khỏi "có thiết bị nhưng hỏng".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FsOpenError {
    /// Không tìm thấy `virtio-blk` ⇒ **chạy tiếp không FS** (kernel in `# product fs: no device`).
    NoDevice,
    /// Có thiết bị nhưng `pci::init_for`/gán BAR hỏng ⇒ PANIC có tên (fail-closed).
    Device(&'static str),
}

impl FsOpenError {
    /// Lý do dạng chữ cho `proc_rt::fail`.
    pub const fn reason(self) -> &'static str {
        match self {
            FsOpenError::NoDevice => "pci blk: khong tim thay thiet bi",
            FsOpenError::Device(why) => why,
        }
    }
}

/// Gán BAR cho `virtio-blk` ở **S-mode** (firmware-less `rv`) — **không** mở driver, không mount.
pub fn open() -> Result<(), FsOpenError> {
    match pci::init_for(VirtioKind::Blk) {
        Ok(_) => Ok(()),
        Err(fail) if fail.error == PciError::NoDevice => Err(FsOpenError::NoDevice),
        Err(fail) => Err(FsOpenError::Device(fail.error.name())),
    }
}

/// Kết quả dựng: TCB của fs_qemu mà `proc_rt` cần để chạy lượt U-mode.
pub struct FsRig {
    /// Object TCB của `fs_qemu` (để `turn`/`start_tcb`).
    pub tcb_obj: ObjId,
    /// **`KT-423g`** (`D2-278`) — CNode **riêng** của rig FS: nguồn **copy** cap hạ tầng cho ảnh
    /// driver NVMe (`proc_nvme::lend`) — cùng object (`Untyped` RAM/BAR, `Frame` ECAM), khác
    /// cspace, nên **không** đốt khe `Untyped` nào (ảnh `product-all` đã dùng 6/6).
    pub cnode: ObjId,
}

/// Tạo **nguồn nhớ** của fs_qemu: `Untyped` RAM 8 MiB căn 2 MiB (`D2-275` Q5 #1).
///
/// Dùng làm `load_untyped` cho `load_init_slot` (ảnh ~120 KiB text/rodata) **và** arena DMA còn
/// lại của driver (ô 36) — cùng một `Untyped`, không đốt thêm khe.
pub fn arena(
    m: &mut vifast_plat_riscv64::KernelMachine,
) -> Result<vifast_core::CapId, FsOpenError> {
    m.add_vm_untyped(RAM_ARENA_BASE, RAM_ARENA_BYTES, RAM_PA_BASE)
        .map_err(|_| FsOpenError::Device("khong tao duoc ram_untyped fs_qemu"))
}

/// Dựng cspace riêng của `fs_qemu` + TCB/SC + năm cap boot + **copy** hai endpoint của cspace gốc.
///
/// `root` là CNode gốc ảnh sản phẩm; `us` là cap `Untyped` core ở ô 0 (cùng nguồn byte với
/// `proc_netsrv::build`); `vspace` là cap `VSpace` của chương trình do loader trả.
pub fn build(
    m: &mut vifast_plat_riscv64::KernelMachine,
    root: ObjId,
    us: SlotRef,
    vspace: vifast_core::CapId,
    ram: vifast_core::CapId,
    reuse: Option<ObjId>,
    ipc_frame: vifast_core::CapId,
) -> FsRig {
    // 1) CNode riêng 64 ô — fs_qemu **không** dùng chung cspace với shell (app thường `35..39`
    //    = `0xFFFF`, đúng `D2-274` §2 ca âm).
    let cnode = m.add_cnode(FS_CNODE_SLOTS);
    let self_cap = m.root_cap(cnode);
    m.put_cap(cnode, SLOT_CSPACE, self_cap)
        .expect("KT-422c: cspace self");

    // 2) Năm cap hạ tầng — đúng ô/thứ tự `D2-274` §2.
    m.put_cap(cnode, SELF_VSPACE, vspace)
        .expect("KT-422c: cap self_vspace");
    // **`KT-422c`** — ảnh `product-all` dùng lại **đúng** `Untyped` RAM 8 MiB của netsrv (khe
    // 6/6 đã dùng): **copy** cap từ cnode netsrv sang cnode fs (cùng object) — `put_cap` không
    // dùng được vì cap gốc đã **chuyển** vào cnode netsrv lúc build (bài học `KT-421c`).
    match reuse {
        Some(src) => {
            m.copy(
                SlotRef::new(src, RAM_UNTYPED_SLOT),
                SlotRef::new(cnode, RAM_UNTYPED_SLOT),
            )
            .expect("KT-422c: copy ram_untyped netsrv -> fs");
        }
        None => {
            m.put_cap(cnode, RAM_UNTYPED_SLOT, ram)
                .expect("KT-422c: cap ram_untyped");
        }
    }
    let irq_obj = m.add_kernel_object(ObjType::IrqControl);
    let irq_cap = m.root_cap(irq_obj);
    m.put_cap(cnode, IRQ_CTRL_SLOT, irq_cap)
        .expect("KT-422c: cap irq_ctrl");
    // **`KT-474b`** (Đợt 3b `D2-323`) — `Notification` **duy nhất** của đường ngắt `virtio-blk`:
    // driver bind 1:1 bằng `IrqHandler.SetNotification` rồi `Notification.Wait`; kernel giao ngắt
    // của line PCI INTx vào đúng object này. Ô **43** — sau ba ô nháp `Retype` của chương trình
    // (`40..=42`, `fs_qemu.rs`) để `IrqControl.GetLine` (cấp handler vào ô trống **đầu tiên**)
    // không đè lên ô nháp nào; cùng ràng buộc ô nháp mà `KT-474` đã ghim cho `product-input`.
    // **`KT-474b`** — chỉ ảnh `product-general` (`profile-general`) cấp: ảnh Mission
    // `product-all` giữ nguyên số object/cap và hành vi poll cũ (không đổi byte ảnh đang xanh).
    #[cfg(all(feature = "profile-general", not(feature = "blk-no-irq")))]
    {
        let ntfn = m
            .retype(us, ObjType::Notification, 0, 0)
            .expect("KT-474b: retype notification fs_qemu");
        m.put_cap(cnode, FS_NTFN_SLOT, ntfn)
            .expect("KT-474b: cap notification fs_qemu");
    }
    let ecam = m
        .add_boot_frame(pci::ECAM_BASE, 21)
        .expect("KT-422c: add_boot_frame ECAM 2 MiB");
    m.put_cap(cnode, PCI_ECAM_SLOT, ecam)
        .expect("KT-422c: cap pci_ecam");
    // **`KT-422c`** — ô 39 (`pci_mmio`) là **`Frame` 2 MiB** của leaf BAR (`add_boot_frame`) —
    // **không** `Untyped` Device: ảnh `product-all` dùng **6/6** khe `Untyped` (`MAX_UNTYPEDS` là
    // hằng bố cục — không nới). Chương trình tự `Frame.Map` ô 39 (cùng cơ chế ô 38 ECAM), rồi
    // `Blksrv::new_mapped` dùng PA thật từ `Frame.GetAddress` — 0 khe mới.
    let bar = m
        .add_boot_frame(dev_pa_base(), 21)
        .expect("KT-422c: add_boot_frame BAR blk 2 MiB");
    m.put_cap(cnode, PCI_MMIO_SLOT, bar)
        .expect("KT-422c: cap pci_mmio (Frame BAR)");

    // 3) **Copy** hai endpoint của cspace gốc (cùng object, khác cspace) — shell giữ nguyên bố
    //    cục `fs` (slot 7)/`ep::REPLY`; fs_qemu nhận/trả lời trên **đúng** hai object đó.
    m.copy(SlotRef::new(root, ep::FS), SlotRef::new(cnode, ep::FS))
        .expect("KT-422c: copy fs (slot 7) sang cnode fs_qemu");
    m.copy(
        SlotRef::new(root, ep::REPLY),
        SlotRef::new(cnode, ep::REPLY),
    )
    .expect("KT-422c: copy ep::REPLY sang cnode fs_qemu");

    // 3b) **`KT-447`** (`D2-314`) — **`Reply` cap** cho `Call` chặn: `fs_qemu` gọi
    //     `Recv(ep::FS, FS_REPLY_SLOT)` rồi `Send(FS_REPLY_SLOT)` để trả lời người gọi (khuôn
    //     `proc_namesrv::build` bước (3) `NS_REPLY_SLOT`). Object `Reply` là **core object** nên
    //     `retype` hợp lệ ở đây; U-mode **không** tự `Retype(Reply)` được (`NotSupported` 18) —
    //     thiếu cap này thì kernel đánh `Cancelled` (15) cho người gọi và **không** có reply
    //     (đo được ở `KT-438`: client đọc vùng nhận cũ ⇒ `BadReply`).
    let reply_obj = m
        .retype(us, ObjType::Reply, 0, 0)
        .expect("KT-447: retype reply fs_qemu");
    m.put_cap(cnode, FS_REPLY_SLOT, reply_obj)
        .expect("KT-447: cap reply fs_qemu");

    // 4) TCB + SchedContext của fs_qemu — cùng nguồn byte (`us`) với procsrv/shell/probe.
    let tcb_cap = m
        .retype(us, ObjType::Tcb, 0, 0)
        .expect("KT-422c: retype tcb fs_qemu");
    m.put_cap(cnode, TCB_SLOT_SELF, tcb_cap)
        .expect("KT-422c: cap tcb fs_qemu");
    let sc_cap = m
        .retype(us, ObjType::SchedContext, 0, 0)
        .expect("KT-422c: retype sc fs_qemu");
    m.put_cap(cnode, FS_SC_SLOT, sc_cap)
        .expect("KT-422c: cap sc fs_qemu");
    let tcb = SlotRef::new(cnode, TCB_SLOT_SELF);
    let tcb_obj = m.cap_obj(tcb_cap).expect("KT-422c: tcb obj fs_qemu");
    // **`KT-422c`** — bind **IPC buffer** (trang loader đã map ở `USER_IPC_BUFFER_VA`): `tcb_configure`
    // trần không bind ⇒ mọi `Recv` trả `Alignment` (5) — đo được `# fs: recv busy n=1 code=5`.
    m.put_cap(cnode, SLOT_IPC_FRAME, ipc_frame)
        .expect("KT-422c: cap ipc buffer fs_qemu");
    m.tcb_configure_with_ipc_buffer(
        tcb,
        Some(SlotRef::new(cnode, SLOT_CSPACE)),
        Some((
            SlotRef::new(cnode, SLOT_IPC_FRAME),
            vifast_plat_riscv64::ipc_buffer::USER_IPC_BUFFER_VA,
        )),
    )
    .expect("KT-422c: cspace + ipc buffer fs_qemu");
    m.sched_control_configure(
        SlotRef::new(root, crate::proc_abi::ep::CTL),
        SlotRef::new(cnode, FS_SC_SLOT),
        1_000,
        10_000,
    )
    .expect("KT-422c: SC fs_qemu");
    m.set_sched_params(tcb, Some(SlotRef::new(cnode, FS_SC_SLOT)))
        .expect("KT-422c: params fs_qemu");
    // Ưu tiên **cao hơn shell**: khi shell `NBSend` request rồi `NBRecv` chờ, fs_qemu phải chạy
    // lượt kế để trả lời (cùng lý do `PRIO_SERVER` của netsrv).
    m.tcb_set_priority(tcb, 6, 10)
        .expect("KT-422c: priority fs_qemu");
    m.start_tcb(tcb_obj).expect("KT-422c: start fs_qemu");

    FsRig { tcb_obj, cnode }
}

// ---------------------------------------------------------------------------------------------
// Nạp + chạy-lượt-đầu của `fs_qemu` (chuyển từ `proc_rt` — trần R1 `1500` dòng, `D2-301`)
// ---------------------------------------------------------------------------------------------

/// Ô tác vụ của `fs_qemu` trong bảng TCB kernel dựng (trước đây ở `proc_rt`).
pub const SLOT_FS: usize = 4;

/// Chương trình `fs_qemu` do `build.rs` sinh (cùng `OUT_DIR` với `proc_rt`): nạp **từ tệp này**
/// để cả logic nạp + logic arena nằm một chỗ, và `proc_rt` không vượt trần R1.
static FS_QEMU_ELF: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/fs_qemu.elf"));

/// **`KT-422c`** — nạp `fs_qemu.elf` vào ô [`SLOT_FS`] từ `ram`, dựng cspace riêng, in dòng
/// evidence `# product fs: …` và trả `(Task, FsRig)` để `proc_rt` chạy nó **mỗi vòng** chính
/// (chương trình **sống tới khi shell `Exit`** nên **không** `release()` ở đây).
///
/// `ram` là `Untyped` RAM 8 MiB (nguồn byte cho **cả** ảnh lẫn `exec` con); `reuse` là cnode
/// chứa **cùng** arena ở ô [`RAM_UNTYPED_SLOT`] — đường có NIC: netsrv; đường **không** NIC
/// (`KT-439`): cnode chia sẻ dựng trước probe PCI — `None` ⇒ [`build`] đặt cap `ram` trực tiếp.
pub(crate) fn boot(
    platform: &Riscv64Virt,
    root: ObjId,
    ram: vifast_core::CapId,
    reuse: Option<ObjId>,
    task: &mut crate::proc_rt::Task,
    scratch: &mut vifast_plat_riscv64::user::LoadedInit,
) -> Option<FsRig> {
    // **`KT-422c`** — stack **3 trang**: `Fs` nay ở `.bss` (`StaticSlot` + `initialize()` tại chỗ)
    // nên chỉ cần buffer mount ~1 KiB (bản cũ 12 trang vì `Fs` sống trên stack); giữ ngân sách
    // mapping 64 cho `exec` (`shell 28 + fs 24 + con 12`, đo `Load(Obj(NotEnoughMemory))` ở 8
    // trang). **`KT-436b`** — **giữ 3 trang**: đã thử 2 trang và ĐO ĐƯỢC stack tràn
    // (`scause=0xf stval=0x400fdec8` — ngay dưới guard của stack 2 trang) ngay trong `mount`;
    // `Fs` ở `.bss` nhưng đường `mount/handle` cần hơn 8 KiB. Bù lại ô mapping bằng `procsrv`
    // 1 trang (đo `vram` không đổi).
    // **`KT-892`** (`DM-21b`) — nạp **tại chỗ** vào `scratch` (`BOOT_LOAD`), không trả
    // `LoadedInit` 1.256/2.024 B theo giá trị; `task` chỉ nhận ảnh sau mọi kiểm đạt.
    if let Err(error) = user::load_init_slot_with_stack_into(FS_QEMU_ELF, ram, SLOT_FS, 3, scratch)
    {
        let mut w = PlatformWriter(platform);
        let _ = writeln!(
            w,
            "# product load: fs_qemu that bai kind={} ({:?})",
            error.name(),
            error
        );
        return None;
    }
    let loaded = &mut *scratch;
    if !loaded.check_ok || loaded.wx_pages != 0 || !loaded.high_half_unmapped {
        crate::proc_rt::fail(platform, "fs_qemu: ke hoach nap sai (W^X/cờ)");
    }
    // **`KT-422c`** — trang IPC buffer của loader (VA `USER_IPC_BUFFER_VA`) để bind vào TCB fs
    // (`Recv` đọc header 60 word; thiếu ⇒ `Alignment` 5).
    let mut ipc_frame = None;
    for i in 0..FS_CNODE_SLOTS {
        if loaded.pages.va(i) == vifast_plat_riscv64::ipc_buffer::USER_IPC_BUFFER_VA {
            ipc_frame = Some(loaded.pages.cap(i));
            break;
        }
    }
    let Some(ipc_frame) = ipc_frame else {
        crate::proc_rt::fail(platform, "fs_qemu: khong tim thay trang IPC buffer");
    };
    let srv = core_bridge::with_machine(|m| {
        let srv = build(
            m,
            root,
            SlotRef::new(root, 0),
            loaded.vspace,
            ram,
            reuse,
            ipc_frame,
        );
        // **`KT-423h`** — kênh `blk.vidl` giữa `fssrv` và `nvmesrv`: 3 Endpoint + 1 Frame 4 KiB
        // dùng chung, cấp **một lần** lúc boot; `exec` giữ cnode gốc nên ảnh driver thấy đúng ô
        // 43/46/47/48.
        let _ = crate::proc_nvme::publish(m, root, srv.cnode);
        srv
    });
    // **`KT-423g`** (`D2-278`) — nhớ CNode của rig FS: nguồn **copy** 5 cap hạ tầng cho ảnh
    // `/nvmesrv.elf` khi shell `run` nó (`proc_nvme::lend`).
    crate::proc_nvme::remember_fs(srv.cnode);
    // **`KT-423g`** — khung **2 MiB** cho arena DMA của driver NVMe, retype từ `Untyped` **nạp
    // ảnh** (ô 0 của cnode gốc — cap `Untyped` lõi; `Untyped` RAM của rig FS đã cạn:
    // `NotEnoughMemory` 9).
    if let Ok(frame) = core_bridge::with_machine(|m| {
        m.retype(SlotRef::new(root, 0), vifast_core::ObjType::Frame, 21, 0)
    }) {
        crate::proc_nvme::remember_dma_frame(frame);
    }
    {
        let mut w = PlatformWriter(platform);
        let _ = writeln!(
            w,
            "# product fs: u-mode rig ram_untyped=8MiB dev_pa=0x{:x} ecam=0x{:x} tcb={} mappings={}",
            dev_pa_base(),
            vifast_plat_riscv64::pci::ECAM_BASE,
            srv.tcb_obj,
            vifast_plat_riscv64::obj::layer().counts().mappings
        );
    }
    // **`KT-892`** — `Task` nhận ảnh **tại chỗ**: `reset` → `adopt_loaded` → `prime` (SP +
    // `sepc = entry`), không `Task::new(SLOT_FS, loaded, TrapFrame::zeroed())` trên stack.
    task.reset(SLOT_FS);
    task.adopt_loaded(loaded);
    task.prime();
    Some(srv)
}
