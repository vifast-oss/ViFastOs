// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-420e`** (`D2-274` §2 Q3) — `proc_pci.rs`: cấp **năm** cap hạ tầng PCI cho tiến trình
//! **probe** (`pci_probe.elf`) trên ảnh sản phẩm riscv64.
//!
//! # Vì sao là một **cspace riêng** (không dùng chung với shell)
//!
//! `D2-274` §2: "app thường (`u1a`/`shell`) ô `36..39` = `0xFFFF`, có ca âm từ chối". Nếu cấp cap
//! PCI vào CNode gốc (shell dùng chung) thì shell — một app **thường** — cũng thấy cap thiết bị.
//! Vì vậy probe có **CNode riêng 64 ô** (khuôn `proc_netsrv::build` của `netsrv`), và CNode gốc
//! **không** bị chạm vào `35..39`; [`PciRig::shell_slots_empty`] là số đo **chứng minh** điều đó
//! (`ShellSlots::check` = 4/4 ô `36..39` phải `SlotEmpty`).
//!
//! # Bố cục cspace của probe (`BootCapLayout` **v3**, `boot_abi = 3`)
//!
//! | ô | cap | nguồn |
//! |---:|---|---|
//! | 10 | `Tcb` của probe | `retype(Tcb)` từ Untyped core (ô 0 CNode gốc) |
//! | 20 | `CNode` self (cspace) | `root_cap(cnode)` |
//! | 30 | `SchedContext` của probe | `retype(SchedContext)` — kernel giữ `SlotRef` |
//! | 35 | `VSpace` của probe | cap loader trả (`LoadedInit::vspace`) |
//! | 36 | `Untyped` **RAM** (khe **6**) | `add_vm_untyped(RAM_ARENA, ..., RAM_PA)` |
//! | 37 | `IrqControl` | `add_kernel_object(IrqControl)` (`D2-269` Q2: không qua `Retype`) |
//! | 38 | `Frame` **2 MiB** ECAM | `add_boot_frame(ECAM_BASE, 21)` |
//! | 39 | `Untyped` **Device** (khe **5**) | `add_vm_untyped(DEV_ARENA, ..., PCI_MMIO_WINDOW_BASE)` |
//!
//! # 0 byte mới trong `Machine`
//!
//! Không bảng mới, không trường mới: cả năm cap đi qua API **đã có** (`add_vm_untyped`,
//! `add_boot_frame`, `add_kernel_object`), 2 khe Untyped là `vm::MAX_UNTYPEDS = 6` mà `KT-419b` đã
//! nới sẵn. `MAX_UNTYPEDS`/`MAX_OBJECTS`/cỡ `Machine` **không đổi** ở task này.
//!
//! # Nền tảng khác (`a64`/`x64`)
//!
//! `KT-420e` **chỉ** cấp cap thật trên `riscv64`; `a64`/`x64` giữ `0xFFFF` ở cả năm ô (fail-closed
//! — probe in `found=0`) và phần cap thật thuộc **`KT-420f`** (`D2-274` §2 Q5). Vì vậy tệp này
//! chỉ được biên dịch trong `vifast-kbin-riscv64`.

use vifast_core::{CapId, KError, ObjId, ObjType, SlotRef};
use vifast_plat_riscv64::pci::{VirtioKind, ECAM_BASE};

use crate::proc_abi::{
    IRQ_CTRL_SLOT, PCI_ECAM_SLOT, PCI_MMIO_SLOT, RAM_UNTYPED_SLOT, SELF_VSPACE, SLOT_CSPACE,
    TCB_SLOT_SELF,
};

// ---------------------------------------------------------------------------------------------
// Ô **CNode riêng** của probe (không phải ô của `proc_abi`: `proc_abi` mô tả cspace gốc)
// ---------------------------------------------------------------------------------------------

/// Ô `SchedContext` của probe trong cnode riêng (đối xứng `SC_SLOTS` của các TCB kernel dựng).
pub const PROBE_SC_SLOT: usize = 30;

/// Cỡ CNode của probe: **64 ô** như CNode gốc ảnh sản phẩm (đủ `0..39` + ô nháp cho driver).
pub const PROBE_CNODE_SLOTS: usize = 64;

// ---------------------------------------------------------------------------------------------
// Vùng RAM/PA của hai Untyped mới — **ngoài** mọi vùng đã dùng
// ---------------------------------------------------------------------------------------------

/// Arena (byte thật) của `ram_untyped` — 64 KiB trong RAM QEMU `virt`, **sau** arena `U2` của
/// `proc_rt` (`PROD_ARENA_BASE = 0x8100_0000`, 512 KiB) nên không chồng byte.
pub const RAM_ARENA_BASE: u64 = 0x8110_0000;
/// Cỡ arena `ram_untyped` (đủ `PageTable` 4 KiB × nhiều + `IOSpace` 0 byte).
pub const RAM_ARENA_BYTES: u32 = 64 * 1024;
/// Cửa sổ **PA nhãn** của `ram_untyped` — **ngoài** cửa sổ 1 GiB của `U2`
/// (`PROD_PA_BASE = 0x8120_0000`), để hai Untyped không cấp trùng PA label.
pub const RAM_PA_BASE: u64 = 0xC200_0000;

/// Arena (byte thật) của `pci_mmio` — 4 KiB ngay sau arena `ram_untyped`.
pub const DEV_ARENA_BASE: u64 = RAM_ARENA_BASE + RAM_ARENA_BYTES as u64;
/// Cỡ arena `pci_mmio` (4 KiB — `Untyped` cần **một** trang byte cho mọi `Frame` Device; `Frame`
/// không tiêu byte arena, chỉ tiêu **cửa sổ PA nhãn**).
pub const DEV_ARENA_BYTES: u32 = 4096;

// ---------------------------------------------------------------------------------------------
// Rig
// ---------------------------------------------------------------------------------------------

/// Kết quả dựng: cap/CNode của probe + **số đo** ca âm "app thường".
pub struct PciRig {
    /// Cap TCB của probe (ô 10 của cspace riêng) — chỉ **ảnh kiểm** giữ/đọc (đường sản phẩm
    /// tự tạo TCB probe qua `build` rồi không giữ `SlotRef` nữa). `#[cfg]` tường minh (**KT-680**).
    #[cfg(feature = "ktest")]
    pub tcb: SlotRef,
    /// Object TCB của probe (để `turn`/`start_tcb`).
    pub tcb_obj: ObjId,
    /// Số ô trong `36..=39` của **CNode gốc** đang **rỗng** (`SlotEmpty`) — phải = **4**:
    /// chứng minh app thường (`shell`) **không** nhận cap PCI (ca âm của `D2-274` §2).
    pub shell_slots_empty: usize,
}

impl PciRig {
    /// `true` ⇔ ca âm "app thường" đạt: cả 4 ô `36..39` của cspace gốc **rỗng**.
    pub const fn shell_fail_closed(&self) -> bool {
        self.shell_slots_empty == 4
    }
}

/// Dựng cspace + TCB + 5 cap của tiến trình probe.
///
/// `root` là CNode gốc ảnh sản phẩm; `us` là cap `Untyped` core ở ô 0 của CNode gốc (cùng nguồn
/// byte với `proc_netsrv::build`); `vspace` là cap `VSpace` của ảnh probe do loader trả.
pub fn build(
    m: &mut vifast_plat_riscv64::KernelMachine,
    root: ObjId,
    us: SlotRef,
    vspace: CapId,
    reuse: Option<ObjId>,
) -> PciRig {
    // 1) CNode riêng 64 ô — probe **không** dùng chung cspace với shell.
    let cnode = m.add_cnode(PROBE_CNODE_SLOTS);
    let self_cap = m.root_cap(cnode);
    // Cap self nằm ở ô 20 của **chính** cnode (khuôn `build_rig`: `root_cap(root)` → ô
    // `SLOT_CSPACE`). `put_cap` **từ chối** cap đã nằm trong slot (IllegalOperation) nên cap này
    // chỉ được đặt **một lần** — đây cũng là `SlotRef` cho `Tcb.Configure(cspace?)`.
    m.put_cap(cnode, SLOT_CSPACE, self_cap)
        .expect("KT-420e: cspace self");

    // 2) Năm cap hạ tầng — đúng thứ tự/ô `D2-274` §2.
    m.put_cap(cnode, SELF_VSPACE, vspace)
        .expect("KT-420e: cap self_vspace");
    // **`KT-421c`** — trần `MAX_UNTYPED_SLOTS` của VM chỉ **6** và boot đã dùng đủ khi netsrv
    // sống (core + U0/U1 + U2 + net ram/dev). Probe **dùng lại** hai cap của netsrv (cùng nguồn,
    // khác cspace): probe không chạm `ram_untyped`/`pci_mmio` khi `found=0`. Ảnh không NIC
    // (`mut-no-netsrv`) thì netsrv vắng ⇒ probe tự cấp (chỉ 4 untyped đã dùng, còn khe).
    match reuse {
        Some(src) => {
            m.copy(
                SlotRef::new(src, RAM_UNTYPED_SLOT),
                SlotRef::new(cnode, RAM_UNTYPED_SLOT),
            )
            .expect("KT-421c: copy ram_untyped tu netsrv");
        }
        None => {
            let ram = m
                .add_vm_untyped(RAM_ARENA_BASE, RAM_ARENA_BYTES, RAM_PA_BASE)
                .expect("KT-420e: add_vm_untyped ram_untyped (khe 6)");
            m.put_cap(cnode, RAM_UNTYPED_SLOT, ram)
                .expect("KT-420e: cap ram_untyped");
        }
    }
    let irq_obj = m.add_kernel_object(ObjType::IrqControl);
    let irq_cap = m.root_cap(irq_obj);
    m.put_cap(cnode, IRQ_CTRL_SLOT, irq_cap)
        .expect("KT-420e: cap irq_ctrl");
    let ecam = m
        .add_boot_frame(ECAM_BASE, 21)
        .expect("KT-420e: add_boot_frame ECAM 2 MiB");
    m.put_cap(cnode, PCI_ECAM_SLOT, ecam)
        .expect("KT-420e: cap pci_ecam");
    match reuse {
        Some(src) => {
            m.copy(
                SlotRef::new(src, PCI_MMIO_SLOT),
                SlotRef::new(cnode, PCI_MMIO_SLOT),
            )
            .expect("KT-421c: copy pci_mmio tu netsrv");
        }
        None => {
            let dev = m
                .add_vm_untyped(
                    DEV_ARENA_BASE,
                    DEV_ARENA_BYTES,
                    vifast_plat_riscv64::pci::runtime_bar_base(VirtioKind::Blk),
                )
                .expect("KT-420e: add_vm_untyped pci_mmio (khe 5)");
            m.put_cap(cnode, PCI_MMIO_SLOT, dev)
                .expect("KT-420e: cap pci_mmio");
        }
    }

    // 3) TCB + SchedContext của probe — **cùng** nguồn byte (`us`) với các TCB kernel dựng khác.
    let tcb_cap = m
        .retype(us, ObjType::Tcb, 0, 0)
        .expect("KT-420e: retype tcb probe");
    m.put_cap(cnode, TCB_SLOT_SELF, tcb_cap)
        .expect("KT-420e: cap tcb probe");
    let sc_cap = m
        .retype(us, ObjType::SchedContext, 0, 0)
        .expect("KT-420e: retype sc probe");
    m.put_cap(cnode, PROBE_SC_SLOT, sc_cap)
        .expect("KT-420e: cap sc probe");
    let tcb = SlotRef::new(cnode, TCB_SLOT_SELF);
    let tcb_obj = m.cap_obj(tcb_cap).expect("KT-420e: tcb obj");
    // cspace của probe = **CNode riêng** (cap self ở ô 20 của chính nó — khuôn `build_rig`).
    m.tcb_configure(tcb, Some(SlotRef::new(cnode, SLOT_CSPACE)))
        .expect("KT-420e: cspace probe");
    m.sched_control_configure(
        SlotRef::new(root, crate::proc_abi::ep::CTL),
        SlotRef::new(cnode, PROBE_SC_SLOT),
        1_000,
        10_000,
    )
    .expect("KT-420e: SC probe");
    m.set_sched_params(tcb, Some(SlotRef::new(cnode, PROBE_SC_SLOT)))
        .expect("KT-420e: params probe");
    m.tcb_set_priority(tcb, 5, 10)
        .expect("KT-420e: priority probe");
    m.start_tcb(tcb_obj).expect("KT-420e: start probe");

    // 4) **Ca âm** (`D2-274` §2): CNode gốc **không** được có cap ở `36..39` — app thường
    //    (`shell`/`u1a`) đọc `0xFFFF` ở đó và bị từ chối khi thử dùng.
    let mut shell_slots_empty = 0usize;
    for slot in [
        RAM_UNTYPED_SLOT,
        IRQ_CTRL_SLOT,
        PCI_ECAM_SLOT,
        PCI_MMIO_SLOT,
    ] {
        if matches!(m.cap_at(root, slot), Err(KError::SlotEmpty)) {
            shell_slots_empty += 1;
        }
    }

    PciRig {
        #[cfg(feature = "ktest")]
        tcb,
        tcb_obj,
        shell_slots_empty,
    }
}
