// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-476c`** — parse thuộc tính **`ranges`** của node PCI trong FDT/DTB thành cửa sổ MMIO32/
//! MMIO64 (**bus address → CPU address**), dùng chung 3 arch và **host-testable**.
//!
//! # Vì sao tách tệp
//!
//! `bootinfo.rs` đã chạm trần R1 (1.500 dòng); phần này là **thuần dữ liệu** (không asm, không
//! MMIO, không `unsafe`) và chỉ phụ thuộc hình học cell, nên tách ra để giữ một nguồn duy nhất
//! cho cả parser FDT lẫn test host. `bootinfo` re-export nguyên bộ kiểu ở đây
//! (`bootinfo::PciRanges`), nên đường API không đổi.
//!
//! # Hợp đồng
//!
//! - Mỗi entry `ranges` = `child-bus-address` (`#address-cells` của **node**; cell 0 là space
//!   code PCI) + `parent-bus-address` (`#address-cells` của **node cha** = địa chỉ CPU) +
//!   `length` (`#size-cells` của **node**).
//! - Chỉ space code `0b10` (MMIO32) và `0b11` (MMIO64) được dùng; entry I/O/config bị bỏ qua
//!   (không phải đoán — đó là không gian địa chỉ khác).
//! - Mọi bất định (hình học cell, độ dài, tràn `parent + size`, trùng cửa sổ, quá trần) trả
//!   [`PciRangesError`] **có tên**; caller in cảnh báo và dùng hằng dự phòng, **không đoán**.
//! - **KT-682**: trước khi map cửa sổ MMIO64 runtime, caller gọi
//!   [`validate_mmio64_window`] (tràn / cỡ 0 / lệch căn 2 MiB / chồng RAM / chồng
//!   MMIO32 ⇒ [`Mmio64WindowError`] có tên, **không map một phần**).
//! - **KT-691**: caller có leaf dùng [`validate_mmio64_window_sized`] (thêm cỡ ≥ `min_leaves ×
//!   leaf_bytes` và cỡ bội `leaf_bytes`); hằng leaf do **arch** truyền, `plat-common` không biết.

// **`KT-476c`** — `ranges` của node PCI: MMIO32/MMIO64 thật (bus → CPU), fail-closed
// ---------------------------------------------------------------------------------------------

/// Trần lưu thuộc tính `ranges` (byte). DTB QEMU `virt` có 3 entry × 7 cell = 84 B; trần 256 B
/// đủ cho mọi node PCI thực tế và chặn `ranges` rác.
pub(crate) const RANGES_MAX: usize = 256;

/// Số entry `ranges` tối đa chấp nhận (vượt ⇒ [`PciRangesError::Count`], không đoán).
const PCI_RANGES_MAX_ENTRIES: usize = 8;

/// Số cell tối đa của **một** entry `ranges` (PCI: child 3 + parent 2 + size 2 = 7).
///
/// Đây là giới hạn hình học: `own_addr` phải bằng 3 (space code + bus + offset), `own_size` và
/// `parent.addr` thuộc `1..=2`; hình học khác ⇒ [`PciRangesError::Cells`].
const PCI_RANGE_MAX_CELLS: usize = 7;

/// Một cửa sổ MMIO của PCIe đọc từ `ranges` của node PCI (**`KT-476c`**).
///
/// `bus` là địa chỉ **trên bus PCI** (phần sau cell space code); `cpu` là địa chỉ **CPU** (cell
/// `parent-bus-address` của `ranges`); `size` là cỡ cửa sổ. Driver/MMU phải dùng `cpu` — `bus`
/// chỉ để đối chiếu (hai giá trị khác nhau là hợp lệ khi có cầu nối).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PciWindow {
    /// Địa chỉ trong không gian địa chỉ của bus con (PCI).
    pub bus: u64,
    /// Địa chỉ CPU tương ứng (`parent-bus-address`).
    pub cpu: u64,
    /// Cỡ cửa sổ (byte).
    pub size: u64,
}

/// Lý do `ranges` của node PCI **không dùng được** — mã chữ ổn định, không đoán giá trị.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PciRangesError {
    /// Hình học cell hỏng/không hỗ trợ (PCI phải `#address-cells = <3>`).
    Cells,
    /// Độ dài `ranges` không chia hết cho kích thước một entry.
    Length,
    /// Vượt trần số entry.
    Count,
    /// Cửa sổ có kích thước 0.
    Zero,
    /// `parent-bus-address + size` tràn địa chỉ 64-bit.
    Overflow,
    /// Hai entry cùng một không gian MMIO ⇒ không biết chọn cái nào.
    Duplicate,
    /// Thuộc tính dài quá trần lưu ([`RANGES_MAX`]).
    TooBig,
    /// Nhiều node PCI cùng khai `ranges` ⇒ không đoán node nào là thật.
    Multi,
}

impl PciRangesError {
    /// Mã chữ ổn định (in trong dòng `# bootinfo: pci-ranges …`).
    pub const fn name(self) -> &'static str {
        match self {
            PciRangesError::Cells => "ranges-cells",
            PciRangesError::Length => "ranges-length",
            PciRangesError::Count => "ranges-count",
            PciRangesError::Zero => "ranges-zero",
            PciRangesError::Overflow => "ranges-overflow",
            PciRangesError::Duplicate => "ranges-duplicate",
            PciRangesError::TooBig => "ranges-too-big",
            PciRangesError::Multi => "pci-multi",
        }
    }
}

/// Trạng thái parse `ranges` của node PCI (**`KT-476c`**).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PciRangesStatus {
    /// DTB không có node `pci-host-ecam-generic`.
    NoPciNode,
    /// Có node PCI nhưng không có thuộc tính `ranges`.
    NoRanges,
    /// `ranges` parse được (có thể chỉ có một trong hai cửa sổ).
    Parsed,
    /// `ranges` hỏng — **không** dùng giá trị nào từ nó (caller rơi về hằng dự phòng).
    Invalid(PciRangesError),
}

/// Kết quả parse `ranges` của node PCI (**`KT-476c`**).
///
/// `mmio32`/`mmio64` là `None` ⇔ cửa sổ ấy không đọc được: caller **phải** dùng hằng dự phòng
/// kèm cảnh báo — parser không bao giờ đoán giá trị.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PciRanges {
    /// Cửa sổ MMIO 32-bit (space code `0b10`).
    pub mmio32: Option<PciWindow>,
    /// Cửa sổ MMIO 64-bit (space code `0b11`).
    pub mmio64: Option<PciWindow>,
    /// Trạng thái parse (lý do khi hỏng/thiếu).
    pub status: PciRangesStatus,
}

impl PciRanges {
    const fn empty(status: PciRangesStatus) -> Self {
        PciRanges {
            mmio32: None,
            mmio64: None,
            status,
        }
    }
}

impl Default for PciRanges {
    fn default() -> Self {
        PciRanges::empty(PciRangesStatus::NoPciNode)
    }
}

// **KT-682** — kiểm cửa sổ MMIO64 runtime trước khi map/gán BAR (tràn/chồng lấn)
// ---------------------------------------------------------------------------------------------

/// Lý do cửa sổ MMIO64 runtime **không map/gán được** — mã chữ ổn định, fail-closed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mmio64WindowError {
    /// `base + size` tràn địa chỉ 64-bit.
    Overflow,
    /// Cỡ cửa sổ 0 (DTB thiếu/hỏng `ranges` ⇒ nguồn là hằng dự phòng).
    Zero,
    /// Base chưa căn leaf (2 MiB với leaf lớn Sv39 ở riscv64).
    Unaligned,
    /// **`KT-691`** — cửa sổ **nhỏ hơn** `min_leaves × leaf_bytes`: không map đủ leaf mà driver
    /// cần (BAR ghi ra vùng chưa map là lỗi im lặng — từ chối trước khi map).
    TooSmall,
    /// **`KT-691`** — cỡ cửa sổ **không phải bội** của `leaf_bytes`: leaf cuối vượt cửa sổ, chỉ
    /// map được một phần.
    SizeUnaligned,
    /// Chồng lấn RAM usable.
    OverlapsRam,
    /// Chồng lấn cửa sổ MMIO32.
    OverlapsMmio32,
}

impl Mmio64WindowError {
    /// Mã chữ ổn định (in trong dòng `# mmu: mmio64 skip reason=…` / `# pci: mmio64 …`).
    pub const fn name(self) -> &'static str {
        match self {
            Mmio64WindowError::Overflow => "mmio64-overflow",
            Mmio64WindowError::Zero => "mmio64-zero",
            Mmio64WindowError::Unaligned => "mmio64-unaligned",
            Mmio64WindowError::TooSmall => "mmio64-too-small",
            Mmio64WindowError::SizeUnaligned => "mmio64-size-unaligned",
            Mmio64WindowError::OverlapsRam => "mmio64-overlaps-ram",
            Mmio64WindowError::OverlapsMmio32 => "mmio64-overlaps-mmio32",
        }
    }
}

/// Kiểm **hình học** cửa sổ MMIO64 `[base, base+size)` trước khi map: không tràn, cỡ > 0, căn
/// leaf 2 MiB, không chồng RAM, không chồng MMIO32 (API `KT-682`, hành vi giữ nguyên).
///
/// **Không** kiểm "cỡ đủ leaf" — `plat-common` **không** biết hằng leaf của arch. Caller cần
/// điều đó dùng [`validate_mmio64_window_sized`] (`KT-691`).
pub fn validate_mmio64_window(
    base: u64,
    size: u64,
    ram: &[(u64, u64)],
    mmio32: Option<(u64, u64)>,
) -> Result<(), Mmio64WindowError> {
    validate_mmio64_window_sized(base, size, ram, mmio32, 0, 0)
}

/// **`KT-691`** — như [`validate_mmio64_window`] **cộng** kiểm cỡ theo **leaf của caller**:
/// `size` phải là **bội** của `leaf_bytes` và `>= min_leaves × leaf_bytes`.
///
/// `leaf_bytes == 0` ⇔ caller không có khái niệm leaf (giữ đúng hành vi `KT-682`: chỉ căn
/// 2 MiB); `min_leaves` chỉ được xét khi `leaf_bytes > 0`. Nhờ vậy `plat-common` **không** phải
/// biết hằng leaf của riscv64/aarch64 — caller arch truyền `leaf_bytes` + `min_leaves` của nó.
///
/// Thứ tự kiểm: cỡ 0 → tràn `checked_add` → lệch căn → **thiếu leaf** → **cỡ lệch leaf** →
/// chồng RAM → chồng MMIO32 (thiếu leaf đứng trước lệch cỡ: cửa sổ 4 KiB vừa không phải bội
/// của leaf vừa thiếu leaf, lý do "quá nhỏ" mới là nguyên nhân gốc).
pub fn validate_mmio64_window_sized(
    base: u64,
    size: u64,
    ram: &[(u64, u64)],
    mmio32: Option<(u64, u64)>,
    leaf_bytes: u64,
    min_leaves: u64,
) -> Result<(), Mmio64WindowError> {
    if size == 0 {
        return Err(Mmio64WindowError::Zero);
    }
    let end = base.checked_add(size).ok_or(Mmio64WindowError::Overflow)?;
    // `leaf_bytes == 0` ⇒ giữ căn leaf lớn 2 MiB của `KT-682` (hằng Sv39, không phải tham số
    // arch); caller truyền leaf thật ⇒ căn theo leaf thật.
    let leaf = if leaf_bytes == 0 { 2 << 20 } else { leaf_bytes };
    if !base.is_multiple_of(leaf) {
        return Err(Mmio64WindowError::Unaligned);
    }
    if leaf_bytes > 0 {
        let need = min_leaves
            .checked_mul(leaf_bytes)
            .ok_or(Mmio64WindowError::TooSmall)?;
        if size < need {
            return Err(Mmio64WindowError::TooSmall);
        }
        if !size.is_multiple_of(leaf_bytes) {
            return Err(Mmio64WindowError::SizeUnaligned);
        }
    }
    for &(rbase, rsize) in ram {
        if rsize == 0 {
            continue;
        }
        let rend = rbase
            .checked_add(rsize)
            .ok_or(Mmio64WindowError::Overflow)?;
        if base < rend && rbase < end {
            return Err(Mmio64WindowError::OverlapsRam);
        }
    }
    if let Some((b32, s32)) = mmio32 {
        if s32 > 0 {
            let e32 = b32.checked_add(s32).ok_or(Mmio64WindowError::Overflow)?;
            if base < e32 && b32 < end {
                return Err(Mmio64WindowError::OverlapsMmio32);
            }
        }
    }
    Ok(())
}

/// Đọc một cell big-endian có kiểm biên — lỗi là "không đọc được" (**không** panic).
fn be32(bytes: &[u8], off: usize) -> Result<u32, PciRangesError> {
    let end = off.checked_add(4).ok_or(PciRangesError::Length)?;
    let b = bytes.get(off..end).ok_or(PciRangesError::Length)?;
    Ok(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
}

/// Parse `ranges` của node PCI theo **hình học cell của chính node** (`own`) và **cha**
/// (`parent_addr_cells`), trả lỗi **có tên** thay vì đoán.
///
/// Mỗi entry: `child-bus-address` (`own_addr` cell; cell 0 là space code PCI), `parent-bus-address`
/// (`parent_addr_cells` cell — địa chỉ CPU), `length` (`own_size` cell). Chỉ space code `0b10`
/// (MMIO32) và `0b11` (MMIO64) được dùng; entry I/O khác bị bỏ qua (không phải đoán — đó là
/// không gian địa chỉ khác).
pub(crate) fn parse_pci_ranges(
    bytes: &[u8],
    own_addr: u32,
    own_size: u32,
    parent_addr_cells: u32,
) -> Result<PciRanges, PciRangesError> {
    if own_addr != 3 || !(1..=2).contains(&own_size) || !(1..=2).contains(&parent_addr_cells) {
        return Err(PciRangesError::Cells);
    }
    let entry_cells = own_addr as usize + parent_addr_cells as usize + own_size as usize;
    if entry_cells > PCI_RANGE_MAX_CELLS {
        return Err(PciRangesError::Cells);
    }
    let entry_bytes = entry_cells * 4;
    if bytes.is_empty() || !bytes.len().is_multiple_of(entry_bytes) {
        return Err(PciRangesError::Length);
    }
    if bytes.len() / entry_bytes > PCI_RANGES_MAX_ENTRIES {
        return Err(PciRangesError::Count);
    }
    let mut out = PciRanges::empty(PciRangesStatus::Parsed);
    for chunk in bytes.chunks_exact(entry_bytes) {
        // Cell 0 của child address là space code PCI: bit 25:24 (0 = config, 1 = I/O,
        // 2 = memory 32-bit, 3 = memory 64-bit).
        let space = (be32(chunk, 0)? >> 24) & 0x3;
        let mut bus = 0u64;
        for i in 1..own_addr as usize {
            bus = (bus << 32) | u64::from(be32(chunk, 4 * i)?);
        }
        let mut cpu = 0u64;
        for i in 0..parent_addr_cells as usize {
            let off = 4 * (own_addr as usize + i);
            cpu = (cpu << 32) | u64::from(be32(chunk, off)?);
        }
        let mut size = 0u64;
        for i in 0..own_size as usize {
            let off = 4 * (own_addr as usize + parent_addr_cells as usize + i);
            size = (size << 32) | u64::from(be32(chunk, off)?);
        }
        if size == 0 {
            return Err(PciRangesError::Zero);
        }
        if cpu.checked_add(size).is_none() {
            return Err(PciRangesError::Overflow);
        }
        let window = PciWindow { bus, cpu, size };
        match space {
            0x2 => {
                if out.mmio32.is_some() {
                    return Err(PciRangesError::Duplicate);
                }
                out.mmio32 = Some(window);
            }
            0x3 => {
                if out.mmio64.is_some() {
                    return Err(PciRangesError::Duplicate);
                }
                out.mmio64 = Some(window);
            }
            _ => {}
        }
    }
    Ok(out)
}

/// Bộ gom `ranges` cho **một** node PCI trong lúc đi cây FDT (**`KT-476c`**).
///
/// Vì sao cần bộ gom thay vì parse ngay khi gặp thuộc tính: thứ tự thuộc tính trong DTB là tuỳ ý
/// (QEMU `virt` đặt `ranges` **trước** `#address-cells`/`#size-cells` và `compatible`), nên chỉ
/// chốt được lúc **đóng node** — khi hình học cell + `compatible` đã đủ. Node PCI thứ hai ⇒
/// [`PciRangesError::Multi`] (không đoán node nào là thật).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct PciRangesAccumulator {
    /// Cửa sổ đã chốt (mặc định rỗng, trạng thái [`PciRangesStatus::NoPciNode`]).
    pub(crate) ranges: PciRanges,
    seen: bool,
}

impl PciRangesAccumulator {
    /// Chốt `ranges` của node PCI. `bytes` là thuộc tính thô đã cắt theo trần; `too_big` ⇔ thuộc
    /// tính dài quá trần lưu. Mọi bất định ⇒ trạng thái `Invalid` + **không** cửa sổ nào.
    pub(crate) fn commit(
        &mut self,
        bytes: &[u8],
        too_big: bool,
        own_addr: u32,
        own_size: u32,
        parent_addr_cells: u32,
    ) {
        if self.seen {
            self.ranges = PciRanges::empty(PciRangesStatus::Invalid(PciRangesError::Multi));
            return;
        }
        self.seen = true;
        if too_big {
            self.ranges = PciRanges::empty(PciRangesStatus::Invalid(PciRangesError::TooBig));
            return;
        }
        if bytes.is_empty() {
            self.ranges = PciRanges::empty(PciRangesStatus::NoRanges);
            return;
        }
        self.ranges = match parse_pci_ranges(bytes, own_addr, own_size, parent_addr_cells) {
            Ok(ranges) => ranges,
            Err(e) => PciRanges::empty(PciRangesStatus::Invalid(e)),
        };
    }
}
