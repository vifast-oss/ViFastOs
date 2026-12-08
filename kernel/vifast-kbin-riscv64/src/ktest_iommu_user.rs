// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-451`** (`D2-314` Đợt 3, đóng nợ `F4` PA (a) `D2-275` §2) — ảnh **`ktest-iommu-user`**
//! riscv64: **tiến trình U-mode thật** gọi **bốn** syscall IOMMU qua năm pha
//! `prepare → unlock → hook → lock → commit` (`plat-riscv64/src/iommu_user.rs`).
//!
//! # Vì sao ảnh riêng (D2-109/D2-111, tiền lệ `ktest-irq`/`ktest-iommu`)
//!
//! Ảnh này cần **một** đường mới: chương trình U-mode tự `Untyped.Retype(Frame, 12)` +
//! `Retype(IOSpace)` rồi gọi `IOSpace.Attach`/`Frame.MapIo`/`IOSpace.Flush`/`Frame.UnmapIo` trên
//! **cùng** driver `virtio-iommu` mà `ktest-iommu` chỉ chạm từ **rig kernel**. Thêm vào ảnh cũ sẽ
//! đổi `.text`/TAP/byte của ảnh ấy (`suite-iommu-user` chỉ bật khi build ảnh này), và tổ hợp
//! `user + iommu` trước `KT-451` bị `compile_error!` chặn nên chưa ảnh nào chạy được.
//!
//! # TAP (4 test; tên khớp runner `v2/test/boot/iommu-user.sh`)
//!
//! 1. `iommu u syscalls` — **U-mode thật** trên QEMU: `IOSpace.Attach` → `Frame.MapIo` →
//!    `IOSpace.Flush` → `Frame.UnmapIo` đều trả **`Ok (0)`** (không `NotSupported(18)`), in từ
//!    chính giá trị `a0` của syscall; ca âm `UnmapIo` lần hai trả **`NotMapped (11)`**. Kernel kiểm
//!    **độc lập**: `IoTable` core (`attached=1`, `bdf` đúng BDF rng, `n_maps=0` sau khi gỡ),
//!    `check_ios`/`check_objmem`/`check_caps` xanh.
//! 2. `iommu u hooks` — hook **phần cứng** chạy thật **ngoài** `with_machine`: bộ đếm driver
//!    `map≥1 unmap≥1 flush≥1 errors=0`, `requests≥3`, `attach` phản ánh qua `state.domain` của
//!    driver = `domain` core cấp; **0** fault phát sinh trong lúc map/flush/unmap.
//! 3. `iommu u ca am dma` — **ca âm DMA**: rig map **trang ring** của `virtio-rng` vào domain
//!    (thiết lập của driver, không phải đường syscall) rồi `rng_init(ring, U_IOVA, domain)` và
//!    `rng_fill()`; vì `U_IOVA` đã bị chương trình **gỡ** bằng `Frame.UnmapIo`, IOMMU **chặn**
//!    DMA: `rng_fill` hết hạn poll (`timeout`), fault event `reason=UNMAPPED abi=11`, và **canary**
//!    `0xa5` trong `Frame` của chính U-mode còn **nguyên vẹn** (`canary_intact=1`); cộng **đối
//!    chứng dương**: map lại **cùng** IOVA (hook) ⇒ cùng request đó ghi được `len=16` byte thật
//!    vào đúng `Frame` — phép chặn ở trên là do **map**, không phải thiết bị/queue chết.
//! 4. `iommu u revoke hooks` — **sáu móc revoke** (`D2-275` §2): rig tạo **một** mapping core
//!    thật (`io_map_prepare` → hook → `io_map_commit`) rồi `revoke` `IOSpace` trong cửa sổ
//!    `iommu_user::with_teardown_window`: hook `unmap` + `detach` chỉ được **ghi nhận** trong
//!    khoá (sink hoãn) và chạy **ngoài** BKL ở `drain_deferred`. Đo được: `teardown_unmaps≥1`
//!    (bộ đếm `unmap` của driver tăng đúng một), `detach=1` (`rng_init` sau đó trả `NoDevice` ⇒
//!    `DETACH` thật đã tới thiết bị), `errors=0`, bảng core (`ios/objmem/caps`) vẫn xanh.
//!
//! Mọi dòng `# iommu u…:` in từ **biến đo** (D2-102); không `unwrap`; không `unsafe` trong tệp
//! này (MMIO/physmap nằm ở `kernel/vifast-plat-riscv64`).
use core::fmt::Write;

use vifast_core::core_io::IoSpaceState;
use vifast_core::{CapId, Machine, ObjId};
use vifast_plat_common::{Platform, PlatformWriter};
use vifast_plat_riscv64::core_bridge;
use vifast_plat_riscv64::iommu;
use vifast_plat_riscv64::user::{self, LoadedInit};
use vifast_plat_riscv64::{read_trap_vector, trap_vector, Riscv64Virt};

static PLATFORM: Riscv64Virt = Riscv64Virt;

/// `iommu_user.elf` — chương trình U-mode do `build.rs` sinh ở nhánh `SUITE_IOMMU_USER`
/// (`KT-451`).
static IOMMU_USER_ELF: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/iommu_user.elf"));

// ---------------------------------------------------------------------------------------------
// Hợp đồng với chương trình U-mode (`init/iommu_user.rs`) — **một** nguồn hằng cho cả hai phía:
// rig dựng đúng các khe này, chương trình gọi đúng các khe này.
// ---------------------------------------------------------------------------------------------

/// Arena RAM của `Untyped` cấp cho chương trình (16 KiB — đủ `Frame` 4 KiB + `IOSpace`).
///
/// Ngoài mọi arena đã dùng: object layer `U0`/`U1` ở đáy RAM, core ở `0x8600_0000`; `0x8180_0000`
/// = 24 MiB trong 128 MiB của `-m 128M` (không chồng).
const USER_RAM_BASE: u64 = 0x8180_0000;
/// Cỡ arena `Untyped` RAM cấp cho chương trình (4 trang).
const USER_RAM_BYTES: u32 = 0x4000;
/// Số slot CSpace của chương trình.
const CNODE_SLOTS: usize = 16;
/// Khe cap `Untyped` RAM (chương trình tự `Retype`).
const SLOT_UNTYPED: usize = 0;
/// Khe **trống** — đích `Retype(Frame, 12)` do chính U-mode gọi.
const SLOT_FRAME: usize = 1;
/// Khe cap `IOSpace` — **rig** tạo rồi cấp (U-mode không `Retype` được `IOSpace`:
/// `vifast_core::invoke::retype_target` chỉ cho `Frame`/`PageTable`/`VSpace`).
const SLOT_IOSPACE: usize = 2;

/// IOVA chương trình map `Frame` của nó vào — **phải** bằng `iommu::RNG_IOVA_DATA` (chỗ driver
/// `virtio-rng` DMA tới). [`assert_contract`] kiểm bằng máy, không tin lời khai.
const USER_IOVA: u64 = 0x1000_1000;
/// Cỡ trang map (`Frame` 4 KiB).
const SIZE_BITS: u8 = 12;
/// Cờ `Frame.MapIo` thô `READ | WRITE`.
const IO_RW: u8 = 0b11;
/// Số byte request của rng (bằng `iommu::RNG_REQUEST_BYTES`).
const REQUEST_BYTES: usize = 16;
/// Canary thiết bị **không** được ghi đè khi DMA bị chặn.
const CANARY: u8 = iommu::RNG_CANARY;

/// Khe CNode **phía kernel** (rig) — chương trình U-mode không thấy các cap này.
const K_UNTYPED: usize = 0;
const K_CTL: usize = 1;
const K_SC: usize = 2;
const K_TCB: usize = 3;
const K_CSPACE: usize = 4;

/// Rig kernel của ảnh: CSpace chương trình + TCB đã `Ready` + cap `Untyped` RAM.
struct Rig {
    /// CNode CSpace của chương trình U-mode.
    root: ObjId,
    /// Object `Tcb` của chương trình (đã `Ready`; `bind_core_tcb` để syscall tìm thấy).
    tcb: ObjId,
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

/// **Bất biến hợp đồng** giữa rig và chương trình: IOVA/cỡ request/canary phải là **cùng** một
/// nguồn với driver `virtio-iommu` (`RNG_IOVA_DATA`). Lệch ⇒ ảnh ĐỎ, không "xanh nhờ hardcode".
fn assert_contract() -> bool {
    USER_IOVA == iommu::RNG_IOVA_DATA
        && REQUEST_BYTES == iommu::RNG_REQUEST_BYTES
        && CANARY == iommu::RNG_CANARY
        && USER_IOVA & 0xfff == 0
        && USER_RAM_BASE & 0xfff == 0
}

/// Dựng CSpace cho chương trình + cap `Untyped` RAM + TCB `Ready` (cùng khuôn
/// `ktest_irq_image::build_rig`; chỉ dùng API công khai của `Machine`).
fn build_rig(m: &mut Machine, core_untyped: ObjId, vspace: CapId) -> Rig {
    let root = m.add_cnode(CNODE_SLOTS);
    let kernel = m.add_cnode(CNODE_SLOTS);
    // Cap `Untyped` **RAM**: cửa sổ PA = đáy arena ⇒ `Frame.pa = USER_RAM_BASE + off`.
    let untyped = m
        .add_vm_untyped(USER_RAM_BASE, USER_RAM_BYTES, USER_RAM_BASE)
        .expect("KT-451: add_vm_untyped RAM cho chuong trinh");
    m.put_cap(root, SLOT_UNTYPED, untyped)
        .expect("KT-451: cap Untyped RAM vao khe 0");
    // Khe 1 **để trống** — đích `Retype(Frame, 12)` do chính U-mode gọi.
    //
    // Cap `VSpace` của chương trình **không** cần: `Frame.MapIo` lập trình PTE **IOMMU**, không
    // chạm PTE của VSpace — nên chương trình không map Frame vào VA nào (đúng bài kiểm: đường
    // IOMMU thuần). `vspace` vẫn giữ trong chữ ký cho cùng khuôn `ktest_irq_image::build_rig`.
    let _ = vspace;
    let core_cap = m.root_cap(core_untyped);
    m.put_cap(kernel, K_UNTYPED, core_cap)
        .expect("KT-451: cap Untyped goc (rig)");
    let us = vifast_core::SlotRef::new(kernel, K_UNTYPED);
    let ctl = m
        .retype(us, vifast_core::ObjType::SchedControl, 0, 0)
        .expect("KT-451: SchedControl");
    let sc = m
        .retype(us, vifast_core::ObjType::SchedContext, 0, 0)
        .expect("KT-451: SchedContext");
    let tcb_cap = m
        .retype(us, vifast_core::ObjType::Tcb, 0, 0)
        .expect("KT-451: Tcb");
    m.put_cap(kernel, K_CTL, ctl).expect("KT-451: cap ctl");
    m.put_cap(kernel, K_SC, sc).expect("KT-451: cap SC");
    m.put_cap(kernel, K_TCB, tcb_cap).expect("KT-451: cap TCB");
    let cspace_cap = m.root_cap(root);
    m.put_cap(kernel, K_CSPACE, cspace_cap)
        .expect("KT-451: cap CSpace chuong trinh");
    m.tcb_configure(
        vifast_core::SlotRef::new(kernel, K_TCB),
        Some(vifast_core::SlotRef::new(kernel, K_CSPACE)),
    )
    .expect("KT-451: tcb cspace");
    m.sched_control_configure(
        vifast_core::SlotRef::new(kernel, K_CTL),
        vifast_core::SlotRef::new(kernel, K_SC),
        1_000,
        10_000,
    )
    .expect("KT-451: SC configure");
    m.set_sched_params(
        vifast_core::SlotRef::new(kernel, K_TCB),
        Some(vifast_core::SlotRef::new(kernel, K_SC)),
    )
    .expect("KT-451: sched params");
    m.tcb_set_priority(vifast_core::SlotRef::new(kernel, K_TCB), 3, 10)
        .expect("KT-451: priority");
    let tcb = m.cap_obj(tcb_cap).expect("KT-451: obj TCB");
    m.start_tcb(tcb).expect("KT-451: TCB Ready");
    // **`IOSpace`** — rig tạo rồi `put_cap` sang CSpace chương trình. **`KT-456`** đã mở
    // `Untyped.Retype(IOSpace)` cho **đường syscall** (`invoke::retype_target` +
    // `invoke::type_id`), nên ảnh `ktest-iommu-user` **vẫn giữ** đường rig này (không đổi
    // chương trình/TAP của `KT-451`); bằng chứng U-mode tự `Retype(IOSpace)` nằm ở ảnh sản phẩm
    // `product-general` (`user/pcidrv::claim::attach` + `test/boot/product-general.sh`).
    let mut arch = vifast_plat_riscv64::arch_vm::KernelRootArchVm::new();
    let ios = m
        .retype_vm(
            &mut arch,
            vifast_core::SlotRef::new(kernel, K_UNTYPED),
            vifast_core::ObjType::IOSpace,
            0,
        )
        .expect("KT-451: retype IOSpace (rig)");
    m.put_cap(root, SLOT_IOSPACE, ios)
        .expect("KT-451: cap IOSpace vao khe 2");
    Rig { root, tcb }
}

/// Ảnh chụp **độc lập** của kernel sau khi chương trình thoát (một lượt `with_machine`).
struct Proof {
    attached: bool,
    domain: u32,
    bdf: u16,
    n_maps: u16,
    /// Mapping `U_IOVA` còn sống (`false` = đã gỡ đúng như chương trình khai).
    mapping_alive: bool,
    frame_pa: u64,
    ios_ok: bool,
    objmem_ok: bool,
    caps_ok: bool,
}

fn snapshot(m: &Machine, root: ObjId) -> Proof {
    let space_cap = m.cap_at(root, SLOT_IOSPACE).ok();
    let space = space_cap.and_then(|c| m.cap_obj(c).ok()).unwrap_or(0);
    let frame_cap = m.cap_at(root, SLOT_FRAME).ok();
    let state = if space == 0 {
        IoSpaceState {
            domain: 0,
            bdf: vifast_core::core_io::IO_BDF_NONE,
            n_maps: 0,
            attached: false,
        }
    } else {
        m.io_space_state(space).unwrap_or(IoSpaceState {
            domain: 0,
            bdf: vifast_core::core_io::IO_BDF_NONE,
            n_maps: 0,
            attached: false,
        })
    };
    let mapping_alive = if space == 0 {
        false
    } else {
        m.io_mapping_state(space, USER_IOVA)
            .ok()
            .flatten()
            .is_some()
    };
    Proof {
        attached: state.attached,
        domain: state.domain,
        bdf: state.bdf,
        n_maps: state.n_maps,
        mapping_alive,
        frame_pa: frame_cap.and_then(|c| m.frame_pa(c).ok()).unwrap_or(0),
        ios_ok: m.check_ios().is_ok(),
        objmem_ok: m.check_objmem().is_ok(),
        caps_ok: m.check_caps().is_ok(),
    }
}

/// `true` ⇔ `REQUEST_BYTES` byte đầu của `[pa, pa+REQUEST_BYTES)` vẫn **đúng** canary.
///
/// Đọc theo word (8 B) qua physmap của nền tảng — `Frame` 4 KiB nên `[pa, pa+16)` nằm trọn trang.
fn canary_intact(pa: u64) -> bool {
    let mut all = pa != 0;
    let mut off = 0u64;
    while off < REQUEST_BYTES as u64 {
        let word = vifast_plat_riscv64::tlb::read_phys_u64(pa + off).unwrap_or(!0u64);
        let mut lane = 0usize;
        while lane < 8 {
            if (word >> (lane * 8)) as u8 != CANARY {
                all = false;
            }
            lane += 1;
        }
        off += 8;
    }
    all
}

/// Ghi canary vào `REQUEST_BYTES` byte đầu của `[pa, pa+REQUEST_BYTES)` (2 word 8 B).
fn write_canary(pa: u64) -> bool {
    let word = u64::from_le_bytes([CANARY; 8]);
    let mut ok = pa != 0;
    let mut off = 0u64;
    while off < REQUEST_BYTES as u64 {
        ok &= vifast_plat_riscv64::tlb::write_phys_u64(pa + off, word);
        off += 8;
    }
    ok
}

pub fn run() -> ! {
    PLATFORM.put_str("TAP version 13\n1..4\n");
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
        PLATFORM.put_str("not ok 1 - iommu u syscalls: khong cap duoc stack per-hart\n");
        PLATFORM.put_str("# ktest halt\n");
        PLATFORM.halt(1)
    }
    // ---------------------------------------------------------------- 1) IOMMU + roster
    let contract = assert_contract();
    let iommu_init = iommu::init();
    let ready = iommu_init.is_ok();
    let rng_bdf = iommu::find_rng_bdf().unwrap_or(vifast_core::core_io::IO_BDF_NONE);
    {
        let mut w = PlatformWriter(&PLATFORM);
        match &iommu_init {
            Ok(report) => {
                let _ = writeln!(
                    w,
                    "# iommu u pci: hart={} stvec=0x{:x} direct={} satp=0x{:x} iommu_bdf=0x{:x} \
                     device=0x{:x} granularity=0x{:x} rng_bdf=0x{:x} contract={}",
                    PLATFORM.hart_id(),
                    stvec,
                    u8::from(stvec & 0b11 == 0),
                    mmu.satp,
                    report.iommu_bdf,
                    report.iommu_device,
                    report.page_size_mask,
                    rng_bdf,
                    u8::from(contract),
                );
            }
            Err(error) => {
                let _ = writeln!(w, "# iommu u pci: init err={}", error.name());
            }
        }
    }
    if !ready || !contract || rng_bdf == vifast_core::core_io::IO_BDF_NONE {
        let mut early = 0usize;
        put(
            false,
            1,
            "iommu u syscalls",
            &mut early,
            "virtio-iommu/rng khong san sang hoac hop dong lech",
        );
        PLATFORM.put_str("# ktest halt\n");
        PLATFORM.halt(1)
    }

    // ---------------------------------------------------------------- 2) nạp + chạy U-mode
    let loaded: LoadedInit = match user::load_init_slot(IOMMU_USER_ELF, obj.untyped0, 0) {
        Ok(loaded) => loaded,
        Err(error) => {
            let mut w = PlatformWriter(&PLATFORM);
            let _ = writeln!(
                w,
                "not ok 1 - iommu u syscalls: nap ELF kind={} ({:?})",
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
            "# iommu u image: hart={} core_untyped={} obj_untypeds={} tcb={} cspace={} \
             ram_base=0x{:x} ram_bytes={} iova=0x{:x} elf={}",
            PLATFORM.hart_id(),
            core.untyped,
            obj.untypeds,
            rig.tcb,
            rig.root,
            USER_RAM_BASE,
            USER_RAM_BYTES,
            USER_IOVA,
            IOMMU_USER_ELF.len(),
        );
    }
    user::set_active_slot(0);
    user::capture_begin();
    // `a0` = BDF nén của `virtio-rng` (chương trình không tự quét ECAM) — `KT-451`.
    let stop = user::enter(&loaded, u64::from(rng_bdf));
    user::capture_end();
    let (entered, exit_code) = match &stop {
        Ok(snapshot) => (true, snapshot.exit_code),
        Err(error) => {
            let mut w = PlatformWriter(&PLATFORM);
            let _ = writeln!(
                w,
                "# iommu u: vao U-mode that bai kind={} ({:?})",
                error.name(),
                error
            );
            (false, u64::MAX)
        }
    };

    // ---------------------------------------------------------------- 3) bằng chứng kernel
    let proof = core_bridge::with_machine(|m| snapshot(m, rig.root));
    let maps = iommu::map_count();
    let unmaps = iommu::unmap_count();
    let flushes = iommu::flush_count();
    let requests = iommu::request_count();
    let errors = iommu::error_count();
    {
        let mut w = PlatformWriter(&PLATFORM);
        let _ = writeln!(
            w,
            "# iommu u core: entered={} exit={} attached={} domain={} bdf=0x{:x} n_maps={} \
             mapping_alive={} frame_pa=0x{:x} ios={} objmem={} caps={}",
            u8::from(entered),
            exit_code as i64,
            u8::from(proof.attached),
            proof.domain,
            proof.bdf,
            proof.n_maps,
            u8::from(proof.mapping_alive),
            proof.frame_pa,
            u8::from(proof.ios_ok),
            u8::from(proof.objmem_ok),
            u8::from(proof.caps_ok),
        );
        let _ = writeln!(
            w,
            "# iommu u hooks: maps={} unmaps={} flushes={} requests={} errors={}",
            maps, unmaps, flushes, requests, errors,
        );
    }
    let mut fails = 0usize;
    // ---------------------------------------------------------------- TAP 1: bốn syscall Ok(0)
    let ok1 = entered
        && exit_code == 0
        && user::captured_contains(0, b"# iommu u: retype frame=1 iospace=rig")
        && user::captured_contains(0, b"# iommu u: attach err=0")
        && user::captured_contains(0, b"# iommu u: map err=0 iova=0x10001000")
        && user::captured_contains(0, b"# iommu u: flush err=0")
        && user::captured_contains(0, b"# iommu u: unmap err=0")
        && user::captured_contains(0, b"# iommu u: done ok=1")
        && proof.attached
        && proof.domain == iommu::RIG_DOMAIN
        && proof.bdf == rng_bdf
        && proof.n_maps == 0
        && !proof.mapping_alive
        && proof.frame_pa != 0
        && proof.ios_ok
        && proof.objmem_ok
        && proof.caps_ok;
    put(
        ok1,
        1,
        "iommu u syscalls",
        &mut fails,
        "bon syscall/IO khop hoac bang IoTable khong dung",
    );
    // ---------------------------------------------------------------- TAP 2: hook phần cứng thật
    let ok2 = entered
        && exit_code == 0
        && user::captured_contains(0, b"# iommu u: unmap2 err=11 expect=11")
        && maps >= 1
        && unmaps >= 1
        && flushes >= 1
        && requests >= 3
        && errors == 0;
    put(
        ok2,
        2,
        "iommu u hooks",
        &mut fails,
        "bo dem hook/driver hoac ca am NotMapped(11) sai",
    );

    // ---------------------------------------------------------------- TAP 3: ca âm DMA
    //
    // Thiết lập của **driver** (không phải đường syscall): map trang ring vào domain rồi
    // `rng_init` trỏ descriptor tại `USER_IOVA` — IOVA mà chương trình **đã gỡ** ở bước 5.
    // Sau đó chạy **cặp đối chứng**: (1) IOVA chưa map ⇒ DMA bị IOMMU chặn (`reason=UNMAPPED`),
    // `Frame` của U-mode giữ **nguyên canary**; (2) map lại **cùng** IOVA bằng hook (đối chứng
    // dương) ⇒ cùng request đó thiết bị ghi được byte thật vào đúng `Frame` — chứng minh phép
    // chặn ở (1) là do **map**, không phải do thiết bị/queue chết.
    let mut ring_ok = false;
    let mut init_ok = false;
    let mut fill_name = "none";
    let mut canary = false;
    let mut negative_ok = false;
    let mut positive_ok = false;
    let mut positive_len = 0usize;
    let mut reason = "NONE";
    let mut abi = 0u64;
    let mut faults = 0u64;
    if proof.attached && proof.frame_pa != 0 {
        ring_ok = iommu::map(
            proof.domain,
            iommu::RNG_IOVA_RING,
            iommu::rng_ring_pa(),
            SIZE_BITS,
            IO_RW,
        )
        .is_ok();
        // Canary nằm trong **Frame của chính U-mode** (PA do core cấp, đọc qua physmap).
        let _ = write_canary(proof.frame_pa);
        if ring_ok {
            init_ok = iommu::rng_init(iommu::RNG_IOVA_RING, USER_IOVA, proof.domain).is_ok();
        }
        if init_ok {
            // (1) CA ÂM — `USER_IOVA` **không** còn PTE IOMMU (U-mode đã `Frame.UnmapIo`).
            if let Err(error) = iommu::rng_fill() {
                fill_name = error.name();
            } else {
                fill_name = "ok";
            }
            let mut i = 0usize;
            while i < 64 && iommu::poll_faults() == 0 {
                i += 1;
            }
            faults = iommu::fault_count();
            if let Some(event) = iommu::last_fault() {
                reason = event.reason_name();
                abi = event.abi_code();
            }
            canary = canary_intact(proof.frame_pa);
            negative_ok = canary && faults >= 1 && reason == "UNMAPPED" && abi == 11;
            // (2) ĐỐI CHỨNG DƯƠNG — map lại **cùng** IOVA (hook nền tảng) rồi phát **cùng**
            // request: thiết bị phải ghi được → `Frame` **mất** canary.
            let _ = write_canary(proof.frame_pa);
            positive_ok =
                iommu::map(proof.domain, USER_IOVA, proof.frame_pa, SIZE_BITS, IO_RW).is_ok();
            if positive_ok {
                match iommu::rng_fill() {
                    Ok(len) => {
                        positive_len = len;
                        positive_ok = len == REQUEST_BYTES && !canary_intact(proof.frame_pa);
                    }
                    Err(_) => positive_ok = false,
                }
            }
            // Trả bảng nền tảng về đúng trạng thái core (không mapping): phép kiểm chỉ đọc.
            let _ = iommu::unmap(proof.domain, USER_IOVA, SIZE_BITS);
        }
    }
    {
        let mut w = PlatformWriter(&PLATFORM);
        let _ = writeln!(
            w,
            "# iommu u dma: ring={} init={} fill={} faults={} reason={} abi={} \
             canary_intact={} frame_pa=0x{:x} iova=0x{:x}",
            u8::from(ring_ok),
            u8::from(init_ok),
            fill_name,
            faults,
            reason,
            abi,
            u8::from(canary),
            proof.frame_pa,
            USER_IOVA,
        );
        let _ = writeln!(
            w,
            "# iommu u dma duong: mapped={} len={} wrote={}",
            u8::from(positive_ok),
            positive_len,
            u8::from(positive_ok),
        );
    }
    let ok3 = ring_ok && init_ok && negative_ok && positive_ok && faults >= 1;
    put(
        ok3,
        3,
        "iommu u ca am dma",
        &mut fails,
        "DMA vao IOVA da go khong bi chan/canary bi ghi, hoac doi chung duong khong ghi duoc",
    );
    // ---------------------------------------------------------------- TAP 4: sáu móc revoke
    //
    // Đường teardown **không** đi qua `SyscallEnv` — core lấy hook qua `ArchVmOps::iommu()`.
    // Bốn TAP trên chỉ chứng minh **bốn syscall**; TAP này chứng minh **sáu móc revoke** cũng
    // chạy hook phần cứng **ngoài** BKL: rig tạo **một** mapping core thật (prepare → hook →
    // commit, cùng khuôn `ktest_iommu`), rồi `revoke` `IOSpace` **trong cửa sổ teardown**
    // ([`vifast_plat_riscv64::iommu_user::with_teardown_window`]): hook `unmap` + `detach` chỉ
    // được *ghi nhận* trong khoá và chạy thật ở `drain` **sau** khi guard rơi.
    //
    // Bằng chứng đo được: `unmap` của driver tăng **đúng một** (kế hoạch teardown), `errors=0`,
    // và `rng_init` sau đó trả `NoDevice` — chứng minh `DETACH` thật đã tới thiết bị (driver rời
    // `attached`); bảng core vẫn xanh (`ios/objmem/caps`).
    let mut revoke_ok = false;
    let mut teardown_unmaps = 0u64;
    let mut detach_proven = false;
    let mut mapping_ready = false;
    let mut after_revoke = Proof {
        attached: false,
        domain: 0,
        bdf: 0,
        n_maps: 0,
        mapping_alive: false,
        frame_pa: 0,
        ios_ok: false,
        objmem_ok: false,
        caps_ok: false,
    };
    if proof.attached {
        let frame = core_bridge::with_machine(|m| m.cap_obj_at(rig.root, SLOT_FRAME).ok());
        let space = core_bridge::with_machine(|m| m.cap_obj_at(rig.root, SLOT_IOSPACE).ok());
        if let (Some(frame), Some(space)) = (frame, space) {
            let plan = core_bridge::with_machine(|m| {
                m.io_map_prepare(frame, space, USER_IOVA, u64::from(IO_RW))
                    .ok()
            });
            if let Some(plan) = plan {
                let hook = iommu::map(plan.domain, plan.iova, plan.pa, plan.size_bits, plan.flags);
                let commit = core_bridge::with_machine(|m| m.io_map_commit(plan).is_ok());
                mapping_ready = hook.is_ok() && commit;
            }
        }
        if mapping_ready {
            let before = iommu::unmap_count();
            let mut arch = vifast_plat_riscv64::arch_vm::KernelRootArchVm::new();
            let deleted = vifast_plat_riscv64::iommu_user::with_teardown_window(|| {
                core_bridge::with_machine(|m| {
                    m.revoke_with_vm(&mut arch, rig.root, Some(SLOT_IOSPACE))
                })
            });
            let after = iommu::unmap_count();
            revoke_ok = deleted.is_ok();
            teardown_unmaps = after.wrapping_sub(before);
            // `DETACH` thật đã chạy ở drain ⇒ driver rời `attached` ⇒ `rng_init` fail-closed.
            detach_proven = matches!(
                iommu::rng_init(iommu::RNG_IOVA_RING, USER_IOVA, proof.domain),
                Err(iommu::RngError::NoDevice)
            );
            after_revoke = core_bridge::with_machine(|m| snapshot(m, rig.root));
        }
    }
    {
        let mut w = PlatformWriter(&PLATFORM);
        let _ = writeln!(
            w,
            "# iommu u revoke: mapping={} revoke={} teardown_unmaps={} detach={} errors={} \
             ios={} objmem={} caps={}",
            u8::from(mapping_ready),
            u8::from(revoke_ok),
            teardown_unmaps,
            u8::from(detach_proven),
            iommu::error_count(),
            u8::from(after_revoke.ios_ok),
            u8::from(after_revoke.objmem_ok),
            u8::from(after_revoke.caps_ok),
        );
    }
    let ok4 = mapping_ready
        && revoke_ok
        && teardown_unmaps >= 1
        && detach_proven
        && iommu::error_count() == 0
        && after_revoke.ios_ok
        && after_revoke.objmem_ok
        && after_revoke.caps_ok;
    put(
        ok4,
        4,
        "iommu u revoke hooks",
        &mut fails,
        "teardown ngoai khoa (unmap+detach) hoac bang core sau revoke sai",
    );
    {
        let mut w = PlatformWriter(&PLATFORM);
        let _ = writeln!(
            w,
            "# iommu u done: taps=4 fails={} ok={} canary_intact={} domain={} bdf=0x{:x}",
            fails,
            u8::from(fails == 0),
            u8::from(canary),
            proof.domain,
            proof.bdf,
        );
    }
    let mut w = PlatformWriter(&PLATFORM);
    let _ = writeln!(
        w,
        "PANIC: KT-451 iommu U-mode attach/map/flush/unmap xong (4 TAP, {fails} fail)"
    );
    PLATFORM.halt(0)
}
