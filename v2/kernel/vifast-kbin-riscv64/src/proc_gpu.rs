// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-423j-b`** (`D2-271` cutover #3, `D2-274` R2, `D2-275` Q3) — rig cap của **`gpusrv` U-mode**
//! trên ảnh sản phẩm riscv64: năm cap hạ tầng `BootCapLayout` v3 (ô `35..39`) + một `Frame`
//! **2 MiB RAM** cho DMA (ô 43) + TCB/SC; `proc_rt` chạy `gpu_qemu.elf` **một lượt**.
//!
//! `KT-423f` đã xoá `virtio_gpu.rs`: kernel chỉ còn **gán BAR** ([`open`], firmware-less `rv`) và
//! **cấp cap** ([`build`]); driver + `RESOURCE_CREATE_2D`/`ATTACH_BACKING`/`SET_SCANOUT`/
//! `TRANSFER_TO_HOST_2D` + tô 4 vùng màu + `sha` nằm **trong** `gpu_qemu` (`v2/user/gpusrv`).
//!
//! Framebuffer 640×480×4 = **1.200 KiB** phải **liên tục vật lý** ⇒ DMA là **một** `Frame` 2 MiB
//! (cỡ duy nhất `Retype(Frame, 21)` hỗ trợ). Không `Retype` từ `Untyped` nạp ảnh được: watermark
//! PA sau loader **không** còn căn 2 MiB (đo ở `KT-423j`: `Alignment`), và `MAX_UNTYPED_SLOTS` là
//! bất biến (**không** nới — ảnh đã dùng 6/6 khe) ⇒ rig dựng `Frame` bằng `add_boot_frame`
//! (cùng khuôn `proc_nvme::DMA_FRAME_PA`, không tiêu khe `Untyped`).
//!
//! `DEV_PA_BASE` là **leaf 0** cửa sổ MMIO PCI (`product-shell` ⇒ `PCI_DRIVER_LEAVES = 1`) và
//! cũng là `Retype(Frame, 21)` **đầu tiên** của `pci_mmio` (watermark tuần tự — `D2-99(f)`);
//! arena/PA/DMA nằm ngoài mọi vùng của ảnh (netsrv/fs/rng/input) nên **không** đè nhau.

use vifast_core::{Machine, ObjId, ObjType, SlotRef};
use vifast_plat_riscv64::pci::{self, PCI_MMIO_WINDOW_BASE};
use vifast_plat_riscv64::pci::{PciError, VirtioKind};

use crate::proc_abi::ep;

use crate::proc_abi::{SLOT_CSPACE, TCB_SLOT_SELF};

/// Ô `SchedContext` của gpu trong cnode riêng; cnode **64 ô** (`0..43` + ô nháp `Retype`).
pub const GPU_SC_SLOT: usize = 30;
/// Cỡ cnode của gpu.
pub const GPU_CNODE_SLOTS: usize = 64;
/// Năm ô cap `BootCapLayout` v3 (`35..39`) — cùng layout với `proc_rng`/`proc_input`.
pub const SELF_VSPACE: usize = 35;
/// Ô `Untyped` RAM — nguồn nạp ảnh, **không** dùng cho DMA.
pub const RAM_UNTYPED_SLOT: usize = 36;
/// Ô `IrqControl` (driver poll nên không dùng).
pub const IRQ_CTRL_SLOT: usize = 37;
/// Ô `Frame` 2 MiB ECAM.
pub const PCI_ECAM_SLOT: usize = 38;
/// Ô `Untyped` Device leaf BAR.
pub const PCI_MMIO_SLOT: usize = 39;
/// Ô `Frame` **2 MiB RAM** cho DMA (framebuffer + virtqueue) — **ngoài** `BootCapLayout`.
pub const DMA_FRAME_SLOT: usize = 43;

/// Arena `ram_untyped` **thật** (2 MiB, căn 2 MiB; cửa sổ PA = arena + 2 MiB — `KT-421c`).
pub const RAM_ARENA_BASE: u64 = 0x8500_0000;
/// Cỡ arena `ram_untyped` (ảnh gpu ~70 KiB text + stack 32 KiB + PageTable, dư nhiều).
pub const RAM_ARENA_BYTES: u32 = 2 * 1024 * 1024;
/// Cửa sổ **PA** của `ram_untyped` (= arena + 2 MiB).
pub const RAM_PA_BASE: u64 = 0x8520_0000;

/// PA khung **2 MiB** cho DMA — **RAM QEMU thật**, sau cửa sổ PA, căn 2 MiB, trong 128 MiB RAM.
pub const DMA_FRAME_PA: u64 = 0x8540_0000;

/// Arena `pci_mmio` 4 KiB (Untyped **Device** chỉ cần **một** trang byte); cửa sổ **PA nhãn** =
/// leaf 0 cửa sổ MMIO PCI (nơi [`open`] gán BAR gpu).
pub const DEV_ARENA_BASE: u64 = 0x84F0_0000;
/// Cỡ arena `pci_mmio` (4 KiB).
pub const DEV_ARENA_BYTES: u32 = 4096;
/// Cửa sổ **PA nhãn** của `pci_mmio` (leaf 0).
pub const DEV_PA_BASE: u64 = PCI_MMIO_WINDOW_BASE;

/// Lỗi mở GPU: tách "không có thiết bị" khỏi "có thiết bị nhưng hỏng".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GpuOpenError {
    /// Không tìm thấy `virtio-gpu` ⇒ chạy tiếp (kernel in `# product gpu: no device`).
    NoDevice,
    /// Gán BAR hỏng ⇒ PANIC có tên (fail-closed).
    Device(&'static str),
}

impl GpuOpenError {
    pub const fn reason(self) -> &'static str {
        match self {
            GpuOpenError::NoDevice => "pci gpu: khong tim thay thiet bi",
            GpuOpenError::Device(why) => why,
        }
    }
}

/// Gán BAR cho `virtio-gpu` ở **S-mode** — **không** mở driver.
pub fn open() -> Result<(), GpuOpenError> {
    match pci::init_for_at(VirtioKind::Gpu, DEV_PA_BASE) {
        Ok(_) => Ok(()),
        Err(fail) if fail.error == PciError::NoDevice => Err(GpuOpenError::NoDevice),
        Err(fail) => Err(GpuOpenError::Device(fail.error.name())),
    }
}

/// Kết quả dựng: TCB của gpu mà `proc_rt` cần để chạy lượt U-mode.
pub struct GpuRig {
    /// Object TCB của `gpu_qemu`.
    pub tcb_obj: ObjId,
}

/// `Untyped` RAM 2 MiB căn 2 MiB — `load_untyped` cho ELF/PageTable (không dùng cho DMA).
pub fn arena(m: &mut Machine) -> Result<vifast_core::CapId, GpuOpenError> {
    m.add_vm_untyped(RAM_ARENA_BASE, RAM_ARENA_BYTES, RAM_PA_BASE)
        .map_err(|_| GpuOpenError::Device("khong tao duoc ram_untyped gpu"))
}

/// Dựng cspace riêng của `gpu_qemu` + TCB/SC + năm cap boot `35..39` + `Frame` DMA ô 43.
pub fn build(
    m: &mut Machine,
    root: ObjId,
    us: SlotRef,
    vspace: vifast_core::CapId,
    ram: vifast_core::CapId,
) -> GpuRig {
    let cnode = m.add_cnode(GPU_CNODE_SLOTS);
    let irq_obj = m.add_kernel_object(ObjType::IrqControl);
    let irq_cap = m.root_cap(irq_obj);
    let ecam = m.add_boot_frame(pci::ECAM_BASE, 21).expect("cap ecam");
    let dev = m
        .add_vm_untyped(DEV_ARENA_BASE, DEV_ARENA_BYTES, DEV_PA_BASE)
        .expect("cap pci_mmio");
    let dma = m.add_boot_frame(DMA_FRAME_PA, 21).expect("cap dma"); // không đốt khe `Untyped`
    for (slot, cap) in [
        (SLOT_CSPACE, m.root_cap(cnode)),
        (SELF_VSPACE, vspace),
        (RAM_UNTYPED_SLOT, ram),
        (IRQ_CTRL_SLOT, irq_cap),
        (PCI_ECAM_SLOT, ecam),
        (PCI_MMIO_SLOT, dev),
        (DMA_FRAME_SLOT, dma),
    ] {
        m.put_cap(cnode, slot, cap).expect("KT-423j-b: cap boot");
    }
    let tcb_cap = m.retype(us, ObjType::Tcb, 0, 0).expect("cap tcb");
    let sc_cap = m.retype(us, ObjType::SchedContext, 0, 0).expect("cap sc");
    m.put_cap(cnode, TCB_SLOT_SELF, tcb_cap)
        .expect("KT-423j-b: cap tcb");
    m.put_cap(cnode, GPU_SC_SLOT, sc_cap)
        .expect("KT-423j-b: cap sc");
    let tcb = SlotRef::new(cnode, TCB_SLOT_SELF);
    let tcb_obj = m.cap_obj(tcb_cap).expect("KT-423j-b: tcb obj gpu");
    m.tcb_configure(tcb, Some(SlotRef::new(cnode, SLOT_CSPACE)))
        .expect("KT-423j-b: cspace gpu");
    m.sched_control_configure(
        SlotRef::new(root, crate::proc_abi::ep::CTL),
        SlotRef::new(cnode, GPU_SC_SLOT),
        1_000,
        10_000,
    )
    .expect("KT-423j-b: SC gpu");
    m.set_sched_params(tcb, Some(SlotRef::new(cnode, GPU_SC_SLOT)))
        .expect("KT-423j-b: params gpu");
    m.tcb_set_priority(tcb, 6, 10)
        .expect("KT-423j-b: priority gpu");
    m.start_tcb(tcb_obj).expect("KT-423j-b: start gpu");
    GpuRig { tcb_obj }
}
