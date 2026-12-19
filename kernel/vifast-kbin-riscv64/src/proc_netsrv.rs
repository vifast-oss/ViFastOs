// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-421c`** (`D2-271` mục 3, `D2-274` R2/R4, `D2-275` Q5) — rig cap của **`netsrv` U-mode**
//! trên ảnh **sản phẩm** riscv64: cấp đúng **năm** cap hạ tầng `BootCapLayout` v3 (ô `35..39`) +
//! cnode/tcb/sc, rồi để `proc_rt` chạy `netsrv_qemu.elf` **một lượt**.
//!
//! # Đây là **toàn bộ** phần mạng còn lại của kernel
//!
//! `KT-421c` đã xoá `net_svc.rs` (dịch vụ `NetPing`), `proc_net.rs` cũ (mở PCI/DHCP/ARP ở S-mode)
//! và `plat-*/src/{virtio_net,tcp}.rs`. Kernel chỉ còn **hai** việc, không phải driver:
//!
//! 1. [`open`] — gọi [`vifast_plat_riscv64::pci::init_for`] để **gán BAR** (firmware-less `rv`:
//!    QEMU `virt` không có firmware nào gán BAR; đây là chính sách của **nền tảng**, không phải
//!    driver) rồi trả `NoDevice` **sạch** khi không có NIC (boot tiếp không mạng — `KT-342a`);
//! 2. [`build`] — dựng cspace riêng của `netsrv` với năm cap boot (self_vspace/ram_untyped/
//!    irq_ctrl/pci_ecam/pci_mmio) + TCB/SC + endpoint request/reply nội ảnh.
//!
//! Mọi thứ khác (PCI ECAM/BAR, DMA, virtqueue, DHCP/ARP/ICMP/UDP/DNS/TCP, `socket.vidl`) chạy
//! **trong** `netsrv` (`v2/user/netsrv/`, `#![forbid(unsafe_code)]`) — bằng chứng QEMU thật nằm ở
//! `v2/test/boot/product-riscv64.sh` (dòng `# net:` do chính U-mode in).
//!
//! # `ram_untyped` 8 MiB căn 2 MiB (`D2-275` Q5 #1)
//!
//! `RAM_ARENA_BASE = 0x8110_0000` (sau arena `U2` `0x8100_0000 + 512 KiB`) và **PA nhãn = PA
//! thật** (`RAM_PA_BASE = RAM_ARENA_BASE`) ⇒ `Frame.GetAddress` trả đúng địa chỉ RAM QEMU để
//! thiết bị DMA vào (IOVA = PA). Trước `KT-421c` `proc_pci` dùng PA nhãn giả `0xC200_0000` (chỉ đủ
//! cho probe **không** DMA); driver thật **bắt buộc** PA thật.
//!
//! `pci_mmio` là `Untyped` **Device** có PA nhãn = [`vifast_plat_riscv64::pci::BAR_ASSIGN_BASE_NET`]
//! (leaf BAR mà [`vifast_plat_riscv64::pci::init_for`] vừa gán) ⇒ `Retype(Frame, 21)` **đầu tiên**
//! của driver rơi đúng leaf đó (`D2-99(f)`: driver không chọn offset, watermark tuần tự).

use vifast_core::{ObjId, ObjType, SlotRef};
use vifast_plat_common::PlatformWriter;
use vifast_plat_riscv64::pci::{self};
use vifast_plat_riscv64::pci::{PciError, VirtioKind};
use vifast_plat_riscv64::user::{self, Stop};
use vifast_plat_riscv64::{core_bridge, Riscv64Virt};

use core::fmt::Write;

use crate::proc_abi::SLOT_NETSRV;

use crate::proc_abi::{SLOT_CSPACE, TCB_SLOT_SELF};

/// **`KT-436b`** — ELF U-mode của netsrv (`build.rs` sinh cùng ảnh sản phẩm).
///
/// **`KT-421c`** — ảnh `netsrv_qemu.elf` phải **nhỏ** để vừa **64 slot mapping** của VM
/// (`MAX_MAPPINGS`, bất biến `Machine`): ảnh ~86 KiB = 21 trang + 8 trang stack + IPC đẩy tổng
/// mapping sống tới ~60, nên KHÔNG được sống đồng thời với `fs_qemu` (30) + shell (18) — xem
/// `JOURNAL/kt436b-*` (đo được, không suy đoán). `-C opt-level=z` + `panic=abort` + `strip` chỉ
/// ảnh hưởng **kích thước**, không đổi ngữ nghĩa.
pub static NETSRV_ELF: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/netsrv_qemu.elf"));

/// Số lượt U-mode tối đa chạy `netsrv` **ngay trong khối nạp** (`KT-421c`): đủ cho DHCP + ping +
/// hai phiên `socket.vidl` + `SERVE_TURNS` vòng phục vụ rồi `Exit` (mỗi lượt là một `turn`).
const NETSRV_BOOT_TURNS: usize = 64;

// ---------------------------------------------------------------------------------------------
// Ô cspace **riêng** của netsrv (không thuộc `proc_abi`: app thường không thấy cap nào ở đây)
// ---------------------------------------------------------------------------------------------

/// Ô `Endpoint` request của server — client `socket.vidl` gửi vào (`NBSend`).
pub const NETSRV_SLOT_REQ: usize = 9;
/// Ô `Endpoint` reply của server — server `NBSend` kết quả về.
pub const NETSRV_SLOT_REPLY: usize = 15;
/// Ô `Endpoint` fault của netsrv (`Exit` đi hàng gửi — D2-25).
const NETSRV_SLOT_FAULT: usize = 4;
/// Ô `SchedContext` của netsrv trong cnode riêng.
pub const NETSRV_SC_SLOT: usize = 30;
/// Cỡ cnode của netsrv: **64 ô** như cnode gốc (đủ `0..42` cho cap boot + ô nháp Retype).
pub const NETSRV_CNODE_SLOTS: usize = 64;

/// Ô cap `VSpace` của chính netsrv (`BootCapLayout.self_vspace`).
pub const SELF_VSPACE: usize = 35;
/// Ô cap `Untyped` RAM 8 MiB (`BootCapLayout.ram_untyped`).
pub const RAM_UNTYPED_SLOT: usize = 36;
/// Ô cap `IrqControl` (`BootCapLayout.irq_ctrl`).
pub const IRQ_CTRL_SLOT: usize = 37;
/// **`KT-474b`** — ô cap `Notification` của đường ngắt `virtio-net` (rig cấp; ô **43** sau ba ô
/// nháp `Retype` `40..=42` — xem `FS_NTFN_SLOT` của `proc_fs_srv`). Không cấp dưới
/// `net-no-irq` (ca âm KT-474b) nên hằng được `#[cfg]` cùng chỗ dùng (**KT-680**).
#[cfg(not(feature = "net-no-irq"))]
pub const NETSRV_NTFN_SLOT: usize = 43;
/// Ô cap `Frame` 2 MiB ECAM (`BootCapLayout.pci_ecam`).
pub const PCI_ECAM_SLOT: usize = 38;
/// Ô cap `Untyped` Device leaf BAR (`BootCapLayout.pci_mmio`).
pub const PCI_MMIO_SLOT: usize = 39;

// ---------------------------------------------------------------------------------------------
// Vùng RAM/PA của hai Untyped — **ngoài** mọi vùng đã dùng (xem đầu tệp)
// ---------------------------------------------------------------------------------------------

/// Arena **thật** của `ram_untyped` — 8 MiB trong RAM QEMU `virt`, **sau** arena `U2` của pha shell
/// (`0x8100_0000+512 KiB`), console ring của U2 (`PROD_PA_BASE = 0x8120_0000+512 KiB`) và arena
/// probe PCI (`0x8110_0000+64 KiB`) — đo được: đặt ở `0x8110_0000` thì Frame của ảnh netsrv rơi
/// **vào** ring `0x8120_0000` ⇒ `Obj(AlreadyMapped)`.
pub const RAM_ARENA_BASE: u64 = 0x8140_0000;
/// Cỡ arena `ram_untyped`: **8 MiB** = 4 khối 2 MiB (`D2-275` Q5 #1).
pub const RAM_ARENA_BYTES: u32 = 8 * 1024 * 1024;
/// Cửa sổ **PA** của `ram_untyped` — **sau** arena (arena cấp PageTable, cửa sổ PA cấp Frame):
/// hai vùng **phải rời nhau** vì engine tính `PA = pa_base + offset` cho Frame còn PageTable lấy
/// `PA = arena_base + offset`; đặt trùng (bản đầu: cả hai `0x8140_0000`) thì bảng trang của
/// `Frame.Map` **zero đè** root PageTable ⇒ `Obj(AlreadyMapped)`. Vùng này là RAM thật nên DMA
/// dùng PA thật (`IOVA = PA`).
pub const RAM_PA_BASE: u64 = 0x81C0_0000;

/// Arena (byte thật) của `pci_mmio` — 4 KiB trong khoảng trống `0x8128_0000..0x8140_0000`
/// (không bao giờ bị ghi: `Untyped` **Device** chỉ dùng để `Retype(Frame, 21)` nhãn).
pub const DEV_ARENA_BASE: u64 = 0x8130_0000;
/// Cỡ arena `pci_mmio` (4 KiB — `Untyped` cần **một** trang byte; `Frame` chỉ tiêu cửa sổ PA nhãn).
pub const DEV_ARENA_BYTES: u32 = 4096;
/// **KT-682** — PA nhãn runtime của `pci_mmio` (đúng leaf BAR `init_for(Net)` gán).
pub fn dev_pa_base() -> u64 {
    pci::runtime_bar_base(VirtioKind::Net)
}

/// Lỗi mở mạng của ảnh sản phẩm — tách "không có thiết bị" khỏi "có thiết bị nhưng hỏng".
///
/// Cùng hợp đồng `KT-342a` (D2-249): **không** NIC ⇒ boot tiếp `# product net: no device`; có
/// thiết bị mà gán BAR hỏng ⇒ `fail` có tên (không chạy mạng dở).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NetOpenError {
    /// Không tìm thấy thiết bị mạng ⇒ **chạy tiếp không mạng**.
    NoDevice,
    /// Có thiết bị nhưng `pci::init_for`/gán BAR hỏng ⇒ PANIC có tên (fail-closed).
    Device(&'static str),
}

impl NetOpenError {
    /// Lý do dạng chữ cho `proc_rt::fail`.
    pub const fn reason(self) -> &'static str {
        match self {
            NetOpenError::NoDevice => "pci net: khong tim thay thiet bi",
            NetOpenError::Device(why) => why,
        }
    }
}

/// Gán BAR cho `virtio-net` ở **S-mode** (firmware-less `rv`) — **không** mở driver, không DHCP.
///
/// `pci::init_for` là chính sách của **nền tảng** (giữ nguyên từ trước `KT-421c`): quét ECAM, chọn
/// BAR, ghi địa chỉ trong cửa sổ MMIO PCI, bật command. Driver U-mode đọc lại BAR đó qua ECAM.
pub fn open() -> Result<(), NetOpenError> {
    match pci::init_for(VirtioKind::Net) {
        Ok(_) => Ok(()),
        Err(fail) if fail.error == PciError::NoDevice => Err(NetOpenError::NoDevice),
        // Có function nhưng capability/BAR/gán địa chỉ hỏng ⇒ fail-closed, **không** coi là
        // "máy không có mạng" (đúng tách của `KT-342a`).
        Err(fail) => Err(NetOpenError::Device(fail.error.name())),
    }
}

/// Kết quả dựng: TCB của netsrv mà `proc_rt` cần để chạy lượt U-mode.
pub struct NetRig {
    /// Object TCB của `netsrv` (để `turn`/`start_tcb`).
    pub tcb_obj: ObjId,
    /// Cap `Untyped` RAM 8 MiB (ô 36) — ảnh probe **dùng lại** cap này (cùng nguồn) thay vì
    /// đốt thêm một `Untyped`: trần `MAX_UNTYPED_SLOTS` của VM chỉ **6** và boot đã dùng đủ
    /// (core + U0/U1 + U2 + net ram/dev). Probe không chạm `ram_untyped`/`pci_mmio` khi
    /// `found=0`, nên dùng lại là đúng nghĩa "một nguồn nhớ, hai cspace".
    pub ram: vifast_core::CapId,
    /// Cap `Untyped` **Device** (ô 39) có PA nhãn = [`DEV_PA_BASE`] — chỉ **ảnh kiểm** đọc
    /// (probe PCI dùng lại); ảnh sản phẩm cấp cap rồi không giữ nữa. `#[cfg]` tường minh (**KT-680**).
    #[cfg(feature = "ktest")]
    pub dev: vifast_core::CapId,
    /// CNode riêng của netsrv — nguồn **copy** cap ô 36/39 cho probe (`CNode.Copy`, cùng object,
    /// khác cspace; `put_cap` không nhận cap đã nằm trong slot nên phải `copy`).
    pub cnode: ObjId,
}

/// Tạo **nguồn nhớ** của netsrv: `Untyped` RAM 8 MiB căn 2 MiB (`D2-275` Q5 #1).
///
/// Trả **cap gốc** (không đặt vào cnode nào) để `proc_rt` dùng nó làm `load_untyped` cho
/// `load_init_slot` — ảnh `netsrv_qemu.elf` (~86 KiB text/rodata) + stack 32 KiB + IPC/PageTable
/// không vừa arena `U0` 96 KiB (đo được: `load that bai kind=Obj(NotEnoughMemory)`). Sau khi nạp,
/// **[`build`] đặt đúng cap này vào ô 36**, watermark còn lại là arena DMA của driver — cùng một
/// `Untyped`, không đốt thêm khe (`MAX_UNTYPEDS` giữ nguyên).
pub fn arena(
    m: &mut vifast_plat_riscv64::KernelMachine,
) -> Result<vifast_core::CapId, NetOpenError> {
    m.add_vm_untyped(RAM_ARENA_BASE, RAM_ARENA_BYTES, RAM_PA_BASE)
        .map_err(|_| NetOpenError::Device("khong tao duoc ram_untyped netsrv"))
}

/// Dựng cspace riêng của `netsrv` + TCB/SC + năm cap boot + hai endpoint nội ảnh.
///
/// `root` là CNode gốc ảnh sản phẩm; `us` là cap `Untyped` core ở ô 0 (cùng nguồn byte với
/// `proc_pci::build`); `vspace` là cap `VSpace` của chương trình do loader trả.
///
/// **`KT-436b`** — `ns_grant` ⇔ `namesrv` đã nạp xong (`proc_rt` gọi `proc_namesrv::rig` +
/// `load_early` **trước** hàm này): copy `NS_EP` (cnode gốc ô 28) sang cnode netsrv ô 28 đúng
/// khuôn `KT-425` đã copy cho `fs`/`nvme`, để `Call(28)` của `ns.register(name="net")` tới được
/// server thật. `false` ⇔ không có namesrv ⇒ **không** copy: chương trình in
/// `InvalidCapability` có tên (fail-closed, đúng hành vi trước `KT-436b`) — không bao giờ để một
/// `Call` vào endpoint **không có người nhận** (sẽ chặn vô hạn).
pub fn build(
    m: &mut vifast_plat_riscv64::KernelMachine,
    root: ObjId,
    us: SlotRef,
    vspace: vifast_core::CapId,
    ram: vifast_core::CapId,
    ns_grant: bool,
) -> NetRig {
    // 1) CNode riêng 64 ô — netsrv **không** dùng chung cspace với shell/procsrv (app thường
    //    `35..39` = `0xFFFF`, đúng `D2-274` §2 ca âm).
    let cnode = m.add_cnode(NETSRV_CNODE_SLOTS);
    let self_cap = m.root_cap(cnode);
    m.put_cap(cnode, SLOT_CSPACE, self_cap)
        .expect("KT-421c: cspace self");

    // 2) Năm cap hạ tầng — đúng ô/thứ tự `D2-274` §2.
    m.put_cap(cnode, SELF_VSPACE, vspace)
        .expect("KT-421c: cap self_vspace");
    m.put_cap(cnode, RAM_UNTYPED_SLOT, ram)
        .expect("KT-421c: cap ram_untyped");
    let irq_obj = m.add_kernel_object(ObjType::IrqControl);
    let irq_cap = m.root_cap(irq_obj);
    m.put_cap(cnode, IRQ_CTRL_SLOT, irq_cap)
        .expect("KT-421c: cap irq_ctrl");
    // **`KT-474b`** (Đợt 3b `D2-323`) — `Notification` **duy nhất** của đường ngắt `virtio-net`:
    // `IrqHandler.SetNotification` bind 1:1 rồi `Notification.Wait` thay cho vòng `Yield`/poll
    // `used->idx`. Ô **43** — sau ô nháp `40..=42` mà chương trình `netsrv_qemu` dùng cho
    // `Retype` (cùng ràng buộc `KT-474`). Ca âm `net-no-irq`: **không** cấp (fail-closed).
    #[cfg(not(feature = "net-no-irq"))]
    {
        let ntfn = m
            .retype(us, ObjType::Notification, 0, 0)
            .expect("KT-474b: retype notification netsrv");
        m.put_cap(cnode, NETSRV_NTFN_SLOT, ntfn)
            .expect("KT-474b: cap notification netsrv");
    }
    let ecam = m
        .add_boot_frame(pci::ECAM_BASE, 21)
        .expect("KT-421c: add_boot_frame ECAM 2 MiB");
    m.put_cap(cnode, PCI_ECAM_SLOT, ecam)
        .expect("KT-421c: cap pci_ecam");
    let dev = m
        .add_vm_untyped(DEV_ARENA_BASE, DEV_ARENA_BYTES, dev_pa_base())
        .expect("KT-421c: add_vm_untyped pci_mmio (khe 5, leaf BAR net)");
    m.put_cap(cnode, PCI_MMIO_SLOT, dev)
        .expect("KT-421c: cap pci_mmio");

    // 2b) **`KT-436b`** — kênh `ns.vidl` (ô 28): copy `NS_EP` từ cnode gốc (đúng khuôn
    //     `proc_namesrv::share_ns_ep` cho `fs`/`nvme`). Chỉ copy khi `namesrv` **đã** `Recv`
    //     được (`ns_grant`); ngược lại không có cap nào ở ô 28 và chương trình in
    //     `InvalidCapability` có tên — không để `Call` chặn vô hạn.
    if ns_grant {
        m.copy(
            SlotRef::new(root, crate::proc_abi::NS_EP),
            SlotRef::new(cnode, crate::proc_abi::NS_EP),
        )
        .expect("KT-436b: cap ns_ep netsrv");
    }

    // 3) Hai endpoint nội ảnh: request (client `socket.vidl`) + reply. Không phải boot ABI
    //    (`R4` chỉ canh bản sao endpoint cũ; đây là cặp **mới** do chính server sở hữu).
    let ep_req = m
        .retype(us, ObjType::Endpoint, 0, 0)
        .expect("KT-421c: retype endpoint request");
    m.put_cap(cnode, NETSRV_SLOT_REQ, ep_req)
        .expect("KT-421c: put endpoint request");
    let ep_reply = m
        .retype(us, ObjType::Endpoint, 0, 0)
        .expect("KT-421c: retype endpoint reply");
    m.put_cap(cnode, NETSRV_SLOT_REPLY, ep_reply)
        .expect("KT-421c: put endpoint reply");
    let ep_fault = m
        .retype(us, ObjType::Endpoint, 0, 0)
        .expect("KT-421c: retype endpoint fault");
    m.put_cap(cnode, NETSRV_SLOT_FAULT, ep_fault)
        .expect("KT-421c: put endpoint fault");

    // 4) TCB + SchedContext của netsrv — cùng nguồn byte (`us`) với procsrv/shell/probe.
    let tcb_cap = m
        .retype(us, ObjType::Tcb, 0, 0)
        .expect("KT-421c: retype tcb netsrv");
    m.put_cap(cnode, TCB_SLOT_SELF, tcb_cap)
        .expect("KT-421c: cap tcb netsrv");
    let sc_cap = m
        .retype(us, ObjType::SchedContext, 0, 0)
        .expect("KT-421c: retype sc netsrv");
    m.put_cap(cnode, NETSRV_SC_SLOT, sc_cap)
        .expect("KT-421c: cap sc netsrv");
    let tcb = SlotRef::new(cnode, TCB_SLOT_SELF);
    let tcb_obj = m.cap_obj(tcb_cap).expect("KT-421c: tcb obj netsrv");
    m.tcb_configure(tcb, Some(SlotRef::new(cnode, SLOT_CSPACE)))
        .expect("KT-421c: cspace netsrv");
    m.tcb_set_fault_ep(tcb, SlotRef::new(cnode, NETSRV_SLOT_FAULT))
        .expect("KT-421c: fault ep netsrv");
    m.sched_control_configure(
        SlotRef::new(root, crate::proc_abi::ep::CTL),
        SlotRef::new(cnode, NETSRV_SC_SLOT),
        1_000,
        10_000,
    )
    .expect("KT-421c: SC netsrv");
    m.set_sched_params(tcb, Some(SlotRef::new(cnode, NETSRV_SC_SLOT)))
        .expect("KT-421c: params netsrv");
    // Ưu tiên cao hơn shell: khi client gọi, server chạy ngay (cùng lý do `PRIO_SERVER` cũ).
    m.tcb_set_priority(tcb, 6, 10)
        .expect("KT-421c: priority netsrv");
    m.start_tcb(tcb_obj).expect("KT-421c: start netsrv");

    NetRig {
        tcb_obj,
        ram,
        #[cfg(feature = "ktest")]
        dev,
        cnode,
    }
}

// ---------------------------------------------------------------------------------------------
// **`KT-436b`** — nạp + chạy `netsrv` **một lượt bounded** trong khối nạp của ảnh
// ---------------------------------------------------------------------------------------------

/// Kết quả khối nạp `netsrv`: TCB (đã `Exit`, VSpace/Frame đã trả), rig cspace (sống tiếp để
/// probe PCI dùng lại ô 36/39) và mã `Exit`/`Fault`.
pub struct NetBoot {
    /// Cspace/TCB của netsrv (nguồn cap ô 36/39 cho probe PCI).
    pub rig: NetRig,
    /// Mã thoát (`None` ⇔ hết `NETSRV_BOOT_TURNS` mà chưa `Exit`).
    pub exit: Option<u64>,
}

/// **`KT-421c`**/**`KT-436b`** — nạp `netsrv_qemu.elf` vào ô [`SLOT_NETSRV`], chạy **bounded** tới
/// `Exit`, rồi trả VSpace/Frame: ảnh 76 KiB giữ ~30 slot `MAX_MAPPINGS`, để sống thì `Tcb.Exec`
/// của shell hết slot (`err=3` đã đo) và `fs_qemu` (30 mapping) không nạp được.
///
/// **`KT-436b`** — `serve_ns` được gọi mỗi khi `netsrv` chặn/`Yield`: lời `Call(NS_EP)` của
/// `ns.register(name="net")` chặn tới khi `namesrv` `Recv` + trả lời, mà `namesrv` là một tác vụ
/// **khác** — thiếu bước chuyển lượt này thì netsrv hết `NETSRV_BOOT_TURNS` trong `Blocked` và
/// bị `release()` khi còn chờ reply (đo được: `# ns: register … ok=0`).
///
/// `None` ⇔ nạp hỏng: đã in dòng **có tên** (`# product load: netsrv …`); caller PANIC có tên.
// `KT-892` thêm `task`/`scratch` (ghi tại chỗ, không trả `Task`/`LoadedInit` theo giá trị) ⇒ 8
// tham số; khuôn `#[allow(clippy::too_many_arguments)]` đã dùng cho `run_device_srv`/`proc_rt`.
#[allow(clippy::too_many_arguments)]
pub fn boot(
    platform: &Riscv64Virt,
    root: ObjId,
    us: SlotRef,
    ram: vifast_core::CapId,
    ns_grant: bool,
    serve_ns: &mut dyn FnMut(),
    task: &mut crate::proc_rt::Task,
    scratch: &mut vifast_plat_riscv64::user::LoadedInit,
) -> Option<NetBoot> {
    // **`KT-892`** (`DM-21b`) — nạp **tại chỗ** vào `scratch` (`BOOT_LOAD`) với đúng
    // `USER_STACK_PAGES` (wrapper `load_init_slot` cũ), không trả `LoadedInit` theo giá trị.
    if let Err(error) = user::load_init_slot_with_stack_into(
        NETSRV_ELF,
        ram,
        SLOT_NETSRV,
        user::USER_STACK_PAGES,
        scratch,
    ) {
        let mut w = PlatformWriter(platform);
        let _ = writeln!(
            w,
            "# product load: netsrv that bai kind={} ({:?})",
            error.name(),
            error
        );
        return None;
    }
    let loaded = &mut *scratch;
    if !loaded.check_ok || loaded.wx_pages != 0 || !loaded.high_half_unmapped {
        loaded.release();
        crate::proc_rt::fail(platform, "netsrv: ke hoach nap sai (W^X/cờ)");
    }
    // Cspace riêng + 5 cap boot + TCB/SC (+ `NS_EP` ô 28 khi namesrv đã lên).
    let net_rig = core_bridge::with_machine(|m| build(m, root, us, loaded.vspace, ram, ns_grant));
    {
        let mut w = PlatformWriter(platform);
        let _ = writeln!(
            w,
            "# product net: u-mode rig ram_untyped=8MiB dev_pa=0x{:x} ecam=0x{:x} tcb={}",
            dev_pa_base(),
            vifast_plat_riscv64::pci::ECAM_BASE,
            net_rig.tcb_obj
        );
    }
    // **`KT-892`** — `Task` nhận ảnh **tại chỗ** (caller đưa `&mut boot.net_task`):
    // `reset` → `adopt_loaded` → `prime` (SP + `sepc = entry`).
    task.reset(SLOT_NETSRV);
    task.adopt_loaded(loaded);
    task.prime();
    user::enable_multitask(true);
    let mut turns = 0usize;
    let mut exit = None;
    // **`KT-474c`** — số đo cửa sổ ngắt của pha nạp (in ở dòng `# product net irq:` cuối pha).
    // **KT-680** — cả bốn bộ đếm + snapshot `claims_before` chỉ tồn tại dưới `profile-general`
    // (chỗ đọc duy nhất); các biến thể khác khai báo chúng là mã chết. `#[cfg]` hoá tường
    // minh cùng chỗ dùng, thay vì `#[allow(unused)]` lan.
    #[cfg(feature = "profile-general")]
    let mut irq_windows = 0u64;
    #[cfg(feature = "profile-general")]
    let mut irq_got = 0u64;
    // **`KT-474d`** (`D2-335`) — số cửa sổ **cạn hạn** (không ngắt nào ⇒ `deadline_signal`):
    // phép đo trực tiếp "netsrv thức bằng deadline thay vì IRQ" của nợ `KT-474c` (6/12).
    #[cfg(feature = "profile-general")]
    let mut irq_deadlines = 0u64;
    #[cfg(feature = "profile-general")]
    let mut irq_state_after = 0u64;
    #[cfg(feature = "profile-general")]
    let irq_claims_before = vifast_plat_riscv64::plic::stats().snapshot().claims;
    while turns < NETSRV_BOOT_TURNS {
        turns += 1;
        match crate::proc_rt::turn(task, net_rig.tcb_obj) {
            Some(Stop::Exit { code }) => {
                exit = Some(code);
                break;
            }
            Some(Stop::Fault) => {
                exit = Some(u64::MAX);
                break;
            }
            Some(Stop::Halt { .. }) => {
                exit = Some(u64::MAX - 1);
                break;
            }
            // `Call(NS_EP)` chặn ⇒ chuyển **một** lượt cho `namesrv` để reply về ngay trong
            // cùng vòng nạp (xem đầu hàm).
            // **`KT-471`** — bị cắt lượt vì cạn budget: không phải lỗi; phục vụ `namesrv` như
            // lượt nhường CPU rồi cấp lượt lại.
            Some(Stop::Yield) | Some(Stop::Blocked(_)) | Some(Stop::Preempt) | None => {
                // **`KT-474c`** (`D2-327`) — `netsrv` chờ DMA/ngắt bằng `Notification` **ngay
                // trong pha nạp** (DHCP/ping/socket): mở cửa sổ external như `wait_device_irq`
                // của vòng chạy chính, rồi nhường namesrv. Thiếu bước này thì `Recv` chặn của
                // driver không có ai giao ngắt ⇒ treo tới watchdog (cửa sổ không lấy khoá host,
                // `D2-238`). Cạn hạn ⇒ deadline signal để driver rơi về poll có trần.
                #[cfg(feature = "profile-general")]
                if let Some(ntfn) = crate::proc_irq::notification_of(net_rig.tcb_obj) {
                    irq_windows += 1;
                    let (_gate, got) =
                        crate::proc_irq::any_window(platform, crate::proc_irq::IRQ_WINDOW_TICKS);
                    if got {
                        irq_got += 1;
                        // 1 BlockedOnNotification · 2 Ready · 3 khác · 4 lỗi — phân biệt
                        // "signal không đánh thức" với "đánh thức nhưng payload mất".
                        irq_state_after =
                            core_bridge::with_machine(|m| match m.tcb_state(net_rig.tcb_obj) {
                                Ok(vifast_core::TcbState::BlockedOnNotification { .. }) => 1,
                                Ok(vifast_core::TcbState::Ready) => 2,
                                Ok(_) => 3,
                                Err(_) => 4,
                            });
                    } else if crate::proc_irq::deadline_signal(ntfn) {
                        irq_deadlines += 1;
                    }
                }
                serve_ns()
            }
        }
    }
    // **`KT-474c`** — bằng chứng cửa sổ ngắt pha nạp: `claims_delta > 0` ⇔ PLIC đã claim (có
    // ngắt thật tới CPU); `got=0` ⇔ claim không được giao cho core (đăng ký/notify lệch).
    #[cfg(feature = "profile-general")]
    {
        let pl = vifast_plat_riscv64::plic::stats().snapshot();
        let mut w = PlatformWriter(platform);
        let _ = writeln!(
            w,
            "# product net irq: windows={} got={} deadlines={} claims_delta={} last_irq={} state_after={}",
            irq_windows,
            irq_got,
            irq_deadlines,
            pl.claims.saturating_sub(irq_claims_before),
            pl.last_irq,
            irq_state_after
        );
    }
    // **`KT-449`** (`D2-314`) — ảnh `product-general`: `netsrv` là **daemon** (ELF dựng với
    // `--cfg vifast_netsrv_daemon`: không `unregister`, không `Exit`). Trả VSpace/Frame của nó
    // lúc này sẽ **xoá** chính dịch vụ cần chứng minh ⇒ giữ nguyên task (mỗi vòng chính một
    // lượt `turn`, xem `proc_rt::run`) — đây là điều Mission (trần 64 mapping) **không** làm được.
    #[cfg(not(feature = "profile-general"))]
    task.release();
    Some(NetBoot { rig: net_rig, exit })
}
