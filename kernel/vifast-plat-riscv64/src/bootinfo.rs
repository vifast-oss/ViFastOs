// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-402** (D2-259) — đọc **DTB thật** ở địa chỉ vật lý QEMU/OpenSBI truyền (`a1`) và parse
//! thành [`BootInfo`] dùng chung.
//!
//! Phần **thuần** (đi cây FDT, kiểm biên, lỗi có tên) nằm ở
//! [`vifast_plat_common::bootinfo`]; tệp này chỉ là lớp **chạm bộ nhớ**: đọc 40 byte header ở
//! `dtb_pa`, kiểm magic/trần `totalsize` **trước khi** tạo slice, rồi gọi parser chung. Không có
//! bản sao thứ hai của logic FDT ở đây.
//!
//! # Nơi gọi
//!
//! Phải gọi **trước** `mmu::init()` (lúc đó paging tắt nên `dtb_pa` là PA đọc trực tiếp). Nếu
//! MMU đã bật, dùng `physmap` (`PHYSMAP_BASE + PA`) — cùng quy ước với [`crate::smp::dtb_magic_ok`].

use core::sync::atomic::{AtomicU32, Ordering};

use vifast_plat_common::bootinfo::{
    parse_fdt_pci, BootArch, BootInfo, BootInfoError, FDT_MAGIC, MAX_FDT_BYTES,
};

/// **KT-412** (`D2-259` mục 6) — số hart **thật** đọc từ bảng boot (`BootInfo::n_harts`), ghi
/// bởi [`detect`] khi parse **thành công**.
///
/// Vì sao cần static: `core_bridge::init` dựng `Machine` **sau** `detect` nhưng không nhận
/// `BootInfo` (chữ ký `init(base, bytes)` đã có từ KT-61 và được 6 ảnh gọi). Trước KT-412 nó
/// dùng `smp::hart_count()` — nguồn **khác** (probe SBI HSM), không phải bảng boot. Nay
/// `set_harts(n)` lấy `n` từ **bảng thật** khi có, và chỉ rơi về `smp::hart_count()` khi ảnh
/// chưa parse DTB (ảnh kiểm gọi core sớm hơn `report_bootinfo`).
static BOOT_HARTS: AtomicU32 = AtomicU32::new(0);

/// Số hart **thật** của lần boot này (`None` ⇔ [`detect`] chưa chạy hoặc DTB hỏng).
pub fn boot_harts() -> Option<usize> {
    match BOOT_HARTS.load(Ordering::Acquire) {
        0 => None,
        n => Some(n as usize),
    }
}

/// Đọc DTB ở `dtb_pa` và trả [`BootInfo`] cho `riscv64`.
///
/// Lỗi **có tên** khi: con trỏ 0/lệch căn, magic sai, `totalsize` vượt trần/ngoài dữ liệu, hoặc
/// bất kỳ lỗi cấu trúc nào từ parser chung (thiếu `/memory`, PLIC, UART, ECAM…).
pub fn detect(dtb_pa: u64) -> Result<BootInfo, BootInfoError> {
    let pa = translate_pa(dtb_pa)?;
    let mut header = [0u8; 40];
    // SAFETY: `pa` trỏ tới DTB do OpenSBI/QEMU truyền trong `a1`; đọc 40 byte header (đúng cỡ
    // `struct fdt_header`) từ RAM vật lý. Không ghi, không giữ con trỏ sau khi trả.
    unsafe {
        core::ptr::copy_nonoverlapping(pa as *const u8, header.as_mut_ptr(), header.len());
    }
    let magic = u32::from_be_bytes([header[0], header[1], header[2], header[3]]);
    if magic != FDT_MAGIC {
        return Err(BootInfoError::BadMagic {
            what: "dtb",
            got: magic,
        });
    }
    let totalsize = u32::from_be_bytes([header[4], header[5], header[6], header[7]]) as usize;
    if totalsize < header.len() || totalsize > MAX_FDT_BYTES {
        return Err(BootInfoError::Truncated {
            needed: totalsize,
            have: MAX_FDT_BYTES,
        });
    }
    // SAFETY: DTB nằm trong RAM vật lý QEMU; `totalsize` đã kiểm `>= 40` và `<= MAX_FDT_BYTES`
    // (trần 1 MiB) nên slice nằm trong vùng DTB hợp lệ. Parser chung kiểm tiếp mọi offset.
    let bytes = unsafe { core::slice::from_raw_parts(pa as *const u8, totalsize) };
    // **`KT-476c`** — lấy thêm `ranges` của node PCI (MMIO32/MMIO64 thật); `ranges` thiếu/hỏng
    // **không** làm hỏng `BootInfo` — nó chỉ làm cửa sổ PCI rơi về hằng dự phòng có cảnh báo.
    let (info, pci) = parse_fdt_pci(bytes, BootArch::Riscv64)?;
    // **KT-412** — ghi số hart **thật** để `core_bridge::init` gọi `Machine::set_harts(n)`.
    BOOT_HARTS.store(u32::from(info.n_harts), Ordering::Release);
    // **`KT-475`** — đây là điểm **duy nhất** biến `BootInfo` thành cấu hình chạy: RAM base/size,
    // UART, PLIC, ECAM. `mmu::init` (ngay sau lời gọi này) và mọi driver đọc `platcfg`, nên hằng
    // số QEMU chỉ còn là **dự phòng có cảnh báo**.
    let _ = crate::platcfg::set_from_bootinfo(&info);
    // **`KT-476c`** — cửa sổ PCIe từ `ranges`; phải đặt **trước** `mmu::init` (leaf BAR PCIe và
    // chính sách gán BAR đọc `platcfg::pci_mmio_base`).
    crate::platcfg::set_pci_ranges(&pci);
    Ok(info)
}

/// PA/VA của DTB theo trạng thái MMU: chưa bật ⇒ PA đọc trực tiếp; đã bật ⇒ qua physmap.
fn translate_pa(dtb_pa: u64) -> Result<u64, BootInfoError> {
    if dtb_pa == 0 {
        return Err(BootInfoError::NullPointer);
    }
    if !dtb_pa.is_multiple_of(8) {
        return Err(BootInfoError::BadOffset { what: "dtb-pa" });
    }
    if crate::mmu::mmu_enabled() {
        crate::mmu::physmap_alias(dtb_pa).ok_or(BootInfoError::BadOffset {
            what: "dtb-physmap",
        })
    } else {
        Ok(dtb_pa)
    }
}

/// In `# bootinfo:` từ kết quả [`detect`] (hoặc dòng `fail-closed` **có tên** khi bảng hỏng).
///
/// **`KT-475`** — thêm **một** dòng compact theo nguồn chạy:
///
/// ```text
/// # bootinfo: source=dtb ram=0x80000000 size=0x8000000 uart=0x10000000 plic=0xc000000 pci=0x30000000
/// # bootinfo: pci_mmio32=0x40000000 pci_mmio64=0x400000000 source=dtb size32=0x40000000 size64=0x400000000
/// ```
///
/// cùng các dòng `# bootinfo: fallback node=… value=0x… source=const` cho **từng** node DTB thiếu
/// (giá trị đang dùng là hằng dự phòng — fail-closed, không đoán; xem [`crate::platcfg`]).
///
/// **`KT-476c`** — dòng `pci_mmio32=… pci_mmio64=…` in cửa sổ PCIe đọc từ `ranges` của node PCI
/// (`source=dtb`); khi `ranges` thiếu/hỏng, cửa sổ tương ứng dùng hằng dự phòng ⇒ `source=const`
/// cộng thêm dòng `pci-ranges status=…` **có lý do** và dòng `fallback node=pci-ranges`.
///
/// Trả `true` ⇔ `BootInfo` hợp lệ. Trả `false` ⇒ **caller phải halt** (fail-closed, D2-259):
/// không có giá trị mặc định nào được dùng thay bảng hỏng.
pub fn write_log<W: core::fmt::Write>(info: &Result<BootInfo, BootInfoError>, w: &mut W) -> bool {
    let Ok(info) = info else {
        let e = info_err(info);
        let _ = core::fmt::Write::write_fmt(w, format_args!("# bootinfo: fail-closed err={e}\n"));
        return false;
    };
    if info.write_log(w).is_err() {
        return false;
    }
    let cfg = crate::platcfg::source_name();
    let _ = core::fmt::Write::write_fmt(
        w,
        format_args!(
            "# bootinfo: source={} ram=0x{:x} size=0x{:x} uart=0x{:x} plic=0x{:x} pci=0x{:x}\n",
            cfg,
            crate::platcfg::ram_base(),
            crate::platcfg::ram_bytes(),
            crate::platcfg::uart_base(),
            crate::platcfg::plic_base(),
            crate::platcfg::ecam_base(),
        ),
    );
    // **`KT-476c`** — cửa sổ PCIe từ `ranges` (dòng riêng: nguồn của nó có thể khác dòng compact).
    let _ = core::fmt::Write::write_fmt(
        w,
        format_args!(
            "# bootinfo: pci_mmio32=0x{:x} pci_mmio64=0x{:x} source={} size32=0x{:x} size64=0x{:x}\n",
            crate::platcfg::pci_mmio_base(),
            crate::platcfg::pci_mmio64_base(),
            crate::platcfg::pci_source_name(),
            crate::platcfg::pci_mmio_bytes(),
            crate::platcfg::pci_mmio64_bytes(),
        ),
    );
    if crate::platcfg::pci_source_name() != "dtb" {
        let reason = crate::platcfg::pci_reason_name();
        let _ = core::fmt::Write::write_fmt(
            w,
            format_args!(
                "# bootinfo: pci-ranges status={} reason={} mmio32={} mmio64={}\n",
                crate::platcfg::pci_status_name(),
                if reason.is_empty() { "none" } else { reason },
                if crate::platcfg::pci_mmio32_from_dtb() {
                    "dtb"
                } else {
                    "const"
                },
                if crate::platcfg::pci_mmio64_from_dtb() {
                    "dtb"
                } else {
                    "const"
                },
            ),
        );
    }
    let mask = crate::platcfg::fallback_mask();
    for node in crate::platcfg::fallback_nodes(mask) {
        if node.is_empty() {
            continue;
        }
        let value = match node {
            "memory" => crate::platcfg::ram_base(),
            "uart" => crate::platcfg::uart_base(),
            "plic" => crate::platcfg::plic_base(),
            "pcie-ecam" => crate::platcfg::ecam_base(),
            _ => crate::platcfg::pci_mmio_base(),
        };
        let _ = core::fmt::Write::write_fmt(
            w,
            format_args!("# bootinfo: fallback node={node} value=0x{value:x} source=const\n"),
        );
    }
    true
}

/// Lỗi của một `Result` đã chắc chắn `Err` — tách ra để không `unwrap` (không `panic`).
fn info_err(r: &Result<BootInfo, BootInfoError>) -> BootInfoError {
    match r {
        Ok(_) => BootInfoError::BadStructure { what: "bootinfo" },
        Err(e) => *e,
    }
}
