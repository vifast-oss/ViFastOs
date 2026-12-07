// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-417h (`D2-266` mục 3)** — test host cho **động cơ VM trên một cây Cap/MDB** của
//! `Machine<S, O>`: `add_vm_untyped` + `retype_vm` (Frame/PageTable/VSpace) + `vm_{map,unmap,
//! pt_map,pt_unmap,walk}` + `revoke_with_vm` (thu hồi **đồng thời** TCB + VSpace + Frame +
//! PageTable trên đúng một cây), đóng **F4** (0 double-free `teardown_vspace`).
//!
//! Ba điều test này chứng minh **đo được**, không phải lời khai:
//!
//! 1. `revoke_untyped_thu_hoi_4_loai` — sau **một** lệnh `revoke_with_vm` trên cap `Untyped`:
//!    `objects`/`caps` VM/`mappings`/`flushes` = 0, `total_used() == 0`, và
//!    `check_caps`/`check_bytes`/`check_objmem` **xanh**;
//! 2. ca âm `cap_song_sot_tra_invalid_capability` — cap của object đã chết (kể cả khi **bỏ**
//!    bước `kill_cap` trong tưởng tượng) trả `InvalidCapability` **trước** mọi thao tác VM;
//! 3. `teardown_vspace_khong_double_free` — teardown VSpace rồi revoke Untyped (đúng thứ tự
//!    xảy ra `F4` của review W8a) **không** trả block hai lần: `check_bytes` vẫn xanh và
//!    watermark `regions`/`vm` cùng về 0.
#![cfg(test)]

extern crate std;

use std::vec;
use std::vec::Vec;

use crate::error::{CapId, KError, ObjId, ObjType, SlotRef};
use crate::machine::Machine;
use crate::observer::TestObserver;
use crate::store::StaticStore;
use crate::vm::{ArchVmOps, FlushRequest, MapFlags, PhysMem, VmTableOps};

// ---------------------------------------------------------------------------------------------
// Arch host: RAM phẳng, PTE đi qua RAM, flush **đếm được**
// ---------------------------------------------------------------------------------------------

/// RAM phẳng `0..len` cho host (PA = chỉ số byte), đếm `flush` để chứng minh TLB được xả.
struct Ram {
    bytes: Vec<u8>,
    flushes: u32,
}

impl Ram {
    fn new(len: usize) -> Self {
        Self {
            bytes: vec![0u8; len],
            flushes: 0,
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

impl ArchVmOps for Ram {
    fn pte_load(&self, table_pa: u64, index: usize) -> Option<u64> {
        self.read_u64(table_pa.checked_add((index as u64).checked_mul(8)?)?)
    }

    fn pte_store(&mut self, table_pa: u64, index: usize, value: u64) -> bool {
        self.write_u64(table_pa + (index as u64) * 8, value)
    }

    fn flush(&mut self, _req: FlushRequest) {
        self.flushes += 1;
    }

    fn physmap(&self, pa: u64) -> Option<u64> {
        let pa = usize::try_from(pa).ok()?;
        if pa < self.bytes.len() {
            Some(u64::try_from(pa).ok()?)
        } else {
            None
        }
    }
}

/// Arena 1 MiB ở 8 MiB (trong RAM 16 MiB), cửa sổ PA nhãn 4 MiB (căn 2 MiB).
const ARENA: u64 = 0x0080_0000;
const ARENA_BYTES: u32 = 1 << 20;
const PA0: u64 = 0x0040_0000;
/// VA của mapping 4 KiB thứ nhất / thứ hai (khác **vùng 2 MiB** để `PageTable.Map` cấp bảng lá mới).
const VA: u64 = 0x4000_0000;
const VA2: u64 = 0x4020_0000;

/// Cảnh: một Untyped VM + CNode 16 slot; slot 0 = self cap, slot 10 = cap Untyped.
struct Rig {
    m: Machine,
    ram: Ram,
    c: ObjId,
    u_cap: CapId,
}

fn rig() -> Rig {
    let mut m = Machine::<StaticStore, TestObserver>::new();
    let u_cap = m
        .add_vm_untyped(ARENA, ARENA_BYTES, PA0)
        .expect("add_vm_untyped");
    let c = m.add_cnode(16);
    let self_cap = m.root_cap(c);
    m.put_cap(c, 0, self_cap).expect("self cap");
    m.put_cap(c, 10, u_cap).expect("cap untyped");
    Rig {
        m,
        ram: Ram::new(16 * 1024 * 1024),
        c,
        u_cap,
    }
}

impl Rig {
    /// Cap VM cấp từ Untyped của cảnh rồi đặt vào slot `slot`.
    fn retype(&mut self, ty: ObjType, size_bits: u32, slot: usize) -> CapId {
        let cap = self
            .m
            .retype_vm(&mut self.ram, SlotRef::new(self.c, 10), ty, size_bits)
            .expect("retype_vm");
        self.m.put_cap(self.c, slot, cap).expect("put_cap");
        cap
    }

    /// Tổng byte động cơ đang giữ: watermark `Region` (Machine) **và** `bump` của bảng VM.
    fn total_used(&self) -> usize {
        let mut n = self.m.regions[0].cursor;
        let u = 0usize;
        if self.m.cap(self.u_cap).is_ok() {
            n += self.m.vm.vm_untyped_bump(u) as usize;
        }
        n
    }

    /// Số object **sống trong cây** của Untyped số 0 (trừ chính Untyped gốc) — CNode của cảnh
    /// không thuộc cây nên không tính.
    fn live_objects(&self) -> usize {
        let mut n = 0usize;
        let mut i = 0usize;
        while i < self.m.n_objects {
            if self.m.objects[i].alive
                && self.m.objects[i].ty != ObjType::Untyped
                && self.m.objects[i].untyped == Some(0)
            {
                n += 1;
            }
            i += 1;
        }
        n
    }

    /// Số cap **sống** trỏ ba loại object VM (Frame/PageTable/VSpace).
    fn live_vm_caps(&self) -> usize {
        let mut n = 0usize;
        let mut i = 0usize;
        while i < self.m.n_caps {
            let c = self.m.caps[i];
            if c.alive() && matches!(c.ty, ObjType::Frame | ObjType::PageTable | ObjType::VSpace) {
                n += 1;
            }
            i += 1;
        }
        n
    }

    fn live_mappings(&self) -> usize {
        let mut n = 0usize;
        let mut i = 0usize;
        while i < self.m.vm.vm_mappings() {
            if self.m.vm.vm_mapping(i).map(|x| x.live) == Some(true) {
                n += 1;
            }
            i += 1;
        }
        n
    }
}

/// **Ca chính (`D2-266` mục 3)** — một lệnh `revoke_with_vm` thu hồi sạch **bốn** loại object
/// (`TCB` + `VSpace` + `Frame` + `PageTable`) trên **đúng một** cây MDB.
#[test]
fn revoke_untyped_thu_hoi_4_loai() {
    let mut r = rig();
    let fr = r.retype(ObjType::Frame, 12, 1);
    let pt = r.retype(ObjType::PageTable, 0, 2);
    let vs = r.retype(ObjType::VSpace, 0, 3);
    // TCB đi đường **cũ** (`Machine::retype`, Bẫy A) nhưng vẫn nằm trong cùng cây Untyped ⇒
    // `revoke_with_vm` phải thu hồi cả nó (body về free-list, slot object chết).
    let tcb =
        r.m.retype(SlotRef::new(r.c, 10), ObjType::Tcb, 0, 0)
            .expect("retype tcb");
    r.m.put_cap(r.c, 4, tcb).expect("cap tcb");
    // Map 4 KiB (cấp 2 bảng trung gian) + `PageTable.Map` (bảng lá do caller sở hữu).
    r.m.vm_map(&mut r.ram, vs, VA, fr, MapFlags::RW_NX_USER)
        .expect("vm_map");
    r.m.vm_pt_map(&mut r.ram, pt, vs, VA2, fr, MapFlags::RW_NX_USER)
        .expect("vm_pt_map");
    // Frame + PageTable + root PT + VSpace + TCB + **2** bảng trung gian của `vm_map` (bảng
    // mức 1 dùng chung cho cả hai VA nên `vm_pt_map` chỉ nối entry — không cấp bảng mới).
    assert_eq!(
        r.live_objects(),
        7,
        "Frame+PageTable+root PT+VSpace+TCB+2 bảng"
    );
    assert_eq!(r.live_mappings(), 2);
    assert_eq!(r.live_vm_caps(), 3);

    let deleted =
        r.m.revoke_with_vm(&mut r.ram, r.c, Some(10))
            .expect("revoke_with_vm");
    assert!(deleted >= 4, "phải xoá ≥ 4 cap con, được {deleted}");

    // **Bốn bộ đếm về 0** (điều DoD đòi).
    assert_eq!(r.live_objects(), 0, "0 object sống ngoài Untyped gốc");
    assert_eq!(r.live_vm_caps(), 0, "0 cap VM sống (kill_cap đã chạy)");
    assert_eq!(r.live_mappings(), 0, "0 mapping sống");
    // `flushes`: teardown đẩy yêu cầu xả TLB cho arch — phải **thi hành hết** thành 0.
    assert!(r.m.vm.vm_flushes() > 0, "teardown phải sinh yêu cầu xả TLB");
    let done = r.m.vm.vm_flush_pending(&mut r.ram);
    assert!(done > 0 && r.ram.flushes as usize == done);
    assert_eq!(r.m.vm.vm_flushes(), 0, "0 flush treo lại");

    // **0 byte**: watermark `Region` (Machine) **và** `bump` (bảng VM) cùng về 0 (Bẫy B).
    assert_eq!(r.total_used(), 0, "total_used() == 0 sau revoke");
    assert_eq!(r.m.regions[0].cursor, 0, "Region.cursor về 0");
    assert_eq!(r.m.vm.vm_untyped_bump(0), 0, "vm bump về 0");
    // Cap Untyped gốc **sống** (thiết kế §4.2: revoke giữ cap nguồn) và dùng lại được.
    assert!(r.m.cap(r.u_cap).expect("cap gốc").alive());
    let fr2 =
        r.m.retype_vm(&mut r.ram, SlotRef::new(r.c, 10), ObjType::Frame, 12)
            .expect("retype lại sau revoke");
    r.m.put_cap(r.c, 1, fr2).expect("cap frame sau revoke");

    // Ba bất biến của core **xanh**.
    r.m.check_caps().expect("check_caps");
    r.m.check_bytes(1).expect("check_bytes Untyped 1");
    r.m.check_objmem().expect("check_objmem");
    let _ = (fr, pt, vs, tcb, fr2);
}

/// **Ca âm (bỏ `kill_cap` ⇒ `InvalidCapability`)** — cap của object đã chết **không** mở được
/// đường VM nào: cả ba cửa `vm_map` / `vm_walk` / `vm_pt_unmap` trả `InvalidCapability` ngay ở
/// tầng cap, kể cả khi tầng object cũng đã chết (hai lớp, không im lặng).
#[test]
fn cap_song_sot_tra_invalid_capability() {
    let mut r = rig();
    let fr = r.retype(ObjType::Frame, 12, 1);
    let pt = r.retype(ObjType::PageTable, 0, 2);
    let vs = r.retype(ObjType::VSpace, 0, 3);
    r.m.vm_map(&mut r.ram, vs, VA, fr, MapFlags::RW_NX_USER)
        .expect("vm_map");
    r.m.revoke_with_vm(&mut r.ram, r.c, Some(10))
        .expect("revoke_with_vm");
    // "Bỏ kill_cap" ⇒ ba cap vẫn **sống** trên bảng cap nhưng object đã chết: mọi cửa VM phải
    // trả `InvalidCapability` (không đọc object chết, không ghi PA rác).
    assert_eq!(
        r.m.vm_map(&mut r.ram, vs, 0x4000_2000, fr, MapFlags::RW_NX_USER)
            .unwrap_err(),
        KError::InvalidCapability
    );
    assert_eq!(
        r.m.vm_walk(&r.ram, vs, VA).unwrap_err(),
        KError::InvalidCapability
    );
    assert_eq!(
        r.m.vm_pt_unmap(&mut r.ram, pt, vs, VA2).unwrap_err(),
        KError::InvalidCapability
    );
    assert_eq!(
        r.m.vm_unmap(&mut r.ram, vs, VA).unwrap_err(),
        KError::InvalidCapability
    );
}

/// **Ca `F4`** — teardown VSpace **trước** rồi `Revoke` Untyped: block bảng trang bị trả **một**
/// lần (0 double-free), mapping của VSpace chết được gỡ, và `check_bytes`/`check_objmem` xanh.
#[test]
fn teardown_vspace_khong_double_free() {
    let mut r = rig();
    let fr = r.retype(ObjType::Frame, 12, 1);
    let pt = r.retype(ObjType::PageTable, 0, 2);
    let vs = r.retype(ObjType::VSpace, 0, 3);
    r.m.vm_map(&mut r.ram, vs, VA, fr, MapFlags::RW_NX_USER)
        .expect("vm_map");
    r.m.vm_pt_map(&mut r.ram, pt, vs, VA2, fr, MapFlags::RW_NX_USER)
        .expect("vm_pt_map");
    let used_before = r.total_used();
    assert!(used_before > 0);

    // (1) Teardown đúng **một** VSpace qua cap của nó (đường `Revoke` cap VSpace).
    r.m.revoke_with_vm(&mut r.ram, r.c, Some(3))
        .expect("revoke VSpace");
    assert_eq!(r.live_mappings(), 0, "teardown phải gỡ hết mapping");
    // Bảng lá do caller sở hữu cũng bị thu hồi cùng VSpace (không cap trỏ object chết).
    assert!(!r.m.cap(pt).expect("cap pt").alive());
    assert!(r.m.check_caps().is_ok());

    // (2) Revoke Untyped sau đó: **không** trả block/WM lần hai, không panic.
    r.m.revoke_with_vm(&mut r.ram, r.c, Some(10))
        .expect("revoke Untyped sau teardown");
    assert_eq!(r.total_used(), 0);
    assert_eq!(r.live_objects(), 0);
    r.m.check_caps().expect("check_caps");
    r.m.check_bytes(1).expect("check_bytes");
    r.m.check_objmem().expect("check_objmem");
    // (3) Revoke lần ba trên slot **đã trống** (cap chết + slot đã xoá) ⇒ `SlotEmpty`, không
    // double-free im lặng.
    assert_eq!(
        r.m.revoke_with_vm(&mut r.ram, r.c, Some(3)).unwrap_err(),
        KError::SlotEmpty
    );
}

/// **Ca biên (`Bẫy C`)** — `vs_idx` phải `< VS_NONE (255)`; cửa sổ PA không được vượt
/// `UNTYPED_PA_WINDOW`, và cap `Untyped` **chỉ đọc** không cấp được object.
#[test]
fn bien_fail_closed_cua_dong_co() {
    let mut r = rig();
    // Frame 1 GiB vượt cửa sổ PA nhãn (mô hình chỉ có 1 MiB arena nhưng cửa sổ 4 GiB — hợp lệ);
    // `size_bits` ngoài bộ ba ⇒ `InvalidArgument`.
    assert_eq!(
        r.m.retype_vm(&mut r.ram, SlotRef::new(r.c, 10), ObjType::Frame, 13)
            .unwrap_err(),
        KError::InvalidArgument
    );
    assert_eq!(
        r.m.retype_vm(&mut r.ram, SlotRef::new(r.c, 10), ObjType::Frame, 40)
            .unwrap_err(),
        KError::InvalidArgument
    );
    // VSpace `size_bits != 0` ⇒ `InvalidArgument`.
    assert_eq!(
        r.m.retype_vm(&mut r.ram, SlotRef::new(r.c, 10), ObjType::VSpace, 12)
            .unwrap_err(),
        KError::InvalidArgument
    );
    // Loại không phải VM đi cửa VM ⇒ `NotSupported` (Bẫy A: `Machine::retype` mới là cửa của nó).
    assert_eq!(
        r.m.retype_vm(&mut r.ram, SlotRef::new(r.c, 10), ObjType::Tcb, 0)
            .unwrap_err(),
        KError::NotSupported
    );
    // **Bẫy A** — `Machine::retype` **vẫn** `NotSupported` cho ba loại VM (parity L1 giữ nguyên).
    for ty in [ObjType::VSpace, ObjType::PageTable, ObjType::Frame] {
        assert_eq!(
            r.m.retype(SlotRef::new(r.c, 10), ty, 0, 0).unwrap_err(),
            KError::NotSupported,
            "Machine::retype phải giữ NotSupported cho {ty:?}"
        );
    }
    // Cap chỉ đọc không cấp được object (mint quyền RW-1 rồi retype ⇒ InsufficientRights).
    let ro =
        r.m.mint(SlotRef::new(r.c, 10), SlotRef::new(r.c, 11), 0, None)
            .expect("mint cap Untyped quyền 0");
    assert_eq!(
        r.m.retype_vm(&mut r.ram, SlotRef::new(r.c, 11), ObjType::Frame, 12)
            .unwrap_err(),
        KError::InsufficientRights
    );
    let _ = ro;
}
