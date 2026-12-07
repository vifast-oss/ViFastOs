// SPDX-License-Identifier: MIT OR Apache-2.0
//! **KT-417d** — test host cho `PageTable.{Map,Unmap}` (object 10, method 0/1) ở tầng **core**:
//! phân giải cap (`page_table` được gọi, `vspace` ở `MR0`, `frame` ở `MR2`), quyền, arity/cờ và
//! **hiệu ứng thật** trên PTE của VSpace.
//!
//! **`KT-417l`** (`D2-269` mục 3) — **đổi nguồn**, không đổi hợp đồng: đường object "đại diện"
//! của engine thứ hai (module bridge object "đại diện" + khoá object layer) đã **xoá**, nên
//! cảnh dưới đây
//! dựng **object thật** trên **một** cây Cap/MDB:
//!
//! - `PageTable` — `Untyped.Retype` thật (byte bảng lấy từ arena của Untyped, `KT-417h`);
//! - `VSpace` — [`Machine::add_boot_vspace`] (root PageTable **thật** đã dựng, `KT-417i` `B4`);
//! - `Frame` — [`Machine::add_boot_frame`] (PA **thật** ngoài mọi Untyped, `KT-417i` `B4`).
//!
//! Sáu phép VM chạy qua `invoke_vm` với `arch: &mut dyn ArchVmOps` (RAM phẳng của host), nên
//! phép kiểm **mạnh hơn** bản cũ: thay vì so "hook nhận đúng ba khoá", nó đi lại PTE để chứng
//! minh leaf trỏ **đúng** PA của Frame và `Unmap` gỡ đúng leaf đó.
//!
//! # Hai khác biệt **có chủ đích** (ghi ở báo cáo `KT-417l`)
//!
//! 1. `W|X` cùng lúc: bản cũ chuyển **nguyên bit** xuống object layer (core không có luật W^X);
//!    động cơ mới **sở hữu** PTE nên tự chặn ⇒ `WxViolation` 13 (D2-67). Ca `pt_map_co_sai`
//!    khẳng định mã **mới** — mạnh hơn, không nới.
//! 2. Không còn "khoá object layer" để so: danh tính object **là** `ObjId`/`CapId` trên một cây.
#![cfg(test)]

extern crate std;

use std::vec;
use std::vec::Vec;

use crate::error::{KError, ObjId, ObjType, SlotRef};
use crate::invoke;
use crate::machine::Machine;
use crate::observer::TestObserver;
use crate::spec::RIGHT_READ;
use crate::store::StaticStore;
use crate::syscall::SyscallEnv;
use crate::test_lock::STATS_LOCK;
use crate::vm::{ArchVmOps, FlushRequest, ObjError, PhysMem};

// ---------------------------------------------------------------------------------------------
// Arch host: RAM phẳng (PA = chỉ số byte), PTE đi qua RAM, đếm flush
// ---------------------------------------------------------------------------------------------

/// RAM phẳng `0..len` cho host; `flush` **đếm được** (chứng minh hàng flush đã được kéo).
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

/// Hook arch: RAM phẳng + **đếm** số lần hook object-layer cũ được gọi (phải **0**: đường
/// `KT-417j` chạy thẳng trên cây cap/MDB, không qua `SyscallEnv::invoke`).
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
        _op: invoke::InvokeOp,
        _vm: &mut <StaticStore as crate::store::KernelStore>::Vm,
    ) -> Result<invoke::InvokeOutcome, u64> {
        self.invokes += 1;
        Err(u64::from(KError::NotSupported.id()))
    }
    fn arch_vm(&mut self) -> Option<&mut dyn ArchVmOps> {
        Some(&mut self.ram)
    }
}

// ---------------------------------------------------------------------------------------------
// Cảnh
// ---------------------------------------------------------------------------------------------

/// Arena 1 MiB ở 8 MiB (trong RAM 16 MiB), cửa sổ PA nhãn 4 MiB (căn 2 MiB).
const ARENA: u64 = 0x0080_0000;
const ARENA_BYTES: u32 = 1 << 20;
const PA0: u64 = 0x0040_0000;
/// Root PageTable **boot** (4 KiB, căn trang) — trong RAM 16 MiB.
const BOOT_ROOT_PA: u64 = 0x0060_0000;
/// Frame **boot** (4 KiB, căn trang) — trong RAM 16 MiB, **không** chồng root.
const BOOT_FRAME_PA: u64 = 0x0061_0000;
const VA: u64 = 0x4000_0000;
const RW_USER: u64 = invoke::MAP_READ | invoke::MAP_WRITE | invoke::MAP_USER;

/// Ô của cảnh: 0 CNode tự, 1 TCB, 4 `PageTable`, 5 `VSpace` boot, 6 `Frame` boot,
/// 7 bản sao `PageTable` **chỉ đọc**, 8 `Frame` chỉ đọc, 10 Untyped VM, 11 Untyped core.
const SLOT_CNODE: usize = 0;
const SLOT_TCB: usize = 1;
const SLOT_PT: usize = 4;
const SLOT_VS: usize = 5;
const SLOT_FR: usize = 6;
const SLOT_PT_RO: usize = 7;
const SLOT_FR_RO: usize = 8;
const SLOT_UNTYPED_VM: usize = 10;
/// Untyped **core** (không phải VM) chỉ để cấp TCB — cùng lý do `kt417j_tests::rig`: `Machine::retype`
/// đường core cấp byte từ `Region` của nó, không tiến bộ đếm của bảng VM.
const SLOT_UNTYPED_CORE: usize = 11;

/// `MessageInfo`: `length` ở bit 28.., `label` ở bit 0..; `caps = 0`.
fn info(label: u32, len: u8) -> u64 {
    u64::from(len) << 28 | u64::from(label)
}

/// Id **sinh từ spec** của loại object (`D2-11`: không chép số tay).
fn type_id(ty: ObjType) -> Option<u64> {
    invoke::type_id(ty)
}

struct Rig {
    m: Machine,
    tcb: ObjId,
    c: ObjId,
}

fn rig() -> Rig {
    let mut m = Machine::<StaticStore, TestObserver>::new();
    let u_cap = m
        .add_vm_untyped(ARENA, ARENA_BYTES, PA0)
        .expect("add_vm_untyped");
    let u_core = m.add_untyped(0x8300_0000, 1 << 16);
    let c = m.add_cnode(16);
    let self_cap = m.root_cap(c);
    m.put_cap(c, SLOT_CNODE, self_cap).expect("self cap");
    m.put_cap(c, SLOT_UNTYPED_VM, u_cap)
        .expect("cap untyped vm");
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
    // `PageTable` **thật** (byte bảng từ arena của Untyped VM) + `VSpace` boot + `Frame` boot.
    let mut env = Env::new();
    let dst = SLOT_PT;
    let out = invoke::dispatch(
        &mut m,
        tcb,
        SlotRef::new(c, SLOT_UNTYPED_VM),
        info(invoke::METHOD_RETYPE, 4),
        &[dst as u64, type_id(ObjType::PageTable).expect("id"), 0, 0],
        &mut env,
    )
    .expect("retype PageTable");
    assert_eq!(out, (0, dst as u64), "Retype trả slot đích");
    // VSpace **retype** (có Untyped để cấp bảng trung gian) — `PageTable.Map` cần cấp bảng mức 1
    // từ arena của Untyped; `add_boot_vspace` **không** có Untyped nên chỉ nhận object đã dựng
    // sẵn (xem ca `vspace_boot_danh_tinh_root_asid_that` ở cuối tệp).
    let out = invoke::dispatch(
        &mut m,
        tcb,
        SlotRef::new(c, SLOT_UNTYPED_VM),
        info(invoke::METHOD_RETYPE, 4),
        &[SLOT_VS as u64, type_id(ObjType::VSpace).expect("id"), 0, 0],
        &mut env,
    )
    .expect("retype VSpace");
    assert_eq!(out, (0, SLOT_VS as u64), "Retype trả slot đích");
    // Frame **boot**: PA thật ngoài mọi Untyped (`KT-417i` `B4`) — thay object "đại diện".
    let fr_cap = m.add_boot_frame(BOOT_FRAME_PA, 12).expect("frame boot");
    m.put_cap(c, SLOT_FR, fr_cap).expect("cap fr");
    // Ca quyền: bảng + Frame bản sao **chỉ đọc**.
    m.mint(
        SlotRef::new(c, SLOT_PT),
        SlotRef::new(c, SLOT_PT_RO),
        RIGHT_READ,
        None,
    )
    .expect("mint pt ro");
    m.mint(
        SlotRef::new(c, SLOT_FR),
        SlotRef::new(c, SLOT_FR_RO),
        RIGHT_READ,
        None,
    )
    .expect("mint fr ro");
    Rig { m, tcb, c }
}

impl Rig {
    /// Gọi invocation trên cap ở `slot` — trả `(a0, a1)` hoặc mã lỗi ABI.
    fn call(
        &mut self,
        env: &mut Env,
        slot: usize,
        label: u32,
        len: u8,
        mrs: [u64; 4],
    ) -> Result<(u64, u64), u64> {
        invoke::dispatch(
            &mut self.m,
            self.tcb,
            SlotRef::new(self.c, slot),
            info(label, len),
            &mrs,
            env,
        )
    }

    /// PA của Frame ở `slot` (một nguồn: `frame_pa` phủ cả Frame boot).
    fn frame_pa(&self, slot: usize) -> u64 {
        let cap = self.m.cap_at(self.c, slot).expect("cap frame");
        self.m.frame_pa(cap).expect("frame_pa")
    }

    /// PA của root VSpace ở `slot`.
    fn vs_root(&self, slot: usize) -> u64 {
        let cap = self.m.cap_at(self.c, slot).expect("cap vs");
        self.m.vspace_root_pa(cap).expect("vspace_root_pa")
    }
}

/// `PageTable.Map`: `MR0` = cap VSpace, `MR1` = `va`, `MR2` = cap Frame, `MR3` = cờ; thành công
/// cài leaf **thật** vào VSpace và trả `a1 = 0`.
#[test]
fn pt_map_cai_leaf_that_vao_vspace() {
    // Ca này chạm bộ đếm **toàn cục** `invoke::stats()` — phải nối tiếp bằng khoá dùng chung
    // `KT-408` (`test_lock.rs`), nếu không T2 có thể đỏ do hai ca chạy song song.
    let _stats_guard = STATS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut r = rig();
    let mut env = Env::new();
    let before = invoke::stats().map;
    assert_eq!(
        r.call(
            &mut env,
            SLOT_PT,
            invoke::METHOD_MAP,
            4,
            [SLOT_VS as u64, VA, SLOT_FR as u64, RW_USER]
        ),
        Ok((0, 0))
    );
    let vs = r.m.cap_at(r.c, SLOT_VS).expect("cap vs");
    let walk = r.m.vm_walk(&env.ram, vs, VA).expect("vm_walk");
    assert!(walk.valid && walk.leaf, "leaf phải valid + là lá");
    assert_eq!(walk.phys, r.frame_pa(SLOT_FR), "leaf phải trỏ PA Frame");
    assert!(env.ram.flushes >= 1, "phải xả TLB sau khi đổi PTE");
    assert_eq!(invoke::stats().map, before + 1, "đếm map VM");
    assert_eq!(env.invokes, 0, "không đi qua hook object layer cũ");
    r.m.check_caps().expect("check_caps");
}

/// `PageTable.Unmap`: `MR0` = cap VSpace, `MR1` = `va`; không có cap Frame thứ ba.
#[test]
fn pt_unmap_go_leaf_va_khong_can_cap_frame() {
    let _stats_guard = STATS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut r = rig();
    let mut env = Env::new();
    r.call(
        &mut env,
        SLOT_PT,
        invoke::METHOD_MAP,
        4,
        [SLOT_VS as u64, VA, SLOT_FR as u64, RW_USER],
    )
    .expect("map trước");
    let before = invoke::stats().unmap;
    assert_eq!(
        r.call(
            &mut env,
            SLOT_PT,
            invoke::METHOD_UNMAP,
            2,
            [SLOT_VS as u64, VA, 0, 0]
        ),
        Ok((0, 0))
    );
    let vs = r.m.cap_at(r.c, SLOT_VS).expect("cap vs");
    assert!(!r.m.vm_walk(&env.ram, vs, VA).expect("vm_walk").valid);
    assert_eq!(invoke::stats().unmap, before + 1);
    assert_eq!(env.invokes, 0);
}

/// Ca quyền: cap `PageTable` **chỉ đọc** (slot 7) ⇒ `InsufficientRights` 3, PTE **không** đổi;
/// cap `Frame` chỉ đọc (slot 8) ở `MR2` cũng ⇒ 3 (map sửa PTE nên cần `WRITE`).
#[test]
fn pt_map_unmap_thieu_quyen_ghi() {
    let _stats_guard = STATS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut r = rig();
    let mut env = Env::new();
    let flags = invoke::MAP_READ;
    assert_eq!(
        r.call(
            &mut env,
            SLOT_PT_RO,
            invoke::METHOD_MAP,
            4,
            [SLOT_VS as u64, VA, SLOT_FR as u64, flags]
        ),
        Err(u64::from(KError::InsufficientRights.id()))
    );
    assert_eq!(
        r.call(
            &mut env,
            SLOT_PT,
            invoke::METHOD_MAP,
            4,
            [SLOT_VS as u64, VA, SLOT_FR_RO as u64, flags]
        ),
        Err(u64::from(KError::InsufficientRights.id()))
    );
    assert_eq!(
        r.call(
            &mut env,
            SLOT_PT_RO,
            invoke::METHOD_UNMAP,
            2,
            [SLOT_VS as u64, VA, 0, 0]
        ),
        Err(u64::from(KError::InsufficientRights.id()))
    );
    // Không có PTE nào bị ghi và không có ngữ nghĩa nào bị đoán.
    let vs = r.m.cap_at(r.c, SLOT_VS).expect("cap vs");
    assert!(!r.m.vm_walk(&env.ram, vs, VA).expect("vm_walk").valid);
    assert_eq!(env.invokes, 0, "không được gọi hook khi core đã từ chối");
}

/// Ca loại cap: `MR0` phải là `VSpace`, `MR2` phải là `Frame` ⇒ `WrongObjectType` 2.
#[test]
fn pt_map_sai_loai_cap_phu() {
    let _stats_guard = STATS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut r = rig();
    let mut env = Env::new();
    let flags = invoke::MAP_READ;
    // MR0 = Frame thay VSpace.
    assert_eq!(
        r.call(
            &mut env,
            SLOT_PT,
            invoke::METHOD_MAP,
            4,
            [SLOT_FR as u64, VA, SLOT_FR as u64, flags]
        ),
        Err(u64::from(KError::WrongObjectType.id()))
    );
    // MR2 = VSpace thay Frame.
    assert_eq!(
        r.call(
            &mut env,
            SLOT_PT,
            invoke::METHOD_MAP,
            4,
            [SLOT_VS as u64, VA, SLOT_VS as u64, flags]
        ),
        Err(u64::from(KError::WrongObjectType.id()))
    );
    assert_eq!(
        r.call(
            &mut env,
            SLOT_PT,
            invoke::METHOD_UNMAP,
            2,
            [SLOT_FR as u64, VA, 0, 0]
        ),
        Err(u64::from(KError::WrongObjectType.id()))
    );
    assert_eq!(env.invokes, 0);
}

/// Cờ sai **theo luật của core** (bit lạ / 0 / `W` mà không `R`) ⇒ `InvalidArgument` 5.
///
/// **`KT-417l`** — `W|X` cùng lúc **nay là lỗi của core** (`WxViolation` 13): động cơ VM sở hữu
/// PTE nên tự áp D2-67 (bản cũ chuyển nguyên bit xuống object layer vì core **không** chạm PTE).
/// Không nới: ca này khẳng định **thêm** một mã, và nó mạnh hơn bản cũ.
#[test]
fn pt_map_co_sai() {
    let _stats_guard = STATS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut r = rig();
    let mut env = Env::new();
    for bad in [0u64, invoke::MAP_READ | (1 << 5), invoke::MAP_WRITE] {
        assert_eq!(
            r.call(
                &mut env,
                SLOT_PT,
                invoke::METHOD_MAP,
                4,
                [SLOT_VS as u64, VA, SLOT_FR as u64, bad]
            ),
            Err(u64::from(KError::InvalidArgument.id())),
            "cờ {bad:#x} phải là InvalidArgument 5"
        );
    }
    // Cờ hợp lệ **về cú pháp** map được thật.
    assert_eq!(
        r.call(
            &mut env,
            SLOT_PT,
            invoke::METHOD_MAP,
            4,
            [SLOT_VS as u64, VA, SLOT_FR as u64, RW_USER]
        ),
        Ok((0, 0))
    );
    // W|X — D2-67 do **core** áp (xem tài liệu đầu tệp).
    let wx = invoke::MAP_READ | invoke::MAP_WRITE | invoke::MAP_EXEC;
    assert_eq!(
        r.call(
            &mut env,
            SLOT_PT,
            invoke::METHOD_MAP,
            4,
            [SLOT_VS as u64, VA + 0x1000, SLOT_FR as u64, wx]
        ),
        Err(u64::from(KError::WxViolation.id()))
    );
    assert_eq!(env.invokes, 0);
}

/// Lỗi của **động cơ** đi **nguyên mã**: map trùng VA ⇒ `AlreadyMapped` 10; unmap VA chưa map ⇒
/// `NotMapped` 11 — không nuốt, không đổi mã (cùng bất biến của bản `KT-417d`, nguồn lỗi nay là
/// engine trên một cây thay vì hook object layer).
#[test]
fn pt_map_loi_tu_dong_co_di_nguyen_ma() {
    let _stats_guard = STATS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut r = rig();
    let mut env = Env::new();
    r.call(
        &mut env,
        SLOT_PT,
        invoke::METHOD_MAP,
        4,
        [SLOT_VS as u64, VA, SLOT_FR as u64, RW_USER],
    )
    .expect("map lần đầu");
    assert_eq!(
        r.call(
            &mut env,
            SLOT_PT,
            invoke::METHOD_MAP,
            4,
            [SLOT_VS as u64, VA, SLOT_FR as u64, RW_USER]
        ),
        Err(u64::from(KError::AlreadyMapped.id())),
        "VA đã map ⇒ AlreadyMapped 10"
    );
    assert_eq!(
        r.call(
            &mut env,
            SLOT_PT,
            invoke::METHOD_UNMAP,
            2,
            [SLOT_VS as u64, VA + 0x2000, 0, 0]
        ),
        Err(u64::from(KError::NotMapped.id())),
        "VA chưa map ⇒ NotMapped 11"
    );
    assert_eq!(env.invokes, 0);
    r.m.check_caps().expect("check_caps");
}

/// Method khác của `PageTable` vẫn ngoài danh sách trắng ⇒ `NotSupported` 18, không đổi PTE.
#[test]
fn page_table_method_khac_ngoai_danh_sach_trang() {
    let mut r = rig();
    let mut env = Env::new();
    for label in [2u32, 3] {
        assert_eq!(
            r.call(&mut env, SLOT_PT, label, 2, [SLOT_VS as u64, VA, 0, 0]),
            Err(u64::from(KError::NotSupported.id()))
        );
    }
    assert_eq!(env.invokes, 0);
    let vs = r.m.cap_at(r.c, SLOT_VS).expect("cap vs");
    assert!(!r.m.vm_walk(&env.ram, vs, VA).expect("vm_walk").valid);
    // Root PageTable của VSpace (retype) nằm trong **arena** của Untyped VM và căn 4 KiB —
    // một nguồn danh tính (`vspace_root_pa`), không bảng thứ hai.
    let root = r.vs_root(SLOT_VS);
    assert_eq!(root % 4096, 0, "root PageTable phải căn 4 KiB");
    assert!(
        (ARENA..ARENA + u64::from(ARENA_BYTES)).contains(&root),
        "root phải nằm trong arena của Untyped VM (đo {root:#x})"
    );
}

/// Danh sách trắng: hai cặp mới **đã cài**, nhưng chỉ đúng (ty, method) — không mở `VSpace.Map`.
#[test]
fn danh_sach_trang_co_hai_cap_pagetable() {
    assert!(invoke::is_whitelisted(
        ObjType::PageTable,
        invoke::METHOD_MAP
    ));
    assert!(invoke::is_whitelisted(
        ObjType::PageTable,
        invoke::METHOD_UNMAP
    ));
    assert!(!invoke::is_whitelisted(ObjType::PageTable, 2));
    assert!(!invoke::is_whitelisted(ObjType::VSpace, invoke::METHOD_MAP));
    assert!(!invoke::is_whitelisted(ObjType::VSpace, 1));
    // Số method lấy từ `spec/abi.toml` (không chép tay — D2-11).
    assert_eq!(invoke::METHOD_MAP, 0);
    assert_eq!(invoke::METHOD_UNMAP, 1);
    assert_eq!(invoke::type_id(ObjType::PageTable), Some(10));
}

/// **`KT-417l`** — `add_boot_vspace` dựng VSpace có root PageTable **thật** (thay object "đại
/// diện" của engine thứ hai, đã xoá): root PA + ASID đọc lại **đúng** giá trị arch đã dựng, và
/// `check_objmem` xanh trên một cảnh **chỉ VM** (0 TCB, 0 Untyped core).
#[test]
fn vspace_boot_danh_tinh_root_asid_that() {
    let mut m = Machine::<StaticStore, TestObserver>::new();
    m.add_vm_untyped(ARENA, ARENA_BYTES, PA0)
        .expect("add_vm_untyped");
    let vs = m.add_boot_vspace(BOOT_ROOT_PA, 9).expect("add_boot_vspace");
    assert_eq!(
        m.vspace_root_pa(vs).expect("root"),
        BOOT_ROOT_PA,
        "root PA của VSpace boot = root thật đã dựng"
    );
    assert_eq!(m.vspace_asid(vs).expect("asid"), 9);
    // **Cùng** giá trị qua helper `ObjId` (đường `resolve_vspace` của `KT-417k`).
    let obj = m.cap_info(vs).expect("cap_info").obj;
    assert_eq!(
        m.vspace_root_and_asid_by_obj(obj).expect("by_obj"),
        (BOOT_ROOT_PA, 9)
    );
    m.check_objmem().expect("check_objmem");
    // ASID trùng ⇒ `Busy`: không có hai VSpace cùng ASID (bất biến của `check_objmem`).
    assert_eq!(
        m.add_boot_vspace(BOOT_ROOT_PA + 0x1000, 9)
            .expect_err("asid trùng"),
        KError::Busy
    );
}

// ---------------------------------------------------------------------------------------------
// **F1 (review W8a)** — lỗi **nội bộ** không được rò ra ABI dưới mã **5**
// ---------------------------------------------------------------------------------------------

/// `v2/kernel/vifast-plat-riscv64/src/user/mem.rs` quyết định mã trả U-mode bằng
/// `error.abi_code().map(u64::from).unwrap_or(u64::from(KError::InvalidArgument.id()))`.
/// `ObjError::NoSlots`/`Corrupt` là lỗi **nội bộ** nên `abi_code()` trả `None` ⇒ U-mode nhận **5**
/// (`InvalidArgument`, "tham số sai") trong khi lỗi thật là **hết tài nguyên** (hết slot
/// mapping/flush) hoặc **dữ liệu PTE hỏng** — và `InvalidArgument` lại **nằm trong** `errors` của
/// `PageTable.Map` nên máy kiểm ABI coi là hợp lệ (F3).
///
/// Bất biến: qua cầu invoke, `NoSlots ⇒ NotEnoughMemory` (9), `Corrupt ⇒ NotSupported` (18).
#[test]
fn loi_noi_bo_qua_cau_invoke_khong_phai_ma_5() {
    let qua_cau = |e: ObjError| u64::from(e.to_abi_code_for_invoke());
    assert_eq!(
        qua_cau(ObjError::NoSlots),
        u64::from(KError::NotEnoughMemory.id()),
        "NoSlots (hết slot bảng tĩnh) ⇒ NotEnoughMemory 9, không phải InvalidArgument 5"
    );
    assert_eq!(
        qua_cau(ObjError::Corrupt),
        u64::from(KError::NotSupported.id()),
        "Corrupt (PTE/arena hỏng) ⇒ NotSupported 18, không phải InvalidArgument 5"
    );
}

/// Toàn bộ **16** biến thể `ObjError` — khai đủ để ca dưới không bỏ sót biến thể mới (thêm biến
/// thể vào enum mà quên khai ở đây thì phép đếm `16` vẫn xanh, nên `to_abi_code_for_invoke` phải
/// là `match` đủ — trình biên dịch bắt).
const ALL_OBJ_ERRORS: [ObjError; 16] = [
    ObjError::InvalidCapability,
    ObjError::WrongObjectType,
    ObjError::InsufficientRights,
    ObjError::InvalidArgument,
    ObjError::NotEnoughMemory,
    ObjError::Alignment,
    ObjError::AlreadyMapped,
    ObjError::NotMapped,
    ObjError::HasChildren,
    ObjError::WxViolation,
    ObjError::RangeError,
    ObjError::NoSlots,
    ObjError::Corrupt,
    ObjError::NotSupported,
    ObjError::MissingPageTable,
    ObjError::Busy,
];

/// Bất biến F1 ở mức **toàn tập**: mọi biến thể có mã ABI giữ nguyên mã khi qua cầu; hai lỗi nội
/// bộ đi theo ánh xạ tường minh; **mã 5 chỉ** đến từ [`ObjError::InvalidArgument`].
#[test]
fn ma_qua_cau_toan_tap_chi_invalidargument_ra_5() {
    for e in ALL_OBJ_ERRORS {
        let code = e.to_abi_code_for_invoke();
        assert!(
            (1..=19).contains(&code),
            "{} ⇒ mã {code} ngoài 1..19",
            e.code_name()
        );
        match e.abi_code() {
            Some(want) => assert_eq!(code, want, "{} phải giữ nguyên mã ABI", e.code_name()),
            None => assert_ne!(code, 5, "{} không được rò ra mã 5 (nội bộ)", e.code_name()),
        }
        if code == 5 {
            assert_eq!(
                e,
                ObjError::InvalidArgument,
                "chỉ InvalidArgument được trả 5"
            );
        }
    }
    assert_eq!(ObjError::NoSlots.to_abi_code_for_invoke(), 9);
    assert_eq!(ObjError::Corrupt.to_abi_code_for_invoke(), 18);
}
