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

#[cfg(any(feature = "product-gpu", feature = "product-gpu-input"))]
use vifast_core::ObjType;
use vifast_core::{Machine, ObjId, SlotRef};
use vifast_plat_riscv64::pci::{self};
use vifast_plat_riscv64::pci::{PciError, VirtioKind};

use crate::proc_abi::ep;

use crate::proc_abi::{SLOT_CSPACE, TCB_SLOT_SELF};

// **`KT-435b`** — rig gộp: chạy một tiến trình U-mode bằng runner thiết bị **dùng chung** của
// `proc_rt` (đã `pub(crate)`), để `proc_rt.rs` vẫn dưới trần R1 1.500 dòng.
#[cfg(feature = "product-gpu-input")]
use core::fmt::Write;
#[cfg(feature = "product-gpu-input")]
use vifast_plat_common::PlatformWriter;
#[cfg(feature = "product-gpu-input")]
use vifast_plat_riscv64::Riscv64Virt;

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

/// PA khung **4 KiB** cho DMA bàn phím (KT-831 desktop) — RAM QEMU thật, sau khung DMA GPU 2 MiB.
#[cfg(feature = "product-desktop")]
pub const INPUT_DMA_FRAME_PA: u64 = 0x8560_0000;

/// **`KT-840`** — PA khung **4 KiB** cho DMA **tablet** (input thứ hai, desktop) — RAM QEMU thật,
/// sau khung DMA bàn phím.
#[cfg(feature = "product-desktop")]
pub const TABLET_DMA_FRAME_PA: u64 = 0x8580_0000;

/// Arena `pci_mmio` 4 KiB (Untyped **Device** chỉ cần **một** trang byte); cửa sổ **PA nhãn** =
/// leaf 0 cửa sổ MMIO PCI (nơi [`open`] gán BAR gpu).
#[cfg(feature = "product-gpu")]
pub const DEV_ARENA_BASE: u64 = 0x84F0_0000;
/// Cỡ arena `pci_mmio` (4 KiB).
#[cfg(feature = "product-gpu")]
pub const DEV_ARENA_BYTES: u32 = 4096;
/// **KT-682**/**`KT-715`** — PA **nhãn** runtime của arena `pci_mmio`: PA mà `discover` **đã ghi**
/// vào BAR cho `VirtioKind::Gpu` ([`pci::bar_base`]) — đúng cho **cả** BAR32 (leaf cửa sổ 32-bit)
/// lẫn BAR64 (leaf cửa sổ 64-bit); chưa gán ⇒ PA dự phòng cũ (leaf cửa sổ 64-bit).
pub fn dev_pa_base() -> u64 {
    pci::bar_base(VirtioKind::Gpu)
}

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
///
/// **`KT-715`** — dùng [`pci::init_for_at_bars`] với **cả** hai PA của leaf `VirtioKind::Gpu`
/// ([`pci::assign_at_for`]): `discover` đo loại BAR rồi chọn PA 32-bit hay 64-bit, thay vì chữ ký
/// một-PA (PA 64-bit bị coi là PA cửa sổ 32-bit ⇒ thiết bị BAR32 `assign-outside` và nhãn arena
/// lệch). Hành vi QEMU `virt` (BAR64) không đổi: `mmio64` = leaf 4 cửa sổ 64-bit.
pub fn open() -> Result<(), GpuOpenError> {
    match pci::init_for_at_bars(VirtioKind::Gpu, pci::assign_at_for(VirtioKind::Gpu)) {
        Ok(_) => Ok(()),
        Err(fail) if fail.error == PciError::NoDevice => Err(GpuOpenError::NoDevice),
        Err(fail) => Err(GpuOpenError::Device(fail.error.name())),
    }
}

/// Kết quả dựng: TCB của gpu mà `proc_rt` cần để chạy lượt U-mode.
#[cfg(feature = "product-gpu")]
pub struct GpuRig {
    /// Object TCB của `gpu_qemu`.
    pub tcb_obj: ObjId,
}

/// `Untyped` RAM 2 MiB căn 2 MiB — `load_untyped` cho ELF/PageTable (không dùng cho DMA).
/// Generic trên `(S, O)` (**KT-829**): ảnh General (`Machine<UntypedStore, _>` ở
/// `proc_termsrv`) dùng cùng một nguồn tạo arena với ảnh Mission (`StaticStore`).
pub fn arena<S: vifast_core::KernelStore, O: vifast_core::CoreObserver>(
    m: &mut Machine<S, O>,
) -> Result<vifast_core::CapId, GpuOpenError> {
    m.add_vm_untyped(RAM_ARENA_BASE, RAM_ARENA_BYTES, RAM_PA_BASE)
        .map_err(|_| GpuOpenError::Device("khong tao duoc ram_untyped gpu"))
}

/// Dựng cspace riêng của `gpu_qemu` + TCB/SC + năm cap boot `35..39` + `Frame` DMA ô 43.
#[cfg(feature = "product-gpu")]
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
        .add_vm_untyped(DEV_ARENA_BASE, DEV_ARENA_BYTES, dev_pa_base())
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
        SlotRef::new(root, ep::CTL),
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

// ---------------------------------------------------------------------------------------------
// `KT-435b` — rig **gộp** GPU + bàn phím trong **một** tiến trình
// ---------------------------------------------------------------------------------------------

/// **`KT-435b`** — ô cap `Frame` **2 MiB** của leaf BAR **bàn phím** (leaf 1 cửa sổ MMIO PCI).
///
/// Ngoài `BootCapLayout` v3: `35..39` là 5 cap boot (spec), ô **40** là `Frame` BAR bàn phím,
/// `41`/`42` là ô nháp `Retype` của chương trình, `43` là `Frame` DMA ⇒ **0 cap boot mới**,
/// **0 ô spec mới** (`spec/abi.toml` không đổi). Chương trình gộp tự `Frame.GetAddress` +
/// `Frame.Map` ô 39/40 (cùng khuôn `fs_qemu` map `Frame` BAR).
#[cfg(any(feature = "product-gpu-input", feature = "product-desktop"))]
pub const INPUT_BAR_FRAME_SLOT: usize = 40;

/// **`KT-435b`**/**`KT-715`** — leaf của **`VirtioKind::Input`** trong cửa sổ MMIO PCI (nơi
/// [`crate::proc_input::open_bars`] gán BAR bàn phím trong ảnh gộp). Leaf của `virtio-gpu`
/// ([`dev_pa_base`]) và leaf này **rời nhau** (4 so với 3) nên hai BAR không đè.
///
/// **`KT-715`** — đọc PA **đã gán** ([`pci::bar_base`]) chứ không phải nhãn dự phòng: gọi hàm
/// này **sau** `open_bars`; nhãn `Frame` 2 MiB (ô 40) vì thế luôn bằng PA đã ghi lên BAR.
#[cfg(any(feature = "product-gpu-input", feature = "product-desktop"))]
pub fn input_bar_leaf_base() -> u64 {
    pci::bar_base(VirtioKind::Input)
}

/// **`KT-435b`** — kết quả dựng rig gộp: TCB của tiến trình U-mode duy nhất.
#[cfg(feature = "product-gpu-input")]
pub struct GpuInputRig {
    /// Object TCB của `gpukey_qemu` để `proc_rt` chạy một lượt bounded.
    pub tcb_obj: ObjId,
}

/// **`KT-435b`** — dựng cspace của **một** tiến trình U-mode dùng **cả** `virtio-gpu` **và**
/// `virtio-keyboard`: năm cap hạ tầng `35..39` + `Frame` 2 MiB BAR bàn phím (ô 40) + `Frame`
/// 2 MiB DMA của GPU (ô 43) + TCB/SC.
///
/// # Vì sao **hai** `Frame` BAR (không `Untyped` Device)
///
/// Kernel đã gán BAR của GPU ở **leaf 0** ([`open`]) và của bàn phím ở **leaf 1**
/// ([`crate::proc_input::open_bars`]). Mỗi leaf là một `Frame` 2 MiB dựng bằng `add_boot_frame`
/// (cùng khuôn `proc_fs_srv` khi ảnh `product-all` hết 6/6 khe `Untyped`) ⇒ rig gộp **không đốt**
/// khe `Untyped` nào, và chương trình tự `Frame.Map` hai cửa sổ MMIO đó. DMA của bàn phím
/// (`Frame` 4 KiB) do chương trình `Retype` từ `Untyped` RAM (ô 36) — cùng đường `input_qemu`.
///
/// # Bố cục (cố định, kiểm bởi `check-boot-abi.py` ở các ô `35..39`)
///
/// | ô | cap |
/// |---:|---|
/// | 35 | `VSpace` của chính tiến trình |
/// | 36 | `Untyped` RAM (nạp ảnh + PageTable + `Frame` 4 KiB DMA bàn phím) |
/// | 37 | `IrqControl` (không dùng: driver poll) |
/// | 38 | `Frame` 2 MiB ECAM |
/// | 39 | `Frame` 2 MiB leaf BAR GPU (leaf 0) |
/// | 40 | `Frame` 2 MiB leaf BAR bàn phím (leaf 1) |
/// | 43 | `Frame` 2 MiB RAM DMA của GPU (framebuffer + virtqueue) |
#[cfg(feature = "product-gpu-input")]
pub fn build_gpu_input(
    m: &mut Machine,
    root: ObjId,
    us: SlotRef,
    vspace: vifast_core::CapId,
    ram: vifast_core::CapId,
) -> GpuInputRig {
    let cnode = m.add_cnode(GPU_CNODE_SLOTS);
    let self_cap = m.root_cap(cnode);
    m.put_cap(cnode, SLOT_CSPACE, self_cap)
        .expect("KT-435b: cspace self");
    m.put_cap(cnode, SELF_VSPACE, vspace)
        .expect("KT-435b: cap self_vspace");
    m.put_cap(cnode, RAM_UNTYPED_SLOT, ram)
        .expect("KT-435b: cap ram_untyped");
    let irq_obj = m.add_kernel_object(ObjType::IrqControl);
    let irq_cap = m.root_cap(irq_obj);
    m.put_cap(cnode, IRQ_CTRL_SLOT, irq_cap)
        .expect("KT-435b: cap irq_ctrl");
    let ecam = m
        .add_boot_frame(pci::ECAM_BASE, 21)
        .expect("KT-435b: add_boot_frame ECAM 2 MiB");
    m.put_cap(cnode, PCI_ECAM_SLOT, ecam)
        .expect("KT-435b: cap pci_ecam");
    // Leaf 0: BAR GPU đã gán bởi `proc_gpu::open` (xem `proc_rt`).
    let gpu_bar = m
        .add_boot_frame(dev_pa_base(), 21)
        .expect("KT-435b: add_boot_frame BAR gpu (leaf 0)");
    m.put_cap(cnode, PCI_MMIO_SLOT, gpu_bar)
        .expect("KT-435b: cap pci_mmio (BAR gpu)");
    // Leaf bàn phím: BAR đã gán bởi `proc_input::open_bars`; PA nhãn đo được qua
    // `input_bar_leaf_base()` (leaf của `VirtioKind::Input`, khác leaf GPU).
    let input_bar = m
        .add_boot_frame(input_bar_leaf_base(), 21)
        .expect("KT-435b: add_boot_frame BAR bàn phím (leaf 1)");
    m.put_cap(cnode, INPUT_BAR_FRAME_SLOT, input_bar)
        .expect("KT-435b: cap BAR bàn phím (ô 40)");
    // DMA GPU: khung 2 MiB trên **RAM thật** (không đốt khe `Untyped`), cùng PA `proc_gpu`.
    let dma = m
        .add_boot_frame(DMA_FRAME_PA, 21)
        .expect("KT-435b: add_boot_frame DMA gpu");
    m.put_cap(cnode, DMA_FRAME_SLOT, dma)
        .expect("KT-435b: cap DMA gpu (ô 43)");

    let tcb_cap = m
        .retype(us, ObjType::Tcb, 0, 0)
        .expect("KT-435b: retype tcb gpu-input");
    m.put_cap(cnode, TCB_SLOT_SELF, tcb_cap)
        .expect("KT-435b: cap tcb gpu-input");
    let sc_cap = m
        .retype(us, ObjType::SchedContext, 0, 0)
        .expect("KT-435b: retype sc gpu-input");
    m.put_cap(cnode, GPU_SC_SLOT, sc_cap)
        .expect("KT-435b: cap sc gpu-input");
    let tcb = SlotRef::new(cnode, TCB_SLOT_SELF);
    let tcb_obj = m.cap_obj(tcb_cap).expect("KT-435b: tcb obj gpu-input");
    m.tcb_configure(tcb, Some(SlotRef::new(cnode, SLOT_CSPACE)))
        .expect("KT-435b: cspace gpu-input");
    m.sched_control_configure(
        SlotRef::new(root, ep::CTL),
        SlotRef::new(cnode, GPU_SC_SLOT),
        1_000,
        10_000,
    )
    .expect("KT-435b: SC gpu-input");
    m.set_sched_params(tcb, Some(SlotRef::new(cnode, GPU_SC_SLOT)))
        .expect("KT-435b: params gpu-input");
    m.tcb_set_priority(tcb, 6, 10)
        .expect("KT-435b: priority gpu-input");
    m.start_tcb(tcb_obj).expect("KT-435b: start gpu-input");
    GpuInputRig { tcb_obj }
}

/// **`KT-435b`** — ô chương trình U-mode của `gpukey_qemu` (dùng lại ô 2 như `rng_qemu`/
/// `input_qemu`/`gpu_qemu`: mỗi ảnh chỉ mở **một** rig thiết bị, `MAX_PROCS` của loader là 6).
#[cfg(feature = "product-gpu-input")]
const SLOT_GPU_INPUT: usize = 2;

/// **`KT-435b`** — số lượt U-mode tối đa của `gpukey_qemu` (GPU bring-up + hai lần render/flush +
/// bring-up bàn phím + poll phím có trần). Chặn trên fail-closed, **không** phải ngưỡng thời gian.
#[cfg(feature = "product-gpu-input")]
const GPU_INPUT_BOOT_TURNS: usize = 64;

/// **`KT-435b`** — ảnh **gộp** GPU + bàn phím của ảnh sản phẩm (`product-gpu-input`): **một**
/// tiến trình U-mode mở **cả** `virtio-gpu` **và** `virtio-keyboard`, vẽ terminal rồi echo ký tự
/// vừa gõ vào **cùng** framebuffer — chuỗi "phím → pixel" khép kín trong một tiến trình.
#[cfg(feature = "product-gpu-input")]
static GPUKEY_QEMU_ELF: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/gpukey_qemu.elf"));

/// **`KT-435b`** — chạy rig **gộp** GPU + bàn phím: gán BAR GPU ở leaf 0 và BAR bàn phím ở leaf 1
/// (hai leaf rời nhau của **cùng** cửa sổ MMIO PCI), cấp **một** cspace
/// ([`build_gpu_input`]) rồi chạy `gpukey_qemu.elf` **một** lượt bounded.
///
/// Không có thiết bị nào ⇒ `# product <kind>: no device` + `# product gpu-input: no device` và
/// boot tiếp (`KT-342a`); gán BAR hỏng ⇒ `fail()` có tên (fail-closed). Hàm nằm ở **rig** (không
/// phải `proc_rt`) để giữ `proc_rt.rs` dưới trần R1 1.500 dòng.
#[cfg(feature = "product-gpu-input")]
pub(crate) fn run_product(platform: &Riscv64Virt, root: ObjId) {
    let gpu_present = crate::proc_rt::device_srv_open(
        platform,
        open().map_err(|error| match error {
            GpuOpenError::NoDevice => None,
            other => Some(other.reason()),
        }),
        "gpu",
    );
    let input_present = crate::proc_rt::device_srv_open(
        platform,
        crate::proc_input::open_bars(pci::assign_at_for(VirtioKind::Input)).map_err(|error| {
            match error {
                crate::proc_input::InputOpenError::NoDevice => None,
                other => Some(other.reason()),
            }
        }),
        "input",
    );
    if gpu_present && input_present {
        crate::proc_rt::run_device_srv(
            platform,
            root,
            "gpu-input",
            SLOT_GPU_INPUT,
            GPU_INPUT_BOOT_TURNS,
            dev_pa_base(),
            RAM_ARENA_BYTES,
            GPUKEY_QEMU_ELF,
            |m| arena(m).map_err(|e| e.reason()),
            |m, root, us, vspace, ram| build_gpu_input(m, root, us, vspace, ram).tcb_obj,
        );
    } else {
        let mut w = PlatformWriter(platform);
        let _ = writeln!(w, "# product gpu-input: no device (thieu gpu hoac input)");
    }
}
