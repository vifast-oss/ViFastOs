// SPDX-License-Identifier: MIT OR Apache-2.0
//! **`KT-419d`** (`D2-269` Q4/Q5, `D2-271` mục 4) — ảnh **`ktest-iommu`** riscv64: bằng chứng thật
//! cho driver `virtio-iommu` + glue `plat-riscv64` trên QEMU `rv`.
//!
//! # Vì sao ảnh riêng (`D2-269` Q4, `D2-109`/`D2-111`, tiền lệ `KT-411b`/`D2-270`)
//!
//! Ảnh này cần **hai** thiết bị PCI mới (`-device virtio-iommu-pci` + `-device virtio-rng-pci,
//! iommu_platform=on`) và một đường driver mới (virtqueue của IOMMU + DMA qua IOVA). Thêm vào ảnh
//! cũ sẽ đổi `.text`/TAP/byte của ảnh ấy ⇒ ảnh riêng; giữ đúng **2 `[[bin]]`**, 10 ảnh cũ **0 đổi
//! byte**.
//!
//! # TAP (4 test; tên khớp `expected.txt` + `ktest.sh`)
//!
//! 1. `iommu pci` — probe ECAM: `0x1af4:0x1057` (virtio-iommu) + `0x1af4:0x1004/0x1044`
//!    (virtio-rng); BAR gán + `command` memory/bus-master; feature `VERSION_1|MAP_UNMAP`; hai
//!    hàng đợi (request/event) enable; `page_size_mask` có 4 KiB; `device_status` DRIVER_OK.
//!    **Trước** khi init, ba hook `map`/`unmap`/`flush` phải fail-closed `NotSupported 18`.
//! 2. `iommu attach map dma` — `ATTACH` BDF thật của rng vào domain core cấp; `MAP` trang ring +
//!    trang đệm (IOVA → PA); init `virtio-rng` đàm phán **`VIRTIO_F_ACCESS_PLATFORM`** với mọi
//!    địa chỉ descriptor là **IOVA**; một request DMA hoàn tất (`used.len` = 16) — thiết bị ghi
//!    byte qua IOMMU **thật**. Ca chồng IOVA ở tầng core trả `AlreadyMapped` (10).
//! 3. `iommu fault` — `UNMAP` trang đệm rồi phát **cùng** request: thiết bị bị IOMMU chặn, QEMU
//!    báo fault trên **eventq** (`REPORT_FAULT`); kernel ghi `reason=UNMAPPED abi=NotMapped(11)`;
//!    canary `0xa5` trong đệm **nguyên vẹn** (DMA không chạm được) — fail-closed có bằng chứng.
//! 4. `iommu core` — bảng `IoTable` thật: `retype_vm(IOSpace/Frame)` + `io_attach` +
//!    `io_map_prepare`/`io_map_commit` + `io_unmap_prepare`/`io_unmap_commit` + `io_flush_prepare`
//!    — **rig gọi** hook nền tảng (glue) **ngoài** vùng khoá `Machine` (không `with_machine`
//!    lồng). **ĐÍNH CHÍNH `F4`** (`KT-419g`, `D2-275` §2): đây là cách **rig** làm; đường syscall
//!    sản phẩm (`plat-riscv64/src/user.rs`) gọi `abi::dispatch` **trong** `with_machine`, nên tổ
//!    hợp `user`+`iommu` bị `compile_error!` chặn (không ảnh nào chạy cả hai).
//!    Bộ đếm hook: `map≥3 unmap≥2 flush≥1`, `attach=1`, `errors=0`.
//!
//! Mọi dòng `# iommu:` in từ **biến đo** (D2-102); không `unwrap`; không `unsafe` trong tệp này.
use core::fmt::Write;

use vifast_core::core_io::{IoFlushPlan, IoMapPlan, IoUnmapPlan};
use vifast_core::syscall::SyscallEnv;
use vifast_core::{Machine, ObjType, SlotRef};
use vifast_plat_common::{Platform, PlatformWriter};
use vifast_plat_riscv64::arch_vm::KernelRootArchVm;
use vifast_plat_riscv64::core_bridge;
use vifast_plat_riscv64::iommu;
use vifast_plat_riscv64::{read_trap_vector, trap_vector, Riscv64Virt};

static PLATFORM: Riscv64Virt = Riscv64Virt;

/// Arena RAM của rig (core `Untyped` 16 KiB — đủ 1 `IOSpace` + 1 `Frame` 4 KiB).
const RIG_RAM_BASE: u64 = 0x8100_0000;
/// Cỡ arena rig (4 trang).
const RIG_RAM_BYTES: u32 = 0x4000;
/// Số slot CSpace của rig.
const CNODE_SLOTS: usize = 8;
/// Khe cap `Untyped` rig.
const SLOT_UNTYPED: usize = 0;
/// IOVA của `Frame` rig (khác hai IOVA DMA — kiểm bảng core, không DMA).
const FRAME_IOVA: u64 = 0x1000_2000;
/// Cờ `MapIo` thô: READ | WRITE.
const IO_RW: u8 = 0b11;
/// Cỡ trang map.
const SIZE_BITS: u8 = 12;
/// Số byte `NotSupported`.
const NOT_SUPPORTED: u64 = 18;

fn put(ok: bool, number: usize, name: &str, fails: &mut usize, why: &str) {
    let mut w = PlatformWriter(&PLATFORM);
    if ok {
        let _ = writeln!(w, "ok {number} - {name}");
    } else {
        let _ = writeln!(w, "not ok {number} - {name}: {why}");
        *fails += 1;
    }
}

/// Mã lỗi **đo được** của ba hook `map`/`unmap`/`flush` **trước** init.
///
/// `Some(c)` ⇔ cả ba cùng trả `Err(c)`; `None` ⇔ lệch (không fail-closed). Dùng cho **cả**
/// khẳng định TAP 1 **và** dòng bằng chứng `fail_closed=` in ở TAP 4 — trước `KT-419g` dòng đó
/// in hằng chuỗi `18` nên `ktest.sh` pin một giá trị **không thể đỏ** (review W8i F3, KT-80).
fn fail_closed_code_before_init() -> Option<u64> {
    let backend = iommu::backend();
    let map = backend
        .map(0, 0x1000_0000, RIG_RAM_BASE, SIZE_BITS, IO_RW)
        .err();
    let unmap = backend.unmap(0, 0x1000_0000, SIZE_BITS).err();
    let flush = backend.flush(0, 0, 0).err();
    match (map, unmap, flush) {
        (Some(a), Some(b), Some(c)) if a == b && b == c => Some(a),
        _ => None,
    }
}

/// `true` ⇔ `data` mang đúng canary (chưa bị ghi).
fn canary_intact(data: &[u8]) -> bool {
    let mut all = true;
    let mut i = 0usize;
    while i < iommu::RNG_REQUEST_BYTES {
        if data[i] != iommu::RNG_CANARY {
            all = false;
        }
        i += 1;
    }
    all
}

/// `true` ⇔ đa số byte đầu **khác** canary/0 (thiết bị đã ghi thật).
fn device_wrote(data: &[u8], len: usize) -> bool {
    let mut changed = 0usize;
    let mut i = 0usize;
    while i < len && i < data.len() {
        if data[i] != iommu::RNG_CANARY && data[i] != 0 {
            changed += 1;
        }
        i += 1;
    }
    len != 0 && changed >= len / 2
}

/// Plan `Frame.MapIo` của `Frame` rig (tách khỏi `Machine` — `IoMapPlan` là `Copy`).
fn frame_map_plan(space: vifast_core::ObjId, frame: vifast_core::ObjId) -> Option<IoMapPlan> {
    core_bridge::with_machine(|m: &mut Machine| {
        m.io_map_prepare(frame, space, FRAME_IOVA, u64::from(IO_RW))
            .ok()
    })
}

/// Mã lỗi `io_map_prepare` cố ý trùng IOVA (ca `AlreadyMapped`).
fn overlap_code(space: vifast_core::ObjId, frame: vifast_core::ObjId, iova: u64) -> u64 {
    core_bridge::with_machine(|m: &mut Machine| {
        match m.io_map_prepare(frame, space, iova, u64::from(IO_RW)) {
            Ok(_) => 0,
            Err(error) => u64::from(error.id()),
        }
    })
}

pub fn run() -> ! {
    PLATFORM.put_str("TAP version 13\n1..4\n");
    PLATFORM.set_trap_vector(trap_vector());
    let stvec = read_trap_vector();
    let mmu = vifast_plat_riscv64::mmu::init();
    let _core = core_bridge::init(
        vifast_plat_riscv64::core_bridge::arena_base(),
        vifast_plat_riscv64::core_bridge::CORE_ARENA_BYTES,
    );

    // ---------------------------------------------------------------- fail-closed trước init
    let closed_code = fail_closed_code_before_init();
    let closed = closed_code == Some(NOT_SUPPORTED);

    // ---------------------------------------------------------------- 1) PCI + init IOMMU
    let mut fails = 0usize;
    let (iommu_ok, granularity) = match iommu::init() {
        Ok(report) => {
            let mut w = PlatformWriter(&PLATFORM);
            let _ = writeln!(
                w,
                "# iommu pci: hart={} stvec=0x{:x} direct={} satp=0x{:x} mode={} root=0x{:x} \
                 iommu_bdf=0x{:x} device=0x{:x} bar=0x{:x} features=0x{:x} driver=0x{:x} \
                 granule=0x{:x} nq={} reqq={} evtq={} status=0x{:x}",
                PLATFORM.hart_id(),
                stvec,
                u8::from(stvec & 0b11 == 0),
                mmu.satp,
                mmu.satp >> 60,
                mmu.root,
                report.iommu_bdf,
                report.iommu_device,
                report.iommu_bar,
                report.device_features,
                report.driver_features,
                report.page_size_mask,
                report.num_queues,
                report.requestq_size,
                report.eventq_size,
                report.status,
            );
            let ok = report.iommu_device == 0x1057
                && report.device_features & (1u64 << 32) != 0
                && report.device_features & (1u64 << 2) != 0
                && report.driver_features == (1u64 << 32) | (1u64 << 2)
                && report.page_size_mask & 0x1000 != 0
                && report.num_queues >= 2
                && report.requestq_size >= 2
                && report.eventq_size >= 2
                && report.status & 0x0f == 0x0f
                && closed;
            (ok, report.page_size_mask)
        }
        Err(error) => {
            let mut w = PlatformWriter(&PLATFORM);
            let _ = writeln!(w, "# iommu pci: init err={}", error.name());
            (false, 0u64)
        }
    };
    let _ = granularity;
    put(
        iommu_ok,
        1,
        "iommu pci",
        &mut fails,
        "pci/feature/queue/granule/fail-closed",
    );

    // ---------------------------------------------------------------- domain + ATTACH + MAP
    let rng_bdf = iommu::find_rng_bdf().unwrap_or(0xffff);
    let ring_pa = iommu::rng_ring_pa();
    let data_pa = iommu::rng_data_pa();
    let ctx = core_bridge::with_machine(|m: &mut Machine| {
        let root = m.add_cnode(CNODE_SLOTS);
        let cap = m
            .add_vm_untyped(RIG_RAM_BASE, RIG_RAM_BYTES, RIG_RAM_BASE)
            .ok()?;
        m.put_cap(root, SLOT_UNTYPED, cap).ok()?;
        let mut arch = KernelRootArchVm::new();
        let space_cap = m
            .retype_vm(
                &mut arch,
                SlotRef::new(root, SLOT_UNTYPED),
                ObjType::IOSpace,
                0,
            )
            .ok()?;
        let frame_cap = m
            .retype_vm(
                &mut arch,
                SlotRef::new(root, SLOT_UNTYPED),
                ObjType::Frame,
                u32::from(SIZE_BITS),
            )
            .ok()?;
        let space = m.cap_obj(space_cap).ok()?;
        let frame = m.cap_obj(frame_cap).ok()?;
        let domain = m.io_attach(space, rng_bdf).ok()?;
        Some((space, frame, domain))
    });

    let mut attach_ok = false;
    let mut domain = u32::MAX;
    let mut dma_ok = false;
    let mut dma_wrote = false;
    let mut dma_len = 0usize;
    let mut rng_err = "none";
    let mut frame_plan: Option<IoMapPlan> = None;
    if let Some((space, frame, core_domain)) = ctx {
        domain = core_domain;
        attach_ok = iommu::attach(domain, rng_bdf).is_ok();
        if attach_ok {
            let ring_ok =
                iommu::map(domain, iommu::RNG_IOVA_RING, ring_pa, SIZE_BITS, IO_RW).is_ok();
            let data_ok =
                iommu::map(domain, iommu::RNG_IOVA_DATA, data_pa, SIZE_BITS, IO_RW).is_ok();
            if ring_ok && data_ok {
                let rng_result =
                    iommu::rng_init(iommu::RNG_IOVA_RING, iommu::RNG_IOVA_DATA, domain);
                if let Err(error) = rng_result {
                    rng_err = error.name();
                }
                let rng_ok = rng_result.is_ok();
                if rng_ok {
                    let data = iommu::rng_data_slice();
                    data.fill(iommu::RNG_CANARY);
                    match iommu::rng_fill() {
                        Ok(len) => {
                            dma_len = len;
                            dma_wrote = device_wrote(data, len);
                            dma_ok = len == iommu::RNG_REQUEST_BYTES && dma_wrote;
                        }
                        Err(error) => rng_err = error.name(),
                    }
                }
            }
            // Ca chồng IOVA kiểm ở TAP 4 (cần bảng `IoTable` của core, không phải mapping
            // nền tảng đã đặt trực tiếp cho ring/đệm rng).
            frame_plan = frame_map_plan(space, frame);
        }
    }
    {
        let mut w = PlatformWriter(&PLATFORM);
        let _ = writeln!(
            w,
            "# iommu dma: attach={} domain={} bdf=0x{:x} ring_pa=0x{:x} data_pa=0x{:x} \
             len={} wrote={} rng={} last={:?}",
            u8::from(attach_ok),
            domain,
            rng_bdf,
            ring_pa,
            data_pa,
            dma_len,
            u8::from(dma_wrote),
            rng_err,
            iommu::rng_last(),
        );
    }
    put(
        attach_ok && dma_ok && domain == iommu::RIG_DOMAIN,
        2,
        "iommu attach map dma",
        &mut fails,
        "attach/map/rng dma",
    );

    // ---------------------------------------------------------------- 3) fault REPORT_FAULT
    let mut fault_ok = false;
    let mut reason = "NONE";
    let mut abi = 0u64;
    let mut canary = false;
    if attach_ok && iommu::rng_completions() > 0 {
        let data = iommu::rng_data_slice();
        data.fill(iommu::RNG_CANARY);
        let unmapped = iommu::unmap(domain, iommu::RNG_IOVA_DATA, SIZE_BITS).is_ok();
        let mut blocked = false;
        if unmapped {
            // Thiết bị còn sống nhưng DMA bị IOMMU chặn: poll bounded rồi xác nhận **không** có
            // byte nào được ghi (canary còn nguyên) — không treo boot.
            blocked = match iommu::rng_fill() {
                Ok(len) => len != iommu::RNG_REQUEST_BYTES || !device_wrote(data, len),
                Err(_) => true,
            };
            // Event queue có thể tới trễ vài vòng — drain có hạn.
            let mut i = 0usize;
            while i < 64 && iommu::poll_faults() == 0 {
                i += 1;
            }
        }
        canary = canary_intact(data);
        if let Some(event) = iommu::last_fault() {
            reason = event.reason_name();
            abi = event.abi_code();
        }
        fault_ok = unmapped && blocked && canary && reason == "UNMAPPED" && abi == 11;
    }
    {
        let mut w = PlatformWriter(&PLATFORM);
        let _ = writeln!(
            w,
            "# iommu fault: reason={} abi=NotMapped({}) canary_intact={} faults={} \
             timeouts={} requests={}",
            reason,
            abi,
            u8::from(canary),
            iommu::fault_count(),
            iommu::timeout_count(),
            iommu::request_count(),
        );
    }
    put(
        fault_ok,
        3,
        "iommu fault",
        &mut fails,
        "fault event/abi/canary",
    );

    // ---------------------------------------------------------------- 4) core: map/unmap/flush
    let mut core_ok = false;
    let mut code = 0u64;
    let mut overlap = 0u64;
    if let Some((space, frame, _)) = ctx {
        let mut mapped = false;
        if let Some(plan) = frame_plan {
            let hook = iommu::map(plan.domain, plan.iova, plan.pa, plan.size_bits, plan.flags);
            let commit = core_bridge::with_machine(|m: &mut Machine| m.io_map_commit(plan).is_ok());
            mapped = hook.is_ok() && commit;
            if mapped {
                // `Frame.MapIo` lần hai trên **cùng** IOVA ⇒ core trả `AlreadyMapped` (10) trước
                // khi chạm hook (0 thay đổi bảng/hardware).
                overlap = overlap_code(space, frame, FRAME_IOVA);
            }
        }
        // F4: hook `unmap` **trước** commit core (unmap IOTLB trước khi trả bảng/PA).
        let mut unmapped = false;
        if mapped {
            let plan: Option<IoUnmapPlan> = core_bridge::with_machine(|m: &mut Machine| {
                m.io_unmap_prepare(frame, space, FRAME_IOVA).ok()
            });
            if let Some(plan) = plan {
                let hook = iommu::unmap(plan.domain, plan.iova, plan.size_bits);
                if hook.is_err() {
                    code = 1;
                }
                let commit =
                    core_bridge::with_machine(|m: &mut Machine| m.io_unmap_commit(plan).is_ok());
                unmapped = hook.is_ok() && commit;
            }
        }
        // `IOSpace.Flush`: virtio-iommu không có request IOTLB riêng ⇒ hook no-op có đếm.
        let mut flushed = false;
        if let Some(plan) =
            core_bridge::with_machine(|m: &mut Machine| match m.io_flush_prepare(space, None) {
                Ok(plan) => plan.map(|p| (p.domain, p.iova, p.len)),
                Err(_) => {
                    code = 2;
                    None
                }
            })
        {
            let _: (u32, u64, u64) = plan;
            flushed = iommu::flush(plan.0).is_ok() && plan.1 == 0 && plan.2 == 0;
        }
        core_ok = attach_ok
            && mapped
            && unmapped
            && flushed
            && iommu::map_count() >= 3
            && iommu::unmap_count() >= 2
            && iommu::flush_count() >= 1
            && overlap == u64::from(vifast_core::KError::AlreadyMapped.id())
            && iommu::error_count() == 0
            && code == 0;
    }
    {
        let mut w = PlatformWriter(&PLATFORM);
        let _ = writeln!(
            w,
            "# iommu core: attach={} maps={} unmaps={} flushes={} overlap={} errors={} \
             fail_closed={} code={}",
            u8::from(attach_ok),
            iommu::map_count(),
            iommu::unmap_count(),
            iommu::flush_count(),
            overlap,
            iommu::error_count(),
            closed_code.unwrap_or(0),
            code,
        );
    }
    put(
        core_ok,
        4,
        "iommu core",
        &mut fails,
        "core maps/unmaps/flush/hook counters",
    );

    {
        let mut w = PlatformWriter(&PLATFORM);
        let _ = writeln!(
            w,
            "# iommu done: taps=4 fails={} ok={} ring_pa=0x{:x} data_pa=0x{:x} bdf=0x{:x} \
             dma_len={} iova_ring=0x{:x} iova_data=0x{:x}",
            fails,
            u8::from(fails == 0),
            ring_pa,
            data_pa,
            rng_bdf,
            dma_len,
            iommu::RNG_IOVA_RING,
            iommu::RNG_IOVA_DATA,
        );
    }
    let mut w = PlatformWriter(&PLATFORM);
    let _ = writeln!(
        w,
        "PANIC: KT-419d iommu attach map dma fault xong (4 TAP, {fails} fail)"
    );
    PLATFORM.halt(0)
}

// Giữ import `SyscallEnv` có nghĩa: ảnh chứng minh `iommu::IommuEnv` thoả trait (rig có thể dùng
// `invoke::dispatch` ở đợt sau; hiện chỉ dùng tầng hook + core table như mô tả TAP 4).
const _: fn() = || {
    fn assert_env<T: SyscallEnv>() {}
    assert_env::<iommu::IommuEnv>();
};

// `IoFlushPlan` chỉ dùng trong kiểu trung gian — chốt rằng tên kiểu tồn tại (không dead import).
const _: Option<IoFlushPlan> = None;
