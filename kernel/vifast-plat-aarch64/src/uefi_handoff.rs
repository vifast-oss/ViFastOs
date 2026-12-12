// SPDX-License-Identifier: MIT OR Apache-2.0
//! **Q-9** — phía **kernel** đọc bản ghi bàn giao UEFI `UefiHandoffV1` trên `aarch64`.
//!
//! Boot stub `boot/uefi-aarch64` (AAVMF) nạp ảnh **sản phẩm** `vifast-kbin-aarch64`
//! (`--features product-shell`) đúng `p_paddr`, đặt bản ghi `#[repr(C)]` 352 byte trên trang
//! **`EfiReservedMemoryType`** tại [`crate::bootinfo::UEFI_HANDOFF_PA`] (mặc định
//! `0x4007_F000`, ngay **dưới** ảnh kernel `0x4008_0000`), rồi `ExitBootServices`, tắt MMU/cache
//! và nhảy `_start` với `x0 = 0` (không DTB) — đúng hợp đồng của đường `-kernel` (`EL1`, MMU tắt).
//!
//! Vì vậy kernel **không** nhận con trỏ bàn giao qua thanh ghi (đường `-kernel` để `x1` không xác
//! định): nó đọc bản ghi tại **một địa chỉ cố định** trong bản đồ pa. Đường `-kernel` không có
//! bản ghi ở đó (RAM reset = 0) nên [`crate::bootinfo::detect_boot`] rơi về DTB như cũ.
//!
//! # Vì sao đọc từng byte qua [`crate::asm::read_u8`]
//!
//! Crate arch `#![deny(unsafe_code)]` ngoài [`crate::asm`]; đọc PA phải đi qua API asm (D2-17).
//! Module này **không** có khối `unsafe` nào.
//!
//! # Fail-closed **có tên**
//!
//! Mọi bất thường trả [`BootInfoError`] của kernel (dùng chung 3 arch, D2-260):
//! `truncated`/`bad-magic`/`unsupported-version`/`bad-structure`/`missing-memory`/
//! `too-many-regions`/`bad-region`/`bad-offset`/**`bad-checksum`**. Kernel in
//! `# bootinfo: fail-closed err=<mã>` rồi **halt** — không chạy tiếp với bản ghi hỏng.

use vifast_plat_common::bootinfo::{BootArch, BootInfo, BootInfoError, BootSource, MAX_USABLE_RAM};

/// Magic bản ghi `"VIFASTH1"` (little-endian u64) — khớp `boot/uefi-*/src/handoff.rs`.
pub const HANDOFF_MAGIC: u64 = u64::from_le_bytes(*b"VIFASTH1");
/// Phiên bản bản ghi.
pub const HANDOFF_VERSION: u16 = 1;
/// Kích thước bản ghi (byte) — khớp `size_of::<UefiHandoffV1>()` của boot stub.
pub const HANDOFF_BYTES: usize = 352;
/// `arch` aarch64 — khớp `handoff::ARCH_AARCH64`.
pub const ARCH_AARCH64: u8 = 2;
/// `source` = bảng nhớ UEFI — khớp `handoff::SOURCE_UEFI_MEMMAP`.
pub const SOURCE_UEFI_MEMMAP: u8 = 2;

/// `magic: u64`.
pub const OFF_MAGIC: usize = 0;
/// `version: u16`.
pub const OFF_VERSION: usize = 8;
/// `arch: u8`.
pub const OFF_ARCH: usize = 10;
/// `source: u8`.
pub const OFF_SOURCE: usize = 11;
/// `n_ram: u8`.
pub const OFF_N_RAM: usize = 12;
/// `n_harts: u16`.
pub const OFF_N_HARTS: usize = 14;
/// `size_bytes: u32`.
pub const OFF_SIZE_BYTES: usize = 20;
/// `checksum: u32` (coi là 0 khi tính).
pub const OFF_CHECKSUM: usize = 24;
/// `boot_hart: u32`.
pub const OFF_BOOT_HART: usize = 72;
/// `rsdp_pa: u64`.
pub const OFF_RSDP_PA: usize = 80;
/// `dtb_pa: u64`.
pub const OFF_DTB_PA: usize = 88;
/// `ram[0].base: u64` — mảng `[HandoffRam; 16]`, mỗi phần tử 16 byte.
pub const OFF_RAM: usize = 96;
/// Căn tối thiểu của `rsdp_pa` (đo từ firmware thật; khớp `handoff::RSDP_ALIGN`).
pub const RSDP_ALIGN: u64 = 4;
/// Căn của `dtb_pa` (devicetree spec).
pub const DTB_ALIGN: u64 = 8;

/// Một vùng RAM usable đã đọc từ bản ghi.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RamRegion {
    /// Địa chỉ vật lý bắt đầu.
    pub base: u64,
    /// Kích thước (byte).
    pub size: u64,
}

/// Bản ghi bàn giao đã kiểm (bản đọc được của `UefiHandoffV1`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Handoff {
    /// Số vùng RAM (`1..=MAX_USABLE_RAM`).
    pub n_ram: u8,
    /// Số hart (stub UEFI khai 1; SMP đọc ACPI/DTB sau).
    pub n_harts: u16,
    /// Hart boot.
    pub boot_hart: u32,
    /// Địa chỉ vật lý `RSDP` (0 = firmware không khai).
    pub rsdp_pa: u64,
    /// Địa chỉ vật lý DTB (AAVMF cấp ACPI nên thường 0).
    pub dtb_pa: u64,
    /// Các vùng RAM.
    pub ram: [RamRegion; MAX_USABLE_RAM],
}

impl Handoff {
    /// Dựng `BootInfo` v1 nguồn `Uefi` (D2-260) từ bản ghi **đã kiểm** rồi `validate()` lần nữa
    /// (hai lớp: bản ghi UEFI + luật `BootInfo` fail-closed theo nguồn).
    pub fn bootinfo(&self) -> Result<BootInfo, BootInfoError> {
        let mut info = BootInfo::new(BootArch::Aarch64, BootSource::Uefi);
        info.n_harts = self.n_harts;
        info.boot_hart = self.boot_hart;
        for r in &self.ram[..usize::from(self.n_ram)] {
            info.push_ram(r.base, r.size)?;
        }
        info.validate()?;
        Ok(info)
    }
}

/// Đọc `u16` little-endian tại `off`; `None` nếu vượt biên.
fn rd_u16(b: &[u8], off: usize) -> Option<u16> {
    let s = b.get(off..off.checked_add(2)?)?;
    Some(u16::from_le_bytes([s[0], s[1]]))
}

/// Đọc `u32` little-endian tại `off`; `None` nếu vượt biên.
fn rd_u32(b: &[u8], off: usize) -> Option<u32> {
    let s = b.get(off..off.checked_add(4)?)?;
    Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

/// Đọc `u64` little-endian tại `off`; `None` nếu vượt biên.
fn rd_u64(b: &[u8], off: usize) -> Option<u64> {
    let s = b.get(off..off.checked_add(8)?)?;
    Some(u64::from_le_bytes([
        s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7],
    ]))
}

/// Checksum cộng dồn byte với 4 byte `checksum` coi là 0 — khớp `UefiHandoffV1::compute_checksum`.
///
/// Trả `None` khi `bytes` ngắn hơn [`HANDOFF_BYTES`] (không đọc ngoài biên).
pub fn compute_checksum(bytes: &[u8]) -> Option<u32> {
    let rec = bytes.get(..HANDOFF_BYTES)?;
    let mut sum = 0u32;
    for (i, &b) in rec.iter().enumerate() {
        if (OFF_CHECKSUM..OFF_CHECKSUM + 4).contains(&i) {
            continue;
        }
        sum = sum.wrapping_add(u32::from(b));
    }
    Some(sum)
}

/// Parse + kiểm **toàn bộ** bản ghi từ `bytes` (thuần — test host được).
///
/// Thứ tự kiểm cố định: kích thước → magic → version → size → arch → source → `n_ram`/vùng RAM →
/// căn `rsdp`/`dtb` → checksum.
pub fn from_bytes(bytes: &[u8]) -> Result<Handoff, BootInfoError> {
    let have = bytes.len();
    let rec = bytes.get(..HANDOFF_BYTES).ok_or(BootInfoError::Truncated {
        needed: HANDOFF_BYTES,
        have,
    })?;
    let magic = rd_u64(rec, OFF_MAGIC).ok_or(BootInfoError::Truncated {
        needed: HANDOFF_BYTES,
        have,
    })?;
    if magic != HANDOFF_MAGIC {
        return Err(BootInfoError::BadMagic {
            what: "uefi-handoff",
            got: magic as u32,
        });
    }
    let version = rd_u16(rec, OFF_VERSION).ok_or(BootInfoError::BadStructure {
        what: "uefi-handoff",
    })?;
    if version != HANDOFF_VERSION {
        return Err(BootInfoError::UnsupportedVersion {
            what: "uefi-handoff",
            got: u32::from(version),
        });
    }
    let size = rd_u32(rec, OFF_SIZE_BYTES).ok_or(BootInfoError::BadStructure {
        what: "uefi-handoff",
    })?;
    if size as usize != HANDOFF_BYTES {
        return Err(BootInfoError::BadStructure {
            what: "uefi-handoff-size",
        });
    }
    let arch = rec.get(OFF_ARCH).copied().unwrap_or(0);
    if arch != ARCH_AARCH64 {
        return Err(BootInfoError::BadStructure { what: "arch" });
    }
    let source = rec.get(OFF_SOURCE).copied().unwrap_or(0);
    if source != SOURCE_UEFI_MEMMAP {
        return Err(BootInfoError::BadStructure { what: "source" });
    }
    let n_ram = rec.get(OFF_N_RAM).copied().unwrap_or(0);
    if n_ram == 0 {
        return Err(BootInfoError::MissingMemory);
    }
    if usize::from(n_ram) > MAX_USABLE_RAM {
        return Err(BootInfoError::TooManyRegions);
    }
    let n_harts = rd_u16(rec, OFF_N_HARTS).unwrap_or(0);
    let boot_hart = rd_u32(rec, OFF_BOOT_HART).unwrap_or(0);
    let rsdp_pa = rd_u64(rec, OFF_RSDP_PA).unwrap_or(0);
    let dtb_pa = rd_u64(rec, OFF_DTB_PA).unwrap_or(0);
    let mut ram = [RamRegion { base: 0, size: 0 }; MAX_USABLE_RAM];
    for (i, slot) in ram.iter_mut().enumerate().take(usize::from(n_ram)) {
        let base = rd_u64(rec, OFF_RAM + i * 16).ok_or(BootInfoError::BadRegion)?;
        let size = rd_u64(rec, OFF_RAM + i * 16 + 8).ok_or(BootInfoError::BadRegion)?;
        if size == 0 || base.checked_add(size).is_none() {
            return Err(BootInfoError::BadRegion);
        }
        *slot = RamRegion { base, size };
    }
    if rsdp_pa != 0 && !rsdp_pa.is_multiple_of(RSDP_ALIGN) {
        return Err(BootInfoError::BadOffset { what: "rsdp" });
    }
    if dtb_pa != 0 && !dtb_pa.is_multiple_of(DTB_ALIGN) {
        return Err(BootInfoError::BadOffset { what: "dtb" });
    }
    let checksum = rd_u32(rec, OFF_CHECKSUM).unwrap_or(0);
    if checksum != compute_checksum(rec).unwrap_or(0) {
        return Err(BootInfoError::BadChecksum {
            what: "uefi-handoff",
        });
    }
    Ok(Handoff {
        n_ram,
        n_harts,
        boot_hart,
        rsdp_pa,
        dtb_pa,
        ram,
    })
}

/// Đọc 8 byte tại `pa` và so magic — **chỉ đọc**, không suy đoán vùng nhớ.
///
/// Dùng để phân biệt "trang bàn giao UEFI có thật" với "RAM reset = 0" của đường `-kernel`.
pub fn magic_at(pa: u64) -> bool {
    if pa == 0 {
        return false;
    }
    let mut w = [0u8; 8];
    for (i, slot) in w.iter_mut().enumerate() {
        *slot = crate::asm::read_u8(pa + i as u64);
    }
    u64::from_le_bytes(w) == HANDOFF_MAGIC
}

/// Đọc bản ghi tại **địa chỉ vật lý** `pa` (identity map của firmware) rồi parse.
///
/// Tại điểm gọi (đầu `kmain`) MMU **tắt** nên `pa` là PA; stub đã đặt bản ghi trên trang
/// `EfiReservedMemoryType` sống qua `ExitBootServices`.
pub fn read(pa: u64) -> Result<Handoff, BootInfoError> {
    let mut buf = [0u8; HANDOFF_BYTES];
    for (i, slot) in buf.iter_mut().enumerate() {
        *slot = crate::asm::read_u8(pa + i as u64);
    }
    from_bytes(&buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Dựng bản ghi hợp lệ tối thiểu (một vùng RAM) — **cùng** layout `repr(C)` của boot stub.
    fn sample() -> [u8; HANDOFF_BYTES] {
        let mut b = [0u8; HANDOFF_BYTES];
        b[OFF_MAGIC..OFF_MAGIC + 8].copy_from_slice(&HANDOFF_MAGIC.to_le_bytes());
        b[OFF_VERSION..OFF_VERSION + 2].copy_from_slice(&HANDOFF_VERSION.to_le_bytes());
        b[OFF_ARCH] = ARCH_AARCH64;
        b[OFF_SOURCE] = SOURCE_UEFI_MEMMAP;
        b[OFF_N_RAM] = 1;
        b[OFF_N_HARTS..OFF_N_HARTS + 2].copy_from_slice(&1u16.to_le_bytes());
        b[OFF_SIZE_BYTES..OFF_SIZE_BYTES + 4]
            .copy_from_slice(&(HANDOFF_BYTES as u32).to_le_bytes());
        b[OFF_RSDP_PA..OFF_RSDP_PA + 8].copy_from_slice(&0x4cb4_3018u64.to_le_bytes());
        b[OFF_RAM..OFF_RAM + 8].copy_from_slice(&0x4000_0000u64.to_le_bytes());
        b[OFF_RAM + 8..OFF_RAM + 16].copy_from_slice(&0x1000_0000u64.to_le_bytes());
        let sum = compute_checksum(&b).unwrap();
        b[OFF_CHECKSUM..OFF_CHECKSUM + 4].copy_from_slice(&sum.to_le_bytes());
        b
    }

    #[test]
    fn reads_valid_record_and_builds_bootinfo() {
        let h = from_bytes(&sample()).expect("bản ghi hợp lệ");
        assert_eq!(h.n_ram, 1);
        assert_eq!(h.rsdp_pa, 0x4cb4_3018);
        let bi = h.bootinfo().expect("BootInfo nguồn Uefi");
        assert_eq!(bi.source, BootSource::Uefi);
        assert_eq!(bi.n_harts, 1);
    }

    #[test]
    fn rejects_one_bit_checksum_corruption() {
        let mut b = sample();
        b[OFF_CHECKSUM] ^= 1;
        assert_eq!(
            from_bytes(&b),
            Err(BootInfoError::BadChecksum {
                what: "uefi-handoff"
            })
        );
    }

    #[test]
    fn rejects_wrong_arch_and_zero_ram() {
        let mut b = sample();
        b[OFF_ARCH] = 3; // ARCH_X86_64 — stub x86_64 ghi; aarch64 phải từ chối.
        assert!(from_bytes(&b).is_err());
        let mut b = sample();
        b[OFF_N_RAM] = 0;
        assert_eq!(from_bytes(&b), Err(BootInfoError::MissingMemory));
    }

    #[test]
    fn magic_at_zero_is_false_without_reading() {
        assert!(!magic_at(0));
    }
}
