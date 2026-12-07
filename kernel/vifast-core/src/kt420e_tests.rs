// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-420e` (`D2-274` Q4)** — test host cho `Frame.GetAddress` (method 2 của `[object].Frame`,
//! **ĐÃ CÀI** ở task này): trả PA **thật** của Frame qua `Machine::frame_pa` (một nguồn với
//! `Frame.Map`/`Frame.Unmap`), cho **mọi** Frame (RAM của Untyped lẫn Frame **boot**), không
//! phình `VmObjMeta`.
//!
//! | Ca | Điều đo |
//! |---|---|
//! | `get_address_frame_untyped_tra_pa_that` | 2 Frame liên tiếp ⇒ `PA0` và `PA0 + 4096` (đọc `a3.pa_off`, không hardcode) |
//! | `get_address_frame_boot_tra_pa_that` | Frame **boot** (`add_boot_frame`) ⇒ `a1` = `Meta.offset` = PA truyền vào |
//! | `get_address_thieu_right_read_tra_3` | cap Frame **không** có `RIGHT_READ` ⇒ `InsufficientRights` 3, **0** thay đổi |
//! | `get_address_cap_chet_tra_1` | Frame đã `Revoke` ⇒ `InvalidCapability` 1 |
//! | `get_address_sai_loai_tra_2` | gọi thẳng trên cap `VSpace` ⇒ `WrongObjectType` 2 |
//! | `get_address_loi_noi_bo_chieu_18` | `RangeError`/`IllegalOperation` ⇒ `NotSupported` 18, mã khác đi 1-1 |
#![cfg(test)]

extern crate std;

use std::vec;
use std::vec::Vec;

use crate::error::{ObjType, SlotRef};
use crate::machine::Machine;
use crate::observer::TestObserver;
use crate::spec::{RIGHT_READ, RIGHT_WRITE};
use crate::store::StaticStore;
use crate::syscall::SyscallEnv;
use crate::vm::{ArchVmOps, FlushRequest, PhysMem};

// ---------------------------------------------------------------------------------------------
// Arch host tối thiểu — `Frame.GetAddress` **không** chạm PTE nên arch chỉ cần hợp lệ.
// ---------------------------------------------------------------------------------------------

/// RAM phẳng `0..len` (PA = chỉ số byte); `flush` đếm được (0 ở ca này — GetAddress là đọc thuần).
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
        let slice = self.bytes.get(start..start.checked_add(8)?)?;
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

/// `SyscallEnv` của cảnh: `arch_vm()` **luôn** `Some` (nền tảng sản phẩm riscv64) — nhờ vậy
/// `Frame.Map`/`Frame.Unmap` chạy được trên cùng cây và PA của `Frame` là PA **thật** của Untyped.
///
/// `invoke` (đường object layer cũ) bị **đếm** để chứng minh `Frame.GetAddress` không đi qua nó.
struct Env {
    ram: Ram,
    invokes: u32,
}

impl Env {
    fn new() -> Self {
        Self {
            ram: Ram::new(16 * 1024 * 1024),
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
        Some(&mut self.ram)
    }
}

// ---------------------------------------------------------------------------------------------
// Cảnh: 1 Untyped VM + CNode 16 ô + TCB gọi
// ---------------------------------------------------------------------------------------------

/// Arena 1 MiB ở 8 MiB (trong RAM 16 MiB), cửa sổ PA nhãn 4 MiB (căn 2 MiB).
const ARENA: u64 = 0x0080_0000;
const ARENA_BYTES: u32 = 1 << 20;
const PA0: u64 = 0x0040_0000;
/// Frame **boot** — PA thật 4 KiB ngoài mọi Untyped (trong RAM 16 MiB).
const BOOT_FRAME_PA: u64 = 0x0030_0000;
/// Untyped **core** riêng cho TCB (cùng lý do `KT-417j`: hai sổ byte chưa hợp nhất).
const CORE_ARENA: u64 = 0x8400_0000;

const SLOT_CNODE: usize = 12;
const SLOT_TCB: usize = 1;
const SLOT_UNTYPED: usize = 10;
const SLOT_UNTYPED_CORE: usize = 11;
/// Đích của `Untyped.Retype` (Frame thứ nhất/thứ hai).
const SLOT_FRAME: usize = 5;
const SLOT_FRAME2: usize = 6;
/// Cap **mint** không có `RIGHT_READ` (ca âm quyền).
const SLOT_FRAME_NO_READ: usize = 7;
/// Frame **boot** và VSpace (ca âm `WrongObjectType`).
const SLOT_BOOT_FRAME: usize = 8;
const SLOT_VSPACE: usize = 9;

struct Rig {
    m: Machine,
    c: crate::error::ObjId,
    tcb: crate::error::ObjId,
}

fn rig() -> Rig {
    let mut m = Machine::<StaticStore, TestObserver>::new();
    let u_cap = m
        .add_vm_untyped(ARENA, ARENA_BYTES, PA0)
        .expect("add_vm_untyped");
    let u_core = m.add_untyped(CORE_ARENA, 1 << 16);
    let c = m.add_cnode(16);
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
    Rig { m, c, tcb }
}

/// `MessageInfo`: `length` (bit 28..) = số MR, `label` (bit 0..) = method, `caps = 0`.
fn info(label: u32, len: u8) -> u64 {
    u64::from(len) << 28 | u64::from(label)
}

impl Rig {
    /// `Untyped.Retype` trên Untyped VM của cảnh ⇒ slot đích (`a1`).
    fn retype(&mut self, env: &mut Env, ty: ObjType, size_bits: u64, dst: usize) {
        let id = crate::invoke::type_id(ty).expect("spec có loại");
        let out = crate::invoke::dispatch(
            &mut self.m,
            self.tcb,
            SlotRef::new(self.c, SLOT_UNTYPED),
            info(crate::invoke::METHOD_RETYPE, 4),
            &[dst as u64, id, size_bits, 0],
            env,
        )
        .expect("Retype qua arch");
        assert_eq!(out, (0, dst as u64));
    }

    /// `Frame.GetAddress` trên cap ở `slot` (0 MR — `params = ["frame"]`).
    fn get_address(&mut self, env: &mut Env, slot: usize) -> Result<(u64, u64), u64> {
        crate::invoke::dispatch(
            &mut self.m,
            self.tcb,
            SlotRef::new(self.c, slot),
            info(crate::invoke::FRAME_GETADDRESS, 0),
            &[0; 4],
            env,
        )
    }
}

// =============================================================================================
// Dương — PA thật của Frame (RAM của Untyped lẫn Frame boot)
// =============================================================================================

#[test]
fn get_address_frame_untyped_tra_pa_that() {
    let mut r = rig();
    let mut env = Env::new();
    r.retype(&mut env, ObjType::Frame, 12, SLOT_FRAME);
    r.retype(&mut env, ObjType::Frame, 12, SLOT_FRAME2);

    // PA đọc từ **cùng** nguồn `frame_pa` (một nguồn với Frame.Map/Unmap) — không chép hằng PA.
    let frame = r.m.cap_at(r.c, SLOT_FRAME).expect("cap frame");
    let want = r.m.frame_pa(frame).expect("frame_pa");
    assert_eq!(want, PA0, "Frame đầu của Untyped ở đáy cửa sổ PA");
    let out = r
        .get_address(&mut env, SLOT_FRAME)
        .expect("Frame.GetAddress");
    assert_eq!(out, (0, want), "a1 = PA thật của Frame");
    assert_eq!(env.invokes, 0, "GetAddress không đi qua object layer");

    // Frame thứ hai: PA = PA0 + 4096 — chứng minh đọc `a3.pa_off` **từng** Frame, không hardcode.
    let frame2 = r.m.cap_at(r.c, SLOT_FRAME2).expect("cap frame 2");
    let want2 = r.m.frame_pa(frame2).expect("frame_pa 2");
    assert_eq!(want2, PA0 + 4096);
    assert_eq!(
        r.get_address(&mut env, SLOT_FRAME2).expect("GetAddress 2"),
        (0, want2)
    );
    assert_eq!(env.ram.flushes, 0, "GetAddress là đọc thuần: 0 flush");
    assert_eq!(r.m.frame_size_bits(frame).expect("size bits"), 12);
}

#[test]
fn get_address_frame_boot_tra_pa_that() {
    let mut r = rig();
    let mut env = Env::new();
    let cap =
        r.m.add_boot_frame(BOOT_FRAME_PA, 12)
            .expect("add_boot_frame");
    r.m.put_cap(r.c, SLOT_BOOT_FRAME, cap)
        .expect("cap boot frame");
    let out = r
        .get_address(&mut env, SLOT_BOOT_FRAME)
        .expect("Frame.GetAddress boot");
    assert_eq!(
        out,
        (0, BOOT_FRAME_PA),
        "Frame boot trả `Meta.offset` (PA thật ngoài mọi Untyped)"
    );
    // 0 byte arena bị tiêu: Frame boot không thuộc Untyped nào.
    assert_eq!(r.m.frame_size_bits(cap).expect("bits"), 12);
}

// =============================================================================================
// Âm 1 — thiếu `RIGHT_READ` ⇒ `InsufficientRights` 3
// =============================================================================================

#[test]
fn get_address_thieu_right_read_tra_3() {
    let mut r = rig();
    let mut env = Env::new();
    r.retype(&mut env, ObjType::Frame, 12, SLOT_FRAME);
    // Cap **mint** chỉ có `RIGHT_WRITE` (thiếu `RIGHT_READ`) — `Frame.GetAddress` đòi `RIGHT_READ`.
    r.m.mint(
        SlotRef::new(r.c, SLOT_FRAME),
        SlotRef::new(r.c, SLOT_FRAME_NO_READ),
        RIGHT_WRITE,
        None,
    )
    .expect("mint frame w-only");
    // Chứng minh **đúng** bit quyền thiếu: `RIGHT_READ` vắng, `RIGHT_WRITE` có.
    let ro =
        r.m.cap_at(r.c, SLOT_FRAME_NO_READ)
            .expect("cap mint w-only");
    let rights = r.m.cap_info(ro).expect("cap_info").rights;
    assert_eq!(rights & RIGHT_READ, 0, "cap mint phải thiếu RIGHT_READ");
    assert_ne!(rights & RIGHT_WRITE, 0, "cap mint phải có RIGHT_WRITE");
    let err = r
        .get_address(&mut env, SLOT_FRAME_NO_READ)
        .expect_err("thiếu RIGHT_READ phải bị từ chối");
    assert_eq!(err, 3, "InsufficientRights 3");
    // Trạng thái **không** đổi: cap gốc vẫn đọc được PA (quyền của nó còn nguyên).
    let frame = r.m.cap_at(r.c, SLOT_FRAME).expect("cap frame");
    assert_eq!(
        r.get_address(&mut env, SLOT_FRAME).expect("cap gốc"),
        (0, r.m.frame_pa(frame).expect("pa"))
    );
}

// =============================================================================================
// Âm 2 — cap chết ⇒ `InvalidCapability` 1
// =============================================================================================

#[test]
fn get_address_cap_chet_tra_1() {
    let mut r = rig();
    let mut env = Env::new();
    r.retype(&mut env, ObjType::Frame, 12, SLOT_FRAME);
    let cap = r.m.cap_at(r.c, SLOT_FRAME).expect("cap frame");
    let stale = r.m.cap_info(cap).expect("cap_info");
    // `CNode.Delete` gỡ cap ⇒ `CapId` thành **chết**. Gọi thẳng `invoke_vm::get_address` với ảnh
    // chụp **cũ** (`CapInfo`, `Copy`) đúng là trạng thái đua mà nhánh phòng thủ phải chặn: cửa
    // ABI thật (`dispatch`) đọc lại `cap_info` trước nên không bao giờ thấy cap chết, còn hàm
    // này phải giữ `InvalidCapability` 1 chứ không đọc PA của object đã chết.
    r.m.delete(SlotRef::new(r.c, SLOT_FRAME)).expect("delete");
    assert_eq!(
        r.m.cap_kind(cap).unwrap_err(),
        crate::KError::InvalidCapability
    );
    let err = crate::invoke::invoke_vm::get_address(&r.m, cap, stale)
        .expect_err("cap chết phải bị từ chối");
    assert_eq!(err, 1, "InvalidCapability 1");
    // Cùng `CapId` chết qua `frame_pa` (nguồn PA duy nhất) — một mã, không lệch giữa hai cửa.
    assert_eq!(
        r.m.frame_pa(cap).unwrap_err(),
        crate::KError::InvalidCapability
    );
}

// =============================================================================================
// Âm 3 — sai loại ⇒ `WrongObjectType` 2 (gọi thẳng `invoke_vm::get_address`)
// =============================================================================================

#[test]
fn get_address_sai_loai_tra_2() {
    let mut r = rig();
    let mut env = Env::new();
    r.retype(&mut env, ObjType::VSpace, 0, SLOT_VSPACE);
    let cap = r.m.cap_at(r.c, SLOT_VSPACE).expect("cap vspace");
    let cinfo = r.m.cap_info(cap).expect("cap_info");
    assert_eq!(cinfo.ty, ObjType::VSpace);
    let err = crate::invoke::invoke_vm::get_address(&r.m, cap, cinfo)
        .expect_err("cap VSpace không phải Frame");
    assert_eq!(err, 2, "WrongObjectType 2 (spec Frame.GetAddress.errors)");
}

// =============================================================================================
// Ca 4 — chiếu lỗi nội bộ: `RangeError`/`IllegalOperation` ⇒ `NotSupported` 18
// =============================================================================================

#[test]
fn get_address_loi_noi_bo_chieu_18() {
    use crate::KError;
    // Hai mã nội bộ mà `frame_pa` có thể trả (PA ngoài cửa sổ Untyped / bản ghi hỏng) **không**
    // nằm trong `[method_signature."Frame.GetAddress"].errors` ⇒ phải chiếu `NotSupported` 18,
    // không rò `RangeError` 19 ra U-mode (cùng hợp đồng F1 của `invoke_vm::vm_abi_code`).
    assert_eq!(
        crate::invoke::invoke_vm::vm_abi_code_for_test(KError::RangeError),
        18
    );
    assert_eq!(
        crate::invoke::invoke_vm::vm_abi_code_for_test(KError::IllegalOperation),
        18
    );
    // Mọi mã khác đi **1-1** (không nuốt mã mà spec đã hứa).
    for (err, want) in [
        (KError::InvalidCapability, 1),
        (KError::WrongObjectType, 2),
        (KError::InsufficientRights, 3),
        (KError::NotSupported, 18),
    ] {
        assert_eq!(crate::invoke::invoke_vm::vm_abi_code_for_test(err), want);
    }
    // `KError::RangeError` **không** được xuất hiện trong `errors` của chữ ký (spec canh F6).
    assert_ne!(KError::RangeError.id(), 18);
}
