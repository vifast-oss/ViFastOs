// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-417j` (`D2-268` mục 2-3)** — test host cho **đường động cơ VM** của
//! [`crate::invoke::dispatch`] (`invoke_vm.rs`): khi `SyscallEnv::arch_vm()` trả `Some(arch)`,
//! **sáu** phép VM chạy **thẳng** trên `&mut Machine` + `arch` — không qua hook object layer,
//! không dựng object đại diện, không gọi `env.invoke` lần nào.
//!
//! | Ca | Phép | Điều đo |
//! |---|---|---|
//! | `retype_frame_qua_arch` | `Untyped.Retype` | `a1 = slot`, cap đích là `Frame`, **0** lần `env.invoke` |
//! | `frame_map_roi_unmap_qua_arch` | `Frame.{Map,Unmap}` | leaf trỏ **đúng** PA Frame; hàng flush **rỗng** sau lệnh; unmap ⇒ leaf invalid |
//! | `frame_unmap_sai_frame_tra_invalid_capability` | `Frame.Unmap` (M1) | gỡ bằng cap Frame **khác** ⇒ `InvalidCapability` 1, mapping **còn nguyên** |
//! | `pt_map_va_pt_unmap_qua_arch` | `PageTable.{Map,Unmap}` | bảng lá do caller sở hữu chạy trên cùng cây |
//! | `cnode_revoke_qua_arch` | `CNode.Revoke` | teardown **một** cây (`revoke_with_vm`), `check_objmem` xanh |
//! | `boot_frame_map_duoc_qua_arch` | `Frame.Map` Frame **boot** | PA lấy từ `Meta.offset`, **0** byte arena tiêu thêm (`B4`) |
//! | `boot_vspace_co_root_asid_that` | `add_boot_vspace` | `vspace_root_pa`/`vspace_asid` đọc được, `check_objmem` xanh |
//! | `khong_co_arch_thi_duong_cu` | mọi phép | `arch_vm() == None` ⇒ hook cũ chạy (`NotSupported` của env rỗng) — `B1` nguyên vẹn |
#![cfg(test)]

extern crate std;

use std::vec;
use std::vec::Vec;

use crate::error::{CapId, ObjId, ObjType, SlotRef};
use crate::machine::Machine;
use crate::observer::TestObserver;
use crate::store::StaticStore;
use crate::syscall::SyscallEnv;
use crate::vm::{ArchVmOps, FlushRequest, MapFlags, PhysMem};

// ---------------------------------------------------------------------------------------------
// Arch host: RAM phẳng (PA = chỉ số byte), PTE đi qua RAM, đếm flush
// ---------------------------------------------------------------------------------------------

/// RAM phẳng `0..len` cho host; `flush` **đếm được** (chứng minh `drain` đã kéo hàng flush).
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
/// Frame **boot** (PA thật 4 KiB, ngoài mọi Untyped) — trong RAM 16 MiB.
const BOOT_FRAME_PA: u64 = 0x0030_0000;
/// Root **boot** PageTable (PA thật 4 KiB).
const BOOT_ROOT_PA: u64 = 0x0031_0000;
/// Frame boot thứ hai/ba (PA thật 4 KiB) — ca `PageTable.Map` + ca VSpace boot fail-closed.
const BOOT_FRAME_PA2: u64 = 0x0032_0000;
const BOOT_FRAME_PA3: u64 = 0x0033_0000;
/// VA của mapping 4 KiB (root index 1) và VA thứ hai (vùng 2 MiB khác).
const VA: u64 = 0x4000_0000;
const VA2: u64 = 0x4020_0000;
/// Cờ `R|W|U` của `Frame.Map` (bit 0 R, 1 W, 3 U).
const RW_USER: u64 = 1 | 2 | 8;

// ---------------------------------------------------------------------------------------------
// Cảnh: một Untyped VM + CNode 16 slot + TCB gọi; env cấp `arch` (hoặc không, ca âm)
// ---------------------------------------------------------------------------------------------

/// `SyscallEnv` của cảnh: `arch_vm()` trả `Some(&mut Ram)` khi `with_arch`, `None` khi ca âm.
/// `invoke` của đường cũ bị **đếm** để chứng minh nhánh VM không đi qua hook object layer.
struct Env {
    ram: Ram,
    with_arch: bool,
    /// Số lần hook object layer (đường cũ) được gọi.
    invokes: u32,
}

impl Env {
    fn new(with_arch: bool) -> Self {
        Self {
            ram: Ram::new(16 * 1024 * 1024),
            with_arch,
            invokes: 0,
        }
    }
}

impl SyscallEnv for Env {
    fn put_str(&mut self, _ptr: u64, len: u64) -> Result<u64, u64> {
        Ok(len)
    }

    fn resolve_addr(&mut self, _va: u64) -> Result<(u32, u32), u64> {
        Err(11)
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

    fn invoke(
        &mut self,
        _op: crate::invoke::InvokeOp,
        _vm: &mut <StaticStore as crate::store::KernelStore>::Vm,
    ) -> Result<crate::invoke::InvokeOutcome, u64> {
        self.invokes += 1;
        Err(crate::KError::NotSupported.id() as u64)
    }

    fn arch_vm(&mut self) -> Option<&mut dyn ArchVmOps> {
        if self.with_arch {
            Some(&mut self.ram)
        } else {
            None
        }
    }
}

/// Cảnh tối thiểu: **hai** Untyped + CNode 16 ô + TCB gọi (cspace = CNode).
///
/// Vì sao hai Untyped: `Machine::retype` (đường **core**) cấp byte từ `Region` của nó và **không**
/// tiến `bump` của bảng VM, nên object core (TCB) cấp từ Untyped VM sẽ làm `check_objmem` báo
/// `RangeError` (hai sổ byte lệch nhau). Việc hợp nhất hai sổ là của `KT-417k` ("cắt đổi nguyên
/// tử": `obj::init()` dựng `add_vm_untyped` **và** mọi object core đi qua cùng sổ). Ở `KT-417j`
/// cảnh dùng **Untyped core riêng cho TCB** + **Untyped VM** cho Frame/PageTable/VSpace — đúng
/// trạng thái chuyển tiếp của ảnh sản phẩm, nên phép đo không giả định điều chưa có.
struct Rig {
    m: Machine,
    c: ObjId,
    tcb: ObjId,
    u_cap: CapId,
}

const SLOT_CNODE: usize = 12;
const SLOT_TCB: usize = 1;
const SLOT_UNTYPED: usize = 10;
/// Untyped **core** (không phải VM) chỉ để cấp TCB — xem ghi chú ở [`rig`].
const SLOT_UNTYPED_CORE: usize = 11;

fn rig() -> Rig {
    let mut m = Machine::<StaticStore, TestObserver>::new();
    let u_cap = m
        .add_vm_untyped(ARENA, ARENA_BYTES, PA0)
        .expect("add_vm_untyped");
    let u_core = m.add_untyped(0x8400_0000, 1 << 16);
    let c = m.add_cnode(16);
    // Cap gốc của **chính** CNode — chưa nằm trong slot nào ⇒ đặt một lần ở `SLOT_CNODE` để
    // `CNode.Revoke` gọi được trên nó (`Tcb.Configure(cspace?)` chỉ cần **con trỏ** slot).
    let self_cap = m.root_cap(c);
    m.put_cap(c, SLOT_CNODE, self_cap).expect("cnode cap");
    m.put_cap(c, SLOT_UNTYPED, u_cap).expect("cap untyped vm");
    let u_core_cap = m.root_cap(u_core);
    m.put_cap(c, SLOT_UNTYPED_CORE, u_core_cap)
        .expect("cap untyped core");
    let tcb_cap = m
        .retype(SlotRef::new(c, SLOT_UNTYPED_CORE), ObjType::Tcb, 0, 0)
        .expect("retype tcb");
    m.put_cap(c, SLOT_TCB, tcb_cap).expect("cap tcb");
    m.tcb_configure(SlotRef::new(c, SLOT_TCB), Some(SlotRef::new(c, SLOT_CNODE)))
        .expect("cspace = c");
    let tcb = m.cap_obj(tcb_cap).expect("obj tcb");
    Rig { m, c, tcb, u_cap }
}

impl Rig {
    /// `result` của `invoke::dispatch` với cap ở slot `slot` (invoked cap).
    fn call(
        &mut self,
        env: &mut Env,
        slot: usize,
        method: u32,
        args: [u64; 4],
        len: u8,
    ) -> Result<(u64, u64), u64> {
        crate::invoke::dispatch(
            &mut self.m,
            self.tcb,
            SlotRef::new(self.c, slot),
            info(method, len),
            &args,
            env,
        )
    }

    /// `Untyped.Retype` qua **đường VM** rồi trả slot đích.
    fn retype(&mut self, env: &mut Env, ty: ObjType, size_bits: u64, dst: usize) -> u64 {
        let id = type_id(ty).expect("spec có loại");
        let out = self
            .call(
                env,
                SLOT_UNTYPED,
                crate::invoke::METHOD_RETYPE,
                [dst as u64, id, size_bits, 0],
                4,
            )
            .expect("retype qua arch");
        assert_eq!(out, (0, dst as u64), "a1 = slot đích (hợp đồng ABI)");
        dst as u64
    }

    fn cap_at(&self, slot: usize) -> CapId {
        self.m.cap_at(self.c, slot).expect("cap ở slot")
    }
}

/// `MessageInfo`: `length` (bit 28..) = số MR, `label` (bit 0..) = method, `caps = 0`.
fn info(label: u32, len: u8) -> u64 {
    u64::from(len) << 28 | u64::from(label)
}

/// Id **sinh từ spec** của loại object (`D2-11`: không chép số tay).
fn type_id(ty: ObjType) -> Option<u64> {
    crate::invoke::type_id(ty)
}

// =============================================================================================
// Ca 1 — Untyped.Retype trên động cơ VM (không qua hook)
// =============================================================================================

#[test]
fn retype_frame_qua_arch() {
    let mut r = rig();
    let mut env = Env::new(true);
    r.retype(&mut env, ObjType::Frame, 12, 5);
    // Cap đích **là** Frame do động cơ cấp (không phải object đại diện của object layer).
    assert_eq!(r.m.cap_kind(r.cap_at(5)).expect("cap_kind"), ObjType::Frame);
    assert_eq!(r.m.frame_size_bits(r.cap_at(5)).expect("bits"), 12);
    // Nhánh VM **không** gọi hook object layer (đó là toàn bộ mục đích của `KT-417j`).
    assert_eq!(env.invokes, 0, "đường VM không được gọi env.invoke");
    // Bất biến **cap/MDB** của cây vẫn xanh sau khi object do core cấp (byte của Untyped core
    // được `check_bytes` soát riêng — xem ghi chú `rig`).
    r.m.check_caps().expect("check_caps");
    r.m.check_bytes(
        r.m.cap_obj(r.m.cap_at(r.c, SLOT_UNTYPED_CORE).expect("core ucap"))
            .expect("u obj"),
    )
    .expect("check_bytes Untyped core");
}

// =============================================================================================
// Ca 2 — Frame.Map / Frame.Unmap qua arch, flush được kéo hết
// =============================================================================================

#[test]
fn frame_map_roi_unmap_qua_arch() {
    let mut r = rig();
    let mut env = Env::new(true);
    r.retype(&mut env, ObjType::Frame, 12, 5);
    r.retype(&mut env, ObjType::VSpace, 0, 6);
    let frame = r.cap_at(5);
    let vs = r.cap_at(6);
    let frame_pa = r.m.frame_pa(frame).expect("frame_pa");

    // Frame.Map: MR0 = cptr VSpace (6), MR1 = VA, MR2 = cờ.
    let out = r
        .call(
            &mut env,
            5,
            crate::invoke::METHOD_MAP,
            [6, VA, RW_USER, 0],
            3,
        )
        .expect("Frame.Map qua arch");
    assert_eq!(out, (0, 0));
    let walk = r.m.vm_walk(&env.ram, vs, VA).expect("vm_walk");
    assert!(walk.valid && walk.leaf, "leaf phải hợp lệ");
    assert_eq!(walk.phys, frame_pa, "leaf phải trỏ đúng PA của Frame");
    // Hàng flush đã được **kéo** qua arch (sfence) — không còn yêu cầu treo.
    assert_eq!(r.m.pending_flushes(), 0, "flush phải được drain");
    assert!(env.ram.flushes > 0, "arch phải nhận ít nhất một flush");

    // Frame.Unmap cùng cap Frame ⇒ gỡ đúng mapping, leaf invalid.
    let out = r
        .call(&mut env, 5, crate::invoke::METHOD_UNMAP, [6, VA, 0, 0], 2)
        .expect("Frame.Unmap qua arch");
    assert_eq!(out, (0, 0));
    assert!(
        !r.m.vm_walk(&env.ram, vs, VA).expect("vm_walk").valid,
        "sau unmap leaf phải invalid"
    );
    assert_eq!(env.invokes, 0);
    r.m.check_caps().expect("check_caps");
}

// =============================================================================================
// Ca 3 — M1: Frame.Unmap phải ràng buộc Frame ↔ mapping (không gỡ hộ Frame khác)
// =============================================================================================

#[test]
fn frame_unmap_sai_frame_tra_invalid_capability() {
    let mut r = rig();
    let mut env = Env::new(true);
    r.retype(&mut env, ObjType::Frame, 12, 5);
    r.retype(&mut env, ObjType::Frame, 12, 7);
    r.retype(&mut env, ObjType::VSpace, 0, 6);
    let vs = r.cap_at(6);
    r.call(
        &mut env,
        5,
        crate::invoke::METHOD_MAP,
        [6, VA, RW_USER, 0],
        3,
    )
    .expect("map frame 5");
    // Cap Frame **khác** (slot 7) gọi Unmap trên cùng `va` ⇒ `InvalidCapability` 1.
    let err = r
        .call(&mut env, 7, crate::invoke::METHOD_UNMAP, [6, VA, 0, 0], 2)
        .expect_err("M1 phải từ chối");
    assert_eq!(err, u64::from(crate::KError::InvalidCapability.id()));
    // Mapping **còn nguyên** (nguyên tử: không gỡ hộ).
    let walk = r.m.vm_walk(&env.ram, vs, VA).expect("vm_walk");
    assert!(walk.valid && walk.leaf, "mapping của Frame 5 phải còn");
}

// =============================================================================================
// Ca 4 — PageTable.{Map,Unmap} qua arch (bảng lá do caller sở hữu)
// =============================================================================================

#[test]
fn pt_map_va_pt_unmap_qua_arch() {
    let mut r = rig();
    let mut env = Env::new(true);
    r.retype(&mut env, ObjType::Frame, 12, 5);
    r.retype(&mut env, ObjType::VSpace, 0, 6);
    r.retype(&mut env, ObjType::PageTable, 0, 7);
    let frame = r.cap_at(5);
    let frame_pa = r.m.frame_pa(frame).expect("frame_pa");
    let vs = r.cap_at(6);
    // PageTable.Map: invoked = cap PageTable (slot 7); MR0 = VSpace, MR1 = VA,
    // MR2 = Frame, MR3 = cờ.
    let out = r
        .call(
            &mut env,
            7,
            crate::invoke::METHOD_MAP,
            [6, VA2, 5, RW_USER],
            4,
        )
        .expect("PageTable.Map qua arch");
    assert_eq!(out, (0, 0));
    let walk = r.m.vm_walk(&env.ram, vs, VA2).expect("vm_walk");
    assert!(walk.valid && walk.leaf);
    assert_eq!(walk.phys, frame_pa);
    // PageTable.Unmap: MR0 = VSpace, MR1 = VA.
    let out = r
        .call(&mut env, 7, crate::invoke::METHOD_UNMAP, [6, VA2, 0, 0], 2)
        .expect("PageTable.Unmap qua arch");
    assert_eq!(out, (0, 0));
    assert!(!r.m.vm_walk(&env.ram, vs, VA2).expect("vm_walk").valid);
    assert_eq!(env.invokes, 0);
    r.m.check_caps().expect("check_caps");
}

// =============================================================================================
// Ca 5 — CNode.Revoke ⇒ `Machine::revoke_with_vm` (teardown VM của **một** cây)
// =============================================================================================

#[test]
fn cnode_revoke_qua_arch() {
    let mut r = rig();
    let mut env = Env::new(true);
    // Tạo cây: Frame + VSpace + PageTable dưới Untyped, map một leaf để teardown có việc.
    r.retype(&mut env, ObjType::Frame, 12, 5);
    r.retype(&mut env, ObjType::VSpace, 0, 6);
    r.retype(&mut env, ObjType::PageTable, 0, 7);
    r.call(
        &mut env,
        5,
        crate::invoke::METHOD_MAP,
        [6, VA, RW_USER, 0],
        3,
    )
    .expect("map");
    assert_eq!(r.m.counts().mappings, 1);
    // CNode.Revoke trên **cap CNode** ở slot 12, `MR0` = slot 10 (cap Untyped) ⇒ huỷ cả cây.
    let out = r
        .call(
            &mut env,
            SLOT_CNODE,
            crate::invoke::CNODE_REVOKE,
            [SLOT_UNTYPED as u64, 0, 0, 0],
            1,
        )
        .expect("CNode.Revoke qua arch");
    assert!(out.1 >= 1, "phải xoá ít nhất 1 cap con, được {}", out.1);
    // Object VM của cây đã chết: 0 mapping, 0 Frame/VSpace/PageTable sống, 0 flush treo.
    let counts = r.m.counts();
    assert_eq!(counts.mappings, 0, "0 mapping sau revoke");
    assert_eq!(counts.frames, 0, "0 Frame sau revoke");
    assert_eq!(counts.vspaces, 0, "0 VSpace sau revoke");
    assert_eq!(counts.page_tables, 0, "0 PageTable sau revoke");
    assert_eq!(r.m.pending_flushes(), 0, "flush của teardown phải được kéo");
    assert_eq!(env.invokes, 0);
    r.m.check_caps().expect("check_caps sau revoke");
    let _ = r.u_cap;
}

// =============================================================================================
// Ca 6 — Frame **boot** (B4): map/unmap qua arch, **0** byte arena tiêu thêm
// =============================================================================================

#[test]
fn boot_frame_map_duoc_qua_arch() {
    let mut r = rig();
    let mut env = Env::new(true);
    // Frame **boot**: PA thật ngoài mọi Untyped (`add_boot_frame`, B4 của `KT-417i`).
    let boot_cap =
        r.m.add_boot_frame(BOOT_FRAME_PA, 12)
            .expect("add_boot_frame");
    r.m.put_cap(r.c, 9, boot_cap).expect("cap boot frame");
    assert_eq!(
        r.m.frame_pa(boot_cap).expect("frame_pa boot"),
        BOOT_FRAME_PA,
        "PA Frame boot = Meta.offset"
    );
    // Không tiêu byte arena/PA của Untyped nào (một nguồn: `frame_budget`).
    let budget_before = r.m.frame_budget(r.u_cap).expect("frame_budget");
    r.retype(&mut env, ObjType::VSpace, 0, 6);
    let vs = r.cap_at(6);
    let out = r
        .call(
            &mut env,
            9,
            crate::invoke::METHOD_MAP,
            [6, VA, RW_USER, 0],
            3,
        )
        .expect("Frame.Map Frame boot");
    assert_eq!(out, (0, 0));
    let walk = r.m.vm_walk(&env.ram, vs, VA).expect("vm_walk");
    assert!(walk.valid && walk.leaf, "Frame boot phải map được");
    assert_eq!(walk.phys, BOOT_FRAME_PA, "leaf phải trỏ PA boot thật");
    let budget_after = r.m.frame_budget(r.u_cap).expect("frame_budget");
    assert_eq!(
        budget_before.used, budget_after.used,
        "Frame boot không tiêu cửa sổ PA của Untyped"
    );
    // Unmap chạy đúng cho object boot.
    r.call(&mut env, 9, crate::invoke::METHOD_UNMAP, [6, VA, 0, 0], 2)
        .expect("Frame.Unmap Frame boot");
    assert!(!r.m.vm_walk(&env.ram, vs, VA).expect("vm_walk").valid);
    assert_eq!(env.invokes, 0);
    r.m.check_caps().expect("check_caps");
}

// =============================================================================================
// Ca 7 — VSpace **boot**: root/asid thật đọc được bằng API compat (nền cho `resolve_vspace`)
// =============================================================================================

#[test]
fn boot_vspace_co_root_asid_that() {
    // Cảnh **chỉ VM** (không TCB/Untyped core) ⇒ `check_objmem` phủ trọn trạng thái và xanh.
    let mut m = Machine::<StaticStore, TestObserver>::new();
    m.add_vm_untyped(ARENA, ARENA_BYTES, PA0)
        .expect("add_vm_untyped");
    let boot_vs = m.add_boot_vspace(BOOT_ROOT_PA, 1).expect("add_boot_vspace");
    assert_eq!(
        m.vspace_root_pa(boot_vs).expect("root"),
        BOOT_ROOT_PA,
        "root PA của VSpace boot = root thật đã dựng"
    );
    assert_eq!(m.vspace_asid(boot_vs).expect("asid"), 1);
    // Helper `KT-417i` trên `ObjId` (đường `resolve_vspace` của `KT-417k`) trả **cùng** giá trị.
    let obj = m.cap_info(boot_vs).expect("cap_info").obj;
    assert_eq!(
        m.vspace_root_and_asid_by_obj(obj).expect("by_obj"),
        (BOOT_ROOT_PA, 1)
    );
    m.check_objmem().expect("check_objmem");
    // ASID trùng ⇒ `Busy` (không có hai VSpace cùng ASID).
    assert_eq!(
        m.add_boot_vspace(BOOT_ROOT_PA + 0x1000, 1)
            .expect_err("asid trùng"),
        crate::KError::Busy
    );
}

// =============================================================================================
// Ca 7b — `PageTable.Map` với Frame **boot** (nhánh thứ hai của item 3) + VSpace boot fail-closed
// =============================================================================================

#[test]
fn pt_map_voi_boot_frame_qua_arch() {
    let mut r = rig();
    let mut env = Env::new(true);
    let boot_cap =
        r.m.add_boot_frame(BOOT_FRAME_PA2, 12)
            .expect("add_boot_frame");
    r.m.put_cap(r.c, 9, boot_cap).expect("cap boot frame");
    r.retype(&mut env, ObjType::VSpace, 0, 6);
    r.retype(&mut env, ObjType::PageTable, 0, 7);
    let vs = r.cap_at(6);
    let out = r
        .call(
            &mut env,
            7,
            crate::invoke::METHOD_MAP,
            [6, VA2, 9, RW_USER],
            4,
        )
        .expect("PageTable.Map Frame boot");
    assert_eq!(out, (0, 0));
    let walk = r.m.vm_walk(&env.ram, vs, VA2).expect("vm_walk");
    assert!(
        walk.valid && walk.leaf,
        "bảng lá + Frame boot phải map được"
    );
    assert_eq!(walk.phys, BOOT_FRAME_PA2, "leaf trỏ PA boot");
    assert_eq!(env.invokes, 0);
    r.m.check_caps().expect("check_caps");
}

/// VSpace **boot** không có Untyped nguồn ⇒ map cần bảng trung gian **mới** bị chặn
/// `NotEnoughMemory` (9) — fail-closed, **không** mượn arena của người khác, **không** đổi PTE.
#[test]
fn boot_vspace_thieu_bang_tra_not_enough_memory() {
    let mut m = Machine::<StaticStore, TestObserver>::new();
    m.add_vm_untyped(ARENA, ARENA_BYTES, PA0)
        .expect("add_vm_untyped");
    let vs = m.add_boot_vspace(BOOT_ROOT_PA, 2).expect("add_boot_vspace");
    let fr = m
        .add_boot_frame(BOOT_FRAME_PA3, 12)
        .expect("add_boot_frame");
    assert_eq!(
        m.vm_map(&mut __RamOnly, vs, VA, fr, MapFlags::RW_NX_USER)
            .expect_err("VSpace boot thiếu bảng"),
        crate::KError::NotEnoughMemory
    );
    assert!(
        !m.vm_walk(&__RamOnly, vs, VA).expect("walk").valid,
        "không được để PTE dở"
    );
    m.check_objmem().expect("check_objmem");
}

/// Arch tối giản cho ca VSpace boot (PTE rỗng, PA ngoài mọi bảng) — chỉ cần **kiểu**.
struct __RamOnly;

impl PhysMem for __RamOnly {
    fn read_u64(&self, _pa: u64) -> Option<u64> {
        // Bảng rỗng (mọi PTE = 0) — đủ để `vm_missing_tables` đếm số bảng còn thiếu.
        Some(0)
    }
    fn write_u64(&mut self, _pa: u64, _value: u64) -> bool {
        false
    }
}

impl ArchVmOps for __RamOnly {
    fn pte_load(&self, _table_pa: u64, _index: usize) -> Option<u64> {
        Some(0)
    }
    fn pte_store(&mut self, _table_pa: u64, _index: usize, _value: u64) -> bool {
        false
    }
    fn flush(&mut self, _req: FlushRequest) {}
    fn physmap(&self, _pa: u64) -> Option<u64> {
        None
    }
}

// =============================================================================================
// Ca 8 — Không có arch ⇒ **fail-closed** `NotSupported` (`KT-417l`: đường cũ đã xoá)
// =============================================================================================

/// **`KT-417l`** (`D2-269` mục 3) — nền tảng **không** cấp `arch` (`arch_vm() → None`) thì sáu phép
/// VM trả `NotSupported` 18 và **không** chạm hook object layer (`invokes == 0`). `KT-417j` để
/// đường cũ chạy ở đây; `KT-417l` **xoá hẳn** đường ấy (module bridge object "đại diện") nên
/// hợp đồng mới là
/// **không đoán ngữ nghĩa** khi thiếu cửa PTE.
#[test]
fn khong_co_arch_thi_not_supported() {
    let mut r = rig();
    let mut env = Env::new(false);
    let id = type_id(ObjType::Frame).expect("Frame");
    let err = r
        .call(
            &mut env,
            SLOT_UNTYPED,
            crate::invoke::METHOD_RETYPE,
            [5, id, 12, 0],
            4,
        )
        .expect_err("không có arch ⇒ NotSupported");
    assert_eq!(err, u64::from(crate::KError::NotSupported.id()));
    assert_eq!(env.invokes, 0, "không còn hook object layer để gọi");
    // Cặp `(Untyped, Map)` vẫn ngoài danh sách trắng ⇒ cùng mã, cùng 0 lần gọi hook.
    assert_eq!(
        r.call(&mut env, SLOT_UNTYPED, crate::invoke::METHOD_MAP, [0; 4], 3)
            .expect_err("ngoài danh sách trắng"),
        u64::from(crate::KError::NotSupported.id())
    );
    assert_eq!(env.invokes, 0);
    // Cờ map mà cảnh đã dùng vẫn là hằng của động cơ (không có bảng cờ thứ hai).
    let _ = MapFlags::RW_NX_USER;
}

// =============================================================================================
// Ca 9–10 — `add_boot_frame`/`add_boot_vspace` **idempotent theo (PA, cỡ)/(root, asid)**
// (`KT-417j`: T1 aarch64 phát hiện `coretest::prepare` và K5 rig cùng neo một trang boot).
// =============================================================================================

#[test]
fn boot_frame_neo_lap_tra_cap_cung_object() {
    let mut r = rig();
    let a = r.m.add_boot_frame(0x0040_0000, 12).expect("lần 1");
    let n_obj = r.m.n_objects;
    let b = r.m.add_boot_frame(0x0040_0000, 12).expect("lần 2");
    assert_ne!(a, b, "lần 2 phải trả cap **mới**");
    assert_eq!(r.m.n_objects, n_obj, "không tạo object thứ hai");
    assert_eq!(r.m.cap_info(b).expect("cap").ty, ObjType::Frame);
    // PA **khác** vẫn là object mới (không nuốt nhầm).
    let c = r.m.add_boot_frame(0x0041_0000, 12).expect("PA khác");
    assert_eq!(r.m.n_objects, n_obj + 1);
    assert_ne!(c, b);
}

#[test]
fn boot_vspace_neo_lap_idempotent_va_busy() {
    let mut r = rig();
    let a = r.m.add_boot_vspace(0x0050_0000, 11).expect("lần 1");
    let n_obj = r.m.n_objects;
    let b = r.m.add_boot_vspace(0x0050_0000, 11).expect("lần 2");
    assert_ne!(a, b);
    assert_eq!(r.m.n_objects, n_obj, "không tạo object thứ hai");
    // Cùng `asid`, **root khác** ⇒ vẫn `Busy` (bất biến một VSpace/ASID).
    assert_eq!(
        r.m.add_boot_vspace(0x0051_0000, 11)
            .expect_err("asid trùng"),
        crate::KError::Busy
    );
}
