// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-419e`** (`D2-273` PA (a)) — ảnh **`ktest-irq`** riscv64: **bằng chứng ảnh thật** cho
//! đường cấp thiết bị U-mode mà W9 (`pcidrv`/`nvmesrv`) sẽ dùng.
//!
//! # Vì sao ảnh riêng (D2-109/D2-111, tiền lệ `ktest-pager`/`KT-411b`)
//!
//! Gạch (4b) của `KT-419` ("Device `Untyped` MMIO `UART0` + U-mode đọc `LSR` + ca âm
//! `DEVICE+EXEC ⇒ WxViolation`") cần **một** đường mới: rig kernel cấp `Untyped` **Device** phủ
//! `UART0_BASE` (`0x1000_0000`, 4 KiB) vào CSpace của chương trình U-mode, rồi chính chương trình
//! gọi invocation `Untyped.Retype(Frame, 12)` + `Frame.Map(..., device=true, RW)` + đọc `LSR`.
//! Thêm đường đó vào một ảnh cũ sẽ đổi `.text`/TAP/byte của ảnh ấy ⇒ ảnh riêng, còn 10 ảnh cũ
//! **không đổi một byte** (`suite-irq` chỉ bật khi build ảnh này).
//!
//! # TAP (2 test; tên khớp `expected.txt` + `ktest.sh`)
//!
//! 1. `irq mmio uart lsr` — **U-mode thật** trên QEMU `riscv64`: Device `Untyped` (`UART0`) →
//!    `Untyped.Retype(Frame, 12)` → `Frame.Map(va=0x5000_0000, device=true, RW, user)` → đọc
//!    `LSR` (offset 5) qua `MmioRegion::read_u8` (`KT-420d`) rồi in `# irq mmio: lsr=0x.. tx_empty=1`.
//!    Kernel kiểm **độc lập**: mã thoát 0; chuỗi bằng chứng; **tự tính lại** `lsr & 0x60`; đi lại
//!    **PTE thật** của VSpace tại `0x5000_0000` (leaf, `U=1`, PA = `0x1000_0000`); cap `Frame` ở
//!    khe 2 có `pa = UART0`, `size_bits = 12`, `mapped_device = 1`; bộ đếm invocation
//!    (`retype≥1`, `map≥2`, `unmap≥1`, `denied=0`).
//! 2. `irq mmio wx ca am` — cùng **một** `Frame`, VA `0x5000_1000`: `Frame.Map` với
//!    `device=true, exec=true` trả đúng **`WxViolation (4)`**; `atomic=1` ⇔ lần `Map` thử lại trên
//!    **cùng VA** với cờ hợp lệ trả `0` (nếu ca âm đã cài PTE thì phải `AlreadyMapped`) **và**
//!    kernel đi lại PTE thấy **không map**.
//!
//! Mọi dòng `# irq:` in từ **biến đo** (D2-102); không `unwrap`; không `unsafe` trong tệp này
//! (MMIO/physmap nằm ở `kernel/vifast-plat-riscv64`).
use core::fmt::Write;

use vifast_core::vm::WalkInfo;
use vifast_core::{CapId, Machine, ObjId, ObjType, SlotRef};
use vifast_plat_common::{Platform, PlatformWriter};
use vifast_plat_riscv64::arch_vm::KernelRootArchVm;
use vifast_plat_riscv64::core_bridge;
use vifast_plat_riscv64::user::{self, LoadedInit};
use vifast_plat_riscv64::{read_trap_vector, trap_vector, Riscv64Virt};
use vifast_pte::sv39::PTE_USER;

static PLATFORM: Riscv64Virt = Riscv64Virt;

/// `irq_mmio.elf` — chương trình U-mode do `build.rs` sinh ở nhánh `SUITE_IRQ` (`KT-419e`).
static IRQ_MMIO_ELF: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/irq_mmio.elf"));

// ---------------------------------------------------------------------------------------------
// Hợp đồng với chương trình U-mode (`v2/user/programs/irq_mmio.rs`) — **một** nguồn hằng cho cả
// hai phía: rig dựng đúng các khe này, chương trình gọi đúng các khe này.
// ---------------------------------------------------------------------------------------------

/// PA của `UART0` (ns16550a) trên `-machine virt` (QEMU).
const UART0_BASE: u64 = 0x1000_0000;
/// Cỡ arena/cửa sổ Device `Untyped` cấp cho chương trình (một khung 4 KiB).
const DEVICE_BYTES: u32 = 4096;

/// Khe CSpace của chương trình: cap `Untyped` **Device** (được gọi) — cùng khe **0** mà
/// `ktest_con`/`ktest_user` đặt cap `Untyped` gốc của rig.
const SLOT_DEVICE_UNTYPED: usize = 0;
/// Khe CSpace: cap `VSpace` của **chính chương trình** (`MR0` của `Frame.Map`).
const SLOT_VSPACE: usize = 1;
/// Khe CSpace: **trống** — đích của `Untyped.Retype` (Frame do chương trình tự tạo).
const SLOT_FRAME: usize = 2;
/// Số slot CSpace của chương trình.
const CNODE_SLOTS: usize = 16;

/// VA chương trình map thiết bị (root index 1 của Sv39, ngoài mọi segment/stack/IPC buffer).
const MMIO_VA: u64 = 0x5000_0000;
/// VA ca âm `DEVICE+EXEC` — khác VA trên ⇒ lỗi phải là `WxViolation`, không phải `AlreadyMapped`.
const MMIO_NEG_VA: u64 = 0x5000_1000;
/// Cỡ cửa sổ MMIO (khung 4 KiB).
const MMIO_BYTES: usize = 4096;

/// Bit `PTE_USER` của lá — U-mode phải chạm được (đi lại PTE thật, không tin lời khai).
const LSR_TX_EMPTY: u8 = 0x60;

// Khe CNode **phía kernel** (rig) — chương trình U-mode không thấy các cap này.
const K_UNTYPED: usize = 0;
const K_CTL: usize = 1;
const K_SC: usize = 2;
const K_TCB: usize = 3;
const K_CSPACE: usize = 4;

/// Rig kernel của ảnh: CSpace chương trình + TCB đã `Ready` + cap Device `Untyped`.
struct Rig {
    /// CNode CSpace của chương trình U-mode (3 cap đúng hợp đồng `irq_mmio.rs`).
    root: ObjId,
    /// Object `Tcb` của chương trình (đã `Ready`; `bind_core_tcb` để syscall tìm thấy).
    tcb: ObjId,
    /// Object `Untyped` **Device** phủ `UART0` — nguồn của `Frame` mà U-mode tự `Retype`.
    device: ObjId,
}

fn put(ok: bool, number: usize, name: &str, fails: &mut usize, why: &str) {
    let mut w = PlatformWriter(&PLATFORM);
    if ok {
        let _ = writeln!(w, "ok {number} - {name}");
    } else {
        let _ = writeln!(w, "not ok {number} - {name}: {why}");
        *fails += 1;
    }
}

/// Dựng **một** CSpace cho chương trình + TCB `Ready` + cap `Untyped` Device `UART0`.
///
/// Không đụng `Machine` struct/pin: chỉ dùng API công khai (`add_cnode`, `add_vm_untyped`,
/// `put_cap`, `retype`, `tcb_configure`, `start_tcb`, …) — cùng khuôn `ktest_con::build_core_rig`.
fn build_rig(m: &mut Machine, core_untyped: ObjId, vspace: CapId) -> Rig {
    let root = m.add_cnode(CNODE_SLOTS);
    let kernel = m.add_cnode(CNODE_SLOTS);
    // Cap `Untyped` **Device**: arena nhãn = PA `UART0` (bookkeeping), cửa sổ PA = `UART0_BASE`
    // ⇒ `Frame.pa = 0x1000_0000 + off`. Chỉ ảnh này dựng ⇒ ảnh khác không đổi byte.
    let device = m
        .add_vm_untyped(UART0_BASE, DEVICE_BYTES, UART0_BASE)
        .expect("KT-419e: add_vm_untyped device UART0");
    m.put_cap(root, SLOT_DEVICE_UNTYPED, device)
        .expect("KT-419e: cap Untyped device vào khe 0");
    // Cap VSpace của chương trình — chính VSpace loader dựng cho `irq_mmio.elf`; U-mode tự map
    // Frame thiết bị vào nó (`Frame.Map` MR0). Cap còn `RIGHTS_ALL` (WRITE) từ `retype`.
    m.put_cap(root, SLOT_VSPACE, vspace)
        .expect("KT-419e: cap VSpace vào khe 1");
    // Khe 2 **để trống** — đích của `Untyped.Retype` do U-mode gọi.
    // CNode phía kernel: cap `Untyped` gốc của core để retype TCB/SC/ctl (không lộ cho U-mode).
    let core_cap = m.root_cap(core_untyped);
    m.put_cap(kernel, K_UNTYPED, core_cap)
        .expect("KT-419e: cap Untyped gốc (rig)");
    let us = SlotRef::new(kernel, K_UNTYPED);
    let ctl = m
        .retype(us, ObjType::SchedControl, 0, 0)
        .expect("KT-419e: SchedControl");
    let sc = m
        .retype(us, ObjType::SchedContext, 0, 0)
        .expect("KT-419e: SchedContext");
    let tcb_cap = m.retype(us, ObjType::Tcb, 0, 0).expect("KT-419e: Tcb");
    m.put_cap(kernel, K_CTL, ctl).expect("KT-419e: cap ctl");
    m.put_cap(kernel, K_SC, sc).expect("KT-419e: cap SC");
    m.put_cap(kernel, K_TCB, tcb_cap).expect("KT-419e: cap TCB");
    let cspace_cap = m.root_cap(root);
    m.put_cap(kernel, K_CSPACE, cspace_cap)
        .expect("KT-419e: cap CSpace chương trình");
    m.tcb_configure(
        SlotRef::new(kernel, K_TCB),
        Some(SlotRef::new(kernel, K_CSPACE)),
    )
    .expect("KT-419e: tcb cspace");
    m.sched_control_configure(
        SlotRef::new(kernel, K_CTL),
        SlotRef::new(kernel, K_SC),
        1_000,
        10_000,
    )
    .expect("KT-419e: SC configure");
    m.set_sched_params(
        SlotRef::new(kernel, K_TCB),
        Some(SlotRef::new(kernel, K_SC)),
    )
    .expect("KT-419e: sched params");
    m.tcb_set_priority(SlotRef::new(kernel, K_TCB), 3, 10)
        .expect("KT-419e: priority");
    let tcb = m.cap_obj(tcb_cap).expect("KT-419e: obj TCB");
    m.start_tcb(tcb).expect("KT-419e: TCB Ready");
    let device_obj = m.cap_obj(device).expect("KT-419e: obj Untyped device");
    Rig {
        root,
        tcb,
        device: device_obj,
    }
}

/// `LSR` mà chương trình U-mode in ra — đọc từ **bộ đệm capture** của syscall `DebugPutStr`
/// (kernel không tin lời khai: tự tính lại `lsr & 0x60`).
fn captured_lsr() -> Option<u8> {
    let mut buf = [0u8; 1024];
    let len = user::captured_prefix(0, &mut buf);
    let needle = b"# irq mmio: lsr=0x";
    let mut at = 0usize;
    while at + needle.len() <= len {
        if &buf[at..at + needle.len()] == needle {
            let mut index = at + needle.len();
            let mut value: u32 = 0;
            let mut digits = 0usize;
            while index < len {
                let digit = match buf[index] {
                    b'0'..=b'9' => buf[index] - b'0',
                    b'a'..=b'f' => buf[index] - b'a' + 10,
                    _ => break,
                };
                value = value.saturating_mul(16).saturating_add(u32::from(digit));
                digits += 1;
                index += 1;
            }
            if digits > 0 && value <= u32::from(u8::MAX) {
                return Some(value as u8);
            }
            return None;
        }
        at += 1;
    }
    None
}

/// Ảnh chụp kiểm chứng **độc lập** của kernel sau khi chương trình thoát (một lượt `with_machine`).
struct Proof {
    pte_valid: bool,
    pte_leaf: bool,
    pte_phys: u64,
    pte_user: bool,
    frame_pa: u64,
    frame_bits: u8,
    frame_device: u16,
    neg_valid: bool,
    objmem: bool,
    caps: bool,
}

pub fn run() -> ! {
    PLATFORM.put_str("TAP version 13\n1..2\n");
    PLATFORM.set_trap_vector(trap_vector());
    let stvec = read_trap_vector();
    let mmu = vifast_plat_riscv64::mmu::init();
    let _tlb = vifast_plat_riscv64::tlb::init();
    let core = core_bridge::init(
        vifast_plat_riscv64::core_bridge::arena_base(),
        vifast_plat_riscv64::core_bridge::CORE_ARENA_BYTES,
    );
    let obj = vifast_plat_riscv64::obj::init();
    if !user::init_syscall_stacks() {
        PLATFORM.put_str("not ok 1 - irq mmio uart lsr: khong cap duoc stack per-hart\n");
        PLATFORM.put_str("# ktest halt\n");
        PLATFORM.halt(1)
    }
    let loaded: LoadedInit = match user::load_init_slot(IRQ_MMIO_ELF, obj.untyped0, 0) {
        Ok(loaded) => loaded,
        Err(error) => {
            let mut w = PlatformWriter(&PLATFORM);
            let _ = writeln!(
                w,
                "not ok 1 - irq mmio uart lsr: nap ELF kind={} ({:?})",
                error.name(),
                error
            );
            PLATFORM.put_str("# ktest halt\n");
            PLATFORM.halt(1)
        }
    };
    let rig = core_bridge::with_machine(|m| build_rig(m, core.untyped, loaded.vspace));
    user::bind_core_tcb(rig.tcb);
    {
        let mut w = PlatformWriter(&PLATFORM);
        let _ = writeln!(
            w,
            "# irq image: hart={} stvec=0x{:x} direct={} satp=0x{:x} mode={} root=0x{:x} \
             core_untyped={} obj_untypeds={} device_untyped={} device_pa=0x{:x} \
             device_bytes={} tcb={} cspace={} elf={}",
            PLATFORM.hart_id(),
            stvec,
            (stvec & 0b11 == 0) as u8,
            mmu.satp,
            mmu.satp >> 60,
            mmu.root,
            core.untyped,
            obj.untypeds,
            rig.device,
            UART0_BASE,
            DEVICE_BYTES,
            rig.tcb,
            rig.root,
            IRQ_MMIO_ELF.len()
        );
    }

    // ---------------------------------------------------------------- chạy chương trình U-mode
    user::set_active_slot(0);
    user::capture_begin();
    let stop = user::enter(&loaded, 0);
    user::capture_end();
    let (entered, exit_code) = match &stop {
        Ok(snapshot) => (true, snapshot.exit_code),
        Err(error) => {
            let mut w = PlatformWriter(&PLATFORM);
            let _ = writeln!(
                w,
                "# irq load: vao U-mode that bai kind={} ({:?})",
                error.name(),
                error
            );
            (false, u64::MAX)
        }
    };

    // ---------------------------------------------------------------- bằng chứng độc lập
    let proof = core_bridge::with_machine(|m| {
        let arch = KernelRootArchVm::new();
        let walk = m.vm_walk(&arch, loaded.vspace, MMIO_VA).ok();
        let neg = m.vm_walk(&arch, loaded.vspace, MMIO_NEG_VA).ok();
        let frame = m.cap_at(rig.root, SLOT_FRAME).ok();
        let pte = walk.unwrap_or(WalkInfo {
            valid: false,
            leaf: false,
            level: 0,
            phys: 0,
            raw: 0,
        });
        Proof {
            pte_valid: pte.valid,
            pte_leaf: pte.leaf,
            pte_phys: pte.phys,
            pte_user: pte.raw & PTE_USER != 0,
            frame_pa: frame.and_then(|c| m.frame_pa(c).ok()).unwrap_or(0),
            frame_bits: frame.and_then(|c| m.frame_size_bits(c).ok()).unwrap_or(0),
            frame_device: frame.and_then(|c| m.frame_device(c).ok()).unwrap_or(0),
            neg_valid: neg
                .unwrap_or(WalkInfo {
                    valid: false,
                    leaf: false,
                    level: 0,
                    phys: 0,
                    raw: 0,
                })
                .valid,
            objmem: m.check_objmem().is_ok(),
            caps: m.check_caps().is_ok(),
        }
    });
    let stats = vifast_core::invoke::stats();
    let lsr = captured_lsr();
    {
        let mut w = PlatformWriter(&PLATFORM);
        let _ = writeln!(
            w,
            "# irq pte: va=0x{:x} pa=0x{:x} leaf={} u={} frame_pa=0x{:x} size={} device={}",
            MMIO_VA,
            proof.pte_phys,
            u8::from(proof.pte_leaf),
            u8::from(proof.pte_user),
            proof.frame_pa,
            proof.frame_bits,
            proof.frame_device
        );
        let _ = writeln!(
            w,
            "# irq pte neg: va=0x{:x} walk={} ok={}",
            MMIO_NEG_VA,
            u8::from(proof.neg_valid),
            u8::from(!proof.neg_valid)
        );
        let _ = writeln!(
            w,
            "# irq stats: retype={} map={} unmap={} denied={}",
            stats.retype, stats.map, stats.unmap, stats.denied
        );
        let _ = writeln!(
            w,
            "# irq u: enter={} exit={} lsr=0x{:02x} objmem={} caps={}",
            u8::from(entered),
            exit_code as i64,
            lsr.unwrap_or(0),
            u8::from(proof.objmem),
            u8::from(proof.caps)
        );
    }

    // ---------------------------------------------------------------- TAP 1: LSR đó thật
    let lsr_ok = lsr.is_some_and(|value| value & LSR_TX_EMPTY != 0);
    let ok1 = entered
        && exit_code == 0
        && user::captured_contains(0, b"# irq mmio: retype err=0 slot=2")
        && user::captured_contains(0, b"# irq mmio: map err=0 va=0x50000000")
        && user::captured_contains(0, b"tx_empty=1")
        && user::captured_contains(0, b"# irq mmio: done ok=1")
        && lsr_ok
        && proof.pte_valid
        && proof.pte_leaf
        && proof.pte_phys == UART0_BASE
        && proof.pte_user
        && proof.frame_pa == UART0_BASE
        && proof.frame_bits == 12
        && proof.frame_device == 1
        && stats.retype >= 1
        && stats.map >= 2
        && stats.unmap >= 1
        && stats.denied == 0
        && proof.objmem
        && proof.caps;
    // ---------------------------------------------------------------- TAP 2: ca âm WxViolation
    let ok2 = entered
        && exit_code == 0
        && user::captured_contains(0, b"# irq mmio neg: wx=4 atomic=1")
        && !proof.neg_valid;
    let mut fails = 0usize;
    put(
        ok1,
        1,
        "irq mmio uart lsr",
        &mut fails,
        "device untyped/retype/map/PTE/LSR sai",
    );
    put(
        ok2,
        2,
        "irq mmio wx ca am",
        &mut fails,
        "WxViolation khong dung 4 hoac PTE ca am con",
    );
    {
        let mut w = PlatformWriter(&PLATFORM);
        let _ = writeln!(
            w,
            "# irq done: taps=2 fails={} ok={} mmio_bytes={}",
            fails,
            u8::from(fails == 0),
            MMIO_BYTES
        );
    }
    let mut w = PlatformWriter(&PLATFORM);
    let _ = writeln!(
        w,
        "PANIC: KT-419e irq mmio UART0 xong (2 TAP, {fails} fail)"
    );
    PLATFORM.halt(0)
}
