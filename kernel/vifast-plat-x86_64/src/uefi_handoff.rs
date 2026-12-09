// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-461** — phía **kernel** đọc bản ghi bàn giao UEFI `UefiHandoffV1`.
//!
//! Boot stub `boot/uefi-x86_64` dựng bản ghi `#[repr(C)]` 352 byte (magic/version/arch/source/
//! checksum + 16 vùng RAM + `rsdp_pa`/`dtb_pa`), đặt trên một trang **`EfiReservedMemoryType`**
//! rồi nhảy `e_entry` với `rdi = handoff_pa` (SysV ABI). Tệp này là **bên đọc**: chỉ dùng offset
//! hằng số + đọc từng byte qua [`crate::asm::read_u8`] (an toàn, không `unsafe`), nên
//! `#![deny(unsafe_code)]` của crate vẫn giữ nguyên.
//!
//! # Vì sao **không** include bản sao `handoff.rs` của boot stub
//!
//! Boot stub là **workspace riêng** (`boot/uefi-x86_64/Cargo.toml` có `[workspace]`), không phải
//! dependency của kernel. Hướng phụ thuộc đó cũng sai: kernel không được kéo crate boot. Vì vậy
//! hai bên **ghim cùng layout bằng số** (offset/size), và mỗi bên có test host khoá đúng các
//! con số ấy (`tests` dưới đây ↔ `boot/uefi-x86_64/tests/vifast_boot_uefi.rs`). Lệch layout ⇒
//! test host đỏ **trước** khi boot.
//!
//! # Fail-closed **có tên**
//!
//! Mọi bất thường trả [`BootInfoError`] của kernel (dùng chung 3 arch, D2-260):
//! `truncated`/`bad-magic`/`unsupported-version`/`bad-structure`/`missing-memory`/
//! `too-many-regions`/`bad-region`/`bad-offset`/**`bad-checksum`**. Kernel in
//! `# uefi kernel: fail-closed err=<mã> ok=0` rồi thoát — **không** chạy tiếp với bản ghi hỏng.

use vifast_plat_common::bootinfo::{BootArch, BootInfo, BootInfoError, BootSource, MAX_USABLE_RAM};

/// Magic bản ghi `"VIFASTH1"` (little-endian u64) — khớp `handoff::HANDOFF_MAGIC`.
pub const HANDOFF_MAGIC: u64 = u64::from_le_bytes(*b"VIFASTH1");
/// Phiên bản bản ghi.
pub const HANDOFF_VERSION: u16 = 1;
/// Kích thước bản ghi (byte) — khớp `size_of::<UefiHandoffV1>()` của boot stub.
pub const HANDOFF_BYTES: usize = 352;
/// `arch` x86_64 — khớp `handoff::ARCH_X86_64`.
pub const ARCH_X86_64: u8 = 3;
/// `source` = bảng nhớ UEFI — khớp `handoff::SOURCE_UEFI_MEMMAP`.
pub const SOURCE_UEFI_MEMMAP: u8 = 2;

/// Offset các trường (layout `repr(C)` 64-bit, khớp boot stub).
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
/// `checksum: u32` (đặt 0 khi tính checksum).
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
    /// Số hart (stub UEFI khai 1; SMP đọc ACPI sau).
    pub n_harts: u16,
    /// Hart boot.
    pub boot_hart: u32,
    /// Địa chỉ vật lý `RSDP` (0 = firmware không khai).
    pub rsdp_pa: u64,
    /// Địa chỉ vật lý DTB (0 với x86_64).
    pub dtb_pa: u64,
    /// Các vùng RAM.
    pub ram: [RamRegion; MAX_USABLE_RAM],
}

impl Handoff {
    /// Dựng `BootInfo` v1 nguồn `Uefi` (D2-260) từ bản ghi **đã kiểm** rồi `validate()` lần nữa
    /// (hai lớp: bản ghi UEFI + luật `BootInfo` fail-closed theo nguồn).
    pub fn bootinfo(&self) -> Result<BootInfo, BootInfoError> {
        let mut info = BootInfo::new(BootArch::X86_64, BootSource::Uefi);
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
/// căn `rsdp`/`dtb` → checksum. Ca âm của `KT-461` (`bad-checksum`) dựng bằng cách lật 1 bit
/// checksum **sau** khi stub đã `verify`.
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
    if arch != ARCH_X86_64 {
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

/// Đọc bản ghi tại **địa chỉ vật lý** `pa` (identity map của firmware) rồi parse.
///
/// Chỉ tồn tại trên ảnh bare-metal: host không có địa chỉ vật lý nào của firmware.
#[cfg(all(target_arch = "x86_64", target_os = "none"))]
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
    use core::mem::{offset_of, size_of};

    /// Bản mirror `repr(C)` **chỉ trong test** để khoá layout bằng `offset_of`.
    #[repr(C)]
    struct RawRam {
        base: u64,
        size: u64,
    }
    #[repr(C)]
    struct Raw {
        magic: u64,
        version: u16,
        arch: u8,
        source: u8,
        n_ram: u8,
        n_harts: u16,
        _pad0: u16,
        size_bytes: u32,
        checksum: u32,
        desc_size: u32,
        desc_version: u32,
        memmap_count: u32,
        memmap_key: u64,
        highest_phys: u64,
        usable_bytes: u64,
        memmap_sum: u64,
        boot_hart: u32,
        _pad1: u32,
        rsdp_pa: u64,
        dtb_pa: u64,
        ram: [RawRam; 16],
    }

    fn w16(v: &mut [u8], off: usize, x: u16) {
        v[off..off + 2].copy_from_slice(&x.to_le_bytes());
    }
    fn w32(v: &mut [u8], off: usize, x: u32) {
        v[off..off + 4].copy_from_slice(&x.to_le_bytes());
    }
    fn w64(v: &mut [u8], off: usize, x: u64) {
        v[off..off + 8].copy_from_slice(&x.to_le_bytes());
    }

    /// Bản ghi hợp lệ tương đương đầu ra stub: 2 vùng RAM, rsdp căn 4.
    fn valid() -> [u8; HANDOFF_BYTES] {
        let mut b = [0u8; HANDOFF_BYTES];
        w64(&mut b, OFF_MAGIC, HANDOFF_MAGIC);
        w16(&mut b, OFF_VERSION, HANDOFF_VERSION);
        b[OFF_ARCH] = ARCH_X86_64;
        b[OFF_SOURCE] = 2;
        b[OFF_N_RAM] = 2;
        w16(&mut b, OFF_N_HARTS, 1);
        w32(&mut b, OFF_SIZE_BYTES, HANDOFF_BYTES as u32);
        w32(&mut b, OFF_BOOT_HART, 0);
        w64(&mut b, OFF_RSDP_PA, 0xf77e014);
        w64(&mut b, OFF_RAM, 0x100000);
        w64(&mut b, OFF_RAM + 8, 0x7f00000);
        w64(&mut b, OFF_RAM + 16, 0x8000000);
        w64(&mut b, OFF_RAM + 24, 0x100000);
        let sum = compute_checksum(&b).unwrap();
        w32(&mut b, OFF_CHECKSUM, sum);
        b
    }

    #[test]
    fn layout_matches_boot_stub_numbers() {
        assert_eq!(size_of::<Raw>(), HANDOFF_BYTES);
        assert_eq!(offset_of!(Raw, magic), OFF_MAGIC);
        assert_eq!(offset_of!(Raw, version), OFF_VERSION);
        assert_eq!(offset_of!(Raw, arch), OFF_ARCH);
        assert_eq!(offset_of!(Raw, source), OFF_SOURCE);
        assert_eq!(offset_of!(Raw, n_ram), OFF_N_RAM);
        assert_eq!(offset_of!(Raw, n_harts), OFF_N_HARTS);
        assert_eq!(offset_of!(Raw, size_bytes), OFF_SIZE_BYTES);
        assert_eq!(offset_of!(Raw, checksum), OFF_CHECKSUM);
        assert_eq!(offset_of!(Raw, boot_hart), OFF_BOOT_HART);
        assert_eq!(offset_of!(Raw, rsdp_pa), OFF_RSDP_PA);
        assert_eq!(offset_of!(Raw, dtb_pa), OFF_DTB_PA);
        assert_eq!(offset_of!(Raw, ram), OFF_RAM);
    }

    #[test]
    fn valid_record_parses_and_builds_bootinfo_source_uefi() {
        let h = from_bytes(&valid()).expect("bản ghi hợp lệ");
        assert_eq!(h.n_ram, 2);
        assert_eq!(h.rsdp_pa, 0xf77e014);
        assert_eq!(h.ram[1].base, 0x8000000);
        let bi = h.bootinfo().expect("BootInfo nguồn Uefi hợp lệ");
        assert_eq!(bi.source, BootSource::Uefi);
        assert_eq!(bi.arch, BootArch::X86_64);
        assert_eq!(bi.n_ram, 2);
    }

    #[test]
    fn truncated_record_is_named_error() {
        assert_eq!(
            from_bytes(&valid()[..100]),
            Err(BootInfoError::Truncated {
                needed: HANDOFF_BYTES,
                have: 100
            })
        );
    }

    #[test]
    fn bad_magic_and_version_are_named_errors() {
        let mut b = valid();
        w64(&mut b, OFF_MAGIC, 0);
        assert!(matches!(
            from_bytes(&b),
            Err(BootInfoError::BadMagic { .. })
        ));
        let mut b = valid();
        w16(&mut b, OFF_VERSION, 2);
        assert!(matches!(
            from_bytes(&b),
            Err(BootInfoError::UnsupportedVersion { .. })
        ));
    }

    #[test]
    fn wrong_arch_or_source_is_rejected() {
        let mut b = valid();
        b[OFF_ARCH] = 2; // ARCH_AARCH64
        assert_eq!(
            from_bytes(&b).unwrap_err(),
            BootInfoError::BadStructure { what: "arch" }
        );
        let mut b = valid();
        b[OFF_SOURCE] = 1;
        assert_eq!(
            from_bytes(&b).unwrap_err(),
            BootInfoError::BadStructure { what: "source" }
        );
    }

    #[test]
    fn empty_or_bad_ram_is_rejected() {
        let mut b = valid();
        b[OFF_N_RAM] = 0;
        assert_eq!(from_bytes(&b).unwrap_err(), BootInfoError::MissingMemory);
        let mut b = valid();
        w64(&mut b, OFF_RAM + 8, 0); // vùng đầu size = 0
        assert_eq!(from_bytes(&b).unwrap_err(), BootInfoError::BadRegion);
        let mut b = valid();
        w64(&mut b, OFF_RAM + 8, u64::MAX); // tràn địa chỉ
        assert_eq!(from_bytes(&b).unwrap_err(), BootInfoError::BadRegion);
    }

    #[test]
    fn corrupted_checksum_is_bad_checksum() {
        let mut b = valid();
        let cur = rd_u32(&b, OFF_CHECKSUM).unwrap();
        w32(&mut b, OFF_CHECKSUM, cur ^ 1);
        assert_eq!(
            from_bytes(&b).unwrap_err(),
            BootInfoError::BadChecksum {
                what: "uefi-handoff"
            }
        );
        assert_eq!(
            BootInfoError::BadChecksum {
                what: "uefi-handoff"
            }
            .name(),
            "bad-checksum"
        );
    }
}
