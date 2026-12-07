// SPDX-License-Identifier: MIT OR Apache-2.0
//! Định dạng bảng trang **AArch64 VMSA** (4 KiB granule, 4 mức) — KT-160 / D2-147.
//!
//! Tệp này là phần **thuần dữ liệu**: mô tả descriptor 64-bit của AArch64, hình học bảng trang
//! và cách bóc/ghép bit. **Không** asm, **không** `cfg(target_arch)`, **không** `unsafe` — nhờ vậy
//! chạy được trên host (D2-72 Q12) và là bằng chứng đo được của K4' bước 1. Phần `TTBR0_EL1`/
//! `TTBR1_EL1`/`MAIR_EL1`/`TCR_EL1`/`TLBI`/`dsb`/`isb` thuộc **bước 2** (crate arch, D2-17).
//!
//! # Hình học (D2-147)
//!
//! ```text
//!   granule        4 KiB (12 bit offset)
//!   số mức         4 (level 0 = gốc, level 3 = lá 4 KiB)
//!   chỉ số/mức     9 bit (512 entry × 8 B = 4 KiB/bảng)
//!   VA             39 bit **canonical** (bit 38 chép vào bit 39..63)
//!   PA             48 bit (bit 47:12 của descriptor)
//! ```
//!
//! **Vì sao 39-bit VA mà vẫn 4 mức?** AArch64 4 KiB granule có 4 mức là **48-bit VA** đầy đủ
//! (thiết kế §541: "4 KiB granule, 48 bit, TTBR0/1"). D2-147 chốt cấu hình kernel dùng **39-bit
//! canonical** — giống hình Sv39 của riscv64 và giống cách x86_64 dùng 4 cấp với VA canonical
//! 39-bit (K5'). Với VA 39-bit canonical, chỉ số mức 0 (bit 47:39) chỉ có **hai** giá trị hợp lệ:
//! `0` cho nửa thấp và `0x1FF` cho nửa cao — walk vẫn đi **đủ 4 mức**, đúng yêu cầu "bảng trang
//! 4 mức đi đúng cấp". Format vẫn **có khả năng** 48-bit VA ([`AARCH64_MAX_VA_BITS`]); đổi
//! `VA_BITS` là đổi một hằng số, không đổi hình walk (xem test `format_48_bit_va`).
//!
//! # Descriptor 64-bit (ARMv8-A, stage 1, 4 KiB granule)
//!
//! ```text
//!  63      59 58 55 54 53 52 51      48 47                    12 11 10 9 8 7 6 5 4 3 2 1 0
//! [ PBHA ][RES0][UXN][PXN][C][DBM][   addr[47:12]            ][nG][AF][SH][AP][NS][Attr][1][V]
//! ```
//!
//! - `V` bit 0: entry hợp lệ; `bit1 = 1` là page (mức 3) hoặc table (mức 0..2), `bit1 = 0` +
//!   `bit0 = 1` là **block** (2 MiB ở mức 2, 1 GiB ở mức 1) — bước 1 **không tạo** block nhưng
//!   [`Aarch64::decode`] nhận diện được để walker không nói dối;
//! - `AttrIndx[2:0]` bit 4:2: chỉ số byte trong `MAIR_EL1` ([`MemAttr`]);
//! - `AP[2:1]` bit 7:6: `AP[2] = 1` ⇒ chỉ đọc; `AP[1] = 1` ⇒ EL0 truy cập được ([`Perms`]);
//! - `SH[1:0]` bit 9:8: shareability ([`Shareability`]; `0b01` là reserved);
//! - `AF` bit 10: access flag — **bắt buộc 1** với leaf, thiếu thì mọi truy cập fault;
//! - `nG` bit 11: non-global — leaf **user** phải đặt để `TLBI ASIDE1` xoá được (bài học v1
//!   P0-1/r289: thiếu `nG` thì hai VSpace cùng VA thấy entry của nhau, QEMU xanh mà máy thật sai);
//! - `PXN` bit 53 / `UXN` bit 54: cấm thực thi ở EL1 / EL0. Kernel exec: `PXN=0, UXN=1`; user
//!   exec: `PXN=1, UXN=0`; không exec: cả hai bằng 1.
//!
//! # Quan hệ với `vifast-pte` (KT-164)
//!
//! Từ KT-164, trait [`PageTableFormat`] + [`Mmu`](vifast_pte::Mmu) và các kiểu đi kèm
//! ([`Perms`], [`MemAttr`], [`Shareability`], [`Descriptor`], [`Translation`](vifast_pte::Translation),
//! [`MapError`](vifast_pte::MapError)) nằm ở crate **dùng chung** `vifast-pte` (thiết kế
//! §358/§1101). Tệp này **chỉ còn impl** ([`Aarch64`] + `impl PageTableFormat for Aarch64`),
//! không định nghĩa lại trait — nợ N1 của KT-160 đã đóng. Các tên cũ vẫn được re-export ở đây để
//! `vifast_plat_aarch64::format::*` giữ nguyên đường dẫn.

pub use vifast_pte::{
    is_canonical_bits, Descriptor, MemAttr, PageTableFormat, Perms, Shareability,
};

/// Số mức bảng trang của AArch64 4 KiB granule.
pub const AARCH64_LEVELS: usize = 4;
/// Số bit offset trong trang (4 KiB).
pub const AARCH64_PAGE_BITS: u32 = 12;
/// Số bit chỉ số mỗi mức (512 entry).
pub const AARCH64_INDEX_BITS: u32 = 9;
/// Số bit VA **canonical** mà kernel dùng (D2-147).
pub const AARCH64_VA_BITS: u32 = 39;
/// Số bit VA **tối đa** của format 4 mức 4 KiB (thiết kế §541: 48 bit).
pub const AARCH64_MAX_VA_BITS: u32 = 48;
/// Số bit địa chỉ vật lý (PA) trong descriptor.
pub const AARCH64_PA_BITS: u32 = 48;
/// Cỡ một trang/bảng: 4 KiB.
pub const AARCH64_PAGE_BYTES: u64 = 1 << AARCH64_PAGE_BITS;
/// Số entry một bảng trang (`2^9 = 512`).
pub const AARCH64_ENTRIES: usize = 1 << AARCH64_INDEX_BITS;

/// Bit `V` — descriptor hợp lệ.
pub const DESC_VALID: u64 = 1 << 0;
/// Bit 1 — `1` với table (mức 0..2) và page (mức 3); `0` với block.
pub const DESC_TABLE_OR_PAGE: u64 = 1 << 1;
/// Vị trí `AttrIndx[2:0]` (bit 4:2).
pub const DESC_ATTR_SHIFT: u32 = 2;
/// Bit `NS` (non-secure) — bước 1 luôn 0 (EL1 non-secure, không dùng Secure world).
pub const DESC_NS: u64 = 1 << 5;
/// Bit `AP[1]` — `1` ⇒ EL0 (user) truy cập được.
pub const DESC_AP_USER: u64 = 1 << 6;
/// Bit `AP[2]` — `1` ⇒ chỉ đọc (read-only).
pub const DESC_AP_RO: u64 = 1 << 7;
/// Vị trí `SH[1:0]` (bit 9:8).
pub const DESC_SH_SHIFT: u32 = 8;
/// Bit `AF` — access flag, **bắt buộc 1** với leaf.
pub const DESC_AF: u64 = 1 << 10;
/// Bit `nG` — non-global (leaf user).
pub const DESC_NG: u64 = 1 << 11;
/// Vị trí địa chỉ vật lý trong descriptor (bit 12).
pub const DESC_ADDR_SHIFT: u32 = 12;
/// Mặt nạ địa chỉ vật lý 48-bit đã bỏ 12 bit offset.
pub const DESC_ADDR_MASK: u64 = ((1u64 << AARCH64_PA_BITS) - 1) & !(AARCH64_PAGE_BYTES - 1);
/// Bit `PXN` — privileged execute-never (EL1).
pub const DESC_PXN: u64 = 1 << 53;
/// Bit `UXN` — unprivileged execute-never (EL0).
pub const DESC_UXN: u64 = 1 << 54;

/// Byte `MAIR_EL1` cho Device-nGnRnE (chỉ số 0).
pub const MAIR_DEVICE_NGNRNE: u64 = 0x00;
/// Byte `MAIR_EL1` cho Normal, write-back, read/write-allocate (chỉ số 1).
pub const MAIR_NORMAL_WB_RW_ALLOC: u64 = 0xFF;
/// Giá trị `MAIR_EL1` mà bước 2 sẽ nạp: byte 0 Device-nGnRnE, byte 1 Normal WB.
///
/// Bước 1 chỉ **dữ liệu**: hằng số này để test chốt "chỉ số MAIR mà leaf dùng có mặt trong
/// `MAIR_EL1` đã định nghĩa" — nếu ai đổi [`MemAttr`] mà quên `MAIR_EL1` thì test đỏ.
pub const MAIR_EL1: u64 = MAIR_DEVICE_NGNRNE | (MAIR_NORMAL_WB_RW_ALLOC << 8);

/// Chỉ số `AttrIndx` (bit 4:2 của descriptor) của một [`MemAttr`] — AArch64 dùng chỉ số này làm
/// byte trong `MAIR_EL1`.
///
/// `MemAttr` là kiểu **dùng chung** (`vifast-pte`); tên `mair_*` là cách AArch64 gọi nó, nên hàm
/// nằm ở đây chứ không ở crate dùng chung.
pub const fn mair_index(attr: MemAttr) -> u64 {
    attr.index()
}

/// Byte `MAIR_EL1` tương ứng với một [`MemAttr`] (để test đối chiếu).
pub const fn mair_byte(attr: MemAttr) -> u64 {
    (MAIR_EL1 >> (8 * attr.index())) & 0xFF
}

/// **`KT-420f`** — đối chiếu **descriptor leaf** với `MAIR_EL1` **thật** cho `MemAttr::Device`.
///
/// Trả **hai** số đo `(idx_ok, byte_ok)` thay vì một boolean: nơi in phải cho biết **cái nào**
/// sai (leaf chọn sai slot ≠ `MAIR_EL1` không có byte `Device-nGnRnE`), nếu không log "ok=0" sẽ
/// là câu trả lời không hành động được.
///
/// `idx_ok` = `AttrIndx` của leaf **đúng** slot của [`MemAttr::Device`]; `byte_ok` = byte
/// `MAIR_EL1` **ở slot mà leaf chọn** đúng `Device-nGnRnE` ([`MAIR_DEVICE_NGNRNE`]). Leaf chọn
/// slot Normal ⇒ `byte_ok = false` luôn (byte Normal là `0xFF`), đó là chủ ý: phép đo nói
/// "thuộc tính mà leaf **thật sự** dùng là Device", không chỉ "tồn tại một slot Device".
pub const fn mair_device_ok(leaf: u64, mair_el1: u64) -> (bool, bool) {
    let idx = Aarch64::leaf_mair_index(leaf);
    let idx_ok = idx == mair_index(MemAttr::Device);
    let byte_ok = ((mair_el1 >> (8 * (idx & 0b111))) & 0xFF) == MAIR_DEVICE_NGNRNE;
    (idx_ok, byte_ok)
}

/// Định dạng AArch64 VMSA 4 KiB granule, 4 mức, 39-bit VA canonical, 48-bit PA (D2-147).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Aarch64;

impl Aarch64 {
    /// Chỉ số entry của `va` tại `level` — `level` ngoài `0..4` trả `0` (hàm thuần, không panic).
    pub const fn index(va: u64, level: usize) -> usize {
        if level >= AARCH64_LEVELS {
            return 0;
        }
        let shift =
            AARCH64_PAGE_BITS + AARCH64_INDEX_BITS * (AARCH64_LEVELS as u32 - 1 - level as u32);
        ((va >> shift) & (AARCH64_ENTRIES as u64 - 1)) as usize
    }

    /// `va` canonical theo 39 bit: bit 38 chép vào bit 39..63.
    pub const fn is_canonical(va: u64) -> bool {
        is_canonical_bits(va, AARCH64_VA_BITS)
    }

    /// Cỡ vùng VA mà một entry ở `level` phủ (`level` ngoài dải ⇒ 0).
    pub const fn span(level: usize) -> u64 {
        if level >= AARCH64_LEVELS {
            return 0;
        }
        1u64 << (AARCH64_PAGE_BITS
            + AARCH64_INDEX_BITS * (AARCH64_LEVELS as u32 - 1 - level as u32))
    }

    /// Descriptor bảng trỏ tới `pa` (`V | bit1 | addr`).
    pub const fn encode_table(pa: u64) -> u64 {
        DESC_VALID | DESC_TABLE_OR_PAGE | (pa & DESC_ADDR_MASK)
    }

    /// Bit **thuộc tính chung** của leaf và block: `AF`, `AttrIndx`, `SH`, `AP`, `nG`,
    /// `PXN`/`UXN`. Tách ra để leaf và block **không** có hai bản sao của cùng bộ bit (KT-302).
    const fn encode_attrs(perms: Perms, attr: MemAttr, share: Shareability) -> u64 {
        let mut d = DESC_AF;
        d |= attr.index() << DESC_ATTR_SHIFT;
        d |= share.bits() << DESC_SH_SHIFT;
        if !perms.write {
            d |= DESC_AP_RO;
        }
        if perms.user {
            d |= DESC_AP_USER | DESC_NG;
        }
        if !(perms.exec && perms.user) {
            d |= DESC_UXN;
        }
        if !(perms.exec && !perms.user) {
            d |= DESC_PXN;
        }
        d
    }

    /// Descriptor lá 4 KiB.
    ///
    /// Bất biến **bắt buộc** (test `descriptor_bits_aarch64` chốt từng bit):
    /// - `AF = 1` — thiếu thì mọi truy cập fault;
    /// - `AP[2] = !write`, `AP[1] = user`;
    /// - `nG = user` — leaf user phải non-global;
    /// - `UXN = !(exec && user)`, `PXN = !(exec && !user)` — kernel exec chỉ ở EL1, user exec chỉ
    ///   ở EL0, không exec thì cấm cả hai;
    /// - `AttrIndx = attr`, `SH = share`.
    pub const fn encode_leaf(pa: u64, perms: Perms, attr: MemAttr, share: Shareability) -> u64 {
        DESC_VALID
            | DESC_TABLE_OR_PAGE
            | Aarch64::encode_attrs(perms, attr, share)
            | (pa & DESC_ADDR_MASK)
    }

    /// Descriptor **block** (superpage) ở `level` — `None` nếu mức ấy **không** có block.
    ///
    /// Với granule 4 KiB, AArch64 chỉ có block ở **mức 1** (1 GiB) và **mức 2** (2 MiB); mức 0
    /// (gốc) và mức 3 (lá) không có block. Bit 1 = 0 phân biệt block với table/page; các bit
    /// quyền/thuộc tính dùng **chung** [`Aarch64::encode_attrs`] với leaf.
    ///
    /// **KT-302**: ECAM PCIe 256 MiB map bằng 128 block 2 MiB ở mức 2 ⇒ một bảng mức 2 thay cho
    /// 128 bảng mức 3 (xem `PageTable::map_block`).
    pub const fn encode_block(
        level: usize,
        pa: u64,
        perms: Perms,
        attr: MemAttr,
        share: Shareability,
    ) -> Option<u64> {
        if level != 1 && level != 2 {
            return None;
        }
        Some(DESC_VALID | Aarch64::encode_attrs(perms, attr, share) | (pa & DESC_ADDR_MASK))
    }

    /// Cỡ **block** ở `level` — `Some(1 GiB)` mức 1, `Some(2 MiB)` mức 2, `None` mức khác.
    ///
    /// **KT-305**: đây là **một** nguồn hình học cho cả `map_block` (cỡ + căn lề) và
    /// `translate`/`unmap` (năng lực hiểu block). Trước KT-305 hình học block nằm rải trong
    /// `PageTable::map_block`; gom về đây để `block_span`/`encode_block`/`split_block` **không**
    /// lệch nhau (test `block_span_matches_encode_block` chốt).
    pub const fn block_span(level: usize) -> Option<u64> {
        if level != 1 && level != 2 {
            return None;
        }
        Some(Aarch64::span(level))
    }

    /// Mã hoá entry con thứ `index` khi **chia nhỏ** block ở `level` — KT-305.
    ///
    /// Mức 1 (1 GiB) → 512 **block** 2 MiB ở mức 2; mức 2 (2 MiB) → 512 **lá** 4 KiB ở mức 3.
    /// Quyền/thuộc tính/shareability **giải mã từ chính descriptor block** rồi mã hoá lại bằng
    /// [`Aarch64::encode_leaf`]/[`Aarch64::encode_block`] — không chép bit lạ (bit reserved của
    /// entry hỏng không được nhân bản vào 512 entry con).
    pub const fn split_block(entry: u64, level: usize, index: usize) -> Option<u64> {
        // Chỉ chia block ở mức **có** block (mức 0 và mức lá không có).
        if Aarch64::block_span(level).is_none() {
            return None;
        }
        let child_level = level + 1;
        if child_level >= AARCH64_LEVELS || index >= AARCH64_ENTRIES {
            return None;
        }
        let child_span = Aarch64::span(child_level);
        if child_span == 0 {
            return None;
        }
        let perms = decode_perms(entry);
        let Some(attr) = MemAttr::from_index((entry >> DESC_ATTR_SHIFT) & 0b111) else {
            return None;
        };
        let Some(share) = Shareability::from_bits(entry >> DESC_SH_SHIFT) else {
            return None;
        };
        let pa = (entry & DESC_ADDR_MASK) + (index as u64) * child_span;
        if child_level + 1 == AARCH64_LEVELS {
            Some(Aarch64::encode_leaf(pa, perms, attr, share))
        } else {
            Aarch64::encode_block(child_level, pa, perms, attr, share)
        }
    }

    /// Bóc descriptor tại `level` (0 = gốc, 3 = lá).
    pub const fn decode(entry: u64, level: usize) -> Descriptor {
        if entry & DESC_VALID == 0 {
            return Descriptor::Invalid;
        }
        let pa = entry & DESC_ADDR_MASK;
        let kind = entry & 0b11;
        if level >= AARCH64_LEVELS {
            return Descriptor::Reserved;
        }
        if level + 1 == AARCH64_LEVELS {
            // Mức lá: chỉ page descriptor (0b11) hợp lệ; 0b01/0b10 reserved.
            if kind == 0b11 {
                Descriptor::Leaf {
                    pa,
                    perms: decode_perms(entry),
                }
            } else {
                Descriptor::Reserved
            }
        } else if kind == 0b11 {
            Descriptor::Table { pa }
        } else if kind == 0b01 && level >= 1 {
            // Block 1 GiB (mức 1) / 2 MiB (mức 2); mức 0 không có block. Quyền của block dùng
            // **cùng** bộ bit với lá (`AP`/`UXN`/`PXN`) — KT-305 thêm `perms` để `translate`
            // trả quyền thật thay vì bịa.
            Descriptor::Block {
                pa,
                level,
                perms: decode_perms(entry),
            }
        } else {
            Descriptor::Reserved
        }
    }

    /// Chỉ số `MAIR` của một descriptor leaf.
    pub const fn leaf_mair_index(entry: u64) -> u64 {
        (entry >> DESC_ATTR_SHIFT) & 0b111
    }

    /// Shareability của một descriptor leaf (`None` nếu reserved).
    pub const fn leaf_shareability(entry: u64) -> Option<Shareability> {
        Shareability::from_bits(entry >> DESC_SH_SHIFT)
    }
}

/// Bóc quyền từ descriptor leaf (dùng chung cho [`Aarch64::decode`]).
const fn decode_perms(entry: u64) -> Perms {
    let user = entry & DESC_AP_USER != 0;
    let write = entry & DESC_AP_RO == 0;
    let exec = if user {
        entry & DESC_UXN == 0
    } else {
        entry & DESC_PXN == 0
    };
    Perms {
        read: true,
        write,
        exec,
        user,
    }
}

impl PageTableFormat for Aarch64 {
    const LEVELS: usize = AARCH64_LEVELS;
    const PAGE_BITS: u32 = AARCH64_PAGE_BITS;
    const INDEX_BITS: u32 = AARCH64_INDEX_BITS;
    const VA_BITS: u32 = AARCH64_VA_BITS;
    const PA_BITS: u32 = AARCH64_PA_BITS;
    const PAGE_BYTES: u64 = AARCH64_PAGE_BYTES;
    const ENTRIES: usize = AARCH64_ENTRIES;

    fn index(va: u64, level: usize) -> usize {
        Aarch64::index(va, level)
    }

    fn is_canonical(va: u64) -> bool {
        Aarch64::is_canonical(va)
    }

    fn encode_table(pa: u64) -> u64 {
        Aarch64::encode_table(pa)
    }

    fn encode_leaf(pa: u64, perms: Perms, attr: MemAttr, share: Shareability) -> u64 {
        Aarch64::encode_leaf(pa, perms, attr, share)
    }

    fn encode_block(
        level: usize,
        pa: u64,
        perms: Perms,
        attr: MemAttr,
        share: Shareability,
    ) -> Option<u64> {
        Aarch64::encode_block(level, pa, perms, attr, share)
    }

    fn block_span(level: usize) -> Option<u64> {
        Aarch64::block_span(level)
    }

    fn split_block(entry: u64, level: usize, index: usize) -> Option<u64> {
        Aarch64::split_block(entry, level, index)
    }

    fn decode(entry: u64, level: usize) -> Descriptor {
        Aarch64::decode(entry, level)
    }

    /// AArch64 **không có** bit `R` riêng: `AP[2]` chọn RW/RO, `AP[1]` chọn EL0/EL1, nên mọi lá
    /// hợp lệ đều **đọc được**. `read = false` là quyền **không biểu diễn được** ⇒ từ chối
    /// (`InvalidPerms`) thay vì lặng lẽ cấp quyền đọc.
    fn perms_valid(perms: Perms) -> bool {
        perms.read
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// **`KT-420f`** — `mair_device_ok` phải phân biệt **đúng ba** lớp sai: leaf chọn slot khác,
    /// `MAIR_EL1` không có byte Device ở slot leaf chọn, và ca dương (leaf Device + `MAIR_EL1`
    /// của ảnh). Đây là phép kiểm **host** cho logic mà `ecam::mair_probe` in ra trên QEMU.
    #[test]
    fn mair_device_ok_phan_biet_ba_lop_sai() {
        let device = Aarch64::encode_leaf(
            0x40_1000_0000,
            Perms::KERNEL_RW,
            MemAttr::Device,
            Shareability::Inner,
        );
        let normal = Aarch64::encode_leaf(
            0xC200_0000,
            Perms::KERNEL_RW,
            MemAttr::Normal,
            Shareability::Inner,
        );
        // Ca dương: leaf Device + `MAIR_EL1` thật của ảnh (byte 0 = 0x00, byte 1 = 0xFF).
        assert_eq!(Aarch64::leaf_mair_index(device), 0);
        assert_eq!(mair_device_ok(device, MAIR_EL1), (true, true));
        // Leaf Normal: chọn sai slot (1) và byte ở slot 1 là 0xFF ≠ 0x00 ⇒ **cả hai** sai.
        assert_eq!(Aarch64::leaf_mair_index(normal), 1);
        assert_eq!(mair_device_ok(normal, MAIR_EL1), (false, false));
        // `MAIR_EL1` đảo byte (Device ở slot 1): leaf Device đúng slot nhưng byte slot 0 ≠ 0x00.
        assert_eq!(mair_device_ok(device, 0x00FF), (true, false));
        // Hằng số mô tả trong doc phải khớp byte thật của `MAIR_EL1`.
        assert_eq!(mair_byte(MemAttr::Device), MAIR_DEVICE_NGNRNE);
        assert_eq!(mair_byte(MemAttr::Normal), MAIR_NORMAL_WB_RW_ALLOC);
        // `mair_index` đi theo `MemAttr::index` (một nguồn: `vifast-pte`).
        assert_eq!(mair_index(MemAttr::Device), MemAttr::Device.index());
        assert_eq!(mair_index(MemAttr::Normal), MemAttr::Normal.index());
    }
}
