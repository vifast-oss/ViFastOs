// SPDX-License-Identifier: MIT OR Apache-2.0
//! Ảnh **test pager + page cache + FPU** riscv64 (feature `suite-pager`) — **`D2-270` Lối 4**
//! của `KT-417k`: tách **9 TAP** (pager 8 + FPU 1) ra khỏi `ktest-user`.
//!
//! # Vì sao tách (D2-270)
//!
//! Từ `KT-417k`, object layer và core dùng **một** cây `Machine`/Cap (D2-268) ⇒ **một** bảng
//! `MAX_OBJECTS = 256` (pin `size_of::<Machine>() == 179.824 B`). Ảnh `ktest-user` chạy 29 TAP
//! trước (mỗi pha một rig U-mode) để lại ~175 slot object chết nhưng **không** thu hồi được
//! (`D2-267` B2/B3: `ObjId`/`CapId` **không tái dùng**, `spec/abi.toml` `id_reuse="never"`), nên
//! rig pager cần ~95 slot nữa **không vừa**. Lối (4) của Agent 0: **tách ảnh** — boot sạch, bảng
//! object rỗng, giữ nguyên `MAX_OBJECTS`/`ObjId` contract, giữ nguyên từng phép đo/evidence.
//!
//! TAP (9 — ánh xạ cũ→mới: 30..37→1..8, 38→9):
//!
//! 1..8 — **pager + page cache** (`KT-70`/`KT-150`/`KT-157`), nguyên văn 8 TAP cũ 30..37:
//! fault→pager nạp trang · hit không đọc backend · eviction LRU không mất dữ liệu · hai client
//! chia sẻ một trang · page ngoài file trả mã · ca âm quyền/không ghi đè · bất biến
//! `reads==misses` · "giao đúng một lần" theo `(client, va)`.
//! 9 — **FPU/SIMD eager theo TCB** (`KT-418`), nguyên văn TAP 38: hai tác vụ U-mode dấu phẩy
//! động không lẫn thanh ghi.
//!
//! Kết thúc: `# ktest-pager: taps=9 ok=1` + **một** dòng `PANIC:` **có chủ đích** (khuôn
//! `ktest_proc`), để runner kiểm đúng một PANIC.

use core::fmt::Write;

use vifast_core::{Machine, ObjId, ObjType, SlotRef};
use vifast_plat_common::{Platform, PlatformWriter};
use vifast_plat_riscv64::core_bridge;
use vifast_plat_riscv64::mmu;
use vifast_plat_riscv64::user;
use vifast_plat_riscv64::{read_trap_vector, trap_vector, Riscv64Virt};

use crate::ktest_fpu;

static PLATFORM: Riscv64Virt = Riscv64Virt;

/// Rig **tối thiểu** cho pha pager: cspace **32 slot** (rig pager dùng tới `R_CSPACE = 22` và
/// các `R_*` 13..22), Untyped ở slot 0, `SchedControl` slot 1, cap cspace slot 9 — khuôn
/// `build_sys_rig` của `ktest-user` nhưng **không** cần 2 TCB/Endpoint/Reply của pha syscall
/// (pager rig tự dựng TCB/CSpace của 5 tiến trình U-mode của nó).
struct Rig {
    root: ObjId,
    us: SlotRef,
    ctl: SlotRef,
}

fn build_rig(m: &mut Machine, u: ObjId) -> Rig {
    let root = m.add_cnode(32);
    let us = SlotRef::new(root, 0);
    let uc = m.root_cap(u);
    m.put_cap(root, 0, uc).expect("pager rig: cap Untyped");
    let ctl_cap = m
        .retype(us, ObjType::SchedControl, 0, 0)
        .expect("pager rig: SchedControl");
    m.put_cap(root, 1, ctl_cap)
        .expect("pager rig: cap SchedControl");
    let cs = m.root_cap(root);
    m.put_cap(root, 9, cs).expect("pager rig: cap cspace");
    Rig {
        root,
        us,
        ctl: SlotRef::new(root, 1),
    }
}

pub fn run() -> ! {
    PLATFORM.put_str("TAP version 13\n1..1\n");
    PLATFORM.set_trap_vector(trap_vector());
    let stvec = read_trap_vector();
    // Bảng trang + arena/guard trước (mmu::init bật satp); ASID lease rồi object layer — **cùng**
    // thứ tự boot của `ktest-user`/`ktest-proc`.
    let mmu = mmu::init();
    let _tlb = vifast_plat_riscv64::tlb::init();
    let core = core_bridge::init(
        vifast_plat_riscv64::core_bridge::arena_base(),
        core_bridge::CORE_ARENA_BYTES,
    );
    let obj = vifast_plat_riscv64::obj::init();
    if !user::init_syscall_stacks() {
        PLATFORM.put_str("not ok 1 - pager: khong cap duoc stack per-hart\n");
        PLATFORM.put_str("# ktest halt\n");
        PLATFORM.halt(1)
    }
    let rig = core_bridge::with_machine(|m| build_rig(m, core.untyped));
    {
        let mut w = PlatformWriter(&PLATFORM);
        let _ = writeln!(
            w,
            "# pager image: hart={} stvec=0x{:x} direct={} satp=0x{:x} mode={} root=0x{:x} obj_arena=0x{:x}-0x{:x} untyped={} cspace={}",
            PLATFORM.hart_id(),
            stvec,
            (stvec & 0b11 == 0) as u8,
            mmu.satp,
            mmu.satp >> 60,
            mmu.root,
            obj.arena_base,
            obj.arena_end,
            obj.untypeds,
            rig.root
        );
    }
    let mut fails = 0usize;
    // TAP 1..8 — pager + page cache (nguyên văn 8 TAP cũ 30..37, đánh số lại 1..8).
    // TAP 9 — FPU/SIMD eager theo TCB (nguyên văn TAP 38).
    // **`KT-422c`** — 8 TAP pager (`ktest_vfs`) **đã xoá** cùng `vifast-vfs` khỏi
    // `v2/kernel/*/Cargo.toml`; còn TAP **FPU** (KT-418) độc lập, đánh số lại 9 → 1.
    ktest_fpu::fpu_phase(rig.root, rig.us, rig.ctl, obj.untyped0, &mut fails, 1);
    if fails > 0 {
        PLATFORM.put_str("# ktest halt\n");
        PLATFORM.halt(1)
    }
    user::print_stack_evidence();
    PLATFORM.put_str("# ktest-pager: taps=9 ok=1\n");
    // PANIC **có chủ đích** (không phải fault): kết thúc boot sạch với đúng **một** dòng PANIC.
    PLATFORM.put_str("PANIC: KT-418 FPU xong (1 TAP, 0 fail)\n");
    PLATFORM.halt(1)
}
