// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-423j`** (`D2-271` cutover #3, `D2-274` R2, `D2-275` Q5) — rig cap của **`rngsrv` U-mode**
//! trên ảnh sản phẩm riscv64: cấp **năm** cap hạ tầng `BootCapLayout` v3 (ô `35..39`) + TCB/SC,
//! rồi để `proc_rt` chạy `rng_qemu.elf` **một lượt**.
//!
//! # Đây là **toàn bộ** phần entropy còn lại của kernel
//!
//! `KT-423f` đã xoá driver `virtio-rng` khỏi `v2/kernel/`; kernel chỉ còn **hai** việc, không phải
//! driver: [`open`] **gán BAR** (firmware-less `rv`: QEMU `virt` không có firmware nào gán BAR —
//! chính sách **nền tảng**) rồi trả `NoDevice` **sạch** khi không có thiết bị (`KT-342a`), và
//! [`build`] dựng cspace riêng với năm cap boot. Mọi thứ khác (PCI ECAM/BAR, DMA, virtqueue,
//! `rngdev`, cổng chất lượng entropy, χ²) chạy **trong** `rng_qemu` (`v2/user/rngsrv`,
//! `#![forbid(unsafe_code)]`) — bằng chứng QEMU thật là dòng `# rng:` do chính U-mode in.
//!
//! # Vì sao `DEV_PA_BASE` là **leaf 0** của cửa sổ MMIO PCI
//!
//! `KT-422c`/`KT-423f` để `product-all` dùng **6/6** khe `Untyped` (`MAX_UNTYPED_SLOTS` là bất
//! biến — không nới). Ảnh `product-rng` chỉ bật `product-shell` nên cửa sổ driver là **một** leaf
//! (`PCI_DRIVER_LEAVES = 1`, không feature `net`/`fs`/`gpu`/`input`/`vcon`): gán BAR rng ngay
//! leaf 0 vừa cửa sổ, vừa là `Retype(Frame, 21)` **đầu tiên** của `pci_mmio` (`D2-99(f)`:
//! watermark tuần tự, driver không chọn offset).
//!
//! `ram_untyped` 2 MiB căn 2 MiB, **PA nhãn = PA thật** (`RAM_PA_BASE`) ⇒ `Frame.GetAddress` trả
//! đúng địa chỉ RAM QEMU và DMA đi `IOVA = PA` (ảnh `rv` không có IOMMU — `D2-275` Q5).
//!
//! Arena/PA nằm **ngoài** mọi vùng đã dùng của ảnh (U2 `0x8100_0000`, netsrv `0x8130_0000..`,
//! fs `0x8230_0000..0x8340_0000`) nên bật `product-rng` chung ảnh với chúng không đè nhau.

use vifast_core::{Machine, ObjId, ObjType, SlotRef};
use vifast_plat_riscv64::pci::{self};
use vifast_plat_riscv64::pci::{PciError, VirtioKind};

use crate::proc_abi::{SLOT_CSPACE, TCB_SLOT_SELF};

/// Ô `SchedContext` của rng trong cnode riêng.
pub const RNG_SC_SLOT: usize = 30;
/// Cỡ cnode của rng: **64 ô** (đủ `0..42` cho cap boot + ô nháp `Retype`).
pub const RNG_CNODE_SLOTS: usize = 64;

/// Ô cap `VSpace` của chính rng (`BootCapLayout.self_vspace`).
pub const SELF_VSPACE: usize = 35;
/// Ô cap `Untyped` RAM 2 MiB (`BootCapLayout.ram_untyped`).
pub const RAM_UNTYPED_SLOT: usize = 36;
/// Ô cap `IrqControl` (`BootCapLayout.irq_ctrl`).
pub const IRQ_CTRL_SLOT: usize = 37;
/// Ô cap `Frame` 2 MiB ECAM (`BootCapLayout.pci_ecam`).
pub const PCI_ECAM_SLOT: usize = 38;
/// Ô cap `Untyped` Device leaf BAR (`BootCapLayout.pci_mmio`).
pub const PCI_MMIO_SLOT: usize = 39;

/// Arena **thật** của `ram_untyped` (2 MiB, căn 2 MiB) — ngoài mọi vùng của U2/netsrv/fs.
pub const RAM_ARENA_BASE: u64 = 0x8340_0000;
/// Cỡ arena `ram_untyped`: **2 MiB** (ảnh rng ~40 KiB + stack + PageTable, dư nhiều).
pub const RAM_ARENA_BYTES: u32 = 2 * 1024 * 1024;
/// Cửa sổ **PA** của `ram_untyped` — **sau** arena (arena cấp PageTable, cửa sổ PA cấp Frame):
/// hai vùng phải **rời nhau** (bài học `KT-421c`: đặt trùng thì bảng trang của `Frame.Map` zero
/// đè root PageTable ⇒ `Obj(AlreadyMapped)`). Vùng này là RAM thật nên DMA dùng PA thật.
pub const RAM_PA_BASE: u64 = 0x8380_0000;

/// Arena (byte thật) của `pci_mmio` — 4 KiB (Untyped **Device** chỉ cần **một** trang byte).
pub const DEV_ARENA_BASE: u64 = 0x8330_0000;
/// Cỡ arena `pci_mmio` (4 KiB).
pub const DEV_ARENA_BYTES: u32 = 4096;
/// **KT-682**/**`KT-715`** — PA **nhãn** runtime của arena `pci_mmio` (nơi [`open`] gán BAR rng):
/// PA mà `discover` **đã ghi** vào BAR ([`pci::bar_base`]) — đúng cho **cả** BAR32 lẫn BAR64;
/// chưa gán ⇒ PA dự phòng (leaf của cửa sổ MMIO64 runtime khi dùng được).
pub fn dev_pa_base() -> u64 {
    pci::bar_base(VirtioKind::Rng)
}

/// Lỗi mở rng của ảnh sản phẩm: tách "không có thiết bị" khỏi "có thiết bị nhưng hỏng".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RngOpenError {
    /// Không tìm thấy `virtio-rng` ⇒ **chạy tiếp** (kernel in `# product rng: no device`).
    NoDevice,
    /// Có thiết bị nhưng `pci::init_for_at_bars`/gán BAR hỏng ⇒ PANIC có tên (fail-closed).
    Device(&'static str),
}

impl RngOpenError {
    /// Lý do dạng chữ cho `proc_rt::fail`.
    pub const fn reason(self) -> &'static str {
        match self {
            RngOpenError::NoDevice => "pci rng: khong tim thay thiet bi",
            RngOpenError::Device(why) => why,
        }
    }
}

/// Gán BAR cho `virtio-rng` ở **S-mode** (firmware-less `rv`) — **không** mở driver.
///
/// **`KT-715`** — [`pci::init_for_at_bars`] với **cả** hai PA của leaf `VirtioKind::Rng`
/// ([`pci::assign_at_for`]); hành vi QEMU `virt` (BAR64) không đổi: `mmio64` = leaf 5 cửa sổ
/// 64-bit, cửa sổ 64 vắng ⇒ `discover` fail-closed có tên `assign64-nowindow` như cũ.
pub fn open() -> Result<(), RngOpenError> {
    match pci::init_for_at_bars(VirtioKind::Rng, pci::assign_at_for(VirtioKind::Rng)) {
        Ok(_) => Ok(()),
        Err(fail) if fail.error == PciError::NoDevice => Err(RngOpenError::NoDevice),
        Err(fail) => Err(RngOpenError::Device(fail.error.name())),
    }
}

/// Kết quả dựng: TCB của rng mà `proc_rt` cần để chạy lượt U-mode.
pub struct RngRig {
    /// Object TCB của `rng_qemu` (để `turn`/`start_tcb`).
    pub tcb_obj: ObjId,
}

/// Tạo **nguồn nhớ** của rng: `Untyped` RAM 2 MiB căn 2 MiB — dùng làm `load_untyped` cho
/// `load_init_slot` **và** arena DMA của driver (ô 36) — cùng một Untyped, không đốt thêm khe.
pub fn arena(m: &mut Machine) -> Result<vifast_core::CapId, RngOpenError> {
    m.add_vm_untyped(RAM_ARENA_BASE, RAM_ARENA_BYTES, RAM_PA_BASE)
        .map_err(|_| RngOpenError::Device("khong tao duoc ram_untyped rng"))
}

/// Dựng cspace riêng của `rng_qemu` + TCB/SC + năm cap boot `35..39`.
pub fn build(
    m: &mut Machine,
    root: ObjId,
    us: SlotRef,
    vspace: vifast_core::CapId,
    ram: vifast_core::CapId,
) -> RngRig {
    let cnode = m.add_cnode(RNG_CNODE_SLOTS);
    let self_cap = m.root_cap(cnode);
    m.put_cap(cnode, SLOT_CSPACE, self_cap)
        .expect("KT-423j: cspace self");
    m.put_cap(cnode, SELF_VSPACE, vspace)
        .expect("KT-423j: cap self_vspace");
    m.put_cap(cnode, RAM_UNTYPED_SLOT, ram)
        .expect("KT-423j: cap ram_untyped");
    let irq_obj = m.add_kernel_object(ObjType::IrqControl);
    let irq_cap = m.root_cap(irq_obj);
    m.put_cap(cnode, IRQ_CTRL_SLOT, irq_cap)
        .expect("KT-423j: cap irq_ctrl");
    let ecam = m
        .add_boot_frame(pci::ECAM_BASE, 21)
        .expect("KT-423j: add_boot_frame ECAM 2 MiB");
    m.put_cap(cnode, PCI_ECAM_SLOT, ecam)
        .expect("KT-423j: cap pci_ecam");
    let dev = m
        .add_vm_untyped(DEV_ARENA_BASE, DEV_ARENA_BYTES, dev_pa_base())
        .expect("KT-423j: add_vm_untyped pci_mmio (leaf 0)");
    m.put_cap(cnode, PCI_MMIO_SLOT, dev)
        .expect("KT-423j: cap pci_mmio");
    let tcb_cap = m
        .retype(us, ObjType::Tcb, 0, 0)
        .expect("KT-423j: retype tcb rng");
    m.put_cap(cnode, TCB_SLOT_SELF, tcb_cap)
        .expect("KT-423j: cap tcb rng");
    let sc_cap = m
        .retype(us, ObjType::SchedContext, 0, 0)
        .expect("KT-423j: retype sc rng");
    m.put_cap(cnode, RNG_SC_SLOT, sc_cap)
        .expect("KT-423j: cap sc rng");
    let tcb = SlotRef::new(cnode, TCB_SLOT_SELF);
    let tcb_obj = m.cap_obj(tcb_cap).expect("KT-423j: tcb obj rng");
    m.tcb_configure(tcb, Some(SlotRef::new(cnode, SLOT_CSPACE)))
        .expect("KT-423j: cspace rng");
    m.sched_control_configure(
        SlotRef::new(root, crate::proc_abi::ep::CTL),
        SlotRef::new(cnode, RNG_SC_SLOT),
        1_000,
        10_000,
    )
    .expect("KT-423j: SC rng");
    m.set_sched_params(tcb, Some(SlotRef::new(cnode, RNG_SC_SLOT)))
        .expect("KT-423j: params rng");
    m.tcb_set_priority(tcb, 6, 10)
        .expect("KT-423j: priority rng");
    m.start_tcb(tcb_obj).expect("KT-423j: start rng");
    RngRig { tcb_obj }
}
