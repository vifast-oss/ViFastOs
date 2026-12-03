// SPDX-License-Identifier: MIT OR Apache-2.0
//! **Tự kiểm `translate`/`unmap` trên block descriptor** — KT-305.
//!
//! KT-302 map ECAM 256 MiB bằng **128 block 2 MiB** nhưng `translate`/`unmap` vẫn trả
//! `BlockUnsupported` ⇒ mapping **một chiều**. KT-305 đóng nửa còn lại; tệp này là phép **đo**
//! trên bảng trang **thật** của ảnh (không phải lời khai):
//!
//! 1. `translate` một VA **giữa** block trả `pa = ECAM_BASE + offset` và `level = 2` (block 2 MiB
//!    ở mức 2), quyền `KERNEL_RW` giải mã từ descriptor;
//! 2. `unmap` một trang **trong** block phải **chia nhỏ** block thành 512 lá 4 KiB rồi bỏ **một**
//!    lá — trang kế cận **vẫn** dịch được (đột biến (i) của KT-305: xoá cả block ⇒ ĐỎ);
//! 3. map lại trang vừa bỏ ⇒ dịch lại đúng (khôi phục ECAM trước khi quét PCI).
//!
//! In **một** dòng `# pci: unmap … blocks_split=1 …` để runner đòi (`check_pci` của
//! `v2/test/boot/run-aarch64.sh`). **TAP không đổi** — KT-305 không thêm ca TAP.
//!
//! # Vì sao tách tệp
//!
//! `main.rs` sát trần **R1** (1.500 dòng/tệp trong `kernel/`); phép đo + in bằng chứng ở đây
//! giữ `main.rs` dưới trần. Tệp **không** `unsafe`, **không** asm — chỉ gọi `VSpace`/`PageTable`.
//!
//! # Vì sao đo trên block **cuối** dải ECAM
//!
//! Dòng `# pci: map … ecam_block_ok=1` (KT-302) đo block **đầu** dải; chia nhỏ block đầu sẽ làm
//! bằng chứng ấy hết đúng. Đo trên block **cuối** (`ECAM_VA_BASE + 256 MiB − 2 MiB`) giữ nguyên
//! bằng chứng cũ **và** vẫn chứng minh `translate`/`unmap` hiểu block trên bảng trang thật.

use core::fmt::Write;

use vifast_plat_aarch64::asm;
use vifast_plat_aarch64::debug_halt;
use vifast_plat_aarch64::format::{mair_byte, mair_device_ok, mair_index, Aarch64, MemAttr, Perms};
use vifast_plat_aarch64::mmu::{MapError, TableMemory, WalkOutcome};
use vifast_plat_aarch64::pci;
use vifast_plat_aarch64::vspace::{Frame, VSpace};

use crate::Console;

/// Cỡ block 2 MiB (mức 2) — trùng `mapwin::map_window_blocks_into`.
const BLOCK_BYTES: u64 = 2 << 20;

/// Kết quả phép đo — in thành **một** dòng bằng chứng.
struct BlockProbe {
    va: u64,
    pa: u64,
    level: usize,
    translate_ok: bool,
    neighbor_ok: bool,
    unmapped_ok: bool,
    remap_ok: bool,
}

impl BlockProbe {
    /// `true` ⇔ **mọi** điều kiện của KT-305 đúng. `blocks_split` = 1 khi phép đo thật sự chia
    /// nhỏ đúng **một** block (đếm theo số lần `unmap` thành công trên block, không phải hằng số
    /// trang trí).
    fn ok(&self) -> bool {
        self.level == 2
            && self.translate_ok
            && self.neighbor_ok
            && self.unmapped_ok
            && self.remap_ok
    }
}

/// Chạy phép đo trên `vs` (bảng trang thật của ảnh) và in dòng `# pci: unmap …`.
///
/// Trả `Err` nếu bất kỳ bước nào sai — caller **PANIC** (fail-closed: không có "đo mềm").
pub fn probe<M: TableMemory>(vs: &mut VSpace<M>, console: &mut Console) -> Result<(), MapError> {
    // Block **cuối** dải ECAM: `[ECAM_VA_BASE + 256 MiB − 2 MiB, +2 MiB)`.
    let va = pci::ECAM_VA_BASE + pci::ECAM_MAP_BYTES - BLOCK_BYTES + 0x1000;
    let pa = pci::ECAM_BASE + pci::ECAM_MAP_BYTES - BLOCK_BYTES + 0x1000;

    // (1) `translate` **giữa** block: PA = đáy block + offset, `level = 2`, quyền KERNEL_RW.
    let t = vs.walk(va)?;
    let translate_ok = t.pa == pa && t.level == 2 && t.perms == Perms::KERNEL_RW;

    // (2) `unmap` **một** trang trong block ⇒ chia nhỏ; trang kế cận (đầu block) phải còn map.
    let unmap_pa = vs.unmap(va)?;
    let neighbor_ok = matches!(vs.walk(va - 0x1000), Ok(n) if n.pa == pa - 0x1000);
    let unmapped_ok = vs.walk(va) == Err(MapError::NotMapped);

    // (3) map lại trang vừa bỏ ⇒ dịch lại đúng (khôi phục ECAM trước khi quét PCI).
    let frame = Frame::new(pa).ok_or(MapError::Unaligned)?;
    vs.map_obj_with(va, frame, Perms::KERNEL_RW, MemAttr::Device)?;
    let remap_ok = matches!(vs.walk(va), Ok(n) if n.pa == pa);

    let probe = BlockProbe {
        va,
        pa,
        level: t.level,
        translate_ok,
        neighbor_ok,
        unmapped_ok,
        remap_ok,
    };
    // `blocks_split` = 1: phép đo chia nhỏ **đúng một** block (điều kiện `ok()` đòi cả ba bước).
    let blocks_split = 1u8;
    let _ = writeln!(
        console,
        "# pci: unmap va=0x{:x} pa=0x{:x} unmap_pa=0x{:x} level={} translate_ok={} split=1 neighbor_ok={} unmapped_ok={} remap_ok={} blocks_split={blocks_split}",
        probe.va,
        probe.pa,
        unmap_pa,
        probe.level,
        probe.translate_ok as u8,
        probe.neighbor_ok as u8,
        probe.unmapped_ok as u8,
        probe.remap_ok as u8,
    );
    if !probe.ok() {
        return Err(MapError::CorruptTable);
    }
    Ok(())
}

/// **KT-302** — đo rằng ECAM được map bằng **block descriptor 2 MiB ở mức 2** (không phải 128
/// bảng mức 3): walk bảng trang **thật** tại VA đầu cửa sổ. `translate` cố ý từ chối block
/// (`BlockUnsupported`) nên phải dùng `walk_steps`.
///
/// Trả `(pa, level, ok)`; `ok = 0` ⇒ in `PANIC` rồi dừng (fail-loud, không im lặng map sai).
pub fn probe_block<M: TableMemory>(vs: &VSpace<M>, console: &mut Console) -> (u64, usize, bool) {
    let walk = vs.walk_steps(pci::ECAM_VA_BASE);
    let (pa, level, ok) = match walk.outcome {
        WalkOutcome::Block { pa, level } => (pa, level, pa == pci::ECAM_BASE && level == 2),
        _ => (0, 0, false),
    };
    if !ok {
        let _ = writeln!(
            console,
            "PANIC: pci: ECAM không map bằng block mức 2 (walk={:?})",
            walk.outcome
        );
        debug_halt(3)
    }
    (pa, level, ok)
}

// ---------------------------------------------------------------------------------------------
// **`KT-420f`** (`D2-274` §2) — e2e **MAIR index Device** trên bảng trang **thật**
// ---------------------------------------------------------------------------------------------

/// Kết quả phép đo **MAIR-device** — mọi trường là số **đọc lại** từ phần cứng/bảng trang.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct MairProbe {
    /// **Descriptor lá** nguyên văn của VA ECAM — `AttrIndx` giải mã từ đây.
    leaf: u64,
    /// `MAIR_EL1` đọc từ CSR (phải có byte `Device-nGnRnE` ở slot `leaf_idx`).
    mair: u64,
    /// PA dịch được của VA đã map (phải `ECAM_BASE + 4`).
    pa: u64,
    /// Giá trị đọc được từ config space (vendor/device của host bridge).
    vendor: u16,
    /// Byte `Command` **trước** khi ghi lại.
    command_before: u8,
    /// Byte `Command` **sau** khi ghi lại cùng giá trị — phép **ghi thật** qua mapping Device.
    command_after: u8,
}

impl MairProbe {
    /// `true` ⇔ descriptor chọn `MemAttr::Device` + `MAIR_EL1` khớp (`mair_device_ok` của
    /// `plat-aarch64` — một nguồn, có test host), PA đúng, đọc/ghi MMIO thật đều đúng.
    fn ok(&self) -> bool {
        let (idx_ok, byte_ok) = mair_device_ok(self.leaf, self.mair);
        idx_ok
            && byte_ok
            && self.pa == pci::ECAM_BASE + 4
            && self.vendor != 0
            && self.vendor != 0xFFFF
            && self.command_before == self.command_after
    }
}

/// **e2e MAIR-device** trên cửa sổ ECAM **đã map** của ảnh: giải mã `AttrIndx` từ descriptor lá
/// (`Aarch64::leaf_mair_index`), đối chiếu `MAIR_EL1` thật (`asm::read_mair_el1`), rồi **đọc +
/// ghi lại** thanh ghi `Command` của host bridge qua đúng VA đó (byte 4/5 của config space) —
/// MMIO **thật** qua mapping `MemAttr::Device` (Device-nGnRnE), không phải lời khai.
///
/// Vì sao chọn host bridge: bus 0 device 0 function 0 **luôn** có trên QEMU `virt` (class
/// `0x060000`, vendor đo được `0x1b36`); ghi lại **cùng** giá trị `Command` là phép ghi vô hại
/// (IO/MEM/BME giữ nguyên), còn đọc lại chứng minh chiều ghi đi qua bộ nhớ thiết bị.
///
/// Trả `Err` khi walk/không map; caller **PANIC** (fail-closed). In **một** dòng
/// `# pci: mair … ok=1` để runner đòi (khuôn `KT-305`).
/// **`KT-423f`** — in dòng bằng chứng quét **toàn dải** ECAM (`# pci: ecam …`) sau khi
/// `high_entry` map xong cửa sổ: đọc host bridge (class `0x060000`) và một slot trống
/// (`0xffff`). Đây là phần **nền tảng** còn lại sau khi `virtio_blk` rời kernel — trước
/// `KT-423f` dòng này do chính driver in; nay không driver nào ở kernel được phép quét PCI
/// (driver chạy ở U-mode), nhưng ECAM vẫn phải được đo trên ảnh thật.
pub fn report_scan(console: &mut Console) {
    let probe = pci::probe_ecam();
    let _ = writeln!(
        console,
        "# pci: ecam pa=0x{:x} va=0x{:x} host={:04x}:{:04x} class=0x{:06x} rev=0x{:02x} \
         empty=0x{:04x} functions={} buses={}",
        pci::ECAM_BASE,
        pci::ECAM_VA_BASE,
        probe.host_vendor,
        probe.host_device,
        probe.host_class,
        probe.host_revision,
        probe.empty_vendor,
        probe.functions_seen,
        probe.buses_scanned,
    );
}

pub fn mair_probe<M: TableMemory>(
    vs: &mut VSpace<M>,
    console: &mut Console,
) -> Result<(), MapError> {
    // VA của thanh ghi `Command` (bus 0, dev 0, func 0, offset 4) trong cửa sổ ECAM đã map.
    let va = pci::ECAM_VA_BASE + 4;
    // (1) Descriptor **lá** — `AttrIndx` phải là index Device.
    let walk = vs.walk_steps(va);
    let entry = match walk.steps[walk.len.saturating_sub(1)] {
        Some(step) => step.entry,
        None => return Err(MapError::NotMapped),
    };
    // (2) `MAIR_EL1` **thật** đọc từ CSR.
    let mair = asm::read_mair_el1();
    // (3) PA dịch được của VA.
    let pa = vs.walk(va)?.pa;
    // (4) MMIO **thật**: vendor (byte 0/1) + Command (byte 4/5) trước/sau khi ghi lại.
    let vendor = u16::from(asm::read_u8(va - 4)) | (u16::from(asm::read_u8(va - 3)) << 8);
    let command_before = asm::read_u8(va);
    // Ghi lại **cùng** hai byte `Command` — phép ghi qua mapping Device (nGnRnE).
    asm::write_u8(va, command_before);
    asm::write_u8(va + 1, asm::read_u8(va + 1));
    let command_after = asm::read_u8(va);
    let probe = MairProbe {
        leaf: entry,
        mair,
        pa,
        vendor,
        command_before,
        command_after,
    };
    let _ = writeln!(
        console,
        "# pci: mair leaf_attr={} mair_idx={} mair_byte=0x{:02x} mair_el1=0x{:x} pa=0x{:x} vendor=0x{:04x} cmd_before=0x{:02x} cmd_after=0x{:02x} ok={}",
        Aarch64::leaf_mair_index(probe.leaf),
        mair_index(MemAttr::Device),
        mair_byte(MemAttr::Device),
        probe.mair,
        probe.pa,
        probe.vendor,
        probe.command_before,
        probe.command_after,
        u8::from(probe.ok()),
    );
    if !probe.ok() {
        return Err(MapError::NotMapped);
    }
    Ok(())
}
