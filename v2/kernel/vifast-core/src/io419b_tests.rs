// SPDX-License-Identifier: Apache-2.0 OR MIT
//! **`KT-419b`** (`D2-274` mục 1) — test host **đầy đủ** cho `IOSpace` + `Frame.{MapIo,UnmapIo}`
//! + `IOSpace.{Attach,Flush}` (bảng IOVA 816 B trong `Machine`) và 6 móc teardown.
//!
//! Vì sao test host: ngữ nghĩa core (1:1 BDF, `domain = slot_idx`, `AlreadyMapped`/`NotMapped`,
//! fail-closed `NotSupported 18`, teardown không double-free) không phụ thuộc phần cứng IOMMU —
//! chứng minh được trước khi có `KT-419d` (driver `virtio-iommu` + ảnh `ktest-iommu`). Phần cứng
//! đi qua hook [`IommuOps`] nên test dùng `FakeIommu` (ghi mọi lượt gọi) và `NoopIommu` (`None`).
//!
//! # Mã lỗi phủ
//!
//! `1` (`unmap` sai chủ), `2` (cap phụ sai loại), `3` (thiếu `RIGHT_WRITE`), `5` (arity/BDF/flags),
//! `6` (`Alignment` IOVA), `9` (`NotEnoughMemory`: hết slot space/dòng mapping), `10`
//! (`AlreadyMapped` chồng IOVA), `13` (`NotMapped`), `14` (`Busy`: chưa `Attach`/`Attach` lần hai/
//! BDF trùng), `18` (không có IOMMU — fail-closed **0 thay đổi**). `Attach` trả `domain` **tất
//! định** (`= slot_idx`).
#![cfg(test)]

extern crate std;

use crate::core_io::IommuOps;
use crate::error::{KError, ObjId, ObjType, SlotRef};
use crate::invoke;
use crate::machine::Machine;
use crate::observer::TestObserver;
use crate::spec::RIGHT_READ;
use crate::store::StaticStore;
use crate::syscall::SyscallEnv;
use crate::vm::{ArchVmOps, FlushRequest, PhysMem};

// ---------------------------------------------------------------------------------------------
// RAM phẳng + hook IOMMU giả
// ---------------------------------------------------------------------------------------------

/// RAM phẳng 16 MiB — đủ để `retype_vm` cấp Frame/bảng (test này không map PTE).
///
/// **`KT-419g` F2** — kèm **thiết bị IOMMU giả** dùng chung (`dev`) để teardown đi qua
/// `ArchVmOps::iommu()` ghi được `unmap`/`detach` **cùng** một bảng PTE với đường syscall
/// (`FakeEnv`): nhờ đó ca "revoke ⇒ 0 PTE còn + detach" và "domain cấp lại không thừa hưởng
/// mapping" kiểm được thật.
struct Ram {
    bytes: std::vec::Vec<u8>,
    flushes: u32,
    dev: Dev,
}

impl Ram {
    fn new() -> Self {
        Self {
            bytes: std::vec![0u8; 16 * 1024 * 1024],
            flushes: 0,
            dev: new_dev(),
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

    /// **`KT-419g` F2** — teardown lấy hook IOMMU qua `arch` (không có `env`): trả **chính**
    /// `Ram` (thiết bị giả dùng chung với `FakeEnv`), đúng kênh `ArchVmOps::iommu` mà
    /// `plat-riscv64` cài bằng `crate::iommu::backend()`.
    fn iommu(&mut self) -> Option<&mut dyn IommuOps> {
        Some(self as &mut dyn IommuOps)
    }
}

/// **`KT-419g` F2** — thiết bị giả trên đường teardown (`revoke_*` chỉ có `arch`).
impl IommuOps for Ram {
    fn map(
        &mut self,
        domain: u32,
        iova: u64,
        pa: u64,
        size_bits: u8,
        flags: u8,
    ) -> Result<(), u64> {
        dev_map(&self.dev, domain, iova, pa, size_bits, flags)
    }

    fn unmap(&mut self, domain: u32, iova: u64, size_bits: u8) -> Result<(), u64> {
        dev_unmap(&self.dev, domain, iova, size_bits)
    }

    fn attach(&mut self, domain: u32, bdf: u16) -> Result<(), u64> {
        dev_attach(&self.dev, domain, bdf)
    }

    fn detach(&mut self, domain: u32, bdf: u16) -> Result<(), u64> {
        dev_detach(&self.dev, domain, bdf)
    }

    fn flush(&mut self, domain: u32, iova: u64, len: u64) -> Result<(), u64> {
        dev_flush(&self.dev, domain, iova, len)
    }
}

/// Loại lượt hook đã gọi.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HookKind {
    /// `IommuOps::attach`.
    Attach,
    /// `IommuOps::detach`.
    Detach,
    /// `IommuOps::map`.
    Map,
    /// `IommuOps::unmap`.
    Unmap,
    /// `IommuOps::flush`.
    Flush,
}

/// Một lượt hook nền tảng mà core yêu cầu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct HookOp {
    kind: HookKind,
    domain: u32,
    iova: u64,
    /// `map`: PA; `flush`: `len`; `unmap`/`attach`/`detach`: 0.
    arg: u64,
    /// `map`/`unmap`: `size_bits` (**F1** — `unmap` phải mang đúng cỡ của `Frame`).
    size_bits: u8,
    /// `map`: cờ quyền thô.
    flags: u8,
    /// `attach`/`detach`: BDF nén (0 với loại khác).
    bdf: u16,
}

/// Trạng thái **thiết bị IOMMU giả** dùng chung cho đường syscall (`FakeEnv`) và đường teardown
/// (`Ram` qua `ArchVmOps::iommu`) — **`KT-419g` F2**.
///
/// `ptes` mô phỏng bảng PTE của address space: mỗi dòng `(domain, iova, size_bits)` **đang sống**
/// trên thiết bị; `attach`/`detach` theo dõi endpoint. `fail` ⇔ lượt kế tiếp của loại đó trả
/// `Err(code)` **trước khi** áp dụng (ca fail-closed: bảng core phải giữ nguyên).
struct DevState {
    ops: std::vec::Vec<HookOp>,
    ptes: std::vec::Vec<(u32, u64, u8)>,
    attached: [bool; crate::core_io::MAX_IO_SPACES],
    fail: Option<(HookKind, u64)>,
}

impl DevState {
    fn record(&mut self, op: HookOp) -> Result<(), u64> {
        self.ops.push(op);
        match self.fail {
            Some((kind, code)) if kind == op.kind => {
                self.fail = None;
                Err(code)
            }
            _ => Ok(()),
        }
    }
}

/// Thiết bị giả chia sẻ giữa `Ram` và `FakeEnv` (một `Machine`/một test).
type Dev = std::rc::Rc<std::cell::RefCell<DevState>>;

fn new_dev() -> Dev {
    std::rc::Rc::new(std::cell::RefCell::new(DevState {
        ops: std::vec::Vec::new(),
        ptes: std::vec::Vec::new(),
        attached: [false; crate::core_io::MAX_IO_SPACES],
        fail: None,
    }))
}

fn dev_map(
    dev: &Dev,
    domain: u32,
    iova: u64,
    pa: u64,
    size_bits: u8,
    flags: u8,
) -> Result<(), u64> {
    let mut d = dev.borrow_mut();
    let out = d.record(HookOp {
        kind: HookKind::Map,
        domain,
        iova,
        arg: pa,
        size_bits,
        flags,
        bdf: 0,
    });
    if out.is_ok() {
        d.ptes.push((domain, iova, size_bits));
    }
    out
}

fn dev_unmap(dev: &Dev, domain: u32, iova: u64, size_bits: u8) -> Result<(), u64> {
    let mut d = dev.borrow_mut();
    let out = d.record(HookOp {
        kind: HookKind::Unmap,
        domain,
        iova,
        arg: 0,
        size_bits,
        flags: 0,
        bdf: 0,
    });
    if out.is_ok() {
        d.ptes
            .retain(|e| !(e.0 == domain && e.1 == iova && e.2 == size_bits));
    }
    out
}

fn dev_attach(dev: &Dev, domain: u32, bdf: u16) -> Result<(), u64> {
    let mut d = dev.borrow_mut();
    let out = d.record(HookOp {
        kind: HookKind::Attach,
        domain,
        iova: 0,
        arg: 0,
        size_bits: 0,
        flags: 0,
        bdf,
    });
    if out.is_ok() {
        if let Some(slot) = d.attached.get_mut(usize::try_from(domain).unwrap_or(0)) {
            *slot = true;
        }
    }
    out
}

fn dev_detach(dev: &Dev, domain: u32, bdf: u16) -> Result<(), u64> {
    let mut d = dev.borrow_mut();
    let out = d.record(HookOp {
        kind: HookKind::Detach,
        domain,
        iova: 0,
        arg: 0,
        size_bits: 0,
        flags: 0,
        bdf,
    });
    if out.is_ok() {
        if let Some(slot) = d.attached.get_mut(usize::try_from(domain).unwrap_or(0)) {
            *slot = false;
        }
        // DETACH gỡ **toàn bộ** PTE của domain khỏi address space: cấp lại cùng domain cho
        // `IOSpace` khác không được thừa hưởng mapping của chủ trước (cross-owner DMA).
        d.ptes.retain(|e| e.0 != domain);
    }
    out
}

fn dev_flush(dev: &Dev, domain: u32, iova: u64, len: u64) -> Result<(), u64> {
    let mut d = dev.borrow_mut();
    d.record(HookOp {
        kind: HookKind::Flush,
        domain,
        iova,
        arg: len,
        size_bits: 0,
        flags: 0,
        bdf: 0,
    })
}

/// Hook IOMMU giả trên **đường syscall** — ghi vào thiết bị `dev` (chia sẻ với `Ram`);
/// `no_iommu` ⇔ `SyscallEnv::iommu()` trả `None` (ca fail-closed).
struct FakeEnv {
    dev: Dev,
    no_iommu: bool,
}

impl FakeEnv {
    fn new() -> Self {
        Self {
            dev: new_dev(),
            no_iommu: false,
        }
    }

    /// `FakeEnv` dùng **cùng** thiết bị giả với `Ram` (ca F2: map qua syscall, revoke qua teardown).
    fn with_dev(dev: &Dev) -> Self {
        Self {
            dev: std::rc::Rc::clone(dev),
            no_iommu: false,
        }
    }

    fn noop() -> Self {
        let mut e = Self::new();
        e.no_iommu = true;
        e
    }

    /// Đặt lỗi cho lượt **kế tiếp** của `kind` (trả `Err(code)` trước khi áp dụng).
    fn fail(&mut self, kind: HookKind, code: u64) {
        self.dev.borrow_mut().fail = Some((kind, code));
    }

    fn count(&self) -> usize {
        self.dev.borrow().ops.len()
    }

    /// Số lượt đã gọi của **một** loại hook.
    fn count_of(&self, kind: HookKind) -> usize {
        self.dev
            .borrow()
            .ops
            .iter()
            .filter(|o| o.kind == kind)
            .count()
    }

    /// Lượt **thứ `nth`** (0-based) của một loại hook.
    fn op(&self, kind: HookKind, nth: usize) -> HookOp {
        self.dev
            .borrow()
            .ops
            .iter()
            .filter(|o| o.kind == kind)
            .nth(nth)
            .copied()
            .expect("lượt hook của loại đã hỏi")
    }

    fn last(&self) -> HookOp {
        *self.dev.borrow().ops.last().expect("lượt hook cuối")
    }
}

impl IommuOps for FakeEnv {
    fn map(
        &mut self,
        domain: u32,
        iova: u64,
        pa: u64,
        size_bits: u8,
        flags: u8,
    ) -> Result<(), u64> {
        dev_map(&self.dev, domain, iova, pa, size_bits, flags)
    }

    fn unmap(&mut self, domain: u32, iova: u64, size_bits: u8) -> Result<(), u64> {
        dev_unmap(&self.dev, domain, iova, size_bits)
    }

    fn attach(&mut self, domain: u32, bdf: u16) -> Result<(), u64> {
        dev_attach(&self.dev, domain, bdf)
    }

    fn detach(&mut self, domain: u32, bdf: u16) -> Result<(), u64> {
        dev_detach(&self.dev, domain, bdf)
    }

    fn flush(&mut self, domain: u32, iova: u64, len: u64) -> Result<(), u64> {
        dev_flush(&self.dev, domain, iova, len)
    }
}

impl SyscallEnv for FakeEnv {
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
    fn iommu(&mut self) -> Option<&mut dyn IommuOps> {
        if self.no_iommu {
            None
        } else {
            Some(self)
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Rig
// ---------------------------------------------------------------------------------------------

const ARENA: u64 = 0x8400_0000;
const ARENA_BYTES: u32 = 1 << 20;
const PA0: u64 = 0x8200_0000;
const SLOT_SELF: usize = 0;
const SLOT_TCB: usize = 1;
const SLOT_UNTYPED: usize = 10;
const SLOT_FRAME0: usize = 11;
const SLOT_FRAME1: usize = 12;
const SLOT_SPACE0: usize = 2;
/// Năm `IOSpace` liên tiếp (ca "hết 4 slot").
const SLOT_SPACES: [usize; 5] = [2, 3, 4, 5, 6];

struct Rig {
    m: Machine<StaticStore, TestObserver>,
    ram: Ram,
    /// Thiết bị IOMMU giả dùng chung với `ram` (**`KT-419g` F2**).
    dev: Dev,
    c: ObjId,
    tcb: ObjId,
    space0: ObjId,
    frame0: ObjId,
    frame1: ObjId,
    frame0_cap: u32,
}

fn rig() -> Rig {
    let mut m = Machine::<StaticStore, TestObserver>::new();
    let mut ram = Ram::new();
    let u = m
        .add_vm_untyped(ARENA, ARENA_BYTES, PA0)
        .expect("add_vm_untyped");
    let c = m.add_cnode(64);
    let self_cap = m.root_cap(c);
    m.put_cap(c, SLOT_SELF, self_cap).expect("self cap");
    let u_cap = m.root_cap(u);
    m.put_cap(c, SLOT_UNTYPED, u_cap).expect("cap untyped");
    let frame0_cap = m
        .retype_vm(&mut ram, SlotRef::new(c, SLOT_UNTYPED), ObjType::Frame, 12)
        .expect("frame0");
    m.put_cap(c, SLOT_FRAME0, frame0_cap).expect("cap frame0");
    let frame1_cap = m
        .retype_vm(&mut ram, SlotRef::new(c, SLOT_UNTYPED), ObjType::Frame, 12)
        .expect("frame1");
    m.put_cap(c, SLOT_FRAME1, frame1_cap).expect("cap frame1");
    let mut space0 = 0;
    for (i, slot) in SLOT_SPACES.iter().enumerate() {
        let cap = m
            .retype_vm(&mut ram, SlotRef::new(c, SLOT_UNTYPED), ObjType::IOSpace, 0)
            .unwrap_or_else(|e| panic!("IOSpace {i}: {e:?}"));
        m.put_cap(c, *slot, cap).expect("cap iospace");
        if i == 0 {
            space0 = m.cap_obj(cap).expect("obj space0");
        }
    }
    let tcb_cap = m
        .retype(SlotRef::new(c, SLOT_UNTYPED), ObjType::Tcb, 0, 0)
        .expect("retype tcb");
    m.put_cap(c, SLOT_TCB, tcb_cap).expect("cap tcb");
    m.tcb_configure(SlotRef::new(c, SLOT_TCB), Some(SlotRef::new(c, SLOT_SELF)))
        .expect("cspace = c");
    let tcb = m.cap_obj(tcb_cap).expect("obj tcb");
    let frame0 = m.cap_obj(frame0_cap).expect("obj frame0");
    let frame1 = m.cap_obj(frame1_cap).expect("obj frame1");
    let dev = std::rc::Rc::clone(&ram.dev);
    Rig {
        m,
        ram,
        dev,
        c,
        tcb,
        space0,
        frame0,
        frame1,
        frame0_cap,
    }
}

impl Rig {
    /// Một invocation trên cap được gọi ở `slot`.
    fn call(
        &mut self,
        slot: usize,
        label: u32,
        len: u8,
        mrs: [u64; 4],
        env: &mut FakeEnv,
    ) -> Result<(u64, u64), u64> {
        invoke::dispatch(
            &mut self.m,
            self.tcb,
            SlotRef::new(self.c, slot),
            u64::from(len) << 28 | u64::from(label),
            &mrs,
            env,
        )
    }

    /// `IOSpace.Attach(space_slot, bdf)`.
    fn attach(
        &mut self,
        space_slot: usize,
        bdf: u64,
        env: &mut FakeEnv,
    ) -> Result<(u64, u64), u64> {
        self.call(space_slot, 1, 1, [bdf, 0, 0, 0], env)
    }

    /// `Frame.MapIo(frame_slot, space_slot, iova, flags)`.
    fn map(
        &mut self,
        frame_slot: usize,
        space_slot: usize,
        iova: u64,
        flags: u64,
        env: &mut FakeEnv,
    ) -> Result<(u64, u64), u64> {
        self.call(frame_slot, 3, 3, [space_slot as u64, iova, flags, 0], env)
    }

    /// `Frame.UnmapIo(frame_slot, space_slot, iova)`.
    fn unmap(
        &mut self,
        frame_slot: usize,
        space_slot: usize,
        iova: u64,
        env: &mut FakeEnv,
    ) -> Result<(u64, u64), u64> {
        self.call(frame_slot, 4, 2, [space_slot as u64, iova, 0, 0], env)
    }

    /// `IOSpace.Flush(space_slot, iova?, len?)` với arity thô.
    fn flush_raw(
        &mut self,
        space_slot: usize,
        len: u8,
        iova: u64,
        length: u64,
        env: &mut FakeEnv,
    ) -> Result<(u64, u64), u64> {
        self.call(space_slot, 0, len, [iova, length, 0, 0], env)
    }

    /// `FakeEnv` dùng **cùng** thiết bị giả với `r.ram` — ca F2: map qua đường syscall rồi revoke
    /// qua teardown (`ArchVmOps::iommu`) phải thấy **một** bảng PTE.
    fn env(&self) -> FakeEnv {
        FakeEnv::with_dev(&self.dev)
    }

    /// Dựng cảnh `space0` đã `Attach` BDF `0x0008`.
    fn attached(&mut self, env: &mut FakeEnv) {
        let (e, domain) = self.attach(SLOT_SPACE0, 0x0008, env).expect("attach");
        assert_eq!(e, 0);
        assert_eq!(domain, 0, "domain = slot_idx đầu tiên");
    }
}

const FLAGS_RW: u64 = 0x3; // MAP_READ | MAP_WRITE

fn err(code: KError) -> u64 {
    u64::from(code.id())
}

// ---------------------------------------------------------------------------------------------
// 1. Dấu chân + hình bảng
// ---------------------------------------------------------------------------------------------

/// **`D2-274`** — `IoTable` **816 B** (12 × 4 + 24 × 32), `IoSpaceData` 12 B, `IoMapping` 24 B;
/// `Machine` đúng pin **181424 B**, `PARTS = 32`, `scalars = 311`, `padding = 1`.
#[test]
fn io_table_816_byte_va_pin_machine_181424() {
    use crate::{Machine as M, FOOTPRINT_PARTS};
    assert_eq!(core::mem::size_of::<crate::core_io::IoSpaceData>(), 12);
    assert_eq!(core::mem::size_of::<crate::core_io::IoMapping>(), 24);
    assert_eq!(crate::core_io::MAX_IO_SPACES, 4);
    assert_eq!(crate::core_io::MAX_IO_MAPPINGS, 32);
    assert_eq!(
        core::mem::size_of::<crate::core_io::IoTable>(),
        816,
        "IoTable = 12x4 + 24x32 = 816 B (D2-274)"
    );
    assert_eq!(
        core::mem::size_of::<M<StaticStore, TestObserver>>(),
        181_424,
        "Machine = 180112 + 816 + 496 (D2-274)"
    );
    let f = M::<StaticStore, TestObserver>::footprint();
    assert_eq!(FOOTPRINT_PARTS, 32);
    assert_eq!(f.total, 181_424);
    assert_eq!(f.scalars, 311, "không thêm trường vô hướng nào");
    assert_eq!(f.padding, 1, "io đặt ngay sau irqs ⇒ padding giữ 1");
    assert_eq!(f.bytes[FOOTPRINT_PARTS - 1], 816, "dòng io[4]+maps[32]");
    assert_eq!(f.names[FOOTPRINT_PARTS - 1], "io[4]+maps[32]");
    assert_eq!(f.names[FOOTPRINT_PARTS - 4], "vm_untypeds[6]");
    assert!(
        core::mem::size_of::<crate::vm::VmTables<64, 16, 6, 256>>()
            <= crate::store::STATIC_VM_BUDGET,
        "StaticStore::Vm = 7.896 ≤ 12.288 (D2-274)"
    );
}

// ---------------------------------------------------------------------------------------------
// 2. IOSpace.Attach — domain tất định, 1:1 BDF
// ---------------------------------------------------------------------------------------------

/// `Attach` cấp `domain = slot_idx` **tất định** (0..=3) và trả `a1`; BDF nén lưu đúng.
#[test]
fn attach_domain_tat_dinh_va_luu_bdf() {
    let mut r = rig();
    let mut env = FakeEnv::new();
    for (i, slot) in SLOT_SPACES.iter().take(4).enumerate() {
        let bdf = 0x0008 + (i as u64) * 8;
        let (e, domain) = r.attach(*slot, bdf, &mut env).expect("attach");
        assert_eq!(e, 0);
        assert_eq!(domain as usize, i, "domain = slot_idx (0..=3)");
        let cap = r.m.cap_at(r.c, *slot).expect("cap");
        let space = r.m.cap_obj(cap).expect("obj");
        let st = r.m.io_space_state(space).expect("state");
        assert!(st.attached);
        assert_eq!(st.domain as usize, i);
        assert_eq!(u64::from(st.bdf), bdf);
        assert_eq!(st.n_maps, 0);
    }
    // `IOSpace` thứ 5 (chưa attach) — hết 4 slot ⇒ NotEnoughMemory 9, 0 thay đổi.
    let e = r
        .attach(SLOT_SPACES[4], 0x1000, &mut env)
        .expect_err("hết slot");
    assert_eq!(e, err(KError::NotEnoughMemory));
    let cap = r.m.cap_at(r.c, SLOT_SPACES[4]).expect("cap");
    let space = r.m.cap_obj(cap).expect("obj");
    assert_eq!(
        r.m.io_space_state(space).expect("state"),
        crate::core_io::IoSpaceState {
            domain: 0,
            bdf: 0xFFFF,
            n_maps: 0,
            attached: false
        }
    );
    // **`KT-419g` F2** — 4 `Attach` đầu mỗi lượt gọi **một** hook `attach` (endpoint gắn vào
    // domain trước khi core commit); lượt thứ 5 (`NotEnoughMemory`) **không** chạm hook.
    assert_eq!(
        env.count_of(HookKind::Attach),
        4,
        "mỗi Attach thành công một hook"
    );
    let last = env.last();
    assert_eq!(last.kind, HookKind::Attach);
    assert_eq!(last.domain, 3);
    assert_eq!(last.bdf, 0x0020);
}

/// 1:1 **nghiêm ngặt**: `Attach` lần hai trên cùng `IOSpace` ⇒ `Busy 14`; BDF đã thuộc
/// `IOSpace` sống khác ⇒ `Busy 14`; BDF sai (bit cao/`0xFFFF`) ⇒ `InvalidArgument 5`.
#[test]
fn attach_hai_lan_va_bdf_trung_busy() {
    let mut r = rig();
    let mut env = FakeEnv::new();
    let (e, _) = r.attach(SLOT_SPACES[0], 0x0008, &mut env).expect("attach");
    assert_eq!(e, 0);
    // Lần hai trên **cùng** IOSpace.
    let e = r
        .attach(SLOT_SPACES[0], 0x0010, &mut env)
        .expect_err("lần hai");
    assert_eq!(e, err(KError::Busy));
    // BDF đã thuộc space sống khác.
    let e = r
        .attach(SLOT_SPACES[1], 0x0008, &mut env)
        .expect_err("trùng BDF");
    assert_eq!(e, err(KError::Busy));
    // BDF hợp lệ khác ⇒ được.
    let (e, domain) = r
        .attach(SLOT_SPACES[1], 0x0010, &mut env)
        .expect("bdf khác");
    assert_eq!(e, 0);
    assert_eq!(domain, 1);
    // Bit 63..16 khác 0 ⇒ InvalidArgument.
    let e = r
        .attach(SLOT_SPACES[2], 0x1_0000, &mut env)
        .expect_err("bit cao");
    assert_eq!(e, err(KError::InvalidArgument));
    // Sentinel `0xFFFF` = "không có thiết bị" ⇒ InvalidArgument.
    let e = r
        .attach(SLOT_SPACES[2], 0xFFFF, &mut env)
        .expect_err("sentinel");
    assert_eq!(e, err(KError::InvalidArgument));
    // Arity sai ⇒ InvalidArgument.
    let e = r
        .call(SLOT_SPACES[2], 1, 0, [0; 4], &mut env)
        .expect_err("arity 0");
    assert_eq!(e, err(KError::InvalidArgument));
}

// ---------------------------------------------------------------------------------------------
// 3. Frame.MapIo — đường dương
// ---------------------------------------------------------------------------------------------

/// `MapIo` dương: mapping ghi đúng PA/flags/size; hook nhận đúng `(domain, iova, pa, size_bits,
/// flags)`; `n_maps`/`io_maps_of_frame` khớp; `check_ios` + `check_objmem` xanh.
#[test]
fn map_io_duong_ghi_dung_bang_va_goi_hook() {
    let mut r = rig();
    let mut env = FakeEnv::new();
    r.attached(&mut env);
    let iova = 0x4000_0000u64;
    let (e, v) = r
        .map(SLOT_FRAME0, SLOT_SPACE0, iova, FLAGS_RW, &mut env)
        .expect("map");
    assert_eq!((e, v), (0, 0));
    let st = r.m.io_space_state(r.space0).expect("state");
    assert_eq!(st.n_maps, 1);
    let map =
        r.m.io_mapping_state(r.space0, iova)
            .expect("state")
            .expect("phải có mapping");
    assert_eq!(map.frame, r.frame0);
    assert_eq!(map.size_bits, 12);
    assert_eq!(map.flags & 0x1f, FLAGS_RW as u8);
    assert_eq!(r.m.io_maps_of_frame(r.frame0), 1);
    assert_eq!(r.m.io_maps_of_frame(r.frame1), 0);
    // Hook: map đúng PA của Frame (cửa sổ PA nhãn của Untyped).
    let op = env.last();
    assert_eq!(op.kind, HookKind::Map);
    assert_eq!(op.domain, 0);
    assert_eq!(op.iova, iova);
    assert_eq!(op.size_bits, 12);
    assert_eq!(op.flags, FLAGS_RW as u8);
    assert_eq!(op.arg, map.pa);
    assert_eq!(env.count_of(HookKind::Map), 1, "đúng một lượt hook map");
    r.m.check_ios().expect("check_ios");
    r.m.check_objmem().expect("check_objmem");
    assert!(crate::invoke::io_counts().0 >= 1);
}

/// `MapIo` — `AlreadyMapped 10` (chồng dải), `Alignment 6` (IOVA lệch), `InvalidArgument 5`
/// (flags rỗng/W+X), `Busy 14` (IOSpace chưa `Attach`).
#[test]
fn map_io_loi_already_mapped_alignment_flags_busy() {
    let mut r = rig();
    let mut env = FakeEnv::new();
    // Chưa Attach ⇒ Busy 14 (chưa có domain).
    let e = r
        .map(SLOT_FRAME0, SLOT_SPACE0, 0x4000_0000, FLAGS_RW, &mut env)
        .expect_err("chưa attach");
    assert_eq!(e, err(KError::Busy));
    r.attached(&mut env);
    let iova = 0x4000_0000u64;
    r.map(SLOT_FRAME0, SLOT_SPACE0, iova, FLAGS_RW, &mut env)
        .expect("map");
    // Trùng đúng IOVA ⇒ AlreadyMapped.
    let e = r
        .map(SLOT_FRAME0, SLOT_SPACE0, iova, FLAGS_RW, &mut env)
        .expect_err("trùng IOVA");
    assert_eq!(e, err(KError::AlreadyMapped));
    // Chồng dải (cùng IOVA, frame khác) ⇒ AlreadyMapped.
    let e = r
        .map(SLOT_FRAME1, SLOT_SPACE0, iova, FLAGS_RW, &mut env)
        .expect_err("chồng dải");
    assert_eq!(e, err(KError::AlreadyMapped));
    // IOVA lệch căn 4 KiB ⇒ Alignment.
    let e = r
        .map(SLOT_FRAME0, SLOT_SPACE0, iova + 1, FLAGS_RW, &mut env)
        .expect_err("lệch căn");
    assert_eq!(e, err(KError::Alignment));
    // Flags rỗng ⇒ InvalidArgument.
    let e = r
        .map(SLOT_FRAME0, SLOT_SPACE0, iova + 0x1000, 0, &mut env)
        .expect_err("flags rỗng");
    assert_eq!(e, err(KError::InvalidArgument));
    // W+X ⇒ InvalidArgument (IOMMU không có `WxViolation` trong errors).
    let e = r
        .map(SLOT_FRAME0, SLOT_SPACE0, iova + 0x1000, 0x7, &mut env)
        .expect_err("W+X");
    assert_eq!(e, err(KError::InvalidArgument));
    // WRITE mà thiếu READ ⇒ InvalidArgument (cùng luật Frame.Map).
    let e = r
        .map(SLOT_FRAME0, SLOT_SPACE0, iova + 0x1000, 0x2, &mut env)
        .expect_err("W thiếu R");
    assert_eq!(e, err(KError::InvalidArgument));
    assert_eq!(r.m.io_space_state(r.space0).expect("state").n_maps, 1);
}

/// `MapIo` — cap phụ sai loại ⇒ `WrongObjectType 2`; thiếu `RIGHT_WRITE` ⇒ `3`; hết dòng mapping
/// (32) ⇒ `NotEnoughMemory 9`; `UnmapIo` arity sai ⇒ `NotSupported 18`.
#[test]
fn map_io_loi_quyen_va_het_dong_mapping() {
    let mut r = rig();
    let mut env = FakeEnv::new();
    r.attached(&mut env);
    // MR0 là cap Frame (không phải IOSpace) ⇒ WrongObjectType.
    let e = r
        .map(SLOT_FRAME0, SLOT_FRAME1, 0x4000_0000, FLAGS_RW, &mut env)
        .expect_err("sai loại cap phụ");
    assert_eq!(e, err(KError::WrongObjectType));
    // Bỏ RIGHT_WRITE của cap Frame được gọi ⇒ InsufficientRights. `mutate` chỉ **thu hẹp**
    // quyền (không trả lại được) nên phần lấp bảng dùng `frame1` còn đủ quyền.
    r.m.mutate(SlotRef::new(r.c, SLOT_FRAME0), Some(RIGHT_READ), None)
        .expect("mutate quyền");
    let e = r
        .map(SLOT_FRAME0, SLOT_SPACE0, 0x4000_0000, FLAGS_RW, &mut env)
        .expect_err("thiếu quyền");
    assert_eq!(e, err(KError::InsufficientRights));
    // Lấp 32 dòng mapping (`frame1`, 32 IOVA khác nhau) ⇒ dòng 33 NotEnoughMemory 9.
    for i in 0..32u64 {
        r.map(
            SLOT_FRAME1,
            SLOT_SPACE0,
            0x4000_0000 + i * 0x1000,
            FLAGS_RW,
            &mut env,
        )
        .unwrap_or_else(|e| panic!("map {i}: {e}"));
    }
    let e = r
        .map(
            SLOT_FRAME1,
            SLOT_SPACE0,
            0x4000_0000 + 32 * 0x1000,
            FLAGS_RW,
            &mut env,
        )
        .expect_err("hết dòng mapping");
    assert_eq!(e, err(KError::NotEnoughMemory));
    // `UnmapIo` arity 1 ⇒ NotSupported 18 (errors của chữ ký KHÔNG có InvalidArgument).
    let e = r
        .call(SLOT_FRAME1, 4, 1, [SLOT_SPACE0 as u64, 0, 0, 0], &mut env)
        .expect_err("arity 1");
    assert_eq!(e, err(KError::NotSupported));
}

// ---------------------------------------------------------------------------------------------
// 4. Frame.UnmapIo
// ---------------------------------------------------------------------------------------------

/// `UnmapIo` dương: gỡ đúng dòng + gọi hook `unmap(domain, iova)`; `check_ios` xanh.
#[test]
fn unmap_io_duong_va_goi_hook() {
    let mut r = rig();
    let mut env = FakeEnv::new();
    r.attached(&mut env);
    let iova = 0x4000_0000u64;
    r.map(SLOT_FRAME0, SLOT_SPACE0, iova, FLAGS_RW, &mut env)
        .expect("map");
    let (e, v) = r
        .unmap(SLOT_FRAME0, SLOT_SPACE0, iova, &mut env)
        .expect("unmap");
    assert_eq!((e, v), (0, 0));
    assert_eq!(r.m.io_mapping_state(r.space0, iova).expect("state"), None);
    assert_eq!(r.m.io_space_state(r.space0).expect("state").n_maps, 0);
    assert_eq!(r.m.io_maps_of_frame(r.frame0), 0);
    let op = env.last();
    assert_eq!(op.kind, HookKind::Unmap);
    assert_eq!((op.domain, op.iova), (0, iova));
    r.m.check_ios().expect("check_ios");
}

/// `UnmapIo` — `NotMapped 13` (chưa map/lần hai), `Alignment 6` (IOVA lệch), `InvalidCapability 1`
/// (mapping của Frame **khác**).
#[test]
fn unmap_io_loi_not_mapped_alignment_va_sai_chu() {
    let mut r = rig();
    let mut env = FakeEnv::new();
    r.attached(&mut env);
    let iova = 0x4000_0000u64;
    // Chưa map ⇒ NotMapped.
    let e = r
        .unmap(SLOT_FRAME0, SLOT_SPACE0, iova, &mut env)
        .expect_err("chưa map");
    assert_eq!(e, err(KError::NotMapped));
    r.map(SLOT_FRAME0, SLOT_SPACE0, iova, FLAGS_RW, &mut env)
        .expect("map");
    // Lệch căn ⇒ Alignment.
    let e = r
        .unmap(SLOT_FRAME0, SLOT_SPACE0, iova + 1, &mut env)
        .expect_err("lệch căn");
    assert_eq!(e, err(KError::Alignment));
    // Đúng IOVA nhưng Frame **khác** ⇒ InvalidCapability 1 (không gỡ hộ chủ khác).
    let e = r
        .unmap(SLOT_FRAME1, SLOT_SPACE0, iova, &mut env)
        .expect_err("sai chủ");
    assert_eq!(e, err(KError::InvalidCapability));
    assert_eq!(r.m.io_space_state(r.space0).expect("state").n_maps, 1);
    // Đúng chủ ⇒ gỡ; lần hai ⇒ NotMapped.
    r.unmap(SLOT_FRAME0, SLOT_SPACE0, iova, &mut env)
        .expect("unmap");
    let e = r
        .unmap(SLOT_FRAME0, SLOT_SPACE0, iova, &mut env)
        .expect_err("lần hai");
    assert_eq!(e, err(KError::NotMapped));
}

// ---------------------------------------------------------------------------------------------
// 5. IOSpace.Flush
// ---------------------------------------------------------------------------------------------

/// `Flush`: 0 arg = toàn domain `(domain, 0, 0)`; 2 arg = dải `(domain, iova, len)`; arity 1 ⇒
/// `InvalidArgument 5`; IOVA/len lệch căn ⇒ `Alignment 6`; `len == 0` ở dạng 2 arg ⇒ `5`.
#[test]
fn flush_toan_domain_dai_va_loi_khong_can() {
    let mut r = rig();
    let mut env = FakeEnv::new();
    r.attached(&mut env);
    let (e, v) = r
        .flush_raw(SLOT_SPACE0, 0, 0, 0, &mut env)
        .expect("flush toàn domain");
    assert_eq!((e, v), (0, 0));
    let op = env.last();
    assert_eq!(op.kind, HookKind::Flush);
    assert_eq!((op.domain, op.iova, op.arg), (0, 0, 0));
    let (e, _) = r
        .flush_raw(SLOT_SPACE0, 2, 0x4000_0000, 0x2000, &mut env)
        .expect("flush dải");
    assert_eq!(e, 0);
    let op = env.last();
    assert_eq!(op.kind, HookKind::Flush);
    assert_eq!((op.domain, op.iova, op.arg), (0, 0x4000_0000, 0x2000));
    // Arity 1 ⇒ InvalidArgument.
    let e = r
        .flush_raw(SLOT_SPACE0, 1, 0x4000_0000, 0, &mut env)
        .expect_err("arity 1");
    assert_eq!(e, err(KError::InvalidArgument));
    // IOVA lệch căn ⇒ Alignment.
    let e = r
        .flush_raw(SLOT_SPACE0, 2, 0x4000_0001, 0x1000, &mut env)
        .expect_err("iova lệch");
    assert_eq!(e, err(KError::Alignment));
    // len lệch căn ⇒ Alignment.
    let e = r
        .flush_raw(SLOT_SPACE0, 2, 0x4000_0000, 0x1001, &mut env)
        .expect_err("len lệch");
    assert_eq!(e, err(KError::Alignment));
    // `len == 0` ở dạng 2 arg = dải RỖNG ⇒ InvalidArgument (KHÔNG toàn domain).
    let e = r
        .flush_raw(SLOT_SPACE0, 2, 0x4000_0000, 0, &mut env)
        .expect_err("len 0");
    assert_eq!(e, err(KError::InvalidArgument));
}

/// `Flush` trên `IOSpace` chưa `Attach` = no-op `Ok` (không có domain/IOTLB), **không** gọi hook.
#[test]
fn flush_iospace_chua_attach_la_noop() {
    let mut r = rig();
    let mut env = FakeEnv::new();
    let (e, v) = r
        .flush_raw(SLOT_SPACE0, 0, 0, 0, &mut env)
        .expect("flush chưa attach");
    assert_eq!((e, v), (0, 0));
    assert_eq!(env.count(), 0, "không có domain ⇒ không gọi hook");
}

// ---------------------------------------------------------------------------------------------
// 6. Fail-closed
// ---------------------------------------------------------------------------------------------

/// **`D2-274` Q2** — nền tảng **không** có IOMMU (`iommu()` = `None`) ⇒ cả 4 method trả
/// `NotSupported 18` **trước** mọi thay đổi: 0 slot space, 0 mapping, object còn nguyên.
#[test]
fn fail_closed_18_khi_khong_co_iommu() {
    let mut r = rig();
    let mut env = FakeEnv::noop();
    assert_eq!(
        r.attach(SLOT_SPACE0, 0x0008, &mut env).expect_err("attach"),
        err(KError::NotSupported)
    );
    assert_eq!(
        r.map(SLOT_FRAME0, SLOT_SPACE0, 0x4000_0000, FLAGS_RW, &mut env)
            .expect_err("map"),
        err(KError::NotSupported)
    );
    assert_eq!(
        r.unmap(SLOT_FRAME0, SLOT_SPACE0, 0x4000_0000, &mut env)
            .expect_err("unmap"),
        err(KError::NotSupported)
    );
    assert_eq!(
        r.flush_raw(SLOT_SPACE0, 0, 0, 0, &mut env)
            .expect_err("flush"),
        err(KError::NotSupported)
    );
    // 0 thay đổi trạng thái.
    let st = r.m.io_space_state(r.space0).expect("state");
    assert!(!st.attached && st.n_maps == 0 && st.bdf == 0xFFFF);
    assert_eq!(r.m.io.live_mappings(), 0);
    assert_eq!(r.m.io.live_spaces(), 0);
    assert!(r.m.object_alive(r.space0));
    r.m.check_ios().expect("check_ios");
    assert_eq!(env.count(), 0, "không lượt hook nào");
}

/// Hook nền tảng lỗi ⇒ core **không** đổi (retry được); mã lạ ngoài `errors` ⇒ chiếu về
/// `NotSupported 18` (không rò `IllegalOperation 17`).
#[test]
fn hook_loi_core_khong_doi_va_ma_lai_bi_chieu() {
    let mut r = rig();
    let mut env = FakeEnv::new();
    r.attached(&mut env);
    let iova = 0x4000_0000u64;
    // Hook `map` trả `IllegalOperation 17` (KHÔNG có trong `errors` của MapIo) ⇒ 18.
    env.fail(HookKind::Map, u64::from(KError::IllegalOperation.id()));
    let e = r
        .map(SLOT_FRAME0, SLOT_SPACE0, iova, FLAGS_RW, &mut env)
        .expect_err("hook map lỗi");
    assert_eq!(e, err(KError::NotSupported), "mã lạ phải chiếu về 18");
    assert_eq!(r.m.io_mapping_state(r.space0, iova).expect("state"), None);
    assert_eq!(r.m.io_space_state(r.space0).expect("state").n_maps, 0);
    // Hook thành công, nhưng hook `unmap` lỗi `NotMapped 11` (có trong errors) ⇒ mapping còn.
    r.map(SLOT_FRAME0, SLOT_SPACE0, iova, FLAGS_RW, &mut env)
        .expect("map");
    env.fail(HookKind::Unmap, u64::from(KError::NotMapped.id()));
    let e = r
        .unmap(SLOT_FRAME0, SLOT_SPACE0, iova, &mut env)
        .expect_err("hook unmap lỗi");
    assert_eq!(e, err(KError::NotMapped));
    assert!(r
        .m
        .io_mapping_state(r.space0, iova)
        .expect("state")
        .is_some());
    // `flush` hook lỗi ⇒ không đổi gì (và mã lạ chiếu 18).
    env.fail(HookKind::Flush, u64::from(KError::IllegalOperation.id()));
    let e = r
        .flush_raw(SLOT_SPACE0, 0, 0, 0, &mut env)
        .expect_err("hook flush lỗi");
    assert_eq!(e, err(KError::NotSupported));
    r.m.check_ios().expect("check_ios");
}

/// **Rollback `MapIo`** — hook `map` thành công nhưng commit core lỗi ⇒ core gọi hook `unmap`
/// trả lại PTE (không PTE mồ côi) và **không** ghi dòng bảng.
#[test]
fn rollback_map_io_khi_commit_loi() {
    let mut r = rig();
    let mut env = FakeEnv::new();
    r.attached(&mut env);
    let iova = 0x7F00_0000_0000_0000u64;
    crate::invoke::io_force_commit_fail(Some(iova), None);
    let e = r
        .map(SLOT_FRAME0, SLOT_SPACE0, iova, FLAGS_RW, &mut env)
        .expect_err("commit lỗi");
    crate::invoke::io_force_commit_fail(None, None);
    assert_eq!(e, err(KError::NotEnoughMemory));
    assert_eq!(env.count_of(HookKind::Map), 1, "một hook map");
    assert_eq!(
        env.count_of(HookKind::Unmap),
        1,
        "một hook unmap (rollback)"
    );
    let rb = env.op(HookKind::Unmap, 0);
    assert_eq!(rb.kind, HookKind::Unmap);
    assert_eq!((rb.domain, rb.iova), (0, iova));
    // **`KT-419g` F1** — rollback `map` phải gỡ **đúng cỡ** của Frame (không hardcode 4 KiB).
    assert_eq!(rb.size_bits, 12, "unmap rollback mang size_bits của Frame");
    // Bảng core **không** có dòng nào; `n_maps` vẫn 0.
    assert_eq!(r.m.io_mapping_state(r.space0, iova).expect("state"), None);
    assert_eq!(r.m.io_space_state(r.space0).expect("state").n_maps, 0);
    r.m.check_ios().expect("check_ios");
}

/// **Rollback `UnmapIo`** — hook `unmap` thành công nhưng commit core lỗi ⇒ core **map lại
/// nguyên** `(pa, size_bits, flags)` đã đọc; dòng bảng vẫn còn.
#[test]
fn rollback_unmap_io_khi_commit_loi() {
    let mut r = rig();
    let mut env = FakeEnv::new();
    r.attached(&mut env);
    let iova = 0x7F00_0000_0000_1000u64;
    r.map(SLOT_FRAME0, SLOT_SPACE0, iova, FLAGS_RW, &mut env)
        .expect("map");
    let before =
        r.m.io_mapping_state(r.space0, iova)
            .expect("state")
            .expect("mapping");
    crate::invoke::io_force_commit_fail(None, Some(iova));
    let e = r
        .unmap(SLOT_FRAME0, SLOT_SPACE0, iova, &mut env)
        .expect_err("commit lỗi");
    crate::invoke::io_force_commit_fail(None, None);
    assert_eq!(e, err(KError::NotMapped));
    let rb = env.last();
    assert_eq!(rb.kind, HookKind::Map, "hook map lại (rollback)");
    assert_eq!((rb.domain, rb.iova), (0, iova));
    assert_eq!(rb.arg, before.pa, "map lại đúng PA đã đọc");
    assert_eq!(rb.size_bits, before.size_bits);
    // `IoMappingState.flags` gồm bit `ALIVE` của bảng; hook nhận cờ quyền **thuần**.
    assert_eq!(rb.flags, before.flags & !crate::core_io::IO_MAP_FLAG_ALIVE);
    // Dòng bảng vẫn còn sau rollback.
    let after =
        r.m.io_mapping_state(r.space0, iova)
            .expect("state")
            .expect("mapping còn");
    assert_eq!(after, before);
    r.m.check_ios().expect("check_ios");
}

// ---------------------------------------------------------------------------------------------
// 7. Teardown (6 móc) — không double-free, không dòng treo
// ---------------------------------------------------------------------------------------------

/// `CNode.Revoke` trên cap `Untyped` (đường VM) ⇒ mapping + slot IOVA được trả, `IOSpace` chết,
/// cap chết theo; `check_ios`/`check_objmem` xanh; gọi lại ⇒ `SlotEmpty` (không double-free).
#[test]
fn revoke_untyped_go_mapping_khong_double_free() {
    let mut r = rig();
    let mut env = FakeEnv::new();
    r.attached(&mut env);
    r.map(SLOT_FRAME0, SLOT_SPACE0, 0x4000_0000, FLAGS_RW, &mut env)
        .expect("map");
    r.map(SLOT_FRAME1, SLOT_SPACE0, 0x4000_1000, FLAGS_RW, &mut env)
        .expect("map2");
    assert_eq!(r.m.io.live_mappings(), 2);
    assert_eq!(r.m.io.live_spaces(), 1);
    let deleted =
        r.m.revoke_with_vm(&mut r.ram, r.c, Some(SLOT_UNTYPED))
            .expect("revoke untyped");
    assert!(deleted >= 1, "phải xoá cap con");
    assert_eq!(r.m.io.live_mappings(), 0, "mọi mapping IO đã gỡ");
    assert_eq!(r.m.io.live_spaces(), 0, "slot IOVA đã trả");
    assert!(!r.m.object_alive(r.space0), "IOSpace phải chết");
    assert!(!r.m.object_alive(r.frame0));
    r.m.check_ios().expect("check_ios");
    r.m.check_objmem().expect("check_objmem");
    r.m.check_caps().expect("check_caps");
    // Gọi lại: cap gốc `Untyped` **vẫn sống** (§4.2 — Revoke giữ cap gốc) ⇒ teardown idempotent
    // `Ok(0)`, không panic/không double-free.
    assert_eq!(
        r.m.revoke_with_vm(&mut r.ram, r.c, Some(SLOT_UNTYPED)),
        Ok(0)
    );
    assert_eq!(r.m.io.live_mappings(), 0);
}

/// Đường **mô hình** `Machine::revoke` (Bẫy A) trên Untyped VM cũng phải dọn bảng IOVA
/// (móc teardown `revoke_children`) — trước bản vá, dòng mapping trỏ Frame đã chết.
#[test]
fn revoke_model_untyped_cung_don_bang_io() {
    let mut r = rig();
    let mut env = FakeEnv::new();
    r.attached(&mut env);
    r.map(SLOT_FRAME0, SLOT_SPACE0, 0x4000_0000, FLAGS_RW, &mut env)
        .expect("map");
    let deleted = r.m.revoke(r.c, Some(SLOT_UNTYPED)).expect("revoke");
    assert!(deleted >= 1);
    assert_eq!(r.m.io.live_mappings(), 0);
    assert_eq!(r.m.io.live_spaces(), 0);
    assert!(!r.m.object_alive(r.space0));
    r.m.check_ios().expect("check_ios");
    r.m.check_objmem().expect("check_objmem");
}

/// **Móc #4** — `Frame` còn mapping IO **không** được thu hồi (`HasChildren 13`); gỡ mapping
/// xong thì thu hồi được (0 double-free).
#[test]
fn frame_free_gate_io_maps() {
    let mut r = rig();
    let mut env = FakeEnv::new();
    r.attached(&mut env);
    let iova = 0x4000_0000u64;
    r.map(SLOT_FRAME0, SLOT_SPACE0, iova, FLAGS_RW, &mut env)
        .expect("map");
    assert_eq!(
        r.m.revoke_cap_with_vm(&mut r.ram, r.frame0_cap),
        Err(KError::HasChildren),
        "Frame còn mapping IO ⇒ không thu hồi"
    );
    // Bỏ cap (không còn cap nào) ⇒ cửa **ObjId** `drop_frame_obj` đi thẳng `vm_free_frame`; cổng
    // `io_maps` vẫn chặn vì mapping còn (ca âm thứ hai của cùng móc #4).
    r.m.delete(SlotRef::new(r.c, SLOT_FRAME0))
        .expect("delete cap frame");
    assert!(!r.m.cap(r.frame0_cap).expect("cap").alive());
    assert_eq!(
        r.m.drop_frame_obj(r.frame0),
        Err(KError::HasChildren),
        "cửa ObjId: mapping IO còn ⇒ HasChildren"
    );
    // Teardown không gian IOVA (không còn cap Frame để gọi `UnmapIo`) ⇒ mapping được gỡ, rồi
    // Frame mới thu hồi được.
    assert_eq!(r.m.io_teardown_space(r.space0), 1);
    assert_eq!(r.m.io.live_mappings(), 0);
    r.m.drop_frame_obj(r.frame0)
        .expect("thu hồi Frame sau khi gỡ mapping");
    assert!(!r.m.object_alive(r.frame0));
    r.m.check_ios().expect("check_ios");
    assert_eq!(r.m.io.live_mappings(), 0);
}

/// `CNode.Revoke` trên **cap IOSpace** ⇒ teardown không gian IOVA + giết cap gốc (không để cap
/// trỏ bảng đã rỗng); mapping của space khác không bị đụng.
#[test]
fn revoke_cap_iospace_teardown_va_giu_space_khac() {
    let mut r = rig();
    let mut env = FakeEnv::new();
    r.attached(&mut env);
    let (e, _) = r
        .attach(SLOT_SPACES[1], 0x0010, &mut env)
        .expect("attach 2");
    assert_eq!(e, 0);
    r.map(SLOT_FRAME0, SLOT_SPACE0, 0x4000_0000, FLAGS_RW, &mut env)
        .expect("map space0");
    r.map(SLOT_FRAME1, SLOT_SPACES[1], 0x5000_0000, FLAGS_RW, &mut env)
        .expect("map space1");
    assert_eq!(r.m.io.live_mappings(), 2);
    let deleted =
        r.m.revoke_with_vm(&mut r.ram, r.c, Some(SLOT_SPACE0))
            .expect("revoke space0");
    // `Revoke` trả số **cap con** (IOSpace không có con) — cap gốc bị giết riêng như VSpace.
    assert_eq!(deleted, 0);
    assert!(
        r.m.cap_at(r.c, SLOT_SPACE0).is_err(),
        "cap gốc IOSpace phải bị giết (slot rỗng)"
    );
    assert!(!r.m.object_alive(r.space0), "IOSpace 0 phải chết");
    assert_eq!(r.m.io.live_mappings(), 1, "mapping của space 1 còn");
    assert_eq!(r.m.io.live_spaces(), 1);
    assert_eq!(
        r.m.io_space_state(r.space0).err(),
        Some(KError::InvalidCapability)
    );
    r.m.check_ios().expect("check_ios");
    r.m.check_objmem().expect("check_objmem");
}

// ---------------------------------------------------------------------------------------------
// 8. Retype + bất biến
// ---------------------------------------------------------------------------------------------

/// `IOSpace` là đích `Untyped.Retype` của **động cơ VM**: `size_bits = 0`; `size_bits != 0` ⇒
/// `InvalidArgument`; đường **mô hình** `Machine::retype` giữ `NotSupported` (Bẫy A).
#[test]
fn retype_iospace_tu_untyped_va_bay_a() {
    let mut r = rig();
    let cap =
        r.m.retype_vm(
            &mut r.ram,
            SlotRef::new(r.c, SLOT_UNTYPED),
            ObjType::IOSpace,
            0,
        )
        .expect("retype IOSpace");
    let obj = r.m.cap_obj(cap).expect("obj");
    assert_eq!(r.m.object_type(obj), Some(ObjType::IOSpace));
    assert!(!r.m.io_space_state(obj).expect("state").attached);
    assert_eq!(
        r.m.retype_vm(
            &mut r.ram,
            SlotRef::new(r.c, SLOT_UNTYPED),
            ObjType::IOSpace,
            12
        ),
        Err(KError::InvalidArgument),
        "IOSpace không có size_bits"
    );
    assert_eq!(
        r.m.retype(SlotRef::new(r.c, SLOT_UNTYPED), ObjType::IOSpace, 0, 0),
        Err(KError::NotSupported),
        "Bẫy A: đường mô hình không cấp IOSpace"
    );
    assert!(ObjType::IOSpace.is_core(), "nhãn ABI đã lên core (KT-419b)");
    // Cấp `IOSpace` không tiêu byte arena (offset/len = 0) — `check_objmem` xác nhận.
    r.m.check_objmem().expect("check_objmem");
}

/// **`check_ios`** là bất biến **thật**: sửa `n_maps` (hoặc để mapping trỏ Frame chết) ⇒ ĐỎ;
/// trả lại ⇒ xanh. `check_objmem` cũng bắt (cùng cửa).
#[test]
fn check_ios_bat_duoc_bang_bi_sua() {
    let mut r = rig();
    let mut env = FakeEnv::new();
    r.attached(&mut env);
    let iova = 0x4000_0000u64;
    r.map(SLOT_FRAME0, SLOT_SPACE0, iova, FLAGS_RW, &mut env)
        .expect("map");
    r.m.check_ios().expect("trước khi sửa");
    r.m.io.spaces[0].n_maps += 1;
    assert!(r.m.check_ios().is_err(), "n_maps lệch bảng phải bị bắt");
    assert_eq!(r.m.check_objmem(), Err(KError::IllegalOperation));
    r.m.io.spaces[0].n_maps -= 1;
    r.m.check_ios().expect("trả lại thì xanh");
    // Mapping trỏ Frame chết ⇒ ĐỎ.
    let fidx = (r.frame0 - 1) as usize;
    r.m.objects[fidx].alive = false;
    assert!(r.m.check_ios().is_err(), "Frame chết phải bị bắt");
    r.m.objects[fidx].alive = true;
    r.m.check_ios().expect("Frame sống lại thì xanh");
}

/// **`KT-419g`** — test F1 (`size_bits` 12/21/30) + F2 (`detach`/thứ tự teardown), tách tệp
/// con để `io419b_tests.rs` giữ < 1.500 dòng; dùng chung rig/`FakeEnv` của module cha
/// (`use super::*`).
#[cfg(test)]
#[path = "io419b_tests/io419g_tests.rs"]
mod io419g_tests;
