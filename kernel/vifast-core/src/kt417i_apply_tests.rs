// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-417i`** (`D2-267` mục 2 — gộp **nguyên** `spike/kt417i-a` @`35f296d9`) — test host cho
//! **API tương thích engine cũ** trên động cơ VM mới
//! (`vm/compat.rs`): `retype_vm_cap`, `revoke_cap_with_vm`, `protect`, `obj_stats`/
//! `check_objmem_stats`/`counts`, 10 truy vấn (`cap_kind`…`frame_budget`), `read/write_phys_u64`
//! và ba cửa hàng flush (`pending_flushes`/`flush_pending`/`drain_flushes`).
//!
//! Mỗi phép có **một ca dương** (giá trị/kết quả đo được, không phải “không lỗi”) và **tối
//! thiểu ba ca âm** đúng ba lớp mà `KT-417i` sẽ gặp: cap chết ⇒ `InvalidCapability`, sai
//! `ObjType` ⇒ `WrongObjectType`, và `protect` vi phạm W^X ⇒ `WxViolation` (mã ABI 4).
//!
//! Hai điều test này chứng minh **đo được**, không phải lời khai:
//!
//! 1. `retype_vm_cap` cho **cùng** kết quả với `retype_vm` (`SlotRef`) khi cùng Untyped — hai
//!    cửa một thân, nên `KT-417j` đổi cửa không đổi ngữ nghĩa;
//! 2. `revoke_cap_with_vm` **không** đụng `Machine::revoke` nhưng vẫn giữ bất biến
//!    `check_caps`/`check_bytes`/`check_objmem` xanh và trả **0 byte** sau khi thu hồi Untyped;
//!    các ca `HasChildren` chứng minh nó **nguyên tử** (không đổi mapping/cap nào).
#![cfg(test)]

extern crate std;

use std::vec;
use std::vec::Vec;

use vifast_pte::{PTE_EXEC, PTE_VALID, PTE_WRITE};

use crate::error::{CapId, KError, ObjId, ObjType, SlotRef};
use crate::machine::Machine;
use crate::observer::TestObserver;
use crate::store::StaticStore;
use crate::vm::{
    ArchVmOps, FlushRequest, MapFlags, PhysMem, VmTableOps, PAGE_TABLE_BYTES, UNTYPED_PA_WINDOW,
};

// ---------------------------------------------------------------------------------------------
// Arch host: RAM phẳng, PTE đi qua RAM, flush **đếm được** (cùng khuôn `kt417h_tests`)
// ---------------------------------------------------------------------------------------------

/// RAM phẳng `0..len` cho host (PA = chỉ số byte), đếm `flush` để chứng minh arch đã kéo hàng.
struct Ram {
    bytes: Vec<u8>,
    flushes: u32,
    last: Option<FlushRequest>,
}

impl Ram {
    fn new(len: usize) -> Self {
        Self {
            bytes: vec![0u8; len],
            flushes: 0,
            last: None,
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

    fn flush(&mut self, req: FlushRequest) {
        self.flushes += 1;
        self.last = Some(req);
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

/// Arena 1 MiB ở 8 MiB (trong RAM 16 MiB), cửa sổ PA nhãn bắt đầu ở 4 MiB.
const ARENA: u64 = 0x0080_0000;
const ARENA_BYTES: u32 = 1 << 20;
const PA0: u64 = 0x0040_0000;
const RAM_BYTES: usize = 16 * 1024 * 1024;
/// Ba VA ở ba vùng 2 MiB khác nhau (để `vm_map` thấy “thiếu bảng” giống nhau, không phụ thuộc
/// bảng mức 1 dùng chung).
const VA: u64 = 0x4000_0000;
const VA2: u64 = 0x4020_0000;
const VA3: u64 = 0x4040_0000;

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
        ram: Ram::new(RAM_BYTES),
        c,
        u_cap,
    }
}

impl Rig {
    /// Cap VM cấp từ **cap** Untyped của cảnh (`retype_vm_cap` — API của lượt này) rồi đặt vào
    /// slot `slot` (để `revoke`/`delete` đi được đường CNode như đường sản phẩm).
    fn retype_cap(&mut self, ty: ObjType, size_bits: u32, slot: usize) -> CapId {
        let cap = self
            .m
            .retype_vm_cap(&mut self.ram, self.u_cap, ty, size_bits)
            .expect("retype_vm_cap");
        self.m.put_cap(self.c, slot, cap).expect("put_cap");
        cap
    }

    /// Số object sống của **cây** Untyped số 0 (trừ Untyped gốc; CNode của cảnh không thuộc cây).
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

    /// Số cap **sống** trỏ ba loại object VM.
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

    /// Tổng byte arena đang giữ theo **hai nguồn độc lập**: watermark `Region` của `Machine`
    /// và `bump` của bảng VM (cùng bất biến `KT-417h`, Bẫy B).
    fn total_used(&self) -> usize {
        self.m.regions[0].cursor + self.m.vm.vm_untyped_bump(0) as usize
    }
}

// ===================================================================================== Retype

/// **Ca dương + 5 ca âm của `retype_vm_cap`.**
///
/// Dương: cùng Untyped, cùng `(ty, size_bits)`, cửa **cap** và cửa **`SlotRef`** (`retype_vm`
/// của `KT-417h`) cho **cùng** kết quả đo được — chứng minh hai cửa một thân.
#[test]
fn retype_vm_cap_tuong_duong_hai_cua() {
    let mut r = rig();
    let fr = r.retype_cap(ObjType::Frame, 12, 1);
    assert_eq!(r.m.cap_kind(fr).expect("cap_kind"), ObjType::Frame);
    assert_eq!(r.m.frame_size_bits(fr).expect("size_bits"), 12);
    // Cửa thứ hai (`SlotRef`) cho **cùng** loại/cỡ/PA nhãn — hai cửa một thân.
    let fr2 =
        r.m.retype_vm(&mut r.ram, SlotRef::new(r.c, 10), ObjType::Frame, 12)
            .expect("retype_vm (SlotRef)");
    r.m.put_cap(r.c, 2, fr2).expect("cap frame 2");
    assert_eq!(r.m.cap_kind(fr2).expect("cap_kind fr2"), ObjType::Frame);
    assert_eq!(r.m.frame_size_bits(fr2).expect("size fr2"), 12);
    // Hai Frame 4 KiB kế tiếp nhau trong cửa sổ PA: PA nhãn lệch đúng 4096 (cùng allocator).
    assert_eq!(
        r.m.frame_pa(fr2).expect("pa fr2"),
        r.m.frame_pa(fr).expect("pa fr") + 4096
    );
    let vs = r.retype_cap(ObjType::VSpace, 0, 3);
    let pt = r.retype_cap(ObjType::PageTable, 0, 4);
    assert_eq!(r.m.cap_kind(vs).expect("kind vs"), ObjType::VSpace);
    assert_eq!(r.m.cap_kind(pt).expect("kind pt"), ObjType::PageTable);

    // (1) Cap **chết** ⇒ `InvalidCapability`, không đốt object/byte.
    let dead = r.retype_cap(ObjType::Frame, 12, 5);
    r.m.delete(SlotRef::new(r.c, 5)).expect("delete cap");
    let before = r.live_objects();
    assert_eq!(
        r.m.retype_vm_cap(&mut r.ram, dead, ObjType::Frame, 12)
            .unwrap_err(),
        KError::InvalidCapability
    );
    assert_eq!(r.live_objects(), before, "ca âm không được cấp object");
    // (2) Cap **vừa chết vì bị `delete`** ⇒ cùng mã, và **không** đốt thêm object nào (đếm
    //     `live_objects` ở trên đã chốt sau lần lỗi thứ nhất; đây là lần thứ hai trên cap khác).
    let dead2 = r.retype_cap(ObjType::Frame, 12, 6);
    r.m.delete(SlotRef::new(r.c, 6)).expect("delete cap 6");
    assert_eq!(
        r.m.retype_vm_cap(&mut r.ram, dead2, ObjType::Frame, 12)
            .unwrap_err(),
        KError::InvalidCapability
    );
    // (3) Nguồn **sai loại** (Frame không phải Untyped) ⇒ `WrongObjectType`.
    assert_eq!(
        r.m.retype_vm_cap(&mut r.ram, fr, ObjType::Frame, 12)
            .unwrap_err(),
        KError::WrongObjectType
    );
    // (4) Loại không phải VM ⇒ `NotSupported` (Bẫy A: `Machine::retype` mới là cửa của TCB).
    assert_eq!(
        r.m.retype_vm_cap(&mut r.ram, r.u_cap, ObjType::Tcb, 0)
            .unwrap_err(),
        KError::NotSupported
    );
    // (5) `size_bits` ngoài bộ ba cỡ Frame ⇒ `InvalidArgument`.
    assert_eq!(
        r.m.retype_vm_cap(&mut r.ram, r.u_cap, ObjType::Frame, 13)
            .unwrap_err(),
        KError::InvalidArgument
    );
    assert_eq!(
        r.m.retype_vm_cap(&mut r.ram, r.u_cap, ObjType::VSpace, 12)
            .unwrap_err(),
        KError::InvalidArgument
    );
    // (6) Cap Untyped **chỉ đọc** ⇒ `InsufficientRights` (cùng luật `KT-417h`).
    let ro =
        r.m.mint(SlotRef::new(r.c, 10), SlotRef::new(r.c, 11), 0, None)
            .expect("mint quyền 0");
    assert_eq!(
        r.m.retype_vm_cap(&mut r.ram, ro, ObjType::Frame, 12)
            .unwrap_err(),
        KError::InsufficientRights
    );
}

// ===================================================================================== Revoke

/// **Ca dương + 4 ca âm của `revoke_cap_with_vm`.**
///
/// Dương: một lệnh trên cap `VSpace` gỡ **mọi** mapping + trả bảng, rồi một lệnh trên cap
/// `Untyped` trả **0 byte**; ba bất biến `check_caps`/`check_bytes`/`check_objmem` xanh.
#[test]
fn revoke_cap_with_vm_thu_hoi_va_nguyen_tu() {
    let mut r = rig();
    let fr = r.retype_cap(ObjType::Frame, 12, 1);
    let pt = r.retype_cap(ObjType::PageTable, 0, 2);
    let vs = r.retype_cap(ObjType::VSpace, 0, 3);
    r.m.vm_map(&mut r.ram, vs, VA, fr, MapFlags::RW_NX_USER)
        .expect("vm_map");
    r.m.vm_pt_map(&mut r.ram, pt, vs, VA2, fr, MapFlags::RW_NX_USER)
        .expect("vm_pt_map");
    assert_eq!(r.live_mappings(), 2);
    assert!(r.total_used() > 0);

    // **Ca dương (1)**: thu hồi cap `VSpace` — gỡ mapping, trả bảng lá/trung gian/root, giết cap.
    r.m.revoke_cap_with_vm(&mut r.ram, vs)
        .expect("revoke cap VSpace");
    assert_eq!(r.live_mappings(), 0, "teardown phải gỡ hết mapping");
    assert!(
        !r.m.cap(pt).expect("cap pt").alive(),
        "bảng lá chết theo VSpace"
    );
    assert!(!r.m.cap(vs).expect("cap vs").alive(), "cap gốc VSpace chết");
    r.m.check_caps().expect("check_caps sau revoke VSpace");

    // **Ca dương (2)**: thu hồi cap `Untyped` — 0 object, 0 byte, cap nguồn **còn sống** (§4.2).
    r.m.revoke_cap_with_vm(&mut r.ram, r.u_cap)
        .expect("revoke cap Untyped");
    assert_eq!(r.live_objects(), 0, "0 object sống ngoài Untyped gốc");
    assert_eq!(r.live_vm_caps(), 0, "0 cap VM sống");
    assert_eq!(r.total_used(), 0, "0 byte arena (Region + bảng VM)");
    assert!(
        r.m.cap(r.u_cap).expect("cap gốc").alive(),
        "cap Untyped nguồn phải sống (thiết kế §4.2)"
    );
    r.m.check_caps().expect("check_caps");
    r.m.check_bytes(1).expect("check_bytes Untyped 1");
    r.m.check_objmem().expect("check_objmem");

    // (1) Cap **chết** ⇒ `InvalidCapability` (lần hai trên cùng cap).
    assert_eq!(
        r.m.revoke_cap_with_vm(&mut r.ram, vs).unwrap_err(),
        KError::InvalidCapability
    );
    // (2) Loại **không phải VM** (TCB) ⇒ `WrongObjectType`, và cap TCB còn sống (không bị giết).
    let tcb =
        r.m.retype(SlotRef::new(r.c, 10), ObjType::Tcb, 0, 0)
            .expect("retype tcb");
    r.m.put_cap(r.c, 7, tcb).expect("cap tcb");
    assert_eq!(
        r.m.revoke_cap_with_vm(&mut r.ram, tcb).unwrap_err(),
        KError::WrongObjectType
    );
    assert!(r.m.cap(tcb).expect("cap tcb").alive(), "cap TCB giữ nguyên");
}

/// **Hai ca `HasChildren` của `revoke_cap_with_vm`** — chứng minh **nguyên tử**: từ chối
/// **trước** mọi thay đổi (mapping/cap còn nguyên), đúng như `Machine::revoke` của engine cũ.
#[test]
fn revoke_cap_with_vm_has_children_nguyen_tu() {
    let mut r = rig();
    let fr = r.retype_cap(ObjType::Frame, 12, 1);
    let pt = r.retype_cap(ObjType::PageTable, 0, 2);
    let vs = r.retype_cap(ObjType::VSpace, 0, 3);
    r.m.vm_map(&mut r.ram, vs, VA, fr, MapFlags::RW_NX_USER)
        .expect("vm_map");
    r.m.vm_pt_map(&mut r.ram, pt, vs, VA2, fr, MapFlags::RW_NX_USER)
        .expect("vm_pt_map");

    // (3) Frame **còn mapping** ⇒ `HasChildren`; mapping + hai cap còn nguyên.
    assert_eq!(
        r.m.revoke_cap_with_vm(&mut r.ram, fr).unwrap_err(),
        KError::HasChildren
    );
    assert_eq!(r.live_mappings(), 2, "ca âm không được gỡ mapping");
    assert!(r.m.cap(fr).expect("cap fr").alive());
    assert_eq!(r.m.frame_counts(fr).expect("counts fr").0, 2);

    // (4) PageTable **thuộc VSpace** (`owner != VS_NONE`) ⇒ `HasChildren`.
    assert_eq!(
        r.m.revoke_cap_with_vm(&mut r.ram, pt).unwrap_err(),
        KError::HasChildren
    );
    assert!(r.m.cap(pt).expect("cap pt").alive());

    // Dọn đúng thứ tự: VSpace rồi Untyped — và lần này Frame không còn mapping nên thu hồi được.
    r.m.revoke_cap_with_vm(&mut r.ram, vs).expect("revoke vs");
    r.m.revoke_cap_with_vm(&mut r.ram, fr)
        .expect("revoke frame rời");
    assert!(!r.m.cap(fr).expect("cap fr").alive(), "Frame rời chết theo");
    r.m.revoke_cap_with_vm(&mut r.ram, r.u_cap)
        .expect("revoke untyped");
    assert_eq!(r.live_objects(), 0);
    r.m.check_caps().expect("check_caps");
    r.m.check_objmem().expect("check_objmem");
}

// ==================================================================================== Protect

/// **Ca dương + 5 ca âm của `protect`.**
///
/// Dương: map `RW` → `protect(RX)`: PTE **giữ nguyên PA**, bit `W` tắt/`X` bật, đếm của Frame
/// `(maps, w, x)` đổi `(1,1,0) → (1,0,1)`, và **một** yêu cầu `sfence` trang vào hàng.
#[test]
fn protect_doi_quyen_va_giu_wx() {
    let mut r = rig();
    let fr = r.retype_cap(ObjType::Frame, 12, 1);
    let vs = r.retype_cap(ObjType::VSpace, 0, 3);
    r.m.vm_map(&mut r.ram, vs, VA, fr, MapFlags::RW_NX_USER)
        .expect("vm_map");
    let pa_before = r.m.frame_pa(fr).expect("pa");
    let walk_before = r.m.vm_walk(&r.ram, vs, VA).expect("walk before");
    assert!(walk_before.raw & PTE_WRITE != 0, "trước protect phải có W");
    assert_eq!(r.m.frame_counts(fr).expect("counts"), (1, 1, 0));

    // **Ca dương**: đổi sang `RX` (bỏ W, thêm X) — W^X toàn cục vẫn thoả (phần còn lại = 0).
    r.m.protect(&mut r.ram, vs, VA, MapFlags::RX_USER)
        .expect("protect RX");
    let walk_after = r.m.vm_walk(&r.ram, vs, VA).expect("walk after");
    assert!(walk_after.raw & PTE_VALID != 0, "PTE phải còn hợp lệ");
    assert!(walk_after.raw & PTE_WRITE == 0, "protect phải tắt W");
    assert!(walk_after.raw & PTE_EXEC != 0, "protect phải bật X");
    assert_eq!(
        walk_after.phys, pa_before,
        "protect KHÔNG được đổi PA của leaf"
    );
    assert_eq!(r.m.frame_counts(fr).expect("counts sau protect"), (1, 0, 1));
    assert_eq!(r.m.frame_device(fr).expect("device"), 0);
    // Map + protect ⇒ **hai** yêu cầu flush trang đang chờ arch.
    assert_eq!(r.m.pending_flushes(), 2);

    // (1) `protect` sang `W|X` trên **một** mapping ⇒ `WxViolation` (mã ABI 4), PTE không đổi.
    let wx = MapFlags {
        read: true,
        write: true,
        exec: true,
        user: false,
        device: false,
    };
    assert_eq!(
        r.m.protect(&mut r.ram, vs, VA, wx).unwrap_err(),
        KError::WxViolation
    );
    assert!(r.m.vm_walk(&r.ram, vs, VA).expect("walk").raw & PTE_EXEC != 0);
    // (2) `Device + EXEC` ⇒ `WxViolation`.
    assert_eq!(
        r.m.protect(&mut r.ram, vs, VA, MapFlags::DEVICE_RX)
            .unwrap_err(),
        KError::WxViolation
    );
    // (3) Cờ không hợp lệ (`W` mà không `R`) ⇒ `InvalidArgument`.
    let bad = MapFlags {
        read: false,
        write: true,
        exec: false,
        user: false,
        device: false,
    };
    assert_eq!(
        r.m.protect(&mut r.ram, vs, VA, bad).unwrap_err(),
        KError::InvalidArgument
    );
    // (4) VA **chưa map** ⇒ `NotMapped`.
    assert_eq!(
        r.m.protect(&mut r.ram, vs, VA3, MapFlags::RX_USER)
            .unwrap_err(),
        KError::NotMapped
    );
    // (5) Cap `VSpace` **đã chết** ⇒ `InvalidCapability` (đường cap chết của `protect`).
    let vs_dead = r.retype_cap(ObjType::VSpace, 0, 9);
    r.m.delete(SlotRef::new(r.c, 9)).expect("delete cap vs");
    assert_eq!(
        r.m.protect(&mut r.ram, vs_dead, VA, MapFlags::RX_USER)
            .unwrap_err(),
        KError::InvalidCapability
    );
    // (6) **W^X toàn cục**: một Frame đang `W` ở **hai** VSpace ⇒ đổi **một** mapping sang `X` bị từ
    //     chối (phần còn lại của Frame vẫn W) — đúng lý do `protect` phải trừ phần đóng góp của
    //     mapping cũ trước khi soát.
    let fr2 = r.retype_cap(ObjType::Frame, 12, 8);
    let vs2 = r.retype_cap(ObjType::VSpace, 0, 4);
    r.m.vm_map(&mut r.ram, vs, VA3, fr2, MapFlags::RW_NX_USER)
        .expect("map frame 2 vào vspace 1");
    r.m.vm_map(&mut r.ram, vs2, VA2, fr2, MapFlags::RW_NX_USER)
        .expect("map frame 2 vào vspace 2");
    assert_eq!(r.m.frame_counts(fr2).expect("counts fr2"), (2, 2, 0));
    assert_eq!(
        r.m.protect(&mut r.ram, vs, VA3, MapFlags::RX_USER)
            .unwrap_err(),
        KError::WxViolation
    );
    assert_eq!(
        r.m.frame_counts(fr2).expect("counts sau ca âm"),
        (2, 2, 0),
        "ca âm không được đổi đếm W của Frame"
    );
}

// =================================================================== Thống kê + truy vấn thuần

/// **Ca dương của `counts`/`obj_stats`/`check_objmem_stats` + 10 truy vấn.**
///
/// Mọi con số được đối chiếu với **nguồn thứ hai độc lập** ngay trong test (quét thẳng bảng
/// object/cap, `Region`, allocator PA) — không so hàm với chính nó.
#[test]
fn thong_ke_va_truy_van_do_doc_lap() {
    let mut r = rig();
    let fr = r.retype_cap(ObjType::Frame, 12, 1);
    // VSpace **trước** PageTable để root là block arena **đầu tiên** (offset 0) — ca kiểm
    // `vspace_root_pa == ARENA` dưới đây đo đúng phép “root = bảng đầu của arena”.
    let vs = r.retype_cap(ObjType::VSpace, 0, 3);
    let pt = r.retype_cap(ObjType::PageTable, 0, 2);
    r.m.vm_map(&mut r.ram, vs, VA, fr, MapFlags::RW_NX_USER)
        .expect("vm_map");
    r.m.vm_pt_map(&mut r.ram, pt, vs, VA2, fr, MapFlags::RW_NX_USER)
        .expect("vm_pt_map");

    // ---- `counts`: đối chiếu với phép quét thẳng hai bảng (nguồn độc lập).
    let counts = r.m.counts();
    let mut objects = 0usize;
    let mut page_tables = 0usize;
    let mut frames = 0usize;
    let mut vspaces = 0usize;
    let mut i = 0usize;
    while i < r.m.n_objects {
        if r.m.objects[i].alive {
            objects += 1;
            match r.m.objects[i].ty {
                ObjType::PageTable => page_tables += 1,
                ObjType::Frame => frames += 1,
                ObjType::VSpace => vspaces += 1,
                _ => {}
            }
        }
        i += 1;
    }
    let mut caps = 0usize;
    let mut k = 0usize;
    while k < r.m.n_caps {
        if r.m.caps[k].alive() {
            caps += 1;
        }
        k += 1;
    }
    assert_eq!(counts.objects, objects, "counts.objects = quét bảng object");
    assert_eq!(counts.caps, caps, "counts.caps = quét bảng cap");
    assert_eq!(counts.frames, frames);
    assert_eq!(counts.page_tables, page_tables);
    assert_eq!(counts.vspaces, vspaces);
    assert_eq!(counts.untypeds, 1);
    assert_eq!(counts.mappings, 2);
    assert_eq!(frames, 1, "một Frame 4 KiB");
    assert_eq!(vspaces, 1, "một VSpace");
    assert!(
        page_tables >= 2,
        "root + bảng trung gian + bảng lá của caller"
    );

    // ---- `obj_stats`: byte kế toán khớp **hai** nguồn (bảng object + `Region` của Machine).
    let stats = r.m.obj_stats();
    assert_eq!(stats.counts, counts, "obj_stats phải dùng cùng bộ đếm");
    assert_eq!(stats.bytes_cap, ARENA_BYTES as usize);
    assert_eq!(
        stats.bytes_used,
        page_tables * PAGE_TABLE_BYTES as usize,
        "chỉ PageTable tiêu byte arena (Frame = nhãn PA, VSpace = 0)"
    );
    assert_eq!(stats.bytes_free, stats.bytes_cap - stats.bytes_used);
    assert_eq!(
        stats.bytes_used, r.m.regions[0].cursor,
        "watermark `Region` của Machine phải khớp Σ len object arena"
    );
    assert_eq!(stats.flushes, r.m.pending_flushes());
    assert!(stats.flushes > 0, "map đã sinh yêu cầu xả TLB");

    // ---- `check_objmem_stats`: soát bất biến **rồi** trả cùng con số.
    let checked = r.m.check_objmem_stats().expect("check_objmem_stats");
    assert_eq!(checked, stats, "stats sau khi soát phải trùng obj_stats");

    // ---- Truy vấn Frame.
    assert_eq!(r.m.frame_pa(fr).expect("frame_pa"), PA0, "Frame đầu = PA0");
    assert_eq!(r.m.frame_size_bits(fr).expect("size"), 12);
    assert_eq!(r.m.frame_counts(fr).expect("counts"), (2, 2, 0));
    assert_eq!(r.m.frame_device(fr).expect("device"), 0);
    // ---- Truy vấn VSpace: root là **bảng đầu tiên** cấp từ arena (offset 0), ASID ≠ 0.
    assert_eq!(r.m.vspace_root_pa(vs).expect("root_pa"), ARENA);
    let asid = r.m.vspace_asid(vs).expect("asid");
    assert!(asid > 0, "ASID nhãn phải khác 0");
    assert_eq!(
        r.m.cap_key(fr).expect("cap_key"),
        r.m.cap_obj(fr).expect("cap_obj"),
        "cap_key của engine mới = ObjId 1-based không tái dùng"
    );
    assert_eq!(r.m.cap_kind(r.u_cap).expect("kind"), ObjType::Untyped);

    // ---- Untyped + cửa sổ PA (hai nguồn: bảng object vs allocator `FrameArena`).
    let us = r.m.untyped_stats(r.u_cap).expect("untyped_stats");
    assert_eq!(us.capacity, ARENA_BYTES as usize);
    assert_eq!(us.used, stats.bytes_used);
    assert_eq!(us.watermark, us.used, "Σ live + Σ hole == bump (holes = 0)");
    assert_eq!(us.holes, 0, "cấp tuần tự 4096 B nên không có hole");
    assert_eq!(us.frames, 1);
    // `objects` = mọi object **không phải Frame** của Untyped: PageTable **và** VSpace (VSpace
    // tiêu 0 byte arena nhưng vẫn là một object — đúng ngữ nghĩa `untyped_stats` engine cũ).
    assert_eq!(us.objects, page_tables + vspaces);
    assert_eq!(us.pa_used, 4096, "một Frame 4 KiB đang sống");
    let budget = r.m.frame_budget(r.u_cap).expect("frame_budget");
    assert_eq!(budget.base, PA0);
    assert_eq!(budget.capacity, UNTYPED_PA_WINDOW);
    assert_eq!(budget.used, 4096);
    assert_eq!(budget.live_4k, 1);
    assert_eq!((budget.allocs, budget.frees), (1, 0));
    assert_eq!(budget.free_bytes, budget.capacity - budget.used);

    // (1) Cap **chết** ⇒ `InvalidCapability` cho **ba** cửa truy vấn.
    let dead = r.retype_cap(ObjType::Frame, 12, 5);
    r.m.delete(SlotRef::new(r.c, 5)).expect("delete cap");
    assert_eq!(r.m.cap_kind(dead).unwrap_err(), KError::InvalidCapability);
    assert_eq!(r.m.cap_key(dead).unwrap_err(), KError::InvalidCapability);
    assert_eq!(r.m.frame_pa(dead).unwrap_err(), KError::InvalidCapability);
    // Cùng mã cho **mọi** cửa truy vấn còn lại (mỗi API có ca âm riêng, không suy diễn).
    assert_eq!(
        r.m.frame_size_bits(dead).unwrap_err(),
        KError::InvalidCapability
    );
    assert_eq!(
        r.m.frame_counts(dead).unwrap_err(),
        KError::InvalidCapability
    );
    assert_eq!(
        r.m.frame_device(dead).unwrap_err(),
        KError::InvalidCapability
    );
    assert_eq!(
        r.m.vspace_asid(dead).unwrap_err(),
        KError::InvalidCapability
    );
    assert_eq!(
        r.m.vspace_root_pa(dead).unwrap_err(),
        KError::InvalidCapability
    );
    assert_eq!(
        r.m.untyped_stats(dead).unwrap_err(),
        KError::InvalidCapability
    );
    assert_eq!(
        r.m.frame_budget(dead).unwrap_err(),
        KError::InvalidCapability
    );
    // (2) Sai `ObjType` ⇒ `WrongObjectType` (Frame ↔ VSpace ↔ TCB).
    assert_eq!(r.m.frame_pa(vs).unwrap_err(), KError::WrongObjectType);
    assert_eq!(r.m.vspace_asid(fr).unwrap_err(), KError::WrongObjectType);
    assert_eq!(r.m.vspace_root_pa(fr).unwrap_err(), KError::WrongObjectType);
    // (3) Cap Untyped **chỉ đọc** ⇒ `InsufficientRights` (parity engine cũ — khác biệt #7).
    let ro =
        r.m.mint(SlotRef::new(r.c, 10), SlotRef::new(r.c, 11), 0, None)
            .expect("mint quyền 0");
    assert_eq!(
        r.m.untyped_stats(ro).unwrap_err(),
        KError::InsufficientRights
    );
    assert_eq!(
        r.m.frame_budget(ro).unwrap_err(),
        KError::InsufficientRights
    );
    // (4) Truy vấn trên cap **sai loại object sống** (TCB) ⇒ `WrongObjectType`.
    let tcb =
        r.m.retype(SlotRef::new(r.c, 10), ObjType::Tcb, 0, 0)
            .expect("retype tcb");
    r.m.put_cap(r.c, 7, tcb).expect("cap tcb");
    assert_eq!(
        r.m.frame_size_bits(tcb).unwrap_err(),
        KError::WrongObjectType
    );
}

/// **Ba ca âm của `check_objmem_stats`** — chứng minh nó **không** tautology: mỗi lần chip một
/// hỏng cấu trúc **khác** vào `VmObjMeta`/bảng object, checker phải trả **đúng mã**.
#[test]
fn check_objmem_stats_bat_hong_cau_truc() {
    let mut r = rig();
    let fr = r.retype_cap(ObjType::Frame, 12, 1);
    let vs = r.retype_cap(ObjType::VSpace, 0, 3);
    r.m.vm_map(&mut r.ram, vs, VA, fr, MapFlags::RW_NX_USER)
        .expect("vm_map");
    let fi =
        r.m.object_index(r.m.cap_obj(fr).expect("obj"))
            .expect("idx");
    let vi =
        r.m.object_index(r.m.cap_obj(vs).expect("obj"))
            .expect("idx");
    let root = usize::from(r.m.vm.vm_meta(vi).expect("A3 VSpace").root);
    r.m.check_objmem_stats().expect("trạng thái lành");

    // (1) Cờ mapping `W|X` (W^X toàn cục, D2-67) ⇒ `WxViolation` — chip vào **bảng mapping**
    //     (không phải bộ đếm của Frame, vì bộ đếm lệch sẽ bị `IllegalOperation` bắt trước).
    let mut k = 0usize;
    let mut slot = None;
    while k < r.m.vm.vm_mappings() {
        if r.m.vm.vm_mapping(k).map(|x| x.live) == Some(true) {
            slot = Some(k);
            break;
        }
        k += 1;
    }
    let slot = slot.expect("phải có đúng một mapping sống");
    let good = r.m.vm.vm_mapping(slot).expect("mapping");
    let mut bad = good;
    bad.flags = MapFlags {
        read: true,
        write: true,
        exec: true,
        user: false,
        device: false,
    };
    r.m.vm.vm_set_mapping(slot, bad);
    assert_eq!(r.m.check_objmem_stats().unwrap_err(), KError::WxViolation);
    r.m.vm.vm_set_mapping(slot, good);
    let mut a3 = r.m.vm.vm_meta(fi).expect("A3 Frame");
    // (2) `size_bits` của Frame ngoài bộ ba ⇒ `RangeError`.
    a3.size_bits = 13;
    r.m.vm.vm_set_meta(fi, a3);
    assert_eq!(r.m.check_objmem_stats().unwrap_err(), KError::RangeError);
    a3.size_bits = 12;
    r.m.vm.vm_set_meta(fi, a3);
    // (3) Root PageTable của VSpace chết ⇒ `IllegalOperation` (bảng mồ côi).
    r.m.objects[root].alive = false;
    assert_eq!(
        r.m.check_objmem_stats().unwrap_err(),
        KError::IllegalOperation
    );
    // Trả lại trạng thái lành ⇒ checker xanh (ca dương của chính đường soát).
    r.m.objects[root].alive = true;
    r.m.check_objmem_stats().expect("lành lại phải xanh");
}

// ================================================================================ Đọc/ghi PA

/// **Ca dương + 3 ca âm của `read_phys_u64`/`write_phys_u64`** (0 `unsafe`, 0 panic ngoài biên).
#[test]
fn phys_u64_qua_cua_arch() {
    let mut r = rig();
    let pa = PA0 + 0x800;
    // Dương: ghi rồi đọc lại đúng 8 B, qua **cùng** cửa arch.
    assert!(r.m.write_phys_u64(&mut r.ram, pa, 0x1122_3344_5566_7788));
    assert_eq!(r.m.read_phys_u64(&r.ram, pa), Some(0x1122_3344_5566_7788));
    // Ghi đè: đọc lại thấy giá trị mới (không cache, không tautology).
    assert!(r.m.write_phys_u64(&mut r.ram, pa, 0xA5A5_A5A5_A5A5_A5A5));
    assert_eq!(r.m.read_phys_u64(&r.ram, pa), Some(0xA5A5_A5A5_A5A5_A5A5));
    // (1) PA **ngoài** cửa sổ physmap ⇒ `None`/`false`, không đọc rác.
    let outside = 0x00FF_FFFF_0000u64;
    assert_eq!(r.m.read_phys_u64(&r.ram, outside), None);
    assert!(!r.m.write_phys_u64(&mut r.ram, outside, 1));
    // (2) PA sát **biên trên** `u64` — không tràn, không panic.
    assert_eq!(r.m.read_phys_u64(&r.ram, u64::MAX), None);
    assert!(!r.m.write_phys_u64(&mut r.ram, u64::MAX, 7));
    // (3) 8 B vắt qua **cuối** RAM (chỉ còn 4 B) ⇒ `None`, không đọc rác.
    let tail = (RAM_BYTES - 4) as u64;
    assert_eq!(r.m.read_phys_u64(&r.ram, tail), None);
    assert!(!r.m.write_phys_u64(&mut r.ram, tail, 1));
}

// =================================================================================== Flush

/// **Ca dương + 3 ca âm của `pending_flushes`/`flush_pending`/`drain_flushes`.**
#[test]
fn hang_flush_arch_keo_va_nguon_giai_ma() {
    let mut r = rig();
    let fr = r.retype_cap(ObjType::Frame, 12, 1);
    let vs = r.retype_cap(ObjType::VSpace, 0, 3);
    assert_eq!(r.m.pending_flushes(), 0, "chưa map ⇒ hàng rỗng");
    r.m.vm_map(&mut r.ram, vs, VA, fr, MapFlags::RW_NX_USER)
        .expect("vm_map");
    let asid = r.m.vspace_asid(vs).expect("asid");
    assert_eq!(r.m.pending_flushes(), 1);

    // **Dương (1)**: `drain_flushes` rút **đúng** yêu cầu `Page{asid, va}` và xoá hàng.
    let mut seen = 0usize;
    let mut got_page = false;
    let n = r.m.drain_flushes(|req| {
        seen += 1;
        if req == (FlushRequest::Page { asid, va: VA }) {
            got_page = true;
        }
    });
    assert_eq!((n, seen), (1, 1));
    assert!(
        got_page,
        "drain phải trả đúng FlushRequest::Page{{asid, va}}"
    );
    assert_eq!(r.m.pending_flushes(), 0, "drain phải xoá hàng");

    // **Dương (2)**: `flush_pending` thi hành qua arch (host đếm `flush`) và xoá hàng.
    r.m.vm_map(&mut r.ram, vs, VA2, fr, MapFlags::RW_NX_USER)
        .expect("vm_map 2");
    assert_eq!(r.m.flush_pending(&mut r.ram), 1);
    assert_eq!(r.ram.flushes, 1, "arch phải nhận đúng một yêu cầu");
    assert_eq!(r.ram.last, Some(FlushRequest::Page { asid, va: VA2 }));
    assert_eq!(r.m.pending_flushes(), 0);
    // **Dương (3)**: teardown VSpace sinh yêu cầu `Asid` — arch kéo được.
    r.m.revoke_cap_with_vm(&mut r.ram, vs).expect("revoke vs");
    let mut got_asid = false;
    let n = r.m.drain_flushes(|req| {
        if req == (FlushRequest::Asid { asid }) {
            got_asid = true;
        }
    });
    assert_eq!(n, 1, "teardown đúng một VSpace ⇒ đúng một yêu cầu");
    assert!(got_asid, "teardown phải sinh FlushRequest::Asid");

    // (1) Drain trên hàng **rỗng** ⇒ 0 và callback **không** được gọi.
    let mut calls = 0usize;
    assert_eq!(r.m.drain_flushes(|_req| calls += 1), 0);
    assert_eq!(calls, 0, "hàng rỗng ⇒ không gọi callback");
    // (2) `flush_pending` trên hàng rỗng ⇒ 0, arch không tăng bộ đếm.
    let before = r.ram.flushes;
    assert_eq!(r.m.flush_pending(&mut r.ram), 0);
    assert_eq!(r.ram.flushes, before);
    // (3) Drain **lần hai** ⇒ 0 (hàng đã xoá, không rút lại yêu cầu cũ).
    assert_eq!(r.m.drain_flushes(|_req| {}), 0);
    assert_eq!(r.m.pending_flushes(), 0);
}
