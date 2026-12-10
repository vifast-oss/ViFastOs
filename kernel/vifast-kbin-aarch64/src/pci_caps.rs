// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-420f`** (`D2-274` §2 / `D2-275` Q5) — **năm cap hạ tầng PCI** (ô `35..39`) trên ảnh
//! **aarch64**, cấp cho **cspace gốc** của rig `k5user` (ảnh **kiểm** — xem dưới).
//!
//! # Vì sao aarch64 cần tệp này (và vì sao nó **chưa** chạy được `pci_probe`)
//!
//! `KT-420e` mới cấp 5 cap này trên **riscv64** (`proc_pci.rs`); `a64`/`x64` giữ `0xFFFF` ở cả
//! năm ô. Task `KT-420f` là parity **cấp cap** cho hai nền tảng còn lại:
//!
//! | ô | cap | nguồn trên aarch64 |
//! |---:|---|---|
//! | 35 | `VSpace` của chính tác vụ | `add_boot_vspace(TTBR0 root, asid)` |
//! | 36 | `Untyped` **RAM** (khe trống kế tiếp) | `add_vm_untyped(arena thật, 16 KiB, `0xC200_0000`)` |
//! | 37 | `IrqControl` | `add_kernel_object(IrqControl)` (`D2-269` Q2: không qua `Retype`) |
//! | 38 | `Frame` 2 MiB ECAM | `add_boot_frame(ECAM_BASE = 0x40_1000_0000, 21)` |
//! | 39 | `Untyped` **Device** cửa sổ MMIO | `add_vm_untyped(arena thật, 4 KiB, PCI_MMIO_WINDOW_BASE)` |
//!
//! # Trung thực: `Frame.Map` trên a64 **vẫn** `NotSupported 18`
//!
//! `D2-274` §2 giả định probe chạy được trên `a64`. **Sai một tầng**: `a64`/`x64` **không** có
//! `ArchVmOps` — động cơ VM (`vifast-core/src/vm/single.rs`) mã hoá **descriptor RISC-V**
//! (`vifast_pte`: `PTE_VALID`/`PTE_PPN_SHIFT`/`is_canonical`) nên **không** cắm được bảng trang
//! AArch64; `KT-419c` đã ghi nợ này ("a64/x64 **chưa** có `ArchVmOps` nên `Frame.Map` device vẫn
//! `NotSupported`, port riêng ~1-1,5 h"). `KT-420f` **không** mở cửa sổ sửa `vifast-core` (ràng
//! buộc cứng của task) ⇒ `Frame.Map`/`PageTable.Map` trên a64 vẫn trả `18` — **fail-closed**.
//!
//! **D2-08** (0 harness marker trên ảnh **sản phẩm**) là lý do tệp chỉ có ở ảnh **kiểm**: chuỗi
//! `# pci:` nằm trong bộ quét 23 tiền tố của `budget-aarch64.sh`, nên ảnh sản phẩm-shell **không**
//! cấp cap (và không in dòng bằng chứng) — cùng mã `k5user`/`pshell` chạy ở ảnh kiểm đã chứng minh.
//!
//! Vì vậy bằng chứng của tệp này là **cấp cap thật + kiểm ngược bằng API đọc** (`cap_info`,
//! `frame_pa`, `frame_size_bits`, `vspace_root_pa`, `untyped_stats`) in thành **một** dòng
//! `# pci: caps …`; nó **không** thay thế được e2e `Frame.Map(device=true)` và điều đó được ghi
//! ở báo cáo task, không giấu.
//!
//! # Fail-closed
//!
//! Mọi bước là `?` trên `KError`: thiếu object cap/slot ⇒ caller (`k5user`) in
//! `# pci fail: …` và dừng ảnh — **không** in dòng `ok=1` khi một ô hở. Số đo (`ecam_pa`,
//! `mmio_pa`, `ram_pa`, `vs_pa`) đọc lại từ `Machine`, không chép hằng mong đợi.

use core::fmt::Write;

use vifast_core::spec::RIGHTS_ALL;
use vifast_core::{KError, Machine, ObjId, ObjType};
use vifast_plat_aarch64::pci::{ECAM_BASE, PCI_MMIO_WINDOW_BASE};

use crate::Console;

// ---------------------------------------------------------------------------------------------
// Ô cap + cửa sổ PA — **trùng** `spec/abi.toml [boot_caps.self]` (check_abi.py canh)
// ---------------------------------------------------------------------------------------------

/// Ô cap `VSpace` của chính tác vụ (`BootCapLayout.self_vspace`).
pub const SELF_VSPACE: usize = 35;
/// Ô cap `Untyped` RAM độc lập (`BootCapLayout.ram_untyped`).
pub const RAM_UNTYPED_SLOT: usize = 36;
/// Ô cap `IrqControl` (`BootCapLayout.irq_ctrl`).
pub const IRQ_CTRL_SLOT: usize = 37;
/// Ô cap `Frame` 2 MiB ECAM (`BootCapLayout.pci_ecam`).
pub const PCI_ECAM_SLOT: usize = 38;
/// Ô cap `Untyped` Device phủ cửa sổ MMIO PCI (`BootCapLayout.pci_mmio`).
pub const PCI_MMIO_SLOT: usize = 39;

/// Sentinel "vắng" của một ô cap boot (`0xFFFF`) — app thường **không** nhận cap nào trong 5 ô.
pub const BOOT_CAP_NONE: u16 = 0xFFFF;

/// Cỡ **leaf BC** của ECAM: 2 MiB (`add_boot_frame(…, 21)`, một block mức 2).
pub const ECAM_FRAME_BITS: u8 = 21;

/// Byte arena **thật** của `ram_untyped` — 16 KiB (`D2-275` Q5: `arena_bytes ≥ 16 KiB`).
pub const RAM_ARENA_BYTES: u32 = 16 * 1024;
/// Byte arena **thật** của `pci_mmio` — 4 KiB (Frame **không** tiêu byte arena, chỉ tiêu cửa sổ PA).
pub const DEV_ARENA_BYTES: u32 = 4 * 1024;

/// Cửa sổ PA **nhãn** của `ram_untyped`: căn 2 MiB (`D2-275` Q5 #1), **ngoài** cửa sổ Device
/// `PCI_MMIO_WINDOW_BASE + 1 GiB = 0x5000_0000` nên hai Untyped không cấp trùng nhãn PA.
pub const RAM_PA_BASE: u64 = 0xC200_0000;

/// Số frame arena phải cấp cho `ram_untyped` (arena phải **liền nhau** — bộ bump của
/// `bootmem::alloc_boot_frame` cấp tuần tự trên một hart).
pub const RAM_ARENA_FRAMES: usize = RAM_ARENA_BYTES as usize / 0x1000;
/// Số frame arena của `pci_mmio`.
pub const DEV_ARENA_FRAMES: usize = DEV_ARENA_BYTES as usize / 0x1000;

/// Bất biến **lúc biên dịch** — cửa sổ `ram_untyped` không chồng cửa sổ Device (1 GiB mỗi cái,
/// `UNTYPED_PA_WINDOW` của core).
const _: () = assert!((RAM_ARENA_BYTES as usize).is_multiple_of(0x1000));
const _: () = assert!((DEV_ARENA_BYTES as usize).is_multiple_of(0x1000));
const _: () = assert!(RAM_PA_BASE.is_multiple_of(2 << 20));
const _: () = assert!(RAM_PA_BASE >= PCI_MMIO_WINDOW_BASE + (1u64 << 30));
const _: () = assert!(ECAM_BASE.is_multiple_of(1 << ECAM_FRAME_BITS));

// ---------------------------------------------------------------------------------------------
// Số đo **đọc lại** từ `Machine` (không phải hằng mong đợi)
// ---------------------------------------------------------------------------------------------

/// Ảnh chụp 5 ô cap sau khi `put_cap` — mọi trường đo bằng API của `Machine`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CapsEvidence {
    /// PA bảng gốc `TTBR0` của `VSpace` ở ô 35 (đọc lại bằng `vspace_root_pa`).
    pub vs_pa: u64,
    /// PA của `Frame` ECAM ở ô 38 (đọc lại bằng `frame_pa`).
    pub ecam_pa: u64,
    /// `size_bits` của Frame ECAM (phải `21`).
    pub ecam_bits: u8,
    /// Byte arena `ram_untyped` (đọc lại bằng `untyped_stats`).
    pub ram_bytes: u32,
    /// Byte arena `pci_mmio`.
    pub dev_bytes: u32,
    /// Cửa sổ PA nhãn của `pci_mmio` (`frame_budget().base`) — phải `PCI_MMIO_WINDOW_BASE`.
    pub mmio_pa: u64,
    /// Số ô trong `35..=39` có cap **đúng loại** và `alive`.
    pub caps_ok: usize,
}

impl CapsEvidence {
    /// `true` ⇔ đủ **5** ô đúng loại + các số đo khớp nguồn cấp (ECAM 2 MiB, MMIO đúng cửa sổ,
    /// arena ≥ 16 KiB / 4 KiB, VSpace PA khác 0).
    pub fn ok(&self) -> bool {
        self.caps_ok == 5
            && self.ecam_pa == ECAM_BASE
            && self.ecam_bits == ECAM_FRAME_BITS
            && self.mmio_pa == PCI_MMIO_WINDOW_BASE
            && self.ram_bytes == RAM_ARENA_BYTES
            && self.dev_bytes == DEV_ARENA_BYTES
            && self.vs_pa != 0
            && self.vs_pa.is_multiple_of(0x1000)
    }
}

/// Cấp `n` frame **liền nhau** từ `bootmem` (bump allocator một hart, boot chưa có ngắt) —
/// `None` khi arena cạn hoặc các frame không liền (fail-closed, không cấp cửa sổ arena rời).
fn alloc_contiguous(n: usize) -> Option<u64> {
    let mut base = 0u64;
    let mut i = 0usize;
    while i < n {
        let pa = vifast_plat_aarch64::bootmem::alloc_boot_frame()?;
        if i == 0 {
            base = pa;
        } else if pa != base + (i as u64) * 0x1000 {
            return None;
        }
        i += 1;
    }
    Some(base)
}

/// Cấp **năm** cap hạ tầng vào cspace `root` (ô `35..39`) + kiểm ngược, trả số đo.
///
/// `vspace_root_pa` = PA bảng gốc **mức 0** của `VSpace` đang hoạt động (`VSpace::root_low`),
/// `asid` = nhãn ASID của nó (`VSPACE_ID = 1`, `1..=254`).
///
/// Lỗi nào cũng là `KError` — caller **không** in `ok=1` khi `Err`.
pub fn build(
    m: &mut Machine,
    root: ObjId,
    vspace_root_pa: u64,
    asid: u16,
) -> Result<CapsEvidence, KError> {
    // ---- 0) Arena **thật** của hai Untyped (frame boot liền nhau, identity-mapped).
    let ram_arena = alloc_contiguous(RAM_ARENA_FRAMES).ok_or(KError::NotEnoughMemory)?;
    let dev_arena = alloc_contiguous(DEV_ARENA_FRAMES).ok_or(KError::NotEnoughMemory)?;

    // ---- 1) Ô 35: cap VSpace của chính rig (`add_boot_*` đã `push_cap` → dùng thẳng CapId).
    let vs = m.add_boot_vspace(vspace_root_pa, asid)?;
    m.put_cap(root, SELF_VSPACE, vs)?;

    // ---- 2) Ô 36: Untyped RAM riêng (KHÔNG cấp `U2` của kernel — `D2-274` Q2 bác PA b).
    let ram = m.add_vm_untyped(ram_arena, RAM_ARENA_BYTES, RAM_PA_BASE)?;
    m.put_cap(root, RAM_UNTYPED_SLOT, ram)?;

    // ---- 3) Ô 37: IrqControl dựng thẳng bằng `add_kernel_object` (`D2-269` Q2).
    let irq_obj = m.add_kernel_object(ObjType::IrqControl);
    let irq = m.root_cap(irq_obj);
    m.put_cap(root, IRQ_CTRL_SLOT, irq)?;

    // ---- 4) Ô 38: Frame 2 MiB của ECAM (`add_boot_frame`, một block mức 2).
    let ecam = m.add_boot_frame(ECAM_BASE, ECAM_FRAME_BITS)?;
    m.put_cap(root, PCI_ECAM_SLOT, ecam)?;

    // ---- 5) Ô 39: Untyped Device phủ cửa sổ MMIO 32-bit của PCIe (nơi driver gán BAR).
    let dev = m.add_vm_untyped(dev_arena, DEV_ARENA_BYTES, PCI_MMIO_WINDOW_BASE)?;
    m.put_cap(root, PCI_MMIO_SLOT, dev)?;

    // ---- 6) Kiểm ngược: đọc lại từng ô, đối chiếu loại/quyền/PA/cỡ.
    measure(m, root)
}

/// Đọc lại 5 ô `35..39` của `root` và dựng [`CapsEvidence`] — **không** cấp gì.
pub fn measure(m: &Machine, root: ObjId) -> Result<CapsEvidence, KError> {
    let mut ok = 0usize;
    let mut ev = CapsEvidence::default();

    let vs = m.cap_at(root, SELF_VSPACE)?;
    let vs_info = m.cap_info(vs)?;
    if vs_info.alive && vs_info.ty == ObjType::VSpace && vs_info.rights == RIGHTS_ALL {
        ev.vs_pa = m.vspace_root_pa(vs)?;
        ok += 1;
    }

    let ram = m.cap_at(root, RAM_UNTYPED_SLOT)?;
    let ram_info = m.cap_info(ram)?;
    if ram_info.alive && ram_info.ty == ObjType::Untyped {
        ev.ram_bytes = u32::try_from(m.untyped_stats(ram)?.capacity).unwrap_or(u32::MAX);
        ok += 1;
    }

    let irq = m.cap_at(root, IRQ_CTRL_SLOT)?;
    let irq_info = m.cap_info(irq)?;
    if irq_info.alive && irq_info.ty == ObjType::IrqControl && irq_info.rights == RIGHTS_ALL {
        ok += 1;
    }

    let ecam = m.cap_at(root, PCI_ECAM_SLOT)?;
    let ecam_info = m.cap_info(ecam)?;
    if ecam_info.alive && ecam_info.ty == ObjType::Frame && ecam_info.rights == RIGHTS_ALL {
        ev.ecam_pa = m.frame_pa(ecam)?;
        ev.ecam_bits = m.frame_size_bits(ecam)?;
        ok += 1;
    }

    let dev = m.cap_at(root, PCI_MMIO_SLOT)?;
    let dev_info = m.cap_info(dev)?;
    if dev_info.alive && dev_info.ty == ObjType::Untyped {
        ev.dev_bytes = u32::try_from(m.untyped_stats(dev)?.capacity).unwrap_or(u32::MAX);
        ev.mmio_pa = m.frame_budget(dev)?.base;
        ok += 1;
    }

    ev.caps_ok = ok;
    Ok(ev)
}

/// In **một** dòng bằng chứng `# pci: caps …` (runner `run-aarch64.sh` đòi).
///
/// Một `writeln!` duy nhất trên `console` ⇒ không bị dòng `# sys:` của kernel chen giữa (khuôn
/// `pci_probe.rs`). Chỉ in `ok=1` khi `Evidence::ok()` — sai số đo vẫn in nhưng `ok=0`.
pub fn announce(console: &mut Console, ev: &CapsEvidence) {
    let _ = writeln!(
        console,
        "# pci: caps self_vspace={SELF_VSPACE} ram_untyped={RAM_UNTYPED_SLOT} irq_ctrl={IRQ_CTRL_SLOT} ecam={PCI_ECAM_SLOT} mmio={PCI_MMIO_SLOT} vs_pa=0x{:x} ecam_pa=0x{:x} ecam_bits={} ram_pa=0x{:x} ram_bytes={} mmio_pa=0x{:x} dev_bytes={} caps_ok={} ok={}",
        ev.vs_pa,
        ecam_pa_or_none(ev),
        ev.ecam_bits,
        RAM_PA_BASE,
        ev.ram_bytes,
        ev.mmio_pa,
        ev.dev_bytes,
        ev.caps_ok,
        u8::from(ev.ok()),
    );
}

/// PA ECAM in ra log — `0xFFFF` (sentinel `BootCapLayout::BOOT_CAPS_NONE_CSPACE`) khi ô 38 rỗng.
/// Trên `aarch64` ô 38 **luôn** có (ECAM là hằng), nhưng hàm giữ cùng dạng với `x86_64` để log
/// hai nền tảng so được từng trường.
pub const fn ecam_pa_or_none(ev: &CapsEvidence) -> u64 {
    if ev.ecam_pa == 0 {
        BOOT_CAP_NONE as u64
    } else {
        ev.ecam_pa
    }
}

/// Ca âm **của chính rig**: CNode gốc **không** có cap nào trong `35..39` trước khi `build` —
/// caller dùng để chứng minh "app thường không nhận cap PCI" (`D2-274` §2, khuôn `proc_pci`).
pub fn slots_empty(m: &Machine, root: ObjId) -> usize {
    let mut empty = 0usize;
    for slot in [
        SELF_VSPACE,
        RAM_UNTYPED_SLOT,
        IRQ_CTRL_SLOT,
        PCI_ECAM_SLOT,
        PCI_MMIO_SLOT,
    ] {
        if matches!(m.cap_at(root, slot), Err(KError::SlotEmpty)) {
            empty += 1;
        }
    }
    empty
}
