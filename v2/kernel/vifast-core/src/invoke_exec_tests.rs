// SPDX-License-Identifier: Apache-2.0 OR MIT
//! **`KT-420c` (`D2-269` Q2/Q3/Q4)** — test host cho `Tcb.Exec` (method **16**): phần **core**
//! của hợp đồng ABI (cap/quyền/arity/ELF/cửa sổ/leak) kiểm được **không** cần QEMU; TAP boot
//! (`# exec:`) nằm ở `ktest_exec.rs` (riscv64 thật).
//!
//! Ranh giới đã kiểm:
//!
//! | Ca | Mã kỳ vọng |
//! |---|---|
//! | dương: ELF hợp lệ vào VSpace đích | `a1 = entry`, `TcbData.entry` = `entry`, `TcbData.vspace` = VSpace, segment/stack/IPC **có** mapping, guard **không** |
//! | `length` ∉ {2,3} | `InvalidArgument` **5** |
//! | `MR0` không phải `Frame` (ô 0 = cap `CNode`) | `WrongObjectType` **2** |
//! | `MR0` thiếu `RIGHT_READ` | `InsufficientRights` **3** |
//! | `MR1` thiếu `RIGHT_WRITE` | **3** |
//! | cap TCB gọi thiếu `RIGHT_WRITE` | **3** |
//! | segment `W+X` | `WxViolation` **4** |
//! | VA segment đã map trong VSpace đích | `AlreadyMapped` **10** |
//! | Untyped của VSpace hết chỗ | `NotEnoughMemory` **9** |
//! | arch **không** khai bố cục ảnh user (`user_image() == None`) | `NotSupported` **18** |
//! | ELF hỏng (magic sai) | **5**, và **0** Frame bị cấp (nguyên tử) |
#![cfg(test)]

extern crate std;

use std::vec;

use crate::error::{CapId, KError, ObjId, ObjType, SlotRef};
use crate::invoke;
use crate::machine::Machine;
use crate::observer::TestObserver;
use crate::spec::{RIGHTS_ALL, RIGHT_GRANT, RIGHT_READ};
use crate::store::StaticStore;
use crate::syscall::SyscallEnv;
use crate::vm::{ArchVmOps, FlushRequest, PhysMem, UserImageLayout};

/// `e_machine` của ELF test = `EM_RISCV` (cùng giá trị `user/load.rs` dùng).
const EM_RISCV: u16 = 243;

/// Bố cục ảnh user của arch test — **cố ý** khác riscv64 một chút ở `stack_bytes` (1 trang) để
/// chứng minh core đọc bố cục từ arch, không chép hằng.
const LAYOUT: UserImageLayout = UserImageLayout {
    elf_machine: EM_RISCV,
    user_base: 0x4000_0000,
    user_top: 0x8000_0000,
    stack_top: 0x4000_c000,
    stack_bytes: 0x1000,
    ipc_buffer_va: 0x4000_8000,
};

/// PA cửa sổ Untyped (căn 2 MiB), arena 1 MiB, RAM test 16 MiB.
const ARENA: u64 = 0x0080_0000;
const ARENA_BYTES: u32 = 4 << 20;
const PA0: u64 = 0x0040_0000;

const SLOT_CNODE: usize = 12;
const SLOT_TCB: usize = 1;
const SLOT_UNTYPED: usize = 10;
const SLOT_UNTYPED_CORE: usize = 11;
const SLOT_VSPACE: usize = 3;
const SLOT_ELF: usize = 4;
const SLOT_VSPACE_RO: usize = 5;
const SLOT_ELF_RO: usize = 6;
const SLOT_TCB_RO: usize = 7;
const SLOT_ELF_SMALL: usize = 8;

/// RAM phẳng: PA = chỉ số byte (host). Cùng khuôn `Ram` của `kt417j_tests`.
struct Ram {
    bytes: vec::Vec<u8>,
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
        let Some(slice) = self.bytes.get_mut(start..start + 8) else {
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
        usize::try_from(pa)
            .ok()
            .filter(|pa| *pa < self.bytes.len())?;
        Some(pa)
    }

    fn user_image(&self) -> Option<UserImageLayout> {
        Some(LAYOUT)
    }
}

/// `SyscallEnv` của cảnh: arch + hook `invoke` (nhận `entry_arg`, đếm số lần gọi).
struct Env {
    ram: Ram,
    blind: bool,
    /// Số lần hook `invoke` được gọi (đường `entry_arg`).
    invokes: u32,
    /// `entry_arg` hook nhận được (0 = chưa gọi).
    entry_arg: u64,
}

impl Env {
    fn new() -> Self {
        Self {
            // 2 GiB phẳng: arena ở 8 MiB + **cửa sổ PA nhãn 1 GiB** của Untyped bắt đầu ở 4 MiB
            // (allocator cấp từ **đỉnh** cửa sổ ⇒ PA tối đa ≈ 4 MiB + 1 GiB).
            ram: Ram::new(0x8001_0000),
            blind: false,
            invokes: 0,
            entry_arg: 0,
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
        op: crate::invoke::InvokeOp,
        _vm: &mut <StaticStore as crate::store::KernelStore>::Vm,
    ) -> Result<crate::invoke::InvokeOutcome, u64> {
        self.invokes += 1;
        self.entry_arg = op.args[1];
        Ok(crate::invoke::InvokeOutcome::Value(op.args[0]))
    }
    fn tcb_vspace(&mut self, _tcb: ObjId, _vspace: ObjId) -> crate::syscall::VspaceOutcome {
        crate::syscall::VspaceOutcome::Applied
    }
    fn arch_vm(&mut self) -> Option<&mut dyn ArchVmOps> {
        if self.blind {
            None
        } else {
            Some(&mut self.ram)
        }
    }
}

/// Cảnh: Untyped VM (arena + cửa sổ PA) + Untyped core (TCB) + CNode 16 slot + cap VSpace/Frame.
struct Rig {
    m: Machine,
    c: ObjId,
    tcb: ObjId,
}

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
    /// Cấp `Frame` (4 KiB) từ Untyped VM vào `slot`, ghi `bytes` vào PA của nó.
    fn put_elf(&mut self, env: &mut Env, slot: usize, bytes: &[u8]) -> CapId {
        let cap = self
            .m
            .retype_vm(
                &mut env.ram,
                SlotRef::new(self.c, SLOT_UNTYPED),
                ObjType::Frame,
                21,
            )
            .expect("retype frame");
        self.m.put_cap(self.c, slot, cap).expect("cap frame");
        let pa = self.m.frame_pa(cap).expect("pa frame");
        let mut off = 0usize;
        while off < bytes.len() {
            let mut word = [0u8; 8];
            let take = core::cmp::min(8, bytes.len() - off);
            word[..take].copy_from_slice(&bytes[off..off + take]);
            assert!(
                env.ram.write_u64(pa + off as u64, u64::from_le_bytes(word)),
                "ghi byte ELF vào PA {pa:#x}"
            );
            off += take;
        }
        cap
    }

    /// Cấp `VSpace` từ Untyped VM vào `slot`.
    fn put_vspace(&mut self, env: &mut Env, slot: usize) -> CapId {
        let cap = self
            .m
            .retype_vm(
                &mut env.ram,
                SlotRef::new(self.c, SLOT_UNTYPED),
                ObjType::VSpace,
                0,
            )
            .expect("retype vspace");
        self.m.put_cap(self.c, slot, cap).expect("cap vspace");
        cap
    }

    fn call(
        &mut self,
        env: &mut Env,
        slot: usize,
        args: [u64; 4],
        len: u8,
    ) -> Result<(u64, u64), u64> {
        crate::invoke::dispatch(
            &mut self.m,
            self.tcb,
            SlotRef::new(self.c, slot),
            info(vifast_abi::TCB_EXEC, len),
            &args,
            env,
        )
    }
}

/// `MessageInfo`: `length` (bit 28..) = số MR, `label` (bit 0..) = method.
fn info(label: u32, len: u8) -> u64 {
    u64::from(len) << 28 | u64::from(label)
}

/// ELF64 tối thiểu: **một** `PT_LOAD` tại `vaddr` (trang), `file_size`/`memory_size` = `mem`,
/// `flags` thô (`PF_X` 1, `PF_W` 2, `PF_R` 4), `entry`.
fn elf(
    machine: u16,
    vaddr: u64,
    file_size: u64,
    memory_size: u64,
    flags: u32,
    entry: u64,
) -> vec::Vec<u8> {
    let phoff = 64u64;
    // `p_offset` phải **đồng dư** với `p_vaddr` theo 4 KiB (`vifast_elf` kiểm `BadAlignment`);
    // chọn offset trang 0x1000 ⇒ ELF cần Frame 2 MiB (`size_bits = 21`, cỡ Frame gần nhất).
    let body = 0x1000u64;
    let mut out = vec![0u8; (body + file_size) as usize];
    out[0..4].copy_from_slice(&[0x7f, b'E', b'L', b'F']);
    out[4] = 2; // ELF64
    out[5] = 1; // little-endian
    out[6] = 1; // version
    out[16..18].copy_from_slice(&2u16.to_le_bytes()); // ET_EXEC
    out[18..20].copy_from_slice(&machine.to_le_bytes());
    out[20..24].copy_from_slice(&1u32.to_le_bytes()); // version
    out[24..32].copy_from_slice(&entry.to_le_bytes());
    out[32..40].copy_from_slice(&phoff.to_le_bytes());
    out[52..54].copy_from_slice(&64u16.to_le_bytes()); // ehsize
    out[54..56].copy_from_slice(&56u16.to_le_bytes()); // phentsize
    out[56..58].copy_from_slice(&1u16.to_le_bytes()); // phnum
    let base = phoff as usize;
    out[base..base + 4].copy_from_slice(&1u32.to_le_bytes()); // PT_LOAD
    out[base + 4..base + 8].copy_from_slice(&flags.to_le_bytes());
    out[base + 8..base + 16].copy_from_slice(&body.to_le_bytes()); // p_offset
    out[base + 16..base + 24].copy_from_slice(&vaddr.to_le_bytes());
    out[base + 32..base + 40].copy_from_slice(&file_size.to_le_bytes());
    out[base + 40..base + 48].copy_from_slice(&memory_size.to_le_bytes());
    out[base + 48..base + 56].copy_from_slice(&4096u64.to_le_bytes()); // p_align
                                                                       // Vài byte "mã" để trang đầu không rỗng.
    for (i, byte) in out[body as usize..].iter_mut().enumerate() {
        *byte = 0x13u8.wrapping_add(i as u8);
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Ca dương
// ---------------------------------------------------------------------------------------------

#[test]
fn exec_nap_anh_va_tra_entry() {
    let mut r = rig();
    let mut env = Env::new();
    let code_va = 0x4000_0000u64;
    let entry = code_va + 0x40;
    let bytes = elf(EM_RISCV, code_va, 0x200, 0x1000, 4 | 1, entry);
    r.put_elf(&mut env, SLOT_ELF, &bytes);
    r.put_vspace(&mut env, SLOT_VSPACE);
    let (a0, a1) = r
        .call(
            &mut env,
            SLOT_TCB,
            [SLOT_ELF as u64, SLOT_VSPACE as u64, 0, 0],
            2,
        )
        .expect("Tcb.Exec phải thành công");
    assert_eq!(a0, 0);
    assert_eq!(a1, entry, "a1 = entry (một nguồn với TcbData.entry)");
    assert_eq!(r.m.tcb_entry(r.tcb).expect("entry"), entry);
    let vspace_obj =
        r.m.cap_obj(r.m.cap_at(r.c, SLOT_VSPACE).expect("cap vspace"))
            .expect("obj vspace");
    assert_eq!(r.m.tcb_vspace(r.tcb).expect("vspace"), vspace_obj);
    // Segment / stack / IPC buffer có mapping; guard **không**.
    let vs = r.m.cap_at(r.c, SLOT_VSPACE).expect("cap vspace");
    assert!(r.m.vm_walk(&env.ram, vs, code_va).expect("walk").valid);
    assert!(
        r.m.vm_walk(&env.ram, vs, LAYOUT.stack_top - 0x1000)
            .expect("walk")
            .valid
    );
    assert!(
        r.m.vm_walk(&env.ram, vs, LAYOUT.ipc_buffer_va)
            .expect("walk")
            .valid
    );
    assert!(
        !r.m.vm_walk(&env.ram, vs, LAYOUT.stack_top - 0x2000)
            .expect("walk")
            .valid
    );
    // Không gọi hook khi `length = 2` (không có `entry_arg`).
    assert_eq!(env.invokes, 0);
}

#[test]
fn exec_entry_arg_di_qua_hook_invoke() {
    let mut r = rig();
    let mut env = Env::new();
    let bytes = elf(EM_RISCV, 0x4000_0000, 0x100, 0x1000, 4 | 1, 0x4000_0000);
    r.put_elf(&mut env, SLOT_ELF, &bytes);
    r.put_vspace(&mut env, SLOT_VSPACE);
    let (_, a1) = r
        .call(
            &mut env,
            SLOT_TCB,
            [SLOT_ELF as u64, SLOT_VSPACE as u64, 0xabc, 0],
            3,
        )
        .expect("Tcb.Exec + entry_arg");
    assert_eq!(a1, 0x4000_0000);
    assert_eq!(env.invokes, 1, "entry_arg đi qua hook SyscallEnv::invoke");
    assert_eq!(env.entry_arg, 0xabc);
}

// ---------------------------------------------------------------------------------------------
// Ca âm — mã 2/3/4/5/9/10/18
// ---------------------------------------------------------------------------------------------

#[test]
fn exec_arity_sai_tra_5() {
    let mut r = rig();
    let mut env = Env::new();
    r.put_elf(
        &mut env,
        SLOT_ELF,
        &elf(EM_RISCV, 0x4000_0000, 0x100, 0x1000, 4 | 1, 0x4000_0000),
    );
    r.put_vspace(&mut env, SLOT_VSPACE);
    for len in [0u8, 1, 4] {
        assert_eq!(
            r.call(
                &mut env,
                SLOT_TCB,
                [SLOT_ELF as u64, SLOT_VSPACE as u64, 0, 0],
                len
            ),
            Err(KError::InvalidArgument.id() as u64),
            "length = {len} ⇒ 5"
        );
    }
}

#[test]
fn exec_cap_sai_loai_va_quyen() {
    let mut r = rig();
    let mut env = Env::new();
    r.put_elf(
        &mut env,
        SLOT_ELF,
        &elf(EM_RISCV, 0x4000_0000, 0x100, 0x1000, 4 | 1, 0x4000_0000),
    );
    r.put_vspace(&mut env, SLOT_VSPACE);
    // MR0 trỏ ô 0 = cap `CNode` ⇒ 2.
    assert_eq!(
        r.call(
            &mut env,
            SLOT_TCB,
            [SLOT_CNODE as u64, SLOT_VSPACE as u64, 0, 0],
            2
        ),
        Err(KError::WrongObjectType.id() as u64)
    );
    // MR1 trỏ cap `Untyped` (ô nguồn) ⇒ 2.
    assert_eq!(
        r.call(
            &mut env,
            SLOT_TCB,
            [SLOT_ELF as u64, SLOT_UNTYPED as u64, 0, 0],
            2
        ),
        Err(KError::WrongObjectType.id() as u64)
    );
    // MR1 trỏ cap Frame ⇒ 2.
    assert_eq!(
        r.call(
            &mut env,
            SLOT_TCB,
            [SLOT_ELF as u64, SLOT_ELF as u64, 0, 0],
            2
        ),
        Err(KError::WrongObjectType.id() as u64)
    );
    // Frame **thiếu `RIGHT_READ`** (chỉ `RIGHT_GRANT`) ⇒ 3. (`RIGHT_READ` là **đủ** cho MR0 —
    // core chỉ đọc byte ảnh; bản sao `R` vẫn phải chạy được.)
    let elf_cap = r.m.cap_at(r.c, SLOT_ELF).expect("cap elf");
    r.m.mint(
        SlotRef::new(r.c, SLOT_ELF),
        SlotRef::new(r.c, SLOT_ELF_RO),
        RIGHT_GRANT,
        None,
    )
    .expect("mint elf grant-only");
    assert_eq!(
        r.call(
            &mut env,
            SLOT_TCB,
            [SLOT_ELF_RO as u64, SLOT_VSPACE as u64, 0, 0],
            2
        ),
        Err(KError::InsufficientRights.id() as u64)
    );
    // VSpace chỉ `RIGHT_READ` ⇒ 3.
    r.m.mint(
        SlotRef::new(r.c, SLOT_VSPACE),
        SlotRef::new(r.c, SLOT_VSPACE_RO),
        RIGHT_READ,
        None,
    )
    .expect("mint vspace ro");
    assert_eq!(
        r.call(
            &mut env,
            SLOT_TCB,
            [SLOT_ELF as u64, SLOT_VSPACE_RO as u64, 0, 0],
            2
        ),
        Err(KError::InsufficientRights.id() as u64)
    );
    // Cap TCB gọi chỉ `RIGHT_READ` ⇒ 3.
    r.m.mint(
        SlotRef::new(r.c, SLOT_TCB),
        SlotRef::new(r.c, SLOT_TCB_RO),
        RIGHT_READ,
        None,
    )
    .expect("mint tcb ro");
    assert_eq!(
        r.call(
            &mut env,
            SLOT_TCB_RO,
            [SLOT_ELF as u64, SLOT_VSPACE as u64, 0, 0],
            2
        ),
        Err(KError::InsufficientRights.id() as u64)
    );
    let _ = (elf_cap, RIGHTS_ALL, RIGHT_GRANT);
}

#[test]
fn exec_segment_wx_tra_4() {
    let mut r = rig();
    let mut env = Env::new();
    // PF_W | PF_X ⇒ `vifast_elf` từ chối `WriteAndExecute` ⇒ 4.
    r.put_elf(
        &mut env,
        SLOT_ELF,
        &elf(EM_RISCV, 0x4000_0000, 0x100, 0x1000, 4 | 2 | 1, 0x4000_0000),
    );
    r.put_vspace(&mut env, SLOT_VSPACE);
    assert_eq!(
        r.call(
            &mut env,
            SLOT_TCB,
            [SLOT_ELF as u64, SLOT_VSPACE as u64, 0, 0],
            2
        ),
        Err(KError::WxViolation.id() as u64)
    );
}

#[test]
fn exec_elf_hong_tra_5_va_khong_cap_frame() {
    let mut r = rig();
    let mut env = Env::new();
    // Magic sai ⇒ 5, và **trước** khi cấp Frame nào (nguyên tử): số Frame không đổi.
    let mut bad = elf(EM_RISCV, 0x4000_0000, 0x100, 0x1000, 4 | 1, 0x4000_0000);
    bad[0] = 0;
    r.put_elf(&mut env, SLOT_ELF, &bad);
    r.put_vspace(&mut env, SLOT_VSPACE);
    let before = r.m.obj_stats().counts.frames;
    assert_eq!(
        r.call(
            &mut env,
            SLOT_TCB,
            [SLOT_ELF as u64, SLOT_VSPACE as u64, 0, 0],
            2
        ),
        Err(KError::InvalidArgument.id() as u64)
    );
    assert_eq!(
        r.m.obj_stats().counts.frames,
        before,
        "ELF hỏng ⇒ 0 Frame bị cấp"
    );
    assert_eq!(r.m.tcb_entry(r.tcb).ok(), Some(0), "TCB không đổi");
}

#[test]
fn exec_va_da_map_tra_10() {
    let mut r = rig();
    let mut env = Env::new();
    let va = 0x4000_0000u64;
    r.put_elf(
        &mut env,
        SLOT_ELF,
        &elf(EM_RISCV, va, 0x100, 0x1000, 4 | 1, va),
    );
    r.put_vspace(&mut env, SLOT_VSPACE);
    // Map sẵn **một** trang tại đúng VA của segment (Frame thứ hai của Untyped).
    let vs = r.m.cap_at(r.c, SLOT_VSPACE).expect("cap vspace");
    let frame =
        r.m.retype_vm(
            &mut env.ram,
            SlotRef::new(r.c, SLOT_UNTYPED),
            ObjType::Frame,
            12,
        )
        .expect("retype frame");
    r.m.vm_map(
        &mut env.ram,
        vs,
        va,
        frame,
        crate::vm::MapFlags {
            read: true,
            write: false,
            exec: true,
            user: true,
            device: false,
        },
    )
    .expect("map trước");
    assert_eq!(
        r.call(
            &mut env,
            SLOT_TCB,
            [SLOT_ELF as u64, SLOT_VSPACE as u64, 0, 0],
            2
        ),
        Err(KError::AlreadyMapped.id() as u64)
    );
}

#[test]
fn exec_untyped_het_cho_tra_9() {
    let mut r = rig();
    let mut env = Env::new();
    // Ảnh đòi 8 trang segment (`memsz = 0x8000`) nhưng Untyped của VSpace chỉ 2 trang (root ăn 1)
    // ⇒ `NotEnoughMemory` 9 và rollback sạch (không Frame mồ côi).
    r.put_elf(
        &mut env,
        SLOT_ELF,
        &elf(EM_RISCV, 0x4000_0000, 0x400, 0x8000, 4 | 1, 0x4000_0000),
    );
    let small =
        r.m.add_vm_untyped(0x00c0_0000, 0x2000, 0x0060_0000)
            .expect("untyped nhỏ");
    let small_cap = r.m.root_cap(small);
    r.m.put_cap(r.c, SLOT_ELF_SMALL, small_cap)
        .expect("cap untyped nhỏ");
    let vspace =
        r.m.retype_vm(
            &mut env.ram,
            SlotRef::new(r.c, SLOT_ELF_SMALL),
            ObjType::VSpace,
            0,
        )
        .expect("retype vspace nhỏ");
    r.m.put_cap(r.c, SLOT_VSPACE, vspace)
        .expect("cap vspace nhỏ");
    let before = r.m.obj_stats().counts.frames;
    assert_eq!(
        r.call(
            &mut env,
            SLOT_TCB,
            [SLOT_ELF as u64, SLOT_VSPACE as u64, 0, 0],
            2
        ),
        Err(KError::NotEnoughMemory.id() as u64)
    );
    assert_eq!(
        r.m.obj_stats().counts.frames,
        before,
        "hết chỗ ⇒ rollback hết Frame đã cấp (không rò)"
    );
    assert_eq!(r.m.tcb_entry(r.tcb).ok(), Some(0));
}

/// **Trùng toàn bộ VA** (không chỉ segment): nạp **lần hai** vào đúng VSpace vừa nạp ⇒ 10 —
/// bắt đúng đường `load` map IPC/stack/segment khi mọi trang đã có (ca mà bản QEMU gặp).
#[test]
fn exec_nap_lan_hai_cung_vspace_tra_10() {
    let mut r = rig();
    let mut env = Env::new();
    r.put_elf(
        &mut env,
        SLOT_ELF,
        &elf(EM_RISCV, 0x4000_0000, 0x100, 0x1000, 4 | 1, 0x4000_0000),
    );
    r.put_vspace(&mut env, SLOT_VSPACE);
    assert!(r
        .call(
            &mut env,
            SLOT_TCB,
            [SLOT_ELF as u64, SLOT_VSPACE as u64, 0, 0],
            2
        )
        .is_ok());
    assert_eq!(
        r.call(
            &mut env,
            SLOT_TCB,
            [SLOT_ELF as u64, SLOT_VSPACE as u64, 0, 0],
            2
        ),
        Err(KError::AlreadyMapped.id() as u64),
        "lần hai ⇒ 10 (IPC/stack/segment đều đã map)"
    );
}

/// **`KT-420c` (`D2-269` Q2) — sở hữu ảnh**: `exec` **lần hai** vào VSpace **khác** phải thu hồi
/// ảnh cũ (unmap → trả bảng → trả PA) nên số Frame trở về đúng mức trước lần nạp đầu, và VSpace
/// cũ **chết** (cap cũ thành mồ côi, `check_caps` vẫn xanh). Đây là bất biến `releases_clean`.
#[test]
fn exec_lan_hai_thu_hoi_anh_cu() {
    let mut r = rig();
    let mut env = Env::new();
    let base_frames = r.m.obj_stats().counts.frames;
    r.put_elf(
        &mut env,
        SLOT_ELF,
        &elf(EM_RISCV, 0x4000_0000, 0x100, 0x1000, 4 | 1, 0x4000_0000),
    );
    r.put_vspace(&mut env, SLOT_VSPACE);
    assert!(r
        .call(
            &mut env,
            SLOT_TCB,
            [SLOT_ELF as u64, SLOT_VSPACE as u64, 0, 0],
            2
        )
        .is_ok());
    let first_vspace_obj =
        r.m.cap_obj(r.m.cap_at(r.c, SLOT_VSPACE).expect("cap vs"))
            .expect("obj vs");
    let after_first = r.m.obj_stats().counts.frames;
    assert!(after_first > base_frames, "lần đầu phải cấp Frame cho ảnh");
    // VSpace thứ hai + nạp lại ⇒ ảnh cũ bị thu hồi.
    r.put_vspace(&mut env, SLOT_VSPACE_RO);
    let (_, entry2) = r
        .call(
            &mut env,
            SLOT_TCB,
            [SLOT_ELF as u64, SLOT_VSPACE_RO as u64, 0, 0],
            2,
        )
        .expect("exec lần hai");
    assert_eq!(entry2, 0x4000_0000);
    let after_second = r.m.obj_stats().counts.frames;
    assert_eq!(
        after_second, after_first,
        "nạp lần hai phải thu hồi ảnh cũ (không rò Frame): {after_first} → {after_second}"
    );
    // VSpace cũ **chết**: object không còn sống ⇒ `vm_walk` báo lỗi, cap cũ mồ côi đã bị giết.
    let vs_old = r.m.cap_at(r.c, SLOT_VSPACE);
    assert!(
        vs_old.is_err() || r.m.cap_obj(vs_old.expect("cap cũ")).is_err(),
        "VSpace cũ phải chết sau khi thay ảnh"
    );
    // Cap trong TCB trỏ VSpace **mới**.
    let vs_new_obj =
        r.m.cap_obj(r.m.cap_at(r.c, SLOT_VSPACE_RO).expect("cap mới"))
            .expect("obj mới");
    assert_eq!(r.m.tcb_vspace(r.tcb).expect("vspace"), vs_new_obj);
    assert_ne!(first_vspace_obj, vs_new_obj);
    r.m.check_caps().expect("check_caps");
}

/// **`KT-420c`** — cap `Tcb` **cuối cùng** chết ⇒ finalise VSpace mà TCB sở hữu: Frame của ảnh
/// được trả hết (về đúng mức đáy) và `TcbData.vspace = 0`.
#[test]
fn cap_tcb_cuoi_chet_finalise_vspace() {
    let mut r = rig();
    let mut env = Env::new();
    r.put_elf(
        &mut env,
        SLOT_ELF,
        &elf(EM_RISCV, 0x4000_0000, 0x100, 0x1000, 4 | 1, 0x4000_0000),
    );
    r.put_vspace(&mut env, SLOT_VSPACE);
    // Đáy = **sau** khi cấp `Frame` ảnh (cap ở slot — tài sản caller, không bị teardown trả).
    let base_frames = r.m.obj_stats().counts.frames;
    assert!(r
        .call(
            &mut env,
            SLOT_TCB,
            [SLOT_ELF as u64, SLOT_VSPACE as u64, 0, 0],
            2
        )
        .is_ok());
    assert!(r.m.obj_stats().counts.frames > base_frames);
    // Xoá cap TCB **cuối** ⇒ finalise.
    r.m.delete(SlotRef::new(r.c, SLOT_TCB))
        .expect("delete tcb cap");
    assert_eq!(r.m.tcb_vspace(r.tcb).expect("vspace"), 0, "vspace về 0");
    assert_eq!(
        r.m.obj_stats().counts.frames,
        base_frames,
        "Frame của ảnh phải được trả hết khi TCB chết"
    );
    r.m.check_caps().expect("check_caps");
}

#[test]
fn exec_arch_khong_bo_cuc_anh_18() {
    let mut r = rig();
    let mut env = Env::new();
    env.blind = true;
    r.put_elf(
        &mut env,
        SLOT_ELF,
        &elf(EM_RISCV, 0x4000_0000, 0x100, 0x1000, 4 | 1, 0x4000_0000),
    );
    r.put_vspace(&mut env, SLOT_VSPACE);
    assert_eq!(
        r.call(
            &mut env,
            SLOT_TCB,
            [SLOT_ELF as u64, SLOT_VSPACE as u64, 0, 0],
            2
        ),
        Err(KError::NotSupported.id() as u64)
    );
}

// Giữ `invoke`/`CapId`/`ObjId` trong tầm nhìn của rustdoc (liên kết tài liệu ở đầu tệp).
const _: Option<(invoke::InvokeOp, CapId, ObjId)> = None;
