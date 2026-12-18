// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-423j`** (`D2-271` cutover #3, `D2-274` R2, `D2-275` Q3) — rig cap của **`inputsrv` U-mode**
//! trên ảnh sản phẩm riscv64: cấp **năm** cap hạ tầng `BootCapLayout` v3 (ô `35..39`) + TCB/SC,
//! rồi để `proc_rt` chạy `input_qemu.elf` **một lượt**.
//!
//! # Đây là **toàn bộ** phần bàn phím còn lại của kernel
//!
//! `KT-423f` đã xoá `virtio_input.rs` khỏi `v2/kernel/`; kernel chỉ còn **hai** việc, không phải
//! driver: [`open`] **gán BAR** (firmware-less `rv` — chính sách **nền tảng**) rồi trả `NoDevice`
//! **sạch** khi không có bàn phím (`KT-342a`), và [`build`] dựng cspace riêng với năm cap boot.
//! Mọi thứ khác (PCI ECAM/BAR, DMA, hai virtqueue `event`/`status`, giải mã `EV_KEY` → ASCII, LED)
//! chạy **trong** `input_qemu` (`v2/user/inputsrv`, `#![forbid(unsafe_code)]`) — bằng chứng QEMU
//! thật là dòng `# input: key a code=30 ascii=0x61` do chính U-mode in.
//!
//! # Cùng vùng nhớ và cùng leaf BAR với `proc_rng`
//!
//! Hai ảnh `product-rng`/`product-input` **không** bao giờ bật cùng nhau (mỗi ảnh một thiết bị —
//! `MAX_MAPPINGS`/`MAX_UNTYPED_SLOTS` là bất biến, không nới), nhưng vẫn đặt **cùng** dải để bản
//! đồ bộ nhớ chỉ có **một** định nghĩa: arena `ram_untyped` 2 MiB căn 2 MiB, `pci_mmio` leaf 0
//! cửa sổ MMIO PCI (`PCI_DRIVER_LEAVES = 1` khi ảnh chỉ bật `product-shell`). PA nhãn = PA thật
//! ⇒ `Frame.GetAddress` trả đúng RAM QEMU và DMA đi `IOVA = PA` (ảnh `rv` không IOMMU).

#[cfg(feature = "product-input")]
use vifast_core::{Machine, ObjId, ObjType, SlotRef};
use vifast_plat_riscv64::pci;
// **`KT-682`** — ảnh gộp `product-gpu-input` gọi [`open_bars`] trực tiếp (hai thiết bị trong một
// tiến trình) mà **không** bật `product-input`; gate theo `any(...)` để import không bị
// `unused import` ở biến thể chỉ-gộp lẫn không bị thiếu tên ở biến thể gộp.
#[cfg(any(
    feature = "product-input",
    feature = "product-gpu-input",
    feature = "product-desktop"
))]
use vifast_plat_riscv64::pci::{PciError, VirtioKind};

#[cfg(feature = "product-input")]
use crate::proc_abi::{SLOT_CSPACE, TCB_SLOT_SELF};

/// Ô `SchedContext` của input trong cnode riêng.
#[cfg(feature = "product-input")]
pub const INPUT_SC_SLOT: usize = 30;
/// Cỡ cnode của input: **64 ô** (đủ `0..42` cho cap boot + ô nháp `Retype`).
#[cfg(feature = "product-input")]
pub const INPUT_CNODE_SLOTS: usize = 64;

/// Ô cap `VSpace` của chính input (`BootCapLayout.self_vspace`).
#[cfg(feature = "product-input")]
pub const SELF_VSPACE: usize = 35;
/// Ô cap `Untyped` RAM 2 MiB (`BootCapLayout.ram_untyped`).
#[cfg(feature = "product-input")]
pub const RAM_UNTYPED_SLOT: usize = 36;
/// Ô cap `IrqControl` (`BootCapLayout.irq_ctrl`).
#[cfg(feature = "product-input")]
pub const IRQ_CTRL_SLOT: usize = 37;
/// **`KT-474`** — ô cap `Notification` rig cấp cho driver: kênh **duy nhất** để `IrqHandler`
/// báo ngắt tới U-mode (`IrqHandler.SetNotification` rồi `Recv`). Chọn ô **sau** ba ô nháp
/// `Retype` của chương trình (`40..=42`, `input_qemu.rs`) để `IrqControl.GetLine` (cấp handler
/// vào ô trống **đầu tiên**) không đè lên ô nháp nào; ô 43 vì thế luôn bận, handler rơi vào 44.
#[cfg(feature = "product-input")]
pub const NTFN_SLOT: usize = 43;
/// Ô cap `Frame` 2 MiB ECAM (`BootCapLayout.pci_ecam`).
#[cfg(feature = "product-input")]
pub const PCI_ECAM_SLOT: usize = 38;
/// Ô cap `Untyped` Device leaf BAR (`BootCapLayout.pci_mmio`).
#[cfg(feature = "product-input")]
pub const PCI_MMIO_SLOT: usize = 39;

/// Arena **thật** của `ram_untyped` (2 MiB, căn 2 MiB) — ngoài mọi vùng của U2/netsrv/fs/rng.
#[cfg(feature = "product-input")]
pub const RAM_ARENA_BASE: u64 = 0x83C0_0000;
/// Cỡ arena `ram_untyped`: **8 MiB** — khung DMA của driver là `Frame` **2 MiB** liên tục
/// (`virtqueue`+`status` ring trong một trang, nhưng `Retype(Frame, 21)` là đơn vị cấp của
/// `ram_untyped`), nên arena phải rộng hơn 2 MiB cộng phần ảnh/PageTable đã dùng.
#[cfg(feature = "product-input")]
pub const RAM_ARENA_BYTES: u32 = 8 * 1024 * 1024;
/// Cửa sổ **PA** của `ram_untyped` — **sau** arena (arena cấp PageTable, cửa sổ PA cấp Frame);
/// hai vùng phải **rời nhau** (bài học `KT-421c`: đặt trùng ⇒ `Obj(AlreadyMapped)`).
#[cfg(feature = "product-input")]
pub const RAM_PA_BASE: u64 = 0x8440_0000;

/// Arena (byte thật) của `pci_mmio` — 4 KiB (Untyped **Device** chỉ cần **một** trang byte).
#[cfg(feature = "product-input")]
pub const DEV_ARENA_BASE: u64 = 0x83B0_0000;
/// Cỡ arena `pci_mmio` (4 KiB).
#[cfg(feature = "product-input")]
pub const DEV_ARENA_BYTES: u32 = 4096;
/// **KT-682**/**`KT-715`** — PA **nhãn** runtime của arena `pci_mmio` (nơi [`open`] gán BAR
/// input): PA mà `discover` **đã ghi** vào BAR ([`pci::bar_base`]) — đúng cho **cả** BAR32 lẫn
/// BAR64; chưa gán ⇒ PA dự phòng cũ (leaf cửa sổ 64-bit).
#[cfg(feature = "product-input")]
pub fn dev_pa_base() -> u64 {
    vifast_plat_riscv64::pci::bar_base(vifast_plat_riscv64::pci::VirtioKind::Input)
}

/// Lỗi mở bàn phím của ảnh sản phẩm: tách "không có thiết bị" khỏi "có thiết bị nhưng hỏng".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputOpenError {
    /// Không tìm thấy `virtio-keyboard` ⇒ **chạy tiếp** (`# product input: no device`).
    NoDevice,
    /// Có thiết bị nhưng `pci::init_for_at_bars`/gán BAR hỏng ⇒ PANIC có tên (fail-closed).
    Device(&'static str),
}

impl InputOpenError {
    /// Lý do dạng chữ cho `proc_rt::fail`.
    pub const fn reason(self) -> &'static str {
        match self {
            InputOpenError::NoDevice => "pci input: khong tim thay thiet bi",
            InputOpenError::Device(why) => why,
        }
    }
}

/// Gán BAR cho `virtio-keyboard` ở **S-mode** (firmware-less `rv`) — **không** mở driver.
///
/// **`KT-715`** — đường của ảnh `product-input` **một** thiết bị: [`open_bars`] với cặp PA
/// **một nguồn** của leaf `VirtioKind::Input` ([`pci::assign_at_for`]) ⇒ `discover` đo loại BAR
/// rồi chọn PA cửa sổ 32-bit hay 64-bit (chữ ký một-PA cũ chỉ đúng khi caller đưa PA cửa sổ
/// 32-bit). Ảnh gộp gọi thẳng [`open_bars`] với cùng cặp PA.
#[cfg(feature = "product-input")]
pub fn open() -> Result<(), InputOpenError> {
    open_bars(pci::assign_at_for(VirtioKind::Input))
}

/// **`KT-435b`**/**`KT-715`** — như [`open`] nhưng nhận **cả hai** PA ứng viên ([`pci::AssignAt`])
/// thay vì một PA.
///
/// Ảnh gộp `product-gpu-input` mở **hai** thiết bị trong **một** tiến trình: `virtio-gpu` giữ
/// leaf của `VirtioKind::Gpu` ([`crate::proc_gpu::dev_pa_base`]) và `virtio-keyboard` leaf của
/// `VirtioKind::Input` ([`pci::assign_at_for`]) — hai BAR **rời nhau** (leaf 4 so với leaf 3),
/// không đè lên BAR của GPU. Cùng chính sách nền tảng (firmware-less `rv`) và cùng kiểm chồng
/// lấn của `pci_wire`; nhãn arena đọc lại bằng [`dev_pa_base`] = PA **đã gán** (không phải dự
/// phòng), nên `Frame` 2 MiB của leaf bàn phím luôn đúng chỗ.
pub fn open_bars(at: pci::AssignAt) -> Result<(), InputOpenError> {
    match pci::init_for_at_bars(VirtioKind::Input, at) {
        Ok(_) => Ok(()),
        Err(fail) if fail.error == PciError::NoDevice => Err(InputOpenError::NoDevice),
        Err(fail) => Err(InputOpenError::Device(fail.error.name())),
    }
}

/// **`KT-840`** — gán BAR cho **thiết bị input thứ hai** (virtual tablet) của ảnh desktop: bỏ
/// qua bàn phím (`skip=1`), BAR tại leaf Input + [`pci::TABLET_BAR_OFFSET`] ⇒ dùng lại Frame
/// 2 MiB của bàn phím. Vắng tablet ⇒ `NoDevice` (fail-soft, desktop vẫn chạy không con trỏ).
#[cfg(feature = "product-desktop")]
pub fn open_tablet() -> Result<(), InputOpenError> {
    match pci::init_input_tablet(pci::assign_at_for_tablet()) {
        Ok(_) => Ok(()),
        Err(fail) if fail.error == PciError::NoDevice => Err(InputOpenError::NoDevice),
        Err(fail) => Err(InputOpenError::Device(fail.error.name())),
    }
}

/// Kết quả dựng: TCB của input mà `proc_rt` cần để chạy lượt U-mode.
#[cfg(feature = "product-input")]
pub struct InputRig {
    /// Object TCB của `input_qemu` (để `turn`/`start_tcb`).
    pub tcb_obj: ObjId,
}

/// Tạo **nguồn nhớ** của input: `Untyped` RAM 2 MiB căn 2 MiB — `load_untyped` **và** arena DMA.
#[cfg(feature = "product-input")]
pub fn arena(m: &mut Machine) -> Result<vifast_core::CapId, InputOpenError> {
    m.add_vm_untyped(RAM_ARENA_BASE, RAM_ARENA_BYTES, RAM_PA_BASE)
        .map_err(|_| InputOpenError::Device("khong tao duoc ram_untyped input"))
}

/// Dựng cspace riêng của `input_qemu` + TCB/SC + năm cap boot `35..39`.
#[cfg(feature = "product-input")]
pub fn build(
    m: &mut Machine,
    root: ObjId,
    us: SlotRef,
    vspace: vifast_core::CapId,
    ram: vifast_core::CapId,
) -> InputRig {
    let cnode = m.add_cnode(INPUT_CNODE_SLOTS);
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
    // **`KT-474`** — `Notification` **duy nhất** của handler ngắt thiết bị. Kernel sở hữu nguồn
    // cap (U-mode **không** `Retype` được `Notification` qua invocation — `retype_target` chỉ mở
    // Frame/PageTable/VSpace), nên rig phải cấp; driver bind 1:1 bằng `IrqHandler.SetNotification`
    // rồi chặn trên `Recv(ntfn)` (0 syscall `spec/` mới). Ca âm (`input-no-irq`): **không** cấp.
    #[cfg(not(feature = "input-no-irq"))]
    {
        let ntfn = m
            .retype(us, ObjType::Notification, 0, 0)
            .expect("KT-474: retype notification input");
        m.put_cap(cnode, NTFN_SLOT, ntfn)
            .expect("KT-474: cap notification input");
    }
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
        .expect("KT-423j: retype tcb input");
    m.put_cap(cnode, TCB_SLOT_SELF, tcb_cap)
        .expect("KT-423j: cap tcb input");
    let sc_cap = m
        .retype(us, ObjType::SchedContext, 0, 0)
        .expect("KT-423j: retype sc input");
    m.put_cap(cnode, INPUT_SC_SLOT, sc_cap)
        .expect("KT-423j: cap sc input");
    let tcb = SlotRef::new(cnode, TCB_SLOT_SELF);
    let tcb_obj = m.cap_obj(tcb_cap).expect("KT-423j: tcb obj input");
    m.tcb_configure(tcb, Some(SlotRef::new(cnode, SLOT_CSPACE)))
        .expect("KT-423j: cspace input");
    m.sched_control_configure(
        SlotRef::new(root, crate::proc_abi::ep::CTL),
        SlotRef::new(cnode, INPUT_SC_SLOT),
        1_000,
        10_000,
    )
    .expect("KT-423j: SC input");
    m.set_sched_params(tcb, Some(SlotRef::new(cnode, INPUT_SC_SLOT)))
        .expect("KT-423j: params input");
    m.tcb_set_priority(tcb, 6, 10)
        .expect("KT-423j: priority input");
    m.start_tcb(tcb_obj).expect("KT-423j: start input");
    InputRig { tcb_obj }
}
