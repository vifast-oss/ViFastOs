// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-423b`** (`D2-271`/`D2-274`/`D2-275` R2, W9b-1) — **MSI-X** (PCI capability `0x11`) cho
//! controller NVMe, phần **thuần** (0 `unsafe`).
//!
//! # Vì sao cần bảng MSI-X ở lớp giao thức
//!
//! Ảnh sản phẩm `rv` chạy driver theo **poll** (`D2-275` Q5 #2) nên `KT-423b` **chưa** cần ngắt
//! để đọc/ghi block. Nhưng hợp đồng phần cứng của NVMe trên PCIe là: muốn `CreateIOCQ` với
//! `IEN = 1` thì phải có vector hợp lệ, và `GetMsi` (`KT-419c`) chỉ trả **số vector** —
//! *chương trình bảng* (địa chỉ message + data + mask từng vector) vẫn là việc của driver. Bảng
//! đó nằm trong **BAR** (không phải config space) và có **hình học** dễ sai: `table_size` là
//! trường 11 bit, mỗi entry 16 B, `BIR` chọn BAR, bit mask ở `vector_control[0]`.
//!
//! Tách thành tệp riêng để mọi con số hình học kiểm được **trên host** với `FakeMmio`: ca âm
//! "vector vượt `table_size`" và "table rơi ra ngoài BAR" không thể chờ QEMU (`KT-423g`).
//!
//! # Bố cục capability (PCI Local Bus Spec 3.0 §6.8.2, Figure 6-11)
//!
//! ```text
//! byte 0      Capability ID (0x11)
//! byte 1      Next Capability Pointer
//! byte 2..4   Message Control (u16): ENABLE[15] | FUNCTION_MASK[14] | TABLE_SIZE[10:0]
//! byte 4..8   Table Offset (u32): OFFSET[31:3] | BIR[2:0]
//! byte 8..12  PBA Offset   (u32): OFFSET[31:3] | BIR[2:0]
//! ```
//!
//! # Bố cục một entry (16 B, §6.8.2.3)
//!
//! ```text
//! +0  Message Address Low  (u32)
//! +4  Message Address High (u32)
//! +8  Message Data         (u32)
//! +12 Vector Control       (u32): MASK[0], phần còn lại reserved = 0
//! ```
//!
//! # Fail-closed
//!
//! * Không có capability, block ngắn, `BIR != 0` (driver chỉ map BAR0), vector ngoài bảng, địa
//!   chỉ message lệch 4 B, hoặc table vượt cỡ BAR ⇒ **lỗi có tên** ([`MsixError`]); không "đoán
//!   vector", không ghi vào chỗ khác.
//! * Mọi truy cập đi qua [`crate::bus::Regs`] nên `MmioRegion` kiểm biên **trước** mỗi lần chạm;
//!   `RegError` được bọc nguyên trong [`MsixError::Register`] (không nuốt).
#![forbid(unsafe_code)]

use crate::bus::{RegError, Regs};

/// Capability ID của MSI-X (PCI Local Bus 3.0).
pub const CAP_ID: u8 = 0x11;
/// Cỡ khối capability MSI-X (12 B).
pub const CAP_BYTES: usize = 12;
/// Cỡ **một** entry trong bảng MSI-X (16 B).
pub const TABLE_ENTRY_BYTES: usize = 16;
/// Cỡ tối đa của bảng MSI-X (2048 entry — `TABLE_SIZE` 11 bit).
pub const MAX_VECTORS: u16 = 2048;

/// Bit của `Message Control`.
pub mod message_control {
    /// `MSI-X Enable` — bật chức năng MSI-X.
    pub const ENABLE: u16 = 1 << 15;
    /// `Function Mask` — che **mọi** vector của function.
    pub const FUNCTION_MASK: u16 = 1 << 14;
    /// `Table Size` — số vector **trừ 1** (**11 bit**, `0x7FF`).
    ///
    /// # ĐỎ-TRƯỚC #1 (đã sửa)
    ///
    /// Bản đầu che bằng `0x3FF` (thiếu bit 10) ⇒ bảng 2048 vector bị đọc thành **1024**, và
    /// `program(vector >= 1024)` sẽ trả `VectorOutOfRange` **oan** trên controller thật. Ca
    /// `parse_va_table_size_0x7ff` (`tests/msix.rs`) đỏ trước khi sửa: `left: 1023, right: 2047`.
    pub const TABLE_SIZE: u16 = 0x07FF;
}

/// Bit của `Vector Control` (trong bảng).
pub mod vector_control {
    /// `Mask` — che **một** vector (1 = che).
    pub const MASK: u32 = 1 << 0;
    /// Các bit reserved — phải ghi `0`.
    pub const RESERVED: u32 = !MASK;
}

/// Lỗi của lớp MSI-X — mỗi biến thể là một bất biến hình học bị vi phạm.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MsixError {
    /// Không có capability `0x11` (byte đầu khác `0x11`) — controller không hỗ trợ MSI-X.
    Missing,
    /// Khối capability ngắn hơn [`CAP_BYTES`].
    Truncated,
    /// `vector >= table_size` — không có entry đó.
    VectorOutOfRange,
    /// `Table BIR != 0`: bảng nằm ở BAR khác BAR0 mà driver **không** map ⇒ fail-closed.
    BirUnsupported,
    /// `[entry_off, entry_off + 16)` vượt cỡ BAR đã map — địa chỉ bảng hỏng.
    TableOutsideBar,
    /// Message address không căn 4 B (MSI-X §6.8.2.3: bits `1:0` của địa chỉ là reserved = 0).
    AddressAlignment,
    /// Truy cập MMIO bị `MmioRegion` từ chối (biên/căn lề).
    Register(RegError),
}

impl MsixError {
    /// Tên để in evidence (`D2-102`: in **tên**, không in số trần).
    pub const fn name(self) -> &'static str {
        match self {
            MsixError::Missing => "Missing",
            MsixError::Truncated => "Truncated",
            MsixError::VectorOutOfRange => "VectorOutOfRange",
            MsixError::BirUnsupported => "BirUnsupported",
            MsixError::TableOutsideBar => "TableOutsideBar",
            MsixError::AddressAlignment => "AddressAlignment",
            MsixError::Register(_) => "Register",
        }
    }
}

/// `BIR + offset` của bảng/PBA trong không gian BAR (`Table Offset`/`PBA Offset` của capability).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BarOffset {
    /// Offset trong BAR (bit 2:0 của thanh ghi là `BIR`, `offset` ở đây đã **bỏ** 3 bit đó nên
    /// luôn căn 8 B — đúng đặc tả).
    pub offset: u32,
    /// Base Index Register — chỉ số BAR chứa bảng (`0` = BAR0).
    pub bir: u8,
}

impl BarOffset {
    /// Giải mã trường `u32` của capability: `OFFSET[31:3] | BIR[2:0]`.
    pub const fn from_raw(raw: u32) -> Self {
        Self {
            offset: raw & !0x7,
            bir: (raw & 0x7) as u8,
        }
    }

    /// Mã hoá lại trường `u32` (dùng cho test dựng config space giả).
    pub const fn to_raw(self) -> u32 {
        (self.offset & !0x7) | (self.bir as u32 & 0x7)
    }
}

/// Capability **MSI-X** đã giải mã.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MsixCap {
    /// `Next Capability Pointer` (byte 1) — giữ để caller đi tiếp danh sách capability.
    pub next: u8,
    /// `Message Control` (byte 2..4).
    pub control: u16,
    /// Bảng vector (byte 4..8).
    pub table: BarOffset,
    /// Pending Bit Array (byte 8..12).
    pub pba: BarOffset,
}

impl MsixCap {
    /// Giải mã khối 12 B của capability; `Err(Missing)` khi byte đầu không phải `0x11`
    /// (điểm khác biệt **quan trọng** với "không đọc được": driver phân biệt "không có MSI-X"
    /// với "có nhưng hỏng").
    pub fn parse(bytes: &[u8]) -> Result<Self, MsixError> {
        if bytes.len() < CAP_BYTES {
            return Err(MsixError::Truncated);
        }
        if bytes[0] != CAP_ID {
            return Err(MsixError::Missing);
        }
        let control = u16::from_le_bytes([bytes[2], bytes[3]]);
        let table =
            BarOffset::from_raw(u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]));
        let pba = BarOffset::from_raw(u32::from_le_bytes([
            bytes[8], bytes[9], bytes[10], bytes[11],
        ]));
        Ok(Self {
            next: bytes[1],
            control,
            table,
            pba,
        })
    }

    /// Mã hoá lại 12 B (rig giả dựng config space; cũng là hợp đồng roundtrip của test).
    pub fn encode(self) -> [u8; CAP_BYTES] {
        let mut out = [0u8; CAP_BYTES];
        out[0] = CAP_ID;
        out[1] = self.next;
        out[2..4].copy_from_slice(&self.control.to_le_bytes());
        out[4..8].copy_from_slice(&self.table.to_raw().to_le_bytes());
        out[8..12].copy_from_slice(&self.pba.to_raw().to_le_bytes());
        out
    }

    /// `TABLE_SIZE[10:0]` — số vector **trừ 1** (0 ⇒ 1 vector, 2047 ⇒ 2048 vector).
    pub const fn table_size_raw(self) -> u16 {
        self.control & message_control::TABLE_SIZE
    }

    /// Số vector **thật** của bảng (`TABLE_SIZE + 1`).
    pub const fn table_size(self) -> u16 {
        self.table_size_raw().wrapping_add(1)
    }

    /// `MSI-X Enable` đang bật?
    pub const fn enabled(self) -> bool {
        self.control & message_control::ENABLE != 0
    }

    /// `Function Mask` đang bật (che **mọi** vector)?
    pub const fn function_masked(self) -> bool {
        self.control & message_control::FUNCTION_MASK != 0
    }

    /// `Message Control` sau khi đặt `ENABLE`/`FUNCTION_MASK` (caller ghi vào config space —
    /// config space **không** phải MMIO nên không đi qua [`Regs`]).
    pub const fn control_with(self, enable: bool, function_mask: bool) -> u16 {
        let mut value = self.control & !(message_control::ENABLE | message_control::FUNCTION_MASK);
        if enable {
            value |= message_control::ENABLE;
        }
        if function_mask {
            value |= message_control::FUNCTION_MASK;
        }
        value
    }

    /// Offset **byte** của entry `vector` trong BAR đã map (đã tính `table.offset`).
    pub const fn entry_offset(self, vector: u16) -> Option<usize> {
        let index = vector as usize;
        match index.checked_mul(TABLE_ENTRY_BYTES) {
            Some(base) => base.checked_add(self.table.offset as usize),
            None => None,
        }
    }

    /// Kiểm hình học **trước** khi chạm BAR: vector trong bảng, `BIR == 0`, entry nằm trong BAR.
    pub fn check(self, vector: u16, bar_bytes: usize) -> Result<usize, MsixError> {
        if vector >= self.table_size() {
            return Err(MsixError::VectorOutOfRange);
        }
        if self.table.bir != 0 {
            return Err(MsixError::BirUnsupported);
        }
        let at = self
            .entry_offset(vector)
            .ok_or(MsixError::VectorOutOfRange)?;
        let end = at
            .checked_add(TABLE_ENTRY_BYTES)
            .ok_or(MsixError::TableOutsideBar)?;
        if end > bar_bytes {
            return Err(MsixError::TableOutsideBar);
        }
        Ok(at)
    }

    /// Chương trình **một** vector: ghi `msg_addr` (lo/hi), `msg_data`, rồi `vector_control = 0`
    /// (**bỏ** mask để vector bắn được).
    ///
    /// `bar_bytes` là cỡ cửa sổ BAR0 mà caller đã map — kiểm **trước** khi ghi để lỗi hình học
    /// không phụ thuộc việc `MmioRegion` có từ chối hay không (hai lớp kiểm độc lập).
    pub fn program<R: Regs>(
        self,
        regs: &R,
        bar_bytes: usize,
        vector: u16,
        message_address: u64,
        message_data: u32,
    ) -> Result<usize, MsixError> {
        let at = self.check(vector, bar_bytes)?;
        if message_address & 0x3 != 0 {
            return Err(MsixError::AddressAlignment);
        }
        regs.write32(at, message_address as u32)
            .map_err(MsixError::Register)?;
        regs.write32(at + 4, (message_address >> 32) as u32)
            .map_err(MsixError::Register)?;
        regs.write32(at + 8, message_data)
            .map_err(MsixError::Register)?;
        regs.write32(at + 12, 0).map_err(MsixError::Register)?;
        Ok(at)
    }

    /// Che **một** vector (`vector_control[0] = 1`).
    pub fn mask<R: Regs>(self, regs: &R, bar_bytes: usize, vector: u16) -> Result<(), MsixError> {
        let at = self.check(vector, bar_bytes)?;
        regs.write32(at + 12, vector_control::MASK)
            .map_err(MsixError::Register)
    }

    /// Bỏ che **một** vector (`vector_control = 0`).
    pub fn unmask<R: Regs>(self, regs: &R, bar_bytes: usize, vector: u16) -> Result<(), MsixError> {
        let at = self.check(vector, bar_bytes)?;
        regs.write32(at + 12, 0).map_err(MsixError::Register)
    }

    /// `true` ⇔ vector đang bị che (`vector_control[0] == 1`).
    pub fn masked<R: Regs>(
        self,
        regs: &R,
        bar_bytes: usize,
        vector: u16,
    ) -> Result<bool, MsixError> {
        let at = self.check(vector, bar_bytes)?;
        let control = regs.read32(at + 12).map_err(MsixError::Register)?;
        Ok(control & vector_control::MASK != 0)
    }

    /// `true` ⇔ PBA đang báo vector có interrupt **chưa được phục vụ**.
    ///
    /// PBA là mảng bit, mỗi `u32` chứa 32 vector: `at = pba.offset + (vector/32)*4`, bit
    /// `vector % 32`. Bảng PBA nằm cùng BAR với bảng vector (cùng `BIR`).
    pub fn pending<R: Regs>(
        self,
        regs: &R,
        bar_bytes: usize,
        vector: u16,
    ) -> Result<bool, MsixError> {
        if vector >= self.table_size() {
            return Err(MsixError::VectorOutOfRange);
        }
        if self.pba.bir != 0 {
            return Err(MsixError::BirUnsupported);
        }
        let word = self.pba.offset as usize + (vector as usize / 32) * 4;
        let inside = match word.checked_add(4) {
            Some(end) => end <= bar_bytes,
            None => false,
        };
        if !inside {
            return Err(MsixError::TableOutsideBar);
        }
        let value = regs.read32(word).map_err(MsixError::Register)?;
        Ok(value & (1u32 << (vector % 32)) != 0)
    }

    /// Che **mọi** vector của bảng (đọc `table_size` từ chính capability — không đoán số).
    pub fn mask_all<R: Regs>(self, regs: &R, bar_bytes: usize) -> Result<(), MsixError> {
        let mut vector = 0u16;
        while vector < self.table_size() {
            self.mask(regs, bar_bytes, vector)?;
            vector += 1;
        }
        Ok(())
    }
}
