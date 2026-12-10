// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-420f`** (`D2-274` §2 / `D2-275` Q5) — **năm cap hạ tầng PCI** (ô `35..39`) trên ảnh
//! **x86_64**, cấp cho cspace của shell/procsrv (`shellpath` dựng cho **cả** ảnh sản phẩm lẫn
//! ảnh kiểm).
//!
//! # Điểm khác riscv64/aarch64: ECAM **đọc từ `MCFG` lúc chạy**
//!
//! Trên x86_64 gốc ECAM **không** phải hằng: `-M q35` mô tả nó trong bảng ACPI `MCFG`
//! (`0xB000_0000`), còn `-M pc` (i440fx) **không có** `MCFG` ⇒ chỉ có legacy `0xCF8`/`0xCFC`.
//! Tệp này lấy gốc từ [`vifast_plat_x86_64::pci::access_runtime`] — hàm **đi qua** `RSDP → RSDT/
//! XSDT → MCFG` + kiểm checksum + kiểm `boot::mmio_mapped` (cùng đường mà driver PCI dùng, **0
//! hằng số ECAM** trong tệp này).
//!
//! | máy | `MCFG` | ô 38 (`pci_ecam`) | dòng `# pci: caps …` |
//! |---|---|---|---|
//! | `-M q35` | có | `Frame` 2 MiB @ gốc MCFG | `mcfg=1 ecam_pa=0xb0000000 caps_ok=5` |
//! | `-M pc` | **không** | **rỗng** (`0xFFFF`, fail-closed) | `mcfg=0 ecam_pa=0xffff caps_ok=4` |
//!
//! Ca âm `-M pc` là **hợp đồng** (`D2-274` §2): không có `MCFG` thì **không** cấp Frame ECAM giả
//! — U-mode đọc `0xFFFF` là biết "không có cap", đúng `[boot_caps].none_cspace` của `spec/abi.toml`.
//!
//! # `pci_mmio` phủ **BAR firmware 12 MiB** (`0xFE00_0000..`)
//!
//! SeaBIOS đã enumerate và gán BAR trước khi ảnh chạy (đo được: virtio-net `BAR4 = 0xFE00_0000`,
//! `BAR1 = 0xFEBD_1000`) nên Untyped Device phải phủ **trọn** cửa sổ firmware dùng, không chỉ một
//! leaf 2 MiB như `riscv64`. Cửa sổ chọn `0xFE00_0000` (cùng gốc driver đọc) — 1 GiB của
//! `UNTYPED_PA_WINDOW` phủ tới `0x1_3E00_0000`, **không** chồng cửa sổ `ram_untyped`
//! (`0x1_4000_0000`).
//!
//! # Trung thực: `Frame.Map` trên x64 **vẫn** `NotSupported 18`
//!
//! Như `aarch64` (xem `vifast-kbin-aarch64/src/pci_caps.rs`): động cơ VM của `vifast-core` mã hoá
//! descriptor RISC-V nên `x86_64` **không** có `ArchVmOps` (`KT-419c` đã ghi nợ). Task `KT-420f`
//! bị cấm chạm `vifast-core` ⇒ bằng chứng ở đây là **cấp cap thật + kiểm ngược**, không phải e2e
//! `Frame.Map(device=true)`. Điều đó được báo cáo, không giấu.

#[cfg(feature = "ktest")]
use core::fmt::Write;

#[cfg(feature = "ktest")]
use vifast_core::spec::RIGHTS_ALL;
#[cfg(feature = "ktest")]
use vifast_core::{KError, Machine, ObjId, ObjType};
#[cfg(feature = "ktest")]
use vifast_plat_x86_64::boot;
#[cfg(feature = "ktest")]
use vifast_plat_x86_64::pci::{self, AccessKind};

#[cfg(feature = "ktest")]
use crate::Console;

// ---------------------------------------------------------------------------------------------
// Ô cap + cửa sổ PA — **trùng** `spec/abi.toml [boot_caps.self]` (check_abi.py canh)
// ---------------------------------------------------------------------------------------------

/// Ô cap `VSpace` của chính tác vụ (`BootCapLayout.self_vspace`).
#[cfg(feature = "ktest")]
pub const SELF_VSPACE: usize = 35;
/// Ô cap `Untyped` RAM độc lập (`BootCapLayout.ram_untyped`).
#[cfg(feature = "ktest")]
pub const RAM_UNTYPED_SLOT: usize = 36;
/// Ô cap `IrqControl` (`BootCapLayout.irq_ctrl`).
#[cfg(feature = "ktest")]
pub const IRQ_CTRL_SLOT: usize = 37;
/// Ô cap `Frame` 2 MiB ECAM (`BootCapLayout.pci_ecam`) — **rỗng** khi không có `MCFG`.
#[cfg(feature = "ktest")]
pub const PCI_ECAM_SLOT: usize = 38;
/// Ô cap `Untyped` Device phủ cửa sổ BAR firmware (`BootCapLayout.pci_mmio`).
#[cfg(feature = "ktest")]
pub const PCI_MMIO_SLOT: usize = 39;

/// Sentinel "vắng" của ô cap boot (`0xFFFF`) — in ra ở dòng bằng chứng cho ô 38 khi `-M pc`.
#[cfg(feature = "ktest")]
pub const BOOT_CAP_NONE: u16 = 0xFFFF;

/// Cỡ **leaf** ECAM: 2 MiB (`add_boot_frame(…, 21)`).
#[cfg(feature = "ktest")]
pub const ECAM_FRAME_BITS: u8 = 21;
/// Byte arena **thật** của `ram_untyped` — 16 KiB (`D2-275` Q5: `arena_bytes ≥ 16 KiB`).
pub const RAM_ARENA_BYTES: u32 = 16 * 1024;
/// Byte arena **thật** của `pci_mmio` — 4 KiB (Frame không tiêu byte arena).
pub const DEV_ARENA_BYTES: u32 = 4 * 1024;

/// Cửa sổ PA **nhãn** của `ram_untyped` — căn 2 MiB (`D2-275` Q5 #1) và **trên** cửa sổ Device
/// `0xFE00_0000 + 1 GiB = 0x1_3E00_0000` nên hai Untyped không cấp trùng nhãn PA.
pub const RAM_PA_BASE: u64 = 0x1_4000_0000;

/// PA **RAM thật** của arena `ram_untyped` — 32 MiB, **trong** identity map 1 GiB của ảnh
/// (`boot::MMIO_MAP_*`/PDPT[0]) và **trên** vùng ảnh + boot arena (arena boot đo được ở
/// ~2,7 MiB + 256 KiB).
///
/// Vì sao **không** lấy từ `BootArena`: arena ảnh chỉ có 64 frame; cấp thêm 5 frame cho 2
/// Untyped làm `tlb: map tlb1` hết frame (`OutOfFrames`, đo được ở lượt chạy đầu). Ở đây
/// **không** object nào được retype từ 2 Untyped (x64 chưa có `ArchVmOps` — xem đầu tệp), nên
/// vùng được **giữ chỗ tĩnh** và ghi rõ: khi port động cơ VM, arena phải chuyển sang bộ cấp phát
/// thật của ảnh.
#[cfg(feature = "ktest")]
pub const RAM_ARENA_PA: u64 = 0x0200_0000;
/// PA **RAM thật** của arena `pci_mmio` — ngay sau arena RAM (4 KiB).
#[cfg(feature = "ktest")]
pub const DEV_ARENA_PA: u64 = RAM_ARENA_PA + RAM_ARENA_BYTES as u64;

/// Gốc cửa sổ MMIO **32-bit** mà firmware cấp BAR (PCI hole) — Untyped Device phủ từ đây.
///
/// Số này **không** phải giả định về gốc ECAM (ECAM đọc từ `MCFG` lúc chạy); nó là gốc **cửa sổ
/// BAR** mà `pci.rs` kiểm bằng `boot::mmio_mapped` trước mọi lần đọc, và là vùng `0xFE00_0000..`
/// đo được của cả `-M q35` lẫn `-M pc` (BAR firmware 12 MiB: `0xFE00_0000..0xFEBD_1000`).
pub const PCI_MMIO_PA_BASE: u64 = 0xFE00_0000;

/// Cỡ **cửa sổ BAR firmware** cần phủ — 12 MiB (`0xFE00_0000..0xFEBD_1000` đo được), làm tròn
/// lên 12 MiB; Untyped phủ 1 GiB nên luôn đủ, đây là số **kiểm** trong bằng chứng.
pub const FW_BAR_SPAN_BYTES: u64 = 12 << 20;

// Bất biến **lúc biên dịch** — cửa sổ nhãn PA không chồng nhau (1 GiB mỗi Untyped) và căn 2 MiB.
const _: () = assert!((RAM_ARENA_BYTES as usize).is_multiple_of(0x1000));
const _: () = assert!((DEV_ARENA_BYTES as usize).is_multiple_of(0x1000));
const _: () = assert!(RAM_PA_BASE.is_multiple_of(2 << 20));
const _: () = assert!(RAM_PA_BASE >= PCI_MMIO_PA_BASE + (1u64 << 30));
const _: () = assert!(PCI_MMIO_PA_BASE.is_multiple_of(2 << 20));
const _: () = assert!(FW_BAR_SPAN_BYTES <= (1u64 << 30));

// ---------------------------------------------------------------------------------------------
// Số đo **đọc lại** từ `Machine`
// ---------------------------------------------------------------------------------------------

/// Ảnh chụp 5 ô cap + đường truy cập PCI mà ảnh **thật sự** dùng.
///
/// **KT-680** — chỉ ảnh `ktest` mới *xây* bằng chứng này (`build`/`measure`); ảnh sản phẩm
/// không cấp cap PCI (D2-08). Struct được `#[cfg]` hoá cùng các hàm xây của nó thay vì
/// `#[allow(dead_code)]`.
#[cfg(feature = "ktest")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CapsEvidence {
    /// Đường truy cập PCI (`"ecam"` / `"legacy"`) — đo bằng `pci::access_runtime`.
    pub access: AccessKind,
    /// `true` ⇔ ACPI có `MCFG` **và** vùng ECAM nằm trong cửa sổ MMIO đã map.
    pub mcfg: bool,
    /// Gốc ECAM đo được (0 khi không có `MCFG`).
    pub ecam_base: u64,
    /// PA của `Frame` ECAM ở ô 38 (`0` khi ô rỗng).
    pub ecam_pa: u64,
    /// `size_bits` của Frame ECAM (phải `21`).
    pub ecam_bits: u8,
    /// PA bảng gốc `CR3` (PML4) của `VSpace` ở ô 35.
    pub vs_pa: u64,
    /// Byte arena `ram_untyped` (đọc lại bằng `untyped_stats`).
    pub ram_bytes: u32,
    /// Cửa sổ PA nhãn của `pci_mmio` (`frame_budget().base`) — phải `PCI_MMIO_PA_BASE`.
    pub mmio_pa: u64,
    /// Byte arena `pci_mmio`.
    pub dev_bytes: u32,
    /// Số ô đúng loại trong `35..=39` (không tính ô 38 khi không có `MCFG`).
    pub caps_ok: usize,
}

#[cfg(feature = "ktest")]
impl CapsEvidence {
    /// `true` ⇔ hợp đồng **theo đúng đường truy cập**:
    ///
    /// - có `MCFG`: đủ 5 cap, `Frame` ECAM đúng gốc MCFG + `size_bits=21`;
    /// - không `MCFG` (`-M pc`): đủ 4 cap kia, ô 38 **rỗng** (fail-closed) — không có Frame giả.
    ///
    /// Kèm các số đo arena/cửa sổ PA/PA VSpace phải khớp nguồn cấp.
    #[cfg(feature = "ktest")]
    pub fn ok(&self) -> bool {
        let ecam_ok = if self.mcfg {
            self.caps_ok == 5
                && self.ecam_pa == self.ecam_base
                && self.ecam_bits == ECAM_FRAME_BITS
                && self.ecam_base != 0
        } else {
            self.caps_ok == 4 && self.ecam_pa == 0 && self.ecam_base == 0
        };
        ecam_ok
            && self.vs_pa != 0
            && self.vs_pa.is_multiple_of(0x1000)
            && self.ram_bytes == RAM_ARENA_BYTES
            && self.dev_bytes == DEV_ARENA_BYTES
            && self.mmio_pa == PCI_MMIO_PA_BASE
    }
}

/// Cấp **năm** cap hạ tầng vào cspace `root` (ô `35..39`) + kiểm ngược.
///
/// Hai arena là PA **RAM thật** cố định ([`RAM_ARENA_PA`]/[`DEV_ARENA_PA`] — giữ chỗ tĩnh trong
/// identity map, không tiêu frame của `BootArena`); `vspace_root_pa`/`asid` = gốc PML4 + nhãn
/// ASID của `VSpace` shell (do `shellpath` đo).
///
/// Ô 38 chỉ được cấp khi `pci::access_runtime()` trả `Ecam` **và** cửa sổ ECAM nằm trong vùng
/// MMIO đã map — ngược lại ô **rỗng** (fail-closed, ca `-M pc`).
#[cfg(feature = "ktest")]
pub fn build(
    m: &mut Machine,
    root: ObjId,
    vspace_root_pa: u64,
    asid: u16,
) -> Result<CapsEvidence, KError> {
    let access = pci::access_runtime();
    let mcfg = access.kind() == AccessKind::Ecam && access.ecam_base() != 0;
    let ecam_base = if mcfg { access.ecam_base() } else { 0 };

    // ---- 1) Ô 35: cap VSpace của chính tác vụ.
    let vs = m.add_boot_vspace(vspace_root_pa, asid)?;
    m.put_cap(root, SELF_VSPACE, vs)?;

    // ---- 2) Ô 36: Untyped RAM riêng (KHÔNG cấp `U2` của kernel — `D2-274` Q2 bác PA b).
    let ram = m.add_vm_untyped(RAM_ARENA_PA, RAM_ARENA_BYTES, RAM_PA_BASE)?;
    m.put_cap(root, RAM_UNTYPED_SLOT, ram)?;

    // ---- 3) Ô 37: IrqControl dựng thẳng (`D2-269` Q2).
    let irq_obj = m.add_kernel_object(ObjType::IrqControl);
    let irq = m.root_cap(irq_obj);
    m.put_cap(root, IRQ_CTRL_SLOT, irq)?;

    // ---- 4) Ô 38: Frame ECAM 2 MiB — **chỉ** khi MCFG cho gốc đã map; ngược lại để rỗng.
    if mcfg && boot::mmio_mapped(ecam_base, 1 << ECAM_FRAME_BITS) {
        let ecam = m.add_boot_frame(ecam_base, ECAM_FRAME_BITS)?;
        m.put_cap(root, PCI_ECAM_SLOT, ecam)?;
    }

    // ---- 5) Ô 39: Untyped Device phủ cửa sổ BAR firmware (`0xFE00_0000..`, 12 MiB).
    let dev = m.add_vm_untyped(DEV_ARENA_PA, DEV_ARENA_BYTES, PCI_MMIO_PA_BASE)?;
    m.put_cap(root, PCI_MMIO_SLOT, dev)?;

    // ---- 6) Kiểm ngược — đọc lại từng ô, đối chiếu loại/quyền/PA/cỡ.
    let mut ev = measure(m, root)?;
    ev.access = access.kind();
    ev.mcfg = mcfg;
    ev.ecam_base = ecam_base;
    Ok(ev)
}

/// Đọc lại 5 ô `35..39` của `root` — **không** cấp gì; ô 38 rỗng là **hợp lệ** (ca `-M pc`).
#[cfg(feature = "ktest")]
pub fn measure(m: &Machine, root: ObjId) -> Result<CapsEvidence, KError> {
    let mut ok = 0usize;
    let mut ev = CapsEvidence {
        access: AccessKind::Legacy,
        mcfg: false,
        ecam_base: 0,
        ecam_pa: 0,
        ecam_bits: 0,
        vs_pa: 0,
        ram_bytes: 0,
        mmio_pa: 0,
        dev_bytes: 0,
        caps_ok: 0,
    };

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

    // Ô 38 **có thể rỗng** (ca `-M pc` — fail-closed). Rỗng = không tính vào `caps_ok`.
    if let Ok(ecam) = m.cap_at(root, PCI_ECAM_SLOT) {
        let ecam_info = m.cap_info(ecam)?;
        if ecam_info.alive && ecam_info.ty == ObjType::Frame && ecam_info.rights == RIGHTS_ALL {
            ev.ecam_pa = m.frame_pa(ecam)?;
            ev.ecam_bits = m.frame_size_bits(ecam)?;
            ok += 1;
        }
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

/// In **một** dòng bằng chứng `# pci: caps …` (runner `run-x86_64.sh` đòi).
///
/// Ô 38 vắng in `ecam_pa=0xffff` (sentinel `BOOT_CAP_NONE` của `spec/abi.toml`) — **không** in
/// `0x0` để log không lẫn với "cap có PA 0".
#[cfg(feature = "ktest")]
pub fn announce(console: &mut Console, ev: &CapsEvidence) {
    let ecam = if ev.ecam_pa == 0 {
        u64::from(BOOT_CAP_NONE)
    } else {
        ev.ecam_pa
    };
    let _ = writeln!(
        console,
        "# pci: caps self_vspace={SELF_VSPACE} ram_untyped={RAM_UNTYPED_SLOT} irq_ctrl={IRQ_CTRL_SLOT} ecam={PCI_ECAM_SLOT} mmio={PCI_MMIO_SLOT} access={} mcfg={} ecam_pa=0x{:x} ecam_bits={} vs_pa=0x{:x} ram_pa=0x{:x} ram_bytes={} mmio_pa=0x{:x} fw_bar_bytes=0x{:x} dev_bytes={} caps_ok={} ok={}",
        ev.access.name(),
        u8::from(ev.mcfg),
        ecam,
        ev.ecam_bits,
        ev.vs_pa,
        RAM_PA_BASE,
        ev.ram_bytes,
        ev.mmio_pa,
        FW_BAR_SPAN_BYTES,
        ev.dev_bytes,
        ev.caps_ok,
        u8::from(ev.ok()),
    );
}

/// Ca âm **của chính rig**: số ô trong `35..39` còn **rỗng** trước khi `build` (phải `5`).
#[cfg(feature = "ktest")]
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
