// SPDX-License-Identifier: MIT OR Apache-2.0
//! Test **host** cho **động cơ VM trên một cây Cap/MDB** — bản di trú của `plat-common/tests/obj.rs`
//! (KT-52 object layer) sang hợp đồng mới của [`Machine<S, O>`] (`KT-417l`, `D2-269` mục 3).
//!
//! ```text
//! cargo test --manifest-path v2/kernel/Cargo.toml -p vifast-plat-common
//! ```
//!
//! # Vì sao tệp này tồn tại (không bị xoá cùng engine cũ)
//!
//! `KT-417l` xoá **động cơ thứ hai** (`vm::Machine<A>` + tệp bridge `core_*` cũ). 21 ca dưới đây là
//! **hợp đồng ngữ nghĩa** của object VM mà ảnh QEMU vẫn dựa vào, nên chúng được **giữ nguyên
//! tên + ý nghĩa** và chỉ **đổi nguồn**: `Machine<Ram>` → `Machine<StaticStore, TestObserver>`
//! (bảng VM là `S::Vm`, `arch` là **tham số** thay vì trường của `Machine`).
//!
//! # Bảng ánh xạ API (before → after)
//!
//! | Engine cũ (`vm::Machine<A>`) | Động cơ trên một cây |
//! |---|---|
//! | `Machine::new(arch)` | `Machine::<StaticStore, TestObserver>::new()` + biến `arch` riêng |
//! | `add_untyped(a, bytes, pa)` | `add_vm_untyped(a, bytes, pa)` |
//! | `retype(cap, ObjKind, bits)` | `retype_vm_cap(&mut arch, cap, ObjType, bits)` |
//! | `revoke(cap)` | `revoke_cap_with_vm(&mut arch, cap)` |
//! | `map/unmap/walk` | `vm_map/vm_unmap/vm_walk` (`arch` là tham số) |
//! | `map_page_table/unmap_page_table` | `vm_pt_map/vm_pt_unmap` |
//! | `protect` | `protect(&mut arch, …)` |
//! | `flush_pending()` | `flush_pending(&mut arch)`; đếm hàng đợi: `pending_flushes()` |
//! | `check_objmem()` (trả stats) | `check_objmem()` (trả `Result<(), KError>`) + `check_objmem_stats()` |
//!
//! # Bảng ánh xạ **mã lỗi** (before → after) — không nới ngưỡng, chỉ đổi tên nguồn
//!
//! | `ObjError` | `KError` | Ghi chú |
//! |---|---|---|
//! | `InvalidCapability` / `WrongObjectType` / `InsufficientRights` | cùng tên | 1 / 2 / 3 |
//! | `InvalidArgument` / `Alignment` / `AlreadyMapped` / `NotMapped` / `HasChildren` / `Busy` | cùng tên | 5 / 6 / 10 / 11 / 13 / 14 |
//! | `WxViolation` / `NotSupported` / `RangeError` | cùng tên | 4 / 18 / 19 |
//! | `NoSlots` | **`NotEnoughMemory`** | 9 — engine mới không có "hết slot" riêng; `NoSlots` của
//! | | | engine cũ **không có mã ABI** (`to_abi_code_for_invoke` ⇒ 9) nên đây là **cùng** mã ABI |
//! | `Corrupt` | **`RangeError`** | engine mới báo lỗi **ghi PTE hỏng** tại chỗ (`vm_zero_block` ⇒
//! | | | `RangeError`); `Corrupt` của engine cũ đi qua cầu ABI cũng thành 18/5 nên **mạnh hơn** |
//!
//! # Hai chỗ **không** port nguyên văn (vì hợp đồng **đã mạnh hơn**)
//!
//! 1. `check_objmem` của core **không đi lại PTE** (`D2-266` mục 3: soát cấu trúc, còn đi PTE là
//!    `vm_walk` riêng) ⇒ trường `walked`/`orphans` không còn; ca nào từng đọc chúng nay khẳng
//!    định **trực tiếp** bằng `vm_walk` + `check_objmem()` (chặt hơn: kiểm đúng PTE thay vì đếm).
//! 2. `arch` là **tham số** của từng phép (D2-268 mục 2) ⇒ `arch.flushes` là biến cục bộ của ca.
//!
//! D2-72 Q12: Miri **không** áp kernel `no_std`/asm/MMIO; phần logic đi qua trait `PhysMem` nên
//! chạy được trên host — tệp này kiểm **cùng** mã sẽ chạy trên QEMU.

use vifast_core::observer::TestObserver;
use vifast_core::store::StaticStore;
use vifast_core::vm::{ArchVmOps, FlushRequest, MapFlags, PhysMem, WalkInfo, UNTYPED_PA_WINDOW};
use vifast_core::{CapId, KError, Machine, ObjType};

/// RAM phẳng `0..len` cho host: `pa` chính là chỉ số byte.
struct Ram {
    bytes: Vec<u8>,
}

impl Ram {
    fn new(len: usize) -> Self {
        Self {
            bytes: vec![0u8; len],
        }
    }
}

impl PhysMem for Ram {
    fn read_u64(&self, pa: u64) -> Option<u64> {
        let start = usize::try_from(pa).ok()?;
        let end = start.checked_add(8)?;
        let slice = self.bytes.get(start..end)?;
        let mut buf = [0u8; 8];
        buf.copy_from_slice(slice);
        Some(u64::from_le_bytes(buf))
    }

    fn write_u64(&mut self, pa: u64, value: u64) -> bool {
        let Ok(start) = usize::try_from(pa) else {
            return false;
        };
        let Some(end) = start.checked_add(8) else {
            return false;
        };
        let Some(slice) = self.bytes.get_mut(start..end) else {
            return false;
        };
        slice.copy_from_slice(&value.to_le_bytes());
        true
    }
}

/// **KT-417e** — host cài `ArchVmOps` (PTE qua RAM phẳng, không xả TLB thật, `physmap` = PA).
impl ArchVmOps for Ram {
    fn pte_load(&self, table_pa: u64, index: usize) -> Option<u64> {
        self.read_u64(table_pa.checked_add((index as u64).checked_mul(8)?)?)
    }

    fn pte_store(&mut self, table_pa: u64, index: usize, value: u64) -> bool {
        self.write_u64(table_pa + (index as u64) * 8, value)
    }

    fn flush(&mut self, _req: FlushRequest) {}

    fn physmap(&self, pa: u64) -> Option<u64> {
        let pa = usize::try_from(pa).ok()?;
        if pa < self.bytes.len() {
            Some(u64::try_from(pa).ok()?)
        } else {
            None
        }
    }
}

const ARENA: u64 = 0x00c0_0000; // 12 MiB, sau vùng PA test
const PA0: u64 = 0x0040_0000; // 4 MiB — căn 2 MiB, vùng RAM test
const PA1: u64 = 0x4000_0000; // 1 GiB — căn 1 GiB (cửa sổ Frame 1 GiB)
const VA: u64 = 0x4000_0000;

/// Cảnh: `Machine` mặc định (`StaticStore`) + `arch` RAM phẳng của host.
fn machine() -> (Machine, Ram, CapId, CapId) {
    let arch = Ram::new(16 * 1024 * 1024);
    let mut m = Machine::<StaticStore, TestObserver>::new();
    let u0 = m.add_vm_untyped(ARENA, 64 * 1024, PA0).expect("untyped U0");
    let u1 = m
        .add_vm_untyped(ARENA + 64 * 1024, 4096, PA1)
        .expect("untyped U1");
    (m, arch, u0, u1)
}

/// `walk` — cùng tên/chữ ký qua `arch` (đường `vm_walk`).
fn walk(m: &Machine, arch: &Ram, vs: CapId, va: u64) -> WalkInfo {
    m.vm_walk(arch, vs, va).expect("vm_walk")
}

#[test]
fn retype_vspace_page_table_frame_va_bat_bien_byte() {
    let (mut m, mut arch, u0, _u1) = machine();
    let before = m.untyped_stats(u0).unwrap();
    assert_eq!(before.used, 0);
    assert_eq!(before.capacity, 64 * 1024);
    let vs = m
        .retype_vm_cap(&mut arch, u0, ObjType::VSpace, 0)
        .expect("retype VSpace");
    assert_eq!(m.cap_kind(vs).unwrap(), ObjType::VSpace);
    assert_eq!(m.vspace_asid(vs).unwrap(), 1);
    let root = m.vspace_root_pa(vs).expect("root PA");
    assert_eq!(root & 0xfff, 0, "root 4 KiB căn lề");
    assert_eq!(root, ARENA, "VSpace lấy root ở đầu arena");
    let pt = m
        .retype_vm_cap(&mut arch, u0, ObjType::PageTable, 12)
        .expect("retype PT");
    assert_eq!(m.cap_kind(pt).unwrap(), ObjType::PageTable);
    let fr = m
        .retype_vm_cap(&mut arch, u0, ObjType::Frame, 12)
        .expect("retype Frame");
    assert_eq!(m.frame_pa(fr).unwrap(), PA0);
    assert_eq!(m.frame_size_bits(fr).unwrap(), 12);
    let after = m.untyped_stats(u0).unwrap();
    // VSpace (root 4 KiB) + PageTable (4 KiB) = 8 KiB tiêu byte; Frame 0 byte (D2-66).
    assert_eq!(after.used, 2 * 4096);
    assert_eq!(after.capacity, before.capacity);
    assert_eq!(after.free, after.capacity - after.used);
    // **Đổi hợp đồng**: `check_objmem` của core trả `Result<(), KError>` và **không** đi lại PTE;
    // bất biến "không object mồ côi / byte khớp" nằm trong chính nó.
    m.check_objmem().expect("check_objmem sạch");
    let stats = m.check_objmem_stats().expect("stats");
    assert_eq!(stats.counts.vspaces, 1);
    assert_eq!(stats.counts.frames, 1);
    assert!(stats.counts.page_tables >= 2);
    // Revoke: trả sạch byte + PA.
    m.revoke_cap_with_vm(&mut arch, fr).unwrap();
    m.revoke_cap_with_vm(&mut arch, pt).unwrap();
    m.revoke_cap_with_vm(&mut arch, vs).unwrap();
    let end = m.untyped_stats(u0).unwrap();
    assert_eq!(end.used, 0);
    assert_eq!(end.free, end.capacity);
    assert_eq!(end.pa_used, 0);
    assert_eq!(m.counts().frames, 0);
    assert_eq!(m.counts().vspaces, 0);
    m.check_objmem().expect("check_objmem sau revoke");
}

#[test]
fn frame_ba_co_12_21_30_va_that_4k_2m() {
    let (mut m, mut arch, u0, u1) = machine();
    // Cấp **giảm dần** (K2 KT-36: không đệm căn lề ngầm).
    let f2m = m
        .retype_vm_cap(&mut arch, u0, ObjType::Frame, 21)
        .expect("Frame 2 MiB");
    assert_eq!(m.frame_pa(f2m).unwrap(), PA0);
    assert_eq!(m.frame_pa(f2m).unwrap() & ((1 << 21) - 1), 0);
    let f4k = m
        .retype_vm_cap(&mut arch, u0, ObjType::Frame, 12)
        .expect("Frame 4 KiB");
    assert_eq!(m.frame_pa(f4k).unwrap(), PA0 + (1 << 21));
    // Ghi/đọc **thật** qua PhysMem tại PA của Frame (single source: RAM vật lý).
    let pa2m = m.frame_pa(f2m).unwrap();
    let pa4k = m.frame_pa(f4k).unwrap();
    assert!(m.write_phys_u64(&mut arch, pa2m, 0x1122_3344_5566_7788));
    assert_eq!(m.read_phys_u64(&arch, pa2m), Some(0x1122_3344_5566_7788));
    assert!(m.write_phys_u64(&mut arch, pa4k, 0xa5a5_5a5a_0123_4567));
    assert_eq!(m.read_phys_u64(&arch, pa4k), Some(0xa5a5_5a5a_0123_4567));
    // size_bits lạ: InvalidArgument, atomic (không đổi byte).
    let before = m.untyped_stats(u0).unwrap();
    assert_eq!(
        m.retype_vm_cap(&mut arch, u0, ObjType::Frame, 13)
            .unwrap_err(),
        KError::InvalidArgument
    );
    assert_eq!(m.untyped_stats(u0).unwrap(), before);
    m.revoke_cap_with_vm(&mut arch, f4k).unwrap();
    m.revoke_cap_with_vm(&mut arch, f2m).unwrap();
    // Frame 1 GiB: cửa sổ PA 1 GiB căn (QEMU -m 128M ⇒ chỉ kiểm nhãn/căn lề).
    let f1g = m
        .retype_vm_cap(&mut arch, u1, ObjType::Frame, 30)
        .expect("Frame 1 GiB");
    assert_eq!(m.frame_pa(f1g).unwrap(), PA1);
    assert_eq!(m.frame_pa(f1g).unwrap() & (UNTYPED_PA_WINDOW - 1), 0);
    assert_eq!(m.frame_size_bits(f1g).unwrap(), 30);
    assert_eq!(m.untyped_stats(u1).unwrap().pa_used, UNTYPED_PA_WINDOW);
    m.revoke_cap_with_vm(&mut arch, f1g).unwrap();
    assert_eq!(m.untyped_stats(u1).unwrap().pa_used, 0);
    let stats = m.check_objmem_stats().unwrap();
    assert_eq!(stats.counts.frames, 0);
}

#[test]
fn vspace_map_unmap_protect_walk_khop() {
    let (mut m, mut arch, u0, _u1) = machine();
    let vs = m.retype_vm_cap(&mut arch, u0, ObjType::VSpace, 0).unwrap();
    let fr = m.retype_vm_cap(&mut arch, u0, ObjType::Frame, 12).unwrap();
    let pa = m.frame_pa(fr).unwrap();
    // Chưa map ⇒ walk invalid ở cấp gốc.
    let w = walk(&m, &arch, vs, VA);
    assert!(!w.valid);
    m.vm_map(&mut arch, vs, VA, fr, MapFlags::RW_NX_USER)
        .expect("map RW");
    let w = walk(&m, &arch, vs, VA);
    assert!(w.valid && w.leaf);
    assert_eq!(w.level, 0);
    assert_eq!(w.phys, pa);
    assert!(MapFlags::RW_NX_USER.matches_pte(w.raw));
    let mut flush = Vec::new();
    let n = m.drain_flushes(|f| flush.push(f));
    assert_eq!(n, 1);
    assert!(matches!(flush[0], FlushRequest::Page { va, .. } if va == VA));
    // Map trùng ⇒ AlreadyMapped.
    assert_eq!(
        m.vm_map(&mut arch, vs, VA, fr, MapFlags::RW_NX_USER)
            .unwrap_err(),
        KError::AlreadyMapped
    );
    // Protect sang R-NX: W^X trên phần còn lại (không có) ⇒ OK; PTE mất W.
    let ro = MapFlags {
        read: true,
        write: false,
        exec: false,
        user: true,
        device: false,
    };
    m.protect(&mut arch, vs, VA, ro).expect("protect R");
    let w = walk(&m, &arch, vs, VA);
    assert_eq!(w.raw & (1 << 2), 0, "PTE không còn W");
    assert!(ro.matches_pte(w.raw));
    // **Đổi hợp đồng**: `walked` của engine cũ (đếm PTE đã đi lại) nay là phép `vm_walk` **tường
    // minh** ngay trên — mạnh hơn (kiểm đúng PA/cờ), không phải đếm.
    let stats = m.check_objmem_stats().unwrap();
    assert_eq!(stats.counts.mappings, 1);
    assert!(w.valid && w.leaf && w.phys == pa, "walk khớp sau protect");
    // Unmap: PTE=0, walk invalid, mapping 0.
    m.vm_unmap(&mut arch, vs, VA).unwrap();
    assert!(!walk(&m, &arch, vs, VA).valid);
    assert_eq!(m.check_objmem_stats().unwrap().counts.mappings, 0);
    assert_eq!(
        m.vm_unmap(&mut arch, vs, VA).unwrap_err(),
        KError::NotMapped
    );
    m.revoke_cap_with_vm(&mut arch, vs).unwrap();
    m.revoke_cap_with_vm(&mut arch, fr).unwrap();
    assert_eq!(m.untyped_stats(u0).unwrap().used, 0);
    m.check_objmem().unwrap();
}

#[test]
fn wx_ca_1_x_roi_w_bi_tu_choi_atomic() {
    let (mut m, mut arch, u0, _u1) = machine();
    let vs = m.retype_vm_cap(&mut arch, u0, ObjType::VSpace, 0).unwrap();
    let fr = m.retype_vm_cap(&mut arch, u0, ObjType::Frame, 12).unwrap();
    m.vm_map(&mut arch, vs, VA, fr, MapFlags::RX_USER)
        .expect("map RX");
    let before = m.counts();
    assert_eq!(
        m.vm_map(&mut arch, vs, VA + 0x1000, fr, MapFlags::RW_NX_USER)
            .unwrap_err(),
        KError::WxViolation
    );
    // Atomic: không mapping mới, không PTE, đếm Frame không đổi.
    assert!(!walk(&m, &arch, vs, VA + 0x1000).valid);
    assert_eq!(m.counts(), before);
    let stats = m.check_objmem_stats().unwrap();
    assert_eq!(stats.counts.frames, 1);
    m.revoke_cap_with_vm(&mut arch, vs).unwrap();
    m.revoke_cap_with_vm(&mut arch, fr).unwrap();
}

#[test]
fn wx_ca_2_device_exec_bi_tu_choi() {
    let (mut m, mut arch, u0, _u1) = machine();
    let vs = m.retype_vm_cap(&mut arch, u0, ObjType::VSpace, 0).unwrap();
    let fr = m.retype_vm_cap(&mut arch, u0, ObjType::Frame, 12).unwrap();
    assert_eq!(
        m.vm_map(&mut arch, vs, VA, fr, MapFlags::DEVICE_RX)
            .unwrap_err(),
        KError::WxViolation
    );
    assert!(!walk(&m, &arch, vs, VA).valid);
    assert_eq!(m.counts().mappings, 0);
    // Device RW (NX) hợp lệ.
    m.vm_map(&mut arch, vs, VA, fr, MapFlags::DEVICE_RW)
        .expect("Device RW");
    assert_eq!(m.check_objmem_stats().unwrap().counts.mappings, 1);
    m.revoke_cap_with_vm(&mut arch, vs).unwrap();
    m.revoke_cap_with_vm(&mut arch, fr).unwrap();
}

#[test]
fn untyped_byte_bat_bien_va_khong_ro() {
    let (mut m, mut arch, u0, _u1) = machine();
    let s0 = m.untyped_stats(u0).unwrap();
    let pt1 = m
        .retype_vm_cap(&mut arch, u0, ObjType::PageTable, 12)
        .unwrap();
    let pt2 = m
        .retype_vm_cap(&mut arch, u0, ObjType::PageTable, 12)
        .unwrap();
    let s1 = m.untyped_stats(u0).unwrap();
    assert_eq!(s1.capacity, s0.capacity);
    assert_eq!(s1.used, s0.used + 2 * 4096);
    assert_eq!(s1.free, s0.free - 2 * 4096);
    m.check_objmem().unwrap();
    m.revoke_cap_with_vm(&mut arch, pt1).unwrap();
    m.revoke_cap_with_vm(&mut arch, pt2).unwrap();
    let s2 = m.untyped_stats(u0).unwrap();
    assert_eq!(s2.used, s0.used);
    assert_eq!(s2.free, s0.free);
    assert_eq!(s2.holes, 0);
    m.check_objmem().unwrap();
    // Hết arena ⇒ NotEnoughMemory **atomic** (byte trước/sau y hệt, check sạch).
    let mut caps = Vec::new();
    loop {
        let before = m.untyped_stats(u0).unwrap();
        match m.retype_vm_cap(&mut arch, u0, ObjType::PageTable, 12) {
            Ok(cap) => caps.push(cap),
            Err(e) => {
                assert_eq!(e, KError::NotEnoughMemory);
                assert_eq!(
                    m.untyped_stats(u0).unwrap(),
                    before,
                    "lỗi hết chỗ phải atomic"
                );
                break;
            }
        }
    }
    assert!(!caps.is_empty());
    m.check_objmem().unwrap();
    for cap in caps.into_iter().rev() {
        m.revoke_cap_with_vm(&mut arch, cap).unwrap();
    }
    assert_eq!(m.untyped_stats(u0).unwrap().used, s0.used);
    assert_eq!(m.untyped_stats(u0).unwrap().holes, 0);
    m.check_objmem().unwrap();
}

#[test]
fn revoke_untyped_tra_sach_byte_va_pa() {
    let (mut m, mut arch, u0, _u1) = machine();
    let vs = m.retype_vm_cap(&mut arch, u0, ObjType::VSpace, 0).unwrap();
    let fr = m.retype_vm_cap(&mut arch, u0, ObjType::Frame, 12).unwrap();
    m.vm_map(&mut arch, vs, VA, fr, MapFlags::RW_NX_USER)
        .unwrap();
    m.retype_vm_cap(&mut arch, u0, ObjType::PageTable, 12)
        .unwrap();
    assert_eq!(m.check_objmem_stats().unwrap().counts.mappings, 1);
    // Revoke Untyped: VSpace teardown trước, rồi Frame/PageTable; trả sạch.
    m.revoke_cap_with_vm(&mut arch, u0).unwrap();
    let s = m.untyped_stats(u0).unwrap();
    assert_eq!(s.used, 0);
    assert_eq!(s.free, s.capacity);
    assert_eq!(s.pa_used, 0);
    assert_eq!(s.frames, 0);
    let stats = m.check_objmem_stats().unwrap();
    assert_eq!(stats.counts.mappings, 0);
    assert_eq!(stats.counts.frames, 0);
    assert_eq!(stats.counts.vspaces, 0);
    assert_eq!(stats.counts.page_tables, 0);
    // Cap cũ (Frame) đã chết.
    assert_eq!(m.cap_kind(fr).unwrap_err(), KError::InvalidCapability);
    // Untyped dùng lại được sau revoke.
    let pt = m
        .retype_vm_cap(&mut arch, u0, ObjType::PageTable, 12)
        .unwrap();
    m.revoke_cap_with_vm(&mut arch, pt).unwrap();
    m.check_objmem().unwrap();
}

#[test]
fn revoke_vspace_giu_frame_va_tra_dem() {
    let (mut m, mut arch, u0, _u1) = machine();
    let vs = m.retype_vm_cap(&mut arch, u0, ObjType::VSpace, 0).unwrap();
    let fr = m.retype_vm_cap(&mut arch, u0, ObjType::Frame, 12).unwrap();
    m.vm_map(&mut arch, vs, VA, fr, MapFlags::RW_NX_USER)
        .unwrap();
    m.revoke_cap_with_vm(&mut arch, vs).unwrap();
    // Frame còn sống, đếm mapping về 0, cap Frame còn.
    let stats = m.check_objmem_stats().unwrap();
    assert_eq!(stats.counts.mappings, 0);
    assert_eq!(stats.counts.frames, 1);
    assert_eq!(m.cap_kind(fr).unwrap(), ObjType::Frame);
    // VSpace mới dùng lại được slot/arena đã trả (không rò).
    let vs2 = m
        .retype_vm_cap(&mut arch, u0, ObjType::VSpace, 0)
        .expect("VSpace sau revoke");
    assert_eq!(m.vspace_asid(vs2).unwrap(), 2);
    m.revoke_cap_with_vm(&mut arch, vs2).unwrap();
    m.revoke_cap_with_vm(&mut arch, fr).unwrap();
    m.check_objmem().unwrap();
}

#[test]
fn frame_dang_map_revoke_has_children() {
    let (mut m, mut arch, u0, _u1) = machine();
    let vs = m.retype_vm_cap(&mut arch, u0, ObjType::VSpace, 0).unwrap();
    let fr = m.retype_vm_cap(&mut arch, u0, ObjType::Frame, 12).unwrap();
    m.vm_map(&mut arch, vs, VA, fr, MapFlags::RW_NX_USER)
        .unwrap();
    assert_eq!(
        m.revoke_cap_with_vm(&mut arch, fr).unwrap_err(),
        KError::HasChildren
    );
    m.vm_unmap(&mut arch, vs, VA).unwrap();
    m.revoke_cap_with_vm(&mut arch, fr).unwrap();
    m.revoke_cap_with_vm(&mut arch, vs).unwrap();
    m.check_objmem().unwrap();
}

#[test]
fn kiem_tra_bien_va_atomic() {
    let (mut m, mut arch, u0, _u1) = machine();
    // VA không căn cỡ / không canonical.
    let fr = m.retype_vm_cap(&mut arch, u0, ObjType::Frame, 12).unwrap();
    let vs = m.retype_vm_cap(&mut arch, u0, ObjType::VSpace, 0).unwrap();
    assert_eq!(
        m.vm_map(&mut arch, vs, 0x4000_0800, fr, MapFlags::RW_NX)
            .unwrap_err(),
        KError::Alignment
    );
    assert_eq!(
        m.vm_map(&mut arch, vs, 0x0000_8000_0000_0000, fr, MapFlags::RW_NX)
            .unwrap_err(),
        KError::Alignment
    );
    // W mà không R ⇒ InvalidArgument (Sv39 dành W=1,R=0).
    let bad = MapFlags {
        read: false,
        write: true,
        exec: false,
        user: false,
        device: false,
    };
    assert_eq!(
        m.vm_map(&mut arch, vs, VA, fr, bad).unwrap_err(),
        KError::InvalidArgument
    );
    // size_bits lạ cho PageTable/VSpace.
    assert_eq!(
        m.retype_vm_cap(&mut arch, u0, ObjType::PageTable, 21)
            .unwrap_err(),
        KError::InvalidArgument
    );
    assert_eq!(
        m.retype_vm_cap(&mut arch, u0, ObjType::VSpace, 12)
            .unwrap_err(),
        KError::InvalidArgument
    );
    // `Untyped` **không** phải loại engine VM cấp được ⇒ NotSupported (giữ nguyên ý nghĩa cũ).
    assert_eq!(
        m.retype_vm_cap(&mut arch, u0, ObjType::Untyped, 12)
            .unwrap_err(),
        KError::NotSupported
    );
    m.check_objmem().unwrap();
}

#[test]
fn revoke_untyped_tu_choi_frame_map_cheo_untyped() {
    // L1 (reviewer): Frame(U0) đang map bởi VSpace(U1) ⇒ revoke(U0) phải `HasChildren`,
    // không được giải phóng Frame và để mapping trỏ object chết.
    let mut arch = Ram::new(16 * 1024 * 1024);
    let mut m = Machine::<StaticStore, TestObserver>::new();
    let u0 = m.add_vm_untyped(ARENA, 64 * 1024, PA0).unwrap();
    let u1 = m.add_vm_untyped(ARENA + 64 * 1024, 16 * 1024, PA1).unwrap();
    let vs1 = m.retype_vm_cap(&mut arch, u1, ObjType::VSpace, 0).unwrap();
    let fr0 = m.retype_vm_cap(&mut arch, u0, ObjType::Frame, 12).unwrap();
    m.vm_map(&mut arch, vs1, VA, fr0, MapFlags::RW_NX).unwrap();
    assert_eq!(
        m.revoke_cap_with_vm(&mut arch, u0).unwrap_err(),
        KError::HasChildren
    );
    // Atomic: mapping + Frame còn nguyên, check sạch.
    let st = m.check_objmem_stats().unwrap();
    assert_eq!(st.counts.mappings, 1);
    assert_eq!(st.counts.frames, 1);
    m.revoke_cap_with_vm(&mut arch, vs1).unwrap();
    m.revoke_cap_with_vm(&mut arch, fr0).unwrap();
    m.revoke_cap_with_vm(&mut arch, u0).unwrap();
    m.check_objmem().unwrap();
}

#[test]
fn hang_doi_flush_day_bao_loi_atomic() {
    // L2 (reviewer): hàng đợi `sfence` đầy ⇒ map/unmap trả lỗi **trước** mutation, không bao giờ
    // rơi flush im lặng. **Đổi mã**: `NoSlots` (engine cũ) → `NotEnoughMemory` (engine mới) —
    // cùng mã ABI 9 qua cầu (`ObjError::NoSlots::to_abi_code_for_invoke()`).
    let (mut m, mut arch, u0, _u1) = machine();
    let vs = m.retype_vm_cap(&mut arch, u0, ObjType::VSpace, 0).unwrap();
    let fr = m.retype_vm_cap(&mut arch, u0, ObjType::Frame, 12).unwrap();
    for i in 0..16u64 {
        m.vm_map(&mut arch, vs, VA + i * 0x1000, fr, MapFlags::RW_NX)
            .expect("map trong 16 slot flush");
    }
    assert_eq!(m.counts().mappings, 16);
    assert_eq!(
        m.vm_map(&mut arch, vs, VA + 16 * 0x1000, fr, MapFlags::RW_NX)
            .unwrap_err(),
        KError::NotEnoughMemory
    );
    let before = m.counts();
    assert_eq!(
        m.vm_unmap(&mut arch, vs, VA).unwrap_err(),
        KError::NotEnoughMemory
    );
    assert_eq!(m.counts(), before, "unmap lỗi flush phải atomic");
    assert_eq!(m.drain_flushes(|_| {}), 16);
    m.vm_unmap(&mut arch, vs, VA).unwrap();
    assert_eq!(m.drain_flushes(|_| {}), 1);
    m.revoke_cap_with_vm(&mut arch, vs).unwrap();
    m.revoke_cap_with_vm(&mut arch, fr).unwrap();
    m.check_objmem().unwrap();
}

#[test]
fn frame_1g_khong_duoc_map_khi_chua_co_backing() {
    // L7 (reviewer): cửa sổ PA 1 GiB là nhãn trên -m 128M ⇒ `map` Frame 1 GiB từ chối
    // `NotSupported` cho tới K4/K5 (TAP 32 chỉ kiểm nhãn).
    let (mut m, mut arch, u0, u1) = machine();
    let vs = m.retype_vm_cap(&mut arch, u0, ObjType::VSpace, 0).unwrap();
    let f1g = m.retype_vm_cap(&mut arch, u1, ObjType::Frame, 30).unwrap();
    assert_eq!(m.frame_pa(f1g).unwrap(), PA1);
    assert_eq!(
        m.vm_map(&mut arch, vs, VA, f1g, MapFlags::RW_NX)
            .unwrap_err(),
        KError::NotSupported
    );
    assert_eq!(m.counts().mappings, 0);
    m.revoke_cap_with_vm(&mut arch, f1g).unwrap();
    m.revoke_cap_with_vm(&mut arch, vs).unwrap();
    m.check_objmem().unwrap();
}

/// **KT-55** (conformance tìm ra lỗi platform): một mapping `W|X` **cùng lúc** phải bị từ chối —
/// nếu không, `mapped_w` và `mapped_x` cùng tăng trên một Frame ⇒ chính bất biến W^X toàn cục của
/// `check_objmem` (D2-67) bị chính object layer tạo ra. K2 từ chối (`WxViolation`) nên kernel phải
/// khớp; đây là **lỗi đỏ trước** của KT-55, không phải nới ngưỡng.
#[test]
fn wx_ca_3_cung_map_w_x_bi_tu_choi_atomic() {
    let (mut m, mut arch, u0, _u1) = machine();
    let vs = m.retype_vm_cap(&mut arch, u0, ObjType::VSpace, 0).unwrap();
    let fr = m.retype_vm_cap(&mut arch, u0, ObjType::Frame, 12).unwrap();
    let wx = MapFlags {
        read: true,
        write: true,
        exec: true,
        user: false,
        device: false,
    };
    let before = m.counts();
    assert_eq!(
        m.vm_map(&mut arch, vs, VA, fr, wx).unwrap_err(),
        KError::WxViolation
    );
    assert!(!walk(&m, &arch, vs, VA).valid, "không được ghi PTE");
    assert_eq!(m.counts(), before, "atomic: không mapping/không đổi đếm");
    assert_eq!(m.frame_counts(fr).unwrap(), (0, 0, 0));
    // Protect sang W|X cũng bị từ chối, PTE cũ giữ nguyên.
    m.vm_map(&mut arch, vs, VA, fr, MapFlags::RX_USER)
        .expect("map RX");
    assert_eq!(
        m.protect(&mut arch, vs, VA, wx).unwrap_err(),
        KError::WxViolation
    );
    let raw = walk(&m, &arch, vs, VA).raw;
    assert_ne!(raw & (1 << 3), 0, "X còn (Sv39: X = bit 3)");
    assert_eq!(raw & (1 << 2), 0, "W không được bật (Sv39: W = bit 2)");
    assert_eq!(m.frame_counts(fr).unwrap(), (1, 0, 1));
    m.check_objmem().expect("W^X toàn cục vẫn đạt");
    m.revoke_cap_with_vm(&mut arch, vs).unwrap();
    m.revoke_cap_with_vm(&mut arch, fr).unwrap();
}

/// KT-56 (nợ L3 KT-52) — bất biến **Device toàn cục** của D2-67: một Frame đang là Device ở
/// mapping này **không** được trở thành executable ở mapping khác, và ngược lại; bộ đếm
/// `mapped_device` phải đối xứng qua map/protect/unmap/revoke và `check_objmem` phải bắt.
#[test]
fn device_toan_cuc_khong_lan_exec_theo_frame() {
    let (mut m, mut arch, u0, _u1) = machine();
    let vs0 = m
        .retype_vm_cap(&mut arch, u0, ObjType::VSpace, 0)
        .expect("vs0");
    let vs1 = m
        .retype_vm_cap(&mut arch, u0, ObjType::VSpace, 0)
        .expect("vs1");
    let fr = m
        .retype_vm_cap(&mut arch, u0, ObjType::Frame, 12)
        .expect("frame");
    m.vm_map(&mut arch, vs0, VA, fr, MapFlags::DEVICE_RW)
        .expect("map Device RW");
    assert_eq!(m.frame_device(fr).unwrap(), 1);
    // Frame đã Device ⇒ RX ở VSpace **khác** bị từ chối, không ghi PTE.
    let err = m
        .vm_map(&mut arch, vs1, VA + 0x1000, fr, MapFlags::RX)
        .unwrap_err();
    assert_eq!(err, KError::WxViolation);
    assert!(!walk(&m, &arch, vs1, VA + 0x1000).valid);
    assert_eq!(m.frame_device(fr).unwrap(), 1);
    // Protect mapping Device sang Device+EXEC cũng bị từ chối, PTE cũ giữ nguyên.
    let bad = MapFlags {
        read: true,
        write: false,
        exec: true,
        user: false,
        device: true,
    };
    assert_eq!(
        m.protect(&mut arch, vs0, VA, bad).unwrap_err(),
        KError::WxViolation
    );
    assert_eq!(m.frame_counts(fr).unwrap(), (1, 1, 0));
    m.check_objmem().expect("Device toàn cục vẫn đạt");
    m.vm_unmap(&mut arch, vs0, VA).expect("unmap");
    assert_eq!(m.frame_device(fr).unwrap(), 0, "đếm Device trả về 0");

    // Chiều ngược: RX trước rồi Device sau ⇒ WxViolation.
    m.vm_map(&mut arch, vs1, VA + 0x1000, fr, MapFlags::RX)
        .expect("map RX");
    assert_eq!(
        m.vm_map(&mut arch, vs0, VA, fr, MapFlags::DEVICE_RW)
            .unwrap_err(),
        KError::WxViolation
    );
    assert_eq!(m.frame_device(fr).unwrap(), 0);
    m.revoke_cap_with_vm(&mut arch, vs0).unwrap();
    m.revoke_cap_with_vm(&mut arch, vs1).unwrap();
    m.revoke_cap_with_vm(&mut arch, fr).unwrap();
    m.check_objmem().expect("dọn sạch");
}

// -------------------------------------------------------------------------------------------
// **KT-417d** — `PageTable.{Map,Unmap}` (D2-262 nhóm 4, ABI `PageTable` id 10 method 0/1)
// -------------------------------------------------------------------------------------------

/// `PageTable.Map` **cài bảng trang do cap `pt` sở hữu** vào `VSpace` tại `va` rồi map `frame`
/// **bằng chính bảng đó**; `PageTable.Unmap` gỡ đúng lá ấy. Đây là đường mở cho pager userland
/// sở hữu bảng cấp Chặng 3 — khác `Frame.Map` (VSpace tự cấp bảng).
#[test]
fn page_table_map_unmap_qua_bang_so_huu() {
    let (mut m, mut arch, u0, _u1) = machine();
    let vs = m.retype_vm_cap(&mut arch, u0, ObjType::VSpace, 0).unwrap();
    let pt = m
        .retype_vm_cap(&mut arch, u0, ObjType::PageTable, 12)
        .unwrap();
    let fr = m.retype_vm_cap(&mut arch, u0, ObjType::Frame, 12).unwrap();
    let pa = m.frame_pa(fr).unwrap();
    // Chưa có bảng mức lá: PageTable.Map phải cài `pt` rồi map Frame qua nó.
    assert!(!walk(&m, &arch, vs, VA).valid);
    m.vm_pt_map(&mut arch, pt, vs, VA, fr, MapFlags::RW_NX_USER)
        .expect("PageTable.Map");
    let w = walk(&m, &arch, vs, VA);
    assert!(w.valid && w.leaf, "PTE lá phải có sau PageTable.Map");
    assert_eq!(w.level, 0);
    assert_eq!(w.phys, pa);
    // Bảng đã thuộc VSpace ⇒ revoke trực tiếp bị `HasChildren` (không giải phóng byte).
    assert_eq!(
        m.revoke_cap_with_vm(&mut arch, pt).unwrap_err(),
        KError::HasChildren
    );
    // Map trùng VA qua đường thường ⇒ AlreadyMapped (bất biến giữ nguyên).
    assert_eq!(
        m.vm_map(&mut arch, vs, VA, fr, MapFlags::RW_NX_USER)
            .unwrap_err(),
        KError::AlreadyMapped
    );
    // VA thứ hai trong cùng vùng 2 MiB dùng lại bảng trung gian vừa cấp.
    let fr2 = m.retype_vm_cap(&mut arch, u0, ObjType::Frame, 12).unwrap();
    let ro = MapFlags {
        read: true,
        write: false,
        exec: false,
        user: true,
        device: false,
    };
    m.vm_map(&mut arch, vs, VA + 0x1000, fr2, ro)
        .expect("map VA+4K");
    assert_eq!(
        walk(&m, &arch, vs, VA + 0x1000).phys,
        m.frame_pa(fr2).unwrap()
    );
    // Unmap **qua bảng**: chỉ gỡ lá ở `VA`, không đụng `VA+4K`.
    m.vm_pt_unmap(&mut arch, pt, vs, VA).unwrap();
    assert!(!walk(&m, &arch, vs, VA).valid);
    assert!(walk(&m, &arch, vs, VA + 0x1000).valid);
    assert_eq!(
        m.vm_pt_unmap(&mut arch, pt, vs, VA).unwrap_err(),
        KError::NotMapped
    );
    m.check_objmem().unwrap();
    // Teardown VSpace: trả root + bảng trung gian + bảng `pt` (owner) về Untyped.
    m.revoke_cap_with_vm(&mut arch, vs).unwrap();
    assert_eq!(m.untyped_stats(u0).unwrap().used, 0, "không rò byte arena");
    m.revoke_cap_with_vm(&mut arch, fr).unwrap();
    m.revoke_cap_with_vm(&mut arch, fr2).unwrap();
    m.check_objmem().unwrap();
}

/// Ca âm của `PageTable.{Map,Unmap}`: sai loại cap, `va` lệch căn, W^X, bảng ngoài VSpace.
#[test]
fn page_table_map_unmap_ca_am() {
    let (mut m, mut arch, u0, _u1) = machine();
    let vs = m.retype_vm_cap(&mut arch, u0, ObjType::VSpace, 0).unwrap();
    let pt = m
        .retype_vm_cap(&mut arch, u0, ObjType::PageTable, 12)
        .unwrap();
    let pt2 = m
        .retype_vm_cap(&mut arch, u0, ObjType::PageTable, 12)
        .unwrap();
    let fr = m.retype_vm_cap(&mut arch, u0, ObjType::Frame, 12).unwrap();
    // Cap Frame thay cho PageTable ⇒ sai loại.
    assert_eq!(
        m.vm_pt_map(&mut arch, fr, vs, VA, fr, MapFlags::RW_NX_USER)
            .unwrap_err(),
        KError::WrongObjectType
    );
    // `va` không căn 4 KiB ⇒ Alignment (kiểm trước mọi thay đổi).
    assert_eq!(
        m.vm_pt_map(&mut arch, pt, vs, VA + 1, fr, MapFlags::RW_NX_USER)
            .unwrap_err(),
        KError::Alignment
    );
    // W|X cùng lúc ⇒ WxViolation.
    let wx = MapFlags {
        read: true,
        write: true,
        exec: true,
        user: false,
        device: false,
    };
    assert_eq!(
        m.vm_pt_map(&mut arch, pt, vs, VA, fr, wx).unwrap_err(),
        KError::WxViolation
    );
    // Bảng chưa cài vào VSpace ⇒ Unmap `InvalidCapability` (không im lặng).
    assert_eq!(
        m.vm_pt_unmap(&mut arch, pt2, vs, VA).unwrap_err(),
        KError::InvalidCapability
    );
    // Vẫn còn nguyên: chưa map gì, byte chưa rò.
    assert!(!walk(&m, &arch, vs, VA).valid);
    m.check_objmem().unwrap();
}

/// **F2 (review W8a)** — `PageTable.Map` chỉ nhận lá **4 KiB**: `frame` cỡ khác (2 MiB/1 GiB) phải
/// bị từ chối **ngay** bằng [`KError::NotSupported`] (mã ABI 18) **trước** mọi thay đổi — không
/// cài bảng lá, không cấp bảng mức 1, không để trạng thái nửa vời.
///
/// Trước bản vá: `install_leaf_table` cài bảng + cấp bảng mức 1 **trước**, rồi `map` tính
/// `level = 1` và ghi PTE siêu trang vào đúng ô vừa đặt `leaf_pte` ⇒ gặp `pte_load != 0` ⇒
/// `Corrupt` (qua cầu ABI rò thành 5) và `PageTable.Unmap` cùng bộ cap trả `NotMapped` — tức
/// hợp đồng "Map rồi Unmap cùng bộ cap" **không** đối xứng.
#[test]
fn page_table_map_tu_choi_frame_khong_phai_4kib() {
    let (mut m, mut arch, u0, _u1) = machine();
    let vs = m.retype_vm_cap(&mut arch, u0, ObjType::VSpace, 0).unwrap();
    let pt = m
        .retype_vm_cap(&mut arch, u0, ObjType::PageTable, 12)
        .unwrap();
    let fr2m = m.retype_vm_cap(&mut arch, u0, ObjType::Frame, 21).unwrap();
    assert_eq!(m.frame_size_bits(fr2m).unwrap(), 21, "Frame 2 MiB");
    let before = m.untyped_stats(u0).unwrap();
    let tables_before = m.counts().page_tables;
    assert_eq!(
        m.vm_pt_map(&mut arch, pt, vs, VA, fr2m, MapFlags::RW_NX_USER)
            .unwrap_err(),
        KError::NotSupported,
        "Frame 2 MiB phải bị từ chối bằng NotSupported (18), không phải Corrupt"
    );
    // Không thay đổi gì: byte arena (không cấp bảng mức 1), số bảng trang, PTE.
    assert_eq!(m.untyped_stats(u0).unwrap(), before, "không cấp bảng mức 1");
    assert_eq!(m.counts().page_tables, tables_before, "không cài/cấp bảng");
    assert!(!walk(&m, &arch, vs, VA).valid, "không được để PTE dở");
    // Đối xứng: `Unmap` cùng bộ cap bị từ chối **ngay** (bảng chưa từng được cài) và vẫn không
    // để lại trạng thái nửa vời.
    assert_eq!(
        m.vm_pt_unmap(&mut arch, pt, vs, VA).unwrap_err(),
        KError::InvalidCapability
    );
    assert_eq!(m.untyped_stats(u0).unwrap(), before);
    assert_eq!(m.counts().page_tables, tables_before);
    assert!(!walk(&m, &arch, vs, VA).valid);
    m.check_objmem().unwrap();
    m.revoke_cap_with_vm(&mut arch, vs).unwrap();
    m.revoke_cap_with_vm(&mut arch, pt).unwrap();
    m.revoke_cap_with_vm(&mut arch, fr2m).unwrap();
    m.check_objmem().unwrap();
}

/// **KT-417d** — `PageTable.Map` **atomic**: khi `map` hỏng *sau* bước cài bảng (hết slot
/// mapping), bảng vừa cài + bảng mức 1 vừa cấp phải được **tháo sạch** (byte arena nguyên vẹn,
/// `revoke(pt)` còn được ⇒ bảng trở lại "bảng rời").
///
/// **Đổi mã**: `NoSlots` (engine cũ) → `NotEnoughMemory` (engine mới), cùng mã ABI 9.
#[test]
fn page_table_map_hong_sau_cai_thi_thao_sach() {
    let (mut m, mut arch, u0, _u1) = machine();
    let vs = m.retype_vm_cap(&mut arch, u0, ObjType::VSpace, 0).unwrap();
    let pt = m
        .retype_vm_cap(&mut arch, u0, ObjType::PageTable, 12)
        .unwrap();
    // Lấp **hết** slot mapping (64) bằng lá 4 KiB trong cùng một vùng 2 MiB.
    let mut frames = Vec::new();
    let mut i = 0u64;
    while i < 64 {
        let fr = m.retype_vm_cap(&mut arch, u0, ObjType::Frame, 12).unwrap();
        m.vm_map(&mut arch, vs, VA + i * 0x1000, fr, MapFlags::RW_NX_USER)
            .expect("map lá");
        // Xả flush mỗi vòng: bảng flush chỉ 16 slot, không xả thì lỗi vì flush chứ không phải vì
        // slot mapping.
        let _ = m.drain_flushes(|_| {});
        frames.push(fr);
        i += 1;
    }
    let used_before = m.untyped_stats(u0).unwrap().used;
    // Vùng 2 MiB khác: PageTable.Map phải cài bảng rồi mới map — `free_mapping_slot` hết ⇒ hỏng.
    let fr = m.retype_vm_cap(&mut arch, u0, ObjType::Frame, 12).unwrap();
    let far = VA + 0x20_0000;
    assert_eq!(
        m.vm_pt_map(&mut arch, pt, vs, far, fr, MapFlags::RW_NX_USER)
            .unwrap_err(),
        KError::NotEnoughMemory
    );
    // Rollback: không byte mới, không PTE, bảng `pt` vẫn là bảng rời revoke được.
    assert_eq!(
        m.untyped_stats(u0).unwrap().used,
        used_before,
        "bảng mức 1 vừa cấp phải được trả lại"
    );
    assert!(!walk(&m, &arch, vs, far).valid, "không được để PTE dở");
    // Rollback trả `pt` về **bảng rời**: revoke được (và trả 4 KiB về Untyped).
    let before_revoke = m.untyped_stats(u0).unwrap().used;
    m.revoke_cap_with_vm(&mut arch, pt)
        .expect("revoke bảng rời sau rollback");
    assert_eq!(m.untyped_stats(u0).unwrap().used, before_revoke - 4096);
    // Không còn bảng mức 1 mồ côi ⇒ `check_objmem` xanh.
    m.check_objmem().unwrap();
}

/// **KT-417d** — bảng do **Untyped khác** cấp vẫn cài được; teardown VSpace trả byte về **đúng**
/// Untyped của bảng (không rò/không trả nhầm).
#[test]
fn page_table_map_bang_tu_untyped_khac_tra_dung_chu() {
    let (mut m, mut arch, u0, u1) = machine();
    let vs = m.retype_vm_cap(&mut arch, u0, ObjType::VSpace, 0).unwrap();
    // `pt` lấy từ U1 (arena 4 KiB riêng) — chủ sở hữu bảng là caller, không phải VSpace.
    let pt = m
        .retype_vm_cap(&mut arch, u1, ObjType::PageTable, 12)
        .unwrap();
    let fr = m.retype_vm_cap(&mut arch, u0, ObjType::Frame, 12).unwrap();
    let pa = m.frame_pa(fr).unwrap();
    m.vm_pt_map(&mut arch, pt, vs, VA, fr, MapFlags::RW_NX_USER)
        .expect("cài bảng từ U1");
    let w = walk(&m, &arch, vs, VA);
    assert!(w.valid && w.leaf);
    assert_eq!(w.phys, pa);
    m.check_objmem().unwrap();
    // Teardown: bảng mức 1 (U0) về U0, bảng lá `pt` (U1) về U1.
    m.revoke_cap_with_vm(&mut arch, vs).unwrap();
    assert_eq!(
        m.untyped_stats(u0).unwrap().used,
        0,
        "U0 sạch (root + bảng mức 1)"
    );
    assert_eq!(m.untyped_stats(u1).unwrap().used, 0, "U1 sạch (bảng lá)");
    m.revoke_cap_with_vm(&mut arch, fr).unwrap();
    m.check_objmem().unwrap();
}

/// **KT-417d** — `PageTable.Map` lần hai vào **cùng** VA với bảng **đã cài** phải đi tiếp đường
/// `map` (`AlreadyMapped`), và `protect` trên mapping do `PageTable.Map` tạo phải đổi được PTE.
#[test]
fn page_table_map_lan_hai_va_protect() {
    let (mut m, mut arch, u0, _u1) = machine();
    let vs = m.retype_vm_cap(&mut arch, u0, ObjType::VSpace, 0).unwrap();
    let pt = m
        .retype_vm_cap(&mut arch, u0, ObjType::PageTable, 12)
        .unwrap();
    let fr = m.retype_vm_cap(&mut arch, u0, ObjType::Frame, 12).unwrap();
    m.vm_pt_map(&mut arch, pt, vs, VA, fr, MapFlags::RW_NX_USER)
        .expect("PageTable.Map");
    // Cùng bảng, cùng VA ⇒ đã map.
    assert_eq!(
        m.vm_pt_map(&mut arch, pt, vs, VA, fr, MapFlags::RW_NX_USER)
            .unwrap_err(),
        KError::AlreadyMapped
    );
    // Bảng thứ hai cài vào VA đã có bảng lá khác ⇒ AlreadyMapped (không ghi đè bảng).
    let pt2 = m
        .retype_vm_cap(&mut arch, u0, ObjType::PageTable, 12)
        .unwrap();
    assert_eq!(
        m.vm_pt_map(&mut arch, pt2, vs, VA + 0x1000, fr, MapFlags::RW_NX_USER)
            .unwrap_err(),
        KError::AlreadyMapped
    );
    m.revoke_cap_with_vm(&mut arch, pt2).unwrap();
    // `protect` trên mapping vừa tạo: W → R (PTE lá trong bảng của caller).
    let ro = MapFlags {
        read: true,
        write: false,
        exec: false,
        user: true,
        device: false,
    };
    m.protect(&mut arch, vs, VA, ro).expect("protect R");
    let w = walk(&m, &arch, vs, VA);
    assert!(ro.matches_pte(w.raw));
    assert_eq!(m.vm_pt_unmap(&mut arch, pt, vs, VA), Ok(()));
    m.check_objmem().unwrap();
    m.revoke_cap_with_vm(&mut arch, vs).unwrap();
    m.revoke_cap_with_vm(&mut arch, fr).unwrap();
    m.check_objmem().unwrap();
}
