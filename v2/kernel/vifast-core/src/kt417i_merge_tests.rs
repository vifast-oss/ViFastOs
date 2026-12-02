// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-417i`** (`D2-267` mục 2) — test host cho **bản chính thức** gộp hai spike, phần **không**
//! nằm trong `vm/compat.rs`:
//!
//! - **`B1`** — hợp đồng [`SyscallEnv::arch_vm`](crate::syscall::SyscallEnv::arch_vm) **có thân
//!   mặc định** `None`: một impl `SyscallEnv` **nguyên văn** của `main` (chỉ 5 method bắt buộc,
//!   **không** override) biên dịch và dùng đúng mặc định — 19 impl cũ **0** phải sửa, hành vi
//!   **0** đổi (`invoke` vẫn `NotSupported` 18).
//! - **`B4`** — [`Machine::add_boot_frame`]/[`Machine::add_boot_vspace`] (`vm/boot.rs`): neo
//!   Frame/VSpace có PA **thật** ngoài mọi Untyped với **0 khe Untyped thêm**, `check_objmem`/
//!   `check_caps` xanh (ca dương), tham số sai ⇒ `Alignment`/`InvalidArgument` (ca âm), hết khe ⇒
//!   `NotEnoughMemory` **không panic** (ca âm fail-closed).
//! - **Helper `KT-417j`** — [`Machine::vspace_root_and_asid_by_obj`] (`ObjId` →
//!   `(root_pa, asid)`): dương (VSpace **boot** và VSpace thường từ Untyped) + âm fail-closed
//!   (`WrongObjectType` cho Frame/id 0/ngoài biên/đã chết).
//!
//! # Nguồn (đối chiếu `git`)
//!
//! | Phần | Nguồn |
//! |---|---|
//! | 3 ca `B4` + `Ram` + `Rig` | `spike/kt417i-b-proto` @`2a136fd4`, tệp `kt417ib_tests.rs` — **chuyển nguyên** ca, đổi tiền tố `b4_` giữ nguyên |
//! | 1 ca `B1` | **viết mới** theo phán quyết `D2-267` mục 3 (`arch_vm` **không** phải `with_arch_vm` của spike) |
//! | 2 ca helper | **viết mới** (`KT-417i` mục 3 của phiếu) |
//!
//! Mọi ca chạy trên `Machine<StaticStore, TestObserver>` + arch host `Ram` (PTE trong `Vec<u8>`,
//! `flush` đếm được) — cùng khuôn `kt417h_tests.rs`, **không** QEMU, **không** `unsafe`.
#![cfg(test)]

extern crate std;

use std::vec;
use std::vec::Vec;

use crate::error::{CapId, KError, ObjId, ObjType, SlotRef};
use crate::machine::Machine;
use crate::observer::TestObserver;
use crate::store::StaticStore;
use crate::syscall::SyscallEnv;
use crate::vm::{ArchVmOps, FlushRequest, PhysMem, VmTableOps};

// ---------------------------------------------------------------------------------------------
// Arch host: RAM phẳng, PTE đi qua RAM, flush đếm được
// ---------------------------------------------------------------------------------------------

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
        if pa >= self.bytes.len() {
            return None;
        }
        u64::try_from(pa).ok()
    }
}

// ---------------------------------------------------------------------------------------------
// Cảnh chung
// ---------------------------------------------------------------------------------------------

/// Arena 1 MiB ở 8 MiB (trong RAM 16 MiB), cửa sổ PA nhãn 4 MiB (căn 2 MiB).
const ARENA: u64 = 0x0080_0000;
const ARENA_BYTES: u32 = 1 << 20;
const PA0: u64 = 0x0040_0000;
/// PA **thật** của object boot — ngoài mọi cửa sổ Untyped, trong RAM host (16 MiB).
const BOOT_PA: u64 = 0x0020_0000;
/// PA root PageTable boot (4 KiB, căn trang).
const BOOT_ROOT_PA: u64 = 0x0030_0000;
/// Slot cap `Untyped` trong CNode của cảnh.
const SLOT_UNTYPED: usize = 10;
/// Slot cap `VSpace` dùng khi thu hồi trong ca dương `B4`.
const SLOT_VSPACE: usize = 6;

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
    m.put_cap(c, SLOT_UNTYPED, u_cap).expect("cap untyped");
    Rig {
        m,
        ram: Ram::new(16 * 1024 * 1024),
        c,
        u_cap,
    }
}

impl Rig {
    fn live_frames(&self) -> usize {
        let mut n = 0usize;
        let mut i = 0usize;
        while i < self.m.n_objects {
            if self.m.objects[i].alive && self.m.objects[i].ty == ObjType::Frame {
                n += 1;
            }
            i += 1;
        }
        n
    }

    fn live_vspaces(&self) -> usize {
        let mut n = 0usize;
        let mut i = 0usize;
        while i < self.m.n_objects {
            if self.m.objects[i].alive && self.m.objects[i].ty == ObjType::VSpace {
                n += 1;
            }
            i += 1;
        }
        n
    }

    /// Object slot (0-based) của Frame đầu tiên — để soi `Meta`/`VmObjMeta` **thật**.
    fn first_frame_slot(&self) -> usize {
        let mut i = 0usize;
        while i < self.m.n_objects {
            if self.m.objects[i].alive && self.m.objects[i].ty == ObjType::Frame {
                return i;
            }
            i += 1;
        }
        usize::MAX
    }

    fn assert_invariants(&self) {
        self.m.check_caps().expect("check_caps xanh");
        self.m.check_objmem().expect("check_objmem xanh");
        self.m
            .check_bytes(self.m.cap(self.u_cap).expect("cap untyped").obj)
            .expect("check_bytes xanh");
    }
}

// ---------------------------------------------------------------------------------------------
// B1 — `SyscallEnv::arch_vm` có thân mặc định `None` (0 impl cũ phải sửa)
// ---------------------------------------------------------------------------------------------

/// Env **kiểu cũ**: chỉ 5 method bắt buộc, **không** khai `arch_vm` ⇒ dùng thân mặc định.
///
/// Đây là ca của `B1`: một `impl SyscallEnv for X` **nguyên văn** của `main` vẫn biên dịch và
/// hook mới **không** đổi hành vi (`arch_vm() == None`, `invoke` vẫn `NotSupported` 18).
struct OldStyleEnv;

impl SyscallEnv for OldStyleEnv {
    fn put_str(&mut self, _ptr: u64, _len: u64) -> Result<u64, u64> {
        Err(KError::NotSupported.id() as u64)
    }

    fn resolve_addr(&mut self, _va: u64) -> Result<(u32, u32), u64> {
        Err(KError::NotMapped.id() as u64)
    }

    fn now_ns(&mut self) -> u64 {
        0
    }

    fn features(&mut self) -> u64 {
        0
    }

    fn num_harts(&mut self) -> u64 {
        1
    }
}

/// **B1** — impl **không** override ⇒ [`SyscallEnv::arch_vm`] trả `None` (mặc định), và mặc định
/// của hook cũ [`SyscallEnv::invoke`] **không** đổi (`NotSupported` 18). Nhờ vậy toàn bộ impl cũ
/// (host/sim/`ktest`/aarch64/x86_64) giữ **nguyên hành vi**: `None` = chưa nối động cơ VM.
#[test]
fn b1_impl_cu_khong_override_arch_vm_mac_dinh_none() {
    let mut env = OldStyleEnv;
    assert!(
        env.arch_vm().is_none(),
        "mặc định phải là None — nền tảng chưa nối động cơ VM"
    );
    // Gọi lại vẫn None (0 trạng thái ẩn, 0 memo hoá trong env).
    assert!(env.arch_vm().is_none(), "None phải ổn định");
    // Hook cũ giữ nguyên thân mặc định: `NotSupported` (18) — không bị `B1` đổi nghĩa.
    let op = crate::invoke::InvokeOp {
        ty: ObjType::Untyped,
        method: crate::invoke::METHOD_RETYPE,
        obj: 0,
        aux_obj: 0,
        key: 0,
        aux_key: 0,
        aux2_obj: 0,
        aux2_key: 0,
        args: [0; 4],
    };
    let mut m = Machine::<StaticStore, TestObserver>::new();
    assert_eq!(
        env.invoke(op, &mut m.vm),
        Err(KError::NotSupported.id() as u64)
    );
    assert_eq!(env.num_harts(), 1);
    assert_eq!(env.now_ns(), 0);
    // `B1` là **hợp đồng**, không phải trạng thái: `Machine` trống vẫn trống, 0 object/cap cấp.
    assert_eq!(m.n_objects, 0);
    assert_eq!(m.n_caps, 0);
    m.check_caps().expect("check_caps xanh");
}

// ---------------------------------------------------------------------------------------------
// B4 — `add_boot_frame` / `add_boot_vspace`
// ---------------------------------------------------------------------------------------------

/// **B4 (a)** — ca dương: cấp Frame + VSpace boot với PA **thật** ngoài Untyped, `Meta`/
/// `VmObjMeta` **thật**, `check_objmem`/`check_caps` xanh, **0 khe Untyped** thêm.
#[test]
fn b4_ca_duong_frame_vspace_boot_cap_duoc() {
    let mut r = rig();
    let before_objects = r.m.n_objects;
    let before_caps = r.m.n_caps;
    let frame = r.m.add_boot_frame(BOOT_PA, 12).expect("add_boot_frame");
    let vs =
        r.m.add_boot_vspace(BOOT_ROOT_PA, 7)
            .expect("add_boot_vspace");
    // Frame: object + cap; VSpace: root PageTable + VSpace + 1 cap ⇒ +3 object, +2 cap.
    assert_eq!(
        r.m.n_objects,
        before_objects + 3,
        "Frame + root PT + VSpace"
    );
    assert_eq!(r.m.n_caps, before_caps + 2, "cap Frame + cap VSpace");
    assert_eq!(r.live_frames(), 1);
    assert_eq!(r.live_vspaces(), 1);
    // `Meta` thật: `untyped = None`, `offset = PA`, `len = cỡ`.
    let slot = r.first_frame_slot();
    assert_eq!(
        r.m.objects[slot].untyped, None,
        "Frame boot không có Untyped"
    );
    assert_eq!(r.m.objects[slot].offset, BOOT_PA as usize);
    assert_eq!(r.m.objects[slot].len, 4096);
    // `VmObjMeta` thật: `size_bits` + `cap` + `owner = VS_NONE`.
    let a3 = r.m.vm.vm_meta(slot).expect("A3 của Frame boot");
    assert_eq!(a3.size_bits, 12);
    assert_eq!(u32::from(a3.cap), frame, "A3.cap phải là cap Frame trả về");
    assert_eq!(a3.owner, crate::vm::VmObjMeta::EMPTY.owner);
    assert_eq!(r.m.cap_info(frame).expect("cap frame").ty, ObjType::Frame);
    assert_eq!(r.m.cap_info(vs).expect("cap vspace").ty, ObjType::VSpace);
    // VSpace: ASID do caller cấp, root trỏ root PageTable 4 KiB ở PA thật.
    assert!(r.m.vm_asid_live(7), "ASID 7 phải là của VSpace sống");
    let vs_slot = r.m.cap_info(vs).expect("cap vspace").obj as usize - 1;
    let vs_a3 = r.m.vm.vm_meta(vs_slot).expect("A3 VSpace");
    assert_eq!(vs_a3.asid, 7);
    assert_eq!(r.m.objects[vs_slot].ty, ObjType::VSpace);
    let root_slot = usize::from(vs_a3.root);
    assert_eq!(r.m.objects[root_slot].ty, ObjType::PageTable);
    assert_eq!(
        r.m.objects[root_slot].untyped, None,
        "root boot không Untyped"
    );
    assert_eq!(r.m.objects[root_slot].offset, BOOT_ROOT_PA as usize);
    assert_eq!(r.m.objects[root_slot].len, 4096);
    // **0 khe Untyped thêm**: đúng 1 Untyped như trước khi gọi, và vẫn dùng được.
    assert_eq!(r.m.vm.vm_untyped_count(), 1);
    r.assert_invariants();
    // Pin cấu trúc: `Machine`/`Meta`/`VmObjMeta`/`Cap` không đổi cỡ (0 byte thêm cho B4).
    // **`KT-419b`** (`D2-274`) — `180112 + 816` (IoTable) `+ 496` (VM_MAX_UNTYPEDS 4→6)
    // = `181424`; trần KT-312/`D2-84` **không** nới.
    assert_eq!(
        core::mem::size_of::<Machine>(),
        181_424,
        "Machine phải 181424 B sau bảng IOVA + 2 Untyped (KT-419b/D2-274)"
    );
    assert_eq!(core::mem::size_of::<crate::machine::Meta>(), 48);
    assert_eq!(core::mem::size_of::<crate::vm::VmObjMeta>(), 20);
    assert_eq!(
        core::mem::size_of::<<StaticStore as crate::store::KernelStore>::Vm>(),
        7_896,
        "VmTables<64,16,6,256> = 7.896 B (KT-419b: +496 cho hai Untyped)"
    );
    // **Thu hồi** VSpace boot: root PageTable boot chết theo mà **0 byte/PA** nào được trả về
    // (không double-free — đúng lỗi `F4` nếu boot root bị coi là bảng của Untyped).
    r.m.put_cap(r.c, SLOT_VSPACE, vs).expect("slot vspace");
    assert!(r.m.vm_asid_live(7), "ASID sống trước khi thu hồi");
    let revoked =
        r.m.revoke_with_vm(&mut r.ram, r.c, Some(SLOT_VSPACE))
            .expect("revoke VSpace boot");
    // `Revoke` trả số **cap con** đã xoá (VSpace boot không có con) — cap gốc bị giết riêng.
    assert_eq!(revoked, 0, "VSpace boot không có cap con");
    assert!(
        !r.m.cap_info(vs).expect("cap vspace").alive,
        "cap gốc của VSpace boot phải bị giết"
    );
    assert_eq!(r.live_vspaces(), 0, "VSpace boot đã chết");
    assert_eq!(r.live_frames(), 1, "Frame boot khác không bị đụng");
    assert!(!r.m.vm_asid_live(7), "ASID 7 đã được trả");
    r.assert_invariants();
}

/// **B4 (b)** — ca âm tham số: `pa` lệch lề / `size_bits` lạ / `root_pa` lệch lề / `asid` sai ⇒
/// `Alignment` / `InvalidArgument` / `Busy`, **nguyên tử**, không panic.
#[test]
fn b4_ca_am_tham_so_lech_le_va_sai_dai() {
    let mut r = rig();
    let before = (r.m.n_objects, r.m.n_caps);
    // `size_bits` ngoài {12,21,30}.
    assert_eq!(
        r.m.add_boot_frame(BOOT_PA, 13),
        Err(KError::InvalidArgument)
    );
    assert_eq!(r.m.add_boot_frame(BOOT_PA, 0), Err(KError::InvalidArgument));
    // `pa` không căn đúng cỡ (4 KiB / 2 MiB).
    assert_eq!(r.m.add_boot_frame(BOOT_PA + 1, 12), Err(KError::Alignment));
    assert_eq!(
        r.m.add_boot_frame(BOOT_PA + 0x1000, 21),
        Err(KError::Alignment)
    );
    // Tràn `pa + size` (size_bits = 12 nhưng pa sát `u64::MAX`).
    assert_eq!(
        r.m.add_boot_frame(u64::MAX - 0x1000 + 1, 12),
        Err(KError::RangeError),
        "pa căn lề nhưng pa + cỡ tràn u64 ⇒ RangeError"
    );
    // VSpace: root lệch lề, ASID 0/255.
    assert_eq!(
        r.m.add_boot_vspace(BOOT_ROOT_PA + 1, 3),
        Err(KError::Alignment)
    );
    assert_eq!(
        r.m.add_boot_vspace(BOOT_ROOT_PA, 0),
        Err(KError::InvalidArgument)
    );
    assert_eq!(
        r.m.add_boot_vspace(BOOT_ROOT_PA, u16::from(crate::vm::VS_NONE)),
        Err(KError::InvalidArgument)
    );
    // Chồng PA với Frame **đã** neo, và trùng ASID của VSpace **đã** sống.
    r.m.add_boot_frame(BOOT_PA, 21).expect("frame 2 MiB");
    assert_eq!(
        r.m.add_boot_frame(BOOT_PA, 12),
        Err(KError::AlreadyMapped),
        "hai Frame boot không được trùng PA"
    );
    assert_eq!(
        r.m.add_boot_frame(BOOT_PA + 0x1000, 12),
        Err(KError::AlreadyMapped),
        "Frame 4 KiB nằm trong Frame boot 2 MiB phải bị chặn"
    );
    r.m.add_boot_vspace(BOOT_ROOT_PA, 7).expect("vspace 1");
    assert_eq!(
        r.m.add_boot_vspace(BOOT_ROOT_PA + 0x1000, 7),
        Err(KError::Busy),
        "hai VSpace cùng ASID phải bị chặn"
    );
    // Mọi ca âm **trước** hai object hợp lệ đều nguyên tử: chỉ +1 object/+1 cap, +2 object/+1 cap.
    assert_eq!(r.m.n_objects, before.0 + 3);
    assert_eq!(r.m.n_caps, before.1 + 2);
    r.assert_invariants();
}

/// **B4 (c)** — ca âm fail-closed: hết khe object của store ⇒ `NotEnoughMemory`, **không panic**,
/// không nửa vời (mọi Frame đã cấp vẫn hợp lệ và bất biến còn xanh).
#[test]
fn b4_ca_am_het_khe_tra_not_enough_memory() {
    let mut r = rig();
    let mut n = 0usize;
    // PA phân biệt, căn 4 KiB, ngoài cửa sổ Untyped (PA0..PA0+4 MiB) — vùng nhãn riêng.
    let base: u64 = 0x0400_0000;
    loop {
        let pa = base + (n as u64) * 0x2000;
        match r.m.add_boot_frame(pa, 12) {
            Ok(_) => n += 1,
            Err(e) => {
                assert_eq!(
                    e,
                    KError::NotEnoughMemory,
                    "hết khe phải là NotEnoughMemory"
                );
                break;
            }
        }
        assert!(
            n <= crate::machine::MAX_OBJECTS,
            "không thể vượt MAX_OBJECTS"
        );
    }
    // Đầy **đúng** trần bảng object (không cấp dư, không panic).
    assert_eq!(r.m.n_objects, crate::machine::MAX_OBJECTS);
    assert_eq!(
        n,
        crate::machine::MAX_OBJECTS - 2,
        "trừ CNode + Untyped của cảnh"
    );
    assert_eq!(r.live_frames(), n);
    // Gọi lại vẫn là lỗi, **không** đổi trạng thái.
    assert_eq!(
        r.m.add_boot_frame(base + (n as u64) * 0x2000, 12),
        Err(KError::NotEnoughMemory)
    );
    assert_eq!(
        r.m.add_boot_vspace(BOOT_ROOT_PA, 9),
        Err(KError::NotEnoughMemory)
    );
    r.assert_invariants();
}

// ---------------------------------------------------------------------------------------------
// Helper `KT-417j` — `vspace_root_and_asid_by_obj`
// ---------------------------------------------------------------------------------------------

/// **Helper (a)** — dương: `ObjId` của VSpace → `(root_pa, asid)` **thật**, cho **cả** VSpace
/// boot (`Meta.offset = PA root`, không Untyped) **và** VSpace thường cấp từ Untyped (PA arena).
/// Đây là cửa `KT-417j` dùng để bỏ khoá object layer/`decode_key` ở `user_run.rs`.
#[test]
fn helper_vspace_root_va_asid_theo_obj() {
    let mut r = rig();
    // (1) VSpace **boot**: root PA do caller cấp, đúng tuyệt đối.
    let vs_boot = r.m.add_boot_vspace(BOOT_ROOT_PA, 7).expect("vspace boot");
    let obj_boot = r.m.cap_info(vs_boot).expect("cap vspace boot").obj;
    assert_eq!(
        r.m.vspace_root_and_asid_by_obj(obj_boot),
        Ok((BOOT_ROOT_PA, 7)),
        "VSpace boot: root_pa = PA thật của root PageTable, asid = caller cấp"
    );
    // (2) VSpace **thường** từ Untyped: cùng cửa, PA arena + ASID do core cấp (khác 0).
    let vs_u =
        r.m.retype_vm(
            &mut r.ram,
            SlotRef::new(r.c, SLOT_UNTYPED),
            ObjType::VSpace,
            0,
        )
        .expect("retype VSpace");
    // Cap của `retype_vm` là **con** trong MDB ⇒ phải có slot thì `check_caps` mới xanh.
    r.m.put_cap(r.c, SLOT_UNTYPED + 1, vs_u)
        .expect("slot vspace untyped");
    let obj_u = r.m.cap_info(vs_u).expect("cap vspace untyped").obj;
    let (root_pa_u, asid_u) =
        r.m.vspace_root_and_asid_by_obj(obj_u)
            .expect("helper VSpace thường");
    assert_ne!(root_pa_u, 0, "root PA phải thật (arena của Untyped)");
    assert_ne!(asid_u, 0, "ASID do core cấp, khác 0");
    assert_ne!(asid_u, 7, "ASID không tái dùng giữa hai VSpace sống");
    assert!(r.m.vm_asid_live(asid_u), "ASID phải là của VSpace sống");
    // Hai VSpace ⇒ hai danh tính root khác nhau (không trả nhầm).
    assert_ne!(root_pa_u, BOOT_ROOT_PA);
    r.assert_invariants();
}

/// **Helper (b)** — âm **fail-closed**: object **không** phải VSpace sống ⇒ `WrongObjectType`
/// (không đoán, không trả `(0, 0)`). Phủ: Frame, id 0, ngoài biên, VSpace **đã chết**.
#[test]
fn helper_obj_khong_phai_vspace_tra_wrong_object_type() {
    let mut r = rig();
    // Frame (cả boot lẫn từ Untyped) — sai kiểu.
    let fr = r.m.add_boot_frame(BOOT_PA, 12).expect("frame boot");
    let obj_fr = r.m.cap_info(fr).expect("cap frame").obj;
    assert_eq!(
        r.m.vspace_root_and_asid_by_obj(obj_fr),
        Err(KError::WrongObjectType)
    );
    // Id 0 (không phải danh tính object — 1-based).
    assert_eq!(
        r.m.vspace_root_and_asid_by_obj(0),
        Err(KError::WrongObjectType)
    );
    // Ngoài biên: `n_objects + 1` chắc chắn chưa cấp.
    let out = u32::try_from(r.m.n_objects + 1).expect("id vừa u32");
    assert_eq!(
        r.m.vspace_root_and_asid_by_obj(out),
        Err(KError::WrongObjectType)
    );
    // VSpace **đã chết** (thu hồi) — danh tính không còn, phải fail-closed.
    let vs = r.m.add_boot_vspace(BOOT_ROOT_PA, 7).expect("vspace boot");
    let obj_vs = r.m.cap_info(vs).expect("cap vspace").obj;
    assert_eq!(
        r.m.vspace_root_and_asid_by_obj(obj_vs),
        Ok((BOOT_ROOT_PA, 7)),
        "còn sống thì phải trả được (đối chứng)"
    );
    r.m.put_cap(r.c, SLOT_VSPACE, vs).expect("slot vspace");
    r.m.revoke_with_vm(&mut r.ram, r.c, Some(SLOT_VSPACE))
        .expect("revoke VSpace boot");
    assert_eq!(
        r.m.vspace_root_and_asid_by_obj(obj_vs),
        Err(KError::WrongObjectType),
        "object đã chết không còn là VSpace sống"
    );
    r.assert_invariants();
}
