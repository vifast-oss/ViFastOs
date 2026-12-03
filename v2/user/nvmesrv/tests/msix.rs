// SPDX-License-Identifier: MIT OR Apache-2.0
//! Host test của **MSI-X** (`vifast_nvmesrv::msix`) — hình học capability `0x11`, KHÔNG QEMU.
//!
//! Bảng vector nằm trong **BAR** (không phải config space) và có ba con số dễ sai: `table_size`
//! (11 bit), cỡ entry (16 B), `BIR` (BAR nào). Test ở đây khẳng định **từng byte** ghi ra BAR qua
//! `FakeMmio` — một lệch offset là đỏ ngay, không đợi `KT-423g`.
//!
//! **ĐỎ-TRƯỚC #1**: bản đầu của `MsixCap::table_size` che `TABLE_SIZE` bằng `0x3FF` (thiếu bit 10)
//! ⇒ bảng 2048 vector bị đọc thành 1024. Ca `parse_va_table_size_0x7ff` đỏ trước khi sửa; dấu vết
//! nằm ở comment `ĐỎ-TRƯỚC #1` trong `src/msix.rs`.

mod rig;

use vifast_nvmesrv::msix::{
    message_control, vector_control, BarOffset, MsixCap, MsixError, CAP_BYTES, CAP_ID, MAX_VECTORS,
    TABLE_ENTRY_BYTES,
};

use vifast_nvmesrv::bus::RegError;

use rig::{FakeMmio, Rig, BAR_BYTES, MSIX_PBA_OFFSET, MSIX_TABLE_OFFSET};

/// Dựng **khối 12 B** của capability MSI-X (như firmware ghi vào config space).
fn cap_bytes(vectors_minus_1: u16, table_offset: u32, bir: u8) -> [u8; CAP_BYTES] {
    let mut bytes = [0u8; CAP_BYTES];
    bytes[0] = CAP_ID;
    bytes[1] = 0x40; // next capability
    let control = (vectors_minus_1 & message_control::TABLE_SIZE) | message_control::ENABLE;
    bytes[2..4].copy_from_slice(&control.to_le_bytes());
    let table = (table_offset & !0x7) | (u32::from(bir) & 0x7);
    bytes[4..8].copy_from_slice(&table.to_le_bytes());
    bytes[8..12].copy_from_slice(&(MSIX_PBA_OFFSET & !0x7).to_le_bytes());
    bytes
}

/// Capability mẫu: 4 vector, bảng ở `0x2000` của BAR0, PBA ở `0x3000`.
fn sample_cap() -> MsixCap {
    MsixCap::parse(&cap_bytes(3, MSIX_TABLE_OFFSET, 0)).expect("cap")
}

/// Đọc `u32` little-endian tại offset trong BAR (test đọc thẳng bytes — không qua thanh ghi).
fn bar_u32(rig: &Rig, off: usize) -> u32 {
    let bar = rig.bar.borrow();
    u32::from_le_bytes([bar[off], bar[off + 1], bar[off + 2], bar[off + 3]])
}

// ---------------------------------------------------------------------------------------------
// Parse + table_size
// ---------------------------------------------------------------------------------------------

/// **ĐỎ-TRƯỚC #1** — `table_size = (vector_control & 0x7FF) + 1`; mask thiếu bit 10 (0x3FF) cho
/// 1024 thay vì 2048.
#[test]
fn parse_va_table_size_0x7ff() {
    let cap = MsixCap::parse(&cap_bytes(0x7FF, MSIX_TABLE_OFFSET, 0)).expect("cap 2048");
    assert_eq!(cap.table_size_raw(), 0x7FF);
    assert_eq!(cap.table_size(), MAX_VECTORS, "0x7FF + 1 = 2048 vector");
    assert!(cap.enabled());
    assert!(!cap.function_masked());
    assert_eq!(cap.next, 0x40);
    assert_eq!(cap.table.offset, MSIX_TABLE_OFFSET);
    assert_eq!(cap.table.bir, 0);
    assert_eq!(cap.pba.offset, MSIX_PBA_OFFSET);

    let one = MsixCap::parse(&cap_bytes(0, MSIX_TABLE_OFFSET, 0)).expect("cap 1");
    assert_eq!(one.table_size(), 1);
    let four = MsixCap::parse(&cap_bytes(3, MSIX_TABLE_OFFSET, 0)).expect("cap 4");
    assert_eq!(four.table_size(), 4);
}

/// Không có capability ⇒ [`MsixError::Missing`] (khác "có nhưng hỏng"); khối ngắn ⇒ `Truncated`;
/// encode/parse là roundtrip **byte** (rig giả dựng config space bằng chính hàm này).
#[test]
fn khong_co_capability_va_roundtrip() {
    let mut absent = cap_bytes(3, MSIX_TABLE_OFFSET, 0);
    absent[0] = 0x10; // MSI thường, không phải MSI-X
    assert_eq!(MsixCap::parse(&absent).err(), Some(MsixError::Missing));
    assert_eq!(
        MsixCap::parse(&[0x11u8; 11]).err(),
        Some(MsixError::Truncated)
    );

    let cap = sample_cap();
    assert_eq!(MsixCap::parse(&cap.encode()).expect("roundtrip"), cap);
    assert_eq!(MsixError::Missing.name(), "Missing");
    assert_eq!(MsixError::TableOutsideBar.name(), "TableOutsideBar");
    // `BIR` nằm ở 3 bit thấp của trường offset (không phải bit của offset).
    assert_eq!(
        BarOffset::from_raw(0x2083),
        BarOffset {
            offset: 0x2080,
            bir: 3
        }
    );
    assert_eq!(BarOffset::from_raw(0x2083).to_raw(), 0x2083);
}

/// Bit `ENABLE`/`FUNCTION_MASK` của `Message Control` — bật/tắt mà **không** đụng `TABLE_SIZE`.
#[test]
fn enable_va_function_mask_bits() {
    let cap = sample_cap();
    assert_eq!(cap.control_with(true, false), 0x8003);
    assert_eq!(cap.control_with(false, false), 0x0003);
    assert_eq!(cap.control_with(true, true), 0xC003);
    let mut bytes = sample_cap().encode();
    bytes[2..4].copy_from_slice(&0xC003u16.to_le_bytes());
    let masked = MsixCap::parse(&bytes).expect("masked");
    assert!(masked.enabled() && masked.function_masked());
    assert_eq!(masked.table_size(), 4, "mask không đổi table_size");
}

// ---------------------------------------------------------------------------------------------
// Hình học + chương trình vector
// ---------------------------------------------------------------------------------------------

/// Entry `n` ở `table.offset + n × 16`; vector ngoài bảng/`BIR != 0`/vượt BAR đều **có tên**.
#[test]
fn entry_offset_va_check_hinh_hoc() {
    let cap = sample_cap();
    assert_eq!(cap.entry_offset(0), Some(MSIX_TABLE_OFFSET as usize));
    assert_eq!(
        cap.entry_offset(3),
        Some(MSIX_TABLE_OFFSET as usize + 3 * TABLE_ENTRY_BYTES)
    );
    assert_eq!(cap.check(3, BAR_BYTES), Ok(0x2030));
    assert_eq!(
        cap.check(4, BAR_BYTES).err(),
        Some(MsixError::VectorOutOfRange)
    );

    let mut other_bar = cap;
    other_bar.table.bir = 1;
    assert_eq!(
        other_bar.check(0, BAR_BYTES).err(),
        Some(MsixError::BirUnsupported)
    );
    // Bảng ở 0x2000 + 16 B ⇒ BAR 0x2008 không chứa nổi entry đầu.
    assert_eq!(cap.check(0, 0x2008).err(), Some(MsixError::TableOutsideBar));
    assert_eq!(MsixError::VectorOutOfRange.name(), "VectorOutOfRange");
}

/// `program(vector, addr, data)` ghi **đúng** 4 DWORD vào entry: addr lo/hi, data, control = 0.
#[test]
fn program_ghi_dung_4_dword() {
    let rig = Rig::healthy();
    let mmio: FakeMmio = rig.mmio();
    let cap = sample_cap();
    let at = cap
        .program(&mmio, BAR_BYTES, 2, 0xFEED_F000, 0x0042)
        .expect("program");
    assert_eq!(at, 0x2020);
    assert_eq!(bar_u32(&rig, 0x2020), 0xFEED_F000, "Message Address Low");
    assert_eq!(bar_u32(&rig, 0x2024), 0, "Message Address High");
    assert_eq!(bar_u32(&rig, 0x2028), 0x0042, "Message Data");
    assert_eq!(bar_u32(&rig, 0x202C), 0, "Vector Control = 0 (bỏ mask)");
    assert_eq!(cap.masked(&mmio, BAR_BYTES, 2), Ok(false));
    assert_eq!(mmio.faults(), 0, "không có truy cập ngoài BAR");
}

/// Ca âm tham số: vector ngoài bảng, địa chỉ message lệch 4 B, bảng ngoài BAR.
#[test]
fn program_ca_am_tham_so() {
    let rig = Rig::healthy();
    let mmio: FakeMmio = rig.mmio();
    let cap = sample_cap();
    assert_eq!(
        cap.program(&mmio, BAR_BYTES, 4, 0xFEED_F000, 0).err(),
        Some(MsixError::VectorOutOfRange)
    );
    assert_eq!(
        cap.program(&mmio, BAR_BYTES, 0, 0xFEED_F002, 0).err(),
        Some(MsixError::AddressAlignment),
        "bits 1:0 của Message Address là reserved"
    );
    assert_eq!(
        cap.program(&mmio, 0x1000, 0, 0xFEED_F000, 0).err(),
        Some(MsixError::TableOutsideBar)
    );
    // Cửa sổ BAR **ngắn** hơn `bar_bytes` khai báo (dữ liệu hỏng) ⇒ `MmioRegion` từ chối; lỗi bọc
    // nguyên `RegError` (không nuốt thành 0).
    let model = rig::Model::healthy();
    let shared = std::rc::Rc::new(std::cell::RefCell::new(model));
    let short_bar = std::rc::Rc::new(std::cell::RefCell::new(vec![0u8; 0x100]));
    let faults = std::rc::Rc::new(std::cell::Cell::new(0));
    let short = FakeMmio::new(shared, short_bar, faults);
    assert_eq!(
        cap.masked(&short, BAR_BYTES, 0).err(),
        Some(MsixError::Register(RegError::OutOfWindow))
    );
}

/// Mask/unmask và `mask_all` — mask là bit 0 của `vector_control`, phần reserved phải 0.
#[test]
fn mask_unmask_all_va_pending() {
    let rig = Rig::healthy();
    let mmio = rig.mmio();
    let cap = sample_cap();
    cap.mask(&mmio, BAR_BYTES, 1).expect("mask");
    assert_eq!(bar_u32(&rig, 0x2010 + 12), vector_control::MASK);
    assert_eq!(cap.masked(&mmio, BAR_BYTES, 1), Ok(true));
    cap.unmask(&mmio, BAR_BYTES, 1).expect("unmask");
    assert_eq!(cap.masked(&mmio, BAR_BYTES, 1), Ok(false));

    cap.mask_all(&mmio, BAR_BYTES).expect("mask all");
    for vector in 0..cap.table_size() {
        assert_eq!(cap.masked(&mmio, BAR_BYTES, vector), Ok(true));
    }

    // PBA: bảng 64 vector ⇒ vector 33 nằm ở word 1 (`0x3000 + 4`), bit 1.
    let big = MsixCap::parse(&cap_bytes(63, MSIX_TABLE_OFFSET, 0)).expect("cap 64");
    assert_eq!(big.table_size(), 64);
    {
        let mut bar = rig.bar.borrow_mut();
        bar[MSIX_PBA_OFFSET as usize + 4] |= 0b10;
    }
    assert_eq!(big.pending(&mmio, BAR_BYTES, 33), Ok(true));
    assert_eq!(big.pending(&mmio, BAR_BYTES, 32), Ok(false));
    assert_eq!(
        big.pending(&mmio, BAR_BYTES, 64).err(),
        Some(MsixError::VectorOutOfRange)
    );
    assert_eq!(
        big.pending(&mmio, 0x3002, 0),
        Err(MsixError::TableOutsideBar)
    );
}
