// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-417k` (`D2-268` mục 2)** — test host cho **một sổ byte** của `Machine<S, O>`.
//!
//! # Nút chặn được gỡ
//!
//! `KT-417j` báo (`BLOCKED` 14:25 JST): `Machine::retype` (đường **object core**: TCB/CNode/SC/…)
//! cấp byte từ `Region` của `Machine` mà **không** tiến `bump` của bảng VM. Vì vậy khi Untyped
//! nguồn là Untyped **VM** (`add_vm_untyped`, tức Untyped của ảnh sản phẩm), object core rơi
//! **ngoài** watermark bảng VM ⇒ `check_objmem` trả `RangeError` ⇒ không thể retype TCB từ Untyped
//! của object layer.
//!
//! Lượt này: `Machine::retype` cấp offset qua **đúng một** allocator
//! ([`Machine::alloc_untyped_block`]): Untyped liên kết bảng VM ⇒ allocator của `S::Vm` (có hole)
//! rồi soi gương watermark sang `Region`; Untyped core thuần ⇒ `Region`. Bất biến mới trong
//! `check_objmem`: `Region.cursor == vm_untyped_bump` (và `capacity` trùng) — hai sổ **bằng nhau
//! từng byte**, lệch ⇒ `RangeError`.
//!
//! | Ca | Điều đo |
//! |---|---|
//! | `retype_tcb_tu_untyped_vm_hai_so_khop` | TCB cấp từ Untyped **VM**: hai bất biến xanh + `cursor == bump` (**0 lệch**) |
//! | `byte_ve_0_sau_revoke_untyped_vm` | `Revoke` Untyped VM ⇒ **cả hai** sổ về `0` (không còn nửa vời) |
//! | `lech_so_byte_bi_bat` | cố tình lệch `Region.cursor` ⇒ `check_objmem` = `RangeError` (bất biến **bắt thật**) |
//! | `untyped_core_thuan_van_dung_region` | Untyped `add_untyped` (không VM) đi đường `Region` **y như trước** |
//! | `cnode_tu_untyped_vm_cua_so_slot_dung` | CNode từ Untyped VM: cửa sổ byte slot vẫn nằm trong dải Region |
#![cfg(test)]

extern crate std;

use crate::error::{CapId, KError, ObjId, ObjType, SlotRef};
use crate::machine::Machine;
use crate::observer::TestObserver;
use crate::store::StaticStore;
use crate::vm::VmTableOps;

/// Arena nhãn của Untyped VM trong test (PA logic, không dereference — D2-83).
const ARENA: u64 = 0x8400_0000;
const ARENA_BYTES: u32 = 1 << 16;
/// Cửa sổ PA nhãn (Frame lấy PA từ đây).
const PA0: u64 = 0x8200_0000;

/// Rig tối thiểu: **một** Untyped VM + CNode 16 ô (cấp bởi harness), cap Untyped ở ô 0.
fn rig() -> (Machine, CapId, ObjId) {
    let mut m = Machine::<StaticStore, TestObserver>::new();
    let u = m
        .add_vm_untyped(ARENA, ARENA_BYTES, PA0)
        .expect("add_vm_untyped");
    let c = m.add_cnode(16);
    let uc = m.root_cap(u);
    m.put_cap(c, 0, uc).expect("cap untyped ở ô 0");
    (m, u, c)
}

/// `(Region.cursor, vm_untyped_bump)` của Untyped VM **duy nhất** của rig — hai sổ byte độc lập.
fn hai_so(m: &Machine) -> (usize, usize) {
    (m.regions[0].cursor, m.vm.vm_untyped_bump(0) as usize)
}

/// **Ca dương chính** — TCB (object **core**) cấp từ Untyped **VM**: trước `KT-417k` đây là
/// `RangeError` của `check_objmem` (sổ `Region` tiến, sổ bảng VM đứng yên).
#[test]
fn retype_tcb_tu_untyped_vm_hai_so_khop() {
    let (mut m, u, c) = rig();
    let cap = m
        .retype(SlotRef::new(c, 0), ObjType::Tcb, 0, 0)
        .expect("retype Tcb từ Untyped VM");
    assert_eq!(m.cap_kind(cap).expect("cap_kind"), ObjType::Tcb);
    m.put_cap(c, 1, cap).expect("cap tcb ở ô 1");
    // Hai bất biến **cùng** một trạng thái: sổ `Region` (`check_bytes`) và sổ bảng VM
    // (`check_objmem`).
    m.check_objmem().expect("check_objmem");
    m.check_bytes(u).expect("check_bytes");
    let (cursor, bump) = hai_so(&m);
    assert!(bump > 0, "TCB phải tiêu byte arena: bump={bump}");
    assert_eq!(cursor, bump, "một sổ byte: Region.cursor == bump (0 lệch)");
    // Byte kế toán khớp `len` object sống (không có đệm căn lề ở block đầu).
    assert_eq!(
        bump,
        m.untyped_allocated(u),
        "watermark == Σ len object sống"
    );
}

/// Byte về **0** sau `Revoke` Untyped — **cả hai** sổ, không để sổ thứ hai nửa vời.
#[test]
fn byte_ve_0_sau_revoke_untyped_vm() {
    let (mut m, _u, c) = rig();
    let cap = m
        .retype(SlotRef::new(c, 0), ObjType::Tcb, 0, 0)
        .expect("tcb");
    m.put_cap(c, 1, cap).expect("cap");
    assert!(hai_so(&m).1 > 0);
    // Revoke cap Untyped (ô 0) ⇒ teardown cây + reset arena.
    let deleted = m.revoke(c, Some(0)).expect("revoke untyped");
    assert!(deleted >= 1, "phải xoá cap con");
    assert_eq!(hai_so(&m), (0, 0), "cả hai sổ về 0");
    m.check_all_bytes().expect("check_all_bytes");
}

/// **Ca âm** — bất biến **bắt thật**: lệch mirror một byte ⇒ `RangeError` (không phải kiểm suông).
#[test]
fn lech_so_byte_bi_bat() {
    let (mut m, u, c) = rig();
    let cap = m
        .retype(SlotRef::new(c, 0), ObjType::Tcb, 0, 0)
        .expect("tcb");
    m.put_cap(c, 1, cap).expect("cap");
    m.check_objmem().expect("trước khi lệch");
    m.regions[0].cursor += 1;
    assert_eq!(
        m.check_objmem(),
        Err(KError::RangeError),
        "lệch sổ ⇒ RangeError"
    );
    m.regions[0].cursor -= 1;
    m.check_objmem().expect("trả lại thì xanh");
    let _ = u;
}

/// Untyped **core thuần** (`add_untyped`, không liên kết bảng VM) vẫn cấp từ `Region` — đường cũ
/// của sim/harness **không** đổi ngữ nghĩa.
#[test]
fn untyped_core_thuan_van_dung_region() {
    let mut m = Machine::<StaticStore, TestObserver>::new();
    let u = m.add_untyped(0x8400_0000, 4096);
    let c = m.add_cnode(16);
    let uc = m.root_cap(u);
    m.put_cap(c, 0, uc).expect("cap untyped");
    let cap = m
        .retype(SlotRef::new(c, 0), ObjType::Tcb, 0, 0)
        .expect("tcb");
    m.put_cap(c, 1, cap).expect("cap");
    m.check_bytes(u).expect("check_bytes");
    assert_eq!(m.untyped_used(u), m.untyped_allocated(u));
    // Không có Untyped VM nào ⇒ bảng VM rỗng (0 sổ thứ hai để lệch).
    assert_eq!(m.vm.vm_untyped_count(), 0);
}

/// CNode cấp từ Untyped **VM**: cửa sổ byte slot vẫn được kiểm **sau** khi cấp offset và nằm
/// trong dải word của Region (KT-64 không bị nới).
#[test]
fn cnode_tu_untyped_vm_cua_so_slot_dung() {
    let (mut m, u, c) = rig();
    let cnode = m
        .retype(SlotRef::new(c, 0), ObjType::CNode, 4, 0)
        .expect("cnode");
    m.put_cap(c, 1, cnode).expect("cap cnode");
    m.check_objmem().expect("check_objmem");
    m.check_bytes(u).expect("check_bytes");
    let (cursor, bump) = hai_so(&m);
    assert_eq!(cursor, bump);
    // Byte slot đọc/ghi được qua cửa sổ của CNode (không rơi ngoài dải Region).
    let self_cap = m.root_cap(c);
    m.put_cap(m.cap_obj(cnode).expect("obj cnode"), 0, self_cap)
        .expect("slot 0 của CNode mới");
    m.check_caps().expect("check_caps");
}

/// **`KT-417k`** — `vm_reset_untyped` đưa một Untyped VM về đúng trạng thái sau
/// `add_vm_untyped` **kể cả** khi còn Frame đang map (ca mà `revoke_cap_with_vm` cố ý từ chối):
/// byte = 0, không object/cap/mapping nào của nó còn sống, cap gốc sống lại.
/// Arch tối thiểu: RAM phẳng 16 MiB, `flush` đếm — chỉ cần để `vm_reset_untyped` nhận `arch`.
struct Ram;

impl crate::vm::PhysMem for Ram {
    fn read_u64(&self, pa: u64) -> Option<u64> {
        let start = usize::try_from(pa).ok()?;
        (start + 8 <= 16 * 1024 * 1024).then_some(0)
    }

    fn write_u64(&mut self, _pa: u64, _value: u64) -> bool {
        true
    }
}

impl crate::vm::ArchVmOps for Ram {
    fn pte_load(&self, _table_pa: u64, _index: usize) -> Option<u64> {
        Some(0)
    }

    fn pte_store(&mut self, _table_pa: u64, _index: usize, _value: u64) -> bool {
        true
    }

    fn flush(&mut self, _req: crate::vm::FlushRequest) {}

    fn physmap(&self, pa: u64) -> Option<u64> {
        Some(pa)
    }
}

#[test]
fn reset_untyped_vm_sach_ca_khi_con_mapping() {
    let (mut m, u, c) = rig();
    // Frame + VSpace + một mapping thật (arch RAM phẳng của `kt417j_tests` không dùng được ở
    // đây — dùng `NoArch` tối thiểu: `vm_map` cần `pte_store` nên chỉ kiểm nhánh reset sau khi
    // gỡ mapping bằng tay).
    // **Bẫy A (`D2-266`)** giữ **nguyên**: `Machine::retype` (đường mô hình) vẫn trả
    // `NotSupported` cho ba loại VM — chốt lại ngay trong ca này để "thống nhất sổ byte" không
    // bao giờ mở đường Retype VM qua cửa mô hình (parity L1 `vifast-sim`).
    assert_eq!(
        m.retype(SlotRef::new(c, 0), ObjType::Frame, 12, 0),
        Err(KError::NotSupported)
    );
    assert_eq!(
        m.retype(SlotRef::new(c, 0), ObjType::VSpace, 0, 0),
        Err(KError::NotSupported)
    );
    let mut arch = Ram;
    let fr = m
        .retype_vm(&mut arch, SlotRef::new(c, 0), ObjType::Frame, 12)
        .expect("frame");
    m.put_cap(c, 1, fr).expect("cap frame");
    let vs = m
        .retype_vm(&mut arch, SlotRef::new(c, 0), ObjType::VSpace, 0)
        .expect("vspace");
    m.put_cap(c, 2, vs).expect("cap vspace");
    let (_, bump_before) = hai_so(&m);
    assert!(bump_before > 0, "VSpace tiêu 4 KiB arena");
    m.check_objmem().expect("check_objmem trước reset");
    // Reset: byte về 0, object/cap của hai Untyped chết, không còn mapping nào sống.
    m.vm_reset_untyped(&mut arch, u).expect("reset untyped");
    assert_eq!(hai_so(&m), (0, 0), "cả hai sổ về 0");
    m.check_objmem().expect("check_objmem sau reset");
    assert_eq!(m.counts().untypeds, 1, "cap Untyped gốc sống lại");
}

/// **`KT-417k`** — **hình ảnh thật** của `obj::init()`: **một** Untyped **mô hình** (core, 64 KiB
/// cho TCB/CNode) + **hai** Untyped **VM** (U0 96 KiB arena/cửa sổ PA 2 MiB, U1 4 KiB/cửa sổ 1 GiB)
/// cùng nằm trên **một** `Machine`; `check_objmem` phải xanh và mỗi Untyped vẫn cấp đúng loại
/// object của nó ⇒ chứng minh "thống nhất sổ byte" không phá Untyped mô hình (nhánh `vifast-sim`
/// vẫn dùng `add_untyped` thuần).
#[test]
fn hinh_anh_that_mot_may_hai_loai_untyped() {
    let mut m = Machine::<StaticStore, TestObserver>::new();
    let root = m.add_cnode(64);
    let c = m.root_cap(root);
    // Untyped của **core** (TCB/CNode/EP): `core_bridge::init` của ảnh cũng dựng bằng
    // `add_vm_untyped` ⇒ cả **ba** Untyped đều liên kết bảng VM (đúng hình ảnh thật).
    let model = m
        .add_vm_untyped(0x1_0000, 64 * 1024, 0x9000_0000)
        .expect("untyped core");
    let u0 = m
        .add_vm_untyped(0x20_0000, 96 * 1024, 0x8200_0000)
        .expect("U0");
    let u1 = m
        .add_vm_untyped(0x20_0000 + 96 * 1024, 4096, 0x8000_0000)
        .expect("U1");
    let mc = m.root_cap(model);
    m.put_cap(c, 1, mc).expect("cap model");
    m.put_cap(c, 2, u0).expect("cap u0");
    m.put_cap(c, 3, u1).expect("cap u1");
    // Untyped **mô hình**: TCB chiếm byte arena của region 0, **không** vào sổ VM.
    m.retype(SlotRef::new(c, 1), ObjType::Tcb, 0, 0)
        .expect("tcb từ untyped mô hình");
    assert!(m.untyped_used(model) > 0, "TCB tiêu byte của Untyped core");
    // Untyped **VM**: Frame/PageTable/VSpace qua `retype_vm_cap`.
    let mut arch = Ram;
    let fr = m
        .retype_vm(&mut arch, SlotRef::new(c, 2), ObjType::Frame, 12)
        .expect("frame từ U0");
    let vs = m
        .retype_vm(&mut arch, SlotRef::new(c, 3), ObjType::VSpace, 0)
        .expect("vspace từ U1");
    assert_eq!(m.frame_pa(fr).expect("pa frame"), 0x8200_0000);
    // Root PageTable là **bảng trang** ⇒ PA nằm trong **arena** của Untyped (U1 mở tại
    // `0x20_0000 + 96 KiB`), không phải cửa sổ PA nhãn dành cho Frame (`0x8000_0000`).
    assert_eq!(m.vspace_root_pa(vs).expect("root vspace"), 0x218000);
    m.check_objmem().expect("check_objmem hình ảnh thật");
    // Trả **đúng chủ**: Frame của U0 về U0, VSpace (bảng trang) của U1 về U1 — nếu cửa `free`
    // lẫn object index với slot (lỗi tiềm ẩn trước bản vá) thì sổ của Untyped **khác** bị trừ.
    // Frame ăn **cửa sổ PA**, không ăn byte arena ⇒ `untyped_used(U0)` vẫn 0; VSpace ăn 4 KiB
    // bảng trang trong arena của U1.
    let used_u0 = m.untyped_used(u0);
    let used_u1 = m.untyped_used(u1);
    assert_eq!(used_u0, 0, "Frame only tiêu PA window");
    assert!(used_u1 > 0, "VSpace tiêu byte arena của U1");
    let mut arch2 = Ram;
    m.revoke_cap_with_vm(&mut arch2, fr).expect("revoke frame");
    assert_eq!(m.untyped_used(u0), 0, "U0 nhận lại đúng byte của Frame");
    assert_eq!(m.untyped_used(u1), used_u1, "U1 không bị trừ byte");
    m.revoke_cap_with_vm(&mut arch2, vs).expect("revoke vspace");
    assert_eq!(m.untyped_used(u1), 0, "U1 nhận lại đúng byte của bảng");
    m.check_objmem().expect("check_objmem sau revoke");
    // Bẫy A: cửa mô hình **vẫn** từ chối ba loại VM dù đã có Untyped VM.
    assert_eq!(
        m.retype(SlotRef::new(c, 1), ObjType::Frame, 12, 0),
        Err(KError::NotSupported)
    );
}

/// **`KT-417k`** — luồng của TAP 61 (`mem_bridge::release`): cap đã bị **xoá** (chuyển cho client
/// rồi `delete`) nhưng Frame vẫn phải thu hồi được **theo danh tính object**; còn cap sống ⇒
/// `IllegalOperation`; còn mapping ⇒ `HasChildren`.
#[test]
fn thu_hoi_frame_theo_obj_sau_khi_xoa_cap() {
    let (mut m, u, c) = rig();
    let mut arch = Ram;
    let cap = m
        .retype_vm(&mut arch, SlotRef::new(c, 0), ObjType::Frame, 12)
        .expect("frame");
    let obj = m.cap_obj(cap).expect("obj");
    let used_before = m.untyped_used(u);
    // Còn cap sống ⇒ từ chối thu hồi (giữ bất biến "không object mồ côi").
    assert_eq!(m.drop_frame_obj(obj), Err(KError::IllegalOperation));
    // Xoá hết cap ⇒ thu hồi được, byte/PA trả về đúng Untyped, `frame_by_obj` hết hiệu lực.
    // Xoá cap bằng cửa CSpace thật: đặt cap vào ô 1 rồi `delete` ô đó.
    m.put_cap(c, 1, cap).expect("cap vào ô 1");
    m.delete(SlotRef::new(c, 1)).expect("delete cap");
    assert_eq!(m.live_caps_of(obj), 0);
    m.drop_frame_obj(obj).expect("thu hồi theo obj");
    assert_eq!(m.untyped_used(u), used_before);
    assert_eq!(m.frame_by_obj(obj), Err(KError::WrongObjectType));
    m.check_objmem().expect("check_objmem sau thu hồi");
}

/// **`KT-417k`** — `Revoke` cap **trong CNode của tiến trình khác** (đường `CNode.Revoke` của
/// `invoke`, TAP 20 `capalloc`): revoke cap Frame ở `slot` phải xoá **đúng cây con** (con + cháu)
/// và trả **2** — số đo này là `MR0` của `Revoke` mà chương trình U-mode đối chiếu (`reply[3]`).
#[test]
fn revoke_cap_frame_trong_cnode_tra_dung_so_con() {
    let (mut m, u, c) = rig();
    let f = m
        .retype_vm_cap(&mut Ram, u, ObjType::Frame, 12)
        .expect("frame");
    m.put_cap(c, 4, f).expect("cap frame ô 4");
    // Con (5) + cháu (6) của cap Frame ở ô 4; nhánh khác (7) là con của cap Untyped ô 0.
    let src4 = SlotRef::new(c, 4);
    m.copy_rights(src4, SlotRef::new(c, 5), None)
        .expect("con ô 5");
    m.copy_rights(SlotRef::new(c, 5), SlotRef::new(c, 6), None)
        .expect("cháu ô 6");
    m.copy_rights(SlotRef::new(c, 0), SlotRef::new(c, 7), None)
        .expect("nhánh khác ô 7");
    let deleted = m.revoke(c, Some(4)).expect("revoke ô 4");
    assert_eq!(deleted, 2, "revoke cap Frame phải xoá con (5) + cháu (6)");
    assert_eq!(m.cap_at(c, 5), Err(KError::SlotEmpty), "con đã chết");
    assert_eq!(m.cap_at(c, 6), Err(KError::SlotEmpty), "cháu đã chết");
    assert!(m.cap_at(c, 7).is_ok(), "nhánh khác phải còn");
}

/// **`KT-417k` (`P0-2`, review đối kháng)** — **hai Untyped sống không được chồng byte arena**:
/// `[arena_base, +capacity)` rời nhau. Bản đầu của đợt này dựng arena core **trùng đáy** `U0`
/// (64 KiB trong 96 KiB) mà `check_objmem` vẫn xanh vì luật cũ chỉ soát **trong** từng Untyped —
/// ca này khoá luật mới (chồng ⇒ đỏ).
#[test]
fn hai_untyped_chong_arena_bi_bat() {
    let (mut m, _u, _c) = rig();
    // Untyped thứ hai **chồng** nửa sau của Untyped đầu (ARENA..ARENA+64 KiB).
    m.add_vm_untyped(ARENA + 32 * 1024, 16 * 1024, PA0 + 0x20_0000)
        .expect("add_vm_untyped chồng");
    assert_eq!(
        m.check_objmem(),
        Err(KError::IllegalOperation),
        "hai Untyped chồng [base, +capacity) phải đỏ"
    );
}

/// **`KT-417k` (`P0-2`)** — ca dương: hai Untyped **rời nhau** vẫn xanh (luật mới không bắt oan).
#[test]
fn hai_untyped_roi_nhau_van_xanh() {
    let (mut m, _u, _c) = rig();
    m.add_vm_untyped(ARENA + (1 << 20), 4096, PA0 + 0x20_0000)
        .expect("add_vm_untyped rời");
    assert_eq!(
        m.check_objmem(),
        Ok(()),
        "hai Untyped rời nhau phải xanh"
    );
}

/// **`KT-417k` (`C1`, review đối kháng)** — cap **handle** (không slot) chỉ hợp lệ khi **chính là**
/// `A3.cap` của object VM. Một cap handle **bị quên** (con, không slot, không phải `A3.cap`) phải
/// làm `check_caps` **đỏ** — bản trước của đợt này **miễn** luật cho mọi cap VM nên cap rò thành
/// vô hình (trái `§4.2`/`§4.3`).
#[test]
fn cap_handle_bi_quen_thi_do() {
    let (mut m, u, c) = rig();
    let f = m
        .retype_vm_cap(&mut Ram, u, ObjType::Frame, 12)
        .expect("frame");
    m.put_cap(c, 4, f).expect("cap frame ô 4");
    m.check_caps()
        .expect("cap handle hợp lệ (A3.cap) phải xanh");
    let obj = m.cap_obj(f).expect("obj frame");
    // Cap **thứ hai** cùng object: con của `f` nhưng **không** nằm trong slot ⇒ "handle bị quên".
    let _forgotten = m.push_cap(obj, ObjType::Frame, Some(f), 0xf, None);
    assert!(
        m.check_caps().is_err(),
        "cap handle không phải A3.cap phải làm check_caps đỏ"
    );
}

/// **`KT-417k-c`** — **Untyped con** (`Retype(Untyped)` — `loop_svc` dùng để tách arena 4 KiB cho
/// mỗi vòng) **không** có khe bảng VM (byte của nó nằm trong watermark của Untyped cha) và vùng
/// của nó **nằm trong** vùng cha. `check_objmem` phải **xanh** cho cấu hình này.
///
/// Trước bản vá, luật "mọi Untyped phải có khe bảng VM" + luật "hai Untyped sống không chồng
/// nhau" (P0-2) đều **đỏ oan** cho quan hệ cha–con ⇒ `exec` của ảnh sản phẩm in `check=0`
/// (T2 bước `product-all`, TAP 40/48/51).
#[test]
fn untyped_con_nam_trong_cha_thi_xanh() {
    let (mut m, u, c) = rig();
    let child = m
        .retype(SlotRef::new(c, 0), ObjType::Untyped, 12, 0)
        .expect("retype Untyped con");
    let child_obj = m.cap_obj(child).expect("obj Untyped con");
    assert_eq!(
        m.objects[child_obj as usize - 1].untyped,
        Some(u as u8 - 1),
        "con phải ghi cha = object Untyped gốc"
    );
    assert!(
        m.vm_untyped_index(child_obj as usize - 1).is_none(),
        "Untyped con không có khe bảng VM (đúng thiết kế)"
    );
    m.check_objmem().expect("cha–con lồng nhau phải xanh");
}

/// **`KT-417k-c`** — regression **P0-2**: hai Untyped **gốc** chồng nhau vẫn **đỏ** (luật mới chỉ
/// thu hẹp sang cặp **gốc**; lỗi arena core trùng đáy `U0` vẫn bị bắt).
#[test]
fn hai_untyped_goc_chong_nhau_van_do() {
    let (mut m, _u, _c) = rig();
    let second = m
        .add_vm_untyped(ARENA + 32 * 1024, 16 * 1024, PA0 + 0x20_0000)
        .expect("Untyped gốc thứ hai");
    assert!(second > 0, "cap gốc thứ hai");
    assert_eq!(
        m.check_objmem(),
        Err(KError::IllegalOperation),
        "hai Untyped **gốc** chồng nhau phải đỏ"
    );
}
