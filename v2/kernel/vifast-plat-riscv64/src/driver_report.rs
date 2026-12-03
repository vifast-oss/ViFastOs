// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-423i` — cầu nối TẠM THỜI** `pci_wire::PciReport` → báo cáo của driver còn ở
//! `vifast-virtio` (`vendor`).
//!
//! # Vì sao có tệp này
//!
//! `KT-423i` dời wire PCI sang [`vifast_plat_common::pci_wire`], nhưng ba driver **hardware**
//! (`virtio_blk`/`virtio_gpu`/`virtio_input`) vẫn còn trong `vifast-virtio` cho tới `KT-423f`
//! (chúng sẽ bị xoá cùng các caller lúc cutover `gpusrv`/`inputsrv`). API `init`/`from_report`
//! của các driver đó nhận `&vifast-virtio::pcibus::PciReport` — **kiểu khác** với
//! [`vifast_plat_common::pci_wire::PciReport`] dù cùng trường.
//!
//! Tệp này chuyển **từng trường** (không `unsafe`, không `transmute`) để kernel chạy được tới
//! cutover đó. `KT-423f` xoá tệp này cùng 8 mục driver trong `plat-*/src/virtio_*.rs`; khi ấy
//! kernel chỉ còn `pci_wire` và không còn `vifast-virtio` trong `Cargo.toml`.
//!
//! **Không** thêm logic: mọi quyết định (gán BAR, capability, `command`) đã nằm ở `pci_wire`;
//! tệp này chỉ chép giá trị sang kiểu của driver.

use vifast_plat_common::pci_wire as wire;
use vifast_virtio as vendor;

/// Chuyển một capability sang kiểu của driver.
fn cap(cap: &wire::VirtioCap) -> vendor::pci::VirtioCap {
    vendor::pci::VirtioCap {
        cap_type: match cap.cap_type {
            wire::CapType::Common => vendor::pci::CapType::Common,
            wire::CapType::Notify => vendor::pci::CapType::Notify,
            wire::CapType::Isr => vendor::pci::CapType::Isr,
            wire::CapType::Device => vendor::pci::CapType::Device,
            wire::CapType::PciCfg => vendor::pci::CapType::PciCfg,
        },
        bar: cap.bar,
        offset: cap.offset,
        length: cap.length,
    }
}

/// Chuyển bốn capability + `notify_off_multiplier`.
fn caps(caps: &wire::VirtioCaps) -> vendor::pci::VirtioCaps {
    vendor::pci::VirtioCaps {
        common: cap(&caps.common),
        notify: cap(&caps.notify),
        isr: cap(&caps.isr),
        device: cap(&caps.device),
        notify_off_multiplier: caps.notify_off_multiplier,
        bar: caps.bar,
    }
}

/// Chuyển toàn bộ báo cáo PCI mà driver cần (trường nào cũng là dữ liệu đo, không hằng).
pub fn report(report: &wire::PciReport) -> vendor::pcibus::PciReport {
    vendor::pcibus::PciReport {
        access: report.access,
        ecam_base: report.ecam_base,
        functions_seen: report.functions_seen,
        bus: report.bus,
        dev: report.dev,
        func: report.func,
        vendor: report.vendor,
        device: report.device,
        class: report.class,
        revision: report.revision,
        subclass: report.subclass,
        prog_if: report.prog_if,
        header_type: report.header_type,
        bar_index: report.bar_index,
        bar_kind: match report.bar_kind {
            wire::BarKind::Io => vendor::pci::BarKind::Io,
            wire::BarKind::Memory32 => vendor::pci::BarKind::Memory32,
            wire::BarKind::Memory64 => vendor::pci::BarKind::Memory64,
        },
        bar_size: report.bar_size,
        bar_base: report.bar_base,
        bar_assigned: report.bar_assigned,
        bar_readback: report.bar_readback,
        command: report.command,
        caps: caps(&report.caps),
        ecam_addr: report.ecam_addr,
        ecam_pa: report.ecam_pa,
        ecam_va: report.ecam_va,
        other_bars: report.other_bars,
        reserved_ranges: report.reserved_ranges,
        overlap_checked: report.overlap_checked,
        cap_ranges_ok: report.cap_ranges_ok,
    }
}
