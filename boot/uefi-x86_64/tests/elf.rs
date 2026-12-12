// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-461** — test host của parser ELF64 + bố cục protocol UEFI mới (nạp kernel từ ESP).
//!
//! Không cần QEMU: dựng header ELF64 tổng hợp và khẳng định **từng mã lỗi có tên**. Đây là tầng
//! bắt lỗi rẻ nhất trước khi chạy OVMF; phép kiểm nhảy kernel thật nằm ở `run.sh`.

use core::mem::{offset_of, size_of};

use vifast_boot_uefi::efi::{
    FileInfoHeader, FileProtocol, LoadedImageProtocol, SimpleFileSystemProtocol, FILE_INFO_GUID,
    LOADED_IMAGE_PROTOCOL_GUID, SIMPLE_FILE_SYSTEM_PROTOCOL_GUID,
};
use vifast_boot_uefi::elf::{self, ElfError};
use vifast_boot_uefi::loader;

// ---------------------------------------------------------------- dựng ELF64 tổng hợp

fn w16(v: &mut [u8], off: usize, x: u16) {
    v[off..off + 2].copy_from_slice(&x.to_le_bytes());
}
fn w32(v: &mut [u8], off: usize, x: u32) {
    v[off..off + 4].copy_from_slice(&x.to_le_bytes());
}
fn w64(v: &mut [u8], off: usize, x: u64) {
    v[off..off + 8].copy_from_slice(&x.to_le_bytes());
}

/// Một program header: `(p_type, p_offset, p_paddr, p_filesz, p_memsz)`; `p_vaddr = p_paddr`.
type Ph = (u32, u64, u64, u64, u64);

/// Dựng tệp ELF64 với `phdrs` tại `e_phoff = 64`, dữ liệu segment đặt ở `p_offset` (đệm 0).
fn build(machine: u16, etype: u16, entry: u64, phdrs: &[Ph], file_len: usize) -> Vec<u8> {
    let mut v = vec![0u8; file_len.max(64 + phdrs.len() * 56)];
    v[0..4].copy_from_slice(b"\x7fELF");
    v[4] = 2; // ELFCLASS64
    v[5] = 1; // ELFDATA2LSB
    v[6] = 1; // EV_CURRENT
    w16(&mut v, 16, etype);
    w16(&mut v, 18, machine);
    w32(&mut v, 20, 1); // e_version
    w64(&mut v, 24, entry);
    w64(&mut v, 32, 64); // e_phoff
    w16(&mut v, 52, 64); // e_ehsize
    w16(&mut v, 54, 56); // e_phentsize
    w16(&mut v, 56, phdrs.len() as u16);
    w16(&mut v, 58, 64);
    for (i, &(ty, off, paddr, filesz, memsz)) in phdrs.iter().enumerate() {
        let b = 64 + i * 56;
        w32(&mut v, b, ty);
        w32(&mut v, b + 4, 0x5); // R|X
        w64(&mut v, b + 8, off);
        w64(&mut v, b + 16, paddr); // p_vaddr
        w64(&mut v, b + 24, paddr); // p_paddr (identity)
        w64(&mut v, b + 32, filesz);
        w64(&mut v, b + 40, memsz);
        w64(&mut v, b + 48, 0x1000);
    }
    v
}

/// Ảnh hợp lệ tối thiểu: một `PT_LOAD` tại `0x40_0000`, entry bên trong.
fn valid() -> Vec<u8> {
    build(
        62,
        2,
        0x40_0000 + 0x20,
        &[(1, 0x1000, 0x40_0000, 0x100, 0x200)],
        0x1200,
    )
}

// ---------------------------------------------------------------- parser

#[test]
fn valid_image_parses_with_identity_segments() {
    let img = elf::parse(&valid()).expect("ảnh hợp lệ phải parse được");
    assert_eq!(img.entry, 0x40_0020);
    assert_eq!(img.n_segments, 1);
    let seg = img.segments()[0];
    assert_eq!(seg.paddr, 0x40_0000);
    assert_eq!(seg.offset, 0x1000);
    assert_eq!(seg.filesz, 0x100);
    assert_eq!(seg.memsz, 0x200);
    assert_eq!(img.load_pa, 0x40_0000);
    assert_eq!(img.span_bytes, 0x200);
}

#[test]
fn segments_are_sorted_by_paddr() {
    // Hai segment hợp lệ (không chồng trang) nhưng **ngược** thứ tự trong bảng.
    let mut f = build(
        62,
        2,
        0x40_0000,
        &[
            (1, 0x2000, 0x40_2000, 0x10, 0x10),
            (1, 0x1000, 0x40_0000, 0x10, 0x10),
        ],
        0x2100,
    );
    // Đặt entry vào segment thấp để không phụ thuộc thứ tự bảng.
    w64(&mut f, 24, 0x40_0008);
    let img = elf::parse(&f).expect("ảnh 2 segment hợp lệ");
    assert_eq!(img.n_segments, 2);
    assert_eq!(img.segments()[0].paddr, 0x40_0000);
    assert_eq!(img.segments()[1].paddr, 0x40_2000);
    assert_eq!(img.entry, 0x40_0008);
}

#[test]
fn rejects_wrong_machine_with_named_error() {
    let f = build(
        0xb7,
        2,
        0x40_0000,
        &[(1, 0x1000, 0x40_0000, 0x10, 0x10)],
        0x1100,
    );
    assert_eq!(elf::parse(&f).unwrap_err(), ElfError::BadMachine);
    assert_eq!(ElfError::BadMachine.name(), "elf-machine");
}

#[test]
fn rejects_non_elf_and_wrong_class() {
    let mut f = valid();
    f[0] = b'X';
    assert_eq!(elf::parse(&f).unwrap_err(), ElfError::NotElf);
    let mut f = valid();
    f[4] = 1; // ELFCLASS32
    assert_eq!(elf::parse(&f).unwrap_err(), ElfError::UnsupportedClass);
    let mut f = valid();
    f[5] = 2; // big-endian
    assert_eq!(elf::parse(&f).unwrap_err(), ElfError::UnsupportedClass);
}

#[test]
fn rejects_relocatable_and_dynamic_images() {
    let f = build(
        62,
        3,
        0x40_0000,
        &[(1, 0x1000, 0x40_0000, 0x10, 0x10)],
        0x1100,
    );
    assert_eq!(elf::parse(&f).unwrap_err(), ElfError::NotExecutable);
    let f = build(
        62,
        2,
        0x40_0000,
        &[
            (1, 0x1000, 0x40_0000, 0x10, 0x10),
            (2, 0x2000, 0x40_2000, 0x10, 0x10), // PT_DYNAMIC
        ],
        0x2100,
    );
    assert_eq!(elf::parse(&f).unwrap_err(), ElfError::Dynamic);
    assert_eq!(ElfError::Dynamic.name(), "elf-dynamic");
}

#[test]
fn rejects_entry_outside_all_segments() {
    let f = build(
        62,
        2,
        0x50_0000,
        &[(1, 0x1000, 0x40_0000, 0x10, 0x10)],
        0x1100,
    );
    assert_eq!(elf::parse(&f).unwrap_err(), ElfError::EntryOutside);
}

#[test]
fn rejects_segment_past_end_of_file() {
    let f = build(
        62,
        2,
        0x40_0000,
        &[(1, 0x1000, 0x40_0000, 0x400, 0x400)],
        0x1100,
    );
    assert_eq!(elf::parse(&f).unwrap_err(), ElfError::SegmentOutOfFile);
}

#[test]
fn rejects_non_identity_or_unaligned_paddr() {
    // p_vaddr != p_paddr (không identity).
    let mut f = build(
        62,
        2,
        0x40_0000,
        &[(1, 0x1000, 0x40_0000, 0x10, 0x10)],
        0x1100,
    );
    w64(&mut f, 64 + 16, 0x40_0000 + 0x1000);
    assert_eq!(elf::parse(&f).unwrap_err(), ElfError::BadSegment);
    // p_paddr lệch trang.
    let mut f = build(
        62,
        2,
        0x40_0000,
        &[(1, 0x1000, 0x40_0800, 0x10, 0x10)],
        0x1100,
    );
    w64(&mut f, 64 + 16, 0x40_0800);
    assert_eq!(elf::parse(&f).unwrap_err(), ElfError::BadSegment);
    // p_paddr dưới ngưỡng an toàn.
    let f = build(62, 2, 0x8000, &[(1, 0x1000, 0x8000, 0x10, 0x10)], 0x1100);
    assert_eq!(elf::parse(&f).unwrap_err(), ElfError::BadSegment);
    // `p_paddr + p_memsz` tràn u64 (không được cấp trang / không được gói entry).
    let huge = u64::MAX - 0x1000;
    let f = build(62, 2, huge, &[(1, 0x1000, huge, 0x10, 0x2000)], 0x1100);
    assert_eq!(elf::parse(&f).unwrap_err(), ElfError::BadSegment);
}

#[test]
fn rejects_overlapping_segments_at_page_granularity() {
    // Segment đầu phủ tới 0x401800 ⇒ tròn trang 0x402000; segment sau bắt đầu 0x401000 ⇒
    // chung trang với phần đuôi ⇒ loader cấp trùng trang (phải bị từ chối).
    let f = build(
        62,
        2,
        0x40_0000,
        &[
            (1, 0x1000, 0x40_0000, 0x10, 0x1800),
            (1, 0x2000, 0x40_1000, 0x10, 0x10),
        ],
        0x2100,
    );
    assert_eq!(elf::parse(&f).unwrap_err(), ElfError::SegmentOverlap);
    assert_eq!(ElfError::SegmentOverlap.name(), "elf-seg-overlap");
}

#[test]
fn rejects_more_than_eight_segments_and_no_load() {
    let mut phs = [(1u32, 0u64, 0u64, 0u64, 0u64); 9];
    for (i, ph) in phs.iter_mut().enumerate() {
        *ph = (
            1,
            0x1000 + i as u64 * 0x1000,
            0x40_0000 + i as u64 * 0x1000,
            0x10,
            0x10,
        );
    }
    let f = build(62, 2, 0x40_0000, &phs, 0xA000);
    assert_eq!(elf::parse(&f).unwrap_err(), ElfError::TooManySegments);
    // Chỉ PT_NOTE (4) ⇒ không có segment nạp được.
    let f = build(
        62,
        2,
        0x40_0000,
        &[(4, 0x1000, 0x40_0000, 0x10, 0x10)],
        0x1100,
    );
    assert_eq!(elf::parse(&f).unwrap_err(), ElfError::NoLoad);
}

#[test]
fn all_elf_error_names_are_stable_and_unique() {
    let all = [
        ElfError::NotElf,
        ElfError::UnsupportedClass,
        ElfError::NotExecutable,
        ElfError::BadMachine,
        ElfError::BadHeader,
        ElfError::NoLoad,
        ElfError::TooManySegments,
        ElfError::Dynamic,
        ElfError::SegmentOutOfFile,
        ElfError::BadSegment,
        ElfError::SegmentOverlap,
        ElfError::EntryOutside,
        ElfError::TooLarge,
    ];
    for (i, a) in all.iter().enumerate() {
        assert!(a.name().starts_with("elf-"), "mã lỗi phải có tiền tố elf-");
        for b in &all[i + 1..] {
            assert_ne!(a.name(), b.name(), "mã lỗi trùng: {}", a.name());
        }
    }
}

// ---------------------------------------------------------------- bố cục protocol + đường dẫn

#[test]
fn loaded_image_and_file_protocol_layout_match_uefi_2_10() {
    assert_eq!(offset_of!(LoadedImageProtocol, revision), 0);
    assert_eq!(offset_of!(LoadedImageProtocol, parent_handle), 8);
    assert_eq!(offset_of!(LoadedImageProtocol, system_table), 16);
    assert_eq!(offset_of!(LoadedImageProtocol, device_handle), 24);
    assert_eq!(offset_of!(LoadedImageProtocol, image_base), 64);
    assert_eq!(offset_of!(LoadedImageProtocol, image_size), 72);

    assert_eq!(size_of::<SimpleFileSystemProtocol>(), 16);
    assert_eq!(offset_of!(SimpleFileSystemProtocol, open_volume), 8);

    assert_eq!(offset_of!(FileProtocol, revision), 0);
    assert_eq!(offset_of!(FileProtocol, open), 8);
    assert_eq!(offset_of!(FileProtocol, close), 16);
    assert_eq!(offset_of!(FileProtocol, read), 32);
    assert_eq!(offset_of!(FileProtocol, get_info), 64);
    assert_eq!(size_of::<FileProtocol>(), 88);

    assert_eq!(offset_of!(FileInfoHeader, size), 0);
    assert_eq!(offset_of!(FileInfoHeader, file_size), 8);
    assert_eq!(offset_of!(FileInfoHeader, physical_size), 16);
    assert_eq!(size_of::<FileInfoHeader>(), 24);
}

#[test]
fn protocol_guids_use_efi_byte_layout() {
    // Data1/Data2/Data3 little-endian, Data4 nguyên thứ tự (UEFI 2.10 §2.3.1).
    assert_eq!(
        LOADED_IMAGE_PROTOCOL_GUID,
        [
            0xa1, 0x31, 0x1b, 0x5b, 0x62, 0x95, 0xd2, 0x11, 0x8e, 0x3f, 0x00, 0xa0, 0xc9, 0x69,
            0x72, 0x3b
        ]
    );
    assert_eq!(
        SIMPLE_FILE_SYSTEM_PROTOCOL_GUID,
        [
            0x22, 0x5b, 0x4e, 0x96, 0x59, 0x64, 0xd2, 0x11, 0x8e, 0x39, 0x00, 0xa0, 0xc9, 0x69,
            0x72, 0x3b
        ]
    );
    assert_eq!(
        FILE_INFO_GUID,
        [
            0x92, 0x6e, 0x57, 0x09, 0x3f, 0x6d, 0xd2, 0x11, 0x8e, 0x39, 0x00, 0xa0, 0xc9, 0x69,
            0x72, 0x3b
        ]
    );
}

#[test]
fn kernel_path_is_utf16_with_nul() {
    assert_eq!(loader::KERNEL_PATH_ASCII, "\\EFI\\VIFAST\\KERNEL.ELF");
    let want: Vec<u16> = "\\EFI\\VIFAST\\KERNEL.ELF\0".encode_utf16().collect();
    assert_eq!(loader::kernel_path(), want.as_slice());
}

/// **Q-9** — parser **ghim arch** theo tham số: cùng một byte ảnh, `parse_for` với `e_machine`
/// khác phải trả `BadMachine`. Đây là phép kiểm **rẻ** cho việc stub aarch64 không thể nạp ảnh
/// x86_64 (và ngược lại) trước khi tốn một lượt QEMU.
#[test]
fn machine_is_pinned_by_caller() {
    // `valid()` dựng ảnh `EM_X86_64` (62).
    let img = elf::parse_for(&valid(), elf::EM_X86_64).expect("ảnh x86_64 hợp lệ");
    assert_eq!(img.entry, 0x40_0020);
    assert_eq!(
        elf::parse_for(&valid(), elf::EM_AARCH64).unwrap_err(),
        ElfError::BadMachine
    );
    // Đổi `e_machine` trong header sang AArch64 (183) ⇒ chỉ `parse_for(_, EM_AARCH64)` nhận.
    let mut f = valid();
    f[18..20].copy_from_slice(&elf::EM_AARCH64.to_le_bytes());
    assert!(elf::parse_for(&f, elf::EM_AARCH64).is_ok());
    assert_eq!(
        elf::parse_for(&f, elf::EM_X86_64).unwrap_err(),
        ElfError::BadMachine
    );
}
