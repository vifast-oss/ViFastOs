// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-456`** (`D2-318`/`D2-319`/`D2-321` Đợt 3a Slot 3) — test host cho
//! **`Untyped.Retype(IOSpace)` từ U-mode**.
//!
//! # Vì sao có tệp này
//!
//! `KT-419b` (`D2-274`) đã cài **động cơ** `IOSpace` (`retype_vm_ios`, `invoke_io`, `core_io`) và
//! cho **rig kernel** `retype_vm(IOSpace)` chạy thật (`ktest-iommu`). Nhưng đường **syscall**
//! (`invoke::dispatch` → `invoke_vm::retype` → `retype_target`) vẫn **chưa** mở `IOSpace`:
//! `retype_target` chỉ trả `Frame`/`PageTable`/`VSpace` ⇒ U-mode gọi `Untyped.Retype` với id
//! `IOSpace` (14) nhận **`NotSupported` 18**, nên `pcidrv::claim::attach` (bước 1 của chuỗi
//! `Retype(IOSpace)` → `IOSpace.Attach(bdf)`) **không bao giờ** đi được trên đường sản phẩm.
//! `KT-456` mở đúng hai dòng danh sách trắng (`invoke::retype_target` + `invoke::type_id`) và
//! `retype_supported` — **0** đổi `spec/`, **0** nới `StaticStore`.
//!
//! # Bất biến phải giữ (đo được ở đây)
//!
//! * `IOSpace` cấp từ `Untyped` **không** tiêu byte arena/PA (`retype_vm_ios`: `size_bits` phải
//!   `0`), ra cap `IOSpace` với `BodyRef = BODY_IOS_SPACE`/`IO_SPACE_NONE` ⇒ `io_space_state`
//!   trả `attached = false`, `bdf = IO_BDF_NONE`, `n_maps = 0`;
//! * `size_bits != 0` ⇒ `InvalidArgument` 5 (nguyên tử: ô đích **rỗng** sau lỗi);
//! * loại **không** thuộc danh sách trắng VM (`Tcb`) vẫn `NotSupported` 18 — mở `IOSpace`
//!   **không** nới đường nào khác;
//! * parity L1 `vifast-sim`: `Machine::retype` (đường **mô hình**) vẫn từ chối `IOSpace` — tệp
//!   này **không** chạm đường ấy (xem `io419b_tests::retype_iospace_tu_untyped_va_bay_a`).
#![cfg(test)]

extern crate std;

use std::vec;
use std::vec::Vec;

use crate::error::{CapId, ObjId, ObjType, SlotRef};
use crate::machine::Machine;
use crate::observer::TestObserver;
use crate::store::StaticStore;
use crate::syscall::SyscallEnv;
use crate::vm::{ArchVmOps, FlushRequest, PhysMem};

// ---------------------------------------------------------------------------------------------
// Arch host: RAM phẳng (PA = chỉ số byte), PTE đi qua RAM
// ---------------------------------------------------------------------------------------------

/// RAM phẳng `0..len` cho host — đủ để `retype_vm_ios` không chạm byte nào (nhưng `dispatch`
/// vẫn cần `arch_vm()` trả `Some` để đi nhánh động cơ VM).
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

/// Arena 1 MiB ở 8 MiB (trong RAM 16 MiB), cửa sổ PA nhãn 4 MiB (căn 2 MiB) — cùng cảnh
/// `kt417j_tests` (một nguồn cách dựng, không phát minh cảnh mới).
const ARENA: u64 = 0x0080_0000;
const ARENA_BYTES: u32 = 1 << 20;
const PA0: u64 = 0x0040_0000;

// ---------------------------------------------------------------------------------------------
// Cảnh: Untyped VM + CNode 16 ô + TCB gọi
// ---------------------------------------------------------------------------------------------

/// `SyscallEnv` của cảnh: `arch_vm()` trả `Some(&mut Ram)` (nhánh động cơ VM), hook object layer
/// bị **đếm** để chứng minh đường VM không đi qua nó.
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

/// Cảnh tối thiểu: **hai** Untyped (VM cho `Frame`/`IOSpace`, core cho `Tcb`) + CNode 16 ô + TCB
/// gọi — đúng khuôn `kt417j_tests::rig` (hai sổ byte trong giai đoạn chuyển tiếp).
struct Rig {
    m: Machine,
    c: ObjId,
    tcb: ObjId,
}

const SLOT_CNODE: usize = 12;
const SLOT_TCB: usize = 1;
const SLOT_UNTYPED: usize = 10;
/// Untyped **core** (không phải VM) chỉ để cấp TCB.
const SLOT_UNTYPED_CORE: usize = 11;

fn rig() -> Rig {
    let mut m = Machine::<StaticStore, TestObserver>::new();
    let u_cap = m
        .add_vm_untyped(ARENA, ARENA_BYTES, PA0)
        .expect("add_vm_untyped");
    let u_core = m.add_untyped(0x8400_0000, 1 << 16);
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

    fn cap_at(&self, slot: usize) -> CapId {
        self.m.cap_at(self.c, slot).expect("cap ở slot")
    }
}

/// `MessageInfo`: `length` (bit 28..) = số MR, `label` (bit 0..) = method, `caps = 0`.
fn info(label: u32, len: u8) -> u64 {
    u64::from(len) << 28 | u64::from(label)
}

/// Id object theo **tên** trong `spec/abi.toml` (một nguồn với `invoke::object_id`).
fn object_id(name: &str) -> Option<u64> {
    crate::spec::CORE_OBJECTS
        .iter()
        .chain(crate::spec::RESERVED_OBJECTS.iter())
        .find(|(n, _)| *n == name)
        .map(|(_, id)| u64::from(*id))
}

/// `Untyped.Retype(untyped, type, size_bits, flags)` với `type` = id **sinh từ spec** (`D2-11`).
fn retype_args(type_id: u64, size_bits: u64, dst: usize) -> [u64; 4] {
    [dst as u64, type_id, size_bits, 0]
}

// =============================================================================================
// Ca 1 — **đỏ-trước của `KT-456`**: U-mode `Retype(IOSpace)` bị từ chối trước khi mở danh sách
// trắng, và được cấp thật sau khi mở (cùng một lời gọi, cùng một cảnh).
// =============================================================================================

#[test]
fn retype_iospace_tu_u_mode_qua_syscall() {
    let mut r = rig();
    let mut env = Env::new();
    // Id **sinh từ `spec/abi.toml`** (`D2-11`): `IOSpace` = 14, không chép tay trong mã.
    let id = object_id("IOSpace").expect("spec/abi.toml phải có IOSpace");
    assert_eq!(id, 14, "id IOSpace từ spec");
    // **Đường U-mode thật (đỏ-trước `KT-456`)**: `Untyped.Retype` qua `invoke::dispatch`
    // (`size_bits = 0` như spec `IOSpace` — object **không** có bộ nhớ riêng, bảng IOVA 816 B
    // nằm trong `Machine`). Trước `KT-456`, `retype_target` chỉ có `Frame`/`PageTable`/`VSpace`
    // nên lời gọi này trả `NotSupported` 18 — đúng dòng panic dưới đây.
    let out = r
        .call(
            &mut env,
            SLOT_UNTYPED,
            crate::invoke::METHOD_RETYPE,
            retype_args(id, 0, 5),
            4,
        )
        .expect("KT-456: Untyped.Retype(IOSpace) phải Ok (không NotSupported 18)");
    assert_eq!(out, (0, 5), "a1 = ô đích (hợp đồng ABI)");
    // Bảng danh sách trắng phải **nói đúng** thứ vừa cấp (chẩn đoán + harness dùng chung).
    assert!(
        crate::invoke::retype_supported(ObjType::IOSpace),
        "KT-456: IOSpace là đích Retype được hỗ trợ"
    );
    assert_eq!(crate::invoke::type_id(ObjType::IOSpace), Some(id));
    assert_eq!(
        r.m.cap_kind(r.cap_at(5)).expect("cap_kind"),
        ObjType::IOSpace,
        "cap đích là IOSpace thật của động cơ VM"
    );
    let obj = r.m.cap_obj(r.cap_at(5)).expect("obj IOSpace");
    let st = r.m.io_space_state(obj).expect("io_space_state");
    assert!(!st.attached, "IOSpace mới cấp chưa Attach");
    assert_eq!(st.n_maps, 0, "chưa có mapping IOVA nào");
    assert_eq!(
        st.bdf,
        crate::core_io::IO_BDF_NONE,
        "BDF = sentinel 'chưa gắn thiết bị'"
    );
    // Đường VM **không** gọi hook object layer (`KT-417j`).
    assert_eq!(env.invokes, 0, "đường VM không được gọi env.invoke");
    // Bất biến cap/MDB vẫn xanh sau khi IOSpace được cấp từ Untyped VM.
    r.m.check_caps().expect("check_caps");
}

// =============================================================================================
// Ca 2 — ca âm: `size_bits != 0` ⇒ `InvalidArgument` 5, **không** để lại cap/object mồ côi
// =============================================================================================

#[test]
fn retype_iospace_size_bits_khac_0_la_invalid_argument() {
    let mut r = rig();
    let mut env = Env::new();
    let id = object_id("IOSpace").expect("IOSpace trong spec");
    let err = r
        .call(
            &mut env,
            SLOT_UNTYPED,
            crate::invoke::METHOD_RETYPE,
            retype_args(id, 12, 6),
            4,
        )
        .expect_err("size_bits 12 cho IOSpace phải bị từ chối");
    assert_eq!(
        err,
        u64::from(crate::KError::InvalidArgument.id()),
        "InvalidArgument 5"
    );
    assert!(
        r.m.cap_at(r.c, 6).is_err(),
        "lỗi nguyên tử: ô đích phải **rỗng** (không cap mồ côi)"
    );
    // Cùng ô đích, `size_bits = 0` ⇒ cấp được (chứng minh lỗi trên là do `size_bits`, không do ô).
    let out = r
        .call(
            &mut env,
            SLOT_UNTYPED,
            crate::invoke::METHOD_RETYPE,
            retype_args(id, 0, 6),
            4,
        )
        .expect("size_bits = 0 phải cấp được");
    assert_eq!(out, (0, 6));
}

// =============================================================================================
// Ca 3 — mở `IOSpace` **không** nới loại khác: `Tcb` qua động cơ VM vẫn `NotSupported` 18
// =============================================================================================

#[test]
fn retype_loai_khong_phai_vm_van_not_supported() {
    let mut r = rig();
    let mut env = Env::new();
    // Id `Tcb` **không** có trong `type_id` (chỉ loại VM) ⇒ lấy thẳng từ bảng object của spec.
    let tcb_id = object_id("Tcb").expect("Tcb trong spec");
    let err = r
        .call(
            &mut env,
            SLOT_UNTYPED,
            crate::invoke::METHOD_RETYPE,
            retype_args(tcb_id, 0, 7),
            4,
        )
        .expect_err("Tcb không phải đích Retype của động cơ VM");
    assert_eq!(
        err,
        u64::from(crate::KError::NotSupported.id()),
        "NotSupported 18"
    );
    assert!(
        r.m.cap_at(r.c, 7).is_err(),
        "không cấp cap cho loại bị từ chối"
    );
    // `retype_supported` chỉ đúng bốn loại VM — bất biến của danh sách trắng.
    assert!(crate::invoke::retype_supported(ObjType::Frame));
    assert!(crate::invoke::retype_supported(ObjType::PageTable));
    assert!(crate::invoke::retype_supported(ObjType::VSpace));
    assert!(!crate::invoke::retype_supported(ObjType::Tcb));
    assert!(!crate::invoke::retype_supported(ObjType::Untyped));
}
