// SPDX-License-Identifier: MIT OR Apache-2.0
//! Ảnh **test** riscv64 — **một** bin `vifast-kbin-ktest`, nhiều **bộ ca** chọn bằng feature
//! `suite-*`. Nạp qua OpenSBI; D2-08: ảnh test **không** nằm trong ảnh sản phẩm.
//!
//! **KT-411b** (D2-259 mục 2) — trước đây crate này có **14 `[[bin]]`** (1 ảnh sản phẩm + 13 ảnh
//! kiểm), mỗi ảnh một crate root riêng lặp lại `#![no_std]`/`#![no_main]`/`rust_main`/
//! `rust_secondary_main`/`#[panic_handler]`. Nay còn **2 `[[bin]]`**:
//!
//! * `vifast-kbin-riscv64` — ảnh **sản phẩm** (`src/main.rs`, không đổi một dòng);
//! * `vifast-kbin-ktest` — ảnh **kiểm**, chọn bộ ca bằng **đúng một** feature `suite-*`.
//!
//! Tệp này chỉ còn là **dispatcher**: `rust_main`/`rust_secondary_main`/`#[panic_handler]` **một
//! bản duy nhất**; thân từng bộ ca nằm trong `ktest_<suite>.rs` với `pub fn run() -> !`.
//!
//! Bất biến **không đổi** (D2-08, D2-109, D2-111): ảnh sản phẩm không link harness nào; mỗi ảnh
//! kiểm vẫn là **một** ảnh riêng với `.text`/`.data+.bss`/TAP như trước — harness `cp` ảnh ra
//! đúng **tên cũ** nên `expected.txt`, `image_path`, `budget.sh` không đổi một dòng.
//!
//! Mỗi lần build **đúng một** `suite-*`; bật hai suite là lỗi biên dịch (xem `const _` bên dưới).
#![no_std]
#![no_main]

// ---------------------------------------------------------------- bộ ca (mỗi lần build đúng 1)
// **KT-411b**: `#[path]` giữ nguyên vị trí tệp (`src/<tên>.rs`) — module nạp bằng `#[path]` phân
// giải module con theo **thư mục của tệp**, nên `ktest_vfs` vẫn thấy `ktest_vfs_once`/`ktest_vfs_rig`
// và `ktest_ipc` vẫn thấy `rig` như trước khi gom bin.
#[cfg(feature = "suite-base")]
#[path = "ktest_base.rs"]
mod ktest_base;
#[cfg(feature = "suite-base")]
#[path = "ktest_conf.rs"]
mod ktest_conf;
#[cfg(feature = "suite-base")]
#[path = "ktest_core.rs"]
mod ktest_core;
#[cfg(feature = "suite-base")]
#[path = "ktest_core64.rs"]
mod ktest_core64;
#[cfg(feature = "suite-base")]
#[path = "ktest_fault.rs"]
mod ktest_fault;
#[cfg(feature = "suite-base")]
#[cfg(feature = "suite-base")]
#[path = "ktest_ipi.rs"]
mod ktest_ipi;
#[cfg(feature = "suite-base")]
#[path = "ktest_lock.rs"]
mod ktest_lock;
// **`KT-419`** (`D2-269`) — hai TAP IRQ của ảnh `ktest` (74: `Ack` mới tái phát; 75: Q5
// `CNode.Revoke` gỡ `IrqHandler.notification`), chèn **trước** `trap nested panic`.
#[cfg(feature = "suite-base")]
#[path = "ktest_irq.rs"]
mod ktest_irq;
#[cfg(feature = "suite-base")]
#[path = "ktest_mem.rs"]
mod ktest_mem;
#[cfg(feature = "suite-base")]
#[path = "ktest_obj.rs"]
mod ktest_obj;
#[cfg(feature = "suite-base")]
#[path = "ktest_smp.rs"]
mod ktest_smp;
#[cfg(feature = "suite-base")]
#[path = "ktest_tlb.rs"]
mod ktest_tlb;

#[cfg(feature = "suite-guard")]
#[path = "ktest_guard.rs"]
mod ktest_guard;

#[cfg(feature = "suite-user")]
#[path = "ktest_capa.rs"]
mod ktest_capa;
#[cfg(feature = "suite-user")]
#[path = "ktest_capx.rs"]
mod ktest_capx;
#[cfg(feature = "suite-pager")]
// **KT-418** — FPU/SIMD eager theo TCB: hai tác vụ U-mode dấu chấm động (TAP 9 của ảnh pager).
#[cfg(feature = "suite-pager")]
#[path = "ktest_fpu.rs"]
mod ktest_fpu;
#[cfg(feature = "suite-user")]
#[path = "ktest_inv.rs"]
mod ktest_inv;
#[cfg(feature = "suite-user")]
#[path = "ktest_ring.rs"]
mod ktest_ring;
#[cfg(feature = "suite-user")]
#[path = "ktest_user.rs"]
mod ktest_user;
// **`D2-270` Lối 4 (`KT-417k`)** — ảnh riêng cho pager + page cache + FPU (9 TAP). Tách khỏi
// `ktest-user` vì một cây object/Cap dùng chung làm bảng 256 slot đầy khi hai pha này chạy sau
// 29 TAP trước đó (không nới `MAX_OBJECTS`, không tái dùng `ObjId` — D2-267 B2/B3).
#[cfg(feature = "suite-pager")]
#[path = "ktest_pager.rs"]
mod ktest_pager;

// **`KT-419e`** (`D2-273` PA (a)) — ảnh `ktest-irq`: **bằng chứng ảnh thật** cho U-mode nhận
// **Device `Untyped`** phủ `UART0` (`Untyped.Retype(Frame, 12)` + `Frame.Map(device=true, RW)` +
// `MmioRegion::read_u8(LSR)`) và ca âm `DEVICE+EXEC ⇒ WxViolation (4)`. Tách ảnh riêng cùng lý do
// `ktest-pager` (D2-109/D2-111: thêm đường mới ⇒ ảnh riêng, 0 đổi byte ảnh cũ).
#[cfg(feature = "suite-irq")]
#[path = "ktest_irq_image.rs"]
mod ktest_irq_image;

// **`KT-419d`** (`D2-269` Q4/Q5) — ảnh `ktest-iommu`: virtio-iommu + DMA qua IOVA + fault
// `REPORT_FAULT` chặn thiết bị (canary nguyên vẹn) + bảng `IoTable` core. Tách ảnh riêng cùng lý
// do `ktest-irq`/`ktest-pager` (D2-109/D2-111: thêm đường mới ⇒ ảnh riêng, 0 đổi byte ảnh cũ).
#[cfg(feature = "suite-iommu")]
#[path = "ktest_iommu.rs"]
mod ktest_iommu;

// **`KT-451`** (`D2-314` Đợt 3, đóng nợ `F4` PA (a) `D2-275` §2) — ảnh `ktest-iommu-user`:
// **U-mode thật** gọi `IOSpace.Attach` + `Frame.MapIo` + `IOSpace.Flush` + `Frame.UnmapIo` trên
// `-device virtio-iommu-pci`; đây là ảnh **duy nhất** bật đồng thời `user` + `iommu` (trước
// `KT-451` tổ hợp đó bị `compile_error!` chặn). Tách ảnh riêng cùng lý do `ktest-irq`: thêm
// đường mới ⇒ ảnh riêng, 0 đổi byte `.text`/`.data` của 10 ảnh cũ (D2-109/D2-111).
#[cfg(feature = "suite-iommu-user")]
#[path = "ktest_iommu_user.rs"]
mod ktest_iommu_user;

#[cfg(feature = "suite-proc")]
#[path = "ktest_proc.rs"]
mod ktest_proc;
#[cfg(feature = "suite-proc")]
#[path = "proc_abi.rs"]
mod proc_abi;
#[cfg(feature = "suite-proc")]
#[path = "proc_demo.rs"]
mod proc_demo;

// **`KT-422c`** — hai suite `ktest-vblk`/`ktest-persist` **đã xoá** cùng driver `virtio-blk` +
// `vifast-fs` của kernel (đĩa/FS chuyển hẳn sang `fs_qemu` U-mode; bằng chứng ở
// `product-riscv64.sh` dòng `# blk:`/`# fs:`).

#[cfg(feature = "suite-exec")]
#[path = "ktest_exec.rs"]
mod ktest_exec;

#[cfg(feature = "suite-ipc")]
#[path = "ktest_ipc.rs"]
mod ktest_ipc;

// **`KT-421c`** — hai suite mạng `ktest-net`/`ktest-netsrv` **đã xoá** cùng driver
// `virtio-net`/`net_svc` của kernel (mạng chuyển hẳn sang `netsrv` U-mode; bằng chứng ở
// `product-riscv64.sh` dòng `# net:`).

use vifast_plat_common::PanicHandler;
use vifast_plat_riscv64::Riscv64Virt;

/// Đúng **một** `suite-*` mỗi lần build — bật 0 hoặc ≥ 2 là lỗi biên dịch, không phải ảnh lai
/// (fail-closed: ảnh kiểm phải chứng minh được nó chạy **bộ ca nào**).
const _: () = {
    let n = cfg!(feature = "suite-base") as u8
        + cfg!(feature = "suite-guard") as u8
        + cfg!(feature = "suite-user") as u8
        + cfg!(feature = "suite-proc") as u8
        + cfg!(feature = "suite-exec") as u8
        + cfg!(feature = "suite-ipc") as u8
        + cfg!(feature = "suite-pager") as u8
        + cfg!(feature = "suite-irq") as u8
        + cfg!(feature = "suite-iommu") as u8
        + cfg!(feature = "suite-iommu-user") as u8;
    assert!(n == 1, "phải bật đúng MỘT feature `suite-*`");
};

static PANIC: PanicHandler<Riscv64Virt> = PanicHandler::new(Riscv64Virt);

/// Entry hart **boot** — OpenSBI nhảy vào `_start` rồi `call rust_main` (xem `plat-riscv64`).
///
/// **KT-411b**: chỉ chọn bộ ca rồi giao lại; **không** in gì trước khi vào suite (TAP của từng
/// ảnh bắt đầu bằng `TAP version 13` do chính suite in, giữ nguyên thứ tự byte).
#[no_mangle]
pub extern "C" fn rust_main() -> ! {
    // **`KT-682`** — nạp cấu hình nền tảng từ **DTB thật** trước mọi suite. Trước bản vá này
    // ảnh `ktest` không gọi `bootinfo::detect` nên `platcfg` giữ hằng dự phòng
    // (`PCI_FB = 0b11` ⇒ `pci_mmio64_window_ok() = false`); suite `iommu` có BAR 64-bit vì thế
    // fail-closed `Bar` dù QEMU có `ranges` hợp lệ. `detect` **không in gì** (in là `write_log`
    // của đường sản phẩm) nên TAP byte-order của suite giữ nguyên; DTB hỏng ⇒ giữ fallback và
    // suite phụ thuộc cửa sổ runtime tiếp tục fail-closed **có tên** (không đoán im lặng).
    let _ = vifast_plat_riscv64::bootinfo::detect(
        vifast_plat_riscv64::smp::SMP_DTB.load(core::sync::atomic::Ordering::SeqCst),
    );
    // **`KT-417k`** — model core **trước** mọi thứ: từ đợt này object layer (`aobj::init()` của
    // các pha 30..42) là **một cây Cap/MDB** của `Machine`, nên `Machine` phải `init` xong trước
    // `aobj::init()` đầu tiên. `core_bridge::init` **idempotent** nên pha core 43..52 gọi lại vẫn
    // dùng đúng model/`ObjId` Untyped này (không xoá model đang có cap U0/U1).
    let _ = vifast_plat_riscv64::core_bridge::init(
        vifast_plat_riscv64::core_bridge::arena_base(),
        vifast_plat_riscv64::core_bridge::CORE_ARENA_BYTES,
    );
    #[cfg(feature = "suite-base")]
    {
        ktest_base::run()
    }
    #[cfg(feature = "suite-guard")]
    {
        ktest_guard::run()
    }
    #[cfg(feature = "suite-user")]
    {
        ktest_user::run()
    }
    #[cfg(feature = "suite-pager")]
    {
        ktest_pager::run()
    }
    #[cfg(feature = "suite-irq")]
    {
        ktest_irq_image::run()
    }
    #[cfg(feature = "suite-iommu")]
    {
        ktest_iommu::run()
    }
    #[cfg(feature = "suite-iommu-user")]
    {
        ktest_iommu_user::run()
    }
    #[cfg(feature = "suite-proc")]
    {
        ktest_proc::run()
    }
    #[cfg(feature = "suite-exec")]
    {
        ktest_exec::run()
    }
    #[cfg(feature = "suite-ipc")]
    {
        ktest_ipc::run()
    }
}

/// Entry hart **thứ cấp** (SBI HSM gọi `_start_secondary` với `a0 = hartid`, `a1 = opaque`).
///
/// **KT-411b**: suite `base` có chuỗi pha SMP riêng (`ktest_smp::secondary_main` — barrier, timer,
/// PLIC, IPI, TLB); 12 suite còn lại chỉ cần symbol để link nên adopt `satp`/`stvec` của BSP rồi
/// park (đúng hành vi cũ của từng ảnh).
#[no_mangle]
pub extern "C" fn rust_secondary_main(hart: usize, opaque: usize) -> ! {
    #[cfg(feature = "suite-base")]
    {
        ktest_smp::secondary_main(hart, opaque)
    }
    #[cfg(not(feature = "suite-base"))]
    {
        let _ = hart;
        let _ = vifast_plat_riscv64::smp::secondary_setup(opaque);
        vifast_plat_riscv64::park_forever()
    }
}

#[panic_handler]
fn panic(info: &core::panic::PanicInfo<'_>) -> ! {
    PANIC.handle(info)
}
